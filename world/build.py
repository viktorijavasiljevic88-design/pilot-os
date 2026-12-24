#!/usr/bin/env python3
"""Builds the Linux layer: the world kernel (worldsys) and its workbench (worldhost).

    python3 world/build.py
        out/world/worldsys     the world kernel, for the bare target, linked at 0x40100000
        out/world/probe        a tiny world kernel that tests the workbench itself
        out/world/worldhost    the workbench, a program for this computer

    python3 world/build.py --bad bad_cow
        The same with one protection removed (contract, section 15.8). The
        result goes to out/world-bad_cow/, so a broken file never lies where
        a good one is expected.

    Options:
      --bad NAME         switch on the cargo feature NAME (bad_...) of worldsys
      --out DIR          where the files go, from the root of the repository
                         (default out/world). With --bad NAME: DIR-NAME.
                         Builders who work at the same time each use their own,
                         for example out/world-mem, and test with
                         `test.py --out out/world-mem`.
      --target-dir DIR   where cargo keeps its files (default: CARGO_TARGET_DIR, else target/world)
      --only-worldsys    do not build worldhost and the probe

The world kernel is built with the compile settings of the contract, section
14.4: relocation-model=static, the shared linker script crates/rt/link.ld,
BASE = 0x40100000, code-model=small. After the build this tool checks the
file: linked at a fixed address, starts at its BASE, no part writable and
runnable at once, entry inside code.
"""

import argparse
import os
import re
import shutil
import struct
import subprocess
import sys
from pathlib import Path

WORLD = Path(__file__).resolve().parent
ROOT = WORLD.parent

BARE = "x86_64-unknown-none"
BASE = 0x4010_0000
# The world kernel must stay below the end of the smallest world we make (64 MB).
BELOW = 0x4000_0000 + 64 * 1024 * 1024

# Passed to every crate for the bare target, as tools/build.py does (14.4).
SOFT = [
    "--cfg", 'aes_backend="soft"',
    "--cfg", 'polyval_backend="soft"',
    "--cfg", 'sha2_backend="soft"',
    "--cfg", 'chacha20_backend="soft"',
    "--cfg", 'poly1305_backend="soft"',
    "--cfg", 'curve25519_dalek_backend="serial"',
    "--cfg", 'getrandom_backend="custom"',
]
# Cargo runs the linker in the folder of the workspace, which is world/.
LINKER_SCRIPT = "../crates/rt/link.ld"
BARE_FLAGS = SOFT + [
    "-C", "relocation-model=static",
    "-C", f"link-arg=-T{LINKER_SCRIPT}",
    "-C", f"link-arg=--defsym=BASE={BASE:#x}",
    "-C", "code-model=small",
]

BAD_NAME = re.compile(r"bad_[a-z0-9_]+")


def die(message):
    sys.exit(f"build.py: {message}")


def say(message):
    print(f"build.py: {message}", flush=True)


def mind_dev_null():
    """Cargo starts the compiler with /dev/null as its input. On the machine
    where this was written /dev/null had become a plain file that keeps what
    is written to it, and cargo then fails in odd ways (see
    docs/build-notes/foundation.md). Emptying it is what `> /dev/null` does."""
    if os.path.isfile("/dev/null"):
        if not mind_dev_null.said:
            mind_dev_null.said = True
            say("WARNING: /dev/null on this machine is a plain file, not the null device. This build empties it before each cargo run.")
        with open("/dev/null", "w"):
            pass


mind_dev_null.said = False


def known_bad_features():
    text = (WORLD / "worldsys" / "Cargo.toml").read_text()
    return sorted(set(re.findall(r"^(bad_[a-z0-9_]+)\s*=", text, re.M)))


