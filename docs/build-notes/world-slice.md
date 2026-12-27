# Build notes: world slice

The second slice of the system: a world runs on our own kernel. Written on
26 December 2026 against `docs/first-version.md`.

**Later:** history is the real one now, with a disk, the key G goes through the
door, and `tools/image` took the place of `tools/firstmoment`: `record.md`.

## 0. Read this first

1. **It works.** `python3 tools/build.py world-slice` builds an image. In it
   the unchanged BusyBox shell runs in world 0 (64 MB) on our kernel, in
   QEMU. `python3 bench/run.py W00` passes: 6 checks in 17 s. Its broken
   build `bad_stop_world` fails at check 5 and nowhere earlier.
2. This answers the open half of a question of section 17.2: BusyBox on
   worldsys on our kernel in QEMU. The world kernel is the same file that
   runs in worldhost. Nothing in `world/` or `crates/` was changed.
3. **Two programs of the image are stand-ins and say so.** `floor/history` has
   no disk and no record. `floor/door` has no rules, no places and no record;
   it plays an agent with a fixed list of commands. There is no agent port, no
   network and no fence for devices.
4. The kernel side of a world is whole for one world: all nine calls of a
   world, the four calls of history, LOOK for the door, the lease, the
   events. World 1 has no memory in this image and stays Empty.
5. The screen still says `no door yet`, which is true. The key G opens the
   gate at once, as in the first slice.

## 1. What works, and how I know

All of this was run on the final tree.

| Command | Result |
|---|---|
| `python3 tools/build.py world-slice` | `out/world-slice/disk.img` and `vars.fd` |
| `python3 bench/run.py W00`, three times in a row | passed, 6 checks, 17 s each |
| `python3 bench/run.py --broken W00` | `bad_stop_world` caught at check 5: 33 lines came from the world after F12 |
| `python3 tools/build.py first-light`, then `python3 bench/run.py T00` | passed, 7 checks, 10 s |
| `cargo test --workspace` | 205 passed |
| the same in `world/` | 119 passed |
| `python3 kernel/devtests/all.py` | 13 tests passed; `worlds` is new |
| `python3 kernel/devtests/all.py --broken` | 7 broken builds, each caught at its named check |
| `python3 world/test.py W19` on a fresh build | 7 of 7 checks |
| `python3 tools/build.py selftest` and `check` | passed |
| clippy with `-D warnings` for this computer, the bare target, UEFI and the test programs; `cargo fmt --check` | clean |

What W00 saw in its three runs: the shell test gives exit 0 and exactly its
111 bytes, in 0.4 to 0.9 s; `sleep 1` takes 1,011 to 1,019 ms; 200 forks take 0.6
to 0.8 s, and `/proc` then shows only the shell itself. After F12 not one byte
of the 64 MB of world memory changed in 3 s, and after G the loop went on with
the next numbers. One of the put-backs: the moment was taken between 547 and
584, the loop ran on to 684, the world was put back, and the door then saw 584
and 633. At the end the output of every loop held each number from 1 on once.

**Do the tests notice a fault?** I changed one thing at a time in a copy of
the repository. The new kernel test `worlds` noticed 15 of 15 changes to the
kernel: for example CLEAR, UNMAP, MAP or TAKE that forgets which pages were
written, PAUSE that leaves an ENTER open, a lease that is not in the timer, a
frame that is not cleaned. For two of them I first had to add a check. W00
noticed a history that puts no pages back, a TAKE that does not look into the
spaces (both at check 6), and worlds that run before the first G (check 1).
W00 does not notice a PUT that leaves the old registers: the world kernel
stands at the same instruction in both moments. The test `worlds` does.

Numbers of this emulator without hardware help, not promises: a kernel call
of a world 5 microseconds, an ENTER that comes back with SYSCALL 32, TAKE 0.6
to 1.6 ms, PUT 0.7 ms, a SAVE of the stand-in with 2,866 pages 16 ms.

Own lines: kernel 2,514 of 4,300 (with the 74 of the shared `elf.rs`), boot 685 of 700.

## 2. What is here

| File or folder | What it is |
|---|---|
| `kernel/src/world.rs` | new: the memory of a world, its spaces and their pool, its context; ENTER, MAP, UNMAP, CLEAR, and the world half of PAUSE, TAKE, PUT and RUN |
| `kernel/src/calls.rs` | the calls of worlds and of history; LOOK at a world |
| `kernel/src/kernel.rs` | who runs, with worlds; the switch of address space, segments and floating-point registers |
| `kernel/src/trap.rs` | what an entry from a Linux program leads to |
| `kernel/src/mem.rs` | walking page tables; pointers of a world |
| `floor/history/` | the stand-in for history |
| `floor/door/` | the stand-in for the door; its first comment lists the lines it says |
| `tools/firstmoment/` | writes the first moment of a world into one file, for history. It takes in `first.rs` and `tree.rs` of worldhost by path |
| `tools/build.py` | new: `world-slice`; `devtest ... --world FILE`. Which programs are in which image now stands in `IMAGES` |
| `bench/tests/w00_world_runs.py` | the test W00 |
| `kernel/devtests/worlds.py`, `kernel/testprogs/keeper`, `kernel/testprogs/slowdoor` | the kernel's own test for worlds. `keeper` plays history with a tiny world. The second half runs `probe` of `world/worldsys` on the real kernel: 170 checks |

## 3. How it works, for the next builder

- **World memory has one owner in the code: `world::Pages`.** `for_reading`
  and `for_writing` find the RAM frame of a page; the second one also marks
  the page as written. Pointers of a world go through them, not through page
  tables. A small list leads back from a frame to its page, so TAKE and CLEAR
  can read dirty bits without counting on memory in one piece.
