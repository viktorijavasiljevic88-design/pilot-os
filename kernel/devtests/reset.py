#!/usr/bin/env python3
"""A gated program that faults is restarted, again and again, and cannot
keep the trusted programs or the stop key from working (section 7.1).

Image: "hello" in the place of the screen, the test program "crash" in the
place of port: it says a line, sleeps 200 ms, and runs an instruction that
does not exist. Before that it leaves marks in its data, heap, stack and in
a floating-point register, and at each start it looks for them.

    python3 kernel/devtests/reset.py
"""

import re
import time

from pc import Pc, build, run_test


def test(c, options):
    image = build("reset", ["screen=hello", "port=crash"], options.bad, options.target_dir)
    pc = Pc(image, options.runs / "a").start()
    try:
        c.wait("the kernel gets ready", pc, r"^kernel ready", 90)
        c.wait("the screen's program runs", pc, r"^screen: hello from program 0", 20)
        time.sleep(1.5)
        c.check("the gated program does not run before G", "port:" not in pc.text())
        pc.key("g")
        c.wait("the program runs after G", pc, r"^port: alive with clean memory and clean registers", 10)
        c.wait("its exception leads to RESET", pc, r"^RESET port: exception 6 at 0x[0-9a-f]+, error 0x0, address 0x[0-9a-f]+$", 10)
        time.sleep(3)
        text = pc.text()
        lives = len(re.findall(r"^port: alive with clean memory and clean registers", text, re.M))
        c.check("RESET wipes data, heap, stack and floating-point registers", "OLD MEMORY FOUND" not in text, text[text.find("OLD MEMORY"):][:200])
        resets = len(re.findall(r"^RESET port: exception 6 ", text, re.M))
        c.check("it starts from the beginning each time", lives >= 5 and lives - resets in (0, 1), f"{lives} lives, {resets} restarts in about 3.5 s")
        # 200 ms of sleep in each life: more than 20 lives in 3.5 s would mean the sleep was skipped.
        c.check("each life lasts its 200 ms", lives <= 20, f"{lives} lives")
        counted = re.findall(r"^screen: (\d+) s$", text, re.M)
        c.check("the screen's program goes on counting seconds", len(counted) >= 4 and counted == [str(n) for n in range(1, len(counted) + 1)], str(counted))
        pc.key("f12")
        c.wait("F12 closes the gate", pc, r"^screen: LOOK = 0: gate closed, stops 1$", 3)
        time.sleep(0.5)
        here = pc.here()
        time.sleep(2)
        after = pc.text()[here:]
        c.check("no life and no restart while the gate is closed", "port:" not in after and "RESET" not in after, after[:200])
        c.check("the PC did not stop", "THE PC STOPS" not in pc.text())
        c.check("the screen's program kept its own floating-point registers", "FLOATING POINT" not in pc.text())
    finally:
        pc.stop()


if __name__ == "__main__":
    run_test("reset", test)
