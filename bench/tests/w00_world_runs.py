"""W00 "a world runs": BusyBox, unchanged, in world 0 on our own kernel.

The image out/world-slice/ holds the kernel, the screen, history, world 0
(the world kernel worldsys and the files of seed/busybox) and a stand-in for
the door, which plays an agent with a fixed list of commands.
floor/doorlist/src/main.rs has that list and says what the lines of the door
look like. One numbered check for each point:

    1  The image starts, the strip shows STOPPED, the stand-in says what it
       is, history has loaded world 0 from the disk, and for 3 s nothing from
       the world appears on COM1.
    2  After the key G: "echo hello" gives exit 0 and hello; "uname -r" gives
       6.6.0-pilot.
    3  The shell test of appendix B gives exit 0 and exactly its 111 bytes.
    4  "sleep 1" takes at least 1.0 s; 200 forks in a row work and no process
       is left over.
    5  F12 while a shell loop counts: at most one more line, none later than
       1 s after the key and none in the 3 s after that. In these 3 s world
       memory stands still. The one exception: history may save the world once
       more, and then the registers of the program that was running go into
       their frame, at most two pages. The clock in the bottom row goes on.
       After G the loop goes on where it was and ends well.
    6  A moment is taken while a loop counts, the loop runs on, the world is
       put back, and the loop goes on from the count of the moment.

The broken build bad_stop_world lets worlds run while the gate is closed. It
must fail at check 5. It cannot fail earlier: the stand-in for the door does
not look at the world's wire before the gate opens for the first time.

The test builds nothing. Build first: python3 tools/build.py world-slice.
"""

import hashlib
import re
import time

import t00_first_light as t00
from harness import pilot
from harness.testing import Failed, show_path

NAME = "W00"
TITLE = "a world runs"
BUILD = "world-slice"
BROKEN = {"bad_stop_world": 5}

CHECKS = {
    1: "the image starts, the strip shows STOPPED, and for 3 s nothing comes from the world",
    2: "after the key G: echo hello, and uname -r says 6.6.0-pilot",
    3: "the shell test of appendix B: exit 0 and exactly its 111 bytes",
    4: "sleep 1 takes at least 1.0 s; 200 forks in a row, and no process is left over",
    5: "F12 while a loop counts: the world stands still, the clock goes on; after G the loop goes on and ends well",
    6: "the world goes back to a moment in the middle of a loop, and the loop goes on from there",
}

# What the shell test must print (contract, appendix B).
SHELL_TEST_BYTES = 111
SHELL_TEST_SHA256 = "3482ae9b7bffff5dadec67e50e9352f5c555d83cbf4e8616da3b9210fec04e09"

# Time limits, in seconds. The strip, the clock and the start come from T00.
QUIET = 3.0             # checks 1 and 5: so long nothing may come from the world
STOP_LIMIT = 1.0        # check 5: from the key F12 until the world stands still
LOOK_EVERY = 0.5        # check 5: so often it looks at world memory while the gate is closed
FRAME_PAGES = 2         # a frame (contract, section 7) is shorter than a page, but it may lie across two
COMMAND_LIMIT = 30.0    # so long one command may take; they take less than 2 s
COUNT_LIMIT = 20.0      # so long a count may take to get where it must be

# The first lines of the stand-in for the door, which come without any world.
OWN_WORDS = pilot.said("door", r"(STAND-IN, not the real door.*|Nothing can leave through it.*)")
FROM_WORLD = re.compile(r"^door: ")
MOMENT_0 = pilot.said("history", r"world 0: it is at moment 0")


