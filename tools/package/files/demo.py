#!/usr/bin/env python3
"""Demonstrimi 1 i Pilot OS. Lidhet me porten e agjentit (127.0.0.1:4555) dhe punon brenda si nje agjent.

It speaks MCP, one JSON message per line, as any agent does. It needs only
Python 3.8 or newer. The PC must be on: nis-windows.bat or nis-linux-mac.sh.
"""

import json
import re
import socket
import sys
import time

PLACE = ("127.0.0.1", 4555)
VISIT = "wget -q -O - http://localhost:3000/"
START = "nis-windows.bat" if sys.platform == "win32" else "sh nis-linux-mac.sh"


class Gone(Exception):
    """The PC is off."""


class Wrong(Exception):
    """A step did not give what it must give."""


def say(text="", end="\n"):
    print(text, end=end, flush=True)


def small_screen():
    """On a small laptop the lower end of the window lies outside the screen, and the four digits stand there."""
    if sys.platform != "win32":
        return
    import ctypes
    ctypes.windll.user32.SetProcessDPIAware()       # else Windows gives the height in points of its own
    # The window is 825 points high, and Windows does not put it at the very top.
    if ctypes.windll.user32.GetSystemMetrics(1) < 1000:
        say("Ekrani yt eshte i vogel. Ne dritaren e Pilot OS kliko View, pastaj Zoom Out, qe te shihet e tera.")


class Pilot:
    """One connection to the agent port."""

    def __init__(self, hint):
        told = False
        while True:
            self.rest, self.number = b"", 0
            try:
                self.link = socket.create_connection(PLACE, timeout=3)
                self.link.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                # An empty line first: it ends what an earlier client may have left.
                self.send(b"\n")
                self.ask("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "demo", "version": "4"}})
                break
            except (OSError, Gone):
                # Nobody is there, or a PC that is just being closed: Windows lets us in for a moment longer.
                if not told:
                    say(f"    {hint}")
                    told = True
                time.sleep(1)
        self.send(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}).encode() + b"\n")
        # The first call after a start tells the agent what has happened, and does nothing else.
        self.news, _ = self.tool("run", cmd="true", seconds=5)

    def send(self, piece):
        try:
            self.link.settimeout(None)
            self.link.sendall(piece)
        except OSError:
            raise Gone from None

    def line(self, patience):
        """The next line, or None if nothing came for so many seconds."""
        while b"\n" not in self.rest:
            self.link.settimeout(patience)
            try:
                piece = self.link.recv(65536)
            except socket.timeout:
                return None
            except OSError:
                raise Gone from None
            if not piece:
                raise Gone
            self.rest += piece
        line, self.rest = self.rest.split(b"\n", 1)
        return line

    def ask(self, method, params):
        self.number += 1
        self.send(json.dumps({"jsonrpc": "2.0", "id": self.number, "method": method, "params": params}).encode() + b"\n")
        told = False
        while True:
            line = self.line(None if told else 2 if method == "initialize" else 90)
            if line is None:
                say("    Shtyp G ne dritaren e Pilot OS (deri sa shiriti te behet blu)."
                    if method == "initialize" else "    Po pres. Nese shiriti eshte i kuq, shtyp G.")
                told = True
                continue
            try:
                got = json.loads(line)
            except ValueError:
                continue
            if got.get("id") == self.number:
                return got

    def tool(self, name, **arguments):
        """Calls a tool. Gives its text, and whether it is an error."""
        got = self.ask("tools/call", {"name": name, "arguments": arguments})
        if "result" not in got:
            raise Wrong(json.dumps(got)[:300])
        text = "".join(part.get("text", "") for part in got["result"]["content"])
        return text, bool(got["result"].get("isError"))

    def run(self, cmd, seconds=170):
        """A command that must end well. Gives its output and its moment."""
        text, error = self.tool("run", cmd=cmd, seconds=seconds)
        # The first line is the exit code, the last one the saved moment.
        found = re.fullmatch(r"exit 0, [^\n]*\n(.*?)\n?\[moment (\d+), record [^\n]*\]", text, re.DOTALL)
        if error or not found:
            raise Wrong(f"{cmd}: {text[:600]}")
        return found.group(1).strip(), int(found.group(2))


def show(text):
    for line in text.splitlines():
        say(f"    {line}")


def since(began):
    return f"{time.monotonic() - began:.0f} sekonda"


def visitors(pilot, first, count):
    """So many visitors come to the server. They must get these numbers."""
    text, moment = pilot.run("; ".join([VISIT] * count))
    show(text)
    if text.split() != [word for n in range(first, first + count) for word in ("vizitori", str(n))]:
        raise Wrong(f"prisja vizitoret nga {first}")
    return moment


