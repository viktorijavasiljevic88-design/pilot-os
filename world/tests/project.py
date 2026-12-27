#!/usr/bin/env python3
"""A real project in a world: React 19, TypeScript 5 and Vite 7, as an agent builds it.

    python3 world/tests/project.py --record    once: fetch the packages that the project names (about 25 MB)
    python3 world/tests/project.py             the project on Linux and in a world, about a minute
    python3 world/tests/project.py --shake     the same with --shake-spaces, a few minutes

    --out DIR, --seed N, --keep, -v            as for world/tests/process.py

Before: seed/fetch.py, seed/fetch_npm.py and world/build.py.

The project is world/tests/project/app: a page with one button. It has what
the small project of appendix A has not: a compiler written in Go (esbuild), a
native part written in Rust that Node loads (rollup), and a development server
that watches files and speaks to the browser through a web socket. What runs:

  install   `npm ci` with the packages of package-lock.json, and every file that it made
  types     `npx tsc --noEmit`
  build     `npm run build`, and every file that it made
  serve     `npm run dev` goes on as a job, and so does a program that plays the browser. Then
            the agent's tool `write` changes src/App.tsx, and the browser must be told and get
            the new page. Then the world is put back to the moment before the change, while
            both programs run, and the change is made once more.

Everything that is printed, and the sums of all files, must be as on Linux.

--record writes out/mirror-project, which git ignores. Each package must have
the sum that package-lock.json gives it.
"""

import argparse
import base64
import hashlib
import importlib.util
import json
import re
import shutil
import subprocess
import sys
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
PROJECT = HERE / "project"
PACKAGES = ROOT / "out" / "mirror-project"
REGISTRY = "https://registry.npmjs.org"
SEED = ROOT / "seed" / "npm"
# Kind, rights, name and link target of everything in a folder, and the sum of every file.
FILES = "find FOLDER -exec stat -c '%F|%a|%N' {} + | sort; find FOLDER -type f -exec sha256sum {} + | sort"
# The file that the agent changes, and the program that plays the browser.
APP, BROWSER = "/root/app/src/App.tsx", "/root/browser.mjs"

INSTALL = "cd app && npm ci && ls node_modules/.bin && find node_modules | wc -l && { " + FILES.replace("FOLDER", "node_modules") + "; } | sha256sum"
TYPES = "cd app && npx tsc --noEmit; echo code $?"
BUILD = "cd app && npm run build && { " + FILES.replace("FOLDER", "dist") + "; }"
SERVE = "cd app && npm run dev"
# Waits, at most 30 s, until the browser listens; and until it has printed the new page.
LISTENING = "i=0; until [ -e /tmp/listening ] || [ $i = 300 ]; do sleep 0.1; i=$((i+1)); done"
TOLD = "i=0; until grep -q 'the new file' PRINTED || [ $i = 300 ]; do sleep 0.1; i=$((i+1)); done; cat PRINTED"


