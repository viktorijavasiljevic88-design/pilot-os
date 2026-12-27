"""Runs tools/floorsim, the simulation of a disk that loses writes (contract, section 15.5).

QEMU keeps every write that it has taken, also when it is killed. What a real
disk loses with the power only the simulation can show. It is the one thing
that a test builds: cargo makes it in a folder of its own, and for a broken
build without the same protection.
"""

import importlib.util
import re
import subprocess

from . import ROOT
from .testing import Failed

_spec = importlib.util.spec_from_file_location("floorsim_broken", ROOT / "tools" / "floorsim" / "broken.py")
_broken = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_broken)


def finds_nothing(t, command, runs, seed):
    """Runs `floorsim COMMAND`. Fails if it finds a fault. Gives what it has counted, as text."""
    program = _broken.build(t.broken if t.broken in _broken.features() else None)
    done = subprocess.run([program, command, "--runs", str(runs), "--seed", str(seed)], capture_output=True, text=True, timeout=900)
    lines = done.stdout.splitlines()
    if done.returncode != 0 or not any(re.match(rf"{runs} runs from seed {seed}: 0 with a fault", line) for line in lines):
        found = [line.strip() for line in lines if line.startswith(("FAULT", "  again", "  at check"))]
        raise Failed(f"floorsim {command} --runs {runs} --seed {seed} finds: {' / '.join(found[:6]) or done.stdout[-300:] + done.stderr[-300:]}")
    t.say("floorsim: " + "; ".join(line.strip().rstrip(",;") for line in lines))
    return done.stdout
