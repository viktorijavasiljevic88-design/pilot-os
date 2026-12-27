"""T00 "first light": the first slice of Pilot OS starts, shows its strip, and its gate works.

What it does, one numbered check for each point of the test:

    1  The image is there: out/first-light/disk.img and vars.fd, as
       "python3 tools/build.py first-light" builds them.
    2  QEMU starts with the command of section 15.3, on fresh copies of both
       files. Within 90 s COM1 shows the kernel's first lines, and the screen
       shows the strip: PILOT in columns 0 to 7, STOPPED in columns 8 to 17,
       "start 1" in columns 18 to 29, white on red.
    3  While stopped, no "tick" line appears for 3 s. The screen program is
       alive: the bottom row shows the seconds since the start, and they move.
    4  After the key G the strip shows RUNNING, white on blue, and "tick"
       lines arrive with rising numbers.
    5  After the key F12 the strip shows STOPPED within 1 s, no new "tick"
       line arrives for 3 s, and the clock in the bottom row still moves.
    6  QEMU is stopped by its process id. A second start with the same
       vars.fd shows "start 2".
    7  The screenshots of checks 2, 4 and 5 are saved as PNG under out/shots/.
    8  The broken build bad_strip fails at check 2 and nowhere earlier. This
       one is not a check of a normal run: "python3 bench/run.py --broken T00".

The test builds nothing. It reads the screen from screenshots by comparing
8 x 16 blocks with the font (bench/harness/screen.py).
"""

import re
import signal
import time
import types
from pathlib import Path

from harness import ROOT, disk, pilot
from harness.machine import OVMF_VARS
from harness.screen import HEIGHT, WIDTH, Screen, colour_text, field_colour_problem, field_text_problem
from harness.testing import Failed, show_path

NAME = "T00"
TITLE = "first light"

# What builds the image, and where it lies: python3 tools/build.py first-light -> out/first-light/
BUILD = "first-light"

# The broken builds of this test (contract, section 15.8): the cargo feature,
# and the number of the check that must then fail.
BROKEN = {"bad_strip": 2}

# ---------------------------------------------------------------------------
# THE TABLE. Everything that depends on a choice of another builder is here,
# so that whoever joins the parts adjusts one place. The checks below take
# every text, colour, column and time limit from it.
# ---------------------------------------------------------------------------
TABLE = types.SimpleNamespace(
    # Colours of the strip as (letters, background); section 13.1 says "white
    # on blue while running, white on red while stopped" and gives the exact
    # values. floor/screen/src/font.rs has the same ones. A value may also be
    # the name of a colour family ("white", "red", "blue":
    # bench/harness/screen.py), which takes every colour of that name.
    STOPPED=((255, 255, 255), (170, 0, 0)),
    RUNNING=((255, 255, 255), (0, 0, 170)),

    # The fields of the strip as (row, first column, last column): the table of section 13.1.
    PILOT=(0, 0, 7),
    STATE=(0, 8, 17),
    START=(0, 18, 29),

    # The clock of the screen program (section 13.1): its row, and a pattern
    # whose groups are its numbers. The bottom row ends with "on for 12 s".
    CLOCK_ROW=47,
    CLOCK=re.compile(r"on for (\d+) s\s*$"),
    CLOCK_LIMIT=2.0,            # after a start: from the strip to the clock

    # The stand-in "port" says "tick N" through SAY, and SAY writes "name: text".
    # (The kernel's own lines on COM1 are in bench/harness/pilot.py.)
    TICK=pilot.said("port", r"tick (\d+)"),

    # Time limits, in seconds.
    START_LIMIT=90.0,           # check 2 and 6: from the start of QEMU to the strip
    STRIP_AFTER_READY=20.0,     # check 2 and 6: and this soon after "kernel ready" (the harness's own limit: see bench/README.md)
    QUIET=3.0,                  # check 3 and 5: so long no tick line may come
    GO_LIMIT=5.0,               # check 4: from the key G to RUNNING on the strip
    TICKS_LIMIT=5.0,            # check 4: so long the wanted tick lines may take
    TICKS_WANTED=3,             # check 4: so many tick lines, with rising numbers
    TICKS_FLOW=0.5,             # check 5: the tick lines go on for so long before F12, and then one more must come this soon
    STOP_LIMIT=1.0,             # check 5: from the key F12 to STOPPED on the strip
    IN_FLIGHT=0.25,             # check 5: one tick line may still come this soon after F12: it was on its way already
)

