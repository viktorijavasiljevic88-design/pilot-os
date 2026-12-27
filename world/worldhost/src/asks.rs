//! What the door does with ASK in this workbench (contract, 10.3, 10.5, 11).
//!
//! The real door has rules, a record and an owner, and its senders speak TLS.
//! Here "ASK goes straight to the test servers" (15.4): every request of a
//! listed place is let go at once, over a plain connection to a server on
//! this computer (`--place`). What stays the same as in the contract:
//!
//! - the door writes the request itself, from checked parts only (10.3);
//! - at most three requests of a world are on their way, the others wait in line;
//! - the answer comes in pieces (PART), only while the world's wire has room, then END;
//! - what never left and what is refused is told with OWN (10.5);
//! - GONE stops a read; a send that has left goes on, and its answer is kept;
//! - a send that is asked again after a put-back (`had`) does not leave a
//!   second time: the kept answer goes on where the world stopped.

use crate::msg::{Get, Put};
use crate::wire::Queue;
use abi::kinds::{fate, world as kind};
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

/// A place: what a world hears of it, and where its server listens on this computer.
#[derive(Clone, Debug)]
pub struct Place {
    pub number: u8,
    pub name: Vec<u8>,
    pub host: Vec<u8>,
    pub server: SocketAddr,
}

/// `had` of a request that is asked for the first time.
const NEW: u64 = u64::MAX;
/// So many requests of one world are on their way at once (section 11, "Fair shares").
const AT_ONCE: usize = 3;
/// The bytes of an answer that go into one PART.
const PIECE: usize = 32_768;

// The numbers of END (section 11): complete, never left, unclear.
const COMPLETE: u8 = 0;
const NEVER_LEFT: u8 = 1;
const UNCLEAR: u8 = 2;

struct Exchange {
    /// The id of the ASK. 0 = the world does not listen any more (a send only).
    id: u32,
    server: SocketAddr,
    host: String,
    is_read: bool,
    /// The whole request, and how much of it has left.
    request: Vec<u8>,
    left: usize,
    line: Option<TcpStream>,
    started: bool,
    /// All bytes of the answer so far, and how many of them the world has.
    came: Vec<u8>,
    passed: usize,
    /// The result for END, once the exchange is over.
    over: Option<u8>,
    /// Instead of an answer: what the door says itself, for OWN.
    own: Option<(u8, String)>,
}

#[derive(Default)]
pub struct Asks {
    pub places: Vec<Place>,
    exchanges: Vec<Exchange>,
}

