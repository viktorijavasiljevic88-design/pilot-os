# Build notes: kernel

Step "kernel" of the workflow "first light": the boot program, the first
slice of the kernel, the build tool, the kernel's own test programs and
tests. Written on 24 December 2026 against `docs/first-version.md` as it was
from 17:12 to 18:50 UTC (SHA-256 `f2b39f8b...`). It did not change while I worked.

## 0. Read this first

1. **It works.** `python3 tools/build.py first-light` builds an image that
   starts in QEMU with the command of section 15.3. After 1 to 2 s the kernel
   is up, with SMEP, SMAP and UMIP on. It runs the real screen program and
   the stand-in port in ring 3. G opens the gate, F12 closes it inside the
   keyboard interrupt. The harness's test T00 passed on the final tree (7
   checks, 11 s), and its broken build `bad_strip` failed at check 2.
2. **One rule of the contract cannot work as written.** Section 4, step 3:
   the IOMMU must cover all devices "(flag bit 0)". QEMU 8.2.2 does not set
   that flag. It names every device in a list instead. With the rule as
   written, Pilot OS refuses to start in the very emulator of section 15.3.
   My reading is in question 1 below. Please fix the contract.
3. **No call 57.** The contract has `LOOK` with 3 for the gate. The kernel has
   that, for the screen and the door.
4. **One source file is in two crates.** `boot/src/elf.rs` (the reader of
   program files) is also compiled into the kernel, by a `#[path]` line in
   `kernel/src/main.rs`. A tool that counts lines must count its 74 lines
   for the kernel too.
5. **`/dev/null` is still a plain file on this machine** (see the foundation
   notes). `tools/build.py` still empties it before each cargo run.
6. Section 1 is what the other builders of this workflow were promised. I
   wrote it before the code. The harness uses these texts.

## 1. What the other builders can count on

### 1.1 Lines on COM1

The kernel writes plain lines that end with `\n`. Before the kernel's first
line the firmware and the boot program write their own text, with screen
control codes in it. Look for the lines below, not for a line number.

| Line | When |
|---|---|
| `Pilot OS kernel. Broken builds: none` | the kernel's first line (15.8). After the colon: `none`, or the names of the active `bad_` features, separated by one space |
| `no UMIP` | only if the processor has no UMIP |
| `start N` | N = how often this PC has started (`BootInfo.starts`), decimal |
| `floor_sum HEX` | 64 hex digits |
| `not in this build: ...` | named the parts of the kernel that this slice did not have. Gone since the devices are built: [devices.md](devices.md) |
| `MEM name phys len` | one for each piece of memory. `phys` and `len` are hex with `0x` in front. Names: `kernel`, `wire0` to `wire12`, and the program names below |
| `no program NAME in this build` | one for each of the nine programs whose file is empty |
| `kernel ready, N MB of memory left` | the last line before the first program runs |
| `NAME: text` | a program called SAY |
| `RESET NAME: exception V at RIP, error E, address A` | the kernel restarted a program after its exception. All numbers but V are hex |
| `THE PC STOPS: reason` | the kernel stopped the PC (7.1). For a program: `exception V at RIP, error E, address A in NAME` |
| `unexpected interrupt V` | an interrupt that nothing was set up to send; at most three times |

Program names, by number: `screen`, `history`, `door`, `sender 0`, `sender 1`,
`sender 2`, `sender 3`, `net`, `port`.

SAY writes a byte that is not printable ASCII (below 0x20 or above 0x7E) as
`\x` and two hex digits, so no program can fake a line of another program.

Before the kernel, the boot program writes lines that start with `boot:` (its
`BootInfo`, without the key), or one line that says why Pilot OS does not start.

### 1.2 What a floor program finds at its start

Exactly what `rt` expects (foundation notes, 3.4): rip = entry of the file,
rsp = `0x2000_0000`, rflags = `0x202`, every other register 0, the
floating-point registers as on Linux (control word `0x37F`, MXCSR `0x1F80`),
`StartInfo` read-only at `0x2FFF_0000`, heap and stack mapped as in section
5.2 with the sizes of the table in section 3.