- **An ENTER stays open over interrupts.** While it is open, the registers of
  the Linux program are in `World.thread`, already cleaned. `Kernel::leave`
  ends it: at a `syscall`, a fault, when its 10 ms are over, or at PAUSE. If its
  time runs out while the world may not run, it ends when the world gets the
  processor again. So nothing in world memory changes while the gate is closed.
- **`Kernel::regs(who)`** gives the registers that belong into the processor:
  a program's, a world kernel's, or a Linux program's. Save, load and the
  floating-point swap all use it.
- **`Kernel::choose`** asks `checks::may_run` for worlds. The gate and the
  lease are looked at nowhere else, so the broken builds `bad_stop_world` and
  `bad_lease` in `crates/checks` take effect by themselves.
- **History** in this slice gives leases of 2 s, so every test shows that
  `want` comes and that the lease is renewed: PAUSE, then RUN.
- **World sizes** stand in the boot file behind the mark `PILOT WORLD SIZE`.
  `tools/build.py` writes them there; the image tool can do the same (15.2).
- To try another world kernel: `python3 tools/build.py devtest NAME
  screen=hello door=slowdoor --world FILE`.
- When a world breaks, the door says it: `world 0 is BROKEN: exception ...`.
  The log of the world kernel lies in world pages 1 to 16 and can be read with
  QEMU's `pmemsave` at the address of the line `MEM world 0`.

## 4. Contract questions

Answered on 26 December 2026: the readings below are now in `docs/first-version.md`.

Each has a comment with `CONTRACT?` in the code, except where it says so.

1. **TAKE, length of the bitmap.** Reading: whole u64, page `p` is bit `p % 64`
   of word `p / 64`, as `dirty: &[u64]` in 14.2.
2. **`want`, how often?** Reading: once for each lease. RUN and PUT start anew.
3. **A number that is no world**, in PAUSE, TAKE, PUT and RUN. Reading: BAD. PUT
   into a world without memory in this image also gives BAD.
4. **`int3`.** 7.1 does not speak of it. Reading: ring 3 may use it, so it is
   exception 3 for a Linux program, as on Linux. Before, it was 13. The kernel
   test `priv` was changed to expect 3.
5. **A line that section 4 does not list:** `no world 1 in this build`. The same
   kind of line exists for programs.
6. **SAVED and BACKED without a record** (stand-in only): `no`, `code_no`, the
   code and `full` are 0. `kept_as` is all ones, although the state before going
   back is lost here. The stand-in says so in its first comment.
7. No comment, only a remark: **the probe's check for FULL needs a slow door.** 7.2
   lets the door run before the world goes on after each SEND. So with a door
   that waits for messages, a world never fills its queue. `slowdoor` looks at
   the wire only every 20 ms.
8. No comment: section 7 lets the kernel end an ENTER at any interrupt. This
   kernel does not. A world kernel must not count on that.

## 5. Changed outside my files

- `floor/screen/src/body.rs`: the text said that worlds are not built. Its
  first comment asks whoever builds them to change it. The new text is right
  for both images. The three texts in `tools/shot/screens/` follow from it.
- `Cargo.lock`: three new crates of our own. No new library from outside.

`boot/src/start.rs` got the place for the world sizes, 10 lines.

## 6. Not tested, and known limits

- Only QEMU 8.2.2 without hardware help. Never a real PC, never with KVM.
- Only one world of 64 MB. Two worlds at once, and a world of 1 GB, were
  never tried. The code takes the number of worlds and pages from the image.
- No attack kit. `probe` and `keeper` give wrong arguments on purpose, but T04
  with its random calls is not written.
- The test feature `shake_spaces` and the broken builds of T03, T04 and T11
  that belong to the kernel (`bad_flags`, `bad_dirty`, `bad_regs`) do not exist yet.
- The stand-in for history keeps one moment, the newest, in RAM. BACK to
  any other moment is answered with FAILED (4). SAVE with records is answered
  with FAILED (1), because there is no record.
- The stand-in for the door has no time limits. If a world does not answer,
  it waits. W00 has the limits.
- W00 finds a missing line only by its time limit.

## 7. What the next step needs: a real agent port

The way of 10.8 is `port -> TOOL -> door -> CALL -> world -> DONE -> door -> REPLY
-> port`. What is there for it:

- The world side is ready: run, job, read and write (worldsys, `hand.rs`).
- The kernel gives `port` COM3 and COM4 (COM2 and COM3 until 27 December) with interrupts (`DEV0`, `DEV1`), tested
  by `kernel/devtests/com.py`, and wire 2 to the door.
- The harness and the command of 15.3 give the PC's side: `agent0.sock` in the
  run folder is COM3, the agent of world 0.

What has to be done:

1. `floor/port`: the module `mcp` of 14.2 and the serial ports. It replaces the
   program that says `tick`. T00 counts these ticks, so T00 or the image
   `first-light` needs a new sign of life for the gate.
2. `floor/door`: in place of `LIST` it takes TOOL from wire 2, sends the CALL with
   the same arguments, and answers DONE with REPLY. The door of this slice
   waits inside `call` until DONE comes. The real one must not: it has other
   wires to serve, and the limit of 10.8 (5 s after the time of the tool).
   `read_done`, the handling of HELLO and `ask_history` can be kept.
3. `tools/build.py`: add `port` to `IMAGES["world-slice"]`.
4. `floor/history`: to give each step a moment, the door sends SAVE after each
   DONE. The stand-in takes that, with an empty list of records. For `back` to
   more than the newest moment it must keep more of them. Its heap is 64 MB;
   the first moment of W00 took 2,866 pages, the next ones take only what was
   written since.
5. On the PC: a small bridge between the MCP client (its standard input and
   output) and `agent0.sock`.
