//! mem.rs against a simple model: random sequences of map, protect, unmap,
//! madvise, fork, exit, touches of the program and calls that read and write
//! its memory, mixed with what the kernel may do at any time (empty a space,
//! put the world back, run out of page tables).
//!
//! The model knows nothing of world pages, holders or tables. It only knows
//! what every process must see: for each page of each process its rights and
//! its bytes, where "its bytes" follows the rules of Linux (private memory is
//! copied at fork, shared memory is one memory, a private page of a file
//! follows the file until the process writes it).
//!
//! After every step the test looks at the fake kernel's page tables, which
//! are what a processor would really use:
//!
//! - every entry shows a page that the model has, with no right that the
//!   model does not give, and with the model's bytes in it;
//! - no world page is writable through one entry and visible through another
//!   unless the model says that the two are the same shared memory. This is
//!   the rule that `bad_cow` breaks.
//!
//! A failing run prints its seed; `MODEL_SEED=n cargo test ...` repeats it.

mod memory_kernel;

use abi::{MAP_RUN, MAP_WRITE};
use memory_kernel::*;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use worldsys::files;
use worldsys::linux::*;
use worldsys::mem;

/// Three bytes of each page are followed: those at these places.
const PROBES: [u64; 3] = [0, 1234, 4095];
/// The file that is mapped has this many pages. Page i is filled with the letter 'a' + i.
const FILE_PAGES: u64 = 6;
/// Fixed mappings land in these 40 pages.
const BASE: u64 = 0x2000_0000_0000;
const ROOM: u64 = 40;

type Bytes = [u8; 3];
type Object = Rc<RefCell<BTreeMap<u64, Bytes>>>;

#[derive(Clone)]
enum Source {
    /// Memory of this process alone.
    Own(Bytes),
    /// Shared memory without a file: the object, and the page in it.
    Shared(Object, u64),
    /// A page of the file, private: `Some` once this process has written it.
    FilePrivate(u64, Option<Bytes>),
    /// A page of the file, shared.
    FileShared(u64),
}

#[derive(Clone)]
struct Page {
    prot: u32,
    source: Source,
}

struct Proc {
    space: u32,
    pages: BTreeMap<u64, Page>,
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u64) as usize]
    }
}

struct Run {
    x: Machine,
    procs: Vec<Proc>,
    /// The bytes of the file at the three places of each of its pages.
    file: Vec<Bytes>,
    open: u32,
    rng: Rng,
    seed: u64,
    step: u32,
    log: Vec<String>,
}

impl Run {
    fn new(seed: u64, exact: bool, pool: Option<u64>) -> Run {
        let content: String = (0..FILE_PAGES)
            .map(|i| ((b'a' + i as u8) as char).to_string().repeat(4096))
            .collect();
        let mut x = machine(2048, &[("/etc/data", &content)]);
        x.exact = exact;
        if let Some(pool) = pool {
            x.k.borrow_mut().pool = pool;
        }
        let open = x.open("/etc/data", O_RDWR);
        let space = x.memory();
        Run {
            x,
            procs: vec![Proc {
                space,
                pages: BTreeMap::new(),
            }],
            file: (0..FILE_PAGES).map(|i| [b'a' + i as u8; 3]).collect(),
            open,
            rng: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            seed,
            step: 0,
            log: Vec::new(),
        }
    }

    fn fail(&self, what: String) -> ! {
        let from = self.log.len().saturating_sub(25);
        panic!(
            "seed {}, step {}: {what}\nthe last steps:\n  {}",
            self.seed,
            self.step,
            self.log[from..].join("\n  ")
        );
    }

    // ----- what the model says ----------------------------------------------------

    fn bytes(&self, source: &Source) -> Option<Bytes> {
        match source {
            Source::Own(bytes) => Some(*bytes),
            Source::Shared(object, n) => Some(object.borrow().get(n).copied().unwrap_or([0; 3])),
            Source::FilePrivate(_, Some(bytes)) => Some(*bytes),
            Source::FilePrivate(n, None) | Source::FileShared(n) => {
                self.file.get(*n as usize).copied()
            }
        }
    }

    /// What a touch of the program gives: the byte, or the signal.
    fn expect_touch(&mut self, p: usize, vpage: u64, probe: usize, how: Touch) -> Result<u8, u32> {
        let Some(page) = self.procs[p].pages.get(&vpage).cloned() else {
            return Err(SIGSEGV);
        };
        let allowed = page.prot & 7 != 0
            && (!matches!(how, Touch::Write(_)) || page.prot & PROT_WRITE != 0)
            && (how != Touch::Run || page.prot & PROT_EXEC != 0);
        if !allowed {
            return Err(SIGSEGV);
        }
        let Some(mut bytes) = self.bytes(&page.source) else {
            return Err(SIGBUS); // behind the end of the file
        };
        if let Touch::Write(value) = how {
            bytes[probe] = value;
            self.store(p, vpage, bytes);
        }
        Ok(bytes[probe])
    }

