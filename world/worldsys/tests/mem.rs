//! mem.rs on an ordinary computer: world pages, and the memory of a process
//! with a fake kernel under it.

use worldsys::linux::*;
use worldsys::mem::{self, Memory, PAGE};
use worldsys::testing::{self, TestWorld};

const ANON: u32 = MAP_PRIVATE | MAP_ANONYMOUS;
const RW: u32 = PROT_READ | PROT_WRITE;

/// What the fake kernel's tables show for a page of a space: (world page, rights).
fn shown(t: &TestWorld, space: u32, at: u64) -> Option<(u32, u32)> {
    t.k.0.borrow().mapped.get(&(space, at)).copied()
}

#[test]
fn pages_are_given_zeroed_counted_and_taken_back() {
    let mut t = testing::world(2048, &[]);
    let pages = &mut t.w.mem.pages;
    let free = pages.free();
    let a = pages.alloc().unwrap();
    assert!(pages.bytes(a).iter().all(|&b| b == 0));
    pages.bytes(a).fill(7);
    assert_eq!((pages.holders(a), pages.free()), (1, free - 1));
    pages.hold(a);
    pages.release(a);
    assert_eq!(
        (pages.holders(a), pages.free()),
        (1, free - 1),
        "one holder is left"
    );
    let copy = pages.copy(a).unwrap();
    assert!(pages.bytes(copy).iter().all(|&b| b == 7));
    pages.release(a);
    pages.release(copy);
    assert_eq!(pages.free(), free);
    // A page that comes back is zero again.
    let again = (0..2)
        .map(|_| pages.alloc().unwrap())
        .find(|&p| p == a || p == copy);
    assert!(again.is_none_or(|p| pages.bytes(p).iter().all(|&b| b == 0)));
    // The world kernel's own pages are never given out or freed.
    assert_eq!(pages.holders(0), u32::MAX);
    pages.release(0);
    assert_eq!(pages.free(), free - 2);
}

#[test]
fn the_world_can_fill_up_and_alloc_says_so() {
    let mut t = testing::world(2048, &[]);
    let pages = &mut t.w.mem.pages;
    let mut got = Vec::new();
    while let Some(p) = pages.alloc() {
        got.push(p);
    }
    assert_eq!(pages.free(), 0);
    assert!(got.len() > 100);
    pages.release(got[5]);
    assert_eq!(pages.free(), 1);
    // A few pages are kept back for the world kernel's own last steps (8.5),
    // so the page that comes now need not be the one that was given back.
    let again = pages.alloc().expect("one page is free again");
    assert_eq!(pages.holders(again), 1);
    assert_eq!((pages.free(), pages.alloc()), (0, None));
}

#[test]
fn reserved_memory_costs_nothing_and_a_touch_makes_a_page() {
    let mut t = testing::world(2048, &[]);
    let w = &mut t.w;
    let mut m = Memory::new(w).unwrap();
    let free = w.mem.pages.free();
    // Node reserves 537 MB with PROT_NONE (contract, 8.5).
    let reserved = m.map(w, 0, 537 << 20, PROT_NONE, ANON, None).unwrap();
    let at = m.map(w, 0, 16 * PAGE, RW, ANON, None).unwrap();
    assert_eq!(w.mem.pages.free(), free, "an area costs no page");
    assert_eq!(
        m.fault(w, reserved, false, false),
        Err(SIGSEGV),
        "reserved memory may not be touched"
    );
    assert_eq!(m.fault(w, at + 3 * PAGE + 5, true, false), Ok(()));
    assert_eq!(w.mem.pages.free(), free - 1);
    let space = m.space;
    let (_, rights) = shown(&t, space, at + 3 * PAGE).expect("the page is in the kernel's tables");
    assert_eq!(rights, abi::MAP_WRITE);
    assert_eq!(
        m.fault(&mut t.w, 0x10, false, false),
        Err(SIGSEGV),
        "no area there"
    );
    mem::discard(&mut t.w, m);
    assert_eq!(t.w.mem.pages.free(), free);
}

#[test]
fn bytes_go_in_and_come_out_across_pages() {
    let mut t = testing::world(2048, &[]);
    let w = &mut t.w;
    let mut m = Memory::new(w).unwrap();
    let at = m.map(w, 0, 4 * PAGE, RW, ANON, None).unwrap();
    let text: Vec<u8> = (0..9000u32).map(|i| (i % 251) as u8).collect();
    m.put(w, at + 100, &text).unwrap();
    let mut back = vec![0u8; 9000];
    m.get(w, at + 100, &mut back).unwrap();
    assert_eq!(back, text);
    assert_eq!(
        m.get(w, at + 4 * PAGE - 2, &mut [0u8; 4]),
        Err(EFAULT),
        "the read runs off the area"
    );
    let read_only = m.map(w, 0, PAGE, PROT_READ, ANON, None).unwrap();
    assert_eq!(m.put(w, read_only, b"x"), Err(EFAULT));
    assert_eq!(
        m.put_as(w, read_only, b"x", true),
        Ok(()),
        "the loader and root may"
    );
    mem::discard(w, m);
}

