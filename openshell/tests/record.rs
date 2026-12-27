//! The file that only grows: a power cut costs nothing that has happened, and
//! a change in the middle is seen.

use pilot_door::door::{Event, sum};
use pilot_door::record::{Record, check};
use std::fs;
use std::path::{Path, PathBuf};

/// An empty folder of its own, gone at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("pilot-door-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        Folder(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ask(send: u64, bytes: &[u8]) -> Event {
    Event::Ask {
        send,
        sandbox: "a".into(),
        name: "demo \u{1b}\n".into(),
        program: String::new(),
        place: "bank".into(),
        what: "POST https://bank.example/pay".into(),
        sum: sum(bytes),
        size: bytes.len() as u64,
        once: None,
        amount: Some(1200),
        no_amount: false,
        limit: None,
        why: None,
    }
}

fn events(home: &Path) -> Result<Vec<(u64, Event)>, String> {
    let mut all = Vec::new();
    Record::open(home, |at, event| all.push((at, event.clone())))?;
    Ok(all)
}

#[test]
fn what_was_written_comes_back_and_a_cut_takes_only_the_last_line() {
    let folder = Folder::new("cut");
    let home = &folder.0;
    let mut want = vec![
        (
            1,
            Event::Start {
                version: "1".into(),
            },
        ),
        (2, ask(1, b"x")),
    ];
    let mut record = Record::open(home, |_, _| panic!("it is empty")).unwrap();
    record.keep(&sum(b"x"), b"x").unwrap();
    record.write(want.clone()).unwrap();
    let request = "r-1".to_string();
    want.push((3, Event::Leaves { send: 1, request }));
    record.write(want[2..].to_vec()).unwrap();
    assert!(
        Record::open(home, |_, _| ()).is_err(),
        "two programs with one record"
    );
    let (code, lines) = (record.code.clone(), record.lines);
    drop(record);
    assert_eq!(events(home).unwrap(), want);
    let said = check(home).unwrap();
    assert!(
        said.contains(&code) && said.contains(&format!("{lines} lines")),
        "{said}"
    );

    let path = home.join("record.jsonl");
    let whole = fs::read(&path).unwrap();
    let last = whole[..whole.len() - 1]
        .iter()
        .rposition(|c| *c == b'\n')
        .unwrap()
        + 1;
    for cut in last..whole.len() {
        fs::write(&path, &whole[..cut]).unwrap();
        assert_eq!(events(home).unwrap(), want[..2], "cut at {cut}");
        assert_eq!(
            fs::read(&path).unwrap(),
            whole[..last],
            "the rest is still there"
        );
    }
    // It goes on from there.
    let mut record = Record::open(home, |_, _| ()).unwrap();
    record.write(want[2..].to_vec()).unwrap();
    drop(record);
    assert_eq!(fs::read(&path).unwrap(), whole);

    // One changed byte in an older line, anywhere.
    for at in 0..last {
        let mut bad = whole.clone();
        bad[at] ^= 1;
        fs::write(&path, &bad).unwrap();
        let error = events(home).expect_err(&format!("byte {at} was changed, and nobody saw it"));
        assert!(error.contains("is damaged"), "{error}");
        assert_eq!(
            fs::read(&path).unwrap(),
            bad,
            "a damaged record is left as it is"
        );
        assert!(check(home).is_err());
    }
    // A line taken out, and two that changed places.
    let lines: Vec<&[u8]> = whole.split_inclusive(|c| *c == b'\n').collect();
    for order in [vec![0, 2], vec![1, 2], vec![1, 0, 2]] {
        let text: Vec<u8> = order.iter().flat_map(|n| lines[*n].to_vec()).collect();
        fs::write(&path, text).unwrap();
        let there = events(home).map(|events| events.len());
        assert!(!there.is_ok_and(|there| there == order.len()), "{order:?}");
    }
}

#[test]
fn the_bytes_of_a_send_cannot_be_changed_unseen() {
    let folder = Folder::new("bytes");
    let home = &folder.0;
    let mut record = Record::open(home, |_, _| ()).unwrap();
    record.keep(&sum(b"pay 12"), b"pay 12").unwrap();
    record.write(vec![(1, ask(1, b"pay 12"))]).unwrap();
    assert_eq!(record.bytes_of(&sum(b"pay 12")).unwrap(), b"pay 12");
    assert!(check(home).is_ok());
    fs::write(record.path(&sum(b"pay 12")), b"pay 99").unwrap();
    assert!(record.bytes_of(&sum(b"pay 12")).is_err());
    assert!(check(home).unwrap_err().contains("send 1"));
    // The next equal request puts it right.
    record.keep(&sum(b"pay 12"), b"pay 12").unwrap();
    assert!(check(home).is_ok());
}

#[test]
fn nobody_else_on_the_computer_can_read_it() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new("mode");
    let mut record = Record::open(&folder.0, |_, _| ()).unwrap();
    record.keep(&sum(b"x"), b"x").unwrap();
    record.write(vec![(1, ask(1, b"x"))]).unwrap();
    let mode = |path: PathBuf| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(folder.0.clone()), 0o700);
    assert_eq!(mode(folder.0.join("record.jsonl")), 0o600);
    assert_eq!(mode(record.path(&sum(b"x"))), 0o600);
}
