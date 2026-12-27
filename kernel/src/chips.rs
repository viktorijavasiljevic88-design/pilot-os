//! The chips around the processor (section 4, kernel step 3): the old
//! interrupt controller, the local APIC and its timer, the clock, and the
//! I/O APIC with the keyboard.

use crate::cpu::{self, inb, outb};
use crate::mem::{ADDRESS, Frames};
use crate::{stop, time};
use abi::{BootInfo, NO_LIMIT, PAGE, Range};
use core::ptr::{read_volatile, write_volatile};

// Interrupt vectors (7.1).
pub const TIMER: u64 = 0x20;
pub const KEYBOARD: u64 = 0x21;
/// The serial ports of the agents of world 0 (COM3) and world 1 (COM4).
pub const AGENT0: u64 = 0x22;
pub const AGENT1: u64 = 0x23;
pub const IOMMU_FAULT: u64 = 0x24;
pub const DISK: u64 = 0x30;
pub const CARD: u64 = 0x31;
pub const SPURIOUS: u64 = 0xFF;

// Registers of the local APIC.
const ID: u64 = 0x20;
const TASK_PRIORITY: u64 = 0x80;
const END_OF_INTERRUPT: u64 = 0xB0;
const SPURIOUS_VECTOR: u64 = 0xF0;
const TIMER_SETUP: u64 = 0x320;
const LINE_0: u64 = 0x350;
const LINE_1: u64 = 0x360;
const ERROR: u64 = 0x370;
const TIMER_COUNT: u64 = 0x380;
const TIMER_NOW: u64 = 0x390;
const TIMER_DIVIDE: u64 = 0x3E0;
const MASKED: u32 = 1 << 16;

const TEN_MS: u64 = 10_000_000;

pub struct Chips {
    /// Where the registers of the local APIC are mapped.
    apic: u64,
    /// The processor's counter when the clock started, and how many
    /// nanoseconds one count is, times 2^32.
    counter_start: u64,
    ns_per_count: u64,
    /// Steps of the local timer in 10 ms.
    timer_per_10ms: u64,
    /// When the timer rings, at the latest. 0 = it has rung.
    pub rings: u64,
    /// Add this to the time since start to get the time since 1970.
    pub add_for_1970: u64,
}

impl Chips {
    pub const fn none() -> Chips {
        Chips {
            apic: 0,
            counter_start: 0,
            ns_per_count: 0,
            timer_per_10ms: 0,
            rings: 0,
            add_for_1970: 0,
        }
    }

    fn apic(&self, register: u64) -> *mut u32 {
        (self.apic + register) as *mut u32
    }

    /// Nanoseconds since the clock started.
    pub fn now(&self) -> u64 {
        let counts = cpu::tsc() - self.counter_start;
        ((counts as u128 * self.ns_per_count as u128) >> 32) as u64
    }

    /// Waits until `done` says yes, but at most `most` nanoseconds. False =
    /// the time is over. This is how the kernel waits for a device.
    pub fn within(&self, most: u64, done: impl Fn() -> bool) -> bool {
        let end = self.now() + most;
        while !done() {
            if self.now() > end {
                return done();
            }
        }
        true
    }

    /// The number of this processor's local APIC.
    fn processor(&self) -> u32 {
        // SAFETY: a register of the local APIC, mapped at start.
        unsafe { read_volatile(self.apic(ID)) >> 24 }
    }

    /// Where a device writes the number of a vector to ring it at this
    /// processor (MSI, MSI-X and the IOMMU).
    pub fn message_address(&self) -> u32 {
        0xFEE0_0000 | self.processor() << 12
    }

