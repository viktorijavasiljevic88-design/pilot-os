//! `may_send`: every rule of section 10.2, their order, every edge value, and
//! random values compared with a second way of writing the same rules.

#[path = "../../abi/tests/dice/mod.rs"]
mod dice;

use checks::Mode::{Closed, Free, Hold as OnHold};
use checks::Verdict::{Answered, Go, Hold, Refuse};
use checks::Why::{
    AskFirst, BadForm, HasRead, LooksLike, MaybeDone, NotListed, OnceUsed, OverLimit, RecordFull,
    TooManyWait,
};
use checks::{Facts, MAX_WAITING, Mode, Rules, Verdict, Why, may_send};
use dice::Dice;

// `Closed` alone is the mode. The reason of the same name is written `Why::Closed`.

/// A place that lets everything through.
const OPEN: Rules = Rules {
    on: true,
    read: Free,
    send: Free,
    only_after: u64::MAX,
    day_limit: u64::MAX,
};

/// A plain send that nothing speaks against.
const SEND: Facts = Facts {
    is_read: false,
    form_ok: true,
    amount: 0,
    total: 0,
    has_read: 0,
    once_same: None,
    once_other: None,
    twin_unseen: None,
    twin_unclear: None,
    looks_like: None,
    waiting: 0,
    record_nearly_full: false,
};

/// A plain read that nothing speaks against.
const READ: Facts = Facts {
    is_read: true,
    ..SEND
};

// ---- each rule alone ----

#[test]
fn rule_1_unknown_or_off_is_refused() {
    let off = Rules { on: false, ..OPEN };
    assert_eq!(may_send(&off, &SEND), Refuse(NotListed));
    assert_eq!(may_send(&off, &READ), Refuse(NotListed));
}

#[test]
fn rule_1_closed_is_refused() {
    assert_eq!(
        may_send(
            &Rules {
                send: Closed,
                ..OPEN
            },
            &SEND
        ),
        Refuse(Why::Closed)
    );
    assert_eq!(
        may_send(
            &Rules {
                read: Closed,
                ..OPEN
            },
            &READ
        ),
        Refuse(Why::Closed)
    );
    // Each kind of request looks only at its own mode.
    assert_eq!(
        may_send(
            &Rules {
                read: Closed,
                ..OPEN
            },
            &SEND
        ),
        Go
    );
    assert_eq!(
        may_send(
            &Rules {
                send: Closed,
                ..OPEN
            },
            &READ
        ),
        Go
    );
}

#[test]
fn rule_1_nearly_full_record_is_refused() {
    assert_eq!(
        may_send(
            &OPEN,
            &Facts {
                record_nearly_full: true,
                ..SEND
            }
        ),
        Refuse(RecordFull)
    );
    assert_eq!(
        may_send(
            &OPEN,
            &Facts {
                record_nearly_full: true,
                ..READ
            }
        ),
        Refuse(RecordFull)
    );
}

#[test]
fn rule_2_free_read_goes() {
    assert_eq!(may_send(&OPEN, &READ), Go);
    // A free read is not held by anything that holds a send: label, limit,
    // send mode, older sends.
    let strict = Rules {
        send: OnHold,
        only_after: 0,
        day_limit: 0,
        ..OPEN
    };
    let busy = Facts {
        has_read: u64::MAX,
        total: 5,
        amount: 5,
        form_ok: false,
        once_same: Some(1),
        once_other: Some(2),
        twin_unseen: Some(3),
        twin_unclear: Some(4),
        looks_like: Some(5),
        waiting: u32::MAX,
        ..READ
    };
    assert_eq!(may_send(&strict, &busy), Go);
}

#[test]
fn rule_2_read_on_hold_is_rule_5_then_hold() {
    let hold = Rules {
        read: OnHold,
        ..OPEN
    };
    // Rule 5 applies to it.
    assert_eq!(
        may_send(
            &hold,
            &Facts {
                twin_unseen: Some(7),
                ..READ
            }
        ),
        Answered(7)
    );
    // Then it is held. It never goes by itself.
    assert_eq!(may_send(&hold, &READ), Hold(AskFirst));
    // Rules 3, 4, 6 and 7 are not for reads: none of their facts changes the verdict.
    let odd = Facts {
        form_ok: false,
        once_same: Some(3),
        once_other: Some(4),
        twin_unclear: Some(8),
        looks_like: Some(9),
        ..READ
    };
    assert_eq!(may_send(&hold, &odd), Hold(AskFirst));
    assert_eq!(
        may_send(
            &hold,
            &Facts {
                twin_unseen: Some(7),
                ..odd
            }
        ),
        Answered(7)
    );
    // Nor are rules 9 and 10: the reason stays "ask me first".
    let strict = Rules {
        only_after: 0,
        day_limit: 0,
        ..hold
    };
    assert_eq!(
        may_send(
            &strict,
            &Facts {
                has_read: 1,
                total: 9,
                amount: 9,
                ..READ
            }
        ),
        Hold(AskFirst)
    );
}

