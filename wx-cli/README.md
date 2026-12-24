# wx-cli

macOS 生产二进制 `~/.local/bin/wx` 的源码仓，`social-interaction-hub` 与 `wx.sh` 实时链路共用。

## 配置解析优先级

1. `WX_CONFIG` 非空时加载该路径的 `config.json`。
2. 依次查找当前工作目录、可执行文件所在目录、`cli_dir()` 下的 `config.json`。
3. `cli_dir()` 为 `WX_CLI_DIR`（非空时）或 `$HOME/.wx-cli`；`daemon.sock`、`daemon.pid`、`daemon.log`、`daemon.lock`、`cache/`、`shard-meta.json` 均写入 `cli_dir()`。

调用方按账号传入隔离配置：
- 账号 1：`WX_CONFIG=~/.wx-cli-account1/config.json`、`WX_CLI_DIR=~/.wx-cli-account1`（实时容器 `com.tencent.xinWeChat.test270353`）
- 账号 2：`WX_CONFIG=~/.wx-cli-account2/config.json`、`WX_CLI_DIR=~/.wx-cli-account2`（主容器 `com.tencent.xinWeChat` 内当前登录账号）

## 安装与常驻托管

二进制只从本目录源码构建，以新 inode 安装到 `~/.local/bin/wx`：

```bash
cd ~/Github_projects/weixin-runtime/wx-cli
cargo test
cargo build --release
install -m 755 target/release/wx "$HOME/.local/bin/wx"
bash scripts/install_macos_daemons.sh
```

常驻 LaunchAgent `com.dhammavipassi.wx-cli-account{1,2}` 通过 `scripts/macos_daemon_launcher.py` 以 `miniconda3/bin/python3` 作为根可执行文件启动并 `execve` 进入前台 `WX_DAEMON_MODE=1`。`miniconda3/bin/python3` 持有 macOS `System Policy AppData` 对主微信容器的读取授权，保证 launchd 重启或崩溃拉起后仍能读取源库；该路径可用环境变量 `WX_TCC_PYTHON` 覆盖。

常用运维命令：

```bash
launchctl kickstart -k gui/$(id -u)/com.dhammavipassi.wx-cli-account1
launchctl kickstart -k gui/$(id -u)/com.dhammavipassi.wx-cli-account2
bash ~/Github_projects/Skill-Studio/skills/wechat/scripts/wx.sh --account 1 cli sessions -n 1
bash ~/Github_projects/Skill-Studio/skills/wechat/scripts/wx.sh --account 2 cli sessions -n 1
```