`StartInfo` for the screen: `fb` = `0x5000_0000` (where the framebuffer is
mapped in the program, readable and writable), `fb_width` 1024, `fb_height`
768, `fb_stride` = points per line as UEFI reports it, `fb_format` 0 or 1
(`abi::FB_RGB`, `abi::FB_BGR`). A point is 4 bytes. `key` is the machine key
for the screen and the senders and zero for all others. `starts`,
`floor_sum` and `world_pages` are set for all. The device and world fields
are 0 in this slice.

### 1.3 The calls of this slice

SEND, RECV, WAIT, TIME, RANDOM, RESET (door only), LOOK with 3 (the gate;
screen and door), GO and KEY (screen), SAY. Every other number answers `NO`.

- **WAIT(mask, until)** returns `(true bits) & mask`. The bit `UNTIL` counts
  as true when `until` is not all ones and the time has come. The wait always
  ends when the time has come, whether `UNTIL` is in the mask or not. So
  `wait(0, t)` sleeps until `t` and returns 0, and `wait(UNTIL, t)` returns
  `UNTIL`.
- **KEYS** is raised for the screen at every keyboard code. **GATE** is raised
  for the screen (and the door) when the gate opens and at every F12.
- **KEY** gives one keyboard code (set 1, as it comes from the keyboard) in
  rax and the value of `stops` at that moment in rdx; `EMPTY` if there is none.
- **GO(stops)** opens the gate if `stops` is still the number of F12 presses.
  Otherwise `STATE`.
- **LOOK(3, ptr)** writes a `WorldLook`: `state` 1 = open, 0 = closed;
  `vector` = `stops`; the other fields 0.
- **TIME**: rax = nanoseconds since the kernel started its clock, rdx = add
  this to get nanoseconds since 1970.

### 1.4 Who runs

As in 7.2. The screen runs first whenever it is not waiting. Port runs only
while the gate is open. The gate is closed at the start.

## 2. What is here

| File or folder | What it is |
|---|---|
| `boot/src/start.rs` | the seven steps of the boot program, in the order of section 4 |
| `boot/src/acpi.rs` | the IOMMU rule and the keyboard pin, from the tables DMAR and MADT |
| `boot/src/elf.rs` | the reader of the kernel file and the program files (also part of the kernel) |
| `boot/src/ram.rs` | the list of free memory for `BootInfo.ram` |
| `boot/src/tables.rs` | the kernel half of the page tables, and the temporary 1:1 map |
| `kernel/src/main.rs` | the start of the kernel, in the order of section 4. Its first comment lists the other files |
| `kernel/src/trap.rs` | every way into the kernel: interrupts, exceptions, `syscall` |
| `kernel/src/kernel.rs` | the kernel's state, RESET, "the PC stops", and the one way back to ring 3 |
| `kernel/src/calls.rs` | the calls |
| `kernel/src/sched.rs` | who runs (7.2), a pure rule |
| `kernel/src/program.rs` | floor programs and their memory (5.2) |
| `kernel/src/wire.rs` | wires, queues, the gate, the keys (6) |
| `kernel/src/mem.rs` | free memory, page tables, checked access to program memory |
| `kernel/src/cpu.rs`, `chips.rs`, `console.rs`, `time.rs` | processor, interrupt controllers and timer, COM1, the date |
| `kernel/testprogs/` | ten small ring-3 programs that use `rt`: a workspace of its own |
| `kernel/devtests/` | twelve test scripts that start QEMU; `all.py`, which runs them; `pc.py`, which they share |
| `tools/build.py` | taken over from the foundation step. New: the command `devtest`; `check` also builds the test programs |

Own lines (not blank, not comment, not test): boot 675 of 700. Kernel 1,746,
and 74 more for the shared `elf.rs`, of 4,300. The limit of the boot program
is nearly used up.

The test programs, each in a place of `BootInfo.programs`:

