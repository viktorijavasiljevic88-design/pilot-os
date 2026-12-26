# Pilot OS (working name)

An operating system for AI agents, with its own small kernel. It is not based on Linux.

**Status on 26 December 2026: version 1 is being built. No acceptance test of version 1 has passed yet, and nothing has been measured on it.**

What works today:

- A first slice starts in the emulator QEMU, a free program that imitates a PC: the boot program, the part of the kernel that runs the system's own programs, and the owner's screen with the stop button. No agent can use it yet.
- The part that will run Linux programs runs an unchanged BusyBox shell, but only in a test bench on ordinary Linux, not yet on our own kernel.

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

Next to these stages we try one part on its own: the way out, as an add-on for NVIDIA's OpenShell. It asks before anything leaves, and it keeps a record. That shows early whether people want it.

## Try the first slice

Tested on one machine only, with Ubuntu 24.04. You need Rust (with rustup), Python 3 with Pillow, and the packages `qemu-system-x86`, `ovmf` and `mtools`.

```
python3 tools/build.py first-light     builds out/first-light/disk.img
python3 bench/run.py T00               starts it in QEMU, presses G and F12, checks the screen
```

The Linux part (needs root, because it compares with real Linux in a private folder):

```
python3 seed/fetch.py                  fetches BusyBox and checks it
python3 world/build.py                 builds the world kernel and its test bench
python3 world/test.py W19              runs the shell in a world, also with going back in the middle
```

## What is in this repository

- `docs/design.md`: the design in simple words.
- `docs/first-version.md`: the build plan for version 1, with its acceptance tests.
- `docs/research.md`: 72 findings about what a new OS needs to compete with Linux. A second agent checked each one against its own sources. It includes notes about other projects.
- `docs/research-2.md`: 69 more findings, checked in the same way.
- `docs/rivals-nvidia.md`: what NVIDIA's open-source tools and others already do, and what is left that is ours.
- `docs/next/`: the plan for what comes after version 1. Nothing in it is a result.
- `docs/build-notes/`: the builders' notes: what works, what does not, and open questions.
- The code of version 1, as far as it is written.

## Claims

This project only claims what a test has shown. No acceptance test has passed yet and nothing has been measured, so there are no speed or security claims. `docs/next/claims.md` lists what we may say in public, and after which test.

Not yet checked by an outside party. Do not trust it with real secrets.

## Licence

No licence has been chosen yet, so no permission to reuse these files is given.

## How it is made

Built with AI coding agents under the direction of one person. No outside person has reviewed the code.
