#!/usr/bin/env python3
"""Runs the real floor programs `screen` and `port` on Linux, without a kernel.

    python3 tools/shot/barehost/barehost.py
        Takes the files out/first-light/parts/screen and .../port, as
        "python3 tools/build.py first-light" leaves them, plays the steps of
        test T00 with them and checks what they do. Pictures of the
        framebuffer go to out/shots/barehost-*.png.

    Options:
      --parts DIR          another folder with the files `screen` and `port`
      --broken bad_strip   the files are the broken build bad_strip: the check
                           of the strip must fail, and the run passes if it does
      --shots DIR          where the pictures go

THIS IS NOT PILOT OS, NOT ITS KERNEL, AND NOT TEST T00. It is a workbench
tool, like worldhost for worlds (contract 15.4). It exists because the floor
programs were written before a kernel could start them.

How it works. A floor program is a file for the bare target, linked at
0x400000. loader.c maps such a file into an empty Linux process at the
addresses of contract section 5.2 and stops. This tool then lets the process
run under ptrace. Every `syscall` instruction stops it again, and this tool
answers the call the way docs/build-notes/kernel.md, section 1, promises that
the kernel will: SEND, RECV, WAIT, TIME, RANDOM, GO, KEY, LOOK at the gate,
SAY. Time is simulated: a program runs until it calls WAIT, then the clock
jumps to the next thing that is due. Keys come from the script below. The
framebuffer is plain memory at 0x5000_0000.

What a passing run shows: the start code of `rt`, the heap, the kernel calls,
the main loops of both programs and the drawing into a framebuffer work as
built, and the picture reads back with the reader of the test harness
(bench/harness/screen.py).
What it does not show: anything about the real kernel, the boot program or a
PC. The stand-in answers calls; it protects nothing.

Needs Linux on x86-64, gcc, and Python with Pillow.
"""

import argparse
import contextlib
import ctypes
import os
import re
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent.parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / "bench"))
try:
    from harness.screen import Screen, field_problem     # the one reader of screenshots in this project
except ImportError as problem:
    sys.exit(f"barehost: cannot use bench/harness/screen.py, the reader of the test harness: {problem}")

libc = ctypes.CDLL(None, use_errno=True)
libc.ptrace.restype = ctypes.c_long
libc.ptrace.argtypes = [ctypes.c_long, ctypes.c_long, ctypes.c_void_p, ctypes.c_void_p]

PTRACE_GETREGS, PTRACE_SETREGS, PTRACE_SYSEMU = 12, 13, 31
PTRACE_SETOPTIONS, PTRACE_GETSIGINFO = 0x4200, 0x4202
PTRACE_O_TRACESYSGOOD, PTRACE_O_EXITKILL = 1, 0x100000

REG_NAMES = ("r15 r14 r13 r12 rbp rbx r11 r10 r9 r8 rax rcx rdx rsi rdi orig_rax rip cs eflags rsp ss "
             "fs_base gs_base ds es fs gs").split()


class Regs(ctypes.Structure):
    _fields_ = [(name, ctypes.c_ulonglong) for name in REG_NAMES]


# From the contract: section 5.2 (addresses), 3 (sizes), 7 (calls, errors, events).
HEAP, STACK_TOP, START_INFO, FRAMEBUFFER = 0x1000_0000, 0x2000_0000, 0x2FFF_0000, 0x5000_0000
SEND, RECV, WAIT, TIME, RANDOM, LOOK, GO, KEY, SAY = 1, 2, 3, 4, 5, 41, 48, 49, 56
BAD, NO, EMPTY, BIG, STATE = -1, -2, -4, -5, -6
KEYS, GATE, UNTIL = 1 << 40, 1 << 41, 1 << 63
ALL_ONES = (1 << 64) - 1
SCREEN, PORT = 0, 8
NAMES = {SCREEN: "screen", PORT: "port"}
WIRE_OF = {SCREEN: 0, PORT: 2}                                       # each one's wire to the door
SIZES = {SCREEN: (4 << 20, 64 << 10), PORT: (8 << 20, 256 << 10)}    # heap, stack
CALL_COST = 20_000              # every kernel call takes 20 microseconds of simulated time
SECOND = 10**9
ADD_FOR_1970 = 1_800_000_000 * SECOND    # what TIME gives in rdx: the start was on a day in 2027

