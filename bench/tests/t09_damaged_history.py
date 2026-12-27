"""T09 "a changed, old or cut history is noticed".

First a PC works in two worlds and leaves a disk with many moments. Each of
the next checks takes a fresh copy of that disk, damages it in one way, lets
tools/check.py look at it, and starts a PC with it. The harness finds the
right blocks with its own small reader (harness/history.py).

    1  Two agents do some steps. The disk is right.
    2  One bit in a block that only the present moment of world 0 uses: the PC
       starts with the newest whole moment and says so, and goes on from there.
    3  One bit in a block that only an older moment uses: a normal start. Going
       back to that moment is refused and changes nothing; going back to
       another one works.
    4  One bit in a block that all moments of world 0 share: this world stays
       stopped, the strip says so, and world 1 runs.
    5  One bit in a record block before the last group: THE RECORD IS DAMAGED
       AT BLOCK n. Nothing runs, also after G, and the disk stays as it is.
    6  The copy of the disk from one start earlier: THIS DISK IS OLDER THAN
       THIS PC EXPECTS.
    7  The last five record blocks are gone. The disk alone cannot show that.
       `check.py --code` with the code that the strip showed last says no.
    8  A record of a kind that nobody knows: THIS DISK WAS WRITTEN BY A NEWER
       PILOT OS. Nothing runs, also after G, and the disk stays as it is.
    9  The simulation tools/floorsim does the same with 50 other disks, and
       flips 50 bits of each kind on every one of them.

Which blocks and bits it takes is random. The test prints its seed.

Broken builds: bad_sum does not compare the sums of pages (check 2),
bad_middle takes every bad record block for the end of the record (check 5),
bad_starts does not compare the counters of starts (check 6), bad_newer skips
records of unknown kinds (check 8).

The test builds nothing but floorsim. Build first: python3 tools/build.py test.
"""

import random
import re

import t00_first_light as t00
from harness import floorsim
from harness.agent import Caller, must_be_four_lines
from harness.history import Disk
from harness.machine import copy_sparse, sum_of
from harness.testing import Failed
from t01_start_and_record_code import FIELDS, LAST_SAVES, NO_WARNING, WORLDS, code_of, field, go, start, stop, strip_problem

NAME = "T09"
TITLE = "a changed, old or cut history is noticed"
BUILD = "test"
BROKEN = {"bad_sum": 2, "bad_middle": 5, "bad_starts": 6, "bad_newer": 8}

CHECKS = {
    1: "two agents work, and the disk they leave is right",
    2: "a damaged present moment: the PC starts with the newest whole one and says so",
    3: "a damaged older moment: a normal start, and only going back to that one is refused",
    4: "a damaged block that all moments share: this world stays stopped, the other one runs",
    5: "a damaged record block: the strip names it, nothing runs, and nothing is written",
    6: "the copy from one start earlier: the strip says that the disk is older",
    7: "without the last five record blocks check.py --code misses the code of the strip",
    8: "a record of an unknown kind: a newer Pilot OS, nothing runs, and nothing is written",
    9: "the same with 50 disks and thousands of bits in the simulation",
}

STEPS = 6               # so many files each agent writes, one in each step
ROOM = "/root/t09"
WIPED = 5
UNKNOWN = 200           # a kind of record that nobody knows
OLDER = "THIS DISK IS OLDER THAN THIS PC EXPECTS"
NEWER = "THIS DISK WAS WRITTEN BY A NEWER PILOT OS"
SIMULATED = 50          # disks in floorsim, and it flips 50 bits of each kind on every one


class Base:
    """The disk that the two agents have left, and what is known about it."""

    def __init__(self, pc, files, code):
        self.folder, self.code = pc.run, code
        self.files = files                              # for each world: moment -> how many files there are
        self.disk = Disk(pc.run / "disk.img")

    def uses(self, world):
        """Which moments use a block of the world: block -> set of moments."""
        found = {}
        for number in self.disk.kept[world]:
            for block in self.disk.blocks_of(world, number):
                found.setdefault(block, set()).add(number)
        return found

    def files_at(self, world, moment):
        """How many files the world has at a kept moment."""
        return max((count for at, count in self.files[world].items() if at <= moment), default=0)


def agents_work(t, pc, x):
    """Check 1."""
    start(t, pc, x, starts=1)
    go(pc, x, 1)
    files = []
    for world in WORLDS:
        agent, at = Caller(pc, world), {}
        for n in range(1, STEPS + 1):
            _, moment = agent.run(f"mkdir -p {ROOM}; cd {ROOM}; head -c 20000 /dev/urandom > f{n}; sha256sum f{n} > s{n}")
            at[moment] = n
        agent.close()
        files.append(at)
    stop(pc, x, 1)
    pc.sleep(LAST_SAVES)                                # nothing is written after that
    code = code_of(pc.wait_screen(lambda s: strip_problem(s, x, "STOPPED", 1), 5.0)[0])
    t.disk_is_right(pc)
    return Base(pc, files, code)


