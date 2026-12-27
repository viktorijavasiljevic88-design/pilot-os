"""T19 "a Linux shell": the BusyBox of Ubuntu, unchanged, does on our own kernel what it does on Linux.

The image out/test/, world 0.

    1  shell-test.sh from appendix B of the contract prints what it prints
       on Linux: exit code 0 and exactly 111 bytes, with their SHA-256.
    2  200 forks in a row work, and `sleep 1` takes at least a second. Then
       the same programs run as before: no process is left over.

Then once more, without the sleep, on the image out/test-shake_spaces/, whose
kernel empties all spaces of the world at every tenth return from ENTER. The
spaces are only a cache (section 7), so a program must not notice it.

The broken build bad_cow lets parent and child write into each other's memory
after a fork. It must fail at check 1.

The test builds nothing. Build first: python3 tools/build.py test, and the
same with --bad shake_spaces.
"""

import hashlib
import re
import time

import t00_first_light as t00
from harness import ROOT
from harness.agent import Caller, output
from harness.testing import Failed
from t01_start_and_record_code import go, start

NAME = "T19"
TITLE = "a Linux shell"
BUILD = "test"
BROKEN = {"bad_cow": 1}
# run.py runs the test once more for each test feature, on its own image.
FEATURES = {"shake_spaces": {"shaken": True}}

CHECKS = {
    1: "shell-test.sh prints exactly what it prints on Linux",
    2: "200 forks in a row and sleep 1; then no process is left over",
}

CONTRACT = ROOT / "docs/first-version.md"
BYTES = 111
LIMIT = 120             # seconds for one command; with shaken spaces everything takes longer
FORKS = "i=0; while [ $i -lt 200 ]; do (exit 3); [ $? = 3 ] || echo wrong; i=$((i+1)); done; echo forks $i"
# The command line of every process but the shell of this command.
PROCESSES = "for p in /proc/[0-9]*; do [ ${p#/proc/} = $$ ] || tr '\\0' ' ' < $p/cmdline; done 2>/dev/null; echo end"


def appendix():
    """The script of appendix B, and the start of the sum that the contract names for its output."""
    text = CONTRACT.read_text()
    script = re.search(r"^\*\*B\. `shell-test\.sh`\*\*.*?^```(?:sh)?\n(.*?)^```", text, re.M | re.S)[1]
    return script, re.search(rf"It must print \({BYTES} bytes, SHA-256 `([0-9a-f]{{64}})`\)", text)[1]


def as_on_linux(t, agent):
    """Check 1."""
    script, wanted = appendix()
    agent.good("write", path="/root/shell-test.sh", text=script)
    text, _ = agent.good("run", LIMIT + 10.0, cmd="sh /root/shell-test.sh > /root/out; echo exit $?; wc -c < /root/out; sha256sum < /root/out", seconds=LIMIT)
    got = output(text)[1].split()
    if got[:4] != ["exit", "0", str(BYTES), wanted]:
        shown, _ = agent.good("run", cmd="head -c 2000 /root/out")
        raise Failed(f"the script must end with exit 0 and print {BYTES} bytes with the sum {wanted}, but there is {got}: {shown!r}")
    t.say(f"exit code 0 and the {BYTES} bytes that Linux prints")


def forks(t, agent, shaken):
    """Check 2."""
    before, _ = agent.run(PROCESSES)
    began = time.monotonic()
    text, _ = agent.run(FORKS, limit=LIMIT + 10.0, seconds=LIMIT)
    if text.split() != ["forks", "200"]:
        raise Failed(f"200 forks must all come back with their own exit code, but it gives {text[-300:]!r}")
    t.say(f"200 forks after {time.monotonic() - began:.1f} s")
    if not shaken:
        head = output(agent.good("run", cmd="sleep 1")[0])[0]
        if not (took := re.match(r"exit 0, (\d+\.\d) s, ", head)) or float(took[1]) < 1.0:
            raise Failed(f"sleep 1 must take at least a second, but it says {head!r}")
    after, _ = agent.run(PROCESSES)
    if after != before:
        raise Failed(f"no process may be left over, but before there was {before!r}, and now there is {after!r}")


def run(t, shaken=False):
    x = t00.TABLE
    pc = t.machine()
    with t.check(1, CHECKS[1]):
        start(t, pc, x, 1)
        go(pc, x, 1)
        agent = Caller(pc)
        as_on_linux(t, agent)
    with t.check(2, CHECKS[2]):
        forks(t, agent, shaken)
        t.disk_is_right(pc)
