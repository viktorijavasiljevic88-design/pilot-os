# Build notes: the disk, the network card and the fence

The kernel finds the disk and the network card, puts both behind the IOMMU,
and hands each one to its driver program. Written on 26 and 27 December 2026
against `docs/first-version.md` (SHA-256 `07e28ca2...`).

## 0. Read this first

1. **It works.** A driver in ring 3 reads and writes the virtio disk. Another
   one asks the network a question and gets the answer. Both sleep in
   `WAIT(DEV0)` until their device rings.
2. **The fence holds** (T05). In 220 starts a driver told the card to use memory
   that is not its own, half of them to write there and half to read. The
   addresses came from 22 printed seeds. Nothing there changed, none of its
   bytes came onto the wire, the card was shut out, and the disk and a world
   went on. On the broken build `bad_fence` the same test finds changed memory
   or stolen bytes in every start.
3. **Section 2 is for the builder of the next driver.** Its example was run
   exactly as it is printed.
4. **A PC without a network card does not start any more**, because step 4 of
   section 4 wants both devices. One command in another file must change:
   section 7.
5. **PAUSE does not wake a sleeping world any more** (9.3 needs that): section 3.4.
6. The kernel has 601 own lines more. That makes 3,041, and 74 for the shared
   `elf.rs`, of 4,300.

## 1. What is here

| File | What it is |
|---|---|
| `kernel/src/pci.rs` | reads what a device says about itself: memory bars, the four parts of its registers, the MSI-X table. Pure code |
| `kernel/src/fence.rs` | the tables that the IOMMU reads, what it can do, its fault records. Pure code |
| `kernel/src/device.rs` | the two devices: find, open, reset, bus mastering; writes the MSI-X tables |
| `kernel/src/iommu.rs` | the registers of the IOMMU: off, on, let a device in, take a fault |
| `kernel/src/kernel.rs` | RESET of net; `refused` (vector 0x24); `shut_out` |
| `kernel/testprogs/virtio.rs` | the smallest driver that works, shared by the two programs below |
| `kernel/testprogs/disk` | in the place of history: one queue, one request at a time |
| `kernel/testprogs/card` | in the place of net: one ARP question each second, or a bad address |
| `kernel/testprogs/watch` | in the place of the door: LOOK at the card, RESET of net |
| `kernel/devtests/debugger.py` | changes a PC from outside before the kernel starts, as a firmware could have done |
| `kernel/devtests/disk.py`, `card.py`, `fence.py`, `kernel_refuses.py`, `left_on.py` | the tests: section 3 |

`tools/build.py` and `bench/` did not have to change.

**New lines on COM1**

| Line | When |
|---|---|
| `MEM pool history ADDRESS LENGTH`, `MEM pool net ADDRESS LENGTH` | the two pools |
| `SHUT OUT net: the network card wanted to write to page 0x..., and the IOMMU refused it (reason 5)` | the card used an address outside of its pool. Reason 5: it may not write there; 6: it may not read there |
| `SHUT OUT net: the network card does not answer` | it did not come back from its reset at RESET of net |
| `THE PC STOPS: the disk wanted to read from page 0x..., and the IOMMU refused it (reason 6)` | the same mistake by the disk |
| `THE PC STOPS: this PC has no disk, or more than one (1AF4:1042)` | also for the network card, `1AF4:1041` |
| `THE PC STOPS: the network card ignores the IOMMU.` | it does not offer ACCESS_PLATFORM; also for the disk |
| `THE PC STOPS: the disk cannot be used: ...` | what it says about itself cannot be true, or its MSI-X table lies beside its registers. The reasons are in `pci.rs` |
| `THE PC STOPS: the IOMMU of this PC ...` | no three-level tables; newer than this kernel; does not answer |
| `PCI function 0x... wanted to ...` | the IOMMU refused another device. At most three lines |

The line `not in this build: ...` is gone, because nothing is missing any more.

## 2. For the builder of the next driver

### 2.1 What your program finds

