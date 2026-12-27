"""A way to change a PC from outside: QEMU's port for debuggers (gdb).

`at_kernel_start(pc)` holds a PC at the first instruction of the kernel. A
test can then write to the memory and to the devices of the PC, as a firmware
could have done, and let it go on. Used by left_on.py and kernel_refuses.py.

Python standard library only; no gdb is needed.
"""

import socket
import struct
import time

from pc import Failed

SETTINGS = 0xE000_0000  # where the firmware shows the settings of PCI bus 0: 4 KB for each function


class Debugger:
    """The few words of the protocol of gdb that are needed here. The PC stands still while it is connected."""

    def __init__(self, path):
        end = time.time() + 5
        while not path.exists() and time.time() < end:
            time.sleep(0.05)
        self.link = socket.socket(socket.AF_UNIX)
        self.link.settimeout(90)
        self.link.connect(str(path))

    def send(self, text):
        self.link.sendall(b"$%s#%02x" % (text.encode(), sum(text.encode()) & 0xFF))

    def byte(self):
        found = self.link.recv(1)
        if not found:
            raise Failed("QEMU has ended while the debugger was connected")
        return found

    def answer(self):
        """The next packet from QEMU, without its frame."""
        while self.byte() != b"$":
            pass
        text = b""
        while (found := self.byte()) != b"#":
            text += found
        self.byte(), self.byte()  # the sum
        self.link.sendall(b"+")
        return text.decode()

    def ask(self, text, wanted="OK"):
        self.send(text)
        answer = self.answer()
        if wanted is not None and answer != wanted:
            raise Failed(f"QEMU answers {answer!r} to {text[:40]!r}")
        return answer

    def write(self, at, data):
        """Bytes to a physical address: memory, or the registers of a device."""
        for n in range(0, len(data), 1024):  # QEMU takes no longer packets than 4096 letters
            piece = data[n:n + 1024]
            self.ask(f"M{at + n:x},{len(piece):x}:{piece.hex()}")

    def write32(self, at, value):
        self.write(at, struct.pack("<I", value))

    def write64(self, at, value):
        self.write(at, struct.pack("<Q", value))

    def read32(self, at):
        return struct.unpack("<I", bytes.fromhex(self.ask(f"m{at:x},4", None)))[0]


def option(run):
    """The option for QEMU that opens the port, for `Pc(..., extra=option(run))`."""
    return ["-gdb", f"unix:{run / 'gdb.sock'},server=on,wait=off"]


def at_kernel_start(pc, change):
    """Holds the PC `pc` before the kernel's first instruction, calls `change(debugger)`, and lets it go on."""
    start = struct.unpack_from("<Q", (pc.image / "parts" / "kernel").read_bytes(), 24)[0]  # from the head of the ELF file
    debugger = Debugger(pc.run / "gdb.sock")
    debugger.ask(f"Z1,{start:x},1")
    debugger.send("c")
    stopped = debugger.answer()
    if not stopped.startswith("T05") or "Pilot OS kernel" in pc.text():
        raise Failed(f"the PC does not stand at the start of the kernel: {stopped}")
    debugger.ask("Qqemu.PhyMemMode:1")
    result = change(debugger)
    debugger.ask("Qqemu.PhyMemMode:0")
    debugger.ask(f"z1,{start:x},1")
    debugger.ask("D")
    return result
