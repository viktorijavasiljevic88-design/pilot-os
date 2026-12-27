//! Floor programs (sections 3, 5.2 and 6): their memory, their start, and
//! what RESET does to them.

use crate::device::Device;
use crate::elf::Elf;
use crate::mem::{self, Frames, NO_RUN, NOT_RAM, RING3, UNCACHED, WRITE};
use crate::stop;
use crate::world::World;
use abi::layout::{DEVICE, FLOOR_BASE, FRAMEBUFFER, HEAP, POOL, STACK_TOP, START_INFO, WORLD_VIEW};
use abi::{
    ABI, BootInfo, FCW_START, HISTORY, MXCSR_START, PAGE, Range, SCREEN, SENDER, START_MAGIC,
    StartInfo, WORLDS, WorldRegs,
};

pub const COUNT: usize = abi::PROGRAMS as usize;

/// The name of each program, as SAY prints it and as it stands in its `MEM`
/// line (sections 4 and 7).
pub const NAMES: [&str; COUNT] = abi::SAY_NAMES;

/// Which file of `BootInfo.programs` each program is made from. The four senders share one.
const FILE_OF: [usize; COUNT] = [0, 1, 2, 3, 3, 3, 3, 4, 5];

/// Heap in MB and stack in KB of each program (the table in section 3).
const SIZES: [(u64, u64); COUNT] = [
    (4, 64),
    (64, 256),
    (32, 256),
    (8, 256),
    (8, 256),
    (8, 256),
    (8, 256),
    (16, 256),
    (8, 256),
];

// Places in `WorldRegs.gpr`.
pub const RAX: usize = 0;
pub const RDX: usize = 3;
pub const RSI: usize = 4;
pub const RDI: usize = 5;
pub const RSP: usize = 7;

#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Ready,
    Waiting,
    /// Not in this build, or shut out until the next start.
    Frozen,
}

pub struct Program {
    pub state: State,
    /// Its registers while it does not run, floating-point registers included.
    pub regs: WorldRegs,
    /// Its top page table.
    pub cr3: u64,
    /// What its WAIT asked for, while it waits.
    pub mask: u64,
    pub until: u64,
    /// Events that are remembered until a WAIT returns them once.
    pub events: u64,
    /// Processor time since its last WAIT (7.2, rule 1).
    pub used: u64,
    /// All its memory but the device pool, in one piece: file, heap, stack
    /// and the `StartInfo` page, in this order. This is what RESET wipes and
    /// loads again; and the pool with it.
    // Section 6 lists `file`, `entry`, `writable: [Range; 4]` and `ports`,
    // and lets a kernel keep the same facts in another form. Here RESET
    // wipes the whole piece and reads the file again from `BootInfo`, and
    // the ports follow from the program's number.
    pub memory: Range,
}

impl Program {
    pub const fn none() -> Program {
        Program {
            state: State::Frozen,
            regs: WorldRegs {
                gpr: [0; 16],
                rip: 0,
                rflags: 0,
                fs_base: 0,
                gs_base: 0,
                fx: [0; 512],
            },
            cr3: 0,
            mask: 0,
            until: 0,
            events: 0,
            used: 0,
            memory: Range { base: 0, len: 0 },
        }
    }

    /// The file of program `id`, checked. `None` if this build has none.
    fn file(id: usize, boot: &BootInfo) -> Option<(Elf<'static>, u64)> {
        let file = boot.programs[FILE_OF[id]];
        if file.len == 0 {
            return None;
        }
        // SAFETY: the boot program put the file there; it lies in RAM that nothing else uses.
        let bytes = unsafe { core::slice::from_raw_parts(mem::at(file.base), file.len as usize) };
        let found = Elf::open(bytes).and_then(|elf| Some((elf.span()?, elf)));
        match found {
            Some(((FLOOR_BASE, end), elf)) if end <= HEAP => Some((elf, end - FLOOR_BASE)),
            _ => stop!("the file of the program {} is damaged", NAMES[id]),
        }
    }

    /// Makes the address space of program `id` as in section 5.2 and loads
    /// it. `device` is the one that it drives. Returns false if this build
    /// has no file for it.
    pub fn build(
        &mut self,
        id: usize,
        boot: &BootInfo,
        mut device: Option<&mut Device>,
        frames: &mut Frames,
    ) -> bool {
        let Some((elf, file_len)) = Program::file(id, boot) else {
            return false;
        };
        let (heap, stack) = (SIZES[id].0 << 20, SIZES[id].1 << 10);
        let len = file_len + heap + stack + PAGE;
        self.memory = Range {
            base: frames.take(len / PAGE),
            len,
        };
        self.cr3 = frames.take(1);
        mem::copy_kernel_half(frames.top, self.cr3);

        let mut map = |virt: u64, phys: u64, len: u64, rights: u64| {
            for offset in (0..len).step_by(PAGE as usize) {
                mem::map(
                    frames,
                    self.cr3,
                    virt + offset,
                    phys + offset,
                    RING3 | rights,
                );
            }
        };
        // No page is writable and runnable at once: a part that may be
        // written is never runnable, whatever its file says.
        for part in elf.parts() {
            let rights = if part.write {
                WRITE | NO_RUN
            } else if part.run {
                0
            } else {
                NO_RUN
            };
            map(
                part.addr,
                self.memory.base + (part.addr - FLOOR_BASE),
                part.len,
                rights,
            );
        }
        let heap_at = self.memory.base + file_len;
        map(HEAP, heap_at, heap, WRITE | NO_RUN);
        // The page below the stack stays empty: a stack that grows too far stops with a fault.
        map(STACK_TOP - stack, heap_at + heap, stack, WRITE | NO_RUN);
        map(START_INFO, heap_at + heap + stack, PAGE, NO_RUN);
        if id == SCREEN as usize {
            let screen_len = boot.fb_stride as u64 * boot.fb_height as u64 * 4;
            map(
                FRAMEBUFFER,
                boot.fb,
                screen_len,
                WRITE | NO_RUN | UNCACHED | NOT_RAM,
            );
        }
        if let Some(device) = &mut device {
            map(POOL, device.pool.base, device.pool.len, WRITE | NO_RUN);
            // Only whole pages can be shown. The page with the MSI-X table is
            // never one of them, see `pci::virtio`.
            let mut next = DEVICE;
            for (place, at) in device.parts.into_iter().zip(&mut device.seen_at) {
                let rights = RING3 | NOT_RAM;
                (*at, next) = mem::map_device(frames, self.cr3, next, place, rights);
            }
        }
        self.load(id, boot, device.as_deref(), false);
        true
    }

