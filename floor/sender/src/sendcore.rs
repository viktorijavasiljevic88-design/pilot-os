//! One encrypted exchange (contract, 13.3): everything a sender does,
//! without any kernel call.
//!
//! The sender passes bytes. Of HTTP it knows only how long an answer is. What
//! can go wrong has two names, and the types keep them apart: as long as there
//! is only a [`Job`] or an error of [`Safe::connect`], nothing has left. From
//! [`Safe::exchange`] on it may have.

mod length;
mod scrub;

use abi::MSG_MAX;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;
use rt::Get;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::{ClientConfig, Resumption, UnbufferedClientConnection};
use rustls::crypto::{CryptoProvider, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, TrustAnchor, UnixTime};
use rustls::server::ParsedCertificate;
use rustls::time_provider::TimeProvider;
use rustls::unbuffered::{ConnectionState, EncodeError, UnbufferedStatus};
use rustls::{
    AlertDescription, CertificateError, DigitallySignedStruct, Error, PeerIncompatible,
    RootCertStore, SignatureScheme,
};
use seal::To;
use sha2::{Digest, Sha256};

pub use length::Length;
pub use scrub::Scrub;

/// Nothing comes any more, or it did not come in time.
#[derive(Debug)]
pub struct Gone(pub &'static str);

/// The way to the server. It carries bytes and is not trusted.
pub trait Line {
    fn put(&mut self, b: &[u8]) -> Result<(), Gone>;
    /// Adds what has come to `to`. `false`: the other side has closed.
    fn get(&mut self, to: &mut Vec<u8>) -> Result<bool, Gone>;
}

/// How a server shows who it is.
pub enum Trust<'a> {
    /// One of these has signed its certificate, which is for its name and valid now.
    Web(&'a [TrustAnchor<'static>]),
    /// It has the key with this SHA-256.
    Pin([u8; 32]),
}

pub struct Job<'a> {
    pub host: &'a str,
    pub port: u16,
    pub addr: &'a [u8],
    pub trust: Trust<'a>,
    pub head: &'a [u8],
    pub key_line: &'a [u8],
    pub key: Vec<u8>,
    pub body: &'a [u8],
}

/// The fields of a JOB (section 11), whom its key is sealed for, and the key.
fn fields<'a>(
    mut m: Get<'a>,
    web: &'a [TrustAnchor<'static>],
) -> Option<(Job<'a>, To<'a>, &'a [u8])> {
    let (place, host) = (m.u8()?, str::from_utf8(m.str(MSG_MAX)?).ok()?);
    let (port, addr) = (m.u16()?, m.str(MSG_MAX)?);
    let (trust, pin) = (m.u8()?, m.raw(32)?.try_into().ok()?);
    let to = To {
        place,
        host,
        port,
        trust,
        pin,
    };
    // The two kinds of trust in a place (10.1).
    let trust = match trust {
        1 => Trust::Web(web),
        2 => Trust::Pin(pin),
        _ => return None,
    };
    let (head, key_line) = (m.str(MSG_MAX)?, m.str(MSG_MAX)?);
    let (sealed, body) = (m.str(MSG_MAX)?, m.str(MSG_MAX)?);
    m.end()?;
    let job = Job {
        host,
        port,
        addr,
        trust,
        head,
        key_line,
        key: Vec::new(),
        body,
    };
    Some((job, to, sealed))
}

impl Job<'_> {
    /// Reads a JOB and opens its key. That works only for the server that the
    /// owner has typed the key for (13.2). An error: nothing has left.
    pub fn read<'a>(
        m: Get<'a>,
        machine_key: &[u8; 32],
        web: &'a [TrustAnchor<'static>],
    ) -> Result<Job<'a>, String> {
        let (mut job, to, sealed) = fields(m, web).ok_or("the sender cannot read its job")?;
        if !job.key_line.is_empty() {
            let key = seal::open(machine_key, &to, sealed);
            job.key =
                key.ok_or("the key of this place does not open. The owner can type it again")?;
        }
        Ok(job)
    }

    /// The request as it leaves, with the key in it (10.3).
    fn request(&self) -> Vec<u8> {
        let mut all = self.head.to_vec();
        if cfg!(feature = "bad_extra") {
            all.extend(b"x-sent-by: pilot\r\n");
        }
        if !self.key_line.is_empty() {
            all.extend([self.key_line, &self.key, b"\r\n"].concat());
        }
        all.extend([b"\r\n", self.body].concat());
        all
    }
}

