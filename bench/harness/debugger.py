"""A program of the floor that breaks: a test writes over its code from outside.

    crash(pc, "port")

This is what a fault of the memory could do, or a mistake in the program. It
uses QEMU's port for debuggers (gdb), which is opened only for this, so the
command of the contract (15.3) stays as it is. Everything in the PC stands
still while the debugger is connected.
"""

import socket
import struct
import time

from .serial import TimedOut
from .testing import Failed

BASE = 0x40_0000                # where the memory of every program of the floor begins (contract, 6.1)
FORBIDDEN = bytes.fromhex("0f0b")   # `ud2`: no program may do this, so it is stopped at once
PACKET = 1024                   # QEMU takes no longer packets than 4096 letters


class Debugger:
    """The few words of gdb's protocol that are needed here."""

    def __init__(self, where):
        end = time.monotonic() + 5.0
        while not where.exists() and time.monotonic() < end:
            time.sleep(0.02)
        self.link = socket.socket(socket.AF_UNIX)
        self.link.settimeout(30.0)
        self.link.connect(str(where))

    def ask(self, text):
        self.link.sendall(b"$%s#%02x" % (text.encode(), sum(text.encode()) & 0xFF))
        while self._byte() != b"$":
            pass
        answer = b""
        while (byte := self._byte()) != b"#":
            answer += byte
        self._byte(), self._byte()                      # the sum
        self.link.sendall(b"+")
        if answer != b"OK":
            raise Failed(f"QEMU's debugger answers {answer!r} to {text[:40]!r}")

    def _byte(self):
        if not (byte := self.link.recv(1)):
            raise Failed("QEMU has closed the port of its debugger")
        return byte


def code_of(file):
    """Where the code of a program stands in its memory: (place, length)."""
    first, = struct.unpack_from("<Q", file, 32)
    size, count = struct.unpack_from("<HH", file, 54)
    for at in range(first, first + size * count, size):
        kind, flags, _, address, _, length = struct.unpack_from("<IIQQQQ", file, at)
        if kind == 1 and flags & 1:                     # it is loaded, and it may run
            return address - BASE, length
    raise Failed("this program has no code")


def crash(pc, name):
    """Breaks this program at the next thing that it does. The caller must give it something to do."""
    place, length = code_of((pc.image / "parts" / name).read_bytes())
    where = pc.run / "gdb.sock"
    pc.qmp.command("human-monitor-command", {"command-line": f"gdbserver unix:{where},server=on,wait=off"})
    debugger = Debugger(where)
    debugger.ask("Qqemu.PhyMemMode:1")
    start, piece = pc.mem_lines()[name][0] + place, FORBIDDEN * (PACKET // 2)
    for at in range(start, start + length, PACKET):
        debugger.ask(f"M{at:x},{PACKET:x}:{piece.hex()}")
    debugger.ask("Qqemu.PhyMemMode:0")
    debugger.ask("D")                                   # and everything goes on
    debugger.link.close()
    pc.qmp.command("human-monitor-command", {"command-line": "gdbserver none"})


def must_start_again(pc, name, limit=5.0):
    """The kernel has seen that this program broke, and has started it again."""
    try:
        return pc.com1.wait(rf"^RESET {name}: ", limit)
    except TimedOut as late:
        raise Failed(f"the kernel must start {name} again after a fault: {late}") from None
