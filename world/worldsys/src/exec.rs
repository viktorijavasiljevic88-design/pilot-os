//! exec.rs: loads a program: ELF files, `#!` scripts, the start values.
//!
//! Owner: agent A (with mem.rs).
//!
//! `load` builds a whole new memory for a program and says where it starts.
//! It changes nothing else, so a load that fails leaves the calling process
//! as it was. proc.rs then swaps the memory in (see `proc::sys_execve`).
//!
//! The file is not copied: each loaded part of the program is an area that is
//! backed by the open file, and the pages of the file are used in place
//! (contract, 8.1). Only the page where the data of the file ends and the
//! zeroed memory begins is copied, because its rest must be zero.
//!
//! Start values (contract, 8.5): no `AT_SYSINFO_EHDR`, so clock calls are
//! real calls; `AT_HWCAP2` = 0, so programs set their thread pointer with
//! `arch_prctl`.
//!
//! Thin in this slice: every program gets the same addresses (no random
//! placing), and a stack that may not run code.

use crate::files::{self, Fs, Kind};
use crate::linux::*;
use crate::mem::{self, Memory, PAGE, STACK_ROOM, STACK_TOP};
use crate::{Errno, OpenId, World};
use alloc::vec;
use alloc::vec::Vec;

/// A program ready to start.
pub struct Image {
    /// Its memory, in a space of its own. Not in the table yet: `mem::add` puts it there.
    pub memory: Memory,
    /// The first instruction and the first stack pointer.
    pub rip: u64,
    pub rsp: u64,
    /// The full path of the program file (for /proc/PID/exe).
    pub exe: Vec<u8>,
}

/// Where a program that can lie anywhere (a "PIE") is put, and where its loader goes.
const PIE_BASE: u64 = 0x5555_5555_4000;
const LOADER_BASE: u64 = STACK_TOP - STACK_ROOM - 0x0800_0000;
/// The words of a program and its environment may take this much together.
const WORDS_MOST: usize = 2 * 1024 * 1024;

enum Stop {
    Fail(Errno),
    /// The file starts with `#!`: run this program instead, with this word before the path.
    Script(Vec<u8>, Option<Vec<u8>>),
}

impl From<Errno> for Stop {
    fn from(e: Errno) -> Stop {
        Stop::Fail(e)
    }
}

