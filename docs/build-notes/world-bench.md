# Build notes: world-bench

Step "bench" of the workflow "the Linux layer". It went first and alone.
The three builders who come next start from this file.

## 0. Read this first

1. **A real Linux program runs on worldsys, in worldhost.** This answers the
   first half of the open question of section 17.2 of the contract. The
   unchanged BusyBox of appendix C runs in a world of 64 MB.
   `busybox echo hello` prints `hello`. The second half, in QEMU, is open.
2. **Test W19 passes, all seven checks, and its broken build fails at check a.**
   It passes with a thin world kernel. Do not read "W19 passes" as "the Linux
   layer is done": 9 of the 55 Linux calls that must work still answer -38,
   and there are no threads and no network. Section 11 has the list.
3. **The difference test is the main tool.** 17 cases give the same output,
   exit code and files on real Linux and in a world. One more case is a
   listed difference (`touch`). Add a case for everything you build.
4. **Nothing here has run on our own kernel.** Everything ran in worldhost.
5. **`/dev/null` is a plain file on this machine** (see
   `foundation.md`). Never write `> /dev/null` around a cargo command here:
   cargo then reads your output as source code and fails. `build.py` empties
   the file before each cargo run. The tests use a pipe as empty input.
6. **Three builders work at the same time now.** Section 14 says how not to
   step on each other: own cargo folder, own `--out` folder, own files.
7. **The contract changed at 19:12 and 19:23 UTC on 24 December 2026, while
   this step was ending** (`docs/build-notes/contract-changes.md`). I followed what it
   asks of the world layer where it was small: WAIT gives `UNTIL` only if
   chosen; the wire is read again after a put-back; a space that the kernel
   emptied is shown again; the switch `shake_spaces` and one more check of
   W19 for it; RECV; an unknown reason of ENTER; `Tables`; `CLONE_PIDFD`.
   What the new text asks and is **not built** is in section 11, with the
   builder it belongs to. Read that list before you plan.

## 1. What is here

| File or folder | What it is |
|---|---|
| `seed/fetch.py` | fetches BusyBox, checks it, builds `seed/busybox`, proves appendix B on Linux |
| `seed/busybox/` | the first files of a world. In git: `root/shell-test.sh`, `etc/passwd`, `etc/group`, `etc/hosts`, `etc/nsswitch.conf`, `etc/os-release`. Made by `fetch.py`, not in git: `bin/busybox`, 271 links, empty `tmp`, `var/pilot/out`, `dev`, `proc` |
| `seed/LICENCES`, `seed/.gitignore` | every seed file with origin, licence and source to ship; what git ignores |
| `world/Cargo.toml`, `world/Cargo.lock` | a cargo workspace of its own: `worldsys`, `worldhost` |
| `world/worldsys/` | the world kernel: a library, the program `worldsys`, and the program `probe` |
| `world/worldhost/` | the workbench of contract 15.4: a library and the program `worldhost` |
| `world/build.py` | builds both; `--bad NAME`; `--out DIR` |
| `world/test.py` | `bench`, `W19`, `--broken W19`, `diff`, `all` |
| `world/tests/diff/` | the cases of the difference test, and `known-differences.txt` |
| `docs/build-notes/world-bench.md` | this file |

Lines, with comments: worldsys 9,000 and 1,400 of tests; worldhost 4,600 and
200 of tests; the three Python tools 1,300.

Libraries from outside: `linked_list_allocator` =0.10.6 (worldsys, bare
target only) and `libc` =0.2.192 (worldhost only; MIT OR Apache-2.0).
`crates/abi` and `crates/rt/link.ld` are used by path and not changed.

## 2. Commands and what they print

`fetch.py` was run from a clean tree (no `seed/.cache`, no fetched files).
All the others were run again at the very end, after the last change of the
code, on 24 December 2026. The lines are what I saw. Times are from this
shared machine.

```
export CARGO_TARGET_DIR=$PWD/target/world-bench     # each builder: its own folder

python3 seed/fetch.py                               # 1.4 s
  fetch.py: fetched http://archive.ubuntu.com/ubuntu/pool/main/b/busybox/busybox-static_1.36.1-6ubuntu3.1_amd64.deb (1008874 bytes)
  fetch.py: seed/busybox is built: bin/busybox, 271 links, 5 own files
  fetch.py: appendix B on this Linux: exit code 0, 111 bytes, SHA-256 3482ae9b7bffff5dadec67e50e9352f5c555d83cbf4e8616da3b9210fec04e09: as the contract says

python3 world/build.py                              # 7 s from nothing, 4 s after a change
  build.py: WARNING: /dev/null on this machine is a plain file, not the null device. This build empties it before each cargo run.
  build.py: out/world/worldsys: 370,120 bytes
  build.py: out/world/probe: 68,784 bytes
  build.py: out/world/worldhost: 732,960 bytes

python3 world/test.py all                           # 32 s: bench, then W19, then diff
  bench: speed: ... (see section 13)
  bench: probe: 170 checks passed, 0 failed
  bench: the probe caught each of the 6 rules that worldhost left out on purpose
  bench: PASS
  W19 a  PASS  the shell test of appendix B: exit code 0, the 111 bytes of appendix B, 1.28 s
  W19 b  PASS  sleep 1 takes a second: `sleep 1` took 1.046 s
  W19 c  PASS  200 forks leave nothing behind: 200 forks, no process left over, +2 pages difference (allowed: 16)
  W19 d  PASS  no child process outlives worldhost: 4 and 2 child processes, none alive after the end and after a kill
  W19 e  PASS  the shell test with put-backs: 20 put-backs at random kernel calls and 3 during a sleep (seed 936364)
  W19 f  PASS  a wrecked world kernel is reported: worldhost reported the broken world (exception 14 at rip 0x4010df73) and ended cleanly
  W19 g  PASS  the shell test and the forks with shaken spaces: the spaces were emptied 2387 times; the 111 bytes of appendix B and 200 forks all the same
  W19: 7 of 7 checks passed
  diff 01-echo                  SAME
  ... 16 more lines that say SAME, and:
  diff 11-touch                 known difference: touch sets the times of a file with the call utimensat. ...
  diff: 18 of 18 cases are the same on Linux and in a world, or differ as listed

python3 world/test.py --broken W19                  # 6 s
  --broken W19: the normal build passes check a. Building worldsys with bad_cow ...
  --broken W19: PASS. With bad_cow, check a fails: exit code 139, 19 bytes: 'Segmentation fault\n'

cd world && cargo test                              # 80 tests passed, 0 failed
```

In the same last run: `cargo fmt --all -- --check` found nothing, and `cargo
clippy --workspace --all-targets` gave no warning, for this computer and for
the bare target. Earlier I built worldsys a second time in another cargo
folder: the file was the same, byte for byte. I did not repeat that after the
last changes.

