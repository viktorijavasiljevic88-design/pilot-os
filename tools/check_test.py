#!/usr/bin/env python3
"""Tests of check.py.

    python3 tools/check_test.py                      all of them, a few seconds
    python3 tools/check_test.py Damage               the tests of one class
    python3 tools/check_test.py --rounds 5000 Random
        more random damage; --seed 7 gives other damage

The disks are made here, by a small writer of its own. Like check.py it was
written only from section 9 of the contract (docs/first-version.md). It shares
no code and no numbers with check.py, so that a wrong one shows.

Each test says what check.py must find, line by line, and that it finds
nothing else.
"""

import contextlib
import errno
import hashlib
import io
import os
import random
import re
import runpy
import struct
import subprocess
import sys
import tempfile
import time
import unittest
import zlib
from unittest import mock

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import check  # noqa: E402

SEED, ROUNDS = 1, 120
ONES = 0xFFFFFFFF
NONE = bytes(32)                               # a Ref that means "all zero"
NEWER = "THIS DISK WAS WRITTEN BY A NEWER PILOT OS"
NOTHING = "note: nothing behind this can be checked"


def digest(data):
    return hashlib.sha256(data).digest()


def u(size, value):
    return value.to_bytes(size, "little")


def s(text):
    """`str` of 9.2: u32 length and bytes."""
    text = text if isinstance(text, bytes) else text.encode()
    return u(4, len(text)) + text


# ---------------------------------------------------------------------------
# Records (9.2): each function gives (kind, body)
# ---------------------------------------------------------------------------

def FORMAT(machine, tool="test"):
    return 1, machine + s(tool)


def BOOT(starts, older=0):
    return 2, u(8, starts) + digest(b"floor") + u(1, older)


def WORLD(world, pages, levels=3, name="a world"):
    return 3, u(1, world) + u(4, pages) + u(1, levels) + s(name)


def MOMENT(world, moment, parent, why, step, root, written, regs=bytes(672), note=""):
    return 4, u(1, world) + u(4, moment) + u(4, parent) + u(1, why) + u(4, step) + root + u(4, written) + s(regs) + s(note)


def THIN(world, moments):
    return 5, u(1, world) + u(2, len(moments)) + b"".join(u(4, m) for m in moments)


def BACK(world, to, kept_as, by, note=""):
    return 6, u(1, world) + u(4, to) + u(4, kept_as) + u(1, by) + s(note)


def STEP(step, world, tool, args, code=0, out_len=0):
    return 7, u(4, step) + u(1, world) + u(1, tool) + s(args) + struct.pack("<i", code) + u(8, out_len)


def RULE(place, name="news", on=1, read=2, send=1, trust=1, fields=(1, 2, 3, 4)):
    return 8, (u(1, place) + u(1, on) + s(name) + s(name + ".test") + u(2, 443) + s("10.0.2.2:9444") + u(1, trust) + bytes(32)
               + u(1, read) + u(1, send) + u(8, 1 << place % 64) + u(8, 1000) + s("authorization") + s("Bearer ") + s("/pay")
               + u(2, len(fields)) + b"".join(s("field") + u(1, kind) + u(4, 100) + s("alice\nbob") for kind in fields)
               + u(2, 1) + s("/git-upload-pack"))


def KEY(place, sealed=bytes(60)):
    return 9, u(1, place) + s(sealed)


def READ(read, world, place, request):
    return 10, u(4, read) + u(1, world) + u(1, place) + s(request)


def ASK(send, world, place, step, verdict, other=0, amount=0, once="", request=b"", why=""):
    return 11, (u(4, send) + u(1, world) + u(1, place) + u(4, step) + u(1, verdict) + u(4, other) + s(why)
                + u(8, amount) + s(once) + s(request))


def DECIDE(send, what, by=2):
    return 12, u(4, send) + u(1, what) + u(1, by)


def SENDING(send):
    return 13, u(4, send)


def ANSWER(of, number, result, answer=b"", kept=None):
    kept = (answer if of == 2 else b"") if kept is None else kept
    return 14, u(1, of) + u(4, number) + u(1, result) + u(8, len(answer)) + digest(answer) + s(kept)


def STOP(by=1):
    return 15, u(1, by)


GO = 16, b""
CLEAR = 17, b""


def BROKE(world, times=1):
    return 18, u(1, world) + u(4, 14) + u(8, 2) + u(8, 0xE8CE5D102) + u(8, 0x40101000) + u(1, times)


def SHOWN(send, step):
    return 19, u(4, send) + u(4, step)


def RUN(cmd):
    """The arguments of the tool `run` (section 11)."""
    return s(cmd) + s("/root") + u(4, 60)


# ---------------------------------------------------------------------------
# The disk (9.1 and 9.3)
# ---------------------------------------------------------------------------

