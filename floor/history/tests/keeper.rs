//! What history decides, with a kernel and worlds that this test plays, and
//! a disk in RAM. A "start of the PC" is a new `Keeper` on the same disk.

mod play;

use abi::kinds::history as kind;
use abi::{WHO_FLOOR, rec};
use histfmt::{Fail, Rec};
use history::keeper::Keeper;
use play::common::{Shared, image};
use play::{Calls, Fake, SECOND, State};
use rt::{Get, Put};

const PAGES: u32 = 200;
const NO: u32 = u32::MAX;

struct Pc {
    disk: Shared,
    fake: Fake,
    keeper: Keeper<Shared, Calls>,
}

fn start_with(disk: &Shared, starts: u64, sizes: &[u32]) -> Pc {
    let fake = Fake::new(sizes.len(), PAGES);
    let keeper = Keeper::start(fake.calls(), Ok(disk.clone()), starts, &[5; 32], sizes);
    Pc {
        disk: disk.clone(),
        fake,
        keeper,
    }
}

fn start(disk: &Shared, starts: u64) -> Pc {
    start_with(disk, starts, &[PAGES, PAGES])
}

/// A disk of two worlds with moment 0 each, in which pages 0 to 9 are not zero.
fn new_disk(record: u64, blocks: u64) -> Shared {
    let shared = Shared::new(blocks);
    image(&shared, record, &[PAGES, PAGES], 9);
    shared.calls();
    shared
}

/// What the door can read in an answer.
#[derive(PartialEq, Eq, Debug, Clone)]
enum Answer {
    Logged {
        first: u64,
        code: u64,
    },
    Saved {
        world: u8,
        moment: u32,
        no: u64,
        code: u64,
    },
    Backed {
        world: u8,
        to: u32,
        kept_as: u32,
        no: u64,
        code: u64,
    },
    Held(u8),
    Failed {
        why: u8,
        near: Vec<u32>,
        text: String,
    },
}

fn answer(m: &[u8]) -> (u32, Answer) {
    let (what, id, mut get) = Get::open(m).unwrap();
    let end = |get: &mut Get| {
        let code = get.u64().unwrap();
        get.raw(8 + 3).unwrap();
        code
    };
    let answer = match what {
        kind::LOGGED => {
            let first = get.u64().unwrap();
            Answer::Logged {
                first,
                code: end(&mut get),
            }
        }
        kind::SAVED => {
            let (world, moment, no) = (get.u8().unwrap(), get.u32().unwrap(), get.u64().unwrap());
            get.u32().unwrap();
            Answer::Saved {
                world,
                moment,
                no,
                code: end(&mut get),
            }
        }
        kind::BACKED => {
            let (world, to) = (get.u8().unwrap(), get.u32().unwrap());
            let (kept_as, no) = (get.u32().unwrap(), get.u64().unwrap());
            Answer::Backed {
                world,
                to,
                kept_as,
                no,
                code: end(&mut get),
            }
        }
        kind::HELD => Answer::Held(get.u8().unwrap()),
        kind::FAILED => {
            let (why, count) = (get.u8().unwrap(), get.u16().unwrap());
            let near = (0..count).map(|_| get.u32().unwrap()).collect();
            let text = String::from_utf8(get.str(1_000).unwrap().to_vec()).unwrap();
            Answer::Failed { why, near, text }
        }
        other => panic!("answer {other:#x}"),
    };
    get.end().expect("bytes are left over");
    (id, answer)
}

fn failed(why: u8, near: &[u32], text: &str) -> Answer {
    Answer::Failed {
        why,
        near: near.to_vec(),
        text: text.into(),
    }
}

impl Pc {
    fn ask(&mut self, m: Put) -> Vec<(u32, Answer)> {
        let mut out = Vec::new();
        self.keeper.message(&m.done(), &mut out);
        out.iter().map(|m| answer(m)).collect()
    }

    fn one(&mut self, m: Put) -> Answer {
        let mut all = self.ask(m);
        assert_eq!(all.len(), 1, "{all:?}");
        assert_eq!(all[0].0, 77);
        all.remove(0).1
    }

