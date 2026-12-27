//! Hiding the key in an answer (contract, 13.3). The forms of the key are made
//! here in another way than in `Scrub`: whole texts are coded, and the key is
//! somewhere in them.

use sender::sendcore::Scrub;

/// What stands in place of a text.
fn hidden(text: &str) -> String {
    let mut all = format!("[key hidden]{}", ".".repeat(text.len()));
    all.truncate(text.len());
    all
}

struct Dice(u64);

impl Dice {
    fn throw(&mut self, sides: usize) -> usize {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % sides
    }

    /// `n` characters that can stand in a key.
    fn text(&mut self, n: usize) -> String {
        (0..n)
            .map(|_| (0x21 + self.throw(94)) as u8 as char)
            .collect()
    }
}

/// Feeds `text` in parts that end at `cuts`.
fn feed(key: &str, text: &str, cuts: &[usize]) -> String {
    let (mut scrub, mut out, mut at) = (Scrub::new(key.as_bytes()), Vec::new(), 0);
    for cut in cuts.iter().copied().chain([text.len()]) {
        scrub.feed(&text.as_bytes()[at..cut], &mut out);
        at = cut;
    }
    scrub.end(&mut out);
    String::from_utf8(out).unwrap()
}

/// `text` must become `wanted`, wherever it is cut. A long one is cut at some places only.
fn becomes(key: &str, text: &str, wanted: &str) {
    assert_eq!(feed(key, text, &[]), wanted, "key {key}, text {text}");
    for cut in (0..=text.len()).step_by(1 + text.len() / 100) {
        assert_eq!(
            feed(key, text, &[cut]),
            wanted,
            "key {key}, text {text}, cut at {cut}"
        );
    }
    let all: Vec<usize> = (1..text.len()).collect();
    assert_eq!(
        feed(key, text, &all),
        wanted,
        "key {key}, text {text}, byte by byte"
    );
}

/// The usual base64, without its end.
fn base64(bytes: &[u8], last: [char; 2]) -> String {
    let letters = ('A'..='Z').chain('a'..='z').chain('0'..='9').chain(last);
    let letters: Vec<char> = letters.collect();
    let bits: String = bytes.iter().map(|b| format!("{b:08b}")).collect();
    let bits: Vec<char> = bits.chars().collect();
    let six = |six: &[char]| {
        let text: String = six.iter().collect();
        letters[usize::from_str_radix(&format!("{text:0<6}"), 2).unwrap()]
    };
    bits.chunks(6).map(six).collect()
}

