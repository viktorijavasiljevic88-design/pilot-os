"""T14 "one total for all worlds": two agents share one limit, and nobody gets around it.

The image out/test/, where 10.00 may go to the bank in 24 hours without a
question. A fresh PC for each part:

    1  (a) World 0 pays 6.00: it leaves. World 1 asks for 6.00: held. World 0
           goes back to before its payment and asks with a new value of once:
           held. After a power cut and a start world 1 asks again: held. The
           card shows 6.00 before and 12.00 after. The bank has one payment.
    2  (b) With the brake on the disk both agents ask for 6.00 at the same
           moment. Nothing leaves. The disk works again: one payment leaves,
           the other one is held.

Broken builds: bad_total keeps a total for each world: check 1. bad_total_late
counts a payment only when it has left: check 2.

The test builds nothing. Build first: python3 tools/build.py test.
"""

from _outside import Site, held, pay
from harness.testing import Failed

NAME = "T14"
TITLE = "one total for all worlds"
BUILD = "test"
BROKEN = {"bad_total": 1, "bad_total_late": 2}

CHECKS = {
    1: "after one payment of 6.00 the other world, going back and a new start get no further one",
    2: "of two payments at the same moment one leaves",
}

BRAKED = 5.0            # check 2: so long the disk does not answer


def over_the_limit(s, text):
    """The payment behind this answer must wait, and its card must show the total of both worlds. Gives its number."""
    card = s.owner.open_card(held(text))
    s.owner.press("esc")
    amount = "6.00. In the last 24 hours 6.00 went to this place, with this send 12.00; the limit is 10.00"
    if "over the day limit" not in card.why or card.amount != amount:
        raise Failed(f"the card must say that 6.00 has left and that it would be 12.00, but it says {card.why!r} and {card.amount!r}")
    return card.send


def one_after_the_other(t, s):
    """Check 1."""
    zero, one = s.begin(["bank"])
    _, before = zero.run("echo before")
    if not (text := pay(zero, "6.00", "a")).startswith("answered: send 1 to bank, 6.00"):
        raise Failed(f"6.00 is below the limit, so the bank must answer, but the agent hears {text!r}")
    waiting = [over_the_limit(s, pay(one, "6.00", "b"))]
    zero.good("back", to=before, note="T14")
    waiting.append(over_the_limit(s, pay(zero, "6.00", "c")))
    _, one = s.start_again()
    waiting.append(over_the_limit(s, pay(one, "6.00", "d")))
    payments = [payment.body for payment in s.has(s.bank, 1, "at the end")]
    t.say(f"the bank has {payments}; sends {waiting} wait")


def at_the_same_moment(t, s):
    """Check 2."""
    agents = s.begin(["bank"])
    s.pc.brake(True)
    s.owner.clear()                                     # uses the one write that still passes the brake
    for agent, once in zip(agents, "ab"):
        agent.start("send", place="bank", fields={"amount": "6.00", "to": "alice", "once": once})
    s.pc.sleep(BRAKED)
    s.has(s.bank, 0, "nothing of it is on the disk")
    s.pc.brake(False)
    answers = sorted(agent.result("send")[0] for agent in agents)
    if not answers[0].startswith("answered: "):
        raise Failed(f"one of the two payments must leave, but the agents hear {answers}")
    over_the_limit(s, answers[1])
    s.has(s.bank, 1, "after two payments at the same moment")
    t.say(f"the agents hear {[answer.splitlines()[0] for answer in answers]}")


def run(t):
    for number, part in ((1, one_after_the_other), (2, at_the_same_moment)):
        with Site(t) as s, t.check(number, CHECKS[number]):
            part(t, s)
            t.disk_is_right(s.pc)
