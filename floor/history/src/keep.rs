//! Moments of one world in a fixed amount of memory. STAND-IN: no disk.
//!
//! A moment is the registers and a table with one entry for each page: "as in
//! the first moment", "all zero", or a place in a pool of pages. The table is
//! cut into leaves of 64 entries. Two moments share every leaf in which no
//! page changed between them, and leaves share the pages of the pool. So a
//! moment costs only what changed, and one that is dropped gives back exactly
//! what no other moment needs. (The disk format of section 9 works the same way.)
//!
//! When the memory is full, the oldest moment goes first. The first moment
//! and the present one never go: the first is part of the program file, and
//! the running world is counted from the present one.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;
use core::mem::replace;

pub const PAGE: usize = 4096;
pub type Page = [u8; PAGE];

/// Entries of one leaf.
const LEAF: usize = 64;
type Leaf = [u32; LEAF];
/// An entry that is no place in the pool: the page of the first moment, or all zero.
const FIRST: u32 = u32::MAX;
const ZERO: u32 = u32::MAX - 1;
static ZEROS: Page = [0; PAGE];

/// How much may be kept.
#[derive(Clone, Copy)]
pub struct Limits {
    pub pages: usize,
    pub leaves: usize,
    pub moments: usize,
}

/// What a moment is, for the list (MOMENTS, section 11).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct About {
    pub number: u32,
    pub time: u64,
    pub why: u8,
    pub step: u32,
}

struct Moment {
    about: About,
    regs: Vec<u8>,
    tree: Vec<Rc<Leaf>>,
}

pub struct Keep {
    /// The pages of the first moment. A page behind the end is zero.
    first: &'static [u8],
    limits: Limits,
    /// The pages that are kept, how many leaves use each, and the places that are free.
    pool: Vec<Page>,
    users: Vec<u32>,
    free: Vec<u32>,
    leaves: usize,
    moments: BTreeMap<u32, Moment>,
    /// The moment that the running world comes from.
    present: u32,
    newest: u32,
    /// The pages that were written since the present moment: page p is bit p % 64 of word p / 64.
    written: Vec<u64>,
}

impl Keep {
    /// Begins with moment 0: the first pages of a world of `pages` pages.
    pub fn new(
        first: &'static [u8],
        pages: usize,
        regs: Vec<u8>,
        time: u64,
        limits: Limits,
    ) -> Keep {
        let leaf = Rc::new([FIRST; LEAF]);
        let about = About {
            number: 0,
            time,
            why: 0,
            step: 0,
        };
        let tree = vec![leaf; pages.div_ceil(LEAF)];
        Keep {
            first,
            limits,
            pool: Vec::with_capacity(limits.pages),
            users: Vec::with_capacity(limits.pages),
            free: Vec::new(),
            leaves: 1,
            moments: BTreeMap::from([(0, Moment { about, regs, tree })]),
            present: 0,
            newest: 0,
            written: vec![0; pages.div_ceil(64)],
        }
    }

    /// These pages were written (the bitmap of TAKE).
    pub fn note(&mut self, marks: &[u64]) {
        for (all, new) in self.written.iter_mut().zip(marks) {
            *all |= new;
        }
    }

    pub fn has(&self, moment: u32) -> bool {
        self.moments.contains_key(&moment)
    }

    pub fn present(&self) -> u32 {
        self.present
    }

    /// The moments, the oldest first.
    pub fn list(&self) -> impl DoubleEndedIterator<Item = &About> {
        self.moments.values().map(|moment| &moment.about)
    }

    /// Up to three moments before a number and three after it, for a moment that is gone.
    pub fn near(&self, moment: u32) -> Vec<u32> {
        let numbers = self.moments.keys().copied();
        let mut near: Vec<u32> = numbers.clone().filter(|n| *n < moment).collect();
        near.drain(..near.len().saturating_sub(3));
        near.extend(numbers.filter(|n| *n > moment).take(3));
        near
    }

    /// Pages in the pool that are in use.
    pub fn used(&self) -> usize {
        self.pool.len() - self.free.len()
    }

    /// Does the world differ from its present moment? `own` are the bytes of
    /// page 0 that history itself writes at every put-back; they do not count.
    pub fn changed(&self, world: &[Page], own: core::ops::Range<usize>) -> bool {
        let tree = &self.moments[&self.present].tree;
        marked(&self.written).any(|page| {
            let kept = self.page(entry(tree, page), page);
            let now = &world[page];
            match page {
                0 => now[..own.start] != kept[..own.start] || now[own.end..] != kept[own.end..],
                _ => now != kept,
            }
        })
    }

    /// Keeps the world as it is now. Gives the number of the new moment and
    /// how many pages it changed. None: it does not fit, and nothing is lost.
    /// The moment `spare` is not dropped to make room.
    pub fn save(
        &mut self,
        world: &[Page],
        regs: Vec<u8>,
        about: (u8, u32, u64),
        spare: u32,
    ) -> Option<(u32, usize)> {
        let tree = &self.moments[&self.present].tree;
        let changed: Vec<usize> = marked(&self.written)
            .filter(|page| world[*page] != *self.page(entry(tree, *page), *page))
            .collect();
        let pages = changed.iter().filter(|page| world[**page] != ZEROS).count();
        let leaves = changed
            .iter()
            .map(|page| page / LEAF)
            .collect::<BTreeSet<_>>()
            .len();
        if !self.make_room(pages, leaves, spare) {
            return None;
        }
        let mut tree = self.moments[&self.present].tree.clone();
        for page in &changed {
            let entry = match world[*page] == ZEROS {
                true => ZERO,
                false => self.keep(&world[*page]),
            };
            self.set(&mut tree, *page, entry);
        }
        self.newest += 1;
        let (why, step, time) = about;
        let about = About {
            number: self.newest,
            time,
            why,
            step,
        };
        self.moments
            .insert(self.newest, Moment { about, regs, tree });
        self.present = self.newest;
        self.written.fill(0);
        Some((self.newest, changed.len()))
    }

