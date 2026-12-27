"""W01 "an agent works": an MCP client on this computer is root in world 0.

The image out/agent-slice/ holds the kernel, the screen, world 0 with
BusyBox, history, the port, and a door that has no rules and no places yet, so
there is no way out. The agent is the official Python MCP client, through
bench/bridge.py, in a process of its own (_mcp_client.py). No AI model takes
part. One numbered check for each point:

    1  While the PC is stopped the port gives no answer for 3 s. After the key
       G, initialize works, and tools/list names exactly the seven tools.
    2  run "id -u" gives 0, a file is written and read again, every answer
       ends with its moment and the record code, and a command with exit code
       3 says so.
    3  A file that is missing gives an error of exactly four lines. By hand
       over the socket: a line that is not JSON, an unknown method, wrong
       arguments and a line of 64,001 bytes give the numbers of section 12,
       and the next request works each time. Then a new client connects.
    4  back to moment N: a file written after N is gone, one from before is
       there, and a job that was running at N goes on from there.
    5  F12 during a command that takes a few seconds: nothing comes in 4 s
       while stopped, and after G its result comes.
    6  The agent overwrites the running world kernel through /dev/world with
       zeros. The step ends with an error that says the world broke; within
       10 s the world is back at its last moment, and the next run works.
    7  The screen shows the steps, the same as the tool `steps` tells them,
       and the strip shows world 0 with its step, its moment and its age.
    8  The power fails, and at the next start an agent speaks at once, before
       the firmware of the PC does anything. Nothing comes back while the PC
       starts and stays stopped: the firmware does not use the agent's port.
       After G both requests are answered: the firmware has not taken them,
       and no byte is lost.

Broken builds: bad_mcp leaves the id out of every answer and must fail at
check 1. bad_noreturn ignores a world that broke and must fail at check 6.

It needs the package mcp 2.4.1 (contract, T18). If the Python that runs this
test does not have it, name another one: PILOT_MCP_PYTHON=/path/to/python.
Another version of the package works too, and the test says so.

The test builds nothing. Build first: python3 tools/build.py agent-slice.
"""

import json
import os
import queue
import re
import socket
import subprocess
import sys
import threading
import time
from pathlib import Path

import t00_first_light as t00
from harness.machine import die_with_parent
from harness.testing import Failed, NotTested, show_path

NAME = "W01"
TITLE = "an agent works"
BUILD = "agent-slice"
BROKEN = {"bad_mcp": 1, "bad_noreturn": 6}

CHECKS = {
    1: "stopped: the port gives no answer; after G: initialize, and exactly the seven tools",
    2: "id -u gives 0, a file is written and read, every answer ends with its moment, exit code 3 is told",
    3: "errors: four lines for a missing file; the numbers of section 12 by hand; the next request works",
    4: "back: a later file is gone, an earlier one is there, and a job that ran at that moment goes on",
    5: "F12 during a run: nothing comes while stopped, and after G the result comes",
    6: "the agent zeroes the running world kernel: the step says so, the world comes back, the next run works",
    7: "the screen shows the steps and the strip shows world 0",
    8: "an agent that speaks before the PC has started: the firmware takes and says nothing, and after G it is answered",
}

BENCH = Path(__file__).resolve().parent.parent
MCP_WANTED = "2.4.1"
TOOLS = ["status", "run", "job", "read", "write", "steps", "back"]

# Time limits, in seconds.
QUIET = 3.0             # check 1: so long nothing may come while stopped
QUIET_STOPPED = 4.0     # check 5: the same, during a command
CONNECT = 15.0          # from G to an initialized client
CALL = 30.0             # one tool; they take well under 1 s
BACK_WITHIN = 10.0      # check 6: the world is back

MOMENT = re.compile(r"\n?\[moment (\d+), record (\d+-[0-9a-f]{16})\]\Z")


