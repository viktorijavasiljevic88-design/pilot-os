# The test harness

The harness starts Pilot OS in QEMU and looks at it the way an owner would.
It presses keys, reads the screen from screenshots, reads the lines of the
first serial port, and stops the PC by its process id. The rules for it are in
the contract, `docs/first-version.md`, sections 15.3 and 15.8.

It needs Python 3 with Pillow, and QEMU 8.2.2 with OVMF at
`/usr/share/OVMF/`. The self-test also needs cargo (for its small stand-in
program) and mtools. A test builds nothing by itself.

## How to run

```
python3 tools/build.py first-light        build the image first: out/first-light/
python3 bench/run.py T00                  test T00 on out/first-light/
python3 bench/run.py T00 --image DIR      the same on another folder with disk.img and vars.fd
python3 bench/run.py --broken T00         each broken build of T00 must fail at its named check
python3 tools/build.py world-slice        build the image with a world: out/world-slice/
python3 bench/run.py W00                  test W00 on out/world-slice/: BusyBox runs in world 0
python3 bench/run.py W01                  test W01 on out/agent-slice/: an MCP client works in world 0
python3 bench/run.py W02                  test W02 on out/agent-slice/: the power fails, and the work goes on
python3 bench/run.py W03                  test W03 on out/node-slice/: Node and npm in world 0
python3 bench/run.py W04                  test W04 on out/dev-slice/: bash, git, Python and the usual commands in world 0
python3 bench/run.py --broken             every broken build of every test of Pilot OS
python3 bench/run.py selftest             the harness tests itself; needs no kernel
python3 bench/run.py --broken selftest    the test of the test: every check of T00 must be able to fail
python3 bench/run.py --list               the tests, their checks and their broken builds
```

Options: `--keep` keeps the run folders of runs that went well. `--jobs N`
sets how many PCs may be on at the same time (2 if not given). `--seed N` gives
the seed for random choices; the harness prints the seed it used.
`--target-dir DIR` is given on to `tools/build.py` for the broken builds.
`--verbose` shows the whole log of every run. `--only TEXT` does only the runs
whose title holds TEXT, for example one fault of the self-test; that is a part
of a test, never the test.

The exit code is 0 if every run ended as expected, else 1.

W01 to W04 end with `tools/check.py`, a program that was written without a look
at the code that writes the disk. It must find nothing wrong on the disk that
the run leaves behind.

Times on the machine where this was written (no hardware help for QEMU):
`T00` 11 s, `--broken T00` 25 to 35 s with the build, `W00` 16 s, `W01` 21 s,
`W02` 30 s, `W03` 64 s, `W04` about 90 s, `selftest` 25 s,
`--broken selftest` under 3 minutes. These are not promises.

## What a run leaves behind

| Where | What |
|---|---|
| `out/shots/` | screenshots as PNG: `T00-2-stopped.png`, `T00-4-running.png`, `T00-5-stopped-again.png`. After a failure also `T00-failed.png`: the screen as it was then. A run with a broken build writes `T00-bad_strip-...` |
| `out/shots/selftest/` | pictures of the self-test. **They show the harness's stand-in, not Pilot OS.** |
| `out/runs/NAME-TIME-PID-N/` | the run folder of one PC: its own copies of `disk.img` and `vars.fd`, `com1.log`, `net.pcap`, `qemu.log`, the sockets. It is removed when the run ends as expected, and kept otherwise |

Every PC gets a new run folder with fresh copies of `disk.img` and `vars.fd`.
A second start of the same PC uses the same folder, so it has the `vars.fd`
of the first start. The log of the first start is then `com1.start1.log`.

## Test W00, "a world runs"

W00 is the test of the second slice: world 0 with the unchanged BusyBox runs
on our own kernel. It is `tests/w00_world_runs.py`; its first lines say what
each of its six checks looks at. It is built like T00 and takes the strip, the
clock and the start from it.

The image has a stand-in for the door. It plays an agent with a fixed list of
commands and says the results on COM1. `floor/doorlist/src/main.rs` lists its
lines. So W00 cannot send a command of its own: test W01 does that. The test
presses G and F12, reads what the door says, and at check 5 looks at all 64 MB
of world memory every half second while the gate is closed. Nothing may change
but one thing: once, up to two pages, when history saves the world and the
kernel puts the registers of the interrupted program into world memory.

Its broken build is `bad_stop_world`: worlds run while the gate is closed. It
must fail at check 5 and cannot fail earlier, because the stand-in for the
door does not look at the world's wire before the gate opens for the first time.

## Test W01, "an agent works"

