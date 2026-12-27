//! exec.rs: loads a program: ELF files, `#!` scripts, the start values.
//!
//! Owner: the builder "memory" (with mem.rs). Notes: docs/build-notes/world-memory.md.
//!
//! `load` builds a whole new memory for a program and says where it starts.
//! It changes nothing else, so a load that fails leaves the calling process
//! as it was. proc.rs then swaps the memory in (see `proc::sys_execve`), also
//! for a process that has threads: the new memory is complete before the old
//! one and the other threads go.
//!
//! The file is not copied: each loaded part of the program is an area that is
//! backed by the open file, and the pages of the file are used in place
//! (contract, 8.1). Only the page where the data of the file ends and the
//! zeroed memory begins is copied, because its rest must be zero.
//!
//! A program that names a loader (`PT_INTERP`, every program with shared
//! libraries) gets that file mapped too and starts there. The loader then
//! maps the libraries itself, with mmap.
//!
//! What the program finds on its stack is what Linux puts there (8.5): the
//! count of words, their addresses, those of the environment, the start
//! values, and above them the texts. No `AT_SYSINFO_EHDR`, so clock calls are
//! real calls; `AT_HWCAP2` = 0, so programs set their thread pointer with
//! `arch_prctl`. The stack is a small area that grows down as it is used.
//!
//! Every program gets the same addresses: nothing is placed at random. They
//! are the addresses that Linux uses when random placing is switched off.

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
    /// Its short name: the end of the path that it was called by, up to 15
    /// bytes. For a link that is the name of the link, for a script its own.
    pub name: [u8; 16],
}

fn short_name(path: &[u8]) -> [u8; 16] {
    let end = path.rsplit(|&c| c == b'/').next().unwrap_or(b"");
    let mut name = [0; 16];
    let len = end.len().min(15);
    name[..len].copy_from_slice(&end[..len]);
    name
}

/// Where a program that can lie anywhere (a "PIE") is put.
const PIE_BASE: u64 = 0x5555_5555_4000;
/// The words of a program and its environment may take this much together:
/// a quarter of the room of the stack, as on Linux.
const WORDS_MOST: usize = (STACK_ROOM / 4) as usize;
/// How much stack a program has before it grows: 132 KB, as on Linux.
const STACK_FIRST: u64 = 33 * PAGE;
/// How long the first line of a script may be, with its `#!`.
const SCRIPT_LINE: usize = 256;

