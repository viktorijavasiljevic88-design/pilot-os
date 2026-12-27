//! The limits of the door and what happens rarely (contract, 9.6, 10.2 to
//! 10.8, 11 and 13.1): full lines, a server that says nothing, a world that
//! reads nothing or talks nonsense, senders that break, F12 at every moment,
//! a full record, and what the owner sees.

mod pc;

use ::port::words::Reply;
use abi::kinds::{port, screen, sender, tool, world as kind};
use abi::{MSG_MAX, W_PORT, W_SENDER, W_WORLD, rec};
use pc::{Pc, disk_with, in_every_order, new_disk, places};
use rt::Put;

#[track_caller]
fn has(text: &str, part: &str) {
    assert!(text.contains(part), "{part:?} is not in: {text}");
}

#[track_caller]
fn has_not(text: &str, part: &str) {
    assert!(!text.contains(part), "{part:?} is in: {text}");
}

/// How many records of this kind there are.
fn count(pc: &Pc, kind: u16) -> usize {
    pc.records().iter().filter(|r| r.kind == kind).count()
}

/// A plain request of the agent, and its answer.
fn plain(pc: &mut Pc, place: &str, method: &str, path: &str, body: &str) -> Reply {
    let id = pc.plain(0, place, method, path, body);
    pc.reply(id)
}

#[test]
fn thirty_two_requests_wait_for_the_owner() {
    in_every_order(|| {
        let mut pc = Pc::new();
        for n in 1..=32 {
            has(
                &pc.runs_to(0, &format!("POST news /{n} x"), 1),
                &format!("403 Held as send {n}"),
            );
        }
        let full = "32 requests of this world wait for the owner already";
        let before = count(&pc, rec::ASK);
        let text = pc.runs_to(0, "POST news /33 x", 1);
        has(&text, &format!("403 Refused: {full}"));
        has(
            &text,
            &format!("\nrefused: a request to news ({full}). Nothing has left."),
        );
        assert_eq!(count(&pc, rec::ASK), before + 1);
        // The same step again: that is not written once more.
        let step = pc.records().iter().filter(|r| r.kind == rec::STEP).count() as u32;
        let again = pc.raw_ask(0, step, u64::MAX, 3, "POST /34 x");
        has(&pc.heard(again).unwrap(), full);
        assert_eq!(count(&pc, rec::ASK), before + 1);
        // The agent hears it, too, and what is free goes on.
        let reply = pc.pay(0, "11.00", "a");
        assert!(!reply.ok);
        has(
            &reply.text,
            &format!("why: {full}\nchanged: nothing. Nothing has left\nnext: use wait"),
        );
        has(
            &pc.pay(0, "1.00", "b").text,
            "answered: send 33 to bank, 1.00",
        );
        has(
            &pc.pay(1, "11.00", "c").text,
            "held: send 34 to bank, 11.00",
        );
        assert_eq!(pc.waiting().len(), 33);
        // There is room again after a no, a yes, and when the agent takes one back.
        pc.drop_it(1);
        pc.release(2);
        assert!(pc.withdraw(0, 3).ok);
        for n in 35..=37 {
            has(
                &pc.runs_to(0, &format!("POST news /{n} x"), 1),
                &format!("403 Held as send {n}"),
            );
        }
        has(&pc.runs_to(0, "POST news /38 x", 1), full);
        assert_eq!((pc.got("/1 "), pc.got("/2 "), pc.got("/3 ")), (0, 1, 0));
        pc
    });
}

#[test]
fn sixty_four_requests_of_a_world_are_on_their_way() {
    in_every_order(|| {
        let mut pc = Pc::new();
        pc.runs_to(0, "sleep 0", 0);
        pc.outside.slow = true;
        let ask = |pc: &mut Pc, n: usize| pc.raw_ask(0, 1, u64::MAX, 1, &format!("GET /slow{n} "));
        let all: Vec<u32> = (0..70).map(|n| ask(&mut pc, n)).collect();
        // Three are at a sender, and the fourth sender is for the other world.
        assert_eq!(pc.outside.log.len(), 3);
        for (n, id) in all.iter().enumerate() {
            let heard = pc.heard(*id);
            assert_eq!(heard.is_some(), n >= 67, "{n}: {heard:?}");
        }
        let full = "64 requests of this world are on their way already";
        has(&pc.heard(all[69]).unwrap(), full);
        let reply = pc.pay(0, "1.00", "a");
        assert!(!reply.ok);
        has(
            &reply.text,
            &format!("why: {full}\nchanged: nothing. Nothing has left\nnext: wait for"),
        );
        assert!(!pc.sent(0, 1).ok);
        has(&pc.status(0), "places:");
        has(&pc.runs_to(1, "GET npm /a", 0), "HTTP/1.1 200 OK");
        has(&pc.pay(1, "1.00", "b").text, "answered: send 1 to bank");
        // One program goes away. Its request does not leave.
        pc.to[W_WORLD as usize].push_back(Put::new(kind::GONE, all[40]).done());
        pc.go_on();
        pc.outside.slow = false;
        pc.go_on();
        for (n, id) in all.iter().enumerate().take(67) {
            let heard = pc.heard(*id);
            assert_eq!(
                heard.is_some_and(|text| text.starts_with("end 0, ")),
                n != 40,
                "{n}"
            );
        }
        assert_eq!((pc.got("/slow40 "), pc.got("/slow")), (0, 66));
        has(&pc.pay(0, "1.00", "a").text, "answered: send 2 to bank");
        pc
    });
}

