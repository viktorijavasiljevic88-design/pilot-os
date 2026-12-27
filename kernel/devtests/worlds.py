#!/usr/bin/env python3
"""Worlds: every kernel call of a world and of history (sections 7 and 7.1).

Two images, one PC each:

    keeper   the test program "keeper" in the place of history tests PAUSE,
             TAKE, PUT and RUN with a tiny world of its own: wrong states,
             numbers and pointers; that TAKE names exactly the pages that were
             written, in every way there is; the lease and `want`; going back;
             a world that breaks, and what LOOK shows the door
    probe    the world kernel "probe" of world/worldsys tests the nine calls
             of a world, with good and with wrong arguments. It also makes 2,000
             calls and 2,000 ENTERs in a row, and QEMU notes each time that the
             kernel sets the timer (7.2, rule 5)

In both, "slowdoor" is in the place of the door, and "hello" opens the gate.

    python3 kernel/devtests/worlds.py
"""

import os
import re
import subprocess
import sys

from pc import ROOT, Failed, Pc, build, run_test


def findings(c, pc, who, what):
    """Waits for the last line of a test program and makes one check of it. Each failed check inside is shown."""
    found = c.wait(f"{what} comes to its end", pc, rf"^{who}: (?:probe: )?(\d+) checks passed, (\d+) failed$", 30)
    failed = re.findall(rf"^{who}: (FAILED .*)$", pc.text(), re.M)
    if found:
        c.check(f"{what}: no check inside it failed", found.group(2) == "0" and not failed, " | ".join(failed[:5]))
        c.check(f"{what}: it made its checks", int(found.group(1)) >= 80, found.group(0))


def test(c, options):
    pc = Pc(build("keeper", ["screen=hello", "history=keeper", "door=slowdoor"], options.bad, options.target_dir), options.runs / "keeper").start()
    try:
        c.wait("keeper is ready", pc, r"^history: ready for the gate$", 90)
        pc.wait_for(r"^door: LOOK\(4\) = ", 5)  # the door runs after it, and this is its last line
        text = pc.text()
        c.check("the kernel names the memory of world 0, and no world 1",
                re.search(r"^MEM world 0 0x[0-9a-f]+ 0x4000000$", text, re.M) and "no world 1 in this build" in text)
        # keeper has run before the door did, and world 0 is Running by now. The gate is closed.
        c.check("LOOK at world 0, at the missing world 1, at the card that no program has, at the gate, and at nothing",
                all(line in text for line in ("LOOK(0) = 0: state 2", "LOOK(1) = 0: state 0", "LOOK(2) = 0: state 0", "LOOK(3) = 0: state 0", "LOOK(4) = -1")))
        pc.key("g")
        findings(c, pc, "history", "keeper")
        c.check("the door hears of the break, and LOOK says why",
                re.search(r"^door: LOOK\(0\) = 0: state 3, vector 6, error 0x0, addr 0x0, rip 0x401[0-9a-f]{5}$", pc.text(), re.M))
        c.check("the PC did not stop", "THE PC STOPS" not in pc.text())
    finally:
        pc.stop()

    # The probe is built by world/build.py, like the world kernel.
    folder = "out/devtest-probe-world"
    target = options.target_dir or os.environ.get("CARGO_TARGET_DIR") or str(ROOT / "target")
    done = subprocess.run([sys.executable, str(ROOT / "world" / "build.py"), "--out", folder, "--target-dir", f"{target}/world"],
                          capture_output=True, text=True)
    if done.returncode != 0:
        raise Failed("world/build.py could not build the probe:\n" + done.stdout[-1500:] + done.stderr[-1500:])
    pc = Pc(build("probe", ["screen=hello", "door=slowdoor", "--world", str(ROOT / folder / "probe")], options.bad, options.target_dir),
            options.runs / "probe", extra=["-trace", "apic_mem_writel"]).start()
    try:
        c.wait("history has put the first moment of world 0 in, from the disk", pc, r"^history: world 0: it is at moment 0$", 90)
        pc.key("g")
        findings(c, pc, "door", "probe")
        c.check("the PC did not stop", "THE PC STOPS" not in pc.text())
        if os.environ.get("PILOT_KVM") != "1":      # else QEMU does not see the timer
            sets = (pc.run / "qemu.out").read_text().count(" 0x380 = ")
            c.check("6,000 ways back to ring 3 in a row do not set the timer each time", 0 < sets < 1500, f"it was set {sets} times")
    finally:
        pc.stop()


if __name__ == "__main__":
    run_test("worlds", test)