    /// Lets this program see all memory of a world, as only history does (5.2).
    pub fn show_world(&self, number: usize, world: &World, frames: &mut Frames) {
        if self.state == State::Frozen {
            return; // not in this build
        }
        for page in 0..world.pages.count() as u64 {
            if let Some(at) = world.pages.for_reading(page) {
                let virt = WORLD_VIEW[number] + page * PAGE;
                mem::map(frames, self.cr3, virt, at, RING3 | WRITE | NO_RUN);
            }
        }
    }

    /// Puts the program at its beginning: file, `StartInfo` and registers.
    /// With `wipe`, all its memory is emptied first (RESET). The device must
    /// not use its pool then.
    // CONTRACT? "RESET wipes all writable memory of the program." The pool is
    // that too (5.2). So a new start finds it as empty as the first one did,
    // and nothing that a program left there reaches the one after it.
    pub fn load(&mut self, id: usize, boot: &BootInfo, device: Option<&Device>, wipe: bool) {
        let Some((elf, _)) = Program::file(id, boot) else {
            return;
        };
        // SAFETY: this memory belongs to this program alone, and the program does not run now.
        let memory = unsafe {
            core::slice::from_raw_parts_mut(mem::at(self.memory.base), self.memory.len as usize)
        };
        if wipe {
            memory.fill(0);
            if let Some(Device { pool, .. }) = device {
                // SAFETY: the pool belongs to this program and its device, and neither of them uses it now.
                unsafe { mem::at(pool.base).write_bytes(0, pool.len as usize) };
            }
        }
        for part in elf.parts() {
            let bytes = elf.bytes(&part);
            memory[(part.addr - FLOOR_BASE) as usize..][..bytes.len()].copy_from_slice(bytes);
        }
        let is_screen = id == SCREEN as usize;
        let has_key = is_screen || (SENDER as usize..SENDER as usize + 4).contains(&id);
        let mut world_base = [0; WORLDS as usize];
        if id == HISTORY as usize {
            for (number, base) in world_base.iter_mut().enumerate() {
                if boot.world_pages[number] > 0 {
                    *base = WORLD_VIEW[number];
                }
            }
        }
        let [dev_common, dev_notify, dev_isr, dev_cfg] = device.map_or([0; 4], |d| d.seen_at);
        let info = StartInfo {
            magic: START_MAGIC,
            abi: ABI,
            me: id as u32,
            heap: HEAP,
            heap_len: SIZES[id].0 << 20,
            dma: if device.is_some() { POOL } else { 0 },
            dma_len: device.map_or(0, |device| device.pool.len),
            fb: if is_screen { FRAMEBUFFER } else { 0 },
            fb_width: if is_screen { boot.fb_width } else { 0 },
            fb_height: if is_screen { boot.fb_height } else { 0 },
            fb_stride: if is_screen { boot.fb_stride } else { 0 },
            fb_format: if is_screen { boot.fb_format } else { 0 },
            dev_common,
            dev_notify,
            dev_isr,
            dev_cfg,
            dev_notify_mul: device.map_or(0, |device| device.notify_mul),
            zero: 0,
            world_base,
            world_pages: boot.world_pages,
            starts: boot.starts,
            floor_sum: boot.floor_sum,
            key: if has_key { boot.key } else { [0; 32] },
        };
        let last_page = memory.len() - PAGE as usize;
        // SAFETY: the last page of the program's memory is its StartInfo page; a page start fits any alignment.
        unsafe {
            memory[last_page..]
                .as_mut_ptr()
                .cast::<StartInfo>()
                .write(info)
        };

        // What `rt` expects: rip at the entry, rsp at the top of the stack,
        // interrupts on, nothing else. Floating point starts as on Linux.
        self.regs = Program::none().regs;
        self.regs.rip = elf.entry;
        self.regs.rflags = 0x202;
        self.regs.gpr[RSP] = STACK_TOP;
        self.regs.fx[..2].copy_from_slice(&FCW_START.to_le_bytes());
        self.regs.fx[24..28].copy_from_slice(&MXCSR_START.to_le_bytes());
        (self.state, self.mask, self.until, self.events, self.used) = (State::Ready, 0, 0, 0, 0);
    }
}
