# Build notes: first light, joined

Step "join" of the workflow "first light". Three builders wrote the boot
program and kernel, the screen and the stand-in port, and the test harness at
the same time. This step put their work together, ran everything again, and
brought the code up to the contract as it is now.

All times are UTC on 24 December 2026. The contract is
`docs/first-version.md` with SHA-256 `ca90ccb4b9519ccd...` (1,814 lines, last
changed at 19:59). The other notes files stay as their writers left them.
Section 12 says where they are out of date.

## 0. Read this first

1. **It works.** `python3 tools/build.py first-light` builds the image from a
   clean tree. `python3 bench/run.py T00` passes: 7 checks in 11 s. It passed
   three times in a row, and three more times with a second busy PC next to
   it. `python3 bench/run.py --broken T00` ends as it must: the build with
   `bad_strip` fails at check 2 and nowhere earlier.
2. **One thing is not as the contract says: the key G.** Section 13.1 wants
   three steps: the screen sends WANTGO, the door writes the GO record and
   answers GOOK, and only then the screen calls GO. This slice has no door and
   no record. So G calls GO at once, and T00 needs that. Whoever joins the
   screen to a door must build the three steps (section 5.2). **Later:** they
   are built (`record.md`).
3. **The contract changed twice while this step ran,** at 19:49 and at 19:59.
   I had read all of the version of 19:23 (`bb6dbb51...`). Then I read what
   was new: one sentence in each of sections 4, 8.2, 8.4 and 13.1. Only 13.1
   concerns this slice, and the code already did what it now says.
4. **`/dev/null` is still a plain file on this machine** (see
   `foundation.md`). `tools/build.py` and the harness empty it before each
   cargo run. Before a plain `cargo` command in a fresh target folder run
   `: > /dev/null`. I did not repair it: the file is not mine.
5. **The lead saved a snapshot at 20:04** (commit `f54647d`). It holds the
   code exactly as this step left it. I compared: no file of boot, kernel,
   floor, tools, bench or crates differs. Only this notes file is newer.
6. **Pictures of the real OS** are in section 2. `out/` is not in the
   repository.

## 1. What works, and how I know

Everything in this table was run by me on the final tree, after my last edit
(19:54). The image is `out/first-light/disk.img`, SHA-256 `58ceac25...`,
`floor_sum` `96694fa1...`.

