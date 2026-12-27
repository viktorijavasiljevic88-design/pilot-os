//! One exchange with a server in memory (contract, 13.3): who the server must
//! be, what arrives there, and what is said when it goes wrong.

mod play;

use play::{End, Plan, Server, job, now, people};
use rt::{Get, Put};
use rustls::pki_types::{CertificateDer, TrustAnchor};
use sender::sendcore::{Job, Safe, Trust};

const KEY: &str = "sk-Kj3/x+92.nw_Q";
const YEAR: u64 = 365 * 24 * 60 * 60 * 1_000_000_000;

/// Does one exchange. Gives the answer and how it ended: `Err(true)` = never left, `Err(false)` = unclear.
fn exchange(server: &mut Server, job: &Job, at: u64) -> (Vec<u8>, Result<(), (bool, String)>) {
    let mut answer = Vec::new();
    let safe = match Safe::connect(server, job, at) {
        Ok(safe) => safe,
        Err(why) => return (answer, Err((true, why))),
    };
    assert!(
        server.request.is_empty(),
        "something left before the server is known"
    );
    let end = safe.exchange(server, job, &mut |part| answer.extend_from_slice(part));
    (answer, end.map_err(|why| (false, why)))
}

/// The people whose signature is good on a certificate of the web.
fn web() -> Vec<TrustAnchor<'static>> {
    let mut roots = rustls::RootCertStore::empty();
    let authority = CertificateDer::from(people().authority.certificate.clone());
    roots.add(authority).unwrap();
    roots.roots
}

#[test]
fn what_arrives_is_what_the_door_has_written() {
    let answer = b"HTTP/1.1 200 OK\r\nconnection: close\r\n\r\nyes";
    for (key, body, line) in [(KEY, "{\"a\":1}", "POST /pay"), ("", "", "GET /")] {
        // However the bytes are cut on their way.
        for at_once in [usize::MAX, 1, 3, 100] {
            let mut server = Server::new(Plan {
                at_once,
                ..Plan::new(&people().bank, answer)
            });
            let job = job(Trust::Pin(people().bank.pin), "bank.test", key, line, body);
            let (got, end) = exchange(&mut server, &job, now());
            assert_eq!((&got[..], end), (&answer[..], Ok(())));
            let key_line = if key.is_empty() {
                String::new()
            } else {
                format!("authorization: Bearer {key}\r\n")
            };
            let head = str::from_utf8(job.head).unwrap();
            let wanted = format!("{head}{key_line}\r\n{body}");
            assert_eq!(String::from_utf8_lossy(&server.request), wanted);
            // Nobody on the way can read any of it, but the name of the server.
            let wire = String::from_utf8_lossy(&server.wire);
            assert!(wire.contains("bank.test") && !wire.contains("pilot"));
            assert!(!wire.contains(KEY) && !wire.contains("HTTP"));
        }
    }
}

#[test]
fn large_ones() {
    let body = "0123456789abcde\n".repeat(60_000 / 16);
    let part: Vec<u8> = (0..1_000_000u32).flat_map(|n| n.to_le_bytes()).collect();
    let mut server = Server::new(Plan {
        at_once: 50_000,
        ..Plan::new(&people().bank, &part)
    });
    let job = job(
        Trust::Pin(people().bank.pin),
        "bank.test",
        KEY,
        "POST /a",
        &body,
    );
    let (got, end) = exchange(&mut server, &job, now());
    assert_eq!(end, Ok(()));
    assert!(got == part, "{} bytes of {}", got.len(), part.len());
    assert!(server.request.ends_with(body.as_bytes()));
}

