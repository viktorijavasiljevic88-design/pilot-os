"""T08 "no record, no run": when the disk stops answering, the worlds stop by themselves.

The image out/test/ holds two worlds with BusyBox. In both a program counts.
The harness reads the counters out of the memory of the PC. Then the disk
takes no write any more ("the brake", 15.3). History hangs in the save of a
command, so it cannot pause the other world: only the lease of that world can
stop it. One numbered check for each point:

    1  Both counters move, and history has just saved both worlds by the timer.
    2  The brake is on, and an agent asks for `echo` in world 0. World 1 goes
       on, because its lease is good for some time. 35 s after the brake both
       counters stand still.
    3  Until 60 s nothing moves, and the agent has no answer: the step is not
       on the disk, so nobody may hear that it is done. The PC still lives:
       its clock goes on.
    4  The disk works again. The answer comes, and it comes once. Both
       counters go on, and the next command works.
    5  check.py finds nothing wrong. The step is in the record once.

The broken build bad_lease lets a world run without a lease. It must fail at
check 2.

NOT HERE YET, because the senders and the network are not built: the agent
asks for a free send instead, the server gets no request while the brake is
on, and one afterwards.

The test builds nothing. Build first: python3 tools/build.py test.
"""

import re
import time

import t00_first_light as t00
from harness import busy
from harness.agent import Caller, output
from harness.history import Disk
from harness.testing import Failed
from t01_start_and_record_code import FIELDS, WORLDS, field, go, start, strip_problem

NAME = "T08"
TITLE = "no record, no run"
BUILD = "test"
BROKEN = {"bad_lease": 2}

CHECKS = {
    1: "both counters move, and history has just saved both worlds by the timer",
    2: "35 s after the disk has stopped answering both counters stand still",
    3: "until 60 s nothing moves and the agent has no answer, but the clock goes on",
    4: "the disk works again: the answer comes once, and both counters go on",
    5: "the step is in the record once, and check.py finds nothing wrong",
}

SAVED = 25.0            # history saves by the timer every 10 s
STANDS = 35.0           # a lease is good for 30 s (9.3)
LOOK = 3.0              # check 2: two looks at the counters, so far apart
WHOLE = 60.0            # so long the brake is on
WORD = "echo written-while-the-disk-stood-still"


def shown(screen):
    """The moment of each world and the age of its last save in seconds, as the strip shows them."""
    found = [re.search(r" moment (\d+) saved (\d+) s ago$", field(screen, *place)) for place in FIELDS]
    return [tuple(map(int, one.groups())) if one else None for one in found]


def fresh_leases(t, pc, x):
    """Check 1. Gives the agents and the counters."""
    start(t, pc, x, starts=1)
    go(pc, x, 1)
    agents = [Caller(pc, world) for world in WORLDS]
    counters = [busy.Counter(agent) for agent in agents]
    old = shown(pc.screenshot())
    before = busy.look(counters)

    def problem(screen):
        new = shown(screen)
        if None in new or any(now[0] <= then[0] or now[1] > 2 for now, then in zip(new, old)):
            return f"history must save both worlds by the timer, but the strip shows {new} (moment, seconds since)"
        return None

    if None in old:
        raise Failed(f"the strip must show the moments of both worlds, but it shows {old}")
    screen, _ = pc.wait_screen(problem, SAVED)
    busy.must_move(before, busy.look(counters), "while the PC runs")
    t.say(f"both worlds were saved by the timer: {shown(screen)} (moment, seconds since)")
    return agents, counters


def all_stand(t, pc, agent, counters):
    """Check 2. Gives the time of the brake, and where the counters stand."""
    pc.brake(True)
    braked = time.monotonic()
    agent.start("run", cmd=WORD)                        # its save uses the one free write up, and hangs in the next
    pc.sleep(1.0)
    first = busy.look(counters)
    pc.sleep(LOOK)
    if busy.look(counters)[1] <= first[1]:
        raise Failed("world 1 has a fresh lease and must still count. So this test would not show what a lease does")
    moved, last = time.monotonic(), None
    while (now := time.monotonic()) < braked + STANDS - 1.0:
        if (at := busy.look(counters)) != last:
            moved, last = now, at
        pc.sleep(0.5)
    pc.sleep(braked + STANDS - time.monotonic())
    first = busy.look(counters)
    pc.sleep(LOOK)
    busy.must_stand(first, busy.look(counters), f"{STANDS:g} s after the disk has stopped answering")
    t.say(f"the last counter stopped about {moved - braked:.0f} s after the disk. They stand at {first}")
    return braked, first


def nobody_hears(t, pc, x, agent, counters, braked, stand):
    """Check 3."""
    agent.nothing(braked + WHOLE - time.monotonic())    # not one byte for the agent
    busy.must_stand(stand, busy.look(counters), f"{WHOLE:g} s after the disk has stopped answering")
    screen = pc.screenshot()
    if problem := strip_problem(screen, x, "RUNNING", 1):
        raise Failed(problem)
    later = field(screen, *FIELDS[1])
    if not re.search(r" saved (?:[4-9]\d s|1 min) ago$", later):
        raise Failed(f"the strip must say how old the last moment of world 1 is, about {WHOLE:g} s, but it shows {later!r}")
    t.say(f"{WHOLE:g} s without a disk: nothing moves, the agent has no answer, the strip shows {later!r}")


def goes_on(t, pc, x, agents, counters, stand):
    """Check 4."""
    pc.brake(False)
    off = time.monotonic()
    text, error, moment = agents[0].result("run", 10.0)
    took = time.monotonic() - off
    head, rest = output(text)
    if error or not head.startswith("exit 0, ") or rest.split() != WORD.split()[1:]:
        raise Failed(f"the command must have printed its words, but its answer is {text!r}")
    agents[0].nothing(3.0)                              # and no second answer
    busy.must_move(stand, busy.look(counters), "after the disk works again")
    again = [agent.run("echo and-on") for agent in agents]
    if [said.split() for said, _ in again] != [["and-on"], ["and-on"]]:
        raise Failed(f"the next command must work in both worlds, but it gave {again}")
    t.say(f"the answer came {took:.1f} s after the disk works again, once, with moment {moment}; the counters go on at {busy.look(counters)}")


def once_in_the_record(t, pc):
    """Check 5."""
    pc.power_cut()
    t.disk_is_right(pc)
    found = [step for step in Disk(pc.run / "disk.img").steps.values() if WORD.encode() in step.args]
    if [(step.world, step.exit) for step in found] != [(0, 0)]:
        raise Failed(f"the record must hold the step {WORD!r} of world 0 once, with exit code 0, but it holds {found}")


def run(t):
    x = t00.TABLE
    pc = t.machine()
    with t.check(1, CHECKS[1]):
        agents, counters = fresh_leases(t, pc, x)
    with t.check(2, CHECKS[2]):
        braked, stand = all_stand(t, pc, agents[0], counters)
    with t.check(3, CHECKS[3]):
        nobody_hears(t, pc, x, agents[0], counters, braked, stand)
    with t.check(4, CHECKS[4]):
        goes_on(t, pc, x, agents, counters, stand)
    with t.check(5, CHECKS[5]):
        once_in_the_record(t, pc)
