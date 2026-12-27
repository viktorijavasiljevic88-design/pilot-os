# Pilot OS (working name)

An operating system for AI agents, with its own small kernel. It is not based on Linux.

**Status on 27 December 2026: version 1 is almost built. Of its 24 acceptance tests, 21 pass. Three are open: T04 and T05, in which somebody attacks the system from the inside, are not written yet, and T23, the test of all tests, waits for them.** All of this in QEMU, a program that imitates a PC: with an imitated processor, and also with the real processor of the computer ([notes](docs/build-notes/tried.md)). It has never started a real PC.

For each test that passes we also break the system on purpose, one protection at a time, and the test must notice it. So far the tests noticed each of the 50 broken builds.

What works today:

**A whole computer for the agent**

- The system starts in the emulator QEMU with its own boot program, its own kernel and the owner's screen with the stop button. Under Linux and Windows the processor of the computer can run its programs directly. That is much faster than an imitated one.
- The agent gets a computer of its own inside the system, and it is root there. It may change everything in it, even the running part of our system that answers its programs. If it wrecks that part, the last good moment comes back by itself.
- Unchanged Linux programs run on our own kernel: the BusyBox shell, Node 22, npm 10, bash 5.2, git 2.43, Python 3.12, curl 8.5, jq 1.7, GNU make 4.3, and about 200 of the usual commands, such as `ls`, `grep`, `sed`, `find`, `tar`, `ps`, `top`, `lsof`, `sqlite3`, `perl` and `rg`. Long test scripts for them print the same as on Linux.
- `npm install` works through the network. In our test it asks a server that has the saved answers of the npm registry, and each of the 4,848 files is then as on Linux. On clean machines with Windows and Linux it has also installed packages from the real registry.
- An MCP client on your PC, for example Claude Code, can connect and work in that inner computer: run commands, read and write files, go back. An AI model has worked in it once, for under two minutes: it wrote a small web service with tests, deleted `/bin` and `/usr/lib` on purpose, and went back with one call. The service then still ran, with its data ([notes](docs/build-notes/tried.md)).
- A server inside the inner computer can be reached by the other programs there on `localhost`, as an agent does it when it tests a web program. Nobody outside can reach it.
- Two inner computers can run side by side, each with an agent of its own. If one of them fills its part of the disk, or cannot be read any more, the other one goes on.
- In the test bench, where our Linux layer runs as a normal program on Linux: a project with React 19, TypeScript and Vite 7. `npm ci` over a network, the type check and the build give the same files as on Linux. The development server runs, and when the agent changes a file the browser gets the new page.

**Going back, and power cuts**

- After each step the whole inner computer is saved on the disk, running programs included. The agent and the owner can go back to an earlier step. A program that counted then goes on from there, without a gap, also through a pipe.
- If the power goes, the system starts again where it was. In our test a Node program counts, the PC is switched off in the middle, and after the next start the program goes on and ends well, with no number lost and none twice. A web server that ran beside it goes on too, without being started again.
- In another test the PC is switched off while a script makes 60 git commits and a Python program fills a database. After the next start both go on, and every commit and every row is there once.
- In a simulation: more than 30,000 power cuts at random moments, and nothing that was confirmed got lost.
- If the disk stops answering, both inner computers stop by themselves within 35 seconds. The agent hears of a step only when it is safe on the disk.
- In a test in which nobody did anything for a minute, the whole emulated PC used less than one second of processor time.

**What may leave**

- What the agent wants to send is held until the owner says yes, if the owner's rules say so. The screen shows the request with every byte that would leave. Behind the last byte stand four digits, and typing them lets it go. In the emulator a payment to a test bank goes this way: the bank has nothing before the digits, and afterwards exactly this request, once.
- Nothing is sent twice by accident. The agent pays, goes back to before, and pays again: the bank gets one payment. The same holds if the power fails while the bank has not answered yet. Then the screen says that the payment may have been sent, and the owner decides.
- The owner types passwords and API keys on this screen, too. They are encrypted at once for one server, and the agent never sees them. If a server sends the key back, the agent reads `[key hidden]` instead. After a test we search the whole memory of the PC, its disk and every network packet: the key is in none of them.
- If an agent has read from a place that could trick it, for example news, the owner's rules can say that everything it sends afterwards waits for a yes.
- Everything that leaves is in the record. After a random day of 200 actions and three power cuts, the servers and the record have the same requests, byte for byte. The network program sees only encrypted bytes.
- In a simulation: 1,500 random runs of an agent and 700 random days, and nothing left twice by accident or without its record.

**The record and the disk**

