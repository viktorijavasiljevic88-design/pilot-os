//! The smallest driver for a virtio device that works in ring 3: what the
//! test programs "disk" and "card" share. It shows what the kernel gives to a
//! driver, and what a driver must do with it (docs/build-notes/devices.md).
//!
//! Virtio 1.x: the registers of `StartInfo.dev_*`, and queues ("split
//! virtqueues") in the pool. The device sees the pool at the same addresses
//! as this program. Any other address is refused by the IOMMU.
#![allow(dead_code)]

use core::sync::atomic::{Ordering, fence};

/// Every access to a register, and to memory that the device also uses, is
/// one volatile read or write. Otherwise the compiler may leave it out, do it
/// twice or move it.
pub fn read<T: Copy>(at: u64) -> T {
    // SAFETY: the callers give addresses of the registers or of the pool, and read plain numbers.
    unsafe { (at as *const T).read_volatile() }
}

pub fn write<T: Copy>(at: u64, value: T) {
    // SAFETY: as in `read`.
    unsafe { (at as *mut T).write_volatile(value) }
}

// Registers of the common part.
const FEATURES_FROM: u64 = 0x00;
const FEATURES: u64 = 0x04;
const TAKEN_FROM: u64 = 0x08;
const TAKEN: u64 = 0x0C;
const CONFIG_VECTOR: u64 = 0x10;
const STATUS: u64 = 0x14;
const QUEUE: u64 = 0x16;
const QUEUE_SIZE: u64 = 0x18;
const QUEUE_VECTOR: u64 = 0x1A;
const QUEUE_ON: u64 = 0x1C;
const QUEUE_NOTIFY: u64 = 0x1E;
const QUEUE_PARTS: [u64; 3] = [0x20, 0x28, 0x30];

// Steps of the start, as bits of the status register.
const SEEN: u8 = 1;
const HAS_DRIVER: u8 = 2;
const RUNS: u8 = 4;
const FEATURES_FIT: u8 = 8;

/// Features that every device behind the fence must have: version 1 of
/// virtio, and "goes through the IOMMU".
pub const VERSION_1: u64 = 1 << 32;
pub const ACCESS_PLATFORM: u64 = 1 << 33;

/// This queue rings DEV0. The kernel has set up entry 0 of the MSI-X table
/// and nothing else.
const RINGS: u16 = 0;
const SILENT: u16 = 0xFFFF;

/// Steps 1 to 6 of the start of a virtio device. Gives the features that it
/// has out of `wanted`. After this the queues are set up, then `run`.
pub fn start(wanted: u64) -> Result<u64, &'static str> {
    let common = rt::info().dev_common;
    // The reset is over when the register shows 0.
    write(common + STATUS, 0u8);
    while read::<u8>(common + STATUS) != 0 {}
    write(common + STATUS, SEEN);
    write(common + STATUS, SEEN | HAS_DRIVER);
    // 64 feature bits in two halves.
    let mut offered = 0;
    for half in 0..2u32 {
        write(common + FEATURES_FROM, half);
        offered |= (read::<u32>(common + FEATURES) as u64) << (32 * half);
    }
    let must = VERSION_1 | ACCESS_PLATFORM;
    if offered & must != must {
        return Err("it does not offer version 1 and ACCESS_PLATFORM");
    }
    let taken = offered & (must | wanted);
    for half in 0..2u32 {
        write(common + TAKEN_FROM, half);
        write(common + TAKEN, (taken >> (32 * half)) as u32);
    }
    write(common + STATUS, SEEN | HAS_DRIVER | FEATURES_FIT);
    if read::<u8>(common + STATUS) & FEATURES_FIT == 0 {
        return Err("it does not take these features");
    }
    write(common + CONFIG_VECTOR, SILENT);
    Ok(taken)
}

/// The last step: the device may use its queues from now on.
pub fn run() {
    let status = SEEN | HAS_DRIVER | FEATURES_FIT | RUNS;
    write(rt::info().dev_common + STATUS, status);
}

/// 64 (0x40) in it means: the device has given up and needs a reset.
pub fn status() -> u8 {
    read(rt::info().dev_common + STATUS)
}

