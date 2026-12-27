//! The four views as lists (contract, 13.1): the lines that the door sends in
//! PAGE, the chosen one, and what the keys do with it.

mod common;
#[path = "../../../crates/abi/tests/dice/mod.rs"]
mod dice;

use abi::kinds::screen::{BACKTO, CLEAR, SAID};
use common::*;
use dice::Dice;
use rt::Put;

/// What the door sends for one step (floor/door, `Line::shown`).
const STEP: &[u8] = b"step 12    moment 57    exit 0         run id -u";

/// A view after its first STRIP, with this page of steps.
fn with_steps(lines: &[Line]) -> View {
    let mut view = Strip::quiet().shown();
    tell(&mut view, &page(lines));
    view
}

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
fn without_a_door_the_screen_says_so() {
    let mut view = view();
    tell(&mut view, &page(&[(0, 57, STEP)]));
    let grid = drawn(&view, 0);
    assert!(line(&grid, 4).starts_with("  Waiting for the door. "));
    assert_eq!(rows(&grid, 2, 3), ["", ""]);
    check_dropped(&grid, 0, "a good page");
}

#[test]
fn the_newest_line_comes_first_and_42_lines_fit() {
    let mut view = Strip::quiet().shown();
    // Until the first page is there, the screen does not say that there are no steps.
    let tabs = " [1 Steps]   2 Waiting    3 Places    4 Record";
    assert_eq!(
        rows(&drawn(&view, 0), 2, 5),
        [tabs, "", "  The door is asked.", ""]
    );
    tell(&mut view, &page(&[]));
    let grid = drawn(&view, 0);
    let wanted = "  Nothing yet. No step was done in the worlds of this PC.";
    assert_eq!(rows(&grid, 2, 5), [tabs, "", wanted, ""]);
    assert!(line(&grid, 6).contains("bench/bridge.py"));

    let texts: Vec<String> = (0..50).map(|n| format!("step {}", 50 - n)).collect();
    let lines: Vec<Line> = texts.iter().map(|text| (0, 1, text.as_bytes())).collect();
    tell(&mut view, &page(&lines));
    let grid = drawn(&view, 0);
    assert_eq!(
        rows(&grid, 2, 4),
        [&format!("{tabs:<64}line 1 of 50"), "", "> step 50"]
    );
    for row in 5..=45 {
        assert_eq!(line(&grid, row).trim_end(), format!("  step {}", 54 - row));
    }
    assert_eq!(line(&grid, 46).trim_end(), "");
    let keys = "G = go   F12 = stop everything   Enter = the whole line   B = back to it   C = clear what was read ";
    assert!(line(&grid, 47).starts_with(keys));
    // A newer page replaces the older one, also when it is shorter.
    tell(&mut view, &page(&[(0, 57, STEP)]));
    let grid = drawn(&view, 0);
    let mut wanted = vec![format!("{tabs:<64}line 1 of 1"), String::new()];
    wanted.push(format!("> {}", String::from_utf8_lossy(STEP)));
    wanted.resize(45, String::new());
    assert_eq!(rows(&grid, 2, 46), wanted);
}

/// A PC that cannot use its disk does not know what was done. It may not say "nothing".
#[test]
fn without_a_record_the_screen_does_not_say_that_there_are_no_steps() {
    let mut strip = Strip::quiet();
    strip.alert = b"THE RECORD IS DAMAGED AT BLOCK 20".to_vec();
    let mut view = strip.shown();
    for _ in 0..2 {
        let grid = drawn(&view, 0);
        assert!(line(&grid, 4).starts_with("  This PC has no record that it can use."));
        assert!(line(&grid, 7).contains("tools/check.py"));
        assert!(
            rows(&grid, 2, 46)
                .iter()
                .all(|row| !row.contains("Nothing yet"))
        );
        // The door sends an empty page. It changes nothing.
        tell(&mut view, &page(&[]));
    }
}