CHECKS = {
    1: "the image is there: a disk of the shape of section 9 and a fresh vars.fd",
    2: "the kernel's first lines on COM1, and the strip: PILOT, STOPPED, start 1, white on red",
    3: "while stopped: no tick line for 3 s, and the clock in the bottom row moves",
    4: "after the key G: RUNNING, white on blue, and tick lines with rising numbers",
    5: "after the key F12: STOPPED within 1 s, no new tick line for 3 s, the clock still moves",
    6: "QEMU stopped by its process id; the second start with the same vars.fd shows start 2",
    7: "the screenshots of checks 2, 4 and 5 are PNG files under out/shots/",
}


# ---------------------------------------------------------------------------
# Reading the screen
# ---------------------------------------------------------------------------

def strip_problem(screen, x, state, starts):
    """What is wrong with the strip. None if it shows PILOT, `state` and "start N" in the right colours."""
    if screen.problem:
        return screen.problem + " (the boot program must set the mode 1024 x 768)"
    ink, paper = x.RUNNING if state == "RUNNING" else x.STOPPED
    fields = ((x.PILOT, "PILOT"), (x.STATE, state), (x.START, f"start {starts}"))
    # First every text, then every colour: a strip that says the wrong thing
    # is named for that, and not for the colour that goes with it.
    for field, text in fields:
        if problem := field_text_problem(screen, *field, text):
            return problem
    for field, _ in fields:
        if problem := field_colour_problem(screen, *field, ink, paper):
            return problem
    return None


def clock_of(screen, x):
    """The numbers of the clock in the bottom row, as a tuple. A later reading must be greater."""
    text = screen.text(x.CLOCK_ROW)
    found = x.CLOCK.search(text)
    if not found or not found.groups():
        raise Failed(f'row {x.CLOCK_ROW} shows no clock like "{x.CLOCK.pattern}". It shows "{text.strip()}"')
    return tuple(int(number) for number in found.groups())


def first_clock(pc, x):
    """The clock after a start. The strip is drawn first, and the bottom row a moment later."""
    screen, _ = pc.wait_screen(lambda s: None if x.CLOCK.search(s.text(x.CLOCK_ROW)) else f"no clock in row {x.CLOCK_ROW}", x.CLOCK_LIMIT)
    return clock_of(screen, x)


def clock_must_move(before, screen, x, seconds):
    after = clock_of(screen, x)
    if not after > before:
        raise Failed(f"the clock in row {x.CLOCK_ROW} did not move in {seconds:.1f} s: first {before}, then {after}. "
                     "So nothing shows that the screen program is alive")
    return after


# ---------------------------------------------------------------------------
# The checks
# ---------------------------------------------------------------------------

def image_is_there(t):
    """Check 1. The test builds nothing: it only looks at what the build tool left."""
    disk_file, vars_file = t.image / "disk.img", t.image / "vars.fd"
    for path in (disk_file, vars_file):
        if not path.is_file():
            raise Failed(f"{show_path(path)} is missing. Build it first: python3 tools/build.py {BUILD}")
    try:
        boot = disk.boot_file(disk_file)
    except disk.DiskProblem as problem:
        raise Failed(f"{show_path(disk_file)} is not a disk as section 9 describes it: {problem}") from None
    t.say(f"boot file inside {show_path(disk_file)}: {len(boot):,} bytes, SHA-256 {disk.sha256(boot)[:16]}...")
    if Path(OVMF_VARS).is_file():
        # A used vars.fd has counted starts already and could never show "start 1".
        if vars_file.read_bytes() != Path(OVMF_VARS).read_bytes():
            raise Failed(f"{show_path(vars_file)} is not a fresh copy of {OVMF_VARS}: a PC has been started with it. Build the image again")
    else:
        t.note(f"{OVMF_VARS} is not on this machine, so vars.fd could not be compared with it")
    newer = newer_source(disk_file)
    if newer:
        t.note(f"{show_path(newer)} was changed after {show_path(disk_file)} was built. The test runs on the image, not on the source")


