# Build notes: harness

Step "harness" of the workflow "first light": the test harness of section 15.3
and test T00. How to use it is in `bench/README.md`. This file says what was
done, what was found, and what is still open.

All times are UTC on 24 December 2026.

## 0. Read this first

1. **T00 passes on the real system.** At 19:35 I built a private image from
   the tree as it was then (`floor_sum` `2753798c...`), and
   `python3 bench/run.py T00 --image` passed on it: 7 checks in 11 s. A minute
   before, T00 passed on `out/first-light/` as another agent had built it at
   18:57. Boot program, kernel and screen were still being changed by their
   builders. Whoever joins the parts must build and run T00 again.
2. **The broken build is caught.** At 19:34 `python3 bench/run.py --broken`
   built the tree with `bad_strip`, and T00 failed at check 2 and nowhere
   earlier: `row 0, columns 0 to 7 show "        ", not "PILOT"`.
3. **The harness tests itself, and T00 too.** `python3 bench/run.py selftest`
   passes (2 runs, 25 s). `python3 bench/run.py --broken selftest` passes: 29
   of 29 runs end as they must (2 min 40 s). In them the harness's own
   stand-in plays the PC with one fault at a time, and T00 fails at the right
   check each time. Section 3 has the list.
4. **The pictures of Pilot OS are `out/shots/T00-*.png`.** The pictures under
   `out/shots/selftest/` show the harness's stand-in, not Pilot OS. Do not mix
   them up when showing pictures to anyone.
5. **The contract changed twice while I worked, at 19:12 and at 19:23**
   (SHA-256 before `f2b39f8b...`, now `bb6dbb51...`). It now answers most of
   my questions, and in the way the harness already read them (section 5). I
   read the new sections 4, 13.1, 14.1, 15 and the head of 16 after the first
   change, and 15.3 and 15.8 again after the second. I changed one thing: the
   rule "every run checks that the first line names exactly what the run
   asked for" (15.8) was a part of T00; it is now a part of the harness,
   `Test.switch_on`, so every later test gets it. My last self-test, at
   19:31, compared the QEMU command with the newest contract, word for word.
   I did not read the other sections again.
6. **Three things in the new contract that the join must know** are in
   section 8: G without a door, test features such as `shake_spaces`, and a
   cargo pattern for `bench/`.

## 1. What is here

| File or folder | What it is |
|---|---|
| `bench/run.py` | the command: tests, broken builds, the self-test, the list |
| `bench/harness/machine.py` | one PC in QEMU: the command of 15.3, its run folder, start, stop by process id, keys, screenshots, memory, the disk's counters, the brake |
| `bench/harness/qmp.py` | QEMU's control socket: `send-key`, `screendump`, `pmemsave`, `query-blockstats`, `block_set_io_throttle` |
| `bench/harness/serial.py` | the lines of the first serial port, each wait with a time limit |
| `bench/harness/screen.py` | from a screenshot to 128 x 48 cells: character, letter colour, background; `?` where no glyph fits; PNG files |
| `bench/harness/pilot.py` | the lines that the kernel writes on COM1 (section 4), in one place |
| `bench/harness/testing.py` | tests with numbered checks; passed, failed, not tested, error; the start of a run with the rules of 15.8; the verdict on a broken build |
| `bench/harness/disk.py` | reads the boot file out of a disk image (GPT and FAT32, no tool needed); makes the small image of the stand-in |
| `bench/harness/standin.py` | builds the stand-in and writes the settings of one run into it |
| `bench/selftest/` | the stand-in: a UEFI program with no library, its own cargo workspace. NOT Pilot OS |
| `bench/tests/t00_first_light.py` | test T00 |
| `bench/tests/selftest.py` | the self-test |
| `bench/README.md` | how to run, what each check means, what the harness cannot see |

Python standard library and Pillow only. The stand-in uses raw UEFI calls and
no library. Nothing here is part of an image of Pilot OS.

I did not touch the root `Cargo.toml`, `tools/build.py`, the four shared
crates, `bench/font8x16.bin`, or any file of boot, kernel or floor.

## 2. Commands and results

All run on the final source of the harness, between 19:31 and 19:37.

