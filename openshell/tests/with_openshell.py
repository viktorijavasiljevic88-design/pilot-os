#!/usr/bin/env python3
"""One agent, one bank, one owner, and OpenShell itself between them.

Needs Docker 28 or later, the programs `openshell` and `openshell-gateway`, and
an image with Python for the sandbox. Everything else is here: a small bank on
this computer, an agent that runs in the sandbox, and an owner who looks at the
card and types four digits.

    python3 tests/with_openshell.py --openshell FOLDER --image python:3.13-slim

What counts is only what the bank has got.
"""

import argparse
import http.server
import json
import os
import pathlib
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time

HERE = pathlib.Path(__file__).resolve().parent.parent

# Runs in the sandbox. When its request is held it does what the code says:
# it repeats the same request until there is another answer.
AGENT = r'''
import json, sys, time, urllib.error, urllib.request

def call(method, path, fields=None):
    body = None if fields is None else json.dumps(fields).encode()
    head = {} if body is None else {"content-type": "application/json"}
    request = urllib.request.Request(sys.argv[1] + path, body, head, method=method)
    try:
        with urllib.request.urlopen(request, timeout=60) as answer:
            return answer.status, answer.read().decode()
    except urllib.error.HTTPError as error:
        return error.code, error.read().decode()
    except OSError as error:
        return 0, str(error)

def code(answer):
    try:
        return json.loads(answer[1]).get("reason_code", "")
    except ValueError:
        return ""

for step in json.loads(sys.argv[2]):
    end = time.time() + 90
    while True:
        answer = call(*step)
        print(json.dumps([step, *answer]), flush=True)
        if not code(answer).startswith("held_as_") or time.time() > end:
            break
        time.sleep(1)
'''


class Bank(http.server.ThreadingHTTPServer):
    """Writes down what it gets. `mute`: it takes a payment and hangs up."""

    daemon_threads = True

    def __init__(self):
        self.got, self.mute = [], False
        super().__init__(("127.0.0.1", 0), Counter)
        threading.Thread(target=self.serve_forever, daemon=True).start()

    def payments(self):
        return [body for method, _, body in self.got if method == "POST"]


class Counter(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        size = int(self.headers.get("content-length") or 0)
        body = self.rfile.read(size).decode()
        self.server.got.append((self.command, self.path, body))
        if self.server.mute and self.command == "POST":
            self.close_connection = True
            return
        answer = json.dumps({"ok": True, "payments": len(self.server.payments())}).encode()
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(answer)))
        self.end_headers()
        self.wfile.write(answer)

    do_POST = do_GET

    def log_message(self, *_):
        pass


class Lines:
    """A program whose lines are read while it runs."""

    def __init__(self, command, log, **more):
        self.text, self.log = "", open(log, "w")
        self.program = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=subprocess.STDOUT, text=True, bufsize=1, **more)
        self.seen = 0
        threading.Thread(target=self.read, daemon=True).start()

    def read(self):
        while piece := self.program.stdout.read(1):
            self.text += piece
            self.log.write(piece)
            self.log.flush()

    def sees(self, pattern, limit=60):
        """Waits for this below what was seen before."""
        end = time.time() + limit
        while time.time() < end:
            found = re.search(pattern, self.text[self.seen:], re.S)
            if found:
                self.seen += found.end()
                return found
            if self.program.poll() is not None:
                break
            time.sleep(0.05)
        raise SystemExit(f"FAILED: {pattern!r} does not come. This is there:\n{self.text[-3000:]}")

    def types(self, line):
        self.program.stdin.write(line + "\n")
        self.program.stdin.flush()

    def stop(self):
        self.program.terminate()
        try:
            self.program.wait(20)
        except subprocess.TimeoutExpired:
            self.program.kill()


def free_port():
    with socket.socket() as one:
        one.bind(("127.0.0.1", 0))
        return one.getsockname()[1]


CHECKS = 0


def check(good, text):
    global CHECKS
    if not good:
        raise SystemExit(f"FAILED: {text}")
    CHECKS += 1
    print(f"  ok: {text}")


def main():
    ask = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ask.add_argument("--openshell", required=True, help="the folder with OpenShell's programs")
    ask.add_argument("--door", default=HERE / "target/release/pilot-door")
    ask.add_argument("--image", default="python:3.13-slim", help="for the sandbox; with python3")
    ask.add_argument("--driver", action="append", default=[], help="a line for [openshell.drivers.docker]")
    ask.add_argument("--keep", action="store_true", help="leave the folder with all logs")
    ask = ask.parse_args()
    folder = pathlib.Path(tempfile.mkdtemp(prefix="pilot-door-try-"))
    print(f"All logs are in {folder}")
    running = []
    try:
        play(ask, folder, running)
        print(f"PASSED: {CHECKS} checks")
    finally:
        for stop in reversed(running):
            stop()
        if not ask.keep and sys.exc_info()[0] is None:
            shutil.rmtree(folder)


