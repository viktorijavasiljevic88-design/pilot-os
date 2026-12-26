//! The disk file: its partition table, the partition the PC starts from, and
//! partition 2 as a disk for histfmt (contract, section 9).

use histfmt::Fail;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::process::Command;

const SECTOR: u64 = 512;
const MIB: u64 = 1 << 20;
/// Partition 1 begins at 1 MB and has 64 MB (section 9). Partition 2 follows
/// it. The last MB stays free; the second copy of the table is at its end.
const BOOT_AT: u64 = MIB;
const BOOT_MB: u64 = 64;
const HISTORY_AT: u64 = BOOT_AT + BOOT_MB * MIB;
/// All that is not partition 2.
pub const OTHER_MB: u64 = 1 + BOOT_MB + 1;

/// "EFI system partition", c12a7328-f81f-11d2-ba4b-00a0c93ec93b, as its bytes lie in the table.
const BOOT_TYPE: [u8; 16] = [
    0x28, 0x73, 0x2a, 0xc1, 0x1f, 0xf8, 0xd2, 0x11, 0xba, 0x4b, 0x00, 0xa0, 0xc9, 0x3e, 0xc9, 0x3b,
];

/// The CRC-32 that the partition table uses.
fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0, |crc, byte| {
        (0..8).fold(crc ^ *byte as u32, |crc, _| {
            crc >> 1 ^ if crc & 1 != 0 { 0xEDB8_8320 } else { 0 }
        })
    })
}

/// The partition table (GPT) of a disk with so many sectors: the bytes for
/// its first 34 sectors and for its last 33. `ids` are three random names:
/// of the disk, and of the two partitions.
pub fn table(sectors: u64, mut ids: [[u8; 16]; 3]) -> (Vec<u8>, Vec<u8>) {
    for id in &mut ids {
        id[7] = id[7] & 0x0F | 0x40; // "made at random", as the rules for such names want it
        id[8] = id[8] & 0x3F | 0x80;
    }
    let mut entries = Vec::new();
    let history = HISTORY_AT / SECTOR;
    for (kind, id, first, last, name) in [
        (
            BOOT_TYPE,
            ids[1],
            BOOT_AT / SECTOR,
            history - 1,
            "Pilot OS boot",
        ),
        (
            abi::PART_TYPE,
            ids[2],
            history,
            sectors - MIB / SECTOR - 1,
            "Pilot OS history",
        ),
    ] {
        let start = entries.len();
        entries.extend(kind);
        entries.extend(id);
        entries.extend([first, last, 0].iter().flat_map(|n: &u64| n.to_le_bytes()));
        entries.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
        entries.resize(start + 128, 0);
    }
    entries.resize(128 * 128, 0);

    let head = |here: u64, other: u64, entries_at: u64| {
        let mut head = b"EFI PART".to_vec();
        head.extend([0x10000u32, 92, 0, 0].iter().flat_map(|n| n.to_le_bytes()));
        head.extend(
            [here, other, 34, sectors - 34]
                .iter()
                .flat_map(|n| n.to_le_bytes()),
        );
        head.extend(ids[0]);
        head.extend(entries_at.to_le_bytes());
        head.extend(
            [128, 128, crc32(&entries)]
                .iter()
                .flat_map(|n| n.to_le_bytes()),
        );
        let sum = crc32(&head);
        head[16..20].copy_from_slice(&sum.to_le_bytes());
        head.resize(SECTOR as usize, 0);
        head
    };
    // Sector 0 says to old tools: this whole disk is taken.
    let mut start = vec![0; SECTOR as usize];
    let all = (sectors - 1).min(u32::MAX as u64) as u32;
    start[446..454].copy_from_slice(&[0, 0, 2, 0, 0xEE, 0xFF, 0xFF, 0xFF]);
    start[454..458].copy_from_slice(&1u32.to_le_bytes());
    start[458..462].copy_from_slice(&all.to_le_bytes());
    start[510..].copy_from_slice(&[0x55, 0xAA]);
    start.extend(head(1, sectors - 1, 2));
    start.extend(&entries);
    let mut end = entries.clone();
    end.extend(head(sectors - 1, 1, sectors - 33));
    (start, end)
}

