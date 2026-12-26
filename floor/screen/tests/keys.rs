//! The keyboard table (scan code set 1, US layout), and what the view does
//! with a key: G while stopped asks the door, nothing else does anything yet.

mod common;
#[path = "../../../crates/abi/tests/dice/mod.rs"]
mod dice;

use abi::kinds::screen::{GOOK, WANTGO};
use common::*;
use dice::Dice;
use rt::Put;
use screen::keys::{Key, Keyboard};

// The codes of the keys that the tests press.
const G: u8 = 0x22;
const LEFT_SHIFT: u8 = 0x2A;
const RIGHT_SHIFT: u8 = 0x36;
const CAPS_LOCK: u8 = 0x3A;
const F12: u8 = 0x58;
/// A key going up sends its code plus this.
const UP: u8 = 0x80;

/// The US layout, written down a second time for the test: the code of each
/// character key, its character, and its character with Shift.
const LAYOUT: &[(u8, char, char)] = &[
    (0x02, '1', '!'),
    (0x03, '2', '@'),
    (0x04, '3', '#'),
    (0x05, '4', '$'),
    (0x06, '5', '%'),
    (0x07, '6', '^'),
    (0x08, '7', '&'),
    (0x09, '8', '*'),
    (0x0A, '9', '('),
    (0x0B, '0', ')'),
    (0x0C, '-', '_'),
    (0x0D, '=', '+'),
    (0x10, 'q', 'Q'),
    (0x11, 'w', 'W'),
    (0x12, 'e', 'E'),
    (0x13, 'r', 'R'),
    (0x14, 't', 'T'),
    (0x15, 'y', 'Y'),
    (0x16, 'u', 'U'),
    (0x17, 'i', 'I'),
    (0x18, 'o', 'O'),
    (0x19, 'p', 'P'),
    (0x1A, '[', '{'),
    (0x1B, ']', '}'),
    (0x1E, 'a', 'A'),
    (0x1F, 's', 'S'),
    (0x20, 'd', 'D'),
    (0x21, 'f', 'F'),
    (0x22, 'g', 'G'),
    (0x23, 'h', 'H'),
    (0x24, 'j', 'J'),
    (0x25, 'k', 'K'),
    (0x26, 'l', 'L'),
    (0x27, ';', ':'),
    (0x28, '\'', '"'),
    (0x29, '`', '~'),
    (0x2B, '\\', '|'),
    (0x2C, 'z', 'Z'),
    (0x2D, 'x', 'X'),
    (0x2E, 'c', 'C'),
    (0x2F, 'v', 'V'),
    (0x30, 'b', 'B'),
    (0x31, 'n', 'N'),
    (0x32, 'm', 'M'),
    (0x33, ',', '<'),
    (0x34, '.', '>'),
    (0x35, '/', '?'),
    (0x39, ' ', ' '),
];

/// The keys that are not characters: code, with 0xE0 before it or not, key.
const OTHERS: &[(u8, bool, Key)] = &[
    (0x01, false, Key::Esc),
    (0x0E, false, Key::Backspace),
    (0x0F, false, Key::Tab),
    (0x1C, false, Key::Enter),
    (0x1C, true, Key::Enter), // on the number block
    (0x47, true, Key::Home),
    (0x48, true, Key::Up),
    (0x49, true, Key::PageUp),
    (0x4B, true, Key::Left),
    (0x4D, true, Key::Right),
    (0x4F, true, Key::End),
    (0x50, true, Key::Down),
    (0x51, true, Key::PageDown),
    (0x52, true, Key::Insert),
    (0x53, true, Key::Delete),
    (0x3B, false, Key::F(1)),
    (0x3C, false, Key::F(2)),
    (0x3D, false, Key::F(3)),
    (0x3E, false, Key::F(4)),
    (0x3F, false, Key::F(5)),
    (0x40, false, Key::F(6)),
    (0x41, false, Key::F(7)),
    (0x42, false, Key::F(8)),
    (0x43, false, Key::F(9)),
    (0x44, false, Key::F(10)),
    (0x57, false, Key::F(11)),
    (0x58, false, Key::F(12)),
    // The number block: its signs work, whatever Num Lock says.
    (0x35, true, Key::Char(b'/')),
    (0x37, false, Key::Char(b'*')),
    (0x4A, false, Key::Char(b'-')),
    (0x4E, false, Key::Char(b'+')),
];

