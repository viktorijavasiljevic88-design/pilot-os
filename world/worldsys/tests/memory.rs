//! The rules of mem.rs, one test for each, on an ordinary computer.
//!
//! The kernel under the world kernel is a fake that keeps real page tables
//! (`memory_kernel`). The test plays the processor: `touch` reads, writes or
//! runs a byte through those tables, and what the tables do not allow comes
//! to `mem::fault` as a page fault. So every test here checks what a Linux
//! program would really see, not what the books of mem.rs say.

mod memory_kernel;

use abi::{MAP_RUN, MAP_WRITE};
use memory_kernel::*;
use worldsys::files;
use worldsys::linux::*;
use worldsys::mem::{self, Memory, STACK_ROOM};

const MADV_DOFORK: u32 = 11;
const MADV_WIPEONFORK: u32 = 18;
const MADV_KEEPONFORK: u32 = 19;
const MADV_POPULATE_WRITE: u32 = 23;
const MAP_32BIT: u32 = 0x40;
const PROT_GROWSDOWN: u32 = 0x0100_0000;

fn protect(x: &mut Machine, space: u32, at: u64, len: u64, prot: u32) -> Result<(), i32> {
    mem::with(&mut x.t.w, space, |m, w| m.protect(w, at, len, prot)).unwrap()
}

fn unmap(x: &mut Machine, space: u32, at: u64, len: u64) -> Result<(), i32> {
    mem::with(&mut x.t.w, space, |m, w| m.unmap(w, at, len)).unwrap()
}

fn advise(x: &mut Machine, space: u32, at: u64, len: u64, what: u32) -> Result<(), i32> {
    mem::with(&mut x.t.w, space, |m, w| m.advise(w, at, len, what)).unwrap()
}

fn free(x: &Machine) -> u32 {
    x.t.w.mem.pages.free()
}

/// A file of `pages` pages: page i is filled with the letter 'a' + i (after 'z' comes 'a' again).
fn letters(pages: usize) -> String {
    (0..pages)
        .map(|i| ((b'a' + (i % 26) as u8) as char).to_string().repeat(4096))
        .collect()
}

// ----- 1. the interface -------------------------------------------------------------

#[test]
fn reserved_memory_costs_no_page_and_no_table() {
    let mut x = machine(2048, &[]);
    let s = x.memory();
    let before = free(&x);
    // Node reserves 537 MB without rights, in a world that may have 64 MB (8.5). This world has 8 MB.
    let big = x.map(s, 0, 537 << 20, PROT_NONE, ANON, None).unwrap();
    assert_eq!(
        (free(&x), x.k.borrow().frames(), x.k.borrow().maps),
        (before, 0, 0)
    );
    assert_eq!(
        x.read(s, big + 12_345),
        Err(SIGSEGV),
        "reserved memory may not be touched"
    );
    // Then it gives a part of it rights and uses that.
    protect(&mut x, s, big + (100 << 20), 1 << 20, RW).unwrap();
    assert_eq!(x.write(s, big + (100 << 20) + 7, 9), Ok(9));
    assert_eq!(free(&x), before - 1, "one page for one touch");
    assert_eq!(
        x.read(s, big + (100 << 20) + 4096),
        Ok(0),
        "new memory is zero"
    );
    assert_eq!(free(&x), before - 2);
    assert_eq!(
        x.read(s, big + (101 << 20)),
        Err(SIGSEGV),
        "the rest is still without rights"
    );
    unmap(&mut x, s, big, 537 << 20).unwrap();
    assert_eq!(free(&x), before);
    assert_eq!(
        x.k.borrow().count(s),
        0,
        "the kernel's tables show nothing of it any more"
    );
}

#[test]
fn memory_that_is_filled_in_order_comes_a_few_pages_ahead() {
    let mut x = machine(2048, &[]);
    let s = x.memory();
    let before = free(&x);
    let at = x.map(s, 0, 200 * PAGE, RW, ANON, None).unwrap();
    let faults = x.t.w.mem.stats.faults;
    for i in 0..100 {
        assert_eq!(x.write(s, at + i * PAGE, 5), Ok(5));
    }
    let taken = (before - free(&x)) as u64;
    assert!(
        (100..=116).contains(&taken),
        "never more than 16 ahead: {taken}"
    );
    let faults = x.t.w.mem.stats.faults - faults;
    assert!(
        faults <= 14,
        "a fault for each run of pages, not for each page: {faults}"
    );
    // They are zero, and they end with the area.
    assert_eq!(x.read(s, at + (taken - 1) * PAGE), Ok(0));
    for i in 100..200 {
        x.write(s, at + i * PAGE, 5).unwrap();
    }
    assert_eq!(before - free(&x), 200);
    // Touches that are not in order get one page each.
    let other = x.map(s, 0, 200 * PAGE, RW, ANON, None).unwrap();
    let before = free(&x);
    for i in (0..200).step_by(7).chain((1..200).step_by(7).take(3)) {
        x.write(s, other + i * PAGE, 5).unwrap();
    }
    assert_eq!(before - free(&x), 29 + 3);
    // A world that gets full gives none ahead.
    let total = x.t.w.mem.pages.total();
    let mut held = Vec::new();
    while free(&x) > total / 16 {
        held.push(x.t.w.mem.pages.alloc().unwrap());
    }
    let last = x.map(s, 0, 50 * PAGE, RW, ANON, None).unwrap();
    let before = free(&x);
    for i in 0..50 {
        x.write(s, last + i * PAGE, 5).unwrap();
    }
    assert_eq!(before - free(&x), 50);
}

#[test]
fn reading_writing_and_running_together_work() {
    let mut x = machine(2048, &[]);
    let s = x.memory();
    // mmap with all three (8.5: 10 times in one install).
    let at = x.map(s, 0, 2 * PAGE, RWX, ANON, None).unwrap();
    assert_eq!(x.write(s, at, 0xC3), Ok(0xC3));
    assert_eq!(x.touch(s, at, Touch::Run), Ok(0xC3));
    assert_eq!(x.shown(s, at).unwrap().1, MAP_WRITE | MAP_RUN);
    // mprotect with all three.
    let b = x.map(s, 0, PAGE, RW, ANON, None).unwrap();
    assert_eq!(x.write(s, b, 1), Ok(1));
    assert_eq!(x.touch(s, b, Touch::Run), Err(SIGSEGV), "not yet");
    protect(&mut x, s, b, PAGE, RWX).unwrap();
    assert_eq!(x.touch(s, b, Touch::Run), Ok(1));
    assert_eq!(x.write(s, b + 1, 2), Ok(2));
    assert_eq!(x.shown(s, b).unwrap().1, MAP_WRITE | MAP_RUN);
    // Taking a right away works at once: the kernel's tables follow.
    protect(&mut x, s, b, PAGE, RX).unwrap();
    assert_eq!(x.shown(s, b).unwrap().1, MAP_RUN);
    assert_eq!(x.write(s, b, 3), Err(SIGSEGV));
    assert_eq!(x.touch(s, b, Touch::Run), Ok(1));
    protect(&mut x, s, b, PAGE, PROT_NONE).unwrap();
    assert_eq!(x.shown(s, b), None);
    assert_eq!(x.read(s, b), Err(SIGSEGV));
    // A page that may only be written can be read on this processor, as on Linux.
    protect(&mut x, s, b, PAGE, PROT_WRITE).unwrap();
    assert_eq!(x.read(s, b + 1), Ok(2));
}

