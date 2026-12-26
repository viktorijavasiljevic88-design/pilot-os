//! Test helpers: a disk in RAM that writes down every call, and world memory.
#![allow(dead_code)]

use histfmt::{Body, Disk, Fail, History, Pages, Put};
use std::cell::{RefCell, RefMut};
use std::collections::HashMap;
use std::rc::Rc;

pub type Block = [u8; 4096];
/// The page area of `disk()` begins behind block 0 and this record area.
pub const RECORD: u64 = 200;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Call {
    Read(u64),
    Write(u64),
    Flush,
}

#[derive(Clone, Default)]
pub struct Ram {
    pub blocks: u64,
    pub bytes: HashMap<u64, Box<Block>>,
    pub calls: Vec<Call>,
    /// After so many more writes and flushes every call fails.
    pub good: Option<u64>,
}

impl Ram {
    pub fn get(&self, block: u64) -> Block {
        self.bytes.get(&block).map_or([0; 4096], |bytes| **bytes)
    }

    pub fn change(&mut self, block: u64, change: impl FnOnce(&mut Block)) {
        change(self.bytes.entry(block).or_insert(Box::new([0; 4096])));
    }

    fn call(&mut self, call: Call) -> Result<(), Fail> {
        if self.good == Some(0) {
            return Err(Fail::Io);
        }
        if let (Some(good), Call::Write(_) | Call::Flush) = (&mut self.good, call) {
            *good -= 1;
        }
        self.calls.push(call);
        Ok(())
    }
}

/// The disk belongs to the library, but the test can look at it too.
#[derive(Clone, Default)]
pub struct Shared(Rc<RefCell<Ram>>);

impl Shared {
    pub fn new(blocks: u64) -> Shared {
        let shared = Shared::default();
        shared.get().blocks = blocks;
        shared
    }

    pub fn get(&self) -> RefMut<'_, Ram> {
        self.0.borrow_mut()
    }

    /// Another disk with the same bytes.
    pub fn copy(&self) -> Shared {
        let ram = self.get();
        let (blocks, bytes) = (ram.blocks, ram.bytes.clone());
        Shared(Rc::new(RefCell::new(Ram {
            blocks,
            bytes,
            ..Ram::default()
        })))
    }

    /// The blocks that hold exactly these bytes.
    pub fn find(&self, bytes: &Block) -> Vec<u64> {
        let ram = self.get();
        let same = ram.bytes.iter().filter(|(_, there)| ***there == *bytes);
        same.map(|(block, _)| *block).collect()
    }

    /// The calls since the last time.
    pub fn calls(&self) -> Vec<Call> {
        std::mem::take(&mut self.get().calls)
    }
}

impl Disk for Shared {
    fn blocks(&self) -> u64 {
        self.get().blocks
    }

    fn read(&mut self, block: u64, to: &mut Block) -> Result<(), Fail> {
        assert!(block < self.blocks(), "read behind the end of the disk");
        self.get().call(Call::Read(block))?;
        *to = self.get().get(block);
        Ok(())
    }

    fn write(&mut self, block: u64, from: &Block) -> Result<(), Fail> {
        assert!(block < self.blocks(), "write behind the end of the disk");
        self.get().call(Call::Write(block))?;
        self.get().change(block, |bytes| *bytes = *from);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Fail> {
        self.get().call(Call::Flush)
    }
}

/// World memory with the bitmap that TAKE gives (section 7).
#[derive(Clone, PartialEq)]
pub struct Memory {
    pub pages: Vec<Block>,
    pub written: Vec<u64>,
}

impl Memory {
    pub fn new(pages: u32) -> Memory {
        Memory {
            pages: vec![[0; 4096]; pages as usize],
            written: vec![0; pages.div_ceil(64) as usize],
        }
    }

    /// The world writes a page.
    pub fn fill(&mut self, page: usize, byte: u8) {
        self.pages[page] = [byte; 4096];
        self.written[page / 64] |= 1 << (page % 64);
    }

    pub fn take(&mut self) -> Vec<u64> {
        let words = self.written.len();
        std::mem::replace(&mut self.written, vec![0; words])
    }

    /// Pages 1 to the last: page 0 holds the epoch.
    pub fn world(&self) -> &[Block] {
        &self.pages[1..]
    }
}

impl Pages for Memory {
    fn count(&self) -> u32 {
        self.pages.len() as u32
    }

    fn read(&self, page: u32, to: &mut Block) {
        *to = self.pages[page as usize];
    }

    fn write(&mut self, page: u32, from: &Block) {
        self.pages[page as usize] = *from;
    }
}

/// FORMAT and the WORLD records, as the image tool writes them.
pub fn first_records(worlds: &[u32]) -> Vec<Body> {
    let mut recs = vec![(
        abi::rec::FORMAT,
        Put::new().raw(&[7; 16]).str(b"test").done(),
    )];
    for (world, pages) in (0u8..).zip(worlds) {
        let body = Put::new().u8(world).u32(*pages).u8(3).str(b"world");
        recs.push((abi::rec::WORLD, body.done()));
    }
    recs
}

/// A new disk with these worlds, and moment 0 of each: page 0 and `filled` more pages.
pub fn image(shared: &Shared, record: u64, worlds: &[u32], filled: usize) -> Vec<Memory> {
    let mut history = History::format(shared.clone(), [7; 16], [8; 32], record).unwrap();
    history.log(1, 255, &first_records(worlds)).unwrap();
    let mut all = Vec::new();
    for (world, pages) in (0u8..).zip(worlds) {
        let mut memory = Memory::new(*pages);
        (0..=filled).for_each(|page| memory.fill(page, page as u8 | 1));
        let dirty = memory.take();
        let saved = history.save(1, world, 0, 0, b"regs", &dirty, &memory, &[], b"");
        assert_eq!(saved.map(|saved| saved.moment), Ok(0));
        all.push(memory);
    }
    all
}

/// Starts from a disk: opens it and loads every world.
pub fn start(shared: &Shared, worlds: &[u32]) -> (History<Shared>, Vec<Memory>) {
    let (mut history, _) = History::open(shared.clone())
        .map_err(|fail| panic!("{fail:?}"))
        .unwrap();
    let mut load = |(world, pages): (u8, &u32)| {
        let mut memory = Memory::new(*pages);
        let loaded = history.load(2, world, &mut memory);
        assert!(loaded.is_ok_and(|loaded| loaded.skipped.is_empty()));
        memory
    };
    let all = (0u8..).zip(worlds).map(&mut load).collect();
    (history, all)
}
