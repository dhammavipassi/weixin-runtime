# weixin-runtime

> 上级规则：`~/Github_projects/AGENTS.md`；部署事实 SSOT：[DEPLOY-local.md](DEPLOY-local.md)

## 定位

Linux 微信桌面（Selkies WebRTC 桌面 + Pelorus 桌面 API）与 wx-cli 本地解密查询引擎融合容器。上游 `ninehills/weixin-runtime` 的 **fork + 本地部署定制**（防 DMCA 下线），remote `upstream` 指向上游。

- 运行面：Docker 容器 `weixin-runtime`，`127.0.0.1:3100` (HTTP) / `3101` (HTTPS)，仅回环绑定
- 数据与凭据：`~/.config/weixin-runtime/`（`token` 0600；严禁提交任何密钥/token 进 Git）
- DMCA 兜底：`~/.config/weixin-runtime/image-backup/weixin-runtime-latest.tar.gz`

## 硬约束

1. **端口只绑回环**：微信数据敏感，远程访问一律经 Tailscale/反代，严禁 `0.0.0.0` 暴露。
2. **与 macOS 微信互踢**：Linux 端与 macOS 端同属"电脑"类登录位，同号不可双在线；改动登录态前确认用号策略。
3. **fork 定制最小化**：本仓仅承载部署定制（compose 端口/绑定、`DEPLOY-local.md`、本文件）；上游功能改动先 `git fetch upstream` 合并，不在 fork 里重写上游逻辑。
4. **升级即更新备份**：`docker compose pull && up -d` 后必须重打 image-backup tarball 并更新 DIGEST.txt。
5. 删除走回收站；`.env` 已 gitignore 不得提交。

## 与既有微信栈分工（勿越界）

- `chatlog-local`（:5030/:5031）= macOS 容器实时解密只读查询，日报管道数据源
- `wechat-cua-bridge` = macOS 微信 GUI 后台 CUA 操作
- 本仓 = Docker 内 Linux 微信，统一 HTTP MCP（30 工具）独立运行环境

## 本机 macOS wx-cli 生产源（`wx-cli/`）

- `~/.local/bin/wx` 仅从本仓 `wx-cli/` 源码执行 `cargo build --release` 后以新 inode `install -m 755` 安装，不用外部 release 二进制覆盖（`wx-cli/` 实现 `WX_CONFIG` / `WX_CLI_DIR` 多账号隔离，供 `wx.sh` 与 `social-interaction-hub` 使用）。
- 常驻 daemon 由 LaunchAgent `com.dhammavipassi.wx-cli-account{1,2}` 托管（安装脚本 `wx-cli/scripts/install_macos_daemons.sh`），重启用 `launchctl kickstart -k gui/$(id -u)/<label>`；不要手动以未授权 bash 拉起账号 2 daemon。

## 验收

```bash
docker ps --filter name=weixin-runtime --format '{{.Status}}'   # 含 (healthy)
curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:3100/skill   # 200
docker exec weixin-runtime wx doctor                            # 登录后全 ✓
```
