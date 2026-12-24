#!/usr/bin/env bash
# Install per-account wx-cli LaunchAgents on macOS.
# ProgramArguments[0] is a non-platform Python interpreter already granted
# access to WeChat containers so restart-safe daemon respawns pass System Policy.
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
WX_BIN="${WX_BIN:-$HOME/.local/bin/wx}"
TCC_PYTHON="${WX_TCC_PYTHON:-$HOME/miniconda3/bin/python3}"
LAUNCH_AGENTS_DIR="${HOME}/Library/LaunchAgents"

for required in "$WX_BIN" "$TCC_PYTHON"; do
  if [ ! -x "$required" ]; then
    echo "not executable: $required" >&2
    exit 1
  fi
done

mkdir -p "$LAUNCH_AGENTS_DIR"
uid="$(id -u)"

for account in 1 2; do
  cli_dir="$HOME/.wx-cli-account${account}"
  label="com.dhammavipassi.wx-cli-account${account}"
  plist="$LAUNCH_AGENTS_DIR/${label}.plist"
  [ -f "$cli_dir/config.json" ] || { echo "missing config: $cli_dir/config.json" >&2; exit 1; }

  if launchctl print "gui/${uid}/${label}" >/dev/null 2>&1; then
    launchctl bootout "gui/${uid}/${label}" || true
    sleep 1
  fi

  # Stop any unmanaged daemon before the LaunchAgent takes ownership of the socket.
  WX_CONFIG="$cli_dir/config.json" WX_CLI_DIR="$cli_dir" "$WX_BIN" daemon stop >/dev/null 2>&1 || true

  python3 - "$plist" "$label" "$TCC_PYTHON" "$SCRIPT_DIR/macos_daemon_launcher.py" "$WX_BIN" "$cli_dir" <<'PY'
import plistlib, sys

plist_path, label, py, launcher, wx_bin, cli_dir = sys.argv[1:7]
doc = {
    "Label": label,
    "ProgramArguments": [
        py,
        launcher,
        "--wx-bin", wx_bin,
        "--cli-dir", cli_dir,
    ],
    "EnvironmentVariables": {
        "HOME": str(__import__("pathlib").Path.home()),
        "PATH": "/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin",
    },
    "RunAtLoad": True,
    "KeepAlive": {"SuccessfulExit": False},
    "ThrottleInterval": 10,
    "WorkingDirectory": cli_dir,
    "StandardOutPath": cli_dir + "/daemon.log",
    "StandardErrorPath": cli_dir + "/daemon.log",
}
with open(plist_path, "wb") as fh:
    plistlib.dump(doc, fh)
PY
  chmod 644 "$plist"
  launchctl bootstrap "gui/${uid}" "$plist"
  echo "installed and loaded $label"
done
