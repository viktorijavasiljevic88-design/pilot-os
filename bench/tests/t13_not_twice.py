"""T13 "nothing is sent twice by accident": going back, a power cut and a program that tries again repeat nothing.

The image out/test/, the servers on this computer, and a fresh PC for each
part. What counts is what stands in the logs of the servers:

    1  (a) A payment. Back to before it, and the same payment again: one
           request, and the answer names the first send. The same value of
           once with another amount is refused.
    2  (b) A program posts to notes. Back to before, run again, and once more:
           the second run is answered from the record, the third one is new.
    3  (c) The same with a new random number in each request. After going back
           the second run is refused and names the first send. The agent looks
           at that send. Then the third run leaves.
    4  (d) A program posts and waits. The timer saves the world. The answer
           comes. Back to that moment: the program gets its answer, and
           nothing leaves again.
    5  (e) The bank takes a payment and never answers. The power fails. After
           the start the strip says that it may have been sent. Nothing leaves
           by itself, and the same payment again is held.
    6      The owner says no to it. Asked for once more, it is held again.
    7  (f) A command posts, sleeps for 30 s and posts something else. The power
           fails in the middle. After the start the agent runs the same
           command at once: it is not done, and the news names the job that
           still runs. That job ends well, and each post is there once.

Broken builds: bad_repeat leaves out the rules 4 and 5: check 1. bad_like
leaves out rule 7: check 3. bad_again takes an open send of a world that was
put back for a new one: check 4. bad_retry repeats what was on its way after a
start: check 5. bad_drop lets a no settle an unclear send: check 6. bad_news
does the first run after a start at once: check 7.

The test builds nothing. Build first: python3 tools/build.py test.
"""

import re

from _outside import Site, held, in_the_world, pay
from harness.testing import Failed
from t01_start_and_record_code import FIELDS, field

NAME = "T13"
TITLE = "nothing is sent twice by accident"
BUILD = "test"
BROKEN = {"bad_repeat": 1, "bad_like": 3, "bad_again": 4, "bad_retry": 5, "bad_drop": 6, "bad_news": 7}

CHECKS = {
    1: "the same payment after going back: one request, and the answer names it",
    2: "the same post after going back is answered from the record, and the next one is new",
    3: "another number in it: refused, until the agent has looked at the first send",
    4: "back to a moment in which a program waits: it gets its answer from the record",
    5: "no answer and a power cut: the strip says so, and the same payment again is held",
    6: "a no of the owner settles nothing: it is held once more",
    7: "a start in the middle of a command: the news names the job, and each post is there once",
}

SAVED = 11.0            # history saves a world by the timer every 10 s, if it has changed


def saved_by_the_timer(s, before):
    """World 0 waits for something and does not change. Gives a moment in which it waits: the newest one after a while."""
    s.pc.sleep(SAVED)
    shown = field(s.pc.screenshot(), *FIELDS[0])
    found = re.search(r" moment (\d+) ", shown)
    if not found or int(found.group(1)) <= before:
        raise Failed(f"the timer must have saved world 0 after moment {before}, but the strip shows {shown!r}")
    return int(found.group(1))


def same_payment(t, s):
    """Check 1."""
    agent, _ = s.begin()
    _, before = agent.run("echo before")
    text = pay(agent, "5.00", "a1")
    if not text.startswith("answered: send 1 to bank, 5.00"):
        raise Failed(f"5.00 is free, so the bank must answer, but the agent hears {text!r}")
    agent.good("back", to=before, note="T13")
    text = pay(agent, "5.00", "a1")
    if "This is send 1 " not in text or '"amount":"5.00"' not in text:
        raise Failed(f"the same payment must be answered from send 1, but the agent hears {text!r}")
    other = pay(agent, "6.00", "a1")
    if "why: this value of once was already used by send 1" not in other:
        raise Failed(f"another payment with the same once must be refused, but the agent hears {other!r}")
    s.has(s.bank, 1, "after the same payment twice and another one")
    t.say(f"the second answer: {text.splitlines()[0]!r}")


def same_post(t, s):
    """Check 2."""
    agent, _ = s.begin(["notes"])
    _, before = agent.run("echo before")
    command = "wget -qO- --post-data=same http://notes.test/a"
    first = in_the_world(agent, command)
    agent.good("back", to=before, note="T13")
    again = in_the_world(agent, command)
    if "answered from the record: send 1 to notes." not in again or first.strip() not in again:
        raise Failed(f"the second run must print the answer of send 1, {first!r}, and the step must say so, but it gave {again!r}")
    s.has(s.bank, 1, "after the second run")
    if "answered from the record" in (third := in_the_world(agent, command)):
        raise Failed(f"the program has seen that answer, so the third run asks for something new, but it gave {third!r}")
    s.has(s.bank, 2, "after the third run")
    t.say(f"the second run printed the first answer again, {first.strip()!r}; the third one {third.strip()!r}")