#[test]
fn mprotect_of_a_part_splits_an_area_and_the_same_rights_join_it_again() {
    let mut x = machine(2048, &[]);
    let s = x.memory();
    let at = 0x7000_0000;
    x.map(s, at, 8 * PAGE, RW, ANON | MAP_FIXED, None).unwrap();
    for i in 0..8 {
        x.write(s, at + i * PAGE, i as u8 + 1).unwrap();
    }
    protect(&mut x, s, at + 2 * PAGE, 3 * PAGE, R).unwrap();
    assert_eq!(
        x.areas(s),
        vec![
            (at, at + 2 * PAGE, RW),
            (at + 2 * PAGE, at + 5 * PAGE, R),
            (at + 5 * PAGE, at + 8 * PAGE, RW)
        ]
    );
    for i in 0..8 {
        assert_eq!(
            x.read(s, at + i * PAGE),
            Ok(i as u8 + 1),
            "page {i} kept its byte"
        );
        let may_write = !(2..5).contains(&i);
        assert_eq!(
            x.write(s, at + i * PAGE + 1, 9).is_ok(),
            may_write,
            "page {i}"
        );
    }
    // A range that runs off the area changes nothing.
    assert_eq!(protect(&mut x, s, at + 7 * PAGE, 2 * PAGE, R), Err(ENOMEM));
    assert_eq!(x.write(s, at + 7 * PAGE, 8), Ok(8));
    assert_eq!(protect(&mut x, s, at + 1, PAGE, R), Err(EINVAL));
    assert_eq!(protect(&mut x, s, at, 0, R), Ok(()));
    assert_eq!(
        protect(&mut x, s, at, PAGE, 0x40),
        Err(EINVAL),
        "a right that does not exist"
    );
    protect(&mut x, s, at + 2 * PAGE, 3 * PAGE, RW).unwrap();
    assert_eq!(x.areas(s), vec![(at, at + 8 * PAGE, RW)], "one area again");
    assert_eq!(x.write(s, at + 3 * PAGE, 7), Ok(7));
}

#[test]
fn munmap_of_a_part_splits_an_area_and_the_file_behind_it_stays_right() {
    let content = letters(5);
    let mut x = machine(2048, &[("/etc/data", &content)]);
    let s = x.memory();
    let before = free(&x);
    let open = x.open("/etc/data", O_RDONLY);
    let at = x
        .map(s, 0, 5 * PAGE, R, MAP_PRIVATE, Some((open, 0)))
        .unwrap();
    files::release(&mut x.t.w, open); // the area keeps the file open
    assert_eq!(x.read(s, at + 2 * PAGE), Ok(b'c'));
    unmap(&mut x, s, at + PAGE, 2 * PAGE).unwrap();
    assert_eq!(x.areas(s).len(), 2);
    assert_eq!(x.read(s, at + 10), Ok(b'a'));
    assert_eq!(x.read(s, at + PAGE), Err(SIGSEGV));
    assert_eq!(x.read(s, at + 2 * PAGE), Err(SIGSEGV));
    assert_eq!(
        x.shown(s, at + 2 * PAGE),
        None,
        "the kernel's tables lost the page too"
    );
    assert_eq!(
        x.read(s, at + 3 * PAGE),
        Ok(b'd'),
        "the upper half still starts at the right byte of the file"
    );
    assert_eq!(x.read(s, at + 4 * PAGE + 4095), Ok(b'e'));
    // munmap over holes and over nothing is no error; wrong numbers are.
    assert_eq!(unmap(&mut x, s, at, 16 * PAGE), Ok(()));
    assert_eq!(unmap(&mut x, s, at, 16 * PAGE), Ok(()));
    assert_eq!(unmap(&mut x, s, at + 1, PAGE), Err(EINVAL));
    assert_eq!(unmap(&mut x, s, at, 0), Err(EINVAL));
    assert_eq!(
        files::open_count(&x.t.w),
        0,
        "the last area let go of the file"
    );
    assert_eq!(free(&x), before, "pages of a file in place cost nothing");
}

#[test]
fn madvise_dontneed_really_gives_zeros() {
    let content = letters(3);
    let mut x = machine(2048, &[("/etc/data", &content)]);
    let s = x.memory();
    let before = free(&x);
    let at = x.map(s, 0, 4 * PAGE, RW, ANON, None).unwrap();
    for i in 0..4 {
        x.write(s, at + i * PAGE, 7).unwrap();
    }
    assert_eq!(free(&x), before - 4);
    advise(&mut x, s, at + PAGE, 2 * PAGE, MADV_DONTNEED).unwrap();
    assert_eq!(free(&x), before - 2, "the pages went back to the world");
    assert_eq!(x.shown(s, at + PAGE), None);
    assert_eq!(
        [
            x.read(s, at),
            x.read(s, at + PAGE),
            x.read(s, at + 2 * PAGE),
            x.read(s, at + 3 * PAGE)
        ],
        [Ok(7), Ok(0), Ok(0), Ok(7)]
    );
    // MADV_FREE may do the same at once, and here it does.
    advise(&mut x, s, at, PAGE, MADV_FREE).unwrap();
    assert_eq!(x.read(s, at), Ok(0));
    // On a private copy of a file page: the bytes of the file are back.
    let open = x.open("/etc/data", O_RDONLY);
    let f = x
        .map(s, 0, 3 * PAGE, RW, MAP_PRIVATE, Some((open, 0)))
        .unwrap();
    files::release(&mut x.t.w, open);
    assert_eq!(x.write(s, f + PAGE, b'!'), Ok(b'!'));
    advise(&mut x, s, f, 3 * PAGE, MADV_DONTNEED).unwrap();
    assert_eq!(x.read(s, f + PAGE), Ok(b'b'));
    // Shared memory keeps its bytes: they belong to all who share it.
    let sh = x.map(s, 0, PAGE, RW, SHARED_ANON, None).unwrap();
    x.write(s, sh, 5).unwrap();
    advise(&mut x, s, sh, PAGE, MADV_DONTNEED).unwrap();
    assert_eq!(x.read(s, sh), Ok(5));
    // Hints change nothing; an advice that does not exist is refused and counted (8.4).
    for hint in [0, 1, 2, 3, MADV_DONTFORK, MADV_DOFORK, 14, 15, 16, 17] {
        assert_eq!(advise(&mut x, s, at, 4 * PAGE, hint), Ok(()), "hint {hint}");
    }
    assert_eq!(x.read(s, at + 3 * PAGE), Ok(7));
    assert_eq!(advise(&mut x, s, at, PAGE, 77), Err(EINVAL));
    let refused = worldsys::calls::refused_text(&x.t.w);
    assert!(refused.contains("madvise 0x4d 1"), "{refused}");
    assert_eq!(advise(&mut x, s, at + 1, PAGE, MADV_DONTNEED), Err(EINVAL));
    assert_eq!(
        advise(&mut x, s, at, 64 * PAGE, MADV_DONTNEED),
        Err(ENOMEM),
        "a range with a hole: done where there is memory, and the hole is told"
    );
    assert_eq!(x.read(s, at + 3 * PAGE), Ok(0));
}

