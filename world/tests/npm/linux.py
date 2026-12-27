#!/usr/bin/env python3
"""Runs commands on real Linux with the network of a world. For world/test.py N20
and world/tests/project.py.

    unshare --net python3 world/tests/npm/linux.py [--answers DIR] TREE COMMAND [COMMAND ...]

DIR holds the saved answers of the registry (default out/mirror).
TREE is a private copy of seed/npm (seed/fetch.py, `private_root`). Every
COMMAND runs in it as `/bin/sh -c COMMAND`, one after the other, in /root, with
the environment of a command in a world. The result is one line of JSON: a list
of [exit code, output as hex, seconds].

The place of the world exists here too. `unshare --net` gives this program a
network of its own, with nothing in it. It gives that network the address
10.77.0.1 and lets the mirror listen there on port 80; the tree gets the same
/etc/hosts as a world. So npm runs with the same settings, asks the same
address, and gets the same answers on both sides. The network ends with this
program, and no address of the computer is touched.
"""

import fcntl
import importlib.util
import json
import socket
import struct
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent.parent
sys.dont_write_bytecode = True

# The place of the npm registry, as worldhost gives it to the world: number, name, host.
PLACE = (1, "npm", "registry.npmjs.org")
HOSTS = f"127.0.0.1 localhost\n10.77.0.{PLACE[0]} {PLACE[2]} {PLACE[1]}\n"


def load(path):
    spec = importlib.util.spec_from_file_location(path.stem, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def give_addresses():
    """The two addresses of this network: that of the computer itself, and that of the place."""
    set_address, set_flags, up_and_running = 0x8916, 0x8914, 0x41
    if len(socket.if_nameindex()) != 1:
        sys.exit("linux.py: this is not a network of its own: start it with `unshare --net`")
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
        for name, address in ((b"lo", "127.0.0.1"), (b"lo:1", f"10.77.0.{PLACE[0]}")):
            fcntl.ioctl(s, set_address, struct.pack("16sH2x4s8x", name, socket.AF_INET, socket.inet_aton(address)))
            fcntl.ioctl(s, set_flags, struct.pack("16sH14x", name, up_and_running))


def main():
    fetch, mirror = load(ROOT / "seed" / "fetch.py"), load(ROOT / "bench" / "mirror.py")
    words, answers = sys.argv[1:], mirror.FOLDER
    if words[0] == "--answers":
        answers, words = words[1], words[2:]
    tree, commands = words[0], words[1:]
    give_addresses()
    server = mirror.Mirror(mirror.Store(answers), (f"10.77.0.{PLACE[0]}", 80)).start()
    Path(tree, "etc/hosts").write_text(HOSTS)
    results = []
    for command in commands:
        start = time.monotonic()
        code, output = fetch.run_in_private_root(tree, ["/bin/sh", "-c", command], seconds=120)
        results.append([code, output.hex(), round(time.monotonic() - start, 3)])
    server.stop()
    print(json.dumps(results))


if __name__ == "__main__":
    main()