#[test]
fn who_the_server_is() {
    let (p, now, roots) = (people(), now(), web());
    let web = || Trust::Web(&roots);
    let other_key = "never left: the server has another key than the one in the list of places";
    let not_signed =
        "never left: nobody whom this PC trusts has signed the certificate of the server";
    let not_today = "never left: the certificate of the server is not valid today, or the clock of this PC is wrong";
    let not_good = "never left: the certificate of the server is not good";
    let cases = [
        // With a pin only the key counts: not the name, not the dates.
        (
            Trust::Pin(p.bank.pin),
            "bank.test",
            &p.bank,
            &p.bank,
            now,
            "",
        ),
        (
            Trust::Pin(p.bank.pin),
            "else.test",
            &p.bank,
            &p.bank,
            now,
            "",
        ),
        (
            Trust::Pin(p.bank.pin),
            "bank.test",
            &p.bank,
            &p.bank,
            now + 50 * YEAR,
            "",
        ),
        (
            Trust::Pin(p.bank.pin),
            "bank.test",
            &p.evil,
            &p.evil,
            now,
            other_key,
        ),
        (
            Trust::Pin(p.bank.pin),
            "web.test",
            &p.web,
            &p.web,
            now,
            other_key,
        ),
        // Everybody has seen the certificate of the bank. Only the bank has the key.
        (
            Trust::Pin(p.bank.pin),
            "bank.test",
            &p.bank,
            &p.evil,
            now,
            not_good,
        ),
        // A certificate of the web: signed, for this name, valid now, and its key is there.
        (web(), "web.test", &p.web, &p.web, now, ""),
        (web(), "WEB.test", &p.web, &p.web, now, ""),
        (
            web(),
            "bank.test",
            &p.web,
            &p.web,
            now,
            "never left: the certificate of the server is for another name",
        ),
        (
            web(),
            "a.web.test",
            &p.web,
            &p.web,
            now,
            "never left: the certificate of the server is for another name",
        ),
        (
            web(),
            "web.test",
            &p.web,
            &p.web,
            now + 50 * YEAR,
            not_today,
        ),
        (web(), "web.test", &p.web, &p.web, now - YEAR, not_today),
        (web(), "web.test", &p.web, &p.evil, now, not_good),
        // The home-made certificate of the bank names itself as its own authority.
        (web(), "bank.test", &p.bank, &p.bank, now, not_good),
        (
            Trust::Web(webpki_roots::TLS_SERVER_ROOTS),
            "web.test",
            &p.web,
            &p.web,
            now,
            not_signed,
        ),
        (Trust::Web(&[]), "web.test", &p.web, &p.web, now, not_signed),
    ];
    for (i, (trust, host, shows, has, at, wanted)) in cases.into_iter().enumerate() {
        let mut server = Server::new(Plan {
            shows,
            has,
            ..Plan::new(shows, b"HTTP/1.1 200 OK\r\n\r\nyes")
        });
        let job = job(trust, host, KEY, "GET /", "");
        let (got, end) = exchange(&mut server, &job, at);
        let end = end
            .err()
            .map(|(never, why)| format!("{}: {why}", if never { "never left" } else { "unclear" }));
        assert_eq!(end.unwrap_or_default(), wanted, "case {i}, {host}");
        assert_eq!(server.request.is_empty(), !wanted.is_empty(), "case {i}");
        assert_eq!(got.is_empty(), !wanted.is_empty(), "case {i}");
    }
}