| Command | Result |
|---|---|
| `python3 tools/build.py first-light` in a clean copy of the tree (no `target/`, no `out/`) | built `disk.img` (82 MB) and `vars.fd` in 11 to 15 s. The image is the same as `out/first-light/disk.img`, byte for byte. Done twice: at 19:51 and, for the final tree, at 20:08 |
| `python3 bench/run.py T00` | passed, 7 checks, 11 s. Three times in a row (19:54 to 19:55), and once more at 20:13, after the last build. That run wrote the pictures of section 2 |
| the same, three more times, while `kernel/devtests/all.py sched stress` kept a second PC busy | passed three times (20:05 to 20:06) |
| `python3 bench/run.py --broken T00` | 1 of 1 as expected: `bad_strip` caught at check 2, 24 s with the build. Check 1 passed, the kernel's first line named `bad_strip`, `kernel ready` came, then row 0, columns 0 to 7 stayed empty |
| `cargo test --workspace` | 192 passed, 0 failed (abi 12, boot 24, checks 38, fontdump 7, kernel 18, rt 16, screen 54, seal 17, shot 6) |
| `cargo fmt --all -- --check`, also in `kernel/testprogs` and `bench/selftest` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings` | no warning. The same for the bare target (shared crates, screen, port, kernel, the ten test programs) and for the UEFI target (boot), with the compile settings of `tools/build.py` |
| `python3 tools/build.py selftest` and `check` | both passed |
| `python3 bench/run.py selftest` | 2 of 2 runs as expected: the parts of the harness (12 checks), T00 against the harness's stand-in (7 checks) |
| `python3 bench/run.py --broken selftest` | 29 of 29 runs as expected, 2 min 38 s. Every check of T00 can fail |
| `python3 kernel/devtests/all.py` | 12 tests passed, 185 checks, 164 s |
| `python3 kernel/devtests/all.py --broken` | 7 broken builds, each caught at its named check, 55 s |
| `python3 tools/shot/barehost/barehost.py` | every check passed (39 checks): the real `screen` and `port` files of the image with a stand-in for the kernel calls |
| the same with `--parts out/first-light-bad_strip/parts --broken bad_strip` | passed: the check of the strip fails, the rest is drawn |
| the host tests with one protection removed (`cargo test -p CRATE --features FEATURE`) | each fails, as it must: screen `bad_strip` 35 tests; kernel `bad_stop_net` 3, `bad_stop_forget` 1, `bad_late_go` 1; checks `bad_map` 2, `bad_lease` 3, `bad_stop_world` 3, `bad_repeat` 9, `bad_like` 6; seal `bad_keyhost` 8. Kernel `bad_nothing`: 0 fail, as it must |

What T00 measured in its three runs in a row: the kernel's first line 2.0 to
2.2 s after the start of QEMU; the strip at the first screenshot after
`kernel ready`; `RUNNING` 0.00 to 0.07 s after the key G; three tick lines
0.2 s later; `STOPPED` at the first screenshot after F12; no tick line after
F12; the second start 1.3 to 1.5 s to the strip with `start 2`. These are
times of an emulator without hardware help. They are not promises.

Four more things I tried on the real image. They are scratch runs, not
tests of the repository:

- **T00 on other broken builds of the kernel.** With `bad_stop_forget` (gate
  open at the start) T00 fails at check 2: the strip says `RUNNING`. With
  `bad_stop_net` (gated programs run while stopped) it fails at check 3: four
  tick lines before any key. With `bad_late_go` T00 passes: T00 has no late
  GO in it (see the last point). These three features are named for T07,
  not for T00.
- **`bad_nothing`.** `python3 tools/build.py first-light --bad bad_nothing`
  builds. The kernel's first line names it. T00 passes on it, and the
  harness's verdict is "not caught", as section 15.8 wants.
- **Many keys.** Real screen and real kernel, 380 keys in three runs with
  seeds 1, 20261224 and 7: 77 times G, 80 times F12, 223 keys that must do
  nothing, at random moments. After every look the strip showed what the last
  G or F12 asks for (128 looks). No tick line came in 39 half seconds watched
  while stopped. The tick numbers rose by one from the first to the last. The
  screen's lines about the gate took turns. COM1 held no stop of the PC, no
  RESET and no panic.
- **A late GO: F12 right after G** (7.2). One QMP command pressed G and then
  F12, 1 to 5 ms apart, 100 times in two runs. 14 times the screen's GO came
  after the F12, and the kernel refused it: the screen said `G: F12 was
  pressed after it, so the gate stays closed`. The other times the gate
  opened for a moment and F12 closed it. After every pair the gate was
  closed: no tick line came later than 0.15 s after a pair (all 100), and
  half a second after a pair the strip said `STOPPED` (looked at for the
  last 60). The same run on a build with `bad_late_go` failed at its first
  pair: the gate stayed open and tick lines came.

## 2. Pictures

Screenshots of QEMU, taken by T00 with the final image. They show Pilot OS
started from the disk image.

| File | What I see in it |
|---|---|
| `out/shots/T00-2-stopped.png` | 1024 x 768. The top two rows are a dark red band with white letters: `PILOT   STOPPED   start 1`, then `no door yet` twice, and in the second row `no door yet` and `F12 stops everything`. Below, grey on black: "This is the first slice of Pilot OS. It is a test build, not the whole system.", what is built, what is not, and how to try the gate. Then `Messages from the door: none`. The bottom row says `G = go   F12 = stop everything` at the left and `on for 0 s` at the right |
| `out/shots/T00-4-running.png` | the same screen, but the band is blue and says `PILOT   RUNNING   start 1`. The bottom row says `F12 = stop everything` and `on for 3 s` |
| `out/shots/T00-5-stopped-again.png` | the band is red again and says `STOPPED`. The bottom row offers G again |
| `out/shots/T00-bad_strip-failed.png` | the broken build: the top two rows are black and empty. The rest is drawn, and the clock stands at `on for 20 s` |

The exact colours, counted in the files: red (170, 0, 0), blue (0, 0, 170),
white (255, 255, 255), grey (192, 192, 192), black (0, 0, 0). No other colour
is in them.

Not a started OS, so do not show these as the OS: `out/shots/selftest/*`
(the harness's stand-in), `out/shots/barehost-*.png` (real screen program,
stand-in kernel), `out/shots/view-*.png` (made by `tools/shot` on an ordinary
computer). `out/shots/screen-builder-T00-*.png`, `kernel-*.png` and
`foundation-*.png` are older pictures of the builders.

## 3. The exact commands

From the root of the repository. On this machine give cargo a folder of your
own while other agents build: `export CARGO_TARGET_DIR=$PWD/target/NAME`, or
the option `--target-dir`.

```
: > /dev/null                               only on this machine, while /dev/null is a plain file
cargo test                                  all host tests: 192
python3 tools/build.py selftest             the checks of the build tool
python3 tools/build.py check                every crate compiles for its target
python3 tools/build.py first-light          out/first-light/disk.img and vars.fd
python3 bench/run.py T00                    test T00 on out/first-light/
python3 bench/run.py --broken T00           builds out/first-light-bad_strip/; T00 must fail at check 2
python3 bench/run.py selftest               the harness tests itself (needs no kernel)
python3 bench/run.py --broken selftest      every check of T00 can fail (29 runs)
python3 kernel/devtests/all.py              the kernel's own tests (12)
python3 kernel/devtests/all.py --broken     the kernel's broken builds (7)
python3 tools/shot/barehost/barehost.py     the real screen and port with a stand-in kernel
```

Do not run `cargo test --all-features`: it switches the `bad_` features on.

Needed: Rust 1.97.0 with both targets, QEMU 8.2.2, OVMF in `/usr/share/OVMF/`,
mtools, Python 3 with Pillow, gcc for barehost. Used here: rustc 1.97.0
(2d8144b78), QEMU 8.2.2, mtools 4.0.43, Python 3.13, Pillow 13.

## 4. What each builder's tests gave before I changed anything

Run between 19:40 and 19:48, on the tree as the builders left it.

| Whose | Command | Result |
|---|---|---|
| all | `cargo test --workspace` | 190 passed, 1 failed: `interface_is_the_one_of_section_14_2` of the screen. The contract had changed 14.2 at 19:12, after the screen was written. Not a fault of the screen |
| foundation | `tools/build.py selftest`, `check` | passed. `floor_sum` `2753798c...`, the value the harness builder had seen |
| harness | `bench/run.py selftest` | 2 of 2 as expected |
| kernel | `kernel/devtests/all.py` | 12 passed, 185 checks |
| kernel | `kernel/devtests/all.py --broken` | 7 of 7 caught at their named checks |

So the reports of the three builders were right in what I could run again.
I did not run their lists of small changes (39 for kernel and boot, 113 for
the screen, 49 for the harness): those are scratch scripts of theirs and not
in the repository.

## 5. Code against the contract as it is now

I read sections 2 to 7, 13.1, 14 and 15 again, sentence by sentence, against
the code. This is every place where they did not match.

### 5.1 Brought in line by this step

| Where | What was changed | Why |
|---|---|---|
| `floor/screen/src/view.rs` | `View::msg(&mut self, m, out)` and `View::draw(&self, now: (u64, u64), to)` | 14.2, as changed at 19:12 |
| `floor/screen/src/strip.rs`, `body.rs` | the age of a moment (`saved 3 s ago`) counts on the clock from 1970, like `saved_at`. The clock in row 47 and the turns of two warnings count on the time since the start | section 7, TIME; section 11, STRIP; 13.1 |
| `floor/screen/src/main.rs` | gives both numbers of `rt::now()` to `draw`. What `msg` asks for is done like what `key` asks for (one function, `act`), so GOOK can lead to GO later | 14.2, 13.1 |
| `floor/screen/tests/` | the tests give both clocks. Times of the door count from 1970. New test `each_clock_is_used_for_its_own_thing`. A helper checks that no message makes the view ask for anything yet | |
| `tools/shot/src/main.rs`, `tools/shot/barehost/barehost.py` | callers of `msg` and `draw`; the made-up STRIP message has times from 1970 | |
| `boot/src/start.rs` | the message for five-level page tables is `Pilot OS cannot run on this PC: five-level page tables are on.` | section 4, boot step 1 |
| `boot/src/start.rs`, `kernel/src/program.rs` | `world_pages` and `world_base` are sized by `abi::WORLDS`, not by a plain 2 | sections 4 and 6 |
| `kernel/src/wire.rs`, `kernel.rs`, `program.rs` | the kernel takes `QUEUE_BYTES`, `MSG_COST`, `KEYS_MAX`, `WIRES` and `SAY_NAMES` from `abi` and has no copies of its own | sections 6 and 7 |
| `kernel/Cargo.toml`, `kernel/src/main.rs` | the feature `bad_nothing`, which removes nothing. The first line names it | 15.8 |
| comments in boot, kernel and screen | 29 comments began with `CONTRACT?`. 28 of them asked questions that the contract answers now, in the way the code already did it. They now name the section that says so. The 29th is the key G (5.2). No `CONTRACT?` mark is left in the code of this workflow | sections 4, 6, 7, 13.1, 14.2 |
| `bench/harness/pilot.py`, `bench/tests/t00_first_light.py` | two comments: the lines of the kernel and the colours are in the contract now | sections 4 and 13.1 |
| `kernel/testprogs/.gitignore` | new: `/target/`, as the kernel builder had asked for the root `.gitignore` | |

I did not touch `tools/build.py`, `bench/run.py`, the logic of the harness,
the four shared crates, the root `Cargo.toml` or `Cargo.lock`.

Every changed line of the screen has a test that fails without it. In a copy
of the tree I made four wrong versions, one at a time: the age from the time
since the start, the clock of row 47 from 1970, the turns of the warnings
from 1970, and a `msg` that asks for GO. The tests noticed each (7, 2, 2 and
2 tests failed).

### 5.2 Still different: not done

| Where | What the contract says | What the code does | Why it stays |
|---|---|---|---|
| `floor/screen/src/view.rs`, key G | G does not open the gate by itself. The view sends WANTGO and keeps `stops`. When GOOK comes, `msg` gives `Do::Go` (13.1, 10.4) | G while stopped gives `Do::Go` at once. `msg` gives nothing | there is no door and no record in this slice, and T00 wants RUNNING after G. The place is marked `FIRST SLICE, NOT WHAT THE CONTRACT WANTS`. Three tests in `floor/screen/tests/keys.rs` pin the present behaviour and say so |
| `tools/build.py` | the commands `test` and `npm`, and `--ship`, which refuses every test feature (15.2, 15.8) | it has `check`, `first-light`, `devtest`, `selftest` and `--bad` | they need the image tool and later parts |
| `tools/lines.py`, `tools/licences.py` | count own lines, list licences (14.1, T22) | not written. The counts in section 10 are from a scratch script | T22 belongs to a later workflow |

### 5.3 Absent in this slice, on purpose

Not a difference: the task left these out, and the code says so where a
person or a later builder would look.

- Kernel step 4, second half, and step 5: the kernel does not look for the
  disk and the network card and does not switch the IOMMU on. It writes one
  line: `not in this build: the disk, the network card, the IOMMU as a fence
  for devices, the worlds`. **Later:** all of this is built, and the line is
  gone: [devices.md](devices.md).
- Worlds and their calls. ENTER, MAP, UNMAP, CLEAR, PAUSE, TAKE, PUT and RUN
  answer `NO`. LOOK at a world or at the card answers `NO`, not "Empty".
  `checks::may_run` is not called yet. No `MEM` line for a world or a pool.
- Vectors 0x24, 0x30 and 0x31 are not set up. RESET does nothing with bus
  mastering.
- `BootInfo.programs` holds screen and port. For each of the seven other
  programs the kernel writes `no program NAME in this build`.
- The port is a stand-in. Its first line on COM1 says so.
- On the screen: the four views, the cards, the typing of keys, and the
  messages PAGE, CARD, GOOK, SAID and PLACE. They are dropped and counted.
  The body text of the screen names what is missing.

## 6. Open contract questions

Collected from all notes files. A question that the contract has answered
since is not repeated here: that is every question of `kernel.md`, every
question of `screen.md` but the first, and every question of `foundation.md`
but the one in point 5.

1. **T00 and `bad_strip` are not in the contract.** Section 16 starts at
   T01, and 15.1 knows no first slice. If T00 stays, section 16 should hold
   it, with what its definition leaves open today. The harness reads these
   so: at most 5 s from G to `RUNNING`; three tick lines within 5 s; after
   F12 at most one tick line may still come, and only within 0.25 s (the
   harness cannot see the moment the key reaches the PC; on the real kernel
   none ever came); the strip must be there 20 s after `kernel ready`; the
   second start must show `STOPPED` too; all letters of the three fields
   have one colour.
2. **G in a build without a door** (13.1). The contract knows no such build:
   in step 1 of 15.1 a stand-in plays the door. Either the contract says that
   the screen of the first slice calls GO at once, or T00 gets a stand-in
   door that answers WANTGO with GOOK.
3. **GOOK and two presses of G.** The view "keeps the `stops` that came with
   the key". If G is pressed twice before GOOK comes, two WANTGO are on
   their way. Which `stops` goes with which GOOK? Section 11 says that an
   answer carries the id of its question, so the view could keep one pair of
   id and `stops` and drop a GOOK with another id. Nothing is built; this is
   for whoever joins the screen to the door.
4. **Lines on COM1 that section 4 does not name.** The kernel also writes
   `not in this build: ...` (gone since), `no program NAME in this build` and, at most
   three times, `unexpected interrupt V`. The boot program writes lines that
   begin with `boot:` before the kernel's first line. The harness finds its
   lines by pattern, so nothing breaks. The contract should say whether more
   lines are allowed.
5. **`Why::LooksLike(u32)` names one send; rule 7 of 10.2 says "name all such
   sends"** (foundation). The door has the list and must add the others
   itself. For the builder of the door.
6. **Four cargo workspaces exist:** the root, `world/`, `kernel/testprogs/`
   and `bench/selftest/`. 14.1 gives rules for the root only. When `bench/`
   gets a pattern in the root file (for `testworld`), cargo will find two
   workspace roots unless the root excludes `bench/selftest` or the stand-in
   joins the root workspace (harness notes, section 8). `tools/shot` is not
   in the table of 14.1.
7. **Test features and the harness.** 15.8 lets the kernel name
   `shake_spaces` in its first line. The harness knows only "no feature" and
   "one broken build". Whoever writes T19 gives `Test.switch_on` a list of
   the features that a run asked for.
8. **The names `world 0`, `world 1`, `pool history` and `pool net` in the
   `MEM` lines** (section 4) are a choice of the step that edited the
   contract. Nothing is built for them yet. For the next slice of the kernel.
9. **Questions of the world workflow** are in `world-bench.md`, sections 10.2
   and 10.3, and in `contract-changes.md`, section 5, points 1, 3, 6, 10 to
   14, 16 to 19 and 22. They do not concern this slice: where worldhost
   lives and its library `libc`; a long write into a full pipe; the file
   name `core.rs`; the clock of a sleeping world; `utimensat`, `sigaltstack`,
   `tgkill` and `tkill`, which are in no list of 8.4; `pages` after a
   put-back; `Tables`; which parts of T19 run with `shake_spaces`.
10. **The requests CH-20 to CH-23 and CH-26** concern `design.md` and the
    README, which are the owner's texts. They were not applied
    (`contract-changes.md`).

Noticed and already decided, so not open: SAY leaves a backslash as it is
(section 7), the screen shows it as `\x5c` (13.1). So on COM1 the four typed
characters `\x0a` look like an escaped line break. The step that edited the
contract chose this on purpose.

## 7. Provisional additions

Things in the code that no section of the contract fixes. Each stands until
someone decides otherwise. Things that the contract has taken over since are
not listed (the IOMMU rule, the colours, the clock text, the rules for the
strip, the names of SAY, and so on).

**Build tool (`tools/build.py`)**
- A broken image goes to `out/NAME-bad_x/`, never to `out/NAME/`. The harness reads it there.
- Every cargo run gets `PILOT_BAD`: the name of the broken build, or empty. The kernel takes its first line from it.
- Partition 2 of the first-light disk has 16 MB and is all zero. The real size comes from the image tool.
- Compile settings beyond 14.4: `--remap-path-prefix` for cargo's home folder (all builds); `/DEBUG:NONE` and `/Brepro` for the boot program. They make the same source give the same image.
- Profiles in the root `Cargo.toml`: `panic = "abort"`, and `overflow-checks = true` for images.
- The command `devtest NAME PLACE=PROGRAM ...` builds `out/devtest-NAME/` for the kernel's own tests.
- It empties `/dev/null` before each cargo run while that is a plain file.

**Boot program and kernel**
- The words of the lines that the contract fixes only at their start: `kernel ready, N MB of memory left`; `RESET NAME: exception V at RIP, error E, address A`; `THE PC STOPS: exception V at RIP, error E, address A in NAME`. And the lines of point 4 in section 6.
- The words of the boot program for faults that the contract gives as examples without words: a value cannot be saved, no random number, too little memory, the kernel file is damaged, too few page tables, the boot program lies above 4 GB.
- LOOK at a world or at the card answers `NO` until worlds exist.
- `boot/src/elf.rs` is compiled into the kernel too, by a `#[path]` line. A line counter must count it for both.
- `kernel/testprogs` is a cargo workspace of its own, with ten test programs.

**Screen and port**
- G while stopped asks for GO at once (section 5.2).
- The texts of row 47: `G = go   F12 = stop everything` and `F12 = stop everything`.
- The body text of rows 3 to 14 and the line `Messages from the door: ...` in row 16. Whoever builds a missing part changes that text.
- Before the first STRIP the fields `waiting` and totals are empty, and the warning field says `F12 stops everything`.
- The lines of the screen on COM1: `first picture drawn: 1024 x 768 points, start N`, `the gate is closed`, `the gate is open`, and the two lines for a refused GO.
- `bad_strip` removes the text of rows 0 and 1 and also their colour.
- The stand-in port keeps `serde_json` as a dependency for the real port, and the screen keeps `seal` for the typing of keys. Neither is used yet.
- `tools/shot` has a third scene, `test-strip`, with a made-up STRIP message. The picture says so itself. `tools/shot/barehost` is a tool that no task named.

**Harness**
- The time limits in the table at the top of `bench/tests/t00_first_light.py` (section 6, point 1).
- `python3 bench/run.py --broken` without a name runs only the broken builds of the tests of Pilot OS. The self-test's own must be asked for by name.
- Pictures of the self-test go to `out/shots/selftest/`.
- The stand-in of the self-test counts its starts in a UEFI variable of its own, `StandInStarts`, and is a cargo workspace of its own.
- `--only TEXT` is a tool to look at one run. It is not a way to pass a test.

## 8. Not built yet

- Kernel: worlds and their calls; the IOMMU and the two devices; MSI-X; the fence test.
- Floor: history, door, senders, net, the real port.
- Screen: WANTGO and GOOK, views, cards, typing and sealing of keys, SAID.
- Tools: image tool, `check.py`, `lines.py`, `licences.py`, floorsim, `--ship`, the commands `test` and `npm` of the build tool.
- Bench: scripted agent, bridge, test servers, mirror, `testworld`. The two agent sockets and `net.pcap` are in every run folder and nothing uses them.
- Attack kit and `evil_net`.
- Every test of section 16. T00 is the only test of the system so far.

## 9. Known weak spots

1. **G opens the gate without a record** (section 5.2). In a system with a
   door this would break "record first" (10.4).
2. **`/dev/null` on this machine** is a plain file. Cargo in a fresh target
   folder can fail at random until it is repaired. The repair, as root:
   `mknod -m 666 /dev/null.new c 1 3 && mv -f /dev/null.new /dev/null`.
3. **The time limits of T00** fit a quiet machine. T00 passed 9 times with
   one busy PC beside it (6 runs of the harness builder, 3 of mine). More
   load was never tried.
4. **A build without a strip needs 20 s to fail.** T00 waits that long for
   the strip after `kernel ready`.
5. **No test of the repository plays a late GO on the real pair.** "F12 after
   G, before the gate is open" is tested with a test program in the screen's
   place (`kernel/devtests/gate.py`) and with the real screen on a stand-in
   kernel (barehost). T00 does not see `bad_late_go`. My scratch run of
   section 1 did it with the real screen on the real kernel, and it can fail.
   It could become a check of T07, or of T00 if its definition is widened:
   one QMP `send-key` with G and F12 and a hold time of 1 ms, many times.
6. **The kernel's own tests do not use the real screen.** T00, barehost and
   my key runs are the only tests of the real screen on the real kernel.
7. **Refusals that QEMU cannot show:** five-level page tables, and a
   processor without NX, FXSAVE or SSE2. Their messages are in the code and
   were never seen on a screen.
8. **The kernel learns the name of a broken build from the build tool.** An
   image built by hand with a `bad_` feature of another crate would say
   `Broken builds: none`. `tools/build.py` is the one official way to build.
9. **F12 waits for a RESET that is under way.** The kernel wipes up to 16 MB
   with interrupts off (kernel notes). Not measured.
10. **A message for a program that is not in the image stays in its queue.**
    After two longest messages SEND answers `FULL`. Nothing sends in this
    slice. The screen loses a message for the door that finds no room, with
    a line on COM1; with a door it must wait for `room`.
11. **The boot program has 675 of its 700 lines.**
12. **One reader of screenshots** (`bench/harness/screen.py`) serves the
    harness and barehost. A fault in it would hide in both. The self-test of
    the harness tests the reader.
13. **NMI and machine check** never happened in a test. One check in
    `kernel/src/mem.rs` ("the page is open to ring 3") is never the only
    thing that refuses a pointer, so no test can see it missing.
14. **Only QEMU 8.2.2 without hardware help, on this machine.** Never a real PC.

## 10. Own lines

Not blank, not comment, not test. Counted with a scratch script, because
`tools/lines.py` does not exist yet. Its rule: a blank line and a line that
holds only a comment do not count; a module under `#[cfg(test)]` and the
files under `tests/` do not count. It gives the builders' own numbers for the
files I did not change.

| Part | Own lines | Limit of 14.1 |
|---|---|---|
| boot | 675 | 700 |
| kernel | 1,818: 1,744 in `kernel/src` and the 74 of `boot/src/elf.rs`, which is compiled into both | 4,300 |
| screen | 635 | 1,200 |
| abi with checks, rt and seal | 818 | 1,200 |
| port (the stand-in) | 21 | 1,200 |

Before this step: kernel 1,746 and 74, screen 620. The screen grew by the
function `act` and the two clocks. The kernel lost two lines with the names
it now takes from `abi`.

## 11. What was not tested

- Nothing on a real PC. Nothing on another machine than this one.
- "From a clean tree" means a copy of the tree without `target/` and `out/`.
  Cargo's own store of downloaded libraries was there already.
- The five-level refusal and its new words (section 9, point 7).
- T00 under more load than one busy PC.
- The lists of small changes of the three builders were not run again after
  my edits. I ran four small changes of my own for the screen (section 5.1).
  My edits in boot and kernel change no behaviour: one message text, numbers
  that now come from `abi` with the same values, and a feature that removes
  nothing. The kernel's 12 tests and 7 broken builds passed again after them.
- The scratch runs of section 1 (other broken builds, `bad_nothing`, many
  keys, the late GO) are not in the repository and will not run again by
  themselves.
- `world/` and `seed/` belong to another workflow. I ran nothing there.

## 12. Where the other notes are out of date

Nothing was removed from them. Read these points with them.

- `screen.md`, sections 0, 2 and 4: `View::msg` has a second argument now and
  `View::draw` takes both clocks. `saved_at` counts from 1970. The screen has
  54 host tests, not 53. Of its 14 contract questions only the first (G) is
  still open, and the contract has answered it; the code has not followed.
- `kernel.md`, section 5: the contract answers all 19 questions now, in the
  way the kernel does it. The message for five-level page tables has new
  words. The kernel takes five numbers and names from `abi`. It has the
  feature `bad_nothing`. `kernel/testprogs/.gitignore` exists.
- `foundation.md`: the four crates have 818 own lines after the contract
  edits, not 809. All ten questions are answered by the contract.
- `harness.md`, section 5: the questions listed as still open there are
  point 1 of section 6 here.
- `contract-changes.md` was brought up to date at 20:00 by its own check
  step. It lists my changes under "Done by the builders".

## 13. Housekeeping

- I started QEMU several hundred times, never more than two at once, always
  through the harness's `Machine` or the kernel's test scripts. Each run
  stopped its own QEMU by process id. None is left. I stopped no other
  process.
- In `out/` I rebuilt `first-light/`, `first-light-bad_strip/` and the
  `devtest-*` folders, and wrote the pictures `T00-*.png`, `barehost-*.png`
  and `view-*.png` again. The extra images of section 1 are removed again.
- I ran no git command that changes anything.
- My scratch files are under the scratch folder `fl-join`, not in the
  repository.
