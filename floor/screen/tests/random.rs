//! Whatever arrives, the view never panics, and the screen stays plain text
//! inside its columns.
//!
//! A message can come from a door that is broken, and later versions of the
//! door pass on text of worlds and servers. So `msg` and `draw` get random
//! bytes here, and STRIP messages with edge values.

mod common;
#[path = "../../../crates/abi/tests/dice/mod.rs"]
mod dice;

use common::*;
use dice::Dice;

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
    let (mut read, mut dropped) = (0, 0);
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
        check_counts(&grid, read > 0, read, dropped, &what);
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
                    0 => "no record yet".to_string(),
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
