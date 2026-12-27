//! What the policy says about a place, what counts as a read, and the amount
//! that stands in a request.

use checks::Mode;
use prost_types::{Struct, value::Kind};

/// The `config` of an entry in the policy of OpenShell.
#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    /// A name that the owner gives. All entries with this name, in all
    /// sandboxes, share one total.
    pub place: String,
    pub read: Mode,
    pub send: Mode,
    /// Endings of paths whose POST only reads, for example `/git-upload-pack`.
    pub reads: Vec<String>,
    pub amount: Option<Amount>,
    /// Cents in any 24 hours that may leave without a question.
    pub day_limit: Option<u64>,
}

/// Where the amount of a request stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Amount {
    /// The names of the fields from the outside in: `payment.amount`.
    pub field: Vec<String>,
    /// The number is in cents: `1200` and not `12.00`.
    pub cents: bool,
}

impl Rules {
    /// Reads a `config`. The text of an error is for the owner: OpenShell shows
    /// it when the policy is set.
    pub fn parse(config: Option<&Struct>) -> Result<Rules, String> {
        let mut rules = Rules {
            place: String::new(),
            read: Mode::Free,
            send: Mode::Hold,
            reads: Vec::new(),
            amount: None,
            day_limit: None,
        };
        let (mut field, mut cents) = (None, None);
        for (name, value) in config.iter().flat_map(|config| &config.fields) {
            let text = || match &value.kind {
                Some(Kind::StringValue(text)) => Ok(text.as_str()),
                _ => Err(format!("{name}: put it in quotes, a text is needed")),
            };
            match name.as_str() {
                "place" => rules.place = text()?.to_string(),
                "read" => rules.read = mode(name, text()?)?,
                "send" => rules.send = mode(name, text()?)?,
                "reads" => rules.reads = endings(value)?,
                "amount" => field = Some(path(text()?)?),
                "amount_in" => {
                    cents = Some(match text()? {
                        "cents" => true,
                        "units" => false,
                        _ => return Err("amount_in: units or cents".into()),
                    })
                }
                "day_limit" => {
                    let limit = in_cents(text()?, false);
                    rules.day_limit = Some(limit.ok_or("day_limit: for example \"20.00\"")?);
                }
                _ => return Err(format!("{name}: this is not known here")),
            }
        }
        let good = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if rules.place.is_empty() || rules.place.len() > 20 || !rules.place.chars().all(good) {
            return Err("place: a name of 1 to 20 letters a-z, digits and -".into());
        }
        if field.is_none() && (cents.is_some() || rules.day_limit.is_some()) {
            return Err("amount: say in which field the amount stands".into());
        }
        let cents = cents.unwrap_or(false);
        rules.amount = field.map(|field| Amount { field, cents });
        Ok(rules)
    }

    /// Does this request only read? As in version 1: a GET or a HEAD without a
    /// body, or a POST to a path that the owner has listed.
    pub fn is_read(&self, method: &str, path: &str, has_body: bool) -> bool {
        let plain = |c: char| c.is_ascii_alphanumeric() || "/._~-".contains(c);
        let plain = path.chars().all(plain) && !path.contains("..");
        match method {
            "GET" | "HEAD" => !has_body,
            "POST" => plain && self.reads.iter().any(|end| path.ends_with(end.as_str())),
            _ => false,
        }
    }
}

fn mode(name: &str, text: &str) -> Result<Mode, String> {
    match text {
        "closed" => Ok(Mode::Closed),
        "hold" => Ok(Mode::Hold),
        "free" => Ok(Mode::Free),
        _ => Err(format!("{name}: closed, hold or free")),
    }
}

fn endings(value: &prost_types::Value) -> Result<Vec<String>, String> {
    let bad = || "reads: a list of endings such as \"/git-upload-pack\"".to_string();
    let Some(Kind::ListValue(list)) = &value.kind else {
        return Err(bad());
    };
    let ending = |value: &prost_types::Value| match &value.kind {
        Some(Kind::StringValue(end)) if end.starts_with('/') && end.len() > 1 => Ok(end.clone()),
        _ => Err(bad()),
    };
    list.values.iter().map(ending).collect()
}

