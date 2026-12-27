#!/usr/bin/env python3
"""The test harness of Pilot OS (contract, sections 15.3 and 15.8).

    python3 bench/run.py selftest             the harness tests itself; needs no kernel
    python3 bench/run.py T00                  test T00 on out/first-light/
    python3 bench/run.py T00 --image DIR      the same on another folder with disk.img and vars.fd
    python3 bench/run.py --broken T00         each broken build of T00 must fail at its named check
    python3 bench/run.py --broken             the same for every test of Pilot OS
    python3 bench/run.py --broken selftest    the test of the test: every check of T00 must be able to fail
    python3 bench/run.py --list               the tests, their checks and their broken builds

    Options:
      --image DIR        a folder with disk.img and vars.fd, instead of the one the build tool writes
      --keep             keep the run folders of runs that passed, too
      --jobs N           how many PCs may be on at the same time (default 2)
      --seed N           the seed for random choices (the harness prints the one it used)
      --target-dir DIR   cargo's folder for the broken builds; given on to tools/build.py
      --verbose          show the whole log of every run, also of runs that ended as expected
      --only TEXT        of the runs, do only those whose title holds TEXT (to look at one fault of the self-test)

A test builds nothing. Build the image first: python3 tools/build.py first-light.
Only --broken builds: for each broken build it calls
"python3 tools/build.py NAME --bad bad_...", which writes out/NAME-bad_.../.

The harness starts QEMU itself and stops only the QEMU processes that it
started, by their process ids. The exit code is 0 if every run ended as
expected, else 1.
"""

import argparse
import importlib
import inspect
import json
import os
import re
import secrets
import signal
import subprocess
import sys
import time
from pathlib import Path

BENCH = Path(__file__).resolve().parent
sys.path[:0] = [str(BENCH), str(BENCH / "tests")]

from harness import OUT, ROOT                                                           # noqa: E402
from harness.machine import die_with_parent                                           # noqa: E402
from harness.testing import (CAUGHT, ERROR, NOT_CAUGHT, NOT_TESTED, Job, Result,       # noqa: E402
                             as_expected, report, run_test, show_path)


def say(text=""):
    print(f"harness: {text}" if text else "", flush=True)


# ---------------------------------------------------------------------------
# The tests
# ---------------------------------------------------------------------------

def test_modules():
    """Every test in bench/tests/, by its name: {"T00": module, "selftest": module}."""
    found = {}
    for path in sorted((BENCH / "tests").glob("*.py")):
        if path.stem.startswith("_"):
            continue
        module = importlib.import_module(path.stem)
        if hasattr(module, "NAME"):
            found[module.NAME] = module
    # The tests of Pilot OS first, by their number; then the harness's own.
    return dict(sorted(found.items(), key=lambda item: (not re.fullmatch(r"T\d+", item[0]), item[0])))


def build_broken(build, bad, target_dir):
    """Lets the build tool make one broken build. Raises with the reason if it cannot."""
    command = [sys.executable, str(ROOT / "tools" / "build.py"), build, "--bad", bad]
    if target_dir:
        command += ["--target-dir", target_dir]
    say(f"building: python3 tools/build.py {' '.join(command[2:])}")
    done = subprocess.run(command, cwd=ROOT, stdin=subprocess.DEVNULL)
    if done.returncode != 0:
        raise RuntimeError(f"tools/build.py could not build {build} with {bad} (exit code {done.returncode})")


def jobs_of(module, broken, options):
    """The runs of one test: on the normal build, or one for each of its broken builds."""
    if hasattr(module, "jobs"):
        return module.jobs(broken, options)
    # A test with random choices takes a seed, and prints it.
    arguments = {}
    if "seed" in inspect.signature(module.run).parameters:
        arguments["seed"] = secrets.randbelow(1_000_000) if options.get("seed") is None else options["seed"]
    if not broken:
        image = options.get("image") or OUT / module.BUILD
        runs = [Job(title=f"{module.NAME} {module.TITLE}", module=module.__name__, function="run", name=module.NAME,
                    image=image, expect={"kind": "pass"}, arguments=arguments)]
        # The same test on a build with a test feature, which removes no protection: it must pass, too (15.8).
        for feature, more in getattr(module, "FEATURES", {}).items() if not options.get("image") else ():
            runs.append(Job(title=f"{module.NAME} with the test feature {feature}", module=module.__name__, function="run",
                            name=module.NAME, broken=feature, image=OUT / f"{module.BUILD}-{feature}", expect={"kind": "pass"},
                            arguments={**arguments, **more}))
        return runs
    runs = []
    for bad, check in getattr(module, "BROKEN", {}).items():
        runs.append(Job(title=f"{module.NAME} with the broken build {bad}", module=module.__name__, function="run",
                        name=module.NAME, broken=bad, image=OUT / f"{module.BUILD}-{bad}", arguments=arguments,
                        # Without a check it is a build that lacks nothing, and the test must not catch it (T23).
                        expect={"kind": "verdict", "named": check, "verdict": CAUGHT if check else NOT_CAUGHT},
                        prepare=lambda build=module.BUILD, bad=bad: build_broken(build, bad, options.get("target_dir"))))
    return runs