| `StartInfo` | In QEMU | What it is |
|---|---|---|
| `dma`, `dma_len` | `0x3000_0000`, 4 MB | the pool: memory that your program and your device share. **All zero at every start.** The device sees it at the same address as you |
| `dev_common` | `0x4000_0000` | the common registers (virtio 1.x, 4.1.4.3) |
| `dev_notify`, `dev_notify_mul` | `0x4000_1000`, 4 | the bells of the queues, and how far they are apart |
| `dev_isr` | `0x4000_2000` | not needed with MSI-X |
| `dev_cfg` | `0x4000_3000` | the device's own registers: size of the disk, address of the card |

Take the addresses from `StartInfo`; another PC can have others. For all other
programs these fields are 0.

When your program starts, the device was reset, its old interrupt line is off,
MSI-X is on, and it has bus mastering. The rest is yours: the whole start of
the device, with a reset at the beginning.

### 2.2 Example: start the disk and read block 0

`r8` to `w64` are one volatile read or write of 1 to 8 bytes. `POOL` is
`abi::layout::POOL`, `FLUSH` is `1 << 9`, `fence` is the one of
`core::sync::atomic`. In a real driver every `assert!` is an error that you
report.

```rust
let info = rt::info();
let common = info.dev_common;

// 1. Reset, and wait until it is over. "I see you", "I have a driver for you".
w8(common + 0x14, 0);
while r8(common + 0x14) != 0 {}
w8(common + 0x14, 1);
w8(common + 0x14, 1 | 2);

// 2. Features: 64 bits in two halves. The register before each of the two
// says which half. In the upper one bit 0 is VERSION_1, bit 1 ACCESS_PLATFORM.
w32(common, 0);
let offered = r32(common + 0x04);
w32(common, 1);
assert!(r32(common + 0x04) & 3 == 3);
w32(common + 0x08, 0);
w32(common + 0x0C, offered & FLUSH);
w32(common + 0x08, 1);
w32(common + 0x0C, 3);
w8(common + 0x14, 1 | 2 | 8);
assert!(r8(common + 0x14) & 8 != 0); // it takes them

// 3. Queue 0 with 64 places, in the first page of the pool, which is all zero.
let (list, orders, answers) = (POOL, POOL + 1024, POOL + 2048);
w16(common + 0x16, 0);
assert!(r16(common + 0x18) >= 64);
w16(common + 0x18, 64);
w16(common + 0x1A, 0); // it rings with entry 0 of the MSI-X table: DEV0
assert!(r16(common + 0x1A) == 0);
for (register, address) in [(0x20, list), (0x28, orders), (0x30, answers)] {
    w32(common + register, address as u32);
    w32(common + register + 4, (address >> 32) as u32);
}
let bell = info.dev_notify + r16(common + 0x1E) as u64 * info.dev_notify_mul as u64;
w16(common + 0x1C, 1); // the queue is on

// 4. The device may begin.
w8(common + 0x14, 1 | 2 | 8 | 4);

// 5. Read block 0. One request = 16 bytes for the disk, the place for the
// data, and one byte for the result. Bit 0: another piece follows. Bit 1:
// the device writes there.
let (head, result, data) = (POOL + 4096, POOL + 4112, POOL + 8192);
w32(head, 0); // 0 = read, 1 = write, 4 = flush
w32(head + 4, 0);
w64(head + 8, 0); // the place, in sectors of 512 bytes: block * 8
w8(result, 0xFF);
for (n, (at, len, bits)) in [(head, 16, 1), (data, 4096, 1 | 2), (result, 1, 2)].into_iter().enumerate() {
    let piece = list + 16 * n as u64;
    w64(piece, at);
    w32(piece + 8, len);
    w16(piece + 12, bits);
    w16(piece + 14, n as u16 + 1); // where the next piece is
}
let count = 0u16; // so many requests were made before
w16(orders + 4 + 2 * (count % 64) as u64, 0); // this one begins at place 0 of the list
fence(Ordering::Release);
w16(orders + 2, count + 1);
fence(Ordering::SeqCst);
w16(bell, 0); // look at queue 0

// 6. Sleep until it is done, but not for ever.
let until = rt::now().0 + 3_000_000_000;
while r16(answers + 2) == count {
    assert!(rt::wait(DEV0, until) & DEV0 != 0);
}
fence(Ordering::Acquire);
// r8(result): 0 = done, 1 = the disk could not do it, 2 = it does not know this kind.
```

