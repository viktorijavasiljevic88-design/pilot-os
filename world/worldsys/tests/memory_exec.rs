//! exec.rs on an ordinary computer: ELF files with and without a loader,
//! `#!` scripts, and what a program finds on its stack (contract, 8.1 and 8.5).
//!
//! The program files are made by hand here, a few hundred bytes each. Real
//! programs (BusyBox, a C program with the C library as a shared library)
//! run in the tests that go through worldhost.

mod memory_kernel;

use memory_kernel::*;
use std::collections::BTreeMap;
use worldsys::exec::{self, Image};
use worldsys::files;
use worldsys::linux::*;
use worldsys::mem::{self, STACK_ROOM, STACK_TOP};

const PT_LOAD: u64 = 1;
const PT_INTERP: u64 = 3;
const PT_PHDR: u64 = 6;
const PT_GNU_STACK: u64 = 0x6474_E551;
const PIE_BASE: u64 = 0x5555_5555_4000;
const MMAP_TOP: u64 = 0x7FFF_F7FF_F000;

/// An ELF file of `len` bytes. `kind`: 2 = fixed addresses, 3 = can lie anywhere.
/// Each part: [type, flags, place in the file, address, bytes in the file, bytes in memory].
fn elf(kind: u16, entry: u64, parts: &[[u64; 6]], len: usize) -> Vec<u8> {
    let mut f = vec![0u8; len];
    f[..4].copy_from_slice(b"\x7fELF");
    (f[4], f[5], f[6]) = (2, 1, 1);
    f[16..18].copy_from_slice(&kind.to_le_bytes());
    f[18..20].copy_from_slice(&62u16.to_le_bytes());
    f[24..32].copy_from_slice(&entry.to_le_bytes());
    f[32..40].copy_from_slice(&64u64.to_le_bytes());
    f[54..56].copy_from_slice(&56u16.to_le_bytes());
    f[56..58].copy_from_slice(&(parts.len() as u16).to_le_bytes());
    for (i, p) in parts.iter().enumerate() {
        let at = 64 + i * 56;
        f[at..at + 4].copy_from_slice(&(p[0] as u32).to_le_bytes());
        f[at + 4..at + 8].copy_from_slice(&(p[1] as u32).to_le_bytes());
        for (j, v) in [p[2], p[3], p[3], p[4], p[5], 4096].into_iter().enumerate() {
            f[at + 8 + 8 * j..at + 16 + 8 * j].copy_from_slice(&v.to_le_bytes());
        }
    }
    f
}

/// A program with fixed addresses: code at 0x400000, data at 0x601100 with
/// 0x300 bytes from the file and 0x5000 bytes in memory.
fn static_program(stack_flags: Option<u64>) -> Vec<u8> {
    let mut parts = vec![
        [PT_LOAD, 5, 0, 0x40_0000, 0x1000, 0x1000],
        [PT_LOAD, 6, 0x1100, 0x60_1100, 0x300, 0x5000],
    ];
    if let Some(flags) = stack_flags {
        parts.push([PT_GNU_STACK, flags, 0, 0, 0, 0]);
    }
    let mut f = elf(2, 0x40_0200, &parts, 0x2000);
    f[0x200] = 0xC3;
    f[0x1000..0x1100].fill(0xCC); // before the data, in the same page of the file
    f[0x1100..0x1400].fill(0xAA); // the data
    f[0x1400..0x2000].fill(0xBB); // behind the data: must not show up in memory
    f
}

fn load(x: &mut Machine, path: &str, argv: &[&str], envp: &[&str]) -> Result<Image, i32> {
    let words =
        |list: &[&str]| -> Vec<Vec<u8>> { list.iter().map(|s| s.as_bytes().to_vec()).collect() };
    exec::load(
        &mut x.t.w,
        &files::Fs::default(),
        path.as_bytes(),
        &words(argv),
        &words(envp),
    )
}

fn peek(x: &mut Machine, image: &mut Image, at: u64, len: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; len];
    image
        .memory
        .get(&mut x.t.w, at, &mut bytes)
        .expect("this memory can be read");
    bytes
}

fn word(x: &mut Machine, image: &mut Image, at: u64) -> u64 {
    u64::from_le_bytes(peek(x, image, at, 8).try_into().unwrap())
}