#[test]
fn nothing_moves_for_three_minutes() {
    in_every_order(|| {
        let mut pc = Pc::new();
        let send = pc.starts(0, "POST notes /silent x", 400);
        let read = pc.starts(1, "GET npm /silent", 400);
        pc.sleep(100);
        // While the PC is stopped, no time counts.
        pc.stop();
        pc.sleep(1_000);
        pc.go();
        pc.sleep(79);
        assert!(pc.replies.is_empty());
        pc.sleep(2);
        let text = pc.reply(send).text;
        has(&text, "\nconnection reset\n");
        let why = "nothing moved for 180 seconds";
        has(
            &text,
            &format!("\nunclear: send 1 to notes may have been sent ({why})."),
        );
        let text = pc.reply(read).text;
        has(&text, "\nconnection reset\n");
        has(
            &text,
            &format!("\ncut off: the answer to a request to npm is not complete ({why})."),
        );
        assert_eq!(pc.alert(), "SEND 1 MAY HAVE BEEN SENT");
        has(
            &pc.status(0),
            &format!("send 1 to notes (may have been sent: {why})"),
        );
        // The senders can be used again.
        for n in 0..4 {
            pc.runs_to(n % 2, "GET npm /a", 0);
        }
        pc
    });
}

#[test]
fn a_sender_breaks() {
    in_every_order(|| {
        let mut pc = Pc::new();
        pc.outside.slow = true;
        let send = pc.starts(0, "POST notes /slow x", 100);
        let read = pc.starts(1, "GET npm /slow", 100);
        for wire in 5..9 {
            pc.fresh(wire);
        }
        let text = pc.reply(send).text;
        has(
            &text,
            "\nunclear: send 1 to notes may have been sent (the sender broke).",
        );
        has(&pc.reply(read).text, "is not complete (the sender broke).");
        pc.outside.slow = false;
        for n in 0..4 {
            pc.runs_to(n % 2, "GET npm /a", 0);
        }
        // The same request again has to wait.
        has(
            &pc.runs_to(0, "POST notes /slow x", 1),
            "403 Held as send 2",
        );
        assert_eq!(pc.got("POST /slow"), 1);
        pc
    });
}

#[test]
fn the_port_breaks() {
    in_every_order(|| {
        let mut pc = Pc::new();
        pc.outside.slow = true;
        let send = pc.plain(0, "notes", "POST", "/slow", "x");
        let wait = pc.tool(0, tool::WAIT, |m| m.u32(1).u32(600));
        pc.sleep(3);
        pc.fresh(W_PORT);
        pc.outside.slow = false;
        pc.sleep(700);
        assert!(pc.has(send).is_none() && pc.has(wait).is_none());
        // Somebody else asks how it stands with it.
        has(
            &pc.sent(0, 0).text,
            "send 1 to notes (answered: HTTP/1.1 200 OK), from the tool send",
        );
        has(&pc.sent(0, 1).text, "\nwhat came back:\nHTTP/1.1 200 OK");
        pc
    });
}

#[test]
fn a_world_that_reads_nothing_stops_only_itself() {
    in_every_order(|| {
        let mut pc = Pc::new();
        let id = pc.starts(0, "sleep 5\nGET npm /big\nPOST notes /big x", 100);
        pc.sleep(1);
        pc.deaf[0] = true;
        pc.sleep(20);
        // The answer stays at its sender. The wire of the world holds only a little of it.
        let bytes: usize = pc.from[W_WORLD as usize].iter().map(Vec::len).sum();
        assert!(bytes > MSG_MAX && bytes < 4 * MSG_MAX, "{bytes}");
        for n in 0..4 {
            pc.runs_to(1, &format!("GET npm /big\nPOST notes /big{n} x"), 0);
        }
        pc.deaf[0] = false;
        has(&pc.reply(id).text, "exit 0, ");
        pc
    });
}

