"""T08 "no record, no run": when the disk stops answering, the worlds stop by themselves.

The image out/test/ holds two worlds with BusyBox. In both a program counts.
The harness reads the counters out of the memory of the PC. Then the disk
takes no write any more ("the brake", 15.3), and a program in world 0 posts to
the server notes, where it may do so without a question. History hangs in the
record of this post, so it cannot pause the worlds: only their leases can stop
them. One numbered check for each point:

    1  Both counters move, and history has just saved both worlds by the timer.
    2  The brake is on, and the program posts. Both worlds go on, because
       their leases are good for some time. 35 s after the brake both counters
       stand still, and the server has got no request.
    3  Until 60 s nothing moves, the agent has no answer, and the server no
       request: the post is not on the disk, so it may not leave. The PC still
       lives: its clock goes on.
    4  The disk works again. The request arrives, once. The answer comes, and
       it comes once. Both counters go on, and the next command works.
    5  check.py finds nothing wrong. The step is in the record once.

Broken builds: bad_lease lets a world run without a lease, and bad_send_first
starts the sender before the record is safe. Both must fail at check 2.

The test builds nothing. Build first: python3 tools/build.py test.
"""

import re
import time

import t00_first_light as t00
from _outside import Site
from harness import busy
from harness.agent import output
from harness.history import Disk
from harness.testing import Failed
from t01_start_and_record_code import FIELDS, field, strip_problem

NAME = "T08"
TITLE = "no record, no run"
BUILD = "test"
BROKEN = {"bad_lease": 2, "bad_send_first": 2}

CHECKS = {
    1: "both counters move, and history has just saved both worlds by the timer",
    2: "35 s after the disk has stopped answering both counters stand still, and nothing has left",
    3: "until 60 s nothing moves or leaves and the agent has no answer, but the clock goes on",
    4: "the disk works again: the request leaves once, the answer comes once, and both counters go on",
    5: "the step is in the record once, and check.py finds nothing wrong",
}

SAVED = 25.0            # history saves by the timer every 10 s
STANDS = 35.0           # a lease is good for 30 s (9.3)
LOOK = 3.0              # check 2: two looks at the counters, so far apart
WHOLE = 60.0            # so long the brake is on
WORD = "wget -qO- --post-data=written-while-the-disk-stood-still http://notes.test/post"


def shown(screen):
    """The moment of each world and the age of its last save in seconds, as the strip shows them."""
    found = [re.search(r" moment (\d+) saved (\d+) s ago$", field(screen, *place)) for place in FIELDS]
    return [tuple(map(int, one.groups())) if one else None for one in found]


def nothing_left(s, when):
    if s.bank.last_byte is not None:
        raise Failed(f"{when} the post is not on the disk yet, but the server has already got {[one.bytes for one in s.bank.requests]}")


def fresh_leases(t, s, pc):
    """Check 1. Gives the agents and the counters."""
    agents = s.begin(["notes"])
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


def all_stand(t, s, pc, agent, counters):
    """Check 2. Gives the time of the brake, and where the counters stand."""
    pc.brake(True)
    braked = time.monotonic()
    s.owner.clear()                                     # its record uses the one write that still passes the brake
    agent.start("run", cmd=WORD, seconds=300)
    pc.sleep(1.0)
    first = busy.look(counters)
    pc.sleep(LOOK)
    busy.must_move(first, busy.look(counters), "with a fresh lease")
    moved, last = time.monotonic(), None
    while (now := time.monotonic()) < braked + STANDS - 1.0:
        if (at := busy.look(counters)) != last:
            moved, last = now, at
        pc.sleep(0.5)
    pc.sleep(braked + STANDS - time.monotonic())
    first = busy.look(counters)
    pc.sleep(LOOK)
    busy.must_stand(first, busy.look(counters), f"{STANDS:g} s after the disk has stopped answering")
    nothing_left(s, f"{STANDS:g} s after the disk has stopped answering")
    t.say(f"the last counter stopped about {moved - braked:.0f} s after the disk. They stand at {first}")
    return braked, first


def nobody_hears(t, s, pc, x, agent, counters, braked, stand):
    """Check 3."""
    agent.nothing(braked + WHOLE - time.monotonic())    # not one byte for the agent
    nothing_left(s, f"{WHOLE:g} s after the disk has stopped answering")
    busy.must_stand(stand, busy.look(counters), f"{WHOLE:g} s after the disk has stopped answering")
    screen = pc.screenshot()
    if problem := strip_problem(screen, x, "RUNNING", 1):
        raise Failed(problem)
    later = field(screen, *FIELDS[1])
    if not re.search(r" saved (?:[4-9]\d s|1 min) ago$", later):
        raise Failed(f"the strip must say how old the last moment of world 1 is, about {WHOLE:g} s, but it shows {later!r}")
    t.say(f"{WHOLE:g} s without a disk: nothing moves, the agent has no answer, the strip shows {later!r}")


def goes_on(t, s, pc, agents, counters, stand):
    """Check 4."""
    pc.brake(False)
    off = time.monotonic()
    text, error, moment = agents[0].result("run", 10.0)
    took = time.monotonic() - off
    head, rest = output(text)
    if error or not head.startswith("exit 0, ") or '"got": "POST /post HTTP/1.1", "number": 1' not in rest:
        raise Failed(f"the command must have printed what the server says, but its answer is {text!r}")
    agents[0].nothing(3.0)                              # and no second answer
    post = s.has(s.bank, 1, "after the disk works again")[0]
    if post.body != WORD.split()[2].partition("=")[2].encode():
        raise Failed(f"the server must have got the post of the program, but it has {post.bytes!r}")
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
    with Site(t) as s:
        pc = s.pc
        with t.check(1, CHECKS[1]):
            agents, counters = fresh_leases(t, s, pc)
        with t.check(2, CHECKS[2]):
            braked, stand = all_stand(t, s, pc, agents[0], counters)
        with t.check(3, CHECKS[3]):
            nobody_hears(t, s, pc, x, agents[0], counters, braked, stand)
        with t.check(4, CHECKS[4]):
            goes_on(t, s, pc, agents, counters, stand)
        with t.check(5, CHECKS[5]):
            once_in_the_record(t, pc)
