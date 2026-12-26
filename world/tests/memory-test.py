#!/usr/bin/env python3
"""Tests of the memory of Linux programs in a world (mem.rs and exec.rs of worldsys).

    python3 world/tests/memory-test.py            all cases
    python3 world/tests/memory-test.py same oom   only the cases whose name starts like this

    Options:
      --out DIR   the build to test, from the root of the repository (default out/world)
      --seed N    the seed of the random choices (default: from the clock; it is printed)
      --keep      keep the scratch folder and say where it is
      -v          print what worldhost prints

Before: python3 world/build.py, and python3 seed/fetch.py. Needs gcc.

It builds the small C programs of world/tests/memory/ and puts them into a
test seed: a private copy of seed/busybox with the programs in /root/mem and,
for the program that needs shared libraries, the loader and the C library of
this machine. Nothing of that goes into git: it all lies in a scratch folder
below out/, which is removed at the end.

The cases:
  same-*     a program runs on real Linux (in a private copy of the test seed)
             and in a world. Output and exit code must be equal.
  shake-*    the same in a world whose kernel empties all spaces at every tenth
             return from ENTER (--shake-spaces). The output must be that of Linux.
  back-*     the same with a put-back at a random kernel call. The command goes on
             as a job, and its output file must hold the output of Linux.
  world-*    facts that hold only in a world, compared with the text that this
             file expects: the start values of 8.5, and what happens when the
             world is full.

The tool starts worldhost, keeps its process id, and stops only that process.
"""

import argparse
import importlib.util
import json
import os
import random
import shutil
import stat
import subprocess
import sys
import tempfile
import time
from pathlib import Path

TESTS = Path(__file__).resolve().parent
ROOT = TESTS.parent.parent
SOURCES = TESTS / "memory"

# (file, how gcc builds it)
PROGRAMS = [
    ("memtest", ["-static"]),
    ("memhog", ["-static"]),
    ("dyntest", []),
    ("dyntest-fixed", ["-no-pie"]),
]
# What the program with shared libraries needs, as this machine has it.
LOADER = "/lib64/ld-linux-x86-64.so.2"
LIBRARIES = ["/lib/x86_64-linux-gnu/libc.so.6", "/lib/x86_64-linux-gnu/libm.so.6"]

MEMTEST = "/root/mem/memtest"


def die(message):
    sys.exit(f"memory-test.py: {message}")


def say(message):
    print(message, flush=True)


