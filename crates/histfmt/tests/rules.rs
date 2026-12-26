//! The rules of 9.3 to 9.6, one after another. floorsim checks the same
//! rules on random days with power cuts. Here each has its own small story.

mod common;

use abi::rec;
use common::*;
use histfmt::{Fail, History, room_needed};

const KEEP: u32 = rec::KEPT_NOTHING;
const OWNER: u8 = rec::BY_OWNER;

fn writes(calls: &[Call]) -> usize {
    calls
        .iter()
        .filter(|call| matches!(call, Call::Write(_)))
        .count()
}

#[test]
fn a_small_step_writes_a_handful_of_blocks_and_reads_nothing() {
    // 64 MB, of which 2,000 pages are not zero.
    let shared = Shared::new(1 + RECORD + 200_000);
    image(&shared, RECORD, &[16_384], 2_000);
    let (mut history, mut memory) = start(&shared, &[16_384]);
    history
        .save(3, 0, 2, 0, b"", &[1], &memory[0], &[], b"")
        .unwrap();
    shared.calls();

    for page in [5, 6, 1_500] {
        memory[0].fill(page, 77);
    }
    memory[0].fill(7, 7); // written with the bytes that are there already
    let dirty = memory[0].take();
    let step = (rec::STEP, vec![0; 100]);
    let saved = history
        .save(3, 0, 1, 1, &[0; 672], &dirty, &memory[0], &[step], b"")
        .unwrap();
    assert_eq!(saved.pages, 3);

    // 3 pages, 2 leaves, 1 middle node, 1 root, FLUSH, 1 record block, FLUSH.
    let calls = shared.calls();
    let (pages, record) = (&calls[..7], &calls[7..]);
    let Call::Write(first) = pages[0] else {
        panic!("{calls:?}");
    };
    let side_by_side: Vec<Call> = (first..first + 7).map(Call::Write).collect();
    assert_eq!(pages, side_by_side);
    // FORMAT and WORLD, moment 0, BACK, the first save: 4 blocks. This is the next one.
    assert_eq!(record, [Call::Flush, Call::Write(1 + 4), Call::Flush]);
}

#[test]
fn a_moment_without_a_new_page_is_one_record_block() {
    let shared = Shared::new(1 + RECORD + 1_000);
    image(&shared, RECORD, &[100], 50);
    let (mut history, memory) = start(&shared, &[100]);
    history
        .save(3, 0, 1, 1, b"", &[], &memory[0], &[], b"")
        .unwrap();
    shared.calls();
    let saved = history
        .save(3, 0, 1, 2, b"new", &[!0, !0], &memory[0], &[], b"")
        .unwrap();
    let calls = shared.calls();
    assert_eq!((saved.pages, writes(&calls)), (0, 1));
    assert_eq!(calls.iter().filter(|call| **call == Call::Flush).count(), 2);
}

/// T24, part (a), in small.
#[test]
fn a_world_that_rewrites_all_of_itself_never_runs_out_of_room() {
    let sizes = [256, 256];
    let least = room_needed(&sizes).unwrap();
    let shared = Shared::new(1 + RECORD + least);
    image(&shared, RECORD, &sizes, 255);
    let (mut history, mut memory) = start(&shared, &sizes);
    // World 0 gets 30 moments of its own.
    for step in 1..=30 {
        memory[0].fill(9, step as u8);
        let dirty = memory[0].take();
        history
            .save(4, 0, 1, step, b"", &dirty, &memory[0], &[], b"")
            .unwrap();
    }
    for step in 1..=40 {
        (0..256).for_each(|page| memory[1].fill(page, (step as u8) ^ (page as u8 | 128)));
        let dirty = memory[1].take();
        let saved = history.save(4, 1, 1, step, &[step as u8], &dirty, &memory[1], &[], b"");
        assert_eq!(saved.map(|saved| saved.moment), Ok(step));
    }
    // One step back, then to the first moment.
    let now = memory[1].clone();
    assert_eq!(
        history.back(5, 1, 39, KEEP, 1, b"", &mut memory[1]),
        Ok(vec![39])
    );
    assert_eq!(memory[1].pages[10], [39 ^ (10 | 128); 4096]);
    assert_eq!(
        history.back(5, 1, 40, KEEP, 1, b"", &mut memory[1]),
        Ok(vec![40])
    );
    assert!(memory[1].world() == now.world());
    assert_eq!(
        history.back(5, 1, 0, KEEP, 1, b"", &mut memory[1]),
        Ok(b"regs".to_vec())
    );
    assert_eq!(memory[1].pages[10], [11; 4096]);
    // The other world has lost nothing.
    assert_eq!(history.moments(0).len(), 31);
}