/// The command of a step comes from an agent.
#[test]
fn a_command_cannot_hide_or_fake_anything() {
    let long = [b"x".repeat(300), b"END".to_vec()].concat();
    let mut view = with_steps(&[
        (0, 1, b"run echo \x1b[2J\n\\x41"),
        (0, 2, &long),
        (1, 3, b"run id "),
        (255, 3, b"a place"),
    ]);
    let grid = drawn(&view, 0);
    let wanted = [
        "> run echo \\x1b[2J\\x0a\\x5cx41".to_string(),
        format!("  {}>", "x".repeat(125)),
        "  world 1: run id".to_string(),
        "  a place".to_string(),
    ];
    assert_eq!(rows(&grid, 4, 7), wanted);
    // Enter shows the whole line: a row that goes on ends with a backslash.
    let full = |view: &mut View, down: usize| {
        for _ in 0..down {
            assert_eq!(press(view, ARROW_DOWN), []);
        }
        assert_eq!(press(view, ENTER), []);
        let grid = drawn(view, 0);
        assert!(line(&grid, 47).contains("   Esc = back to the list "));
        assert_eq!(rows(&grid, 2, 3), ["", ""]);
        // Only Esc closes it, and then the list is there again.
        assert_eq!(
            press(view, &[ENTER, ARROW_DOWN, &codes("1bck")].concat()),
            []
        );
        assert_eq!(rows(&drawn(view, 0), 4, 46), rows(&grid, 4, 46));
        assert_eq!(press(view, ESC), [show()]);
        let there: Vec<String> = rows(&grid, 4, 46);
        there
            .into_iter()
            .take_while(|row| !row.is_empty())
            .collect::<Vec<_>>()
    };
    let part = "x".repeat(123);
    let wanted = [
        format!("  {part}\\"),
        format!("  {part}\\"),
        format!("  {}END", "x".repeat(54)),
    ];
    assert_eq!(full(&mut view, 1), wanted);
    // A space at the end is seen.
    assert_eq!(full(&mut view, 1), ["  world 1: run id\\x20"]);
}

#[test]
fn a_page_that_cannot_be_read_is_dropped_and_changes_nothing() {
    let mut view = with_steps(&[(0, 57, STEP)]);
    let before = rows(&drawn(&view, 0), 2, 45);
    let good = page(&[(0, 1, b"other")]);
    let mut bad: Vec<Vec<u8>> = (0..good.len()).map(|len| good[..len].to_vec()).collect();
    bad.push([&good[..], &[0]].concat()); // one byte too many
    let mut lying = good.clone();
    lying[17..19].copy_from_slice(&u16::MAX.to_le_bytes()); // more lines than there are
    bad.push(lying);
    for m in &bad {
        tell(&mut view, m);
    }
    let grid = drawn(&view, 0);
    assert_eq!(rows(&grid, 2, 45), before);
    check_dropped(&grid, bad.len() as u32, "bad pages");
    // A page of another view, or another page of this one, was asked for
    // before the owner has moved on. It is no mistake, and it changes nothing.
    for (view_no, first) in [(2, 0), (3, 0), (4, 0), (1, 42), (0, 0), (5, 0)] {
        tell(&mut view, &page_of(view_no, first, 1, &[(0, 1, b"late")]));
    }
    let grid = drawn(&view, 0);
    assert_eq!(rows(&grid, 2, 45), before);
    check_dropped(&grid, bad.len() as u32, "late pages");
}

#[test]
fn the_keys_1_to_4_show_the_four_views() {
    let mut view = with_steps(&[(0, 57, STEP)]);
    let views = [
        (
            2,
            "  1 Steps   [2 Waiting]   3 Places    4 Record",
            "  Nothing waits for you.",
        ),
        (
            3,
            "  1 Steps    2 Waiting   [3 Places]   4 Record",
            "  This PC knows no places.",
        ),
        (
            4,
            "  1 Steps    2 Waiting    3 Places   [4 Record]",
            "  Nothing yet.",
        ),
        (
            1,
            " [1 Steps]   2 Waiting    3 Places    4 Record",
            "  Nothing yet.",
        ),
    ];
    for (number, tabs, empty) in views {
        assert_eq!(
            press(&mut view, &codes(&number.to_string())),
            [show_of(number, 0, 0)]
        );
        let grid = drawn(&view, 0);
        assert_eq!(rows(&grid, 2, 4), [tabs, "", "  The door is asked."]);
        tell(&mut view, &page_of(number, 0, 0, &[]));
        assert!(
            line(&drawn(&view, 0), 4).starts_with(empty),
            "view {number}"
        );
        tell(&mut view, &page_of(number, 0, 1, &[(255, 1, b"a line")]));
        assert_eq!(line(&drawn(&view, 0), 4).trim_end(), "> a line");
    }
}

