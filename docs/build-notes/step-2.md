# Build notes: step 2

Real history, power cuts, full disks, Stop: the second of the five steps in
which the parts are joined (contract, 15.1), with its tests T01, T07 to T10 and
T24. Written on 27 December 2026 against `docs/first-version.md`.

## 0. Read this first

1. **These six tests pass, and each of their 15 broken builds fails at its named
   check.** T01, T09 and T10 are complete. T07, T08 and T24 leave out what needs
   the network or the keys of the screen. Section 1 names each missing part.
2. **Two worlds run at once now**, each with an agent of its own: COM3 is the
   agent of world 0, COM4 the agent of world 1.
3. **Two things were too slow, and both are repaired.** With two busy worlds an
   answer of the door took 9 ms, now 2 ms. Many requests at once took 10 to 75 ms
   each, now 1 to 4 ms. Section 2.
4. The rule about who gets the processor (contract, 7.2) is a new one.
5. Step 1 is not finished. Its tests T04, T05, T11 and T21 are not in the bench yet.
   Parts of them are in `kernel/devtests` and in W00 to W04.

## 1. What each test shows, and what it leaves out

`bench/README.md` has a table of what each test does, and the first lines of each file
say it point by point. This section is about the limits.

| Test | Left out until step 3 | What it does not show |
|---|---|---|
| T01 | nothing | |
| T07 | world 0 posts to a server all the time, and the server gets nothing later than 1 s after F12 | the counters are read twice, 0.2 s and 5 s after F12. What happens in between and ends before the next look is not seen |
| T08 | a free send instead of a command | the disk hangs. A disk that answers with an error is only tested in the library of history |
| T09 | nothing | one bit at a time, not a disk that somebody has changed with care: the sums have no key |
| T10 | nothing | in QEMU a power cut loses nothing that QEMU has taken. Only the simulation loses and tears blocks |
| T24 | the reads that fill the record, the refusal at 90%, and the owner's key B | the record area has 2 MB instead of 64 MB, so that the test takes minutes and not hours |

**The six tests on this machine:**

| Command | Result |
|---|---|
| `python3 bench/run.py T01 T07 T08 T09 T10 T24` | all pass, in 21, 48, 79, 38, 79 and 167 s |
| the same with `--broken` | all 15 broken builds are caught, each at its named check |
| `python3 bench/run.py T00 W00 W01 W02 W03 W04` | the tests of the first slices still pass |
| `python3 tools/floorsim/broken.py` | 10 broken builds of the disk library are caught, the normal one has no fault |
| `python3 kernel/devtests/all.py`, then with `--broken` | 18 tests pass, 9 broken builds are caught. `stress` waited for 39 attempts, but its program makes 40 since the agents' ports moved to COM3 and COM4. It now takes the number from the program |
| `python3 tools/shot/barehost/barehost.py` | passes again. It had not been run since the key G goes through the door, and its stand-in for the kernel did not answer that message |
| `cargo test --workspace` | 349 pass |

T10 in one of its runs: the simulation cut the power 3,051 times and found no fault. In QEMU the
power was cut 20 times, 4 of them during a start. The agents saw the answers of 913 steps, and all
of them were in the record. Three times the world was one step further than its agent knew
(section 4). History waited 1,857 times for the disk, about twice for each step.

T24 in one of its runs: 40 steps of 50 MB each got the moments 1 to 40, and the room was enough,
because history let go of old moments. World 0, which did little, kept all of its 27 moments.
World 1 kept its first one and those from 32 on. Then world 1 filled its part of the record: the
strip warned after 160 steps, and step 229 was refused. World 1 had used 230 blocks of its 230,
and world 0 only 8.

## 2. Why answers were slow

**Many requests at once.** The chip of the serial port told us by an interrupt of each
byte that came in, also while the port was writing an answer. Each such
interrupt ended the work of QEMU for a moment, so an answer was written byte by
byte. Now the program `port` asks for interrupts only while it sleeps. While it is awake
it looks into the chip itself.

