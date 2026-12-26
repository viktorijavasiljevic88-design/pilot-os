//! Bytes from a disk can be anything, and their sums can still be right,
//! because everybody can compute a sum. Whatever they are, there may be no
//! panic, no endless loop and no wild memory request.
//!
//! Each round takes a good disk, changes some numbers in it, makes all sums
//! right again, and then uses it. A wrong answer is no fault here, only a
//! crash is. An ordinary run is short. For a long one:
//! `cargo test --release -p histfmt --test strange`, with PILOT_SEED for others.

mod common;
#[path = "../../abi/tests/dice/mod.rs"]
mod dice;

use abi::rec;
use common::*;
use dice::Dice;
use histfmt::{Fail, History};
use sha2::{Digest, Sha256};
use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::HashSet;

/// Nothing here needs a piece of memory of this size: the disk has 8 MB.
const WILD: usize = 16 << 20;

struct Careful;

unsafe impl GlobalAlloc for Careful {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() >= WILD {
            std::process::abort();
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static CAREFUL: Careful = Careful;

const REC_BLOCKS: u64 = 60;
const PAGE_START: u64 = 1 + REC_BLOCKS;
const PAGE_BLOCKS: u64 = 1_900;
const SIZES: [u32; 2] = [20, 150];

fn sum(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn number(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

/// A good disk with a few moments in both worlds.
fn good_disk(dice: &mut Dice) -> Shared {
    let shared = Shared::new(PAGE_START + PAGE_BLOCKS);
    image(&shared, REC_BLOCKS, &SIZES, 15);
    let (mut history, mut memory) = start(&shared, &SIZES);
    let boot = histfmt::Put::new().u64(5).raw(&[0; 32]).u8(0).done();
    history.log(3, 255, &[(rec::BOOT, boot)]).unwrap();
    for step in 1..=6 {
        let w = dice.below(2) as usize;
        for _ in 0..4 {
            memory[w].fill(dice.below(SIZES[w] as u64) as usize, dice.next() as u8);
        }
        let dirty = memory[w].take();
        let with = [(rec::STEP, dice.bytes(30))];
        history
            .save(
                4, w as u8, 1, step, &[1; 672], &dirty, &memory[w], &with, b"",
            )
            .unwrap();
    }
    history
        .back(5, 0, 0, rec::KEPT_NOTHING, 2, b"", &mut memory[0])
        .unwrap();
    history
        .log(6, 0, &[(rec::READ, dice.bytes(9_000)), (rec::GO, vec![])])
        .unwrap();
    shared
}

/// The heads of all records: which record block, and where in it. Only of
/// records that begin in the first block of a group.
fn heads(shared: &Shared) -> Vec<(u64, usize, usize)> {
    let mut heads = Vec::new();
    for n in 0..REC_BLOCKS {
        let block = shared.get().get(1 + n);
        let mut at = 56;
        while block[..8] == *b"PILOTREC" && block[16] & 1 != 0 && at + 24 <= 4064 {
            let len = u32::from_le_bytes(block[at + 4..at + 8].try_into().unwrap()) as usize;
            if number(&block, at + 8) == 0 {
                break;
            }
            heads.push((1 + n, at, len.min(4064 - at - 24)));
            at += 24 + len;
        }
    }
    heads
}

/// Makes the sums in a tree right, from the pages up. Gives the sum of this block.
fn fix_tree(shared: &Shared, block: u64, level: u8, done: &mut HashSet<(u64, u8)>) -> [u8; 32] {
    if level > 0
        && (PAGE_START..PAGE_START + PAGE_BLOCKS).contains(&block)
        && done.insert((block, level))
    {
        for i in 0..128 {
            let child = number(&shared.get().get(block), i * 32);
            if child != 0 {
                let right = fix_tree(shared, child, level - 1, done);
                shared.get().change(block, |bytes| {
                    bytes[i * 32 + 8..i * 32 + 32].copy_from_slice(&right[..24])
                });
            }
        }
    }
    sum(&shared.get().get(block))
}

fn fix_all(shared: &Shared) {
    let mut done = HashSet::new();
    for (block, at, len) in heads(shared) {
        let bytes = shared.get().get(block);
        if bytes[at] as u16 == rec::MOMENT && len >= 46 {
            let root = fix_tree(shared, number(&bytes, at + 24 + 14), 3, &mut done);
            shared.get().change(block, |bytes| {
                bytes[at + 24 + 22..at + 24 + 46].copy_from_slice(&root[..24])
            });
        }
    }
    let mut prev: Option<[u8; 32]> = None;
    for n in 0..PAGE_START {
        shared.get().change(n, |bytes| {
            if let Some(prev) = prev
                && bytes[..8] == *b"PILOTREC"
            {
                bytes[24..56].copy_from_slice(&prev);
            }
            let seal = sum(&bytes[..4064]);
            bytes[4064..].copy_from_slice(&seal);
            prev = Some(seal);
        });
    }
}

/// Changes one number somewhere.
fn change(shared: &Shared, dice: &mut Dice) {
    let near = [
        1,
        2,
        60,
        61,
        1_900,
        1_961,
        4_096,
        4_008,
        128,
        16_384,
        2_097_152,
        PAGE_START + dice.below(300),
    ];
    let value = dice.edge(&near).to_le_bytes();
    let place = |block: u64, at: usize, len: usize| {
        shared.get().change(block, |bytes| {
            bytes[at..at + len].copy_from_slice(&value[..len])
        });
    };
    let heads = heads(shared);
    match dice.below(10) {
        0 => {
            // A field of the superblock.
            let (at, len) = dice.pick(&[
                (8, 4),
                (12, 4),
                (16, 8),
                (24, 8),
                (32, 8),
                (40, 8),
                (48, 8),
                (56, 8),
            ]);
            place(0, at, len);
        }
        1 => {
            // The head of a record block: n, flags, used, who.
            let (at, len) = dice.pick(&[(8, 8), (16, 1), (16, 2), (18, 2), (20, 1), (21, 1)]);
            place(1 + dice.below(25), at, len);
        }
        2 if !heads.is_empty() => {
            // The head of a record: kind, len, no, time.
            let (block, at, _) = dice.pick(&heads);
            let (more, len) = dice.pick(&[(0, 1), (0, 2), (2, 2), (4, 2), (4, 4), (8, 8), (16, 8)]);
            place(block, at + more, len);
        }
        3..6 if !heads.is_empty() => {
            // A number in a body.
            let (block, at, len) = dice.pick(&heads);
            if len > 8 {
                let size = dice.pick(&[1, 2, 4, 8]);
                place(
                    block,
                    at + 24 + dice.below(len.min(60) as u64 - 8) as usize,
                    size,
                );
            }
        }
        6..9 => {
            // An entry of a node: another block, or another sum.
            let heads: Vec<u64> = shared
                .get()
                .bytes
                .keys()
                .copied()
                .filter(|n| *n >= PAGE_START)
                .collect();
            let block = dice.pick(&heads);
            place(block, 32 * dice.below(128) as usize, dice.pick(&[1, 8]));
        }
        _ => {
            let blocks: Vec<u64> = shared.get().bytes.keys().copied().collect();
            place(dice.pick(&blocks), dice.below(4089) as usize, 8);
        }
    }
}

/// Does everything that history could do with this disk. Says how far it came.
fn use_it(shared: &Shared, dice: &mut Dice) -> usize {
    let Ok((mut history, opened)) = History::open(shared.clone()) else {
        return 0;
    };
    opened.older(dice.next());
    let mut came = 1;
    for (world, pages) in (0u8..).zip([20, 150, 7]) {
        let mut memory = Memory::new(pages);
        if history.load(7, world, &mut memory).is_err() {
            continue;
        }
        came += 1;
        for round in 0..3 {
            let moments = history.moments(world);
            let to = dice.pick(&moments).moment;
            let answer = history.back(8, world, to, 0, 1 + round, b"", &mut memory);
            if answer == Err(Fail::Io) {
                break;
            }
            (0..6).for_each(|_| memory.fill(dice.below(pages as u64) as usize, dice.next() as u8));
            let dirty = memory.take();
            let _ = history.save(9, world, 2, 0, b"", &dirty, &memory, &[], b"");
            let _ = history.thin(9, world);
        }
    }
    let _ = history.log(10, 255, &[(rec::GO, vec![])]);
    let _ = history.replay(dice.next() % 20, &mut |record| record.no % 11 != 10);
    history.code();
    history.full();
    came
}

#[test]
fn strange_disks_do_no_harm() {
    let mut dice = Dice::new("strange", 9);
    let good = good_disk(&mut dice);
    fix_all(&good);
    assert_eq!(
        use_it(&good.copy(), &mut dice),
        3,
        "the disk was good before"
    );
    let rounds = if cfg!(debug_assertions) { 100 } else { 20_000 };
    let mut came = [0; 4];
    for _ in 0..rounds {
        let shared = good.copy();
        for _ in 0..1 + dice.below(3) {
            change(&shared, &mut dice);
        }
        fix_all(&shared);
        if dice.one_in(3) {
            // And some blocks whose sums are wrong.
            let blocks: Vec<u64> = shared
                .get()
                .bytes
                .keys()
                .copied()
                .filter(|n| *n >= PAGE_START)
                .collect();
            for _ in 0..1 << dice.below(8) {
                shared
                    .get()
                    .change(dice.pick(&blocks), |bytes| bytes[4000] ^= 1);
            }
        }
        came[use_it(&shared, &mut dice)] += 1;
        let calls = shared.calls().len();
        assert!(
            calls < 100_000,
            "{calls} blocks read and written for one disk"
        );
    }
    println!("refused, no world, one world, both worlds: {came:?}");
    // The changes must reach the code behind the sums.
    assert!(came[0] > rounds / 10 && came[3] > rounds / 10, "{came:?}");
}