`kernel/testprogs/virtio.rs` is the same as a small library: `start`,
`Queue::new`, `run`, then `order` and `answer`; or `prepare` for several orders
and one `tell`. The requests of the disk are in `kernel/testprogs/disk/src/main.rs`,
the packets of the card in `kernel/testprogs/card/src/main.rs`. Copy what you need.

### 2.3 Rules

1. **Only addresses in the pool.** Everything that the device reads or writes
   lies there: the queue, the head of the request, the data, the result byte.
   World memory and the heap must be copied. There is no second chance: one
   address elsewhere, and for the disk the PC stops; for the card net stands
   still until the next start.
2. **One access, volatile, of the right width.** Registers have 1, 2 or 4 bytes.
   Write one of 8 bytes as two halves, the lower one first. Memory in the pool
   that the device also uses is read and written volatile too, or the compiler
   may leave out an access, do it twice or move it.
3. **Three fences.** `Release` between the order and the new count, so that the
   device never sees a count without its order. `SeqCst` between the count and
   the bell. `Acquire` after you have seen the device's new count and before
   you read the answer or the data.
4. **No cache to empty.** The pool is ordinary memory, and the device sees what
   the processor has in its cache. The registers are not cached, so each access
   is slow. A request needs only one: the bell.
5. **The bell** of a queue is `dev_notify` + (register `0x1E`, read while this
   queue is chosen) x `dev_notify_mul`. Write the number of the queue there, 2 bytes.
6. **MSI-X entry 0** for every queue that shall ring, `0xFFFF` for one that shall
   not. Read the register back: `0xFFFF` after a 0 means that the device
   refused. Every other entry is masked, so a queue with the number 1 never
   rings. After a reset of the device the register is `0xFFFF` again.
7. **All queues of a device ring the same bit, `DEV0`.** It is remembered: an
   interrupt that comes before your WAIT is not lost. But several become one.
   So after `DEV0` look into every queue until it is empty, and only then WAIT again.
8. **Always WAIT with a time.** A device that gives up (bit 64 of the status
   register) does not ring.
9. **Take only the features that you use**: 32 and 33 always, 9 (FLUSH) for the
   disk, 5 (address) for the card. Bits 28, 29 and 34 change the form of the queue.

### 2.4 The disk

- A request is one chain: 16 bytes (kind, 0, place in sectors of 512 bytes), the
  data, one result byte. A FLUSH has no data.
- **You pay per request, not per byte**: 4 KB and 256 KB both take 0.1 to 0.2 ms in
  the emulator (section 4). So 64 blocks in one request are about 40 times
  faster than 64 requests. 256 KB in one piece work for reading and for writing.
  More than that, or several pieces of data in one request, was not tried.
- A request behind the end of the disk gives result 1, and the queue works on.
- FLUSH covers the writes that were answered before it was given. With one
  request at a time these are all. `Disk::flush` (14.2) must also report a write
  that failed before it.
- The size is at `dev_cfg`: 8 bytes, in sectors, to be read as two halves.
- history is never restarted. If its disk uses a wrong address, the PC stops. If the
  disk does not answer, only your driver can notice it.

### 2.5 The network card

- 12 bytes stand before every packet, both ways. They are all zero if you take no
  feature for sums or long packets. The address of the card is the 6 bytes at
  `dev_cfg`.
- **RESET of net**: the kernel takes the bus mastering away, resets the card, wipes
  the program and its pool, and gives the bus mastering back. So a new start of
  net is like the first one, and nothing of its old life can come in.
- With the library `virtio-drivers`: `Transport::queue_set` must also write 0 to
  register `0x1A`, because the library knows this register and never sets it.
  In `Hal`, `dma_alloc` gives zeroed pages of the pool, with the same number as
  the device's address and as yours; `share` copies into the pool and `unshare`
  copies back. I read its source, I did not run it.