def internet(pilot):
    """A package from the real registry. If this PC has no internet, that is no failure of the demonstration."""
    say()
    say("[6] AI INSTALON NJE PAKETE NGA INTERNETI I VERTETE (vetem lexim)")
    # npm asks three times, with long breaks. One quick question first.
    text, error = pilot.tool("run", cmd="wget -q -O /dev/null http://registry.npmjs.org/cowsay", seconds=60)
    if error or not text.startswith("exit 0"):
        say("    Pilot OS nuk e arriti depon e npm. Nese ky kompjuter ka internet, dergoma kete tekst:")
        show(text[-900:])
        return
    began = time.monotonic()
    text, error = pilot.tool("run", cmd="mkdir -p /root/net && cd /root/net && npm init -y >/dev/null && npm install cowsay && npx cowsay Pershendetje nga Pilot OS", seconds=170)
    if not error and text.startswith("exit 0"):
        show("\n".join(text.splitlines()[1:-1]))
        say(f"    ({since(began)})")
    else:
        say("    Kjo nuk shkoi. Dergoma kete tekst:")
        show(text[-900:])


def demo():
    say("PILOT OS, DEMONSTRIMI 1: PUNA E AI-se (rreth 3 minuta)")
    say("Cdo hap shihet edhe ne dritaren e Pilot OS.")
    small_screen()
    say()
    pilot = Pilot(f"Pilot OS nuk eshte i ndezur. Nise: {START}")

    say("[1] CKA KA BRENDA")
    text, _ = pilot.run("echo node $(node --version); echo npm $(npm --version); git --version; python3 --version")
    show(text)
    # What an earlier demonstration may have left: its server and its packages.
    pilot.run("pkill -f '[n]ode server.js'; rm -rf /root/demo/node_modules")

    say()
    say("[2] INSTALOJ NJE PROJEKT ME NPM (prit pak)")
    began = time.monotonic()
    text, _ = pilot.run("cd /root/demo && npm install")
    show(text)
    say(f"    ({since(began)})")

    say()
    say("[3] NIS SERVERIN E PROJEKTIT. VIJNE TRE VIZITORE")
    text, error = pilot.tool("run", cmd="cd /root/demo && node server.js", seconds=1)
    job = re.search(r"as job (\d+)", text)
    if error or not job:
        raise Wrong(text[:600])
    for _ in range(60):
        if "gati" in text:
            break
        text, _ = pilot.tool("job", job=int(job.group(1)), seconds=1)
    else:
        raise Wrong(f"serveri nuk u nis: {text[:600]}")
    visitors(pilot, 1, 3)

    say()
    say("[4] TANI BEJ SIKUR IKU RRYMA")
    say("    MBYLLE dritaren e Pilot OS me X. Asgje nuk prishet.")
    try:
        while pilot.line(3600) is not None:
            pass
    except Gone:
        pass
    say("    Dritarja u mbyll. Nje kompjuter i zakonshem tani do i kishte harruar programet.")
    pilot = Pilot(f"NISE PRAPE: {START}")
    if not re.search(rf"Still running here: job [^.]*\b{job.group(1)}\b", pilot.news):
        raise Wrong(f"serveri nuk punon me: {pilot.news[:600]}")
    say("    U kthye. Askush nuk e nisi serverin prape. Vjen vizitori tjeter:")
    before = visitors(pilot, 4, 1)

    say()
    say("[5] TANI E PRISH KREJT SISTEMIN BRENDA")
    say("    rm -rf /bin /lib /lib64 /usr /etc /root/demo")
    pilot.tool("run", cmd="rm -rf /bin /lib /lib64 /usr /etc /root/demo", seconds=60)
    text, _ = pilot.tool("run", cmd="ls /", seconds=20)
    say("    Provoj ls, dhe sistemi pergjigjet:")
    show("\n".join(text.splitlines()[:3]))
    say("    Kthehem nje hap prapa...")
    began = time.monotonic()
    text, error = pilot.tool("back", to=before, note="demonstrimi")
    took = time.monotonic() - began
    if error:
        raise Wrong(text[:600])
    say(f"    U kthye per {took:.2f} sekonda. Serveri punon prape:")
    visitors(pilot, 5, 1)

    internet(pilot)
    say()
    say("U KRY. Serveri eshte ende aty. Tash shiko demonstrimin 2, me parate: demo-pagesa")


def main():
    try:
        demo()
        return 0
    except Gone:
        say("\nPilot OS u mbyll. Nise prape dhe pastaj nise edhe demonstrimin.")
    except Wrong as why:
        say(f"\nDicka nuk shkoi si duhet. Bej nje foto te kesaj dritareje dhe dergoma.\n{why}")
    except KeyboardInterrupt:
        say("\nU ndal.")
    return 1


if __name__ == "__main__":
    sys.exit(main())
