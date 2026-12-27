#!/usr/bin/env python3
"""The stop key and the restarts, mixed at random: while the program in the
place of port goes through its attempts and is restarted again and again,
the owner presses F12 and G at random moments.

Image: "priv" in the place of port, "referee" in the place of the door,
"hello" in the place of the screen (as in attacks.py).
The test prints its seed. `--seed N` runs it again with the same choices.

    python3 kernel/devtests/stress.py
"""

import random
import re
import time

from pc import Pc, build, run_test

SECONDS = 20


def test(c, options):
    choose = random.Random(options.seed)
    print(f"        (seed {options.seed})", flush=True)
    image = build("priv", ["screen=hello", "door=referee", "port=priv"], options.bad, options.target_dir)
    pc = Pc(image, options.runs / "a").start()
    try:
        c.wait("the kernel gets ready", pc, r"^kernel ready", 90)
        c.wait("the referee runs", pc, r"^door: referee ready$", 20)
        # The owner's hands: a key every 30 to 250 ms. D is a GO that comes one second late.
        presses, end = {"g": 0, "f12": 0, "d": 0}, time.time() + SECONDS
        while time.time() < end:
            key = choose.choice(["g", "g", "f12", "f12", "d"])
            pc.key(key)
            presses[key] += 1
            time.sleep(choose.uniform(0.03, 0.25))
        time.sleep(1.5)  # a late GO may still be on its way
        pc.key("f12")
        presses["f12"] += 1
        time.sleep(0.5)
        here = pc.here()
        pc.key("g")
        opened = c.wait("after all that, G opens the gate", pc, r"^screen: GO\((\d+)\) = 0$", 5, here)
        c.check("the kernel counted every F12", opened is not None and int(opened.group(1)) == presses["f12"], f"{opened and opened.group(1)} of {presses['f12']}")
        done = c.wait("the program gets through all its attempts", pc, r"^port: all (\d+) attempts done$", 60)
        text = pc.text()
        c.check("the PC did not stop", "THE PC STOPS" not in text, text[text.find("THE PC STOPS"):][:200])
        c.check("no attempt got through, and no check failed", "NOT STOPPED" not in text and "FAILED" not in text and "FLOATING POINT" not in text)
        # Every GO answered 0 (opened) or -6 (F12 came after its key), nothing else.
        answers = re.findall(r"^screen: (?:late )?GO\(\d+\) = (-?\d+)$", text, re.M)
        c.check("every GO answered 0 or STATE", set(answers) <= {"0", "-6"} and len(answers) >= presses["g"], f"{len(answers)} answers for {presses['g']} G and {presses['d']} D: {sorted(set(answers))}")
        attempts = [int(n) for n in re.findall(r"^port: attempt (\d+): .*, expect", text, re.M)]
        c.check("the attempts came in their order, each once", done is not None and attempts == list(range(int(done.group(1)))), str(attempts))
        seconds = [int(n) for n in re.findall(r"^screen: (\d+) s$", text, re.M)]
        c.check("the screen's program counted every second", seconds == list(range(1, len(seconds) + 1)) and len(seconds) >= SECONDS - 2, f"{len(seconds)} seconds")
        print(f"        ({presses['g']} G, {presses['f12']} F12, {presses['d']} late GO in {SECONDS} s)", flush=True)
    finally:
        pc.stop()


if __name__ == "__main__":
    run_test("stress", test)
