//! What may leave: every rule once by hand, and then long random days in which
//! some things must never happen.

use checks::Mode;
use pilot_door::door::{
    ANSWER_MOST, Answer, COPY_WITHIN, Caller, Door, Event, Request, State, WAITS_MOST, Why,
    YES_HOLDS, held,
};
use pilot_door::rules::{Amount, Rules};
use std::collections::BTreeMap;

const START: u64 = 1_766_842_000_000;
const DAY: u64 = 24 * 60 * 60 * 1000;

fn rules(send: Mode) -> Rules {
    let field = vec!["amount".to_string()];
    Rules {
        place: "bank".into(),
        read: Mode::Free,
        send,
        reads: vec![],
        amount: Some(Amount {
            field,
            cents: false,
        }),
        day_limit: Some(2000),
    }
}

fn by(sandbox: &str) -> Caller {
    Caller {
        sandbox: sandbox.into(),
        name: "demo".into(),
        program: "/usr/bin/curl".into(),
        request: "r".into(),
    }
}

fn pay(path: &str, body: &str, amount: Option<u64>) -> Request {
    let what = format!("POST https://bank.example{path}");
    Request {
        bytes: format!("{what}\n\n{body}").into_bytes(),
        what,
        once: None,
        is_read: false,
        amount,
    }
}

fn no(answer: &Answer) -> &str {
    match answer {
        Answer::Refuse(why) => why,
        other => panic!("{other:?} is no refusal"),
    }
}

fn wait(answer: Answer) -> u64 {
    match answer {
        Answer::Wait(send) => send,
        other => panic!("{other:?} does not wait"),
    }
}

/// OpenShell takes only these: 1 to 64 of a-z, 0-9 and `_`, a letter first.
fn is_code(code: &str) -> bool {
    let good = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_';
    (1..=64).contains(&code.len())
        && code.as_bytes()[0].is_ascii_lowercase()
        && code.bytes().all(good)
}

#[test]
fn one_yes_lets_one_request_go() {
    let (mut door, me, rules) = (Door::default(), by("a"), rules(Mode::Hold));
    let request = pay("/pay", "12", Some(1200));
    let send = wait(door.ask(START, &me, &rules, &request));
    // Asked again, it is the same send and not a second one.
    assert_eq!(
        door.ask(START + 1, &me, &rules, &request),
        Answer::Wait(send)
    );
    assert!(!door.yes(START + 2, send + 1), "there is no such send");
    assert!(door.yes(START + 2, send));
    assert!(!door.yes(START + 2, send), "it was let go already");
    assert_eq!(
        door.ask(START + 3, &me, &rules, &request),
        Answer::Pass(Some(send))
    );
    // A copy of the same call.
    let copy = door.ask(START + 4, &me, &rules, &request);
    assert_eq!(no(&copy), format!("already_on_its_way_as_{send}"));
    door.answered(START + 5, send, 200, 2, String::new());
    // The program has not got the answer, so it asks once more.
    let again = door.ask(START + 6, &me, &rules, &request);
    assert_eq!(
        no(&again),
        format!("already_sent_as_{send}_and_answered_200")
    );
    // Now it knows. The next one is meant, and waits like the first.
    let second = wait(door.ask(START + 7, &me, &rules, &request));
    assert_ne!(second, send);
    assert_eq!(
        door.earlier(second)
            .map(|(older, _)| older)
            .collect::<Vec<_>>(),
        [send]
    );
}

#[test]
fn a_no_is_told_once_and_a_repeat_is_a_new_question() {
    let (mut door, me, rules) = (Door::default(), by("a"), rules(Mode::Hold));
    let request = pay("/pay", "12", Some(1200));
    let send = wait(door.ask(START, &me, &rules, &request));
    assert!(door.no(START, send));
    let answer = door.ask(START + 1, &me, &rules, &request);
    assert_eq!(no(&answer), format!("the_owner_said_no_to_{send}"));
    assert_ne!(wait(door.ask(START + 2, &me, &rules, &request)), send);
}

