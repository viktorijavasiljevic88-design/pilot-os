"""Test N20: Node and npm in a world. It is test T20 of the contract in the workbench.

    python3 world/test.py N20              the checks a to f, h and i
    python3 world/test.py N20 a e          only these
    python3 world/test.py N20 g            the one that takes two minutes
    python3 world/test.py --broken N20     the two broken builds must fail at their check

Before: seed/fetch.py, seed/fetch_npm.py and bench/mirror.py --record.

Every check runs in a world of 1 GB from seed/npm. Where it says "as on Linux",
the same command runs on this Linux in a private copy of the same seed
(world/tests/npm/linux.py), with the same mirror at the same address.

  a  node            `node --version`, a one-line script, a script from a pipe: as on Linux
  b  npm             `npm --version` and what npm has read of its settings: as on Linux
  c  parts           parts.js: timers, promises, files, streams, child processes, worker threads, servers,
                     signals, memory, modules: as on Linux
  d  network         what 8.7 says about places, names and other addresses, and what the door gets
  e  install         `npm install` and `npm test` for the project of appendix A: exit code 0,
                     `2 checks passed`, and every file of the world as on Linux
  f  again           the world goes back to the moment before the install, and does it all again
  g  shaken          the same in a world whose kernel empties all spaces at every tenth ENTER.
                     It takes about two minutes, so it runs only when it is named
  h  put back        a put-back in the middle of the install: npm goes on as a job and gets there
  i  watch           `node --watch` starts a program anew when the agent's tool `write` or a command
                     changes its file; the same once more after the world was put back while it watched

What is compared of the files: kind, rights, name, link target of everything,
and the SHA-256 of every file. Left out are /proc, /dev, /boot and /var/pilot,
which are not the same thing on both sides. Three places can never be equal, not
even in two runs on two computers: the logs of npm hold the time in their names
(their number is compared); the index of npm's cache holds times, and an entry
twice if npm asked twice, which depends on how fast answers come (it is compared
without the times, each entry once); and Node keeps compiled code in /tmp/node-compile-cache, which
depends on what the processor can do, and a world shows its programs less of
that (the names of the files are compared, not their content).
"""

import gzip
import hashlib
import http.server
import importlib.util
import json
import random
import re
import subprocess
import sys
import threading
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent.parent
SEED = ROOT / "seed" / "npm"
PLACE = "1,npm,registry.npmjs.org"
MB = 1024

LEAVE_OUT = r"\( -path /proc -o -path /dev -o -path /boot -o -path /var/pilot \) -prune -o"
INDEX, LOGS, COMPILED = "/root/.npm/_cacache/index-v5", "/root/.npm/_logs", "/tmp/node-compile-cache"
LIST = (
    "{ " + f"find / {LEAVE_OUT} -exec stat -c '%F|%a|%N' {{}} + ; echo ===; "
    f"find / {LEAVE_OUT} -type f ! -path '{INDEX}/*' ! -path '{LOGS}/*' ! -path '{COMPILED}/*' -exec sha256sum {{}} + ; echo ===; "
    f"[ ! -d {INDEX} ] || find {INDEX} -type f -exec sed -e 's/^[0-9a-f]*//' -e 's/\"time\":[0-9]*/\"time\":0/g' {{}} + | sort -u | sha256sum; "
    "} | gzip -n > /var/pilot/list.gz"
)
LIST_PIECES = 40  # a read gives 8,000 bytes; the packed list has about 200,000
INSTALL = "cd demo && npm install && npm test"

NODE = "node --version; node -e 'console.log(6 * 7, process.version, process.arch, [1, 2, 3].map((n) => n ** n))'; echo code $?; " \
       "echo 'console.log(\"from a pipe\"); process.exitCode = 3' | node -; echo code $?"
NPM = "npm --version; npm config get registry audit fund update-notifier; npm root -g; npm prefix; cd demo; npm pkg get dependencies; npm run; echo code $?"
PARTS = "node parts.js; echo code $?"


def module(path):
    sys.dont_write_bytecode = True
    spec = importlib.util.spec_from_file_location("n20_" + path.stem, path)
    found = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(found)
    return found


