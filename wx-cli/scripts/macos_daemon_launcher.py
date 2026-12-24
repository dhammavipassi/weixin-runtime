#!/usr/bin/env python3
"""Start wx-daemon in foreground mode under a container-authorized interpreter."""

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