#[test]
fn moments_of_the_timer_go_first_and_the_target_of_a_put_back_stays() {
    // 100 pages and 3 nodes, and room for five whole worlds and a half.
    let shared = Shared::new(1 + RECORD + 5 * 103 + 50);
    image(&shared, RECORD, &[100], 99);
    let (mut history, mut memory) = start(&shared, &[100]);
    let mut all = |why: u8, step: u32| {
        let byte = history.moments(0).last().unwrap().moment as u8;
        (0..100).for_each(|page| memory[0].fill(page, byte + 101));
        let dirty = memory[0].take();
        history
            .save(4, 0, why, step, b"", &dirty, &memory[0], &[], b"")
            .unwrap();
        history
            .moments(0)
            .iter()
            .map(|m| m.moment)
            .collect::<Vec<_>>()
    };
    assert_eq!(all(rec::WHY_STEP, 1), [0, 1]);
    assert_eq!(all(rec::WHY_TIMER, 0), [0, 1, 2]);
    assert_eq!(all(rec::WHY_STEP, 2), [0, 1, 2, 3]);
    assert_eq!(all(rec::WHY_TIMER, 0), [0, 1, 2, 3, 4]);
    // Full. The timer's moment 2 goes, 1 is older and stays.
    assert_eq!(all(rec::WHY_STEP, 3), [0, 1, 3, 4, 5]);
    assert_eq!(all(rec::WHY_TIMER, 0), [0, 1, 3, 5, 6]);
    // Before a put-back to moment 1 (why 3, and the target as `step`): 3 goes, not 1.
    assert_eq!(all(rec::WHY_BACK, 1), [0, 1, 5, 6, 7]);
    assert_eq!(all(rec::WHY_STEP, 4), [0, 1, 5, 7, 8]);
    assert_eq!(all(rec::WHY_STEP, 5), [0, 5, 7, 8, 9]);
}

/// The third number of `full` (9.6): the floor lives from what the worlds
/// leave free, and from its own 10% only at the end. Then no start works any
/// more, but everything can still be read.
#[test]
fn the_floor_uses_the_record_to_its_end() {
    let shared = Shared::new(1 + 100 + 2_000);
    image(&shared, 100, &[50, 50], 20);
    let (mut history, _) = start(&shared, &[50, 50]);
    let mut seen = Vec::new();
    while history.log(5, 255, &[(rec::STOP, vec![1])]).is_ok() {
        seen.push(history.full()[2]);
    }
    let last = &seen[seen.len() - 11..];
    assert_eq!(last, [0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100]);
    assert!(seen[..seen.len() - 11].iter().all(|percent| *percent == 0));
    let end = history.code();
    drop(history);

    let (mut history, _) = History::open(shared.clone()).unwrap();
    let boot = histfmt::Put::new().u64(9).raw(&[0; 32]).u8(0).done();
    let answer = history.log(6, 255, &[(rec::BOOT, boot)]);
    assert_eq!(answer.map(|_| ()), Err(Fail::Full));
    let mut records = 0;
    let read = history.replay(1, &mut |_| {
        records += 1;
        true
    });
    assert_eq!((read, records, history.code()), (Ok(()), end.no, end));
}

