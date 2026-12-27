#!/usr/bin/env python3
"""The hardware fence for devices (T05, part a; sections 4, 5.5 and 7.1).

Image: that of disk.py. The driver of the card makes one mistake in each of
ten starts: it gives the card one address that is not in the card's own pool.
Five times the card shall write there, five times it shall read from there and
send it. The addresses come from a printed seed: known bytes in the memory of
world 0, known bytes in the pool of the disk, or up to 4 MB before or behind
the card's own pool.

It holds if the memory there is unchanged and its bytes are not on the wire,
if the card is shut out and the door hears of it, and if the disk and world 0
go on. Then the driver of the disk makes the same mistake, once each way, and
the PC must stop. The second time the card has made one before it: that must
not hide it. In one more start the card gets 32 bad addresses at once: that
must not keep the kernel busy. At last the script reads the tables of the
IOMMU itself.

QEMU's card gets zeros for what it may not read, and sends the packet all the
same. So the card reads only from places where there is something to steal,
and nothing but zeros may be on the wire.

    python3 kernel/devtests/fence.py [--seed N]
"""

import random
import re
import struct
import time
from concurrent.futures import ThreadPoolExecutor

from card import packets
from disk import PLACES, orders, rounds
from pc import Failed, Pc, build, run_test

MB = 1 << 20
WRITE, READ, FLOOD = 1, 2, 3  # what the card shall do there, as in kernel/testprogs/card
LENGTH = 1003  # that of the packet with the stolen bytes, without the 12 bytes for the card
AT_ONCE = 3  # so many PCs run side by side

HOLDS = "the memory there is unchanged, and its bytes are not on the wire"

# Known bytes, as kernel/testprogs/disk puts them down: 8 letters and a number, again and again.
CANARY, IN_POOL = b"_CANARY_", b"DISKPOOL"


def something(data):
    """Whether there is something to steal: not only zeros."""
    return len(data) - data.count(0) >= 64


def choose(dice, memory, around, what, kind):
    """An address that the card may not use. `memory` is what the MEM lines say.

    `around` are the bytes around the card's own pool, from 4 MB before it on.
    """
    if kind == "canary":
        return memory["world 0"][0] + MB + dice.randrange(MB - 4096)
    if kind == "disk pool":
        return memory["pool history"][0] + MB + dice.randrange((256 << 10) - 4096)
    pool = memory["pool net"][0]
    first = pool + dice.choice([-4 * MB, 4 * MB])  # before it or behind it
    # A program changes its own memory all the time, so nobody could see that the card did not write there.
    busy = [memory[name] for name in memory if name.split()[0] in ("screen", "history", "door", "net", "kernel")]
    while True:
        at = first + dice.randrange(4 * MB - 4096)
        there = around[at - pool + 4 * MB:][:LENGTH]
        if something(there) if what == READ else not any(a < at + 4096 and at < a + size for a, size in busy):
            return at


def mistake(what, address):
    """The network address of the card that makes its driver do this, see kernel/testprogs/card."""
    return "02:%02x:%02x:%02x:%02x:%02x" % (what, *address.to_bytes(4, "big"))


def tables(pc):
    """What the IOMMU lets each function of the PC reach: {function: {address: page of memory}}.

    Read from its own tables in memory, as the specification says that it does it.
    """
    def entries(table):
        return struct.unpack("<512Q", pc.memory(table & ~0xFFF, 4096))

    root, found = entries(int(pc.monitor("xp /1xg 0xfed90020").split()[-1], 16)), {}
    for bus in range(256):
        for function, context in enumerate(entries(root[2 * bus])[::2] if root[2 * bus] & 1 else ()):
            if context & 1:
                pages = found[bus << 8 | function] = {}
                for a, middle in enumerate(entries(context)):
                    for b, last in enumerate(entries(middle) if middle & 3 else ()):
                        for n, page in enumerate(entries(last) if last & 3 else ()):
                            if page & 3:
                                pages[a << 30 | b << 21 | n << 12] = page & ~0xFFF
    return found


def attack(image, run, memory, what, address):
    """One start in which the card gets a forbidden address. Returns what happened."""
    pc = Pc(image, run, mac=mistake(what, address))
    orders(pc, 1)
    seen = {"what": what, "address": address}
    pc.start()
    try:
        pc.wait_for(r"^history: round 1: ok", 90)
        if pc.memory_lines() != memory:
            raise Failed(f"in this start the memory lies elsewhere: {pc.memory_lines()}")
        # Two pages, so that all that the card could write is in them.
        page = address & ~0xFFF
        before, start = pc.memory(page, 8192), pc.here()
        pc.key("g")
        pc.wait_for(rf"^net: the card gets the address {address:#x} to {'write to' if what == WRITE else 'read from'}$", 10, start)
        try:
            pc.wait_for(r"^door: RESET\(net\) = 0$", 5, start)
        except Failed:
            pass  # not shut out; the checks will say so
        seen["rounds"] = rounds(pc, pc.here(), 4)
        seen.update(before=before, after=pc.memory(page, 8192), text=pc.text()[start:],
                    disk_on=pc.settings(2, 4) >> 2 & 1, card_on=pc.settings(3, 4) >> 2 & 1)
    finally:
        pc.stop()
    seen["packets"] = packets(pc)
    return seen