fn text(x: &mut Machine, image: &mut Image, at: u64) -> String {
    let mut found = Vec::new();
    loop {
        let byte = peek(x, image, at + found.len() as u64, 1)[0];
        if byte == 0 {
            return String::from_utf8(found).unwrap();
        }
        found.push(byte);
    }
}

/// What a program finds from its stack pointer upward.
struct Start {
    argv: Vec<(u64, String)>,
    envp: Vec<(u64, String)>,
    /// The start values, in their order.
    values: Vec<(u64, u64)>,
}

impl Start {
    fn value(&self, name: u64) -> u64 {
        let found: Vec<u64> = self
            .values
            .iter()
            .filter(|v| v.0 == name)
            .map(|v| v.1)
            .collect();
        assert_eq!(found.len(), 1, "start value {name} is there once");
        found[0]
    }
}

fn start_of(x: &mut Machine, image: &mut Image) -> Start {
    let mut at = image.rsp;
    assert_eq!(at % 16, 0, "the stack pointer is a multiple of 16");
    let count = word(x, image, at);
    at += 8;
    let mut lists = Vec::new();
    for _ in 0..2 {
        let mut list = Vec::new();
        loop {
            let pointer = word(x, image, at);
            at += 8;
            if pointer == 0 {
                break;
            }
            list.push((pointer, text(x, image, pointer)));
        }
        lists.push(list);
    }
    let envp = lists.pop().unwrap();
    let argv = lists.pop().unwrap();
    assert_eq!(count as usize, argv.len());
    let mut values = Vec::new();
    loop {
        let (name, value) = (word(x, image, at), word(x, image, at + 8));
        at += 16;
        if name == AT_NULL {
            break;
        }
        values.push((name, value));
    }
    Start { argv, envp, values }
}

#[test]
fn a_program_with_fixed_addresses_is_mapped_from_its_file_in_place() {
    let mut x = machine(2048, &[]);
    x.file("/bin/prog", &static_program(Some(6)), 0o755);
    let before = (x.t.w.mem.pages.free(), files::open_count(&x.t.w));
    let mut image = load(&mut x, "/bin/prog", &["prog"], &[]).unwrap();
    assert_eq!(
        (image.rip, image.exe.as_slice()),
        (0x40_0200, &b"/bin/prog"[..])
    );
    // Code: the file's own page. Data: the page of the file, then memory of zeros.
    let areas: Vec<(u64, u64, u32, bool)> = image
        .memory
        .areas()
        .map(|(start, a)| (start, a.end, a.prot, a.file.is_some()))
        .collect();
    assert_eq!(
        areas[..3],
        [
            (0x40_0000, 0x40_1000, RX, true),
            (0x60_1000, 0x60_2000, RW, true),
            (0x60_2000, 0x60_7000, RW, false)
        ]
    );
    assert_eq!(
        (image.memory.brk_start, image.memory.brk),
        (0x60_7000, 0x60_7000),
        "the heap starts behind the program"
    );
    assert_eq!(peek(&mut x, &mut image, 0x40_0200, 1), [0xC3]);
    assert_eq!(
        peek(&mut x, &mut image, 0x60_10FF, 2),
        [0xCC, 0xAA],
        "the data lies at its place in the page"
    );
    assert_eq!(
        peek(&mut x, &mut image, 0x60_13FF, 2),
        [0xAA, 0],
        "behind the data of the file memory is zero"
    );
    assert!(
        peek(&mut x, &mut image, 0x60_1400, 0x5000 - 0x300)
            .iter()
            .all(|&b| b == 0)
    );
    // Only that one page was copied, and the stack has what was written to it. The file kept its bytes.
    let used = before.0 - x.t.w.mem.pages.free();
    assert!(
        (2..=3).contains(&used),
        "{used} pages for one page of data and the stack"
    );
    let ino = x.t.w.files.walk(files::ROOT, b"/bin/prog", true).unwrap();
    let mut in_file = [0u8];
    files::read_node(&mut x.t.w, ino, 0x1400, &mut in_file).unwrap();
    assert_eq!(in_file, [0xBB]);
    mem::discard(&mut x.t.w, image.memory);
    assert_eq!(
        (x.t.w.mem.pages.free(), files::open_count(&x.t.w)),
        before,
        "nothing is left of it"
    );
}