| Command | Result |
|---|---|
| `python3 bench/run.py selftest` | 2 of 2 runs as expected, 25 s. The parts of the harness: 12 checks passed. T00 against the stand-in: 7 checks passed |
| `python3 bench/run.py --broken selftest` | 29 of 29 runs as expected, 2 min 40 s, two PCs at a time |
| `python3 bench/run.py T00` | passed, 7 checks, 11 s, on `out/first-light/` as another agent built it at 18:57 (boot file SHA-256 `b503f5b729dcc3e6...`) |
| `python3 bench/run.py T00 --image` a private image of the tree at 19:35 | passed, 7 checks, 11 s, twice (`floor_sum` `2753798c...`, boot file SHA-256 `d21b1898287fd793...`). The same at 19:20 |
| `python3 bench/run.py --broken` | 1 of 1: `bad_strip` caught at check 2, 24 s with the build (`floor_sum` `fee390dc...`) |
| the harness told to end (SIGTERM), and killed (SIGKILL), in the middle of T00 | both times no QEMU and no harness process was left |
| `python3 bench/run.py T00 --image out/first-light-bad_strip` | failed at check 2, as it must: "the kernel says it is a broken build (bad_strip). Such a build must not pass a test" |
| `python3 bench/run.py T00 --image` an empty folder | failed at check 1: "disk.img is missing. Build it first" |
| `python3 bench/run.py --broken T00 --target-dir` a folder that cannot be made | "not tested", exit code 1: the build failed, so nothing was tested |
| `cargo fmt -- --check` and `cargo clippy` in `bench/selftest` | clean, no warning |

Earlier, on states of the harness that were a little older:

| When | What | Result |
|---|---|---|
| 18:05 | first T00 on the real image | passed, after one change: the kernel's line is `kernel ready, 964 MB of memory left` |
| 18:23 | T00 six times in a row, while another QEMU was busy next to it | passed six times |
| 19:04 | `python3 bench/run.py --seed 197406 selftest --only parts` | the same six keys as the run that printed this seed |
| 19:20 to 19:31 | 49 small changes to the harness and to T00, one at a time (section 3) | all 49 noticed |

What T00 measured on the private image at 19:35: the kernel's first line 2.6 s
after the start of QEMU, the strip within 0.1 s of `kernel ready`, `RUNNING`
at the first screenshot after G, `STOPPED` 0.04 s after F12, no tick line
after F12, the second start 1.4 s to the strip with `start 2`.

**Pictures** (`out/` is not in the repository):

| File | What it shows |
|---|---|
| `out/shots/T00-2-stopped.png`, `T00-4-running.png`, `T00-5-stopped-again.png` | **Pilot OS in QEMU**, started from the disk image: the screenshots of checks 2, 4 and 5 of my last run, at 19:36, on the private image of the tree |
| `out/shots/T00-bad_strip-failed.png` | the same system built with `bad_strip`: no strip |
| `out/shots/selftest/*.png` | the harness's stand-in. Not Pilot OS |

## 3. How the harness and T00 were tested

**The reader of screenshots.** Drawn text comes back exactly, with its colours.
A letter with one point too many, a letter with one point in a third colour,
and a block of three colours read as `?`. A font that the reader could misread
(a glyph with a point at its top left, two equal glyphs, a space with points)
is refused when it is loaded. On the real screenshot of the stand-in: five
rows of all 95 characters, each row in other colours, every cell right.

I also read the three pictures that the screen builder's own tool wrote
without a PC (`out/shots/view-*.png`). Every block was read, and the strip
check and the clock of T00 fitted them. The screen builder reports the same
from the other side.

**T00, check by check.** For each thing that T00 looks at there is a stand-in
that gets exactly that wrong. T00 must then fail at the named check with the
named reason:

| Check | Stand-ins that must fail there |
|---|---|
| 1 | no PC needed: no `vars.fd`; a used `vars.fd`; a second file on the boot partition; partition 2 of another type; no partition table; a changed partition entry |
| 2 | no strip; the strip blue while stopped; `STOPPED` one column too far right; nothing on COM1; no `kernel ready`; a first line that names a broken build; a line `THE PC STOPS` |
| 3 | three tick lines right at the start; tick lines from 2 s on; `RUNNING` by itself; the clock stands still |
| 4 | G does nothing; `RUNNING` in red; no tick lines; tick numbers do not rise |
| 5 | ticks end by themselves before F12; F12 does nothing; `STOPPED` only after 2 s; ticks go on; two more ticks after F12; one tick 1 s after F12; `RUNNING` again by itself; the clock dies after F12 |
| 6 | every start is `start 1` |
| 7 | no PC needed: a picture that is not there; a picture of something else; a file that is no PNG; a picture in another folder |

**The verdicts.** Five runs with the stand-in as a "broken build": caught; a
build that removes nothing is "not caught"; a fail at another check, an image
that does not name its broken build, and a build that does not start are "not
tested". Each of the three must be "not tested" for its own cause. A harness
that broke is also "not tested", and must never pass for one of them.

**What this testing found.** The first runs of the test of the test found two
real gaps in T00, and both are closed:

- A text one column too far right in its field passed. T00 now wants a text
  at the first column of its field. (The contract says the same since 19:12.)
- Tick lines that ended by themselves just before F12 passed check 5. T00 now
  lets them go on, waits for one more, and presses F12 right after it. And at
  most one tick line may still come after the key.

