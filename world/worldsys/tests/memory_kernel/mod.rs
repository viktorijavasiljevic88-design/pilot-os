//! A fake kernel for the tests of mem.rs and exec.rs that keeps real page
//! tables: what MAP put where, with which rights, and how many table frames
//! that costs (contract, 5.4 and section 7). It refuses what the real kernel
//! refuses. A test plays the processor with `touch`: every read, write or
//! fetch goes through these tables, and a missing page or a missing right is
//! a page fault for `mem::fault`, exactly as ENTER would report it.
#![allow(dead_code)]

use abi::{MAP_RUN, MAP_WRITE, MapEntry};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use worldsys::kernel::Kernel;
use worldsys::linux::*;
use worldsys::mem;
use worldsys::testing::{self, Shared, TestWorld};

pub const PAGE: u64 = 4096;

/// The tables of one space: four levels with 512 entries each.
#[derive(Default)]
pub struct Tables {
    /// address -> (world page, rights)
    pub shown: BTreeMap<u64, (u32, u32)>,
    level1: BTreeSet<u64>,
    level2: BTreeSet<u64>,
    level3: BTreeSet<u64>,
}

impl Tables {
    pub fn frames(&self) -> u64 {
        if self.level3.is_empty() {
            0
        } else {
            1 + (self.level3.len() + self.level2.len() + self.level1.len()) as u64
        }
    }

    fn needs(&self, vaddr: u64) -> u64 {
        let top = self.level3.is_empty() as u64;
        top + !self.level3.contains(&(vaddr >> 39)) as u64
            + !self.level2.contains(&(vaddr >> 30)) as u64
            + !self.level1.contains(&(vaddr >> 21)) as u64
    }

    fn add(&mut self, vaddr: u64) {
        self.level3.insert(vaddr >> 39);
        self.level2.insert(vaddr >> 30);
        self.level1.insert(vaddr >> 21);
    }

    fn clear(&mut self) {
        *self = Tables::default();
    }
}

pub struct Tabled {
    pub world_pages: u32,
    pub spaces: Vec<Tables>,
    /// How many table frames the world may use in all: `pages / 64 + 512`, or less for a test.
    pub pool: u64,
    pub maps: u64,
    pub entries: u64,
    pub unmaps: u64,
    pub clears: u64,
    /// The most frames that were ever in use.
    pub peak: u64,
    /// Everything but MAP, UNMAP and CLEAR goes to the usual fake kernel.
    inner: Shared,
}

impl Tabled {
    pub fn frames(&self) -> u64 {
        self.spaces.iter().map(Tables::frames).sum()
    }

    /// The kernel empties a space and says nothing (section 7: spaces are a cache).
    pub fn empty(&mut self, space: u32) {
        self.spaces[space as usize].clear();
    }

    pub fn shown(&self, space: u32, at: u64) -> Option<(u32, u32)> {
        self.spaces[space as usize].shown.get(&at).copied()
    }

    pub fn count(&self, space: u32) -> usize {
        self.spaces[space as usize].shown.len()
    }
}

/// The handle that the world kernel holds.
pub struct K(pub Rc<RefCell<Tabled>>);

impl Kernel for K {
    fn enter(&mut self, space: u32, frame: u64, until: u64) -> i64 {
        let mut inner = self.0.borrow().inner.clone();
        inner.enter(space, frame, until)
    }

