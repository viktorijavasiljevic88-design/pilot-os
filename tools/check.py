#!/usr/bin/env python3
"""The second opinion about a disk of Pilot OS.

    python3 tools/check.py DISK
        The record, every sum in every kept moment, and the list of moments.

    python3 tools/check.py DISK --code 1240-9ab3c0d15e77f204
        Is this point still in the record? The answer begins with yes or no.

    python3 tools/check.py DISK --left
        Everything that left this computer or may have left it, with its
        exact bytes.

    python3 tools/check.py DISK --mem WORLD MOMENT
        The SHA-256 over the pages 1 to the last of a kept moment. (Page 0
        holds the epoch.)

DISK is an image file or a block device. It is only read, never written. It
may be damaged or made by an attacker, so no number on it is trusted. Text
from it is shown as on the screen of Pilot OS (13.1): a byte that is not
printable stands as \\x1b, a backslash as \\x5c. The bytes of --left stand in
the lines that begin with "| ". After each \\x0a a new line begins, only to make
them easier to read.

This tool was written only from the contract (docs/first-version.md, section
9), by someone who has not seen the code that writes the disk. What it finds
begins with one of three words:

    wrong:     the contract is clear, and the disk is not as it says
    strange:   the contract leaves it open, but version 1 should not do it
    note:      good to know, and all right

Exit code: 0 all is right (there may be strange things and notes); 1 something
is wrong with the disk, or the answer is no; 2 the disk cannot be read, it is
no disk of Pilot OS, or the command line is wrong.
"""

import argparse
import collections
import errno
import functools
import hashlib
import os
import re
import stat
import struct
import sys
import uuid
import zlib
from datetime import datetime, timedelta

BLOCK = 4096
FLOOR = 255                    # `who` of the floor
NOTHING_KEPT = 0xFFFFFFFF      # `kept_as` of a BACK that had nothing to keep
WORLDS = 2                     # version 1 has the worlds 0 and 1
MOST_IN_GROUP = 1024           # blocks of one group, and how far the search of 9.5 looks
MOST_MOMENTS = 10000           # that one world keeps (9.6)
MOST_BODY = 60000              # bytes of a request or of a kept answer
MOST_WAITING = 32              # requests of one world that wait for the owner (10.2)
MOST_BREAKS = 3                # after so many in a row a world stays stopped (10.7)
MOST_ON_THEIR_WAY = 136        # requests of both worlds: 64 that wait and 4 senders for each (section 11)
MOST_IN_LOG = 17               # blocks of the group that one LOG makes: it is one message (section 11)
WHY = ("first", "end of step", "timer", "before going back")
NEWER = "THIS DISK WAS WRITTEN BY A NEWER PILOT OS"

# Limits of this tool. A disk that Pilot OS made comes nowhere near them.
MOST_LINES = 100               # of one sort of finding; the rest is counted
MOST_DAMAGED = 50000           # damaged blocks that get a line of their own
MOST_FAR = 1 << 18             # record blocks (1 GB) that are looked at far behind the end
MOST_PAIRS = 1000000           # pairs of nodes that are compared to check `pages_written`
MOST_ITEMS = 1 << 24           # the highest number of a read or send that is remembered
MOST_OPEN = 100000             # reads and sends of one world that are open at the same time


class Fault(Exception):
    """The disk cannot be read, or it is no disk of Pilot OS. Exit code 2."""


class Stop(Exception):
    """Something is wrong and has been said, and nothing behind it can be checked."""


class Bad(Exception):
    """Some bytes are not what they should be."""


# ---------------------------------------------------------------------------
# Words and numbers for people
# ---------------------------------------------------------------------------

SAFE = [chr(b) if 32 <= b < 127 and b != 0x5C else "\\x%02x" % b for b in range(256)]


def exact(data):
    """All bytes, as on the screen of Pilot OS: every picture stands for exactly one text."""
    return "".join([SAFE[b] for b in data])


def show(data, most=60):
    """A text from the disk in quotes. A long one is cut, but never inside an escape."""
    cells, room = [], most
    for b in data[:most + 1]:
        cell = "\\x22" if b == 0x22 else SAFE[b]
        room -= len(cell)
        if room < 0:
            return '"%s..." (%d bytes)' % ("".join(cells), len(data))
        cells.append(cell)
    return '"%s"' % "".join(cells)


