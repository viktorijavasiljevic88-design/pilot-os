"""Tests with numbered checks, and the verdict on a broken build.

A test is a list of numbered checks that run in their order. The first check
that fails ends the test, and the result names it. That number matters: a
broken build counts as caught only if the test fails at the check that the
contract names for it (section 15.8). A broken build that fails somewhere
else counts as not tested.

A run ends in one of four ways:

    passed       every check passed
    failed       one check failed; the result has its number and the reason
    not tested   the run says nothing about the thing under test, for example
                 because the image is not the build it should be
    error        the harness or the test itself broke; this is a bug in bench/
"""

import contextlib
import os
import shutil
import subprocess
import sys
import tempfile
import time
import traceback
from pathlib import Path

from . import OUT, ROOT, SHOTS, pilot
from .serial import TimedOut
from .machine import Machine, MachineGone, SOCKET_PATH_MAX
from .qmp import QmpError

PASSED, FAILED, NOT_TESTED, ERROR = "passed", "failed", "not tested", "error"


class Failed(Exception):
    """A check found something wrong."""


class NotTested(Exception):
    """This run says nothing about what it should test."""


class _Stop(Exception):
    """Unwinds the test after its result is known."""


# What may go wrong inside a check and then simply means: this check failed.
CHECK_FAILURES = (Failed, TimedOut, MachineGone, QmpError)


class Result:
    def __init__(self, test, broken):
        self.test, self.broken = test, broken
        self.status = None
        self.check = None           # number of the check that failed
        self.check_name = None
        self.reason = None
        self.checks = []            # (number, name, passed or failed, seconds)
        self.seconds = 0.0
        self.run_folder = None
        self.shots = []
        self.notes = []             # things worth telling that are no failure
        self.evidence = ""          # for a failure: the last screenshot as text, the newest lines of COM1

    def line(self):
        """The result in one line."""
        name = self.test + (f" with {self.broken}" if self.broken else "")
        if self.status == PASSED:
            return f"{name}: passed ({len(self.checks)} checks, {self.seconds:.0f} s)"
        if self.status == FAILED:
            return f"{name}: FAILED at check {self.check} ({self.check_name})"
        return f"{name}: {self.status.upper()}"

    def as_dict(self):
        return dict(vars(self), shots=[str(shot) for shot in self.shots], run_folder=str(self.run_folder) if self.run_folder else None)

    @classmethod
    def from_dict(cls, values):
        result = cls(values["test"], values["broken"])
        vars(result).update(values)
        return result


