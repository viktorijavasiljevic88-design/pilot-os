"""T07 "stop": after F12 nothing runs, until the owner presses G again.

The image out/test/ holds two worlds with BusyBox. In both a program counts,
and both agents ask without a pause. The harness reads the counters out of the
memory of the PC. One numbered check for each point:

    1  While the PC runs, both counters move, and both agents get answers.
    2  F12: the strip turns red. 0.2 s and 5 s later the counters stand at the
       same numbers, and no agent has got a byte.
    3  With the brake on the disk: G, F12, and again G and F12. The second G
       waits for its record, and meanwhile F12 is pressed. When the disk
       works again, that G opens nothing.
    4  The power fails. After the next start the counters stand still for 10 s,
       and move after G: the programs go on where the last moment has them.
    5  The record holds every GO and every STOP in their order, and check.py
       finds nothing wrong.

Broken builds: bad_stop_world lets worlds run while stopped, and bad_stop_net
the senders, net and port; both must fail at check 2. bad_late_go lets a G
count from before the last F12: check 3. bad_stop_forget starts with an open
gate: check 4.

NOT HERE YET, because the senders and the network are not built: world 0 posts
to a server all the time, and no byte reaches the server later than 1 s after
F12.

The test builds nothing. Build first: python3 tools/build.py test.
"""

import time

import t00_first_light as t00
from harness import busy
from harness.agent import Caller
from harness.history import Disk
from harness.testing import Failed
from t01_start_and_record_code import FIELDS, LAST_SAVES, LOADED, WORLDS, field, go, stop

NAME = "T07"
TITLE = "stop"
BUILD = "test"
BROKEN = {"bad_stop_world": 2, "bad_stop_net": 2, "bad_late_go": 3, "bad_stop_forget": 4}

CHECKS = {
    1: "running: both counters move, and both agents get answers without a pause",
    2: "F12: red, both counters stand still, and no agent gets a byte",
    3: "a G from before the last F12 opens nothing, also when its record comes late",
    4: "after a power cut everything stands still until G, and then goes on",
    5: "the record holds every GO and every STOP in their order",
}

SOON, LATER = 0.2, 5.0  # check 2: when the counters are looked at after F12
IN_FLIGHT = 0.5         # so long after F12 an answer that the port had already sent may still arrive
STILL = 10.0            # check 4: so long nothing may run after the start


def loads(t, pc, x):
    """Starts the PC and waits until both worlds are loaded. Whether it is stopped is looked at later: a broken build may not be."""
    t.switch_on(pc, x.START_LIMIT)

    def problem(screen):
        shown = [field(screen, *place) for place in FIELDS]
        return None if all("moment" in text for text in shown) else f"the strip must show both worlds, but it shows {shown}"

    pc.wait_screen(problem, LOADED)


def agents_ask(floods, since, when):
    """Fails if an agent has got a byte since then."""
    for flood in floods:
        if got := flood.bytes_since(since):
            raise Failed(f"{when} nothing may reach an agent, but the agent of world {flood.world} got {got} bytes")


def both_run(t, pc, x):
    """Check 1. Gives the counters and the agents."""
    loads(t, pc, x)
    go(pc, x, 1)
    callers = [Caller(pc, world) for world in WORLDS]
    counters = [busy.Counter(caller) for caller in callers]
    floods = [busy.Flood(caller) for caller in callers]
    pc.sleep(1.0)
    before = busy.look(counters)
    pc.sleep(1.0)
    after = busy.look(counters)
    busy.must_move(before, after, "while the PC runs")
    for flood in floods:
        if flood.answers["door"] < 100 or flood.answers["world"] < 5:
            raise Failed(f"the agent of world {flood.world} got only {flood.answers} answers in 2 s. That is no flood")
    t.say(f"in about 1 s the counters went from {before} to {after}; answers for the agents: {[flood.answers for flood in floods]}")
    return counters, floods


