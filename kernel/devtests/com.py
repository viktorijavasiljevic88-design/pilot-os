#!/usr/bin/env python3
"""COM3 and COM4 raise interrupts for the program in the place of port, and
a line of 60,000 bytes arrives whole (a question of section 17.2).

Image: "hello" in the place of the screen, the test program "com" in the
place of port: it sends every line back in upper case.

    python3 kernel/devtests/com.py
"""

import time

from pc import Pc, build, run_test


def sum_of(line):
    """The same sum as in kernel/testprogs/com/src/main.rs."""
    total = 0
    for byte in line:
        total = (total * 31 + byte) & 0xFFFFFFFF
    return total


def read(link, count, seconds):
    got, end = b"", time.time() + seconds
    link.settimeout(0.5)
    while len(got) < count and time.time() < end:
        try:
            got += link.recv(65536)
        except TimeoutError:
            pass
    return got


def test(c, options):
    image = build("com", ["screen=hello", "port=com"], options.bad, options.target_dir)
    pc = Pc(image, options.runs / "a").start()
    try:
        c.wait("the kernel gets ready", pc, r"^kernel ready", 90)
        c.wait("the screen's program runs", pc, r"^screen: hello from program 0", 20)
        pc.key("g")
        c.wait("the program may set up COM3 and COM4", pc, r"^port: com ready$", 10)
        for number, name in ((0, "COM3"), (1, "COM4")):
            link = pc.agent(number)
            short = f"a line for {name}\n".encode()
            link.sendall(short)
            said = c.wait(f"{name}: an interrupt wakes the program", pc, rf"^port: {name} line of {len(short)} bytes, sum {sum_of(short)}, \d+ interrupts$", 10)
            c.check(f"{name}: the answer comes back", read(link, len(short), 5) == short.upper())
            # Letters only, so that the answer in upper case is easy to compare.
            long = bytes(97 + (i * 7 + number) % 26 for i in range(60000)) + b"\n"
            link.sendall(long)
            c.wait(f"{name}: a line of 60,000 bytes arrives whole", pc, rf"^port: {name} line of 60001 bytes, sum {sum_of(long)}, \d+ interrupts$", 60)
            c.check(f"{name}: ... and comes back whole", read(link, len(long), 60) == long.upper())
            link.close()
        c.check("the PC did not stop and the program was not restarted", "THE PC STOPS" not in pc.text() and "RESET" not in pc.text())
    finally:
        pc.stop()


if __name__ == "__main__":
    run_test("com", test)