/// How many pieces of memory a queue can hold at once.
pub const SIZE: u16 = 64;

/// One queue. It takes one page of the pool: the list of pieces, then the
/// ring of orders to the device, then the ring of its answers.
pub struct Queue {
    pieces: u64,
    orders: u64,
    answers: u64,
    /// The register that tells the device to look at this queue.
    notify: u64,
    number: u16,
    ordered: u16,
    answered: u16,
}

/// A piece of memory for the device: address, length, and whether the device writes to it.
pub type Piece = (u64, u32, bool);

impl Queue {
    /// Sets up queue `number` in the page at `page`, which must be zero.
    pub fn new(number: u16, page: u64) -> Result<Queue, &'static str> {
        let info = rt::info();
        let common = info.dev_common;
        write(common + QUEUE, number);
        if read::<u16>(common + QUEUE_SIZE) < SIZE {
            return Err("a queue is missing or too short");
        }
        write(common + QUEUE_SIZE, SIZE);
        write(common + QUEUE_VECTOR, RINGS);
        if read::<u16>(common + QUEUE_VECTOR) != RINGS {
            return Err("it does not take the number of the interrupt");
        }
        let parts = [page, page + 1024, page + 2048];
        for (register, part) in QUEUE_PARTS.into_iter().zip(parts) {
            // 64 bits in two halves, the lower one first.
            write(common + register, part as u32);
            write(common + register + 4, (part >> 32) as u32);
        }
        let place: u16 = read(common + QUEUE_NOTIFY);
        write(common + QUEUE_ON, 1u16);
        Ok(Queue {
            pieces: parts[0],
            orders: parts[1],
            answers: parts[2],
            notify: info.dev_notify + place as u64 * info.dev_notify_mul as u64,
            number,
            ordered: 0,
            answered: 0,
        })
    }

    /// Gives one order to the device.
    pub fn order(&mut self, first: u16, pieces: &[Piece]) {
        self.prepare(first, pieces);
        self.tell();
    }

    /// Writes one order down: pieces of memory that belong together, first
    /// those that the device reads, then those that it writes to. They take the
    /// places from `first` on in the list; the caller keeps orders apart.
    pub fn prepare(&mut self, first: u16, pieces: &[Piece]) {
        for (n, (address, len, device_writes)) in pieces.iter().enumerate() {
            let (place, last) = (first + n as u16, n + 1 == pieces.len());
            let at = self.pieces + 16 * place as u64;
            write(at, *address);
            write(at + 8, *len);
            // Bit 0: another piece follows. Bit 1: the device writes.
            write(at + 12, !last as u16 | (*device_writes as u16) << 1);
            write(at + 14, if last { 0 } else { place + 1 });
        }
        write(self.orders + 4 + 2 * (self.ordered % SIZE) as u64, first);
        self.ordered = self.ordered.wrapping_add(1);
    }

    /// Shows the device all orders that were prepared.
    pub fn tell(&mut self) {
        // It must see the orders before it sees the new count ...
        fence(Ordering::Release);
        write(self.orders + 2, self.ordered);
        // ... and the count before it is told to look.
        fence(Ordering::SeqCst);
        write(self.notify, self.number);
    }

    /// The next answer of the device: the first place of that order in the
    /// list, and how many bytes the device has written.
    pub fn answer(&mut self) -> Option<(u16, u32)> {
        if read::<u16>(self.answers + 2) == self.answered {
            return None;
        }
        // Nothing that the device has written is read before its count.
        fence(Ordering::Acquire);
        let at = self.answers + 4 + 8 * (self.answered % SIZE) as u64;
        self.answered = self.answered.wrapping_add(1);
        Some((read::<u32>(at) as u16, read(at + 4)))
    }
}

/// Where the first byte of the pool is that is not 0. A program that starts
/// must find none, also after RESET (section 7).
pub fn old_byte_in_pool() -> Option<u64> {
    let info = rt::info();
    let words = (info.dma..info.dma + info.dma_len).step_by(8);
    words.into_iter().find(|at| read::<u64>(*at) != 0)
}
