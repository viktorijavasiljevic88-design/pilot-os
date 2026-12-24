# Pilot OS (working name)

An operating system for AI agents, with its own small kernel. It is not based on Linux.

**Status on 24 December 2026: version 1 is being built. A first slice starts in the emulator QEMU, a free program that imitates a PC: the boot program, the part of the kernel that runs the system's own programs, and the owner's screen with the stop button. No acceptance test of version 1 has passed yet, and nothing has been measured on it.**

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

## What is in this repository

- `docs/design.md`: the design in simple words.
- `docs/first-version.md`: the build plan for version 1, with its acceptance tests.
- `docs/research.md`: 72 findings about what a new OS needs to compete with Linux. A second agent checked each one against its own sources. It includes notes about other projects.
- `docs/research-2.md`: 69 more findings, checked in the same way.
- `docs/next/`: the plan for what comes after version 1. Nothing in it is a result.
- The code of version 1, as far as it is written.

## Claims

This project only claims what a test has shown. No acceptance test has passed yet and nothing has been measured, so there are no speed or security claims. `docs/next/claims.md` lists what we may say in public, and after which test.

Not yet checked by an outside party. Do not trust it with real secrets.

## Licence

No licence has been chosen yet, so no permission to reuse these files is given.

## How it is made

Built with AI coding agents under the direction of one person. No outside person has reviewed the code.
