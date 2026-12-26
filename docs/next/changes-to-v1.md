# Pilot OS: what the later plan asks of version 1

*Pilot OS is a working name. Written on 24 December 2026 as a list of requests. **State on 26 December 2026: applied.** CH-01 to CH-18, CH-24 and CH-25 are in first-version.md. CH-20 to CH-23 and CH-26 are in design.md and the README, in shorter words and corrected once more after the comparison in [rivals-nvidia.md](../rivals-nvidia.md). L-01 to L-12 belong to later stages. The text below is kept as it was written.*

**What this file decides**

- Which changes version 1 really needs so that the plan after it stays possible: nine requests, CH-01 to CH-09 (part A). Three of them are needed now, because the code they bind is being written.
- Which further texts would save version 1's builders a later rewrite or a failed test: CH-10 to CH-18 (part B). They are advice. Version 1 can pass without them.
- The new wording for the public texts (design.md, the README, some sentences of first-version.md): CH-20 to CH-26 (part C).
- Where every other request of the four plan files went: L-01 to L-12 are the contracts of later stages, not changes to version 1 (part D). Part E lists what was withdrawn.

**What it leaves open**

- Whether each request is taken. The lead applies them; design.md and the README are the owner's texts (decision 30 in [decisions-for-the-owner.md](decisions-for-the-owner.md)).
- The counts of tests and broken builds in first-version, T23. CH-05 and CH-07 each add one broken build; the number is not written here, because it changed twice on the day of writing.

**How it was made.** The four plan files asked for 42 changes. Each was read against first-version.md as committed on 24 December 2026 at 17:15 UTC (1,719 lines, 24 tests), against design.md of 16:58, and against the code that existed that evening (the shared parts `abi`, `checks`, `rt`, `seal`; the boot program; the kernel calls for floor programs; the screen strip). Requests for the same place were merged. Texts that the reviewers found wrong were corrected; part E says which.

"Touches code written now" means: does the request change something in the parts named above, which the first builders have already written?

## The list, in the order in which the requests are needed

| Id | Place in first-version.md | In one line | Needed before | Touches code written now |
|---|---|---|---|---|
| CH-01 | sections 4, 6, 7 | two worlds is a constant, and the places fixed for two are named | now; at the latest build step 3 | yes: two array types in `crates/abi/src/start.rs`; no size changes |
| CH-02 | sections 7, 8 | the frame size belongs to the ABI; spare bytes stay zero; unknown rights and reasons | the kernel's ENTER and MAP are written (rest of build step 1) | no: text only; `abi` and `checks` already agree |
| CH-03 | 7.3, 14.1 | the kernel finds the frame of a world page in one place | the kernel's code for worlds is written (rest of build step 1) | no; it binds the next slice of the kernel |
| CH-06 | 9.6, 15.5 | blocks may be shared between worlds | build step 2 | no |
| CH-07 | 9.2, 9.5, 9.7, T09 | a record of an unknown kind means a newer disk | build step 2 | no |
| CH-04 | 5.3, 7, 8.2, T11, T19, T20 | what a world kernel must not assume | build step 4 | no |
| CH-05 | 8.5, T11 | the world kernel keeps no random state | build step 4 | no |
| CH-08 | 14.3 | tables per thread | the first file of the world kernel (build step 4) | no |
| CH-09 | 18.2 | "Room left" names what is kept for what | with the others; before N3 and N4 are planned | no |
| CH-10 to CH-15 | 8.4, 8.5, 8.6 | advice for the world kernel | build steps 4 and 5 | no |
| CH-16 | section 4 | advice: a guard in the boot program | the first real PC; cheap now | yes: a few lines in `boot` |
| CH-17, CH-18 | T15, 18.2 | advice: one pass line; one row | any time | no |
| CH-20 to CH-26 | design.md, README, first-version 1, 12.3, 18.1, T18 | the public texts | those files are pushed again | no |
| L-01 to L-12 | many | contracts of later stages | each stage | no |

## Part A. What version 1 must change

### CH-01. Two worlds is a constant

- **Place:** first-version, section 4 (`BootInfo`, `StartInfo`), section 6 (after "Everything is made at start."), section 7 (the constants).
- **From:** speed.md (its request 6), corrected; road.md (its request 11).
- **Problem:** the text writes the number of worlds as a plain 2 in three array types. The builders' `abi` already has `pub const WORLDS: u32 = 2;` (`crates/abi/src/calls.rs`, line 52), but the text and the two structures do not use it. And nothing says which places are built for exactly two worlds, so nobody can see what a third world will cost. The first draft of this request said "`world` is a slot number from 0 to 255 in every call, record and message". That is false in version 1: the first argument of LOOK uses 2 and 3 for other things, three messages carry `full [2]`, and wires 3 and 4 are the worlds' wires.
- **Proposed text.** Section 7, with the other numbers:

  ```rust
  pub const WORLDS: u32 = 2;               // version 1 has two worlds; code takes the number from here
  ```

  Section 4, in `BootInfo`: `pub world_pages: [u32; WORLDS as usize],`. In `StartInfo`: `pub world_base: [u64; WORLDS as usize], pub world_pages: [u32; WORLDS as usize],   // world_base: history only`.

  Section 6, after "Everything is made at start. Nothing is created or destroyed later, so the kernel needs no general memory allocator.":

  > Version 1 has two worlds. Code takes that number from the constant `WORLDS`. In records, `world` is a u8 slot number. These places are fixed for exactly two worlds in ABI 1 and change with the next ABI number: the first argument of LOOK (2 and 3 are not worlds), wires 3 and 4, `full [2]` in three messages (section 11), the two views of world memory in history (5.2), the record shares of 9.6, the two agent ports (section 12) and the two columns of the strip (13.1).