class Door:
    """Reads what the stand-in for the door says about the commands of its list."""

    def __init__(self, pc):
        self.pc = pc

    def wait(self, name, text, limit=COMMAND_LIMIT):
        """The next line "door: NAME: text". A world that breaks ends the wait at once."""
        wanted = pilot.said("door", rf"{name}: {text}")
        ends = re.compile(rf"{wanted.pattern}|^door: (world \d is BROKEN.*|the list ends here)$")
        line, _ = self.pc.com1.wait(ends, limit, what=f'the line "{name}: {text}" of the door')
        found = wanted.search(line.text)
        if not found:
            raise Failed(f'instead of "{name}: {text}" the door said: {line.text}')
        return line, found

    def result(self, name, limit=COMMAND_LIMIT):
        """Waits for the end of a command: (exit code, length of all output, its text, milliseconds, the last line)."""
        line, found = self.wait(name, r"exit (-?\d+), (\d+) bytes, (\d+) ms(.*)", limit)
        if found.group(4):
            raise Failed(f"{name}: {line.text}")
        pieces = self.pc.com1.since(0, pilot.said("door", rf"{name} text: (.*)"))
        text = "".join(piece.text.split(" text: ", 1)[1] for piece in pieces)
        raw = re.sub(r"\\x([0-9a-f]{2})", lambda byte: chr(int(byte.group(1), 16)), text).encode("latin-1")
        return int(found.group(1)), int(found.group(2)), raw, int(found.group(3)), line

    def counts(self, name, mark):
        """The numbers that the door has seen since a mark, with their lines."""
        pattern = pilot.said("door", rf"{name}: counts (\d+)")
        return [(int(pattern.search(line.text).group(1)), line) for line in self.pc.com1.since(mark, pattern)]


def has_said(pc, pattern, limit, what):
    """Waits until COM1 shows a line, wherever it stands: programs start side by side. Returns the match."""
    end = time.monotonic() + limit
    while not (lines := pc.com1.since(0, pattern)):
        if time.monotonic() >= end:
            raise Failed(f"COM1 did not show within {limit:g} s {what}")
        pc.sleep(0.02)
    return pattern.search(lines[0].text)


def must_be(name, got, exit_code, text):
    if got[0] != exit_code or got[2] != text or got[1] != len(text):
        raise Failed(f"{name} gave exit {got[0]} and {got[1]} bytes: {got[2][:200]!r}. Wanted: exit {exit_code} and {text!r}")


def must_be_a_whole_count(name, got):
    """The output of a loop that counted from 1 to K and then said "end": no number is missing or there twice.

    DONE carries the first 2,000 and the last 6,000 bytes of a longer output
    (contract, 8.8), and always its full length. So the whole is known.
    """
    exit_code, length, text, _, _ = got
    last = re.search(rb"(\d+)\nend\n$", text)
    if exit_code != 0 or not last:
        raise Failed(f"{name} ended with exit {exit_code}, and its output ends with {text[-40:]!r}")
    count = int(last.group(1))
    whole = b"".join(b"%d\n" % number for number in range(1, count + 1)) + b"end\n"
    shown = whole if len(whole) <= 8000 else whole[:2000] + whole[-6000:]
    if length != len(whole) or text != shown:
        at = next((i for i, (a, b) in enumerate(zip(text, shown)) if a != b), min(len(text), len(shown)))
        raise Failed(f"{name} counted to {count} in {length} bytes, but 1 to {count} are {len(whole)} bytes. "
                     f"The output differs from byte {at} on: {text[max(0, at - 20):at + 20]!r}")
    return count


def rate_of(counts):
    """How many numbers a second the loop counted in these lines."""
    (first, first_line), (last, last_line) = counts[0], counts[-1]
    return (last - first) / max(0.001, last_line.at - first_line.at)


# ---------------------------------------------------------------------------
# The checks
# ---------------------------------------------------------------------------

def starts_stopped(t, pc, x):
    """Check 1."""
    for name in ("disk.img", "vars.fd"):
        if not (t.image / name).is_file():
            raise Failed(f"{show_path(t.image / name)} is missing. Build it first: python3 tools/build.py {BUILD}")
    if newer := t00.newer_source(t.image / "disk.img"):
        t.note(f"{show_path(newer)} was changed after the image was built. The test runs on the image, not on the source")
    screen = t00.start(t, pc, x, starts=1)
    if "world 0" not in pc.mem_lines():
        raise Failed("the kernel names no memory for world 0")
    has_said(pc, pilot.said("door", "STAND-IN, not the real .*"), 5.0, "that the door of this image is a stand-in")
    has_said(pc, MOMENT_0, 10.0, "that history has loaded the first moment of world 0")
    before, began = t00.clock_of(pc.screenshot(), x), time.monotonic()
    pc.sleep(QUIET)
    said = [line for line in pc.com1.since(0, FROM_WORLD) if not OWN_WORDS.search(line.text)]
    if said:
        raise Failed(f'{len(said)} lines came from the world although the gate was never opened. The first: "{said[0].text}"')
    t00.clock_must_move(before, pc.screenshot(), x, time.monotonic() - began)
    t.say(f"world 0 was loaded from the disk; nothing came from it in {QUIET:g} s")
    return screen