| Program | What it does |
|---|---|
| `hello` | says a line, then waits with WAIT and TIME and says the seconds. In the place of the screen it plays the owner's hands: G calls GO, D calls GO one second late, S works 500 ms without a WAIT |
| `ticker` | says `tick N` about every 100 ms |
| `hog` | never waits; later it makes no kernel call at all |
| `crash` | leaves marks in its memory and registers, then faults. At its start it looks for the marks |
| `calls` | every call with wrong pointers, lengths and numbers; 196 checks |
| `echo` | sends every message back; the partner of `calls` |
| `priv` | 40 attempts at privileged instructions and ports, one in each life |
| `kaddr` | 23 attempts to read, write or run memory that is not its own |
| `referee` | counts the lives of `priv` and `kaddr`, and checks that RESET empties the wire |
| `com` | uses COM3 and COM4 with interrupts (a question of 17.2; until 27 December COM2 and COM3) |

## 3. Commands and results

All of these were run on the final tree, on 24 December 2026, with
`CARGO_TARGET_DIR=target/fl-kernel`. Without that setting I ran only
`python3 tools/build.py first-light`: it gave the same `floor_sum`.

| Command | Result |
|---|---|
| `cargo test -p boot -p kernel` | 24 and 18 tests passed |
| `cargo fmt --all -- --check`; clippy for host, bare and UEFI targets, and for the test programs | clean |
| `python3 tools/build.py selftest` and `check` | passed |
| `python3 tools/build.py first-light` | wrote `out/first-light/disk.img` and `vars.fd` |
| `python3 bench/run.py T00 --image out/first-light` | passed: 7 checks, 11 s (the harness is another agent's work) |
| `python3 bench/run.py --broken` | `bad_strip` caught at check 2 |
| `python3 kernel/devtests/all.py` | 12 tests passed, 185 checks, 3 minutes |
| `python3 kernel/devtests/all.py --broken` | 7 broken builds, each caught at its named check, 1 minute |

The tests of `kernel/devtests`. Each builds its image with
`tools/build.py devtest`, starts QEMU itself with the command of 15.3, and
stops it by process id. Run folders are under `out/devtests/`.

| Test | What it shows |
|---|---|
| `hello.py` | first lines; `floor_sum`; MEM lines lead to the memory; CR0, CR4 and EFER are exactly as section 4 lists them; bus mastering is off; `PilotStarts` and `PilotKey` are saved with the right attributes; the second start says `start 2` and keeps the key; `no UMIP` on a processor without it |
| `nine.py` | all nine programs get the memory of section 3 and run; the key goes to the screen and the senders only; programs 3 to 8 start only after G |
| `boot_refuses.py` | the messages of section 4: without an IOMMU; without SMEP, SMAP or RDRAND |
| `gate.py` | no tick before G; ticks after G; F12 closes the gate within 1 s; a GO that comes after F12 answers STATE; the ticker goes on where it stood; each program keeps its own floating-point registers |
| `sched.py` (the rule about turns is a new one since 27 December 2026: [step-2.md](step-2.md), section 2) | a program that never waits cannot delay the screen; the screen takes turns after 10 ms without a WAIT; the timer takes the processor away from a program that makes no kernel call; F12 stops it; behind the gate it gets no processor time |
| `calls.py` | 196 checks inside the program `calls`: BAD, NO, FULL, EMPTY, BIG, "then nothing has happened", registers are kept |
| `attacks.py` | 62 attempts in ring 3; each ends in the exception it must, and RESET; RESET raises `fresh` and empties the wire |
| `stress.py` | 20 s of G, F12 and late GO at random moments while a program is restarted again and again. It prints its seed |
| `stop.py` | an exception in program 0 stops the PC: reason on COM1, red bar over the strip (read from a screenshot), processor halted |
| `reset.py` | a faulting gated program is restarted again and again; data, heap, stack and floating-point registers are wiped each time |
| `idle.py` | a waiting PC: QEMU used 0.02 s of processor time in 10 s |
| `com.py` | COM3 and COM4 raise interrupts; a line of 60,000 bytes arrives whole on each |

**Every protection has a test that fails without it**, as far as that is
possible now. Two kinds of proof:

- The `bad_` features of section 15.8 that concern this slice. `all.py --broken` runs them:

  | Feature | Where | Caught by | At the check |
  |---|---|---|---|
  | `bad_nofence_ok` | boot | `boot_refuses` | "without an IOMMU: the boot program refuses" |
  | `bad_stop_forget` | kernel | `gate` | "no tick before G" |
  | `bad_stop_net` | kernel | `gate` | "no tick before G" |
  | `bad_late_go` | kernel | `gate` | "a late GO does not open the gate" |
  | `bad_copy` | kernel | `calls` | "the PC did not stop" |
  | `bad_compat` | kernel | `attacks` | "priv: every attempt ends as it must" |
  | `bad_tick` | kernel | `idle` | "a waiting PC uses little processor time" |

  `cargo test -p kernel --features bad_stop_net` (and `bad_stop_forget`,
  `bad_late_go`) also fails, with 3, 1 and 1 tests.
- 39 single changes to the source of kernel and boot program, one at a time,
  in a copy of the repository (never in the repository itself): a check
  removed, a right widened. Examples: the heap can run code; code can be
  written; `int N` works from ring 3; UMIP off; every port open to port;
  RESET does not wipe; floating-point registers not swapped; SAY writes bytes
  as they are; the timer never takes the processor away. 38 made a test
  fail. For 2 of them I first had to make the tests better: at first no test
  saw that RESET did not empty the wires, or that the timer never rang while
  a program ran. **1 was not noticed and cannot be:** the check "the page is
  open to ring 3" in `mem.rs` is never the only thing that refuses a pointer,
  because no page of the lower half is closed to ring 3. It stays as a
  second lock. The changes were made before the tests `nine` and `stress`
  existed, and were not run again after the last edits to the test programs.

## 4. How it works, for the next builder

- **One stack, no sleeping.** Every interrupt, exception and `syscall` ends
  in `trap::entered` with the same picture of the registers. If a program was
  running, its registers go into its `Program`. The kernel then works with
  interrupts off, throws its stack away (`trap::leave`) and goes to
  `kernel::run`. Nothing of value is ever left on a kernel stack.
- **`kernel::run` is the one way back to ring 3.** It asks `Sched::pick`
  (7.2) every time, sets the one-shot timer to the end of the turn or the
  next WAIT time, and enters ring 3 with `iretq`. If nobody may run it does
  `sti; hlt` with the timer set to the next wanted time, or off.
- **WAIT** that must sleep moves rip back by 2 bytes onto the `syscall`
  instruction and marks the program Waiting. `run` makes it Ready when a
  chosen bit is true or the time has come, and the call runs again.
- **Pointers of programs** go through `mem::check`: it walks the program's
  page tables, wants every page present, open to ring 3 (and writable for
  results), in the lower half, and in RAM. The kernel then uses the direct
  map. It never touches a ring-3 address. Screen memory and device registers
  carry a mark (`NOT_RAM`), because they are not in the direct map.
- **A program's memory is one piece**: file, heap, stack, `StartInfo` page,
  in this order. One `MEM` line. RESET wipes the piece and loads the file again.
- **The kernel half** is copied into every program's top table when the
  program is built. The boot program has made all top entries of the kernel
  half, so later mappings (`mem::map_device`) show up in every address space
  by themselves. Keep it so: never add a new top entry after the start.
- The stacks of 5.1 from `0xFFFF_FFFF_C000_0000`: an empty page, the kernel
  stack (8 pages, top at `+0x9000`), then four times an empty page and 4
  pages: #DB, NMI, #DF, #MC (tops at `+0xE000`, `+0x13000`, `+0x18000`,
  `+0x1D000`). `boot/src/tables.rs` maps them, `kernel/src/cpu.rs` uses them.

