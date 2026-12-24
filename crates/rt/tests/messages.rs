//! `Put` and `Get`: what is written is read back, every mistake is `None`,
//! and `Get` never panics, whatever the bytes are.

#[path = "../../abi/tests/dice/mod.rs"]
mod dice;

use dice::Dice;
use rt::{Get, Put};

#[test]
fn head_is_kind_zero_id() {
    let m = Put::new(0x0501, 0xAABB_CCDD).done();
    assert_eq!(m, [0x01, 0x05, 0x00, 0x00, 0xDD, 0xCC, 0xBB, 0xAA]);
    assert_eq!(m.len(), abi::kinds::HEAD);
    let (kind, id, get) = Get::open(&m).unwrap();
    assert_eq!((kind, id), (0x0501, 0xAABB_CCDD));
    assert_eq!(get.end(), Some(()));
}

#[test]
fn fields_follow_without_gaps_in_little_endian() {
    let m = Put::new(1, 2)
        .u8(0x11)
        .u16(0x2233)
        .u32(0x4455_6677)
        .u64(0x8899_AABB_CCDD_EEFF)
        .raw(b"xyz")
        .str(b"hello")
        .done();
    let fields: &[u8] = &[
        0x11, 0x33, 0x22, 0x77, 0x66, 0x55, 0x44, 0xFF, 0xEE, 0xDD, 0xCC, 0xBB, 0xAA, 0x99, 0x88,
        b'x', b'y', b'z', 5, 0, 0, 0, b'h', b'e', b'l', b'l', b'o',
    ];
    assert_eq!(&m[8..], fields);

    let (_, _, mut get) = Get::open(&m).unwrap();
    assert_eq!(get.u8(), Some(0x11));
    assert_eq!(get.u16(), Some(0x2233));
    assert_eq!(get.u32(), Some(0x4455_6677));
    assert_eq!(get.u64(), Some(0x8899_AABB_CCDD_EEFF));
    assert_eq!(get.raw(3), Some(&b"xyz"[..]));
    assert_eq!(get.str(5), Some(&b"hello"[..]));
    assert_eq!(get.end(), Some(()));
}