def list_tests(modules):
    for name, module in modules.items():
        print(f"{name}  {module.TITLE}")
        for number, text in getattr(module, "CHECKS", {}).items():
            print(f"    check {number}  {text}")
        for feature in getattr(module, "FEATURES", {}):
            print(f"    once more with the test feature {feature}")
        for bad, check in getattr(module, "BROKEN", {}).items():
            print(f"    broken build {bad}: " + (f"must fail at check {check}" if check else "must not be caught"))
        faults = dict(getattr(module, "FAULTS", {}), **{wrong: rest for wrong, (_, *rest) in getattr(module, "WRONG_LINES", {}).items()})
        for fault, (check, _) in faults.items():
            print(f"    with --broken: a stand-in with the fault {fault} must make T00 fail at check {check}")


# ---------------------------------------------------------------------------
# One run, in a process of its own
# ---------------------------------------------------------------------------

def run_one(spec_file):
    """What `run.py --job FILE` does: runs one test body and writes its result next to the file."""
    spec = json.loads(Path(spec_file).read_text())
    # If this process is told to end, end the normal way, so that every PC it started is stopped.
    for number in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(number, lambda *_: sys.exit(1))
    module = importlib.import_module(spec["module"])
    body = getattr(module, spec["function"])
    # The run folder is kept if the run did not end as expected. That it
    # failed is no reason by itself: a broken build must fail.
    result = run_test(spec["name"], lambda t: body(t, **spec["arguments"]), spec["image"], broken=spec["broken"],
                      shots_name=spec["shots_name"], shots_dir=spec["shots_dir"], say=print,
                      keep=lambda result: spec["keep"] or not as_expected(result, spec["expect"])[0])
    report(result, say=print)
    Path(spec["result"]).write_text(json.dumps(result.as_dict(), default=str))


class Running:
    def __init__(self, number, job, folder, keep, live):
        self.number, self.job = number, job
        self.spec_file = folder / f"{number}.json"
        self.result_file = folder / f"{number}.result.json"
        self.log_file = folder / f"{number}.log"
        spec = dict(job.spec(), keep=keep, result=str(self.result_file))
        self.spec_file.write_text(json.dumps(spec, default=str))
        self.began = time.monotonic()
        self.log = None if live else open(self.log_file, "wb")
        self.process = subprocess.Popen([sys.executable, str(Path(__file__).resolve()), "--job", str(self.spec_file)],
                                        stdin=subprocess.DEVNULL, stdout=self.log, stderr=subprocess.STDOUT if self.log else None,
                                        preexec_fn=die_with_parent)

    def result(self):
        """The result of the ended run. A run that left none broke: that is a bug in bench/."""
        if self.log:
            self.log.close()
        try:
            return Result.from_dict(json.loads(self.result_file.read_text()))
        except (FileNotFoundError, ValueError):
            result = Result(self.job.name, self.job.broken)
            result.status = ERROR
            result.reason = f"the process of this run ended with code {self.process.returncode} and left no result"
            return result

    def log_text(self):
        return self.log_file.read_text(errors="replace") if self.log else ""


