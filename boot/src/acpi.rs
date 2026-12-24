//! What the boot program reads from the PC's ACPI tables (section 4, step 3).
//!
//! Everything here works on plain bytes, so it is tested on an ordinary
//! computer. A table that is cut off or wrong gives `None`, never a panic.

/// Every ACPI table starts with 36 bytes: its name, its length, and more.
const HEAD: usize = 36;

fn u8_at(bytes: &[u8], at: usize) -> Option<u8> {
    bytes.get(at).copied()
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

/// The length that a table at the start of `bytes` gives for itself.
pub fn length(bytes: &[u8]) -> Option<usize> {
    Some(u32_at(bytes, 4)? as usize)
}

/// The addresses of all tables that the list `xsdt` names.
pub fn listed(xsdt: &[u8]) -> impl Iterator<Item = u64> + '_ {
    let end = length(xsdt).unwrap_or(0).min(xsdt.len());
    (HEAD..end).step_by(8).filter_map(|at| u64_at(xsdt, at))
}

/// Is this the table with this name?
pub fn is(table: &[u8], name: &[u8; 4]) -> bool {
    table.get(..4) == Some(name)
}

/// A table without anything after the length it gives for itself.
fn whole(table: &[u8]) -> &[u8] {
    &table[..length(table).unwrap_or(0).min(table.len())]
}

/// The parts that follow each other in `bytes` from `from` on: each starts
/// with its kind and its length. Both are 2 bytes long in the DMAR table and
/// 1 byte in the MADT and inside one IOMMU entry.
fn parts(bytes: &[u8], from: usize, kind_bytes: usize) -> impl Iterator<Item = (u16, &[u8])> {
    let mut at = from;
    core::iter::from_fn(move || {
        let (kind, len) = if kind_bytes == 2 {
            (u16_at(bytes, at)?, u16_at(bytes, at + 2)? as usize)
        } else {
            (u8_at(bytes, at)? as u16, u8_at(bytes, at + 1)? as usize)
        };
        // A part of length 0 would never end the loop.
        if len < 2 * kind_bytes || at + len > bytes.len() {
            return None;
        }
        let part = &bytes[at..at + len];
        at += len;
        Some((kind, part))
    })
}

/// One device on PCI bus 0: its device number and its function number.
pub type Device = (u8, u8);

/// The address of the registers of the IOMMU, from the table `DMAR`.
///
/// The table must list exactly one IOMMU, and that one must cover all
/// devices. Anything else is `None`: with two IOMMUs, or with one that covers
/// only some devices, a device could go around the fence.
///
/// Section 4, step 3: an IOMMU covers all devices if its flag bit 0 is set,
/// or if its list names every device that is really there on PCI bus 0
/// (`devices`). QEMU 8.2.2 does the second: it leaves the flag clear and
/// names every device. A device behind a bridge is covered with the bridge:
/// the kernel leaves bus mastering off for every bridge, so nothing behind
/// one can reach memory.
pub fn iommu(dmar: &[u8], devices: &[Device]) -> Option<u64> {
    if !is(dmar, b"DMAR") {
        return None;
    }
    const IOMMU: u16 = 0; // "DMA remapping hardware unit"
    let mut units = parts(whole(dmar), 48, 2).filter(|(kind, _)| *kind == IOMMU);
    let (_, unit) = units.next()?;
    if units.next().is_some() {
        return None;
    }
    let all_by_flag = u8_at(unit, 4)? & 1 == 1;
    // A list entry for a device on bus 0: kind 1 (device) or 2 (bridge),
    // bus number 0 at byte 5, then exactly one pair of device and function.
    let listed = |device: &Device| {
        let path = [0, device.0, device.1];
        parts(unit, 16, 1)
            .any(|(kind, entry)| (kind == 1 || kind == 2) && entry.get(5..) == Some(&path[..]))
    };
    let registers = u64_at(unit, 8)?;
    ((all_by_flag || devices.iter().all(listed)) && registers != 0).then_some(registers)
}

/// Where the keyboard interrupt arrives.
#[derive(Debug, PartialEq)]
pub struct Keyboard {
    pub ioapic: u64,
    pub pin: u32,
    pub flags: u32,
}

