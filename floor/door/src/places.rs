//! A place, and a request to it (contract, 10.1 and 10.3).
//!
//! The door writes every request itself. From a world or an agent it takes
//! only parts, and looks at every byte of them. What comes out is the whole
//! request, with the word `[key]` where the key goes. That is what the rules
//! compare, what the record holds and what the owner reads on a card. The
//! sender puts the key in and changes nothing else.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use checks::{Mode, Rules};
use histfmt::Get;

/// The most bytes of a whole request, and of all its headers together.
pub const REQUEST_MOST: usize = 60_000;
const HEADERS_MOST: usize = 16_384;
const PATH_MOST: usize = 4_096;
/// The word that stands for the key.
const KEY: &[u8] = b"[key]";

/// One field of a form.
struct Field {
    name: String,
    /// 1 amount, 2 text, 3 choice, 4 once.
    kind: u8,
    most: u32,
    choices: String,
}

pub struct Place {
    /// The body of its RULE record, for the screen and the port.
    pub body: Vec<u8>,
    pub number: u8,
    pub rules: Rules,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub addr: String,
    pub trust: u8,
    pub pin: [u8; 32],
    /// The header that carries the key, in lower case. Empty: this place wants no key.
    pub key_header: String,
    key_prefix: String,
    /// Not empty: this place takes only its form, always as `POST path`.
    form: String,
    fields: Vec<Field>,
    /// Endings of paths whose POST only reads.
    reads: Vec<String>,
    /// The key, as the screen has sealed it (13.2). None: the owner has typed none yet.
    pub sealed: Option<Vec<u8>>,
}

/// A request that the door has written.
pub struct Request {
    pub bytes: Vec<u8>,
    /// It only reads (10.1). Everything else is a send.
    pub is_read: bool,
    /// The place has no form, or its fields fit exactly.
    pub form_ok: bool,
    /// In cents.
    pub amount: u64,
    pub once: String,
}

fn text(bytes: &[u8]) -> Option<String> {
    core::str::from_utf8(bytes).ok().map(String::from)
}

impl Place {
    /// Whether its form has an amount. Without one its total stays 0 and says nothing.
    pub fn has_amount(&self) -> bool {
        self.fields.iter().any(|field| field.kind == 1)
    }

    /// None: this is not the body of a RULE record.
    pub fn read(body: &[u8]) -> Option<Place> {
        let mut get = Get(body);
        let modes = [Mode::Closed, Mode::Hold, Mode::Free];
        let mode = |mode: u8| modes.get(mode as usize).copied();
        let (number, on) = (get.u8().filter(|n| (1..64).contains(n))?, get.u8()? == 1);
        let (name, host, port) = (text(get.str()?)?, text(get.str()?)?, get.u16()?);
        let (addr, trust, pin) = (text(get.str()?)?, get.u8()?, get.raw(32)?.try_into().ok()?);
        let (read, send) = (mode(get.u8()?)?, mode(get.u8()?)?);
        let (only_after, day_limit) = (get.u64()?, get.u64()?);
        let key_header = text(get.str()?)?.to_ascii_lowercase();
        let (key_prefix, form) = (text(get.str()?)?, text(get.str()?)?);
        let count = get.u16()?;
        let field = |_| {
            let (name, kind) = (text(get.str()?)?, get.u8()?);
            let (most, choices) = (get.u32()?, text(get.str()?)?);
            Some(Field {
                name,
                kind,
                most,
                choices,
            })
        };
        let fields = (0..count).map(field).collect::<Option<_>>()?;
        let count = get.u16()?;
        let reads = (0..count).map(|_| text(get.str()?));
        let reads = reads.collect::<Option<_>>()?;
        get.end()?;
        Some(Place {
            body: body.to_vec(),
            number,
            rules: Rules {
                on,
                read,
                send,
                only_after,
                day_limit,
            },
            name,
            host,
            port,
            addr,
            trust,
            pin,
            key_header,
            key_prefix,
            form,
            fields,
            reads,
            sealed: None,
        })
    }