#[test]
fn rule_3_bad_form_is_refused() {
    assert_eq!(
        may_send(
            &OPEN,
            &Facts {
                form_ok: false,
                ..SEND
            }
        ),
        Refuse(BadForm)
    );
}

#[test]
fn rule_4_once_with_same_fields_is_that_send() {
    assert_eq!(
        may_send(
            &OPEN,
            &Facts {
                once_same: Some(7),
                ..SEND
            }
        ),
        Answered(7)
    );
    // Also at a place on hold: the answer of send 7 is given, nothing new waits.
    assert_eq!(
        may_send(
            &Rules {
                send: OnHold,
                ..OPEN
            },
            &Facts {
                once_same: Some(7),
                ..SEND
            }
        ),
        Answered(7)
    );
}

#[test]
fn rule_4_once_with_other_fields_is_refused() {
    assert_eq!(
        may_send(
            &OPEN,
            &Facts {
                once_other: Some(9),
                ..SEND
            }
        ),
        Refuse(OnceUsed(9))
    );
    // "Same fields" comes first in the rule.
    assert_eq!(
        may_send(
            &OPEN,
            &Facts {
                once_same: Some(7),
                once_other: Some(9),
                ..SEND
            }
        ),
        Answered(7)
    );
}

#[test]
fn rule_5_same_bytes_not_yet_seen_is_that_send() {
    assert_eq!(
        may_send(
            &OPEN,
            &Facts {
                twin_unseen: Some(11),
                ..SEND
            }
        ),
        Answered(11)
    );
    assert_eq!(
        may_send(
            &Rules {
                send: OnHold,
                ..OPEN
            },
            &Facts {
                twin_unseen: Some(11),
                ..SEND
            }
        ),
        Answered(11)
    );
}

#[test]
fn rule_6_unclear_twin_is_held() {
    assert_eq!(
        may_send(
            &OPEN,
            &Facts {
                twin_unclear: Some(12),
                ..SEND
            }
        ),
        Hold(MaybeDone(12))
    );
}

#[test]
fn rule_7_looks_like_an_older_send_is_refused() {
    assert_eq!(
        may_send(
            &OPEN,
            &Facts {
                looks_like: Some(13),
                ..SEND
            }
        ),
        Refuse(LooksLike(13))
    );
    // Refused, not held: also at a place on hold, and whatever waits.
    assert_eq!(
        may_send(
            &Rules {
                send: OnHold,
                ..OPEN
            },
            &Facts {
                looks_like: Some(13),
                ..SEND
            }
        ),
        Refuse(LooksLike(13))
    );
    assert_eq!(
        may_send(
            &OPEN,
            &Facts {
                looks_like: Some(13),
                waiting: MAX_WAITING,
                ..SEND
            }
        ),
        Refuse(LooksLike(13))
    );
    // Send number 0 is a number like any other.
    assert_eq!(
        may_send(
            &OPEN,
            &Facts {
                looks_like: Some(0),
                ..SEND
            }
        ),
        Refuse(LooksLike(0))
    );
}

#[test]
fn rule_8_mode_hold_is_held() {
    assert_eq!(
        may_send(
            &Rules {
                send: OnHold,
                ..OPEN
            },
            &SEND
        ),
        Hold(AskFirst)
    );
}