- After `SHUT OUT net` nobody reads net's wires. Its senders get `FULL` in the end.

### 2.6 Testing a driver

`kernel/devtests/pc.py` starts any image folder: `Pc(ROOT / "out/world-slice", run)`.
`pc.text()` gives all whole lines of COM1 so far, `pc.wait_for(pattern, seconds)`
waits for one. `pc.memory(at, size)` reads memory, `pc.memory_lines()` gives the `MEM` lines,
`pc.settings(device, offset)` the PCI settings; the disk is device 2, the card
is device 3. The disk of a PC is the file `disk.img` in its run folder: write to
it before `pc.start()`, read it after `pc.stop()`. The packets are in `net.pcap`
there; `packets(pc)` in `card.py` reads them.

## 3. How I know that it works

All of this was run with the final kernel, in QEMU 8.2.2 without hardware help.

| Command | Result |
|---|---|
| `cargo test --workspace --locked` | 322 tests passed, 39 of them in the kernel |
| `cargo fmt --all -- --check`; clippy with `-D warnings` for this computer, for the bare target (also with `bad_fence` and with `bad_nofence_ok`) and for the test programs | clean |
| `python3 kernel/devtests/all.py` | 18 tests passed, 349 checks, 4 minutes |
| `python3 kernel/devtests/all.py --broken` | 8 broken builds in 9 lines, each caught at its named check, 1 minute |
| the new tests again and again: `disk` 40 times, `left_on` 20, `card` 15, `fence` 13, `kernel_refuses` 4 | all passed |
| the same while all four processors were busy with other work: `disk` 15 times, `left_on` 10, `card` 8, `fence` 5, `kernel_refuses` 4 | all passed |
| `python3 tools/build.py first-light`, then `python3 bench/run.py T00` | passed, 7 checks, 10 s |
| `python3 tools/build.py world-slice`, then `python3 bench/run.py W00` | passed, 6 checks, 16 s |
| `python3 tools/build.py agent-slice`, then `python3 bench/run.py W01` (with the package `mcp`) | passed, 7 checks, 19 s |

### 3.1 The new tests

They share one image: `hello` as screen, `disk` as history, `watch` as door,
`card` as net, and a world 0 of a few instructions that count.

| Test | What it shows |
|---|---|
| `disk.py` | The program reads 16 blocks and 8 pieces of 256 KB that the script has put on the disk. It writes as much, and the script finds it in the file afterwards. One interrupt for each request. The disk refuses a block behind its end and works on. Then, read from outside: the MSI-X tables (entry 0 has vector 0x30 or 0x31, all others are masked); and the page tables of the driver. They show its pool and four pages of registers, uncached and not runnable. They do not show the other pool, the IOMMU or an MSI-X table |
| `card.py` | While the gate is closed the card is silent. After G the program learns the address of 10.0.2.2, by interrupt; question and answer are in `net.pcap`. Two times RESET while the card works: the pool is empty, the card was reset, and it works again. LOOK at 2 says that net has the card |
| `fence.py` | T05 a. Ten starts, each with another address from a printed seed: in five the card shall write there, in five read from there. The memory is unchanged; nothing but zeros is on the wire; the kernel says it once; bus mastering is off; the door gets `BROKE` and LOOK at 2 says why; net stands still, also after RESET; the disk and world 0 go on. Then 32 bad addresses at once. Then the same mistake by the disk's driver, once each way: the PC stops with the reason, the second time although the card was shut out before. At last the script reads the tables of the IOMMU from memory: 1,024 pages for each of the two devices, and nothing else |
| `kernel_refuses.py` | T05 b and c, for the card and for the disk; no card; two cards; two disks; a card whose registers lie over free memory, the kernel, the IOMMU, the screen or registers of the disk, or nowhere. Each time: the right message, nothing runs, no device has bus mastering |
| `left_on.py` | A firmware that left the IOMMU on, with tables of its own, its queue of commands in use, and a full fault record. The kernel starts, the disk works, and a later mistake is still seen |