#[test]
fn after_going_back_an_answer_goes_on_where_it_was() {
    in_every_order(|| {
        let mut pc = Pc::new();
        // The record keeps all of the first answer, and only the start of the second one.
        let commands = [("POST notes /long x", 0), ("POST notes /big x", 1)];
        for (send, (command, exit)) in (1..).zip(commands) {
            pc.runs_to(0, "sleep 9", 0);
            let id = pc.starts_only(0, command, 60);
            let (mut step, mut had) = (0, 0);
            while had == 0 {
                pc.go_on_for(1);
                if let Some(running) = pc.running(0).last() {
                    (step, had) = (*running, pc.came(0, *running));
                }
            }
            pc.timer();
            assert!(had < 50_000, "{had}");
            let reply = pc.reply(id);
            has(&reply.text, "exit 0, ");
            pc.back(0, reply.moment - 1);
            let job = pc.tool(0, tool::JOB, |m| m.u32(step).u32(60).u8(0));
            let text = pc.reply(job).text;
            has(&text, &format!("job {step}: exit {exit}, "));
            let line = ["\nHTTP/1.1 200 OK\n", "\nconnection reset\n"];
            has(&text, line[exit]);
            let from = format!("\nanswered from the record: send {send} to notes.");
            has(&text, &from);
        }
        assert_eq!(pc.outside.log.len(), 2);
        pc
    });
}

#[test]
fn a_place_without_its_key() {
    in_every_order(|| {
        let mut pc = Pc::start(new_disk(&places()));
        let why = "the owner has not typed the key of this place yet";
        has(
            &pc.runs_to(0, "POST notes /a x", 1),
            &format!("403 Refused: {why}"),
        );
        has(
            &pc.runs_to(0, "GET news /a", 1),
            &format!("403 Refused: {why}"),
        );
        let reply = pc.pay(0, "1.00", "a");
        assert!(!reply.ok);
        has(
            &reply.text,
            &format!("why: {why}\nchanged: nothing. Nothing has left\nnext: tell the owner"),
        );
        has(
            &pc.status(0),
            "The owner has not typed its key yet, so nothing goes there",
        );
        pc.runs_to(0, "GET npm /a", 0);
        assert_eq!((count(&pc, rec::ASK), pc.outside.log.len()), (0, 1));
        for place in [2, 3, 4] {
            pc.set_key(place, format!("sealed {place}").as_bytes());
        }
        assert_eq!(pc.said.last().unwrap(), "the key for notes is kept");
        has_not(&pc.status(0), "typed its key");
        pc.runs_to(0, "POST notes /a x\nGET news /a", 0);
        has(
            &pc.pay(0, "1.00", "a").text,
            "waits for the owner: has read news, notes",
        );
        // No key where none belongs.
        let (before, said) = (count(&pc, rec::KEY), pc.said.len());
        for place in [0, 1, 5, 7, 255] {
            pc.set_key(place, b"sealed");
        }
        assert_eq!((count(&pc, rec::KEY), pc.said.len()), (before, said));
        pc
    });
}

#[test]
fn what_the_agent_cannot_send() {
    in_every_order(|| {
        let mut pc = Pc::new();
        let refused = |reply: Reply, why: &str, next: &str| {
            assert!(!reply.ok);
            has(&reply.text, &format!("\nwhy: {why}"));
            has(
                &reply.text,
                &format!("\nchanged: nothing. Nothing has left\nnext: {next}"),
            );
        };
        let look = "ask status which places there are";
        refused(
            plain(&mut pc, "web", "GET", "/", ""),
            "this request only reads",
            "read with a program",
        );
        refused(
            plain(&mut pc, "web", "POST", "/", ""),
            "this place is closed for this kind",
            look,
        );
        refused(
            plain(&mut pc, "bang", "POST", "/", ""),
            "this place is not in the list",
            look,
        );
        let form = "this place takes only its form, from the tool send";
        refused(
            plain(&mut pc, "bank", "POST", "/pay", "{}"),
            form,
            "ask status what the place wants",
        );
        refused(
            plain(&mut pc, "notes", "post", "/", ""),
            "the method must be",
            "ask status what",
        );
        refused(
            plain(&mut pc, "notes", "POST", "a", ""),
            "the path must begin with /",
            "ask status what",
        );
        for (fields, why) in [
            (
                &[("amount", "1.00"), ("to", "bob")][..],
                "the form of bank has exactly these fields: amount, to, once",
            ),
            (
                &[("amount", "1"), ("to", "bob"), ("once", "a")],
                "the field \"amount\" must look like 12.34 and be at most 1000.00, but it is \"1\"",
            ),
            (
                &[("amount", "1.00"), ("to", "carol"), ("once", "a")],
                "the field \"to\" must be one of: alice, bob, but it is \"carol\"",
            ),
            (
                &[("amount", "1.00"), ("to", "bob"), ("once", "a b")],
                "the field \"once\" must have 1 to 64 of the characters",
            ),
        ] {
            let id = pc.form(0, "bank", fields);
            refused(pc.reply(id), why, "ask status what the place wants");
        }
        let id = pc.form(0, "notes", &[("a", "b")]);
        refused(
            pc.reply(id),
            "notes has no form",
            "ask status what the place wants",
        );
        // None of it is in the record, and nothing has left.
        assert_eq!((count(&pc, rec::ASK), pc.outside.log.len()), (0, 0));
        // An empty wait is no answer, and a wrong number is no send.
        for reply in [pc.wait(0, 1, 5), pc.sent(0, 1), pc.withdraw(0, 9)] {
            assert!(!reply.ok);
            has(&reply.text, "why: this world has no send ");
        }
        assert_eq!(
            pc.sent(0, 0).text,
            "this world has asked to send nothing yet"
        );
        pc
    });
}