/// A door with `total` lines. It answers each SHOW with the page that was asked for.
struct PlayedDoor {
    view: u8,
    total: u32,
}

impl PlayedDoor {
    fn page(&self, first: u32) -> Vec<u8> {
        let last = self.total.min(first.saturating_add(42));
        let texts: Vec<String> = (first..last).map(|n| format!("line number {n}")).collect();
        let lines: Vec<Line> = (first..)
            .zip(&texts)
            .map(|(n, text)| (0, n, text.as_bytes()))
            .collect();
        page_of(self.view, first, self.total, &lines)
    }
}

/// The chosen line: its row, its text, and what row 2 says.
fn chosen(view: &View) -> Option<(String, String)> {
    let grid = drawn(view, 0);
    let mut found = (4..=45).filter(|row| grid[*row][0] == b'>');
    let row = found.next()?;
    assert_eq!(found.next(), None, "two lines are chosen");
    let words = |text: String| text.trim().to_string();
    Some((
        words(cells(&grid, row, 2, 127)),
        words(cells(&grid, 2, 64, 127)),
    ))
}

#[test]
fn moving_through_long_lists() {
    let mut dice = Dice::new("moving_through_long_lists", 1);
    for total in [0u32, 1, 2, 41, 42, 43, 84, 85, 100, 1_000] {
        let door = PlayedDoor { view: 1, total };
        let mut view = Strip::quiet().shown();
        tell(&mut view, &door.page(0));
        let (mut at, last) = (0u32, total.saturating_sub(1));
        for _ in 0..300 {
            let (codes, to) = match dice.below(8) {
                0..=1 => (ARROW_UP, at.saturating_sub(1)),
                2..=3 => (ARROW_DOWN, at + 1),
                4 => (PAGE_UP, at.saturating_sub(42)),
                5 => (PAGE_DOWN, at + 42),
                6 => (HOME, 0),
                _ => (END, last),
            };
            let to = to.min(last);
            let asked = press(&mut view, codes);
            let first = to / 42 * 42;
            if first == at / 42 * 42 {
                assert_eq!(asked, []);
            } else {
                assert_eq!(asked, [show_of(1, first, 0)]);
                // The page that was asked for has not come: nothing can be done with a line.
                let none = press(&mut view, &[ENTER, &codes_of("b")].concat());
                assert_eq!(none, []);
                assert!(!line(&drawn(&view, 0), 47).contains("Esc"));
                assert_eq!(chosen(&view), None);
                tell(&mut view, &door.page(first));
            }
            at = to;
            let wanted = (total > 0).then(|| {
                (
                    format!("line number {at}"),
                    format!("line {} of {total}", at + 1),
                )
            });
            assert_eq!(chosen(&view), wanted);
        }
    }
}

fn codes_of(text: &str) -> Vec<u8> {
    common::codes(text)
}

/// New lines come on top while the owner reads. What was chosen stays chosen;
/// as long as nothing is chosen, the newest line is.
#[test]
fn a_chosen_line_stays_when_new_lines_come() {
    let mut view = with_steps(&[(0, 2, b"b"), (0, 1, b"a")]);
    tell(
        &mut view,
        &page(&[(0, 3, b"c"), (0, 2, b"b"), (0, 1, b"a")]),
    );
    assert_eq!(chosen(&view).unwrap().0, "c");
    press(&mut view, ARROW_DOWN);
    assert_eq!(chosen(&view).unwrap(), ("b".into(), "line 2 of 3".into()));
    tell(
        &mut view,
        &page(&[(1, 9, b"x"), (0, 3, b"c"), (0, 2, b"b"), (0, 1, b"a")]),
    );
    assert_eq!(chosen(&view).unwrap(), ("b".into(), "line 3 of 4".into()));
    // It is gone: another line is chosen, and never one that is not there.
    tell(&mut view, &page(&[(0, 1, b"a")]));
    assert_eq!(chosen(&view).unwrap(), ("a".into(), "line 1 of 1".into()));
    tell(&mut view, &page(&[]));
    assert_eq!(chosen(&view), None);
}