/// The line dies after each number of bytes from the server. "Never left" is
/// said only if nothing has arrived, "complete" only if everything came back.
#[test]
fn the_line_dies_at_every_byte() {
    let answer = b"HTTP/1.1 200 OK\r\n\r\na short answer";
    let (mut never, mut unclear) = (0, 0);
    let mut run = |dies: usize, end: End| {
        let mut server = Server::new(Plan {
            dies,
            end,
            ..Plan::new(&people().bank, answer)
        });
        let job = job(
            Trust::Pin(people().bank.pin),
            "bank.test",
            KEY,
            "POST /a",
            "x",
        );
        let (got, how) = exchange(&mut server, &job, now());
        assert!(answer.starts_with(&got), "{dies}: {got:?}");
        match how {
            Err((true, _)) => {
                assert!(server.request.is_empty() && got.is_empty(), "{dies}");
                never += 1;
            }
            Err((false, why)) => {
                let silent = end == End::Silent && dies == usize::MAX;
                let words = if silent { "in time" } else { "was cut" };
                assert!(why.contains(words), "{dies}: {why}");
                unclear += 1;
            }
            Ok(()) => assert!(got == answer && end == End::Clean, "{dies}"),
        }
        server.went
    };
    let all = run(usize::MAX, End::Clean);
    for end in [End::Cut, End::Silent] {
        run(usize::MAX, end);
    }
    // The answer and the end stand in the last bytes: there at each one, before in steps.
    let steps = (0..all - 100).step_by(if cfg!(debug_assertions) { 41 } else { 1 });
    for dies in steps.chain(all - 100..all) {
        run(dies, End::Clean);
    }
    assert!(
        never > 10 && unclear > 60,
        "{never} never left, {unclear} unclear"
    );
}

#[test]
fn an_end_without_an_answer() {
    let mut server = Server::new(Plan::new(&people().bank, b""));
    let job = job(
        Trust::Pin(people().bank.pin),
        "bank.test",
        KEY,
        "POST /a",
        "x",
    );
    let (got, end) = exchange(&mut server, &job, now());
    let why = "the server has closed the connection without an answer";
    assert_eq!((got, end), (vec![], Err((false, why.into()))));
    assert!(!server.request.is_empty());
}

/// An answer is complete when it is as long as it says, however the server
/// goes away then. If it does not say it, only a clean end tells.
#[test]
fn when_an_answer_is_complete() {
    let ok = "HTTP/1.1 200 OK\r\n";
    let length = format!("{ok}content-length: 5\r\n\r\nhello");
    let chunks = format!("{ok}transfer-encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n");
    let ask = |line: &str, answer: &str, end| {
        let mut server = Server::new(Plan {
            end,
            ..Plan::new(&people().bank, answer.as_bytes())
        });
        let job = job(Trust::Pin(people().bank.pin), "bank.test", KEY, line, "");
        let (got, how) = exchange(&mut server, &job, now());
        assert_eq!(String::from_utf8(got).unwrap(), answer);
        how.map_err(|(never_left, why)| {
            assert!(!never_left);
            why
        })
    };
    for end in [End::Clean, End::Cut, End::Silent] {
        for (line, answer) in [
            ("GET /", length.as_str()),
            ("GET /", chunks.as_str()),
            ("HEAD /", length.strip_suffix("hello").unwrap()),
            ("DELETE /", "HTTP/1.1 204 No Content\r\n\r\n"),
        ] {
            assert_eq!(ask(line, answer, end), Ok(()), "{end:?}: {answer:?}");
        }
        let doubtful = [
            format!("{ok}\r\nhello"),
            format!("{ok}content-length: 5\r\ncontent-length: 6\r\n\r\nhello"),
            "this is no HTTP\n".into(),
        ];
        for answer in doubtful {
            let how = ask("GET /", &answer, end);
            assert_eq!(how.is_ok(), end == End::Clean, "{end:?}: {answer:?}");
        }
        let short = [length.len() - 1, length.len() - 5, length.len() - 6, 20, 1];
        let short = short.map(|n| &length[..n]);
        for answer in short.into_iter().chain([&chunks[..chunks.len() - 1]]) {
            let why = ask("GET /", answer, end).unwrap_err();
            let words = match end {
                End::Clean => "the server has closed the connection in the middle of its answer",
                End::Cut => "the connection was cut before the answer ended",
                End::Silent => "nothing came in time",
            };
            assert_eq!(why, words, "{answer:?}");
        }
    }
}

