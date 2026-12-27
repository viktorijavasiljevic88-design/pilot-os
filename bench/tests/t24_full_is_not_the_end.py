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
    4  A program in world 1 reads from the server notes, again and again. The
       strip warns. At 90% of the part of world 1 the door lets no new read
       out. World 1 does small steps, until its part is full. Then it stops,
       and the agent and the strip say why. World 0 still reads and is saved.
    5  F12, a power cut, a start and G: all of that still works.
    6  World 0 reads on and is saved. World 1 stops again, because nothing of
       it can be saved. The owner puts it back to its first step: also that
       has room. The record holds the stop, the start, the G and the way back,
       and world 1 has filled its 45% and no more.

Broken builds: bad_room drops no moments before a save, so a save fails at
check 1. bad_share lets a world use the whole record area: then world 0 has no
room to save its read, at check 4.

The test builds nothing. Build first: python3 tools/build.py full.
"""

import collections
import re

import t00_first_light as t00
from _outside import Site, in_the_world
from harness.agent import Caller, must_be_four_lines
from harness.history import Disk, Fields
from harness.testing import Failed
from t01_start_and_record_code import FIELDS, LOADED, WORLDS, field, go, start, stop

NAME = "T24"
TITLE = "full is not the end"
BUILD = "full"
BROKEN = {"bad_room": 1, "bad_share": 4}

CHECKS = {
    1: "world 1 writes 50 MB anew in each of 40 steps, and every step gets its moment",
    2: "world 1 goes back one step and has the memory of that step",
    3: "the first moment of world 1 and the newest 20 of world 0 are still there, and the disk is right",
    4: "world 1 fills its part of the record: at 90% it reads no more, at 100% it stops; world 0 still reads",
    5: "F12, a power cut, a start and G still work",
    6: "world 0 reads on, the owner puts world 1 back, and each has used only its own part of the record",
}

BEFORE = 25             # steps of world 0 before world 1 begins
BIG = 40                # steps of world 1
MEGABYTES = 50
NEWEST = 20             # the newest moments that every world keeps (9.6)
SHARE = 0.45            # of the record area, for each world
MOST = 600              # more reads or steps than the record area has blocks
CLOSED = 0.90           # of its share: from here on a world reads and sends no more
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


def says_full(pc, limit):
    """Waits until the strip says that world 1 is stopped, and why. Gives the picture."""
    def problem(screen):
        shown = field(screen, 1, 80, 127)
        return None if shown == FULL else f"the strip must say {FULL!r}, but it says {shown!r}"
    return pc.wait_screen(problem, limit)[0]


def reads(agent, n):
    """World 0 reads from notes, and gets its answer."""
    if f'"got": "GET /zero-{n} HTTP/1.1"' not in (text := in_the_world(agent, f"wget -qO- http://notes.test/zero-{n}")):
        raise Failed(f"world 0 must still read, but it gets {text!r}")


def fill(t, s, pc):
    """Check 4. Gives the first moment that world 1 has made, and how many reads have left."""
    other, agent = s.begin([])
    other.run("echo before > /root/log")
    _, first = agent.run("echo first > /root/log")
    text = in_the_world(agent, f"i=0; while [ $i -lt {MOST} ]; do i=$((i+1)); wget -q -O /dev/null http://notes.test/$i || break; done; echo stopped at $i",
                        seconds=300, limit=320.0)
    stopped = re.search(r"^stopped at (\d+)$", text, re.MULTILINE)
    if not stopped or "this world has used 90% of its part of the record" not in text:
        raise Failed(f"the door must refuse a read when 90% of the part are used, and say so, but the program says {text!r}")
    left = int(stopped.group(1)) - 1
    if len(s.bank.requests) != left:
        raise Failed(f"{left} reads had an answer, but the server has {len(s.bank.requests)} requests")
    warned = field(pc.screenshot(), 1, 80, 127)
    if not re.fullmatch(r"WORLD 1 HAS USED 9\d% OF ITS RECORD", warned):
        raise Failed(f"the strip must warn that world 1 has used more than 90% of its record, but it says {warned!r}")
    for n in range(1, MOST + 1):
        text, error, _ = agent.call("run", cmd=f"echo {n} >> /root/log")
        if error:
            break
    else:
        raise Failed(f"world 1 has done {MOST} steps, and nobody stopped it")
    must_be_four_lines(text)
    if "no moment could be kept after it: the part of world 1 in the record is used up" not in text:
        raise Failed(f"the agent must hear that its step ended and could not be kept, and why, but it hears {text!r}")
    says_full(pc, 5.0)
    if "used up its part of the record" not in (again := agent.bad("run", cmd="echo more")):
        raise Failed(f"the next command must be refused for that reason, but the answer is {again!r}")
    reads(other, 1)
    t.say(f"after {left} reads the door let out no more, and the strip said {warned!r}; small step {n} was refused: {text.splitlines()[1]!r}")
    return first, left


def starts_again(t, pc, x):
    """Check 5. Gives the agent of world 0."""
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
    agent = Caller(pc, 0).hears_of_the_start()
    said, _ = agent.run("echo after >> /root/log; cat /root/log")
    if said.split() != ["before", "after"]:
        raise Failed(f"world 0 must go on where it was, but its file holds {said!r}")
    t.say("the second start and G work, and world 0 works on")
    return agent


def own_part(t, s, pc, agent, first, left):
    """Check 6."""
    # After the start world 1 runs until its next save finds no room.
    other = Caller(pc, 1).hears_of_the_start()
    if "the part of world 1 in the record is used up" not in (text := other.bad("run", cmd="echo more")):
        raise Failed(f"world 1 has no room in the record any more, so its next step cannot be kept, but its agent hears {text!r}")
    t.shot(says_full(pc, 15.0), "6-record-full")
    moments = [agent.run(f"echo {n} >> /root/after; tail -n 1 /root/after")[1] for n in range(5)]
    if len(set(moments)) != 5:
        raise Failed(f"every step of world 0 must be saved, but the moments are {moments}")
    reads(agent, 2)
    s.owner.back(1, first)
    says_full(pc, 15.0)                                 # it was loaded, and its next save finds no room again
    t.disk_is_right(pc)
    disk = Disk(pc.run / "disk.img")
    owner = []
    for record in disk.records:
        if record.kind in ("BOOT", "GO", "STOP"):
            owner.append(record.kind)
        elif record.kind == "BACK":
            world, to, _, by = Fields(record.body).take("BIIB")
            if by == 2:                                 # not a start, not an agent
                owner.append(f"world {world} back to {to}")
    if owner != ["BOOT", "GO", "STOP", "BOOT", "GO", f"world 1 back to {first}"]:
        raise Failed(f"the record must hold BOOT GO STOP BOOT GO, and world 1 back to {first} by the owner, but it holds {', '.join(owner)}")
    # Each group belongs to one world or to the floor, and fills whole blocks.
    groups = {record.group: record.who for record in disk.records}
    ends = sorted(groups)[1:] + [disk.used]
    used, at_the_last_read = collections.Counter(), 0
    last_read = max(record.group for record in disk.records if record.kind == "READ" and record.who == 1)
    for group, end in zip(sorted(groups), ends):
        if group == last_read:
            at_the_last_read = used[1]
        used[groups[group]] += end - group
    share = int(disk.rec_blocks * SHARE)
    if not CLOSED * share - 3 <= at_the_last_read < CLOSED * share:
        raise Failed(f"the last read of world 1 must leave just before {CLOSED:.0%} of its {share} record blocks are used, but it left at {at_the_last_read}")
    if not share - 2 <= used[1] <= share:
        raise Failed(f"world 1 may use {share} of the {disk.rec_blocks} record blocks and must have used them, but it has used {used[1]}")
    t.say(f"world 1 has used {used[1]} of its {share} record blocks, most of them for {left} reads, world 0 has used {used[0]}; the record: {', '.join(owner)}")


def run(t):
    x = t00.TABLE
    pc = t.machine()
    with t.check(1, CHECKS[1]):
        agent, written = write_anew(t, pc, x)
    with t.check(2, CHECKS[2]):
        one_step_back(t, agent, written)
    with t.check(3, CHECKS[3]):
        still_there(t, pc, written)
    with Site(t) as s:
        with t.check(4, CHECKS[4]):
            first, left = fill(t, s, s.pc)
        with t.check(5, CHECKS[5]):
            agent = starts_again(t, s.pc, x)
        with t.check(6, CHECKS[6]):
            own_part(t, s, s.pc, agent, first, left)