def plain(text):
    """An output without the times that npm prints."""
    return re.sub(rb" in \d+(\.\d+)?(ms|s|m|h|d)\b", b" in TIME", text)


class Tree:
    """Everything that exists in a world or on the Linux side: from the packed list of `LIST`."""

    def __init__(self, packed):
        names, sums, index = gzip.decompress(packed).decode(errors="replace").split("===\n")
        time = re.compile(r"\d{4}-\d\d-\d\dT\d\d_\d\d_\d\d_\d+Z")
        processor = re.compile(COMPILED + r"/(v[\d.]+-x64)-[0-9a-f]+-")
        self.names = sorted(processor.sub(COMPILED + r"/\1-PROCESSOR-", time.sub("TIME", line)) for line in names.splitlines())
        self.sums = sorted(sums.splitlines())
        self.index = index.strip()

    def compare(self, linux):
        """What differs from the Linux side. None = nothing."""
        for what, here, there in (("the files differ", self.names, linux.names), ("the content of files differs", self.sums, linux.sums)):
            if here != there:
                only = [sorted(set(a) - set(b)) for a, b in ((there, here), (here, there))]
                shown = [f"only {side}: {len(lines)}, first {lines[0]!r}" for side, lines in zip(("on Linux", "in the world"), only) if lines]
                return f"{what}. " + "; ".join(shown or ["a line is there twice"])
        if self.index != linux.index:
            return "the index of npm's cache differs, also without its times"
        return None


