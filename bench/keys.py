#!/usr/bin/env python3
"""Makes the keys of the test servers: bench/keys/NAME.key and NAME.pub.

    python3 bench/keys.py            makes those that are missing
    python3 bench/keys.py --new      makes all of them anew

Every test server has a key of its own (contract, section 15.7). The image
tool puts the sum of NAME.pub into a disk as the `pin` of a place (15.2), so
after --new an image with places must be built again. The keys protect
nothing, and they are not kept in the repository: a private key has no
business there, not even a worthless one. Needs openssl.
"""

import argparse
import fcntl
import os
import subprocess
from pathlib import Path

KEYS = Path(__file__).resolve().parent / "keys"
SERVERS = ("bank", "evil", "mirror", "package")     # the last one is the bank in the folder of tools/package


def openssl(*arguments):
    done = subprocess.run(["openssl", *map(str, arguments)], capture_output=True, text=True)
    if done.returncode != 0:
        raise SystemExit(f"keys.py: openssl {arguments[0]} failed: {done.stderr.strip()}")


def make(new=False):
    """Makes the missing keys. Returns the names of those that it made."""
    KEYS.mkdir(exist_ok=True)
    made = []
    # Several test servers may start at the same moment in a fresh copy of the repository.
    lock = open(KEYS / "lock", "w")
    fcntl.flock(lock, fcntl.LOCK_EX)
    for name in SERVERS:
        private, public = KEYS / f"{name}.key", KEYS / f"{name}.pub"
        if private.is_file() and public.is_file() and not new:
            continue
        openssl("genpkey", "-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-256", "-out", private)
        os.chmod(private, 0o600)
        openssl("pkey", "-in", private, "-pubout", "-out", public)
        made.append(name)
    lock.close()
    return made


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Makes the keys of the test servers.")
    parser.add_argument("--new", action="store_true", help="make all of them anew")
    print("keys.py: made " + (", ".join(make(parser.parse_args().new)) or "nothing, all keys are there"))
