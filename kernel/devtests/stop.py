#!/usr/bin/env python3
"""An exception in the program at index 0 stops the PC (section 7.1): gate
closed, a red bar over the strip, the reason on COM1, processor halted.

Image: the test program "crash" in the place of the screen, "ticker" in the
place of port.

    python3 kernel/devtests/stop.py
"""

import time

from pc import Pc, build, read_ppm, run_test


def test(c, options):
    image = build("stop", ["screen=crash", "port=ticker"], options.bad, options.target_dir)
    pc = Pc(image, options.runs / "a").start()
    try:
        c.wait("the program runs first", pc, r"^screen: alive with clean memory and clean registers", 90)
        stop = c.wait("the kernel says why the PC stops", pc, r"^THE PC STOPS: exception 6 at 0x[0-9a-f]+, .* in screen$", 10)
        time.sleep(0.5)
        width, height, points = read_ppm(pc.screenshot(options.runs / "stopped.ppm"))
        strip = points[:32 * width * 3]
        c.check("the screen is 1024 x 768", (width, height) == (1024, 768), f"{width} x {height}")
        c.check("a red bar lies over the strip (the top two rows of characters)", strip == b"\xff\x00\x00" * (32 * width))
        below = points[32 * width * 3:33 * width * 3]
        c.check("... and nowhere else", b"\xff\x00\x00" not in below)
        # Halted: no processor time, no more lines, keys do nothing.
        before, lines = pc.cpu_seconds(), pc.here()
        pc.key("g")
        time.sleep(3)
        c.check("the processor is halted", pc.cpu_seconds() - before < 0.5, f"{pc.cpu_seconds() - before:.2f} s of processor time in 3 s")
        c.check("nothing runs any more, also not after G", pc.here() == lines and "port: tick" not in pc.text(), pc.text()[lines:][:200])
    finally:
        pc.stop()


if __name__ == "__main__":
    run_test("stop", test)
