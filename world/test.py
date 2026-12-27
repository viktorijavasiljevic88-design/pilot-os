#!/usr/bin/env python3
"""Tests of the Linux layer: the world kernel (worldsys) in its workbench (worldhost).

    python3 world/test.py bench          the workbench itself: the probe
    python3 world/test.py W19            the seven checks of test W19, a to g
    python3 world/test.py W19 a e        only these checks
    python3 world/test.py --broken W19   builds worldsys with bad_cow and passes only
                                         if the test then fails at check a
    python3 world/test.py diff           every case in world/tests/diff/, on Linux and in a world
    python3 world/test.py diff 02-files  only these cases
    python3 world/test.py N20            Node and npm: the checks a to i of test N20
    python3 world/test.py --broken N20   the broken builds bad_wx and bad_umask must fail at their check
    python3 world/test.py all            bench, W19 and diff

    Options:
      --out DIR     the build to test, from the root of the repository (default out/world;
                    build it with world/build.py --out DIR)
      --seed N      the seed of the random choices (default: from the clock; it is printed)
      --runs N      how many put-backs check e makes (default 20)
      --keep        keep the scratch folder and say where it is
      -v            print what worldhost prints

Before: python3 world/build.py, and python3 seed/fetch.py. N20 also needs
python3 seed/fetch_npm.py and python3 bench/mirror.py --record.

Every check runs in a fresh world of 64 MB made from seed/busybox. The tool
starts worldhost, keeps its process id, and stops only that process. All its
files are in a scratch folder below out/world/tmp/, which it removes at the end.

The checks of W19 (docs/build-notes/world-bench.md says more):
  a  `/bin/sh /root/shell-test.sh` gives exit code 0 and the 111 bytes of appendix B
  b  `sleep 1` takes at least 1.0 s and less than 3 s
  c  200 forks in a row; then /proc shows no process left over, and the number
     of free world pages is the same as before, within 16 pages
  d  after worldhost ends, none of its child processes is alive: after a normal
     end, and after worldhost was killed
  e  the shell test with a put-back at a random kernel call, for 20 seeds; and a
     put-back while the shell sleeps: the sleep still ends at the right time
  f  a program in the world overwrites the world kernel with zeros: worldhost
     reports the world as broken and ends cleanly
  g  T19 once more with shaken spaces: worldhost empties all spaces of the world
     at every tenth return from ENTER (--shake-spaces). The shell test and the
     200 forks must give the same output
(Every second put-back of check e gives the world the other wire, --back-wire 4.)

The checks of N20 are described in world/tests/npm/n20.py. They run in worlds
of 1 GB from seed/npm, up to four at a time.
"""

import argparse
import hashlib
import importlib.util
import json
import os
import random
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

WORLD = Path(__file__).resolve().parent
ROOT = WORLD.parent
SEED = ROOT / "seed" / "busybox"
CASES = WORLD / "tests" / "diff"
KNOWN = CASES / "known-differences.txt"

# Contract, appendix B.
OUTPUT_LEN = 111
OUTPUT_SHA256 = "3482ae9b7bffff5dadec67e50e9352f5c555d83cbf4e8616da3b9210fec04e09"

# What worldhost ends with when it is not the exit code of the command (worldhost/src/run.rs).
EXIT_BROKEN = 250


NOT_TESTED = 3      # the exit code when a check fails on a computer that cannot do it


def die(message):
    sys.exit(f"test.py: {message}")


def say(message):
    print(message, flush=True)


