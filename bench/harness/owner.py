"""The owner in front of the PC: presses keys and reads the screen (contract, 13.1).

A test that needs a person uses `Owner`: it opens a view, chooses a line, reads
a card with every byte of the request, lets a send go or drops it, and types a
key. Everything goes through the keyboard and the picture, as for a person.
"""

import re
from collections import namedtuple

from .serial import TimedOut
from .testing import Failed

VIEWS = {"Steps": 1, "Waiting": 2, "Places": 3, "Record": 4}
LIST = range(4, 46)         # the rows of a list
REQUEST = range(11, 44)     # the rows of the request on a card
NOTE, KEYS = 46, 47
KEY_TIME = 20               # ms that a key is held

Card = namedtuple("Card", "send world nth of to why amount key read request digits")

# The US layout: the character, QEMU's name of its key, and whether Shift is held.
_PLAIN = dict(zip("-=[]\\;'`,./ ", ("minus", "equal", "bracket_left", "bracket_right", "backslash", "semicolon",
                                    "apostrophe", "grave_accent", "comma", "dot", "slash", "spc")))
_SHIFTED = dict(zip('!@#$%^&*()_+{}|:"~<>?', "1234567890-=[]\\;'`,./"))


def keys_of(character):
    """What QEMU must press for one character."""
    if character in _SHIFTED:
        return ["shift", *keys_of(_SHIFTED[character])]
    if character.isupper():
        return ["shift", character.lower()]
    return [_PLAIN.get(character, character)]


def bytes_of(rows):
    """The request that these rows of a card stand for (13.1).

    Rows of the head end with CR LF, and an empty one ends the head. In the
    body only the bytes that are shown count. A single backslash at the end
    says that the row goes on in the next one.
    """
    request, in_head, begins = bytearray(), True, True
    for number, row in enumerate(rows):
        goes_on = re.search(r"(?<!\\)\\$", row) is not None
        text = row[:-1] if goes_on else row
        for piece in re.findall(r"\\x[0-9a-f]{2}|[^\\]", text):
            request.append(int(piece[2:], 16) if len(piece) == 4 else ord(piece))
        if in_head and not goes_on:
            is_end = begins and not text
            if is_end or number + 1 < len(rows):
                request += b"\r\n"
            in_head = not is_end
        begins = not goes_on
    return bytes(request)


