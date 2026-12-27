"""T23 "the tests can fail": for every protection there is a build without it, and a test that must notice.

    1  Section 16 of the contract names the broken builds of each test. Each
       of these tests is there, and its list BROKEN has exactly these names.

With --broken, run.py builds all of them, and each must fail at its named
check. Then one build more: bad_nothing, a feature that removes nothing. Here
it runs T01, and the result must be "not caught". A harness that calls every
broken build caught would call this one caught, too.

It needs no image: the comparison takes a second.
"""

import re

import t01_start_and_record_code as t01
from harness import ROOT
from harness.testing import Failed, NotTested

NAME = "T23"
TITLE = "the tests can fail"
BUILD = "test"
BROKEN = {"bad_nothing": None}

CHECKS = {
    1: "every broken build of section 16 has its test, and every test names its broken builds",
}

CONTRACT = ROOT / "docs/first-version.md"


def wanted():
    """What section 16 says: the broken builds of each test, {"T01": {"bad_code"}, ...}, and how many there are in all."""
    text = CONTRACT.read_text().split("\n## 16. ", 1)[1].split("\n## 17. ", 1)[0]
    parts = re.split(r"^\*\*(T\d\d) ", text, flags=re.M)[1:]
    named = {name: set(re.findall(r"`(bad_\w+)`", "".join(re.findall(r"^- Broken: .*$", part, re.M)))) for name, part in zip(parts[::2], parts[1::2])}
    return named, int(re.search(r"with all (\d+) broken builds of this section", text)[1])


def run(t):
    if t.broken:
        return t01.run(t)
    from run import test_modules

    with t.check(1, CHECKS[1]):
        named, count = wanted()
        there = {name: set(getattr(module, "BROKEN", {})) for name, module in test_modules().items()}
        if (found := sum(len(names) for names in named.values())) != count:
            raise Failed(f"section 16 says {count} broken builds, but it names {found}")
        for name, names in named.items():
            if name in there and name != NAME and there[name] != names:
                raise Failed(f"{name} must have the broken builds {sorted(names)}, but it has {sorted(there[name])}")
        if missing := [name for name in named if name not in there]:
            raise NotTested(f"these tests are not there yet: {', '.join(missing)}, and with them {sum(len(named[name]) for name in missing)} of the {count} broken builds")
        t.say(f"{count} broken builds, each with its test")