#[test]
fn the_agent_takes_a_send_back() {
    in_every_order(|| {
        let mut pc = Pc::new();
        has(&pc.pay(0, "11.00", "a").text, "held: send 1 to bank, 11.00");
        let waits = pc.tool(0, tool::WAIT, |m| m.u32(1).u32(600));
        has(
            &pc.withdraw(0, 1).text,
            "taken back: send 1 to bank, 11.00 does not leave",
        );
        has(
            &pc.reply(waits).text,
            "taken back: send 1 to bank, 11.00 does not leave",
        );
        // The same payment is a new send now.
        has(&pc.pay(0, "11.00", "a").text, "held: send 2 to bank, 11.00");
        for reply in [pc.withdraw(1, 2), pc.wait(1, 2, 0), pc.sent(1, 2)] {
            has(&reply.text, "why: this world has no send 2\n");
        }
        pc.release(2);
        let reply = pc.withdraw(0, 2);
        assert!(!reply.ok);
        has(
            &reply.text,
            "why: send 2 to bank, 11.00 (answered: HTTP/1.1 200 OK) does not wait\nchanged: nothing\n",
        );
        // The other world asks for the same payment, so it may look. But it cannot take back
        // what the first one has asked for.
        has(
            &pc.pay(1, "11.00", "a").text,
            "This is send 2 from the tool send. Nothing new has left.",
        );
        has(&pc.sent(1, 2).text, "\nwhat came back:\nHTTP/1.1 200 OK");
        pc.pay(0, "12.00", "b");
        has(
            &pc.pay(1, "12.00", "b").text,
            "This is send 3 from the tool send. Nothing new has left.\nheld: send 3",
        );
        has(&pc.withdraw(1, 3).text, "why: this world has no send 3\n");
        assert_eq!((pc.waiting(), pc.outside.log.len()), (vec![3], 1));
        pc
    });
}

#[test]
fn a_command_that_the_agent_stops() {
    in_every_order(|| {
        let mut pc = Pc::new();
        pc.outside.slow = true;
        let id = pc.starts(0, "GET npm /slow\nPOST notes /a x", 5);
        has(&pc.reply(id).text, "job 1");
        let id = pc.starts(0, "POST notes /slow x", 5);
        has(&pc.reply(id).text, "job 2");
        for job in [1, 2] {
            let id = pc.tool(0, tool::JOB, |m| m.u32(job).u32(5).u8(1));
            has(&pc.reply(id).text, "exit 137, ");
        }
        pc.outside.slow = false;
        pc.sleep(1);
        // The read is over. The send goes on, and its answer is there for the next try.
        let left = pc.left();
        assert_eq!(left.len(), 2);
        assert_eq!(
            (left[0].2, left[1].2),
            (Some(rec::UNCLEAR), Some(rec::COMPLETE))
        );
        let text = pc.runs_to(0, "POST notes /slow x", 0);
        has(
            &text,
            "\nanswered from the record: send 1 to notes. It did not leave again.",
        );
        assert_eq!((pc.got("POST /slow"), pc.got("/a")), (1, 0));
        pc
    });
}

/// F12 after every single thing that can happen on the way of a command, and
/// the bench looks that no request goes to a sender while the PC is stopped (T10).
#[test]
fn f12_at_every_moment() {
    let mut in_the_middle = 0;
    for order in 1..=6 {
        for things in 0.. {
            let mut pc = Pc::new();
            pc.mix = Some(order);
            let id = pc.starts_only(0, "POST notes /a x\nGET npm /b\nPOST notes /c y", 100);
            pc.go_on_for(things);
            let over = pc.has(id).is_some();
            pc.stop();
            let before = pc.outside.log.len();
            pc.sleep(5_000);
            assert_eq!(
                pc.outside.log.len(),
                before,
                "it leaves although the PC is stopped"
            );
            pc.go();
            if over {
                assert!(things > 20);
                break;
            }
            let text = pc.reply(id).text;
            has(&text, "exit 0, ");
            in_the_middle += text.contains("The owner stopped the PC for 5000.0 s") as u32;
            for path in ["/a", "/b", "/c"] {
                assert_eq!(
                    pc.got(path),
                    1,
                    "order {order}, after {things} things: {path}"
                );
            }
            pc.check();
        }
    }
    assert!(in_the_middle > 100, "{in_the_middle}");
}