    /// The model's side of a write.
    fn store(&mut self, p: usize, vpage: u64, bytes: Bytes) {
        let page = self.procs[p].pages.get_mut(&vpage).unwrap();
        match &mut page.source {
            Source::Own(own) => *own = bytes,
            Source::Shared(object, n) => {
                object.borrow_mut().insert(*n, bytes);
            }
            Source::FilePrivate(_, copy) => *copy = Some(bytes),
            Source::FileShared(n) => self.file[*n as usize] = bytes,
        }
    }

    // ----- one random step ----------------------------------------------------------

    fn any_page(&mut self, p: usize) -> u64 {
        // Mostly a page of the fixed room; sometimes one that the process has elsewhere.
        let elsewhere: Vec<u64> = self.procs[p]
            .pages
            .keys()
            .copied()
            .filter(|v| !(BASE / PAGE..BASE / PAGE + ROOM).contains(v))
            .collect();
        if !elsewhere.is_empty() && self.rng.below(5) == 0 {
            self.rng.pick(&elsewhere)
        } else {
            BASE / PAGE + self.rng.below(ROOM)
        }
    }

    fn step(&mut self) {
        self.step += 1;
        let p = self.rng.below(self.procs.len() as u64) as usize;
        let space = self.procs[p].space;
        match self.rng.below(100) {
            0..20 => self.map(p, true),
            20..25 => self.map(p, false),
            25..35 => {
                let (from, len) = (self.rng.below(ROOM), 1 + self.rng.below(6));
                let prot = self.rng.pick(&[0, 1, 2, 3, 4, 5, 7]);
                let range = BASE / PAGE + from..BASE / PAGE + from + len;
                let whole = range.clone().all(|v| self.procs[p].pages.contains_key(&v));
                self.log
                    .push(format!("{space}: mprotect {from}+{len} prot {prot}"));
                let got = mem::with(&mut self.x.t.w, space, |m, w| {
                    m.protect(w, range.start * PAGE, len * PAGE, prot)
                })
                .unwrap();
                if whole {
                    for v in range {
                        self.procs[p].pages.get_mut(&v).unwrap().prot = prot;
                    }
                }
                let expected = if whole { Ok(()) } else { Err(ENOMEM) };
                if got != expected {
                    self.fail(format!(
                        "mprotect gave {got:?}, the model says {expected:?}"
                    ));
                }
            }
            35..45 => {
                let (from, len) = (self.rng.below(ROOM), 1 + self.rng.below(8));
                self.log.push(format!("{space}: munmap {from}+{len}"));
                let at = BASE + from * PAGE;
                let got =
                    mem::with(&mut self.x.t.w, space, |m, w| m.unmap(w, at, len * PAGE)).unwrap();
                for v in at / PAGE..at / PAGE + len {
                    self.procs[p].pages.remove(&v);
                }
                if got != Ok(()) {
                    self.fail(format!("munmap gave {got:?}"));
                }
            }
            45..50 => {
                let (from, len) = (self.rng.below(ROOM), 1 + self.rng.below(8));
                self.log
                    .push(format!("{space}: madvise DONTNEED {from}+{len}"));
                let at = BASE + from * PAGE;
                let got = mem::with(&mut self.x.t.w, space, |m, w| {
                    m.advise(w, at, len * PAGE, MADV_DONTNEED)
                })
                .unwrap();
                let mut holes = false;
                for v in at / PAGE..at / PAGE + len {
                    match self.procs[p].pages.get_mut(&v).map(|page| &mut page.source) {
                        None => holes = true,
                        Some(Source::Own(bytes)) => *bytes = [0; 3],
                        Some(Source::FilePrivate(_, copy)) => *copy = None,
                        Some(_) => {}
                    }
                }
                let expected = if holes { Err(ENOMEM) } else { Ok(()) };
                if got != expected {
                    self.fail(format!("madvise gave {got:?}, the model says {expected:?}"));
                }
            }
            50..75 => {
                let vpage = self.any_page(p);
                let probe = self.rng.below(3) as usize;
                let how = match self.rng.below(10) {
                    0..5 => Touch::Read,
                    5..9 => Touch::Write(self.rng.next() as u8),
                    _ => Touch::Run,
                };
                self.log.push(format!(
                    "{space}: {how:?} at page {:#x} byte {}",
                    vpage, PROBES[probe]
                ));
                // worldhost cannot tell a write on a page that is not there (15.4). So a
                // write to memory that may only be read, behind the end of its file, ends
                // there with SIGBUS (the read that it looks like), not with SIGSEGV.
                let behind_the_file = self.procs[p]
                    .pages
                    .get(&vpage)
                    .is_some_and(|page| page.prot & 7 != 0 && self.bytes(&page.source).is_none());
                let expected = self.expect_touch(p, vpage, probe, how);
                let got = self.x.touch(space, vpage * PAGE + PROBES[probe], how);
                let inexact = !self.x.exact
                    && matches!(how, Touch::Write(_))
                    && behind_the_file
                    && (expected, got) == (Err(SIGSEGV), Err(SIGBUS));
                if got != expected && !inexact {
                    self.fail(format!(
                        "the program got {got:?}, the model says {expected:?}"
                    ));
                }
            }
            75..85 => self.call(p),
            85..90 if self.procs.len() < 5 => {
                let child = self.x.fork(space);
                self.log.push(format!("{space}: fork gives {child}"));
                let pages = self.procs[p].pages.clone();
                self.procs.push(Proc {
                    space: child,
                    pages,
                });
            }
            90..93 if self.procs.len() > 1 => {
                self.log.push(format!("{space}: exit"));
                mem::release(&mut self.x.t.w, space);
                self.procs.remove(p);
                if self.x.k.borrow().count(space) != 0 {
                    self.fail(format!(
                        "space {space} has ended and the kernel's tables still show pages of it"
                    ));
                }
            }
            93..97 => {
                self.log.push(format!("the kernel empties space {space}"));
                self.x.k.borrow_mut().empty(space);
            }
            97..99 => {
                self.log
                    .push("the world is put back: the kernel empties all spaces".into());
                for space in 0..abi::MAX_SPACES {
                    self.x.k.borrow_mut().empty(space);
                }
                mem::after_put_back(&mut self.x.t.w);
            }
            _ => {
                // Someone writes into the file with the write call.
                let (n, probe) = (self.rng.below(FILE_PAGES), self.rng.below(3) as usize);
                let value = self.rng.next() as u8;
                self.log.push(format!(
                    "write into the file: page {n} byte {}",
                    PROBES[probe]
                ));
                let at = n * PAGE + PROBES[probe];
                let got = files::write(&mut self.x.t.w, self.open, Some(at), &[value]);
                self.file[n as usize][probe] = value;
                if got != worldsys::Io::Done(1) {
                    self.fail(format!("the write into the file gave {got:?}"));
                }
            }
        }
    }

