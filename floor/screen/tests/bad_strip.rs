//! The broken build `bad_strip` (contract 15.8; test T00, check 2): the strip
//! is not drawn. Rows 0 and 1 stay empty and get no colour of their own.
//!
//! Run with `cargo test -p screen --features bad_strip --test bad_strip`.
//! The tests of the strip in the other files fail with this feature. That is
//! what they are for.
#![cfg(feature = "bad_strip")]

mod common;

use common::*;

#[test]
fn rows_0_and_1_stay_empty() {
    let mut views = vec![view()];
    let mut running = view();
    running.gate(true);
    views.push(running);
    // Also when the door has spoken.
    let strip = Strip {
        code_no: 1234,
        waiting: 1,
        worlds: vec![(RUNNING, 12, 57, 0)],
        totals: b"bank 12.34".to_vec(),
        alert: b"send 7 may have been sent".to_vec(),
        ..Strip::quiet()
    };
    views.push(strip.shown());

    for view in &views {
        for now in [0, 5 * SECOND] {
            let grid = drawn(view, now);
            assert_eq!(line(&grid, 0), " ".repeat(128));
            assert_eq!(line(&grid, 1), " ".repeat(128));
            // The rest of the screen is drawn as always.
            let body = [line(&grid, 2), line(&grid, 3)].concat();
            assert!(body.contains("first slice of Pilot OS") || body.contains("Steps: none yet"));
            assert!(line(&grid, 47).ends_with(" s"));
        }
    }
}

#[test]
fn rows_0_and_1_have_the_colours_of_the_other_rows() {
    use screen::font::colours;
    for open in [false, true] {
        assert_eq!(colours(0, open), colours(2, open));
        assert_eq!(colours(1, open), colours(2, open));
    }
}
