//! The JSON file of an image (15.2). What is missing means the careful
//! choice. What is wrong is refused with a sentence that says where.

use abi::{REFS, WORLDS};
use histfmt::Put;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const PAGES_PER_MB: u64 = 256;

#[derive(Debug, PartialEq)]
pub struct Config {
    pub disk_mb: u64,
    pub record_mb: u64,
    pub worlds: Vec<World>,
    pub places: Vec<Place>,
}

#[derive(Debug, PartialEq)]
pub struct World {
    pub name: String,
    pub pages: u32,
    /// None: nothing of this world is on the disk, so it stays Empty. For
    /// tests with a program in the place of history that puts it in.
    pub files: Option<PathBuf>,
}

/// A place as in 10.1, ready for its RULE record.
#[derive(Debug, PartialEq)]
pub struct Place {
    pub place: u8,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub addr: String,
    /// SHA-256 of the server's public key. None = the public web certificates.
    pub pin: Option<[u8; 32]>,
    pub read: u8,
    pub send: u8,
    pub only_after: u64,
    pub day_limit: u64,
    pub key_header: String,
    pub key_prefix: String,
    pub path: String,
    pub fields: Vec<Field>,
    pub reads: Vec<String>,
}

#[derive(Debug, PartialEq)]
pub struct Field {
    pub name: String,
    pub kind: u8,
    pub most: u32,
    pub choices: Vec<String>,
}

const KINDS: [&str; 4] = ["amount", "text", "choice", "once"]; // 1 to 4 in 10.1
const MODES: [&str; 3] = ["closed", "hold", "free"]; // 0 to 2

impl Place {
    /// The body of its RULE record.
    pub fn rule(&self) -> Vec<u8> {
        let head = Put::new()
            .u8(self.place)
            .u8(1) // on
            .str(self.name.as_bytes())
            .str(self.host.as_bytes())
            .u16(self.port)
            .str(self.addr.as_bytes())
            .u8(if self.pin.is_some() { 2 } else { 1 })
            .raw(&self.pin.unwrap_or_default())
            .u8(self.read)
            .u8(self.send)
            .u64(self.only_after)
            .u64(self.day_limit)
            .str(self.key_header.as_bytes())
            .str(self.key_prefix.as_bytes())
            .str(self.path.as_bytes())
            .u16(self.fields.len() as u16);
        let body = self.fields.iter().fold(head, |body, field| {
            // No text of a form can hold a line break (10.3).
            let choices = field.choices.join("\n");
            let body = body.str(field.name.as_bytes()).u8(field.kind);
            body.u32(field.most).str(choices.as_bytes())
        });
        let body = body.u16(self.reads.len() as u16);
        let body = self
            .reads
            .iter()
            .fold(body, |body, end| body.str(end.as_bytes()));
        body.done()
    }
}

/// An object of the file, and the words that say where it is.
struct Part<'a> {
    at: String,
    map: &'a Map<String, Value>,
}

type Go<T> = Result<T, String>;

impl<'a> Part<'a> {
    fn new(at: String, value: &'a Value, known: &[&str]) -> Go<Part<'a>> {
        let map = value
            .as_object()
            .ok_or(format!("{at} must be an object, {{ ... }}"))?;
        match map.keys().find(|key| !known.contains(&key.as_str())) {
            Some(key) => Err(format!(
                "{at} has \"{key}\". Only these words are known: {}",
                known.join(", ")
            )),
            None => Ok(Part { at, map }),
        }
    }

    fn wrong<T>(&self, key: &str, must: &str) -> Go<T> {
        match self.map.get(key) {
            Some(value) => Err(format!(
                "{}: \"{key}\" must be {must}, not {value}",
                self.at
            )),
            None => Err(format!(
                "{}: \"{key}\" is missing. It must be {must}",
                self.at
            )),
        }
    }

    /// A whole number between two others. `other` is the value of a missing one.
    fn number(&self, key: &str, from: u64, to: u64, other: Option<u64>) -> Go<u64> {
        let value = match self.map.get(key) {
            None => other,
            Some(value) => value.as_u64(),
        };
        match value.filter(|value| (from..=to).contains(value)) {
            Some(value) => Ok(value),
            None => self.wrong(key, &format!("a whole number from {from} to {to}")),
        }
    }

    /// Text for which `good` is true.
    fn text(
        &self,
        key: &str,
        other: Option<&str>,
        must: &str,
        good: impl Fn(&str) -> bool,
    ) -> Go<String> {
        match self.map.get(key) {
            None if other.is_some() => Ok(other.unwrap_or_default().to_string()),
            Some(Value::String(text)) if good(text) => Ok(text.clone()),
            _ => self.wrong(key, must),
        }
    }

    /// One word of a list; its number in the list.
    fn word(&self, key: &str, of: &[&str], other: Option<&str>) -> Go<u8> {
        let must = format!("one of {}", of.join(", "));
        let word = self.text(key, other, &must, |text| of.contains(&text))?;
        Ok(of.iter().position(|w| *w == word).unwrap_or(0) as u8)
    }

    /// A list, empty if it is missing.
    fn list(&self, key: &str) -> Go<&'a [Value]> {
        match self.map.get(key) {
            None => Ok(&[]),
            Some(Value::Array(list)) => Ok(list),
            _ => self.wrong(key, "a list, [ ... ]"),
        }
    }

