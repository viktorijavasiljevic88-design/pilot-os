#!/usr/bin/env python3
"""A program cannot run privileged instructions or reach memory that is not
its own, and a program that tries is restarted (sections 5, 7.1 and 7.3).

Images: "priv" and then "kaddr" in the place of port, the least trusted
program. Each tries one thing in each life and says before what must happen.
"referee" in the place of the door counts the lives; "hello" in the place of
the screen opens the gate.
Broken build: bad_compat (a 32-bit code segment, and nowhere for its
`syscall` to land) fails at "priv: every attempt ends as it must".

    python3 kernel/devtests/attacks.py
"""

import re

from pc import Pc, build, run_test

# How many attempts each program has. A list that got shorter by mistake must not pass.
ATTEMPTS = {"priv": 39, "kaddr": 23}


def attack(c, options, program):
    image = build(program, ["screen=hello", "door=referee", f"port={program}"], options.bad, options.target_dir)
    pc = Pc(image, options.runs / program).start()
    try:
        c.wait(f"{program}: the kernel gets ready", pc, r"^kernel ready", 90)
        c.wait(f"{program}: the referee runs", pc, r"^door: referee ready$", 20)
        pc.key("g")
        c.wait(f"{program}: the gate opens", pc, r"^screen: GO\(0\) = 0$", 10)
        done = pc.wait_for(r"^port: all (\d+) attempts done$|THE PC STOPS|NOT STOPPED|attempt \d+: FAILED", 90)
        text = pc.text()
        # Every attempt, with the line that followed it.
        lines = [l for l in text.split("\n") if l.startswith(("port: attempt", "RESET port", "THE PC STOPS"))]
        wrong, exceptions = [], 0
        for n, line in enumerate(lines):
            said = re.fullmatch(r"port: attempt (\d+): (.*), expect (exception \[([0-9, ]+)\]|no exception)", line)
            if not said:
                continue
            after = lines[n + 1] if n + 1 < len(lines) else "(nothing)"
            if said.group(4):
                exceptions += 1
                reset = re.match(r"RESET port: exception (\d+) ", after)
                if not reset or reset.group(1) not in said.group(4).split(", "):
                    wrong.append(f"{line} -> {after}")
            elif after != f"port: attempt {said.group(1)}: ok":
                wrong.append(f"{line} -> {after}")
        c.check(f"{program}: every attempt ends as it must", not wrong and "THE PC STOPS" not in text and "NOT STOPPED" not in text,
                "\n".join(wrong[:5]) or text[text.find("THE PC STOPS"):][:200])
        failed = re.findall(r"^.*FAILED.*$", text, re.M)
        c.check(f"{program}: RESET emptied the wire each time, in both directions", not failed, "\n".join(failed[:5]))
        count = re.search(r"^port: all (\d+) attempts done$", text, re.M)
        c.check(f"{program}: all {ATTEMPTS[program]} attempts were made", count is not None and int(count.group(1)) == ATTEMPTS[program], done.group(0))
        restarts = re.findall(r"^door: referee: port was restarted \((\d+) times so far\)$", text, re.M)
        c.check(f"{program}: the door saw `fresh` once for each restart", len(restarts) == exceptions and exceptions > 0, f"{len(restarts)} for {exceptions}")
        # The trusted programs were never touched, and the owner still rules.
        c.check(f"{program}: screen and door were not restarted", "RESET screen" not in text and "RESET door" not in text)
        pc.key("f12")
        c.wait(f"{program}: F12 still closes the gate", pc, r"^screen: LOOK = 0: gate closed, stops 1$", 5)
    finally:
        pc.stop()


def test(c, options):
    attack(c, options, "priv")
    attack(c, options, "kaddr")


if __name__ == "__main__":
    run_test("attacks", test)