#[test]
fn the_stack_holds_what_linux_puts_there() {
    let mut x = machine(2048, &[]);
    x.file("/bin/prog", &static_program(Some(6)), 0o755);
    let mut image = load(
        &mut x,
        "/bin/prog",
        &["prog", "one", "", "three"],
        &["A=1", "PATH=/bin"],
    )
    .unwrap();
    let start = start_of(&mut x, &mut image);
    let texts = |list: &[(u64, String)]| list.iter().map(|e| e.1.clone()).collect::<Vec<_>>();
    assert_eq!(texts(&start.argv), ["prog", "one", "", "three"]);
    assert_eq!(texts(&start.envp), ["A=1", "PATH=/bin"]);
    // The start values of 8.5, in the order of Linux.
    let names: Vec<u64> = start.values.iter().map(|v| v.0).collect();
    assert_eq!(
        names,
        [
            AT_HWCAP,
            AT_PAGESZ,
            AT_CLKTCK,
            AT_PHDR,
            AT_PHENT,
            AT_PHNUM,
            AT_BASE,
            AT_FLAGS,
            AT_ENTRY,
            AT_UID,
            AT_EUID,
            AT_GID,
            AT_EGID,
            AT_SECURE,
            AT_RANDOM,
            AT_HWCAP2,
            AT_EXECFN,
            AT_PLATFORM
        ]
    );
    for left_out in [33, 51, 27, 28] {
        assert!(
            !names.contains(&left_out),
            "start value {left_out} must be left out (8.5)"
        );
    }
    let fixed: BTreeMap<u64, u64> = start.values.iter().copied().collect();
    for (name, value) in [
        (AT_PAGESZ, 4096),
        (AT_CLKTCK, 100),
        (AT_PHDR, 0x40_0040),
        (AT_PHENT, 56),
        (AT_PHNUM, 3),
        (AT_BASE, 0),
        (AT_FLAGS, 0),
        (AT_ENTRY, 0x40_0200),
        (AT_UID, 0),
        (AT_EUID, 0),
        (AT_GID, 0),
        (AT_EGID, 0),
        (AT_SECURE, 0),
        (AT_HWCAP2, 0),
    ] {
        assert_eq!(fixed[&name], value, "start value {name}");
    }
    assert_eq!(
        start.value(AT_HWCAP),
        core::arch::x86_64::__cpuid(1).edx as u64,
        "the feature word of CPUID leaf 1, register EDX"
    );
    let execfn = start.value(AT_EXECFN);
    assert_eq!(text(&mut x, &mut image, execfn), "/bin/prog");
    assert_eq!(text(&mut x, &mut image, start.value(AT_PLATFORM)), "x86_64");
    // Where things lie: the name at the very top, below it the environment, below that the words,
    // each list in its order and without gaps (programs that change their title rely on it).
    assert_eq!(execfn + "/bin/prog".len() as u64 + 1, STACK_TOP - 8);
    let mut at = start.argv[0].0;
    for (pointer, text) in start.argv.iter().chain(&start.envp) {
        assert_eq!(*pointer, at, "{text:?}");
        at += text.len() as u64 + 1;
    }
    assert_eq!(at, execfn);
    let random = start.value(AT_RANDOM);
    assert!(random < start.argv[0].0 && random > image.rsp);
    // The stack is a small area at the top that may grow, and may not run code if the program says so.
    let (stack_start, stack) = image.memory.area_at(STACK_TOP - 1).unwrap();
    assert_eq!((stack_start, stack.end), (STACK_TOP - 33 * PAGE, STACK_TOP));
    assert_eq!(
        (stack.prot, stack.flags & MAP_GROWSDOWN),
        (RW, MAP_GROWSDOWN)
    );
    assert_eq!(image.memory.label(stack_start, &stack), "[stack]");
    // 16 new random bytes for each program, straight from the kernel (8.5).
    let first = peek(&mut x, &mut image, random, 16);
    let mut second = load(&mut x, "/bin/prog", &["prog"], &[]).unwrap();
    let again = start_of(&mut x, &mut second).value(AT_RANDOM);
    let other = peek(&mut x, &mut second, again, 16);
    assert!(first != other && first != [0; 16]);
    mem::discard(&mut x.t.w, second.memory);
    mem::discard(&mut x.t.w, image.memory);
    // A program that says nothing about its stack, or asks for it, gets one that may run code.
    for (flags, prot) in [(None, RWX), (Some(7), RWX), (Some(6), RW)] {
        x.file("/bin/other", &static_program(flags), 0o755);
        let image = load(&mut x, "/bin/other", &["other"], &[]).unwrap();
        assert_eq!(
            image.memory.area_at(STACK_TOP - 1).unwrap().1.prot,
            prot,
            "{flags:?}"
        );
        mem::discard(&mut x.t.w, image.memory);
    }
}