def fetch_tool():
    """seed/fetch.py as a module: it knows how to run a command on real Linux in a private copy of the seed."""
    sys.dont_write_bytecode = True  # leave no __pycache__ folder in seed/
    spec = importlib.util.spec_from_file_location("seed_fetch", ROOT / "seed" / "fetch.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class Setup:
    """What every test needs: the files to test, the scratch folder, the options."""

    def __init__(self, args):
        self.out = (ROOT / args.out).resolve() if args.out else ROOT / "out" / "world"
        self.worldhost = self.out / "worldhost"
        self.worldsys = self.out / "worldsys"
        self.verbose = args.verbose
        self.seed = args.seed if args.seed is not None else int(time.time() * 1000) % 1_000_000
        self.runs = args.runs
        for path in (self.worldhost, self.worldsys):
            if not path.is_file():
                die(f"{path} is missing: run python3 world/build.py first")
        fetch = fetch_tool()
        wrong = fetch.check()
        if wrong:
            die("seed/busybox is not complete (" + wrong[0] + "): run python3 seed/fetch.py first")
        self.fetch = fetch
        tmp = ROOT / "out" / "world" / "tmp"
        tmp.mkdir(parents=True, exist_ok=True)
        self.scratch = Path(tempfile.mkdtemp(prefix="test-", dir=tmp))
        self.counter = 0
        self.shows_avx = False      # worldhost has said that this computer cannot hide AVX from the programs

    def new_name(self, what):
        self.counter += 1
        return self.scratch / f"{self.counter:03d}-{what}"


class Run:
    """One run of worldhost: its exit code, what it printed, and its report."""

    def __init__(self, code, stdout, stderr, events, seconds):
        self.code, self.stdout, self.stderr, self.events, self.seconds = code, stdout, stderr, events, seconds

    def all(self, name):
        return [e for e in self.events if e["event"] == name]

    def one(self, name, **fields):
        for e in self.events:
            if e["event"] == name and all(e.get(k) == v for k, v in fields.items()):
                return e
        return None

    def done(self, step):
        """The DONE of a step: None, or a dict with ok, exit, job, len, text (bytes), seconds."""
        e = self.one("done", step=step)
        if e is None:
            return None
        return dict(e, text=bytes.fromhex(e["text_hex"]))

    def why(self):
        """A short text that says what went wrong, for the line of a failed check."""
        end = self.one("end")
        reason = end["why"] if end and end["why"] else f"worldhost ended with {self.code}"
        tail = [line for line in self.stderr.decode(errors="replace").splitlines() if line.startswith("world: ")][-3:]
        return reason + ("" if not tail else " | " + " | ".join(tail))


def read_report(path):
    events = []
    if path.is_file():
        for line in path.read_text().splitlines():
            try:
                events.append(json.loads(line))
            except ValueError:
                pass  # a line that was cut off when worldhost was killed
    return events


def worldhost(setup, what, arguments, limit=60, worldsys=None, during=None, environment=None, seed=None):
    """Runs worldhost on a fresh world (of 64 MB, if the arguments do not say another size). `during(process, report_path)` may act while it runs."""
    report = setup.new_name(what + ".json")
    command = [str(setup.worldhost), "--worldsys", str(worldsys or setup.worldsys), "--limit", str(limit), "--report", str(report)]
    command += [str(seed or SEED)] + arguments  # process.py puts another folder into SEED
    started = time.monotonic()
    # stdin is an empty pipe, not /dev/null: that file is broken on some machines (see build.py).
    env = dict(os.environ)
    env.pop("PILOT_WORLDHOST_BAD", None)
    env.update(environment or {})
    process = subprocess.Popen(command, cwd=ROOT, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    try:
        if during:
            during(process, report)
        stdout, stderr = process.communicate(b"", timeout=limit + 15)
    except subprocess.TimeoutExpired:
        process.kill()  # the process we started, by its process id
        stdout, stderr = process.communicate()
        stderr += b"\ntest.py: worldhost did not end in time and was killed\n"
    setup.shows_avx |= b"cannot stop the instruction CPUID" in stderr
    run = Run(process.returncode, stdout, stderr, read_report(report), time.monotonic() - started)
    if setup.verbose:
        sys.stderr.write(f"--- {what}: {' '.join(command)}\n{stderr.decode(errors='replace')}")
    return run


def alive(children):
    """Those of the (process id, start time) pairs that are still processes of this machine."""
    left = []
    for pid, born in children:
        try:
            stat = Path(f"/proc/{pid}/stat").read_text()
        except OSError:
            continue
        fields = stat.rsplit(")", 1)[-1].split()
        if len(fields) > 19 and int(fields[19]) == born and fields[0] != "Z":
            left.append(pid)
    return left


def children_of(run):
    return [(e["pid"], e["born"]) for e in run.all("child")]


def is_appendix_b(text):
    return len(text) == OUTPUT_LEN and hashlib.sha256(text).hexdigest() == OUTPUT_SHA256


def short(text, most=70):
    shown = text.decode(errors="replace").replace("\n", "\\n")
    return repr(shown if len(shown) <= most else shown[:most] + "...")


# ---------------------------------------------------------------------------
# W19
# ---------------------------------------------------------------------------
# Each check gives (how it ended, one line of detail). How it ended is one of:
#   "pass"     the check is true
#   "differs"  the world ran and answered, but the answer is not the right one
#   "error"    there was no answer to judge: worldhost failed, or the world did not finish

SHELL_TEST = ["/bin/sh", "/root/shell-test.sh"]


def check_a(setup):
    run = worldhost(setup, "a-shell-test", SHELL_TEST)
    done = run.done(1)
    if done is None:
        return "error", run.why()
    if done["ok"] != 1 or done["job"] != 0:
        return "error", f"the step did not end: ok {done['ok']}, job {done['job']}"
    if done["exit"] != 0 or not is_appendix_b(done["text"]):
        return "differs", f"exit code {done['exit']}, {done['len']} bytes: {short(done['text'])}"
    return "pass", f"exit code 0, the 111 bytes of appendix B, {done['seconds']:.2f} s"


def check_b(setup):
    run = worldhost(setup, "b-sleep", ["--run", "sleep 1"])
    done = run.done(1)
    if done is None:
        return "error", run.why()
    if done["exit"] != 0:
        return "differs", f"exit code {done['exit']}: {short(done['text'])}"
    if not 1.0 <= done["seconds"] < 3.0:
        return "differs", f"`sleep 1` took {done['seconds']:.3f} s"
    return "pass", f"`sleep 1` took {done['seconds']:.3f} s"


FORKS = 200
PAGES_MARGIN = 16  # world pages; each step keeps a small output file, and the first use of things takes pages


def check_c(setup):
    look = "echo /proc/[0-9]*; echo self $$; cat /proc/meminfo"
    loop = f"i=0; while [ $i -lt {FORKS} ]; do (exit 3); [ $? = 3 ] || echo wrong; i=$((i+1)); done; echo forks $i"
    run = worldhost(setup, "c-forks", ["--run", look, "--run", loop, "--run", look], limit=90)
    before, forks, after = run.done(1), run.done(2), run.done(3)
    if before is None or forks is None or after is None:
        return "error", run.why()
    if forks["exit"] != 0 or forks["text"] != f"forks {FORKS}\n".encode():
        return "differs", f"the loop of {FORKS} forks gave exit code {forks['exit']}: {short(forks['text'])}"

    def facts(done):
        words = done["text"].decode(errors="replace").split("\n")
        procs = words[0].split() if words else []
        me = next((line.split()[1] for line in words if line.startswith("self ")), None)
        free = next((int(line.split()[1]) for line in words if line.startswith("MemFree:")), None)
        return procs, me, free

    (_, _, free_before), (procs, me, free_after) = facts(before), facts(after)
    if free_before is None or free_after is None or me is None:
        return "differs", f"/proc is not there or says too little: {short(after['text'])}"
    if procs != [f"/proc/{me}"]:
        return "differs", f"after the loop /proc shows {procs}; only the shell that looks ({me}) may be there"
    pages = (free_before - free_after) / 4
    if abs(pages) > PAGES_MARGIN:
        return "differs", f"{pages:+.0f} world pages are gone after the loop (allowed: {PAGES_MARGIN})"
    return "pass", f"{FORKS} forks, no process left over, {pages:+.0f} pages difference (allowed: {PAGES_MARGIN})"


def check_d(setup):
    # After a normal end.
    run = worldhost(setup, "d-normal-end", ["--run", "echo one; /bin/busybox true; echo two"])
    children = children_of(run)
    if run.one("end") is None or len(children) < 2:
        return "error", run.why()
    left = alive(children)
    if left:
        return "differs", f"after a normal end these child processes are still alive: {left}"

    # After worldhost was killed in the middle of a command.
    def kill_it(process, report):
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline and process.poll() is None:
            if any(e["event"] == "taken" for e in read_report(report)):
                time.sleep(0.2)
                os.kill(process.pid, signal.SIGKILL)  # the process we started
                return
            time.sleep(0.02)

    killed = worldhost(setup, "d-killed", ["--run", "sleep 20"], during=kill_it)
    killed_children = children_of(killed)
    if killed.code != -signal.SIGKILL or len(killed_children) < 2:
        return "error", f"the run that was to be killed ended with {killed.code}: {killed.why()}"
    deadline = time.monotonic() + 5
    while alive(killed_children) and time.monotonic() < deadline:
        time.sleep(0.05)
    left = alive(killed_children)
    if left:
        return "differs", f"after worldhost was killed these child processes are still alive: {left}"
    return "pass", f"{len(children)} and {len(killed_children)} child processes, none alive after the end and after a kill"


SLEEP_S, SLEEP_MOMENT_MS, SLEEP_BACK_MS = 2.0, 500, 400


def check_e(setup):
    rng = random.Random(setup.seed)
    # A run without a put-back tells how many kernel calls the shell test makes.
    plain = worldhost(setup, "e-plain", SHELL_TEST)
    taken, done = plain.one("taken", step=1), plain.done(1)
    if taken is None or done is None:
        return "error", "the shell test does not run without a put-back: " + plain.why()
    first, last = taken["calls"] + 1, done["calls"]
    if done["exit"] != 0 or not is_appendix_b(done["text"]):
        return "error", "the shell test fails without a put-back (see check a)"

    def put_back(n):
        # Kernel calls differ a little from run to run, so stay away from the end.
        at = rng.randrange(first, max(first + 1, first + (last - first) * 9 // 10))
        after = rng.choice([1, 2, 5, 20, 100, 500, 3000])
        jump = rng.choice([0, 0, 1000, 86_400_000, -50])
        arguments = ["--moment-at", str(at), "--back-after", str(after), "--jump-ms", str(jump)]
        # Every second world comes back on the other wire (8.2: read WorldInfo again; T11).
        if n % 2 == 1:
            arguments += ["--back-wire", "4"]
        # The command as --run: words after a command of the command line would belong to that command.
        arguments += ["--run", " ".join(SHELL_TEST), "--job", "1,60", "--read", "/var/pilot/out/1"]
        return (n, at, after, jump), arguments

    def judge(what, run):
        if run.one("back") is None:
            return f"{what}: no put-back happened: {run.why()}"
        job, read = run.done(2), run.done(3)
        if job is None or read is None:
            return f"{what}: no answer after the put-back: {run.why()}"
        if job["ok"] != 1 or job["job"] != 0 or job["exit"] != 0:
            return f"{what}: the job ended with ok {job['ok']}, job {job['job']}, exit code {job['exit']}: {short(job['text'])}"
        if not is_appendix_b(read["text"]):
            return f"{what}: the output file holds {read['len']} bytes: {short(read['text'])}"
        return None

    plans = [put_back(n) for n in range(setup.runs)]
    with ThreadPoolExecutor(max_workers=4) as pool:
        runs = list(pool.map(lambda plan: worldhost(setup, f"e-back-{plan[0][0]:02d}", plan[1], limit=90), plans))
    failures = []
    for ((n, at, after, jump), _), run in zip(plans, runs):
        problem = judge(f"run {n} (moment at call {at}, back {after} calls later, clock moved by {jump} ms)", run)
        if problem:
            failures.append(problem)

    # The second kind: a put-back while the shell sleeps.
    def sleeper(jump):
        arguments = ["--moment-ms", str(SLEEP_MOMENT_MS), "--back-ms", str(SLEEP_BACK_MS), "--jump-ms", str(jump)]
        arguments += ["--run", f"sleep {SLEEP_S:g}; echo woke", "--job", "1,60"]
        return jump, arguments

    sleepers = [sleeper(jump) for jump in (0, 86_400_000, -200)]
    with ThreadPoolExecutor(max_workers=3) as pool:
        sleep_runs = list(pool.map(lambda plan: worldhost(setup, "e-sleep", plan[1]), sleepers))
    # At the moment, the sleep had about 1.5 s left of its 2 s. After the put-back the
    # world's own clock goes on from the value the world last read, and a sleeping world
    # does not read its clock. So the sleep must end between 1.5 s and 2 s after the
    # put-back, whatever the kernel's clock shows then: not at once (the kernel's clock
    # is a day ahead in one run) and not much later (it is behind in another).
    left = SLEEP_S - SLEEP_MOMENT_MS / 1000
    for (jump, _), run in zip(sleepers, sleep_runs):
        what = f"sleep run (clock moved by {jump} ms)"
        back, job = run.one("back"), run.done(2)
        if back is None or job is None:
            failures.append(f"{what}: no put-back or no answer: {run.why()}")
        elif job["exit"] != 0 or job["job"] != 0 or job["text"] != b"woke\n":
            failures.append(f"{what}: the job gave exit code {job['exit']}, job {job['job']}: {short(job['text'])}")
        elif not left - 0.3 <= job["t"] - back["t"] <= SLEEP_S + 0.5:
            failures.append(f"{what}: the sleep ended {job['t'] - back['t']:.2f} s after the put-back; right is {left:.1f} to {SLEEP_S:.1f} s")

    total = len(plans) + len(sleepers)
    if failures:
        return "differs", f"{len(failures)} of {total} runs failed (seed {setup.seed}). First: {failures[0]}"
    return "pass", f"{len(plans)} put-backs at random kernel calls and {len(sleepers)} during a sleep (seed {setup.seed})"


def check_f(setup):
    # Zeros over the first 64 pages of the world kernel, through /dev/world (contract 8.3: root may).
    wreck = "dd if=/dev/zero of=/dev/world bs=4096 seek=256 count=64 conv=notrunc; echo still here"
    before = set(p.name for p in setup.scratch.iterdir())
    run = worldhost(setup, "f-hostile", ["--run", wreck], limit=30)
    broken = run.one("broken")
    if broken is None:
        done = run.done(1)
        if done is not None:
            return "differs", f"the world was not broken; the command gave exit code {done['exit']}: {short(done['text'])}"
        return "error", "worldhost did not report a broken world: " + run.why()
    if run.code != EXIT_BROKEN or run.one("end") is None:
        return "differs", f"the world broke, but worldhost ended with {run.code}, not cleanly with {EXIT_BROKEN}"
    left = alive(children_of(run))
    if left:
        return "differs", f"the world broke, and these child processes are still alive: {left}"
    new = set(p.name for p in setup.scratch.iterdir()) - before
    if any(not name.endswith("f-hostile.json") for name in new):
        return "differs", f"new files appeared on the host: {sorted(new)}"
    return "pass", f"worldhost reported the broken world (exception {broken['vector']} at rip {broken['rip']:#x}) and ended cleanly"


FORK_LOOP = "i=0; while [ $i -lt 200 ]; do (exit 3); i=$((i+1)); done; echo forks $i"


def check_g(setup):
    """T19: once more with shake_spaces, the test feature that empties all
    spaces of the world at every tenth return from ENTER. The output is the same."""
    run = worldhost(setup, "g-shaken", ["--shake-spaces", "--run", " ".join(SHELL_TEST), "--run", FORK_LOOP], limit=120)
    test, forks, end = run.done(1), run.done(2), run.one("end")
    if test is None or forks is None or end is None:
        return "error", run.why()
    # A switch that did nothing would prove nothing.
    if end.get("shakes", 0) < 100:
        return "error", f"worldhost emptied the spaces only {end.get('shakes', 0)} times"
    if test["exit"] != 0 or not is_appendix_b(test["text"]):
        return "differs", f"the shell test: exit code {test['exit']}, {test['len']} bytes: {short(test['text'])}"
    if forks["exit"] != 0 or forks["text"] != b"forks 200\n":
        return "differs", f"the fork loop: exit code {forks['exit']}: {short(forks['text'])}"
    return "pass", f"the spaces were emptied {end['shakes']} times; the 111 bytes of appendix B and 200 forks all the same"


CHECKS = {
    "a": ("the shell test of appendix B", check_a),
    "b": ("sleep 1 takes a second", check_b),
    "c": ("200 forks leave nothing behind", check_c),
    "d": ("no child process outlives worldhost", check_d),
    "e": ("the shell test with put-backs", check_e),
    "f": ("a wrecked world kernel is reported", check_f),
    "g": ("the shell test and the forks with shaken spaces", check_g),
}


def run_checks(setup, letters):
    results = {}
    for letter in letters:
        name, check = CHECKS[letter]
        started = time.monotonic()
        try:
            how, detail = check(setup)
        except Exception as e:  # a fault of this tool must not look like a passed check
            how, detail = "error", f"test.py itself failed: {e!r}"
        results[letter] = (how, detail)
        mark = {"pass": "PASS", "differs": "FAIL", "error": "FAIL (no answer)"}[how]
        say(f"W19 {letter}  {mark:16}  {name}: {detail}   [{time.monotonic() - started:.1f} s]")
    return results


def w19(setup, letters):
    results = run_checks(setup, letters or list(CHECKS))
    failed = [letter for letter, (how, _) in results.items() if how != "pass"]
    say(f"W19: {len(results) - len(failed)} of {len(results)} checks passed" + (f"; failed: {' '.join(failed)}" if failed else ""))
    return not failed


def broken_worldsys(setup, name):
    """Builds worldsys with the broken build `name`, next to the build under test. Gives the file, or None."""
    command = [sys.executable, str(WORLD / "build.py"), "--bad", name, "--only-worldsys", "--out", str(setup.out.relative_to(ROOT))]
    build = subprocess.run(command, cwd=ROOT, stdin=subprocess.PIPE, capture_output=True, text=True)
    if build.returncode != 0:
        say(build.stdout + build.stderr)
        return None
    return setup.out.with_name(f"{setup.out.name}-{name}") / "worldsys"


def broken(setup, args):
    """The broken build bad_cow must fail at check a, and the normal build must pass it."""
    normal, _ = check_a(setup)
    if normal != "pass":
        say("--broken W19: NOT TESTED. The normal build fails check a too, so a failure of the broken build proves nothing.")
        return False
    say("--broken W19: the normal build passes check a. Building worldsys with bad_cow ...")
    bad = broken_worldsys(setup, "bad_cow")
    if bad is None:
        say("--broken W19: NOT TESTED. The broken build could not be built.")
        return False
    run = worldhost(setup, "broken-bad_cow", SHELL_TEST, worldsys=bad)
    done = run.done(1)
    if done is None:
        # The world must have run and answered wrongly. No answer at all is a failure "somewhere else".
        say(f"--broken W19: NOT CAUGHT at check a. With bad_cow there was no answer to judge: {run.why()}")
        return False
    if done["exit"] == 0 and is_appendix_b(done["text"]):
        say("--broken W19: NOT CAUGHT. With bad_cow (parent and child share memory after fork) the shell test still passes.")
        return False
    say(f"--broken W19: PASS. With bad_cow, check a fails: exit code {done['exit']}, {done['len']} bytes: {short(done['text'])}")
    return True


# ---------------------------------------------------------------------------
# N20: Node and npm
# ---------------------------------------------------------------------------

def npm_tool():
    """world/tests/npm/n20.py as a module. It gets this file as an argument and uses its functions."""
    sys.dont_write_bytecode = True
    spec = importlib.util.spec_from_file_location("n20", WORLD / "tests" / "npm" / "n20.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


# ---------------------------------------------------------------------------
# The workbench itself
# ---------------------------------------------------------------------------

def bench(setup):
    """The probe asks worldhost for every kernel call with good and wrong arguments (worldsys/src/bin/probe.rs)."""
    probe = setup.out / "probe"
    if not probe.is_file():
        die(f"{probe} is missing: run python3 world/build.py first")
    run = worldhost(setup, "probe", ["probe"], limit=30, worldsys=probe)
    done = run.done(1)
    text = done["text"].decode(errors="replace") if done else ""
    for line in text.splitlines():
        say("bench: " + line)
    ok = done is not None and done["exit"] == 0 and ", 0 failed" in text
    if not ok and done is None:
        say("bench: the probe gave no answer: " + run.why())
    left = alive(children_of(run))
    if left:
        say(f"bench: child processes are still alive: {left}")
        ok = False
    # The probe must be able to fail: leave out one rule of the kernel at a
    # time (worldhost/src/host.rs, `Bad`) and see that the probe names it.
    expected = {
        "pool": "MAP stops when the pool of page tables is used up",
        "queue": "SEND: two longest messages fit, the third is FULL",
        "map": "MAP of page `pages`",
        "slice": "an endless loop comes back as TIMEUP after at most 10 ms",
        "cpuid": "CPUID does not show OSXSAVE",
        "putback": "WAIT tells PUTBACK after the start",
    }

    def broken_run(name):
        return name, worldhost(setup, "probe-bad-" + name, ["probe"], limit=30, worldsys=probe, environment={"PILOT_WORLDHOST_BAD": name})

    with ThreadPoolExecutor(max_workers=3) as pool:
        broken_runs = list(pool.map(broken_run, expected))
    for name, bad in broken_runs:
        done = bad.done(1)
        text = done["text"].decode(errors="replace") if done else ""
        caught = done is not None and done["exit"] != 0 and f"FAILED {expected[name]}" in text
        if not caught:
            say(f"bench: NOT CAUGHT: worldhost without the rule {name!r}. The probe said: {short(done['text'], 200) if done else bad.why()}")
            ok = False
    if ok:
        say(f"bench: the probe caught each of the {len(expected)} rules that worldhost left out on purpose")
    say("bench: " + ("PASS" if ok else "FAIL"))
    return ok


# ---------------------------------------------------------------------------
# The difference test
# ---------------------------------------------------------------------------
# A case is a shell script. It runs as `/bin/sh -c TEXT` with an empty input, in
# /root, once on real Linux in a private copy of seed/busybox (chroot), and once
# in a world with the run tool. Then two more commands list the files that
# exist afterwards, the same way on both sides. /proc, /dev, /boot and
# /var/pilot are left out: they are not the same thing on Linux and in a world.

LEAVE_OUT = r"\( -path /proc -o -path /dev -o -path /boot -o -path /var/pilot \) -prune -o"
LIST_FILES = f"find / {LEAVE_OUT} -exec stat -c '%F|%a|%N' {{}} +"
LIST_SUMS = f"find / {LEAVE_OUT} -type f -exec sha256sum {{}} +"


def tree_of(files_text, sums_text):
    """The file tree as sorted lines: kind, rights, name and link target; and SHA-256 with name."""
    return sorted(files_text.decode(errors="replace").splitlines()), sorted(sums_text.decode(errors="replace").splitlines())


def on_linux(setup, case_text, where):
    tree = setup.fetch.private_root(str(where))
    code, output = setup.fetch.run_in_private_root(tree, ["/bin/sh", "-c", case_text])
    _, files = setup.fetch.run_in_private_root(tree, ["/bin/sh", "-c", LIST_FILES])
    _, sums = setup.fetch.run_in_private_root(tree, ["/bin/sh", "-c", LIST_SUMS])
    return code, output, tree_of(files, sums)


# The lists are longer than the 8,000 bytes that a DONE carries, so they are
# fetched with the read tool, in pieces. This many pieces are asked for.
LIST_PIECES = 8


def in_world(setup, name, case_text):
    arguments = ["--run", case_text, "--run", LIST_FILES, "--run", LIST_SUMS]
    for step in (2, 3):
        for piece in range(LIST_PIECES):
            arguments += ["--read", f"/var/pilot/out/{step},{piece * 8000},8000"]
    run = worldhost(setup, "diff-" + name, arguments, limit=90)
    case = run.done(1)
    if case is None:
        return None, run.why()
    if case["len"] > len(case["text"]):
        return None, "the output is longer than 8,000 bytes; DONE carries only a part. Make the case print less."

    def whole(first_step):
        """The output file of a list, put together from the answers of the read tool."""
        pieces = [run.done(first_step + piece) for piece in range(LIST_PIECES)]
        if any(p is None or p["ok"] != 1 for p in pieces):
            return None
        text = b"".join(p["text"] for p in pieces)
        return text if len(text) == pieces[0]["len"] else None

    listers = [run.done(2), run.done(3)]
    files, sums = whole(4), whole(4 + LIST_PIECES)
    if any(d is None or d["exit"] != 0 for d in listers) or files is None or sums is None:
        shown = short(listers[0]["text"]) if listers[0] else run.why()
        return (case["exit"], case["text"], None), "the files could not be listed in the world: " + shown
    return (case["exit"], case["text"], tree_of(files, sums)), ""


def first_difference(a, b):
    for x, y in zip(a, b):
        if x != y:
            return f"Linux: {x!r}  world: {y!r}"
    longer, side = (a, "only on Linux") if len(a) > len(b) else (b, "only in the world")
    return f"{side}: {longer[min(len(a), len(b))]!r}"


def known_differences():
    known = {}
    if KNOWN.is_file():
        for line in KNOWN.read_text().splitlines():
            if line.strip() and not line.startswith("#") and ":" in line:
                name, reason = line.split(":", 1)
                known[name.strip()] = reason.strip()
    return known


def diff(setup, wanted):
    cases = sorted(p for p in CASES.glob("*.sh"))
    if wanted:
        cases = [p for p in cases if p.stem in wanted]
        missing = set(wanted) - {p.stem for p in cases}
        if missing:
            die(f"no such case in world/tests/diff/: {' '.join(sorted(missing))}")
    if not cases:
        die("there are no cases in world/tests/diff/")
    known = known_differences()

    def one(path):
        text = path.read_text()
        linux = on_linux(setup, text, setup.new_name("linux-" + path.stem))
        world, note = in_world(setup, path.stem, text)
        return path.stem, linux, world, note

    with ThreadPoolExecutor(max_workers=4) as pool:
        results = list(pool.map(one, cases))
    failed = 0
    for name, (l_code, l_out, l_tree), world, note in results:
        if world is None:
            problem = "no answer from the world: " + note
        else:
            w_code, w_out, w_tree = world
            if l_out != w_out:
                problem = f"the output differs. Linux: {short(l_out, 200)}  world: {short(w_out, 200)}"
            elif l_code != w_code:
                problem = f"the exit code differs. Linux: {l_code}  world: {w_code}"
            elif w_tree is None:
                problem = note
            elif l_tree[0] != w_tree[0]:
                problem = "the files differ. " + first_difference(l_tree[0], w_tree[0])
            elif l_tree[1] != w_tree[1]:
                problem = "the content of files differs. " + first_difference(l_tree[1], w_tree[1])
            else:
                problem = None
        if problem is None and name in known:
            say(f"diff {name:24} SAME, but it is listed as a known difference ({known[name]}): take it off the list")
            failed += 1
        elif problem is None:
            say(f"diff {name:24} SAME")
        elif name in known:
            say(f"diff {name:24} known difference: {known[name]}")
        else:
            say(f"diff {name:24} DIFFERENT: {problem}")
            failed += 1
    say(f"diff: {len(results) - failed} of {len(results)} cases are the same on Linux and in a world, or differ as listed")
    return failed == 0


def main():
    parser = argparse.ArgumentParser(description="Tests of the Linux layer.", usage="test.py [options] bench | W19 [a-g ...] | diff [case ...] | N20 [a-i ...] | all")
    parser.add_argument("what", help="bench, W19, diff, N20 or all")
    parser.add_argument("parts", nargs="*", help="checks of W19 (a to g) or N20 (a to i), or names of diff cases")
    parser.add_argument("--broken", action="store_true", help="with W19 or N20: the broken builds must fail at their named check")
    parser.add_argument("--out", metavar="DIR", help="the build to test, from the root of the repository (default out/world)")
    parser.add_argument("--seed", type=int, help="the seed of the random choices")
    parser.add_argument("--runs", type=int, default=20, help="how many put-backs check e makes")
    parser.add_argument("--keep", action="store_true", help="keep the scratch folder")
    parser.add_argument("-v", "--verbose", action="store_true", help="print what worldhost prints")
    args = parser.parse_args()
    what = args.what.lower()
    if what not in ("bench", "w19", "diff", "n20", "all"):
        parser.error(f"unknown test {args.what!r}")
    if what == "w19" and any(letter not in CHECKS for letter in args.parts):
        parser.error("the checks of W19 are a, b, c, d, e, f and g")
    if what == "n20" and any(letter not in list("abcdefghi") for letter in args.parts):
        parser.error("the checks of N20 are a, b, c, d, e, f, g, h and i")
    if args.broken and what not in ("w19", "n20"):
        parser.error("--broken goes with W19 or N20")

    setup = Setup(args)
    try:
        if what == "n20" and args.broken:
            ok = npm_tool().broken(sys.modules[__name__], setup, lambda name: broken_worldsys(setup, name) or die(f"{name} could not be built"))
        elif what == "n20":
            ok = npm_tool().n20(sys.modules[__name__], setup, args.parts)
        elif args.broken:
            ok = broken(setup, args)
        elif what == "bench":
            ok = bench(setup)
        elif what == "w19":
            ok = w19(setup, args.parts)
        elif what == "diff":
            ok = diff(setup, args.parts)
        else:
            results = [bench(setup), w19(setup, []), diff(setup, [])]
            ok = all(results)
    finally:
        if args.keep:
            say(f"test.py: the scratch folder is {setup.scratch}")
        else:
            shutil.rmtree(setup.scratch, ignore_errors=True)
    if not ok and setup.shows_avx:
        # Our kernel leaves AVX off, so no program uses it there. Here the programs see it and use it, and a world
        # that is put back or shaken loses the upper halves of their registers. Node then crashes.
        say("this computer cannot hide AVX from the programs (/proc/cpuinfo has no cpuid_fault), so this says nothing about Pilot OS")
        sys.exit(NOT_TESTED)
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