| What | Before | Now |
|---|---|---|
| 6 `status` at once, all answers | 57 ms | 6 ms |
| 6 `tools/list` at once | 446 ms | 24 ms |
| `read` of 6,000 bytes | 44 ms | 27 ms |
| a line of 60,000 bytes | 442 ms | 262 ms |
| `status` in a second, one at a time | 601 | 777 |
| `status` in a second, six at a time | 110 | 990 |

**A busy world.** Before, everybody who wanted the processor took turns of 10 ms, and
who woke up went to the end of the line. So a small program that has nothing to do
but pass a message on waited behind each world that counts. Now the kernel keeps an
**account** of the time that each program and world has used. The next turn goes to the one
that has used the least. Nobody can save time up by sleeping: who wakes up is
at most 10 ms behind the others. And who wakes up with less on its account
takes over after the first millisecond of a running turn. So who does little is
served at once, and who does much shares the rest fairly. The rule is in the
contract, 7.2, and in `kernel/src/sched.rs`, with 11 tests.

The middle one of many tries, in ms, before and now:

| | Both worlds idle | World 1 counts | Both count |
|---|---|---|---|
| `status` | 1.6, now 1.4 | 8.9, now 1.7 | 9.0, now 1.7 |
| `steps` | 1.6, now 1.4 | 12.2, now 4.3 | 12.2, now 4.3 |
| `run true`, with its moment on the disk | 14.4, now 14.3 | 30.4, now 14.7 | 49.8, now 41.7 |
| `read` | 7.0, now 6.7 | 21.9, now 6.9 | 24.6, now 18.1 |
| `write` | 20.5, now 16.3 | 45.8, now 16.2 | 59.1, now 27.4 |

The agent works in world 0. When its own world counts too, a command shares the processor
with that program, as on any other system. All of these are numbers of an
emulator without hardware help. They are not promises.

## 3. What else changed

- **A G that comes too late** (T07, `bad_late_go`). The door keeps a WANTGO only until
  the next F12. The kernel checks it once more: a GO names the stop that it is for.
- **No usable record, and the owner reads "Nothing was done"** (found by a picture of
  T09). With a damaged record the list of steps is empty because nobody can read it.
  The screen now says that, and that G does nothing.
- **A full record, and the agent is sent in a circle** (found by T24). `back` was refused
  because the world's part of the record is full, and the advice was to choose another
  moment. That is refused for the same reason. Now the advice is to tell the owner.
- **An agent that takes over** gets no answer that was meant for the one before it. This was
  so already. The bench now tests it with half a line that the old one left behind.
- `tools/build.py test` makes the image `out/test/`: two worlds and six places. The keys of
  the test servers come from `bench/keys.py`, are made anew on each computer, and are not
  in the repository. `tools/build.py full` makes `out/full/`: the same without places, and with a
  record area of 2 MB.

## 4. Known limits

- A world whose part of the record is full stays stopped **for good**. The contract
  wants that (9.6): the record never forgets. A small step takes one block of 4 KB, and
  so does the save that comes every 10 s while a program works. So the part of one world
  in 64 MB lasts for about 7,000 steps, or for 20 hours of work without a pause; in the
  1,024 MB of the package it lasts for two weeks. The strip warns from 70% on. A record
  that can be closed and continued is N17 in [road.md](../next/road.md).
- After F12 history may still save each world once, up to 10 s later. The worlds do not
  run for that. T01 waits for it before it compares the code.
- After a power cut a world can be one step further than its agent knows: the step was
  on the disk, and the answer was lost with the power. The first command after a start is
  therefore refused with the news. T10 checks that it is never more than one step.
- If the disk stops answering, the strip does not say so. The worlds stop, the agents wait,
  and the owner sees only that the time after `saved` grows.
- Only QEMU without hardware help. Never a real PC, never KVM, never Windows or macOS as
  the host. No AI model has worked in it.

## 5. What the next step needs

As in [record.md](record.md), section 5, point 1: the door has no room for rules, places,
sends and totals. The words of its answers must move into `port` first.
