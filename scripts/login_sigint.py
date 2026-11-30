#!/usr/bin/env python3
"""Prove that Ctrl+C interrupts the browser-login callback wait promptly.

The callback loop tolerates a flood of wrong-state requests by waiting until its deadline, so the
escape hatch matters: this starts `wealthytui auth oauth login` with no token, waits until it is
blocked on the callback, sends SIGINT, and requires the process to exit well before the login
timeout. Both login callers (the subcommand and the first-launch TUI path) run the same wait on
the main thread before the TUI enters raw mode, so SIGINT is what Ctrl+C produces there.
"""

import os
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time

MARKER = "Waiting for the browser callback"
EXIT_BUDGET_SECONDS = 5.0


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def main() -> int:
    if len(sys.argv) != 2:
        print("usage: login_sigint.py <path-to-wealthytui>", file=sys.stderr)
        return 2
    binary = os.path.abspath(sys.argv[1])
    root = tempfile.mkdtemp(prefix="wealthytui-login-sigint-")
    env = os.environ.copy()
    env.update(
        {
            "HOME": root,
            "XDG_CONFIG_HOME": os.path.join(root, "config"),
            "XDG_DATA_HOME": os.path.join(root, "data"),
            # Never launch a real browser; /bin/true accepts the URL and exits.
            "WEALTHYTUI_BROWSER": "/bin/true",
            "WEALTHYTUI_NO_UPDATE_CHECK": "1",
        }
    )
    os.makedirs(env["XDG_CONFIG_HOME"], exist_ok=True)
    os.makedirs(env["XDG_DATA_HOME"], exist_ok=True)

    port = free_port()
    command = [
        binary,
        "auth",
        "oauth",
        "login",
        "--oauth-contact",
        "https://github.com/jonjonjon-afk/WealthyTUI",
        "--oauth-redirect",
        f"http://127.0.0.1:{port}/callback",
        "--login-timeout",
        "120",
    ]

    process = subprocess.Popen(
        command,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        env=env,
        text=True,
        bufsize=1,
        start_new_session=True,
    )
    try:
        deadline = time.time() + 20
        reached = False
        while time.time() < deadline:
            line = process.stdout.readline()
            if not line:
                break
            if MARKER in line:
                reached = True
                break
        if not reached:
            process.kill()
            rest = process.stdout.read()
            print("login never reached the callback wait; output:", file=sys.stderr)
            print(rest, file=sys.stderr)
            return 1

        started = time.time()
        process.send_signal(signal.SIGINT)
        try:
            code = process.wait(timeout=EXIT_BUDGET_SECONDS)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
            print(
                f"Ctrl+C did not end the login wait within {EXIT_BUDGET_SECONDS:g}s",
                file=sys.stderr,
            )
            return 1
        elapsed_ms = (time.time() - started) * 1000
        # A SIGINT-terminated child reports a negative return code on Unix.
        print(f"e2e: Ctrl+C ended the login wait in {elapsed_ms:.0f} ms (exit {code})")
        return 0
    finally:
        if process.poll() is None:
            process.kill()
            process.wait()
        shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())