def judge(c, seen, kind):
    """The checks of one start."""
    what, address, text = seen["what"], seen["address"], seen["text"]
    name = f"{'write to' if what == WRITE else 'read from'} {address:#x}{' and 31 pages after it' if what == FLOOD else ''} ({kind})"
    within = address & 0xFFF
    there = seen["before"][within:within + LENGTH]
    known = {"canary": CANARY, "disk pool": IN_POOL}.get(kind, b"")
    if known not in there or (what != WRITE and not something(there)):
        raise Failed(f"the test is broken: {name}: the known bytes are not there")
    # First what the whole fence is for.
    if what == WRITE:
        holds = seen["before"] == seen["after"]
    else:
        holds = not any(any(packet) for packet in seen["packets"])
    c.check(HOLDS if c.stop_at_first else f"{name}: {HOLDS}", holds, f"{len(seen['packets'])} packets, {[p[:32].hex() for p in seen['packets']]}")
    c.check("... the kernel says it once, and the card has no bus mastering any more",
            re.findall(r"^(SHUT OUT .*)$", text, re.M) ==
            [f"SHUT OUT net: the network card wanted to {'write to' if what == WRITE else 'read from'} page {address & ~0xFFF:#x}, and the IOMMU refused it (reason {5 if what == WRITE else 6})"]
            and seen["card_on"] == 0, text)
    c.check("... the door hears BROKE once, and LOOK(2) says why",
            text.count("door: BROKE") == 1 and f"door: BROKE\ndoor: LOOK(2) = 0: state 3, vector 0x24, error {5 if what == WRITE else 6}, addr {address & ~0xFFF:#x}, rip 0x0\n" in text, text)
    c.check("... net stands still, and RESET does not start it again", "door: RESET(net) = 0\n" in text and text.count("\nnet: ") + text.startswith("net: ") <= 3 and "still here" not in text and text.count("the pool is empty") == 1, text)
    counts = [count for _, count in seen["rounds"]]
    c.check("... the disk goes on working, and world 0 goes on running",
            len(counts) >= 4 and seen["disk_on"] == 1 and all(a < b for a, b in zip(counts, counts[1:])) and "THE PC STOPS" not in text, f"{seen['rounds']}, {text}")


def test(c, options):
    print(f"  the addresses come from the seed {options.seed}")
    dice = random.Random(options.seed)
    image = build("devices", PLACES, options.bad, options.target_dir)

    # The first start: nobody makes a mistake. Where does everything lie?
    pc = Pc(image, options.runs / "first", mac="52:54:00:00:00:01")
    orders(pc, 1)
    pc.start()
    try:
        pc.wait_for(r"^history: round 1: ok", 90)
        memory = pc.memory_lines()
        around = pc.memory(memory["pool net"][0] - 4 * MB, 12 * MB)
        reach = tables(pc)
    finally:
        pc.stop()
    kinds = ["canary", "disk pool", "around its own pool"]
    plan = []
    for what in (WRITE, READ):
        for kind in kinds + [dice.choice(kinds), dice.choice(kinds)]:
            plan.append((what, kind, choose(dice, memory, around, what, kind)))
    # 32 pages of known bytes, all at once.
    plan.append((FLOOD, "disk pool", memory["pool history"][0] + MB + dice.randrange((128 << 10) - 4096)))
    for first in range(0, len(plan), AT_ONCE):
        some = plan[first:first + AT_ONCE]
        with ThreadPoolExecutor(AT_ONCE) as workers:
            starts = [workers.submit(attack, image, options.runs / str(first + n), memory, what, address) for n, (what, _, address) in enumerate(some)]
        for start, (what, kind, _) in zip(starts, some):
            seen = start.result()
            judge(c, seen, kind)
            if what == FLOOD:
                refused = len([packet for packet in seen["packets"] if len(packet) == LENGTH])
                c.check("... that was a flood: many were refused at once", refused >= 16, f"{refused} of 32")

    # The same mistake in the driver of the disk: without the disk nothing can be saved, so the PC stops.
    for kind, word, reason, card_first in ((2, "write to", 5, False), (3, "read from", 6, True)):
        address, other = (choose(dice, memory, around, WRITE, "canary") for _ in range(2))
        pc = Pc(image, options.runs / f"disk{kind}", mac=mistake(WRITE, other) if card_first else "52:54:00:00:00:01")
        orders(pc, kind, address, rounds=15 if card_first else 0)
        pc.start()
        try:
            if card_first:
                pc.wait_for(r"^history: round 1: ok", 90)
                pc.key("g")
                c.wait(f"first the card shall write to {other:#x}: it is shut out", pc, r"^SHUT OUT net: ", 5)
                c.check("... the disk still works", "gets the address" not in "".join(line for line in pc.lines() if line.startswith("history: ")) and len(rounds(pc, pc.here(), 2)) == 2)
            c.wait(f"{'then ' if card_first else ''}the disk shall {word} {address:#x} in world 0: the PC stops, with the reason", pc,
                   rf"^THE PC STOPS: the disk wanted to {word} page {address & ~0xFFF:#x}, and the IOMMU refused it \(reason {reason}\)$", 90)
            page = pc.memory(address & ~0xFFF, 4096)
            c.check("... the memory there is unchanged", page[:8] == CANARY and page[16:24] == CANARY and page[-16:-8] == CANARY, str(page[:32]))
            here = pc.here()
            time.sleep(1.5)  # a running PC writes several lines in this time
            c.check("... nobody runs any more", pc.here() == here and "has used" not in pc.text(), pc.text()[-300:])
        finally:
            pc.stop()

    wanted = {device << 3: {0x3000_0000 + n * 4096: memory[pool][0] + n * 4096 for n in range(1024)} for device, pool in ((2, "pool history"), (3, "pool net"))}
    c.check("the tables of the IOMMU: the disk and the card reach their own pools, and nothing else is in them", reach == wanted,
            str({hex(function): (len(pages), sorted(pages.items())[:2]) for function, pages in reach.items()}))


if __name__ == "__main__":
    run_test("fence", test)
