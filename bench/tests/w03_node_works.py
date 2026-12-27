"""W03 "Node works": Node and npm, unchanged, in world 0 on our own kernel.

The image out/node-slice/ is the one of W01 with a world of 1 GB, in which
Node and npm are. There is no network yet, so npm installs a package that
the test makes in the world. One numbered check for each point:

    1  node and npm say their versions, and Node runs a small program that
       uses files, a child process, a worker thread and a timer.
    2  npm makes a package, installs it into a project and runs the test of
       that project, which needs the package.
    3  A web server counts its visitors, who come over localhost, and another
       Node program writes one number after the other. In the middle of it the
       power fails. After the next start and G both go on by themselves: the
       program ends well, and neither its output nor its file has lost a
       number or holds one twice; the server gives the next visitor the next
       number, and nobody has started it again.
    4  back to the moment before the install: the project has no packages.

The broken build bad_wx refuses memory that is writable and runnable at once.
Node cannot work without it, so it must fail at check 1.

It needs the package mcp, like W01. The test builds nothing. Build first:
python3 tools/build.py node-slice.
"""

import json
import re
import time

import t00_first_light as t00
from harness.testing import Failed, show_path
from w01_agent_port import CONNECT, Agent, find_client, output

NAME = "W03"
TITLE = "Node works"
BUILD = "node-slice"
BROKEN = {"bad_wx": 1}

CHECKS = {
    1: "node and npm say their versions, and Node uses files, a child, a thread and a timer",
    2: "npm makes a package, installs it, and the test of the project passes",
    3: "the power fails while a Node program counts and a web server runs; after the next start both go on",
    4: "back to the moment before the install",
}

MEMORY_MB = 2048
NODE_LIMIT = 60         # seconds for one command; they take less than 10 s here
COUNT_TO = 500
RUNS = 8.0              # check 3: so long the program runs before the power fails

PARTS = """
const fs = require("fs"), { execFileSync } = require("child_process"), { Worker } = require("worker_threads");
fs.writeFileSync("/tmp/one", "file ");
process.stdout.write(fs.readFileSync("/tmp/one", "utf8") + execFileSync("echo", ["child"]).toString().trim() + " ");
new Worker("require('worker_threads').parentPort.postMessage('thread ')", { eval: true })
  .on("message", (text) => { process.stdout.write(text); setTimeout(() => console.log("timer"), 20); });
"""
COUNT = """
const fs = require("fs");
let n = 0;
const timer = setInterval(() => {
  fs.appendFileSync("/root/count.txt", ++n + "\\n");
  console.log(n);
  if (n === %d) { clearInterval(timer); console.log("end"); }
}, 40);
""" % COUNT_TO
SERVER = """
let visits = 0;
require("http").createServer((asks, answers) => answers.end("visit " + ++visits + "\\n"))
  .listen(3000, () => console.log("ready"));
"""
VISIT = "wget -q -O - http://localhost:3000/"
FILES = {
    "/root/parts.js": PARTS,
    "/root/count.js": COUNT,
    "/root/server.js": SERVER,
    "/root/lib/package.json": json.dumps({"name": "lib", "version": "1.0.0", "main": "index.js"}),
    "/root/lib/index.js": "exports.add = (a, b) => a + b;\n",
    "/root/app/package.json": json.dumps({"name": "app", "version": "1.0.0", "scripts": {"test": "node test.js"}}),
    "/root/app/test.js": 'console.log(require("lib").add(2, 3) === 5 ? "the package works" : "wrong");\n',
}


def connect(t, pc, x, python, starts):
    t00.start(t, pc, x, starts=starts)
    pc.press("g")
    agent = Agent(pc, python)
    if not (got := agent.answer(CONNECT, "initialize")).get("connected"):
        agent.kill()
        raise Failed(f"the MCP client could not connect: {got}")
    return agent


def good_run(agent, cmd):
    """The output of a command that must end with exit code 0, its seconds, and its moment."""
    text, moment = agent.good("run", NODE_LIMIT + 10.0, cmd=cmd, seconds=NODE_LIMIT)
    head, rest = output(text)
    if not (found := re.match(r"exit 0, (\d+\.\d) s, ", head)):
        raise Failed(f"{cmd!r} must end with exit code 0, but it gave {text[-1500:]!r}")
    return rest, float(found.group(1)), moment


def says(t, agent):
    """Check 1."""
    good_run(agent, "mkdir /root/lib /root/app")
    for path, text in FILES.items():
        agent.good("write", path=path, text=text)
    node, first, _ = good_run(agent, "node --version")
    npm, second, _ = good_run(agent, "npm --version")
    if not re.fullmatch(r"v22\.\d+\.\d+\n?", node) or not re.fullmatch(r"10\.\d+\.\d+\n?", npm):
        raise Failed(f"node says {node!r} and npm says {npm!r}. This image must have Node 22 and npm 10")
    parts, third, _ = good_run(agent, "node /root/parts.js")
    if parts.strip() != "file child thread timer":
        raise Failed(f"the program with a file, a child, a thread and a timer gave {parts!r}")
    t.say(f"node {node.strip()} after {first} s, npm {npm.strip()} after {second} s; file, child, thread and timer after {third} s")


