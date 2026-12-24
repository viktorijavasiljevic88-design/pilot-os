"""Reading the screen: from a screenshot to exact text.

The screen of Pilot OS is 128 x 48 characters of 8 x 16 points at the top left
(contract, section 13.1). The screen program draws them with the glyphs of
bench/font8x16.bin. This module compares every 8 x 16 block of a screenshot
with the same glyphs, so the text it gives is exact, not guessed.

A block with one colour is a space. A block with two colours is a character if
the points of the second colour are exactly a glyph; that colour is the ink,
and the colour of the top left point is the paper. Every other block reads as
"?": more than two colours, or points that are no glyph.
"""

import re
from collections import namedtuple
from pathlib import Path

from PIL import Image

COLUMNS, ROWS = 128, 48
GLYPH_W, GLYPH_H = 8, 16
WIDTH, HEIGHT = COLUMNS * GLYPH_W, ROWS * GLYPH_H      # 1024 x 768

FONT_FILE = Path(__file__).resolve().parent.parent / "font8x16.bin"
FIRST, GLYPHS = 0x20, 95                               # the characters 0x20 to 0x7E

# What one block of the screen shows. `char` is one character, or "?" when no
# glyph fits. `ink` is the colour of its points and `paper` the colour behind
# them, each as (red, green, blue). A space has no points, so its ink is None.
# A block with more than two colours has neither.
Cell = namedtuple("Cell", "char ink paper")

NO_GLYPH = "?"


def load_font(path=FONT_FILE):
    """The glyphs of the font file: 95 entries of 16 bytes, one byte per row, bit 7 leftmost."""
    data = Path(path).read_bytes()
    if len(data) != GLYPHS * GLYPH_H:
        raise ValueError(f"{path} has {len(data)} bytes, not {GLYPHS * GLYPH_H}: it is not the font of 95 glyphs")
    glyphs = [data[i * GLYPH_H:(i + 1) * GLYPH_H] for i in range(GLYPHS)]
    return glyphs


def _glyph_table(glyphs):
    """From the 16 row bytes of a glyph to its character.

    The reader takes the top left point of a block for its paper. That is
    only right if no glyph has a point there. It also needs every glyph to be
    different from every other, and the space to be empty (so that no other
    glyph is). All three are checked here, once, so a font that breaks them
    is refused and not misread.
    """
    table = {}
    for number, rows in enumerate(glyphs):
        char = chr(FIRST + number)
        if rows in table:
            raise ValueError(f"the font has two equal glyphs: {table[rows]!r} and {char!r}")
        if rows[0] & 0x80:
            raise ValueError(f"the glyph of {char!r} has a point at its top left, which the reader takes for the background")
        if char == " " and any(rows):
            raise ValueError("the glyph of the space has points")
        table[rows] = char
    return table


FONT = load_font()
_GLYPH_OF = _glyph_table(FONT)
_EMPTY = bytes(GLYPH_H)

# Every block that was read once, by its raw bytes. A screen holds few
# different blocks, so most blocks of a screenshot are found here at once.
_SEEN = {}


def _read_block(block):
    """One block of 8 x 16 points, given as 384 bytes (red, green, blue per point), as a Cell."""
    first = block[0:3]              # the paper: no glyph has a point at the top left
    second = None                   # the ink
    rows = bytearray(GLYPH_H)       # the points that have the second colour
    for y in range(GLYPH_H):
        bits = 0
        for x in range(GLYPH_W):
            at = (y * GLYPH_W + x) * 3
            colour = block[at:at + 3]
            if colour == first:
                continue
            if second is None:
                second = colour
            elif colour != second:
                return Cell(NO_GLYPH, None, None)          # a third colour
            bits |= 0x80 >> x
        rows[y] = bits
    if second is None:
        return Cell(" ", None, tuple(first))
    char = _GLYPH_OF.get(bytes(rows))
    if char is None:
        return Cell(NO_GLYPH, None, None)                  # two colours, but no glyph
    return Cell(char, tuple(second), tuple(first))


