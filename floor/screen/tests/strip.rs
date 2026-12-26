//! The strip: rows 0 and 1, with the fixed columns of section 13.1.
//!
//! With the broken build `bad_strip` these tests fail, as they must:
//! `cargo test -p screen --features bad_strip`.

mod common;

use common::*;

/// The example of sections 9.1 and 13.1: `record 1234-7f3a9c21d0b4e6f8`,
/// `world 0 running step 12 moment 57 saved 3 s ago`, `waiting 1`.
/// Read at 100 seconds after the start. The times of the door count from 1970.
fn example() -> Strip {
    Strip {
        starts: 2,
        older: 0,
        code_no: 1234,
        code: [0x7f, 0x3a, 0x9c, 0x21, 0xd0, 0xb4, 0xe6, 0xf8],
        waiting: 1,
        worlds: vec![
            (RUNNING, 12, 57, SINCE_1970 + 97 * SECOND),
            (PAUSED, 3, 4, SINCE_1970),
        ],
        totals: b"bank 12.34 of 100.00".to_vec(),
        alert: Vec::new(),
    }
}

/// The text of world 0's field for one world, read `age` after it was saved.
/// The age counts on the clock from 1970. The time since the start is another
/// number here, so the age cannot come from it.
fn world_field(state: u8, step: u32, moment: u32, age: u64) -> String {
    let strip = Strip {
        worlds: vec![(state, step, moment, 1_000 * SECOND)],
        ..Strip::quiet()
    };
    let grid = drawn_at(&strip.shown(), (7 * SECOND, 1_000 * SECOND + age));
    cells(&grid, 0, 30, 78).trim_end().to_string()
}

#[test]
fn stopped_before_the_door_has_spoken() {
    let grid = drawn(&view(), 0);
    // The three fields that test T00 reads, with their columns from 13.1.
    assert_eq!(cells(&grid, 0, 0, 7), "PILOT   ");
    assert_eq!(cells(&grid, 0, 8, 17), "STOPPED   ");
    assert_eq!(cells(&grid, 0, 18, 29), "start 1     ");
    // The whole strip. Fields that only the door can fill say so or stay empty.
    let row_0 = [
        (0, "PILOT"),
        (8, "STOPPED"),
        (18, "start 1"),
        (30, "no door yet"),
        (79, "no door yet"),
    ];
    assert_eq!(line(&grid, 0), row(&row_0));
    let row_1 = [(0, "no door yet"), (80, "F12 stops everything")];
    assert_eq!(line(&grid, 1), row(&row_1));
}

#[test]
fn running_before_the_door_has_spoken() {
    let mut view = view();
    view.gate(true);
    let grid = drawn(&view, 0);
    assert_eq!(cells(&grid, 0, 0, 7), "PILOT   ");
    assert_eq!(cells(&grid, 0, 8, 17), "RUNNING   ");
    assert_eq!(cells(&grid, 0, 18, 29), "start 1     ");
    let row_0 = [
        (0, "PILOT"),
        (8, "RUNNING"),
        (18, "start 1"),
        (30, "no door yet"),
        (79, "no door yet"),
    ];
    assert_eq!(line(&grid, 0), row(&row_0));
    let row_1 = [(0, "no door yet"), (80, "F12 stops everything")];
    assert_eq!(line(&grid, 1), row(&row_1));

    // And stopped again when the gate closes.
    view.gate(false);
    assert_eq!(cells(&drawn(&view, 0), 0, 8, 17), "STOPPED   ");
}

#[test]
fn start_count_is_the_one_the_kernel_gave() {
    for (starts, text) in [
        (0, "start 0"),
        (1, "start 1"),
        (2, "start 2"),
        (99_999, "start 99999"),
        // Longer than the field: cut, and marked as cut.
        (100_000, "start 1000>"),
        (u64::MAX, "start 1844>"),
    ] {
        let grid = drawn(&View::new(starts, [0; 32]), 0);
        assert_eq!(
            cells(&grid, 0, 18, 29).trim_end(),
            text,
            "start count {starts}"
        );
    }
}

