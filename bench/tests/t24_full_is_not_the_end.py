"""T24 "full is not the end": neither many moments nor a full record stop the PC.

The image out/full/ holds two worlds of 64 MB with BusyBox. Each world has
room for the pages of about seven whole worlds, and the record area has only
2 MB: 512 blocks, 230 of them for each world. Two fresh PCs:

  (a)
    1  World 0 does 25 steps. Then world 1 writes 50 MB of its memory anew in
       each of 40 steps. That is everything that its kernel leaves free. Every
       step gets its moment, although there is room for seven at most.
    2  World 1 goes back one step and has the memory of that step.
    3  The power fails. On the disk world 1 still has its first moment, and
       world 0 its newest 20. check.py finds nothing wrong.
  (b)
    4  World 1 does small steps until its part of the record is full. From 70%
       on the strip warns. Then world 1 stops, and the agent and the strip say
       why.
    5  F12, a power cut, a start and G: all of that still works.
    6  World 0 works on and is saved. World 1 stays stopped. The record holds
       the stop, the start and the G, and world 1 has filled its 45% and no more.

Broken builds: bad_room drops no moments before a save, so a save fails at
check 1. bad_share lets a world use the whole record area: then the start
finds no room for its own record, at check 5.

NOT HERE YET, because the senders, the network and the keys of the screen are
not built: in (b) world 1 fills its part with what it reads from a server, and
is refused at 90% of it; and the owner puts world 1 back to an older moment.

The test builds nothing. Build first: python3 tools/build.py full.
"""

import collections
import re

import t00_first_light as t00
from harness.agent import Caller, must_be_four_lines
from harness.history import Disk
from harness.testing import Failed
from t01_start_and_record_code import FIELDS, LOADED, WORLDS, field, go, start, stop

NAME = "T24"
TITLE = "full is not the end"
BUILD = "full"
BROKEN = {"bad_room": 1, "bad_share": 5}

CHECKS = {
    1: "world 1 writes 50 MB anew in each of 40 steps, and every step gets its moment",
    2: "world 1 goes back one step and has the memory of that step",
    3: "the first moment of world 1 and the newest 20 of world 0 are still there, and the disk is right",
    4: "world 1 fills its part of the record: the strip warns, then this world stops and says why",
    5: "F12, a power cut, a start and G still work",
    6: "world 0 works on, world 1 stays stopped, and each has used only its own part of the record",
}

BEFORE = 25             # steps of world 0 before world 1 begins
BIG = 40                # steps of world 1
MEGABYTES = 50
NEWEST = 20             # the newest moments that every world keeps (9.6)
SHARE = 0.45            # of the record area, for each world
MOST = 600              # more steps than the record area has blocks
FULL = "WORLD 1 IS STOPPED: ITS RECORD IS FULL"


def write_anew(t, pc, x):
    """Check 1. Gives the agent of world 1 and what it has written: moment -> (step, sum of the end of the file)."""
    start(t, pc, x, starts=1)
    go(pc, x, 1)
    other = Caller(pc, 0)
    for n in range(1, BEFORE + 1):
        other.run(f"echo {n} >> /root/log")
    agent, written = Caller(pc, 1), {}
    for n in range(1, BIG + 1):
        said, moment = agent.run(f"dd if=/dev/urandom of=/root/big bs=1M count={MEGABYTES} 2>/dev/null; echo {n} > /root/n; "
                                 "wc -c < /root/big; tail -c 100000 /root/big | sha256sum", limit=60.0)
        size, seen, _ = said.split()
        if int(size) != MEGABYTES << 20:
            raise Failed(f"step {n} must have written {MEGABYTES} MB, but the file has {size} bytes")
        written[moment] = (n, seen)
    if len(written) != BIG:
        raise Failed(f"{BIG} steps must have {BIG} moments, but they have {len(written)}")
    t.say(f"{BIG} steps of {MEGABYTES} MB, with the moments {min(written)} to {max(written)}")
    return agent, written


def one_step_back(t, agent, written):
    """Check 2."""
    before = sorted(written)[-2]
    agent.good("back", to=before, note="one step", limit=60.0)
    said, _ = agent.run("cat /root/n; tail -c 100000 /root/big | sha256sum")
    if tuple(said.split()[:2]) != (str(written[before][0]), written[before][1]):
        raise Failed(f"at moment {before} world 1 had finished step {written[before][0]}, but after going back it says {said!r}")
    t.say(f"back at moment {before}, the end of step {written[before][0]}")


def still_there(t, pc, written):
    """Check 3."""
    t.disk_is_right(pc)
    disk = Disk(pc.run / "disk.img")
    made = [int.from_bytes(record.body[1:5], "little") for record in disk.records if record.kind == "MOMENT" and record.body[0] == 0]
    if not set(sorted(made)[-NEWEST:]) <= set(disk.kept[0]):
        raise Failed(f"world 0 must still have its newest {NEWEST} moments, but of {len(made)} it has only {sorted(disk.kept[0])}")
    if 0 not in disk.kept[1]:
        raise Failed(f"the first moment of world 1 must still be there, but it has only {sorted(disk.kept[1])}")
    big = sorted(set(written) & set(disk.kept[1]))
    if len(big) == BIG:
        raise Failed(f"all {BIG} big moments are still there, so the disk was never full. This test shows nothing")
    t.say(f"world 0 has {len(disk.kept[0])} of its {len(made)} moments; world 1 has its first one and the big ones {big}")