- **Needed before:** `abi` is frozen. If it is frozen already: the change keeps every size and offset (compile-checked by the author of speed.md), so it can still be made before build step 3.
- **Risk:** none.
- **Touches code written now:** yes. `crates/abi/src/start.rs`, lines 17 and 28: the spelling of the array types, nothing else. `WORLD_VIEW: [u64; 2]` in `layout.rs` can follow.

### CH-02. The size of a frame belongs to the ABI; what is not defined is refused

- **Place:** first-version, section 8 (below the structures) and section 7 (MAP, ENTER).
- **From:** linux-programs.md (its requests 1 and 2), corrected.
- **Problem:** a `Frame` is 1,024 bytes with a save area of 512 bytes. AVX needs 832 bytes there, AVX-512 with protection keys 2,696 (measured for linux-programs.md, 3.4). Nothing says what the 320 bytes named `zero` are for, or that the size of a frame may change. If the world kernel uses those bytes, AVX needs a new format. And MAP knows rights bits 1 and 2, ENTER reasons 1 to 4; the text does not say what other values mean, so a later kernel cannot give them a meaning safely. The first draft added a field `parts` and a check in ENTER. That check would make nearly every random frame of test T04 end at `BAD`, so T04 would stop testing how registers are cleaned; and the structure is already written. So this request is now text only.
- **Proposed text.** Section 8, below the structures:

  > The size of a `Frame` belongs to the ABI number of its world. In ABI 1 it is 1,024 bytes. The save area starts at byte 512 and runs to the end of the frame, and its first 512 bytes are always the FXSAVE image. A later ABI number may make a frame 2,048 or 4,096 bytes long; it moves no field. Bytes 192 to 511 (`zero`) belong to later ABI numbers: the world kernel leaves them zero, and the kernel does not look at them in ABI 1. Version 1 knows only ABI 1. A later kernel takes a world's ABI number from history, which has it from the record, and never from world page 0, which root can write.

  Section 7, after "Rights bit 1 adds write, bit 2 adds run.":

  > An entry with any other rights bit set is bad.

  Section 7, in the paragraph on ENTER, after "(time is over, or the kernel wants the processor for something else)":

  > Reasons 5 and above are kept for later versions. A world kernel treats a reason it does not know like `TIMEUP`.

- **Needed before:** the kernel's ENTER and MAP are written (rest of build step 1), and before the world kernel (build step 4).
- **Risk:** none. It writes down what the code does.
- **Touches code written now:** no change is needed. `checks::may_map` already refuses every other rights bit (`crates/checks/src/lib.rs`, line 209), and `Frame` already has `zero: [u64; 40]` at byte 192 (`crates/abi/src/world.rs`, line 24).

### CH-03. The kernel finds the frame of a world page in one place

- **Place:** first-version, 7.3 "Kernel rules" (new point), and 14.1, row `floor/history`.
- **From:** speed.md (its request 1). The reviewer asked for no change.
- **Problem:** world copies need two worlds to share a RAM frame until one writes. That is a small change later only if all code finds a world page's frame in one place. Today nothing forbids kernel or history code from working out an address as "start of the world plus page times 4,096". first-version, 5.2, even gives history its own mapping of all world memory.
- **Proposed text.** New point in 7.3:

  > The kernel finds the RAM frame of a world page in one place only: one function for reading and one for writing, both over `World.frames`. The one for writing also marks the page as written (`World.dirty`). No other kernel code may assume that a world's pages lie in one piece of RAM, or that a page keeps its frame. Later versions let worlds share a frame until one of them writes; then only these two functions change. Tests may still read world memory at the addresses of the `MEM` lines.

  In 14.1, row `floor/history`, column "What", added at the end: "; it reaches world memory only through its one `Pages` implementation".

- **Needed before:** the kernel's code for worlds is written (rest of build step 1); history in build step 2.
- **Risk:** none found. It names a habit that `frames` and the dirty rule already ask for.
- **Touches code written now:** no. The kernel calls for floor programs do not touch world memory. It binds the next slice: worlds, TAKE, PUT, and RECV and RANDOM into world memory.

### CH-04. What a world kernel must not assume

- **Place:** first-version, 5.3; section 7 (after the paragraph that begins "**MAP** always gives read access"); 8.2 (`after_put_back`, and the end of the section); tests T11, T19 and T20.
- **From:** speed.md (its request 2, and one request that its reviewer found missing); linux-programs.md (its requests 3 and 11, corrected).
- **Problem:** four things are true in version 1 by accident, and a world kernel that relies on them blocks the later plan. (1) Only PUT empties spaces; copies need the kernel to empty them after every save in memory. (2) MAP can do fewer entries than asked when the table frames are used up, and the text does not say what the world kernel does then. (3) "All pages are always present" reads like a promise that touching a page is quick; loading pages from disk would break a world kernel that counts on it. (4) `WorldInfo.wire` never changes in version 1, so a builder may read it once; a copy of a world lives on another wire, and such a world kernel would send on its parent's wire and get `NO`.
- **Proposed text.** In 5.3, after "All pages are always present, readable, writable and runnable.":

  > This is how version 1 does it. It is not a promise: a later version may load a world page from disk when it is first touched. The world kernel must not assume that touching a page is quick.

  In section 7, after the paragraph that begins "**MAP** always gives read access":

  > **Spaces are a cache.** The kernel may empty any space at any time, not only in PUT. The program's next touch then comes back from ENTER as `FAULT`. The world kernel keeps its own list of what is mapped where, maps again, and never assumes that a mapping is still there.

  In 8.2, as the first point of **after_put_back**:

  > - Read `WorldInfo` again: `wire`, `pages`, `name`. Keep no value of it from before the put-back.

  In 8.2, at the end:

  > **Page tables are a cache too.** When MAP does fewer entries than asked because the world's table frames are used up, the world kernel frees tables with CLEAR, first those of spaces that are not running, and maps again. No Linux call fails for this reason.

  T19, added to "Do": "Run the test once more on a build with the test feature `shake_spaces`, in which the kernel empties all spaces of the world at every tenth return from ENTER." Added to "Pass": "The output is the same with `shake_spaces`." T20, added to "Do": "In worldhost, which has the same switch, run the install and the test once with `shake_spaces`." Added to "Pass": "The list of files is the same with `shake_spaces`." T11, added for step 4: "In worldhost: put the world back with another `wire` in `WorldInfo`. Pass: `HELLO` comes on the new wire." `shake_spaces` is a test feature, not a broken build; `--ship` refuses it like the others.

