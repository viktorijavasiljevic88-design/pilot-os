//! The kernel half of the page tables (section 4, step 7, and section 5.1).
//!
//! The boot program makes: the direct map of all RAM, the kernel file at its
//! address, the kernel's stacks, the still empty table for device registers,
//! and the temporary 1:1 map of the first 4 GB. The kernel takes it from there.
//!
//! The tables are written through plain addresses. In the boot program an
//! address in the tables is also where the memory can be reached. The tests
//! use ordinary memory in the same way.

use abi::layout::{DIRECT_MAP, KERNEL_IO, KERNEL_STACKS};

pub const WRITE: u64 = 2;
pub const NO_RUN: u64 = 1 << 63;
const PRESENT: u64 = 1;
const BIG: u64 = 0x80;
const ADDRESS: u64 = 0x000F_FFFF_FFFF_F000;
const PAGE: u64 = 4096;
const BIG_PAGE: u64 = 2 * 1024 * 1024;

/// The stacks of 5.1 in pages: the kernel stack of 32 KB, then the four
/// emergency stacks of 16 KB. The kernel counts on exactly this order.
const STACKS: [u64; 5] = [8, 4, 4, 4, 4];
pub const STACK_PAGES: u64 = 24;

pub struct Tables {
    /// The top table. Its address goes into CR3.
    pub top: u64,
    next: u64,
    end: u64,
}

impl Tables {
    /// # Safety
    /// `pool` is the address of `pages` pages, all zero, that nothing else
    /// uses. Every address later given to `direct`, `low_4g`, `pages` and
    /// `stacks` is only written into the tables, never read or written itself.
    pub unsafe fn new(pool: u64, pages: u64) -> Tables {
        Tables {
            top: pool,
            next: pool + PAGE,
            end: pool + pages * PAGE,
        }
    }

    /// The table one level below `table` for the address `virt`. It is made
    /// if it is not there yet. `None` if the pool is used up.
    fn below(&mut self, table: u64, virt: u64, shift: u32) -> Option<u64> {
        // SAFETY: `table` is a page of the pool (see `new`), and the index is below 512.
        let entry = unsafe { &mut *(table as *mut u64).add((virt >> shift) as usize & 511) };
        if *entry & PRESENT == 0 {
            if self.next == self.end {
                return None;
            }
            // Rights are decided at the last level only. No table of the
            // kernel half is ever open to ring 3.
            *entry = self.next | PRESENT | WRITE;
            self.next += PAGE;
        }
        Some(*entry & ADDRESS)
    }

    fn map(&mut self, virt: u64, phys: u64, rights: u64, big: bool) -> Option<()> {
        let mut table = self.top;
        let levels: &[u32] = if big { &[39, 30] } else { &[39, 30, 21] };
        for shift in levels {
            table = self.below(table, virt, *shift)?;
        }
        let (shift, kind) = if big { (21, BIG) } else { (12, 0) };
        // SAFETY: as in `below`.
        unsafe {
            *(table as *mut u64).add((virt >> shift) as usize & 511) =
                phys | rights | kind | PRESENT
        };
        Some(())
    }

    /// A piece of RAM in the direct map, in 2 MB pages: readable and
    /// writable, never runnable.
    pub fn direct(&mut self, base: u64, len: u64) -> Option<()> {
        let mut at = base / BIG_PAGE * BIG_PAGE;
        while at < base + len {
            self.map(DIRECT_MAP + at, at, WRITE | NO_RUN, true)?;
            at += BIG_PAGE;
        }
        Some(())
    }

    /// The temporary 1:1 map of the first 4 GB. The boot program still runs
    /// there when it switches to these tables. The kernel removes it.
    pub fn low_4g(&mut self) -> Option<()> {
        (0..2048).try_for_each(|i| self.map(i * BIG_PAGE, i * BIG_PAGE, WRITE, true))
    }

    /// `len` bytes at `virt` that lie at `phys`, in pages of 4 KB.
    pub fn pages(&mut self, virt: u64, phys: u64, len: u64, rights: u64) -> Option<()> {
        (0..len.div_ceil(PAGE))
            .try_for_each(|i| self.map(virt + i * PAGE, phys + i * PAGE, rights, false))
    }

    /// The stacks at `KERNEL_STACKS`, in `STACK_PAGES` pages of memory at
    /// `phys`. Returns the top of the first one, the kernel stack.
    pub fn stacks(&mut self, mut phys: u64) -> Option<u64> {
        let mut virt = KERNEL_STACKS;
        for pages in STACKS {
            // One empty page below each stack: a stack that grows too far
            // stops there with a fault and cannot write over its neighbour.
            virt += PAGE;
            self.pages(virt, phys, pages * PAGE, WRITE | NO_RUN)?;
            virt += pages * PAGE;
            phys += pages * PAGE;
        }
        Some(KERNEL_STACKS + (1 + STACKS[0]) * PAGE)
    }

