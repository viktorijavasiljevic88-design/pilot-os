#!/usr/bin/env python3
"""Counts our own lines of code, and refuses a part that is over its limit (contract, section 14.1).

    python3 tools/lines.py              a table: each part, its lines, its limit, what is free
    python3 tools/lines.py --files      also each file

A line counts if it is not empty and not only a comment. A file may end with one
module of tests, which does not count: a line `#[cfg(test)]` and the module
under it. Everything else in the folder `src` of a part counts, and a build
script, too. So that nothing can be hidden from the count, these are refused:
code behind the tests, a block comment, `include!`, a file that is not Rust,
and a folder that belongs to no part.

The limits are read from the contract, so they stand in one place only.

Exit code 0: every part is within its limit, and so is their sum. 1: something is not.
"""

import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CONTRACT = "docs/first-version.md"
# The parts by their names in the contract, and their folders.
FLOOR = {
    "boot": ["boot"],
    "kernel": ["kernel"],
    "history with histfmt": ["floor/history", "crates/histfmt"],
    "door": ["floor/door"],
    "screen": ["floor/screen"],
    "sender": ["floor/sender"],
    "abi with checks, rt and seal": ["crates/abi", "crates/checks", "crates/rt", "crates/seal"],
}
NOT_TRUSTED = {"net": ["floor/net"], "port": ["floor/port"]}
# Stand-ins of the first build slices. No image with an agent has them.
STAND_INS = ["floor/doorlist", "floor/tick"]


class Refused(Exception):
    """The project is not as the contract wants it."""


def limits():
    """The numbers of the contract: name of a part -> most lines, and the most of the whole floor."""
    text = (ROOT / CONTRACT).read_text()
    found = re.search(r"\*\*Most own lines\*\* \(not blank, not comment, not test\): (.+?)\. That is \*\*([\d,]+)\*\* for the trusted floor\..*?\) (net .+?)\. worldsys", text)
    if not found:
        raise Refused(f"{CONTRACT} has no sentence with the limits")
    number = lambda words: int(words.replace(",", ""))
    most = {name: number(count) for name, count in re.findall(r"([a-z][a-z ,]*?) ([\d,]*\d)(?:, |$)", f"{found[1]}, {found[3]}")}
    whole = number(found[2])
    if set(most) != {*FLOOR, *NOT_TRUSTED}:
        raise Refused(f"the parts of the contract are {', '.join(most)}")
    if sum(most[name] for name in FLOOR) != whole:
        raise Refused(f"the limits of the floor add up to {sum(most[name] for name in FLOOR):,}, not to {whole:,}")
    return most, whole


def own_lines(path):
    """How many lines of a file count."""
    count, tests = 0, None
    lines = path.read_text().splitlines()
    for number, line in enumerate(lines, 1):
        text = line.strip()
        if tests is None and text == "#[cfg(test)]":
            tests = number
            if number == len(lines) or not re.fullmatch(r"mod \w+ \{", lines[number]):
                raise Refused(f"{path}:{number}: only a module of tests may stand under #[cfg(test)]")
        elif tests is not None:
            # The formatter puts the end of the module, and only that, at the beginning of a line.
            if line.startswith("}") != (number == len(lines)):
                raise Refused(f"{path}:{number}: the module of tests must be the end of the file")
        elif text and not text.startswith("//"):
            if text.startswith("/*") or re.search(r"\binclude!", text):
                raise Refused(f"{path}:{number}: a block comment and include! could hide code from this count")
            count += 1
    return count


def count(folder):
    """The files of a part and their lines."""
    files = {}
    there = [path for path in sorted((ROOT / folder / "src").rglob("*")) if path.is_file()]
    script = ROOT / folder / "build.rs"
    for path in there + ([script] if script.is_file() else []):
        if path.suffix != ".rs":
            raise Refused(f"{path.relative_to(ROOT)} is not Rust, so it cannot be counted")
        files[str(path.relative_to(ROOT))] = own_lines(path)
    if not files:
        raise Refused(f"{folder} has no code")
    return files


def look(with_files):
    """Counts everything and prints the table. Gives what is wrong."""
    most, whole = limits()
    known = {folder for folders in [*FLOOR.values(), *NOT_TRUSTED.values(), STAND_INS] for folder in folders}
    there = {str(path.parent.relative_to(ROOT)) for top in ("crates", "floor") for path in (ROOT / top).glob("*/Cargo.toml")}
    if there - known:
        raise Refused(f"these folders belong to no part: {', '.join(sorted(there - known))}")
    wrong, total = [], 0
    print(f"{'part':30} {'lines':>7} {'most':>7} {'free':>6}")
    for parts in (FLOOR, NOT_TRUSTED):
        for name, folders in parts.items():
            files = {path: lines for folder in folders for path, lines in count(folder).items()}
            used = sum(files.values())
            print(f"{name:30} {used:7,} {most[name]:7,} {most[name] - used:6,}")
            if with_files:
                for path, lines in files.items():
                    print(f"    {path:42} {lines:6,}")
            if used > most[name]:
                wrong.append(f"{name} has {used:,} lines, {used - most[name]:,} more than its limit")
            total += used if parts is FLOOR else 0
        if parts is FLOOR:
            print(f"{'the trusted floor':30} {total:7,} {whole:7,} {whole - total:6,}")
    return wrong


def main():
    parser = argparse.ArgumentParser(description="Counts our own lines of code and compares them with the contract.")
    parser.add_argument("--files", action="store_true", help="also each file")
    try:
        wrong = look(parser.parse_args().files)
    except Refused as why:
        wrong = [str(why)]
    for one in wrong:
        print(f"lines.py: refused: {one}")
    if not wrong:
        print("lines.py: every part is within its limit")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