**Room for the later workflows:**

- Worlds: `Who::World` exists and wires 3 and 4 are made. `Sched::pick` takes
  a list of any length; worlds can follow the nine programs.
  `checks::may_run` is not called yet. The calls 16 to 19 and 32 to 35 answer
  `NO`. `WorldRegs.fs_base` and `gs_base` are not loaded for programs (they
  are always 0); a world needs them loaded.
- LOOK at a world or at the card answers `NO`, on purpose not `Empty`.
- Devices: `StartInfo.dma`, `dev_*` and `world_base` are 0. The IOMMU address
  is in `BootInfo.iommu` and nothing uses it. Vectors 0x24, 0x30 and 0x31
  are not set up.
- `BootInfo.world_pages` is `[0, 0]`: the image tool will set it.

## 5. Contract questions

Each is a place where the contract is silent, unclear or cannot work. I took
the smallest safe reading. The spot in the code has a comment that starts
with `CONTRACT?`.

1. **The IOMMU rule (section 4, step 3) cannot work as written.** "exactly one
   IOMMU that covers all devices (flag bit 0)". In QEMU 8.2.2 the DMAR table
   has one IOMMU with flag bit 0 **not** set, and a list of every device of
   bus 0. (Section 17.1 says the IOMMU was checked; the trial looked for the
   table and its address, not for the flag.) Reading: exactly one IOMMU, and
   it covers all devices if the flag is set **or** if every device that is
   really there on PCI bus 0 is in its list. The boot program reads bus 0
   itself to compare. A device behind a bridge counts as covered with the
   bridge: the kernel leaves bus mastering off for every bridge. Tests:
   `cargo test -p boot` (one IOMMU with the flag; one with a full list; a
   device left out; two IOMMUs; none), and `boot_refuses.py` in QEMU.