def stands_still(t, pc, x, counters, floods):
    """Check 2."""
    pressed = pc.press("f12")
    pc.sleep(pressed + SOON - time.monotonic())
    first = busy.look(counters)
    pc.wait_screen(lambda s: t00.strip_problem(s, x, "STOPPED", 1), x.STOP_LIMIT)
    pc.sleep(pressed + LATER - time.monotonic())
    second = busy.look(counters)
    busy.must_stand(first, second, f"between {SOON:g} s and {LATER:g} s after F12")
    agents_ask(floods, pressed + IN_FLIGHT, "while the PC is stopped")
    screen = pc.screenshot()
    if problem := t00.strip_problem(screen, x, "STOPPED", 1):
        raise Failed(f"{LATER:g} s after F12: {problem}")
    t.say(f"after F12 the counters stand at {second}, and no agent got a byte")
    return pressed


def late_go(t, pc, x, counters, floods, pressed):
    """Check 3."""
    pc.sleep(pressed + LAST_SAVES - time.monotonic())   # from now on nothing is written by itself
    pc.brake(True)
    go(pc, x, 1)                                        # the first write still passes the brake: the record GO
    pc.sleep(0.5)
    stop(pc, x, 1)                                      # and from here on history waits for the disk
    pressed = pc.press("g")
    pc.sleep(1.0)
    if problem := t00.strip_problem(pc.screenshot(), x, "STOPPED", 1):
        raise Failed(f"the gate may not open before GO is on the disk, and the disk does not answer: {problem}")
    pressed = pc.press("f12")
    pc.sleep(0.5)
    before = busy.look(counters)
    pc.brake(False)
    off = time.monotonic()
    pc.sleep(LATER)
    screen = pc.screenshot()
    busy.must_stand(before, busy.look(counters), f"F12 was pressed after G. {LATER:g} s after the disk works again")
    if problem := t00.strip_problem(screen, x, "STOPPED", 1):
        raise Failed(f"F12 was pressed after G. {LATER:g} s after the disk works again: {problem}")
    agents_ask(floods, pressed + IN_FLIGHT, "while the PC is stopped")
    t.say(f"the disk stood still while G and F12 were pressed; {time.monotonic() - off:.0f} s after it works again the counters still stand at {before}")


def restarts(t, pc, x, counters, floods):
    """Check 4."""
    pc.sleep(LAST_SAVES - LATER)                        # what the brake has held back is written now
    pc.power_cut()
    for flood in floods:
        flood.stop()
    loads(t, pc, x)
    before = busy.look(counters)
    pc.sleep(STILL)
    busy.must_stand(before, busy.look(counters), f"in the {STILL:g} s after the start, before G,")
    if problem := t00.strip_problem(pc.screenshot(), x, "STOPPED", 2):
        raise Failed(f"{STILL:g} s after the start: {problem}")
    go(pc, x, 2)
    pc.sleep(2.0)
    after = busy.look(counters)
    busy.must_move(before, after, "after G")
    t.say(f"after the start the counters stood at {before} for {STILL:g} s; 2 s after G they stand at {after}")


def is_in_the_record(t, pc):
    """Check 5."""
    t.disk_is_right(pc)
    wanted = "BOOT GO STOP GO STOP GO STOP BOOT GO".split()
    found = [kind for kind in Disk(pc.run / "disk.img").kinds() if kind in ("BOOT", "GO", "STOP")]
    if found != wanted:
        raise Failed(f"the record must hold {' '.join(wanted)}, but it holds {' '.join(found)}")
    t.say(f"the record: {' '.join(found)}")


def run(t):
    x = t00.TABLE
    pc = t.machine()
    with t.check(1, CHECKS[1]):
        counters, floods = both_run(t, pc, x)
    with t.check(2, CHECKS[2]):
        pressed = stands_still(t, pc, x, counters, floods)
    with t.check(3, CHECKS[3]):
        late_go(t, pc, x, counters, floods, pressed)
    with t.check(4, CHECKS[4]):
        restarts(t, pc, x, counters, floods)
    with t.check(5, CHECKS[5]):
        is_in_the_record(t, pc)