    fn map(&mut self, p: usize, fixed: bool) {
        let space = self.procs[p].space;
        let len = 1 + self.rng.below(6);
        let prot = self.rng.pick(&[0, 1, 3, 3, 3, 5, 7]);
        let kind = self.rng.below(4);
        let from = self.rng.below(ROOM - len + 1);
        let at = if fixed { BASE + from * PAGE } else { 0 };
        let more = if fixed { MAP_FIXED } else { 0 };
        let first = self.rng.below(FILE_PAGES + 1);
        let (flags, file) = match kind {
            0 => (MAP_PRIVATE | MAP_ANONYMOUS, None),
            1 => (MAP_SHARED | MAP_ANONYMOUS, None),
            2 => (MAP_PRIVATE, Some((self.open, first * PAGE))),
            _ => (MAP_SHARED, Some((self.open, first * PAGE))),
        };
        self.log.push(format!(
            "{space}: mmap kind {kind} at {} len {len} prot {prot} file page {first}",
            if fixed {
                format!("{from}")
            } else {
                "any".into()
            }
        ));
        let got = match self.x.map(space, at, len * PAGE, prot, flags | more, file) {
            Ok(got) => got,
            Err(e) => self.fail(format!("mmap gave error {e}")),
        };
        if fixed && got != at {
            self.fail(format!("mmap with a fixed address gave {got:#x}"));
        }
        let taken = (got / PAGE..got / PAGE + len).any(|v| self.procs[p].pages.contains_key(&v));
        if !fixed && (taken || got % PAGE != 0) {
            self.fail(format!(
                "mmap without an address gave {got:#x}, which is in use"
            ));
        }
        let object: Object = Rc::new(RefCell::new(BTreeMap::new()));
        for i in 0..len {
            let source = match kind {
                0 => Source::Own([0; 3]),
                1 => Source::Shared(object.clone(), i),
                2 => Source::FilePrivate(first + i, None),
                _ => Source::FileShared(first + i),
            };
            self.procs[p]
                .pages
                .insert(got / PAGE + i, Page { prot, source });
        }
    }

