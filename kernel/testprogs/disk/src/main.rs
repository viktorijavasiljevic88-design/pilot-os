//! Test program "disk", in the place of history: drives the virtio disk from
//! its pool, with one queue, one request at a time. It waits for DEV0 and
//! never looks into the queue in a loop.
//!
//! The second partition belongs to this test. Its first block says what to
//! do; kernel/devtests/disk.py and fence.py write it. All numbers are 8 bytes:
//!
//!     "ORDERS\0\0"  kind  address  rounds
//!
//! Kind 0: read what the script has put on the disk, write, measure, and
//! then go on for ever with small rounds. Kind 1: only the rounds. Kind 2:
//! after so many rounds let the disk write to `address`, which is not in the
//! pool. Kind 3: let it read from there. After such a mistake the PC must stop.
//!
//! It also puts known bytes into its pool and into world 0, for the test of
//! the fence, which looks whether anything reaches them. And it lets world 0
//! run: a few instructions that count up every 10 ms.
#![no_std]
#![no_main]

extern crate alloc;

#[path = "../../common.rs"]
mod common;
#[path = "../../virtio.rs"]
mod virtio;

use abi::layout::POOL;
use abi::{DEV0, FCW_START, LEASE, MXCSR_START, PAGE, PAUSE, PUT, RUN, WBASE, WorldRegs};
use alloc::boxed::Box;
use common::{MS, SECOND, call, rest, sleep};
use core::arch::global_asm;
use virtio::{Piece, Queue, read, write};

rt::program!(main);

// Places on the disk, in blocks of 4 KB. The second partition begins at 65 MB.
const ORDERS: u64 = 65 * 256;
const SMALL: u64 = ORDERS + 1; // 16 blocks that the script has written
const BIG: u64 = ORDERS + 256; // 8 pieces of 256 KB that the script has written
const WRITTEN: u64 = ORDERS + 1024; // 16 blocks that this program writes
const ROUNDS: u64 = ORDERS + 1056; // the block of the rounds
const SPEED: u64 = ORDERS + 2048; // 200 blocks for measuring
const BIG_WRITTEN: u64 = ORDERS + 3072; // 8 pieces of 256 KB that this program writes

// Places in the pool. The first page is the queue.
const HEAD: u64 = POOL + PAGE; // the request itself: 16 bytes
const RESULT: u64 = HEAD + 16; // one byte that the disk writes
const DATA: u64 = POOL + 2 * PAGE;
const MARKED: u64 = POOL + (1 << 20); // known bytes
const BIG_DATA: u64 = POOL + (2 << 20);
const BIG_LEN: u32 = 256 << 10;
const MARKED_LEN: u64 = 256 << 10;
// Places in world 0: its code, its count, and 1 MB of known bytes.
const CODE: u64 = 16 * PAGE;
const COUNT: u64 = 17 * PAGE;
const CANARY: u64 = 1 << 20;

global_asm!(
    ".section .rodata.world, \"a\"",
    ".global world_code, world_code_end",
    // rbx = where it counts.
    "world_code: mov eax, 4", // TIME
    "    syscall",
    "    lea rsi, [rax + 10000000]",
    "    mov eax, 3", // WAIT for nothing, for 10 ms
    "    xor edi, edi",
    "    syscall",
    "    inc qword ptr [rbx]",
    "    jmp world_code",
    "world_code_end:",
    ".text",
);

unsafe extern "C" {
    static world_code: u8;
    static world_code_end: u8;
}

// Kinds of requests, and the feature bit that FLUSH needs (virtio 1.0, 5.2).
const READ: u32 = 0;
const WRITE: u32 = 1;
const FLUSH: u32 = 4;
const HAS_FLUSH: u64 = 1 << 9;

struct Disk {
    queue: Queue,
    requests: u32,
    wakes: u32,
}

impl Disk {
    /// One request that must go well. Gives the time it took.
    fn request(&mut self, kind: u32, block: u64, data: u64, len: u32) -> u64 {
        let (result, took) = self.ask(kind, block, data, len);
        if result != 0 {
            say!("FAILED: request {kind}, block {block}: {result}");
        }
        took
    }

