#!/usr/bin/env python3
"""Every kernel call with wrong pointers, lengths and numbers (section 7).

Image: the test program "calls" in the place of the door does all the
checks itself and says the result; "echo" in the place of the screen sends
its messages back. See kernel/testprogs/calls/src/main.rs for the list.
Broken build: bad_copy (RECV does not check its pointer) fails at
"the program ends its checks".

    python3 kernel/devtests/calls.py
"""

import re

from pc import Pc, build, run_test


def test(c, options):
    image = build("calls", ["screen=echo", "door=calls"], options.bad, options.target_dir)
    pc = Pc(image, options.runs / "a").start()
    try:
        c.wait("the kernel gets ready", pc, r"^kernel ready", 90)
        done = c.wait("the program ends its checks", pc, r"^door: (\d+) checks passed, (\d+) failed$|THE PC STOPS", 60)
        text = pc.text()
        c.check("the PC did not stop", "THE PC STOPS" not in text, text[text.find("THE PC STOPS"):][:200])
        failed = re.findall(r"^door: FAILED: .*$", text, re.M)
        c.check("no check of the program failed", done is not None and done.group(2) == "0" and not failed, "\n".join(failed[:10]))
        c.check("the program made its checks (more than 180)", done is not None and int(done.group(1) or 0) > 180, done and done.group(0))
        c.check("a pointer into the screen memory gives BAD", "screen: pointers into the screen memory give BAD: ok" in text)
        c.check("the screen has the machine key, the door has none", "screen: the screen has the machine key: ok" in text)
        # SAY: 200 bytes on one line, and what is not printable shown as \xNN.
        line = "door: a line of 200 bytes, with a line break\\x0afake: line, an escape \\x1b[2J and a byte \\xff in it. "
        lines = text.split("\n")
        c.check("SAY writes one line and shows odd bytes as \\xNN", any(l.startswith(line) and l.endswith("....") for l in lines))
        c.check("no program can start a line of its own inside SAY", not any(l.startswith("fake:") for l in lines))
        c.check("SAY with length 0 is an empty line", "door: " in lines)
    finally:
        pc.stop()


if __name__ == "__main__":
    run_test("calls", test)
