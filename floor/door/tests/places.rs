//! The requests that the door writes (contract, 10.1 and 10.3): which parts
//! of a program get into them, and which never do.

mod pc;

use door::places::{Place, REQUEST_MOST, Request, money};
use pc::{Rule, places};

type Headers<'a> = [(&'a str, &'a str)];

fn place(name: &str) -> Place {
    let rule = places().into_iter().find(|rule| rule.name == name);
    Place::read(&rule.unwrap().body()).unwrap()
}

fn ask(place: &Place, line: &str, headers: &Headers, body: &str) -> Result<Request, String> {
    let (method, path) = line.split_once(' ').unwrap();
    let headers: Vec<(&[u8], &[u8])> = headers
        .iter()
        .map(|(name, value)| (name.as_bytes(), value.as_bytes()))
        .collect();
    place.request(
        method.as_bytes(),
        path.as_bytes(),
        &headers,
        body.as_bytes(),
    )
}

fn text(request: &Request) -> String {
    String::from_utf8(request.bytes.clone()).unwrap()
}

/// The lines of a request that came from the headers of the program.
fn passed(place: &Place, line: &str, headers: &Headers, body: &str) -> Vec<String> {
    let request = ask(place, line, headers, body).unwrap();
    let plain = ask(place, line, &[], body).unwrap();
    let plain = text(&plain);
    let new = |line: &&str| !plain.contains(*line);
    text(&request)
        .split("\r\n")
        .filter(new)
        .map(String::from)
        .collect()
}

/// Every header that has a meaning for the line, and some that have none.
const ALL: &Headers<'static> = &[
    ("Host", "evil.test"),
    ("Connection", "keep-alive"),
    ("Content-Length", "3"),
    ("Transfer-Encoding", "chunked"),
    ("User-Agent", "Mozilla"),
    ("Expect", "100-continue"),
    ("Upgrade", "h2c"),
    ("TE", "trailers"),
    ("Trailer", "x"),
    ("Proxy-Authorization", "a"),
    ("proxy-connection", "b"),
    ("AUTHORIZATION", "mine"),
    ("Accept", "*/*"),
    ("Accept-Encoding", "gzip"),
    ("Range", "bytes=0-1"),
    ("If-None-Match", "x"),
    ("If-Modified-Since", "y"),
    ("Content-Type", "text/plain"),
    ("Content-Encoding", "gzip"),
    ("X-Mine", "c"),
    ("Cookie", "d"),
];

#[test]
fn which_headers_pass() {
    // A read at a place without a key.
    let web = place("web");
    let reads = [
        "accept: */*",
        "accept-encoding: gzip",
        "range: bytes=0-1",
        "if-none-match: x",
    ];
    let mut wanted = Vec::from(reads);
    wanted.push("if-modified-since: y");
    assert_eq!(passed(&web, "GET /a", ALL, ""), wanted);
    assert_eq!(passed(&web, "HEAD /a", ALL, ""), wanted);
    // At a place with a key nothing may pack or cut the answer.
    let notes = place("notes");
    let wanted = ["accept: */*", "if-none-match: x", "if-modified-since: y"];
    assert_eq!(passed(&notes, "GET /a", ALL, ""), wanted);
    let wanted = [
        "accept: */*",
        "if-none-match: x",
        "if-modified-since: y",
        "content-type: text/plain",
        "content-encoding: gzip",
        "x-mine: c",
        "cookie: d",
    ];
    assert_eq!(passed(&notes, "POST /a", ALL, "body"), wanted);
    // A POST that reads. Its key has another header, so `authorization` is an ordinary one.
    let news = place("news");
    let mut wanted = Vec::from(&wanted[..5]);
    assert_eq!(
        passed(&news, "POST /x/git-upload-pack", ALL, "body"),
        wanted
    );
    wanted.insert(0, "authorization: mine");
    wanted.extend(["x-mine: c", "cookie: d"]);
    assert_eq!(passed(&news, "POST /x", ALL, "body"), wanted);
}

#[test]
fn the_key_and_the_length_stand_there_once() {
    let headers = [
        ("AUTHORIZATION", "mine"),
        ("Content-Length", "99"),
        ("content-length", "7"),
    ];
    let request = text(&ask(&place("notes"), "POST /a", &headers, "hello").unwrap());
    for name in ["authorization:", "content-length:", "host:", "connection:"] {
        assert_eq!(
            request.to_lowercase().matches(name).count(),
            1,
            "{name} in {request}"
        );
    }
    assert!(request.contains("\r\ncontent-length: 5\r\nauthorization: Bearer [key]\r\n\r\nhello"));
    // A GET has no length, and a send without a body has 0.
    assert!(!text(&ask(&place("web"), "GET /a", &[], "").unwrap()).contains("content-length"));
    assert!(
        text(&ask(&place("notes"), "DELETE /a", &[], "").unwrap())
            .contains("content-length: 0\r\n")
    );
}

