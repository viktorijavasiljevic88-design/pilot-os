//! `may_map`, `may_run` and `may_write`: every rule, every edge value, and
//! random values.

#[path = "../../abi/tests/dice/mod.rs"]
mod dice;

use abi::{DISK_MAGIC, MapEntry, SuperBlock, USER_TOP};
use checks::{may_map, may_run, may_write};
use dice::Dice;

// ---- may_map ----

const PAGES: u32 = 16_384; // a world of 64 MB

fn entry(vaddr: u64, wpage: u32, rights: u32) -> MapEntry {
    MapEntry {
        vaddr,
        wpage,
        rights,
    }
}

#[test]
fn map_takes_every_page_of_the_world() {
    assert!(may_map(PAGES, &entry(0x1000, 0, 0)));
    assert!(may_map(PAGES, &entry(0x1000, 1, 0)));
    assert!(may_map(PAGES, &entry(0x1000, PAGES - 1, 0)));
    assert!(may_map(1, &entry(0, 0, 0)));
    assert!(may_map(u32::MAX, &entry(0, u32::MAX - 1, 0)));
}

#[test]
fn map_refuses_pages_outside_the_world() {
    // The three page numbers that test T04 tries, and their neighbours.
    assert!(!may_map(PAGES, &entry(0x1000, PAGES, 0)));
    assert!(!may_map(PAGES, &entry(0x1000, PAGES + 1, 0)));
    assert!(!may_map(PAGES, &entry(0x1000, u32::MAX, 0)));
    assert!(!may_map(PAGES, &entry(0x1000, u32::MAX - 1, 0)));
    assert!(!may_map(u32::MAX, &entry(0, u32::MAX, 0)));
    // A world without pages has no page 0.
    assert!(!may_map(0, &entry(0x1000, 0, 0)));
}

#[test]
fn map_takes_addresses_below_user_top_only() {
    assert!(
        may_map(PAGES, &entry(0, 0, 0)),
        "address 0 is free for a Linux program (5.4)"
    );
    assert!(
        may_map(PAGES, &entry(USER_TOP - 4096, 0, 0)),
        "the last page below USER_TOP"
    );
    assert!(!may_map(PAGES, &entry(USER_TOP, 0, 0)));
    assert!(!may_map(PAGES, &entry(USER_TOP + 4096, 0, 0)));
    assert!(
        !may_map(PAGES, &entry(0x8000_0000_0000, 0, 0)),
        "first address that no processor accepts"
    );
    assert!(
        !may_map(PAGES, &entry(0xFFFF_8000_0000_0000, 0, 0)),
        "the kernel's direct map"
    );
    assert!(
        !may_map(PAGES, &entry(0xFFFF_FFFF_8000_0000, 0, 0)),
        "the kernel itself"
    );
    assert!(
        !may_map(PAGES, &entry(0xFFFF_FFFF_FFFF_F000, 0, 0)),
        "the last page of all"
    );
    assert!(!may_map(PAGES, &entry(u64::MAX, 0, 0)));
}

#[test]
fn map_refuses_addresses_inside_a_page() {
    for inside in [1, 2, 8, 0x800, 0xFFF] {
        assert!(!may_map(PAGES, &entry(0x1000 + inside, 0, 0)));
        assert!(!may_map(PAGES, &entry(inside, 0, 0)));
    }
    assert!(!may_map(PAGES, &entry(USER_TOP - 1, 0, 0)));
    assert!(!may_map(PAGES, &entry(USER_TOP - 4095, 0, 0)));
}

#[test]
fn map_knows_exactly_two_rights() {
    // Reading always; 1 adds write, 2 adds run; both at once is allowed in a world.
    for rights in 0..=3 {
        assert!(may_map(PAGES, &entry(0x1000, 0, rights)));
    }
    for bit in 2..32 {
        assert!(!may_map(PAGES, &entry(0x1000, 0, 1 << bit)));
        assert!(!may_map(PAGES, &entry(0x1000, 0, 3 | 1 << bit)));
    }
    assert!(!may_map(PAGES, &entry(0x1000, 0, u32::MAX)));
}

