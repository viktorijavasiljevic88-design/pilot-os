# Pilot OS: speed after version 1

*Pilot OS is a working name. This is a plan, written on 24 December 2026 while version 1 was being built. Nothing in it has been measured on Pilot OS. Facts: [research.md](../research.md) and [research-2.md](../research-2.md). Version 1: [first-version.md](../first-version.md). Stages: [road.md](road.md). Public wording: [claims.md](claims.md).*

**What this file decides**

- Where Pilot OS aims to be much faster than Linux tooling: getting, copying, resetting and taking back a whole prepared world. Nowhere else.
- How that is built: worlds share memory until one of them writes. This one mechanism gives moments in memory, going back in milliseconds, templates and trial copies (section 2).
- Pages of 4 KiB with shared page tables, not pages of 2 MiB. Trial copies live in memory only and cannot send until one is kept.
- The rules and tests for the Linux-call path (section 5), the experiment on model turns (section 6), and the public benchmark (section 8). The public sentence for each row is in claims.md.
- What version 1 must change so that it does not block any of this. The requests are in [changes-to-v1.md](changes-to-v1.md); section 10 names them. This file changes nothing in version 1 itself.

**What it leaves open**

- Every time on Pilot OS. All are targets until they are measured with hardware virtualization.
- Record bodies and tool arguments of the copies stage. They are proposals here. That stage gets its own contract, written like first-version.md. The numbers of calls, records, messages and tools are fixed for all plan files in one list: [road.md](road.md), section 8.
- Whether world copies fit under the floor's limit of 12,000 lines. The limit is fixed. Nobody knows yet how many lines version 1 leaves free. The table for all plans is in road.md, question Q3.
- Several processors inside one world, Node from a ready copy, loading a world from disk on demand, a search index.
- The owner's decisions. They are in [decisions-for-the-owner.md](decisions-for-the-owner.md); section 12 names them.