#[test]
fn mmap_puts_memory_where_linux_puts_it() {
    let mut x = machine(2048, &[]);
    let s = x.memory();
    // Without an address: from the top down, 128 MB below the top of the stack.
    let a = x.map(s, 0, PAGE, RW, ANON, None).unwrap();
    assert_eq!(a, 0x7FFF_F7FF_E000);
    let b = x.map(s, 0, 2 * PAGE, RW, ANON, None).unwrap();
    assert_eq!(b + 2 * PAGE, a, "the next one lies right below");
    assert_eq!(
        x.areas(s),
        vec![(b, a + PAGE, RW)],
        "neighbours of the same kind are one area"
    );
    // A wish is taken where it is free, rounded up to a page.
    assert_eq!(
        x.map(s, 0x1234_5005, 2 * PAGE, RW, ANON, None),
        Ok(0x1234_6000)
    );
    let elsewhere = x.map(s, 0x1234_6000, PAGE, RW, ANON, None).unwrap();
    assert_eq!(
        elsewhere + PAGE,
        b,
        "a wish that is taken already: the highest free room"
    );
    // A fixed address is taken as it is, and replaces what was there.
    x.write(s, 0x1234_6000, 5).unwrap();
    assert_eq!(
        x.map(s, 0x1234_6000, PAGE, RW, ANON | MAP_FIXED, None),
        Ok(0x1234_6000)
    );
    assert_eq!(x.shown(s, 0x1234_6000), None);
    assert_eq!(x.read(s, 0x1234_6000), Ok(0));
    assert_eq!(
        x.read(s, 0x1234_7000),
        Ok(0),
        "the page behind it was not replaced and is still there"
    );
    assert_eq!(
        x.map(s, 0x1234_6000, PAGE, RW, ANON | MAP_FIXED_NOREPLACE, None),
        Err(EEXIST)
    );
    assert_eq!(
        x.map(s, 0x2000_0000, PAGE, RW, ANON | MAP_FIXED_NOREPLACE, None),
        Ok(0x2000_0000)
    );
    assert_eq!(
        x.map(s, 0x1234_5001, PAGE, RW, ANON | MAP_FIXED, None),
        Err(EINVAL)
    );
    assert_eq!(
        x.map(
            s,
            abi::USER_TOP - PAGE,
            2 * PAGE,
            RW,
            ANON | MAP_FIXED,
            None
        ),
        Err(ENOMEM)
    );
    // The whole range below USER_TOP can be used (5.4), the lowest page too.
    assert_eq!(
        x.map(s, abi::USER_TOP - PAGE, PAGE, RW, ANON | MAP_FIXED, None),
        Ok(abi::USER_TOP - PAGE)
    );
    assert_eq!(x.write(s, abi::USER_TOP - 1, 4), Ok(4));
    assert_eq!(x.map(s, 0, PAGE, RW, ANON | MAP_FIXED, None), Ok(0));
    assert_eq!(x.write(s, 8, 4), Ok(4));
    assert_eq!(x.map(s, 0, 0, RW, ANON, None), Err(EINVAL));
    assert_eq!(
        x.map(s, 0, PAGE, RW, MAP_ANONYMOUS, None),
        Err(EINVAL),
        "neither shared nor private"
    );
    let low = x.map(s, 0, PAGE, RW, ANON | MAP_32BIT, None).unwrap();
    assert!((0x4000_0000..0x8000_0000).contains(&low), "{low:#x}");
    // Memory is promised freely (8.5): far more than the world has.
    let huge = x
        .map(s, 0, 32 << 30, RW, ANON | MAP_NORESERVE, None)
        .unwrap();
    assert_eq!(x.write(s, huge + (31 << 30), 1), Ok(1));
}

#[test]
fn shared_memory_without_a_file_is_one_memory_for_parent_and_child() {
    let mut x = machine(2048, &[]);
    let s = x.memory();
    let before = free(&x);
    let at = x.map(s, 0, 4 * PAGE, RW, SHARED_ANON, None).unwrap();
    assert_eq!(x.write(s, at, 1), Ok(1));
    let c = x.fork(s);
    assert_eq!(x.read(c, at), Ok(1));
    // A page that neither had touched before the fork is still the same page for both.
    assert_eq!(x.write(c, at + PAGE, 2), Ok(2));
    assert_eq!(x.read(s, at + PAGE), Ok(2));
    assert_eq!(x.write(s, at, 3), Ok(3));
    assert_eq!(x.read(c, at), Ok(3));
    assert_eq!(
        x.shown(s, at).unwrap().0,
        x.shown(c, at).unwrap().0,
        "one world page"
    );
    assert_eq!(x.t.w.mem.stats.copies, 0, "nothing was copied");
    assert_eq!(free(&x), before - 2);
    // A grandchild shares it too; a part that one of them unmaps stays for the others.
    let g = x.fork(c);
    unmap(&mut x, c, at, 2 * PAGE).unwrap();
    assert_eq!(x.read(c, at), Err(SIGSEGV));
    assert_eq!(x.write(g, at + 2 * PAGE, 9), Ok(9));
    assert_eq!(x.read(s, at + 2 * PAGE), Ok(9));
    assert_eq!(x.read(c, at + 2 * PAGE), Ok(9));
    // It lives as long as one of them has it.
    mem::release(&mut x.t.w, s);
    mem::release(&mut x.t.w, g);
    assert_eq!(x.read(c, at + 2 * PAGE), Ok(9));
    assert_eq!(x.t.w.mem.shared_count(), 1);
    mem::release(&mut x.t.w, c);
    assert_eq!((x.t.w.mem.shared_count(), free(&x)), (0, before));
    // /dev/zero is the old way to ask for the same.
    let s = x.memory();
    let zero = x.open("/dev/zero", O_RDWR);
    let shared = x.map(s, 0, PAGE, RW, MAP_SHARED, Some((zero, 0))).unwrap();
    let private = x.map(s, 0, PAGE, RW, MAP_PRIVATE, Some((zero, 0))).unwrap();
    files::release(&mut x.t.w, zero);
    let c = x.fork(s);
    x.write(c, shared, 6).unwrap();
    x.write(c, private, 6).unwrap();
    assert_eq!((x.read(s, shared), x.read(s, private)), (Ok(6), Ok(0)));
}

#[test]
fn a_shared_file_is_written_through_memory_and_a_private_one_is_not() {
    let mut x = machine(2048, &[]);
    x.file("/tmp/f", &[b'x'; 2 * 4096], 0o644);
    let ino = x.t.w.files.walk(files::ROOT, b"/tmp/f", true).unwrap();
    let from_file = |x: &mut Machine, at: u64| {
        let mut byte = [0u8];
        files::read_node(&mut x.t.w, ino, at, &mut byte).unwrap();
        byte[0]
    };
    let (a, b) = (x.memory(), x.memory());
    let before = free(&x);
    let open = x.open("/tmp/f", O_RDWR);
    let shared = x
        .map(a, 0, 2 * PAGE, RW, MAP_SHARED, Some((open, 0)))
        .unwrap();
    let private = x
        .map(b, 0, 2 * PAGE, RW, MAP_PRIVATE, Some((open, 0)))
        .unwrap();
    // A write through shared memory is a write into the file.
    assert_eq!(x.write(a, shared + 5, b'Y'), Ok(b'Y'));
    assert_eq!(from_file(&mut x, 5), b'Y');
    assert_eq!(free(&x), before, "the file's own pages, in place");
    // A write into the file is seen through both kinds of memory.
    assert_eq!(
        files::write(&mut x.t.w, open, Some(4096), b"Z"),
        worldsys::Io::Done(1)
    );
    assert_eq!(
        (x.read(a, shared + PAGE), x.read(b, private + PAGE)),
        (Ok(b'Z'), Ok(b'Z'))
    );
    assert_eq!(x.read(b, private + 5), Ok(b'Y'));
    // A write through private memory stays private.
    assert_eq!(x.write(b, private + 5, b'Q'), Ok(b'Q'));
    assert_eq!(
        (from_file(&mut x, 5), x.read(a, shared + 5)),
        (b'Y', Ok(b'Y'))
    );
    assert_eq!(free(&x), before - 1, "one page was copied for it");
    // ... and from then on that page no longer follows the file.
    x.write(a, shared + 6, b'W').unwrap();
    assert_eq!(
        (x.read(b, private + 6), x.read(b, private + 5)),
        (Ok(b'x'), Ok(b'Q'))
    );
    files::release(&mut x.t.w, open);
    // Shared and writable needs a file that was opened for both.
    let read_only = x.open("/tmp/f", O_RDONLY);
    assert_eq!(
        x.map(a, 0, PAGE, RW, MAP_SHARED, Some((read_only, 0))),
        Err(EACCES)
    );
    let looked = x
        .map(a, 0, PAGE, R, MAP_SHARED, Some((read_only, 0)))
        .unwrap();
    assert_eq!(protect(&mut x, a, looked, PAGE, RW), Err(EACCES));
    assert_eq!(
        x.map(a, 0, PAGE, RW, MAP_PRIVATE, Some((read_only, 0)))
            .map(|_| ()),
        Ok(())
    );
    assert_eq!(
        x.map(a, 0, PAGE, R, MAP_PRIVATE, Some((read_only, 5))),
        Err(EINVAL),
        "the place in the file must be a whole page"
    );
    files::release(&mut x.t.w, read_only);
    let write_only = x.open("/tmp/f", O_WRONLY);
    assert_eq!(
        x.map(a, 0, PAGE, R, MAP_PRIVATE, Some((write_only, 0))),
        Err(EACCES)
    );
    files::release(&mut x.t.w, write_only);
    // Behind the end of the file there is nothing: SIGBUS, as on Linux.
    let open = x.open("/tmp/f", O_RDONLY);
    let long = x
        .map(a, 0, 4 * PAGE, R, MAP_PRIVATE, Some((open, 0)))
        .unwrap();
    files::release(&mut x.t.w, open);
    assert_eq!(
        (x.read(a, long + PAGE), x.read(a, long + 2 * PAGE)),
        (Ok(b'Z'), Err(SIGBUS))
    );
    // What cannot be mapped says so at once.
    let folder = x.open("/tmp", O_RDONLY);
    assert_eq!(
        x.map(a, 0, PAGE, R, MAP_PRIVATE, Some((folder, 0))),
        Err(ENODEV)
    );
    files::release(&mut x.t.w, folder);
    let null = x.open("/dev/null", O_RDWR);
    assert_eq!(
        x.map(a, 0, PAGE, R, MAP_PRIVATE, Some((null, 0))),
        Err(ENODEV)
    );
    files::release(&mut x.t.w, null);
    mem::release(&mut x.t.w, a);
    mem::release(&mut x.t.w, b);
    assert_eq!(files::open_count(&x.t.w), 0);
    assert_eq!(free(&x), before);
}

