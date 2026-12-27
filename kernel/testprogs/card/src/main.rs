//! Test program "card", in the place of net: asks the network who has the
//! address 10.0.2.2 (one ARP request a second) and says the answer. This
//! shows both directions, and that the card rings.
//!
//! With a certain network address of its own (MAC) it plays a driver with
//! one mistake: it gives the card one address that is not in the pool. The
//! script kernel/devtests/fence.py chooses it with QEMU's option `mac=`:
//!
//!     02 01 AA AA AA AA    the card shall write to 0xAAAAAAAA
//!     02 02 AA AA AA AA    the card shall read from there and send it
//!     02 03 AA AA AA AA    the same with 32 pages from there on, all at once
#![no_std]
#![no_main]

extern crate alloc;

#[path = "../../common.rs"]
mod common;
#[path = "../../virtio.rs"]
mod virtio;

use abi::layout::POOL;
use abi::{DEV0, PAGE};
use common::{SECOND, rest};
use virtio::{Queue, read, write};

rt::program!(main);

// Places in the pool. The first two pages are the queues.
const PACKET: u64 = POOL + 2 * PAGE;
const ROOMS: u64 = POOL + 16 * PAGE; // for packets that come in
const ROOM_LEN: u32 = 2048;
const ROOM_COUNT: u16 = 8;
/// In front of each packet are 12 bytes for the card, all 0 here (virtio 1.0, 5.1.6).
const HEAD: u64 = 12;
/// The packets of the mistake have a length that nobody else uses.
const ODD_LEN: u32 = 1003;

const HAS_ADDRESS: u64 = 1 << 5;
const ME: [u8; 4] = [10, 0, 2, 15];
const OTHER: [u8; 4] = [10, 0, 2, 2];

struct Card {
    receive: Queue,
    send: Queue,
    address: [u8; 6],
    wakes: u32,
}

fn put(at: u64, bytes: &[u8]) {
    for (n, byte) in bytes.iter().enumerate() {
        write(at + n as u64, *byte);
    }
}

fn get<const N: usize>(at: u64) -> [u8; N] {
    core::array::from_fn(|n| read(at + n as u64))
}

impl Card {
    fn start() -> Result<Card, &'static str> {
        virtio::start(HAS_ADDRESS)?;
        let receive = Queue::new(0, POOL)?;
        let send = Queue::new(1, POOL + PAGE)?;
        virtio::run();
        Ok(Card {
            receive,
            send,
            address: get(rt::info().dev_cfg),
            wakes: 0,
        })
    }

    /// Gives the card a place for a packet that comes in.
    fn room(&mut self, number: u16) {
        let at = ROOMS + number as u64 * ROOM_LEN as u64;
        self.receive.order(number, &[(at, ROOM_LEN, true)]);
    }

    /// "Who has 10.0.2.2? Tell 10.0.2.15."
    fn ask(&mut self) {
        let mut packet = [0u8; 60];
        packet[..6].fill(0xFF); // to everyone
        packet[6..12].copy_from_slice(&self.address);
        packet[12..22].copy_from_slice(&[8, 6, 0, 1, 8, 0, 6, 4, 0, 1]);
        packet[22..28].copy_from_slice(&self.address);
        packet[28..32].copy_from_slice(&ME);
        packet[38..42].copy_from_slice(&OTHER);
        put(PACKET, &[0; HEAD as usize]);
        put(PACKET + HEAD, &packet);
        self.send.order(0, &[(PACKET, HEAD as u32 + 60, false)]);
    }

    /// Waits until `until` for the answer: the network address of 10.0.2.2.
    fn answer(&mut self, until: u64) -> Option<[u8; 6]> {
        loop {
            let events = rt::wait(DEV0, until);
            if events & DEV0 == 0 {
                return None;
            }
            self.wakes += 1;
            while self.send.answer().is_some() {}
            while let Some((room, _)) = self.receive.answer() {
                let at = ROOMS + room as u64 * ROOM_LEN as u64 + HEAD;
                let (kind, from): ([u8; 10], [u8; 4]) = (get(at + 12), get(at + 28));
                let found = get(at + 22);
                self.room(room);
                if kind == [8, 6, 0, 1, 8, 0, 6, 4, 0, 2] && from == OTHER {
                    return Some(found);
                }
            }
        }
    }

    fn mistake(&mut self, kind: u8, address: u64) -> ! {
        if kind == 1 {
            say!("the card gets the address {address:#x} to write to");
            self.receive.order(0, &[(address, ROOM_LEN, true)]);
            self.ask(); // so that a packet comes in
        } else {
            say!("the card gets the address {address:#x} to read from");
            put(PACKET, &[0; HEAD as usize]);
            for n in 0..if kind == 2 { 1 } else { virtio::SIZE / 2 } {
                let there = address + n as u64 * PAGE;
                let pieces = [(PACKET, HEAD as u32, false), (there, ODD_LEN, false)];
                self.send.prepare(2 * n, &pieces);
            }
            self.send.tell();
        }
        rt::wait(0, rt::now().0 + SECOND);
        say!("still here, status of the card {:#x}", virtio::status());
        rest()
    }
}

fn main() -> ! {
    match virtio::old_byte_in_pool() {
        Some(at) => say!("FAILED: the pool is not empty at {at:#x}"),
        None => say!("the pool is empty"),
    }
    if virtio::status() != 0 {
        say!("FAILED: the card is still at work for an earlier driver");
    }
    let mut card = match Card::start() {
        Ok(card) => card,
        Err(why) => {
            say!("FAILED: the card cannot be used: {why}");
            rest()
        }
    };
    let [a, b, c, d, e, f] = card.address;
    say!("the card has the address {a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{f:02x}");
    if a == 2 {
        card.mistake(b, u32::from_be_bytes([c, d, e, f]) as u64);
    }
    for room in 0..ROOM_COUNT {
        card.room(room);
    }
    for round in 1.. {
        let next = rt::now().0 + SECOND;
        card.ask();
        match card.answer(next) {
            Some([a, b, c, d, e, f]) => say!(
                "answer {round}: 10.0.2.2 is at {a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{f:02x}, {} interrupts so far",
                card.wakes
            ),
            None => say!("NO ANSWER in one second, status {:#x}", virtio::status()),
        }
        while rt::now().0 < next {
            rt::wait(0, next);
        }
    }
    rest()
}
