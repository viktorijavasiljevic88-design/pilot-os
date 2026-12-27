"""T10 "power cuts": what an agent has heard of is on the disk, whenever the power fails.

    1  The simulation tools/floorsim: at least 2,000 power cuts at random
       moments. Its disk loses a random part of what was not flushed, and
       writes one block only half. No fault may be found.
    2  20 times in QEMU: an agent in each world does one step after another,
       and now and then goes back. QEMU is killed at a random moment, in some
       rounds while the PC is still starting. After every cut check.py finds
       nothing wrong, and everything that an agent has got an answer for is in
       the record. After the next start each world is where its agent has left
       it, or one step further: the step whose answer did not come any more.
       The strip warns of an older disk only if a start was cut before it was
       in the record.
    3  Every finished step has made the disk flush at least twice.

QEMU keeps every write that it has taken, also when it is killed. So check 2
shows that the PC goes on after a cut at any moment, and only check 1 shows
that nothing is told before it is safe.

The moments are random. The test prints its seed. The same seed gives the same
plan, but not the same run: the clock of this computer decides, too.

Broken builds: bad_flush1 skips the flush between pages and record, bad_flush2
the one before the answer, bad_early_free uses freed blocks before THIN is on
the disk. All of them must fail at check 1.

The test builds nothing but floorsim. Build first: python3 tools/build.py test.
"""

import random
import re
import struct
import threading

import t00_first_light as t00
from harness import floorsim
from harness.agent import Caller, Gone
from harness.history import Disk
from harness.testing import Failed
from t01_start_and_record_code import FIELDS, LOADED, NO_WARNING, WORLDS, field, go
from t09_damaged_history import OLDER

NAME = "T10"
TITLE = "power cuts"
BUILD = "test"
BROKEN = {"bad_flush1": 1, "bad_flush2": 1, "bad_early_free": 1}

CHECKS = {
    1: "2,000 power cuts in the simulation, and nothing that was confirmed is lost",
    2: "20 times killed in the middle of the work: the disk is right, and every world goes on where its agent left it",
    3: "every finished step was flushed at least twice",
}

SIMULATED = 400         # runs of floorsim, with 5 to 11 power cuts each
CUTS = 2000
ROUNDS = 20
LONGEST = 3.0           # the power fails at most so many seconds after G, or after the start of QEMU
LOG = "/root/t10"


class World:
    """One world over all power cuts: what its agent has seen, and what must be true of the world."""

    def __init__(self, number, dice):
        self.number, self.dice = number, dice
        self.log = []                   # the numbers that must stand in the file LOG now
        self.at = {}                    # moment -> what stood there then
        self.count = 0                  # how many steps the agent has asked for
        self.seen = []                  # a text of each step with an answer: it must be in the record
        self.open = None                # the log after the step whose answer is still to come
        self.problem = None

    def comes_back(self, pc, first):
        """After a start: the agent looks where its world is. Then it works in a thread."""
        self.agent = Caller(pc, self.number)
        if not first:
            self.agent.hears_of_the_start()
        said, moment = self.agent.run(f"cat {LOG} 2>/dev/null || :")
        found = [int(word) for word in said.split()]
        if found not in (self.log, self.open):
            raise Failed(f"world {self.number} must stand at {tail(self.log)}" + (f" or {tail(self.open)}" if self.open is not None else "")
                         + f" after the power cut, but it stands at {tail(found)}")
        further = found != self.log
        self.log, self.open = found, None
        self.at[moment] = found
        self.agent.pc = Still           # from here on only the thread uses this connection
        self.thread = threading.Thread(target=self.work, daemon=True)
        return further

    def work(self):
        try:
            while True:
                self.count += 1
                if len(self.at) > 3 and self.dice.random() < 0.1:
                    to = self.dice.choice(sorted(self.at)[-8:])
                    mark, self.open = f"back-{self.number}-{self.count}", self.at[to]
                    _, moment = self.agent.good("back", to=to, note=mark)
                else:
                    mark, self.open = f"echo {self.count} >> {LOG}", self.log + [self.count]
                    _, moment = self.agent.run(f"{mark}; head -c 30000 /dev/urandom > /root/big")
                self.log, self.open = self.open, None
                self.at[moment] = self.log
                self.seen.append(mark)
        except (Gone, OSError):
            pass                        # the power has failed
        except Failed as problem:
            self.problem = problem


class Still:
    """In the place of the PC for an agent in a thread: whether QEMU still runs is asked by the main thread."""

    @staticmethod
    def check():
        pass


def tail(log):
    return f"{len(log)} numbers, the last ones {log[-4:]}" if log else "no number"