/// B on a step asks once, and Enter says yes (13.1).
#[test]
fn b_puts_a_world_back_after_a_question() {
    let running = (
        0,
        u32::MAX,
        &b"step 3     -            running        run sleep 9"[..],
    );
    let mut view = with_steps(&[running, (1, 57, STEP)]);
    // A step that has not ended has no moment.
    assert_eq!(press(&mut view, &codes("b")), []);
    assert_eq!(line(&drawn(&view, 0), 46).trim_end(), "");
    press(&mut view, ARROW_DOWN);
    for yes in [false, true] {
        assert_eq!(press(&mut view, &codes("b")), []);
        let grid = drawn(&view, 0);
        assert_eq!(
            line(&grid, 46).trim_end(),
            "  World 1 back to moment 57? What it did after that is undone. What has left does not come back."
        );
        assert!(line(&grid, 47).contains("   Enter = yes   Esc = no "));
        // The list stands above it. A key that is held down is no yes, and no other key is an answer.
        assert_eq!(chosen(&view).unwrap().1, "line 2 of 2");
        assert_eq!(press(&mut view, &[0x30; 50]), []);
        assert_eq!(
            press(&mut view, &[&codes("bBcn1234y "), ARROW_UP, END].concat()),
            []
        );
        assert_eq!(chosen(&view).unwrap().1, "line 2 of 2");
        let end = press(&mut view, if yes { ENTER } else { ESC });
        let m = Do::Msg(Put::new(BACKTO, 0).u8(1).u32(57).done());
        assert_eq!(end, if yes { vec![m, show()] } else { vec![show()] });
        assert_eq!(line(&drawn(&view, 0), 46).trim_end(), "");
        // It was an answer to one question.
        assert_eq!(press(&mut view, ESC), []);
    }
    // In the other views B means nothing.
    for number in ["2", "3", "4"] {
        press(&mut view, &codes(number));
        tell(
            &mut view,
            &page_of(number.parse().unwrap(), 0, 1, &[(0, 57, STEP)]),
        );
        assert_eq!(press(&mut view, &codes("b")), []);
        assert_eq!(line(&drawn(&view, 0), 46).trim_end(), "", "view {number}");
    }
}

#[test]
fn c_clears_the_label_after_a_question() {
    for number in 1..=4 {
        let mut view = Strip::quiet().shown();
        press(&mut view, &codes(&number.to_string()));
        assert_eq!(press(&mut view, &codes("c")), []);
        let question = "  Forget what has been read? What was held only because of it may then leave by the rules.";
        assert_eq!(line(&drawn(&view, 0), 46).trim_end(), question);
        assert_eq!(press(&mut view, &codes("cC")), []);
        assert_eq!(press(&mut view, ESC), [show_of(number, 0, 0)]);
        press(&mut view, &codes("C"));
        let yes = [Do::Msg(Put::new(CLEAR, 0).done()), show_of(number, 0, 0)];
        assert_eq!(press(&mut view, ENTER), yes);
    }
}

/// SAID: what the door has to say stands in row 46 until the next key.
#[test]
fn what_the_door_says_stands_there_until_the_next_key() {
    let said = |text: &[u8]| Put::new(SAID, 0).str(text).done();
    let mut view = with_steps(&[(0, 57, STEP)]);
    tell(&mut view, &said(b"send 7 is dropped"));
    tell(&mut view, &said(b"send 8 may go\n"));
    assert_eq!(
        line(&drawn(&view, 0), 46).trim_end(),
        "  send 8 may go\\x0a"
    );
    // A key going up and Shift alone are no keys.
    press(&mut view, &[LEFT_SHIFT, LEFT_SHIFT | UP, 0x9C]);
    assert_eq!(
        line(&drawn(&view, 0), 46).trim_end(),
        "  send 8 may go\\x0a"
    );
    press(&mut view, ARROW_DOWN);
    assert_eq!(line(&drawn(&view, 0), 46).trim_end(), "");
    // A message that cannot be read: it is counted behind that.
    tell(&mut view, &said(b"x")[..12]);
    check_dropped(&drawn(&view, 0), 1, "a bad one");
    tell(&mut view, &said(b"x"));
    assert_eq!(line(&drawn(&view, 0), 46).trim_end(), "  x");
}
