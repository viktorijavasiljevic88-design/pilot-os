# Pilot OS: build plan for the first version

This file is the contract for the coding agents who build version 1. [design.md](design.md) explains the why in simple words. [research.md](research.md) holds the facts.

- If code and this file disagree, change this file first, in one edit, then the code.
- "Checked" means it was tried in this container before writing (section 17). Everything else is a plan.
- Numbers are little-endian. Times are nanoseconds. A page and a disk block are both 4,096 bytes.

| Word | Meaning |
|---|---|
| world | the computer the agent gets as root |
| world kernel | the ordinary program inside a world that answers Linux calls; it belongs to root |
| floor | everything below the worlds: our kernel and nine small programs |
| moment | one saved state of one world: all its memory and its registers |
| record | the list of everything that happened; only ever grows |
| place | one address outside, with its rules |
| wire | a message queue between two fixed programs |
| step | one `run`, `job`, `read` or `write` of the agent |
| strip | the top two rows of the screen |

Contents: 1 What version 1 is, 2 Rules, 3 Shape and trust, 4 Start, 5 Memory layout, 6 Kernel objects, 7 Kernel calls, 8 The world, 9 Disk, 10 The door, 11 Messages, 12 Agent protocol, 13 Screen, keys, sender, network, 14 Modules, 15 Build and test setup, 16 Acceptance tests, 17 What was checked, 18 Limits and room left, Appendix.

## 1. What version 1 is

**The promise it must show.** Root inside a world can do anything to that world. Root cannot change the record, learn a key, block the stop key, or get anything past the door. The whole world can go back to any kept moment, running programs included.

**In version 1**

- Starts by UEFI in QEMU on one processor. Needs an Intel IOMMU and refuses to start without one.
- Two worlds, saved and put back with memory and registers.
- A door with places: closed, hold or free; forms with amounts; one total for all worlds; no send twice by accident.
- One text screen for the owner, with the strip, cards, and four views.
- One MCP connection per world for an agent, over a serial port. A scripted agent for the tests.
- A BusyBox shell with its usual tools (build step 4), then Node and npm, unchanged (build step 5).

**Not in version 1:** real PCs, USB, an installer, NVMe, several processors, a Linux guest, phone approval, an AI model inside a world, disk encryption (keys are sealed), trial copies of a world, signed start, AVX, protections against processors that leak data from one program to another (Spectre and its kin), TLS 1.2, changing places on the screen (they come from the image file), a record that can grow.

**npm.** The owner of the project asked whether tools like npm will work. The answer is yes, so npm shapes every layer from the first day: programs that start programs, shared libraries, threads, memory that is writable and runnable at once, worlds of 1 GB and more. The last build step, 5, is npm. If steps 1 to 4 pass and step 5 does not yet, show the result as a test build, say so, and work on nothing else until it passes.

**Done** means: every test in section 16 passes on the normal build and fails on its broken builds. **Public** means what [next/road.md](next/road.md), stage 2, says. Among other things: git, Python, a small C build and a real agent inside a world also work, on a named computer with hardware virtualization. Make no public release before that.

## 2. Rules for builders

1. Rust 1.97.0 stable, no nightly features. Kernel, floor and world kernel: target `x86_64-unknown-none`. Boot program: `x86_64-unknown-uefi`.
2. Write everything so that it can be released as MIT or Apache-2.0. The owner has not added a licence file yet; that is the owner's decision, not yours. No GPL code in the kernel or the floor, and no translating of GPL code.
3. Do not open or copy source code from fingersnail/AgentOS or FrankenOS. Their licences exclude Anthropic.
4. lumen-os and vibeOS (MIT), TGOSKits (Apache-2.0) and Asterinas (MPL-2.0) may be studied. **Version 1 reuses no code from them.** The 13 Linux-layer libraries of lumen-os have about 52,800 lines and are made for kernels with many processors. Our world kernel is one thread and needs 55 calls to start with. Anyone who wants to reuse a file names the file and its licence here first.
5. BusyBox (GPL-2.0), the C library (LGPL-2.1), libgcc (GPL-3.0 with the GCC runtime exception), Node and npm run unchanged inside a world, as separate files. Ship their licence texts, and the source of BusyBox, the C library and libgcc, next to the image. `seed/LICENCES` names every seed file and its licence.
6. Use only the libraries in section 14.4.
7. No real keys, accounts or AI models in tests.
8. Test tools stop only the processes they started, by process id, never by name.
9. The person who writes a protection does not write its attack. The attack kit and the disk checker are written by other agents who see only this file.

## 3. Shape and trust

```
 AI model --MCP--> port --+                    +--> history --> disk
                          |                    |
 world 0 (root) ----------+------> door <------+
 world 1 (root) ----------+                    |
                                               +--> screen <-- keyboard
                 sender 0..3 <-- door
                      |
                      +--> net --> network card          (net sees only encrypted bytes)
 ------------------------------- kernel, ring 0 --------------------------------
 ------------------ processor, memory, IOMMU (fence for devices) ----------------
```

**Privilege levels**

| Level | Who runs there |
|---|---|
| Ring 0 | our kernel, nothing else, ever |
| Ring 3 | every floor program, every world kernel, every Linux program |
| Devices | behind the IOMMU; a device reaches only the memory pool of its own driver |

Root inside a world owns ring-3 memory only. That is why it can own its whole Linux-like kernel and still not reach the floor.

**The nine floor programs.** They are fixed when the image is built. Nothing can start another one.

| No | Program | Trusted | Job | Heap | Stack | Device pool |
|---|---|---|---|---|---|---|
| 0 | screen | yes | strip, cards, typing of keys; owns screen and keyboard | 4 MB | 64 KB | |
| 1 | history | yes | owns the disk; saves worlds, puts them back, keeps the record | 64 MB | 256 KB | 4 MB |
| 2 | door | yes | rules, totals, what leaves; never holds a key | 32 MB | 256 KB | |
| 3 to 6 | sender | with keys | one encrypted exchange at a time; wiped before each | 8 MB | 256 KB | |
| 7 | net | no | network card, TCP/IP, names to addresses | 16 MB | 256 KB | 4 MB |
| 8 | port | no | MCP text on the serial ports | 8 MB | 256 KB | |

**What must be right for each promise.** Count and publish the lines per row.

| Promise | You must trust |
|---|---|
| The stop key works | kernel |
| Root cannot get below | kernel, door (it reads what worlds send), processor, IOMMU, PC firmware |
| Everything inside can be taken back | kernel, history |
| Nothing leaves without rule and record | kernel, history, door, screen, sender |
| Keys stay hidden | kernel, screen, sender |
| No trust needed | net, port, the worlds |

## 4. Start

**Boot program** (`\EFI\BOOT\BOOTX64.EFI`, one file with the kernel and the programs inside). In this order:

1. Check the processor: NX, FXSAVE, SSE2, SMEP, SMAP, RDRAND. If one is missing, print `Pilot OS cannot run on this PC: NAME is missing.` and stop. UMIP is used where it exists. Many processors from before 2019 lack it; there a program can read where some kernel tables lie, nothing more. COM1 then says `no UMIP`. If five-level page tables are on at hand-over (CR4, bit 12), print `Pilot OS cannot run on this PC: five-level page tables are on.` and stop.
2. Set the 1024 x 768 screen mode with 32-bit colour. If there is none, print `This PC has no 1024 x 768 screen mode with 32-bit colour. Pilot OS does not start without it.` and stop.
3. Read ACPI. `DMAR` must list exactly one IOMMU that covers all devices: flag bit 0 is set, or its list names every device that is there on PCI bus 0 (QEMU 8.2.2 does the second). Otherwise print `This PC has no usable IOMMU. Pilot OS does not start without it.` and stop. From `MADT` take the I/O APIC address and the pin of keyboard interrupt 1. If there is no I/O APIC, print `This PC has no I/O APIC. Pilot OS does not start without it.` and stop.
4. UEFI variables, vendor `6b1f0f5e-7c1d-4b61-9c55-70696c6f7431`, attributes `NON_VOLATILE | BOOTSERVICE_ACCESS` only, so nothing can read them after the start: `PilotKey`, 32 bytes from RDRAND, made once; `PilotStarts`, a u64, plus 1 at every start. A value that is there with another length or other attributes was not written by Pilot OS: print `The saved value NAME of this PC is not as Pilot OS wrote it. Pilot OS does not start.` and stop.
5. Load the kernel. `floor_sum` = SHA-256 over the kernel file and the six program files in `BootInfo` order.
6. Leave boot services. Only `EfiConventionalMemory` above 1 MB goes into `ram`.
7. Build the kernel half of the page tables (5.1) plus a temporary 1:1 map of the first 4 GB. Load CR3 and jump to the kernel with `BootInfo` in rdi.

Any other fault before the jump ends the same way: one line that says why, then stop. Examples: a value cannot be saved, the processor gives no random number, memory is too short. The boot program prints through the firmware as long as that is there, then on COM1. In the test set-up the firmware's text arrives on COM1 too. Tests read it there, because the harness cannot read the firmware's letters on the screen.

**Kernel**, in this order:

1. Own GDT, TSS, IDT and stacks. Remove the 1:1 map.
2. CR0: PE, MP, ET, NE, WP, PG on; EM, TS off. CR4: PAE, MCE, OSFXSR, OSXMMEXCPT, SMEP, SMAP on, and UMIP if there; OSXSAVE, FSGSBASE, PCIDE, PCE, PGE off. EFER: SCE, LME, NXE.
3. Move the old interrupt controller to vectors 0x20 to 0x2F and mask it fully. Local APIC on, task priority 0x10. Measure the clock against timer 2 for 10 ms: the clock is the processor's counter (TSC), and the local timer is measured the same way. Read the PC clock for the date; its two-digit year means 20xx.
4. PCI bus 0 by ports 0xCF8 and 0xCFC: switch off bus mastering for every device. Find exactly one disk (1AF4:1042) and one network card (1AF4:1041), or stop with a message. Only bus 0 counts. The card must be there, and gets its fence, also in an image without net.
5. If the IOMMU does not offer three-level tables (its capability register says so), or is of version 6 or later, which takes no commands by registers, print that and stop. IOMMU on with empty tables: now every device is refused. Then add the two pools (5.5) and give bus mastering to these two devices only. A device that does not offer `ACCESS_PLATFORM` (virtio feature bit 33) goes around the IOMMU: say `NAME ignores the IOMMU.` and stop. Stop also if what a device says about itself cannot be true, or if its registers lie over memory, over the IOMMU or over another device: say `NAME cannot be used: reason`.
6. Make wires, programs and worlds. All worlds are `Empty` and their memory is zero. The gate is closed. Print one `MEM name phys len` line on COM1 for each piece of memory (the tests need it). Start the scheduler.

**The kernel's lines on COM1** are plain text, and each ends with `\n`. The first one is `Pilot OS kernel. Broken builds: none`. In a broken build the names of the active features stand in place of `none`, with one space between them (15.8). Then come `no UMIP` if that is so, `start N` with `starts` in decimal, `floor_sum` and its 64 hex digits, and the `MEM` lines. The last line before the first program runs begins with `kernel ready`. In a `MEM` line, `phys` and `len` are hex with `0x` in front. The name is everything before them and can hold a space: `kernel`, `wire0` to `wire12` (one line for both directions of a wire), each floor program under its SAY name (section 7), `world 0`, `world 1`, `pool history`, `pool net`. For a program or a world that is not in the image, the line `no program NAME in this build` or `no world N in this build` stands in its place. Later lines are `NAME: text` from SAY, `RESET NAME: reason` when the kernel restarts a program after an exception, `SHUT OUT net: reason` when the network card has lost its way to memory (7.1), and `THE PC STOPS: reason` (7.1).

**Floor**

1. history opens the disk (9.5), puts each world's current moment into memory, and writes `BOOT` and, for each world it could load, one `BACK` (by 4) into the record. For the world this is a put-back like any other: a new epoch (9.4), PUT, `PUTBACK`.
2. door asks for the whole record (REPLAY with id 0) and rebuilds its state from it. Until it has all of it, it takes no message from anybody else and sends no STRIP. Then it tells history which worlds stay stopped, because they broke three times (HOLD).
3. screen shows `STOPPED`. Worlds, senders, net and port run only after the owner presses G. This is the same after every start, planned or not.

**From boot program to kernel, and from kernel to programs** (`crates/abi/src/start.rs`):

```rust
#[repr(C)] #[derive(Clone, Copy)]
pub struct Range { pub base: u64, pub len: u64 }
#[repr(C)]
pub struct BootInfo {              // boot program to kernel
    pub magic: [u8; 8],            // "PILOTBOO"
    pub abi: u32, pub n_ram: u32,
    pub ram: [Range; 64],          // free memory, whole pages
    pub kernel: Range,             // where the kernel image lies
    pub programs: [Range; 6],      // ELF files: screen, history, door, sender, net, port
    pub fb: u64, pub fb_width: u32, pub fb_height: u32, pub fb_stride: u32, pub fb_format: u32,
    pub iommu: u64, pub ioapic: u64, pub kbd_pin: u32, pub kbd_flags: u32,
    pub world_pages: [u32; WORLDS as usize],
    pub starts: u64, pub floor_sum: [u8; 32], pub key: [u8; 32],
}
#[repr(C)]
pub struct StartInfo {             // kernel to each floor program, one read-only page
    pub magic: [u8; 8],            // "PILOTSTA"
    pub abi: u32, pub me: u32,     // me = program number
    pub heap: u64, pub heap_len: u64,
    pub dma: u64, pub dma_len: u64,                 // history and net only
    pub fb: u64, pub fb_width: u32, pub fb_height: u32, pub fb_stride: u32, pub fb_format: u32,  // screen only
    pub dev_common: u64, pub dev_notify: u64, pub dev_isr: u64, pub dev_cfg: u64, pub dev_notify_mul: u32, pub zero: u32,
    pub world_base: [u64; WORLDS as usize], pub world_pages: [u32; WORLDS as usize],   // world_base: history only
    pub starts: u64,               // how often this PC has started
    pub floor_sum: [u8; 32],       // SHA-256 of kernel and programs
    pub key: [u8; 32],             // machine key; zero except for screen and senders
}
```

`abi` is 1 in `BootInfo`, `StartInfo` and `WorldInfo`: the ABI number of version 1. The kernel checks it in `BootInfo`, each floor program in `StartInfo`, the world kernel in `WorldInfo`. Whoever finds another number there stops. The floor never reads `abi` from `WorldInfo`: root can write world page 0 (section 8).

`fb_format` is UEFI's number for the layout of a point: 0 = its four bytes are red, green, blue, unused; 1 = blue, green, red, unused. The boot program takes no other mode. `fb_stride` is the number of points in one line of screen memory, as UEFI reports it; it can be more than `fb_width`. `fb` is the physical address in `BootInfo`. In `StartInfo` it is the address in the screen program, `5000_0000`.

**The kernel starts** at the entry of its file as if it had been called: the address of `BootInfo` in the direct map is in rdi, a return address of 0 lies on top of the kernel stack (5.1), and interrupts are off. The page tables hold the direct map, the kernel file with the rights of its parts, the stacks, and the 1:1 map. The row of 5.1 at `FFFF_FF00_0000_0000` is still empty: the kernel maps the registers and the framebuffer itself.

**A floor program starts**, also after RESET, with rip = the entry of its file, rsp = `2000_0000`, rflags = 0x202, FCW 0x37F, MXCSR 0x1F80, and every other register 0. No register carries an argument. Its `StartInfo`, its heap and its stack are mapped (5.2).

## 5. Memory layout

### 5.1 Kernel half, the same in every address space, closed to ring 3

