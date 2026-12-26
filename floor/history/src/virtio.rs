//! The driver of the disk: a virtio block device (virtio 1.2, sections 2.7,
//! 4.1 and 5.2). One queue, one request at a time (contract, 14.1).
//!
//! The kernel has found the device, mapped its registers, and set up its
//! interrupt and the IOMMU, so the device reaches nothing but the pool (5.5).
//! It uses the same addresses for the pool as this program.
//!
//! The device can write into the pool whenever it wants. So its bytes are
//! copied out first and checked afterwards (every block has a sum, 9.1), and
//! nothing that it writes is ever used as an address or a length.

use crate::disk::{Drive, MOST};
use abi::{BLOCK, PAGE, StartInfo};
use core::ptr::{copy_nonoverlapping, read_volatile, write_volatile};
use core::sync::atomic::{Ordering, fence};
use histfmt::Fail;

pub struct Virtio<W: FnMut()> {
    /// The register that tells the device to look at the queue.
    bell: *mut u8,
    pool: *mut u8,
    blocks: u64,
    /// So many requests were made. The device counts the same way.
    sent: u16,
    /// Sleeps until the interrupt of the device. It may come back too early.
    wait: W,
}

// The common registers, as offsets (4.1.4.3).
const FEATURES_PART: usize = 0; // which 32 of its features the device shows
const FEATURES: usize = 4;
const TAKEN_PART: usize = 8; // and which 32 the driver takes
const TAKEN: usize = 12;
const CONFIG_VECTOR: usize = 16;
const STATUS: usize = 20;
const QUEUE: usize = 22; // the queue that the registers from here on speak about
const QUEUE_SIZE: usize = 24;
const QUEUE_VECTOR: usize = 26;
const QUEUE_ON: usize = 28;
const QUEUE_BELL: usize = 30;
const QUEUE_PLACES: usize = 32; // three addresses of 8 bytes: table, asked, done

// STATUS (2.1), and the features that this driver needs: the device offers
// FLUSH, speaks version 1, and goes through the IOMMU.
const SEEN: u8 = 1;
const DRIVER: u8 = 2;
const DRIVER_OK: u8 = 4;
const FEATURES_OK: u8 = 8;
const NEEDED: [u32; 2] = [1 << 9, 0b11];
const NO_VECTOR: u16 = 0xFFFF;

// The pool, as offsets: the table of the pieces of a request, the list of
// what was asked, the list of what is done, the head and the answer of the
// one request, and its data.
const TABLE: usize = 0;
const ASKED: usize = 0x80;
const DONE: usize = 0x100;
const HEAD: usize = 0x180;
const ANSWER: usize = 0x190;
const DATA: usize = 0x1000;
const POOL_USED: usize = DATA + MOST * BLOCK;
const _: () = assert!(POOL_USED <= abi::layout::POOL_LEN as usize);
/// Entries of the queue: a power of two, and at least the three of a request.
const ENTRIES: u16 = 4;

// Flags of a piece (2.7.5), and the kinds of requests (5.2.6).
const NEXT: u16 = 1;
const DEVICE_WRITES: u16 = 2;
const READ: u32 = 0;
const WRITE: u32 = 1;
const FLUSH: u32 = 4;

/// Reads a register or a field that the device writes.
fn get<T: Copy>(base: *mut u8, offset: usize) -> T {
    // SAFETY: `base` is one of the addresses given to `start`, whose caller
    // promises that the whole structure is mapped there. All offsets are
    // constants of this file and are multiples of the size of `T`.
    unsafe { read_volatile(base.add(offset).cast::<T>()) }
}

fn set<T: Copy>(base: *mut u8, offset: usize, value: T) {
    // SAFETY: as in `get`.
    unsafe { write_volatile(base.add(offset).cast::<T>(), value) }
}