#[test]
fn large_requests_at_the_same_time() {
    in_every_order(|| {
        let mut pc = Pc::new();
        pc.brake = true;
        let mut open = Vec::new();
        for w in [0, 1] {
            open.push(pc.plain(w, "notes", "POST", "/agent", &"a".repeat(59_000 + w)));
        }
        pc.brake = false;
        for (w, command) in [
            (0, "POST notes /a0 %k\nPOST notes /b0 %k"),
            (1, "POST notes /a1 %k\nPOST news /b1 %k"),
        ] {
            open.push(pc.starts_only(w, command, 100));
        }
        for id in open {
            assert!(pc.reply(id).ok);
        }
        assert_eq!(pc.waiting().len(), 1);
        assert_eq!((pc.got("/a"), pc.got("/b")), (4, 1));
        // The card has the whole request on it.
        let card = pc.waiting()[0];
        assert!(pc.card(card).unwrap().request.len() > 59_000);
        pc
    });
}

// --- the record is full (9.6) ---------------------------------------------------------------------

/// A world fills its part of the record: first no more requests leave, then it
/// stops for good. The other world and the owner go on.
#[test]
fn a_world_fills_its_part_of_the_record() {
    in_every_order(|| {
        let mut pc = Pc::start(disk_with(&places(), 400));
        for place in [2, 3, 4] {
            pc.set_key(place, format!("sealed {place}").as_bytes());
        }
        pc.pay(0, "11.00", "a");
        let full = "this world has used 90% of its part of the record";
        let mut sent = 0;
        let refused = loop {
            assert!(sent < 60, "it is never full");
            let reply = pc.run(0, &format!("POST notes /big{sent} x"));
            if !reply.text.contains("exit 0, ") {
                break reply.text;
            }
            sent += 1;
        };
        has(&refused, &format!("\n403 Refused: {full}\n"));
        has(&pc.alert(), "WORLD 0 HAS USED 9");
        // The payment of the first world waits as before, and the owner may let it go.
        pc.release(1);
        assert_eq!(pc.got("/pay"), 1);
        for n in 0..3 {
            pc.runs_to(1, &format!("GET npm /a\nPOST notes /b{n} x"), 0);
        }
        // The rest of its part is for its steps.
        let stopped = (0..1_000).find_map(|n| {
            let reply = pc.run(0, &format!("sleep 0\nsleep 0{n}"));
            (!reply.ok).then_some(reply.text)
        });
        has(
            &stopped.unwrap(),
            "changed: the step did its work, but the world has stopped",
        );
        assert_eq!(pc.alert(), "WORLD 0 IS STOPPED: ITS RECORD IS FULL");
        has(&pc.run(0, "sleep 0").text, "\nwhy: ");
        pc.runs_to(1, "POST notes /c x", 0);
        let left = pc.left().len();
        assert_eq!(left, pc.outside.log.len());
        // After a start it is the same.
        let mut pc = pc.cut();
        pc.hears_news(1);
        pc.runs_to(1, "POST notes /d x", 0);
        assert!(!pc.run(0, "POST notes /e x").text.contains("HTTP/1.1 200"));
        assert_eq!((pc.got("/d"), pc.got("/e")), (1, 0));
        pc
    });
}

/// Large requests and answers find no room any more, before 90% are used:
/// what is not in the record does not leave, and what has left is unclear.
#[test]
fn a_record_that_is_full_in_the_middle() {
    let (mut no_room, mut nearly, mut no_end) = ([0, 0], 0, 0);
    for order in 0..12 {
        // Each world has 45% of so many blocks.
        for size in (70..130).step_by(5) {
            let mut pc = Pc::start(disk_with(&places(), size));
            pc.mix = Some(order);
            pc.set_key(4, b"sealed 4");
            for n in 0..12 {
                let command = match (size / 5 + n) % 3 {
                    0 => format!("POST notes /k{n} %k"),
                    _ => format!("POST notes /long{n} x\nPOST notes /k{n} %k"),
                };
                let reply = pc.run(0, &command);
                let why = "(there is no room in the record).";
                no_room[0] += reply.text.contains(&format!("may have been sent {why}")) as u32;
                no_room[1] += reply.text.contains(&format!("to notes {why}")) as u32;
                nearly += reply.text.contains("has used 90%") as u32;
                if !reply.ok {
                    break;
                }
            }
            let left = pc.left();
            no_end += left.iter().any(|(_, _, end)| end.is_none()) as u32;
            assert_eq!(left.len(), pc.outside.log.len());
            pc.runs_to(1, "GET npm /a", 0);
            pc.check();
            let mut pc = pc.cut();
            pc.hears_news(1);
            pc.runs_to(1, "GET npm /b", 0);
            pc.check();
        }
    }
    assert!(
        no_room[0] > 20 && no_room[1] > 20 && nearly > 20 && no_end > 20,
        "{no_room:?} without room, {nearly} at 90%, {no_end} without an end"
    );
}

