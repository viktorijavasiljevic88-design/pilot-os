"""The harness's own stand-in for the PC, for its self-test.

bench/selftest is a tiny UEFI program that plays what test T00 looks at. It is
not Pilot OS. This module builds it, writes the settings of one run into the
built file, and makes a disk image around it.

The stand-in has faults: things it does wrong on purpose when the harness
asks for it. With them the harness tests its own tests: each check of T00
must fail for a stand-in with the matching fault.
"""

import os
import shutil
import struct
import subprocess
from pathlib import Path

from . import BENCH, ROOT, disk
from .machine import OVMF_VARS

CRATE = BENCH / "selftest"

# The same bits as `mod fault` in bench/selftest/src/main.rs.
FAULTS = {
    "no_strip": 1 << 0,                 # the strip is not drawn
    "wrong_colour": 1 << 1,             # the strip has the running colour while stopped
    "wrong_column": 1 << 2,             # STOPPED and RUNNING start one column too far right
    "silent": 1 << 3,                   # the first lines are not written to COM1
    "ticks_when_stopped": 1 << 4,       # tick lines while stopped, from 2 s after the start
    "clock_stuck": 1 << 5,              # the seconds in the bottom row stay 0
    "g_ignored": 1 << 6,                # the key G does nothing
    "running_red": 1 << 7,              # RUNNING is shown in the stopped colour
    "no_ticks": 1 << 8,                 # no tick line while running
    "ticks_repeat": 1 << 9,             # every tick line has the number 1
    "f12_ignored": 1 << 10,             # the key F12 does nothing
    "f12_slow": 1 << 11,                # the strip shows STOPPED only 2 s after F12
    "ticks_after_stop": 1 << 12,        # the strip shows STOPPED, the ticks go on
    "clock_dies_after_stop": 1 << 13,   # the seconds stand still after F12
    "starts_stuck": 1 << 14,            # every start is "start 1"
    "ticks_die": 1 << 15,               # after five tick lines no more come
    "two_more_ticks": 1 << 16,          # after F12 two more tick lines come, then none
    "ticks_at_start": 1 << 17,          # three tick lines right at the start, then none while stopped
    "one_late_tick": 1 << 18,           # one more tick line 1 s after F12
    "runs_again": 1 << 19,              # 2 s after F12 the strip shows RUNNING again by itself
    "opens_alone": 1 << 20,             # 2 s after the start the strip shows RUNNING by itself
}

# The same bits as `mod mode` there: extra things that the stand-in does on request.
MODES = {
    "disk_phase": 1 << 0,               # before anything else: write to the disk when the harness presses W
}

# The same layout as `struct Config` in bench/selftest/src/main.rs.
MAGIC = b"STAND-IN CONFIG:"
CONFIG = struct.Struct("<16sI4s4s4s32s64s512sI")

# Where the stand-in draws what; the same rows as in main.rs.
ROW_WHAT, ROW_GLYPHS, ROW_BLOCKS, ROW_KEYS, ROW_CLOCK = 3, 5, 11, 13, 47
WHAT = "THIS IS THE STAND-IN OF THE TEST HARNESS (bench/selftest), NOT PILOT OS."
# The colours of the first three of its five rows of glyphs, as (ink, paper).
# The fourth and fifth row have the strip's colours, stopped and running.
GLYPH_COLOURS = [((255, 255, 255), (0, 0, 0)), ((0, 0, 0), (255, 255, 255)), ((255, 255, 0), (0, 0, 128))]
# Its lines on COM1.
SAYS_WHAT = "STAND-IN: this is the stand-in of the test harness (bench/selftest), not Pilot OS."
SAYS_READY = r"^STAND-IN: ready$"
SAYS_KEY = r"^STAND-IN: key ([0-9a-f]+)$"
SAYS_START = r"^STAND-IN: faults 0x([0-9a-f]+), start (\d+)$"
SAYS_DISK_PHASE = r"^STAND-IN: disk phase\."
SAYS_WRITE = r"^STAND-IN: write (\d+) (done|failed)$"
MARK_NAME = "standin-mark"
MARK_TEXT = b"STAND-IN MEMORY MARK, START NO "     # then one byte: the number of the start


class StandInProblem(Exception):
    pass


def _mind_dev_null(say):
    """Cargo reads /dev/null as an empty file. See the same function in tools/build.py."""
    if os.path.isfile("/dev/null"):
        say("WARNING: /dev/null on this machine is a plain file, not the null device. Emptying it before cargo runs.")
        with open("/dev/null", "w"):
            pass


def target_dir():
    """Cargo's folder for the stand-in: its own, so that it never waits for another build."""
    return Path(os.environ.get("CARGO_TARGET_DIR") or ROOT / "target").resolve() / "bench-selftest"


def build(say=print):
    """Builds bench/selftest and returns the path of the UEFI program."""
    _mind_dev_null(say)
    environment = dict(os.environ, CARGO_TARGET_DIR=str(target_dir()))
    for name in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_BUILD_RUSTFLAGS"):
        environment.pop(name, None)
    command = ["cargo", "build", "--release", "--target", "x86_64-unknown-uefi"]
    try:
        done = subprocess.run(command, cwd=CRATE, env=environment, stdin=subprocess.DEVNULL, capture_output=True, text=True)
    except FileNotFoundError:
        raise StandInProblem("cargo is not installed") from None
    if done.returncode != 0:
        raise StandInProblem(f"cargo could not build bench/selftest:\n{done.stdout}{done.stderr}")
    built = target_dir() / "x86_64-unknown-uefi" / "release" / "standin.efi"
    if not built.is_file():
        raise StandInProblem(f"cargo built bench/selftest, but {built} is not there")
    return built


def _fixed(text, length, what):
    raw = text.encode("ascii")
    if len(raw) >= length:
        raise StandInProblem(f"the stand-in's {what} may have {length - 1} bytes, not {len(raw)}")
    return raw


def configure(program, faults=(), letters=(255, 255, 255), stopped=(170, 0, 0), running=(0, 0, 170),
              tick="stand-in tick ", clock="stand-in, not Pilot OS: # s since start", first_lines="", modes=()):
    """The bytes of the stand-in with the settings of one run written into them."""
    if program.count(MAGIC) != 1:
        raise StandInProblem(f"the built stand-in holds its settings mark {program.count(MAGIC)} times, not once")
    fault_bits = sum(FAULTS[fault] for fault in set(faults))
    mode_bits = sum(MODES[mode] for mode in set(modes))
    settings = CONFIG.pack(MAGIC, fault_bits, bytes(letters) + b"\0", bytes(stopped) + b"\0", bytes(running) + b"\0",
                           _fixed(tick, 32, "tick text"), _fixed(clock, 64, "clock text"), _fixed(first_lines, 512, "first lines"),
                           mode_bits)
    at = program.index(MAGIC)
    return program[:at] + settings + program[at + len(settings):]


def make_image(folder, program):
    """Makes `folder`/disk.img with the given stand-in as its boot file, and a fresh `folder`/vars.fd."""
    folder = Path(folder)
    if folder.exists():
        shutil.rmtree(folder)
    folder.mkdir(parents=True)
    (folder / "BOOTX64.EFI").write_bytes(program)
    disk.make(folder / "disk.img", folder / "BOOTX64.EFI")
    if not Path(OVMF_VARS).is_file():
        raise StandInProblem(f"{OVMF_VARS} is missing (it comes with the package ovmf)")
    shutil.copyfile(OVMF_VARS, folder / "vars.fd")
    return folder