/// T24, part (b), in small.
#[test]
fn a_full_record_stops_one_world_and_nobody_else() {
    let shared = Shared::new(1 + 100 + 2_000);
    image(&shared, 100, &[50, 50], 20);
    let (mut history, mut memory) = start(&shared, &[50, 50]);
    // World 1 has 45 blocks. Its first moment took one.
    for used in 2..=45 {
        history.log(5, 1, &[(rec::READ, vec![0; 3_000])]).unwrap();
        assert_eq!(history.full()[1], (used * 100 / 45) as u8);
    }
    assert_eq!(history.full(), [2, 100, 0]);
    shared.calls();
    memory[1].fill(30, 99);
    let dirty = memory[1].take();
    let fail = |answer: Result<histfmt::Saved, Fail>| answer.map(|saved| saved.moment);
    let answer = history.save(6, 1, 2, 0, b"", &dirty, &memory[1], &[], b"");
    assert_eq!(fail(answer), Err(Fail::Full));
    assert_eq!(
        history.log(6, 1, &[(rec::ASK, vec![])]).map(|_| ()),
        Err(Fail::Full)
    );
    assert_eq!(
        history.back(6, 1, 0, KEEP, 1, b"", &mut memory[1]),
        Err(Fail::Full)
    );
    assert_eq!(shared.calls(), [], "a refused call used the disk");

    // The other world saves and reads, and the floor writes.
    memory[0].fill(3, 98);
    let dirty = memory[0].take();
    history
        .save(6, 0, 2, 0, b"", &dirty, &memory[0], &[], b"")
        .unwrap();
    history.log(6, 0, &[(rec::READ, vec![1])]).unwrap();
    history.log(6, 255, &[(rec::STOP, vec![1])]).unwrap();
    drop(history);

    // The next start works, and the owner can put world 1 back. Page 30 was
    // written after the last moment; that is lost.
    let (mut history, mut memory) = start(&shared, &[50, 50]);
    memory[1].fill(30, 99);
    let dirty = memory[1].take();
    let answer = history.save(7, 1, 3, 0, b"", &dirty, &memory[1], &[], b"");
    assert_eq!(fail(answer), Err(Fail::Full));
    assert_eq!(
        history.back(7, 1, 0, KEEP, OWNER, b"", &mut memory[1]),
        Ok(b"regs".to_vec())
    );
    assert_eq!(memory[1].pages[30], [0; 4096]);
    assert_eq!(memory[1].pages[20], [21; 4096]);
}

#[test]
fn a_save_that_finds_no_room_does_not_forget_what_was_written() {
    let shared = Shared::new(1 + 100 + 2_000);
    image(&shared, 100, &[50], 20);
    let (mut history, mut memory) = start(&shared, &[50]);
    while history.log(5, 0, &[(rec::READ, vec![0; 11_000])]).is_ok() {}
    memory[0].fill(40, 99);
    let dirty = memory[0].take();
    // Too long for what is left of the share.
    let long = [(rec::STEP, vec![0; 12_000])];
    let answer = history.save(6, 0, 1, 1, b"", &dirty, &memory[0], &long, b"");
    assert_eq!(answer.map(|saved| saved.moment), Err(Fail::Full));
    // TAKE has cleared the marks, so the next bitmap is empty. The page is saved all the same.
    let saved = history
        .save(6, 0, 1, 1, b"", &[], &memory[0], &[], b"")
        .unwrap();
    assert_eq!(saved.pages, 2); // page 40, and page 0 with its new epoch
    drop(history);
    let (_, again) = start(&shared, &[50]);
    assert!(again[0].world() == memory[0].world());
}

#[test]
fn a_damaged_block_on_the_way_back_changes_nothing() {
    let shared = Shared::new(1 + RECORD + 3_000);
    image(&shared, RECORD, &[300], 200);
    let (mut history, mut memory) = start(&shared, &[300]);
    // Two pages say which moment they belong to, the others change too.
    let last = |step: u8| -> Block { std::array::from_fn(|i| i as u8 ^ step) };
    for step in 1..=2 {
        (1..300).for_each(|page| memory[0].fill(page, page as u8 ^ (step + 200)));
        memory[0].pages[7] = last(step + 100);
        memory[0].pages[299] = last(step);
        let dirty = memory[0].take();
        history
            .save(4, 0, 1, step as u32, &[step], &dirty, &memory[0], &[], b"")
            .unwrap();
    }
    // One bit in the page of moment 1 that is loaded last.
    let block = shared.find(&last(1))[0];
    shared.get().change(block, |bytes| bytes[77] ^= 4);
    let before = memory[0].clone();
    shared.calls();
    let answer = history.back(5, 0, 1, KEEP, OWNER, b"", &mut memory[0]);
    assert_eq!(answer, Err(Fail::Damaged(block)));
    assert!(memory[0] == before);
    assert_eq!(writes(&shared.calls()), 0);

    // The world goes on, and other moments are still there.
    memory[0].fill(5, 1);
    let dirty = memory[0].take();
    let saved = history
        .save(6, 0, 1, 3, b"", &dirty, &memory[0], &[], b"")
        .unwrap();
    assert_eq!((saved.moment, saved.pages), (3, 1));
    assert_eq!(
        history.back(7, 0, 0, KEEP, OWNER, b"", &mut memory[0]),
        Ok(b"regs".to_vec())
    );
    assert_eq!(memory[0].pages[200], [201; 4096]);
    assert_eq!(memory[0].pages[299], [0; 4096]);
    assert_eq!(
        history.back(7, 0, 3, KEEP, OWNER, b"", &mut memory[0]),
        Ok(vec![])
    );
    assert_eq!(memory[0].pages[299], last(2));

    // Now also a page of the present moment is damaged on the disk, and it is
    // replaced in memory before the other one is met. Then the world has no
    // whole memory any more: `Io`, and it is not saved again.
    let block = shared.find(&last(102))[0];
    shared.get().change(block, |bytes| bytes[77] ^= 4);
    let answer = history.back(8, 0, 1, KEEP, OWNER, b"", &mut memory[0]);
    assert_eq!(answer, Err(Fail::Io));
    let answer = history.save(8, 0, 2, 0, b"", &[], &memory[0], &[], b"");
    assert_eq!(answer.map(|saved| saved.moment), Err(Fail::BadFormat));
}