    fn save(&mut self, w: u8, step: u32) -> Answer {
        let step_body = Put::new(0, 0)
            .u32(step)
            .u8(w)
            .u8(1)
            .str(b"args")
            .u32(0)
            .u64(0)
            .done();
        let m = Put::new(kind::SAVE, 77)
            .u8(w)
            .u8(rec::WHY_STEP)
            .u32(step)
            .str(b"");
        self.one(m.u16(1).u16(rec::STEP).str(&step_body[8..]))
    }

    fn back(&mut self, w: u8, to: u32, by: u8) -> Answer {
        self.one(Put::new(kind::BACK, 77).u8(w).u32(to).u8(by).str(b"note"))
    }

    fn log(&mut self, who: u8, count: usize, len: usize) -> Answer {
        let m = Put::new(kind::LOG, 77).u8(who).u16(count as u16);
        let one = |m: Put, _| m.u16(rec::KEY).str(&vec![3; len]);
        self.one((0..count).fold(m, one))
    }

    /// Time goes on, and history wakes up when it wants to.
    fn sleep(&mut self, seconds: u64) -> Vec<(u32, Answer)> {
        let until = self.fake.get().now + seconds * SECOND;
        let mut out: Vec<Vec<u8>> = Vec::new();
        for _ in 0..1_000 {
            let next = self.keeper.wake_at();
            let now = self.fake.get().now;
            self.fake.get().now = next.clamp(now, until);
            if next > until {
                return out.iter().map(|m| answer(m)).collect();
            }
            self.keeper.time(&mut out);
        }
        panic!("history wakes up all the time");
    }

    fn records(&mut self, from: u64, count: u32) -> Vec<Rec> {
        let mut out = Vec::new();
        let m = Put::new(kind::REPLAY, 9).u64(from).u32(count).done();
        self.keeper.message(&m, &mut out);
        assert!(out.is_empty());
        let mut all: Vec<Rec> = Vec::new();
        loop {
            let m = self.keeper.more().expect("the end of a REPLAY is missing");
            assert!(m.len() <= abi::MSG_MAX);
            let (what, id, mut get) = Get::open(&m).unwrap();
            assert_eq!((what, id), (kind::RECORDS, 9));
            let (last, count) = (get.u8().unwrap(), get.u16().unwrap());
            for _ in 0..count {
                let (no, time) = (get.u64().unwrap(), get.u64().unwrap());
                let (kind, body) = (get.u16().unwrap(), get.str(abi::MSG_MAX).unwrap().to_vec());
                assert!(all.last().is_none_or(|before| before.no + 1 == no));
                all.push(Rec {
                    no,
                    time,
                    kind,
                    body,
                });
            }
            let code = get.u64().unwrap();
            get.raw(8 + 3).unwrap();
            get.end().unwrap();
            assert!(all.last().is_none_or(|newest| newest.no <= code));
            if last == 1 {
                let whole = count == 0 && !all.is_empty();
                assert!(!whole || all.last().unwrap().no == code);
                assert!(self.keeper.more().is_none());
                return all;
            }
        }
    }

    fn kinds(&mut self, from: u64) -> Vec<u16> {
        self.records(from, 0)
            .iter()
            .map(|record| record.kind)
            .collect()
    }
}

#[test]
fn a_start_writes_boot_and_puts_the_worlds_in() {
    let disk = new_disk(200, 3_000);
    let mut pc = start(&disk, 1);
    let first = [
        rec::FORMAT,
        rec::WORLD,
        rec::WORLD,
        rec::MOMENT,
        rec::MOMENT,
    ];
    let start_1 = [rec::BOOT, rec::BACK, rec::BACK];
    assert_eq!(pc.kinds(1), [&first[..], &start_1].concat());
    let boot = &pc.records(6, 1)[0];
    let mut get = histfmt::Get(&boot.body);
    assert_eq!(
        (get.u64(), get.raw(32), get.u8()),
        (Some(1), Some(&[5; 32][..]), Some(0))
    );
    for w in 0..2 {
        assert!(pc.fake.may_run(w));
        assert_eq!((pc.fake.page(w, 7), pc.fake.page(w, 50)), (7, 0));
        // 9.4: the epoch is the number of the BACK record.
        let page = pc.fake.get().worlds[w].memory.pages[0];
        let epoch = std::mem::offset_of!(abi::WorldInfo, epoch);
        assert_eq!(page[epoch..epoch + 8], (7 + w as u64).to_le_bytes());
    }
    assert_eq!(
        pc.fake.get().said,
        ["world 0: it is at moment 0", "world 1: it is at moment 0"]
    );
    // The next start of the same PC, and one of a PC that expects a newer disk.
    assert_eq!(start(&disk, 2).records(9, 1)[0].body[40], 0);
    assert_eq!(start(&disk, 9).records(12, 1)[0].body[40], 1);
    assert_eq!(start(&disk, 4).records(15, 1)[0].body[40], 2);
}