/// Feeds codes to a keyboard and gives the keys that came out.
fn typed(keyboard: &mut Keyboard, codes: &[u8]) -> Vec<Key> {
    codes
        .iter()
        .filter_map(|code| keyboard.code(*code))
        .collect()
}

#[test]
fn every_character_key_gives_its_character() {
    let mut keyboard = Keyboard::new();
    for &(code, plain, shifted) in LAYOUT {
        assert_eq!(
            typed(&mut keyboard, &[code, code | UP]),
            [Key::Char(plain as u8)],
            "code {code:#04x}"
        );
        for shift in [LEFT_SHIFT, RIGHT_SHIFT] {
            assert_eq!(
                typed(&mut keyboard, &[shift, code, code | UP, shift | UP]),
                [Key::Char(shifted as u8)],
                "code {code:#04x} with Shift"
            );
        }
    }
}

#[test]
fn other_keys_give_their_key() {
    let mut keyboard = Keyboard::new();
    for &(code, extended, key) in OTHERS {
        let codes: &[u8] = if extended {
            &[0xE0, code, 0xE0, code | UP]
        } else {
            &[code, code | UP]
        };
        assert_eq!(
            typed(&mut keyboard, codes),
            [key],
            "code {code:#04x}, extended {extended}"
        );
        // Shift does not change these keys.
        assert_eq!(typed(&mut keyboard, &[LEFT_SHIFT]), []);
        assert_eq!(
            typed(&mut keyboard, codes),
            [key],
            "code {code:#04x} with Shift"
        );
        assert_eq!(typed(&mut keyboard, &[LEFT_SHIFT | UP]), []);
    }
}

#[test]
fn codes_outside_the_table_give_nothing() {
    let known = |code: u8, extended: bool| {
        (!extended && LAYOUT.iter().any(|(c, _, _)| *c == code))
            || OTHERS.iter().any(|(c, e, _)| *c == code && *e == extended)
    };
    for code in 0..=255u8 {
        // 0xE0 and 0xE1 only announce more codes.
        if code == 0xE0 || code == 0xE1 {
            continue;
        }
        for extended in [false, true] {
            let mut keyboard = Keyboard::new();
            let codes: &[u8] = if extended { &[0xE0, code] } else { &[code] };
            let keys = typed(&mut keyboard, codes);
            assert_eq!(
                !keys.is_empty(),
                known(code, extended),
                "code {code:#04x}, extended {extended}: {keys:?}"
            );
        }
    }
}

#[test]
fn key_going_up_gives_nothing() {
    let mut keyboard = Keyboard::new();
    for code in 0x80..=0xFFu8 {
        if code == 0xE0 || code == 0xE1 {
            continue;
        }
        assert_eq!(typed(&mut keyboard, &[code]), [], "code {code:#04x}");
        assert_eq!(
            typed(&mut keyboard, &[0xE0, code]),
            [],
            "code 0xe0 {code:#04x}"
        );
    }
    // And the keyboard is as it was.
    assert_eq!(typed(&mut keyboard, &[G]), [Key::Char(b'g')]);
}

#[test]
fn shift_holds_while_one_shift_key_is_down() {
    let mut keyboard = Keyboard::new();
    let codes = [
        LEFT_SHIFT,
        G,
        RIGHT_SHIFT,
        G,
        LEFT_SHIFT | UP,
        G,
        RIGHT_SHIFT | UP,
        G,
    ];
    let g = Key::Char(b'g');
    let big_g = Key::Char(b'G');
    assert_eq!(typed(&mut keyboard, &codes), [big_g, big_g, big_g, g]);
}