def another_number(t, s):
    """Check 3."""
    agent, _ = s.begin(["notes"])
    _, before = agent.run("echo before")
    command = "wget -qO- --post-data=number=$(head -c 8 /dev/urandom | hexdump -ve '1/1 \"%02x\"') http://notes.test/a"
    in_the_world(agent, command)
    agent.good("back", to=before, note="T13")
    text = in_the_world(agent, command, code=1)
    if "refused: a request to notes, because it looks like send 1." not in text:
        raise Failed(f"the second run must be refused because of send 1, but it gave {text!r}")
    s.has(s.bank, 1, "after the second run")
    if "what was asked:\nPOST /a HTTP/1.1" not in (seen := agent.good("sent", number=1)[0]):
        raise Failed(f"the agent must see send 1 in full, but it sees {seen!r}")
    in_the_world(agent, command)
    posts = [one.body for one in s.has(s.bank, 2, "after the third run")]
    if len(set(posts)) != 2:
        raise Failed(f"this test needs another number in each request, but they are {posts}")
    t.say(f"the second run was refused, the third one left: {posts}")


def waits_for_its_answer(t, s):
    """Check 4."""
    agent, _ = s.begin(["notes"])
    _, before = agent.run("echo before")
    s.bank.next.append("wait=16")
    agent.start("run", cmd="wget -qO- --post-data=slow http://notes.test/slow", seconds=60)
    s.has(s.bank, 1, "after the post")
    saved = saved_by_the_timer(s, before)
    text, _, moment = agent.result("run")
    if not text.startswith("exit 0, ") or saved >= moment:
        raise Failed(f"the program must end after moment {saved}, but at moment {moment} it gave {text!r}")
    text, _ = agent.good("back", to=saved, note="T13")
    job = re.search(r"job (\d+)", text)
    if not job:
        raise Failed(f"at moment {saved} the program was still waiting, so going back must name its job, but it says {text!r}")
    text, _ = agent.good("job", job=int(job.group(1)), seconds=20)
    if " exit 0, " not in text or '"got": "POST /slow HTTP/1.1"' not in text or "answered from the record: send 1 " not in text:
        raise Failed(f"the program must get its answer from the record, but its job says {text!r}")
    s.has(s.bank, 1, "after going back")
    t.say(f"back at moment {saved} the program got its answer: {text.splitlines()[0]!r}")


def no_answer(t, s):
    """Check 5."""
    agent, _ = s.begin()
    s.bank.next.append("never")
    agent.start("send", place="bank", fields={"amount": "5.00", "to": "bob", "once": "a1"})
    s.has(s.bank, 1, "after the payment")
    agent, _ = s.start_again()
    screen, _ = s.pc.wait_screen(lambda screen: None if "SEND 1 MAY HAVE BEEN SENT" in screen.text(1, 80, 127) else
                                 f"the strip must warn about send 1, but it says {screen.text(1, 80, 127)!r}", 10.0)
    t.shot(screen, "5-unclear")
    s.pc.sleep(3.0)
    s.has(s.bank, 1, "after the start")
    number = held(pay(agent, "5.00", "a1", to="bob"))
    s.has(s.bank, 1, "after the same payment again")
    return agent, number


def no_settles_nothing(t, s, agent, number):
    """Check 6."""
    card = s.owner.drop(number)
    if "send 1 may already have done this" not in card.why:
        raise Failed(f"the card must say why it waits, but it says {card.why!r}")
    again = held(pay(agent, "5.00", "a1", to="bob"))
    s.has(s.bank, 1, "after the third time")
    t.say(f"sends {number} and {again} were held: {card.why}")


def in_the_middle(t, s):
    """Check 7."""
    agent, _ = s.begin(["notes"])
    _, before = agent.run("echo before")
    command = "wget -qO- --post-data=one http://notes.test/a; sleep 30; wget -qO- --post-data=two http://notes.test/b"
    agent.start("run", cmd=command, seconds=100)
    s.has(s.bank, 1, "after the first post")
    saved = saved_by_the_timer(s, before)
    agent, _ = s.start_again()
    text = agent.bad("run", cmd=command, seconds=100)
    job = re.search(r"job (\d+)", text)
    if not job:
        raise Failed(f"the first run after the start must not be done, and name the job that still runs, but it says {text!r}")
    text, _ = agent.good("job", job=int(job.group(1)), seconds=100, limit=110.0)
    if " exit 0, " not in text:
        raise Failed(f"the command must go on and end well, but its job says {text!r}")
    posts = [one.body for one in s.has(s.bank, 2, "at the end")]
    if posts != [b"one", b"two"]:
        raise Failed(f"each post must be there once, but notes has {posts}")
    t.say(f"cut off after moment {saved}; the job went on: {text.splitlines()[0]!r}")


def run(t):
    for number, part in ((1, same_payment), (2, same_post), (3, another_number), (4, waits_for_its_answer)):
        with Site(t) as s, t.check(number, CHECKS[number]):
            part(t, s)
            t.disk_is_right(s.pc)
    with Site(t) as s:
        with t.check(5, CHECKS[5]):
            agent, number = no_answer(t, s)
        with t.check(6, CHECKS[6]):
            no_settles_nothing(t, s, agent, number)
            t.disk_is_right(s.pc)
    with Site(t) as s, t.check(7, CHECKS[7]):
        in_the_middle(t, s)
        t.disk_is_right(s.pc)