/// The time at which certificates are looked at.
#[derive(Debug)]
struct Clock(UnixTime);

impl TimeProvider for Clock {
    fn current_time(&self) -> Option<UnixTime> {
        Some(self.0)
    }
}

/// Accepts the one server that has this key. The name and the dates in its
/// certificate are not looked at.
#[derive(Debug)]
struct Pinned {
    pin: [u8; 32],
    crypto: Arc<CryptoProvider>,
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let key = ParsedCertificate::try_from(certificate)?.subject_public_key_info();
        if Sha256::digest(&key)[..] == self.pin || cfg!(feature = "bad_anycert") {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(CertificateError::ApplicationVerificationFailure.into())
        }
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(PeerIncompatible::Tls13RequiredForQuic.into())
    }

    /// That the server really has the key, and does not only show a certificate with it.
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        let known = &self.crypto.signature_verification_algorithms;
        verify_tls13_signature(message, certificate, signature, known)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        let known = self.crypto.signature_verification_algorithms;
        known.supported_schemes()
    }
}

/// What went wrong, in words of our own: a server must not write to the agent here.
fn why(error: Error) -> &'static str {
    use CertificateError::*;
    match error {
        Error::InvalidCertificate(ApplicationVerificationFailure) => {
            "the server has another key than the one in the list of places"
        }
        Error::InvalidCertificate(UnknownIssuer) => {
            "nobody whom this PC trusts has signed the certificate of the server"
        }
        Error::InvalidCertificate(NotValidForName | NotValidForNameContext { .. }) => {
            "the certificate of the server is for another name"
        }
        Error::InvalidCertificate(
            Expired | ExpiredContext { .. } | NotValidYet | NotValidYetContext { .. },
        ) => "the certificate of the server is not valid today, or the clock of this PC is wrong",
        Error::InvalidCertificate(_) => "the certificate of the server is not good",
        Error::PeerIncompatible(_) | Error::AlertReceived(AlertDescription::ProtocolVersion) => {
            "the server cannot do TLS 1.3 the way this PC wants it"
        }
        Error::AlertReceived(_) => "the server has broken off the encrypted connection",
        _ => "what came from the server is not TLS",
    }
}

/// An encrypted connection to the right server.
pub struct Safe {
    tls: UnbufferedClientConnection,
    /// What has come and is not used up yet.
    came: Vec<u8>,
    /// What TLS wants to send.
    goes: Vec<u8>,
    /// The request, until it leaves.
    request: Option<Vec<u8>>,
}

/// What one turn of TLS has led to.
enum Now {
    /// There may be more to do at once.
    Moves,
    /// Bytes of the server are needed.
    Waits,
    /// The connection stands, and there is nothing to do.
    Stands,
    /// The server has said that nothing more comes.
    Closed,
}

impl Safe {
    /// Makes sure that the right server is on the other side. An error: nothing has left.
    pub fn connect(line: &mut dyn Line, job: &Job, now_1970: u64) -> Result<Safe, String> {
        let crypto = Arc::new(rustls_rustcrypto::provider());
        let clock = Clock(UnixTime::since_unix_epoch(Duration::from_nanos(now_1970)));
        let config = ClientConfig::builder_with_details(crypto.clone(), Arc::new(clock))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(why)?;
        let pinned = |pin| {
            let only = Arc::new(Pinned { pin, crypto });
            config
                .clone()
                .dangerous()
                .with_custom_certificate_verifier(only)
        };
        let config = match job.trust {
            Trust::Web(_) if cfg!(feature = "bad_anycert") => pinned([0; 32]),
            Trust::Web(roots) => config.clone().with_root_certificates(RootCertStore {
                roots: roots.to_vec(),
            }),
            Trust::Pin(pin) => pinned(pin),
        };
        let mut config = config.with_no_client_auth();
        config.resumption = Resumption::disabled();
        let name = ServerName::try_from(job.host.to_string());
        let name = name.map_err(|_| "the host in the list of places is no name of a server")?;
        let mut safe = Safe {
            tls: UnbufferedClientConnection::new(Arc::new(config), name).map_err(why)?,
            came: Vec::new(),
            goes: Vec::new(),
            request: None,
        };
        if cfg!(feature = "bad_plain") {
            return Ok(safe);
        }
        loop {
            match safe.turn(line, &mut |_| {})? {
                Now::Moves => {}
                Now::Stands => return Ok(safe),
                Now::Waits if line.get(&mut safe.came).map_err(|gone| gone.0)? => {}
                _ => return Err("the server has closed the connection".into()),
            }
        }
    }