`python3 world/test.py W19`, `W19 a c`, `diff`, `diff 02-files` and `bench`
run one part alone.

By hand:

```
out/world/worldhost seed/busybox /bin/busybox echo hello          # prints hello; exit code 0
out/world/worldhost seed/busybox /bin/sh -c 'echo a; echo b'      # prints a and b
out/world/worldhost seed/busybox /bin/sh /root/shell-test.sh      # the 16 lines of appendix B
out/world/worldhost --calls seed/busybox --run 'ls /'             # every Linux call, like strace
out/world/worldhost --help
```

Do not run `cargo test --all-features`: it switches `bad_cow` on.

## 3. worldhost: how it works

worldhost is a tool for ordinary Linux. It is not part of Pilot OS. It runs
one world and plays our kernel, history and the door for it. The lead's
decisions all worked on this machine; none had to be changed.

### 3.1 The processes

- **World memory** is one `memfd`. worldhost has it mapped, and reads and
  writes it directly.
- **The world kernel process** is a child of worldhost under `ptrace`. It
  holds only world memory, mapped at `4000_0000`, readable, writable and
  runnable: the flat view of 5.3. It runs the real bare file
  `out/world/worldsys`, which the first-moment code put into world memory.
  No code of worldsys is inside worldhost. Its `syscall` instructions are our
  kernel calls: `PTRACE_SYSEMU` stops the child at each one and the host does
  not run it.
- **A space** is one more child that holds only what MAP put there.
- How a child is made (`sys.rs`): `fork`; the child asks to be traced and
  stops. worldhost then takes back the child's rseq registration (it asks the
  host for it with `PTRACE_GET_RSEQ_CONFIGURATION`, so
  `GLIBC_TUNABLES` is not needed), maps the **control pages**, unmaps
  everything else, and makes the instruction CPUID stop the child.
- **The control pages** are 64 KB that all children share with worldhost:
  a few instructions (the stub) and a table of host calls. To change a
  child's memory, worldhost writes `mmap` and `munmap` calls into the table
  and lets the child run the stub. One round trip can make 1,164 host calls.
  Neighbours in the space that are neighbours in the world become one `mmap`.
- If worldhost ends or is killed, the host kills every child
  (`PTRACE_O_EXITKILL`). worldhost also kills and reaps them itself at its end.

### 3.2 The kernel calls

`host.rs` plays SEND, RECV, TIME, RANDOM, ENTER, MAP, UNMAP and CLEAR, and
`run.rs` plays WAIT, with the numbers, argument rules, results and errors of
section 7. Every other number answers NO. The program `probe` (section 8.4)
checks 170 of these rules from inside a world.

- Queues hold 131,088 bytes. SEND answers FULL. The door takes messages only
  when the world waits, or every 10 ms, as on one processor.
- WAIT returns when the time has come. `UNTIL` is in the result only if it
  was chosen: `WAIT(0, t)` returns 0. PUTBACK is always chosen.
- RECV checks at most the first 65,536 bytes of the room it is given.
- `--shake-spaces` is the test feature `shake_spaces` of 15.8: worldhost
  empties all spaces of the world at every tenth return from ENTER. The
  report's `end` event counts it in `shakes`.