**Small changes.** Then I weakened the harness and T00 in a copy of `bench/`,
one small change at a time (a condition removed, a limit raised, a clause
dropped), and ran the part of the self-test that should notice: 49 changes in
the end. Writing the list showed four clauses of T00 that no stand-in could
catch alone: tick lines right at the start, the strip changing by itself in
checks 3 and 5, and one late tick line. Each got a stand-in. The runs then
found four changes that nothing noticed. Two were in the reader: a third
colour inside a letter had no test and got one; a lookup for negatives that
this font can never need was removed, and the reader checks the font instead.
One check of the font could not fail alone and was rewritten. And a harness
that broke could pass for an expected "not tested"; that is closed and has a
test. In the last round every one of the 49 changes was noticed: 43 in one
run from 19:20 to 19:29, the others in single runs right after it, because
the list had to follow two lines that I had renamed. The copy without any
change passes each of these runs, so a fail means that the change was noticed. That copy lay in another folder
without `out/`, so the harness also runs from a clean tree. The list of
changes is a scratch script and not in the repository: it finds its places by
the exact words of the source.

## 4. What the harness found out about this machine

Other builders may need these. All measured here, with QEMU 8.2.2 without
hardware help.

- **Keyboard codes.** After the firmware has run, keys pressed with QMP
  `send-key` arrive at port 0x60 as set 1 codes: G is `22` down and `a2` up,
  F12 is `58` and `d8`, the arrow right is `e0 4d` and `e0 cd`. That fits
  section 7.1 (code 0x58 for F12). The stand-in reads the port itself after
  it has left boot services, as a kernel does.
- **QEMU holds a key for 100 ms and then waits 100 ms more.** A second
  `send-key` inside that time is put in a line and comes late. `Machine.press`
  waits until the line is empty, so the key goes down at once.
- **Start.** The first line of a boot file comes 1.6 to 2.6 s after the start
  of QEMU.
- **Screenshots.** `screendump` took 16 ms, and the file was whole when the
  command returned. Reading it takes 12 to 20 ms.
- **A reset ends QEMU.** With `-no-reboot`, a PC that resets itself makes QEMU
  end with code 0. The harness notices that at once and says that it looks
  like a reset. A fault that the kernel does not catch will show up this way.
- **The brake of 15.3 works as the contract says.** The stand-in wrote to the
  disk through the firmware's driver. With `bps_wr` 1 the first write passed
  (done 0.25 s after its key), the second was held for the 3 s that the check
  watched, and it was done 0.02 s after the brake was off.
- **Flushes are counted exactly.** One flush of the PC raised
  `flush_operations` of `d0` by one. After a kill of QEMU the disk file held
  the block that was written and flushed last.
- **Text of the firmware cannot be read.** What the boot program prints
  before the kernel runs is drawn in the firmware's font and reads as `?`
  (tried on `out/shots/kernel-refuses-without-iommu.png` of the kernel
  builder). Tests must take such messages from COM1.
- **The red bar of a stopped PC** reads as a row of blank cells with the
  background (255, 0, 0) (tried on `out/shots/kernel-the-pc-stops.png`). The
  strip's red is (170, 0, 0), so the two can be told apart.
- **An orphan would run for ever.** So the harness asks the system to stop
  QEMU when the harness dies (Linux `prctl`), and it stops all its PCs when
  it is told to end.
- **`/dev/null` is still a plain file here.** The harness never writes
  anything "to /dev/null": QEMU's own output goes to `qemu.log` in the run
  folder. Before it builds its stand-in with cargo it empties the file, as
  `tools/build.py` does.

## 5. Contract questions

**Answered by the contract of 19:12, in the way the harness reads them.**
Nothing to do, listed so that nobody asks twice:

- Where a text stands in its field, and the exact colours (13.1).
- The kernel's first line, the line that begins with `kernel ready`, and the
  form of the `MEM` lines (section 4).
- A broken build that does not start, or does not name itself, is "not
  tested" (15.8).
- `bad_nothing` is a real feature of the kernel that removes nothing (15.8).
- Fresh copies for every PC of a test; a further start uses the same folder
  (15.3).
- The clock `on for N s` at the right end of row 47 (13.1).

**Still open.** Where the definition of T00 is silent, I took the smallest
safe reading. Each one is an entry of the table at the top of
`bench/tests/t00_first_light.py`.

1. **T00 is not in the contract.** Section 16 starts at T01, and 15.1 names no
   test for a first slice. If T00 is to stay, section 16 should hold it, with
   `bad_strip` and check 2.
2. **Limits that T00 does not give.** From G to `RUNNING`: 5 s. Three tick
   lines: 5 s.
3. **"No new tick line for 3 s" after F12.** The kernel finishes a line that
   it has begun, and the harness cannot see the moment the key reaches the
   PC. Reading: at most one tick line may still come, and only within 0.25 s
   after the key was sent. On the real kernel none came.
