//! The first moment of a world: its memory and its registers (contract, 8.1).
//!
//! This is library code without any call to the system, so that the image
//! tool can use it too. It lays a world out like this (bytes from the start
//! of world memory; world page `p` is byte `p * 4096`):
//!
//! ```text
//! page 0              WorldInfo; the rest of the page is zero
//! pages 1 to 255      zero
//! page 256            the world kernel file, each loaded part at its address
//!                     (the file is linked at 4010_0000 = world page 256)
//! then                256 KB of stack; rsp starts at its end
//! then                the seed: SeedHead, the entries, the text of all names,
//!                     then the bytes of each file from a page boundary
//! then                free pages up to the end of the world
//! ```
//!
//! Where the stack lies (8.1): the tool puts the stack right behind the last part of the world kernel file,
//! from a page boundary, and the seed begins where the stack ends. So a world
//! kernel needs no symbol for its stack and no other world kernel (testworld)
//! needs to know ours.
//!
//! How a path of the seed looks (8.1): the full path from the root with a leading `/`, no `/` at
//! the end, no entry for the root folder itself. Entries are sorted by path,
//! so a folder always comes before what is in it. `mode` holds the rights
//! only (the low 12 bits); `kind` says what it is. For a folder or a link,
//! and for an empty file, `data_page` and `data_len` are 0.
//!
//! One file is not from the seed folder: `/boot/world.map` (contract, 8.3),
//! which lists `offset size name` for every function of the world kernel.
//! It is made here from the symbols of the world kernel file. `offset` is the
//! byte in `/dev/world`, in decimal, like `size`.

use abi::{
    ABI, FCW_START, MXCSR_START, SEED_FILE, SEED_FOLDER, SEED_LINK, WBASE, WORLD_MAGIC,
    WORLD_STACK, WORLDSYS_PAGE, WorldRegs,
};

pub const PAGE: u64 = 4096;

/// One file, folder or link of the seed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// From the root, with a leading `/`, for example `/bin/busybox`.
    pub path: Vec<u8>,
    /// The rights, for example 0o755.
    pub mode: u16,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    File(Vec<u8>),
    /// Where the link points.
    Link(Vec<u8>),
}

/// Where the parts of a first moment lie. Bytes count from the start of world memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Address of the first instruction, as the world kernel sees it.
    pub entry: u64,
    /// End of the world kernel file in memory, rounded up to a page.
    pub image_end: u64,
    /// End of the stack: the first rsp, as a byte offset.
    pub stack_end: u64,
    /// `WorldInfo.seed` and `WorldInfo.seed_len`.
    pub seed: u64,
    pub seed_len: u64,
    /// The first page that nothing uses.
    pub free_page: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Fault {
    /// The world kernel file is not what 8.1 and 14.4 describe.
    BadFile(&'static str),
    /// The world is too small: it needs at least this many pages.
    TooSmall(u64),
    /// A path of the seed is not usable; the text says why.
    BadPath(String),
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Fault::BadFile(why) => write!(f, "the world kernel file is not usable: {why}"),
            Fault::TooSmall(pages) => {
                write!(f, "the world is too small: it needs at least {pages} pages")
            }
            Fault::BadPath(why) => write!(f, "a path of the seed is not usable: {why}"),
        }
    }
}

/// Where the bytes of the first moment go. Every byte that is never put is zero.
pub trait Sink {
    fn put(&mut self, at: u64, bytes: &[u8]);
}

impl Sink for [u8] {
    fn put(&mut self, at: u64, bytes: &[u8]) {
        let at = at as usize;
        self[at..at + bytes.len()].copy_from_slice(bytes);
    }
}

impl Sink for Vec<u8> {
    fn put(&mut self, at: u64, bytes: &[u8]) {
        self.as_mut_slice().put(at, bytes);
    }
}

/// One part of an ELF file that is loaded into memory.
struct Part {
    vaddr: u64,
    offset: u64,
    in_file: u64,
    in_memory: u64,
}

struct Elf<'a> {
    bytes: &'a [u8],
    entry: u64,
    parts: Vec<Part>,
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