#[test]
fn every_form_and_every_cut() {
    let mut dice = Dice(1);
    // The first key has each character that some form writes in a way of its own.
    let mut keys = vec![String::from("/\\\"'&<>%+-_=ab/")];
    keys.extend([8, 9, 10, 40, 100].map(|n| dice.text(n)));
    for key in &keys {
        let each = |code: &dyn Fn(char) -> String| -> String { key.chars().map(code).collect() };
        let special = |c: char, code: String| {
            if c.is_ascii_alphanumeric() {
                c.into()
            } else {
                code
            }
        };
        let hex = |c: char| format!("{:02x}", c as u32);
        let html = |c: char| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            '\'' => "&#x27;".into(),
            _ => String::from(c),
        };
        let json = |c: char| match c {
            '"' | '\\' | '/' => format!("\\{c}"),
            _ => c.into(),
        };
        let forms = [
            key.clone(),
            each(&hex),
            each(&hex).to_uppercase(),
            each(&|c| special(c, format!("%{}", hex(c)))),
            each(&|c| special(c, format!("%{}", hex(c).to_uppercase()))),
            each(&|c| format!("%{}", hex(c))),
            each(&json),
            each(&|c| format!("\\u00{}", hex(c))),
            each(&|c| format!("\\u00{}", hex(c).to_uppercase())),
            each(&html),
            each(&|c| format!("&#{};", c as u32)),
            each(&|c| format!("&#{:03};", c as u32)),
            each(&|c| format!("&#x{};", hex(c))),
            each(&|c| format!("&#X{};", hex(c).to_uppercase())),
        ];
        for form in &forms {
            let hidden = hidden(form);
            assert!(hidden.starts_with("[key hid") && hidden.len() == form.len());
            becomes(key, form, &hidden);
            becomes(
                key,
                &format!("a {form}, {form}{form}\n"),
                &format!("a {hidden}, {hidden}{hidden}\n"),
            );
        }
        for last in [['+', '/'], ['-', '_']] {
            for before in 0..6 {
                let text = format!("{}{key} and more", "x".repeat(before));
                let coded = base64(text.as_bytes(), last);
                // The characters that hold only bits of the key.
                let first = (before * 8).div_ceil(6);
                let end = (before + key.len()) * 8 / 6;
                let parts = [&coded[..first], &coded[first..end], &coded[end..]];
                let wanted = [parts[0], &hidden(parts[1]), parts[2]].concat();
                becomes(key, &coded, &wanted);
                // The same in a text of JSON, as PHP writes it, and in an address.
                let parts = parts.map(|part| part.replace('/', "\\/"));
                let wanted = [&parts[0][..], &hidden(&parts[1]), &parts[2]].concat();
                becomes(key, &parts.concat(), &wanted);
            }
        }
        let coded = base64(key.as_bytes(), ['+', '/']);
        let end = key.len() * 8 / 6;
        let address = coded[..end].replace('+', "%2B").replace('/', "%2F");
        becomes(key, &address, &hidden(&address));
    }
}

#[test]
fn everything_else_stays() {
    let mut dice = Dice(2);
    let key = "sk-Kj3/x+92.nw_Q";
    let near = [
        "",
        "sk-Kj3/x+92.nw_",
        "sk-Kj3/x+92.nw_q!",
        "sk-Kj3/sk-Kj3/x+92.nw",
        "SK-KJ3/X+92.NW_Q",
        "100% & more: \\n \\u00 &amp %2",
        "&&&&%%%%\\\\\\\\",
    ];
    // At the very end 8 characters of a key are too many: so here is something behind each.
    for text in near {
        let text = format!("{text} .");
        becomes(key, &text, &text);
    }
    for _ in 0..300 {
        let n = dice.throw(300);
        let text = dice.text(n) + " ";
        let cuts = [dice.throw(n + 1), dice.throw(n + 1)];
        let cuts = [cuts[0].min(cuts[1]), cuts[0].max(cuts[1])];
        assert_eq!(feed(key, &text, &cuts), text);
    }
    // Without a key nothing is looked for.
    becomes("", "anything & everything", "anything & everything");
}

#[test]
fn the_beginning_of_a_key_at_the_end() {
    let key = "abcdefghijklmnop";
    let hex: String = key.bytes().map(|b| format!("{b:02x}")).collect();
    for n in 0..key.len() {
        for (whole, form) in [(key, &key[..n]), (&hex[..], &hex[..n])] {
            let text = format!("key: {form}");
            let wanted = if n >= 8 {
                format!("key: {}", hidden(form))
            } else {
                text.clone()
            };
            becomes(key, &text, &wanted);
            // Something else comes behind it: it was not the key.
            let other = format!("key: {form}!");
            assert!(whole.starts_with(form));
            becomes(key, &other, &other);
        }
    }
    // What stands before the last beginning is judged first.
    becomes(key, "abcabcdefghijklmnopabc", "abc[key hidden]....abc");
}

/// Nothing is held back longer than needed: a program may wait for each line.
#[test]
fn a_line_comes_at_once() {
    let mut scrub = Scrub::new(b"sk-Kj3/x+92.nw_Q");
    let mut out = Vec::new();
    for line in ["data: 1\n", "data: 50% of it & more\n", "done"] {
        scrub.feed(line.as_bytes(), &mut out);
        assert_eq!(String::from_utf8_lossy(&out), line);
        out.clear();
    }
}
