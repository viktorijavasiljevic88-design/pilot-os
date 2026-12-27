#!/usr/bin/env python3
"""Connects an MCP client to the agent port of Pilot OS (contract, section 12.3).

    python3 bridge.py SOCKET          a unix socket, for example run/agent0.sock
    python3 bridge.py HOST:PORT       a TCP port, for example 127.0.0.1:4555

An MCP client (Claude Code, Codex and others) starts this program and speaks
to it on standard input and output. It carries the bytes to the serial port
COM3 of the PC and back, and changes nothing in them. COM3 is the third
"-serial" of QEMU, either as a unix socket or as a TCP port:

    -serial file:com1.log -serial null -serial unix:agent0.sock,server=on,wait=off
    -serial file:com1.log -serial null -serial tcp:127.0.0.1:4555,server=on,wait=off
                                                      (the only way on Windows)

The TCP port has no password: whoever reaches it is root in the world. So use
127.0.0.1 and nothing else. Only one client at a time gets an answer: a second
one waits until the first has gone.

While the PC is stopped (before the key G, and after F12) nothing is answered.

It needs only Python 3.8 or newer, and runs on Linux, macOS and Windows.
Problems are told on standard error. The exit code is 0 if the client has
ended, and 1 if there was no connection or the PC went away.
"""

import os
import re
import select
import socket
import sys
import threading
import time

# After the client has closed its side, answers may still be on their way.
# This program ends when nothing has come for this long.
GRACE = 1.0
PIECE = 65536


def problem(text):
    print(f"bridge.py: {text}", file=sys.stderr, flush=True)


def connect(where):
    """The connection to the agent port. Raises OSError, or ValueError if this computer cannot do it."""
    # A Windows path has a backslash, so C:\\x is no HOST:PORT.
    found = re.fullmatch(r"\[?([^/\\\]]*)\]?:(\d{1,5})", where)
    if found and not os.path.exists(where):
        link = socket.create_connection((found.group(1) or "127.0.0.1", int(found.group(2))), timeout=10)
        link.settimeout(None)       # no limit from here on: a command may take minutes, and a stop too
        link.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        return link
    if not hasattr(socket, "AF_UNIX"):
        raise ValueError("Python on this computer has no unix sockets. Give QEMU a TCP port (see the top of this file) and write HOST:PORT")
    link = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    link.connect(where)
    return link


def from_client(link, client_ended):
    """Standard input to the PC, until the client closes it. Runs in a thread of its own."""
    try:
        while piece := os.read(0, PIECE):
            link.sendall(piece)
    except OSError:
        pass                        # the PC went away; the other direction says so
    client_ended.set()


def to_client(link, client_ended):
    """The PC to standard output. Gives the exit code."""
    last = time.monotonic()
    while True:
        # Not a time limit of the socket: that would also cut off a long
        # message to a PC that is stopped and does not read now.
        if not select.select([link], [], [], 0.25)[0]:
            if client_ended.is_set() and time.monotonic() - last >= GRACE:
                return 0
            continue
        try:
            piece = link.recv(PIECE)
        except OSError as why:
            piece = b""
            problem(f"the connection broke: {why}")
        if not piece:
            if client_ended.is_set():
                return 0
            problem("the PC has closed the connection. Is it still on?")
            return 1
        last = time.monotonic()
        sys.stdout.buffer.write(piece)
        sys.stdout.buffer.flush()


def main():
    if len(sys.argv) != 2 or sys.argv[1] in ("-h", "--help"):
        print(__doc__, file=sys.stderr)
        return 0 if len(sys.argv) == 2 else 2
    if os.name == "nt":
        # Windows would change line ends and stop at a byte 0x1A.
        import msvcrt
        msvcrt.setmode(0, os.O_BINARY)
    where = sys.argv[1]
    try:
        link = connect(where)
    except (OSError, ValueError) as why:
        problem(f"no connection to {where}: {why}. Is the PC on, and is its serial port there?")
        return 1
    # An empty line first. If an earlier client went away in the middle of a
    # line, that line ends here, and the first line of this one is whole.
    link.sendall(b"\n")
    client_ended = threading.Event()
    threading.Thread(target=from_client, args=(link, client_ended), daemon=True).start()
    try:
        return to_client(link, client_ended)
    except BrokenPipeError:
        return 0                    # the client does not listen any more
    except KeyboardInterrupt:
        return 130


if __name__ == "__main__":
    code = main()
    # The other thread may still wait for standard input. Do not wait for it.
    sys.stderr.flush()
    os._exit(code)