- Everything the agent does is written into a record that only grows. A changed bit in it, or an older copy of the whole disk, is noticed at the next start.
- A second program, `tools/check.py`, reads the disk and says whether all is right. The agent that wrote it knew only the written plan and never saw the code that makes the disk. It finds nothing wrong on the disks of our test runs, power cuts included, and it names each bit that we changed on purpose.
- The disk and the network card can reach only the memory that the kernel has given them. In our tests a card that was told to use other memory was shut out at its first try, and a PC without this protection is refused at the start.

Not there yet: the inner computers have been attacked only in small parts. An AI model has worked in one only once. The package for people was played from beginning to end on clean machines with Windows and Linux, by a program that presses the keys, but not by a person at home, and nobody has tried it on a Mac. The speed has been compared with Linux only on computers that are virtual themselves. That is a hint for us and no claim. Some processors can leak data from one program to another (Spectre and its kin). Linux protects itself against that; we do not yet. And the system has never started a real PC.

## The idea

- Goal: the AI agent gets a whole computer and has full root on it.
- Goal: a small protected layer sits below root. The agent cannot change it. It holds four things:
  - the history, so the owner can go back to any kept moment with programs still running
  - passwords and API keys
  - the stop button
  - the way out: things the agent wants to send to the outside wait there until the owner's rules allow them
- Goal: Linux programs from a tested list run without changes. The list grows.
- Goal: it works with the agent programs and model services on a tested list, through MCP (a common standard for tools) and the usual model API formats.

"Small" means: the protected layer may have at most 12,000 lines of our own code. Open-source libraries add about 260,000, mostly encryption.

## The plan

1. First version in an emulator: our own kernel starts, the agent has full root, and the protected layer holds when we attack it ourselves.
2. First public release: a download that runs in QEMU on your own Intel or AMD PC; npm, git and Python work, and an AI agent runs inside.
3. Proof: an outside review, a fair comparison with Linux, and a count of real users. A public break-in challenge is planned.
4. First real PC: install from a USB stick on one or two exact models.
5. Linux as a guest inside it, for Docker and graphics-card programs; Wi-Fi.
6. Normal PCs and laptops.
7. Competing with Linux, starting with computers that AI agents run.

Next to these stages we try one part on its own: the way out, as an add-on for NVIDIA's OpenShell. It asks before anything leaves, and it keeps a record. That shows early whether people want it. It is written, and it works with the released OpenShell in our trial: [openshell/README.md](openshell/README.md).

## Try it

Tested on one machine only, with Ubuntu 24.04. You need Rust (with rustup), Python 3 with Pillow, and the packages `qemu-system-x86`, `ovmf` and `mtools`.

```
python3 tools/build.py first-light     builds the smallest image: kernel, screen, stop button
python3 bench/run.py T00               starts it in QEMU, presses G and F12, checks the screen
```

With the shell inside (the first command needs root, because it also checks BusyBox on real Linux in a private folder):

```
sudo python3 seed/fetch.py             fetches BusyBox and checks it
python3 tools/build.py world-slice     builds the image with BusyBox inside
python3 bench/run.py W00               runs commands in it, stops it with F12, takes it back to an earlier moment
```

The acceptance tests, with two inner computers and test servers (15 to 25 minutes on a PC with 4 cores; they need `openssl` for the keys of the servers):

```
python3 tools/build.py test            builds the image with two worlds
python3 bench/run.py T01 T07 T08 T09 T10     start and stop, a disk that hangs, damage, power cuts
python3 world/build.py                       builds our Linux layer for the test bench: T11 needs it
python3 bench/run.py T02 T03 T11 T21         root changes the running system, wrecks it, goes back; and a PC that sleeps
python3 bench/run.py T06 T12 T13 T14 T15 T16 T17     what may leave: scrambled, asked, once, one total, no key, what was read, the list
python3 tools/build.py full            builds the image with a small record
python3 bench/run.py T24               a disk that fills up
python3 bench/run.py T22               the size of our own code, and the licences of all other code
python3 bench/run.py --broken T12      builds five broken systems; the test must fail on each of them
```

With the connection for an AI agent (the test needs the Python package `mcp`):

```
python3 tools/build.py agent-slice     builds the image
python3 bench/run.py W01               an MCP client works in it as root, goes back, wrecks it, and it comes back
python3 bench/run.py W02               switches the PC off in the middle of the work, and it goes on after the next start
python3 bench/run.py T18               the official MCP client reads, pays with the owner's yes, and goes back (needs the image `test`)
```

How to connect your own client: `docs/build-notes/agent-slice.md`, section 2.

With Node and npm inside (about 300 MB of downloads and disk; the PC in the emulator gets 2 GB of memory):