- ENTER loads the frame, lets the child run, and writes the frame back with
  reason, vector, error and addr. It cleans rip, fs_base, gs_base, rflags and
  MXCSR first. It never lasts longer than 10 ms (plus up to 1 ms, the tick of
  worldhost's clock).
- MAP counts the page-table frames that a kernel with four levels of tables
  would need, and stops at `pages / 64 + 512` per world.
- CPUID is answered by worldhost with the bit OSXSAVE off, as our kernel's
  processor would. So programs leave AVX alone. This matters: without it a
  program that is put back in the middle of a copy would lose the upper
  halves of vector registers, which a frame does not hold.

### 3.3 History

One moment can be taken and put back (`--moment-at`, `--moment-ms`,
`--back-after`, `--back-ms`, `--jump-ms`).

- A moment is a copy of world memory and the registers of the world kernel
  process. It is taken at a kernel call, **before** the call is played, with
  rip back on the `syscall` instruction. That is the state of a world that
  sleeps in WAIT (section 7), and for the other calls it is the state just
  before the instruction. It can also be taken while the world sleeps in WAIT.
- A put-back does what PUT and 9.4 say: memory, a new epoch and the moment
  number in `WorldInfo`, registers cleaned, all 256 spaces emptied, both
  queues emptied, PUTBACK raised. `--jump-ms` moves the kernel's clock at that
  moment, forward or back, to play "another day".
- The first start is a put-back too (epoch 1, PUTBACK raised), because
  history loads the present moment at every start of the PC.
- `--back-wire 4` puts the world back with wire 4 in `WorldInfo` (T11). From
  then on wire 3 answers NO, and HELLO must come on wire 4.

### 3.4 The door

`door.rs` speaks the messages of section 11 on wire 3.

- It waits for HELLO and answers with PLACES (an empty list). It sends no
  CALL before that.
- The steps come from the command line: the command words, then `--run`,
  `--job`, `--read`, `--write`, in order. Each is one CALL. It waits for the
  DONE with the same id, prints the text to stdout and one line to stderr.
- ASK gets END with result 1. Anything else is dropped and counted.
- After a put-back the open step ends without a result, the door waits for
  HELLO again, and goes on with the next step. So a test writes:
  `--run CMD --job 1,60 --read /var/pilot/out/1`.
- It gives up if the world does not answer 5 s after the time limit of a step.
  If the world waits without a time limit and the door only waits for the
  world, worldhost ends at once with "dead end". This finds a missing
  `core::changed` in seconds.

### 3.5 What it prints, and how it ends

- `--log` shows the world kernel's log. `--calls` makes the world kernel log
  every Linux call with arguments and result. `--trace` prints every kernel
  call. `--report FILE` writes one line of JSON per event: `start`, `child`,
  `hello`, `call`, `taken`, `done`, `moment`, `back`, `asked`, `dropped`,
  `no_answer`, `broken`, `end`. `calls` in an event is the count of kernel
  calls so far. Texts are hex (`text_hex`).
- Exit code: that of the last command (0 to 239). 240 a step was answered "not
  ok". 250 the world is broken. 251 no answer, dead end or `--limit`. 252
  worldhost's own fault. 253 usage.
- A world is broken when the world kernel process has an exception (7.1).
  worldhost then prints vector, error, address and rip, and the last lines of
  the log. A panic of worldsys shows there as `PANIC at file:line: text`.

### 3.6 Where worldhost is not our kernel

1. **The error code of a page fault.** The host tells only the address. So:
   a fault on a page that is in the space is told as a write (or as a fetch,
   if the address is rip and the page may not run). A fault on a page that is
   not there is told as a read (or a fetch). Our kernel will say "write"
   there. `mem.rs` copes with both: for memory that is the program's own it
   makes a writable page at the first touch.
2. **The control pages** lie in every space at `6FFF_FFE0_0000`. When a
   world kernel maps a page there, worldhost moves them away first, so MAP
   works at every address. But a program that reads that address without a
   mapping gets no fault here.
3. **The lowest pages.** This host does not let worldhost map page 0
   (`vm.mmap_min_addr`). MAP still counts as done. A program that then
   touches the page stops worldhost with a clear message.
4. **32-bit entries.** `int 0x80` comes back as EXC 13 with rip on the
   instruction, as our kernel would do it; the probe checks that. `sysenter`
   is meant to come back the same way, but I did not try it, and rip may be
   wrong there. A far jump into the host's 32-bit code segment would work
   here and is an exception on our kernel. I did not try that either.
5. **Instructions that our kernel leaves off but the host has on.** The
   contract (section 4) keeps FSGSBASE and OSXSAVE off. The host has them on, so
   `rdfsbase` and `xgetbv` would work in a space here. I did not try them.
   Programs should not use them: `AT_HWCAP2` is 0, and CPUID shows no OSXSAVE.
6. **The flag AC** is taken out while a program runs, because the host would
   check alignment and our kernel does not.
7. **Moments** are taken only at kernel calls and during WAIT, never between
   two instructions of the world kernel.
8. **The host allows 65,530 mappings per process.** A space whose pages are
   scattered in the world can reach that. Then MAP fails with a message that
   names worldhost's limit. BusyBox is far from it. Node may come near.
9. There is one world, no lease, no record, no dirty pages, no gate.
10. Calls without a second result leave rdx as it was. SEND and RECV check the
    wire (NO) before the pointer (BAD).

## 4. The first moment

`worldhost/src/first.rs` is library code without any system call:
`first_moment(pages, wire, name, worldsys_file, entries, out)`. It gives the
registers and a `Plan`. `out` is anything that takes bytes at an offset
(`Sink`), so the image tool can write straight to its disk format.
`tree::read_folder` turns a folder of the host into the entries.

```
page 0            WorldInfo (epoch 0, moment 0); the rest of the page zero
pages 1 to 255    zero
page 256          the loaded parts of the world kernel file, each at its address
then              256 KB of stack, from a page boundary; rsp = its end
then              the seed: SeedHead, the entries, all names; then each file from a page boundary
then              free pages
```

Registers: rip = entry, rsp = end of the stack, FCW 0x37F, MXCSR 0x1F80, all
others 0.

Choices that I took here. The contract has the same now (8.1, 8.3):

- The stack lies right behind the world kernel file. The world kernel needs
  no symbol for it.
- A seed path is the full path with a leading `/`. There is no entry for the
  root folder. Entries are sorted so that a folder comes before what is in it.
  `mode` holds the rights only. A folder, a link and an empty file have
  `data_page` 0.
- `/boot/world.map` is not in the seed folder. `first_moment` makes it from
  the symbols of the world kernel file: `offset size name`, decimal, one line
  for each function. `offset` is the byte in `/dev/world`.

What worldsys does at its start (`lib.rs: layout`, `bare.rs`): the heap is the
pages right behind the seed, one eighth of the world (at least 2 MB, at most
128 MB). All pages behind the heap belong to the page allocator. The files of
the seed stay where they are and are "adopted": the file is the holder of its
pages. A world of 4 MB is refused with a panic line; 8 MB works; 1 GB works.

**The log.** worldsys logs into a ring of text in world pages 1 to 16
(`log.rs`): `"PILOTLOG"`, a count of bytes written, a level, then the text.
worldhost prints it. On our kernel a test can read it with `pmemsave`, and
root with `/dev/world`. The level (byte 4112) can be set from outside: 1 logs
every Linux call. Page 255 is left alone for `testworld`.

## 5. worldsys: how it is laid out

The comment at the top of `worldsys/src/lib.rs` is the short form of this
section. Each file starts with what it owns and what is thin in it.

### 5.1 One root, and names

All state hangs on one `World` (`lib.rs`): `k` (the nine kernel calls),
`base` and `pages` (world memory), `mem`, `files`, `pipes`, `procs`, `core`,
`hand`, `http`, `calls`. There is no other global state. The heap and the log
are the two exceptions, and both lie in world memory.

Every function that crosses a file border takes `w: &mut World` first.
Across files a thing is named by a small number, never by a reference:

| Thing | Name | Where it lives |
|---|---|---|
| a thread | `Tid`: what `gettid` gives. The first thread of a process has its pid | `w.core` (`core::Thread`) |
| a process | `Pid`: what `getpid` gives. Pids start at 2. Pid 1 stands for the world kernel | `w.procs` (`proc::Proc`) |
| the memory of a process | `Space`: the number of its space in the kernel, 0 to 255 | `w.mem` (`mem::Memory`) |
| an open file | `OpenId`: what one or more file numbers point to | `w.files` (behind `files::Open`) |
| a file in the tree | `Ino` | `w.files` (`files::Node`) |
| the registers of a thread | the byte offset of its `Frame` in world memory | world pages, four frames per page (`core::frame`) |

A process has: one `space`, its file numbers (`files::Fds`), its place in the
tree (`files::Fs`: folder and umask), its signal settings, its threads.

Every thread has a `Tables` (14.3, in `lib.rs`): seven handles that say which
table of each kind it uses. A new thread copies them from its maker. This is
thin: there is one table of each kind, and the code still reaches `w.procs`,
the tree and the host name directly, not through the handle.

### 5.2 The three interfaces of 14.3

- `kernel::Kernel`: as in the contract. `bare::Real` is the `syscall`
  instruction. `kernel::Fake` is for host tests.
- `mem::Memory`: as in the contract, with one more first argument, `w`.
- `files::Open`: as in the contract, with `w`. It has four more functions
  with a body (`stat`, `seek`, `ino`, `close`). A new function must come with
  a body, so that the owner of http.rs does not have to follow every change.

Why the extra argument: without it these functions could not reach the
kernel, the pages or the tree. 14.3 says the same now.

**Take out, use, put back.** A `Memory` and an open file both need the whole
root while they work, and both live inside the root. So `mem::with(w, space,
|m, w| ...)` takes the memory out of its table, runs the code, and puts it
back. `files::with_open` does the same for an open file. While the code runs,
a second `with` for the same thing fails (EFAULT, EBADF). Other files use the
short forms and never see this: `mem::get`, `mem::put`, `mem::read`,
`mem::write`, `mem::get_str`, `mem::fault`, `files::read`, `files::write`,
`files::ready`, `files::page`.

### 5.3 One shape for every Linux call

`fn(&mut World, Tid, &[u64; 6]) -> Res`, where `Res = Result<i64, Errno>`.

- `Ok(v)`: v goes into rax.
- `Err(e)` with a Linux error number: rax = -e.
- `Err(WAIT)`: the restart rule (5.4).
- `Err(GONE)`: nothing to write (the thread ended, or execve and
  rt_sigreturn gave it new registers).

`calls.rs` holds the whole table of 8.4: 55 that must work, 27 that may
answer -38 at first, 4 that must stay at -38, 19 for later. Each entry names
the function in the file that owns the call. A function that is not written
is made with the macro `not_yet!` and answers -38. A host test reads section
8.4 of the contract and compares names and groups. Every -38 is counted by
number; `cat /proc/pilot/refused` shows `number count name`.

### 5.4 The loop and the restart rule (core.rs)

One round (`core::turn`):

1. If `WorldInfo.epoch` changed: `after_put_back`.
2. In every 32nd round, and after TIMEUP or WAIT: take the messages of the
   door, look at the clock.
3. The thread that ran last goes on while it can. When it waits, ends, or its
   32 rounds are over: every waiting call runs again, then the next thread in
   line is chosen. Before a thread runs, its signals are taken.
4. ENTER and handle the reason, or WAIT if no thread can run.

A call that has to wait gives `Err(WAIT)`. The loop puts rip back onto the
`syscall` instruction and marks the thread as waiting. A waiting call runs
again when something may have changed: the loop does that itself after every
Linux call that did not wait (when the caller stops running), and code that
changes something outside a Linux call says `core::changed(w)`. To run a call
again the loop does not go through the kernel; it calls the function again.

The small note of 8.2 is `Thread.note`: `until`, `woken`, and `value` for the
call's own use. `core::wait_until(w, t, ns)` sets the end of a wait at the
first run and gives the same end at every later run. The note is forgotten
when the call has ended.

`after_put_back`: the clock goes on from its last value; every space is
cleared and each memory notes that the kernel lost its pages
(`mem::after_put_back`); what was on the wire is forgotten; the hand forgets
its open CALLs and gives the running steps; HELLO is sent with them. Until the
PLACES with the id of that HELLO comes, every message is dropped. At the very
first start the same happens, because no epoch has the value that the loop
starts with.

### 5.5 Memory (mem.rs)

- `Pages` gives out world pages. Each page has a count of holders. One
  holder may write; more holders mean copy on write; none means free.
- A `Memory` keeps *areas* (what the program asked for; they cost nothing)
  and *slots* (which world page stands where, once touched, and whether the
  kernel's tables show it).
- The kernel's tables are a cache. A page gets into a space at a fault. After
  a put-back the next fault of a space puts back everything it had, in
  batches of 256. If the pool of page tables is used up, spaces are cleared
  and fill again fault by fault.
- The kernel may empty a space at any time and does not say so (section 7).
  The sign is a fault on a page that the kernel had with rights enough for
  the touch. Then `Memory::fault` shows everything again at once, as after a
  put-back. For a big program that is much work at every emptying; showing
  only the pages near the fault would be cheaper. That is open for builder A.
- A file is mapped in place: the slot holds the file's own page, read-only.
  The first write copies it.

### 5.6 Files (files.rs)

- The tree is plain nodes: folder, file, link, device, and two kinds for
  `/proc`. A file is a list of world pages; a page that was never written is
  a hole and reads as zeros.
- `/dev` and `/proc` are ordinary nodes that the world kernel adds at its
  start. `/dev` holds `null`, `zero`, `full`, `random`, `urandom`, `tty` and
  `world`. Root can remove them like any file.
- `/proc/PID` is a folder that `proc.rs` adds when a process starts
  (`files::proc_started`) and takes away when it is gone (`files::proc_gone`);
  `files::proc_changed` after execve. The text of a `/proc` file is made
  when it is opened (`Source`). `/proc/self` is a link that leads to the
  process whose call runs; `calls.rs` writes that pid into `w.files.caller`.
- `Fds` are the file numbers of a process: `get`, `add`, `put`, `take`,
  `fork`, `close_on_exec`, `close_all`.

### 5.7 What each file gives to the others

These are the functions that cross a file border today. Their signatures are
the interface: add to them, do not change them. (`sys_...` functions are
called only by the table in `calls.rs`.)

**mem.rs**

- `w.mem.pages`: `alloc`, `copy`, `hold`, `release`, `holders`, `bytes`,
  `adopt`, `free`, `total`. World pages and their holders.
- `Memory::new(w)`, then `mem::add(w, m) -> Space` or `mem::discard(w, m)`.
  A new, empty memory in a free space.
- `mem::with(w, space, |m, w| ...)`. Any work on one memory.
- `mem::get`, `put`, `get_str`, `read::<T>`, `write::<T>`. Bytes of a
  process, from a call.
- `mem::fault(w, space, at, write, run) -> Result<(), signal>`. For the loop.
- `mem::share(w, space)`, `mem::release(w, space)`. One more or one less
  process uses a memory; the last release gives everything back.
- `mem::after_put_back(w)`. For the loop.
- On a `Memory`: `map`, `protect`, `unmap`, `advise`, `fault`, `fork`, `get`,
  `put`, `put_as`, `brk`, `area_at`, `areas`, `resident`, `end`,
  `forget_kernel`, `kernel_lost_it`; fields `space`, `brk_start`, `brk`.
- `mem::PAGE`, `STACK_TOP`, `STACK_ROOM`.

**exec.rs**

- `exec::load(w, &fs, path, argv, envp) -> Result<Image, Errno>`. `Image`
  holds `memory`, `rip`, `rsp`, `exe`.

**files.rs**

- The tree: `w.files.walk(from, path, follow)`, `walk_parent`, `path_of`,
  `stat`, `node`, `node_mut`; `files::read_node`, `write_node`,
  `truncate_node`, `read_all`, `make_folders`; `files::ROOT`.
- Open files: the trait `Open`; `files::install(w, object, flags) -> OpenId`;
  `hold`, `release`; `read`, `write`, `ready`, `page`, `flags`, `ino_of`;
  `with_open`; `open_node`, `open_path`; `open_count`.
- File numbers: `Fds` (`new`, `get`, `add`, `put`, `take`, `list`, `cloexec`,
  `set_cloexec`, `fork`, `close_on_exec`, `close_all`); `files::open_of(w, t,
  fd)`; `Fs { cwd, umask }`.
- For proc.rs: `proc_started`, `proc_changed`, `proc_gone`. For calls.rs:
  the field `w.files.caller`.
- `files::load_seed(w)`. Called once, by `World::new`.

**pipes.rs**: nothing but its calls. `w.pipes.count()` for tests.

**core.rs**

- `core::changed(w)`; `core::now(w)`, `wall(w)`; `core::wait_until(w, t, ns)`.
- `core::frame(w, t) -> &mut Frame`; `w.core.thread(t)`, `thread_mut(t)`,
  `tids()`; the fields of `Thread` (`pid`, `state`, `note`, `mask`,
  `pending`, `clear_tid`, `robust_list`, `tables`).
- `core::new_thread`, `end_thread`, `restart_thread`, `pend`. For proc.rs.
- `core::send(w, message)`, `new_id(w)`; `w.core.places`, `door_ready`.
- `core::run(w)`, `core::turn(w)`.

**proc.rs**

- `w.procs.get(pid)`, `get_mut(pid)`, `pids()`; the fields of `Proc`
  (`parent`, `space`, `fds`, `fs`, `actions`, `threads`, `exe`, `args`,
  `step`, `ended`, `pending`, `in_vfork`).
- `proc::spawn(w, Spawn { .. }) -> Pid`. A new program from nothing, for
  the hand.
- `proc::end_process(w, pid, status)`, `signal_process(w, pid, signal)`,
  `signal_thread(w, t, signal)`, `ends_by_default(signal)`.
- `proc::uname_major()`: the function that test T02 changes. I tried it by
  hand with the command below. It writes `mov eax, 9; ret` over the function
  through `/dev/world`. `uname -r` then said `9.6.0-pilot`.

  ```
  set -- $(grep " uname_major$" /boot/world.map)
  printf "\270\011\000\000\000\303" | dd of=/dev/world bs=1 seek=$1 conv=notrunc
  uname -r
  ```

**hand.rs**: `hand::call`, `ended`, `tick`, `next_time`, `after_put_back`.
All for core.rs and proc.rs.

**http.rs**: `http::places`, `message`, `after_put_back`. For core.rs.

**calls.rs**: `calls::call(w, t)`, `TABLE`, `entry(number)`,
`refused_text(w)`; `w.calls.refused`, `w.calls.made`.

**lib.rs**: `World`, `w.info()`, `w.pid_of(t)`, `w.space_of(t)`, `Errno`,
`Io`, `Res`, `WAIT`, `GONE`, the five names, `Tables`, `layout`, `not_yet!`,
`log!`.

## 6. The hard meetings

**fork** (`proc::fork`). In this order: `Memory::fork` (mem.rs: a new space,
every page gets one more holder, the parent's writable pages become read-only
in the kernel's tables), `Fds::fork` (files.rs: the same open files, one more
holder each), a copy of `Fs` and of the signal settings, then
`core::new_thread` with the registers of the caller and 0 in rax. If a later
step fails, the earlier ones are undone.

**vfork, and what the C library does for `system()` and `popen()`**
(`proc::vfork`): the child gets the parent's space (`mem::share`) and the
parent waits until the child calls execve or ends. The parent's signals wait
with it.

**execve** (`proc::sys_execve`). `exec::load` builds a whole new memory and
changes nothing else. If it fails, the caller goes on. Only then: the other
threads end, `mem::release` of the old memory, `Fds::close_on_exec`, handlers
back to default, `core::restart_thread` with the new registers.

**mmap of a file** (`mem::sys_mmap`). The area keeps `(OpenId, offset)` and
holds the open file, so closing the file number changes nothing. At a fault
`files::page(w, id, n)` gives the world page of the file, in place.

**A blocking read on a pipe** (`pipes.rs`). The pipe end gives `Io::Wait`.
`files::sys_read` turns that into `Err(WAIT)`, or into EAGAIN with
O_NONBLOCK. When the writer has stopped running, the read runs again.

**/proc**: section 5.6.

**The memory of a process from a call**: `let space = w.space_of(t)?;` then
`mem::get`, `mem::put`, `mem::get_str`, `mem::read::<T>`, `mem::write`. Root's
writes through `/proc/PID/mem` will use `Memory::put_as(.., force = true)`.

## 7. Who owns what, and what to do next

| Builder | Files | Start with |
|---|---|---|
| A | `mem.rs`, `exec.rs`, `tests/mem.rs` | memory that two processes share (MAP_SHARED), with a test; memory that is writable and runnable at once, with a test (8.5); less work at fork; what happens when the world is full; a put-back in the middle of execve |
| B | `files.rs`, `pipes.rs`, `tests/files.rs` | times of files; `/proc/PID/mem` and `fd/`; eventfd, epoll; a pipe write that goes on after a wait; statx, sendfile, statfs; hard links |
| C | `core.rs`, `proc.rs`, `hand.rs`, `http.rs`, `calls.rs`, `tests/loop.rs` | threads and futex; a second stack for handlers; process groups; `getgroups` and the other small calls; the write tool's errors; sockets that answer "network unreachable" |

The table at the end of section 11 lists what the changed contract adds for
each builder.

Shared and changed only by adding: `lib.rs`, `linux.rs`, `kernel.rs`,
`msg.rs`, `log.rs`, `bare.rs`, `testing.rs`. Nobody of the three owns
worldhost, `build.py`, `test.py` or `seed/`. If one of them is wrong for you,
say so in your notes and change as little as you can.

Rules that keep the three apart:

- Do not change the signature of a `pub` function of your file that another
  file calls. Add a new one.
- Do not import the module `core` by its name (`use crate::core;`). Inside
  that file `core::mem::take` would then not be Rust's own. Write
  `crate::core::changed(w)`.
- A call that waits must not have changed anything, or it must note what it
  has done (`Thread.note`) so that the next run does not do it again.
- Only `mem.rs` calls MAP, UNMAP and CLEAR.

How to find what a program misses: `--calls` shows every call; `cat
/proc/pilot/refused` at the end of a command lists the calls that got -38.
After the shell test and a dozen common tools the list was: `rseq` (must stay
refused), `sendfile`, `utimensat`, `sched_getaffinity`, `statfs`,
`getgroups`, `sysinfo`.

## 8. Tests

### 8.1 W19 (`test.py W19 [a-g]`)

Each check runs in a fresh world of 64 MB from `seed/busybox`.

| Check | What it does | Passes when |
|---|---|---|
| a | `run` with `/bin/sh /root/shell-test.sh` | DONE has ok 1, job 0, exit 0, and the text is 111 bytes with the SHA-256 of appendix B |
| b | `run` with `sleep 1` | the step took at least 1.0 s and less than 3 s (from CALL to DONE) |
| c | three steps in one world: look at `/proc`; a loop of 200 `(exit 3)`; look again | the loop printed `forks 200`; `echo /proc/[0-9]*` shows only the shell that looks; `MemFree` differs by at most 16 pages |
| d | a normal run; and a run that is killed with SIGKILL while `sleep 20` runs | every child that the report named (pid and start time) is gone, at most 5 s after the kill |
| e | a run without put-back to count kernel calls; then 20 runs with a moment at a random kernel call (after the world took the CALL, and in the first nine tenths of the run), a put-back 1 to 3,000 calls later, and the kernel's clock moved by 0, 1 s, a day or back 50 ms; every second one comes back on wire 4; then `job 1` and `read /var/pilot/out/1`. Then 3 runs of `sleep 2; echo woke` with a moment after 0.5 s and a put-back 0.4 s later, clock moved by 0, a day, back 200 ms | every job ends with exit 0 and the file holds the 111 bytes; every sleep ends 1.2 to 2.5 s after the put-back |
| f | `dd if=/dev/zero of=/dev/world bs=4096 seek=256 count=64` | the report has `broken`, worldhost ends with 250, no child is alive, no new file is in the scratch folder |
| g | with `--shake-spaces`: the shell test, then a loop of 200 `(exit 3)` | the text is the 111 bytes of appendix B; the loop printed `forks 200`; worldhost emptied the spaces at least 100 times (I saw 2,387) |

Margins that the tests state: 16 pages in c (each step keeps one small output
file; I saw +2); the times in b and e.

About the sleep in e: a world that sleeps does not read its clock. After a
put-back its clock goes on from the value it last read. So a sleep of 2 s
that was saved after 0.5 s ends between 1.5 s and 2 s after the put-back. I
saw 2.0 s. See section 10.2, question 3.

Each check ends as PASS, FAIL (the world answered wrongly) or FAIL (no
answer). `--seed N` repeats the random choices of e; the seed is printed.
I ran e with seeds 1, 2 and 3 and 24 put-backs each, and W19 as a whole eight
times. All passed.

I saw each check fail while I built: a and e before pipes existed, c before
`/proc` existed. For d and f I did not build a broken variant.

Check g: before `Memory::fault` knew the sign of an emptied space, the shell
test with `--shake-spaces` did not end in 60 s. It was not wrong, only far
too slow: every page came back with a fault of its own, and at most nine
before the next emptying. Now it takes 1.4 s.

The other wire in check e: I put the old code back for one run (the wire kept
from the start). The run failed with "the world did not say HELLO". Then I
restored the code.

### 8.2 `--broken W19`

It first runs check a on the normal build. If that fails, the answer is "NOT
TESTED". Then it builds worldsys with the cargo feature `bad_cow` into
`out/world-bad_cow/` and runs check a with it. It passes only if the world
ran and answered wrongly. With `bad_cow`, parent and child write the same
pages after fork, and the shell ends with "Segmentation fault", exit 139.

### 8.3 The difference test (`test.py diff [case ...]`)

A case is a shell script in `world/tests/diff/NAME.sh`. It runs as `/bin/sh
-c TEXT`, in `/root`, with empty input, with `PATH=/usr/sbin:/usr/bin:/sbin:/bin`
and `HOME=/root`:

- **On Linux**: in a private copy of `seed/busybox` in the scratch folder,
  with the devices of a world in `/dev`. `seed/fetch.py` does it
  (`private_root`, `run_in_private_root`): `unshare --mount --pid --fork
  --mount-proc ... chroot`. So the command has its own `/proc` with only its
  own processes, and a parent with pid 1, as in a world. Nothing is mounted
  outside; both namespaces end with the command. Without the right to do
  this it falls back to plain chroot without `/proc` and says so.
- **In a world**: with the run tool.

Then two more commands list the files on both sides: `find` with `stat -c
'%F|%a|%N'` (kind, rights, name, link target) and `find -type f` with
`sha256sum`. `/proc`, `/dev`, `/boot` and `/var/pilot` are left out. In the
world the lists are fetched with the read tool, because a DONE carries only
8,000 bytes. Output, exit code and both lists must be equal.

`known-differences.txt` lists the cases that may differ, each with its
reason. A listed case that is the same on both sides is a fault too.

The 18 cases: echo and exit code; files and links; the shell; processes and
exit codes; umask and rights; pipes; file numbers; a file of many pages;
signals; the shell test with the files it leaves; `touch` (the listed
difference); scripts with `#!`; text tools; tar and gzip; find and xargs;
background commands; the environment; `system()` and `popen()`.

What this test found while I built: the missing `/dev/null` in the private
root; that `kill` reached a sleeping child at once (now the running thread
keeps the processor, as on Linux); that `system()` in awk did nothing (now
vfork); `utimensat`.

Write cases so that they do not depend on a race. `sleep 20 & kill $!` is
one: the signal can come before the child has set up its signals. Put `sleep
0.3` between.

### 8.4 The workbench itself (`test.py bench`)

`worldsys/src/bin/probe.rs` is a tiny world kernel without Linux. It asks
for every kernel call with good and wrong arguments and compares each answer
with section 7: 170 checks. It runs tiny hand-made programs in a space: a
`syscall` instruction, a touch of a missing page, a write to a read-only
page, an endless loop (TIMEUP after 10 ms), `ud2`, `hlt`, `int 0x80`, a
division by zero, CPUID. It fills the pool of page tables and maps the
address of worldhost's control pages. Then it speaks to the door and gives
its findings as the output of the command. The same file can run on our own
kernel later.

`bench` also runs the probe six times with one rule of worldhost left out
(`PILOT_WORLDHOST_BAD=pool|queue|map|slice|cpuid|putback`). Each time the
probe must name the missing rule. It does.

### 8.5 Host tests (`cd world && cargo test`)

80 tests. worldhost: the first moment (10), messages, the queue, the count of
page-table frames, the door (4), the report, the folder walk. Both together
(`worldhost/tests/two_sides.rs`): worldsys reads the seed that worldhost
wrote, also the real `seed/busybox`; both build and read the same messages;
both know the same place for the log. worldsys: the call table against
section 8.4, the Linux numbers against the header of the host, the log,
`mem.rs` (13), `files.rs` (7), the loop (16).

`worldsys::testing` makes a small world in a buffer with a fake kernel. The
test plays the program: `t.call(pid, number, args)` is one Linux call;
`t.result(pid)`, `t.waits(pid)`, `t.deliver(message)`, `t.pass(ns)`. The fake
kernel's clock moves only when the test moves it. `PILOT_LOG=1 cargo test`
shows every call.

## 9. Decisions

1. **The log is a ring in world pages 1 to 16.** It needs nothing from the
   floor, goes back with the world, and can be read from outside.
2. **worldhost unmaps everything from a forked child** and drives it through
   shared control pages. The contract's "stub page `syscall; int3`" became a
   stub with a table, so that one round trip can make many host calls.
3. **CPUID is answered by worldhost.** Without it the test of put-backs would
   be wrong on a host with AVX.
4. **A moment is the state before a kernel call.** It is what a saved world
   looks like, and it tests the hard case: everything the kernel knew is gone.
5. **The root is passed, never global.** Host tests can then run many worlds
   at once, and the borrow checker sees every access.
6. **Results are `Result<i64, Errno>` with `WAIT` and `GONE` as two more
   numbers.** A call can use `?` everywhere, and waiting is one `return`.
7. **Every waiting call runs again after any call of another thread.** Nobody
   can forget a wake-up. It costs a little time; keys can come later inside
   core.rs without changing a signature.
8. **The thread that ran last keeps the processor** until it waits or 32
   rounds are over. That is what Linux does, and the difference test showed
   that programs depend on it.
9. **`/proc` is plain nodes in the tree.** No special code in the path walk.
10. **Pid 1 stands for the world kernel.** A command of the agent has parent
    1, like a program started by init.
11. **The environment of a command is `PATH=/usr/sbin:/usr/bin:/sbin:/bin`
    and `HOME=/root`.** The Linux side of the difference test uses the same
    (`seed/fetch.py: ENV`, `hand.rs: ENVIRONMENT`).
12. **The seed folder is small:** BusyBox, its links, one user, `localhost`,
    `hosts: files`, the shell test, and four empty folders.
13. **A space that the kernel emptied is shown again whole at its first
    fault.** It uses the code that every put-back already tests. Without it
    a shaken world gets its pages back one fault at a time and hardly moves.
14. **The wire is read from page 0 at every kernel call that needs it.** So
    no copy of it can be old after a put-back. Root can write page 0; a wrong
    wire only makes the kernel answer NO.

## 10. Contract questions

The contract changed twice near the end of this step (19:12 and 19:23 UTC).
Its editor had read the `CONTRACT?` marks in the code and an earlier form of
this file. `docs/build-notes/contract-changes.md` calls the questions of that
earlier form "world-bench question 1" to "22". So the list has three parts.

### 10.1 Answered by the contract now

The code does what the contract says in each of these. Their marks are gone
from the code. In brackets: the number in the earlier form of this file.

- 8.1: where the stack lies; how a path of the seed looks, the order, `mode`
  (4, 5).
- 8.3: `/boot/world.map` in decimal, one line for each function (6). The
  other texts of `uname` (22).
- 6: a message takes 8 bytes and its length in a queue (7).
- 5.4: the top table of a space counts; only CLEAR gives table frames back (8).
- 7, WAIT: `UNTIL` only if chosen (9). I had read it the other way.
  worldhost, the fake kernel and the probe follow the contract now.
- 7: rdx is kept by a call without a second result; SEND and RECV look at
  the wire first; ENTER with a time that has come gives TIMEUP at once; the
  four result fields are written at every return (10).
- 4: the first start is a put-back for the world like any other (11).
- 11: the door sends no CALL before the PLACES that answers HELLO (12).
- 8.2: a long write into a full pipe ends with the count so far; a call that
  must act before it waits (vfork) writes that into the note (13).
- 8.5: the third set of clone flags, for `system()` and `popen()` (16);
  `socket` answers -97.
- 11: the values of DONE (17).
- 14.3: `Memory` and `Open` take the root; a function added to `Open` comes
  with a body (2).
- 15.4: control pages with a stub; no `GLIBC_TUNABLES` (19, first half).

### 10.2 Passed on to the lead by the editor

1. **Where worldhost lives** (1). 14.1 and 15.2 say `tools/worldhost`. It is
   in `world/worldhost`. worldhost uses the library `libc`, which 14.4 does
   not list.
2. **14.3 names a file `core.rs`** (3). The rule in section 7 keeps it safe.
3. **The clock of a sleeping world** (14). A world that is saved in the
   middle of a long WAIT goes on from the clock value it read when the WAIT
   began. So a sleep of 2 s that was saved after 0.5 s ends 1.5 to 2 s after
   the put-back. The time of the save is not in `WorldInfo`.
4. **`utimensat` is in no list of 8.4** (15). `touch`, `cp -p` and `tar` use
   it. Files in a world have no times. This is the listed difference.
5. **15.4: "ASK goes straight to the test servers"** (19, second half).
   Not built: ASK gets END 1. The run of T20 in worldhost needs it.
6. **T19 says "the output differs" for `bad_cow`** (20). Here the shell
   crashes with exit code 139. The check that fails is a, as asked.

### 10.3 Still open

Marked with `CONTRACT?` in the code where there is code. I took the smallest
safe reading and went on.

1. **8.2, "read `pages` again".** The page allocator and the heap of the
   world kernel were laid out for the number of pages at the first start, and
   they come back with the memory. What shall a world kernel do if a put-back
   gives another number? Here it does nothing (`core.rs`, `after_put_back`).
2. **14.3, `Tables`.** "Reached only through it": with one table of each
   kind the handle is never looked at. Shall version 1 already lead every
   access through it? Here the handles exist and are copied, no more.
3. **T19, the run with `shake_spaces`.** "Run the test once more": I run the
   shell test and the 200 forks with it (check g), not the sleep and not the
   count of pages.
4. **8.6, `/proc`** (18). I made it plain nodes of the tree, so root can
   remove them. `mem`, `fd/`, `sys/vm/overcommit_memory` and
   `pilot/missing` are not there yet.
5. **Appendix B on Linux needs `/dev/null`** in the private root (21). The
   shell opens it for every command in the background.

## 11. What is thin or missing

It passes W19 and the 18 cases. It is still a first slice.

- **Threads and futex**: missing. `clone` with CLONE_THREAD answers -38.
- **Network**: `socket` answers -97 for every family, as 8.5 says for the
  families a world kernel does not have. This one has none yet. `http.rs`
  holds only the names.
- **eventfd, epoll**: missing. **poll** and **pipes** are there.
- **Signals**: one thread per process. No second stack, no stop and
  continue, no process groups (`kill` with 0 or a negative number is thin),
  one pending signal per kind, little in `siginfo`.
- **Files**: no times, no hard links, no statx, sendfile, statfs, writev.
  `getdents64` is simple. `rename` is simple. A file number that is opened
  O_PATH is like any other. No permission checks at all (8.3 says so).
- **/proc**: `self`, `PID/{status,stat,cmdline,maps,exe,cwd}`, `meminfo`,
  `version`, `uptime`, `filesystems`, `mounts`, `cpuinfo`, `pilot/refused`.
  `stat` holds zeros for most numbers. `cwd` is not kept up after chdir.
- **exec**: every program gets the same addresses. Shared libraries work:
  I ran a C program with the host's `ld-linux` and `libc.so.6` from a scratch
  seed, once. That is not a test in the repository.
- **Memory**: no growing stack (8 MB of room instead), no `MAP_SHARED`
  between processes that was tested, no `mremap`. At fork the child's space
  starts empty and fills fault by fault.
- **The hand**: `write` and `read` work on whole files in memory; `job` with
  `stop` sends SIGKILL to one process, not to its children.
- **Calls of 8.4 that still answer -38.** I counted them from the table.
  - Of the 55 that must work, 9: `futex`, `connect`, `getsockopt`,
    `setsockopt`, `recvfrom`, `epoll_create1`, `epoll_ctl`, `epoll_pwait`,
    `eventfd2`. Two more are only half there: `clone` (no threads) and
    `socket` (always an error).
  - Of the 27 that may answer -38 at first, 11: `bind`, `capget`,
    `getgroups`, `getsockname`, `pwritev`, `recvmsg`, `sched_getaffinity`,
    `sendfile`, `sendto`, `statfs`, `statx`.
  - Of the 19 for later, 15: `accept4`, `faccessat2`, `fadvise64`, `fchown`,
    `fdatasync`, `fsync`, `getpeername`, `getpgrp`, `getrusage`, `link`,
    `listen`, `shutdown`, `socketpair`, `sysinfo`, `writev`.
- **vfork**: a parent that waits for its vfork child takes no signal until
  the child has called execve or ended. Linux lets SIGKILL through.
- **If the world kernel's heap is full** it panics, and the world is broken.
  The bytes of pipes lie in that heap (up to 64 KB each), so some hundred
  full pipes can fill the 8 MB heap of a 64 MB world. If the world has no
  page left, the process that asked is ended.
- **worldhost** takes one moment per run and plays one world.

**New in the contract since 19:12 UTC, and not built.** I read the changed
lines once. I did not build these:

| Section | What it asks | Builder |
|---|---|---|
| 8.4 | `/proc/pilot/refused` also counts refused control codes, one line `call code count`: `ioctl`, `fcntl`, `prctl`, `arch_prctl`, `madvise`, socket family and kind, socket options, `clone` flags. At most 1,000 lines, then `more` | C (`calls.rs`), with a function that A and B call |
| 8.4, 8.6 | `/proc/pilot/missing`: every path under `/proc`, `/sys` and `/dev` that was asked for and is not there, with a count | B |
| 8.4 | groups of calls are answered whole or refused whole. Today all of them are refused whole, because none is built. `CLONE_PIDFD` answers -22 (built, with a test) | C |
| 8.4 | "calls that cannot report an error come first": I did not check what follows for the code | C |
| 8.5 | when no page is free: end the process that holds the most pages with signal 9, write a line to `/var/pilot/oom`, keep a few pages back; a file write answers -28. Today the process that asked is ended | A, B |
| 8.5, 8.6 | `/proc/sys/vm/overcommit_memory` reads `1`; `/proc/PID/mem` and `fd/` | B |
| 8.5 | the signal frame, point by point (flag word 6, where the frame lies, rax 0, direction flag). Handlers work in the tests; I did not compare each point with the new text | C |
| 8.5 | the start values: `AT_EXECFN` and `AT_PLATFORM` are there; I did not check the list of left-out values against the new text | A |
| 8.2 | `pages` and `name` of `WorldInfo` after a put-back (10.3, question 1) | C |
| 14.3 | every access through `Tables` (10.3, question 2) | C, B |
| T11 | in step 4: no random value twice after going back. `getrandom`, `/dev/urandom` and `AT_RANDOM` call RANDOM each time, and keep nothing. There is no test and no broken build `bad_random_pool` | C |
| T20 | `npm install` in worldhost with `--shake-spaces` | later; see 5.5 for the cost |

## 12. What was not tested

In git, `docs/first-version.md` shows as changed. That is the change of the
editor step. I did not edit it, nor any file outside `world/`, `seed/` and
this notes file.

- Nothing ran on our own kernel or in QEMU.
- After the contract change I did not run `seed/fetch.py` again, nor the
  second build for "the same file", nor the hand checks with 8 MB and 1 GB.
  The seed and the first-moment code did not change after them.
- Node and npm were not tried.
- The image tool does not exist; `first.rs` was used only by worldhost.
- Check d and check f have no broken variant.
- The put-back tests use the shell test and a sleep. No test puts a world
  back twice, or back to a moment and then on for a long time.
- A world kernel that runs for hours: nothing ran longer than a minute.
- Worlds other than 64 MB: 8 MB and 1 GB ran one command each, by hand.
- `fetch.py` without `dpkg-deb`, and the fall-back without `unshare`: written,
  not run.
- A host without CPUID faulting, or where worldhost is not root: not tried.
- In a space: `sysenter`, a far jump to 32-bit code, `rdfsbase`, `xgetbv`.
- Three builders that test at the same time. Checks b and e measure time, and
  the door waits 5 s for HELLO. On a very busy machine they can fail for that
  reason alone. If one fails, run it again alone before you look for a fault.
- The claim "the same source gives the same file" was tried in two cargo
  folders of this machine.

## 13. Speed

On this machine (shared, no hardware help for nested stops): 28 to 50
microseconds for a kernel call, 58 to 100 for an ENTER that comes back with
SYSCALL. The contract (15.4) names about 28 microseconds for an ENTER, from
an earlier trial. I did not reach that. The shell test takes 1.1 to 1.3 s and makes about 10,000 kernel
calls. A Linux call costs one ENTER; the loop looks at the wire and the clock
only in every 32nd round.

Ideas, none built: skip `PTRACE_SETFPREGS` when the vector registers did
not change; map all pages of the parent into the child at fork in one MAP;
wake only the calls that wait for the thing that changed.

## 14. Working at the same time

- Cargo folder: `export CARGO_TARGET_DIR=$PWD/target/world-NAME`.
- Build into your own folder and test that: `python3 world/build.py --out
  out/world-NAME`, then `python3 world/test.py --out out/world-NAME W19`.
  `--broken` writes to `out/world-NAME-bad_cow`.
- `test.py` keeps its files in `out/world/tmp/test-XXXX` and removes them.
  Every run makes a folder of its own there, also with `--out`, so runs of
  different builders do not meet. `--keep` leaves them; `-v` prints what
  worldhost prints.
- `seed/busybox` is read only by the tests. Do not run `fetch.py` while
  others test.
- Add cases to `world/tests/diff/` with new file names. Add lines to
  `known-differences.txt` at the end.
- Before you say something passes: `cargo fmt --all`, `cargo clippy
  --workspace --all-targets`, `cargo test`, `test.py all`, `test.py --broken
  W19`.
