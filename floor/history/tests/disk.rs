//! Partition 2, reading ahead and joining writes, against a disk in RAM.

use abi::PART_TYPE;
use histfmt::{Disk, Fail};
use history::disk::{Drive, MOST, Part};
use std::cell::RefCell;
use std::rc::Rc;

const FIRST: u64 = 100;
const BLOCKS: u64 = 1_000;

#[derive(Clone, PartialEq, Debug)]
enum Call {
    Read(u64, usize),
    Write(u64, usize),
    Flush,
}

#[derive(Default)]
struct Ram {
    bytes: Vec<u8>,
    calls: Vec<Call>,
    /// These blocks cannot be read, and after so many more calls no write and no flush works.
    dead: Vec<u64>,
    good: Option<u32>,
}

#[derive(Clone, Default)]
struct Shared(Rc<RefCell<Ram>>);

impl Shared {
    /// Counts down to the call that fails.
    fn works(&self) -> Result<(), Fail> {
        let good = &mut self.0.borrow_mut().good;
        match good {
            Some(0) => return Err(Fail::Io),
            Some(left) => *left -= 1,
            None => {}
        }
        Ok(())
    }

    fn calls(&self) -> Vec<Call> {
        std::mem::take(&mut self.0.borrow_mut().calls)
    }
}

impl Drive for Shared {
    fn blocks(&self) -> u64 {
        self.0.borrow().bytes.len() as u64 / 4096
    }

    fn read(&mut self, block: u64, bytes: &mut [u8]) -> Result<(), Fail> {
        let count = bytes.len() / 4096;
        assert!((1..=MOST).contains(&count) && bytes.len().is_multiple_of(4096));
        let mut ram = self.0.borrow_mut();
        ram.calls.push(Call::Read(block, count));
        let (from, to) = (block, block + count as u64);
        if ram.dead.iter().any(|dead| (from..to).contains(dead)) {
            bytes.fill(0xEE);
            return Err(Fail::Io);
        }
        bytes.copy_from_slice(&ram.bytes[from as usize * 4096..to as usize * 4096]);
        Ok(())
    }