#[test]
fn what_only_reads() {
    let news = place("news");
    let is_read = |line: &str| ask(&news, line, &[], "").unwrap().is_read;
    for line in [
        "GET /a",
        "HEAD /a",
        "GET /?pay=1",
        "POST /git-upload-pack",
        "POST /x/git-upload-pack?a=b",
    ] {
        assert!(is_read(line), "{line}");
    }
    for line in [
        "POST /a",
        "PUT /x/git-upload-pack",
        "DELETE /a",
        "GETX /a",
        "POST /x/git-receive-pack?/git-upload-pack",
        "POST /x/../git-upload-pack",
        "POST /x%2f/git-upload-pack",
        "POST /x;/git-upload-pack",
        "POST /x/git-upload-pack/",
    ] {
        assert!(!is_read(line), "{line}");
    }
    assert!(
        !ask(&place("notes"), "POST /git-upload-pack", &[], "")
            .unwrap()
            .is_read
    );
}

#[test]
fn what_is_no_request() {
    let web = place("web");
    let long = format!("/{}", "a".repeat(4_095));
    assert!(ask(&web, &format!("GET {long}"), &[], "").is_ok());
    for line in [
        "get /a",
        " /a",
        "G-T /a",
        "GET a",
        "GET ",
        "GET /a b",
        "GET /a\r\nx: y",
        "GET /\u{e4}",
        "GET /\u{7f}",
        "ABCDEFGHIJKLMNOPQ /",
        &format!("GET {long}a"),
    ] {
        assert!(ask(&web, line, &[], "").is_err(), "{line:?}");
    }
    assert!(ask(&web, "GET /a", &[], "body").is_err());
    assert!(ask(&web, "HEAD /a", &[], "body").is_err());
    let notes = place("notes");
    for header in [
        ("a b", "x"),
        ("", "x"),
        ("a:", "x"),
        ("\u{e4}", "x"),
        ("a", "x\r\ny: z"),
        ("a", "x\ny"),
        ("a", "\t"),
        ("a", "\u{e4}"),
    ] {
        assert!(ask(&notes, "POST /a", &[header], "").is_err(), "{header:?}");
    }
    // 16,384 bytes of headers, 60,000 bytes in all.
    let value = "v".repeat(16_384 - 5);
    assert!(ask(&notes, "POST /a", &[("a", &value)], "").is_ok());
    assert!(ask(&notes, "POST /a", &[("a", &format!("{value}v"))], "").is_err());
    let room = REQUEST_MOST
        - ask(&notes, "POST /a", &[], &"b".repeat(50_000))
            .unwrap()
            .bytes
            .len();
    assert!(ask(&notes, "POST /a", &[], &"b".repeat(50_000 + room)).is_ok());
    assert!(ask(&notes, "POST /a", &[], &"b".repeat(50_001 + room)).is_err());
}

fn fill(place: &Place, fields: &Headers) -> Result<Request, String> {
    let fields: Vec<(&[u8], &[u8])> = fields
        .iter()
        .map(|(name, value)| (name.as_bytes(), value.as_bytes()))
        .collect();
    place.filled(&fields)
}

