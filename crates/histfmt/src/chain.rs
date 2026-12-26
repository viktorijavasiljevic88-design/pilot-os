//! The superblock and the record (9.1, 9.2, 9.5): a chain of blocks that only
//! grows, and what its records say about worlds and moments.

use crate::pages::{Kept, MOST_MOMENTS, ROOT, World, room_needed};
use crate::{Block, Code, Disk, Fail, Get, HEAD, History, Moment, WORLDS, ZERO, sum};
use abi::{
    BLOCK, DISK_MAGIC, DISK_VERSION, GROUP_FIRST, GROUP_LAST, LEVELS, LOOK_AHEAD, REC_MAGIC,
    RecBlock, SUMMED, SuperBlock, WHO_FLOOR, rec,
};
use alloc::vec::Vec;
use core::mem::offset_of;

const PREV: usize = offset_of!(RecBlock, prev);
const DATA: usize = offset_of!(RecBlock, data);
/// The bytes of records in one block.
pub(crate) const ROOM: usize = SUMMED - DATA;
/// One entry of `History::index` for at least this many record blocks.
const STRIDE: u64 = 64;

/// A group of the record: how many blocks, whose they are, and the sums in its last block.
pub(crate) struct Group {
    pub blocks: u64,
    who: u8,
    prev: [u8; 32],
    pub sum: [u8; 32],
}

/// One record as it lies in the bytes of its group.
pub(crate) struct Raw<'a> {
    pub kind: u16,
    pub no: u64,
    pub time: u64,
    pub body: &'a [u8],
}

/// The next record of a group.
pub(crate) fn record<'a>(data: &mut Get<'a>) -> Option<Raw<'a>> {
    let (kind, zero, len) = (data.u16()?, data.u16()?, data.u32()?);
    let (no, time) = (data.u64()?, data.u64()?);
    let body = data.raw(len as usize)?;
    (zero == 0).then_some(Raw {
        kind,
        no,
        time,
        body,
    })
}

/// A kind of this version (9.2).
pub(crate) fn is_known(kind: u16) -> bool {
    (rec::FORMAT..rec::LATER).contains(&kind)
}

/// The sum at the end of a superblock or a record block, if it is right.
fn sealed(block: &Block) -> Option<[u8; 32]> {
    let real = sum(&block[..SUMMED]);
    (block[SUMMED..] == real).then_some(real)
}

/// Point 1 of 9.5: reads the superblock and checks it.
pub(crate) fn superblock(block: &Block, blocks_there: u64) -> Result<SuperBlock, Fail> {
    let read = || {
        let mut get = Get(block);
        Some(SuperBlock {
            magic: get.raw(8)?.try_into().ok()?,
            version: get.u32()?,
            block: get.u32()?,
            blocks: get.u64()?,
            rec_start: get.u64()?,
            rec_blocks: get.u64()?,
            page_start: get.u64()?,
            page_blocks: get.u64()?,
            machine: get.raw(16)?.try_into().ok()?,
            salt: get.raw(32)?.try_into().ok()?,
            zero: get.raw(3960)?.try_into().ok()?,
            sum: sealed(block)?,
        })
    };
    let sb = read()
        .filter(|sb| sb.magic == DISK_MAGIC)
        .ok_or(Fail::BadFormat)?;
    // 9.5, point 7: a higher version, with a right sum.
    if sb.version > DISK_VERSION {
        return Err(Fail::Newer);
    }
    // Block 0, the record and the pages lie apart from each other and on the disk.
    let end = |start: u64, len: u64| start.checked_add(len).filter(|end| *end <= sb.blocks);
    let good = sb.version == DISK_VERSION
        && sb.block as usize == BLOCK
        && sb.blocks <= blocks_there
        && sb.rec_start.min(sb.page_start) > 0
        && sb.rec_blocks.min(sb.page_blocks) > 0
        && match (
            end(sb.rec_start, sb.rec_blocks),
            end(sb.page_start, sb.page_blocks),
        ) {
            (Some(rec_end), Some(page_end)) => rec_end <= sb.page_start || page_end <= sb.rec_start,
            _ => false,
        };
    good.then_some(sb).ok_or(Fail::BadFormat)
}

