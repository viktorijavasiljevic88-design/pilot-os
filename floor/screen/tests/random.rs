//! Whatever arrives, the view never panics, and the screen stays plain text
//! inside its columns.
//!
//! A message can come from a door that is broken, and the door passes on text
//! of worlds and servers. So `msg` and `draw` get random bytes here, and
//! messages of every kind with edge values, while somebody presses keys.

mod common;
#[path = "../../../crates/abi/tests/dice/mod.rs"]
mod dice;

use common::*;
use dice::Dice;
use rt::Put;

/// What must be true of every screen, whatever was sent.
fn check(grid: &Grid, what: &str) {
    for (y, row) in grid.iter().enumerate() {
        assert!(
            row.iter().all(|c| (0x20..0x7F).contains(c)),
            "{what}: row {y} holds a byte that is not printable ASCII: {row:?}"
        );
    }
    // The strip keeps its fixed fields, and their last columns stay empty.
    assert_eq!(&grid[0][..8], b"PILOT   ", "{what}");
    for (row, column) in [(0, 17), (0, 29), (0, 78), (0, 127), (1, 31), (1, 47)] {
        assert_eq!(
            grid[row][column], b' ',
            "{what}: row {row}, column {column}"
        );
    }
    assert_eq!(grid[1][79], b' ', "{what}: row 1, column 79");
    assert_eq!(grid[1][127], b' ', "{what}: row 1, column 127");
    // The bottom row ends with the clock.
    assert!(line(grid, 47).ends_with(" s"), "{what}");
}

#[test]
fn random_bytes_as_messages_never_panic() {
    let mut dice = Dice::new("random_bytes_as_messages_never_panic", 3);
    let mut view = view();
    for round in 0..30_000 {
        let len = match dice.below(20) {
            0 => dice.below(70_000),
            1..=5 => dice.below(200),
            _ => dice.below(64),
        } as usize;
        let mut m = dice.bytes(len);
        // Most get the head of a STRIP, so that the reader goes on to the fields.
        if m.len() >= 8 && !dice.one_in(4) {
            m[..4].copy_from_slice(&[0x01, 0x05, 0, 0]);
        }
        tell(&mut view, &m);
        if dice.one_in(8) {
            view.gate(dice.one_in(2));
        }
        if round % 8 == 0 {
            // Two clocks that know nothing of each other.
            let now = (
                dice.edge(&[0, SECOND, 60 * SECOND]),
                dice.edge(&[0, SINCE_1970]),
            );
            check(&drawn_at(&view, now), &format!("round {round}"));
        }
    }
}

/// A STRIP message with numbers that like the edges and texts of random bytes.
/// `now` is the time since 1970 at which it will be read.
fn random_strip(dice: &mut Dice, now: u64) -> Strip {
    let text = |dice: &mut Dice| {
        let len = dice.pick(&[0, 1, 10, 30, 31, 32, 46, 47, 48, 100, 500]) + dice.below(3);
        dice.bytes(len as usize)
    };
    let worlds = (0..dice.below(3))
        .map(|_| {
            (
                dice.pick(&[0, 1, 2, 3, 4, 255]),
                dice.edge(&[99, 100, 999, 1_000]) as u32,
                dice.edge(&[99, 100, 999, 1_000]) as u32,
                dice.edge(&[now, now.wrapping_sub(59 * SECOND)]),
            )
        })
        .collect();
    Strip {
        starts: dice.edge(&[99_999, 100_000]),
        older: dice.below(3) as u8,
        code_no: dice.edge(&[9_999_999, 10_000_000]),
        code: dice.next().to_le_bytes(),
        waiting: dice.edge(&[32, 65_535]) as u16,
        worlds,
        totals: text(dice),
        alert: text(dice),
    }
}

