# WeChat Runtime (`weixin-runtime`)

将 [wechat-selkies](https://github.com/ninehills/wechat-selkies)（Selkies WebRTC/WebSockets 桌面 + Pelorus 桌面操作 API）与 [wx-cli-again](https://github.com/ninehills/wx-cli-again)（`wx` 本地 SQLCipher 数据库解密与历史记录 CLI/Daemon）融合为单一 Docker 镜像，面向个人部署与 AI Agent 接入。

## 一键启动（基于 GHCR 镜像）

无需手动配置 `.env` 或 `TOKEN`，首次启动自动在 `$HOME/.config/weixin-runtime/token` 生成 256-bit 强密码（权限 `0600`），同时挂载 `$HOME/.config/weixin-runtime/files` 作为宿主机/容器/浏览器文件互传目录：

```bash
mkdir -p "$HOME/.config/weixin-runtime/files" && \
docker run -d --name weixin-runtime --restart unless-stopped \
  -p 3000:3000 -p 3001:3001 \
  -e PUID="$(id -u)" -e PGID="$(id -g)" \
  -v "$HOME/.config/weixin-runtime:/config" \
  -v "$HOME/.config/weixin-runtime/files:/config/files" \
  --shm-size=1g \
  ghcr.io/ninehills/weixin-runtime:latest
```

启动后查看自动生成的访问密码：

```bash
cat "$HOME/.config/weixin-runtime/token"
```

然后使用 Docker Compose（仓库根目录）：

```bash
docker compose up -d
```

## 关于 HTTP (`3000`) 与 HTTPS (`3001`) 是否都需要暴露

经核查浏览器安全上下文（Secure Context）与 Selkies 前端实现（`selkies-core.js`）：

- **远程 IP / 非 `localhost` 域名直连浏览器桌面时，必须使用 HTTPS（`:3001`）**：浏览器仅在 Secure Context 下开放 WebCodecs（`VideoDecoder` 硬解/H.264）与剪贴板 API（`navigator.clipboard`），且可避免明文传输密码。
- **本机访问 / 反向代理后 / AI Agent 接入 MCP 时，需要 HTTP（`:3000`）**：
  - 浏览器将 `http://localhost:3000` 视为 Secure Context，WebCodecs 与剪贴板均正常工作；
  - 绝大多数 MCP 客户端（Claude Code、Codex、Cursor 等）默认会**拒绝自签 HTTPS 证书**，因此本机直连 `http://localhost:3000/mcp` 或在 Caddy/Nginx/Cloudflare Tunnel（有效 TLS 证书）后反代到容器 `:3000` 是最顺畅的方式。

因此镜像默认同时提供 `:3000`（HTTP）与 `:3001`（HTTPS 自签/自定义证书）；若你全程在 HTTPS 反代后使用，只映射 `-p 127.0.0.1:3000:3000`（或设 `GATEWAY_HTTPS_PORT=0`）即可；若仅通过远程 IP 直连，只映射 `-p 3001:3001` 即可。

## 核心特性

- **零配置强密码**：首次启动在 `$HOME/.config/weixin-runtime/token` 自动生成 43 位高熵随机密码（`0600`），重启自动沿用（也支持通过 `TOKEN` / `TOKEN_FILE` 覆盖）。
- **纯本地目录挂载与文件互传**：
  - `$HOME/.config/weixin-runtime` -> `/config`（微信数据、`.wx-cli` 密钥缓存、`token`）
  - `$HOME/.config/weixin-runtime/files` -> `/config/files`（同步关联 Selkies 侧栏「文件」面板与 `/config/Desktop/files` 快捷入口）
- **同端口统一网关**：
  - **`/` 及所有桌面路径（含 WebSocket、`/pelorus/`、`/api/pelorus/*`）**：HTTP Basic 认证，**用户名随便填（可留空），密码为 `token`**。
  - **`/mcp`（Streamable HTTP MCP）**：仅接受 `Authorization: Bearer <TOKEN>`，提供 30 个工具：自解释（`get_skill`）、双向文件互传（`upload_files` / `list_files` / `download_file`，支持 `/config/files` 及微信已接收文件目录）、20 个 `wx_*`（历史/搜索/未读/联系人/群成员/朋友圈/公众号/收藏/附件）与 6 个 `ui_*`（Pelorus 窗口树与桌面操作）。
  - **`/skill`**：**无需鉴权，且绝不包含 `TOKEN`**，直接返回 Agent 可读的 Markdown 技能文档。
- **Linux 容器免 `sudo` 提钥**：`wx` 自动识别 `/config/xwechat_files/<wxid>/db_storage`，并预加载 `libptracer_any.so`（`PR_SET_PTRACER_ANY`），同 UID 运行 `wx init` 即可全量提取加密数据库密钥。

## 接入与日常使用

1. **登录微信**：浏览器访问 `http://localhost:3000`（远程访问用 `https://<服务器IP>:3001`），用户名随便填，密码填 `cat "$HOME/.config/weixin-runtime/token"`，扫码登录。
2. **接入 AI Agent（MCP）**：

```json
{
  "mcpServers": {
    "weixin": {
      "url": "http://localhost:3000/mcp",
      "headers": {
        "Authorization": "Bearer <你的TOKEN>"
      }
    }
  }
}
```

3. **获取 Skill 文档（无需鉴权）**：

```bash
curl -fsS http://localhost:3000/skill
```

4. **容器内直接使用 `wx` 命令行**：

```bash
docker exec -it weixin-runtime wx init
docker exec -it weixin-runtime wx doctor
docker exec -it weixin-runtime wx sessions
docker exec -it weixin-runtime wx unread --filter private,group
docker exec -it weixin-runtime wx history "文件传输助手" -n 20
```

完整用户测试清单与一键验证脚本见 [USER_TEST.md](USER_TEST.md)。

## 目录结构

```
weixin-runtime/
├── .github/workflows/docker.yml  # GitHub Actions 多架构自动构建并推送 ghcr.io
├── Dockerfile                    # 多阶段构建：wx + weixin-gateway + libptracer_any.so + Selkies WeChat
├── docker-compose.yml            # 纯本地目录挂载编排
├── .env.example
├── USER_TEST.md                  # 面向已部署实例的完整 MCP/CLI 用户测试手册
├── wx-cli/                       # wx 命令行与 daemon（合并自 ninehills/wx-cli-again）
├── gateway/                      # Rust 统一网关（Basic/Bearer 鉴权、HTTP+WS 反代、TLS、/mcp、/skill）
├── csrc/ptracer_any.c            # 同 UID /proc/<pid>/mem 读取辅助库
├── skills/weixin-runtime/        # /skill 返回的统一 SKILL.md
├── root/                         # 容器启动脚本与 s6 服务覆盖（合并自 ninehills/wechat-selkies）
└── versions/upstream.env         # 上游 WeChat / QQ 安装包版本信息
```

## 许可证

MIT License，详见 [LICENSE](LICENSE)。`wx-cli/` 保留上游 Apache-2.0 许可声明。
