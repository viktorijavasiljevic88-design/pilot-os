//! Test helper, shared by abi, checks, rt and seal: reads the code and the
//! tables out of the contract (docs/first-version.md), so that a test can
//! compare them with the source of a crate.
//!
//! The comparison ignores comments, white space and the comma after the last
//! item of a list, and nothing else.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

/// The root of the repository, found from the crate under test.
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The whole contract.
pub fn contract() -> String {
    let path = root().join("docs/first-version.md");
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// The part of `text` from the heading that starts with `heading` (for
/// example "## 7. " or "### 9.2 ") up to the next heading of the same or a
/// higher level.
pub fn section<'a>(text: &'a str, heading: &str) -> &'a str {
    let level = heading.chars().take_while(|c| *c == '#').count();
    let start = text
        .match_indices(heading)
        .map(|(at, _)| at)
        .find(|at| *at == 0 || text.as_bytes()[at - 1] == b'\n')
        .unwrap_or_else(|| panic!("the contract has no heading {heading:?}"));
    // Skip the heading's own line, then stop at the next heading that is not deeper.
    let mut at = start
        + text[start..]
            .find('\n')
            .map_or(text.len() - start, |n| n + 1);
    for line in text[at..].split_inclusive('\n') {
        let hashes = line.chars().take_while(|c| *c == '#').count();
        if hashes > 0 && hashes <= level && line[hashes..].starts_with(' ') {
            return &text[start..at];
        }
        at += line.len();
    }
    &text[start..]
}

/// The contents of every ```rust block of a section.
pub fn rust_blocks(section: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut now: Option<String> = None;
    for line in section.lines() {
        match &mut now {
            None if line.trim() == "```rust" => now = Some(String::new()),
            None => {}
            Some(block) if line.trim() == "```" => {
                blocks.push(std::mem::take(block));
                now = None;
            }
            Some(block) => {
                block.push_str(line);
                block.push('\n');
            }
        }
    }
    blocks
}

/// Code without comments, without white space, and without the comma that
/// may stand after the last item of a list. These three things are free in
/// Rust; everything else must be equal.
pub fn squeeze(code: &str) -> String {
    let mut out = String::new();
    for line in code.lines() {
        let line = line.split("//").next().unwrap_or("");
        out.extend(line.chars().filter(|c| !c.is_whitespace()));
    }
    out.replace(",}", "}").replace(",)", ")").replace(",]", "]")
}

/// Cuts squeezed code into its items: each ends with `;` or with the `}` that
/// closes it.
pub fn items(squeezed: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut item = String::new();
    for c in squeezed.chars() {
        item.push(c);
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' => depth -= 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    out.push(std::mem::take(&mut item));
                }
            }
            ';' if depth == 0 => out.push(std::mem::take(&mut item)),
            _ => {}
        }
    }
    assert!(
        depth == 0 && item.is_empty(),
        "the code ends in the middle of an item: {item:?}"
    );
    out
}

/// If the item is `head { body }`, gives both.
pub fn open(item: &str) -> Option<(&str, &str)> {
    let brace = item.find('{')?;
    item.ends_with('}')
        .then(|| (&item[..brace], &item[brace + 1..item.len() - 1]))
}

/// The squeezed source of a crate: every .rs file under `crates/NAME/src`.
pub fn source(name: &str) -> String {
    let dir = root().join("crates").join(name).join("src");
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "rs"))
        .collect();
    files.sort();
    files
        .iter()
        .map(|f| squeeze(&fs::read_to_string(f).unwrap()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Fails with a readable message unless the source holds every item.
pub fn must_hold(source: &str, wanted: &[String], what: &str) {
    assert!(
        !wanted.is_empty(),
        "{what}: found nothing to compare in the contract"
    );
    let missing: Vec<&String> = wanted
        .iter()
        .filter(|w| !source.contains(w.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "{what}: the contract and the source differ. Not in the source, without white space:\n{}",
        missing
            .iter()
            .map(|m| format!("  {m}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// The interface of one library from the code of section 14.2, as a list of
/// pieces the source must hold: types, signatures of functions, and the
/// headers of `impl` blocks.
pub fn interface(contract: &str, module: &str) -> Vec<String> {
    let blocks = rust_blocks(section(contract, "### 14.2 "));
    let all = items(&squeeze(&blocks.concat()));
    let head = format!("pubmod{module}");
    let item = all
        .iter()
        .find(|i| open(i).is_some_and(|(h, _)| h == head))
        .unwrap_or_else(|| panic!("section 14.2 has no `pub mod {module}`"));
    let mut out = Vec::new();
    collect(open(item).unwrap().1, &mut out);
    out
}

fn collect(body: &str, out: &mut Vec<String>) {
    for item in items(body) {
        match open(&item) {
            // An impl block: its header, then each function inside.
            Some((head, inner)) if head.starts_with("impl") => {
                out.push(format!("{head}{{"));
                collect(inner, out);
            }
            // A function without a body: the signature, without the `;`.
            _ if item.starts_with("pubfn") || item.starts_with("fn") => {
                out.push(item.trim_end_matches(';').to_string());
            }
            // A type: the whole item.
            _ => out.push(item),
        }
    }
}
