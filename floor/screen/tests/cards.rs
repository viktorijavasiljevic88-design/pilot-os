//! The card of a send that waits (contract, 13.1): what stands on it, that no
//! byte of the request is missing, and that only the right digits, behind the
//! last byte, let it go.

mod common;
#[path = "../../../crates/abi/tests/dice/mod.rs"]
mod dice;

use abi::kinds::screen::{CARD, DROP, RELEASE};
use common::*;
use dice::Dice;
use rt::Put;

const REQUEST: &[u8] =
    b"POST /pay HTTP/1.1\r\nhost: bank.test\r\ncontent-length: 11\r\n\r\namount=2500";

/// What the door says about a send (section 11).
#[derive(Clone)]
struct Card<'a> {
    send: u32,
    world: u8,
    amount: u64,
    before: u64,
    limit: u64,
    key: &'a str,
    read: &'a str,
    request: &'a [u8],
}

impl<'a> Card<'a> {
    fn new(send: u32, request: &'a [u8]) -> Card<'a> {
        Card {
            send,
            world: 0,
            amount: 2_500,
            before: 150,
            limit: 10_000,
            key: "authorization",
            read: "npm, news",
            request,
        }
    }

    fn message(&self) -> Vec<u8> {
        let m = Put::new(CARD, 0)
            .u32(self.send)
            .u16(1)
            .u16(3)
            .u8(self.world);
        let m = m.str(b"bank").str(b"bank.test:443").str(b"has read news");
        let m = m.u64(self.amount).u64(self.before).u64(self.limit);
        let m = m.str(self.key.as_bytes()).str(self.read.as_bytes());
        m.raw(&[self.send as u8; 32]).str(self.request).done()
    }
}

/// The view Waiting with sends 7 and 8. Send 8 is chosen.
fn waiting() -> View {
    let mut view = Strip::quiet().shown();
    press(&mut view, &codes("2"));
    tell(
        &mut view,
        &page_of(2, 0, 2, &[(1, 8, b"send 8"), (0, 7, b"send 7")]),
    );
    view
}

/// Random bytes from the kernel that give these digits.
fn digits_of(number: u32) -> impl FnMut(&mut [u8]) {
    move |to: &mut [u8]| to.copy_from_slice(&number.to_le_bytes())
}

/// The card is on the screen, with these digits.
fn open(card: &Card, digits: u32) -> View {
    let mut view = waiting();
    let at = if card.send == 8 { &[][..] } else { ARROW_DOWN };
    press(&mut view, at);
    let asked = press_with(&mut view, ENTER, &mut digits_of(digits));
    assert_eq!(asked, [show_of(2, 0, card.send)]);
    tell(&mut view, &card.message());
    view
}

fn release(send: u32) -> Vec<Do> {
    let m = Put::new(RELEASE, 0).u32(send).raw(&[send as u8; 32]);
    vec![Do::Msg(m.done()), show_of(2, 0, 0)]
}

#[test]
fn everything_that_the_owner_needs_stands_on_the_card() {
    let mut view = waiting();
    let list = drawn(&view, 0);
    let asked = press_with(
        &mut view,
        &[ARROW_DOWN, ENTER].concat(),
        &mut digits_of(4_821),
    );
    assert_eq!(asked, [show_of(2, 0, 7)]);
    // Until the door has answered, the list stays there.
    assert_eq!(rows(&drawn(&view, 0), 6, 47), rows(&list, 6, 47));
    tell(&mut view, &Card::new(7, REQUEST).message());
    let mut wanted = vec![
        "  Send 7 of world 0 waits for your yes. Card 1 of 3.".to_string(),
        String::new(),
        "  To        bank, bank.test:443".into(),
        "  Why       has read news".into(),
        "  Amount    25.00. In the last 24 hours 1.50 went to this place, with this send 26.50; the limit is 100.00".into(),
        "  Key       authorization".into(),
        "  Has read  npm, news".into(),
        String::new(),
        "  The request, 70 bytes, rows 1 to 5 of 5:".into(),
        "  | POST /pay HTTP/1.1".into(),
        "  | host: bank.test".into(),
        "  | content-length: 11".into(),
        "  |".into(),
        "  | amount=2500".into(),
    ];
    wanted.resize(43, String::new());
    wanted.extend(["  To let it go type 4821:".to_string(), String::new()]);
    let grid = drawn(&view, 0);
    assert_eq!(rows(&grid, 2, 46), wanted);
    let keys = "G = go   F12 = stop everything   arrows, page up and down   N = drop it   Esc = back to the list ";
    assert!(line(&grid, 47).starts_with(keys));

    // A place whose form has no amount, without a key, and nothing was read.
    let plain = Card {
        world: 1,
        amount: 0,
        before: 0,
        limit: 0,
        key: "",
        read: "",
        ..Card::new(8, REQUEST)
    };
    let grid = drawn(&open(&plain, 0), 0);
    assert_eq!(
        line(&grid, 2).trim_end(),
        "  Send 8 of world 1 waits for your yes. Card 1 of 3."
    );
    let wanted = ["  Amount    none", "  Key       none", "  Has read  none"];
    assert_eq!(rows(&grid, 6, 8), wanted);
    // A place without a limit, and the biggest numbers that there are.
    let free = Card {
        amount: 1,
        limit: u64::MAX,
        ..plain
    };
    assert_eq!(
        line(&drawn(&open(&free, 0), 0), 6).trim_end(),
        "  Amount    0.01. In the last 24 hours 0.00 went to this place, with this send 0.01; there is no limit"
    );
    let most = Card {
        amount: u64::MAX,
        before: u64::MAX,
        ..free
    };
    let grid = drawn(&open(&most, 0), 0);
    assert!(line(&grid, 6).starts_with("  Amount    184467440737095516.15. In the last"));
}

#[test]
fn only_the_right_digits_let_it_go() {
    let card = Card::new(7, REQUEST);
    let mut view = open(&card, 4_821);
    let typed = |view: &View| line(&drawn(view, 0), 45).trim_end().to_string();
    assert_eq!(press(&mut view, &codes("48")), []);
    assert_eq!(typed(&view), "  To let it go type 4821: 48");
    // New totals: the owner goes on typing.
    tell(
        &mut view,
        &Card {
            before: 200,
            ..card.clone()
        }
        .message(),
    );
    assert_eq!(typed(&view), "  To let it go type 4821: 48");
    assert_eq!(press(&mut view, &codes("2")), []);
    assert_eq!(press(&mut view, &codes("1")), release(7));
    // The list is there again, and more digits only change the view.
    assert_eq!(chosen_row(&view), Some(5));

    // A wrong digit at any place gives new digits, and typing begins anew.
    for wrong in ["1", "41", "481", "4822"] {
        let mut view = open(&card, 4_821);
        let asked = press_with(&mut view, &codes(wrong), &mut digits_of(93_050_007));
        assert_eq!(asked, [], "{wrong}");
        let text = "  To let it go type 0007: That was a wrong digit. These are new ones.";
        assert_eq!(typed(&view), text);
        assert_eq!(press(&mut view, &codes("0")), []);
        assert_eq!(typed(&view), "  To let it go type 0007: 0");
        assert_eq!(press(&mut view, &codes("007")), release(7));
    }
}

/// The row of the chosen line in a list.
fn chosen_row(view: &View) -> Option<usize> {
    let grid = drawn(view, 0);
    (4..=45).find(|row| grid[*row][0] == b'>')
}

#[test]
fn every_number_of_four_digits_can_come() {
    let mut view = waiting();
    for number in 0..10_000 {
        press_with(
            &mut view,
            ENTER,
            &mut digits_of(number + 10_000 * (number % 7)),
        );
        tell(&mut view, &Card::new(8, REQUEST).message());
        let row = line(&drawn(&view, 0), 45);
        assert_eq!(row.trim_end(), format!("  To let it go type {number:04}:"));
        assert_eq!(
            press(&mut view, &codes(&format!("{number:04}"))),
            release(8)
        );
    }
}

#[test]
fn n_drops_and_esc_leaves_it() {
    for key in ["n", "N"] {
        let mut view = open(&Card::new(8, REQUEST), 1);
        let drop = Do::Msg(Put::new(DROP, 0).u32(8).done());
        assert_eq!(press(&mut view, &codes(key)), [drop, show_of(2, 0, 0)]);
        assert_eq!(chosen_row(&view), Some(4));
    }
    let mut view = open(&Card::new(8, REQUEST), 1);
    assert_eq!(press(&mut view, &[&codes("bck ")[..], ENTER].concat()), []);
    assert_eq!(press(&mut view, ESC), [show_of(2, 0, 0)]);
    assert_eq!(chosen_row(&view), Some(4));
    // The door had sent the card once more before it read that. Now it comes too late.
    let before = drawn(&view, 0);
    tell(&mut view, &Card::new(8, REQUEST).message());
    assert!(drawn(&view, 0) == before);
}

/// The owner has asked for one card after another. Only the last one counts.
#[test]
fn a_card_about_another_send_changes_nothing() {
    let mut view = waiting();
    press_with(&mut view, ENTER, &mut digits_of(1));
    let codes_of_7 = [ARROW_DOWN, ENTER].concat();
    assert_eq!(
        press_with(&mut view, &codes_of_7, &mut digits_of(2)),
        [show_of(2, 0, 7)]
    );
    let before = drawn(&view, 0);
    tell(&mut view, &Card::new(8, REQUEST).message());
    assert!(drawn(&view, 0) == before);
    // A page that was on its way too: the card still comes.
    tell(
        &mut view,
        &page_of(2, 0, 2, &[(1, 8, b"send 8"), (0, 7, b"send 7")]),
    );
    tell(&mut view, &Card::new(7, REQUEST).message());
    assert!(line(&drawn(&view, 0), 2).starts_with("  Send 7 of world 0"));
    // It waits no more, for example because the agent has withdrawn it: the
    // door sends the list, and the card goes. Its digits do nothing any more.
    tell(&mut view, &page_of(2, 0, 1, &[(1, 8, b"send 8")]));
    assert_eq!(chosen_row(&view), Some(4));
    assert_eq!(press(&mut view, &codes("0")), []);
}

/// The request as it stands on the card. This is how the test harness reads
/// it from pictures (contract, 13.1).
fn read_off(view: &mut View) -> Vec<u8> {
    let head = |view: &View| line(&drawn(view, 0), 10).trim_end().to_string();
    let numbers = |text: &str| -> Vec<usize> {
        let words = text.split(|c: char| !c.is_ascii_digit());
        words.filter_map(|word| word.parse().ok()).collect()
    };
    press(view, HOME);
    let mut all: Vec<String> = Vec::new();
    loop {
        let [_, first, last, count] = numbers(&head(view))[..] else {
            panic!("{}", head(view))
        };
        let grid = drawn(view, 0);
        let there = 11..11 + last + 1 - first;
        for (nth, row) in (first..).zip(there.clone()) {
            assert_eq!(&grid[row][..4], b"  | ");
            let text = cells(&grid, row, 4, 127).trim_end().to_string();
            match all.get(nth - 1) {
                Some(known) => assert_eq!(*known, text),
                None => all.push(text),
            }
        }
        assert_eq!(rows(&grid, there.end, 44), vec![""; 45 - there.end]);
        assert_eq!(all.len(), last);
        if last == count {
            break;
        }
        assert_eq!(press(view, PAGE_DOWN), []);
    }
    let bytes = numbers(&head(view))[0];
    let mut request = Vec::new();
    let (mut in_head, mut begins) = (true, true);
    for (nth, row) in all.iter().enumerate() {
        let goes_on = row.ends_with('\\');
        let row = row.strip_suffix('\\').unwrap_or(row);
        let is_empty = row.is_empty() && begins && !goes_on;
        let mut rest = row;
        while let Some(c) = rest.chars().next() {
            let (byte, len) = match rest.strip_prefix("\\x") {
                Some(hex) => (u8::from_str_radix(&hex[..2], 16).unwrap(), 4),
                None => (c as u8, 1),
            };
            request.push(byte);
            rest = &rest[len..];
        }
        // In the head every row that ends stands for a line.
        if in_head && !goes_on && nth + 1 < all.len() || is_empty && in_head {
            request.extend(b"\r\n");
            in_head = !is_empty;
        }
        begins = !goes_on;
    }
    assert_eq!(request.len(), bytes);
    request
}

#[test]
fn every_byte_of_a_request_stands_on_the_card() {
    let mut dice = Dice::new("every_byte_of_a_request_stands_on_the_card", 1);
    let mut seen = [false; 256];
    for round in 0..600 {
        let mut request = b"POST ".to_vec();
        for _ in 0..dice.below(12) {
            let len = dice.pick(&[0, 1, 5, 40, 121, 122, 123, 124, 125, 126, 247, 400]);
            // A line of a head has no line break. The door sees to that.
            request.extend((0..len).map(|_| 0x20 + dice.below(0x5F) as u8));
            request.extend(b"\r\n");
        }
        while request.ends_with(b"\r\n") {
            request.truncate(request.len() - 2);
        }
        request.extend(b"\r\n\r\n");
        for _ in 0..dice.below(12) {
            let len = dice.pick(&[0, 0, 1, 2, 121, 122, 123, 124, 125, 126, 300]) as usize;
            match dice.below(5) {
                0 => request.extend(dice.bytes(len)),
                1 => request.extend(vec![b' '; len]),
                2 => request.extend(vec![b'\\'; len]),
                3 => request.extend(vec![b'\n'; len.min(3)]),
                _ => request.extend(b"\r\n\r\n\\x0a | text > "),
            }
        }
        let head = request
            .windows(4)
            .position(|four| four == b"\r\n\r\n")
            .unwrap();
        request[head..]
            .iter()
            .for_each(|byte| seen[*byte as usize] = true);
        let mut view = open(&Card::new(7, &request), 1_234);
        let read = read_off(&mut view);
        assert!(
            read == request,
            "round {round}: {request:?} was read as {read:?}"
        );
        // At the end stand the digits.
        assert_eq!(
            line(&drawn(&view, 0), 45).trim_end(),
            "  To let it go type 1234:"
        );
    }
    assert!(seen.iter().all(|seen| *seen));
    // The biggest message that fits a wire, almost: 60,000 line breaks.
    let big = [REQUEST, &[b'\n'; 60_000]].concat();
    let mut view = open(&Card::new(7, &big), 1);
    press(&mut view, END);
    let head = "  The request, 60070 bytes, rows 59972 to 60004 of 60004:";
    assert_eq!(line(&drawn(&view, 0), 10).trim_end(), head);
}

/// Nobody can let go what was never on the screen.
#[test]
fn the_digits_stand_behind_the_last_row() {
    let body: String = (0..80).map(|n| format!("line {n}\n")).collect();
    let request = [b"POST /a HTTP/1.1\r\n\r\n", body.as_bytes()].concat();
    let mut view = open(&Card::new(7, &request), 5_555);
    let all = 82; // the head has two rows
    let mut top: usize = 0;
    let more = "  Page down shows the rest. Behind it stand the digits that let it go.";
    let mut dice = Dice::new("the_digits_stand_behind_the_last_row", 1);
    let mut at_the_end = 0;
    for _ in 0..2_000 {
        let grid = drawn(&view, 0);
        let (first, last) = (top + 1, top + 33);
        let head = format!(
            "  The request, {} bytes, rows {first} to {last} of {all}:",
            request.len()
        );
        assert_eq!(line(&grid, 10).trim_end(), head);
        if last < all {
            assert_eq!(line(&grid, 45).trim_end(), more);
            assert!(rows(&grid, 2, 47).iter().all(|row| !row.contains("5555")));
            // Digits do nothing yet, also the right ones.
            assert_eq!(press(&mut view, &codes("5555")), []);
            assert_eq!(rows(&drawn(&view, 0), 2, 47), rows(&grid, 2, 47));
        } else {
            at_the_end += 1;
            assert!(line(&grid, 45).starts_with("  To let it go type 5555: "));
        }
        let (codes, to) = match dice.below(8) {
            0..=1 => (ARROW_UP, top.saturating_sub(1)),
            2..=3 => (ARROW_DOWN, top + 1),
            4 => (PAGE_UP, top.saturating_sub(33)),
            5 => (PAGE_DOWN, top + 33),
            6 => (HOME, 0),
            _ => (END, all),
        };
        assert_eq!(press(&mut view, codes), []);
        top = to.min(all - 33);
    }
    assert!(at_the_end > 100);
    press(&mut view, END);
    assert_eq!(press(&mut view, &codes("5555")), release(7));
}

#[test]
fn a_card_that_cannot_be_read_is_dropped() {
    let good = Card::new(7, REQUEST).message();
    let mut view = waiting();
    press_with(&mut view, &[ARROW_DOWN, ENTER].concat(), &mut digits_of(1));
    let before = rows(&drawn(&view, 0), 2, 45);
    for len in 0..good.len() {
        tell(&mut view, &good[..len]);
    }
    tell(&mut view, &[&good[..], &[0]].concat());
    let grid = drawn(&view, 0);
    assert_eq!(rows(&grid, 2, 45), before);
    check_dropped(&grid, good.len() as u32 + 1, "bad cards");
}
