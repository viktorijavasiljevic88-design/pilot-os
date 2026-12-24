# Pilot OS (working name)

An operating system for AI agents, with its own small kernel. It is not based on Linux.

**Status on 24 December 2026: design stage. There is no kernel code yet.**

## The idea

- The AI agent gets a whole computer and has full root on it.
- A small protected layer sits below root. The agent cannot change it. It keeps four things safe:
  - the history, so the owner can go back to any earlier moment with programs still running
  - passwords and API keys
  - the stop button
  - the way out: things the agent wants to send to the outside wait there until the owner's rules allow them
- Existing Linux programs should run without changes.
- It should work with any AI model and any agent program.

## The plan

1. First version in a virtual PC: our own kernel starts, the agent has full root, and the protected layer holds when we attack it ourselves.
2. First public release: npm, git and Python work, and a real AI agent runs inside it.
3. First real PC: install from a USB stick on one or two exact models.
4. Linux as a guest inside it, for browsers, Docker, most other apps and Wi-Fi.
5. Normal PCs and laptops.
6. Competing with Linux, starting with computers that AI agents run.

## What is in this repository

- `docs/research.md`: 72 findings about what a new OS needs to compete with Linux. A second agent checked each one against its own sources. It includes notes about other projects.

The design documents and the code will be added as they are finished.

## Claims

This project only claims what a test has shown. So far nothing has been built, so there are no speed or security claims yet.

## Licence

No licence has been chosen yet. Until one is added, all rights are reserved: you may read these files, but you may not reuse them.

## How it is made

One person leads the project and makes the decisions. AI coding agents do the research, the design work and the programming.