#[test]
fn a_world_that_runs_is_saved_every_10_seconds_and_one_that_sleeps_never() {
    let mut pc = start(&new_disk(200, 3_000), 1);
    assert!(pc.fake.work(0, 20, 1));
    // World 1 does nothing at all.
    let saved = pc.sleep(11);
    assert_eq!(
        saved,
        [(
            0,
            Answer::Saved {
                world: 0,
                moment: 1,
                no: 9,
                code: 9
            }
        )]
    );
    assert!(pc.fake.may_run(0));
    assert!(!pc.fake.may_run(1), "it gets a lease when it wants to run");
    assert_eq!(pc.sleep(3_600), []);
    assert_eq!(
        pc.keeper.wake_at(),
        abi::NO_LIMIT,
        "nobody has to wake up for sleeping worlds"
    );
    assert_eq!(pc.kinds(9), [rec::MOMENT]);
    // Now they want to run: the kernel says `want`.
    for w in 0..2 {
        assert!(!pc.fake.may_run(w));
        pc.keeper.wants(w);
        assert!(pc.fake.work(w, 21, 2));
    }
    assert_eq!(pc.sleep(10).len(), 2);
    let step = pc.save(0, 1);
    assert_eq!(
        step,
        Answer::Saved {
            world: 0,
            moment: 3,
            no: 12,
            code: 13
        }
    );
    assert_eq!(
        pc.kinds(10),
        [rec::MOMENT, rec::MOMENT, rec::MOMENT, rec::STEP]
    );
}

#[test]
fn everything_saved_is_there_after_a_power_cut() {
    let disk = new_disk(200, 3_000);
    let mut pc = start(&disk, 1);
    pc.fake.work(0, 20, 5);
    pc.save(0, 1);
    pc.fake.work(0, 20, 6); // in no moment
    let mut pc = start(&disk, 2);
    assert_eq!(
        (pc.fake.page(0, 20), pc.fake.get().worlds[0].regs.clone()),
        (5, vec![5; 5])
    );
    // The state before going back is kept, and the present one is the old one.
    pc.fake.work(0, 20, 7);
    let back = pc.back(0, 0, rec::BY_AGENT);
    let Answer::Backed {
        to: 0,
        kept_as: 2,
        no,
        code,
        ..
    } = back
    else {
        panic!("{back:?}")
    };
    assert_eq!(no, code);
    assert_eq!(
        pc.kinds(no - 1),
        [rec::MOMENT, rec::BACK],
        "the kept moment is the record before"
    );
    assert_eq!((pc.fake.page(0, 20), pc.fake.may_run(0)), (0, true));
    // Nothing has changed since, so nothing is kept.
    let back = pc.back(0, 2, rec::BY_AGENT);
    assert!(
        matches!(
            back,
            Answer::Backed {
                to: 2,
                kept_as: NO,
                ..
            }
        ),
        "{back:?}"
    );
    assert_eq!(pc.fake.page(0, 20), 7);
    let pc = start(&disk, 3);
    assert_eq!(pc.fake.page(0, 20), 7);
}