/// Where partition 2 is on a disk that is there already: its first byte and its length.
pub fn find_history(file: &File) -> Result<(u64, u64), String> {
    let mut head = [0; 512];
    let mut entries = [0; 128 * 128];
    let short = |_| "this is not a disk image".to_string();
    let read = |to: &mut [u8], at: u64| file.read_exact_at(to, at).map_err(short);
    read(&mut head, SECTOR)?;
    read(&mut entries, 2 * SECTOR)?;
    if head[..8] != *b"EFI PART" || head[88..92] != crc32(&entries).to_le_bytes() {
        return Err("there is no whole partition table at its start".into());
    }
    let entry = entries
        .chunks(128)
        .find(|entry| entry[..16] == abi::PART_TYPE);
    let entry = entry.ok_or("it has no partition of the type of Pilot OS")?;
    let number = |at: usize| {
        entry[at..at + 8]
            .iter()
            .rev()
            .fold(0u64, |n, b| n << 8 | *b as u64)
    };
    let (first, last) = (number(32), number(40));
    let len = last
        .checked_sub(first)
        .filter(|len| *len < 1 << 50 && first < 1 << 50);
    Ok((
        first * SECTOR,
        (len.ok_or("its partition table makes no sense")? + 1) * SECTOR,
    ))
}

/// Makes the file: empty, but with a partition table and with partition 1,
/// which holds only the boot file. Only the parts that are not zero take room.
pub fn make(path: &Path, disk_mb: u64, ids: [[u8; 16]; 3], boot: &Path) -> Result<File, String> {
    let show = |e: std::io::Error| format!("cannot write {}: {e}", path.display());
    let (sectors, (start, end)) = {
        let sectors = disk_mb * MIB / SECTOR;
        (sectors, table(sectors, ids))
    };
    let mut open = File::options();
    let file = open
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
        .map_err(show)?;
    file.set_len(sectors * SECTOR).map_err(show)?;
    file.write_all_at(&start, 0).map_err(show)?;
    file.write_all_at(&end, (sectors - 33) * SECTOR)
        .map_err(show)?;

    // FAT32 needs at least 65,525 clusters, and 64 MB have only 131,072
    // sectors: so one sector per cluster.
    let inside = format!("{}@@{BOOT_AT}", path.display());
    let length = (BOOT_MB * MIB / SECTOR).to_string();
    let before = (BOOT_AT / SECTOR).to_string();
    #[rustfmt::skip]
    run("mformat", &["-i", &inside, "-F", "-c", "1", "-T", &length, "-h", "255", "-s", "63",
        "-H", &before, "-N", "50494C4F", "-v", "PILOT", "::"])?;
    run("mmd", &["-i", &inside, "::/EFI", "::/EFI/BOOT"])?;
    let boot = boot.display().to_string();
    run("mcopy", &["-i", &inside, &boot, "::/EFI/BOOT/BOOTX64.EFI"])?;
    Ok(file)
}

/// One of the mtools, with a fixed date, so that the same files give the same partition.
fn run(tool: &str, arguments: &[&str]) -> Result<(), String> {
    let mut command = Command::new(tool);
    command
        .args(arguments)
        .env("SOURCE_DATE_EPOCH", "1767225600");
    command.env("TZ", "UTC").env("MTOOLS_SKIP_CHECK", "1");
    let done = command.output();
    let done = done.map_err(|e| format!("cannot run {tool}, which is part of mtools: {e}"))?;
    let text = String::from_utf8_lossy(&done.stderr);
    done.status
        .success()
        .then_some(())
        .ok_or(format!("{tool} failed: {}", text.trim()))
}

/// Partition 2 of a disk file, as histfmt sees it.
pub struct Partition {
    pub file: File,
    pub at: u64,
    pub blocks: u64,
}

impl Partition {
    /// The one of a new disk.
    pub fn new(file: File, disk_mb: u64) -> Partition {
        Partition {
            file,
            at: HISTORY_AT,
            blocks: (disk_mb - OTHER_MB) * MIB / 4096,
        }
    }
}

impl histfmt::Disk for Partition {
    fn blocks(&self) -> u64 {
        self.blocks
    }

    fn read(&mut self, block: u64, to: &mut [u8; 4096]) -> Result<(), Fail> {
        let inside = block < self.blocks;
        let read = inside.then(|| self.file.read_exact_at(to, self.at + block * 4096));
        read.ok_or(Fail::Io)?.map_err(|_| Fail::Io)
    }

    fn write(&mut self, block: u64, from: &[u8; 4096]) -> Result<(), Fail> {
        let inside = block < self.blocks;
        let write = inside.then(|| self.file.write_all_at(from, self.at + block * 4096));
        write.ok_or(Fail::Io)?.map_err(|_| Fail::Io)
    }

    /// Nothing to do: a disk that is not finished has another name (`make.rs`).
    fn flush(&mut self) -> Result<(), Fail> {
        Ok(())
    }
}
