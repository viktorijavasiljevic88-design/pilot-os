//! The driver of the network card: a virtio network device (virtio 1.2,
//! sections 2.7, 4.1 and 5.1).
//!
//! The kernel has found the card, mapped its registers, and set up its
//! interrupt and the IOMMU, so the card reaches nothing but the pool (5.5).
//! It uses the same addresses for the pool as this program.
//!
//! Every buffer has its place in the pool for good. So the card is never
//! given an address that is made of anything that came from outside.

use abi::{PAGE, StartInfo};
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};
use core::slice;
use core::sync::atomic::{Ordering, fence};
use smoltcp::phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken};
use smoltcp::time::Instant;

// The common registers, as offsets (4.1.4.3).
const FEATURES_PART: u64 = 0; // which 32 of its features the card shows
const FEATURES: u64 = 4;
const TAKEN_PART: u64 = 8; // and which 32 the driver takes
const TAKEN: u64 = 12;
const CONFIG_VECTOR: u64 = 16;
const STATUS: u64 = 20;
const QUEUE: u64 = 22; // the queue that the registers from here on speak about
const QUEUE_SIZE: u64 = 24;
const QUEUE_VECTOR: u64 = 26;
const QUEUE_ON: u64 = 28;
const QUEUE_BELL: u64 = 30;
const QUEUE_PLACES: u64 = 32; // three addresses of 8 bytes: table, asked, done

// STATUS (2.1), and the features that this driver needs: the card has an
// address of its own, speaks version 1, and goes through the IOMMU.
const SEEN: u8 = 1;
const DRIVER: u8 = 2;
const DRIVER_OK: u8 = 4;
const FEATURES_OK: u8 = 8;
const NEEDS_RESET: u8 = 0x40;
const NEEDED: [u32; 2] = [1 << 5, 0b11];
const NO_VECTOR: u16 = 0xFFFF;

/// Entries of a queue, and as many buffers. A buffer holds one packet, and in
/// front of it 12 bytes about it, which are all 0 here (5.1.6).
const ENTRIES: u16 = 256;
const HEAD: usize = 12;
const PACKET_MOST: usize = 1514;
const BUFFER: u64 = 2048;
const _: () = assert!((HEAD + PACKET_MOST) as u64 <= BUFFER);
/// A queue takes two pages: the table in the first one, the two lists in the second.
const ASKED: u64 = PAGE;
const DONE: u64 = PAGE + 1024;
/// A queue and its buffers.
const QUEUE_LEN: u64 = 2 * PAGE + ENTRIES as u64 * BUFFER;
const _: () = assert!(2 * QUEUE_LEN <= abi::layout::POOL_LEN);

// Flags: of an entry that the card writes to (2.7.5), of the list of what was
// asked (no interrupt, please), of the list of what is done (no bell, please).
const CARD_WRITES: u16 = 2;
const NO_INTERRUPT: u16 = 1;
const NO_BELL: u16 = 1;

fn get<T: Copy>(at: u64) -> T {
    // SAFETY: only addresses of the registers and of the pool come here, and
    // the caller of `start` promises that both are there.
    unsafe { read_volatile(at as *const T) }
}

fn set<T: Copy>(at: u64, value: T) {
    // SAFETY: as in `get`.
    unsafe { write_volatile(at as *mut T, value) }
}

struct Queue {
    /// Where it begins in the pool.
    at: u64,
    bell: u64,
    number: u16,
    given: u16,
    /// So many of them the card knows of.
    told: u16,
    back: u16,
}

impl Queue {
    /// Sets up a queue. Its part of the pool is all 0.
    fn new(info: &StartInfo, number: u16, flags: u16) -> Result<Queue, &'static str> {
        let (common, at) = (info.dev_common, info.dma + number as u64 * QUEUE_LEN);
        set(common + QUEUE, number);
        if get::<u16>(common + QUEUE_SIZE) < ENTRIES {
            return Err("its queues are too short");
        }
        set(common + QUEUE_SIZE, ENTRIES);
        set(common + QUEUE_VECTOR, 0u16); // the kernel has set up entry 0 for us
        if get::<u16>(common + QUEUE_VECTOR) != 0 {
            return Err("it gives no interrupt");
        }
        for (i, place) in (0..).zip([at, at + ASKED, at + DONE]) {
            set(common + QUEUE_PLACES + 8 * i, place as u32);
            set(common + QUEUE_PLACES + 8 * i + 4, (place >> 32) as u32);
        }
        let queue = Queue {
            at,
            bell: info.dev_notify
                + get::<u16>(common + QUEUE_BELL) as u64 * info.dev_notify_mul as u64,
            number,
            given: 0,
            told: 0,
            back: 0,
        };
        for entry in 0..ENTRIES {
            let place = at + 16 * entry as u64;
            set(place, queue.buffer(entry));
            set(place + 8, BUFFER as u32);
            set(place + 12, flags);
        }
        set(common + QUEUE_ON, 1u16);
        Ok(queue)
    }

    fn buffer(&self, entry: u16) -> u64 {
        self.at + 2 * PAGE + entry as u64 * BUFFER
    }

    /// Gives a buffer to the card. It looks at it after the next `ring`.
    fn give(&mut self, entry: u16) {
        set(
            self.at + ASKED + 4 + 2 * (self.given % ENTRIES) as u64,
            entry,
        );
        self.given = self.given.wrapping_add(1);
    }

    fn ring(&mut self) {
        if self.told == self.given {
            return;
        }
        // The buffers must be in their places before the card sees the new
        // number, and it must see that before it says whether it wants a bell.
        fence(Ordering::SeqCst);
        set(self.at + ASKED + 2, self.given);
        self.told = self.given;
        fence(Ordering::SeqCst);
        if get::<u16>(self.at + DONE) & NO_BELL == 0 {
            set(self.bell, self.number);
        }
    }

    /// The next buffer that the card gives back, and how many bytes it has written there.
    fn take(&mut self) -> Option<(u16, usize)> {
        if get::<u16>(self.at + DONE + 2) == self.back {
            return None;
        }
        fence(Ordering::SeqCst);
        let place = self.at + DONE + 4 + 8 * (self.back % ENTRIES) as u64;
        self.back = self.back.wrapping_add(1);
        let (entry, bytes): (u32, u32) = (get(place), get(place + 4));
        Some(((entry % ENTRIES as u32) as u16, bytes as usize))
    }
}

