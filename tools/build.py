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
        screen, history, and a stand-in for the door that plays an agent with
        a fixed list of commands. Needs the files that "python3 seed/fetch.py"
        fetches. The disk is the one of images/disk.json.

    python3 tools/build.py agent-slice [--bad NAME]
        The image out/agent-slice/: the same world, and an MCP client on this
        computer can work in it as root, through COM3 (bench/bridge.py). What
        it did is on the disk and is there after the next start. It has no
        places, so nothing can leave.

    python3 tools/build.py node-slice [--bad NAME]
        The image out/node-slice/: the same with a world of 1 GB in which
        Node and npm are. The PC needs 2,048 MB. There is no network yet, so
        npm can only install what is in the world. Needs the files that
        "python3 seed/fetch_npm.py" fetches, too.

    python3 tools/build.py dev-slice [--bad NAME]
        The image out/dev-slice/: the same, and world 0 also has bash, git,
        Python, curl, jq and make: what a coding agent uses every day. Needs the
        files that "python3 seed/fetch_dev.py" fetches, too.

    python3 tools/build.py test [--bad NAME]
        The image out/test/ of the acceptance tests (contract, section 16):
        two worlds with BusyBox, each with an agent port of its own, and the
        places of images/test.json, behind which the test servers stand. Makes
        their keys (bench/keys.py) if they are missing.

    python3 tools/build.py full [--bad NAME]
        The image out/full/ of the acceptance test T24: two worlds, and a
        record area of only 2 MB, so that a test can fill it.

    python3 tools/build.py npm [--bad NAME]
        The image out/npm/ of the acceptance test T20: world 0 has 1 GB, Node
        and npm, and may read from the registry of npm. The PC needs 2,048 MB.

    python3 tools/build.py package [--bad NAME]
        The image out/package/: the files of dev-slice, a small server and the
        npm packages it needs. World 0 may read from the real registry of npm,
        and pay at a test bank on the PC of the person. tools/package/make.py
        calls this and makes a folder of it that a person can take home. For
        tests there is package-mirror: the same, but bench/mirror.py stands in
        the place of the registry.

    python3 tools/build.py devtest NAME screen=hello port=ticker [--world FILE]
        An image for the kernel's own tests (kernel/devtests): the real boot
        program and kernel, but with small test programs from
        kernel/testprogs in the named places of BootInfo.programs (screen,
        history, door, sender, net, port). The result goes to out/devtest-NAME/.
        With --world, history is in it too, and world 0 begins with FILE as
        its world kernel and with no other files. With a test program in the
        place of history, world 0 is there and Empty.

    python3 tools/build.py selftest
        Checks the checks of this tool. Needs no cargo and takes a second.

    Options for all of them but selftest:
      --bad NAME         switch on the cargo feature NAME (bad_...) in every crate that has it
      --ship             for an image that people get: refuse if any test feature is on
      --target-dir DIR   where cargo keeps its files (default: CARGO_TARGET_DIR, else target/)

The steps of a build, in this order:
    0. world kernel     only for an image with a world (world/build.py)
    1. floor programs   target x86_64-unknown-none, linked at 0x400000
    2. kernel           target x86_64-unknown-none, linked at 0xFFFFFFFF80000000
    3. boot program     target x86_64-unknown-uefi; step 1 and 2 go inside it
    4. disk image       the image tool (tools/image): partition 1 with \\EFI\\BOOT\\BOOTX64.EFI,
                        partition 2 for history, with the first moment of each world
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
# slice without worlds; `tick` stands in the place of port and only counts,
# and `doorlist` in the place of door answers the key G. In world-slice
# `doorlist` also plays an agent with a fixed list of commands. In agent-slice,
# node-slice and dev-slice an agent connects from outside.
IMAGES = {
    "first-light": {"screen": "screen", "door": "doorlist", "port": "tick"},
    "world-slice": {"screen": "screen", "history": "history", "door": "doorlist"},
    "agent-slice": {"screen": "screen", "history": "history", "door": "door", "port": "port"},
}
for _name in ("node-slice", "dev-slice"):
    IMAGES[_name] = IMAGES["agent-slice"]
# These have places, so they need a way out.
for _name in ("test", "full", "npm", "package", "package-mirror"):
    IMAGES[_name] = {**IMAGES["agent-slice"], "sender": "sender", "net": "net"}

# The disk of an image with the real world kernel: a file for the image tool
# (section 15.2), a file of its seed that must have been fetched, and how. The
# other images get theirs from `test_disk`.
BUSYBOX = ("images/disk.json", "seed/busybox/bin/busybox", "python3 seed/fetch.py")
DISKS = {
    "world-slice": BUSYBOX,
    "agent-slice": BUSYBOX,
    "test": ("images/test.json", *BUSYBOX[1:]),
    "full": ("images/full.json", *BUSYBOX[1:]),
    "node-slice": ("images/node.json", "seed/npm/usr/bin/node", "python3 seed/fetch.py, then python3 seed/fetch_npm.py"),
    "npm": ("images/npm.json", "seed/npm/usr/bin/node", "python3 seed/fetch.py, then python3 seed/fetch_npm.py"),
    "dev-slice": ("images/dev.json", "seed/dev/bin/bash", "python3 seed/fetch.py, then fetch_npm.py and fetch_dev.py in the same folder"),
    "package": ("images/package.json", "seed/package/root/demo/server.js", "python3 tools/package/make.py, which also calls this"),
    "package-mirror": ("images/package-mirror.json", "seed/package/root/demo/server.js", "python3 tools/package/make.py --mirror"),
}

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

