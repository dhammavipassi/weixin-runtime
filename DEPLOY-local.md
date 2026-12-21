# 本机部署说明（weixin-runtime @ Mac, 2026-12-22 部署）

> 上游：github.com/ninehills/weixin-runtime · 本仓为防 DMCA 下线的 fork + 本地部署定制。

## 部署事实

| 项 | 值 |
|---|---|
| 镜像 | `ghcr.io/ninehills/weixin-runtime:latest`（arm64/amd64 多架构，本机 arm64） |
| 容器 | `weixin-runtime`，`restart: unless-stopped`（Docker 开机自启即随之复活） |
| 端口 | `127.0.0.1:3100` (HTTP) / `127.0.0.1:3101` (HTTPS 自签) — 避开 chatgpt2api 的 :3000 |
| 绑定 | 仅回环（compose 已改）；远程访问需 Tailscale/反代，勿直接暴露公网 |
| 数据/密码 | `~/.config/weixin-runtime/`（`token` 为 0600 强密码，微信数据在 `xwechat_files/`） |
| 文件互传 | `~/.config/weixin-runtime/files` ⇄ 容器 `/config/files` |
| DMCA 兜底镜像 | `~/.config/weixin-runtime/image-backup/weixin-runtime-latest.tar.gz`（gzip 972M，恢复：`gunzip -c ... \| docker load`）；digest 存于同目录 `DIGEST.txt` |

## 首次启用（需要一次人工扫码）

1. 浏览器开 `http://localhost:3100`，用户名随便填，密码 = `cat ~/.config/weixin-runtime/token`
2. 微信扫码登录容器内 Linux 微信（建议先在手机上确认登录哪台：Linux 端属"电脑"类客户端，**会把同号的其他电脑端（macOS 微信）挤下线**——登录前想清楚用哪个号、要不要专用小号）
3. 登录后验证解密链：
   ```bash
   docker exec -it weixin-runtime wx init
   docker exec -it weixin-runtime wx doctor
   docker exec -it weixin-runtime wx sessions | head
   ```

## MCP 接入（Agent 侧）

- 端点：`http://127.0.0.1:3100/mcp`，鉴权 `Authorization: Bearer <token>`
- Skill 文档（免鉴权）：`curl -fsS http://127.0.0.1:3100/skill`
- **T3 Code 注册待办**：token 是本地文件非用户记忆密码，`t3_mcp_server_update` 的 `secretRef` 需用户在私密卡片中输入一次；届时执行（占位示意）：
  ```
  t3_mcp_server_update(name="weixin-runtime", server={
    url: "http://127.0.0.1:3100/mcp",
    headers: { Authorization: { secretRef: <request_secret 产物>, prefix: "Bearer " } }
  })
  ```

## 与既有微信栈的分工（勿混淆）

| 栈 | 客户端 | 用途 |
|---|---|---|
| `chatlog-local` (:5030/:5031) | macOS 主/副微信容器 | 既有实时解密 + HTTP 只读查询，日报管道数据源 |
| `wechat-cua-bridge` | macOS 微信 GUI | 后台零抢焦点 CUA 操作本机微信（发消息等） |
| **weixin-runtime** (:3100/:3101) | **Docker 内 Linux 微信** | 统一 HTTP MCP（30 工具：wx_* 查询 + ui_* 桌面操作 + 文件互传），与本机客户端完全隔离的独立运行环境 |

注意：Linux 端与 macOS 端同属"电脑"类登录位，**同一微信号无法两边同时在线**。要么专号专用，要么接受互踢。

## 升级与重建

- 升级：`cd ~/Github_projects/weixin-runtime && docker compose pull && docker compose up -d`，随后 `gunzip` 备份换新（备份旧 digest 再覆盖 tarball）
- 上游被 DMCA 时：`git fetch upstream` 已失效也无妨——本 fork 有完整源码（含 Dockerfile 多阶段构建链），`docker compose build` 可完全离线重建；或直接从 `image-backup/` 恢复现成镜像
- 卸载：`docker compose down`，数据目录与镜像备份按需 `mv ~/.Trash/`

## 已验证（2026-12-22）

- [x] 容器 healthy，WeChat 4.1.x Linux 进程运行，arm64 原生
- [x] `/skill` 免鉴权 200；`/` 无凭据 401、带 Basic 200
- [x] MCP initialize + tools/list = 30 工具全量；`wx_doctor` 端到端调用回执正常
- [x] 浏览器桌面流渲染正常，微信登录二维码窗口可见（截图验证）
- [ ] 扫码登录后的 `wx init` / 解密 / 消息收发 —— 待用户首次扫码