#[test]
fn a_file_is_mapped_in_place_and_copied_only_when_written() {
    let content = "x".repeat(5000);
    let mut t = testing::world(2048, &[("/etc/data", &content)]);
    let w = &mut t.w;
    let ino = w
        .files
        .walk(worldsys::files::ROOT, b"/etc/data", true)
        .unwrap();
    let open = worldsys::files::open_node(w, ino, O_RDONLY).unwrap();
    let file_page = worldsys::files::page(w, open, 0).unwrap();
    let mut m = Memory::new(w).unwrap();
    let free = w.mem.pages.free();
    let at = m
        .map(w, 0, 2 * PAGE, RW, MAP_PRIVATE, Some((open, 0)))
        .unwrap();
    worldsys::files::release(w, open); // the area keeps the file open
    assert_eq!(m.fault(w, at, false, false), Ok(()));
    let space = m.space;
    assert_eq!(
        shown(&t, space, at),
        Some((file_page, 0)),
        "the file's own page, read-only"
    );
    assert_eq!(t.w.mem.pages.free(), free, "no page was copied");
    // The program writes: now it gets its own copy, and the file keeps its bytes.
    let w = &mut t.w;
    assert_eq!(m.fault(w, at, true, false), Ok(()));
    m.put(w, at, b"changed").unwrap();
    assert_eq!(w.mem.pages.free(), free - 1);
    let (own_page, rights) = shown(&t, space, at).unwrap();
    assert!(own_page != file_page && rights == abi::MAP_WRITE);
    let mut from_file = [0u8; 7];
    worldsys::files::read_node(&mut t.w, ino, 0, &mut from_file).unwrap();
    assert_eq!(&from_file, b"xxxxxxx");
    // Behind the end of the file there is nothing to map.
    assert_eq!(
        m.fault(&mut t.w, at + PAGE, false, false),
        Ok(()),
        "the second page of the file exists (5,000 bytes)"
    );
    mem::discard(&mut t.w, m);
    assert_eq!(
        worldsys::files::open_count(&t.w),
        0,
        "the area has let go of the file"
    );
}

#[test]
#[cfg_attr(feature = "bad_cow", should_panic)]
fn after_fork_each_side_has_its_own_memory() {
    let mut t = testing::world(2048, &[]);
    let w = &mut t.w;
    let mut parent = Memory::new(w).unwrap();
    let at = parent.map(w, 0, 2 * PAGE, RW, ANON, None).unwrap();
    parent.fault(w, at, true, false).unwrap();
    parent.put(w, at, b"before").unwrap();
    let free = w.mem.pages.free();
    let mut child = parent.fork(w).unwrap();
    assert_eq!(w.mem.pages.free(), free, "fork copies no page");
    let (p_space, c_space) = (parent.space, child.space);
    // The parent may not write the shared page any more without a copy.
    assert_eq!(shown(&t, p_space, at).map(|s| s.1), Some(0));
    assert_eq!(
        shown(&t, c_space, at).map(|s| s.1),
        Some(0),
        "the child starts with the pages its parent used last, and may not write them either"
    );
    let w = &mut t.w;
    let mut read = [0u8; 6];
    child.get(w, at, &mut read).unwrap();
    assert_eq!(&read, b"before");
    child.put(w, at, b"child!").unwrap();
    parent.get(w, at, &mut read).unwrap();
    assert_eq!(
        &read, b"before",
        "the parent does not see what the child wrote"
    );
    assert_eq!(w.mem.pages.free(), free - 1, "one page was copied");
    // The parent is now the only holder of its page and may write it in place.
    parent.fault(w, at, true, false).unwrap();
    assert_eq!(w.mem.pages.free(), free - 1);
    mem::discard(w, child);
    mem::discard(w, parent);
}