- **Needed before:** build step 4 (`mem.rs` and `core.rs` of the world kernel). The kernel's test feature can come with the rest of build step 1.
- **Risk:** small. A few kernel lines behind a test feature. `mem.rs` must be written with this in mind, which PUT already demands. UNMAP does not give tables back in version 1, so the text names CLEAR only.
- **Touches code written now:** no. The world kernel's folder is still empty.

### CH-05. The world kernel keeps no random state

- **Place:** first-version, 8.5 (new point); T11, the part for step 4.
- **From:** speed.md (its request 3); its reviewer added the broken build.
- **Problem:** a world that was put back, and later every copy of a world, must get new random numbers. If the world kernel keeps a pool of random bytes in world memory, every put-back and every copy repeats it. first-version, 18.1, already lists repeated random numbers of programs as a limit; this would add the system's own.
- **Proposed text.** New point in 8.5:

  > `getrandom`, `/dev/random`, `/dev/urandom` and the 16 `AT_RANDOM` bytes of each new program come straight from the kernel's RANDOM call when they are asked for. The world kernel keeps no random state of its own. So a world that was put back gets new bytes at its next request.

  T11, added for step 4: "A shell loop prints 16 bytes from `/dev/urandom` each second. Pass: after going back, no value is printed that was printed before. Broken: `bad_random_pool` lets the world kernel keep 4,096 random bytes in world memory: a value is printed again."

- **Needed before:** build step 4.
- **Risk:** none. RANDOM gives up to 4,096 bytes per call. T23's count of broken builds rises by one.
- **Touches code written now:** no.

### CH-06. Blocks may be shared between worlds

- **Place:** first-version, 9.6 "Making room"; 15.5 (floorsim).
- **From:** speed.md (its request 4), corrected.
- **Problem:** later, the first moment of a copy is its parent's moment: the same tree, the same blocks. The text frees blocks after THIN and does not say that another world may still use them. A history that counts free blocks per world would later destroy copies. The first draft also asked the image tool to write equal pages of the two test worlds once. That part is taken out: both test worlds are built from the same seed, so they would share almost every block, one damaged block would then damage both worlds, and test T09 (a) ("this world stays stopped ... and the other world runs") could not pass as written.
- **Proposed text.** In 9.6, after "First log `THIN`. Only after that is on disk are the blocks free.":

  > A block is free only when no kept moment of **any** world reaches it. Moments may share blocks and whole tree nodes, also between worlds, and `check.py` accepts that. A shared block counts in the share of every world that reaches it. The image tool of version 1 makes no shared blocks between its worlds.

  In 15.5, at the end:

  > Its two fake worlds start from one shared image, and thinning runs between the cuts. A block that is freed too early in one world then shows as wrong memory in the other.

- **Needed before:** build step 2 (`histfmt`, history, `check.py`, floorsim).
- **Risk:** small. It touches the free-block logic of `histfmt` and `check.py`. A mistake shows at once in T09 and T10, which is the purpose. 9.5, point 4, already says "all blocks reached from all kept moments", so a careful build is right already.
- **Touches code written now:** no.

### CH-07. A record of an unknown kind means a newer disk

- **Place:** first-version, 9.2 (under the table), 9.5 (new point 7), 9.7, test T09.
- **From:** speed.md (its request 5), corrected.
- **Problem:** later versions add record kinds. The text does not say what version 1 does with a kind it does not know. Skipping such a record would be dangerous: the blocks of a copy would look free. The first draft said "kinds 19 and above"; kind 19 is `SHOWN` in version 1. A test and a broken build were missing, although 15.8 asks for one for every protection.
- **Proposed text.** In 9.2, under the table:

  > Kinds 20 and above are kept for later versions.

  In 9.5:

  > 7. If a record has a kind that this version does not know, the disk was written by a newer version. Write nothing, run nothing, and show `THIS DISK WAS WRITTEN BY A NEWER PILOT OS`.

  In 9.7, added: "`check.py` reports a record of an unknown kind with its number and goes on."

  T09, added to "Do": "(e) a disk whose last record group holds one well-summed record of kind 200." Added to "Pass": "(e) `THIS DISK WAS WRITTEN BY A NEWER PILOT OS`, and not one byte of the disk changes." Added to "Broken": "`bad_newer` skips records of unknown kinds: (e) starts and writes to the disk."

- **Needed before:** build step 2.
- **Risk:** none. T23's count of broken builds rises by one.
- **Touches code written now:** no. `crates/abi/src/disk.rs` already ends at `SHOWN = 19`.

### CH-08. Tables per thread