def when(ns):
    """A time of the record. It is the clock of that PC, which knows no time zone."""
    return (datetime(1970, 1, 1) + timedelta(seconds=ns // 10**9)).strftime("%Y-%m-%d %H:%M:%S")


def runs(numbers, most=20):
    """[0, 5, 6, 7] -> "0, 5 to 7". A long list is cut."""
    out = []
    for n in sorted(numbers):
        if out and n == out[-1][1] + 1:
            out[-1][1] = n
        else:
            out.append([n, n])
    texts = ["%d" % a if a == b else "%d to %d" % (a, b) for a, b in out[:most]]
    if len(out) > most:
        texts.append("and %d more up to %d" % (sum(b - a + 1 for a, b in out[most:]), out[-1][1]))
    return ", ".join(texts)


def many(count, word):
    return "%d %s" % (count, word if count == 1 else word + "s")


def spell(first, last, word):
    """(5, 5, "record") -> "record 5", (5, 7, "record") -> "records 5 to 7"."""
    return "%s %d" % (word, first) if first == last else "%ss %d to %d" % (word, first, last)


def ones(bits):
    """The places of the bits that are set, from the lowest on."""
    text = bin(bits)[:1:-1]
    at = text.find("1")
    while at >= 0:
        yield at
        at = text.find("1", at + 1)


class Report:
    """What was found, in the order it was found."""

    def __init__(self):
        self.lines, self.seen = [], {}

    def _add(self, word, text, args, most=MOST_LINES):
        count = self.seen[word, text] = self.seen.get((word, text), 0) + 1
        if count <= most:
            self.lines.append("%s: %s" % (word, text % args))

    def wrong(self, text, *args):
        self._add("wrong", text, args)

    def strange(self, text, *args):
        self._add("strange", text, args)

    def note(self, text, *args):
        self._add("note", text, args)

    def damage(self, line, sure=True):
        """A damaged block. Each one gets its line."""
        self._add("wrong" if sure else "strange", "%s", (line,), MOST_DAMAGED)

    def count(self, word):
        return sum(n for (w, _), n in self.seen.items() if w == word)

    def write(self, words=("wrong", "strange", "note")):
        for line in self.lines:
            if line.split(":")[0] in words:
                print(line)
        for (word, text), n in self.seen.items():
            most = MOST_DAMAGED if text == "%s" else MOST_LINES
            if word in words and n > most:
                sort = "damaged blocks" if text == "%s" else re.sub("%[ds]", "...", text).replace("%%", "%")
                print("%s: %d more of this sort: %s" % (word, n - most, sort))

    def verdict(self):
        """The last line."""
        def are(count, word):
            return "1 thing is %s" % word if count == 1 else "%d things are %s" % (count, word)
        wrong, strange = self.count("wrong"), self.count("strange")
        text = are(wrong, "wrong") if wrong else "nothing is wrong" if strange else "all is right"
        return text + (", " + are(strange, "strange") if strange else "")


# ---------------------------------------------------------------------------
# The disk, and partition 2 on it
# ---------------------------------------------------------------------------

ZEROS = bytes(BLOCK)


def sha(data):
    return hashlib.sha256(data).digest()


class Disk:
    def __init__(self, path):
        try:
            mode = os.stat(path).st_mode
            # A pipe would let this tool wait for ever.
            if not (stat.S_ISREG(mode) or stat.S_ISBLK(mode) or stat.S_ISCHR(mode)):
                raise Fault("it is neither a file nor a disk")
            self.file = os.open(path, os.O_RDONLY)
            self.size = os.lseek(self.file, 0, os.SEEK_END)      # os.stat gives 0 for a block device
        except (OSError, ValueError) as why:
            raise Fault(getattr(why, "strerror", None) or str(why))
        self.start = self.blocks = 0           # partition 2: its first byte, and its size in blocks

    def close(self):
        os.close(self.file)

    def raw(self, at, size):
        """Bytes from anywhere on the disk, or None if they cannot all be read."""
        try:
            data = os.pread(self.file, size, at)
        except (OSError, OverflowError):
            return None
        return data if len(data) == size else None

    def block(self, n):
        return self.raw(self.start + n * BLOCK, BLOCK) if self.holds(n) else None

    def holds(self, n):
        """False for a block of the partition that would lie behind the end of the disk."""
        return 0 <= n < self.blocks and self.start + (n + 1) * BLOCK <= self.size

    def filled(self, first, last):
        """The blocks from `first` to before `last`, without those in the holes of a sparse file."""
        n = first
        while n < last:
            until = last
            try:
                at = os.lseek(self.file, self.start + n * BLOCK, os.SEEK_DATA)
                n = max(n, (at - self.start) // BLOCK)
                until = min(last, (os.lseek(self.file, at, os.SEEK_HOLE) - self.start + BLOCK - 1) // BLOCK)
            except (OSError, OverflowError, AttributeError) as why:
                if getattr(why, "errno", None) == errno.ENXIO:
                    return                     # only holes up to the end of the file
            yield from range(n, until)
            n = max(n + 1, until)


HISTORY = uuid.UUID("50494c4f-5448-4953-544f-525900000001")
GPT = struct.Struct("<8s4I4Q16sQ3I")


def gpt_copy(disk, sector, at):
    """One of the two copies of the GPT, with its header in sector `at`.

    Gives the place of the other copy and the partitions, or raises Bad.
    """
    head = disk.raw(at * sector, sector)
    if head is None:
        raise Bad("it cannot be read")
    sign, _, size, total, _, here, other, _, _, _, table, count, each, table_total = GPT.unpack_from(head)
    if sign != b"EFI PART":
        raise Bad("it does not begin with EFI PART")
    if not GPT.size <= size <= sector or zlib.crc32(head[:16] + bytes(4) + head[20:size]) != total:
        raise Bad("the sum of its header is wrong")
    if here != at or other == at:
        raise Bad("it says that it lies in sector %d and the other copy in sector %d" % (here, other))
    if not 128 <= each <= 4096 or count > 1024:
        raise Bad("its table has an impossible size")
    rows = disk.raw(table * sector, count * each)
    if rows is None or zlib.crc32(rows) != table_total:
        raise Bad("the sum of its table is wrong")
    found = []
    for i in range(count):
        kind, _, first, last = struct.unpack_from("<16s16sQQ", rows, i * each)
        if any(kind):
            found.append((i + 1, kind, first, last))
    return other, found


def find_history(disk, rep):
    """Finds partition 2 by the GPT."""
    for sector in (512, 4096):
        places, copies, faults = [1, disk.size // sector - 1], [None, None], [None, None]
        for i in (0, 1):
            try:
                copies[i] = gpt_copy(disk, sector, places[i])
                if i == 0:
                    places[1] = copies[0][0]
            except Bad as why:
                faults[i] = why
        if any(copies):
            break
    else:
        raise Fault("it has no GPT that can be used, so it is no disk of Pilot OS")
    for i, name in ((0, "first"), (1, "second")):
        if faults[i]:
            rep.wrong("the %s copy of the GPT, in sector %d, is damaged: %s", name, places[i], faults[i])
    if all(copies) and copies[0][1] != copies[1][1]:
        rep.wrong("the two copies of the GPT name different partitions")

    parts = ours = ()
    for copy in copies:                        # the first one that names history
        if copy and not ours:
            parts = copy[1]
            ours = [p for p in parts if p[1] == HISTORY.bytes_le]
    if not ours:
        raise Fault("no partition has the type %s, so it is no disk of Pilot OS" % HISTORY)
    number, _, first, last = ours[0]
    if len(ours) > 1:
        rep.strange("%d partitions have the type of history. This is about the first of them, partition %d", len(ours), number)
    if number != 2:
        rep.strange("history has partition %d, not partition 2", number)
    for other, _, a, b in parts:
        if other != number and a <= last and first <= b:
            rep.wrong("the partitions %d and %d lie over each other", number, other)
    disk.start = first * sector
    disk.blocks = max(0, last - first + 1) * sector // BLOCK
    if disk.start + disk.blocks * BLOCK > disk.size:
        rep.wrong("partition %d goes on behind the end of the disk", number)


# ---------------------------------------------------------------------------
# The superblock (9.1)
# ---------------------------------------------------------------------------

class Super:
    FORM = struct.Struct("<8sIIQQQQQ16s32s")

    def __init__(self, disk, rep):
        raw = disk.block(0)
        if raw is None:
            raise Fault("the superblock, block 0 of partition 2, cannot be read")
        (magic, version, block, blocks, self.rec_start, self.rec_blocks,
         self.page_start, self.page_blocks, self.machine, _) = self.FORM.unpack_from(raw)
        real, named = sha(raw[:4064]), raw[4064:]
        self.whole = real == named
        # What record block 0 may name in `prev`. The damage can be in the sum itself.
        self.sums = (named, real)
        if not self.whole:
            rep.wrong("the superblock is damaged: %s", "it is empty" if raw == ZEROS else "its sum is wrong")
        else:
            if magic != b"PILOTDSK":
                rep.wrong("the superblock begins with %s, not with PILOTDSK", show(magic))
                raise Stop
            if version > 1:
                rep.wrong("the superblock has version %d: " + NEWER, version)
                raise Stop
            if version != 1 or block != BLOCK:
                rep.wrong("the superblock says version %d with blocks of %d bytes, not version 1 with 4096", version, block)
                raise Stop
            if any(raw[self.FORM.size:4064]):
                rep.strange("the part of the superblock that is called zero is not zero")
            if blocks != disk.blocks:          # the text does not say what this field counts
                rep.strange("the superblock counts %d blocks, but the partition has %d", blocks, disk.blocks)

        room = disk.blocks
        rec_end, page_end = self.rec_start + self.rec_blocks, self.page_start + self.page_blocks
        if not (1 <= self.rec_start < rec_end <= room and 1 <= self.page_start <= page_end <= room
                and (rec_end <= self.page_start or page_end <= self.rec_start)):
            if self.whole:
                rep.wrong("the areas in the superblock cannot be: record blocks %d to %d, page blocks %d to %d, of %d blocks",
                          self.rec_start, rec_end - 1, self.page_start, page_end - 1, room)
            raise Stop
        # The numbers of a damaged superblock are good enough to go on, but not to call a block wrong.
        self.pages = (self.page_start, page_end) if self.whole else (1, room)


# ---------------------------------------------------------------------------
# The record area: blocks and groups (9.1 and 9.5)
# ---------------------------------------------------------------------------

EMPTY, UNREAD = "it is empty", "it cannot be read"


class RecBlock:
    """One block of the record area. `fault` says why it is not whole by itself, else it is None."""

    FORM = struct.Struct("<8sQHHB3s32s")       # then 4,008 bytes of data and the sum
    __slots__ = ("fault", "flags", "used", "who", "zero", "prev", "data", "sum")

    def __init__(self, raw, n):
        self.flags, self.fault = 0, UNREAD
        if raw is None:
            return
        magic, number, self.flags, self.used, self.who, self.zero, self.prev = self.FORM.unpack_from(raw)
        self.data, self.sum = raw[56:4064], raw[4064:]
        if raw == ZEROS:
            self.fault = EMPTY
        elif sha(raw[:4064]) != self.sum:
            self.fault = "its sum is wrong"
        elif magic != b"PILOTREC":
            self.fault = "it does not begin with PILOTREC"
        elif number != n:
            self.fault = "it says that it is block %d" % number
        else:
            self.fault = None


class Group:
    """Blocks from flag 1 to flag 2. Without `parts` it cannot be used."""

    __slots__ = ("first", "last", "who", "sum", "parts")

    def __init__(self, first, who):
        self.first, self.who, self.parts = first, who, []


class Record:
    """The record area. `groups` follows the chain, and then the other fields are right."""

    def __init__(self, disk, sb, rep):
        self.disk, self.sb, self.rep = disk, sb, rep
        self.end = 0                           # `e` of 9.5: the first block that is not part of the record
        self.looked = 0                        # the first block behind all that `groups` has looked at
        self.broken = None                     # the first block with which the chain does not go on, if that is damage
        self.pieces = []                       # blocks behind the end that are not empty
        self.used = {}                         # blocks of finished groups, by `who`

    def block(self, n):
        return RecBlock(self.disk.block(self.sb.rec_start + n), n)

    def groups(self):
        """Gives each finished group in order, and None where records are lost.

        This is point 2 of 9.5. There the reading ends with damage in the
        middle. Here it goes on behind it, so that every damaged block gets
        its name.
        """
        rep, size = self.rep, self.sb.rec_blocks
        at, prevs = 0, self.sb.sums
        while True:
            self.end, group, early = at, None, False
            while at < size:
                b = self.block(at)
                if b.fault or b.prev not in prevs:
                    break
                prevs = (b.sum,)
                if b.flags & 1:
                    early = early or at > self.end
                    if group:
                        rep.wrong("record block %d begins a group, but the group from block %d has no last block", at, group.first)
                        yield None
                    group = Group(at, b.who)
                elif not group:
                    rep.wrong("record block %d belongs to a group that has no first block", at)
                    group = Group(at, b.who)
                    group.parts = None
                self.add(group, b, at)
                at += 1
                if b.flags & 2:
                    group.last, group.sum = at - 1, b.sum
                    self.used[group.who] = self.used.get(group.who, 0) + at - group.first
                    yield group if group.parts is not None else None
                    self.end, group, early = at, None, False

            # The chain does not go on at block `at`. A power cut leaves only pieces of
            # one group from `end` on. So a group that begins behind `end` means damage.
            seen, again = [], None
            for n in range(at, min(max(self.end + MOST_IN_GROUP, at), size - 1) + 1):
                b = self.block(n)
                seen.append(b)
                if not b.fault and b.flags & 1:
                    again = n if again is None else again
                    if n > self.end:
                        early = True
                        break
            self.looked = at + len(seen)
            if not early:
                self.pieces = list(range(self.end, at)) + [at + i for i, b in enumerate(seen) if b.fault not in (EMPTY, UNREAD)]
                unread = [at + i for i, b in enumerate(seen) if b.fault == UNREAD]
                if unread:
                    rep.wrong("record blocks that cannot be read: %s. The record may go on there", runs(unread, 5))
                if again is not None:
                    rep.strange("record block %d is whole and begins a group, but it does not follow block %d. "
                                "No power cut leaves that", again, again - 1)
                return
            self.name_damage(at, seen[:max(1, again - at)] if again is not None else seen[:1])
            if again is None:
                return
            yield None
            head = seen[again - at]
            if again > at and not seen[again - at - 1].fault and seen[again - at - 1].sum != head.prev:
                rep.wrong("record block %d does not follow block %d: it names another sum as the one before it", again, again - 1)
            at, prevs = again, (head.prev,)

    def add(self, group, b, at):
        """Adds the data of a block to its group."""
        rep = self.rep
        if b.flags & ~3 or any(b.zero):
            rep.strange("record block %d has a flag that is not known, or its zero bytes are not zero", at)
        if b.who != group.who:
            rep.strange("the group from record block %d uses the share of %d and of %d", group.first, group.who, b.who)
        if b.who not in (0, 1, FLOOR):
            rep.wrong("record block %d uses the share of %d. There are only 0, 1 and 255", at, b.who)
        if b.used > len(b.data):
            rep.wrong("record block %d says that it uses %d bytes of its data, but it has only %d", at, b.used, len(b.data))
            group.parts = None
        elif any(b.data[b.used:]):
            rep.strange("record block %d has other bytes behind the data that it uses", at)
        if at - group.first == MOST_IN_GROUP:
            rep.wrong("the group from record block %d has more than %d blocks", group.first, MOST_IN_GROUP)
            group.parts = None
        if group.parts is not None:
            group.parts.append(b.data[:b.used])

    def name_damage(self, at, seen):
        """Names the damaged blocks from `at` on. The PC shows only the first of all."""
        end = ""
        if self.broken is None:
            self.broken = at
            end = ". THE RECORD IS DAMAGED AT BLOCK %d" % at
        if not seen:
            self.rep.wrong("the record area ends inside a group%s", end)
        elif not seen[0].fault:
            before = "block %d" % (at - 1) if at else "the superblock"
            self.rep.wrong("record block %d does not follow %s: it names another sum as the one before it%s", at, before, end)
        for i, b in enumerate(seen):
            if b.fault:
                self.rep.damage("record block %d is damaged: %s%s" % (at + i, b.fault, "" if i else end))

    def look_far(self):
        """Looks for record blocks further behind the end than 9.5 does."""
        found, first = [], self.sb.rec_start
        for i, n in enumerate(self.disk.filled(first + self.looked, first + self.sb.rec_blocks)):
            if i == MOST_FAR:
                break
            if not RecBlock(self.disk.block(n), n - first).fault:
                found.append(n - first)
        if found:
            self.rep.strange("%s, whole and far behind the end of the record: %s. No power cut leaves that",
                             many(len(found), "record block"), runs(found, 5))


# ---------------------------------------------------------------------------
# Records (9.2)
# ---------------------------------------------------------------------------

HEAD = struct.Struct("<HHIQQ")                 # kind, zero, len, no, time

# As in the table of 9.2, with a place written out (10.1). A number means so many bytes, [] a list.
KINDS = {
    1: ("FORMAT", "machine 16, tool str"),
    2: ("BOOT", "starts u64, floor_sum 32, older u8"),
    3: ("WORLD", "world u8, pages u32, levels u8, name str"),
    4: ("MOMENT", "world u8, moment u32, parent u32, why u8, step u32, root 32, pages_written u32, regs str, note str"),
    5: ("THIN", "world u8, moments u32[]"),
    6: ("BACK", "world u8, to u32, kept_as u32, by u8, note str"),
    7: ("STEP", "step u32, world u8, tool u8, args str, exit i32, out_len u64"),
    8: ("RULE", "place u8, on u8, name str, host str, port u16, addr str, trust u8, pin 32, read u8, send u8, "
                "only_after u64, day_limit u64, key_header str, key_prefix str, path str, fields field[], reads str[]"),
    9: ("KEY", "place u8, sealed str"),
    10: ("READ", "read u32, world u8, place u8, request str"),
    11: ("ASK", "send u32, world u8, place u8, step u32, verdict u8, other u32, why str, amount u64, once str, request str"),
    12: ("DECIDE", "send u32, what u8, by u8"),
    13: ("SENDING", "send u32"),
    14: ("ANSWER", "of u8, number u32, result u8, bytes u64, sum 32, kept str"),
    15: ("STOP", "by u8"),
    16: ("GO", ""),
    17: ("CLEAR", ""),
    18: ("BROKE", "world u8, vector u32, error u64, addr u64, rip u64, times u8"),
    19: ("SHOWN", "send u32, step u32"),
}
FIELD = "name str, kind u8, most u32, choices str"

Place = collections.namedtuple("Place", "on read send")      # what is remembered of a RULE

# The arguments of a step, as in the table of section 11.
TOOLS = {
    1: ("run", "cmd str, dir str, seconds u32"),
    2: ("job", "job u32, seconds u32, stop u8"),
    3: ("read", "path str, from u64, most u32"),
    4: ("write", "path str, has_old u8, old str, text str"),
}
EXITS = {-1: "not done", -2: "runs on as a job", -3: "no answer in time",
         -4: "the world broke, stopped or was put back"}


@functools.lru_cache(maxsize=None)
def split(form):
    return [tuple(part.split()) for part in form.split(", ")] if form else []


class Take:
    """Takes one field after another from some bytes, and trusts no length in them."""

    NUMBERS = {"u8": 1, "u16": 2, "u32": 4, "u64": 8, "i32": 4}

    def __init__(self, data):
        self.data, self.at = data, 0

    def raw(self, size):
        if size > len(self.data) - self.at:
            raise Bad("it ends in the middle of a field")
        self.at += size
        return self.data[self.at - size:self.at]

    def one(self, kind):
        if kind in self.NUMBERS:
            return int.from_bytes(self.raw(self.NUMBERS[kind]), "little", signed=kind == "i32")
        if kind == "str":
            return self.raw(self.one("u32"))
        if kind.endswith("[]"):
            return [self.one(kind[:-2]) for _ in range(self.one("u16"))]
        if kind == "field":
            return self.all(FIELD)
        return self.raw(int(kind))

    def all(self, form):
        return {name: self.one(kind) for name, kind in split(form)}


def body(data, form):
    """The fields of a body. Nothing may be missing and nothing left over."""
    take = Take(data)
    fields = take.all(form)
    if take.at < len(data):
        raise Bad("%d bytes are left over" % (len(data) - take.at))
    return fields


class Rec:
    """One record: no, time, kind, title, and the fields of its body. `fault` says why it has none."""


def records(group):
    """Cuts the data of a group into records. Raises Bad if it does not end with a record."""
    take = Take(b"".join(group.parts))
    while take.at < len(take.data):
        r = Rec()
        r.kind, r.zero, r.len, r.no, r.time = HEAD.unpack(take.raw(HEAD.size))
        data = take.raw(r.len)
        r.title, form = KINDS.get(r.kind, (None, None))
        r.fault = None
        if form is not None:
            try:
                r.__dict__.update(body(data, form))
            except Bad as why:
                r.fault = str(why)
        yield r


def step_text(r):
    """What a step did, in short, and what is wrong with its arguments."""
    if r.tool == 0:
        return "a step of which only the number is known", None
    name, form = TOOLS.get(r.tool, (None, None))
    if name is None:
        return "tool %d" % r.tool, "there is no such tool for a step"
    end = EXITS.get(r.exit, "exit %d" % r.exit)
    try:
        args = body(r.args, form)
    except Bad as why:
        return "%s, %s" % (name, end), "its arguments are not those of %s: %s" % (name, why)
    if name == "job":
        what = "job %d%s" % (args["job"], ", stop" if args["stop"] else "")
    else:
        what = "%s %s" % (name, show(args["cmd" if name == "run" else "path"]))
    return "%s, %s" % (what, end), None


# ---------------------------------------------------------------------------
# What the records add up to (9.2 to 9.6)
# ---------------------------------------------------------------------------

class Count:
    """Numbers that are counted: each is 1 more than the one before, and none comes twice."""

    def __init__(self, first):
        self.last = first - 1
        self.old = None                        # after a jump: the number before it
        self.sure = True                       # False where records are lost

    def take(self, n):
        """Takes the next number. Says what is wrong with it, or None."""
        if n == self.last + 1 or self.old is not None and n == self.old + 1 or n > self.last and not self.sure:
            self.last, self.old, self.sure = n, None, True
            return None
        if n <= self.last:
            return "this number is not new, the last one was %d" % self.last
        self.old, self.last = self.last, n
        return "the number after %d is missing" % self.old


# What became of a read or a send (10.5).
WAITS, MAY_GO, OUT, DONE, NEVER, UNCLEAR, DROPPED, WITHDRAWN, LATE, OVER, PARTLY = range(1, 12)
STATES = ("not there", "waiting for the owner", "allowed to go", "sent without an answer yet", "answered",
          "closed as never left", "closed as unclear", "dropped", "withdrawn",
          "without an answer since before the last start", "stopped by going back", "closed after a part of the answer")
LEFT = (DONE, PARTLY)                          # something came back, so it surely left. PARTLY is unclear, too
GONE = (OUT, *LEFT, UNCLEAR, LATE)             # it left, or may have left


class Items:
    """What became of every read, or of every send. One byte for each, because there can be millions."""

    def __init__(self):
        self.count = Count(1)
        self.cells = bytearray(1)              # by number: the state, plus 16 for world 1
        self.counts = [0] * 32                 # how many cells have each of these values
        self.open = {}                         # value -> numbers, for the states that a start or going back ends

    def state(self, n):
        return self.cells[n] & 15 if n < len(self.cells) else 0

    def world(self, n):
        return self.cells[n] >> 4

    def put(self, n, state, world):
        if n >= len(self.cells):
            if n >= min(len(self.cells) + 100000, MOST_ITEMS):
                return                         # nobody has counted that far
            self.cells.extend(bytes(n + 1 - len(self.cells)))
        old, new = self.cells[n], state | world << 4
        self.cells[n] = new
        self.counts[old] -= 1
        self.counts[new] += 1
        if old in self.open:
            self.open[old].discard(n)
        if state in (MAY_GO, OUT):
            self.open.setdefault(new, set()).add(n)

    def too_many(self):
        """No real disk has so many open requests: there are only four senders (section 11)."""
        return any(len(numbers) > MOST_OPEN for numbers in self.open.values())

    def all(self, state, world, after):
        """Everything of a world that is in one state goes on to another."""
        for n in self.open.pop(state | world << 4, ()):
            self.put(n, after, world)

    def number(self, *states, world=None):
        """How many are in one of these states, in one world or in both."""
        return sum(self.counts[s | w << 4] for s in states for w in ((0, 1) if world is None else (world,)))

    def waiting(self, world):
        return self.counts[WAITS | (world & 1) << 4]


class World:
    def __init__(self, no, pages, name):
        self.no, self.pages, self.name = no, pages, name      # `pages` is None if its WORLD record is lost
        self.moments, self.steps = Count(0), Count(1)
        self.kept = {}                         # number -> Moment, without those that a THIN dropped
        self.dropped = 0
        self.present = None                    # the number of the present state
        self.loaded = True                     # False from a BOOT until the first BACK
        self.breaks = 0                        # since the last step that ended, see `times` in 9.2
        self.alone = []                        # steps without a moment
        self.blocks = 0                        # of the page area that its kept moments use


class Moment:
    __slots__ = ("number", "no", "time", "parent", "why", "step", "root", "written", "text", "whole")

    def __init__(self, r):
        self.number, self.no, self.time = r.moment, r.no, r.time
        self.parent, self.why, self.step, self.written = r.parent, r.why, r.step, r.pages_written
        self.root = struct.unpack("<Q24s", r.root)
        self.text, self.whole = "", None


class Story:
    """Takes the groups in order and keeps what they add up to."""

    def __init__(self, sb, rep, sought=None):
        self.sb, self.rep = sb, rep
        self.sought, self.found = sought, None      # for --code: its number and digits, and the group with that number
        self.no = Count(1)
        self.sure = True                       # False after a loss of records: then older ones say little
        self.hole = 0                          # the last record before the newest loss
        self.code = None                       # the record code at the end
        self.worlds, self.places = {}, {}
        self.unusable = set()                  # worlds with a WORLD record that cannot be true
        self.reads, self.sends = Items(), Items()
        self.boots, self.starts = 0, None
        self.gate = False                      # True after a GO, until the next start
        self.used = {}                         # how many blocks the groups have so far, by `who`

    # Helpers

    def order(self, text, *args):
        """Something does not follow from the records before it. That is only wrong if none of them is lost."""
        if self.sure:
            self.rep.wrong(text, *args)

    def no_room(self, blocks):
        """The worlds that may find no room for so many blocks more in their part of the record (9.6)."""
        size = self.sb.rec_blocks              # how 45% is rounded is not written
        return [w for w in range(WORLDS) if (self.used.get(w, 0) + blocks + 1) * 100 > size * 45]

    def lost(self):
        """Records are missing here, or cannot be read."""
        self.sure, self.hole = False, self.no.last
        self.reads.count.sure = self.sends.count.sure = False
        for w in self.worlds.values():
            w.moments.sure = w.steps.sure = False

    def world(self, r):
        if r.world in self.worlds:
            return self.worlds[r.world]
        if r.world not in self.unusable:
            self.order("record %d (%s) names world %d, which does not exist", r.no, r.title, r.world)
            if not self.sure and r.world < WORLDS:
                w = self.worlds[r.world] = World(r.world, None, b"")
                w.moments.sure = w.steps.sure = False
        return self.worlds.get(r.world)

    def feed(self, group):
        """One finished group, or None where records are lost."""
        if group is None:
            self.lost()
            self.no.sure = False
            return
        self.ends, self.steps = {}, []         # the moments of this group that end a step, and its steps
        self.torn = False                      # True if a record of this group cannot be read
        self.first = r = None
        try:
            for r in records(group):
                self.first = r.no if self.first is None else self.first
                self.take(r, group)
        except Bad:
            self.rep.wrong("the group from record block %d ends in the middle of a record", group.first)
            self.torn = True
            self.lost()
            self.no.sure = False
        self.join_steps()
        if r is None:
            if not self.torn:
                self.rep.strange("the group from record block %d holds no record", group.first)
            return
        self.used[group.who] = self.used.get(group.who, 0) + group.last - group.first + 1
        self.code = "%d-%s" % (r.no, group.sum[:8].hex())
        if self.sought and self.first <= self.sought[0] <= r.no:
            right = self.code == "%d-%s" % self.sought
            if right or not (self.found and self.found[0]):
                self.found = right, self.first, r.no, self.code, group.last, r.time

    def take(self, r, group):
        rep = self.rep
        if not self.no.sure and r.no > self.no.last + 1:
            rep.note("lost here: %s", spell(self.no.last + 1, r.no - 1, "record"))
        fault = self.no.take(r.no)
        if fault:
            rep.wrong("record %d: %s", r.no, fault)
        if r.zero:
            rep.strange("record %d: the part of its head that is called zero is not zero", r.no)
        if r.title is None:
            rep.wrong("record %d has the unknown kind %d, with %d bytes. " + NEWER, r.no, r.kind, r.len)
            self.lost()                        # who knows what it changed
            return
        if r.no == 1 and r.title != "FORMAT":
            rep.strange("record 1 is not a FORMAT but a %s", r.title)
        if r.fault:
            rep.wrong("record %d (%s) does not have the fields of 9.2: %s", r.no, r.title, r.fault)
            self.torn = True
            self.lost()
            return
        getattr(self, "on_" + r.title.lower())(r)
        if self.boots and group.who in (0, 1, FLOOR):      # for the image tool the text names no share
            self.check_share(r, group.who)

    def check_share(self, r, who):
        """Whose share of the record a record uses (9.6)."""
        kind = r.title
        if kind in ("BOOT", "GO", "STOP", "KEY", "CLEAR") or kind in ("DECIDE", "BACK") and r.by in (2, 4):
            right = FLOOR
        elif kind in ("MOMENT", "THIN", "BACK", "STEP", "READ", "ASK", "BROKE"):
            right = r.world
        elif kind == "SHOWN" and who != FLOOR:
            return                             # that of the agent that looks, and it may ask about a send of the other world
        elif kind in ("DECIDE", "SENDING", "ANSWER", "SHOWN"):
            items = self.reads if kind == "ANSWER" and r.of == 1 else self.sends
            number = r.number if kind == "ANSWER" else r.send
            if self.sure and items.state(number) and who != items.world(number):
                self.rep.strange("record %d (%s) uses the share of %d, but it is about world %d",
                                 r.no, kind, who, items.world(number))
            return
        else:
            return                             # FORMAT, WORLD and RULE are not written after a start
        if who != right:
            self.rep.wrong("record %d (%s) uses the share of %d, not the one of %d", r.no, kind, who, right)

    def join_steps(self):
        """The STEP stands behind its MOMENT in the same group (9.3). Some steps stand alone (9.2)."""
        for r, text in self.steps:
            m = self.ends.pop((r.world, r.step), None)
            alone = r.tool == 0 or r.exit in (-3, -4)
            if m is None and self.torn:
                continue
            if m is None and not alone:
                self.rep.wrong("record %d: step %d of world %d has no MOMENT in its group", r.no, r.step, r.world)
            elif m is not None and alone:
                self.rep.wrong("record %d: step %d of world %d must stand alone, but moment %d belongs to it",
                               r.no, r.step, r.world, m.number)
            elif m is not None and r.no < m.no:
                self.rep.wrong("record %d: step %d of world %d stands before its MOMENT", r.no, r.step, r.world)
            if m is not None:
                m.text = text
            elif r.world in self.worlds:
                self.worlds[r.world].alone.append((r.step, text))
                del self.worlds[r.world].alone[:-1000]
        for (world, step), m in self.ends.items() if not self.torn else ():
            self.rep.wrong("record %d: moment %d of world %d ends step %d, but its group has no STEP for that",
                           m.no, m.number, world, step)

    # One function for each kind of record

    def on_format(self, r):
        if r.no != 1:
            self.rep.strange("record %d is a FORMAT, but not the first record", r.no)
        if r.machine != self.sb.machine and self.sb.whole:
            self.rep.strange("record %d (FORMAT) names another machine than the superblock", r.no)

    def on_boot(self, r):
        right = None
        if self.sure:
            step = 1 if self.starts is None else r.starts - self.starts
            right = 0 if step == 1 else 1 if step > 1 else 2
        if r.older > 2 or right not in (None, r.older):
            self.rep.wrong("record %d (BOOT): start %d has older = %d%s", r.no, r.starts, r.older,
                           "" if right is None else ", but it must be %d" % right)
        elif r.older:
            self.rep.note("at start %d (record %d) the disk %s", r.starts, r.no,
                          "was older than the PC expected" if r.older == 1 else "came from another PC")
        self.boots, self.starts, self.gate = self.boots + 1, r.starts, False
        for w in self.worlds.values():
            w.loaded = False
        for n in range(WORLDS):                # after a start nobody hears the answers to these any more
            self.reads.all(OUT, n, LATE)
            self.sends.all(OUT, n, LATE)

    def on_world(self, r):
        if r.world >= WORLDS:
            self.rep.wrong("record %d (WORLD) makes world %d, but version 1 has only the worlds 0 and 1", r.no, r.world)
        elif r.levels > 3:
            self.rep.wrong("record %d (WORLD): the pages of world %d have %d levels. " + NEWER, r.no, r.world, r.levels)
        elif r.levels != 3 or not 1 <= r.pages <= 128 ** 3:
            self.rep.wrong("record %d (WORLD): world %d cannot have %d pages in %d levels", r.no, r.world, r.pages, r.levels)
        else:
            if r.world in self.worlds or self.boots:
                self.rep.strange("record %d (WORLD) makes world %d again, or after the first start", r.no, r.world)
            self.worlds.setdefault(r.world, World(r.world, r.pages, r.name))
            return
        self.unusable.add(r.world)

    def on_moment(self, r):
        w = self.world(r)
        if w is None:
            return
        rep, name = self.rep, "record %d: moment %d of world %d" % (r.no, r.moment, w.no)
        fault = w.moments.take(r.moment)
        if fault:
            rep.wrong("%s: %s", name, fault)
        if r.why > 3 or (r.why == 0) != (r.moment == 0):
            rep.wrong("%s cannot have why = %d", name, r.why)
        if (r.why == 1) != (r.step != 0):
            rep.wrong("%s has why = %d and step = %d", name, r.why, r.step)
        if r.parent >= max(r.moment, 1):
            rep.wrong("%s has the parent %d, which was not there", name, r.parent)
        elif self.sure and w.present is not None and r.parent != w.present:
            rep.strange("%s has the parent %d, but the world was at moment %d", name, r.parent, w.present)
        if len(r.regs) != 672:
            rep.strange("%s has %d bytes of registers, not 672", name, len(r.regs))
        if self.boots and r.no != self.first:
            rep.strange("%s is not the first record of its group", name)
        if self.boots and not self.gate and r.why in (1, 2):
            self.order("%s was made after a start and before the next GO, when no world may run", name)
        m = w.kept[r.moment] = Moment(r)
        w.present = r.moment
        if r.why == 1:
            self.ends[w.no, r.step] = m
        if len(w.kept) == MOST_MOMENTS + 1:
            self.order("%s is one too many: no world keeps more than %d moments", name, MOST_MOMENTS)
        if len(w.kept) > 2 * MOST_MOMENTS:
            rep.wrong("%s: so many moments cannot be", name)
            raise Stop

    def on_thin(self, r):
        w = self.world(r)
        if w is None:
            return
        for n in r.moments:
            if n == 0:
                self.rep.wrong("record %d (THIN) drops the first moment of world %d, moment 0", r.no, w.no)
            elif n == w.present:
                self.order("record %d (THIN) drops the present moment of world %d, moment %d", r.no, w.no, n)
            if w.kept.pop(n, None):
                w.dropped += 1
            else:
                self.order("record %d (THIN) drops moment %d of world %d, which is not there", r.no, n, w.no)

    def on_back(self, r):
        w = self.world(r)
        if w is None:
            return
        if r.to not in w.kept:
            self.order("record %d (BACK) goes to moment %d of world %d, which is not there", r.no, r.to, w.no)
        kept = w.kept.get(r.kept_as)
        if r.kept_as != NOTHING_KEPT and not (kept and kept.why == 3 and kept.no == r.no - 1):
            self.order("record %d (BACK) says that the state before it is kept as moment %d of world %d, "
                       "but the record before it is not that moment", r.no, r.kept_as, w.no)
        if not 1 <= r.by <= 4:
            self.rep.wrong("record %d (BACK) has by = %d", r.no, r.by)
        if r.by == 4 and self.sure and w.present is not None and r.to != w.present:
            self.rep.note("the start before record %d took moment %d of world %d, not the present one, %d",
                          r.no, r.to, w.no, w.present)
        if r.by in (1, 2):
            w.breaks = 0
        w.present, w.loaded = r.to, True
        self.sends.all(MAY_GO, w.no, OVER)     # they never leave (10.5)

    def on_step(self, r):
        w = self.world(r)
        text, fault = step_text(r)
        if fault:
            self.rep.wrong("record %d (STEP): %s", r.no, fault)
        if r.tool == 0 and (r.args or r.exit not in (-2, -4)):
            self.rep.wrong("record %d (STEP): only its number is known, but it has arguments or the exit %d", r.no, r.exit)
        if r.exit in (-3, -4) and r.out_len:
            self.rep.wrong("record %d (STEP): a step with the exit %d has no output, but this one has %d bytes",
                           r.no, r.exit, r.out_len)
        if r.exit < -4:
            self.rep.strange("record %d (STEP) has the exit %d", r.no, r.exit)
        self.steps.append((r, text))
        if w is None:
            return
        fault = w.steps.take(r.step)
        if fault:
            self.rep.wrong("record %d: step %d of world %d: %s", r.no, r.step, w.no, fault)
        if r.exit > -3 and r.tool:
            w.breaks = 0

    def on_rule(self, r):
        if not 1 <= r.place <= 63 or r.on > 1 or r.trust not in (1, 2) or r.read > 2 or r.send > 2 \
                or any(not 1 <= f["kind"] <= 4 for f in r.fields):
            self.rep.wrong("record %d (RULE) has a number that 10.1 does not know", r.no)
        if r.place in self.places or self.boots:
            self.rep.strange("record %d (RULE) gives place %d again, or after the first start", r.no, r.place)
        self.places[r.place] = Place(r.on, r.read, r.send)

    def place(self, r):
        """The rule of the place that a record names."""
        rule = self.places.get(r.place)
        if rule is None:
            self.order("record %d (%s) names place %d, which does not exist", r.no, r.title, r.place)
        return rule

    def on_key(self, r):
        self.place(r)

    def on_read(self, r):
        self.world(r)
        rule = self.place(r)
        if rule and (not rule.on or not rule.read):
            self.rep.wrong("record %d: read %d goes to place %d, which is switched off or closed for reading",
                           r.no, r.read, r.place)
        elif rule and rule.read == 1:
            self.rep.strange("record %d: read %d goes to place %d, where the owner is asked first", r.no, r.read, r.place)
        self.new(self.reads, "read", r.read, OUT, r)

    def on_ask(self, r):
        self.known_step(r, self.world(r))
        rule = self.place(r)
        if not 1 <= r.verdict <= 4:
            self.rep.wrong("record %d (ASK) has the verdict %d", r.no, r.verdict)
            return
        now = self.sends.state(r.other)
        if r.other and not now:
            self.order("record %d (ASK) names send %d, which is not there", r.no, r.other)
        if r.send:
            if r.verdict > 2:
                self.rep.wrong("record %d (ASK): verdict %d makes no new send, but this is send %d", r.no, r.verdict, r.send)
            elif rule and not (rule.on and (rule.send == 2 if r.verdict == 1 else rule.send or rule.read == 1)):
                self.rep.wrong("record %d: send %d %s, but the rule of place %d does not allow that",
                               r.no, r.send, "goes by itself" if r.verdict == 1 else "waits for the owner", r.place)
            self.new(self.sends, "send", r.send, MAY_GO if r.verdict == 1 else WAITS, r)
            if r.verdict == 2 and self.sends.waiting(r.world) > MOST_WAITING:
                self.order("record %d: send %d is one too many: no more than %d of a world may wait", r.no, r.send, MOST_WAITING)
            return
        if r.verdict == 1:
            self.rep.wrong("record %d (ASK) lets something go that has no number", r.no)
        if r.request:
            self.rep.wrong("record %d (ASK) makes no new send, but it has a request", r.no)
        # What the rules 4 to 7 of 10.2 can have found.
        if r.verdict == 2 and now != WAITS:
            self.order("record %d (ASK) waits together with send %d, but that one is %s", r.no, r.other, STATES[now])
        if r.verdict == 3 and not r.other:
            self.rep.wrong("record %d (ASK) is answered from no send", r.no)
        elif r.verdict == 3 and now in (WAITS, NEVER, UNCLEAR, PARTLY, DROPPED, WITHDRAWN):
            self.order("record %d (ASK) is answered from send %d, but that one is %s", r.no, r.other, STATES[now])
        if r.verdict == 4 and now in (NEVER, DROPPED, WITHDRAWN):
            self.order("record %d (ASK) is refused because it looks like send %d, but that one is %s", r.no, r.other, STATES[now])
        if r.verdict == 4 and not r.other and self.sends.waiting(r.world) < MOST_WAITING:
            self.order("record %d (ASK) is refused because %d requests wait already, but in world %d it is only %d",
                       r.no, MOST_WAITING, r.world, self.sends.waiting(r.world))

    def known_step(self, r, w):
        """ASK and SHOWN name a step. It is there, or it is the next one: a step that still runs has no STEP yet."""
        if w and self.sure and r.step > w.steps.last + 1:
            self.rep.strange("record %d (%s) names step %d of world %d, but its newest one is %d",
                             r.no, r.title, r.step, w.no, w.steps.last)

    def new(self, items, name, number, state, r):
        """A new read or send with its request."""
        before = items.count.last
        fault = items.count.take(number)
        if fault and before < number <= before + 1 + MOST_ON_THEIR_WAY:
            # The record of a read or a send that is missing may have found no room (9.2).
            if not self.no_room(MOST_IN_LOG):
                self.rep.strange("record %d: %s %d: %s", r.no, name, number, fault)
        elif fault:
            self.rep.wrong("record %d: %s %d: %s", r.no, name, number, fault)
        if not r.request or len(r.request) > MOST_BODY:
            self.rep.wrong("record %d: %s %d has a request of %d bytes", r.no, name, number, len(r.request))
        if not items.state(number):            # a number that comes again must not hide what left before
            items.put(number, state, r.world & 1)
        if items.too_many():
            self.rep.wrong("record %d: %s %d: so many that are open cannot be", r.no, name, number)
            raise Stop

    def move(self, items, name, number, allowed, state, r, title=None):
        """A read or send goes on in its life (10.5), if it may."""
        now = items.state(number)
        if now not in allowed:
            self.order("record %d (%s) cannot be: %s %d is %s", r.no, title or r.title, name, number, STATES[now])
            if now in GONE and state not in GONE:
                return                         # what left stays in the list of what left
        items.put(number, state, items.world(number) if now else 0)

    def on_decide(self, r):
        if not 1 <= r.what <= 3:
            self.rep.wrong("record %d (DECIDE) has what = %d", r.no, r.what)
            return
        if r.what < 3 and r.by != 2:
            self.rep.wrong("record %d (DECIDE): send %d is %s by %d. Only the owner, 2, may do that",
                           r.no, r.send, "released" if r.what == 1 else "dropped", r.by)
        if r.what == 3 and r.by != 1:
            self.rep.strange("record %d (DECIDE): send %d is withdrawn by %d, not by the agent", r.no, r.send, r.by)
        self.move(self.sends, "send", r.send, (WAITS,), (MAY_GO, DROPPED, WITHDRAWN)[r.what - 1], r)

    def on_sending(self, r):
        self.move(self.sends, "send", r.send, (MAY_GO,), OUT, r)

    def on_answer(self, r):
        if r.of not in (1, 2) or r.result > 2:
            self.rep.wrong("record %d (ANSWER) has of = %d and result = %d", r.no, r.of, r.result)
            return
        items, name = (self.reads, "read") if r.of == 1 else (self.sends, "send")
        # After a start the end of an open one can only be unclear. What got no SENDING has never left (10.5).
        allowed = ((OUT,), (OUT, MAY_GO, OVER), (OUT, LATE))[r.result]
        state = PARTLY if r.result == 2 and r.bytes else DONE + r.result
        self.move(items, name, r.number, allowed, state, r, "ANSWER with result %d" % r.result)
        if len(r.kept) > MOST_BODY or r.of == 1 and r.kept:
            self.rep.wrong("record %d (ANSWER) keeps %d bytes of the answer to a %s", r.no, len(r.kept), name)
        elif len(r.kept) > r.bytes:
            self.rep.strange("record %d (ANSWER) keeps %d bytes of an answer that has %d", r.no, len(r.kept), r.bytes)
        elif r.kept and len(r.kept) == r.bytes and sha(r.kept) != r.sum:
            self.rep.wrong("record %d (ANSWER): the sum of the answer is wrong", r.no)

    def on_stop(self, r):
        if r.by not in (1, 2):
            self.rep.wrong("record %d (STOP) has by = %d", r.no, r.by)

    def on_go(self, r):
        if self.boots and not self.gate and self.sure:      # the first GO after a start
            room = set(range(WORLDS)).difference(self.no_room(1))
            late = sum(self.reads.number(LATE, world=w) + self.sends.number(LATE, OVER, world=w) for w in room)
            if late:
                self.rep.strange("record %d: the gate opens, but %s from before the start without an ANSWER",
                                 r.no, "1 read or send is" if late == 1 else "%d reads and sends are" % late)
            for n, w in sorted(self.worlds.items()):
                if w.kept and not w.loaded:
                    self.rep.strange("record %d: the gate opens, but no BACK has loaded world %d since the start", r.no, n)
        self.gate = True

    def on_clear(self, r):
        pass

    def on_broke(self, r):
        w = self.world(r)
        if w is None:
            return
        w.breaks += 1
        if self.sure and r.times != w.breaks:
            self.rep.strange("record %d (BROKE): world %d broke %d times without a finished step, but times = %d",
                             r.no, w.no, w.breaks, r.times)
        if r.times > MOST_BREAKS:
            self.rep.wrong("record %d (BROKE): times = %d, but after %d breaks in a row world %d must stay stopped",
                           r.no, r.times, MOST_BREAKS, w.no)
        w.breaks = r.times

    def on_shown(self, r):
        if self.sends.state(r.send):
            self.known_step(r, self.worlds.get(self.sends.world(r.send)))
        else:
            self.order("record %d (SHOWN) names send %d, which is not there", r.no, r.send)


# ---------------------------------------------------------------------------
# The page area (9.1)
# ---------------------------------------------------------------------------

ROOT, MIDDLE, LEAF, PAGE = range(4)
SPAN = (128 ** 3, 128 ** 2, 128, 1)            # how many pages lie below one block, by its level
REF = struct.Struct("<Q24s")
NO_SUM = bytes(24)
NO_REF = (0, NO_SUM)
SUM_OF_ZEROS = sha(ZEROS)[:24]
NO_NODE = [NO_REF] * 128


def block_name(level, place):
    """`place` counts the blocks of one level from the first page on."""
    if level == PAGE:
        return "page %d" % place
    if level == ROOT:
        return "root node"
    first = place * SPAN[level]
    return "%s node for pages %d to %d" % ("leaf" if level == LEAF else "middle", first, first + SPAN[level] - 1)


class Trees:
    """The trees of all moments. Each block is read and summed once, however many moments share it.

    For every used block it remembers 32 bytes: 24 of its real sum, 4 for its
    place, and one with bits: 1, 2, 4, 8 = used on this level; 16, 32 = used
    by world 0, 1; 64 = its double use was reported; 128 = its sum is known.
    They lie in pieces of 64 blocks, so an almost empty disk costs little.
    """

    def __init__(self, disk, sb, rep):
        self.disk, self.sb, self.rep = disk, sb, rep
        self.pieces = {}                       # block >> 6 -> 64 times 32 bytes
        self.unread = set()                    # blocks with an error of the disk: a second try can take seconds
        self.damaged = {}                      # (block, wanted sum, level) -> [place, why, bits of the moments that use it]
        self.dirty = set()                     # (block, level) of whole nodes with damage below them
        self.unnamed = 0
        self.nodes = {}                        # a few nodes, cut into Refs
        self.known = {}                        # (node, node, level) -> how many pages below them are other
        self.pairs = 0

    def damage(self, block, want, level, place, why):
        key = block, want, level
        if key not in self.damaged:
            if len(self.damaged) < MOST_DAMAGED:
                self.damaged[key] = [place, why, 0]
            else:
                self.unnamed += 1
        return False

    def read(self, block, want, level, place):
        """The bytes of a block that is new here. Remembers its real sum. None if it is damaged."""
        raw = None if block in self.unread else self.disk.block(block)
        if raw is None:
            if self.disk.holds(block):
                self.unread.add(block)
            self.damage(block, want, level, place, UNREAD)
            return None
        empty = raw == ZEROS
        real = SUM_OF_ZEROS if empty else sha(raw)[:24]
        if not empty:                          # empty blocks cost a maker of sparse files nothing, so they get no memory
            piece = self.pieces.get(block >> 6)
            if piece is None:
                piece = self.pieces[block >> 6] = bytearray(2048)
            at = (block & 63) * 32
            piece[at:at + 24] = real
            piece[at + 28] = 128
        if real != want:
            self.damage(block, want, level, place, EMPTY if empty else "its sum is wrong")
            return None
        return raw

    def visit(self, block, want, level, place, w, m):
        """Checks the block of one Ref, and everything below it. True if all of it is whole."""
        if block == 0:
            if want != NO_SUM:
                self.rep.strange("moment %d of world %d: the Ref of %s says all zero, but it has a sum",
                                 m.number, w.no, block_name(level, place))
            return True
        if w.pages and place * SPAN[level] >= w.pages:
            self.rep.wrong("moment %d of world %d has a %s in block %d, but the last page of the world is %d",
                           m.number, w.no, block_name(level, place), block, w.pages - 1)
            return True
        if not self.sb.pages[0] <= block < self.sb.pages[1]:
            return self.damage(block, want, level, place, "it lies outside the page area")

        at, raw = (block & 63) * 32, None
        piece = self.pieces.get(block >> 6)
        if piece is None or not piece[at + 28]:
            raw = self.read(block, want, level, place)
            if raw is None:
                return False
            if raw == ZEROS:
                if level == PAGE:
                    self.rep.strange("moment %d of world %d: page %d is all zero, but it has block %d and not block 0",
                                     m.number, w.no, place, block)
                return True
            piece = self.pieces[block >> 6]
        elif piece[at:at + 24] != want:
            return self.damage(block, want, level, place, "its sum is wrong")

        bits, mine = piece[at + 28], 1 << level | 16 << w.no
        if bits & 15:
            other = int.from_bytes(piece[at + 24:at + 28], "little")
            if (other != place or not bits & 1 << level) and not bits & 64:
                was = next(i for i in range(4) if bits & 1 << i)
                self.rep.strange("block %d is used twice: as %s and as %s", block, block_name(was, other), block_name(level, place))
                piece[at + 28] |= 64
        else:
            piece[at + 24:at + 28] = place.to_bytes(4, "little")
        if bits & mine == mine:                # this world was here before
            return (block, level) not in self.dirty
        piece[at + 28] |= mine
        if not bits & 16 << w.no:
            w.blocks += 1
        if level == PAGE:
            return True

        if raw is None:
            raw = self.disk.block(block) or ZEROS
        whole = True
        for i, (below, its) in enumerate(REF.iter_unpack(raw)):
            if (below or its != NO_SUM) and not self.visit(below, its, level + 1, place * 128 + i, w, m):
                whole = False
        if not whole:
            self.dirty.add((block, level))
        return whole

    def check(self, w, m):
        m.whole = self.visit(m.root[0], m.root[1], ROOT, 0, w, m)

    def find_users(self, moments):
        """Finds out which moments use each damaged block. Goes down only where there is damage."""
        marked = {key[0] for key in self.damaged} | {key[0] for key in self.dirty}
        layer = {}
        for i, m in enumerate(moments):
            self.mark(m.root, ROOT, 1 << i, marked, layer)
        for level in (ROOT, MIDDLE, LEAF):
            below = {}
            for block, bits in layer.items():
                for ref in REF.iter_unpack(self.disk.block(block) or ZEROS):
                    self.mark(ref, level + 1, bits, marked, below)
            layer = below

    def mark(self, ref, level, bits, marked, layer):
        if ref[0] not in marked:
            return
        damage = self.damaged.get((ref[0], ref[1], level))
        if damage:                             # these numbers can be long, so no new one is made without need
            damage[2] = damage[2] | bits if damage[2] else bits
        elif (ref[0], level) in self.dirty:
            layer[ref[0]] = layer[ref[0]] | bits if ref[0] in layer else bits

    def now_used_as(self, block):
        """What a damaged block is for another Ref, whose sum it does have."""
        piece, at = self.pieces.get(block >> 6), (block & 63) * 32
        if piece is None or not piece[at + 28] & 15:
            return None
        level = next(i for i in range(4) if piece[at + 28] & 1 << i)
        return block_name(level, int.from_bytes(piece[at + 24:at + 28], "little"))

    def refs(self, block):
        """The Refs of a node. What is all zero is always NO_REF here, even if a block was written for it."""
        if block == 0:
            return NO_NODE
        if block not in self.nodes:
            if len(self.nodes) >= 400:
                self.nodes.clear()
            self.nodes[block] = [NO_REF if not ref[0] or ref[1] == SUM_OF_ZEROS else ref
                                 for ref in REF.iter_unpack(self.disk.block(block) or ZEROS)]
        return self.nodes[block]

    def changed(self, a, b, level=ROOT):
        """How many pages are other below two nodes of whole trees. None if that would take too long."""
        key = a[0], b[0], level
        if key in self.known:
            return self.known[key]
        self.pairs += 1
        if self.pairs > MOST_PAIRS:
            return None
        pairs = [(x, y) for x, y in zip(self.refs(a[0]), self.refs(b[0])) if x[1] != y[1]]
        total = len(pairs) if level == LEAF else 0
        for x, y in pairs if level != LEAF else ():
            count = self.changed(x, y, level + 1)
            if count is None:
                return None
            total += count
        if len(self.known) >= 100000:
            self.known.clear()
        self.known[key] = total
        return total


# ---------------------------------------------------------------------------
# The four commands
# ---------------------------------------------------------------------------

def check_pages(disk, sb, story, rep):
    """Checks every sum of every kept moment, and what the text says about the trees."""
    trees = Trees(disk, sb, rep)
    worlds = [story.worlds[n] for n in sorted(story.worlds)]
    moments = [(w, w.kept[n]) for w in worlds for n in sorted(w.kept)]
    for w, m in moments:
        trees.check(w, m)
    if trees.damaged:
        name_damage(trees, worlds, moments, story.hole, rep)
    for w in worlds:
        here = w.kept.get(w.present)
        if here and not here.whole:
            whole = [n for n, m in w.kept.items() if m.whole]
            if whole:
                rep.note("world %d would start at moment %d: moment %d is damaged", w.no, max(whole), w.present)
            else:
                rep.note("WORLD %d IS DAMAGED: none of its moments is whole", w.no)
    count_changes(trees, moments, rep)
    # What a lost THIN has dropped still counts here, so this needs the whole record.
    if sb.whole and story.sure and not story.unusable:
        check_page_shares(sb, worlds, rep)


def name_damage(trees, worlds, moments, hole, rep):
    trees.find_users([m for _, m in moments])
    texts = {}
    for (block, _, level), (place, why, bits) in sorted(trees.damaged.items()):
        if bits not in texts:
            users = [moments[i] for i in ones(bits)]
            names = [(w.no, [m.number for v, m in users if v is w]) for w in worlds]
            texts[bits] = (" and ".join("moment%s %s of world %d" % ("" if len(n) == 1 else "s", runs(n), no) for no, n in names if n),
                           any(m.no > hole for _, m in users))
        text, sure = texts[bits]
        other = trees.now_used_as(block)
        line = "block %d (%s) is damaged: %s. Used by %s%s" % (
            block, block_name(level, place), why, text,
            ". Another Ref uses it as %s, and that sum is right" % other if other else "")
        # Lost records may hold the THIN that gave the block free.
        rep.damage(line if sure else line + ". Or a record that is lost or unknown has dropped that", sure)
    if trees.unnamed:
        rep.wrong("%d more uses of damaged blocks have no line here", trees.unnamed)


def count_changes(trees, moments, rep):
    """Checks `pages_written` of every moment that can be compared with its parent."""
    for w, m in moments:
        parent = w.kept.get(m.parent)
        if not m.whole or not (parent and parent.whole):
            continue
        # Moment 0 is its own parent. What it counts is not written; the pages that are not zero are the natural reading.
        count = trees.changed(parent.root if m.number else NO_REF, m.root)
        if count is None:
            rep.note("not every number of changed pages was checked, that would take too long")
            return
        if m.number and count != m.written:
            rep.wrong("record %d: moment %d of world %d says that %d pages are other than in moment %d, but it is %d",
                      m.no, m.number, w.no, m.written, m.parent, count)
        elif not m.number and m.written not in (0, count):
            rep.strange("record %d: moment 0 of world %d says that %d pages are written, but it has %d",
                        m.no, w.no, m.written, count)


def check_page_shares(sb, worlds, rep):
    total = sum(w.pages for w in worlds)
    for w in worlds:
        share = sb.page_blocks * w.pages // total
        if w.blocks > share + 1:               # how a share is rounded is not written
            rep.wrong("world %d uses %d blocks of the page area, but its share is %d", w.no, w.blocks, share)
        if share < 5 * w.pages:
            rep.strange("the share of world %d has %d blocks. That is less than five whole worlds", w.no, share)


def check_record_shares(record, rep):
    size = record.sb.rec_blocks
    for n in range(WORLDS):
        used = record.used.get(n, 0)
        if used * 100 > size * 45 + 100:
            rep.wrong("world %d uses %d of the %d record blocks, more than its 45%%", n, used, size)


def write_overview(disk, sb, record, story):
    print("partition 2: %d blocks from byte %d. Record blocks: %d, page blocks: %d"
          % (disk.blocks, disk.start, sb.rec_blocks, sb.page_blocks))
    print("record: %s, the last one ends in block %d, code %s" % (many(story.no.last, "record"), record.end - 1, story.code))
    print("starts: %d%s" % (story.boots, ", the counter of the PC was at %d" % story.starts if story.boots else ""))
    for name, items in (("reads", story.reads), ("sends", story.sends)):
        texts = ["%d %s" % (items.number(state), STATES[state]) for state in range(1, len(STATES)) if items.number(state)]
        if texts:
            print("%s: %s" % (name, ", ".join(texts)))
    for w in (story.worlds[n] for n in sorted(story.worlds)):
        print()
        print("world %d%s%s" % (w.no, " %s, %d pages" % (show(w.name), w.pages) if w.pages else ", its WORLD record is lost",
                                "" if story.sure else ". Records are lost or unknown, so this list may not be right"))
        if not w.kept:
            print("  no moment")
            continue
        print("  %s made, %d kept, %d dropped, %d blocks of the page area in use"
              % (many(w.moments.last + 1, "moment"), len(w.kept), w.dropped, w.blocks))
        width = len(str(max(w.kept)))
        for n in sorted(w.kept):
            m = w.kept[n]
            why = (WHY[m.why] if m.why < len(WHY) else "why %d" % m.why) + (" %d" % m.step if m.why == 1 else "")
            more = ["DAMAGED"] * (not m.whole) + ["PRESENT"] * (n == w.present)
            if m.number > m.parent + 1:
                more.append("after moment %d" % m.parent)
            print(("  moment %*d  %s  %-17s %6d pages changed  %s"
                   % (width, n, when(m.time), why, m.written, "  ".join(more + [m.text]))).rstrip())
        for step, text in w.alone[-20:]:
            print("  step %d has no moment: %s" % (step, text))
        if len(w.alone) > 20:
            print("  and so have older steps")


def check_all(disk, sb, record, story, rep):
    record.look_far()
    check_pages(disk, sb, story, rep)
    check_record_shares(record, rep)
    if record.pieces:
        rep.note("behind the end of the record, at block %d, lie %s of a group that was never finished: %s. "
                 "A power cut leaves that. Damage in the last group looks the same",
                 record.end, many(len(record.pieces), "piece"), runs(record.pieces, 5))
    write_overview(disk, sb, record, story)


def ask_code(story, record):
    """Is this point still in the record? True if it is."""
    number = story.sought[0]
    right, first, last, code, block, time = story.found or (False, 0, 0, "", 0, 0)
    if right:
        print("yes: record %d, of %s, still ends record block %d with this sum%s" % (
            number, when(time), block, "" if record.broken is None or record.broken > block else
            ". But the chain is broken at block %d, so nothing ties this point to the beginning" % record.broken))
        return True
    if not story.found and number > story.no.last:
        why = "The record ends with record %d" % story.no.last
    elif not story.found:
        why = "There is no record %d%s" % (number, "" if story.sure else ". It may be one of those that are lost")
    elif last != number:
        why = "Record %d is there, but the record never ended with it: its group goes from record %d to %d" % (number, first, last)
    else:
        why = "Record %d is there, but its code is %s, so this is another history" % (number, code)
    print("no: this point is missing. " + why)
    return False


def list_left(disk, sb, story):
    """Reads the record once more. Now it is known what became of everything."""
    def word(state):
        return "left" if state in LEFT else "may have left" if state in GONE else None

    places, counts = {}, {"left": 0, "may have left": 0}
    rest = {"read": bytearray(story.reads.cells), "send": bytearray(story.sends.cells)}      # those without a line yet
    for group in Record(disk, sb, Report()).groups():
        try:
            for r in records(group) if group else ():
                if r.fault or r.title not in ("RULE", "READ", "ASK"):
                    continue
                if r.title == "RULE":
                    places[r.place] = " %s (%s port %d)" % (show(r.name), show(r.host), r.port)
                    continue
                name, number, items = ("read", r.read, story.reads) if r.title == "READ" else ("send", r.send, story.sends)
                state = items.state(number)
                left = "may have left" if number and not state else word(state)      # too high to be remembered
                if not left:
                    continue
                counts[left] += 1
                if state:
                    rest[name][number] = 0
                print("%s %d %s: world %d, place %d%s%s, record %d, %s, %d bytes, SHA-256 %s" % (
                    name, number, left, r.world, r.place, places.get(r.place, ""),
                    ", amount %d.%02d" % divmod(r.amount, 100) if r.title == "ASK" and r.amount else "",
                    r.no, when(r.time), len(r.request), sha(r.request).hex()))
                for line in re.finditer(b"[^\n]*\n|[^\n]+", r.request):
                    print("| " + exact(line.group()))
        except Bad:
            pass
    for name, cells in rest.items():
        for number, cell in enumerate(cells):
            left = word(cell & 15)
            if left:
                counts[left] += 1
                print("%s %d %s, but the record with its bytes is not there" % (name, number, left))
    print("%d left, %d may have left. Not in this list: %d that never left%s" % (
        counts["left"], counts["may have left"], story.reads.number(NEVER) + story.sends.number(NEVER, OVER),
        "" if story.sure else ". Records are lost or unknown, so this list may not be complete"))


def sum_memory(disk, sb, story, rep, number, moment):
    """The sum over the pages 1 to the last of one moment. True if there is one."""
    w = story.worlds.get(number)
    m = w and w.kept.get(moment)
    if not m or not w.pages:
        print("no: " + ("there is no world %d" % number if not w else
                        "moment %d of world %d %s" % (moment, number, "is no longer kept" if moment <= w.moments.last else "is not there")
                        if not m else "the WORLD record of world %d is lost, so nobody knows its last page" % number))
        return False
    trees = Trees(disk, sb, rep)
    trees.check(w, m)
    if not m.whole:
        print("no: moment %d of world %d is damaged" % (moment, number))
        for (block, _, level), (place, why, _) in sorted(trees.damaged.items()):
            rep.damage("block %d (%s) is damaged: %s" % (block, block_name(level, place), why))
        return False
    total = hashlib.sha256()
    for leaf in range((w.pages + 127) // 128):
        below = trees.refs(trees.refs(trees.refs(m.root[0])[leaf >> 7][0])[leaf & 127][0])
        for page in range(max(leaf * 128, 1), min(leaf * 128 + 128, w.pages)):
            block = below[page & 127][0]
            total.update((disk.block(block) if block else None) or ZEROS)
    print("%s  world %d, moment %d, pages 1 to %d" % (total.hexdigest(), number, moment, w.pages - 1))
    return True


def number(text):
    if not re.fullmatch("[0-9]{1,10}", text):
        raise argparse.ArgumentTypeError("%r is no number" % text)
    return int(text)


def record_code(text):
    parts = re.fullmatch("([0-9]{1,20})-([0-9a-fA-F]{16})", text)
    if not parts:
        raise argparse.ArgumentTypeError("%r is no record code. One looks like 1240-9ab3c0d15e77f204" % text)
    return int(parts[1]), parts[2].lower()


def main(argv=None):
    usage = argparse.ArgumentParser(prog="check.py", allow_abbrev=False, description=__doc__,
                                    formatter_class=argparse.RawDescriptionHelpFormatter)
    usage.add_argument("disk", metavar="DISK")
    one = usage.add_mutually_exclusive_group()
    one.add_argument("--code", type=record_code, metavar="CODE")
    one.add_argument("--left", action="store_true")
    one.add_argument("--mem", type=number, nargs=2, metavar=("WORLD", "MOMENT"))
    args = usage.parse_args(argv)

    rep, disk, answer = Report(), None, True
    whole_check = not (args.code or args.left or args.mem)
    try:
        disk = Disk(args.disk)
        find_history(disk, rep)
        sb = Super(disk, rep)
        record = Record(disk, sb, rep)
        story = Story(sb, rep, args.code)
        for group in record.groups():
            story.feed(group)
        if story.code is None:
            if sb.whole:
                rep.wrong("there is no record that can be read")
            raise Stop
        if args.code:
            answer = ask_code(story, record)
        elif args.left:
            list_left(disk, sb, story)
        elif args.mem:
            answer = sum_memory(disk, sb, story, rep, *args.mem)
        else:
            check_all(disk, sb, record, story, rep)
    except Fault as why:
        print("check.py: cannot check %s: %s" % (show(os.fsencode(args.disk), 200), why), file=sys.stderr)
        return 2
    except Stop:                               # something wrong was said, so the exit code is 1
        if whole_check:
            rep.note("nothing behind this can be checked")
        else:
            print("no: the disk cannot be read that far")
    finally:
        if disk:
            disk.close()
    if whole_check:
        print()
        rep.write()
        print(rep.verdict())
    else:
        rep.write(("wrong", "strange"))
    return 0 if answer and not rep.count("wrong") else 1


if __name__ == "__main__":
    try:
        code = main()
        sys.stdout.flush()
    except BrokenPipeError:
        # Whoever read this has seen enough, for example `head`.
        os.dup2(os.open(os.devnull, os.O_WRONLY), sys.stdout.fileno())
        code = 2
    except KeyboardInterrupt:
        code = 2
    sys.exit(code)
