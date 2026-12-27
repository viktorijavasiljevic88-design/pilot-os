//! Text that cannot lie. What an agent has written goes to a terminal here, and
//! a terminal obeys signs that nobody sees. So everything that is not a plain
//! letter, digit or sign shows as `\x1b`, as in version 1 (13.1): what the
//! owner sees stands for exactly one text.

/// So many characters of a request stand in one row. With its frame, a `\` or
/// a `\x20` at the end it fits a terminal of 80 columns.
pub const WIDTH: usize = 72;

/// Letters like ë, ç and š show as they are. Those of other alphabets do not:
/// a Cyrillic а looks like a Latin a.
fn is_plain(c: char) -> bool {
    let latin = matches!(c, '\u{c0}'..='\u{17e}') && c.is_alphabetic();
    let alike = matches!(c, 'ı' | 'ĸ' | 'ŀ' | 'Ŀ' | 'ŉ');
    ((' '..='~').contains(&c) && c != '\\') || (latin && !alike)
}

/// The signs of a text, each as it shows, with its bytes.
fn signs(bytes: &[u8]) -> impl Iterator<Item = (String, &[u8])> {
    bytes.utf8_chunks().flat_map(|chunk| {
        let text = chunk.valid();
        let good = text.char_indices().map(move |(at, c)| {
            let bytes = &text.as_bytes()[at..at + c.len_utf8()];
            if is_plain(c) || cfg!(feature = "bad_escape") {
                (c.to_string(), bytes)
            } else {
                (hex(bytes), bytes)
            }
        });
        let bad = chunk.invalid();
        good.chain((!bad.is_empty()).then(|| (hex(bad), bad)))
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("\\x{byte:02x}")).collect()
}

/// One line for people, cut if it is too long.
pub fn line(text: &str, most: usize) -> String {
    let mut out = String::new();
    let mut room = most;
    for (sign, _) in signs(text.as_bytes()) {
        let width = sign.chars().count();
        if width + 1 > room {
            out.push('>');
            break;
        }
        room -= width;
        out.push_str(&sign);
    }
    out
}

/// A request in rows. The head stands there line by line. In the body a line
/// break shows as `\x0a`, and what follows begins a new row. A line that is
/// longer than its row goes on in the next one; the row then ends with a single
/// `\`. A space at the end of a line shows as `\x20`.
pub fn rows(request: &[u8]) -> Vec<String> {
    let head = request.windows(2).position(|two| two == b"\n\n");
    let head = head.map_or(request.len(), |at| at + 2);
    let mut rows = Vec::new();
    let mut row = String::new();
    let mut width = 0;
    let mut end = |row: &mut String, width: &mut usize| {
        if row.ends_with(' ') {
            row.pop();
            row.push_str("\\x20");
        }
        rows.push(std::mem::take(row));
        *width = 0;
    };
    let mut at = 0;
    for (sign, bytes) in signs(request) {
        let in_head = at < head;
        at += bytes.len();
        if bytes == b"\n" && in_head {
            end(&mut row, &mut width);
            continue;
        }
        let sign = if bytes == b"\n" {
            "\\x0a".to_string()
        } else {
            sign
        };
        let more = sign.chars().count();
        if width + more > WIDTH {
            row.push('\\');
            end(&mut row, &mut width);
        }
        row.push_str(&sign);
        width += more;
        if bytes == b"\n" {
            end(&mut row, &mut width);
        }
    }
    if !row.is_empty() {
        end(&mut row, &mut width);
    }
    rows
}

/// What a `git push` wants, in words. It begins with a line for each branch,
/// `OLD NEW NAME`, with its length in front. Nothing if this is no push.
pub fn push(request: &[u8]) -> Vec<String> {
    let end = |two: &[u8], from: &[u8]| from.windows(two.len()).position(|here| here == two);
    let address = &request[..end(b"\n", request).unwrap_or(0)];
    let Some(head) = end(b"\n\n", request) else {
        return Vec::new();
    };
    if !address.starts_with(b"POST ") || !address.ends_with(b"/git-receive-pack") {
        return Vec::new();
    }
    let body = &request[head + 2..];
    if body == b"0000" {
        let empty = "git push: empty, it changes nothing. git looks whether it may push";
        return vec![empty.to_string()];
    }
    let unknown = || vec!["git push: what it changes cannot be read here".to_string()];
    branches(body)
        .filter(|lines| !lines.is_empty())
        .unwrap_or_else(unknown)
}

fn branches(mut body: &[u8]) -> Option<Vec<String>> {
    let mut lines = Vec::new();
    loop {
        let size = body
            .get(..4)
            .filter(|size| size.iter().all(u8::is_ascii_hexdigit))?;
        let size = usize::from_str_radix(std::str::from_utf8(size).ok()?, 16).ok()?;
        if size == 0 {
            return Some(lines);
        }
        let text = body.get(4..size)?;
        body = &body[size..];
        // After a zero stand the wishes of the program, for example `quiet`.
        let text = text.split(|c| *c == 0).next()?;
        let text = std::str::from_utf8(text).ok()?;
        let text = text.strip_suffix('\n').unwrap_or(text);
        // Only says that the sandbox does not have the whole history.
        if text.starts_with("shallow ") {
            continue;
        }
        let mut words = text.splitn(3, ' ');
        let (old, new, name) = (words.next()?, words.next()?, words.next()?);
        let is_id =
            |id: &str| [40, 64].contains(&id.len()) && id.bytes().all(|c| c.is_ascii_hexdigit());
        if !is_id(old) || !is_id(new) || old.len() != new.len() {
            return None;
        }
        let none = |id: &str| id.bytes().all(|c| c == b'0');
        let name = line(name, 100);
        lines.push(match (none(old), none(new)) {
            (true, false) => format!("git push: NEW {name} at {}", &new[..12]),
            (false, true) => format!("git push: DELETES {name}, it was at {}", &old[..12]),
            _ => format!("git push: {name} from {} to {}", &old[..12], &new[..12]),
        });
    }
}

/// `1234.50`
pub fn money(cents: u64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}