def find_client():
    """A Python that has the package mcp. Returns (python, version)."""
    found = []
    for python in [os.environ.get("PILOT_MCP_PYTHON"), sys.executable, "python3"]:
        if not python:
            continue
        probe = "import importlib.metadata as m, mcp.client.client; print(m.version('mcp'))"
        try:
            done = subprocess.run([python, "-c", probe], capture_output=True, text=True, timeout=60)
        except (OSError, subprocess.TimeoutExpired):
            continue
        version = done.stdout.strip()
        if done.returncode == 0 and version == MCP_WANTED:
            return python, version
        if done.returncode == 0 and version:
            found.append((python, version))
    if not found:
        raise NotTested(f"no Python with the package mcp was found. Install it: python3 -m pip install mcp=={MCP_WANTED}, "
                        "or name a Python that has it in PILOT_MCP_PYTHON")
    return found[0]


class Agent:
    """The official MCP client in its own process, connected through bridge.py."""

    def __init__(self, pc, python):
        self.pc = pc
        where = str(pc.run / "agent0.sock")
        self.code = None                                # the record code of the newest answer
        self.log = open(pc.run / "mcp_client.log", "ab")
        self.process = subprocess.Popen([python, str(BENCH / "tests" / "_mcp_client.py"), str(BENCH / "bridge.py"), where],
                                        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.log, preexec_fn=die_with_parent)
        self.lines = queue.Queue()
        threading.Thread(target=self._read, daemon=True).start()
        self.version = self.answer(30.0, "the first line of the MCP client")["mcp"]

    def _read(self):
        for line in self.process.stdout:
            self.lines.put(json.loads(line))
        self.lines.put(None)

    def answer(self, limit, what):
        """The next answer. Fails if none comes within `limit`, or if the client or the PC has ended."""
        end = time.monotonic() + limit
        while True:
            self.pc.check()
            try:
                got = self.lines.get(timeout=max(0.0, min(0.05, end - time.monotonic())))
            except queue.Empty:
                if time.monotonic() >= end:
                    raise Failed(f"{what}: no answer within {limit:g} s") from None
                continue
            if got is None:
                log = Path(self.log.name).read_text(errors="replace").strip().splitlines()[-3:]
                raise Failed(f"{what}: the MCP client ended with code {self.process.wait()}: {' / '.join(log)}")
            return got

    def nothing(self, seconds):
        """True if no answer comes in this time."""
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            self.pc.check()
            try:
                got = self.lines.get(timeout=0.05)
            except queue.Empty:
                continue
            raise Failed(f"an answer came although the PC is stopped: {json.dumps(got)[:200]}")
        return True

    def ask(self, **what):
        self.process.stdin.write(json.dumps(what).encode() + b"\n")
        self.process.stdin.flush()

    def start(self, tool, **arguments):
        self.ask(do="call", tool=tool, arguments=arguments)

    def result(self, tool, limit=CALL):
        """The answer of a tool: (text, error, moment). Every answer ends with its moment, or has four lines."""
        got = self.answer(limit, f"the tool {tool}")
        if "text" not in got:
            raise Failed(f"the tool {tool} gave an error of the protocol: {got}")
        text, error = got["text"], got["error"]
        if error:
            must_be_four_lines(text)
            return text, True, None
        found = MOMENT.search(text)
        if not found:
            raise Failed(f"the answer of {tool} does not end with its moment: {text!r}")
        self.code = found.group(2)
        return text[:found.start()], False, int(found.group(1))

    def call(self, tool, limit=CALL, **arguments):
        self.start(tool, **arguments)
        return self.result(tool, limit)

    def good(self, tool, limit=CALL, **arguments):
        """The same, and it must not be an error: (text, moment)."""
        text, error, moment = self.call(tool, limit, **arguments)
        if error:
            raise Failed(f"{tool} {json.dumps(arguments)[:200]} gave an error: {text!r}")
        return text, moment

    def close(self):
        """The client closes its connection, as it does at the end of its session."""
        self.process.stdin.close()
        try:
            self.process.wait(10)
        except subprocess.TimeoutExpired:
            self.process.kill()
            raise Failed("the MCP client did not end within 10 s after its last request") from None
        finally:
            self.log.close()

    def kill(self):
        if self.process.poll() is None:
            self.process.kill()
            self.process.wait()


