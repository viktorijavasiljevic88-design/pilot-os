//! What leaves, what waits, and what never leaves twice: the tests T08, T12,
//! T13, T14, T16 and T17 of the contract (section 16) on an ordinary
//! computer, with the real history and everybody else played by `pc/mod.rs`.
//!
//! `floor/door/tests/broken.py` leaves out one protection of the door at a
//! time, and one of the tests here must notice it.

mod pc;

use ::port::words::Reply;
use abi::kinds::{screen, tool};
use abi::rec;
use pc::{Pc, Rule, SECOND, in_every_order, new_disk, places};
use rt::Put;
use std::collections::{BTreeMap, BTreeSet};

/// Is this text in it? If not, the whole text is shown.
#[track_caller]
fn has(text: &str, part: &str) {
    assert!(text.contains(part), "{part:?} is not in: {text}");
}

#[track_caller]
fn has_not(text: &str, part: &str) {
    assert!(!text.contains(part), "{part:?} is in: {text}");
}

/// The bytes that the server of the bank gets for a payment.
fn payment(amount: &str, once: &str) -> String {
    let body = format!(r#"{{"amount":"{amount}","to":"alice","once":"{once}"}}"#);
    let length = body.len();
    format!(
        "POST /pay HTTP/1.1\r\nhost: bank.test\r\nuser-agent: pilot\r\nconnection: close\r\n\
         accept-encoding: identity\r\ncontent-length: {length}\r\ncontent-type: application/json\r\n\
         authorization: Bearer [key]\r\n\r\n{body}"
    )
}

#[test]
fn a_program_reads_and_sends() {
    in_every_order(|| {
        let mut pc = Pc::new();
        let text = pc.runs_to(0, "GET npm /express\nPOST notes /a hello", 0);
        has(&text, "\nHTTP/1.1 200 OK\nHTTP/1.1 200 OK\n");
        let log = &pc.outside.log;
        assert_eq!(log.len(), 2);
        let (host, read) = &log[0];
        let read = String::from_utf8_lossy(read);
        let wanted = "GET /express HTTP/1.1\r\nhost: npm.test\r\nuser-agent: pilot\r\nconnection: close\r\n\r\n";
        assert_eq!((&host[..], &read[..]), ("npm.test", wanted));
        let (host, send) = &log[1];
        let send = String::from_utf8_lossy(send);
        let wanted = "POST /a HTTP/1.1\r\nhost: notes.test\r\nuser-agent: pilot\r\nconnection: close\r\n\
             accept-encoding: identity\r\ncontent-length: 5\r\nauthorization: Bearer [key]\r\n\r\nhello";
        assert_eq!((&host[..], &send[..]), ("notes.test", wanted));
        let status = pc.status(0);
        has(&status, "\nread so far: npm, notes");
        has(
            &pc.sent(0, 0).text,
            "send 1 to notes (answered: HTTP/1.1 200 OK), from step 1, POST /a",
        );
        pc
    });
}

// --- T12: ask me, with the exact bytes -----------------------------------------

#[test]
fn t12a_the_card_shows_the_bytes_that_leave() {
    in_every_order(|| {
        let mut pc = Pc::new();
        // The limit is 10.00 a day.
        let reply = pc.pay(0, "12.34", "a1");
        assert!(reply.ok);
        has(
            &reply.text,
            "held: send 1 to bank, 12.34 waits for the owner: over the day limit",
        );
        assert_eq!(pc.outside.log.len(), 0);
        let card = pc.card(1).unwrap();
        assert_eq!((card.nth, card.of, card.world), (1, 1, 0));
        assert_eq!(
            (&card.place[..], &card.why[..]),
            ("bank", "over the day limit")
        );
        assert_eq!((card.amount, card.total, card.day_limit), (1_234, 0, 1_000));
        assert_eq!(
            String::from_utf8_lossy(&card.request),
            payment("12.34", "a1")
        );
        // A card that shows something else than what waits releases nothing.
        pc.screen_says(Put::new(screen::RELEASE, 0).u32(1).raw(&[7; 32]));
        has(
            pc.said.last().unwrap(),
            "send 1 is not what the card showed: nothing was done",
        );
        assert_eq!(pc.outside.log.len(), 0);

        let waits = pc.tool(0, tool::WAIT, |m| m.u32(1).u32(600));
        pc.sleep(100);
        assert!(pc.has(waits).is_none());
        pc.release(1);
        assert_eq!(pc.outside.log.len(), 1);
        assert_eq!(pc.outside.log[0].1, card.request);
        has(
            &pc.reply(waits).text,
            "answered: send 1 to bank, 12.34\nHTTP/1.1 200 OK\r\n\r\nPOST /pay {\"amount\":\"12.34\"",
        );

        // The owner says no.
        pc.pay(0, "11.00", "a2");
        pc.drop_it(2);
        assert!(pc.card(2).is_none());
        has(
            &pc.wait(0, 2, 600).text,
            "the owner said no: send 2 to bank, 11.00 does not leave",
        );
        assert_eq!(pc.got("11.00"), 0);

        // A program, and a place that always asks.
        let text = pc.runs_to(0, "POST news /post hello", 1);
        has(&text, "\n403 Held as send 3\n");
        has(
            &text,
            "\nheld: send 3 to news. Use wait with 3, then run the same command again.",
        );
        assert_eq!(pc.got("/post"), 0);
        has(&pc.card(3).unwrap().why, "you said: ask me first");
        pc.release(3);
        assert_eq!(pc.got("/post"), 1);
        let text = pc.runs_to(0, "POST news /post hello", 0);
        has(&text, "\nHTTP/1.1 200 OK\n");
        has(
            &text,
            "\nanswered from the record: send 3 to news. It did not leave again.",
        );
        assert_eq!(pc.got("/post"), 1);
        pc
    });
}

#[test]
fn t12b_a_command_goes_on_where_it_was() {
    in_every_order(|| {
        let mut pc = Pc::new();
        let command = "POST notes /one 1\nPOST news /two 2\nPOST news /three 3";
        has(
            &pc.runs_to(0, command, 1),
            "HTTP/1.1 200 OK\n403 Held as send 2\n",
        );
        pc.release(2);
        has(
            &pc.runs_to(0, command, 1),
            "HTTP/1.1 200 OK\nHTTP/1.1 200 OK\n403 Held as send 3\n",
        );
        pc.release(3);
        pc.runs_to(0, command, 0);
        for path in ["/one", "/two", "/three"] {
            assert_eq!(pc.got(path), 1, "{path}");
        }
        // The server cuts the line at the second one.
        let command = "POST notes /four 4\nPOST notes /cut 5";
        has(
            &pc.runs_to(0, command, 1),
            "\nunclear: send 5 to notes may have been sent (the line was cut).",
        );
        has(
            &pc.runs_to(0, command, 1),
            "HTTP/1.1 200 OK\n403 Held as send 6\n",
        );
        assert_eq!((pc.got("/four"), pc.got("/cut")), (1, 1));
        has(
            &pc.card(6).unwrap().why,
            "send 5 may already have done this",
        );
        pc
    });
}

#[test]
fn t12c_what_a_read_is() {
    in_every_order(|| {
        let mut pc = Pc::new();
        pc.runs_to(0, "POST news /x/git-upload-pack want", 0);
        assert_eq!(pc.got("/x/git-upload-pack"), 1);
        let text = pc.runs_to(0, "POST news /x/git-receive-pack?/git-upload-pack want", 1);
        has(&text, "403 Held as send 1");
        assert_eq!(pc.got("receive"), 0);
        has(
            &pc.runs_to(0, "GET notes /a body", 1),
            "403 Refused: a GET or HEAD has no body",
        );
        has(
            &pc.runs_to(0, "POST npm /a body", 1),
            "403 Refused: this place is closed for this kind of request",
        );
        has(
            &pc.runs_to(0, "GET 9 /a", 1),
            "403 Refused: this place is not in the list, or it is switched off",
        );
        has(
            &pc.runs_to(0, "POST bank /pay {}", 1),
            "403 Refused: this place takes only its form, from the tool send",
        );
        pc
    });
}

// --- T13: nothing is sent twice by accident ---------------------------------------

#[test]
fn t13a_the_same_payment_again() {
    in_every_order(|| {
        let mut pc = Pc::new();
        pc.runs_to(0, "sleep 1", 0);
        has(
            &pc.pay(0, "5.00", "a1").text,
            "answered: send 1 to bank, 5.00\nHTTP/1.1 200 OK",
        );
        pc.runs_to(0, "sleep 1", 0);
        let text = pc.back(0, 1).text;
        has(
            &text,
            "\nLeft and cannot be undone: send 1 to bank, 5.00 (answered: HTTP/1.1 200 OK).",
        );
        has(
            &text,
            "\nRead so far: bank. Going back does not change that.",
        );
        let text = pc.pay(0, "5.00", "a1").text;
        has(
            &text,
            "This is send 1 from the tool send. Nothing new has left.",
        );
        has(&text, "\nanswered: send 1 to bank, 5.00\nHTTP/1.1 200 OK");
        let reply = pc.pay(0, "6.00", "a1");
        assert!(!reply.ok);
        has(
            &reply.text,
            "why: this value of once was already used by send 1\nchanged: nothing. Nothing has left\n",
        );
        assert_eq!(pc.outside.log.len(), 1);
        pc
    });
}

#[test]
fn t13b_after_going_back_the_first_try_is_answered_from_the_record() {
    in_every_order(|| {
        let mut pc = Pc::new();
        pc.runs_to(0, "sleep 1", 0);
        pc.runs_to(0, "POST notes /a same", 0);
        pc.back(0, 1);
        has(
            &pc.runs_to(0, "POST notes /a same", 0),
            "answered from the record: send 1 to notes.",
        );
        assert_eq!(pc.outside.log.len(), 1);
        // Now it has seen the answer. So this one is meant.
        pc.runs_to(0, "POST notes /a same", 0);
        assert_eq!(pc.outside.log.len(), 2);
        pc
    });
}

#[test]
fn t13c_the_same_thing_with_another_number_in_it() {
    in_every_order(|| {
        let mut pc = Pc::new();
        let command = "POST notes /a number %n";
        pc.runs_to(0, "sleep 1", 0);
        pc.runs_to(0, command, 0);
        pc.back(0, 1);
        let text = pc.runs_to(0, command, 1);
        has(&text, "409 Looks like send 1: it looks like send 1");
        has(
            &text,
            "\nrefused: a request to notes, because it looks like send 1. Look at it with sent.",
        );
        // Twice in one command is no better.
        pc.runs_to(0, command, 1);
        assert_eq!(pc.outside.log.len(), 1);
        let text = pc.sent(0, 1).text;
        has(
            &text,
            "\nasked by step 2\nwhat was asked:\nPOST /a HTTP/1.1",
        );
        has(&text, "\nwhat came back:\nHTTP/1.1 200 OK");
        pc.runs_to(0, command, 0);
        assert_eq!(pc.outside.log.len(), 2);
        pc
    });
}

#[test]
fn t13d_a_program_that_waits_for_its_answer_gets_it_after_going_back() {
    in_every_order(|| {
        let mut pc = Pc::new();
        pc.outside.slow = true;
        let id = pc.starts(0, "POST notes /slow it", 100);
        // The timer saves the world while the program waits.
        pc.sleep(12);
        assert_eq!(pc.outside.log.len(), 1);
        pc.outside.slow = false;
        let reply = pc.reply(id);
        has(&reply.text, "exit 0, ");
        let text = pc.back(0, reply.moment - 1).text;
        has(&text, "Still running here: job 1.");
        pc.sleep(1);
        let job = pc.tool(0, tool::JOB, |m| m.u32(1).u32(10).u8(0));
        let text = pc.reply(job).text;
        has(&text, "job 1: exit 0, ");
        has(&text, "answered from the record: send 1 to notes.");
        assert_eq!(pc.outside.log.len(), 1);
        pc
    });
}

#[test]
fn t13e_a_send_without_a_clear_end() {
    in_every_order(|| {
        let rules = places().into_iter().map(|rule| match rule.name {
            "bank" => Rule {
                form: "/silent",
                ..rule
            },
            _ => rule,
        });
        let mut pc = Pc::start(new_disk(&rules.collect::<Vec<_>>()));
        pc.set_key(2, b"sealed 2");
        let id = pc.form(
            0,
            "bank",
            &[("amount", "5.00"), ("to", "bob"), ("once", "a1")],
        );
        let text = pc.reply(id).text;
        has(
            &text,
            "on its way: send 1 to bank, 5.00 has no answer yet. Use wait with 1",
        );
        let mut pc = pc.cut();
        assert_eq!(pc.alert(), "SEND 1 MAY HAVE BEEN SENT");
        has(
            &pc.status(0),
            "send 1 to bank, 5.00 (may have been sent), from the tool send, POST /silent",
        );
        let again = [("amount", "5.00"), ("to", "bob"), ("once", "a1")];
        let id = pc.form(0, "bank", &again);
        has(
            &pc.reply(id).text,
            "held: send 2 to bank, 5.00 waits for the owner: send 1 may already have done this.",
        );
        pc.drop_it(2);
        let id = pc.form(0, "bank", &again);
        has(
            &pc.reply(id).text,
            "held: send 3 to bank, 5.00 waits for the owner: send 1 may already have done this.",
        );
        assert_eq!(pc.outside.log.len(), 1);
        // After a yes nothing is unclear about send 1 any more, but now about send 3.
        pc.release(3);
        assert_eq!(pc.outside.log.len(), 2);
        has_not(&pc.status(0), "send 1 to bank");
        pc
    });
}

#[test]
fn t13f_a_start_in_the_middle_of_a_command() {
    in_every_order(|| {
        let mut pc = Pc::new();
        let command = "POST notes /a one\nsleep 30\nPOST notes /b two";
        pc.starts(0, command, 100);
        pc.sleep(12);
        let mut pc = pc.cut();
        let reply = pc.run(0, command);
        assert!(!reply.ok);
        // What had left before that moment, the world knows.
        has(
            &reply.text,
            "changed: what came after that moment is undone. No step is done there. Still running here: job 1.\n",
        );
        let job = pc.tool(0, tool::JOB, |m| m.u32(1).u32(100).u8(0));
        has(&pc.reply(job).text, "job 1: exit 0, ");
        assert_eq!((pc.got("/a"), pc.got("/b")), (1, 1));
        assert_eq!(pc.outside.log.len(), 2);
        pc
    });
}

// --- T14: one total for all worlds ---------------------------------------------------

#[test]
fn t14a_one_total_for_both_worlds() {
    in_every_order(|| {
        let mut pc = Pc::new();
        for w in [0, 1] {
            pc.runs_to(w, "sleep 1", 0);
        }
        has(
            &pc.pay(0, "6.00", "a").text,
            "answered: send 1 to bank, 6.00",
        );
        has(
            &pc.pay(1, "6.00", "b").text,
            "held: send 2 to bank, 6.00 waits for the owner: over the day limit",
        );
        pc.runs_to(0, "sleep 1", 0);
        pc.back(0, 1);
        has(&pc.pay(0, "6.00", "c").text, "held: send 3 ");
        let mut pc = pc.cut();
        has(&pc.pay(1, "6.00", "d").text, "held: send 4 ");
        let card = pc.card(4).unwrap();
        assert_eq!((card.amount, card.total, card.day_limit), (600, 600, 1_000));
        assert_eq!((card.nth, card.of), (3, 3));
        assert_eq!(pc.outside.log.len(), 1);
        has(
            &pc.status(1),
            "sending is free up to 10.00 a day, 6.00 so far, as long as nothing else than npm, bank was read",
        );
        // Only the bank has amounts: only there a total says something.
        has(
            &pc.status(1),
            "\n  notes, http://notes.test/: reading is free; sending is free\n",
        );
        assert_eq!(pc.strip_texts()[0], "bank 6.00 of 10.00");
        pc
    });
}

#[test]
fn t14b_two_payments_at_the_same_moment() {
    in_every_order(|| {
        let mut pc = Pc::new();
        pc.brake = true;
        let fields = |once| [("amount", "6.00"), ("to", "alice"), ("once", once)];
        let one = pc.form(0, "bank", &fields("a"));
        let two = pc.form(1, "bank", &fields("b"));
        pc.sleep(20);
        assert_eq!(pc.outside.log.len(), 0, "it has left and is in no record");
        pc.brake = false;
        has(&pc.reply(one).text, "answered: send 1 to bank, 6.00");
        has(
            &pc.reply(two).text,
            "held: send 2 to bank, 6.00 waits for the owner: over the day limit",
        );
        assert_eq!(pc.outside.log.len(), 1);
        pc
    });
}

// --- T16: what was read stays known ------------------------------------------------------

#[test]
fn t16a_going_back_does_not_forget_what_was_read() {
    in_every_order(|| {
        let mut pc = Pc::new();
        pc.runs_to(0, "sleep 1", 0);
        pc.runs_to(0, "GET news /today", 0);
        has(
            &pc.back(0, 1).text,
            "\nRead so far: news. Going back does not change that.",
        );
        has(
            &pc.pay(0, "1.00", "a").text,
            "held: send 1 to bank, 1.00 waits for the owner: has read news",
        );
        assert_eq!(pc.card(1).unwrap().has_read, "news");
        pc.clear();
        has(
            &pc.pay(0, "1.00", "b").text,
            "answered: send 2 to bank, 1.00",
        );
        pc
    });
}

#[test]
fn t16b_one_label_for_both_worlds() {
    in_every_order(|| {
        let mut pc = Pc::new();
        pc.runs_to(1, "GET news /today", 0);
        has(
            &pc.pay(0, "1.00", "a").text,
            "held: send 1 to bank, 1.00 waits for the owner: has read news",
        );
        pc
    });
}

#[test]
fn t16c_an_answer_from_the_record_was_read_too() {
    in_every_order(|| {
        let mut pc = Pc::new();
        pc.runs_to(0, "sleep 1", 0);
        pc.runs_to(0, "POST news /a hello", 1);
        pc.release(1);
        pc.back(0, 1);
        pc.clear();
        pc.runs_to(0, "POST news /a hello", 0);
        assert_eq!(pc.got("/a"), 1);
        has(
            &pc.pay(0, "1.00", "a").text,
            "held: send 2 to bank, 1.00 waits for the owner: has read news",
        );
        pc
    });
}

// --- T08: record first -----------------------------------------------------------------------

/// Has a request with these bytes arrived although the record does not know it?
fn has_arrived(pc: &Pc, request: &[u8]) -> bool {
    let arrived = pc.outside.log.iter().filter(|(_, there)| there == request);
    let known = pc.left().into_iter();
    let known = known.filter(|(_, there, end)| there == request && *end == Some(rec::COMPLETE));
    arrived.count() > known.count()
}

/// The owner looks at every card. A request that may have left before waits
/// until the owner has asked the server: what has arrived is dropped, so
/// the command that wants it cannot go on. True: nothing was dropped.
fn owner_decides(pc: &mut Pc) -> bool {
    let mut all = true;
    while let Some(card) = pc.waiting().first().and_then(|send| pc.card(*send)) {
        let again = card.why.contains("may already have done this");
        if again && has_arrived(pc, &card.request) {
            pc.drop_it(card.send);
            all = false;
        } else {
            pc.release(card.send);
        }
    }
    all
}

/// What a command says at its end. If it runs on as a job, the agent waits for that.
fn at_its_end(pc: &mut Pc, w: usize, mut reply: Reply) -> Reply {
    loop {
        let job = ["Still running here: job ", " as job ", ": job "]
            .iter()
            .find_map(|start| {
                let (_, rest) = reply.text.split_once(start)?;
                let end = rest.find(|c: char| !c.is_ascii_digit())?;
                let running = !reply.text.contains(": exit ");
                rest[..end].parse().ok().filter(|_| running)
            });
        let Some(job) = job else {
            return reply;
        };
        let id = pc.tool(w, tool::JOB, |m| m.u32(job).u32(60).u8(0));
        reply = pc.reply(id);
    }
}

/// Has this command done its work? The news after a start says so too: the
/// power may have failed when it had ended and before the agent heard it.
fn is_done(reply: &Reply, command: &str) -> bool {
    let (command, text) = (command.replace('\n', " "), &reply.text);
    let was = "The last step that is done there: step ";
    let before = |rest: &str| {
        let (_, rest) = rest.split_once(", ").unwrap();
        rest.starts_with(&format!("exit 0: run {command}."))
    };
    match reply.ok {
        true => text.contains("exit 0, "),
        false => text.split_once(was).is_some_and(|(_, rest)| before(rest)),
    }
}

/// An agent that wants this command done, and does what the answers say.
/// False: the owner has said no.
fn finish(pc: &mut Pc, w: usize, command: &str) -> bool {
    for _ in 0..30 {
        let reply = pc.run(w, command);
        let reply = at_its_end(pc, w, reply);
        if is_done(&reply, command) {
            return true;
        }
        if !owner_decides(pc) {
            return false;
        }
    }
    panic!("the agent does not come to an end with {command}");
}

#[test]
fn t08_the_power_fails_at_every_write() {
    let command = "POST notes /a one\nGET npm /b\nsleep 11\nPOST news /c two\nPOST notes /d three";
    let (mut cuts, mut unclear) = (0, 0);
    for order in 1..=8 {
        for after in 0.. {
            let mut pc = Pc::new();
            pc.mix = Some(order);
            pc.runs_to(0, "sleep 1", 0);
            pc.cut_after(after);
            let id = pc.starts(0, command, 60);
            pc.reply_or_dead(id);
            if pc.is_dead() {
                cuts += 1;
                pc = pc.cut();
                unclear += pc.alert().ends_with("MAY HAVE BEEN SENT") as u32;
            }
            pc.disk.get().good = None;
            let ends = finish(&mut pc, 0, command);
            for path in ["/a", "/c", "/d"] {
                let got = pc.got(path);
                let good = got == 1 || got == 0 && !ends;
                assert!(good, "order {order}, cut {after}: {got} times {path}");
            }
            pc.check();
            if pc.starts == 1 {
                break;
            }
        }
    }
    assert!(
        cuts > 150 && unclear > 10,
        "{cuts} cuts, {unclear} times unclear"
    );
}

// --- T13 and T17: random days ---------------------------------------------------------------------

/// A random number generator that needs no crate.
struct Dice(u64);

impl Dice {
    fn throw(&mut self, sides: u64) -> u64 {
        let (a, b) = (6_364_136_223_846_793_005, 1_442_695_040_888_963_407);
        self.0 = self.0.wrapping_mul(a).wrapping_add(b);
        (self.0 >> 33) % sides
    }
}

/// The random days of a test. `SEEDS=1000-2000` tries others. A build
/// without `--release` is much slower, so it does fewer.
fn seeds(most: u64) -> std::ops::RangeInclusive<u64> {
    let Ok(wanted) = std::env::var("SEEDS") else {
        return 1..=if cfg!(debug_assertions) {
            most / 3
        } else {
            most
        };
    };
    let (first, last) = wanted.split_once('-').expect("SEEDS=first-last");
    first.parse().unwrap()..=last.parse().unwrap()
}

/// An agent with a list of commands. It goes back, the world breaks, the
/// power fails, a sender breaks: every request arrives as often as it stands
/// in the list, also when two of them are equal.
#[test]
fn t13_an_agent_that_does_its_work_again_and_again() {
    let (mut undone, mut unclear, mut alike) = (0, 0, 0usize);
    for seed in seeds(60) {
        let mut dice = Dice(seed);
        let mut pc = Pc::new();
        pc.mix = Some(seed);
        // `/same` stands there several times. A request with a new number in it stands alone:
        // when it comes again, the agent looks what it was and does not ask any more.
        let mut line = |n: usize, i: usize| match dice.throw(9) {
            0 | 1 => format!("POST news /{n}-{i}| x"),
            2 => String::from("GET npm /something"),
            3 => format!("sleep 4\nPOST notes /{n}-{i}| x"),
            4 | 5 => String::from("POST notes /same| x"),
            6 if i == 0 => format!("POST notes /{n}-stamp| %n"),
            _ => format!("POST notes /{n}-{i}| x"),
        };
        let mut command = |n: usize| {
            let first = line(n, 0);
            let more = if first.contains('%') { 0 } else { n % 4 };
            let more = (1..=more).map(|i| line(n, i).replace("%n", "x"));
            [first]
                .into_iter()
                .chain(more)
                .collect::<Vec<_>>()
                .join("\n")
        };
        let commands: Vec<String> = (0..12).map(&mut command).collect();
        // The commands that are done in the present state of the world, and the moment before each.
        let (mut next, mut moments) = (0, vec![0]);
        let mut said_no = BTreeSet::new();
        let mut rounds = 0;
        while next < commands.len() {
            rounds += 1;
            assert!(rounds < 300, "seed {seed}: it never ends\n{}", pc.story());
            let event = dice.throw(12);
            if event == 0 && next > 0 {
                // It goes back and does everything after that again.
                let to = dice.throw(next as u64) as usize;
                pc.back(0, moments[to]);
                undone += next - to;
                next = to;
                moments.truncate(to + 1);
                continue;
            }
            match event {
                1 => pc.cut_after(dice.throw(12)),
                2 => pc.outside.slow = !pc.outside.slow,
                _ => {}
            }
            let id = pc.starts(0, &commands[next], 100);
            match event {
                3 => {
                    pc.sleep(dice.throw(6));
                    pc.breaks(0);
                }
                4 => pc.fresh(5 + dice.throw(4) as u32),
                5 => {
                    pc.stop();
                    pc.sleep(dice.throw(1_000));
                    pc.go();
                }
                _ => {}
            }
            let reply = pc.reply_or_dead(id);
            if pc.is_dead() {
                pc = pc.cut();
                unclear += pc.alert().ends_with("MAY HAVE BEEN SENT") as u32;
                continue;
            }
            pc.disk.get().good = None;
            let reply = reply.unwrap();
            if reply
                .text
                .contains("next: go back to an older moment with back")
            {
                pc.back(0, moments[next]); // it broke three times
                continue;
            }
            // After a start or a break it may run on as a job.
            let reply = at_its_end(&mut pc, 0, reply);
            let mut done = is_done(&reply, &commands[next]);
            if let Some((_, like)) = reply.text.split_once(" looks like send ") {
                alike += 1;
                let end = like.find(|c: char| !c.is_ascii_digit()).unwrap();
                let text = pc.sent(0, like[..end].parse().unwrap()).text;
                has(&text, &format!("/{next}-stamp| HTTP/1.1"));
                // It has been done, or nobody knows it. Then somebody asks the server.
                done = !text.starts_with("unclear") || pc.got(&format!("/{next}-stamp|")) > 0;
            }
            if done || !owner_decides(&mut pc) {
                if !done {
                    said_no.insert(next);
                }
                // Where the command has ended, or where the job has ended that did it.
                moments.push(reply.moment);
                next += 1;
            }
        }
        let mut wanted = BTreeMap::new();
        for (n, command) in commands.iter().enumerate() {
            for line in command.lines().filter(|line| line.starts_with("POST")) {
                let path = line.split(' ').nth(2).unwrap();
                let (all, sure) = wanted.entry(path).or_insert((0, 0));
                *all += 1;
                *sure += !said_no.contains(&n) as usize;
            }
        }
        for (path, (all, sure)) in wanted {
            let got = pc.got(&format!(" {path}"));
            let good = (sure..=all).contains(&got);
            assert!(
                good,
                "seed {seed}: {got} times {path}, not {all}\n{}",
                pc.story()
            );
        }
        pc.check();
    }
    let days = seeds(60).count();
    assert!(
        undone > days && unclear as usize > days / 12 && alike > days / 12,
        "{days} days: {undone} undone, {unclear} times unclear, {alike} alike"
    );
}

// --- T17: what left is in the record, and nothing else ----------------------------------------------

/// What this test knows of a send, from the record alone.
#[derive(Clone, Debug)]
struct Seen {
    place: u8,
    request: Vec<u8>,
    once: String,
    amount: u64,
    /// `w`aits, `g`o, `l`eft, `c`omplete, `n`ever left, `u`nclear, `s`ettled, `o`ver.
    state: char,
    went: Option<u64>,
}

/// Reads the record from the start and looks at every decision once more. It
/// knows the rules of 10.2 for one bank and one place that always asks.
fn judge(records: &[histfmt::Rec], rules: &[Rule]) {
    const DAY: u64 = 24 * 60 * 60 * SECOND;
    let (mut sends, mut label) = (BTreeMap::<u32, Seen>::new(), 0u64);
    let mut reads = BTreeMap::new();
    for r in records {
        let (no, mut get) = (r.no, histfmt::Get(&r.body));
        match r.kind {
            rec::CLEAR => label = 0,
            rec::BOOT => {
                // Only `close_what_was_open` may end these now.
                assert!(sends.values().all(|send| send.state != 'x'));
            }
            rec::READ => {
                let (number, _, place) = (get.u32().unwrap(), get.u8(), get.u8().unwrap());
                label |= 1 << place;
                assert!(reads.insert(number, (place, 'l')).is_none(), "record {no}");
            }
            rec::ASK => {
                let (number, _, place) = (get.u32().unwrap(), get.u8(), get.u8().unwrap());
                get.u32().unwrap();
                let (verdict, other) = (get.u8().unwrap(), get.u32().unwrap());
                get.str().unwrap();
                let (amount, once) = (get.u64().unwrap(), get.str().unwrap());
                let once = String::from_utf8_lossy(once).into_owned();
                let request = get.str().unwrap();
                if number == 0 {
                    label |= if verdict == rec::VERDICT_ANSWERED {
                        1 << place
                    } else {
                        0
                    };
                    assert!(other == 0 || sends.contains_key(&other), "record {no}");
                    continue;
                }
                let rule = &rules[place as usize - 1];
                let there = sends.values().filter(|send| send.place == place);
                let twin =
                    |send: &&Seen| send.request == request || !once.is_empty() && send.once == once;
                let unclear = there.clone().filter(twin).any(|send| send.state == 'u');
                let used = |send: &&Seen| {
                    !once.is_empty() && send.once == once && "wglc".contains(send.state)
                };
                assert!(
                    !there.clone().any(|send| used(&send)),
                    "record {no}: {once} comes twice"
                );
                let today = there.filter(|send| send.state != 'n');
                let today = today.filter(|send| send.went.is_some_and(|went| r.time - went < DAY));
                let total: u64 = today.map(|send| send.amount).sum();
                if verdict == rec::VERDICT_GO {
                    assert_eq!(rule.send, 2, "record {no}: it had to ask");
                    assert_eq!(
                        label & !rule.only_after,
                        0,
                        "record {no}: it has read too much"
                    );
                    assert!(
                        rule.day_limit - total >= amount,
                        "record {no}: over the limit"
                    );
                    assert!(!unclear, "record {no}: it may have been done already");
                }
                let go = verdict == rec::VERDICT_GO;
                let (state, went) = (if go { 'g' } else { 'w' }, go.then_some(r.time));
                let request = request.to_vec();
                let new = Seen {
                    place,
                    request,
                    once,
                    amount,
                    state,
                    went,
                };
                assert!(sends.insert(number, new).is_none(), "record {no}");
                let waiting = sends.values().filter(|send| send.state == 'w').count();
                assert!(waiting <= 64, "record {no}: {waiting} wait");
            }
            rec::DECIDE => {
                let (number, what) = (get.u32().unwrap(), get.u8().unwrap());
                let send = sends.get_mut(&number).unwrap();
                assert_eq!(send.state, 'w', "record {no}");
                send.state = if what == rec::RELEASE { 'g' } else { 'o' };
                if what == rec::RELEASE {
                    send.went = Some(r.time);
                    let (place, request, once) =
                        (send.place, send.request.clone(), send.once.clone());
                    let twin = |send: &Seen| {
                        let same = send.request == request || !once.is_empty() && send.once == once;
                        send.place == place && same && send.state == 'u'
                    };
                    // The owner knows now what became of the first of them.
                    if let Some(send) = sends.values_mut().find(|send| twin(send)) {
                        send.state = 's';
                    }
                }
            }
            rec::SENDING => {
                let send = sends.get_mut(&get.u32().unwrap()).unwrap();
                assert_eq!(send.state, 'g', "record {no}: it had no yes");
                send.state = 'l';
                label |= 1 << send.place;
            }
            rec::ANSWER => {
                let (of, number, result) = (get.u8(), get.u32().unwrap(), get.u8().unwrap());
                let end = ['c', 'n', 'u'][result as usize];
                let (place, state) = match of {
                    Some(rec::OF_READ) => {
                        reads.get_mut(&number).map(|(place, state)| (place, state))
                    }
                    _ => sends
                        .get_mut(&number)
                        .map(|send| (&mut send.place, &mut send.state)),
                }
                .unwrap();
                assert!(
                    *state == 'l' || (*state, end) == ('g', 'n'),
                    "record {no}: {state} {end}"
                );
                (*state, label) = (end, label | 1 << *place);
            }
            rec::SHOWN => {
                let send = &sends[&get.u32().unwrap()];
                label |= if "cus".contains(send.state) {
                    1 << send.place
                } else {
                    0
                };
            }
            _ => {}
        }
    }
}

/// The lists of the owner and of the agents. After a start they must be the
/// same. Only why something went wrong outside is not in the record.
fn lists(pc: &mut Pc) -> Vec<String> {
    let mut all = Vec::new();
    for view in 1..=4 {
        all.extend(pc.show(view));
    }
    for w in [0, 1] {
        all.extend(pc.sent(w, 0).text.lines().map(String::from));
    }
    for line in &mut all {
        for state in ["(may have been sent", "(never left"] {
            if let Some((start, rest)) = line.split_once(state) {
                let (_, rest) = rest.split_once(')').unwrap();
                *line = format!("{start}{state}){rest}");
            }
        }
    }
    all
}

#[test]
fn t17_a_random_day() {
    let names = ["npm", "bank", "news", "notes", "web", "fake"];
    let (mut cuts, mut same) = (0, 0);
    for seed in seeds(60) {
        let mut dice = Dice(seed);
        let mut pc = Pc::new();
        pc.mix = Some(seed);
        // The calls that have no answer yet, and the newest moment of each world.
        let (mut open, mut newest) = (BTreeSet::new(), [0u32; 2]);
        for event in 0..200 {
            let w = dice.throw(2) as usize;
            let sends = pc.left().len() as u64 + 3;
            let send = 1 + dice.throw(sends) as u32;
            let mut asks = None;
            match dice.throw(30) {
                0..9 if open.len() < 6 => {
                    let mut line = |_| {
                        let place = names[dice.throw(6) as usize];
                        let path = ["/a", "/a?x=%n", "/error", "/cut", "/none", "/big", "/slow"];
                        let path = path[dice.throw(7) as usize];
                        let body = ["one", "two", "%n"][dice.throw(3) as usize];
                        match dice.throw(5) {
                            0 | 1 => format!("GET {place} {path}"),
                            2 => format!("HEAD {place} {path}"),
                            3 if place != "bank" => format!("POST {place} {path} {body}"),
                            _ => format!("sleep {}", dice.0 % 13),
                        }
                    };
                    let lines: Vec<String> = (0..1 + event % 4).map(&mut line).collect();
                    asks = Some(pc.starts(w, &lines.join("\n"), 1 + dice.throw(40) as u32));
                }
                9 | 10 => {
                    let (amount, once) = (1 + dice.throw(7), dice.throw(12));
                    let fields = [
                        ("amount", format!("{amount}.00")),
                        ("to", String::from("bob")),
                    ];
                    let once = ("once", format!("o{once}"));
                    let [a, b] = &fields;
                    asks = Some(pc.form(w, "bank", &[(a.0, &a.1), (b.0, &b.1), (once.0, &once.1)]));
                }
                11 => {
                    let place = names[dice.throw(6) as usize];
                    let method = ["GET", "POST", "DELETE"][dice.throw(3) as usize];
                    asks = Some(pc.plain(w, place, method, "/agent", ""));
                }
                12 => asks = Some(pc.tool(w, tool::SENT, |m| m.u32(send))),
                13 => asks = Some(pc.tool(w, tool::WAIT, |m| m.u32(send).u32(20))),
                14 => asks = Some(pc.tool(w, tool::WITHDRAW, |m| m.u32(send))),
                15 => {
                    let to = dice.throw(newest[w] as u64 + 1) as u32;
                    asks = Some(pc.tool(w, tool::BACK, |m| m.u32(to).str(b"because")));
                }
                16 => {
                    let (job, stop) = (1 + dice.throw(event / 8 + 1), dice.throw(3) == 0);
                    let args = |m: Put| m.u32(job as u32).u32(5).u8(stop as u8);
                    asks = Some(pc.tool(w, tool::JOB, args));
                }
                17 => asks = Some(pc.tool(w, tool::STATUS, |m| m)),
                18 | 19 => {
                    for send in pc.waiting().into_iter().take(1 + dice.throw(4) as usize) {
                        match dice.throw(4) {
                            0 => pc.drop_it(send),
                            _ => pc.release(send),
                        }
                    }
                }
                20 if dice.throw(3) == 0 => pc.clear(),
                21 => pc.outside.slow = !pc.outside.slow,
                22 if dice.throw(4) == 0 => pc.breaks(w),
                23 if dice.throw(2) == 0 => {
                    pc.stop();
                    pc.sleep(dice.throw(1_000));
                    pc.go();
                }
                24 => pc.fresh(5 + dice.throw(4) as u32),
                25 if dice.throw(4) == 0 => {
                    pc.fresh(abi::W_PORT);
                    open.clear();
                }
                26 if dice.throw(3) == 0 => pc.cut_after(dice.throw(20)),
                27 if dice.throw(3) == 0 => {
                    // When nothing is on its way, a start changes nothing that the owner sees.
                    pc.outside.slow = false;
                    pc.sleep(700);
                    let all: Vec<u32> = [0, 1].into_iter().flat_map(|w| pc.running(w)).collect();
                    let quiet = all.is_empty() && !pc.is_dead();
                    let before = if quiet { lists(&mut pc) } else { Vec::new() };
                    cuts += 1;
                    pc = pc.cut();
                    open.clear();
                    if quiet {
                        same += 1;
                        let after = lists(&mut pc);
                        let new = |line: &&String| !before.contains(line);
                        let new: Vec<&String> = after.iter().filter(new).collect();
                        let good = |line: &&&String| line.contains(" start") || line.contains("GO");
                        assert!(new.iter().all(|line| good(&line)), "seed {seed}: {new:#?}");
                    }
                }
                _ => pc.sleep(dice.throw(15)),
            }
            open.extend(asks);
            if pc.is_dead() {
                cuts += 1;
                pc = pc.cut();
                open.clear();
            }
            for reply in std::mem::take(&mut pc.replies) {
                assert!(
                    open.remove(&reply.id),
                    "seed {seed}: nobody has asked for {}",
                    reply.text
                );
                let w = (reply.id % 2) as usize;
                newest[w] = newest[w].max(reply.moment);
            }
        }
        pc.disk.get().good = None;
        // Now everybody comes to an end.
        pc.outside.slow = false;
        for _ in 0..3 {
            pc.sleep(700);
            for reply in std::mem::take(&mut pc.replies) {
                assert!(open.remove(&reply.id), "seed {seed}: {}", reply.text);
            }
        }
        assert!(open.is_empty(), "seed {seed}: {open:?} have no answer");
        let records = pc.records();
        judge(&records, &places());
        // The lists on both sides (T17).
        let mut sides = BTreeMap::<(String, Vec<u8>), [usize; 4]>::new();
        for (host, request) in &pc.outside.log {
            sides.entry((host.clone(), request.clone())).or_default()[3] += 1;
        }
        for (place, request, end) in pc.left() {
            let host = format!("{}.test", names[place as usize - 1]);
            let end = end.unwrap_or_else(|| panic!("seed {seed}: a request has no end"));
            sides.entry((host, request)).or_default()[end as usize] += 1;
        }
        for ((host, request), [complete, never, unclear, arrived]) in sides {
            let good = (complete..=complete + unclear).contains(&arrived);
            let request = String::from_utf8_lossy(&request);
            assert!(
                good,
                "seed {seed}: {host} has got this {arrived} times. The record says: {complete} \
                 complete, {never} never left, {unclear} unclear.\n{request}\n{}",
                pc.story()
            );
        }
        pc.check();
    }
    let days = seeds(60).count();
    assert!(
        cuts > days && same > days / 3,
        "{days} days: {cuts} cuts, {same} of them when all was quiet"
    );
}
