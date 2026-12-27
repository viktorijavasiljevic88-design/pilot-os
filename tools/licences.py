#!/usr/bin/env python3
"""Lists everything that is not ours with its licence, and refuses what must not be there (contract, section 2).

    python3 tools/licences.py

**Libraries** (rules 2 and 6). They are asked from cargo for the target of each
program, so a library that is never compiled is not in the list. A library
that a crate of ours names must stand in the table of section 14.4, with this
version. Each library, also one that comes with another, must have a licence
of ALLOWED: none of them asks for anything but its text. There is one exception,
MPL-2.0 for `ucs2` in the boot program: its source must stay open, and it is.
The add-on for OpenShell is in no image and in no table. Of its libraries only
the licences are looked at, and only if they are on this computer.

**Seed files** (rule 5). Every file of a seed folder must fit an entry of
seed/LICENCES. A program under the GPL or LGPL must have its source named there.
A folder that is not on this computer is left out, and the list says so.

Exit code 0: nothing is refused. 1: something is.
"""

import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CONTRACT = "docs/first-version.md"
BARE, UEFI = "x86_64-unknown-none", "x86_64-unknown-uefi"
# Every program that can be in an image: its workspace, its name, its target.
PROGRAMS = [(".", "boot", UEFI)] + [(".", name, BARE) for name in ("kernel", "history", "door", "screen", "sender", "net", "port")] + [("world", "worldsys", BARE)]
BESIDE = ("openshell", "pilot-door", "x86_64-unknown-linux-gnu")
ALLOWED = {"MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "0BSD", "Zlib", "Unicode-3.0", "CDLA-Permissive-2.0"}
EXCEPTIONS = {("boot", "ucs2"): "MPL-2.0"}
SEEDS = ("busybox", "npm", "dev")
COPYLEFT = re.compile(r"\bL?GPL-")


def is_allowed(licence, more=()):
    """Reads an expression such as `(MIT OR Apache-2.0) AND Unicode-3.0`. An old `/` means OR."""
    words = re.findall(r"[()]|[^\s()]+", licence.replace("/", " OR "))
    if not words:
        return False

    def either(at):
        good, at = both(at)
        while at < len(words) and words[at] == "OR":
            other, at = both(at + 1)
            good = good or other
        return good, at

    def both(at):
        good, at = one(at)
        while at < len(words) and words[at] == "AND":
            other, at = one(at + 1)
            good = good and other
        return good, at

    def one(at):
        if at < len(words) and words[at] == "(":
            good, at = either(at + 1)
            if at >= len(words) or words[at] != ")":
                raise ValueError
            return good, at + 1
        if at >= len(words) or words[at] in ("AND", "OR", ")"):
            raise ValueError
        return words[at] in ALLOWED or words[at] in more, at + 1

    try:
        good, end = either(0)
    except ValueError:
        return False
    return good and end == len(words)       # also `X WITH an exception` ends here: nobody has allowed it


def table():
    """The libraries of section 14.4: name -> version."""
    text = (ROOT / CONTRACT).read_text()
    rows = re.search(r"^### 14\.4 Libraries\n(.*?)^\*\*", text, re.M | re.S)[1]
    return dict(re.findall(r"^\| ([a-z0-9_-]+)[^|]*\| (\d[^ |]*) \|", rows, re.M))


def is_there(workspace):
    """Are all libraries of this workspace on this computer?"""
    command = ["cargo", "tree", "--offline", "--quiet"]
    return subprocess.run(command, cwd=ROOT / workspace, capture_output=True).returncode == 0


def libraries(workspace, program, target):
    """What cargo compiles into a program: (depth, name, version, licence). Depth 0 is the program itself. No licence: ours."""
    command = ["cargo", "tree", "--offline", "-e", "normal", "--target", target, "-p", program, "--prefix", "depth", "--no-dedupe", "--format", " {p} | {l}"]
    done = subprocess.run(command, cwd=ROOT / workspace, capture_output=True, text=True)
    if done.returncode != 0:
        sys.exit(f"licences.py: cargo cannot list the libraries of {program}:\n{done.stderr}")
    for line in done.stdout.splitlines():
        depth, name, version, licence = re.fullmatch(r"(\d+) (\S+) v(\S+)(?: \([^|]*\))? \| ?(.*)", line).groups()
        yield int(depth), name, version, licence.strip()


def look_at_libraries():
    known, wrong, found = table(), [], {}
    programs = list(PROGRAMS)
    if is_there(BESIDE[0]):
        programs.append(BESIDE)
    else:
        print(f"the libraries of {BESIDE[1]} are not on this computer (cd {BESIDE[0]}; cargo fetch)")
    for workspace, program, target in programs:
        ours = []       # is the crate at each depth above one of ours?
        for depth, name, version, licence in libraries(workspace, program, target):
            is_ours = not licence
            if not is_ours and ours[depth - 1] and known.get(name) != version and program != BESIDE[1]:
                wrong.append(f"{program} uses {name} {version}, which is not in the table of section 14.4")
            ours[depth:] = [is_ours]
            if is_ours:
                continue
            found.setdefault((name, version, licence), set()).add(program)
            if not is_allowed(licence, (EXCEPTIONS.get((program, name)),)):
                wrong.append(f"{name} {version} in {program} stands under {licence}")
    print(f"{len(found)} libraries:")
    for (name, version, licence), programs in sorted(found.items()):
        print(f"  {name + ' ' + version:34} {licence:42} {', '.join(sorted(programs))}")
    return wrong


def rule(path):
    """The pattern of an entry: `**` stands for any text, `*` for any without `/`, `{a,b}` for one of these."""
    out, at = "", 0
    while at < len(path):
        if path.startswith("**", at):
            out, at = out + ".*", at + 2
        elif path[at] == "*":
            out, at = out + "[^/]*", at + 1
        elif path[at] == "{":
            end = path.index("}", at)
            out, at = out + "(?:" + "|".join(map(re.escape, path[at + 1:end].split(","))) + ")", end + 1
        else:
            out, at = out + re.escape(path[at]), at + 1
    return re.compile(out + r"\Z")


def look_at_seeds():
    wrong, entries = [], []
    for number, line in enumerate((ROOT / "seed/LICENCES").read_text().splitlines(), 1):
        if line.strip() and not line.startswith("#"):
            parts = line.split(" | ")
            if len(parts) != 4:
                wrong.append(f"seed/LICENCES:{number} has {len(parts)} fields, not 4")
                continue
            path, _, licence, source = parts
            entries.append((rule(path), licence))
            if COPYLEFT.search(licence) and source.strip() in ("", "-"):
                wrong.append(f"seed/LICENCES:{number}: {path} stands under {licence[:60]}, and no source is named")
    for seed in SEEDS:
        top = ROOT / "seed" / seed
        if not top.is_dir():
            print(f"seed/{seed} is not on this computer")
            continue
        count, strange = 0, []
        for folder, folders, files in os.walk(top):
            # A link to a folder is a file of the seed, too.
            for name in files + [name for name in folders if os.path.islink(os.path.join(folder, name))]:
                path = os.path.relpath(os.path.join(folder, name), ROOT / "seed")
                count += 1
                if not any(fits.match(path) for fits, _ in entries):
                    strange.append(path)
        print(f"seed/{seed}: {count:,} files and links, {len(strange)} that no entry of seed/LICENCES names")
        wrong += [f"seed/LICENCES does not name {path}" for path in sorted(strange)[:20]]
    return wrong


def main():
    wrong = look_at_libraries() + look_at_seeds()
    for one in wrong:
        print(f"licences.py: refused: {one}")
    if not wrong:
        print("licences.py: nothing is refused")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