    /// A list of texts for each of which `good` is true.
    fn texts(&self, key: &str, must: &str, good: impl Fn(&str) -> bool) -> Go<Vec<String>> {
        let text = |value: &Value| match value {
            Value::String(text) if good(text) => Ok(text.clone()),
            _ => self.wrong(key, must),
        };
        self.list(key)?.iter().map(text).collect()
    }
}

/// Text without control characters, as 10.3 wants it in a form.
fn plain(text: &str) -> bool {
    !text.is_empty() && !text.chars().any(char::is_control)
}

/// Letters, digits and these signs.
fn made_of(text: &str, signs: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || signs.contains(c))
}

/// `12.34` in cents: digits with exactly two decimals, as amounts in 10.3.
fn cents(text: &str) -> Option<u64> {
    let (whole, part) = text.split_once('.')?;
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let good = digits(whole) && digits(part) && part.len() == 2;
    let whole: u64 = whole.parse().ok().filter(|_| good)?;
    // All ones means "no limit", so the greatest number is not an amount.
    let cents = whole.checked_mul(100)?.checked_add(part.parse().ok()?)?;
    (cents != u64::MAX).then_some(cents)
}

/// Reads the whole file. `keys` is the folder with the keys of the test servers.
pub fn read(text: &[u8], keys: &Path) -> Go<Config> {
    let value: Value =
        serde_json::from_slice(text).map_err(|e| format!("this is not JSON: {e}"))?;
    let all = Part::new(
        "the file".into(),
        &value,
        &["disk_mb", "record_mb", "worlds", "places"],
    )?;
    // Numbers above these are typing mistakes. 9.1 allows far more.
    let disk_mb = all.number("disk_mb", 1, 1 << 24, None)?;
    let record_mb = all.number("record_mb", 1, 1 << 24, None)?;
    let worlds = all.list("worlds")?;
    if !all.map.contains_key("worlds") || worlds.len() > WORLDS as usize {
        // A disk without any world is for tests of the floor and the kernel.
        return all.wrong("worlds", &format!("a list of 0 to {WORLDS} worlds"));
    }
    let worlds = (0..).zip(worlds).map(world).collect::<Go<Vec<World>>>()?;
    let list = all.list("places")?;
    let mut places = Vec::new();
    for (i, value) in list.iter().enumerate() {
        places.push(place(i, value, list, keys)?);
    }
    for (i, one) in places.iter().enumerate() {
        let same = |other: &&Place| one.place == other.place || one.name == other.name;
        if let Some(other) = places[..i].iter().find(same) {
            let (a, b) = ((other.place, &other.name), (one.place, &one.name));
            return Err(format!(
                "two places have the same number or the same name: {a:?} and {b:?}"
            ));
        }
    }
    Ok(Config {
        disk_mb,
        record_mb,
        worlds,
        places,
    })
}