/// The I/O APIC address and the pin of keyboard interrupt 1, from the table `MADT`
/// (its name in memory is `APIC`).
pub fn keyboard(madt: &[u8]) -> Option<Keyboard> {
    if !is(madt, b"APIC") {
        return None;
    }
    const IO_APIC: u16 = 1;
    const OVERRIDE: u16 = 2;
    // Old interrupt 1 arrives as number 1 unless the table says otherwise.
    let (mut number, mut flags) = (1, 0);
    for (kind, part) in parts(whole(madt), 44, 1) {
        if kind == OVERRIDE && u8_at(part, 3)? == 1 {
            number = u32_at(part, 4)?;
            flags = u16_at(part, 8)? as u32;
        }
    }
    // The I/O APIC that has this number: the one with the highest first number not above it.
    let mut best: Option<(u32, u64)> = None;
    for (kind, part) in parts(whole(madt), 44, 1) {
        if kind == IO_APIC {
            let (address, first) = (u32_at(part, 4)? as u64, u32_at(part, 8)?);
            if first <= number && best.is_none_or(|(b, _)| first > b) {
                best = Some((first, address));
            }
        }
    }
    let (first, ioapic) = best?;
    Some(Keyboard {
        ioapic,
        pin: number - first,
        flags,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut t = name.to_vec();
        t.extend(((HEAD + body.len()) as u32).to_le_bytes());
        t.resize(HEAD, 0);
        t.extend(body);
        t
    }

    /// One IOMMU entry with a list of devices: (kind, bus, device, function).
    fn unit(flags: u8, registers: u64, list: &[(u8, u8, u8, u8)]) -> Vec<u8> {
        let mut u = vec![0, 0, 16 + 8 * list.len() as u8, 0, flags, 0, 0, 0];
        u.extend(registers.to_le_bytes());
        for (kind, bus, device, function) in list {
            u.extend([*kind, 8, 0, 0, 0, *bus, *device, *function]);
        }
        u
    }

    fn dmar(units: &[Vec<u8>]) -> Vec<u8> {
        let mut body = vec![0u8; 12]; // address width, flags, reserved
        for u in units {
            body.extend(u);
        }
        table(b"DMAR", &body)
    }

    const AT: u64 = 0xFED9_0000;
    /// The devices of a small PC: 0.0, 2.0, 3.0 and 31.2.
    const PC: [Device; 4] = [(0, 0), (2, 0), (3, 0), (31, 2)];

    #[test]
    fn one_iommu_for_all_devices_is_taken() {
        assert_eq!(iommu(&dmar(&[unit(1, AT, &[])]), &PC), Some(AT));
    }

    #[test]
    fn one_iommu_that_names_every_device_is_taken() {
        // What QEMU 8.2.2 writes: flag bit 0 is not set, the I/O APIC (kind 3)
        // comes first, then every device of bus 0.
        let list = [
            (3, 0xFF, 0, 0),
            (1, 0, 0, 0),
            (1, 0, 2, 0),
            (2, 0, 3, 0),
            (1, 0, 31, 2),
        ];
        assert_eq!(iommu(&dmar(&[unit(0, AT, &list)]), &PC), Some(AT));
    }

    #[test]
    fn an_iommu_that_leaves_a_device_out_is_refused() {
        let list = [(1, 0, 0, 0), (1, 0, 2, 0), (1, 0, 31, 2)]; // 3.0 is missing
        assert_eq!(iommu(&dmar(&[unit(0, AT, &list)]), &PC), None);
        // The same numbers on another bus, or as another kind of entry, do not count.
        let list = [
            (1, 0, 0, 0),
            (1, 0, 2, 0),
            (1, 1, 3, 0),
            (3, 0, 3, 0),
            (1, 0, 31, 2),
        ];
        assert_eq!(iommu(&dmar(&[unit(0, AT, &list)]), &PC), None);
        assert_eq!(iommu(&dmar(&[unit(0, AT, &[])]), &PC), None);
    }

    #[test]
    fn other_parts_of_the_table_do_not_count() {
        let reserved_memory = vec![1, 0, 8, 0, 0, 0, 0, 0];
        let d = dmar(&[reserved_memory.clone(), unit(1, AT, &[]), reserved_memory]);
        assert_eq!(iommu(&d, &PC), Some(AT));
    }

    #[test]
    fn two_iommus_are_refused() {
        let d = dmar(&[unit(1, AT, &[]), unit(1, AT + 0x1000, &[])]);
        assert_eq!(iommu(&d, &PC), None);
        let d = dmar(&[unit(0, AT, &[]), unit(1, AT + 0x1000, &[])]);
        assert_eq!(iommu(&d, &PC), None);
    }

    #[test]
    fn no_iommu_is_refused() {
        assert_eq!(iommu(&dmar(&[]), &PC), None);
        assert_eq!(iommu(&table(b"APIC", &[0; 64]), &PC), None);
        assert_eq!(iommu(&[], &PC), None);
        assert_eq!(iommu(&dmar(&[unit(1, 0, &[])]), &PC), None);
    }

    #[test]
    fn a_cut_or_wrong_table_never_panics() {
        let list = [(1, 0, 0, 0), (1, 0, 2, 0), (1, 0, 3, 0), (1, 0, 31, 2)];
        let good = dmar(&[unit(0, AT, &list)]);
        assert_eq!(iommu(&good, &PC), Some(AT));
        for cut in 0..good.len() {
            assert_eq!(iommu(&good[..cut], &PC), None, "cut at {cut}");
        }
        for at in 0..good.len() {
            for value in [0, 1, 2, 5, 0xFF] {
                let mut changed = good.clone();
                changed[at] = value;
                let _ = iommu(&changed, &PC); // any answer, but no panic
            }
        }
        let mut endless = good.clone();
        endless[48 + 2] = 0; // an entry of length 0
        assert_eq!(iommu(&endless, &PC), None);
        let mut long = dmar(&[unit(1, AT, &[])]);
        long[4..8].copy_from_slice(&u32::MAX.to_le_bytes()); // a length past the end
        assert_eq!(iommu(&long, &PC), Some(AT));
    }

    fn madt(parts: &[&[u8]]) -> Vec<u8> {
        let mut body = vec![0u8; 8]; // local APIC address, flags
        for p in parts {
            body.extend(*p);
        }
        table(b"APIC", &body)
    }

    fn io_apic(address: u32, first: u32) -> Vec<u8> {
        let mut p = vec![1, 12, 0, 0];
        p.extend(address.to_le_bytes());
        p.extend(first.to_le_bytes());
        p
    }

    fn other_number(source: u8, number: u32, flags: u16) -> Vec<u8> {
        let mut p = vec![2, 10, 0, source];
        p.extend(number.to_le_bytes());
        p.extend(flags.to_le_bytes());
        p
    }

    #[test]
    fn keyboard_is_pin_1_of_the_only_io_apic() {
        let local_apic = [0u8, 8, 0, 0, 1, 0, 0, 0];
        let m = madt(&[
            &local_apic,
            &io_apic(0xFEC0_0000, 0),
            &other_number(0, 2, 0),
        ]);
        let want = Keyboard {
            ioapic: 0xFEC0_0000,
            pin: 1,
            flags: 0,
        };
        assert_eq!(keyboard(&m), Some(want));
    }

    #[test]
    fn keyboard_follows_the_table_to_another_pin_and_io_apic() {
        let m = madt(&[
            &io_apic(0xFEC0_0000, 0),
            &io_apic(0xFEC1_0000, 24),
            &other_number(1, 30, 0xF),
        ]);
        let want = Keyboard {
            ioapic: 0xFEC1_0000,
            pin: 6,
            flags: 0xF,
        };
        assert_eq!(keyboard(&m), Some(want));
    }

    #[test]
    fn no_io_apic_is_none() {
        assert_eq!(keyboard(&madt(&[&other_number(1, 1, 0)])), None);
        assert_eq!(keyboard(&madt(&[&io_apic(0xFEC0_0000, 24)])), None);
        assert_eq!(keyboard(&dmar(&[])), None);
        let good = madt(&[&io_apic(0xFEC0_0000, 0)]);
        for cut in 0..good.len() {
            assert_eq!(keyboard(&good[..cut]), None, "cut at {cut}");
        }
    }

    #[test]
    fn the_list_of_tables_gives_every_address() {
        let mut body = Vec::new();
        for address in [0x1000u64, 0x7FFF_0000, 0x1_0000_0000] {
            body.extend(address.to_le_bytes());
        }
        let x = table(b"XSDT", &body);
        let all: Vec<u64> = listed(&x).collect();
        assert_eq!(all, [0x1000, 0x7FFF_0000, 0x1_0000_0000]);
        assert_eq!(listed(&x[..40]).count(), 0);
        assert!(is(&x, b"XSDT") && !is(&x, b"DMAR") && !is(&[], b"XSDT"));
    }
}
