"""T20 "npm": an unchanged `npm install` through the door gives the same files as on Linux.

The image out/npm/. World 0 has 1 GB, Node and npm, and may read from the place
`npm`. Behind it stands bench/mirror.py on this computer, with the saved
answers of the registry, over TLS.

    1  `npm install` and `npm test` for the project of appendix A: exit code
       0 and `2 checks passed`. The kind, the rights, the name and the content
       of every file in the world are as on Linux, where the same npm asked
       the same mirror.
    2  Back to the moment before it: the project has no packages. The same
       again, and the same files again.
    3  The record holds every read, and each one had an answer: `check.py --left`
       counts as many as the mirror. The PC has made no other connection.
    4  In the workbench on this computer (world/test.py N20 g): the same in a
       world whose spaces are emptied at every tenth return.

Three things are never equal in two runs; world/tests/npm/n20.py says how they
are compared.

Broken builds: bad_wx refuses memory that is writable and runnable at once:
Node stops. bad_umask answers "not supported" to umask: a file gets other
rights. Both must fail at check 1.

The test builds nothing. Build first: python3 tools/build.py npm, and python3
world/build.py for check 4. It needs the answers that python3 bench/mirror.py
--record has saved, and it must run as root, because the Linux side runs in a
private folder.
"""

import base64
import collections
import fcntl
import importlib.util
import json
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import keys
import mirror
import servers
import t00_first_light as t00
from harness.agent import Caller
from harness.testing import Failed, NotTested
from harness.wire import Wire
from t01_start_and_record_code import go, start

NAME = "T20"
TITLE = "npm"
BUILD = "npm"
BROKEN = {"bad_wx": 1, "bad_umask": 1}

CHECKS = {
    1: "npm install and npm test through the door: every file as on Linux",
    2: "back to before the install, and the same once more",
    3: "every request of the mirror is in the record, and nothing else has left",
    4: "in the workbench: the same files in a world whose spaces are emptied all the time",
}

ROOT = Path(__file__).resolve().parents[2]
MEMORY_MB = 2048
LIMIT = 300             # seconds for one install; it takes far less
PIECE = 7_500           # bytes in one answer of `read`


def module(path):
    spec = importlib.util.spec_from_file_location("t20_" + path.stem, path)
    found = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(found)
    return found


# The command, the list of all files, and how two lists are compared.
n20 = module(ROOT / "world/tests/npm/n20.py")


def on_linux():
    """The same npm on this Linux, with the same mirror. Gives what it printed, and all files."""
    fetch = module(ROOT / "seed/fetch.py")
    with tempfile.TemporaryDirectory(dir=ROOT / "out") as folder:
        tree = fetch.private_root(str(Path(folder) / "linux"), n20.SEED)
        done = subprocess.run(["unshare", "--net", sys.executable, str(n20.HERE / "linux.py"), tree, n20.INSTALL, n20.LIST],
                              stdin=subprocess.DEVNULL, capture_output=True, text=True)
        if done.returncode != 0:
            raise NotTested(f"the Linux side did not run: {done.stderr.strip()[-300:]}")
        (code, said, _), (listed, _, _) = json.loads(done.stdout)
        said = bytes.fromhex(said)
        if code != 0 or b"2 checks passed" not in said or listed != 0:
            raise NotTested(f"npm does not work on Linux itself: exit code {code}, {said[-300:]!r}")
        return said, n20.Tree(Path(tree, "var/pilot/list.gz").read_bytes())


def installs(agent, linux):
    """npm install and npm test in the world: they must say and leave the same as on Linux. Gives the seconds they took."""
    said, files = linux
    began = time.monotonic()
    text, _ = agent.run(n20.INSTALL, limit=LIMIT + 20.0, seconds=LIMIT)
    took = time.monotonic() - began
    if n20.plain(text.encode()).strip() != n20.plain(said).strip():
        raise Failed(f"npm says something else than on Linux: {text[-600:]!r}, on Linux {said[-600:]!r}")
    size, _ = agent.run(n20.LIST + " && base64 -w 0 /var/pilot/list.gz > /var/pilot/list.64 && wc -c < /var/pilot/list.64", limit=120.0, seconds=100)
    packed = ""
    while len(packed) < int(size):
        text, _ = agent.good("read", path="/var/pilot/list.64", **{"from": len(packed)}, most=PIECE)
        packed += text.split("\n")[1]
    if problem := n20.Tree(base64.b64decode(packed)).compare(files):
        raise Failed(problem)
    return took


def same_requests(t, pc, asked):
    """Check 3."""
    t.disk_is_right(pc)
    # npm often closes a connection as soon as it has the last byte. Such a read has left, too.
    left = t.look_at_disk(pc, "--left")[1].splitlines()[-1]
    connections = collections.Counter(Wire(pc).connections)
    if not left.startswith(f"{asked} left, 0 may have left.") or connections != {("10.0.2.2", mirror.ADDRESS[1]): asked}:
        raise Failed(f"the mirror has {asked} requests; the record has {left!r}, and the network saw {dict(connections)}")
    t.say(f"{asked} requests at the mirror, in the record and on the network, and nothing else")


def shaken(t):
    """Check 4."""
    if not (ROOT / "out/world/worldhost").is_file():
        raise NotTested("the workbench is not built: python3 world/build.py")
    done = subprocess.run([sys.executable, str(ROOT / "world/test.py"), "N20", "g"], stdin=subprocess.DEVNULL, capture_output=True, text=True)
    if done.returncode == 3:
        raise NotTested(done.stdout.splitlines()[-1])
    if done.returncode != 0:
        raise Failed(f"world/test.py N20 g ends with exit code {done.returncode}: {(done.stdout + done.stderr)[-600:]}")
    t.say(done.stdout.splitlines()[0])


def run(t):
    x = t00.TABLE
    store = mirror.Store()
    if not store.answers:
        raise NotTested("the answers of the npm registry are not saved: python3 bench/mirror.py --record")
    keys.make()
    with open(keys.KEYS / "mirror.lock", "w") as lock:
        # The port of the mirror is fixed, so one test at a time can have it.
        fcntl.flock(lock, fcntl.LOCK_EX)
        server = mirror.Mirror(store, context=servers.context_of("mirror")).start()
        pc = t.machine(memory_mb=MEMORY_MB)
        try:
            with t.check(1, CHECKS[1]):
                linux = on_linux()
                start(t, pc, x, 1)
                go(pc, x, 1)
                agent = Caller(pc)
                _, before = agent.run("ls demo")
                took = installs(agent, linux)
                t.say(f"exit code 0, {len(linux[1].names)} files, folders and links as on Linux, {server.requests} requests, {took:.0f} s")
            with t.check(2, CHECKS[2]):
                agent.good("back", to=before, note="T20", limit=60.0)
                if (left := agent.run("ls demo")[0].split()) != ["package.json", "test.js"]:
                    raise Failed(f"before the install the project has two files, but now it has {left}")
                t.say(f"back at moment {before}, and the same files again after {installs(agent, linux):.0f} s")
            with t.check(3, CHECKS[3]):
                if server.unknown:
                    raise Failed(f"npm asked for {server.unknown[0]}, which it did not ask for when the answers were saved")
                pc.stop()
                same_requests(t, pc, server.requests)
        finally:
            server.stop()
    with t.check(4, CHECKS[4]):
        shaken(t)
