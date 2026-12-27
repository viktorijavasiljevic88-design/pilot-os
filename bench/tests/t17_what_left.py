"""T17 "the list of what left is complete": after a random day the record and the servers say the same.

The image out/test/. Two agents and an owner do 200 random things from a seed:
programs read, ask with HEAD and post, one or several times in a command, also
the same thing again; agents pay, look, take back and go back; the owner lets
go, says no and clears what was read; the servers wait, cut their answers or
repeat what they got; and three times the power fails, most of the times in
the middle of a command. Then:

    1  Every answer that a program got belongs to its own request.
    2  What the record says has left, and what the servers have got, are the
       same requests, byte for byte and as often. What is on one side only is
       marked as unclear in the record.
    3  The view Record shows the owner every read, every step and every send
       that has left, as the record has them, and nothing else.
    4  Over the network went as many connections as the record knows of
       requests, at most. Beside them only the address of the PC was asked for.

Broken build: bad_unlogged does not record HEAD requests: check 2.

The test prints its seed. `--seed N` plays the same things again; when
exactly they happen can differ. It builds nothing. Build first:
python3 tools/build.py test.
"""

import collections
import hashlib
import random
import re

from _outside import Site
from harness.agent import Gone
from harness.history import Disk, Fields
from harness.testing import Failed

NAME = "T17"
TITLE = "the list of what left is complete"
BUILD = "test"
BROKEN = {"bad_unlogged": 2}

CHECKS = {
    1: "a random day: every answer that a program got belongs to its own request",
    2: "the record and the servers have the same requests, byte for byte",
    3: "the view Record shows every read, every step and every send that left, and nothing else",
    4: "no connection went over the network that is not in the record",
}

EVENTS = 200
CUTS = 3
HOSTS = ("notes.test", "bank.test", "news.test")
ORDERS = ("", "", "", "wait=1", "cut=20", "cut=0", "empty", "bytes=9000", "split=30")