```
sudo python3 seed/fetch.py
python3 seed/fetch_npm.py              fetches Node and npm and checks them
python3 tools/build.py node-slice      builds the image
python3 bench/run.py W03               Node and npm at work, a power cut, and back to the moment before npm install
```

`npm install` through the door, against a test server (after the two `fetch` commands above):

```
sudo python3 bench/mirror.py --record  once: saves the answers of the npm registry
python3 world/build.py                 builds our Linux layer for the test bench
python3 tools/build.py npm             builds the image
python3 bench/run.py T20               npm install and npm test, twice, and every file is compared with Linux
```

With bash, git, Python, curl, jq, make and the usual commands of GNU and others, too (after the two `fetch` commands above; about 40 MB more of downloads):

```
python3 seed/fetch_dev.py              fetches these programs and checks them
python3 tools/build.py dev-slice       builds the image
python3 bench/run.py W04               the programs at work, a power cut in the middle of 60 commits, and back
```

To try it by hand, or to connect an MCP client such as Claude Code (after the three `fetch` commands above, and with the package `qemu-utils`; the texts in the folder are in Albanian for now, with a part in English for Claude Code):

```
python3 tools/package/make.py          makes out/package/pilot-os-try/, a folder with all that is needed beside QEMU and Python
```

It has a small test bank and two demonstrations. In one the agent pays: small amounts go at once, a large one waits for the four digits, and one that a page has talked the agent into is refused. In the other it works: `npm install`, a server, a power cut, a wrecked system, and back. A test plays the person in front of the screen:

```
python3 tools/package/make.py --mirror       the same package, with our server in the place of the npm registry
python3 tools/package/play.py out/package-mirror/pilot-os-try --mirror
```

With `--fast` it starts the PC with the other start file of the folder, so that the processor of your computer runs the programs itself (it needs `/dev/kvm`, or the Windows Hypervisor Platform).

The files in `.github/workflows/` do the same on clean machines of GitHub: `tests.yml` runs all tests and all broken builds on a real processor, `package.yml` builds the package and plays it on Windows and Linux, and `speed.yml` does the same work in Linux and in Pilot OS. A branch whose name begins with `try-tests`, `try-package` or `try-speed` starts them.

In the test bench, without QEMU (after `bench/mirror.py --record` and `world/build.py` above):

```
python3 world/test.py N20              runs npm install and npm test inside, and compares every file with Linux
python3 world/tests/project.py --record    once: fetches the 69 packages of a small React project
python3 world/tests/project.py         installs, checks and builds it inside, and runs its development server
```

The second opinion about a disk (needs only Python 3):

```
python3 tools/check.py out/agent-slice/disk.img       the record, every sum, and the list of moments
```

The disk and the door, in a simulation (needs only Rust, and Python 3 for all but the first command):

```
cargo run --release -p floorsim -- cuts --runs 400 --seed 1    about 3,000 power cuts, each at a random moment
cargo test --release -p door                                   what may leave: rules, limits, put-backs, power cuts, random days
cargo test --release -p net                                    the network program on a line that loses, doubles and swaps packets
python3 tools/floorsim/broken.py                               leaves out one protection of the disk at a time: the simulation must notice
python3 floor/broken.py                                        the same for the door and the sender
```

The add-on for OpenShell (its first two commands need only Rust and Python 3):

```
cd openshell
cargo test                             rules, amounts, the card, the record, and 400 random days
python3 tests/broken.py                leaves out one protection at a time: the tests must notice
python3 tests/with_openshell.py ...    with OpenShell itself, see openshell/README.md
```

## What is in this repository

- `docs/design.md`: the design in simple words.
- `docs/first-version.md`: the build plan for version 1, with its acceptance tests.
- `docs/research.md`: 72 findings about what a new OS needs to compete with Linux. A second agent checked each one against its own sources. It includes notes about other projects.
- `docs/research-2.md`: 69 more findings, checked in the same way.
- `docs/rivals-nvidia.md`: what NVIDIA's open-source tools and others already do, and what is left that is ours.
- `docs/next/`: the plan for what comes after version 1. Nothing in it is a result.
- `docs/build-notes/`: the builders' notes: what works, what does not, and open questions.
- `openshell/`: the add-on for OpenShell. It is a program for Linux and no part of version 1.
- The code of version 1, as far as it is written.

## Claims

This project only claims what a test has shown. The two acceptance tests about attacks from the inside are not written yet. So there are no speed or security claims. The numbers in the build notes are those of an emulator, where they do not say something else. `docs/next/claims.md` lists what we may say in public, and after which test.

Not yet checked by an outside party. Do not trust it with real secrets.

## Licence

No licence has been chosen yet, so no permission to reuse these files is given.

## How it is made

Built with AI coding agents under the direction of one person. No outside person has reviewed the code.