def runs(t, pc, x, door):
    """Check 2."""
    pc.press("g")
    screen, _ = pc.wait_screen(lambda s: t00.strip_problem(s, x, "RUNNING", 1), x.GO_LIMIT)
    must_be("echo hello", hello := door.result("echo"), 0, b"hello\n")
    must_be("uname -r", uname := door.result("uname"), 0, b"6.6.0-pilot\n")
    t.say(f"echo hello: {hello[2]!r} after {hello[3]} ms; uname -r: {uname[2]!r} after {uname[3]} ms")
    return screen


def shell_test(t, door):
    """Check 3."""
    got = door.result("shell-test", 60.0)
    exit_code, length, text, ms, _ = got
    digest = hashlib.sha256(text).hexdigest()
    if exit_code != 0 or length != SHELL_TEST_BYTES or len(text) != length or digest != SHELL_TEST_SHA256:
        raise Failed(f"the shell test gave exit {exit_code}, {length} bytes, SHA-256 {digest[:16]}...: {text!r}")
    t.say(f"shell test: exit 0, {length} bytes, SHA-256 {digest[:16]}..., {ms} ms")


def sleeps_and_forks(t, door):
    """Check 4."""
    start, _ = door.wait("sleep", r"step \d+: sleep 1")
    got = door.result("sleep")
    must_be("sleep 1", got, 0, b"")
    # The door measures with the clock of the PC, the harness with that of this computer.
    here = got[4].at - start.after
    if got[3] < 1000 or here < 1.0:
        raise Failed(f"sleep 1 took {got[3]} ms by the clock of the PC, and at most {here:.3f} s here")
    forks = door.result("forks", 60.0)
    found = re.fullmatch(rb"forks 200\nself (\d+)\n(.*)\n", forks[2])
    if forks[0] != 0 or not found or found.group(2) != b"/proc/" + found.group(1):
        raise Failed(f"200 forks gave exit {forks[0]} and {forks[2][:200]!r}. Wanted: \"forks 200\", and in /proc only the shell itself")
    t.say(f"sleep 1: {got[3]} ms; 200 forks: {forks[3]} ms, and /proc shows only the shell itself")


def stops_and_goes_on(t, pc, x, door):
    """Check 5."""
    mark = pc.com1.mark()
    door.wait("loop", r"runs on as job \d+")
    end = time.monotonic() + COUNT_LIMIT
    while len(before := door.counts("loop", mark)) < 5:         # the count must be going when the key comes
        if time.monotonic() >= end:
            raise Failed(f"the loop does not count: the door has seen {[n for n, _ in before]}")
        pc.sleep(0.02)
    rate = rate_of(before)
    if rate <= 0:
        raise Failed(f"the loop does not count: the door has seen {[n for n, _ in before]}")

    key_mark = pc.com1.mark()
    pressed = pc.press("f12")
    screen, took = pc.wait_screen(lambda s: t00.strip_problem(s, x, "STOPPED", 1), x.STOP_LIMIT, every=0.02)
    t.say(f"the strip shows STOPPED {took:.2f} s after the key F12; the loop had counted to {before[-1][0]}")
    clock = t00.clock_of(screen, x)
    pc.sleep(max(0.0, pressed + STOP_LIMIT - time.monotonic()))
    memory_at, memory_len = pc.mem_lines()["world 0"]
    began = time.monotonic()
    memory, changes = pc.memory(memory_at, memory_len), []
    while time.monotonic() < began + QUIET:
        pc.sleep(LOOK_EVERY)
        before_it, memory = memory, pc.memory(memory_at, memory_len)
        if changed := pages_that_differ(before_it, memory):
            changes.append(changed)
    after_key = [line for line in pc.com1.since(key_mark, FROM_WORLD) if line.after >= pc.key_sent]
    late = [line for line in after_key if line.after > pressed + STOP_LIMIT]
    if late or len(after_key) > 1:
        first = (late or after_key[1:])[0]
        raise Failed(f'{len(after_key)} lines came from the world after F12, {len(late)} of them later than {STOP_LIMIT:g} s after it. '
                     f'For example "{first.text}", at least {first.after - pc.key_sent:.2f} s after the key. The gate did not stop the world')
    if len(changes) > 1 or any(len(changed) > FRAME_PAGES for changed in changes):
        raise Failed(f"world memory changed {len(changes)} times in {QUIET:g} s while the gate was closed, by {[len(pages) for pages in changes]} pages, "
                     f"for example page {changes[0][0]}. The world was still running")
    last = pc.screenshot()
    if problem := t00.strip_problem(last, x, "STOPPED", 1):
        raise Failed(f"the strip does not show STOPPED any more: {problem}")
    clock_after = t00.clock_must_move(clock, last, x, time.monotonic() - pressed)
    saved = f"but for page {', '.join(map(str, changes[0]))}, when history saved it, " if changes else ""
    t.say(f"its {memory_len >> 20} MB {saved}stood still for {time.monotonic() - began:.1f} s; the clock went from {clock} to {clock_after}")

    # The door asked once more before or after the key. That question waits
    # on the wire, and the world answers it first when it runs again.
    stood = (door.counts("loop", mark))[-1][0]
    go_mark = pc.com1.mark()
    pc.press("g")
    pc.wait_screen(lambda s: t00.strip_problem(s, x, "RUNNING", 1), x.GO_LIMIT)
    count = must_be_a_whole_count("the loop", door.result("loop"))
    on = [number for number, _ in door.counts("loop", go_mark)]
    # The stop lasted more than 4 s. A loop that had gone on meanwhile would
    # be further than this by the first look.
    most = stood + rate * 1.5 + 50
    if len(on) < 3 or on != sorted(on) or not stood <= on[0] <= most or on[-1] <= stood:
        raise Failed(f"the loop stood at {stood}, and after G the door saw {on[:8]}: it did not go on from there ({rate:.0f} numbers a second)")
    t.say(f"the loop stood at {stood}, went on with {on[0]} after G, and ended well at {count}: every number once")
    return screen


