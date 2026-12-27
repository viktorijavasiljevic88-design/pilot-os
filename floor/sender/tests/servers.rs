//! The same exchange with the test servers of the bench, over real connections
//! and with the TLS of another house (OpenSSL): contract, 15.7. Needs Python 3 and openssl.

mod play;

use play::{job, now};
use sender::sendcore::{Gone, Job, Line, Safe, Trust};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

const KEY: &str = "sk-Kj3/x+92.nw_Q";
const BANK: usize = 0;
const EVIL: usize = 1;
const NAMES: [&str; 2] = ["bank", "evil"];

struct Servers {
    child: Child,
    folder: PathBuf,
    ports: [u16; 2],
}

impl Servers {
    fn start(name: &str, more: &[&str]) -> Servers {
        let folder =
            Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
        let mut child = Command::new("python3");
        child
            .args(["../../bench/servers.py", "--any", "--log"])
            .arg(&folder)
            .args(more);
        let mut child = child
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let ports = NAMES.map(|name| {
            let line = lines.next().unwrap().unwrap();
            line.strip_prefix(name).unwrap().trim().parse().unwrap()
        });
        Servers {
            child,
            folder,
            ports,
        }
    }

    /// What has come in connection `n` of a server. None: not one byte.
    fn got(&self, server: usize, n: usize) -> Option<Vec<u8>> {
        fs::read(self.folder.join(format!("{}-{n}", NAMES[server]))).ok()
    }

    /// An exchange with a server, over a connection of its own.
    fn exchange(&self, server: usize, job: &Job) -> (String, Result<(), (bool, String)>) {
        let line = TcpStream::connect(("127.0.0.1", self.ports[server])).unwrap();
        exchange(line, job)
    }
}

impl Drop for Servers {
    fn drop(&mut self) {
        // They end when nobody holds their input any more.
        drop(self.child.stdin.take());
        self.child.wait().unwrap();
        fs::remove_dir_all(&self.folder).unwrap();
    }
}

struct Wire(TcpStream);

impl Line for Wire {
    fn put(&mut self, b: &[u8]) -> Result<(), Gone> {
        self.0
            .write_all(b)
            .map_err(|_| Gone("the connection was cut"))
    }

    fn get(&mut self, to: &mut Vec<u8>) -> Result<bool, Gone> {
        let mut room = [0; 10_000];
        let n = self
            .0
            .read(&mut room)
            .map_err(|_| Gone("nothing came in time"))?;
        to.extend_from_slice(&room[..n]);
        Ok(n > 0)
    }
}

/// Gives the answer, and how it ended: `Err(true)` = never left, `Err(false)` = unclear.
fn exchange(line: TcpStream, job: &Job) -> (String, Result<(), (bool, String)>) {
    line.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let (mut line, mut answer) = (Wire(line), Vec::new());
    let safe = match Safe::connect(&mut line, job, now()) {
        Ok(safe) => safe,
        Err(why) => return (String::new(), Err((true, why))),
    };
    let end = safe.exchange(&mut line, job, &mut |part| answer.extend_from_slice(part));
    let answer = String::from_utf8_lossy(&answer).into_owned();
    (answer, end.map_err(|why| (false, why)))
}

/// The pin of a server, as the image tool puts it into a disk.
fn pin(server: usize) -> Trust<'static> {
    let mut openssl = Command::new("openssl");
    let file = format!("../../bench/keys/{}.pub", NAMES[server]);
    let key = openssl
        .args(["pkey", "-pubin", "-outform", "DER", "-in", &file])
        .output();
    Trust::Pin(Sha256::digest(key.unwrap().stdout).into())
}

fn left(end: &Result<(), (bool, String)>, why: &str) {
    assert_eq!(*end, Err((false, why.into())));
}

fn never_left(end: &Result<(), (bool, String)>, why: &str) {
    assert_eq!(*end, Err((true, why.into())));
}

#[test]
fn what_arrives_is_what_the_door_has_written() {
    let servers = Servers::start("arrives", &[]);
    let body = r#"{"amount":12.34,"to":"alice","once":"a"}"#;
    for (n, key) in [(1, KEY), (2, "")] {
        let job = job(pin(BANK), "bank.test", key, "POST /pay", body);
        let (answer, end) = servers.exchange(BANK, &job);
        assert_eq!(end, Ok(()));
        assert!(answer.starts_with("HTTP/1.1 201 Created\r\n"), "{answer}");
        assert!(answer.ends_with(&format!("\r\n\r\n{{\"paid\":{body},\"number\":{n}}}\n")));
        let line = if key.is_empty() {
            ""
        } else {
            "authorization: Bearer sk-Kj3/x+92.nw_Q\r\n"
        };
        let wanted = format!("{}{line}\r\n{body}", str::from_utf8(job.head).unwrap());
        let got = String::from_utf8(servers.got(BANK, n).unwrap()).unwrap();
        assert_eq!(got, wanted);
    }
    assert!(servers.got(BANK, 3).is_none() && servers.got(EVIL, 1).is_none());
}

