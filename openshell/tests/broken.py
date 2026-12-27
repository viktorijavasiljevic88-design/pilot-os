#!/usr/bin/env python3
"""Shows that the tests are worth something. It leaves out one protection at a
time, and the test that belongs to it must fail. With all of them in place it
must pass.

    python3 tests/broken.py              all of them
    python3 tests/broken.py bad_twice    only this one
"""

import pathlib
import re
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent.parent

# Feature, the file in tests/, the test in it that must notice.
BROKEN = [
    ("bad_twice", "door", "one_yes_lets_one_request_go"),
    ("bad_early", "talk", "the_owner_sees_everything_and_one_yes_is_one_request"),
    ("bad_unclear", "door", "without_an_answer_a_repeat_waits_even_where_sending_is_free"),
    ("bad_escape", "show", "rows_stand_for_exactly_one_request"),
    ("bad_amount", "rules", "an_amount_that_two_servers_could_read_differently_is_none"),
    ("bad_digits", "talk", "the_owner_sees_everything_and_one_yes_is_one_request"),
    ("bad_hidden", "talk", "reads_go_and_what_cannot_be_shown_does_not"),
]


def run(test, *more):
    """Runs one test. Gives True if it passes, and the first line of why not."""
    file, name = test
    command = ["cargo", "test", "--locked", "--test", file, *more, "--", "--exact", name]
    done = subprocess.run(command, cwd=HERE, capture_output=True, text=True)
    text = done.stdout + done.stderr
    if f"test {name} ... ok" in text and done.returncode == 0:
        return True, ""
    if f"test {name} ... FAILED" not in text:
        sys.exit(f"{' '.join(command)}\ndid not run:\n{text[-3000:]}")
    why = re.search(r"panicked at .*\n(.*)", text)
    return False, why.group(1) if why else ""


def main():
    known = set(re.findall(r"^(bad_\w+) =", (HERE / "Cargo.toml").read_text(), re.M))
    if known != {name for name, *_ in BROKEN}:
        sys.exit("Cargo.toml and this list do not name the same features")
    wanted = [one for one in BROKEN if not sys.argv[1:] or one[0] in sys.argv[1:]]
    wrong = 0
    for test in sorted({tuple(one[1:]) for one in wanted}):
        passed, why = run(test)
        print(f"{'ok' if passed else 'WRONG'}: {test[1]} passes with nothing left out {why}", flush=True)
        wrong += not passed
    for name, *test in wanted:
        passed, why = run(test, "--features", name)
        print(f"{'WRONG: nobody noticed' if passed else 'ok: noticed'} {name}: {test[1]}: {why[:150]}", flush=True)
        wrong += passed
    print(f"{len(wanted) - wrong} of {len(wanted)} were noticed" if not wrong else f"{wrong} WRONG")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
