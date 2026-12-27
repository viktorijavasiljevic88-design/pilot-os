//! The network seen from inside (8.7), pairs of sockets, and long writes, on
//! an ordinary computer: the test plays the Linux programs and the door.

use abi::kinds::{fate, world as kind};
use worldsys::http::{Parsed, Request, parse};
use worldsys::linux::*;
use worldsys::msg::{Get, Put};
use worldsys::testing::{self, TestWorld};

const M: u64 = 0x7000_0000;
const STREAM: u64 = 1;
const DATAGRAM: u64 = 2;
const NEW: u64 = u64::MAX;

// ----- requests ---------------------------------------------------------------------

fn request(method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Parsed {
    Parsed::Whole(Request {
        method: method.into(),
        path: path.into(),
        headers: headers
            .iter()
            .map(|(name, value)| (name.as_bytes().to_vec(), value.as_bytes().to_vec()))
            .collect(),
        body: body.to_vec(),
    })
}

fn status(parsed: Parsed) -> &'static str {
    match parsed {
        Parsed::Bad(status, _) => &status[..3],
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_request_is_read_as_it_comes_in_whatever_the_pieces() {
    let get = b"GET /a?b HTTP/1.1\r\nHost: x.test\r\nAccept:  text/* \r\n\r\n";
    let whole = request(
        "GET",
        "/a?b",
        &[("Host", "x.test"), ("Accept", "text/*")],
        b"",
    );
    assert_eq!(parse(get), whole);
    let post = b"POST /p HTTP/1.1\r\nContent-Length: 5\r\n\r\nhello";
    let chunks = b"PUT /c HTTP/1.1\r\ntransfer-encoding: chunked\r\n\r\n3\r\nabc\r\nA;note=1\r\n0123456789\r\n0\r\nx: y\r\n\r\n";
    for (bytes, whole) in [
        (&get[..], whole),
        (
            post,
            request("POST", "/p", &[("Content-Length", "5")], b"hello"),
        ),
        (
            chunks,
            request(
                "PUT",
                "/c",
                &[("transfer-encoding", "chunked")],
                b"abc0123456789",
            ),
        ),
    ] {
        // Every beginning of it is "more", never a wrong answer. What follows it is not looked at.
        for n in 0..bytes.len() {
            assert_eq!(parse(&bytes[..n]), Parsed::More(false), "{n} bytes");
        }
        assert_eq!(parse(bytes), whole);
        assert_eq!(parse(&[bytes, b"GET /second"].concat()), whole);
    }
    // Lines that end with a line feed alone, empty lines before, and the form that proxies get.
    let odd = b"\r\n\nGET http://x.test/deep HTTP/1.0\nA: b\n\n";
    assert_eq!(parse(odd), request("GET", "/deep", &[("A", "b")], b""));
    let waits = b"POST / HTTP/1.1\r\nexpect: 100-continue\r\ncontent-length: 2\r\n\r\n";
    assert_eq!(parse(waits), Parsed::More(true));
    assert_eq!(parse(&[&waits[..], b"x"].concat()), Parsed::More(false));
}

#[test]
fn a_request_that_can_never_be_asked_is_refused_with_a_reason() {
    let head = |lines: &str| format!("GET / HTTP/1.1\r\n{lines}\r\n\r\n").into_bytes();
    for bad in [
        &b"hello\r\n\r\n"[..],
        b"get / HTTP/1.1\r\n\r\n",
        b"GET  / HTTP/1.1\r\n\r\n",
        b"GET / HTTP/1.1 x\r\n\r\n",
        b"GET x HTTP/1.1\r\n\r\n",
        b"GET / SPDY\r\n\r\n",
        &head("no colon"),
        &head("a: b\r\n folded: line"),
        &head("bad name: x"),
        &head("content-length: -1"),
        &head("content-length: 3\r\ncontent-length: 4"),
        &head("content-length: 3\r\ntransfer-encoding: chunked"),
        &[&head("transfer-encoding: chunked")[..], b"xyz\r\n"].concat(),
        &[&head("transfer-encoding: chunked")[..], b"2\r\nabcd\r\n"].concat(),
    ] {
        assert_eq!(
            status(parse(bad)),
            "400",
            "{:?}",
            String::from_utf8_lossy(bad)
        );
    }
    assert_eq!(status(parse(b"GET / HTTP/2.0\r\n\r\n")), "505");
    assert_eq!(status(parse(&head("transfer-encoding: gzip"))), "501");
    // 16,384 bytes of head, 60,000 bytes together (8.7).
    let long = |n: usize| head(&format!("x: {}", "y".repeat(n)));
    assert!(matches!(parse(&long(16_384 - 23)), Parsed::Whole(_)));
    assert_eq!(status(parse(&long(16_384 - 22))), "431");
    assert_eq!(status(parse(&vec![b'A'; 16_385])), "431");
    let body = |n: usize| {
        let mut all = format!("POST / HTTP/1.1\r\ncontent-length: {n}\r\n\r\n").into_bytes();
        all.resize(all.len() + n, b'z');
        all
    };
    assert_eq!(body(59_958).len(), 60_000);
    assert!(matches!(parse(&body(59_958)), Parsed::Whole(_)));
    assert_eq!(status(parse(&body(59_959))), "413");
    assert_eq!(
        status(parse(
            b"POST / HTTP/1.1\r\ncontent-length: 99999999999999999999\r\n\r\n"
        )),
        "413"
    );
    let chunk = b"POST / HTTP/1.1\r\ntransfer-encoding: chunked\r\n\r\nFFFF\r\n";
    assert_eq!(
        status(parse(chunk)),
        "413",
        "told as soon as the size is known"
    );
}

// ----- connections -------------------------------------------------------------------

/// A world whose door has two places: 1 is `one.test`, 7 is `seven.test`.
fn world() -> (TestWorld, u32) {
    let mut t = testing::world(2048, &[]);
    t.turn();
    let hello = t.sent().pop().unwrap();
    let (_, id, _) = Get::open(&hello).unwrap();
    t.deliver(places(id));
    let pid = t.start();
    t.poke(pid, M, &[0; 8192]);
    (t, pid)
}

fn places(id: u32) -> Vec<u8> {
    let m = Put::new(kind::PLACES, id).u16(2);
    m.u8(1)
        .str(b"one")
        .str(b"one.test")
        .u8(7)
        .str(b"seven")
        .str(b"seven.test")
        .done()
}

fn sys(t: &mut TestWorld, who: u32, name: &str, a: [u64; 6]) -> i64 {
    t.call(who, nr(name), a);
    assert!(!t.waits(who), "{name} waits");
    t.result(who)
}

fn connect(t: &mut TestWorld, pid: u32, fd: u64, ip: [u8; 4], port: u16) -> i64 {
    let mut to = [0u8; 16];
    to[0] = 2;
    to[2..4].copy_from_slice(&port.to_be_bytes());
    to[4..8].copy_from_slice(&ip);
    t.poke(pid, M, &to);
    sys(t, pid, "connect", [fd, M, 16, 0, 0, 0])
}

fn write(t: &mut TestWorld, pid: u32, fd: u64, bytes: &[u8]) -> i64 {
    t.poke(pid, M + 4096, bytes);
    sys(t, pid, "write", [fd, M + 4096, bytes.len() as u64, 0, 0, 0])
}

fn read(t: &mut TestWorld, pid: u32, fd: u64) -> Result<Vec<u8>, i64> {
    match sys(t, pid, "read", [fd, M + 1024, 1000, 0, 0, 0]) {
        n if n >= 0 => Ok(t.peek(pid, M + 1024, n as usize)),
        e => Err(e),
    }
}

fn poll(t: &mut TestWorld, pid: u32, fd: u64) -> u32 {
    t.poke(
        pid,
        M,
        &[
            &(fd as u32).to_le_bytes()[..],
            &0x2005u16.to_le_bytes(),
            &[0, 0],
        ]
        .concat(),
    );
    sys(t, pid, "poll", [M, 1, 0, 0, 0, 0]);
    u16::from_le_bytes(t.peek(pid, M + 6, 2).try_into().unwrap()) as u32
}

/// The one ASK that the world has sent: (id, step, had, place, method, path, headers, body).
type Asked = (
    u32,
    u32,
    u64,
    u8,
    String,
    String,
    Vec<(String, String)>,
    Vec<u8>,
);

fn asked(t: &mut TestWorld) -> Asked {
    let sent = t.sent();
    assert_eq!(sent.len(), 1, "one message for the door");
    let (what, id, mut get) = Get::open(&sent[0]).unwrap();
    assert_eq!(what, kind::ASK);
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let (step, had, place) = (get.u32().unwrap(), get.u64().unwrap(), get.u8().unwrap());
    let (method, path) = (text(get.str(99).unwrap()), text(get.str(9999).unwrap()));
    let headers = (0..get.u16().unwrap())
        .map(|_| (text(get.str(999).unwrap()), text(get.str(9999).unwrap())))
        .collect();
    let body = get.str(60_000).unwrap().to_vec();
    get.end().unwrap();
    (id, step, had, place, method, path, headers, body)
}

fn part(id: u32, bytes: &[u8]) -> Vec<u8> {
    Put::new(kind::PART, id).str(bytes).done()
}

fn end(id: u32, result: u8) -> Vec<u8> {
    Put::new(kind::END, id).u8(result).done()
}

fn socket(t: &mut TestWorld, pid: u32) -> u64 {
    let fd = sys(t, pid, "socket", [2, STREAM, 0, 0, 0, 0]);
    assert!(fd > 0, "{fd}");
    fd as u64
}

#[test]
fn a_request_becomes_one_ask_and_the_parts_become_the_answer() {
    let (mut t, pid) = world();
    let hosts =
        t.w.files
            .walk(worldsys::files::ROOT, b"/etc/hosts", true)
            .unwrap();
    let hosts = worldsys::files::read_all(&mut t.w, hosts).unwrap();
    assert_eq!(
        hosts,
        b"127.0.0.1 localhost\n10.77.0.1 one.test one\n10.77.0.7 seven.test seven\n"
    );
    t.w.procs.get_mut(pid).unwrap().step = 9;
    let fd = socket(&mut t, pid);
    assert_eq!(read(&mut t, pid, fd), Err(-ENOTCONN as i64));
    assert_eq!(connect(&mut t, pid, fd, [10, 77, 0, 7], 80), 0);
    assert_eq!(
        connect(&mut t, pid, fd, [10, 77, 0, 7], 80),
        -EISCONN as i64
    );
    assert_eq!(poll(&mut t, pid, fd), POLLOUT);
    assert_eq!(
        write(&mut t, pid, fd, b"POST /x HTTP/1.1\r\nHost: seven.test\r\n"),
        36
    );
    assert!(
        t.sent().is_empty(),
        "nothing leaves before the request is whole"
    );
    assert_eq!(write(&mut t, pid, fd, b"Content-Length: 2\r\n\r\nhi"), 23);
    let (id, step, had, place, method, path, headers, body) = asked(&mut t);
    assert_eq!(
        (step, had, place, &method[..], &path[..]),
        (9, NEW, 7, "POST", "/x")
    );
    let pairs: Vec<(&str, &str)> = headers.iter().map(|(a, b)| (&a[..], &b[..])).collect();
    assert_eq!(pairs, [("Host", "seven.test"), ("Content-Length", "2")]);
    assert_eq!(body, b"hi");
    // The program waits; a PART wakes it.
    t.call(pid, nr("read"), [fd, M + 1024, 5, 0, 0, 0]);
    assert!(t.waits(pid));
    t.deliver(part(id, b"HTTP/1.1 200 OK\r\n\r\n"));
    assert!(!t.waits(pid));
    assert_eq!(
        (t.result(pid), t.peek(pid, M + 1024, 5)),
        (5, b"HTTP/".to_vec())
    );
    assert_eq!(poll(&mut t, pid, fd), POLLIN | POLLOUT);
    t.deliver(part(id, b"body"));
    t.deliver(end(id, 0));
    assert_eq!(poll(&mut t, pid, fd), POLLIN | POLLOUT | POLLRDHUP);
    assert_eq!(
        read(&mut t, pid, fd),
        Ok(b"1.1 200 OK\r\n\r\nbody".to_vec())
    );
    assert_eq!(
        read(&mut t, pid, fd),
        Ok(Vec::new()),
        "the end of the connection"
    );
    assert_eq!(
        write(&mut t, pid, fd, b"GET / HTTP/1.1\r\n\r\n"),
        -ECONNRESET as i64
    );
    let before = t.w.core.dropped;
    t.deliver(part(id, b"late"));
    assert_eq!(
        t.w.core.dropped,
        before + 1,
        "an answer with an unknown id is dropped and counted"
    );
    assert_eq!(sys(&mut t, pid, "close", [fd, 0, 0, 0, 0, 0]), 0);
    assert!(t.sent().is_empty() && t.w.http.count() == 0 && t.w.pipes.count() == 0);
}

#[test]
fn closing_before_the_end_says_gone_and_a_cut_line_is_a_reset() {
    let (mut t, pid) = world();
    let get = b"GET / HTTP/1.1\r\n\r\n";
    let fd = socket(&mut t, pid);
    connect(&mut t, pid, fd, [10, 77, 0, 1], 80);
    write(&mut t, pid, fd, get);
    let id = asked(&mut t).0;
    t.deliver(part(id, b"some"));
    sys(&mut t, pid, "close", [fd, 0, 0, 0, 0, 0]);
    let sent = t.sent();
    let (what, gone, rest) = Get::open(&sent[0]).unwrap();
    assert_eq!((what, gone, rest.end()), (kind::GONE, id, Some(())));
    // The ends of section 11, without and with bytes before them.
    for (result, bytes, last) in [
        (0, &b""[..], Ok(Vec::new())),
        (0, b"HTTP/1.1 200 OK\r\n\r\n", Ok(Vec::new())),
        (1, b"", Err(-ECONNRESET as i64)),
        (2, b"", Err(-ECONNRESET as i64)),
        (2, b"half", Err(-ECONNRESET as i64)),
    ] {
        let fd = socket(&mut t, pid);
        connect(&mut t, pid, fd, [10, 77, 0, 1], 80);
        write(&mut t, pid, fd, get);
        let id = asked(&mut t).0;
        if !bytes.is_empty() {
            t.deliver(part(id, bytes));
        }
        t.deliver(end(id, result));
        if !bytes.is_empty() {
            assert_eq!(
                read(&mut t, pid, fd),
                Ok(bytes.to_vec()),
                "what has come is given first"
            );
        }
        assert_eq!(
            read(&mut t, pid, fd),
            last,
            "END {result} after {} bytes",
            bytes.len()
        );
        assert_eq!(
            read(&mut t, pid, fd),
            Ok(Vec::new()),
            "the error is told once"
        );
        sys(&mut t, pid, "close", [fd, 0, 0, 0, 0, 0]);
        assert!(t.sent().is_empty(), "no GONE after the end");
    }
}

/// 10.5: what the door says about a request itself, as an HTTP answer.
#[test]
fn the_words_of_the_door_become_an_answer() {
    let (mut t, pid) = world();
    let get = b"GET / HTTP/1.1\r\n\r\n";
    let own = |id, what, number, text: &str| {
        let m = Put::new(kind::OWN, id).u8(what).u32(number);
        m.str(text.as_bytes()).done()
    };
    let cases = [
        (
            (fate::HELD, 7, ""),
            "403 Held as send 7",
            r#"{"held":7,"say":"Waiting for the owner. Use the wait tool with number 7, then run the same command again."}"#,
        ),
        (
            (fate::REFUSED, 0, "a \"b\" \\ \r\nc"),
            "403 Refused",
            r#"{"refused":"a \"b\" \\   c"}"#,
        ),
        (
            (fate::LOOKS_LIKE, 7, "it looks like send 7, 9"),
            "409 Looks like send 7",
            r#"{"looks_like":[7,9],"say":"Look at it with the sent tool. If you want to send something else, run the command again."}"#,
        ),
        (
            (fate::DONE, 12, ""),
            "409 Done as send 12",
            r#"{"done":12}"#,
        ),
        (
            (fate::NEVER_LEFT, 3, "no connection to bank.test"),
            "502 Never left",
            r#"{"never_left":"no connection to bank.test"}"#,
        ),
    ];
    for ((what, number, text), status, body) in cases {
        let fd = socket(&mut t, pid);
        connect(&mut t, pid, fd, [10, 77, 0, 1], 80);
        write(&mut t, pid, fd, get);
        let id = asked(&mut t).0;
        // A message that is cut changes nothing.
        let m = own(id, what, number, text);
        t.deliver(m[..m.len() - 1].to_vec());
        assert_eq!(poll(&mut t, pid, fd), POLLOUT);
        t.deliver(m);
        let length = body.len();
        let whole = format!(
            "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{body}"
        );
        let mut got = Vec::new();
        while let Ok(more) = read(&mut t, pid, fd) {
            if more.is_empty() {
                break;
            }
            got.extend(more);
        }
        assert_eq!(String::from_utf8(got).unwrap(), whole);
        sys(&mut t, pid, "close", [fd, 0, 0, 0, 0, 0]);
        assert!(t.sent().is_empty(), "no GONE after the end");
    }
    // Words of the door never stand in the middle of an answer. Nor does it
    // help a program if nobody knows what they mean.
    for (what, before) in [(fate::DONE, &b"HTTP/1.1 2"[..]), (99, b"")] {
        let fd = socket(&mut t, pid);
        connect(&mut t, pid, fd, [10, 77, 0, 1], 80);
        write(&mut t, pid, fd, get);
        let id = asked(&mut t).0;
        if !before.is_empty() {
            t.deliver(part(id, before));
        }
        t.deliver(own(id, what, 1, ""));
        if !before.is_empty() {
            assert_eq!(read(&mut t, pid, fd), Ok(before.to_vec()));
        }
        assert_eq!(read(&mut t, pid, fd), Err(-ECONNRESET as i64));
        sys(&mut t, pid, "close", [fd, 0, 0, 0, 0, 0]);
        assert!(t.sent().is_empty());
    }
}

#[test]
fn a_put_back_resets_open_reads_and_asks_open_sends_again() {
    let (mut t, pid) = world();
    let (reads, sends, half) = (
        socket(&mut t, pid),
        socket(&mut t, pid),
        socket(&mut t, pid),
    );
    for fd in [reads, sends, half] {
        connect(&mut t, pid, fd, [10, 77, 0, 1], 80);
    }
    write(&mut t, pid, reads, b"GET /r HTTP/1.1\r\n\r\n");
    let read_id = asked(&mut t).0;
    write(
        &mut t,
        pid,
        sends,
        b"POST /s HTTP/1.1\r\ncontent-length: 1\r\n\r\n1",
    );
    let send_id = asked(&mut t).0;
    write(&mut t, pid, half, b"GET /h HT");
    t.deliver(part(read_id, b"abc"));
    t.deliver(part(send_id, b"0123456789"));
    assert_eq!(sys(&mut t, pid, "read", [sends, M + 1024, 4, 0, 0, 0]), 4);
    // The world is put back.
    // SAFETY: page 0 of the test world; history writes the new epoch there.
    unsafe { *(t.w.base.add(16) as *mut u64) += 1 };
    t.settle();
    let hello = t.sent();
    assert_eq!(
        hello.len(),
        1,
        "HELLO, and no ASK before the door has answered"
    );
    let (what, hello_id, _) = Get::open(&hello[0]).unwrap();
    assert_eq!(what, kind::HELLO);
    // What was on its way belongs to another time.
    t.deliver(part(send_id, b"old"));
    assert_eq!(read(&mut t, pid, reads), Ok(b"abc".to_vec()));
    assert_eq!(poll(&mut t, pid, reads) & POLLERR, POLLERR);
    assert_eq!(read(&mut t, pid, reads), Err(-ECONNRESET as i64));
    // A request that becomes whole now waits for the door too.
    write(&mut t, pid, half, b"TP/1.1\r\n\r\n");
    assert!(t.sent().is_empty());
    t.deliver(places(hello_id));
    let asks: Vec<(u64, String)> = t
        .sent()
        .iter()
        .map(|m| {
            let (what, _, mut get) = Get::open(m).unwrap();
            assert_eq!(what, kind::ASK);
            let had = (get.u32(), get.u64().unwrap()).1;
            let path = (get.u8(), get.str(9), get.str(9).unwrap()).2;
            (had, String::from_utf8_lossy(path).into_owned())
        })
        .collect();
    assert_eq!(
        asks,
        [(10, "/s".into()), (NEW, "/h".into())],
        "`had` = the bytes that have come"
    );
    // The door leaves out what the program has. The answer is whole, and it comes once.
    let new_id = send_id + 2; // HELLO took one number
    t.deliver(part(new_id, b"rest"));
    t.deliver(end(new_id, 0));
    assert_eq!(read(&mut t, pid, sends), Ok(b"456789rest".to_vec()));
    assert_eq!(read(&mut t, pid, sends), Ok(Vec::new()));
}

#[test]
fn a_request_that_never_ends_is_refused_in_the_end() {
    let (mut t, pid) = world();
    let fd = socket(&mut t, pid);
    connect(&mut t, pid, fd, [10, 77, 0, 1], 80);
    // All chunks have come, but the lines behind them never end.
    write(
        &mut t,
        pid,
        fd,
        b"POST / HTTP/1.1\r\ntransfer-encoding: chunked\r\n\r\n0\r\n",
    );
    let mut written = 0;
    while poll(&mut t, pid, fd) & POLLIN == 0 {
        written += write(&mut t, pid, fd, &[b'x'; 4096]);
        assert!(written < 500_000, "the world kernel keeps everything");
    }
    assert!(read(&mut t, pid, fd).unwrap().starts_with(b"HTTP/1.1 413 "));
    assert_eq!(write(&mut t, pid, fd, b"more"), -ECONNRESET as i64);
    assert!(t.sent().is_empty());
}

#[test]
fn only_places_can_be_reached_and_what_is_not_built_says_so() {
    let (mut t, pid) = world();
    let fd = socket(&mut t, pid);
    for (ip, port, result) in [
        ([10, 77, 0, 2], 80, ENETUNREACH),
        ([10, 77, 0, 1], 443, ENETUNREACH),
        ([1, 1, 1, 1], 80, ENETUNREACH),
        ([127, 0, 0, 1], 80, ECONNREFUSED), // the world itself, where nobody listens
        ([10, 77, 0, 254], 80, ECONNREFUSED),
    ] {
        assert_eq!(
            connect(&mut t, pid, fd, ip, port),
            -result as i64,
            "{ip:?}:{port}"
        );
    }
    assert_eq!(
        sys(&mut t, pid, "connect", [0, M, 16, 0, 0, 0]),
        -ENOTSOCK as i64
    );
    assert_eq!(
        sys(&mut t, pid, "getpeername", [fd, M, M + 64, 0, 0, 0]),
        -ENOTCONN as i64
    );
    // Families, kinds and protocols that a world does not have (8.5), counted (8.4).
    assert_eq!(
        sys(&mut t, pid, "socket", [16, 3, 0, 0, 0, 0]),
        -EAFNOSUPPORT as i64
    );
    // A raw socket, and datagrams between Unix sockets.
    for (family, sort) in [(2, 3), (1, DATAGRAM)] {
        assert_eq!(
            sys(&mut t, pid, "socket", [family, sort, 0, 0, 0, 0]),
            -ESOCKTNOSUPPORT as i64
        );
    }
    assert_eq!(
        sys(&mut t, pid, "socket", [2, 1, 17, 0, 0, 0]),
        -EPROTONOSUPPORT as i64
    );
    connect(&mut t, pid, fd, [10, 77, 0, 7], 80);
    t.poke(pid, M + 64, &16u32.to_le_bytes());
    assert_eq!(sys(&mut t, pid, "getpeername", [fd, M, M + 64, 0, 0, 0]), 0);
    assert_eq!(t.peek(pid, M, 8), [2, 0, 0, 80, 10, 77, 0, 7]);
    // Options: some are kept, the facts are told, the rest is refused and counted.
    t.poke(pid, M, &1u32.to_le_bytes());
    assert_eq!(sys(&mut t, pid, "setsockopt", [fd, 6, 1, M, 4, 0]), 0);
    for (level, name, value) in [(6, 1, 1u32), (1, 3, 1), (1, 4, 0), (1, 39, 2), (6, 4, 7200)] {
        t.poke(pid, M + 64, &4u32.to_le_bytes());
        assert_eq!(
            sys(
                &mut t,
                pid,
                "getsockopt",
                [fd, level, name, M + 32, M + 64, 0]
            ),
            0
        );
        assert_eq!(
            t.peek(pid, M + 32, 4),
            value.to_le_bytes(),
            "option {level} {name}"
        );
    }
    assert_eq!(
        sys(&mut t, pid, "setsockopt", [fd, 1, 13, M, 8, 0]),
        -ENOPROTOOPT as i64
    );
    let refused = worldsys::calls::refused_text(&t.w);
    for line in [
        "socket_family 0x10 1",
        "socket_kind 0x2 1",
        "socket_kind 0x3 1",
        "socket_protocol 0x11 1",
        "sockopt 0x1000d 1",
    ] {
        assert!(
            refused.lines().any(|l| l == line),
            "{line} is not in\n{refused}"
        );
    }
    // A program that is no HTTP client hears it from the world kernel, not from the door.
    write(&mut t, pid, fd, b"SSH-2.0-x\r\n");
    assert!(
        read(&mut t, pid, fd)
            .unwrap()
            .starts_with(b"HTTP/1.1 400 Bad Request\r\n")
    );
    assert_eq!(read(&mut t, pid, fd), Ok(Vec::new()));
    assert!(t.sent().is_empty());
}

/// A server on 127.0.0.1, port 3000, made by `pid`.
fn server(t: &mut TestWorld, pid: u32) -> u64 {
    let fd = socket(t, pid);
    t.poke(
        pid,
        M,
        &[2, 0, 11, 184, 127, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    );
    assert_eq!(sys(t, pid, "bind", [fd, M, 16, 0, 0, 0]), 0);
    assert_eq!(sys(t, pid, "listen", [fd, 5, 0, 0, 0, 0]), 0);
    fd
}

// What programs see of it is compared with Linux: world/tests/process/sockets.c.
#[test]
fn a_connection_inside_the_world_lives_in_its_memory_and_the_door_hears_nothing() {
    let (mut t, pid) = world();
    let home = [127, 0, 0, 1];
    t.call(pid, nr("clone"), [SIGCHLD as u64, 0, 0, 0, 0, 0]);
    let child = t.result(pid) as u32;
    let listens = server(&mut t, pid);
    t.call(pid, nr("accept"), [listens, 0, 0, 0, 0, 0]);
    assert!(t.waits(pid));
    let fd = socket(&mut t, child);
    assert_eq!(connect(&mut t, child, fd, home, 3000), 0);
    assert!(!t.waits(pid), "the client wakes who waits in accept");
    let there = t.result(pid) as u64;
    assert_eq!(write(&mut t, child, fd, b"before"), 6);
    t.call(child, nr("read"), [fd, M + 1024, 100, 0, 0, 0]);
    assert!(t.waits(child));
    // The world is put back in the middle of the conversation: it goes on.
    // SAFETY: page 0 of the test world; history writes the new epoch there.
    unsafe { *(t.w.base.add(16) as *mut u64) += 1 };
    t.settle();
    let hello = t.sent();
    assert_eq!(
        Get::open(&hello[0]).map(|(what, id, _)| {
            t.deliver(places(id));
            what
        }),
        Some(kind::HELLO)
    );
    assert_eq!(read(&mut t, pid, there), Ok(b"before".to_vec()));
    assert_eq!(write(&mut t, pid, there, b"after"), 5);
    assert_eq!((t.waits(child), t.result(child)), (false, 5));
    assert_eq!(t.peek(child, M + 1024, 5), b"after");
    // Nothing is left when all is closed; the port is free at once.
    for fd in [there, listens] {
        sys(&mut t, pid, "close", [fd, 0, 0, 0, 0, 0]);
    }
    assert_eq!(read(&mut t, child, fd), Ok(Vec::new()));
    sys(&mut t, child, "close", [fd, 0, 0, 0, 0, 0]);
    assert_eq!((t.w.pipes.count(), t.w.local.count()), (0, 0));
    let listens = server(&mut t, pid);
    // A client that is not accepted yet goes with the server.
    let fd = socket(&mut t, child);
    connect(&mut t, child, fd, home, 3000);
    sys(&mut t, pid, "close", [listens, 0, 0, 0, 0, 0]);
    assert_eq!(read(&mut t, child, fd), Err(-ECONNRESET as i64));
    sys(&mut t, child, "close", [fd, 0, 0, 0, 0, 0]);
    assert_eq!((t.w.pipes.count(), t.w.local.count()), (0, 0));
    assert!(t.sent().is_empty(), "nothing of all this is for the door");
}

// What programs see of it is compared with Linux: world/tests/process/datagrams.c.
#[test]
fn datagrams_stay_inside_and_never_use_up_the_memory_of_the_world_kernel() {
    let (mut t, pid) = world();
    let address = |ip: [u8; 4], port: u16| {
        let port = port.to_be_bytes();
        let mut to = [0u8; 16];
        to[..8].copy_from_slice(&[2, 0, port[0], port[1], ip[0], ip[1], ip[2], ip[3]]);
        to
    };
    let dgram = |t: &mut TestWorld| sys(t, pid, "socket", [2, DATAGRAM, 0, 0, 0, 0]) as u64;
    let boxes: Vec<u64> = (0..12)
        .map(|n| {
            let fd = dgram(&mut t);
            t.poke(pid, M, &address([0; 4], 5000 + n));
            assert_eq!(sys(&mut t, pid, "bind", [fd, M, 16, 0, 0, 0]), 0);
            fd
        })
        .collect();
    let from = dgram(&mut t);
    let send = |t: &mut TestWorld, ip: [u8; 4], port: u16, len: u64| {
        t.poke(pid, M, &address(ip, port));
        sys(t, pid, "sendto", [from, M + 4096, len, 0, M, 16])
    };
    // Every send works, as on Linux. A box takes messages until it is full, and
    // all boxes together take no more than 1 MB.
    let mut each = Vec::new();
    for n in 0..12 {
        for _ in 0..200 {
            assert_eq!(send(&mut t, [127, 0, 0, 1], 5000 + n, 4000), 4000);
        }
    }
    for fd in boxes {
        let a = [fd, M + 4096, 4096, 0x40, 0, 0]; // MSG_DONTWAIT
        let mut came = 0;
        while sys(&mut t, pid, "recvfrom", a) == 4000 {
            came += 1;
        }
        assert_eq!(sys(&mut t, pid, "recvfrom", a), -EAGAIN as i64);
        each.push(came);
        sys(&mut t, pid, "close", [fd, 0, 0, 0, 0, 0]);
    }
    assert_eq!(
        each[..4],
        [45, 45, 45, 45],
        "212,992 bytes, each with 768 more"
    );
    let all: usize = each.iter().sum();
    assert_eq!(all, (1 << 20) / 4768, "{each:?}");
    // A place hears no datagram, and neither does the door.
    assert_eq!(send(&mut t, [10, 77, 0, 7], 53, 3), 3);
    assert_eq!(send(&mut t, [10, 77, 0, 8], 53, 3), -ENETUNREACH as i64);
    let refused = worldsys::calls::refused_text(&t.w);
    assert!(refused.contains("datagram_to_place 0x35 1\n"), "{refused}");
    sys(&mut t, pid, "close", [from, 0, 0, 0, 0, 0]);
    assert_eq!(t.w.posts.count(), 0);
    assert!(t.sent().is_empty(), "nothing of all this is for the door");
}

#[test]
fn a_server_without_a_free_file_number_keeps_its_clients() {
    let (mut t, pid) = world();
    let listens = server(&mut t, pid);
    let fd = socket(&mut t, pid);
    connect(&mut t, pid, fd, [127, 0, 0, 1], 3000);
    write(&mut t, pid, fd, b"hello");
    let mut last = fd;
    loop {
        match sys(&mut t, pid, "fcntl", [fd, 0, 0, 0, 0, 0]) {
            n if n > 0 => last = n as u64,
            e => break assert_eq!(e, -EMFILE as i64),
        }
    }
    let accept = |t: &mut TestWorld| sys(t, pid, "accept4", [listens, 0, 0, 0, 0, 0]);
    assert_eq!(accept(&mut t), -EMFILE as i64);
    sys(&mut t, pid, "close", [last, 0, 0, 0, 0, 0]);
    assert_eq!(accept(&mut t), last as i64);
    assert_eq!(read(&mut t, pid, last), Ok(b"hello".to_vec()));
}

#[test]
fn only_bytes_can_be_sent_to_another_program() {
    let (mut t, pid) = world();
    let (a, b) = pair(&mut t, pid);
    // A file number beside one byte: SOL_SOCKET (1), SCM_RIGHTS (1).
    let head = |control: u64, len: u64| [0, 0, M + 200, 1, control, len, 0].map(u64::to_le_bytes);
    t.poke(pid, M + 100, b"x");
    t.poke(pid, M + 200, &[M + 100, 1].map(u64::to_le_bytes).concat());
    t.poke(
        pid,
        M + 300,
        &[20, 1 | 1 << 32, a].map(u64::to_le_bytes).concat(),
    );
    t.poke(pid, M + 400, &head(M + 300, 24).concat());
    let send = |t: &mut TestWorld| sys(t, pid, "sendmsg", [a, M + 400, 0, 0, 0, 0]);
    assert_eq!(send(&mut t), -EINVAL as i64);
    assert_eq!(read(&mut t, pid, b), Err(-EAGAIN as i64), "nothing went");
    let refused = worldsys::calls::refused_text(&t.w);
    assert!(
        refused.lines().any(|l| l == "sendmsg_beside 0x10001 1"),
        "{refused}"
    );
    t.poke(pid, M + 400, &head(0, 0).concat());
    assert_eq!(send(&mut t), 1);
    assert_eq!(read(&mut t, pid, b), Ok(b"x".to_vec()));
}

#[test]
fn an_answer_that_finds_no_page_ends_its_connection_and_nobody_else() {
    let (mut t, pid) = world();
    let fd = socket(&mut t, pid);
    connect(&mut t, pid, fd, [10, 77, 0, 1], 80);
    write(&mut t, pid, fd, b"GET / HTTP/1.1\r\n\r\n");
    let id = asked(&mut t).0;
    let mut held = Vec::new();
    while let Some(page) = t.w.mem.pages.alloc() {
        held.push(page);
    }
    t.deliver(part(id, &[7; 9000]));
    let sent = t.sent();
    assert_eq!(
        Get::open(&sent[0]).map(|(what, of, _)| (what, of)),
        Some((kind::GONE, id))
    );
    assert!(t.lives(pid));
    for page in held {
        t.w.mem.pages.release(page);
    }
    assert_eq!(read(&mut t, pid, fd), Err(-ECONNRESET as i64));
    assert_eq!(t.w.mem.stats.ended_for_room, 0);
}

// ----- pairs of sockets, long writes ---------------------------------------------------

fn pair(t: &mut TestWorld, pid: u32) -> (u64, u64) {
    assert_eq!(
        sys(
            t,
            pid,
            "socketpair",
            [1, STREAM | O_NONBLOCK as u64, 0, M, 0, 0]
        ),
        0
    );
    let fds = t.peek(pid, M, 8);
    let fd = |at: usize| u32::from_le_bytes(fds[at..at + 4].try_into().unwrap()) as u64;
    (fd(0), fd(4))
}

#[test]
fn a_pair_of_sockets_carries_bytes_both_ways() {
    let (mut t, pid) = world();
    let again = -EAGAIN as i64;
    let (a, b) = pair(&mut t, pid);
    assert_eq!(
        (read(&mut t, pid, a), poll(&mut t, pid, a)),
        (Err(again), POLLOUT)
    );
    assert_eq!(
        (
            write(&mut t, pid, a, b"to b"),
            write(&mut t, pid, b, b"to a")
        ),
        (4, 4)
    );
    // A look (MSG_PEEK) leaves the bytes there; recvmsg puts them into pieces.
    assert_eq!(sys(&mut t, pid, "recvfrom", [a, M + 512, 99, 2, 0, 0]), 4);
    let pieces = [M + 600, 1, M + 700, 50].map(u64::to_le_bytes).concat();
    t.poke(pid, M + 200, &pieces);
    t.poke(
        pid,
        M + 300,
        &[0, 0, M + 200, 2, 0, 0, 0].map(u64::to_le_bytes).concat(),
    );
    assert_eq!(sys(&mut t, pid, "recvmsg", [a, M + 300, 0, 0, 0, 0]), 4);
    assert_eq!(
        (t.peek(pid, M + 600, 1), t.peek(pid, M + 700, 3)),
        (b"t".to_vec(), b"o a".to_vec())
    );
    // One direction ends: the other end reads what is left, then the end; the way back stays open.
    assert_eq!(sys(&mut t, pid, "shutdown", [a, 1, 0, 0, 0, 0]), 0);
    assert_eq!(poll(&mut t, pid, b), POLLIN | POLLOUT | POLLRDHUP);
    assert_eq!(
        (read(&mut t, pid, b), read(&mut t, pid, b)),
        (Ok(b"to b".to_vec()), Ok(Vec::new()))
    );
    assert_eq!(
        (write(&mut t, pid, b, b"still"), read(&mut t, pid, a)),
        (5, Ok(b"still".to_vec()))
    );
    let no_signal = 0x4000;
    assert_eq!(
        sys(&mut t, pid, "sendto", [a, M, 1, no_signal, 0, 0]),
        -EPIPE as i64
    );
    // b is closed with a byte that nobody read: a hears of it once.
    let (a, b) = pair(&mut t, pid);
    write(&mut t, pid, a, b"unread");
    write(&mut t, pid, b, b"last");
    sys(&mut t, pid, "close", [b, 0, 0, 0, 0, 0]);
    assert_eq!(
        poll(&mut t, pid, a) & (POLLHUP | POLLERR),
        POLLHUP | POLLERR
    );
    assert_eq!(read(&mut t, pid, a), Ok(b"last".to_vec()));
    assert_eq!(read(&mut t, pid, a), Err(-ECONNRESET as i64));
    assert_eq!(read(&mut t, pid, a), Ok(Vec::new()));
    sys(&mut t, pid, "close", [a, 0, 0, 0, 0, 0]);
    assert_eq!(
        t.w.pipes.count(),
        2,
        "only the two directions of the first pair are left"
    );
    assert!(t.lives(pid));
    // Nobody reads: SIGPIPE, as for a pipe.
    let (a, b) = pair(&mut t, pid);
    sys(&mut t, pid, "close", [b, 0, 0, 0, 0, 0]);
    t.call(pid, nr("write"), [a, M, 1, 0, 0, 0]);
    assert!(!t.lives(pid));
    assert_eq!(t.w.pipes.count(), 0);
}

#[test]
fn a_long_write_waits_and_goes_on_until_every_byte_is_through() {
    let (mut t, pid) = world();
    sys(&mut t, pid, "pipe2", [M, 0, 0, 0, 0, 0]);
    let fds = t.peek(pid, M, 8);
    let (from, to) = (fds[0] as u64, fds[4] as u64);
    t.call(pid, nr("clone"), [SIGCHLD as u64, 0, 0, 0, 0, 0]);
    let child = t.result(pid) as u32;
    let text: Vec<u8> = (0..200_000u32).map(|i| (i % 253) as u8).collect();
    t.poke(pid, 0x7100_0000, &text);
    t.poke(child, 0x7200_0000, &[0; 65_536]);
    t.call(pid, nr("write"), [to, 0x7100_0000, 200_000, 0, 0, 0]);
    assert!(t.waits(pid), "the pipe holds 65,536 bytes");
    let mut got = Vec::new();
    while got.len() < 200_000 {
        let n = sys(&mut t, child, "read", [from, 0x7200_0000, 30_000, 0, 0, 0]);
        got.extend(t.peek(child, 0x7200_0000, n as usize));
        if got.len() == 60_000 {
            // A put-back in the middle: the count so far is in the note.
            // SAFETY: page 0 of the test world; history writes the new epoch there.
            unsafe { *(t.w.base.add(16) as *mut u64) += 1 };
        }
    }
    assert!(got == text, "every byte once, in order");
    assert_eq!((t.waits(pid), t.result(pid)), (false, 200_000));
    // A handler ends the wait: the call gives the count so far, not EINTR.
    let action = [0x40_0078, SA_RESTORER | SA_RESTART, 0x40_0078, 0].map(u64::to_le_bytes);
    t.poke(pid, M, &action.concat());
    sys(&mut t, pid, "rt_sigaction", [SIGUSR1 as u64, M, 0, 8, 0, 0]);
    t.call(pid, nr("write"), [to, 0x7100_0000, 200_000, 0, 0, 0]);
    assert!(t.waits(pid));
    sys(
        &mut t,
        child,
        "kill",
        [pid as u64, SIGUSR1 as u64, 0, 0, 0, 0],
    );
    t.settle();
    let sp = worldsys::core::frame(&mut t.w, pid).gpr[7];
    let saved_rax = t.peek(pid, sp + 8 + 40 + 13 * 8, 8);
    assert_eq!(u64::from_le_bytes(saved_rax.try_into().unwrap()), 65_536);
}

#[test]
fn the_length_and_the_rights_of_an_open_file_can_be_set() {
    let (mut t, pid) = world();
    t.poke(pid, M, b"/tmp/f\0");
    let fd = sys(
        &mut t,
        pid,
        "open",
        [M, (O_RDWR | O_CREAT) as u64, 0o644, 0, 0, 0],
    ) as u64;
    write(&mut t, pid, fd, b"0123456789");
    assert_eq!(sys(&mut t, pid, "ftruncate", [fd, 4, 0, 0, 0, 0]), 0);
    assert_eq!(sys(&mut t, pid, "ftruncate", [fd, 6, 0, 0, 0, 0]), 0);
    assert_eq!(
        sys(&mut t, pid, "ftruncate", [fd, -1i64 as u64, 0, 0, 0, 0]),
        -EINVAL as i64
    );
    assert_eq!(sys(&mut t, pid, "fchmod", [fd, 0o100755, 0, 0, 0, 0]), 0);
    let ino =
        t.w.files
            .walk(worldsys::files::ROOT, b"/tmp/f", true)
            .unwrap();
    assert_eq!(
        worldsys::files::read_all(&mut t.w, ino),
        Ok(b"0123\0\0".to_vec())
    );
    assert_eq!(t.w.files.node(ino).unwrap().mode, 0o755);
    let read_only = sys(&mut t, pid, "open", [M, O_RDONLY as u64, 0, 0, 0, 0]) as u64;
    assert_eq!(
        sys(&mut t, pid, "ftruncate", [read_only, 0, 0, 0, 0, 0]),
        -EINVAL as i64
    );
    assert_eq!(
        sys(&mut t, pid, "ftruncate", [0, 0, 0, 0, 0, 0]),
        -EINVAL as i64,
        "/dev/null has no length"
    );
}