def pages_that_differ(one, other):
    if one == other:
        return []
    return [at // 4096 for at in range(0, len(one), 4096) if one[at:at + 4096] != other[at:at + 4096]]


def goes_back(t, pc, door):
    """Check 6."""
    _, found = door.wait("back", r"runs on as job (\d+)")
    job, mark = found.group(1), pc.com1.mark() - 1
    kept_at, found = door.wait("back", r"moment (\d+) is kept", COUNT_LIMIT)
    moment = found.group(1)
    back_at, _ = door.wait("back", rf"back at moment {moment}", COUNT_LIMIT)
    hello_at, found = door.wait("back", r"HELLO, still running:(.*)", 10.0)
    if found.group(1).split() != [job]:
        raise Failed(f"after the put-back the world says that the steps{found.group(1)} still run, not {job}")
    count = must_be_a_whole_count("the loop that went back", door.result("back", COUNT_LIMIT))
    seen = [(number, line.number) for number, line in door.counts("back", mark)]
    before = [n for n, at in seen if at < kept_at.number]
    on = [n for n, at in seen if kept_at.number < at < back_at.number]
    again = [n for n, at in seen if at > hello_at.number]
    if not before or len(on) < 2 or not again:
        raise Failed(f"the door looked too seldom: {before} before the moment, {on} after it, {again} after the put-back")
    # The count in the moment lies between the look before it and the look after it.
    if not on[-1] >= on[0] + 100:
        raise Failed(f"after the moment the loop did not run on: {on}")
    if not before[-1] <= again[0] < on[-1]:
        raise Failed(f"the moment was taken between {before[-1]} and {on[0]}, the loop ran on to {on[-1]}, and after the put-back the door saw {again[:6]}")
    if again != sorted(again) or again[-1] < on[-1]:
        raise Failed(f"after the put-back the loop did not run on: {again}")
    t.say(f"moment {moment} between {before[-1]} and {on[0]}; on to {on[-1]}; put back; again {again[0]}, {again[1] if len(again) > 1 else '...'}; "
          f"ended well at {count}: every number once")


def run(t):
    x = t00.TABLE
    pc = t.machine()
    door = Door(pc)
    with t.check(1, CHECKS[1]):
        screen = starts_stopped(t, pc, x)
        t.shot(screen, "1-stopped")
    with t.check(2, CHECKS[2]):
        screen = runs(t, pc, x, door)
        t.shot(screen, "2-running")
    with t.check(3, CHECKS[3]):
        shell_test(t, door)
    with t.check(4, CHECKS[4]):
        sleeps_and_forks(t, door)
    with t.check(5, CHECKS[5]):
        screen = stops_and_goes_on(t, pc, x, door)
        t.shot(screen, "5-stopped-again")
    with t.check(6, CHECKS[6]):
        goes_back(t, pc, door)