    /// Makes sure that the one-shot timer rings at the time `at` or before it.
    /// "No limit" switches it off if it has rung: an idle PC then gets no
    /// interrupt at all. A write to the timer stops a virtual PC for a moment,
    /// so a timer that rings early enough stays as it is (7.2, rule 5).
    pub fn timer(&mut self, now: u64, at: u64) {
        // The broken build `bad_tick` lets it ring every 100 microseconds.
        let at = if cfg!(feature = "bad_tick") {
            at.min(now + 100_000)
        } else {
            at
        };
        if now < self.rings && self.rings <= at {
            return;
        }
        self.rings = at;
        let steps = match at {
            NO_LIMIT => 0,
            // At least one step, so that a time in the past rings at once.
            // The counter has 32 bits; a far time just rings early and is set again.
            _ => (at.saturating_sub(now).min(60_000_000_000) * self.timer_per_10ms / TEN_MS)
                .clamp(1, u32::MAX as u64),
        };
        // SAFETY: a register of the local APIC, mapped at start. 0 stops the timer.
        unsafe { write_volatile(self.apic(TIMER_COUNT), steps as u32) };
    }

    pub fn end_of_interrupt(&self) {
        // SAFETY: as above.
        unsafe { write_volatile(self.apic(END_OF_INTERRUPT), 0) };
    }

    /// Kernel step 3, and the keyboard part of step 6.
    pub fn start(&mut self, boot: &BootInfo, frames: &mut Frames) {
        // The old interrupt controller: move it to vectors 0x20 to 0x2F, then mask it fully.
        for (port, value) in [
            (0x20, 0x11),
            (0xA0, 0x11),
            (0x21, 0x20),
            (0xA1, 0x28),
            (0x21, 4),
            (0xA1, 2),
            (0x21, 1),
            (0xA1, 1),
        ] {
            outb(port, value);
        }
        outb(0x21, 0xFF);
        outb(0xA1, 0xFF);

        // Local APIC on, task priority 0x10.
        let base = cpu::rdmsr(cpu::APIC_BASE);
        // SAFETY: bit 11 switches the local APIC on; every 64-bit processor has one.
        unsafe { cpu::wrmsr(cpu::APIC_BASE, base | 1 << 11) };
        let mut map = |base| frames.show_kernel(Range { base, len: PAGE });
        self.apic = map(base & ADDRESS);
        let io_apic = map(boot.ioapic);
        // SAFETY: registers of the local APIC, just mapped.
        unsafe {
            write_volatile(self.apic(SPURIOUS_VECTOR), 0x100 | SPURIOUS as u32);
            write_volatile(self.apic(TASK_PRIORITY), 0x10);
            // The two interrupt lines of old PCs: the masked old controller, and NMI.
            write_volatile(self.apic(LINE_0), MASKED);
            write_volatile(self.apic(LINE_1), 0x400);
            write_volatile(self.apic(ERROR), MASKED);
            write_volatile(self.apic(TIMER_DIVIDE), 3); // count every 16th step
            write_volatile(self.apic(TIMER_SETUP), TIMER as u32); // one shot
        }

        self.measure();
        let since_1970 = time::seconds_since_1970(read_pc_clock()) * 1_000_000_000;
        self.add_for_1970 = since_1970.saturating_sub(self.now());

        start_keyboard();
        // SAFETY: the address of the I/O APIC comes from the PC's own table (boot program).
        unsafe { start_io_apic(io_apic, self.processor(), boot) };
    }

    /// Measures the processor's counter and the local timer against timer 2
    /// of the PC, which runs at a known speed, for 10 ms.
    fn measure(&mut self) {
        const TEN_MS_OF_TIMER_2: u16 = 11_932; // it counts 1,193,182 times a second
        // Timer 2 on, loudspeaker off; then: count down once from this number.
        outb(0x61, inb(0x61) & 0xFC | 1);
        outb(0x43, 0xB0);
        outb(0x42, TEN_MS_OF_TIMER_2 as u8);
        outb(0x42, (TEN_MS_OF_TIMER_2 >> 8) as u8);
        // SAFETY: registers of the local APIC.
        unsafe { write_volatile(self.apic(TIMER_COUNT), u32::MAX) };
        let start = cpu::tsc();
        let mut tries = 0u64;
        // Bit 5 of port 0x61 goes up when timer 2 has counted down.
        while inb(0x61) & 0x20 == 0 {
            tries += 1;
            if tries > 500_000_000 {
                stop!("timer 2 of this PC does not count, so the clock cannot be measured");
            }
        }
        let counts = cpu::tsc() - start;
        // SAFETY: as above.
        let steps = u32::MAX - unsafe { read_volatile(self.apic(TIMER_NOW)) };
        // SAFETY: as above. 0 stops the timer until the first real use.
        unsafe { write_volatile(self.apic(TIMER_COUNT), 0) };
        if counts == 0 || steps == 0 {
            stop!("the clocks of this PC stand still");
        }
        self.counter_start = start;
        self.ns_per_count = (TEN_MS << 32) / counts;
        self.timer_per_10ms = steps as u64;
    }
}