#[test]
fn rule_9_label_with_a_place_outside_only_after_is_held() {
    let rules = Rules {
        only_after: 0b0110,
        ..OPEN
    };
    assert_eq!(
        may_send(
            &rules,
            &Facts {
                has_read: 0b0110,
                ..SEND
            }
        ),
        Go
    );
    assert_eq!(
        may_send(
            &rules,
            &Facts {
                has_read: 0b0010,
                ..SEND
            }
        ),
        Go
    );
    assert_eq!(
        may_send(
            &rules,
            &Facts {
                has_read: 0,
                ..SEND
            }
        ),
        Go
    );
    // The verdict names exactly the places that were read and are not allowed.
    assert_eq!(
        may_send(
            &rules,
            &Facts {
                has_read: 0b1110,
                ..SEND
            }
        ),
        Hold(HasRead(0b1000))
    );
    assert_eq!(
        may_send(
            &rules,
            &Facts {
                has_read: 0b1001,
                ..SEND
            }
        ),
        Hold(HasRead(0b1001))
    );
    // All ones = any place may have been read.
    assert_eq!(
        may_send(
            &OPEN,
            &Facts {
                has_read: u64::MAX,
                ..SEND
            }
        ),
        Go
    );
    // Every single place, 0 to 63.
    for place in 0..64 {
        let read = 1u64 << place;
        assert_eq!(
            may_send(
                &Rules {
                    only_after: !read,
                    ..OPEN
                },
                &Facts {
                    has_read: read,
                    ..SEND
                }
            ),
            Hold(HasRead(read))
        );
        assert_eq!(
            may_send(
                &Rules {
                    only_after: read,
                    ..OPEN
                },
                &Facts {
                    has_read: read,
                    ..SEND
                }
            ),
            Go
        );
    }
}

#[test]
fn rule_10_over_the_day_limit_is_held() {
    let limit = Rules {
        day_limit: 1000,
        ..OPEN
    };
    // "Above the limit": exactly the limit still goes.
    assert_eq!(
        may_send(
            &limit,
            &Facts {
                total: 400,
                amount: 600,
                ..SEND
            }
        ),
        Go
    );
    assert_eq!(
        may_send(
            &limit,
            &Facts {
                total: 400,
                amount: 601,
                ..SEND
            }
        ),
        Hold(OverLimit)
    );
    assert_eq!(
        may_send(
            &limit,
            &Facts {
                total: 1000,
                amount: 0,
                ..SEND
            }
        ),
        Go
    );
    assert_eq!(
        may_send(
            &limit,
            &Facts {
                total: 0,
                amount: 1000,
                ..SEND
            }
        ),
        Go
    );
    assert_eq!(
        may_send(
            &limit,
            &Facts {
                total: 0,
                amount: 1001,
                ..SEND
            }
        ),
        Hold(OverLimit)
    );
    assert_eq!(
        may_send(
            &limit,
            &Facts {
                total: 1001,
                amount: 0,
                ..SEND
            }
        ),
        Hold(OverLimit)
    );
    // The case of test T14: limit 10.00, 6.00 was paid, 6.00 more is asked.
    assert_eq!(
        may_send(
            &limit,
            &Facts {
                total: 600,
                amount: 600,
                ..SEND
            }
        ),
        Hold(OverLimit)
    );
    // Limit 0, the careful choice when nothing is given: only amount 0 goes.
    let zero = Rules {
        day_limit: 0,
        ..OPEN
    };
    assert_eq!(may_send(&zero, &SEND), Go);
    assert_eq!(
        may_send(&zero, &Facts { amount: 1, ..SEND }),
        Hold(OverLimit)
    );
}

#[test]
fn rule_10_edge_values() {
    // All ones = no limit, whatever the numbers.
    assert_eq!(
        may_send(
            &OPEN,
            &Facts {
                total: u64::MAX,
                amount: u64::MAX,
                ..SEND
            }
        ),
        Go
    );
    assert_eq!(
        may_send(
            &OPEN,
            &Facts {
                total: u64::MAX - 1,
                amount: 1,
                ..SEND
            }
        ),
        Go
    );
    // A sum too big for 64 bits is over every real limit; it must not wrap round to a small number.
    let limit = Rules {
        day_limit: u64::MAX - 1,
        ..OPEN
    };
    assert_eq!(
        may_send(
            &limit,
            &Facts {
                total: u64::MAX,
                amount: 1,
                ..SEND
            }
        ),
        Hold(OverLimit)
    );
    assert_eq!(
        may_send(
            &limit,
            &Facts {
                total: u64::MAX,
                amount: u64::MAX,
                ..SEND
            }
        ),
        Hold(OverLimit)
    );
    assert_eq!(
        may_send(
            &limit,
            &Facts {
                total: u64::MAX - 1,
                amount: 0,
                ..SEND
            }
        ),
        Go
    );
    assert_eq!(
        may_send(
            &limit,
            &Facts {
                total: u64::MAX - 2,
                amount: 1,
                ..SEND
            }
        ),
        Go
    );
    assert_eq!(
        may_send(
            &limit,
            &Facts {
                total: u64::MAX - 1,
                amount: 1,
                ..SEND
            }
        ),
        Hold(OverLimit)
    );
    let small = Rules {
        day_limit: 5,
        ..OPEN
    };
    assert_eq!(
        may_send(
            &small,
            &Facts {
                total: 1 << 63,
                amount: 1 << 63,
                ..SEND
            }
        ),
        Hold(OverLimit)
    );
}

