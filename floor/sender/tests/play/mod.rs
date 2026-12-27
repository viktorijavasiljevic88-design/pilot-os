//! A server in memory, on the other side of a [`Line`]. It speaks real TLS, and
//! it can do what a real one does only by accident: show a certificate that is
//! not its own, cut the line at any byte, or say nothing.
#![allow(dead_code)] // each test file uses other parts of it

use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivateSec1KeyDer, UnixTime};
use rustls::server::{ClientHello, ResolvesServerCert, UnbufferedServerConnection};
use rustls::sign::CertifiedKey;
use rustls::time_provider::TimeProvider;
use rustls::unbuffered::{ConnectionState, EncodeError};
use sender::sendcore::{Gone, Job, Line, Trust};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The time now, as the kernel gives it: ns since 1970.
pub fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    since.as_nanos() as u64
}

/// A certificate, and the private key that belongs to it.
pub struct Identity {
    pub certificate: Vec<u8>,
    pub key: Vec<u8>,
    /// SHA-256 of its public key.
    pub pin: [u8; 32],
}

/// The people of these tests.
pub struct People {
    /// Signs certificates. `web` has one from it, for web.test.
    pub authority: Identity,
    pub web: Identity,
    /// They have signed their own.
    pub bank: Identity,
    pub evil: Identity,
}

pub fn people() -> &'static People {
    static PEOPLE: OnceLock<People> = OnceLock::new();
    PEOPLE.get_or_init(|| {
        let name = format!("certificates-{}", std::process::id());
        let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        std::fs::create_dir_all(&folder).unwrap();
        let openssl = |line: &str| {
            let mut openssl = Command::new("openssl");
            let done = openssl.current_dir(&folder).args(line.split(' ')).output();
            let done = done.expect("these tests need the program openssl");
            let said = String::from_utf8_lossy(&done.stderr);
            assert!(done.status.success(), "openssl {line}\n{said}");
            done.stdout
        };
        let read = |file: String| std::fs::read(folder.join(file)).unwrap();
        let make = |name: &str, more: &str| {
            openssl(&format!(
                "genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -outform DER -out {name}.key"
            ));
            openssl(&format!(
                "req -x509 -new -key {name}.key -subj /CN={name}.test -days 3650 -outform DER -out {name}.crt{more}"
            ));
            let public = openssl(&format!("pkey -in {name}.key -pubout -outform DER"));
            Identity {
                certificate: read(format!("{name}.crt")),
                key: read(format!("{name}.key")),
                pin: Sha256::digest(public).into(),
            }
        };
        let people = People {
            authority: make("authority", ""),
            web: make(
                "web",
                " -CA authority.crt -CAkey authority.key -addext subjectAltName=DNS:web.test \
                 -addext basicConstraints=critical,CA:FALSE",
            ),
            bank: make("bank", ""),
            evil: make("evil", ""),
        };
        std::fs::remove_dir_all(folder).unwrap();
        people
    })
}

/// How a server ends the connection when it has answered.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum End {
    /// It says that this was all, and closes.
    Clean,
    /// It closes without a word, as when somebody cuts the line.
    Cut,
    /// It does nothing more.
    Silent,
}

/// What a server does.
pub struct Plan {
    /// The certificate that it shows, and the key that it has.
    pub shows: &'static Identity,
    pub has: &'static Identity,
    /// Its answer, each part a record of its own.
    pub answer: Vec<Vec<u8>>,
    pub end: End,
    /// So many bytes come at once.
    pub at_once: usize,
    /// The line dies when so many bytes have come from the server.
    pub dies: usize,
}

impl Plan {
    pub fn new(who: &'static Identity, answer: &[u8]) -> Plan {
        Plan {
            shows: who,
            has: who,
            answer: vec![answer.to_vec()],
            end: End::Clean,
            at_once: usize::MAX,
            dies: usize::MAX,
        }
    }
}

#[derive(Debug)]
struct Shows(Arc<CertifiedKey>);

impl ResolvesServerCert for Shows {
    fn resolve(&self, _: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        Some(self.0.clone())
    }
}

#[derive(Debug)]
struct Clock;

impl TimeProvider for Clock {
    fn current_time(&self) -> Option<UnixTime> {
        Some(UnixTime::since_unix_epoch(Duration::from_nanos(now())))
    }
}

pub struct Server {
    tls: UnbufferedServerConnection,
    plan: Plan,
    came: Vec<u8>,
    goes: Vec<u8>,
    answered: bool,
    /// How many bytes have gone to the client.
    pub went: usize,
    /// All that has come, as it came, and what was in it.
    pub wire: Vec<u8>,
    pub request: Vec<u8>,
}