#[test]
fn caps_lock_turns_letters_round_and_nothing_else() {
    let mut keyboard = Keyboard::new();
    let one = 0x02;
    assert_eq!(typed(&mut keyboard, &[CAPS_LOCK, CAPS_LOCK | UP]), []);
    assert_eq!(
        typed(&mut keyboard, &[G, one]),
        [Key::Char(b'G'), Key::Char(b'1')]
    );
    // With Shift a letter is small again, and a digit gives its sign.
    assert_eq!(
        typed(&mut keyboard, &[LEFT_SHIFT, G, one, LEFT_SHIFT | UP]),
        [Key::Char(b'g'), Key::Char(b'!')]
    );
    // A key that is held sends its code again and again. Caps Lock still
    // changes only once: off after four codes, and on after two more.
    let held = [CAPS_LOCK, CAPS_LOCK, CAPS_LOCK, CAPS_LOCK, CAPS_LOCK | UP];
    assert_eq!(typed(&mut keyboard, &held), []);
    assert_eq!(typed(&mut keyboard, &[G]), [Key::Char(b'g')]);
    let held = [CAPS_LOCK, CAPS_LOCK, CAPS_LOCK | UP];
    assert_eq!(typed(&mut keyboard, &held), []);
    assert_eq!(typed(&mut keyboard, &[G]), [Key::Char(b'G')]);
}

#[test]
fn codes_that_look_like_shift_after_e0_are_not_shift() {
    // A keyboard sends 0xE0 0x2A before some keys, for example Insert.
    let mut keyboard = Keyboard::new();
    assert_eq!(
        typed(&mut keyboard, &[0xE0, 0x2A, 0xE0, 0x52, G]),
        [Key::Insert, Key::Char(b'g')]
    );
    assert_eq!(typed(&mut keyboard, &[0xE0, 0x36, G]), [Key::Char(b'g')]);
    // And 0xE0 0xAA does not let a real Shift key go.
    assert_eq!(
        typed(&mut keyboard, &[LEFT_SHIFT, 0xE0, 0xAA, G]),
        [Key::Char(b'G')]
    );
}

#[test]
fn pause_key_gives_nothing_and_disturbs_nothing() {
    let mut keyboard = Keyboard::new();
    let pause = [0xE1, 0x1D, 0x45, 0xE1, 0x9D, 0xC5];
    assert_eq!(typed(&mut keyboard, &pause), []);
    assert_eq!(typed(&mut keyboard, &[G]), [Key::Char(b'g')]);
    // Its second code is not taken for a key, whatever it is.
    assert_eq!(typed(&mut keyboard, &[0xE1, G, G, G]), [Key::Char(b'g')]);
}

// ---------------------------------------------------------------------------
// What the view does with keys
// ---------------------------------------------------------------------------

/// Gives codes to a view, each with `stops`, and collects what it asks for.
fn pressed(view: &mut View, codes: &[u8], stops: u32) -> Vec<Do> {
    let mut out = Vec::new();
    for code in codes {
        view.key(*code, stops, &mut no_random, &mut out);
    }
    out
}

/// Nothing in the first slice needs random bytes.
fn no_random(_: &mut [u8]) {
    panic!("the view asked for random bytes");
}

/// WANTGO (section 11): the door is to write GO into the record.
fn want_go(stops: u32) -> Do {
    Do::Msg(Put::new(WANTGO, 0).u32(stops).done())
}

/// "G does not open the gate by itself" (13.1): it asks the door.
#[test]
fn g_while_stopped_asks_the_door_with_the_stops_of_that_key() {
    let mut view = view();
    assert_eq!(pressed(&mut view, &[G], 0), [want_go(0)]);
    // The key going up asks for nothing.
    assert_eq!(pressed(&mut view, &[G | UP], 0), []);
    assert_eq!(pressed(&mut view, &[G, G | UP], 7), [want_go(7)]);
    assert_eq!(
        pressed(&mut view, &[G, G | UP], u32::MAX),
        [want_go(u32::MAX)]
    );
    // Capital or small: it is the same key.
    assert_eq!(
        pressed(&mut view, &[LEFT_SHIFT, G, LEFT_SHIFT | UP], 3),
        [want_go(3)]
    );
    assert_eq!(
        pressed(&mut view, &[CAPS_LOCK, CAPS_LOCK | UP, G], 4),
        [want_go(4)]
    );
}

