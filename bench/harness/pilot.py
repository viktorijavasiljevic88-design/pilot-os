"""The lines that the Pilot OS kernel writes on COM1.

The contract gives them in section 4 ("The kernel's lines on COM1"), and
sections 7, 7.1 and 15.8 say more about some. Every test takes them from
here, so a change of a text is one edit.
"""

import re

# The kernel's first line. After the colon: "none", or the names of the
# active broken builds (15.8), separated by one space. Text of the firmware
# or the boot program may stand before it on the same line.
FIRST_LINE = re.compile(r"Pilot OS kernel\. Broken builds: (.*)$")

# The last line before the first program runs. The kernel may say more
# behind it on the same line ("kernel ready, 964 MB of memory left").
READY = re.compile(r"^kernel ready\b")

# The kernel stopped the PC (7.1). Group 1 is the reason.
STOPS = re.compile(r"^THE PC STOPS: (.*)$")

# One piece of memory (section 4, kernel step 6): name, physical address,
# length. A name can hold a space ("sender 0").
MEM = re.compile(r"^MEM (.+) (0x[0-9a-fA-F]+) (0x[0-9a-fA-F]+)$")


def said(program, text="(.*)"):
    """The pattern of a line that one program wrote with SAY: `name: text`. `text` is a pattern of its own."""
    return re.compile(rf"^{re.escape(program)}: {text}$")


def broken_builds(first_line_match):
    """The names of the broken builds that the kernel's first line gives. Empty for "none"."""
    names = first_line_match.group(1).split()
    return [] if names == ["none"] else names