#[test]
fn rule_11_go() {
    assert_eq!(may_send(&OPEN, &SEND), Go);
    let rules = Rules {
        only_after: 0b11,
        day_limit: 500,
        ..OPEN
    };
    assert_eq!(
        may_send(
            &rules,
            &Facts {
                has_read: 0b01,
                total: 100,
                amount: 400,
                ..SEND
            }
        ),
        Go
    );
}

#[test]
fn at_most_32_requests_of_a_world_wait() {
    assert_eq!(MAX_WAITING, 32);
    let hold = Rules {
        send: OnHold,
        ..OPEN
    };
    assert_eq!(
        may_send(
            &hold,
            &Facts {
                waiting: 31,
                ..SEND
            }
        ),
        Hold(AskFirst)
    );
    assert_eq!(
        may_send(
            &hold,
            &Facts {
                waiting: 32,
                ..SEND
            }
        ),
        Refuse(TooManyWait)
    );
    assert_eq!(
        may_send(
            &hold,
            &Facts {
                waiting: u32::MAX,
                ..SEND
            }
        ),
        Refuse(TooManyWait)
    );
    // Every reason to hold is turned into a refusal, and nothing else is.
    let full = Facts {
        waiting: 32,
        ..SEND
    };
    assert_eq!(
        may_send(
            &OPEN,
            &Facts {
                twin_unclear: Some(1),
                ..full
            }
        ),
        Refuse(TooManyWait)
    );
    assert_eq!(
        may_send(
            &Rules {
                only_after: 0,
                ..OPEN
            },
            &Facts {
                has_read: 1,
                ..full
            }
        ),
        Refuse(TooManyWait)
    );
    assert_eq!(
        may_send(
            &Rules {
                day_limit: 0,
                ..OPEN
            },
            &Facts { amount: 1, ..full }
        ),
        Refuse(TooManyWait)
    );
    assert_eq!(
        may_send(
            &Rules {
                read: OnHold,
                ..OPEN
            },
            &Facts {
                is_read: true,
                ..full
            }
        ),
        Refuse(TooManyWait)
    );
    assert_eq!(may_send(&OPEN, &full), Go);
    assert_eq!(
        may_send(
            &OPEN,
            &Facts {
                twin_unseen: Some(2),
                ..full
            }
        ),
        Answered(2)
    );
    assert_eq!(
        may_send(
            &OPEN,
            &Facts {
                once_same: Some(3),
                ..full
            }
        ),
        Answered(3)
    );
    assert_eq!(
        may_send(
            &OPEN,
            &Facts {
                once_other: Some(4),
                ..full
            }
        ),
        Refuse(OnceUsed(4))
    );
    assert_eq!(
        may_send(
            &OPEN,
            &Facts {
                looks_like: Some(5),
                ..full
            }
        ),
        Refuse(LooksLike(5))
    );
}

// ---- the order: the first rule that fits wins ----

/// The eleven rules as a list from top to bottom, written a second time and
/// in another way than in the crate. `None` = the rule does not fit.
fn by_the_list(r: &Rules, f: &Facts) -> Verdict {
    let mode = if f.is_read { r.read } else { r.send };
    let is_send = !f.is_read;
    let sum = f.total as u128 + f.amount as u128;
    let strangers = f.has_read & !r.only_after;
    let list: [Option<Verdict>; 15] = [
        (!r.on).then_some(Refuse(NotListed)),                 // 1
        (mode == Closed).then_some(Refuse(Why::Closed)),      // 1
        f.record_nearly_full.then_some(Refuse(RecordFull)),   // 1
        (f.is_read && mode == Free).then_some(Go),            // 2
        f.twin_unseen.filter(|_| f.is_read).map(Answered),    // 2: rule 5 ...
        f.is_read.then_some(Hold(AskFirst)),                  // 2: ... then hold
        (is_send && !f.form_ok).then_some(Refuse(BadForm)),   // 3
        f.once_same.map(Answered),                            // 4
        f.once_other.map(|n| Refuse(OnceUsed(n))),            // 4
        f.twin_unseen.map(Answered),                          // 5
        f.twin_unclear.map(|n| Hold(MaybeDone(n))),           // 6
        f.looks_like.map(|n| Refuse(LooksLike(n))),           // 7
        (mode == OnHold).then_some(Hold(AskFirst)),           // 8
        (strangers != 0).then_some(Hold(HasRead(strangers))), // 9
        (r.day_limit != u64::MAX && sum > r.day_limit as u128).then_some(Hold(OverLimit)), // 10
    ];
    match list.into_iter().flatten().next().unwrap_or(Go) {
        // 11
        Hold(_) if f.waiting >= 32 => Refuse(TooManyWait),
        verdict => verdict,
    }
}