#[test]
fn a_moment_that_is_not_there_names_its_neighbours() {
    let mut pc = start(&new_disk(200, 3_000), 1);
    for step in 1..=6 {
        pc.fake.work(0, 20, step as u8);
        pc.save(0, step);
    }
    pc.fake.work(0, 20, 99);
    let answer = pc.back(0, 50, rec::BY_AGENT);
    assert_eq!(
        answer,
        failed(4, &[5, 6], "there is no moment 50 yet. The newest is 6")
    );
    assert!(
        pc.fake.may_run(0) && pc.fake.page(0, 20) == 99,
        "the world goes on"
    );
    // World 1 is there, world 2 is not.
    let answer = pc.back(2, 0, rec::BY_AGENT);
    assert_eq!(answer, failed(4, &[], "this PC has no world 2"));
}

#[test]
fn a_held_world_does_not_run() {
    let mut pc = start(&new_disk(200, 3_000), 1);
    let hold = |on| Put::new(kind::HOLD, 77).u8(0).u8(on);
    assert_eq!(pc.one(hold(1)), Answer::Held(0));
    assert!(!pc.fake.may_run(0) && pc.fake.may_run(1));
    pc.sleep(100);
    pc.save(0, 1);
    pc.back(0, 0, rec::BY_AGENT);
    assert!(!pc.fake.may_run(0));
    assert_eq!(pc.one(hold(0)), Answer::Held(0));
    assert!(pc.fake.may_run(0));
}

#[test]
fn a_broken_world_is_saved_only_when_the_door_asks() {
    let mut pc = start(&new_disk(200, 3_000), 1);
    pc.fake.work(0, 20, 1);
    pc.fake.get().worlds[0].state = State::Broken;
    assert_eq!(pc.sleep(60), [], "no moment by itself");
    // Going back keeps the broken state first (9.4).
    let back = pc.back(0, 0, rec::BY_FLOOR);
    assert!(
        matches!(back, Answer::Backed { kept_as: 1, .. }),
        "{back:?}"
    );
    assert!(pc.fake.may_run(0));
}

#[test]
fn when_the_disk_fails_nothing_runs_any_more() {
    for good in 0..12 {
        let mut pc = start(&new_disk(200, 3_000), 1);
        pc.fake.work(0, 20, 1);
        pc.fake.work(1, 20, 1);
        pc.disk.get().good = Some(good);
        let answers = match good % 3 {
            0 => pc.sleep(12),
            1 => {
                let m = Put::new(kind::SAVE, 77).u8(0).u8(1).u32(1).str(b"").u16(0);
                pc.ask(m)
            }
            _ => pc.ask(
                Put::new(kind::LOG, 77)
                    .u8(WHO_FLOOR)
                    .u16(1)
                    .u16(rec::GO)
                    .str(b""),
            ),
        };
        let alarm = (0, failed(1, &[], "THE DISK FAILED"));
        if !answers.contains(&alarm) {
            continue; // so many writes were enough
        }
        // The door knows it before it reads what became of its question.
        let last = answers.iter().filter(|(id, _)| *id == 77).count();
        assert_eq!(answers[answers.len() - 1 - last], alarm);
        assert!(
            !pc.fake.may_run(0) && !pc.fake.may_run(1),
            "good for {good} calls"
        );
        pc.disk.get().good = None; // it seems to work again, but nobody may believe it
        let calls = pc.disk.calls().len();
        assert_eq!(pc.log(WHO_FLOOR, 1, 9), failed(1, &[], "THE DISK FAILED"));
        assert_eq!(pc.save(0, 1), failed(1, &[], "THE DISK FAILED"));
        assert_eq!(
            pc.back(1, 0, rec::BY_OWNER),
            failed(1, &[], "THE DISK FAILED")
        );
        assert_eq!(pc.sleep(100), []);
        assert!(!pc.fake.may_run(0) && !pc.fake.may_run(1));
        assert!(calls > 0 && pc.disk.calls().is_empty());
        return;
    }
    panic!("the disk never failed");
}