impl<D: Disk> History<D> {
    /// The number of record blocks that each world may use (9.6).
    pub(crate) fn record_share(&self) -> u64 {
        (self.sb.rec_blocks as u128 * 45 / 100) as u64
    }

    /// Is there room for these groups, given as their numbers of bytes? Gives
    /// their blocks. Every call that writes asks here first, so this is also
    /// where a disk that failed once is refused: 9.3, "no record, no run".
    pub(crate) fn fits(&self, who: u8, groups: &[usize]) -> Result<u64, Fail> {
        if self.failed {
            return Err(Fail::Io);
        }
        let blocks = |bytes: &usize| bytes.div_ceil(ROOM).max(1) as u64;
        let spent = self.spent.get(who as usize);
        // 9.1: the search for damage in 9.5 looks no further than one group.
        let too_long = groups.iter().any(|bytes| blocks(bytes) > LOOK_AHEAD);
        if too_long || (spent.is_none() && who != WHO_FLOOR) {
            return Err(Fail::BadFormat);
        }
        // 9.6: 10% are only for the floor, and it may also use what the
        // worlds have left free.
        let mut free = self.sb.rec_blocks - self.next;
        if let Some(spent) = spent
            && !cfg!(feature = "bad_share")
        {
            free = free.min(self.record_share().saturating_sub(*spent));
        }
        let all = groups.iter().map(blocks).sum();
        (all <= free).then_some(all).ok_or(Fail::Full)
    }

    /// Writes one block, if `checks::may_write` agrees (9.3).
    pub(crate) fn put(&mut self, is_record: bool, block: u64, bytes: &Block) -> Result<(), Fail> {
        let in_use = self.in_use(block);
        if !checks::may_write(&self.sb, self.next, in_use, is_record, block) {
            return Err(Fail::Io);
        }
        self.disk.write(block, bytes)
    }

    /// Writes one group and makes it safe: steps 5 and 6 of 9.3.
    pub(crate) fn append(
        &mut self,
        now: u64,
        who: u8,
        recs: &[(u16, &[u8])],
    ) -> Result<Code, Fail> {
        let size = recs.iter().map(|(_, body)| HEAD + body.len()).sum();
        let blocks = self.fits(who, &[size])?;
        self.failed = true; // until all of it is safe
        self.note_place();
        let mut data = Vec::with_capacity(size);
        for (kind, body) in recs {
            let no = self.next_no;
            data.extend_from_slice(&kind.to_le_bytes());
            data.extend_from_slice(&0u16.to_le_bytes());
            data.extend_from_slice(&(body.len() as u32).to_le_bytes());
            data.extend_from_slice(&no.to_le_bytes());
            data.extend_from_slice(&now.to_le_bytes());
            data.extend_from_slice(body);
            let (kind, time) = (*kind, now);
            self.learn(&Raw {
                kind,
                no,
                time,
                body,
            })?;
            self.next_no += 1;
        }
        let (mut prev, mut last) = ([0; 32], self.last_sum);
        for (i, part) in (0..blocks).zip(data.chunks(ROOM)) {
            let n = self.next + i;
            let first = if i == 0 { GROUP_FIRST } else { 0 };
            let end = if i + 1 == blocks { GROUP_LAST } else { 0 };
            let mut block = ZERO;
            block[..8].copy_from_slice(&REC_MAGIC);
            block[8..16].copy_from_slice(&n.to_le_bytes());
            block[16..18].copy_from_slice(&(first | end).to_le_bytes());
            block[18..20].copy_from_slice(&(part.len() as u16).to_le_bytes());
            block[20] = who;
            block[PREV..DATA].copy_from_slice(&last);
            block[DATA..DATA + part.len()].copy_from_slice(part);
            (prev, last) = (last, sum(&block[..SUMMED]));
            block[SUMMED..].copy_from_slice(&last);
            self.put(true, self.sb.rec_start + n, &block)?;
        }
        if !cfg!(feature = "bad_flush2") {
            self.disk.flush()?;
        }
        self.failed = false;
        self.grown(&Group {
            blocks,
            who,
            prev,
            sum: last,
        });
        Ok(self.shown)
    }

