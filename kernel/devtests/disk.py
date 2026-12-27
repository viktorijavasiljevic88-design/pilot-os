#!/usr/bin/env python3
"""The disk and its driver (sections 4, 5.2, 5.5 and 7.1).

Image: the test program "disk" in the place of history. This script writes
patterns into the disk file before the start. The program reads them from its
pool with a queue of its own, writes other blocks, flushes, and waits for
each answer with WAIT(DEV0). The script compares what it says, and looks into
the file after the PC was stopped. The program also measures how long it takes.

The same image has "card" in the place of net and "watch" in the place of the
door, for card.py, fence.py and others. Here the gate stays closed.

    python3 kernel/devtests/disk.py
"""

import random
import re
import struct
import time

from pc import Pc, build, run_test

PLACES = ["screen=hello", "history=disk", "door=watch", "net=card"]

# Places on the disk, in blocks of 4 KB, as in kernel/testprogs/disk/src/main.rs.
BLOCK = 4096
ORDERS = 65 * 256  # the first block of the second partition
SMALL = ORDERS + 1
BIG = ORDERS + 256
WRITTEN = ORDERS + 1024
ROUNDS = ORDERS + 1056
BIG_WRITTEN = ORDERS + 3072
BIG_LEN = 256 << 10
MASK = (1 << 64) - 1


def write_block(pc, block, data):
    with open(pc.run / "disk.img", "r+b") as file:
        file.seek(block * BLOCK)
        file.write(data)


def read_block(pc, block, length=BLOCK):
    with open(pc.run / "disk.img", "rb") as file:
        file.seek(block * BLOCK)
        return file.read(length)


def orders(pc, kind, address=0, rounds=0):
    """Tells the test program "disk" what to do; the kinds are listed in its source. Before `pc.start()`."""
    write_block(pc, ORDERS, struct.pack("<8sQQQ", b"ORDERS", kind, address, rounds))


def rounds(pc, start=0, count=0, seconds=10):
    """The rounds of the driver that were right, after the position `start` on COM1: [(number, what world 0 had counted to)].

    Waits until there are `count` of them, but not longer than `seconds`.
    """
    end = time.time() + seconds
    while True:
        found = re.findall(r"^history: round (\d+): ok, world 0 has counted to (\d+)$", pc.text()[start:], re.M)
        if len(found) >= count or time.time() > end:
            return [(int(number), int(counted)) for number, counted in found]
        time.sleep(0.05)


def words(data):
    return struct.unpack(f"<{len(data) // 8}Q", data)


def total(data):
    """The sum that the program makes of what it has read."""
    result = 0
    for word in words(data):
        result = (result * 31 + word) & MASK
    return result