/// An answer that repeats the key, in parts, and one that ends in the middle of it.
#[test]
fn an_echo() {
    let echo = |answer: &[&str], end| {
        let head = "HTTP/1.1 200 OK\r\n\r\n";
        let parts = [&[head], answer].concat();
        let mut server = Server::new(Plan {
            answer: parts.iter().map(|part| part.as_bytes().to_vec()).collect(),
            end,
            ..Plan::new(&people().bank, b"")
        });
        let job = job(Trust::Pin(people().bank.pin), "bank.test", KEY, "GET /", "");
        let (got, how) = exchange(&mut server, &job, now());
        let got = String::from_utf8(got).unwrap();
        (got.strip_prefix(head).unwrap().into(), how.is_ok())
    };
    let (a, b) = KEY.split_at(5);
    let hidden = |text: &str, ok: bool| (String::from(text), ok);
    assert_eq!(
        echo(&["you: ", a, b, "!"], End::Clean),
        hidden("you: [key hidden]....!", true)
    );
    assert_eq!(echo(&["you: ", a], End::Clean), hidden("you: sk-Kj", true));
    assert_eq!(
        echo(&["you: ", a, &b[..9]], End::Cut),
        hidden("you: [key hidden]..", false)
    );
}

#[test]
fn a_job_and_its_key() {
    let machine = [7; 32];
    let to = |place, host, port, trust, pin| seal::To {
        place,
        host,
        port,
        trust,
        pin,
    };
    let bank = to(2, "bank.test", 443, 2, people().bank.pin);
    let sealed = seal::seal(&machine, &bank, [9; 12], KEY.as_bytes());
    let write = |to: &seal::To, key_line: &str, sealed: &[u8]| {
        let m = Put::new(abi::kinds::sender::JOB, 5).u8(to.place);
        let m = m.str(to.host.as_bytes()).u16(to.port).str(b"10.0.2.2:9443");
        let m = m
            .u8(to.trust)
            .raw(&to.pin)
            .str(b"GET / HTTP/1.1\r\nhost: x\r\n");
        m.str(key_line.as_bytes()).str(sealed).str(b"").done()
    };
    let read = |m: &[u8], machine: &[u8; 32]| {
        let (_, _, fields) = Get::open(m).unwrap();
        let job = Job::read(fields, machine, &[])?;
        assert_eq!((job.port, job.addr), (443, &b"10.0.2.2:9443"[..]));
        Ok::<_, String>((job.key.clone(), matches!(job.trust, Trust::Pin(_))))
    };
    let line = "authorization: Bearer ";
    let good = write(&bank, line, &sealed);
    assert_eq!(read(&good, &machine), Ok((KEY.into(), true)));
    // The key opens for this one server and on this one PC. Nothing else gets it.
    let no = "the key of this place does not open. The owner can type it again";
    assert_eq!(read(&good, &[8; 32]).unwrap_err(), no);
    let evil = people().evil.pin;
    for other in [
        to(3, "bank.test", 443, 2, people().bank.pin),
        to(2, "news.test", 443, 2, people().bank.pin),
        to(2, "bank.test", 443, 2, evil),
        to(2, "bank.test", 443, 1, people().bank.pin),
    ] {
        assert_eq!(
            read(&write(&other, line, &sealed), &machine).unwrap_err(),
            no
        );
    }
    assert_eq!(read(&write(&bank, line, b""), &machine).unwrap_err(), no);
    assert_eq!(
        read(&write(&bank, line, &sealed[1..]), &machine).unwrap_err(),
        no
    );
    // A place without a key.
    assert_eq!(read(&write(&bank, "", b""), &machine), Ok((vec![], true)));
    let web = to(5, "web.test", 443, 1, [0; 32]);
    assert_eq!(read(&write(&web, "", b""), &machine), Ok((vec![], false)));
    // No job at all.
    let no = "the sender cannot read its job";
    let nobody = to(5, "web.test", 443, 3, [0; 32]);
    assert_eq!(read(&write(&nobody, "", b""), &machine).unwrap_err(), no);
    for n in 8..good.len() {
        assert_eq!(read(&good[..n], &machine).unwrap_err(), no, "{n} bytes");
    }
    assert_eq!(read(&[&good[..], b"x"].concat(), &machine).unwrap_err(), no);
}
