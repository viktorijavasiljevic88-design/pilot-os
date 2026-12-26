#!/usr/bin/env python3
"""The one official way to build Pilot OS.

    python3 tools/build.py check
        Compiles every crate for the target it runs on, with the compile
        settings of the contract (docs/first-version.md, section 14.4),
        and checks the files that come out. Makes no image.

    python3 tools/build.py first-light
        Builds the floor programs, then the kernel, then the boot program
        with the kernel and the programs inside, then
            out/first-light/disk.img    the disk of the PC
            out/first-light/vars.fd     the PC's own small memory (UEFI variables)

    python3 tools/build.py first-light --bad bad_strip
        The same with one protection removed (contract, section 15.8). The
        result goes to out/first-light-bad_strip/, so a broken image never
        lies where a good one is expected.

    python3 tools/build.py world-slice [--bad NAME]
        The image out/world-slice/ in which world 0 (64 MB) runs: the world
        kernel (world/build.py makes it) with the files of seed/busybox, the
        screen, the stand-in for history, and a door that plays an agent with
        a fixed list of commands. Needs the files that "python3 seed/fetch.py"
        fetches.

    python3 tools/build.py agent-slice [--bad NAME]
        The image out/agent-slice/: the same world, and an MCP client on this
        computer can work in it as root, through COM2 (bench/bridge.py). The
        door and history are still stand-ins: no rules, no way out, no disk.

    python3 tools/build.py devtest NAME screen=hello port=ticker [--world FILE]
        An image for the kernel's own tests (kernel/devtests): the real boot
        program and kernel, but with small test programs from
        kernel/testprogs in the named places of BootInfo.programs (screen,
        history, door, sender, net, port). The result goes to out/devtest-NAME/.
        With --world, the stand-in for history is in it too, and world 0
        begins with FILE as its world kernel and with no other files. With a
        test program in the place of history, world 0 is there and Empty.

    python3 tools/build.py selftest
        Checks the checks of this tool. Needs no cargo and takes a second.

    Options for check, first-light, world-slice, agent-slice and devtest:
      --bad NAME         switch on the cargo feature NAME (bad_...) in every crate that has it
      --target-dir DIR   where cargo keeps its files (default: CARGO_TARGET_DIR, else target/)

The steps of a build, in this order:
    0. first moment     only for an image with a world: the world kernel and the seed become one
                        file (tools/firstmoment), which the stand-in for history carries inside
    1. floor programs   target x86_64-unknown-none, linked at 0x400000
    2. kernel           target x86_64-unknown-none, linked at 0xFFFFFFFF80000000
    3. boot program     target x86_64-unknown-uefi; step 1 and 2 go inside it
    4. disk image       GPT; partition 1 FAT32 with \\EFI\\BOOT\\BOOTX64.EFI; partition 2 for history
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import uuid
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MIB = 1024 * 1024


def die(message):
    sys.exit(f"build.py: {message}")


def say(message):
    print(f"build.py: {message}", flush=True)


# ---------------------------------------------------------------------------
# The compile settings of section 14.4
# ---------------------------------------------------------------------------

BARE = "x86_64-unknown-none"
UEFI = "x86_64-unknown-uefi"

# Passed to every crate that is built for the bare target. Without the "soft"
# settings the compiler itself crashes on poly1305 for this target.
SOFT = [
    "--cfg", 'aes_backend="soft"',
    "--cfg", 'polyval_backend="soft"',
    "--cfg", 'sha2_backend="soft"',
    "--cfg", 'chacha20_backend="soft"',
    "--cfg", 'poly1305_backend="soft"',
    "--cfg", 'curve25519_dalek_backend="serial"',
    "--cfg", 'getrandom_backend="custom"',
]

# The boot program gets two settings of its own, so that the same source
# always gives the same file and the same disk image. Without them the linker
# writes the time of the build into the file, and the name of a table of
# debug data that is different in every build.
UEFI_FLAGS = ["-C", "link-arg=/DEBUG:NONE", "-C", "link-arg=/Brepro"]

# The one linker script for all bare programs. The linker gets its path from
# the folder where cargo runs it: the root of the workspace that is built.
LINKER_SCRIPT = "crates/rt/link.ld"

# The kernel's test programs are a small workspace of their own, so that
# nobody has to edit the root Cargo.toml for them.
TESTPROGS = ROOT / "kernel" / "testprogs"

# Each group of bare programs: where it is linked (BASE), its code model, and
# the address its file must stay below (section 5). The same numbers are in
# crates/abi/src/layout.rs.
GROUPS = {
    "floor": {"base": 0x400000, "model": "small", "below": 0x1000_0000},
    "kernel": {"base": 0xFFFF_FFFF_8000_0000, "model": "kernel", "below": 0xFFFF_FFFF_C000_0000},
    # World kernels (0x4010_0000) are built by world/build.py, a workspace of its own.
}

# The six program files of BootInfo.programs, in their order (section 4).
# A program that is not in an image has an empty file there, and the boot
# program gives it Range { 0, 0 }.
PROGRAM_FILES = ["screen", "history", "door", "sender", "net", "port"]

# Which crate of floor/ is in which place of an image. first-light is the
# slice without worlds; `tick` stands in the place of port and only counts.
# In world-slice, `doorlist` stands in the place of door and plays an agent
# with a fixed list of commands. In agent-slice an agent connects from outside.
IMAGES = {
    "first-light": {"screen": "screen", "port": "tick"},
    "world-slice": {"screen": "screen", "history": "history", "door": "doorlist"},
    "agent-slice": {"screen": "screen", "history": "history", "door": "door", "port": "port"},
}

# World 0 of an image with a world: 64 MB (section 15.2). World 1 is absent.
WORLD_PAGES = [64 * 256, 0]
SEED = ROOT / "seed" / "busybox"

# The four shared crates. "check" compiles them for the bare target by name,
# also when no program uses one of them yet.
SHARED = ["abi", "checks", "rt", "seal"]


def bare_flags(group, workspace=ROOT):
    g = GROUPS[group]
    script = os.path.relpath(ROOT / LINKER_SCRIPT, workspace)
    return SOFT + [
        "-C", "relocation-model=static",
        "-C", f"link-arg=-T{script}",
        "-C", f"link-arg=--defsym=BASE={g['base']:#x}",
        "-C", f"code-model={g['model']}",
    ]


# ---------------------------------------------------------------------------
# Running cargo
# ---------------------------------------------------------------------------

def cargo_metadata():
    """What cargo knows about the workspace: crates, their features, who uses whom."""
    done = subprocess.run(["cargo", "metadata", "--format-version", "1"], cwd=ROOT, capture_output=True, text=True)
    if done.returncode != 0:
        die("cargo metadata failed:\n" + done.stderr)
    return json.loads(done.stdout)


# How the feature of a broken build must be named (section 15.8).
BAD_NAME = re.compile(r"bad_[a-z0-9_]+")


def world_features():
    """The broken builds of the world kernel."""
    text = (ROOT / "world" / "worldsys" / "Cargo.toml").read_text()
    return set(re.findall(r"^(bad_[a-z0-9_]+)\s*=", text, re.M))


class Bad:
    """The broken build that was asked for with --bad, or none.

    A feature of a crate that is only used by other crates cannot be switched
    on through them. So each cargo run names every workspace crate it builds
    that has the feature, and switches the feature on there.
    """

    def __init__(self, name, with_world=False):
        self.name = name
        self.used_in = set()
        # The world kernel has broken builds too. They are world/build.py's.
        self.of_world = with_world and name in world_features()
        if self.of_world:
            self.used_in.add("worldsys")
        if name is None or self.of_world:
            return
        if not BAD_NAME.fullmatch(name):
            die(f"--bad takes the name of a cargo feature that starts with bad_, not {name!r}")
        meta = cargo_metadata()
        members = set(meta["workspace_members"])
        self.crates = {p["id"]: p for p in meta["packages"] if p["id"] in members}
        self.id_of = {p["name"]: p["id"] for p in self.crates.values()}
        # Only what a crate needs to run, not what only its tests or its build script need.
        self.needs = {
            node["id"]: [d["pkg"] for d in node["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
            for node in meta["resolve"]["nodes"]
        }
        known = sorted({f for p in self.crates.values() for f in p["features"] if f.startswith("bad_")})
        if name not in known:
            die(f"no crate has the feature {name}. Known: {', '.join(known) or 'none'}")

    def arguments(self, packages):
        """The cargo arguments that switch the feature on for one cargo run."""
        if self.name is None or self.of_world:
            return []
        seen, todo = set(), [self.id_of[p] for p in packages]
        while todo:
            crate = todo.pop()
            if crate not in seen:
                seen.add(crate)
                todo.extend(self.needs.get(crate, []))
        have = sorted(self.crates[c]["name"] for c in seen if c in self.crates and self.name in self.crates[c]["features"])
        self.used_in.update(have)
        arguments = []
        for crate in have:
            arguments += ["-p", crate, "--features", f"{crate}/{self.name}"]
        return arguments

    def must_be_part_of(self, packages):
        """A broken build that removes nothing would pass for a test of the protection."""
        if self.name is not None and not self.of_world and not self.arguments(packages):
            die(f"the feature {self.name} exists, but in no crate that is part of this build. Nothing would be removed.")


def mind_dev_null():
    """Makes sure that cargo does not read rubbish from /dev/null.

    Cargo starts the compiler with /dev/null as its input when it asks it
    about a target. /dev/null must be the null device, which is always empty.
    On the machine where this tool was written, some other program replaced
    it by a plain file. Such a file keeps what is written "to /dev/null", the
    compiler then reads that as source code, and cargo stops with errors that
    explain nothing. Emptying the file is what every `> /dev/null` does too.
    """
    if os.path.isfile("/dev/null"):
        if not mind_dev_null.said:
            mind_dev_null.said = True
            say("WARNING: /dev/null on this machine is a plain file, not the null device. This build empties it before each cargo run.")
            say("WARNING: ask for the repair (as root): mknod -m 666 /dev/null.new c 1 3 && mv -f /dev/null.new /dev/null")
        with open("/dev/null", "w"):
            pass


mind_dev_null.said = False


def cargo_build(target_dir, target, packages, bad, flags=None, env=None, workspace=ROOT):
    """One run of `cargo build --release` for one target and one set of compile settings.

    `target` is None for a tool that runs on this computer. `bad` is None for
    those and for the kernel's test programs: they have no broken builds.
    """
    mind_dev_null()
    command = ["cargo", "build", "--release"] + (["--target", target] if target else [])
    for package in packages:
        command += ["-p", package]
    command += bad.arguments(packages) if bad else []

    environment = dict(os.environ)
    # The official build must not depend on settings of the caller's shell.
    for name in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_BUILD_RUSTFLAGS"):
        environment.pop(name, None)
    environment["CARGO_TARGET_DIR"] = str(target_dir)
    # Libraries carry the path of their source file in their panic texts. Cargo
    # keeps the sources in a folder of the person who builds. Without this
    # setting that person's folder name would be inside every image, and
    # floor_sum would be different on every machine.
    cargo_home = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")
    flags = (flags or []) + [f"--remap-path-prefix={cargo_home}=/cargo"]
    environment["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    # The kernel prints the active broken build as its first line (15.8). It
    # can read the name with option_env!("PILOT_BAD"); it is empty in a normal build.
    environment["PILOT_BAD"] = (bad.name if bad else None) or ""
    environment.update(env or {})

    say("cargo build --release --target " + (target or "this computer") + " " + " ".join(packages) + (f"   [{bad.name}]" if bad and bad.name else ""))
    if subprocess.run(command, cwd=workspace, env=environment).returncode != 0:
        die(f"cargo could not build {' '.join(packages)} for {target or 'this computer'}")
    return target_dir / (target or "") / "release"


# ---------------------------------------------------------------------------
# Checking a bare program file (ELF)
# ---------------------------------------------------------------------------

def elf_problems(data, base, below):
    """What is wrong with the file of a bare program. An empty list if nothing is.

    The kernel and every floor program must lie at a fixed address, start at
    BASE, stay below `below`, and have no part that is writable and runnable
    at once (section 5.2).
    """
    if len(data) < 64 or data[:4] != b"\x7fELF" or data[4] != 2 or data[5] != 1:
        return ["it is not a 64-bit little-endian ELF file"]
    kind, machine = struct.unpack_from("<HH", data, 16)
    entry, table = struct.unpack_from("<QQ", data, 24)
    entry_size, entries = struct.unpack_from("<HH", data, 54)
    problems = []
    if kind != 2:
        problems.append("it is not linked at a fixed address (relocation-model=static is missing)")
    if machine != 62:
        problems.append("it is not for x86-64")
    parts = []
    for i in range(entries):
        at = table + i * entry_size
        if at + 56 > len(data):
            return problems + ["its table of parts is cut off"]
        p_type, flags, offset, vaddr, _, _, memsz, _ = struct.unpack_from("<IIQQQQQQ", data, at)
        if p_type == 1 and memsz > 0:  # a part that is loaded into memory
            parts.append((vaddr, memsz, flags, offset))
    if not parts:
        return problems + ["it has no part to load"]
    start = min(vaddr for vaddr, _, _, _ in parts)
    end = max(vaddr + memsz for vaddr, memsz, _, _ in parts)
    if start != base:
        problems.append(f"it starts at {start:#x}, not at its BASE {base:#x}")
    if end > below:
        problems.append(f"it ends at {end:#x}, above its room, which ends at {below:#x}")
    for vaddr, memsz, flags, offset in parts:
        if flags & 1 and flags & 2:
            problems.append(f"the part at {vaddr:#x} is writable and runnable at once")
        if vaddr % 4096 or offset % 4096:
            problems.append(f"the part at {vaddr:#x} does not start at a page")
    if not any(flags & 1 and vaddr <= entry < vaddr + memsz for vaddr, memsz, flags, _ in parts):
        problems.append(f"its entry {entry:#x} is not inside a runnable part")
    return problems


def check_elf(path, group):
    g = GROUPS[group]
    problems = elf_problems(path.read_bytes(), g["base"], g["below"])
    if problems:
        die(f"{path} is not a good {group} file: " + "; ".join(problems))


# ---------------------------------------------------------------------------
# Steps 1 to 3: floor programs, kernel, boot program
# ---------------------------------------------------------------------------

def keep(source, to):
    """Copies a file, but leaves an equal copy alone, so that cargo does not rebuild for nothing."""
    data = source.read_bytes() if source else b""
    if not to.exists() or to.read_bytes() != data:
        to.parent.mkdir(parents=True, exist_ok=True)
        to.write_bytes(data)
    return data


def build_first_moment(target_dir, out, world_kernel, seed):
    """Step 0: the first moment of world 0 as one file. Returns its path."""
    tool = cargo_build(target_dir / "host", None, ["firstmoment"], None) / "firstmoment"
    done = subprocess.run([str(tool), str(world_kernel), str(seed), str(WORLD_PAGES[0]), "0", str(out)])
    if done.returncode != 0:
        die("the first moment of world 0 could not be made")
    return out


def build_boot_file(target_dir, parts_dir, bad, programs, also_shared=False, tests=None, moment0=None):
    """Builds everything up to the boot program. Returns the path of the .efi file.

    `programs` says which crate of floor/ goes into which place of the
    image: {"screen": "screen"}. For an image of the kernel's own tests,
    `tests` does the same for test programs: {"screen": "hello"}. `moment0`
    is the first moment of world 0.
    """
    tests = tests or {}
    crates = sorted(set(programs.values()))
    bad.must_be_part_of(crates + ["kernel", "boot"])
    parts_dir.mkdir(parents=True, exist_ok=True)
    if moment0 is None:
        moment0 = parts_dir / "no-moment"
        keep(None, moment0)
    # Step 1: floor programs, and the test programs that stand in for floor programs.
    files = {}
    if programs:
        floor = cargo_build(target_dir / "floor", BARE, (SHARED if also_shared else []) + crates, bad, bare_flags("floor"),
                            env={"PILOT_MOMENT0": str(moment0)})
        files.update({place: floor / crate for place, crate in programs.items()})
    if tests:
        built = cargo_build(target_dir / "testprogs", BARE, sorted(set(tests.values())), None,
                            bare_flags("floor", TESTPROGS), workspace=TESTPROGS)
        files.update({place: built / crate for place, crate in tests.items()})
    missing = [name for name in PROGRAM_FILES if name not in files]
    for file in files.values():
        check_elf(file, "floor")

    # Step 2: kernel.
    kernel = cargo_build(target_dir / "kernel", BARE, ["kernel"], bad, bare_flags("kernel"))
    check_elf(kernel / "kernel", "kernel")

    # The files that go into the boot program, in a place of their own.
    floor_sum = hashlib.sha256()
    floor_sum.update(keep(kernel / "kernel", parts_dir / "kernel"))
    sizes = [f"kernel {(parts_dir / 'kernel').stat().st_size:,}"]
    for name in PROGRAM_FILES:
        data = keep(files.get(name), parts_dir / name)
        floor_sum.update(data)
        crate = tests.get(name) or programs.get(name, name)
        sizes.append(f"{name} {len(data):,}" + (f" ({crate})" if crate != name else ""))

    # Step 3: boot program. It takes the files in with include_bytes!(env!("PILOT_..."))
    # and needs none of the settings of 14.4, which are for the bare target.
    inside = {"PILOT_KERNEL": str(parts_dir / "kernel")}
    inside.update({f"PILOT_{name.upper()}": str(parts_dir / name) for name in PROGRAM_FILES})
    boot = cargo_build(target_dir / "boot", UEFI, ["boot"], bad, UEFI_FLAGS, env=inside)

    say("bytes inside the boot program: " + ", ".join(sizes))
    if missing:
        say("not in this build, so their files are empty: " + ", ".join(missing))
    say("floor_sum " + floor_sum.hexdigest())
    return boot / "boot.efi"


# ---------------------------------------------------------------------------
# Step 4: the disk image
# ---------------------------------------------------------------------------

SECTOR = 512
ESP_TYPE = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b"    # what UEFI starts from
PILOT_TYPE = "50494c4f-5448-4953-544f-525900000001"  # history's partition (section 9)
ESP_MIB = 64                                          # section 9: partition 1 is FAT32, 64 MB
OVMF_VARS = "/usr/share/OVMF/OVMF_VARS_4M.fd"         # section 15.3


def gpt(sectors, partitions, disk_id):
    """A partition table (GPT) for a disk of `sectors` sectors.

    `partitions` is a list of (type, id, first sector, last sector, name).
    Returns the bytes for the start of the disk (34 sectors) and for its end
    (33 sectors): the table is kept twice.
    """
    entries = b""
    for kind, ident, first, last, name in partitions:
        entries += uuid.UUID(kind).bytes_le + uuid.UUID(ident).bytes_le
        entries += struct.pack("<QQQ", first, last, 0) + name.encode("utf-16-le").ljust(72, b"\0")
    entries = entries.ljust(128 * 128, b"\0")

    def head(here, other, entries_at):
        fields = (b"EFI PART", 0x10000, 92, 0, 0, here, other, 34, sectors - 34, uuid.UUID(disk_id).bytes_le, entries_at, 128, 128, zlib.crc32(entries))
        raw = struct.pack("<8sIIIIQQQQ16sQIII", *fields)
        raw = raw[:16] + struct.pack("<I", zlib.crc32(raw)) + raw[20:]
        return raw.ljust(SECTOR, b"\0")

    # Sector 0 says to old tools: this whole disk is taken.
    guard = bytearray(SECTOR)
    guard[446:462] = struct.pack("<B3sB3sII", 0, b"\x00\x02\x00", 0xEE, b"\xff\xff\xff", 1, min(sectors - 1, 0xFFFFFFFF))
    guard[510:512] = b"\x55\xaa"
    return bytes(guard) + head(1, sectors - 1, 2) + entries, entries + head(sectors - 1, 1, sectors - 33)


def gpt_problems(disk):
    """What is wrong with the partition table at the start of a disk image. Used by the selftest."""
    head = disk[SECTOR:SECTOR + 92]
    if head[:8] != b"EFI PART":
        return ["no GPT"]
    problems = []
    if zlib.crc32(head[:16] + b"\0\0\0\0" + head[20:]) != struct.unpack_from("<I", head, 16)[0]:
        problems.append("the sum of the head is wrong")
    if zlib.crc32(disk[2 * SECTOR:34 * SECTOR]) != struct.unpack_from("<I", head, 88)[0]:
        problems.append("the sum of the entries is wrong")
    return problems


def run_tool(command):
    # A fixed date and time zone, so that the same files give the same image.
    environment = dict(os.environ, SOURCE_DATE_EPOCH="1767225600", TZ="UTC", MTOOLS_SKIP_CHECK="1")
    try:
        done = subprocess.run(command, env=environment, capture_output=True, text=True)
    except FileNotFoundError:
        die(f"{command[0]} is not installed (it is part of mtools)")
    if done.returncode != 0:
        die(f"{' '.join(command)} failed:\n{done.stdout}{done.stderr}")


def make_disk(image, boot_file, history_mib):
    """Writes the disk image: GPT, partition 1 with the boot program, partition 2 empty."""
    first = MIB // SECTOR                                 # partition 1 starts at 1 MB
    middle = first + ESP_MIB * MIB // SECTOR              # partition 2 starts here
    sectors = middle + history_mib * MIB // SECTOR + MIB // SECTOR   # and 1 MB is left free at the end
    name = image.parent.name
    partitions = [
        (ESP_TYPE, str(uuid.uuid5(uuid.NAMESPACE_DNS, f"boot.{name}.pilot-os")), first, middle - 1, "Pilot OS boot"),
        (PILOT_TYPE, str(uuid.uuid5(uuid.NAMESPACE_DNS, f"history.{name}.pilot-os")), middle, sectors - first - 1, "Pilot OS history"),
    ]
    start, end = gpt(sectors, partitions, str(uuid.uuid5(uuid.NAMESPACE_DNS, f"disk.{name}.pilot-os")))

    image.parent.mkdir(parents=True, exist_ok=True)
    with open(image, "wb") as disk:
        disk.truncate(sectors * SECTOR)                   # all zero; takes no room until written
        disk.write(start)
        disk.seek((sectors - 33) * SECTOR)
        disk.write(end)

    # Partition 1: FAT32 with one file. One sector per cluster, because FAT32
    # needs at least 65,525 clusters and 64 MB has only 131,072 sectors.
    inside = f"{image}@@{first * SECTOR}"
    run_tool(["mformat", "-i", inside, "-F", "-c", "1", "-T", str(ESP_MIB * MIB // SECTOR), "-h", "255", "-s", "63",
              "-H", str(first), "-N", "50494C4F", "-v", "PILOT", "::"])
    run_tool(["mmd", "-i", inside, "::/EFI", "::/EFI/BOOT"])
    run_tool(["mcopy", "-i", inside, str(boot_file), "::/EFI/BOOT/BOOTX64.EFI"])
    # Partition 2 stays empty for now. The image tool will write history's format into it.
    return sectors * SECTOR


# ---------------------------------------------------------------------------
# The commands
# ---------------------------------------------------------------------------

def target_dir_of(args):
    chosen = args.target_dir or os.environ.get("CARGO_TARGET_DIR") or str(ROOT / "target")
    return Path(chosen).resolve()


def put_world_sizes(boot, pages):
    """Writes the sizes of the worlds into the finished boot file, behind its mark (section 15.2; boot/src/start.rs)."""
    mark = b"PILOT WORLD SIZE"
    if boot.count(mark) != 1:
        die(f"the boot file has {boot.count(mark)} places for the world sizes, not one")
    at = boot.index(mark) + len(mark)
    return boot[:at] + struct.pack(f"<{len(pages)}I", *pages) + boot[at + 4 * len(pages):]


def command_check(args):
    bad = Bad(args.bad)
    target_dir = target_dir_of(args)
    # Every place gets its own crate; the stand-ins of floor/ are compiled and checked too.
    crates = [path.parent.name for path in sorted((ROOT / "floor").glob("*/Cargo.toml"))]
    programs = {name if name in PROGRAM_FILES else f"({name})": name for name in crates}
    boot_file = build_boot_file(target_dir, target_dir / "check-parts", bad, programs, also_shared=True)
    # The kernel's test programs must compile and link like real floor programs.
    names = sorted(p.parent.name for p in TESTPROGS.glob("*/Cargo.toml"))
    tests = cargo_build(target_dir / "testprogs", BARE, names, None, bare_flags("floor", TESTPROGS), workspace=TESTPROGS)
    for name in names:
        check_elf(tests / name, "floor")
    say(f"check passed: every crate compiles for its target. Boot program: {boot_file.stat().st_size:,} bytes")


def command_first_light(args):
    build_image(args, "first-light", IMAGES["first-light"])


def command_world_slice(args):
    """world-slice and agent-slice: world 0 with the world kernel and the files of the seed."""
    if not (SEED / "bin" / "busybox").is_file():
        die(f"{SEED.relative_to(ROOT)} is not there: the files of world 0 come from it. Fetch them first: python3 seed/fetch.py")
    build_image(args, args.command, IMAGES[args.command], world_kernel="worldsys")


def command_devtest(args):
    if not re.fullmatch(r"[a-z0-9_]+", args.name):
        die(f"the name of a test image is made of small letters, digits and _, not {args.name!r}")
    tests = {}
    for pair in args.programs:
        place, _, crate = pair.partition("=")
        if place not in PROGRAM_FILES or place in tests or (args.world and place == "history"):
            die(f"{pair!r}: write PLACE=PROGRAM, each place once. Places: {', '.join(PROGRAM_FILES)}. With --world, history is taken")
        if not re.fullmatch(r"[a-z0-9_]+", crate) or not (TESTPROGS / crate / "Cargo.toml").exists():
            die(f"{pair!r}: there is no test program kernel/testprogs/{crate}")
        tests[place] = crate
    if args.world and not Path(args.world).is_file():
        die(f"there is no world kernel file {args.world}")
    build_image(args, f"devtest-{args.name}", {"history": "history"} if args.world else {}, tests, world_kernel=args.world)


def build_image(args, name, programs, tests=None, world_kernel=None):
    """Builds out/NAME/disk.img and vars.fd, or out/NAME-bad_x/ for a broken build.

    `world_kernel`: None = no world; "worldsys" = the world kernel, built
    here, with the files of the seed; else a file, without a seed.
    """
    bad = Bad(args.bad, with_world=world_kernel == "worldsys")
    out = ROOT / "out" / (name if bad.name is None else f"{name}-{bad.name}")
    if not Path(OVMF_VARS).exists():
        die(f"{OVMF_VARS} is missing (it comes with the package ovmf)")
    target_dir, parts = target_dir_of(args), out / "parts"
    parts.mkdir(parents=True, exist_ok=True)
    moment0 = None
    if world_kernel == "worldsys":
        folder = out / "world"
        command = [sys.executable, str(ROOT / "world" / "build.py"), "--only-worldsys", "--out", str(folder.relative_to(ROOT)),
                   "--target-dir", str(target_dir / "world")]
        if bad.of_world:
            command += ["--bad", bad.name]
            folder = folder.with_name(f"world-{bad.name}")          # world/build.py puts a broken file there
        if subprocess.run(command).returncode != 0:
            die("world/build.py could not build the world kernel")
        moment0 = build_first_moment(target_dir, parts / "moment0", folder / "worldsys", SEED)
    elif world_kernel:
        no_files = parts / "no-files"
        no_files.mkdir(exist_ok=True)
        moment0 = build_first_moment(target_dir, parts / "moment0", world_kernel, no_files)
    boot_file = build_boot_file(target_dir, parts, bad, programs, tests=tests, moment0=moment0)
    has_world = world_kernel or "history" in (tests or {})
    (out / "BOOTX64.EFI").write_bytes(put_world_sizes(boot_file.read_bytes(), WORLD_PAGES if has_world else [0, 0]))
    # History's partition is small here: nothing uses it before the image tool exists.
    size = make_disk(out / "disk.img", out / "BOOTX64.EFI", history_mib=16)
    shutil.copyfile(OVMF_VARS, out / "vars.fd")
    shown = out.relative_to(ROOT)
    say(f"built {shown}/disk.img ({size // MIB} MB) and {shown}/vars.fd" + (f" with {bad.name} in {', '.join(sorted(bad.used_in))}" if bad.name else ""))


def command_selftest(args):
    """Every check of this tool must refuse what it is there to refuse."""
    def elf(kind=2, entry=0x400000, parts=((0x400000, 0x1000, 5), (0x401000, 0x1000, 4), (0x402000, 0x2000, 6))):
        head = b"\x7fELF\x02\x01\x01" + bytes(9) + struct.pack("<HHIQQQIHHHHHH", kind, 62, 1, entry, 64, 0, 0, 64, 56, len(parts), 0, 0, 0)
        table = b"".join(struct.pack("<IIQQQQQQ", 1, flags, 0x1000 + i * 0x1000, vaddr, vaddr, size, size, 4096) for i, (vaddr, size, flags) in enumerate(parts))
        return head + table

    floor = (GROUPS["floor"]["base"], GROUPS["floor"]["below"])
    cases = [
        ("a good file", elf(), None),
        ("a file that can be moved", elf(kind=3), "fixed address"),
        ("a file at the wrong address", elf(entry=0x500000, parts=((0x500000, 0x1000, 5),)), "not at its BASE"),
        ("a writable and runnable part", elf(parts=((0x400000, 0x1000, 7),)), "writable and runnable"),
        ("a part inside a page", elf(parts=((0x400000, 0x1000, 5), (0x401800, 0x100, 6))), "does not start at a page"),
        ("an entry outside the code", elf(entry=0x402000), "not inside a runnable part"),
        ("a file that reaches into the heap", elf(parts=((0x400000, 0x1000, 5), (0x401000, 0x1000_0000, 6))), "above its room"),
        ("no ELF file", b"MZ" + bytes(100), "not a 64-bit"),
    ]
    for what, data, expected in cases:
        problems = elf_problems(data, *floor)
        if (expected is None) != (not problems) or (expected and not any(expected in p for p in problems)):
            die(f"selftest: {what}: expected {expected or 'no problem'}, got {problems or 'no problem'}")

    sectors = 8 * MIB // SECTOR
    start, end = gpt(sectors, [(ESP_TYPE, str(uuid.UUID(int=1)), 2048, 4095, "a"), (PILOT_TYPE, str(uuid.UUID(int=2)), 4096, 8191, "b")], str(uuid.UUID(int=3)))
    if len(start) != 34 * SECTOR or len(end) != 33 * SECTOR or gpt_problems(start):
        die(f"selftest: a fresh partition table is not accepted: {gpt_problems(start)}")
    # Section 9 gives the type of partition 2 as text. On the disk its first three groups are turned round.
    if start[2 * SECTOR + 128:][:16] != bytes.fromhex("4f4c4950" "4854" "5349" "544f" "525900000001"):
        die("selftest: the type of partition 2 is not the one of section 9")
    if struct.unpack_from("<QQ", start, 2 * SECTOR + 128 + 32) != (4096, 8191):
        die("selftest: partition 2 is not where it was put")
    for at in (SECTOR + 40, 2 * SECTOR + 5):  # one changed byte in the head, one in the entries
        changed = bytearray(start)
        changed[at] ^= 1
        if not gpt_problems(bytes(changed)):
            die(f"selftest: a partition table with a changed byte at {at} was accepted")

    for name in ("", "bad_", "strip", "bad_Strip", "bad_x;y", "bad_x --ship"):
        if BAD_NAME.fullmatch(name):
            die(f"selftest: {name!r} was taken as the name of a broken build")
    if not BAD_NAME.fullmatch("bad_strip"):
        die("selftest: bad_strip was not taken as the name of a broken build")
    if put_world_sizes(b"abPILOT WORLD SIZE" + bytes(8) + b"yz", [16384, 1]) != b"abPILOT WORLD SIZE\0\x40\0\0\1\0\0\0yz":
        die("selftest: the world sizes do not go where they belong")
    say(f"selftest passed: {len(cases)} program files, the partition table, the names of broken builds")


def main():
    parser = argparse.ArgumentParser(description="The one official way to build Pilot OS.", epilog="See the top of this file for more.")
    commands = parser.add_subparsers(dest="command", required=True, metavar="check | first-light | world-slice | agent-slice | devtest | selftest")
    for name, run, text in (
        ("check", command_check, "compile every crate for its target"),
        ("first-light", command_first_light, "build out/first-light/disk.img and vars.fd"),
        ("world-slice", command_world_slice, "build out/world-slice/: BusyBox runs in world 0"),
        ("agent-slice", command_world_slice, "build out/agent-slice/: an MCP client works in world 0"),
        ("devtest", command_devtest, "build out/devtest-NAME/ with test programs from kernel/testprogs"),
    ):
        one = commands.add_parser(name, help=text)
        if name == "devtest":
            one.add_argument("name", metavar="NAME", help="the image goes to out/devtest-NAME/")
            one.add_argument("programs", metavar="PLACE=PROGRAM", nargs="+", help="for example screen=hello port=ticker")
            one.add_argument("--world", metavar="FILE", help="world 0 begins with this world kernel and without files")
        one.add_argument("--bad", metavar="NAME", help="switch on the cargo feature NAME (bad_...) in every crate that has it")
        one.add_argument("--target-dir", metavar="DIR", help="where cargo keeps its files")
        one.set_defaults(run=run)
    commands.add_parser("selftest", help="check the checks of this tool").set_defaults(run=command_selftest)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