def newer_source(disk_file):
    """A source file of the image that is newer than the image, if the image lies in the build tool's place.

    The test cannot know which source went into an image. It can only say
    that someone has changed a source file since.
    """
    if not (disk_file.parent / "parts").is_dir() or ROOT not in disk_file.resolve().parents:
        return None
    built = disk_file.stat().st_mtime
    sources = [path for folder in ("boot", "kernel", "floor", "crates") for path in (ROOT / folder).rglob("*")
               if path.suffix in (".rs", ".toml", ".ld") and "target" not in path.parts]
    sources += [ROOT / "Cargo.toml", ROOT / "Cargo.lock", ROOT / "bench" / "font8x16.bin"]
    newer = [path for path in sources if path.is_file() and path.stat().st_mtime > built]
    return max(newer, key=lambda path: path.stat().st_mtime) if newer else None


def start(t, pc, x, starts):
    """Checks 2 and 6: the kernel's first lines and the strip, within START_LIMIT of the start of QEMU."""
    t.switch_on(pc, x.START_LIMIT)
    limit = min(x.START_LIMIT - pc.since_start(), x.STRIP_AFTER_READY)
    screen, _ = pc.wait_screen(lambda s: strip_problem(s, x, "STOPPED", starts), max(0.0, limit))
    ink, paper = screen.cells(*x.PILOT)[0].ink, screen.cells(*x.PILOT)[0].paper
    t.say(f'the strip shows "{screen.text(0, 0, x.START[2]).rstrip()}", letters {colour_text(ink)} on {colour_text(paper)}, '
          f"{pc.since_start():.1f} s after the start of QEMU")
    return screen


def stays_stopped(t, pc, x, starts):
    """Check 3: the gate is closed, so port must not run; the screen program must."""
    before = first_clock(pc, x)
    began = time.monotonic()
    ticks = pc.com1.since(0, x.TICK) + pc.com1.watch(x.TICK, x.QUIET)
    if ticks:
        raise Failed(f'{len(ticks)} tick lines came although the gate was never opened. The first: "{ticks[0].text}"')
    screen = pc.screenshot()
    problem = strip_problem(screen, x, "STOPPED", starts)
    if problem:
        raise Failed(f"the strip changed without a key: {problem}")
    after = clock_must_move(before, screen, x, time.monotonic() - began)
    t.say(f"no tick line in {x.QUIET:g} s; the clock went from {before} to {after}")


def opens(t, pc, x, starts):
    """Check 4: G opens the gate."""
    mark = pc.com1.mark()
    pc.press("g")
    screen, took = pc.wait_screen(lambda s: strip_problem(s, x, "RUNNING", starts), x.GO_LIMIT)
    t.say(f"the strip shows RUNNING {took:.2f} s after the key G")
    end = time.monotonic() + x.TICKS_LIMIT
    while len(ticks := pc.com1.since(mark, x.TICK)) < x.TICKS_WANTED:
        if time.monotonic() >= end:
            raise Failed(f"{len(ticks)} tick lines came in the {x.TICKS_LIMIT:g} s after the strip showed RUNNING; {x.TICKS_WANTED} are wanted")
        pc.sleep(0.05)
    numbers = [int(x.TICK.search(line.text).group(1)) for line in ticks]
    if any(later <= earlier for earlier, later in zip(numbers, numbers[1:])):
        raise Failed(f"the numbers of the tick lines do not rise: {numbers}")
    t.say(f"tick lines with the numbers {numbers}")
    return screen