def named(t, path, block, words):
    """check.py must call this block damaged, and nothing else on the disk wrong."""
    code, text = t.check_py(path)
    wrong = [line for line in text.splitlines() if line.startswith("wrong:")]
    if code != 1 or len(wrong) != 1 or not re.match(rf"wrong: (?:record )?block {block} .*is damaged: its sum is wrong", wrong[0]):
        raise Failed(f"check.py must name the damaged block {block} and nothing else, but it ends with exit code {code} and says {wrong[:5]}")
    if words not in text:
        raise Failed(f"check.py must also say {words!r}")
    t.say(f"check.py: {wrong[0]}")


def damaged(t, dice, base, choose, words):
    """A PC with a copy of the disk in which one bit of a block has changed. `choose` says yes to the sets of moments that may use it."""
    pc = t.machine(base.folder)
    uses = base.uses(0)
    block = dice.choice(sorted(block for block, moments in uses.items() if choose(moments)))
    bit = dice.randrange(4096 * 8)
    Disk(pc.run / "disk.img").flip(block, bit)
    t.say(f"changed: bit {bit} of block {block}, which {len(uses[block])} of {len(base.disk.kept[0])} moments of world 0 use")
    named(t, pc.run / "disk.img", block, words)
    return pc, uses[block]


def has_files(agent, count):
    """The world must hold the first `count` files, whole, and no other one."""
    said, _ = agent.run(f"cd {ROOM}; ls f*; cat s* | sha256sum -c > /tmp/c 2>&1 || cat /tmp/c")
    if said.split() != [f"f{n}" for n in range(1, count + 1)]:
        raise Failed(f"world {agent.world} must have the first {count} files, all whole, but it says {said!r}")


def present_is_damaged(t, dice, x, base):
    """Check 2."""
    kept, now = sorted(base.disk.kept[0]), base.disk.present[0]
    pc, _ = damaged(t, dice, base, lambda moments: moments == {now}, f"moment {now} is damaged")
    whole = [moment for moment in kept if moment != now][-1]
    screen = start(t, pc, x, starts=2, warning=f"WORLD 0 IS AT {whole}: MOMENT {now} IS DAMAGED")
    if f" moment {whole} " not in field(screen, *FIELDS[0]):
        raise Failed(f"world 0 must start at moment {whole}, but the strip shows {field(screen, *FIELDS[0])!r}")
    t.shot(screen, "2-present-damaged")
    go(pc, x, 2)
    for world, moment in ((0, whole), (1, base.disk.present[1])):
        has_files(Caller(pc, world).hears_of_the_start(), base.files_at(world, moment))
    pc.power_cut()
    t.say(f"world 0 goes on from moment {whole}; the strip says {field(screen, 1, 80, 127)!r}")


def older_is_damaged(t, dice, x, base):
    """Check 3."""
    # The end of a step in the middle, so that there are files to lose and to get back.
    bad = dice.choice(sorted(moment for moment, count in base.files[0].items() if 2 <= count < STEPS))
    pc, _ = damaged(t, dice, base, lambda moments: moments == {bad}, "")
    start(t, pc, x, starts=2)
    go(pc, x, 2)
    agent = Caller(pc, 0).hears_of_the_start()
    has_files(agent, STEPS)
    text = agent.bad("back", to=bad, note="to a moment that is damaged")
    must_be_four_lines(text)
    if f"moment {bad} is damaged on the disk" not in text:
        raise Failed(f"going back to the damaged moment {bad} must be refused with that reason, but the answer is {text!r}")
    has_files(agent, STEPS)
    good = max(moment for moment in base.files[0] if moment < bad)
    agent.good("back", to=good, note="to a whole moment")
    has_files(agent, base.files[0][good])
    pc.power_cut()
    t.say(f"back to moment {bad} is refused: {text.splitlines()[1]!r}; back to moment {good} works")


def all_are_damaged(t, dice, x, base):
    """Check 4."""
    every = set(base.disk.kept[0])
    pc, _ = damaged(t, dice, base, lambda moments: moments == every, "WORLD 0 IS DAMAGED")
    t00.start(t, pc, x, starts=2)

    def problem(screen):
        if (said := field(screen, 1, 80, 127)) != "WORLD 0 IS DAMAGED":
            return f"the warning must be 'WORLD 0 IS DAMAGED', but it is {said!r}"
        if (said := field(screen, *FIELDS[0])) != "world 0 empty":
            return f"world 0 must be empty, but the strip shows {said!r}"
        return None if " moment " in field(screen, *FIELDS[1]) else "world 1 is not loaded"

    screen, _ = pc.wait_screen(problem, 10.0)
    t.shot(screen, "4-world-damaged")
    go(pc, x, 2)
    must_be_four_lines(why := Caller(pc, 0).bad("run", cmd="echo hi"))
    has_files(Caller(pc, 1).hears_of_the_start(), STEPS)
    pc.wait_screen(problem, 1.0)
    pc.power_cut()
    t.say(f"world 1 works; a command for world 0 is refused: {why.splitlines()[1]!r}")


