"""The lines of the first serial port, COM1. (Windows allows no file with that name.)

QEMU writes everything the PC sends to COM1 into a file. This module reads
that file as it grows and gives whole lines. Every wait has a time limit.

Before the kernel's first line the firmware writes text of its own, with
screen control codes in it. The codes are taken out. Tests look for lines by
pattern, never by line number.
"""

import re
import time
from collections import namedtuple

# One line: its number in the log (from 0), its text, and when it came. The
# harness only knows that it came between two of its looks at the file:
# later than `after`, not later than `at` (both time.monotonic).
Line = namedtuple("Line", "number text at after")

_CONTROL_CODE = re.compile(r"\x1b\[[0-9;=?]*[A-Za-z]")
_OTHER_CONTROL = re.compile(r"[\x00-\x08\x0b-\x1f\x7f]")

# How often a waiting harness looks at the file.
LOOK_EVERY = 0.02


class TimedOut(Exception):
    """What a wait was waiting for did not come within its time limit."""


def clean(raw):
    """One raw line as text: without the line end, without control codes."""
    text = raw.decode("utf-8", errors="replace").rstrip("\r")
    text = _CONTROL_CODE.sub("", text)
    return _OTHER_CONTROL.sub(lambda found: "\\x%02x" % ord(found.group()), text)


def _pattern(pattern):
    return re.compile(pattern) if isinstance(pattern, str) else pattern


class Com1:
    def __init__(self, path, check=None):
        """`check` is called at every look. It raises if the PC is gone, so that no wait outlives it."""
        self.path = str(path)
        self.lines = []
        self._check = check or (lambda: None)
        self._read = 0          # bytes of the file taken so far
        self._rest = b""        # the start of a line that is not complete yet
        self._cursor = 0        # the next line that `wait` looks at
        self._looked = time.monotonic()     # the moment of the look before

    def look(self):
        """Takes what is new in the file. Returns the number of new whole lines."""
        before, now = self._looked, time.monotonic()
        try:
            with open(self.path, "rb") as log:
                log.seek(self._read)
                new = log.read()
        except FileNotFoundError:
            new = b""
        self._looked = now
        if not new:
            return 0
        self._read += len(new)
        pieces = (self._rest + new).split(b"\n")
        self._rest = pieces.pop()
        for piece in pieces:
            self.lines.append(Line(len(self.lines), clean(piece), now, before))
        return len(pieces)

    def mark(self):
        """A place in the log: everything that comes later is "since" it."""
        self.look()
        return len(self.lines)

    def since(self, mark, pattern=None):
        """The lines since a mark; with a pattern, only those that fit it."""
        self.look()
        lines = self.lines[mark:]
        if pattern is None:
            return lines
        pattern = _pattern(pattern)
        return [line for line in lines if pattern.search(line.text)]

    def wait(self, pattern, limit, what=None):
        """Waits for the next line that fits the pattern. Returns (line, match).

        Each call goes on behind the line that the call before it returned,
        so two waits in a row find two lines in their order.
        """
        pattern = _pattern(pattern)
        end = time.monotonic() + limit
        while True:
            self.look()
            while self._cursor < len(self.lines):
                line = self.lines[self._cursor]
                self._cursor += 1
                found = pattern.search(line.text)
                if found:
                    return line, found
            self._check()
            if time.monotonic() >= end:
                raise TimedOut(f"COM1 did not show {what or 'a line like ' + repr(pattern.pattern)} within {limit:.1f} s")
            time.sleep(LOOK_EVERY)

    def watch(self, pattern, seconds):
        """Watches for `seconds` and returns every line that fits the pattern and came in that time."""
        pattern = _pattern(pattern)
        mark = self.mark()
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            self.look()
            self._check()
            time.sleep(LOOK_EVERY)
        return self.since(mark, pattern)

    def tail(self, count=12):
        """The newest lines, for people who read a failure."""
        self.look()
        lines = [line.text for line in self.lines[-count:]]
        if self._rest:
            lines.append(clean(self._rest) + "   (this line has no end yet)")
        if not lines:
            return "  (COM1 is empty)"
        return "\n".join("  | " + line for line in lines)
