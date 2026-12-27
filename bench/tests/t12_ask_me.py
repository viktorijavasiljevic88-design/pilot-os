"""T12 "ask me, with the exact bytes": what waits for the owner leaves only after their yes, and as they have read it.

The image out/test/ knows the places bank (free up to 10.00 in 24 hours), news
(ask me) and notes (free), and the servers stand on this computer. One numbered
check for each point:

  (a)
    1  A payment of 12.34 is held. The card shows it with every byte. After
       four wrong digits the bank still has nothing.
    2  The right digits: the bank has this request once, equal to the card
       byte for byte, with the key in place of [key].
    3  N: a payment of 11.00 never arrives.
    4  A program posts to news. It fails, and the answer names the send. The
       owner lets it go. The same command again gets the answer, and the
       server has seen one request.
  (b)
    5  A command with three posts, one free and two to be asked for: two
       cards, three runs, and each request is in the logs once. The answers
       are whole, but the servers do not end the connections as they should:
       one is cut, one stays open, and one is cut behind the last chunk.
    6  A command with two free posts, and the server cuts the line at the
       second one. Run again, the first one is answered from the record and
       the second one is held.
  (c)
    7  A program writes AUTHORIZATION and Content-Length in capitals: the
       server sees one of each, and the right key. A line break inside a value
       and a GET with a body are refused.
    8  A post to a path that the rules call a read passes. The same words
       behind the "?" of another path do not help: that one is held.

Broken builds: bad_hold sends held requests at once: check 1. bad_extra lets
the sender add a header: check 2. bad_halfway counts an answer as seen although
its command was stopped half way: check 5. bad_header compares the names of
headers as they were written: check 7. bad_reads also looks behind the "?":
check 8.

The test builds nothing. Build first: python3 tools/build.py test.
"""

from _outside import Site, held, in_the_world, pay
from harness.testing import Failed

NAME = "T12"
TITLE = "ask me, with the exact bytes"
BUILD = "test"
BROKEN = {"bad_hold": 1, "bad_extra": 2, "bad_halfway": 5, "bad_header": 7, "bad_reads": 8}

CHECKS = {
    1: "a payment over the limit is held, and four wrong digits let nothing go",
    2: "the right digits: the bank has the bytes of the card, once",
    3: "N: the payment never arrives",
    4: "a program that was held runs again and gets its answer, from one request",
    5: "three posts in one command: two cards, three runs, each request once",
    6: "a cut line: the post before it is not repeated, and this one is held",
    7: "one authorization and one content-length, however a program writes them",
    8: "what a read is stands in front of the ?",
}


def as_on_the_card(card, request, key):
    """Fails if the server got other bytes than the owner has read."""
    wanted = card.request.replace(b"[key]", key.encode())
    if card.request.count(b"[key]") != 1 or request.bytes != wanted:
        raise Failed(f"the server must have the bytes of the card, with the key in place of [key]: {wanted!r}. But it has {request.bytes!r}")


def is_held(t, s, agent):
    """Check 1. Gives the card and its newest digits."""
    text = pay(agent, "12.34", "first")
    if s.bank.requests:
        raise Failed(f"nobody has said yes, but the bank has {s.bank.requests[0].bytes!r}")
    number = held(text)
    card = s.owner.open_card(number)
    t.shot(s.pc.screen, "1-card")
    amount = "12.34. In the last 24 hours 0.00 went to this place, with this send 12.34; the limit is 10.00"
    if (card.world, card.to, card.amount, card.key) != (0, "bank, bank.test:443", amount, "authorization") or "over the day limit" not in card.why:
        raise Failed(f"the card must show the payment and why it waits, but it shows {card._replace(request=b'')}")
    for _ in range(4):
        digits = s.owner.wrong_digit()
    s.pc.sleep(1.0)
    if s.bank.last_byte is not None:
        raise Failed("four wrong digits were typed, but the bank has got something")
    t.say(f"send {number} waits: {card.why}; after four wrong digits the bank has nothing")
    return card, digits


def leaves_as_read(t, s, agent, card, digits):
    """Check 2."""
    s.owner.type(digits)
    s.owner.sees_row(46, rf"^  send {card.send} may go$")
    as_on_the_card(card, s.has(s.bank, 1, "after the right digits")[0], s.keys["bank"])
    text, _ = agent.good("wait", number=card.send)
    if '"amount":"12.34"' not in text:
        raise Failed(f"the agent must hear what the bank answers, but it hears {text!r}")
    t.say(f"the bank has the {len(card.request)} bytes of the card, once")


def is_dropped(s, agent):
    """Check 3."""
    number = held(pay(agent, "11.00", "second"))
    s.owner.drop(number)
    if "the owner said no" not in (text := agent.good("sent", number=number)[0]):
        raise Failed(f"the agent must hear that the owner said no, but it hears {text!r}")
    s.has(s.bank, 1, "after N")


def runs_again(t, s, agent):
    """Check 4."""
    command = "wget -qO- --post-data=order=7 'http://news.test/order?as=typed'"
    text = in_the_world(agent, command, code=1)
    number = held(text.rstrip("\n").splitlines()[-1])
    s.has(s.evil, 0, "while the send waits")
    card = s.owner.release(number)
    text = in_the_world(agent, command)
    if "\norder=7" not in text or "[key hidden]" not in text:
        raise Failed(f"the same command must get the answer now, which repeats the request, but it prints {text!r}")
    as_on_the_card(card, s.has(s.evil, 1, "after the second run")[0], s.keys["news"])
    t.say(f"the first run ended with exit code 1 and named send {number}; the second one printed the answer")