class Hand:
    """The agent port by hand: bytes over the socket, lines back."""

    def __init__(self, pc):
        self.pc = pc
        self.link = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.link.connect(str(pc.run / "agent0.sock"))
        self.rest = b""

    def ask(self, line, limit=10.0):
        """Sends one line and gives the next line that comes, as JSON."""
        self.link.settimeout(limit)
        self.link.sendall(line + b"\n")
        return self.next(limit, f"a line of {len(line)} bytes: {line[:80]!r}")

    def next(self, limit, what):
        """The next line that comes, as JSON."""
        end = time.monotonic() + limit
        while b"\n" not in self.rest:
            self.pc.check()
            try:
                self.link.settimeout(max(0.01, end - time.monotonic()))
                piece = self.link.recv(65536)
            except socket.timeout:
                raise Failed(f"no answer within {limit:g} s to {what}") from None
            if not piece:
                raise Failed("the PC closed the agent port")
            self.rest += piece
        line, self.rest = self.rest.split(b"\n", 1)
        return json.loads(line)

    def error(self, line, code):
        got = self.ask(line)
        if got.get("error", {}).get("code") != code or "result" in got:
            raise Failed(f"a line of {len(line)} bytes ({line[:60]!r}...) must give error {code}, but it gave {json.dumps(got)[:300]}")
        ping = self.ask(b'{"jsonrpc":"2.0","id":"next","method":"ping"}')
        if ping.get("id") != "next" or "result" not in ping:
            raise Failed(f"after error {code} the next request does not work: {ping}")
        return got["error"]["message"]

    def close(self):
        self.link.close()


def must_be_four_lines(text):
    lines = text.split("\n")
    if len(lines) != 4 or any(not line.startswith(start) for line, start in zip(lines, ("failed: ", "why: ", "changed: ", "next: "))):
        raise Failed(f"an error must have the four lines failed, why, changed and next (12.2), but it is {text!r}")


def output(text):
    """The first line of an answer of run or job, and the output behind it."""
    head, _, rest = text.partition("\n")
    return head, rest


# ---------------------------------------------------------------------------
# The checks
# ---------------------------------------------------------------------------

def connects(t, pc, x):
    """Check 1."""
    for name in ("disk.img", "vars.fd"):
        if not (t.image / name).is_file():
            raise Failed(f"{show_path(t.image / name)} is missing. Build it first: python3 tools/build.py {BUILD}")
    if newer := t00.newer_source(t.image / "disk.img"):
        t.note(f"{show_path(newer)} was changed after the image was built. The test runs on the image, not on the source")
    python, version = find_client()
    if version != MCP_WANTED:
        t.note(f"the package mcp is {version} here, not {MCP_WANTED}, which the contract names (T18)")
    screen = t00.start(t, pc, x, starts=1)
    agent = Agent(pc, python)
    try:
        agent.nothing(QUIET)
        pc.press("g")
        pc.wait_screen(lambda s: t00.strip_problem(s, x, "RUNNING", 1), x.GO_LIMIT)
        got = agent.answer(CONNECT, "initialize")
        if not got.get("connected"):
            raise Failed(f"the MCP client could not connect: {got}")
        if got["server"] != "pilot-os 0.1.0" or "nothing can leave this computer" not in got["instructions"].lower():
            raise Failed(f"initialize gave the server {got['server']!r} and the instructions {got['instructions'][:200]!r}")
        agent.ask(do="list")
        listed = agent.answer(CALL, "tools/list")
        if listed.get("tools") != TOOLS or listed.get("more"):
            raise Failed(f"tools/list must name exactly {TOOLS} on one page, but it gave {listed}")
    except BaseException:
        agent.kill()
        raise
    t.say(f"mcp {agent.version}: no answer for {QUIET:g} s while stopped; after G: {got['server']}, protocol {got['protocol']}, "
          f"tools {', '.join(listed['tools'])}")
    return agent, screen, python


