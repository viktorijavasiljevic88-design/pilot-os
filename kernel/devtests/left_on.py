#!/usr/bin/env python3
"""The firmware has left the IOMMU on (section 4, kernel step 5).

Image: that of disk.py. The firmware of QEMU never leaves it on. So this test
plays such a firmware: it holds the PC at the first instruction of the kernel
and switches the IOMMU on, with tables that let nearly every device reach all
memory, and with its queue of commands in use. Two devices ask for what they
may not. The IOMMU of QEMU has room for one fault only, so it notes that it
has lost one, and from then on it writes nothing down.

Then the kernel goes on. It must switch all this off, build its own fence, and
throw the old faults away. The last part shows why: when the driver of the
disk makes a mistake later, the kernel must see it.

    python3 kernel/devtests/left_on.py
"""

import struct

from debugger import SETTINGS, at_kernel_start, option
from disk import PLACES, orders
from pc import Pc, build, run_test

IOMMU = 0xFED9_0000  # where QEMU has it
COMMAND, STATUS, ROOT, EMPTY_CONTEXTS, FAULTS, QUEUE_HEAD, QUEUE_TAIL, QUEUE, EMPTY_CACHE = 0x18, 0x1C, 0x20, 0x28, 0x34, 0x80, 0x88, 0x90, 0xF8
TABLES = 0x3800_0000  # free memory that no program of this image gets
FORBIDDEN = 0x1234_5000  # the same
DISK, OTHER = 2, 4  # their numbers on PCI bus 0
OTHER_DEVICE = ["-device", f"virtio-scsi-pci,addr={OTHER},disable-legacy=on,iommu_platform=on"]  # the kernel has no use for it


def asks_in_vain(debugger, device):
    """Gives a virtio device a queue and tells it to look there. The IOMMU does not know the device and refuses it."""
    settings = SETTINGS + (device << 15)
    debugger.write32(settings + 4, 6)  # it answers in memory, and has bus mastering
    registers = debugger.read32(settings + 0x20) & ~0xF | debugger.read32(settings + 0x24) << 32
    for at, value in ((0x14, "<B0"), (0x14, "<B1"), (0x14, "<B3"),  # reset, "seen", "has a driver"
                      (0x08, "<I1"), (0x0C, "<I3"), (0x14, "<B11"),  # features 32 and 33, "they fit"
                      (0x16, "<H0"), (0x20, "<I%d" % TABLES), (0x28, "<I%d" % TABLES), (0x30, "<I%d" % TABLES), (0x1C, "<H1"),  # queue 0
                      (0x14, "<B15"), (0x3000, "<H0")):  # "it runs", and the word to look
        debugger.write(registers + at, struct.pack(value[:2], int(value[2:])))


def firmware_leaves_it_on(debugger):
    """Switches the IOMMU on as a firmware could. Gives its status, what its queue has written, how far the queue is, and what it notes about faults."""
    root, contexts, queue, note = (TABLES + n * 4096 for n in range(4))
    # Bus 0 has a table; in it every function but two goes through as it is (kind 2, three levels, domain 9).
    debugger.write(root, struct.pack("<QQ", contexts | 1, 0) + bytes(4080))
    debugger.write(contexts, b"".join(struct.pack("<QQ", 2 << 2 | 1, 9 << 8 | 1) if function >> 3 not in (DISK, OTHER) else bytes(16) for function in range(256)))
    debugger.write(queue, struct.pack("<QQ", 0x1234 << 32 | 1 << 5 | 5, note))  # one command: write 0x1234 to `note`
    debugger.write64(note, 0)
    debugger.write64(IOMMU + ROOT, root)
    debugger.write32(IOMMU + COMMAND, 1 << 30)
    debugger.write64(IOMMU + EMPTY_CONTEXTS, 1 << 63 | 1 << 61)
    debugger.write64(IOMMU + EMPTY_CACHE, 1 << 63 | 1 << 60)
    debugger.write64(IOMMU + QUEUE, queue)
    debugger.write32(IOMMU + COMMAND, 1 << 26)
    debugger.write64(IOMMU + QUEUE_TAIL, 16)
    debugger.write32(IOMMU + COMMAND, 1 << 31 | 1 << 26)
    asks_in_vain(debugger, DISK)
    asks_in_vain(debugger, OTHER)
    return [debugger.read32(at) for at in (IOMMU + STATUS, note, IOMMU + QUEUE_HEAD, IOMMU + FAULTS)]


def test(c, options):
    run = options.runs / "a"
    pc = Pc(build("devices", PLACES, options.bad, options.target_dir), run, extra=option(run) + OTHER_DEVICE)
    orders(pc, 2, FORBIDDEN, rounds=4)
    pc.start()
    try:
        status, note, head, faults = at_kernel_start(pc, firmware_leaves_it_on)
        c.check("the test has switched the IOMMU on, and its queue works", (status, note, head) == (0xC400_0000, 0x1234, 16), f"{status:#x} {note:#x} {head}")
        c.check("it has noted one fault and lost another", faults & 3 == 3, f"{faults:#x}")
        c.wait("the kernel starts all the same", pc, r"^kernel ready", 30)
        status, queue = (int(pc.monitor(f"xp /1xw {IOMMU + at:#x}").split()[-1], 16) for at in (STATUS, QUEUE_HEAD))
        c.check("it translates, and the queue is off", (status, queue) == (0xC000_0000, 0), f"{status:#x} {queue:#x}")
        root = int(pc.monitor(f"xp /1xg {IOMMU + ROOT:#x}").split()[-1], 16)
        c.check("the tables are the kernel's", root != TABLES and struct.unpack("<Q", pc.memory(root, 8))[0] & 1 == 1, hex(root))
        c.check("the other device has no bus mastering any more", pc.settings(OTHER, 4) >> 2 & 1 == 0)
        c.wait("the disk works behind the new fence", pc, r"^history: round 4: ok", 10)
        c.check("nothing went wrong", "SHUT OUT" not in pc.text() and "PCI function" not in pc.text())
        c.wait("a mistake of the disk's driver is seen at once", pc,
               rf"^THE PC STOPS: the disk wanted to write to page {FORBIDDEN:#x}, and the IOMMU refused it \(reason 5\)$", 5)
    finally:
        pc.stop()


if __name__ == "__main__":
    run_test("left_on", test)
