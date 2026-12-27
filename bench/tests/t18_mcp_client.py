"""T18 "an MCP client": every tool works through an ordinary client, and no broken request stops the next one.

The image out/test/ and the servers on this computer. The agent is the
official Python MCP client, through bench/bridge.py, in a process of its own
(_mcp_client.py). No AI model takes part.

    1  The client finds exactly the eleven tools and uses each of them: the
       answers are right, and what may leave arrives at the server.
    2  Each tool that can fail does so once. It says in four lines what
       failed, why, what was changed and what to do next.
    3  By hand over the socket: a line that is not JSON, an unknown method,
       wrong arguments and a line of 64,001 bytes. They get the numbers of
       section 12, and the next request works each time.
    4  The program behind the agents' ports breaks while a command runs, and
       the kernel starts it again. The answer to that command is lost, but not
       what it does; the next request works, and so does a new client.

The broken build bad_mcp leaves the id out of every answer. It must fail at
check 1.

It needs the package mcp 2.4.1; see w01_agent_port.py. The test builds
nothing. Build first: python3 tools/build.py test.
"""

import re

import w01_agent_port as w01
from _outside import Site, held
from harness.agent import CALL, Hand, output
from harness.debugger import crash, must_start_again
from harness.testing import Failed

NAME = "T18"
TITLE = "an MCP client"
BUILD = "test"
BROKEN = {"bad_mcp": 1}

CHECKS = {
    1: "the official client finds the eleven tools, and each of them works",
    2: "a tool that fails says so in four lines",
    3: "four broken requests get their numbers, and the next request works each time",
    4: "the program behind the agents' ports breaks and starts again: the step goes on, and the next request works",
}

BROKEN_FOR = 2.0        # check 4: so many seconds the command runs


def connect(s, python):
    agent = w01.Agent(s.pc, python)
    got = agent.answer(w01.CONNECT, "initialize")
    if not got.get("connected") or got["server"] != "pilot-os 0.1.0":
        raise Failed(f"the MCP client could not connect: {got}")
    return agent, got["protocol"]


def says(agent, wanted, tool, **arguments):
    """The answer of a tool must have this pattern. Gives (text, moment)."""
    text, moment = agent.good(tool, **arguments)
    if not re.search(wanted, text, re.M):
        raise Failed(f"{tool} {arguments} must say something like {wanted!r}, but it says {text!r}")
    return text, moment


def each_tool(t, s, python):
    """Check 1. Gives the agent."""
    s.switch_on(["news", "notes"])
    agent, protocol = connect(s, python)
    agent.ask(do="list")
    listed = agent.answer(CALL, "tools/list")
    if listed.get("tools") != w01.TOOLS or listed.get("more"):
        raise Failed(f"tools/list must name exactly {w01.TOOLS} on one page, but it gave {listed}")
    says(agent, r"^  notes, http://notes.test/: reading is free", "status")
    says(agent, r"\Aexit 0, .*\n0\Z", "run", cmd="id -u")
    _, before = says(agent, r"\A", "write", path="/root/t18", text="before\n")
    says(agent, r"^before$", "read", path="/root/t18")
    job, = re.search(r" as job (\d+),", says(agent, r"^still running after ", "run", cmd="sleep 2; echo after > /root/t18; echo done", seconds=1)[0]).groups()
    says(agent, r"^done$", "job", job=int(job))
    says(agent, r"write /root/t18", "steps")
    says(agent, r"\Aanswered: send 1 to notes", "send", place="notes", method="POST", path="/t18", body="a post")
    says(agent, r"POST /t18", "sent", number=1)
    text, _ = agent.good("send", place="news", method="POST", path="/t18", body="a second post")
    if held(text) != 2:
        raise Failed(f"the second send must have number 2, but the agent hears {text!r}")
    says(agent, r"send 2", "wait", number=2, seconds=1)
    says(agent, r"send 2", "withdraw", number=2)
    says(agent, r"\A", "back", to=before, note="T18")
    says(agent, r"^before$", "read", path="/root/t18")
    post, = s.has(s.bank, 1, "after one post")
    if (post.line, post.body) != ("POST /t18 HTTP/1.1", b"a post") or s.evil.requests:
        raise Failed(f"the server must have got the post of the agent and nothing else, but it has {post.bytes!r}, and the other one {s.evil.requests}")
    t.say(f"mcp {agent.version}, protocol {protocol}: all of {', '.join(w01.TOOLS)}")
    return agent


def each_failure(t, agent):
    """Check 2."""
    wrong = [("run", {"cmd": "true", "dir": "/not/there"}), ("job", {"job": 99}), ("read", {"path": "/not/there"}),
             ("write", {"path": "/root", "text": "x"}), ("back", {"to": 9999, "note": "x"}),
             ("send", {"place": "nowhere", "method": "POST", "path": "/", "body": "x"}),
             ("sent", {"number": 99}), ("withdraw", {"number": 99}), ("wait", {"number": 99})]
    for tool, arguments in wrong:
        text, error, _ = agent.call(tool, **arguments)     # an error that has not its four lines fails here
        if not error:
            raise Failed(f"{tool} {arguments} cannot work, but it says {text!r}")
    says(agent, r"\Aexit 0, ", "run", cmd="true")
    t.say(f"{len(wrong)} tools failed, each in four lines; the last one: {text.splitlines()}")


def by_hand(t, s):
    """Check 3."""
    said = w01.by_hand(s.pc)
    t.say("; ".join(f"{code}: {text[:70]!r}" for code, text in said.items()))


def breaks(t, s, python):
    """Check 4."""
    hand = Hand(s.pc)
    try:
        # The echo is behind the sleep, so it runs when the port program has been started again.
        hand.link.sendall(b'{"jsonrpc":"2.0","id":"lost","method":"tools/call","params":{"name":"run","arguments":'
                          b'{"cmd":"sleep %d; echo it went on > /root/t18"}}}\n' % BROKEN_FOR)
        s.pc.sleep(0.5)
        crash(s.pc, "port")
        hand.link.sendall(b"\n")                        # an empty line says nothing, but the program must take it
        line, _ = must_start_again(s.pc, "port")
        hand.nothing(BROKEN_FOR)                        # nobody knows any more who has asked
        if hand.ask(b'{"jsonrpc":"2.0","id":"next","method":"ping"}').get("id") != "next":
            raise Failed("the first request after the new start gets a wrong answer")
    finally:
        hand.close()
    agent, _ = connect(s, python)
    text, _ = agent.good("read", path="/root/t18")
    if output(text)[1].strip() != "it went on":
        raise Failed(f"the command must have gone on while the port program started again, but its file holds {text!r}")
    agent.close()
    t.say(f"{line.text!r}; the command went on, and the next requests work")


def run(t):
    python, version = w01.find_client()
    if version != w01.MCP_WANTED:
        t.note(f"the package mcp is {version} here, not {w01.MCP_WANTED}, which the contract names")
    with Site(t) as s:
        agent = None
        try:
            with t.check(1, CHECKS[1]):
                agent = each_tool(t, s, python)
            with t.check(2, CHECKS[2]):
                each_failure(t, agent)
                agent.close()
        finally:
            if agent:
                agent.kill()
        with t.check(3, CHECKS[3]):
            by_hand(t, s)
        with t.check(4, CHECKS[4]):
            breaks(t, s, python)
            t.disk_is_right(s.pc)
