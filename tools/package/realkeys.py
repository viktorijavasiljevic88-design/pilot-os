#!/usr/bin/env python3
"""Presses real keys in the real window on Windows: G must start the system, and F12 must stop it.

    python tools/package/realkeys.py FOLDER SHOTS

play.py gives its keys to QEMU directly. Here they come as from a keyboard:
through Windows, to the window that is in front. Then the start file for Claude
Code runs, and Claude Code must reach the tools, if it is installed. At the end
the window is closed with its X, and QEMU must end by itself.
"""

import ctypes
import shutil
import subprocess
import sys
import tempfile
import time
from ctypes import wintypes
from pathlib import Path

import play
from PIL import ImageGrab

user32 = ctypes.WinDLL("user32", use_last_error=True)
SCAN = {"g": 0x22, "f12": 0x58, "3": 0x04, "esc": 0x01, "alt": 0x38, "v": 0x2F, "o": 0x18}      # the places of the keys on the keyboard
UP, BY_PLACE, CLOSE = 0x0002, 0x0008, 0x0010


class Key(ctypes.Structure):
    _fields_ = [("vk", wintypes.WORD), ("scan", wintypes.WORD), ("flags", wintypes.DWORD), ("time", wintypes.DWORD), ("extra", ctypes.c_size_t)]


class Input(ctypes.Structure):
    _fields_ = [("type", wintypes.DWORD), ("key", Key), ("room", ctypes.c_ubyte * 8)]


def windows():
    """Every window that can be seen: (handle, title)."""
    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def one(handle, _):
        if user32.IsWindowVisible(handle):
            text = ctypes.create_unicode_buffer(200)
            user32.GetWindowTextW(handle, text, 200)
            found.append((handle, text.value))
        return True

    user32.EnumWindows(one, 0)
    return found


def press(*keys):
    """Presses these keys together: down in this order, and up the other way round."""
    for key, up in [(key, 0) for key in keys] + [(key, UP) for key in reversed(keys)]:
        one = Input(1, Key(0, SCAN[key], BY_PLACE | up, 0, 0))
        if user32.SendInput(1, ctypes.byref(one), ctypes.sizeof(one)) != 1:
            print(f"Windows did not take the key: error {ctypes.get_last_error()}", flush=True)
        time.sleep(0.08)


def claude_code(folder):
    """The start file adds the tools to Claude Code. It then starts Claude Code, which has nobody to talk to here."""
    file = subprocess.Popen(["cmd", "/c", "lidh-claude-windows.bat"], cwd=folder, stdin=subprocess.DEVNULL,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
    try:
        said = file.communicate(timeout=60)[0]
    except subprocess.TimeoutExpired:
        subprocess.run(["taskkill", "/F", "/T", "/PID", str(file.pid)], capture_output=True)
        said = file.communicate()[0]
    print("lidh-claude-windows.bat says:", said[:1500], sep="\n", flush=True)
    done = subprocess.run("claude mcp list", shell=True, cwd=folder, stdin=subprocess.DEVNULL, capture_output=True, text=True,
                          errors="replace", timeout=120)
    print("claude mcp list says:", done.stdout, done.stderr, sep="\n", flush=True)
    play.must("Connected" in done.stdout, "Claude Code must reach the tools of Pilot OS")


def strip(pc):
    return pc.screenshot().lines()[0][:100].rstrip()


def main():
    folder, shots = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    shots.mkdir(parents=True, exist_ok=True)
    play.Window.shown = True
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as scratch:
        shutil.copytree(folder, Path(scratch) / "pc")
        pc = play.Window(Path(scratch) / "pc")
        try:
            pc.com1.wait("history: world 0: it is at moment", 120.0)
            pc.sleep(2)
            for handle, title in windows():
                print(f"a window: {title!r}", flush=True)
            handle = next(handle for handle, title in windows() if "Pilot OS" in title and "QEMU" in title)
            print("in front:", bool(user32.SetForegroundWindow(handle)), user32.GetForegroundWindow() == handle, flush=True)
            for key, state in (("g", "RUNNING"), ("3", "RUNNING"), ("esc", "RUNNING"), ("f12", "STOPPED"), ("g", "RUNNING")):
                press(key)
                pc.sleep(2)
                print(f"after {key}: {(shown := strip(pc))!r}", flush=True)
                ImageGrab.grab().save(shots / f"real-{key}.png")
                play.must(state in shown, f"after the key {key} the strip must show {state}")
            if shutil.which("claude"):
                claude_code(Path(scratch) / "pc")
            subprocess.run([sys.executable, "-c", "import demo; demo.small_screen()"], cwd=Path(scratch) / "pc")
            # The menu "View", and in it "Zoom Out": then the whole window fits on a small screen.
            print("the screen:", user32.GetSystemMetrics(0), "x", user32.GetSystemMetrics(1), flush=True)
            press("alt", "v")
            pc.sleep(1)
            ImageGrab.grab().save(shots / "real-menu.png")
            press("o")
            pc.sleep(2)
            ImageGrab.grab().save(shots / "real-zoom-out.png")
            user32.PostMessageW(handle, CLOSE, 0, 0)
            code = pc.process.wait(timeout=60)
            print("closed with its X, code", code, flush=True)
            play.must(code == 0, "a window that is closed must end well")
        finally:
            pc.stop()


if __name__ == "__main__":
    main()