/// "Then `View::msg` gives `Do::Go`" (13.1), with the number of GOOK.
#[test]
fn only_a_good_gook_asks_for_go() {
    let mut view = view();
    let mut asks = |m: Put| {
        let mut out = Vec::new();
        view.msg(&m.done(), &mut out);
        out
    };
    let gook = || Put::new(GOOK, 0);
    assert_eq!(asks(gook().u32(7)), [Do::Go(7)]);
    assert_eq!(asks(gook().u32(0)), [Do::Go(0)]);
    assert_eq!(asks(gook()), []);
    assert_eq!(asks(gook().u32(7).u8(0)), []);
}

#[test]
fn g_while_running_does_nothing() {
    let mut view = view();
    view.gate(true);
    assert_eq!(pressed(&mut view, &[G, G | UP], 0), []);
    // After the gate has closed again, G works again.
    view.gate(false);
    assert_eq!(pressed(&mut view, &[G], 1), [want_go(1)]);
}

#[test]
fn no_other_key_does_anything_yet() {
    for open in [false, true] {
        for code in 0..=255u8 {
            for prefix in [&[][..], &[0xE0], &[LEFT_SHIFT]] {
                let mut view = view();
                view.gate(open);
                assert_eq!(pressed(&mut view, prefix, 5), []);
                let out = pressed(&mut view, &[code], 5);
                let is_g = code == G && prefix != [0xE0] && !open;
                assert_eq!(
                    out,
                    if is_g { vec![want_go(5)] } else { vec![] },
                    "code {code:#04x} after {prefix:?}, gate open: {open}"
                );
            }
        }
    }
}

#[test]
fn f12_code_does_not_change_what_the_view_shows() {
    // The kernel closes the gate on F12 (section 7.1) and the program tells
    // the view with `gate`. The code alone changes nothing.
    let mut view = view();
    view.gate(true);
    assert_eq!(pressed(&mut view, &[F12, F12 | UP], 1), []);
    assert_eq!(cells(&drawn(&view, 0), 0, 8, 17), "RUNNING   ");
    view.gate(false);
    assert_eq!(cells(&drawn(&view, 0), 0, 8, 17), "STOPPED   ");
}

#[test]
fn bottom_row_names_the_keys_that_work() {
    let mut view = view();
    let stopped = line(&drawn(&view, 0), 47);
    assert!(
        stopped.starts_with("G = go   F12 = stop everything "),
        "{stopped:?}"
    );
    view.gate(true);
    let running = line(&drawn(&view, 0), 47);
    assert!(running.starts_with("F12 = stop everything "), "{running:?}");
    assert!(!running.contains("G ="), "{running:?}");
}

#[test]
fn random_codes_ask_only_the_door_and_only_while_stopped() {
    let mut dice = Dice::new("random_codes_ask_only_the_door_and_only_while_stopped", 5);
    let mut view = view();
    // What the test knows about the keyboard: the gate, and whether the next
    // code belongs to a longer one.
    let (mut open, mut extended, mut skip) = (false, false, 0);
    for round in 0..200_000 {
        if dice.one_in(50) {
            open = !open;
            view.gate(open);
        }
        let code = match dice.below(4) {
            0 => G,
            1 => dice.pick(&[0xE0, 0xE1, LEFT_SHIFT, CAPS_LOCK, F12, G | UP]),
            _ => dice.next() as u8,
        };
        let stops = dice.next() as u32;
        let out = pressed(&mut view, &[code], stops);

        let was_extended = std::mem::take(&mut extended);
        let plain = if skip > 0 {
            skip -= 1;
            false
        } else if code == 0xE0 {
            extended = true;
            false
        } else if code == 0xE1 {
            skip = 2;
            false
        } else {
            !was_extended
        };
        let want = if plain && code == G && !open {
            vec![want_go(stops)]
        } else {
            vec![]
        };
        assert_eq!(out, want, "round {round}, code {code:#04x}, open {open}");
    }
}