pub struct Card {
    comes: Queue,
    goes: Queue,
    /// Buffers for packets that go out.
    free: Vec<u16>,
    /// The address of STATUS.
    status: u64,
    pub mac: [u8; 6],
}

impl Card {
    /// Resets the card and sets it up. The error says what is wrong with it.
    ///
    /// # Safety
    /// The registers of a virtio network card are mapped where the `dev_...`
    /// fields say, and `dma` is the start of its zeroed pool, which the card
    /// reaches under the same addresses. Nobody else uses any of it.
    pub unsafe fn start(info: &StartInfo) -> Result<Card, &'static str> {
        let common = info.dev_common;
        set(common + STATUS, 0u8);
        while get::<u8>(common + STATUS) != 0 {
            core::hint::spin_loop();
        }
        set(common + STATUS, SEEN | DRIVER);
        for (part, needed) in (0u32..).zip(NEEDED) {
            set(common + FEATURES_PART, part);
            if get::<u32>(common + FEATURES) & needed != needed {
                return Err("it has no address, or it is too old");
            }
            set(common + TAKEN_PART, part);
            set(common + TAKEN, needed);
        }
        set(common + STATUS, SEEN | DRIVER | FEATURES_OK);
        if get::<u8>(common + STATUS) & FEATURES_OK == 0 {
            return Err("it does not work with this driver");
        }
        set(common + CONFIG_VECTOR, NO_VECTOR);
        let mut card = Card {
            comes: Queue::new(info, 0, CARD_WRITES)?,
            goes: Queue::new(info, 1, 0)?,
            free: (0..ENTRIES).collect(),
            status: common + STATUS,
            mac: core::array::from_fn(|i| get(info.dev_cfg + i as u64)),
        };
        // Nobody waits for a packet to be gone. Its buffer is taken back at the next one.
        set(card.goes.at + ASKED, NO_INTERRUPT);
        set(common + STATUS, SEEN | DRIVER | FEATURES_OK | DRIVER_OK);
        (0..ENTRIES).for_each(|entry| card.comes.give(entry));
        card.ring();
        Ok(card)
    }

    /// Tells the card what is new.
    pub fn ring(&mut self) {
        self.comes.ring();
        self.goes.ring();
    }

    /// It has stopped working because something was wrong (2.1.2).
    pub fn is_broken(&self) -> bool {
        get::<u8>(self.status) & NEEDS_RESET != 0
    }

    /// Takes back the buffers of packets that are gone. `false`: all are under way.
    pub fn has_free(&mut self) -> bool {
        while let Some((entry, _)) = self.goes.take() {
            self.free.push(entry);
        }
        !self.free.is_empty()
    }
}

pub struct Came<'a> {
    queue: &'a mut Queue,
    entry: u16,
    bytes: usize,
}

pub struct Goes<'a> {
    queue: &'a mut Queue,
    free: &'a mut Vec<u16>,
}

impl RxToken for Came<'_> {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R {
        let place = self.queue.buffer(self.entry) as *const u8;
        // SAFETY: the buffer lies in the pool, `bytes` is not longer than it,
        // and the card has given it back, so nobody writes to it.
        let packet = unsafe { slice::from_raw_parts(place, self.bytes) };
        let result = f(packet.get(HEAD..).unwrap_or_default());
        self.queue.give(self.entry);
        result
    }
}

impl TxToken for Goes<'_> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R {
        // `receive` and `transmit` give a token only if a buffer is free.
        let entry = self.free.pop().expect("no buffer for a packet");
        let bytes = HEAD + len.min(PACKET_MOST);
        let place = self.queue.buffer(entry) as *mut u8;
        // SAFETY: the buffer lies in the pool, `bytes` fit into it, and the
        // card has given it back. Its first bytes are 0 since the start.
        let packet = unsafe { slice::from_raw_parts_mut(place, bytes) };
        let result = f(&mut packet[HEAD..]);
        set(self.queue.at + 16 * entry as u64 + 8, bytes as u32);
        self.queue.give(entry);
        result
    }
}

impl Device for Card {
    type RxToken<'a> = Came<'a>;
    type TxToken<'a> = Goes<'a>;

    fn receive(&mut self, now: Instant) -> Option<(Came<'_>, Goes<'_>)> {
        self.transmit(now)?;
        let Some((entry, bytes)) = self.comes.take() else {
            // Everything is read. The card shall get its buffers back.
            self.ring();
            return None;
        };
        let came = Came {
            queue: &mut self.comes,
            entry,
            bytes: bytes.min(BUFFER as usize),
        };
        let (queue, free) = (&mut self.goes, &mut self.free);
        Some((came, Goes { queue, free }))
    }

    fn transmit(&mut self, _: Instant) -> Option<Goes<'_>> {
        if !self.has_free() {
            // The card shall get on with it.
            self.goes.ring();
            return None;
        }
        let (queue, free) = (&mut self.goes, &mut self.free);
        Some(Goes { queue, free })
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut all = DeviceCapabilities::default();
        (all.medium, all.max_transmission_unit) = (Medium::Ethernet, PACKET_MOST);
        all
    }
}
