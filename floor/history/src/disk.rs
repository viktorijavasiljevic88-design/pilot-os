//! Between histfmt, which works block by block, and the driver, for which one
//! long request costs hardly more than a short one: partition 2 of the disk,
//! reading ahead, and joining neighbouring writes (contract, 14.1).

use abi::{BLOCK, PART_TYPE};
use alloc::vec;
use alloc::vec::Vec;
use histfmt::{Disk, Fail, Get};

/// The most blocks of one request: 256 KB (14.1).
pub const MOST: usize = 64;
/// After a jump so many blocks are read. As long as the reading goes on from
/// there, every request is twice as long as the one before.
const FIRST: usize = 4;
/// Sectors of 512 bytes in a block, and the blocks that hold the partition table.
const SECTORS: u64 = 8;
const TABLE_BLOCKS: usize = 5;

/// A disk as its driver gives it. `bytes` are 1 to `MOST` whole blocks.
pub trait Drive {
    fn blocks(&self) -> u64;
    fn read(&mut self, block: u64, bytes: &mut [u8]) -> Result<(), Fail>;
    fn write(&mut self, block: u64, bytes: &[u8]) -> Result<(), Fail>; // may still be lost
    fn flush(&mut self) -> Result<(), Fail>;
}

/// Partition 2, the one that belongs to history.
pub struct Part<D: Drive> {
    drive: D,
    first: u64,
    blocks: u64,
    /// What was read last, from block `read_at` on.
    read: Vec<u8>,
    read_at: u64,
    /// What waits to be written, side by side from block `late_at` on.
    late: Vec<u8>,
    late_at: u64,
    /// A write or a flush failed. Which writes the disk holds now, nobody
    /// knows, so from here on every write and flush fails (9.3).
    failed: bool,
}

/// Number of the first block and number of blocks of partition 2. `None`:
/// this is not the table that the image tool writes, or it has no such
/// partition, or more than one.
fn find(table: &[u8], blocks: u64) -> Option<(u64, u64)> {
    let mut head = Get(table.get(512..)?);
    (head.raw(8)? == b"EFI PART").then_some(())?;
    head.raw(64)?;
    // 128 entries of 128 bytes from sector 2 on.
    ((head.u64()?, head.u32()?, head.u32()?) == (2, 128, 128)).then_some(())?;
    let mut found = None;
    for entry in table.get(2 * 512..)?.chunks_exact(128).take(128) {
        let mut entry = Get(entry);
        if entry.raw(16)? != PART_TYPE {
            continue;
        }
        entry.raw(16)?;
        let (first, last) = (entry.u64()?, entry.u64()?);
        let good = found.is_none() && first % SECTORS == 0 && first <= last;
        let good = good && last < blocks.saturating_mul(SECTORS);
        // Not `then_some`: with a bad entry the subtraction itself would be a mistake.
        found = Some(good.then(|| (first / SECTORS, (last - first + 1) / SECTORS))?);
    }
    found
}

impl<D: Drive> Part<D> {
    /// Looks for partition 2. `BadFormat`: this is not one of our disks.
    pub fn new(drive: D) -> Result<Part<D>, Fail> {
        let mut drive = drive;
        let mut table = vec![0; TABLE_BLOCKS * BLOCK];
        let all = drive.blocks();
        if all < TABLE_BLOCKS as u64 {
            return Err(Fail::BadFormat);
        }
        drive.read(0, &mut table)?;
        let (first, blocks) = find(&table, all).ok_or(Fail::BadFormat)?;
        Ok(Part {
            drive,
            first,
            blocks,
            read: Vec::new(),
            read_at: 0,
            late: Vec::new(),
            late_at: 0,
            failed: false,
        })
    }

    /// Where a block lies in `read`, if it is there.
    fn at(&self, block: u64) -> Option<usize> {
        let at = usize::try_from(block.checked_sub(self.read_at)?).ok()?;
        (at < self.read.len() / BLOCK).then_some(at * BLOCK)
    }

    /// Gives what waits to the driver.
    fn push(&mut self) -> Result<(), Fail> {
        if !self.late.is_empty() && !self.failed {
            let done = self.drive.write(self.first + self.late_at, &self.late);
            self.failed = done.is_err();
            self.late.clear();
        }
        if self.failed { Err(Fail::Io) } else { Ok(()) }
    }
}

impl<D: Drive> Disk for Part<D> {
    fn blocks(&self) -> u64 {
        self.blocks
    }

    fn read(&mut self, block: u64, to: &mut [u8; BLOCK]) -> Result<(), Fail> {
        let left = self.blocks.checked_sub(block).filter(|left| *left > 0);
        let left = left.ok_or(Fail::Io)?.min(MOST as u64) as usize;
        if self.at(block).is_none() {
            self.push()?; // the disk must show what was written before
            let before = self.read.len() / BLOCK;
            let goes_on = block == self.read_at + before as u64;
            let ahead = if goes_on { 2 * before } else { 0 };
            // If one block of a long request cannot be read, the wanted one still can.
            for count in [ahead.clamp(FIRST, MOST).min(left), 1] {
                self.read.resize(count * BLOCK, 0);
                self.read_at = block;
                if self.drive.read(self.first + block, &mut self.read).is_ok() {
                    break;
                }
                self.read.clear();
            }
        }
        let at = self.at(block).ok_or(Fail::Io)?;
        to.copy_from_slice(&self.read[at..at + BLOCK]);
        Ok(())
    }

    fn write(&mut self, block: u64, from: &[u8; BLOCK]) -> Result<(), Fail> {
        if self.failed || block >= self.blocks {
            return Err(Fail::Io);
        }
        if let Some(at) = self.at(block) {
            self.read[at..at + BLOCK].copy_from_slice(from);
        }
        let waits = self.late.len() / BLOCK;
        if block != self.late_at + waits as u64 || waits == MOST {
            self.push()?;
        }
        if self.late.is_empty() {
            self.late_at = block;
        }
        self.late.extend_from_slice(from);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Fail> {
        self.push()?;
        let done = self.drive.flush();
        self.failed = done.is_err();
        done
    }
}
