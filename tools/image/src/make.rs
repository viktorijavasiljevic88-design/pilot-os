//! Makes a disk (contract, sections 8.1, 9, 9.6 and 15.2).

use crate::config::{Config, World};
use crate::disk::{self, OTHER_MB, Partition};
use crate::first::{self, Sink};
use crate::tree;
use abi::{WORLDS, WorldRegs, rec};
use histfmt::{Code, Fail, History, Pages, Put, room_needed};
use std::path::Path;
use std::time::SystemTime;

const PAGE: usize = 4096;
/// Blocks of 4,096 bytes in 1 MB.
const BLOCKS_PER_MB: u64 = 256;
/// The place in the boot file behind which the sizes of the worlds stand (15.2).
const MARK: &[u8] = b"PILOT WORLD SIZE";
const TOOL: &str = concat!("image ", env!("CARGO_PKG_VERSION"));

pub fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

/// The memory of a world, and which of its pages were written.
pub struct Memory {
    pub bytes: Vec<u8>,
    written: Vec<u64>,
}

impl Memory {
    pub fn new(pages: u32) -> Memory {
        Memory {
            bytes: vec![0; pages as usize * PAGE], // takes no room until it is used
            written: vec![0; pages.div_ceil(64) as usize],
        }
    }

    /// How many pages are not zero.
    fn filled(&self) -> usize {
        let pages = self
            .written
            .iter()
            .enumerate()
            .filter(|(_, word)| **word != 0);
        let pages = pages.flat_map(|(i, _)| self.bytes[i * 64 * PAGE..].chunks(PAGE).take(64));
        pages.filter(|page| page.iter().any(|b| *b != 0)).count()
    }
}

impl Sink for Memory {
    fn put(&mut self, at: u64, bytes: &[u8]) {
        self.bytes.put(at, bytes);
        for page in at as usize / PAGE..(at as usize + bytes.len()).div_ceil(PAGE) {
            self.written[page / 64] |= 1 << (page % 64);
        }
    }
}

impl Pages for Memory {
    fn count(&self) -> u32 {
        (self.bytes.len() / PAGE) as u32
    }

    fn read(&self, page: u32, to: &mut [u8; PAGE]) {
        to.copy_from_slice(&self.bytes[page as usize * PAGE..][..PAGE]);
    }

    fn write(&mut self, page: u32, from: &[u8; PAGE]) {
        self.bytes[page as usize * PAGE..][..PAGE].copy_from_slice(from);
    }
}

/// Moment 0 of one world.
struct First {
    memory: Memory,
    regs: Vec<u8>,
    files: usize,
}

fn first(number: usize, world: &World, worldsys: &[u8]) -> Result<Option<First>, String> {
    let say = |e: String| format!("world {number}: {e}");
    let Some(folder) = &world.files else {
        return Ok(None);
    };
    let show = folder.display();
    let files = tree::read_folder(folder)
        .map_err(|e| say(format!("cannot read the folder {show}: {e}")))?;
    let mut memory = Memory::new(world.pages);
    let (wire, name) = (abi::W_WORLD + number as u32, world.name.as_bytes());
    let made = first::first_moment(world.pages, wire, name, worldsys, &files, &mut memory);
    let (regs, _) = made.map_err(|e| say(e.to_string()))?;
    let regs = &raw const regs;
    // SAFETY: `WorldRegs` is plain numbers without gaps; its bytes are copied while it lives.
    let regs = unsafe { std::slice::from_raw_parts(regs.cast::<u8>(), size_of::<WorldRegs>()) };
    Ok(Some(First {
        memory,
        regs: regs.to_vec(),
        files: files.len(),
    }))
}

/// Writes the sizes of the worlds into the boot file, behind its mark.
pub fn put_world_sizes(boot: &mut [u8], worlds: &[World]) -> Result<(), String> {
    let mut places = (0..boot.len()).filter(|at| boot[*at..].starts_with(MARK));
    let (Some(at), None) = (places.next(), places.next()) else {
        return Err("the boot file must have exactly one place for the world sizes".into());
    };
    let sizes = boot
        .get_mut(at + MARK.len()..)
        .and_then(|rest| rest.get_mut(..4 * WORLDS as usize));
    let sizes = sizes.ok_or("the boot file ends inside its place for the world sizes")?;
    for (i, place) in sizes.chunks_mut(4).enumerate() {
        let pages = worlds.get(i).map_or(0, |world| world.pages);
        place.copy_from_slice(&pages.to_le_bytes());
    }
    Ok(())
}

/// Refuses a disk that is too small (9.6).
pub fn check_room(config: &Config) -> Result<(), String> {
    let pages: Vec<u32> = config.worlds.iter().map(|world| world.pages).collect();
    let needed =
        room_needed(&pages).ok_or("a world is too big for a tree of three levels (9.1)")?;
    // `disk_mb` is the size of the whole file. Block 0 of partition 2 is the superblock.
    let least = OTHER_MB + config.record_mb + (1 + needed).div_ceil(BLOCKS_PER_MB);
    if config.disk_mb < least {
        return Err(format!(
            "the disk is too small. With a record of {} MB and these worlds, a share of the pages \
             would hold less than five whole worlds (9.6). \"disk_mb\" must be at least {least}, not {}",
            config.record_mb, config.disk_mb
        ));
    }
    Ok(())
}

/// Bytes that nobody can guess.
fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    let mut source = std::fs::File::open("/dev/urandom").map_err(|e| e.to_string())?;
    std::io::Read::read_exact(&mut source, &mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}