    /// A call reads or writes the memory of the program: one byte, or two across the end of a page.
    fn call(&mut self, p: usize) {
        let space = self.procs[p].space;
        let vpage = self.any_page(p);
        let across = self.rng.below(3) == 0;
        let write = self.rng.below(2) == 0;
        // (page, which of the three bytes)
        let places: Vec<(u64, usize)> = if across {
            vec![(vpage, 2), (vpage + 1, 0)]
        } else {
            vec![(vpage, self.rng.below(3) as usize)]
        };
        let at = places[0].0 * PAGE + PROBES[places[0].1];
        self.log.push(format!(
            "{space}: a call {} {} byte(s) at page {vpage:#x} byte {}",
            if write { "writes" } else { "reads" },
            places.len(),
            PROBES[places[0].1]
        ));
        if write {
            let values: Vec<u8> = places.iter().map(|_| self.rng.next() as u8).collect();
            let got = mem::put(&mut self.x.t.w, space, at, &values);
            // Linux writes what fits and then says EFAULT.
            let mut expected = Ok(());
            for (&(v, probe), &value) in places.iter().zip(&values) {
                let page = self.procs[p].pages.get(&v).cloned();
                let bytes = page
                    .filter(|page| page.prot & PROT_WRITE != 0)
                    .and_then(|page| self.bytes(&page.source));
                match bytes {
                    Some(mut bytes) => {
                        bytes[probe] = value;
                        self.store(p, v, bytes);
                    }
                    None => {
                        expected = Err(EFAULT);
                        break;
                    }
                }
            }
            if got != expected {
                self.fail(format!("the call got {got:?}, the model says {expected:?}"));
            }
        } else {
            let mut values = vec![0u8; places.len()];
            let got = mem::get(&mut self.x.t.w, space, at, &mut values).map(|()| values);
            let expected: Result<Vec<u8>, i32> = places
                .iter()
                .map(|&(v, probe)| {
                    let page = self.procs[p].pages.get(&v)?;
                    (page.prot & 7 != 0).then_some(())?;
                    Some(self.bytes(&page.source)?[probe])
                })
                .collect::<Option<Vec<u8>>>()
                .ok_or(EFAULT);
            if got != expected {
                self.fail(format!(
                    "the call read {got:?}, the model says {expected:?}"
                ));
            }
        }
    }

    // ----- what must hold after every step ---------------------------------------------

    fn check(&mut self) {
        // world page -> the entries that show it: (process, page, rights)
        let mut shown: BTreeMap<u32, Vec<(usize, u64, u32)>> = BTreeMap::new();
        let frames = self.x.k.borrow().frames();
        let pool = self.x.k.borrow().pool;
        if frames > pool {
            self.fail(format!(
                "{frames} table frames are in use, the pool has {pool}"
            ));
        }
        for (p, proc) in self.procs.iter().enumerate() {
            let entries: Vec<(u64, (u32, u32))> = self.x.k.borrow().spaces[proc.space as usize]
                .shown
                .iter()
                .map(|(v, e)| (*v, *e))
                .collect();
            for (vaddr, (wpage, rights)) in entries {
                let Some(page) = proc.pages.get(&(vaddr / PAGE)) else {
                    self.fail(format!(
                        "space {}: the kernel shows {vaddr:#x}, which the process does not have",
                        proc.space
                    ));
                };
                let may = (if page.prot & PROT_WRITE != 0 {
                    MAP_WRITE
                } else {
                    0
                }) | (if page.prot & PROT_EXEC != 0 {
                    MAP_RUN
                } else {
                    0
                });
                if page.prot & 7 == 0 || rights & !may != 0 {
                    self.fail(format!(
                        "space {}: the kernel shows {vaddr:#x} with rights {rights}, the process has prot {}",
                        proc.space, page.prot
                    ));
                }
                let Some(bytes) = self.bytes(&page.source) else {
                    self.fail(format!(
                        "space {}: the kernel shows {vaddr:#x}, which lies behind the end of the file",
                        proc.space
                    ));
                };
                let real = self.x.t.w.mem.pages.bytes(wpage);
                let real = [real[0], real[1234], real[4095]];
                if real != bytes {
                    self.fail(format!(
                        "space {}: the page that the kernel shows at {vaddr:#x} holds {real:?}, the model says {bytes:?}",
                        proc.space
                    ));
                }
                shown
                    .entry(wpage)
                    .or_default()
                    .push((p, vaddr / PAGE, rights));
            }
        }
        // Copy on write: a page that one entry may write is seen through another entry
        // only if both are the same shared memory.
        for (wpage, entries) in &shown {
            if entries.len() < 2 || entries.iter().all(|e| e.2 & MAP_WRITE == 0) {
                continue;
            }
            let same = |a: &Source, b: &Source| match (a, b) {
                (Source::Shared(x, i), Source::Shared(y, j)) => Rc::ptr_eq(x, y) && i == j,
                // A private page of the file that was not written yet follows the file.
                (
                    Source::FileShared(i) | Source::FilePrivate(i, None),
                    Source::FileShared(j) | Source::FilePrivate(j, None),
                ) => i == j,
                _ => false,
            };
            let source = |e: &(usize, u64, u32)| self.procs[e.0].pages[&e.1].source.clone();
            let first = source(&entries[0]);
            for e in entries {
                let private = matches!(source(e), Source::Own(_) | Source::FilePrivate(..));
                if !same(&first, &source(e)) || (e.2 & MAP_WRITE != 0 && private) {
                    self.fail(format!(
                        "world page {wpage} is writable in one place and shown in another, and the two are not one shared memory: {entries:?}"
                    ));
                }
            }
        }
    }

