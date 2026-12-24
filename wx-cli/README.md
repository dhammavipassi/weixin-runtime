# wx-cli（本机双账号生产源）

本目录是 macOS 生产二进制 `~/.local/bin/wx` 的**唯一源码与安装来源**（`social-interaction-hub`、`wx.sh` 实时链路共用）。

## 多账号配置契约

- `WX_CONFIG`：指定 `config.json` 路径（最高优先级）。
- `WX_CLI_DIR`：指定 daemon 状态目录，包含 `daemon.sock`、`daemon.pid`、`daemon.log`、`daemon.lock`、`cache/` 与 `shard-meta.json`；同时作为未设置 `WX_CONFIG` 时的 `config.json` 查找目录。
- 两者未设置时回落到 `$HOME/.wx-cli`。`wx.sh --account 1|2` 分别传入 `~/.wx-cli-account1` 与 `~/.wx-cli-account2`，因此两账号的配置、socket、日志与解密缓存完全隔离。

## 为什么不能用上游 release 资产覆盖 `~/.local/bin/wx`

上游 `jackwener/wx-cli-again` 官方 `v0.6.4` release 不包含本仓的 `WX_CONFIG` / `WX_CLI_DIR` 补丁。2026-12-23 10:12 用官方资产覆盖 `~/.local/bin/wx` 后，`wx.sh` 设置的账号环境变量被忽略，两个账号的轮询全部落到默认 `~/.wx-cli` 的旧容器，造成 `social-interaction-hub` 持续 ingest 失败。后续升级上游新功能时，必须在本仓合并代码后从源码构建安装，严禁直接下载 release 二进制覆盖。

## 构建、安装与 macOS 托管

```bash
cd ~/Github_projects/weixin-runtime/wx-cli
cargo test
cargo build --release
# 必须用新 inode 覆盖安装：macOS 原地覆盖同一 inode 会触发内核签名缓存杀死进程
install -m 755 target/release/wx "$HOME/.local/bin/wx"

# 安装并启动账号 1/2 的 LaunchAgent（KeepAlive 自动恢复）
bash scripts/install_macos_daemons.sh
```

### macOS System Policy 说明

主容器 `com.tencent.xinWeChat` 受 macOS `System Policy AppData` 保护。LaunchAgent 若以 `/bin/bash` 这类 Apple platform binary 作为 `ProgramArguments[0]`，内核会拒绝其访问容器（`EPERM` / `Operation not permitted`）。因此 `scripts/install_macos_daemons.sh` 生成的 LaunchAgent 使用已获容器授权的 Python（默认 `~/miniconda3/bin/python3`，可用 `WX_TCC_PYTHON` 覆盖）作为根可执行文件，经 `scripts/macos_daemon_launcher.py` 设置 `WX_DAEMON_MODE=1` 后 `execve` 到前台 `wx`。这样重启或崩溃自动重拉后依然保留 TCC 容器授权，同时保留 `wx daemon stop` 的正常停机语义。