    /// The record is longer by this group, whose records are known already.
    pub(crate) fn grown(&mut self, group: &Group) {
        self.next += group.blocks;
        self.last_sum = group.sum;
        if let Some(spent) = self.spent.get_mut(group.who as usize) {
            *spent += group.blocks;
        }
        let from = match cfg!(feature = "bad_code") {
            true => &group.prev,
            false => &group.sum,
        };
        self.shown = Code::new(self.next_no - 1, from);
    }

    /// Reads the group that begins at record block `n` and puts its bytes into
    /// `data`. `prev` is the sum of the block before it, if that is known.
    /// `Damaged(m)`: the chain does not go on at block `m`.
    pub(crate) fn group(
        &mut self,
        n: u64,
        mut prev: Option<[u8; 32]>,
        data: &mut Vec<u8>,
    ) -> Result<Group, Fail> {
        data.clear();
        let mut block = ZERO;
        for m in n..n + LOOK_AHEAD {
            let stop = Fail::Damaged(m);
            let first = self.whole(m, &mut block)?.ok_or(stop)?;
            let mut head = Get(&block[16..DATA]);
            let (Some(flags), Some(used), Some(who)) = (head.u16(), head.u16(), head.u8()) else {
                return Err(stop);
            };
            let before: [u8; 32] = block[PREV..DATA].try_into().map_err(|_| stop)?;
            if first != (m == n) || prev.is_some_and(|sum| sum != before) || used as usize > ROOM {
                return Err(stop);
            }
            data.extend_from_slice(&block[DATA..DATA + used as usize]);
            let sum: [u8; 32] = block[SUMMED..].try_into().map_err(|_| stop)?;
            if flags & GROUP_LAST != 0 {
                return Ok(Group {
                    blocks: m - n + 1,
                    who,
                    prev: before,
                    sum,
                });
            }
            prev = Some(sum);
        }
        Err(Fail::Damaged(n + LOOK_AHEAD))
    }

    /// Reads record block `n`. If it is whole by itself (magic, `n`, sum):
    /// is it the first one of a group?
    fn whole(&mut self, n: u64, block: &mut Block) -> Result<Option<bool>, Fail> {
        if n >= self.sb.rec_blocks {
            return Ok(None);
        }
        self.disk.read(self.sb.rec_start + n, block)?;
        let whole = block[..8] == REC_MAGIC && block[8..16] == n.to_le_bytes();
        let first = block[16] & GROUP_FIRST as u8 != 0;
        Ok((whole && sealed(block).is_some()).then_some(first))
    }

    /// Point 2 of 9.5. A power cut leaves only pieces of one group. So if a
    /// later group begins behind the end of the record, `stop` is a damaged block.
    pub(crate) fn look_ahead(&mut self, stop: u64) -> Result<(), Fail> {
        let mut block = ZERO;
        for n in self.next + 1..=self.next + LOOK_AHEAD {
            if self.whole(n, &mut block)? == Some(true) && !cfg!(feature = "bad_middle") {
                return Err(Fail::Damaged(stop));
            }
        }
        Ok(())
    }

    /// What a record says about worlds and moments. The same code at a start,
    /// when the record is read, and later, when it is written.
    pub(crate) fn learn(&mut self, record: &Raw) -> Result<(), Fail> {
        let mut get = Get(record.body);
        let good = match record.kind {
            rec::BOOT => self.learn_boot(&mut get),
            rec::WORLD => self.learn_world(&mut get)?,
            rec::MOMENT => self.learn_moment(&mut get, record),
            rec::THIN => self.learn_thin(&mut get),
            rec::BACK => self.learn_back(&mut get),
            _ => return Ok(()), // the door's business
        };
        good.and_then(|()| get.end()).ok_or(Fail::BadFormat)
    }

    fn learn_boot(&mut self, get: &mut Get) -> Option<()> {
        let starts = get.u64()?;
        get.raw(32 + 1)?; // floor_sum, older
        self.starts = Some(starts);
        Some(())
    }

