//! Everything the kernel knows, and the one way back to ring 3.
//!
//! All objects are made at start and never created or destroyed later
//! (section 6). The kernel runs with interrupts off and never sleeps while
//! it holds something (7.3), so one plain structure is enough.

use crate::chips::{self, Chips};
use crate::cpu::{self, Global};
use crate::device::{CARD, DISK, Device, Function};
use crate::iommu::Iommu;
use crate::mem::{Frames, Memory};
use crate::program::{COUNT, NAMES, Program, State};
use crate::sched::{FIRST, FIRST_WORLD, Runner, Sched};
use crate::wire::{ENDS, Gate, Keys, Queue, Who, Wire};
use crate::world::{TIME_IS_UP, Why, World};
use crate::{println, trap};
use abi::{
    BROKE, BootInfo, DOOR, HISTORY, LOOK_BROKEN, LOOK_EMPTY, LOOK_RUNNING, MSG_MAX, NET, NO_LIMIT,
    PORT, PUTBACK, WIRES, WORLDS, WorldLook, WorldRegs, fresh, msg, room, want,
};
use checks::may_run;
use core::arch::asm;
use core::fmt;
use core::ptr::write_volatile;

pub struct Kernel {
    pub boot: Option<&'static BootInfo>,
    pub frames: Frames,
    pub chips: Chips,
    /// The fence for devices. Only the broken build `bad_nofence_ok` has none.
    pub iommu: Option<Iommu>,
    /// The disk and the network card, once they are open.
    pub devices: [Option<Device>; 2],
    /// What LOOK shows of the network card.
    // CONTRACT? Section 7 only gives the state 3, "fenced off". Reading: 2 =
    // net has the card, 0 = there is no net in this build. With 3 come the
    // vector 0x24, the reason of the IOMMU as `error`, and the page as `addr`.
    pub card: WorldLook,
    pub programs: [Program; COUNT],
    pub worlds: [World; WORLDS as usize],
    pub wires: [Wire; WIRES as usize],
    pub gate: Gate,
    pub keys: Keys,
    pub sched: Sched,
    /// Who has the processor, and since when.
    pub running: Option<Who>,
    pub since: u64,
    /// Whose floating-point registers are in the processor: those that belong
    /// to `regs(who)`. The saved ones are then old.
    floating: Option<Who>,
    /// The screen, for the red bar: where it is mapped, points per line, format.
    pub screen: (u64, u32, u32),
    /// Interrupts that nothing was set up to send.
    pub odd_interrupts: u32,
}

static KERNEL: Global<Kernel> = Global::new(Kernel {
    boot: None,
    frames: Frames::new(),
    chips: Chips::none(),
    iommu: None,
    devices: [None, None],
    card: WorldLook {
        state: LOOK_EMPTY,
        vector: 0,
        error: 0,
        addr: 0,
        rip: 0,
    },
    programs: [const { Program::none() }; COUNT],
    worlds: [const { World::none() }; WORLDS as usize],
    wires: [const {
        Wire {
            queue: [Queue::none(), Queue::none()],
        }
    }; WIRES as usize],
    gate: Gate::closed(),
    keys: Keys::new(),
    sched: Sched::new(),
    running: None,
    since: 0,
    floating: None,
    screen: (0, 0, 0),
    odd_interrupts: 0,
});

/// The kernel's state.
///
/// # Safety
/// Only one such reference may be in use at a time. Each way into the kernel
/// (start, interrupt, call) takes it once and hands it down.
pub unsafe fn kernel() -> &'static mut Kernel {
    // SAFETY: one processor, interrupts off; the caller keeps the rule above.
    unsafe { &mut *KERNEL.get() }
}