#[test]
fn after_a_failed_write_or_flush_nothing_is_written_any_more() {
    // A save makes 5 writes and 2 flushes here. Each of them fails once.
    for good in 0..7 {
        let shared = Shared::new(1 + RECORD + 1_000);
        image(&shared, RECORD, &[100], 50);
        let (mut history, mut memory) = start(&shared, &[100]);
        let code = history.code();
        memory[0].fill(3, 99);
        let dirty = memory[0].take();
        shared.get().good = Some(good);
        let answer = history.save(6, 0, 2, 0, b"", &dirty, &memory[0], &[], b"");
        assert_eq!(
            answer.map(|saved| saved.moment),
            Err(Fail::Io),
            "good for {good}"
        );
        // The disk is well again, but nobody knows what is on it.
        shared.get().good = None;
        shared.calls();
        let answer = history.save(6, 0, 2, 0, b"", &dirty, &memory[0], &[], b"");
        assert_eq!(answer.map(|saved| saved.moment), Err(Fail::Io));
        assert_eq!(
            history.log(6, 255, &[(rec::GO, vec![])]).map(|_| ()),
            Err(Fail::Io)
        );
        assert_eq!(
            history.back(6, 0, 0, KEEP, OWNER, b"", &mut memory[0]),
            Err(Fail::Io)
        );
        assert_eq!(writes(&shared.calls()), 0);
        assert!(history.code() == code);
        // The next start puts it right.
        drop(history);
        start(&shared, &[100]);
    }
}

#[test]
fn only_the_library_writes_moment_thin_and_back() {
    let shared = Shared::new(1 + RECORD + 1_000);
    image(&shared, RECORD, &[100], 5);
    let (mut history, memory) = start(&shared, &[100]);
    shared.calls();
    for kind in [0, rec::MOMENT, rec::THIN, rec::BACK, rec::LATER, 200] {
        let rec = [(kind, vec![0; 20])];
        assert_eq!(history.log(6, 255, &rec).map(|_| ()), Err(Fail::BadFormat));
        let answer = history.save(6, 0, 1, 1, b"", &[], &memory[0], &rec, b"");
        assert_eq!(answer.map(|saved| saved.moment), Err(Fail::BadFormat));
    }
    // Nor is there a world 2, or a share for somebody else.
    assert_eq!(
        history.log(6, 2, &[(rec::GO, vec![])]).map(|_| ()),
        Err(Fail::BadFormat)
    );
    assert_eq!(history.thin(6, 2), Err(Fail::NoSuchMoment));
    assert!(history.moments(2).is_empty());
    // An empty group is no group.
    let code = history.code();
    assert!(history.log(6, 255, &[]).is_ok_and(|now| now == code));
    assert!(shared.calls().is_empty());
}

