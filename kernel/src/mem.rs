//! Memory: free frames, page tables, and the only way the kernel reads or
//! writes the memory of a program or a world (sections 5, 6 and 7.3).

use crate::world::Pages;
use crate::{fence, pci, stop};
use abi::layout::{DIRECT_MAP, KERNEL_IO};
use abi::{PAGE, Range};

// Bits of a page-table entry.
pub const PRESENT: u64 = 1;
pub const WRITE: u64 = 1 << 1;
pub const RING3: u64 = 1 << 2;
/// With the cache kinds the kernel sets at start, these two bits together mean "uncached".
pub const UNCACHED: u64 = 1 << 3 | 1 << 4;
/// The processor sets this bit when something is written through the entry.
pub const DIRTY: u64 = 1 << 6;
/// In a table above the last level: a big page, and no further table.
const BIG: u64 = 1 << 7;
/// A bit the processor ignores. The kernel marks pages that are not RAM with
/// it (the framebuffer, device registers): they are not in the direct map,
/// so the kernel must never follow a program's pointer into them.
pub const NOT_RAM: u64 = 1 << 9;
pub const NO_RUN: u64 = 1 << 63;
pub const ADDRESS: u64 = 0x000F_FFFF_FFFF_F000;

/// The first address above the lower half, where everything of ring 3 lives.
pub const LOWER_HALF_END: u64 = 1 << 47;

/// Where the kernel can reach the RAM at `phys`: in the direct map (5.1).
pub fn at(phys: u64) -> *mut u8 {
    (DIRECT_MAP + phys) as *mut u8
}

/// The free memory, and the kernel's own part of every address space.
/// Everything is made at start and nothing is ever given back, so this is
/// all the "allocator" the kernel has (section 6).
pub struct Frames {
    free: [Range; 64],
    /// The kernel's own top page table. Every address space copies its upper half.
    pub top: u64,
    /// The next free address in the room for registers (5.1).
    io_next: u64,
}

impl Frames {
    pub const fn new() -> Frames {
        Frames {
            free: [Range { base: 0, len: 0 }; 64],
            top: 0,
            io_next: KERNEL_IO,
        }
    }

    pub fn fill(&mut self, ram: &[Range]) {
        self.free[..ram.len()].copy_from_slice(ram);
    }

    /// `pages` pages of RAM in one piece, all zero. If memory is short the
    /// kernel says how much is missing and stops (5.6).
    pub fn take(&mut self, pages: u64) -> u64 {
        let len = pages * PAGE;
        let Some(piece) = self.free.iter_mut().find(|piece| piece.len >= len) else {
            let most = self.free.iter().map(|piece| piece.len).max().unwrap_or(0);
            stop!(
                "too little memory: {} KB more are needed in one piece",
                (len - most) / 1024
            );
        };
        let phys = piece.base;
        piece.base += len;
        piece.len -= len;
        // SAFETY: the boot program lists only free RAM, all of it in the direct map; this piece is now ours.
        unsafe { at(phys).write_bytes(0, len as usize) };
        phys
    }

    pub fn left(&self) -> u64 {
        self.free.iter().map(|piece| piece.len).sum()
    }

    /// Where the highest piece of RAM ends. Taking memory does not change it.
    pub fn end(&self) -> u64 {
        let ends = self.free.iter().map(|piece| piece.base + piece.len);
        ends.max().unwrap_or(0)
    }

    /// Shows the kernel registers or the screen memory, for good (5.1).
    pub fn show_kernel(&mut self, place: Range) -> u64 {
        let at;
        (at, self.io_next) = map_device(self, self.top, self.io_next, place, 0);
        at
    }
}

/// The tables of the IOMMU are ordinary memory too.
impl fence::Tables for Frames {
    fn new_table(&mut self) -> u64 {
        self.take(1)
    }

    fn entry(&mut self, table: u64, index: u64) -> &mut u64 {
        // SAFETY: `table` came from `new_table`. The IOMMU only reads it.
        unsafe { &mut *entry(table, index) }
    }
}

/// Entry `index` of the page table at `table`.
pub fn entry(table: u64, index: u64) -> *mut u64 {
    at(table).cast::<u64>().wrapping_add((index & 511) as usize)
}

