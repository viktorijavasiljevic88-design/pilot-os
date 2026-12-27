#!/usr/bin/env python3
"""Tests of processes, threads, signals, futex, files and time in the world
kernel, with small C programs of our own (world/tests/process/*.c). And, with
--dev, of the programs that an agent uses every day: bash, git, Python, curl, ...,
with scripts of our own (world/tests/dev/*.sh).

    python3 world/tests/process.py                 every program: on Linux and in a world
    python3 world/tests/process.py threads kill    only these
    python3 world/tests/process.py --back 5        also with 5 put-backs at random kernel calls each
    python3 world/tests/process.py --shake         also once with --shake-spaces
    python3 world/tests/process.py --all           plain, 5 put-backs each, and shaken
    python3 world/tests/process.py --dev --all     the same for bash, git, Python, and curl, jq and make
    python3 world/tests/process.py --dev --write   keep what Linux gives in world/tests/dev/NAME.txt.
                                                   Test W04 (bench) compares our own kernel with it

    Options:
      --out DIR     the build to test (default out/world), as for world/test.py
      --seed N      the seed of the random choices (it is printed)
      --keep        keep the scratch folder and say where it is
      -v            print what worldhost prints

Before: python3 world/build.py, and python3 seed/fetch.py. Needs gcc with the
static C library, and the right to chroot (root). --dev needs python3
seed/fetch_npm.py and python3 seed/fetch_dev.py, and no gcc; its worlds have
1 GB and the files of seed/dev.

Each program is built here as a static Linux program and is never put under
git. It runs twice: on real Linux in a private copy of the seed folder, and in
a fresh world of 64 MB whose seed is the same folder. Output and exit code
must be equal. With put-backs, a moment is taken at a random kernel call, the
world goes on for a while and is then put back to the moment, half of the
times on another day and half of the times on the other wire. The command
goes on as a job (contract, 8.2). The job must end with the same exit code,
and its output file must hold the same bytes as on Linux.

The programs print no numbers that differ from run to run (no process
numbers, no times): they print whether a value is right.
"""

import argparse
import difflib
import importlib.util
import os
import random
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
WORLD = HERE.parent
ROOT = WORLD.parent
SOURCES = HERE / "process"
DEV_SOURCES = HERE / "dev"
DEV_SEED = ROOT / "seed" / "dev"

# How far the kernel's clock may jump at a put-back, in ms, for each program.
# `times` reads the date twice and compares: a day between the two readings
# is a difference that Linux would show too, so its put-backs keep the date.
JUMPS = {"times": [0, 0, -50]}
JUMPS_USUAL = [0, 0, 1000, 86_400_000, -50]


def say(message):
    print(message, flush=True)


def die(message):
    sys.exit(f"process.py: {message}")


def lines_that_differ(linux, world, most=60):
    """What Linux (-) and the world (+) printed differently, with one line around it."""
    lines = [text.decode(errors="replace").splitlines() for text in (linux, world)]
    found = list(difflib.unified_diff(*lines, "Linux", "world", lineterm="", n=1))
    more = [f"... and {len(found) - most} lines more"] if len(found) > most else []
    return "\n    ".join([""] + found[:most] + more)