def run_jobs(jobs, pcs, keep, verbose):
    """Runs the jobs, as many at the same time as `pcs` PCs allow. Returns how many ended as expected."""
    folder = OUT / "runs" / f"jobs-{os.getpid()}"
    folder.mkdir(parents=True, exist_ok=True)
    show_logs = verbose or len(jobs) <= 3
    waiting = list(enumerate(jobs, 1))
    running, good, lines = [], 0, []

    def finish(number, job, result, seconds, log=""):
        nonlocal good
        ok, sentence = as_expected(result, job.expect)
        good += ok
        if log and (show_logs or not ok):
            print(log, end="" if log.endswith("\n") else "\n", flush=True)
        line = f"[{number}/{len(jobs)}] {'as expected' if ok else 'NOT AS EXPECTED'}: {job.title}: {sentence} ({seconds:.0f} s)"
        lines.append(line)
        say(line)

    def stop_children(*_):
        for one in running:
            one.process.terminate()
        sys.exit(1)

    for number in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(number, stop_children)
    try:
        # First every build, one after another, so that no build runs while a PC is being timed.
        for number, job in list(waiting):
            if job.prepare is not None:
                try:
                    job.prepare()
                except Exception as problem:                # the build failed: nothing was tested
                    result = Result(job.name, job.broken)
                    result.status, result.reason = NOT_TESTED, str(problem)
                    finish(number, job, result, 0.0)
                    waiting.remove((number, job))
        while waiting or running:
            # Start what fits. The order of the jobs is kept.
            while waiting and sum(one.job.pcs for one in running) + waiting[0][1].pcs <= max(pcs, waiting[0][1].pcs):
                number, job = waiting.pop(0)
                say(f"[{number}/{len(jobs)}] starting: {job.title}")
                # A run that has the screen for itself shows its lines as they come.
                alone = not running and not (waiting and waiting[0][1].pcs + job.pcs <= pcs)
                running.append(Running(number, job, folder, keep, live=alone and show_logs))
            for one in list(running):
                if one.process.poll() is not None:
                    running.remove(one)
                    finish(one.number, one.job, one.result(), time.monotonic() - one.began, one.log_text())
            time.sleep(0.05)
    except KeyboardInterrupt:
        stop_children()
    # Keep the logs of runs that did not end as expected. A run that showed
    # its lines as they came has no log.
    for file in folder.iterdir():
        if good == len(jobs) and not keep or file.suffix != ".log":
            file.unlink()
    if any(folder.iterdir()):
        say(f"the logs of the runs are kept in {show_path(folder)}")
    else:
        folder.rmdir()
    if len(jobs) > 1:
        say()
        for line in lines:
            say(line)
    return good


def main():
    parser = argparse.ArgumentParser(description="The test harness of Pilot OS.", epilog="See the top of this file for more.")
    parser.add_argument("names", nargs="*", metavar="NAME", help="tests to run: T00, selftest")
    parser.add_argument("--broken", action="store_true", help="run the broken builds: each must fail at its named check")
    parser.add_argument("--image", metavar="DIR", help="a folder with disk.img and vars.fd")
    parser.add_argument("--keep", action="store_true", help="keep the run folders of passed runs")
    parser.add_argument("--jobs", type=int, default=2, metavar="N", help="how many PCs may be on at the same time (default 2)")
    parser.add_argument("--seed", type=int, metavar="N", help="the seed for random choices")
    parser.add_argument("--target-dir", metavar="DIR", help="cargo's folder for broken builds")
    parser.add_argument("--verbose", action="store_true", help="show the whole log of every run")
    parser.add_argument("--only", metavar="TEXT", help="of the runs, do only those whose title holds TEXT")
    parser.add_argument("--list", action="store_true", help="list the tests, their checks and their broken builds")
    parser.add_argument("--job", metavar="FILE", help=argparse.SUPPRESS)
    args = parser.parse_args()

    if args.job:
        return run_one(args.job)
    modules = test_modules()
    if args.list:
        return list_tests(modules)
    by_name = {name.lower(): module for name, module in modules.items()}
    # --broken alone means every test of Pilot OS. The harness's own self-test must be asked for by name.
    names = args.names or ([name for name, module in modules.items() if hasattr(module, "BROKEN")] if args.broken else [])
    if not names:
        parser.error("name a test (T00, selftest), or use --broken or --list")
    unknown = [name for name in names if name.lower() not in by_name]
    if unknown:
        parser.error(f"no such test: {', '.join(unknown)}. Known: {', '.join(modules)}")
    if args.image and (args.broken or len(names) != 1):
        parser.error("--image goes with one test on the normal build")
    if args.jobs < 1:
        parser.error("--jobs must be at least 1")

    options = {"image": Path(args.image).resolve() if args.image else None, "seed": args.seed, "target_dir": args.target_dir}
    jobs = [job for name in names for job in jobs_of(by_name[name.lower()], args.broken, options)]
    if not jobs:
        say(f"{', '.join(names)}: no broken builds are named for {'this test' if len(names) == 1 else 'these tests'}")
        return 1
    if args.only:
        jobs = [job for job in jobs if args.only in job.title]
        if not jobs:
            say(f"no run has \"{args.only}\" in its title")
            return 1
        say(f"ONLY the runs with \"{args.only}\" in their title. This is a part of the test, not the test.")
    say(f"{len(jobs)} run{'s' if len(jobs) != 1 else ''}, at most {args.jobs} PC{'s' if args.jobs != 1 else ''} on at the same time")
    good = run_jobs(jobs, args.jobs, args.keep, args.verbose)
    say(f"{good} of {len(jobs)} run{'s' if len(jobs) != 1 else ''} ended as expected." + ("" if good == len(jobs) else " THIS IS A FAILURE."))
    return 0 if good == len(jobs) else 1


if __name__ == "__main__":
    sys.exit(main() or 0)