#[test]
fn a_form() {
    let bank = place("bank");
    // The order is that of the rule.
    let request = fill(
        &bank,
        &[("once", "a-1"), ("to", "bob"), ("amount", "12.34")],
    )
    .unwrap();
    assert!(request.form_ok && !request.is_read);
    assert_eq!((request.amount, &request.once[..]), (1_234, "a-1"));
    let request = text(&request);
    assert!(request.starts_with("POST /pay HTTP/1.1\r\nhost: bank.test\r\n"));
    let end = "content-type: application/json\r\nauthorization: Bearer [key]\r\n\r\n{\"amount\":\"12.34\",\"to\":\"bob\",\"once\":\"a-1\"}";
    assert!(request.ends_with(end), "{request}");
    // The same place takes nothing else, and another one has no form.
    assert!(!ask(&bank, "POST /pay", &[], "{}").unwrap().form_ok);
    for fields in [&[("a", "b")][..], &[]] {
        let why = fill(&place("notes"), fields).err().unwrap();
        assert_eq!(why, "notes has no form");
    }
    let empty = Rule {
        form: "/x",
        ..Rule::new(9, "empty", 2, 2)
    };
    let empty = Place::read(&empty.body()).unwrap();
    assert!(fill(&empty, &[]).is_ok() && fill(&empty, &[("a", "b")]).is_err());

    let good = [("amount", "1.00"), ("to", "bob"), ("once", "x")];
    let with = |at: usize, value: &'static str| {
        let mut fields = good;
        fields[at].1 = value;
        fill(&bank, &fields)
    };
    for amount in ["0.00", "0.01", "1000.00"] {
        assert!(with(0, amount).is_ok(), "{amount}");
    }
    for amount in [
        "1",
        "1.0",
        "1.000",
        "01.00",
        "1,00",
        "-1.00",
        "+1.00",
        " 1.00",
        "1.00 ",
        "1e3.00",
        ".50",
        "1.",
        "",
        "1000.01",
        "99999999999999999999.00",
        "1.0\u{661}",
    ] {
        assert!(with(0, amount).is_err(), "{amount:?}");
    }
    for to in ["", "carol", "alice\nbob", "Bob", "bob "] {
        assert!(with(1, to).is_err(), "{to:?}");
    }
    let (most, more) = ("a".repeat(64), "a".repeat(65));
    let (most, more) = (
        &*Box::leak(most.into_boxed_str()),
        &*Box::leak(more.into_boxed_str()),
    );
    assert!(with(2, most).is_ok());
    for once in ["", more, "a b", "a/b", "\u{e4}", "a\n"] {
        assert!(with(2, once).is_err(), "{once:?}");
    }
    for fields in [
        &good[..2],
        &[good[0], good[1]],
        &[good[0], good[1], ("Once", "x")],
        &[good[0]; 3],
    ] {
        assert!(fill(&bank, fields).is_err(), "{fields:?}");
    }
    assert!(fill(&bank, &[good[0], good[1], good[2], ("more", "x")]).is_err());
}

#[test]
fn a_text_in_a_form() {
    let fields = vec![("say", 2, 20, "")];
    let rule = Rule {
        form: "/say",
        fields,
        ..Rule::new(9, "chat", 2, 2)
    };
    let chat = Place::read(&rule.body()).unwrap();
    let request = text(&fill(&chat, &[("say", "a \"b\" \\ \u{e4}\u{1f600}")]).unwrap());
    assert!(
        request.ends_with("\r\n\r\n{\"say\":\"a \\\"b\\\" \\\\ \u{e4}\u{1f600}\"}"),
        "{request}"
    );
    for bad in ["a\nb", "a\u{7f}", "a\u{85}", "123456789012345678901"] {
        assert!(fill(&chat, &[("say", bad)]).is_err(), "{bad:?}");
    }
}

#[test]
fn the_pieces_for_a_sender_are_the_whole_request() {
    let line = "POST /a";
    // A body that looks like the end of a head, and a header that looks like the key.
    let body = "x: [key]\r\n\r\nauthorization: Bearer [key]\r\n\r\n";
    let headers = [("x-a", "[key]"), ("x-b", "Bearer [key]")];
    for name in ["notes", "news", "web"] {
        let place = place(name);
        let request = ask(&place, line, &headers, body).unwrap();
        let (head, key_line, end) = place.pieces(&request.bytes).unwrap();
        assert_eq!(end, body.as_bytes());
        let (key_line, wanted) = (
            String::from_utf8_lossy(key_line),
            &["authorization: Bearer ", "x-api-key: ", ""],
        );
        assert!(wanted.contains(&&key_line[..]), "{key_line}");
        let key = if key_line.is_empty() { "" } else { "[key]\r\n" };
        let whole = [head, key_line.as_bytes(), key.as_bytes(), b"\r\n", end].concat();
        assert_eq!(whole, request.bytes);
        assert!(!head.windows(4).any(|four| four == b"\r\n\r\n"));
    }
    assert!(place("notes").pieces(b"GET / HTTP/1.1\r\n\r\n").is_none());
    assert!(place("notes").pieces(b"nothing").is_none());
}

#[test]
fn a_rule_that_is_no_rule() {
    for rule in places() {
        let body = rule.body();
        assert!(Place::read(&body).is_some_and(|place| place.name == rule.name));
        for end in 0..body.len() {
            assert!(
                Place::read(&body[..end]).is_none(),
                "{} cut at {end}",
                rule.name
            );
        }
        assert!(Place::read(&[&body[..], &[0]].concat()).is_none());
    }
    for number in [0, 64, 255] {
        assert!(Place::read(&Rule::new(number, "x", 2, 2).body()).is_none());
    }
    assert!(
        Place::read(&Rule::new(1, "x", 3, 2).body()).is_none(),
        "a mode that nobody knows"
    );
    assert_eq!((money(5), money(1_234)), ("0.05".into(), "12.34".into()));
}