#[test]
fn random_strip_messages_stay_in_their_columns() {
    let mut dice = Dice::new("random_strip_messages_stay_in_their_columns", 7);
    let mut view = view();
    let (mut read, mut dropped) = (0u32, 0u32);
    for round in 0..30_000 {
        // Since the start, and since 1970.
        let now = (
            dice.edge(&[0, SECOND, 3_600 * SECOND]),
            dice.edge(&[SINCE_1970, SINCE_1970 + 3_600 * SECOND]),
        );
        let strip = random_strip(&mut dice, now.1);
        let mut m = strip.message();
        // One in four is damaged: a changed byte, a missing end, or a byte too many.
        let good = !dice.one_in(4);
        if !good {
            match dice.below(3) {
                // Any change of the head makes it another kind or breaks `zero`.
                0 => m[dice.below(4) as usize] ^= 1 << dice.below(8),
                1 => m.truncate(dice.below(m.len() as u64) as usize),
                _ => m.push(dice.next() as u8),
            }
        }
        tell(&mut view, &m);
        read += u32::from(good);
        dropped += u32::from(!good);
        view.gate(dice.one_in(2));

        let grid = drawn_at(&view, now);
        let what = format!("round {round}");
        check(&grid, &what);
        check_dropped(&grid, dropped, &what);
        if good {
            // Fields that always fit are there in full.
            assert_eq!(
                cells(&grid, 1, 32, 47).trim_end(),
                format!("waiting {}", strip.waiting),
                "{what}"
            );
            if strip.code_no <= 9_999_999 {
                let code = u64::from_be_bytes(strip.code);
                let record = match strip.code_no {
                    0 => "no record".to_string(),
                    no => format!("record {no}-{code:016x}"),
                };
                assert_eq!(cells(&grid, 1, 0, 31).trim_end(), record, "{what}");
            }
            for (number, first) in [(0, 30), (1, 79)] {
                let field = cells(&grid, 0, first, first + 48);
                if number < strip.worlds.len() {
                    assert!(
                        field.starts_with(&format!("world {number} ")),
                        "{what}: {field:?}"
                    );
                } else {
                    assert_eq!(field.trim_end(), "", "{what}");
                }
            }
        }
    }
    assert!(
        read > 20_000 && dropped > 5_000,
        "{read} read, {dropped} dropped"
    );
}

/// Text with everything that a request can hold.
fn random_text(dice: &mut Dice) -> Vec<u8> {
    let len = dice.pick(&[0, 1, 20, 123, 124, 125, 300]) as usize;
    match dice.below(3) {
        0 => dice.bytes(len),
        1 => vec![b' '; len],
        _ => b"GET /a HTTP/1.1\r\nhost: a\r\n\r\nx\n\\ \n".repeat(len / 20),
    }
}

/// CARD for this send.
fn random_card(dice: &mut Dice, send: u32) -> Vec<u8> {
    let m = Put::new(abi::kinds::screen::CARD, 0)
        .u32(send)
        .u16(1)
        .u16(2)
        .u8(0);
    let m = m
        .str(&random_text(dice))
        .str(&random_text(dice))
        .str(&random_text(dice));
    let m = m.u64(dice.edge(&[0, 99])).u64(dice.edge(&[0, 99]));
    let m = m.u64(dice.edge(&[0, u64::MAX]));
    let m = m
        .str(&random_text(dice))
        .str(&random_text(dice))
        .raw(&dice.bytes(32));
    m.str(&random_text(dice)).done()
}