/// When even the last part is full, nothing goes on until the next start.
#[test]
fn the_floor_has_no_room_in_the_record() {
    in_every_order(|| {
        let mut pc = Pc::start(disk_with(&places(), 60));
        pc.set_key(2, b"sealed 2");
        pc.pay(0, "11.00", "a");
        let mut rounds = 0;
        while !pc.alert().starts_with("THE RECORD") {
            rounds += 1;
            assert!(rounds < 200, "it is never full: {}", pc.alert());
            pc.clear();
        }
        // The card is still there, but nothing leaves any more.
        pc.release(1);
        pc.sleep(700);
        assert_eq!(pc.outside.log.len(), 0);
        for w in [0, 1] {
            let reply = pc.run(w, "GET npm /a");
            assert!(!reply.ok);
            has(&reply.text, "RECORD");
        }
        has(&pc.status(1), "stopped. ");
        pc
    });
}

// --- what the owner sees (13.1) ----------------------------------------------------------------------

#[test]
fn the_views_of_the_owner() {
    in_every_order(|| {
        let mut pc = Pc::new();
        pc.runs_to(0, "GET npm /a\nPOST notes /b x", 0);
        pc.pay(1, "11.00", "o1");
        assert_eq!(
            pc.lines(2),
            [(
                1,
                2,
                "send 2      bank              11.00  waits      POST /pay  has read notes".into()
            )]
        );
        // The list changes by itself while the owner looks at it.
        pc.page.clear();
        pc.runs_to(0, "POST news /c x", 1);
        assert!(!pc.page.is_empty());
        let waits = pc.show(2);
        assert_eq!(waits.len(), 2);
        has(
            &waits[0],
            "send 3      news               0.00  waits      POST /c  you said: ask me first",
        );
        assert_eq!(
            pc.show(3),
            [
                "npm          npm.test:443                 read: free    send: closed  no key         has been read",
                "bank         bank.test:443                read: free    send: free    has its key    ",
                "news         news.test:443                read: free    send: ask me  has its key    ",
                "notes        notes.test:443               read: free    send: free    has its key    has been read",
                "web          web.test:443                 read: free    send: closed  no key         ",
                "fake         fake.test:443                read: free    send: closed  no key         ",
            ]
        );
        let steps = pc.show(1);
        assert_eq!(steps.len(), 2 + 4); // two steps, and each world was put back at two starts
        has(
            &steps[0],
            "step 2     moment 2     exit 1         run POST news /c x",
        );
        let all = pc.show(4);
        let there = |line: &str| {
            let found = all.iter().any(|text| text.contains(line));
            assert!(found, "{line:?} is not in {all:#?}");
        };
        there("out   send 1      notes              0.00  answered   POST /b  HTTP/1.1 200 OK");
        there("in    read 1      npm                        27 bytes  GET /a");
        there("done  step 2     moment 2     exit 1         run POST news /c x");
        pc.drop_it(2);
        assert_eq!(pc.show(2).len(), 1);
        pc
    });
}

/// Two agents work at once. The owner reads what they did in the order in which it happened.
#[test]
fn the_steps_of_both_worlds_in_one_list() {
    in_every_order(|| {
        let mut pc = Pc::new();
        pc.runs_to(0, "GET npm /a", 0);
        pc.runs_to(1, "GET npm /b", 0);
        let long = pc.starts(0, "hang", 60);
        pc.runs_to(1, "GET npm /c", 0);
        let shown = |pc: &mut Pc| -> Vec<(u8, u32, String)> {
            let last = |text: &str| text.split_whitespace().next_back().unwrap().to_string();
            let lines = pc.lines(1).into_iter();
            lines.map(|(w, key, text)| (w, key, last(&text))).collect()
        };
        let line = |w: u8, moment: u32, what: &str| (w, moment, what.to_string());
        // The step that runs stands on top. It has no moment yet.
        let lines = shown(&mut pc);
        assert_eq!(lines[0], line(0, u32::MAX, "hang"));
        let ended = [line(1, 2, "/c"), line(1, 1, "/b"), line(0, 1, "/a")];
        assert_eq!(lines[1..4], ended);
        // Each world was put back at two starts.
        let mut starts = lines[4..].to_vec();
        starts.sort();
        let start = |w: u8| line(w, 0, "start");
        assert_eq!(starts, [start(0), start(0), start(1), start(1)]);
        // Now its end is the newest record, and then the owner puts the other world back.
        pc.done(0);
        let moment = pc.reply(long).moment;
        pc.owner_back(1, 1);
        let lines = shown(&mut pc);
        assert_eq!(lines[0], line(1, 1, "owner"));
        assert_eq!(lines[1], line(0, moment, "hang"));
        assert_eq!(lines[2..5], ended);
        // The view Record shows steps, and not that a world was put back.
        assert!(pc.show(4).iter().all(|line| !line.contains("by the owner")));
        // After a start the list is the same, with the two new put-backs on top.
        let mut pc = pc.cut();
        assert_eq!(shown(&mut pc)[2..], lines);
        pc
    });
}

