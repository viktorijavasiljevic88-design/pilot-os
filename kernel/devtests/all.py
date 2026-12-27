#!/usr/bin/env python3
"""Runs the kernel's own tests, one after another.

    python3 kernel/devtests/all.py              every test on the normal build
    python3 kernel/devtests/all.py gate calls   only these
    python3 kernel/devtests/all.py --broken     every broken build: its test must
                                                fail, and at the check named here

A test proves something only if it fails without the protection (contract,
section 15.8). So each `bad_...` feature of the boot program and the kernel
has a line below: the test that must catch it, and the first check that
must fail. A broken build that fails somewhere else counts as not tested.
"""

import argparse
import re
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent

TESTS = ["hello", "nine", "boot_refuses", "gate", "sched", "calls", "attacks", "stress", "stop", "reset", "idle", "com", "worlds",
         "disk", "card", "fence", "kernel_refuses", "left_on"]

BROKEN = [
    ("bad_nofence_ok", "boot_refuses", "without an IOMMU: the boot program refuses"),
    ("bad_stop_forget", "gate", "no tick before G"),
    ("bad_stop_net", "gate", "no tick before G"),
    ("bad_late_go", "gate", "a late GO does not open the gate"),
    ("bad_copy", "calls", "the PC did not stop"),
    ("bad_compat", "attacks", "priv: every attempt ends as it must"),
    ("bad_tick", "idle", "a waiting PC uses little processor time"),
    ("bad_fence", "fence", "the memory there is unchanged, and its bytes are not on the wire"),
    ("bad_nofence_ok", "kernel_refuses", "a card that goes around the IOMMU: the PC stops and says why"),
]


def run(test, extra):
    began = time.time()
    done = subprocess.run([sys.executable, str(HERE / f"{test}.py"), *extra], capture_output=True, text=True)
    return done.returncode, done.stdout + done.stderr, time.time() - began


def main():
    parser = argparse.ArgumentParser(description="Runs the kernel's own tests.")
    parser.add_argument("tests", nargs="*", metavar="TEST", help="default: all of " + " ".join(TESTS))
    parser.add_argument("--broken", action="store_true", help="run every broken build; each must fail at its named check")
    parser.add_argument("--target-dir", metavar="DIR", help="where cargo keeps its files")
    options = parser.parse_args()
    extra = ["--target-dir", options.target_dir] if options.target_dir else []
    bad = False

    if not options.broken:
        for test in options.tests or TESTS:
            code, output, seconds = run(test, extra)
            print(output.rstrip().split("\n")[-1] + f"   [{seconds:.0f} s]", flush=True)
            if code != 0:
                bad = True
                print(output)
    else:
        for feature, test, check in BROKEN:
            if options.tests and feature not in options.tests and test not in options.tests:
                continue
            code, output, seconds = run(test, ["--bad", feature, *extra])
            failed = re.search(r"FAILED at: (.*)$", output.rstrip().split("\n")[-1])
            first = failed.group(1).split("; ")[0] if failed else None
            if code != 0 and first == check:
                print(f"{feature}: caught by {test} at \"{check}\"   [{seconds:.0f} s]", flush=True)
            else:
                bad = True
                what = "NOT CAUGHT: the test passed" if code == 0 else f"failed at another check: {first!r}"
                print(f"{feature}: {what}. Expected {test} to fail at \"{check}\"   [{seconds:.0f} s]", flush=True)
                print(output)
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