fn world((i, value): (usize, &Value)) -> Go<World> {
    let part = Part::new(format!("world {i}"), value, &["name", "mb", "files"])?;
    let most = REFS.pow(3) as u64 / PAGES_PER_MB; // three levels (9.1)
    let short = |text: &str| plain(text) && text.len() <= 32;
    Ok(World {
        name: part.text("name", None, "a text of 1 to 32 bytes", short)?,
        pages: (part.number("mb", 1, most, None)? * PAGES_PER_MB) as u32,
        files: match part.map.get("files") {
            Some(Value::Null) => None,
            _ => Some(
                part.text("files", None, "the path of a folder", plain)?
                    .into(),
            ),
        },
    })
}

fn place(i: usize, value: &Value, all: &[Value], keys: &Path) -> Go<Place> {
    let name = value.get("name").and_then(Value::as_str).unwrap_or("?");
    let at = format!("place {} ({name:?})", i + 1);
    #[rustfmt::skip]
    let known = ["place", "name", "host", "port", "addr", "pin", "read", "send", "only_after",
        "day_limit", "key_header", "key_prefix", "path", "fields", "reads"];
    let part = Part::new(at, value, &known)?;
    let number = part.number("place", 1, 63, None)? as u8;

    // 10.1: place p is bit p. Bit 0 is never set.
    let bit = |wanted: &str| {
        let mut known = all
            .iter()
            .filter(|place| place.get("name").and_then(Value::as_str) == Some(wanted));
        let number = known.next()?.get("place")?.as_u64();
        number
            .filter(|number| (1..64).contains(number))
            .map(|number| 1u64 << number)
    };
    // 15.2: "any" and "none" are the words for no limit.
    let only_after = match value.get("only_after") {
        None => 1 << number,
        Some(Value::String(any)) if any == "any" => u64::MAX,
        Some(_) => {
            let must = "\"any\", or a list of names of places of this file";
            let names = part.texts("only_after", must, |name| bit(name).is_some())?;
            names
                .iter()
                .filter_map(|name| bit(name))
                .fold(0, |set, bit| set | bit)
        }
    };
    let good = |text: &str| text == "none" || cents(text).is_some();
    let limit = part.text(
        "day_limit",
        Some("0.00"),
        "\"none\" or an amount like \"10.00\"",
        good,
    )?;

    let header = |text: &str| made_of(text, "-") && *text == text.to_ascii_lowercase();
    let key_header = part.text(
        "key_header",
        Some(""),
        "a header name in small letters",
        header,
    )?;
    let printable =
        |text: &str| !text.is_empty() && text.bytes().all(|b| (0x20..0x7F).contains(&b));
    let key_prefix = part.text("key_prefix", Some(""), "printable ASCII", printable)?;
    if key_header.is_empty() && !key_prefix.is_empty() {
        return part.wrong("key_header", "there if there is a \"key_prefix\"");
    }
    // 10.3: a path starts with `/`, only characters 0x21 to 0x7E, up to 4,096.
    let is_path = |text: &str| {
        let right = text.bytes().all(|b| (0x21..0x7F).contains(&b));
        text.starts_with('/') && right && text.len() <= 4096
    };
    let path = part.text("path", Some(""), "a path like \"/pay\"", is_path)?;
    let fields = part.list("fields")?;
    if path.is_empty() != fields.is_empty() {
        return Err(format!(
            "{}: a form has a \"path\" and \"fields\", both or none",
            part.at
        ));
    }
    let field = |(i, value)| field(&part.at, i, value);
    let fields = fields
        .iter()
        .enumerate()
        .map(field)
        .collect::<Go<Vec<Field>>>()?;
    let twice = |i: usize| fields[..i].iter().any(|other| other.name == fields[i].name);
    if let Some(i) = (0..fields.len()).find(|i| twice(*i)) {
        return Err(format!(
            "{}: two fields are named {:?}",
            part.at, fields[i].name
        ));
    }

    // 10.1: the path of a read has only these characters. Another end would never match.
    let is_end =
        |text: &str| text.starts_with('/') && made_of(text, "/._~-") && !text.contains("..");
    let is_name = |text: &str| made_of(text, "._-");
    let is_addr = |text: &str| {
        text.parse::<std::net::SocketAddrV4>()
            .is_ok_and(|addr| addr.port() != 0)
    };
    let pin = part.text(
        "pin",
        Some(""),
        "the name of a key in the folder of keys",
        is_name,
    )?;
    Ok(Place {
        place: number,
        name: part.text("name", None, "a name of letters, digits and . _ -", is_name)?,
        host: part.text("host", None, "a host name", |text| made_of(text, ".-"))?,
        port: part.number("port", 1, 65_535, Some(443))? as u16,
        addr: part.text(
            "addr",
            Some(""),
            "an address like \"10.0.2.2:9443\"",
            is_addr,
        )?,
        pin: match pin.as_str() {
            "" => None,
            name => Some(key(keys, name).map_err(|e| format!("{}: {e}", part.at))?),
        },
        read: part.word("read", &MODES, Some("hold"))?,
        send: part.word("send", &MODES, Some("hold"))?,
        only_after,
        day_limit: cents(&limit).unwrap_or(u64::MAX),
        reads: part.texts(
            "reads",
            "a list of ends of paths like \"/git-upload-pack\"",
            is_end,
        )?,
        key_header,
        key_prefix,
        path,
        fields,
    })
}