class Screen:
    """One screenshot, and the text on it.

    `width` and `height` are those of the picture. Only the top left 1024 x 768
    points are read as text. A picture that is smaller has no text at all:
    `grid` is then empty and `problem` says why.
    """

    def __init__(self, width, height, rgb):
        if len(rgb) != width * height * 3:
            raise ValueError(f"a picture of {width} x {height} needs {width * height * 3} bytes, got {len(rgb)}")
        self.width, self.height, self.rgb = width, height, bytes(rgb)
        self.problem = None
        self.grid = []
        if width < WIDTH or height < HEIGHT:
            self.problem = f"the picture is {width} x {height}, smaller than the {WIDTH} x {HEIGHT} of the screen"
            return
        if (width, height) != (WIDTH, HEIGHT):
            self.problem = f"the picture is {width} x {height}, not {WIDTH} x {HEIGHT}"
        line = width * 3
        for row in range(ROWS):
            top = row * GLYPH_H * line
            lines = [self.rgb[top + y * line: top + y * line + WIDTH * 3] for y in range(GLYPH_H)]
            cells = []
            for column in range(COLUMNS):
                left = column * GLYPH_W * 3
                block = b"".join([one[left:left + GLYPH_W * 3] for one in lines])
                cell = _SEEN.get(block)
                if cell is None:
                    cell = _read_block(block)
                    if len(_SEEN) < 100_000:
                        _SEEN[block] = cell
                cells.append(cell)
            self.grid.append(cells)

    # --- making one -------------------------------------------------------

    @classmethod
    def from_ppm(cls, data):
        """From the bytes of a binary PPM file, which is what QEMU's screendump writes."""
        found = re.match(rb"P6\s+(\d+)\s+(\d+)\s+(\d+)\s", data)
        if not found or int(found.group(3)) != 255:
            raise ValueError("not a PPM picture with 8 bits per colour")
        width, height = int(found.group(1)), int(found.group(2))
        body = data[found.end():]
        if len(body) < width * height * 3:
            raise ValueError(f"the PPM picture is cut off: {len(body)} of {width * height * 3} bytes")
        return cls(width, height, body[:width * height * 3])

    @classmethod
    def from_file(cls, path):
        """From any picture file that Pillow can open (PNG, PPM)."""
        with Image.open(path) as picture:
            picture = picture.convert("RGB")
            return cls(picture.width, picture.height, picture.tobytes())

    def save_png(self, path):
        """Writes the whole picture as a PNG file. Returns the path."""
        path = Path(path)
        path.parent.mkdir(parents=True, exist_ok=True)
        Image.frombytes("RGB", (self.width, self.height), self.rgb).save(path, format="PNG")
        return path

    # --- reading it -------------------------------------------------------

    def cells(self, row, first=0, last=COLUMNS - 1):
        """The cells of one row, from column `first` to column `last`, both included."""
        if not self.grid:
            return []
        return self.grid[row][first:last + 1]

    def text(self, row, first=0, last=COLUMNS - 1):
        """The characters of one row, from column `first` to column `last`, both included."""
        return "".join(cell.char for cell in self.cells(row, first, last))

    def lines(self):
        """All 48 rows as text, without the spaces at their right end."""
        return [self.text(row).rstrip() for row in range(len(self.grid))]

    def find(self, text):
        """Every (row, column) where `text` starts."""
        places = []
        for row in range(len(self.grid)):
            line, at = self.text(row), -1
            while (at := line.find(text, at + 1)) >= 0:
                places.append((row, at))
        return places

    def dump(self):
        """The rows that are not empty, each with its number: for people who read a failure."""
        if not self.grid:
            return f"(no text: {self.problem})"
        shown = [f"  row {row:2}: {line}" for row, line in enumerate(self.lines()) if line]
        return "\n".join(shown) if shown else "  (every row is empty)"