#[test]
fn unmap_protect_and_advise() {
    let mut t = testing::world(2048, &[]);
    let w = &mut t.w;
    let mut m = Memory::new(w).unwrap();
    let free = w.mem.pages.free();
    let at = m.map(w, 0, 8 * PAGE, RW, ANON, None).unwrap();
    for i in 0..8 {
        m.put(w, at + i * PAGE, &[i as u8 + 1]).unwrap();
    }
    assert_eq!(w.mem.pages.free(), free - 8);
    // madvise(DONTNEED) must really give zeros afterwards (contract, 8.5).
    m.advise(w, at, 2 * PAGE, MADV_DONTNEED).unwrap();
    assert_eq!(w.mem.pages.free(), free - 6);
    let mut byte = [9u8];
    m.get(w, at, &mut byte).unwrap();
    assert_eq!(byte, [0]);
    // mprotect: the middle becomes read-only, the rest stays.
    m.protect(w, at + 2 * PAGE, 2 * PAGE, PROT_READ).unwrap();
    assert_eq!(m.fault(w, at + 2 * PAGE, true, false), Err(SIGSEGV));
    assert_eq!(m.fault(w, at + 4 * PAGE, true, false), Ok(()));
    assert_eq!(
        m.protect(w, at + 7 * PAGE, 2 * PAGE, PROT_READ),
        Err(ENOMEM),
        "the range runs off the area"
    );
    // munmap of the middle: its pages come back, both ends stay.
    m.unmap(w, at + 3 * PAGE, 3 * PAGE).unwrap();
    assert_eq!(m.fault(w, at + 4 * PAGE, false, false), Err(SIGSEGV));
    m.get(w, at + 7 * PAGE, &mut byte).unwrap();
    assert_eq!(byte, [8]);
    mem::discard(w, m);
    assert_eq!(t.w.mem.pages.free(), free);
}

#[test]
fn mmap_gives_what_was_asked_or_finds_room() {
    let mut t = testing::world(2048, &[]);
    let w = &mut t.w;
    let mut m = Memory::new(w).unwrap();
    let a = m.map(w, 0, PAGE, RW, ANON, None).unwrap();
    let b = m.map(w, 0, PAGE, RW, ANON, None).unwrap();
    assert!(b + PAGE <= a, "from the top down, without overlap");
    assert_eq!(
        m.map(w, 0x1234_5000, 2 * PAGE, RW, ANON | MAP_FIXED, None),
        Ok(0x1234_5000)
    );
    assert_eq!(
        m.map(w, 0x1234_5000, PAGE, RW, ANON | MAP_FIXED_NOREPLACE, None),
        Err(EEXIST)
    );
    assert_eq!(
        m.map(w, 0x1234_5001, PAGE, RW, ANON | MAP_FIXED, None),
        Err(EINVAL)
    );
    assert_eq!(
        m.map(
            w,
            abi::USER_TOP - PAGE,
            2 * PAGE,
            RW,
            ANON | MAP_FIXED,
            None
        ),
        Err(ENOMEM)
    );
    assert_eq!(m.map(w, 0, 0, RW, ANON, None), Err(EINVAL));
    // MAP_FIXED replaces what was there.
    m.put(w, 0x1234_5000, b"old").unwrap();
    m.map(w, 0x1234_5000, PAGE, RW, ANON | MAP_FIXED, None)
        .unwrap();
    let mut read = [1u8; 3];
    m.get(w, 0x1234_5000, &mut read).unwrap();
    assert_eq!(read, [0; 3]);
    mem::discard(w, m);
}

#[test]
fn brk_grows_and_shrinks() {
    let mut t = testing::world(2048, &[]);
    let w = &mut t.w;
    let mut m = Memory::new(w).unwrap();
    (m.brk_start, m.brk) = (0x60_0000, 0x60_0000);
    assert_eq!(m.brk(w, 0), 0x60_0000, "asking for 0 tells where it is");
    assert_eq!(m.brk(w, 0x60_2345), 0x60_2345);
    m.put(w, 0x60_2000, b"heap").unwrap();
    assert_eq!(m.brk(w, 0x60_0800), 0x60_0800);
    assert_eq!(m.put(w, 0x60_2000, b"gone"), Err(EFAULT));
    assert_eq!(
        m.brk(w, 0x10),
        0x60_0800,
        "below its start it stays where it is"
    );
    mem::discard(w, m);
}

#[test]
fn after_a_put_back_one_fault_shows_everything_again() {
    let mut t = testing::world(2048, &[]);
    let w = &mut t.w;
    let mut m = Memory::new(w).unwrap();
    let at = m.map(w, 0, 6 * PAGE, RW, ANON, None).unwrap();
    for i in 0..6 {
        m.fault(w, at + i * PAGE, true, false).unwrap();
    }
    let space = m.space;
    assert_eq!(t.k.0.borrow().mapped.len(), 6);
    // The kernel empties every space at a put-back.
    t.k.0.borrow_mut().mapped.clear();
    m.kernel_lost_it();
    m.fault(&mut t.w, at, false, false).unwrap();
    assert_eq!(
        t.k.0.borrow().mapped.len(),
        6,
        "all six pages are back after one fault"
    );
    assert_eq!(
        shown(&t, space, at + 5 * PAGE).map(|s| s.1),
        Some(abi::MAP_WRITE)
    );
    mem::discard(&mut t.w, m);
}