# Codes of the keyboard (set 1). A key going up sends its code plus 0x80.
KEY_G, KEY_F12, UP = 0x22, 0x58, 0x80


# So long one program may run, in real seconds, before it must call the kernel again.
RUN_LIMIT = 5.0


class Stuck(Exception):
    """A program ran for RUN_LIMIT without a kernel call."""


def _stuck(signum, frame):
    raise Stuck()


def die(message):
    sys.exit(f"barehost: {message}")


def ptrace(request, pid, addr=None, data=None):
    ctypes.set_errno(0)
    result = libc.ptrace(request, pid, addr, data)
    if result == -1 and ctypes.get_errno():
        raise OSError(ctypes.get_errno(), f"ptrace request {request}: {os.strerror(ctypes.get_errno())}")
    return result


def entry_of(elf):
    if elf[:4] != b"\x7fELF" or elf[4] != 2:
        die("a program file is not a 64-bit ELF file")
    return struct.unpack_from("<Q", elf, 24)[0]


def start_info(me, fb, starts, fb_named):
    """The StartInfo page of contract section 4, as the kernel notes (1.2) fill it.

    `fb_named` is the address that the field `fb` names. The framebuffer
    itself is always mapped at the address of section 5.2.
    """
    width, height, stride, fmt = fb if me == SCREEN else (0, 0, 0, 0)
    key = bytes(range(32)) if me == SCREEN else bytes(32)      # the machine key: zero for the port
    info = struct.pack("<8sIIQQQQQIIIIQQQQII2Q2IQ32s32s", b"PILOTSTA", 1, me, HEAP, SIZES[me][0], 0, 0,
                       fb_named if me == SCREEN else 0, width, height, stride, fmt,
                       0, 0, 0, 0, 0, 0, 0, 0, 0, 0, starts, bytes(32), key)
    assert len(info) == 208
    return info