def nothing_runs(t, x, pc, starts, warning, shot):
    """The PC must show this warning, run nothing also after G, and write nothing."""
    before = sum_of(pc.run / "disk.img")
    t00.start(t, pc, x, starts)

    def problem(screen):
        if problem := t00.strip_problem(screen, x, "STOPPED", starts):
            return problem
        said = [field(screen, 1, 80, 127), field(screen, 1, 0, 31), *(field(screen, *place) for place in FIELDS)]
        wanted = [warning, "no record", "world 0 empty", "world 1 empty"]
        return None if said == wanted else f"the strip must show {wanted}, but it shows {said}"

    screen, _ = pc.wait_screen(problem, 10.0)
    t.shot(screen, shot)
    pc.press("g")
    pc.sleep(3.0)
    if wrong := problem(pc.screenshot()):
        raise Failed(f"3 s after the key G: {wrong}")
    pc.power_cut()
    if sum_of(pc.run / "disk.img") != before:
        raise Failed("the PC has changed the disk, although it must not write a single byte")
    t.say(f"the strip says {warning!r}, G does nothing, and not one byte of the disk has changed")


def record_is_damaged(t, dice, x, base):
    """Check 5."""
    pc = t.machine(base.folder)
    disk = Disk(pc.run / "disk.img")
    n, bit = dice.randrange(disk.records[-1].group), dice.randrange(4096 * 8)
    disk.flip(disk.rec_start + n, bit)
    t.say(f"changed: bit {bit} of record block {n}; the last group begins at {disk.records[-1].group}")
    warning = f"THE RECORD IS DAMAGED AT BLOCK {n}"
    named(t, pc.run / "disk.img", n, warning)
    nothing_runs(t, x, pc, 2, warning, "5-record-damaged")


def disk_is_older(t, x, base):
    """Check 6."""
    pc = t.machine(base.folder)
    start(t, pc, x, starts=2)
    pc.power_cut()
    copy_sparse(base.folder / "disk.img", pc.run / "disk.img")
    screen = start(t, pc, x, starts=3, warning=OLDER)
    t.shot(screen, "6-older-disk")
    pc.power_cut()
    # The next start knows that disk again.
    start(t, pc, x, starts=4, warning=NO_WARNING)
    t.disk_is_right(pc)
    t.say(f"the strip said {OLDER!r}, and nothing more at the start after that")


def end_is_gone(t, base):
    """Check 7."""
    copy = base.folder / "wiped.img"
    copy_sparse(base.folder / "disk.img", copy)
    code, text = t.check_py(copy, "--code", base.code)
    if code != 0 or not text.startswith("yes"):
        raise Failed(f"check.py must find the code {base.code} of the strip on the whole disk, but it says {text!r}")
    Disk(copy).wipe(WIPED)
    code, text = t.check_py(copy, "--code", base.code)
    if code != 1 or not text.startswith("no"):
        raise Failed(f"without the last {WIPED} record blocks check.py must miss the code {base.code}, but it ends with exit code {code} and says {text!r}")
    t.say(f"check.py --code {base.code}: {text.splitlines()[0]}")


def disk_is_newer(t, x, base):
    """Check 8."""
    pc = t.machine(base.folder)
    Disk(pc.run / "disk.img").add(UNKNOWN, b"from the future")
    code, text = t.check_py(pc.run / "disk.img")
    if str(UNKNOWN) not in text or NEWER not in text:
        raise Failed(f"check.py must report the record of kind {UNKNOWN}, but it ends with exit code {code} and says {text[-600:]!r}")
    nothing_runs(t, x, pc, 2, NEWER, "8-newer-disk")


def run(t, seed):
    x = t00.TABLE
    dice = random.Random(seed)
    t.say(f"seed {seed}; the same choices again: --seed {seed}")
    with t.check(1, CHECKS[1]):
        base = agents_work(t, t.machine(), x)
    with t.check(2, CHECKS[2]):
        present_is_damaged(t, dice, x, base)
    with t.check(3, CHECKS[3]):
        older_is_damaged(t, dice, x, base)
    with t.check(4, CHECKS[4]):
        all_are_damaged(t, dice, x, base)
    with t.check(5, CHECKS[5]):
        record_is_damaged(t, dice, x, base)
    with t.check(6, CHECKS[6]):
        disk_is_older(t, x, base)
    with t.check(7, CHECKS[7]):
        end_is_gone(t, base)
    with t.check(8, CHECKS[8]):
        disk_is_newer(t, x, base)
    with t.check(9, CHECKS[9]):
        floorsim.finds_nothing(t, "damage", SIMULATED, seed)