#[test]
fn without_an_answer_a_repeat_waits_even_where_sending_is_free() {
    let (mut door, me, rules) = (Door::default(), by("a"), rules(Mode::Free));
    let request = pay("/pay", "5", Some(500));
    assert_eq!(
        door.ask(START, &me, &rules, &request),
        Answer::Pass(Some(1))
    );
    let copy = door.ask(START + COPY_WITHIN, &me, &rules, &request);
    assert_eq!(no(&copy), "already_on_its_way_as_1");
    // Two sandboxes may want the same at the same time.
    let other = door.ask(START + COPY_WITHIN, &by("b"), &rules, &request);
    assert_eq!(other, Answer::Pass(Some(2)));
    door.answered(START + COPY_WITHIN, 2, 200, 0, String::new());
    // But not when the first one has no answer for longer. Perhaps the agent
    // was started again in a new sandbox.
    let late = START + COPY_WITHIN + 1;
    let send = wait(door.ask(late, &by("c"), &rules, &request));
    assert_eq!(door.sends[&send].why, Some(Why::MayHaveDone(1)));
    assert!(door.no(late, send));
    // For the first sandbox it has failed when it asks again.
    let send = wait(door.ask(late, &me, &rules, &request));
    assert_eq!(door.sends[&1].state, State::Unclear);
    assert_eq!(door.sends[&send].why, Some(Why::MayHaveDone(1)));
    // The owner lets the repeat go: then nothing is unclear any more.
    assert!(door.yes(late, send));
    assert_eq!(
        door.ask(late, &me, &rules, &request),
        Answer::Pass(Some(send))
    );
    door.answered(late, send, 200, 0, String::new());
    door.told(late, send);
    assert_eq!(
        door.ask(late, &me, &rules, &request),
        Answer::Pass(Some(send + 1))
    );
}

#[test]
fn what_looks_like_a_send_that_waits_is_shown_as_such() {
    let (mut door, me, rules) = (Door::default(), by("a"), rules(Mode::Free));
    let first = pay("/pay?now=1", "5", Some(500));
    door.ask(START, &me, &rules, &first);
    // Several at the same time are normal.
    let other = pay("/pay?now=2", "5", Some(500));
    assert_eq!(door.ask(START, &me, &rules, &other), Answer::Pass(Some(2)));
    door.answered(START, 2, 200, 0, String::new());
    door.told(START, 2);
    // The first one never gets an answer.
    door.tick(START + ANSWER_MOST + 1);
    let third = pay("/pay?now=3", "5", Some(500));
    let send = wait(door.ask(START + ANSWER_MOST + 2, &me, &rules, &third));
    assert_eq!(door.sends[&send].why, Some(Why::LooksLike(1)));
    // Not for another address, and not for another sandbox.
    let elsewhere = pay("/hello", "5", Some(500));
    let answer = door.ask(START + ANSWER_MOST + 2, &me, &rules, &elsewhere);
    assert!(matches!(answer, Answer::Pass(_)), "{answer:?}");
    let answer = door.ask(START + ANSWER_MOST + 2, &by("b"), &rules, &third);
    assert!(matches!(answer, Answer::Pass(_)), "{answer:?}");
}

#[test]
fn the_limit_counts_all_sandboxes_and_a_whole_day() {
    let (mut door, rules) = (Door::default(), rules(Mode::Free));
    let ask = |door: &mut Door, at, who: &str, number: u32, amount| {
        let request = pay(&format!("/pay/{number}"), "x", amount);
        door.ask(at, &by(who), &rules, &request)
    };
    assert!(matches!(
        ask(&mut door, START, "a", 1, Some(1500)),
        Answer::Pass(_)
    ));
    let held = wait(ask(&mut door, START + 1, "b", 2, Some(501)));
    assert!(matches!(
        ask(&mut door, START + 2, "b", 3, Some(500)),
        Answer::Pass(_)
    ));
    assert_eq!(door.total("bank"), 2000);
    // An amount that nobody can read is no small one.
    wait(ask(&mut door, START + 3, "b", 4, None));
    // The owner may pass the limit.
    assert!(door.yes(START + 4, held));
    assert!(matches!(
        ask(&mut door, START + 5, "b", 2, Some(501)),
        Answer::Pass(_)
    ));
    assert_eq!(door.total("bank"), 2501);
    // The first one is a day old, then the others are.
    wait(ask(&mut door, START + DAY - 1, "a", 5, Some(1)));
    let answer = ask(&mut door, START + DAY, "a", 6, Some(999));
    assert!(matches!(answer, Answer::Pass(_)), "{answer:?}");
}

#[test]
fn an_idempotency_key_is_for_one_thing() {
    let (mut door, rules) = (Door::default(), rules(Mode::Free));
    let mut first = pay("/pay", "5", Some(500));
    first.once = Some("k1".into());
    assert_eq!(
        door.ask(START, &by("a"), &rules, &first),
        Answer::Pass(Some(1))
    );
    door.answered(START, 1, 201, 0, String::new());
    door.told(START, 1);
    // The same thing again, from another sandbox: it is done.
    let again = door.ask(START + 1, &by("b"), &rules, &first);
    assert_eq!(no(&again), "already_sent_as_1_and_answered_201");
    let mut other = pay("/pay", "6", Some(600));
    other.once = Some("k1".into());
    let answer = door.ask(START + 2, &by("a"), &rules, &other);
    assert_eq!(no(&answer), "idempotency_key_was_used_for_send_1");
    // At another server it is another key.
    let mut there = other.clone();
    there.what = "POST https://shop.example/pay".into();
    assert!(matches!(
        door.ask(START + 3, &by("a"), &rules, &there),
        Answer::Pass(_)
    ));
}