#[test]
fn a_list_is_a_count_and_the_items() {
    // STRIP of section 11 ends with: list of (state u8, step u32, moment u32, saved_at u64), today str, alert str.
    let m = Put::new(abi::kinds::screen::STRIP, 0)
        .u16(2)
        .u8(2)
        .u32(12)
        .u32(57)
        .u64(3)
        .u8(1)
        .u32(0)
        .u32(4)
        .u64(9)
        .str(b"1.00")
        .str(b"")
        .done();
    let (kind, _, mut get) = Get::open(&m).unwrap();
    assert_eq!(kind, 0x0501);
    let count = get.u16().unwrap();
    let worlds: Vec<_> = (0..count)
        .map(|_| {
            (
                get.u8().unwrap(),
                get.u32().unwrap(),
                get.u32().unwrap(),
                get.u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(worlds, [(2, 12, 57, 3), (1, 0, 4, 9)]);
    assert_eq!(get.str(100), Some(&b"1.00"[..]));
    assert_eq!(get.str(100), Some(&b""[..]));
    assert_eq!(get.end(), Some(()));
}

#[test]
fn a_short_or_odd_head_is_refused() {
    for len in 0..8 {
        assert!(
            Get::open(&[0u8; 8][..len]).is_none(),
            "a head of {len} bytes"
        );
    }
    assert!(Get::open(&[0u8; 8]).is_some());
    // The field `zero` must be zero.
    assert!(Get::open(&[1, 0, 1, 0, 0, 0, 0, 0]).is_none());
    assert!(Get::open(&[1, 0, 0, 1, 0, 0, 0, 0]).is_none());
}

#[test]
fn a_missing_field_is_none_and_takes_nothing() {
    let m = Put::new(1, 1).raw(&[1, 2, 3]).done();
    let (_, _, mut get) = Get::open(&m).unwrap();
    assert_eq!(get.u64(), None);
    assert_eq!(get.u32(), None);
    assert_eq!(get.raw(4), None);
    assert_eq!(get.raw(usize::MAX), None);
    // The three bytes are still there.
    assert_eq!(get.u16(), Some(0x0201));
    assert_eq!(get.u16(), None);
    assert_eq!(get.u8(), Some(3));
    assert_eq!(get.u8(), None);
    assert_eq!(get.raw(0), Some(&[][..]));
    assert_eq!(get.end(), Some(()));
}

#[test]
fn bytes_left_over_are_a_mistake() {
    let m = Put::new(1, 1).u8(7).done();
    let (_, _, get) = Get::open(&m).unwrap();
    assert_eq!(get.end(), None);
}

#[test]
fn a_text_longer_than_allowed_or_than_the_message_is_none() {
    let m = Put::new(1, 1).str(b"abcd").u8(9).done();
    let (_, _, mut get) = Get::open(&m).unwrap();
    assert_eq!(get.str(3), None, "longer than the reader allows");
    assert_eq!(
        get.str(4),
        Some(&b"abcd"[..]),
        "the refused read took nothing"
    );
    assert_eq!(get.u8(), Some(9));

    // The length says more than there is.
    let m = Put::new(1, 1).u32(5).raw(b"abcd").done();
    let (_, _, mut get) = Get::open(&m).unwrap();
    assert_eq!(get.str(100), None);
    assert_eq!(get.u32(), Some(5), "the refused read took nothing");

    // The biggest length there is, and a length field that is cut off.
    let m = Put::new(1, 1).u32(u32::MAX).raw(b"abcd").done();
    let (_, _, mut get) = Get::open(&m).unwrap();
    assert_eq!(get.str(usize::MAX), None);
    let m = Put::new(1, 1).raw(&[4, 0, 0]).done();
    let (_, _, mut get) = Get::open(&m).unwrap();
    assert_eq!(get.str(usize::MAX), None);

    // An empty text is fine, also with `most` 0.
    let m = Put::new(1, 1).str(b"").done();
    let (_, _, mut get) = Get::open(&m).unwrap();
    assert_eq!(get.str(0), Some(&[][..]));
}

#[test]
fn the_longest_message_goes_through() {
    let text = vec![0x5A; abi::MSG_MAX - 12];
    let m = Put::new(0x0503, 7).str(&text).done();
    assert_eq!(m.len(), abi::MSG_MAX);
    let (_, _, mut get) = Get::open(&m).unwrap();
    assert_eq!(get.str(abi::MSG_MAX), Some(&text[..]));
    assert_eq!(get.end(), Some(()));
}

/// One field of a message, for the random tests.
#[derive(Debug, Clone, PartialEq)]
enum Field {
    U8(u8),
    U16(u16),
    U32(u32),
    U64(u64),
    Raw(Vec<u8>),
    Str(Vec<u8>),
}

fn random_field(dice: &mut Dice) -> Field {
    match dice.below(6) {
        0 => Field::U8(dice.next() as u8),
        1 => Field::U16(dice.edge(&[]) as u16),
        2 => Field::U32(dice.edge(&[]) as u32),
        3 => Field::U64(dice.edge(&[])),
        4 => {
            let len = dice.below(40) as usize;
            Field::Raw(dice.bytes(len))
        }
        _ => {
            let len = if dice.one_in(20) {
                dice.below(3000)
            } else {
                dice.below(40)
            } as usize;
            Field::Str(dice.bytes(len))
        }
    }
}

#[test]
fn random_messages_come_back_as_written() {
    let mut dice = Dice::new("random_messages_come_back_as_written", 0x4D53_4701);
    for _ in 0..20_000 {
        let (kind, id) = (dice.next() as u16, dice.next() as u32);
        let fields: Vec<Field> = (0..dice.below(12))
            .map(|_| random_field(&mut dice))
            .collect();
        let mut put = Put::new(kind, id);
        for field in &fields {
            put = match field {
                Field::U8(v) => put.u8(*v),
                Field::U16(v) => put.u16(*v),
                Field::U32(v) => put.u32(*v),
                Field::U64(v) => put.u64(*v),
                Field::Raw(v) => put.raw(v),
                Field::Str(v) => put.str(v),
            };
        }
        let m = put.done();

        let (got_kind, got_id, mut get) = Get::open(&m).expect("a message that Put built");
        assert_eq!((got_kind, got_id), (kind, id));
        for field in &fields {
            let got = match field {
                Field::U8(_) => get.u8().map(Field::U8),
                Field::U16(_) => get.u16().map(Field::U16),
                Field::U32(_) => get.u32().map(Field::U32),
                Field::U64(_) => get.u64().map(Field::U64),
                Field::Raw(v) => get.raw(v.len()).map(|b| Field::Raw(b.to_vec())),
                Field::Str(v) => get.str(v.len()).map(|b| Field::Str(b.to_vec())),
            };
            assert_eq!(got.as_ref(), Some(field));
        }
        assert_eq!(get.end(), Some(()));

        // The same message with its end cut off: the fields before the cut
        // still read the same, the first field past the cut is None.
        if !m.is_empty() && !fields.is_empty() {
            let cut = 8 + dice.below((m.len() - 8) as u64 + 1) as usize;
            let (_, _, mut get) = Get::open(&m[..cut]).unwrap();
            let mut used = 8;
            for field in &fields {
                let size = match field {
                    Field::U8(_) => 1,
                    Field::U16(_) => 2,
                    Field::U32(_) => 4,
                    Field::U64(_) => 8,
                    Field::Raw(v) => v.len(),
                    Field::Str(v) => 4 + v.len(),
                };
                let whole = used + size <= cut;
                let got = match field {
                    Field::U8(_) => get.u8().is_some(),
                    Field::U16(_) => get.u16().is_some(),
                    Field::U32(_) => get.u32().is_some(),
                    Field::U64(_) => get.u64().is_some(),
                    Field::Raw(v) => get.raw(v.len()).is_some(),
                    Field::Str(_) => get.str(usize::MAX).is_some(),
                };
                assert_eq!(
                    got,
                    whole,
                    "a message of {} bytes cut at {cut}, field {field:?} at {used}",
                    m.len()
                );
                if !whole {
                    break;
                }
                used += size;
            }
        }
    }
}

/// Random bytes into `Get`, with random reads. The test passes if nothing
/// panics, if no read gives more bytes than there are, and if every number
/// is exactly what the bytes at that place say.
#[test]
fn random_bytes_never_panic() {
    let mut dice = Dice::new("random_bytes_never_panic", 0x4D53_4702);
    let (mut opened, mut values) = (0u32, 0u32);
    for round in 0..200_000 {
        let len = match dice.below(8) {
            0 => dice.below(9),
            1 => dice.below(4000),
            _ => dice.below(64),
        } as usize;
        let mut bytes = dice.bytes(len);
        // Random bytes almost never have a zero `zero` field, so help half of them past the head.
        if len >= 4 && round % 2 == 0 {
            bytes[2] = 0;
            bytes[3] = 0;
        }
        // Small lengths in front of the bytes, so that `str` often has something to find.
        if len >= 16 && dice.one_in(2) {
            bytes[9] = 0;
            bytes[10] = 0;
            bytes[11] = 0;
        }
        let Some((kind, id, mut get)) = Get::open(&bytes) else {
            assert!(
                len < 8 || bytes[2] != 0 || bytes[3] != 0,
                "a good head was refused"
            );
            continue;
        };
        opened += 1;
        assert_eq!(kind, u16::from_le_bytes([bytes[0], bytes[1]]));
        assert_eq!(
            id,
            u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]])
        );

        let mut at = 8; // where the reader must be now
        for _ in 0..dice.below(20) {
            let left = len - at;
            match dice.below(7) {
                0 => match get.u8() {
                    Some(v) => {
                        assert_eq!(v, bytes[at]);
                        at += 1;
                    }
                    None => assert!(left < 1),
                },
                1 => match get.u16() {
                    Some(v) => {
                        assert_eq!(v.to_le_bytes(), bytes[at..at + 2]);
                        at += 2;
                    }
                    None => assert!(left < 2),
                },
                2 => match get.u32() {
                    Some(v) => {
                        assert_eq!(v.to_le_bytes(), bytes[at..at + 4]);
                        at += 4;
                    }
                    None => assert!(left < 4),
                },
                3 => match get.u64() {
                    Some(v) => {
                        assert_eq!(v.to_le_bytes(), bytes[at..at + 8]);
                        at += 8;
                    }
                    None => assert!(left < 8),
                },
                4 => {
                    let n = dice.edge(&[left as u64]) as usize;
                    match get.raw(n) {
                        Some(got) => {
                            assert_eq!(got, &bytes[at..at + n]);
                            at += n;
                        }
                        None => assert!(n > left),
                    }
                }
                _ => {
                    let most = dice.edge(&[left as u64, 16]) as usize;
                    match get.str(most) {
                        Some(got) => {
                            let said =
                                u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
                            assert!(said <= most && said == got.len());
                            assert_eq!(got, &bytes[at + 4..at + 4 + said]);
                            at += 4 + said;
                        }
                        None => {
                            let said = (left >= 4).then(|| {
                                u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
                            });
                            assert!(
                                said.is_none_or(|said| said > most || said > left - 4),
                                "a good text was refused"
                            );
                        }
                    }
                }
            }
            values += 1;
            assert!(at <= len);
        }
        assert_eq!(get.end().is_some(), at == len);
    }
    // The test must really have got past the head and read values.
    assert!(
        opened > 50_000 && values > 300_000,
        "opened {opened} messages, read {values} values"
    );
}
