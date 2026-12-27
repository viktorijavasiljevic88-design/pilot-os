"""The part of the disk that belongs to history, for tests that must find a certain block in it or change one.

This is no judge of a disk: that is tools/check.py. This reader believes what
the disk says and tells where things lie (contract, 9.1 and 9.2). So T09 can
damage the right block, and T07, T10 and T24 can look for a record. The PC
must be off.
"""

import collections
import hashlib
import struct

from . import disk

BLOCK = 4096
SUMMED = 4064           # the sum of a superblock or a record block stands behind these bytes
DATA = 56               # where the bytes of records begin in a record block
FIRST, LAST = 1, 2      # flags of the first and the last block of a group
FLOOR = 255             # `who` of the floor
KINDS = ("", "FORMAT", "BOOT", "WORLD", "MOMENT", "THIN", "BACK", "STEP", "RULE", "KEY", "READ", "ASK", "DECIDE",
         "SENDING", "ANSWER", "STOP", "GO", "CLEAR", "BROKE", "SHOWN")

# `group` is the number of the record block in which the record's group begins.
Record = collections.namedtuple("Record", "no kind time body group who")
Moment = collections.namedtuple("Moment", "world number parent why step root no")
Step = collections.namedtuple("Step", "world number tool args exit")


class Fields:
    """The fields of a body, one after another."""

    def __init__(self, body):
        self.body, self.at = body, 0

    def take(self, form):
        values = struct.unpack_from("<" + form, self.body, self.at)
        self.at += struct.calcsize("<" + form)
        return values if len(values) > 1 else values[0]

    def text(self):
        length = self.take("I")
        self.at += length
        return self.body[self.at - length:self.at]


class Disk:
    def __init__(self, path):
        self.path = path
        with open(path, "rb") as file:
            self.at = next(start for kind, start, _ in disk.partitions(file) if kind == disk.PILOT_TYPE)
        self.rec_start, self.rec_blocks, self.page_start, self.page_blocks = struct.unpack_from("<4Q", self.read(0), 24)
        self.records, self.used = [], 0         # used = the first record block behind the record: `e` of 9.5
        self.kept = collections.defaultdict(dict)       # world -> number -> Moment
        self.present = {}                               # world -> number
        self.steps = {}                                 # (world, number) -> Step
        self._read_record()

    # --- blocks -----------------------------------------------------------

    def read(self, block):
        with open(self.path, "rb") as file:
            file.seek(self.at + block * BLOCK)
            return file.read(BLOCK)

    def write(self, block, data):
        with open(self.path, "r+b") as file:
            file.seek(self.at + block * BLOCK)
            file.write(data)

    def flip(self, block, bit):
        """Changes one bit of a block."""
        data = bytearray(self.read(block))
        data[bit // 8] ^= 1 << bit % 8
        self.write(block, bytes(data))

    # --- the record -------------------------------------------------------

    def _read_record(self):
        n = 0
        while n < self.rec_blocks:
            data, first = b"", n
            while n < self.rec_blocks:
                block = self.read(self.rec_start + n)
                magic, number, flags, used, who = struct.unpack_from("<8sQHHB", block)
                whole = magic == b"PILOTREC" and number == n and hashlib.sha256(block[:SUMMED]).digest() == block[SUMMED:]
                if not whole or (flags & FIRST != 0) != (n == first):
                    return
                data += block[DATA:DATA + used]
                n += 1
                if flags & LAST:
                    break
            self._take(data, first, who)
            self.used = n

    def _take(self, data, group, who):
        at = 0
        while at < len(data):
            kind, _, length, no, time = struct.unpack_from("<HHIQQ", data, at)
            name = KINDS[kind] if kind < len(KINDS) else str(kind)
            record = Record(no, name, time, data[at + 24:at + 24 + length], group, who)
            at += 24 + length
            self.records.append(record)
            body = Fields(record.body)
            if name == "MOMENT":
                world, number, parent, why, step = body.take("BIIBI")
                root = body.take("Q24s")[0]
                self.kept[world][number] = Moment(world, number, parent, why, step, root, no)
                self.present[world] = number
            elif name == "THIN":
                world, count = body.take("BH")
                for _ in range(count):
                    del self.kept[world][body.take("I")]
            elif name == "BACK":
                world, to = body.take("BI")
                self.present[world] = to
            elif name == "STEP":
                number, world, tool = body.take("IBB")
                self.steps[world, number] = Step(world, number, tool, body.text(), body.take("i"))

    def kinds(self):
        return [record.kind for record in self.records]

    def wipe(self, count):
        """Fills the last `count` record blocks with zeros."""
        for n in range(self.used - count, self.used):
            self.write(self.rec_start + n, bytes(BLOCK))

    def add(self, kind, body):
        """Adds one record of any kind in a group of its own, with a right sum. `kind` is its number."""
        data = struct.pack("<HHIQQ", kind, 0, len(body), self.records[-1].no + 1, self.records[-1].time) + body
        before = self.read(self.rec_start + self.used - 1)[SUMMED:]
        block = struct.pack("<8sQHHB3s", b"PILOTREC", self.used, FIRST | LAST, len(data), FLOOR, bytes(3)) + before + data
        block = block.ljust(SUMMED, b"\0")
        self.write(self.rec_start + self.used, block + hashlib.sha256(block).digest())

    # --- the pages --------------------------------------------------------

    def blocks_of(self, world, number):
        """Every block that a kept moment uses: block -> what it is."""
        found = {}

        def down(block, level, place):
            if block == 0:
                return
            found[block] = f"{('page', 'leaf', 'middle', 'root')[level]} {place}"
            if level:
                node = self.read(block)
                for i in range(128):
                    down(struct.unpack_from("<Q", node, i * 32)[0], level - 1, place * 128 + i)

        down(self.kept[world][number].root, 3, 0)
        return found
