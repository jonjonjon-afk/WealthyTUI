#!/usr/bin/env python3
"""Drive the TUI through a PTY and prove the terminal is restored on quit and on panic.

tmux is not installed in this environment. AGENTS.md allows a PTY-based check in that case; this
script uses only the Python standard library (no new Rust dependencies).

Checks, on the raw byte stream from the child:
  * enter alternate screen   ESC[?1049h
  * leave alternate screen   ESC[?1049l
  * enable mouse capture     ESC[?1000h
  * disable mouse capture    ESC[?1000l
and, for the panic run, exit code 101 plus the panic message.

Exit status is 0 when every check passes, 1 otherwise.
"""

from __future__ import annotations

import fcntl
import os
import pty
import select
import struct
import sys
import tempfile
import termios
import time

ENTER_ALT = b"\x1b[?1049h"
LEAVE_ALT = b"\x1b[?1049l"
MOUSE_ON = b"\x1b[?1000h"
MOUSE_OFF = b"\x1b[?1000l"
MARKER = b"WealthyTUI"


def run(argv: list[str], extra_env: dict[str, str], keys: bytes, timeout: float = 10.0):
    env = os.environ.copy()
    env.update(extra_env)
    env.setdefault("TERM", "xterm-256color")

    pid, fd = pty.fork()
    if pid == 0:  # child
        try:
            os.execvpe(argv[0], argv, env)
        finally:
            os._exit(127)

    # 110 columns x 100 rows, the primary target size.
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 100, 110, 0, 0))

    output = bytearray()
    sent = False
    status = None
    deadline = time.monotonic() + timeout

    while time.monotonic() < deadline:
        readable, _, _ = select.select([fd], [], [], 0.05)
        if readable:
            try:
                chunk = os.read(fd, 65536)
            except OSError:
                chunk = b""
            if chunk:
                output += chunk
                if not sent and MARKER in output:
                    os.write(fd, keys)
                    sent = True
            else:
                break
        done, wait_status = os.waitpid(pid, os.WNOHANG)
        if done:
            status = wait_status
            # Drain anything the child wrote before exiting.
            while True:
                readable, _, _ = select.select([fd], [], [], 0.05)
                if not readable:
                    break
                try:
                    chunk = os.read(fd, 65536)
                except OSError:
                    break
                if not chunk:
                    break
                output += chunk
            break

    if status is None:
        os.kill(pid, 9)
        _, status = os.waitpid(pid, 0)
    os.close(fd)
    return bytes(output), status, sent


def exit_code(status: int) -> int:
    return os.waitstatus_to_exitcode(status)


def report(name: str, argv: list[str], extra_env: dict[str, str], keys: bytes, expect_code: int, expect_panic: bool) -> bool:
    output, status, sent = run(argv, extra_env, keys)
    code = exit_code(status)
    checks = {
        "alt_screen_on": ENTER_ALT in output,
        "alt_screen_off": LEAVE_ALT in output,
        "mouse_on": MOUSE_ON in output,
        "mouse_off": MOUSE_OFF in output,
        "restore_after_enter": output.find(LEAVE_ALT) > output.find(ENTER_ALT) >= 0,
        "marker": MARKER in output,
        "exit_code": code == expect_code,
    }
    if expect_panic:
        checks["panic_message"] = b"deliberate panic" in output
    else:
        checks["quit_key_seen"] = sent
    ok = all(checks.values())
    print(f"{name}: {'ok' if ok else 'FAIL'} exit={code}")
    print("  " + " ".join(f"{key}={'yes' if value else 'no'}" for key, value in checks.items()))
    if not ok:
        print("  --- captured bytes (repr, first 1200) ---")
        print("  " + repr(output[:1200]))
    return ok


def main() -> int:
    binary = sys.argv[1] if len(sys.argv) > 1 else "target/debug/wealthytui"
    scratch = tempfile.mkdtemp(prefix="wealthytui-pty-")
    argv = [binary, "--source", "mock", "--db", os.path.join(scratch, "pty.sqlite3"), "--no-icons"]

    normal = report("normal quit (Ctrl+C)", argv, {}, b"\x03", expect_code=0, expect_panic=False)
    panic = report(
        "panic restore",
        argv,
        {"WEALTHYTUI_TEST_PANIC": "1"},
        b"",
        expect_code=101,
        expect_panic=True,
    )
    return 0 if normal and panic else 1


if __name__ == "__main__":
    raise SystemExit(main())