    fn map(&mut self, space: u32, entries: &[MapEntry]) -> i64 {
        let k = &mut *self.0.borrow_mut();
        if space >= abi::MAX_SPACES || entries.is_empty() || entries.len() > abi::MAP_MAX {
            return abi::BAD;
        }
        k.maps += 1;
        let mut done = 0;
        for e in entries {
            // What `checks::may_map` checks (contract, section 7, MAP).
            let good = e.wpage < k.world_pages
                && e.vaddr % PAGE == 0
                && e.vaddr < abi::USER_TOP
                && e.rights & !(MAP_WRITE | MAP_RUN) == 0;
            if !good {
                return if done == 0 { abi::BAD } else { done };
            }
            let used: u64 = k.spaces.iter().map(Tables::frames).sum();
            let tables = &mut k.spaces[space as usize];
            if used + tables.needs(e.vaddr) > k.pool {
                return done; // the pool of page tables is used up
            }
            tables.add(e.vaddr);
            tables.shown.insert(e.vaddr, (e.wpage, e.rights));
            k.entries += 1;
            done += 1;
        }
        k.peak = k.peak.max(k.frames());
        done
    }

    fn unmap(&mut self, space: u32, vaddr: u64, pages: u64) -> i64 {
        let k = &mut *self.0.borrow_mut();
        let end = pages
            .checked_mul(PAGE)
            .and_then(|len| vaddr.checked_add(len));
        if space >= abi::MAX_SPACES
            || !vaddr.is_multiple_of(PAGE)
            || end.is_none_or(|e| e > abi::USER_TOP)
        {
            return abi::BAD;
        }
        k.unmaps += 1;
        // UNMAP gives no table frames back (5.4).
        let gone: Vec<u64> = k.spaces[space as usize]
            .shown
            .range(vaddr..end.unwrap())
            .map(|(v, _)| *v)
            .collect();
        for v in gone {
            k.spaces[space as usize].shown.remove(&v);
        }
        0
    }

    fn clear(&mut self, space: u32) -> i64 {
        let k = &mut *self.0.borrow_mut();
        if space >= abi::MAX_SPACES {
            return abi::BAD;
        }
        k.clears += 1;
        k.spaces[space as usize].clear();
        0
    }

    fn send(&mut self, m: &[u8]) -> i64 {
        let mut inner = self.0.borrow().inner.clone();
        inner.send(m)
    }

    fn recv(&mut self, to: &mut [u8]) -> i64 {
        let mut inner = self.0.borrow().inner.clone();
        inner.recv(to)
    }

    fn wait(&mut self, mask: u64, until: u64) -> u64 {
        let mut inner = self.0.borrow().inner.clone();
        inner.wait(mask, until)
    }

    fn time(&mut self) -> (u64, u64) {
        let mut inner = self.0.borrow().inner.clone();
        inner.time()
    }

    fn random(&mut self, to: &mut [u8]) {
        let mut inner = self.0.borrow().inner.clone();
        inner.random(to)
    }
}

/// A test world whose kernel keeps real page tables.
pub struct Machine {
    pub t: TestWorld,
    pub k: Rc<RefCell<Tabled>>,
    /// True = a write on a page that is not there is told as a write, as our
    /// kernel does. False = it is told as a read, as worldhost must (15.4).
    pub exact: bool,
}

/// What a program does to one byte of its memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    Read,
    Write(u8),
    Run,
}

pub fn machine(pages: u32, files: &[(&str, &str)]) -> Machine {
    let mut t = testing::world(pages, files);
    let k = Rc::new(RefCell::new(Tabled {
        world_pages: pages,
        spaces: (0..abi::MAX_SPACES).map(|_| Tables::default()).collect(),
        pool: pages as u64 / 64 + 512,
        maps: 0,
        entries: 0,
        unmaps: 0,
        clears: 0,
        peak: 0,
        inner: t.k.clone(),
    }));
    t.w.k = Box::new(K(k.clone()));
    Machine { t, k, exact: true }
}