    /// GET, HEAD, and a POST whose path ends as the owner has listed it (10.1).
    fn is_read(&self, method: &[u8], path: &[u8]) -> bool {
        let before = path.split(|c| *c == b'?').next().unwrap_or(path);
        let simple = |c: &u8| c.is_ascii_alphanumeric() || b"/._~-".contains(c);
        let simple = before.iter().all(simple) && !before.windows(2).any(|two| two == b"..");
        // The broken build `bad_reads` also looks at what stands after the `?` (T12).
        let looked_at = if cfg!(feature = "bad_reads") {
            path
        } else {
            before
        };
        let listed = |end: &String| !end.is_empty() && looked_at.ends_with(end.as_bytes());
        match method {
            b"GET" | b"HEAD" => true,
            b"POST" => simple && self.reads.iter().any(listed),
            _ => false,
        }
    }

    /// May this header of a program go out? (10.3) At a place with a key the
    /// server must not pack or cut its answer: `Scrub` could not find the key.
    fn passes(&self, name: &str, is_read: bool, has_body: bool) -> bool {
        match name {
            "accept-encoding" | "range" => {
                self.key_header.is_empty() || cfg!(feature = "bad_encoding")
            }
            "accept" | "if-none-match" | "if-modified-since" => true,
            "content-type" | "content-encoding" if is_read => has_body,
            _ if is_read => false,
            "host" | "connection" | "content-length" | "transfer-encoding" | "user-agent"
            | "expect" | "upgrade" | "te" | "trailer" => false,
            name => !name.starts_with("proxy-") && name != self.key_header,
        }
    }

    /// The request of a program, or of the agent when it fills in no form.
    /// Err: why it cannot be one.
    pub fn request(
        &self,
        method: &[u8],
        path: &[u8],
        headers: &[(&[u8], &[u8])],
        body: &[u8],
    ) -> Result<Request, String> {
        let wrong = |why: &str| Err(String::from(why));
        if !(1..=16).contains(&method.len()) || !method.iter().all(u8::is_ascii_uppercase) {
            return wrong("the method must be 1 to 16 letters A to Z");
        }
        if path.first() != Some(&b'/')
            || path.len() > PATH_MOST
            || !path.iter().all(u8::is_ascii_graphic)
        {
            return wrong(
                "the path must begin with / and have at most 4,096 plain characters without spaces",
            );
        }
        if matches!(method, b"GET" | b"HEAD") && !body.is_empty() {
            return wrong("a GET or HEAD has no body");
        }
        let (is_read, keyed) = (self.is_read(method, path), !self.key_header.is_empty());
        let mut head = [method, b" ", path, b" HTTP/1.1\r\nhost: "].concat();
        head.extend(self.host.bytes());
        head.extend(b"\r\nuser-agent: pilot\r\nconnection: close\r\n");
        if keyed && !cfg!(feature = "bad_encoding") {
            head.extend(b"accept-encoding: identity\r\n");
        }
        if !is_read || !body.is_empty() {
            head.extend(format!("content-length: {}\r\n", body.len()).bytes());
        }
        let mut all = 0;
        for (name, value) in headers {
            let letters = |c: &u8| c.is_ascii_alphanumeric() || *c == b'-';
            let good = !name.is_empty() && name.iter().all(letters);
            let good = good && value.iter().all(|c| (0x20..=0x7E).contains(c));
            let Some(mut name) = text(name).filter(|_| good) else {
                let why = "a header has a character that is not allowed, for example a line break";
                return wrong(why);
            };
            // The broken build `bad_header` compares names as they were written (T12).
            if !cfg!(feature = "bad_header") {
                name.make_ascii_lowercase();
            }
            all += name.len() + value.len() + 4;
            if self.passes(&name, is_read, !body.is_empty()) {
                head.extend([name.as_bytes(), b": ", value, b"\r\n"].concat());
            }
        }
        if keyed {
            head.extend(format!("{}: {}", self.key_header, self.key_prefix).bytes());
            head.extend([KEY, b"\r\n"].concat());
        }
        let bytes = [&head, &b"\r\n"[..], body].concat();
        if all > HEADERS_MOST || bytes.len() > REQUEST_MOST {
            return wrong(
                "it is too long: 16,384 bytes of headers and 60,000 bytes in all are the most",
            );
        }
        Ok(Request {
            bytes,
            is_read,
            form_ok: self.form.is_empty(),
            amount: 0,
            once: String::new(),
        })
    }

