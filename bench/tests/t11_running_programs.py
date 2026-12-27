"""T11 "going back brings back running programs": they go on in the middle of what they did, and no random number comes twice.

The image out/test/, world 0. A loop of the shell counts and writes every
number into a pipe; a second loop reads the pipe and adds each number to a
file that it keeps open. A third one prints 16 random values of 16 bytes
each second. While they run, a step makes the moment m.

    1  F12. When history has saved the world for the last time, the memory of
       the world is, byte for byte, its newest moment on the disk, as check.py
       finds it there. The programs have written to it only through their
       own spaces.
    2  G. The programs run on for 20 s. Then root lets the world kernel hang,
       with its stack pointer at 0. F12, and the owner puts the world back to
       m: the memory is what check.py finds in m, and the count is that of m.
    3  G. The loops go on from there: in the file every number stands once,
       in order. No random value comes that has come before. (The registers
       of the hanging world kernel must have been replaced for that.)
    4  In the workbench on this computer (world/test.py W19 e): the shell
       test with put-backs at random places. Every second time the world
       comes back on another wire, so the world kernel must read `WorldInfo`
       again.

Broken builds: bad_dirty does not see what programs write through their
spaces: check 1. bad_regs lets a world that goes back keep its registers, and
bad_random_pool keeps random bytes in the memory of the world: check 3.

The test builds nothing. Build first: python3 tools/build.py test, and python3
world/build.py for check 4.
"""

import re
import subprocess
import sys

import t00_first_light as t00
from harness import ROOT
from harness.agent import Caller, output
from harness.busy import Counter
from harness.owner import Owner
from harness.testing import Failed, NotTested
from t01_start_and_record_code import FIELDS, field, go, start, stop, sum_of, sum_on_disk

NAME = "T11"
TITLE = "going back brings back running programs"
BUILD = "test"
BROKEN = {"bad_dirty": 1, "bad_regs": 3, "bad_random_pool": 3}

CHECKS = {
    1: "after F12 the memory of the world is its newest moment on the disk",
    2: "20 s later the owner puts the world back to an earlier moment: its memory is that moment",
    3: "after G the programs go on from there, and no random value comes twice",
    4: "in the workbench: put-backs at random places, every second one with another wire",
}

SAVED = 12.0            # seconds after F12: by then history has saved a world that has changed
MORE = 20.0
COUNT = """i=0; while :; do i=$((i+1)); echo "MARK $i."; done | { exec 3> /tmp/MARK; while read line; do echo "$line" >&3; done; }"""
# 16 bytes on a line. Every program that starts takes 16 random bytes, too. So most of all that
# are handed out must be printed here, or a value could come twice where nobody sees it.
AT_ONCE = 16
RANDOM = f"while :; do dd if=/dev/urandom bs={AT_ONCE * 16} count=1 2>/dev/null | od -An -v -tx1 | tr -d ' '; sleep 1; done"
# xor esp, esp; jmp to itself: all four bytes in one write
HANG = "printf '\\061\\344\\353\\376' | dd of=/dev/world bs=4 seek=AT conv=notrunc"


class Moment:
    """The moment m: a step that says how far both programs are."""

    def __init__(self, agent, counter, random):
        text, self.number = agent.run(f"tail -n 1 /tmp/{counter.mark}; wc -l < /var/pilot/out/{random}")
        count, values = re.fullmatch(r"\S+ (\d+)\.\s+(\d+)\s*", text).groups()
        # Between these lines and the end of the step the programs run on, but not for a second.
        self.count, self.values = int(count), int(values) + AT_ONCE


def values_of(agent, random):
    """All random values that the program has printed so far. In pieces: of a long output an answer shows only the beginning and the end."""
    values = []
    while more := agent.run(f"tail -n +{len(values) + 1} /var/pilot/out/{random} | head -n 200")[0].split():
        values += more
    return values


def pieces(values):
    """Every 16 bytes in a row of what was printed, wherever they begin.

    The broken build hands the same bytes out again, but not cut in the same way: other programs take some in between.
    """
    text = "".join(values)
    return {text[i:i + 32] for i in range(0, len(text) - 31, 2)}


def newest_is_on_the_disk(t, pc, x, counter):
    """Check 1. Gives how far the count is."""
    stop(pc, x, 1)
    pc.sleep(SAVED)
    shown = field(pc.screenshot(), *FIELDS[0])
    if not (found := re.search(r" moment (\d+) ", shown)):
        raise Failed(f"the strip must show the moment of world 0, but it shows {shown!r}")
    moment, now = int(found[1]), sum_of(pc, 0)
    # The disk stands still now, so check.py can read it while the PC is on.
    if (saved := sum_on_disk(t, pc.run / "disk.img", 0, moment)) != now:
        raise Failed(f"the memory of the stopped world must be its moment {moment}, but its sum is {now}, and on the disk there is {saved}")
    count = counter.look()
    t.say(f"moment {moment}: the same sum in the memory and on the disk; the count stands at {count}")
    return count