class Program:
    """One floor program inside a Linux process that holds nothing else at its addresses."""

    def __init__(self, me, file, fb, starts, gated, work, fb_named):
        self.me, self.name, self.gated = me, NAMES[me], gated
        self.waiting = None              # (mask, until) while it sleeps in WAIT
        self.events = 0                  # the remembered events: KEYS, GATE
        self.inbox = []                  # messages waiting on its wire
        self.dead = None                 # why it ended, if it did
        self.calls = 0
        heap_len, self.stack_len = SIZES[me]
        info_file = work / f"start-info-{me}"
        info_file.write_bytes(start_info(me, fb, starts, fb_named))
        fb_bytes = fb[2] * fb[1] * 4 if me == SCREEN else 0

        self.pid = os.fork()
        if self.pid == 0:
            try:
                os.execv(str(work / "loader"), ["loader", str(file), str(info_file), str(heap_len), str(self.stack_len), str(fb_bytes)])
            finally:
                os._exit(95)
        _, status = os.waitpid(self.pid, 0)
        if not os.WIFSTOPPED(status) or os.WSTOPSIG(status) != signal.SIGSTOP:
            die(f"{self.name}: the loader did not get as far as its stop: status {status:#x}")
        ptrace(PTRACE_SETOPTIONS, self.pid, None, PTRACE_O_TRACESYSGOOD | PTRACE_O_EXITKILL)
        self.mem = os.open(f"/proc/{self.pid}/mem", os.O_RDWR)
        regs = self.regs()
        for name in REG_NAMES:
            if name not in ("cs", "ss", "ds", "es", "fs", "gs", "fs_base", "gs_base"):
                setattr(regs, name, 0)
        # What `rt` expects at the start (kernel notes 1.2): rip = entry, rsp =
        # top of the stack, rflags = 0x202, every other register 0.
        regs.rip, regs.rsp, regs.eflags = entry_of(Path(file).read_bytes()), STACK_TOP, 0x202
        regs.orig_rax = ALL_ONES         # tells Linux: this process is not inside one of its own calls
        self.set_regs(regs)

    def regs(self):
        regs = Regs()
        ptrace(PTRACE_GETREGS, self.pid, None, ctypes.byref(regs))
        return regs

    def set_regs(self, regs):
        ptrace(PTRACE_SETREGS, self.pid, None, ctypes.byref(regs))

    def read(self, at, size):
        """Bytes of the program's memory. None if not all of them are mapped."""
        try:
            data = os.pread(self.mem, size, at)
        except OSError:
            return None
        return data if len(data) == size else None

    def write(self, at, data):
        try:
            return os.pwrite(self.mem, data, at) == len(data)
        except OSError:
            return False

    def stack_used(self):
        """How deep the stack ever went, in bytes: the stack starts as zeros."""
        stack = self.read(STACK_TOP - self.stack_len, self.stack_len)
        return self.stack_len - (len(stack) - len(stack.lstrip(b"\0")))

    def end(self):
        try:
            os.kill(self.pid, signal.SIGKILL)       # only the process this tool started, by its id
            os.waitpid(self.pid, 0)
        except (ProcessLookupError, ChildProcessError):
            pass
        os.close(self.mem)