#[test]
fn strip_message_fills_every_field_in_its_columns() {
    let mut view = example().shown();
    let grid = drawn(&view, 100 * SECOND);
    let row_0 = [
        (0, "PILOT"),
        (8, "STOPPED"),
        (18, "start 2"),
        (30, "world 0 running step 12 moment 57 saved 3 s ago"),
        (79, "world 1 paused step 3 moment 4 saved 1 min ago"),
    ];
    assert_eq!(line(&grid, 0), row(&row_0));
    let row_1 = [
        (0, "record 1234-7f3a9c21d0b4e6f8"),
        (32, "waiting 1"),
        (48, "bank 12.34 of 100.00"),
        (80, "F12 stops everything"),
    ];
    assert_eq!(line(&grid, 1), row(&row_1));

    // The state field follows the gate, not the door.
    view.gate(true);
    let grid = drawn(&view, 100 * SECOND);
    assert_eq!(cells(&grid, 0, 8, 17), "RUNNING   ");
    assert_eq!(
        cells(&grid, 0, 30, 78).trim_end(),
        "world 0 running step 12 moment 57 saved 3 s ago"
    );
}

#[test]
fn every_state_of_a_world_has_its_word() {
    for (state, word) in [
        (PAUSED, "paused"),
        (RUNNING, "running"),
        (BROKEN, "broken"),
        // A number without a meaning shows as the number.
        (4, "state 4"),
        (255, "state 255"),
    ] {
        assert_eq!(
            world_field(state, 1, 2, 0),
            format!("world 0 {word} step 1 moment 2 saved 0 s ago")
        );
    }
    // Nothing is in an empty world, whatever the door says about it.
    for age in [0, SINCE_1970] {
        assert_eq!(world_field(EMPTY, 1, 2, age), "world 0 empty");
    }
}

#[test]
fn age_is_cut_down_to_seconds_minutes_hours_or_days() {
    for (age, text) in [
        (0, "0 s"),
        (SECOND - 1, "0 s"),
        (SECOND, "1 s"),
        (59 * SECOND, "59 s"),
        (60 * SECOND, "1 min"),
        (3_599 * SECOND, "59 min"),
        (3_600 * SECOND, "1 h"),
        (172_799 * SECOND, "47 h"),
        (172_800 * SECOND, "2 d"),
        (1_000_000 * SECOND, "11 d"),
    ] {
        assert_eq!(
            world_field(RUNNING, 1, 2, age),
            format!("world 0 running step 1 moment 2 saved {text} ago"),
            "an age of {age} ns"
        );
    }
}

#[test]
fn time_from_the_future_gives_no_age() {
    let strip = Strip {
        worlds: vec![(RUNNING, 1, 2, SINCE_1970 + 5 * SECOND + 1)],
        ..Strip::quiet()
    };
    let grid = drawn(&strip.shown(), 5 * SECOND);
    assert_eq!(
        cells(&grid, 0, 30, 78).trim_end(),
        "world 0 running step 1 moment 2 saved ? ago"
    );
    // The farthest future there is.
    let strip = Strip {
        worlds: vec![(RUNNING, 1, 2, u64::MAX)],
        ..Strip::quiet()
    };
    let grid = drawn(&strip.shown(), 0);
    assert_eq!(
        cells(&grid, 0, 30, 78).trim_end(),
        "world 0 running step 1 moment 2 saved ? ago"
    );
}

#[test]
fn each_clock_is_used_for_its_own_thing() {
    // 75 s after the start, and 8 s on the clock from 1970 after the save.
    // The two numbers have nothing to do with each other on purpose.
    let strip = Strip {
        worlds: vec![(RUNNING, 1, 2, SINCE_1970 + 5 * SECOND)],
        ..Strip::quiet()
    };
    let grid = drawn_at(&strip.shown(), (75 * SECOND, SINCE_1970 + 8 * SECOND));
    // The age of a moment: on the clock from 1970, like `saved_at` (section 11).
    assert_eq!(
        cells(&grid, 0, 30, 78).trim_end(),
        "world 0 running step 1 moment 2 saved 3 s ago"
    );
    // The screen's own clock: the seconds since the start, ending in column 127 (13.1).
    assert!(
        line(&grid, 47).ends_with(" on for 75 s"),
        "{:?}",
        line(&grid, 47)
    );
    // A moment that was saved before this start has an age all the same.
    let grid = drawn_at(&strip.shown(), (0, SINCE_1970 + 3_600 * SECOND));
    assert_eq!(
        cells(&grid, 0, 30, 78).trim_end(),
        "world 0 running step 1 moment 2 saved 59 min ago"
    );
    assert!(
        line(&grid, 47).ends_with(" on for 0 s"),
        "{:?}",
        line(&grid, 47)
    );
}