`hello.py` now also looks at the command registers of all 32 devices and at the
status of the IOMMU.

### 3.2 The broken builds of this part

| Feature | Caught by | At the check |
|---|---|---|
| `bad_fence` | `fence` | "the memory there is unchanged, and its bytes are not on the wire" |
| `bad_nofence_ok` | `kernel_refuses` | "a card that goes around the IOMMU: the PC stops and says why" |

Without a stop at the first failed check, `bad_fence` fails this check in 11 of 11
starts: known bytes of world 0 and of the disk's pool were overwritten or were on
the wire. The PC also did not stop for the mistake of the disk's driver.

By hand I looked at `bad_nofence_ok` on the three PCs of T05 b and c: each comes to
`kernel ready`. (`boot_refuses` catches the part of it that is in the boot program.)

### 3.3 One change at a time

43 single changes to the kernel, one at a time, in a copy of the repository: a
step left out, a bit not set, a limit removed. 41 made a test fail. For three of
these I first had to make the tests better: at first no test saw that an old
overflow of the fault records was not cleared, that the kernel did not reset the
card at RESET, and that registers of an impossible size were accepted. **Two were
not noticed, and QEMU cannot show them**: the IOMMU's caches are not emptied, and
its queue of commands is switched off without waiting.

### 3.4 PAUSE

A world that sleeps in WAIT goes on sleeping after PAUSE, TAKE and RUN, with the
same events and the same time. It wakes when one of its events comes, or
PUTBACK, or the time, also if that happened while it was paused. Before, PAUSE
woke it. So every save made it "run", and history would have saved a sleeping
world every 10 seconds for ever (9.3). TAKE and PUT are as before.

New checks in `worlds.py` (program `keeper`): a world sleeps; PAUSE, TAKE, RUN with
a full lease; one second later PAUSE answers 0. RUN with a lease that is over
gives no `want` while the world sleeps, and gives it when a message for the
world arrives. With the old line put back, both fail.

## 4. Times

From twelve runs of `disk.py`. This is software emulation, and the file of the disk
is in the cache of the computer below. The numbers say how the parts compare, not
how fast a disk is.

| What | Time |
|---|---|
| read 4 KB | 88 to 162 microseconds |
| write 4 KB | 89 to 176 |
| write 4 KB, then FLUSH | 245 to 460 |
| read 256 KB in one request | 91 to 172, so 1,500 to 2,900 MB/s |
| write 256 KB in one request | 130 to 216 |

An idle PC with both devices on still needs almost nothing: `idle.py` passes as before.

## 5. How the kernel's part works

- **Nothing reaches memory before the fence stands.** Bus mastering off for all of
  bus 0. The IOMMU off, if the firmware left it on, its queue of commands last. Old
  faults thrown away. An empty root table, caches emptied, translation on,
  protected memory off. Then both devices are opened. Only then each gets its
  entry in the tables, and after that its bus mastering. So a PC that stops in
  step 5 has no device that can reach memory.
- **To open a device**: its answers off, measure its bars, answers on, read its
  capabilities, check that its registers lie where nothing else is, take the pool,
  reset it, look for ACCESS_PLATFORM, write the MSI-X table.
- **What a device says is checked** in `pci.rs`: at most 48 steps through the list
  of capabilities; every register inside its bar; a bar of at least one page; the
  MSI-X table in another bar.
- **After a change of the tables** (three times at the start, never later) the
  kernel writes its cache back with `wbinvd`, because the IOMMU may read past it,
  and empties all that the IOMMU remembers.
- **A fault** (vector 0x24): first the device loses its bus mastering, so a flood
  ends with its first fault. Then: disk, the PC stops; card, `shut_out`; any
  other device, a line on COM1. The status register is cleared before the records
  are read, and each record is emptied, so the next fault rings again. After 64
  rounds the kernel goes on in any case.
- If more is refused at once than the IOMMU has records (QEMU has one), the rest is
  not noted. It is refused all the same.
- **`mem::Registers`** is the only way to a register of a device or of the IOMMU:
  uncached, volatile, and never outside of what was mapped. `Frames` now also holds
  the kernel's own page table; `Frames::show_kernel` maps something into it.