fn path(text: &str) -> Result<Vec<String>, String> {
    let names: Vec<String> = text.split('.').map(str::to_string).collect();
    if names.iter().any(String::is_empty) || names.len() > 8 {
        return Err("amount: the name of a field, for example amount or payment.amount".into());
    }
    Ok(names)
}

/// `12.34`, `12.3` or `12` as cents; with `cents` only `1234`. Nothing else: no
/// sign, no exponent, no spaces. What cannot be read for sure is no amount.
pub fn in_cents(text: &str, cents: bool) -> Option<u64> {
    let (whole, part) = match text.split_once('.') {
        Some(_) if cents => return None,
        Some((whole, part)) if (1..=2).contains(&part.len()) => (whole, part),
        Some(_) => return None,
        None => (text, ""),
    };
    let digits = |text: &str| text.bytes().all(|c| c.is_ascii_digit());
    if whole.is_empty() || whole.len() > 15 || !digits(whole) || !digits(part) {
        return None;
    }
    let whole: u64 = whole.parse().ok()?;
    if cents {
        return Some(whole);
    }
    let part: u64 = format!("{part:0<2}").parse().ok()?;
    Some(whole * 100 + part)
}

impl Amount {
    /// The amount of a request in cents. `None` if it cannot be read for sure.
    pub fn of(&self, content_type: &str, body: &[u8]) -> Option<u64> {
        let kind = content_type.split(';').next().unwrap_or("").trim();
        let kind = kind.to_ascii_lowercase();
        let text = std::str::from_utf8(body).ok()?;
        let found = if kind == "application/json" || kind.ends_with("+json") {
            json_field(text, &self.field)?
        } else if kind == "application/x-www-form-urlencoded" && self.field.len() == 1 {
            form_field(text, &self.field[0])?
        } else {
            return None;
        };
        in_cents(&found, self.cents)
    }
}

/// Are two names of fields the same for some server? Several libraries do not
/// look at large and small letters.
fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// The value of a field in `a=1&b=2`. `None` if it is not there exactly once:
/// of two fields one server takes the first and another one the last.
fn form_field(text: &str, name: &str) -> Option<String> {
    let mut found = None;
    for pair in text.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let (key, value) = (unpercent(key)?, unpercent(value)?);
        // `amount[]` and `amount[0]` are the same field for some servers.
        let key = key.split('[').next().unwrap_or("").trim().to_string();
        if !same(&key, name) {
            continue;
        }
        if found.is_some() && !cfg!(feature = "bad_amount") {
            return None;
        }
        found.get_or_insert(value);
    }
    found
}

fn unpercent(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(c) = bytes.next() {
        out.push(match c {
            b'+' => b' ',
            b'%' => {
                let two = [bytes.next()?, bytes.next()?];
                if !two.iter().all(u8::is_ascii_hexdigit) {
                    return None;
                }
                u8::from_str_radix(std::str::from_utf8(&two).ok()?, 16).ok()?
            }
            c => c,
        });
    }
    String::from_utf8(out).ok()
}

/// The text or number in a field of a JSON document, as it stands there. `None`
/// if the document is not whole, or if a name on the way is there twice.
fn json_field(text: &str, names: &[String]) -> Option<String> {
    let mut json = Json { text, at: 0 };
    let found = json.value(Some(names), 0)?;
    json.space();
    if json.at != text.len() {
        return None;
    }
    found
}

/// A small and strict reader. A library would hide that a name is there twice.
struct Json<'a> {
    text: &'a str,
    at: usize,
}