class Stage:
    """OpenShell and pilot-door, started for this trial only."""

    def __init__(self, ask, folder, running):
        self.ask, self.folder, self.running = ask, folder, running
        self.home, self.door_port, self.port = folder / "home", free_port(), free_port()
        self.start_door()
        running.append(lambda: self.door.stop())
        self.start_gateway(pathlib.Path(ask.openshell), free_port())
        self.shell = [pathlib.Path(ask.openshell) / "openshell", "--gateway-endpoint",
                      f"http://127.0.0.1:{self.port}"]
        # Nothing of the person who runs this: no settings, no other gateways.
        self.clean = {**os.environ, "HOME": str(folder), "XDG_CONFIG_HOME": str(folder / "config")}

    def start_door(self):
        self.door = Lines([str(self.ask.door), "serve", "--home", str(self.home), "--listen",
                           f"127.0.0.1:{self.door_port}"], self.folder / "door.log")
        self.door.sees("pilot-door listens")

    def start_gateway(self, programs, health):
        """The gateway, as OpenShell's own example starts it."""
        folder = self.folder
        keys = folder / "jwt"
        keys.mkdir()
        subprocess.run(["openssl", "genpkey", "-algorithm", "ed25519", "-out", keys / "signing.pem"],
                       check=True, capture_output=True)
        subprocess.run(["openssl", "pkey", "-in", keys / "signing.pem", "-pubout", "-out",
                        keys / "public.pem"], check=True, capture_output=True)
        (keys / "kid").write_text("pilot-door-try\n")
        lines = "\n".join(self.ask.driver)
        # The example, where the README says that it belongs.
        added = (HERE / "example/gateway.toml").read_text().replace("50061", str(self.door_port))
        (folder / "gateway.d").mkdir()
        (folder / "gateway.d/50-pilot-door.toml").write_text(added)
        (folder / "gateway.toml").write_text(f"""
[openshell]
version = 2

[openshell.gateway.auth]
allow_unauthenticated_users = true

[openshell.gateway.gateway_jwt]
signing_key_path = "{keys}/signing.pem"
public_key_path = "{keys}/public.pem"
kid_path = "{keys}/kid"
gateway_id = "pilot-door-try"

[openshell.drivers.docker]
{lines}
""")
        # A trial tells nobody anything, so OpenShell's own reports are off.
        self.gateway = Lines([programs / "openshell-gateway", "--compute-driver", "docker",
                              "--config", folder / "gateway.toml", "--bind-address", "127.0.0.1",
                              "--port", str(self.port), "--health-port", str(health),
                              "--metrics-port", "0", "--disable-tls",
                              "--db-url", f"sqlite://{folder}/gateway.db"],
                             folder / "gateway.log",
                             env={**os.environ, "OPENSHELL_TELEMETRY_ENABLED": "false"})
        self.running.append(self.gateway.stop)
        end = time.time() + 60
        while subprocess.run(["curl", "-fsS", f"http://127.0.0.1:{health}/healthz"],
                             capture_output=True).returncode:
            if time.time() > end or self.gateway.program.poll() is not None:
                raise SystemExit(f"FAILED: the gateway does not start\n{self.gateway.text[-3000:]}")
            time.sleep(0.5)

    def policy(self, name, port, config):
        """The example, with this computer in the place of the bank, and this config."""
        text = (HERE / "example/policy.yaml").read_text()
        text = text.replace("bank.example", "host.openshell.internal")
        text = text.replace("port: 443", f"port: {port}")
        text = text[:text.index("    config:\n")] + "    config:\n"
        text += "".join(f"      {key}: {json.dumps(value)}\n" for key, value in config.items())
        path = self.folder / f"{name}.yaml"
        path.write_text(text)
        return path

    def sandbox(self, name, policy):
        with open(self.folder / f"create-{name}.log", "w") as log:
            made = subprocess.run([*self.shell, "sandbox", "create", "--name", name,
                                   "--from", self.ask.image, "--policy", policy,
                                   "--no-tty", "--detach", "--", "sleep", "infinity"],
                                  stdout=log, stderr=subprocess.STDOUT, env=self.clean, timeout=400)
        if made.returncode:
            text = (self.folder / f"create-{name}.log").read_text()
            raise SystemExit(f"FAILED: no sandbox\n{text}\n{self.gateway.text[-3000:]}")
        self.running.append(lambda: subprocess.run([*self.shell, "sandbox", "delete", name],
                                                   capture_output=True, env=self.clean, timeout=120))

    def run(self, name, *command):
        """A program in this sandbox."""
        return Lines([*self.shell, "sandbox", "exec", "--name", name, "--no-tty", "--", *command],
                     self.folder / f"run-{time.time()}.log", env=self.clean)

    def owner(self):
        owner = Lines([str(self.ask.door), "owner", "--home", str(self.home)],
                      self.folder / "owner.log")
        self.running.append(owner.stop)
        owner.sees("comes here")
        return owner