W01 is the test of the third slice: an MCP client on this computer is root in
world 0. It is `tests/w01_agent_port.py`; its first lines say what each of its
seven checks looks at. The client is the official Python package `mcp`, in a
process of its own (`tests/_mcp_client.py`), and it reaches the PC through
`bridge.py`. No AI model takes part.

It needs `mcp` 2.4.1. If the Python that runs the test does not have it, name
one that does: `PILOT_MCP_PYTHON=/path/to/python python3 bench/run.py W01`.

Its broken builds are `bad_mcp` (answers without their id: check 1) and
`bad_noreturn` (nobody puts a broken world back: check 6).

## Test W02, "the power fails"

W02 uses the image of W01 and the same client. It is
`tests/w02_power_fails.py`. The agent works, and QEMU is killed in the middle of
a command. The next start must have everything: the steps, the files, the job
that ran, the record code. Then the test goes back to a moment from before the
power cut. Last it starts the PC with an older copy of the disk, and the screen
must say so. Killing QEMU does not lose what was not flushed: only the
simulation `tools/floorsim` tests that.

Its broken build is `bad_starts` (history does not compare its count of starts
with the PC's: check 5).

## Test W03, "Node works"

W03 uses the image `out/node-slice/`: a world of 1 GB with Node and npm, in a PC
with 2,048 MB. It is `tests/w03_node_works.py`. There is no network, so the test
makes a small package itself and installs it. The power fails while a Node
program counts and a web server runs. Both must go on: the program loses no
number, and the server gives the next visitor the next one.

Its broken build is `bad_wx` (memory that is writable and runnable at once is
refused, and Node needs it: check 1).

## Test W04, "git and Python work"

W04 uses the image `out/dev-slice/`: the world of W03 with bash, git, Python and
the usual commands, too. It is `tests/w04_git_python.py`. Five long scripts must
print what they print on Linux, byte for byte. Then the power fails while one script makes 60
commits and a Python program writes 300 rows into a database. Both must go on
after the next start, and every commit and every row must be there once.

Its broken build is `bad_cow` (after a fork, parent and child write into each
other's memory: check 1).

## bridge.py

`python3 bench/bridge.py SOCKET` or `HOST:PORT` connects standard input and
output to the agent port. Any MCP client can start it. How to use it with a
running PC is in `docs/build-notes/agent-slice.md`, section 2.

## Test T00, "first light"

T00 is the test of the first slice of the system: boot program, kernel for
floor programs, the screen with its strip, and a stand-in "port" that says
`tick N` about ten times a second while the gate is open.

| Check | What must be true | What it means |
|---|---|---|
| 1 | `disk.img` and `vars.fd` are there. The disk has the shape of section 9: a GPT, partition 1 of 64 MB with FAT32 and only `\EFI\BOOT\BOOTX64.EFI` on it, partition 2 of history's type. `vars.fd` is a fresh copy of the OVMF file | the build tool made a whole image, and no PC was started with it yet |
| 2 | QEMU starts with the command of 15.3. Within 90 s COM1 shows `Pilot OS kernel. Broken builds: none` and `kernel ready`, and the screen is 1024 x 768 and shows `PILOT` in columns 0 to 7, `STOPPED` in columns 8 to 17 and `start 1` in columns 18 to 29 of row 0, white on red | firmware, boot program and kernel work; the screen program runs and draws; the gate is closed at the start |
| 3 | No `port: tick N` line since the start, and none for 3 more seconds. The clock in the bottom row (`on for N s`) goes on. The strip still shows `STOPPED` | a gated program does not run while stopped, not even for a moment at the start, but the screen program does |
| 4 | After the key G the strip shows `RUNNING`, white on blue, within 5 s. Then 3 tick lines come within 5 s, with rising numbers | the keyboard reaches the screen program, the gate opens, the gated program runs |
| 5 | The tick lines go on for half a second more. Right after the next one the key F12 is pressed. The strip shows `STOPPED` within 1 s. At most one more tick line comes, and only within 0.25 s; then none for 3 s. The clock goes on. The strip still shows `STOPPED` after that | F12 closes the gate at once; the gated program stops; the screen program does not |
| 6 | QEMU is killed by its process id. A second start with the same `disk.img` and `vars.fd` shows the kernel's first lines and `PILOT`, `STOPPED`, `start 2` within 90 s | the PC counts its starts in `vars.fd`, and every start begins stopped |
| 7 | The three pictures of checks 2, 4 and 5 are PNG files in `out/shots/`, and each one reads back as the same text as the screenshot it was saved from | the pictures are what the test saw |
| 8 | Not a check of a normal run. `python3 bench/run.py --broken T00` builds the image with `bad_strip`, which leaves the strip undrawn, and passes only if T00 then fails at check 2 | check 2 really looks at the strip |

The first check that fails ends the test. The result names it, gives the
reason, shows the screen as text and the newest lines of COM1, and keeps the
run folder.

Readings that are the harness's own, because the definition of the test
leaves them open:

- **One colour for the whole strip.** Section 13.1 gives the columns, the
  texts and the exact colours, and says that a text starts at the first
  column of its field. T00 also wants all letters of its three fields in one
  colour and all their blocks in one background.
- **The strip after `kernel ready`.** The test waits at most 20 s for the strip
  once `kernel ready` has come (and never longer than the 90 s). Without this
  a build without a strip would take the full 90 s to fail. On this machine
  the strip is there in the same moment as the line.
- **Tick lines "on their way".** One tick line may still come within 0.25 s
  after F12, because the kernel finishes a line that it has begun. A second
  one, or a later one, fails the check.
- **Check 6 wants `STOPPED` again**, not only `start 2`. Section 4 says that
  every start begins stopped.

**The table.** Everything in T00 that depends on a choice of another builder
is in `TABLE` at the top of `bench/tests/t00_first_light.py`: the colours, the
columns, the pattern of the clock, the pattern of the tick lines, and every
time limit. The kernel's own lines (section 4 of the contract) are in
`bench/harness/pilot.py`. Whoever joins the parts changes these two places
and nothing else.

## Broken builds

A test proves something only if it fails without the protection (15.8). For a
broken build the harness lets `tools/build.py` build the image with the cargo
feature, which writes `out/first-light-bad_strip/`, runs the test on it, and
gives one of three verdicts:

| Verdict | When |
|---|---|
| caught | the test failed at the check that is named for this broken build |
| not caught | the test passed. It cannot see that the protection is gone |
| not tested | anything else: the test failed at another check; the build failed; QEMU did not start; the kernel's first line did not name this broken build; the kernel did not get as far as `kernel ready`; the harness itself broke |

Only "caught" counts. All broken builds are built first, one after another,
and only then the PCs are started, so that no build runs while a PC is being
timed.

The kernel prints the active broken builds in its first line. The harness
uses that both ways: a broken run whose image does not name its broken build
is "not tested", and a normal run whose image names one fails at its start,
so a broken build can never pass as a good one.

## The self-test and its stand-in

`bench/selftest/` is a tiny UEFI program, the **stand-in**. It is not Pilot OS
and uses no code of it. It plays what T00 looks at: the strip, the clock, the
gate with G and F12, the tick lines, the counter of starts. It also draws all
95 characters in five pairs of colours, some blocks that are no character, and
every keyboard code it gets. Its first line on COM1 and row 3 of its screen
say what it is. It is its own cargo workspace, so the root `Cargo.toml` does
not know it.

`python3 bench/run.py selftest` does two runs:

1. **The parts of the harness**, 12 checks. First without a PC: the reader of
   screenshots, the reader of COM1 with its time limits, checks 1 and 7 of T00
   on images and pictures that are wrong on purpose, the verdicts, and the
   QEMU command compared word for word with section 15.3 of the contract. Then
   with QEMU and the stand-in: start, lines in time, a screenshot read exactly
   (five rows of all 95 characters, each row in other colours, and four blocks
   that must read as `?`), six random keys, memory read with `pmemsave`, the
   disk's counters, stopping one PC of two by its process id, noticing a PC
   that resets itself, a second start that counts on. Last, a stand-in that
   writes to its disk: one flush of the PC counts as one flush, and the brake
   of 15.3 lets one write pass and holds the next one until it is taken off.
2. **T00 against the stand-in.** It must pass.

`python3 bench/run.py --broken selftest` is the test of the test. The stand-in
has faults: things it does wrong on purpose when asked. For each fault T00
must fail at the named check, for the named reason:

| Fault of the stand-in | T00 must fail at |
|---|---|
| no strip; strip in the running colour while stopped; `STOPPED` one column too far right; nothing on COM1; no `kernel ready`; a first line that names a broken build; a line `THE PC STOPS` | check 2 |
| three tick lines right at the start; tick lines from 2 s after the start; the strip shows `RUNNING` by itself; the clock stands still | check 3 |
| G does nothing; `RUNNING` in red; no tick lines; tick numbers do not rise | check 4 |
| tick lines end by themselves before F12; F12 does nothing; `STOPPED` only after 2 s; tick lines go on; two more tick lines after F12; one tick line 1 s after F12; the strip shows `RUNNING` again by itself; the clock dies after F12 | check 5 |
| every start is `start 1` | check 6 |

That is 24 runs. Checks 1 and 7 need no PC and are tried in the first run of
the self-test. Then five runs try the verdicts: a broken build that is caught,
one that removes nothing ("not caught"), one that fails at another check, an
image that does not name its broken build, and one that does not start (all
three "not tested").

A pass of the self-test says that the harness and T00 work. It says nothing
about Pilot OS.

## For writers of tests

A test is a file `bench/tests/tNN_name.py` with `NAME`, `TITLE`, `BUILD` (the
command of `tools/build.py` that makes its image), `BROKEN` (broken build ->
number of the check that must fail) and `run(t)`.

```python
from harness import pilot
from harness.testing import Failed

def run(t):
    with t.check(1, "what must be true"):        # the first check that fails ends the test
        pc = t.machine()                         # fresh copies of disk.img and vars.fd
        t.switch_on(pc, 90)                      # QEMU with the command of 15.3; the kernel's first lines within 90 s
        pc.com1.wait(pilot.said("port"), 5)      # a line on COM1, with a time limit
        screen = pc.screenshot()                 # exact text: screen.text(row, first, last)
        pc.press("f12")                          # a key, by QEMU's name for it
        t.shot(screen, "label")                  # a PNG under out/shots/
        raise Failed("the reason")               # what a check says when something is wrong
```

Start every PC with `t.switch_on`. It holds the two rules of 15.8 for every
run: the kernel's first line must name exactly the broken builds that the run
asked for, and a broken build that never gets to its first lines is "not
tested", never "caught". `pc.start()` alone starts QEMU and waits for
nothing; use it only where no kernel line can come, as in T05 (b) and (c).

| You want | Use |
|---|---|
| a line on COM1 | `pc.com1.wait(pattern, limit)`, `pc.com1.watch(pattern, seconds)`, `pc.com1.mark()` and `pc.com1.since(mark, pattern)` |
| the screen | `pc.screenshot()`, `pc.wait_screen(problem_of, limit)`; `screen.text`, `screen.cells`, `screen.find`, `screen.dump()`; `field_problem` in `harness/screen.py` |
| a power cut | `pc.stop()`; then `t.switch_on(pc, limit)` again for the next start with the same files |
| the brake on the disk | `pc.brake(True)`, later `pc.brake(False)`. The first write after it still passes |
| the number of flushes | `pc.flushes()` |
| memory | `pc.mem_lines()` gives name -> (address, length) from the `MEM` lines; `pc.memory(address, length)` |
| any other QEMU command | `pc.qmp.command(name, arguments)` |
| a PC started in another way | `t.machine(memory_mb=2048)`, or `t.machine(edit=function)` to change the list of arguments |
| a seed | take it as an argument of the test and print it, as `keys_arrive` in `tests/selftest.py` does |

Every wait takes a time limit. Every wait also ends at once if QEMU ends by
itself or if the kernel writes `THE PC STOPS: reason`; the check then fails
with that reason. A test that expects the PC to stop sets
`pc.stop_is_failure = False`.

## What the harness cannot see

- **Only moments.** It sees the screen when it takes a screenshot, about every
  50 ms while it waits for something. What shows between two screenshots is
  not seen.
- **Only the font.** It reads the 128 x 48 blocks at the top left. A block
  that is not one glyph in two colours reads as `?`. It cannot say what such a
  block is.
- **Not the firmware's own text.** What the boot program says before the
  kernel runs ("This PC has no usable IOMMU ...") is drawn by the firmware in
  another font and reads as `?`. Read such messages from COM1.
- **The red bar of a stopped PC** reads as a row of blank cells with a red
  background. No test looks for it yet. What ends a test today is the
  kernel's line `THE PC STOPS: reason` on COM1.
- **Lines, not moments.** It knows only between which two of its looks a line
  of COM1 came, about 20 ms apart. It cannot time anything finer.
- **Not the inside of the kernel.** T00 sees that the tick lines stop. It does
  not see whether the gated program really stopped running: a program that
  ran on without saying anything would pass. Tests with counters in memory
  (T07) are needed for that. T00 also cannot see ring levels or memory
  protection.
- **Not where the image came from.** It cannot know that an image was built
  from this source or from a clean tree. It says so when a source file is
  newer than the image. For a broken build it knows only what the kernel's
  first line says.
- **Time limits are those of this machine.** "Within 1 s" is measured on the
  clock of the computer that runs QEMU, with all its other work.
- **Not a real PC.** Keys go in through QEMU's own keyboard, the screen comes
  out of QEMU's own graphics card, and everything runs in software.
- **Not yet used:** the two agent sockets and `net.pcap`. They are in the run
  folder for the tests that come later.
