//! The owner types the key of a place (contract, 13.2). It is sealed at once
//! for this one server, and it is never shown.

mod common;

use abi::kinds::screen::{PLACE, SETKEY};
use common::*;
use rt::{Get, Put};
use seal::To;

const MACHINE_KEY: [u8; 32] = [7; 32];

const BANK: To = To {
    place: 2,
    host: "bank.test",
    port: 9443,
    trust: 2,
    pin: [0xAB; 32],
};

fn place(name: &str, to: &To) -> Vec<u8> {
    let m = Put::new(PLACE, 0).u8(to.place).str(name.as_bytes());
    let m = m.str(to.host.as_bytes()).u16(to.port);
    m.u8(to.trust).raw(&to.pin).done()
}

/// The view Places. Places 2 and 4 need a key, place 1 does not. Place 2 is chosen.
fn places() -> View {
    let mut view = View::new(1, MACHINE_KEY);
    // The door says it before the first STRIP or after it.
    tell(&mut view, &place("bank", &BANK));
    tell(&mut view, &Strip::quiet().message());
    let web = To {
        place: 4,
        host: "api.example",
        port: 443,
        trust: 1,
        pin: [0; 32],
    };
    tell(&mut view, &place("shop", &web));
    assert_eq!(press(&mut view, &codes("3")), [show_of(3, 0, 0)]);
    let lines: [Line; 3] = [
        (255, 1, b"npm    no key"),
        (255, 2, b"bank   KEY IS MISSING"),
        (255, 4, b"shop   KEY IS MISSING"),
    ];
    tell(&mut view, &page_of(3, 0, 3, &lines));
    assert_eq!(press(&mut view, ARROW_DOWN), []);
    view
}

/// What comes out of the kernel here: the bytes n, n + 1, ...
fn random_from(n: u8) -> impl FnMut(&mut [u8]) {
    move |to: &mut [u8]| (n..).zip(to).for_each(|(n, byte)| *byte = n)
}

/// The place and the sealed key of a SETKEY. After it the view asks for the list again.
fn sealed(asked: Vec<Do>) -> (u8, Vec<u8>) {
    let [Do::Msg(m), show] = &asked[..] else {
        panic!("{asked:?}")
    };
    assert_eq!(*show, show_of(3, 0, 0));
    let (what, _, mut get) = Get::open(m).unwrap();
    assert_eq!(what, SETKEY);
    let sealed = (get.u8().unwrap(), get.str(1_000).unwrap().to_vec());
    get.end().unwrap();
    sealed
}

#[test]
fn a_key_is_sealed_for_the_server_on_the_screen() {
    let mut view = places();
    assert_eq!(press(&mut view, &codes("k")), []);
    let grid = drawn(&view, 0);
    let pin = "ab".repeat(32);
    let mut wanted = vec![
        String::new(),
        String::new(),
        "  The key for bank, place 2".into(),
        "  It is sent only to bank.test:9443, and only to the server".into(),
        format!("  whose public key has the SHA-256 {pin}"),
        String::new(),
        "  Type it, on a US keyboard:".into(),
        "  0 characters. A key has 8 to 256, and no spaces.".into(),
    ];
    wanted.resize(45, String::new());
    assert_eq!(rows(&grid, 2, 46), wanted);
    assert!(line(&grid, 47).contains("   Enter = keep it   Esc = leave it as it was "));

    // G is a letter here. A space, and the keys that are no characters, are nothing.
    let secret = "Gg-1~!sk \\\"";
    let typed = [codes(secret), [ARROW_UP, END, &[F12]].concat()].concat();
    assert_eq!(press(&mut view, &typed), []);
    let secret = secret.replace(' ', "");
    let grid = drawn(&view, 0);
    assert_eq!(
        line(&grid, 8).trim_end(),
        "  Type it, on a US keyboard: **********"
    );
    assert!(line(&grid, 9).starts_with("  10 characters."));
    for row in rows(&grid, 0, 47) {
        assert!(!row.contains("sk\\") && !row.contains("Gg-1"), "{row}");
    }
    let (number, box_) = sealed(press_with(&mut view, ENTER, &mut random_from(50)));
    assert_eq!(number, 2);
    assert_eq!(box_[..12], (50..62).collect::<Vec<u8>>());
    assert!(
        !box_
            .windows(4)
            .any(|part| secret.as_bytes().windows(4).any(|four| four == part))
    );
    assert_eq!(
        seal::open(&MACHINE_KEY, &BANK, &box_).unwrap(),
        secret.as_bytes()
    );
    // For any other server, and on any other PC, it stays closed.
    let others = [
        To { place: 3, ..BANK },
        To {
            host: "evil.test",
            ..BANK
        },
        To { port: 443, ..BANK },
        To { trust: 1, ..BANK },
        To {
            pin: [0xAC; 32],
            ..BANK
        },
    ];
    for other in &others {
        assert_eq!(seal::open(&MACHINE_KEY, other, &box_), None);
    }
    assert_eq!(seal::open(&[8; 32], &BANK, &box_), None);
    // The list is there again, and G is the key G.
    assert!(line(&drawn(&view, 0), 5).starts_with("> bank   KEY IS MISSING"));
    assert_eq!(press(&mut view, &codes("g")).len(), 1);
}