class Machine:
    """The stand-in for the kernel: the gate, the keys, the clock, COM1, and the two programs."""

    def __init__(self, parts, work, fb=(1024, 768, 1024, 1), starts=1, look_works=True, fb_named=FRAMEBUFFER):
        self.fb = fb                       # width, height, points in a line, format (0 = RGB, 1 = BGR)
        self.now = 0
        self.open, self.stops = False, 0   # the gate is closed at every start
        self.keys = []                     # (code, stops), at most 64
        self.com1 = []                     # (time, line)
        self.go_calls = []                 # (stops, result)
        self.big_answers = 0               # how often RECV said: your buffer is too small
        self.look_works = look_works
        self.screen = Program(SCREEN, parts / "screen", fb, starts, False, work, fb_named)
        self.port = Program(PORT, parts / "port", fb, starts, True, work, fb_named)
        self.programs = [self.screen, self.port]     # in the order of 7.2: the screen goes first

    def end(self):
        for program in self.programs:
            program.end()

    # --- the kernel calls ------------------------------------------------------

    def call(self, p, number, a, b, c):
        """Answers one call. Gives (rax, rdx), or None if the program now sleeps in WAIT."""
        self.now += CALL_COST
        p.calls += 1
        if number == SAY:
            text = p.read(a, b) if b <= 200 else None
            if text is None:
                return BAD, c
            shown = "".join(chr(byte) if 0x20 <= byte <= 0x7E else f"\\x{byte:02x}" for byte in text)
            self.com1.append((self.now, f"{p.name}: {shown}"))
            return 0, c
        if number == TIME:
            return self.now, ADD_FOR_1970
        if number == RANDOM:
            return (0, c) if b <= 4096 and p.write(a, os.urandom(b)) else (BAD, c)
        if number == WAIT:
            p.waiting = (a, b)
            return None
        if number in (SEND, RECV) and a != WIRE_OF[p.me]:
            return NO, c
        if number == SEND:
            message = p.read(b, c) if 1 <= c <= 65_536 else None
            if message is None:
                return BAD, c
            # Nobody is at the other end; the message goes nowhere. Only the
            # key G needs the door (13.1): WANTGO comes back as GOOK, here
            # always, so that GO itself must refuse a G from before the last F12.
            if p.me == SCREEN and message[:2] == struct.pack("<H", 0x0588):
                self.deliver(struct.pack("<HHI", 0x0504, 0, 0) + message[8:12])
            return 0, c
        if number == RECV:
            if p.read(b, c) is None:
                return BAD, c
            if not p.inbox:
                return EMPTY, c
            if len(p.inbox[0]) > c:
                self.big_answers += 1
                return BIG, len(p.inbox[0])
            message = p.inbox.pop(0)
            return (len(message), c) if p.write(b, message) else (BAD, c)
        if number == KEY and p.me == SCREEN:
            return self.keys.pop(0) if self.keys else (EMPTY, c)
        if number == GO and p.me == SCREEN:
            result = 0 if a == self.stops else STATE
            self.go_calls.append((a, result))
            if result == 0:
                self.open = True
                p.events |= GATE
            return result, c
        if number == LOOK and p.me == SCREEN and a == 3 and self.look_works:
            look = struct.pack("<IIQQQ", int(self.open), self.stops, 0, 0, 0)
            return (0, c) if p.write(b, look) else (BAD, c)
        return NO, c

    def wake(self, p):
        """Gives WAIT its result if the sleeping program has a reason to go on."""
        mask, until = p.waiting
        due = until != ALL_ONES and self.now >= until
        true = p.events | (UNTIL if due else 0) | ((1 << WIRE_OF[p.me]) if p.inbox else 0)
        if not true & mask and not due:
            return False
        p.events &= ~(true & mask)
        p.waiting = None
        regs = p.regs()
        regs.rax = true & mask
        p.set_regs(regs)
        return True

    def run(self, p):
        """Lets one program run until it sleeps in WAIT or dies.

        The real kernel takes the processor away after 10 ms (7.2). Here a
        program that never calls the kernel again would hang this tool, so
        it gets RUN_LIMIT seconds of real time and is then ended.
        """
        signal.signal(signal.SIGALRM, _stuck)
        signal.setitimer(signal.ITIMER_REAL, RUN_LIMIT)
        try:
            self._run(p)
        except Stuck:
            p.dead = f"it ran for {RUN_LIMIT:g} s without a kernel call"
            with contextlib.suppress(ProcessLookupError):
                os.kill(p.pid, signal.SIGKILL)          # only the process this tool started, by its id
        finally:
            signal.setitimer(signal.ITIMER_REAL, 0)

    def _run(self, p):
        for _ in range(1_000_000):
            ptrace(PTRACE_SYSEMU, p.pid, None, None)
            _, status = os.waitpid(p.pid, 0)
            if not os.WIFSTOPPED(status):
                p.dead = f"its process is gone: status {status:#x}"
                return
            if os.WSTOPSIG(status) != signal.SIGTRAP | 0x80:
                regs = p.regs()
                info = (ctypes.c_ulonglong * 16)()
                ptrace(PTRACE_GETSIGINFO, p.pid, None, ctypes.byref(info))
                p.dead = (f"exception: {signal.Signals(os.WSTOPSIG(status)).name} at rip {regs.rip:#x}, "
                          f"address {info[2]:#x}, rsp {regs.rsp:#x}")
                return
            regs = p.regs()
            result = self.call(p, regs.orig_rax, regs.rdi, regs.rsi, regs.rdx)
            if result is None:
                return
            regs.rax, regs.rdx = result[0] & ALL_ONES, result[1] & ALL_ONES
            p.set_regs(regs)
        p.dead = "a million kernel calls without a WAIT"

    # --- what happens from outside -----------------------------------------------

    def press(self, *codes):
        """Codes from the keyboard, as the interrupt of section 7.1 handles them."""
        for code in codes:
            if code == KEY_F12:             # F12 down closes the gate, at once
                self.open = False
                self.stops += 1
                self.screen.events |= GATE
            self.keys = (self.keys + [(code, self.stops)])[-64:]
            self.screen.events |= KEYS

    def deliver(self, message):
        """Puts a message on the screen's wire, as if a door had sent it."""
        self.screen.inbox.append(message)

    def settle(self):
        """Runs everything that can run now. The port only while the gate is open."""
        while True:
            for p in self.programs:
                if p.dead or (p.gated and not self.open) or (p.waiting and not self.wake(p)):
                    continue
                self.run(p)
                break
            else:
                return

    def until(self, seconds):
        """Lets simulated time pass up to `seconds` after the start."""
        end = int(seconds * SECOND)
        self.settle()
        while True:
            due = [p.waiting[1] for p in self.programs
                   if not p.dead and p.waiting and p.waiting[1] != ALL_ONES and (self.open or not p.gated)]
            if not due or min(due) > end:
                self.now = max(self.now, end)
                return
            self.now = max(self.now, min(due))
            self.settle()

    # --- eyes and ears -------------------------------------------------------------

    def picture(self):
        """The visible points of the framebuffer."""
        width, height, stride, fmt = self.fb
        raw = self.screen.read(FRAMEBUFFER, stride * height * 4)
        # In memory a point is red, green, blue, unused (format 0) or blue, green, red, unused (1).
        return Image.frombytes("RGB", (stride, height), raw, "raw", "RGBX" if fmt == 0 else "BGRX").crop((0, 0, width, height))

    def look(self, save=None):
        """The screen as the test harness would read it from a screenshot."""
        picture = self.picture()
        if save:
            save.parent.mkdir(parents=True, exist_ok=True)
            picture.save(save)
        return Screen(picture.width, picture.height, picture.tobytes())

    def said(self, name, since=0.0):
        return [line[len(name) + 2:] for at, line in self.com1 if at >= since * SECOND and line.startswith(name + ": ")]

    def ticks(self, since=0.0):
        """(time, number) of every line "port: tick N"."""
        found = [(at, re.fullmatch(r"port: tick (\d+)", line)) for at, line in self.com1 if at >= since * SECOND]
        return [(at, int(match.group(1))) for at, match in found if match]


