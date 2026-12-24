#!/usr/bin/env python3
"""Launch wx-daemon in the foreground under a LaunchAgent root process.

macOS System Policy (kTCCServiceSystemPolicyAppDataDetailed) checks the
LaunchAgent's root executable when reading another app's container. Apple
platform binaries such as /bin/bash cannot be granted this consent, whereas
the user Python interpreter that runs the vault refresh is already granted.
Running this script as ProgramArguments[1] with ProgramArguments[0] set to
that interpreter and then execve()ing wx keeps the daemon on the foreground
path (clean SIGTERM handling, socket/pid cleanup, single-instance lock) while
preserving the LaunchAgent's TCC attribution across execve.
"""

from __future__ import annotations

import argparse
import os
from pathlib import Path


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--wx-bin", required=True)
    parser.add_argument("--cli-dir", required=True)
    args = parser.parse_args()

    wx_bin = str(Path(args.wx_bin).expanduser().resolve())
    cli_dir = str(Path(args.cli_dir).expanduser().resolve())
    env = dict(os.environ)
    env["WX_CLI_DIR"] = cli_dir
    env["WX_CONFIG"] = os.path.join(cli_dir, "config.json")
    env["WX_DAEMON_MODE"] = "1"
    os.execve(wx_bin, [wx_bin], env)


if __name__ == "__main__":
    main()
