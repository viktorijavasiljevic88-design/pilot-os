"""The disk image: reading the boot file out of it, and making a small one.

Section 9 of the contract: one disk with a GPT. Partition 1 is FAT32, 64 MB,
and holds only \\EFI\\BOOT\\BOOTX64.EFI. Partition 2 has a type of its own and
belongs to history.

`boot_file` reads that structure with nothing but this file, so a test can
say what is wrong with an image before it starts a PC with it. `make` writes
such a disk around one boot file; only the harness's own self-test uses it,
for its stand-in. The images of Pilot OS come from tools/build.py.
"""

import hashlib
import os
import struct
import subprocess
import uuid
import zlib
from pathlib import Path

SECTOR = 512
MIB = 1024 * 1024
ESP_TYPE = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b"      # what UEFI starts from
PILOT_TYPE = "50494c4f-5448-4953-544f-525900000001"    # history's partition (section 9)
ESP_MIB = 64
BOOT_PATH = "EFI/BOOT/BOOTX64.EFI"


class DiskProblem(Exception):
    """The disk image is not what section 9 describes."""


# ---------------------------------------------------------------------------
# Reading
# ---------------------------------------------------------------------------

def partitions(disk):
    """The partitions of an open disk image: a list of (type, first byte, length in bytes)."""
    disk.seek(SECTOR)
    head = disk.read(92)
    if head[:8] != b"EFI PART":
        raise DiskProblem("it has no partition table (GPT)")
    if zlib.crc32(head[:16] + bytes(4) + head[20:]) != struct.unpack_from("<I", head, 16)[0]:
        raise DiskProblem("the sum of its partition table head is wrong")
    entries_at, count, size, entries_sum = struct.unpack_from("<QIII", head, 72)
    if size < 128 or count > 1024:
        raise DiskProblem("its partition table has an odd shape")
    disk.seek(entries_at * SECTOR)
    entries = disk.read(count * size)
    if zlib.crc32(entries) != entries_sum:
        raise DiskProblem("the sum of its partition entries is wrong")
    found = []
    for i in range(count):
        entry = entries[i * size:(i + 1) * size]
        if any(entry[:16]):
            first, last = struct.unpack_from("<QQ", entry, 32)
            found.append((str(uuid.UUID(bytes_le=entry[:16])), first * SECTOR, (last - first + 1) * SECTOR))
    return found


class _Fat32:
    """Just enough of FAT32 to list the files of a small partition."""

    def __init__(self, disk, start):
        self.disk, self.start = disk, start
        disk.seek(start)
        boot = disk.read(SECTOR)
        if boot[510:512] != b"\x55\xaa" or boot[82:87] != b"FAT32":
            raise DiskProblem("partition 1 is not FAT32")
        self.sector, self.per_cluster, reserved, fats = struct.unpack_from("<HBHB", boot, 11)
        fat_sectors, _, _, self.root = struct.unpack_from("<IHHI", boot, 36)
        if self.sector == 0 or self.per_cluster == 0:
            raise DiskProblem("partition 1 has a broken FAT32 head")
        self.fat_at = start + reserved * self.sector
        self.data_at = self.fat_at + fats * fat_sectors * self.sector
        self.clusters = fat_sectors * self.sector // 4

    def chain(self, cluster):
        """The bytes of a file or folder that starts at `cluster`."""
        data, seen = b"", 0
        while 2 <= cluster < 0x0FFFFFF8:
            seen += 1
            if cluster >= self.clusters or seen > self.clusters:
                raise DiskProblem("partition 1 has a broken chain of clusters")
            self.disk.seek(self.data_at + (cluster - 2) * self.per_cluster * self.sector)
            data += self.disk.read(self.per_cluster * self.sector)
            self.disk.seek(self.fat_at + cluster * 4)
            cluster = struct.unpack("<I", self.disk.read(4))[0] & 0x0FFFFFFF
        return data

    def files(self, cluster=None, path="", depth=0):
        """Every file below a folder: a list of (path, first cluster, length)."""
        if depth > 8:
            raise DiskProblem("partition 1 has folders inside folders without end")
        found = []
        folder = self.chain(self.root if cluster is None else cluster)
        for at in range(0, len(folder), 32):
            entry = folder[at:at + 32]
            if entry[0] == 0:
                break
            kind = entry[11]
            if entry[0] == 0xE5 or kind == 0x0F or kind & 0x08:    # deleted, part of a long name, the label
                continue
            name, ending = entry[0:8].decode("latin-1").rstrip(), entry[8:11].decode("latin-1").rstrip()
            if name in (".", ".."):
                continue
            name = path + name + ("." + ending if ending else "")
            first = struct.unpack_from("<H", entry, 20)[0] << 16 | struct.unpack_from("<H", entry, 26)[0]
            if kind & 0x10:
                found += self.files(first, name + "/", depth + 1)
            else:
                found.append((name, first, struct.unpack_from("<I", entry, 28)[0]))
        return found