def goes_back(t, pc, x, agent, owner, counter, random, m, later):
    """Check 2. Gives the random values that have come until then, and the count at m."""
    go(pc, x, 1)
    pc.sleep(MORE)
    at = int(agent.run("grep '4core4turn$' /boot/world.map")[0].split()[0])
    values, last = values_of(agent, random), counter.look()
    if last <= later or len(set(values)) != len(values) or len(values) < m.values + 10 * AT_ONCE:
        raise Failed(f"for {MORE:g} s the programs must run on, but the count went from {later} to {last}, "
                     f"and of {len(values)} random values {m.values} were there at moment {m.number}")
    agent.start("run", cmd=HANG.replace("AT", str(at // 4)), seconds=1)
    pc.sleep(2.0)
    stop(pc, x, 1)
    pc.sleep(SAVED)
    owner.back(0, m.number)
    if (now := sum_of(pc, 0)) != (saved := sum_on_disk(t, pc.run / "disk.img", 0, m.number)):
        raise Failed(f"world 0 is back at moment {m.number}, and its memory must have the sum {saved}, but it has {now}")
    count = counter.look()
    if not m.count <= count <= later:
        raise Failed(f"the step of moment {m.number} saw the count at {m.count}, and at the first F12 it was {later}, but after going back it stands at {count}")
    t.say(f"the count went on to {last}; back at moment {m.number} it is {count}, and the memory is this moment")
    return values, count


def go_on(t, pc, x, agent, counter, random, m, values, count):
    """Check 3."""
    go(pc, x, 1)
    text, error, _ = agent.result("run", 30.0)
    if not error or "the owner put the whole world back" not in text:
        raise Failed(f"the step that let the world hang must end with an error that says that the owner put the world back, but it gives {text!r}")
    # What was in the pipe at m has come through when the file is longer than the count was.
    file = f"/tmp/{counter.mark}"
    agent.run(f"while [ $(wc -l < {file}) -le {count} ]; do sleep 0.2; done", limit=40.0, seconds=30)
    pc.sleep(3.0)
    if (now := counter.look()) <= count:
        raise Failed(f"after G the count must go on from {count}, but it stands at {now}")
    new = values_of(agent, random)[m.values:]
    twice = pieces(new) & pieces(values)
    if len(new) < 10 or twice:
        raise Failed(f"after going back new random values must come, but in the {len(new)} that came, {len(twice)} times 16 bytes have come before")
    # Stopping the job loses what is in the pipe at that time, so the file is shorter than the count.
    agent.good("job", job=counter.job, stop=True)
    text, _ = agent.run(f"awk '$2 != NR \".\" {{ print \"line \" NR \": \" $0; exit }} END {{ print NR }}' {file}")
    if not text.strip().isdigit():
        raise Failed(f"in {file} every number from 1 on must stand once and in order, but awk says {text!r}")
    t.say(f"the count went on from {count} to {int(text)} without a gap; {len(new)} new random values, none of the {len(values)} old ones again")


def other_wire(t):
    """Check 4."""
    if not (ROOT / "out/world/worldhost").is_file():
        raise NotTested("the workbench is not built: python3 world/build.py")
    done = subprocess.run([sys.executable, str(ROOT / "world/test.py"), "W19", "e"], stdin=subprocess.DEVNULL, capture_output=True, text=True)
    if done.returncode == 3:
        raise NotTested(done.stdout.splitlines()[-1])
    if done.returncode != 0:
        raise Failed(f"world/test.py W19 e ends with exit code {done.returncode}: {(done.stdout + done.stderr)[-600:]}")
    t.say(done.stdout.splitlines()[0])


def run(t):
    x = t00.TABLE
    pc = t.machine()
    with t.check(1, CHECKS[1]):
        start(t, pc, x, 1)
        go(pc, x, 1)
        agent, owner = Caller(pc), Owner(pc)
        random = agent.job(RANDOM)
        counter = Counter(agent, COUNT)
        pc.sleep(2.0)
        m = Moment(agent, counter, random)
        pc.sleep(2.0)
        later = newest_is_on_the_disk(t, pc, x, counter)
    with t.check(2, CHECKS[2]):
        values, count = goes_back(t, pc, x, agent, owner, counter, random, m, later)
    with t.check(3, CHECKS[3]):
        go_on(t, pc, x, agent, counter, random, m, values, count)
        t.disk_is_right(pc)
    with t.check(4, CHECKS[4]):
        other_wire(t)