#[test]
fn a_full_share_stops_one_world_and_only_the_owner_can_put_it_back() {
    let mut pc = start(&new_disk(60, 3_000), 1);
    pc.fake.work(1, 20, 1);
    pc.save(1, 1);
    // 45% of 60 blocks are 27.
    while matches!(pc.log(1, 1, 3_000), Answer::Logged { .. }) {}
    assert_eq!(
        pc.log(1, 1, 9),
        failed(2, &[], "the part of world 1 in the record is used up")
    );
    pc.fake.work(1, 20, 2);
    assert_eq!(pc.sleep(11), [(0, Answer::Held(1))]);
    pc.keeper.wants(0);
    assert!(!pc.fake.may_run(1) && pc.fake.may_run(0));
    pc.sleep(30);
    pc.keeper.wants(1);
    assert!(!pc.fake.may_run(1), "without a save it does not run");
    let answer = pc.back(1, 1, rec::BY_AGENT);
    assert!(
        matches!(answer, Answer::Failed { why: 2, .. }),
        "{answer:?}"
    );
    assert!(!pc.fake.may_run(1), "what it did is in no moment");
    // The owner's BACK uses the part of the floor. What was in no moment is lost.
    let answer = pc.back(1, 1, rec::BY_OWNER);
    assert!(
        matches!(
            answer,
            Answer::Backed {
                to: 1,
                kept_as: NO,
                ..
            }
        ),
        "{answer:?}"
    );
    assert_eq!((pc.fake.may_run(1), pc.fake.page(1, 20)), (true, 1));
    // The other world does not feel it.
    pc.keeper.wants(0);
    assert!(pc.fake.work(0, 20, 1));
    assert!(matches!(pc.save(0, 1), Answer::Saved { .. }));
}

#[test]
fn what_no_save_had_room_for_is_kept_before_going_back_if_it_fits_then() {
    let mut pc = start(&new_disk(60, 3_000), 1);
    // World 1 has used 1 block of its 27 (moment 0). Two are left after this.
    for _ in 0..24 {
        assert!(matches!(pc.log(1, 1, 3_000), Answer::Logged { .. }));
    }
    pc.fake.work(1, 20, 9);
    let long = Put::new(kind::SAVE, 77).u8(1).u8(1).u32(1).str(b"").u16(1);
    let answer = pc.one(long.u16(rec::STEP).str(&[1; 12_000]));
    assert!(
        matches!(answer, Answer::Failed { why: 2, .. }),
        "{answer:?}"
    );
    assert!(!pc.fake.may_run(1));
    let answer = pc.back(1, 0, rec::BY_OWNER);
    assert!(
        matches!(answer, Answer::Backed { kept_as: 1, .. }),
        "{answer:?}"
    );
    assert_eq!((pc.fake.may_run(1), pc.fake.page(1, 20)), (true, 0));
    // Now everything is in a moment.
    let answer = pc.back(1, 1, rec::BY_OWNER);
    assert!(
        matches!(answer, Answer::Backed { kept_as: NO, .. }),
        "{answer:?}"
    );
    assert_eq!(pc.fake.page(1, 20), 9);
}

#[test]
fn nothing_comes_between_the_kept_moment_and_back() {
    // 130 moments that nobody needs: more than enough for THIN.
    let mut pc = start(&new_disk(2_000, 9_000), 1);
    for i in 0..130 {
        pc.fake.work(0, 20, 1 + i as u8);
        let Answer::Backed { no, kept_as, .. } = pc.back(0, 0, rec::BY_AGENT) else {
            panic!("put-back {i}")
        };
        assert_eq!(kept_as, i + 1);
        assert_eq!(pc.kinds(no - 1), [rec::MOMENT, rec::BACK], "put-back {i}");
    }
    let Answer::Saved { no, code, .. } = pc.save(0, 1) else {
        panic!("a save after them")
    };
    assert_eq!(pc.kinds(no), [rec::MOMENT, rec::STEP, rec::THIN]);
    assert_eq!(code, no + 2);
}

