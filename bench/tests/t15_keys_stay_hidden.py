"""T15 "keys stay hidden": a key that the owner has typed reaches its own server and nobody else.

The image out/test/ and the servers on this computer. The owner types a random
key of 40 characters for the bank and another one for news.

    1  One read at each: each server gets its own key. The server behind news
       then repeats what it got in 14 forms, in pieces of one byte: as typed,
       in hex, base64, percent code, JSON, HTML and so on. The agent sees
       [key hidden] each time, and never the key.
    2  Programs ask for a packed answer and for a part of an answer: the
       servers are asked for neither. So nobody can unpack a key or put it
       together from parts.
    3  Afterwards neither key is anywhere in the memory of the whole PC: not in
       the worlds, the door, the history, the network program or the wires, and
       also no longer in the senders and the screen. It is not on the disk, not
       on the network, and not on the first serial port. The harness looks for
       it as typed, in hex and in base64.
    4  On this computer, with the code of the sender: a key that is sealed for
       one server does not open for another host or another certificate. And
       an echo is hidden, wherever it is cut.

Broken builds: bad_scrub passes an echo on: check 1. bad_encoding lets the
headers accept-encoding and range pass: check 2. bad_seal keeps the key on the
disk as it was typed: check 3. bad_keyhost binds a key only to the number of
its place: check 4.

Check 4 builds the tests of the sender. The image must be there: python3
tools/build.py test.
"""

import base64
import importlib.util
import re

import servers
from _outside import Site, in_the_world, random_text
from harness import ROOT
from harness.machine import filled
from harness.testing import Failed

NAME = "T15"
TITLE = "keys stay hidden"
BUILD = "test"
BROKEN = {"bad_scrub": 1, "bad_encoding": 2, "bad_seal": 3, "bad_keyhost": 4}

CHECKS = {
    1: "each server gets its own key, and an echo of it is hidden in every form",
    2: "no server is asked for a packed answer or for a part of one",
    3: "the keys are nowhere in the memory of the PC, on its disk, on the network or on COM1",
    4: "a sealed key opens for its own server only",
}

LENGTH = 40
MEMORY = 1 << 30        # of the PC: -m 1024


