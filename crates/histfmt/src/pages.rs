//! The page area (9.1, 9.6): the trees of the moments, which blocks are free,
//! and how world memory becomes a moment and a moment world memory.

use crate::{Block, Disk, Fail, Get, HEAD, History, Moment, Pages, ZERO, short, sum};
use abi::{REFS, Ref, rec};
use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

/// The level of the root. Level 0 are the pages, 1 the leaves, 2 the middle nodes.
pub(crate) const ROOT: usize = abi::LEVELS as usize;
/// 9.1: block 0 = all zero, at every level.
pub(crate) const NOTHING: Ref = Ref {
    block: 0,
    sum: [0; 24],
};
/// Only in `World::tree`: this part of the memory is in no block that we know.
const UNSURE: Ref = Ref {
    block: u64::MAX,
    sum: [0; 24],
};
/// No world has more kept moments than this (9.6). `keep` never comes near it;
/// it bounds the memory that a strange disk can ask for.
pub(crate) const MOST_MOMENTS: usize = 10_000;
/// A count that never goes down again before the next start.
const STUCK: u16 = u16::MAX;

/// A kept moment.
#[derive(Clone, Copy)]
pub(crate) struct Kept {
    pub about: Moment,
    pub root: Ref,
    /// Where its registers are: the record block with which its group begins.
    pub at: u64,
}

pub(crate) struct World {
    pub pages: u32,
    pub moments: BTreeMap<u32, Kept>,
    pub present: u32,
    pub next_moment: u32,
    /// What the memory of the world holds, as references: `tree[0]` one for
    /// each page, `tree[1]` one for each leaf, up to the root in `tree[3]`.
    /// So a save reads nothing, and it writes only what is new.
    pub tree: [Vec<Ref>; ROOT + 1],
    /// The pages that were written since: page `p` is bit `p % 64` of word
    /// `p / 64`. A save that finds no room leaves them here for the next one.
    pub written: Vec<u64>,
    /// `tree` and `written` are right: after `load`, or when the world is new.
    pub here: bool,
    /// For each block of the page area, how many nodes and moments of this
    /// world refer to it, and how many blocks have one at least.
    pub users: Vec<u16>,
    pub used: u64,
}

/// The number of pages and nodes at each level of the tree of a world.
fn levels(pages: u32) -> [usize; ROOT + 1] {
    let leaves = (pages as usize).div_ceil(REFS);
    [pages as usize, leaves, leaves.div_ceil(REFS), 1]
}

/// The smallest page area, in blocks, in which each of these worlds has a
/// share for five whole worlds (9.6). `None` if a world has no page, or more
/// than three levels can hold.
pub fn room_needed(pages: &[u32]) -> Option<u64> {
    let all: u64 = pages.iter().map(|p| *p as u64).sum();
    let needed = |p: &u32| {
        let whole = levels(*p).iter().sum::<usize>() as u64;
        (1..=REFS.pow(3) as u32)
            .contains(p)
            .then(|| (5 * whole * all).div_ceil(*p as u64))
    };
    pages
        .iter()
        .map(needed)
        .try_fold(0, |most, one| Some(most.max(one?)))
}

/// The bytes of a THIN record for so many moments.
pub(crate) fn thin_size(moments: usize) -> usize {
    HEAD + 1 + 2 + 4 * moments
}

/// The pages whose bits are set.
fn marks(words: &[u64]) -> impl Iterator<Item = u32> {
    let some = words.iter().enumerate().filter(|(_, word)| **word != 0);
    some.flat_map(|(i, word)| {
        let set = (0..64u32).filter(move |bit| word >> bit & 1 != 0);
        set.map(move |bit| i as u32 * 64 + bit)
    })
}

/// Entry `i` of a node.
fn entry(node: &Block, i: usize) -> Ref {
    let mut get = Get(&node[i * size_of::<Ref>()..]);
    get.reference().unwrap_or(NOTHING)
}

impl World {
    pub fn new(pages: u32, page_blocks: u64) -> World {
        World {
            pages,
            moments: BTreeMap::new(),
            present: 0,
            next_moment: 0,
            tree: levels(pages).map(|n| vec![NOTHING; n]),
            written: vec![0; (pages as usize).div_ceil(64)],
            here: true,
            users: vec![0; page_blocks as usize],
            used: 0,
        }
    }

    /// These pages were written too. Bits behind the last page do not count.
    pub fn mark(&mut self, dirty: &[u64]) {
        for (word, more) in self.written.iter_mut().zip(dirty) {
            *word |= more;
        }
        if let (Some(last), odd @ 1..) = (self.written.last_mut(), self.pages % 64) {
            *last &= (1 << odd) - 1;
        }
    }

    /// The bytes of node `i` of `level`: the references of the level below.
    fn node(&self, level: usize, i: usize, to: &mut Block) {
        to.fill(0);
        let refs = self.tree[level - 1][i * REFS..].iter();
        for (place, r) in to.chunks_exact_mut(size_of::<Ref>()).zip(refs) {
            let (block, sum) = place.split_at_mut(size_of::<u64>());
            block.copy_from_slice(&r.block.to_le_bytes());
            sum.copy_from_slice(&r.sum);
        }
    }