    /// Every process reads all its pages through the kernel's tables.
    fn read_everything(&mut self) {
        for p in 0..self.procs.len() {
            let space = self.procs[p].space;
            let pages: Vec<u64> = self.procs[p].pages.keys().copied().collect();
            for vpage in pages {
                for (probe, byte) in PROBES.into_iter().enumerate() {
                    let expected = self.expect_touch(p, vpage, probe, Touch::Read);
                    let got = self.x.read(space, vpage * PAGE + byte);
                    if got != expected {
                        self.fail(format!(
                            "at the end, space {space} reads {got:?} at page {vpage:#x} byte {byte}, the model says {expected:?}"
                        ));
                    }
                }
            }
        }
    }
}

/// One whole run. Gives the counters of mem.rs at its end.
fn run(seed: u64, steps: u32, exact: bool, pool: Option<u64>) -> mem::Stats {
    let mut r = Run::new(seed, exact, pool);
    let free = r.x.t.w.mem.pages.free();
    for _ in 0..steps {
        r.step();
        r.check();
    }
    r.read_everything();
    r.check();
    let stats = r.x.t.w.mem.stats;
    // Everybody exits: nothing may be left over.
    for proc in std::mem::take(&mut r.procs) {
        mem::release(&mut r.x.t.w, proc.space);
    }
    files::release(&mut r.x.t.w, r.open);
    let w = &r.x.t.w;
    let left = (
        // The first memory was made before `free` was read, and held no page then.
        w.mem.pages.free(),
        files::open_count(w),
        w.mem.shared_count(),
        w.mem.spaces().len(),
        r.x.k.borrow().frames(),
    );
    if left != (free, 0, 0, 0, 0) {
        r.fail(format!(
            "after all processes ended: (free pages, open files, shared memories, memories, table frames) = {left:?}, it must be ({free}, 0, 0, 0, 0)"
        ));
    }
    stats
}

fn seeds(count: u64) -> Vec<u64> {
    match std::env::var("MODEL_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
    {
        Some(seed) => vec![seed],
        None => (1..=count).collect(),
    }
}

#[test]
#[cfg_attr(feature = "bad_cow", should_panic)]
fn random_programs_see_what_the_model_says_with_our_kernel() {
    let mut copies = 0;
    for seed in seeds(60) {
        copies += run(seed, 700, true, None).copies;
    }
    assert!(copies > 100, "copy on write was really used: {copies}");
}

#[test]
#[cfg_attr(feature = "bad_cow", should_panic)]
fn random_programs_see_what_the_model_says_with_worldhost_which_cannot_tell_a_write() {
    for seed in seeds(60) {
        run(1000 + seed, 700, false, None);
    }
}

#[test]
#[cfg_attr(feature = "bad_cow", should_panic)]
fn random_programs_see_what_the_model_says_with_a_tiny_pool_of_page_tables() {
    let mut cleared = 0;
    for seed in seeds(60) {
        // One process needs 7 table frames for its two places. Five processes share 10.
        cleared += run(2000 + seed, 700, seed % 2 == 0, Some(10)).cleared_for_room;
    }
    assert!(
        cleared > 100,
        "tables were really cleared for room: {cleared}"
    );
}