impl Kernel {
    pub fn boot(&self) -> &'static BootInfo {
        self.boot
            .expect("the kernel has its BootInfo from its first step on")
    }

    /// The saved registers of `who`: of a world the Linux program's, while
    /// an ENTER is not over, else the world kernel's.
    pub fn regs(&mut self, who: Who) -> &mut WorldRegs {
        match who {
            Who::Program(id) => &mut self.programs[id as usize].regs,
            Who::World(w) => {
                let world = &mut self.worlds[w as usize];
                match world.inside {
                    Some(_) => &mut world.thread,
                    None => &mut world.regs,
                }
            }
        }
    }

    /// ENTER of world `w` with the arguments of the call. False = BAD. The
    /// answer comes when the Linux program stops; it can have come already.
    pub fn enter(&mut self, w: usize, space: u64, frame: u64, until: u64, now: u64) -> bool {
        let Some(over) = self.worlds[w].enter(space, frame, until, now) else {
            return false;
        };
        // "The caller's own floating-point registers are lost" (section 7).
        if self.floating == Some(Who::World(w as u8)) {
            self.floating = None;
        }
        if let Some(why) = over {
            self.leave(w, why);
        }
        true
    }

    /// The ENTER of world `w`, if there is one, comes back. From then on the
    /// floating-point registers in the processor count as the world kernel's.
    pub fn leave(&mut self, w: usize, why: Why) {
        if self.floating == Some(Who::World(w as u8)) && self.worlds[w].inside.is_some() {
            cpu::fxsave(&mut self.worlds[w].thread.fx);
        }
        self.worlds[w].leave(why);
    }

    /// What the pointers of `who` in a kernel call mean.
    pub fn memory(&self, who: Who) -> Memory {
        match who {
            Who::Program(id) => Memory::Program(self.programs[id as usize].cr3),
            Who::World(w) => Memory::World(self.worlds[w as usize].pages),
        }
    }

    /// The events that are true for `who` now: the remembered ones, and for
    /// each of its wires whether a message waits and whether a longest
    /// message fits (`msg` and `room` show the present state).
    pub fn signals(&self, who: Who) -> u64 {
        let mut bits = match who {
            Who::Program(id) => self.programs[id as usize].events,
            Who::World(w) => self.worlds[w as usize].events,
        };
        for (wire, ends) in ENDS.iter().enumerate() {
            if let Some(mine) = ends.iter().position(|end| *end == who) {
                let queue = &self.wires[wire].queue;
                if queue[1 - mine].first().is_some() {
                    bits |= msg(wire as u32);
                }
                if queue[mine].fits(MSG_MAX) {
                    bits |= room(wire as u32);
                }
            }
        }
        bits
    }

    pub fn raise(&mut self, who: u8, events: u64) {
        self.programs[who as usize].events |= events;
    }

    /// RESET (section 7): wipes all memory of the program, loads its file
    /// again, empties its wires, raises `fresh` at the other ends, and
    /// starts it from the beginning. A Frozen program stays as it is, and
    /// the call still answers 0. A program that is not in the image is
    /// Frozen too.
    pub fn reset(&mut self, who: usize) {
        if self.programs[who].state == State::Frozen {
            return;
        }
        // The card stops before the wipe, so nothing that is on its way lands
        // in memory that is already empty. It also forgets its queues, or it
        // would go on with them in an empty pool.
        // CONTRACT? Section 7 only says "bus mastering off, and on again".
        let card = self.devices[CARD].as_ref();
        let card = card.filter(|_| who == NET as usize);
        if let Some(card) = card {
            card.function.bus_mastering(false);
            if !card.reset(&self.chips) {
                return self.shut_out(0, 0, format_args!("does not answer"));
            }
        }
        self.programs[who].load(who, self.boot(), card, true);
        if let Some(card) = card {
            card.function.bus_mastering(true);
        }
        for (wire, ends) in ENDS.iter().enumerate() {
            if let Some(mine) = ends.iter().position(|end| *end == Who::Program(who as u8)) {
                self.wires[wire].queue.iter_mut().for_each(Queue::clear);
                if let Who::Program(other) = ends[1 - mine] {
                    self.raise(other, fresh(wire as u32));
                }
            }
        }
        // Its old floating-point registers must not come back.
        if self.floating == Some(Who::Program(who as u8)) {
            self.floating = None;
        }
    }

    /// The IOMMU has refused something (7.1, vector 0x24).
    pub fn refused(&mut self) {
        // Whoever shows up here cannot reach memory from then on, so its
        // flood of faults ends with the first one. A device that does not
        // obey must not keep the kernel here. After so many rounds its faults
        // stay where they are, and while they do nothing rings again.
        for _ in 0..64 {
            let Some(fault) = self.iommu.as_ref().and_then(Iommu::take_fault) else {
                return;
            };
            let function = Function(fault.function);
            function.bus_mastering(false);
            let (page, reason) = (fault.page, fault.reason);
            let what = if fault.read { "read from" } else { "write to" };
            let why = format_args!(
                "wanted to {what} page {page:#x}, and the IOMMU refused it (reason {reason})"
            );
            let mut devices = self.devices.iter().flatten();
            match devices.position(|device| device.function == function) {
                Some(DISK) => stop_pc(format_args!("the disk {why}")),
                Some(_) => self.shut_out(reason, page, why),
                // CONTRACT? 7.1 names only the two. Bus mastering was off for all others.
                None => self.odd(format_args!("PCI function {:#06x} {why}", function.0)),
            }
        }
    }

    /// The network card has lost its way to memory, and net stands still
    /// until the next start (7.1). The door hears of it.
    // CONTRACT? Section 4 lists the kernel's lines on COM1. This one is new.
    fn shut_out(&mut self, reason: u8, page: u64, why: fmt::Arguments) {
        if self.card.state == LOOK_BROKEN {
            return; // the first reason counts
        }
        println!("SHUT OUT net: the network card {why}");
        (self.card.state, self.card.vector) = (LOOK_BROKEN, chips::IOMMU_FAULT as u32);
        (self.card.error, self.card.addr) = (reason as u64, page);
        self.programs[NET as usize].state = State::Frozen;
        self.raise(DOOR, BROKE);
    }

    /// Something came that nobody here has asked for. Say so, but not for ever.
    pub fn odd(&mut self, what: fmt::Arguments) {
        self.odd_interrupts += 1;
        if self.odd_interrupts <= 3 {
            println!("{what}");
        }
    }

    /// What an exception in ring 3 leads to (7.1): in screen, history or
    /// door the PC stops; any other program is restarted.
    pub fn program_fault(&mut self, who: usize, what: fmt::Arguments) {
        if who < FIRST {
            stop_pc(format_args!("{what} in {}", NAMES[who]));
        }
        println!("RESET {}: {what}", NAMES[who]);
        self.reset(who);
    }

    /// Asks 7.2 who runs now. Returns who, and the time when the timer must
    /// ring: the end of its turn or the next time a WAIT ends.
    fn choose(&mut self, now: u64) -> (Option<Who>, u64) {
        let mut timer = NO_LIMIT;
        let mut runners = [Runner {
            ready: false,
            used: 0,
        }; COUNT + WORLDS as usize];
        // The worlds first: what one of them lacks can be work for history.
        for w in 0..self.worlds.len() {
            let signals = self.signals(Who::World(w as u8));
            let gate = self.gate.open;
            let world = &mut self.worlds[w];
            let running = world.state == LOOK_RUNNING;
            // It could run, if it had a lease that never ends.
            let could = may_run(gate, running, now, NO_LIMIT);
            if world.waiting {
                // PUTBACK is always chosen (section 7).
                if signals & (world.mask | PUTBACK) != 0 || now >= world.until {
                    world.waiting = false;
                } else if could {
                    timer = timer.min(world.until);
                }
            }
            let may = may_run(gate, running, now, world.lease);
            runners[FIRST_WORLD + w].ready = may && !world.waiting;
            // If only the lease is missing, history is told.
            // Once for each lease (7.2). Told again and again, a history that saves for long
            // would come back from every WAIT at once.
            if could && !may && !world.waiting && !world.asked {
                world.asked = true;
                self.raise(HISTORY, want(w as u32));
            }
        }
        for (who, runner) in runners.iter_mut().enumerate().take(COUNT) {
            let signals = self.signals(Who::Program(who as u8));
            let program = &mut self.programs[who];
            if program.state == State::Waiting {
                if signals & program.mask != 0 || now >= program.until {
                    // Its WAIT runs again and returns at once.
                    program.state = State::Ready;
                } else if who < FIRST || self.gate.open {
                    // A program behind the closed gate needs no wake-up.
                    timer = timer.min(program.until);
                }
            }
            (runner.ready, runner.used) = (program.state == State::Ready, program.used);
        }
        let Some((who, turn_end)) = self.sched.pick(now, self.gate.open, &runners) else {
            return (None, timer);
        };
        timer = timer.min(turn_end);
        if who < FIRST_WORLD {
            return (Some(Who::Program(who as u8)), timer);
        }
        // A world stops when its lease is over, and its ENTER when that is
        // over. An ENTER whose time ran out while others had the processor
        // ends here, and not earlier: nothing changes in a world that may not run.
        let w = who - FIRST_WORLD;
        match self.worlds[w].inside.as_ref().map(|inside| inside.until) {
            Some(until) if until > now => timer = timer.min(until),
            _ => self.leave(w, TIME_IS_UP),
        }
        if self.worlds[w].lease > now {
            timer = timer.min(self.worlds[w].lease);
        }
        (Some(Who::World(w as u8)), timer)
    }

    /// Gives the processor to `who`: address space, ports, segments and
    /// floating-point registers become its own. The other registers follow
    /// in `enter_ring3`.
    fn switch_to(&mut self, who: Who, now: u64) {
        let top = match who {
            Who::Program(id) => self.programs[id as usize].cr3,
            Who::World(w) => {
                let world = &mut self.worlds[w as usize];
                world.ran = true;
                match &world.inside {
                    Some(inside) => inside.top,
                    None => world.flat,
                }
            }
        };
        if cpu::cr3() != top {
            // SAFETY: the top table of a program, of a flat view or of a space, each with the kernel half in it.
            unsafe { cpu::set_cr3(top) };
        }
        cpu::allow_ports(who == Who::Program(PORT));
        // Floating-point state is swapped at every change between programs and worlds (7.3).
        if self.floating != Some(who) {
            if let Some(last) = self.floating {
                cpu::fxsave(&mut self.regs(last).fx);
            }
            cpu::fxrstor(&self.regs(who).fx);
            self.floating = Some(who);
        }
        let regs = self.regs(who);
        cpu::set_segments(regs.fs_base, regs.gs_base);
        (self.running, self.since) = (Some(who), now);
    }

    /// An exception in a world kernel (7.1): the world is Broken, and the door hears of it.
    pub fn world_fault(&mut self, w: u8, vector: u64, error: u64, addr: u64) {
        self.worlds[w as usize].break_down(vector, error, addr);
        self.raise(DOOR, BROKE);
    }
}