    /// Puts the pages of a moment into the world and makes it the present
    /// one. Gives its registers and how many pages were not the same.
    /// Whoever changes page 0 afterwards must say so with `note`.
    pub fn back(&mut self, world: &mut [Page], to: u32) -> Option<(Vec<u8>, usize)> {
        let there = self.moments.get(&to)?;
        let here = &self.moments[&self.present];
        let mut differ: BTreeSet<usize> = marked(&self.written).collect();
        for (number, (a, b)) in here.tree.iter().zip(&there.tree).enumerate() {
            if !Rc::ptr_eq(a, b) {
                let pages = (0..LEAF).filter(|at| a[*at] != b[*at]);
                differ.extend(pages.map(|at| number * LEAF + at));
            }
        }
        let (pages, mut count) = (world.len(), 0);
        for page in differ.into_iter().filter(|page| *page < pages) {
            let kept = self.page(entry(&there.tree, page), page);
            if world[page] != *kept {
                world[page] = *kept;
                count += 1;
            }
        }
        let regs = there.regs.clone();
        self.present = to;
        self.written.fill(0);
        Some((regs, count))
    }

    // --- the pool ----------------------------------------------------------

    fn page(&self, entry: u32, page: usize) -> &Page {
        match entry {
            ZERO => &ZEROS,
            FIRST => {
                let at = page * PAGE;
                let bytes = self.first.get(at..at + PAGE);
                bytes
                    .and_then(|bytes| bytes.try_into().ok())
                    .unwrap_or(&ZEROS)
            }
            place => &self.pool[place as usize],
        }
    }

    /// Puts a page into the pool. `make_room` has looked that there is room.
    fn keep(&mut self, page: &Page) -> u32 {
        match self.free.pop() {
            Some(place) => {
                self.pool[place as usize] = *page;
                self.users[place as usize] = 1;
                place
            }
            None => {
                self.pool.push(*page);
                self.users.push(1);
                self.pool.len() as u32 - 1
            }
        }
    }

    fn give_back(&mut self, entry: u32) {
        if entry < ZERO {
            self.users[entry as usize] -= 1;
            if self.users[entry as usize] == 0 {
                self.free.push(entry);
            }
        }
    }

    /// Changes one entry of the table of a new moment. A leaf that another
    /// moment uses too is copied first.
    fn set(&mut self, tree: &mut [Rc<Leaf>], page: usize, entry: u32) {
        let leaf = &mut tree[page / LEAF];
        if Rc::get_mut(leaf).is_none() {
            let copy = **leaf;
            for entry in copy.into_iter().filter(|entry| *entry < ZERO) {
                self.users[entry as usize] += 1;
            }
            *leaf = Rc::new(copy);
            self.leaves += 1;
        }
        let leaf = Rc::get_mut(leaf).expect("it is ours alone now");
        let old = replace(&mut leaf[page % LEAF], entry);
        self.give_back(old);
    }

    /// Drops the oldest moments until so much more fits. False = it can
    /// never fit; then nothing was dropped.
    fn make_room(&mut self, pages: usize, leaves: usize, spare: u32) -> bool {
        let fits = |keep: &Keep| {
            keep.used() + pages <= keep.limits.pages
                && keep.leaves + leaves <= keep.limits.leaves
                && keep.moments.len() < keep.limits.moments
        };
        if fits(self) {
            return true;
        }
        // What stays in any case: the pages of these moments.
        let stay = [0, self.present, spare];
        let mut places = BTreeSet::new();
        for number in stay {
            for leaf in &self.moments.get(&number).map_or(&Vec::new(), |m| &m.tree)[..] {
                places.extend(leaf.iter().copied().filter(|entry| *entry < ZERO));
            }
        }
        let trees = 3 * self.written.len(); // a tree has as many leaves as the bitmap has words
        if places.len() + pages > self.limits.pages || trees + leaves > self.limits.leaves {
            return false;
        }
        while !fits(self) {
            let oldest = self
                .moments
                .keys()
                .copied()
                .find(|number| !stay.contains(number));
            let Some(oldest) = oldest else {
                return false;
            };
            self.drop_moment(oldest);
        }
        true
    }

    fn drop_moment(&mut self, number: u32) {
        let Some(moment) = self.moments.remove(&number) else {
            return;
        };
        for leaf in moment.tree {
            // Only the last user of a leaf gives its pages back.
            if let Ok(leaf) = Rc::try_unwrap(leaf) {
                leaf.into_iter().for_each(|entry| self.give_back(entry));
                self.leaves -= 1;
            }
        }
    }
}

fn entry(tree: &[Rc<Leaf>], page: usize) -> u32 {
    tree[page / LEAF][page % LEAF]
}

/// The numbers of the bits that are set.
fn marked(marks: &[u64]) -> impl Iterator<Item = usize> {
    marks.iter().enumerate().flat_map(|(word, bits)| {
        (0..64)
            .filter(move |bit| bits >> bit & 1 != 0)
            .map(move |bit| word * 64 + bit)
    })
}