def test_tool():
    """world/test.py as a module: it knows how to run worldhost and to read its report."""
    sys.dont_write_bytecode = True
    spec = importlib.util.spec_from_file_location("world_test", WORLD / "test.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def build(names, to):
    """Builds each program as a static Linux program into the folder `to`."""
    if shutil.which("gcc") is None:
        die("gcc is not there; the test programs cannot be built")
    to.mkdir(parents=True, exist_ok=True)
    for name in names:
        source = SOURCES / f"{name}.c"
        made = subprocess.run(["gcc", "-O1", "-static", "-o", str(to / name), str(source), "-lpthread"],
                              stdin=subprocess.PIPE, capture_output=True, text=True)
        if made.returncode != 0:
            die(f"gcc could not build {source.name}:\n{made.stderr}")


def copy_scripts(names, to):
    to.mkdir(parents=True, exist_ok=True)
    for name in names:
        shutil.copy2(DEV_SOURCES / f"{name}.sh", to / name)


def add_programs(tree, programs, names):
    """Puts the built programs into a seed folder, as /root/t/NAME."""
    folder = Path(tree) / "root" / "t"
    folder.mkdir(parents=True, exist_ok=True)
    for name in names:
        shutil.copy2(programs / name, folder / name)
        (folder / name).chmod(0o755)


def main():
    parser = argparse.ArgumentParser(description="Processes, threads, signals, futex and time: C programs on Linux and in a world.")
    parser.add_argument("names", nargs="*", help="programs to run (default: all)")
    parser.add_argument("--back", type=int, default=0, metavar="N", help="also N runs with a put-back at a random kernel call")
    parser.add_argument("--shake", action="store_true", help="also one run with --shake-spaces")
    parser.add_argument("--all", action="store_true", help="plain, 5 put-backs and shaken")
    parser.add_argument("--dev", action="store_true", help="bash, git, Python, curl, jq and make instead of the C programs")
    parser.add_argument("--write", action="store_true", help="with --dev: keep the output of Linux in world/tests/dev/")
    parser.add_argument("--out", metavar="DIR", help="the build to test (default out/world)")
    parser.add_argument("--seed", type=int, help="the seed of the random choices")
    parser.add_argument("--keep", action="store_true", help="keep the scratch folder")
    parser.add_argument("-v", "--verbose", action="store_true", help="print what worldhost prints")
    args = parser.parse_args()
    if args.all:
        args.back, args.shake = max(args.back, 5), True
    args.runs = args.back

    label = "dev" if args.dev else "process"
    every = sorted(p.stem for p in (DEV_SOURCES.glob("*.sh") if args.dev else SOURCES.glob("*.c")))
    names = args.names or every
    unknown = set(names) - set(every)
    if unknown:
        die(f"no such program in world/tests/{label}/: {' '.join(sorted(unknown))}")
    if args.dev and not (DEV_SEED / "bin" / "bash").is_file():
        die("seed/dev is not there: run python3 seed/fetch_dev.py first")

    test = test_tool()
    setup = test.Setup(args)
    rng = random.Random(setup.seed)
    ok = True
    try:
        programs = setup.scratch / "bin"
        copy_scripts(names, programs) if args.dev else build(names, programs)
        # The seed of the world: seed/busybox (or seed/dev) and the programs. worldhost only reads it.
        seed = setup.scratch / "seed"
        first_files = DEV_SEED if args.dev else test.SEED
        shutil.copytree(first_files, seed, symlinks=True, copy_function=os.link if args.dev else shutil.copy2)
        add_programs(seed, programs, names)
        test.SEED = seed  # worldhost() of test.py takes its seed folder from here
        # The hand gives a command 60 s if it is not told otherwise.
        size = ["--mb", "1024", "--seconds", "200"] if args.dev else []
        limit = 240 if args.dev else 120

        def on_linux(name):
            tree = setup.fetch.private_root(str(setup.new_name("linux-" + name)), first_files)
            add_programs(tree, programs, names)
            return setup.fetch.run_in_private_root(tree, [f"/root/t/{name}"])

        # On Linux a shell starts the program, waits for it and says how it ended
        # ("Segmentation fault"). So does the shell of the run tool here: a
        # second command keeps it from turning into the program itself.
        def command(name):
            return f"/root/t/{name}; exit $?"

        def plain(name):
            return test.worldhost(setup, f"{label}-{name}", size + ["--run", command(name)], limit=limit)

        def shaken(name):
            return test.worldhost(setup, "shaken-" + name, size + ["--shake-spaces", "--run", command(name)], limit=limit)

        def with_back(name, n, first, last):
            # Kernel calls differ a little from run to run, so stay away from the end.
            at = rng.randrange(first, max(first + 1, first + (last - first) * 9 // 10))
            after = rng.choice([1, 2, 5, 20, 100, 500, 3000])
            jump = rng.choice(JUMPS.get(name, JUMPS_USUAL))
            arguments = size + ["--moment-at", str(at), "--back-after", str(after), "--jump-ms", str(jump)]
            if n % 2 == 1:
                arguments += ["--back-wire", "4"]
            arguments += ["--run", command(name), "--job", f"1,{limit - 40}", "--read", "/var/pilot/out/1"]
            what = f"moment at call {at}, back {after} calls later, clock moved by {jump} ms" + (", wire 4" if n % 2 == 1 else "")
            return what, arguments

        with ThreadPoolExecutor(max_workers=4) as pool:
            linux = dict(zip(names, pool.map(on_linux, names)))
            worlds = dict(zip(names, pool.map(plain, names)))
            shakes = dict(zip(names, pool.map(shaken, names))) if args.shake else {}

        for name in names:
            code, output = linux[name]
            run = worlds[name]
            done = run.done(1)
            parts = []
            if done is None:
                parts.append("plain NO ANSWER: " + run.why())
                ok = False
            elif done["ok"] != 1 or done["job"] != 0:
                parts.append(f"plain DID NOT END in time: ok {done['ok']}, job {done['job']}, output so far {test.short(done['text'], 2000)}")
                ok = False
                done = None
            elif done["len"] > len(done["text"]):
                parts.append("plain: the output is longer than 8,000 bytes; make the program print less")
                ok = False
            elif done["text"] != output or done["exit"] != code:
                parts.append(f"plain DIFFERENT. Exit code on Linux {code}, in the world {done['exit']}{lines_that_differ(output, done['text'])}")
                ok = False
            else:
                parts.append(f"plain SAME ({done['seconds']:.1f} s, {done['calls']} kernel calls)")
            if args.dev:
                kept = DEV_SOURCES / f"{name}.txt"
                if args.write:
                    kept.write_bytes(output)
                elif not kept.is_file() or kept.read_bytes() != output:
                    parts.append(f"{kept.name} is not what Linux gives now: look why, then use --write")
                    ok = False
            left = test.alive(test.children_of(run))
            if left:
                parts.append(f"child processes of worldhost are still alive: {left}")
                ok = False

            if name in shakes:
                done_shaken = shakes[name].done(1)
                end = shakes[name].one("end")
                if done_shaken is None:
                    parts.append("shaken NO ANSWER: " + shakes[name].why())
                    ok = False
                elif done_shaken["text"] != output or done_shaken["exit"] != code:
                    parts.append(f"shaken DIFFERENT: exit code {done_shaken['exit']}{lines_that_differ(output, done_shaken['text'])}")
                    ok = False
                else:
                    parts.append(f"shaken SAME ({end.get('shakes', 0) if end else 0} times)")

            if args.back and done is not None:
                taken = run.one("taken", step=1)
                first, last = taken["calls"] + 1, done["calls"]
                plans = [with_back(name, n, first, last) for n in range(args.back)]
                with ThreadPoolExecutor(max_workers=4) as pool:
                    runs = list(pool.map(lambda plan: test.worldhost(setup, "back-" + name, plan[1], limit=limit), plans))
                failures = []
                for (what, _), back in zip(plans, runs):
                    job, read = back.done(2), back.done(3)
                    if back.one("back") is None:
                        failures.append(f"{what}: no put-back happened: {back.why()}")
                    elif job is None or read is None:
                        failures.append(f"{what}: no answer after the put-back: {back.why()}")
                    elif job["ok"] != 1 or job["job"] != 0 or job["exit"] != code:
                        failures.append(f"{what}: the job ended with ok {job['ok']}, job {job['job']}, exit code {job['exit']}: {test.short(job['text'], 300)}")
                    elif read["text"] != output:
                        failures.append(f"{what}: the output file differs:{lines_that_differ(output, read['text'])}")
                if failures:
                    parts.append(f"back {args.back - len(failures)} of {args.back} (seed {setup.seed}). First failure: {failures[0]}")
                    ok = False
                else:
                    parts.append(f"back {args.back} of {args.back}")
            say(f"{label} {name:10} " + "; ".join(parts))
        say(f"{label}: " + ("all the same on Linux and in a world" if ok else "FAILED") + f" (seed {setup.seed})")
    finally:
        if args.keep:
            say(f"process.py: the scratch folder is {setup.scratch}")
        else:
            shutil.rmtree(setup.scratch, ignore_errors=True)
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
