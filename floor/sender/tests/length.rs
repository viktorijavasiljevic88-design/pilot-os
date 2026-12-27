//! How long an answer is, as it says itself (contract, 13.3).

use sender::sendcore::Length;

const GET: &[u8] = b"GET /x HTTP/1.1\r\nhost: a.test\r\n\r\n";
const HEAD: &[u8] = b"HEAD /x HTTP/1.1\r\nhost: a.test\r\n\r\n";

/// Gives the answer in pieces of `step` bytes. How many bytes had come when it was whole?
fn whole_after(request: &[u8], answer: &[u8], step: usize) -> Option<usize> {
    let mut length = Length::new(request);
    let mut came = 0;
    for piece in answer.chunks(step) {
        assert!(!length.is_whole());
        length.feed(piece);
        came += piece.len();
        if length.is_whole() {
            assert!(!length.wants_more());
            return Some(came);
        }
    }
    None
}

#[test]
fn an_answer_is_whole_at_its_last_byte() {
    let ok = "HTTP/1.1 200 OK\r\n";
    let answers = [
        (GET, format!("{ok}content-length: 5\r\n\r\nhello")),
        (
            GET,
            format!("{ok}Server: x\r\nCONTENT-LENGTH:  5 \r\ndate: now\r\n\r\nhello"),
        ),
        (GET, format!("{ok}content-length: 0\r\n\r\n")),
        (
            GET,
            format!("{ok}content-length: 3\r\ncontent-length: 3\r\n\r\nabc"),
        ),
        (
            GET,
            format!("{ok}content-length: 9\r\n\r\n0\r\n\r\n0\r\n\r"),
        ),
        (
            GET,
            "HTTP/1.0 404 Not Found\ncontent-length: 2\n\nno".into(),
        ),
        (
            GET,
            format!(
                "{ok}transfer-encoding: chunked\r\n\r\n5\r\nhello\r\n00A;x=1\r\n0123\r\n\r\n89\r\n0\r\n\r\n"
            ),
        ),
        (
            GET,
            format!("{ok}Transfer-Encoding: Chunked\r\n\r\n0\r\nx-sum: 1\r\nx-more: 2\r\n\r\n"),
        ),
        // No body, whatever the head says.
        (HEAD, format!("{ok}content-length: 5\r\n\r\n")),
        (HEAD, format!("{ok}\r\n")),
        (GET, "HTTP/1.1 204 No Content\r\n\r\n".into()),
        (
            GET,
            "HTTP/1.1 304 Not Modified\r\ncontent-length: 77\r\n\r\n".into(),
        ),
        // First only a sign of life, then the answer.
        (
            GET,
            format!(
                "HTTP/1.1 103 Early Hints\r\nlink: </a>\r\ncontent-length: 1\r\n\r\n{ok}content-length: 2\r\n\r\nab"
            ),
        ),
        (
            GET,
            format!(
                "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 100 Continue\r\n\r\n{ok}content-length: 1\r\n\r\na"
            ),
        ),
    ];
    for (request, answer) in &answers {
        let answer = answer.as_bytes();
        for step in 1..=answer.len() {
            assert_eq!(
                whole_after(request, answer, step),
                Some(answer.len()),
                "{:?} in pieces of {step}",
                answer.escape_ascii().to_string()
            );
        }
        // Without its last byte it wants more, or the end was cut.
        let mut length = Length::new(request);
        length.feed(&answer[..answer.len() - 1]);
        assert!(length.wants_more());
        // What comes behind it changes nothing.
        let mut length = Length::new(request);
        length.feed(&[answer, b"HTTP/1.1 500 no\r\n\r\n"].concat());
        assert!(length.is_whole());
    }
}

#[test]
fn who_does_not_say_how_long_it_is_is_never_whole() {
    let ok = "HTTP/1.1 200 OK\r\n";
    let long = "x".repeat(20_000);
    let answers = [
        format!("{ok}\r\nup to the end"),
        format!("{ok}content-length: 3\r\ncontent-length: 4\r\n\r\nabcd"),
        format!("{ok}content-length: 3, 3\r\n\r\nabc"),
        format!("{ok}content-length: +3\r\n\r\nabc"),
        format!("{ok}content-length: -3\r\n\r\nabc"),
        format!("{ok}content-length:\r\n\r\nabc"),
        format!("{ok}content-length: 99999999999999999999999\r\n\r\nabc"),
        format!("{ok}content-length: 3\r\ntransfer-encoding: chunked\r\n\r\n0\r\n\r\n"),
        format!("{ok}transfer-encoding: gzip, chunked\r\n\r\n0\r\n\r\n"),
        format!("{ok}transfer-encoding: chunked\r\ntransfer-encoding: chunked\r\n\r\n0\r\n\r\n"),
        format!("{ok}transfer-encoding: chunked\r\n\r\nzz\r\nabc\r\n0\r\n\r\n"),
        format!("{ok}transfer-encoding: chunked\r\n\r\n3\r\nabcX\r\n0\r\n\r\n"),
        format!("{ok}transfer-encoding: chunked\r\n\r\n\r\n0\r\n\r\n"),
        format!("{ok}no colon here\r\ncontent-length: 0\r\n\r\n"),
        format!("{ok}x: {long}\r\ncontent-length: 0\r\n\r\n"),
        format!("{long}{ok}content-length: 0\r\n\r\n"),
        "\0HTTP? no\r\r\n\nHTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n".into(),
        "HTTP/2 200\r\ncontent-length: 0\r\n\r\n".into(),
        "HTTP/1.1\r\ncontent-length: 0\r\n\r\n".into(),
        "\r\n\r\n\r\n".into(),
    ];
    for answer in &answers {
        for step in [1, 2, 3, 7, 100, 17_000, 50_000] {
            let shown: String = answer.chars().take(100).collect();
            assert_eq!(whole_after(GET, answer.as_bytes(), step), None, "{shown:?}");
        }
        let mut length = Length::new(GET);
        length.feed(answer.as_bytes());
        assert!(
            !length.wants_more(),
            "nobody can say whether more must come: {:.100}",
            answer
        );
    }
}

#[test]
fn nonsense_does_no_harm() {
    let pieces: [&[u8]; 14] = [
        b"HTTP/1.1 200 OK\r\n",
        b"HTTP/1.1 100 x\r\n",
        b"content-length: 7\r\n",
        b"content-length: 18446744073709551615\r\n",
        b"transfer-encoding: chunked\r\n",
        b"\r\n",
        b"\n",
        b"\r",
        b"ffffffffffffffff\r\n",
        b"0\r\n",
        b"7\r\n",
        b"0123456",
        b"\0\xff:",
        b"x: y\r\n",
    ];
    let mut dice = 1u64;
    let mut throw = |n: usize| {
        dice ^= dice << 13;
        dice ^= dice >> 7;
        dice ^= dice << 17;
        (dice % n as u64) as usize
    };
    for _ in 0..20_000 {
        let answer: Vec<u8> = (0..throw(12))
            .flat_map(|_| pieces[throw(pieces.len())])
            .copied()
            .collect();
        // However it is cut, the answer is whole after the same byte.
        let whole = whole_after(GET, &answer, 1);
        let step = 1 + throw(9);
        let other = whole_after(GET, &answer, step);
        assert_eq!(
            other,
            whole
                .map(|n| n.div_ceil(step) * step)
                .map(|n| n.min(answer.len())),
            "{}",
            answer.escape_ascii()
        );
    }
}
