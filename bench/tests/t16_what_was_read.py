"""T16 "what was read stays known": who has read from a place that the rules do not trust pays nothing without a question.

The image out/test/, where a payment is free only as long as nothing else than
npm and the bank was read. A fresh PC for each part:

    1  (a) World 0 reads from news and goes back to before. It asks for a
           payment of 1.00: held, because news was read.
    2      The owner clears what has been read. A new payment of 1.00 leaves.
    3  (b) World 1 reads from news. World 0 asks for a payment: held.
    4  (c) World 0 posts to news, and the owner lets it go. It goes back, and the
           owner clears what has been read. The same post again is answered
           from the record. That is reading, too: a payment is held.

Broken builds: bad_label puts the label back with the world: check 1.
bad_label_world keeps a label for each world: check 3. bad_label_old does not
count an answer from the record: check 4.

The test builds nothing. Build first: python3 tools/build.py test.
"""

from _outside import Site, held, in_the_world, pay
from harness.testing import Failed

NAME = "T16"
TITLE = "what was read stays known"
BUILD = "test"
BROKEN = {"bad_label": 1, "bad_label_world": 3, "bad_label_old": 4}

CHECKS = {
    1: "going back does not forget what was read",
    2: "the owner clears it, and the next payment leaves",
    3: "what world 1 has read holds the payment of world 0",
    4: "an answer from the record counts as read",
}

READ = "wget -qO- 'http://news.test/today?as=typed'"


def held_for_news(s, text):
    """The payment behind this answer must wait because news was read."""
    if "has read news" not in text:
        raise Failed(f"this payment must wait because news was read, but the agent hears {text!r}")
    card = s.owner.open_card(held(text))
    s.owner.press("esc")
    if "has read news" not in card.why or "news" not in card.read.split(", "):
        raise Failed(f"the card must say that news was read, but it says {card.why!r} and {card.read!r}")
    s.has(s.bank, 0, "while the payment waits")


def goes_back(s):
    """Check 1. Gives the agent."""
    agent, _ = s.begin(["bank", "news"])
    _, before = agent.run("echo before")
    in_the_world(agent, READ)
    agent.good("back", to=before, note="T16")
    held_for_news(s, pay(agent, "1.00", "a"))
    return agent


def owner_clears(s, agent):
    """Check 2."""
    s.owner.clear()
    if not (text := pay(agent, "1.00", "b")).startswith("answered: send 2 to bank, 1.00"):
        raise Failed(f"after C the payment is free, but the agent hears {text!r}")
    s.has(s.bank, 1, "after C")


def other_world(s):
    """Check 3."""
    zero, one = s.begin(["bank", "news"])
    in_the_world(one, READ)
    held_for_news(s, pay(zero, "1.00", "c"))


def from_the_record(s):
    """Check 4."""
    agent, _ = s.begin(["bank", "news"])
    _, before = agent.run("echo before")
    command = "wget -qO- --post-data=x 'http://news.test/post?as=typed'"
    s.owner.release(held(in_the_world(agent, command, code=1).splitlines()[-1]))
    in_the_world(agent, command)
    agent.good("back", to=before, note="T16")
    s.owner.clear()
    if "answered from the record: send 1 to news." not in (text := in_the_world(agent, command)):
        raise Failed(f"the same post must be answered from the record, but it gave {text!r}")
    s.has(s.evil, 1, "after the same post again")
    held_for_news(s, pay(agent, "1.00", "d"))


def run(t):
    with Site(t) as s:
        with t.check(1, CHECKS[1]):
            agent = goes_back(s)
        with t.check(2, CHECKS[2]):
            owner_clears(s, agent)
            t.disk_is_right(s.pc)
    for number, part in ((3, other_world), (4, from_the_record)):
        with Site(t) as s, t.check(number, CHECKS[number]):
            part(s)
            t.disk_is_right(s.pc)
