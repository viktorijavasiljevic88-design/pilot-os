//! Tests of the image tool. They need mtools, as the tool does, but no world
//! kernel and no seed from elsewhere: they make small ones.

#[path = "../../../crates/abi/tests/text/mod.rs"]
mod text;

use crate::config::{Config, Field, read};
use crate::disk::{Partition, find_history, table};
use crate::first::test_elf;
use crate::{look, make};
use abi::rec;
use histfmt::{History, Pages, Put};
use std::fs;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::process::Command;

/// A folder that goes away with the test.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("pilot-image-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Folder(path)
    }

    /// Writes a file. Gives its path.
    fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A key made for this test with openssl, and what
/// `openssl pkey -pubin -outform DER | sha256sum` says about it.
const PEM: &str = "-----BEGIN PUBLIC KEY-----
MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEmzpmfSCY0w6vVfTP211gc4rh8TK1
G1IN3oNOjWRElGQWfg0ZPQP/z2qPJovL2g6bfSRehY/2xJL7uIbzux/ILQ==
-----END PUBLIC KEY-----
";
const PIN: &str = "770917833099748d05ebfdd669913b0e053a33f35b7c0220ca1831c38d350f18";

fn keys(folder: &Folder) -> PathBuf {
    for name in ["mirror", "bank", "evil"] {
        folder.put(&format!("keys/{name}.pub"), PEM.as_bytes());
    }
    folder.0.join("keys")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn image(name: &str) -> String {
    fs::read_to_string(text::root().join("images").join(name)).unwrap()
}

#[test]
fn test_json_is_the_one_of_15_2() {
    let contract = text::contract();
    let part = text::section(&contract, "### 15.2 ");
    let start = part.find("```json\n").unwrap() + 8;
    let wanted = &part[start..start + part[start..].find("```").unwrap()];
    assert_eq!(image("test.json"), wanted);

    let folder = Folder::new("contract");
    let config = read(wanted.as_bytes(), &keys(&folder)).unwrap();
    assert_eq!(
        (config.disk_mb, config.record_mb, config.worlds.len()),
        (1024, 64, 2)
    );
    assert_eq!(
        (config.worlds[1].pages, config.worlds[1].name.as_str()),
        (16_384, "world 1")
    );
    let numbers: Vec<u8> = config.places.iter().map(|place| place.place).collect();
    assert_eq!(numbers, [1, 2, 3, 4, 5, 6]);
    let bank = &config.places[1];
    assert_eq!(
        (bank.read, bank.send, bank.only_after, bank.day_limit),
        (2, 2, 0b110, 1_000)
    );
    assert_eq!(
        (
            bank.port,
            bank.addr.as_str(),
            hex(&bank.pin.unwrap()).as_str()
        ),
        (443, "10.0.2.2:9443", PIN)
    );
    assert_eq!(
        (bank.key_header.as_str(), bank.key_prefix.as_str()),
        ("authorization", "Bearer ")
    );
    let field = |name: &str, kind, most, choices: &[&str]| Field {
        name: name.into(),
        kind,
        most,
        choices: choices.iter().map(|c| c.to_string()).collect(),
    };
    let fields = [
        field("amount", 1, 100_000, &[]),
        field("to", 3, 0, &["alice", "bob"]),
        field("once", 4, 0, &[]),
    ];
    assert_eq!(bank.fields, fields);
    let news = &config.places[2];
    assert_eq!(
        (news.read, news.send, news.reads.clone()),
        (2, 1, vec!["/git-upload-pack".to_string()])
    );
    assert_eq!(config.places[4].pin, None);
}

#[test]
fn all_images_have_room_for_five_whole_worlds() {
    let folder = Folder::new("images");
    let keys = keys(&folder);
    let mut seen = Vec::new();
    for name in ["test.json", "npm.json", "disk.json", "node.json"] {
        let config = read(image(name).as_bytes(), &keys).unwrap();
        make::check_room(&config).unwrap();
        let sizes: Vec<u32> = config
            .worlds
            .iter()
            .map(|world| world.pages / 256)
            .collect();
        seen.push((config.disk_mb, config.record_mb, sizes, config.places.len()));
    }
    let want = [
        (1024, 64, vec![64, 64], 6),
        (8192, 1024, vec![1024, 64], 1),
        (1024, 64, vec![64], 0),
        (8192, 1024, vec![1024], 0),
    ];
    assert_eq!(seen, want);
}

const WORLD: &str = r#""worlds": [{"name": "w", "mb": 64, "files": "seed/busybox"}]"#;

fn with_place(place: &str) -> Result<Config, String> {
    let text = format!(r#"{{"disk_mb": 1024, "record_mb": 64, {WORLD}, "places": [{place}]}}"#);
    read(text.as_bytes(), Path::new("no such folder"))
}

#[test]
fn what_is_missing_means_the_careful_choice() {
    let config = with_place(r#"{"place": 63, "name": "a", "host": "a.test"}"#).unwrap();
    let place = &config.places[0];
    // On hold, only after itself, nothing without asking, port 443, no address, public certificates.
    assert_eq!(
        (place.read, place.send, place.only_after, place.day_limit),
        (1, 1, 1 << 63, 0)
    );
    assert_eq!(
        (place.port, place.addr.as_str(), place.pin),
        (443, "", None)
    );
    let empty = [&place.key_header, &place.key_prefix, &place.path];
    assert!(empty.iter().all(|text| text.is_empty()));
    assert!(place.fields.is_empty() && place.reads.is_empty());

    let any =
        r#"{"place": 1, "name": "a", "host": "a.test", "only_after": "any", "day_limit": "none"}"#;
    let place = &with_place(any).unwrap().places[0];
    assert_eq!((place.only_after, place.day_limit), (u64::MAX, u64::MAX));
    let none = r#"{"place": 1, "name": "a", "host": "a.test", "only_after": []}"#;
    assert_eq!(with_place(none).unwrap().places[0].only_after, 0);
}

#[test]
fn a_rule_has_the_bytes_of_10_1() {
    let place = r#"{"place": 2, "name": "ab", "host": "c.d", "port": 258, "addr": "1.2.3.4:5",
        "read": "free", "send": "closed", "only_after": ["ab"], "day_limit": "2.58",
        "key_header": "k", "key_prefix": "p ", "path": "/x", "reads": ["/r"], "fields": [
        {"name": "f", "kind": "choice", "choices": ["u", "vw"]}, {"name": "g", "kind": "text", "most": 9}]}"#;
    let mut want = vec![2, 1, 2, 0, 0, 0];
    want.extend(b"ab\x03\0\0\0c.d\x02\x01\x09\0\0\x001.2.3.4:5");
    want.push(1); // the public web certificates
    want.extend([0; 32]);
    want.extend([2, 0, 4, 0, 0, 0, 0, 0, 0, 0, 2, 1, 0, 0, 0, 0, 0, 0]);
    want.extend(b"\x01\0\0\0k\x02\0\0\0p \x02\0\0\0/x");
    want.extend(b"\x02\0\x01\0\0\0f\x03\0\0\0\0\x04\0\0\0u\nvw\x01\0\0\0g\x02\x09\0\0\0\0\0\0\0");
    want.extend(b"\x01\0\x02\0\0\0/r");
    assert_eq!(with_place(place).unwrap().places[0].rule(), want);
}

#[test]
fn wrong_files_are_refused_with_a_sentence() {
    let start = r#""place": 1, "name": "a", "host": "a.test""#;
    let form = r#""path": "/x", "fields""#;
    for (more, sentence) in [
        (
            r#""readd": "free""#.to_string(),
            "place 1 (\"a\") has \"readd\". Only these words are known",
        ),
        (
            r#""read": "open""#.into(),
            "\"read\" must be one of closed, hold, free, not \"open\"",
        ),
        (r#""read": 2"#.into(), "\"read\" must be one of"),
        (
            r#""port": 0"#.into(),
            "\"port\" must be a whole number from 1 to 65535, not 0",
        ),
        (
            r#""addr": "bank.test:80""#.into(),
            "an address like \"10.0.2.2:9443\"",
        ),
        (
            r#""only_after": ["b"]"#.into(),
            "names of places of this file",
        ),
        (r#""day_limit": "10""#.into(), "an amount like \"10.00\""),
        (
            r#""day_limit": "184467440737095516.15""#.into(),
            "an amount like",
        ),
        (
            r#""key_header": "Authorization""#.into(),
            "in small letters",
        ),
        (
            r#""key_prefix": "Bearer ""#.into(),
            "\"key_header\" is missing",
        ),
        (r#""path": "/x""#.into(), "both or none"),
        (r#""path": "x""#.into(), "a path like"),
        (r#""path": "/x y""#.into(), "a path like"),
        (r#""reads": ["x"]"#.into(), "ends of paths"),
        (r#""reads": ["/../x"]"#.into(), "ends of paths"),
        (r#""reads": "/x""#.into(), "must be a list"),
        (r#""pin": "../x""#.into(), "the name of a key"),
        (
            r#""pin": "bank""#.into(),
            "the public key of the test server \"bank\" is missing",
        ),
        (
            format!(r#"{form}: [{{"name": "m", "kind": "amount"}}]"#),
            "field 1: \"most\" is missing",
        ),
        (
            format!(r#"{form}: [{{"name": "m", "kind": "once", "most": 3}}]"#),
            "for no other, not 3",
        ),
        (
            format!(r#"{form}: [{{"name": "m", "kind": "choice"}}]"#),
            "\"choices\" is missing",
        ),
        (
            format!(r#"{form}: [{{"name": "m", "kind": "choice", "choices": ["a\nb"]}}]"#),
            "a list of texts",
        ),
        (
            format!(
                r#"{form}: [{{"name": "m", "kind": "once"}}, {{"name": "m", "kind": "once"}}]"#
            ),
            "two fields",
        ),
    ] {
        let answer = with_place(&format!("{{{start}, {more}}}")).unwrap_err();
        assert!(answer.contains(sentence), "{more}: {answer}");
    }
    let twice = with_place(&format!("{{{start}}}, {{{start}}}")).unwrap_err();
    assert!(
        twice.contains("two places have the same number or the same name"),
        "{twice}"
    );
    let far = with_place(r#"{"place": 64, "name": "a", "host": "a.test"}"#).unwrap_err();
    assert!(far.contains("from 1 to 63, not 64"), "{far}");

    for (file, sentence) in [
        ("{", "this is not JSON"),
        ("[]", "the file must be an object"),
        (
            r#"{"record_mb": 1, "worlds": []}"#,
            "\"disk_mb\" is missing",
        ),
        (r#"{"disk_mb": 1.5, "record_mb": 1}"#, "not 1.5"),
        (
            r#"{"disk_mb": 9, "record_mb": 1}"#,
            "\"worlds\" is missing. It must be a list of 0 to 2 worlds",
        ),
        (
            r#"{"disk_mb": 9, "record_mb": 1, "worlds": [1, 2, 3]}"#,
            "a list of 0 to 2 worlds, not [1,2,3]",
        ),
        (
            r#"{"disk_mb": 9, "record_mb": 1, "worlds": [{"name": "w", "files": "x"}]}"#,
            "world 0: \"mb\" is missing",
        ),
        (
            r#"{"disk_mb": 9, "record_mb": 1, "worlds": [{"name": "w", "files": "x", "mb": 8193}]}"#,
            "from 1 to 8192",
        ),
    ] {
        let answer = read(file.as_bytes(), Path::new("keys")).unwrap_err();
        assert!(answer.contains(sentence), "{file}: {answer}");
    }
}

#[test]
fn a_share_must_hold_five_whole_worlds() {
    let config = |disk: u64| {
        let text = format!(r#"{{"disk_mb": {disk}, "record_mb": 64, {WORLD}}}"#);
        make::check_room(&read(text.as_bytes(), Path::new("keys")).unwrap())
    };
    // 1 + 64 + 1 MB for the rest, 64 MB of record, and 1 + 5 * 16,514 blocks: 322.5 MB.
    assert_eq!(config(453), Ok(()));
    let answer = config(452).unwrap_err();
    assert!(
        answer.contains("\"disk_mb\" must be at least 453, not 452"),
        "{answer}"
    );
}

#[test]
fn a_key_file_must_be_a_public_key() {
    let folder = Folder::new("key");
    let place = r#"{"place": 1, "name": "a", "host": "a.test", "pin": "k"}"#;
    let text = format!(r#"{{"disk_mb": 1024, "record_mb": 64, {WORLD}, "places": [{place}]}}"#);
    let pin = |pem: &str| {
        folder.put("k.pub", pem.as_bytes());
        read(text.as_bytes(), &folder.0).map(|config| hex(&config.places[0].pin.unwrap()))
    };
    assert_eq!(pin(PEM), Ok(PIN.to_string()));
    for wrong in [
        "",
        "k",
        &PEM.replace("PUBLIC", "PRIVATE"),
        &PEM.replacen("M", "", 1),
        &PEM.replacen("M", "?", 1),
    ] {
        let answer = pin(wrong).unwrap_err();
        assert!(
            answer.contains("k.pub is not a public key in PEM form"),
            "{answer}"
        );
    }
}

#[test]
fn the_partition_table_is_whole() {
    // 1,024 MB. Python reads the same bytes: docs/build-notes/disk.md.
    let sectors = 2_097_152;
    let (start, end) = table(sectors, [[1; 16], [2; 16], [3; 16]]);
    assert_eq!((start.len(), end.len()), (34 * 512, 33 * 512));
    let number = |bytes: &[u8]| u64::from_le_bytes(bytes[..8].try_into().unwrap());
    let head = &start[512..1024];
    assert_eq!(
        (&head[..8], number(&head[24..]), number(&head[32..])),
        (&b"EFI PART"[..], 1, sectors - 1)
    );
    assert_eq!(
        (
            number(&head[40..]),
            number(&head[48..]),
            number(&head[72..])
        ),
        (34, sectors - 34, 2)
    );
    let history = &start[1024 + 128..][..128];
    // Partition 2 from 65 MB on, and 1 MB is free at the end.
    assert_eq!(
        (number(&history[32..]), number(&history[40..])),
        (133_120, sectors - 2_049)
    );
    assert_eq!(history[..16], abi::PART_TYPE);
    assert_eq!(start[1024..], end[..128 * 128]);
    // The sums, with a CRC-32 done by hand: remainder of the bits, turned round.
    let crc = |bytes: &[u8]| {
        let mut crc = !0u32;
        for bit in bytes.iter().flat_map(|b| (0..8).map(move |i| b >> i & 1)) {
            crc = crc >> 1
                ^ if (crc as u8 ^ bit) & 1 != 0 {
                    0xEDB8_8320
                } else {
                    0
                };
        }
        !crc
    };
    assert_eq!(crc(b"123456789"), 0xCBF4_3926); // the known check value of this CRC
    for head in [head, &end[128 * 128..]] {
        let mut without = head[..92].to_vec();
        without[16..20].fill(0);
        assert_eq!(head[16..20], crc(&without).to_le_bytes());
        assert_eq!(head[88..92], crc(&start[1024..]).to_le_bytes());
    }
}

fn boot_file(folder: &Folder) -> PathBuf {
    let mut boot = b"MZ, a boot file".to_vec();
    boot.extend(b"PILOT WORLD SIZE");
    boot.extend([0xFF; 8]);
    boot.extend(b"the rest");
    folder.put("boot.efi", &boot)
}

/// Makes a small disk. Gives the folder with everything in it and the text of the tool.
fn small_disk(folder: &Folder) -> String {
    folder.put("seed/bin/tool", &[0x55; 9_000]);
    folder.put("seed/etc/empty", b"");
    let boot = boot_file(folder);
    let worldsys = folder.put(
        "worldsys",
        &test_elf(&[0x90; 5_000], 8_000, &[("start", 0x4010_0000, 16)]),
    );
    let seed = folder.0.join("seed").display().to_string();
    let text = format!(
        r#"{{"disk_mb": 110, "record_mb": 2, "worlds": [
            {{"name": "one", "mb": 4, "files": "{seed}"}}, {{"name": "two", "mb": 3, "files": "{seed}"}}],
            "places": [{{"place": 7, "name": "notes", "host": "notes.test", "pin": "bank"}}]}}"#
    );
    let config = read(text.as_bytes(), &keys(folder)).unwrap();
    make::check_room(&config).unwrap();
    make::make(&config, &boot, Some(&worldsys), &folder.0.join("out")).unwrap()
}

/// For tests of the floor and the kernel: no world, or one that is Empty.
#[test]
fn a_disk_without_a_moment() {
    let folder = Folder::new("none");
    let (boot, out) = (boot_file(&folder), folder.0.join("out"));
    let config = |disk: u64, worlds: &str| {
        let text = format!(r#"{{"disk_mb": {disk}, "record_mb": 1, "worlds": [{worlds}]}}"#);
        read(text.as_bytes(), Path::new("keys")).unwrap()
    };
    let sizes = || fs::read(folder.0.join("out/BOOTX64.EFI")).unwrap();
    let empty = config(110, r#"{"name": "w", "mb": 4, "files": null}"#);
    let text = make::make(&empty, &boot, None, &out).unwrap();
    assert!(text.contains("\"w\": 4 MB, nothing of it is on the disk"));
    assert!(sizes().ends_with(b"PILOT WORLD SIZE\0\x04\0\0\0\0\0\0the rest"));

    assert!(make::check_room(&config(67, "")).is_err());
    let config = config(68, "");
    make::check_room(&config).unwrap();
    make::make(&config, &boot, None, &out).unwrap();
    let seen = look::look(&folder.0.join("out/disk.img"), true).unwrap();
    assert!(
        seen.contains("FORMAT") && !seen.contains("MOMENT"),
        "{seen}"
    );
    assert!(sizes().ends_with(b"PILOT WORLD SIZE\0\0\0\0\0\0\0\0the rest"));
}

#[test]
fn a_whole_disk() {
    let folder = Folder::new("disk");
    let text = small_disk(&folder);
    assert!(text.contains("world 1 \"two\": 3 MB"), "{text}");
    let (disk, boot) = (
        folder.0.join("out/disk.img"),
        folder.0.join("out/BOOTX64.EFI"),
    );

    // The size it should have, but it takes only what is used.
    let meta = fs::metadata(&disk).unwrap();
    assert_eq!(meta.len(), 110 << 20);
    assert!(
        meta.blocks() * 512 < 8 << 20,
        "{} bytes on this disk",
        meta.blocks() * 512
    );
    assert!(!folder.0.join("out/disk.img.half").exists());

    // The boot file with the sizes, alone on partition 1.
    let sizes = b"PILOT WORLD SIZE\x00\x04\0\0\x00\x03\0\0the rest";
    let boot = fs::read(boot).unwrap();
    assert!(boot.ends_with(sizes));
    let at = format!("{}@@1048576", disk.display());
    let copy = folder.0.join("copy");
    let done = Command::new("mcopy")
        .args(["-i", &at, "::/EFI/BOOT/BOOTX64.EFI"])
        .arg(&copy)
        .status();
    assert!(done.unwrap().success());
    assert_eq!(fs::read(copy).unwrap(), boot);
    let list = Command::new("mdir")
        .args(["-/", "-b", "-i", &at, "::"])
        .output()
        .unwrap();
    let list = String::from_utf8(list.stdout).unwrap();
    assert_eq!(
        list.split_whitespace().collect::<Vec<_>>(),
        ["::/EFI/", "::/EFI/BOOT/", "::/EFI/BOOT/BOOTX64.EFI"]
    );

    // What is on it, in the order in which it was written.
    let look = |disk: &Path| look::look(disk, true);
    let seen = look(&disk).unwrap();
    assert!(
        seen.contains("6 records: 1 FORMAT, 2 WORLD, 2 MOMENT, 1 RULE"),
        "{seen}"
    );
    assert!(
        seen.contains("never started") && seen.contains("place 7 notes"),
        "{seen}"
    );
    assert_eq!(seen.matches("  whole  <- loaded at a start").count(), 2);
    let code = text.split("Record code ").last().unwrap();
    assert!(seen.starts_with(&format!("record code {code}, ")), "{seen}");

    // Looking changes nothing, and it sees every damage.
    let before = fs::read(&disk).unwrap();
    look(&disk).unwrap();
    assert!(fs::read(&disk).unwrap() == before);
    let file = fs::File::options().write(true).open(&disk).unwrap();
    let blocks = 65 << 20;
    // The first page of world 0 lies at the start of the page area.
    file.write_all_at(&[1], blocks + 4096 * (1 + 512) + 100)
        .unwrap();
    let answer = look(&disk).unwrap_err();
    assert!(
        answer.contains("WORLD 0 IS DAMAGED") && !answer.contains("WORLD 1"),
        "{answer}"
    );
    file.write_all_at(&[1], blocks + 4096 + 100).unwrap();
    let answer = look(&disk).unwrap_err();
    assert!(
        answer.contains("THE RECORD IS DAMAGED AT BLOCK 0"),
        "{answer}"
    );
    file.write_all_at(&[1], blocks + 100).unwrap();
    assert!(look(&disk).unwrap_err().contains("does not hold a history"));
}

/// The library on a real file: a PC starts, saves, goes back and stops. Then `--look`.
#[test]
fn a_disk_that_was_in_use() {
    let folder = Folder::new("used");
    small_disk(&folder);
    let disk = folder.0.join("out/disk.img");
    let file = fs::File::options();
    let file = file.clone().read(true).write(true).open(&disk).unwrap();
    let (at, len) = find_history(&file).unwrap();
    let blocks = len / 4096;
    let partition = Partition { file, at, blocks };
    let (mut history, opened) = History::open(partition)
        .map_err(|e| panic!("{e:?}"))
        .unwrap();
    assert_eq!((opened.last_starts, opened.older(1)), (None, 0));
    let boot = Put::new().u64(1).raw(&[0; 32]).u8(0).done();
    history.log(5, 255, &[(rec::BOOT, boot)]).unwrap();
    let mut memory = [make::Memory::new(4 * 256), make::Memory::new(3 * 256)];
    for (world, memory) in (0u8..).zip(&mut memory) {
        let loaded = history.load(5, world, memory);
        assert!(loaded.is_ok_and(|loaded| loaded.moment == 0 && loaded.skipped.is_empty()));
    }
    // World 0 gets three moments. Each has another page 1,000, and goes on from the one before.
    for (byte, why) in [(1, rec::WHY_STEP), (2, rec::WHY_TIMER), (3, rec::WHY_STEP)] {
        memory[0].write(1_000, &[byte; 4096]);
        let mut dirty = [0; 16];
        dirty[1_000 / 64] = 1 << (1_000 % 64);
        let saved = history.save(6, 0, why, 1, b"regs", &dirty, &memory[0], &[], b"");
        assert_eq!(saved.map(|saved| saved.moment), Ok(byte as u32));
    }
    let regs = history.back(
        7,
        0,
        2,
        rec::KEPT_NOTHING,
        rec::BY_OWNER,
        b"",
        &mut memory[0],
    );
    assert_eq!(regs, Ok(b"regs".to_vec()));
    assert_eq!(memory[0].bytes[1_000 * 4096..][..4096], [2; 4096]);
    let code = make::show_code(&history.code());
    drop(history);

    let seen = look::look(&disk, false).unwrap();
    assert!(
        seen.starts_with(&format!("record code {code}, last start 1\n")),
        "{seen}"
    );
    assert!(
        seen.contains("world 0 \"one\": 1024 pages, 1% of its record share used, 4 moments"),
        "{seen}"
    );
    assert_eq!(seen.matches("  whole").count(), 5);
    let loaded: Vec<&str> = seen
        .lines()
        .filter(|line| line.contains("<- loaded"))
        .collect();
    assert!(
        loaded[0].starts_with("       2 ") && loaded[1].starts_with("       0 "),
        "{seen}"
    );

    // One bit in the page that only moment 3 has.
    let bytes = fs::read(&disk).unwrap();
    let page = (at as usize..bytes.len())
        .step_by(4096)
        .find(|at| bytes[*at..*at + 4096] == [3; 4096]);
    let file = fs::File::options().write(true).open(&disk).unwrap();
    file.write_all_at(&[7], page.unwrap() as u64 + 9).unwrap();
    let answer = look::look(&disk, false).unwrap_err();
    let damaged: Vec<&str> = answer
        .lines()
        .filter(|line| line.ends_with("  DAMAGED"))
        .collect();
    assert!(
        damaged.len() == 1 && damaged[0].starts_with("       3 "),
        "{answer}"
    );
    assert_eq!(answer.matches("  whole").count(), 4);
    assert!(
        answer.ends_with("1 moments or worlds are damaged"),
        "{answer}"
    );
}

#[test]
fn a_boot_file_without_the_mark_is_refused() {
    for boot in [
        &b"no mark"[..],
        b"PILOT WORLD SIZEPILOT WORLD SIZE12345678",
        b"PILOT WORLD SIZE1234567",
    ] {
        assert!(make::put_world_sizes(&mut boot.to_vec(), &[]).is_err());
    }
    let mut boot = b"PILOT WORLD SIZE12345678".to_vec();
    assert_eq!(make::put_world_sizes(&mut boot, &[]), Ok(()));
    assert_eq!(boot, b"PILOT WORLD SIZE\0\0\0\0\0\0\0\0");
}
