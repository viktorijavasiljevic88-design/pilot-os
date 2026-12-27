//! The view Steps in its simplest form (section 13.1): rows 2 to 46 show the
//! newest steps, as the door sends them in PAGE.

mod common;

use common::*;

/// What the door sends for one step (floor/door, `Line::shown`).
const STEP: &[u8] = b"step 12    moment 57    exit 0         run id -u";

#[test]
fn the_first_strip_asks_for_the_steps_once() {
    let mut view = view();
    let mut out = Vec::new();
    // Before there is a door, nothing is asked: a PAGE alone, or a bad STRIP.
    view.msg(&page(&[]), &mut out);
    view.msg(&Strip::quiet().message()[1..], &mut out);
    assert_eq!(out, []);
    view.msg(&Strip::quiet().message(), &mut out);
    assert_eq!(out, [show()]);
    view.msg(&Strip::quiet().message(), &mut out);
    view.msg(&page(&[(0, 57, STEP)]), &mut out);
    assert_eq!(out.len(), 1);
}

#[test]
fn without_a_door_the_text_of_the_first_slice_stays() {
    let mut view = view();
    tell(&mut view, &page(&[(0, 57, STEP)]));
    let grid = drawn(&view, 0);
    assert!(line(&grid, 3).contains("Waiting for the door"));
    assert_eq!(line(&grid, 16), door_line(1, 0));
}

#[test]
fn the_newest_line_comes_first_and_45_lines_fit() {
    let mut view = Strip::quiet().shown();
    // Until the first page is there, the screen does not say that there are no steps.
    let grid = drawn(&view, 0);
    assert_eq!(line(&grid, 2).trim_end(), "  The steps are being read.");
    tell(&mut view, &page(&[]));
    let grid = drawn(&view, 0);
    assert_eq!(
        line(&grid, 2).trim_end(),
        "  Steps: none yet. Nothing was done in the worlds of this PC."
    );
    assert!(line(&grid, 4).contains("bench/bridge.py"));

    let texts: Vec<String> = (0..50).map(|n| format!("step {}", 50 - n)).collect();
    let lines: Vec<(u8, u32, &[u8])> = texts.iter().map(|text| (0, 1, text.as_bytes())).collect();
    tell(&mut view, &page(&lines));
    let grid = drawn(&view, 0);
    for row in 2..=46 {
        assert_eq!(line(&grid, row).trim_end(), format!("  step {}", 52 - row));
    }
    assert!(line(&grid, 47).starts_with("G = go   F12 = stop everything"));
    // A newer page replaces the older one, also when it is shorter.
    tell(&mut view, &page(&[(0, 57, STEP)]));
    let grid = drawn(&view, 0);
    assert_eq!(
        line(&grid, 2).trim_end(),
        format!("  {}", String::from_utf8_lossy(STEP))
    );
    for row in 3..=46 {
        assert_eq!(line(&grid, row).trim_end(), "");
    }
}

/// A PC that cannot use its disk does not know what was done. It may not say "nothing".
#[test]
fn without_a_record_the_screen_does_not_say_that_there_are_no_steps() {
    let mut strip = Strip::quiet();
    strip.alert = b"THE RECORD IS DAMAGED AT BLOCK 20".to_vec();
    let mut view = strip.shown();
    for _ in 0..2 {
        let grid = drawn(&view, 0);
        assert!(line(&grid, 2).starts_with("  This PC has no record that it can use."));
        assert!(line(&grid, 5).contains("tools/check.py"));
        for row in 2..=46 {
            assert!(!line(&grid, row).contains("Nothing was done"));
        }
        // The door sends an empty page. It changes nothing.
        tell(&mut view, &page(&[]));
    }
}

/// The command of a step comes from an agent.
#[test]
fn a_command_cannot_hide_or_fake_anything() {
    let mut view = Strip::quiet().shown();
    let long = [b"x".repeat(300), b"END".to_vec()].concat();
    tell(
        &mut view,
        &page(&[
            (0, 1, b"run echo \x1b[2J\n\\x41"),
            (0, 2, &long),
            (1, 3, b"run id"),
        ]),
    );
    let grid = drawn(&view, 0);
    assert_eq!(
        line(&grid, 2).trim_end(),
        "  run echo \\x1b[2J\\x0a\\x5cx41"
    );
    assert_eq!(line(&grid, 3), format!("  {}>", "x".repeat(125)));
    assert_eq!(line(&grid, 4).trim_end(), "  world 1: run id");
}

#[test]
fn a_page_that_cannot_be_read_is_dropped_and_changes_nothing() {
    let mut view = Strip::quiet().shown();
    tell(&mut view, &page(&[(0, 57, STEP)]));
    let before = line(&drawn(&view, 0), 2);
    let good = page(&[(0, 1, b"other")]);
    let mut bad: Vec<Vec<u8>> = (0..good.len()).map(|len| good[..len].to_vec()).collect();
    bad.push([&good[..], &[0]].concat()); // one byte too many
    let mut other_view = good.clone();
    other_view[8] = 2; // the view Waiting is not built
    bad.push(other_view);
    let mut lying = good.clone();
    lying[17..19].copy_from_slice(&u16::MAX.to_le_bytes()); // more lines than there are
    bad.push(lying);
    for m in &bad {
        tell(&mut view, m);
    }
    let grid = drawn(&view, 0);
    assert_eq!(line(&grid, 2), before);
    check_counts(&grid, true, 2, bad.len() as u32, "bad pages");
}