#[test]
fn step_is_left_out_when_the_text_does_not_fit() {
    // The example of 13.1 fits, with one and with two digits of seconds.
    let full = "world 0 running step 12 moment 57 saved";
    assert_eq!(
        world_field(RUNNING, 12, 57, 3 * SECOND),
        format!("{full} 3 s ago")
    );
    assert_eq!(
        world_field(RUNNING, 12, 57, 13 * SECOND),
        format!("{full} 13 s ago")
    );
    assert_eq!(
        world_field(PAUSED, 99, 999, 3 * SECOND),
        "world 0 paused step 99 moment 999 saved 3 s ago"
    );

    // One digit more does not fit. The step goes, and it stays away from
    // 9 to 10 seconds, although at 9 seconds there would be room.
    let short = "world 0 running moment 45 saved";
    assert_eq!(
        world_field(RUNNING, 123, 45, 9 * SECOND),
        format!("{short} 9 s ago")
    );
    assert_eq!(
        world_field(RUNNING, 123, 45, 10 * SECOND),
        format!("{short} 10 s ago")
    );
    assert_eq!(
        world_field(RUNNING, 100, 100, 0),
        "world 0 running moment 100 saved 0 s ago"
    );

    // The largest numbers still fit without the step, to the last column.
    assert_eq!(
        world_field(RUNNING, u32::MAX, u32::MAX, 59 * SECOND),
        "world 0 running moment 4294967295 saved 59 s ago"
    );
    // What fits in no form is cut and marked as cut.
    assert_eq!(
        world_field(255, u32::MAX, u32::MAX, u64::MAX - 1_000 * SECOND),
        "world 0 state 255 moment 4294967295 saved 21350>"
    );
}

#[test]
fn both_worlds_get_the_same_text_in_their_own_columns() {
    for values in [
        (RUNNING, 12, 57),
        (RUNNING, 123, 45),
        (BROKEN, u32::MAX, u32::MAX),
        (77, 0, 0),
    ] {
        let (state, step, moment) = values;
        let strip = Strip {
            worlds: vec![(state, step, moment, SINCE_1970); 2],
            ..Strip::quiet()
        };
        let grid = drawn(&strip.shown(), 7 * SECOND);
        let world_0 = cells(&grid, 0, 30, 78);
        let world_1 = cells(&grid, 0, 79, 127);
        assert!(world_0.starts_with("world 0 "), "{world_0:?}");
        assert!(world_1.starts_with("world 1 "), "{world_1:?}");
        assert_eq!(world_0[8..], world_1[8..]);
    }
}

#[test]
fn worlds_that_the_door_does_not_name_stay_empty() {
    let none = Strip::quiet().shown();
    let grid = drawn(&none, 0);
    assert_eq!(cells(&grid, 0, 30, 127), " ".repeat(98));

    let one = Strip {
        worlds: vec![(PAUSED, 1, 2, SINCE_1970)],
        ..Strip::quiet()
    };
    let grid = drawn(&one.shown(), 0);
    assert_eq!(
        cells(&grid, 0, 30, 78).trim_end(),
        "world 0 paused step 1 moment 2 saved 0 s ago"
    );
    assert_eq!(cells(&grid, 0, 79, 127), " ".repeat(49));
}