def works(t, agent):
    """Check 2."""
    text, one = agent.good("run", cmd="id -u")
    if not re.fullmatch(r"exit 0, \d+\.\d s, 2 bytes\n0\n?", text):
        raise Failed(f'run "id -u" must give exit 0 and the output 0, but it gave {text!r}')
    wanted = "first line\nsecond line, with ü and \"quotes\"\n"
    _, two = agent.good("write", path="/root/w01.txt", text=wanted)
    text, three = agent.good("read", path="/root/w01.txt")
    head, content = output(text)
    if content != wanted.rstrip("\n") and content != wanted:
        raise Failed(f"the file was written with {wanted!r}, but read gave {text!r}")
    text, four = agent.good("run", cmd="echo out; echo err >&2; exit 3")
    head, rest = output(text)
    if not head.startswith("exit 3, ") or rest.split() != ["out", "err"]:
        raise Failed(f"a command with exit code 3 must say so and show both of its outputs, but it gave {text!r}")
    if not one < two < three < four:
        raise Failed(f"every step must have a moment of its own, but they are {one}, {two}, {three}, {four}")
    status, moment = agent.good("status")
    if moment != four or f"moment {four}, saved" not in status or "newest step 4" not in status:
        raise Failed(f"status must name moment {four} and step 4, but it gave {status!r}")
    t.say(f"id -u: 0; a file came back whole; {head!r}; moments {one}, {two}, {three}, {four}")


def errors(t, pc, agent, python):
    """Check 3. Gives the client that connected after it."""
    text, error, _ = agent.call("read", path="/root/not-there")
    if not error or "there is no such file" not in text or "changed: nothing" not in text:
        raise Failed(f"reading a missing file must be an error that says so and that nothing was changed, but it gave {text!r}")
    agent.close()                                       # the port has one connection at a time
    hand = Hand(pc)
    try:
        said = {
            -32700: hand.error(b"this is not JSON", -32700),
            -32601: hand.error(b'{"jsonrpc":"2.0","id":1,"method":"tools/destroy"}', -32601),
            -32602: hand.error(b'{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"run","arguments":{"cmd":5}}}', -32602),
            -32600: hand.error(b"x" * 64_001, -32600),
        }
        # A line of 64,000 bytes is not too long: this one is a whole request.
        line = b'{"jsonrpc":"2.0","id":3,"method":"ping","params":{"x":"%s"}}' % (b"y" * (64_000 - 58))
        if len(line) != 64_000 or hand.ask(line).get("id") != 3:
            raise Failed("a request in a line of 64,000 bytes did not work")
    finally:
        hand.close()
    again = Agent(pc, python)
    if not again.answer(CONNECT, "a second client").get("connected"):
        raise Failed("a second client could not connect after the first one had gone")
    again.good("run", cmd="true")
    t.say("four lines for a missing file; by hand: " + "; ".join(f"{code}: {text[:60]!r}" for code, text in said.items()))
    return again


def goes_back(t, agent):
    """Check 4. Gives the step of the job."""
    _, before = agent.good("write", path="/root/before.txt", text="before\n")
    count = "i=0; while [ $i -lt 100000 ]; do i=$((i+1)); echo $i; sleep 0.1; done"
    text, moment = agent.good("run", cmd=count, seconds=1)
    found = re.match(r"still running after \d+\.\d s as job (\d+), ", text)
    if not found:
        raise Failed(f"a command that is not done in 1 s must go on as a job, but it gave {text!r}")
    job = int(found.group(1))
    at_moment = len(output(text)[1].split())
    agent.good("write", path="/root/after.txt", text="after\n")
    text, _ = agent.good("job", job=job, seconds=1)
    later = len(output(text)[1].split())
    text, now = agent.good("back", to=moment, note="W01")
    if now != moment or not text.startswith(f"You are at moment {moment}") or f"Still running here: job {job}." not in text:
        raise Failed(f"back to moment {moment} must say where the world is now and that job {job} still runs, but it gave {text!r}")
    names = output(agent.good("run", cmd="ls /root")[0])[1].split()
    if "before.txt" not in names or "after.txt" in names:
        raise Failed(f"after back to moment {moment} /root holds {names}: before.txt must be there and after.txt must not")
    counts = []
    for _ in range(2):
        text, _ = agent.good("job", job=job, seconds=1)
        numbers = [int(number) for number in output(text)[1].split()]
        if numbers != list(range(1, len(numbers) + 1)):
            raise Failed(f"job {job} lost or repeated a number after the put-back: {numbers[:30]}...")
        counts.append(len(numbers))
    if not at_moment <= counts[0] < counts[1]:
        raise Failed(f"job {job} had counted to {at_moment} at moment {moment}; after going back it must go on from there, but it stood at {counts}")
    text, _ = agent.good("job", job=job, stop=True)
    if not output(text)[0].startswith(f"job {job} stop: exit 137, "):
        raise Failed(f"job {job} must end when it is stopped, but it gave {text!r}")
    t.say(f"moment {moment}: job {job} had counted to {at_moment} and went on to {later}; after back the later file is gone, "
          f"the earlier one is there, and job {job} counts on: {counts[0]}, {counts[1]}")


