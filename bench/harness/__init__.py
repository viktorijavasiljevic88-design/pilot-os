"""The test harness of Pilot OS (contract, section 15.3).

It starts the PC in QEMU, waits for lines on the first serial port, presses
keys, reads the screen from screenshots, and stops the PC by its process id.

| Module    | What it is                                                        |
|-----------|-------------------------------------------------------------------|
| `machine` | one PC in QEMU: its run folder, its process, its controls         |
| `qmp`     | QEMU's control socket: keys, screenshots, memory, the disk        |
| `com1`    | the lines of the first serial port, with a time limit per wait    |
| `screen`  | from a screenshot to exact text, by comparing blocks with the font |
| `pilot`   | the lines that the Pilot OS kernel writes on COM1                 |
| `testing` | tests with numbered checks; the verdict on a broken build         |
| `disk`    | reading the boot file out of a disk image; making a small image   |
| `owner`   | the person in front of the PC: views, cards, digits, typing a key   |
| `standin` | the harness's own stand-in for the PC, for its self-test          |

Python standard library and Pillow only.
"""

from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent     # the repository
BENCH = ROOT / "bench"
OUT = ROOT / "out"
SHOTS = OUT / "shots"