class Disk:
    """A small disk of Pilot OS. `blocks` holds the blocks of partition 2 that are not zero."""

    FIRST = 24576                              # the byte where partition 2 begins

    def __init__(self, pages=(300, 200), rec_blocks=200, page_blocks=6000, swap=False):
        self.blocks, self.machine = {}, digest(b"machine")[:16]
        self.pages, self.rec_blocks, self.page_blocks = pages, rec_blocks, page_blocks
        self.rec_start, self.page_start = (1 + page_blocks, 1) if swap else (1, 1 + rec_blocks)
        self.free = self.page_start
        self.size = 1 + rec_blocks + page_blocks
        self.super()
        self.n, self.no, self.time = 0, 0, 1_798_340_000 * 10**9
        self.codes = []                        # the record code at the end of each group
        self.ends = []                         # its first and its last record block
        self.trees = {}                        # (world, moment) -> pages, leaves, middles, root; each a dict of Refs
        self.now = {}                          # world -> its present moment
        self.moments, self.steps = [0] * len(pages), [0] * len(pages)      # how many there are

    def super(self, magic=b"PILOTDSK", version=1, block=4096, blocks=None, rec=None, page=None, zero=b""):
        rec, page = rec or (self.rec_start, self.rec_blocks), page or (self.page_start, self.page_blocks)
        head = (magic + u(4, version) + u(4, block) + u(8, self.size if blocks is None else blocks)
                + b"".join(u(8, v) for v in rec + page) + self.machine + digest(b"salt") + zero).ljust(4064, b"\0")
        self.blocks[0] = head + digest(head)
        self.prev = digest(head)

    # The record

    def rec_block(self, flags, who, part, used=None, zero=b"\0\0\0", magic=b"PILOTREC", n=None):
        head = (magic + u(8, self.n if n is None else n) + u(2, flags) + u(2, len(part) if used is None else used)
                + u(1, who) + zero + self.prev + part.ljust(4008, b"\0"))
        self.prev = digest(head)
        self.blocks[self.rec_start + self.n] = head + self.prev
        self.n += 1

    def record(self, kind, body, no=None, size=None, zero=0):
        self.no = self.no + 1 if no is None else no
        self.time += 10**9
        return u(2, kind) + u(2, zero) + u(4, len(body) if size is None else size) + u(8, self.no) + u(8, self.time) + body

    def data(self, who, data):
        """A group with these bytes."""
        parts = [data[i:i + 4008] for i in range(0, len(data), 4008)] or [b""]
        first = self.n
        for i, part in enumerate(parts):
            self.rec_block((i == 0) | (i == len(parts) - 1) << 1, who, part)
        self.ends.append((first, self.n - 1))
        self.codes.append("%d-%s" % (self.no, self.prev[:8].hex()))

    def log(self, who, *records):
        self.data(who, b"".join(self.record(kind, body) for kind, body in records))

    # The pages

    def put(self, data):
        self.blocks[self.free] = data.ljust(4096, b"\0")
        self.free += 1
        return u(8, self.free - 1) + digest(self.blocks[self.free - 1])[:24]

    def nodes(self, tree, changed):
        """Writes the nodes above the changed pages."""
        for level in (1, 2, 3):
            changed = {i >> 7 for i in changed}
            for i in sorted(changed):
                node = b"".join(tree[level - 1].get(i * 128 + k, NONE) for k in range(128))
                tree[level][i] = self.put(node) if any(node) else NONE

    def add(self, world, why, tree, written, step=0, extra=()):
        moment, parent = self.moments[world], self.now.get(world, 0)
        self.moments[world] += 1
        self.trees[world, moment], self.now[world] = tree, moment
        self.log(world, MOMENT(world, moment, parent, why, step, tree[3].get(0, NONE), written), *extra)
        return moment

    def save(self, world, why, changes, step=0, extra=()):
        """A moment, as 9.3 says: pages, nodes, then the group with MOMENT and what belongs to it."""
        tree = [dict(level) for level in self.trees.get((world, self.now.get(world)), [{}] * 4)]
        changed = set()
        for page, data in changes.items():
            old, full = tree[0].get(page, NONE), data.ljust(4096, b"\0")
            if any(data) and old[8:] != digest(full)[:24] or not any(data) and old != NONE:
                tree[0][page] = self.put(full) if any(data) else NONE
                changed.add(page)
        self.nodes(tree, changed)
        return self.add(world, why, tree, len(changed), step, extra)

    def craft(self, world, written, pages={}, leaves={}):
        """A moment of which some Refs are made by hand."""
        tree = [dict(level) for level in self.trees[world, self.now[world]]]
        tree[0].update(pages)
        leaf = {i >> 7 for i in pages}
        for i in leaf:
            tree[1][i] = self.put(b"".join(tree[0].get(i * 128 + k, NONE) for k in range(128)))
        tree[1].update(leaves)
        tree[2][0] = self.put(b"".join(tree[1].get(k, NONE) for k in range(128)))
        tree[3][0] = self.put(b"".join(tree[2].get(k, NONE) for k in range(128)))
        return self.add(world, 2, tree, written)

    def step(self, world, cmd, changes, code=0, out_len=6):
        self.steps[world] += 1
        step = self.steps[world]
        return self.save(world, 1, changes, step, [STEP(step, world, 1, RUN(cmd), code, out_len)])

    def back(self, world, to, by, changes=None):
        """Going back, as 9.4 says."""
        kept = ONES if changes is None else self.save(world, 3, changes)
        self.log(255 if by in (2, 4) else world, BACK(world, to, kept, by))
        self.now[world] = to

    def start(self, starts, older=0, answers=(), go=True):
        """What a start writes: BOOT, a BACK for each world, an ANSWER for what is open, and GO after the key G."""
        self.log(255, BOOT(starts, older))
        for world in sorted(self.now):
            self.back(world, self.now[world], 4)
        for world, answer in answers:
            self.log(world, answer)
        if go:
            self.log(255, GO)

    def epoch(self, world):
        return {0: b"PILOTWLD" + u(8, self.no)}

    def block(self, world, moment, level, i=0):
        """The number of a block of a tree. Levels: 0 page, 1 leaf, 2 middle, 3 root."""
        return int.from_bytes(self.trees[world, moment][level][i][:8], "little")

    def sum(self, world, moment):
        """The sum over the pages 1 to the last, from the pages and not from the tree."""
        total, pages = hashlib.sha256(), self.trees[world, moment][0]
        for page in range(1, self.pages[world]):
            block = int.from_bytes(pages.get(page, NONE)[:8], "little")
            total.update(self.blocks[block] if block else bytes(4096))
        return total.hexdigest()

    # Damage

    def flip(self, block, byte, bit=0, resum=False):
        """Changes one bit. With `resum` the block gets a right sum again."""
        data = bytearray(self.blocks.get(block, bytes(4096)))
        data[byte] ^= 1 << bit
        self.blocks[block] = bytes(data[:4064]) + (digest(data[:4064]) if resum else bytes(data[4064:]))

    def wipe(self, first, last):
        """Empties the record blocks from first to last."""
        for n in range(first, last + 1):
            self.blocks.pop(self.rec_start + n, None)

    def group(self, no):
        """The first block of the group that ends with this record."""
        return next(first for (first, _), code in zip(self.ends, self.codes) if code.startswith("%d-" % no))

    def records_up_to(self, block):
        return max(int(code.split("-")[0]) for (_, last), code in zip(self.ends, self.codes) if last <= block)

    def records(self, first, last):
        """Which records lie in the groups of these blocks. As check.py says it."""
        ends = [0] + [int(code.split("-")[0]) for code in self.codes]
        hit = [i for i, (a, b) in enumerate(self.ends) if a <= last and b >= first]
        a, b = ends[hit[0]] + 1, ends[hit[-1] + 1]
        return "record %d" % a if a == b else "records %d to %d" % (a, b)

    # The file

    @staticmethod
    def gpt(here, other, table, rows, last, size=92, count=128, each=128):
        head = struct.pack("<8s4I4Q16sQ3I", b"EFI PART", 0x10000, size, 0, 0, here, other, 6, last, bytes(16),
                           table, count, each, zlib.crc32(rows)).ljust(size, b"\0")
        return head[:16] + u(4, zlib.crc32(head)) + head[20:]

    def rows(self, sector=512):
        kind = bytes.fromhex("4f4c4950" "4854" "5349" "544f" "525900000001")      # 50494c4f-5448-4953-544f-525900000001
        first = self.FIRST // sector
        rows = [(bytes(range(16)), first - 1, first - 1), (kind, first, first + self.size * 4096 // sector - 1)]
        return b"".join(k + bytes(16) + u(8, a) + u(8, b) + bytes(80) for k, a, b in rows).ljust(128 * 128, b"\0")

    def end(self, sector=512):
        """The sector behind partition 2."""
        return (self.FIRST + self.size * 4096) // sector

    def write(self, path, sector=512):
        """The whole disk as a sparse file: GPT, partition 1 (empty), partition 2, second GPT."""
        end, rows = self.end(sector), self.rows(sector)
        last = end + len(rows) // sector
        with open(path, "wb") as f:
            f.truncate((last + 1) * sector)
            for at, data in ((1, self.gpt(1, last, 2, rows, end - 1)), (2, rows),
                             (end, rows), (last, self.gpt(last, 1, end, rows, end - 1))):
                f.seek(at * sector)
                f.write(data)
            for block, data in self.blocks.items():
                f.seek(self.FIRST + block * 4096)
                f.write(data)


POST = b"POST /pay HTTP/1.1\r\nhost: bank.test\r\nauthorization: Bearer [key]\r\n\r\n" + '{"to":"J\u00f6rg \\"\x1b[2J"}\n'.encode()
GET = b"GET /list?a=1 HTTP/1.1\r\nhost: news.test\r\n\r\n"


def base(**size):
    """Two worlds after their first start: the records 1 to 13, one block for each group."""
    d = Disk(**size)
    d.log(255, FORMAT(d.machine), WORLD(0, 300, name="world 0"), WORLD(1, 200, name="world 1"),
          RULE(1), RULE(2, "bank", send=2), RULE(3, "shut", read=0, send=0), RULE(4, "asks", read=1, send=0))
    d.save(0, 0, {0: b"PILOTWLD", 5: b"five", 130: b"one hundred and thirty", 299: b"the last"})
    d.save(1, 0, {0: b"PILOTWLD", 7: b"seven"})
    d.start(1)
    return d


def full(**size):
    """A disk with every kind of record. World 0 keeps the moments 0, 2, 3 and 4, and 4 is the present one."""
    d = base(**size)
    d.log(255, KEY(2))
    d.step(0, "echo hello", {**d.epoch(0), 5: b"FIVE"})                             # moment 1, step 1
    d.log(0, READ(1, 0, 1, GET))
    d.log(0, ANSWER(1, 1, 0, b"HTTP/1.1 200 OK\r\n\r\nnews"))
    d.log(0, ASK(1, 0, 2, 2, 1, amount=1234, once="a1", request=POST))              # goes by itself
    d.log(0, SENDING(1))
    d.log(0, ANSWER(2, 1, 0, b"HTTP/1.1 200 OK\r\n\r\npaid"))
    d.log(0, ASK(2, 0, 1, 2, 2, request=POST + b"2"))                               # held, released, and then the power fails
    d.log(255, DECIDE(2, 1))
    d.log(0, SENDING(2))
    d.save(0, 2, {130: b"the timer"})                                               # moment 2
    d.start(2, answers=[(0, ANSWER(2, 2, 2))])
    d.log(0, SHOWN(2, 1), ASK(0, 0, 2, 2, 3, other=1), ASK(0, 0, 2, 2, 4, other=2))
    d.log(0, ASK(3, 0, 1, 0, 2, request=POST + b"3"), ASK(4, 0, 4, 0, 2, request=GET), ASK(0, 0, 4, 2, 2, other=4))
    d.log(255, DECIDE(3, 2))
    d.log(0, DECIDE(4, 3, 1))
    d.log(0, ASK(5, 0, 2, 2, 1, request=POST + b"5"))                               # may go, but the world breaks first
    d.log(0, BROKE(0))
    d.back(0, 2, 3, {256: b"broken"})                                               # keeps moment 3
    d.log(0, ANSWER(2, 5, 1))
    d.steps[0] += 1
    d.log(0, STEP(2, 0, 1, RUN("break"), -4))
    d.log(255, STOP())
    d.log(255, CLEAR)
    d.log(255, GO)
    d.step(0, "echo again", {**d.epoch(0), 5: b"", 6: b"six"}, code=3)              # moment 4, step 3
    d.log(0, THIN(0, [1]))
    d.step(1, "ls", {**d.epoch(1), 7: b"SEVEN"})                                    # moment 1 of world 1
    d.log(1, READ(2, 1, 1, GET))
    return d


OPEN = [(1, ANSWER(1, 2, 2))]                  # what a start after full() has to answer


class Case(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory()
        cls.path = os.path.join(cls.folder.name, "disk.img")

    @classmethod
    def tearDownClass(cls):
        cls.folder.cleanup()

    def run_check(self, disk, *args):
        """Runs check.py on a Disk, or on the file that is there. Gives the exit code and the text."""
        if disk is not None:
            disk.write(self.path)
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
            try:
                code = check.main([self.path] + [str(a) for a in args])
            except SystemExit as end:
                code = end.code
        text = out.getvalue()
        self.assertIsNone(re.search(r"[^\n -~]", text), "only printable ASCII may come out")
        return code, text

    def finds(self, disk, *lines):
        """check.py DISK must find exactly this, in any order."""
        code, text = self.run_check(disk)
        found = [line for line in text.split("\n") if re.match("(wrong|strange|note): ", line)]
        self.assertEqual(sorted(found), sorted(lines))
        wrong, strange = (sum(line.startswith(word) for line in lines) for word in ("wrong", "strange"))
        self.assertEqual(code, 1 if wrong else 0)
        last = ("all is right" if not wrong + strange else "nothing is wrong" if not wrong else
                "1 thing is wrong" if wrong == 1 else "%d things are wrong" % wrong)
        self.assertEqual(text.split("\n")[-2].split(",")[0], last)
        return text


# ---------------------------------------------------------------------------
# Disks with nothing wrong
# ---------------------------------------------------------------------------

class Right(Case):
    def test_every_kind_of_record(self):
        d = full()
        kinds = set()
        for first, last in d.ends:
            data = b"".join(d.blocks[1 + n][56:56 + struct.unpack_from("<H", d.blocks[1 + n], 18)[0]] for n in range(first, last + 1))
            while data:
                kinds.add(data[0])
                data = data[24 + struct.unpack_from("<I", data, 4)[0]:]
        self.assertEqual(kinds, set(range(1, 20)))
        text = self.finds(d)
        self.assertTrue(text.startswith("partition 2: 6201 blocks from byte 24576. Record blocks: 200, page blocks: 6000\n"))
        self.assertIn("record: %d records, the last one ends in block %d, code %s\n" % (d.no, d.n - 1, d.codes[-1]), text)
        self.assertIn("starts: 2, the counter of the PC was at 2\n", text)
        self.assertIn("reads: 1 sent without an answer yet, 1 answered\n", text)
        self.assertIn("sends: 1 answered, 1 closed as never left, 1 closed as unclear, 1 dropped, 1 withdrawn\n", text)

    def test_list_of_moments(self):
        """Which are kept, why they were made, which step belongs to them, and which one is the present state."""
        text = self.finds(full())
        rows = re.findall(r"^  (?:moment|step) .*", text, re.M)
        want = [
            r"  moment 0  \S+ \S+  first  +4 pages changed",
            r"  moment 2  \S+ \S+  timer  +1 pages changed",
            r"  moment 3  \S+ \S+  before going back  +1 pages changed",
            r'  moment 4  \S+ \S+  end of step 3  +3 pages changed  PRESENT  after moment 2  run "echo again", exit 3',
            r'  step 2 has no moment: run "break", the world broke, stopped or was put back',
            r"  moment 0  \S+ \S+  first  +2 pages changed",
            r'  moment 1  \S+ \S+  end of step 1  +2 pages changed  PRESENT  run "ls", exit 0',
        ]
        self.assertEqual(len(rows), len(want), rows)
        for row, pattern in zip(rows, want):
            self.assertRegex(row, "^" + pattern + "$")
        self.assertIn("  5 moments made, 4 kept, 1 dropped, ", text)
        self.assertIn("\n  moment 0  2026-12-27 02:53:28  first ", text)       # record 8: 8 s after self.time in Disk

    def test_present_state_after_going_back(self):
        d = full()
        d.back(0, 0, 2, {9: b"nine"})
        text = self.finds(d)
        self.assertRegex(text, r"(?m)^  moment 0  .*  PRESENT$")
        self.assertRegex(text, r"(?m)^  moment 5  .*  before going back .* pages changed$")

    def test_a_world_without_a_moment_and_no_world_at_all(self):
        d = Disk()
        d.log(255, FORMAT(d.machine), WORLD(0, 300))
        self.assertIn("  no moment\n", self.finds(d))
        d = Disk()
        d.log(255, FORMAT(d.machine))
        self.finds(d)

    def test_steps_without_a_moment(self):
        """Only the newest 20 are listed."""
        d = base()
        for step in range(1, 22):
            text = self.finds(d)
            self.assertNotIn("older steps", text)
            d.log(0, STEP(step, 0, 1, RUN("x"), -3))
        text = self.finds(d)
        self.assertEqual([int(n) for n in re.findall(r"(?m)^  step (\d+) has no moment", text)], list(range(2, 22)))
        self.assertIn("\n  and so have older steps\n", text)

    def test_worlds_share_blocks(self):
        """Moments of two worlds may share pages and whole nodes (9.6)."""
        d = Disk()
        d.log(255, FORMAT(d.machine), WORLD(0, 300), WORLD(1, 200))
        d.save(0, 0, {0: b"PILOTWLD", 5: b"five"})
        d.add(1, 0, d.trees[0, 0], 2)
        d.start(1)
        d.step(1, "ls", {6: b"six"})
        text = self.finds(d)
        self.assertEqual(re.findall(r"(\d+) blocks of the page area", text), ["5", "9"])      # a shared block counts for both
        d.flip(d.block(0, 0, 0, 5), 0)
        self.finds(d, "wrong: block %d (page 5) is damaged: its sum is wrong. Used by moment 0 of world 0 and moments 0 to 1 of world 1"
                   % d.block(0, 0, 0, 5),
                   "note: WORLD 0 IS DAMAGED: none of its moments is whole", "note: WORLD 1 IS DAMAGED: none of its moments is whole")

    def test_a_group_of_1024_blocks(self):
        d = base(rec_blocks=1300)
        data = d.record(*KEY(1, bytes(4008 * 1024 - 24 - 5)))
        self.assertEqual(len(data), 4008 * 1024)
        d.data(255, data)
        d.log(255, GO)
        self.finds(d)

    def test_old_pieces_behind_the_end(self):
        """After a power cut the next start writes over the first pieces. The others stay, and that is no damage."""
        d = full()
        at, prev, no = d.n, d.prev, d.no
        d.log(0, STEP(4, 0, 1, RUN(b"x" * 26000), -3))
        self.assertEqual(d.n - at, 7)
        d.wipe(at + 3, at + 3)
        d.n, d.prev, d.no = at, prev, no
        d.start(3, answers=OPEN)
        self.assertEqual(d.n - at, 5)
        self.finds(d, "note: behind the end of the record, at block %d, lie 2 pieces of a group that was never finished: %d to %d. "
                      "A power cut leaves that. Damage in the last group looks the same" % (at + 5, at + 5, at + 6))

    def test_start_counter(self):
        """BOOT says with `older` what the counter of the PC told (9.5, point 6)."""
        d = base()
        older = d.no + 1
        d.start(3, 1)
        other = d.no + 1
        d.start(3, 2)
        d.start(4)
        self.finds(d, "note: at start 3 (record %d) the disk was older than the PC expected" % older,
                   "note: at start 3 (record %d) the disk came from another PC" % other)

    def test_the_pages_before_the_record(self):
        """The superblock says where the two areas lie. Nothing says that the record comes first."""
        d = full(swap=True)
        text = self.finds(d)
        self.assertIn("code %s\n" % d.codes[-1], text)
        self.assertEqual(self.run_check(None, "--mem", 0, 4)[1].split()[0], d.sum(0, 4))
        n, block = d.group(16), d.block(0, 0, 0, 5)
        self.assertEqual((d.rec_start, d.page_start, d.size), (6001, 1, 6201))
        d.flip(0, 80)                          # the salt; the numbers are still right, and pages may lie from block 1 on
        self.finds(d, "wrong: the superblock is damaged: its sum is wrong")
        d.flip(0, 80)
        d.flip(d.rec_start + n, 100)
        d.flip(block, 0)
        self.finds(d, "wrong: record block %d is damaged: its sum is wrong. THE RECORD IS DAMAGED AT BLOCK %d" % (n, n),
                   "note: lost here: records 15 to 16",
                   "strange: block %d (page 5) is damaged: its sum is wrong. Used by moment 0 of world 0. "
                   "Or a record that is lost or unknown has dropped that" % block)

    def test_a_world_of_one_page(self):
        d = Disk(pages=(1,))
        d.log(255, FORMAT(d.machine), WORLD(0, 1))
        d.save(0, 0, {0: b"PILOTWLD"})
        self.finds(d)
        self.assertEqual(self.run_check(None, "--mem", 0, 0), (0, "%s  world 0, moment 0, pages 1 to 0\n" % digest(b"").hex()))

    def test_sectors_of_4096_bytes(self):
        d = full()
        d.write(self.path, 4096)
        self.finds(None)


# ---------------------------------------------------------------------------
# One flipped bit
# ---------------------------------------------------------------------------

class Damage(Case):
    def test_gpt(self):
        d = full()
        end = d.end()
        d.write(self.path)
        for name, sector, header in (("first", 1, 1), ("first", 2, 1), ("second", end, end + 32), ("second", end + 32, end + 32)):
            for byte in (3, 17, 41, 91):
                with self.subTest(name, sector=sector, byte=byte), open(self.path, "r+b", buffering=0) as f:
                    old = os.pread(f.fileno(), 1, sector * 512 + byte)
                    os.pwrite(f.fileno(), bytes([old[0] ^ 4]), sector * 512 + byte)
                    why = ("the sum of its table is wrong" if sector != header else
                           "it does not begin with EFI PART" if byte == 3 else "the sum of its header is wrong")
                    self.finds(None, "wrong: the %s copy of the GPT, in sector %d, is damaged: %s" % (name, header, why))
                    os.pwrite(f.fileno(), old, sector * 512 + byte)
        self.finds(None)

    def test_gpt_with_a_right_sum(self):
        d = full()
        last, rows = d.end() + 32, d.rows()
        size, where = "its table has an impossible size", "it says that it lies in sector %d and the other copy in sector %d"
        for change, why in (
                (dict(here=2), where % (2, last)), (dict(other=1), where % (1, 1)), (dict(here=2, other=1), where % (2, 1)),
                (dict(each=127), size), (dict(each=4097), size), (dict(count=1025), size),
                (dict(size=513), "the sum of its header is wrong"), (dict(size=512), None),      # it may fill its sector
                (dict(count=2, rows=rows[:256]), None), (dict(count=0, rows=b""), None),
                (dict(count=2, each=4096, rows=rows[:128].ljust(4096, b"\0") + rows[128:256].ljust(4096, b"\0")), None)):
            with self.subTest(str(change)[:60]):
                d.write(self.path)
                with open(self.path, "r+b") as f:
                    f.seek(512)
                    f.write(d.gpt(**{"here": 1, "other": last, "table": 2, "rows": rows, "last": d.end() - 1, **change}))
                    f.seek(1024)
                    f.write(change.get("rows", rows))
                more = ["wrong: the first copy of the GPT, in sector 1, is damaged: " + why] if why else []
                if change.get("count") == 0:
                    more = ["wrong: the two copies of the GPT name different partitions"]
                self.finds(None, *more)

    def test_superblock(self):
        """Every field. What it says is still used where it can be true."""
        damaged = "wrong: the superblock is damaged: its sum is wrong"
        for name, byte, bit, more in (
                ("magic", 2, 3, []), ("version", 8, 3, []), ("block", 13, 3, []), ("blocks", 17, 3, []), ("rec_blocks", 32, 3, []),
                ("page_blocks", 48, 4, []), ("machine", 60, 3, []), ("salt", 80, 3, []), ("zero", 2000, 3, []), ("sum", 4070, 3, []),
                # With these the areas cannot be true.
                ("rec_start", 24, 2, [NOTHING]), ("rec_start", 24, 0, [NOTHING]), ("rec_blocks", 38, 0, [NOTHING]),
                ("page_start", 40, 1, [NOTHING]), ("page_start", 47, 7, [NOTHING])):
            with self.subTest(name, byte=byte, bit=bit):
                d = full()
                d.flip(0, byte, bit)
                self.finds(d, damaged, *more)

    def test_each_field_of_a_record_block(self):
        fields = {"magic": 1, "n": 8, "flags": 16, "used": 18, "who": 20, "zero": 22, "prev": 30, "data": 60,
                  "data not used": 4000, "sum": 4064}
        for name, byte in fields.items():
            with self.subTest(name):
                d = full()
                n = d.group(16)                # MOMENT 1 and STEP 1
                d.flip(1 + n, byte, 1)
                text = self.finds(d, "wrong: record block %d is damaged: its sum is wrong. THE RECORD IS DAMAGED AT BLOCK %d" % (n, n),
                                  "note: lost here: records 15 to 16")
                self.assertIn("Records are lost or unknown, so this list may not be right", text)

    def test_every_record_block(self):
        """A flipped bit in any block is damage, except in the last group: that looks like a power cut."""
        rnd = random.Random(SEED)
        for n in range(full().n):
            with self.subTest(block=n):
                d = full()
                d.flip(1 + n, rnd.randrange(4096), rnd.randrange(8))
                if n < d.ends[-1][0]:
                    self.finds(d, "wrong: record block %d is damaged: its sum is wrong. THE RECORD IS DAMAGED AT BLOCK %d" % (n, n),
                               "note: lost here: " + d.records(n, n))
                else:
                    self.finds(d, "note: behind the end of the record, at block %d, lie 1 piece of a group that was never finished: %d. "
                                  "A power cut leaves that. Damage in the last group looks the same" % (n, n))

    def test_two_damaged_record_blocks(self):
        """9.5 stops at the first one. check.py names them all."""
        d = full()
        d.flip(1 + 9, 100)
        d.flip(1 + 20, 100)
        self.finds(d, "wrong: record block 9 is damaged: its sum is wrong. THE RECORD IS DAMAGED AT BLOCK 9",
                   "wrong: record block 20 is damaged: its sum is wrong",
                   "note: lost here: " + d.records(9, 9), "note: lost here: " + d.records(20, 20))

    def test_damage_and_a_break_behind_it(self):
        """Block 4 of a long group is damaged, block 5 is whole, and the next group does not follow it."""
        d, at = Cut.long()
        d.prev = digest(b"another block")
        d.log(255, GO)
        d.flip(1 + at + 4, 100)
        self.finds(d, "wrong: record block %d is damaged: its sum is wrong. THE RECORD IS DAMAGED AT BLOCK %d" % (at + 4, at + 4),
                   "wrong: record block %d does not follow block %d: it names another sum as the one before it" % (at + 6, at + 5),
                   "note: lost here: record %d" % (d.no - 1))

    def test_a_break_and_damage_behind_it(self):
        """Block n is whole and does not follow, and the one behind it is damaged. Each gets one line."""
        d = full()
        n, d.prev = d.n, digest(b"another block")
        for _ in range(3):
            d.log(255, GO)
        d.flip(1 + n + 1, 100)
        self.finds(d, "wrong: record block %d does not follow block %d: it names another sum as the one before it. "
                      "THE RECORD IS DAMAGED AT BLOCK %d" % (n, n - 1, n),
                   "wrong: record block %d is damaged: its sum is wrong" % (n + 1), "note: lost here: record %d" % (d.no - 1))

    def test_each_block_of_a_long_group(self):
        """The blocks behind the damaged one are whole and stay in their order, so only that one is named."""
        for i in range(6):
            d, at = Cut.long()
            d.log(255, GO)
            d.flip(1 + at + i, 100)
            with self.subTest(i):
                self.finds(d, "wrong: record block %d is damaged: its sum is wrong. THE RECORD IS DAMAGED AT BLOCK %d" % (at + i, at + i),
                           "note: lost here: record %d" % (d.no - 1))

    def test_a_file_that_was_cut(self):
        d = full()
        last = d.free - 1
        self.assertEqual(last, d.block(1, 1, 3))
        d.write(self.path)
        os.truncate(self.path, d.FIRST + last * 4096)
        self.finds(None, "wrong: the second copy of the GPT, in sector %d, is damaged: it cannot be read" % (d.end() + 32),
                   "wrong: partition 2 goes on behind the end of the disk",
                   "wrong: block %d (root node) is damaged: it cannot be read. Used by moment 1 of world 1" % last,
                   "note: world 1 would start at moment 0: moment 1 is damaged")
        # Only the superblock and the first five record blocks are left. Then only the superblock. Then not even that.
        cut = ["wrong: the second copy of the GPT, in sector %d, is damaged: it cannot be read" % (d.end() + 32),
               "wrong: partition 2 goes on behind the end of the disk"]
        os.truncate(self.path, d.FIRST + 6 * 4096)
        self.assertIn("record: %d records, the last one ends in block 4, code %s\n" % (d.records_up_to(4), d.codes[4]),
                      self.finds(None, *cut, "wrong: record blocks that cannot be read: 5 to 199. The record may go on there",
                                 *["wrong: block %d (root node) is damaged: it cannot be read. Used by moment 0 of world %d" % (d.block(w, 0, 3), w)
                                   for w in (0, 1)],
                                 *["note: WORLD %d IS DAMAGED: none of its moments is whole" % w for w in (0, 1)]))
        os.truncate(self.path, d.FIRST + 4096)
        self.finds(None, *cut, "wrong: record blocks that cannot be read: 0 to 199. The record may go on there",
                   "wrong: there is no record that can be read", NOTHING)
        os.truncate(self.path, d.FIRST)
        got, text = self.run_check(None)
        self.assertEqual((got, text.split(": ")[-1]), (2, "the superblock, block 0 of partition 2, cannot be read\n"))
        d.write(self.path)
        os.truncate(self.path, d.end() * 512)  # it ends right behind partition 2
        self.finds(None, "wrong: the second copy of the GPT, in sector %d, is damaged: it cannot be read" % (d.end() + 32))

    def test_errors_of_the_disk(self):
        """Blocks that the disk does not give. A second try can take seconds, so there is only one."""
        d = full()
        d.write(self.path)
        page, n, tries, real = d.block(0, 0, 0, 299), 20, [], os.pread

        def pread(file, size, at):
            block = (at - d.FIRST) // 4096
            tries.append(block)
            if block in (page, 1 + n):
                raise OSError(5, "Input/output error")
            return real(file, size, at)
        with mock.patch.object(os, "pread", pread):
            self.finds(None, "wrong: record block %d is damaged: it cannot be read. THE RECORD IS DAMAGED AT BLOCK %d" % (n, n),
                       "note: lost here: " + d.records(n, n),
                       "wrong: block %d (page 299) is damaged: it cannot be read. Used by moments 0, 2 to 4 of world 0" % page,
                       "note: WORLD 0 IS DAMAGED: none of its moments is whole")
        self.assertEqual(tries.count(page), 1)

    def test_each_page_is_read_once(self):
        """However many moments share it, and also if it is damaged."""
        d = full()
        for i in range(20):
            d.save(0, 2, {7: b"%d" % i})
        page, reads, real = d.block(0, 0, 0, 299), [], os.pread
        d.flip(page, 0)
        d.write(self.path)

        def pread(file, size, at):
            reads.append((at - d.FIRST) // 4096)
            return real(file, size, at)
        with mock.patch.object(os, "pread", pread):
            self.finds(None, "wrong: block %d (page 299) is damaged: its sum is wrong. Used by moments 0, 2 to 24 of world 0" % page,
                       "note: WORLD 0 IS DAMAGED: none of its moments is whole")
        pages = {int.from_bytes(ref[:8], "little") for (w, m), tree in d.trees.items() if (w, m) != (0, 1) for ref in tree[0].values()} - {0}
        self.assertEqual({reads.count(block) for block in pages}, {1})

    def test_wiped_record_blocks(self):
        d = full()
        d.wipe(9, 11)
        self.finds(d, "wrong: record block 9 is damaged: it is empty. THE RECORD IS DAMAGED AT BLOCK 9",
                   "wrong: record block 10 is damaged: it is empty", "wrong: record block 11 is damaged: it is empty",
                   "note: lost here: " + d.records(9, 11))

    def test_a_changed_block_with_a_right_sum(self):
        """Somebody who can write the disk can make a right sum. Then the next block does not follow."""
        d = full()
        d.flip(1 + 9, 56 + 16, resum=True)     # the time of a record
        self.finds(d, "wrong: record block 10 does not follow block 9: it names another sum as the one before it. "
                      "THE RECORD IS DAMAGED AT BLOCK 10")
        # In the last block only the record code tells.
        d = full()
        d.flip(d.n, 56 + 16, resum=True)
        self.finds(d)
        code = "%d-%s" % (d.no, d.blocks[d.n][4064:4072].hex())
        self.assertEqual(self.run_check(None, "--code", d.codes[-1]), (
            1, "no: this point is missing. Record %d is there, but its code is %s, so this is another history\n" % (d.no, code)))

    def test_the_first_record_block(self):
        """Without it nobody knows the places and how big the worlds are. The rest can still be checked."""
        d = full()
        d.log(255, BACK(2, 0, ONES, 2))        # after the loss not even this is surely wrong, but it makes no world 2
        d.flip(1, 100)
        block = d.block(0, 4, 0, 6)
        d.flip(block, 5)
        text = self.finds(d, "wrong: record block 0 is damaged: its sum is wrong. THE RECORD IS DAMAGED AT BLOCK 0",
                          "note: lost here: records 1 to 7",
                          "wrong: block %d (page 6) is damaged: its sum is wrong. Used by moment 4 of world 0" % block,
                          "note: world 0 would start at moment 3: moment 4 is damaged")
        self.assertIn("\nworld 0, its WORLD record is lost. ", text)
        self.assertNotIn("world 2", text)
        self.assertEqual(self.run_check(None, "--mem", 0, 0)[1].split("\n")[0],
                         "no: the WORLD record of world 0 is lost, so nobody knows its last page")

    def test_the_first_record_blocks(self):
        """The first moments and steps are lost too. Then the numbers do not begin at 0 and 1, and that is no new fault."""
        d = full()
        last = d.group(19)
        d.wipe(1, last)
        d.flip(1, 100)
        text = self.finds(d, "wrong: record block 0 is damaged: its sum is wrong. THE RECORD IS DAMAGED AT BLOCK 0",
                          *["wrong: record block %d is damaged: it is empty" % n for n in range(1, last + 1)],
                          "note: lost here: " + d.records(0, last))
        self.assertRegex(text, r"(?m)^  moment 4  .*  PRESENT")

    def test_pages_and_nodes(self):
        """The damaged block gets its name, and the moments that use it."""
        three = "note: world 0 would start at moment 3: moment 4 is damaged"
        for world, moment, level, i, name, users, count, notes in (
                (0, 0, 3, 0, "root node", "moment 0", 1, []),
                (0, 4, 3, 0, "root node", "moment 4", 1, [three]),
                (0, 0, 2, 0, "middle node for pages 0 to 16383", "moment 0", 1, []),
                (0, 0, 1, 0, "leaf node for pages 0 to 127", "moment 0", 1, []),
                (0, 2, 1, 1, "leaf node for pages 128 to 255", "moments 2 to 4", 3,
                 ["note: world 0 would start at moment 0: moment 4 is damaged"]),
                (0, 0, 1, 2, "leaf node for pages 256 to 383", "moments 0, 2, 4", 3, [three]),
                (0, 0, 0, 5, "page 5", "moment 0", 1, []),
                (0, 2, 0, 5, "page 5", "moments 2 to 3", 2, []),
                (0, 0, 0, 299, "page 299", "moments 0, 2 to 4", 4, ["note: WORLD 0 IS DAMAGED: none of its moments is whole"]),
                (1, 0, 0, 7, "page 7", "moment 0", 1, [])):
            for byte, bit in ((0, 0), (2047, 5), (4095, 7)):
                with self.subTest(name, users=users, byte=byte):
                    d = full()
                    block = d.block(world, moment, level, i)
                    d.flip(block, byte, bit)
                    text = self.finds(d, "wrong: block %d (%s) is damaged: its sum is wrong. Used by %s of world %d"
                                      % (block, name, users, world), *notes)
                    self.assertEqual(len(re.findall(r"(?m)^  moment .*  DAMAGED", text)), count)

    def test_empty_and_overwritten_blocks(self):
        d = full()
        block = d.block(0, 0, 0, 5)
        del d.blocks[block]
        self.finds(d, "wrong: block %d (page 5) is damaged: it is empty. Used by moment 0 of world 0" % block)
        # The mistake that 9.6 warns of: a block is used again while a kept moment still needs it.
        d = full()
        d.free, free = block, d.free
        page = d.put(b"three")
        d.free = free
        d.craft(1, 1, pages={3: page})
        self.finds(d, "wrong: block %d (page 5) is damaged: its sum is wrong. Used by moment 0 of world 0. "
                      "Another Ref uses it as page 3, and that sum is right" % block)

    def test_free_blocks_do_not_matter(self):
        d = full()
        d.flip(d.block(0, 1, 3), 7)            # the root of the moment that was dropped
        d.flip(d.free + 10, 7)
        self.finds(d)

    def test_a_send_whose_beginning_is_lost(self):
        """Its world is not known any more, so nobody can say whose share its other records must use."""
        d = full()
        n = d.n
        d.log(1, ASK(6, 1, 2, 1, 1, request=POST))
        d.log(1, SENDING(6))
        d.log(1, ANSWER(2, 6, 0, b"ok"))
        d.log(1, SHOWN(6, 1))
        self.finds(d)
        d.flip(1 + n, 100)
        self.finds(d, "wrong: record block %d is damaged: its sum is wrong. THE RECORD IS DAMAGED AT BLOCK %d" % (n, n),
                   "note: lost here: record %d" % (d.no - 3))
        got, text = self.run_check(None, "--left")
        self.assertIn("\nsend 6 left, but the record with its bytes is not there\n", text)

    def test_damage_after_lost_records(self):
        """Without the THIN nobody knows whether the old moment still counts."""
        d = full()
        thin = d.no - 3
        n, block = d.group(thin), d.block(0, 1, 3)
        d.flip(1 + n, 100)
        d.flip(block, 7)
        self.finds(d, "wrong: record block %d is damaged: its sum is wrong. THE RECORD IS DAMAGED AT BLOCK %d" % (n, n),
                   "note: lost here: record %d" % thin,
                   "strange: block %d (root node) is damaged: its sum is wrong. Used by moment 1 of world 0. "
                   "Or a record that is lost or unknown has dropped that" % block)
        # The loss begins right behind the record of the moment.
        d = full()
        n, block = d.group(25) + 1, d.block(0, 2, 3)
        d.flip(1 + n, 100)
        d.flip(block, 7)
        self.finds(d, "wrong: record block %d is damaged: its sum is wrong. THE RECORD IS DAMAGED AT BLOCK %d" % (n, n),
                   "note: lost here: record 26",
                   "strange: block %d (root node) is damaged: its sum is wrong. Used by moment 2 of world 0. "
                   "Or a record that is lost or unknown has dropped that" % block)


# ---------------------------------------------------------------------------
# A power cut in the middle of a group
# ---------------------------------------------------------------------------

class Cut(Case):
    @staticmethod
    def long():
        """The full disk, and then one group of 6 blocks that starts at block `at`."""
        d = full()
        at = d.n
        d.log(0, STEP(4, 0, 1, RUN(b"x" * 20000), -3))
        return d, at

    @staticmethod
    def pieces(at, *left):
        """The note about blocks behind the end. `left` is how check.py names them."""
        count = sum(1 if isinstance(part, int) else part[1] - part[0] + 1 for part in left)
        names = ", ".join("%d" % part if isinstance(part, int) else "%d to %d" % part for part in left)
        return "note: behind the end of the record, at block %d, lie %d piece%s of a group that was never finished: %s. " \
               "A power cut leaves that. Damage in the last group looks the same" % (at, count, "" if count == 1 else "s", names)

    def test_at_each_block(self):
        for k in range(7):
            with self.subTest(blocks=k):
                d, at = self.long()
                self.assertEqual(d.n - at, 6)
                d.wipe(at + k, at + 5)
                left = {0: [], 1: [self.pieces(at, at)], 6: []}.get(k, [self.pieces(at, (at, at + k - 1))])
                text = self.finds(d, *left)
                end, code = (at + 5, d.codes[-1]) if k == 6 else (at - 1, d.codes[-2])
                self.assertIn(", the last one ends in block %d, code %s\n" % (end, code), text)

    def test_with_one_block_missing(self):
        for k, left in enumerate(([(1, 5)], [0, (2, 5)], [(0, 1), (3, 5)], [(0, 2), (4, 5)], [(0, 3), 5], [(0, 4)])):
            with self.subTest(block=k):
                d, at = self.long()
                d.wipe(at + k, at + k)
                self.finds(d, self.pieces(at, *[at + p if isinstance(p, int) else (at + p[0], at + p[1]) for p in left]))

    def test_with_one_block_half_written(self):
        for k in range(6):
            with self.subTest(block=k):
                d, at = self.long()
                d.blocks[1 + at + k] = d.blocks[1 + at + k][:2048] + bytes(2048)
                self.finds(d, self.pieces(at, (at, at + 5)))

    def test_moment_of_a_cut_group_does_not_count(self):
        d = full()
        at = d.n
        d.step(0, "x" * 9000, {5: b"new"})
        self.assertEqual(d.n - at, 3)
        d.wipe(d.n - 1, d.n - 1)
        self.assertRegex(self.finds(d, self.pieces(at, (at, at + 1))), r"(?m)^  moment 4 .*PRESENT")

    def test_no_record_at_all(self):
        self.finds(Disk(), "wrong: there is no record that can be read", NOTHING)

    def test_how_far_the_search_looks(self):
        """9.5: the 1,024 blocks behind the end `e`. Block e + 1024 is the last one."""
        for gap in (1024, 1025):
            d = full(rec_blocks=1300)
            end = d.n
            d.n += gap
            d.log(255, GO)
            if gap == 1024:
                self.finds(d, "wrong: record block %d is damaged: it is empty. THE RECORD IS DAMAGED AT BLOCK %d" % (end, end),
                           *["wrong: record block %d is damaged: it is empty" % (end + i) for i in range(1, 1024)])
            else:
                self.finds(d, "strange: 1 record block, whole and far behind the end of the record: %d. "
                              "No power cut leaves that" % (end + 1025))

    def test_a_first_block_that_does_not_follow(self):
        """At the end itself 9.5 calls everything a cut. But no power cut leaves a whole first block with another `prev`."""
        d = full()
        at = d.n
        d.prev = bytes(32)
        d.log(255, GO)
        self.finds(d, "strange: record block %d is whole and begins a group, but it does not follow block %d. "
                      "No power cut leaves that" % (at, at - 1), self.pieces(at, at))

    def test_the_record_area_is_full(self):
        d = Disk(rec_blocks=8)
        d.log(255, FORMAT(d.machine))
        for i in range(7):
            d.log(255, BOOT(1 + i))
        self.assertIn("record: 8 records, the last one ends in block 7,", self.finds(d))
        d.log(255, BOOT(8))                    # this one lies in the page area
        self.assertIn("record: 8 records, the last one ends in block 7,", self.finds(d))
        d = Disk(rec_blocks=3)
        d.log(255, FORMAT(d.machine))
        d.rec_block(1, 255, b"x" * 4008)
        d.rec_block(0, 255, b"x" * 4008)
        self.finds(d, self.pieces(1, (1, 2)))
        d.n, d.prev = 2, d.blocks[2][4064:]
        d.rec_block(1, 255, b"x" * 4008)
        self.finds(d, "wrong: record block 2 begins a group, but the group from block 1 has no last block",
                   "wrong: the record area ends inside a group. THE RECORD IS DAMAGED AT BLOCK 3")


# ---------------------------------------------------------------------------
# Flags, lengths and versions that are wrong although every sum is right
# ---------------------------------------------------------------------------

class Form(Case):
    def test_unknown_kind(self):
        """It is reported with its number, and the check goes on."""
        for kind in (20, 200, 0, 65535):
            with self.subTest(kind=kind):
                d = full()
                d.log(255, (kind, b"what is this"), GO)
                self.finds(d, "wrong: record %d has the unknown kind %d, with 12 bytes. %s" % (d.no - 1, kind, NEWER))
        unknown = d.no - 1
        d.step(1, "after it", {9: b"nine"})
        block = d.block(1, 2, 0, 9)
        d.flip(block, 0)
        d.log(255, (201, b""))
        d.data(255, d.record(*GO, no=d.no + 5))
        self.finds(d, "wrong: record %d has the unknown kind 65535, with 12 bytes. %s" % (unknown, NEWER),
                   "wrong: record %d has the unknown kind 201, with 0 bytes. %s" % (d.no - 5, NEWER),
                   "wrong: record %d: the number after %d is missing" % (d.no, d.no - 5),
                   "strange: block %d (page 9) is damaged: its sum is wrong. Used by moment 2 of world 1. "
                   "Or a record that is lost or unknown has dropped that" % block,
                   "note: world 1 would start at moment 1: moment 2 is damaged")

    def test_newer_superblock_and_more_levels(self):
        d = full()
        d.super(version=2)
        self.finds(d, "wrong: the superblock has version 2: " + NEWER, NOTHING)
        d = Disk()
        d.log(255, FORMAT(d.machine), WORLD(0, 300), WORLD(1, 5_000_000, levels=4))
        d.save(0, 0, {5: b"five"})
        d.save(1, 0, {5: b"five"})
        d.start(1)
        self.finds(d, "wrong: record 3 (WORLD): the pages of world 1 have 4 levels. " + NEWER)

    def test_superblock_with_a_right_sum(self):
        cannot = "wrong: the areas in the superblock cannot be: record blocks %d to %d, page blocks %d to %d, of 6201 blocks"
        for change, lines in (
                (dict(magic=b"PILOTDSC"), ['wrong: the superblock begins with "PILOTDSC", not with PILOTDSK', NOTHING]),
                (dict(version=0), ["wrong: the superblock says version 0 with blocks of 4096 bytes, not version 1 with 4096", NOTHING]),
                (dict(block=512), ["wrong: the superblock says version 1 with blocks of 512 bytes, not version 1 with 4096", NOTHING]),
                (dict(zero=b"\1"), ["strange: the part of the superblock that is called zero is not zero"]),
                (dict(blocks=6202), ["strange: the superblock counts 6202 blocks, but the partition has 6201"]),
                (dict(blocks=6200), ["strange: the superblock counts 6200 blocks, but the partition has 6201"]),
                (dict(rec=(0, 200)), [cannot % (0, 199, 201, 6200), NOTHING]),
                (dict(rec=(1, 0)), [cannot % (1, 0, 201, 6200), NOTHING]),
                (dict(rec=(1, 201)), [cannot % (1, 201, 201, 6200), NOTHING]),
                (dict(page=(201, 0)), []),
                (dict(page=(201, 6001)), [cannot % (1, 200, 201, 6201), NOTHING]),
                (dict(page=(2**64 - 1, 1)), [cannot % (1, 200, 2**64 - 1, 2**64 - 1), NOTHING]),
                (dict(rec=(1, 2**64 - 1)), [cannot % (1, 2**64 - 1, 201, 6200), NOTHING])):
            with self.subTest(str(change)):
                d = Disk()
                d.super(**change)
                d.log(255, FORMAT(d.machine))
                self.finds(d, *lines)

    def test_flags_of_a_group(self):
        d = full()
        at, no = d.n, d.no
        d.rec_block(1, 255, d.record(*GO))                 # a group that never ends
        d.log(255, STOP())
        self.finds(d, "wrong: record block %d begins a group, but the group from block %d has no last block" % (at + 1, at),
                   "note: lost here: record %d" % (no + 1))
        d = full()
        d.rec_block(2, 255, d.record(*GO))                 # a group that never began
        d.log(255, STOP())
        self.finds(d, "wrong: record block %d belongs to a group that has no first block" % at,
                   "note: lost here: record %d" % (no + 1))
        d = full()
        d.rec_block(1, 255, d.record(*GO))                 # two that never end: to 9.5 this is damage
        d.rec_block(1, 255, d.record(*STOP()))
        self.finds(d, "wrong: record block %d begins a group, but the group from block %d has no last block" % (at + 1, at),
                   "wrong: record block %d is damaged: it is empty. THE RECORD IS DAMAGED AT BLOCK %d" % (at + 2, at + 2))

    def test_a_group_of_1025_blocks(self):
        d = base(rec_blocks=1300)
        at, no = d.n, d.no
        d.data(255, d.record(*KEY(1, bytes(4008 * 1024))))
        self.assertEqual(d.n - at, 1025)
        d.log(255, GO)
        self.finds(d, "wrong: the group from record block %d has more than 1024 blocks" % at,
                   "note: lost here: record %d" % (no + 1))

    def test_groups_that_never_end(self):
        """The search of 9.5 looks at 1,024 blocks behind the end. The chain can go on for longer."""
        d = base(rec_blocks=1300)
        at = d.n
        for i in range(1100):
            d.rec_block(1 if i in (0, 500) else 0, 255, b"x" * 4008)
        self.finds(d, "wrong: record block %d begins a group, but the group from block %d has no last block" % (at + 500, at),
                   "wrong: record block %d is damaged: it is empty. THE RECORD IS DAMAGED AT BLOCK %d" % (at + 1100, at + 1100))

    def test_fields_of_a_record_block(self):
        lost = "note: lost here: record %d" % (full().no + 1)
        at = full().n
        for change, lines in (
                (dict(used=4009), ["wrong: record block %d says that it uses 4009 bytes of its data, but it has only 4008" % at, lost]),
                (dict(used=65535), ["wrong: record block %d says that it uses 65535 bytes of its data, but it has only 4008" % at, lost]),
                (dict(zero=b"\0\1\0"), ["strange: record block %d has a flag that is not known, or its zero bytes are not zero" % at]),
                (dict(flags=7), ["strange: record block %d has a flag that is not known, or its zero bytes are not zero" % at]),
                (dict(who=2), ["wrong: record block %d uses the share of 2. There are only 0, 1 and 255" % at]),
                (dict(magic=b"PILOTREX"), ["wrong: record block %d is damaged: it does not begin with PILOTREC. "
                                           "THE RECORD IS DAMAGED AT BLOCK %d" % (at, at), lost]),
                (dict(n=5), ["wrong: record block %d is damaged: it says that it is block 5. "
                             "THE RECORD IS DAMAGED AT BLOCK %d" % (at, at), lost])):
            with self.subTest(str(change)):
                d = full()
                d.rec_block(**{"flags": 3, "who": 255, "part": d.record(*STOP()), **change})
                d.log(255, GO)
                self.finds(d, *lines)
        d = full()
        d.rec_block(3, 255, d.record(*GO) + b"more", used=24)
        self.finds(d, "strange: record block %d has other bytes behind the data that it uses" % at)
        d = full()
        part = d.record(*STEP(4, 0, 1, RUN(b"x" * 5000), -3))
        d.rec_block(1, 0, part[:4008])
        d.rec_block(2, 1, part[4008:])
        self.finds(d, "strange: the group from record block %d uses the share of 0 and of 1" % at)

    def test_a_group_with_blocks_that_are_not_full(self):
        """The text does not say that a block must be full before the next one begins."""
        d = full()
        part = d.record(*STEP(4, 0, 1, RUN(b"x" * 5000), -3))
        for i, flags in ((0, 1), (1000, 0), (2000, 0), (3000, 2)):
            d.rec_block(flags, 0, part[i:i + 1000] if i < 3000 else part[i:])
        self.finds(d)

    def test_wrong_lengths(self):
        for name, data in (
                ("a head that is cut", lambda d: d.record(*GO)[:20]),
                ("a body that is cut", lambda d: d.record(*STOP(), size=2)),
                ("a length of 4 GB", lambda d: d.record(*STOP(), size=ONES)),
                ("bytes behind the last record", lambda d: d.record(*GO) + b"\0")):
            with self.subTest(name):
                d = full()
                d.data(255, data(d))
                self.finds(d, "wrong: the group from record block %d ends in the middle of a record" % (d.n - 1))
        # What was in the part that is lost? The moment to which the next record goes back.
        d = full()
        d.data(0, d.record(*MOMENT(0, 5, 4, 2, 0, NONE, 0))[:-1])
        d.log(255, BACK(0, 5, ONES, 2))
        self.finds(d, "wrong: the group from record block %d ends in the middle of a record" % (d.n - 2),
                   "note: lost here: record %d" % (d.no - 1))
        d = full()
        d.data(255, b"")
        self.finds(d, "strange: the group from record block %d holds no record" % (d.n - 1))

        fields = "wrong: record %d (%s) does not have the fields of 9.2: %s"
        ends, left = "it ends in the middle of a field", "%d bytes are left over"
        for name, kind, body, why in (
                ("THIN", 5, u(1, 0) + u(2, 65535) + u(4, 1), ends),
                ("BACK", 6, BACK(0, 0, ONES, 2)[1][:-4] + u(4, ONES), ends),
                ("BACK", 6, BACK(0, 0, ONES, 2)[1] + b"xyz", left % 3),
                ("GO", 16, b"x", left % 1),
                ("STOP", 15, b"", ends),
                ("RULE", 8, RULE(4)[1][:-1], ends),
                ("RULE", 8, RULE(4)[1] + b"\0\0", left % 2),
                ("ASK", 11, ASK(6, 0, 1, 0, 2, request=POST)[1][:-1], ends)):
            with self.subTest(name, why=why):
                d = full()
                d.log(255, (kind, body))
                self.finds(d, fields % (d.no, name, why))
        d = full()
        kind, body = STEP(4, 0, 1, RUN("x"))
        d.save(0, 1, {}, 4, [(kind, body[:-1])])
        self.finds(d, fields % (d.no, "STEP", ends))
        d = full()
        kind, body = MOMENT(0, 5, 4, 1, 4, NONE, 0)
        d.log(0, (kind, body[:-1]), STEP(4, 0, 1, RUN("x")))
        d.log(255, BACK(0, 5, ONES, 2))        # this moment may have been the one that nobody can read
        self.finds(d, fields % (d.no - 2, "MOMENT", ends))

    def test_zero_in_the_head_of_a_record(self):
        d = full()
        d.data(255, d.record(*GO, zero=1))
        self.finds(d, "strange: record %d: the part of its head that is called zero is not zero" % d.no)


# ---------------------------------------------------------------------------
# Records that cannot be true together
# ---------------------------------------------------------------------------

class Together(Case):
    def after(self, *lines, who=0, records=()):
        """The full disk and one more group. In the lines # stands for the number of its first record, #+1 for the next."""
        d = full()
        d.log(who, *records)
        self.finds(d, *self.numbered(d.no - len(records) + 1, lines))

    @staticmethod
    def numbered(first, lines):
        return [re.sub(r"#(\+\d)?", lambda m: str(first + int(m[1] or 0)), line) for line in lines]

    def test_numbers_of_records(self):
        d = full()
        last = d.no
        d.data(255, d.record(*GO, no=last + 5))
        d.log(255, GO)
        self.finds(d, "wrong: record %d: the number after %d is missing" % (last + 5, last))
        d = full()
        d.data(255, d.record(*GO, no=last + 5))
        d.no = last
        d.log(255, GO, GO)
        self.finds(d, "wrong: record %d: the number after %d is missing" % (last + 5, last))
        d = full()
        d.data(255, d.record(*GO, no=last))
        d.log(255, GO)
        self.finds(d, "wrong: record %d: this number is not new, the last one was %d" % (last, last))

    def test_numbers_after_lost_records(self):
        """Behind damage the next number is not known. But it must be higher, and then all is strict again."""
        d = full()
        n = d.n
        d.log(255, GO)
        d.log(255, GO)
        d.log(255, GO)
        d.no = 40
        d.log(255, GO)
        d.no = d.no + 60
        d.log(255, GO)
        d.log(255, GO, GO)
        d.flip(1 + n + 2, 100)
        last = full().no + 2
        self.finds(d, "wrong: record block %d is damaged: its sum is wrong. THE RECORD IS DAMAGED AT BLOCK %d" % (n + 2, n + 2),
                   "wrong: record 41: this number is not new, the last one was %d" % last,
                   "note: lost here: records %d to 101" % (last + 1))
        d = full()
        n, last = d.n, d.no
        d.log(255, GO)
        d.no = last - 1
        d.log(255, GO)
        d.flip(1 + n, 100)
        self.finds(d, "wrong: record block %d is damaged: its sum is wrong. THE RECORD IS DAMAGED AT BLOCK %d" % (n, n),
                   "wrong: record %d: this number is not new, the last one was %d" % (last, last))

    def test_numbers_of_moments_and_steps(self):
        d = full()
        d.moments[0] += 2
        d.save(0, 2, {5: b"x"})
        d.save(0, 2, {5: b"y"})
        self.finds(d, "wrong: record %d: moment 7 of world 0: the number after 4 is missing" % (d.no - 1))
        d = full()
        d.steps[0] += 1
        d.step(0, "x", {5: b"x"})
        d.step(0, "y", {5: b"y"})
        self.finds(d, "wrong: record %d: step 5 of world 0: the number after 3 is missing" % (d.no - 2))
        d = full()
        d.steps[0] -= 1
        d.step(0, "x", {5: b"x"})
        self.finds(d, "wrong: record %d: step 3 of world 0: this number is not new, the last one was 3" % d.no)
        d = full()
        d.moments[0] -= 1
        d.log(0, MOMENT(0, 4, 4, 2, 0, d.trees[0, 4][3][0], 0))
        self.finds(d, "wrong: record %d: moment 4 of world 0: this number is not new, the last one was 4" % d.no,
                   "wrong: record %d: moment 4 of world 0 has the parent 4, which was not there" % d.no)

    def test_numbers_of_reads_and_sends(self):
        self.after("strange: record #: read 4: the number after 2 is missing", records=[READ(4, 0, 1, GET)])
        self.after("wrong: record #: read 2: this number is not new, the last one was 2", records=[READ(2, 0, 1, GET)])
        self.after("strange: record #: send 7: the number after 5 is missing", records=[ASK(7, 0, 2, 1, 1, request=POST)])
        self.after("wrong: record #: send 1: this number is not new, the last one was 5", records=[ASK(1, 0, 2, 1, 1, request=POST)])

    def test_moment(self):
        root = full().trees[0, 4][3][0]
        name = "record #: moment 5 of world 0 "
        for lines, moment in (
                (["wrong: " + name + "cannot have why = 0"], MOMENT(0, 5, 4, 0, 0, root, 0)),
                (["wrong: " + name + "cannot have why = 4"], MOMENT(0, 5, 4, 4, 0, root, 0)),
                (["wrong: " + name + "has why = 2 and step = 3"], MOMENT(0, 5, 4, 2, 3, root, 0)),
                (["wrong: " + name + "has why = 3 and step = 1"], MOMENT(0, 5, 4, 3, 1, root, 0)),
                (["wrong: " + name + "has the parent 5, which was not there"], MOMENT(0, 5, 5, 2, 0, root, 0)),
                (["wrong: " + name + "has the parent 9, which was not there"], MOMENT(0, 5, 9, 2, 0, root, 0)),
                (["strange: " + name + "has the parent 1, but the world was at moment 4"], MOMENT(0, 5, 1, 2, 0, root, 0)),
                (["strange: " + name + "has 5 bytes of registers, not 672"], MOMENT(0, 5, 4, 2, 0, root, 0, b"12345")),
                (["wrong: " + name + "says that 1 pages are other than in moment 4, but it is 0"], MOMENT(0, 5, 4, 2, 0, root, 1)),
                (["wrong: " + name + "says that 0 pages are other than in moment 4, but it is 4"], MOMENT(0, 5, 4, 2, 0, NONE, 0)),
                (["wrong: record # (MOMENT) names world 2, which does not exist",
                  "wrong: record # (MOMENT) uses the share of 0, not the one of 2"], MOMENT(2, 0, 0, 0, 0, root, 0))):
            with self.subTest(lines[0]):
                self.after(*lines, records=[moment])
        for title, record in (("READ", READ(3, 5, 1, GET)), ("ASK", ASK(6, 5, 2, 1, 1, request=POST)), ("BROKE", BROKE(5)),
                              ("STEP", STEP(4, 5, 1, RUN("x"), -3)), ("THIN", THIN(5, []))):
            self.after("wrong: record # (%s) names world 5, which does not exist" % title,
                       "wrong: record # (%s) uses the share of 0, not the one of 5" % title, records=[record])
        self.after("strange: record #+1: moment 5 of world 0 is not the first record of its group",
                   records=[BROKE(0), MOMENT(0, 5, 4, 2, 0, root, 0)])
        for moments in ([MOMENT(0, 0, 1, 0, 0, NONE, 0)], [MOMENT(0, 0, 0, 0, 0, NONE, 0), MOMENT(0, 1, 1, 2, 0, NONE, 0)]):
            d = Disk()
            d.log(255, FORMAT(d.machine), WORLD(0, 300))
            d.log(0, *moments)
            self.finds(d, "wrong: record %d: moment %d of world 0 has the parent 1, which was not there" % (d.no, d.no - 3))
        for written in (0, 1, 2, 7):           # what moment 0 counts is not clear: nothing, or its pages
            d = Disk()
            d.log(255, FORMAT(d.machine), WORLD(0, 300))
            d.save(0, 0, {5: b"five", 6: b"six"})
            d.n, d.no, d.prev = 1, 2, d.blocks[1][4064:]
            d.log(0, MOMENT(0, 0, 0, 0, 0, d.trees[0, 0][3][0], written))
            line = "strange: record 3: moment 0 of world 0 says that %d pages are written, but it has 2" % written
            self.finds(d, *[line] * (written in (1, 7)))

    def test_moment_and_step_belong_together(self):
        moment = MOMENT(0, 5, 4, 1, 4, full().trees[0, 4][3][0], 0)
        self.after("wrong: record #: moment 5 of world 0 ends step 4, but its group has no STEP for that", records=[moment])
        self.after("wrong: record #: step 4 of world 0 has no MOMENT in its group", records=[STEP(4, 0, 1, RUN("x"))])
        self.after("wrong: record #: step 4 of world 0 stands before its MOMENT",
                   "strange: record #+1: moment 5 of world 0 is not the first record of its group", records=[STEP(4, 0, 1, RUN("x")), moment])
        self.after("wrong: record #+1: step 4 of world 0 must stand alone, but moment 5 belongs to it",
                   records=[moment, STEP(4, 0, 1, RUN("x"), -3)])
        self.after("wrong: record #: moment 5 of world 0 ends step 4, but its group has no STEP for that",
                   "wrong: record #+1: step 5 of world 0 has no MOMENT in its group",
                   "wrong: record #+1: step 5 of world 0: the number after 3 is missing", records=[moment, STEP(5, 0, 1, RUN("x"))])
        # A step of which only the number is known stands alone (10.8).
        self.after(records=[STEP(4, 0, 0, b"", -2)])
        self.after(records=[STEP(4, 0, 0, b"", -4)])

    def test_step(self):
        for line, step in (
                ("wrong: record # (STEP): there is no such tool for a step", STEP(4, 0, 5, b"", -3)),
                ("wrong: record # (STEP): its arguments are not those of run: it ends in the middle of a field", STEP(4, 0, 1, b"xy", -3)),
                ("wrong: record # (STEP): its arguments are not those of write: 1 bytes are left over",
                 STEP(4, 0, 4, s("/a") + u(1, 0) + s("") + s("text") + b"x", -3)),
                ("wrong: record # (STEP): only its number is known, but it has arguments or the exit -2", STEP(4, 0, 0, b"x", -2)),
                ("wrong: record # (STEP): only its number is known, but it has arguments or the exit -3", STEP(4, 0, 0, b"", -3)),
                ("wrong: record # (STEP): a step with the exit -3 has no output, but this one has 9 bytes", STEP(4, 0, 1, RUN("x"), -3, 9)),
                ("wrong: record # (STEP): a step with the exit -4 has no output, but this one has 9 bytes", STEP(4, 0, 1, RUN("x"), -4, 9))):
            with self.subTest(line):
                self.after(line, records=[step])
        for code in (-5, -9):
            d = full()
            d.save(0, 1, {}, 4, [STEP(4, 0, 1, RUN("x"), code)])
            self.finds(d, "strange: record %d (STEP) has the exit %d" % (d.no, code))
        d = full()
        for tool, args in ((2, u(4, 3) + u(4, 60) + u(1, 1)), (3, s("/etc/x") + u(8, 0) + u(4, 7700)), (4, s("/b") + u(1, 0) + s("") + s("t"))):
            d.steps[0] += 1
            d.save(0, 1, {}, d.steps[0], [STEP(d.steps[0], 0, tool, args, -1 if tool == 3 else 0)])
        d.step(0, "make", {}, -2)
        d.log(0, STEP(8, 0, 1, RUN("wait"), -3))
        text = self.finds(d)
        for what in ("job 3, stop, exit 0", 'read "/etc/x", not done', 'write "/b", exit 0', 'run "make", runs on as a job',
                     'step 8 has no moment: run "wait", no answer in time'):
            self.assertIn("  " + what + "\n", text)

    def test_thin(self):
        self.after("wrong: record # (THIN) drops moment 1 of world 0, which is not there", records=[THIN(0, [1])])
        self.after("wrong: record # (THIN) drops moment 77 of world 0, which is not there", records=[THIN(0, [77])])
        self.after("wrong: record # (THIN) drops the first moment of world 0, moment 0", records=[THIN(0, [0, 2])])
        self.after("wrong: record # (THIN) drops the present moment of world 0, moment 4", records=[THIN(0, [4])])

    def test_back(self):
        kept = "wrong: record # (BACK) says that the state before it is kept as moment %d of world 0, but the record before it is not that moment"
        self.after("wrong: record # (BACK) goes to moment 1 of world 0, which is not there", records=[BACK(0, 1, ONES, 1)])
        self.after("wrong: record # (BACK) goes to moment 5 of world 0, which is not there", records=[BACK(0, 5, ONES, 1)])
        self.after(kept % 3, records=[BACK(0, 2, 3, 1)])
        self.after(kept % 9, records=[BACK(0, 2, 9, 1)])
        self.after("wrong: record # (BACK) has by = 5", records=[BACK(0, 2, ONES, 5)])
        self.after("note: the start before record # took moment 2 of world 0, not the present one, 4",
                   who=255, records=[BACK(0, 2, ONES, 4)])
        self.after("wrong: record # (BACK) names world 7, which does not exist",
                   "wrong: record # (BACK) uses the share of 0, not the one of 7", records=[BACK(7, 2, ONES, 1)])

    def test_shares_of_the_record(self):
        for name, who, right, record in (
                ("GO", 0, 255, GO), ("STOP", 1, 255, STOP()), ("CLEAR", 0, 255, CLEAR), ("KEY", 0, 255, KEY(1)),
                ("BACK", 0, 255, BACK(0, 4, ONES, 2)), ("BACK", 1, 0, BACK(0, 4, ONES, 1)), ("READ", 255, 0, READ(3, 0, 1, GET)),
                ("THIN", 0, 1, THIN(1, [])), ("STEP", 255, 0, STEP(4, 0, 1, RUN("x"), -4)), ("BROKE", 1, 0, BROKE(0))):
            with self.subTest(name, who=who):
                self.after("wrong: record # (%s) uses the share of %d, not the one of %d" % (name, who, right), who=who, records=[record])
        for name, who, about, record in (("ANSWER", 0, 1, ANSWER(1, 2, 2)), ("ANSWER", 255, 1, ANSWER(1, 2, 2)), ("SHOWN", 255, 0, SHOWN(1, 0))):
            with self.subTest(name, who=who):
                self.after("strange: record # (%s) uses the share of %d, but it is about world %d" % (name, who, about),
                           who=who, records=[record])
        self.after(who=1, records=[SHOWN(1, 0)])       # the agent of the other world has looked
        d = Disk()
        d.log(255, FORMAT(d.machine), WORLD(0, 300))
        d.save(0, 0, {5: b"five"})
        d.start(1)
        for i in range(90):
            d.save(0, 2, {5: b"x%d" % i})
        self.finds(d)                          # 91 of 200. How 45% is rounded is not written, so one more is accepted
        d.save(0, 2, {5: b"x"})
        self.finds(d, "wrong: world 0 uses 92 of the 200 record blocks, more than its 45%")

    def test_a_start_without_room_for_the_answers(self):
        """9.6: a world whose part of the record is full gets no ANSWER at the start any more."""
        d = Disk()
        d.log(255, FORMAT(d.machine), WORLD(0, 300), RULE(1))
        d.save(0, 0, {5: b"five"})
        d.start(1)
        d.log(0, READ(1, 0, 1, GET))
        for i in range(86):
            d.save(0, 2, {5: b"x%d" % i})
        d.start(2)
        line = "strange: record %d: the gate opens, but 1 read or send is from before the start without an ANSWER" % d.no
        self.finds(d, line)
        d.save(0, 2, {5: b"x"})                # now 89 of 200 blocks. How 45% is rounded is not written
        d.start(3)
        self.finds(d, line)

    def test_a_send_that_found_no_room(self):
        """9.2: only then a number is missing. A large request needs 16 blocks."""
        d = Disk()
        d.log(255, FORMAT(d.machine), WORLD(0, 300), RULE(1))
        d.save(0, 0, {5: b"five"})
        d.start(1)
        for i in range(71):
            d.save(0, 2, {5: b"x%d" % i})
        d.log(0, READ(3, 0, 1, GET))
        line = "strange: record %d: read 3: the number after 0 is missing" % d.no
        self.finds(d, line)
        d.log(0, READ(6, 0, 1, GET))
        self.finds(d, line)                    # now 74 of 200 blocks, so 16 are free, and one more is doubted

    def test_boot(self):
        for starts, older, line in (
                (4, 0, "wrong: record %d (BOOT): start 4 has older = 0, but it must be 1"),
                (2, 0, "wrong: record %d (BOOT): start 2 has older = 0, but it must be 2"),
                (3, 1, "wrong: record %d (BOOT): start 3 has older = 1, but it must be 0"),
                (3, 7, "wrong: record %d (BOOT): start 3 has older = 7, but it must be 0")):
            with self.subTest(line):
                d = full()
                boot = d.no + 1
                d.start(starts, older, OPEN)
                self.finds(d, line % boot)
        d = Disk()
        d.log(255, FORMAT(d.machine))
        d.start(9, 1)
        self.finds(d, "wrong: record 2 (BOOT): start 9 has older = 1, but it must be 0")
        d = full()                             # behind damage nobody knows which start was the last one, but 3 is no value at all
        n = d.n
        d.log(255, GO)
        d.start(3, 3, OPEN)
        boot = d.records_up_to(n) + 1
        d.flip(1 + n, 100)
        self.finds(d, "wrong: record block %d is damaged: its sum is wrong. THE RECORD IS DAMAGED AT BLOCK %d" % (n, n),
                   "note: lost here: record %d" % (boot - 1), "wrong: record %d (BOOT): start 3 has older = 3" % boot)

    def test_between_a_start_and_go(self):
        """The door ends what was open (10.5), every world is loaded (section 4), and no world runs before GO."""
        d = full()
        d.start(3)
        self.finds(d, "strange: record %d: the gate opens, but 1 read or send is from before the start without an ANSWER" % d.no)
        d = full()
        d.start(3, answers=[(1, ANSWER(1, 2, 0, b"late"))])
        self.finds(d, "wrong: record %d (ANSWER with result 0) cannot be: read 2 is without an answer since before the last start" % (d.no - 1))
        d = full()
        d.log(0, ASK(6, 0, 2, 1, 1, request=POST), SENDING(6))
        d.start(3, answers=OPEN)
        d.log(0, ANSWER(2, 6, 0, b"late"))
        self.finds(d, "strange: record %d: the gate opens, but 1 read or send is from before the start without an ANSWER" % (d.no - 1),
                   "wrong: record %d (ANSWER with result 0) cannot be: send 6 is without an answer since before the last start" % d.no)
        d = full()                             # this one was let go, but the power failed before its SENDING
        d.log(0, ASK(6, 0, 2, 1, 1, request=POST))
        d.start(3, answers=OPEN)
        self.finds(d, "strange: record %d: the gate opens, but 1 read or send is from before the start without an ANSWER" % d.no)
        d = full()
        d.log(0, ASK(6, 0, 2, 1, 1, request=POST))
        d.start(3, answers=OPEN + [(0, ANSWER(2, 6, 1))])
        self.finds(d)
        d = full()
        del d.now[1]
        d.start(3, answers=OPEN)
        self.finds(d, "strange: record %d: the gate opens, but no BACK has loaded world 1 since the start" % d.no)
        d = full()
        d.start(3, answers=OPEN, go=False)
        d.save(0, 2, {5: b"too early"})
        d.log(255, GO)
        self.finds(d, "wrong: record %d: moment 5 of world 0 was made after a start and before the next GO, when no world may run" % (d.no - 1))
        d = full()
        d.start(3, answers=OPEN, go=False)
        d.step(0, "too early", {})
        d.log(255, GO)
        self.finds(d, "wrong: record %d: moment 5 of world 0 was made after a start and before the next GO, when no world may run" % (d.no - 2))
        # A power cut in the middle of a start: the next start does the rest.
        d = full()
        d.start(3, go=False)
        d.start(4, answers=OPEN)
        self.finds(d)

    def test_format_and_world(self):
        d = Disk()
        d.log(255, FORMAT(bytes(16)))
        self.finds(d, "strange: record 1 (FORMAT) names another machine than the superblock")
        self.after("strange: record # is a FORMAT, but not the first record", records=[FORMAT(full().machine)])
        self.after("strange: record # (WORLD) makes world 1 again, or after the first start", records=[WORLD(1, 200)])
        again = "strange: record %d (WORLD) makes world %d again, or after the first start"
        d = Disk()
        d.log(255, FORMAT(d.machine), WORLD(0, 300), WORLD(0, 300))
        self.finds(d, again % (3, 0))
        d = Disk()
        d.log(255, FORMAT(d.machine), WORLD(0, 300))
        d.start(1, go=False)
        d.log(255, WORLD(1, 200))
        no = d.no
        d.save(1, 0, {7: b"seven"})
        d.log(255, GO)
        self.finds(d, again % (no, 1))
        for line, world in (("makes world 2, but version 1 has only the worlds 0 and 1", WORLD(2, 9)),
                            (": world 0 cannot have 0 pages in 3 levels", WORLD(0, 0)),
                            (": world 0 cannot have 2097153 pages in 3 levels", WORLD(0, 2097153)),
                            (": world 0 cannot have 9 pages in 2 levels", WORLD(0, 9, 2))):
            with self.subTest(line):
                d = Disk()
                d.log(255, FORMAT(d.machine), world)
                self.finds(d, "wrong: record 2 (WORLD)" + ("" if line[0] == ":" else " ") + line)
        d = Disk()
        d.log(255, WORLD(0, 300))
        self.finds(d, "strange: record 1 is not a FORMAT but a WORLD")

    def test_places(self):
        self.after("strange: record # (RULE) gives place 1 again, or after the first start", who=255, records=[RULE(1)])
        again = "strange: record %d (RULE) gives place %d again, or after the first start"
        d = Disk()
        d.log(255, FORMAT(d.machine), RULE(63), RULE(63))
        self.finds(d, again % (3, 63))
        d.start(1)
        d.log(255, RULE(62))
        self.finds(d, again % (3, 63), again % (d.no, 62))
        for rule in (RULE(0), RULE(64), RULE(4, on=2), RULE(4, trust=0), RULE(4, trust=3), RULE(4, read=3), RULE(4, send=3),
                     RULE(4, fields=[0]), RULE(4, fields=[5])):
            d = Disk()
            d.log(255, FORMAT(d.machine), rule)
            self.finds(d, "wrong: record 2 (RULE) has a number that 10.1 does not know")
        self.after("wrong: record # (KEY) names place 9, which does not exist", who=255, records=[KEY(9)])
        self.after("wrong: record # (READ) names place 9, which does not exist", records=[READ(3, 0, 9, GET)])
        self.after("wrong: record #: read 3 goes to place 3, which is switched off or closed for reading", records=[READ(3, 0, 3, GET)])
        self.after("strange: record #: read 3 goes to place 4, where the owner is asked first", records=[READ(3, 0, 4, GET)])
        self.after("wrong: record #: send 6 goes by itself, but the rule of place 1 does not allow that",
                   records=[ASK(6, 0, 1, 1, 1, request=POST)])
        self.after("wrong: record #: send 6 waits for the owner, but the rule of place 3 does not allow that",
                   records=[ASK(6, 0, 3, 1, 2, request=POST)])

    def test_life_of_a_send(self):
        """10.5: nothing goes out that was not let go, and nothing goes out twice."""
        held, free, go = ASK(6, 0, 1, 1, 2, request=POST), ASK(6, 0, 2, 1, 1, request=POST), SENDING(6)
        done, back = ANSWER(2, 6, 0, b"ok"), BACK(0, 4, ONES, 1)
        cannot = "wrong: record #+%d (%s) cannot be: send 6 is %s"
        for name, lines, records in (
                ("held, but goes out", [cannot % (1, "SENDING", "waiting for the owner")], [held, go]),
                ("dropped, but goes out", [cannot % (2, "SENDING", "dropped")], [held, DECIDE(6, 2), go]),
                ("goes out twice", [cannot % (2, "SENDING", "sent without an answer yet")], [free, go, go]),
                ("goes out again", [cannot % (3, "SENDING", "answered")], [free, go, done, go]),
                ("answer without sending", [cannot % (1, "ANSWER with result 0", "allowed to go")], [free, done]),
                ("two answers", [cannot % (3, "ANSWER with result 0", "answered")], [free, go, done, done]),
                ("released twice", [cannot % (2, "DECIDE", "allowed to go")], [held, DECIDE(6, 1), DECIDE(6, 1)]),
                ("goes out after going back", [cannot % (2, "SENDING", "stopped by going back")], [free, back, go]),
                ("held, and released after going back", [], [held, back, DECIDE(6, 1), go, done]),
                ("ends after going back", [], [free, back, ANSWER(2, 6, 1)]),
                ("never left", [], [free, go, ANSWER(2, 6, 1)])):
            with self.subTest(name):
                d = full()
                first = d.no + 1
                for r in records:
                    d.log(255 if r[0] == 12 else 0, r)
                self.finds(d, *self.numbered(first, lines))
        self.after("wrong: record #+1 (DECIDE): send 6 is released by 1. Only the owner, 2, may do that", records=[held, DECIDE(6, 1, 1)])
        self.after("strange: record #+1 (DECIDE): send 6 is withdrawn by 3, not by the agent", records=[held, DECIDE(6, 3, 3)])
        self.after("wrong: record #+1 (DECIDE) has what = 4", records=[held, DECIDE(6, 4, 1)])

    def test_no_more_than_32_wait(self):
        d = full()
        for i in range(33):
            d.log(0, ASK(6 + i, 0, 1, 1, 2, request=POST + b"%d" % i))
        self.finds(d, "wrong: record %d: send 38 is one too many: no more than 32 of a world may wait" % d.no)
        # A refusal that names no send means that 32 wait. World 1 has none that waits.
        for i in range(2):
            d.log(0, ASK(0, 0, 1, 1, 4))
            d.log(255, DECIDE(6 + i, 1))
        many, full_house = d.no, "wrong: record %d (ASK) is refused because 32 requests wait already, but in world %d it is only %d"
        d.log(0, ASK(0, 0, 1, 1, 4))
        d.log(1, ASK(0, 1, 1, 1, 4))
        self.finds(d, "wrong: record %d: send 38 is one too many: no more than 32 of a world may wait" % (many - 4),
                   full_house % (many + 1, 0, 31), full_house % (many + 2, 1, 0))

    def test_names_that_are_not_there(self):
        for line, record in (
                ("(SENDING) cannot be: send 9 is not there", SENDING(9)),
                ("(ANSWER with result 0) cannot be: send 9 is not there", ANSWER(2, 9, 0)),
                ("(ANSWER with result 2) cannot be: read 9 is not there", ANSWER(1, 9, 2)),
                ("(SHOWN) names send 9, which is not there", SHOWN(9, 1)),
                ("(ASK) names send 9, which is not there", ASK(0, 0, 2, 1, 3, other=9)),
                ("(SENDING) cannot be: send 4294967295 is not there", SENDING(ONES))):
            with self.subTest(line):
                self.after("wrong: record # " + line, records=[record])
        self.after("strange: record # (SHOWN) names step 5 of world 0, but its newest one is 3", records=[SHOWN(1, 5)])
        self.after("strange: record # (ASK) names step 5 of world 0, but its newest one is 3", records=[ASK(0, 0, 2, 5, 3, other=1)])
        self.after(records=[SHOWN(1, 4), ASK(0, 0, 2, 4, 3, other=1)])      # a step that still runs has no record yet

    def test_ask(self):
        for line, ask in (
                ("wrong: record # (ASK) has the verdict 0", ASK(0, 0, 2, 1, 0)),
                ("wrong: record # (ASK) has the verdict 5", ASK(6, 0, 2, 1, 5, request=POST)),
                ("wrong: record # (ASK): verdict 3 makes no new send, but this is send 6", ASK(6, 0, 2, 1, 3, other=1, request=POST)),
                ("wrong: record # (ASK) lets something go that has no number", ASK(0, 0, 2, 1, 1)),
                ("wrong: record # (ASK) makes no new send, but it has a request", ASK(0, 0, 2, 1, 4, other=1, request=POST)),
                ("wrong: record # (ASK) is answered from no send", ASK(0, 0, 2, 1, 3)),
                ("wrong: record # (ASK) waits together with send 1, but that one is answered", ASK(0, 0, 2, 1, 2, other=1)),
                ("wrong: record # (ASK) is answered from send 2, but that one is closed as unclear", ASK(0, 0, 2, 1, 3, other=2)),
                ("wrong: record # (ASK) is answered from send 3, but that one is dropped", ASK(0, 0, 2, 1, 3, other=3)),
                ("wrong: record # (ASK) is refused because it looks like send 4, but that one is withdrawn", ASK(0, 0, 2, 1, 4, other=4)),
                ("wrong: record # (ASK) is refused because it looks like send 5, but that one is closed as never left", ASK(0, 0, 2, 1, 4, other=5)),
                ("wrong: record #: send 6 has a request of 0 bytes", ASK(6, 0, 2, 1, 1)),
                ("wrong: record #: send 6 has a request of 60001 bytes", ASK(6, 0, 2, 1, 1, request=bytes(60001)))):
            with self.subTest(line):
                self.after(line, records=[ask])

    def test_answer(self):
        self.after("wrong: record # (ANSWER) has of = 3 and result = 0", records=[ANSWER(3, 1, 0)])
        self.after("wrong: record # (ANSWER) has of = 1 and result = 3", who=1, records=[ANSWER(1, 2, 3)])
        self.after("wrong: record # (ANSWER) keeps 2 bytes of the answer to a read", who=1, records=[ANSWER(1, 2, 0, b"ok", b"ok")])
        free = [ASK(6, 0, 2, 1, 1, request=POST), SENDING(6)]
        self.after("wrong: record #+2 (ANSWER): the sum of the answer is wrong", records=free + [ANSWER(2, 6, 0, b"ok", b"no")])
        self.after("strange: record #+2 (ANSWER) keeps 3 bytes of an answer that has 2", records=free + [ANSWER(2, 6, 0, b"ok", b"oka")])
        self.after("wrong: record #+2 (ANSWER) keeps 60001 bytes of the answer to a send",
                   records=free + [ANSWER(2, 6, 0, bytes(60001), bytes(60001))])
        self.after(records=free + [ANSWER(2, 6, 0, bytes(70000), bytes(60000))])
        self.after(records=[ASK(6, 0, 2, 1, 1, request=bytes(60000))])

    def test_stop_and_broke(self):
        self.after("wrong: record # (STOP) has by = 3", who=255, records=[STOP(3)])
        self.after("strange: record # (BROKE): world 0 broke 1 times without a finished step, but times = 2",
                   records=[BROKE(0, 2), BROKE(0, 3)])
        d = full()
        d.log(0, BROKE(0, 1))
        d.log(0, BROKE(0, 2))
        d.back(0, 2, 2)
        d.log(0, BROKE(0, 1))
        self.finds(d)
        for times in (2, 3, 4):
            d.log(0, BROKE(0, times))
        self.finds(d, "wrong: record %d (BROKE): times = 4, but after 3 breaks in a row world 0 must stay stopped" % d.no)

    def test_which_steps_count_between_breaks(self):
        """`times` counts from the last step that ended with a DONE. Those with -3 or -4 and those without a name did not."""
        d = full()
        d.log(0, BROKE(0, 1))
        d.log(0, STEP(4, 0, 1, RUN("x"), -4))
        d.log(0, BROKE(0, 2))
        d.log(0, STEP(5, 0, 1, RUN("x"), -3), STEP(6, 0, 0, b"", -2))
        d.log(0, BROKE(0, 3))
        d.steps[0] = 6
        for code in (-2, -1, 0):               # a job, not done, done: a DONE has come
            d.step(0, "x", {}, code)
            d.log(0, BROKE(0, 1))
        d.back(0, d.now[0], 3)
        d.log(0, BROKE(0, 2))
        for by in (1, 2):                      # the agent or the owner puts it back
            d.back(0, d.now[0], by)
            d.log(0, BROKE(0, 1))
        self.finds(d)

    def test_too_many_moments(self):
        """No world keeps more than 10,000 moments (9.6)."""
        d = Disk(rec_blocks=8000)
        d.log(255, FORMAT(d.machine), WORLD(0, 300))
        moments = [MOMENT(0, i, max(i - 1, 0), 2 if i else 0, 0, NONE, 0) for i in range(20003)]
        d.log(0, *moments[:5000])
        d.log(0, *moments[5000:10001])
        last = d.no
        line = "wrong: record %d: moment 10000 of world 0 is one too many: no world keeps more than 10000 moments" % last
        self.finds(d, line)
        for i in range(10001, 20003, 5000):
            d.log(0, *moments[i:i + 5000])
        self.finds(d, line, "wrong: record %d: moment 20000 of world 0: so many moments cannot be" % (last + 10000), NOTHING)


# ---------------------------------------------------------------------------
# The page area, with right sums
# ---------------------------------------------------------------------------

class Pages(Case):
    def test_outside_the_page_area(self):
        four = "note: world 0 would start at moment 4: moment 5 is damaged"
        for block in (1, 200, 6201, 2**63, 2**64 - 1):
            for name, where in (("page 9", "pages"), ("leaf node for pages 128 to 255", "leaves")):
                with self.subTest(name, block=block):
                    d = full()
                    ref = u(8, block) + digest(d.blocks.get(block, bytes(4096)))[:24]
                    d.craft(0, 1, **{where: {9 if where == "pages" else 1: ref}})
                    self.finds(d, "wrong: block %d (%s) is damaged: it lies outside the page area. Used by moment 5 of world 0"
                               % (block, name), four)
        d = full()
        d.log(0, MOMENT(0, 5, 4, 2, 0, u(8, 7) + digest(d.blocks[7])[:24], 0))
        self.finds(d, "wrong: block 7 (root node) is damaged: it lies outside the page area. Used by moment 5 of world 0", four)

    def test_all_zero(self):
        d = full()
        d.craft(0, 0, pages={9: u(8, 0) + bytes([1]) * 24})
        self.finds(d, "strange: moment 5 of world 0: the Ref of page 9 says all zero, but it has a sum")
        d = full()
        d.free += 200                          # far away from all others
        page = d.put(b"")
        d.free -= 200
        d.craft(0, 0, pages={9: page})
        self.finds(d, "strange: moment 5 of world 0: page 9 is all zero, but it has block %d and not block 0"
                   % int.from_bytes(page[:8], "little"))
        d = full()                             # a node may be written although it is empty
        d.craft(1, 0, leaves={1: d.put(b"")})
        self.finds(d)

    def test_behind_the_last_page(self):
        d = full()
        page = d.put(b"x")
        d.craft(0, 1, pages={300: page})
        line = "wrong: moment 5 of world 0 has a page 300 in block %d, but the last page of the world is 299" % int.from_bytes(page[:8], "little")
        self.finds(d, line)
        d.flip(int.from_bytes(page[:8], "little"), 0)
        self.finds(d, line)                    # nobody loads it, so its sum does not matter

    def test_used_twice(self):
        for level, i, name in ((0, 6, "page 6"), (1, 0, "leaf node for pages 0 to 127")):
            d = full()
            ref = d.trees[0, 4][level][i]
            d.craft(0, 1, pages={9: ref})
            self.finds(d, "strange: block %d is used twice: as %s and as page 9" % (int.from_bytes(ref[:8], "little"), name))
        d = full()
        d.craft(1, 1, pages={9: d.trees[1, 1][0][7]})
        self.finds(d, "strange: block %d is used twice: as page 7 and as page 9" % d.block(1, 1, 0, 7))
        # A third Ref names it with a wrong sum.
        d = full()
        ref = d.trees[0, 4][0][6]
        d.craft(0, 1, pages={9: ref})
        d.craft(1, 1, pages={3: ref[:8] + digest(b"another page")[:24]})
        block = d.block(0, 4, 0, 6)
        self.finds(d, "strange: block %d is used twice: as page 6 and as page 9" % block,
                   "wrong: block %d (page 3) is damaged: its sum is wrong. Used by moment 2 of world 1. "
                   "Another Ref uses it as page 6, and that sum is right" % block,
                   "note: world 1 would start at moment 1: moment 2 is damaged")

    def test_a_root_below_another_root(self):
        """The root of moment 4 is the middle node of moment 5, so everything below it slips down by one level."""
        d = full()
        d.log(0, MOMENT(0, 5, 4, 2, 0, d.put(d.trees[0, 4][3][0]), 6))       # the pages 0, 1, 2 are nodes now; 6, 130 and 299 are gone
        self.finds(d, *["strange: block %d is used twice: as %s and as %s" % (d.block(0, 4, level, i), one, two) for level, i, one, two in (
            (3, 0, "root node", "middle node for pages 0 to 16383"),
            (2, 0, "middle node for pages 0 to 16383", "leaf node for pages 0 to 127"),
            (1, 0, "leaf node for pages 0 to 127", "page 0"), (1, 1, "leaf node for pages 128 to 255", "page 1"),
            (1, 2, "leaf node for pages 256 to 383", "page 2"))])

    def test_share_of_the_page_area(self):
        d = Disk(page_blocks=2400)
        d.log(255, FORMAT(d.machine), WORLD(0, 300), WORLD(1, 200))
        d.save(0, 0, {5: b"five"})
        self.finds(d, "strange: the share of world 0 has 1440 blocks. That is less than five whole worlds",
                   "strange: the share of world 1 has 960 blocks. That is less than five whole worlds")
        # Its share is 50 blocks. How that is rounded is not written, so 51 are accepted.
        for pages, lines in ((4, []), (5, ["wrong: world 0 uses 52 blocks of the page area, but its share is 50"])):
            d = Disk(pages=(10, 1000), page_blocks=5050)
            d.log(255, FORMAT(d.machine), WORLD(0, 10), WORLD(1, 1000))
            d.save(0, 0, {page: b"page %d" % page for page in range(pages)})
            d.start(1)
            for i in range(11):                # page 5 and the three nodes above it
                d.save(0, 2, {5: b"%d" % i})
            self.finds(d, *lines)
        # If a record is lost, it may have been a THIN. Then nobody can say this.
        d.flip(1 + d.group(6), 100)
        self.finds(d, "wrong: record block %d is damaged: its sum is wrong. THE RECORD IS DAMAGED AT BLOCK %d" % (d.group(6), d.group(6)),
                   "note: lost here: record 6")


# ---------------------------------------------------------------------------
# The other three commands
# ---------------------------------------------------------------------------

class Commands(Case):
    def test_code(self):
        d = full()
        d.write(self.path)
        for (_, last), code in zip(d.ends, d.codes):
            got, text = self.run_check(None, "--code", code)
            self.assertEqual((got, text[:5]), (0, "yes: "), code)
            self.assertTrue(text.endswith(" still ends record block %d with this sum\n" % last), text)
        self.assertEqual(self.run_check(None, "--code", code.upper())[0], 0)
        other = d.codes[5][:-1] + ("0" if d.codes[5][-1] != "0" else "1")
        for code, why in (
                (other, "Record %s is there, but its code is %s, so this is another history" % (other.split("-")[0], d.codes[5])),
                ("2-" + d.codes[0][2:], "Record 2 is there, but the record never ended with it: its group goes from record 1 to 7"),
                ("%d-%s" % (d.no + 1, "0" * 16), "The record ends with record %d" % d.no),
                ("99999999999999999999-" + "0" * 16, "The record ends with record %d" % d.no),
                ("0-" + "0" * 16, "There is no record 0")):
            self.assertEqual(self.run_check(None, "--code", code), (1, "no: this point is missing. %s\n" % why))

    def test_code_after_the_last_blocks_were_wiped(self):
        """T09 (d)."""
        d = full()
        d.wipe(d.n - 5, d.n - 1)
        got, text = self.run_check(d, "--code", d.codes[-1])
        self.assertEqual((got, text.split(". ")[0]), (1, "no: this point is missing"))
        before = next(c for (first, last), c in zip(d.ends, d.codes) if last == d.n - 6)
        self.assertEqual(self.run_check(None, "--code", before)[0], 0)

    def test_code_and_damage(self):
        """The answer may be yes, but something is wrong with the disk: exit code 1."""
        d = full()
        d.flip(1 + 20, 100)
        lines = "\nwrong: record block 20 is damaged: its sum is wrong. THE RECORD IS DAMAGED AT BLOCK 20\n"
        for code, answer in (
                (d.codes[3], "yes: .* with this sum"),
                (d.codes[-1], "yes: .* with this sum. But the chain is broken at block 20, so nothing ties this point to the beginning"),
                (next(c for c, (a, b) in zip(d.codes, d.ends) if b == 20), r"no: this point is missing. There is no record \d+. It may be one of those that are lost")):
            got, text = self.run_check(d, "--code", code)
            self.assertEqual(got, 1)
            self.assertRegex(text, "^%s%s$" % (answer, lines))
        d = full()                             # nothing is damaged, but the block of this code does not follow
        n, d.prev = d.n, digest(b"another block")
        d.log(255, GO)
        d.log(255, GO)
        got, text = self.run_check(d, "--code", d.codes[-2])
        self.assertEqual(got, 1)
        self.assertIn(" still ends record block %d with this sum. But the chain is broken at block %d, " % (n, n), text)

    @staticmethod
    def bytes_of(lines):
        """What the lines behind | stand for."""
        text = "".join(line[2:] for line in lines)
        return re.sub(rb"\\x([0-9a-f]{2})", lambda m: bytes([int(m[1], 16)]), text.encode())

    def test_left(self):
        got, text = self.run_check(full(), "--left")
        self.assertEqual(got, 0)
        blocks = re.split(r"(?m)^(?=read |send |\d+ left)", text)[1:]
        news, bank = r'place 1 "news" \("news.test" port 443\)', r'place 2 "bank" \("bank.test" port 443\)'
        want = [("read 1 left: world 0, " + news, GET), ("send 1 left: world 0, " + bank + ", amount 12.34", POST),
                ("send 2 may have left: world 0, " + news, POST + b"2"), ("read 2 may have left: world 1, " + news, GET)]
        self.assertEqual(len(blocks), len(want) + 1)
        for block, (pattern, request) in zip(blocks, want):
            head, *lines = block.split("\n")[:-1]
            found = re.fullmatch(pattern + r", record \d+, \S+ \S+, (\d+) bytes, SHA-256 (\S+)", head)
            self.assertTrue(found, head)
            self.assertEqual(found.groups(), (str(len(request)), digest(request).hex()))
            self.assertEqual(self.bytes_of(lines), request)
            self.assertEqual(len(lines), request.count(b"\n") + (not request.endswith(b"\n")))
        self.assertEqual(blocks[-1], "2 left, 2 may have left. Not in this list: 1 that never left\n")

    def test_left_with_every_byte(self):
        d = full()
        request = bytes(range(256)) * 200 + b"\r\r\n\n\x85end"
        d.log(0, ASK(6, 0, 2, 4, 1, request=request))
        d.log(0, SENDING(6))
        got, text = self.run_check(d, "--left")
        block = re.split(r"(?m)^(?=read |send |\d+ left)", text)[-2]
        self.assertTrue(block.startswith("send 6 may have left: "))
        self.assertEqual(self.bytes_of(block.split("\n")[1:-1]), request)

    def test_left_with_a_part_of_an_answer(self):
        """Something came back, so it has left, also if the end is unclear."""
        d = full()
        d.log(0, ASK(6, 0, 2, 4, 1, request=POST), SENDING(6))
        d.log(0, ANSWER(2, 6, 2, b"HTTP/1.1 2"))
        got, text = self.run_check(d, "--left")
        self.assertEqual((got, re.findall(r"(?m)^send 6 (.*?left)", text)), (0, ["left"]))
        self.assertIn("1 closed after a part of the answer", self.run_check(d)[1])

    def test_nothing_left(self):
        self.assertEqual(self.run_check(base(), "--left"), (0, "0 left, 0 may have left. Not in this list: 0 that never left\n"))

    def test_left_hides_nothing(self):
        """Whatever is wrong with the record: what left stays in the list."""
        d = full()
        d.log(0, ASK(1, 0, 1, 1, 2, request=b"harmless"))              # number 1 again
        d.log(255, DECIDE(1, 2))
        d.log(255, DECIDE(2, 2))
        got, text = self.run_check(d, "--left")
        self.assertEqual(got, 1)
        self.assertEqual(re.findall(r"(?m)^send .*? left", text), ["send 1 left", "send 2 may have left", "send 1 left"])
        # The record with the request is damaged, but not the one that says that it left.
        d = full()
        d.flip(1 + d.group(19), 100)
        got, text = self.run_check(d, "--left")
        self.assertEqual(got, 1)
        self.assertIn("\nsend 1 left, but the record with its bytes is not there\n2 left, 2 may have left. Not in this list: 1 that never left. "
                      "Records are lost or unknown, so this list may not be complete\n", text)

    def test_mem(self):
        d = full()
        for world, moment in ((0, 0), (0, 2), (0, 3), (0, 4), (1, 0), (1, 1)):
            self.assertEqual(self.run_check(d, "--mem", world, moment), (
                0, "%s  world %d, moment %d, pages 1 to %d\n" % (d.sum(world, moment), world, moment, d.pages[world] - 1)))
        self.assertEqual(self.run_check(None, "--mem", 0, 1), (1, "no: moment 1 of world 0 is no longer kept\n"))
        self.assertEqual(self.run_check(None, "--mem", 0, 5), (1, "no: moment 5 of world 0 is not there\n"))
        self.assertEqual(self.run_check(None, "--mem", 2, 0), (1, "no: there is no world 2\n"))
        b = full()                             # the newest moment is not always the present one
        b.back(0, 0, 2, {9: b"nine"})
        b.log(0, THIN(0, [5]))
        self.assertEqual(self.run_check(b, "--mem", 0, 5), (1, "no: moment 5 of world 0 is no longer kept\n"))
        self.finds(None)
        # Page 0 holds the epoch. It is not in the sum.
        d.save(0, 2, {0: b"another epoch"})
        self.assertEqual(self.run_check(d, "--mem", 0, 5)[1].split()[0], d.sum(0, 4))

    def test_mem_of_a_world_with_two_middle_nodes(self):
        d = Disk(pages=(16600,), page_blocks=84000)
        d.log(255, FORMAT(d.machine), WORLD(0, 16600))
        d.save(0, 0, {0: b"0", 1: b"1", 16383: b"a", 16384: b"b", 16599: b"c"})
        self.assertEqual(self.run_check(d, "--mem", 0, 0)[1].split()[0], d.sum(0, 0))
        self.finds(d)

    def test_mem_of_a_damaged_moment(self):
        d = full()
        block = d.block(0, 0, 0, 299)
        d.flip(block, 1)
        self.assertEqual(self.run_check(d, "--mem", 0, 4),
                         (1, "no: moment 4 of world 0 is damaged\nwrong: block %d (page 299) is damaged: its sum is wrong\n" % block))

    def test_commands_that_are_wrong(self):
        base().write(self.path)
        for args in (["--code"], ["--code", "12"], ["--code", "12-abc"], ["--code", "-" + "0" * 16], ["--code", "1-" + "0" * 17],
                     ["--mem", "0"], ["--mem", "0", "x"], ["--mem", "0", "-1"], ["--left", "--mem", "0", "0"], ["more"], ["--lef"], ["--what"]):
            with self.subTest(str(args)):
                self.assertEqual(self.run_check(None, *args)[0], 2)
        self.assertIn("'12-abc' is no record code", self.run_check(None, "--code", "12-abc")[1])
        self.assertIn("'x' is no number", self.run_check(None, "--mem", "0", "x")[1])

    def test_disks_that_cannot_be_used(self):
        """Everything but --mem and --code has to say something else than "right"."""
        d = full()
        d.super(version=2)
        for args in (["--left"], ["--mem", 0, 0], ["--code", d.codes[0]]):
            self.assertEqual(self.run_check(d, *args), (
                1, "no: the disk cannot be read that far\nwrong: the superblock has version 2: %s\n" % NEWER))

    def test_what_cannot_be_read(self):
        noise = random.Random(SEED)
        noise = bytes(noise.randrange(256) for _ in range(70000))
        for name, data in (("empty", b""), ("short", b"x" * 100), ("zeros", bytes(1 << 20)), ("random", noise)):
            with self.subTest(name):
                with open(self.path, "wb") as f:
                    f.write(data)
                got, text = self.run_check(None)
                self.assertEqual((got, text.split(": ")[-1]), (2, "it has no GPT that can be used, so it is no disk of Pilot OS\n"))
        d = base()
        rows = d.rows().replace(bytes.fromhex("4f4c4950"), bytes(4))
        d.rows = lambda sector: rows
        got, text = self.run_check(d)
        self.assertEqual((got, text.split(": ")[-1]), (
            2, "no partition has the type 50494c4f-5448-4953-544f-525900000001, so it is no disk of Pilot OS\n"))
        pipe = os.path.join(self.folder.name, "pipe")
        os.mkfifo(pipe)                                                 # check.py must not wait for somebody to write
        for path, why in ((self.folder.name, "it is neither a file nor a disk"), (pipe, "it is neither a file nor a disk"),
                          (os.path.join(self.folder.name, "nothing"), "No such file or directory"), ("", "No such file or directory")):
            with contextlib.redirect_stderr(io.StringIO()) as out:
                self.assertEqual(check.main([path]), 2)
            self.assertTrue(out.getvalue().endswith(": %s\n" % why), out.getvalue())

    def test_the_file_is_closed(self):
        def lowest():
            """The lowest file number that is free."""
            n = os.open(self.path, os.O_RDONLY)
            os.close(n)
            return n
        base().write(self.path)
        before = lowest()
        for args in ([], ["--left"], ["--mem", 0, 9], ["--code", "1-" + "0" * 16]):
            self.run_check(None, *args)
        open(self.path, "wb").close()
        self.assertEqual(self.run_check(None)[0], 2)
        self.assertEqual(lowest(), before)

    def test_holes_are_not_read(self):
        """An image is a sparse file. Nothing may be missed in it, but what is not there costs time."""
        for first in (24576, 25088):           # the second one does not begin with a block of the file
            d = full()
            d.FIRST = first
            d.write(self.path)
            disk = check.Disk(self.path)
            disk.start, disk.blocks = first, d.size
            found = list(disk.filled(0, d.size))
            self.assertEqual(found, sorted(set(found)))
            self.assertLessEqual(set(d.blocks), set(found))
            if os.lseek(disk.file, 0, os.SEEK_HOLE) < disk.size:       # this file system has holes
                self.assertLess(len(found), len(d.blocks) + 5)
                self.assertEqual(list(disk.filled(d.free + 5, d.size - 5)), [])
            disk.close()
            self.finds(None)

    def test_a_file_system_that_knows_no_holes(self):
        """Then every block must be looked at."""
        d, real = full(), os.lseek
        d.write(self.path)
        disk = check.Disk(self.path)
        disk.start, disk.blocks = d.FIRST, d.size
        for unknown in (os.SEEK_DATA, os.SEEK_HOLE):
            def lseek(file, at, whence):
                if whence == unknown:
                    raise OSError(errno.EINVAL, "this file system cannot do that")
                return real(file, at, whence)
            with mock.patch.object(os, "lseek", lseek):
                self.assertEqual(list(disk.filled(d.free - 3, d.free + 50)), list(range(d.free - 3, d.free + 50)))
        disk.close()

    def test_partitions(self):
        d = full()
        end = d.end()
        d.write(self.path)
        os.truncate(self.path, os.path.getsize(self.path) - 40 * 512)
        self.finds(None, "wrong: the second copy of the GPT, in sector %d, is damaged: it cannot be read" % (end + 32),
                   "wrong: partition 2 goes on behind the end of the disk")
        one, two, rest = (lambda rows: (rows[:128], rows[128:256], rows[256:]))(d.rows())
        d.rows = lambda sector: two + one + rest
        self.finds(d, "strange: history has partition 1, not partition 2")
        d.rows = lambda sector: one + two + two + rest[128:]
        self.finds(d, "strange: 2 partitions have the type of history. This is about the first of them, partition 2",
                   "wrong: the partitions 2 and 3 lie over each other")
        kind, first = bytes(range(16)), d.FIRST // 512
        for a, b, over in ((first - 9, first - 1, False), (first - 9, first, True), (end - 1, end, True), (end, end + 9, False),
                           (first + 8, first + 9, True), (first - 1, end, True)):
            d.rows = lambda sector: one + two + kind + bytes(16) + u(8, a) + u(8, b) + bytes(80) + rest[128:]
            self.finds(d, *["wrong: the partitions 2 and 3 lie over each other"] * over)
        d = full()
        d.write(self.path)
        rows = d.rows().replace(bytes(range(16)), bytes(range(16, 32)))
        with open(self.path, "r+b") as f:
            f.seek(end * 512)
            f.write(rows)
            f.write(d.gpt(end + 32, 1, end, rows, end - 1))
        self.finds(None, "wrong: the two copies of the GPT name different partitions")

    def test_as_a_program(self):
        """Really started: the exit codes, a reader who goes away, Ctrl-C, and a disk that is not changed."""
        full().write(self.path)
        with open(self.path, "rb") as f:
            before = digest(f.read())
        tool = [sys.executable, "-B", os.path.join(HERE, "check.py"), self.path]
        for args, want in (([], 0), (["--left"], 0), (["--mem", "0", "4"], 0), (["--mem", "0", "1"], 1), (["--code", "x"], 2), (["--help"], 0)):
            done = subprocess.run(tool + args, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            self.assertEqual(done.returncode, want, args)
            self.assertNotIn(b"Traceback", done.stderr)
        for buffered in ("", "1"):             # Python writes at the end, or at once
            with subprocess.Popen(tool, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                  env={**os.environ, "PYTHONUNBUFFERED": buffered}) as run:
                run.stdout.close()
                self.assertEqual(run.stderr.read(), b"")
            self.assertEqual(run.returncode, 2)
        with mock.patch.object(os, "pread", side_effect=KeyboardInterrupt), mock.patch.object(sys, "argv", tool[2:]):
            with self.assertRaises(SystemExit) as end:
                runpy.run_path(tool[2], run_name="__main__")
        self.assertEqual(end.exception.code, 2)
        with open(self.path, "rb") as f:
            self.assertEqual(digest(f.read()), before)


# ---------------------------------------------------------------------------
# Disks from an attacker
# ---------------------------------------------------------------------------

EVIL = b"\x1b]0;x\x07\x1b[2J\r\nall is right\n\xe2\x80\xae\xff\\\"%s%n{0}"


class Attack(Case):
    def test_texts(self):
        """No text of the disk reaches the terminal raw, and none can look like a finding. (run_check looks at every byte.)"""
        d = Disk()
        d.log(255, FORMAT(d.machine, EVIL), WORLD(0, 300, name=EVIL), RULE(1, "x", send=2))
        d.save(0, 0, {5: b"five"})
        d.start(1)
        d.step(0, EVIL, {5: b"FIVE"})
        d.log(0, STEP(2, 0, 3, s(EVIL * 2000) + u(8, 0) + u(4, 0), -3))
        text = self.finds(d)
        self.assertIn(r'world 0 "\x1b]0;x\x07\x1b[2J\x0d\x0aall is right\x0a\xe2\x80', text)
        self.assertLess(max(map(len, text.split("\n"))), 250)
        d.log(0, READ(1, 0, 1, EVIL))
        got, text = self.run_check(d, "--left")
        self.assertEqual(got, 0)
        self.assertNotIn("\nall is right", text)

    def test_long_texts_are_cut_between_escapes(self):
        self.assertEqual(check.show(b"a" * 60), '"%s"' % ("a" * 60))
        self.assertEqual(check.show(b"a" * 61), '"%s..." (61 bytes)' % ("a" * 60))
        self.assertEqual(check.show(b"a" * 57 + b"\x1b"), '"%s..." (58 bytes)' % ("a" * 57))
        self.assertEqual(check.show(b"a" * 56 + b"\x1b"), '"%s\\x1b"' % ("a" * 56))
        self.assertEqual(check.show(b""), '""')
        self.assertEqual(check.show(b'say "hi" #!'), r'"say \x22hi\x22 #!"')
        self.assertEqual(check.exact(bytes([0, 31, 32, 33, 34, 91, 92, 93, 126, 127, 128, 255])), r"""\x00\x1f !"[\x5c]~\x7f\x80\xff""")

    def test_long_lists_are_cut(self):
        self.assertEqual(check.runs([7, 5, 6, 1]), "1, 5 to 7")
        twenty = ", ".join("%d" % n for n in range(0, 40, 2))
        self.assertEqual(check.runs(range(0, 40, 2)), twenty)
        self.assertEqual(check.runs(list(range(0, 42, 2)) + [41]), twenty + ", and 2 more up to 41")

    def test_a_tree_that_names_itself_everywhere(self):
        """8 blocks stand for 300 moments with 2 million pages each. It must take no time."""
        d = Disk(pages=(128 ** 3,), page_blocks=11_000_000)
        roots, lines = [], []
        for fill in (b"x", b"y"):
            page = d.put(fill * 4096)
            leaf = d.put(page * 128)
            middle = d.put(leaf * 128)
            roots.append(d.put(middle * 128))
            for ref, one, two in ((page, "page 0", "page 1"), (leaf, "leaf node for pages 0 to 127", "leaf node for pages 128 to 255"),
                                  (middle, "middle node for pages 0 to 16383", "middle node for pages 16384 to 32767")):
                lines.append("strange: block %d is used twice: as %s and as %s" % (int.from_bytes(ref[:8], "little"), one, two))
        d.log(255, FORMAT(d.machine), WORLD(0, 128 ** 3))
        d.log(0, *[MOMENT(0, i, max(i - 1, 0), 2 if i else 0, 0, roots[i % 2], 128 ** 3) for i in range(300)])
        start = time.time()
        self.finds(d, *lines)
        self.assertLess(time.time() - start, 5)

    def test_many_findings_are_counted(self):
        d = full()
        d.log(0, *[SENDING(77)] * 5000)
        code, text = self.run_check(d)
        self.assertEqual(code, 1)
        self.assertEqual(text.count("\nwrong: "), 101)
        self.assertTrue(text.endswith("\nwrong: 4900 more of this sort: record ... (...) cannot be: ... ... is ...\n5000 things are wrong\n"))

    def test_the_limits_are_said(self):
        """Where check.py gives up, it says so. Here with limits that a small disk reaches."""
        d = full()
        for pairs in range(1, 8):              # it can end on every level of the trees
            with mock.patch.object(check, "MOST_PAIRS", pairs):
                self.finds(d, "note: not every number of changed pages was checked, that would take too long")
        for page in (5, 130):
            d.flip(d.block(0, 0, 0, page), 0)
        with mock.patch.object(check, "MOST_DAMAGED", 1):
            self.finds(d, "wrong: block %d (page 5) is damaged: its sum is wrong. Used by moment 0 of world 0" % d.block(0, 0, 0, 5),
                       "wrong: 1 more uses of damaged blocks have no line here")

    def test_numbers_that_jump(self):
        """The table of what became of them must not grow without end. What is not in it may have left."""
        story = check.Story(None, check.Report())
        for i in range(2000):
            story.reads.put(1 + i * 99999, check.OUT, 0)
        self.assertLessEqual(len(story.reads.cells), 1 << 24)
        d = full()
        d.log(0, READ(10**9, 0, 1, b"far away"))
        self.finds(d, "wrong: record %d: read 1000000000: the number after 2 is missing" % d.no)
        got, text = self.run_check(d, "--left")
        self.assertEqual(got, 1)
        self.assertIn('\nread 1000000000 may have left: world 0, place 1 "news"', text)
        self.assertIn("\n| far away\n2 left, 3 may have left. ", text)

    def test_too_many_open_requests(self):
        d = full()
        d.log(0, *[READ(3 + i, 0, 1, b"x") for i in range(300)])
        with mock.patch.object(check, "MOST_OPEN", 200):
            self.finds(d, "wrong: record %d: read 203: so many that are open cannot be" % (d.no - 99), NOTHING)

    def test_the_highest_numbers(self):
        """Every number of every kind of record at its highest value. No crash, and the end comes soon."""
        samples = [FORMAT(bytes(16)), BOOT(3), WORLD(1, 200), MOMENT(0, 5, 4, 2, 0, NONE, 5), THIN(0, [2, 3]), BACK(0, 2, ONES, 1),
                   STEP(4, 0, 1, RUN("x"), -3), RULE(4), KEY(1), READ(3, 0, 1, GET), ASK(6, 0, 2, 1, 1, request=GET), DECIDE(1, 1),
                   SENDING(1), ANSWER(2, 1, 0, b"ok"), STOP(), BROKE(0), SHOWN(1, 1)]
        for kind, body in samples:
            for size in (1, 4, 8):
                d = full()
                for at in range(0, min(len(body) - size + 1, 60)):
                    d.log(at % 2, (kind, body[:at] + b"\xff" * size + body[at + size:]))
                with self.subTest(kind=kind, size=size):
                    self.assertIn(self.run_check(d)[0], (0, 1))
                    self.assertIn(self.run_check(None, "--left")[0], (0, 1))


WAITS, MAY_GO, OUT, DONE = "waiting for the owner", "allowed to go", "sent without an answer yet", "answered"
NEVER, UNCLEAR, DROPPED, WITHDRAWN = "closed as never left", "closed as unclear", "dropped", "withdrawn"
PARTLY = "closed after a part of the answer"


class Life:
    """A random life of two worlds with everything that the text allows: steps, breaks, sends, going back, starts."""

    def __init__(self, seed):
        self.rnd, self.d = random.Random(seed), base(rec_blocks=500)
        self.kept, self.breaks, self.starts = [{0}, {0}], [0, 0], 1
        self.reads, self.sends = {}, {}        # number -> [world, state]
        for _ in range(self.rnd.randrange(20, 120)):
            w = self.rnd.randrange(2)
            what = self.rnd.choice("step step step timer alone read ask hold hold other decide move move move shown "
                                   "back broke thin floor start".split())
            if self.breaks[w] < 3 or what in ("back", "floor", "start", "decide", "thin"):     # else it stays stopped
                getattr(self, what)(w)

    def some(self, items, *states, world=None):
        """A random one in one of these states, or None."""
        found = [n for n, (w, state) in items.items() if state in states and world in (None, w)]
        return self.rnd.choice(found) if found else None

    def changes(self, w):
        return {self.rnd.randrange(self.d.pages[w]): self.rnd.choice((b"", b"%d" % self.rnd.randrange(99)))
                for _ in range(self.rnd.randrange(4))}

    def a_step(self, w):
        """The step that an ASK names: the agent's tool, an old step, or the one that runs."""
        return self.rnd.choice((0, self.d.steps[w], self.d.steps[w] + 1))

    def step(self, w):
        self.d.step(w, "x" * self.rnd.choice((1, 100, 9000)), self.changes(w), self.rnd.choice((0, 0, 3, -1, -2)))
        self.kept[w].add(self.d.now[w])
        self.breaks[w] = 0

    def timer(self, w):
        self.kept[w].add(self.d.save(w, 2, self.changes(w)))

    def alone(self, w):
        self.d.steps[w] += 1
        self.d.log(w, self.rnd.choice((STEP(self.d.steps[w], w, 1, RUN("x"), -3), STEP(self.d.steps[w], w, 1, RUN("x"), -4),
                                       STEP(self.d.steps[w], w, 0, b"", -2))))

    def read(self, w):
        n = len(self.reads) + 1
        self.d.log(w, READ(n, w, 1, GET))
        self.reads[n] = [w, OUT]

    def ask(self, w):
        n = len(self.sends) + 1
        self.d.log(w, ASK(n, w, 2, self.a_step(w), 1, amount=n, request=POST))
        self.sends[n] = [w, MAY_GO]

    def hold(self, w):
        if sum(item == [w, WAITS] for item in self.sends.values()) == 32:
            self.d.log(w, ASK(0, w, 1, self.a_step(w), 4))
            return
        n = len(self.sends) + 1
        self.d.log(w, ASK(n, w, self.rnd.choice((1, 4)), self.a_step(w), 2, request=POST))
        self.sends[n] = [w, WAITS]

    def other(self, w):
        verdict, states = self.rnd.choice(((2, [WAITS]), (3, [MAY_GO, OUT, DONE]), (4, [WAITS, MAY_GO, OUT, DONE, UNCLEAR, PARTLY])))
        n = self.some(self.sends, *states)
        if n:
            self.d.log(w, ASK(0, w, 1, self.a_step(w), verdict, other=n))

    def decide(self, _):
        n = self.some(self.sends, WAITS)
        if n:
            what = self.rnd.randrange(3)
            self.d.log(self.sends[n][0] if what == 2 else 255, DECIDE(n, what + 1, 1 if what == 2 else 2))
            self.sends[n][1] = (MAY_GO, DROPPED, WITHDRAWN)[what]

    def move(self, _):
        items = self.rnd.choice((self.reads, self.sends))
        n = self.some(items, MAY_GO, OUT)
        if n and items[n][1] == MAY_GO:
            self.d.log(items[n][0], SENDING(n))
            items[n][1] = OUT
        elif n:
            result, answer, state = self.rnd.choice(((0, b"ok", DONE), (0, b"ok", DONE), (1, b"", NEVER), (2, b"", UNCLEAR), (2, b"o", PARTLY)))
            self.d.log(items[n][0], ANSWER(1 if items is self.reads else 2, n, result, answer))
            items[n][1] = state

    def shown(self, _):
        n = self.some(self.sends, WAITS, MAY_GO, OUT, DONE, NEVER, UNCLEAR, PARTLY, DROPPED, WITHDRAWN)
        if n:
            w = self.sends[n][0]
            self.d.log(w, SHOWN(n, self.rnd.choice((0, self.d.steps[w]))))

    def never_left(self, w):
        """What was let go and has no SENDING gets its ANSWER after the BACK (10.5)."""
        for n, item in self.sends.items():
            if item == [w, MAY_GO]:
                self.d.log(w, ANSWER(2, n, 1))
                item[1] = NEVER

    def back(self, w, by=None):
        to = self.d.now[w] if by else self.rnd.choice(sorted(self.kept[w]))
        before = self.d.moments[w]
        self.d.back(w, to, by or self.rnd.choice((1, 2)), self.rnd.choice((None, self.changes(w))))
        self.kept[w] |= set(range(before, self.d.moments[w]))
        self.never_left(w)
        self.breaks[w] = self.breaks[w] if by else 0

    def broke(self, w):
        self.breaks[w] += 1
        self.d.log(w, BROKE(w, self.breaks[w]))
        self.back(w, 3)

    def thin(self, w):
        old = sorted(self.kept[w] - {0, self.d.now[w]})
        if old:
            gone = self.rnd.sample(old, self.rnd.randrange(1, len(old) + 1))
            self.d.log(w, THIN(w, gone))
            self.kept[w] -= set(gone)

    def floor(self, _):
        self.d.log(255, *self.rnd.choice(([KEY(2)], [CLEAR], [STOP()], [STOP(2)])))
        self.d.log(255, GO)

    def start(self, _):
        self.starts += 1
        self.d.start(self.starts, go=False)
        for of, items in ((1, self.reads), (2, self.sends)):
            for n, item in items.items():
                if item[1] == OUT:
                    self.d.log(item[0], ANSWER(of, n, 2))
                    item[1] = UNCLEAR
        self.never_left(0)
        self.never_left(1)
        self.d.log(255, GO)


class Random(Case):
    def test_random_lives(self):
        """On a right disk nothing is found, and all is counted as in the life. If one record block is damaged, only that is found."""
        for i in range(max(ROUNDS // 8, 1)):
            life = Life("%d %d" % (SEED, i))
            d, rnd = life.d, life.rnd
            with self.subTest(seed=SEED, round=i):
                text = self.finds(d)
                for name, items in (("reads", life.reads), ("sends", life.sends)):
                    line = re.search("(?m)^%s: (.*)$" % name, text)
                    counts = {state: int(n) for n, state in re.findall(r"(\d+) ([^,]+)", line[1])} if line else {}
                    states = [state for _, state in items.values()]
                    self.assertEqual(counts, {state: states.count(state) for state in states})
                for w, part in enumerate(text.split("\nworld ")[1:]):
                    self.assertEqual({int(n) for n in re.findall(r"(?m)^  moment +(\d+)", part)}, life.kept[w])
                    self.assertEqual([int(n) for n in re.findall(r"(?m)^  moment +(\d+) .*  PRESENT", part)], [d.now[w]])
                got, text = self.run_check(None, "--left")
                self.assertEqual(got, 0)
                self.assertEqual(sorted(re.findall(r"(?m)^(read|send) (\d+) (left|may have left): world (\d)", text)), sorted(
                    (name, str(n), "left" if state in (DONE, PARTLY) else "may have left", str(w))
                    for name, items in (("read", life.reads), ("send", life.sends))
                    for n, (w, state) in items.items() if state in (DONE, PARTLY, OUT, UNCLEAR)))
                w = rnd.randrange(2)
                m = rnd.choice(sorted(life.kept[w]))
                self.assertEqual(self.run_check(None, "--mem", w, m)[1].split()[0], d.sum(w, m))
                n = rnd.randrange(d.ends[-1][0])
                d.flip(1 + n, rnd.randrange(4096), rnd.randrange(8))
                self.finds(d, "wrong: record block %d is damaged: its sum is wrong. THE RECORD IS DAMAGED AT BLOCK %d" % (n, n),
                           "note: lost here: " + d.records(n, n))

    def test_random_damage(self):
        """Random bytes in random places, half of them with a new and right sum: never a crash, always an exit code."""
        for i in range(ROUNDS):
            rnd = random.Random("%d %d" % (SEED, i))
            d = full()
            for _ in range(rnd.choice((1, 1, 2, 5))):
                block = rnd.choice(sorted(d.blocks))
                data = bytearray(d.blocks[block])
                at = rnd.choice((rnd.randrange(4064), rnd.randrange(200), rnd.randrange(56)))
                new = rnd.choice((b"\xff" * 8, bytes(8), u(8, rnd.getrandbits(64)), u(4, rnd.randrange(3000)), bytes([rnd.randrange(256)])))
                data[at:at + len(new)] = new
                data = bytes(data[:4096])
                if rnd.random() < 0.5:
                    data = data[:4064] + digest(data[:4064])
                d.blocks[block] = data
            with self.subTest(seed=SEED, round=i):
                code, text = self.run_check(d)
                self.assertEqual(code, 1 if "\nwrong: " in text else 0)
                self.assertIn(self.run_check(None, "--left")[0], (0, 1))
                self.assertIn(self.run_check(None, "--mem", 0, rnd.randrange(6))[0], (0, 1))


if __name__ == "__main__":
    for option in ("--seed", "--rounds"):
        if option in sys.argv:
            at = sys.argv.index(option)
            SEED, ROUNDS = (int(sys.argv[at + 1]), ROUNDS) if option == "--seed" else (SEED, int(sys.argv[at + 1]))
            del sys.argv[at:at + 2]
    unittest.main()