# ---------------------------------------------------------------------------
# Colours
# ---------------------------------------------------------------------------

# A test names a colour either exactly, as (red, green, blue), or by family.
# The contract only says "white on blue while running, white on red while
# stopped" (13.1), so a family takes every colour a person would call so.
FAMILIES = {
    "white": lambda r, g, b: min(r, g, b) >= 200,
    "black": lambda r, g, b: max(r, g, b) <= 48,
    "red": lambda r, g, b: r >= 120 and g <= r // 2 and b <= r // 2,
    "blue": lambda r, g, b: b >= 120 and r <= b // 2 and g <= b * 7 // 10,
}


def colour_is(colour, wanted):
    """Is `colour` what the test wants? `wanted` is (r, g, b) or the name of a family."""
    if colour is None:
        return False
    if isinstance(wanted, str):
        return FAMILIES[wanted](*colour)
    return tuple(colour) == tuple(wanted)


def colour_text(colour):
    return "none" if colour is None else colour if isinstance(colour, str) else "(%d, %d, %d)" % tuple(colour)


def field_text_problem(screen, row, first, last, text):
    """What is wrong with the text of one field of fixed columns. None if nothing is.

    The text must start at the first column of the field, and the rest of the
    field must be blank.
    """
    where = f"row {row}, columns {first} to {last}"
    if not screen.grid:
        return f"{where}: {screen.problem}"
    shown = screen.text(row, first, last)
    if shown.rstrip() != text:
        return f'{where} show "{shown}", not "{text}"'
    return None


def field_colour_problem(screen, row, first, last, ink, paper):
    """What is wrong with the colours of one field. None if nothing is.

    Every block of the field must have the paper colour and every character
    the ink colour: one ink and one paper for the whole field.
    """
    where = f"row {row}, columns {first} to {last}"
    if not screen.grid:
        return f"{where}: {screen.problem}"
    cells = screen.cells(row, first, last)
    papers = {cell.paper for cell in cells}
    inks = {cell.ink for cell in cells if cell.char != " "}
    if len(papers) != 1 or not colour_is(next(iter(papers)), paper):
        return f'{where}: the background is {", ".join(sorted(colour_text(c) for c in papers))}, not {colour_text(paper)}'
    if inks and (len(inks) != 1 or not colour_is(next(iter(inks)), ink)):
        return f'{where}: the letters are {", ".join(sorted(colour_text(c) for c in inks))}, not {colour_text(ink)}'
    return None


def field_problem(screen, row, first, last, text, ink, paper):
    """What is wrong with one field: first its text, then its colours. None if nothing is."""
    return field_text_problem(screen, row, first, last, text) or field_colour_problem(screen, row, first, last, ink, paper)


# ---------------------------------------------------------------------------
# Drawing, for the self-test of the reader: a picture with known text
# ---------------------------------------------------------------------------

def draw(lines, ink=(255, 255, 255), paper=(0, 0, 0), width=WIDTH, height=HEIGHT):
    """A picture with the given rows of text at the top left, as a Screen.

    `lines` is a list of texts, or of (text, ink, paper). Only the self-test
    uses this: it draws with the font and checks that the reader gives the
    same text back.
    """
    rgb = bytearray(bytes(paper) * (width * height))
    for row, line in enumerate(lines):
        text, line_ink, line_paper = (line, ink, paper) if isinstance(line, str) else line
        for column, char in enumerate(text[:COLUMNS]):
            rows = FONT[ord(char) - FIRST]
            for y in range(GLYPH_H):
                at = ((row * GLYPH_H + y) * width + column * GLYPH_W) * 3
                for x in range(GLYPH_W):
                    rgb[at + x * 3: at + x * 3 + 3] = bytes(line_ink if rows[y] & (0x80 >> x) else line_paper)
    return Screen(width, height, bytes(rgb))