/// Loads the program at `path` with its words `argv` and its environment `envp`.
pub fn load(
    w: &mut World,
    fs: &Fs,
    path: &[u8],
    argv: &[Vec<u8>],
    envp: &[Vec<u8>],
) -> Result<Image, Errno> {
    if argv.iter().chain(envp).map(|s| s.len() + 9).sum::<usize>() > WORDS_MOST {
        return Err(E2BIG);
    }
    let mut path = path.to_vec();
    let mut argv = argv.to_vec();
    // A script may name a script, a few times.
    for _ in 0..5 {
        let ino = w.files.walk(fs.cwd, &path, true)?;
        let node = w.files.node(ino)?;
        match node.kind {
            Kind::File { .. } if node.mode & 0o111 != 0 => {}
            Kind::Folder(_) => return Err(EISDIR),
            _ => return Err(EACCES),
        }
        let exe = w.files.path_of(ino);
        let open = files::open_node(w, ino, O_RDONLY)?;
        let loaded = load_open(w, open, &path, &argv, envp);
        // The areas of the new memory hold the file now.
        files::release(w, open);
        match loaded {
            Ok((memory, rip, rsp)) => {
                return Ok(Image {
                    memory,
                    rip,
                    rsp,
                    exe,
                });
            }
            Err(Stop::Fail(e)) => return Err(e),
            Err(Stop::Script(program, word)) => {
                let mut words = vec![program.clone()];
                words.extend(word);
                words.push(path);
                words.extend(argv.into_iter().skip(1));
                argv = words;
                path = program;
            }
        }
    }
    Err(ELOOP)
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

/// Reads exactly `len` bytes of an open file from `at`. ENOEXEC if the file is shorter.
fn read_exact(w: &mut World, open: OpenId, at: u64, len: usize) -> Result<Vec<u8>, Errno> {
    let mut bytes = vec![0; len];
    match files::read(w, open, Some(at), &mut bytes) {
        crate::Io::Done(n) if n == len => Ok(bytes),
        _ => Err(ENOEXEC),
    }
}

/// What the head of an ELF file says.
struct Elf {
    entry: u64,
    /// The table of parts: (type, flags, offset, address, bytes in the file, bytes in memory).
    parts: Vec<(u32, u32, u64, u64, u64, u64)>,
    table_at: u64,
    /// True if the program can lie anywhere.
    anywhere: bool,
}

fn read_elf(w: &mut World, open: OpenId) -> Result<Elf, Errno> {
    let head = read_exact(w, open, 0, 64)?;
    let good = &head[..4] == b"\x7fELF" && head[4] == 2 && head[5] == 1 && u16_at(&head, 18) == 62;
    let kind = u16_at(&head, 16);
    if !good || (kind != 2 && kind != 3) || u16_at(&head, 54) != 56 {
        return Err(ENOEXEC);
    }
    let (table_at, count) = (u64_at(&head, 32), u16_at(&head, 56) as usize);
    if count == 0 || count > 64 {
        return Err(ENOEXEC);
    }
    let table = read_exact(w, open, table_at, count * 56)?;
    let parts = table
        .chunks_exact(56)
        .map(|p| {
            (
                u32_at(p, 0),
                u32_at(p, 4),
                u64_at(p, 8),
                u64_at(p, 16),
                u64_at(p, 32),
                u64_at(p, 40),
            )
        })
        .collect();
    Ok(Elf {
        entry: u64_at(&head, 24),
        parts,
        table_at,
        anywhere: kind == 3,
    })
}

/// Puts the loaded parts of an ELF file into a memory, moved by `base`.
/// Gives the lowest and the highest address used.
fn map_parts(
    w: &mut World,
    m: &mut Memory,
    open: OpenId,
    elf: &Elf,
    base: u64,
) -> Result<(u64, u64), Errno> {
    let (mut low, mut high) = (u64::MAX, 0);
    for &(kind, flags, offset, address, in_file, in_memory) in &elf.parts {
        if kind != 1 || in_memory == 0 {
            continue; // not a part to load
        }
        if in_file > in_memory || address % PAGE != offset % PAGE {
            return Err(ENOEXEC);
        }
        let start = base.checked_add(address).ok_or(ENOEXEC)?;
        let end = start
            .checked_add(in_memory)
            .filter(|&end| end <= STACK_TOP - STACK_ROOM)
            .ok_or(ENOEXEC)?;
        let mut prot = 0;
        for (bit, right) in [(4, PROT_READ), (2, PROT_WRITE), (1, PROT_EXEC)] {
            if flags & bit != 0 {
                prot |= right;
            }
        }
        let first = start / PAGE * PAGE;
        let file_end = start + in_file;
        let file_pages_end = file_end.div_ceil(PAGE) * PAGE;
        if in_file > 0 {
            m.map(
                w,
                first,
                file_pages_end - first,
                prot,
                MAP_PRIVATE | MAP_FIXED,
                Some((open, offset - (start - first))),
            )?;
        }
        let memory_end = end.div_ceil(PAGE) * PAGE;
        if in_memory > in_file {
            // Memory behind the data of the file must be zero.
            if file_end < file_pages_end && in_file > 0 {
                let zeros = vec![0u8; (file_pages_end - file_end) as usize];
                m.put_as(w, file_end, &zeros, true)?;
            }
            let from = if in_file > 0 { file_pages_end } else { first };
            if memory_end > from {
                m.map(
                    w,
                    from,
                    memory_end - from,
                    prot,
                    MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED,
                    None,
                )?;
            }
        }
        low = low.min(first);
        high = high.max(memory_end);
    }
    if high == 0 {
        Err(ENOEXEC)
    } else {
        Ok((low, high))
    }
}

fn load_open(
    w: &mut World,
    open: OpenId,
    path: &[u8],
    argv: &[Vec<u8>],
    envp: &[Vec<u8>],
) -> Result<(Memory, u64, u64), Stop> {
    // `#!program word`
    let mut first = [0u8; 256];
    let n = match files::read(w, open, Some(0), &mut first) {
        crate::Io::Done(n) => n,
        _ => return Err(Stop::Fail(EIO)),
    };
    if first[..n].starts_with(b"#!") {
        let line = first[2..n].split(|&c| c == b'\n').next().unwrap_or(b"");
        let mut words = line
            .split(|&c| c == b' ' || c == b'\t')
            .filter(|word| !word.is_empty());
        let program = words.next().ok_or(Stop::Fail(ENOEXEC))?.to_vec();
        let rest: Vec<u8> = words.collect::<Vec<_>>().join(&b' ');
        return Err(Stop::Script(program, (!rest.is_empty()).then_some(rest)));
    }
    let elf = read_elf(w, open)?;
    let mut m = Memory::new(w)?;
    match fill(w, &mut m, open, &elf, path, argv, envp) {
        Ok((rip, rsp)) => Ok((m, rip, rsp)),
        Err(e) => {
            mem::discard(w, m);
            Err(Stop::Fail(e))
        }
    }
}

fn fill(
    w: &mut World,
    m: &mut Memory,
    open: OpenId,
    elf: &Elf,
    path: &[u8],
    argv: &[Vec<u8>],
    envp: &[Vec<u8>],
) -> Result<(u64, u64), Errno> {
    let base = if elf.anywhere { PIE_BASE } else { 0 };
    let (_, high) = map_parts(w, m, open, elf, base)?;
    m.brk_start = high;
    m.brk = high;
    let mut entry = base + elf.entry;

    // Where the table of parts lies in memory: its own part says it, or the loaded part that holds it.
    let mut table = elf.parts.iter().find(|p| p.0 == 6).map(|p| base + p.3);
    if table.is_none() {
        table = elf
            .parts
            .iter()
            .find(|p| p.0 == 1 && p.2 <= elf.table_at && elf.table_at < p.2 + p.4)
            .map(|p| base + p.3 + (elf.table_at - p.2));
    }

    // A program that needs shared libraries names its loader. Load that too and start there.
    let mut loader_base = 0;
    if let Some(&(_, _, offset, _, len, _)) = elf.parts.iter().find(|p| p.0 == 3) {
        let mut name = read_exact(w, open, offset, len as usize)?;
        name.retain(|&c| c != 0);
        let ino = w.files.walk(files::ROOT, &name, true)?;
        let loader = files::open_node(w, ino, O_RDONLY)?;
        let loaded = read_elf(w, loader).and_then(|loader_elf| {
            let at = if loader_elf.anywhere { LOADER_BASE } else { 0 };
            map_parts(w, m, loader, &loader_elf, at).map(|_| (at, at + loader_elf.entry))
        });
        files::release(w, loader);
        (loader_base, entry) = loaded?;
    }

    // The stack: room for 8 MB that costs nothing until it is used.
    m.map(
        w,
        STACK_TOP - STACK_ROOM,
        STACK_ROOM,
        PROT_READ | PROT_WRITE,
        MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED | MAP_GROWSDOWN,
        None,
    )?;

    // From the top down: the texts, then (from rsp upward) the count of words,
    // the addresses of the words, 0, of the environment, 0, the start values.
    let mut top = STACK_TOP - 8;
    let mut push = |w: &mut World, m: &mut Memory, bytes: &[u8]| -> Result<u64, Errno> {
        top -= bytes.len() as u64 + 1;
        m.put(w, top, bytes)?; // the byte behind it is zero already
        Ok(top)
    };
    let path_at = push(w, m, path)?;
    let platform_at = push(w, m, b"x86_64")?;
    let mut random = [0u8; 16];
    w.k.random(&mut random);
    let random_at = push(w, m, &random)?;
    let mut env_at = Vec::new();
    for text in envp.iter().rev() {
        env_at.push(push(w, m, text)?);
    }
    env_at.reverse();
    let mut arg_at = Vec::new();
    for text in argv.iter().rev() {
        arg_at.push(push(w, m, text)?);
    }
    arg_at.reverse();

    let values = [
        (AT_PHDR, table.unwrap_or(0)),
        (AT_PHENT, 56),
        (AT_PHNUM, elf.parts.len() as u64),
        (AT_PAGESZ, PAGE),
        (AT_BASE, loader_base),
        (AT_FLAGS, 0),
        (AT_ENTRY, base + elf.entry),
        (AT_UID, 0),
        (AT_EUID, 0),
        (AT_GID, 0),
        (AT_EGID, 0),
        (AT_PLATFORM, platform_at),
        (AT_HWCAP, processor_features()),
        (AT_CLKTCK, 100),
        (AT_SECURE, 0),
        (AT_RANDOM, random_at),
        (AT_HWCAP2, 0),
        (AT_EXECFN, path_at),
        (AT_NULL, 0),
    ];
    let mut block: Vec<u64> = vec![argv.len() as u64];
    block.extend(&arg_at);
    block.push(0);
    block.extend(&env_at);
    block.push(0);
    for (name, value) in values {
        block.extend([name, value]);
    }
    // rsp must be a multiple of 16 when the program starts.
    let rsp = (top - block.len() as u64 * 8) / 16 * 16;
    let bytes: Vec<u8> = block.iter().flat_map(|v| v.to_le_bytes()).collect();
    m.put(w, rsp, &bytes)?;
    Ok((entry, rsp))
}

/// What the processor can do, as `AT_HWCAP` tells it: edx of CPUID leaf 1.
fn processor_features() -> u64 {
    core::arch::x86_64::__cpuid(1).edx as u64
}