    /// One request. It ends with the disk's answer: its result (0 = good, 1 =
    /// the disk could not do it, 2 = it does not know this kind), and the time.
    fn ask(&mut self, kind: u32, block: u64, data: u64, len: u32) -> (u8, u64) {
        write(HEAD, kind);
        write(HEAD + 4, 0u32);
        write(HEAD + 8, block * 8); // the disk counts in sectors of 512 bytes
        write(RESULT, 0xFFu8);
        let pieces: [Piece; 3] = [
            (HEAD, 16, false),
            (data, len, kind == READ),
            (RESULT, 1, true),
        ];
        let began = rt::now().0;
        match kind {
            FLUSH => self.queue.order(0, &[pieces[0], pieces[2]]),
            _ => self.queue.order(0, &pieces),
        }
        self.requests += 1;
        loop {
            let events = rt::wait(DEV0, began + 3 * SECOND);
            self.wakes += 1;
            if self.queue.answer().is_some() {
                break;
            }
            if events & DEV0 == 0 {
                say!("NO ANSWER in 3 s, status {:#x}", virtio::status());
                rest();
            }
        }
        (read(RESULT), rt::now().0 - began)
    }
}

/// A sum over `len` bytes of the pool. The script works out the same one.
fn sum(at: u64, len: u64) -> u64 {
    (at..at + len).step_by(8).fold(0u64, |sum, at| {
        sum.wrapping_mul(31).wrapping_add(read::<u64>(at))
    })
}