/// What the screen must know of a place to seal a key for it (13.2).
#[test]
fn the_screen_hears_of_each_place_that_needs_a_key() {
    // Each once, although the keys of all three were typed.
    let wanted = [(2, "bank"), (3, "news"), (4, "notes")].map(|(number, name): (u8, &str)| {
        let m = Put::new(screen::PLACE, 0).u8(number).str(name.as_bytes());
        let m = m.str(format!("{name}.test").as_bytes()).u16(443);
        m.u8(2).raw(&[number; 32]).done()
    });
    assert_eq!(Pc::new().places, wanted);
}

#[test]
fn long_lists() {
    let mut pc = Pc::new();
    for n in 0..60 {
        pc.runs_to(0, &format!("GET npm /{n}\nPOST notes /{n} x"), 0);
    }
    let page = |pc: &mut Pc, view: u8, first: u32| {
        pc.page.clear();
        pc.screen_says(Put::new(screen::SHOW, 0).u8(view).u32(first).u8(0).u32(0));
        let mut get = histfmt::Get(&pc.page[8..]);
        assert_eq!((get.u8(), get.u32()), (Some(view), Some(first)));
        (get.u32().unwrap(), get.u16().unwrap())
    };
    // 60 steps, and each world was put back at two starts.
    assert_eq!(page(&mut pc, 1, 0), (64, 42));
    assert_eq!(page(&mut pc, 1, 42), (64, 22));
    assert_eq!(page(&mut pc, 1, 99), (64, 0));
    assert_eq!(page(&mut pc, 2, 0), (0, 0));
    assert_eq!(page(&mut pc, 3, 0), (6, 6));
    assert_eq!(page(&mut pc, 4, 0).1, 42);
    assert_eq!(page(&mut pc, 4, 168).1, page(&mut pc, 4, 0).0 as u16 - 168);
    // The agent gets the newest 50 sends.
    let text = pc.sent(0, 0).text;
    has(
        &text,
        "60 in all, the newest last:\n  (10 older ones are not listed.",
    );
    has(
        &text,
        "\n  send 60 to notes (answered: HTTP/1.1 200 OK), from step 60, POST /59",
    );
    has_not(&text, "send 10 to");
    // A view that nobody knows shows nothing.
    pc.page.clear();
    for view in [0, 5, 255] {
        pc.screen_says(Put::new(screen::SHOW, 0).u8(view).u32(0).u8(0).u32(0));
    }
    assert!(pc.page.is_empty());
    pc.check();
}

// --- nonsense -------------------------------------------------------------------------------------------

struct Dice(u64);