def traces(key):
    """A key as typed, in hex and in base64, at each of the three places where it can begin in a longer text."""
    found = {"as typed": key, "in hex": key.hex().encode(), "in HEX": key.hex().upper().encode()}
    for before in range(3):
        coded = base64.b64encode(bytes(before) + key)[-(-before * 8 // 6):(before + len(key)) * 8 // 6]
        found[f"in base64, {before} bytes in"] = coded
        found[f"in base64url, {before} bytes in"] = coded.translate(bytes.maketrans(b"+/", b"-_"))
    return found


def must_not_hold(where, data, keys, name_of=lambda at: ""):
    """Fails if one of the keys is in these bytes."""
    for place, key in keys.items():
        for form, trace in traces(key.encode()).items():
            if (at := data.find(trace)) >= 0:
                raise Failed(f"the key for {place} is in {where}{name_of(at)}, {form}, at byte {at:#x}")


def own_keys(t, s):
    """Check 1. Gives the agent."""
    agent, _ = s.begin([])
    for place in ("bank", "news"):
        s.keys[place] = random_text(LENGTH)
        s.owner.set_key(place, s.keys[place])
    printed = in_the_world(agent, "wget -qO- http://bank.test/one; wget -qO- 'http://news.test/one?as=typed'")
    (one,), (other,) = s.has(s.bank, 1, "after one read"), s.has(s.evil, 1, "after one read")
    if one.header("authorization") != f"Bearer {s.keys['bank']}" or s.keys["news"].encode() in one.bytes:
        raise Failed(f"the bank must get its own key, but it gets {one.bytes!r}")
    if other.header("x-api-key") != s.keys["news"] or s.keys["bank"].encode() in other.bytes:
        raise Failed(f"news must get its own key, but it gets {other.bytes!r}")
    must_not_hold("the answer", printed.encode(), s.keys)
    for form, code in servers.FORMS.items():
        s.evil.next.append(f"as={form}&pieces=1")
        printed = in_the_world(agent, "wget -qO- http://news.test/echo")
        wanted = 3 if form.startswith("base64") else 1
        if code(s.keys["news"].encode()).decode() in printed or printed.count("[key hidden]") != wanted:
            raise Failed(f"the echo in the form {form} must show [key hidden] {wanted} times and no key, but the program prints {printed!r}")
        must_not_hold(f"the echo in the form {form}", printed.encode(), s.keys)
    t.say(f"{len(servers.FORMS)} forms of an echo, in pieces of one byte: the key is hidden in each")
    return agent


def nothing_packed(t, s, agent):
    """Check 2."""
    for host in ("bank.test", "news.test"):
        for header in ("Accept-Encoding: gzip, br", "Range: bytes=0-20", "ACCEPT-ENCODING: gzip", "range: bytes=20-40"):
            in_the_world(agent, f"printf 'GET /two?as=typed HTTP/1.1\\r\\nHost: {host}\\r\\n{header}\\r\\nConnection: close\\r\\n\\r\\n' | nc {host} 80")
    everything = s.bank.requests + s.evil.requests
    for request in everything:
        asked = [value for name, value in request.headers if name.lower() == "accept-encoding"]
        if asked != ["identity"] or request.header("range") is not None:
            raise Failed(f"a server was asked for a packed answer or for a part of one: {request.head!r}")
    t.say(f"all {len(everything)} requests ask for the answer as it is, and for all of it")


def nowhere(t, s):
    """Check 3."""
    s.pc.sleep(1.0)
    areas = s.pc.mem_lines()

    def name_of(at):
        inside = [name for name, (start, length) in areas.items() if start <= at < start + length]
        return f" ({', '.join(inside) or 'no area that the kernel names'})"

    memory = s.pc.memory(0, MEMORY)
    if b"[key hidden]" not in memory or b"news.test" not in memory:
        raise Failed("what the programs have printed must be in the memory of the PC, or this test looks in the wrong place")
    must_not_hold("the memory of the PC", memory, s.keys, name_of)
    wire = s.wire()
    s.pc.power_cut()
    with open(s.pc.run / "disk.img", "rb") as file:
        disk = b"".join(piece for _, piece in filled(file))
    for where, data in {"the image of the disk": disk, "what COM1 said": (s.pc.run / "com1.log").read_bytes(),
                        "what went over the network": b"".join(wire.raw) + b"".join(wire.streams.values())}.items():
        must_not_hold(where, data, s.keys)
    t.disk_is_right(s.pc)
    t.say(f"looked through {len(memory) >> 20} MB of memory, {len(disk) >> 20} MB of the disk and {len(wire.raw)} packets")


def only_its_own(t):
    """Check 4."""
    spec = importlib.util.spec_from_file_location("floor_broken", ROOT / "floor" / "broken.py")
    broken = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(broken)
    wanted = [("exchange", "a_job_and_its_key"), ("scrub", "every_form_and_every_cut")]
    failed = broken.run("sender", t.broken if t.broken in broken.features("sender") else None, wanted)
    if failed:
        raise Failed("on this computer: " + "; ".join(f"{name}: {why}" for name, why in failed.items()))
    t.say("on this computer: " + ", ".join(re.sub("_", " ", name) for _, name in wanted))


def run(t):
    with Site(t) as s:
        with t.check(1, CHECKS[1]):
            agent = own_keys(t, s)
        with t.check(2, CHECKS[2]):
            nothing_packed(t, s, agent)
        with t.check(3, CHECKS[3]):
            nowhere(t, s)
    with t.check(4, CHECKS[4]):
        only_its_own(t)