def written(block):
    """What the program writes into block `block`."""
    return tuple(((block << 32 | n) * 0x9E37_79B9_7F4A_7C15) & MASK for n in range(BLOCK // 8))


def shown_pages(pc):
    """The page tables that the processor uses now: [(virtual, physical, flags)].

    While a PC sleeps these are the tables of the program that ran last.
    QEMU's flags: X no code, P whole pages, A read, D written, C uncached, T too, U ring 3 may, W write.
    """
    found = re.findall(r"^([0-9a-f]{16}): ([0-9a-f]{16}) (\S+)$", pc.monitor("info tlb"), re.M)
    return [(int(virt, 16), int(phys, 16), flags) for virt, phys, flags in found]


def test(c, options):
    print(f"  the patterns come from the seed {options.seed}")
    dice = random.Random(options.seed)
    small = [dice.randbytes(BLOCK) for _ in range(16)]
    big = [dice.randbytes(BIG_LEN) for _ in range(8)]
    pc = Pc(build("devices", PLACES, options.bad, options.target_dir), options.runs / "a")
    orders(pc, 0)
    for n, data in enumerate(small):
        write_block(pc, SMALL + n, data)
    for n, data in enumerate(big):
        write_block(pc, BIG + 64 * n, data)
    pc.start()
    try:
        c.wait("the driver begins", pc, r"^history: pool .*$", 90)
        said = pc.wait_for(r"^history: pool (0x[0-9a-f]+), (\d+) KB; registers (.*), step (\d+)$", 5)
        registers = [int(at, 16) for at in said.group(3).split()]
        pages = [at // BLOCK for at in registers]
        c.check("StartInfo: a pool of 4 MB at 0x30000000, registers from 0x40000000 on",
                said.group(1) == "0x30000000" and said.group(2) == "4096" and registers[0] == 0x4000_0000 and pages == list(range(pages[0], pages[0] + 4)),
                said.group(0))
        c.wait("the disk starts, and has the size of its file", pc, rf"^history: disk of {(pc.run / 'disk.img').stat().st_size >> 20} MB, features 0x3\d{{8}}$", 5)
        c.wait("the driver comes to the end of its work", pc, r"^history: 256 KB at once: .*$", 60)
        text = pc.text()
        c.check("nothing failed in the driver", "FAILED" not in text and "NO ANSWER" not in text, str(re.findall(r"^.*(?:FAILED|NO ANSWER).*$", text, re.M)[:3]))
        sums = [int(value, 16) for value in re.findall(r"^history: block \d+: sum (0x[0-9a-f]{16})$", text, re.M)]
        c.check("16 blocks were read right", sums == [total(data) for data in small], str(sums[:2]))
        sums = [int(value, 16) for value in re.findall(r"^history: piece \d+: sum (0x[0-9a-f]{16})$", text, re.M)]
        c.check("8 pieces of 256 KB, each in one request, were read right", sums == [total(data) for data in big], str(sums[:2]))
        count = re.search(r"^history: (\d+) requests, woken (\d+) times", text, re.M)
        c.check("each request ended with one interrupt", count is not None and int(count.group(1)) == int(count.group(2)) >= 50, str(count and count.group(0)))
        measured = re.search(r"^history: 4 KB: read (\d+) us, write (\d+) us, write and flush (\d+) us$", text, re.M)
        fast = re.search(r"^history: 256 KB at once: read (\d+) us, (\d+) MB/s, write (\d+) us$", text, re.M)
        c.check("a block behind the end of the disk: the disk says no, and works on", "\nhistory: behind the end of the disk: result 1\n" in text)
        c.check("the times were measured", measured is not None and fast is not None)
        print("        " + " | ".join(line.group(0)[9:] for line in (measured, fast) if line))

        c.check("the driver goes on in small rounds", len(rounds(pc, 0, 5)) >= 5, pc.text()[-300:])
        memory = pc.memory_lines()
        c.check("a MEM line for each pool, 4 MB long", all(memory.get(name, (0, 0))[1] == 4 << 20 for name in ("pool history", "pool net")), str(memory))

        # The MSI-X tables (7.1): memory bar 1 of QEMU's devices, 16 bytes for each entry. The kernel writes them, for both devices.
        for name, device, vector in (("disk", 2, 0x30), ("card", 3, 0x31)):
            control, table = pc.settings(device, 0x98) >> 16, pc.settings(device, 0x14) & ~0xF
            entries = (control & 0x7FF) + 1
            found = [int(word, 16) for word in re.findall(r" 0x([0-9a-f]{8})", pc.monitor(f"xp /{4 * entries}xw {table:#x}"))]
            c.check(f"MSI-X of the {name} is on: entry 0 rings vector {vector:#x}, every other entry is masked",
                    control >> 14 == 0b10 and entries >= 2 and found[:4] == [0xFEE0_0000, 0, vector, 0] and [word & 1 for word in found[7::4]] == [1] * (entries - 1),
                    f"{control:#x} {found}")
        # Who sees what. QEMU shows the page tables of the program that ran
        # last. Right after a round that is history, but now and then the
        # screen has just written its line. Then the next round is as good.
        table = pc.settings(2, 0x14) & ~0xF
        for _ in range(20):
            rounds(pc, pc.here(), 1)
            pc.monitor("stop")
            shown = shown_pages(pc)
            pc.monitor("cont")
            own = [page for page in shown if "U" in page[2]]
            if any(virt == 0x3000_0000 for virt, _, _ in own):
                break
        pool = [(virt, phys) for virt, phys, _ in own if 0x3000_0000 <= virt < 0x4000_0000]
        at = memory["pool history"][0]
        c.check("the driver sees its pool, all of it, and nothing more there", pool == [(0x3000_0000 + n * BLOCK, at + n * BLOCK) for n in range(1024)], f"{len(pool)} pages, {pool[:2]}")
        seen = [(virt, phys, flags) for virt, phys, flags in own if 0x4000_0000 <= virt < 0x5000_0000]
        c.check("the driver sees four pages of registers, uncached, not runnable",
                len(seen) == 4 and all("X" in flags and "C" in flags and "T" in flags and "W" in flags for _, _, flags in seen), str(seen))
        c.check("the page with the MSI-X table is seen by the kernel only",
                [phys for _, phys, flags in shown if phys == table and "U" not in flags] == [table] and table not in [phys for _, phys, _ in own], f"{table:#x}: {seen}")
        c.check("no page of the other pool or of the IOMMU is seen by the driver",
                not [phys for _, phys, _ in own if memory["pool net"][0] <= phys < memory["pool net"][0] + (4 << 20) or phys >> 16 == 0xFED9])
        c.check("the PC did not stop", "THE PC STOPS" not in pc.text())
        last = rounds(pc)[-1][0]
    finally:
        pc.stop()

    # The power is off. What was flushed is in the file, and nothing else has changed.
    c.check("16 blocks were written right", all(words(read_block(pc, WRITTEN + n)) == written(WRITTEN + n) for n in range(16)))
    c.check("8 pieces of 256 KB, each in one request, were written right",
            words(read_block(pc, BIG_WRITTEN, 8 * BIG_LEN)) == tuple(word for n in range(512) for word in written(BIG_WRITTEN + n)))
    c.check("the block of the rounds is that of one of the last rounds", words(read_block(pc, ROUNDS)) in [written(ROUNDS + n) for n in range(last, last + 4)])
    c.check("the blocks that were only read are as they were",
            all(read_block(pc, SMALL + n) == data for n, data in enumerate(small)) and all(read_block(pc, BIG + 64 * n, BIG_LEN) == data for n, data in enumerate(big)))


if __name__ == "__main__":
    run_test("disk", test)
