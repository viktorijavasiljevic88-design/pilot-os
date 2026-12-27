"""T22 "small and free": our own code stays small, and nothing in it is bound by somebody else's licence.

No PC is switched on here. The test makes copies of the project, as git would
give them to anybody, changes one thing in each copy, and lets the tools of
the copy look at it. These fakes take the place of the broken builds.

    1  The project as it is: tools/lines.py and tools/licences.py accept it, and
       a ship build works.
    2  tools/lines.py: each part may have as many lines as the contract says.
       With one more it is refused. So is every way to hide a line from it.
    3  tools/licences.py refuses a library under the GPL, also if another
       library brings it, and a library that the contract does not name.
    4  tools/licences.py refuses a file of a seed folder that seed/LICENCES does
       not name, and a program under the GPL without its source.
    5  tools/build.py --ship refuses a broken build, also if a Cargo.toml
       switches it on.
"""

import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from harness.testing import Failed, NotTested

NAME = "T22"
TITLE = "small and free"
BUILD = "first-light"       # it is built here, in a copy
BROKEN = {}

CHECKS = {
    1: "the project is accepted, and a ship build works",
    2: "one line more than a part may have is refused, and so is hiding it",
    3: "a library under the GPL and one that nobody has named are refused",
    4: "a seed file without a licence, and one without its source, are refused",
    5: "a ship build with a test feature is refused",
}

ROOT = Path(__file__).resolve().parents[2]
PARTS = {"boot": "boot", "kernel": "kernel", "history with histfmt": "crates/histfmt", "door": "floor/door", "screen": "floor/screen",
         "sender": "floor/sender", "abi with checks, rt and seal": "crates/abi", "net": "floor/net", "port": "floor/port"}


def tool(folder, name, *arguments):
    """Runs a tool of a copy: (exit code, what it says)."""
    done = subprocess.run([sys.executable, f"tools/{name}.py", *arguments], cwd=folder, stdin=subprocess.DEVNULL, capture_output=True, text=True)
    return done.returncode, done.stdout + done.stderr


def accepted(folder, name, *arguments):
    code, text = tool(folder, name, *arguments)
    if code != 0:
        raise Failed(f"{name}.py {' '.join(arguments)} must accept this, but it ends with {code}: {text[-500:]}")
    return text


def refused(folder, why, name, *arguments):
    """The tool must say no, and for this reason."""
    code, text = tool(folder, name, *arguments)
    if code != 1 or not re.search(rf"refuse.*{why}", text):
        raise Failed(f"{name}.py {' '.join(arguments)} must refuse this because of {why!r}, but it ends with {code}: {text[-500:]}")


