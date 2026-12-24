//! Memory: free frames, page tables, and the only way the kernel reads or
//! writes the memory of a program (sections 5, 6 and 7.3).

use crate::stop;
use abi::layout::{DIRECT_MAP, KERNEL_IO};
use abi::{PAGE, Range};

// Bits of a page-table entry.
pub const PRESENT: u64 = 1;
pub const WRITE: u64 = 1 << 1;
pub const RING3: u64 = 1 << 2;
/// With the cache kinds the kernel sets at start, these two bits together mean "uncached".
pub const UNCACHED: u64 = 1 << 3 | 1 << 4;
/// A bit the processor ignores. The kernel marks pages that are not RAM with
/// it (the framebuffer, device registers): they are not in the direct map,
/// so the kernel must never follow a program's pointer into them.
pub const NOT_RAM: u64 = 1 << 9;
pub const NO_RUN: u64 = 1 << 63;
const ADDRESS: u64 = 0x000F_FFFF_FFFF_F000;

/// The first address above the lower half, where everything of ring 3 lives.
pub const LOWER_HALF_END: u64 = 1 << 47;

/// Where the kernel can reach the RAM at `phys`: in the direct map (5.1).
pub fn at(phys: u64) -> *mut u8 {
    (DIRECT_MAP + phys) as *mut u8
}

/// The free memory. Everything is made at start and nothing is ever given
/// back, so this is all the "allocator" the kernel has (section 6).
pub struct Frames {
    free: [Range; 64],
}

impl Frames {
    pub const fn new() -> Frames {
        Frames {
            free: [Range { base: 0, len: 0 }; 64],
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
}

/// Entry `index` of the page table at `table`.
fn entry(table: u64, index: u64) -> *mut u64 {
    at(table).cast::<u64>().wrapping_add((index & 511) as usize)
}

/// Maps one page of 4 KB in the address space with the top table `top`.
/// Missing tables are made. `rights` are bits of the last level.
pub fn map(frames: &mut Frames, top: u64, virt: u64, phys: u64, rights: u64) {
    let mut table = top;
    for shift in [39, 30, 21] {
        let slot = entry(table, virt >> shift);
        // SAFETY: `table` is a page table of this address space, in RAM.
        unsafe {
            if *slot & PRESENT == 0 {
                // The upper levels allow everything that the half of the
                // address space allows. The last level decides.
                let ring3 = if virt < LOWER_HALF_END { RING3 } else { 0 };
                *slot = frames.take(1) | PRESENT | WRITE | ring3;
            }
            table = *slot & ADDRESS;
        }
    }
    // SAFETY: as above.
    unsafe { *entry(table, virt >> 12) = phys | rights | PRESENT };
}

/// Maps `len` bytes of registers or screen memory at `phys` into the kernel
/// half at `KERNEL_IO` and returns where: readable, writable, uncached (5.1).
pub fn map_device(frames: &mut Frames, top: u64, next: &mut u64, phys: u64, len: u64) -> u64 {
    let (first, within) = (phys / PAGE * PAGE, phys % PAGE);
    let virt = KERNEL_IO + *next;
    for offset in (0..within + len).step_by(PAGE as usize) {
        map(
            frames,
            top,
            virt + offset,
            first + offset,
            WRITE | NO_RUN | UNCACHED,
        );
    }
    *next += (within + len).next_multiple_of(PAGE);
    virt + within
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

/// A piece of a program's memory that the kernel has checked: every page is
/// mapped for ring 3 (and writable, if asked) and is RAM.
///
/// The kernel never touches a ring-3 address directly. It looks the page up
/// and uses the direct map (7.3). So a wrong pointer can only give `BAD`.
pub struct Checked {
    top: u64,
    start: u64,
    len: u64,
    write: bool,
}

/// Checks `len` bytes at `start` in the address space `top`. `None` = BAD.
/// The caller limits `len`, so this loop is never long.
pub fn check(top: u64, start: u64, len: u64, write: bool) -> Option<Checked> {
    let end = start.checked_add(len)?;
    let mut page = start / PAGE * PAGE;
    while page < end {
        frame_of(top, page, write)?;
        page += PAGE;
    }
    Some(Checked {
        top,
        start,
        len,
        write,
    })
}

/// The broken build `bad_copy`: the range is believed as it came.
#[cfg(feature = "bad_copy")]
pub fn unchecked(top: u64, start: u64, len: u64) -> Option<Checked> {
    Some(Checked {
        top,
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
            let piece = match frame_of(self.top, next, self.write) {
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
