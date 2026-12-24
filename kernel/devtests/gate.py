#!/usr/bin/env python3
"""The gate: a gated program runs only between G and F12 (sections 7.1 and 7.2).

Image: "hello" in the place of the screen (it plays the owner's hands: G
calls GO, D calls GO one second late), "ticker" in the place of port.
Broken builds: bad_stop_forget and bad_stop_net fail at "no tick before G";
bad_late_go fails at "a late GO does not open the gate".

    python3 kernel/devtests/gate.py
"""

import re
import time

from pc import Pc, build, run_test

TICK = r"^port: tick (\d+)$"


def ticks(pc, start=0):
    return [int(n) for n in re.findall(TICK, pc.text()[start:], re.M)]


def seconds(pc):
    """The last second that the program in the place of the screen has counted."""
    found = re.findall(r"^screen: (\d+) s$", pc.text(), re.M)
    return int(found[-1]) if found else 0


def quiet(c, pc, what, wait):
    """No tick for `wait` seconds, while the screen's program goes on counting."""
    time.sleep(0.5)  # a tick that was on its way may still be written
    before, counted = len(ticks(pc)), seconds(pc)
    time.sleep(wait)
    c.check(what, len(ticks(pc)) == before, f"{len(ticks(pc)) - before} ticks in {wait} s")
    c.check("... and the screen's program is alive meanwhile", seconds(pc) >= counted + wait - 1, f"{seconds(pc) - counted} s counted")


def test(c, options):
    image = build("gate", ["screen=hello", "port=ticker"], options.bad, options.target_dir)
    pc = Pc(image, options.runs / "a").start()
    try:
        c.wait("the kernel gets ready", pc, r"^kernel ready", 90)
        c.wait("the screen's program runs", pc, r"^screen: hello from program 0", 20)
        quiet(c, pc, "no tick before G", 3)

        pc.key("g")
        c.wait("G: GO answers 0", pc, r"^screen: GO\(0\) = 0$", 5)
        c.wait("G: LOOK shows the gate open", pc, r"^screen: LOOK = 0: gate open, stops 0$", 5)
        c.wait("ticks arrive after G", pc, r"^port: tick 5$", 10)
        time.sleep(2)
        got = ticks(pc)
        c.check("the ticks count up one by one from 1", got == list(range(1, len(got) + 1)), str(got[:8]))
        c.check("about ten ticks a second", 10 <= len(got) <= 40, f"{len(got)} ticks in about 2.5 s")

        pressed = time.time()
        pc.key("f12")
        closed = c.wait("F12: LOOK shows the gate closed within 1 s", pc, r"^screen: LOOK = 0: gate closed, stops 1$", 1.0 + 0.5)
        c.check("... really within 1 s", closed is not None and time.time() - pressed < 1.5)
        quiet(c, pc, "no tick after F12", 3)
        stopped_at = ticks(pc)[-1]

        # G is pressed, and F12 comes before GO is called: the gate must stay
        # closed (7.2: "GO compares the number of presses").
        pc.key("d")
        pc.key("f12")
        late = c.wait("the late GO is called", pc, r"^screen: late GO\(1\) = (-?\d+)$", 10)
        c.check("a late GO does not open the gate", late is not None and late.group(1) == "-6", f"GO answered {late and late.group(1)}, STATE is -6")
        quiet(c, pc, "no tick after the late GO", 2)

        pc.key("g")
        c.wait("G opens the gate again", pc, r"^screen: GO\(2\) = 0$", 5)
        c.wait("the ticker goes on where it stood", pc, rf"^port: tick {stopped_at + 3}$", 10)
        got = ticks(pc)
        c.check("no tick was lost or said twice, and it did not start again from 1", got == list(range(1, len(got) + 1)), str(got[-8:]))
        pc.key("f12")
        quiet(c, pc, "no tick after the last F12", 2)
        c.check("the PC did not stop and no program was restarted", "THE PC STOPS" not in pc.text() and "RESET" not in pc.text())
        # Each of the two programs keeps a number of its own in xmm0 and looks at it all the time.
        c.check("each program kept its own floating-point registers", "FLOATING POINT" not in pc.text())
    finally:
        pc.stop()


if __name__ == "__main__":
    run_test("gate", test)