- **Place:** first-version, 14.3, after the `Open` trait.
- **From:** linux-programs.md (its request 9), corrected.
- **Problem:** version 1 needs one table of process numbers, one file tree, one user and one set of addresses. If the code reaches them as globals, Linux namespaces mean a rewrite later; the research names this as a thing the first kernel must not get wrong (research-2, Linux programs, recommendation, point 12). The first draft said "every process has four handles". On Linux a namespace belongs to a thread; the table of process numbers needs a second handle for "my children"; and the later list has host names and System V objects too (linux-programs.md, 3.6).
- **Proposed text:**

  ```rust
  pub struct Tables { pub pids: u32, pub pids_for_children: u32, pub mounts: u32, pub users: u32,
                      pub net: u32, pub uts: u32, pub ipc: u32 }   // which table of each kind a thread uses
  ```

  > Every thread has a `Tables`. A new thread or process copies the handles of its maker. Version 1 makes table 0 of each kind at start, and every thread uses it. Process numbers, the root of the file tree, user numbers, addresses, the host name and System V objects are reached only through it.

- **Needed before:** the first file of the world kernel is written (build step 4).
- **Risk:** low. One more step in each look-up.
- **Touches code written now:** no.

### CH-09. "Room left" names what is kept for what

- **Place:** first-version, 18.2: its first sentence and its table.
- **From:** all four plan files (speed.md 7, linux-programs.md 12, any-ai.md 5, road.md 11), merged and corrected.
- **Problem:** 18.2 keeps call numbers free but does not say for what, so two later plans could take the same number. Its first sentence says the guest is "for browsers, Docker and more hardware" and "decided for stage 4"; the plan now has a browser without a window on our own layer, and the guest in stage 5. The row for an agent inside says "longer requests come in several messages, and the record already allows them"; no such message exists in section 11, and 9.2 limits `request` to 60,000 bytes. One proposed row said ABI 1 has "room for five worlds"; it holds exactly two (CH-01).
- **Proposed text.** First sentence of 18.2:

  > A Linux guest for Docker with all its features and for more hardware is planned for a later stage (next/road.md, stage 5). It will live **inside a world, above the floor**. A browser without a window is planned on our own Linux layer. Version 1 needs neither, and nothing here may block them. The numbers that the later plans take are listed once, in next/road.md, section 8.

  The row "Linux guest" becomes:

  > | Linux guest | call numbers 24 and 25 and reason 5 of ENTER; a guest's memory is a space of a second kind, so MAP, UNMAP and CLEAR cover it; registers in MOMENT carry their own length; tree levels up to 1 TB |

  The row "programs that insist on `https://` (stage 2)" loses "(stage 2)" and gets at its end: "Not part of the first public release."

  The right cell of the row "an agent inside the world, any AI by key" becomes:

  > key header and prefix fit the usual services; answers travel in pieces, so live output works. Still missing, and planned in next/any-ai.md: requests above 60,000 bytes, a record of model calls whose bytes lie outside the record, limits by calls and bytes, a list of the paths that a key opens

  New rows:

  > | copies of a world, templates, moments in memory | the kernel reaches world memory in one place (7.3); spaces are a cache (section 7); blocks may be shared between worlds (9.6); `WORLDS` is a constant, and section 6 names what is fixed for two worlds; record kinds 20 and above and call numbers 20 and 42 to 47 are free; the world kernel keeps no random state (8.5). Any third world needs ABI 2 |
  > | AVX | the size of a `Frame` belongs to the ABI number; the save area at byte 512 starts with the FXSAVE image; bytes 192 to 511 stay zero (section 8) |
  > | several contexts in one world | call numbers 21 and 22; the registers in MOMENT carry their own length and can hold several sets |
  > | worlds bigger than memory | history's call numbers 36 and 37; the world kernel does not depend on all pages being in memory (5.3) |
  > | a clock without a call; rights for a range | call numbers 6 and 23, each only if measured as needed |
  > | namespaces inside a world | every thread reaches its tables through `Tables` (14.3) |
  > | MCP revision 2026-07-28 (no handshake, `server/discover`, the version in every request) | `port` keeps nothing between requests; the new style is added in `mcp` and changes nothing in the floor |

- **Needed before:** together with CH-01 to CH-08; at the latest before workflows N3 and N4 of road.md are planned.
- **Risk:** none. Text only.
- **Touches code written now:** no.

## Part B. Advice for version 1's builders

Each of these costs little now. Version 1 can pass its tests without them, so they are not in part A. Without them a later stage rewrites something, or a test fails for a reason that is known today. All are sentences for the world kernel, except CH-16 to CH-18.

### CH-10. The signal frame is Linux's (8.5, new point; before signals are written in build step 4)

- **Problem:** the text lists the signal calls and says nothing about the frame on the program's stack. Run-times read and change that frame. A frame of our own design passes T19 and fails later.
- **Proposed text:**

  > A signal is delivered with Linux's frame on the program's stack (`rt_sigframe`): the return address, which is the restorer that the program gave to `rt_sigaction`; the context with all registers; the signal's details; and the 512-byte FXSAVE image, which starts at a multiple of 64. The context's flag word is 6. The stack pointer is first lowered by 128 bytes. Below that lie the image and the frame, placed so that the frame's address is 8 below a multiple of 16. The handler starts with the signal number in rdi, the address of the details in rsi, the address of the context in rdx, rax 0, and the direction flag cleared. `rt_sigreturn` loads every register from the frame as the handler left it. Write this from Linux's public headers and from the test program `sigtest` run on Linux (next/linux-programs.md, 3.4), not by translating Linux's code (rule 2).

- **Risk:** low. The flag word and the stack rule were read in Linux's code by the author of linux-programs.md; on a processor with XSAVE the word is 7 (measured).

### CH-11. The start values of a program, in full (8.5, new point; build step 4)