def installs(t, agent):
    """Check 2. Gives the moment before the install."""
    _, _, before = good_run(agent, "cd /root/lib && npm pack")
    text, took, _ = good_run(agent, "cd /root/app && npm install ../lib/lib-1.0.0.tgz && npm test")
    if "added 1 package" not in text or not text.rstrip().endswith("the package works"):
        raise Failed(f"npm must install one package and the test must pass, but it gave {text!r}")
    names, _, _ = good_run(agent, "ls /root/app/node_modules/lib; grep -c lib-1.0.0.tgz /root/app/package-lock.json")
    if names.split()[:2] != ["index.js", "package.json"]:
        raise Failed(f"the installed package must have its two files, but it has {names!r}")
    t.say(f"npm pack, npm install and npm test work: {took} s for the last two")
    return before


def job_of(agent, cmd):
    """Starts a command that does not end. Gives its job number, and what it has written in two seconds."""
    text, _ = agent.good("run", cmd=cmd, seconds=2)
    if not (found := re.match(r"still running after \d+\.\d s as job (\d+), ", text)):
        raise Failed(f"{cmd!r} must go on as a job, but it gave {text!r}")
    return int(found.group(1)), output(text)[1]


def visits(agent, wanted):
    """One command that visits the server; it must be the visitors with these numbers."""
    text, _, _ = good_run(agent, "; ".join([VISIT] * len(wanted)))
    if text.split() != [word for number in wanted for word in ("visit", str(number))]:
        raise Failed(f"the server must count its visitors {wanted}, but it said {text!r}")


def counts_on(t, pc, x, agent, python):
    """Check 3. Gives the new client."""
    server, _ = job_of(agent, "node /root/server.js")
    visits(agent, [1, 2, 3])
    job, written = job_of(agent, "node /root/count.js")
    at_moment = len(written.split())
    pc.sleep(RUNS)
    agent.kill()
    pc.power_cut()
    agent = connect(t, pc, x, python, 2)
    text, error, _ = agent.call("run", cmd="true")
    if not error or f"Still running here: job {server}, {job}." not in text:
        raise Failed(f"after the start the agent must hear that jobs {server} and {job} still run, but it got {text!r}")
    visits(agent, [4, 5])
    text, _ = agent.good("job", NODE_LIMIT + 10.0, job=job, seconds=NODE_LIMIT)
    head, rest = output(text)
    wanted = [str(number) for number in range(1, COUNT_TO + 1)]
    if not head.startswith(f"job {job}: exit 0, ") or rest.split() != wanted + ["end"]:
        raise Failed(f"job {job} must end with exit 0 and every number from 1 to {COUNT_TO} once, but it gave {head!r} and {rest[-200:]!r}")
    # The file is too long for one answer of `read`, so the world compares it.
    same, _, _ = good_run(agent, f"seq {COUNT_TO} | cmp - /root/count.txt && echo same")
    if same.strip() != "same":
        raise Failed(f"/root/count.txt must hold every number once, but cmp says {same!r}")
    t.say(f"job {job} had counted to {at_moment} when its step was saved; the power failed {RUNS:g} s later; "
          f"it went on by itself to {COUNT_TO}, every number once, also in its file")
    t.say(f"the web server, job {server}, had 3 visitors before the power failed and gave the next ones the numbers 4 and 5")
    return agent


def goes_back(t, agent, before):
    """Check 4."""
    agent.good("back", to=before, note="W03")
    text, _, _ = good_run(agent, "ls /root/app; ls /root/lib")
    if text.split() != ["package.json", "test.js", "index.js", "lib-1.0.0.tgz", "package.json"]:
        raise Failed(f"at moment {before} the package must be made and not yet installed, but there is {text!r}")
    t.say(f"moment {before}, before the install and before the power failed: the package is made, and the project has none installed")


def run(t):
    x = t00.TABLE
    pc = t.machine(memory_mb=MEMORY_MB)
    agent = None
    try:
        with t.check(1, CHECKS[1]):
            for name in ("disk.img", "vars.fd"):
                if not (t.image / name).is_file():
                    raise Failed(f"{show_path(t.image / name)} is missing. Build it first: python3 tools/build.py {BUILD}")
            python, _ = find_client()
            began = time.monotonic()
            agent = connect(t, pc, x, python, 1)
            t.say(f"an agent is connected to a world of 1 GB {time.monotonic() - began:.1f} s after the start of QEMU")
            says(t, agent)
        with t.check(2, CHECKS[2]):
            before = installs(t, agent)
        with t.check(3, CHECKS[3]):
            agent = counts_on(t, pc, x, agent, python)
        with t.check(4, CHECKS[4]):
            goes_back(t, agent, before)
            t.shot(pc.screenshot(), "4-steps")
            agent.close()
            t.disk_is_right(pc)
    finally:
        if agent is not None:
            agent.kill()