def cargo_metadata(workspace=ROOT):
    """What cargo knows about a workspace: crates, their features, who uses whom."""
    done = subprocess.run(["cargo", "metadata", "--format-version", "1"], cwd=workspace, capture_output=True, text=True)
    if done.returncode != 0:
        die("cargo metadata failed:\n" + done.stderr)
    return json.loads(done.stdout)


# How a feature for tests must be named (section 15.8). A broken build, bad_...,
# removes a protection. The others change only what a test wants to see.
TEST_FEATURE = re.compile(r"(bad|shake)_[a-z0-9_]+")


def must_ship(args):
    """For --ship: nothing that is made for tests may be in the image.

    A feature can be on without --bad, if a Cargo.toml says so. So this asks
    cargo what it would switch on in each of our crates.
    """
    if args.bad:
        die(f"--ship refuses the test feature {args.bad}")
    for workspace in (ROOT, ROOT / "world"):
        meta = cargo_metadata(workspace)
        ours = {package["id"]: package["name"] for package in meta["packages"] if package["source"] is None}
        on = [f"{ours[node['id']]}/{feature}" for node in meta["resolve"]["nodes"] if node["id"] in ours
              for feature in node["features"] if TEST_FEATURE.match(feature)]
        if on:
            die(f"--ship refuses the test features that a Cargo.toml switches on: {', '.join(sorted(on))}")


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
        if not TEST_FEATURE.fullmatch(name):
            die(f"--bad takes the name of a cargo feature that starts with bad_ or shake_, not {name!r}")
        meta = cargo_metadata()
        members = set(meta["workspace_members"])
        self.crates = {p["id"]: p for p in meta["packages"] if p["id"] in members}
        self.id_of = {p["name"]: p["id"] for p in self.crates.values()}
        # Only what a crate needs to run, not what only its tests or its build script need.
        self.needs = {
            node["id"]: [d["pkg"] for d in node["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
            for node in meta["resolve"]["nodes"]
        }
        known = sorted({f for p in self.crates.values() for f in p["features"] if TEST_FEATURE.fullmatch(f)})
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


def build_boot_file(target_dir, parts_dir, bad, programs, also_shared=False, tests=None):
    """Builds everything up to the boot program. Returns the path of the .efi file.

    `programs` says which crate of floor/ goes into which place of the
    image: {"screen": "screen"}. For an image of the kernel's own tests,
    `tests` does the same for test programs: {"screen": "hello"}.
    """
    tests = tests or {}
    crates = sorted(set(programs.values()))
    bad.must_be_part_of(crates + ["kernel", "boot"])
    parts_dir.mkdir(parents=True, exist_ok=True)
    # Step 1: floor programs, and the test programs that stand in for floor programs.
    files = {}
    if programs:
        floor = cargo_build(target_dir / "floor", BARE, (SHARED if also_shared else []) + crates, bad, bare_flags("floor"))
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

OVMF_VARS = "/usr/share/OVMF/OVMF_VARS_4M.fd"         # section 15.3


def make_disk(target_dir, out, config, boot_file, worldsys=None):
    """Writes out/disk.img, and out/BOOTX64.EFI: the boot file with the world sizes in it.

    `config` is a file like those in images/ (contract, section 15.2). Its
    paths count from the root of the repository.
    """
    tool = cargo_build(target_dir / "host", None, ["image"], None) / "image"
    command = [str(tool), str(config), "--boot", str(boot_file), "--out", str(out)]
    if worldsys:
        command += ["--worldsys", str(worldsys)]
    if subprocess.run(command, cwd=ROOT).returncode != 0:
        die("the image tool could not make the disk")


# ---------------------------------------------------------------------------
# The commands
# ---------------------------------------------------------------------------

def target_dir_of(args):
    chosen = args.target_dir or os.environ.get("CARGO_TARGET_DIR") or str(ROOT / "target")
    return Path(chosen).resolve()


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
    """The slices with a world: world 0 with the world kernel and the files of a seed."""
    _, file, how = DISKS[args.command]
    if not (ROOT / file).is_file():
        die(f"{file} is not there: the files of world 0 come from there. Fetch them first: {how}")
    build_image(args, args.command, IMAGES[args.command], world_kernel="worldsys")


def command_test(args):
    # The pins of the places come from the keys of the test servers.
    if subprocess.run([sys.executable, str(ROOT / "bench" / "keys.py")]).returncode != 0:
        die("bench/keys.py could not make the keys of the test servers")
    command_world_slice(args)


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
    if world_kernel == "worldsys":
        folder = out / "world"
        command = [sys.executable, str(ROOT / "world" / "build.py"), "--only-worldsys", "--out", str(folder.relative_to(ROOT)),
                   "--target-dir", str(target_dir / "world")]
        if bad.of_world:
            command += ["--bad", bad.name]
            folder = folder.with_name(f"world-{bad.name}")          # world/build.py puts a broken file there
        if subprocess.run(command).returncode != 0:
            die("world/build.py could not build the world kernel")
        world_kernel, config = folder / "worldsys", ROOT / DISKS[name][0]
    else:
        config = parts / "disk.json"
        config.write_text(json.dumps(test_disk(parts, world_kernel, tests or {}), indent=1) + "\n")
    boot_file = build_boot_file(target_dir, parts, bad, programs, tests=tests)
    make_disk(target_dir, out, config, boot_file, world_kernel)
    shutil.copyfile(OVMF_VARS, out / "vars.fd")
    shown, size = out.relative_to(ROOT), (out / "disk.img").stat().st_size
    say(f"built {shown}/disk.img ({size // MIB} MB) and {shown}/vars.fd" + (f" with {bad.name} in {', '.join(sorted(bad.used_in))}" if bad.name else ""))


def test_disk(parts, world_kernel, tests):
    """The disk of an image that has no file in images/: without a world, or with a small one for a test."""
    if not world_kernel and "history" not in tests:
        return {"disk_mb": 96, "record_mb": 16, "worlds": [], "places": []}
    # A test program in the place of history puts world 0 in by itself.
    files = None
    if world_kernel:
        no_files = parts / "no-files"
        no_files.mkdir(exist_ok=True)
        files = str(no_files)
    return {"disk_mb": 512, "record_mb": 16, "worlds": [{"name": "test", "mb": 64, "files": files}], "places": []}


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

    for name in ("", "bad_", "strip", "bad_Strip", "bad_x;y", "bad_x --ship"):
        if TEST_FEATURE.fullmatch(name):
            die(f"selftest: {name!r} was taken as the name of a broken build")
    for name in ("bad_strip", "shake_spaces"):
        if not TEST_FEATURE.fullmatch(name):
            die(f"selftest: {name} was not taken as the name of a test feature")
    say(f"selftest passed: {len(cases)} program files, the names of broken builds")


def main():
    parser = argparse.ArgumentParser(description="The one official way to build Pilot OS.", epilog="See the top of this file for more.")
    commands = parser.add_subparsers(dest="command", required=True, metavar="check | first-light | world-slice | agent-slice | node-slice | dev-slice | test | full | npm | package | devtest | selftest")
    for name, run, text in (
        ("check", command_check, "compile every crate for its target"),
        ("first-light", command_first_light, "build out/first-light/disk.img and vars.fd"),
        ("world-slice", command_world_slice, "build out/world-slice/: BusyBox runs in world 0"),
        ("agent-slice", command_world_slice, "build out/agent-slice/: an MCP client works in world 0"),
        ("node-slice", command_world_slice, "build out/node-slice/: the same, with Node and npm"),
        ("dev-slice", command_world_slice, "build out/dev-slice/: the same, with bash, git, Python, curl, jq and make, too"),
        ("test", command_test, "build out/test/: two worlds and the places of the acceptance tests"),
        ("full", command_test, "build out/full/: two worlds and a small record area, for the test T24"),
        ("npm", command_test, "build out/npm/: Node, npm and the way to its registry, for the test T20"),
        ("package", command_test, "build out/package/: the disk of the folder that tools/package/make.py makes"),
        ("package-mirror", command_test, "build out/package-mirror/: the same with bench/mirror.py as the registry of npm"),
        ("devtest", command_devtest, "build out/devtest-NAME/ with test programs from kernel/testprogs"),
    ):
        one = commands.add_parser(name, help=text)
        if name == "devtest":
            one.add_argument("name", metavar="NAME", help="the image goes to out/devtest-NAME/")
            one.add_argument("programs", metavar="PLACE=PROGRAM", nargs="+", help="for example screen=hello port=ticker")
            one.add_argument("--world", metavar="FILE", help="world 0 begins with this world kernel and without files")
        one.add_argument("--bad", metavar="NAME", help="switch on the cargo feature NAME (bad_... or shake_...) in every crate that has it")
        one.add_argument("--ship", action="store_true", help="for an image that people get: refuse if any test feature is on")
        one.add_argument("--target-dir", metavar="DIR", help="where cargo keeps its files")
        one.set_defaults(run=run)
    commands.add_parser("selftest", help="check the checks of this tool").set_defaults(run=command_selftest)
    args = parser.parse_args()
    if getattr(args, "ship", False):
        must_ship(args)
    args.run(args)


if __name__ == "__main__":
    main()