class N20:
    def __init__(self, test, setup):
        self.test, self.setup = test, setup
        self.mirror = module(ROOT / "bench" / "mirror.py")
        npm = module(ROOT / "seed" / "fetch_npm.py")
        wrong = npm.check()
        if wrong:
            test.die(f"seed/npm is not complete ({wrong[0]}): run python3 seed/fetch_npm.py first")
        self.store = self.mirror.Store()
        if not self.store.answers:
            test.die("the answers of the npm registry are not saved: run python3 bench/mirror.py --record first")
        self.linux_results = {}
        self.lock = threading.Lock()

    # ----- the two sides -------------------------------------------------------

    def on_linux(self, what, commands, files=()):
        """[(exit code, output)] for each command, and the packed list of files if one of them made it."""
        with self.lock:  # each is run once, whoever asks first
            if what not in self.linux_results:
                tree = self.setup.fetch.private_root(str(self.setup.new_name("linux-" + what)), SEED)
                for path, data in files:
                    Path(tree, path.lstrip("/")).write_bytes(data)
                done = subprocess.run(["unshare", "--net", sys.executable, str(HERE / "linux.py"), tree] + commands,
                                      stdin=subprocess.PIPE, capture_output=True)
                if done.returncode != 0:
                    self.test.die("the Linux side did not run: " + done.stderr.decode(errors="replace").strip()[-300:])
                results = [(code, bytes.fromhex(text)) for code, text, _ in json.loads(done.stdout)]
                packed = Path(tree, "var/pilot/list.gz")
                self.linux_results[what] = (results, packed.read_bytes() if packed.is_file() else None)
            return self.linux_results[what]

    def world(self, what, arguments, limit=120, places=(), mirror=None):
        """One run of worldhost with the mirror as its place. Gives (run, mirror)."""
        mirror = mirror or self.mirror.Mirror(self.store, ("127.0.0.1", 0)).start()
        given = ["--mb", str(MB), "--seconds", str(limit), "--place", f"{PLACE},127.0.0.1:{mirror.server_address[1]}"]
        for place in places:
            given += ["--place", place]
        try:
            run = self.test.worldhost(self.setup, "n20-" + what, given + arguments, limit=limit, seed=SEED)
        finally:
            mirror.stop()
        return run, mirror

    def same_text(self, what, command, files=()):
        """A command on both sides: exit code and output must be equal."""
        [(l_code, l_text)], _ = self.on_linux(what, [command], files)
        writes = [part for path, data in files for part in ("--write", f"{path}={data.decode()}")]
        run, _ = self.world(what, writes + ["--run", command])
        done = run.done(1 + len(files))
        if done is None:
            return "error", run.why()
        if done["job"] != 0 or done["ok"] != 1:
            return "error", "the command did not end in time"
        if done["len"] > len(done["text"]):
            return "error", "the output is longer than a DONE carries: make the command print less"
        if done["text"] != l_text:
            a, b = l_text.decode(errors="replace").splitlines(), done["text"].decode(errors="replace").splitlines()
            return "differs", "the output differs. " + self.test.first_difference(a, b)[:400]
        if done["exit"] != l_code:
            return "differs", f"the exit code differs. Linux: {l_code}  world: {done['exit']}"
        return "pass", f"exit code {l_code}, {len(l_text)} bytes, as on Linux; {done['seconds']:.1f} s"

    # ----- the checks ------------------------------------------------------------

    def a(self):
        return self.same_text("node", NODE)

    def b(self):
        return self.same_text("npm", NPM)

    def c(self):
        return self.same_text("parts", PARTS, [("/root/parts.js", (HERE / "parts.js").read_bytes())])

    def d(self):
        """The network from inside. A second place is a server that says what it got."""
        echo = Echo(("127.0.0.1", 0), EchoHandler)
        threading.Thread(target=echo.serve_forever, daemon=True).start()
        script = (HERE / "network.js").read_text()
        expected = (HERE / "network.txt").read_text()
        try:
            run, _ = self.world("network", ["--write", f"/root/network.js={script}", "--run", "sh -c 'node network.js; echo code $?'"],
                                places=[f"2,echo,echo.test,127.0.0.1:{echo.server_address[1]}", "3,dead,dead.test,127.0.0.1:1"])
        finally:
            echo.shutdown()
            echo.server_close()
        done = run.done(2)
        if done is None:
            return "error", run.why()
        text = done["text"].decode(errors="replace")
        if text != expected:
            return "differs", "network.js says something else than network.txt. " + \
                self.test.first_difference(expected.splitlines(), text.splitlines()).replace("Linux:", "expected:")[:400]
        return "pass", f"{len(expected.splitlines())} facts about places, names and other addresses, as 8.7 has them; {done['seconds']:.1f} s"

    def install_steps(self):
        reads = [part for n in range(LIST_PIECES) for part in ("--read", f"/var/pilot/list.gz,{n * 8000},8000")]
        return ["--run", INSTALL, "--run", LIST] + reads

    def judge(self, run, first, mirror, install=None):
        """Is what steps `first`, `first` + 1, ... did the same as on Linux? None, or (how it ended, why)."""
        (l_install, l_list), l_packed = self.on_linux("install", [INSTALL, LIST])
        if l_install[0] != 0 or b"2 checks passed" not in l_install[1] or l_list[0] != 0:
            return "error", f"npm does not work on Linux itself: exit code {l_install[0]}: {self.test.short(l_install[1], 300)}"
        done = install or run.done(first)
        if done is None:
            return "error", run.why()
        if done["job"] != 0 or done["ok"] != 1:
            return "error", "npm did not end in time"
        if done["exit"] != 0 or plain(done["text"]) != plain(l_install[1]):
            return "differs", f"exit code {done['exit']}, Linux: 0. The world says: {self.test.short(done['text'], 400)}"
        pieces = [run.done(first + 2 + n) for n in range(LIST_PIECES)]
        if any(p is None or p["ok"] != 1 for p in pieces):
            return "error", "the files could not be listed in the world: " + run.why()
        packed = b"".join(p["text"] for p in pieces)
        if len(packed) != pieces[0]["len"]:
            return "error", f"the list of files has {pieces[0]['len']} bytes, more than {LIST_PIECES} reads bring"
        self.linux_tree = Tree(l_packed)
        problem = Tree(packed).compare(self.linux_tree)
        if problem:
            return "differs", problem
        if mirror.unknown:
            return "differs", f"npm asked for {mirror.unknown[0]}, which it did not ask for when the answers were saved"
        return None

    def e_and_f(self):
        """One world: the install, its files; back to the moment before it; the same once more."""
        count = LIST_PIECES + 2
        steps = self.install_steps()
        run, mirror = self.world("install", ["--moment-step", "1", "--back-step", str(count)] + steps + steps)
        results = {}
        first = self.judge(run, 1, mirror)
        done = run.done(1)
        results["e"] = first or ("pass", f"exit code 0, 2 checks passed, {len(self.linux_tree.names)} files, folders and links as on Linux, "
                                         f"{len(run.all('asked')) // 2} requests, {done['seconds']:.1f} s")
        if first:
            results["f"] = "error", "the first install was not right (see check e)"
            return results
        again = self.judge(run, count + 1, mirror)
        if run.one("back") is None:
            again = "error", "no put-back happened: " + run.why()
        back = run.one("back") or {"changed_pages": 0, "pages_to_write": 0}
        results["f"] = again or ("pass", f"back to the moment before the install ({back['changed_pages']:,} pages had changed, {back['pages_to_write']:,} of them not all zero), and the same files again, "
                                         f"{run.done(count + 1)['seconds']:.1f} s")
        return results

    def g(self):
        run, mirror = self.world("shaken", ["--shake-spaces"] + self.install_steps(), limit=300)
        problem = self.judge(run, 1, mirror)
        if problem:
            return problem
        return "pass", f"the spaces were emptied {run.one('end')['shakes']:,} times; the files are as on Linux, {run.done(1)['seconds']:.1f} s"

    def h(self):
        """A put-back while npm waits for answers. Its open reads fail; it asks again by itself (after 10 s)."""
        rng = random.Random(self.setup.seed)
        at, after = rng.randrange(700, 4000), rng.randrange(100, 800)
        steps = self.install_steps()
        arguments = ["--moment-ms", str(at), "--back-ms", str(after), "--jump-ms", str(rng.choice([0, 3_600_000]))]
        # After the put-back the command goes on as job 1; its output is in the file of step 1.
        run, mirror = self.world("back", arguments + steps[:2] + ["--job", "1,120", "--read", "/var/pilot/out/1"] + steps[2:], limit=170)
        said = f"moment after {at} ms, back {after} ms later"
        back, job, output = run.one("back"), run.done(2), run.done(3)
        if back is None or job is None or output is None:
            return "error", f"{said}: {run.why()}"
        problem = self.judge(run, 3, mirror, install=dict(output, exit=job["exit"]))
        if problem:
            return problem[0], f"{said}: {problem[1]}"
        open_reads = f"{len(run.all('asked'))} requests in all"
        return "pass", f"{said}; npm went on as a job, {open_reads}; the files are as on Linux, {job['seconds']:.1f} s after the put-back"


    def i(self):
        """A program under `node --watch`: the tool `write` changes its file, then a command does."""
        program, watcher = "/root/work/program.js", 2
        text = "console.log('version {}'); setInterval(() => {{}}, 1000);"
        printed = f"/var/pilot/out/{watcher}"

        def look(n):
            return f"i=0; until grep -q 'version {n}' {printed} || [ $i = 200 ]; do sleep 0.1; i=$((i+1)); done; cat {printed}"

        changes = ["--write", f"{program}={text.format(2)}", "--run", look(2), "--run", f"sed -i s/2/3/ {program}; {look(3)}"]
        start = ["--write", f"{program}={text.format(1)}", "--seconds", "2", "--run", f"node --watch {program}", "--seconds", "60"]
        # The moment is taken before the first change (step 3), the put-back comes after step 5.
        run, _ = self.world("watch", ["--moment-step", "3", "--back-step", "5"] + start + changes + changes)
        steps = [run.done(n) for n in range(1, 9)]
        if None in steps or run.one("back") is None:
            return "error", run.why()
        if steps[1]["job"] != watcher:
            return "differs", f"`node --watch` has ended by itself: {self.test.short(steps[1]['text'], 300)}"
        lines = ["version 1"]
        for n, step in ((2, steps[3]), (3, steps[4]), (2, steps[6]), (3, steps[7])):
            lines = lines[:2 * n - 3] + [f"Restarting '{program}'", f"version {n}"]
            if step["text"].decode(errors="replace").splitlines() != lines:
                return "differs", f"after version {n} was written the watcher has printed {self.test.short(step['text'], 300)}"
        return "pass", f"started anew after the tool `write` and after `sed -i` ({steps[3]['seconds']:.1f} and {steps[4]['seconds']:.1f} s), and the same after a put-back"