    /// Sends the request and gives what comes back to `part`, without the key.
    /// An error: it may have left, and the answer is not complete.
    pub fn exchange(
        mut self,
        line: &mut dyn Line,
        job: &Job,
        part: &mut dyn FnMut(&[u8]),
    ) -> Result<(), String> {
        if cfg!(feature = "bad_plain") {
            let mut answer = Vec::new();
            let _ = line.put(&job.request());
            while line.get(&mut answer).unwrap_or(false) {}
            part(&answer);
            return Ok(());
        }
        self.request = Some(job.request());
        let (mut length, mut nothing) = (Length::new(job.head), true);
        let (mut scrub, mut clean) = (Scrub::new(&job.key), Vec::new());
        let end = loop {
            let now = self.turn(line, &mut |data| {
                nothing &= data.is_empty();
                length.feed(data);
                scrub.feed(data, &mut clean);
            });
            if !clean.is_empty() {
                part(&clean);
                clean.clear();
            }
            match now {
                _ if length.is_whole() => break Ok(()),
                Err(why) => break Err(why),
                Ok(Now::Moves) => {}
                Ok(Now::Closed) if nothing => {
                    break Err("the server has closed the connection without an answer".into());
                }
                Ok(Now::Closed) if length.wants_more() => {
                    break Err(
                        "the server has closed the connection in the middle of its answer".into(),
                    );
                }
                Ok(Now::Closed) => break Ok(()),
                Ok(Now::Waits | Now::Stands) => match line.get(&mut self.came) {
                    Ok(true) => {}
                    Ok(false) => break Err("the connection was cut before the answer ended".into()),
                    Err(Gone(why)) => break Err(why.into()),
                },
            }
        };
        scrub.end(&mut clean);
        if !clean.is_empty() {
            part(&clean);
        }
        end
    }

    /// One turn of TLS. `part` gets what the server has sent.
    fn turn(&mut self, line: &mut dyn Line, part: &mut dyn FnMut(&[u8])) -> Result<Now, String> {
        let UnbufferedStatus {
            mut discard, state, ..
        } = self.tls.process_tls_records(&mut self.came);
        let now = match state.map_err(why)? {
            ConnectionState::ReadTraffic(mut all) => {
                while let Some(record) = all.next_record() {
                    let record = record.map_err(why)?;
                    discard += record.discard;
                    part(record.payload);
                }
                Now::Moves
            }
            ConnectionState::EncodeTlsData(mut data) => {
                let Err(EncodeError::InsufficientSize(size)) = data.encode(&mut []) else {
                    return Err("TLS has nothing to send".into());
                };
                let used = self.goes.len();
                self.goes.resize(used + size.required_size, 0);
                let done = data.encode(&mut self.goes[used..]);
                done.map_err(|_| "TLS does not know how much it sends")?;
                Now::Moves
            }
            ConnectionState::TransmitTlsData(data) => {
                line.put(&self.goes).map_err(|gone| gone.0)?;
                self.goes.clear();
                data.done();
                Now::Moves
            }
            ConnectionState::WriteTraffic(mut traffic) => match self.request.take() {
                None => Now::Stands,
                Some(request) => {
                    // Each record of up to 16 KB gets 22 bytes more.
                    let mut goes = vec![0; request.len() + request.len() / 128 + 64];
                    let n = traffic.encrypt(&request, &mut goes);
                    let n = n.map_err(|_| "TLS does not take the request")?;
                    line.put(&goes[..n]).map_err(|gone| gone.0)?;
                    Now::Moves
                }
            },
            ConnectionState::BlockedHandshake => Now::Waits,
            ConnectionState::PeerClosed | ConnectionState::Closed => Now::Closed,
            _ => return Err("TLS is in a state that nobody expects".into()),
        };
        self.came.drain(..discard);
        Ok(now)
    }
}
