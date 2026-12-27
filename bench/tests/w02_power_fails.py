"""W02 "the power fails": what a world did is still there after the next start.

The image is the one of W01, and so is the agent. The harness cuts the power:
it kills QEMU. One numbered check for each point:

    1  The agent writes a file twice, starts a loop that counts as a job, and
       then a command that takes long. While it runs, history saves the world
       by its own timer (every 10 s). Then the power fails.
    2  The second start with the same disk: STOPPED and "start 2" on the strip,
       a record code that is further on than the last one that the agent saw,
       and no warning. For 3 s not one byte of world memory changes.
    3  After G the first `run` is not done: it says that the PC was started
       again and which jobs still run. `steps` has every line of before in the
       same order, then the start, then the command that ran when the power
       failed. The file is there, and the job counts on, every number once.
    4  back to a moment from before the power failed.
    5  The power fails again, and somebody puts in the copy of the disk from
       before the second start. The strip says that this disk is older than
       this PC expects. The world of that disk runs.

The last check of each of W01 to W04 ends with tools/check.py: it must find
nothing wrong on the disk that the run leaves behind.

The broken build bad_starts does not compare the count of starts on the disk
with the one of the PC. It must fail at check 5.

It needs the package mcp, like W01. The test builds nothing. Build first:
python3 tools/build.py agent-slice.
"""

import re
import time

import t00_first_light as t00
from harness.machine import copy_sparse
from harness.testing import Failed, show_path
from w01_agent_port import CONNECT, Agent, find_client, must_be_four_lines, output

NAME = "W02"
TITLE = "the power fails"
BUILD = "agent-slice"
BROKEN = {"bad_starts": 5}

CHECKS = {
    1: "an agent works, and the power fails in the middle of a command",
    2: "the second start: STOPPED, start 2, no warning, and the world stands still",
    3: "after G the agent hears of the start; every step, the file and the job are there, and the job counts on",
    4: "back to a moment from before the power failed",
    5: "a copy of the disk from one start earlier: the strip says so, and its world runs",
}

QUIET = 3.0             # check 2: so long the world must stand still
LOADED = 10.0           # checks 2 and 5: so soon after the strip the world is loaded
UNSAVED = 13.0          # check 1: the long command runs so long; history saves every 10 s (9.3)
FILE = "/root/w02.txt"
COUNT = "i=0; while [ $i -lt 100000 ]; do i=$((i+1)); echo $i; sleep 0.1; done"
LONG = "sleep 500; echo slept"
WARNING = "THIS DISK IS OLDER THAN THIS PC EXPECTS"


def connect(t, pc, x, python, starts):
    """Presses G and connects an MCP client."""
    pc.press("g")
    pc.wait_screen(lambda s: t00.strip_problem(s, x, "RUNNING", starts), x.GO_LIMIT)
    agent = Agent(pc, python)
    if not (got := agent.answer(CONNECT, "initialize")).get("connected"):
        agent.kill()
        raise Failed(f"the MCP client could not connect: {got}")
    return agent


def numbers(text, job):
    """What a counting job has written: 1, 2, 3 and so on. Gives the last one."""
    seen = [int(number) for number in output(text)[1].split()]
    if seen != list(range(1, len(seen) + 1)):
        raise Failed(f"job {job} lost or repeated a number: {seen[:20]} ... {seen[-20:]}")
    return len(seen)


def works(t, pc, agent):
    """Check 1. Gives what the agent knows when the power fails."""
    _, first = agent.good("write", path=FILE, text="one\n")
    _, second = agent.good("write", path=FILE, text="two\n")
    text, _ = agent.good("run", cmd=COUNT, seconds=1)
    if not (found := re.match(r"still running after \d+\.\d s as job (\d+), ", text)):
        raise Failed(f"a command that is not done in 1 s must go on as a job, but it gave {text!r}")
    job = int(found.group(1))
    text, _ = agent.good("job", job=job, seconds=1)
    counted = numbers(text, job)
    steps = agent.good("steps", count=50)[0].split("\n")
    agent.start("run", cmd=LONG, seconds=600)
    pc.sleep(UNSAVED)
    agent.kill()
    pc.power_cut()
    t.say(f"moments {first} and {second} hold two states of {FILE}; job {job} had counted to {counted}; the power failed during {LONG!r}")
    return {"first": first, "steps": steps, "job": job, "counted": counted, "long": job + 2, "code": agent.code}


def shows(pc, row, first, last, pattern, what):
    """Waits until a field of the strip shows a text. History has to read the world and the record first."""
    def problem(screen):
        text = screen.text(row, first, last).rstrip()
        return None if re.fullmatch(pattern, text) else f"{what}, but it shows {text!r}"

    screen, _ = pc.wait_screen(problem, LOADED)
    return screen, screen.text(row, first, last).rstrip()