// Kinds of parts in the table of an ELF file.
const PT_LOAD: u32 = 1;
const PT_INTERP: u32 = 3;
const PT_PHDR: u32 = 6;
const PT_GNU_STACK: u32 = 0x6474_E551;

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
    // The name that the program was called by stays the same through all scripts (AT_EXECFN).
    let called = path;
    let mut path = path.to_vec();
    let mut argv = argv.to_vec();
    if argv.is_empty() {
        argv.push(Vec::new()); // a program always has a first word, as on Linux
    }
    // A script may name a script, a few times.
    for _ in 0..5 {
        let ino = w.files.walk(fs.cwd, &path, true)?;
        let node = w.files.node(ino)?;
        // What is no file, or has no right to be run by anyone: "permission
        // denied", for a folder too, as on Linux.
        match node.kind {
            Kind::File { .. } if node.mode & 0o111 != 0 => {}
            _ => return Err(EACCES),
        }
        let exe = w.files.path_of(ino);
        let open = files::open_node(w, ino, O_RDONLY)?;
        let loaded = load_open(w, fs, open, called, &argv, envp);
        // The areas of the new memory hold the file now.
        files::release(w, open);
        match loaded {
            Ok((memory, rip, rsp)) => {
                return Ok(Image {
                    memory,
                    rip,
                    rsp,
                    exe,
                    name: short_name(called),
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

/// One line of the table of parts.
#[derive(Clone, Copy)]
struct Part {
    kind: u32,
    flags: u32,
    offset: u64,
    address: u64,
    in_file: u64,
    in_memory: u64,
}

/// What the head of an ELF file says.
struct Elf {
    entry: u64,
    parts: Vec<Part>,
    table_at: u64,
    /// True if the program can lie anywhere.
    anywhere: bool,
}

impl Elf {
    /// The lowest and the highest address of its loaded parts, in whole pages.
    fn span(&self) -> Option<(u64, u64)> {
        let loaded = || {
            self.parts
                .iter()
                .filter(|p| p.kind == PT_LOAD && p.in_memory > 0)
        };
        let low = loaded().map(|p| p.address / PAGE * PAGE).min()?;
        let high = loaded()
            .map(|p| p.address.saturating_add(p.in_memory))
            .max()?
            .checked_add(PAGE - 1)?
            / PAGE
            * PAGE;
        Some((low, high))
    }
}

fn read_elf(w: &mut World, open: OpenId) -> Result<Elf, Errno> {
    let head = read_exact(w, open, 0, 64)?;
    let good = &head[..4] == b"\x7fELF" && head[4] == 2 && head[5] == 1 && u16_at(&head, 18) == 62;
    let kind = u16_at(&head, 16);
    if !good || (kind != 2 && kind != 3) || u16_at(&head, 54) != 56 {
        return Err(ENOEXEC);
    }
    let (table_at, count) = (u64_at(&head, 32), u16_at(&head, 56) as usize);
    if count == 0 || count > 512 {
        return Err(ENOEXEC);
    }
    let table = read_exact(w, open, table_at, count * 56)?;
    let parts = table
        .chunks_exact(56)
        .map(|p| Part {
            kind: u32_at(p, 0),
            flags: u32_at(p, 4),
            offset: u64_at(p, 8),
            address: u64_at(p, 16),
            in_file: u64_at(p, 32),
            in_memory: u64_at(p, 40),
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
/// Gives the highest address used, as a whole page.
fn map_parts(
    w: &mut World,
    m: &mut Memory,
    open: OpenId,
    elf: &Elf,
    base: u64,
) -> Result<u64, Errno> {
    let mut high = 0;
    for part in elf.parts.iter().filter(|p| p.kind == PT_LOAD) {
        let Part {
            flags,
            offset,
            address,
            in_file,
            in_memory,
            ..
        } = *part;
        if in_memory == 0 {
            continue;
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
        high = high.max(memory_end);
    }
    if high == 0 { Err(ENOEXEC) } else { Ok(high) }
}

/// What the first line of a script names: the program, and the rest of the
/// line as one word, as Linux reads it.
fn script_line(first: &[u8]) -> Result<(Vec<u8>, Option<Vec<u8>>), Errno> {
    let blank = |c: &u8| *c == b' ' || *c == b'\t';
    let line = first[2..].split(|&c| c == b'\n').next().unwrap_or(b"");
    let line = line.trim_ascii();
    let name_end = line.iter().position(blank).unwrap_or(line.len());
    let (program, rest) = line.split_at(name_end);
    if program.is_empty() {
        return Err(ENOEXEC);
    }
    let rest = rest.trim_ascii();
    Ok((program.to_vec(), (!rest.is_empty()).then(|| rest.to_vec())))
}

fn load_open(
    w: &mut World,
    fs: &Fs,
    open: OpenId,
    called: &[u8],
    argv: &[Vec<u8>],
    envp: &[Vec<u8>],
) -> Result<(Memory, u64, u64), Stop> {
    // `#!program word`
    let mut first = [0u8; SCRIPT_LINE];
    let n = match files::read(w, open, Some(0), &mut first) {
        crate::Io::Done(n) => n,
        _ => return Err(Stop::Fail(EIO)),
    };
    files::watch::looked_into(w, open);
    if first[..n].starts_with(b"#!") {
        let (program, word) = script_line(&first[..n])?;
        return Err(Stop::Script(program, word));
    }
    let elf = read_elf(w, open)?;
    let mut m = Memory::new(w)?;
    match fill(w, fs, &mut m, open, &elf, called, argv, envp) {
        Ok((rip, rsp)) => Ok((m, rip, rsp)),
        Err(e) => {
            mem::discard(w, m);
            Err(Stop::Fail(e))
        }
    }
}

/// Maps the loader that a program names, where memory without an address
/// would go: just below the top. Gives where it lies and where it starts.
fn map_loader(w: &mut World, fs: &Fs, m: &mut Memory, name: &[u8]) -> Result<(u64, u64), Errno> {
    let ino = w.files.walk(fs.cwd, name, true)?;
    let node = w.files.node(ino)?;
    if !matches!(node.kind, Kind::File { .. }) {
        return Err(EACCES);
    }
    let loader = files::open_node(w, ino, O_RDONLY)?;
    let loaded = read_elf(w, loader).and_then(|elf| {
        let (low, high) = elf.span().ok_or(ENOEXEC)?;
        let base = if elf.anywhere {
            // Find room for all of it, give the room back, and put the parts there.
            let none = MAP_PRIVATE | MAP_ANONYMOUS;
            let at = m.map(w, 0, high - low, PROT_NONE, none, None)?;
            m.unmap(w, at, high - low)?;
            at - low
        } else {
            0
        };
        map_parts(w, m, loader, &elf, base)?;
        Ok((base, base + elf.entry))
    });
    files::release(w, loader);
    // A loader that is not a program for this machine is not a missing file.
    loaded.map_err(|e| if e == ENOEXEC { ELIBBAD } else { e })
}

/// "Accessing a corrupted shared library": what Linux answers for a broken loader.
const ELIBBAD: Errno = 80;

#[allow(clippy::too_many_arguments)]
fn fill(
    w: &mut World,
    fs: &Fs,
    m: &mut Memory,
    open: OpenId,
    elf: &Elf,
    called: &[u8],
    argv: &[Vec<u8>],
    envp: &[Vec<u8>],
) -> Result<(u64, u64), Errno> {
    let base = if elf.anywhere { PIE_BASE } else { 0 };
    let high = map_parts(w, m, open, elf, base)?;
    m.brk_start = high;
    m.brk = high;
    let mut entry = base + elf.entry;

    // Where the table of parts lies in memory: its own part says it, or the loaded part that holds it.
    let mut table = elf
        .parts
        .iter()
        .find(|p| p.kind == PT_PHDR)
        .map(|p| base + p.address);
    if table.is_none() {
        table = elf
            .parts
            .iter()
            .find(|p| {
                p.kind == PT_LOAD && p.offset <= elf.table_at && elf.table_at < p.offset + p.in_file
            })
            .map(|p| base + p.address + (elf.table_at - p.offset));
    }

    // The stack: a first piece at the top. It grows down as the program uses
    // it, up to STACK_ROOM. It may run code only if the program asks for that
    // (or says nothing about it, as very old programs do).
    let runs = elf
        .parts
        .iter()
        .find(|p| p.kind == PT_GNU_STACK)
        .is_none_or(|p| p.flags & 1 != 0);
    let prot = PROT_READ | PROT_WRITE | if runs { PROT_EXEC } else { 0 };
    let stack = MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED | MAP_GROWSDOWN | MAP_STACK;
    m.map(w, STACK_TOP - STACK_FIRST, STACK_FIRST, prot, stack, None)?;

    // A program that needs shared libraries names its loader. Map that too and start there.
    let mut loader_base = 0;
    if let Some(part) = elf.parts.iter().find(|p| p.kind == PT_INTERP) {
        if part.in_file < 2 || part.in_file > 4096 {
            return Err(ENOEXEC);
        }
        let mut name = read_exact(w, open, part.offset, part.in_file as usize)?;
        if name.pop() != Some(0) {
            return Err(ENOEXEC);
        }
        (loader_base, entry) = map_loader(w, fs, m, &name)?;
    }

    // From the top down, as Linux lays it out: 8 bytes of zero, the name the
    // program was called by, the texts of the environment, the texts of the
    // words, "x86_64", 16 random bytes. Then, from rsp upward: the count of
    // words, their addresses, 0, those of the environment, 0, the start values.
    let mut top = STACK_TOP - 8;
    let mut push = |w: &mut World, m: &mut Memory, bytes: &[u8]| -> Result<u64, Errno> {
        top -= bytes.len() as u64 + 1;
        m.put(w, top, bytes)?; // the byte behind it is zero already
        Ok(top)
    };
    let called_at = push(w, m, called)?;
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
    m.environ = env_at.first().map_or(0..0, |&first| first..called_at);
    let platform_at = push(w, m, b"x86_64")?;
    // New bytes for each program, straight from the kernel: the world kernel
    // keeps no random state of its own (8.5).
    let mut random = [0u8; 16];
    crate::core::random(w, &mut random);
    top -= 16;
    let random_at = top;
    m.put(w, random_at, &random)?;

    // The start values of 8.5, in the order of Linux. Left out on purpose:
    // AT_SYSINFO_EHDR (33), AT_MINSIGSTKSZ (51) and the two rseq values (27, 28).
    let values = [
        (AT_HWCAP, processor_features()),
        (AT_PAGESZ, PAGE),
        (AT_CLKTCK, 100),
        (AT_PHDR, table.unwrap_or(0)),
        (AT_PHENT, 56),
        (AT_PHNUM, elf.parts.len() as u64),
        (AT_BASE, loader_base),
        (AT_FLAGS, 0),
        (AT_ENTRY, base + elf.entry),
        (AT_UID, 0),
        (AT_EUID, 0),
        (AT_GID, 0),
        (AT_EGID, 0),
        (AT_SECURE, 0),
        (AT_RANDOM, random_at),
        (AT_HWCAP2, 0),
        (AT_EXECFN, called_at),
        (AT_PLATFORM, platform_at),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_line_of_a_script_is_read_as_linux_reads_it() {
        let line = |text: &[u8]| script_line(text);
        assert_eq!(line(b"#!/bin/sh\necho"), Ok((b"/bin/sh".to_vec(), None)));
        assert_eq!(
            line(b"#! /bin/sh  -e  -x \nrest"),
            Ok((b"/bin/sh".to_vec(), Some(b"-e  -x".to_vec()))),
            "the rest of the line is one word, with its inner blanks"
        );
        assert_eq!(
            line(b"#!\t/usr/bin/env\tsh"),
            Ok((b"/usr/bin/env".to_vec(), Some(b"sh".to_vec())))
        );
        assert_eq!(line(b"#!\n"), Err(ENOEXEC));
        assert_eq!(line(b"#!   "), Err(ENOEXEC));
    }
}