/// Makes `out/disk.img`, and `out/BOOTX64.EFI` with the world sizes in it.
/// `worldsys` is the world kernel; only a disk without a world needs none.
pub fn make(
    config: &Config,
    boot: &Path,
    worldsys: Option<&Path>,
    out: &Path,
) -> Result<String, String> {
    let mut boot_file = read(boot)?;
    put_world_sizes(&mut boot_file, &config.worlds)
        .map_err(|e| format!("{}: {e}", boot.display()))?;
    let kernel = worldsys.map_or(Ok(Vec::new()), read)?;
    let worlds = config.worlds.iter().enumerate();
    let worlds = worlds.map(|(number, world)| first(number, world, &kernel));
    let worlds = worlds.collect::<Result<Vec<Option<First>>, String>>()?;

    let show = |what: &str, path: &Path, e: std::io::Error| {
        format!("cannot {what} {}: {e}", path.display())
    };
    std::fs::create_dir_all(out).map_err(|e| show("make", out, e))?;
    let boot_copy = out.join("BOOTX64.EFI");
    std::fs::write(&boot_copy, &boot_file).map_err(|e| show("write", &boot_copy, e))?;
    // The disk gets its name when it is whole. A tool that stops in the
    // middle must not leave something that looks like a disk.
    let (half, whole) = (out.join("disk.img.half"), out.join("disk.img"));
    let _ = std::fs::remove_file(&whole);
    let code = fill(config, &half, &boot_copy, &worlds).inspect_err(|_| {
        let _ = std::fs::remove_file(&half);
    })?;
    std::fs::rename(&half, &whole).map_err(|e| show("name", &whole, e))?;

    let mut text = format!(
        "{}: {} MB, record {} MB",
        whole.display(),
        config.disk_mb,
        config.record_mb
    );
    for (number, (world, first)) in config.worlds.iter().zip(&worlds).enumerate() {
        let mb = world.pages as u64 / BLOCKS_PER_MB;
        text += &format!("\nworld {number} {:?}: {mb} MB, ", world.name);
        text += &match first {
            None => String::from("nothing of it is on the disk"),
            Some(first) => format!(
                "moment 0 has {} pages, with {} files, folders and links",
                first.memory.filled(),
                first.files
            ),
        };
    }
    let places = config.places.len();
    text += &format!(
        "\n{places} places. All was read back and is right. Record code {}",
        show_code(&code)
    );
    Ok(text)
}

/// Writes the whole disk to the file `half`, and reads it again.
fn fill(
    config: &Config,
    half: &Path,
    boot: &Path,
    worlds: &[Option<First>],
) -> Result<Code, String> {
    let file = disk::make(
        half,
        config.disk_mb,
        [random()?, random()?, random()?],
        boot,
    )?;
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let now = since
        .map_err(|_| "the clock of this computer is before 1970")?
        .as_nanos() as u64;
    let disk_fails = |fail: Fail| match fail {
        Fail::Full => "the record area is too small for the first records".into(),
        other => format!("cannot write partition 2: {other:?}"),
    };
    let machine: [u8; 16] = random()?;
    let record = config.record_mb * BLOCKS_PER_MB;
    let partition = Partition::new(file.try_clone().map_err(|e| e.to_string())?, config.disk_mb);
    let mut history = History::format(partition, machine, random()?, record).map_err(disk_fails)?;

    let mut recs = vec![(
        rec::FORMAT,
        Put::new().raw(&machine).str(TOOL.as_bytes()).done(),
    )];
    for (number, world) in (0u8..).zip(&config.worlds) {
        let body = Put::new().u8(number).u32(world.pages).u8(abi::LEVELS);
        recs.push((rec::WORLD, body.str(world.name.as_bytes()).done()));
    }
    history
        .log(now, abi::WHO_FLOOR, &recs)
        .map_err(disk_fails)?;
    for (number, first) in (0u8..).zip(worlds) {
        let Some(First { memory, regs, .. }) = first else {
            continue;
        };
        let why = rec::WHY_FIRST;
        let saved = history.save(now, number, why, 0, regs, &memory.written, memory, &[], b"");
        saved.map_err(disk_fails)?;
    }
    let rules: Vec<_> = config
        .places
        .iter()
        .map(|place| (rec::RULE, place.rule()))
        .collect();
    let code = history
        .log(now, abi::WHO_FLOOR, &rules)
        .map_err(disk_fails)?;
    check(Partition::new(file, config.disk_mb), worlds)?;
    Ok(code)
}

/// The record code as the strip shows it (9.1).
pub fn show_code(code: &Code) -> String {
    let hex: String = code.start.iter().map(|b| format!("{b:02x}")).collect();
    format!("{}-{hex}", code.no)
}

/// Reads the new disk as a PC would, and compares it with what was wanted.
fn check(partition: Partition, worlds: &[Option<First>]) -> Result<(), String> {
    let wrong =
        |what: String| format!("the new disk is wrong, which is a mistake in this tool: {what}");
    let mut layer = crate::look::Layer::new(partition);
    let opened = History::open(&mut layer);
    let (mut history, _) = opened.map_err(|e| wrong(format!("open: {e:?}")))?;
    for (number, world) in (0u8..).zip(worlds) {
        let Some(world) = world else {
            continue;
        };
        let mut memory = Memory::new(world.memory.count());
        let loaded = history.load(0, number, &mut memory);
        let loaded = loaded.map_err(|e| wrong(format!("world {number}: {e:?}")))?;
        // Page 0 has a new epoch now.
        let same = memory.bytes[PAGE..] == world.memory.bytes[PAGE..] && loaded.regs == world.regs;
        if !same || loaded.moment != 0 {
            return Err(wrong(format!("world {number} comes back with other bytes")));
        }
    }
    Ok(())
}