def comes_up(t, pc, x):
    """Starts the PC and waits until both worlds are loaded. Gives the number of this start, and whether the strip warns of an older disk."""
    booted = [struct.unpack_from("<Q", record.body)[0] for record in Disk(pc.run / "disk.img").records if record.kind == "BOOT"]
    t.switch_on(pc, x.START_LIMIT)

    def problem(screen):
        shown = [field(screen, *place) for place in FIELDS]
        return None if all(" moment " in text for text in shown) else f"the strip must show both worlds, but it shows {shown}"

    screen, _ = pc.wait_screen(problem, LOADED)
    starts = int(re.fullmatch(r"start (\d+) *", screen.text(*x.START)).group(1))
    if problem := t00.strip_problem(screen, x, "STOPPED", starts):
        raise Failed(problem)
    if starts <= max(booted, default=0):
        raise Failed(f"the starts must go up, but after start {booted[-1]} comes start {starts}")
    # A start that was cut before it was in the record has counted all the same (9.5, point 6).
    older, said = bool(booted) and starts > booted[-1] + 1, field(screen, 1, 80, 127)
    if said != (OLDER if older else NO_WARNING):
        raise Failed(f"this is start {starts}, and the last one in the record is {booted[-1:]}, but the strip says {said!r}")
    return starts, older


def is_right(t, pc, worlds):
    """After a power cut: check.py is content, and every step that an agent has seen is in the record."""
    code, text = t.look_at_disk(pc)
    if code != 0 or text.rstrip().splitlines()[-1] != "all is right":
        found = [line for line in text.splitlines() if line.startswith(("wrong:", "strange:"))]
        raise Failed(f"after the power cut check.py ends with exit code {code} and finds {found[:5]}")
    bodies = {world.number: b"\n".join(record.body for record in Disk(pc.run / "disk.img").records
                                       if record.kind in ("STEP", "BACK") and is_of(record, world.number)) + b"\n" for world in worlds}
    for world in worlds:
        if world.problem:
            raise world.problem
        for mark in world.seen:
            if not re.search(re.escape(mark.encode()) + rb"(?!\d)", bodies[world.number]):
                raise Failed(f"the agent of world {world.number} has got an answer for {mark!r}, but the record does not hold it")


def is_of(record, world):
    """STEP has the number of the step before its world, BACK begins with the world (9.1)."""
    return record.body[4 if record.kind == "STEP" else 0] == world


def cuts(t, x, dice):
    """Check 2. Gives the finished steps and the flushes, summed over all rounds."""
    pc = t.machine()
    worlds = [World(number, random.Random(dice.random())) for number in WORLDS]
    finished = flushed = further = early = warned = 0
    for number in range(1, ROUNDS + 1):
        when = dice.uniform(0.0, LONGEST)
        if number % 5 == 0:                             # cut while the PC starts
            pc.start()
            pc.sleep(when)
            pc.power_cut()
            early += 1
            is_right(t, pc, worlds)
            continue
        starts, older = comes_up(t, pc, x)
        warned += older
        go(pc, x, starts)
        further += sum(world.comes_back(pc, first=number == 1) for world in worlds)
        before, done = pc.flushes(), sum(len(world.seen) for world in worlds)
        for world in worlds:
            world.thread.start()
        pc.sleep(when)
        # First what the agents have seen, then the flushes: never the other way round.
        finished += sum(len(world.seen) for world in worlds) - done
        flushed += pc.flushes() - before
        pc.power_cut()
        for world in worlds:
            world.thread.join(5.0)
        is_right(t, pc, worlds)
    starts, older = comes_up(t, pc, x)
    go(pc, x, starts)
    further += sum(world.comes_back(pc, first=False) for world in worlds)
    t.disk_is_right(pc)
    t.say(f"{ROUNDS} power cuts, {early} of them while the PC was starting; the agents have seen the end of {sum(len(world.seen) for world in worlds)} steps, "
          f"and all are in the record; {further} times a world was one step further than its agent knew; the strip warned {warned + older} times that a start was cut")
    return finished, flushed


def run(t, seed):
    x = t00.TABLE
    t.say(f"seed {seed}; the same plan again: --seed {seed}")
    with t.check(1, CHECKS[1]):
        text = floorsim.finds_nothing(t, "cuts", SIMULATED, seed)
        if int(re.match(r"(\d+) power cuts", text).group(1)) < CUTS:
            raise Failed(f"at least {CUTS} power cuts are wanted, but floorsim says {text.splitlines()[0]!r}")
    with t.check(2, CHECKS[2]):
        finished, flushed = cuts(t, x, random.Random(seed))
    with t.check(3, CHECKS[3]):
        if flushed < 2 * finished or not finished:
            raise Failed(f"{finished} steps were finished, but the disk was flushed only {flushed} times")
        t.say(f"{finished} finished steps, {flushed} flushes")