def fill(t, pc, x):
    """Check 4. Gives how many steps world 1 has done."""
    start(t, pc, x, starts=1)
    go(pc, x, 1)
    Caller(pc, 0).run("echo before > /root/log")
    agent, warned = Caller(pc, 1), None
    for n in range(1, MOST + 1):
        text, error, _ = agent.call("run", cmd=f"echo {n} >> /root/log")
        if error:
            break
        if n % 20 == 0 and warned is None:
            said = field(pc.screenshot(), 1, 80, 127)
            warned = (n, said) if re.fullmatch(r"WORLD 1 HAS USED [789]\d% OF ITS RECORD", said) else None
    else:
        raise Failed(f"world 1 has done {MOST} steps, and nobody stopped it")
    must_be_four_lines(text)
    if "no moment could be kept after it: the part of world 1 in the record is used up" not in text:
        raise Failed(f"the agent must hear that its step ended and could not be kept, and why, but it hears {text!r}")
    if warned is None:
        raise Failed("the strip must warn that world 1 has used 70% or more of its record before that is full")
    pc.wait_screen(lambda s: None if field(s, 1, 80, 127) == FULL else f"the strip must say {FULL!r}, but it says {field(s, 1, 80, 127)!r}", 5.0)
    if "used up its part of the record" not in (again := agent.bad("run", cmd="echo more")):
        raise Failed(f"the next command must be refused for that reason, but the answer is {again!r}")
    t.say(f"after {warned[0]} steps the strip said {warned[1]!r}; step {n} was refused: {text.splitlines()[1]!r}")
    return n - 1


def starts_again(t, pc, x):
    """Check 5."""
    stop(pc, x, 1)
    pc.sleep(1.0)                                       # the record STOP
    pc.power_cut()
    t00.start(t, pc, x, starts=2)

    def problem(screen):
        shown = [field(screen, *place) for place in FIELDS]
        if not all(re.fullmatch(rf"world {world} running .* ago", text) for world, text in zip(WORLDS, shown)):
            return f"both worlds must be loaded, but the strip shows {shown} and {field(screen, 1, 80, 127)!r}"
        return None

    pc.wait_screen(problem, LOADED)
    go(pc, x, 2)
    said, _ = Caller(pc, 0).hears_of_the_start().run("echo after >> /root/log; cat /root/log")
    if said.split() != ["before", "after"]:
        raise Failed(f"world 0 must go on where it was, but its file holds {said!r}")
    t.say("the second start and G work, and world 0 works on")


def own_part(t, pc, x, steps):
    """Check 6."""
    # After the start world 1 runs until its next save finds no room.
    other = Caller(pc, 1).hears_of_the_start()
    if "the part of world 1 in the record is used up" not in (text := other.bad("run", cmd="echo more")):
        raise Failed(f"world 1 has no room in the record any more, so its next step cannot be kept, but its agent hears {text!r}")
    screen, _ = pc.wait_screen(lambda s: None if field(s, 1, 80, 127) == FULL else f"the strip must say {FULL!r}, but it says {field(s, 1, 80, 127)!r}", 15.0)
    t.shot(screen, "6-record-full")
    agent = Caller(pc, 0)
    moments = [agent.run(f"echo {n} >> /root/after; tail -n 1 /root/after")[1] for n in range(5)]
    if len(set(moments)) != 5:
        raise Failed(f"every step of world 0 must be saved, but the moments are {moments}")
    t.disk_is_right(pc)
    disk = Disk(pc.run / "disk.img")
    owner = [kind for kind in disk.kinds() if kind in ("BOOT", "GO", "STOP")]
    if owner != ["BOOT", "GO", "STOP", "BOOT", "GO"]:
        raise Failed(f"the record must hold BOOT GO STOP BOOT GO, but it holds {' '.join(owner)}")
    # Each group belongs to one world or to the floor, and fills whole blocks.
    groups = {record.group: record.who for record in disk.records}
    ends = sorted(groups)[1:] + [disk.used]
    used = collections.Counter()
    for group, end in zip(sorted(groups), ends):
        used[groups[group]] += end - group
    share = int(disk.rec_blocks * SHARE)
    if not share - 2 <= used[1] <= share:
        raise Failed(f"world 1 may use {share} of the {disk.rec_blocks} record blocks and must have used them, but it has used {used[1]}")
    t.say(f"world 1 has used {used[1]} of its {share} record blocks after {steps} steps, world 0 has used {used[0]}; the record: {' '.join(owner)}")


def run(t):
    x = t00.TABLE
    pc = t.machine()
    with t.check(1, CHECKS[1]):
        agent, written = write_anew(t, pc, x)
    with t.check(2, CHECKS[2]):
        one_step_back(t, agent, written)
    with t.check(3, CHECKS[3]):
        still_there(t, pc, written)
    pc = t.machine()
    with t.check(4, CHECKS[4]):
        steps = fill(t, pc, x)
    with t.check(5, CHECKS[5]):
        starts_again(t, pc, x)
    with t.check(6, CHECKS[6]):
        own_part(t, pc, x, steps)
