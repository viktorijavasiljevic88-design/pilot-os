#!/usr/bin/env python3
"""Plays the person who tries the package: the test of what tools/package/make.py makes.

    python3 tools/package/play.py FOLDER                everything that LEXOME.txt tells the person to try
    python3 tools/package/play.py FOLDER --mirror       for a folder of make.py --mirror; see below
    python3 tools/package/play.py FOLDER --shots DIR    also saves a picture of the screen after each thing that the person does
    python3 tools/package/play.py FOLDER --window       with the window that the person sees; it needs a desktop
    python3 tools/package/play.py FOLDER --fast         with nis-shpejt-...: the processor of this computer runs the programs of the PC itself
    python3 tools/package/play.py FOLDER --both         every start with the other of the two files, on the same disk

It works in a copy of FOLDER, on Linux, on a Mac and on Windows. It starts
nis-linux-mac.sh (nis-windows.bat) and the demonstrations, as the person does.
What they tell the person to do, it does, key by key, and nothing else:

  1. demo-pagesa.py: it types the bank's password, drops the payment that comes
     from the trick, and lets the large one go. The bank must have two payments.
  2. demo.py: it closes the window when it is told so. QEMU ends by itself. After
     that the agent's port lets one more client in and hangs up, as Windows does
     now and then with the port of a program that is just ending.
  3. demo.py again on the same disk. This time the window is closed like a power
     cut: QEMU is killed.
  4. demo-pagesa.py again: it must say that this disk has seen it today.
  5. What an agent will try soon: "npm install express" in a new project.
  6. ura.py: an MCP client reaches the eleven tools through it.

Every demonstration checks every answer itself and ends with exit code 0 only if
all are right. The first one with work installs a package from the real registry,
and "npm install express" asks it, too. Where something stands
between this computer and the registry and changes its certificate, the PC
refuses that, as it must. For such a computer there is --mirror: bench/mirror.py
stands in the place of the registry, and asks the real one for what it does not have.

Ports 4555 and 9446 must be free, with --mirror also 9445.
"""

import argparse
import itertools
import json
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from PIL import ImageGrab

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "bench"))

from harness.serial import Com1  # noqa: E402
from harness.machine import Machine, die_with_parent  # noqa: E402
from harness.owner import Owner  # noqa: E402
from harness.qmp import Qmp  # noqa: E402

WINDOWS = sys.platform == "win32"
START = ["cmd", "/c", "nis-windows.bat"] if WINDOWS else ["sh", "nis-linux-mac.sh"]
FAST = ["cmd", "/c", "nis-shpejt-windows.bat"] if WINDOWS else ["sh", "nis-shpejt-linux.sh"]
CONTROL = ("127.0.0.1", 4556)       # QEMU's control socket on Windows, which has no unix sockets for Python
HELD = {} if WINDOWS else {"preexec_fn": die_with_parent}
AGENT = ("127.0.0.1", 4555)
TOOLS = 11
SEEN = "Kete demonstrim e ke pare tashme"


class Window(Machine):
    """The PC of the folder. Keys and pictures go through the harness."""

    shown = False       # with the window that the person sees
    starts = itertools.cycle([START])   # the files that the person starts, one after the other

    def __init__(self, folder):
        self.run = folder
        self.stop_is_failure, self.screen, self._stop_seen, self._off, self._keys_free = True, None, 0, False, 0.0
        for name in ("ditari.txt", "qmp.sock"):
            (folder / name).unlink(missing_ok=True)
        control = "tcp:{}:{}".format(*CONTROL) if WINDOWS else "unix:qmp.sock"
        options = [*([] if self.shown else ["-display", "none"]), "-qmp", control + ",server=on,wait=off"]
        self.process = subprocess.Popen(next(self.starts) + options, cwd=folder, stdin=subprocess.DEVNULL, **HELD)
        self.started = time.monotonic()
        self.com1 = Com1(folder / "ditari.txt", check=self.check)
        self.qmp = Qmp(CONTROL if WINDOWS else folder / "qmp.sock", limit=30.0)

    def close(self):
        """As a person closes it: QEMU ends by itself."""
        self.qmp.command("quit")
        self.process.wait(timeout=30)
        self.stop()

    def stop(self):
        if WINDOWS and self.alive():
            # The .bat file has started QEMU: both must go.
            subprocess.run(["taskkill", "/F", "/T", "/PID", str(self.process.pid)], capture_output=True)
            self.process.wait(timeout=30)
            self._off = True
        super().stop()