    fn write(&mut self, block: u64, bytes: &[u8]) -> Result<(), Fail> {
        let count = bytes.len() / 4096;
        assert!((1..=MOST).contains(&count) && bytes.len().is_multiple_of(4096));
        self.works()?;
        let mut ram = self.0.borrow_mut();
        ram.calls.push(Call::Write(block, count));
        ram.bytes[block as usize * 4096..][..bytes.len()].copy_from_slice(bytes);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Fail> {
        self.works()?;
        self.0.borrow_mut().calls.push(Call::Flush);
        Ok(())
    }
}

/// A partition table as the image tool writes it: (type, first sector, last sector) each.
fn table(parts: &[([u8; 16], u64, u64)]) -> Vec<u8> {
    let mut table = vec![0; 34 * 512];
    table[512..520].copy_from_slice(b"EFI PART");
    table[512 + 72..512 + 80].copy_from_slice(&2u64.to_le_bytes());
    table[512 + 80..512 + 84].copy_from_slice(&128u32.to_le_bytes());
    table[512 + 84..512 + 88].copy_from_slice(&128u32.to_le_bytes());
    for (i, (kind, first, last)) in parts.iter().enumerate() {
        let entry = &mut table[1024 + 128 * i..][..128];
        entry[..16].copy_from_slice(kind);
        entry[32..40].copy_from_slice(&first.to_le_bytes());
        entry[40..48].copy_from_slice(&last.to_le_bytes());
    }
    table
}

fn disk_with(table: &[u8]) -> Shared {
    let shared = Shared::default();
    let mut bytes = vec![0; (FIRST + BLOCKS + 50) as usize * 4096];
    bytes[..table.len()].copy_from_slice(table);
    shared.0.borrow_mut().bytes = bytes;
    shared
}

const OTHER: [u8; 16] = [9; 16];

fn good() -> Shared {
    let ours = (PART_TYPE, FIRST * 8, (FIRST + BLOCKS) * 8 - 1);
    disk_with(&table(&[(OTHER, 8, 80), ours]))
}

#[test]
fn finds_partition_2_and_nothing_else() {
    assert_eq!(
        Part::new(good()).ok().map(|part| part.blocks()),
        Some(BLOCKS)
    );
    let ours = (PART_TYPE, 800, 8_799);
    let bad: [&[_]; 6] = [
        &[],
        &[(OTHER, 8, 80)],
        &[ours, ours],
        &[(PART_TYPE, 801, 8_800)],   // not on a block
        &[(PART_TYPE, 800, 799)],     // it ends before it begins
        &[(PART_TYPE, 800, 1 << 40)], // longer than the disk
    ];
    for parts in bad {
        assert_eq!(
            Part::new(disk_with(&table(parts))).err(),
            Some(Fail::BadFormat)
        );
    }
    let mut other_size = table(&[ours]);
    other_size[512 + 84] = 64;
    assert_eq!(
        Part::new(disk_with(&other_size)).err(),
        Some(Fail::BadFormat)
    );
    assert_eq!(Part::new(disk_with(&[])).err(), Some(Fail::BadFormat));
    assert_eq!(Part::new(Shared::default()).err(), Some(Fail::BadFormat));
}

#[test]
fn reads_ahead_more_and_more_and_joins_neighbours() {
    let shared = good();
    let mut part = Part::new(shared.clone()).unwrap();
    shared.calls();
    let mut block = [0; 4096];
    for i in 0..200 {
        part.read(500 + i, &mut block).unwrap();
    }
    let read = |at, count| Call::Read(FIRST + at, count);
    let wanted = [
        read(500, 4),
        read(504, 8),
        read(512, 16),
        read(528, 32),
        read(560, 64),
        read(624, 64),
        read(688, 64),
    ];
    assert_eq!(shared.calls(), wanted);
    // Never behind the end.
    part.read(BLOCKS - 2, &mut block).unwrap();
    assert_eq!(shared.calls(), [read(BLOCKS - 2, 2)]);
    assert_eq!(part.read(BLOCKS, &mut block), Err(Fail::Io));
    assert_eq!(part.write(BLOCKS, &block), Err(Fail::Io));
    assert_eq!(shared.calls(), []);

    for i in 0..70 {
        part.write(10 + i, &[i as u8; 4096]).unwrap();
    }
    part.write(5, &[1; 4096]).unwrap();
    part.flush().unwrap();
    let write = |at, count| Call::Write(FIRST + at, count);
    assert_eq!(
        shared.calls(),
        [write(10, 64), write(74, 6), write(5, 1), Call::Flush]
    );
}

#[test]
fn a_dead_block_does_not_hide_its_neighbours() {
    let shared = good();
    let mut part = Part::new(shared.clone()).unwrap();
    shared.0.borrow_mut().dead = vec![FIRST + 42];
    let mut block = [0; 4096];
    for i in 40..46 {
        let wanted = if i == 42 { Err(Fail::Io) } else { Ok(()) };
        block[0] = 1;
        assert_eq!(part.read(i, &mut block), wanted, "block {i}");
        assert!(wanted.is_err() || block[0] == 0);
    }
}

#[test]
fn after_one_failed_write_nothing_is_written_any_more() {
    // One disk for each call that fails: a joined write, a write that a read pushes out, a flush.
    for fails_at in 0..4 {
        let shared = good();
        let mut part = Part::new(shared.clone()).unwrap();
        shared.0.borrow_mut().good = Some(fails_at);
        let mut results = Vec::new();
        let mut block = [0; 4096];
        for round in 0..3 {
            results.push(part.write(200 + 10 * round, &[1; 4096]));
            results.push(part.write(300 + 10 * round, &[1; 4096]));
            results.push(part.read(700 + 10 * round, &mut block).and(part.flush()));
        }
        // The disk works again. Nobody may believe it.
        shared.0.borrow_mut().good = None;
        shared.calls();
        results.push(part.write(1, &block));
        results.push(part.flush());
        let first = results.iter().position(|done| done.is_err()).unwrap();
        assert!(
            results[first..].iter().all(|done| *done == Err(Fail::Io)),
            "{results:?}"
        );
        assert!(shared.calls().is_empty());
    }
}

#[test]
fn whatever_the_order_a_read_sees_the_last_write() {
    let mut seed = 1u64;
    let mut random = |most: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % most
    };
    let shared = good();
    let mut part = Part::new(shared.clone()).unwrap();
    let mut wanted = vec![0u8; BLOCKS as usize];
    let mut at = 0;
    for round in 0..60_000u32 {
        // Mostly the next block, now and then a jump nearby or anywhere.
        at = match random(12) {
            0 => random(BLOCKS),
            1 => (at + random(9)).saturating_sub(4).min(BLOCKS - 1),
            _ => (at + 1) % BLOCKS,
        };
        match random(5) {
            0 => {
                let byte = round as u8;
                part.write(at, &[byte; 4096]).unwrap();
                wanted[at as usize] = byte;
            }
            1 if random(20) == 0 => {
                part.flush().unwrap();
                let ram = shared.0.borrow();
                let there = |i: usize| ram.bytes[(FIRST as usize + i) * 4096];
                assert!(
                    (0..BLOCKS as usize).all(|i| there(i) == wanted[i]),
                    "round {round}"
                );
            }
            _ => {
                let mut block = [0; 4096];
                part.read(at, &mut block).unwrap();
                assert_eq!(block, [wanted[at as usize]; 4096], "round {round}");
            }
        }
    }
}
