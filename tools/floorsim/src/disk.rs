//! A disk that forgets. Every block written since the last flush is only in a
//! list. When the power fails, a random part of that list reaches the disk, in
//! random order, and one of the blocks only half (contract, section 15.5).

use crate::dice::Dice;
use histfmt::{Disk, Fail};
use std::cell::{Ref, RefCell, RefMut};
use std::collections::HashMap;
use std::rc::Rc;

pub type Block = [u8; 4096];
const SECTOR: usize = 512;

#[derive(Clone)]
pub struct SimDisk {
    blocks: u64,
    /// What is safe. A block that is not here is all zero.
    safe: HashMap<u64, Rc<Block>>,
    /// What was written since the last flush, the oldest first.
    list: Vec<(u64, Rc<Block>)>,
    /// So many more writes and flushes, then the power fails.
    pub fuse: Option<u64>,
    /// There is no power.
    pub dark: bool,
    pub writes: u64,
    pub flushes: u64,
    pub reads: u64,
}

impl SimDisk {
    pub fn new(blocks: u64) -> SimDisk {
        SimDisk {
            blocks,
            safe: HashMap::new(),
            list: Vec::new(),
            fuse: None,
            dark: false,
            writes: 0,
            flushes: 0,
            reads: 0,
        }
    }

    /// The newest bytes of a block, as the disk would answer. None = all zero.
    pub fn look(&self, block: u64) -> Option<&Rc<Block>> {
        let waiting = self.list.iter().rev().find(|(at, _)| *at == block);
        waiting
            .map(|(_, bytes)| bytes)
            .or_else(|| self.safe.get(&block))
    }

    /// Puts bytes onto the disk behind everybody's back.
    pub fn set(&mut self, block: u64, bytes: Block) {
        self.safe.insert(block, Rc::new(bytes));
    }

    pub fn flip(&mut self, block: u64, bit: usize) {
        let mut bytes = self.look(block).map_or([0; 4096], |bytes| **bytes);
        bytes[bit / 8] ^= 1 << (bit % 8);
        self.set(block, bytes);
    }

    /// Are the bytes of two disks the same?
    pub fn same_bytes(&self, other: &SimDisk) -> bool {
        let blocks = |disk: &SimDisk| {
            let mut all: Vec<u64> = disk.safe.keys().copied().collect();
            all.extend(disk.list.iter().map(|(at, _)| *at));
            all
        };
        let bytes = |disk: &SimDisk, at: u64| disk.look(at).map_or([0; 4096], |bytes| **bytes);
        let mut all = blocks(self);
        all.extend(blocks(other));
        all.into_iter()
            .all(|at| bytes(self, at) == bytes(other, at))
    }

    /// The power fails and comes back.
    pub fn cut(&mut self, dice: &mut Dice) {
        let mut list = std::mem::take(&mut self.list);
        let kept = *dice.pick(&[0, 10, 50, 50, 80, 95, 100]);
        list.retain(|_| dice.chance(kept));
        for i in (1..list.len()).rev() {
            list.swap(i, dice.below(i + 1));
        }
        let half = dice.below(list.len().max(1));
        for (i, (at, new)) in list.into_iter().enumerate() {
            let mut bytes = self.safe.get(&at).map_or([0; 4096], |old| **old);
            if i == half {
                let middle = dice.between(1, 7) as usize * SECTOR;
                match dice.chance(50) {
                    true => bytes[..middle].copy_from_slice(&new[..middle]),
                    false => bytes[middle..].copy_from_slice(&new[middle..]),
                }
            } else {
                bytes = *new;
            }
            self.set(at, bytes);
        }
        self.fuse = None;
        self.dark = false;
    }

    /// The PC starts again, but the disk never lost its power: its list is still there.
    pub fn restart(&mut self) {
        self.fuse = None;
        self.dark = false;
    }

    /// One write or flush. False if the power fails in the middle of it.
    fn burn(&mut self) -> Result<(), Fail> {
        match &mut self.fuse {
            Some(0) => self.dark = true,
            Some(left) => *left -= 1,
            None => {}
        }
        if self.dark { Err(Fail::Io) } else { Ok(()) }
    }
}

/// The way to one disk for several owners: the library under test, and the
/// simulation, which looks at it from outside.
#[derive(Clone)]
pub struct Shared(Rc<RefCell<SimDisk>>);

impl Shared {
    pub fn new(disk: SimDisk) -> Shared {
        Shared(Rc::new(RefCell::new(disk)))
    }

    pub fn get(&self) -> Ref<'_, SimDisk> {
        self.0.borrow()
    }

    pub fn change(&self) -> RefMut<'_, SimDisk> {
        self.0.borrow_mut()
    }
}

impl Disk for Shared {
    fn blocks(&self) -> u64 {
        self.get().blocks
    }

    fn read(&mut self, block: u64, to: &mut Block) -> Result<(), Fail> {
        let mut disk = self.change();
        disk.reads += 1;
        if disk.dark || block >= disk.blocks {
            return Err(Fail::Io);
        }
        match disk.look(block) {
            Some(bytes) => *to = **bytes,
            None => to.fill(0),
        }
        Ok(())
    }

    fn write(&mut self, block: u64, from: &Block) -> Result<(), Fail> {
        let mut disk = self.change();
        if disk.dark || block >= disk.blocks {
            return Err(Fail::Io);
        }
        disk.writes += 1;
        disk.list.push((block, Rc::new(*from)));
        disk.burn()
    }

    fn flush(&mut self) -> Result<(), Fail> {
        let mut disk = self.change();
        disk.burn()?;
        disk.flushes += 1;
        for (at, bytes) in std::mem::take(&mut disk.list) {
            disk.safe.insert(at, bytes);
        }
        Ok(())
    }
}