#[test]
fn a_yes_and_a_question_do_not_last_for_ever() {
    let (mut door, me, rules) = (Door::default(), by("a"), rules(Mode::Hold));
    let request = pay("/pay", "12", Some(1200));
    let send = wait(door.ask(START, &me, &rules, &request));
    door.yes(START, send);
    let late = START + YES_HOLDS + 1;
    let second = wait(door.ask(late, &me, &rules, &request));
    assert_ne!(second, send);
    assert_eq!(door.total("bank"), 0, "what never left does not count");
    door.tick(late + WAITS_MOST + 1);
    assert!(!door.yes(late + WAITS_MOST + 1, second));
}

#[test]
fn closed_is_closed_and_one_sandbox_cannot_fill_the_list() {
    let (mut door, me) = (Door::default(), by("a"));
    let closed = rules(Mode::Closed);
    let answer = door.ask(START, &me, &closed, &pay("/pay", "1", None));
    assert_eq!(no(&answer), "sending_is_closed_here");
    let read = Request {
        is_read: true,
        ..pay("/x", "", None)
    };
    assert_eq!(door.ask(START, &me, &closed, &read), Answer::Pass(None));
    let mut no_reads = rules(Mode::Hold);
    no_reads.read = Mode::Closed;
    assert_eq!(
        no(&door.ask(START, &me, &no_reads, &read)),
        "reading_is_closed_here"
    );
    let hold = rules(Mode::Hold);
    for number in 0..32 {
        wait(door.ask(START, &me, &hold, &pay(&format!("/{number}"), "1", Some(1))));
    }
    for (rules, amount) in [(&hold, Some(1)), (&rules_free(), None)] {
        let answer = door.ask(START, &me, rules, &pay("/more", "1", amount));
        assert_eq!(no(&answer), "too_many_requests_wait_for_the_owner");
    }
    wait(door.ask(START, &by("b"), &hold, &pay("/more", "1", Some(1))));
}

fn rules_free() -> Rules {
    rules(Mode::Free)
}

#[test]
fn a_read_can_wait_too() {
    let (mut door, me) = (Door::default(), by("a"));
    let mut rules = rules(Mode::Hold);
    rules.read = Mode::Hold;
    let read = Request {
        is_read: true,
        ..pay("/x", "", None)
    };
    let send = wait(door.ask(START, &me, &rules, &read));
    door.yes(START, send);
    assert_eq!(
        door.ask(START, &me, &rules, &read),
        Answer::Pass(Some(send))
    );
}

/// A number from 0 to `most` - 1, the same ones for the same seed.
struct Chance(u64);

impl Chance {
    fn below(&mut self, most: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % most
    }
}

type Left = (u64, u64, Vec<u8>, String, u64, bool);

/// What a watcher outside knows. It has its own simple idea of what is allowed.
#[derive(Default)]
struct Watcher {
    /// The time of each yes that is not used.
    yes: BTreeMap<u64, u64>,
    /// All that has left: number, time, bytes, sandbox, amount, by a yes.
    left: Vec<Left>,
    answered: Vec<u64>,
}

#[test]
fn on_random_days_nothing_leaves_that_must_not() {
    let seeds = match std::env::var("SEED") {
        Ok(seed) => vec![seed.parse().unwrap()],
        Err(_) => (1..=400).collect::<Vec<u64>>(),
    };
    let mut passed = 0;
    for seed in seeds {
        passed += day(seed);
    }
    assert!(
        passed > 2000 || std::env::var("SEED").is_ok(),
        "only {passed} have left"
    );
}

