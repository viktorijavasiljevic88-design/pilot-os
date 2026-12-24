# Build notes: contract changes of 24 December 2026

Step "editor". It changed `docs/first-version.md` and the four shared crates
(`abi`, `checks`, `rt`, `seal`) on 24 December 2026. Nothing else was edited.

- 19:12 UTC, first round: requests CH-01 to CH-18, CH-24 and CH-25 of
  `docs/next/changes-to-v1.md`, and answers to the contract questions of the
  foundation, kernel, screen and harness notes and of the `CONTRACT?`
  comments in the code. Contract and crates changed in the same second.
- 19:23 UTC, second round: answers to the questions that had come in
  meanwhile (the longer kernel notes, the harness notes, `world-bench.md`).
  Contract only; no crate changed.
- 19:50 UTC, step "check": a second agent read both rounds against the
  requests, the builders' notes and their code. It changed four sentences of
  the contract and one comment in `abi` (section 7 of this file), and brought
  this file up to date: most of the code that had to change has changed.
- The contract before: 1,719 lines, SHA-256 `f2b39f8b...`. After the second
  round: 1,814 lines, SHA-256 `bb6dbb51...`. After the check (20:00 UTC): 1,814 lines,
  SHA-256 `ca90ccb4...`.
- What did not go in: CH-20 to CH-23 and CH-26 (design.md and the README are
  the owner's texts), and part D (L-01 to L-12, later stages).

## 0. Read this first

**1. Screen: two functions of `view` changed in 14.2. The screen has followed.**
From 19:12 to 19:45 UTC `cargo test -p screen` failed in
`interface_is_the_one_of_section_14_2` with

```
pubfnmsg(&mutself,m:&[u8],out:&mutVec<Do>)
pubfndraw(&self,now:(u64,u64),to:&mutGrid)
```

That was the contract, not a fault in the screen. Its builder changed both
functions and their callers at 19:45 UTC. At 19:51 and at 20:00 UTC
`cargo test --workspace` passed again: 192 tests, 0 failed. The new lines are:

```rust
pub fn msg(&mut self, m: &[u8], out: &mut Vec<Do>);       // GOOK gives Do::Go (13.1)
pub fn draw(&self, now: (u64, u64), to: &mut Grid);       // since start, since 1970
```

Why: the view could not ask for GO when GOOK came (screen question 1), and
one clock is not enough for the strip: `saved_at` must count from 1970, the
clock in row 47 from the start (screen question 2). Section 2 of this file
says what changed. One thing is left for the day a door exists: the key G
(13.1). In the first slice G still calls GO at once, and test T00 needs that.

**2. World layer: `WAIT` gives `UNTIL` only if it was chosen. The workbench has followed.**
The kernel and the workbench had two readings. The contract now has the
kernel's (section 7, WAIT): the wait ends when the time has come, and
`WAIT(0, t)` returns 0. The world-bench builder changed worldhost, the fake
kernel of worldsys and the checks of the probe between 19:20 and 19:30 UTC
(`world-bench.md`, 10.1).

**3. Kernel, next slice: these rules bind the code for worlds before it is written.**
- `abi::WORLDS` is the number of worlds; no plain 2 in new code (sections 4, 6, 7).
- The frame of a world page is found in one place: one function for reading
  and one for writing over `World.frames` (7.3).
- Spaces are a cache: the kernel may empty one at any time. The test feature
  `shake_spaces` does it at every tenth return from ENTER (section 7, T19, 15.8).
- ENTER: if `until` has come already, `TIMEUP` at once; the four result
  fields are written at every return (section 7).
- The `MEM` lines of worlds and pools have their names now: `world 0`,
  `world 1`, `pool history`, `pool net` (section 4).

**Nothing in memory moved.** Every size, offset and number of the four crates
is the same. Kernel, screen and port were built with the old and with the new
crates: their code, constants and data are the same, byte for byte. Only the
names of some symbols inside the files differ, so `floor_sum` is new
(`4307264c...` became `2753798c...` for the tree as it was at 19:13 UTC).

## 1. If one of your tests fails now

| Test | Why | What to do |
|---|---|---|
| `screen`, `tests/contract.rs`, `interface_is_the_one_of_section_14_2` | 14.2 changed (above) | nothing more: the screen follows since 19:45 UTC |
| any `tests/contract.rs` of `abi`, `checks`, `rt`, `seal` | they passed at 19:24 and again at 19:59 UTC, after the check; so the contract or a crate changed again | tell the lead; do not edit the four crates |
| a test of your own that reads the contract | it names a sentence that was reworded | section 3 lists every changed place |

The sentences that other tests read were kept word for word: the table of the
strip in 13.1, the STRIP row of section 11, the QEMU command of 15.3, the
lists of 8.4, appendix B.

## 2. Code that had to change, and what is still open

The files belong to their builders. The check step looked at each of them
again at 19:55 UTC.

**Done by the builders:**

| Where | What | Why | Done |
|---|---|---|---|
| `floor/screen/src/view.rs`, `View::msg` | second argument `out: &mut Vec<Do>`; unused until a door exists | 14.2 | 19:45 UTC |
| `floor/screen/src/view.rs`, `View::draw`; `strip.rs` | `now: (u64, u64)`. Ages (`saved 3 s ago`) from the second number, which counts from 1970 like `saved_at`. The clock of row 47 and the turns of two warnings from the first | 14.2; section 7, TIME; section 11, STRIP | 19:45 UTC |
| `floor/screen/src/main.rs`, `tools/shot/src/main.rs`, the screen's tests | the callers of `msg` and `draw` | 14.2 | 19:46 UTC |
| `world/worldhost/src/run.rs`, `wait`; `world/worldsys/src/kernel.rs`, the fake `wait`; `world/worldsys/src/bin/probe.rs` | when the time has come: `UNTIL` only if it is in `mask`, else 0 | section 7, WAIT | 19:24 UTC |
| `world/worldsys/src/bare.rs` | the wire is read from `WorldInfo` at every call | 8.2, first point of after_put_back (CH-04) | 19:29 UTC |
| `world/worldhost/src/host.rs`, `recv` | only the first 65,536 bytes of `cap` are checked | section 7, RECV | 19:29 UTC |
| `boot/src/start.rs`, five-level page tables | the message is `Pilot OS cannot run on this PC: five-level page tables are on.` | section 4, boot step 1 (CH-16) | 19:49 UTC |
| `kernel/src/wire.rs`, `program.rs`; `boot/src/start.rs` | they take `abi::SAY_NAMES`, `QUEUE_BYTES`, `MSG_COST`, `KEYS_MAX` and `WORLDS` in place of their own copies. So these names of `abi` are in use now and must stay | sections 4, 6, 7 | 19:49 UTC |
| `kernel/Cargo.toml` | the feature `bad_nothing` | 15.8, T23 | 19:53 UTC |

**Still open.** Code that is there and does not yet do what the contract says:

| Where | What | Why |
|---|---|---|
| `floor/screen/src/view.rs`, key G | when a door exists: G sends WANTGO and keeps `stops`; `msg` gives `Do::Go(stops)` when GOOK comes. The first slice has no door, so its G calls GO at once. Test T00 needs that until then | 13.1, 10.4 |
| `world/worldsys`, every file | each thread has its `Tables` and a new thread copies them, but process numbers, the file tree and the host name are still reached directly | 14.3 (CH-08) |
| `world/worldsys/src/mem.rs` | when no page is free, the process that asked is ended. The contract ends the process that holds the most pages, writes a line to `/var/pilot/oom`, and answers -28 to a file write | 8.5 (CH-12) |
| `world/worldsys/src/files.rs`, `write_from` | a long write into a pipe that fills up ends with the count so far. Allowed at first; the rule is the Linux way, with the count in the thread's note | 8.2 |
| `world/worldsys/src/calls.rs`, `files.rs` | `/proc/pilot/missing` and `/proc/sys/vm/overcommit_memory` are not there. The count of refused control codes exists since 19:54 UTC (`calls::refused_code`, see `world-requests.md`); the calls of memory and files do not use it yet | 8.4, 8.6 (CH-12, CH-14) |
| `world/worldsys/src/core.rs`, `after_put_back` | `pages` is not read again. The builder asks what a world kernel shall do with another number (section 5, point 17; world-bench notes, 10.3) | 8.2 (CH-04) |
| `world/worldsys/src/calls.rs`, the group `Beside` | seven calls that are in none of the four lists of 8.4 are answered. For four of them 8.4 now says so (`alarm`, `pause`, `sync`, `sched_yield`). Three are still against "everything else answers -38": `sigaltstack`, `tgkill`, `tkill` (section 5, point 22) | 8.4 |
| `world/worldhost/src/door.rs` | ASK gets END with result 1. The contract sends ASK to the test servers | 15.4 |

**New, with no code yet:** the kernel's test feature `shake_spaces` and the
`MEM` lines of worlds and pools (they come with the worlds); a list of test
features in `Test.switch_on` of `bench/harness/testing.py`, which knows only
"no feature" and "one broken build" (15.8); `--ship` in `tools/build.py`
(15.2); the broken builds `bad_newer` (history) and `bad_random_pool` (world
kernel).

## 3. Every change, by section

"As built" means: a builder had taken this reading, the code does it, and it is now the rule. "New" means: code must be written or changed for it. The world-bench and the harness notes were written anew after 19:20 UTC, and their questions got new numbers. So this table names those notes without a question number.

| Section | What is new | Concerns | From |
|---|---|---|---|
| 1 | "Public" is what `next/road.md`, stage 2, says; a named computer with hardware virtualization | nobody's code | CH-25 |
| 4, boot step 1 | stop if five-level page tables are on, with its exact message. New: the words of the message | boot | CH-16 |
| 4, boot step 2 | the exact message when there is no 1024 x 768 mode. As built | boot | boot's question |
| 4, boot step 3 | the IOMMU covers all devices if flag bit 0 is set or its list names every device on PCI bus 0 (QEMU does the second); message for a PC without an I/O APIC. As built | boot | kernel notes, question 1 |
| 4, boot step 4 | a saved value with another length or other attributes: message and stop. As built | boot | kernel notes, question 11 |
| 4, after boot step 7 | any other fault: one line that says why, then stop; the boot program prints through the firmware, then on COM1; tests read COM1. As built | boot, harness | kernel notes, question 11; harness notes |
| 4, kernel step 3 | the clock is the processor's counter (TSC); a two-digit year means 20xx. As built | kernel | kernel notes, question 18 |
| 4, new paragraph | the kernel's lines on COM1, word for word: the first line, `start N`, `floor_sum`, `MEM` (hex with `0x`; the name can hold a space; one line for both directions of a wire), a last line that begins with `kernel ready`, `RESET NAME: reason`, `THE PC STOPS: reason`. As built. New: the names `world 0`, `world 1`, `pool history`, `pool net` | kernel, harness | kernel notes 1.1 and question 8; harness notes |
| 4, floor step 1 | the start is a put-back for the world like any other: a new epoch, PUT, `PUTBACK`. As the workbench plays it. New for history | history, world kernel, workbench | world-bench notes |
| 4, code | `world_pages` and `world_base` are spelled with `WORLDS` | boot, kernel, history | CH-01 |
| 4, below the code | `abi` is 1, and who checks it: the kernel in `BootInfo`, a floor program in `StartInfo`, the world kernel in `WorldInfo`; the floor never reads it from `WorldInfo` (made exact by the check step); `fb_format` 0 and 1, `fb_stride`, `fb`; what the kernel finds at its start (rdi, a return address of 0 on the kernel stack, the page tables; the row of the registers is still empty); what a floor program finds at its start (rsp `2000_0000`, rflags 0x202, FCW, MXCSR, all others 0). As built | boot, kernel, screen, every floor program | foundation questions 1 to 3; screen question 12; kernel notes, questions 9 and 10 |
| 5.3 | "all pages are present" is how version 1 does it, not a promise | world kernel | CH-04 |
| 5.4 | the top table of a space comes from the world's pool too; UNMAP gives no table frames back, they are free again when the space is emptied (CLEAR, PUT). As the workbench counts it. New for the kernel | kernel, world kernel, workbench | world-bench notes |
| 6 | what is fixed for exactly two worlds | everyone | CH-01 |
| 6, below the code | the block shows what the kernel keeps, not its layout (`wanted` may be left out); a message takes 8 bytes and its length in a queue; `room` is true while 65,544 bytes are free; a 65th keyboard code is dropped. As built | kernel, workbench | kernel notes, questions 12 and 13; world-bench notes |
| 7, first paragraph | a call without a second result keeps rdx too. As built | kernel, workbench | world-bench notes |
| 7, code | `WORLDS` | everyone | CH-01 |
| 7, below the table | numbers 42 to 47 stay free too (18.2 gives them a use); SEND and RECV look at the wire first (`NO`), then at pointer and length (`BAD`), then at the queue. As built | kernel, workbench, attack kit | follows CH-09; kernel notes, question 5 |
| 7, WAIT | returns when the time has come; `UNTIL` only if chosen; `KEYS` goes to the screen, `GATE` to the screen and the door. As the kernel does it. New for the workbench | kernel, workbench, world kernel, every floor program | foundation; kernel notes, questions 2 and 3; world-bench notes |
| 7, RECV | at most the first 65,536 bytes of `cap` are checked and written. As the kernel does it | kernel, workbench, attack kit | kernel notes, question 5 |
| 7, TIME | times for the kernel count from the start; every time that is stored or sent counts from 1970 | history, door, screen, sender, checker | screen question 2 |
| 7, ENTER | reasons 5 and above are kept, and a world kernel treats an unknown reason like `TIMEUP` (CH-02). If `until` has come already: `TIMEUP` at once, the thread has not run. The four result fields are written at every return; what does not apply is 0; `FAULT` has `vector` 14. As the workbench plays it. New for the kernel | kernel, world kernel, workbench | CH-02; world-bench notes |
| 7, MAP | what makes an entry bad: another rights bit, a page outside the world, an address that is not a multiple of 4,096 or not below `USER_TOP`. As `checks::may_map` does it | kernel, world kernel, attack kit | CH-02; foundation question 4 |
| 7, "Spaces are a cache" | the kernel may empty any space at any time | kernel, world kernel | CH-04 |
| 7, RESET | a Frozen program stays as it is; the answer is still 0. As built | kernel, door | kernel notes, question 7 |
| 7, SAY | the names (`sender 0` to `sender 3`); odd bytes as `\x` and two small hex digits; a length of 0 is allowed. A backslash is not changed here (on the screen it is). As built | kernel, harness | foundation; kernel notes, question 4 |
| 7.1 | the bar of a stopped PC is pure red (255, 0, 0) without text; an NMI goes on as after a timer interrupt; a machine check stops the PC. As built | kernel, harness | kernel notes, question 14; harness notes |
| 7.2 | the 10 ms of rule 1 count over all turns since the last WAIT; a trusted program that takes turns is not held by the gate. As built | kernel | kernel notes, question 15 |
| 7.3 | one place for the frame of a world page | kernel | CH-03 |
| 8, below the code | the size of a `Frame` belongs to the ABI number; bytes 192 to 511 stay zero | kernel, world kernel | CH-02 |
| 8.1 | the stack of 256 KB lies behind the last part of the world kernel file, then the seed; how a path of the seed looks; entries sorted; `mode` is the rights only; `WorldInfo.seed` counts from the start of world memory. As built | image tool, world kernel, workbench, testworld | world-bench notes |
| 8.2, restart rule | a call that must act before it waits (`vfork`) writes that into the note. As built. A read that has bytes ends with them. A long write into a pipe that fills up goes on until all bytes are written, with its count in the note, as on Linux; at first it may end with the count so far, as the code does today (changed by the check step) | world kernel | world-bench notes; check step |
| 8.2, after_put_back | first point: read `WorldInfo` again | world kernel, testworld | CH-04 |
| 8.2, at the end | page tables are a cache too: free with CLEAR and map again | world kernel | CH-04 |
| 8.3 | `/boot/world.map`: one line for each function, decimal numbers, written by the image tool; the other texts of `uname` (`Linux`, `pilot`, `#1 Pilot OS`, `x86_64`, `(none)`). As built | image tool, world kernel, workbench, harness | world-bench notes |
| 8.4, at the end | refused control codes are counted; `/proc/pilot/missing`; call groups whole or not at all; calls that cannot report an error come first. Made exact by the check step: seven of the twelve are among the 27, `umask` is among the 55, and `alarm`, `pause`, `sync` and `sched_yield` are in no list and are the exception to "everything else answers -38" | world kernel | CH-14, CH-15; check step |
| 8.5, clone | a third set of flags, `VM VFORK SIGCHLD`, for `system()`, `popen()` and `posix_spawn`. As built | world kernel | world-bench notes |
| 8.5, five new points | no random state; Linux's signal frame; the start values in full; memory is promised freely and who ends when the world is full; `socket` answers -97 | world kernel | CH-05, CH-10 to CH-13 |
| 8.6 | `/proc` also has `sys/vm/overcommit_memory` and `pilot/missing` | world kernel | CH-12, CH-14 |
| 9.2 | kinds 20 and above are kept | history, door, checker, image tool | CH-07 |
| 9.3, at the end | what `checks::may_write` allows and what `next_record` means. As built | history | foundation question 5 |
| 9.5, point 6 | `older`: 0 fits or no BOOT record yet, 1 first warning, 2 second. As built | history, door, screen, checker | foundation question 6 |
| 9.5, point 7 | an unknown kind means a newer disk: write nothing, run nothing | history, door, checker | CH-07 |
| 9.6 | a block is free only when no kept moment of any world reaches it | history, checker | CH-06 |
| 9.7 | `check.py` reports an unknown kind and goes on | checker | CH-07 |
| 10.2, rule 2 | the reason of the hold is "you said: ask me first"; rules 3, 4 and 6 to 11 are not asked for a read. As `checks::may_send` does it | door | foundation question 7 |
| 11, first two paragraphs | a `zero` that is not 0 drops the message (as `rt::Get` does it); the door sends a world no CALL before the PLACES that answers its HELLO (as the workbench's door does it; new for the door) | everyone who reads messages; door | foundation notes 3.4; world-bench notes |
| 11, door and world | the values of DONE. As built | world kernel, door, port | world-bench notes |
| 11, door and screen | STRIP: `state` is LOOK's number; `saved_at` counts from 1970; at most two worlds; the rest is text in `alert`; more than two worlds or an `older` above 2 drop the message | door, screen | foundation; screen questions 3 and 10 |
| 12.3 | the model place is not in version 1 | nobody's code | CH-25 |
| 13.1 | a backslash shows as `\x5c`; the exact colours; where a text stands and how it is cut; states (a number N above 3 shows as `state N`, added by the check step) and ages; two warnings take turns; `no door yet`; row 47 with SAID and the clock `on for N s`. As built. New: G goes through WANTGO and GOOK | screen, harness, door | screen questions 1, 4 to 9, 13; harness notes |
| 13.2 | the bytes of the bound text. As `seal` does it | screen, sender | foundation question 8 |
| 14.1 | `abi` also holds section 5 and the kinds of section 11; history reaches world memory only through its `Pages`; `tools/fontdump`; the rules of the root workspace (`Cargo.toml` before `src`; each folder pattern needs a crate) | everyone | CH-03; foundation questions 9 and 10 |
| 14.2 | what a `mod` is (`screen::view`); `View::msg` and `View::draw` | screen, door, sender, port | screen questions 1, 2, 11 |
| 14.3 | `Tables`: every thread reaches process numbers, files, users, addresses, host name and System V objects through it (new). `Memory` and `Open` take the root, `w: &mut World`, right after `self`; a function added to `Open` comes with a body (as built) | world kernel | CH-08; world-bench notes |
| 14.4 | the font: `spleen-font` is used by `tools/fontdump` only; the screen includes `bench/font8x16.bin`. As built | screen, harness, licences tool | foundation question 9 |
| 15.1 | read the rules of 14.1 before adding a crate | everyone | foundation question 10 |
| 15.3 | a fresh copy of the disk for every PC of a test, a further start uses the same folder; QEMU gives exception 14 for 13 in two cases, and tests accept both. As built | harness, kernel, attack kit | harness notes; kernel notes, question 19 |
| 15.4 | a space holds a few control pages with a stub; worldhost takes the rseq registration of a child back itself, so `GLIBC_TUNABLES` is not needed. As built | workbench | world-bench notes |
| 15.5 | floorsim's two fake worlds start from one shared image | history (floorsim) | CH-06 |
| 15.8 | a dead build and an image that does not name its broken build count as not tested; the first line; `bad_nothing` is a real feature of the kernel; `shake_spaces` is a test feature | harness, kernel, build tool, world kernel, workbench | harness notes; CH-04 |
| 16, T04 | `bad_compat` is caught only on QEMU's processor: an Intel processor refuses `syscall` in 32-bit code | harness, attack kit | kernel notes, question 17 |
| 16, T07 | `bad_stop_net` lets port run too. As built | kernel, harness | kernel notes, question 16 |
| 16, T09 | part (e) and the broken build `bad_newer` | history, checker, harness | CH-07 |
| 16, T11 | step 4: no random value twice after going back, broken build `bad_random_pool`; in worldhost: `HELLO` on a new wire | world kernel, workbench, harness | CH-04, CH-05 |
| 16, T15 | pass: `accept-encoding: identity` and no `range` in the servers' logs | harness, door | CH-17 |
| 16, T18 | new title "An MCP client"; the result names the client and its version | harness, port | CH-25 |
| 16, T19, T20 | one more run with `shake_spaces` | kernel, world kernel, workbench, harness | CH-04 |
| 16, T23 | 55 broken builds (counted in section 16 after the edits: 53, `bad_newer`, `bad_random_pool`), and `bad_nothing` | harness | CH-05, CH-07 |
| 18.1 | three more limits, and the cost of page sums on a real processor | nobody's code | CH-24 |
| 18.2 | what each free number is kept for; eight new rows | nobody's code | CH-09, CH-18 |

Section 16 still has 24 tests. The line of contents did not change: no section was added.

Where a request did not fit as written:

- CH-04 and CH-05 gave T11 new sentences "for step 4". They are spread over
  the Do, Pass and Broken lines of T11.
- CH-07 said "in 9.5"; its text is point 7 there.
- CH-09's new row names call numbers 42 to 47. The sentence in section 7 that
  lists the free numbers got them too.
- CH-12 names `/proc/sys/vm/overcommit_memory`; the list of 8.6 got it too.
- CH-16's message differs from the one the boot program had built. The
  contract has the words of CH-16, which fit the other "cannot run" messages
  and the pattern that `kernel/devtests/boot_refuses.py` waits for.
- 15.8 needed a sentence that CH-04 only implied: the kernel names
  `shake_spaces` in its first line, like a broken build.

## 4. The four shared crates

Sizes, offsets and values are the same. Code that was written against the crates compiles as it is.

| Crate | Change |
|---|---|
| `abi::start` | `BootInfo.world_pages`, `StartInfo.world_base` and `world_pages` are `[_; WORLDS as usize]`. Still two entries. The check step changed the two comment lines above `ABI`; no code and no line number changed |
| `abi::calls` | `WORLDS` stands in the copied block of section 7. New names for numbers of section 6 and 7: `QUEUE_BYTES` (131,088), `MSG_COST` (8), `KEYS_MAX` (64), `SAY_NAMES` |
| `abi::layout` | `WORLD_VIEW` is `[u64; WORLDS as usize]` |
| `abi::rec` | new: `LATER` (20), the first kind that version 1 does not know |
| `checks`, `rt`, `seal` | comments only: the `CONTRACT?` notes are gone, because the contract answers them now. No line number of `rt` or `seal` moved |
| the four `tests/contract.rs` | they also hold the new sentences: `abi` 1, the screen formats, the queue, the keys, kind 20, the values of `older`, the SAY names, the free call numbers, `may_map`, `may_write`, rule 2, the start of a floor program, WAIT, the clocks, the bound text |

## 5. Not decided here: for the lead

1. **worldhost lives in `world/worldhost`.** 14.1 and 15.2 still say `tools/worldhost` and `cargo run -p worldhost` from the root (the first open question of the world-bench notes).
2. **Four cargo workspaces exist:** the root, `world/`, `kernel/testprogs/` and `bench/selftest/`. 14.1 now gives the rules of the root workspace only and does not say where the others belong.
3. **worldhost uses the library `libc` 0.2.192.** 14.4 does not list it, and rule 6 of section 2 allows only the libraries of 14.4.
4. **Test T00 and `bad_strip` are not in the contract** (the open questions of the harness notes). T00 is the test of a build slice with a stand-in port; the finished system has no such port. Whether it becomes a step of 15.1 or stays outside is open. `run.py --broken` runs `bad_strip` either way; T23 counts only section 16.
5. **`tools/shot` is not in the table of 14.1.**
6. **A long write into a pipe that fills up** (8.2). The editor step had made the world kernel's short write the rule. Linux ends such a write early only when a signal interrupts it, and the world-bench builder already lists "a pipe write that goes on after a wait" as work for builder B. So the check step turned the sentence round: the Linux way is the rule, and the short write is allowed at first. No code has to change today. Say so if you want the short write as the rule after all.
7. **The names `world 0`, `world 1`, `pool history`, `pool net` in the `MEM` lines** are a choice of this step. Nothing is built for them yet.
8. **`docs/build-notes/kernel.md`, 1.1,** says the line is `kernel ready`; the kernel writes more behind it. The contract says: a line that begins with `kernel ready`.
9. **Part C of the requests** (CH-20 to CH-23, CH-26) was not applied by this step.
10. **14.3 names a file `core.rs`** (world-bench notes, 10.2). In Rust a module of that name hides the language's own `core` where it is imported by name. The builders work with a rule against that import. A new name would mean renaming a file that three builders use now.
11. **The clock of a sleeping world** (world-bench notes, 10.2). A world that is saved in the middle of a long wait goes on from the clock value it read when the wait began. So a `sleep 2` that was saved after 0.5 s ends 1.5 to 2 s after the put-back. The time of the save is not in `WorldInfo`. Putting it there is a change of a fixed structure.
12. **`utimensat` and the times of files are in no list of 8.4** (world-bench notes, 10.2). `touch`, `cp -p` and `tar` use the call. Adding a name to a list of 8.4 makes a test of worldsys fail until its table follows.
13. **15.4 says "ASK goes straight to the test servers".** worldhost does not do that yet; T20's run in worldhost needs it (world-bench notes, 10.2).
14. **T19 says "the output differs" for `bad_cow`.** In worldhost the shell crashes with exit 139. The check that fails is the same one (world-bench notes, 10.2).
15. **The kernel notes ask for `kernel/testprogs/target/` in `.gitignore`.** That file is not this step's. Since 19:53 UTC there is a `kernel/testprogs/.gitignore`.
16. **Two notes of the world-bench builder that need no rule:** `/proc` is made of plain nodes, and `/proc/PID/mem` and `fd/` are still missing; the Linux side of T19 needs `/dev/null` where the shell runs, because the shell opens it for every background command.
17. **`pages` after a put-back** (world-bench notes, 10.3). 8.2 says: read `wire`, `pages` and `name` of `WorldInfo` again. The world kernel reads the wire at every call. It does not read `pages` again: its page allocator and its heap were laid out for the first number and come back with the memory. In version 1 the number of pages of a world never changes. The contract does not say what a world kernel shall do if it ever finds another number.
18. **`Tables`: "reached only through it"** (14.3, CH-08; world-bench notes, 10.3). With one table of each kind the handle is never looked at, and the code reaches the tables directly today. The text of the request is clear, so section 2 lists this as open work. Say so if version 1 may wait with it.
19. **T19 with `shake_spaces`: which parts run once more?** (world-bench notes, 10.3). The contract says "run the test once more". The workbench runs the shell test and the 200 forks with it, not the `sleep 1`.
20. **A cargo pattern for `bench/`** (harness notes, section 8). 14.1 says a new top folder gets its pattern in the root file with its first crate. `bench/selftest` is a workspace of its own, as `world/` and `kernel/testprogs/` are. With a pattern `bench/*/src/..` cargo would find two workspace roots and stop. This belongs to point 2.
21. **Test features in the harness** (harness notes, section 8). 15.8 lets the kernel name `shake_spaces` in its first line. The harness knows only "no feature" and "one broken build", so a run with a test feature would stop as "broken build". Whoever writes T19 gives `Test.switch_on` a list of the features that a run asked for.
22. **Calls that are in no list of 8.4** (the `CONTRACT?` mark at the top of `world/worldsys/src/calls.rs`). 8.4 says that everything outside its four lists answers -38. The world kernel answers seven such calls in a fifth group, `Beside`. Four of them are the ones CH-15 names, and the check step wrote that exception into 8.4. Three are not covered: `sigaltstack`, `tgkill` and `tkill`, which handlers on a stack of their own and the C library's `raise` and `abort` need. Decide together with point 12 (`utimensat`): either 8.4 says "everything else answers -38 until a tested program needs it", or these calls get a place in a list. A new line in 8.4 does not break the test of worldsys; a new name in one of the four old lists does, until its table follows.

## 6. What the editor step tested, and what it did not

Tested, all with a cargo folder of this step's own:

- `cargo test -p abi -p checks -p rt -p seal` in the repository, before and after each round: passed every time (80 tests before, 83 after).
- `python3 tools/build.py check --target-dir ...` in the repository, before the first round and after each round: passed every time.
- `cargo test --workspace` in the repository after the first round (19:15 UTC): 190 passed, 1 failed. The one is the test of section 0, point 1. After the second round the three tests of the screen that read the contract were run again: the same two pass.
- In `world/` after each round: the test of worldsys that reads the lists of 8.4 from the contract passed. After the first round all tests of worldsys and `cargo check --all-targets` passed. After the second round `world/build.py` built worldsys, probe and worldhost with the new `abi` (into a folder of this step's own, removed afterwards).
- `cargo fmt --check` for the four crates in the repository: clean. `cargo clippy` for them on the host, in a copy of the tree with the new contract and crates: no warning.
- The same copy built with the old and with the new crates: code, constants and data of kernel, screen and port are the same bytes.
- The code blocks of 14.2 and 14.3, with a body that does nothing for each function: they compiled with Rust 1.97.0 after the first round. The second round changed no code block.
- Counted by a script after each round: 24 tests, 55 different broken builds in the Broken lines of section 16. Every sentence of the accepted requests is in the contract exactly once (63 pieces searched).

Not tested:

- No PC was started. T00, the kernel's own tests in QEMU and `world/test.py` were not run.
- `cargo clippy` for the bare target and for the UEFI target was not run.
- Nothing of the new rules for worlds, history, the door or the checker has code yet, so no test tried them.

## 7. The check step, 19:30 to 20:00 UTC

A second agent, which wrote none of the above, read the change against the
requests, the builders' notes and the builders' code.

**What it found right.** Every accepted request (CH-01 to CH-18, CH-24,
CH-25) is in the contract once, in the place its request names: 64 pieces,
searched with a script of its own. One sentence of CH-15 no longer has the
words of its request (below). Nothing of part D or part E is in.
No sentence changed by accident: every removed word belongs to a request or
to an answer. Section 16 has 24 tests and 55 broken builds, and T23 says 55.
The code of sections 4, 7, 8 and 9.1 compiles as written, and so does the
code of 14.2 and 14.3 with a body for each function. The 15 structures of
`abi` have the same size and the same 119 field offsets as before the
change, and the 261 old numbers have their old values.

**What it changed in the contract.** Four sentences:

| Section | Before | Now | Why |
|---|---|---|---|
| 4, below the code | "A part that finds another number stops." | the kernel checks `abi` in `BootInfo`, each floor program in `StartInfo`, the world kernel in `WorldInfo`; the floor never reads `abi` from `WorldInfo` | root can write world page 0. Read to the letter, the old sentence let history stop, and with it the PC, when root wrote another number there |
| 8.2, restart rule | a call that has moved bytes ends with the count so far | a read ends with the bytes it has; a long write into a pipe that fills up goes on, with its count in the note, as on Linux; at first it may end with the count so far | the old sentence made a known difference from Linux the rule. No code has to change today (section 5, point 6) |
| 8.4, at the end | "Build these first of the 27." | the first seven are among the 27; `umask` is among the 55; `alarm`, `pause`, `sync` and `sched_yield` are in no list and are the exception to "everything else answers -38" | CH-15's own words did not fit the lists: five of its twelve calls are not among the 27, and four are in no list at all. The world kernel's builder had marked this |
| 13.1 | the four names of a state | also: a number N above 3 shows as `state N` | the screen's last open question; as built |

No code block, no number and no sentence that a test reads was touched. In
`abi` the two comment lines above `ABI` say the new sentence of section 4.

**What it changed in this file.** Sections 0, 1 and 2 said what had to
change in the builders' code. Most of that was done while the check ran, so
those sections now say what is done and what is open. Section 3 no longer
names question numbers of the world-bench and harness notes, which were
written anew. Section 5 has six more points (17 to 22).

**What it ran,** with a cargo folder of its own:

- `cargo test -p abi -p checks -p rt -p seal`: 83 passed, before and after its own changes (19:32, 19:55 and 19:59 UTC).
- `cargo test --workspace`: at 19:34 UTC 190 passed and 1 failed (the screen's test of section 0); at 19:51 and at 20:00 UTC, after the screen had followed, 192 passed and 0 failed.
- `python3 tools/build.py check --target-dir ...`: passed at 19:48 and at 19:55 UTC.
- In `world/`: the test of worldsys that reads the lists of 8.4 from the contract passed at 19:52 and at 19:59 UTC.
- `cargo fmt --check` and `cargo clippy --all-targets` for the four crates on the host: clean, no warning.
- One start of the image `out/first-light` as another agent had built it at 19:54 UTC, from a private copy, with the QEMU command of 15.3: the kernel's first line and `kernel ready` after 1.6 s, the lines `start 1`, `floor_sum` and `MEM` as section 4 gives them, the strip on a screenshot, no tick while stopped, ticks after G, none after F12. This is not test T00 and no acceptance test.

**What it did not test.** No test of section 16. Not `world/test.py`, not
the kernel's own tests in QEMU, not T00 of the harness. No clippy for the
bare and the UEFI target. The new rules for worlds, history, the door and
the checker have no code yet.