**How to read it.** `(research-2, speed, finding 5)` points into research-2.md. "Checker" is the second agent that tried to refute each finding; where it corrected something, the corrected number is used. "Measured" means measured by the research or for this file, on Linux, on one shared virtual machine with 4 processors and no hardware virtualization. Such numbers moved by up to 2 times within one afternoon (research-2, speed, checker's remarks). "Target" is what we aim for. "Estimate" is our own guess. "Here" means a small test made for this file; section 11 lists them. "The checker of this plan" is the agent that attacked this file on the same day; its small tests are named where they are used. The benchmark rows B1 to B17 are defined in this file (8.3); road.md lists them in one line each. Tests W1 to W8 are in road.md, tests W9 to W14 here.

| Word | Meaning |
|---|---|
| hardware virtualization | a feature of the processor that lets a virtual machine run at nearly full speed. On a Linux host it is used through KVM |
| hop | one trip from a Linux program to the world kernel and back |
| futex | the Linux call a thread makes when it must wait for another thread or wake one |
| npm, bun | two programs that install packages for Node |
| btrfs snapshot, overlay mount, hard-link copy | three Linux ways to get a second copy of a folder without copying its bytes |
| runc | the small program that starts a Linux container; Docker uses it |
| frame | one 4 KiB piece of RAM |
| page table | the maps that tell the processor where a program's memory lies |
| leaf table | one page of page table. It maps 512 world pages, which is 2 MiB |
| held moment | a moment that is still in memory, frozen, sharing its frames with the world |
| copy | a world made from a held moment. It shares all frames until someone writes |
| trial copy | a copy made to try something. It lives in memory only. It is kept or dropped |
| template | a held moment with a name, from which new worlds start |
| family | a world and all trial copies made from it |

## 1. The honest frame

### 1.1 Where an agent's time goes

- In a sample of GitHub Copilot agent sessions in VS Code and Visual Studio from the first week of June 2026 (13.5 million sessions), model calls took 85.4% of the wall-clock time and tool calls 4.7%. A median turn lasted 63.4 s. A median tool call took 166 ms, the average 16.7 s (research-2, speed, finding 1).
- Tool time sits in a few long calls: builds, tests, installs. In another trace, calls longer than a minute were 3.4% of the calls and 83.6% of the tool time. Calls under a second were 61.3% of the calls and 0.6% of the time (speed, finding 3). Not all of that is system work: in the same trace about 23% of the "tool time" was waiting for people or for other agents (speed, checker's added facts).
- Short calls are slow because of the agent program, not the system. Reading a 20 kB file cost the system 3.5 millionths of a second; the agent's own read tool took 27 to 36 ms (speed, checker's added facts).
- Inside real jobs most of the time is the program's own computing. The kernel's share of processor time was 7% to 35% (research-2, Linux programs, checker's added facts).

### 1.2 The limit this sets

If a share `f` of the time drops to zero, the whole gets `1 / (1 - f)` times faster.

| Kind of work | Share a system can remove | Most it can win |
|---|---|---|
| Normal editor sessions | tools 4.7% | 1.05 times (speed, finding 1) |
| Seven studies of agent tasks | tools and set-up 4% to 74% | 1.04 to 3.9 times. The top comes from one test set with a small local model and container images of 3.5 GB (speed, finding 2) |
| Batch jobs that build a fresh environment per task | set-up 29% to 45% | 1.4 to 1.8 times if all set-up disappears. Tests and builds inside the task do not get faster (speed, checker's remarks) |
| The Linux tools themselves | kernel 7% to 35% | 1.1 to 1.5 times, even if the kernel took no time at all (Linux programs, checker's added facts) |
| The same sessions when models are 5 times faster | tools rise from 4.7% to about 15% | 1.17 times (speed, checker's added facts) |

So "agents 1000 times faster" cannot come from an operating system. It cannot come from this one either.

### 1.3 Where large factors are real

They are real where work is skipped, not where computing is made faster. Measured on Linux for one project with 520 packages, 21,282 files and 295 MB (speed, finding 4 and checker's added facts):

| Way to get the project folder ready | Time |
|---|---|
| `npm ci`, empty cache | 7.7 to 8.8 s |
| `npm ci --offline`, warm cache | 5.8 s |
| bun 1.4.5, empty cache / warm cache | 0.54 s / 0.083 s |
| full copy (`cp -a`) | 0.41 to 0.47 s, plus 0.16 to 0.47 s to flush |
| hard-link copy (`cp -al`) | 0.17 s |
| btrfs snapshot | about 6 ms |
| overlay mount | about 4 ms |

A snapshot is about 1,000 times faster than installing again with npm. It is about 14 times faster than bun with a warm cache and 28 times faster than a hard-link copy. And the snapshot is itself a Linux tool: Linux can skip the same work today. So our edge is not the number. It is that the copy is built in, that it covers memory and running programs too, and that it sits below root (speed, checker's remarks).

### 1.4 Where we will be slower than Linux at first

| Place | Why | How much | Gets better with |
|---|---|---|---|
| Programs that make very many Linux calls | Every call leaves the program, goes to the world kernel and comes back (section 5) | Estimate: 6% to 40% on a package install (speed, finding 11). No young system we found matches Linux here: gVisor's current release was 2 to 4 times slower on real jobs, WSL 1 was 2 to 5 times slower (Linux programs, finding 4; speed, checker's remarks) | N11 in road.md |
| Work that uses several processors | Version 1 has one processor (first-version, section 1). Linux uses all of them. The Linux baselines above ran on 4 | Up to the number of processors, for parallel builds and test suites. These are the long calls of 1.1 | several processors: first copies on different processors, later inside one world |
| Any PC without hardware virtualization | Everything is imitated in software | npm ran 26 to 39 times slower (speed, finding 12) | N1; named hosts only |
| Saving a step | Every changed page is summed with SHA-256 and written to the history disk. Version 1 sums in software | Measured on the build machine at three times of the day: 12 to 18.5 millionths of a second per page in software, 2.6 to 3.1 with the processor's SHA instructions (section 11). Copying the page costs 2.2 (speed, finding 5). For an install that writes 295 MB: about 0.9 to 1.4 s of sums (estimate), next to the 5.8 s that the install takes on Linux. So the save alone adds about 15% to 25% to row B8 while the sums are made in software (estimate) | SHA instructions; moments in memory |
| Running on after a save in memory | After each save in memory the world's mappings are gone and are built again by page faults (2.5, rules 5 and 6). Version 1 does not empty mappings at a save | not measured; rows B12 (d) to (f) measure it | a SNAP that keeps the mappings (2.5), if measured |
| Starting programs | One hop per call, two per page fault | Estimate: 0.5 to 1 times Linux's speed (speed, table) | map ahead; N11 |
| The network | One request crosses four programs that take turns of 10 ms (first-version, 7.2 and 8.7) | not measured | hand-over in the scheduler (5.4) |
| Memory | All files of a world are world memory (first-version, 8.6) | A template with big caches needs that much RAM once | loading on demand (section 9) |

### 1.5 What follows

1. We state speed per operation, with the rival named, never as "agents are N times faster".
2. Kernel work for speed goes into the long calls: never install twice, keep build caches in every copy, and later run copies on several processors.
3. The only route to a large gain for whole tasks is fewer model calls (section 6). That is unproven, and we claim nothing before our own test.
4. Until hardware virtualization and several processors work, a fair table shows us losing most rows that are not about copies. We publish it anyway (section 8).

## 2. World copies

### 2.1 One mechanism, four uses

A held moment is a frozen picture of a world's memory that costs almost nothing while nothing changes.

| Use | What happens | What Linux has for it today |
|---|---|---|
| Save a step | The world is frozen for a moment, a held moment is made, the world runs on. history writes the changed pages to disk from the held moment | snapshots of files (btrfs: 6 ms). For memory and programs, checkpoint tools; one research system reports 11 to 14 ms per checkpoint by its authors' account (research.md, agents, checker's additions) |
| Go back | The world's memory becomes the held moment again. No disk, no page sums | redo the set-up (5.8 to 8.8 s), or restore a file snapshot and start the programs again. One research system on Linux, DeltaBox, reports going back in 2 to 5 ms by its authors' account (research.md, agents, checker's additions; a search summary: read the paper before quoting it) |
| New world from a template | An empty world slot gets the template's memory | btrfs snapshot plus a container start (runc: 24 ms; speed, finding 6) |
| Trial copy | The same, from the world's present state. Kept or dropped later | research systems copy a small virtual machine in 0.73 to 0.79 ms by their own account. One, forkd (now called Sandstorm), reported 100 small virtual machines in 101 ms in its old README (research.md, agents, finding 9 and checker's additions; Linux, finding 12) |

So Linux tooling already reaches the range of our targets for each of these four. Our targets are not better numbers. They are the same range, built in, with memory and programs included, below root.

### 2.2 What version 1 has, and what is missing

Version 1 has exactly two worlds, made at start, and no copies (first-version, sections 1 and 6).

- Each world page has one RAM frame for ever (`World.frames`). Nothing is shared.
- A moment exists on disk only. Saving stops the world, sums every written page and writes it (9.3). Going back loads every page that differs from disk and checks its sum (9.4).
- The kernel has no allocator. Nothing is created or destroyed after the start (section 6).
- ABI 1 holds exactly two worlds. The start structures have two entries, history has two fixed views of world memory, three messages carry `full [2]`, the record shares are two times 45%, and there are two agent ports and two columns on the strip (first-version, sections 4, 5.2, 9.6, 11, 12, 13.1). The event bits of `WAIT` would have room for 5 worlds, but only for 14 wires (`fresh`, bits 48 to 61), of which 13 are used. So a third world needs a new ABI number, and tests W4, B5 and B13 need it too. W1 to W3 can run with the two worlds of ABI 1.
- Already right for copies: the tree on disk shares unchanged blocks between moments; the door's totals count all worlds; the door knows what each world has seen (10.6); PUT empties spaces and the world kernel finds its way again; every world page is reached through `frames`.

### 2.3 Frames, tables and held moments

All RAM that the floor does not use becomes one pool of frames. The kernel keeps three numbers per frame. As written below they cost 10 bytes per frame, which is 10 MiB for 4 GiB of RAM. If the list of free frames is kept in `page_of`, it is 6 bytes; the contract of the stage decides.

```rust
// Proposals for the copies stage (abi 2). Checked here: they compile for the bare target.
pub const WORLDS: usize = 128;      // world slots (version 1: 2)
pub const HELDS: usize = 64;        // held moments. A trial copy holds none of its own (2.9)
pub const LEAF: usize = 512;        // world pages in one leaf table (2 MiB)

struct Frames {                     // one for the whole PC
    uses: &'static mut [u16],       // per frame: how many leaf tables hold it.
                                    // for a leaf table: how many worlds and held moments point to it
    page_of: &'static mut [u32],    // per frame: which world page it is. The same in every world that shares it
    free: &'static mut [u32],       // stack of free frames
    n_free: usize,
}
enum HeldState { Free, Building, Frozen }
struct Held {                       // a moment in memory: frozen, never runs, mapped nowhere
    state: HeldState,
    pages: u32,
    top: u64,                       // its tables, in the same form as a flat view
    regs: WorldRegs,
}
struct WorldMore {                  // `World` loses `frames` and `dirty` and gets these
    top: u64,                       // the flat view is the table of this world
    written: &'static mut [u64],    // one bit per page: written since the last SNAP
    snaps: u64,                     // how often this world was frozen or made
    private: u32, limit: u32,       // frames only this world holds, and the most it may hold
}
```

- The flat view of a world (first-version, 5.3) is its table: world page `p` is found through one leaf table per 2 MiB. A world of 1 GiB has 512 leaf tables.
- A held moment has tables of the same form. They are mapped nowhere, so nothing can run in it or write to it.
- **The unit of sharing is the leaf table.** To freeze or copy a world, the kernel does not copy 262,144 entries per GiB. It lets the new owner point to the same 512 leaf tables and counts each one up.
- **Counting is lazy.** Sharing a leaf table changes only the count of that table. The counts of its 512 frames change later, when a world first writes into that 2 MiB region and gets its own copy of the leaf table.
- `page_of` lets the kernel find the world page when it only has the frame, for example when it removes a space entry.
- One frame of zeros stands for every page that was never written. A world then costs RAM for what it uses, not for its size. This frame is never counted in `uses` and has no `page_of`: one world of 1 GiB alone can hold it in 262,144 entries, more than a `u16` can count.
- The tables of spaces are no longer a fixed pool per world (first-version, 5.4: `pages / 64 + 512` frames, 18 MiB for a world of 1 GiB). They come from the frame pool when they are needed and count as frames of that world (`private`). Without this an idle copy could not cost less than its fixed pool.

### 2.4 New kernel calls

All but ZERO are for history, which already owns PAUSE, TAKE, PUT and RUN. Numbers 42 to 47 are unused in version 1. ZERO takes 20, one of the numbers that first-version, 18.2, keeps free; the Linux guest needs only 24 and 25 of that range (linux-programs.md, 5.2). The one list of numbers for all plan files is in road.md, section 8.

```rust
pub const SNAP: u64 = 42;  pub const COPY: u64 = 43;  pub const DROP: u64 = 44;
pub const PEEK: u64 = 45;  pub const POKE: u64 = 46;  pub const SEAL: u64 = 47;   // history
pub const ZERO: u64 = 20;                                                          // worlds, later
pub const BUSY: i64 = -7;   // MAP: this page is mapped somewhere else too; unmap it there first
pub const NOMEM: i64 = -8;  // no free frame
pub const fn held(n: u32) -> u64 { 256 + n as u64 }   // a "thing" is a world slot (0 to 255) or a held moment (256 and up)
pub const NOFRAME: u64 = 1 << 34;                     // event for history: a world stopped because no frame is free
```

| Call | Arguments | Result | Errors |
|---|---|---|---|
| SNAP | world, held, ptr to bitmap | number of pages written since the last SNAP, one bit per page. The held moment is Frozen and shares every frame with the world. The world's spaces are empty | STATE (world not Paused or Broken; held not Free), BAD, NOMEM |
| COPY | to, from | 0. `from` is a Frozen held moment. `to` is an Empty world slot: it becomes Paused, gets the registers, and `PUTBACK` is set. Or `to` is a Free held moment: it becomes Building | STATE, NOMEM |
| DROP | thing | 1 = call again, 0 = done. A held moment becomes Free, a world slot Empty. At most 64 leaf tables are freed per call | STATE (world Running) |
| PEEK | held, first page, ptr, n up to 256 | 0. Copies pages of a Frozen held moment to the caller | STATE, BAD |
| POKE | thing, first page, ptr, n up to 256 | 0. Writes pages into a Building held moment or a Paused world | STATE, BAD, NOMEM |
| SEAL | held, ptr to `WorldRegs` | 0. Building becomes Frozen | STATE, BAD |
| ZERO | first page, n | 0. The pages read as zero and cost no RAM until written. For the world kernel, so that freed memory is neither kept nor saved | BAD, BUSY (a space maps one of the pages) |

- ZERO is the last of these calls to be built, and only if B12 and B13 show the need.
- Going back is: PAUSE, SNAP (the state before, as in 9.4 step 1), DROP the world until 0, COPY from the held moment, POKE the new `epoch`, `moment` and `saved_at` into page 0 (first-version, 9.4 step 3; `saved_at` is new, see 2.9), RUN.
- When step CP2 is built, TAKE and PUT are no longer needed: SNAP and COPY do their work. history then stops mapping all world memory into itself (first-version, 5.2): it reads with PEEK into its device pool and writes with POKE. This holds in the fallback of 2.14 too; what stays there as in version 1 is the two worlds, their two wires and the disk format.
- `WAIT` gets one event bit for "some world wire has a message" and a call that says which. That is the new ABI number that road.md names. The ABI is the fixed form of the calls and structures between the kernel and the programs.

### 2.5 The rules that keep copies correct

1. **Shared things are never written.** A leaf table used more than once is read-only one level above it. A frame used more than once is read-only in its leaf table. The processor enforces both: on x86-64 a write is allowed only if every level of the page table allows it, so one cleared bit a level above protects all 512 entries.
2. **First write to a page.** If the leaf table is shared, the world gets its own copy of it, all 512 frames are counted up, and both copies lose their write bits. If the world is the only user of the leaf table again, but the table is still read-only from the last SNAP, the kernel clears the write bits of its 512 entries and lets the world write the table. Then: if the frame is used once, the write bit is set. If not, the kernel takes a free frame, copies 4 KiB, points this world at it and counts the old frame down. The page is marked in `written`.
3. **The kernel's own writes go the same way.** The kernel writes into world memory through its direct map (first-version, 7.3), where no write bit stops it. So every such write goes through one function that does step 2 first (changes-to-v1.md, CH-03). **And they must never need a frame at a moment when none can be given.** The kernel writes a thread's registers into its `Frame` whenever ENTER comes back, and PAUSE forces that (first-version, section 7). After a SNAP the page of that `Frame` is shared. So: at ENTER the kernel first makes the page of the `Frame` the world's own. If no frame is free, ENTER is put back onto its `syscall` instruction and the world is paused, as WAIT does it. Then coming back from ENTER, and PAUSE, never need a new frame. RECV and RANDOM do the same for the pages of their results.
4. **A space entry always points to the frame of the world's flat view.** A writable space entry exists only for a frame that is used once.
5. **SNAP and COPY empty all spaces of the world,** as PUT does in version 1. The world kernel maps again when a program faults (changes-to-v1.md, CH-04). This is a cost that version 1 does not have: version 1 empties spaces only when a world is put back, not at a save. Section 2.7 counts it.
6. **MAP counts.** The kernel counts the space entries of each page in spare bits of the page's flat-view entry. For this the world needs its own copy of the leaf table, so the first MAP into a 2 MiB region makes that copy. MAP with the write right on a shared frame does step 2 at once, if this world's spaces map the page nowhere else. If they do, MAP stops with `BUSY`; the world kernel unmaps the page there and asks again.
7. **A first write to a page that a space maps, through the flat view or by the kernel itself.** The frame must change, and the kernel cannot find the space entry that points to the old one. So it empties all spaces of this world and goes on. This is safe and slow. A good world kernel avoids it: before it writes through the flat view into a page that it has mapped read-only since the last SNAP, it unmaps the page. It learns of a SNAP from a new field `WorldInfo.snaps`.
8. **No frame leaves a world's hands while one of its space entries points to it.** This follows from 4 to 7. It is the rule that keeps worlds apart. Test W5 attacks it.
9. **Bounded work.** SNAP and COPY touch 512 entries per GiB. DROP works in pieces. The kernel never loops over all pages of a world with interrupts off. This is stricter than version 1, whose TAKE walks all tables of a world.
10. **No free frame.** The world that asked is paused and history gets `NOFRAME`. history drops held moments of the family that ran out, oldest first, and runs the world again. It never drops a held moment of another family to make room, and never the state of a trial copy, which exists in memory only. If nothing can be dropped, the agent gets a four-line error whose next step is `drop`. The floor's own memory is never part of the pool.
11. **A known leak between worlds of one template.** Rule 2 has a fast path (set a bit) and a slow path (copy 4 KiB). By timing its own first writes a world can learn which pages another world from the same template has already written. It learns no content. This goes on the limits page of the copies stage.

Two things are left for later, each with its trigger.

- **Repair in the kernel.** The kernel could remember where each page is mapped and repair rule 7's case itself: faster, about 120 more kernel lines and 8 bytes per mapped page (estimate). It is built if W2, run from a Linux program, takes more than 2 times Linux's time on the benchmark machine.
- **A SNAP that keeps the mappings.** SNAP could clear the write bits of spaces in place where it now empties them, so that running programs keep their mappings. It is built if row B12 (e) is more than 10% slower with a save than without one, or B12 (f) more than 5% (both numbers are proposals).

`written` replaces the dirty bits of version 1. After a SNAP every frame is shared, so every first write passes step 2. Finding the written pages of a 1 GB world no longer needs a walk through all page tables (0.9 to 1.6 ms in the emulator; first-version, 17.1).

### 2.6 Why 4 KiB pages with shared tables, and not 2 MiB pages

| | Pages of 2 MiB | Pages of 4 KiB, tables copied | Pages of 4 KiB, leaf tables shared |
|---|---|---|---|
| Entries touched to copy 1 GiB | 512 | 262,144 | 512 |
| Copy of 1 GiB, measured on Linux | 0.6 to 1.0 ms | 9 to 19 ms | not in Linux. A research patch reports a 65 times faster fork at 1 GB by its authors' account (speed, finding 5 and checker's added facts) |
| First write after the copy | measured on Linux: 0.62 s per GiB, so no gain. A system that kept the big page whole would copy 2 MiB at each first write | 0.58 s per GiB, 2.2 millionths of a second per page | the same, plus one leaf table per 2 MiB region: 1.0 to 1.6 millionths of a second in a model with everything in the processor's cache, about 16 with cold caches (section 11) |
| What a save must sum | whole 2 MiB units: up to 512 times more bytes per changed byte, at 12 to 18.5 millionths of a second per 4 KiB | changed 4 KiB pages | changed 4 KiB pages |
| RAM for a copy that writes little | 2 MiB per touched region | 4 KiB per page, plus all tables: 2 MiB per GiB | 4 KiB per page, plus 4 KiB per touched region |
| Fits Linux programs | they map and protect single 4 KiB pages; MAP works in 4 KiB units (first-version, section 7) | yes | yes |

**Decision: 4 KiB pages, leaf tables shared.** Big pages make the copy itself short and then make everything after it worse: the save, the memory, and the first writes. Shared leaf tables touch the same 512 entries per GiB and keep the 4 KiB grain. Linux itself does not share them, so this is one place where a new kernel can be ahead of stock Linux (speed, checker's added facts). The research patch is a change to the Linux kernel: read its paper, do not open or translate its code (first-version, rule 2).

### 2.7 The cost model

| Step | Linux, measured (speed, finding 5) | Pilot OS: mechanism | Target or estimate |
|---|---|---|---|
| Freeze a world (SNAP) | copy of page tables: 9 to 19 ms per GiB; 0.6 to 1.0 ms with 2 MiB pages | 512 leaf tables per GiB counted up; spaces emptied | target: 1 ms or less per GiB in use. The table work alone took 1.3 millionths of a second per GiB in a model, best of 200 repeats with everything in the processor's cache, and 14.6 with cold caches (section 11) |
| Make a world from a held moment (COPY) | the same | 512 entries per GiB copied; one world slot filled | target: 1 ms or less per GiB |
| First write into a 2 MiB region | none | copy one leaf table, count 512 frames | estimate: 2 to 16 millionths of a second; model: 1.0 to 1.6 in cache, 15.8 cold. A program that writes one page here and one there pays the cold price each time: about 8 times what Linux pays for a first write |
| First write to a page | 2.2 millionths of a second | one fault, one 4 KiB copy | target: 2.5 or less through the flat view. Estimate: 3.5 to 4.5 when a Linux program writes, because its write goes by way of the world kernel (rule 6) |
| A copy rewrites all its memory | 0.58 to 0.62 s per GiB, also with 2 MiB pages | the two rows above | two targets: through the flat view 0.7 s or less per GiB; from a Linux program 1.2 s or less per GiB (estimate from the row above: 0.92 to 1.18 s). The world kernel may map up to 256 pages ahead with the write right after a write fault to come nearer to the first; what that costs in RAM is measured in W2 |
| End a copy that wrote nothing | about 20 ms per GiB in the research (fork and the child's exit together: 35 to 44 ms for 1 GiB); 10 to 16 ms per GiB in a small test by the checker of this plan | regions never written: one count each | target: 0.1 ms per untouched GiB |
| End a copy that rewrote all | 26 to 31 ms per GiB in the same small test (256 and 512 MiB, three rounds) | 512 counts per region, and frames go back to the pool | target: 25 ms or less per rewritten GiB. Model, counts only: 0.43 ms per GiB in cache, 4.3 cold |
| A page touched again after a SNAP | none: Linux does not empty the mappings of a running program when a snapshot is taken | one FAULT and one MAP: two hops (5.3) | not measured; estimate: 2 round trips, so 2 millionths of a second at the target of row B11 |
| First MAP into a 2 MiB region after a SNAP, also for reading | none | one leaf table copied, 512 counts (rule 6) | as "first write into a region": 2 to 16 millionths of a second (estimate) |
| A call of the world kernel that writes into a page a space maps read-only (`read`, `stat`, a signal frame) | none | UNMAP first, or all spaces of the world are emptied (rule 7) | not measured |
| Sum one changed page for the disk | none | SHA-256 over 4 KiB | measured on the build machine: 12 to 18.5 millionths of a second in software, 2.6 to 3.1 with SHA instructions |
| Write one changed page | on Linux, one file of 256 MiB written and flushed: 0.07 s per 100 MB, about 2.9 millionths of a second per page (speed, finding 12) | history's own driver: one queue, one request at a time, through its 4 MB pool (first-version, 14.1 and 5.5) | not measured on our driver. In the emulator a 4 KB write took 62 to 128 millionths of a second (first-version, 17.1). X3 measures it |
| The tree nodes of a save | none | every changed leaf, middle and root node is summed and written too (first-version, 9.3 step 3). A leaf node holds 128 pages | one node per 128 changed pages if they lie together; up to one node per changed page if they are spread |
| One record with flush | none | as in version 1 | 0.4 to 1.0 ms in the emulator (first-version, 17.1). On Linux on the build machine's virtual disk one 4 KiB write with a flush took 0.19 ms (the checker of this plan, median of 100). Not measured on a real disk; X3 measures it |
| Keep a trial copy | none | every page the copy changed is summed and written, then the record (2.9) | no target. Estimate: 3.9 to 5.6 s per GiB it changed with sums in software, about 1.5 s with SHA instructions |

The public test shows the copy, the rewrite, the end and the cost of keeping together, always (speed, checker's remarks; claims.md, entry 2.16).

**What a held moment costs the running world.** On one processor, a save in memory makes each step of a kept world dearer than in version 1, not cheaper: the sums and the disk writes are the same, history takes the processor for them (first-version, 7.2), and after the SNAP the programs fault their mappings in again. The gain of the held moment is in going back and in copies. Row B12 shows both sides.

### 2.8 Moments in memory, moments on disk

**Saving a step of a kept world.**

```
1 PAUSE, SNAP into a free held moment          the world stands still only here
2 RUN the world again
3 history reads the changed pages with PEEK, sums them and writes them, then the tree nodes
4 FLUSH, record group (MOMENT, STEP), FLUSH     as in first-version, 9.3
5 only now the agent sees the result             "record first" stays as it is
```

Example, an estimate from the measured parts. A step changes 2 MB, which is 512 pages. Sums: 6 to 9.5 ms in software. Disk: about 1.5 ms, if our driver writes as fast as Linux did, and two flushes. With the flush time of the build machine the answer comes about 10 to 14 ms after the command ends. This holds if the 512 pages lie together. If they are spread over a world of 1 GiB, about 450 leaf nodes, 16 middle nodes and the root change too (own sum: 2,048 leaf nodes, of which a share of 1 - e^-0.25 is hit), and the time about doubles. With 100 MB changed, the sums take 0.3 to 0.47 s and the disk 0.07 s.

On one processor step 2 helps little, because history goes first whenever it has work (first-version, 7.2). The gains of the held moment are elsewhere: going back and copying need no disk, and the standstill is short.

**Which moments are held.** Per kept world: the newest 8 moments that ended a step, the present one, and every template. Up to 64 in all. A trial copy holds no moment of its own (2.9), so 100 trial copies need one held moment, the one they were made from. Held moments keep the old frames of pages that changed since, so they use RAM. history drops the oldest when held moments use more than a quarter of the pool, and at once on `NOFRAME`. A dropped held moment is still on disk if its world is a kept world. The numbers 8 and a quarter are proposals to be tuned.

**Going back.**

| The moment is | Path | Cost |
|---|---|---|
| held in memory, and nothing changed since the last save | PAUSE, SNAP, DROP, COPY, record BACK, RUN | target: 20 ms or less without the flushes, plus the flushes of one record. No page is read and no sum is made for the moment we go to |
| held in memory, but the world changed since its last saved moment | the same, after that state is saved as in 9.4 step 1 | the sums and disk writes of that save are added: about 3.9 to 5.6 s per changed GiB with sums in software (estimate). This is the usual case when a job has wrecked the world |
| on disk only | take the newest held moment as base; COPY it into a Building held moment; compare the two trees on disk; read each page that differs, check its sum, POKE it; SEAL; then as above | no target. Estimate per GiB that differs: about 4 to 6 s with software sums, about 1.5 s with SHA instructions (0.7 to 0.8 s sums and about 0.7 s disk, if the disk reads as fast as it wrote) |

So "back in milliseconds" is true only for a held moment and only when nothing changed since the last save. The public sentence gives all three cases (claims.md, entry 2.18).

**Timer saves.** Version 1 saves a world that has run for 10 s (9.3). A long install or build then pays the sums in the middle of its work. Proposal: timer moments are held in memory every 10 s and written to disk every 60 s. Row B12 measures the cost first.

**SHA instructions.** The sums, not the copying, set the cost of saving and loading (road.md, Q6). Checked here: the library's own switch for the SHA instructions does not compile for the bare target (the compiler stops with an internal error), but assembly written in the source file does. So history can sum with the processor's instructions through about 100 to 150 lines of our own assembly (estimate). It is trusted code. It is tested against the software sums on every page of a test world, and it is used only when the processor says it has the instructions; not every processor has them, so the software way stays. Which hosts have them was not checked.

### 2.9 The record and the disk

A copy is a new world in the record. Record kinds, written by history. Kind 19 is `SHOWN` in version 1, so these start at 20 (road.md, section 8):

| Kind | Name | Body |
|---|---|---|
| 20 | COPY | world u8 (the new slot), number u32 (never used twice on one disk), from u8, moment u32 (all ones = the parent's state at this record, which is in memory only), kind u8 (1 trial copy, 2 world), by u8, name str |
| 21 | KEEP | world u8 (the parent), copy u8, moment u32 (the parent's new moment), kept_as u32, by u8 |
| 22 | DROP | world u8, why u8 (1 agent, 2 owner, 3 another copy was kept, 4 start) |
| 23 | PIN | world u8, moment u32, on u8, name str (a template) |

- **Who is the parent.** `MOMENT.parent` stays a moment number of the same world. The link to the other world is the COPY record. Moment 0 of a new world of kind 2 *is* the parent's moment: its MOMENT record carries the same root reference, so it needs no new block. A trial copy has no MOMENT record at all.
- **`world` is a slot.** Slots are used again after DROP. The `number` in COPY tells two lives of one slot apart. No record of version 1 changes. Moment and step numbers of a slot go on counting when the slot is used again, so the rule "never reused" of first-version, 9.2, still holds.
- **How blocks are shared.** The tree already shares unchanged blocks between moments of one world. A copy shares whole trees with its parent in the same way. Nothing new is needed on disk, except the rule of changes-to-v1.md, CH-06. A shared block counts in the share of every world that reaches it (first-version, 9.6). One damaged shared block then damages every world that reaches it; version 1's test T09 (a) is written for worlds that share nothing, and the contract of this stage must write it again.
- **Shares for worlds that come and go** (a proposal; the contract of the stage fixes it). Version 1 gives each of its two worlds a share of the page area and 45% of the record area (first-version, 9.6). With more worlds the image file names how many *kept* worlds the disk allows (`kept_worlds`, for example 8). The page area and 90% of the record area are divided among that many. A kept world gets its shares when the owner makes it, and the screen refuses when none is free. A trial copy has no share of its own: it writes no pages, and its records use its parent's record share.
- **A trial copy writes no pages and has no moments of its own.** Its steps write STEP records and nothing else. `back` inside a trial copy returns it to the state in which it was made. After a power cut the trial copies are gone: history writes DROP with why 4 for each, and the parent is at its last moment on disk.
- **KEEP.** The parent's slot gets the copy's memory. history then saves a normal moment for the parent: every page whose frame differs from the parent's last saved moment is summed and written, before the agent gets its answer. So a trial copy only puts the disk work off. If it changed 1 GiB, keeping it takes about 3.9 to 5.6 s with sums in software (2.7). All other trial copies of the family are dropped.
- **What thinning must respect.** (1) A block is free only when no kept moment of any world reaches it. (2) `keep` runs per world and also keeps every pinned moment. (3) The blocks of a dropped world are free only after its DROP record is on disk, as with THIN.
- **Start.** history loads each kept world's present moment as today. Trial copies do not come back.

`WorldInfo` on world page 0 gets four fields after the ones of version 1:

```rust
#[repr(C)]
pub struct WorldInfo2 {             // abi 2: the 80 bytes of version 1, then four new fields
    pub magic: [u8; 8], pub abi: u32, pub pages: u32,
    pub epoch: u64, pub moment: u32, pub wire: u32,
    pub seed: u64, pub seed_len: u64, pub name: [u8; 32],
    pub snaps: u64,                 // a new number each time this world was frozen (SNAP) or made (COPY)
    pub number: u32,                // the world number of the COPY record
    pub kind: u32,                  // 0 world, 1 trial copy
    pub saved_at: u64,              // kernel time (since that start) at which the state it came back to was frozen
}
```

A copy lives in another slot and has another wire than its parent. So after every put-back and in every new copy the world kernel reads `WorldInfo` again: `wire`, `pages`, `name`, `number`. It keeps no value of it from before (changes-to-v1.md, CH-04). `saved_at` lets the world kernel set its steady clock exactly after a put-back, with no guessed constant (linux-programs.md, 3.2).

### 2.10 The door

The research is clear that copying a running machine is dangerous for what leaves it. Firecracker's own documents call resuming one snapshot twice insecure, because identifiers, random numbers and tokens repeat. One study turned restores into a double payment (research.md, agents, finding 11; Linux, finding 12). The advice there: do not sell the speed of copies, sell correct copies. So these rules are part of the mechanism, not an extra.

These rules are the one answer for copies at the door. [any-ai.md](any-ai.md) refers to them for model calls and keys.

1. **A copy is a world that went back while the original went on.** The door gives it the parent's list of what it has seen, cut at the COPY record (first-version, 10.6). It gets its own wire. What was open in the parent is treated in the copy as after any put-back (first-version, 8.2): an open read fails with "connection reset"; an open send is asked again with `had`, and the door answers it from the parent's send, which is no new send, so rule 2 does not hold it; an open model call fails with "connection reset" and is never sent again by the world kernel (any-ai.md, 2.4). No live connection is ever shared.
2. **A trial copy cannot send.** Every new send from a trial copy is held with the reason "trial copy". It is not shown to the owner and does not count in a total. A program gets status 403 with `{"held":N,"say":"This is a trial copy. It cannot send. Use the keep tool, then run the same command again."}`. At most 16 sends wait per trial copy.
3. **Keep, then judge.** When a copy is kept, its waiting sends go through the rules of first-version, 10.2, from the start, as new requests. The waiting sends of the dropped copies are withdrawn.
4. **Reads follow the place's rule,** in a trial copy too. An install must be able to fetch. Each read is recorded with the copy's slot.
5. **Model calls follow the model place's rule,** in a trial copy too (any-ai.md, DP6). An agent program that lives in the copy needs its model. Each call is recorded with the copy's slot. It counts in the limits of the model place, which are for all worlds and copies together, so 100 copies cannot spend 100 times the limit. The bytes of its request lie in the body share of the parent.
6. **One label for all worlds and all copies,** as in first-version, 10.7. Version 1 has one label for both worlds, because the door cannot know whether one agent works in both, and test T16 (b) proves it with the broken build `bad_label_world`. Copies change nothing in that: a read or a model call in any trial copy counts everywhere. Only the owner clears it.
7. **Totals count all worlds,** as in version 1 (10.7). A `once` value counts for all worlds (10.2, rule 4). Rule 5 of 10.2 also holds when the same request bytes were asked by the parent after the copy was made.
8. **Fair shares.** The limit of three senders and 64 waiting requests (first-version, section 11) holds per family, not per copy. A trial copy uses the record share and the body share of its parent.

### 2.11 Identity, random numbers and keys

- **Identity.** Each copy has its own slot, its own world number, its own wire and a new `epoch`. The door knows a world by the wire a request came on, never by something stored in the world. So a copy cannot pass as its parent.
- **Random numbers.** The world kernel keeps no random state. `getrandom`, `/dev/urandom` and the start bytes of each new program come from the kernel's RANDOM call when they are asked for (changes-to-v1.md, CH-05). So every copy gets new bytes at its next request.
- **What stays a limit.** A program that took random bytes before the copy and keeps its own generator will give the same numbers in each copy. This is the limit of first-version, 18.1, and now it matters more. Test W7 lists which runtimes repeat. What must be unique outside (a `once` value, an encrypted connection) is made by the floor, not by the copy.
- **Keys.** No key is ever in a world (first-version, 13.2). So a copy holds no key and nothing has to be changed in it. A copy can use a key only through the door, for what the place's rules allow, and a trial copy only for reads and model calls. A sign-in token that a program keeps inside a world is copied with the world (any-ai.md, 4.6).
- **A Linux guest in a copy.** A guest kernel keeps its own pool of random numbers in its memory, so every copy of a world with a running guest starts with the same pool. The monitor must tell the guest that it was copied (linux-programs.md, 5.3).

### 2.12 What the agent sees

Proposed tools. The door serves them, so they work in a wrecked world too.

| Tool | Arguments | What it does |
|---|---|---|
| `copy` (tool 12) | `count`? 1 to 100, `from`? (a moment or a template name), `note`? | makes trial copies of this world and answers with their numbers. One call is one SNAP, `count` COPY calls and one record group |
| `keep` (13) | `copy` | this world becomes that copy. The state before is kept as a moment. All other trial copies are dropped. The answer comes when the copy's changed pages are on disk (2.9) |
| `drop` (14) | `copy` | ends a trial copy |
| `run`, `job`, `read`, `write`, `steps`, `back` | new: `in`? (a copy number) | work inside a copy. `back` in a trial copy has no `to`: it goes to the state in which the copy was made |

A new world that may send is made by the owner on the screen, from a template. With these three tools the list has 14; any-ai.md adds `get` and `put` as tools 15 and 16. Each tool description is sent with every model call (section 6), so the texts stay short.

Not settled: when the agent program lives inside the world, a copy contains a second agent. Who runs in the copy? See section 12.

### 2.13 Targets per operation

All are targets until measured on a machine with hardware virtualization.

A target is the time without flushes, and the number of flushes is named beside it, because nobody has measured a flush on a real disk for us (2.7).

| Operation | Target | Flushes | What makes it reachable | Row |
|---|---|---|---|---|
| World stands still for a save | 1 ms or less per GiB in use | 0 | 512 shared leaf tables per GiB | B12 |
| `copy` of a world with 1 GiB in use (a trial copy) | 2 ms or less for the tables | 1: the COPY record is a plain record (first-version, 9.3: steps 5 and 6 only) | SNAP and COPY, then one record. No page is written to disk | B3, W1 |
| Request to first output in a trial copy made from a template | 10 ms plus the program's own start. The clock starts when the tool call reaches `port` | 2: the COPY record and the STEP record of the first command. In a kept world the step is a save, with two flushes of its own | COPY from a template | B1, B2 |
| Back to a held moment, nothing changed since the last save | 20 ms or less | 1 (BACK) | no disk read, no sums | B4 |
| Back to a held moment after changes | no target; the time per changed GiB is published | 3 | the save of 9.4 step 1 comes first | B4 |
| Back to a moment on disk | no target; the time per GiB that differs is published | 1, after the reads | section 2.8 | B4 |
| The copy rewrites 1 GiB | 0.7 s or less through the flat view; 1.2 s or less from a Linux program (estimate) | 0 | 4 KiB copies, one fault each | B3, W2 |
| End a copy | 25 ms or less per rewritten GiB | 1 (DROP) | counts, in pieces | B3, W3 |
| Keep a trial copy | no target; estimate 3.9 to 5.6 s per GiB it changed with sums in software, about 1.5 s with SHA instructions | 2 | 2.9 | B3, B5, W9 |
| Make 100 trial copies | 1 s or less | 1 | one `copy` call with count 100: one SNAP, 100 COPY, one record group | B5, W4 |
| RAM for one idle copy | 1 MiB or less | | shared tables; space tables on demand (2.3); the two queues of its wire are 256 KiB (first-version, section 6) | B13 |

With one processor, copies do not run side by side. A hundred copies that each run the tests take a hundred times the time of one. Copies give a fresh workspace and a cheap way back. Speed from running them at the same time needs several processors (section 9).

### 2.14 Order, cost, tests, and when we drop it

**Order.** This is workflow N4 of road.md, after N0b and N1.

| Step | What | Tests |
|---|---|---|
| CP1 | A model on an ordinary computer: the rules of 2.5 as a library without any kernel call, as version 1 does for its own libraries (first-version, 14.1). Random sequences of operations are checked against plain full copies | no page ever differs; every count equals the true number of holders; no frame is used after its count reached zero |
| CP2 | Kernel: pool, counts, copy on write, SNAP, COPY, DROP, PEEK, POKE, SEAL. history: held moments, saving from them, going back from memory and from disk. Still the two worlds and wires of ABI 1 | W13, W14, T11 again, and T01 to T24 again |
| CP3 | ABI 2: world slots and their wires, the new events, new worlds from templates, records COPY, DROP and PIN, shares for kept worlds (2.9). Its tests make a world with the owner's keys through QMP, because the agent's tools come in CP4 | W1 to W3, W5, W7, W8, W11 |
| CP4 | Trial copies: the door rules of 2.10 and the three tools | W4, W6, W9, W10, W12 |
| CP5 | Measure on the benchmark machine | B1 to B5, B12, B13 |

**Cost in trusted lines** (estimates, per floor part, because first-version, 14.1, limits each part and T22 refuses a part that is one line over):

| Part | Limit | CP2 | CP3 and CP4 | Later, each only if measured |
|---|---|---|---|---|
| kernel | 4,100 | 450 to 650 (pool, counts, copy on write, six calls) | 150 to 250 (slots, events) | repair in the kernel 120; changes 2 and 4 to 7 of 5.4: 130 to 250 |
| history with histfmt | 2,000 (1,983 used on 27 December 2026: docs/build-notes/record.md) | 200 to 300 | 150 to 200 | SHA instructions 100 to 150 |
| door | 1,800 | 0 | 250 to 350 | |
| abi, checks, rt, seal | 1,200 (809 used on 24 December 2026: docs/build-notes/foundation.md) | 30 | 20 | |
| all | 12,000 | 680 to 980 | 570 to 820 | 350 to 520 |

Together about 1,250 to 1,800 for copies, and 1,600 to 2,320 with everything this file names for later. The split between CP2 and the rest is our own guess: nobody has written this code. About 100 to 150 lines of version 1 fall away (TAKE's walk, PUT, history's big mappings). The limits of first-version, 14.1, add up to exactly 12,000, so room exists only where a part of version 1 ends below its limit. N0b counts that. The table for all four plan files, and the order in which wishes get room, is in road.md, question Q3.

**Cost in RAM**: 10 bytes per frame (2.3); per world slot 256 KiB for its wire and 32 KiB of `written` bits per GiB; per held moment 4 KiB per GiB plus the frames that changed since.

**New tests.** W1 to W8 are in road.md. W6 there is read with the rules of 2.10: its copies are worlds made from a template, or a trial copy after `keep`, because a trial copy cannot send at all; and it has one more case, a send from a trial copy, which must be held as "trial copy". This file adds:

| Test | Do | Pass | Broken build |
|---|---|---|---|
| W9 A trial copy cannot send | In a trial copy, POST to notes with a program and with the `send` tool. Then `keep` | Before `keep` the server's log is empty and both get "held". After `keep` and the same two sends again, the log has exactly one request for each of the two. Sister copies are gone and their sends are withdrawn. The time of `keep` is printed | `bad_trial_send`: the log is not empty |
| W10 Power cut with trial copies | Kill QEMU while three trial copies run steps. Start again | The copies are gone and the record has DROP with why 4 for each. The parent is at its last moment on disk. Reads made by the copies are in the record. `check.py` is content | `bad_trial_ghost`: a slot still counts as a world |
| W11 Shared blocks and thinning | Make world B from a moment of A. Thin A until that moment is gone. Drop A | Every sum of B's present moment is still right | `bad_free_shared`: `check.py` names missing blocks |
| W12 No memory left | Copies write until the pool is empty | The strip moves, F12 works, the canaries are unchanged, the other family's counter goes on, the other family can still go back to its newest moment, the agent gets the four-line error | `bad_quota`: the other family stops. `bad_frame_late`: ENTER comes back with no frame for the registers, and the world's memory is wrong after `back` |
| W13 The work of a copy does not grow with the pages | SNAP and COPY a world of 64 MiB and one of 1 GiB, all pages written. The kernel prints how many entries of flat-view tables it read or wrote. Emptying the spaces and copying the `written` bits are printed apart | At most 512 entries per GiB plus 16 for each call (48 for the small world, 528 for the large one). This runs in the emulator: it counts work, not time | `bad_eager`: 262,144 entries per GiB |
| W14 Back from memory is back from disk | Go back to a held moment. Take the sum over pages 1 to the last. Drop the held moment, go back to the same moment from disk | Both sums equal `check.py --mem` | `bad_held`: the held moment follows later writes |

**When we drop or shrink it.**

This is the one fallback rule for copies; road.md, stage 2, refers to it. The line limit is fixed, so the question is only what fits.

- **The lines for CP3 and CP4 do not fit:** build CP1 and CP2 only. That gives held moments and `back` from memory for the two worlds of ABI 1, for the CP2 column of the table above. There are no copies, no templates and no third world. No public text leads with copy speed, and rows B1 to B3 and B5 are printed as "not built".
- **Not even CP2 fits:** version 1's `back` from disk stays as it is. Rows B4 and B12 are measured on it.
- **Time:** if CP3 and CP4 are not done 8 weeks of work after N1 to N3 have passed (the number is a proposal), the release goes out with what is built, by the same rule.
- A copy takes longer than 100 ms after tuning (road.md): copies stay a feature, the numbers are published, the sentences of entries 2.16 and 2.17 are not used as a lead.
- On the benchmark machine a plain Linux virtual machine with snapshot tools does rows B1 to B5 as fast, memory and programs included: we do not say "faster". We say what is ours: built in, below root, one record.

## 3. Caches inside the world

Every copy takes over all files of its parent. So what is installed, downloaded or built once is there in every copy, with no cache mounts and no set-up.

| What is kept | Measured on Linux (speed, finding 4) | In a copy |
|---|---|---|
| Installed packages (`node_modules`, a Python venv) | fresh `npm ci` 7.7 to 8.8 s | already there; the copy itself is the cost |
| The download cache (npm's `_cacache`, pip's cache) | `npm ci` falls from 7.7 to 8.8 s to 5.8 s; bun from 0.54 s to 0.083 s | already there; fewer reads through the door and fewer READ records |
| Build caches (Go's build cache, a `target/` folder, ccache) | a small Go program: 10.9 to 18 s with an empty cache, 0.38 to 0.58 s warm, a factor of about 30 | already there |
| A reset | `rm -rf` and `cp -a`: about 2.6 s. Deleting a btrfs snapshot: 4 ms | `back` to the template |

**What the default world image sets up.**

1. Nothing special for the tools: npm, pip, Go and cargo already keep their caches under `/root` (checked here: `/root/.npm`, `/root/.cache/pip`, `/root/.cache/go-build`, `/root/go/pkg/mod`, `/root/.cargo`). The image only makes sure that no script cleans them and that none lies on a path that is not saved. In version 1 there is no such path: the whole world is saved.
2. A template is pinned **after** the first install and the first build of a project, not before.
3. The places for package registries stay open for reading, so a miss in the cache still works. Each miss is one recorded read.
4. No setting that changes what a tool decides. For example npm's `prefer-offline` stays at its default, which is off (checked here with npm 10.9.9). Switched on, it could hide a newer package; that is our own reading and was not tested.

Later, and only if ZERO is built (2.4): files that a process frees are given back with ZERO, so that deleted caches are neither kept in RAM nor saved. Until then a deleted cache still costs its RAM and its place in the next save.

**Honest limits.** Against a Linux folder that is already warm, the gain is 1 time. The large factor is against fresh containers without a cache (speed, table). Caches are world memory: the test project alone is 295 MB. A poisoned cache is copied too; the template is the clean state to go back to.

**Test.** Rows B1 and B9. **Cost:** no trusted lines without ZERO. **Drop rule:** none.

## 4. Starting heavy runtimes from a ready copy

**Measured on Linux** (speed, finding 7 and checker's added facts):

- A fresh `python3 -c pass` takes 11.9 ms. A `fork()` of a Python that is already started, with many modules loaded, takes 1.23 ms. About 10 times.
- A fresh `node -e 0` takes 21.3 ms. A fresh Node already has 7 threads. `fork()` copies only the thread that calls it, so a plain fork cannot copy a started Node.

**What our design changes.**

1. **A world copy copies everything,** all threads of all programs. A template can hold a started Node or Python that waits for work. Every copy of that template has it, at no extra cost. This fits trial copies: the copy runs one command and is dropped.
2. **Inside one world** Python can use the fork way as on Linux today. For Node the world kernel could offer a copy of one whole process with all its threads, because threads are its own objects (first-version, section 6). The research found no Linux call that copies a whole environment (research.md, Linux, finding 11).
3. An unchanged tool calls `node` by name. So a small stand-in named `node` must hand arguments, environment, folder and open files to the waiting process. It must fall back to a fresh start for options that only work at start.

**Risks.**

- Threads: a C library may keep a thread's number in its own memory. A copied thread would then carry the old number, and programs that depend on it may fail. Not checked.
- Compiled code: the copy keeps the machine code that the runtime made, which is the gain. It also keeps every start-time setting.
- Random seeds: all copies share the seeds that the runtime took at start (2.11). Even the newest copying system in the research says that its copies share one random stream until each is given a new seed (research.md, Linux, finding 12). For `Math.random` this is a nuisance. For keys and tokens it is a safety fault.
- Open things: an event queue or a pipe between threads must be copied, not shared, or two processes wake each other.

**The experiment that decides (X1).** First in worldhost on Linux, then in a world.

| Part | Do | Pass |
|---|---|---|
| a | Python by fork inside a world, 100 starts each way | same output; 5 times faster than a fresh start in the same world. On Linux the research measured about 10 times for this (1.23 ms against 11.9 ms) |
| b | Two templates. (i) plain: a trial copy, then `node` with the script. (ii) ready: a trial copy of a template with a waiting Node, and the script handed over. 100 copies each run one of 20 scripts (timers, files, a worker thread, a child program, a watcher, crypto). The copy time and the rest are printed apart | 100 of 100 outputs of (ii) equal those of (i); `crypto.randomBytes` and `randomUUID` differ between copies; (ii) is at least 15 ms faster than (i) from request to output and at least 2 times faster in all (proposals) |
| c | Node copied as one process inside a world, same 20 scripts, against a fresh `node` in the same world | as b |

Why not "5 times" for b and c: a ready Node comes through a world copy, and the copy alone may take 10 ms (2.13). A fresh `node -e 0` takes 21.3 ms on Linux, and row B7 allows 2 times that here, 42.6 ms. So the best possible ratio is about 4, and against Linux's own fresh start about 2.

Adopt each part only if it passes. If b or c fails on random values, that part is dropped, not patched. No claim before this (claims.md, entries 2.21 and 3.9). Cost: no trusted lines for a and b; c is world kernel code.

## 5. The Linux-call path

### 5.1 The three rules from the research

(research-2, speed, finding 11 and recommendation 5)

1. **The hottest calls never cross to another program.** In one warm `npm ci` there were 821,082 to 833,115 calls: 54% futex, 8% to 9% epoll_pwait, 36% file calls.
2. **A call is handed over on the same processor core,** with a round trip of about 1 millionth of a second, checked on every change. The fastest known small kernel needs 0.40 to 0.53 millionths of a second. Across two cores a message cost 24 to 35 millionths of a second on the test machine, and 67 to 176 under load.
3. **No state is kept in two places.** One shipped microkernel system reports about 2 times slower work where two services kept the same state (search summary). gVisor made `stat` more than 2 times faster by ending a message per file operation (speed, finding 11 and checker's added facts).

### 5.2 What in version 1 already fits

- **Rule 3.** The world kernel answers every Linux call itself. Files, pipes, processes and sockets all live in it (first-version, 8.6 and 14.3). There is no file server and no second cache. File bytes are world pages and are mapped in place (8.1).
- **Rule 2, the core.** Version 1 has one processor. A call is always answered where it was made.
- MAP takes up to 256 entries in one call (section 7), so the world kernel can map ahead.
- Calls that are refused are counted in `/proc/pilot/refused` (8.4).
- A world that waits costs nothing (T21).

### 5.3 What does not fit

| What | Where | Why it costs |
|---|---|---|
| Every Linux call leaves the program: program, kernel, world kernel, kernel, program | section 7, ENTER | Rule 1 is not met for any call, also not for futex and getpid |
| Clock reads are real calls on purpose | 8.5: about 16,400 `clock_gettime` in one install | Linux answers them inside the program. Seven of eight traced workloads made no real clock call (Linux programs, finding 12) |
| The cost of one round trip | 17.1: 8.6 to 11.6 millionths of a second in the emulator, 28 in worldhost. On a real processor 2 to 3 for a whole Linux call, measured on 27 December 2026 on nested machines ([tried.md](../build-notes/tried.md), section 3) | The target is 1 |
| Each crossing changes the address space with PCID off. PCID is a processor feature that keeps the address cache across such a change | section 7, TAKE; 15.3 | The processor's address cache is emptied twice per call. Version 1 needs this for its dirty bits |
| The FXSAVE state, which holds the floating-point registers, is swapped at every change | 7.3 | 512 bytes saved and loaded per crossing, also when the same thread goes on |
| Return to ring 3 only with `iretq` | 7.3 | `iretq` is the general way back. The instruction made for returning from calls is shorter. How much that costs is not measured |
| 27 calls may answer -38 at first | 8.4 | programs then try another way, which costs calls |
| A page fault crosses twice | FAULT, then MAP, then ENTER | program start is mostly page faults |

Estimate of what the hop costs on a warm `npm ci` of 5.8 s, from the call count: 0.4 s at 0.5 millionths of a second per call (7%), 0.8 s at 1 (14%), 1.7 s at 2 (29%). The count was taken under a tracer and is not exact (speed, finding 11).

Not in that estimate, and each makes the ratio worse:

- **Page faults.** Each costs two round trips. Counted on Linux by the checker of this plan: `/bin/true` makes 29 calls and 57 page faults, `node -e 0` 661 and 1,242, `npm --version` 2,619 and 2,244. So for program starts the faults cost more than the calls. The fault count of `npm ci` itself is not known; X3 reports it next to the call count.
- **First writes after the last save.** About 72,000 pages for 295 MB, at 3.5 to 4.5 millionths of a second each (2.7): 0.25 to 0.32 s (estimate).
- **The save after the command:** the sums of 1.4, the tree nodes, two flushes.
- **The 5.8 s were measured on Linux with 4 processors.** The Linux time on one processor, which 5.5 compares with, is not measured.

### 5.4 What we do about it, in this order

First measure (X3), then change. Each change is kept only if row B8 gets at least 5% better or row B11 at least 20%. These two numbers are proposals, and they count only where the machine is quiet enough: before a threshold is used, the same build is measured against itself 10 times on that machine, and the threshold must be at least 3 times that spread. Old and new build run in turns (A B A B), 5 runs each. The research machine moved by up to 2 times within one afternoon (speed, checker's remarks), so on shared machines only the counting tests S1, S2 and S4 decide.

| No | Change | Rule | Trusted lines (estimate) |
|---|---|---|---|
| 1 | Answer the 27 calls of 8.4 properly. Map ahead on page faults | - | 0 |
| 2 | **Done on 27 December 2026** (contract, 7.2, rule 5): write the timer once per turn, not at every ENTER. Under hardware virtualization a write to the timer leaves the virtual machine and cost more than the call itself: on AMD `npm install` took 2.3 to 2.5 times as long as on Linux before, and 1.0 to 1.1 times after. On Intel, where the protections of Linux cost less, it takes 1.3 times as long now ([tried.md](../build-notes/tried.md), section 3) | 2 | 6 |
| 3 | A page for clock reads inside each program (what Linux calls the vDSO), filled by the world kernel. Clocks for processor time stay real calls: Chromium needs them (Linux programs, checker's remark 6). The design and its tests are in linux-programs.md, 3.2. It comes with the wider programs list of stage 3, not with the first public release: in a warm `npm ci` clock reads were about 16,400 of some 830,000 calls, which is 2%. In a build with Vite they were 91% (measured on 27 December 2026; linux-programs.md, 3.2) | 1 | 0 |
| 4 | PCID on, once `written` has replaced the dirty bits (2.5) | 2 | 30 to 60 |
| 5 | Leave the FXSAVE state in the processor when the same thread goes on. The world kernel is built for the bare target, which has no SSE switched on (checked here), so it does not disturb that state. This breaks a rule of version 1 unless more is built: "a moment is complete with only two things: the world's pages and its `WorldRegs`" (first-version, section 6), because a thread's `Frame` would then not hold its floating-point registers. So: PAUSE writes the live state into the `Frame` first, and so does every ENTER for another thread; ENTER gets a flag for "I changed the save area"; the world kernel can ask for the live state before it reads the area, which it does for signals, fork and exec. Test: T11 with a program that counts in a floating-point register across `back`; broken build `bad_fx_lazy` | 2 | 40 to 80, the flag and the two writes included |
| 6 | A few fixed answers per thread (getpid, gettid) that the kernel gives without leaving the program. Only if a trace shows them hot | 1 | 30 |
| 7 | Hand-over in the scheduler: a program that gets a message runs next. For the network path | 2 | 30 to 60 |
| 8 | Several processors. First each world on one processor at a time, so that copies run side by side. A call is still answered on the core where it was made, and no call wakes another core (rule 2). Later several threads of one world at once, which needs a world kernel with locks | 2 | 500 to 900 for all of N11 (road.md) |

futex cannot be answered inside the program: it is the call a thread makes when it must sleep or wake another, and the world kernel is the scheduler. It costs one round trip like any call. The way to make it cheap is to make the round trip cheap.

### 5.5 The target ratio

- The time is the step as the agent sees it: the command and the save after it. Both parts are printed.
- **First public release, estimate: 1.5 to 2.5 times Linux's time for `npm ci --offline`, command and save together.** The sums are made in software, PCID is off, and the costs of 5.3 are all there. From the parts, on 5.8 s: sums 0.9 to 1.4 s, disk 0.2 s, first writes 0.25 to 0.32 s, and hops 0.8 s if one round trip costs 1 millionth of a second, or 1.7 s if it costs 2. That gives 1.4 to 1.6 times before page faults, tree nodes and flushes are counted. The round trip itself was only ever measured in the emulator (8.6 to 11.6), so the upper end of the range is a guess.
- **Hope for the command alone, after changes 4 and 5: at most 1.4 times.** The research's own checker found no comparable system behind that number and calls it a hope. The checker of the Linux topic calls "within 1.5 times" a fair target for a first release (speed and Linux programs, checker's remarks).
- We publish the real ratio, whatever it is.
- More than 2 times: the release note opens with that limit. More than 5 times: the release waits for N11 (road.md). For scale: gVisor's current release needed 2.2 times on an npm install here.
- The ratio is taken against Linux on one processor, and also shown against Linux on all processors of the machine.

### 5.6 Tests that run on every change

| Test | Where | Do | Pass |
|---|---|---|---|
| S1 Counts | worldhost, any machine | Run five small jobs: a loop of 1,000,000 `getppid`; 200 program starts; create, stat and delete 2,000 files; compile and link one C file; `npm install` and `npm test` of the project in first-version, appendix A. Count Linux calls by number, returns from ENTER by reason, and MAP, UNMAP and CLEAR calls | Results equal Linux's. First each job is run 10 times and the smallest and largest count per call are stored. For the three jobs with one thread (the `getppid` loop, the 2,000 files, the C compile): no count is more than 2% above the stored largest value, unless the change updates the baseline and says why. For program starts and npm, where threads wait for each other and the counts of waiting calls move from run to run (two counts of one warm `npm ci` in the research differ by 1.5% in all and by a tenth for `epoll_pwait`): file calls and the total of crossings are no more than the largest stored value plus 2%; the counts of `futex` and `epoll_pwait` are printed and not judged. No call is refused that the rung's list says must work (linux-programs.md, 2.1, rule 9) |
| S2 One crossing per call | worldhost | From the counts of S1 | Returns from ENTER with reason SYSCALL, divided by Linux calls, is 1.00 for the `getppid` loop |
| S3 Times | the machine of section 8, each night and before a release | The same five jobs and row B8 on Linux and on Pilot OS | The ratios are stored. A ratio that got more than 10% worse since the last accepted run stops the release until it is explained. The noise rule of 5.4 holds here too: the 10% counts only if it is at least 3 times the spread of that machine |
| S4 Instructions per round trip | the emulator, to try | QEMU can count instructions in place of time. If our kernel runs that way, the test prints instructions per ENTER round trip | the count does not rise. Not tried yet |

Linux numbers for the first four jobs exist: 67 to 93 billionths of a second per call; 0.24 to 0.29 s for 200 starts; 0.054 to 0.086 s for 2,000 files; 0.061 to 0.069 s for the compile (Linux programs, finding 4). In early builds of version 1 `getppid` itself may still answer -38; the loop counts crossings all the same.

## 6. Fewer model turns

### 6.1 What version 1 already does

- **Bounded output.** `run` answers with the exit code, the full length, and the first 2,000 and last 6,000 bytes. Every answer has at most 8,000 bytes. `read` gives at most 8,000 bytes per call (first-version, 8.8 and section 12).
- **A normal shell is kept.** `run` is `/bin/sh`.
- **Errors in four lines:** failed, why, changed, next (12.2).
- **No silent wrong result.** `write` with `old` fails if the text does not occur exactly once.
- **Long commands become jobs.** The agent waits again with `job` and does not run the command twice.
- **Every answer ends with the moment and the record code.** `back` answers with facts from the record.

### 6.2 What was measured by others, and the limits

- Tool failures happened in 9% of turns in the Copilot sample, and such turns used 36 model calls, 4 times the median (speed, finding 10).
- Commands made for agents: 18.0% of tasks solved against 11.0% with a plain shell, with one model in 2024. Hiding old tool output halved the cost at the same solve rate (finding 10; search summaries).
- Agents noticed a failure in 91.3% of trials when the tool reported an error, and in 58.8% when it returned wrong data that looked fine (one author, small models; search summary).
- Of 3,001 error messages of 150 MCP servers, 949 named a next step, and about half of those steps assumed something the server cannot see. Naming a tool of the same server raised recovery to 84% and 88%. A terminal command left 45%, "wait before retrying" 6% (speed, checker's added facts; second-hand summaries).
- **Against it:** in two studies of 2026 a plain shell did as well as typed tools. Running sub-agents side by side raised pass rates by 1 to 5 points at up to 3.8 times the cost. The large token savings are vendor examples (finding 10).
- Three numbers from the first research text must not be quoted: "89%", "85% against 17%", and "32% and 81%" as Cloudflare's own (finding 10).
- Every model call carries the tool descriptions. The first request of Claude Code 2.1.358 had about 11,200 tokens, 7,100 of them tool descriptions (research-2, any AI, checker's added facts).

### 6.3 Rules for our tools

1. **A next step must be something the agent can call.** Every `next:` line names one of our tools with its arguments, or says `next: nothing` with the reason. Never "ask the owner", never a command for a terminal the agent does not have. The texts of version 1 already look like this ("next: send again with amount "12.34""). Test: all error texts of door, port and world kernel sit in tables; a script checks each `next:` line against the tool list.
2. **The whole tool list is small.** The answer to `tools/list` has at most 6,000 bytes. This is our own limit. A check next to T18 measures it.
3. **Never wrong data without an error.**
4. **The shell stays.**

### 6.4 The experiment (X2)

It measures model calls and tokens per task, with and without our tools. It needs an agent program inside a world (N3 in road.md) and a real model.

| | |
|---|---|
| Tasks | 30 coding tasks with a hidden check, from a public task set, so that it is not our own benchmark. They must run offline in a world |
| Arm A | the agent program's own shell and file tools inside a world. Our tools are not offered |
| Arm B | our tools through MCP. The agent's own shell tool is off |
| Same on both sides | the world template, the model, the agent program and its version. Only the tools differ. Time differs between the arms by design, because in arm B every command is a step with a save and two flushes, and in arm A the agent's own shell runs inside one long job with timer moments only. So time is printed and never claimed |
| Runs | 3 per task and arm, in random order: 180 runs. With a spread of 30% between runs this can show a difference of 15% (estimate) |
| Measured | model calls, input and output tokens, time, pass or fail. All transcripts are kept |
| A claim is allowed if | the 95% range of the difference in model calls, paired by task, lies fully below zero, and the range of the difference in pass rate includes zero with arm B not more than 5 points lower. One run is 1.1 points of 90, and the chance error of a pass-rate difference between two arms of 90 runs is about 6 to 7 points (own sum), so a finer rule could not be measured. The public sentence gives the range, not only one number |
| Else | the result is published as it is, and no sentence about fewer model calls is used |

A first step needs no model: run 50 usual commands both ways and count the bytes that come back. It shows how much shorter our answers are. It shows nothing about model calls, because a cut answer can cost an extra call. No claim comes from it.

**No claim before X2 has run** (claims.md, entry 2.30). **Cost:** no trusted lines; 180 agent runs with a real key, which is the owner's decision.

## 7. The search index

Keep it small and late.

- Measured on Linux, on a tree of 98,370 files and 1.9 GB: the fast search tool ripgrep 0.29 s (0.43 to 0.58 s when other jobs ran, 0.90 s with one thread), git grep 0.49 to 0.54 s, grep 1.4 to 1.5 s (speed, finding 9).
- An index made search 0.93 to 9.4 times faster on Linux in its maker's own tests: 2.82 times on average over six projects, about 9 times on the Linux kernel tree (427 ms against 45.5 ms), about 4 times on Chromium, about 1 time on small projects. The maker writes that Linux is the weakest case and that an index can lag behind the files. The figures of 10 to 50 times are from Windows and macOS machines (finding 9 and checker's added facts).
- File read, edit and search tools held 5.8% of the tool time in one trace (checker's added facts).

**Decisions.** No index in the first public release. ripgrep is in the default world image and is the baseline. Row B16 measures it inside a world. We expect to be slower than Linux there at first, because each file costs several calls. An index is built only if all three are true: a user's tree has more than about 500,000 files, B16 is above 0.5 s on it, and a trial shows at least 4 times. It would be world kernel code, not floor code. "Fresh on every write" is the hard part and is not promised.

## 8. The public benchmark set

### 8.1 Method

1. **One real machine** with hardware virtualization, named in the table: processor, cores, memory, disk. Linux and Pilot OS on the same day. "Real" means: for published numbers Linux runs on the hardware itself and Pilot OS is its direct KVM guest. Where Linux is itself a guest (GitHub's machines, a virtual machine on the owner's PC, a cloud type that passes virtualization on), Pilot OS would be a virtual machine inside a virtual machine. Such a run is for pass or fail, or the table says "nested" in its machine line. The research machine shows how such a layer bends numbers: one CPUID instruction cost 7.3 to 7.5 millionths of a second there (speed, checker's added facts).
2. **Three systems per row:** Linux on the machine itself with all processors (the strongest side); Linux as a guest under KVM with one processor and the same memory (like for like); Pilot OS as a guest under KVM with one processor. **A ratio target is always against the Linux guest with one processor.** The column with all processors is shown beside it.
3. **The best Linux tool we know is on the Linux side,** not the slowest: bun next to npm, btrfs next to `cp`, runc next to Docker (speed, checker's remarks; claims.md, rule F4).
4. **Five runs,** as road.md says, and never fewer than three. The median, the smallest and the largest are shown. For operations under 10 ms: 100 repeats per run, with the median, and the slowest 1% taken over all 500 values of the five runs together.
5. **Warm or cold is said** for every row. The load of the machine is printed.
6. **The disk is the same on both sides.** The full QEMU command of both guests is printed. Both use the same disk device and the same cache mode. A flush in the guest must reach the disk: `cache=unsafe` is not allowed. The time of one write with flush on that disk is printed with the machine. Many of our rows end with a record on disk; the Linux tools they are compared with flush nothing, and the table says so in those rows.
7. **Scripts in the repository:** `bench/speed/run.py ROW`. The table in the README is made from the result files by a script. No number is typed by hand.
8. **Rows where we lose are printed like the others.**
9. **No number from the emulator** is ever set next to a Linux number.
10. The research test programs are the starting point. They lie in the scratch folders named in research-2.md (`r2-speed/src` and `r2-check-speed/src`), which may be cleared. Workflow N0a of road.md copies them into the repository, now, without waiting for version 1.

### 8.2 Where it can run

- **Not on this build machine.** It has no `/dev/kvm` (checked here; first-version, 15.3).
- **Needed:** an x86-64 computer with Linux on which `/dev/kvm` works. Intel first (road.md). The first run also settles how QEMU is started there: version 1 was only ever run in the emulator, with `kernel-irqchip=off` and without PCID and x2APIC.
- **Free options that the research names, all untested:**
  - GitHub's hosted Linux machines. For public repositories they are free, with 4 processors and 16 GB. GitHub's page says they "support hardware acceleration for Android SDK tools" (opened for this file). One trial job must first show `/dev/kvm` and start QEMU with it; by other reports the job's user may first need rights on that device (research-2, hosting, checker's added facts). These are shared virtual machines, so Pilot OS would run there as a virtual machine inside a virtual machine. They are good for pass or fail and for the counting tests S1, S2 and S4, not for timed ratios and not for published numbers (5.4).
  - The owner's own PC as a test machine. Free, if its processor and settings allow KVM, which nobody has checked. Whoever can push code can then run programs on that PC, the coding agent included. So it needs its own virtual machine or a spare PC without private files (hosting, checker's added facts). Inside such a virtual machine the run is nested and is for pass or fail only; on a spare PC with Linux on the hardware itself it gives numbers that can be published (8.1).
- **Not an option:** GitLab's free machines do not promise KVM. Hetzner Cloud does not pass virtualization on, by third-party reports.
- **Paid:** a rented server without a virtual machine layer, which gives numbers that can be published; or a cloud type that passes virtualization on, for example AWS on listed Intel types since February 2026 (Linux programs, finding 9), which is nested and is for pass or fail.
- **Published numbers need one named machine.** That is the owner's decision 5 in [decisions-for-the-owner.md](decisions-for-the-owner.md).

### 8.3 The rows

This table is the one definition of rows B1 to B17. road.md names them in one line each. "Linux" lists the baselines measured on the test machine so far; every one is measured again on the benchmark machine. A ratio target is against the Linux guest with one processor (8.1).

| Row | Operation, exactly | Linux baselines, strongest included | Our mechanism | Target |
|---|---|---|---|---|
| B1 | A trial copy made with `copy` from a template that holds the installed project of 1.3; then `node -e "require('react')"` in it. Printed for us and for every Linux way: the copy alone, and the copy with the node command | `npm ci` 7.7 to 8.8 s cold, 5.8 s warm; bun 0.54 s cold, 0.083 s warm; `cp -a` 0.47 s; `cp -al` 0.17 s; btrfs snapshot 6 ms; overlay mount 4 ms as a command and 0.2 to 0.5 ms as a call from a running program (speed, finding 4, check) | COPY from a template | copy: 10 ms or less |
| B2 | From the request to the first output of `echo hi` in a trial copy made from a clean template, 100 times. Median and the slowest 1%. Our side ends with records on disk; the Linux side flushes nothing | bare namespaces 3.1 ms, of which 2.3 ms is starting the two programs (speed, finding 6, check), so both numbers are printed; runc 24 ms; `docker run` about 0.55 s by a weak published source, to be measured on the machine | COPY from a template | 10 ms median |
| B3 | Node holds 1 GiB and counts. Copy the world. Then the copy rewrites every page. Then: once it is kept, once it ends. Four numbers: copy, rewrite, keep, end. And the sparse case: the copy writes one page into each 2 MiB region (512 writes), time per write | `fork()`: 9 to 19 ms with 4 KiB pages, 0.6 to 1.0 ms with 2 MiB pages; rewrite 0.58 to 0.62 s per GiB; end of a copy that wrote nothing about 20 ms per GiB (research) or 10 to 16 (small test here); end after a full rewrite 26 to 31 ms per GiB (small test here). Both ends are measured again and printed. One checkpoint tool and Picobox, if they run on the machine; else their makers' figures, marked so | 2.3 to 2.7 | copy 2 ms or less for the tables; rewrite 0.7 s or less through the flat view and 1.2 s or less from Node (estimate); end 25 ms or less; keep: no target |
| B4 | Delete `node_modules`, stop the server, go back, until `npm test` passes again. Three cases: from a held moment with nothing changed since the last save; from a held moment while a job that has changed 1 GiB since the last moment still runs; from disk | set-up again: 5.8 to 8.8 s; `rm -rf` and `cp -a`: about 2.6 s; btrfs snapshot of files only: 6 ms, plus starting the server again; DeltaBox: going back in 2 to 5 ms by its authors (a search summary; read the paper first) | 2.8 | first case: 20 ms or less for `back`. The other two: published, no target |
| B5 | One `copy` call with count 100, `npm test` in each, then one `keep`. Time and peak memory | 100 btrfs snapshots or overlay mounts: 0.4 to 0.6 s (speed, checker's remarks). Worked out from single runs: 100 runc starts about 2.4 s, 100 full copies 41 to 47 s. forkd (now Sandstorm): 100 small virtual machines in 101 ms by its old README; Picobox 0.73 ms and Zeroboot 0.79 ms per copy by their own account | one SNAP, 100 COPY | making them: 1 s or less |
| B6 | Start `/bin/true` 1,000 times | 0.9 to 1.2 s on the research machine, about half of it a cost of that machine's virtual machine layer (69 CPUID instructions per start at 7.4 millionths of a second each: speed, finding 7); 0.12 s for a program without a C library | none | within 2 times of the Linux guest on the same machine (the goal named in speed, finding 7). No target in seconds. We expect to lose |
| B7 | Start Node and Python: fresh, and from a ready copy | node 21.3 ms; python 11.9 ms; fork of a started Python 1.23 ms | section 4 | fresh: within 2 times. Ready copy: only after X1 |
| B8 | `npm ci --offline` of the project of 1.3, as one step: the command and the save after it, printed apart | 5.8 s with 4 processors, about 820,000 to 830,000 calls; the time on one processor is measured first | 5.4 | estimate for the first release: 1.5 to 2.5 times for command and save together. Hope for the command alone after changes 4 and 5: 1.4 times or less. Published whatever it is |
| B9 | Build the small Go program in a fresh copy that has the build cache. Printed as "not run" until Go is on the tested list (linux-programs.md, rung C) | fresh container without cache: 10.9 to 18 s; warm Linux folder: 0.38 to 0.58 s | section 3 | within 2 times of the warm folder. Estimate |
| B10 | Compile with tsc and run a test suite | the same on one processor and on all | none | one processor: within 1.5 times, the checker's fair target (Linux programs, checker's remark 4). All processors: we lose by about their number |
| B11 | One Linux call in a loop (`getppid`), 1,000,000 times | 67 to 93 billionths of a second; gVisor 2,590 to 2,800 | 5.4 | 1 millionth of a second or less. We lose by 10 times or more |
| B12 | Save a step. (a) nothing changed; (b) 2 MB changed, pages together; (c) 2 MB changed, pages spread over 1 GiB; (d) 100 MB changed. For each: how long the world stands still between PAUSE and RUN, how long a counting program in the world makes no progress around the save, how long the answer waits, bytes written to disk. (e) the same command right after a save and without one: counts of FAULT and MAP, and time. (f) a 60 s compile with moments in memory every 10 s and with none | none; this is our own cost. For scale: a Linux system that saves after agent steps reports a delay of 0.44% of task time, by its authors (speed, checker's added facts) | 2.8 | standstill 1 ms or less per GiB in use. (e) and (f) decide whether a SNAP that keeps the mappings is built (2.5) |
| B13 | RAM for one idle copy; idle copies per GiB | idle gVisor sandbox about 55 MB; Firecracker at most 5 MiB per virtual machine by its specification (research.md, agents, finding 9); idle runc container to be measured | 2.3 | 1 MiB or less |
| B14 | Time to the first byte of a model reply through the door, and direct. Defined in any-ai.md, test MD11 | none; our own cost. The research's test gateway added 1.5 to 4.7 ms; the checker's own gateway needed 1.4 to 3.3 ms until the first byte, both without encryption (research-2, any AI, finding 2 and check) | none | published |
| B15 | Files: create, stat and delete 2,000 files; unpack an archive of the project (21,282 files); `git status` in the tree of 98,370 files | 0.054 to 0.086 s; to be measured; 0.14 to 0.16 s (Linux programs, finding 4; speed, finding 9) | 5.2 | within 1.5 times. Estimate |
| B16 | ripgrep for one fixed word in the tree of 98,370 files | 0.29 s; 0.90 s with one thread | section 7 | published. We expect to lose |
| B17 | Fetch a file of 100 MB from a test server through the door | curl on Linux, to be measured | 5.4, No 7 | published |

Not rows: the time to start Pilot OS (2.4 to 2.6 s to a UEFI program in the emulator; speed, finding 13) is not a number about agents. A whole batch of agent tasks against Docker is claims.md, entry 2.23, and needs a model. A comparison with Windows is not planned (claims.md, entry 2.40).

### 8.4 The sentence for each row

The sentences themselves are in [claims.md](claims.md), and only there, so that they exist once. A sentence is used only when its row has run on the release build and the test named in its entry has passed.

| Rows | Entry in claims.md |
|---|---|
| B1 | 2.17 |
| B2 | 2.19; a factor against Docker only from these numbers |
| B3 with W1 to W3 | 2.16: copy, rewrite, end and keep, all four numbers, and that a trial copy lives in memory until it is kept |
| B4 | 2.18: all three cases |
| B7, after X1 | 2.21 |
| B8, B10, B11 | 2.20 |
| X2 | 2.30, with the model, the agent program and the task set named, and the range |
| B5, B6, B9, B12 to B17 | 2.42: shown as rows of the table in the form of rule F1. No sentence of their own |
| today, with no test | 1.4 to 1.8 |

### 8.5 Sentences we must never publish

They are in claims.md, section 3: entries 3.1 to 3.10 from the research's checked lists, and entries 3.52 to 3.57, which follow from this file:

- "Up to 1,000 times faster" for a copy or reset without naming npm, the project, bun and the Linux snapshot.
- "Copied in milliseconds" without the cost of rewriting, of keeping and of ending the copy.
- "Back in milliseconds" without "when the moment is still in memory and nothing changed since the last save".
- "Runs many copies at the same time" while there is one processor.
- Any gain in model calls or tokens before X2.
- A target or an estimate from this file, as if it were a result.

One correction to the research's own list. Its checker proposed "pure computing runs at near Linux speed" as the safe form of "same speed as Linux" (research-2, speed, check of claims). That was written for a system with hardware virtualization and did not look at one processor and no AVX. In the first release a job with 4 threads on a PC with 4 processors can take up to 4 times as long here. So we do not say that sentence either. We say what rows B8, B10 and B11 measured (entry 2.20).

## 9. First public release, and later

What the first public release holds is decided in one place: road.md, stage 2. This is the speed part of it.

| In the first public release (stage 2 of road.md) | Why |
|---|---|
| Version 1 running with hardware virtualization (N1), and the first numbers (X3) | Without it no number may be published: in emulation programs ran 26 to 39 times slower |
| World copies: held moments, `back` from memory, worlds from templates, trial copies with the door rules (N4, steps CP1 to CP5), or the fallback of 2.14 | This is the one place where the factor is large. The comparison that design.md promises after this release needs it |
| Caches as in section 3 | Costs nothing once copies exist |
| The call path: tests S1 to S3, and changes 1 and 2 of 5.4 | They cost no or few trusted lines. Without S1 nobody sees when a change makes calls slower |
| The benchmark, rows B1 to B17, with the rows we lose (N5) | A table that anyone can run again is the claim |
| The limits in plain sight: one processor, slower calls, files in memory, trial copies lost in a power cut | claims.md, section 4 |

| Later | Why later |
|---|---|
| Change 3 of 5.4, the page for clock reads | It comes with the wider programs list of stage 3 (linux-programs.md, 3.2 and rung C). Clock reads are about 2% of the calls of `npm ci`, and the page brings a new way for time to go wrong after a put-back. If X3 shows clock reads among the three largest costs of row B8, it moves into the release |
| Changes 4 to 7 of 5.4 | Each needs a measurement first, and each touches the kernel |
| SHA instructions in history | Trusted assembly. First B12 must show what it wins. If B8 shows the sums as the largest part of our loss, it moves into the release. By the estimate of 1.4 the sums alone add 15% to 25% to row B8 |
| Several processors (N11) | The largest single loss in 1.4, and a large change to kernel and world kernel. First copies on different processors: then trial copies give real speed. Inside one world much later. The steps are in linux-programs.md, 3.1 |
| Ready copies for Node and Python (X1) | Unproven, with a safety risk in the random seeds |
| The experiment on model calls (X2, N12) | Needs an agent inside a world, a real key and money |
| Loading a world from disk on demand; worlds larger than RAM | linux-programs.md, 3.5, where the design is still open. Needed when the files of a world no longer fit in RAM |
| Repairing mappings in the kernel; SNAP without emptying spaces (2.5) | Each has its trigger in 2.5 |
| A search index | section 7 |
| A whole batch of agent tasks against Docker | Needs a model. The honest ceiling is 1.4 to 1.8 times (1.2) |

**X3, the first numbers.** One day on the benchmark machine, as soon as version 1 starts there: the ENTER round trip; one Linux call; 1,000 program starts; `npm install` of the small project, with its counts of calls and of page faults; the time of one save per changed megabyte, with the pages together and spread; one record with flush, 100 times, median and slowest; one changed page written through history's driver; and how often the kernel writes the timer. These numbers decide the order of 5.4. Until they exist, that order is a guess.

## 10. What this file asks of version 1

Nothing here has been changed in first-version.md. The requests of this file were checked, corrected and merged with those of the other plan files. Their full text, ready to paste, is in [changes-to-v1.md](changes-to-v1.md), and only there. None adds a feature.

| Request there | What it keeps open | What the check changed |
|---|---|---|
| CH-01 | Two is a constant, `WORLDS`; and the places that are fixed for two worlds in ABI 1 are named | The first text said "`world` is a slot number everywhere". That is false for the first argument of LOOK, for `full [2]`, for wires 3 and 4, for history's two views and for the record shares |
| CH-03 | The kernel reaches the frame of a world page in one place | none |
| CH-04 | Spaces are a cache; the world kernel reads `WorldInfo` again after every put-back | One more run, T20 in worldhost with `shake_spaces`; the rule about `WorldInfo` is new |
| CH-05 | The world kernel keeps no random state | A broken build was missing: `bad_random_pool` |
| CH-06 | Blocks may be shared between worlds | The sentence for the image tool was taken out: it would make both test worlds share blocks and break test T09 (a). A shared block counts in the share of every world that reaches it |
| CH-07 | A record kind that this version does not know means a newer disk | Kinds 20 and above, not 19: kind 19 is `SHOWN`. A test part and a broken build were missing |
| CH-09 | The row for copies in "Room left" (18.2) | follows the corrections above |

**Looked at and not requested.** These need no change in version 1: `MOMENT.parent` (the link to another world goes into a new record); the superblock (3,960 spare bytes); TAKE's bitmap (the same form later); the tree with three levels; the event bits and the structures with two entries (the kernel and the floor are built together, so the ABI can get a new number); the rule "PCID off" (it can end when the dirty bits are no longer needed); clock reads as real calls (a later page inside the program needs nothing from version 1).

Two plan items touch rules of version 1 without needing a change now, and are named here so that nobody is surprised later: change 5 of 5.4 against "a moment is complete" (first-version, section 6), and the shared blocks of 2.9 against test T09 (a).

## 11. What was checked for this file

On 24 December 2026, on the build machine: 4 shared processors, no `/dev/kvm`, load between 0.1 and 1.7. Short runs only. The files are in the scratch folder `plan-speed` and are not part of the repository.

| What | Result |
|---|---|
| `/dev/kvm` | not there. No time for Pilot OS can be measured on this machine |
| SHA-256 over 16,384 pages of 4 KiB with `sha2` 0.11.3, one thread, two runs each | with `--cfg sha2_backend="soft"`, as first-version 14.4 compiles it: 256 to 262 MB/s, 15.7 to 16.0 millionths of a second per page. The same program gave 12.4 one hour later, when the checker of this plan ran it. So the range used in this file is 12 to 18.5, and no fixed factor is built on it. With the processor's SHA instructions: 1,322 to 1,363 MB/s, 3.0 to 3.1 per page. road.md, Q6, measured 18.5 and 2.6 on the same machine at another time |
| `sha2` for `x86_64-unknown-none` with `--cfg sha2_256_backend="x86-sha"` and the SSE and SHA target features | does not compile: `rustc-LLVM ERROR: Do not know how to split the result of this operator!`. Without the switch the library uses its software code on this target |
| SHA and SSE instructions in `global_asm!` for `x86_64-unknown-none`, Rust 1.97.0 | compiles; the object file holds `sha256rnds2`. It was not run |
| A model in user space of the table work of 2.3 | share all 512 leaf tables of 1 GiB: 1.0 to 1.3 millionths of a second; give one leaf table its own copy: 1.0 to 1.6; drop a copy that touched every region: 0.43 ms per GiB. These are the best of 200 repeats, with the model's whole count array in the processor's cache. The checker of this plan ran a variant with 16 GiB of RAM in the model and the caches pushed out before each timed part, median of 9: 14.6, 15.8 and 4.3 ms per GiB. A model, not a kernel |
| Small tests by the checker of this plan, on Linux on the build machine | end of a copy made by `fork()` that wrote nothing: 10 to 16 ms per GiB; that rewrote every page: 26 to 31 ms per GiB (256 and 512 MiB, three rounds). One 4 KiB write with `fdatasync`: 0.19 ms, median of 100 (0.16 to 0.45). Calls and page faults of three program starts (5.3). Its files are in the scratch folder `plan-attack-speed` |
| The Rust blocks of 2.3, 2.4 and 2.9 as first written, and the layout of request CH-01 | compile for the bare target; `WorldInfo2` has 96 bytes and `snaps` is at byte 80; `[u32; WORLDS as usize]` keeps sizes and offsets |
| `rustc --print cfg --target x86_64-unknown-none` | lists `fxsr` as its only processor feature: no SSE is switched on for code built for this target |
| Where tools keep their caches, on this machine as root | `npm config get cache`: `/root/.npm` (npm 10.9.9; `prefer-offline` is `false`). `pip cache dir`: `/root/.cache/pip`. `go env`: `/root/.cache/go-build` and `/root/go/pkg/mod`. cargo: `/root/.cargo/registry` |
| GitHub's page on hosted machines | has the sentence on hardware acceleration quoted in 8.2 |
| The page of the research patch for shared page tables | says it is based on Linux 6.0.6 and that its authors try to bring it into Linux. The "65 times" is from the paper's abstract, seen only as a search summary by the research |
| The research test programs | still in their scratch folders at the time of writing |

## 12. Open questions and owner's decisions

**For the owner.** All decisions are in one file, [decisions-for-the-owner.md](decisions-for-the-owner.md). These come from this plan:

| Decision there | In one line |
|---|---|
| 5 | The benchmark machine. Without it no number about Pilot OS can be published |
| 6 and 11 | The experiment on model calls (X2) needs a real key and about 180 agent runs |
| 15 | The line limit is fixed. Copies need about 1,250 to 1,800 trusted lines (estimate). If not everything fits, which wish gives way first? |
| 18 | Trial copies live in memory only and are gone after a power cut. Accept this, or pay disk time and space for every step of every copy? |
| 19 | One processor in the first public release, with the loss shown in the table. Or wait for several processors? |
| 20 | Timer moments on disk every 60 s in place of every 10 s (2.8): a power cut then loses up to a minute of a running step |

**Not settled:**

- The real cost of an ENTER round trip, of a first write, of a flush and of a save. Nothing was ever measured outside the emulator.
- (Settled on 27 December 2026: version 1 starts under KVM as it is, with `-machine q35,accel=kvm,kernel-irqchip=on -cpu host,-pcid,-x2apic`, and GitHub's free machines give `/dev/kvm` to QEMU. See [tried.md](../build-notes/tried.md), section 3.)
- How many trusted lines version 1 leaves free (N0b of road.md).
- Who runs in a copy when the agent program lives inside the world. Proposal: everything runs on, except the program that asked for the copy. This belongs to question Q1 of road.md.
- Which runtimes repeat random values in a copy (W7). And whether a page with a counter, which a C library could read before it uses its own random state again, would help. Nothing about this was checked in this session.
- How shares of the disk and of the record are given to kept worlds that come and go. 2.9 has a proposal; the contract of the stage fixes it.
- How fast the software ciphers of the sender are. The research measured ciphers with processor instructions; version 1 compiles them in software (first-version, 14.4).
- The cost of `docker run`, of a CPUID instruction (it asks the processor for its features, and each program start runs dozens) and of a message between two cores on the benchmark machine (research-2, speed, open questions).
- Several figures used here rest on search summaries in the research (the research patch's 65 times, the figures of Picobox, DeltaBox, forkd and Crab, the error-message study). They must be read at the source before they are quoted outside this repository (claims.md, rule F7).
- Which public task set to use for experiment X2, and whether its tasks run offline inside a world.