/// The last-level entry for the address `virt` in the address space with the
/// top table `top`. Missing tables come from `new`, each an empty page.
/// `None` = `new` has no more.
pub fn last_entry(top: u64, virt: u64, new: &mut dyn FnMut() -> Option<u64>) -> Option<*mut u64> {
    let mut table = top;
    for shift in [39, 30, 21] {
        let slot = entry(table, virt >> shift);
        // SAFETY: `table` is a page table of this address space, in RAM.
        unsafe {
            if *slot & PRESENT == 0 {
                // The upper levels allow everything that the half of the
                // address space allows. The last level decides.
                let ring3 = if virt < LOWER_HALF_END { RING3 } else { 0 };
                *slot = new()? | PRESENT | WRITE | ring3;
            }
            table = *slot & ADDRESS;
        }
    }
    Some(entry(table, virt >> 12))
}

/// Maps one page of 4 KB in the address space with the top table `top`.
/// Missing tables are made. `rights` are bits of the last level.
pub fn map(frames: &mut Frames, top: u64, virt: u64, phys: u64, rights: u64) {
    if let Some(slot) = last_entry(top, virt, &mut || Some(frames.take(1))) {
        // SAFETY: an entry of a page table of this address space.
        unsafe { *slot = phys | rights | PRESENT };
    }
}

/// Calls `each` for every page that is mapped from `from` up to `to` (not
/// included), with its last-level entry and its address. A table that is
/// missing is stepped over whole, so the work has an end that only the number
/// of tables sets, never the caller (7.3). `shift` is 39 for a top table.
pub fn each_page(table: u64, shift: u32, from: u64, to: u64, each: &mut dyn FnMut(&mut u64, u64)) {
    let mut virt = from;
    while virt < to {
        let next = ((virt >> shift) + 1) << shift;
        // SAFETY: `table` is a page table in RAM, and nobody else holds one of its entries now.
        let slot = unsafe { &mut *entry(table, virt >> shift) };
        if *slot & PRESENT != 0 {
            if shift == 12 {
                each(slot, virt);
            } else {
                each_page(*slot & ADDRESS, shift - 9, virt, to.min(next), each);
            }
        }
        virt = next;
    }
}

/// Maps the registers or the screen memory at `place`: readable, writable,
/// uncached. They get whole pages, from the address `at` on; `rights` are those
/// of ring 3, if it may use them. Gives where they are, and the next free address.
pub fn map_device(frames: &mut Frames, top: u64, at: u64, place: Range, rights: u64) -> (u64, u64) {
    let within = place.base % PAGE;
    let len = (within + place.len).next_multiple_of(PAGE);
    for offset in (0..len).step_by(PAGE as usize) {
        let phys = place.base - within + offset;
        let rights = rights | WRITE | NO_RUN | UNCACHED;
        map(frames, top, at + offset, phys, rights);
    }
    (at + within, at + len)
}

/// The registers of a chip or a device in the kernel half, mapped for good.
/// Each access is one volatile read or write of a plain number.
pub struct Registers {
    at: u64,
    len: u64,
}

impl Registers {
    pub fn map(frames: &mut Frames, place: Range) -> Registers {
        let at = frames.show_kernel(place);
        Registers { at, len: place.len }
    }

    fn at<T>(&self, offset: u64) -> *mut T {
        assert!(offset + size_of::<T>() as u64 <= self.len);
        (self.at + offset) as *mut T
    }

    pub fn read<T: Copy>(&self, offset: u64) -> T {
        // SAFETY: inside the registers (see `at`); the callers read plain numbers.
        unsafe { self.at::<T>(offset).read_volatile() }
    }

    pub fn write<T: Copy>(&self, offset: u64, value: T) {
        // SAFETY: as in `read`.
        unsafe { self.at::<T>(offset).write_volatile(value) }
    }
}

/// Whether the kernel half already shows some of the memory at `place`: RAM,
/// or registers of something else. `table` is one of its page tables, and
/// `shift` its level, 39 for the top one.
pub fn is_known(table: u64, shift: u32, place: Range) -> bool {
    let size = 1 << shift; // of what one entry of this table stands for
    (if shift == 39 { 256 } else { 0 }..512).any(|index| {
        // SAFETY: `table` is a page table in RAM.
        let found = unsafe { *entry(table, index) };
        if found & PRESENT == 0 {
            false
        } else if shift == 12 || found & BIG != 0 {
            let base = (found & ADDRESS) / size * size;
            pci::overlap(Range { base, len: size }, place)
        } else {
            is_known(found & ADDRESS, shift - 9, place)
        }
    })
}