/// A message of any kind that the door has, mostly a good one.
/// `send` is one that the owner may have asked for.
fn random_message(dice: &mut Dice, send: u32) -> Vec<u8> {
    use abi::kinds::screen::{GOOK, PLACE, SAID};
    let mut m = match dice.below(12) {
        0..=1 => random_strip(dice, SINCE_1970).message(),
        2..=6 => {
            let count = dice.pick(&[0, 1, 2, 41, 42, 43, 60]);
            let lines: Vec<(u8, u32, Vec<u8>)> = (0..count)
                .map(|_| {
                    let world = dice.pick(&[0, 1, 255]) as u8;
                    (
                        world,
                        dice.pick(&[0, 1, 2, u32::MAX as u64]) as u32,
                        random_text(dice),
                    )
                })
                .collect();
            let lines: Vec<Line> = lines.iter().map(|(w, k, t)| (*w, *k, &t[..])).collect();
            let first = dice.pick(&[0, 0, 0, 42, 84, 1, u32::MAX as u64]) as u32;
            let total = dice.pick(&[0, 1, 43, 100, u32::MAX as u64]) as u32;
            page_of(1 + dice.below(4) as u8, first, total, &lines)
        }
        7..=8 => random_card(dice, send),
        9 => {
            let m = Put::new(PLACE, 0).u8(dice.below(3) as u8).str(b"bank");
            m.str(b"bank.test").u16(443).u8(2).raw(&[7; 32]).done()
        }
        10 => Put::new(SAID, 0).str(&random_text(dice)).done(),
        _ => Put::new(GOOK, 0).u32(dice.next() as u32).done(),
    };
    if dice.one_in(8) {
        let at = dice.below(m.len() as u64) as usize;
        match dice.below(3) {
            0 => m[at] ^= 1 << dice.below(8),
            1 => m.truncate(at),
            _ => m.push(0),
        }
    }
    m
}

/// Whatever comes and whatever is pressed: no panic, plain text in the grid, and a key
/// that is being typed is never shown.
#[test]
fn random_messages_and_random_keys_together() {
    let mut dice = Dice::new("random_messages_and_random_keys_together", 11);
    let keys = [
        ENTER, ESC, BACKSPACE, HOME, END, ARROW_UP, ARROW_DOWN, PAGE_UP, PAGE_DOWN,
    ];
    let mut view = view();
    let mut send = 0;
    let mut seen = std::collections::BTreeMap::new();
    for round in 0..60_000 {
        if dice.one_in(2_000) {
            view = common::view();
        }
        if dice.one_in(2) {
            let mut out = Vec::new();
            view.msg(&random_message(&mut dice, send), &mut out);
        } else {
            let codes = match dice.below(4) {
                0..=1 => dice.pick(&[0, 1, 2, 3, 4, 5, 6, 7, 8]),
                _ => 9,
            };
            let codes = match codes {
                9 => common::codes(
                    &(dice.pick(b"1234567890bckng".map(u64::from).as_slice()) as u8 as char)
                        .to_string(),
                ),
                n => keys[n as usize].to_vec(),
            };
            let bytes = dice.bytes(16);
            let asked = press_with(&mut view, &codes, &mut |to| {
                to.copy_from_slice(&bytes[..to.len()])
            });
            // The door mostly has the card that was asked for.
            for number in 1..3 {
                if asked.contains(&show_of(2, 0, number)) {
                    send = number;
                    if !dice.one_in(4) {
                        tell(&mut view, &random_card(&mut dice, send));
                    }
                }
            }
        }
        let grid = drawn_at(&view, (round, SINCE_1970));
        check(&grid, &format!("round {round}"));
        // What was on the screen, so that the test knows that it has seen everything.
        let what = match line(&grid, 47) {
            keys if keys.contains("Enter = keep it") => "typing",
            keys if keys.contains("Enter = yes") => "question",
            keys if keys.contains("N = drop it") => "card",
            keys if keys.contains("Esc = back to the list") => "line",
            keys if keys.contains("K = type its key") => "places",
            keys if keys.contains("open the card") => "waiting",
            _ => "other",
        };
        *seen.entry(what).or_insert(0) += 1;
    }
    println!("{seen:?}");
    for what in [
        "typing", "question", "card", "line", "places", "waiting", "other",
    ] {
        assert!(seen.get(what).is_some_and(|n| *n > 20), "{what}: {seen:?}");
    }
}