#[test]
fn a_file_that_is_removed_or_cut_stays_in_the_memory_that_mapped_it() {
    let mut x = machine(2048, &[]);
    x.file("/tmp/f", &[b'x'; 20 * 4096], 0o644);
    let s = x.memory();
    let before = free(&x);
    let open = x.open("/tmp/f", O_RDWR);
    let at = x
        .map(
            s,
            0x5000_0000,
            20 * PAGE,
            RW,
            MAP_PRIVATE | MAP_FIXED,
            Some((open, 0)),
        )
        .unwrap();
    // One touch brings the 64 KB around it: pages 0 to 15 of the file.
    assert_eq!(x.read(s, at), Ok(b'x'));
    // The file is cut to nothing: it gives its pages up. The memory still holds those it has.
    let ino = x.t.w.files.walk(files::ROOT, b"/tmp/f", true).unwrap();
    files::truncate_node(&mut x.t.w, ino, 0).unwrap();
    files::release(&mut x.t.w, open);
    assert_eq!(x.read(s, at + 15 * PAGE + 1), Ok(b'x'));
    assert_eq!(
        free(&x),
        before + 4,
        "the four pages that this memory did not have are free"
    );
    // Now this memory is their only holder and may write them in place: no copy.
    assert_eq!(x.write(s, at, b'y'), Ok(b'y'));
    assert_eq!((x.t.w.mem.stats.copies, free(&x)), (0, before + 4));
    assert_eq!(
        x.read(s, at + 16 * PAGE),
        Err(SIGBUS),
        "the file ends before this page now"
    );
    mem::release(&mut x.t.w, s);
    assert_eq!(free(&x), before + 20);
}

#[test]
fn a_stack_grows_down_as_it_is_used() {
    let mut x = machine(2048, &[]);
    let s = x.memory();
    let top = 0x7000_0000_0000u64;
    let stack = ANON | MAP_FIXED | MAP_GROWSDOWN;
    x.map(s, top - 4 * PAGE, 4 * PAGE, RW, stack, None).unwrap();
    assert_eq!(x.write(s, top - 8, 1), Ok(1));
    // One page below it: the stack grows.
    assert_eq!(x.write(s, top - 5 * PAGE, 2), Ok(2));
    assert_eq!(x.areas(s), vec![(top - 5 * PAGE, top, RW)]);
    // Far below, but within its room: it grows to there. Only touched pages cost a page.
    let before = free(&x);
    assert_eq!(x.read(s, top - 1000 * PAGE + 5), Ok(0));
    assert_eq!(x.areas(s), vec![(top - 1000 * PAGE, top, RW)]);
    assert_eq!(free(&x), before - 1);
    // A call that writes below the stack makes it grow too (the frame of a signal handler).
    mem::put(&mut x.t.w, s, top - 1200 * PAGE - 3, b"across").unwrap();
    assert_eq!(x.read(s, top - 1200 * PAGE), Ok(b'o'));
    // Not beyond its room of 8 MB.
    assert_eq!(x.write(s, top - STACK_ROOM - PAGE, 3), Err(SIGSEGV));
    assert_eq!(x.write(s, top - STACK_ROOM, 3), Ok(3));
    // Memory that does not grow down does not grow.
    let plain = x
        .map(s, 0x1000_0000, PAGE, RW, ANON | MAP_FIXED, None)
        .unwrap();
    assert_eq!(x.read(s, plain - 1), Err(SIGSEGV));
    // It keeps its distance from the mapping below it (256 pages), as on Linux.
    let top = 0x6000_0000_0000u64;
    x.map(s, top - PAGE, PAGE, RW, stack, None).unwrap();
    x.map(s, top - 400 * PAGE, PAGE, RW, ANON | MAP_FIXED, None)
        .unwrap();
    assert_eq!(
        x.write(s, top - 300 * PAGE, 1),
        Err(SIGSEGV),
        "too near to the mapping below"
    );
    assert_eq!(x.write(s, top - 143 * PAGE, 1), Ok(1));
    // mprotect "from the start of the stack down to here" (what the C library asks for a runnable stack).
    assert_eq!(
        protect(&mut x, s, top - PAGE, PAGE, RWX | PROT_GROWSDOWN),
        Ok(())
    );
    assert!(x.areas(s).contains(&(top - 143 * PAGE, top, RWX)));
    assert_eq!(
        protect(&mut x, s, plain, PAGE, RWX | PROT_GROWSDOWN),
        Err(EINVAL)
    );
    // A growing mapping must be private memory without a file.
    assert_eq!(
        x.map(s, 0, PAGE, RW, SHARED_ANON | MAP_GROWSDOWN, None),
        Err(EINVAL)
    );
}

#[test]
fn brk_moves_the_end_of_the_heap() {
    let mut x = machine(2048, &[]);
    let s = x.memory();
    let heap = 0x60_0000u64;
    mem::with(&mut x.t.w, s, |m, _| (m.brk_start, m.brk) = (heap, heap)).unwrap();
    let brk = |x: &mut Machine, to: u64| mem::with(&mut x.t.w, s, |m, w| m.brk(w, to)).unwrap();
    assert_eq!(brk(&mut x, 0), heap, "asking for 0 tells where it is");
    assert_eq!(brk(&mut x, heap + 0x2345), heap + 0x2345);
    assert_eq!(x.write(s, heap + 0x2000, 7), Ok(7));
    assert_eq!(
        x.read(s, heap + 0x2FFF),
        Ok(0),
        "the rest of the last page can be used"
    );
    assert_eq!(x.read(s, heap + 0x3000), Err(SIGSEGV));
    let label = mem::with(&mut x.t.w, s, |m, _| {
        let (start, area) = m.area_at(heap).unwrap();
        m.label(start, &area)
    });
    assert_eq!(label, Ok("[heap]"));
    // Growing more keeps what is there; it is one area.
    assert_eq!(brk(&mut x, heap + 0x8000), heap + 0x8000);
    assert_eq!(x.read(s, heap + 0x2000), Ok(7));
    assert_eq!(x.areas(s), vec![(heap, heap + 0x8000, RW)]);
    // Shrinking gives pages back.
    let before = free(&x);
    assert_eq!(brk(&mut x, heap + 0x800), heap + 0x800);
    assert_eq!(free(&x), before + 1);
    assert_eq!(x.read(s, heap + 0x2000), Err(SIGSEGV));
    assert_eq!(brk(&mut x, heap + 0x3000), heap + 0x3000);
    assert_eq!(
        x.read(s, heap + 0x2000),
        Ok(0),
        "and memory that comes back is zero"
    );
    assert_eq!(
        brk(&mut x, 0x10),
        heap + 0x3000,
        "below its start it stays where it is"
    );
    // It does not grow into another mapping, and keeps one page away from it, as on Linux.
    x.map(s, heap + 0x10_0000, PAGE, RW, ANON | MAP_FIXED, None)
        .unwrap();
    assert_eq!(brk(&mut x, heap + 0x20_0000), heap + 0x3000);
    assert_eq!(brk(&mut x, heap + 0x10_0000), heap + 0x3000);
    assert_eq!(brk(&mut x, heap + 0xF_F000), heap + 0xF_F000);
}

