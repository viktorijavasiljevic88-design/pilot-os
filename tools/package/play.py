#!/usr/bin/env python3
"""Plays the person who tries the package: the test of what tools/package/make.py makes.

    python3 tools/package/play.py FOLDER                  the whole demonstration, twice on the same disk
    python3 tools/package/play.py FOLDER --shots DIR      also saves pictures of the screen (needs Pillow for PNG)

It works in a copy of FOLDER. It starts nis-linux-mac.sh without a window, runs
demo.py, presses G when demo.py asks for it, and "closes the window" when
demo.py asks for that: the first time as a person does it (QEMU ends by itself),
the second time like a power cut (QEMU is killed). Then it starts the PC again.
At the end it does what an agent will try soon: "npm install express" in a new
project.

Exit code 0: demo.py reached its end both times, and it checks every answer;
and the new project has its packages.
Port 4555 must be free.
"""

import argparse
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.dont_write_bytecode = True
PATIENCE = 60.0     # for a start of the PC


class Window:
    """The PC, and what a person does with its window."""

    def __init__(self, folder, shots):
        self.folder, self.shots = folder, shots
        for name in ("ditari.txt", "qmp.sock"):
            (folder / name).unlink(missing_ok=True)
        self.process = subprocess.Popen(["sh", "nis-linux-mac.sh", "-display", "none", "-qmp", "unix:qmp.sock,server=on,wait=off"], cwd=folder)
        self.wait(lambda: (folder / "qmp.sock").exists())
        self.link = socket.socket(socket.AF_UNIX)
        self.link.connect(os.path.relpath(folder / "qmp.sock"))
        self.file = self.link.makefile("rw")
        self.file.readline()
        self.ask("qmp_capabilities")

    def wait(self, ready):
        end = time.monotonic() + PATIENCE
        while not ready():
            if self.process.poll() is not None:
                raise SystemExit(f"play.py: QEMU ended by itself with code {self.process.returncode}")
            if time.monotonic() > end:
                raise SystemExit("play.py: the PC did not start in time")
            time.sleep(0.1)

    def ask(self, what, **arguments):
        self.file.write(json.dumps({"execute": what, "arguments": arguments}) + "\n")
        self.file.flush()
        while True:
            got = json.loads(self.file.readline())
            if "return" in got or "error" in got:
                return got

    def press_g(self):
        self.ask("send-key", keys=[{"type": "qcode", "data": "g"}])

    def wait_started(self):
        """Until history has loaded and checked the world: then the screen shows its steps."""
        log = self.folder / "ditari.txt"
        self.wait(lambda: log.exists() and b"history: world 0: it is at moment" in log.read_bytes())
        time.sleep(1)

    def shot(self, name):
        if self.shots is None:
            return
        self.ask("screendump", filename=str(self.shots / f"{name}.ppm"))
        time.sleep(0.4)
        try:
            from PIL import Image
        except ImportError:
            return
        Image.open(self.shots / f"{name}.ppm").save(self.shots / f"{name}.png")
        (self.shots / f"{name}.ppm").unlink()

    def close(self, kill=False):
        if kill:
            self.process.kill()
        elif self.process.poll() is None:
            self.file.write('{"execute": "quit"}\n')
            self.file.flush()
        self.process.wait(timeout=30)


def new_project(folder):
    sys.path.insert(0, str(folder))
    from demo import Pilot
    pilot = Pilot("play.py: the PC is off")
    text, _ = pilot.run("rm -rf /root/new && mkdir /root/new && cd /root/new && npm init -y >/dev/null && npm install express && ls node_modules | wc -l")
    print(f"        a new project: {' '.join(text.split())}", flush=True)
    pilot.link.close()


def play(folder, kill, shots):
    """One demonstration. Gives the exit code of demo.py."""
    window = Window(folder, shots)
    began, cut = time.monotonic(), False
    demo = subprocess.Popen([sys.executable, "-u", "demo.py"], cwd=folder, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, bufsize=1)
    try:
        for line in demo.stdout:
            print(f"{time.monotonic() - began:6.1f}  {line}", end="", flush=True)
            if "Shtyp G" in line:
                window.wait_started()
                window.shot("3-after-power-cut" if cut else "1-start")
                window.press_g()
            elif "MBYLLE dritaren" in line:
                window.shot("2-before-power-cut")
                window.close(kill)
                cut = True
            elif "NISE PRAPE" in line:
                window = Window(folder, shots)
        code = demo.wait()
        window.shot("4-end")
        if code == 0:
            new_project(folder)
        return code
    finally:
        demo.kill()
        window.close(kill=True)


def main():
    parser = argparse.ArgumentParser(description="Plays the person who tries the package.")
    parser.add_argument("folder", type=Path, help="the folder that make.py made, or its unpacked zip")
    parser.add_argument("--shots", type=Path, metavar="DIR", help="save pictures of the screen here")
    args = parser.parse_args()
    if args.shots is not None:
        args.shots = args.shots.resolve()
        args.shots.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as scratch:
        folder = Path(scratch) / "pc"
        shutil.copytree(args.folder, folder)
        for kill in (False, True):
            print(f"--- the window is closed {'like a power cut' if kill else 'as a person does it'}", flush=True)
            if play(folder, kill, args.shots) != 0:
                raise SystemExit("play.py: FAILED")
    print("play.py: passed, twice on the same disk")


if __name__ == "__main__":
    main()
