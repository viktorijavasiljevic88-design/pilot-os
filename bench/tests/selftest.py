"""The self-test of the harness. It needs no kernel.

    python3 bench/run.py selftest
        1. The parts of the harness, alone and then against a real QEMU with
           the harness's own stand-in (bench/selftest) as the PC: start, lines
           of COM1 with time limits, screenshots read as exact text, keys,
           memory, the disk's counters, stop by process id, a second start.
        2. Test T00, played against the stand-in. It must pass.

    python3 bench/run.py --broken selftest
        The test of the test. The stand-in plays the PC with one fault at a
        time, and T00 must fail at the check that is named for the fault
        below, for the reason that is named. So every check of T00 is known to
        be able to fail. Then the verdicts on broken builds: caught, not
        caught, not tested.

The stand-in is NOT Pilot OS. A pass here says that the harness and T00 work.
It says nothing about Pilot OS.
"""

import copy
import os
import random
import re
import signal
import struct
import time
import zlib
from pathlib import Path

from harness import OUT, ROOT, SHOTS, disk, pilot, standin
from harness import screen as screens
from harness.serial import Com1, TimedOut
from harness.machine import OVMF_VARS, QEMU_COMMAND, Machine, MachineGone, copy_sparse, qemu_arguments
from harness.screen import COLUMNS, HEIGHT, ROWS, WIDTH, Screen, colour_is, field_problem
from harness.testing import (CAUGHT, ELSEWHERE, ERROR, FAILED, NOT_CAUGHT, NOT_TESTED, PASSED, Failed, Job, Result, Test,
                             as_expected, judge, show_path)

import t00_first_light as t00

NAME = "selftest"
TITLE = "the harness itself, without a kernel"

PICTURES = SHOTS / "selftest"           # its screenshots, apart from those of Pilot OS
FAULT_PICTURES = PICTURES / "faults"    # and those of stand-ins that do something wrong on purpose

# ---------------------------------------------------------------------------
# What the stand-in says and shows when it plays the PC for T00. These texts
# must fit the table of T00; `standin_image` checks that before every run.
# ---------------------------------------------------------------------------
STANDIN_LINES = "Pilot OS kernel. Broken builds: {builds}\nkernel ready\n"
STANDIN_TICK = "port: tick "
STANDIN_CLOCK = "stand-in, not Pilot OS                  on for # s"
# A colour family of T00's table becomes this colour on the stand-in.
A_COLOUR_OF = {"white": (255, 255, 255), "red": (170, 0, 0), "blue": (0, 0, 170)}

# Each fault of the stand-in (bench/harness/standin.py), the check of T00 that
# must then fail, and words that the reason must hold. The words make sure
# that the check fails for the fault, and not for something else.
FAULTS = {
    "no_strip": (2, 'not "PILOT"'),
    "wrong_colour": (2, "the background is (0, 0, 170)"),
    "wrong_column": (2, 'not "STOPPED"'),
    "silent": (2, "the kernel's first line"),
    "ticks_when_stopped": (3, "although the gate was never opened"),
    "ticks_at_start": (3, "3 tick lines came although the gate was never opened"),
    "opens_alone": (3, "the strip changed without a key"),
    "clock_stuck": (3, "did not move"),
    "g_ignored": (4, 'not "RUNNING"'),
    "running_red": (4, "the background is (170, 0, 0)"),
    "no_ticks": (4, "0 tick lines came"),
    "ticks_repeat": (4, "do not rise"),
    "ticks_die": (5, "before F12"),
    "f12_ignored": (5, 'not "STOPPED"'),
    "f12_slow": (5, 'not "STOPPED"'),
    "ticks_after_stop": (5, "The gate did not stop the program"),
    "two_more_ticks": (5, "2 tick lines came after F12, 0 of them later"),
    "one_late_tick": (5, "1 tick lines came after F12, 1 of them later"),
    "runs_again": (5, "does not show STOPPED any more"),
    "clock_dies_after_stop": (5, "did not move"),
    "starts_stuck": (6, 'not "start 2"'),
}

# Three more stand-ins that T00 must not accept. They have no fault bit: only
# their first lines on COM1 are wrong. Name -> (their lines, check, words).
WRONG_LINES = {
    "no_ready": ("Pilot OS kernel. Broken builds: none\n", 2, 'the line "kernel ready"'),
    "says_broken": ("Pilot OS kernel. Broken builds: bad_other\nkernel ready\n", 2, "it is a broken build (bad_other)"),
    # The kernel's own word that the PC stops (7.1) ends every wait at once.
    "pc_stops": ("Pilot OS kernel. Broken builds: none\nTHE PC STOPS: the stand-in says so\n", 2, "the kernel stopped the PC: the stand-in says so"),
}

# Keys for the key test: QEMU's name, and the codes (set 1) that a PC keyboard
# sends when the key goes down. Going up, the last code has bit 7 set.
# G and F12 are left out here: they work the stand-in's gate, and T00 presses them.
KEYS = {
    "esc": [0x01], "1": [0x02], "2": [0x03], "3": [0x04], "4": [0x05], "5": [0x06], "6": [0x07], "7": [0x08], "8": [0x09], "9": [0x0A],
    "0": [0x0B], "q": [0x10], "w": [0x11], "e": [0x12], "r": [0x13], "t": [0x14], "y": [0x15], "u": [0x16], "i": [0x17], "o": [0x18],
    "p": [0x19], "a": [0x1E], "s": [0x1F], "d": [0x20], "f": [0x21], "h": [0x23], "j": [0x24], "k": [0x25], "l": [0x26],
    "z": [0x2C], "x": [0x2D], "c": [0x2E], "v": [0x2F], "b": [0x30], "n": [0x31], "m": [0x32], "ret": [0x1C], "spc": [0x39],
    "tab": [0x0F], "f1": [0x3B], "f2": [0x3C], "f5": [0x3F], "f10": [0x44], "f11": [0x57],
    "up": [0xE0, 0x48], "down": [0xE0, 0x50], "left": [0xE0, 0x4B], "right": [0xE0, 0x4D], "pgup": [0xE0, 0x49], "pgdn": [0xE0, 0x51],
}

