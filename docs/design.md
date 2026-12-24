# Pilot OS: the design

*Pilot OS is a working name. Nothing is built yet. Facts: [research.md](research.md). Building rules: [first-version.md](first-version.md).*

## The promise

**You give an AI agent full control of a whole computer and leave it alone all night. In the morning you can take back anything it did inside that computer, and nothing has gone out against your rules.**

## Will npm and other command-line tools work?

Yes. npm runs unchanged, with a small settings file.

A program asks the system for things through *system calls*, such as "open this file". The *kernel*, the core program of a system, answers them. Pilot OS has its own kernel, which answers the calls that Linux programs make.

Tested on Linux: with only 47 of its 386 system calls allowed, `npm install` still gave exactly the same files and `npm test` passed. A shell, npm, git, Python and a C compiler together used 100.

npm is the last step of stage 1. Nothing goes public until npm, git, Python and a small C program all work. Tools that insist on `https://` come in stage 2, browsers and Docker in stage 4.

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

The floor must stay small enough to check: at most 12,000 lines of our own code. Open-source libraries add about 260,000, mostly encryption. Counted the same way, two core folders of Linux have about 530,000.

## What is new, and why Linux cannot easily copy it

Parts of this exist. Qubes OS puts a layer below root and locks network drivers in. A *virtual machine* (a computer imitated by software) can be saved and put back whole. The closest projects, FrankenOS and Airlock, are only test versions. New is how we join these parts:

1. **A floor below root.** Linux's own rules say that whatever root does is not a security hole. You can put an agent in a virtual machine on Linux, but then you must trust all the Linux below.
2. **One history that root cannot change.** After each step the floor saves the whole world, running programs included: a *moment*. The agent can go back to one, but the record of what came in, was done and went out never goes back. So it cannot hide a payment, and it is warned before it repeats one. On Linux these are separate tools, and root can change them all.
3. **Network drivers that never see your data.** A *driver* is the program that runs one device. Drivers are most of Linux's code and run with full power. Ours gets only encrypted data, and a guard in the PC, the *IOMMU*, keeps its device out of other memory. To match this, Linux would have to change how its drivers work.

## What it feels like

**For the agent.** It has full root and ordinary Linux tools. Inside the world nobody asks it for permission. Every answer names the saved moment. Mistakes are cheap: `back` returns the whole computer. If it wrecks everything, the floor brings back the last good moment. Errors say what failed, why, what changed and what to do next. Any AI that speaks *MCP*, a common standard for tools, can connect.

**For you.** The agent cannot draw on the strip at the top of the screen, so it shows what is really happening. F12 stops everything. In the morning you get three lists: came in, was done, went out. For each website or service you choose (at first in a settings file): closed, read only, ask me, or free up to an amount. You see exactly what will be sent, and type four digits to release it. You also type your keys (passwords for web services) there. The agent can use them but never sees them.

## What it runs on, and when

Stages, not dates: each waits for the one before.

| Stage | Runs on | What you can do | Passed when |
|---|---|---|---|
| 1. First version | QEMU, a free program that imitates a PC, on Windows, Linux or Mac (slow on newer Macs) | See the promise work, with a shell, then npm | Every test passes, and fails when we remove its feature |
| 2. First public release | The same | Use npm, git, Python and C; an agent such as Claude Code or Codex lives inside; approve by phone | 25 people use it weekly for four weeks |
| 3. First real PC | One or two named Intel models, network by cable | Start it from a USB stick | A month of daily work, no data lost |
| 4. Linux guest and Wi-Fi | More models | Run browsers and Docker in a real Linux, a *guest* inside a world, kept away from the floor | They work as on Linux |
| 5. Normal PCs | Most Intel and AMD PCs and laptops | Install it like Windows or Linux, with *signed start*: the PC checks that the system is genuine | Strangers install it without help |
| 6. Rival of Linux | Computers that agents run | Choose it instead of Linux for that job | Companies pay for it |

## What could go wrong

- **What has left cannot be taken back.** The door can only hold it before.
- **Reading can leak too.** A web address can carry a secret. You choose which places are open, and every request is recorded.
- **What the agent reads goes to the company that runs its AI model.** The door does not cover this.
- **A bad web page can trick the agent.** The floor only limits the damage.
- **You may get tired and say yes without reading.** So the system asks rarely and uses limits.
- **A bug in the floor or the processor can break the promise.** Small size and attack tests only lower this risk.
- **Some Linux programs will not run at first.** Stage 4 adds a real Linux for those.
- **Linux may be good enough.** After stage 2 we compare fairly with an agent in a virtual machine on Linux. If we do not clearly win, we change the plan.
- **Real PCs take years.** Redox, another new system, has no Wi-Fi after 11 years. We plan to use free OpenBSD drivers.
- **Signed start** needs a registered company and an expert for the start code.

## A question for you

From stage 3 on, Macs and other computers with Arm processors are not in this plan. Is that all right?