fn day(seed: u64) -> usize {
    let mut chance = Chance(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let (mut door, mut now) = (Door::default(), START);
    let mut events: Vec<(u64, Event)> = Vec::new();
    let mut watcher = Watcher::default();
    let mut requests = Vec::new();
    for path in ["/pay?a", "/pay?b", "/note"] {
        for amount in [Some(300), Some(900), None] {
            let mut request = pay(path, &format!("{amount:?}"), amount);
            if chance.below(4) == 0 {
                request.once = Some(format!("k{}", chance.below(3)));
            }
            requests.push(request);
        }
    }
    for step in 0..400 {
        let at = format!("seed {seed}, step {step}");
        now += match chance.below(12) {
            0..=6 => chance.below(3000),
            7..=9 => chance.below(60_000),
            10 => chance.below(30 * 60_000),
            _ => chance.below(DAY / 2),
        };
        // Now and then the clock of the computer is wrong for a while.
        let told = if chance.below(20) == 0 {
            now - chance.below(5000)
        } else {
            now
        };
        let who = by(["a", "b"][chance.below(2) as usize]);
        match chance.below(10) {
            0..=4 => {
                let rules = rules([Mode::Hold, Mode::Free][(chance.below(3) / 2) as usize]);
                let request = &requests[chance.below(requests.len() as u64) as usize];
                let answer = door.ask(told, &who, &rules, request);
                judge(&at, &mut watcher, &answer, now, &who, request);
            }
            5 | 6 => {
                let waiting: Vec<_> = door.waiting().map(|(number, _)| *number).collect();
                if !waiting.is_empty() {
                    let send = waiting[chance.below(waiting.len() as u64) as usize];
                    if chance.below(4) == 0 {
                        door.no(told, send);
                    } else if door.yes(told, send) {
                        watcher.yes.insert(send, now);
                    }
                }
            }
            7 | 8 => {
                let left = |state: State| matches!(state, State::Left | State::Unclear);
                let mut left = door.sends.iter().filter(|(_, send)| left(send.state));
                if let Some((send, _)) = left.next_back() {
                    let send = *send;
                    door.answered(told, send, 200, 0, String::new());
                    watcher.answered.push(send);
                    if chance.below(3) > 0 {
                        door.told(told, send);
                    }
                }
            }
            _ if chance.below(6) == 0 => {
                // The program is stopped and started again: only the record is left.
                events.append(&mut door.out);
                let mut again = Door::default();
                for (at, event) in &events {
                    again.learn(*at, event);
                }
                again.start(now, "test");
                door = again;
            }
            _ => door.tick(told),
        }
        events.append(&mut door.out);
        for who in ["a", "b"] {
            let waiting = door
                .waiting()
                .filter(|(_, send)| send.sandbox == who)
                .count();
            assert!(waiting <= 32, "{at}: {waiting} wait");
        }
        // The record alone gives the same door.
        let mut again = Door::default();
        for (at, event) in &events {
            again.learn(*at, event);
        }
        again.tick(now);
        door.tick(now);
        events.append(&mut door.out);
        assert_eq!(
            again.sends, door.sends,
            "{at}: the record says something else"
        );
    }
    watcher.left.len()
}

/// The promises, in the words of somebody who only sees what goes in and out.
fn judge(
    at: &str,
    watcher: &mut Watcher,
    answer: &Answer,
    now: u64,
    who: &Caller,
    request: &Request,
) {
    let send = match answer {
        Answer::Pass(Some(send)) => *send,
        Answer::Pass(None) => panic!("{at}: a send went as a read"),
        Answer::Wait(send) => return assert!(is_code(&held(*send)), "{at}"),
        Answer::Refuse(why) => return assert!(is_code(why), "{at}: {why}"),
    };
    let amount = request.amount.unwrap_or(0);
    let twice = watcher.left.iter().any(|(older, ..)| *older == send);
    assert!(!twice, "{at}: send {send} has left twice");
    let yes = watcher.yes.remove(&send);
    if let Some(yes) = yes {
        assert!(now - yes <= YES_HOLDS + 5000, "{at}: the yes was old");
    } else {
        assert!(
            request.amount.is_some(),
            "{at}: no amount, and nobody was asked"
        );
        let today = watcher
            .left
            .iter()
            .filter(|(_, went, ..)| now - went < DAY - 5000);
        let total: u64 = today.map(|(.., amount, _)| amount).sum();
        assert!(
            total + amount <= 2000,
            "{at}: {total} and {amount} without a question"
        );
        // What has left without an answer may have been done.
        let same = |(older, went, bytes, sandbox, ..): &&Left| {
            // Two sandboxes may do the same at the same time.
            let both = *sandbox != who.sandbox && now - went <= COPY_WITHIN + 5000;
            *bytes == request.bytes && !watcher.answered.contains(older) && !both
        };
        let open: Vec<u64> = watcher
            .left
            .iter()
            .filter(same)
            .map(|(older, ..)| *older)
            .collect();
        // Unless the owner has let a later one of the same bytes go.
        let settled = |older: &u64| {
            let later = |(number, _, bytes, .., yes): &Left| {
                number > older && *yes && *bytes == request.bytes
            };
            watcher.left.iter().any(later)
        };
        let open: Vec<_> = open.iter().filter(|older| !settled(older)).collect();
        assert!(
            open.is_empty(),
            "{at}: send {send} repeats {open:?} without a question"
        );
    }
    let sandbox = who.sandbox.clone();
    watcher.left.push((
        send,
        now,
        request.bytes.clone(),
        sandbox,
        amount,
        yes.is_some(),
    ));
}