    fn learn_world(&mut self, get: &mut Get) -> Result<Option<()>, Fail> {
        let (Some(world), Some(pages), Some(levels)) = (get.u8(), get.u32(), get.u8()) else {
            return Ok(None);
        };
        if levels > LEVELS {
            return Err(Fail::Newer); // 9.1: more levels come later
        }
        let mut sizes: Vec<u32> = self.worlds.iter().map(|world| world.pages).collect();
        sizes.push(pages);
        // This also bounds the memory for the worlds: it is a small part of the disk.
        let fits = room_needed(&sizes).is_some_and(|needed| needed <= self.sb.page_blocks);
        let good = get.str().is_some()
            && levels == LEVELS
            && sizes.len() <= WORLDS
            && world as usize + 1 == sizes.len()
            && fits;
        if good {
            self.worlds.push(World::new(pages, self.sb.page_blocks));
        }
        Ok(good.then_some(()))
    }

    fn learn_moment(&mut self, get: &mut Get, record: &Raw) -> Option<()> {
        let world = self.worlds.get_mut(get.u8()? as usize)?;
        let (moment, _parent, why, step) = (get.u32()?, get.u32()?, get.u8()?, get.u32()?);
        let (root, _written) = (get.reference()?, get.u32()?);
        let (_regs, _note) = (get.str()?, get.str()?);
        // 9.2: a number is never used twice.
        if moment < world.next_moment || world.moments.len() >= MOST_MOMENTS {
            return None;
        }
        world.next_moment = moment.checked_add(1)?;
        world.present = moment;
        let about = Moment {
            moment,
            no: record.no,
            time: record.time,
            why,
            step,
        };
        let at = self.next;
        world.moments.insert(moment, Kept { about, root, at });
        Some(())
    }

    fn learn_thin(&mut self, get: &mut Get) -> Option<()> {
        let world = self.worlds.get_mut(get.u8()? as usize)?;
        for _ in 0..get.u16()? {
            let moment = get.u32()?;
            world
                .moments
                .remove(&moment)
                .filter(|_| moment != world.present)?;
        }
        Some(())
    }

    fn learn_back(&mut self, get: &mut Get) -> Option<()> {
        let world = self.worlds.get_mut(get.u8()? as usize)?;
        let (to, _kept_as, _by, _note) = (get.u32()?, get.u32()?, get.u8()?, get.str()?);
        world.present = world.moments.get(&to)?.about.moment;
        Some(())
    }

    /// The registers of a kept moment, from its record.
    pub(crate) fn regs(&mut self, kept: &Kept) -> Result<Vec<u8>, Fail> {
        let mut data = Vec::new();
        self.group(kept.at, None, &mut data)
            .map_err(|fail| match fail {
                Fail::Damaged(n) => Fail::Damaged(self.sb.rec_start + n),
                other => other,
            })?;
        let mut get = Get(&data);
        while let Some(record) = record(&mut get) {
            if record.no == kept.about.no {
                let mut body = Get(record.body);
                // world, moment, parent, why, step, root, pages_written: see `learn_moment`.
                body.raw(1 + 4 + 4 + 1 + 4 + 32 + 4);
                return Ok(body.str().unwrap_or(&[]).to_vec());
            }
        }
        Err(Fail::Damaged(self.sb.rec_start + kept.at))
    }

    /// Point 4 of 9.5: every block that a kept moment reaches is in use.
    pub(crate) fn count_all(&mut self) {
        for w in 0..self.worlds.len() {
            self.worlds[w].here = false; // its memory is not loaded yet
            let kept = self.worlds[w].moments.values();
            let roots: Vec<_> = kept.map(|kept| kept.root).collect();
            for root in roots {
                self.count(w, &root, ROOT, true);
            }
        }
    }

    /// Where to begin to read for record `no`: at the block of a group before it.
    pub(crate) fn find(&self, no: u64) -> u64 {
        let later = self.index.partition_point(|(first, _)| *first <= no);
        later.checked_sub(1).map_or(0, |i| self.index[i].1)
    }

    /// Remembers now and then where a group begins, for `find`.
    pub(crate) fn note_place(&mut self) {
        if self
            .index
            .last()
            .is_none_or(|(_, n)| self.next - n >= STRIDE)
        {
            self.index.push((self.next_no, self.next));
        }
    }
}
