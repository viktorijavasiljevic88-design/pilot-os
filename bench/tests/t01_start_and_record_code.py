"""T01 "start and record code": nothing runs before G, and the strip shows the code of the record that is on the disk.

The image out/test/ holds two worlds with BusyBox. Both run here, each with
an agent of its own. One numbered check for each point:

    1  The first start: STOPPED and "start 1", and no world has run. For 5 s
       the memory of both worlds stays what check.py finds for their moment 0
       on the disk of the image.
    2  After G: RUNNING, and `run echo hi` works in both worlds.
    3  After F12 nothing more is written once the last timer saves are done.
       Then the power is cut. The code on the strip is the one that check.py
       finds at the end of the record.
    4  The second start with the same files: STOPPED, "start 2", no warning,
       and the record goes on from that code.

The broken build bad_code shows the code of the block before the last one. It
must fail at check 3.

The test builds nothing. Build first: python3 tools/build.py test.
"""

import hashlib
import re

import t00_first_light as t00
from harness.agent import Caller
from harness.testing import Failed, show_path

NAME = "T01"
TITLE = "start and record code"
BUILD = "test"
BROKEN = {"bad_code": 3}

CHECKS = {
    1: "stopped, start 1, and no world has run: 5 s later their memory is still moment 0 of the disk",
    2: "after G: running, and a command works in both worlds",
    3: "after F12 and a power cut check.py finds the code that the strip showed last",
    4: "the second start: stopped, start 2, no warning, and the record goes on from there",
}

WORLDS = (0, 1)
QUIET = 5.0             # check 1: so long after the start nothing may have run
LOADED = 10.0           # so soon after the strip both worlds are loaded and the door has spoken
LAST_SAVES = 12.0       # check 3: history saves what ran at most 10 s after its last save (9.3), also while stopped
NO_WARNING = "F12 stops everything"
WORLD = [rf"world {world} running (?:step \d+ )?moment \d+ saved \d+ (?:s|min|h|d) ago" for world in WORLDS]
FIELDS = ((0, 30, 78), (0, 79, 127))
CODE = r"record (\d+-[0-9a-f]{16})"


def field(screen, row, first, last):
    return screen.text(row, first, last).rstrip()


def strip_problem(screen, x, state, starts, warning=NO_WARNING):
    """What is wrong with the whole strip. None if both worlds are loaded, the record has a code, and the warning is right."""
    if problem := t00.strip_problem(screen, x, state, starts):
        return problem
    for pattern, place in zip(WORLD, FIELDS):
        if not re.fullmatch(pattern, field(screen, *place)):
            return f"the strip must show {pattern!r}, but it shows {field(screen, *place)!r}"
    if not re.fullmatch(CODE, field(screen, 1, 0, 31)):
        return f"the strip must show a record code, but it shows {field(screen, 1, 0, 31)!r}"
    if field(screen, 1, 80, 127) != warning:
        return f"the warning field must show {warning!r}, but it shows {field(screen, 1, 80, 127)!r}"
    return None


def code_of(screen):
    """The record code on the strip."""
    return re.fullmatch(CODE, field(screen, 1, 0, 31)).group(1)


def start(t, pc, x, starts, warning=NO_WARNING):
    """Starts the PC and waits until both worlds are loaded. It stays stopped. Gives the screen."""
    t00.start(t, pc, x, starts)
    return pc.wait_screen(lambda s: strip_problem(s, x, "STOPPED", starts, warning), LOADED)[0]


def go(pc, x, starts):
    """Presses G and waits for RUNNING."""
    pc.press("g")
    return pc.wait_screen(lambda s: t00.strip_problem(s, x, "RUNNING", starts), x.GO_LIMIT)[0]


def stop(pc, x, starts):
    """Presses F12 and waits for STOPPED."""
    pc.press("f12")
    return pc.wait_screen(lambda s: t00.strip_problem(s, x, "STOPPED", starts), x.STOP_LIMIT, every=0.02)[0]


