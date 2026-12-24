//! `seal` and `open`: a sealed key opens only with the same machine key and
//! for the same server (place, host, port, kind of trust, pin), and only if
//! no bit was changed.

#[path = "../../abi/tests/dice/mod.rs"]
mod dice;

use dice::Dice;
use seal::{To, open, seal};

const MACHINE: [u8; 32] = [
    0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E, 0x4F,
    0x50, 0x51, 0x52, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5A, 0x5B, 0x5C, 0x5D, 0x5E, 0x5F,
];
const NONCE: [u8; 12] = [
    0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7, 0xA8, 0xA9, 0xAA, 0xAB,
];
const PIN: [u8; 32] = [
    0xC0, 0xC1, 0xC2, 0xC3, 0xC4, 0xC5, 0xC6, 0xC7, 0xC8, 0xC9, 0xCA, 0xCB, 0xCC, 0xCD, 0xCE, 0xCF,
    0xD0, 0xD1, 0xD2, 0xD3, 0xD4, 0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xDA, 0xDB, 0xDC, 0xDD, 0xDE, 0xDF,
];
const KEY: &[u8] = b"Bearer-secret-0123456789";

/// The place "bank" of the test image: bank.test, port 443, a pinned key.
const BANK: To = To {
    place: 2,
    host: "bank.test",
    port: 443,
    trust: 2,
    pin: PIN,
};

fn sealed() -> Vec<u8> {
    seal(&MACHINE, &BANK, NONCE, KEY)
}

#[test]
fn opens_for_the_same_server() {
    assert_eq!(open(&MACHINE, &BANK, &sealed()).as_deref(), Some(KEY));
}

#[test]
fn form_is_nonce_then_sealed_bytes_then_tag() {
    let s = sealed();
    assert_eq!(s.len(), 12 + KEY.len() + 16);
    assert_eq!(&s[..12], NONCE);
    // The key itself is nowhere in the sealed form.
    assert!(!s.windows(8).any(|w| KEY.windows(8).any(|k| k == w)));
}

#[test]
fn equals_another_implementation_of_the_cipher() {
    // Made with the Python package "cryptography":
    //   ChaCha20Poly1305(MACHINE).encrypt(NONCE, KEY,
    //       b"pilot-key-1" + bytes([2]) + b"bank.test" + (443).to_bytes(2, "little") + bytes([2]) + PIN)
    // with the nonce in front. This pins the form of 13.2: a disk written
    // today must still open after any change to this crate.
    let known = "a0a1a2a3a4a5a6a7a8a9aaabeea4ba9e1d9b45e01213ec58af11c8108307f6a8eae5dd1f0c97c34fb108710e2f4a1757535fe169";
    let hex: String = sealed().iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex, known);
}

#[test]
fn wrong_place_is_refused() {
    let s = sealed();
    for place in 0..=255u8 {
        assert_eq!(
            open(&MACHINE, &To { place, ..BANK }, &s).is_some(),
            place == 2,
            "place {place}"
        );
    }
}

#[test]
fn wrong_host_is_refused() {
    let s = sealed();
    // The case of test T15: bank's sealed key in a job with the host of news.
    assert_eq!(
        open(
            &MACHINE,
            &To {
                host: "news.test",
                ..BANK
            },
            &s
        ),
        None
    );
    for host in [
        "",
        "bank.tes",
        "bank.test.",
        "bank.test\0",
        "Bank.test",
        "xbank.test",
        "bank.test.evil.test",
        "evil.test",
    ] {
        assert_eq!(
            open(&MACHINE, &To { host, ..BANK }, &s),
            None,
            "host {host:?}"
        );
    }
}

#[test]
fn wrong_port_is_refused() {
    let s = sealed();
    for port in [
        0,
        1,
        80,
        442,
        444,
        8443,
        443 ^ 0x100,
        443u16.swap_bytes(),
        u16::MAX,
    ] {
        assert_eq!(
            open(&MACHINE, &To { port, ..BANK }, &s),
            None,
            "port {port}"
        );
    }
}

#[test]
fn wrong_trust_is_refused() {
    let s = sealed();
    // A key sealed for a pinned server does not open for "any web certificate".
    assert_eq!(open(&MACHINE, &To { trust: 1, ..BANK }, &s), None);
    for trust in [0, 3, 255] {
        assert_eq!(
            open(&MACHINE, &To { trust, ..BANK }, &s),
            None,
            "trust {trust}"
        );
    }
}

#[test]
fn wrong_pin_is_refused() {
    let s = sealed();
    // The other case of test T15: bank's host, but the pin of another server.
    assert_eq!(
        open(
            &MACHINE,
            &To {
                pin: [0xEE; 32],
                ..BANK
            },
            &s
        ),
        None
    );
    assert_eq!(
        open(
            &MACHINE,
            &To {
                pin: [0; 32],
                ..BANK
            },
            &s
        ),
        None
    );
    // Every single bit of the pin.
    for at in 0..32 {
        for bit in 0..8 {
            let mut pin = PIN;
            pin[at] ^= 1 << bit;
            assert_eq!(
                open(&MACHINE, &To { pin, ..BANK }, &s),
                None,
                "pin byte {at}, bit {bit}"
            );
        }
    }
}