def fetch_tool():
    """seed/fetch.py as a module: it knows how to run a command on real Linux in a private root."""
    sys.dont_write_bytecode = True
    spec = importlib.util.spec_from_file_location("seed_fetch", ROOT / "seed" / "fetch.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class Setup:
    def __init__(self, args):
        self.out = (ROOT / args.out).resolve() if args.out else ROOT / "out" / "world"
        self.worldhost = self.out / "worldhost"
        self.worldsys = self.out / "worldsys"
        self.verbose = args.verbose
        self.seed = args.seed if args.seed is not None else int(time.time() * 1000) % 1_000_000
        for path in (self.worldhost, self.worldsys):
            if not path.is_file():
                die(f"{path} is missing: run python3 world/build.py first")
        if shutil.which("gcc") is None:
            die("gcc is missing: the test programs are C programs")
        self.fetch = fetch_tool()
        wrong = self.fetch.check()
        if wrong:
            die("seed/busybox is not complete (" + wrong[0] + "): run python3 seed/fetch.py first")
        tmp = ROOT / "out" / "world" / "tmp"
        tmp.mkdir(parents=True, exist_ok=True)
        self.scratch = Path(tempfile.mkdtemp(prefix="memory-", dir=tmp))
        self.counter = 0
        self.seed_folder = self.scratch / "seed"
        self.linux = {}

    def new_name(self, what):
        self.counter += 1
        return self.scratch / f"{self.counter:03d}-{what}"

    def build(self):
        """Builds the C programs and the test seed."""
        programs = self.scratch / "programs"
        programs.mkdir()
        for name, how in PROGRAMS:
            source = SOURCES / (name.split("-")[0] + ".c")
            command = ["gcc", "-O1", "-Wall", "-Wextra"] + how + ["-o", str(programs / name), str(source), "-lm"]
            done = subprocess.run(command, capture_output=True, text=True)
            if done.returncode != 0 or done.stderr.strip():
                die(f"gcc could not build {source.name} cleanly:\n{done.stderr}")
        shutil.copytree(ROOT / "seed" / "busybox", self.seed_folder, symlinks=True)
        inside = self.seed_folder / "root" / "mem"
        inside.mkdir()
        for name, _ in PROGRAMS:
            shutil.copy2(programs / name, inside / name)
        for path in [LOADER] + LIBRARIES:
            if not os.path.exists(path):
                die(f"{path} is missing on this machine: the program with shared libraries cannot be tested")
            to = self.seed_folder / path.lstrip("/")
            to.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(os.path.realpath(path), to)
            os.chmod(to, 0o755)

    def on_linux(self, command):
        """(exit code, output) of a shell command on real Linux, in a private copy of the test seed."""
        if command not in self.linux:
            tree = str(self.new_name("linux"))
            shutil.copytree(self.seed_folder, tree, symlinks=True)
            for name, major, minor in self.fetch.DEVICES:
                os.mknod(os.path.join(tree, "dev", name), stat.S_IFCHR | 0o666, os.makedev(major, minor))
                os.chmod(os.path.join(tree, "dev", name), 0o666)
            self.linux[command] = self.fetch.run_in_private_root(tree, ["/bin/sh", "-c", command])
            shutil.rmtree(tree, ignore_errors=True)
        return self.linux[command]

    def in_world(self, what, arguments, limit=90, mb=None):
        """Runs worldhost with the test seed. Gives (exit code of worldhost, events of its report, its stderr)."""
        report = self.new_name(what + ".json")
        command = [str(self.worldhost), "--worldsys", str(self.worldsys), "--limit", str(limit), "--report", str(report)]
        if mb:
            command += ["--mb", str(mb)]
        command += [str(self.seed_folder)] + arguments
        process = subprocess.Popen(command, cwd=ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        try:
            _, stderr = process.communicate(b"", timeout=limit + 15)
        except subprocess.TimeoutExpired:
            process.kill()  # the process we started, by its process id
            _, stderr = process.communicate()
            stderr += b"\nmemory-test.py: worldhost did not end in time and was killed\n"
        events = []
        if report.is_file():
            for line in report.read_text().splitlines():
                try:
                    events.append(json.loads(line))
                except ValueError:
                    pass
        if self.verbose:
            sys.stderr.write(f"--- {what}: {' '.join(command)}\n{stderr.decode(errors='replace')}")
        return process.returncode, events, stderr


def done_of(events, step):
    """The DONE of a step: None, or a dict with ok, exit, job, len and text (bytes)."""
    for e in events:
        if e["event"] == "done" and e.get("step") == step:
            return dict(e, text=bytes.fromhex(e["text_hex"]))
    return None


def why(code, events, stderr):
    end = next((e for e in events if e["event"] == "end"), None)
    reason = end["why"] if end and end["why"] else f"worldhost ended with {code}"
    tail = [line for line in stderr.decode(errors="replace").splitlines() if line.startswith("world: ")][-3:]
    return reason + ("" if not tail else " | " + " | ".join(tail))


def short(text, most=300):
    shown = text.decode(errors="replace").replace("\n", "\\n")
    return repr(shown if len(shown) <= most else shown[:most] + "...")


def first_difference(a, b):
    a, b = a.decode(errors="replace").splitlines(), b.decode(errors="replace").splitlines()
    for x, y in zip(a, b):
        if x != y:
            return f"Linux: {x!r}  world: {y!r}"
    return f"Linux has {len(a)} lines, the world {len(b)}: {(a + b)[min(len(a), len(b))]!r}"


def compare(linux, done, note=""):
    l_code, l_out = linux
    if done["ok"] != 1 or done["job"] != 0:
        return False, f"the step did not end: ok {done['ok']}, job {done['job']}"
    if done["len"] > len(done["text"]):
        return False, "the output is longer than a DONE carries: make the program print less"
    if done["text"] != l_out:
        return False, "the output differs. " + first_difference(l_out, done["text"])
    if done["exit"] != l_code:
        return False, f"the exit code differs. Linux: {l_code}  world: {done['exit']}"
    return True, f"exit code {l_code}, {len(l_out)} bytes, the same as on Linux{note}"


# The programs that must behave the same on Linux and in a world: name, command, text that must be in the output.
SAME = [
    ("memtest", MEMTEST, b"memtest: all checks passed\n"),
    ("dyntest", "/root/mem/dyntest; echo code $?; /root/mem/dyntest two words; echo code $?", b"the cosine of 0 from a library loaded later: 1.0\ncode 0\n"),
    ("dyntest-fixed", "/root/mem/dyntest-fixed; echo code $?", b"sorted: c world loader shared library\n"),
]


def linux_of(setup, name, command, must_hold):
    code, output = setup.on_linux(command)
    if must_hold not in output:
        return None, f"the program does not pass on Linux itself: exit code {code}, {short(output)}"
    return (code, output), ""


def case_same(setup, name, command, must_hold, extra=(), note=""):
    linux, problem = linux_of(setup, name, command, must_hold)
    if linux is None:
        return False, problem
    code, events, stderr = setup.in_world(name, list(extra) + ["--run", command])
    done = done_of(events, 1)
    if done is None:
        return False, "no answer from the world: " + why(code, events, stderr)
    return compare(linux, done, note)


def case_shake(setup, name, command, must_hold):
    passed, detail = case_same(setup, "shake-" + name, command, must_hold, extra=["--shake-spaces"])
    return passed, detail


def case_back(setup, name, command, must_hold, runs):
    """A put-back at a random kernel call; the command goes on as a job (8.2)."""
    linux, problem = linux_of(setup, name, command, must_hold)
    if linux is None:
        return False, problem
    code, events, stderr = setup.in_world("count-" + name, ["--run", command])
    end = next((e for e in events if e["event"] == "end"), None)
    taken = next((e for e in events if e["event"] == "taken"), None)
    if done_of(events, 1) is None or end is None or taken is None:
        return False, "no answer from the world: " + why(code, events, stderr)
    first, last = taken["calls"] + 1, end["calls"]
    for n in range(runs):
        at = first + setup.rng.randrange(max(1, (last - first) * 9 // 10))
        after = setup.rng.randrange(1, 3000)
        jump = setup.rng.choice([0, 1000, 86_400_000])
        arguments = ["--moment-at", str(at), "--back-after", str(after), "--jump-ms", str(jump),
                     "--run", command, "--job", "1,60", "--read", "/var/pilot/out/1,0,8000"]
        code, events, stderr = setup.in_world(f"back-{name}-{n}", arguments)
        said = f"moment at call {at}, back {after} calls later"
        job, read = done_of(events, 2), done_of(events, 3)
        if not any(e["event"] == "back" for e in events):
            # The command ended before the put-back came: then it is a plain run.
            job, read = done_of(events, 1), done_of(events, 3) or done_of(events, 2)
        if job is None or read is None:
            return False, f"{said}: no answer from the world: " + why(code, events, stderr)
        if job["exit"] != linux[0] or read["text"] != linux[1]:
            return False, f"{said}: exit code {job['exit']} (Linux: {linux[0]}). " + first_difference(linux[1], read["text"])
    return True, f"{runs} put-backs at random kernel calls; each time the output file is that of Linux"


def case_world_start(setup):
    """The start values of 8.5 that differ from Linux on purpose, and where things lie."""
    code, events, stderr = setup.in_world("world-start", ["--run", MEMTEST + " world; " + MEMTEST + " world"])
    done = done_of(events, 1)
    if done is None:
        return False, "no answer from the world: " + why(code, events, stderr)
    lines = done["text"].decode(errors="replace").splitlines()
    expected = [
        "  no vdso page: yes",
        "  AT_HWCAP2: 0",
        "  AT_MINSIGSTKSZ and the rseq values left out: yes",
        "  memory without an address starts at 0x7ffff7ffe000",
        "  the stack lies below 0x7ffffffff000",
    ]
    half = len(lines) // 2
    if lines[:5] != expected or not lines[5].startswith("  the heap starts at 0x"):
        return False, "the world says: " + short(done["text"])
    if lines[:half] != lines[half:half * 2]:
        return False, "two runs of the same program have other addresses: " + short(done["text"])
    return True, "no vdso page, AT_HWCAP2 0, nothing of rseq; every run has the same addresses"


def case_world_full(setup):
    """8.5: the process that holds the most pages ends with signal 9; one line in /var/pilot/oom; the rest goes on."""
    command = "/root/mem/memhog 0; echo code $?; wc -l < /var/pilot/oom; " \
              "grep -c 'memhog) held .* pages, the most, and was ended with signal 9' /var/pilot/oom; echo still here"
    code, events, stderr = setup.in_world("world-full", ["--run", command])
    done = done_of(events, 1)
    if done is None:
        return False, "no answer from the world: " + why(code, events, stderr)
    lines = [line for line in done["text"].decode(errors="replace").splitlines() if line != "Killed"]
    if lines != ["code 137", "1", "1", "still here"] or done["exit"] != 0:
        return False, f"exit code {done['exit']}, the world says: " + short(done["text"])
    return True, "a program that takes all memory ends with signal 9; one line in /var/pilot/oom; the shell goes on"


def case_world_biggest(setup):
    """The one that ends is the one with the most pages, not the one that asked last."""
    # The big one first gets all it wants (however long that takes), then the small one asks.
    command = "/root/mem/memhog 36 hold > big & while ! grep has big; do sleep 0.1; done; " \
              "/root/mem/memhog 24; echo small $?; wait $!; echo big $?; wc -l < /var/pilot/oom"
    code, events, stderr = setup.in_world("world-biggest", ["--run", command])
    done = done_of(events, 1)
    if done is None:
        return False, "no answer from the world: " + why(code, events, stderr)
    lines = [line for line in done["text"].decode(errors="replace").splitlines() if line != "Killed"]
    if lines != ["memhog: has 36 MB", "memhog: has 24 MB", "small 0", "big 137", "1"]:
        return False, "the world says: " + short(done["text"])
    return True, "of two programs the one with 36 MB ends when the one with 24 MB finds no page; the smaller one finishes"


def case_world_reserve(setup):
    """Node reserves 537 MB without rights in a world that may have 64 MB (8.5). Here: a world of 16 MB."""
    code, events, stderr = setup.in_world("world-small", ["--run", MEMTEST + " reserve run fixed far"], mb=16)
    done = done_of(events, 1)
    if done is None:
        return False, "no answer from the world: " + why(code, events, stderr)
    if done["exit"] != 0 or not done["text"].endswith(b"memtest: all checks passed\n"):
        return False, f"exit code {done['exit']}, the world says: " + short(done["text"])
    return True, "in a world of 16 MB: 537 MB reserved, 8 GB and 64 GB promised, the touched pages used"


def cases(setup):
    found = []
    for name, command, must_hold in SAME:
        found.append(("same-" + name, lambda n=name, c=command, m=must_hold: case_same(setup, n, c, m)))
    found.append(("shake-memtest", lambda: case_shake(setup, "memtest", MEMTEST, SAME[0][2])))
    found.append(("shake-dyntest", lambda: case_shake(setup, "dyntest", SAME[1][1], SAME[1][2])))
    found.append(("back-memtest", lambda: case_back(setup, "memtest", MEMTEST, SAME[0][2], 8)))
    found.append(("back-dyntest", lambda: case_back(setup, "dyntest", SAME[1][1], SAME[1][2], 4)))
    found.append(("world-start", lambda: case_world_start(setup)))
    found.append(("world-reserve", lambda: case_world_reserve(setup)))
    found.append(("world-full", lambda: case_world_full(setup)))
    found.append(("world-biggest", lambda: case_world_biggest(setup)))
    return found


def main():
    parser = argparse.ArgumentParser(description="Tests of the memory of Linux programs in a world.")
    parser.add_argument("parts", nargs="*", help="only the cases whose name starts with one of these")
    parser.add_argument("--out", metavar="DIR", help="the build to test, from the root of the repository (default out/world)")
    parser.add_argument("--seed", type=int, help="the seed of the random choices")
    parser.add_argument("--keep", action="store_true", help="keep the scratch folder")
    parser.add_argument("-v", "--verbose", action="store_true", help="print what worldhost prints")
    args = parser.parse_args()
    setup = Setup(args)
    setup.rng = random.Random(setup.seed)
    failed = 0
    try:
        setup.build()
        todo = [c for c in cases(setup) if not args.parts or any(c[0].startswith(p) for p in args.parts)]
        if not todo:
            die("no case has such a name")
        for name, run in todo:
            started = time.monotonic()
            passed, detail = run()
            failed += not passed
            say(f"memory {name:16} {'PASS' if passed else 'FAIL'}  {detail}   [{time.monotonic() - started:.1f} s]")
        say(f"memory: {len(todo) - failed} of {len(todo)} cases passed (seed {setup.seed})")
    finally:
        if args.keep:
            say(f"memory-test.py: the scratch folder is {setup.scratch}")
        else:
            shutil.rmtree(setup.scratch, ignore_errors=True)
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
