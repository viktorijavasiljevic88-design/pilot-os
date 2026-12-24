#!/usr/bin/env python3
"""Sleeping costs nothing (section 7.2, rule 4; test T21 of the contract):
when no program has anything to do, the processor sleeps and the timer is
set to the next wanted time, or off.

Image: "hello" in the place of the screen (it wakes once a second), "ticker"
in the place of port (it stands still behind the closed gate).
Broken build: bad_tick (the timer rings every 100 microseconds) fails at
"a waiting PC uses little processor time".

    python3 kernel/devtests/idle.py
"""

import time

from pc import Pc, build, run_test

SECONDS = 10
# Measured here: about 0.05 s in 10 s for the normal build, 4 s and more for bad_tick.
MOST = 1.0


def test(c, options):
    image = build("gate", ["screen=hello", "port=ticker"], options.bad, options.target_dir)
    pc = Pc(image, options.runs / "a").start()
    try:
        c.wait("the kernel gets ready", pc, r"^kernel ready", 90)
        c.wait("the screen's program runs", pc, r"^screen: 1 s$", 20)
        before = pc.cpu_seconds()
        time.sleep(SECONDS)
        used = pc.cpu_seconds() - before
        c.check("a waiting PC uses little processor time", used < MOST, f"{used:.2f} s of processor time in {SECONDS} s, at most {MOST} s allowed")
        c.wait("... and its program still woke up every second", pc, rf"^screen: {SECONDS} s$", 5)
        print(f"        (QEMU used {used:.2f} s of processor time in {SECONDS} s)")
    finally:
        pc.stop()


if __name__ == "__main__":
    run_test("idle", test)
