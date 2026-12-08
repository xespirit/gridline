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
fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 120, 0, 0))
environment = dict(os.environ, SHELL="/bin/sh", TERM="xterm-256color")
child = subprocess.Popen(
    [sys.argv[1]], stdin=slave, stdout=slave, stderr=slave,
    env=environment, start_new_session=True,
)
os.close(slave)
received = bytearray()
pending = bytearray()


def wait_for(expected):
    deadline = time.monotonic() + 8
    while expected not in pending:
        assert time.monotonic() < deadline, (expected, bytes(pending[-1500:]))
        ready, _, _ = select.select([master], [], [], 0.05)
        if ready:
            data = os.read(master, 65536)
            assert data, "desktop closed before expected output"
            pending.extend(data)
            received.extend(data)
    end = pending.index(expected) + len(expected)
    del pending[:end]


def move(column, row, modifiers=0):
    os.write(master, f"\x1b[<{35 + modifiers};{column};{row}M".encode())


try:
    wait_for(b"GRIDLINE")
    os.write(master, b"\x071\x07f\x07t\x07t\x07\t")
    wait_for(b"3 Terminal")
    move(72, 11)
    wait_for(b"\x1b]22;ew-resize\x1b\\")
    move(72, 12)
    move(30, 15)
    wait_for(b"\x1b]22;\x1b\\")
    assert received.count(b"\x1b]22;ew-resize\x1b\\") == 1
    move(21, 4)
    wait_for(b"\x1b]22;move\x1b\\")
    move(21, 4, 4)
    wait_for(b"\x1b]22;ns-resize\x1b\\")
    move(1, 38)
    wait_for(b"\x1b]22;nesw-resize\x1b\\")
    move(1, 4)
    wait_for(b"\x1b]22;nwse-resize\x1b\\")
    os.write(master, b"\x1b[<0;21;4M")
    wait_for(b"\x1b]22;move\x1b\\")
    os.write(master, b"\x1b[<32;24;4M\x1b[<0;24;4m")
    # A terminal diff can position the cursor between "Window" and "moved".
    wait_for(b"moved")
    move(30, 15)
    wait_for(b"\x1b]22;\x1b\\")
    os.write(master, b"\x1b[<8;21;10M")
    wait_for(b"\x1b]22;move\x1b\\")
    os.write(master, b"\x1b[<40;26;12M\x1b[<8;26;12m")
    wait_for(b"moved")
    os.write(master, b"\x07q")
    wait_for(b"Exit Gridline")
    wait_for(b"\x1b]22;\x1b\\")
    resets_before_exit = received.count(b"\x1b]22;\x1b\\")
    os.write(master, b"y")
    wait_for(b"\x1b[?1049l")
    assert child.wait(timeout=8) == 0
    assert received.count(b"\x1b]22;\x1b\\") == resets_before_exit + 1
    assert received.rfind(b"\x1b]22;\x1b\\") < received.rfind(b"\x1b[?1049l")
    assert b"\x1b]22;?" not in received
finally:
    if child.poll() is None:
        os.killpg(child.pid, signal.SIGKILL)
        child.wait()
    os.close(master)
