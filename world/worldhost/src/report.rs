//! The report: one line of JSON for each thing that happened, for the tests.
//!
//! Written by hand, because worldhost uses no library for it. Bytes that are
//! not plain text travel as hex (`text_hex`), so nothing is lost or changed.

use std::fs::File;
use std::io::Write;

pub enum Value {
    Number(i128),
    Real(f64),
    Text(String),
    Hex(Vec<u8>),
    List(Vec<i128>),
    /// Pairs of numbers, for example (process id, start time).
    Pairs(Vec<(i128, i128)>),
}

pub fn num(v: impl Into<i128>) -> Value {
    Value::Number(v.into())
}

pub fn text(v: impl Into<String>) -> Value {
    Value::Text(v.into())
}

fn quote(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// One event as a line of JSON.
pub fn line(event: &str, fields: &[(&str, Value)]) -> String {
    let mut out = String::from("{\"event\":");
    quote(event, &mut out);
    for (name, value) in fields {
        out.push(',');
        quote(name, &mut out);
        out.push(':');
        match value {
            Value::Number(v) => out.push_str(&v.to_string()),
            Value::Real(v) if v.is_finite() => out.push_str(&format!("{v:.6}")),
            Value::Real(_) => out.push_str("null"),
            Value::Text(v) => quote(v, &mut out),
            Value::Hex(v) => {
                out.push('"');
                for b in v {
                    out.push_str(&format!("{b:02x}"));
                }
                out.push('"');
            }
            Value::List(v) => {
                let items: Vec<String> = v.iter().map(|n| n.to_string()).collect();
                out.push_str(&format!("[{}]", items.join(",")));
            }
            Value::Pairs(v) => {
                let items: Vec<String> = v.iter().map(|(a, b)| format!("[{a},{b}]")).collect();
                out.push_str(&format!("[{}]", items.join(",")));
            }
        }
    }
    out.push('}');
    out
}

pub struct Report {
    file: Option<File>,
}

impl Report {
    pub fn new(path: Option<&std::path::Path>) -> Result<Report, String> {
        let file = match path {
            Some(path) => Some(
                File::create(path)
                    .map_err(|e| format!("cannot write the report {}: {e}", path.display()))?,
            ),
            None => None,
        };
        Ok(Report { file })
    }

    pub fn add(&mut self, event: &str, fields: &[(&str, Value)]) {
        if let Some(file) = &mut self.file {
            // A report that cannot be written must not stop the world; the test will miss the line and fail.
            let _ = writeln!(file, "{}", line(event, fields));
            let _ = file.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_json() {
        let got = line(
            "done",
            &[
                ("step", num(1u32)),
                ("exit", num(-7i32)),
                ("seconds", Value::Real(1.25)),
                ("tool", text("run \"x\"\n")),
                ("text_hex", Value::Hex(b"a\n\xff".to_vec())),
                ("steps", Value::List(vec![1, 2])),
                ("children", Value::Pairs(vec![(10, 99)])),
            ],
        );
        assert_eq!(
            got,
            r#"{"event":"done","step":1,"exit":-7,"seconds":1.250000,"tool":"run \"x\"\n","text_hex":"610aff","steps":[1,2],"children":[[10,99]]}"#
        );
    }
}