def cargo(target_dir, arguments, flags, bad=None):
    mind_dev_null()
    environment = dict(os.environ)
    # The build must not depend on settings of the caller's shell.
    for name in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_BUILD_RUSTFLAGS"):
        environment.pop(name, None)
    environment["CARGO_TARGET_DIR"] = str(target_dir)
    # Libraries carry the path of their source in panic texts. Without this
    # the folder name of the person who builds would be inside the file.
    cargo_home = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")
    flags = flags + [f"--remap-path-prefix={cargo_home}=/cargo", f"--remap-path-prefix={ROOT}=/pilot-os"]
    environment["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    environment["PILOT_BAD"] = bad or ""
    say("cargo " + " ".join(arguments) + (f"   [{bad}]" if bad else ""))
    if subprocess.run(["cargo"] + arguments, cwd=WORLD, env=environment).returncode != 0:
        die("cargo could not build: " + " ".join(arguments))


def elf_problems(data, base, below):
    """What is wrong with the file of a bare program. An empty list if nothing is."""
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
        if p_type == 1 and memsz > 0:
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


def keep(source, to):
    """Copies a file, but leaves an equal copy alone."""
    data = source.read_bytes()
    if not to.exists() or to.read_bytes() != data:
        to.parent.mkdir(parents=True, exist_ok=True)
        tmp = to.with_name(to.name + ".new")
        tmp.write_bytes(data)
        shutil.copymode(source, tmp)
        os.replace(tmp, to)
    return data


def main():
    parser = argparse.ArgumentParser(description="Builds worldsys and worldhost.")
    parser.add_argument("--bad", metavar="NAME", help="switch on the cargo feature NAME (bad_...) of worldsys")
    parser.add_argument("--out", metavar="DIR", default="out/world", help="where the files go, from the root of the repository")
    parser.add_argument("--target-dir", metavar="DIR", help="where cargo keeps its files")
    parser.add_argument("--only-worldsys", action="store_true", help="do not build worldhost and the probe")
    args = parser.parse_args()

    if args.bad is not None:
        if not BAD_NAME.fullmatch(args.bad):
            die(f"--bad takes the name of a cargo feature that starts with bad_, not {args.bad!r}")
        known = known_bad_features()
        if args.bad not in known:
            die(f"worldsys has no feature {args.bad}. Known: {', '.join(known) or 'none'}")
    target_dir = Path(args.target_dir or os.environ.get("CARGO_TARGET_DIR") or ROOT / "target" / "world").resolve()
    out = (ROOT / args.out).resolve()
    if ROOT / "out" not in out.parents:
        die("--out must be a folder below out/")
    if args.bad is not None:
        out = out.with_name(f"{out.name}-{args.bad}")

    # The world kernel, and the probe, for the bare target.
    bare_dir = target_dir / ("bare" if args.bad is None else f"bare-{args.bad}")
    bins = ["--bin", "worldsys"] + ([] if args.only_worldsys else ["--bin", "probe"])
    features = ["--features", args.bad] if args.bad else []
    cargo(bare_dir, ["build", "--release", "--target", BARE, "-p", "worldsys"] + bins + features, BARE_FLAGS, args.bad)
    for name in ["worldsys"] + ([] if args.only_worldsys else ["probe"]):
        built = bare_dir / BARE / "release" / name
        problems = elf_problems(built.read_bytes(), BASE, BELOW)
        if problems:
            die(f"{built} is not a good world kernel file: " + "; ".join(problems))
        data = keep(built, out / name)
        say(f"{(out / name).relative_to(ROOT)}: {len(data):,} bytes")

    # The workbench, for this computer.
    if not args.only_worldsys:
        cargo(target_dir / "host", ["build", "--release", "-p", "worldhost"], [])
        data = keep(target_dir / "host" / "release" / "worldhost", out / "worldhost")
        say(f"{(out / 'worldhost').relative_to(ROOT)}: {len(data):,} bytes")
    if args.bad:
        say(f"this is a BROKEN build ({args.bad}): one protection is removed on purpose")


if __name__ == "__main__":
    main()