// ----- 2. files in place, 3. fork ---------------------------------------------------

#[test]
fn a_fault_on_a_file_brings_its_neighbours_and_copies_nothing() {
    let content = letters(40);
    let mut x = machine(2048, &[("/etc/data", &content)]);
    let s = x.memory();
    let before = free(&x);
    let open = x.open("/etc/data", O_RDONLY);
    let file_page = files::page(&mut x.t.w, open, 0).unwrap();
    let at = x
        .map(
            s,
            0x5000_0000,
            40 * PAGE,
            RX,
            MAP_PRIVATE | MAP_FIXED,
            Some((open, 0)),
        )
        .unwrap();
    files::release(&mut x.t.w, open);
    assert_eq!(x.touch(s, at + 17 * PAGE, Touch::Run), Ok(b'r'));
    assert_eq!(x.t.w.mem.stats.faults, 1);
    // The 64 KB around the fault are shown, each the file's own page, read-only.
    for i in 16..32 {
        assert_eq!(
            x.shown(s, at + i * PAGE),
            Some((file_page + i as u32, MAP_RUN)),
            "page {i}"
        );
    }
    assert_eq!(
        (x.shown(s, at + 15 * PAGE), x.shown(s, at + 32 * PAGE)),
        (None, None)
    );
    assert_eq!(x.k.borrow().maps, 1, "one MAP call for all of them");
    assert_eq!(free(&x), before, "no page was taken");
    for i in 16..32 {
        assert_eq!(
            x.touch(s, at + i * PAGE, Touch::Read),
            Ok(b'a' + (i % 26) as u8)
        );
    }
    assert_eq!(x.t.w.mem.stats.faults, 1, "and no more faults for them");
    // Memory without a file gets one page for one fault: nothing is taken ahead.
    let anon = x
        .map(s, 0x6000_0000, 32 * PAGE, RW, ANON | MAP_FIXED, None)
        .unwrap();
    x.write(s, anon + 5 * PAGE, 1).unwrap();
    assert_eq!(free(&x), before - 1);
    assert_eq!(x.shown(s, anon + 4 * PAGE), None);
}

#[test]
#[cfg_attr(feature = "bad_cow", should_panic)] // the broken build of test W19 must fail here
fn fork_copies_a_page_only_when_one_side_writes_it() {
    let mut x = machine(2048, &[]);
    let p = x.memory();
    let at = x.map(p, 0, 8 * PAGE, RW, ANON, None).unwrap();
    for i in 0..8 {
        x.write(p, at + i * PAGE, 10 + i as u8).unwrap();
    }
    let before = free(&x);
    let c = x.fork(p);
    assert_eq!(free(&x), before, "fork copies no page");
    // MAP has replaced the parent's mappings: it may not write them any more without a copy.
    for i in 0..8 {
        assert_eq!(x.shown(p, at + i * PAGE).unwrap().1, 0, "parent, page {i}");
        assert_eq!(
            x.shown(c, at + i * PAGE),
            x.shown(p, at + i * PAGE),
            "the child starts with the same pages"
        );
    }
    // The child writes one page: it gets a copy, the parent keeps the old page.
    assert_eq!(x.write(c, at, 99), Ok(99));
    assert_eq!((x.read(p, at), x.read(c, at)), (Ok(10), Ok(99)));
    assert_eq!((free(&x), x.t.w.mem.stats.copies), (before - 1, 1));
    // The parent is the only holder of that page now: it writes it in place.
    assert_eq!(x.write(p, at, 11), Ok(11));
    assert_eq!((free(&x), x.t.w.mem.stats.copies), (before - 1, 1));
    assert_eq!(x.read(c, at), Ok(99));
    // The parent writes another page first: then it is the parent that gets the copy.
    assert_eq!(x.write(p, at + PAGE, 12), Ok(12));
    assert_eq!((x.read(c, at + PAGE), x.t.w.mem.stats.copies), (Ok(11), 2));
    // A third process: the page has three holders, and each writer gets its own.
    let g = x.fork(c);
    x.write(g, at + 2 * PAGE, 1).unwrap();
    x.write(c, at + 2 * PAGE, 2).unwrap();
    assert_eq!(
        [
            x.read(p, at + 2 * PAGE),
            x.read(c, at + 2 * PAGE),
            x.read(g, at + 2 * PAGE)
        ],
        [Ok(12), Ok(2), Ok(1)]
    );
    // A page is free when its last holder is gone.
    let now = free(&x);
    mem::release(&mut x.t.w, g);
    assert_eq!(
        free(&x),
        now + 1,
        "only the page that the grandchild had alone"
    );
    mem::release(&mut x.t.w, c);
    mem::release(&mut x.t.w, p);
    assert_eq!(free(&x), before + 8);
    assert_eq!(x.k.borrow().frames(), 0, "and every space is cleared");
}

#[test]
#[cfg_attr(feature = "bad_cow", should_panic)] // the broken build of test W19 must fail here
fn when_a_child_ends_its_parent_may_write_again_without_a_fault() {
    let mut x = machine(2048, &[]);
    let p = x.memory();
    let at = x.map(p, 0, 4 * PAGE, RW, ANON, None).unwrap();
    for i in 0..4 {
        x.write(p, at + i * PAGE, 1).unwrap();
    }
    let c = x.fork(p);
    x.write(c, at, 2).unwrap(); // the child has its own copy of this one
    assert_eq!(x.shown(p, at + PAGE).unwrap().1, 0);
    let faults = x.t.w.mem.stats.faults;
    mem::release(&mut x.t.w, c); // exit, or execve
    for i in 1..4 {
        assert_eq!(x.shown(p, at + i * PAGE).unwrap().1, MAP_WRITE, "page {i}");
        assert_eq!(x.write(p, at + i * PAGE, 3), Ok(3));
    }
    assert_eq!(x.t.w.mem.stats.faults, faults, "no fault was needed");
    // The page that the child had copied was the parent's alone since then; one fault gives it back.
    assert_eq!(x.write(p, at, 3), Ok(3));
    assert_eq!(x.t.w.mem.stats.copies, 1);
}

#[test]
fn madvise_can_keep_memory_from_a_child_or_give_it_to_the_child_empty() {
    let mut x = machine(2048, &[]);
    let p = x.memory();
    let at = x
        .map(p, 0x7000_0000, 6 * PAGE, RW, ANON | MAP_FIXED, None)
        .unwrap();
    for i in 0..6 {
        x.write(p, at + i * PAGE, 5).unwrap();
    }
    advise(&mut x, p, at, 2 * PAGE, MADV_DONTFORK).unwrap();
    advise(&mut x, p, at + 2 * PAGE, 2 * PAGE, MADV_WIPEONFORK).unwrap();
    let c = x.fork(p);
    assert_eq!(
        x.read(c, at),
        Err(SIGSEGV),
        "the child does not have this memory"
    );
    assert_eq!(
        x.read(c, at + 2 * PAGE),
        Ok(0),
        "the child has this memory, but empty"
    );
    assert_eq!(x.write(c, at + 3 * PAGE, 1), Ok(1));
    assert_eq!(x.read(c, at + 4 * PAGE), Ok(5));
    assert_eq!(
        (x.read(p, at), x.read(p, at + 3 * PAGE)),
        (Ok(5), Ok(5)),
        "the parent keeps everything"
    );
    // Both can be taken back.
    advise(&mut x, p, at, 2 * PAGE, MADV_DOFORK).unwrap();
    advise(&mut x, p, at + 2 * PAGE, 2 * PAGE, MADV_KEEPONFORK).unwrap();
    assert_eq!(x.areas(p), vec![(at, at + 6 * PAGE, RW)], "one area again");
    let c2 = x.fork(p);
    assert_eq!((x.read(c2, at), x.read(c2, at + 2 * PAGE)), (Ok(5), Ok(5)));
    // Wiping is only for private memory without a file.
    let sh = x.map(p, 0, PAGE, RW, SHARED_ANON, None).unwrap();
    assert_eq!(advise(&mut x, p, sh, PAGE, MADV_WIPEONFORK), Err(EINVAL));
    // MADV_POPULATE_WRITE makes the pages now.
    let fresh = x.map(p, 0, 3 * PAGE, RW, ANON, None).unwrap();
    let before = free(&x);
    advise(&mut x, p, fresh, 3 * PAGE, MADV_POPULATE_WRITE).unwrap();
    assert_eq!(free(&x), before - 3);
}