2. **WAIT and `UNTIL`.** "the chosen bits that are true", and 8.2 gives a time
   without choosing `UNTIL`. Reading in 1.3 above.
3. **Who gets `GATE`?** Reading: the screen and the door.
4. **SAY**: the names of the four senders (`sender 0` to `sender 3`); what
   happens to bytes that are not printable (written as `\xNN`, as on the
   screen); a length of 0 is allowed and gives an empty line.
5. **RECV and a huge `cap`.** Checking all of `cap` could take for ever.
   Reading: the first `min(cap, 65,536)` bytes are checked. The order of the
   errors is NO, BAD, EMPTY, BIG; for SEND it is NO, BAD, FULL.
6. **LOOK** in this slice: 0, 1 and 2 answer NO, a number above 3 answers BAD.
7. **RESET** of a program that is frozen or not in the image: nothing
   happens, the call answers 0. A program outside 3 to 8 answers NO.
8. **`MEM name phys len`**: how the numbers are written is not said. Reading:
   hex with `0x`. One line for each program; one line `wireN` for both
   directions of a wire.
9. **The jump to the kernel.** "with `BootInfo` in rdi" and nothing more.
   Reading: the first comment of `boot/src/main.rs`. rdi is the address in
   the direct map.
10. **Who fills the second row of 5.1** (device registers and framebuffer)?
    Step 7 gives the whole kernel half to the boot program. But only the
    kernel finds the MSI-X tables. Reading: the boot program makes the empty
    table, the kernel maps what it needs.
11. **Boot program: cases without words in the contract.** My messages: no
    1024 x 768 mode; no I/O APIC; the firmware uses five-level page tables;
    a saved value (`PilotStarts`, `PilotKey`) has another length or other
    attributes than Pilot OS gives it; a value cannot be saved; the
    processor gives no random numbers; too little memory; the boot program
    lies above 4 GB. Each says why and stops.
12. **The structures of section 6** are not followed field by field:
    `Queue.wanted` is not needed; `Program` has `memory` in place of `file`,
    `entry` and `writable`, and no `ports` (they follow from the number);
    `Wire.ends` is a fixed table. `Gate.closed_at` is set and nobody reads it yet.
13. **`Keys` is full** (64 codes wait): the new code is dropped. F12 has
    closed the gate before that.
14. **"#DB and NMI return at once"** (7.1) is said for ring 0. An NMI while a
    program runs is not that program's fault: the kernel goes on as after a
    timer interrupt. #MC always stops the PC.
15. **"at most 10 ms without a WAIT"** (7.2): the time is counted over all
    turns since the program's last WAIT. A WAIT that returns at once also
    starts a new 10 ms. A trusted program that takes turns is not held by the gate.