#[test]
fn a_damaged_moment_is_refused_and_the_world_goes_on() {
    let disk = new_disk(200, 3_000);
    let mut pc = start(&disk, 1);
    pc.fake.work(0, 20, 0x77);
    pc.save(0, 1);
    pc.fake.work(0, 20, 0x88);
    pc.save(0, 2);
    let bad = disk.find(&[0x77; 4096]);
    assert_eq!(bad.len(), 1);
    disk.get().change(bad[0], |block| block[0] ^= 1);
    pc.fake.work(0, 21, 1);
    assert_eq!(
        pc.back(0, 1, rec::BY_AGENT),
        failed(3, &[0, 2], "moment 1 is damaged on the disk")
    );
    assert!(pc.fake.may_run(0));
    assert_eq!((pc.fake.page(0, 20), pc.fake.page(0, 21)), (0x88, 1));
    // The same at a start: the newest whole moment takes its place.
    let mut pc = start(&disk, 2);
    pc.back(0, 2, rec::BY_AGENT);
    let bad = disk.find(&[0x88; 4096]);
    disk.get().change(bad[0], |block| block[0] ^= 1);
    let pc = start(&disk, 3);
    let said = pc.fake.get().said[0].clone();
    assert!(
        said.starts_with("world 0: it is at moment 0. Damaged: "),
        "{said}"
    );
}

#[test]
fn a_disk_that_cannot_be_used_is_not_touched() {
    let sentences = |disk: &Shared, wanted: &str| {
        let before = disk.get().bytes.clone();
        let mut pc = start(disk, 2);
        assert_eq!(pc.fake.get().said, [format!("{wanted}. Nothing runs.")]);
        assert!(!pc.fake.may_run(0) && !pc.fake.may_run(1));
        let mut out = Vec::new();
        pc.keeper
            .message(&Put::new(kind::REPLAY, 0).u64(1).u32(0).done(), &mut out);
        let m = pc.keeper.more().unwrap();
        assert!(matches!(answer(&m), (0, Answer::Failed { text, .. }) if text == wanted));
        assert!(pc.keeper.more().is_none());
        assert_eq!(pc.keeper.wake_at(), abi::NO_LIMIT);
        assert!(disk.get().bytes == before, "not one byte changes");
    };
    let good = new_disk(200, 3_000);
    start(&good, 1);
    let disk = good.copy();
    disk.get().change(3, |block| block[100] ^= 1);
    sentences(&disk, "THE RECORD IS DAMAGED AT BLOCK 2");
    let disk = good.copy();
    disk.get().change(0, |block| block[0] ^= 1);
    sentences(&disk, "THIS IS NOT A DISK OF PILOT OS");
    // No driver at all.
    let fake = Fake::new(2, PAGES);
    let none: Result<Shared, Fail> = Err(Fail::Io);
    Keeper::start(fake.calls(), none, 1, &[0; 32], &[PAGES, PAGES]);
    assert_eq!(fake.get().said, ["THE DISK FAILED. Nothing runs."]);
}

#[test]
fn an_image_with_one_world() {
    let disk = Shared::new(3_000);
    image(&disk, 200, &[PAGES], 9);
    let mut pc = start_with(&disk, 1, &[PAGES, 0]);
    assert!(pc.fake.may_run(0) && !pc.fake.may_run(1));
    pc.fake.work(0, 20, 1);
    assert_eq!(pc.sleep(30).len(), 1);
    let answer = pc.save(1, 1);
    assert_eq!(answer, failed(4, &[], "this PC has no world 1"));
}

#[test]
fn a_long_record_comes_in_pieces() {
    let mut pc = start(&new_disk(2_000, 6_000), 1);
    for i in 0..30 {
        let answer = pc.log(WHO_FLOOR, 1 + i % 3, 1 + 700 * i);
        assert!(matches!(answer, Answer::Logged { .. }), "{answer:?}");
    }
    let answer = pc.log(0, 1, 60_000);
    let Answer::Logged { first, code } = answer else {
        panic!("{answer:?}")
    };
    assert_eq!(first, code);
    assert_eq!(pc.records(1, 0).len() as u64, code);
    assert_eq!(pc.records(code, 1)[0].body, [3; 60_000]);
    assert_eq!(
        pc.records(5, 3).iter().map(|r| r.no).collect::<Vec<_>>(),
        [5, 6, 7]
    );
    assert_eq!(pc.records(code + 1, 0).len(), 0);
    assert_eq!(pc.records(code + 5, 10).len(), 0);
    // A new question takes the place of one that is not finished.
    let m = Put::new(kind::REPLAY, 9).u64(1).u32(0).done();
    pc.keeper.message(&m, &mut Vec::new());
    assert!(pc.keeper.more().is_some());
    assert_eq!(pc.records(2, 1).len(), 1);
}