class Echo(http.server.ThreadingHTTPServer):
    daemon_threads = True


class EchoHandler(http.server.BaseHTTPRequestHandler):
    """The second place: it answers with what it got. Two paths behave badly on purpose."""

    def do_GET(self):
        body = self.rfile.read(int(self.headers.get("content-length") or 0))
        if self.path == "/cut":
            self.wfile.write(b"HTTP/1.1 200 OK\r\ncontent-length: 1000\r\n\r\nonly this")
            return
        if self.path.startswith("/big/"):
            answer = b"0123456789" * (int(self.path[5:]) // 10)
        else:
            headers = " ".join(sorted(f"{name.lower()}={value}" for name, value in self.headers.items()))
            answer = f"{self.command} {self.path} | {headers} | {len(body)} {hashlib.sha256(body).hexdigest()[:8]}".encode()
        self.send_response_only(200)
        self.send_header("content-length", str(len(answer)))
        self.send_header("connection", "close")
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(answer)

    do_POST = do_PUT = do_HEAD = do_GET

    def log_message(self, *_):
        pass


NAMES = {
    "a": "node and small scripts", "b": "npm and its settings", "c": "timers, files, child processes, threads",
    "d": "the network from inside", "e": "npm install and npm test", "f": "back, and once more",
    "g": "the install in a shaken world", "h": "a put-back in the middle", "i": "a program that watches its file",
}


def checks(test, setup, wanted):
    """Runs the checks side by side. Gives {letter: (how it ended, detail)}."""
    n20 = N20(test, setup)
    wanted = wanted or [letter for letter in NAMES if letter != "g"]
    jobs = {}
    with ThreadPoolExecutor(max_workers=4) as pool:
        # The long ones first: they run next to each other and to the short ones.
        if "e" in wanted or "f" in wanted:
            jobs["ef"] = pool.submit(n20.e_and_f)
        for letter in "ghcidba":
            if letter in wanted:
                jobs[letter] = pool.submit(getattr(n20, letter))
        results = {}
        for name, job in jobs.items():
            found = job.result()
            results.update(found if name == "ef" else {name: found})
    return {letter: results[letter] for letter in NAMES if letter in wanted}


def n20(test, setup, wanted):
    results = checks(test, setup, wanted)
    for letter, (how, detail) in results.items():
        word = {"pass": "PASS", "differs": "FAIL", "error": "FAIL (no answer)"}[how]
        test.say(f"N20 {letter}  {word:17} {NAMES[letter]}: {detail}")
    passed = sum(how == "pass" for how, _ in results.values())
    test.say(f"N20: {passed} of {len(results)} checks passed")
    return passed == len(results)


# The broken builds of T20: the check that must fail, and what it must say.
BROKEN = {
    "bad_wx": ("a", "output differs", "memory that is writable and runnable at once is refused: Node stops"),
    "bad_umask": ("e", "the files differ", "umask answers `not supported`: one file gets other rights"),
}


def broken(test, setup, build):
    """Each broken build must fail at its check, and the normal build must pass it. `build(name)` gives a world kernel file."""
    ok = True
    normal = setup.worldsys
    for name, (letter, words, meaning) in BROKEN.items():
        setup.worldsys = normal
        how, detail = checks(test, setup, [letter])[letter]
        if how != "pass":
            test.say(f"--broken N20: {name} NOT TESTED. Check {letter} fails with the normal build already: {detail}")
            ok = False
            continue
        setup.worldsys = build(name)
        how, detail = checks(test, setup, [letter])[letter]
        caught = how == "differs" and words in detail
        ok &= caught
        test.say(f"--broken N20: {name} ({meaning}) {'PASS: check ' + letter + ' fails' if caught else 'NOT CAUGHT at check ' + letter}: {detail}")
    setup.worldsys = normal
    return ok