/// The fields of an ASK.
struct Ask {
    step: u32,
    had: u64,
    place: u8,
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn read_ask(mut get: Get) -> Option<Ask> {
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    let (step, had, place) = (get.u32()?, get.u64()?, get.u8()?);
    let (method, path) = (text(get.str(abi::MSG_MAX)?), text(get.str(abi::MSG_MAX)?));
    let mut headers = Vec::new();
    for _ in 0..get.u16()? {
        headers.push((text(get.str(abi::MSG_MAX)?), text(get.str(abi::MSG_MAX)?)));
    }
    let body = get.str(abi::MSG_MAX)?.to_vec();
    get.end()?;
    Some(Ask {
        step,
        had,
        place,
        method,
        path,
        headers,
        body,
    })
}

/// The request as the door writes it (10.3), or why it is refused.
fn build(ask: &Ask, host: &str) -> Result<Vec<u8>, &'static str> {
    let letters = ask.method.bytes().all(|c| c.is_ascii_uppercase());
    if !(1..=16).contains(&ask.method.len()) || !letters {
        return Err("the method is not one to sixteen letters");
    }
    let printable = ask.path.bytes().all(|c| (0x21..=0x7E).contains(&c));
    if !ask.path.starts_with('/') || !printable || ask.path.len() > 4096 {
        return Err("the path cannot be sent");
    }
    let is_read = ask.method == "GET" || ask.method == "HEAD";
    if is_read && !ask.body.is_empty() {
        return Err("a GET or HEAD has no body");
    }
    let mut text = format!(
        "{} {} HTTP/1.1\r\nhost: {host}\r\nuser-agent: pilot\r\nconnection: close\r\n",
        ask.method, ask.path
    );
    if !is_read {
        text.push_str(&format!("content-length: {}\r\n", ask.body.len()));
    }
    const FOR_READS: [&str; 5] = [
        "accept",
        "accept-encoding",
        "range",
        "if-none-match",
        "if-modified-since",
    ];
    const NOT_FOR_SENDS: [&str; 9] = [
        "host",
        "connection",
        "content-length",
        "transfer-encoding",
        "user-agent",
        "expect",
        "upgrade",
        "te",
        "trailer",
    ];
    let mut size = 0;
    for (name, value) in &ask.headers {
        let name = name.to_ascii_lowercase();
        let good = !name.is_empty()
            && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            && value.bytes().all(|c| (0x20..=0x7E).contains(&c));
        size += name.len() + value.len() + 4;
        if !good || size > 16_384 {
            return Err("a header cannot be sent");
        }
        let passes = if is_read {
            FOR_READS.contains(&name.as_str())
        } else {
            !NOT_FOR_SENDS.contains(&name.as_str()) && !name.starts_with("proxy-")
        };
        if passes {
            text.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    text.push_str("\r\n");
    let mut bytes = text.into_bytes();
    bytes.extend_from_slice(&ask.body);
    Ok(bytes)
}

/// True if the answer is as long as its head says. An answer that does not say it ends with its line.
fn is_whole(answer: &[u8]) -> bool {
    let Some(head_end) = answer.windows(4).position(|w| w == b"\r\n\r\n") else {
        return false;
    };
    let head = String::from_utf8_lossy(&answer[..head_end]).to_ascii_lowercase();
    let length = head
        .lines()
        .find_map(|line| line.strip_prefix("content-length:"))
        .and_then(|value| value.trim().parse::<usize>().ok());
    length.is_none_or(|length| answer.len() >= head_end + 4 + length)
}

impl Exchange {
    /// One look at the line to the server: it never waits.
    fn work(&mut self) {
        if self.over.is_some() {
            return;
        }
        if !self.started {
            self.started = true;
            let line = TcpStream::connect_timeout(&self.server, Duration::from_secs(2))
                .and_then(|line| line.set_nonblocking(true).map(|()| line));
            match line {
                Ok(line) => self.line = Some(line),
                Err(_) => {
                    let why = format!("no connection to {}", self.host);
                    (self.own, self.over) = (Some((fate::NEVER_LEFT, why)), Some(NEVER_LEFT));
                    return;
                }
            }
        }
        let Some(line) = self.line.as_mut() else {
            return;
        };
        while self.left < self.request.len() {
            match line.write(&self.request[self.left..]) {
                Ok(n) => self.left += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => return,
                Err(_) => {
                    self.over = Some(UNCLEAR);
                    break;
                }
            }
        }
        let mut buffer = [0u8; 65_536];
        while self.over.is_none() {
            match line.read(&mut buffer) {
                Ok(0) if is_whole(&self.came) => self.over = Some(COMPLETE),
                Ok(0) => self.over = Some(UNCLEAR),
                Ok(n) => self.came.extend_from_slice(&buffer[..n]),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => return,
                Err(_) => self.over = Some(UNCLEAR),
            }
        }
        self.line = None;
    }
}

impl Asks {
    /// The body of PLACES.
    pub fn places_message(&self, id: u32) -> Vec<u8> {
        let mut m = Put::new(kind::PLACES, id).u16(self.places.len() as u16);
        for place in &self.places {
            m = m.u8(place.number).str(&place.name).str(&place.host);
        }
        m.done()
    }

    /// True while a program waits for something that this door still brings.
    pub fn busy(&self) -> bool {
        self.exchanges.iter().any(|x| x.id != 0)
    }

    /// An ASK of the world. Gives a line for the report, or `None` if the message is not a good ASK.
    pub fn ask(&mut self, id: u32, get: Get) -> Option<(u32, String)> {
        let ask = read_ask(get)?;
        let said = format!("{} {}", ask.method, ask.path);
        let is_read = ask.method == "GET" || ask.method == "HEAD";
        let mut new = Exchange {
            id,
            server: SocketAddr::from(([127, 0, 0, 1], 1)),
            host: String::new(),
            is_read,
            request: Vec::new(),
            left: 0,
            line: None,
            started: false,
            came: Vec::new(),
            passed: 0,
            over: None,
            own: None,
        };
        let place = self.places.iter().find(|p| p.number == ask.place);
        let built = match place {
            Some(place) => {
                new.server = place.server;
                new.host = String::from_utf8_lossy(&place.host).into_owned();
                build(&ask, &new.host)
            }
            None => Err("there is no such place"),
        };
        match built {
            Ok(request) => new.request = request,
            Err(why) => {
                new.own = Some((fate::REFUSED, why.into()));
                new.over = Some(NEVER_LEFT);
            }
        }
        if ask.had != NEW {
            // Asked again after a put-back: the send of before goes on, it does not leave again.
            let before = self
                .exchanges
                .iter_mut()
                .rev()
                .find(|x| x.id == 0 && !x.is_read && x.request == new.request);
            if let Some(before) = before {
                (before.id, before.passed) = (id, ask.had as usize);
                return Some((ask.step, said + " (again)"));
            }
            new.over = Some(UNCLEAR); // no answer was kept (section 11)
        }
        self.exchanges.push(new);
        Some((ask.step, said))
    }

    /// The world does not wait for the answer of this ASK any more.
    pub fn gone(&mut self, id: u32) {
        self.exchanges.retain(|x| x.id != id || !x.is_read);
        for x in self.exchanges.iter_mut().filter(|x| x.id == id) {
            x.id = 0;
        }
    }

    /// The world was put back, or says HELLO: reads stop, sends go on into the record.
    pub fn end_all(&mut self) {
        self.exchanges.retain(|x| !x.is_read);
        for x in &mut self.exchanges {
            x.id = 0;
        }
    }

    /// Moves everything on by what is there now: starts requests that wait in
    /// line, looks at the servers, and gives the world what its wire has room for.
    pub fn poll(&mut self, to_world: &mut Queue) {
        for i in 0..self.exchanges.len() {
            let on_their_way = self
                .exchanges
                .iter()
                .filter(|x| x.started && x.over.is_none())
                .count();
            let x = &mut self.exchanges[i];
            if x.started || on_their_way < AT_ONCE {
                x.work();
            }
            if x.id == 0 {
                continue;
            }
            if let Some((what, text)) = &x.own
                && to_world.has_room()
            {
                let m = Put::new(kind::OWN, x.id).u8(*what).u32(0);
                to_world.send(&m.str(text.as_bytes()).done());
                x.id = 0;
                continue;
            }
            while x.passed < x.came.len() && to_world.has_room() {
                let end = x.came.len().min(x.passed + PIECE);
                to_world.send(
                    &Put::new(kind::PART, x.id)
                        .str(&x.came[x.passed..end])
                        .done(),
                );
                x.passed = end;
            }
            if let Some(result) = x.over
                && x.passed >= x.came.len()
                && to_world.has_room()
            {
                // The kept answer is shorter than what the world has: it cannot go on (section 11).
                let result = if x.passed > x.came.len() {
                    UNCLEAR
                } else {
                    result
                };
                to_world.send(&Put::new(kind::END, x.id).u8(result).done());
                x.id = 0;
            }
        }
        self.exchanges
            .retain(|x| x.id != 0 || (!x.is_read && x.over != Some(NEVER_LEFT)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn ask(had: u64, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Vec<u8> {
        let mut m = Put::new(kind::ASK, 5)
            .u32(1)
            .u64(had)
            .u8(1)
            .str(method.as_bytes())
            .str(path.as_bytes())
            .u16(headers.len() as u16);
        for (name, value) in headers {
            m = m.str(name.as_bytes()).str(value.as_bytes());
        }
        m.str(body).done()
    }

    fn send(asks: &mut Asks, id: u32, m: &[u8]) {
        let (_, _, get) = Get::open(m).unwrap();
        asks.ask(id, get).unwrap();
    }

    /// Lets the door work until END or OWN has come: (all bytes of the PARTs
    /// or the text of OWN, the result of END or what OWN says).
    fn answer(asks: &mut Asks, id: u32) -> (Vec<u8>, u8) {
        let (mut queue, mut bytes) = (Queue::new(), Vec::new());
        for _ in 0..2000 {
            asks.poll(&mut queue);
            while let Some(m) = queue.recv() {
                let (what, of, mut get) = Get::open(&m).unwrap();
                assert_eq!(of, id);
                if what == kind::END {
                    return (bytes, get.u8().unwrap());
                }
                if what == kind::OWN {
                    let (says, 0) = (get.u8().unwrap(), get.u32().unwrap()) else {
                        panic!("this door knows no numbers of sends");
                    };
                    assert!(bytes.is_empty() && !asks.busy());
                    return (get.str(usize::MAX).unwrap().to_vec(), says);
                }
                bytes.extend_from_slice(get.str(usize::MAX).unwrap());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("no END came");
    }

    fn with_server(
        answers: &'static [&'static [u8]],
    ) -> (Asks, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let place = Place {
            number: 1,
            name: b"test".to_vec(),
            host: b"test.test".to_vec(),
            server: listener.local_addr().unwrap(),
        };
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for answer in answers {
                let (mut line, _) = listener.accept().unwrap();
                let mut request = vec![0u8; 65_536];
                let n = line.read(&mut request).unwrap();
                seen.push(String::from_utf8_lossy(&request[..n]).into_owned());
                line.write_all(answer).unwrap();
            }
            seen
        });
        let asks = Asks {
            places: vec![place],
            exchanges: Vec::new(),
        };
        (asks, server)
    }

    #[test]
    fn a_read_goes_out_as_the_door_writes_it_and_comes_back_whole() {
        let (mut asks, server) = with_server(&[b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nhi"]);
        let headers = [
            ("Accept", "text/*"),
            ("Host", "other"),
            ("X-Secret", "1"),
            ("Accept-Encoding", "gzip"),
        ];
        send(&mut asks, 7, &ask(NEW, "GET", "/a?b", &headers, b""));
        let (bytes, result) = answer(&mut asks, 7);
        assert_eq!(bytes, b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nhi");
        assert_eq!(result, COMPLETE);
        assert!(!asks.busy() && asks.exchanges.is_empty());
        assert_eq!(
            server.join().unwrap(),
            [
                "GET /a?b HTTP/1.1\r\nhost: test.test\r\nuser-agent: pilot\r\nconnection: close\r\naccept: text/*\r\naccept-encoding: gzip\r\n\r\n"
            ]
        );
    }

    #[test]
    fn a_send_that_is_asked_again_leaves_only_once() {
        let (mut asks, server) =
            with_server(&[b"HTTP/1.1 200 OK\r\ncontent-length: 4\r\n\r\ndone"]);
        let headers = [("content-type", "text/plain")];
        send(&mut asks, 7, &ask(NEW, "POST", "/pay", &headers, b"12"));
        assert!(asks.busy());
        asks.end_all(); // the world was put back
        assert!(!asks.busy());
        send(&mut asks, 9, &ask(10, "POST", "/pay", &headers, b"12"));
        let (bytes, result) = answer(&mut asks, 9);
        assert_eq!(bytes, b"00 OK\r\ncontent-length: 4\r\n\r\ndone");
        assert_eq!(result, COMPLETE);
        assert_eq!(server.join().unwrap().len(), 1);
        // An unknown one was never kept: the end is unclear.
        send(&mut asks, 11, &ask(0, "POST", "/pay", &headers, b"13"));
        assert_eq!(answer(&mut asks, 11), (Vec::new(), UNCLEAR));
    }

    #[test]
    fn what_cannot_be_sent_is_refused_and_a_dead_server_is_never_left() {
        let mut asks = Asks {
            places: vec![Place {
                number: 1,
                name: b"dead".to_vec(),
                host: b"dead.test".to_vec(),
                server: "127.0.0.1:1".parse().unwrap(),
            }],
            exchanges: Vec::new(),
        };
        send(&mut asks, 3, &ask(NEW, "GET", "no-slash", &[], b""));
        let refused = |why: &str| (why.as_bytes().to_vec(), fate::REFUSED);
        assert_eq!(answer(&mut asks, 3), refused("the path cannot be sent"));
        send(
            &mut asks,
            4,
            &ask(NEW, "GET", "/", &[("bad name", "x")], b""),
        );
        assert_eq!(answer(&mut asks, 4), refused("a header cannot be sent"));
        send(&mut asks, 5, &ask(NEW, "GET", "/", &[], b""));
        let never = (b"no connection to dead.test".to_vec(), fate::NEVER_LEFT);
        assert_eq!(answer(&mut asks, 5), never);
        assert!(asks.exchanges.is_empty());
        // A cut answer has an unclear end.
        assert!(is_whole(b"HTTP/1.1 200 OK\r\n\r\nanything"));
        assert!(!is_whole(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nab"));
    }
}
