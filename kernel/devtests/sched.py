#!/usr/bin/env python3
"""Who runs (section 7.2): the timer takes the processor away after 10 ms,
the screen comes first, and a trusted program that works on without a WAIT
takes turns with the others.

Image: "hello" in the place of the screen, the test program "hog" in the
place of port: it never waits. It says "hog N" about every 100 ms, 100
times, and then makes no kernel call at all any more.

    python3 kernel/devtests/sched.py
"""

import re
import time

from pc import Pc, build, run_test

HOG = r"^port: hog (\d+)$"


def hogs(pc, start=0):
    return [int(n) for n in re.findall(HOG, pc.text()[start:], re.M)]


def test(c, options):
    image = build("sched", ["screen=hello", "port=hog"], options.bad, options.target_dir)
    pc = Pc(image, options.runs / "a").start()
    try:
        c.wait("the kernel gets ready", pc, r"^kernel ready", 90)
        c.wait("the screen's program runs", pc, r"^screen: hello from program 0", 20)
        pc.key("g")
        c.wait("the program that never waits runs after G", pc, r"^port: hog 3$", 10)

        # The screen must still come first: its seconds arrive on time.
        second = c.wait("the screen's program still gets the processor", pc, r"^screen: (\d+) s$", 5, pc.here())
        began, first = time.time(), int(second.group(1)) if second else 0
        c.wait("... every second", pc, rf"^screen: {first + 3} s$", 6)
        took = time.time() - began
        c.check("... on time", 2.0 <= took <= 4.5, f"3 of its seconds took {took:.1f} s")
        got = hogs(pc)
        c.check("the program that never waits gets the processor all the time", got == list(range(1, len(got) + 1)) and len(got) >= 20, f"{len(got)} lines")

        # Rule 1: at most 10 ms without a WAIT. After that the trusted
        # program takes turns, so the others are not shut out.
        pc.key("s")
        c.wait("the screen's program works for 500 ms without a WAIT", pc, r"^screen: worked for 500 ms$", 10)
        text = pc.text()
        during = text[text.find("screen: working for 500 ms"):text.find("screen: worked for 500 ms")]
        c.check("the other program runs meanwhile", len(re.findall(HOG, during, re.M)) >= 2, f"{len(re.findall(HOG, during, re.M))} lines of it in that half second")

        pc.key("f12")
        c.wait("F12 closes the gate although the program never waits", pc, r"^screen: LOOK = 0: gate closed, stops 1$", 2)
        time.sleep(0.5)
        count = len(hogs(pc))
        time.sleep(2)
        c.check("the program stands still behind the closed gate", len(hogs(pc)) == count, f"{len(hogs(pc)) - count} lines in 2 s")
        pc.key("g")
        c.wait("G lets it go on where it stood", pc, rf"^port: hog {count + 3}$", 10)
        got = hogs(pc)
        c.check("no line of it was lost or said twice", got == list(range(1, len(got) + 1)))

        # Now it makes no kernel call any more: only the timer can take the
        # processor away from it.
        c.wait("the program stops calling the kernel", pc, r"^port: from now on without any kernel call$", 20)
        second = c.wait("the screen's program still gets the processor", pc, r"^screen: (\d+) s$", 5, pc.here())
        began, first = time.time(), int(second.group(1)) if second else 0
        c.wait("... every second", pc, rf"^screen: {first + 3} s$", 6)
        took = time.time() - began
        c.check("... on time", 2.0 <= took <= 4.5, f"3 of its seconds took {took:.1f} s")
        before = pc.cpu_seconds()
        time.sleep(2)
        c.check("the program really keeps the processor busy", pc.cpu_seconds() - before > 1.0, f"{pc.cpu_seconds() - before:.2f} s of processor time in 2 s")
        pc.key("f12")
        c.wait("F12 closes the gate all the same", pc, r"^screen: LOOK = 0: gate closed, stops 2$", 2)
        time.sleep(0.5)
        before = pc.cpu_seconds()
        time.sleep(2)
        c.check("behind the closed gate it gets no processor time", pc.cpu_seconds() - before < 0.5, f"{pc.cpu_seconds() - before:.2f} s of processor time in 2 s")
        c.check("the PC did not stop and no program was restarted", "THE PC STOPS" not in pc.text() and "RESET" not in pc.text())
    finally:
        pc.stop()


if __name__ == "__main__":
    run_test("sched", test)