#[test]
fn record_code_is_the_number_and_16_hex_digits() {
    let code = [0x7f, 0x3a, 0x9c, 0x21, 0xd0, 0xb4, 0xe6, 0xf8];
    for (code_no, code, text) in [
        // Records count from 1, so 0 means that the door has none.
        (0, [0; 8], "no record"),
        (0, code, "no record"),
        (1, [0, 0, 0, 0, 0, 0, 0, 1], "record 1-0000000000000001"),
        (1234, code, "record 1234-7f3a9c21d0b4e6f8"),
        (9_999_999, [0xff; 8], "record 9999999-ffffffffffffffff"),
        // Longer than the field: cut, and marked as cut.
        (10_000_000, code, "record 10000000-7f3a9c21d0b4e6>"),
        (u64::MAX, code, "record 18446744073709551615-7f>"),
    ] {
        let strip = Strip {
            code_no,
            code,
            ..Strip::quiet()
        };
        let grid = drawn(&strip.shown(), 0);
        assert_eq!(cells(&grid, 1, 0, 31).trim_end(), text);
    }
}

#[test]
fn waiting_shows_the_count() {
    for waiting in [0, 1, 32, u16::MAX] {
        let strip = Strip {
            waiting,
            ..Strip::quiet()
        };
        let grid = drawn(&strip.shown(), 0);
        assert_eq!(
            cells(&grid, 1, 32, 47).trim_end(),
            format!("waiting {waiting}")
        );
    }
}

#[test]
fn start_count_of_the_door_replaces_the_one_of_the_kernel() {
    let strip = Strip {
        starts: 7,
        ..Strip::quiet()
    };
    let grid = drawn(&strip.shown(), 0);
    assert_eq!(cells(&grid, 0, 18, 29), "start 7     ");
}

#[test]
fn warning_field_shows_the_warning_or_the_stop_key() {
    let older_disk = "THIS DISK IS OLDER THAN THIS PC EXPECTS";
    let other_pc = "THIS DISK WAS LAST USED ON ANOTHER PC";
    let alert = "send 7 may have been sent";
    let field = |older: u8, alert: &str, now: u64| {
        let strip = Strip {
            older,
            alert: alert.as_bytes().to_vec(),
            ..Strip::quiet()
        };
        cells(&drawn(&strip.shown(), now), 1, 80, 127)
            .trim_end()
            .to_string()
    };
    assert_eq!(field(0, "", 0), "F12 stops everything");
    assert_eq!(field(1, "", 0), older_disk);
    assert_eq!(field(2, "", 0), other_pc);
    assert_eq!(field(0, alert, 0), alert);
    // A warning with nothing next to it stands still.
    for seconds in 0..10 {
        assert_eq!(field(1, "", seconds * SECOND), older_disk);
        assert_eq!(field(0, alert, seconds * SECOND), alert);
    }
    // Two warnings and one field: two seconds each, in turn.
    for (now, text) in [
        (0, older_disk),
        (2 * SECOND - 1, older_disk),
        (2 * SECOND, alert),
        (4 * SECOND - 1, alert),
        (4 * SECOND, older_disk),
        (6 * SECOND, alert),
    ] {
        assert_eq!(field(1, alert, now), text, "at {now} ns");
    }
    assert_eq!(field(2, alert, 0), other_pc);
    assert_eq!(field(2, alert, 2 * SECOND), alert);
}

#[test]
fn newer_strip_message_replaces_the_older_one() {
    let mut view = example().shown();
    let newer = Strip {
        code_no: 1235,
        waiting: 0,
        ..example()
    };
    tell(&mut view, &newer.message());
    let grid = drawn(&view, 100 * SECOND);
    assert_eq!(
        cells(&grid, 1, 0, 31).trim_end(),
        "record 1235-7f3a9c21d0b4e6f8"
    );
    assert_eq!(cells(&grid, 1, 32, 47).trim_end(), "waiting 0");
    check_counts(&grid, true, 2, 0, "two good ones");
}