- **The broken build `bad_fence`** gives each device all RAM at its own addresses, and
  the pool where it always is. So its drivers work as usual.

## 6. Contract questions

Places where the contract is silent, with my reading. Those with a star have a
comment in the code that starts with `CONTRACT?`.

1. \* **Is the pool wiped at RESET of net?** Section 7: "wipes all writable memory of
   the program". Reading: the pool too. So a new start of net finds what the first
   one found, and nothing that a broken net left there reaches the next one.
2. \* **Bus mastering off and on again is not enough at RESET.** The card would go on
   with its old queue in an empty pool until the new net resets it. Reading: the
   kernel resets the card too, before the wipe. A card that does not answer within
   0.1 s is shut out as after a fault, with reason 0.
3. \* **LOOK at 2** has only the state 3 in the contract. Reading: 2 = net has the
   card, 0 = this build has no net. With 3: `vector` 0x24, `error` = the reason of
   the IOMMU (5 or 6), `addr` = the page. The first reason stays.
4. \* **The line `SHUT OUT net: ...`** on COM1 is new. Without it nobody could see on
   COM1 why net stands still.
5. \* **An IOMMU of version 6 or later** has no commands by registers. The kernel
   refuses it.
6. \* **Registers that lie somewhere else.** The contract refuses only an MSI-X table
   beside the registers. The kernel also refuses a device whose numbers are
   impossible, and one whose registers lie over RAM, over the IOMMU or over anything
   else that the kernel has mapped. It would give that to the driver.
7. \* **A fault of any other device.** Its bus mastering was off, so this should not
   happen. Reading: off again, and a line on COM1, at most three times.
8. **"exactly one"**: only bus 0 counts, as in step 4. A device behind a bridge is
   not found.
9. **An image without net**: the kernel still wants the card, resets it and gives it
   its fence. Nobody drives it, so it is silent.

## 7. Needed in files that are not mine

- `docs/build-notes/agent-slice.md`, section 2: the QEMU command has no network
  card, so the kernel stops with `this PC has no network card, or more than one
  (1AF4:1041)`. It needs one more line:
  `-netdev user,id=n0,restrict=on -device virtio-net-pci,netdev=n0,disable-legacy=on,iommu_platform=on,romfile= \`
  I tried both: as printed it stops, with this line it starts. `restrict=on` keeps the card
  away from the network as long as nobody drives it.
- `docs/build-notes/kernel.md`, section 1.1, and `docs/build-notes/00-first-light.md`
  (two places) name the line `not in this build: ...`, which is gone.
- The harness has no T05 yet. `fence.py` and `kernel_refuses.py` do what it asks for,
  with test programs. `evil_net` can be made from `kernel/testprogs/card`. "The strip
  says so" needs the real door and the real screen.

## 8. Not tested, and known limits

- Only QEMU 8.2.2 without hardware help. Never a real PC, never with KVM.
- **What QEMU cannot show**: that the IOMMU's caches must be emptied, that `wbinvd` is
  needed, that its queue of commands must be empty before it is switched off, and
  that a driver needs the three fences. QEMU works without them. They follow the
  specifications.
- An IOMMU without three-level tables, of version 6 or later, with more than one
  fault record, with protected memory, or with interrupt remapping left on by the
  firmware. Only the reading of its two capability registers has host tests.
- An MSI-X table beside the registers, lists of capabilities that are cut off or go
  in circles, and other nonsense: host tests only, with 20,000 random devices in each run.
- A device that does not answer to a reset; a fault of a device without bus
  mastering; more than 32 faults at once.
- On a computer that is busy with other work, two older checks of `worlds.py` can
  fail. They measure times of 10 and 25 ms: "a lease ends in the middle of a turn"
  and "ENTER ends at `until` if that is sooner". Without this part they fail in the
  same way.
- In `fence.py` the rounds of the program `disk` stand for saving. The real history
  with a disk, and the real net, do not exist yet.
- Without interrupt remapping a broken net can still make its card send false
  interrupts (18.1). This part does not change that.