- **Problem:** 8.5 names two start values. glibc reads more, and the research's checker flagged the block as a risk it had not tested.
- **Proposed text:**

  > Start values of a program: `AT_HWCAP` (the feature word of CPUID leaf 1, register EDX), `AT_PAGESZ` 4096, `AT_CLKTCK` 100, `AT_PHDR`, `AT_PHENT` 56, `AT_PHNUM`, `AT_BASE`, `AT_FLAGS` 0, `AT_ENTRY`, `AT_UID`, `AT_EUID`, `AT_GID` and `AT_EGID` 0, `AT_SECURE` 0, `AT_RANDOM` (the address of 16 new bytes from RANDOM), `AT_HWCAP2` 0, `AT_EXECFN`, `AT_PLATFORM` (`x86_64`). Left out: `AT_SYSINFO_EHDR`, `AT_MINSIGSTKSZ` and the two rseq values (types 27 and 28).

- **Risk:** none. This is what Linux 6.18 gives `/bin/true`, less those four (measured twice on the build machine with `LD_SHOW_AUXV=1`). Whether glibc is content without `AT_MINSIGSTKSZ` shows in the first run of a glibc program.

### CH-12. Memory is promised freely, and who ends when the world is full (8.5, new point; better before build step 5)

- **Problem:** 8.5 says that reserved memory costs nothing. It does not say that writable memory is promised beyond what exists, nor what happens when the world has no page left. A test world of 64 MB can run full.
- **Proposed text:**

  > Memory is promised freely. `mmap` never fails because the world is short of pages, whatever the size and with or without `MAP_NORESERVE`. A page is taken when it is first touched. `/proc/sys/vm/overcommit_memory` reads `1`. When no page is free for the memory of a program, the world kernel ends the process that holds the most pages with signal 9, writes one line to `/var/pilot/oom`, and goes on. A write to a file that finds no free page answers -28 (no space left). The world kernel never stops itself for lack of pages; it keeps a few pages back for this path.

- **Risk:** low. Files and program memory share the world's pages, so both cases must be said.

### CH-13. Socket families that are not there answer -97 (8.5, new point; build step 5)

- **Proposed text:**

  > `socket` answers -97 (address family not supported) for every family the world kernel does not have, netlink among them. Checked on Linux: with netlink refused this way Node 22 still looks up a name and connects, and npm's own code catches the error of `os.networkInterfaces()`.

- **Why:** npm's run opened five netlink sockets on Linux, and the text does not say what `socket` answers for a family that is missing. **Risk:** none.

### CH-14. Count refused control codes and missing special files (8.4, 8.6; build step 4)

- **Problem:** `/proc/pilot/refused` counts refused calls by number. Much of what programs miss hides inside calls that exist (the traced tools used 10 `ioctl` codes, 14 `prctl` options and 8 `fcntl` commands), and a missing file under `/proc`, `/sys` or `/dev` is not counted at all.
- **Proposed text,** after the last sentence of 8.4:

  > The same file also counts every control code that was refused inside a call that exists, one line each: `call code count`, for example `ioctl 0x5401 3582`. This covers `ioctl`, `fcntl`, `prctl`, `arch_prctl`, `madvise`, the family and kind of a socket, socket options and `clone` flags. A second file, `/proc/pilot/missing`, lists every path under `/proc`, `/sys` and `/dev` that a program asked for and that is not there, with a count. Each file holds at most 1,000 lines; after that one line says `more`.

  In 8.6 add `pilot/missing` to the list under `/proc`.

- **Risk:** none. The bound keeps a random test from filling the world kernel's memory. It shortens build step 5.

### CH-15. Call groups, and calls that cannot report an error (8.4, at the end; build step 4)

- **Problem:** a half-built group breaks programs that the missing whole would not break: with `io_uring_setup` working and `io_uring_enter` missing, Node breaks (research-2, Linux programs, finding 2). And seven of the 27 calls that "may answer -38 at first" have no way to report an error to their program (`getuid` and its sisters, `getppid`, `gettid`, `time`): a program takes the -38 for a value and goes on. 8.5 found the same with `umask`.
- **Proposed text:**

  > A group of calls is answered whole or refused whole: io_uring (`io_uring_setup`, `io_uring_enter`, `io_uring_register`); protection keys (`pkey_alloc`, `pkey_mprotect`, `pkey_free`); pidfd (`pidfd_open`, `pidfd_send_signal`, `pidfd_getfd`, and the clone flag `CLONE_PIDFD`, which answers -22); inotify (`inotify_init`, `inotify_init1`, `inotify_add_watch`, `inotify_rm_watch`); the timer calls (`timer_create`, `timer_settime`, `timer_gettime`, `timer_delete`, `timer_getoverrun`); System V shared memory (`shmget`, `shmat`, `shmdt`, `shmctl`); reading extended attributes (`getxattr`, `lgetxattr`, `fgetxattr`, `listxattr`, `llistxattr`, `flistxattr`); setting them (`setxattr`, `lsetxattr`, `fsetxattr`, `removexattr`, `lremovexattr`, `fremovexattr`). A call whose C function cannot report an error must not stay refused once a program uses its value: `getuid`, `geteuid`, `getgid`, `getegid`, `getppid`, `gettid`, `time`, `umask`, `alarm`, `pause`, `sync`, `sched_yield`. Build these first of the 27. The list for the public release is rung B of next/linux-programs.md.

- **Risk:** none. No count of calls is written into the contract, because rung B's list is not frozen.

### CH-16. A guard for five-level page tables (section 4, boot program, step 1; optional)

- **Problem:** the boot program builds four-level page tables. If a PC's firmware hands over with five-level tables switched on, loading them would go wrong. Measured by the reviewer of linux-programs.md in one short QEMU run with the settings of 15.3: the firmware of the test set-up hands over with them off (CR4 = 0x668 in three samples). So this cannot happen in version 1's tests; it can on a real PC.
- **Proposed text,** added to step 1: "If five-level page tables are on at hand-over (CR4, bit 12), print `Pilot OS cannot run on this PC: five-level page tables are on.` and stop."
- **Needed before:** the first real PC. **Touches code written now:** yes, a few lines in the boot program. **Risk:** none.