#[test]
fn message_that_cannot_be_read_is_dropped_and_counted() {
    let good = example().message();
    let before = drawn(&view(), 0);
    let mut view = view();
    let mut dropped = 0;
    let mut refuse = |view: &mut View, m: &[u8], what: &str| {
        tell(view, m);
        dropped += 1;
        let grid = drawn(view, 0);
        assert_eq!(line(&grid, 0), line(&before, 0), "{what}: row 0 changed");
        assert_eq!(line(&grid, 1), line(&before, 1), "{what}: row 1 changed");
        assert_eq!(line(&grid, DOOR_ROW), door_line(0, dropped), "{what}");
    };

    // A missing field: every message that ends too early.
    for len in 0..good.len() {
        refuse(&mut view, &good[..len], &format!("the first {len} bytes"));
    }
    // Bytes left over.
    let mut longer = good.clone();
    longer.push(0);
    refuse(&mut view, &longer, "one byte too many");
    // The field `zero` of the head is not zero.
    for at in [2, 3] {
        let mut odd = good.clone();
        odd[at] = 1;
        refuse(&mut view, &odd, "zero is not zero");
    }
    // A kind that is not STRIP. Those of the door that are not built yet
    // (CARD, GOOK, SAID, PLACE) are dropped too, and a PAGE with these fields.
    use abi::kinds::screen::{CARD, GOOK, PAGE, PLACE, RELEASE, SAID};
    for kind in [0, PAGE, CARD, GOOK, SAID, PLACE, RELEASE, 0x0101, 0xFFFF] {
        let mut other = good.clone();
        other[..2].copy_from_slice(&kind.to_le_bytes());
        refuse(&mut view, &other, &format!("kind {kind:#06x}"));
        refuse(
            &mut view,
            &rt::Put::new(kind, 0).done(),
            &format!("empty kind {kind:#06x}"),
        );
    }
    // An `older` that section 9.5 does not know.
    for older in [3, 4, 255] {
        let odd = Strip { older, ..example() };
        refuse(&mut view, &odd.message(), "older out of range");
    }
    // More worlds than the strip has room for.
    let crowded = Strip {
        worlds: vec![(RUNNING, 1, 1, 0); 3],
        ..example()
    };
    refuse(&mut view, &crowded.message(), "three worlds");
    // A text that claims to be longer than the message.
    let mut lying = Strip {
        totals: Vec::new(),
        alert: Vec::new(),
        ..example()
    }
    .message();
    let at = lying.len() - 8;
    lying[at..at + 4].copy_from_slice(&5u32.to_le_bytes());
    refuse(&mut view, &lying, "a text longer than the message");

    // After all that a good message is still read.
    tell(&mut view, &good);
    let grid = drawn(&view, 100 * SECOND);
    assert_eq!(cells(&grid, 0, 18, 29), "start 2     ");
    check_counts(&grid, true, 1, dropped, "after a good one");
    // And a bad one after it leaves the good one on the screen.
    tell(&mut view, &good[..good.len() - 1]);
    let after = drawn(&view, 100 * SECOND);
    assert_eq!(line(&after, 0), line(&grid, 0));
    assert_eq!(line(&after, 1), line(&grid, 1));
    check_counts(&after, true, 1, dropped + 1, "after one more bad one");
}

#[test]
fn last_column_of_every_field_stays_empty() {
    // The longest values in every field, so that each one is cut.
    let strip = Strip {
        starts: u64::MAX,
        older: 0,
        code_no: u64::MAX,
        code: [0xff; 8],
        waiting: u16::MAX,
        worlds: vec![(255, u32::MAX, u32::MAX, 0); 2],
        totals: vec![b'T'; 300],
        alert: vec![b'A'; 300],
    };
    let grid = drawn_at(&strip.shown(), (u64::MAX, u64::MAX));
    assert_eq!(cells(&grid, 0, 18, 29), "start 1844> ");
    assert_eq!(cells(&grid, 1, 48, 79), format!("{}> ", "T".repeat(30)));
    assert_eq!(cells(&grid, 1, 80, 127), format!("{}> ", "A".repeat(46)));
    // The last column of each field of the table in 13.1.
    for (row, column) in [(0, 7), (0, 17), (0, 29), (0, 78), (0, 127)] {
        assert_eq!(grid[row][column], b' ', "row {row}, column {column}");
    }
    for (row, column) in [(1, 31), (1, 47), (1, 79), (1, 127)] {
        assert_eq!(grid[row][column], b' ', "row {row}, column {column}");
    }
}