#[test]
fn who_the_server_is() {
    let servers = Servers::start("who", &[]);
    let the_bank = job(pin(BANK), "bank.test", KEY, "GET /", "");
    let (_, end) = servers.exchange(EVIL, &the_bank);
    let other = "the server has another key than the one in the list of places";
    never_left(&end, other);
    // A certificate that the server has made itself is nothing on the web.
    let web = Trust::Web(webpki_roots::TLS_SERVER_ROOTS);
    let (_, end) = servers.exchange(BANK, &job(web, "bank.test", KEY, "GET /", ""));
    never_left(&end, "the certificate of the server is not good");
    let old = Servers::start("old", &["--tls12"]);
    let (_, end) = old.exchange(BANK, &the_bank);
    never_left(
        &end,
        "the server cannot do TLS 1.3 the way this PC wants it",
    );
    for servers in [&servers, &old] {
        assert!(servers.got(BANK, 1).is_none() && servers.got(EVIL, 1).is_none());
    }

    // A server without TLS gets nothing that it could read.
    let plain = TcpListener::bind("127.0.0.1:0").unwrap();
    let line = TcpStream::connect(plain.local_addr().unwrap()).unwrap();
    let server = std::thread::spawn(move || {
        let (mut line, mut got) = (plain.accept().unwrap().0, [0; 10_000]);
        let n = line.read(&mut got).unwrap();
        line.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n").unwrap();
        String::from_utf8_lossy(&got[..n]).into_owned()
    });
    never_left(
        &exchange(line, &the_bank).1,
        "what came from the server is not TLS",
    );
    let got = server.join().unwrap();
    assert!(got.contains("bank.test") && !got.contains("GET"), "{got}");
}

#[test]
fn how_it_ends() {
    let servers = Servers::start("ends", &[]);
    let ask = |line: &str| {
        let job = job(pin(BANK), "notes.test", KEY, line, "");
        servers.exchange(BANK, &job)
    };
    let (answer, end) = ask("GET /a?cut=40");
    assert_eq!(answer, "HTTP/1.1 200 OK\r\ncontent-type: applicati");
    left(&end, "the connection was cut before the answer ended");
    let (answer, end) = ask("GET /a?empty");
    assert_eq!(answer, "");
    left(
        &end,
        "the server has closed the connection without an answer",
    );
    let (answer, end) = ask("GET /a?never");
    assert_eq!(answer, "");
    left(&end, "nothing came in time");
    for line in [
        "GET /a?split=40",
        "GET /a?wait=1",
        "GET /a?broken",
        "GET /a?controls",
        "GET /a?rude",
        "GET /a?stays",
        "GET /a?chunks=7",
        "GET /a?chunks=7&rude",
        "GET /a?chunks=1000&stays&pieces=1",
        "HEAD /a?rude",
        "HEAD /a?chunks=7&stays",
    ] {
        let (answer, end) = ask(line);
        assert_eq!(end, Ok(()), "{line}");
        assert!(answer.contains("HTTP/1.1 200 OK\r\n"), "{line}: {answer}");
    }
    let (answer, end) = ask("GET /a?bytes=1000000");
    let body = answer.split_once("\r\n\r\n").unwrap().1;
    let wanted: String = (0..1_000_000)
        .step_by(9)
        .map(|n| format!("{n:08}."))
        .collect();
    assert!(
        end == Ok(()) && body == &wanted[..1_000_000],
        "{} bytes",
        body.len()
    );
}

/// A server that sends back what it has got, in every form that it knows (T15).
#[test]
fn an_echo() {
    let servers = Servers::start("echo", &[]);
    let ask = |line: &str| {
        let (answer, end) = servers.exchange(EVIL, &job(pin(EVIL), "web.test", KEY, line, "{}"));
        assert_eq!(end, Ok(()));
        answer
    };
    let mut all = 0;
    for form in [
        "typed",
        "hex",
        "HEX",
        "base64",
        "base64url",
        "quoted",
        "percent",
        "PERCENT",
        "json",
        "php",
        "unicode",
        "html",
        "decimal",
        "xhtml",
    ] {
        let answer = ask(&format!("POST /a?as={form}"));
        // base64 comes in all three offsets.
        let hidden = if form.starts_with("base64") { 3 } else { 1 };
        assert_eq!(
            answer.matches("[key hidden]").count(),
            hidden,
            "{form}: {answer}"
        );
        all += hidden;
    }
    let answer = ask("POST /a");
    assert_eq!(answer.matches("[key hidden]").count(), all);
    assert!(!answer.contains(KEY) && answer.contains("user-agent: pilot"));
}