    /// Makes the table for the 512 GB at `KERNEL_IO` exist, still empty. The
    /// kernel fills it as it finds the devices. Every address space copies
    /// the top entries of the kernel half, so they must all exist before the
    /// first copy is made.
    // Section 4: this row of 5.1 is still empty at the jump. The kernel maps
    // the registers and the framebuffer itself, because only the kernel
    // finds the registers of the MSI-X tables.
    pub fn io_room(&mut self) -> Option<()> {
        self.below(self.top, KERNEL_IO, 39).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abi::layout::KERNEL_BASE;

    #[repr(align(4096))]
    #[derive(Clone)]
    struct Page([u64; 512]);

    fn pool(pages: usize) -> (Vec<Page>, Tables) {
        let memory = vec![Page([0; 512]); pages];
        // SAFETY: the pages are zero and belong to this test alone.
        let tables = unsafe { Tables::new(memory.as_ptr() as u64, pages as u64) };
        (memory, tables)
    }

    /// What the processor would find for `virt`: the address and the rights
    /// bits of the last level. The rights of the levels above must allow it too.
    fn look(top: u64, virt: u64) -> Option<(u64, u64)> {
        let mut table = top;
        for shift in [39, 30, 21, 12] {
            let entry = unsafe { *(table as *const u64).add((virt >> shift) as usize & 511) };
            if entry & PRESENT == 0 {
                return None;
            }
            assert_eq!(entry & 4, 0, "open to ring 3 at {virt:#x}");
            if shift == 12 || entry & BIG != 0 {
                let within = virt & ((1 << shift) - 1);
                return Some((
                    (entry & ADDRESS & !((1 << shift) - 1)) + within,
                    entry & (WRITE | NO_RUN),
                ));
            }
            assert_eq!(
                entry & (WRITE | NO_RUN),
                WRITE,
                "an upper level limits the rights"
            );
            table = entry & ADDRESS;
        }
        None
    }

    #[test]
    fn the_direct_map_reaches_all_ram_and_cannot_run() {
        let (_memory, mut t) = pool(8);
        t.direct(0x10_0000, 0x70_0000).unwrap(); // 1 MB to 8 MB
        t.direct(0x1_4000_0000, PAGE).unwrap(); // one page above 5 GB
        for phys in [0x10_0000u64, 0x12_3456, 0x7F_FFFF, 0x1_4000_0FFF] {
            assert_eq!(look(t.top, DIRECT_MAP + phys), Some((phys, WRITE | NO_RUN)));
        }
        assert_eq!(look(t.top, DIRECT_MAP + 0x80_0000), None);
        assert_eq!(look(t.top, 0x10_0000), None);
    }

    #[test]
    fn the_first_4_gb_are_mapped_1_to_1() {
        let (_memory, mut t) = pool(8);
        t.low_4g().unwrap();
        for addr in [0u64, 0x1234, 0x3FFF_FFFF, 0x8000_0000, 0xFFFF_FFFF] {
            assert_eq!(look(t.top, addr), Some((addr, WRITE)));
        }
        assert_eq!(look(t.top, 0x1_0000_0000), None);
    }

    #[test]
    fn kernel_code_cannot_be_written_and_data_cannot_run() {
        let (_memory, mut t) = pool(8);
        t.pages(KERNEL_BASE, 0x20_0000, 0x1800, 0).unwrap();
        t.pages(KERNEL_BASE + 0x2000, 0x20_2000, 0x1000, NO_RUN)
            .unwrap();
        t.pages(KERNEL_BASE + 0x3000, 0x20_3000, 1, WRITE | NO_RUN)
            .unwrap();
        assert_eq!(look(t.top, KERNEL_BASE + 0x1234), Some((0x20_1234, 0)));
        assert_eq!(look(t.top, KERNEL_BASE + 0x2000), Some((0x20_2000, NO_RUN)));
        assert_eq!(
            look(t.top, KERNEL_BASE + 0x3FFF),
            Some((0x20_3FFF, WRITE | NO_RUN))
        );
        assert_eq!(look(t.top, KERNEL_BASE + 0x4000), None);
    }

    #[test]
    fn every_stack_has_an_empty_page_below() {
        let (_memory, mut t) = pool(8);
        let top = t.stacks(0x30_0000).unwrap();
        assert_eq!(top, KERNEL_STACKS + 0x9000);
        // (first page, pages) of each stack, counted from KERNEL_STACKS.
        let stacks = [(1u64, 8u64), (10, 4), (15, 4), (20, 4), (25, 4)];
        let mut phys = 0x30_0000;
        let mut mapped = 0;
        for page in 0..32 {
            let found = look(t.top, KERNEL_STACKS + page * PAGE);
            if stacks
                .iter()
                .any(|(first, pages)| (*first..first + pages).contains(&page))
            {
                assert_eq!(found, Some((phys, WRITE | NO_RUN)), "page {page}");
                phys += PAGE;
                mapped += 1;
            } else {
                assert_eq!(found, None, "page {page} must be empty");
            }
        }
        assert_eq!(mapped, STACK_PAGES);
        assert_eq!(STACKS.iter().sum::<u64>(), STACK_PAGES);
    }

    #[test]
    fn the_room_for_device_registers_exists_and_is_empty() {
        let (_memory, mut t) = pool(8);
        t.io_room().unwrap();
        let entry = unsafe { *(t.top as *const u64).add(510) };
        assert_eq!(entry & (PRESENT | 4), PRESENT);
        assert_eq!(look(t.top, KERNEL_IO), None);
    }

    #[test]
    fn a_pool_that_is_used_up_is_noticed() {
        let (_memory, mut t) = pool(3);
        assert!(t.direct(0, BIG_PAGE).is_some()); // needs the top table and two more
        assert!(t.io_room().is_none());
        assert!(t.pages(KERNEL_BASE, 0, PAGE, 0).is_none());
    }
}