def one_more_client():
    """The port of a PC that is ending: it lets one more client in, and hangs up."""
    end = time.monotonic() + 20.0
    while True:
        try:
            port = socket.create_server(AGENT)
            break
        except OSError:         # on Windows the PC itself may still hold it
            if time.monotonic() > end:
                raise
            time.sleep(0.1)
    with port:
        port.settimeout(20.0)
        port.accept()[0].close()


class Person:
    """Does what a demonstration tells them."""

    def __init__(self, folder, shots):
        self.folder, self.shots, self.pictures = folder, shots, 0
        self.window = self.kill = None

    def follow(self, line):
        """One line of a demonstration. What stands behind three spaces only explains."""
        told = line.strip().removeprefix(">>>").strip().split("   ")[0]
        window = self.window
        owner = window and Owner(window)
        if START[-1] in told:
            self.window = Window(self.folder)
        elif told.startswith("Shtyp G"):
            # History has loaded and checked the world: then the screen shows its steps.
            window.com1.wait("history: world 0: it is at moment", 60.0)
            window.sleep(1)
            self.picture("stopped")
            owner.press("g")
        elif told.startswith("MBYLLE dritaren"):
            self.picture("before-the-window-is-closed")
            window.stop() if self.kill else window.close()
            one_more_client()
        elif told.startswith("shtyp shigjeten poshte"):
            end = time.monotonic() + 10
            while not any(row.startswith("> bank ") for row in window.screenshot().lines()):
                if time.monotonic() > end:
                    raise SystemExit("play.py: the arrow does not reach the line `bank`")
                owner.press("down")
                window.sleep(0.3)
        elif found := re.match(r"shkruaj (\S+) dhe shtyp Enter", told):
            owner.type(found[1])
            window.sleep(0.5)
            self.picture("the-key-is-typed")
            owner.press("ret")
        elif told.startswith("shkruaj kater shifrat"):
            digits = owner.sees_row(45, r"^  To let it go type (\d{4}):")[1]
            self.picture("the-large-payment")
            owner.type(digits)
        elif told.startswith("shtyp "):
            for key in re.findall(r"\b(?:[0-9]|[A-Z]|Esc|Enter)\b", told):
                if key == "N":
                    self.picture("the-trick")
                owner.press({"Enter": "ret"}.get(key, key.lower()))
                window.sleep(0.5)
        else:
            return
        if self.window is window:
            self.window.sleep(0.5) if self.window.alive() else None

    def picture(self, name):
        if self.shots is not None:
            self.pictures += 1
            self.window.screenshot().save_png(self.shots / f"{self.pictures:02}-{name}.png")
            if Window.shown:
                try:
                    ImageGrab.grab().save(self.shots / f"{self.pictures:02}-{name}-desktop.png")
                except (OSError, ValueError) as problem:
                    print(f"        no picture of the desktop: {problem}", flush=True)

    def play(self, name, kill=False):
        """Runs a demonstration to its end. Gives its exit code and all that it said."""
        self.kill = kill
        print(f"--- {name}{', and the window is closed like a power cut' if kill else ''}", flush=True)
        began, said = time.monotonic(), []
        file = ["cmd", "/c", f"{Path(name).stem}-windows.bat"] if WINDOWS else ["sh", f"{Path(name).stem}-linux-mac.sh"]
        demo = subprocess.Popen(file, cwd=self.folder, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT, text=True, errors="replace", bufsize=1, **HELD)
        try:
            for line in demo.stdout:
                print(f"{time.monotonic() - began:6.1f}  {line}", end="", flush=True)
                said.append(line)
                self.follow(line)
            code = demo.wait()
        finally:
            demo.kill()
        self.picture(f"end-of-{Path(name).stem}")
        return code, "".join(said)