#[test]
fn messages_that_are_not_good_are_counted() {
    let mut pc = start(&new_disk(200, 3_000), 1);
    let calls = pc.disk.calls().len();
    let bad = [
        vec![],
        vec![1, 2, 3],
        Put::new(0x0199, 1).u8(0).done(),
        Put::new(kind::SAVE, 1).u8(0).u8(1).done(),
        Put::new(kind::LOG, 1)
            .u8(0)
            .u16(1)
            .u16(rec::GO)
            .str(b"")
            .u8(0)
            .done(),
        Put::new(kind::BACK, 1).u8(0).u32(0).u8(1).u32(9).done(),
        Put::new(kind::REPLAY, 1).u64(0).done(),
        Put::new(kind::HOLD, 1).u8(0).done(),
    ];
    let mut out = Vec::new();
    bad.iter().for_each(|m| pc.keeper.message(m, &mut out));
    assert_eq!((out.len(), pc.keeper.dropped), (0, bad.len() as u32));
    // Records that only history itself may write, and kinds that nobody knows.
    for kind_of in [rec::MOMENT, rec::BACK, rec::THIN, rec::LATER, 0] {
        let m = Put::new(kind::LOG, 77).u8(0).u16(1).u16(kind_of).str(b"");
        assert_eq!(pc.one(m), failed(3, &[], "history does not take this"));
    }
    assert!(calls > 0 && pc.disk.calls().is_empty());
}

#[test]
fn a_random_day_with_power_cuts() {
    for seed in 1..=12u64 {
        let mut state = seed;
        let mut random = move |most: u64| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) % most
        };
        let disk = new_disk(1_500, 9_000);
        let mut starts = 1;
        let mut pc = start(&disk, starts);
        // The books: the bytes of pages 1 to the last at each moment.
        let first = pc.fake.get().worlds[0].memory.world().to_vec();
        let mut books = [vec![(0u32, first.clone())], vec![(0u32, first)]];
        let mut present = [0u32; 2];
        for event in 0..400u32 {
            let w = random(2) as usize;
            let memory = |pc: &Pc, w: usize| pc.fake.get().worlds[w].memory.world().to_vec();
            let mut news = Vec::new();
            match random(10) {
                0..5 => {
                    if !pc.fake.may_run(w) {
                        pc.keeper.wants(w);
                    }
                    for _ in 0..1 + random(5) {
                        let page = 1 + random(PAGES as u64 - 1) as usize;
                        assert!(pc.fake.work(w, page, random(4) as u8 * 50));
                    }
                }
                5 => news.push(pc.save(w as u8, event)),
                6 | 7 => {
                    let before = memory(&pc, w);
                    let (to, bytes) = books[w][random(books[w].len() as u64) as usize].clone();
                    match pc.back(w as u8, to, rec::BY_AGENT) {
                        Answer::Backed { kept_as, .. } => {
                            if kept_as != NO {
                                books[w].push((kept_as, before));
                            } else {
                                let same = books[w].iter().find(|(n, _)| *n == present[w]).unwrap();
                                assert!(same.1 == before, "seed {seed}: a change was not kept");
                            }
                            assert!(memory(&pc, w) == bytes, "seed {seed}, event {event}");
                            present[w] = to;
                        }
                        answer => panic!("seed {seed}: {answer:?}"),
                    }
                }
                8 => news.extend(pc.sleep(random(25)).into_iter().map(|(_, answer)| answer)),
                _ => {
                    starts += 1;
                    pc = start(&disk, starts);
                    for w in 0..2 {
                        let same = books[w].iter().find(|(n, _)| *n == present[w]).unwrap();
                        assert!(
                            memory(&pc, w) == same.1,
                            "seed {seed}, start {starts}, world {w}"
                        );
                    }
                }
            }
            for answer in news {
                let Answer::Saved { world, moment, .. } = answer else {
                    panic!("seed {seed}: {answer:?}")
                };
                let w = world as usize;
                books[w].push((moment, memory(&pc, w)));
                present[w] = moment;
            }
        }
        assert!(starts > 5);
    }
}