class Copies:
    """Copies of the project: what git has, and what it would take."""

    def __init__(self, folder):
        self.folder, self.count = Path(folder), 0
        listed = subprocess.run(["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"], cwd=ROOT, capture_output=True, text=True)
        if listed.returncode != 0:
            raise NotTested(f"git cannot list the files of the project: {listed.stderr.strip()}")
        self.first = self.folder / "first"
        for name in filter(None, listed.stdout.split("\0")):
            if (ROOT / name).is_file():
                (self.first / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(ROOT / name, self.first / name)

    def new(self, *changes):
        """A fresh copy with some changes: (file, old text, new text). Without an old text the new one goes to the end of the file."""
        self.count += 1
        copy = self.folder / str(self.count)
        shutil.copytree(self.first, copy)
        for name, old, new in changes:
            file = copy / name
            text = file.read_text() if file.exists() else ""
            if old and text.count(old) != 1:
                raise NotTested(f"{name} must have this once: {old!r}")
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text(text.replace(old, new) if old else text + new)
        return copy


def small(t, copies):
    """Check 2."""
    table = accepted(copies.first, "lines")
    for part, folder in PARTS.items():
        free = int(re.search(rf"^{re.escape(part)} .* ([\d,]+)$", table, re.M)[1].replace(",", ""))
        files = sorted((copies.first / folder / "src").rglob("*.rs"))
        file = str(next(file for file in files if "cfg(test)" not in file.read_text()).relative_to(copies.first))
        copy = copies.new((file, None, "const A: u8 = 0;\n\n// This is no line.\n" * free))
        accepted(copy, "lines")
        refused(copies.new((file, None, "const A: u8 = 0;\n" * (free + 1))), f"{part} has .* 1 more", "lines")
        # A build script belongs to its part.
        refused(copies.new((file, None, "const A: u8 = 0;\n" * free), (f"{folder}/build.rs", None, "fn main() {}\n")), f"{part} has .* 1 more", "lines")
    tests = "\n#[cfg(test)]\nmod more {\n    const A: u8 = 0;\n}\n"
    file = "crates/checks/src/lib.rs"
    accepted(copies.new((file, None, tests * 1)), "lines")
    for what, changes in {
        "end of the file": [(file, None, tests + "const HIDDEN: u8 = 0;\n")],
        "only a module of tests": [(file, None, "#[cfg(test)]\nconst HIDDEN: u8 = 0;\n")],
        "a block comment": [(file, None, "/* a */ const HIDDEN: u8 = 0;\n")],
        "include!": [(file, None, 'include!("../hidden.txt");\n')],
        "not Rust": [("kernel/src/hidden.s", None, "nop\n")],
        "belong to no part": [("floor/hidden/Cargo.toml", None, "[package]\n")],
        "add up": [("docs/first-version.md", "test): boot 700,", "test): boot 701,")],
    }.items():
        refused(copies.new(*changes), what, "lines")
    t.say(f"{len(PARTS)} parts, each at its limit and one line over it; 7 ways around the count")


def free(t, copies):
    """Check 3."""
    row = "| libc | 0.2.192 |"
    manifest = "floor/port/Cargo.toml"

    def library(name, licence, needs=""):
        text = f'[package]\nname = "{name}"\nversion = "1.0.0"\nedition = "2024"\nlicense = "{licence}"\n[dependencies]\n{needs}\n'
        return [(f"fake/{name}/Cargo.toml", None, text), (f"fake/{name}/src/lib.rs", None, "#![no_std]\n")]

    def uses(name):
        return (manifest, "[dependencies]\n", f'[dependencies]\n{name} = {{ path = "../../fake/{name}" }}\n')

    named = ("docs/first-version.md", row, f"| thing | 1.0.0 | MIT | port |\n{row}")
    accepted(copies.new(*library("thing", "MIT OR GPL-3.0-only"), uses("thing"), named), "licences")
    for licence in ("GPL-3.0-only", "MIT AND GPL-2.0-or-later", "LGPL-2.1", "MIT WITH something", "MPL-2.0", "Business Source"):
        refused(copies.new(*library("thing", licence), uses("thing"), named), f"thing 1.0.0 in port stands under {licence}", "licences")
    brings = 'other = { path = "../other" }'
    refused(copies.new(*library("other", "GPL-3.0-only"), *library("thing", "MIT", brings), uses("thing"), named),
            "other 1.0.0 in port stands under GPL-3.0-only", "licences")
    refused(copies.new(*library("thing", "MIT"), uses("thing")), "port uses thing 1.0.0, which is not in the table", "licences")
    t.say("six licences, one of them of a library that another one brings, and a library without a row in 14.4")


def seeds(t, copies):
    """Check 4."""
    accepted(copies.new(("seed/busybox/bin/busybox", None, "")), "licences")
    refused(copies.new(("seed/busybox/bin/extra/thing", None, "")), "does not name busybox/bin/extra/thing", "licences")
    entry = "busybox/tool | somebody | GPL-2.0-only | "
    accepted(copies.new(("seed/LICENCES", None, entry + "its source\n"), ("seed/busybox/tool", None, "")), "licences")
    refused(copies.new(("seed/LICENCES", None, entry + "-\n"), ("seed/busybox/tool", None, "")), "no source is named", "licences")


def shipped(t, copies):
    """Check 5."""
    refused(copies.first, "the test feature bad_hold", "build", "test", "--ship", "--bad", "bad_hold")
    for manifest, feature in (("floor/door/Cargo.toml", "bad_hold"), ("kernel/Cargo.toml", "bad_tick"), ("world/worldsys/Cargo.toml", "bad_wx")):
        copy = copies.new((manifest, "[features]\n", f'[features]\ndefault = ["{feature}"]\n'))
        refused(copy, f"{Path(manifest).parent.name}/{feature}", "build", "first-light", "--ship")
    named = copies.new(("floor/door/Cargo.toml", "checks = { workspace = true }", 'checks = { workspace = true, features = ["bad_like"] }'))
    refused(named, "checks/bad_like", "build", "first-light", "--ship")


def run(t):
    with tempfile.TemporaryDirectory(prefix="t22-", dir=ROOT / "out") as folder:
        with t.check(1, CHECKS[1]):
            for name in ("lines", "licences"):
                t.say(accepted(ROOT, name).splitlines()[-1])
            copies = Copies(folder)
            t.say(re.search("build.py: built .*", accepted(copies.new(), "build", "first-light", "--ship"))[0])
        with t.check(2, CHECKS[2]):
            small(t, copies)
        with t.check(3, CHECKS[3]):
            free(t, copies)
        with t.check(4, CHECKS[4]):
            seeds(t, copies)
        with t.check(5, CHECKS[5]):
            shipped(t, copies)