def stops_in_the_middle(t, pc, x, agent):
    """Check 5."""
    agent.start("run", cmd="sleep 3; echo slept", seconds=60)
    pc.sleep(1.0)
    pc.press("f12")
    screen, _ = pc.wait_screen(lambda s: t00.strip_problem(s, x, "STOPPED", 1), x.STOP_LIMIT)
    agent.nothing(QUIET_STOPPED)
    pc.press("g")
    pc.wait_screen(lambda s: t00.strip_problem(s, x, "RUNNING", 1), x.GO_LIMIT)
    text, error, moment = agent.result("run", 15.0)
    head, rest = output(text)
    if error or not head.startswith("exit 0, ") or rest.split() != ["slept"] or "The owner stopped the PC for" not in head:
        raise Failed(f"after G the result of the command must come, but it gave {text!r}")
    t.say(f"F12 during sleep 3: no answer for {QUIET_STOPPED:g} s; after G: {head!r}, moment {moment}")
    return screen


def breaks_its_world(t, agent):
    """Check 6."""
    agent.good("write", path="/root/kept.txt", text="kept\n")
    _, present = agent.good("run", cmd="echo present")
    # Page 256 of the world is the first page of the world kernel (5.3, 8.1).
    wreck = "dd if=/dev/zero of=/dev/world bs=4096 seek=256 count=128 conv=notrunc 2>&1"
    began = time.monotonic()
    text, error, _ = agent.call("run", 15.0, cmd=wreck, seconds=5)
    took = time.monotonic() - began
    if not error or "the world broke" not in text or f"at moment {present} again" not in text:
        raise Failed(f"the step that wrecked the world must end with an error that says the world broke and is at moment {present} again, "
                     f"but after {took:.1f} s it gave {text!r}")
    if took > BACK_WITHIN:
        raise Failed(f"the world was back after {took:.1f} s, not within {BACK_WITHIN:g} s")
    text, moment = agent.good("run", BACK_WITHIN, cmd="cat /root/kept.txt; echo works")
    if output(text)[1].split() != ["kept", "works"]:
        raise Failed(f"after the world came back the next run must work and find the earlier file, but it gave {text!r}")
    t.say(f"the world broke and was back at moment {present} after {took:.2f} s; the next run works and has moment {moment}")