impl Server {
    pub fn new(plan: Plan) -> Server {
        let crypto = rustls_rustcrypto::provider();
        let key = PrivateKeyDer::from(PrivateSec1KeyDer::from(plan.has.key.clone()));
        let key = crypto.key_provider.load_private_key(key).unwrap();
        let certificate = CertificateDer::from(plan.shows.certificate.clone());
        let shows = Shows(Arc::new(CertifiedKey::new(vec![certificate], key)));
        let config = ServerConfig::builder_with_details(Arc::new(crypto), Arc::new(Clock))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(shows));
        Server {
            tls: UnbufferedServerConnection::new(Arc::new(config)).unwrap(),
            plan,
            came: Vec::new(),
            goes: Vec::new(),
            answered: false,
            went: 0,
            wire: Vec::new(),
            request: Vec::new(),
        }
    }

    /// The whole head is there, and as many bytes of the body as it says.
    fn is_whole(&self) -> bool {
        let text = String::from_utf8_lossy(&self.request);
        let Some((head, body)) = text.split_once("\r\n\r\n") else {
            return false;
        };
        let length = head.split("\r\ncontent-length: ").nth(1);
        let length = length.map_or(0, |rest| {
            rest.split("\r\n").next().unwrap().parse().unwrap()
        });
        body.len() >= length
    }

    fn turn(&mut self) {
        loop {
            let whole = self.is_whole();
            let status = self.tls.process_tls_records(&mut self.came);
            let mut discard = status.discard;
            let mut more = true;
            match status.state {
                Ok(ConnectionState::ReadTraffic(mut all)) => {
                    while let Some(record) = all.next_record() {
                        let record = record.unwrap();
                        discard += record.discard;
                        self.request.extend_from_slice(record.payload);
                    }
                }
                Ok(ConnectionState::EncodeTlsData(mut data)) => {
                    let Err(EncodeError::InsufficientSize(size)) = data.encode(&mut []) else {
                        panic!("nothing to send");
                    };
                    let used = self.goes.len();
                    self.goes.resize(used + size.required_size, 0);
                    data.encode(&mut self.goes[used..]).unwrap();
                }
                Ok(ConnectionState::TransmitTlsData(data)) => data.done(),
                Ok(ConnectionState::WriteTraffic(mut traffic)) if whole && !self.answered => {
                    self.answered = true;
                    let mut to = vec![0; 100_000];
                    for part in self.plan.answer.iter().flat_map(|part| part.chunks(16_384)) {
                        let n = traffic.encrypt(part, &mut to).unwrap();
                        self.goes.extend_from_slice(&to[..n]);
                    }
                    if self.plan.end == End::Clean {
                        let n = traffic.queue_close_notify(&mut to).unwrap();
                        self.goes.extend_from_slice(&to[..n]);
                    }
                }
                _ => more = false,
            }
            self.came.drain(..discard);
            if !more {
                return;
            }
        }
    }
}

impl Line for Server {
    fn put(&mut self, b: &[u8]) -> Result<(), Gone> {
        if self.went >= self.plan.dies {
            return Err(Gone("the connection was cut"));
        }
        self.wire.extend_from_slice(b);
        self.came.extend_from_slice(b);
        self.turn();
        Ok(())
    }

    fn get(&mut self, to: &mut Vec<u8>) -> Result<bool, Gone> {
        let left = self.plan.dies - self.went;
        let n = self.goes.len().min(self.plan.at_once).min(left);
        if left == 0 || n == 0 && self.answered && self.plan.end != End::Silent {
            return Ok(false);
        }
        to.extend(self.goes.drain(..n));
        self.went += n;
        // If nothing comes and nobody closes, the time runs out.
        if n > 0 {
            Ok(true)
        } else {
            Err(Gone("nothing came in time"))
        }
    }
}

/// A job for a server with this name and trust: `line` and `body`, with `key` in it.
pub fn job<'a>(
    trust: Trust<'a>,
    host: &'a str,
    key: &str,
    line: &'a str,
    body: &'a str,
) -> Job<'a> {
    let head = format!(
        "{line} HTTP/1.1\r\nhost: {host}\r\nuser-agent: pilot\r\nconnection: close\r\ncontent-length: {}\r\n",
        body.len()
    );
    Job {
        host,
        port: 443,
        addr: b"",
        trust,
        head: head.leak().as_bytes(),
        key_line: if key.is_empty() {
            b""
        } else {
            b"authorization: Bearer "
        },
        key: key.into(),
        body: body.as_bytes(),
    }
}