def boot_file(image):
    """Checks a disk image against section 9 and returns the bytes of its boot file.

    Raises DiskProblem with the reason if the image is not: a GPT; partition 1
    of the UEFI type, 64 MB, FAT32, holding only \\EFI\\BOOT\\BOOTX64.EFI;
    partition 2 of history's type.
    """
    with open(image, "rb") as disk:
        parts = partitions(disk)
        if len(parts) != 2:
            raise DiskProblem(f"it has {len(parts)} partitions, not 2")
        (kind1, start1, length1), (kind2, _, _) = parts
        if kind1 != ESP_TYPE:
            raise DiskProblem("partition 1 does not have the type that UEFI starts from")
        if length1 != ESP_MIB * MIB:
            raise DiskProblem(f"partition 1 has {length1 // MIB} MB, not {ESP_MIB}")
        if kind2 != PILOT_TYPE:
            raise DiskProblem(f"partition 2 has the type {kind2}, not {PILOT_TYPE} (section 9)")
        fat = _Fat32(disk, start1)
        files = fat.files()
        names = sorted(name.upper() for name, _, _ in files)
        if names != [BOOT_PATH]:
            raise DiskProblem(f"partition 1 holds {names or 'nothing'}, not only {BOOT_PATH}")
        _, first, length = files[0]
        data = fat.chain(first)[:length]
        if len(data) != length or data[:2] != b"MZ":
            raise DiskProblem(f"{BOOT_PATH} is not a whole UEFI program")
        return data


def sha256(data):
    return hashlib.sha256(data).hexdigest()


# ---------------------------------------------------------------------------
# Making (for the stand-in of the self-test only)
# ---------------------------------------------------------------------------

def _gpt(sectors, parts, disk_id):
    """The two copies of a partition table. `parts` is a list of (type, id, first sector, last sector, name)."""
    entries = b""
    for kind, ident, first, last, name in parts:
        entries += uuid.UUID(kind).bytes_le + uuid.UUID(ident).bytes_le
        entries += struct.pack("<QQQ", first, last, 0) + name.encode("utf-16-le").ljust(72, b"\0")
    entries = entries.ljust(128 * 128, b"\0")

    def head(here, other, entries_at):
        raw = struct.pack("<8sIIIIQQQQ16sQIII", b"EFI PART", 0x10000, 92, 0, 0, here, other, 34, sectors - 34,
                          uuid.UUID(disk_id).bytes_le, entries_at, 128, 128, zlib.crc32(entries))
        raw = raw[:16] + struct.pack("<I", zlib.crc32(raw)) + raw[20:]
        return raw.ljust(SECTOR, b"\0")

    guard = bytearray(SECTOR)       # tells old tools that the whole disk is taken
    guard[446:462] = struct.pack("<B3sB3sII", 0, b"\x00\x02\x00", 0xEE, b"\xff\xff\xff", 1, min(sectors - 1, 0xFFFFFFFF))
    guard[510:512] = b"\x55\xaa"
    return bytes(guard) + head(1, sectors - 1, 2) + entries, entries + head(sectors - 1, 1, sectors - 33)


def _tool(command):
    environment = dict(os.environ, SOURCE_DATE_EPOCH="1767225600", TZ="UTC", MTOOLS_SKIP_CHECK="1")
    try:
        done = subprocess.run(command, env=environment, stdin=subprocess.DEVNULL, capture_output=True, text=True)
    except FileNotFoundError:
        raise DiskProblem(f"{command[0]} is not installed (it is part of mtools)") from None
    if done.returncode != 0:
        raise DiskProblem(f"{' '.join(command)} failed:\n{done.stdout}{done.stderr}")


def make(image, efi_file):
    """Writes a disk image of the shape of section 9 around one boot file.

    The same layout as tools/build.py gives: partition 1 from 1 MB on, 64 MB,
    FAT32 with one sector per cluster; partition 2 of 1 MB, all zero.
    """
    image = Path(image)
    first = MIB // SECTOR
    middle = first + ESP_MIB * MIB // SECTOR
    sectors = middle + 2 * MIB // SECTOR
    name = uuid.uuid5(uuid.NAMESPACE_DNS, "stand-in.harness.pilot-os")
    parts = [(ESP_TYPE, str(uuid.uuid5(name, "boot")), first, middle - 1, "stand-in boot"),
             (PILOT_TYPE, str(uuid.uuid5(name, "history")), middle, sectors - first - 1, "stand-in history")]
    start, end = _gpt(sectors, parts, str(uuid.uuid5(name, "disk")))
    image.parent.mkdir(parents=True, exist_ok=True)
    with open(image, "wb") as disk:
        disk.truncate(sectors * SECTOR)
        disk.write(start)
        disk.seek((sectors - 33) * SECTOR)
        disk.write(end)
    inside = f"{image}@@{first * SECTOR}"
    _tool(["mformat", "-i", inside, "-F", "-c", "1", "-T", str(ESP_MIB * MIB // SECTOR), "-h", "255", "-s", "63",
           "-H", str(first), "-N", "5354414E", "-v", "STANDIN", "::"])
    _tool(["mmd", "-i", inside, "::/EFI", "::/EFI/BOOT"])
    _tool(["mcopy", "-i", inside, str(efi_file), "::/EFI/BOOT/BOOTX64.EFI"])
    return image
