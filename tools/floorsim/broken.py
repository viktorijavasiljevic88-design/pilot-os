#!/usr/bin/env python3
"""Shows that the simulation of the disk is worth something (contract, section
15.8). It builds the library without one of its protections at a time, and
floorsim must find a fault at the check that belongs to that protection. The
normal build must have no fault.

    python3 tools/floorsim/broken.py              all of them
    python3 tools/floorsim/broken.py bad_sum      only these
"""

import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

CUTS = ["cuts", "--runs", "400", "--seed", "1"]
DAMAGE = ["damage", "--runs", "20", "--seed", "1"]

# Feature of histfmt, its test in section 16, the command, the checks that may find it.
BUILDS = [
    ("bad_flush1", "T10", CUTS, ["memory"]),
    ("bad_flush2", "T10", CUTS, ["records", "opens"]),
    ("bad_early_free", "T10", CUTS, ["memory"]),
    ("bad_sum", "T09", DAMAGE, ["damage a"]),
    ("bad_middle", "T09", DAMAGE, ["damage b"]),
    ("bad_starts", "T09", DAMAGE, ["damage c"]),
    ("bad_newer", "T09", DAMAGE, ["damage e"]),
    ("bad_room", "T24", CUTS, ["works"]),
    ("bad_share", "T24", CUTS, ["share"]),
    ("bad_code", "T01", CUTS, ["code"]),
]


def features():
    """The features that histfmt has: none may be forgotten here."""
    with open(os.path.join(ROOT, "crates/histfmt/Cargo.toml")) as file:
        return re.findall(r"^(bad_\w+) =", file.read(), re.M)


def build(feature):
    """Builds floorsim in a target folder of its own. Gives the path of the program."""
    target = os.path.join(os.environ.get("CARGO_TARGET_DIR", os.path.join(ROOT, "target")), "broken")
    command = ["cargo", "build", "--release", "--locked", "--quiet", "-p", "floorsim"]
    if feature:
        command += ["--features", "histfmt/" + feature]
    subprocess.run(command, cwd=ROOT, env=dict(os.environ, CARGO_TARGET_DIR=target), check=True)
    return os.path.join(target, "release/floorsim")


def run(program, arguments):
    """Gives the number of runs with a fault for each check."""
    done = subprocess.run([program] + arguments, capture_output=True, text=True)
    found = {check: int(n) for check, n in re.findall(r"^  at check `(.+)`: (\d+)$", done.stdout, re.M)}
    if "FAULT at check `panic`" in done.stdout:
        found["panic"] = 1
    end = re.search(r"^\d+ runs from seed \d+: (\d+) with a fault", done.stdout, re.M)
    if not found and (done.returncode != 0 or not end or end.group(1) != "0"):
        sys.exit(f"floorsim {' '.join(arguments)} did not finish:\n{done.stdout}{done.stderr}")
    return found


def main():
    known = [feature for feature, *_ in BUILDS]
    if sorted(known) != sorted(features()):
        sys.exit("this list and the features in crates/histfmt/Cargo.toml are not the same")
    wanted = sys.argv[1:] or known
    if not set(wanted) <= set(known):
        sys.exit(__doc__)
    good = True
    for feature, test, command, checks in BUILDS:
        if feature not in wanted:
            continue
        found = run(build(feature), command)
        seen = any(check in found for check in checks)
        good &= seen
        text = ", ".join(f"{n} runs at check `{check}`" for check, n in found.items()) or "nothing"
        print(f"{'ok ' if seen else 'BAD'} {feature:<15} {test}  {command[0]:<7}{text}", flush=True)
    program = build(None)
    for command in (CUTS, DAMAGE):
        found = run(program, command)
        good &= not found
        print(f"{'BAD' if found else 'ok '} {'the normal build':<20}  {command[0]:<7}{found or 'no fault'}", flush=True)
    sys.exit(0 if good else 1)


if __name__ == "__main__":
    main()