# ---------------------------------------------------------------------------
# The rehearsal: the steps of test T00, and a few more
# ---------------------------------------------------------------------------

# What the screen builder told the harness (docs/build-notes/screen.md).
WHITE, RED, BLUE = (255, 255, 255), (170, 0, 0), (0, 0, 170)
CLOCK = re.compile(r"on for (\d+) s\s*$")


def strip_problem(screen, state, starts):
    """What is wrong with the strip, in the words of the harness. None if nothing is."""
    paper = BLUE if state == "RUNNING" else RED
    for (row, first, last), text in (((0, 0, 7), "PILOT"), ((0, 8, 17), state), ((0, 18, 29), f"start {starts}")):
        problem = field_problem(screen, row, first, last, text, WHITE, paper)
        if problem:
            return problem
    return None


def clock(screen):
    found = CLOCK.search(screen.text(47))
    return int(found.group(1)) if found else None


def colours(picture, box):
    """The colours inside a box (left, top, right, bottom) of a picture."""
    if box[2] <= box[0] or box[3] <= box[1]:
        return set()
    return {colour for _, colour in picture.crop(box).getcolors(maxcolors=1 << 24)}


def strip_message():
    """A STRIP message (section 11) with the examples of 9.1 and 13.1. No door sent it, and it says so."""
    def text(value):
        return struct.pack("<I", len(value)) + value
    # state, step, moment, saved_at. The door's times count from 1970 (section 11):
    # world 0 was saved 17 s after the start, world 1 at the start.
    worlds = [(2, 12, 57, ADD_FOR_1970 + 17 * SECOND), (1, 3, 4, ADD_FOR_1970)]
    return (struct.pack("<HHI", 0x0501, 0, 0)
            + struct.pack("<QBQ8sHH", 2, 0, 1234, bytes.fromhex("7f3a9c21d0b4e6f8"), 1, len(worlds))
            + b"".join(struct.pack("<BIIQ", *world) for world in worlds)
            + text(b"bank 12.34 of 100.00") + text(b"TEST PICTURE: NO DOOR SENT THIS"))