def stops(t, pc, x, starts):
    """Check 5: F12 closes the gate at once."""
    # "No tick line after F12" shows something only if the lines were still
    # coming when the key was pressed. So the test lets them go on for a
    # while, waits for one more, and presses the key right after it.
    pc.sleep(x.TICKS_FLOW)
    mark, end = pc.com1.mark(), time.monotonic() + x.TICKS_FLOW
    while not pc.com1.since(mark, x.TICK):
        if time.monotonic() >= end:
            raise Failed(f"the tick lines ended by themselves before F12: none in {x.TICKS_FLOW:g} s. So nothing could show that F12 stops them")
        time.sleep(0.005)
    pressed = pc.press("f12")
    screen, took = pc.wait_screen(lambda s: strip_problem(s, x, "STOPPED", starts), x.STOP_LIMIT, every=0.02)
    t.say(f"the strip shows STOPPED {took:.2f} s after the key F12")
    before = clock_of(screen, x)

    # One tick line can have been on its way when the key went down: the
    # kernel finishes a line that it has begun. More than one cannot, and a
    # line cannot be on its way for longer than IN_FLIGHT. The harness knows
    # only between which two of its looks a line came, so a line counts as
    # "after the key" only if it came after the key was sent, for sure.
    late_from = pressed + x.IN_FLIGHT
    pc.com1.watch(x.TICK, max(0.0, late_from + x.QUIET - time.monotonic()))
    after_key = [line for line in pc.com1.since(mark, x.TICK) if line.after >= pc.key_sent]
    late = [line for line in after_key if line.after > late_from]
    if late or len(after_key) > 1:
        first = (late or after_key[1:])[0]
        raise Failed(f'{len(after_key)} tick lines came after F12, {len(late)} of them later than {x.IN_FLIGHT:g} s after it. '
                     f'For example "{first.text}", at least {first.after - pc.key_sent:.2f} s after the key. '
                     "At most one line can have been on its way. The gate did not stop the program")
    last = pc.screenshot()
    problem = strip_problem(last, x, "STOPPED", starts)
    if problem:
        raise Failed(f"{x.QUIET:g} s after F12 the strip does not show STOPPED any more: {problem}")
    after = clock_must_move(before, last, x, time.monotonic() - pressed)
    t.say(f"{len(after_key)} tick line{'' if len(after_key) == 1 else 's'} on the way at F12, none later; the clock went from {before} to {after}")
    return screen


def starts_again(t, pc, x):
    """Check 6: a power cut, then a second start with the same disk.img and vars.fd."""
    pid = pc.pid
    pc.stop()
    if pc.process.returncode != -signal.SIGKILL:
        raise Failed(f"QEMU (process {pid}) did not end by the harness's kill: its code is {pc.process.returncode}")
    t.say(f"QEMU stopped by its process id {pid}")
    # Section 4: after every start the screen shows STOPPED again.
    start(t, pc, x, starts=2)


def pictures(t, shots):
    """Check 7: each saved picture is a PNG under out/shots/ and shows what the screenshot showed."""
    for label, (path, screen) in shots.items():
        if not path.is_file():
            raise Failed(f"the screenshot of {label} is not at {show_path(path)}")
        if path.resolve().parent != t.shots_dir.resolve():
            raise Failed(f"{show_path(path)} is not in {show_path(t.shots_dir)}")
        with open(path, "rb") as file:
            if file.read(8) != b"\x89PNG\r\n\x1a\n":
                raise Failed(f"{show_path(path)} is not a PNG file")
        saved = Screen.from_file(path)
        if (saved.width, saved.height) != (WIDTH, HEIGHT) or saved.grid != screen.grid:
            raise Failed(f"{show_path(path)} does not show the same text as the screenshot it was saved from")
    t.say("saved: " + ", ".join(show_path(path) for path, _ in shots.values()))


def run(t, table=None):
    x = table or TABLE
    shots = {}
    with t.check(1, CHECKS[1]):
        image_is_there(t)
    pc = t.machine()
    with t.check(2, CHECKS[2]):
        screen = start(t, pc, x, starts=1)
        shots["check 2"] = (t.shot(screen, "2-stopped"), screen)
    with t.check(3, CHECKS[3]):
        stays_stopped(t, pc, x, starts=1)
    with t.check(4, CHECKS[4]):
        screen = opens(t, pc, x, starts=1)
        shots["check 4"] = (t.shot(screen, "4-running"), screen)
    with t.check(5, CHECKS[5]):
        screen = stops(t, pc, x, starts=1)
        shots["check 5"] = (t.shot(screen, "5-stopped-again"), screen)
    with t.check(6, CHECKS[6]):
        starts_again(t, pc, x)
    with t.check(7, CHECKS[7]):
        pictures(t, shots)