def starts_again(t, pc, x, known):
    """Check 2."""
    t00.start(t, pc, x, starts=2)
    screen, strip = shows(pc, 0, 30, 78, r"world 0 running step \d+ moment \d+ saved \d+ s ago",
                          "the strip must show world 0 with its step, its moment and its age")
    warning = screen.text(1, 80, 127).rstrip()
    if warning != "F12 stops everything":
        raise Failed(f"after a power cut the strip must show no warning, but it shows {warning!r}")
    code = screen.text(1, 0, 31).rstrip()
    if not (found := re.fullmatch(r"record (\d+)-[0-9a-f]{16}", code)) or int(found.group(1)) <= int(known["code"].split("-")[0]):
        raise Failed(f"the strip must show a record code that is further on than {known['code']}, but it shows {code!r}")
    at, length = pc.mem_lines()["world 0"]
    began, before = time.monotonic(), pc.memory(at, length)
    pc.sleep(max(0.0, began + QUIET - time.monotonic()))
    if before != pc.memory(at, length):
        raise Failed("the memory of world 0 changed although nobody has pressed G")
    t.say(f"no warning; {strip!r}; {code!r}; not one byte of its {length >> 20} MB changed in {QUIET:g} s")
    return screen


def hears_of_the_start(agent, jobs):
    """The first `run` after a start is not done, and says why (10.7)."""
    text, error, _ = agent.call("run", cmd=f"cat {FILE}")
    must_be_four_lines(text)
    if not error or "Pilot OS was started again" not in text or "this call was not done" not in text:
        raise Failed(f"the first run after a start must say that the PC was started again, but it gave {text!r}")
    if f"Still running here: job {jobs}." not in text:
        raise Failed(f"the first run after a start must say that job {jobs} still runs, but it gave {text!r}")


def is_all_there(t, agent, known):
    """Check 3."""
    job, long = known["job"], known["long"]
    hears_of_the_start(agent, f"{job}, {long}")
    text, _ = agent.good("run", cmd=f"cat {FILE}")
    if output(text)[1].split() != ["two"]:
        raise Failed(f"{FILE} must hold what was written last before the power failed, but it gave {text!r}")
    steps = agent.good("steps", count=50)[0].split("\n")
    old, new = steps[:len(known["steps"])], steps[len(known["steps"]):]
    if old != known["steps"]:
        raise Failed(f"the steps from before the start must be the same, but they were {known['steps']} and are {old}")
    wanted = [r"- +moment \d+ +start", rf"step {long} +- +runs on +not known: .*", rf"step {long + 1} +moment \d+ +exit 0 +run cat {FILE}"]
    if len(new) != len(wanted) or not all(re.fullmatch(want, line.rstrip()) for want, line in zip(wanted, new)):
        raise Failed(f"behind the old steps there must be the start, step {long} and step {long + 1}, but there is {new}")
    counts = [numbers(agent.good("job", job=job, seconds=1)[0], job) for _ in range(2)]
    if not known["counted"] <= counts[0] < counts[1]:
        raise Failed(f"job {job} had counted to {known['counted']} before the power failed, and now it stands at {counts}")
    t.say(f"all {len(old)} lines of steps are there; job {job} counts on, every number once: {counts[0]}, {counts[1]}; step {long} runs on as a job")


def goes_back(t, agent, known):
    """Check 4."""
    text, now = agent.good("back", to=known["first"], note="W02")
    if now != known["first"] or "No job runs here." not in text:
        raise Failed(f"back to moment {known['first']} must say that no job runs there, but it gave {text!r}")
    text, _ = agent.good("run", cmd=f"cat {FILE}")
    if output(text)[1].split() != ["one"]:
        raise Failed(f"at moment {known['first']} {FILE} must hold its first text, but it gave {text!r}")
    t.say(f"moment {known['first']}, from before the power failed: {FILE} holds its first text again, and no job runs")


def older_disk(t, pc, x, python, copy, known):
    """Check 5."""
    pc.power_cut()
    copy_sparse(copy, pc.run / "disk.img")
    t00.start(t, pc, x, starts=3)

    screen, _ = shows(pc, 1, 80, 127, WARNING, f"the warning field must show {WARNING!r}")
    agent = connect(t, pc, x, python, 3)
    hears_of_the_start(agent, f"{known['job']}, {known['long']}")
    text, _ = agent.good("run", cmd=f"cat {FILE}")
    if output(text)[1].split() != ["two"]:
        raise Failed(f"on the older disk {FILE} must hold its second text, but it gave {text!r}")
    t.say(f"the strip shows {WARNING!r}, and the world of the older disk runs")
    return agent, screen


def run(t):
    x = t00.TABLE
    pc = t.machine()
    agent = None
    try:
        with t.check(1, CHECKS[1]):
            for name in ("disk.img", "vars.fd"):
                if not (t.image / name).is_file():
                    raise Failed(f"{show_path(t.image / name)} is missing. Build it first: python3 tools/build.py {BUILD}")
            python, _ = find_client()
            t00.start(t, pc, x, starts=1)
            agent = connect(t, pc, x, python, 1)
            known = works(t, pc, agent)
        copy = pc.run / "disk-of-start-1.img"
        copy_sparse(pc.run / "disk.img", copy)
        with t.check(2, CHECKS[2]):
            t.shot(starts_again(t, pc, x, known), "2-stopped")
        with t.check(3, CHECKS[3]):
            agent = connect(t, pc, x, python, 2)
            is_all_there(t, agent, known)
            t.shot(pc.screenshot(), "3-steps")
        with t.check(4, CHECKS[4]):
            goes_back(t, agent, known)
            agent.close()
        with t.check(5, CHECKS[5]):
            agent, screen = older_disk(t, pc, x, python, copy, known)
            t.shot(screen, "5-older-disk")
            agent.close()
            t.disk_is_right(pc)
    finally:
        if agent is not None:
            agent.kill()