impl Json<'_> {
    fn next(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn space(&mut self) {
        while matches!(self.next(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn take(&mut self, c: u8) -> Option<()> {
        (self.next()? == c).then(|| self.at += 1)
    }

    fn word(&mut self, word: &str) -> Option<()> {
        self.text[self.at..]
            .starts_with(word)
            .then(|| self.at += word.len())
    }

    /// One value. The outer `None`: this is no JSON, or it cannot be read for
    /// sure. `names`: the way to the field that is looked for.
    fn value(&mut self, names: Option<&[String]>, depth: usize) -> Option<Option<String>> {
        if depth > 64 {
            return None;
        }
        self.space();
        let wanted = names.is_some_and(<[String]>::is_empty);
        match self.next()? {
            b'{' => self.object(names.filter(|names| !names.is_empty()), depth),
            b'[' => {
                self.at += 1;
                self.space();
                if self.take(b']').is_some() {
                    return Some(None);
                }
                loop {
                    self.value(None, depth + 1)?;
                    self.space();
                    if self.take(b',').is_none() {
                        self.take(b']')?;
                        return Some(None);
                    }
                }
            }
            b'"' => self.string().map(|text| wanted.then_some(text)),
            b't' => self.word("true").map(|()| None),
            b'f' => self.word("false").map(|()| None),
            b'n' => self.word("null").map(|()| None),
            _ => self.number().map(|text| wanted.then_some(text)),
        }
    }

    fn object(&mut self, names: Option<&[String]>, depth: usize) -> Option<Option<String>> {
        self.take(b'{')?;
        self.space();
        if self.take(b'}').is_some() {
            return Some(None);
        }
        let (mut there, mut found) = (false, None);
        loop {
            self.space();
            let key = self.string()?;
            self.space();
            self.take(b':')?;
            let way = names.and_then(<[String]>::split_first);
            match way.filter(|(name, _)| same(name, &key)) {
                Some((name, rest)) => {
                    if there && !cfg!(feature = "bad_amount") {
                        return None;
                    }
                    let value = self.value(Some(rest), depth + 1)?;
                    // A name in other letters is not the field that was meant.
                    if !there && *name == key {
                        found = value;
                    }
                    there = true;
                }
                None => {
                    self.value(None, depth + 1)?;
                }
            }
            self.space();
            if self.take(b',').is_none() {
                self.take(b'}')?;
                return Some(found);
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        self.take(b'"')?;
        let mut out = String::new();
        loop {
            let c = self.text[self.at..].chars().next()?;
            self.at += c.len_utf8();
            match c {
                '"' => return Some(out),
                '\\' => {
                    let c = self.next()?;
                    self.at += 1;
                    out.push(match c {
                        b'"' | b'\\' | b'/' => c as char,
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => self.code()?,
                        _ => return None,
                    });
                }
                c if c < ' ' => return None,
                c => out.push(c),
            }
        }
    }

    /// The four digits after `\u`, and the second half of a pair if there is one.
    fn code(&mut self) -> Option<char> {
        let first = self.four()?;
        if !(0xd800..0xdc00).contains(&first) {
            return char::from_u32(first);
        }
        self.word("\\u")?;
        let second = self.four()?;
        if !(0xdc00..0xe000).contains(&second) {
            return None;
        }
        char::from_u32(0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00))
    }

    fn four(&mut self) -> Option<u32> {
        let four = self.text.get(self.at..self.at + 4)?;
        if !four.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        self.at += 4;
        u32::from_str_radix(four, 16).ok()
    }

    fn number(&mut self) -> Option<String> {
        let start = self.at;
        let _ = self.take(b'-');
        match self.next()? {
            b'0' => self.at += 1,
            _ => self.digits()?,
        }
        if self.take(b'.').is_some() {
            self.digits()?;
        }
        if matches!(self.next(), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.next(), Some(b'+' | b'-')) {
                self.at += 1;
            }
            self.digits()?;
        }
        Some(self.text[start..self.at].to_string())
    }

    fn digits(&mut self) -> Option<()> {
        let start = self.at;
        while self.next().is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
        }
        (self.at > start).then_some(())
    }
}