16. **`bad_stop_net`** "lets senders and net run". Mine lets port run too: it
    removes the gate for all six gated programs.
17. **`bad_compat` and Intel processors.** T04 expects "the PC stops with an
    exception in ring 0". That happens when 32-bit code runs `syscall`. An
    Intel processor refuses `syscall` in 32-bit code, so there the broken
    build would not be caught that way. QEMU's processor behaves like AMD here.
18. **The clock** (kernel step 3): the kernel takes the processor's counter
    (TSC) as its clock and measures it and the local timer against timer 2.
    It trusts that the counter runs evenly. The date: the year is taken as 20xx.
19. **Two places where QEMU 8.2.2 answers with another exception than a real
    processor**: `iretq` to ring 0 from a program (14 for 13) and reading an
    address between the two halves (14 for 13). The tests accept both.

## 6. The questions of section 17.2 that were mine

- **Does the kernel run with SMAP on?** Yes. CR4 is `0x300E60` while programs
  run (read from QEMU in `hello.py`). The kernel never needs `stac`: it
  reaches program memory only through the direct map. A program that sets
  the AC flag changes nothing (`priv`, attempt 38).
- **Do COM3 and COM4 raise interrupts, although COM3 shares line 4 with
  COM1?** Yes, both, through I/O APIC pins 4 and 3, set as edge-triggered.
  (First asked and tested for COM2 and COM3. Since 27 December the agents are
  on COM3 and COM4, because the firmware uses COM2: section 12 of the contract.)
  The kernel keeps COM1's own interrupt off. **Do lines of 60,000 bytes
  arrive whole?** Yes, on both ports, and they came back whole. It took
  about 3 s for each and almost one interrupt for every byte. Two things for
  the builder of the real port: a program must take all bytes that are there
  at each interrupt, because the port asks only once; and it must wait for
  the port before it sends a byte, or QEMU drops bytes. QEMU holds bytes back
  while the program does not read, also while the gate is closed.

## 7. What was not tested, and known limits

- Only QEMU 8.2.2 without hardware help, on this machine. Never a real PC.
- The refusals for NX, FXSAVE and SSE2: QEMU cannot take them away from a
  64-bit processor. The code path is the same as for SMEP, SMAP and RDRAND.
- Two IOMMUs, an IOMMU that leaves a device out, another keyboard pin, a
  clock that counts 12 hours or in binary: tested on an ordinary computer
  with made-up tables, not in QEMU.
- More than 64 pieces of free memory, more than 4 GB of RAM, five-level page
  tables, a processor without an even counter: not tried.
- How long F12 takes: not measured. The kernel is never busy longer than one
  RESET (it wipes up to 16 MB with interrupts off).
- NMI and machine check: nothing sent one.
- The wires were used with test programs in the places of screen, door and
  port (wires 0, 1 and 2). Wires 3 to 12 exist and nothing has used them.
- `PilotKey` is hidden from everything after the start by the firmware
  (attributes 3, checked in `vars.fd`). I did not try to read it from a
  running system.
- The red bar is drawn by the kernel without text. The reason is on COM1 only.
- The boot program's refusals show on the screen in the firmware's own
  letters (I looked at one screenshot). The harness cannot read those
  letters; it must read COM1.

## 8. Things outside my files

- **`.gitignore`**: please add `kernel/testprogs/target/`. Cargo makes that
  folder if someone runs cargo inside `kernel/testprogs` by hand.
  `tools/build.py` never does.
- **Keep `kernel/testprogs/Cargo.lock`** in the repository.
- **`crates/abi`, `checks`, `rt`, `seal`**: nothing was wrong and I changed
  nothing. `rt` ran for the first time: start code, heap, calls and panic work.
- **`floor/screen`**: its body text says what is not built. It is right for
  this slice.
- Screenshots for the owner: `out/shots/T00-*.png` (the harness),
  `out/shots/kernel-the-pc-stops.png` and
  `out/shots/kernel-refuses-without-iommu.png` (mine). `out/` is not in the repository.