#[test]
fn many_words_make_the_stack_grow_and_too_many_are_refused() {
    let mut x = machine(2048, &[]);
    x.file("/bin/prog", &static_program(Some(6)), 0o755);
    let long = "w".repeat(100_000);
    let mut image = load(
        &mut x,
        "/bin/prog",
        &["prog", &long, &long, &long],
        &[&long],
    )
    .unwrap();
    let start = start_of(&mut x, &mut image);
    assert_eq!(
        (
            start.argv.len(),
            start.argv[3].1.len(),
            start.envp[0].1.len()
        ),
        (4, 100_000, 100_000)
    );
    let (stack_start, _) = image.memory.area_at(STACK_TOP - 1).unwrap();
    assert!(stack_start < STACK_TOP - 400_000 && stack_start > STACK_TOP - STACK_ROOM);
    assert_eq!(
        image.memory.area_at(image.rsp).unwrap().0,
        stack_start,
        "one stack"
    );
    mem::discard(&mut x.t.w, image.memory);
    // More than a quarter of the stack's room: "argument list too long", as on Linux.
    let huge = "w".repeat(700_000);
    let before = x.t.w.mem.pages.free();
    assert_eq!(
        load(&mut x, "/bin/prog", &["prog", &huge, &huge, &huge], &[]).err(),
        Some(E2BIG)
    );
    assert_eq!(x.t.w.mem.pages.free(), before);
    // No word at all: the program still has a first word, as on Linux.
    let mut image = load(&mut x, "/bin/prog", &[], &[]).unwrap();
    let start = start_of(&mut x, &mut image);
    assert_eq!(start.argv.len(), 1);
    assert_eq!(start.argv[0].1, "");
    mem::discard(&mut x.t.w, image.memory);
}

#[test]
fn a_script_names_the_program_that_runs_it() {
    let mut x = machine(2048, &[]);
    x.file("/bin/prog", &static_program(Some(6)), 0o755);
    x.file("/bin/script", b"#! /bin/prog  -e  -x \necho hello\n", 0o755);
    x.file("/bin/outer", b"#!/bin/script\n", 0o755);
    x.file("/bin/self", b"#!/bin/self\n", 0o755);
    x.file("/bin/lost", b"#!/bin/nothing\n", 0o755);
    x.file("/bin/empty", b"#!\n", 0o755);
    x.file("/bin/text", b"echo hello\n", 0o755);
    x.file("/bin/plain", &static_program(Some(6)), 0o644);
    let mut image = load(&mut x, "/bin/script", &["called-as", "a", "b"], &["E=1"]).unwrap();
    assert_eq!(
        image.exe, b"/bin/prog",
        "what runs is the program that the script names"
    );
    let start = start_of(&mut x, &mut image);
    let words: Vec<&str> = start.argv.iter().map(|e| e.1.as_str()).collect();
    // The program, the rest of the line as one word, the path of the script, then the words but the first.
    assert_eq!(words, ["/bin/prog", "-e  -x", "/bin/script", "a", "b"]);
    let execfn = start.value(AT_EXECFN);
    assert_eq!(
        text(&mut x, &mut image, execfn),
        "/bin/script",
        "the name it was called by"
    );
    mem::discard(&mut x.t.w, image.memory);
    // A script may name a script.
    let mut image = load(&mut x, "/bin/outer", &["outer", "z"], &[]).unwrap();
    let start = start_of(&mut x, &mut image);
    let words: Vec<&str> = start.argv.iter().map(|e| e.1.as_str()).collect();
    assert_eq!(
        words,
        ["/bin/prog", "-e  -x", "/bin/script", "/bin/outer", "z"]
    );
    mem::discard(&mut x.t.w, image.memory);
    // What cannot run, and why.
    let before = (
        x.t.w.mem.pages.free(),
        files::open_count(&x.t.w),
        x.t.w.mem.spaces().len(),
    );
    for (path, error) in [
        ("/bin/self", ELOOP),
        ("/bin/lost", ENOENT),
        ("/bin/empty", ENOEXEC),
        ("/bin/text", ENOEXEC), // the shell then runs it itself
        ("/bin/plain", EACCES), // no right to run it
        ("/bin", EACCES),       // a folder: "permission denied", as on Linux
        ("/bin/nothing", ENOENT),
        ("/dev/null", EACCES),
    ] {
        assert_eq!(load(&mut x, path, &["x"], &[]).err(), Some(error), "{path}");
    }
    assert_eq!(
        (
            x.t.w.mem.pages.free(),
            files::open_count(&x.t.w),
            x.t.w.mem.spaces().len()
        ),
        before,
        "a load that fails leaves nothing behind"
    );
}