#[test]
fn when_the_kernel_empties_a_space_without_a_word_one_fault_shows_everything_again() {
    let mut t = testing::world(2048, &[]);
    let w = &mut t.w;
    let mut m = Memory::new(w).unwrap();
    let at = m.map(w, 0, 6 * PAGE, RW, ANON, None).unwrap();
    for i in 0..6 {
        m.fault(w, at + i * PAGE, true, false).unwrap();
    }
    let space = m.space;
    m.put(w, at + 3 * PAGE, b"kept").unwrap();
    // Spaces are a cache (section 7): the kernel empties this one and tells nobody.
    t.k.0.borrow_mut().mapped.clear();
    // The program touches a page again. The kernel says: not there (a read, as worldhost tells it).
    m.fault(&mut t.w, at + 2 * PAGE, false, false).unwrap();
    assert_eq!(
        t.k.0.borrow().mapped.len(),
        6,
        "all six pages are back after one fault"
    );
    assert_eq!(
        shown(&t, space, at + 5 * PAGE).map(|s| s.1),
        Some(abi::MAP_WRITE)
    );
    // The same when the touch was a write, as our kernel tells it.
    t.k.0.borrow_mut().mapped.clear();
    m.fault(&mut t.w, at, true, false).unwrap();
    assert_eq!(t.k.0.borrow().mapped.len(), 6);
    let mut back = [0u8; 4];
    m.get(&mut t.w, at + 3 * PAGE, &mut back).unwrap();
    assert_eq!(&back, b"kept", "no page was changed or made new");
    mem::discard(&mut t.w, m);
}

#[test]
fn when_the_page_tables_are_used_up_the_space_is_built_again() {
    let mut t = testing::world(2048, &[]);
    let w = &mut t.w;
    let mut m = Memory::new(w).unwrap();
    let at = m.map(w, 0, 4 * PAGE, RW, ANON, None).unwrap();
    m.fault(w, at, true, false).unwrap();
    m.fault(w, at + PAGE, true, false).unwrap();
    // The kernel takes no more entries, until the space is cleared.
    t.k.0.borrow_mut().map_room = 0;
    let space = m.space;
    let clears = t.k.0.borrow().clears.len();
    assert_eq!(
        m.fault(&mut t.w, at + 2 * PAGE, true, false),
        Err(SIGKILL),
        "no room even after clearing: the fake stays full"
    );
    assert!(
        t.k.0.borrow().clears.len() > clears,
        "the space was cleared to make room"
    );
    t.k.0.borrow_mut().map_room = u64::MAX;
    assert_eq!(m.fault(&mut t.w, at + 2 * PAGE, true, false), Ok(()));
    assert_eq!(
        m.fault(&mut t.w, at, false, false),
        Ok(()),
        "a page that was shown before comes back by its own fault"
    );
    assert!(shown(&t, space, at).is_some());
    mem::discard(&mut t.w, m);
}

#[test]
fn with_takes_a_memory_out_of_the_table_and_puts_it_back() {
    let mut t = testing::world(2048, &[]);
    let w = &mut t.w;
    let m = Memory::new(w).unwrap();
    let space = mem::add(w, m);
    let at = mem::with(w, space, |m, w| m.map(w, 0, PAGE, RW, ANON, None))
        .unwrap()
        .unwrap();
    mem::put(w, space, at, b"text\0more").unwrap();
    assert_eq!(mem::get_str(w, space, at, 100), Ok(b"text".to_vec()));
    assert_eq!(mem::get_str(w, space, at, 2), Err(ENAMETOOLONG));
    assert_eq!(
        mem::read::<u32>(w, space, at),
        Ok(u32::from_le_bytes(*b"text"))
    );
    // Inside `with` the same memory cannot be taken a second time.
    let inner = mem::with(w, space, |_, w| mem::get(w, space, at, &mut [0u8; 1])).unwrap();
    assert_eq!(inner, Err(EFAULT));
    assert_eq!(
        mem::get(w, 200, at, &mut [0u8; 1]),
        Err(EFAULT),
        "no such memory"
    );
    let free = w.mem.pages.free();
    mem::release(w, space);
    assert_eq!(w.mem.pages.free(), free + 1);
    assert_eq!(mem::get(w, space, at, &mut [0u8; 1]), Err(EFAULT));
}