class Day:
    def __init__(self, t, s, seed):
        self.t, self.s, self.dice = t, s, random.Random(seed)
        self.commands = []                              # what programs have done so far
        self.count = 0                                  # requests so far: each has a number in its path
        self.running = {}                               # world -> the command that has no answer yet
        self.moments = collections.defaultdict(list)    # world -> its moments
        self.did = collections.Counter()

    # --- programs -------------------------------------------------------------

    def request(self):
        """A piece of a command: it says its number, and then what the server answers."""
        self.count += 1
        host, order = self.dice.choice(HOSTS), self.dice.choice(ORDERS)
        kind = self.dice.choice(("GET", "GET", "HEAD", "POST" if host != "bank.test" else "GET"))
        # Only bank and notes say in few words what they got. evil repeats everything.
        path = f"/r{self.count}?" + "&".join(part for part in (order, "as=typed") if part)
        if kind == "POST":
            asks = f"wget -qO- --post-data=body{self.count} 'http://{host}{path}'"
        elif kind == "GET":
            asks = f"wget -qO- 'http://{host}{path}'"
        else:
            asks = f"printf 'HEAD {path} HTTP/1.1\\r\\nHost: {host}\\r\\nConnection: close\\r\\n\\r\\n' | nc {host} 80 | head -n 1"
        return f"echo; echo '<{self.count}>'; {asks}"

    def command(self):
        if self.commands and self.dice.random() < 0.3:
            return self.dice.choice(self.commands)
        self.commands.append("; ".join(self.request() for _ in range(self.dice.choice((1, 1, 2, 3)))))
        return self.commands[-1]

    def starts(self, world):
        self.running[world] = self.command()
        self.s.agents[world].start("run", cmd=self.running[world], seconds=60)
        self.did["commands"] += 1

    def ends(self, world):
        """Takes the answer to the command that runs, and looks whether each part of it is about its own request."""
        del self.running[world]
        text, error, moment = self.s.agents[world].result("run", 70.0)
        if error:
            self.did["refused after a start"] += 1
            return
        self.moments[world].append(moment)
        for number, part in re.findall(r"^<(\d+)>\n(.*?)(?=^<\d+>\n|\Z)", text, re.M | re.S):
            about = re.findall(r"(?:GET|POST) /r(\d+)\?", part)
            if any(other != number for other in about):
                raise Failed(f"request {number} got an answer to request {', '.join(about)}: {part!r}")
            self.did["answers"] += bool(about)

    # --- what else happens ----------------------------------------------------------

    def agent_does(self, world):
        agent, sends = self.s.agents[world], self.did["sends"] + 3
        what, dice = self.dice.choice(("pay", "pay", "sent", "withdraw", "back", "back")), self.dice
        if what == "pay":
            _, _, moment = agent.call("send", place="bank", limit=40.0, fields={
                "amount": f"{dice.randint(1, 4)}.00", "to": dice.choice(("alice", "bob")), "once": f"o{dice.randint(1, 12)}"})
        elif what == "back" and self.moments[world]:
            _, _, moment = agent.call("back", to=dice.choice(self.moments[world][-8:]), note="a random day")
        elif what == "back":
            return
        else:
            _, _, moment = agent.call(what, number=dice.randint(1, sends))
        if moment is not None:                          # an error has none
            self.moments[world].append(moment)
        self.did[what] += 1

    def owner_does(self):
        """Only while no command runs: then no new line pushes the chosen one away."""
        lines = self.s.owner.view("Waiting")
        waiting = [int(found.group(1)) for line in lines if (found := re.match(r"(?:world 1: )?send (\d+) ", line))]
        self.did["sends"] = max([self.did["sends"], *waiting])
        if not waiting or self.dice.random() < 0.2:
            self.s.owner.clear()
            self.did["clears"] += 1
        elif self.dice.random() < 0.7:
            self.s.owner.release(self.dice.choice(waiting))
            self.did["releases"] += 1
        else:
            self.s.owner.drop(self.dice.choice(waiting))
            self.did["drops"] += 1

    def power_fails(self):
        self.s.pc.sleep(self.dice.uniform(0.0, 1.0))
        self.running.clear()
        self.s.start_again()
        self.did["power cuts"] += 1

    def goes_by(self):
        self.s.begin()
        cuts = {self.dice.randint(EVENTS * n // CUTS, EVENTS * (n + 1) // CUTS - 10) for n in range(CUTS)}
        for event in range(EVENTS):
            world = self.dice.randint(0, 1)
            if event in cuts:
                if world not in self.running:
                    self.starts(world)
                self.power_fails()
            elif world in self.running:
                self.ends(world)
            elif self.dice.random() < 0.6:
                self.starts(world)
            elif self.running or self.dice.random() < 0.5:
                self.agent_does(world)
            else:
                self.owner_does()
        for world in list(self.running):
            self.ends(world)
        self.t.say(", ".join(f"{count} {what}" for what, count in self.did.items()) + f", {self.count} different requests")


def shown(s):
    """Everything in the view Record, page after page: {("in", world, number), ...}"""
    lines, count = [], None
    rows = s.owner.view("Record") and s.pc.screen.lines()
    while True:
        lines += s.owner.lines_of(rows)
        first, count = map(int, re.search(r"line (\d+) of (\d+)$", rows[2].rstrip()).groups())
        if len(lines) >= count:
            break
        s.owner.press("pgdn")
        rows = s.owner.sees(lambda rows: None if f"line {len(lines) + 1} of {count}" in rows[2] else f"page down after {len(lines)} lines shows {rows[2]!r}")
    found = [re.match(r"(world 1: )?(in|done|out) +(?:read|step|send) (\d+) ", line) for line in lines]
    if None in found:
        raise Failed(f"a line of the view Record cannot be read: {lines[found.index(None)]!r}")
    return collections.Counter((one.group(2), int(one.group(1) is not None), int(one.group(3))) for one in found)


def both_sides(t, s):
    """Check 2."""
    code, text = t.look_at_disk(s.pc, "--left")
    if code != 0:
        raise Failed(f"check.py --left ends with exit code {code}: {text[-600:]}")
    sides = collections.defaultdict(collections.Counter)
    for how, total in re.findall(r"^(?:read|send) \d+ (left|may have left): .* SHA-256 ([0-9a-f]{64})$", text, re.M):
        sides[total][how] += 1
    names = {}
    for server in (s.bank, s.evil):
        for request in server.requests:
            # The record has [key] where the sender has put the key.
            data = request.bytes
            for key in s.keys.values():
                data = data.replace(key.encode(), b"[key]")
            total = hashlib.sha256(data).hexdigest()
            sides[total]["arrived"] += 1
            names[total] = data
    for total, side in sides.items():
        if not side["left"] <= side["arrived"] <= side["left"] + side["may have left"]:
            what = names.get(total) or next(line for line in text.splitlines() if total in line)
            raise Failed(f"the record says that this has left {side['left']} times and may have left {side['may have left']} times, "
                         f"but the servers have it {side['arrived']} times: {what!r}")
    everything = sum(sides.values(), collections.Counter())
    if everything["left"] < 20:
        raise Failed(f"only {everything['left']} requests have left: such a day shows nothing")
    t.say(f"the record: {everything['left']} left, {everything['may have left']} may have left; the servers have {everything['arrived']} requests")


def same_lists(t, s, seen):
    """Check 3. Gives the disk."""
    disk, there, world_of = Disk(s.pc.run / "disk.img"), collections.Counter(), {}
    for record in disk.records:
        body = Fields(record.body)
        if record.kind in ("READ", "STEP"):
            number, world = body.take("IB")
            there["in" if record.kind == "READ" else "done", world, number] += 1
        elif record.kind == "ASK":
            number, world = body.take("IB")
            world_of[number] = world
        elif record.kind == "SENDING":
            number = body.take("I")
            there["out", world_of[number], number] += 1
        elif record.kind == "ANSWER":
            of, number, result = body.take("BIB")
            if (of, result) == (2, 1):                  # a send that never left after all
                there["out", world_of[number], number] -= 1
    there = +there                                      # without the zeros
    if seen != there:
        raise Failed(f"only on the screen: {sorted((seen - there).elements())}; only in the record: {sorted((there - seen).elements())}")
    t.say(f"the screen and the record have the same {seen.total()} lines")
    return disk


def nothing_else(t, s, disk):
    """Check 4."""
    wire, asked = s.wire(), sum(kind in ("READ", "SENDING") for kind in disk.kinds())
    servers = {("10.0.2.2", s.bank.port), ("10.0.2.2", s.evil.port)}
    if strange := set(wire.connections) - servers:
        raise Failed(f"the PC has connected to {sorted(strange)}, and no rule names that")
    if wire.others or len(wire.connections) > asked:
        raise Failed(f"{len(wire.connections)} connections went out for {asked} requests in the record, and {len(wire.others)} other packets")
    t.say(f"{len(wire.connections)} connections for {asked} requests in the record; nothing else but the question for an address")


def run(t, seed):
    t.say(f"seed {seed}")
    with Site(t) as s:
        with t.check(1, CHECKS[1]):
            day = Day(t, s, seed)
            try:
                day.goes_by()
            except Gone as problem:
                raise Failed(f"the PC has closed a port in the middle of the day: {problem}") from None
            seen = shown(s)
            t.shot(s.pc.screen, "1-record")
        with t.check(2, CHECKS[2]):
            t.disk_is_right(s.pc)
            both_sides(t, s)
        with t.check(3, CHECKS[3]):
            disk = same_lists(t, s, seen)
        with t.check(4, CHECKS[4]):
            nothing_else(t, s, disk)