#[test]
fn execve_in_a_child_and_vfork_leave_the_parent_whole() {
    // vfork: parent and child use one memory until the child has its own program.
    let mut x = machine(2048, &[]);
    let p = x.memory();
    let at = x.map(p, 0, PAGE, RW, ANON, None).unwrap();
    x.write(p, at, 1).unwrap();
    let before = free(&x);
    mem::share(&mut x.t.w, p); // the child of vfork
    x.write(p, at, 2).unwrap(); // the child writes into the same memory
    mem::release(&mut x.t.w, p); // the child calls execve: one user less
    assert_eq!(
        (x.read(p, at), free(&x)),
        (Ok(2), before),
        "the memory is still there for the parent"
    );
    mem::release(&mut x.t.w, p);
    assert_eq!(free(&x), before + 1);
    assert_eq!(
        mem::get(&mut x.t.w, p, at, &mut [0]),
        Err(EFAULT),
        "now it is gone"
    );
}

// ----- 4. the limits of the kernel side ------------------------------------------------

#[test]
fn at_most_256_memories_exist_at_once() {
    let mut x = machine(2048, &[]);
    let all: Vec<u32> = (0..abi::MAX_SPACES).map(|_| x.memory()).collect();
    assert_eq!(
        Memory::new(&mut x.t.w).err(),
        Some(EAGAIN),
        "fork answers 'try again'"
    );
    assert_eq!(x.t.w.mem.spaces().len(), 256);
    mem::release(&mut x.t.w, all[7]);
    let again = Memory::new(&mut x.t.w).unwrap();
    assert_eq!(again.space, 7, "a space that was given back is used again");
    mem::discard(&mut x.t.w, again);
    assert_eq!(
        x.k.borrow().clears,
        0,
        "a memory that never showed a page costs no kernel call"
    );
}

#[test]
fn a_full_pool_of_page_tables_is_no_error_for_any_program() {
    let mut x = machine(2048, &[]);
    // Each space below needs 7 table frames: two places far apart. Four of them do not fit into 16.
    x.k.borrow_mut().pool = 16;
    let spaces: Vec<u32> = (0..4).map(|_| x.memory()).collect();
    let (low, high) = (0x1000_0000u64, 0x7000_0000_0000u64);
    for &s in &spaces {
        x.map(s, low, 2 * PAGE, RW, ANON | MAP_FIXED, None).unwrap();
        x.map(s, high, 2 * PAGE, RW, ANON | MAP_FIXED, None)
            .unwrap();
    }
    for round in 0..3u8 {
        for (i, &s) in spaces.iter().enumerate() {
            let value = round * 10 + i as u8;
            assert_eq!(x.write(s, low, value), Ok(value));
            assert_eq!(x.write(s, high + PAGE, value), Ok(value));
        }
        for (i, &s) in spaces.iter().enumerate() {
            let value = round * 10 + i as u8;
            assert_eq!(
                (x.read(s, low), x.read(s, high + PAGE)),
                (Ok(value), Ok(value))
            );
        }
    }
    let k = x.k.borrow();
    assert!(k.peak <= 16, "the pool was never overdrawn: {}", k.peak);
    assert!(
        x.t.w.mem.stats.cleared_for_room > 0,
        "tables were cleared to make room"
    );
}

#[test]
fn tables_are_taken_first_from_the_space_that_faulted_longest_ago() {
    let mut x = machine(2048, &[]);
    x.k.borrow_mut().pool = 12; // three spaces with one page each
    let spaces: Vec<u32> = (0..4).map(|_| x.memory()).collect();
    for &s in &spaces {
        x.map(s, 0x1000_0000, PAGE, RW, ANON | MAP_FIXED, None)
            .unwrap();
    }
    for &s in &spaces[..3] {
        x.write(s, 0x1000_0000, s as u8 + 1).unwrap();
    }
    assert_eq!(x.k.borrow().frames(), 12);
    // The second one runs again, so the first is the one that faulted longest ago.
    x.map(spaces[1], 0x1000_1000, PAGE, RW, ANON | MAP_FIXED, None)
        .unwrap();
    x.write(spaces[1], 0x1000_1000, 9).unwrap();
    // A fourth space needs tables. Those of the first go; the others stay.
    assert_eq!(x.write(spaces[3], 0x1000_0000, 4), Ok(4));
    let shown: Vec<usize> = spaces.iter().map(|&s| x.k.borrow().count(s)).collect();
    assert_eq!(shown, vec![0, 2, 1, 1]);
    assert_eq!(x.t.w.mem.stats.cleared_for_room, 1);
    // The first one is not harmed: its page comes back when it runs, at the cost of the next oldest.
    assert_eq!(x.read(spaces[0], 0x1000_0000), Ok(1));
    assert_eq!(x.k.borrow().count(spaces[2]), 0);
}

#[test]
fn one_program_alone_can_use_more_places_than_the_pool_has_tables() {
    let mut x = machine(2048, &[]);
    x.k.borrow_mut().pool = 8;
    let s = x.memory();
    // 20 pages, each in another gigabyte: each needs two tables of its own.
    let at = |i: u64| 0x10_0000_0000 + i * (1 << 30);
    for i in 0..20 {
        x.map(s, at(i), PAGE, RW, ANON | MAP_FIXED, None).unwrap();
        assert_eq!(x.write(s, at(i), i as u8 + 1), Ok(i as u8 + 1));
    }
    for round in 0..2 {
        for i in 0..20 {
            assert_eq!(x.read(s, at(i)), Ok(i as u8 + 1), "round {round}, page {i}");
        }
    }
    assert!(x.k.borrow().peak <= 8);
    // UNMAP gives no table back (5.4): only clearing the space does. The world kernel did that.
    assert!(x.k.borrow().clears > 0 && x.t.w.mem.stats.cleared_for_room > 0);
    // If not even one page fits, the program ends with a clear line in the log; the world kernel goes on.
    x.k.borrow_mut().pool = 3;
    x.k.borrow_mut().empty(s);
    assert_eq!(x.read(s, at(0)), Err(SIGKILL));
    x.k.borrow_mut().pool = 8;
    assert_eq!(x.read(s, at(0)), Ok(1));
}

#[test]
fn a_space_that_the_kernel_emptied_gets_its_last_pages_back_at_one_fault() {
    let mut x = machine(2048, &[]);
    let s = x.memory();
    let at = x.map(s, 0, 40 * PAGE, RW, ANON, None).unwrap();
    for i in 0..40 {
        x.write(s, at + i * PAGE, i as u8).unwrap();
    }
    for exact in [true, false] {
        x.exact = exact;
        // Spaces are a cache (section 7): the kernel empties this one and tells nobody.
        x.k.borrow_mut().empty(s);
        let (faults, maps) = (x.t.w.mem.stats.faults, x.k.borrow().maps);
        assert_eq!(x.write(s, at + 3 * PAGE, 3), Ok(3));
        assert_eq!(x.k.borrow().count(s), 40, "all 40 pages are shown again");
        assert_eq!(x.t.w.mem.stats.faults, faults + 1, "after one fault");
        assert_eq!(x.k.borrow().maps, maps + 1, "with one MAP call");
        for i in 0..40 {
            assert_eq!(
                x.read(s, at + i * PAGE),
                Ok(i as u8),
                "no page was changed or made new"
            );
        }
        assert_eq!(x.shown(s, at + 39 * PAGE).unwrap().1, MAP_WRITE);
    }
    assert_eq!(x.t.w.mem.stats.emptied, 2);
    // The same after a put-back: PUT empties every space (section 7), and the loop tells mem.rs.
    for space in 0..abi::MAX_SPACES {
        x.k.borrow_mut().empty(space);
    }
    mem::after_put_back(&mut x.t.w);
    let faults = x.t.w.mem.stats.faults;
    assert_eq!(x.read(s, at + 20 * PAGE), Ok(20));
    assert_eq!(
        (x.k.borrow().count(s), x.t.w.mem.stats.faults),
        (40, faults + 1)
    );
}

