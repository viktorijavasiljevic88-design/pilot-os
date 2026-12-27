"""W04 "git and Python work": bash, git, Python and the usual commands, unchanged, in world 0.

The image out/dev-slice/ is the one of W03 with these programs in its
world: what an agent such as Claude Code uses every day. One numbered check
for each point:

    1  Five long scripts print what they print on Linux, byte for byte: one
       each for bash, git and Python, one for curl, jq and make, and one for
       the usual commands, such as ls, grep, ps and tar (world/tests/dev/*.sh).
       world/tests/process.py --dev keeps what Linux gives next to them.
    2  One script makes 60 commits, one after the other, and a Python program
       writes 300 rows into a database, one transaction for each. In the
       middle of it the power fails. After the next start and G both go on by
       themselves and end well: every commit and every row is there once,
       `git fsck` finds nothing, and the database says that it is whole.
    3  back to the moment before both: the project has its first commit only,
       and there is no database.

The broken build bad_wx (memory that is writable and runnable at once is
refused) is no use here: Python and git do not need such memory. bad_cow, a
world kernel in which parent and child write into each other's memory after a
fork, must fail at check 1.

It needs the package mcp, like W01. The test builds nothing. Build first:
python3 tools/build.py dev-slice.
"""

import re
import time

import t00_first_light as t00
from harness import ROOT
from harness.testing import Failed, show_path
from w01_agent_port import find_client, output
from w03_node_works import connect, good_run, job_of

NAME = "W04"
TITLE = "git and Python work"
BUILD = "dev-slice"
BROKEN = {"bad_cow": 1}

CHECKS = {
    1: "long scripts for bash, git, Python and the usual commands print what they print on Linux, byte for byte",
    2: "the power fails during 60 commits and 300 rows; after the next start both go on, and nothing is lost or twice",
    3: "back to the moment before: one commit, and no database",
}

MEMORY_MB = 2048
SCRIPTS = "world/tests/dev"
LIMIT = 200             # seconds for one script; the longest takes about 40 s here
COMMITS, ROWS = 60, 300
RUNS = 5.0              # check 2: so long both run before the power fails. The naps make them last that long on a fast processor, too

COMMIT = f"""
cd /root/project
for n in {{1..{COMMITS}}}; do
  echo "line $n" >> log.txt; git add log.txt; git commit -qm "commit $n"; echo $n; sleep 0.15
done
echo end
"""
WRITE_ROWS = f"""
import sqlite3, time
db = sqlite3.connect("/root/rows.db")
db.execute("create table rows (n integer primary key, text text)")
for n in range(1, {ROWS + 1}):
    db.execute("insert into rows values (?, ?)", (n, f"row {{n}}"))
    db.commit()
    print(n, flush=True)
    time.sleep(0.05)
print("end")
"""
FIRST_COMMIT = """git config --global user.name Agent; git config --global user.email agent@example.com
git init -q -b main /root/project; cd /root/project; echo start > log.txt; git add .; git commit -qm first
"""
LOOK_AT_ROWS = """python3 -c 'import sqlite3
db = sqlite3.connect("/root/rows.db")
print(*db.execute("pragma integrity_check").fetchone(), *db.execute("select count(*), min(n), max(n) from rows").fetchone())'"""


def as_on_linux(t, agent):
    """Check 1."""
    versions, _, _ = good_run(agent, "echo bash ${BASH_VERSION%%(*}; git --version; python3 --version")
    t.say("inside: " + ", ".join(versions.split("\n")).strip(", "))
    for script in sorted((ROOT / SCRIPTS).glob("*.sh")):
        # The last line of the answer holds the moment, so the end of the output's last line is not seen.
        wanted = script.with_suffix(".txt").read_text().removesuffix("\n")
        agent.good("write", path=f"/root/t/{script.stem}", text=script.read_text())
        text, _ = agent.good("run", LIMIT + 10.0, cmd=f"bash /root/t/{script.stem}", seconds=LIMIT)
        head, got = output(text)
        if not (found := re.match(r"exit 0, (\d+\.\d) s, ", head)):
            raise Failed(f"{script.name} must end with exit code 0, but it gave {text[-1500:]!r}")
        if got != wanted:
            at = next((i for i, (a, b) in enumerate(zip(got, wanted)) if a != b), min(len(got), len(wanted)))
            raise Failed(f"{script.name} must print what it prints on Linux. At byte {at} Linux has {wanted[at:at + 120]!r}, this world has {got[at:at + 120]!r}")
        t.say(f"{script.name}: the same {len(wanted):,} bytes as on Linux, after {found.group(1)} s")


