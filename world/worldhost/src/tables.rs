//! Counting the page-table frames that a real kernel would need for a space.
//!
//! Contract, section 5.4: "Page tables for spaces come from the world's own
//! pool of `pages / 64 + 512` frames". worldhost has no page tables of its
//! own for a space (the host's kernel has), so it counts what our kernel
//! would use: four levels with 512 entries each.
//!
//! The top table of a space comes from the pool too, and UNMAP gives no table
//! frames back (5.4). So the top table counts as
//! one frame as soon as the space holds anything, and only CLEAR gives frames
//! back ("empty again, its tables are free"). A world kernel that lives with
//! this also lives with a kernel that frees earlier.

use std::collections::BTreeSet;

/// The size of a world's pool.
pub fn limit(world_pages: u32) -> u32 {
    world_pages / 64 + 512
}

/// The tables of one space.
#[derive(Default)]
pub struct Tables {
    level1: BTreeSet<u64>, // tables that map 2 MB each (pages)
    level2: BTreeSet<u64>, // tables that map 1 GB each
    level3: BTreeSet<u64>, // tables that map 512 GB each
}

impl Tables {
    /// Frames in use by this space.
    pub fn frames(&self) -> u32 {
        if self.level3.is_empty() {
            0
        } else {
            1 + (self.level3.len() + self.level2.len() + self.level1.len()) as u32
        }
    }

    /// How many more frames a mapping at `vaddr` would need.
    pub fn needs(&self, vaddr: u64) -> u32 {
        let top = if self.level3.is_empty() { 1 } else { 0 };
        top + !self.level3.contains(&(vaddr >> 39)) as u32
            + !self.level2.contains(&(vaddr >> 30)) as u32
            + !self.level1.contains(&(vaddr >> 21)) as u32
    }

    /// Notes the tables of a mapping at `vaddr`.
    pub fn add(&mut self, vaddr: u64) {
        self.level3.insert(vaddr >> 39);
        self.level2.insert(vaddr >> 30);
        self.level1.insert(vaddr >> 21);
    }

    /// True if no table covers the 2 MB around `vaddr`: nothing was ever mapped there.
    pub fn untouched(&self, vaddr: u64) -> bool {
        !self.level1.contains(&(vaddr >> 21))
    }

    pub fn clear(&mut self) {
        self.level1.clear();
        self.level2.clear();
        self.level3.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pool_of_a_64_mb_world() {
        assert_eq!(limit(16_384), 768);
        assert_eq!(limit(262_144), 4_608);
    }

    #[test]
    fn a_first_page_needs_four_frames_and_its_neighbour_none() {
        let mut t = Tables::default();
        assert_eq!(t.frames(), 0);
        assert_eq!(t.needs(0x40_0000), 4);
        t.add(0x40_0000);
        assert_eq!(t.frames(), 4);
        assert_eq!(t.needs(0x40_1000), 0);
        assert_eq!(t.needs(0x60_0000), 1, "the next 2 MB need one more table");
        assert_eq!(t.needs(0x4000_0000), 2, "the next 1 GB need two");
        assert_eq!(
            t.needs(0x7FFF_FFFF_E000),
            3,
            "the top of the range needs three"
        );
        t.add(0x7FFF_FFFF_E000);
        assert_eq!(t.frames(), 7);
        assert!(t.untouched(0x1000_0000));
        assert!(!t.untouched(0x40_3000));
        t.clear();
        assert_eq!(t.frames(), 0);
    }
}