#[test]
fn a_group_is_never_longer_than_the_look_ahead() {
    let shared = Shared::new(1 + 3_000 + 1_000);
    image(&shared, 3_000, &[100], 5);
    let (mut history, _) = start(&shared, &[100]);
    let room = 1_024 * 4_008 - 24;
    let long = |len: usize| [(rec::READ, vec![5; len])];
    assert_eq!(
        history.log(6, 0, &long(room + 1)).map(|_| ()),
        Err(Fail::BadFormat)
    );
    history.log(6, 0, &long(room)).unwrap();
    history.log(6, 0, &[(rec::GO, vec![])]).unwrap();
    drop(history);
    start(&shared, &[100]);

    // One bit in its second block, and the last group is still found.
    let first = 1 + 4; // FORMAT and WORLD, moment 0, BACK, then the long group from 3 on
    shared.get().change(first, |bytes| bytes[100] ^= 1);
    let answer = History::open(shared.clone()).map(|_| ());
    assert_eq!(answer, Err(Fail::Damaged(first - 1)));
}

#[test]
fn a_world_is_loaded_once_and_with_its_own_size() {
    let shared = Shared::new(1 + RECORD + 1_000);
    image(&shared, RECORD, &[100], 5);
    let (mut history, _) = History::open(shared.clone()).unwrap_or_else(|_| panic!());
    let mut memory = Memory::new(100);
    let fail = |answer: Result<histfmt::Loaded, Fail>| answer.map(|loaded| loaded.moment);
    // Before `load` nobody knows what is in the memory.
    let answer = history.save(6, 0, 2, 0, b"", &[1], &memory, &[], b"");
    assert_eq!(answer.map(|saved| saved.moment), Err(Fail::BadFormat));
    assert_eq!(
        history.back(6, 0, 0, KEEP, 1, b"", &mut memory),
        Err(Fail::BadFormat)
    );
    assert_eq!(
        fail(history.load(6, 0, &mut Memory::new(101))),
        Err(Fail::BadFormat)
    );
    assert_eq!(
        fail(history.load(6, 1, &mut memory)),
        Err(Fail::NoSuchMoment)
    );
    assert_eq!(fail(history.load(6, 0, &mut memory)), Ok(0));
    assert_eq!(fail(history.load(6, 0, &mut memory)), Err(Fail::BadFormat));
    assert_eq!(
        history.back(6, 0, 1, KEEP, 1, b"", &mut memory),
        Err(Fail::NoSuchMoment)
    );
}

#[test]
fn the_start_counters_tell_an_old_copy() {
    let shared = Shared::new(1 + RECORD + 1_000);
    image(&shared, RECORD, &[100], 5);
    let opened = |shared: &Shared| History::open(shared.clone()).map(|(_, opened)| opened);
    let first = opened(&shared).unwrap_or_else(|_| panic!());
    assert_eq!(
        (first.last_starts, first.older(1), first.older(900)),
        (None, 0, 0)
    );
    let boot = |starts: u64| {
        let body = histfmt::Put::new().u64(starts).raw(&[0; 32]).u8(0).done();
        vec![(rec::BOOT, body)]
    };
    let (mut history, _) = start(&shared, &[100]);
    history.log(6, 255, &boot(41)).unwrap();
    let copy = shared.copy();
    history.log(6, 255, &boot(42)).unwrap();
    drop(history);
    let (now, old) = (
        opened(&shared).unwrap_or_else(|_| panic!()),
        opened(&copy).unwrap_or_else(|_| panic!()),
    );
    assert_eq!(now.last_starts, Some(42));
    assert_eq!(
        [now.older(43), now.older(44), now.older(42), now.older(0)],
        [0, 1, 2, 2]
    );
    assert_eq!(old.older(43), 1);
}

#[test]
fn room_for_five_whole_worlds() {
    // 64 MB: 16,384 pages, 128 leaves, 1 middle node, 1 root.
    assert_eq!(room_needed(&[16_384]), Some(5 * 16_514));
    assert_eq!(room_needed(&[16_384, 16_384]), Some(2 * 5 * 16_514));
    // The npm image: the small world needs a little more for its nodes.
    let (big, small) = (262_144u64, 16_384);
    let whole = big + 2_048 + 16 + 1;
    let of_big = (5 * whole * (big + small)).div_ceil(big);
    let of_small = (5 * 16_514 * (big + small)).div_ceil(small);
    assert_eq!(
        room_needed(&[big as u32, small as u32]),
        Some(of_big.max(of_small))
    );
    // No page at all, or more than three levels can hold.
    assert_eq!(room_needed(&[0]), None);
    assert_eq!(room_needed(&[128 * 128 * 128 + 1]), None);
    assert!(room_needed(&[128 * 128 * 128]).is_some());
}
