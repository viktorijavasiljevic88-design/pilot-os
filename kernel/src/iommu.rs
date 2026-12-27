//! The IOMMU (section 4, kernel step 5): an Intel VT-d. It stands between
//! every device and memory. `fence.rs` makes the tables that it reads. This
//! file switches it on and reads what it has refused.
//!
//! It is used in its oldest form: "legacy mode", and commands by registers.
//! There is no remapping of interrupts (18.1).

use crate::chips::{Chips, IOMMU_FAULT};
use crate::device::Device;
use crate::fence::{self, Abilities, Fault, RECORD_IS_FULL, REGISTERS, Tables};
use crate::mem::{Frames, Registers};
use crate::{cpu, stop};
use abi::layout::POOL;
use abi::{PAGE, Range};

// Registers.
const VERSION: u64 = 0x00;
const CAPABILITY: u64 = 0x08;
const EXTENDED: u64 = 0x10;
const COMMAND: u64 = 0x18;
const STATUS: u64 = 0x1C;
const ROOT: u64 = 0x20;
const EMPTY_CONTEXTS: u64 = 0x28;
const FAULTS: u64 = 0x34;
const FAULT_CONTROL: u64 = 0x38;
const FAULT_NUMBER: u64 = 0x3C;
const FAULT_ADDRESS: u64 = 0x40;
const PROTECTED_MEMORY: u64 = 0x64;
const QUEUE_HEAD: u64 = 0x80;
const QUEUE_TAIL: u64 = 0x88;

// Bits of COMMAND. STATUS shows each of them at the same place.
const TRANSLATE: u32 = 1 << 31;
const TAKE_ROOT: u32 = 1 << 30;
const TABLES_CHANGED: u32 = 1 << 27;
const QUEUE: u32 = 1 << 26;
const REMAP_INTERRUPTS: u32 = 1 << 25;
/// These four do something once. The others stay on until they are written as 0.
const ONCE: u32 = 1 << 30 | 1 << 29 | 1 << 27 | 1 << 24;

/// A command takes some microseconds. After this long it never ends.
const PATIENCE: u64 = 1_000_000_000;

pub struct Iommu {
    registers: Registers,
    abilities: Abilities,
    /// The table with one entry for each bus.
    root: u64,
}

impl Iommu {
    /// Switches it on with empty tables: from here on every device is refused.
    pub fn start(at: u64, chips: &Chips, frames: &mut Frames) -> Iommu {
        let (base, len) = (at, REGISTERS);
        let registers = Registers::map(frames, Range { base, len });
        let abilities = Abilities::read(registers.read(CAPABILITY), registers.read(EXTENDED));
        if !abilities.three_levels {
            stop!("the IOMMU of this PC does not offer three-level tables");
        }
        // CONTRACT? Section 4 names only the tables. From version 6 on there
        // are no commands by registers, so its caches would stay full.
        if registers.read::<u32>(VERSION) >> 4 & 15 >= 6 {
            stop!("the IOMMU of this PC is newer than this kernel");
        }
        let iommu = Iommu {
            registers,
            abilities,
            root: frames.new_table(),
        };
        iommu.switch_off(chips);

        // What it refuses rings a vector here. Older news is thrown away.
        for _ in 0..iommu.abilities.records {
            iommu.take_fault();
        }
        let registers = &iommu.registers;
        registers.write(FAULT_ADDRESS, chips.message_address());
        registers.write(FAULT_ADDRESS + 4, 0u32); // the upper half, a register of its own
        registers.write(FAULT_NUMBER, IOMMU_FAULT as u32);
        registers.write(FAULT_CONTROL, 0u32); // not masked

        registers.write(ROOT, iommu.root);
        iommu.command(chips, TAKE_ROOT, true);
        iommu.tables_changed(chips);
        iommu.command(chips, TRANSLATE, true);
        // Some firmware guards memory with this register until an IOMMU is
        // on. It would refuse the pools too.
        if iommu.abilities.protected_memory {
            registers.write(PROTECTED_MEMORY, 0u32);
            iommu.wait(chips, || registers.read::<u32>(PROTECTED_MEMORY) & 1 == 0);
        }
        iommu
    }

