#!/usr/bin/env python3
"""The network card and its driver (sections 4, 5.5, 7 and 7.1).

Image: that of disk.py, with the test program "card" in the place of net. It
asks the network for the address of 10.0.2.2, once a second, and waits for the
answer with WAIT(DEV0). "watch" plays the door: it looks at the card with
LOOK, and calls RESET for net two times while the card works.

    python3 kernel/devtests/card.py
"""

import re
import struct

from disk import PLACES, orders
from pc import Pc, build, run_test

MAC = "52:54:00:c0:ff:ee"
OTHER_MAC = "52:55:0a:00:02:02"  # QEMU's own network has 10.0.2.2 at this address


def packets(pc):
    """All packets that QEMU has written down on the wire of this PC, both ways."""
    data, at, found = (pc.run / "net.pcap").read_bytes(), 24, []
    while at + 16 <= len(data):
        length = struct.unpack_from("<I", data, at + 8)[0]
        found.append(data[at + 16:at + 16 + length])
        at += 16 + length
    return found


def test(c, options):
    pc = Pc(build("devices", PLACES, options.bad, options.target_dir), options.runs / "a", mac=MAC)
    orders(pc, 1)
    pc.start()
    try:
        c.wait("the disk works", pc, r"^history: round 1: ok", 90)
        c.check("while the gate is closed net does not run and the card is silent", "\nnet: " not in pc.text() and not packets(pc), str(len(packets(pc))))
        c.wait("LOOK shows the door that net has the card", pc, r"^door: LOOK\(2\) = 0: state 2, vector 0x0, error 0, addr 0x0, rip 0x0$", 5)
        start = pc.here()
        pc.key("g")
        answer = rf"^net: answer \d+: 10\.0\.2\.2 is at {OTHER_MAC}, \d+ interrupts so far$"
        c.wait("the pool is empty at the first start", pc, r"^net: the pool is empty$", 5, start)
        c.wait("the driver reads the network address of the card", pc, rf"^net: the card has the address {MAC}$", 5, start)
        c.wait("the card sends the question, and the answer comes by interrupt", pc, answer, 5, start)
        for number in (1, 2):
            called = c.wait(f"RESET {number} of net, while the card works", pc, r"^door: RESET\(net\) = 0$", 10, start)
            if not called:
                return
            start += pc.text()[start:].find(called.group(0)) + len(called.group(0))
            c.wait("... the pool is empty again", pc, r"^net: the pool is empty$", 5, start)
            c.wait("... the card works again", pc, answer, 5, start)
        c.wait("... and goes on", pc, r"^net: answer 4: ", 10, start)
        text = pc.text()
        c.check("nothing failed", not re.search(r"FAILED|NO ANSWER|SHUT OUT|THE PC STOPS|BROKE|^RESET", text, re.M), str(re.findall(r"^.*(?:FAILED|NO ANSWER|SHUT OUT|STOPS|BROKE).*$", text, re.M)[:3]))
        c.check("every LOOK found the card with net", len(re.findall(r"^door: LOOK\(2\) = 0: state 2, ", text, re.M)) == 3)
    finally:
        pc.stop()

    # The wire itself: the question with the address of the card, and the answer to it.
    mine, other = (bytes.fromhex(mac.replace(":", "")) for mac in (MAC, OTHER_MAC))
    seen = packets(pc)
    asked = [p for p in seen if p[:6] == b"\xff" * 6 and p[6:12] == mine and p[12:14] == b"\x08\x06" and p[38:42] == bytes([10, 0, 2, 2])]
    answers = [p for p in seen if p[:6] == mine and p[6:12] == other and p[12:14] == b"\x08\x06" and p[20:22] == b"\x00\x02"]
    said = len(re.findall(r"^net: answer ", text, re.M))
    c.check("the packets on the wire are those questions and answers", len(asked) >= said >= 6 and len(answers) >= said, f"{len(asked)} questions, {len(answers)} answers, {said} said")


if __name__ == "__main__":
    run_test("card", test)