START_LIMIT = 60.0      # the stand-in shows its first line 2 to 5 s after the start of QEMU


# ---------------------------------------------------------------------------
# The stand-in as the PC of T00
# ---------------------------------------------------------------------------

def standin_table():
    """T00's table with shorter limits for the start: the stand-in needs no 90 s."""
    x = copy.copy(t00.TABLE)
    x.START_LIMIT = 30.0
    x.STRIP_AFTER_READY = 5.0
    return x


def _exact(colour):
    return A_COLOUR_OF[colour] if isinstance(colour, str) else tuple(colour)


def standin_settings(builds="none", lines=None, modes=()):
    """The stand-in's settings that make it fit T00's table. Says so if they no longer fit."""
    x = t00.TABLE
    said = STANDIN_LINES.format(builds=builds).splitlines()
    lines = STANDIN_LINES.format(builds=builds) if lines is None else lines
    fits = (any(pilot.FIRST_LINE.search(line) for line in said) and any(pilot.READY.search(line) for line in said)
            and x.TICK.search(STANDIN_TICK + "7") and x.CLOCK.search(STANDIN_CLOCK.replace("#", "5").ljust(COLUMNS)[:COLUMNS]))
    if not fits:
        raise standin.StandInProblem("the texts of the stand-in no longer fit the table of T00. "
                                     "Change STANDIN_LINES, STANDIN_TICK or STANDIN_CLOCK in bench/tests/selftest.py")
    (letters, stopped), (_, running) = x.STOPPED, x.RUNNING
    return dict(letters=_exact(letters), stopped=_exact(stopped), running=_exact(running),
                tick=STANDIN_TICK, clock=STANDIN_CLOCK, first_lines=lines, modes=modes)


def standin_image(t, faults=(), builds="none", lines=None, modes=()):
    """Builds the stand-in and makes its image in a folder of this run. Returns the folder and the bytes of the boot file."""
    program = standin.configure(standin.build(t.say).read_bytes(), faults=faults, **standin_settings(builds, lines, modes))
    folder = standin.make_image(t.run_folder() / "image", program)
    return folder, program


# ---------------------------------------------------------------------------
# Job bodies: T00 against the stand-in
# ---------------------------------------------------------------------------

def t00_on_standin(t, faults=(), builds="none", lines=None):
    """Test T00 with the stand-in as the PC. With faults, the stand-in does those things wrong."""
    t.image, _ = standin_image(t, faults, builds, lines)
    t.say("THE PC OF THIS RUN IS THE HARNESS'S STAND-IN, NOT PILOT OS" + (f", with the fault {' '.join(faults)}" if faults else ""))
    t00.run(t, standin_table())


# ---------------------------------------------------------------------------
# Job body: the parts of the harness
# ---------------------------------------------------------------------------

ALL_CHARACTERS = "".join(chr(c) for c in range(0x20, 0x7F))


