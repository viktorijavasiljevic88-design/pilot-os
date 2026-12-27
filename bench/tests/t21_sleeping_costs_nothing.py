"""T21 "sleeping costs nothing": a PC that has nothing to do uses next to no processor time and writes nothing.

The image out/test/, with the gate open, and in each world a program that
waits. Then 60 s in which nobody does anything:

    1  QEMU uses less than 1 s of processor time.
    2  Each world gets at most one new moment, and the PC sends nothing.

The broken build bad_tick lets the timer ring every 100 microseconds, also
when nobody waits for it. It must fail at check 1.

The test builds nothing. Build first: python3 tools/build.py test.
"""

import re

import t00_first_light as t00
from harness.agent import Caller
from harness.testing import Failed
from harness.wire import Wire
from t01_start_and_record_code import FIELDS, WORLDS, field, go, start

NAME = "T21"
TITLE = "sleeping costs nothing"
BUILD = "test"
BROKEN = {"bad_tick": 1}

CHECKS = {
    1: "60 s of waiting cost less than 1 s of processor time",
    2: "... and at most one new moment for each world",
}

SECONDS = 60
MOST = 1.0              # seconds of processor time
SETTLE = 12.0           # after the last command: the timer of history saves each world once more


def moments(pc):
    """The number of the newest moment of each world, as the strip shows it."""
    screen = pc.screenshot()
    shown = [field(screen, *place) for place in FIELDS]
    found = [re.search(r" moment (\d+) ", text) for text in shown]
    if None in found:
        raise Failed(f"the strip must show the moments of both worlds, but it shows {shown}")
    return [int(number[1]) for number in found]


def run(t):
    x = t00.TABLE
    pc = t.machine()
    with t.check(1, CHECKS[1]):
        start(t, pc, x, 1)
        go(pc, x, 1)
        for world in WORLDS:
            Caller(pc, world).job("sleep 100000")
        pc.sleep(SETTLE)
        before, sent, used = moments(pc), Wire(pc).sent, pc.cpu_seconds()
        pc.sleep(SECONDS)
        used = pc.cpu_seconds() - used
        if used >= MOST:
            raise Failed(f"in {SECONDS} s in which nobody did anything, QEMU used {used:.2f} s of processor time; it must be less than {MOST:g} s")
        t.say(f"QEMU used {used:.2f} s of processor time in {SECONDS} s")
    with t.check(2, CHECKS[2]):
        after, more = moments(pc), Wire(pc).sent - sent
        if any(new > old + 1 for old, new in zip(before, after)) or more:
            raise Failed(f"in {SECONDS} s in which nobody did anything, the newest moments went from {before} to {after}, and {more} packets left the PC")
        t.say(f"the newest moments: {before} before, {after} after")
        t.disk_is_right(pc)