#[test]
fn a_big_program_gets_back_only_what_it_used_last() {
    let mut x = machine(8192, &[]);
    let s = x.memory();
    let at = x.map(s, 0, 2000 * PAGE, RW, ANON, None).unwrap();
    for i in 0..2000 {
        x.write(s, at + i * PAGE, 1).unwrap();
    }
    x.k.borrow_mut().empty(s);
    let entries = x.k.borrow().entries;
    assert_eq!(x.read(s, at + 1999 * PAGE), Ok(1));
    let again = x.k.borrow().entries - entries;
    assert!(
        (256..=1024).contains(&again),
        "{again} pages were shown again, not all 2000"
    );
    // What it did not get back comes by its own fault.
    assert_eq!(x.read(s, at), Ok(1));
}

// ----- 5. world pages are the only memory there is ----------------------------------------

#[test]
fn when_the_world_is_full_the_biggest_process_ends_and_the_world_kernel_goes_on() {
    let mut x = machine(2048, &[]);
    let (big, small) = (x.t.start(), x.t.start());
    let space = |x: &Machine, pid: u32| x.t.w.procs.get(pid).unwrap().space;
    let (big_space, small_space) = (space(&x, big), space(&x, small));
    let all = free(&x) as u64;
    // Memory is promised freely (8.5): each may have far more than the world holds.
    x.t.call(
        big,
        nr("mmap"),
        [0, 64 << 20, RW as u64, ANON as u64, u64::MAX, 0],
    );
    let big_at = x.t.result(big) as u64;
    x.t.call(
        small,
        nr("mmap"),
        [0, 64 << 20, RW as u64, ANON as u64, u64::MAX, 0],
    );
    let small_at = x.t.result(small) as u64;
    assert!(big_at > 0x1000 && small_at > 0x1000 && free(&x) as u64 == all);
    for i in 0..all * 2 / 3 {
        assert_eq!(x.write(big_space, big_at + i * PAGE, 1), Ok(1));
    }
    // The small one goes on until no page is free. Then the one with the most pages ends, not the one that asked.
    let mut i = 0;
    while x.t.lives(big) {
        assert_eq!(
            x.write(small_space, small_at + i * PAGE, 2),
            Ok(2),
            "page {i}"
        );
        i += 1;
        assert!(i < all, "the world never got full");
    }
    assert!(x.t.lives(small));
    assert_eq!(x.t.w.mem.stats.ended_for_room, 1);
    assert!(free(&x) as u64 > all / 2, "its pages are free again");
    assert_eq!(x.read(small_space, small_at), Ok(2));
    let ino =
        x.t.w
            .files
            .walk(files::ROOT, b"/var/pilot/oom", true)
            .unwrap();
    let text = String::from_utf8(files::read_all(&mut x.t.w, ino).unwrap()).unwrap();
    assert_eq!(text.lines().count(), 1, "{text}");
    assert!(
        text.contains(&format!("process {big} (sh) held")) && text.ends_with("signal 9\n"),
        "{text}"
    );
    // Alone, the small one is the biggest. When it fills the world, it is the one that ends.
    let mut last = Ok(2);
    while last == Ok(2) {
        last = x.write(small_space, small_at + i * PAGE, 2);
        i += 1;
        assert!(i < 3 * all, "the world never got full");
    }
    assert_eq!(last, Err(SIGKILL));
    x.t.settle();
    assert!(!x.t.lives(small));
    let text = String::from_utf8(files::read_all(&mut x.t.w, ino).unwrap()).unwrap();
    assert_eq!(text.lines().count(), 2, "{text}");
    // Nothing is lost: every page is free again but those of the note.
    assert!(free(&x) as u64 >= all - 2, "{} of {all}", free(&x));
}

#[test]
fn a_call_that_finds_no_page_fails_and_a_few_pages_are_kept_back() {
    let mut x = machine(2048, &[]);
    x.file("/tmp/small", b"x", 0o644);
    let pid = x.t.start();
    let s = x.t.w.procs.get(pid).unwrap().space;
    x.t.call(
        pid,
        nr("mmap"),
        [0, 64 << 20, RW as u64, ANON as u64, u64::MAX, 0],
    );
    let at = x.t.result(pid) as u64;
    // Fill the world through the program's own touches, but for a few pages.
    let mut i = 0;
    while free(&x) > 0 {
        x.write(s, at + i * PAGE, 1).unwrap();
        i += 1;
    }
    // A file write finds no page: "no space left" (8.5), and nobody is ended for it.
    let open = x.open("/tmp/small", O_WRONLY);
    assert_eq!(
        files::write(&mut x.t.w, open, Some(8192), b"y"),
        worldsys::Io::Fail(ENOSPC)
    );
    files::release(&mut x.t.w, open);
    assert!(x.t.lives(pid));
    // A call of the program that needs a page for its answer fails (here: the read call
    // into memory that it never touched). The program is the biggest, so it ends.
    x.t.call(pid, nr("getcwd"), [at + (i + 10) * PAGE, 100, 0, 0, 0, 0]);
    x.t.settle();
    assert!(!x.t.lives(pid), "it was ended with signal 9");
    let ino =
        x.t.w
            .files
            .walk(files::ROOT, b"/var/pilot/oom", true)
            .unwrap();
    let text = String::from_utf8(files::read_all(&mut x.t.w, ino).unwrap()).unwrap();
    assert!(
        text.contains(&format!("process {pid} ")),
        "the kept pages were enough for the note: {text}"
    );
}

/// The biggest process is the one whose execve asks for the page. It cannot be
/// taken away in the middle of its own call: the call fails, then it ends.
#[test]
fn the_biggest_process_can_ask_for_the_last_page_itself_with_execve() {
    let mut x = machine(2048, &[]);
    let (other, pid) = (x.t.start(), x.t.start());
    let s = x.t.w.procs.get(pid).unwrap().space;
    x.t.poke(pid, 0x1000_0000, b"/bin/sh\0");
    x.t.call(
        pid,
        nr("mmap"),
        [0, 64 << 20, RW as u64, ANON as u64, u64::MAX, 0],
    );
    let at = x.t.result(pid) as u64;
    let mut i = 0;
    while free(&x) > 0 {
        x.write(s, at + i * PAGE, 1).unwrap();
        i += 1;
    }
    x.t.call(pid, nr("execve"), [0x1000_0000, 0, 0, 0, 0, 0]);
    assert!(!x.t.lives(pid), "it was ended with signal 9");
    assert!(x.t.lives(other), "and nobody else");
    assert_eq!(x.t.w.mem.stats.ended_for_room, 1);
    assert_eq!(
        x.t.w.mem.spaces().len(),
        1,
        "the memory that was being built is gone too"
    );
    assert!(free(&x) as u64 >= i - 2, "its pages are free again");
}

// ----- 7. get and put ------------------------------------------------------------------