#[test]
fn map_random_entries() {
    let mut dice = Dice::new("map_random_entries", 0x4D41_5001);
    let (mut yes, mut no) = (0, 0);
    for _ in 0..500_000 {
        let pages = dice.edge(&[PAGES as u64]) as u32;
        let aligned = dice.one_in(2);
        let vaddr = dice.edge(&[USER_TOP, 0x8000_0000_0000]) & if aligned { !0xFFF } else { !0 };
        let e = entry(
            vaddr,
            dice.edge(&[pages as u64, PAGES as u64]) as u32,
            if dice.one_in(2) {
                dice.below(4) as u32
            } else {
                dice.next() as u32
            },
        );
        // The same rule, written with other words: the whole page must lie
        // in 0 .. USER_TOP, and the page must be one of the world's.
        let last_byte = e.vaddr as u128 + 4095;
        let fits = e.vaddr.trailing_zeros() >= 12
            && last_byte < USER_TOP as u128
            && (e.wpage as u64) < pages as u64
            && e.rights < 4;
        assert_eq!(
            may_map(pages, &e),
            fits,
            "pages {pages}, vaddr {:#x}, wpage {}, rights {:#x}",
            e.vaddr,
            e.wpage,
            e.rights
        );
        if fits { yes += 1 } else { no += 1 }
    }
    assert!(
        yes > 5_000 && no > 5_000,
        "the random entries are one-sided: {yes} allowed, {no} refused"
    );
}

// ---- may_run ----

#[test]
fn run_needs_gate_and_running_and_lease() {
    assert!(may_run(true, true, 5, 10));
    assert!(!may_run(false, true, 5, 10), "the gate is closed");
    assert!(!may_run(true, false, 5, 10), "the world is not Running");
    assert!(!may_run(true, true, 10, 5), "the lease is over");
    assert!(!may_run(false, false, 10, 5));
}

#[test]
fn run_stops_when_the_gate_is_closed() {
    // Every other reason to run is there; only the gate differs.
    assert!(may_run(true, true, 0, u64::MAX));
    assert!(!may_run(false, true, 0, u64::MAX));
    assert!(!may_run(false, true, 0, 1));
}

#[test]
fn run_stops_when_the_lease_ends() {
    // `now < lease`: the moment the lease ends is already too late.
    assert!(may_run(true, true, 99, 100));
    assert!(!may_run(true, true, 100, 100));
    assert!(!may_run(true, true, 101, 100));
    assert!(!may_run(true, true, 0, 0), "a world that never got a lease");
    assert!(!may_run(true, true, u64::MAX, u64::MAX));
    assert!(may_run(true, true, u64::MAX - 1, u64::MAX));
    assert!(may_run(true, true, 0, 1));
    assert!(!may_run(true, true, u64::MAX, 0));
}

#[test]
fn run_random_values() {
    let mut dice = Dice::new("run_random_values", 0x5255_4E01);
    for _ in 0..200_000 {
        let lease = dice.edge(&[30_000_000_000]);
        let now = dice.edge(&[lease]);
        let (gate, running) = (dice.one_in(2), dice.one_in(2));
        let expected = !(!gate || !running || now >= lease);
        assert_eq!(
            may_run(gate, running, now, lease),
            expected,
            "gate {gate}, running {running}, now {now}, lease {lease}"
        );
    }
}

// ---- may_write ----

/// A disk of 1,000 blocks: block 0, the record in 1 to 100, the pages in 101 to 999.
fn disk() -> SuperBlock {
    SuperBlock {
        magic: DISK_MAGIC,
        version: 1,
        block: 4096,
        blocks: 1000,
        rec_start: 1,
        rec_blocks: 100,
        page_start: 101,
        page_blocks: 899,
        machine: [0; 16],
        salt: [0; 32],
        zero: [0; 3960],
        sum: [0; 32],
    }
}

#[test]
fn write_never_touches_the_superblock() {
    let sb = disk();
    for in_use in [false, true] {
        for is_record in [false, true] {
            assert!(!may_write(&sb, 0, in_use, is_record, 0));
        }
    }
    // Not even when a damaged superblock says that an area starts at block 0.
    let odd = SuperBlock {
        rec_start: 0,
        page_start: 0,
        ..disk()
    };
    assert!(!may_write(&odd, 0, false, true, 0));
    assert!(!may_write(&odd, 0, false, false, 0));
}