### CH-17. One more pass line for T15 (optional)

first-version, 10.3, already says that `accept-encoding` and `range` never pass at a place with a key, and T15 has the broken build `bad_encoding`. One line would make the test check it directly. T15, added to "Pass": "the servers' logs show `accept-encoding: identity` and no `range` for every request to a place with a key."

### CH-18. One row on the cost of the page sums (18.2)

- **Problem:** the compile setting `sha2_backend="soft"` of 14.4 makes the page sums the largest cost of saving and going back, and nothing in the file says so. The first draft asked for a row in 17.2; that list is headed "Do these first", and this question must not hold up version 1.
- **Proposed row for 18.2:**

  > | faster page sums | every saved and every loaded page is summed with SHA-256 in software: 12 to 18.5 millionths of a second per 4 KiB page in three short tests on the build machine, against 2.6 to 3.1 with the processor's SHA instructions. SHA-256 stays, so the disk format does not change if history uses those instructions later. Not every processor has them, so the software way stays too |

## Part C. The public texts

design.md and the README are the owner's texts; nothing is changed without the owner's yes (decision 30). Every text below was written against the files as they were on the evening of 24 December 2026, and against [claims.md](claims.md): goals look like goals, and no speed is named before it is measured. All of part C should go in one commit, so that the stage numbers agree everywhere.

### CH-20. design.md, "What it runs on, and when": the stage table

- **Problem:** the table has six stages; road.md has seven, because the research asks for proof before a real PC is built. Stage 2 has "approve by phone", which no finding asks for (decision 17). Stage 4's pass rule "They work as on Linux" cannot be tested, and it puts browsers into the guest. Row 1 says "on Windows, Linux or Mac"; version 1 is built and tested in emulation on the build machine only.
- **Proposed text:**

  > Stages, not dates: each waits for the one before. The tests are in [next/road.md](next/road.md).
  >
  > | Stage | Runs on | What you can do | Passed when |
  > |---|---|---|---|
  > | 1. First version | QEMU, a free program that imitates a PC, on our build machine | See the promise hold in tests, with a shell, then npm | Every test passes, and fails when we remove its feature |
  > | 2. First public release | Your own PC with an Intel or AMD processor, in QEMU. Linux first; Windows and Intel Macs once tested. On newer Macs and other Arm computers only slowly | Goal: use npm, git, Python and C; an agent such as Claude Code or Codex works inside; copy a whole world | The release tests pass on each computer we name |
  > | 3. Proof | The same | Planned: read an outside review and the counts of a public break-in challenge; use it under other products | An outside person has reviewed the floor; a fair comparison with an agent in a virtual machine on Linux; 25 people use it weekly for four weeks |
  > | 4. First real PC | One or two named Intel models, network by cable | Start it from a USB stick | A month of daily work, no data lost |
  > | 5. Linux guest and Wi-Fi | More models, Intel processors first | Run Docker and graphics-card programs in a real Linux, a *guest* inside a world, kept away from the floor | The named guest tests pass |
  > | 6. Normal PCs | Most Intel and AMD PCs and laptops | Install it like Windows or Linux, with *signed start*: the PC checks that the system is genuine | 8 of 10 strangers install it without help |
  > | 7. Rival of Linux | Computers that agents run | Choose it instead of Linux for that job | A company's product runs on it, or companies pay |

- **Notes:** the name of stage 7 is kept as the owner wrote it (decision 16). "Approve by phone" is in no row (decision 17). "8 of 10" is our own estimate. The review and the challenge are "planned" because decisions 7, 11 and 12 are open.

### CH-21. design.md, "Will npm and other command-line tools work?"