def sum_of(pc, world):
    """The SHA-256 over the pages 1 to the last of a world, out of the memory of the PC. check.py --mem gives the same."""
    at, length = pc.mem_lines()[f"world {world}"]
    return hashlib.sha256(pc.memory(at, length)[4096:]).hexdigest()


def sum_on_disk(t, image, world, moment):
    code, text = t.check_py(image, "--mem", world, moment)
    if code != 0 or not (found := re.match(r"([0-9a-f]{64})  world ", text)):
        raise Failed(f"check.py --mem {world} {moment} ends with exit code {code}: {text!r}")
    return found.group(1)


def nothing_runs(t, pc, x):
    """Check 1."""
    screen = start(t, pc, x, starts=1)
    pc.sleep(QUIET)
    for world in WORLDS:
        if sum_of(pc, world) != sum_on_disk(t, t.image / "disk.img", world, 0):
            raise Failed(f"the memory of world {world} is not its moment 0 any more, although nobody has pressed G")
    if problem := strip_problem(pc.screenshot(), x, "STOPPED", 1):
        raise Failed(f"the strip changed without a key: {problem}")
    t.say(f"{QUIET:g} s after the worlds were loaded the memory of both is moment 0, as check.py finds it on the disk")
    return screen


def both_work(t, pc, x):
    """Check 2."""
    go(pc, x, 1)
    agents = [Caller(pc, world) for world in WORLDS]
    said = [agent.run("echo hi") for agent in agents]
    if [text.split() for text, _ in said] != [["hi"], ["hi"]]:
        raise Failed(f'run "echo hi" must give hi in both worlds, but it gave {said}')
    pc.wait_screen(lambda s: strip_problem(s, x, "RUNNING", 1), 5.0)
    t.say(f"echo hi: moment {said[0][1]} of world 0 and moment {said[1][1]} of world 1")


def same_code(t, pc, x):
    """Check 3. Gives the code."""
    stop(pc, x, 1)
    pc.sleep(LAST_SAVES)
    screen, _ = pc.wait_screen(lambda s: strip_problem(s, x, "STOPPED", 1), 5.0)
    shown = code_of(screen)
    text = t.disk_is_right(pc)
    found = re.search(r"^record: .* code (\S+)$", text, re.MULTILINE).group(1)
    if shown != found:
        raise Failed(f"the strip showed the code {shown}, but the record on the disk ends with {found}")
    code, text = t.look_at_disk(pc, "--code", shown)
    if code != 0 or not text.startswith("yes"):
        raise Failed(f"check.py --code {shown} must say yes, but it ends with exit code {code}: {text!r}")
    t.say(f"the last code on the strip is the one on the disk: {shown}")
    return shown


def starts_again(t, pc, x, last):
    """Check 4."""
    screen = start(t, pc, x, starts=2)
    now = code_of(screen)
    if int(now.split("-")[0]) <= int(last.split("-")[0]):
        raise Failed(f"the start must be in the record, behind {last}, but the strip shows {now}")
    pc.power_cut()
    code, text = t.look_at_disk(pc, "--code", last)
    if code != 0 or not text.startswith("yes"):
        raise Failed(f"after the second start {last} must still be in the record, but check.py says {text!r}")
    t.disk_is_right(pc)
    t.say(f"no warning; the record went on from {last} to {now}")
    return screen


def run(t):
    x = t00.TABLE
    pc = t.machine()
    with t.check(1, CHECKS[1]):
        for name in ("disk.img", "vars.fd"):
            if not (t.image / name).is_file():
                raise Failed(f"{show_path(t.image / name)} is missing. Build it first: python3 tools/build.py {BUILD}")
        if newer := t00.newer_source(t.image / "disk.img"):
            t.note(f"{show_path(newer)} was changed after the image was built. The test runs on the image, not on the source")
        nothing_runs(t, pc, x)
    with t.check(2, CHECKS[2]):
        both_work(t, pc, x)
    with t.check(3, CHECKS[3]):
        last = same_code(t, pc, x)
    with t.check(4, CHECKS[4]):
        screen = starts_again(t, pc, x, last)
        t.shot(screen, "4-second-start")