#[test]
fn the_parts_do_not_run_into_each_other() {
    // The bound text is "pilot-key-1", one byte for the place, the host, two
    // bytes for the port, one for the trust, 32 for the pin. Only the host
    // has no fixed length, so no byte can move from one part into another.
    let s = seal(
        &MACHINE,
        &To {
            place: b'b',
            host: "ank.test",
            ..BANK
        },
        NONCE,
        KEY,
    );
    assert_eq!(
        open(
            &MACHINE,
            &To {
                place: b'b',
                host: "ank.test",
                ..BANK
            },
            &s
        )
        .as_deref(),
        Some(KEY)
    );
    assert_eq!(open(&MACHINE, &BANK, &s), None);
    assert_eq!(
        open(
            &MACHINE,
            &To {
                place: b'b',
                ..BANK
            },
            &s
        ),
        None
    );
    // Port 443 is the bytes BB 01. A host that ends in them, with another port, is another server.
    let s = seal(
        &MACHINE,
        &To {
            host: "a\u{1bb}",
            port: 0x0101,
            ..BANK
        },
        NONCE,
        KEY,
    );
    assert_eq!(
        open(
            &MACHINE,
            &To {
                host: "a",
                port: 0x0101,
                ..BANK
            },
            &s
        ),
        None
    );
    assert_eq!(
        open(
            &MACHINE,
            &To {
                host: "a\u{1bb}",
                port: 0x0101,
                ..BANK
            },
            &s
        )
        .as_deref(),
        Some(KEY)
    );
}

#[test]
fn changed_byte_is_refused() {
    let s = sealed();
    // Every bit of every byte: nonce, sealed key and tag.
    for at in 0..s.len() {
        for bit in 0..8 {
            let mut changed = s.clone();
            changed[at] ^= 1 << bit;
            assert_eq!(
                open(&MACHINE, &BANK, &changed),
                None,
                "byte {at}, bit {bit}"
            );
        }
    }
}

#[test]
fn wrong_machine_key_is_refused() {
    let s = sealed();
    for at in 0..32 {
        let mut other = MACHINE;
        other[at] ^= 1;
        assert_eq!(open(&other, &BANK, &s), None);
    }
    assert_eq!(open(&[0; 32], &BANK, &s), None);
}

#[test]
fn cut_or_longer_is_refused() {
    let s = sealed();
    for len in 0..s.len() {
        assert_eq!(open(&MACHINE, &BANK, &s[..len]), None, "cut to {len} bytes");
    }
    let mut longer = s.clone();
    longer.push(0);
    assert_eq!(open(&MACHINE, &BANK, &longer), None);
    assert_eq!(open(&MACHINE, &BANK, &[]), None);
}

#[test]
fn an_empty_key_can_be_sealed() {
    let s = seal(&MACHINE, &BANK, NONCE, b"");
    assert_eq!(s.len(), 28);
    assert_eq!(open(&MACHINE, &BANK, &s).as_deref(), Some(&[][..]));
    assert_eq!(
        open(
            &MACHINE,
            &To {
                host: "b.test",
                ..BANK
            },
            &s
        ),
        None
    );
}

#[test]
fn another_nonce_gives_other_bytes() {
    let mut nonce = NONCE;
    nonce[0] ^= 1;
    let (a, b) = (sealed(), seal(&MACHINE, &BANK, nonce, KEY));
    assert_ne!(a[12..], b[12..]);
    assert_eq!(open(&MACHINE, &BANK, &b).as_deref(), Some(KEY));
}

#[test]
fn random_keys_and_servers() {
    let mut dice = Dice::new("random_keys_and_servers", 0x5345_4101);
    for _ in 0..2_000 {
        let machine: [u8; 32] = dice.bytes(32).try_into().unwrap();
        let nonce: [u8; 12] = dice.bytes(12).try_into().unwrap();
        let host: String = (0..dice.below(30))
            .map(|_| (b'a' + dice.below(26) as u8) as char)
            .collect();
        let to = To {
            place: dice.next() as u8,
            host: &host,
            port: dice.next() as u16,
            trust: dice.below(3) as u8,
            pin: dice.bytes(32).try_into().unwrap(),
        };
        let key_len = dice.below(200) as usize;
        let key = dice.bytes(key_len);
        let s = seal(&machine, &to, nonce, &key);
        assert_eq!(s.len(), 28 + key.len());
        assert_eq!(open(&machine, &to, &s).as_deref(), Some(&key[..]));

        // One random change to the sealed bytes: refused.
        let mut changed = s.clone();
        let at = dice.below(s.len() as u64) as usize;
        changed[at] ^= 1 << dice.below(8);
        assert_eq!(open(&machine, &to, &changed), None);

        // One random change to each part of the server: refused.
        assert_eq!(
            open(
                &machine,
                &To {
                    place: to.place.wrapping_add(1 + dice.below(255) as u8),
                    ..to
                },
                &s
            ),
            None
        );
        assert_eq!(
            open(
                &machine,
                &To {
                    port: to.port.wrapping_add(1 + dice.below(65535) as u16),
                    ..to
                },
                &s
            ),
            None
        );
        assert_eq!(
            open(
                &machine,
                &To {
                    trust: to.trust.wrapping_add(1 + dice.below(255) as u8),
                    ..to
                },
                &s
            ),
            None
        );
        let mut pin = to.pin;
        pin[dice.below(32) as usize] ^= 1 << dice.below(8);
        assert_eq!(open(&machine, &To { pin, ..to }, &s), None);
        let longer = format!("{host}{}", (b'a' + dice.below(26) as u8) as char);
        assert_eq!(
            open(
                &machine,
                &To {
                    host: &longer,
                    ..to
                },
                &s
            ),
            None
        );
        // The longer host without its first letter is another host, unless all its letters are the same.
        assert_eq!(
            open(
                &machine,
                &To {
                    host: &longer[1..],
                    ..to
                },
                &s
            )
            .is_some(),
            longer[1..] == host
        );
    }
}