/// The one way back to ring 3 (7.3). It asks 7.2 first, every time. If
/// nobody may run, the processor sleeps here with the timer set to the next
/// wanted time, or off.
pub extern "C" fn run() -> ! {
    loop {
        // SAFETY: every way into the kernel ends here and has let go of the state.
        let k = unsafe { kernel() };
        let now = k.chips.now();
        let (who, timer) = k.choose(now);
        k.chips.timer(now, timer);
        let Some(who) = who else {
            k.running = None;
            // SAFETY: the interrupt that ends the sleep returns to the next
            // instruction, which switches interrupts off again. `sti` works
            // one instruction late, so no interrupt can slip in before `hlt`.
            unsafe { asm!("sti", "hlt", "cli", options(nomem, nostack)) };
            continue;
        };
        // Ring 3 can only be left at an address of the lower half. This
        // check costs nothing and keeps `iretq` from ever faulting in ring 0.
        if k.regs(who).rip >= crate::mem::LOWER_HALF_END {
            match who {
                Who::Program(id) => k.program_fault(
                    id as usize,
                    format_args!("exception 13 (impossible address)"),
                ),
                Who::World(w) => k.world_fault(w, 13, 0, 0),
            }
            continue;
        }
        k.switch_to(who, now);
        // SAFETY: the registers are those of a program or a world; `iretq` loads them for ring 3.
        unsafe { trap::enter_ring3(k.regs(who)) }
    }
}

/// "The PC stops" (7.1): gate closed, a red bar over the strip, the reason
/// on COM1, processor halted.
pub fn stop_pc(why: fmt::Arguments) -> ! {
    // SAFETY: nothing runs after this, so no other use of the state can follow.
    let k = unsafe { &mut *KERNEL.get() };
    k.gate.open = false;
    let (at, per_line, format) = k.screen;
    if at != 0 {
        let red: u32 = if format == abi::FB_RGB {
            0x0000_00FF
        } else {
            0x00FF_0000
        };
        // The strip is the top two rows of characters: 32 lines of points.
        for point in 0..32 * per_line as u64 {
            // SAFETY: the screen memory was mapped at start and is at least this long.
            unsafe { write_volatile((at + point * 4) as *mut u32, red) };
        }
    }
    println!("THE PC STOPS: {why}");
    cpu::halt()
}

#[macro_export]
macro_rules! stop {
    ($($text:tt)*) => { $crate::kernel::stop_pc(format_args!($($text)*)) };
}
