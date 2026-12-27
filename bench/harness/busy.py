"""Worlds that are busy: a program that counts, and an agent that asks without a pause.

The counter shows whether a world runs. The harness reads it out of the
memory of the PC, so it needs no help from anything inside: not from the
world, not from the door, not from the screen.
"""

import json
import re
import secrets
import socket
import threading
import time

from .testing import Failed

PAGE = 4096


class Counter:
    """A loop of the shell that counts up in a file of its world, as a job.

    `loop` is another command that does so: MARK stands for the text before
    the number, and for the name of the file in /tmp.
    """

    LOOP = 'i=0; while :; do i=$((i+1)); echo "MARK $i." > /tmp/MARK; done'

    def __init__(self, agent, loop=LOOP):
        self.pc, self.world = agent.pc, agent.world
        # Nothing else in the memory of a PC looks like this. The command
        # itself holds no digit behind it.
        self.mark = f"count-{secrets.token_hex(6)}"
        self._pattern = re.compile(rb"%s (\d+)\." % self.mark.encode())
        self.job = agent.job(loop.replace("MARK", self.mark))

    def look(self):
        """How far it has counted: the greatest number behind its mark in the memory of the world.

        Two pages that lie side by side need not belong together. A line cut
        off at the end of one, and the rest of another line at the start of the
        next, look like a number that nobody has counted. So every number must
        lie in one page.
        """
        at, length = self.pc.mem_lines()[f"world {self.world}"]
        found = self._pattern.finditer(self.pc.memory(at, length))
        numbers = [int(one[1]) for one in found if one.start() // PAGE == (one.end() - 1) // PAGE]
        if not numbers:
            raise Failed(f"the counter of world {self.world} is not in its memory")
        return max(numbers)


def look(counters):
    """All counters, one after the other. It takes about 0.1 s for each."""
    return [counter.look() for counter in counters]


def must_move(before, after, when):
    for world, (old, new) in enumerate(zip(before, after)):
        if new <= old:
            raise Failed(f"{when} the counter of world {world} must go on, but it stands at {new} (before: {old})")


def must_stand(before, after, when):
    for world, (old, new) in enumerate(zip(before, after)):
        if new != old:
            raise Failed(f"{when} the counter of world {world} must stand still, but it went from {old} to {new}")


class Flood:
    """An agent that asks without a pause, in a thread of its own. It takes over the connection of a `Caller`.

    It always has two commands for its world on the way, and six questions
    that the door answers by itself.
    """

    WHAT = {
        "world": (2, (("run", {"cmd": "true"}), ("run", {"cmd": "cat /proc/uptime"}))),
        "door": (6, (("sent", {}), ("steps", {"count": 1}))),   # short answers, so there are many
    }

    def __init__(self, caller):
        self.world, self._link = caller.world, caller.link
        self.answers = dict.fromkeys(self.WHAT, 0)
        self.pieces = []                                # (when it came, how many bytes)
        self._over = False
        self._thread = threading.Thread(target=self._work, daemon=True)
        self._thread.start()

    def _work(self):
        self._link.settimeout(0.05)
        sent, rest = dict.fromkeys(self.WHAT, 0), b""
        try:
            while not self._over:
                for who, (most, calls) in self.WHAT.items():
                    while sent[who] - self.answers[who] < most:
                        tool, arguments = calls[sent[who] % len(calls)]
                        sent[who] += 1
                        line = {"jsonrpc": "2.0", "id": f"{who} {sent[who]}", "method": "tools/call",
                                "params": {"name": tool, "arguments": arguments}}
                        # A few small lines always fit into the socket.
                        self._link.sendall(json.dumps(line).encode() + b"\n")
                try:
                    piece = self._link.recv(65536)
                except socket.timeout:
                    continue
                if not piece:
                    return
                self.pieces.append((time.monotonic(), len(piece)))
                *lines, rest = (rest + piece).split(b"\n")
                for line in lines:
                    self.answers[json.loads(line)["id"].split()[0]] += 1
        except OSError:
            pass                                        # the PC was switched off

    def longest_pause(self):
        """The longest time without a byte, up to now."""
        times = [when for when, _ in self.pieces] + [time.monotonic()]
        return max((later - earlier for earlier, later in zip(times, times[1:])), default=float("inf"))

    def bytes_since(self, moment):
        return sum(length for when, length in self.pieces if when > moment)

    def stop(self):
        self._over = True
        self._thread.join(5.0)
        self._link.close()