    /// Some firmware leaves it on, with tables of its own. Off, in the order
    /// of the specification: the translation first; the queue of commands
    /// last, and not before it has done all that is in it.
    fn switch_off(&self, chips: &Chips) {
        for bit in [TRANSLATE, REMAP_INTERRUPTS, QUEUE] {
            if self.registers.read::<u32>(STATUS) & bit == 0 {
                continue;
            }
            if bit == QUEUE {
                let place = |register| self.registers.read::<u64>(register);
                self.wait(chips, || place(QUEUE_HEAD) == place(QUEUE_TAIL));
            }
            self.command(chips, bit, false);
        }
    }

    fn wait(&self, chips: &Chips, done: impl Fn() -> bool) {
        if !chips.within(PATIENCE, done) {
            stop!("the IOMMU of this PC does not answer");
        }
    }

    /// Changes one bit of the command register and waits until it has happened.
    fn command(&self, chips: &Chips, bit: u32, on: bool) {
        let status = || self.registers.read::<u32>(STATUS);
        let others = status() & !ONCE & !bit;
        self.registers
            .write(COMMAND, others | if on { bit } else { 0 });
        // This one shows 1 while it works, all others when they are done.
        let shows = on && bit != TABLES_CHANGED;
        self.wait(chips, || (status() & bit != 0) == shows);
    }

    /// To be called after every change of the tables. The IOMMU may read
    /// memory past the processor's cache, and it remembers what it has read.
    fn tables_changed(&self, chips: &Chips) {
        cpu::write_back_cache();
        if self.abilities.must_be_told {
            self.command(chips, TABLES_CHANGED, true);
        }
        // Everything it remembers of the context tables, then of the page
        // tables, and it waits for what is on its way (bits 48 and 49).
        const GO: u64 = 1 << 63; // goes back to 0 when it is done
        for (register, all) in [
            (EMPTY_CONTEXTS, 1 << 61),
            (self.abilities.empty_cache, 1 << 60 | 3 << 48),
        ] {
            self.registers.write(register, GO | all);
            self.wait(chips, || self.registers.read::<u64>(register) & GO == 0);
        }
    }

    /// Lets a device reach its pool at the address `POOL`, and nothing else (5.5).
    pub fn let_in(&self, device: &Device, domain: u8, chips: &Chips, frames: &mut Frames) {
        let (pool, top) = (device.pool, frames.new_table());
        if cfg!(feature = "bad_fence") {
            // The broken build: a device reaches all memory at its own addresses.
            for page in (0..frames.end()).step_by(PAGE as usize) {
                fence::map(frames, top, page, page);
            }
        }
        for page in (0..pool.len).step_by(PAGE as usize) {
            fence::map(frames, top, POOL + page, pool.base + page);
        }
        fence::let_in(frames, self.root, device.function.0, domain, top);
        self.tables_changed(chips);
    }

    /// Something that was refused since the last time. Its record is empty
    /// again. Call this until it gives `None`: then the next fault rings.
    pub fn take_fault(&self) -> Option<Fault> {
        // "More faults than records", and other news. A bit goes off when 1
        // is written to it. This comes before the look at the records: while
        // such a bit is on, a new fault does not ring.
        let news: u32 = self.registers.read(FAULTS);
        self.registers.write(FAULTS, news);
        (0..self.abilities.records).find_map(|number| {
            let record = self.abilities.first_record + 16 * number;
            // The second word first: it says whether the record is full.
            let second = self.registers.read(record + 8);
            let fault = fence::fault(self.registers.read(record), second)?;
            self.registers.write(record + 8, RECORD_IS_FULL);
            Some(fault)
        })
    }
}
