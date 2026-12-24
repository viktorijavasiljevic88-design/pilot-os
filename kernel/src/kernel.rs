//! Everything the kernel knows, and the one way back to ring 3.
//!
//! All objects are made at start and never created or destroyed later
//! (section 6). The kernel runs with interrupts off and never sleeps while
//! it holds something (7.3), so one plain structure is enough.

use crate::chips::Chips;
use crate::cpu::{self, Global};
use crate::mem::Frames;
use crate::program::{COUNT, NAMES, Program, State};
use crate::sched::{FIRST, Runner, Sched};
use crate::wire::{ENDS, Gate, Keys, Queue, Who, Wire};
use crate::{println, trap};
use abi::{BootInfo, MSG_MAX, NO_LIMIT, PORT, WIRES, fresh, msg, room};
use core::arch::asm;
use core::fmt;
use core::ptr::write_volatile;

pub struct Kernel {
    pub boot: Option<&'static BootInfo>,
    pub frames: Frames,
    /// The kernel's own top page table. Every address space copies its upper half.
    pub top: u64,
    /// How much of the room for device registers (5.1) is used.
    pub io_next: u64,
    pub chips: Chips,
    pub programs: [Program; COUNT],
    pub wires: [Wire; WIRES as usize],
    pub gate: Gate,
    pub keys: Keys,
    pub sched: Sched,
    /// The program that has the processor, and since when.
    pub running: Option<usize>,
    pub since: u64,
    /// The program whose floating-point registers are in the processor.
    floating: Option<usize>,
    /// The screen, for the red bar: where it is mapped, points per line, format.
    pub screen: (u64, u32, u32),
    /// Interrupts that nothing was set up to send.
    pub odd_interrupts: u32,
}

static KERNEL: Global<Kernel> = Global::new(Kernel {
    boot: None,
    frames: Frames::new(),
    top: 0,
    io_next: 0,
    chips: Chips::none(),
    programs: [const { Program::none() }; COUNT],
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

    /// The events that are true for a program now: the remembered ones, and
    /// for each of its wires whether a message waits and whether a longest
    /// message fits (`msg` and `room` show the present state).
    pub fn signals(&self, who: usize) -> u64 {
        let mut bits = self.programs[who].events;
        for (wire, ends) in ENDS.iter().enumerate() {
            if let Some(mine) = ends.iter().position(|end| *end == Who::Program(who as u8)) {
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
        self.programs[who].load(who, self.boot(), true);
        for (wire, ends) in ENDS.iter().enumerate() {
            if let Some(mine) = ends.iter().position(|end| *end == Who::Program(who as u8)) {
                self.wires[wire].queue.iter_mut().for_each(Queue::clear);
                if let Who::Program(other) = ends[1 - mine] {
                    self.raise(other, fresh(wire as u32));
                }
            }
        }
        // Its old floating-point registers must not come back.
        if self.floating == Some(who) {
            self.floating = None;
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

    /// Asks 7.2 who runs now. Returns the program and the time when the
    /// timer must ring: the end of its turn or the next time a WAIT ends.
    fn choose(&mut self, now: u64) -> (Option<usize>, u64) {
        let mut timer = NO_LIMIT;
        for who in 0..COUNT {
            let program = &self.programs[who];
            if program.state != State::Waiting {
                continue;
            }
            if self.signals(who) & program.mask != 0 || now >= program.until {
                // Its WAIT runs again and returns at once.
                self.programs[who].state = State::Ready;
            } else if who < FIRST || self.gate.open {
                // A program behind the closed gate needs no wake-up.
                timer = timer.min(program.until);
            }
        }
        let runners = self.programs.each_ref().map(|p| Runner {
            ready: p.state == State::Ready,
            used: p.used,
        });
        match self.sched.pick(now, self.gate.open, &runners) {
            Some((who, until)) => (Some(who), timer.min(until)),
            None => (None, timer),
        }
    }

    /// Gives the processor to program `who`: address space, ports and
    /// floating-point registers become its own.
    fn switch_to(&mut self, who: usize, now: u64) {
        let program = &self.programs[who];
        if cpu::cr3() != program.cr3 {
            // SAFETY: the top table of a program, made at start with the kernel half in it.
            unsafe { cpu::set_cr3(program.cr3) };
        }
        cpu::allow_ports(who == PORT as usize);
        // Floating-point state is swapped at every change between programs (7.3).
        if self.floating != Some(who) {
            if let Some(last) = self.floating {
                cpu::fxsave(&mut self.programs[last].regs.fx);
            }
            cpu::fxrstor(&self.programs[who].regs.fx);
            self.floating = Some(who);
        }
        (self.running, self.since) = (Some(who), now);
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
        // A program can only be left at an address of the lower half. This
        // check costs nothing and keeps `iretq` from ever faulting in ring 0.
        if k.programs[who].regs.rip >= crate::mem::LOWER_HALF_END {
            k.program_fault(who, format_args!("exception 13 (impossible address)"));
            continue;
        }
        k.switch_to(who, now);
        // SAFETY: the registers are those of a program; `iretq` loads them for ring 3.
        unsafe { trap::enter_ring3(&k.programs[who].regs) }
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