/// The seven bytes of the PC clock that `time::seconds_since_1970` wants.
fn read_pc_clock() -> [u8; 7] {
    let read = |register: u8| {
        outb(0x70, register);
        inb(0x71)
    };
    let mut last = [0xFF; 7];
    // Read until two readings agree: the clock may tick in the middle of one.
    for _ in 0..100 {
        let mut tries = 0;
        while read(0x0A) & 0x80 != 0 && tries < 100_000 {
            tries += 1; // it is changing its numbers right now
        }
        let now = [0, 2, 4, 7, 8, 9, 0x0B].map(read);
        if now == last {
            break;
        }
        last = now;
    }
    last
}

/// Waits until the keyboard controller has taken the last byte (`bit` 2) or
/// has one for us (`bit` 1). It gives up after a while.
fn keyboard_ready(bit: u8, wanted: bool) {
    let mut tries = 0;
    while (inb(0x64) & bit != 0) != wanted && tries < 100_000 {
        tries += 1;
    }
}

/// The keyboard: its interrupt on, codes of set 1, the mouse port off.
fn start_keyboard() {
    for command in [0xAD, 0xA7] {
        keyboard_ready(2, false);
        outb(0x64, command); // keyboard off, mouse off
    }
    for _ in 0..64 {
        if inb(0x64) & 1 == 0 {
            break;
        }
        inb(0x60); // throw away what was typed before
    }
    outb(0x64, 0x20); // "give me your settings"
    keyboard_ready(1, true);
    // Bit 0: interrupt for keys. Bit 6: translate to code set 1. Not bit 1
    // (interrupt for the mouse), not bit 4 (keyboard switched off).
    let settings = (inb(0x60) | 0x41) & !0x12;
    keyboard_ready(2, false);
    outb(0x64, 0x60); // "here are your settings"
    keyboard_ready(2, false);
    outb(0x60, settings);
    keyboard_ready(2, false);
    outb(0x64, 0xAE); // keyboard on
}

/// The I/O APIC: every pin masked, then the keyboard pin to vector 0x21 and
/// pins 4 and 3 (COM3, COM4) to vectors 0x22 and 0x23, all to this processor.
///
/// # Safety
/// `at` must be where the registers of the I/O APIC are mapped.
unsafe fn start_io_apic(at: u64, processor: u32, boot: &BootInfo) {
    // The chip has two registers: one chooses, the other holds the value.
    let choose = at as *mut u32;
    let value = (at + 0x10) as *mut u32;
    // SAFETY: the caller's.
    unsafe {
        write_volatile(choose, 1);
        let pins = (read_volatile(value) >> 16 & 0xFF) + 1;
        let set = |pin: u32, low: u32| {
            write_volatile(choose, 0x11 + 2 * pin);
            write_volatile(value, processor << 24);
            write_volatile(choose, 0x10 + 2 * pin);
            write_volatile(value, low);
        };
        (0..pins).for_each(|pin| set(pin, MASKED));
        // The PC's table says how the keyboard pin signals: bits 0 and 1 both
        // set = low means active; bits 2 and 3 both set = by level, not by edge.
        let flags = boot.kbd_flags;
        let low_active = if flags & 3 == 3 { 1 << 13 } else { 0 };
        let by_level = if flags >> 2 & 3 == 3 { 1 << 15 } else { 0 };
        if boot.kbd_pin < pins {
            set(boot.kbd_pin, KEYBOARD as u32 | low_active | by_level);
        }
        set(4, AGENT0 as u32);
        set(3, AGENT1 as u32);
    }
}