def reader_is_exact(t):
    """Check 1: drawn text comes back exactly; what is no character reads as "?"."""
    white, black, yellow, navy = (255, 255, 255), (0, 0, 0), (255, 255, 0), (0, 0, 128)
    drawn = screens.draw([ALL_CHARACTERS, (ALL_CHARACTERS, black, white), (ALL_CHARACTERS, yellow, navy), "", ("PILOT   STOPPED   start 1", white, (170, 0, 0))])
    for row, (ink, paper) in enumerate([(white, black), (black, white), (yellow, navy)]):
        if drawn.text(row, 0, 94) != ALL_CHARACTERS:
            raise Failed(f"row {row} of a drawn picture reads {drawn.text(row, 0, 94)!r}")
        for cell in drawn.cells(row, 1, 94):
            if (cell.ink, cell.paper) != (ink, paper):
                raise Failed(f"the colours of {cell.char!r} in row {row} read as {cell.ink} on {cell.paper}, not {ink} on {paper}")
        if drawn.cells(row, 0, 0)[0] != screens.Cell(" ", None, paper):
            raise Failed(f"a space in row {row} reads as {drawn.cells(row, 0, 0)[0]}")
    if drawn.lines()[4] != "PILOT   STOPPED   start 1" or drawn.find("STOPPED") != [(4, 8)]:
        raise Failed("a drawn strip does not read back")

    def changed(point_changes):
        rgb = bytearray(drawn.rgb)
        for (x, y), colour in point_changes.items():
            rgb[(y * WIDTH + x) * 3:(y * WIDTH + x) * 3 + 3] = bytes(colour)
        return Screen(WIDTH, HEIGHT, bytes(rgb))

    a = ALL_CHARACTERS.index("A") * 8          # the block of the letter A in row 0
    if changed({(a, 0): white}).text(0, 0, 94) != ALL_CHARACTERS.replace("A", "?"):
        raise Failed('a letter with one point too many must read as "?"')
    if changed({(a, 0): (9, 9, 9), (a + 1, 0): (200, 0, 0)}).cells(0, a // 8, a // 8)[0] != screens.Cell("?", None, None):
        raise Failed('a block with three colours must read as "?"')
    # A letter whose points are right, but one of them has a third colour.
    rows = screens.FONT[ord("A") - screens.FIRST]
    y = next(y for y in range(16) if rows[y])
    x = next(x for x in range(8) if rows[y] & (0x80 >> x))
    if changed({(a + x, y): (200, 0, 0)}).text(0, 0, 94) != ALL_CHARACTERS.replace("A", "?"):
        raise Failed('a letter with one point in a third colour must read as "?"')
    # The reader takes the top left point of a block for its background. A
    # font that does not allow this, or that has two equal glyphs or a space
    # with points, must be refused when it is loaded.
    good = list(screens.FONT)
    for what, font in [
        ("a glyph with a point at the top left", good[:33] + [bytes([0x80]) + good[33][1:]] + good[34:]),
        ("two equal glyphs", good[:33] + [good[34]] + good[34:]),
        ("a space with a point", [bytes(5) + bytes([0x10]) + bytes(10)] + good[1:]),
    ]:
        try:
            screens._glyph_table(font)
        except ValueError:
            continue
        raise Failed(f"a font with {what} was accepted")
    screens._glyph_table(good)
    if changed({(a + 8, 0): white}).text(0, 0, 94) != ALL_CHARACTERS.replace("B", "?"):
        raise Failed("a changed point in the next block must change that block only")

    big = Screen(1280, 800, bytes(1280 * 800 * 3))
    small = Screen(800, 600, bytes(800 * 600 * 3))
    if not big.problem or len(big.grid) != ROWS or not small.problem or small.grid or small.text(0) != "":
        raise Failed("a picture of another size than 1024 x 768 must say so")

    ppm = b"P6\n%d %d\n255\n" % (WIDTH, HEIGHT) + drawn.rgb
    if Screen.from_ppm(ppm).grid != drawn.grid:
        raise Failed("a PPM picture does not read like the picture it was made from")
    for bad in (ppm[:-1], b"P5" + ppm[2:], b""):
        try:
            Screen.from_ppm(bad)
        except ValueError:
            continue
        raise Failed("a cut or wrong PPM picture was taken for a good one")
    path = drawn.save_png(t.run_folder() / "drawn.png")
    if Screen.from_file(path).rgb != drawn.rgb:
        raise Failed("a picture saved as PNG does not come back the same")

    # Fields and colours, as the tests use them.
    red = (170, 0, 0)
    cases = [
        ((4, 0, 7, "PILOT", "white", "red"), None),
        ((4, 0, 7, "PILOT", white, red), None),
        ((4, 8, 17, "STOPPED", "white", "red"), None),
        ((4, 8, 17, "RUNNING", "white", "red"), 'not "RUNNING"'),
        ((4, 0, 7, "PILOT", "white", "blue"), "the background is"),
        ((4, 0, 7, "PILOT", black, "red"), "the letters are"),
        ((4, 0, 8, "PILOT", "white", "red"), 'not "PILOT"'),          # one column too many takes the S in
        ((4, 1, 7, "ILOT", "white", "red"), None),
        ((4, 7, 17, "STOPPED", "white", "red"), 'not "STOPPED"'),     # the text must start at the first column of its field
        ((4, 0, 30, "PILOT   STOPPED   start 1", "white", "red"), "the background is"),   # the field runs out of the red part
    ]
    for arguments, wanted in cases:
        problem = field_problem(drawn, *arguments)
        if (wanted is None) != (problem is None) or (wanted and wanted not in problem):
            raise Failed(f"field_problem{arguments} says {problem!r}, expected {wanted or 'no problem'}")
    families = [((255, 255, 255), "white"), ((170, 0, 0), "red"), ((255, 0, 0), "red"), ((0, 0, 170), "blue"), ((0, 0, 255), "blue"), ((0, 0, 0), "black")]
    for colour, family in families:
        for other in screens.FAMILIES:
            if colour_is(colour, other) != (other == family):
                raise Failed(f"the colour {colour} is {'' if other == family else 'not '}{family}, but colour_is says otherwise for {other}")
    if colour_is(None, "white") or colour_is((192, 192, 192), "white") or colour_is((170, 0, 0), (171, 0, 0)):
        raise Failed("colour_is takes a colour that is not the wanted one")
    t.say("95 characters in 3 pairs of colours read back exactly; changed blocks read as \"?\"")


def com1_is_read(t):
    """Check 2: lines are taken as the file grows, without control codes, and every wait ends in time."""
    path = t.run_folder() / "com1.log"
    com1 = Com1(path)
    if com1.look() != 0 or com1.lines:
        raise Failed("a log that is not there yet must read as empty")
    with open(path, "wb") as log:
        log.write(b"\x1b[2J\x1b[01;01H\x1b[=3hBdsDxe: starting Boot0001\r\n\x1b[2JPilot OS kernel. Broken builds: none\nport: ti")
        log.flush()
        if com1.look() != 2 or [line.text for line in com1.lines] != ["BdsDxe: starting Boot0001", "Pilot OS kernel. Broken builds: none"]:
            raise Failed(f"the first two lines read as {[line.text for line in com1.lines]}")
        mark = com1.mark()
        log.write(b"ck 1\nbad \x07 byte\nport: tick 2\nMEM sender 0 0x1000 0x20\nTHE PC STOPS: a reason\n")
        log.flush()
        line, found = com1.wait(t00.TABLE.TICK, 1.0)
        second, _ = com1.wait(t00.TABLE.TICK, 1.0)
        if (line.text, found.group(1), second.text) != ("port: tick 1", "1", "port: tick 2"):
            raise Failed(f"two waits in a row found {line.text!r} and {second.text!r}")
        if not line.after <= line.at or [one.text for one in com1.since(mark)][1] != "bad \\x07 byte":
            raise Failed("a control byte must show as \\x07, and a line comes between two looks")
        if len(com1.since(mark, t00.TABLE.TICK)) != 2 or len(com1.since(0)) != 7:
            raise Failed("since() does not count the lines right")
    began = time.monotonic()
    try:
        com1.wait("THIS LINE NEVER COMES", 0.4)
        raise Failed("a wait for a line that never comes returned")
    except TimedOut as problem:
        took = time.monotonic() - began
        if not 0.4 <= took < 1.5 or "within 0.4 s" not in str(problem):
            raise Failed(f"a wait with a limit of 0.4 s ended after {took:.2f} s, saying: {problem}") from None

    def gone():
        raise MachineGone("the PC is gone")
    try:
        Com1(path, check=gone).wait("THIS LINE NEVER COMES", 30.0)
        raise Failed("a wait went on although the PC was gone")
    except MachineGone:
        pass
    if com1.watch(t00.TABLE.TICK, 0.2):
        raise Failed("watch() found lines that did not come in its time")

    first = pilot.FIRST_LINE.search("firmware text Pilot OS kernel. Broken builds: bad_strip bad_map")
    none = pilot.FIRST_LINE.search(com1.lines[1].text)
    mem = pilot.MEM.search(com1.lines[5].text)
    if pilot.broken_builds(first) != ["bad_strip", "bad_map"] or pilot.broken_builds(none) != []:
        raise Failed("the kernel's first line is not read right")
    if not mem or mem.groups() != ("sender 0", "0x1000", "0x20") or pilot.STOPS.search(com1.lines[6].text).group(1) != "a reason":
        raise Failed("a MEM line or a stop line is not read right")
    if pilot.said("port").search("port: tick 1").group(1) != "tick 1" or pilot.said("port").search("sport: tick 1"):
        raise Failed("a line of SAY is not read right")
    t.say("lines, control codes, marks; a wait of 0.4 s ended after %.2f s" % took)


def _quiet_test(image):
    return Test("selftest-part", image, say=lambda text: None)


def _must_fail(what, words, action):
    try:
        action()
    except Failed as problem:
        if words not in str(problem):
            raise Failed(f"{what}: failed as it must, but for another reason: {problem}") from None
        return
    raise Failed(f"{what}: this was accepted")


def _regpt(path, change):
    """Changes the partition entries of a disk image and sets its sums right again."""
    with open(path, "r+b") as file:
        file.seek(disk.SECTOR)
        head = bytearray(file.read(92))
        file.seek(2 * disk.SECTOR)
        entries = bytearray(file.read(128 * 128))
        change(entries)
        struct.pack_into("<I", head, 88, zlib.crc32(bytes(entries)))
        struct.pack_into("<I", head, 16, 0)
        struct.pack_into("<I", head, 16, zlib.crc32(bytes(head)))
        file.seek(disk.SECTOR)
        file.write(head)
        file.seek(2 * disk.SECTOR)
        file.write(entries)


def checks_without_a_pc(t, good):
    """Check 3: the checks of T00 that need no PC can fail, and the verdict on a broken build is right."""
    work = t.run_folder()

    def copy_of(name):
        folder = work / name
        folder.mkdir()
        for file in ("disk.img", "vars.fd"):
            copy_sparse(good / file, folder / file)
        return folder

    # T00, check 1: the image.
    t00.image_is_there(_quiet_test(good))
    case = copy_of("no-vars")
    (case / "vars.fd").unlink()
    _must_fail("an image without vars.fd", "is missing", lambda: t00.image_is_there(_quiet_test(case)))
    case = copy_of("used-vars")
    with open(case / "vars.fd", "r+b") as file:
        file.seek(1000)
        file.write(b"\x5a")
    _must_fail("an image with a used vars.fd", "not a fresh copy", lambda: t00.image_is_there(_quiet_test(case)))
    case = copy_of("second-file")
    (work / "extra.txt").write_text("one file too many")
    disk._tool(["mcopy", "-i", f"{case / 'disk.img'}@@{disk.MIB}", str(work / "extra.txt"), "::/EXTRA.TXT"])
    _must_fail("a boot partition with a second file", "not only EFI/BOOT/BOOTX64.EFI", lambda: t00.image_is_there(_quiet_test(case)))
    case = copy_of("wrong-type")
    _regpt(case / "disk.img", lambda entries: entries.__setitem__(slice(128, 144), bytes(range(1, 17))))
    _must_fail("a disk whose partition 2 has another type", "partition 2 has the type", lambda: t00.image_is_there(_quiet_test(case)))
    case = copy_of("no-table")
    with open(case / "disk.img", "r+b") as file:
        file.seek(disk.SECTOR)
        file.write(bytes(8))
    _must_fail("a disk without a partition table", "no partition table", lambda: t00.image_is_there(_quiet_test(case)))
    case = copy_of("changed-table")
    with open(case / "disk.img", "r+b") as file:
        file.seek(2 * disk.SECTOR + 40)
        file.write(b"\x99")
    _must_fail("a disk with a changed partition entry", "the sum of its partition entries is wrong", lambda: t00.image_is_there(_quiet_test(case)))

    # T00, checks 2 to 6: what they read from a picture.
    x = t00.TABLE
    ink, red, blue = _exact(x.STOPPED[0]), _exact(x.STOPPED[1]), _exact(x.RUNNING[1])
    bottom = ("G = go   F12 = stop everything".ljust(117) + "on for 12 s", (192, 192, 192), (0, 0, 0))
    def picture(strip, paper, last=bottom):
        return screens.draw([(strip.ljust(COLUMNS), ink, paper), ("".ljust(COLUMNS), ink, paper)] + [""] * 45 + [last])
    stopped = picture("PILOT   STOPPED   start 1", red)
    for what, shot, state, starts, wanted in [
        ("the stopped strip", stopped, "STOPPED", 1, None),
        ("the running strip", picture("PILOT   RUNNING   start 12", blue), "RUNNING", 12, None),
        ("RUNNING where STOPPED is wanted", picture("PILOT   RUNNING   start 1", red), "STOPPED", 1, 'not "STOPPED"'),
        ("a red strip where blue is wanted", picture("PILOT   RUNNING   start 1", red), "RUNNING", 1, "the background is"),
        ("start 1 where start 2 is wanted", stopped, "STOPPED", 2, 'not "start 2"'),
        ("PILOT one column to the right", picture(" PILOT  STOPPED   start 1", red), "STOPPED", 1, 'not "PILOT"'),
        ("STOPPED one column to the right", picture("PILOT    STOPPED  start 1", red), "STOPPED", 1, 'not "STOPPED"'),
        ("a state that leaves its field", picture("PILOT       STOPPED start 1", red), "STOPPED", 1, 'not "STOPPED"'),
        ("an empty strip", picture("", (0, 0, 0)), "STOPPED", 1, 'not "PILOT"'),
        ("a screen of 1280 x 800", Screen(1280, 800, bytes(1280 * 800 * 3)), "STOPPED", 1, "1280 x 800"),
    ]:
        problem = t00.strip_problem(shot, x, state, starts)
        if (wanted is None) != (problem is None) or (wanted and wanted not in problem):
            raise Failed(f"{what}: strip_problem says {problem!r}, expected {wanted or 'no problem'}")
    if t00.clock_of(stopped, x) != (12,) or not t00.clock_of(picture("", red, ("on for 13 s".rjust(COLUMNS), ink, red)), x) > (12,):
        raise Failed("the clock of the bottom row is not read right")
    _must_fail("a bottom row without a clock", "shows no clock", lambda: t00.clock_of(picture("", red, "G = go   F12 = stop everything"), x))
    _must_fail("a clock that stands still", "did not move", lambda: t00.clock_must_move((12,), stopped, x, 3.0))

    # T00, check 7: the pictures.
    fake = _quiet_test(good)
    fake.shots_dir = work
    saved = stopped.save_png(work / "one.png")
    t00.pictures(fake, {"check 2": (saved, stopped)})
    _must_fail("a picture that is not there", "is not at", lambda: t00.pictures(fake, {"check 2": (work / "none.png", stopped)}))
    _must_fail("a picture of something else", "does not show the same text", lambda: t00.pictures(fake, {"check 2": (saved, picture("PILOT", blue))}))
    (work / "text.png").write_text("not a picture")
    _must_fail("a file that is no PNG", "is not a PNG file", lambda: t00.pictures(fake, {"check 2": (work / "text.png", stopped)}))
    (work / "deeper").mkdir()
    _must_fail("a picture in another folder", "is not in", lambda: t00.pictures(fake, {"check 2": (stopped.save_png(work / "deeper" / "one.png"), stopped)}))

    # The verdict on a run with a broken build (15.8).
    def result(status, check=None, reason="because"):
        one = Result("T00", "bad_strip")
        one.status, one.check, one.reason = status, check, reason
        return one
    for what, run, verdict in [
        ("a fail at the named check", result(FAILED, 2), CAUGHT),
        ("a pass", result(PASSED), NOT_CAUGHT),
        ("a fail at an earlier check", result(FAILED, 1), ELSEWHERE),
        ("a fail at a later check", result(FAILED, 3), ELSEWHERE),
        ("a run that tested nothing", result(NOT_TESTED), ELSEWHERE),
        ("a harness that broke", result(ERROR), ELSEWHERE),
    ]:
        if judge(run, 2)[0] != verdict:
            raise Failed(f"{what} is judged as {judge(run, 2)[0]!r}, not as {verdict!r}")

    # What a run was expected to do, and whether it did. A harness that broke
    # must never count as the expected "not tested".
    elsewhere = {"kind": "verdict", "named": 2, "verdict": ELSEWHERE, "words": "failed at check 3"}
    for what, run, expect, wanted in [
        ("a pass where a pass is expected", result(PASSED), {"kind": "pass"}, True),
        ("a fail where a pass is expected", result(FAILED, 2), {"kind": "pass"}, False),
        ("the expected fail", result(FAILED, 2, "the strip is red"), {"kind": "fail", "check": 2, "words": "red"}, True),
        ("a fail for another reason", result(FAILED, 2, "the strip is blue"), {"kind": "fail", "check": 2, "words": "red"}, False),
        ("a fail at another check", result(FAILED, 3, "the strip is red"), {"kind": "fail", "check": 2, "words": "red"}, False),
        ("a pass where a fail is expected", result(PASSED), {"kind": "fail", "check": 2, "words": ""}, False),
        ("the expected verdict", result(FAILED, 2), {"kind": "verdict", "named": 2, "verdict": CAUGHT}, True),
        ("another verdict", result(PASSED), {"kind": "verdict", "named": 2, "verdict": CAUGHT}, False),
        ("not tested, for the expected cause", result(FAILED, 3), elsewhere, True),
        ("not tested, because the harness broke", result(ERROR, None, "Traceback"), elsewhere, False),
    ]:
        if as_expected(run, expect)[0] != wanted:
            raise Failed(f"{what} counts as {'expected' if not wanted else 'not expected'}")
    t.say("6 bad images refused; 10 strips, 3 clocks and 4 pictures judged right; 6 verdicts and 10 expectations right")


def command_is_the_contracts(t):
    """Check 4: the harness starts QEMU with the command of section 15.3, word for word."""
    contract = (ROOT / "docs" / "first-version.md").read_text()
    section = contract[contract.index("### 15.3"):]
    block = re.search(r"```\n(qemu-system-x86_64.*?)```", section, re.S)
    if not block:
        raise Failed("section 15.3 of docs/first-version.md has no command that starts with qemu-system-x86_64")

    def words(text):
        return text.replace("\\\n", " ").split()
    if words(block.group(1)) != words(QEMU_COMMAND):
        differ = [f"{theirs!r} / {ours!r}" for theirs, ours in zip(words(block.group(1)), words(QEMU_COMMAND)) if theirs != ours]
        raise Failed("the QEMU command of bench/harness/machine.py is not the one of section 15.3. Contract / harness: "
                     + "; ".join(differ[:5] or ["another number of words"]))
    arguments = qemu_arguments("/some/run", memory_mb=2048)
    if "file=/some/run/disk.img" not in " ".join(arguments) or arguments[arguments.index("-m") + 1] != "2048" or any("RUN" in word for word in arguments):
        raise Failed(f"the command for a run folder is not right: {arguments}")
    # A test may change the command on purpose, for example to start without the IOMMU (T05).
    plain = Machine(t.image, t.run_folder())
    changed = Machine(t.image, t.run_folder(), edit=lambda words: [word for word in words if "intel-iommu" not in word])
    if plain.arguments() != qemu_arguments(plain.run) or len(changed.arguments()) != len(plain.arguments()) - 1:
        raise Failed("a PC does not start with the command of 15.3, or a test cannot change that command")
    t.say(f"{len(words(QEMU_COMMAND))} words, the same as in the contract")


def pc_starts(t, pc):
    """Check 6: QEMU starts; the stand-in's lines arrive, each wait with its limit."""
    pc.start()
    t.say(f"QEMU started: process {pc.pid}, run folder {show_path(pc.run)}")
    pc.com1.wait(re.escape(standin.SAYS_WHAT), START_LIMIT, what="the stand-in's first line")
    t.say(f"first line of the stand-in after {pc.since_start():.1f} s")
    _, found = pc.com1.wait(standin.SAYS_START, 10.0)
    if found.groups() != ("0", "1"):
        raise Failed(f"the stand-in says faults 0x{found.group(1)}, start {found.group(2)}; expected no fault and start 1")
    pc.com1.wait(standin.SAYS_READY, 10.0)
    began = time.monotonic()
    try:
        pc.com1.wait("THIS LINE NEVER COMES", 0.5)
        raise Failed("a wait for a line that never comes returned")
    except TimedOut:
        if not 0.5 <= time.monotonic() - began < 2.0:
            raise Failed(f"a wait with a limit of 0.5 s ended after {time.monotonic() - began:.2f} s") from None


def screen_is_read(t, pc):
    """Check 7: every character on the real screenshot is read exactly, with its colours."""
    x = standin_table()
    shot = pc.screenshot()
    if (shot.width, shot.height) != (WIDTH, HEIGHT) or shot.problem:
        raise Failed(f"the screenshot is {shot.width} x {shot.height}, not {WIDTH} x {HEIGHT}")
    if shot.text(standin.ROW_WHAT).rstrip() != standin.WHAT:
        raise Failed(f"row {standin.ROW_WHAT} reads {shot.text(standin.ROW_WHAT).rstrip()!r}")
    pairs = standin.GLYPH_COLOURS + [(_exact(x.STOPPED[0]), _exact(x.STOPPED[1])), (_exact(x.RUNNING[0]), _exact(x.RUNNING[1]))]
    for number, (ink, paper) in enumerate(pairs):
        row = standin.ROW_GLYPHS + number
        if shot.text(row, 0, 94) != ALL_CHARACTERS:
            raise Failed(f"row {row} reads {shot.text(row, 0, 94)!r}, not the 95 characters in their order")
        wrong = [cell for cell in shot.cells(row, 1, 94) if (cell.ink, cell.paper) != (ink, paper)]
        if wrong or shot.cells(row, 0, 0)[0] != screens.Cell(" ", None, paper):
            raise Failed(f"row {row}: colours read as {wrong[0] if wrong else shot.cells(row, 0, 0)[0]}, expected {ink} on {paper}")
    blocks = "".join(cell.char for cell in shot.cells(standin.ROW_BLOCKS, 0, 10))
    if blocks != "? ? ? A   ?" or shot.cells(standin.ROW_BLOCKS, 8, 8)[0].paper != (255, 255, 255):
        raise Failed(f'the blocks that are no character read as "{blocks}", expected "? ? ? A   ?"')
    problem = t00.strip_problem(shot, x, "STOPPED", 1)
    if problem:
        raise Failed(f"the stand-in's strip: {problem}")
    t00.clock_of(shot, x)
    t.shot(shot, "screen")
    t.say("5 rows of 95 characters read exactly; 4 blocks that are no character read as \"?\"")


def keys_arrive(t, pc, seed):
    """Check 8: keys pressed through QMP arrive as the codes of a PC keyboard."""
    chooser = random.Random(seed)
    names = chooser.sample(sorted(KEYS), 6)
    t.say(f"keys {' '.join(names)} (seed {seed})")
    expected = []
    for name in names:
        mark = pc.com1.mark()
        pc.press(name)
        down = KEYS[name]
        codes = down + down[:-1] + [down[-1] | 0x80]         # down, then up: the same with bit 7 in the last code
        end = time.monotonic() + 5.0
        while True:
            got = [int(line.text.split()[-1], 16) for line in pc.com1.since(mark, standin.SAYS_KEY)]
            if len(got) >= len(codes) or time.monotonic() >= end:
                break
            pc.sleep(0.02)
        if got != codes:
            raise Failed(f"the key {name} arrived as the codes {[hex(code) for code in got]}, expected {[hex(code) for code in codes]}")
        expected += codes
    shown = pc.screenshot().text(standin.ROW_KEYS).rstrip()
    wanted = "keys: " + " ".join("%02x" % code for code in expected[-32:])
    if shown != wanted:
        raise Failed(f"the stand-in shows {shown!r}, expected {wanted!r}")


def inside_is_seen(t, pc, start=1):
    """Check 9: memory, the disk's counters and the brake."""
    address, length = pc.mem_lines().get(standin.MARK_NAME, (None, None))
    if address is None:
        raise Failed(f"COM1 has no line MEM {standin.MARK_NAME}")
    memory = pc.memory(address, length)
    if memory != standin.MARK_TEXT + bytes([start]):
        raise Failed(f"the memory at {address:#x} reads {memory!r}")
    stats = pc.qmp.blockstats("d0")
    if not isinstance(pc.flushes(), int) or stats["rd_operations"] < 1:
        raise Failed(f"the counters of the disk d0 are odd: {stats}")
    pc.brake(True)
    on = pc.qmp.throttle_now("d0")
    pc.brake(False)
    off = pc.qmp.throttle_now("d0")
    if (on, off) != (1, 0):
        raise Failed(f"the brake reads {on} when on and {off} when off, expected 1 and 0")
    t.say(f"memory at {address:#x} read; disk d0: {stats['rd_operations']} reads, {stats['flush_operations']} flushes; brake on and off")


def only_its_own_pc_stops(t, pc):
    """Check 10: stopping one PC by its process id leaves another one alone; a PC that resets itself is noticed."""
    other = t.machine()
    other.start()
    other.com1.wait(standin.SAYS_READY, START_LIMIT)
    first, second = pc.pid, other.pid
    pc.stop()
    if pc.alive() or pc.process.returncode != -signal.SIGKILL:
        raise Failed(f"the first PC (process {first}) is not stopped: code {pc.process.returncode}")
    try:
        os.kill(first, 0)
        raise Failed(f"process {first} is still there after its stop")
    except ProcessLookupError:
        pass
    if not other.alive() or t00.strip_problem(other.screenshot(), standin_table(), "STOPPED", 1):
        raise Failed(f"the second PC (process {second}) did not go on when the first was stopped")
    try:
        pc.check()
        raise Failed("a stopped PC still counts as running")
    except MachineGone as problem:
        if "switched off" not in str(problem):
            raise Failed(f"a PC that the test switched off was reported as: {problem}") from None
    pc.stop()                                        # a second stop does nothing
    # A PC that resets itself, as after a fault that the kernel does not
    # catch: QEMU was started with -no-reboot and ends. The harness must
    # notice, and say that it looks like a reset.
    other.qmp.command("system_reset")
    end = time.monotonic() + 10.0
    while True:
        try:
            other.check()
        except MachineGone as problem:
            if "ended by itself with code 0" not in str(problem) or "reset" not in str(problem):
                raise Failed(f"a PC that reset itself was reported as: {problem}") from None
            break
        if time.monotonic() >= end:
            raise Failed("a PC that reset itself was not noticed within 10 s")
        time.sleep(0.05)
    t.say(f"process {first} stopped by its id; process {second} went on, then reset itself, and that was noticed")


def second_start_counts(t, pc):
    """Check 11: the same run folder, a second start: the counter in vars.fd goes on."""
    pc.start()
    _, found = pc.com1.wait(standin.SAYS_START, START_LIMIT)
    if found.groups() != ("0", "2"):
        raise Failed(f"the second start says start {found.group(2)}, expected 2")
    pc.com1.wait(standin.SAYS_READY, 10.0)
    problem = t00.strip_problem(pc.screenshot(), standin_table(), "STOPPED", 2)
    if problem:
        raise Failed(f"the strip of the second start: {problem}")
    inside_is_seen(t, pc, start=2)
    if not (pc.run / "com1.start1.log").is_file():
        raise Failed("the COM1 log of the first start was not kept")


def disk_is_watched(t):
    """Check 12: a PC that really writes to its disk. Flushes are counted, and the brake works as 15.3 says."""
    folder, _ = standin_image(t, modes=["disk_phase"])
    pc = t.machine(folder)
    pc.start()
    pc.com1.wait(standin.SAYS_DISK_PHASE, START_LIMIT)

    def write(limit):
        """Lets the stand-in write one block and flush. Returns the number of the write when it is done."""
        pc.press("w")
        _, found = pc.com1.wait(standin.SAYS_WRITE, limit)
        if found.group(2) != "done":
            raise Failed(f"the stand-in could not write to its disk: {found.group(0)}")
        return int(found.group(1))

    before = pc.qmp.blockstats("d0")
    write(15.0)
    after = pc.qmp.blockstats("d0")
    flushes, writes = after["flush_operations"] - before["flush_operations"], after["wr_operations"] - before["wr_operations"]
    if flushes != 1 or writes < 1:
        raise Failed(f"one write and one flush of the PC count as {writes} writes and {flushes} flushes")

    # The brake: the first write after it still passes at once, the next one waits (15.3).
    pc.brake(True)
    began = time.monotonic()
    write(10.0)
    first = time.monotonic() - began
    pc.press("w")
    try:
        _, found = pc.com1.wait(standin.SAYS_WRITE, 3.0)
        raise Failed(f"with the brake on, the second write was not held: {found.group(0)}")
    except TimedOut:
        pass
    pc.brake(False)
    began = time.monotonic()
    _, found = pc.com1.wait(standin.SAYS_WRITE, 15.0)
    if found.groups() != ("3", "done"):
        raise Failed(f"after the brake was taken off, the held write ended as: {found.group(0)}")
    held = time.monotonic() - began
    pc.press("x")
    pc.com1.wait(standin.SAYS_READY, 15.0)
    pc.stop()
    # What the PC wrote and flushed is in the disk file after the power cut: block 0 of partition 2.
    with open(pc.run / "disk.img", "rb") as file:
        _, start, _ = disk.partitions(file)[1]
        file.seek(start)
        written = file.read(512)
    if written != bytes([3]) + b"\x5a" * 511:
        raise Failed(f"the disk file does not hold the block that the PC wrote last: it starts with {written[:8].hex()}")
    t.say(f"1 flush counted for 1 flush; with the brake on, the first write was done {first:.2f} s after its key, the second "
          f"was held for 3 s and done {held:.2f} s after the brake was off; the disk file holds the last write")


# The checks of `parts`, the first job of "run.py selftest".
CHECKS = {
    1: "the reader of screenshots gives exact text and colours (no PC needed)",
    2: "lines of COM1 are read as they come, and a wait ends at its time limit (no PC needed)",
    3: "the stand-in is built, and its disk image holds exactly that file",
    4: "checks 1 and 7 of T00 can fail, and the verdict on a broken build is right (no PC needed)",
    5: "the command that starts QEMU is the one of section 15.3 of the contract",
    6: "QEMU starts, and the lines of COM1 arrive within their time limits",
    7: "the screenshot is 1024 x 768 and is read exactly: 5 rows of 95 characters with their colours",
    8: "keys pressed through QMP arrive as keyboard codes (6 random keys, the seed is printed)",
    9: "memory is read (pmemsave), the disk's counters answer (query-blockstats), the brake is set and taken off (block_set_io_throttle)",
    10: "stop by process id stops this PC and no other; a PC that resets itself is noticed",
    11: "a second start with the same vars.fd counts on: start 2",
    12: "a PC that writes to its disk: its flushes are counted, and the brake lets one write pass and holds the next (15.3)",
}


def parts(t, seed=None):
    """The parts of the harness: first alone, then against a real QEMU with the stand-in."""
    seed = random.SystemRandom().randrange(1_000_000) if seed is None else seed
    with t.check(1, CHECKS[1]):
        reader_is_exact(t)
    with t.check(2, CHECKS[2]):
        com1_is_read(t)
    with t.check(3, CHECKS[3]):
        good, program = standin_image(t)
        t.image = good
        if disk.boot_file(good / "disk.img") != program or (good / "vars.fd").read_bytes() != Path(OVMF_VARS).read_bytes():
            raise Failed("the image does not hold the stand-in that was built, or its vars.fd is not fresh")
        t.say(f"stand-in: {len(program):,} bytes, SHA-256 {disk.sha256(program)[:16]}...")
    with t.check(4, CHECKS[4]):
        checks_without_a_pc(t, good)
    with t.check(5, CHECKS[5]):
        command_is_the_contracts(t)
    pc = t.machine()
    with t.check(6, CHECKS[6]):
        pc_starts(t, pc)
    with t.check(7, CHECKS[7]):
        screen_is_read(t, pc)
    with t.check(8, CHECKS[8]):
        keys_arrive(t, pc, seed)
    with t.check(9, CHECKS[9]):
        inside_is_seen(t, pc)
    with t.check(10, CHECKS[10]):
        only_its_own_pc_stops(t, pc)
    with t.check(11, CHECKS[11]):
        second_start_counts(t, pc)
        pc.stop()
    with t.check(12, CHECKS[12]):
        disk_is_watched(t)


# ---------------------------------------------------------------------------
# The jobs
# ---------------------------------------------------------------------------

def _job(title, function, name, expect, pcs=1, broken=None, **arguments):
    # The image is made by the run itself, in its run folder: see `standin_image`.
    return Job(title=title, module=__name__, function=function, name=name, image=str(OUT / "runs"), broken=broken,
               shots_dir=str(PICTURES if expect == {"kind": "pass"} else FAULT_PICTURES), expect=expect, pcs=pcs, arguments=arguments)


def jobs(broken, options):
    """What `run.py selftest` and `run.py --broken selftest` run."""
    if not broken:
        return [
            # Check 10 of the parts has two PCs on at the same time.
            _job("the parts of the harness", "parts", "parts", {"kind": "pass"}, pcs=2, seed=options.get("seed")),
            _job("T00 against the stand-in", "t00_on_standin", "T00-standin", {"kind": "pass"}),
        ]
    runs = []
    for fault, (check, words) in FAULTS.items():
        runs.append(_job(f"T00 against a stand-in with the fault {fault}", "t00_on_standin", f"T00-{fault}",
                         {"kind": "fail", "check": check, "words": words}, faults=[fault]))
    for name, (lines, check, words) in WRONG_LINES.items():
        runs.append(_job(f"T00 against a stand-in with wrong first lines: {name}", "t00_on_standin", f"T00-{name}",
                         {"kind": "fail", "check": check, "words": words}, lines=lines))
    # The verdicts on broken builds (15.8). Here the stand-in plays a broken
    # build: it names one in its first line, as the kernel does. The named
    # check is always 2.
    def verdict(title, name, wanted, words, faults, says, broken="bad_standin"):
        return _job(f"verdict: {title}", "t00_on_standin", f"T00-verdict-{name}",
                    {"kind": "verdict", "named": 2, "verdict": wanted, "words": words}, broken=broken, faults=faults, builds=says)
    runs += [
        verdict("a broken build that the test catches", "caught", CAUGHT, "failed at check 2", ["no_strip"], "bad_standin"),
        verdict("a broken build that removes nothing", "nothing", NOT_CAUGHT, "the test passed", [], "bad_nothing", broken="bad_nothing"),
        verdict("a broken build that fails at another check", "elsewhere", ELSEWHERE, "failed at check 3", ["ticks_when_stopped"], "bad_standin"),
        verdict("an image that does not say it is the broken build", "unannounced", ELSEWHERE,
                "This is not the build with bad_standin", ["no_strip"], "none"),
        verdict("a broken build that does not start", "silent", ELSEWHERE, "did not get as far as its first lines", ["silent"], "bad_standin"),
    ]
    return runs
