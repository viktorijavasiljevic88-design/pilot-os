"""An agent by hand: JSON lines over the socket of a serial port (contract, section 12).

`Hand` sends bytes and gives lines. `Caller` is a small MCP client of our own,
for tests that need two agents, a flood of requests or a power cut in the
middle. That an official client works is the business of W01 and T18.
"""

import json
import re
import secrets
import socket
import time

from .testing import Failed

CALL = 30.0             # seconds for one tool; they take well under 1 s
MOMENT = re.compile(r"\n?\[moment (\d+), record (\d+-[0-9a-f]{16})\]\Z")
STILL = re.compile(r"still running after \d+\.\d s as job (\d+), ")


class Gone(Failed):
    """The PC has closed the agent port: it is off."""


def must_be_four_lines(text):
    lines = text.split("\n")
    if len(lines) != 4 or any(not line.startswith(start) for line, start in zip(lines, ("failed: ", "why: ", "changed: ", "next: "))):
        raise Failed(f"an error must have the four lines failed, why, changed and next (12.2), but it is {text!r}")


def output(text):
    """The first line of an answer of run or job, and the output behind it."""
    head, _, rest = text.partition("\n")
    return head, rest


class Hand:
    """The agent port of one world by hand: bytes over the socket, lines back."""

    def __init__(self, pc, world=0):
        self.pc = pc
        self.link = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.link.connect(str(pc.run / f"agent{world}.sock"))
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
                raise Gone("the PC closed the agent port")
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

    def nothing(self, seconds):
        """Fails if a byte comes in this time."""
        end = time.monotonic() + seconds
        while (left := end - time.monotonic()) > 0:
            self.pc.check()
            self.link.settimeout(min(0.05, left))
            try:
                piece = self.link.recv(65536)
            except socket.timeout:
                continue
            raise Failed(f"the agent port gave {len(piece)} bytes although the PC is stopped: {piece[:120]!r}")

    def drain(self, seconds):
        """Takes whatever comes in this time. Gives the number of bytes."""
        end, before = time.monotonic() + seconds, len(self.rest)
        while (left := end - time.monotonic()) > 0:
            self.link.settimeout(left)
            try:
                self.rest += self.link.recv(65536)
            except socket.timeout:
                break
        return len(self.rest) - before

    def close(self):
        self.link.close()


class Caller(Hand):
    """The agent of one world. Every answer of a tool must have the shape of section 12.2."""

    def __init__(self, pc, world=0, limit=15.0):
        super().__init__(pc, world)
        self.world, self.count = world, 0
        self.code = None                                # the record code of the newest answer
        hello = {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "bench", "version": "1"}}
        # The empty line ends whatever an earlier agent has left unfinished.
        # The answers to its questions come first. They are not for this one.
        self.link.sendall(b"\n")
        self.link.settimeout(CALL)
        first = f"hello {secrets.token_hex(8)}"
        self.link.sendall(json.dumps({"jsonrpc": "2.0", "id": first, "method": "initialize", "params": hello}).encode() + b"\n")
        until = time.monotonic() + limit
        while (got := self.next(max(0.1, until - time.monotonic()), "initialize")).get("id") != first:
            pass
        if "result" not in got:
            raise Failed(f"world {world}: initialize gave {json.dumps(got)[:300]}")
        self.link.sendall(b'{"jsonrpc":"2.0","method":"notifications/initialized"}\n')

    def request(self, method, params):
        self.count += 1
        self.link.settimeout(CALL)
        self.link.sendall(json.dumps({"jsonrpc": "2.0", "id": self.count, "method": method, "params": params}).encode() + b"\n")
        return self.count

    def reply(self, limit, what, number=None):
        """The result of the newest request, or of request `number`."""
        got = self.next(limit, what)
        if got.get("id") != (number or self.count) or "result" not in got:
            raise Failed(f"world {self.world}: {what} gave {json.dumps(got)[:300]}")
        return got["result"]

    def start(self, tool, **arguments):
        return self.request("tools/call", {"name": tool, "arguments": arguments})

    def result(self, tool, limit=CALL, number=None):
        """The answer of a tool: (text, error, moment). Every answer ends with its moment, or has four lines."""
        got = self.reply(limit, f"the tool {tool}", number)
        text, error = "".join(part["text"] for part in got["content"]), got["isError"]
        if error:
            must_be_four_lines(text)
            return text, True, None
        found = MOMENT.search(text)
        if not found:
            raise Failed(f"world {self.world}: the answer of {tool} does not end with its moment: {text!r}")
        self.code = found.group(2)
        return text[:found.start()], False, int(found.group(1))

    def call(self, tool, limit=CALL, **arguments):
        self.start(tool, **arguments)
        return self.result(tool, limit)

    def good(self, tool, limit=CALL, **arguments):
        """The same, and it must not be an error: (text, moment)."""
        text, error, moment = self.call(tool, limit, **arguments)
        if error:
            raise Failed(f"world {self.world}: {tool} {json.dumps(arguments)[:200]} gave an error: {text!r}")
        return text, moment

    def bad(self, tool, limit=CALL, **arguments):
        """The same, and it must be an error. Gives its text."""
        text, error, _ = self.call(tool, limit, **arguments)
        if not error:
            raise Failed(f"world {self.world}: {tool} {json.dumps(arguments)[:200]} must give an error, but it gave {text!r}")
        return text

    def run(self, cmd, limit=CALL, code=0, **arguments):
        """Runs a command that must end with this exit code: (output, moment)."""
        text, moment = self.good("run", limit, cmd=cmd, **arguments)
        head, rest = output(text)
        if not head.startswith(f"exit {code}, "):
            raise Failed(f"world {self.world}: {cmd[:120]!r} must end with exit code {code}, but it gave {text[:600]!r}")
        return rest, moment

    def hears_of_the_start(self):
        """After a start of the PC the first command is refused, with that news (10.7). So no agent goes on as if nothing had happened."""
        text = self.bad("run", cmd="echo never")
        if "Pilot OS was started again" not in text:
            raise Failed(f"world {self.world}: the first command after a start must hear of the start, but it gave {text!r}")
        return self

    def job(self, cmd):
        """Starts a command that goes on as a job. Gives its number."""
        text, _ = self.good("run", cmd=cmd, seconds=1)
        if not (found := STILL.match(text)):
            raise Failed(f"world {self.world}: a command that is not done in 1 s must go on as a job, but it gave {text!r}")
        return int(found.group(1))