#[test]
fn every_rule_wins_over_all_later_ones() {
    // Rules and facts in which every later rule would fit as well.
    let all_rules = Rules {
        on: true,
        read: OnHold,
        send: OnHold,
        only_after: 0,
        day_limit: 0,
    };
    let all = Facts {
        is_read: false,
        form_ok: false,
        amount: 1,
        total: 1,
        has_read: 1,
        once_same: Some(1),
        once_other: Some(2),
        twin_unseen: Some(3),
        twin_unclear: Some(4),
        looks_like: Some(5),
        waiting: 0,
        record_nearly_full: true,
    };
    // From the top: take away the reason of one rule after another.
    assert_eq!(
        may_send(
            &Rules {
                on: false,
                send: Closed,
                ..all_rules
            },
            &all
        ),
        Refuse(NotListed)
    );
    assert_eq!(
        may_send(
            &Rules {
                send: Closed,
                ..all_rules
            },
            &all
        ),
        Refuse(Why::Closed)
    );
    assert_eq!(may_send(&all_rules, &all), Refuse(RecordFull));
    let f = Facts {
        record_nearly_full: false,
        ..all
    };
    assert_eq!(may_send(&all_rules, &f), Refuse(BadForm));
    let f = Facts { form_ok: true, ..f };
    assert_eq!(may_send(&all_rules, &f), Answered(1));
    let f = Facts {
        once_same: None,
        ..f
    };
    assert_eq!(may_send(&all_rules, &f), Refuse(OnceUsed(2)));
    let f = Facts {
        once_other: None,
        ..f
    };
    assert_eq!(may_send(&all_rules, &f), Answered(3));
    let f = Facts {
        twin_unseen: None,
        ..f
    };
    assert_eq!(may_send(&all_rules, &f), Hold(MaybeDone(4)));
    let f = Facts {
        twin_unclear: None,
        ..f
    };
    assert_eq!(may_send(&all_rules, &f), Refuse(LooksLike(5)));
    let f = Facts {
        looks_like: None,
        ..f
    };
    assert_eq!(may_send(&all_rules, &f), Hold(AskFirst));
    let r = Rules {
        send: Free,
        ..all_rules
    };
    assert_eq!(may_send(&r, &f), Hold(HasRead(1)));
    let r = Rules { only_after: 1, ..r };
    assert_eq!(may_send(&r, &f), Hold(OverLimit));
    let r = Rules { day_limit: 2, ..r };
    assert_eq!(may_send(&r, &f), Go);
}

