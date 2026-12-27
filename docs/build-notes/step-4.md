# Build notes: steps 4 and 5

A shell on our own kernel, npm through the door, and the acceptance tests that were
missing: T02, T03, T11, T19 to T23. Written against `docs/first-version.md` (15.1 and 16).

## 0. Read this first

1. **21 of the 24 acceptance tests pass** in the emulated PC, and each of their 49 broken builds
   is caught at its named check.
2. **Three are open.** T04 and T05 attack the system from the inside and from the network card. They
   are not written. The coding agent that builds this project stops at programs of this kind, because
   of the safeguards of its maker. So a person has to write them, or an account that is cleared for
   security work. T23 compares the contract with the tests, finds these two missing, and says "not tested".
3. No acceptance test uses the real registry of npm. T20 asks `bench/mirror.py`, a server on this computer that
   gives the answers which the registry gave once.

| Piece | What | State |
|---|---|---|
| A | T02, T03, T11: root changes the running world kernel, wrecks it, and goes back | done |
| B | T19: a shell, also with a kernel that throws away what it may; T21: sleep | done |
| C | T20: npm through the door, the sender and the network | done |
| D | T22: size and licences; T23: the tests can fail | done, but T23 waits for T04 and T05 |
| E | the package for people: a test bank, two demonstrations, the registry of npm | done; tried on Windows and with the real registry later ([tried.md](tried.md)), not on a Mac |

## 1. What the tests do

**T02, T03, T11** are played by an agent that is root and uses only what is in every world: `/boot/world.map` names
each function of the world kernel, and `/dev/world` is the memory of the world. With `dd` it writes new code
over a function while the world kernel runs. Two bytes that must come together are written in one write: after the
first byte alone the world is broken already.

- T02 changes the function that answers `uname -r`, a variable of another running program, and deletes `/bin`, `/lib`
  and `/etc`. After `back` the test compares the kind, the rights, the size and the sum of every file in five system folders.
- T03 makes all code zero, lets the main loop run in a circle, and leaves a program behind that breaks the world one second
  after each time it comes back. After the third break the world stays stopped, and the strip says it.
- T11 lets a loop count through a pipe into a file while the owner stops the PC, starts it and goes back. The memory of
  the stopped world is compared with the newest moment on the disk, byte for byte, through `tools/check.py`. Before going
  back, root sets the stack pointer of the world kernel to 0. So a world that kept its registers could not go on.

**T19** runs the script of appendix B. The number of bytes and their sum are the ones that BusyBox gives on Linux.
Then once more on a kernel with the test feature `shake_spaces`: at every tenth return it throws away all page tables of the world.
The contract allows this at any time (section 7), and no program may notice it.

**T20** compares every file of the world with the same install on Linux: kind, rights, name, content.
`world/tests/npm/n20.py` says how the three things are compared that are never equal in two runs.

**T22** has no broken builds, because it looks at the project and not at the PC. Its fakes take their place: copies of the
project in which one thing is wrong. Among them are seven ways to hide lines from the count, a library under the GPL that only another
library brings, and a ship build in which a `Cargo.toml` leaves a protection out.

**T23** reads the names of the broken builds out of the contract. With `--broken` there is one build more, `bad_nothing`. It lacks
nothing, so its test must pass. Without this build we would not notice a harness that calls everything "caught".

## 2. What they found

1. **Advice that led back into the trouble** (T03). When a world gives no answer any more, the error names a moment to go back
   to. It named the newest one. But history saves a running world every ten seconds, also one that hangs. Now it
   names the moment of the last step that has ended: at that time the world did answer.
2. **The number block of the keyboard did nothing.** Whoever typed the four digits there saw no digit. Now they work.
3. `--ship` looks into every `Cargo.toml` of ours, too. Before, it saw only what stood on the command line.

And what was wrong in the tests themselves, because it may happen again:

- A job that is stopped loses what is still in its pipe. So the file is shorter than the count, and that is right.
- Two moments with nearly the same number are two different ones: the timer of history makes moments, too. A test that needs
  one to go back to lets a step make it.
- T22 made its copies from a folder in which it had built before. Each copy had 200 MB of cargo's files, and the disk was full.

## 3. Numbers

This machine, QEMU without hardware help. They say nothing about a real PC.

| What | Time |
|---|---|
| a world of 64 MB whose code was made zero works again | 0.2 s after the command began |
| back to the step before in the world of 1 GB of the package, after `rm -rf` of the whole system | about 3 s |
| a world that answers nothing: the error comes | 5 s after the limit of the command |
| `npm install` and `npm test` for the project of appendix A (T20) | 47 to 48 s. 135 requests, one encrypted connection each |
| the same on Linux on this machine | about 1 s |
| one read there and back: a program asks, the door writes the record, a sender connects, the answer comes | about 0.15 s |
| `npm install` when the packages are in npm's own store | 12 to 13 s |
| processor time of QEMU in 60 s in which nobody does anything (T21) | 0.16 s |

## 4. The package

`tools/package/make.py` makes a folder and a zip for people who want to try it: disk, firmware, scripts for Windows, macOS and
Linux, the licences, and two demonstrations. It is always a ship build. The texts are in Albanian, with a part in English for
an AI agent that helps. `tools/package/play.py` plays the person in a copy of the folder: it runs the start script, presses
the keys that the demonstration asks for, closes the window, starts again, and reads the screen.

- **The test bank** is `banka.py`, a small server on the PC of the person, with a certificate of its own. The image knows its key.
- **What was played:** both demonstrations, twice each, also in the other order; a new npm project of 65 packages; and `ura.py` with an
  MCP client. All on Linux with QEMU 8.2.2, without a window.
- **What nobody had tried then:** Windows, macOS, a real AI model, and the real registry. Its certificate cannot be seen from here
  (step-3.md, section 7). What was tried later stands in [tried.md](tried.md).

## 5. Open

- T04 and T05 (section 0).
- The package asks for a password that a US keyboard can type in the same way as others: letters and digits, without `y` and `z`. The keyboard of
  the owner cannot be chosen yet.
- When the disk does not answer for some seconds, the strip does not say why everything stands still.
- What comes next stands in [road.md](../next/road.md).