class Owner:
    def __init__(self, pc):
        self.pc = pc

    # --- keys -------------------------------------------------------------

    def press(self, *names):
        for name in names:
            self.pc.press(name, hold_ms=KEY_TIME)

    def type(self, text):
        for character in text:
            self.pc.press(*keys_of(character), hold_ms=KEY_TIME)

    # --- the screen ---------------------------------------------------------

    def sees(self, problem_of, limit=5.0):
        """Waits until `problem_of(rows)` finds nothing wrong. Gives the 48 rows as text."""
        screen, _ = self.pc.wait_screen(lambda screen: problem_of(screen.lines()), limit)
        return screen.lines()

    def sees_row(self, row, pattern, limit=5.0):
        """Waits until this pattern is found in a row. Gives the match."""
        def problem(rows):
            return None if re.search(pattern, rows[row]) else f"row {row} must show {pattern!r}, but it shows {rows[row]!r}"
        return re.search(pattern, self.sees(problem, limit)[row])

    def view(self, name):
        """Opens one of the four views and gives its first page."""
        self.press("esc", str(VIEWS[name]))
        tab = f"[{VIEWS[name]} {name}]"

        def problem(rows):
            if tab not in rows[2] or "The door is asked." in rows[4]:
                return f"the view {name} must be on the screen, but row 2 shows {rows[2]!r} and row 4 {rows[4]!r}"
            return None
        return self.lines_of(self.sees(problem))

    @staticmethod
    def lines_of(rows):
        return [rows[row][2:] for row in LIST if rows[row].strip()]

    def choose(self, name, pattern, limit=5.0):
        """Opens a view and moves to the newest line of its first page that has this pattern."""
        try:
            self.view(name)

            def problem(rows):
                lines = self.lines_of(rows)
                return None if any(re.search(pattern, line) for line in lines) else f"{name} must have the line {pattern!r}, but it shows {lines}"
            rows = self.sees(problem, limit)
        except TimedOut as late:
            raise Failed(str(late)) from None
        at = next(row for row in LIST if re.search(pattern, rows[row][2:]))
        self.press("home", *["down"] * (at - LIST[0]))
        self.sees_row(at, "^>")
        return rows[at][2:]

    # --- cards ----------------------------------------------------------------

    def open_card(self, send):
        """Opens the card of a send, reads the whole request on it, and stays there."""
        self.choose("Waiting", rf"^(world \d+: )?send {send} ")
        self.press("ret")
        head = self.sees_row(2, rf"^  Send {send} of world (\d) waits for your yes\. Card (\d+) of (\d+)\.$")
        rows, all_rows = self.pc.screen.lines(), []
        while True:
            size, first, last, count = map(int, re.fullmatch(r"  The request, (\d+) bytes, rows (\d+) to (\d+) of (\d+):", rows[10]).groups())
            shown = [rows[row] for row in REQUEST[:last - first + 1]]
            if any(row[:3] != "  |" for row in shown):
                raise Failed(f"the rows of the request must begin with '  |', but they are {shown}")
            all_rows[first - 1:] = [row[4:] for row in shown]
            digits = re.search(r"^  To let it go type (\d{4}):", rows[45])
            if (last == count) != bool(digits):
                raise Failed(f"the digits must stand behind the last row and nowhere else. Rows {first} to {last} of {count} are shown, and row 45 says {rows[45]!r}")
            if digits:
                break
            self.press("pgdn")
            rows = self.sees(lambda rows: None if rows[10].find(f"rows {first} to") < 0 else "page down did nothing")
        request = bytes_of(all_rows)
        if len(request) != size:
            raise Failed(f"the card says {size} bytes, but its rows stand for {len(request)}: {request!r}")
        fields = []
        for row, name in zip(range(4, 9), ("To", "Why", "Amount", "Key", "Has read")):
            if not rows[row].startswith(f"  {name:<10}"):
                raise Failed(f"row {row} of the card must say {name!r}, but it says {rows[row]!r}")
            fields.append(rows[row][12:])
        return Card(send, int(head.group(1)), int(head.group(2)), int(head.group(3)), *fields, request, digits.group(1))

    def wrong_digit(self):
        """Types a wrong digit on the open card. Gives the new digits."""
        digits, typed = self.sees_row(45, r"^  To let it go type (\d{4}): ?(\d*)").groups()
        self.type(str((int(digits[len(typed)]) + 1) % 10))
        self.pc.sleep(0.2)
        return self.sees_row(45, r"^  To let it go type (\d{4}): That was a wrong digit\. These are new ones\.$").group(1)

    def release(self, send):
        """Reads the card and types its digits. Gives the card."""
        card = self.open_card(send)
        self.type(card.digits)
        self.sees_row(NOTE, rf"^  send {send} may go$")
        return card

    def drop(self, send):
        card = self.open_card(send)
        self.type("n")
        self.sees_row(NOTE, rf"^  send {send} is dropped$")
        return card

    # --- the rest ----------------------------------------------------------------

    def set_key(self, place, key):
        """Types the key of a place."""
        self.choose("Places", rf"^{place} ")
        self.type("k")
        self.sees_row(4, rf"^  The key for {place}, place \d+$")
        self.type(key)
        rows = self.sees(lambda rows: None if rows[9].startswith(f"  {len(key)} characters.") else f"{len(key)} characters were typed, but row 9 says {rows[9]!r}")
        if key in "\n".join(rows):
            raise Failed("the key that is being typed stands on the screen")
        self.press("ret")
        self.sees_row(NOTE, rf"^  the key for {place} is kept$")

    def clear(self):
        """Says that nothing has been read."""
        self.press("esc")
        self.type("c")
        self.sees_row(NOTE, r"^  Forget what has been read\?")
        self.press("ret")
        self.sees_row(NOTE, r"^  what has been read is cleared$")

    def back(self, world, moment):
        """Puts a world back to a moment."""
        who = "" if world == 0 else f"world {world}: "
        line = self.choose("Steps", rf"^{who}\S+ .*\bmoment {moment} ")
        lines = lambda rows: int(re.search(r"line \d+ of (\d+)", rows[2])[1])
        before = lines(self.pc.screen.lines())
        self.type("b")
        self.sees_row(NOTE, rf"^  World {world} back to moment {moment}\?")
        self.press("ret")

        def problem(rows):
            # A step that this breaks off stands above the new line.
            new = any(re.search(rf"^. {who}- +moment {moment} +by the owner\b", rows[row]) for row in LIST[:2])
            return None if new and lines(rows) > before else f"Steps must say that the owner put world {world} back to moment {moment}, but it shows {self.lines_of(rows)[:3]}"
        self.sees(problem)
        return line
