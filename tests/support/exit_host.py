"""Exercise shutdown with queued complete and partial mouse reports on a real PTY."""

import fcntl
import os
import pty
import select
import signal
import struct
import subprocess
import sys
import termios
import time


master, slave = pty.openpty()
original = termios.tcgetattr(slave)
fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 120, 0, 0))
environment = dict(os.environ, SHELL="/bin/sh", TERM="xterm-256color")
child = subprocess.Popen(
    [sys.argv[1]], stdin=slave, stdout=slave, stderr=slave,
    env=environment, start_new_session=True,
)
launcher = None
received = bytearray()


def wait_for(expected):
    deadline = time.monotonic() + 8
    while expected not in received:
        assert time.monotonic() < deadline, (expected, bytes(received[-2000:]))
        ready, _, _ = select.select([master], [], [], 0.05)
        if ready:
            data = os.read(master, 65536)
            assert data, "terminal closed before expected output"
            received.extend(data)


try:
    wait_for(b"GRIDLINE")
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 45, 160, 0, 0))
    os.kill(child.pid, signal.SIGWINCH)
    os.write(master, b"\x07q")
    wait_for(b"Exit Gridline")

    # More than one backend read fits in the PTY input queue. Stop on Y while
    # complete packets, the user's observed tails, and a partial packet remain.
    pending = b"y" + b"\x1b[<32;128;28M" * 180 + b"32;128;28M32;128;28M\x1b[<32;"
    assert os.write(master, pending) == len(pending)
    wait_for(b"\x1b[?1049l")
    assert child.wait(timeout=8) == 0
    assert termios.tcgetattr(slave) == original, "terminal attributes were not restored"
    assert received.index(b"\x1b[?1003l") < received.index(b"\x1b[?1049l")
    assert b"\x1b[?2004l" in received

    # Canonical mode hides fragments until Enter. Inspect the actual input queue
    # without waiting for a newline, then put the launcher's terminal mode back.
    probe = termios.tcgetattr(slave)
    probe[3] &= ~(termios.ICANON | termios.ECHO)
    probe[6][termios.VMIN] = 0
    probe[6][termios.VTIME] = 0
    termios.tcsetattr(slave, termios.TCSANOW, probe)
    leftover = os.read(slave, 8192)
    termios.tcsetattr(slave, termios.TCSANOW, original)
    assert not leftover, f"mouse reports leaked to launcher: {leftover!r}"

    # New input after exit must still reach a real launching shell unchanged.
    launcher = subprocess.Popen(
        ["/bin/sh", "-c", 'IFS= read -r value; printf "\\nAFTER_EXIT=<%s>\\n" "$value"'],
        stdin=slave, stdout=slave, stderr=slave, start_new_session=True,
    )
    os.write(master, b"user typed after exit\n")
    wait_for(b"AFTER_EXIT=<user typed after exit>")
    assert launcher.wait(timeout=8) == 0
finally:
    for process in [child, launcher]:
        if process is not None and process.poll() is None:
            os.killpg(process.pid, signal.SIGKILL)
            process.wait()
    os.close(master)
    os.close(slave)