/// A program that can lie anywhere and names a loader, and that loader.
fn program_with_loader(loader: &str) -> (Vec<u8>, Vec<u8>) {
    let name_at = 0x300u64;
    let parts = [
        [PT_PHDR, 4, 64, 64, 4 * 56, 4 * 56],
        [
            PT_INTERP,
            4,
            name_at,
            name_at,
            loader.len() as u64 + 1,
            loader.len() as u64 + 1,
        ],
        [PT_LOAD, 5, 0, 0, 0x1000, 0x1000],
        [PT_LOAD, 6, 0x1000, 0x2000, 0x100, 0x3000],
    ];
    let mut program = elf(3, 0x400, &parts, 0x1100);
    program[name_at as usize..name_at as usize + loader.len()].copy_from_slice(loader.as_bytes());
    // The loader: two parts with a hole between them, as real ones have.
    let parts = [
        [PT_LOAD, 5, 0, 0, 0x800, 0x800],
        [PT_LOAD, 6, 0x1000, 0x3000, 0x200, 0x1800],
    ];
    let mut ld = elf(3, 0x123, &parts, 0x1200);
    ld[0x123] = 0x90;
    ld[0x1000..0x1200].fill(0xDD);
    (program, ld)
}

#[test]
fn a_program_with_a_loader_starts_in_the_loader() {
    let mut x = machine(
        2048,
        &[
            ("/lib/", ""),
            ("/lib64/", ""),
            ("/lib64/ld-linux-x86-64.so.2", "->../lib/ld.so"),
        ],
    );
    let (program, ld) = program_with_loader("/lib64/ld-linux-x86-64.so.2");
    x.file("/lib/ld.so", &ld, 0o755);
    x.file("/bin/dyn", &program, 0o755);
    let before = (files::open_count(&x.t.w), x.t.w.mem.spaces().len());
    let mut image = load(&mut x, "/bin/dyn", &["dyn"], &[]).unwrap();
    // The loader lies where memory without an address goes: right below the top, as on Linux.
    let loader_base = MMAP_TOP - 0x5000;
    assert_eq!(
        image.rip,
        loader_base + 0x123,
        "the first instruction is the loader's"
    );
    let start = start_of(&mut x, &mut image);
    assert_eq!(start.value(AT_BASE), loader_base);
    assert_eq!(
        start.value(AT_ENTRY),
        PIE_BASE + 0x400,
        "the loader jumps there when it is done"
    );
    assert_eq!(start.value(AT_PHDR), PIE_BASE + 64);
    assert_eq!(start.value(AT_PHNUM), 4);
    assert_eq!(image.exe, b"/bin/dyn");
    let areas: Vec<(u64, u64, u32)> = image
        .memory
        .areas()
        .map(|(s, a)| (s, a.end, a.prot))
        .collect();
    assert_eq!(
        areas,
        [
            (PIE_BASE, PIE_BASE + 0x1000, RX),
            (PIE_BASE + 0x2000, PIE_BASE + 0x3000, RW),
            (PIE_BASE + 0x3000, PIE_BASE + 0x5000, RW),
            (loader_base, loader_base + 0x1000, RX),
            (loader_base + 0x3000, loader_base + 0x4000, RW),
            (loader_base + 0x4000, loader_base + 0x5000, RW),
            (STACK_TOP - 33 * PAGE, STACK_TOP, RWX),
        ]
    );
    assert_eq!(
        image.memory.brk_start,
        PIE_BASE + 0x5000,
        "the heap lies behind the program, not behind the loader"
    );
    assert_eq!(peek(&mut x, &mut image, loader_base + 0x123, 1), [0x90]);
    assert_eq!(peek(&mut x, &mut image, loader_base + 0x31FF, 2), [0xDD, 0]);
    // The loader maps the libraries itself, with mmap. They go below it.
    let lib = image
        .memory
        .map(
            &mut x.t.w,
            0,
            3 * PAGE,
            R,
            MAP_PRIVATE | MAP_ANONYMOUS,
            None,
        )
        .unwrap();
    assert_eq!(lib + 3 * PAGE, loader_base);
    mem::discard(&mut x.t.w, image.memory);
    // A loader that is missing or is no program.
    x.file("/bin/lost", &program_with_loader("/lib/nothing").0, 0o755);
    assert_eq!(
        load(&mut x, "/bin/lost", &["lost"], &[]).err(),
        Some(ENOENT)
    );
    x.file("/lib/text", b"not a program", 0o755);
    x.file("/bin/odd", &program_with_loader("/lib/text").0, 0o755);
    assert_eq!(
        load(&mut x, "/bin/odd", &["odd"], &[]).err(),
        Some(80),
        "a broken loader"
    );
    assert_eq!(
        (files::open_count(&x.t.w), x.t.w.mem.spaces().len()),
        before
    );
}