- **Problem:** "Yes." under this heading reads as a promise for every tool; the research allows a tested list (research-2, Linux programs, findings 5 and 7). "386 system calls": Linux itself answers 370 of them (finding 1, corrected). "together used 100" disagrees with first-version, 17.1, which has 105 for a named set of tools.
- **Proposed text** for the first four paragraphs:

  > npm is our first test. It must run unchanged, with a small settings file.
  >
  > A program asks the system for things through *system calls*, such as "open this file". The *kernel*, the core program of a system, answers them. Pilot OS has its own kernel and will answer the calls that Linux programs make.
  >
  > Tested on Linux: we refused all but 47 system calls. (Linux's list has 386 entries, and Linux itself still answers 370 of them.) `npm install` still gave exactly the same files, and `npm test` passed. npm, a shell, git, Python, gcc, make and Node's child programs together used 105.
  >
  > We do not promise every Linux program. No system that is not Linux runs them all. We promise a list of tested programs that grows with every release.

### CH-22. design.md, "What is new" and three sentences

- **Problem:** (1) While Pilot OS itself runs as a virtual machine, "you must trust all the Linux below" is as true for Pilot OS as for its rivals, and the section does not say so. (2) Point 3 says Linux would have to change its drivers to match us; Qubes OS already shuts the network driver into its own virtual machine. (3) "Any AI that speaks *MCP* ... can connect": "any" cannot be tested, and MCP changed in a breaking way in July 2026. (4) "The agent can use them but never sees them": the research's checker found this too strong; a service can send a key back or give out a new one. (5) "What could go wrong" lacks four risks that the plans found.
- **Proposed text.** In point 1, "whatever root does is not a security hole" becomes "whatever root does on the main system is not a security hole". At the end of point 3, in place of "To match this, Linux would have to change how its drivers work.": "Qubes OS also shuts its network driver into a virtual machine of its own. Ours gets only encrypted data as well." After the three points:

  > While Pilot OS itself runs as a virtual machine (stages 1 to 3), the system below it and the program QEMU must be trusted too. From the first real PC on you trust the floor, its libraries, the PC's firmware and its processor, and nothing above them.

  "For the agent", last sentence:

  > An AI connects through *MCP*, a common standard for tools. The plan is that the port speaks the old and the new style of MCP from the first public release. We list the clients we tested.

  "For you", the two sentences on keys:

  > You also type your keys (passwords for web services) there. The agent can use them only through the door and under your rules. The design goal is that it cannot read or copy them. A service can still send a key back or give out a new one. A sign-in that a program makes inside the world is not protected in this way.

  "What could go wrong", four more points:

  > - **It will be slower than Linux in places.** Every Linux call passes through one more program, and the first versions use one processor. We publish where we are slower.
  > - **A cloud model can act on its own.** What the agent sends to a cloud model can go on from there: the model service can fetch pages or call other services when a request asks it to. The door does not see that.
  > - **The program that runs Pilot OS on your computer can have faults.** Until the first real PC, Pilot OS runs inside QEMU. A fault there can let an agent reach your computer.
  > - **Nobody may want it.** We found no proof of demand. After the first public release we count users, and we change the plan if they do not come.

### CH-23. design.md: browsers, Docker, the stage numbers and the status line

- **Problem:** "Tools that insist on `https://` come in stage 2, browsers and Docker in stage 4" is no longer the plan. Other sentences carry old stage numbers. Line 3 says "Nothing is built yet", which stops being true when code is pushed. The file ends with a question that is now decision 4.
- **Proposed text.** Last paragraph of the npm section:

  > npm is the last step of stage 1. Nothing goes public until npm, git, Python, a small C program and one agent program all work. A browser without a window is planned after the first public release, on our own layer. Docker with all its features needs a real Linux as a guest. That needs a PC with an Intel processor that lets us run one, so it will be missing when Pilot OS itself runs as a virtual machine on Windows or on a Mac. Tools that insist on `https://` come after the first public release.

  Line 3: "Nothing is built yet." becomes "Version 1 is being built. Nothing has been measured yet." In "What could go wrong": "Stage 4 adds a real Linux for those." becomes "Stage 5 plans a real Linux for those, on PCs that can run one."; "After stage 2 we compare fairly" becomes "In stage 3 we compare fairly". The last section: "From stage 4 on, Macs and other computers with Arm processors are not in this plan. Before that they can run Pilot OS only slowly. Is that all right? (Decision 4 in [next/decisions-for-the-owner.md](next/decisions-for-the-owner.md).)"

### CH-24. first-version, 18.1: limits that are missing

- **Problem:** the list that must be said openly lacks limits that follow from the file itself and from sources opened on the day of writing.
- **Proposed text,** new points:

  > - Version 1 runs as a virtual machine. The system below it, its hypervisor and QEMU must be trusted too. Whoever controls that system can read the disk and the machine key. And a fault in QEMU can let an agent with root in a world reach that system; in software emulation QEMU's makers promise no isolation at all.
  > - The sender's encryption uses `rustls-rustcrypto` 0.1.0-pre.0. Its README says: "USE THIS AT YOUR OWN RISK! DO NOT USE THIS IN PRODUCTION". Use test keys only (13.3).
  > - One processor. All files of a world are kept in its memory.

  The point on saving gets one more sentence: "On a real processor the page sums alone cost about 3 to 5 ms per changed megabyte with the settings of 14.4 (12 to 18.5 microseconds per page, measured on the build machine with an ordinary Linux build of the same library)."

- **Needed before:** the first public release (test R9 of road.md). The QEMU sentence quotes QEMU's security page, opened on 24 December 2026 by the reviewer of road.md.

### CH-25. first-version, section 1 ("Public"), 12.3 and T18

- **Problem:** (1) "Public means more: git, Python, a small C build and a real agent inside a world also work" leaves out a run with hardware virtualization on a named computer, without which the release is the slow path. (2) 12.3 says the agent "calls its model through a place, with the key added by the sender". A place of version 1 cannot carry a model call, and an agent that lives in the world that goes back forgets what it undid. (3) T18 is named "Any MCP client" and runs one client.
- **Proposed text.** Section 1:

  > **Public** means what [next/road.md](next/road.md), stage 2, says. Among other things: git, Python, a small C build and a real agent inside a world also work, on a named computer with hardware virtualization. Make no public release before that.

  12.3, in place of its last sentence ("In stage 2 the agent program runs inside the world ..."):

  > In stage 2 an agent program runs inside Pilot OS and calls its model through a *model place*, with the key added by the sender. A place of version 1 cannot do this yet: a model request passes 60,000 bytes after a few turns; a GET keeps only five headers; every call would stay in the record for ever; and rules 4 to 7 of 10.2 would answer a repeated call from the record, hold it or refuse it. The rules for model places are in [next/any-ai.md](next/any-ai.md). Whether the agent lives in the world it works in, or in a second world, is not decided (next/road.md, question Q1): an agent that lives in the world that goes back forgets what it undid. Nothing in version 1 is built for this, and nothing in version 1 may assume that the agent and its work share a world.

  T18: the title becomes "**T18 An MCP client** (step 3)", and "Pass" gets: "the result names the client and its version".

- **Note:** the first draft of the 12.3 text also said that the answer of a POST cannot arrive in pieces. That is wrong: 10.4 says "pieces of an answer go to the program as they come; only the end waits".

### CH-26. README.md

- **Problem:** the README is public. "Existing Linux programs should run without changes" and "It should work with any AI model and any agent program" read as promises of all programs and any AI. "Go back to any earlier moment": moments are thinned (9.6). The plan list has six stages and puts browsers into the guest. "There is no kernel code yet" stops being true when code is pushed. "AI coding agents do the research, the design work and the programming" gives the design work to the agents, while copyright and any patent rest on what the human decided (claims.md, entry 1.13).
- **Proposed text.** Status line, on the day code is pushed: "**Status on [date]: version 1 is being built. It has not passed its acceptance tests yet, and nothing has been measured.**" In "The idea": "the history, so the owner can go back to any kept moment with programs still running"; "Goal: Linux programs from a tested list run without changes. The list grows with every release."; "Goal: it works with the agent programs and model services on a tested list, through MCP and the usual model API formats." "The plan":

  > 1. First version in an emulator: our own kernel starts, the agent has full root, and the protected layer holds when we attack it ourselves.
  > 2. First public release: an image for your own Intel or AMD PC; npm, git and Python work, and an AI agent runs inside.
  > 3. Proof: an outside review, a fair comparison with Linux, and a count of real users. A public break-in challenge is planned.
  > 4. First real PC: install from a USB stick on one or two exact models.
  > 5. Linux as a guest inside it, for Docker and graphics-card programs; Wi-Fi.
  > 6. Normal PCs and laptops.
  > 7. Competing with Linux, starting with computers that AI agents run.

  "How it is made": "Built with AI coding agents under the direction of one person. No outside person has reviewed the code." "Licence": "No licence has been chosen yet, so no permission to reuse these files is given."

- **Needed before:** the next push. A lawyer reads the last two sentences when one is at hand (claims.md, section 5).

## Part D. Not changes to version 1: the contracts of later stages

These came to the lead as change requests. They are not needed for version 1 and must not be mixed into it. Each becomes part of the contract of its stage, written like first-version.md, when that stage starts. The plan file named has the text.

| Id | What | Places of first-version it will touch | Text is in | Stage |
|---|---|---|---|---|
| L-01 | The model place: a third kind of request next to read and send | 9.2, 9.5 (step 4), 9.6, 10.1 to 10.5, 10.7, 8.2, section 11, 13.1, 13.3, 14.2 (`sendcore::Job` takes one body today), section 16, 18.1 | any-ai.md, section 2 | N3 |
| L-02 | Place `i` also at `127.0.0.1`, port `7700 + i`; 426 for a WebSocket request | 8.7 | any-ai.md, DP1 and DP5 | N3 |
| L-03 | MCP in both styles; T18 gets a second part and the broken build `bad_mcp_era` | section 12, T18 | any-ai.md, 5.3 | N7 |
| L-04 | Rule 7 allows checks with real services and real model files by hand, by the owner's decision; no real key is typed into Pilot OS before the encryption library is reviewed or replaced; a test model server joins 15.7 | section 2 rule 7, 13.3, 15.7 | any-ai.md, 4.1 and 2.6; road.md, Q5 | N3 |
| L-05 | Tools `get` and `put`, 30,000 bytes per call; the record keeps no data of `put` | section 11, 12.1, 12.2, 9.2 | any-ai.md, section 9 | K1 |
| L-06 | A floor tool called from inside a world; `sent` from inside counts for the label only | section 11, 10.2 rule 3, 9.2 | any-ai.md, 5.4 | N3, N7 |
| L-07 | A check value after typing a key; `W` withdraws a key; the last `KEY` record wins | 13.1, 13.2 | any-ai.md, 4.1 and 4.5 | before a real key is typed |
| L-08 | Rule 5 and T22 for release images: for every program in an image its licence text, and for every GPL or LGPL program its source or a written offer; `seed/LICENCES` is written from the lock file | section 2 rule 5, T22 | linux-programs.md, 2.1; road.md, R10 | N2, N6 |
| L-09 | More than two worlds: ABI 2 | sections 4, 5.2, 5.4, 6, 7, 9.1, 9.6, 11, 12, 13.1 | speed.md, section 2 | N4 |
| L-10 | A place is added with the image tool while Pilot OS is stopped; a later `RULE` record replaces an earlier one; the screen changes limits with `SETLIMIT` | section 1, 9.2, 10.1, 15.2 | any-ai.md, DP13 | N3 |
| L-11 | The three meanings of `fsync`; messages `SYNC` and `SYNCED` | 8.4, section 11, 18.1 | linux-programs.md, 3.5 | N2 |
| L-12 | A second way out of ring 0 (the guest's VENTER) must ask 7.2 like the first; rows for a guest's exits | 7.1, 7.3 | linux-programs.md, 5.2 | N14 |

## Part E. Withdrawn, and what the check changed

- **Withdrawn: any-ai.md, request 4** (`accept-encoding: identity` and no `range` at a place with a key). first-version, 10.3, already has it, with the broken build `bad_encoding` in T15. What is left is advice CH-17.
- **Withdrawn: the new field `parts` in `Frame` and its check in ENTER** (linux-programs.md, request 1). Replaced by the text of CH-02.
- **Withdrawn: the image tool writes equal pages of two worlds once** (speed.md, request 4, second part). It would break T09 (a).
- **Withdrawn: road.md's sentence on "811,649 lines"** for design.md. That number is no longer in design.md. claims.md, rule F10, names the pair that is there now.
- **Withdrawn: a row in 17.2** for the page sums. It is CH-18, in 18.2.
- **Corrected in many requests:** record kind 19 is taken (`SHOWN`); ABI 1 holds exactly two worlds; namespaces belong to threads; tables are given back by CLEAR only; answers of sends do travel in pieces; counts of tests and broken builds are not written as numbers; "copied in milliseconds", "cannot read them" and a promised prize are not written into public text.
- **Not asked for, and why:** `MOMENT.parent`, the superblock, TAKE's bitmap, the tree levels, the event bits, the rule "PCID off" and clock reads as real calls need no change in version 1 for the later plan (speed.md, section 10).