fn field(at: &str, i: usize, value: &Value) -> Go<Field> {
    let part = Part::new(
        format!("{at}, field {}", i + 1),
        value,
        &["name", "kind", "most", "choices"],
    )?;
    let name = part.text("name", None, "a name without control characters", plain)?;
    let kind = part.word("kind", &KINDS, None)? + 1;
    let choices = part.texts("choices", "a list of texts", plain)?;
    // 10.1: cents for an amount, bytes for a text. A choice needs none, and
    // the length of `once` is fixed (10.3).
    let needs_most = kind <= 2;
    if needs_most != part.map.contains_key("most") {
        return part.wrong(
            "most",
            "there for the kinds amount and text, and for no other",
        );
    }
    if (kind == 3) == choices.is_empty() {
        return part.wrong("choices", "there for the kind choice, and for no other");
    }
    let most = if needs_most {
        part.number("most", 1, u32::MAX as u64, None)? as u32
    } else {
        0
    };
    #[rustfmt::skip]
    let field = Field { name, kind, most, choices };
    Ok(field)
}

/// The pin of a test server: SHA-256 of its SubjectPublicKeyInfo (10.1).
/// NAME.pub is what `openssl pkey -pubout` writes, a PEM text "PUBLIC KEY".
/// Its bytes are exactly that structure.
fn key(keys: &Path, name: &str) -> Go<[u8; 32]> {
    let path = keys.join(format!("{name}.pub"));
    let show = path.display();
    let text = std::fs::read_to_string(&path).map_err(|e| {
        let make = "openssl pkey -in NAME.key -pubout -out NAME.pub".replace("NAME", name);
        format!("the public key of the test server {name:?} is missing: cannot read {show} ({e}). It is made from the server's own key with: {make}")
    })?;
    let bytes = pem(&text).ok_or(format!(
        "{show} is not a public key in PEM form (-----BEGIN PUBLIC KEY-----)"
    ))?;
    Ok(Sha256::digest(bytes).into())
}

/// The bytes of a PEM text with one PUBLIC KEY.
fn pem(text: &str) -> Option<Vec<u8>> {
    let (_, rest) = text.split_once("-----BEGIN PUBLIC KEY-----")?;
    let (body, _) = rest.split_once("-----END PUBLIC KEY-----")?;
    let signs: Vec<u8> = body.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut bytes = Vec::new();
    for four in signs.chunks(4) {
        let end = four.iter().position(|b| *b == b'=').unwrap_or(4);
        let mut value = 0u32;
        for i in 0..4 {
            const ALPHABET: &[u8; 64] =
                b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let six = match i < end {
                true => ALPHABET.iter().position(|b| Some(b) == four.get(i))? as u32,
                false => 0,
            };
            value = value << 6 | six;
        }
        bytes.extend(value.to_be_bytes()[1..].iter().take(end.checked_sub(1)?));
    }
    // A SEQUENCE with the right length: not just any base64.
    let long = |len: usize| bytes.first() == Some(&0x30) && bytes.len() == len;
    let whole = match bytes.get(1..4)? {
        [len @ 0..=0x7F, ..] => long(2 + *len as usize),
        [0x81, len, _] => long(3 + *len as usize),
        [0x82, a, b] => long(4 + (*a as usize) * 256 + *b as usize),
        _ => false,
    };
    whole.then_some(bytes)
}