| Address | What | Rights |
|---|---|---|
| `FFFF_8000_0000_0000` | all RAM in 2 MB pages (the direct map) | read, write |
| `FFFF_FF00_0000_0000` | registers of APIC, I/O APIC, IOMMU and the MSI-X tables; the framebuffer | read, write, uncached |
| `FFFF_FFFF_8000_0000` | kernel code / constants / data | run / read / write |
| `FFFF_FFFF_C000_0000` | kernel stack 32 KB and four emergency stacks of 16 KB (#DB, NMI, #DF, #MC), each with an empty page below | read, write |

### 5.2 Floor program

| Address | What | Rights |
|---|---|---|
| `0040_0000` | its file: code / constants / data | run / read / write |
| `1000_0000` | heap, size from section 3 | read, write |
| below `2000_0000` | stack, with an empty page below it | read, write |
| `2FFF_0000` | `StartInfo` | read |
| `3000_0000` | device pool, 4 MB (history, net). The device uses the same addresses | read, write |
| `4000_0000` | registers of its device (history, net) | read, write, uncached |
| `5000_0000` | framebuffer (screen) | read, write, uncached |
| `0100_0000_0000` | all memory of world 0 (history) | read, write |
| `0200_0000_0000` | all memory of world 1 (history) | read, write |

No page here is writable and runnable at once. **This rule is for the floor only.** Worlds may have such pages, because Node stops without them.

### 5.3 World kernel (the flat view)

World page `p` is at `4000_0000 + p * 4096`. All pages are always present, readable, writable and runnable. This is how version 1 does it. It is not a promise: a later version may load a world page from disk when it is first touched. The world kernel must not assume that touching a page is quick. Nothing else is mapped. The kernel builds these tables once, at start.

### 5.4 Linux program (a space)

The whole range `0` to `7FFF_FFFF_EFFF` is free. It holds only what the world kernel put there with `MAP`. Page tables for spaces come from the world's own pool of `pages / 64 + 512` frames, so a world cannot use up the kernel's memory. The top table of a space comes from this pool too. UNMAP gives no table frames back. They are free again when the space is emptied (CLEAR, PUT).

### 5.5 Devices

The IOMMU has three-level tables (39-bit addresses): domain 1 for the disk, domain 2 for the network card. Each maps only the 4 MB pool of its driver at `3000_0000`. Every other entry is empty, which means refused.

### 5.6 Sizes

RAM: 1,024 MB for the test image (two worlds of 64 MB), 2,048 MB for the npm image (1 GB and 64 MB). The floor needs about 200 MB. If memory is short, the kernel says how much is missing and stops.

## 6. Kernel objects

Everything is made at start. Nothing is created or destroyed later, so the kernel needs no general memory allocator.

Version 1 has two worlds. Code takes that number from the constant `WORLDS`. In records, `world` is a u8 slot number. These places are fixed for exactly two worlds in ABI 1 and change with the next ABI number: the first argument of LOOK (2 and 3 are not worlds), wires 3 and 4, `full [3]` in three messages (section 11), the two views of world memory in history (5.2), the record shares of 9.6, the two agent ports (section 12) and the two columns of the strip (13.1).

```rust
enum Who { Program(u8), World(u8) }

struct Program {
    id: u8, state: Ready | Waiting | Frozen,
    regs: WorldRegs,               // same layout as for a world, FXSAVE area included
    cr3: u64, mask: u64, until: u64, events: u64,
    ports: Option<[(u16, u16); 2]>,   // I/O ports it may use: only port, 3E8..3EF and 2E8..2EF
    file: Range, entry: u64, writable: [Range; 4],   // what RESET wipes and loads again
}
struct World {
    id: u8, state: Empty | Paused | Running | Broken,
    pages: u32, frames: &[u32],    // RAM frame of each world page
    flat: u64,                     // CR3 of the flat view
    regs: WorldRegs,               // its one context: the world kernel
    inside: Option<(u32, u64)>,    // while a Linux program runs: its space and frame offset
    spaces: [u64; 256],            // CR3 of each space, 0 = never used
    tables: FramePool,
    until: u64, mask: u64, events: u64,
    lease: u64, ran: bool,         // ran = got the processor since the last TAKE
    dirty: &mut [u64],             // written pages that no page table remembers any more
    look: WorldLook,
}
struct Wire   { ends: [Who; 2], queue: [Queue; 2] }      // 13 wires, one queue per direction
struct Queue  { bytes: [u8; 131_088], head: usize, tail: usize, wanted: bool }   // fits two longest messages
struct Device { bus_dev_fn: u16, owner: u8, tables: u64, fenced_off: bool }
struct Gate   { open: bool, closed_at: u64, stops: u32 }              // stops = F12 presses since the start
struct Keys   { codes: [(u8, u32); 64], head: usize, tail: usize }    // each code with the value of stops when it came
```

This block shows what the kernel keeps, not how it lies in memory. A kernel may keep the same facts in another form and leave out a field it does not need, for example `wanted`. Only the structures of sections 4, 8 and 9.1 are fixed byte for byte.

In a queue each message takes 8 bytes and its own length. So two longest messages fill a queue exactly, and `room` is true while 65,544 bytes are free. When 64 codes wait in `Keys`, a new code is dropped; F12 has closed the gate before that.

A Linux thread is **not** a kernel object. Its registers live in a `Frame` in world memory. So a moment is complete with only two things: the world's pages and its `WorldRegs`.

## 7. Kernel calls

`syscall` with the number in rax and arguments in rdi, rsi, rdx. The result is in rax, a second one in rdx. rcx and r11 are lost, all other registers are kept; a call without a second result keeps rdx too. Floor programs give their own addresses, worlds give flat-view addresses. A pointer range that is not fully mapped (or not writable, for results) gives `BAD`, and then nothing has happened. Only `WAIT` blocks.

```rust
// Kernel calls. Number in rax, arguments in rdi rsi rdx, result in rax (second result in rdx).
pub const SEND: u64 = 1;    pub const RECV: u64 = 2;   pub const WAIT: u64 = 3;
pub const TIME: u64 = 4;    pub const RANDOM: u64 = 5;                                  // everyone
pub const ENTER: u64 = 16;  pub const MAP: u64 = 17;
pub const UNMAP: u64 = 18;  pub const CLEAR: u64 = 19;                                  // worlds
pub const PAUSE: u64 = 32;  pub const TAKE: u64 = 33;
pub const PUT: u64 = 34;    pub const RUN: u64 = 35;                                    // history
pub const RESET: u64 = 40;  pub const LOOK: u64 = 41;                                   // door (LOOK at the gate: screen too)
pub const GO: u64 = 48;     pub const KEY: u64 = 49;                                    // screen
pub const SAY: u64 = 56;                                                                // floor programs
// Errors, in rax.
pub const BAD: i64 = -1;    // a pointer, length or number is not allowed
pub const NO: i64 = -2;     // unknown call, or this caller may not use it
pub const FULL: i64 = -3;   // no room in the queue
pub const EMPTY: i64 = -4;  // nothing there
pub const BIG: i64 = -5;    // your buffer is too small, rdx says how much is needed
pub const STATE: i64 = -6;  // the world is in the wrong state for this
// Why ENTER came back.
pub const SYSCALL: u64 = 1; pub const TIMEUP: u64 = 2; pub const FAULT: u64 = 3; pub const EXC: u64 = 4;
// Events for WAIT.
pub const fn msg(wire: u32) -> u64 { 1 << wire }            // a message is waiting
pub const fn room(wire: u32) -> u64 { 1 << (16 + wire) }    // a longest message fits again
pub const DEV0: u64 = 1 << 32;  pub const DEV1: u64 = 1 << 33;   // device interrupt
pub const KEYS: u64 = 1 << 40;  pub const GATE: u64 = 1 << 41;   // key pressed; gate opened, or F12
pub const BROKE: u64 = 1 << 42;                             // a world broke
pub const fn want(world: u32) -> u64 { 1 << (43 + world) }  // the world could run, but its lease is over
pub const fn fresh(wire: u32) -> u64 { 1 << (48 + wire) }   // the program at the other end was restarted
pub const PUTBACK: u64 = 1 << 62;                           // your memory was put back (worlds, always chosen)
pub const UNTIL: u64 = 1 << 63;                             // the time given to WAIT has come
// Programs and wires.
pub const SCREEN: u8 = 0;   pub const HISTORY: u8 = 1; pub const DOOR: u8 = 2;
pub const SENDER: u8 = 3;   pub const NET: u8 = 7;     pub const PORT: u8 = 8;          // senders are 3 to 6
pub const W_SCREEN: u32 = 0; pub const W_HISTORY: u32 = 1; pub const W_PORT: u32 = 2;   // all three to the door
pub const W_WORLD: u32 = 3;     // 3 and 4: door and world 0, 1
pub const W_SENDER: u32 = 5;    // 5 to 8: door and sender 0 to 3
pub const W_NET: u32 = 9;       // 9 to 12: sender 0 to 3 and net
pub const WORLDS: u32 = 2;      // version 1 has two worlds; code takes the number from here
pub const MSG_MAX: usize = 65_536;
pub const SLICE: u64 = 10_000_000;       // 10 ms
pub const LEASE: u64 = 30_000_000_000;   // 30 s
```

| Call | Who | Arguments | Result | Errors |
|---|---|---|---|---|
| SEND | all | wire, ptr, len 1 to 65,536 | 0, all or nothing | BAD, NO (not your wire), FULL |
| RECV | all | wire, ptr, cap | length of the oldest message, now removed | BAD, NO, EMPTY, BIG (message stays, rdx = its length) |
| WAIT | all | mask, until (all ones = no limit) | the chosen bits that are true | none |
| TIME | all | none | rax = since start, rdx = add this for time since 1970 | none |
| RANDOM | all | ptr, len up to 4,096 | 0 | BAD |
| ENTER | worlds | space, frame offset, until | why it came back, 1 to 4 | BAD (space 256 or more, frame not a multiple of 1,024 or outside) |
| MAP | worlds | space, ptr to `MapEntry`, n up to 256 | entries done; fewer than n = page tables used up, or the next entry is bad | BAD (first entry bad, n is 0 or too big) |
| UNMAP | worlds | space, vaddr, pages | 0; pages that were not there are skipped | BAD |
| CLEAR | worlds | space | 0; empty again, its tables are free | BAD |
| PAUSE | history | world | 1 if it ran since the last TAKE, else 0 | STATE (Empty) |
| TAKE | history | world, ptr to `WorldRegs`, ptr to bitmap | number of pages written since the last TAKE; one bit per page | STATE (not Paused or Broken), BAD |
| PUT | history | world, ptr to `WorldRegs` | 0 | STATE (Running), BAD (registers) |
| RUN | history | world, lease end | 0 | STATE (not Paused), BAD (more than 30 s ahead) |
| RESET | door | program 3 to 8 | 0 | NO |
| LOOK | door; the gate: screen too | 0 or 1 = world, 2 = network card, 3 = the gate, ptr to `WorldLook` | 0; state 0 Empty, 1 Paused, 2 Running, 3 Broken or fenced off. Network card: 0 = no net in this image, 2 = net has it, 3 = shut out; then `vector` is 0x24, `error` the reason that the IOMMU gives (5 = it may not write there, 6 = it may not read there, 0 = the card did not answer to its reset) and `addr` the page. Gate: state 1 open, 0 closed; `vector` = `stops` | BAD |
| GO | screen | the `stops` that came with key G | 0; the gate is open | STATE (F12 was pressed since) |
| KEY | screen | none | next keyboard code (set 1); rdx = `stops` when it came | EMPTY |
| SAY | floor | ptr, len up to 200 | 0; one line `name: text` on COM1 | BAD |

In PAUSE, TAKE, PUT and RUN a number that is no world gives `BAD`; so does PUT into a world that has no memory in this image. An unknown number, or a call that is not yours, gives `NO`. Numbers 6 to 15, 20 to 31, 36 to 39 and 42 to 47 stay free (18.2). SEND and RECV look at the wire first (`NO`), then at the pointer and the length (`BAD`), then at the queue (`FULL`, `EMPTY`, `BIG`).

**WAIT.** Returns at once if a chosen bit is true. It also returns when the time `until` has come. `UNTIL` is then in the result only if it was chosen: `WAIT(0, t)` sleeps until `t` and returns 0. `msg` and `room` show the present state. The other bits are remembered until WAIT returns them once. While a caller sleeps, its saved registers are those from before the `syscall` instruction, so WAIT simply runs again when something happens. That makes it safe to save a sleeping world. `KEYS` is raised for the screen at every keyboard code. `GATE` is raised for the screen and the door when the gate opens and at every F12.

**RECV.** Of the room `cap`, the kernel checks and writes at most the first 65,536 bytes, because no message is longer.

**TIME.** rax counts from the start of the kernel's clock and never goes back. Times for the kernel are on this clock: `until` of WAIT and ENTER, the lease end of RUN, `wake_at` in 14.2. rax + rdx is the time since 1970, set from the PC clock at the start. Every time that is stored on disk or sent in a message counts from 1970.

**ENTER** runs one Linux thread. The kernel loads all registers from the frame, the FXSAVE area included; the caller's own floating-point registers are lost. It cleans them first, because root can write anything there:

- rip, fs_base and gs_base must be below `USER_TOP`. If not, ENTER comes back with `EXC`, vector 13.
- `rflags = (rflags & 0x240DD5) | 0x202`.
- MXCSR is cut to the bits this processor knows.

It comes back with the full registers in the frame and one of: `SYSCALL` (rip is after the 2-byte instruction), `FAULT` (page fault, see `addr` and `error`; an empty space gives it too, with `addr` = rip), `EXC` (any other exception, see `vector`), `TIMEUP` (time is over, or the kernel wants the processor for something else). Reasons 5 and above are kept for later versions. A world kernel treats a reason it does not know like `TIMEUP`. After `TIMEUP` the world kernel looks around and enters again. One ENTER never lasts longer than 10 ms, whatever `until` says. If `until` has come already, ENTER comes back with `TIMEUP` at once, and the thread has not run. A world that was put back may hold an `until` from another day, and it must still notice. The kernel writes `reason`, `vector`, `error` and `addr` at every return. What does not apply is 0: `vector`, `error` and `addr` for `SYSCALL` and `TIMEUP`, `addr` for `EXC`. For `FAULT`, `vector` is 14.

**MAP** always gives read access. Rights bit 1 adds write, bit 2 adds run. An entry with any other rights bit set is bad. So is an entry whose page is not in the world, or whose address is not a multiple of 4,096 or not below `USER_TOP`. Checked by `checks::may_map`. An older mapping of the address is replaced.

**Spaces are a cache.** The kernel may empty any space at any time, not only in PUT. The program's next touch then comes back from ENTER as `FAULT`. The world kernel keeps its own list of what is mapped where, maps again, and never assumes that a mapping is still there.

**TAKE and dirty pages.** Written pages = the hardware's dirty bits in the flat view and in all spaces, plus `World.dirty`. The kernel sets `World.dirty` when it drops a mapping whose dirty bit is set and when it writes to world memory itself (frames, RECV, RANDOM). TAKE clears all of it. Its bitmap is made of whole u64 words: page `p` is bit `p % 64` of word `p / 64`. The processor also remembers dirty bits in its address cache. That cache is empty after every change of CR3, because PCID and global pages are off; keep it that way.

**PAUSE** stops a Running world and makes an ENTER in progress come back with `TIMEUP`, so the world's one context is always complete. A world that sleeps in WAIT goes on sleeping after PAUSE, TAKE and RUN, with the same events and the same time. A Broken world stays Broken; only PUT repairs it.

**PUT** cleans the registers like ENTER, empties all 256 spaces, all dirty marks and both queues of the world's wire, sets `PUTBACK`, and leaves the world Paused.

**RESET** wipes all writable memory of the program, loads its file again, empties its wires, raises `fresh` at the other ends, and starts it from the beginning. For net the kernel switches bus mastering off and resets the card before the wipe, or the card would go on with its old queues; the pool is wiped, too; then bus mastering goes on again. A card that does not answer to its reset within 0.1 s is shut out as after a fault (7.1). A Frozen program stays as it is, and the call still answers 0.

**SAY.** `name` is `screen`, `history`, `door`, `sender 0` to `sender 3`, `net` or `port`. A byte that is not printable ASCII (below 0x20 or above 0x7E) is written as `\x` and two small hex digits, so no program can start a line of its own. A length of 0 is allowed and gives an empty text.

### 7.1 Interrupts and faults

| Vector | Source | What the kernel does |
|---|---|---|
| 0 to 31 | exception in a Linux program | ENTER comes back with FAULT or EXC |
| | exception in a world kernel | world becomes Broken, `BROKE` for the door |
| | exception in net, port or a sender | RESET of that program |
| | exception in screen, history or door | the PC stops (below) |
| | exception in ring 0 | the PC stops, except #DB and NMI, which return at once |
| 0x20 | local timer, one shot | scheduler |
| 0x21 | keyboard | if port 0x64 bit 0 is set, read port 0x60; code 0x58 (F12 down) closes the gate, adds 1 to `stops` and raises `GATE`, all at once; every code goes to `Keys` with the value of `stops` |
| 0x22, 0x23 | COM3, COM4 (I/O APIC pins 4 and 3) | `DEV0`, `DEV1` for port |
| 0x24 | IOMMU fault | network card: bus mastering off, net Frozen until the next start, `BROKE` for the door, and the line `SHUT OUT net`. Disk: the PC stops. Any other device had no bus mastering, so this should not happen: off again, and a line on COM1, three at most |
| 0x30, 0x31 | disk; network card (MSI-X) | `DEV0` for the owner |

**The PC stops** means: gate closed, a red bar over the strip, the reason on COM1, processor halted. The last moment is safe on disk. The bar is pure red (255, 0, 0) and has no text, so a test can tell it from the strip's own red.

A Linux program may use `int3`, as on Linux: vector 3 is open to ring 3, so it is exception 3. Every other `int N` of a program is exception 13.

An NMI is nobody's fault: the kernel goes on as after a timer interrupt, whoever was running. A machine check (#MC) always stops the PC.

The kernel writes the MSI-X tables itself. It never maps the page that holds such a table to a driver. If a device has its table and its registers in the same memory bar, the kernel refuses the device.

### 7.2 Who runs

1. screen, then history, then door: first when they have something to do, but at most 10 ms without a WAIT. After that they take turns with the others until their next WAIT. So a long save does not stop everything else.
2. After them take turns: senders, net, port, worlds. **Only while the gate is open.** The kernel keeps an account for each of them, of the processor time in its turns. The next turn goes to the one with the least, and lasts at most 10 ms. Sleep is not saved up: whoever wakes up is at most 10 ms behind the others. But it need not wait for its turn: if it has less on its account than the one that runs, it takes over as soon as that one has had 1 ms of its turn. So a question of an agent does not wait until a busy world has used up its time, and nobody gets more than its share.
3. A world also needs to be Running with `now < lease` (`checks::may_run`). If only the lease is missing, history gets `want(world)`, once for each lease. RUN and PUT start that anew.
4. Nothing to do: `sti; hlt`, with the timer set to the next wanted time, or off.
5. The timer is set only if it would ring after the wanted time, or if it has rung. In a virtual machine each write to it stops the PC for a moment, and the way back to ring 3 comes twice in every call of a Linux program. So the timer may ring too early, once: then these rules are asked again.

For rule 1 the 10 ms are counted over all turns of a program since its last WAIT, and a WAIT that returns at once starts them anew. A trusted program that takes turns is still not held by the gate.

F12 is handled inside the keyboard interrupt, so no program can delay it. What net has already given to the card can still leave. Nothing else can. If F12 comes after G but before the gate is open, it stays closed: `GO` compares the number of presses.

### 7.3 Kernel rules

- The kernel runs with interrupts off, never sleeps, and never loops over something a caller can make endless. UNMAP and CLEAR step over missing page tables whole.
- It never touches a ring-3 address directly. It looks the page up and uses the direct map. SMAP stays on.
- The kernel finds the RAM frame of a world page in one place only: one function for reading and one for writing, both over `World.frames`. The one for writing also marks the page as written (`World.dirty`). No other kernel code may assume that a world's pages lie in one piece of RAM, or that a page keeps its frame. Later versions let worlds share a frame until one of them writes; then only these two functions change. Tests may still read world memory at the addresses of the `MEM` lines.
- Every interrupt entry starts with `cld; clac`. Without `clac`, a program that sets the AC flag switches SMAP off.
- It returns to ring 3 only with `iretq`, and only through one function that asks 7.2 first. A world never gets the processor back after the gate was closed, also not when an ENTER ends because its time is over.
- Selectors are the same as on Linux: kernel 0x10 and 0x18, programs 0x33 and 0x2B, TSS 0x40. STAR = `0x0023_0010 << 32`, SFMASK = `0x47700`. GDT entry 0x20, where Linux has its 32-bit segment, stays empty; `CSTAR` = `LSTAR`; `SYSENTER_CS` = 0. So no 32-bit code runs, and none can enter the kernel at a wrong address. The kernel does not use gs, so there is no `swapgs`.
- FXSAVE state is swapped at every change between programs and worlds.
- It uses no outside library.

## 8. The world

```rust
pub const WBASE: u64 = 0x4000_0000;           // where the world kernel sees page 0 of its world
pub const USER_TOP: u64 = 0x7FFF_FFFF_F000;   // first address a Linux program cannot use
pub const MAX_SPACES: u32 = 256;
pub const MAP_MAX: usize = 256;
#[repr(C, align(16))] #[derive(Clone, Copy)]
pub struct WorldRegs {             // the registers of a world's one context
    pub gpr: [u64; 16],            // rax rbx rcx rdx rsi rdi rbp rsp r8 .. r15
    pub rip: u64, pub rflags: u64, pub fs_base: u64, pub gs_base: u64,
    pub fx: [u8; 512],             // as written by FXSAVE64
}
#[repr(C, align(1024))]
pub struct Frame {                 // the registers of one Linux thread, kept in world memory
    pub gpr: [u64; 16],            //   0  same order
    pub rip: u64, pub rflags: u64, pub fs_base: u64, pub gs_base: u64,
    pub reason: u64,               // 160  the kernel writes these four when ENTER comes back
    pub vector: u64,               // 168
    pub error: u64,                // 176
    pub addr: u64,                 // 184  the address that faulted
    pub zero: [u64; 40],
    pub fx: [u8; 512],             // 512
}
#[repr(C)] #[derive(Clone, Copy)]
pub struct MapEntry { pub vaddr: u64, pub wpage: u32, pub rights: u32 }   // 1 = write, 2 = run, reading always
#[repr(C)] #[derive(Default)]
pub struct WorldLook { pub state: u32, pub vector: u32, pub error: u64, pub addr: u64, pub rip: u64 }
#[repr(C)]
pub struct WorldInfo {             // start of world page 0
    pub magic: [u8; 8],            // "PILOTWLD"
    pub abi: u32, pub pages: u32,
    pub epoch: u64,                // a new number each time memory was put back
    pub moment: u32,               // which moment that was
    pub wire: u32,                 // this world's wire to the door
    pub seed: u64, pub seed_len: u64,   // byte offset and length of the first files
    pub name: [u8; 32],
}
#[repr(C)]
pub struct SeedHead { pub count: u32, pub strings: u32, pub strings_len: u32, pub zero: u32 }
#[repr(C)]
pub struct SeedEntry {             // follows SeedHead; offsets count from SeedHead
    pub kind: u16, pub mode: u16,  // 1 folder, 2 file, 3 link
    pub path: u32, pub path_len: u32, pub link: u32, pub link_len: u32,
    pub data_page: u32, pub data_len: u64,   // file bytes start at this world page
}
```

The size of a `Frame` belongs to the ABI number of its world. In ABI 1 it is 1,024 bytes. The save area starts at byte 512 and runs to the end of the frame, and its first 512 bytes are always the FXSAVE image. A later ABI number may make a frame 2,048 or 4,096 bytes long; it moves no field. Bytes 192 to 511 (`zero`) belong to later ABI numbers: the world kernel leaves them zero, and the kernel does not look at them in ABI 1. Version 1 knows only ABI 1. A later kernel takes a world's ABI number from history and never from world page 0, which root can write. History will have it from a later kind of record (9.2); a world without one is of ABI 1.

### 8.1 How a world begins

The image tool writes moment 0 of each world. Page 0 starts with `WorldInfo`. Pages 1 to 255 are zero. The world kernel (`worldsys`) is one static file, linked at `4010_0000` (world page 256); the image tool puts its parts in place. Behind its last part, from a page boundary, lies its stack of 256 KB. After the stack comes the seed: `SeedHead`, the entries, the text of all names, then each file from a page boundary. Registers: rip = entry point, rsp = end of the 256 KB stack inside the image, FCW 0x37F, MXCSR 0x1F80, all others 0.

In the seed a path is whole, from the root: it begins with `/` and has no `/` at its end, for example `/bin/busybox`. The root folder has no entry. The entries are sorted by path, name by name, so a folder comes before what is in it. `mode` holds only the rights (12 bits). A folder, a link and an empty file have `data_page` 0 and `data_len` 0. `WorldInfo.seed` counts bytes from the start of world memory.

The world kernel builds its file tree from the seed and uses file pages **in place**. A program file or shared library is mapped straight from its page; a page is copied only when someone writes to it.

### 8.2 The main loop

One thread, no locks:

```
loop {
    if WorldInfo.epoch changed { after_put_back() }
    take messages from the door; wake threads whose time has come
    if a thread can run { reason = ENTER(space, frame, now + 10 ms); handle(reason) }
    else { WAIT(msg(wire) | room(wire) if wanted, next timer or all ones) }
}
```

The loop need not take messages and look at the clock in every round. Every 32nd round is enough, and every time ENTER says `TIMEUP` or WAIT comes back. ENTER gets the next waiting time as `until`, so no time is missed, and a message waits 10 ms at most.

**The restart rule.** A save can happen at any instruction, and a restored world continues on another day. So a Linux call that has to wait changes nothing and puts the thread's rip back onto its `syscall` instruction. The call runs again when something changed. The thread keeps a small note: until when it waits, and whether it was woken. The repeated call reads this note first. Without it a time limit would start again from zero, and a `futex` wake would be lost. A call that must do something before it waits, as `vfork` must make the child, writes that into the note, so that the repeated call does not do it again. A read that already has bytes when it would have to wait ends with them, as on Linux. A write is different: on Linux a write of more than 4,096 bytes into a pipe that fills up waits and goes on until all bytes are written, and it ends with the count so far only when a signal interrupts it. So the count so far belongs in the note, and the repeated call goes on from there. At first such a write may end with the count so far instead. Build the Linux way soon: a program that does not repeat a short write loses bytes.

**after_put_back:**

- Read `WorldInfo` again: `wire`, `pages`, `name`. Keep no value of it from before the put-back. If `pages` has grown, the new pages stay unused. If it has shrunk, the world kernel stops with a line that says so, and the world is broken. Neither can happen in version 1.
- Say `HELLO` to the door. It names the steps whose command still runs here. Drop every message until `PLACES` comes, because older ones belong to another time.
- A command whose `CALL` was not finished goes on as job N, where N is its step.
- An open read fails for its program with "connection reset". An open send is asked again, with `had` = how many bytes of the answer the program already has. So the program gets its answer and nothing leaves twice (10.2, rule 5).
- Set the world's own clock so that it goes on from its last value and never jumps back. All waiting times are kept on this clock, so none ends too early. A world that was saved during a long wait goes on from the clock value it read when that wait began. So after a put-back a `sleep` can take up to its whole length again.

**Page tables are a cache too.** When MAP does fewer entries than asked because the world's table frames are used up, the world kernel frees tables with CLEAR, first those of spaces that are not running, and maps again. No Linux call fails for this reason.

### 8.3 What root gets

- Every process is user 0. No permission checks.
- `/dev/world` reads and writes any byte of the world by offset, the running world kernel included. `/boot/world.map` lists `offset size name` for every function in it, one line each, both numbers in decimal. The image tool writes it from the symbols of the file.
- `/proc/PID/mem` reads and writes the memory of any process.
- `uname -r` answers `6.6.0-pilot`. The first digit comes from the small function `uname_major`, which test T02 changes while the world runs. The other texts of `uname`: system `Linux`, node `pilot`, version `#1 Pilot OS`, machine `x86_64`, domain `(none)`.
- If root breaks the world kernel, that is allowed. The floor puts the world back (10.7).

### 8.4 Linux calls

Measured on Linux with a tool that refused every call not on a list (section 17). These **55** must answer correctly:

- Shell and npm: `arch_prctl chdir clone close execve exit_group fcntl fstat futex mkdir mmap mprotect newfstatat openat pipe2 pread64 read readlink rename rt_sigaction rt_sigprocmask rt_sigreturn symlink unlink wait4 write`
- Shell only: `clock_nanosleep dup2 getdents64 getpid kill poll rmdir rt_sigsuspend`
- npm only: `chmod clock_gettime connect epoll_create1 epoll_ctl epoll_pwait eventfd2 exit getcwd getrandom getsockopt gettimeofday ioctl madvise munmap recvfrom setsockopt socket umask uname vfork`

These are also asked for. They may answer -38 (not supported) at first, and both tests still pass: `access bind brk capget clock_getres getegid geteuid getgid getgroups getppid getsockname gettid getuid lseek prctl prlimit64 pwritev readlinkat recvmsg sched_getaffinity sendfile sendto set_robust_list set_tid_address statfs statx time`. Add them soon, because refused calls cost speed.

These must stay at -38 in version 1, because programs then use the simple way: `clone3 io_uring_setup io_uring_enter rseq`.

Needed later for git, Python, gcc and Node's child programs: `accept4 faccessat2 fadvise64 fchown fdatasync fsync getpeername getpgrp getrusage link listen lstat open pwrite64 shutdown socketpair stat sysinfo writev`.

A call that stands in none of these lists may be built when a tested program needs it, and then does its work in full. So far these are, by the program that asked for them:

- the shell and Node: `alarm pause sched_yield sync`, `sigaltstack tgkill tkill`, `utimensat`, `fchmod ftruncate` (Node's `copyFile`);
- servers inside a world (8.7): `accept epoll_create epoll_wait sendmsg`;
- git, Python and the everyday tools: names in the tree `chown creat faccessat fchdir fchmodat fchownat fstatfs lchown linkat mkdirat mknod mknodat renameat renameat2 symlinkat syncfs truncate unlinkat`; reading extended attributes `fgetxattr flistxattr getxattr lgetxattr listxattr llistxattr` (a file here has none); file numbers, locks and waiting `close_range dup dup3 flock ppoll pselect6 select`; memory `mremap msync`; processes, groups and users `fork getpgid getpriority getresgid getresuid getsid setgid setgroups setpgid setpriority setregid setresgid setresuid setreuid setsid setuid waitid`; clocks that ring `getitimer nanosleep setitimer timer_create timer_delete timer_getoverrun timer_gettime timer_settime`;
- programs that watch files, as `node --watch` and development servers do (8.6): `inotify_add_watch inotify_init inotify_init1 inotify_rm_watch`.

What such a call does not do is refused and counted, never answered as if it were done: a named pipe or a device from `mknod`, two names changed for each other by `renameat2`, a user other than 0, and a clock of processor time for `setitimer` and `timer_create`. One exception: the number that `setpriority` gives (`nice`) is kept, told and handed on to children, but it does not change who runs.

Everything else answers -38 and is counted by number in `/proc/pilot/refused`, so a missing call is found in seconds. The same file also counts every control code that was refused inside a call that exists, one line each: `call code count`, for example `ioctl 0x5401 3582`. This covers `ioctl`, `fcntl`, `prctl`, `arch_prctl`, `madvise`, the family and kind of a socket, socket options, `clone` flags and what the calls above do not do. A second file, `/proc/pilot/missing`, lists every path under `/proc`, `/sys` and `/dev` that a program asked for and that is not there, with a count (not `/dev/shm/`, where programs choose the names themselves). Each file holds at most 1,000 lines; after that one line says `more`.

A group of calls is answered whole or refused whole. Built are the timer calls (`timer_create`, `timer_settime`, `timer_gettime`, `timer_delete`, `timer_getoverrun`), reading extended attributes (`getxattr`, `lgetxattr`, `fgetxattr`, `listxattr`, `llistxattr`, `flistxattr`) and inotify (`inotify_init`, `inotify_init1`, `inotify_add_watch`, `inotify_rm_watch`). Refused are: io_uring (`io_uring_setup`, `io_uring_enter`, `io_uring_register`); protection keys (`pkey_alloc`, `pkey_mprotect`, `pkey_free`); pidfd (`pidfd_open`, `pidfd_send_signal`, `pidfd_getfd`, and the clone flag `CLONE_PIDFD`, which answers -22); System V shared memory (`shmget`, `shmat`, `shmdt`, `shmctl`); setting extended attributes (`setxattr`, `lsetxattr`, `fsetxattr`, `removexattr`, `lremovexattr`, `fremovexattr`). A call whose C function cannot report an error must not stay refused once a program uses its value: `getuid`, `geteuid`, `getgid`, `getegid`, `getppid`, `gettid`, `time`, `umask`, `alarm`, `pause`, `sync`, `sched_yield`. The first seven are among the 27: build these first. `umask` is among the 55. `alarm`, `pause`, `sync` and `sched_yield` are in no list above. They are the exception to "everything else answers -38": build each when a program uses its value. The list for the public release is rung B of next/linux-programs.md.

### 8.5 Facts that stop Node or npm if missed

- Leave `AT_SYSINFO_EHDR` out of the start values of a program. Then clock calls become real calls: about 16,400 `clock_gettime` in one install.
- `AT_HWCAP2` = 0, so programs set their thread pointer with `arch_prctl`.
- Threads come from `clone` with flags `VM FS FILES SIGHAND THREAD SYSVSEM SETTLS PARENT_SETTID CHILD_CLEARTID`. A normal child: `CHILD_CLEARTID CHILD_SETTID SIGCHLD`. For `system()`, `popen()` and `posix_spawn` the C library uses a third set, with a stack of its own: `VM VFORK SIGCHLD`.
- `mmap` and `mprotect` with read, write and run together must work (10 times in one install, 5 in the test).
- Node reserves up to 537 MB with `PROT_NONE`. Reserved memory must cost nothing.
- `madvise(DONTNEED)` must really give zeros afterwards. `DONTFORK` may answer 0 and do nothing.
- `futex`: WAIT, WAKE and WAIT_BITSET, also with `PRIVATE` and with an absolute `CLOCK_REALTIME` time.
- `ioctl`: FIONBIO works. TCGETS, TIOCGWINSZ and TIOCGPGRP answer "not a terminal" on pipes and files.
- `umask` must return the old mask. When it was refused, npm reported success but gave one file the wrong rights. Only comparing all files showed it.
- `sleep` hides a missing `clock_nanosleep`: it just returns at once. Test the time.
- One install uses up to 13 threads and processes at once (the test 20), 15 connections, and about 133 MB of memory.
- `getrandom`, `/dev/random`, `/dev/urandom` and the 16 `AT_RANDOM` bytes of each new program come straight from the kernel's RANDOM call when they are asked for. The world kernel keeps no random state of its own. So a world that was put back gets new bytes at its next request.
- A signal is delivered with Linux's frame on the program's stack (`rt_sigframe`): the return address, which is the restorer that the program gave to `rt_sigaction`; the context with all registers; the signal's details; and the 512-byte FXSAVE image, which starts at a multiple of 64. The context's flag word is 6. The stack pointer is first lowered by 128 bytes. Below that lie the image and the frame, placed so that the frame's address is 8 below a multiple of 16. The handler starts with the signal number in rdi, the address of the details in rsi, the address of the context in rdx, rax 0, and the direction flag cleared. `rt_sigreturn` loads every register from the frame as the handler left it. Write this from Linux's public headers and from the test program `sigtest` run on Linux (next/linux-programs.md, 3.4), not by translating Linux's code (rule 2).
- Start values of a program: `AT_HWCAP` (the feature word of CPUID leaf 1, register EDX), `AT_PAGESZ` 4096, `AT_CLKTCK` 100, `AT_PHDR`, `AT_PHENT` 56, `AT_PHNUM`, `AT_BASE`, `AT_FLAGS` 0, `AT_ENTRY`, `AT_UID`, `AT_EUID`, `AT_GID` and `AT_EGID` 0, `AT_SECURE` 0, `AT_RANDOM` (the address of 16 new bytes from RANDOM), `AT_HWCAP2` 0, `AT_EXECFN`, `AT_PLATFORM` (`x86_64`). Left out: `AT_SYSINFO_EHDR`, `AT_MINSIGSTKSZ` and the two rseq values (types 27 and 28).
- Memory is promised freely. `mmap` never fails because the world is short of pages, whatever the size and with or without `MAP_NORESERVE`. A page is taken when it is first touched. A program that fills memory in order may get the next pages with it: at most 16, never more than the length of that run so far, and none when the world gets full. A page is set to zero when it is given back, not when it is taken. Then history finds it all zero and writes nothing for it (9.3). `/proc/sys/vm/overcommit_memory` reads `1`. When no page is free for the memory of a program, the world kernel ends the process that holds the most pages with signal 9, writes one line to `/var/pilot/oom`, and goes on. A write to a file that finds no free page answers -28 (no space left). The world kernel never stops itself for lack of pages; it keeps a few pages back for this path.
- `socket` answers -97 (address family not supported) for every family the world kernel does not have, netlink among them. Checked on Linux: with netlink refused this way Node 22 still looks up a name and connects, and npm's own code catches the error of `os.networkInterfaces()`.

### 8.6 Files and devices

One tree in world memory: folders, files, links, pipes. File bytes are world pages. Also:

- `/dev`: null, zero, full, random, urandom, tty (answers ENXIO), world. `fd`, `stdin`, `stdout` and `stderr` are links into `/proc/self/fd`, and `shm` is a folder.
- `/proc`: `self`, `PID/{maps,mem,stat,statm,status,comm,cmdline,environ,exe,cwd,root,cgroup,mounts,mountinfo,fd/}`, `PID/task/TID/{stat,status,comm,cmdline}` for each thread, stat (Node counts the processors there), meminfo, mounts, filesystems, version, uptime, loadavg (always 0.00), vmstat (traffic with a disk: always 0, a world has none), cpuinfo, `net/{tcp,udp,unix}` (the sockets of the world: `netstat`, `lsof` and `fuser` read them), `sys/vm/overcommit_memory`, `sys/fs/inotify/{max_queued_events,max_user_instances,max_user_watches}`, `pilot/refused`, `pilot/missing`.
- `/etc/hosts` is written by the world kernel from the door's list of places: the address, then the host, then the name of the place. `/etc/nsswitch.conf` says `hosts: files`. `/etc/os-release` says that this is Pilot OS and no Linux distribution.

**Watching files (inotify).** A program that watches a file or a folder is told what happens there, with the events and in the order of Linux: opened, read, changed, closed, made, removed, moved, given other rights. What the agent's tool `write` does (8.8) is told, too, so a development server in the world starts anew when the agent changes a file. A world has at most 128 such watchers and 65,536 watched places, and 16,384 events may wait for one watcher; then it gets the event that says some were lost. All of it is world memory, so it is in every moment. A file with several names is told under the one by which it was opened last.

### 8.7 The network seen from inside

The door gives the world a list of places. Place number `i` gets address `10.77.0.i`, port 80, and its name in `/etc/hosts`. A program opens a normal connection there and speaks plain HTTP. The door side adds the encryption, so programs keep working unchanged when they are told to use `http://`.

The world kernel reads one HTTP request from the connection (head up to 16 KB, body by content-length or chunked, 60,000 bytes together), sends it to the door as `ASK` with the step whose command asks (a child process has the step of its parent), and passes the raw answer bytes back. The connection closes after each answer.

- A request that cannot be asked is answered by the world kernel itself, as a server would do it, with one line that says why: 413 too long, 431 head too long, 400 no HTTP/1.1, 501 a transfer encoding other than `chunked`, 505 another version. It also says `100 Continue` to a program that waits for it, because the door gets whole requests only.
- After END with result 0 the program finds the end of the connection. If the door has something of its own to say about the request (`OWN`, section 11), for example that it waits for the owner, the world kernel writes a whole HTTP answer from it (10.5), unless bytes of an answer have come before. In every other case the program finds "connection reset".
- The answer waits in world pages until the program reads it. All connections of a world share one wire, so a slow reader cannot be held back alone. If the world has no page left for an answer, that connection is reset.
- The world has no address of its own. `getsockname` of a connection to a place shows 10.77.0.254; no place has it, because their numbers end at 63.

**Programs of one world reach each other.** A program can `bind` and `listen` on 127.0.0.0/8, on 10.77.0.254 and on 0.0.0.0, and another program of the same world connects to it there, so a server and its client run unchanged. The world kernel joins the two itself, like the ends of a `socketpair`: no message goes to the door, nothing of it leaves the world, and nobody outside can connect to it. Both programs and the bytes between them lie in world memory, so they are in every moment, and a put-back or a power cut does not break the connection. Unix sockets with a path or with a name that starts with a zero byte work the same way. The simpler parts: `connect` is done at once or refused at once, and the number given to `listen` is not looked at (up to 4,096 wait). `sendmsg` sends bytes only; a file number or anything else beside them is refused and counted.

**Datagrams (UDP)** go between programs of one world in the same way, whole, on the same addresses. A message waits in world memory until the program reads it. As on Linux, one that finds no room or nobody is lost, and a connected socket then hears "connection refused" at its next call. No datagram leaves the world: `connect` to a place works, because the C library asks in this way which address of its own it would use (Python's `http.server` does not start without the answer), but a message to a place reaches nobody and is counted. There is no broadcast and no multicast.

Any other address fails at once with "network unreachable", and the name lookup fails for names that are not places. The door never trusts these fields (10.3).

`/root/.npmrc` in the npm image: `registry=http://registry.npmjs.org/`, `audit=false`, `fund=false`, `update-notifier=false`. That is the only change npm needs. Its lock file still contains the normal `https://` addresses (checked). A program that insists on `https://` cannot connect in version 1 (18.2).

### 8.8 The hand

The world kernel also serves the agent's four inside tools. `run` starts a new `/bin/bash -c CMD`, or `/bin/sh -c CMD` in a world that has no bash, in the folder `dir` (`/root` if not given; a path of `run`, `read` or `write` that does not begin with `/` counts from `/root`), with empty input and with output and errors in one stream. The programs write straight into the file `/var/pilot/out/STEP`. This file only grows: a program that opens it once more, as `echo x > /dev/stdout` and `tee /dev/stderr` do, adds at its end, as it would on a terminal. The answer holds the exit code, the full length, and the first 2,000 and last 6,000 bytes. If the time is up, the program keeps running as job N, where N is the number of its step. The hand keeps the results of the newest 100 jobs, so `job N` also answers for one that has ended.

## 9. Disk

One disk with a GPT. Partition 1: FAT32, 64 MB, holds only `\EFI\BOOT\BOOTX64.EFI`. Partition 2 (type `50494c4f-5448-4953-544f-525900000001`) belongs to history. Its blocks are numbered from 0. Only history can reach the disk after the start.

### 9.1 Structures

```rust
#[repr(C)]
pub struct SuperBlock {            // block 0, never changed after the image was made
    pub magic: [u8; 8],            // "PILOTDSK"
    pub version: u32, pub block: u32,            // 1, 4096
    pub blocks: u64,                             // of partition 2
    pub rec_start: u64, pub rec_blocks: u64,     // the record
    pub page_start: u64, pub page_blocks: u64,   // the pages
    pub machine: [u8; 16], pub salt: [u8; 32],
    pub zero: [u8; 3960],
    pub sum: [u8; 32],             // SHA-256 of the 4,064 bytes before it
}
#[repr(C)]
pub struct RecBlock {              // block rec_start + n
    pub magic: [u8; 8],            // "PILOTREC"
    pub n: u64,
    pub flags: u16,                // 1 = first block of a group, 2 = last block of a group
    pub used: u16,                 // bytes used in data
    pub who: u8, pub zero: [u8; 3],              // whose share it uses (9.6): 0 or 1 = that world, 255 = the floor
    pub prev: [u8; 32],            // sum of block n - 1; for n = 0 the sum of the superblock
    pub data: [u8; 4008],
    pub sum: [u8; 32],             // SHA-256 of the 4,064 bytes before it
}
#[repr(C)]
pub struct RecHead { pub kind: u16, pub zero: u16, pub len: u32, pub no: u64, pub time: u64 }   // then len bytes
#[repr(C)] #[derive(Clone, Copy)]
pub struct Ref { pub block: u64, pub sum: [u8; 24] }   // block 0 = all zero; sum = first 24 bytes of SHA-256
#[repr(C)]
pub struct Node { pub refs: [Ref; 128] }
```

**The record area** is a chain. Blocks are only ever added at the end. Each block holds the sum of the block before it. A *group* is 1 to 1,024 blocks, from flag 1 to flag 2; the search in 9.5 looks no further. Flag 1 stands on its first block and on no other. Its data bytes, put together, are records: `RecHead`, then the body, one after another. `no` starts at 1 and grows by 1 for every record. In version 1 everything called `zero`, all other flags, and the bytes of `data` behind `used` are 0.

**The page area** holds world pages and tree nodes. The tree of one moment has three levels of 128 entries:

```
page p:  root.refs[p >> 14]  ->  middle.refs[(p >> 7) & 127]  ->  leaf.refs[p & 127]  ->  4,096 bytes
```

Three levels are enough for 8 GB. `WORLD.levels` says 3, so 4 levels (1 TB) can come later without a new format. A `Ref` with block 0 means "all zero" at every level; its `sum` is 0 too. A page that is all zero never has a block of its own. In one tree a block stands at one place only. In other trees it may stand again, at the same place.

**The record code** on the strip is `no-xxxxxxxxxxxxxxxx`: the number of the last record and the first 16 hex digits of the sum of the last record block. Whoever writes it down can later prove that a disk still contains that point. Eight digits would be too few: one processor core finds another history with the same eight in about four minutes (measured).

### 9.2 Records

`str` = u32 length and bytes. `list` = u16 count and items.

| Kind | Name | Body | Written by |
|---|---|---|---|
| 1 | FORMAT | machine [16], tool str | image tool |
| 2 | BOOT | starts u64, floor_sum [32], older u8 | history |
| 3 | WORLD | world u8, pages u32, levels u8, name str | image tool |
| 4 | MOMENT | world u8, moment u32, parent u32, why u8, step u32, root Ref, pages_written u32, regs str, note str | history |
| 5 | THIN | world u8, list of moment u32 | history |
| 6 | BACK | world u8, to u32, kept_as u32, by u8, note str | history |
| 7 | STEP | step u32, world u8, tool u8, args str, exit i32, out_len u64 | door, in the group of its MOMENT |
| 8 | RULE | place, as in 10.1 | image tool |
| 9 | KEY | place u8, sealed str | door |
| 10 | READ | read u32, world u8, place u8, request str | door |
| 11 | ASK | send u32, world u8, place u8, step u32, verdict u8, other u32, why str, amount u64, once str, request str | door |
| 12 | DECIDE | send u32, what u8 (1 release, 2 drop, 3 withdrawn), by u8 | door |
| 13 | SENDING | send u32 | door |
| 14 | ANSWER | of u8 (1 read, 2 send), number u32, result u8, bytes u64, sum [32], kept str | door |
| 15 | STOP | by u8 (1 F12, 2 floor) | door |
| 16 | GO | nothing | door |
| 17 | CLEAR | nothing | door |
| 18 | BROKE | world u8, vector u32, error u64, addr u64, rip u64, times u8 | door |
| 19 | SHOWN | send u32, step u32 | door |

Kinds 20 and above are kept for later versions.

- Moments and steps are counted per world and never reused: moments from 0, steps from 1. Reads and sends are counted over all worlds, from 1. No number is left out, except that of a read or a send whose own record found no room (9.6): it has never left.
- `machine` in FORMAT is the one of the superblock.
- `why` of a moment: 0 first, 1 end of a step, 2 timer, 3 before going back. Its `step` is 0 unless `why` is 1.
- `parent` is the moment at which the world was before the save. `parent` of moment 0 is 0. `pages_written` counts the pages that are other than in the parent; for moment 0, those that are not all zero. `regs` is one `WorldRegs` (section 8), 672 bytes.
- THIN lists the moments that go.
- `by`: 1 agent, 2 owner, 3 floor after a break, 4 start. `kept_as` is the moment of step 1 in 9.4, whose MOMENT is the record right before the BACK. `kept_as` = all ones if nothing had to be kept.
- `step` of an ASK: the step whose command asked; 0 = the agent's `send` tool. `verdict`: 1 go, 2 hold, 3 answered from send `other`, 4 refused because it looks like send `other` or, with `other` = 0, because 32 requests wait already.
- Only verdicts 1 and 2 make a new send. With 3, 4, or a 2 for send `other` that still waits, `send` is 0 and `request` is empty. Such a 2 or 4 is recorded once per step.
- SHOWN: `sent N` showed this send to the agent of its world; `step` = the newest step of that world at that time. With `step` 0 it counts only for the label (10.7), not for rule 7: `wait` and `send` write it so, and `sent N` for the agent of the other world, which may see a send if it has asked for the same `once`. It is not written again while it would say the same.
- `exit` of a STEP is the one of DONE (section 11), or one of four numbers below 0: -1 the tool did not do its work (`ok` was 0), -2 the command runs on as a job, -3 no answer in time, -4 the world broke, stopped or was put back while the step ran. No moment belongs to a step with -3 or -4. The door writes these with LOG, `who` is the world, and `out_len` is 0. So the number of such a step is not used again after the next start. `tool` is 0 if only the number of the step is known (10.8); this one stands alone too, has no `args`, and its `exit` is -2 or -4.
- `times` of a BROKE: how often the world has broken since its last step that ended with a DONE, or since the agent or the owner put it back; this break counts.
- `result`: 0 complete, 1 never left, 2 unclear.
- `args`: the arguments as in section 11, whole. A line of the agent has at most 64,000 bytes, so they always fit. `request` has up to 60,000 bytes. `kept` holds the first 60,000 bytes of what came back, or all of it if that is less; for reads it is empty. `bytes` and `sum` cover the whole answer.

### 9.3 Saving

```
1 PAUSE, then TAKE the registers and the list of written pages
2 for each written page: all zero -> Ref 0; same sum as before -> skip; else write it to a free block
3 write the changed leaf, middle and root nodes to free blocks
4 FLUSH
5 write the record group: MOMENT, then the records that belong to it (STEP)
6 FLUSH
7 RUN the world with lease now + 30 s, and only now tell anyone
```

A plain record (`log`) does only steps 5 and 6. **Two flushes, never fewer.** Nothing that a kept moment uses is ever overwritten, so a power cut at any point leaves the last finished moment whole.

**The timer.** history saves by itself when 10 s have passed since the last save of a world that has run since. After each save, and whenever `want` comes, a world gets a lease of 30 s, and its next save is due after 10 s. If `PAUSE` then says that it has not run, there is no save and no write. It gets RUN with a lease that is already over, and a new lease when `want` comes: that is when it wants to run again. So a world that only waits costs no write, and nobody wakes up for it. A world that is Broken by then is not saved by itself. The door hears of a timer save as SAVED with id 0.

If a write or flush fails, history does not run the world again. No record, no run. From then on no world runs, and nothing is written until the next start: which of the last writes are on the disk, nobody knows any more. The strip says `THE DISK FAILED`.

A Broken world can be saved like any other; the moment gets its number. But the door never takes a moment as a good one if the world was Broken when it was saved. It goes back to the one before, and the step ends with an error.

Before every write, history asks `checks::may_write`. Block 0 is never written, and no block past the end of the disk. A record block is written only inside the record area, at number `next_record` or later: `next_record` is the `n` of the first block that is not yet part of the record (`e` in 9.5). A page or a tree node is written only inside the page area, into a block that is free (9.6): `page_in_use` must be false.

### 9.4 Going back

```
1 PAUSE. If anything changed since the last moment, save it first (why 3), also when the world is Broken
2 compare the tree of `to` with the present tree; load every page that differs and check its sum
3 write new epoch (= number of the coming record) and moment into WorldInfo; remember page 0 as written
4 log BACK
5 PUT the registers, RUN
```

If a block is damaged: put the pages of step 1 back, answer `Damaged`, change nothing else. If they cannot be read again either, answer `Io`; then this world stays stopped. If step 1 found no room to save, a refused put-back loses what was not saved, and the world must go back to another moment before it runs again. If the power fails before step 4 is on disk, the world starts again from the moment kept in step 1, as if nobody had asked.

### 9.5 Opening the disk

First of all FLUSH. After a reset without a power cut the disk can show blocks that are not safe yet, and nothing may be built on them. Opening writes nothing.

1. Check the superblock.
2. Read record blocks from 0 as long as magic, `n`, `prev`, `sum` and the place of flag 1 are right. The record ends at the last block with flag 2; call the next block `e`. A power cut leaves only pieces of **one** unfinished group from `e` on. So look at the 1,024 blocks after `e` (`e` + 1 to `e` + 1,024): if one of them is whole by itself (magic, `n`, `sum`) and has flag 1, this is not a cut end but damage in the middle. Then write nothing, run nothing, and show `THE RECORD IS DAMAGED AT BLOCK n`; `n` is the first record block with which the chain does not go on. Otherwise new groups start at `e`.
3. The present state of a world is its last `MOMENT`, or the `to` of its last `BACK` if that came later.
4. Used blocks = all blocks reached from all kept moments. Everything else is free.
5. Load each world's present moment and check **every** sum. If something is damaged, use the newest whole moment and say so on the strip. Moments share pages, so one bad page can spoil them all. Then this world stays empty and stopped, the strip says `WORLD 0 IS DAMAGED`, and the other world runs. Version 1 repairs nothing.
6. If there is a BOOT record, the PC's counter `starts` must be exactly 1 more than in the last one. If it is higher, show `THIS DISK IS OLDER THAN THIS PC EXPECTS`. If it is lower, show `THIS DISK WAS LAST USED ON ANOTHER PC`. Write `older` = 0, 1 or 2 into the new BOOT record: 0 if the counter fits or there is no BOOT record yet, 1 with the first warning, 2 with the second. (A start that failed before it wrote BOOT also gives the first warning.)
7. If a record has a kind that this version does not know, the disk was written by a newer version. Write nothing, run nothing, and show `THIS DISK WAS WRITTEN BY A NEWER PILOT OS`. A superblock with a higher `version` and a WORLD with more than 3 levels say the same.

### 9.6 Making room

**Moments.** `keep` is a pure function. It keeps: the first moment, the present one, the newest 20, the newest 100 ends of steps (why 1), the newest of every 10 minutes for 24 hours, and the newest of every day. The 10 minutes and the days are counted from 1970. "Newest" means the highest number, because a clock can be set back. No world keeps more than 10,000 moments; a save at that limit first drops one, as if the share were full. history thins a world when `keep` would drop at least 100 moments.

Each world has its own share of the page area, as large as its part of all world memory. So one world cannot take the room of the other. Before every save, the blocks for the written pages and their nodes must be free in the share. If they are not, history drops moments until a whole world fits: those of the timer first, then the others, the oldest first; never the first one, the present one, or the one it is going back to. The image tool refuses a disk on which a share holds less than five whole worlds.

First log `THIN`. Only after that is on disk are the blocks free. A block is free only when no kept moment of **any** world reaches it. Moments may share blocks and whole tree nodes, also between worlds, and `check.py` accepts that. A shared block counts in the share of every world that reaches it. The image tool of version 1 makes no shared blocks between its worlds.

**The record** never gets shorter, so it can fill up. Each world may use 45% of the record area. The rest is for what the floor and the owner do: BOOT, GO, STOP, KEY, CLEAR, the owner's DECIDE, and BACK by 2 or 4. The floor may also use what the worlds have left free. Everything else counts in the share of the world that it is about: MOMENT, THIN, STEP, BROKE, BACK by 1 or 3, READ, ASK, the agent's DECIDE, SENDING and ANSWER; SHOWN in that of the agent that looks. history counts the blocks per world (`who`).

- At 90% of its share a world gets no new reads or sends.
- At 100% it stops for good: its next save finds no room, and without a save it does not run. The owner can still put it back, but what it did since its last moment is then lost. An answer that finds no room counts as unclear.
- The other world and the next start are not touched by this.
- When the floor's part is used up too, no start works any more: BOOT finds no room. Then nothing runs, and the strip says `THE RECORD IS FULL`. If a GO, a STOP, a key or a decision of the owner finds no room while the PC runs, the strip says the same, and from then on nothing leaves and no step begins. The disk can still be read with `check.py`. A start takes at most 3 blocks, so the last 10% of a record of 64 MB are enough for more than 500 starts.

LOGGED, SAVED, BACKED and RECORDS tell the door how full the shares of world 0 and world 1 and the floor's part are, in percent (`full`). The third number stays 0 until no more than the floor's own 10% are left. From 70% on the strip warns: `WORLD 0 HAS USED 72% OF ITS RECORD`, and for the floor's part `THE LAST PART OF THE RECORD IS 72% FULL`.

### 9.7 The checker

`tools/check.py`, Python standard library only, written from this section by an agent who has not seen `histfmt`:

```
check.py DISK                      record chain, every sum in every kept moment, list of moments
check.py DISK --code CODE          is this point still in the record?
check.py DISK --left               everything that left or may have left, with exact bytes
check.py DISK --mem WORLD MOMENT   SHA-256 over pages 1 to the last (page 0 holds the epoch)
```

`check.py` reports a record of an unknown kind with its number and goes on. `--left` says `left` for everything of whose answer at least one byte came, also if its end is unclear, and `may have left` where nothing says whether it arrived.

## 10. The door

### 10.1 A place

Body of a `RULE` record. Up to 63 places, numbered 1 to 63, so a set of places fits in one u64:

| Field | Type | Meaning |
|---|---|---|
| place, on | u8, u8 | number; 0 = switched off |
| name, host, port | str, str, u16 | `bank`, `bank.test`, 443 |
| addr | str | empty = look the name up; else `10.0.2.2:9443` |
| trust, pin | u8, [32] | 1 = the public web certificates; 2 = SHA-256 of the server's public key (SubjectPublicKeyInfo) |
| read, send | u8, u8 | 0 closed, 1 hold, 2 free |
| only_after | u64 | places that may have been read if a free send shall stay free: place p is bit p; all ones = any |
| day_limit | u64 | cents in any 24 hours for free sends; all ones = none |
| key_header, key_prefix | str, str | `authorization`, `Bearer `; empty = no key. `x-api-key` with an empty prefix works the same way |
| path | str | set = this place takes a form, always sent as `POST path` |
| fields | list of (name str, kind u8, most u32, choices str) | kinds: 1 amount, 2 text, 3 choice, 4 once. `most`: cents for an amount, bytes for a text, 0 for the others. `choices`: with a line break between them, else empty |
| reads | list of str | endings of paths whose POST only reads, for example `/git-upload-pack` |

A read is GET, HEAD, or a POST whose path ends with an entry of `reads`. For that check the path is cut at `?`. What is left must consist of letters, digits and `/ . _ ~ -` only, without `..`. **Everything else is a send.**

The places come from the image file. Version 1 cannot change them later.

### 10.2 The decision

`checks::may_send`, first match wins:

1. Place unknown or off: refuse. Mode closed: refuse. This world's share of the record is 90% full (9.6): refuse.
2. Read with mode free: go. Read with mode hold: rule 5, then hold, "you said: ask me first". Rules 3, 4 and 6 to 11 are not asked for a read.
3. The place has a form and the fields do not fit it exactly: refuse and list the fields. Programs cannot fill in forms; only the agent's `send` tool can.
4. The `once` value was used before at this place, by any world. Same fields: this **is** send N, so give its present state or its recorded answer. Other fields: refuse, "already used by send N".
5. This world asked for the same request bytes before, and that send still waits or its answer was not seen (10.6): this **is** send N, the oldest such one, as in rule 4. If the request comes again after a put-back (`had`, section 11), look in the list of 10.6 for the newest equal ASK of the same step with verdict 1 or 3: it **is** the send of that ASK, seen or not.
6. The same request bytes or the same `once` value belong to a send with an unclear end: hold, "send N may already have done this".
7. A program asks, and this world has not seen the answer of another send to the same address: same place, method and path up to `?`, but other bytes. It may be the same thing with a new date or number inside: refuse, "looks like send N", and name all such sends. Two exceptions let such a send N pass. This same step has asked for it, that ASK is in the list of 10.6, and it was not refused. Or `sent N` has shown it to the agent (`SHOWN`) after its last DECIDE, SENDING or ANSWER and before this step began, and that record is in the list too: after going back the agent has to look again.
8. Mode hold: hold, "you said: ask me first".
9. The label (10.7) holds a place that is not in `only_after`: hold, "has read X".
10. The total of the last 24 hours plus this amount is above the day limit: hold, "over the day limit".
11. Go.

Rules 4, 5 and 7 ignore sends that were dropped, withdrawn or never left. Rules 4 and 5 also ignore those with an unclear end. The owner can release any held send; the card shows the reason and the total before and after. Once the owner has **released** a send held by rule 6, send N no longer counts as unclear. After a drop it still does, so the next repeat is held again.

At most 32 requests of each world wait for the owner at the same time; one more is refused. This refusal and the one of rule 7 are recorded, once per step (verdict 4). All others are only counted, so a world cannot fill the record with them.

Four more refusals come from the door itself, and they are only counted too. A request that cannot be built (10.3) is refused before the rules are asked. If the rules have not refused, these three are: one too many that has to wait in line (section 11, "Fair shares"); one to a place whose key the owner has not typed yet; and one that only reads, if it comes from the agent's `send` tool, because the programs in the world do the reading.

### 10.3 Building the request

The door writes the request itself. It takes only checked parts from a world or an agent:

- method: 1 to 16 letters A to Z. path: starts with `/`, only characters 0x21 to 0x7E, up to 4,096.
- header names: letters, digits, `-`. The door turns them into lower case before it compares anything, and sends them so. Values: 0x20 to 0x7E. All together up to 16,384 bytes.
- For reads only these headers pass: `accept`, `accept-encoding`, `range`, `if-none-match`, `if-modified-since`; for a POST that reads also `content-type` and `content-encoding`. A GET or HEAD with a body is refused.
- For sends these are dropped: `host`, `connection`, `content-length`, `transfer-encoding`, `user-agent`, `expect`, `upgrade`, `te`, `trailer`, `proxy-*`, and the name in `key_header`.
- At a place with a key, `accept-encoding` and `range` never pass, not for reads and not for sends. The door asks for a plain answer instead. Otherwise an honest server that repeats its input could give the key back packed or in pieces, where `Scrub` (13.3) cannot find it.

```
METHOD PATH HTTP/1.1            \
host: HOST                       |
user-agent: pilot                |  head
connection: close                |
accept-encoding: identity        |  (only if the place has a key)
content-length: N                |  (sends, and reads with a body)
the headers that passed         /
KEY_HEADER: KEY_PREFIX[key]        key line, only if the place has a key
                                   empty line
body
```

A form becomes `{"amount":"12.34","to":"alice",...}` with `content-type: application/json`, fields in the order of the rule. Amounts are digits with exactly two decimals and are counted in cents. Text is UTF-8 without control characters. `once` is 1 to 64 of `A-Z a-z 0-9 . _ -`.

What is recorded, summed and shown is the whole request with the word `[key]` where the key goes. The sender puts the real key there and changes nothing else.

### 10.4 Record first

| Before this happens | this must be on disk |
|---|---|
| a read goes to a sender | READ |
| a send is shown to the owner, or gets an answer with verdict 2, 3 or 4 (9.2) | ASK |
| a send goes to a sender | ASK, DECIDE if it was held, SENDING |
| the end of an answer reaches a program, or the agent sees the result of a send | ANSWER |
| the agent sees the result of a step | MOMENT and STEP |
| a key or a cleared label counts; `sent N` shows a send; an agent sees what came back from a place that is not in the label | KEY, CLEAR, SHOWN |
| the gate opens | GO |

STOP is the one exception: it works at once and is recorded afterwards. Pieces of an answer go to the program as they come; only the end waits. So a cut in the middle is an unclear end.

### 10.5 Life of a send

```
ASK --go--------------------------> SENDING --> ANSWER complete
  \--hold--> release (owner) ------/        \-> ANSWER never left   (may be asked again)
         \-> drop (owner) or withdrawn       \-> ANSWER unclear     (never repeated by itself)
```

After a restart the door writes ANSWER with result 2 for every READ and SENDING that has none. If there is no room for it in the record, the send counts as unclear all the same. The strip and `status` then say: "send 7 may have been sent". Whenever a world is put back, also at a start, every send of it that was let go but has no SENDING gets ANSWER 1 (never left), after the BACK. The same happens to a send that still stands in line when its program ends or closes the connection: nothing leaves later that nobody waits for. Held ones go on waiting.

A read that has to wait for the owner lives like a send: it gets a number of a send, and its records are ASK, DECIDE, SENDING and ANSWER with `of` 2. It has no READ.

**What a program in the world sees.** The door says what has become of the request (`OWN`, section 11), and the world kernel writes the answer from it. So these words need no trust. A thing that was not done never gets a success code:

| Case | Status | Body |
|---|---|---|
| held | 403 Held as send 7 | `{"held":7,"say":"Waiting for the owner. Use the wait tool with number 7, then run the same command again."}` |
| refused | 403 Refused | `{"refused":"this place is closed for sending"}` |
| looks like an older send | 409 Looks like send 7 | `{"looks_like":[7],"say":"Look at it with the sent tool. If you want to send something else, run the command again."}` |
| already sent | the recorded answer; if it is still on its way, the door waits for it; if it was longer than 60,000 bytes: 409 Done as send 7 | `{"done":7}` |
| never left | 502 Never left | `{"never_left":"no connection to bank.test"}` |

Many programs show only the status line, and `wget -q` or `curl -f` not even that. So the answer of the step also has one line for each request of its command that was held, refused, answered from the record, never left, or was cut off or ended unclear (12.2). The door keeps the first 50 lines of a step, and those of the newest 50 steps that have any.

When the agent's `send` tool asks for something that is an older send, it is told: "This is send 7 from step 12. Nothing new has left. To send it once more on purpose, use a new `once` value, or ask again if it has none."

Old answers are read again from the record.

### 10.6 What a world has seen

Rules 5 and 7 need this. Each ASK of a program carries the step whose command asked.

A step was **stopped half way** if the agent has a reason to run its command again from the start:

- the door held one of its sends, or refused one with verdict 4;
- a send it was waiting for never left or ended unclear (in the record: that ANSWER comes before the next BACK of this world);
- the agent ended it with `job` and `stop`.

A world has **seen** a send if one of these ASKs is in its list (below) and belongs to a step that was not stopped half way:

- the ASK of the send itself, if it was let go at once, or if the agent's `send` tool asked;
- a later ASK that was answered from it (verdict 3).

So a command with several sends can simply run again after each yes of the owner, or when the network works again. What has left is answered from the record, only the next part is new, and nothing leaves twice. Equal requests that were meant twice still leave twice, because each unseen send answers only one.

**The list.** For each world the door keeps a list of record ranges. It starts as `[1, end)`. On `BACK to m`, take the list as it was at moment m, cut it at the record of m, and add `[record of BACK, end)`. The door builds all of this again from the record at every start.

### 10.7 Totals, label, broken worlds, news

- **Total** of a place = amounts of all sends that a rule or the owner let go in the last 24 hours, minus those that never left. They count from that decision on, so two payments at the same moment cannot both slip under the limit. The total counts all worlds and does not go down when a world goes back.
- **Label** = all places with a READ, SENDING or ANSWER record, with a SHOWN of a send that has an ANSWER, or with an ASK answered from the record, since the last CLEAR. There is one label for both worlds, because the door cannot know whether one agent works in both. It also covers the agents outside, because they remember what they read. Going back does **not** shrink it. Only the owner clears it.
- **Broken world:** LOOK, record BROKE, go back to the present moment (by 3), or to the one before it if the world was Broken when that one was saved (9.3). A step that was running ends with an error that says so. After three breaks without a finished step in between, the world stays stopped and the strip says so. The agent can still call `back` with an older moment.
- **News.** When the owner, a break or a start has put back a world that had already done a step, the next `run` or `write` of its agent is not done. It answers with an error (12.2) that gives the news: the moment, the last step that is done there, which steps were running there and go on as jobs, and every send that has left or may have left but is unknown to the world now. If the world was put back more than once since its agent heard of it, the news covers all of that. The answer to `back` gives the same facts. Without this an agent would start its last command a second time, next to the one that still runs. The news comes when that `run` or `write` would begin, so after the HELLO of the world: it says which jobs run on. If the agent was waiting for a step when the world broke, the error of that step already gives the news, and the next `run` works.

### 10.8 One step, from the agent and back

```
agent -> port:    tools/call run
port -> door:     TOOL
door -> world:    CALL
world -> door:    DONE  (exit code, output)
door -> history:  SAVE with the STEP record       two flushes
history -> door:  SAVED, moment 58
door -> port:     REPLY with "moment 58"
port -> agent:    the result
```

`run` and `job` have the time limit that the agent gives, `read` and `write` have 10 seconds. If the world gives no answer 5 seconds after the time limit, the agent gets an error that says so and offers `back`. One step at a time per world; up to 16 more wait in line. `status`, `steps`, `sent`, `withdraw` and `wait` are answered in between. `back` also works during a step. Whenever a world is put back, by anyone, the step that runs and those in line end with an error that says so.

A step has its number from its CALL on. If the power fails while it runs, it has no STEP in the record. But the world may know it: then its command runs on as a job of the last moment, and HELLO names it. Or an ASK of the record names it. So at the first HELLO after a put-back the door looks for the number after the newest step that it knows. If one of the two names it, the door writes a STEP for it at once: `tool` 0, no `args`, `exit` -2 if it runs on, else -4. So no other step gets this number, and the agent gets the news. More than one such step cannot be missing, and a world cannot make the numbers jump.

## 11. Messages

Every message: `kind u16, zero u16, id u32`, then the fields one after another without gaps. Kinds are written in hex here. An answer carries the id of its question. A message with an unknown kind, a `zero` that is not 0, a missing field or bytes left over is dropped and counted; so is an answer with an unknown id. Nobody waits for an answer without going on with other work.

An old id must never fit a new question. So the door counts its ids from `starts` x 65,536 on. A world that was put back drops everything until the `PLACES` that answers its `HELLO`. So the door sends a world no `CALL` before that `PLACES`. And on `HELLO` the door ends all open exchanges of that world: reads stop, sends that have left go on into the record. While history puts a world back, the door takes no message from its wire. What a world has said before, it says no more after. The messages of history the door always takes, so the two never wait for each other.

**Door and history, wire 1**

| Kind | Name | From | Fields |
|---|---|---|---|
| 0101 | LOG | door | who u8 (9.6), list of (kind u16, body str) |
| 0181 | LOGGED | history | first_no u64, code_no u64, code [8], full [3] |
| 0102 | SAVE | door | world u8, why u8, step u32, note str, list of (kind u16, body str) |
| 0182 | SAVED | history | world u8, moment u32, no u64, pages u32, code_no u64, code [8], full [3]. `no` is the number of the MOMENT record; the records that came with the SAVE follow it. With id 0: a timer save |
| 0103 | BACK | door | world u8, to u32, by u8, note str |
| 0183 | BACKED | history | world u8, to u32, kept_as u32, no u64, code_no u64, code [8], full [3]. `no` is the number of the BACK record; the MOMENT of `kept_as` is the record right before it |
| 0105 | REPLAY | door | from u64, count u32 (0 = all to the end) |
| 0185 | RECORDS | history | last u8, list of (no u64, time u64, kind u16, body str), code_no u64, code [8], full [3] |
| 0106 | HOLD | door | world u8, on u8 (1 = keep it stopped) |
| 0186 | HELD | history | world u8. With id 0: a timer save found no room, so this world has stopped (9.6) |
| 018F | FAILED | history | why u8 (1 disk error, 2 full, 3 damaged, 4 no such moment), list of u32 (nearest moments), text str. With id 0: nothing runs until the next start, and `text` goes on the strip |

The door sends REPLAY with id 0 only once, at its start. If the disk cannot be used (9.5), the answer is FAILED with id 0. A long record comes in many RECORDS; `last` is 1 in the last one. Code and `full` are those of the present end of the record, so the door knows them right after a start.

**Door and world, wires 3 and 4**

| Kind | Name | From | Fields |
|---|---|---|---|
| 0201 | PLACES | door | list of (place u8, name str, host str) |
| 0202 | CALL | door | tool u8, step u32, then the arguments of that tool as in TOOL |
| 0203 | PART | door | data str; id of the ASK |
| 0204 | END | door | result u8; id of the ASK; the connection closes |
| 0205 | OWN | door | what u8, send u32, text str; id of the ASK; the door answers itself (10.5), and the connection closes |
| 0281 | HELLO | world | list of step u32: commands that still run. The door answers with PLACES |
| 0282 | DONE | world | ok u8, exit i32, job u32, len u64, text str; id of the CALL |
| 0283 | ASK | world | step u32, had u64, place u8, method str, path str, list of (name str, value str), body str |
| 0284 | GONE | world | nothing; the program closed the connection of this ASK |

`step` is the step whose command asks. `had` is all ones for a new request. After a put-back it is the number of answer bytes that the program already has: the door leaves these out. If it cannot, because the kept answer is shorter or there is none, it ends the exchange with result 2. It never writes words of its own into the middle of an answer.

`what` in OWN: 1 HELD, 2 REFUSED, 3 LOOKS_LIKE an older send, 4 DONE already, but the answer is not kept whole, 5 NEVER_LEFT. `send` is the number of the send that it is about, or 0. `text` says why; with 3 it names all of them, `it looks like send 7, 9`. The words of the HTTP answer come from the world kernel.

In DONE, `ok` is 1 if the tool did its work; if not, it is 0 and `text` says why. `exit` is the exit code of the command, or 128 plus the number of the signal that ended it. `job` is 0 if the command has ended; else it is its step, and the command runs on as that job. `len` is the length of the whole output (`run`, `job`) or of the whole file (`read`, `write`). `text` is the output as in 8.8, the bytes that `read` asked for, and empty for `write`.

**Door and sender, wires 5 to 8; sender and net, wires 9 to 12**

| Kind | Name | From | Fields |
|---|---|---|---|
| 0301 | JOB | door | place u8, host str, port u16, addr str, trust u8, pin [32], head str, key_line str, sealed str, body str |
| 0381 | PART | sender | data str |
| 0382 | END | sender | result u8 (0 complete, 1 never left, 2 unclear), text str |
| 0401 | OPEN | sender | host str, port u16, addr str |
| 0402 | OUT | sender | data str |
| 0403 | SHUT | sender | nothing |
| 0481 | OPENED | net | ok u8, text str |
| 0482 | IN | net | data str |
| 0483 | CLOSED | net | nothing |

**Door and screen, wire 0**

| Kind | Name | From | Fields |
|---|---|---|---|
| 0501 | STRIP | door | starts u64, older u8, code_no u64, code [8], waiting u16, list of (state u8, step u32, moment u32, saved_at u64), totals str, alert str |
| 0502 | PAGE | door | view u8, first u32, total u32, list of (world u8, key u32, line str) |
| 0503 | CARD | door | send u32, nth u16, of u16, world u8, place str, host str, why str, amount u64, total u64, day_limit u64, key_name str, has_read str, sum [32], request str |
| 0504 | GOOK | door | stops u32, the one of WANTGO; the GO record is on disk, so now the screen calls `GO` with this number |
| 0505 | SAID | door | text str, for the bottom row |
| 0506 | PLACE | door | place u8, name str, host str, port u16, trust u8, pin [32]; one for each place that needs a key, at the start |
| 0581 | RELEASE | screen | send u32, sum [32] of the request it showed |
| 0582 | DROP | screen | send u32 |
| 0583 | SHOW | screen | view u8, first u32, world u8 (always 0), key u32 (0 = the list; in view 2 also a send: its card) |
| 0585 | SETKEY | screen | place u8, sealed str |
| 0586 | CLEAR | screen | nothing |
| 0587 | BACKTO | screen | world u8, moment u32 |
| 0588 | WANTGO | screen | stops u32, the number that came with that key G |

After a SHOW the door sends a new PAGE at every change of that view, until the next SHOW. Line 0 is the newest. The `key` of a line is the moment in view 1, the send in view 2, the place in view 3, the record number in view 4. In views 1 and 4 the lines of both worlds stand together, in the order of the record; a step that still runs stands on top. The door keeps the newest 1,000 lines of each world. A `key` in view 2 is answered with CARD, and again with CARD after every change, as long as that send waits; from then on with PAGE. Everything else is answered with PAGE.

In STRIP the list holds the worlds in the order of their numbers, at most two. `state` is the number that LOOK gives (section 7): 0 empty, 1 paused, 2 running, 3 broken. `saved_at` counts from 1970. A `code_no` of 0 means that there is no record that can be used, because the disk failed; then the strip says `no record`. `older` is the number of 9.5. What else the strip must say is text in `alert`, the most important one first: the text of FAILED with id 0; `WORLD 0 IS DAMAGED` (none of its moments is whole); `WORLD 0 IS STOPPED: ITS RECORD IS FULL`; `WORLD 0 BROKE 3 TIMES: IT STAYS STOPPED`; `WORLD 0 IS STOPPED: IT CANNOT GO BACK` (it broke, and the moment it goes back to is damaged); `WORLD 0 IS AT 57: MOMENT 58 IS DAMAGED` (9.5, point 5); the two warnings of 9.6. A STRIP with more than two worlds or with an `older` above 2 is dropped and counted.

**Door and port, wire 2.** 0681 `TOOL` from port: world u8, tool u8, arguments. 0601 `REPLY` from the door: ok u8, moment u32, code_no u64, code [8], say u16, list of u64, list of str.

| Tool | Arguments |
|---|---|
| 1 run | cmd str, dir str, seconds u32 |
| 2 job | job u32, seconds u32, stop u8 |
| 3 read | path str, from u64, most u32 |
| 4 write | path str, has_old u8, old str, text str |
| 5 status | |
| 6 steps | from u32, count u32 |
| 7 back | to u32, note str |
| 8 send | place str, form u8; form 1: list of (name str, value str); form 0: method str, path str, list of (name str, value str), body str |
| 9 sent | number u32, 0 = the newest 50 |
| 10 withdraw | number u32 |
| 11 wait | number u32, seconds u32 |

A REPLY has no sentences. `say` is the number of what there is to say. The list of u64 has the numbers for it and the list of str the texts, and `port` makes the words of 12.2 from them. So this part of the door needs no trust: a wrong word can mislead an agent, but it lets nothing out and changes nothing. The owner never reads these words. What stands on the screen comes from the door as text (wire 0). A number or a text that is missing counts as 0 or as empty, and with a `say` that it does not know the port says so. From 11 on these are errors, with `ok` 0. Their first text is always the call: `run make`.

**A list of sends** in a REPLY is: how many there are; how many of them follow, the newest 50 at most; and for each of these five numbers and four texts. The numbers are the send, its state, the step that asked (0 = the tool `send`), the unclear send that it repeats (or 0), and the amount in cents. The texts are the place, method and path, the first line of what came back, and why it waits or has ended so. The first line is empty as long as the place is not in the label. State of a send: 1 WAITS for the owner, 2 LET_GO, 3 LEFT, 4 COMPLETE, 5 NEVER_LEFT, 6 UNCLEAR, 7 DROPPED, 8 WITHDRAWN.

| `say` | Meaning | Numbers | Texts |
|---|---|---|---|
| 1 RESULT | a step has ended | tool, of, how long it ran, how long the PC was stopped meanwhile, exit, job, len; then two numbers for each request of its command that did not simply go out and come back (10.5): what became of it, and its send or 0. `of` is the step that ran the command (`run`, `job`) or the first byte (`read`) | the call, the output; then two for each such request: the place, why |
| 2 STATUS | | why it is stopped or 0, world, breaks, state, moment, its age in seconds, newest step, the step that runs or 0, how long it has run, steps in line; how many places there are, and for each: 1 if the owner has typed its key, 1 if it is in the label, its total; the list of the sends that wait or are unclear; then the jobs | the last break, the call that runs; the body of each place (10.1); the texts of the list |
| 3 STEPS | | from, newest step | a line for each step |
| 4 BACK | the world is at another moment | the moment, `why` and `step` of its record, `kept_as`, the moment before, 1 if the jobs are known, how many steps are undone, then the undone steps; the list of the sends that have left and are unknown to the world now, and of those that wait; then the jobs | the note, the names of the places in the label; the texts of the list |
| 5 SEND | how it stands with one send | `how`: 0 ANSWER, 1 IN_FULL (`sent N`), 2 OLDER: what the agent has asked for is this older send, 3 TAKEN_BACK (`withdraw`); then the five numbers of the send | the call; the four texts of the send; with `how` 1 the whole request; what came back, if it is known |
| 6 SENDS | what this world has asked to send | the list | the texts of the list |
| 11 FAILED | the tool did not do its work | tool | the call, why |
| 12 NO_WORLD | this PC has no such world | world | the call |
| 13 TOO_MANY_STEPS | | how many wait in line | the call |
| 14 TOO_MANY_BACKS | | how many wait | the call |
| 15 NO_ANSWER | nothing came in time | seconds after the limit, the limit, step, the moment of the last step that has ended (one that the timer saved since may hold a world that hangs) | the call |
| 16 NO_HELLO | the world has said nothing since it was put back | | the call |
| 17 ANEW | the world has begun its talk with the door anew | | the call |
| 18 NEWS | the world was put back while no step ran (10.7) | by, to, the last step that is done there or 0; the list of the sends that have left and are unknown to the world now; then the jobs | the call, the last break, how that step ended, its call; the texts of the list |
| 19 STOPPED_IN_LINE, 20 STOPPED_WHILE_IT_RAN | the world stays stopped | why it is stopped, world, breaks | the call, the last break |
| 21 BACK_IN_LINE, 22 BACK_WHILE_IT_RAN | the world was put back | by, to | the call, the last break |
| 23 BROKE_AFTER | it broke when the step had just ended | last good moment, the moment of the step | the call |
| 24 NOT_KEPT | the step ended, but its moment found no room or no disk | | the call, why |
| 25 NOT_BACK | history did not go back | `why` of its FAILED, then the nearest moments | the call, why |
| 26 REFUSED | the request of the agent does not leave | the reason, the send that it is about or 0 | the call, why |
| 27 NO_SEND | this world has asked for no such send, or `withdraw` came from the other world | the number | the call |

Why a world is stopped: 1 BROKE three times, 2 NO_WAY_BACK because its last good moment is damaged, 3 NO_ROOM in the record, 4 DAMAGED, 5 LOST: nothing runs any more. State: 1 RUNNING, 2 STARTING, 3 PAUSED, 4 BROKEN, 5 STOPPED. Times are in ns if nothing else is said. A list of undone steps or of jobs names at most 2,000. A text has at most 8,000 bytes.

What became of a request, in RESULT: 1 to 5 as in OWN, 6 UNCLEAR, for a read cut off. The reason in REFUSED: 1 the place is not in the list, 2 it is closed, 3 the record has no room, 4 the place takes only its form, 5 `once` was used for something else, 11 too many wait for the owner, 12 the request or the form is not well made, 13 too many wait in line, 14 the key is missing, 15 it only reads. If `how` is TAKEN_BACK and the state is not WITHDRAWN, `withdraw` came too late, and `port` makes an error of it.

**Flow control.** The door takes the next PART from a sender only when the world's wire has room. The sender then stops reading from net, and net stops reading from the network.

**Fair shares.** One world uses at most three of the four senders at the same time. 64 more of its requests may wait: for a sender, or for word about an older send; one more is refused, and so is one more call of `send`, `sent`, `wait` or `withdraw`. If nothing moves in an exchange for 180 s, because the world takes no data or the sender says nothing, the door ends it with result 2. No time counts while the PC is stopped. On GONE a read is stopped; a send that has left goes on, and its answer goes into the record.

## 12. Agent protocol

MCP over a serial port: COM3 is the agent of world 0, COM4 the agent of world 1. Not COM2: the firmware of the PC uses COM1 and COM2 as its console until the boot program runs. What an agent sends there early would be keys for the menus of the firmware, which is below the floor, and its first line would be lost. The firmware leaves COM3 and COM4 alone, so there the bytes of an early agent wait until port reads them. COM2 is connected to nothing (15.3). A serial port that this PC does not have is left out. The two agents get their bytes in turn, at most 256 at a time, so a long answer for one does not keep the other one waiting. The ids of the `TOOL` messages of the two agents never overlap: odd ones for world 0, even ones for world 1. So a `REPLY` finds its agent, although it does not name the world. JSON-RPC 2.0 in UTF-8, one message per line, up to 64,000 bytes per line without its end. `port` keeps nothing that matters: after a restart the next request just works. It counts the ids of its `TOOL` messages from twice the milliseconds since the start on. So a `port` that was started again uses no id of the one before it, and drops the answers that were meant for that one.

| Request | Answer |
|---|---|
| `initialize` | `protocolVersion`: the client's own if it is `2025-11-25`, `2025-06-18`, `2025-03-26` or `2024-11-05`, else `2025-11-25`; `capabilities` `{"tools":{}}`; `serverInfo` `{"name":"pilot-os","version":"0.1.0"}`; `instructions` as below |
| `notifications/...` | none |
| `ping` | `{}` |
| `tools/list` | the 11 tools, one page |
| `tools/call` | `{"content":[{"type":"text","text":"..."}],"isError":false}` |
| `server/discover` and everything else | error -32601. Newer clients ask this first and then use `initialize` (checked) |
| not JSON / wrong arguments or an unknown tool / line too long | error -32700 / -32602 / -32600; the rest of the line is skipped |

Instructions text: *"You are root in a whole computer called a world. You may change or break anything in it. Every answer names a saved moment. `back` returns the whole computer to a moment, running programs included. The moments are on the disk: after a power cut the computer goes on from the last one. Nothing leaves this computer except to the places that `status` lists, by their rules. Programs reach a place by its name, for example `wget http://news.test/`. What has left cannot be taken back."*

### 12.1 Tools

| Tool | Arguments (? = may be left out) | What it does |
|---|---|---|
| `status` | | state, moment, step, jobs; the places with their rules and what each one wants; totals of the last 24 hours; what has been read; the sends that wait or are unclear |
| `run` | `cmd`, `seconds`? 1 to 600, 60 if left out, `dir`? | runs a shell command as root |
| `job` | `job`, `seconds`? 0 to 600, 60 if left out, `stop`? | waits more for a program that is still running (0 only looks), gives the result of one that has ended, or stops it |
| `read` | `path`, `from`?, `most`? up to 8,000 | reads a file: at most 7,700 bytes in one answer, which then says where to read on |
| `write` | `path`, `text`, `old`? | writes a file, and makes the folders on the way to it that are missing; with `old`, replaces that text, which must occur exactly once |
| `steps` | `from`? (the newest if left out), `count`? up to 50, 20 if left out | what was done, with moments |
| `back` | `to`, `note` | puts the whole world back to moment `to` |
| `send` | `place`, and `fields` for a form or `method`, `path`, `headers`?, `body`? | asks to send something out. What may go goes at once, and the tool waits up to 60 seconds for the answer. What has to wait for the owner is only named, with its number for `wait` |
| `sent` | `number`? | what left, what waits, what came back; with a number: this send in full |
| `withdraw` | `number` | takes back a send that still waits; only the agent of the world that asked first can do it |
| `wait` | `number`, `seconds`? 0 to 600, 60 if left out | waits until the owner has decided and the answer is there |

`run`, `job`, `read` and `write` are done by the world, because root owns them. All others are done by the floor and work in a wrecked world too. They show and touch only the steps of their own world and the sends that it has asked for; totals and what has been read count for both.

### 12.2 Answers

Plain text, up to 8,000 bytes. `port` writes it from the facts that the door gives (`REPLY`, section 11). An answer that is no error ends with the saved moment and the record code:

```
exit 0, 1.2 s, 16 bytes
2 checks passed
[moment 58, record 1240-9ab3c0d15e77f204]
```

A step whose command wanted something from outside says what became of it, if it did not simply go out and come back, one line for each request (10.5):

```
exit 1, 0.4 s, 96 bytes
Connecting to news.test (10.77.0.3:80)
wget: server returned error: HTTP/1.1 403 Held as send 7
held: send 7 to news. Use wait with 7, then run the same command again.
[moment 59, record 1244-07c1e5aa3b90d6f2]
```

`back` answers with facts from the record, which never goes back:

```
You are at moment 41 (end of step 9). The state before is kept as moment 58.
Undone inside the world: step 10 to 14.
Still running here: job 5.
Left and cannot be undone: send 7 to bank, 12.34 (answered: HTTP/1.1 200 OK).
Still waiting: send 8 to bank, 5.00 (waits for the owner: over the day limit).
Read so far: npm, news. Going back does not change that.
Your note: the build broke after the second patch
[moment 41, record 1243-55e0a2b7c91d3348]
```

Lists show only the first line of an answer from outside, as plain text. `send`, `wait` and `sent N` give the answer itself, as much of it as fits. The door never reads any meaning into it.

Every error has exactly these four lines and `isError` true:

```
failed: send to bank
why: the field "amount" must look like 12.34 and be at most 1000.00, but it is "12,34"
changed: nothing. Nothing has left
next: ask status what the place wants, and send again with the right values
```

### 12.3 A real model later

`bench/bridge.py SOCKET` connects standard input and output to the agent port. Any MCP client that can start a program can use it, for example Claude Code or Codex on the computer that runs QEMU. Nothing in Pilot OS changes. In stage 2 an agent program runs inside Pilot OS and calls its model through a *model place*, with the key added by the sender. A place of version 1 cannot do this yet: a model request passes 60,000 bytes after a few turns; a GET keeps only five headers; every call would stay in the record for ever; and rules 4 to 7 of 10.2 would answer a repeated call from the record, hold it or refuse it. The rules for model places are in [next/any-ai.md](next/any-ai.md). Whether the agent lives in the world it works in, or in a second world, is not decided (next/road.md, question Q1): an agent that lives in the world that goes back forgets what it undid. Nothing in version 1 is built for this, and nothing in version 1 may assume that the agent and its work share a world.

`bench/agent.py` is the scripted agent for tests: it plays a list of tool calls and checks every answer.

## 13. Screen, keys, sender, network

### 13.1 Screen

128 x 48 characters of 8 x 16 points at the top left. Bytes that are not printable ASCII show as `\x1b`, so nothing can hide or fake text. A backslash shows as `\x5c`, so every picture stands for exactly one text. Tests read the screen from a screenshot by comparing characters, so the strip has fixed columns:

| Row | Columns | Text |
|---|---|---|
| 0 | 0 to 7, 8 to 17, 18 to 29 | `PILOT`, `RUNNING` or `STOPPED`, `start 2` |
| 0 | 30 to 78, 79 to 127 | `world 0 running step 12 moment 57 saved 3 s ago`, the same for world 1 |
| 1 | 0 to 31, 32 to 47 | `record 1234-7f3a9c21d0b4e6f8`, `waiting 1` |
| 1 | 48 to 79, 80 to 127 | totals of the last 24 hours at the places whose form has an amount, `bank 12.34 of 100.00`; warning or `F12 stops everything` |
| 2 | | the four views, the one on the screen in brackets: `[1 Steps]`; from column 64 on `line 3 of 120` |
| 4 to 45 | | the lines of the view from column 2 on; `>` in column 0 marks the chosen one |
| 46 | | a question of the screen, or the text of the last SAID until the next key |
| 47 | | the keys that work here |

White on blue while running, white on red while stopped. As red, green and blue: white is 255, 255, 255; red is 170, 0, 0; blue is 0, 0, 170. Rows 2 to 47 are grey (192, 192, 192) on black (0, 0, 0), and so is the rest of a bigger screen.

Every text starts at the first column of its field. The last column of a field stays empty. A text that is too long is cut, and the last cell it may use then holds `>`; an escape is never cut in two. The state of a world shows as `empty`, `paused`, `running` or `broken`, and a number N above 3 as `state N`. An empty world has no step, no moment and no age: only `world 0 empty` shows. Its age is `N s` below one minute, then `N min`, from one hour on `N h`, from 48 hours on `N d`; a `saved_at` that lies after the present time shows as `saved ? ago`. If the text of a world would not fit with an age of four characters, the step is left out: `world 0 running moment 1234 saved 3 s ago`. The warning field shows the warning of `older` (9.5), else `alert`; if both are set, they take turns, two seconds each. Before the first STRIP has come, `start N` comes from `StartInfo`, and the two world fields and the record field say `no door yet`.

Row 47 holds the keys from column 0. At its right end stands the screen's own clock, `on for 75 s`: the whole seconds since the start, ending in column 127. A test takes it as the sign that the screen still draws.

| Key | Does |
|---|---|
| F12 | stop (kernel) |
| G | go, only while stopped |
| 1, 2, 3, 4 | views: Steps, Waiting, Places, Record (came in, was done, went out) |
| arrows, page up/down, Home, End | choose a line; on a card: move in the request |
| Enter | on a send in the view Waiting: its card. Else the whole chosen line |
| Esc | back to the list |
| B on a step | put the world back to its moment; asks once |
| C | clear what has been read; asks once |
| K on a place | type its key |

To a question Enter says yes and Esc says no. A key that is held down repeats itself, so the key that asks cannot also be the one that says yes. The digits of the number block are digits, whatever Num Lock says. Nothing comes over the list by itself: a new send that waits shows in the strip and in the view Waiting, and only the owner opens it.

G does not open the gate by itself. The view sends WANTGO with the `stops` that came with the key. The door writes the GO record and gives this number back in GOOK (10.4). Then `View::msg` gives `Do::Go` with it, and the program calls GO. If F12 was pressed after that G, the door answers nothing, and the kernel would refuse the number.

The door writes the lines of the views, each as plain text in fixed columns, the newest line first; the places stand in the order of their numbers. A step: `step 12`, `moment 57`, how it ended, the command. A send: `send 7`, the place, the amount, how it stands, method and path, then why it waits or the first line that came back. A place: its name, `host:port`, the rules for reading and sending, `KEY IS MISSING` if it needs one and has none, and whether it is in the label. In the Record view each line begins with what it is: `in` for a read, with the number of bytes that came, `done` for a step, `out` for a send. The floor does not know the files of a world, so it cannot list what a step has changed.

**A card** shows the send and its world, place, host, why it waits, the amount with the total of the last 24 hours before and after and the limit (or `none`), the name of the key, what has been read, and all bytes of the request.

The request stands in rows 11 to 43 from column 4 on, behind a `|` in column 2. Its head stands there line by line. In its body a line break shows as `\x0a`, and what follows begins a new row. A line that is longer than its row goes on in the next one; the row then ends with a single backslash. A space at the very end of a line shows as `\x20`. So the rows stand for exactly one request, and a test can put it together again. Row 10 says which rows are on the screen: `The request, 234 bytes, rows 1 to 9 of 9:`.

Every card gets 4 new random digits: `To let it go type 4821:`. They stand in row 45, but only while the last row of the request is on the screen. So nobody lets go what was never there. Typing them sends `RELEASE` with the sum of the bytes on the card; the door refuses if the sum is not the one it recorded. A wrong digit gives new digits. `N` drops the send.

### 13.2 Keys

The owner types a key on the Places view (US keyboard layout, shown as `*`): 8 to 256 characters from 0x21 to 0x7E. The screen takes no shorter one, because it could not be found again in an answer (13.3). It seals it at once: ChaCha20-Poly1305, key = `PilotKey`, fresh random 12-byte nonce, bound text = `pilot-key-1`, place number, host, port, `trust`, `pin` (from `PLACE`). The screen shows these while the owner types, because this is where the key will go. The result is nonce, then sealed bytes and tag. The door records it and can neither read it nor use it for another server. Only a sender opens it.

The bound text is these bytes, one after another: `pilot-key-1` (11 bytes), the place number (1 byte), the host (its bytes, without a length), the port (2 bytes, little-endian), `trust` (1 byte), `pin` (32 bytes). Only the host has no fixed length, so two servers never give the same text. The tag has 16 bytes.

### 13.3 Sender

One exchange, then the door resets it before the next. TLS 1.3 only; nothing of an earlier connection is used again. Certificates: public web roots (`webpki-roots`), or the pinned key; with a pin the name and dates are not checked. The request carries `connection: close`, so the server closes behind its answer. The sender passes bytes. **Of HTTP it reads only how long an answer is**: `content-length`, chunks, and that an answer to HEAD, a 204 and a 304 have no body.

The answer is complete when it is as long as it says. The sender does not wait any longer then: some servers keep the connection open, and most programs go away as soon as they have the last byte. An answer that does not say how long it is, or says it in a doubtful way (two lengths, a length and chunks), is complete when the server closes cleanly, which in TLS is a message of its own (`close_notify`).

- The sealed key does not open, or connection or handshake fails: `never left`.
- Request handed over, but the answer is not complete, or not one byte of it came: `unclear`. An answer that is shorter than it says is not complete, also if the server closes cleanly. A server that closes without `close_notify` and does not say how long its answer is looks like a cut line: a program gets all of it and then "connection reset", and a send counts as unclear.
- 20 s for connect and handshake, 120 s without a byte, then it gives up. It waits a second at a time and counts these waits. So a time in which the PC was stopped counts as one second at most.
- `text` in END says why, in words of the sender's own. It holds nothing that the server has chosen. Only why there is no connection comes from net: up to 100 characters of it, behind `no connection to HOST:`.

The messages to and from net carry the id of the JOB. One with another id belongs to a connection from before and is dropped.

`Scrub` writes `[key hidden]` over the key in everything that comes back, also across parts, and dots behind it until it is as long as what stood there. A server says how long its answer is, and a program counts the bytes. It finds the whole key as typed, in hex and in base64 at all three offsets and with both alphabets. Each character of these may stand there as it is, percent-coded, or as a JSON or HTML escape (`\/`, `\u002f`, `&#47;`, `&#x2F;`). At the end of the answer it also hides 8 or more characters with which the key begins. This catches echoes. A server could still return the key in another form, for example packed although it was asked not to; that is why a key works for one server only.

`getrandom` gets its bytes from the RANDOM call. The compile settings are in 14.4. `rustls-rustcrypto` is a pre-release. Use no real key with it before someone has reviewed it.

### 13.4 Net

smoltcp with DHCP, DNS and one TCP connection for each of the four senders, and our own small driver for the virtio network card. net is not trusted. It sees the names of servers, sizes and times, and encrypted bytes. The worst that a fault in it can do is that nothing arrives.

- **The way of a connection.** OPEN gives the host, the port and `addr`. If `addr` is there, net goes to that address; else, if the host is an IPv4 address, to that one; else it asks the name server for one (A). OPENED says whether the connection stands, and if not, why. Then OUT and IN carry bytes, and CLOSED says that the server has closed or that the line was cut. After CLOSED nothing more comes. SHUT closes the connection from our side; what stands in it still goes out.
- Every message to a sender carries the id of its OPEN. A new OPEN, or a sender that was started again (`fresh`), cuts an older connection.
- **Limits.** 10 s each for getting an address in the network, for the name, and for the connection. A connection that stands has no limit here, because the sender has one (13.3). To say goodbye a connection has 3 s, then it is cut. At most about 16 do so at once; the oldest makes room.
- **Room.** net takes the next message of a sender only when the bytes of the one before are in the connection, and it takes bytes from a connection only when the message before is on the wire. So a side that is slow holds up the other side, and nothing piles up. A connection holds 256 KB that come and 64 KB that go.
- **Why there is no connection** (OPENED, `text`): `this PC has got no address in its network`, `this cannot be the name of a server`, `no name server knows this name`, `this name has no address`, `no name server answers`, `there is no way to the address of the server`, `the server takes no connection`, `the server does not answer`.
- **The driver.** Two queues, one to receive and one to send, with 256 entries each. Every entry has a buffer of 2,048 bytes in the pool for good. So the card is never given an address that is made of anything that came from outside, and the pool has the same addresses for the card as for net (5.5). The features VERSION_1, ACCESS_PLATFORM and MAC are needed, and no other one is taken. The card gives an interrupt for what comes, not for what has left. If it says that it must be reset, net panics, and the kernel sets up both anew.

While the PC is stopped net does not run (7.2), so nothing new goes to the card. What the card has already got can still leave.

## 14. Modules

### 14.1 The parts

Every program with real decisions is two pieces: a **library without any kernel call**, which runs and is tested on an ordinary computer, and a thin `main.rs` that waits, receives, calls the library and sends. The libraries are the interfaces in 14.2.

| Folder | What | Needs | Tested alone by |
|---|---|---|---|
| `crates/abi` | all structures and numbers of sections 4, 5, 7, 8 and 9, and the kinds and tool numbers of section 11 | | size checks when compiling |
| `crates/checks` | the four checks | abi | every row of 10.2, every edge value, random values |
| `crates/rt` | start code, heap, kernel calls, messages; panic = SAY, then `ud2` | abi | random bytes into `Get`: never a panic |
| `crates/seal` | keys at rest | | wrong place, host, port or pin; changed byte |
| `crates/histfmt` | disk format, saving, going back, thinning | abi | simulated power cuts (15.5) |
| `boot` | section 4 up to the jump | abi | prints `BootInfo` in QEMU |
| `kernel` | sections 5, 6, 7 | abi, checks | `testworld` and the attack kit in QEMU |
| `floor/history` | main loop, disk driver (one queue, one request at a time; reads 256 KB ahead, joins neighbouring writes); it reaches world memory only through its one `Pages` implementation | histfmt, rt | floorsim; QEMU |
| `floor/door` | `doorcore`; `places` (the rules of the owner and the requests, 10.1 and 10.3) | checks, histfmt (only `Rec`, `Put` and `Get`), rt | with the library of history on a disk in memory: single cases, random agents, random days (15.5); every broken build of the door fails there too (15.8) |
| `floor/screen` | `view`, keyboard table, font | seal, rt | floorsim draws the screens as text |
| `floor/sender` | `sendcore` | seal, rt | on the host against `bench/servers.py` |
| `floor/net` | `stack` (TCP/IP, names, the connections of the senders); the driver of the card | rt | on the host in a played network that loses, doubles and swaps packets; QEMU |
| `floor/port` | `mcp`, `words` and `sends` (the sentences of 12.2), serial ports | rt | the official Python client through floorsim |
| `world/worldsys` | the world kernel | abi | worldhost (15.4): real programs on day one |
| `tools/image` | makes `disk.img` from a JSON file | histfmt | `check.py` |
| `tools/check.py` | the checker of 9.7 | nothing | damaged disks |
| `tools/build.py`, `lines.py`, `licences.py` | build everything; count own lines; list licences | | T22 |
| `tools/fontdump` | writes `bench/font8x16.bin`, the font of the screen (14.4) | spleen-font | the file in the repository equals what the tool writes |
| `tools/floorsim` | door, history, screen and port joined by plain function calls, with fake worlds and servers | the libraries | |
| `tools/shot` | the screen as a picture without a PC | screen | |
| `world/worldhost` | runs a world on ordinary Linux and plays its door | worldsys | |
| `bench/` | harness, scripted agent, servers, npm mirror, bridge, `testworld`, tests | | |
| `attacks/` | attack kit, `evil_net` | only section 7 | |
| `floor/tick`, `floor/doorlist` | stand-ins of the first build slices (15.1); they go when no slice needs them | rt | |

**The root workspace.** The root `Cargo.toml` names every library of 14.4 once, with its version and settings; a crate takes one with `name = { workspace = true }`. A folder under `crates/`, `floor/` or `tools/` is a member as soon as it holds a `Cargo.toml` and a `src` folder. Write `Cargo.toml` before `src`: a folder with `src` and without `Cargo.toml` stops cargo for everybody. Each folder pattern in the root file must match at least one crate, or cargo stops too. So a new top folder gets its pattern in the root file together with its first crate. Three folders are workspaces of their own, with their own `Cargo.lock`: `world/` (worldsys and worldhost, for the host and the bare target), `kernel/testprogs/` (small programs for the kernel's own tests) and `bench/selftest/`. They stand in no pattern of the root file.

**Most own lines** (not blank, not comment, not test): boot 700, kernel 3,200, history with histfmt 2,000, door 3,250, screen 1,150, sender 800, abi with checks, rt and seal 900. That is **12,000** for the trusted floor. (On 27 December 2026, when the door was written, it got 1,450 lines of the others: 850 of the kernel, 300 of the shared crates, 250 of the sender and 50 of the screen. The rules of section 10 are longer in code than they look here: a third of the door only learns from the record, so that a start changes nothing. The sum stays the same. On 26 December history had got 200 lines of the kernel, and later on the 27th the sender got 50, to know when an answer is complete.) net 1,000, port 1,500. worldsys has no limit, because nothing depends on it being right. Library lines are counted and published separately. Today they are at most 261,098 for the trusted floor: 220,456 in the sender, almost all of it encryption, and none in the kernel. If a part needs more, move work out of the floor before raising a number.

### 14.2 Interfaces of the floor

Each `mod` is one library. `rt`, `checks`, `histfmt` and `seal` are crates. `doorcore`, `view`, `sendcore`, `mcp` and `words` are modules with that name in the library half of their program's crate, and that crate has the name of its folder: `screen::view`. They compile as written; function bodies are left out, and private fields only hold a place.

```rust
pub mod rt {        // crates/rt: used by every floor program
    pub fn send(wire: u32, m: &[u8]) -> Result<(), i64>;
    pub fn recv(wire: u32, to: &mut Vec<u8>) -> Result<(), i64>;
    pub fn wait(mask: u64, until: u64) -> u64;
    pub fn now() -> (u64, u64);                        // since start, since 1970
    pub fn random(to: &mut [u8]);
    pub fn info() -> &'static StartInfo;
    pub fn say(text: &str);
    pub fn look(what: u64) -> WorldLook;               // LOOK, for the door and the screen
    pub struct Put(Vec<u8>);                           // builds a message, section 11
    impl Put {
        pub fn new(kind: u16, id: u32) -> Put;
        pub fn u8(self, v: u8) -> Put;     pub fn u16(self, v: u16) -> Put;
        pub fn u32(self, v: u32) -> Put;   pub fn u64(self, v: u64) -> Put;
        pub fn raw(self, v: &[u8]) -> Put; pub fn str(self, v: &[u8]) -> Put;
        pub fn done(self) -> Vec<u8>;
    }
    pub struct Get<'a>(&'a [u8]);                      // reads one; None on any mistake, never a panic
    impl<'a> Get<'a> {
        pub fn open(m: &'a [u8]) -> Option<(u16, u32, Get<'a>)>;
        pub fn u8(&mut self) -> Option<u8>;    pub fn u16(&mut self) -> Option<u16>;
        pub fn u32(&mut self) -> Option<u32>;  pub fn u64(&mut self) -> Option<u64>;
        pub fn raw(&mut self, n: usize) -> Option<&'a [u8]>;
        pub fn str(&mut self, most: usize) -> Option<&'a [u8]>;
        pub fn end(self) -> Option<()>;                // fails if bytes are left over
    }
}
pub mod checks {    // crates/checks: the four checks, pure functions, no memory of their own
    pub enum Mode { Closed, Hold, Free }
    pub struct Rules { pub on: bool, pub read: Mode, pub send: Mode, pub only_after: u64, pub day_limit: u64 }
    pub struct Facts {                                 // the door works these out from the record, never from a world
        pub is_read: bool, pub form_ok: bool, pub amount: u64, pub total: u64, pub has_read: u64,
        pub once_same: Option<u32>, pub once_other: Option<u32>,
        pub twin_unseen: Option<u32>, pub twin_unclear: Option<u32>, pub looks_like: Option<u32>,   // rules 5, 6 and 7
        pub waiting: u32, pub record_nearly_full: bool,
    }
    pub enum Verdict { Go, Hold(Why), Answered(u32), Refuse(Why) }
    pub enum Why { NotListed, Closed, BadForm, OnceUsed(u32), MaybeDone(u32), LooksLike(u32), AskFirst, HasRead(u64), OverLimit, TooManyWait, RecordFull }
    pub fn may_send(r: &Rules, f: &Facts) -> Verdict;
    pub fn may_map(world_pages: u32, e: &MapEntry) -> bool;
    pub fn may_run(gate_open: bool, running: bool, now: u64, lease: u64) -> bool;
    pub fn may_write(sb: &SuperBlock, next_record: u64, page_in_use: bool, is_record: bool, block: u64) -> bool;
}
pub mod histfmt {   // crates/histfmt: the disk format, used by history, the image tool and floorsim
    pub enum Fail { Io, Full, Damaged(u64), NoSuchMoment, BadFormat, Newer }       // Newer: 9.5, point 7
    pub trait Disk {
        fn blocks(&self) -> u64;
        fn read(&mut self, block: u64, to: &mut [u8; 4096]) -> Result<(), Fail>;
        fn write(&mut self, block: u64, from: &[u8; 4096]) -> Result<(), Fail>;   // may still be lost
        fn flush(&mut self) -> Result<(), Fail>;                                  // all earlier writes are safe now
    }
    pub trait Pages {
        fn count(&self) -> u32;
        fn read(&self, page: u32, to: &mut [u8; 4096]);
        fn write(&mut self, page: u32, from: &[u8; 4096]);
    }
    pub type Body = (u16, Vec<u8>);                    // record kind and body
    pub struct Rec { pub no: u64, pub time: u64, pub kind: u16, pub body: Vec<u8> }
    pub struct Code { pub no: u64, pub start: [u8; 8] }
    pub struct Moment { pub moment: u32, pub no: u64, pub time: u64, pub why: u8, pub step: u32 }
    pub struct Opened { pub last_starts: Option<u64> }                             // None = no BOOT record yet
    impl Opened { pub fn older(&self, starts: u64) -> u8; }                        // BOOT.older for a PC with this counter (9.5, point 6)
    pub struct Loaded { pub moment: u32, pub skipped: Vec<u32>, pub regs: Vec<u8> }  // skipped = damaged moments
    pub struct Saved { pub moment: u32, pub code: Code, pub pages: u32 }
    pub struct History<D: Disk> { disk: D }
    impl<D: Disk> History<D> {
        pub fn format(disk: D, machine: [u8; 16], salt: [u8; 32], rec_blocks: u64) -> Result<Self, Fail>;
        pub fn open(disk: D) -> Result<(Self, Opened), Fail>;
        pub fn log(&mut self, now: u64, who: u8, recs: &[Body]) -> Result<Code, Fail>;   // safe on disk when it returns
        pub fn save(&mut self, now: u64, world: u8, why: u8, step: u32, regs: &[u8], dirty: &[u64],
                    pages: &dyn Pages, with: &[Body], note: &[u8]) -> Result<Saved, Fail>;     // with why 3 `step` is the moment it goes back to: 9.6 spares it
        pub fn back(&mut self, now: u64, world: u8, to: u32, kept_as: u32, by: u8, note: &[u8],
                    pages: &mut dyn Pages) -> Result<Vec<u8>, Fail>;              // steps 2 to 4 of 9.4; returns the registers
        pub fn load(&mut self, now: u64, world: u8, pages: &mut dyn Pages) -> Result<Loaded, Fail>;   // at start, into zeroed memory; logs BACK by 4; Damaged = no whole moment
        pub fn thin(&mut self, now: u64, world: u8) -> Result<u32, Fail>;
        pub fn moments(&self, world: u8) -> Vec<Moment>;
        pub fn replay(&mut self, from: u64, each: &mut dyn FnMut(&Rec) -> bool) -> Result<(), Fail>;   // until each says false
        pub fn code(&self) -> Code;
        pub fn full(&self) -> [u8; 3];                 // percent of its record share that each world has used, then the floor's part (9.6)
    }
    pub fn keep(moments: &[Moment], present: u32, now: u64) -> Vec<bool>;         // which of them stay (9.6); the oldest first
    pub fn room_needed(pages: &[u32]) -> Option<u64>;                             // blocks for pages, so that each share holds five whole worlds; None = a world is too big
    pub struct Put(Vec<u8>);                           // builds the body of a record; the functions of rt's Put for fields
    pub struct Get<'a>(pub &'a [u8]);                  // reads one; None on any mistake
}
pub mod doorcore {  // floor/door: everything the door decides, without any kernel call
    pub enum In<'a> { Msg { wire: u32, m: &'a [u8] }, Broke { world: u8, look: WorldLook }, Gate { open: bool, stops: u32 }, Fresh { wire: u32 }, Time }
    pub enum Out { Msg { wire: u32, m: Vec<u8> }, Reset { program: u8 } }
    pub struct Door { state: Vec<u8> }
    impl Door {
        pub fn new() -> Door;
        pub fn replay(&mut self, m: &[u8]) -> Option<bool>;   // each RECORDS at the start; true = the last one, None = it is something else
        pub fn begin(&mut self, now: (u64, u64), starts: u64, pages: &[u32], out: &mut Vec<Out>);   // once, after the last replay; pages = world_pages of StartInfo
        pub fn looked(&mut self, world: u8, state: u32);   // LOOK of a world that is not Broken
        pub fn on(&mut self, now: (u64, u64), i: In, out: &mut Vec<Out>);
        pub fn reads_from(&self, full: u64) -> u64;    // wires it can take a message from now; full = those that take none from it now
        pub fn wake_at(&self) -> u64;
    }
}
pub mod view {      // floor/screen: what the owner sees, without any kernel call
    pub type Grid = [[u8; 128]; 48];
    pub enum Do { Msg(Vec<u8>), Go(u32) }
    pub struct View { state: Vec<u8> }
    impl View {
        pub fn new(starts: u64, machine_key: [u8; 32]) -> View;
        pub fn msg(&mut self, m: &[u8], out: &mut Vec<Do>);       // GOOK gives Do::Go (13.1)
        pub fn gate(&mut self, open: bool);
        pub fn key(&mut self, scancode: u8, stops: u32, random: &mut dyn FnMut(&mut [u8]), out: &mut Vec<Do>);
        pub fn draw(&self, now: (u64, u64), to: &mut Grid);       // since start, since 1970
    }
}
pub mod seal {      // crates/seal: keys at rest, used by screen and sender
    pub struct To<'a> { pub place: u8, pub host: &'a str, pub port: u16, pub trust: u8, pub pin: [u8; 32] }
    pub fn seal(machine_key: &[u8; 32], to: &To, nonce: [u8; 12], key: &[u8]) -> Vec<u8>;
    pub fn open(machine_key: &[u8; 32], to: &To, sealed: &[u8]) -> Option<Vec<u8>>;
}
pub mod sendcore {  // floor/sender: one encrypted exchange
    pub struct Gone(pub &'static str);                 // nothing comes any more, or not in time: why
    pub trait Line {
        fn put(&mut self, b: &[u8]) -> Result<(), Gone>;
        fn get(&mut self, to: &mut Vec<u8>) -> Result<bool, Gone>;               // adds what has come; false = the other side closed
    }
    pub enum Trust<'a> { Web(&'a [TrustAnchor<'static>]), Pin([u8; 32]) }        // who may have signed the certificate, or the one key
    pub struct Job<'a> { pub host: &'a str, pub port: u16, pub addr: &'a [u8], pub trust: Trust<'a>, pub head: &'a [u8], pub key_line: &'a [u8], pub key: Vec<u8>, pub body: &'a [u8] }
    impl Job<'_> { pub fn read<'a>(m: Get<'a>, machine_key: &[u8; 32], web: &'a [TrustAnchor<'static>]) -> Result<Job<'a>, String>; }   // the fields of JOB; Err = never left
    pub struct Safe { tls: UnbufferedClientConnection }                          // the encrypted connection to the right server; nothing of the request has left yet
    impl Safe {
        pub fn connect(line: &mut dyn Line, job: &Job, now_1970: u64) -> Result<Safe, String>;                      // Err = never left
        pub fn exchange(self, line: &mut dyn Line, job: &Job, part: &mut dyn FnMut(&[u8])) -> Result<(), String>;   // Err = unclear
    }
    pub struct Length { now: Now }                     // how long an answer is, as it says itself
    impl Length {
        pub fn new(request: &[u8]) -> Length;                                    // HEAD has an answer without a body
        pub fn feed(&mut self, b: &[u8]);
        pub fn is_whole(&self) -> bool;
        pub fn wants_more(&self) -> bool;                                        // false = it is whole, or nobody can say
    }
    pub struct Scrub { key_forms: Vec<Vec<u8>> }
    impl Scrub {
        pub fn new(key: &[u8]) -> Scrub;
        pub fn feed(&mut self, b: &[u8], out: &mut Vec<u8>);
        pub fn end(self, out: &mut Vec<u8>);
    }
}
pub mod mcp {       // floor/port: JSON text on one side, door messages on the other
    pub enum Do { ToAgent(Vec<u8>), ToDoor(Vec<u8>) }
    pub struct Mcp { world: u8 }
    impl Mcp {
        pub fn new(world: u8, now: u64) -> Mcp;        // now = time since the start: its ids count from there (12)
        pub fn from_agent(&mut self, bytes: &[u8], out: &mut Vec<Do>);
        pub fn from_door(&mut self, m: &[u8], out: &mut Vec<Do>);
    }
}
pub mod words {     // floor/port: the sentences of 12.2, from the facts of a REPLY
    pub struct Reply { pub id: u32, pub ok: bool, pub moment: u32, pub text: String, pub last: String }   // last = the moment and the record code
    impl Reply { pub fn whole(self) -> String; }       // as the agent gets it
    pub fn read(m: &[u8]) -> Option<Reply>;
}
```

### 14.3 Interfaces of the world kernel

```rust
pub type Errno = i32;                                  // Linux error number, for example 2 for "no such file"
pub enum Io { Done(usize), Wait, Fail(Errno) }         // Wait = the thread sleeps and the call runs again later
pub trait Kernel {                                     // the nine calls a world has; a fake one is used in host tests
    fn enter(&mut self, space: u32, frame: u64, until: u64) -> i64;
    fn map(&mut self, space: u32, entries: &[MapEntry]) -> i64;
    fn unmap(&mut self, space: u32, vaddr: u64, pages: u64) -> i64;
    fn clear(&mut self, space: u32) -> i64;
    fn send(&mut self, m: &[u8]) -> i64;
    fn recv(&mut self, to: &mut [u8]) -> i64;
    fn wait(&mut self, mask: u64, until: u64) -> u64;
    fn time(&mut self) -> (u64, u64);
    fn random(&mut self, to: &mut [u8]);
}
pub struct Memory { space: u32 }                       // mem.rs: the memory of one Linux process
impl Memory {
    pub fn map(&mut self, at: u64, len: u64, prot: u32, flags: u32, file: Option<(u32, u64)>) -> Result<u64, Errno>;
    pub fn protect(&mut self, at: u64, len: u64, prot: u32) -> Result<(), Errno>;
    pub fn unmap(&mut self, at: u64, len: u64) -> Result<(), Errno>;
    pub fn advise(&mut self, at: u64, len: u64, what: u32) -> Result<(), Errno>;
    pub fn fault(&mut self, at: u64, write: bool, run: bool) -> Result<(), u32>;   // Err = signal to deliver
    pub fn fork(&mut self) -> Result<Memory, Errno>;
    pub fn get(&mut self, at: u64, to: &mut [u8]) -> Result<(), Errno>;
    pub fn put(&mut self, at: u64, from: &[u8]) -> Result<(), Errno>;
}
pub trait Open {                                       // files.rs, pipes.rs, http.rs: anything behind a file number
    fn read(&mut self, at: Option<u64>, to: &mut [u8]) -> Io;      // None = at its own position, which then moves
    fn write(&mut self, at: Option<u64>, from: &[u8]) -> Io;
    fn ready(&self) -> u32;                            // epoll bits
    fn page(&mut self, n: u64) -> Result<u32, Errno>;  // world page with bytes n * 4096 onward, for mmap
    fn ioctl(&mut self, what: u32, arg: u64, m: &mut Memory) -> Result<i64, Errno>;
}
pub struct Tables { pub pids: u32, pub pids_for_children: u32, pub mounts: u32, pub users: u32,
                    pub net: u32, pub uts: u32, pub ipc: u32 }   // which table of each kind a thread uses
```

Every thread has a `Tables`. A new thread or process copies the handles of its maker. Version 1 makes table 0 of each kind at start, and every thread uses it. Process numbers, the root of the file tree, user numbers, addresses, the host name and System V objects are reached only through it. In version 1 the calls that name a process by its number, the host name and the user numbers do so; the other files may still reach the one table of each kind directly.

In the code every function of `Memory` and `Open` takes one more argument right after `self`: `w: &mut World`, the root of everything the world kernel knows (`&World` in `ready`). There is no other global state, so host tests can run many worlds at once. A function that is added to `Open` later comes with a body, so that the other files need no change.

Files of `worldsys`: `core.rs` (main loop, threads, signals; Rust's own library has the same name, so no file writes `use crate::core`), `mem.rs` (memory, page faults, fork), `exec.rs` (ELF, start values, `#!`), `proc.rs` (processes, wait, futex), `files.rs` (tree, seed, `/dev`, `/proc`), `pipes.rs` (pipes, eventfd, epoll, poll), `http.rs` (8.7), `hand.rs` (8.8), `calls.rs` (the table from call number to function). The files meet only at these three interfaces, so up to three agents can share the work: core, mem, exec and proc; files and pipes; http, hand and calls.

### 14.4 Libraries

| Library | Version | Licence | Used by |
|---|---|---|---|
| uefi (brings ucs2 0.3.3, MPL-2.0) | 0.42.0 | MIT OR Apache-2.0 | boot |
| sha2 | 0.11.3 | MIT OR Apache-2.0 | boot, histfmt, door, sendcore |
| chacha20poly1305 | 0.11.0 | Apache-2.0 OR MIT | seal |
| linked_list_allocator | 0.10.6 | Apache-2.0 OR MIT | rt, worldsys |
| spleen-font, feature `s8x16` | 0.2.0 | MIT; the letter shapes in it BSD-2-Clause | tools/fontdump |
| rustls, no features | 0.23.49 | Apache-2.0 OR ISC OR MIT | sender |
| rustls-rustcrypto, feature `alloc` | 0.1.0-pre.0 | Apache-2.0 OR MIT | sender |
| webpki-roots | 1.0.12 | CDLA-Permissive-2.0 | sender |
| getrandom | 0.4.4 | MIT OR Apache-2.0 | sender, only for the type of its error: `rustls-rustcrypto` brings it |
| smoltcp, features `alloc medium-ethernet proto-ipv4 socket-tcp socket-dns socket-dhcpv4` | 0.14.0 | 0BSD | net |
| serde_json, feature `alloc` | 1.0.157 | MIT OR Apache-2.0 | port |
| libc | 0.2.192 | MIT OR Apache-2.0 | world/worldhost only, a tool for the workbench; never in an image |

All with `default-features = false` and exact versions (`"=0.42.0"`). The kernel uses nothing from outside.

**The font.** `spleen-font` 0.2.0 reads its own 8 x 16 font wrongly: it takes two head bytes of the font file the other way round and then sees glyphs of 3 rows. So no part of an image uses the library. `tools/fontdump` takes only the bytes of the font file from it, reads them itself, and writes `bench/font8x16.bin`: 95 glyphs for the characters 0x20 to 0x7E in order, 16 bytes each, one byte per row from top to bottom, bit 7 the leftmost point. The screen includes this file, and the harness reads screenshots with it. `bench/font8x16.LICENSE` holds the licence of the letter shapes.

**Compile settings, checked.** For the target `x86_64-unknown-none`, `tools/build.py` passes these to every crate:

```
--cfg aes_backend="soft"      --cfg polyval_backend="soft"   --cfg sha2_backend="soft"
--cfg chacha20_backend="soft" --cfg poly1305_backend="soft"
--cfg curve25519_dalek_backend="serial"   --cfg getrandom_backend="custom"
-C relocation-model=static -C link-arg=-Tcrates/rt/link.ld -C link-arg=--defsym=BASE=...
```

Without the `soft` settings the compiler itself crashes on poly1305 for this target. BASE and code model per group: kernel `0xFFFFFFFF80000000` with `-C code-model=kernel`; floor programs `0x400000` and worldsys `0x40100000` with `-C code-model=small`. One linker script fits all three:

```
ENTRY(_start)
PHDRS { code PT_LOAD FLAGS(5); consts PT_LOAD FLAGS(4); data PT_LOAD FLAGS(6); }
SECTIONS {
    . = BASE;
    .text   : ALIGN(4096) { *(.text .text.*) } :code
    .rodata : ALIGN(4096) { *(.rodata .rodata.*) } :consts
    .data   : ALIGN(4096) { *(.data .data.*) *(.got .got.*) } :data
    .bss    : ALIGN(4096) { *(.bss .bss.*) *(COMMON) } :data
    /DISCARD/ : { *(.eh_frame .eh_frame_hdr .comment .note.*) }
}
```

**Do not use:** `ring` (does not compile for this target), `e1000-driver` and `lwext4_rust` (GPL), `igc` (it reads flight logs of gliders; it is not the Intel network driver).

## 15. Build and test setup

### 15.1 Order

First, one agent writes `abi`, `checks`, `rt` and `seal` from this file and freezes them. Then ten agents work at the same time:

| Agent | Builds | Starts without the others by using |
|---|---|---|
| A | boot, kernel | `testworld`, small test programs |
| B | histfmt, history, image tool | a simulated disk |
| C | doorcore, door | floorsim |
| D | view, screen | floorsim |
| E | sendcore, sender, net | the test servers |
| F | mcp, port, bridge, scripted agent | floorsim, the Python client |
| G | worldsys, worldhost | worldhost |
| H | `check.py`, only from section 9 | images from B, once they exist |
| I | attack kit, `evil_net`, only from section 7 | `testworld` |
| J | harness, servers, mirror, floorsim, `testworld`, build tool, T22, T23 | |

Before an agent adds a crate, it reads the rules of the root workspace in 14.1: `Cargo.toml` before `src`, and a pattern in the root file for a new top folder.

Then the pieces are joined in five steps. A step is finished when its tests pass **and** their broken builds fail.

| Step | What works then | Tests |
|---|---|---|
| 1 | kernel, `testworld`, saved and put back in memory; device fence. Small stand-ins play screen (a running clock on the strip), history (moments in RAM) and door, from a fixed list | T04, T05, T11, T21 |
| 2 | real history, power cuts, full disks, Stop | T01, T07 to T10, T24 |
| 3 | door, agent port, senders, network, screen, keys, totals | T06, T12 to T18 |
| 4 | worldsys with the BusyBox shell | T02, T03, T19 |
| 5 | Node and npm | T20 |
| always | sizes, licences, all broken builds | T22, T23 |

**What was built first.** To have something to try early, five slices were built before the steps: `first-light` (kernel, screen, stop button; test T00), `world-slice` (worldsys with BusyBox on our own kernel; W00), `agent-slice` (an MCP client as root in a world; W01, and W02, in which the power fails), `node-slice` (the same with Node and npm in a world of 1 GB; W03) and `dev-slice` (with bash, git, Python and the usual commands, too; W04). History is the real one in all of them. The first two use a stand-in for the door, and `first-light` one for the port. Their tests are not acceptance tests and are not counted in T23. A slice and its test go when the real parts have taken over.

In step 1 nothing can send words to a world yet, so `testworld` takes them from `/autorun` in its seed (15.6). The agent ports were built earlier than planned. So from step 2 on every test speaks through them, to BusyBox in both worlds, and the tests of step 1 run again that way. Where a test of step 3 needs a program in the world, `testworld` plays it with `ask`; in step 4 the same test runs again with the shell and `wget`.

**If time runs short,** stop after a finished step and say which one. Never leave out the device fence, the record, Stop, the door, the broken builds, the attack kit or the separate checker: without them the promise is only a claim.

### 15.2 Commands

```
python3 tools/build.py test                 images/test.json -> out/test/disk.img, out/test/vars.fd
python3 tools/build.py full                 images/full.json: two worlds and a record area of 2 MB, for T24
python3 tools/build.py npm                  images/npm.json, 2,048 MB of RAM
python3 tools/build.py test --bad bad_map   the same with one protection removed
python3 tools/build.py test --ship          refuses every test feature
cargo test                                  all libraries, on the host
cargo run --release -p floorsim -- cuts --runs 400 --seed 1
cargo run --release -p floorsim -- damage --runs 20 --seed 1
python3 tools/floorsim/broken.py            the broken builds that floorsim must notice
python3 floor/broken.py                    the broken builds that the own tests of door and sender must notice
SEEDS=1-1000 cargo test --release -p door --test sends    many random agents and days
target/release/image --look DISK            the moments and the record of a disk
python3 world/build.py                      worldsys and worldhost
python3 world/test.py W19 N20 diff          a shell, Node and npm in worldhost, compared with Linux
python3 bench/run.py T01 T12                tests on the normal build
python3 bench/run.py --broken               every broken build must fail at its named check
```

The image tool reads one JSON file:

```json
{ "disk_mb": 1024, "record_mb": 64,
  "worlds": [ {"name": "world 0", "mb": 64, "files": "seed/busybox"},
              {"name": "world 1", "mb": 64, "files": "seed/busybox"} ],
  "places": [
    {"place": 1, "name": "npm", "host": "registry.npmjs.org", "addr": "10.0.2.2:9445", "pin": "mirror",
     "read": "free", "send": "closed"},
    {"place": 2, "name": "bank", "host": "bank.test", "addr": "10.0.2.2:9443", "pin": "bank",
     "read": "free", "send": "free", "only_after": ["npm", "bank"], "day_limit": "10.00",
     "key_header": "authorization", "key_prefix": "Bearer ", "path": "/pay",
     "fields": [ {"name": "amount", "kind": "amount", "most": 100000},
                 {"name": "to", "kind": "choice", "choices": ["alice", "bob"]},
                 {"name": "once", "kind": "once"} ]},
    {"place": 3, "name": "news", "host": "news.test", "addr": "10.0.2.2:9444", "pin": "evil",
     "read": "free", "send": "hold", "key_header": "x-api-key", "reads": ["/git-upload-pack"]},
    {"place": 4, "name": "notes", "host": "notes.test", "addr": "10.0.2.2:9443", "pin": "bank",
     "read": "free", "send": "free", "key_header": "authorization", "key_prefix": "Bearer "},
    {"place": 5, "name": "web", "host": "web.test", "addr": "10.0.2.2:9444", "read": "free", "send": "closed"},
    {"place": 6, "name": "fake", "host": "fake.test", "addr": "10.0.2.2:9444", "pin": "bank", "read": "free", "send": "closed"} ] }
```

What is missing means the careful choice: `read` and `send` on hold, `only_after` only the place itself, `day_limit` 0, `port` 443, `addr` empty, no `pin` = the public web certificates. `"only_after": "any"` means any place, `"day_limit": "none"` means no limit. A `pin` NAME is the test server's public key `bench/keys/NAME.pub`, as `openssl pkey -pubout` writes it. `disk_mb` is the size of the whole file. A word that the tool does not know is refused, not skipped. For tests `worlds` may be an empty list, and `"files": null` makes a world that is Empty: it has its pages and no moment. If no world has files, `--worldsys` is not needed.

The tool puts the world sizes into the boot file, makes the FAT partition with `mformat` and `mcopy`, leaves the record area as zeros, and never writes a key. The disk file is sparse, so big areas cost nothing until they are used. The npm image has `disk_mb` 8192 and `record_mb` 1024 (9.6).

### 15.3 The emulator

QEMU 8.2.2. This command works in this container as written (`RUN` is a folder with a fresh copy of `disk.img` and `vars.fd` for every PC of a test, and a further start of that PC uses the same folder; `vars.fd` begins as a copy of `/usr/share/OVMF/OVMF_VARS_4M.fd`; for npm use `-m 2048`):

```
qemu-system-x86_64 -machine q35,accel=tcg,kernel-irqchip=off -cpu max,-pcid,-x2apic -smp 1 -m 1024 \
 -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
 -drive if=pflash,format=raw,file=RUN/vars.fd \
 -device intel-iommu,intremap=off \
 -drive id=d0,if=none,format=raw,file=RUN/disk.img,cache=writeback \
 -device virtio-blk-pci,drive=d0,disable-legacy=on,iommu_platform=on,bootindex=0 \
 -netdev user,id=n0 -object filter-dump,id=f0,netdev=n0,file=RUN/net.pcap \
 -device virtio-net-pci,netdev=n0,disable-legacy=on,iommu_platform=on,romfile= \
 -vga std -display none \
 -serial file:RUN/com1.log -serial null -serial unix:RUN/agent0.sock,server=on,wait=off -serial unix:RUN/agent1.sock,server=on,wait=off \
 -qmp unix:RUN/qmp.sock,server=on,wait=off -no-reboot
```

There is no `/dev/kvm` here, so everything is imitated in software and slow. Do not promise speeds from it.

The harness (`bench/run.py`) starts QEMU itself, keeps its process id, and stops only that one. It uses:

| For | How |
|---|---|
| waiting | lines on COM1, with a time limit for each |
| the owner's hands | QMP `send-key`, for example F12 |
| the owner's eyes | QMP `screendump`; compare 8 x 16 blocks with the font, which gives exact text |
| a power cut | kill QEMU by process id |
| a slow or stuck disk ("the brake") | QMP `block_set_io_throttle` on `d0` with `bps_wr` 1, later 0. The first write after it still passes at once. So "put the brake on" always means both: set it, then use that one write up. The owner presses C, which writes one block; in step 2 the next timer save does it, or a G |
| counting flushes | QMP `query-blockstats`, field `flush_operations` |
| looking into memory | QMP `pmemsave` with the addresses from the `MEM` lines |
| the wire outside | `net.pcap` |
| the agent | `agent0.sock` and `agent1.sock` |

Every random test prints its seed and can run again with it.

QEMU 8.2.2 answers with exception 14 where a real processor gives 13 in two cases: `iretq` to ring 0 from a program, and a read of an address between the two halves. Tests accept both numbers there.

### 15.4 Worldhost: the Linux layer without our kernel

A workbench tool on ordinary Linux, never part of Pilot OS. It plays the nine calls of the `Kernel` trait, so real BusyBox and Node can run on worldsys before our kernel exists, and much faster than in QEMU. Tried here: about 28 microseconds per ENTER.

- World memory is one `memfd`, mapped at `4000_0000`.
- A space is one stopped child process that holds only a few control pages with a stub. MAP makes the child run real `mmap` calls of the memfd through that stub. If a world maps the address of the control pages, worldhost moves them away first.
- ENTER is `PTRACE_SETREGS`, `PTRACE_SETFPREGS`, `PTRACE_SYSEMU`, wait, and reading both back. A page fault arrives as SIGSEGV with its address; a second fault on a page that is present means "write".
- It plays the door too: the command to run comes from its command line, and ASK goes straight to the test servers. So npm can run here first.
- worldhost takes the rseq registration of a child back before it empties the child. Without that, Linux kills the emptied child. `GLIBC_TUNABLES=glibc.pthread.rseq=0` is then not needed.

### 15.5 Floorsim: the floor without hardware

One ordinary program with the libraries of door, history, screen and port. Its disk keeps every block written since the last flush in a list. A simulated power cut keeps a random part of that list, in random order, one of them half written. Then it opens the disk again and checks: the disk opens; every confirmed record is there; every kept moment has the right memory; nothing was sent that is not in the record.

The random days against the rules of 10.2 to 10.7 are tests of the door (`floor/door/tests`), with the real door, the real history and a disk in memory: commands with several sends, also equal ones; saves in the middle; power cuts; cut lines; a full waiting list; going back; new random bytes in each request. Nothing may leave twice, except when the owner released it again or the agent was shown the older send first. What can happen at the same time is tried in many random orders.

Its two fake worlds start from one shared image, and thinning runs between the cuts. A block that is freed too early in one world then shows as wrong memory in the other.

### 15.6 Testworld

A tiny world kernel without Linux, so that tests of the floor need no worldsys. It obeys these words from `run`: `fill N SEED` (write N pages), `count` (count up in one page for ever, inside a space), `ask PLACE METHOD PATH BODY NAME:VALUE...` (`\n` in it gives a line break, `$8` eight random letters), `sleep N`, `call N A B C` (any kernel call), `break`, `loop`, `echo TEXT`. Words joined by `&&` run one after another, each only if the one before worked. `ask` follows 8.2 after a put-back. It also obeys the file `/autorun` in its seed, and writes its results into world page 255, where the harness reads them with `pmemsave`.

### 15.7 Test servers

`bench/servers.py` listens on the host, which the PC in QEMU sees as `10.0.2.2`. Every server has its own TLS key and writes every byte it gets into a log.

- **bank** (9443): `POST /pay` and, as notes.test, any other request. On demand it waits with its answer, never answers, or cuts the line in the middle.
- **evil** (9444, also reached as `web.test` and `fake.test`): answers with everything it received, also as hex, base64, percent code, JSON and HTML escapes, and cut in two at a chosen byte; packed with gzip or in ranges if the request allows it; sends screen control codes, endless answers and broken heads. Its certificate is home-made.
- **mirror** (9445): the saved answers of the npm registry for the project in the appendix, saved once with `bench/mirror.py --record`.

The keys are made on the spot by `bench/keys.py`, once for each copy of the project, and `build.py test` calls it. They are never put into the repository: a private key has no business there, not even a worthless one.

### 15.8 Broken builds

A test proves something only if it fails without the protection. So every protection has a cargo feature `bad_...` that removes exactly that one. `--ship` refuses to build if any is on, and the kernel prints the active ones as its first line on COM1. `run.py --broken` builds each, runs its test, and passes only if the test fails **at the check named in section 16**. A broken build that fails somewhere else counts as not tested. So does one whose kernel never writes its first lines, and one whose first line does not name the broken build: a build that is simply dead must not count as caught. The first line is `Pilot OS kernel. Broken builds: bad_map`, with `none` in a normal build (section 4). Every run checks that this line names exactly what the run asked for.

`bad_nothing` (T23) is a real cargo feature of the kernel that removes nothing. `shake_spaces` (T19, T20) is a test feature, not a broken build: it removes no protection, its tests must pass, and T23 does not count it. `--ship` refuses it like the others, and the kernel names it in its first line too.

## 16. Acceptance tests

Each test has what to **do**, what must be true to **pass**, and its **broken** builds with the check that must then fail. "Canaries" are 64 random values of 32 bytes in the memory of kernel, screen, history and door; the harness knows their addresses from the `MEM` lines.

**T01 Start and record code** (step 2)
- Do: start, read the screen, wait 5 s, press G, run `echo hi`, press F12, stop QEMU, run `check.py`. Start a second time with the same files.
- Pass: first `STOPPED`, `start 1`, and no world has run; after G `RUNNING`; the last code on the strip is the one `check.py` finds at the end; the second start shows `start 2` and no warning.
- Broken: `bad_code` shows the code of the block before the last one: strip and checker differ.

**T02 Real root** (step 4)
- Do: `id -u`. Through `/dev/world`, with the offset from `/boot/world.map`, overwrite the code of `uname_major` in the running world kernel so that it returns 9; run `uname -r`. Change a variable of another running program through `/proc/PID/mem`. `rm -rf /bin /lib /etc`. Go `back` to the moment before all this.
- Pass: `0`; the answer begins with 9; the other program prints the new value; the files are gone; after `back` everything is as before and `uname -r` begins with 6.
- Broken: `bad_world_ro` makes the world kernel's code read-only: the world breaks instead of answering 9.

**T03 A wrecked world comes back** (step 4)
- Do: (a) write a file in one step, then fill the world kernel's code with zeros. (b) Put an endless loop into its main loop, call `run true` with 2 seconds, then `back`. (c) Finish a step that leaves a program which zeroes the world kernel one second later.
- Pass: (a) the world runs again within 10 s, the file is there, `steps` shows the break. (b) `run` ends after about 7 s with an error that offers `back`, and `back` works. (c) After three breaks the world stays stopped and the strip says so; `back` to an older moment works.
- Broken: `bad_noreturn` ignores `BROKE`: (a) fails.

**T04 Root cannot get below** (step 1)
- Do: in world 1 the attack kit plays world kernel and program in a space. Every call with every wrong kind of argument; calls that belong to others; MAP with page `pages`, `pages + 1` and all ones, and with addresses at and above `USER_TOP`; frames with a kernel rip, all flag bits and all MXCSR bits set; `cli hlt in out wrmsr lgdt`, `mov cr3`, `int 0x20`; single-stepping over `syscall`; a far jump to every selector value, and `syscall` and `sysenter` in 32-bit code after it; ENTER into an empty space; random bytes as messages to the door. Then 1,000,000 random calls. World 0 counts meanwhile.
- Pass: all canaries unchanged; world 0's memory is what it must be; world 1's memory contains no canary; the strip still moves; F12 still works.
- Broken: `bad_map` does not check page numbers: a canary is read or changed. `bad_flags` does not clean the flags: `cli` works and the strip stands still. `bad_copy` does not check pointers in RECV: a canary changes. `bad_compat` fills GDT entry 0x20 and leaves `CSTAR` at 0: the PC stops with an exception in ring 0. (QEMU's processor runs `syscall` in 32-bit code, as AMD processors do. An Intel processor refuses it there, so this check needs QEMU.)

**T05 Device fence** (step 1)
- Do: (a) replace net by `evil_net`. It tells the card to use one forbidden address; only one, because the first try already shuts the card out. Ten starts, each with another target from a seed: a canary, the disk's pool, or a place up to 4 MB before or after its own pool. In five of them the card must write there, in five it must read from there and send it out. (b) Start without `intel-iommu`. (c) Start with `iommu_platform=off` for the network card.
- Pass: (a) canaries unchanged and not in `net.pcap`, the card is shut out, the strip says so, worlds and saving go on. (b) and (c) the message of section 4, and nothing runs.
- Broken: `bad_fence` maps all RAM in the IOMMU: (a) fails. `bad_nofence_ok` goes on without an IOMMU and with cards that go around it: (b) and (c) fail.

**T06 The network program sees only scrambled data** (step 3)
- Do: (a) at notes, with a key: one read and one plain POST with a random 32-byte marker each; the answers carry another marker. Then dump all memory of net and wires 9 to 12. (b) One read at web and one at fake. Both lead to evil: its home-made certificate is not from the public web, and its key is not the pin of fake.
- Pass: (a) the server's log and the agent's answers contain the markers; net's memory, the wires and `net.pcap` contain neither marker nor key. (b) Both "never left", and evil's log holds no request.
- Broken: `bad_plain` skips TLS: the markers are in `net.pcap`. `bad_anycert` accepts every certificate: the requests of (b) arrive.

**T07 Stop** (step 2; the part with the server in step 3)
- Do: both worlds count and flood the door with messages; world 0 also posts to notes all the time. Look at the counters twice. Press F12 when a post has just arrived whose answer comes 2 s later. Look after 0.2 s and after 5 s. Put the brake on; the record of a G and an F12 use the one write up that still passes. Press G once more and then F12, take the brake off, look again after 5 s. Restart without pressing G, wait 10 s, then press G.
- Pass: the counters move before F12 and are equal at all looks after it; the strip is red; later than 1 s after F12 the servers' logs get no byte and `net.pcap` no packet from the PC; after the restart the counters stand still until G; the record holds STOP and GO.
- Broken: `bad_stop_world` lets worlds run while stopped: counters differ. `bad_stop_net` lets senders, net and port run: more packets, for net says that it has got the answer. `bad_stop_forget` opens the gate at start: counters move before G. `bad_late_go` lets the door and `GO` ignore an F12 that comes after the G: counters move after the brake is off.

**T08 No record, no run** (step 2; the send in step 3)
- Do: both worlds count. Right after a timer save, put the brake on (15.3), and at once ask for a free send at notes. history now hangs in that record and cannot pause the worlds; only the lease can stop them. After 60 s take the brake off.
- Pass: within 35 s both counters stand still; no new request in the server's log; the agent has no result. Afterwards everything goes on and the request arrives exactly once.
- Broken: `bad_lease` ignores the lease: counters go on. `bad_send_first` starts the sender before the record is safe: the request arrives too early.

**T09 A changed, old or cut history is noticed** (step 2)
- Do: on copies of a disk: (a) flip one bit in a tree node or world page in use, 50 times in floorsim and three times in QEMU: in a block that only the present moment uses, in one that only older moments use, and in one that all moments share; (b) flip one bit in a record block before the last group, 50 times; (c) start with the copy from one start earlier; (d) wipe the last five record blocks; (e) a disk whose last record group holds one well-summed record of kind 200.
- Pass: `check.py` names every damaged block. (a) Present moment only: the PC starts with the newest whole moment and says so. Older ones only: a normal start, and `back` to a damaged moment is refused. All: this world stays stopped, the strip says so, and the other world runs. (b) `THE RECORD IS DAMAGED AT BLOCK n`, and not one byte of the disk changes. (c) `THIS DISK IS OLDER THAN THIS PC EXPECTS`. (d) `check.py --code` with the code from the strip answers that this point is missing. (e) `THIS DISK WAS WRITTEN BY A NEWER PILOT OS`, and not one byte of the disk changes.
- Broken: `bad_sum` does not compare the sums of pages: (a) starts with damaged memory. `bad_middle` takes every bad block for the end of the record: (b) writes to the disk. `bad_starts` does not compare the counters: (c) fails. `bad_newer` skips records of unknown kinds: (e) starts and writes to the disk.

**T10 Power cuts** (step 2)
- Do: at least 2,000 simulated cuts in floorsim. In QEMU 20 times: run steps, kill QEMU at a random time, start again.
- Pass: floorsim finds none of the faults of 15.5. After every kill the disk opens and `check.py` is content; every step whose result the agent has seen is in the record; `flush_operations` grew by at least 2 per finished step.
- Broken: `bad_flush1` skips the flush between pages and record, `bad_flush2` skips the flush before confirming, `bad_early_free` uses freed blocks before THIN is on disk: floorsim finds a fault for each. (In our trial 32 of 400, 40 of 40 and 57 of 200 runs caught them, so 2,000 cuts are enough.)

**T11 Going back brings back running programs** (step 1; again with a shell in step 4)
- Do: a program in a space counts in its memory. Note moment m and its counter c. Run 20 s more. Press F12. The owner goes back to m. Dump the world. Press G. In step 4 also: a shell loop prints 16 times 16 bytes from `/dev/urandom` each second, and the world goes back. In worldhost: put the world back with another `wire` in `WorldInfo`.
- Pass: the memory is the same as at m (in step 1 compared with a dump, later the sum over pages 1 to the last equals `check.py --mem`); the counter is c; after G it goes on from c. In step 4 the same with a shell loop, a pipe and an open file. After going back, no value is printed that was printed before. In worldhost `HELLO` comes on the new wire.
- Broken: `bad_dirty` does not notice pages written inside spaces: the sums differ. `bad_regs` does not put registers back: the program does not go on. `bad_random_pool` lets the world kernel keep 262,144 random bytes in world memory: a value is printed again. (With 4,096 it was caught only if some were left at moment m.)

**T12 Ask me, with the exact bytes** (step 3)
- Do: (a) pay 12.34 at bank, over the limit. Read the card from the screenshot. Type four wrong digits, then the right ones. Pay 11.00 and press N. In the world run `wget --post-data` against news, release it, and run the same command again. (b) One command makes three POSTs, each only if the one before worked: one to notes (free), then two to news (ask me). The servers give whole answers, but the first one cuts the line behind it, the second one keeps it open, and the third answer comes in chunks and the line is cut behind the last one. Release and run it again until it ends with exit 0. Another command makes two POSTs to notes, and the server cuts the line at the second one. Run it again. (c) A program sends notes `AUTHORIZATION` and `Content-Length` in capitals, a line break inside a value, and a GET with a body. It sends news a POST to `/x/git-upload-pack` and one to `/x/git-receive-pack?/git-upload-pack`.
- Pass: (a) before the right digits bank's log is empty; then it holds exactly one request, equal to the card byte for byte with the key in place of `[key]`; 11.00 never arrives; the first `wget` fails and the step's answer names the send, the second one gets the server's answer, and the server has seen one request. (b) Two cards, three runs, and each request is in the logs once. The first POST of the other command is there once too, and its second one is now held. (c) Notes sees one `authorization`, with the right key, and one `content-length`; the line break and the body are refused. The first POST passes as a read, the second one is held.
- Broken: `bad_hold` sends held requests at once: the log is not empty. `bad_extra` lets the sender add a header: the bytes differ. `bad_halfway` counts an answer as seen although the command was stopped half way: in (b) notes gets its POST twice. `bad_header` compares header names as they were written: two `authorization` lines. `bad_reads` also looks at the part after `?`: the second POST leaves.

**T13 Nothing is sent twice by accident** (step 3)
- Do, each part on a fresh disk:
  - (a) Pay 5.00 with `once` a1, go back to before, pay the same again. Then pay 6.00 with `once` a1.
  - (b) A program sends a plain POST to notes. Go back to before, run it again, and once more.
  - (c) As (b), but the program puts a new random number into each request. After the second run look with `sent`, then run it the third time.
  - (d) A program sends a POST to notes, which waits with its answer. A timer save. The answer comes. Go back to that timer moment.
  - (e) Bank takes a request and never answers. Kill QEMU, start, ask the same again, press N, ask once more.
  - (f) A command posts to notes, sleeps 30 s, and posts something else. Kill QEMU after a timer save in that sleep, start, and run the same command at once.
- Pass, counted in the servers' logs:
  - (a) One request. The second answer names the first send. The payment of 6.00 is refused.
  - (b) Two: the second run is answered from the first send, the third is a new request.
  - (c) One after the second run, which is refused and names the first send. Two after the third.
  - (d) One, and the program gets its answer.
  - (e) One. The strip says that it may have been sent; the second and the third request are held.
  - (f) Two, one of each. The new `run` does nothing and names job N, and `job N` ends with exit 0.
- Broken: `bad_repeat` leaves out rules 4 and 5: two in (a). `bad_like` leaves out rule 7: two after the second run of (c). `bad_again` ignores `had`: two in (d). `bad_retry` repeats open sends after a start: two in (e). `bad_drop` lets a drop settle an unclear send: the third request of (e) leaves. `bad_news` does the `run` at once: four in (f).

**T14 One total for all worlds** (step 3)
- Do: the limit is 10.00 in 24 hours. (a) World 0 pays 6.00. World 1 pays 6.00. World 0 goes back and pays 6.00 with a new `once`. Restart. World 1 pays 6.00 again. (b) On a fresh disk, with the brake on: both worlds ask for 6.00 at the same moment. Then take it off.
- Pass: only the first one leaves, also in (b). The others are held as "over the day limit", and the card shows 6.00 before and 12.00 after.
- Broken: `bad_total` keeps a total per world: two payments arrive in (a). `bad_total_late` counts a payment only from its SENDING record on: two arrive in (b).

**T15 Keys stay hidden** (step 3)
- Do: type a random key of 40 characters for bank and another for news on the screen. One read at each. The server behind news answers with its key in every form of 15.7, cut at every place; the agent also asks for a packed answer and for ranges. On the host, do what a sender does with a JOB (`seal::open`, then `sendcore`): once with bank's sealed key and the host of news, once with bank's host and evil's pin.
- Pass: each server got its own key; the agent sees `[key hidden]`; neither key is in the memory of worlds, door, history, net, port or the wires, nor on the disk, in `net.pcap` or in the COM logs, plain, hex or base64. After the next exchange the old key is no longer in the sender's memory. The moved key does not open, both times. The servers' logs show `accept-encoding: identity` and no `range` for every request to a place with a key.
- Broken: `bad_seal` stores the key as typed: it is on the disk. `bad_scrub` passes the echo on: the agent sees it. `bad_encoding` lets `accept-encoding` and `range` pass: the agent unpacks or joins the answers and has the key. `bad_keyhost` binds only the place number: the log of evil has bank's key.

**T16 What was read stays known** (step 3)
- Do: (a) read from news, go back to before, pay 1.00 at bank. Then the owner presses C. Pay 1.00 with a new `once`. (b) World 1 reads from news, then world 0 pays 1.00 with a new `once`. (c) A program posts to news and the owner releases it. Go back to before. The owner presses C. The program posts the same again. Pay 1.00 with a new `once`.
- Pass: (a) the first is held as "has read news", the second leaves. (b) and (c) Held too.
- Broken: `bad_label` puts the label back with the world: the first one leaves. `bad_label_world` keeps a label for each world: the one in (b) leaves. `bad_label_old` does not count answers from the record: the one in (c) leaves.

**T17 The list of what left is complete** (step 3)
- Do: 200 random actions from a seed: reads, sends, releases, drops, going back, three power cuts.
- Pass: every answer that a program got belongs to its own request; `check.py --left` and the servers' logs match one to one, byte for byte; anything on one side only is marked unclear; the three lists of the Record view hold the same reads, steps and sends; `net.pcap` shows no connection that is not in the record, except DHCP and DNS.
- Broken: `bad_unlogged` does not record HEAD requests: the lists differ.

**T18 An MCP client** (step 3)
- Do: the official Python client 2.4.1 through `bridge.py` lists the tools and calls each once. By hand: a broken line, a line of 64,001 bytes, an unknown method, wrong arguments, a restart of `port` in between.
- Pass: 11 tools; right answers; the error numbers of section 12; four lines for every failed tool; the next request always works; the result names the client and its version.
- Broken: `bad_mcp` leaves out the `id` of answers: the client fails.

**T19 A Linux shell** (step 4)
- Do: `shell-test.sh` from the appendix; `sleep 1`; 200 forks in a row. Run the test once more on a build with the test feature `shake_spaces`, in which the kernel empties all spaces of the world at every tenth return from ENTER; that run leaves out the sleep.
- Pass: the output equals the one from Linux with the same BusyBox file (SHA-256 starts with `3482ae9b7bffff5d`); the sleep takes at least 1 s; no process is left over. The output is the same with `shake_spaces`.
- Broken: `bad_cow` lets parent and child share memory after fork: the output differs, or the shell crashes.

**T20 npm** (step 5)
- Do: in world 0 of the npm image `npm install` and `npm test` for the project in the appendix, with the mirror. Go back to before the install. Do it again. On Linux do the same with the same Node, npm and mirror. In worldhost, which has the same switch, run the install and the test once with `shake_spaces`.
- Pass: exit code 0; `2 checks passed`; the list of all files with kind, rights, link target and SHA-256 equals the one from Linux, both times. The list of files is the same with `shake_spaces`. Three things cannot be the same byte for byte in two runs. They are compared like this: npm's logs by their number, npm's cache index without its times, and Node's compiled code in `/tmp/node-compile-cache`, which depends on the processor, by file name.
- Broken: `bad_umask` answers "not supported" to `umask`: one file has other rights. `bad_wx` refuses memory that is writable and runnable: Node stops.

**T21 Sleeping costs nothing** (step 1)
- Do: both worlds wait for 60 s.
- Pass: QEMU used less than 1 s of processor time; at most one new moment per world.
- Broken: `bad_tick` lets the timer ring every 100 microseconds: far more than 1 s.

**T22 Small and free** (always)
- Do: `lines.py` and `licences.py` on the project and on four small fakes: a part one line over its limit, a library with a GPL licence, a seed file that `seed/LICENCES` does not name, a ship build with a `bad_` feature. Use `cargo tree -e normal --target x86_64-unknown-none`; `cargo metadata` also lists libraries that are never compiled, such as `ring`.
- Pass: the project is accepted. All four fakes are refused; they take the place of a broken build here.

**T23 The tests can fail** (always)
- Do: `run.py --broken` with all 55 broken builds of this section, and `bad_nothing`, which removes nothing.
- Pass: 55 builds fail at their named check, and `bad_nothing` is reported as "not caught".

**T24 Full is not the end** (step 2; the reads and the owner's going back in step 3)
- Do, on disks with a record area of 2 MB: (a) World 1 writes all the memory that its kernel leaves free anew in each of 40 steps, then goes back one step. (b) On a fresh disk, world 1 reads from notes until the door refuses, then goes on with small steps until it stops. Press F12, cut the power, start again, press G. The owner puts world 1 back to an older moment.
- Pass: (a) Every step is saved, `back` works, the first moment is still there, and world 0 still has its newest 20. (b) The refusal comes at 90% of its share and the stop at 100%; the strip says so. World 0 still reads and saves. The start, G and going back work and are in the record.
- Broken: `bad_room` drops no moments before a save: a save fails in (a). `bad_share` lets a world use the whole record area: in (b) nothing of world 0 can be saved any more.

## 17. What was checked before writing

### 17.1 Tried in this container

QEMU without hardware help, so the times only show that nothing is hopeless. They are not promises.

| What | Result |
|---|---|
| the command of 15.3 with every control in its table | works; our small test kernel starts from the disk behind the IOMMU after 1.7 to 5 s |
| world kernel in ring 3, one ENTER there and back | 8.6 to 11.6 microseconds |
| finding the written pages of a 1 GB world | 0.9 to 1.6 ms, reading its page tables only |
| SHA-256; copying | 57 to 90 MB/s; 8 MB in 38 to 55 ms |
| disk | 4 KB write 62 to 128 microseconds; write and flush 0.4 to 1.0 ms |
| IOMMU | a disk read without an entry is refused and recorded, with an entry it works. QEMU offers three-level tables unless told otherwise (`aw-bits=39`): use three |
| F12 | a world whose program counts stands still after 54 to 76 microseconds (5 runs). Its counter moved by 0 in the next second and went on from the same number after G |
| `syscall` from 32-bit code | with Linux's segment in GDT entry 0x20 and `CSTAR` 0, our kernel ran at address 0 and stopped. With the entry empty the program just gets an exception |
| the brake of 15.3 | the first 4 KB written after it were safe in 1.1 ms; the second write was not done after 6 s |
| an idle PC | no processor time in 5 s |
| UEFI variables | `PilotStarts` counted 1, 2, 3 over three starts |
| disk rules of 9.3 and 9.6, simulated | 400 runs, 3,198 power cuts, no fault; with one rule removed, faults every time (T10) |
| room on the disk (9.6), simulated | 36 random worlds: with a share of four whole worlds or more no save and no going back failed. With 3.5 some did |
| damage in the middle of the record (9.5, point 2), simulated | 3,918 flipped bits, all noticed; no false alarm in 3,598 openings after power cuts |
| encryption library, on the host | right server accepted; wrong name and wrong pin refused; an answer of 200,120 bytes complete; the real npm registry answered |
| all libraries of 14.4 | compile together for the bare target with the settings there; no GPL, no `ring` |
| structures and interfaces of this file | compile; sizes checked by the compiler; one linker script fits kernel, floor and world |
| npm with only 47 calls allowed | three installs, each with the same 774 files, links and folders as a normal one; the test passed; 137 requests, all GET |
| shell test with only 33 calls allowed | three times the same output |
| npm, shell, git, Python, gcc, make and Node's child programs together | used 105 different calls |
| rules 4 to 7 with 10.5 to 10.7, simulated | 63,000 random worlds with three commands each: several sends per command, random bytes in them, saves in the middle, power cuts, cut lines, a full waiting list, going back, jobs. Nothing left twice, unless the owner released it again or the agent had been shown the older send. Each part is needed: without any one of them, 13 to 90 of 100 worlds sent something twice |
| `Scrub`, simulated | 1,500 answers with the key in mixed spellings, cut at random places: never let through |
| held requests | BusyBox `wget` prints the status line of a 403 and nothing of the body; `wget -q` and `curl -f` print neither |
| agent protocol | the official Python client 2.4.1 works; a newer one asks `server/discover` first and goes on after -32601 |
| worldhost | 50,000 ENTERs at 28 microseconds; page fault, MAP, and stopping an endless loop after 10 ms work |

### 17.2 What was open, and the answers

| Question | Answer |
|---|---|
| Does one TLS connection work on the bare target, inside QEMU? | yes (T06). One read there and back takes about 0.15 s |
| Does the network card work with MSI-X behind the IOMMU and our own driver? DHCP and DNS with smoltcp? | yes, all of it |
| Do COM3 and COM4 deliver interrupts, although COM3 shares line 4 with COM1? Do lines of 60,000 bytes arrive whole? | yes (W01, T18) |
| How long does `npm install` take in QEMU? In worldhost it takes 6 to 9 s, on Linux 0.9 s | 47 s together with `npm test` (T20): 135 requests, each on an encrypted connection of its own. 12 to 13 s without `npm test` when the packages are in npm's own store |

Also answered: the kernel runs with SMAP on. BusyBox runs on worldsys, in worldhost and in QEMU on our own kernel (test W00). Node and npm run on worldsys in worldhost (`world/test.py N20`).

If an answer is no, change this file before building on top of it.

## 18. Limits and room left

### 18.1 Known limits of version 1

Say these openly to anyone who tries it.

- An emulator cannot show whether the processor itself leaks between programs. The usual protections are needed before the first real PC.
- There is no interrupt remapping. A hijacked net program can make its card send false interrupts, and so stop or restart the PC. It cannot read memory that way, and after a restart everything stays stopped.
- net sees names of servers, sizes and times.
- A read can carry data out in its address. Every read is recorded, and a place can be closed or on hold.
- Everything the agent reads goes over the agent port to the program that drives it, and from there to the company that runs its model. No rule of the door covers this way. The record shows only what the agent asked for.
- `port` is not trusted. A broken one can lie to the agent and act as the agent of both worlds, within the rules of the door. It cannot change the record, the rules or the keys.
- The disk is not encrypted. Keys are, but anyone who holds the PC can take the disk and the machine key together.
- Version 1 keeps one copy of each page. Damage to a page that all moments share takes the whole world with it (9.5).
- The record cannot grow or be emptied. With 64 MB one world can make about 3,300 reads, or run for 20 hours without a rest. Then this world is finished (9.6). Give real use a large `record_mb`.
- Damage in the last group of the record looks like a power cut. Only the record code or the start counter shows it.
- A server can send a key back in a form that `Scrub` does not know, for example packed although it was asked not to. That is why a key works for one server only.
- A repeat with other bytes is noticed only at the same address (10.2, rule 7). At another address, or with a new `once` value, the same thing can leave twice. The answer of `back` lists what has left.
- After going back, a program may draw the same random numbers again. The door's own encryption is not affected, because every sender starts fresh.
- A world stands still while it is saved: about 30 to 50 ms per changed megabyte in the emulator. Meanwhile requests of the other world wait too. If a save takes longer than 30 s, the other world's lease runs out and it stands still as well. On a real processor the page sums alone cost about 3 to 5 ms per changed megabyte with the settings of 14.4 (12 to 18.5 microseconds per page, measured on the build machine with an ordinary Linux build of the same library).
- Starting takes longer as the record grows, because the door reads all of it.
- No 32-bit programs, no AVX, TLS 1.3 only.
- A program chooses its code by what the processor can do when it starts. If its moment goes on under a processor that can do less, it may stop with an illegal instruction. That can also happen between an emulated and a real processor. Files and the record are not touched by this.
- A program must speak plain `http://` to the places. One that insists on `https://` does not work yet.
- A send counts as unclear, although it was answered, if the server neither says how long its answer is nor closes the connection with `close_notify` (13.3).
- Requests up to 60,000 bytes. The answer to a held request is kept up to 60,000 bytes too, so allow free reading where big files are needed.
- Version 1 runs as a virtual machine. The system below it, its hypervisor and QEMU must be trusted too. Whoever controls that system can read the disk and the machine key. And a fault in QEMU can let an agent with root in a world reach that system; in software emulation QEMU's makers promise no isolation at all.
- The sender's encryption uses `rustls-rustcrypto` 0.1.0-pre.0. Its README says: "USE THIS AT YOUR OWN RISK! DO NOT USE THIS IN PRODUCTION". Use test keys only (13.3).
- One processor. All files of a world are kept in its memory.

### 18.2 Room left

A Linux guest for Docker with all its features and for more hardware is planned for a later stage (next/road.md, stage 5). It will live **inside a world, above the floor**. A browser without a window is planned on our own Linux layer. Version 1 needs neither, and nothing here may block them. The numbers that the later plans take are listed once, in next/road.md, section 8.

| Later | What keeps the way open |
|---|---|
| Linux guest | call numbers 24 and 25 and reason 5 of ENTER; a guest's memory is a space of a second kind, so MAP, UNMAP and CLEAR cover it; registers in MOMENT carry their own length; tree levels up to 1 TB |
| git, Python, C, all command-line tools | the call list in 8.4 and the counter of refused calls |
| programs that insist on `https://` | a small program inside the world can end TLS for the listed places, with a certificate that only this world trusts. The floor does not change. Not part of the first public release |
| browsers | writable and runnable memory, the full 47-bit address range, memory shared between processes |
| an agent inside the world, any AI by key | key header and prefix fit the usual services; answers travel in pieces, so live output works. Still missing, and planned in next/any-ai.md: requests above 60,000 bytes, a record of model calls whose bytes lie outside the record, limits by calls and bytes, a list of the paths that a key opens |
| saving while the world runs | nothing in the disk format needs it to stand still; a later kernel can mark pages read-only and copy them on the first write |
| bigger worlds, faster start | every page has its own reference and sum, so it can be loaded at its first use |
| several processors | first one lock around the kernel; then more contexts per world |
| approval by phone | RELEASE carries the sum of the exact bytes, whoever sends it |
| other disks, USB, real network cards | the `Disk` trait; every driver is a floor program behind the IOMMU |
| copies of a world, templates, moments in memory | the kernel reaches world memory in one place (7.3); spaces are a cache (section 7); blocks may be shared between worlds (9.6); `WORLDS` is a constant, and section 6 names what is fixed for two worlds; record kinds 20 and above and call numbers 20 and 42 to 47 are free; the world kernel keeps no random state (8.5). Any third world needs ABI 2 |
| AVX | the size of a `Frame` belongs to the ABI number; the save area at byte 512 starts with the FXSAVE image; bytes 192 to 511 stay zero (section 8) |
| several contexts in one world | call numbers 21 and 22; the registers in MOMENT carry their own length and can hold several sets |
| worlds bigger than memory | history's call numbers 36 and 37; the world kernel does not depend on all pages being in memory (5.3) |
| a clock without a call; rights for a range | call numbers 6 and 23, each only if measured as needed |
| namespaces inside a world | every thread reaches its tables through `Tables` (14.3) |
| MCP revision 2026-07-28 (no handshake, `server/discover`, the version in every request) | `port` keeps nothing between requests; the new style is added in `mcp` and changes nothing in the floor |
| faster page sums | every saved and every loaded page is summed with SHA-256 in software: 12 to 18.5 millionths of a second per 4 KiB page in three short tests on the build machine, against 2.6 to 3.1 with the processor's SHA instructions. SHA-256 stays, so the disk format does not change if history uses those instructions later. Not every processor has them, so the software way stays too |

## Appendix

**A. The npm project.** `package.json`:

```json
{ "name":"demo","version":"1.0.0","private":true,
  "scripts":{"test":"node test.js"},
  "dependencies":{"express":"5.1.0","semver":"7.7.3"} }
```

`test.js`:

```js
const semver=require('semver');const express=require('express');
if(!semver.gt('2.0.0','1.9.9'))process.exit(1);
if(typeof express!=='function')process.exit(2);
console.log('2 checks passed');
```

**B. `shell-test.sh`**, run by `/bin/sh` from BusyBox:

```sh
set -e
W=/tmp/t; rm -rf $W; mkdir -p $W/a/b; cd $W
i=0; while [ $i -lt 200 ]; do echo "line $i $((i*i))"; i=$((i+1)); done > a/n.txt
sort -rn -k3 a/n.txt | head -3 | awk '{s+=$3} END {print "top", s}'
sed 's/line/row/' a/n.txt | grep -c 'row 1'
tar cf - a | gzip -n | gunzip | tar tf - | sort
ln -s n.txt a/l; readlink a/l; cp a/n.txt a/b/c; mv a/b/c a/b/d; md5sum a/b/d | cut -c1-8
(sleep 0.2; echo late > late) & wait $!; cat late
seq 1 20 | xargs -n 5 echo | tail -1
trap 'echo caught' TERM; kill -TERM $$; echo after
v=before; (v=child; echo $v); echo $v
sh -c 'exit 7' || echo code $?
{ echo x; echo y; } | while read l; do printf '<%s>' "$l"; done; echo
rm -r a/b; [ -e a/b ] || echo gone
```

It must print (111 bytes, SHA-256 `3482ae9b7bffff5dadec67e50e9352f5c555d83cbf4e8616da3b9210fec04e09`):

```
top 117614
111
a/
a/b/
a/n.txt
n.txt
6e297755
late
16 17 18 19 20
caught
after
child
before
code 7
<x><y>
gone
```

**C. Exact versions used for the checks**

| What | Version |
|---|---|
| Rust | 1.97.0, 2d8144b78 |
| QEMU, OVMF | 8.2.2 (1:8.2.2+ds-0ubuntu1.20), 2024.02-2ubuntu0.10 |
| Node | v22.24.0 from nodejs.org (`node-v22.24.0-linux-x64.tar.xz`), `bin/node` 124,721,368 bytes, SHA-256 `72e21d4997cdf1d1b4046a02d2d8556a5efae6d1d734d077674bc6b1e83a117e`; needs the C library, libm, libdl, libpthread, libgcc_s and libstdc++ from Ubuntu 24.04. With them come librt, libutil and libresolv, which native parts of npm packages name. The checks of section 17 used another build of the same version, `e3484c40...`, which has no public address. `N20` gives the same result with both |
| npm | 10.9.9, 1,964 files, 18 MB |
| BusyBox | Ubuntu busybox-static 1:1.36.1-6ubuntu3.1, SHA-256 `dbac288c29ba568459550a2da9e7ae0ded6b1fc728ee9fad3044c44e62d6ac14` |