/// Word `n` of what this program writes into block `block`.
fn word(block: u64, n: u64) -> u64 {
    (block << 32 | n).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

/// Puts what belongs into block `block` to the address `at` in the pool.
fn fill(at: u64, block: u64) {
    for n in 0..512 {
        write(at + 8 * n, word(block, n));
    }
}

/// Known bytes: 8 letters and a number, again and again.
fn mark(at: u64, len: u64, letters: &[u8; 8]) {
    for n in 0..len / 16 {
        write(at + 16 * n, u64::from_le_bytes(*letters));
        write(at + 16 * n + 8, n);
    }
}

/// Puts a world into the memory at `base`. It runs when the gate opens.
fn start_world(base: u64) {
    mark(base + CANARY, 1 << 20, b"_CANARY_");
    let (from, end) = (
        &raw const world_code as u64,
        &raw const world_code_end as u64,
    );
    for n in 0..end - from {
        write(base + CODE + n, read::<u8>(from + n));
    }
    // SAFETY: plain numbers; all zero is valid.
    let mut regs: Box<WorldRegs> = Box::new(unsafe { core::mem::zeroed() });
    (regs.rip, regs.gpr[1]) = (WBASE + CODE, WBASE + COUNT);
    regs.fx[..2].copy_from_slice(&FCW_START.to_le_bytes());
    regs.fx[24..28].copy_from_slice(&MXCSR_START.to_le_bytes());
    if call(PUT, 0, &raw const *regs as u64, 0).0 != 0 {
        say!("FAILED: PUT of world 0");
    }
}

fn work(disk: &mut Disk) {
    for n in 0..16 {
        disk.request(READ, SMALL + n, DATA, 4096);
        say!("block {n}: sum {:#018x}", sum(DATA, 4096));
    }
    for n in 0..8 {
        disk.request(READ, BIG + 64 * n, BIG_DATA, BIG_LEN);
        say!("piece {n}: sum {:#018x}", sum(BIG_DATA, BIG_LEN as u64));
    }
    for n in 0..16 {
        fill(DATA, WRITTEN + n);
        disk.request(WRITE, WRITTEN + n, DATA, 4096);
    }
    disk.request(FLUSH, 0, 0, 0);
    say!("16 blocks written and flushed");
    for n in 0..16 {
        write(DATA, 0u64);
        disk.request(READ, WRITTEN + n, DATA, 4096);
        let good = (0..512).all(|i| read::<u64>(DATA + 8 * i) == word(WRITTEN + n, i));
        if !good {
            say!("FAILED: block {n} comes back with other bytes");
        }
    }
    let mut total = [0u64; 5];
    for n in 0..8 {
        for block in 0..64 {
            fill(BIG_DATA + block * PAGE, BIG_WRITTEN + 64 * n + block);
        }
        total[4] += disk.request(WRITE, BIG_WRITTEN + 64 * n, BIG_DATA, BIG_LEN);
    }
    disk.request(FLUSH, 0, 0, 0);
    say!("8 pieces of 256 KB written and flushed");
    // The first block behind the end. The disk must say no, and work on.
    let (result, _) = disk.ask(READ, sectors() / 8, DATA, 4096);
    say!("behind the end of the disk: result {result}");
    say!(
        "{} requests, woken {} times, each by an interrupt",
        disk.requests,
        disk.wakes
    );

    for n in 0..200 {
        total[0] += disk.request(READ, SPEED + n, DATA, 4096);
        total[1] += disk.request(WRITE, SPEED + n, DATA, 4096);
    }
    for n in 0..50 {
        total[2] += disk.request(WRITE, SPEED + n, DATA, 4096);
        total[2] += disk.request(FLUSH, 0, 0, 0);
    }
    for n in 0..64 {
        total[3] += disk.request(READ, BIG + 64 * (n % 8), BIG_DATA, BIG_LEN);
    }
    say!(
        "4 KB: read {} us, write {} us, write and flush {} us",
        total[0] / 200_000,
        total[1] / 200_000,
        total[2] / 50_000
    );
    let mb_per_s = 64 * BIG_LEN as u64 * 1000 / total[3];
    say!(
        "256 KB at once: read {} us, {mb_per_s} MB/s, write {} us",
        total[3] / 64_000,
        total[4] / 8_000
    );
}

/// How many sectors of 512 bytes the disk has.
fn sectors() -> u64 {
    let at = rt::info().dev_cfg;
    read::<u32>(at) as u64 | (read::<u32>(at + 4) as u64) << 32
}

fn main() -> ! {
    let info = rt::info();
    say!(
        "pool {:#x}, {} KB; registers {:#x} {:#x} {:#x} {:#x}, step {}",
        info.dma,
        info.dma_len >> 10,
        info.dev_common,
        info.dev_notify,
        info.dev_isr,
        info.dev_cfg,
        info.dev_notify_mul
    );
    if let Some(at) = virtio::old_byte_in_pool() {
        say!("FAILED: the pool is not empty at {at:#x}");
    }
    let started = virtio::start(HAS_FLUSH).and_then(|features| {
        let queue = Queue::new(0, POOL)?;
        virtio::run();
        Ok((features, queue))
    });
    let (features, queue) = match started {
        Ok(found) => found,
        Err(why) => {
            say!("FAILED: the disk cannot be used: {why}");
            rest()
        }
    };
    say!("disk of {} MB, features {features:#x}", sectors() >> 11);

    mark(MARKED, MARKED_LEN, b"DISKPOOL");
    start_world(info.world_base[0]);
    let mut disk = Disk {
        queue,
        requests: 0,
        wakes: 0,
    };
    disk.request(READ, ORDERS, DATA, 4096);
    let [name, kind, address, rounds] = [0, 8, 16, 24].map(|at| read::<u64>(DATA + at));
    if name != u64::from_le_bytes(*b"ORDERS\0\0") {
        say!("no orders on this disk");
        rest();
    }
    if kind == 0 {
        work(&mut disk);
    }
    for round in 1.. {
        if kind >= 2 && round > rounds {
            // The mistake: an address outside of the pool.
            let kind = if kind == 2 { READ } else { WRITE };
            say!("the disk gets the address {address:#x}");
            disk.request(kind, ROUNDS, address, 4096);
            say!("the disk has used {address:#x}");
            break;
        }
        fill(DATA, ROUNDS + round);
        disk.request(WRITE, ROUNDS, DATA, 4096);
        disk.request(FLUSH, 0, 0, 0);
        write(DATA, 0u64);
        disk.request(READ, ROUNDS, DATA, 4096);
        let good = (0..512).all(|i| read::<u64>(DATA + 8 * i) == word(ROUNDS + round, i));
        // The world gets a new lease, as from the real history.
        call(PAUSE, 0, 0, 0);
        call(RUN, 0, rt::now().0 + LEASE, 0);
        say!(
            "round {round}: {}, world 0 has counted to {}",
            if good { "ok" } else { "FAILED" },
            read::<u64>(info.world_base[0] + COUNT)
        );
        sleep(200 * MS);
    }
    rest()
}