    /// How many blocks a save of `written` pages can need: the pages, and the
    /// nodes above them.
    fn need(&self, written: usize) -> u64 {
        let [_, leaves, middles, root] = levels(self.pages);
        (written + written.min(leaves) + written.min(middles) + root) as u64
    }
}

impl<D: Disk> History<D> {
    /// The share of a world in the page area: its part of all world memory (9.6).
    fn share(&self, w: usize) -> u64 {
        let all: u64 = self.worlds.iter().map(|world| world.pages as u64).sum();
        (self.sb.page_blocks as u128 * self.worlds[w].pages as u128 / all.max(1) as u128) as u64
    }

    /// How many blocks of its share a world does not use.
    fn free(&self, w: usize) -> u64 {
        self.share(w).saturating_sub(self.worlds[w].used)
    }

    /// Does a kept moment of any world use this block of the page area?
    pub(crate) fn in_use(&self, block: u64) -> bool {
        let i = block.wrapping_sub(self.sb.page_start) as usize;
        let used = |world: &World| world.users.get(i).is_some_and(|n| *n != 0);
        self.worlds.iter().any(used)
    }

    /// The next free block. The search goes round and round, so what one save
    /// writes lies in rising order, side by side where there is room. But it
    /// goes round only once for one save: a block counts as used only when the
    /// node above it is written, and nobody may get it twice.
    fn free_block(&mut self) -> Result<u64, Fail> {
        while self.unseen > 0 {
            let block = self.sb.page_start + self.cursor;
            self.cursor = (self.cursor + 1) % self.sb.page_blocks;
            self.unseen -= 1;
            if !self.in_use(block) {
                return Ok(block);
            }
        }
        Err(Fail::Full)
    }

    /// Reads a page or a node and compares its sum. A block that cannot be
    /// read is as good as a damaged one.
    fn fetch(&mut self, r: &Ref, to: &mut Block) -> Result<(), Fail> {
        let area = self.sb.page_start..self.sb.page_start + self.sb.page_blocks;
        let right = area.contains(&r.block)
            && self.disk.read(r.block, to).is_ok()
            && (short(&sum(to)) == r.sum || cfg!(feature = "bad_sum"));
        right.then_some(()).ok_or(Fail::Damaged(r.block))
    }

    /// One more (`up`) or one less node or moment of world `w` refers to
    /// `block`. True if it was the first, or the last one.
    fn turn(&mut self, w: usize, block: u64, up: bool) -> bool {
        let world = &mut self.worlds[w];
        let i = block.wrapping_sub(self.sb.page_start) as usize;
        let Some(users) = world.users.get_mut(i).filter(|n| **n != STUCK) else {
            return false; // all zero, or a block that stays as it is
        };
        let before = *users;
        *users = if up {
            before + 1
        } else {
            before.saturating_sub(1)
        };
        match (before, up) {
            (0, true) => world.used += 1,
            (1, false) => world.used -= 1,
            _ => return false,
        }
        true
    }

    /// The same for a whole tree: below a block that gets its first user, or
    /// loses its last one, everything has one more or one less too. So only
    /// what a moment does not share with another one is ever looked at.
    pub(crate) fn count(&mut self, w: usize, r: &Ref, level: usize, up: bool) {
        if !self.turn(w, r.block, up) || level == 0 {
            return;
        }
        let mut node = ZERO;
        if self.fetch(r, &mut node).is_ok() {
            for i in 0..REFS {
                self.count(w, &entry(&node, i), level - 1, up);
            }
        } else if up {
            // A damaged node: nobody knows what lies below it, so nothing
            // below it is counted, now or when its moments go.
            self.worlds[w].users[(r.block - self.sb.page_start) as usize] = STUCK;
        }
    }

    /// Is there room in the share for a save of everything that was written (9.6)?
    pub(crate) fn has_room(&self, w: usize) -> bool {
        let world = &self.worlds[w];
        let written: u32 = world.written.iter().map(|word| word.count_ones()).sum();
        self.free(w) >= world.need(written as usize) && world.moments.len() < MOST_MOMENTS
    }

    /// The moments that must go before a save (9.6): none if it has room, else
    /// as many as it takes until a whole world fits. They are counted out
    /// already, but their blocks are only free when THIN is on disk. `size` are
    /// the bytes that the save itself puts into the record: no moment goes for nothing.
    pub(crate) fn make_room(
        &mut self,
        w: usize,
        spared: u32,
        size: usize,
    ) -> Result<Vec<u32>, Fail> {
        if self.has_room(w) {
            return Ok(Vec::new());
        }
        if cfg!(feature = "bad_room") {
            return Err(Fail::Full);
        }
        let world = &self.worlds[w];
        let stay = [0, world.present, spared];
        let mut order: Vec<(bool, u32)> = world
            .moments
            .values()
            .filter(|kept| !stay.contains(&kept.about.moment))
            .map(|kept| (kept.about.why != rec::WHY_TIMER, kept.about.moment))
            .collect();
        order.sort();
        let whole = world.need(world.pages as usize);
        self.fits(w as u8, &[thin_size(order.len()), size])?;
        let order: Vec<u32> = order.into_iter().map(|(_, moment)| moment).collect();
        Ok(self.count_out(w, &order, whole))
    }