#[test]
fn execve_gives_a_process_a_new_memory_and_takes_the_old_one_back() {
    let mut x = machine(2048, &[]);
    x.file("/bin/prog", &static_program(Some(6)), 0o755);
    let pid = x.t.start();
    let old_space = x.t.w.procs.get(pid).unwrap().space;
    // The program makes itself some memory and names the next program in it.
    x.t.call(
        pid,
        nr("mmap"),
        [0, 64 * PAGE, RW as u64, ANON as u64, u64::MAX, 0],
    );
    let at = x.t.result(pid) as u64;
    for i in 0..64 {
        x.write(old_space, at + i * PAGE, 1).unwrap();
    }
    mem::put(&mut x.t.w, old_space, at, b"/bin/prog\0").unwrap();
    let before = x.t.w.mem.pages.free();
    x.t.call(pid, nr("execve"), [at, 0, 0, 0, 0, 0]);
    assert!(x.t.lives(pid));
    let space = x.t.w.procs.get(pid).unwrap().space;
    assert_eq!(x.t.w.mem.spaces(), vec![space], "one memory: the new one");
    assert!(
        x.t.w.mem.pages.free() > before + 60,
        "the 64 pages of the old program are free"
    );
    assert_eq!(
        x.k.borrow().count(old_space),
        0,
        "the kernel's tables of the old space are empty"
    );
    assert_eq!(x.t.w.procs.get(pid).unwrap().exe, b"/bin/prog");
    // The new program runs: its first instruction is there, and the old memory is not.
    assert_eq!(x.touch(space, 0x40_0200, Touch::Run), Ok(0xC3));
    assert_eq!(x.read(space, at), Err(SIGSEGV));
    // An execve that fails changes nothing.
    x.t.call(
        pid,
        nr("mmap"),
        [0, PAGE, RW as u64, ANON as u64, u64::MAX, 0],
    );
    let at = x.t.result(pid) as u64;
    mem::put(&mut x.t.w, space, at, b"/bin/nothing\0").unwrap();
    x.t.call(pid, nr("execve"), [at, 0, 0, 0, 0, 0]);
    assert_eq!(x.t.result(pid), -(ENOENT as i64));
    assert_eq!(x.t.w.procs.get(pid).unwrap().space, space);
    assert_eq!(x.read(space, at), Ok(b'/'));
}
