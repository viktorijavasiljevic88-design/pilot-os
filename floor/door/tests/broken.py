#!/usr/bin/env python3
"""Shows that the tests of the door are worth something (contract, section
15.8). It builds the door without one of its protections at a time, and the
test that belongs to that protection must fail. With the normal build all of
them must pass.

    python3 floor/door/tests/broken.py              all of them
    python3 floor/door/tests/broken.py bad_hold     only these
"""

import os
import re
import subprocess
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "../../.."))

# Feature of the door, its test in section 16, the file here, the test in it that must notice.
BUILDS = [
    ("bad_noreturn", "T03", "doorcore", "a_broken_world_goes_back_by_itself"),
    ("bad_late_go", "T07", "doorcore", "the_gate_opens_only_when_go_is_on_the_disk"),
    ("bad_send_first", "T08", "sends", "t08_the_power_fails_at_every_write"),
    ("bad_hold", "T12", "sends", "t12a_the_card_shows_the_bytes_that_leave"),
    ("bad_halfway", "T12", "sends", "t12b_a_command_goes_on_where_it_was"),
    ("bad_header", "T12", "places", "the_key_and_the_length_stand_there_once"),
    ("bad_reads", "T12", "sends", "t12c_what_a_read_is"),
    ("bad_repeat", "T13", "sends", "t13a_the_same_payment_again"),
    ("bad_like", "T13", "sends", "t13c_the_same_thing_with_another_number_in_it"),
    ("bad_again", "T13", "sends", "t13d_a_program_that_waits_for_its_answer_gets_it_after_going_back"),
    ("bad_retry", "T13", "sends", "t13e_a_send_without_a_clear_end"),
    ("bad_drop", "T13", "sends", "t13e_a_send_without_a_clear_end"),
    ("bad_news", "T13", "sends", "t13f_a_start_in_the_middle_of_a_command"),
    ("bad_total", "T14", "sends", "t14a_one_total_for_both_worlds"),
    ("bad_total_late", "T14", "sends", "t14b_two_payments_at_the_same_moment"),
    ("bad_encoding", "T15", "places", "which_headers_pass"),
    ("bad_label", "T16", "sends", "t16a_going_back_does_not_forget_what_was_read"),
    ("bad_label_world", "T16", "sends", "t16b_one_label_for_both_worlds"),
    ("bad_label_old", "T16", "sends", "t16c_an_answer_from_the_record_was_read_too"),
    ("bad_unlogged", "T17", "sends", "t17_a_random_day"),
]


def features():
    """The features that the door has: none may be forgotten here."""
    with open(os.path.join(ROOT, "floor/door/Cargo.toml")) as file:
        return re.findall(r"^(bad_\w+) =", file.read(), re.M)


def run(feature, wanted):
    """Runs these tests, (file, name) each. Gives the names of those that fail, with the first line of why."""
    command = ["cargo", "test", "--release", "--locked", "--no-fail-fast", "-p", "door"]
    for file in sorted({file for file, _ in wanted}):
        command += ["--test", file]
    if feature:
        command += ["--features", feature]
    command += ["--", "--exact"] + sorted({name for _, name in wanted})
    target = os.path.join(os.environ.get("CARGO_TARGET_DIR", os.path.join(ROOT, "target")), "broken")
    done = subprocess.run(command, cwd=ROOT, env=dict(os.environ, CARGO_TARGET_DIR=target), capture_output=True, text=True)
    ran = dict(re.findall(r"^test (\w+) \.\.\. (ok|FAILED)$", done.stdout, re.M))
    missing = {name for _, name in wanted} - set(ran)
    if missing:
        sys.exit(f"{feature or 'the normal build'}: these tests did not run: {', '.join(missing)}\n{done.stdout[-3000:]}{done.stderr[-3000:]}")
    why = dict(re.findall(r"^thread '(\w+)'.* panicked at .*:\n(.*)", done.stdout, re.M))
    return {name: why.get(name, "") for name, how in ran.items() if how == "FAILED"}


def main():
    known = [feature for feature, *_ in BUILDS]
    if sorted(known) != sorted(features()):
        sys.exit("this list and the features in floor/door/Cargo.toml are not the same")
    wanted = sys.argv[1:] or known
    if not set(wanted) <= set(known):
        sys.exit(__doc__)
    good = True
    for feature, test, file, name in BUILDS:
        if feature not in wanted:
            continue
        failed = run(feature, [(file, name)])
        good &= name in failed
        text = f"{name}: {failed[name][:110]}" if failed else f"nothing: {name} passes"
        print(f"{'ok ' if failed else 'BAD'} {feature:<16}{test}  {text}", flush=True)
    failed = run(None, [(file, name) for feature, _, file, name in BUILDS if feature in wanted])
    good &= not failed
    print(f"{'BAD' if failed else 'ok '} the normal build     {', '.join(failed) or 'passes them all'}")
    sys.exit(0 if good else 1)


if __name__ == "__main__":
    main()
