"""What the tests of step 3 share: a PC whose owner has typed the keys, and the servers that it can reach."""

import fcntl
import re
import secrets

import keys
import servers
import t00_first_light as t00
from harness.agent import Caller, output
from harness.owner import Owner
from harness.testing import Failed
from harness.wire import Wire
from t01_start_and_record_code import WORLDS, go, start

WITH_KEY = ("bank", "news", "notes")                    # the places of images/test.json that need a key
LETTERS = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789"


def random_text(length):
    """Letters and digits that stand nowhere else in the world."""
    return "".join(secrets.choice(LETTERS) for _ in range(length))


class Site:
    """One fresh PC in front of its owner, and the servers outside. One test at a time can have them: their ports are fixed.

        with Site(t) as s:
            with t.check(1, "..."):
                s.begin()
    """

    def __init__(self, t):
        self.t, self.x = t, t00.TABLE
        self.keys = {}
        self.pc = self.owner = self.servers = self._lock = None

    def __enter__(self):
        keys.make()
        self._lock = open(keys.KEYS / "ports.lock", "w")
        fcntl.flock(self._lock, fcntl.LOCK_EX)
        self.pc = self.t.machine()
        self.servers = servers.Servers(self.pc.run / "servers")
        self.bank, self.evil = self.servers.bank, self.servers.evil
        self.servers.__enter__()
        return self

    def __exit__(self, *_):
        self.pc.stop()
        self.servers.__exit__()
        self._lock.close()

    # --- the PC -------------------------------------------------------------

    def begin(self, places=WITH_KEY):
        """The first start and G. The owner types a new key for each of these places. Gives the agents of both worlds."""
        self.switch_on(places)
        self.agents = [Caller(self.pc, world) for world in WORLDS]
        return self.agents

    def switch_on(self, places):
        """The same, but nobody is connected to the agents' ports."""
        start(self.t, self.pc, self.x, starts=1)
        go(self.pc, self.x, 1)
        self.type_keys(places)

    def type_keys(self, places):
        """The PC runs, and its owner types a new key for each of these places."""
        self.owner = Owner(self.pc)
        for place in places:
            self.keys[place] = random_text(24)
            self.owner.set_key(place, self.keys[place])

    def start_again(self, go_too=True):
        """A power cut, and the next start. Gives new agents: the old connections are gone."""
        self.pc.power_cut()
        t00.start(self.t, self.pc, self.x, starts=self.pc.starts + 1)
        if go_too:
            go(self.pc, self.x, self.pc.starts)
        self.agents = [Caller(self.pc, world) for world in WORLDS]
        return self.agents

    def wire(self):
        return Wire(self.pc)

    # --- what the servers have got ---------------------------------------------

    def waits_for(self, server, count, wait):
        for _ in range(int(wait / 0.02)):
            if len(server.requests) >= count:
                break
            self.pc.sleep(0.02)

    def has(self, server, count, what, wait=3.0):
        """Waits until this server has so many whole requests, and looks once more that no other one comes. Gives them."""
        self.waits_for(server, count, wait)
        self.pc.sleep(0.5)
        if len(server.requests) != count:
            raise Failed(f"{what}: {server.name} must have {count} requests, but it has {len(server.requests)}: "
                         f"{[(one.line, one.body[:80]) for one in server.requests]}")
        return server.requests


def pay(agent, amount, once, to="alice"):
    """Asks for a payment with the tool `send`. Gives the text of the answer, also when it is an error."""
    return agent.call("send", place="bank", fields={"amount": amount, "to": to, "once": once})[0]


def held(text):
    """The number of a send that waits for the owner. Fails if this answer says anything else."""
    found = re.match(r"held: send (\d+) to (\w+)", text)
    if not found:
        raise Failed(f"this must wait for the owner, but the answer is {text!r}")
    return int(found.group(1))


def in_the_world(agent, cmd, code=0, **arguments):
    """Runs a command. Gives (what it printed, the lines that the door has put behind it)."""
    text, error, _ = agent.call("run", cmd=cmd, **arguments)
    if error or not text.startswith(f"exit {code}, "):
        raise Failed(f"{cmd[:120]!r} must end with exit code {code}, but it gave {text[:600]!r}")
    return output(text)[1]