    /// The request for a form that the agent has filled in. Err: which field does not fit.
    pub fn filled(&self, given: &[(&[u8], &[u8])]) -> Result<Request, String> {
        let names: Vec<&str> = self.fields.iter().map(|field| &field.name[..]).collect();
        let there = |name: &&str| given.iter().any(|(there, _)| *there == name.as_bytes());
        if self.form.is_empty() {
            return Err(format!("{} has no form", self.name));
        }
        if given.len() != names.len() || !names.iter().all(there) {
            let (name, names) = (&self.name, names.join(", "));
            return Err(format!(
                "the form of {name} has exactly these fields: {names}"
            ));
        }
        let (mut json, mut amount, mut once) = (String::from("{"), 0, String::new());
        for field in &self.fields {
            let given = given
                .iter()
                .find(|(name, _)| *name == field.name.as_bytes());
            let bytes = given.map_or(&b""[..], |(_, value)| value);
            let value = text(bytes).filter(|text| !text.chars().any(char::is_control));
            let short = bytes.len() <= field.most as usize;
            let plain = |c: u8| c.is_ascii_alphanumeric() || b"._-".contains(&c);
            let fits = |value: &String| match field.kind {
                1 => cents(value).is_some_and(|cents| cents <= field.most as u64),
                2 => short,
                3 => field.choices.split('\n').any(|choice| choice == value),
                4 => (1..=64).contains(&value.len()) && value.bytes().all(plain),
                _ => false,
            };
            let Some(value) = value.filter(fits) else {
                let must = match field.kind {
                    1 => format!(
                        "look like 12.34 and be at most {}",
                        money(field.most as u64)
                    ),
                    2 => format!(
                        "be text of at most {} bytes without control characters",
                        field.most
                    ),
                    3 => format!("be one of: {}", field.choices.replace('\n', ", ")),
                    _ => "have 1 to 64 of the characters A-Z a-z 0-9 . _ -".to_owned(),
                };
                let value = String::from_utf8_lossy(&bytes[..bytes.len().min(100)]);
                return Err(format!(
                    "the field \"{}\" must {must}, but it is \"{value}\"",
                    field.name
                ));
            };
            match field.kind {
                1 => amount = cents(&value).unwrap_or(0),
                4 => once = value.clone(),
                _ => {}
            }
            let comma = if json.len() > 1 { "," } else { "" };
            let (name, value) = (escaped(&field.name), escaped(&value));
            json += &format!("{comma}\"{name}\":\"{value}\"");
        }
        json += "}";
        let kind: [(&[u8], &[u8]); 1] = [(b"content-type", b"application/json")];
        let request = self.request(b"POST", self.form.as_bytes(), &kind, json.as_bytes())?;
        let form_ok = true;
        Ok(Request {
            form_ok,
            amount,
            once,
            ..request
        })
    }

    /// A request in the pieces that a sender needs (JOB): the head, the line
    /// of the key up to the key, and the body. The line of the key is always the last one.
    pub fn pieces<'a>(&self, request: &'a [u8]) -> Option<(&'a [u8], &'a [u8], &'a [u8])> {
        let end = request.windows(4).position(|four| four == b"\r\n\r\n")? + 2;
        let (head, body) = (&request[..end], request.get(end + 2..)?);
        if self.key_header.is_empty() {
            return Some((head, b"", body));
        }
        let line = head[..end - 2].windows(2).rposition(|two| two == b"\r\n")? + 2;
        let key_line = head[line..end - 2].strip_suffix(KEY)?;
        Some((&head[..line], key_line, body))
    }
}

/// `12.34` as cents. Only one way to write an amount is right, so equal amounts have equal bytes.
fn cents(text: &str) -> Option<u64> {
    let (whole, part) = text.split_once('.')?;
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|c| c.is_ascii_digit());
    let plain = whole == "0" || !whole.starts_with('0');
    let good = plain && digits(whole) && digits(part) && part.len() == 2;
    format!("{whole}{part}").parse().ok().filter(|_| good)
}

/// Cents as `12.34`.
pub fn money(cents: u64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

/// Text inside a JSON string. Control characters are refused before.
fn escaped(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}