/// The frame behind a page of ring 3, if the page is there with these rights
/// and is RAM. Addresses outside the lower half are never followed.
fn frame_of(top: u64, virt: u64, write: bool) -> Option<u64> {
    if virt >= LOWER_HALF_END {
        return None;
    }
    let mut table = top;
    for shift in [39, 30, 21, 12] {
        // SAFETY: `table` is a page table of this address space, in RAM.
        let found = unsafe { *entry(table, virt >> shift) };
        // The processor wants "present", "ring 3" and, for a write,
        // "writable" at every level. So does the kernel.
        let needed = PRESENT | RING3 | if write { WRITE } else { 0 };
        if found & needed != needed {
            return None;
        }
        table = found & ADDRESS;
        if shift == 12 && found & NOT_RAM != 0 {
            return None;
        }
    }
    Some(table)
}

/// Whose addresses a pointer is made of.
#[derive(Clone, Copy)]
pub enum Memory {
    /// A floor program, with its top page table.
    Program(u64),
    /// A world: addresses of its flat view (5.3).
    World(Pages),
}

/// A piece of the caller's memory that the kernel has checked: every page is
/// mapped for ring 3 (and writable, if asked) and is RAM.
///
/// The kernel never touches a ring-3 address directly. It looks the page up
/// and uses the direct map (7.3). So a wrong pointer can only give `BAD`.
pub struct Checked {
    of: Memory,
    start: u64,
    len: u64,
    write: bool,
}

/// Checks `len` bytes at `start` in the memory `of`. `None` = BAD.
/// The caller limits `len`, so this loop is never long.
pub fn check(of: Memory, start: u64, len: u64, write: bool) -> Option<Checked> {
    let end = start.checked_add(len)?;
    let mut page = start / PAGE * PAGE;
    while page < end {
        match of {
            Memory::Program(top) => frame_of(top, page, write)?,
            // All pages of a flat view are writable. To look is not to write:
            // the page is marked as written only when `pieces` comes to it.
            Memory::World(pages) => pages.for_reading(Pages::number(page)?)?,
        };
        page += PAGE;
    }
    Some(Checked {
        of,
        start,
        len,
        write,
    })
}

/// The broken build `bad_copy`: the range is believed as it came.
#[cfg(feature = "bad_copy")]
pub fn unchecked(of: Memory, start: u64, len: u64) -> Option<Checked> {
    Some(Checked {
        of,
        start,
        len,
        write: true,
    })
}

impl Checked {
    /// The pieces of the range, each inside one page, as they lie in the direct map.
    pub fn pieces(&self) -> impl Iterator<Item = (*mut u8, usize)> + '_ {
        let (mut next, end) = (self.start, self.start + self.len);
        core::iter::from_fn(move || {
            if next >= end {
                return None;
            }
            let len = (PAGE - next % PAGE).min(end - next);
            let frame = match self.of {
                Memory::Program(top) => frame_of(top, next, self.write),
                Memory::World(pages) => Pages::number(next).and_then(|page| {
                    if self.write {
                        pages.for_writing(page)
                    } else {
                        pages.for_reading(page)
                    }
                }),
            };
            let piece = match frame {
                Some(frame) => at(frame + next % PAGE),
                // Only the broken build gets here: it uses the address as it came.
                None if cfg!(feature = "bad_copy") => next as *mut u8,
                None => return None,
            };
            next += len;
            Some((piece, len as usize))
        })
    }

    /// Copies the range out of the program.
    pub fn read(&self, to: &mut [u8]) {
        let mut done = 0;
        for (piece, len) in self.pieces() {
            // SAFETY: `check` found this page mapped and in RAM; `to` is as long as the range.
            unsafe {
                to[done..done + len]
                    .as_mut_ptr()
                    .copy_from_nonoverlapping(piece, len)
            };
            done += len;
        }
    }

    /// Copies into the program. The range was checked for writing.
    pub fn write(&self, from: &[u8]) {
        let mut done = 0;
        for (piece, len) in self.pieces() {
            // SAFETY: as in `read`.
            unsafe { piece.copy_from_nonoverlapping(from[done..done + len].as_ptr(), len) };
            done += len;
        }
    }
}

/// Copies the kernel half of the address space `from` into the new top table `to`.
pub fn copy_kernel_half(from: u64, to: u64) {
    // SAFETY: both are top tables in RAM; entries 256 to 511 are the kernel half.
    unsafe { entry(to, 256).copy_from_nonoverlapping(entry(from, 256), 256) };
}

/// Removes the temporary 1:1 map that the boot program made (kernel step 1).
pub fn remove_low_half(top: u64) {
    // SAFETY: the kernel runs in the upper half and reaches memory through the direct map.
    unsafe {
        entry(top, 0).write_bytes(0, 256);
        crate::cpu::set_cr3(top);
    }
}