class Test:
    """What a test gets: its image, its checks, its PCs, its pictures."""

    def __init__(self, name, image, broken=None, shots_name=None, shots_dir=None, say=print, runs=None):
        self.name, self.image, self.broken = name, Path(image), broken
        self.shots_name = shots_name or (name + (f"-{broken}" if broken else ""))
        # Every picture goes to out/shots/ or a folder below it.
        self.shots_dir = Path(shots_dir) if shots_dir else SHOTS
        if SHOTS.resolve() not in [self.shots_dir.resolve(), *self.shots_dir.resolve().parents]:
            raise ValueError(f"{self.shots_dir} is not under {SHOTS}")
        self.result = Result(name, broken)
        self._say = say
        self._began = time.monotonic()
        self._machines = []
        self._runs = Path(runs) if runs else OUT / "runs"
        self._run_folders = []
        self._check_open = None

    def say(self, text):
        self._say(f"  {time.monotonic() - self._began:6.1f} s  {text}")

    # --- checks -----------------------------------------------------------

    @contextlib.contextmanager
    def check(self, number, name):
        """One numbered check. If it fails, the test ends here and the result names this check."""
        if self._check_open is not None:
            raise RuntimeError(f"check {number} was opened inside check {self._check_open}")
        self._check_open = number
        began = time.monotonic()
        try:
            yield
        except CHECK_FAILURES as problem:
            self.result.checks.append((number, name, FAILED, time.monotonic() - began))
            self.result.status, self.result.check, self.result.check_name = FAILED, number, name
            self.result.reason = str(problem)
            self.say(f"check {number} FAILED  {name}")
            # One more look at the screen, so that the result can show how it was at this moment.
            for machine in self._machines:
                with contextlib.suppress(Exception):
                    machine.screenshot()
            raise _Stop() from None
        finally:
            self._check_open = None
        self.result.checks.append((number, name, PASSED, time.monotonic() - began))
        self.say(f"check {number} passed  {name}")

    def note(self, text):
        """Something worth telling that is no failure."""
        self.result.notes.append(text)
        self.say("note: " + text)

    # --- PCs --------------------------------------------------------------

    def run_folder(self, label="run"):
        """A new, empty folder for one PC. A unix socket in it must have a short path."""
        stamp = f"{self.shots_name}-{time.strftime('%H%M%S')}-{os.getpid()}-{len(self._run_folders)}"
        folder = self._runs / stamp
        if len(str(folder.resolve() / "agent0.sock").encode()) > SOCKET_PATH_MAX:
            folder = Path(tempfile.mkdtemp(prefix="pilot-run-"))
            self.say(f"the run folder would be too deep for a socket; using {folder}")
        folder.mkdir(parents=True, exist_ok=True)
        self._run_folders.append(folder)
        self.result.run_folder = folder
        return folder

    def machine(self, image=None, **options):
        """A PC with fresh copies of the image's disk.img and vars.fd. Not yet switched on."""
        machine = Machine(image or self.image, self.run_folder(), say=self.say, **options)
        self._machines.append(machine)
        return machine

    def switch_on(self, pc, within):
        """Switches a PC on and waits for the kernel's first lines: at most `within` seconds from the start of QEMU.

        This is the start of every run on Pilot OS, because of two rules of
        section 15.8. The kernel's first line must name exactly the broken
        builds that this run asked for: none in a normal run. And a broken
        build that does not get as far as its first lines is not tested, not
        caught: a build that is simply dead must never count as a build whose
        missing protection the test has seen.
        """
        def left():
            return max(0.1, within - pc.since_start())

        asked = [self.broken] if self.broken else []
        try:
            pc.start()
            self.say(f"QEMU started: process {pc.pid}, start {pc.starts}, run folder {show_path(pc.run)}")
            line, found = pc.com1.wait(pilot.FIRST_LINE, left(), what="the kernel's first line")
            builds = pilot.broken_builds(found)
            self.say(f'COM1 after {pc.since_start():.1f} s: "{line.text}"')
            if sorted(builds) != asked:
                if self.broken:
                    raise NotTested(f"the kernel says its broken builds are: {' '.join(builds) or 'none'}. "
                                    f"This is not the build with {self.broken} that should be tested")
                raise Failed(f"the kernel says it is a broken build ({' '.join(builds)}). Such a build must not pass a test")
            pc.com1.wait(pilot.READY, left(), what='the line "kernel ready"')
        except (TimedOut, MachineGone) as problem:
            if self.broken:
                raise NotTested(f"the build with {self.broken} did not get as far as its first lines: {problem}") from None
            raise
        self.say(f'COM1 after {pc.since_start():.1f} s: "kernel ready"')

    # --- the disk ---------------------------------------------------------

    def check_py(self, disk, *arguments):
        """What tools/check.py, the second opinion of section 9.7, says about a disk image: (exit code, text).

        It is a program of its own: its writer has not seen the code that
        writes the disk.
        """
        done = subprocess.run([sys.executable, str(ROOT / "tools" / "check.py"), str(disk), *map(str, arguments)],
                              capture_output=True, text=True, errors="replace", timeout=300)
        return done.returncode, done.stdout + done.stderr

    def look_at_disk(self, pc, *arguments):
        """The same about the disk of a PC that is off."""
        if pc.alive():
            raise RuntimeError("the PC is still on; its disk is changing")
        return self.check_py(pc.run / "disk.img", *arguments)

    def disk_is_right(self, pc):
        """Switches the PC off and lets check.py read the whole disk. Fails if it finds anything wrong or strange."""
        pc.power_cut()
        code, text = self.look_at_disk(pc)
        lines = text.rstrip().splitlines() or [""]
        if code != 0 or lines[-1] != "all is right":
            found = [line for line in lines if line.startswith(("wrong:", "strange:"))] or lines[-5:]
            raise Failed(f"check.py ends with exit code {code} and finds on the disk: " + " / ".join(found[:8]))
        self.say(f"check.py finds nothing wrong on the disk: {next((line for line in lines if line.startswith('record: ')), '')}")
        return text

    # --- pictures ---------------------------------------------------------

    def shot(self, screen, label):
        """Saves a screenshot as PNG under out/shots/. Returns the path."""
        path = screen.save_png(self.shots_dir / f"{self.shots_name}-{label}.png")
        self.result.shots.append(path)
        self.say(f"saved {show_path(path)}")
        return path

    # --- the end ----------------------------------------------------------

    def _close(self, keep):
        last = None
        for machine in self._machines:
            if machine.com1 is not None:
                last = machine
            machine.stop()
        if self.result.status != PASSED and last is not None:
            # What a person needs to see why it failed.
            if last.screen is not None:
                with contextlib.suppress(Exception):
                    self.shot(last.screen, "failed")
            self.result.evidence = "the last screenshot:\n" + (last.screen.dump() if last.screen is not None else "  (none was taken)")
            self.result.evidence += "\nthe newest lines of COM1:\n" + last.com1.tail()
        if not keep:
            for folder in self._run_folders:
                shutil.rmtree(folder, ignore_errors=True)
            self.result.run_folder = None


def show_path(path):
    """A path as people write it: from the root of the repository where it lies inside."""
    try:
        return str(Path(path).resolve().relative_to(ROOT))
    except ValueError:
        return str(path)