impl Dice {
    fn throw(&mut self, sides: u64) -> u64 {
        let (a, b) = (6_364_136_223_846_793_005, 1_442_695_040_888_963_407);
        self.0 = self.0.wrapping_mul(a).wrapping_add(b);
        (self.0 >> 33) % sides
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a [u8] {
        from[self.throw(from.len() as u64) as usize].as_bytes()
    }
}

/// A message as a bad world, port or sender could send it: of the right kind,
/// with fields that are nearly right, and now and then cut or changed.
fn nonsense(dice: &mut Dice, wire: u32) -> Vec<u8> {
    let id = dice.throw(40) as u32;
    let paths = [
        "/a", "/slow", "/b?x=1", "/big", "/none", "a", "/\r\n", "/cut", "/error", "",
    ];
    let methods = ["GET", "HEAD", "POST", "PUT", "get", ""];
    let headers = [
        "accept",
        "Authorization",
        "content-length",
        "x-a",
        "a b",
        "range",
    ];
    let header = |dice: &mut Dice, m: Put| {
        let value = dice.pick(&["x", "", "a\r\nb: c", "[key]", "0"]);
        m.str(dice.pick(&headers)).str(value)
    };
    let mut m = match wire {
        W_PORT => {
            let number = dice.throw(14) as u8;
            let m = Put::new(port::TOOL, 1 << 20 | id)
                .u8(dice.throw(5) as u8 / 4 * 2)
                .u8(number);
            match number {
                tool::RUN => m.str(b"sleep 0").str(b"").u32(dice.throw(3) as u32),
                tool::SEND if dice.throw(2) == 0 => {
                    let m = m.str(dice.pick(&["bank", "notes", "npm", ""])).u8(0);
                    let m = m.str(dice.pick(&methods)).str(dice.pick(&paths)).u16(1);
                    header(dice, m).str(b"body")
                }
                tool::SEND => {
                    let m = m.str(dice.pick(&["bank", "notes"])).u8(1).u16(3);
                    let m = m.str(b"amount").str(dice.pick(&["1.00", "11.00", "1"]));
                    m.str(b"to")
                        .str(b"bob")
                        .str(b"once")
                        .str(dice.pick(&["a", "b", ""]))
                }
                tool::BACK => m.u32(dice.throw(9) as u32).str(b"note"),
                tool::JOB => m.u32(dice.throw(9) as u32).u32(0).u8(dice.throw(3) as u8),
                tool::SENT | tool::WITHDRAW => m.u32(dice.throw(9) as u32),
                tool::WAIT | tool::STEPS => m.u32(dice.throw(9) as u32).u32(dice.throw(9) as u32),
                _ => m,
            }
        }
        wire if wire >= W_SENDER => match dice.throw(3) {
            0 => Put::new(sender::END, id)
                .u8(dice.throw(5) as u8)
                .str(b"why"),
            _ => Put::new(sender::PART, id).str(b"some bytes"),
        },
        _ => match dice.throw(9) {
            0 => Put::new(kind::GONE, id),
            1 => Put::new(kind::DONE, id)
                .u8(1)
                .u32(0)
                .u32(0)
                .u64(9)
                .str(b"done"),
            2 => {
                let m = Put::new(kind::HELLO, id).u16(1);
                m.u32(dice.throw(9) as u32)
            }
            _ => {
                let had = [u64::MAX, u64::MAX, 0, 5, 1 << 40][dice.throw(5) as usize];
                let (step, place) = (dice.throw(9) as u32, dice.throw(9) as u8);
                let m = Put::new(kind::ASK, id).u32(step).u64(had).u8(place);
                let m = m.str(dice.pick(&methods)).str(dice.pick(&paths)).u16(1);
                header(dice, m).str(dice.pick(&["", "body", "%n"]))
            }
        },
    }
    .done();
    match dice.throw(12) {
        0 => m.truncate(dice.throw(m.len() as u64) as usize),
        1 => {
            let at = dice.throw(m.len() as u64) as usize;
            m[at] ^= 1 << dice.throw(8);
        }
        2 => m.push(0),
        3 => m = (0..dice.throw(40)).map(|_| dice.throw(256) as u8).collect(),
        _ => {}
    }
    m
}

/// World 0, its agent, the port and the senders send nonsense between their
/// good messages. World 1 does its work all the same, whatever leaves is in the
/// record, and every answer of the door can be read.
#[test]
fn nonsense_from_everybody() {
    let (mut heard, mut left) = (0, 0);
    for seed in 0..40 {
        let mut dice = Dice(seed);
        let mut pc = Pc::new();
        pc.mix = Some(seed + 1);
        pc.runs_to(0, "sleep 0", 0);
        for round in 0..12 {
            let command = format!("GET npm /good{round}\nsleep 1\nPOST notes /good{round} x");
            let id = pc.starts_only(1, &command, 500);
            for _ in 0..40 {
                let wire =
                    [W_WORLD, W_WORLD, W_PORT, 5 + dice.throw(4) as u32][dice.throw(4) as usize];
                let m = nonsense(&mut dice, wire);
                pc.to[wire as usize].push_back(m);
                pc.go_on_for(dice.throw(12) as usize);
                match dice.throw(60) {
                    0 => pc.breaks(0),
                    1 => pc.back(1, 0).ok.then_some(()).unwrap(),
                    2 => pc.outside.slow = !pc.outside.slow,
                    3 => pc.sleep(dice.throw(200)),
                    4 => pc.clear(),
                    _ => {}
                }
            }
            pc.outside.slow = false;
            let _ = id;
            pc.sleep(700);
        }
        heard += pc.replies.len() + pc.strangers.len();
        left += pc.outside.log.len();
        assert_eq!(
            pc.left().iter().filter(|(_, _, end)| end.is_none()).count(),
            0
        );
        pc.runs_to(1, "GET npm /end\nPOST notes /end x", 0);
        pc.check();
        let mut pc = pc.cut();
        // What was undone before the last command, the agent has heard long ago.
        has_not(&pc.hears_news(1), "Not undone");
        pc.runs_to(1, "GET npm /end2\nPOST notes /end2 x", 0);
        pc.check();
    }
    assert!(
        heard > 3_000 && left > 600,
        "{heard} answers, {left} have left"
    );
}