4. **Check 6 also wants `STOPPED`**, not only `start 2`, because section 4
   says that every start begins stopped.
5. **The strip after `kernel ready`.** T00 gives 90 s for the first lines and
   the strip together. A build without a strip would need the whole 90 s to
   fail. Reading: the strip must be there 20 s after `kernel ready` at the
   latest, and never later than the 90 s.
6. **One colour for the strip.** T00 wants all letters of its three fields in
   one colour and all their blocks in one background, also the blank ones.

## 6. What is provisional

- The time limits in the table of T00. They fit what kernel and screen do
  today.
- `python3 bench/run.py --broken` without a name runs the broken builds of
  the tests of Pilot OS only. The self-test's own must be asked for by name.
- A broken image is read from `out/NAME-bad_.../`, where `tools/build.py`
  puts it. If the build tool changes that place, `jobs_of` in `bench/run.py`
  changes with it.
- The pictures of the self-test go to `out/shots/selftest/`.
- `--only TEXT` is a tool for looking at one run. It is not a way to pass a test.
- The stand-in counts its starts in a UEFI variable of its own vendor and
  name (`StandInStarts`), not in the ones of Pilot OS.

## 7. What is not done, and what was not tested

- **No helper for the red bar.** The harness ends every wait when the kernel
  writes `THE PC STOPS: reason` (tried with the stand-in). It does not look
  for the bar on the screen, and no test asks for it yet.
- **Not used yet:** the two agent sockets and `net.pcap`. They are in the run
  folder. The scripted agent, the bridge and the test servers of section 15
  are later work.
- **`pmemsave` was tried on one small piece of memory** of the stand-in, found
  through its `MEM` line. Not on the kernel's `MEM` lines and not on large
  ranges.
- **The brake and the flush counter were tried through the firmware's disk
  driver**, not through a driver of Pilot OS, which does not exist yet.
- **Changing the QEMU command** (`edit`, for T05) was tried only as a list of
  arguments, not with a started PC. The same for `memory_mb`.
- **Only this machine.** Linux, Python 3.13, Pillow 13, QEMU 8.2.2, no
  hardware help. The harness uses unix sockets and is not made for Windows.
  On a system without `prctl` it runs, but an orphaned QEMU would not be
  stopped.
- **Time limits under heavy load** were not explored. T00 passed six times
  with one busy QEMU beside it on four processors, no more.
- I did not build into `out/first-light/`: the test builds nothing, by its
  definition, and other agents were using that folder. My own image of the
  tree went into my scratch folder. Only the broken build was built by the
  harness, into `out/first-light-bad_strip/`.
- I started QEMU several hundred times in all; the two self-test commands
  alone start it about forty times. Every run stopped its own QEMU processes
  by their ids. I stopped no other process, and I removed no file or folder
  that another agent had made.

## 8. Things outside my files

- **G without a door.** Section 13.1 now says that G sends WANTGO and the
  gate opens only after GOOK. The first slice has no door, and its screen
  calls GO at once. T00 needs that: if the screen is changed to wait for a
  door that is not there, T00 fails at check 4.
- **Test features.** Section 15.8 now names `shake_spaces` (T19, T20): a test
  feature that the kernel also names in its first line. The harness knows
  only "no feature" and "one broken build". A run with a test feature would
  stop at its start with "the kernel says it is a broken build". Whoever
  writes T19 gives `Test` a list of the features that a run asked for; the
  place is `Test.switch_on` in `bench/harness/testing.py`.
- **A cargo pattern for `bench/`.** Section 14.1 says that a new top folder
  gets its pattern in the root `Cargo.toml` with its first crate. `testworld`
  will be that crate for `bench/`. The stand-in in `bench/selftest` has its
  own `[workspace]` line, as my task asked. With a pattern `bench/*/src/..`
  cargo would then find two workspace roots and stop. On that day, either
  the root file excludes `bench/selftest`, or the stand-in drops its
  `[workspace]` line, its two profile entries and its `Cargo.lock` and joins
  the root workspace. `bench/harness/standin.py` runs cargo inside
  `bench/selftest`, which should work in both cases; I tried only the first.
- **`docs/build-notes/kernel.md`, 1.1** says `kernel ready`; the kernel writes
  `kernel ready, 964 MB of memory left`. The contract now says "begins with
  `kernel ready`", and the harness reads it so.
- **The screen builder's tools** (`tools/shot/barehost`) import
  `bench/harness/screen.py`, and their scratch scripts call `run_test`,
  `Machine` and `Screen`. I kept those names and arguments as they were.
- **`bench/selftest/Cargo.lock`** belongs in the repository. `out/` and
  `target/` are ignored already; `bench/selftest/.gitignore` covers a
  `target/` folder that appears if someone runs cargo there by hand.
- Nothing needs a change in the root `Cargo.toml` today.