#[test]
fn calls_read_and_write_memory_across_pages_and_into_pages_that_are_not_there_yet() {
    let content = letters(3);
    let mut x = machine(2048, &[("/etc/data", &content)]);
    let s = x.memory();
    let before = free(&x);
    let at = x.map(s, 0, 4 * PAGE, RW, ANON, None).unwrap();
    // Reading memory that nobody touched gives zeros and takes no page.
    let mut back = vec![1u8; 9000];
    mem::get(&mut x.t.w, s, at + 100, &mut back).unwrap();
    assert!(back.iter().all(|&b| b == 0));
    assert_eq!(free(&x), before);
    // Writing makes the pages, across page ends.
    let text: Vec<u8> = (0..9000u32).map(|i| (i % 251) as u8).collect();
    mem::put(&mut x.t.w, s, at + 100, &text).unwrap();
    assert_eq!(free(&x), before - 3);
    mem::get(&mut x.t.w, s, at + 100, &mut back).unwrap();
    assert_eq!(back, text);
    // What a call wrote is shown to the program at once: it reads it without a fault.
    let faults = x.t.w.mem.stats.faults;
    assert_eq!(x.read(s, at + 100 + 5000), Ok(text[5000]));
    assert_eq!(x.t.w.mem.stats.faults, faults);
    // The ends of what is there.
    assert_eq!(
        mem::get(&mut x.t.w, s, at + 4 * PAGE - 2, &mut [0u8; 4]),
        Err(EFAULT)
    );
    assert_eq!(
        mem::put(&mut x.t.w, s, at + 4 * PAGE - 2, &[1u8; 4]),
        Err(EFAULT)
    );
    assert_eq!(
        x.read(s, at + 4 * PAGE - 1),
        Ok(1),
        "the part that fitted was written, as on Linux"
    );
    assert_eq!(mem::get(&mut x.t.w, s, 0x10, &mut [0u8; 1]), Err(EFAULT));
    assert_eq!(
        mem::get(&mut x.t.w, s, u64::MAX - 1, &mut [0u8; 4]),
        Err(EFAULT)
    );
    assert_eq!(
        mem::get(&mut x.t.w, s, 0x10, &mut []),
        Ok(()),
        "nothing to read is no fault"
    );
    // Rights count for calls as for the program itself.
    let read_only = x.map(s, 0, PAGE, R, ANON, None).unwrap();
    let none = x
        .map(s, 0x3000_0000, PAGE, PROT_NONE, ANON | MAP_FIXED, None)
        .unwrap();
    assert_eq!(mem::put(&mut x.t.w, s, read_only, b"x"), Err(EFAULT));
    assert_eq!(mem::get(&mut x.t.w, s, none, &mut [0u8; 1]), Err(EFAULT));
    // Root may read and write the memory of any process (/proc/PID/mem, 8.3).
    let forced = mem::with(&mut x.t.w, s, |m, w| {
        m.put_as(w, read_only, b"root", true)?;
        m.put_as(w, none + 8, b"root", true)?;
        let mut got = [0u8; 4];
        m.get_as(w, none + 8, &mut got, true)?;
        Ok::<_, i32>(got)
    });
    assert_eq!(forced, Ok(Ok(*b"root")));
    assert_eq!(x.read(s, read_only), Ok(b'r'));
    assert_eq!(
        x.write(s, read_only, 1),
        Err(SIGSEGV),
        "the program's own rights did not change"
    );
    // A file in place: reading takes no page; a forced write goes into a copy, never into the file.
    let open = x.open("/etc/data", O_RDONLY);
    let f = x
        .map(s, 0, 3 * PAGE, R, MAP_PRIVATE, Some((open, 0)))
        .unwrap();
    files::release(&mut x.t.w, open);
    let now = free(&x);
    let mut two = [0u8; 2];
    mem::get(&mut x.t.w, s, f + PAGE - 1, &mut two).unwrap();
    assert_eq!((&two, free(&x)), (b"ab", now));
    mem::with(&mut x.t.w, s, |m, w| m.put_as(w, f, b"Z", true))
        .unwrap()
        .unwrap();
    let ino = x.t.w.files.walk(files::ROOT, b"/etc/data", true).unwrap();
    let mut from_file = [0u8];
    files::read_node(&mut x.t.w, ino, 0, &mut from_file).unwrap();
    assert_eq!((from_file[0], x.read(s, f)), (b'a', Ok(b'Z')));
    // Texts.
    mem::put(&mut x.t.w, s, at + PAGE - 2, b"text\0more").unwrap();
    assert_eq!(
        mem::get_str(&mut x.t.w, s, at + PAGE - 2, 100),
        Ok(b"text".to_vec())
    );
    assert_eq!(
        mem::get_str(&mut x.t.w, s, at + PAGE - 2, 2),
        Err(ENAMETOOLONG)
    );
    assert_eq!(
        mem::read::<u32>(&mut x.t.w, s, at + PAGE - 2),
        Ok(u32::from_le_bytes(*b"text"))
    );
}

#[test]
#[cfg_attr(feature = "bad_cow", should_panic)] // the broken build of test W19 must fail here
fn a_call_that_writes_a_shared_page_gives_the_program_its_copy_at_once() {
    let mut x = machine(2048, &[]);
    let p = x.memory();
    let at = x.map(p, 0, PAGE, RW, ANON, None).unwrap();
    x.write(p, at, 1).unwrap();
    let c = x.fork(p);
    let old = x.shown(c, at).unwrap().0;
    // The world kernel writes into the child's memory (the answer of a call).
    mem::put(&mut x.t.w, c, at + 1, b"\x07").unwrap();
    // The kernel's tables must not go on showing the page that the child shared with its parent.
    let (new, rights) = x.shown(c, at).unwrap();
    assert!(new != old && rights == MAP_WRITE);
    assert_eq!((x.read(c, at + 1), x.read(p, at + 1)), (Ok(7), Ok(0)));
    assert_eq!(x.read(c, at), Ok(1));
}

// ----- devices, and what files.rs may ask ---------------------------------------------------

#[test]
fn dev_world_shows_the_pages_of_the_world_as_they_are() {
    let mut x = machine(2048, &[]);
    let s = x.memory();
    let before = free(&x);
    let world = x.open("/dev/world", O_RDWR);
    // The first page of the world starts with its magic number (8.1).
    let at = x
        .map(s, 0, 2048 * PAGE, RW, MAP_SHARED, Some((world, 0)))
        .unwrap();
    assert_eq!(x.read(s, at), Ok(b'P'));
    assert_eq!(x.shown(s, at), Some((0, MAP_WRITE)));
    // Root writes any byte of the world through it, and sees every change in it.
    let page = x.t.w.mem.pages.alloc().unwrap();
    x.t.w.mem.pages.bytes(page)[9] = 42;
    assert_eq!(x.read(s, at + page as u64 * PAGE + 9), Ok(42));
    assert_eq!(x.write(s, at + page as u64 * PAGE + 10, 43), Ok(43));
    assert_eq!(x.t.w.mem.pages.bytes(page)[10], 43);
    // The mapping holds no page: what it looked at stays as free or as held as it was.
    assert_eq!(x.t.w.mem.pages.holders(page), 1);
    x.t.w.mem.pages.release(page);
    let private = x
        .map(s, 0, PAGE, RW, MAP_PRIVATE, Some((world, 0)))
        .unwrap();
    assert_eq!(x.write(s, private, b'Q'), Ok(b'Q'));
    assert_eq!(
        x.read(s, at),
        Ok(b'P'),
        "a private mapping writes into its own copy"
    );
    files::release(&mut x.t.w, world);
    mem::release(&mut x.t.w, s);
    assert_eq!(free(&x), before);
}

#[test]
fn a_file_that_runs_is_known() {
    let content = letters(2);
    let mut x = machine(2048, &[("/etc/data", &content), ("/etc/other", "x")]);
    let s = x.memory();
    let ino = |x: &Machine, path: &str| {
        x.t.w
            .files
            .walk(files::ROOT, path.as_bytes(), true)
            .unwrap()
    };
    let (data, other) = (ino(&x, "/etc/data"), ino(&x, "/etc/other"));
    assert!(!mem::runs_now(&x.t.w, data));
    let open = x.open("/etc/data", O_RDONLY);
    let at = x.map(s, 0, PAGE, RX, MAP_PRIVATE, Some((open, 0))).unwrap();
    files::release(&mut x.t.w, open);
    assert!(mem::runs_now(&x.t.w, data) && !mem::runs_now(&x.t.w, other));
    unmap(&mut x, s, at, PAGE).unwrap();
    assert!(!mem::runs_now(&x.t.w, data));
}
