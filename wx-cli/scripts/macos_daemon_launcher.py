#!/usr/bin/env python3
"""Start wx-daemon in foreground mode under a container-authorized interpreter."""

from __future__ import annotations

import argparse
import errno
import fcntl
import json
import os
import signal
import time
from pathlib import Path

LOCK_TIMEOUT_S = 20.0


def _try_lock(lock_path: Path):
    handle = open(lock_path, "a+")
    try:
        fcntl.flock(handle.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        return handle
    except OSError as exc:
        handle.close()
        if exc.errno in (errno.EWOULDBLOCK, errno.EAGAIN):
            return None
        raise


def _pid_exists(pid: int) -> bool:
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True


def _acquire_after_stale_exit(cli_dir: Path):
    lock_path = cli_dir / "daemon.lock"
    pid_path = cli_dir / "daemon.pid"
    deadline = time.monotonic() + LOCK_TIMEOUT_S
    while True:
        handle = _try_lock(lock_path)
        if handle is not None:
            handle.close()
            return
        if time.monotonic() >= deadline:
            raise RuntimeError(f"daemon lock still held after {LOCK_TIMEOUT_S:.0f}s: {lock_path}")
        try:
            pid = int(json.loads(pid_path.read_text())["pid"])
        except (OSError, ValueError, KeyError, TypeError):
            pid = None
        if pid and _pid_exists(pid):
            try:
                os.kill(pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
        time.sleep(0.3)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--wx-bin", required=True)
    parser.add_argument("--cli-dir", required=True)
    args = parser.parse_args()

    wx_bin = str(Path(args.wx_bin).expanduser().resolve())
    cli_dir = Path(args.cli_dir).expanduser().resolve()
    cli_dir.mkdir(parents=True, exist_ok=True)
    _acquire_after_stale_exit(cli_dir)

    env = dict(os.environ)
    env["WX_CLI_DIR"] = str(cli_dir)
    env["WX_CONFIG"] = str(cli_dir / "config.json")
    env["WX_DAEMON_MODE"] = "1"
    os.execve(wx_bin, [wx_bin], env)


if __name__ == "__main__":
    main()