#[test]
fn write_of_a_record_only_at_or_after_the_end_of_the_record() {
    let sb = disk();
    // The record holds blocks 0 to 9, so its block number 10 is disk block 11.
    assert!(
        may_write(&sb, 10, false, true, 11),
        "the next block of the record"
    );
    assert!(
        may_write(&sb, 10, false, true, 12),
        "a later block of the same group"
    );
    assert!(
        may_write(&sb, 10, false, true, 100),
        "the last block of the record area"
    );
    assert!(
        !may_write(&sb, 10, false, true, 10),
        "the last block of the record: never again"
    );
    assert!(
        !may_write(&sb, 10, false, true, 1),
        "the first block of the record"
    );
    assert!(
        !may_write(&sb, 10, false, true, 101),
        "behind the record area"
    );
    assert!(
        !may_write(&sb, 10, false, true, 500),
        "a record block in the page area"
    );
    // An empty record: every block of its area may be written.
    assert!(may_write(&sb, 0, false, true, 1));
    // A full record: nothing more.
    assert!(!may_write(&sb, 100, false, true, 100));
    assert!(!may_write(&sb, 100, false, true, 101));
    assert!(!may_write(&sb, u64::MAX, false, true, 50));
    // For a record block it does not matter what the caller says about pages.
    assert!(may_write(&sb, 10, true, true, 11));
}

#[test]
fn write_of_a_page_only_into_a_free_block_of_the_page_area() {
    let sb = disk();
    assert!(
        may_write(&sb, 10, false, false, 101),
        "the first block of the page area"
    );
    assert!(
        may_write(&sb, 10, false, false, 999),
        "the last block of the disk"
    );
    assert!(
        !may_write(&sb, 10, true, false, 101),
        "a block that a kept moment uses"
    );
    assert!(!may_write(&sb, 10, true, false, 999));
    assert!(
        !may_write(&sb, 10, false, false, 100),
        "a page in the record area"
    );
    assert!(
        !may_write(&sb, 10, false, false, 11),
        "a page at the end of the record"
    );
    assert!(!may_write(&sb, 10, false, false, 1));
}

#[test]
fn write_never_goes_past_the_disk() {
    let sb = disk();
    for is_record in [false, true] {
        assert!(!may_write(&sb, 0, false, is_record, 1000));
        assert!(!may_write(&sb, 0, false, is_record, 1001));
        assert!(!may_write(&sb, 0, false, is_record, u64::MAX));
    }
    // Areas that reach beyond the disk, or wrap round the end of the numbers.
    let long = SuperBlock {
        page_blocks: u64::MAX,
        rec_blocks: u64::MAX,
        ..disk()
    };
    assert!(!may_write(&long, 0, false, false, 1000));
    assert!(!may_write(&long, 0, false, true, 1000));
    assert!(!may_write(&long, 0, false, false, u64::MAX));
    let high = SuperBlock {
        blocks: u64::MAX,
        page_start: u64::MAX - 5,
        page_blocks: 100,
        ..disk()
    };
    assert!(may_write(&high, 0, false, false, u64::MAX - 1));
    assert!(
        !may_write(&high, 0, false, false, 50),
        "the sum page_start + page_blocks wraps round to 94"
    );
    assert!(
        !may_write(&high, 0, false, false, u64::MAX),
        "block == blocks is past the disk"
    );
}

#[test]
fn write_random_blocks() {
    let mut dice = Dice::new("write_random_blocks", 0x5752_4901);
    let (mut yes, mut no) = (0, 0);
    for _ in 0..500_000 {
        let rec_start = 1 + dice.below(4);
        let rec_blocks = 1 + dice.below(200);
        let page_start = rec_start + rec_blocks + dice.below(3);
        let page_blocks = 1 + dice.below(2000);
        let blocks = page_start + page_blocks - dice.below(3);
        let sb = SuperBlock {
            blocks,
            rec_start,
            rec_blocks,
            page_start,
            page_blocks,
            ..disk()
        };
        let next = dice.edge(&[rec_blocks, 0]);
        let block = dice.edge(&[
            0,
            rec_start,
            rec_start + next.min(rec_blocks),
            rec_start + rec_blocks,
            page_start,
            page_start + page_blocks,
            blocks,
        ]);
        let (in_use, is_record) = (dice.one_in(2), dice.one_in(2));
        // The same rule, written with the lists of blocks.
        let expected = block != 0
            && block < blocks
            && if is_record {
                (rec_start as u128 + next as u128..rec_start as u128 + rec_blocks as u128)
                    .contains(&(block as u128))
            } else {
                (page_start..page_start + page_blocks).contains(&block) && !in_use
            };
        assert_eq!(
            may_write(&sb, next, in_use, is_record, block),
            expected,
            "rec {rec_start}+{rec_blocks}, pages {page_start}+{page_blocks}, blocks {blocks}, next {next}, in_use {in_use}, is_record {is_record}, block {block}"
        );
        if expected { yes += 1 } else { no += 1 }
    }
    assert!(
        yes > 5_000 && no > 5_000,
        "the random blocks are one-sided: {yes} allowed, {no} refused"
    );
}
