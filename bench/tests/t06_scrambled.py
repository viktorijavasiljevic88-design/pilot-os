"""T06 "the network program sees only scrambled data": what leaves the PC is encrypted before net gets it, and only for the right server.

The image out/test/ and the servers on this computer:

    1  At notes, with a key: one read and one post, each with a random text of
       32 characters. The answers bring two others. Then the harness looks
       through all memory of the network program, the wires to it and what went
       over the network: none of the four texts is there, and not the key. The
       name of the server is there, as it must be: so the harness looks in the
       right places.
    2  The server has got the two texts and the key, and the agent the two
       others.
    3  One read at web and one at fake. Behind both stands the server evil: its
       certificate is home-made, and its key is not the one that the rules name
       for fake. Both never leave, and evil has no request.

Broken builds: bad_plain skips the encryption: check 1. bad_anycert accepts
every certificate: check 3.

The test builds nothing. Build first: python3 tools/build.py test.
"""

from _outside import Site, random_text
from harness.testing import Failed

NAME = "T06"
TITLE = "the network program sees only scrambled data"
BUILD = "test"
BROKEN = {"bad_plain": 1, "bad_anycert": 3}

CHECKS = {
    1: "neither the texts nor the key are in the memory of net, on its wires or on the network",
    2: "the server has the texts and the key, and the agent has the answers",
    3: "a server that is not the right one gets nothing",
}

LENGTH = 32


def looks_in(pc):
    """Every place that net can see: (name, bytes)."""
    lines = pc.mem_lines()
    for name in ["net", "pool net", *(f"wire{n}" for n in range(9, 13))]:
        yield name, pc.memory(*lines[name])


def is_scrambled(t, s):
    """Check 1. Gives the texts, and what the program printed."""
    agent, _ = s.begin(["notes"])
    asked, posted, *answers = (random_text(LENGTH) for _ in range(4))
    s.bank.next += [f"say={answer}" for answer in answers]
    printed = [agent.call("run", cmd=command)[0] for command in (f"wget -qO- http://notes.test/{asked}",
                                                                 f"wget -qO- --post-data={posted} http://notes.test/post")]
    seen = list(looks_in(s.pc))
    wire = s.wire()
    secret = {"the text of the read": asked, "the text of the post": posted, "the answer to the read": answers[0],
              "the answer to the post": answers[1], "the key": s.keys["notes"]}
    for what, text in secret.items():
        found = [name for name, memory in seen if text.encode() in memory] + ["the network"] * wire.holds(text.encode())
        if found:
            raise Failed(f"{what} stands readable in: {', '.join(found)}")
    # The name of the server is no secret: it stands in the first message to it. So this finds what is there.
    if not wire.holds(b"notes.test") or not any(b"notes.test" in memory for _, memory in seen):
        raise Failed("the name of the server must be in the memory of net and on the network, or this test looks in the wrong places")
    t.say(f"looked through {sum(len(memory) for _, memory in seen) >> 20} MB of memory and {len(wire.raw)} packets")
    return asked, posted, answers, printed


def have_arrived(s, asked, posted, answers, printed):
    """Check 2."""
    read, post = s.has(s.bank, 2, "after a read and a post")
    if (read.path, post.body) != (f"/{asked}", posted.encode()) or any(one.header("authorization") != f"Bearer {s.keys['notes']}" for one in (read, post)):
        raise Failed(f"the server must have both texts and the key, but it has {read.bytes!r} and {post.bytes!r}")
    if any(answer not in text for answer, text in zip(answers, printed)):
        raise Failed(f"the program must have printed {answers}, but it printed {printed}")


def wrong_servers(t, s):
    """Check 3."""
    agent, _ = s.agents
    for host in ("web.test", "fake.test"):
        text = agent.call("run", cmd=f"wget -qO- http://{host}/")[0]
        if "never left" not in text:
            raise Failed(f"the server behind {host} is not the right one, so this read must never leave, but the answer is {text!r}")
        t.say(f"{host}: {text.strip().splitlines()[-1]!r}")
    if s.evil.requests or s.evil.last_byte is not None:
        raise Failed(f"evil must have got nothing, but it has {[one.line for one in s.evil.requests]}")
    if not (tried := s.wire().connections.count(("10.0.2.2", s.evil.port))):
        raise Failed("nobody has even tried to reach evil, so this shows nothing")
    t.say(f"evil saw {tried} connections and got no request")


def run(t):
    with Site(t) as s:
        with t.check(1, CHECKS[1]):
            found = is_scrambled(t, s)
        with t.check(2, CHECKS[2]):
            have_arrived(s, *found)
        with t.check(3, CHECKS[3]):
            wrong_servers(t, s)
            t.disk_is_right(s.pc)