def run_test(name, body, image, broken=None, shots_name=None, shots_dir=None, say=print, keep=None):
    """Runs one test body and returns its Result. Never raises for a failure of the thing under test.

    `keep(result)` says whether the run folders are kept. Without it they are
    kept unless the run passed.
    """
    test = Test(name, image, broken=broken, shots_name=shots_name, shots_dir=shots_dir, say=say)
    keep = keep or (lambda result: result.status != PASSED)
    # The picture of an older failure of this test must not lie next to the pictures of this run.
    (test.shots_dir / f"{test.shots_name}-failed.png").unlink(missing_ok=True)
    result = test.result
    try:
        body(test)
        result.status = PASSED
    except _Stop:
        pass
    except NotTested as problem:
        result.status, result.reason = NOT_TESTED, str(problem)
    except KeyboardInterrupt:
        raise
    except Exception:
        # A check must never fail because the test itself broke: that would
        # count a bug in bench/ as a caught broken build.
        result.status, result.reason = ERROR, "the harness or the test itself broke:\n" + traceback.format_exc()
    finally:
        if result.status is None:                       # the harness was told to end in the middle of the run
            result.status, result.reason = ERROR, "the run was cut off"
        result.seconds = time.monotonic() - test._began
        test._close(keep(result))
    return result


def report(result, say=print):
    """Tells a result to a person."""
    say(result.line())
    if result.status != PASSED:
        for line in (result.reason or "").splitlines():
            say("    " + line)
        for line in result.evidence.splitlines():
            say("    " + line)
        if result.run_folder:
            say(f"    the run folder is kept: {show_path(result.run_folder)}")


# ---------------------------------------------------------------------------
# Broken builds
# ---------------------------------------------------------------------------

CAUGHT, NOT_CAUGHT, ELSEWHERE = "caught", "not caught", "not tested"


def judge(result, named_check):
    """The verdict on a run with a broken build: (verdict, one sentence).

    Caught only if the test failed at the check that is named for this broken
    build. A pass means the test cannot see the missing protection. Anything
    else proves nothing either way.
    """
    if result.status == PASSED:
        return NOT_CAUGHT, f"the test passed although {result.broken} is in the build"
    if result.status == FAILED and result.check == named_check:
        return CAUGHT, f"the test failed at check {named_check}, as it must"
    if result.status == FAILED:
        return ELSEWHERE, f"the test failed at check {result.check}, not at the named check {named_check}"
    return ELSEWHERE, f"the run ended as \"{result.status}\": {(result.reason or '').splitlines()[0] if result.reason else 'no reason given'}"


# ---------------------------------------------------------------------------
# Jobs: one run of one test body, and what is expected of it
# ---------------------------------------------------------------------------

class Job:
    """One run: which body of which test module, on which image, and what must come out.

    `expect` is one of
        {"kind": "pass"}
        {"kind": "fail", "check": 2, "words": "..."}      must fail at this check, and the reason must hold the words
        {"kind": "verdict", "named": 2, "verdict": "caught", "words": "..."}   a broken build: what `judge` must say;
                                                          with words, its sentence or the reason must hold them
    `pcs` is how many PCs the body has switched on at the same time, at most.
    `prepare` runs before the job, in the main process, and returns nothing
    or raises with the reason why the job cannot run (a failed build).
    """

    def __init__(self, title, module, function, name, image, expect, broken=None, arguments=None,
                 shots_name=None, shots_dir=None, pcs=1, prepare=None):
        self.title, self.module, self.function, self.name, self.image = title, module, function, name, str(image)
        self.expect, self.broken, self.arguments = expect, broken, arguments or {}
        self.shots_name, self.shots_dir, self.pcs, self.prepare = shots_name, shots_dir, pcs, prepare

    def spec(self):
        """What the process that runs the job needs to know."""
        return {key: value for key, value in vars(self).items() if key not in ("prepare", "title", "pcs")}


def as_expected(result, expect):
    """Did a run end as its job expects? Returns (yes or no, one sentence)."""
    kind = expect["kind"]
    if kind == "pass":
        return result.status == PASSED, result.line()
    if kind == "fail":
        check, words = expect["check"], expect.get("words", "")
        if result.status == FAILED and result.check == check and words in (result.reason or ""):
            return True, f"failed at check {check}, as it must"
        if result.status == FAILED and result.check == check:
            return False, f"failed at check {check}, but for another reason than \"{words}\""
        return False, f"must fail at check {check}, but: {result.line()}"
    verdict, sentence = judge(result, expect["named"])
    # "Not tested" has many causes, and one of them is a harness that broke.
    # A job that expects one cause names it by its words.
    right_cause = expect.get("words", "") in f"{sentence} {result.reason or ''}"
    return verdict == expect["verdict"] and right_cause, f"{verdict}: {sentence}"