def load(path):
    sys.dont_write_bytecode = True
    spec = importlib.util.spec_from_file_location(path.stem, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def say(message):
    print(message, flush=True)


def plain(text):
    """An output without colours and without the times that npm and Vite print."""
    text = re.sub(rb"\x1b\[[0-9;]*m", b"", text)
    return re.sub(rb" in \d+(\.\d+)?(ms|s|m)\b", b" in TIME", text)


def record(mirror):
    """Fetches every package of the lock file that a 64-bit PC with Linux wants."""
    lock = json.loads((PROJECT / "app" / "package-lock.json").read_text())
    if PACKAGES.exists():
        shutil.rmtree(PACKAGES)
    store = mirror.Store(PACKAGES)
    for place, package in lock["packages"].items():
        fits = "linux" in package.get("os", ["linux"]) and "x64" in package.get("cpu", ["x64"])
        if not place or not fits:
            continue
        address = package["resolved"]
        if not address.startswith(REGISTRY + "/"):
            sys.exit(f"project.py: {address} is not from the registry of npm")
        request = urllib.request.Request(address, headers={"user-agent": "pilot"})
        with urllib.request.urlopen(request, timeout=60) as answer:
            data = answer.read()
        if package["integrity"] != "sha512-" + base64.b64encode(hashlib.sha512(data).digest()).decode():
            sys.exit(f"project.py: {address} is not the package that package-lock.json names. Refused.")
        store.add("GET", address[len(REGISTRY):], "", 200, {"content-type": "application/octet-stream"}, data)
    store.save()
    total = sum(form["length"] for forms in store.answers.values() for form in forms)
    say(f"project.py: {len(store.answers)} packages, {total:,} bytes, in {PACKAGES.relative_to(ROOT)}")


class Project:
    def __init__(self, test, setup, store, mirror):
        self.test, self.setup, self.store, self.mirror = test, setup, store, mirror
        self.changed = (PROJECT / "app" / "src" / "App.tsx").read_text().replace("count is", "number is")
        self.seed = setup.scratch / "seed"
        shutil.copytree(SEED, self.seed, symlinks=True)
        self.add_project(self.seed)

    @staticmethod
    def add_project(tree):
        shutil.copytree(PROJECT / "app", Path(tree, "root/app"))
        shutil.copy2(PROJECT / "browser.mjs", Path(tree, BROWSER.lstrip("/")))

    def on_linux(self):
        """[(exit code, output, seconds)] of the four steps."""
        tree = self.setup.fetch.private_root(str(self.setup.new_name("linux")), SEED)
        self.add_project(tree)
        Path(tree, "root/changed").write_text(self.changed)
        serve = (f"(cd app && exec npm run dev) > /tmp/dev 2>&1 & node {BROWSER} > /tmp/told 2>&1 & "
                 + LISTENING + f"; cat /root/changed > {APP}; " + TOLD.replace("PRINTED", "/tmp/told"))
        done = subprocess.run(["unshare", "--net", sys.executable, str(HERE / "npm" / "linux.py"), "--answers", str(PACKAGES),
                               tree, INSTALL, TYPES, BUILD, serve], stdin=subprocess.PIPE, capture_output=True)
        if done.returncode != 0:
            sys.exit("project.py: the Linux side did not run: " + done.stderr.decode(errors="replace").strip()[-600:])
        return [(code, plain(bytes.fromhex(text)), seconds) for code, text, seconds in json.loads(done.stdout)]

    def in_world(self, shake):
        server = self.mirror.Mirror(self.store, ("127.0.0.1", 0)).start()
        start = ["--mb", "1024", "--place", f"1,npm,registry.npmjs.org,127.0.0.1:{server.server_address[1]}"] + ["--shake-spaces"] * shake
        long, job = ["--seconds", "300"], ["--seconds", "1"]
        change = ["--write", f"{APP}={self.changed}", "--run", TOLD.replace("PRINTED", "/var/pilot/out/5")]
        steps = long + ["--run", INSTALL, "--run", TYPES, "--run", BUILD]
        steps += job + ["--run", SERVE, "--run", f"node {BROWSER}"] + long + ["--run", LISTENING]
        # The moment is taken before step 7, the change; the put-back comes after step 8.
        back = ["--moment-step", "7", "--back-step", "8"]
        try:
            return self.test.worldhost(self.setup, "project", start + back + steps + change + change, limit=900, seed=self.seed), server
        finally:
            server.stop()


def judge(project, linux, run, server):
    """[(name, None or what is wrong, how long it took)]."""
    show = lambda text: project.test.short(text, 600)
    results = []
    for n, name in enumerate(("install", "types", "build")):
        done, (code, text, seconds) = run.done(n + 1), linux[n]
        if done is None:
            return results + [(name, "no answer: " + run.why(), "")]
        ours = plain(done["text"])
        wrong = None
        if code != 0:
            wrong = f"it does not work on Linux itself: {show(text)}"
        elif done["job"] or done["exit"] != code:
            wrong = f"exit code {done['exit']}, job {done['job']}: {show(ours)}"
        elif ours != text:
            wrong = "the output differs. " + project.test.first_difference(text.decode(errors="replace").splitlines(), ours.decode(errors="replace").splitlines())
        results.append((name, wrong, f"{done['seconds']:.1f} s, Linux {seconds:.1f} s"))
    if server.unknown:
        results[0] = ("install", f"npm asked for {server.unknown[0]}, which package-lock.json does not name", "")
    for name, step in (("serve", 8), ("back", 10)):
        done = run.done(step)
        if done is None or name == "back" and run.one("back") is None:
            return results + [(name, "no answer: " + run.why(), "")]
        ours = plain(done["text"])
        results.append((name, None if ours == linux[3][1] else f"Linux: {show(linux[3][1])}  world: {show(ours)}", f"{done['seconds']:.1f} s after the change"))
    return results


def main():
    parser = argparse.ArgumentParser(description="A project with React, TypeScript and Vite, on Linux and in a world.")
    parser.add_argument("--record", action="store_true", help="fetch the packages of package-lock.json, once")
    parser.add_argument("--shake", action="store_true", help="with --shake-spaces")
    parser.add_argument("--out", metavar="DIR", help="the build to test (default out/world)")
    parser.add_argument("--seed", type=int, help="the seed of the random choices (there are none here)")
    parser.add_argument("--keep", action="store_true", help="keep the scratch folder")
    parser.add_argument("-v", "--verbose", action="store_true", help="print what worldhost prints")
    args = parser.parse_args()
    mirror = load(ROOT / "bench" / "mirror.py")
    if args.record:
        return record(mirror)
    store = mirror.Store(PACKAGES)
    if not store.answers:
        sys.exit("project.py: the packages are not here: run python3 world/tests/project.py --record first")
    wrong = load(ROOT / "seed" / "fetch_npm.py").check()
    if wrong:
        sys.exit(f"project.py: seed/npm is not complete ({wrong[0]}): run python3 seed/fetch_npm.py first")
    test = load(HERE.parent / "test.py")
    args.runs = 0
    setup = test.Setup(args)
    try:
        project = Project(test, setup, store, mirror)
        linux = project.on_linux()
        results = judge(project, linux, *project.in_world(args.shake))
        meaning = {
            "install": "npm ci, and every file as on Linux", "types": "the types are checked", "build": "the page is built, and every file is as on Linux",
            "serve": "the agent writes a file, and the browser gets the new page", "back": "the same once more after a put-back, while both run",
        }
        for name, wrong, time in results:
            say(f"project {name:8} " + (f"FAIL  {wrong}" if wrong else f"PASS  {meaning[name]}; {time}"))
        ok = len(results) == 5 and not any(wrong for _, wrong, _ in results)
        say("project: " + ("all as on Linux" if ok else "FAILED"))
    finally:
        if args.keep:
            say(f"project.py: the scratch folder is {setup.scratch}")
        else:
            shutil.rmtree(setup.scratch, ignore_errors=True)
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