impl<W: FnMut()> Virtio<W> {
    /// Resets the device and sets it up. The error says what is wrong with it.
    ///
    /// # Safety
    /// The registers of a virtio block device are mapped where the `dev_...`
    /// fields say, and `dma` is the start of its zeroed pool, which the device
    /// reaches under the same addresses. Nobody else uses any of it.
    pub unsafe fn start(info: &StartInfo, wait: W) -> Result<Self, &'static str> {
        let (common, config) = (info.dev_common as *mut u8, info.dev_cfg as *mut u8);
        set(common, STATUS, 0u8);
        while get::<u8>(common, STATUS) != 0 {
            core::hint::spin_loop();
        }
        set(common, STATUS, SEEN | DRIVER);
        for (part, needed) in (0u32..).zip(NEEDED) {
            set(common, FEATURES_PART, part);
            if get::<u32>(common, FEATURES) & needed != needed {
                return Err("it cannot make writes safe, or it is too old");
            }
            set(common, TAKEN_PART, part);
            set(common, TAKEN, needed);
        }
        set(common, STATUS, SEEN | DRIVER | FEATURES_OK);
        if get::<u8>(common, STATUS) & FEATURES_OK == 0 {
            return Err("it does not work with this driver");
        }
        set(common, CONFIG_VECTOR, NO_VECTOR);
        set(common, QUEUE, 0u16);
        if get::<u16>(common, QUEUE_SIZE) < ENTRIES {
            return Err("its queue is too short");
        }
        set(common, QUEUE_SIZE, ENTRIES);
        set(common, QUEUE_VECTOR, 0u16); // the kernel has set up entry 0 for us
        if get::<u16>(common, QUEUE_VECTOR) != 0 {
            return Err("it gives no interrupt");
        }
        for (i, place) in [TABLE, ASKED, DONE].into_iter().enumerate() {
            let address = info.dma + place as u64;
            set(common, QUEUE_PLACES + 8 * i, address as u32);
            set(common, QUEUE_PLACES + 8 * i + 4, (address >> 32) as u32);
        }
        // The number comes from the device, so it is looked at before it becomes an address.
        let bell = get::<u16>(common, QUEUE_BELL) as u64 * info.dev_notify_mul as u64;
        if bell >= PAGE || !bell.is_multiple_of(2) {
            return Err("its registers are not where they should be");
        }
        set(common, QUEUE_ON, 1u16);
        set(common, STATUS, SEEN | DRIVER | FEATURES_OK | DRIVER_OK);
        let sectors = get::<u32>(config, 0) as u64 | (get::<u32>(config, 4) as u64) << 32;
        Ok(Virtio {
            // The kernel maps whole pages, and `bell` is less than one.
            bell: (info.dev_notify + bell) as *mut u8,
            pool: info.dma as *mut u8,
            blocks: sectors / (BLOCK as u64 / 512),
            sent: 0,
            wait,
        })
    }

    /// One request, from the question to the answer.
    fn ask(&mut self, kind: u32, block: u64, bytes: usize) -> Result<(), Fail> {
        let pool = self.pool;
        set(pool, HEAD, kind);
        set(pool, HEAD + 8, block * (BLOCK as u64 / 512));
        set(pool, ANSWER, 0xFFu8);
        let data = if kind == READ { DEVICE_WRITES } else { 0 };
        let pieces = [
            (HEAD, 16, NEXT),
            (DATA, bytes, NEXT | data),
            (ANSWER, 1, DEVICE_WRITES),
        ];
        // A flush has no data.
        for (i, (at, len, flags)) in (0u16..).zip(pieces.into_iter().filter(|piece| piece.1 > 0)) {
            let entry = TABLE + 16 * i as usize;
            set(pool, entry, pool as u64 + at as u64);
            set(pool, entry + 8, len as u32);
            set(pool, entry + 12, flags);
            set(pool, entry + 14, i + 1);
        }
        // Every request begins with entry 0 of the table, and the list of what
        // was asked says 0 everywhere since the pool was wiped. Only its
        // counter changes, after everything else is in its place.
        fence(Ordering::SeqCst);
        self.sent = self.sent.wrapping_add(1);
        set(pool, ASKED + 2, self.sent);
        fence(Ordering::SeqCst);
        set(self.bell, 0, 0u16);
        // No time limit: as long as the device may still write, nobody else
        // may use the pool, and without the disk nothing goes on anyway (9.3).
        while get::<u16>(pool, DONE + 2) != self.sent {
            (self.wait)();
        }
        fence(Ordering::SeqCst);
        match get::<u8>(pool, ANSWER) {
            0 => Ok(()),
            _ => Err(Fail::Io),
        }
    }

    /// Is this a request that the pool and the disk have room for?
    fn fits(&self, block: u64, bytes: usize) -> Result<(), Fail> {
        let count = bytes / BLOCK;
        let good = bytes.is_multiple_of(BLOCK) && (1..=MOST).contains(&count);
        let good = good && self.blocks.checked_sub(block) >= Some(count as u64);
        if good { Ok(()) } else { Err(Fail::Io) }
    }
}

impl<W: FnMut()> Drive for Virtio<W> {
    fn blocks(&self) -> u64 {
        self.blocks
    }

    fn read(&mut self, block: u64, bytes: &mut [u8]) -> Result<(), Fail> {
        self.fits(block, bytes.len())?;
        self.ask(READ, block, bytes.len())?;
        // SAFETY: `fits` has compared the length with the room for data in the
        // pool, which no request uses now. `bytes` lies outside the pool.
        unsafe { copy_nonoverlapping(self.pool.add(DATA), bytes.as_mut_ptr(), bytes.len()) };
        Ok(())
    }

    fn write(&mut self, block: u64, bytes: &[u8]) -> Result<(), Fail> {
        self.fits(block, bytes.len())?;
        // SAFETY: as in `read`.
        unsafe { copy_nonoverlapping(bytes.as_ptr(), self.pool.add(DATA), bytes.len()) };
        self.ask(WRITE, block, bytes.len())
    }

    fn flush(&mut self) -> Result<(), Fail> {
        self.ask(FLUSH, 0, 0)
    }
}