#[test]
fn a_place_that_the_public_web_proves() {
    let mut view = places();
    press(&mut view, &[ARROW_DOWN, &codes("K")].concat());
    let wanted = [
        "  The key for shop, place 4",
        "  It is sent only to api.example:443, and only to the server",
        "  that the certificates of the public web prove",
    ];
    assert_eq!(rows(&drawn(&view, 0), 4, 6), wanted);
}

#[test]
fn a_key_has_8_to_256_characters() {
    let mut view = places();
    press(&mut view, &codes("k"));
    // Too short: Enter does nothing.
    assert_eq!(
        press(&mut view, &[&codes("1234567")[..], ENTER].concat()),
        []
    );
    assert!(line(&drawn(&view, 0), 9).starts_with("  7 characters."));
    // Backspace takes the last one away, and never more than there is.
    press(&mut view, &[BACKSPACE; 9].concat());
    assert!(line(&drawn(&view, 0), 9).starts_with("  0 characters."));
    let (_, box_) = sealed(press_with(
        &mut view,
        &[&codes("abcdefgX")[..], BACKSPACE, &codes("h"), ENTER].concat(),
        &mut random_from(0),
    ));
    assert_eq!(seal::open(&MACHINE_KEY, &BANK, &box_).unwrap(), b"abcdefgh");
    // The 257th character is not taken.
    press(&mut view, &codes("k"));
    press(&mut view, &codes(&"x".repeat(300)));
    let grid = drawn(&view, 0);
    assert!(line(&grid, 8).ends_with("***>"));
    assert!(line(&grid, 9).starts_with("  256 characters."));
    let (_, box_) = sealed(press_with(&mut view, ENTER, &mut random_from(0)));
    assert_eq!(seal::open(&MACHINE_KEY, &BANK, &box_).unwrap(), [b'x'; 256]);
}

#[test]
fn every_character_of_a_key_can_be_typed() {
    let all: String = (0x21..=0x7Eu8).map(char::from).collect();
    let mut view = places();
    press(&mut view, &codes("k"));
    press(&mut view, &codes(&all));
    let (_, box_) = sealed(press_with(&mut view, ENTER, &mut random_from(0)));
    assert_eq!(
        seal::open(&MACHINE_KEY, &BANK, &box_).unwrap(),
        all.as_bytes()
    );
}

#[test]
fn esc_leaves_everything_as_it_was() {
    let mut view = places();
    let typed = [&codes("ksecret-1")[..], ESC].concat();
    assert_eq!(press(&mut view, &typed), [show_of(3, 0, 0)]);
    assert!(line(&drawn(&view, 0), 5).starts_with("> bank"));
    // The next try begins with nothing.
    press(&mut view, &codes("k"));
    assert!(line(&drawn(&view, 0), 9).starts_with("  0 characters."));
}

#[test]
fn k_means_nothing_where_no_key_belongs() {
    // A place that needs no key.
    let mut view = places();
    press(&mut view, ARROW_UP);
    let before = drawn(&view, 0);
    assert_eq!(press(&mut view, &codes("k")), []);
    assert!(drawn(&view, 0) == before);
    // The other views, with a line that has the number of the place.
    for number in [1, 2, 4] {
        press(&mut view, &codes(&number.to_string()));
        tell(&mut view, &page_of(number, 0, 1, &[(0, 2, b"a line")]));
        let before = drawn(&view, 0);
        assert_eq!(press(&mut view, &codes("k")), []);
        assert!(drawn(&view, 0) == before, "view {number}");
    }
}

#[test]
fn a_place_that_cannot_be_read_is_dropped() {
    let good = place("bank", &BANK);
    let mut view = Strip::quiet().shown();
    for len in 0..good.len() {
        tell(&mut view, &good[..len]);
    }
    tell(&mut view, &[&good[..], &[0]].concat());
    let host = To { host: "x", ..BANK };
    let mut odd = place("bank", &host);
    let at = odd.iter().position(|byte| *byte == b'x').unwrap();
    odd[at] = 0xFF; // no text
    tell(&mut view, &odd);
    check_dropped(&drawn(&view, 0), good.len() as u32 + 2, "bad places");
}