class Rehearsal:
    def __init__(self, parts, work, shots):
        self.parts, self.work, self.shots = parts, work, shots
        self.failed = []

    def check(self, ok, what):
        print(("  ok    " if ok else "  FAIL  ") + what)
        if not ok:
            self.failed.append(what)

    def machine(self, **settings):
        return Machine(self.parts, self.work, **settings)

    def broken_strip(self):
        """The broken build bad_strip: the check of the strip must fail, and nothing else."""
        m = self.machine()
        m.until(2.5)
        screen = m.look(self.shots / "barehost-bad_strip.png")
        problem = strip_problem(screen, "STOPPED", 1)
        self.check(problem is not None, f"the check of the strip fails: {problem}")
        self.check(screen.text(0).strip() == "" and screen.text(1).strip() == "", "rows 0 and 1 are empty")
        self.check(clock(screen) == 2 and not m.screen.dead, "the rest of the screen is drawn, and the clock shows 2 s")
        m.end()

    def run(self):
        check = self.check
        print("1. Start. Stopped.")
        m = self.machine()
        m.until(2.5)
        for at, line in m.com1:
            print(f"        COM1 at {at / SECOND:.3f} s: {line}")
        screen = m.look(self.shots / "barehost-1-stopped.png")
        problem = strip_problem(screen, "STOPPED", 1)
        check(problem is None, f"the strip shows PILOT, STOPPED, start 1, white on red ({problem})")
        check(not any(cell.char == "?" for row in screen.grid for cell in row), "every block of the picture is a character of the font")
        check(m.said("screen") == ["first picture drawn: 1024 x 768 points, start 1", "the gate is closed"], "the screen's two lines on COM1")
        check(clock(screen) == 2, f"the clock shows 2 s after 2.5 s: {clock(screen)}")
        m.until(5.5)
        check(clock(m.look()) == 5, "the clock shows 5 s after 5.5 s")
        check(not m.ticks() and m.port.calls == 0, "no tick line while stopped: the port has not run at all")

        print("2. The key G.")
        m.until(6.0)
        m.press(KEY_G)
        m.until(6.05)
        m.press(KEY_G | UP)
        m.until(6.5)
        screen = m.look(self.shots / "barehost-2-running.png")
        problem = strip_problem(screen, "RUNNING", 1)
        check(problem is None, f"the strip shows RUNNING, white on blue ({problem})")
        check(screen.text(47).startswith("F12 = stop everything "), "the bottom row no longer offers G")
        check(m.go_calls == [(0, 0)], f"one GO call with the stops of the key, answered 0: {m.go_calls}")
        check(m.said("screen", 6.0) == ["the gate is open"], "the screen says: the gate is open")
        m.until(9.0)
        said = m.said("port")
        check(bool(said) and said[0].startswith("STAND-IN for test T00, not the real port") and "tick" not in said[0],
              f"the port's first line says what it is: {said[:1]}")
        numbers = [number for _, number in m.ticks()]
        check(numbers == list(range(1, len(numbers) + 1)) and 25 <= len(numbers) <= 31,
              f"about ten tick lines a second, numbers rising by one: {len(numbers)} lines in 3 s")

        print("3. The key F12.")
        m.press(KEY_F12)
        m.settle()
        before = len(m.ticks())
        m.until(9.05)
        m.press(KEY_F12 | UP)
        m.until(9.2)
        screen = m.look(self.shots / "barehost-3-stopped-again.png")
        problem = strip_problem(screen, "STOPPED", 1)
        check(problem is None, f"the strip shows STOPPED again, white on red ({problem})")
        check(m.said("screen", 9.0) == ["the gate is closed"], "the screen says: the gate is closed")
        m.until(13.0)
        check(len(m.ticks()) == before, "no tick line in the 4 s after F12")
        check(clock(m.look()) == 13, "the clock still moves: 13 s")

        print("4. G again. The count goes on, without a burst.")
        m.press(KEY_G, KEY_G | UP)
        m.until(14.0)
        check(strip_problem(m.look(), "RUNNING", 1) is None, "RUNNING again")
        new = m.ticks(13.0)
        check([number for _, number in new] == list(range(before + 1, before + 1 + len(new))) and 9 <= len(new) <= 11,
              f"the numbers go on from {before + 1}: {len(new)} lines in one second")
        gaps = [later - earlier for (earlier, _), (later, _) in zip(new, new[1:])]
        check(bool(gaps) and min(gaps) >= 100_000_000, "no two lines closer than 100 ms after the long stop")

        print("5. G, and F12 before the screen has run. The gate must stay closed.")
        m.press(KEY_F12, KEY_F12 | UP)
        m.settle()
        m.until(15.0)
        m.press(KEY_G, KEY_F12)                  # G came with stops 2; F12 makes it 3
        m.settle()
        check(m.go_calls[-1] == (2, STATE), f"GO with the stops of the key G was answered STATE: {m.go_calls[-1]}")
        check("G: F12 was pressed after it, so the gate stays closed" in m.said("screen", 15.0), "the screen says why")
        check(not m.open and strip_problem(m.look(), "STOPPED", 1) is None, "the gate is closed, the strip shows STOPPED")

        print("6. F12, and G right after it. The gate opens.")
        m.press(KEY_F12 | UP, KEY_F12, KEY_F12 | UP, KEY_G, KEY_G | UP)
        m.settle()
        check(m.open and m.go_calls[-1] == (4, 0), f"GO with stops 4 was answered 0: {m.go_calls[-1]}")
        check(strip_problem(m.look(), "RUNNING", 1) is None, "the strip shows RUNNING")

        print("7. Messages on the screen's wire, as a door would send them.")
        m.until(20.0)
        m.deliver(b"\x01\x05\x00")                                   # too short to be anything
        m.deliver(struct.pack("<HHI", 0x0502, 0, 0) + bytes(3000))   # no good PAGE, and longer than rt's first buffer
        m.deliver(strip_message())
        m.until(20.5)
        screen = m.look(self.shots / "barehost-4-test-strip.png")
        check(screen.text(0).rstrip() == "PILOT   RUNNING   start 2     world 0 running step 12 moment 57 saved 3 s ago"
              "  world 1 paused step 3 moment 4 saved 20 s ago", f"row 0: {screen.text(0).rstrip()!r}")
        check(screen.text(1).rstrip() == "record 1234-7f3a9c21d0b4e6f8    waiting 1       bank 12.34 of 100.00"
              "            TEST PICTURE: NO DOOR SENT THIS", f"row 1: {screen.text(1).rstrip()!r}")
        check("   2 messages of the door could not be read   " in screen.text(47), f"row 47: {screen.text(47).strip()!r}")
        check("The steps are being read." in screen.text(2), f"with a door the view Steps is there: {screen.text(2).strip()!r}")
        check(m.big_answers == 1, "the long message needed a second RECV with a bigger buffer")
        check(not m.screen.dead and not m.port.dead, f"both programs are alive ({m.screen.dead}, {m.port.dead})")
        print(f"        kernel calls: screen {m.screen.calls}, port {m.port.calls}, in {m.now / SECOND:.1f} s of simulated time")
        print(f"        stack used: screen {m.screen.stack_used():,} of {m.screen.stack_len:,} bytes, "
              f"port {m.port.stack_used():,} of {m.port.stack_len:,} bytes")
        check(m.screen.stack_used() < m.screen.stack_len // 2, "the screen needs less than half of its stack")
        m.end()

        print("8. A second start.")
        m = self.machine(starts=2)
        m.until(1.5)
        check(strip_problem(m.look(), "STOPPED", 2) is None, "the strip shows start 2")
        m.end()

        print("9. Other screens: the other colour format, longer lines, a bigger screen.")
        first = None
        for fb in [(1024, 768, 1024, 1), (1024, 768, 1024, 0), (1024, 768, 1056, 1), (1280, 800, 1344, 0)]:
            m = self.machine(fb=fb)
            m.until(1.5)
            picture = m.picture()
            grid = m.look().grid
            first = first or grid
            # Around the grid the screen must be black, not what the firmware left.
            around = colours(picture, (1024, 0, fb[0], fb[1])) | colours(picture, (0, 768, fb[0], fb[1]))
            check(grid == first and around <= {(0, 0, 0)},
                  f"{fb[0]} x {fb[1]} points, {fb[2]} in a line, format {fb[3]}: the same text and colours, black around the grid")
            m.end()

        print("10. What cannot work stops the screen program, with a line that says why.")
        for what, settings, wanted in [
            ("an unknown colour format", dict(fb=(1024, 768, 1024, 2)), "the screen has a colour format that this program does not know"),
            ("a screen of 800 x 600 points", dict(fb=(800, 600, 800, 1)), "the screen is smaller than 1024 x 768 points"),
            ("a kernel that refuses LOOK at the gate", dict(look_works=False), "the kernel does not let the screen look at the gate: error -2"),
            ("a kernel that names another address for the framebuffer", dict(fb_named=0x8000_0000),
             "the kernel gave a screen at 0x80000000: 1024 x 768 points, 1024 in a line"),
        ]:
            m = self.machine(**settings)
            m.until(1.5)
            said = [line for line in m.said("screen") if line.startswith("panic at ")]
            check(len(said) == 1 and wanted in said[0] and "SIGILL" in str(m.screen.dead), f"{what}: {said} / {m.screen.dead}")
            m.end()


def main():
    parser = argparse.ArgumentParser(description="Runs the real screen and port programs on Linux with a stand-in for the kernel. Not Pilot OS.")
    parser.add_argument("--parts", default=str(ROOT / "out" / "first-light" / "parts"), help="the folder with the files `screen` and `port`")
    parser.add_argument("--broken", choices=["bad_strip"], help="the files are this broken build: its check must fail")
    parser.add_argument("--shots", default=str(ROOT / "out" / "shots"), help="where the pictures go")
    args = parser.parse_args()
    parts = Path(args.parts).resolve()
    for name in ("screen", "port"):
        if not (parts / name).is_file() or not (parts / name).stat().st_size:
            die(f"{parts / name} is missing or empty. Build first: python3 tools/build.py first-light")
    if not shutil.which("gcc"):
        die("gcc is not installed; it is needed for loader.c")

    work = Path(tempfile.mkdtemp(prefix="barehost-"))
    try:
        built = subprocess.run(["gcc", "-O1", "-Wall", "-o", str(work / "loader"), str(HERE / "loader.c")], capture_output=True, text=True)
        if built.returncode != 0:
            die("gcc could not build loader.c:\n" + built.stderr)
        rehearsal = Rehearsal(parts, work, Path(args.shots).resolve())
        print(f"barehost: the real programs of {parts}, with a stand-in for the kernel. Not Pilot OS, not test T00.")
        if args.broken:
            rehearsal.broken_strip()
        else:
            rehearsal.run()
    finally:
        shutil.rmtree(work, ignore_errors=True)
    if rehearsal.failed:
        sys.exit(f"barehost: FAILED: {len(rehearsal.failed)} checks: " + "; ".join(rehearsal.failed))
    print("barehost: every check passed" + (f" for the broken build {args.broken}: it is caught" if args.broken else ""))


if __name__ == "__main__":
    main()