impl<'a> Elf<'a> {
    fn read(bytes: &'a [u8]) -> Result<Elf<'a>, Fault> {
        let cut = Fault::BadFile("it is cut off");
        if bytes.len() < 64 || &bytes[..4] != b"\x7fELF" || bytes[4] != 2 || bytes[5] != 1 {
            return Err(Fault::BadFile("it is not a 64-bit little-endian ELF file"));
        }
        if u16_at(bytes, 16) != Some(2) {
            return Err(Fault::BadFile("it is not linked at a fixed address"));
        }
        if u16_at(bytes, 18) != Some(62) {
            return Err(Fault::BadFile("it is not for x86-64"));
        }
        let entry = u64_at(bytes, 24).ok_or(cut)?;
        let table = u64_at(bytes, 32).ok_or(Fault::BadFile("it is cut off"))? as usize;
        let size = u16_at(bytes, 54).ok_or(Fault::BadFile("it is cut off"))? as usize;
        let count = u16_at(bytes, 56).ok_or(Fault::BadFile("it is cut off"))? as usize;
        let mut parts = Vec::new();
        for i in 0..count {
            let at = table + i * size;
            let field = |o: usize| {
                u64_at(bytes, at + o).ok_or(Fault::BadFile("its table of parts is cut off"))
            };
            if u32_at(bytes, at) != Some(1) {
                continue; // not a part that is loaded
            }
            let part = Part {
                offset: field(8)?,
                vaddr: field(16)?,
                in_file: field(32)?,
                in_memory: field(40)?,
            };
            if part.in_memory == 0 {
                continue;
            }
            if part.in_file > part.in_memory
                || part
                    .offset
                    .checked_add(part.in_file)
                    .is_none_or(|end| end > bytes.len() as u64)
            {
                return Err(Fault::BadFile("a part does not lie inside the file"));
            }
            parts.push(part);
        }
        if parts.is_empty() {
            return Err(Fault::BadFile("it has no part to load"));
        }
        Ok(Elf {
            bytes,
            entry,
            parts,
        })
    }

    /// `offset size name` for every function, sorted by offset (contract, 8.3).
    fn map_text(&self) -> Vec<u8> {
        let b = self.bytes;
        let mut found: Vec<(u64, u64, &[u8])> = Vec::new();
        let (Some(table), Some(size), Some(count)) = (u64_at(b, 40), u16_at(b, 58), u16_at(b, 60))
        else {
            return Vec::new();
        };
        let section = |i: usize| -> Option<(u32, u64, u64, u32, u64)> {
            let at = table as usize + i * size as usize;
            // type, offset, size, link, size of one entry
            Some((
                u32_at(b, at + 4)?,
                u64_at(b, at + 24)?,
                u64_at(b, at + 32)?,
                u32_at(b, at + 40)?,
                u64_at(b, at + 56)?,
            ))
        };
        for i in 0..count as usize {
            let Some((kind, offset, len, link, each)) = section(i) else {
                break;
            };
            if kind != 2 || each < 24 {
                continue; // not a table of symbols
            }
            let Some((_, names, names_len, _, _)) = section(link as usize) else {
                continue;
            };
            let Some(names) = b.get(names as usize..(names + names_len) as usize) else {
                continue;
            };
            for n in 0..len / each {
                let at = (offset + n * each) as usize;
                let (Some(name), Some(info), Some(value), Some(size)) = (
                    u32_at(b, at),
                    b.get(at + 4),
                    u64_at(b, at + 8),
                    u64_at(b, at + 16),
                ) else {
                    break;
                };
                if info & 0xF != 2 || size == 0 || value < WBASE {
                    continue; // not a function
                }
                let Some(rest) = names.get(name as usize..) else {
                    continue;
                };
                let name = &rest[..rest.iter().position(|&c| c == 0).unwrap_or(rest.len())];
                if !name.is_empty() {
                    found.push((value - WBASE, size, name));
                }
            }
        }
        found.sort();
        found.dedup();
        let mut text = Vec::new();
        for (offset, size, name) in found {
            text.extend_from_slice(format!("{offset} {size} ").as_bytes());
            text.extend_from_slice(name);
            text.push(b'\n');
        }
        text
    }
}

fn up(v: u64) -> u64 {
    v.div_ceil(PAGE) * PAGE
}

fn check_path(path: &[u8]) -> Result<(), Fault> {
    let shown = String::from_utf8_lossy(path).into_owned();
    if path.first() != Some(&b'/') || path.len() < 2 || path.last() == Some(&b'/') {
        return Err(Fault::BadPath(format!(
            "{shown:?} must start with / and name something"
        )));
    }
    for name in path[1..].split(|&c| c == b'/') {
        if name.is_empty() || name == b"." || name == b".." || name.contains(&0) || name.len() > 255
        {
            return Err(Fault::BadPath(format!(
                "{shown:?} has a part that is not a plain name"
            )));
        }
    }
    Ok(())
}

/// The seed entries as they are written: the given ones, `/boot` and
/// `/boot/world.map`, sorted by path, each folder before what is in it.
fn all_entries(files: &[Entry], map: Vec<u8>) -> Result<Vec<Entry>, Fault> {
    let mut all: Vec<Entry> = files
        .iter()
        .filter(|e| e.path != b"/boot/world.map")
        .cloned()
        .collect();
    if !all.iter().any(|e| e.path == b"/boot") {
        all.push(Entry {
            path: b"/boot".to_vec(),
            mode: 0o755,
            kind: Kind::Folder,
        });
    }
    all.push(Entry {
        path: b"/boot/world.map".to_vec(),
        mode: 0o644,
        kind: Kind::File(map),
    });
    // Sorting the parts of a path one by one puts /a/b before /a.b, and a folder before its files.
    all.sort_by(|a, b| {
        a.path
            .split(|&c| c == b'/')
            .cmp(b.path.split(|&c| c == b'/'))
    });
    for pair in all.windows(2) {
        if pair[0].path == pair[1].path {
            return Err(Fault::BadPath(format!(
                "{:?} is there twice",
                String::from_utf8_lossy(&pair[0].path)
            )));
        }
    }
    for e in &all {
        check_path(&e.path)?;
        if let Some(cut) = e
            .path
            .iter()
            .rposition(|&c| c == b'/')
            .filter(|&cut| cut > 0)
        {
            let parent = &e.path[..cut];
            if !all
                .iter()
                .any(|p| p.path == parent && p.kind == Kind::Folder)
            {
                return Err(Fault::BadPath(format!(
                    "{:?} lies in a folder that the seed does not have",
                    String::from_utf8_lossy(&e.path)
                )));
            }
        }
    }
    Ok(all)
}

/// Writes the first moment of a world into `out` and gives its registers.
///
/// - `pages`: the size of the world in pages.
/// - `wire`: the world's wire to the door (`abi::W_WORLD` + its number).
/// - `name`: up to 32 bytes; longer names are cut.
/// - `worldsys`: the world kernel file as the compiler wrote it.
/// - `files`: the seed, for example from `tree::read_folder`.
/// - `out`: world memory, all zero before the call.
pub fn first_moment(
    pages: u32,
    wire: u32,
    name: &[u8],
    worldsys: &[u8],
    files: &[Entry],
    out: &mut (impl Sink + ?Sized),
) -> Result<(WorldRegs, Plan), Fault> {
    let elf = Elf::read(worldsys)?;
    let base = WBASE + WORLDSYS_PAGE as u64 * PAGE;
    let world_end = WBASE + pages as u64 * PAGE;
    let start = elf.parts.iter().map(|p| p.vaddr).min().unwrap_or(0);
    if start != base {
        return Err(Fault::BadFile("it is not linked at 4010_0000"));
    }
    let mut image_end = base;
    for p in &elf.parts {
        let end = p
            .vaddr
            .checked_add(p.in_memory)
            .ok_or(Fault::BadFile("a part is too long"))?;
        if p.vaddr < base {
            return Err(Fault::BadFile("a part lies below 4010_0000"));
        }
        image_end = image_end.max(end);
    }
    if !elf
        .parts
        .iter()
        .any(|p| p.vaddr <= elf.entry && elf.entry < p.vaddr + p.in_memory)
    {
        return Err(Fault::BadFile("its entry lies in none of its parts"));
    }
    let image_end = up(image_end - WBASE);
    let stack_end = image_end + WORLD_STACK;

    // The seed: head, entries, names; then the files, each from a page boundary.
    let all = all_entries(files, elf.map_text())?;
    let seed = stack_end;
    let names_at = 16 + 32 * all.len() as u64;
    let mut names: Vec<u8> = Vec::new();
    let mut table: Vec<u8> = Vec::new();
    let place = |text: &[u8], names: &mut Vec<u8>| -> (u32, u32) {
        let at = names_at + names.len() as u64;
        names.extend_from_slice(text);
        (at as u32, text.len() as u32)
    };
    let names_len: u64 = all
        .iter()
        .map(|e| {
            e.path.len()
                + if let Kind::Link(to) = &e.kind {
                    to.len()
                } else {
                    0
                }
        })
        .sum::<usize>() as u64;
    let mut page = up(seed + names_at + names_len) / PAGE;
    let mut data: Vec<(u64, &[u8])> = Vec::new();
    for e in &all {
        let (path, path_len) = place(&e.path, &mut names);
        let (kind, link, link_len, data_page, data_len) = match &e.kind {
            Kind::Folder => (SEED_FOLDER, 0, 0, 0, 0),
            Kind::Link(to) => {
                let (link, link_len) = place(to, &mut names);
                (SEED_LINK, link, link_len, 0, 0)
            }
            Kind::File(bytes) if bytes.is_empty() => (SEED_FILE, 0, 0, 0, 0),
            Kind::File(bytes) => {
                let at = page;
                data.push((at * PAGE, bytes));
                page += (bytes.len() as u64).div_ceil(PAGE);
                (SEED_FILE, 0, 0, at, bytes.len() as u64)
            }
        };
        if data_page > u32::MAX as u64 {
            return Err(Fault::TooSmall(page));
        }
        table.extend_from_slice(&kind.to_le_bytes());
        table.extend_from_slice(&(e.mode & 0o7777).to_le_bytes());
        for v in [path, path_len, link, link_len, data_page as u32] {
            table.extend_from_slice(&v.to_le_bytes());
        }
        table.extend_from_slice(&data_len.to_le_bytes());
    }
    debug_assert_eq!(names.len() as u64, names_len);
    let seed_len = page * PAGE - seed;
    if page > pages as u64 || WBASE + page * PAGE > world_end {
        return Err(Fault::TooSmall(page));
    }

    // Now write. First the world kernel file.
    for p in &elf.parts {
        out.put(
            p.vaddr - WBASE,
            &elf.bytes[p.offset as usize..(p.offset + p.in_file) as usize],
        );
    }
    // SeedHead { count, strings, strings_len, zero }.
    let mut head = Vec::new();
    for v in [all.len() as u32, names_at as u32, names.len() as u32, 0] {
        head.extend_from_slice(&v.to_le_bytes());
    }
    out.put(seed, &head);
    out.put(seed + 16, &table);
    out.put(seed + names_at, &names);
    for (at, bytes) in data {
        out.put(at, bytes);
    }
    // WorldInfo at the start of page 0.
    let mut info = Vec::new();
    info.extend_from_slice(&WORLD_MAGIC);
    info.extend_from_slice(&ABI.to_le_bytes());
    info.extend_from_slice(&pages.to_le_bytes());
    info.extend_from_slice(&0u64.to_le_bytes()); // epoch
    info.extend_from_slice(&0u32.to_le_bytes()); // moment
    info.extend_from_slice(&wire.to_le_bytes());
    info.extend_from_slice(&seed.to_le_bytes());
    info.extend_from_slice(&seed_len.to_le_bytes());
    let mut name32 = [0u8; 32];
    let n = name.len().min(32);
    name32[..n].copy_from_slice(&name[..n]);
    info.extend_from_slice(&name32);
    debug_assert_eq!(info.len(), size_of::<abi::WorldInfo>());
    out.put(0, &info);

    // Registers: rip = entry, rsp = end of the stack, FCW 0x37F, MXCSR 0x1F80, all others 0.
    let mut regs = WorldRegs {
        gpr: [0; 16],
        rip: elf.entry,
        rflags: 0,
        fs_base: 0,
        gs_base: 0,
        fx: [0; 512],
    };
    regs.gpr[7] = WBASE + stack_end;
    regs.fx[0..2].copy_from_slice(&FCW_START.to_le_bytes());
    regs.fx[24..28].copy_from_slice(&MXCSR_START.to_le_bytes());
    let plan = Plan {
        entry: elf.entry,
        image_end,
        stack_end,
        seed,
        seed_len,
        free_page: page as u32,
    };
    Ok((regs, plan))
}

/// A small ELF file for tests: one loaded part at 4010_0000 with `code`,
/// `bss` more bytes of memory after it, and one function symbol per name.
pub fn test_elf(code: &[u8], bss: u64, functions: &[(&str, u64, u64)]) -> Vec<u8> {
    let base = WBASE + WORLDSYS_PAGE as u64 * PAGE;
    let mut f = vec![0u8; 0x1000];
    f[..4].copy_from_slice(b"\x7fELF");
    f[4] = 2;
    f[5] = 1;
    f[6] = 1;
    f[16..18].copy_from_slice(&2u16.to_le_bytes());
    f[18..20].copy_from_slice(&62u16.to_le_bytes());
    f[24..32].copy_from_slice(&base.to_le_bytes()); // entry
    f[32..40].copy_from_slice(&64u64.to_le_bytes()); // table of parts
    f[54..56].copy_from_slice(&56u16.to_le_bytes());
    f[56..58].copy_from_slice(&1u16.to_le_bytes());
    // The one part.
    let p = 64;
    f[p..p + 4].copy_from_slice(&1u32.to_le_bytes());
    f[p + 4..p + 8].copy_from_slice(&7u32.to_le_bytes());
    f[p + 8..p + 16].copy_from_slice(&0x1000u64.to_le_bytes());
    f[p + 16..p + 24].copy_from_slice(&base.to_le_bytes());
    f[p + 32..p + 40].copy_from_slice(&(code.len() as u64).to_le_bytes());
    f[p + 40..p + 48].copy_from_slice(&(code.len() as u64 + bss).to_le_bytes());
    f.extend_from_slice(code);
    // Symbols and their names.
    let mut names = vec![0u8];
    let mut symbols = vec![0u8; 24];
    for (name, value, size) in functions {
        symbols.extend_from_slice(&(names.len() as u32).to_le_bytes());
        symbols.extend_from_slice(&[0x12, 0, 1, 0]); // a global function in section 1
        symbols.extend_from_slice(&value.to_le_bytes());
        symbols.extend_from_slice(&size.to_le_bytes());
        names.extend_from_slice(name.as_bytes());
        names.push(0);
    }
    let symbols_at = f.len() as u64;
    f.extend_from_slice(&symbols);
    let names_at = f.len() as u64;
    f.extend_from_slice(&names);
    // Three sections: none, the symbols, their names.
    let sections_at = f.len() as u64;
    let mut section = |kind: u32, offset: u64, size: u64, link: u32, each: u64| {
        let mut s = vec![0u8; 64];
        s[4..8].copy_from_slice(&kind.to_le_bytes());
        s[24..32].copy_from_slice(&offset.to_le_bytes());
        s[32..40].copy_from_slice(&size.to_le_bytes());
        s[40..44].copy_from_slice(&link.to_le_bytes());
        s[56..64].copy_from_slice(&each.to_le_bytes());
        f.extend_from_slice(&s);
    };
    section(0, 0, 0, 0, 0);
    section(2, symbols_at, symbols.len() as u64, 2, 24);
    section(3, names_at, names.len() as u64, 0, 0);
    f[40..48].copy_from_slice(&sections_at.to_le_bytes());
    f[58..60].copy_from_slice(&64u16.to_le_bytes());
    f[60..62].copy_from_slice(&3u16.to_le_bytes());
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use abi::{SeedEntry, SeedHead, WorldInfo};

    fn file(path: &str, bytes: &[u8]) -> Entry {
        Entry {
            path: path.as_bytes().to_vec(),
            mode: 0o644,
            kind: Kind::File(bytes.to_vec()),
        }
    }

    fn folder(path: &str, mode: u16) -> Entry {
        Entry {
            path: path.as_bytes().to_vec(),
            mode,
            kind: Kind::Folder,
        }
    }

    fn link(path: &str, to: &str) -> Entry {
        Entry {
            path: path.as_bytes().to_vec(),
            mode: 0o777,
            kind: Kind::Link(to.as_bytes().to_vec()),
        }
    }

    fn sample() -> Vec<Entry> {
        vec![
            folder("/tmp", 0o1777),
            folder("/bin", 0o755),
            file("/bin/busybox", &vec![0xBB; 9000]),
            link("/bin/sh", "/bin/busybox"),
            folder("/etc", 0o755),
            file("/etc/empty", b""),
            file("/etc/passwd", b"root:x:0:0:root:/root:/bin/sh\n"),
        ]
    }

    /// Reads a structure of the contract out of world memory.
    fn at<T>(mem: &[u8], offset: u64) -> T {
        assert!(offset as usize + size_of::<T>() <= mem.len());
        unsafe { std::ptr::read_unaligned(mem.as_ptr().add(offset as usize) as *const T) }
    }

    const PAGES: u32 = 1024; // 4 MB

    fn build(files: &[Entry]) -> (Vec<u8>, WorldRegs, Plan) {
        let elf = test_elf(
            &[0x90; 5000],
            3000,
            &[
                ("uname_major", WBASE + 0x10_0010, 11),
                ("start", WBASE + 0x10_0000, 16),
            ],
        );
        let mut mem = vec![0u8; PAGES as usize * 4096];
        let (regs, plan) = first_moment(PAGES, 3, b"world 0", &elf, files, &mut mem).unwrap();
        (mem, regs, plan)
    }

    #[test]
    fn page_0_starts_with_world_info_and_pages_1_to_255_are_zero() {
        let (mem, _, plan) = build(&sample());
        let info: WorldInfo = at(&mem, 0);
        assert_eq!(&info.magic, b"PILOTWLD");
        assert_eq!(
            (info.abi, info.pages, info.epoch, info.moment, info.wire),
            (1, PAGES, 0, 0, 3)
        );
        assert_eq!((info.seed, info.seed_len), (plan.seed, plan.seed_len));
        assert_eq!(&info.name[..8], b"world 0\0");
        assert!(
            mem[size_of::<WorldInfo>()..256 * 4096]
                .iter()
                .all(|&b| b == 0)
        );
    }

    #[test]
    fn the_world_kernel_lies_at_page_256_and_the_stack_follows_it() {
        let (mem, regs, plan) = build(&sample());
        assert_eq!(&mem[256 * 4096..256 * 4096 + 5000], &[0x90; 5000][..]);
        // 5,000 bytes of file and 3,000 more of memory: two pages.
        assert_eq!(plan.image_end, 258 * 4096);
        assert_eq!(plan.stack_end, 258 * 4096 + 256 * 1024);
        assert_eq!(plan.seed, plan.stack_end);
        assert!(
            mem[(256 * 4096 + 5000)..plan.stack_end as usize]
                .iter()
                .all(|&b| b == 0),
            "the rest and the stack are zero"
        );
        assert_eq!(regs.rip, 0x4010_0000);
        assert_eq!(regs.gpr[7], WBASE + plan.stack_end);
        assert_eq!(regs.gpr[7] % 16, 0);
    }

    #[test]
    fn the_first_registers_are_those_of_8_1() {
        let (_, regs, _) = build(&sample());
        for (i, v) in regs.gpr.iter().enumerate() {
            assert!(i == 7 || *v == 0, "register {i} must be 0");
        }
        assert_eq!((regs.rflags, regs.fs_base, regs.gs_base), (0, 0, 0));
        assert_eq!(u16::from_le_bytes([regs.fx[0], regs.fx[1]]), 0x37F);
        assert_eq!(
            u32::from_le_bytes(regs.fx[24..28].try_into().unwrap()),
            0x1F80
        );
        let mut rest = regs.fx;
        rest[0..2].fill(0);
        rest[24..28].fill(0);
        assert!(rest.iter().all(|&b| b == 0));
    }

    /// Reads the seed back the way a world kernel does.
    fn read_seed(mem: &[u8]) -> Vec<(String, u16, u16, String, Vec<u8>)> {
        let info: WorldInfo = at(mem, 0);
        let head: SeedHead = at(mem, info.seed);
        assert_eq!(head.zero, 0);
        assert_eq!(head.strings as u64, 16 + 32 * head.count as u64);
        let text = |offset: u32, len: u32| {
            let from = (info.seed + offset as u64) as usize;
            assert!(
                len == 0
                    || (offset >= head.strings && offset + len <= head.strings + head.strings_len)
            );
            String::from_utf8(mem[from..from + len as usize].to_vec()).unwrap()
        };
        (0..head.count as u64)
            .map(|i| {
                let e: SeedEntry = at(mem, info.seed + 16 + 32 * i);
                let bytes = mem[e.data_page as usize * 4096
                    ..e.data_page as usize * 4096 + e.data_len as usize]
                    .to_vec();
                if e.data_len > 0 {
                    assert!(
                        e.data_page as u64 * 4096 >= info.seed
                            && (e.data_page as u64 * 4096 + e.data_len)
                                <= info.seed + info.seed_len
                    );
                }
                (
                    text(e.path, e.path_len),
                    e.kind,
                    e.mode,
                    text(e.link, e.link_len),
                    bytes,
                )
            })
            .collect()
    }

    #[test]
    fn the_seed_reads_back_entry_by_entry() {
        let (mem, _, plan) = build(&sample());
        let seed = read_seed(&mem);
        let paths: Vec<&str> = seed.iter().map(|e| e.0.as_str()).collect();
        assert_eq!(
            paths,
            [
                "/bin",
                "/bin/busybox",
                "/bin/sh",
                "/boot",
                "/boot/world.map",
                "/etc",
                "/etc/empty",
                "/etc/passwd",
                "/tmp"
            ]
        );
        let find = |p: &str| seed.iter().find(|e| e.0 == p).unwrap();
        assert_eq!((find("/tmp").1, find("/tmp").2), (SEED_FOLDER, 0o1777));
        assert_eq!(
            (find("/bin/sh").1, find("/bin/sh").3.as_str()),
            (SEED_LINK, "/bin/busybox")
        );
        assert_eq!(
            (find("/bin/busybox").1, &find("/bin/busybox").4),
            (SEED_FILE, &vec![0xBB; 9000])
        );
        assert_eq!(find("/etc/passwd").4, b"root:x:0:0:root:/root:/bin/sh\n");
        assert_eq!(find("/etc/empty").4, b"");
        // Files start at page boundaries and do not share a page.
        let info: WorldInfo = at(&mem, 0);
        let mut used = Vec::new();
        for i in 0..seed.len() as u64 {
            let e: SeedEntry = at(&mem, info.seed + 16 + 32 * i);
            if e.data_len > 0 {
                used.push((
                    e.data_page as u64,
                    (e.data_page as u64 * 4096 + e.data_len).div_ceil(4096),
                ));
            } else {
                assert_eq!(e.data_page, 0);
            }
        }
        used.sort();
        for pair in used.windows(2) {
            assert!(pair[0].1 <= pair[1].0, "two files share a page");
        }
        assert_eq!(used.last().unwrap().1, plan.free_page as u64);
        assert_eq!(plan.seed + plan.seed_len, plan.free_page as u64 * 4096);
        assert!(
            mem[plan.free_page as usize * 4096..]
                .iter()
                .all(|&b| b == 0),
            "everything after the seed is zero"
        );
    }

    #[test]
    fn world_map_lists_the_functions_by_offset() {
        let (mem, _, _) = build(&sample());
        let seed = read_seed(&mem);
        let map = &seed.iter().find(|e| e.0 == "/boot/world.map").unwrap().4;
        assert_eq!(
            String::from_utf8_lossy(map),
            "1048576 16 start\n1048592 11 uname_major\n"
        );
    }

    #[test]
    fn a_world_that_is_too_small_is_refused_and_says_how_much_is_needed() {
        let elf = test_elf(&[0x90; 16], 0, &[]);
        let mut mem = vec![0u8; 300 * 4096];
        let got = first_moment(300, 3, b"w", &elf, &sample(), &mut mem);
        let Err(Fault::TooSmall(need)) = got else {
            panic!("{:?}", got.map(|g| g.1))
        };
        assert!(need > 300);
        let mut mem = vec![0u8; need as usize * 4096];
        assert!(
            first_moment(need as u32, 3, b"w", &elf, &sample(), &mut mem).is_ok(),
            "exactly enough pages work"
        );
    }

    #[test]
    fn bad_world_kernel_files_are_refused() {
        let mut mem = vec![0u8; PAGES as usize * 4096];
        let mut go = |elf: &[u8]| first_moment(PAGES, 3, b"w", elf, &[], &mut mem).map(|_| ());
        assert!(matches!(
            go(b"not an elf file at all, but long enough to hold a head, yes, long enough"),
            Err(Fault::BadFile(_))
        ));
        let good = test_elf(&[0x90; 16], 0, &[]);
        assert_eq!(go(&good), Ok(()));
        let mut moved = good.clone();
        moved[64 + 16..64 + 24].copy_from_slice(&0x4020_0000u64.to_le_bytes());
        assert_eq!(
            go(&moved),
            Err(Fault::BadFile("it is not linked at 4010_0000"))
        );
        let mut pie = good.clone();
        pie[16] = 3;
        assert!(matches!(go(&pie), Err(Fault::BadFile(_))));
        let mut cut = good.clone();
        cut.truncate(0x1000 + 8);
        assert!(matches!(go(&cut), Err(Fault::BadFile(_))));
        let mut entry = good.clone();
        entry[24..32].copy_from_slice(&0x4000_0000u64.to_le_bytes());
        assert!(matches!(go(&entry), Err(Fault::BadFile(_))));
    }

    #[test]
    fn bad_paths_are_refused() {
        let elf = test_elf(&[0x90; 16], 0, &[]);
        let mut mem = vec![0u8; PAGES as usize * 4096];
        let mut go =
            |files: &[Entry]| first_moment(PAGES, 3, b"w", &elf, files, &mut mem).map(|_| ());
        assert!(
            matches!(go(&[file("etc", b"")]), Err(Fault::BadPath(_))),
            "no leading /"
        );
        assert!(matches!(
            go(&[file("/a/../b", b"")]),
            Err(Fault::BadPath(_))
        ));
        assert!(
            matches!(go(&[file("/a/b", b"")]), Err(Fault::BadPath(_))),
            "the folder /a is missing"
        );
        assert!(
            matches!(
                go(&[folder("/a", 0o755), folder("/a", 0o700)]),
                Err(Fault::BadPath(_))
            ),
            "twice"
        );
        assert_eq!(go(&[folder("/a", 0o755), file("/a/b", b"x")]), Ok(()));
    }

    #[test]
    fn a_folder_comes_before_its_files_even_with_odd_names() {
        // "/a.b" sorts before "/a/b" byte by byte; the parts of the path decide instead.
        let (mem, _, _) = build(&[
            folder("/a", 0o755),
            file("/a/b", b"1"),
            file("/a.b", b"2"),
            folder("/a/c", 0o755),
            file("/a/c/d", b"3"),
        ]);
        let paths: Vec<String> = read_seed(&mem).into_iter().map(|e| e.0).collect();
        assert_eq!(
            paths,
            [
                "/a",
                "/a/b",
                "/a/c",
                "/a/c/d",
                "/a.b",
                "/boot",
                "/boot/world.map"
            ]
        );
    }

    #[test]
    fn the_same_input_gives_the_same_bytes() {
        let (a, _, _) = build(&sample());
        let mut shuffled = sample();
        shuffled.reverse();
        let (b, _, _) = build(&shuffled);
        assert!(a == b, "the order of the input must not matter");
    }
}