    /// Counts out these moments, one after another, until `enough` blocks of
    /// the share are free. Gives those that go. The caller has made sure that
    /// the record has room to say so.
    pub(crate) fn count_out(&mut self, w: usize, order: &[u32], enough: u64) -> Vec<u32> {
        let mut gone = Vec::new();
        for moment in order {
            let crowded = self.worlds[w].moments.len() - gone.len() >= MOST_MOMENTS;
            if self.free(w) >= enough && !crowded {
                break;
            }
            let root = self.worlds[w].moments[moment].root;
            self.count(w, &root, ROOT, false);
            gone.push(*moment);
        }
        gone
    }

    /// Writes a page or a node, if it is not what `tree` has in its place
    /// already. False if it is.
    fn store(&mut self, w: usize, level: usize, i: usize, block: &Block) -> Result<bool, Fail> {
        let mut new = NOTHING;
        let zero = *block == ZERO;
        if !zero {
            new.sum = short(&sum(block));
        }
        let old = self.worlds[w].tree[level][i];
        if (old.block == 0) == zero && old.sum == new.sum {
            return Ok(false);
        }
        if !zero {
            new.block = self.free_block()?;
            self.put(false, new.block, block)?;
        }
        self.worlds[w].tree[level][i] = new;
        Ok(true)
    }

    /// Steps 2 and 3 of 9.3: the pages that were written and are new, then
    /// the nodes above them, level by level. Gives the number of pages.
    pub(crate) fn write_tree(&mut self, w: usize, pages: &dyn Pages) -> Result<u32, Fail> {
        self.unseen = self.sb.page_blocks;
        let mut block = ZERO;
        let mut changed = 0;
        let mut todo: Vec<u32> = marks(&self.worlds[w].written).collect();
        for level in 0..=ROOT {
            let mut above: Vec<u32> = Vec::new();
            for i in todo {
                match level {
                    0 => pages.read(i, &mut block),
                    _ => self.worlds[w].node(level, i as usize, &mut block),
                }
                if !self.store(w, level, i as usize, &block)? {
                    continue;
                }
                if level == 0 {
                    changed += 1;
                } else {
                    // The new node refers to all of these.
                    for below in 0..REFS {
                        self.turn(w, entry(&block, below).block, true);
                    }
                }
                if above.last() != Some(&(i / REFS as u32)) {
                    above.push(i / REFS as u32);
                }
            }
            todo = above;
        }
        let root = self.worlds[w].tree[ROOT][0];
        self.turn(w, root.block, true); // the moment refers to it
        Ok(changed)
    }

    /// Makes world memory equal to the tree below `want`, except page 0, which
    /// only the caller writes. Loads what is different and nothing else.
    ///
    /// If it fails in the middle, `tree` still says what the memory holds, so
    /// the next call goes on from there.
    pub(crate) fn bring(
        &mut self,
        w: usize,
        level: usize,
        i: usize,
        want: &Ref,
        pages: &mut dyn Pages,
    ) -> Result<(), Fail> {
        let have = self.worlds[w].tree[level][i];
        let same = (have.block == 0) == (want.block == 0) && have.sum == want.sum;
        if !same || have.block == UNSURE.block {
            let mut block = ZERO;
            if want.block != 0 && (level, i) != (0, 0) {
                self.fetch(want, &mut block)?;
            }
            if level == 0 {
                if i != 0 {
                    pages.write(i as u32, &block);
                }
            } else {
                self.worlds[w].tree[level][i] = UNSURE;
                let end = self.worlds[w].tree[level - 1].len().min((i + 1) * REFS);
                for below in i * REFS..end {
                    self.bring(w, level - 1, below, &entry(&block, below % REFS), pages)?;
                }
            }
        }
        self.worlds[w].tree[level][i] = *want;
        Ok(())
    }

    /// World memory becomes this tree. Gives page 0, which is not in memory yet.
    pub(crate) fn bring_all(
        &mut self,
        w: usize,
        root: &Ref,
        pages: &mut dyn Pages,
    ) -> Result<Block, Fail> {
        let world = &mut self.worlds[w];
        // What was written and not saved is in no tree: it must be loaded in any case.
        for page in marks(&world.written) {
            let mut i = page as usize;
            for level in &mut world.tree {
                level[i] = UNSURE;
                i /= REFS;
            }
        }
        world.written.fill(0);
        world.mark(&[1]);
        self.bring(w, ROOT, 0, root, pages)?;
        let mut page = ZERO;
        let first = self.worlds[w].tree[0][0];
        if first.block != 0 {
            self.fetch(&first, &mut page)?;
        }
        Ok(page)
    }
}