def ends_well(agent, job, count):
    text, _ = agent.good("job", LIMIT + 10.0, job=job, seconds=LIMIT)
    head, rest = output(text)
    if not head.startswith(f"job {job}: exit 0, ") or rest.split() != [str(n) for n in range(1, count + 1)] + ["end"]:
        raise Failed(f"job {job} must end with exit 0 and every number from 1 to {count} once, but it gave {head!r} and {rest[-300:]!r}")


def goes_on(t, pc, x, agent, python):
    """Check 2. Gives the new client, and the moment before both programs."""
    _, _, before = good_run(agent, FIRST_COMMIT)
    agent.good("write", path="/root/commit.sh", text=COMMIT)
    agent.good("write", path="/root/rows.py", text=WRITE_ROWS)
    commits, first = job_of(agent, "bash /root/commit.sh")
    rows, second = job_of(agent, "python3 /root/rows.py")
    pc.sleep(RUNS)
    agent.kill()
    pc.power_cut()
    agent = connect(t, pc, x, python, 2)
    text, error, _ = agent.call("run", cmd="true")
    if not error or f"Still running here: job {commits}, {rows}." not in text:
        raise Failed(f"after the start the agent must hear that jobs {commits} and {rows} still run, but it got {text!r}")
    began = time.monotonic()
    ends_well(agent, commits, COMMITS)
    ends_well(agent, rows, ROWS)
    took = time.monotonic() - began
    subjects, _, _ = good_run(agent, "cd /root/project && git fsck --full 2>&1 && git status --short && git log --reverse --format=%s")
    if subjects.strip().split("\n") != ["first"] + [f"commit {n}" for n in range(1, COMMITS + 1)]:
        raise Failed(f"git fsck must find nothing, and every commit must be there once, but git says {subjects!r}")
    table, _, _ = good_run(agent, LOOK_AT_ROWS)
    if table.strip() != f"ok {ROWS} 1 {ROWS}":
        raise Failed(f"the database must be whole and hold {ROWS} rows, but it says {table!r}")
    t.say(f"when the second step was saved, there were {len(first.split())} commits and {len(second.split())} rows; the power failed {RUNS:g} s later")
    t.say(f"both went on by themselves and ended {took:.0f} s after the start: {COMMITS} commits and {ROWS} rows, each once; git fsck and the database find nothing wrong")
    return agent, before


def goes_back(t, agent, before):
    """Check 3."""
    agent.good("back", to=before, note="W04")
    text, _, _ = good_run(agent, "cd /root/project; git log --format=%s; git status --short; cat log.txt; ls /root/rows.db 2>/dev/null; true")
    if text.split() != ["first", "start"]:
        raise Failed(f"at moment {before} the project must have one commit, and there must be no database, but there is {text!r}")
    t.say(f"moment {before}: one commit, a clean work tree and no database")


def run(t):
    x = t00.TABLE
    pc = t.machine(memory_mb=MEMORY_MB)
    agent = None
    try:
        with t.check(1, CHECKS[1]):
            for name in ("disk.img", "vars.fd"):
                if not (t.image / name).is_file():
                    raise Failed(f"{show_path(t.image / name)} is missing. Build it first: python3 tools/build.py {BUILD}")
            python, _ = find_client()
            agent = connect(t, pc, x, python, 1)
            as_on_linux(t, agent)
        with t.check(2, CHECKS[2]):
            agent, before = goes_on(t, pc, x, agent, python)
        with t.check(3, CHECKS[3]):
            goes_back(t, agent, before)
            t.shot(pc.screenshot(), "3-steps")
            agent.close()
            t.disk_is_right(pc)
    finally:
        if agent is not None:
            agent.kill()