def shows_the_steps(t, pc, agent):
    """Check 7."""
    listed, moment = agent.good("steps", count=45)
    wanted = [line for line in listed.split("\n") if line.strip()]

    def shown_problem(screen):
        rows = [screen.text(row, 0, 127).rstrip() for row in range(2, 47)]
        for number, line in enumerate(reversed(wanted)):
            on_screen = rows[number]
            # A line that is too long is cut, and its last column holds ">".
            text = "  " + line
            same = on_screen == text or (len(on_screen) == 128 and on_screen.endswith(">") and text.startswith(on_screen[:-1]))
            if not same:
                return f"row {number + 2} must show {text!r}, but it shows {on_screen!r}"
        return None

    screen, _ = pc.wait_screen(shown_problem, 5.0)
    # Two examples by hand, so that the test does not only compare the door with itself.
    text = "\n".join(screen.text(row, 0, 127) for row in range(2, 47))
    for pattern in (r"step 1 +moment \d+ +exit 0 +run id -u", r"step 4 +moment \d+ +exit 3 +run echo out; echo err >&2; exit 3",
                    r"broke +exception \d+ at 0x", r"put back +\(before: moment \d+\) the world broke",
                    r"back +\(before: moment \d+\) W01"):
        if not re.search(pattern, text):
            raise Failed(f"the screen must show the line {pattern!r}, but rows 2 to 46 are:\n{text}")
    strip = screen.text(0, 30, 78).rstrip()
    newest = re.search(r"^step (\d+) .*$", wanted[-1]) if wanted[-1].startswith("step") else None
    step = newest.group(1) if newest else r"\d+"
    if not re.fullmatch(rf"world 0 running step {step} moment {moment} saved \d+ s ago", strip):
        raise Failed(f"the strip must show world 0 running with step {step}, moment {moment} and its age, but it shows {strip!r}")
    if (code := screen.text(1, 0, 31).rstrip()) != f"record {agent.code}":
        raise Failed(f"the strip must show the record code {agent.code} of the last answer, but it shows {code!r}")
    t.say(f"rows 2 to {len(wanted) + 1} show the {len(wanted)} newest lines of the tool steps; the strip: {strip!r}")
    return screen


def speaks_early(t, pc, x):
    """Check 8."""
    hello = json.dumps({"jsonrpc": "2.0", "id": "early", "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "early", "version": "1"}}}).encode()
    ping = b'{"jsonrpc":"2.0","id":"too","method":"ping","params":{"x":"%s"}}' % (b"y" * 3000)
    came = queue.Queue()

    def speak():
        while True:
            try:
                hand = Hand(pc)
                break
            except OSError:
                time.sleep(0.01)                        # QEMU has not made the socket yet
        hand.link.sendall(hello + b"\n" + ping + b"\n")
        came.put((hand, time.monotonic()))

    pc.power_cut()
    threading.Thread(target=speak, daemon=True).start()
    t00.start(t, pc, x, starts=2)
    try:
        hand, spoke = came.get(timeout=1.0)
    except queue.Empty:
        raise NotTested("the agent could not connect before the PC had started") from None
    try:
        if spoke > pc.com1.lines[0].at:
            raise NotTested("the agent connected only after the firmware had written its first line")
        hand.link.settimeout(QUIET)
        try:
            piece = hand.link.recv(65536)
        except socket.timeout:
            pass
        else:
            raise Failed(f"before the key G the PC wrote to the agent's port: {piece[:200]!r}")
        pc.press("g")
        for name, line in (("early", hello), ("too", ping)):
            got = hand.next(CONNECT, f"what the agent had sent before the start, {len(line)} bytes: {line[:80]!r}")
            if got.get("id") != name or "result" not in got:
                raise Failed(f"the request {name!r}, sent before the start, must be answered, but this came: {json.dumps(got)[:300]}")
    finally:
        hand.close()
    t.say(f"an agent sent {len(hello) + len(ping) + 2} bytes {spoke - pc.started:.2f} s after the start of QEMU; the firmware took none "
          "and wrote none, and after G both requests were answered")


def run(t):
    x = t00.TABLE
    pc = t.machine()
    agent = None
    try:
        with t.check(1, CHECKS[1]):
            agent, screen, python = connects(t, pc, x)
            t.shot(screen, "1-stopped")
        with t.check(2, CHECKS[2]):
            works(t, agent)
        with t.check(3, CHECKS[3]):
            agent = errors(t, pc, agent, python)
        with t.check(4, CHECKS[4]):
            goes_back(t, agent)
        with t.check(5, CHECKS[5]):
            t.shot(stops_in_the_middle(t, pc, x, agent), "5-stopped-again")
        with t.check(6, CHECKS[6]):
            breaks_its_world(t, agent)
        with t.check(7, CHECKS[7]):
            t.shot(shows_the_steps(t, pc, agent), "7-steps")
            agent.close()
        with t.check(8, CHECKS[8]):
            speaks_early(t, pc, x)
            t.disk_is_right(pc)
    finally:
        if agent is not None:
            agent.kill()
