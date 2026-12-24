#!/usr/bin/env python3
"""All nine floor programs get their memory and run, each as section 3 says.

Image: the test program "hello" in all six places of BootInfo.programs, so
nine copies of it run: the four senders are made from one file.

    python3 kernel/devtests/nine.py
"""

import re
import time

from pc import Pc, build, run_test

# Name, heap in MB, stack in KB, gets the machine key (sections 3 and 4).
PROGRAMS = [("screen", 4, 64, True), ("history", 64, 256, False), ("door", 32, 256, False),
            ("sender 0", 8, 256, True), ("sender 1", 8, 256, True), ("sender 2", 8, 256, True), ("sender 3", 8, 256, True),
            ("net", 16, 256, False), ("port", 8, 256, False)]


def test(c, options):
    places = [f"{place}=hello" for place in ("screen", "history", "door", "sender", "net", "port")]
    image = build("nine", places, options.bad, options.target_dir)
    pc = Pc(image, options.runs / "a").start()
    try:
        c.wait("the kernel gets ready", pc, r"^kernel ready", 90)
        c.wait("the door's program runs (the last of the first three)", pc, r"^door: heap 32 MB", 20)
        time.sleep(1.5)
        text = pc.text()
        c.check("no program is missing", "no program" not in text)
        memory = dict((name, int(size, 16)) for name, _, size in re.findall(r"^MEM (.+) (0x[0-9a-f]+) (0x[0-9a-f]+)$", text, re.M))
        for number, (name, heap, stack, key) in enumerate(PROGRAMS):
            # Its memory: heap, stack, one page of StartInfo, and its file (below 1 MB here).
            least = (heap << 20) + (stack << 10) + 4096
            c.check(f"{name}: memory for a heap of {heap} MB and a stack of {stack} KB", least < memory.get(name, 0) < least + (1 << 20), hex(memory.get(name, 0)))
        ran = set(re.findall(r"^(.+): hello from program \d+, start 1$", text, re.M))
        c.check("before G only screen, history and door run", ran == {"screen", "history", "door"}, str(sorted(ran)))

        pc.key("g")
        c.wait("after G the last program runs too", pc, r"^port: heap 8 MB", 10)
        time.sleep(1.0)
        text = pc.text()
        for number, (name, heap, stack, key) in enumerate(PROGRAMS):
            said = f"{name}: hello from program {number}, start 1" in text
            facts = f"{name}: heap {heap} MB, machine key: {'true' if key else 'false'}, screen memory: {'true' if name == 'screen' else 'false'}"
            c.check(f"{name}: runs as program {number}, with what belongs to it", said and facts in text, facts)
        time.sleep(2.5)
        text = pc.text()
        counted = {name: len(re.findall(rf"^{name}: \d+ s$", text, re.M)) for name, *_ in PROGRAMS}
        c.check("all nine go on counting seconds", all(n >= 2 for n in counted.values()), str(counted))
        c.check("the PC did not stop and no program was restarted", "THE PC STOPS" not in text and "RESET" not in text)
    finally:
        pc.stop()


if __name__ == "__main__":
    run_test("nine", test)