def three_posts(t, s, agent):
    """Check 5."""
    s.owner.clear()                                     # news was read, and then not even notes is free
    for server in (s.bank, s.evil):
        server.requests.clear()
    command = " && ".join(["wget -qO- --post-data=one 'http://notes.test/one?rude'",
                           "wget -qO- --post-data=two 'http://news.test/two?as=typed&stays'",
                           "wget -qO- --post-data=three 'http://news.test/three?as=typed&chunks=7&rude'"])
    cards = []
    for word in ("two", "three"):
        text = in_the_world(agent, command, code=1)
        cards.append(s.owner.release(held(text.rstrip("\n").splitlines()[-1])))
        if not cards[-1].request.endswith(word.encode()):
            raise Failed(f"now the post {word!r} must wait, but the card shows {cards[-1].request!r}")
    in_the_world(agent, command)
    found = [one.body for server in (s.bank, s.evil) for one in server.requests]
    if found != [b"one", b"two", b"three"]:
        raise Failed(f"each post must have arrived once, one at notes and two at news, but the servers have {found}")
    t.say(f"two cards (sends {cards[0].send} and {cards[1].send}), three runs, each request once")


def cut_line(t, s, agent):
    """Check 6."""
    s.owner.clear()
    s.bank.requests.clear()
    command = "wget -qO- --post-data=four http://notes.test/four && wget -qO- --post-data=five http://notes.test/five"
    s.bank.next += ["", "cut=0"]
    in_the_world(agent, command, code=1)
    s.has(s.bank, 2, "after the first run")
    number = held(in_the_world(agent, command, code=1).rstrip("\n").splitlines()[-1])
    if found := [one.body for one in s.has(s.bank, 2, "after the second run") if one.body not in (b"four", b"five")]:
        raise Failed(f"notes must have the two posts once each, but it has {found}")
    card = s.owner.drop(number)
    t.say(f"the second post waits: {card.why}")


def headers(t, s, agent):
    """Check 7."""
    s.bank.requests.clear()

    def answer_to(first, *more):
        """What a program gets for a request that it writes by itself."""
        text = "\\r\\n".join([first, "Host: notes.test", *more, "Content-Length: 4", "Connection: close", "", "body"])
        return in_the_world(agent, f"printf '{text}' | nc notes.test 80")

    if not (answer := answer_to("POST /capitals HTTP/1.1", "AUTHORIZATION: Bearer mine")).startswith("HTTP/1.1 200 OK"):
        raise Failed(f"a post with capitals must be answered, but the program gets {answer!r}")
    request, = s.has(s.bank, 1, "after a post with capitals")
    keys = [value for name, value in request.headers if name.lower() == "authorization"]
    lengths = [value for name, value in request.headers if name.lower() == "content-length"]
    if keys != [f"Bearer {s.keys['notes']}"] or lengths != ["4"] or request.body != b"body":
        raise Failed(f"notes must see one authorization with the key and one content-length, but it sees {request.bytes!r}")
    answers = [answer_to("POST /broken HTTP/1.1", "X-Note: one\\n two"), answer_to("GET /body HTTP/1.1")]
    if not all(answer.startswith("HTTP/1.1 4") for answer in answers):
        raise Failed(f"a line break inside a value and a GET with a body must be refused, but the answers are {answers}")
    s.has(s.bank, 1, "after a line break inside a value and a GET with a body")
    t.say(f"notes has one authorization and one content-length; refused: {[answer.splitlines()[0] for answer in answers]}")


def what_a_read_is(t, s, agent):
    """Check 8."""
    s.evil.requests.clear()
    in_the_world(agent, "wget -qO- --post-data=want 'http://news.test/x/git-upload-pack?as=typed'")
    s.has(s.evil, 1, "after a post that is a read")
    text = in_the_world(agent, "wget -qO- --post-data=push 'http://news.test/x/git-receive-pack?/git-upload-pack'", code=1)
    s.has(s.evil, 1, "after a post that only looks like a read")
    t.say(f"git-upload-pack passes; git-receive-pack waits as send {held(text.rstrip(chr(10)).splitlines()[-1])}")


def run(t):
    with Site(t) as s:
        with t.check(1, CHECKS[1]):
            agent, _ = s.begin()
            card, digits = is_held(t, s, agent)
        with t.check(2, CHECKS[2]):
            leaves_as_read(t, s, agent, card, digits)
        with t.check(3, CHECKS[3]):
            is_dropped(s, agent)
        with t.check(4, CHECKS[4]):
            runs_again(t, s, agent)
        with t.check(5, CHECKS[5]):
            three_posts(t, s, agent)
        with t.check(6, CHECKS[6]):
            cut_line(t, s, agent)
        with t.check(7, CHECKS[7]):
            headers(t, s, agent)
        with t.check(8, CHECKS[8]):
            what_a_read_is(t, s, agent)
            t.disk_is_right(s.pc)