impl Machine {
    /// The program in `space` touches the byte at `addr`. Gives the byte that
    /// it reads (after a write: the byte written), or the signal that ends it.
    pub fn touch(&mut self, space: u32, addr: u64, how: Touch) -> Result<u8, u32> {
        let need = match how {
            Touch::Read => 0,
            Touch::Write(_) => MAP_WRITE,
            Touch::Run => MAP_RUN,
        };
        for _ in 0..6 {
            let entry = self.k.borrow().shown(space, addr / PAGE * PAGE);
            match entry {
                Some((wpage, rights)) if rights & need == need => {
                    let bytes = self.t.w.mem.pages.bytes(wpage);
                    let at = (addr % PAGE) as usize;
                    if let Touch::Write(v) = how {
                        bytes[at] = v;
                    }
                    return Ok(bytes[at]);
                }
                there => {
                    let write = matches!(how, Touch::Write(_)) && (self.exact || there.is_some());
                    mem::fault(&mut self.t.w, space, addr, write, how == Touch::Run)?;
                }
            }
        }
        panic!("the fault at {addr:#x} in space {space} came back again and again");
    }

    pub fn read(&mut self, space: u32, addr: u64) -> Result<u8, u32> {
        self.touch(space, addr, Touch::Read)
    }

    pub fn write(&mut self, space: u32, addr: u64, value: u8) -> Result<u8, u32> {
        self.touch(space, addr, Touch::Write(value))
    }

    /// A new, empty memory in the table. Gives its space.
    pub fn memory(&mut self) -> u32 {
        let m = mem::Memory::new(&mut self.t.w).expect("a space is free");
        mem::add(&mut self.t.w, m)
    }

    /// mmap in a memory of the table.
    pub fn map(
        &mut self,
        space: u32,
        at: u64,
        len: u64,
        prot: u32,
        flags: u32,
        file: Option<(u32, u64)>,
    ) -> Result<u64, i32> {
        mem::with(&mut self.t.w, space, |m, w| {
            m.map(w, at, len, prot, flags, file)
        })
        .unwrap()
    }

    /// fork: a new memory in the table with the content of `space`.
    pub fn fork(&mut self, space: u32) -> u32 {
        let child = mem::with(&mut self.t.w, space, |m, w| m.fork(w))
            .unwrap()
            .expect("fork works");
        mem::add(&mut self.t.w, child)
    }

    /// What the kernel's tables show at an address: (world page, rights).
    pub fn shown(&self, space: u32, at: u64) -> Option<(u32, u32)> {
        self.k.borrow().shown(space, at)
    }

    /// The areas of a memory: (start, end, prot).
    pub fn areas(&mut self, space: u32) -> Vec<(u64, u64, u32)> {
        mem::with(&mut self.t.w, space, |m, _| {
            m.areas().map(|(s, a)| (s, a.end, a.prot)).collect()
        })
        .unwrap()
    }

    /// Makes a file in the tree of the world with these bytes and rights.
    pub fn file(&mut self, path: &str, bytes: &[u8], mode: u32) {
        use worldsys::files;
        let w = &mut self.t.w;
        let fs = files::Fs {
            cwd: files::ROOT,
            umask: 0,
        };
        let flags = O_WRONLY | O_CREAT | O_TRUNC;
        let open = files::open_path(w, &fs, files::ROOT, path.as_bytes(), flags, mode).unwrap();
        assert_eq!(
            files::write(w, open, None, bytes),
            worldsys::Io::Done(bytes.len())
        );
        files::release(w, open);
    }

    /// Opens a file of the tree. The caller releases it.
    pub fn open(&mut self, path: &str, flags: u32) -> u32 {
        use worldsys::files;
        let w = &mut self.t.w;
        let ino = w.files.walk(files::ROOT, path.as_bytes(), true).unwrap();
        files::open_node(w, ino, flags).unwrap()
    }
}

pub const ANON: u32 = MAP_PRIVATE | MAP_ANONYMOUS;
pub const SHARED_ANON: u32 = MAP_SHARED | MAP_ANONYMOUS;
pub const R: u32 = PROT_READ;
pub const RW: u32 = PROT_READ | PROT_WRITE;
pub const RX: u32 = PROT_READ | PROT_EXEC;
pub const RWX: u32 = PROT_READ | PROT_WRITE | PROT_EXEC;
