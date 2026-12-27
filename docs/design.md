# Pilot OS: the design

*Pilot OS is a working name. Version 1 is being built: the first of its acceptance tests pass in an emulator, and most have not been run yet. This file is a plan. Facts: [research.md](research.md). Building rules: [first-version.md](first-version.md).*

## The promise

**Our goal: you give an AI agent full control of a whole computer and leave it alone all night. In the morning you can take back anything it did inside that computer, and nothing has gone out against your rules.**

## Will npm and other command-line tools work?

npm is our first test. The goal: it runs unchanged, with a small settings file.

A program asks the system for things through *system calls*, such as "open this file". The *kernel*, the core program of a system, answers them. Pilot OS has its own kernel. It is planned to answer the calls of the Linux programs we test.

We do not promise every Linux program. No system that is not Linux runs them all. We promise a list of tested programs that grows.

npm is the last step of stage 1. No public release is made before npm, git, Python, a small C program and one agent program all work. A browser without a window and tools that insist on `https://` are planned for later. Docker with all its features needs a real Linux inside, as a *guest*.

## How full root works

*Root* is the user who may do everything. On Linux, root can even change the kernel. So root can reach whatever you keep there: undo copies, passwords, even the stop button.

Pilot OS splits the computer in two:

```
  WORLD   files, programs and a Linux-like core: all belongs to root
 ------------------------ root ends here ------------------------
  FLOOR   history, your keys, the stop button, the door
```

- **The world** is the computer the agent gets. It may change or delete everything in it.
- **The floor** lies below. Root cannot reach it or switch it off. The *door* is the only way to the internet.

The floor must stay small enough to check: at most 12,000 lines of our own code. Open-source libraries add about 260,000, mostly encryption.

## What is new, and what is not

Most parts of this exist already, many of them free:

- *Qubes OS* puts a layer below root and locks network drivers in.
- *smolvm* and *microsandbox* give an agent root in a *virtual machine* (a computer imitated by software), put it back with its programs still running, and hide keys from it.
- NVIDIA's *OpenShell* applies rules to what goes out and hides keys. Root for its agents is under review there.
- *FrankenOS* and *Airlock*, two test systems, come closest to the whole.

Our design differs in one thing: it joins these parts in one small layer below root. [rivals-nvidia.md](rivals-nvidia.md) compares them part by part.

1. **A floor below root.** Linux's own rules say that whatever root does on the main system is not a security hole. You can put an agent in a virtual machine on Linux, but then you must trust all the Linux below.
2. **One history that root cannot change.** After each step the floor saves the whole world, running programs included: a *moment*. The agent can go back to one, but the record of what came in, was done and went out never goes back. So it cannot hide a payment, and it is warned before it repeats one. On Linux these are separate tools, and root on the main system can change them all.
3. **A network driver that does not see your data.** A *driver* is the program that runs one device. Drivers are most of Linux's code and run with full power. Ours gets only encrypted data and server names, and a guard in the PC, the *IOMMU*, keeps its device out of other memory.

While Pilot OS itself runs as a virtual machine (stages 1 to 3), you must also trust the system below it and QEMU, the program that imitates a PC.

## What it feels like

**For the agent.** It has full root and ordinary Linux tools. Inside the world nobody asks it for permission. Every answer names the saved moment. Mistakes are cheap: `back` returns the whole computer. If it wrecks everything, the floor brings back the last good moment. Errors say what failed, why, what changed and what to do next. An AI connects through *MCP*, a common standard for tools. We will list the clients we tested.

**For you.** The agent cannot draw on the strip at the top of the screen, so it shows what is really happening. F12 stops the agent's computer and what leaves it. In the morning you get three lists: came in, was done, went out. For each website or service you choose (at first in a settings file): closed, read only, ask me, or free up to an amount. You see exactly what will be sent, and type four digits to release it. You also type your keys (passwords for web services) there. The design goal: the agent uses them only through the door, under your rules, and cannot read or copy them. But a service can send a key back or give out a new one, and a sign-in made inside the world is not protected. Until the encryption code is reviewed: test keys only.

## What it runs on, and when

Planned stages, not dates: each waits for the one before. The tests are in [next/road.md](next/road.md).

| Stage | Runs on | What you can do | Passed when |
|---|---|---|---|
| 1. First version | QEMU, on our build machine | See the promise hold in tests, with a shell, then npm | Every test passes, and fails when we remove its feature |
| 2. First public release | QEMU on your own Intel or AMD PC. Linux PCs first | Goal: use npm, git, Python and C; an agent program works inside; copy a whole world | The release tests pass on each computer we name |
| 3. Proof | The same | Planned: read an outside review and the counts of a public break-in challenge | An outside review of the floor; a fair comparison with Linux; 25 people use it weekly for four weeks |
| 4. First real PC | One or two named Intel models, network by cable | Start it from a USB stick | A month of daily work, no data lost |
| 5. Linux guest and Wi-Fi | More models, Intel processors first | Run Docker and graphics-card programs in a real Linux guest inside a world, kept away from the floor | The named guest tests pass |
| 6. Normal PCs | Most Intel and AMD PCs and laptops | Install it like Windows or Linux, with *signed start*: the PC checks that the system is genuine | 8 of 10 strangers install it without help |
| 7. Rival of Linux | Computers that agents run | Choose it instead of Linux for that job | A company's product runs on it, or companies pay |

Next to these stages we try the door on its own, as an add-on for OpenShell: it asks before anything leaves, and it keeps the record. That shows early whether people want it.

## What could go wrong

- **What has left cannot be taken back.** The door can only hold it before.
- **Reading can leak too.** A web address can carry a secret. You choose which places are open, and every request is recorded.
- **What the agent reads goes to the company that runs its AI model.** The door does not cover this.
- **That company can act on its own.** Its computers can fetch pages or call other services when a request asks for it. The door does not see that.
- **A bad web page can trick the agent.** The floor only limits the damage.
- **You may get tired and say yes without reading.** So the system asks rarely and uses limits.
- **A bug in the floor or the processor can break the promise.** Small size and attack tests only lower this risk.
- **QEMU can have faults.** Until the first real PC, one of them can let an agent reach your computer.
- **It will be slower than Linux in places.** Every Linux call passes through one more program, and at first there is one processor. We publish where we are slower.
- **Some Linux programs will not run.** Stage 5 plans a real Linux for those, on PCs with an Intel processor, not while Pilot OS itself runs as a virtual machine.
- **Linux may be good enough.** In stage 3 we compare fairly with an agent in a virtual machine on Linux. If we do not clearly win, we change the plan.
- **Others may join these parts first.** NVIDIA, Docker and small teams are adding them to Linux tools now. If one of them gets there, we change direction.
- **Nobody may want it.** We found no proof of demand. After the first public release we count users, and change the plan if they do not come.
- **Real PCs take years.** Redox, another new system, had no Wi-Fi after 11 years (December 2026). We plan to use free OpenBSD drivers.
- **Signed start** needs a registered company and an expert for the start code.

## Not in this plan

From stage 4 on, Macs and other computers with Arm processors are not in this plan. Before that they can run Pilot OS only slowly.
