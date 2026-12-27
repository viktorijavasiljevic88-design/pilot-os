//! The two devices that Pilot OS uses (sections 4, 5.5 and 7.1): the disk,
//! which belongs to history, and the network card, which belongs to net.
//!
//! The kernel finds them, gives each a pool of memory and an interrupt, and
//! leaves the rest to their drivers in ring 3. It never touches their data.
//! What it keeps is the switch: without bus mastering a device reaches no
//! memory at all.

use crate::chips::{self, Chips};
use crate::cpu::{inl, outl};
use crate::mem::{self, Frames, Registers};
use crate::pci::{self, ANSWER, COMMAND, COMMON, MASTER, NO_LINE, Settings};
use crate::stop;
use abi::layout::POOL_LEN;
use abi::{PAGE, Range};

/// Places in `Kernel.devices` and in the list below.
pub const DISK: usize = 0;
pub const CARD: usize = 1;

/// What section 4 asks for: the name, maker and kind as the settings of a
/// function show them, and the vector that it rings (7.1).
type Wanted = (&'static str, u32, u64);
pub const WANTED: [Wanted; 2] = [
    ("disk", 0x1042_1AF4, chips::DISK),
    ("network card", 0x1041_1AF4, chips::CARD),
];

// Registers of the common part (virtio 1.0, section 4.1.4.3).
const FEATURES_FROM: u64 = 0x00;
const FEATURES: u64 = 0x04;
const DEVICE_STATUS: u64 = 0x14;

/// A device is ready at once, or something is wrong with it.
const PATIENCE: u64 = 100_000_000;

/// One PCI function of this PC: 8 bits for the bus, 5 for the device, 3 for
/// the function, as in the fault records of the IOMMU.
#[derive(Clone, Copy, PartialEq)]
pub struct Function(pub u16);

impl Settings for Function {
    fn read(&self, offset: u8) -> u32 {
        outl(0xCF8, 0x8000_0000 | (self.0 as u32) << 8 | offset as u32);
        inl(0xCFC)
    }

    fn write(&self, offset: u8, value: u32) {
        outl(0xCF8, 0x8000_0000 | (self.0 as u32) << 8 | offset as u32);
        outl(0xCFC, value);
    }
}

impl Function {
    pub fn bus_mastering(&self, on: bool) {
        let command = self.read(COMMAND) as u16 as u32;
        self.write(COMMAND, command & !MASTER | if on { MASTER } else { 0 });
    }
}

/// Every place on bus 0 where a device can be.
fn bus_0() -> impl Iterator<Item = Function> {
    (0..256).map(Function)
}

/// Kernel step 4, first half: bus mastering off for every device on PCI bus
/// 0. A device, or anything behind a bridge, can then not reach memory by itself.
pub fn bus_mastering_off() {
    bus_0()
        .filter(|function| function.read(0) as u16 != 0xFFFF)
        .for_each(|function| function.bus_mastering(false));
}

/// Kernel step 4, second half: the one device of this kind.
pub fn find((name, id, _): Wanted) -> Function {
    let mut found = bus_0().filter(|function| {
        // A device with one function may show it eight times. Bit 23 here: it has several.
        let several = Function(function.0 & !7).read(0x0C) >> 23 & 1 == 1;
        function.read(0) == id && (function.0 & 7 == 0 || several)
    });
    let (Some(function), None) = (found.next(), found.next()) else {
        let (maker, kind) = (id as u16, id >> 16);
        stop!("this PC has no {name}, or more than one ({maker:04X}:{kind:04X})");
    };
    function
}

pub struct Device {
    pub function: Function,
    /// Its registers in memory: common, notify, isr, config.
    pub parts: [Range; 4],
    pub notify_mul: u32,
    /// The same as the kernel sees them. It uses only the common ones. But
    /// what it has mapped is known: no other device can lie there.
    registers: [Registers; 4],
    /// Where the driver sees the four parts.
    pub seen_at: [u64; 4],
    /// The memory that the driver and the device share.
    pub pool: Range,
}

impl Device {
    /// Kernel step 5, for one device: reads what it says about itself, resets
    /// it, sets up its interrupt and takes its pool. Bus mastering stays off.
    pub fn open(which: Wanted, function: Function, chips: &Chips, frames: &mut Frames) -> Device {
        let (name, _, vector) = which;
        function.write(COMMAND, NO_LINE); // it answers nowhere while its bars are measured
        let bars = pci::bars(&function);
        function.write(COMMAND, NO_LINE | ANSWER);
        let found = pci::virtio(&function, &bars)
            .unwrap_or_else(|why| stop!("the {name} cannot be used: {why}"));
        // CONTRACT? Section 4 does not ask for this. The address of a bar comes from
        // the device too. A wrong one would give the driver RAM, or the IOMMU.
        if bars.iter().any(|bar| mem::is_known(frames.top, 39, *bar)) {
            stop!("the {name} cannot be used: its registers lie where something else is");
        }

        let device = Device {
            function,
            parts: found.parts,
            notify_mul: found.notify_mul,
            registers: found.parts.map(|part| Registers::map(frames, part)),
            seen_at: [0; 4],
            pool: Range {
                base: frames.take(POOL_LEN / PAGE),
                len: POOL_LEN,
            },
        };
        if !device.reset(chips) {
            stop!("the {name} does not answer");
        }
        // Section 4, step 5: ACCESS_PLATFORM is bit 33, so bit 1 of the upper half.
        device.registers[COMMON].write(FEATURES_FROM, 1u32);
        let obeys = device.registers[COMMON].read::<u32>(FEATURES) >> 1 & 1 == 1;
        if !obeys && !cfg!(feature = "bad_nofence_ok") {
            stop!("the {name} ignores the IOMMU.");
        }

        // Section 7.1: the kernel writes the MSI-X table itself. Entry 0 rings
        // this device's vector. All others stay masked (bit 0 of the last
        // word). So whatever number a driver gives to a queue, no other vector rings.
        const ON: u32 = 1 << 31;
        const ALL_MASKED: u32 = 1 << 30;
        let table = Registers::map(frames, found.table);
        function.write(found.msix, ON | ALL_MASKED);
        for entry in (0..found.table.len).step_by(16) {
            table.write(entry + 12, 1u32);
        }
        table.write(0, chips.message_address() as u64);
        table.write(8, vector as u32);
        table.write(12, 0u32);
        function.write(found.msix, ON);
        device
    }

    /// The device stops, and forgets its queues and all it was told. When
    /// this returns true it has written its last byte. The kernel's entry in
    /// the MSI-X table stays.
    pub fn reset(&self, chips: &Chips) -> bool {
        let [common, ..] = &self.registers;
        common.write(DEVICE_STATUS, 0u8);
        chips.within(PATIENCE, || common.read::<u8>(DEVICE_STATUS) == 0)
    }
}
