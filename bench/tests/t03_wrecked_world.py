"""T03 "a wrecked world comes back": whatever root does to its own world kernel, the world can be used again.

The image out/test/, world 0. The code of the world kernel lies in its own
world, and /boot/world.map names every function.

    1  (a) One step writes a file. The next one fills all code of the running
           world kernel with zeros. Within 10 s the world runs again, the file
           is there, and the tool `steps` shows the break.
    2  (b) The main loop of the world kernel becomes a loop without end, so
           the world is not broken but answers nothing any more. `run true`
           with 2 s ends after about 7 s with an error that names a moment to
           go back to, and `back` to this moment works.
    3  (c) A step ends and leaves a program behind that fills the code with
           zeros one second later. So each time the world comes back, it
           breaks again. After three breaks it stays stopped, and the strip
           says so. `back` to an older moment works.

The broken build bad_noreturn ignores that a world broke. It must fail at
check 1.

The test builds nothing. Build first: python3 tools/build.py test.
"""

import re
import time

import t00_first_light as t00
from harness.agent import Caller, must_be_four_lines
from harness.testing import Failed
from t01_start_and_record_code import FIELDS, field, go, start

NAME = "T03"
TITLE = "a wrecked world comes back"
BUILD = "test"
BROKEN = {"bad_noreturn": 1}

CHECKS = {
    1: "all code of the running world kernel is zero, and within 10 s the world runs again",
    2: "a world that answers nothing any more: the run ends with a moment to go back to, and back works",
    3: "after three breaks the world stays stopped, the strip says so, and back to an older moment works",
}

BACK_WITHIN = 10.0
GRACE = 5               # so long the door waits for the world after the limit of a command (10.8)
SLACK = 3.0
THREE_BREAKS = 40.0
STAYS_STOPPED = "WORLD 0 BROKE 3 TIMES: IT STAYS STOPPED"
# The pages from the first function to the last one.
WRECK = """set -- $(awk '{ if (!from || $1 < from) from = $1; if ($1 + $2 > to) to = $1 + $2 } END { print int(from / 4096), int((to + 4095) / 4096) }' /boot/world.map)
dd if=/dev/zero of=/dev/world bs=4096 seek=$1 count=$(($2 - $1)) conv=notrunc 2>&1"""


def works(agent):
    """The world runs commands, and it holds the file of the first step."""
    text, _ = agent.run("cat /root/kept; echo works")
    if text.split() != ["kept", "works"]:
        raise Failed(f"the world must run a command and hold the file of the step before, but it gives {text!r}")


def comes_back(t, agent):
    """Check 1."""
    _, kept = agent.good("write", path="/root/kept", text="kept\n")
    began = time.monotonic()
    text = agent.bad("run", limit=BACK_WITHIN, cmd=WRECK, seconds=2)
    if "the world broke" not in text or f"at moment {kept} again" not in text:
        raise Failed(f"the step that wrecked the world must end with an error that says so and names moment {kept}, but it gives {text!r}")
    works(agent)
    took = time.monotonic() - began
    if took > BACK_WITHIN:
        raise Failed(f"the world worked again after {took:.1f} s, not within {BACK_WITHIN:g} s")
    listed, _ = agent.good("steps")
    for pattern in (r"broke +exception \d+ at 0x", r"put back +\(before: moment \d+\) the world broke"):
        if not re.search(pattern, listed):
            raise Failed(f"the tool steps must show {pattern!r}, but it says {listed!r}")
    t.say(f"{took:.1f} s after the step began the world works again; the agent heard: {text.splitlines()[1]!r}")


def answers_nothing(t, agent):
    """Check 2."""
    text, last = agent.run("grep '4core4turn$' /boot/world.map")
    at = int(text.split()[0])
    # jmp to itself, at the start of the function that the main loop calls in every round: both bytes in one write
    agent.bad("run", limit=20.0, cmd=f"printf '\\353\\376' | dd of=/dev/world bs=2 seek={at // 2} conv=notrunc", seconds=1)
    began = time.monotonic()
    text = agent.bad("run", limit=20.0, cmd="true", seconds=2)
    took = time.monotonic() - began
    offered = re.search(r"back to moment (\d+) with back", text)
    if not offered or not 2 + GRACE - 0.5 <= took <= 2 + GRACE + SLACK:
        raise Failed(f"about {2 + GRACE} s after it was asked, run true must end with an error that names a moment to go back to, "
                     f"but after {took:.1f} s it gives {text!r}")
    moment = int(offered[1])
    if moment != last:
        raise Failed(f"the error must name moment {last}, the last one that the world made with an answer, but it names {moment}")
    agent.good("back", to=moment, note="T03")
    works(agent)
    t.say(f"after {took:.1f} s: {text.splitlines()[1]!r}; back to moment {moment} works")


def stays_stopped(t, pc, agent, x):
    """Check 3."""
    _, before = agent.run("echo before")
    agent.run(f"(sleep 1; {WRECK}) > /dev/null 2>&1 &")
    began = time.monotonic()

    def problem(screen):
        said, world = field(screen, 1, 80, 127), field(screen, *FIELDS[0])
        return None if said == STAYS_STOPPED and world.startswith("world 0 broken ") else f"the strip shows {world!r} and the warning {said!r}"

    screen, _ = pc.wait_screen(problem, THREE_BREAKS)
    took = time.monotonic() - began
    t.shot(screen, "stays-stopped")
    must_be_four_lines(why := agent.bad("run", cmd="echo hi"))
    if "broke 3 times" not in why:
        raise Failed(f"a command for a world that stays stopped must say why, but it gives {why!r}")
    listed = agent.good("steps")[0]
    if (breaks := len(re.findall(r"broke +exception \d+ at 0x", listed))) != 4:
        raise Failed(f"the tool steps must show the break of check 1 and three more, but it shows {breaks}: {listed!r}")
    agent.good("back", to=before, note="T03")
    works(agent)
    pc.wait_screen(lambda s: t00.strip_problem(s, x, "RUNNING", 1) or (None if field(s, 1, 80, 127) != STAYS_STOPPED else "the warning is still there"), 5.0)
    t.say(f"three breaks in {took:.0f} s, and then {STAYS_STOPPED!r}; back to moment {before} works")


def run(t):
    x = t00.TABLE
    pc = t.machine()
    with t.check(1, CHECKS[1]):
        start(t, pc, x, 1)
        go(pc, x, 1)
        agent = Caller(pc)
        comes_back(t, agent)
    with t.check(2, CHECKS[2]):
        answers_nothing(t, agent)
    with t.check(3, CHECKS[3]):
        stays_stopped(t, pc, agent, x)
        t.disk_is_right(pc)