#[test]
fn every_small_case_agrees_with_the_list() {
    // All combinations of the values that can change a verdict: 2 * 3 * 3 * 2 * 2
    // rules and 2^10 * 3 * 2 facts, about 442,000 cases.
    let modes = [Closed, OnHold, Free];
    let mut cases = 0u32;
    for on in [false, true] {
        for read in modes {
            for send in modes {
                for only_after in [0, u64::MAX] {
                    for day_limit in [10, u64::MAX] {
                        let r = Rules {
                            on,
                            read,
                            send,
                            only_after,
                            day_limit,
                        };
                        for bits in 0..1024u32 {
                            let bit = |n: u32| bits & (1 << n) != 0;
                            for amount in [0, 10, 11] {
                                for waiting in [31, 32] {
                                    let f = Facts {
                                        is_read: bit(0),
                                        form_ok: bit(1),
                                        amount,
                                        total: bit(8) as u64,
                                        has_read: bit(2) as u64,
                                        once_same: bit(3).then_some(21),
                                        once_other: bit(4).then_some(22),
                                        twin_unseen: bit(5).then_some(23),
                                        twin_unclear: bit(6).then_some(24),
                                        looks_like: bit(9).then_some(25),
                                        waiting,
                                        record_nearly_full: bit(7),
                                    };
                                    assert_eq!(
                                        may_send(&r, &f),
                                        by_the_list(&r, &f),
                                        "{r:?} {f:?}"
                                    );
                                    cases += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases, 2 * 3 * 3 * 2 * 2 * 1024 * 3 * 2);
}

// ---- random values ----

/// The number of an older send, in one case of four.
fn number(dice: &mut Dice) -> Option<u32> {
    dice.one_in(4).then(|| dice.next() as u32)
}

fn random_case(dice: &mut Dice) -> (Rules, Facts) {
    let modes = [Closed, OnHold, Free, Free];
    let limit = dice.edge(&[1000]);
    let r = Rules {
        on: !dice.one_in(8),
        read: dice.pick(&modes),
        send: dice.pick(&modes),
        only_after: if dice.one_in(3) {
            u64::MAX
        } else {
            dice.next() | dice.next()
        },
        day_limit: limit,
    };
    let f = Facts {
        is_read: dice.one_in(3),
        form_ok: !dice.one_in(6),
        amount: dice.edge(&[limit, limit / 2]),
        total: dice.edge(&[limit, limit / 2, 0]),
        has_read: if dice.one_in(2) {
            0
        } else {
            dice.next() & dice.next() & dice.next()
        },
        once_same: number(dice),
        once_other: number(dice),
        twin_unseen: number(dice),
        twin_unclear: number(dice),
        looks_like: number(dice),
        waiting: dice.edge(&[32]) as u32,
        record_nearly_full: dice.one_in(10),
    };
    (r, f)
}

#[test]
fn random_cases_agree_with_the_list() {
    let mut dice = Dice::new("random_cases_agree_with_the_list", 0x5E4D_0001);
    let mut seen = [0u32; 5];
    for _ in 0..300_000 {
        let (r, f) = random_case(&mut dice);
        let verdict = may_send(&r, &f);
        assert_eq!(verdict, by_the_list(&r, &f), "{r:?} {f:?}");
        seen[match verdict {
            Go => 0,
            Hold(_) => 1,
            Answered(_) => 2,
            Refuse(TooManyWait) => 3,
            Refuse(_) => 4,
        }] += 1;
    }
    // The random cases must really reach every kind of verdict.
    assert!(
        seen.iter().all(|n| *n > 1000),
        "too few cases of one kind: {seen:?}"
    );
}

#[test]
fn random_cases_keep_the_promises() {
    // What must hold whatever the rules say in detail: nothing may go that
    // the owner's settings forbid. Written without looking at the rule list.
    let mut dice = Dice::new("random_cases_keep_the_promises", 0x5E4D_0002);
    let mut sends_gone = 0;
    for _ in 0..300_000 {
        let (r, f) = random_case(&mut dice);
        let mode: Mode = if f.is_read { r.read } else { r.send };
        match may_send(&r, &f) {
            Go => {
                assert!(
                    r.on && !f.record_nearly_full,
                    "went to a place that is off, or with a full record: {r:?} {f:?}"
                );
                assert_eq!(mode, Free, "went without the mode free: {r:?} {f:?}");
                if !f.is_read {
                    sends_gone += 1;
                    assert!(f.form_ok, "went with a bad form: {r:?} {f:?}");
                    assert!(
                        f.once_same.is_none() && f.once_other.is_none() && f.twin_unseen.is_none(),
                        "sent twice: {r:?} {f:?}"
                    );
                    assert!(
                        f.twin_unclear.is_none(),
                        "repeated an unclear send: {r:?} {f:?}"
                    );
                    assert!(
                        f.looks_like.is_none(),
                        "sent what looks like an older send: {r:?} {f:?}"
                    );
                    assert_eq!(
                        f.has_read & !r.only_after,
                        0,
                        "went after a place outside only_after was read: {r:?} {f:?}"
                    );
                    let sum = f.total as u128 + f.amount as u128;
                    assert!(
                        r.day_limit == u64::MAX || sum <= r.day_limit as u128,
                        "went over the day limit: {r:?} {f:?}"
                    );
                }
            }
            Hold(_) => assert!(
                f.waiting < MAX_WAITING && r.on && mode != Closed,
                "{r:?} {f:?}"
            ),
            Answered(n) => {
                assert!(r.on && mode != Closed, "{r:?} {f:?}");
                assert!(
                    f.once_same == Some(n) || f.twin_unseen == Some(n),
                    "answered from a send nobody named: {r:?} {f:?}"
                );
            }
            Refuse(_) => {}
        }
    }
    assert!(
        sends_gone > 1000,
        "only {sends_gone} sends went: the random cases are one-sided"
    );
}