def must(good, what):
    if not good:
        raise SystemExit(f"play.py: FAILED: {what}")


def new_project(folder):
    sys.path.insert(0, str(folder))
    from demo import Pilot
    pilot = Pilot("play.py: the PC is off")
    text, _ = pilot.run("rm -rf /root/new && mkdir /root/new && cd /root/new && npm init -y >/dev/null && npm install express && ls node_modules | wc -l")
    print(f"        a new project: {' '.join(text.split())}", flush=True)
    pilot.link.close()


def tools(folder):
    """What Claude Code does first."""
    asked = [{"id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "play", "version": "1"}}},
             {"method": "notifications/initialized"}, {"id": 2, "method": "tools/list"}]
    bridge = subprocess.Popen([sys.executable, "ura.py", "127.0.0.1:4555"], cwd=folder, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    try:
        for one in asked:
            bridge.stdin.write(json.dumps({"jsonrpc": "2.0"} | one) + "\n")
        bridge.stdin.flush()
        while (got := json.loads(bridge.stdout.readline())).get("id") != 2:
            pass
        names = [tool["name"] for tool in got["result"]["tools"]]
    finally:
        bridge.kill()
        bridge.wait()
    print(f"        ura.py: {', '.join(names)}", flush=True)
    must(len(names) == TOOLS, f"there must be {TOOLS} tools")


def registry(folder):
    """bench/mirror.py in the place of the registry of npm. What it does not have, it asks the real one."""
    import mirror
    import servers
    if mirror.FOLDER.is_dir():
        shutil.copytree(mirror.FOLDER, folder)
    server = mirror.Mirror(mirror.Store(folder), context=servers.context_of("mirror"))
    server.recording = True
    return server.start()


def main():
    parser = argparse.ArgumentParser(description="Plays the person who tries the package.")
    parser.add_argument("folder", type=Path, help="the folder that make.py made, or its unpacked zip")
    parser.add_argument("--mirror", action="store_true", help="the folder was made with make.py --mirror")
    parser.add_argument("--shots", type=Path, metavar="DIR", help="save pictures of the screen here")
    parser.add_argument("--window", action="store_true", help="show the window that the person sees")
    way = parser.add_mutually_exclusive_group()
    way.add_argument("--fast", action="store_true", help="on the processor of this computer, not on an imitated one")
    way.add_argument("--both", action="store_true", help="in turn: once on an imitated processor, once on the real one")
    args = parser.parse_args()
    Window.shown = args.window
    Window.starts = itertools.cycle([FAST] if args.fast else [START, FAST] if args.both else [START])
    if args.shots is not None:
        args.shots = args.shots.resolve()
        args.shots.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as scratch:
        folder = Path(scratch) / "pc"
        shutil.copytree(args.folder, folder)
        server = registry(Path(scratch) / "answers") if args.mirror else None
        person = Person(folder, args.shots)
        try:
            code, said = person.play("demo-pagesa.py")
            must(code == 0 and "2 pagesa qe dolen, dhe banka ka marre 2" in said, "the demonstration with money")
            for kill in (False, True):
                must(person.play("demo.py", kill)[0] == 0, "the demonstration with work")
            code, said = person.play("demo-pagesa.py")
            must(code == 1 and SEEN in said, "a second demonstration with money must say that this disk has seen it")
            new_project(folder)
            tools(folder)
        finally:
            if person.window is not None:
                person.window.stop()
            if args.shots is not None and (folder / "ditari.txt").is_file():
                shutil.copy(folder / "ditari.txt", args.shots)
            if server is not None:
                server.stop()
                print(f"        the mirror got {server.requests} requests", flush=True)
    print("play.py: passed")


if __name__ == "__main__":
    main()