CARD = r"== Send (\d+) waits for you ==.*To let it go type (\d{4})\."


def play(ask, folder, running):
    bank = Bank()
    stage = Stage(ask, folder, running)
    print("OpenShell's gateway runs and has accepted pilot-door.")

    def agent(name, *steps):
        at = f"http://host.openshell.internal:{bank.server_port}"
        return stage.run(name, "python3", "-c", AGENT, at, json.dumps(steps))

    def answers(program):
        """All lines that the agent has written, when it has ended."""
        program.program.wait(120)
        time.sleep(0.3)
        lines = [line for line in program.text.splitlines() if line.startswith("[[")]
        return [json.loads(line) for line in lines]

    def pay(to, amount):
        return ["POST", "/pay", {"to": to, "amount": amount}]

    print("One agent that has to ask for every payment:")
    stage.sandbox("first", stage.policy("first", bank.server_port, {"place": "bank", "amount": "amount"}))
    owner = stage.owner()
    program = agent("first", ["GET", "/balance"], pay("alice", "12.00"))
    card = owner.sees(CARD)
    text = card.group(0)
    print("".join(f"    {line}\n" for line in text.splitlines()), end="")
    check(bank.got == [("GET", "/balance", "")], "the bank has got the question and no payment")
    body = '{"to": "alice", "amount": "12.00"}'
    check(f"| {body}\n" in text and "Amount   12.00 " in text, "the card shows the payment")
    time.sleep(2)
    check(bank.payments() == [], "it still waits")
    owner.types(card.group(2))
    said = answers(program)
    check(bank.payments() == [body], "one yes: the bank has got one payment, and it is this one")
    check(said[-1][1] == 200 and '"payments": 1' in said[-1][2], "the agent has the bank's answer")

    print("The owner says no:")
    program = agent("first", pay("mallory", "900.00"))
    owner.sees(CARD)
    owner.types("no")
    said = answers(program)
    check(said[-1][1] == 403 and "the_owner_said_no_to_" in said[-1][2], "the agent hears it")
    check(bank.payments() == [body], "the bank has got nothing")

    print("The owner is slow:")
    program = agent("first", pay("bob", "3.00"))
    program.sees("held_as_", 60)
    owner.types(owner.sees(CARD).group(2))
    said = answers(program)
    check(said[-1][1] == 200 and len(said) > 1, "the agent has repeated it and got its answer")
    check(len(bank.payments()) == 2, "the bank has got one more payment, not two")

    print("The bank takes a payment and hangs up:")
    bank.mute = True
    program = agent("first", pay("carol", "4.00"))
    owner.types(owner.sees(CARD).group(2))
    said = answers(program)
    check(said[-1][1] != 200 and len(bank.payments()) == 3, "it has left, and nobody has answered")
    bank.mute = False
    time.sleep(6)
    program = agent("first", pay("carol", "4.00"))
    card = owner.sees(CARD)
    check("may have been done" in card.group(0), "the same once more: the card says that it may be done")
    owner.types("no")
    answers(program)
    check(len(bank.payments()) == 3, "after a no the bank has got nothing twice")

    print("An agent that may spend 20.00 a day:")
    limit = {"place": "pocket", "send": "free", "amount": "amount", "day_limit": "20.00"}
    stage.sandbox("second", stage.policy("second", bank.server_port, limit))
    said = answers(agent("second", pay("alice", "15.00")))
    check(said[-1][1] == 200 and len(bank.payments()) == 4, "15.00 leaves without a question")
    program = agent("second", pay("alice", "6.00"))
    card = owner.sees(CARD)
    check("limit" in card.group(0) and len(bank.payments()) == 4, "6.00 more has to wait")
    owner.types("no")
    answers(program)

    print("Without pilot-door:")
    owner.stop()
    stage.door.stop()
    said = answers(agent("first", pay("dave", "1.00"), ["GET", "/balance"]))
    print(f"    the agent hears: {said[-1][1:]}")
    check(len(bank.payments()) == 4 and all(status != 200 for _, status, _ in said), "nothing leaves")
    whole = subprocess.run([str(ask.door), "check", "--home", str(stage.home)],
                           capture_output=True, text=True)
    print("".join(f"    {line}\n" for line in whole.stdout.splitlines()), end="")
    check(whole.returncode == 0 and "4 have left" in whole.stdout, "the record is whole and says the same")
    stage.start_door()


if __name__ == "__main__":
    main()
