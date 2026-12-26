//! The bytes on the disk against sections 9.1 and 9.2, put together here by
//! hand. Another program reads the same disk (`tools/check.py`).

mod common;

use abi::rec;
use common::*;
use histfmt::{History, Pages, Put};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

fn sum(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// The first 4,064 bytes of a block and the sum behind them.
fn sealed(mut bytes: Vec<u8>) -> Vec<u8> {
    bytes.resize(4064, 0);
    let seal = sum(&bytes);
    bytes.extend(seal);
    bytes
}

#[test]
fn superblock() {
    let shared = Shared::new(500);
    let history = History::format(shared.clone(), [7; 16], [8; 32], 99).unwrap();
    let mut want = b"PILOTDSK".to_vec();
    want.extend([1u32, 4096].iter().flat_map(|v| v.to_le_bytes()));
    // blocks, rec_start, rec_blocks, page_start, page_blocks
    want.extend(
        [500u64, 1, 99, 100, 400]
            .iter()
            .flat_map(|v| v.to_le_bytes()),
    );
    want.extend([7; 16]);
    want.extend([8; 32]);
    let want = sealed(want);
    assert_eq!(shared.get().get(0)[..], want);
    assert_eq!(shared.calls(), [Call::Write(0), Call::Flush]);
    // Before the first record the code comes from the superblock.
    assert_eq!(history.code().no, 0);
    assert_eq!(history.code().start, want[4064..4072]);
}

#[test]
fn a_group_of_two_blocks() {
    let shared = Shared::new(500);
    let mut history = History::format(shared.clone(), [7; 16], [8; 32], 99).unwrap();
    // READ with 3,990 bytes, then GO: 24 + 3,990 + 24 bytes, 30 more than one block holds.
    let long: Vec<u8> = (0..3990).map(|i| i as u8).collect();
    let recs = [(rec::READ, long.clone()), (rec::GO, vec![])];
    let code = history.log(0x1122, 1, &recs).unwrap();

    let mut data = Vec::new();
    for (kind, no, body) in [(10u16, 1u64, &long[..]), (16, 2, &[][..])] {
        data.extend(kind.to_le_bytes());
        data.extend([0; 2]);
        data.extend((body.len() as u32).to_le_bytes());
        data.extend(no.to_le_bytes());
        data.extend(0x1122u64.to_le_bytes());
        data.extend(body);
    }
    let block = |n: u64, flags: u16, part: &[u8], prev: &[u8]| {
        let mut want = b"PILOTREC".to_vec();
        want.extend(n.to_le_bytes());
        want.extend(flags.to_le_bytes());
        want.extend((part.len() as u16).to_le_bytes());
        want.extend([1, 0, 0, 0]); // who, zero
        want.extend(prev);
        want.extend(part);
        sealed(want)
    };
    let first = block(0, 1, &data[..4008], &shared.get().get(0)[4064..]);
    let second = block(1, 2, &data[4008..], &first[4064..]);
    assert_eq!(shared.get().get(1)[..], first);
    assert_eq!(shared.get().get(2)[..], second);
    assert_eq!((code.no, &code.start[..]), (2, &second[4064..4072]));
    assert!(history.code() == code);

    // And back again.
    let mut seen = Vec::new();
    let mut keep = |rec: &histfmt::Rec| {
        seen.push((rec.no, rec.time, rec.kind, rec.body.clone()));
        true
    };
    history.replay(0, &mut keep).unwrap();
    assert_eq!(seen, [(1, 0x1122, 10, long), (2, 0x1122, 16, vec![])]);
}

/// World memory of which only a few pages are not zero.
struct Sparse(u32, HashMap<u32, Block>);

impl Pages for Sparse {
    fn count(&self) -> u32 {
        self.0
    }
    fn read(&self, page: u32, to: &mut Block) {
        *to = self.1.get(&page).copied().unwrap_or([0; 4096]);
    }
    fn write(&mut self, page: u32, from: &Block) {
        self.1.insert(page, *from);
    }
}

#[test]
fn a_tree_and_its_records() {
    // Page 40,000 = 2 * 16,384 + 56 * 128 + 64.
    const PAGES: u32 = 50_000;
    let page = 40_000;
    assert_eq!((page >> 14, page >> 7 & 127, page & 127), (2, 56, 64));

    let shared = Shared::new(1 + RECORD + 6 * PAGES as u64);
    let mut history = History::format(shared.clone(), [7; 16], [8; 32], RECORD).unwrap();
    history.log(5, 255, &first_records(&[PAGES])).unwrap();
    let mut memory = Sparse(PAGES, HashMap::from([(page, [9; 4096])]));
    let mut dirty = vec![0u64; PAGES.div_ceil(64) as usize];
    dirty[page as usize / 64] |= 1 << (page % 64);
    dirty[3] |= 1; // written, but still zero
    let step = (rec::STEP, vec![1, 2, 3]);
    let saved = history
        .save(6, 0, 1, 77, b"REGS", &dirty, &memory, &[step], b"note")
        .unwrap();
    assert_eq!((saved.moment, saved.pages), (0, 1));

    // Down the tree by hand, as 9.1 draws it.
    let entry = |block: &Block, i: u32| {
        let at = &block[i as usize * 32..][..32];
        (
            u64::from_le_bytes(at[..8].try_into().unwrap()),
            at[8..].to_vec(),
        )
    };
    let mut bodies = Vec::new();
    let mut keep = |rec: &histfmt::Rec| {
        bodies.push((rec.kind, rec.body.clone()));
        true
    };
    history.replay(3, &mut keep).unwrap();
    let body = &bodies[0].1;
    let mut root = [0; 4096];
    root[..32].copy_from_slice(&body[14..46]);
    let mut link = entry(&root, 0);
    for i in [page >> 14, page >> 7 & 127, page & 127] {
        let node = shared.get().get(link.0);
        assert_eq!(sum(&node)[..24], link.1);
        assert_eq!(
            (0..128)
                .filter(|n| entry(&node, *n).0 != 0)
                .collect::<Vec<_>>(),
            [i]
        );
        link = entry(&node, i);
    }
    assert_eq!(shared.get().get(link.0), [9; 4096]);
    assert_eq!(sum(&[9; 4096])[..24], link.1);

    // MOMENT: world, moment, parent, why, step, root, pages_written, regs, note. Then STEP.
    let mut want = vec![0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 77, 0, 0, 0];
    want.extend(&root[..32]);
    want.extend([1, 0, 0, 0, 4, 0, 0, 0]);
    want.extend(b"REGS");
    want.extend([4, 0, 0, 0]);
    want.extend(b"note");
    assert_eq!(bodies, [(4, want), (7, vec![1, 2, 3])]);

    // Page 0 is written, saved by the timer, and then the world goes back.
    memory.write(0, &[3; 4096]);
    let saved = history.save(7, 0, 2, 5, b"", &[1], &memory, &[], b"");
    assert_eq!(saved.map(|saved| (saved.moment, saved.pages)), Ok((1, 1)));
    let regs = history.back(8, 0, 0, 1, 2, b"why", &mut memory);
    assert_eq!(regs, Ok(b"REGS".to_vec()));
    let mut last = Vec::new();
    let mut keep = |rec: &histfmt::Rec| {
        last.push((rec.no, rec.kind, rec.body.clone()));
        true
    };
    history.replay(5, &mut keep).unwrap();
    // The timer's moment: its step is 0, whatever the caller says (9.2).
    let start = [0, 1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0];
    assert_eq!((last[0].0, last[0].1, &last[0].2[..14]), (5, 4, &start[..]));
    // BACK: world, to, kept_as, by, note.
    let back = Put::new().u8(0).u32(0).u32(1).u8(2).str(b"why").done();
    assert_eq!(
        back,
        [&[0, 0, 0, 0, 0, 1, 0, 0, 0, 2, 3, 0, 0, 0][..], b"why"].concat()
    );
    assert_eq!(last[1], (6, 6, back));

    // Page 0 was zero in moment 0. Now it holds the epoch, which is the
    // number of the BACK record, and the moment (9.4, step 3).
    let mut zero = [0; 4096];
    zero[16..24].copy_from_slice(&6u64.to_le_bytes());
    zero[24..28].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(memory.1[&0], zero);
    assert_eq!(memory.1[&page], [9; 4096]);
}

#[test]
fn thin_names_the_dropped_moments() {
    let shared = Shared::new(1 + RECORD + 40);
    let mut memory = image(&shared, RECORD, &[4], 3).remove(0);
    let (mut history, _) = start(&shared, &[4]);
    // Each save writes all 4 pages: with 3 nodes 7 blocks of 40.
    for i in 0..5 {
        (0..4).for_each(|page| memory.fill(page, 10 * i + page as u8 + 5));
        let dirty = memory.take();
        history
            .save(9, 0, 2, 0, b"", &dirty, &memory, &[], b"")
            .unwrap();
    }
    let mut thin = Vec::new();
    let mut keep = |rec: &histfmt::Rec| {
        if rec.kind == rec::THIN {
            thin.push(rec.body.clone());
        }
        true
    };
    history.replay(1, &mut keep).unwrap();
    // World 0, a list of one u32: moment 1. Moments 0 and 2 to 5 have 35 blocks.
    assert_eq!(thin, [[0, 1, 0, 1, 0, 0, 0]]);
    let there: Vec<u32> = history.moments(0).iter().map(|m| m.moment).collect();
    assert_eq!(there, [0, 2, 3, 4, 5]);
}
