//! What a PCI device says about itself (section 4, kernel step 4): its memory
//! bars, the four parts of its virtio registers, and its MSI-X table.
//!
//! All of this comes from the device and can be wrong. So every number is
//! checked before it is used, and no loop follows a list for ever. A device
//! that says something impossible is refused, with the reason as a text.
//!
//! Pure code, tested on an ordinary computer. The one thing it needs from
//! outside is a way to read and write the settings of a device: `Settings`.

use abi::{PAGE, Range};

/// The settings ("configuration space") of one PCI function: 256 bytes, read
/// and written 4 bytes at a time. `offset` is a multiple of 4.
pub trait Settings {
    fn read(&self, offset: u8) -> u32;
    fn write(&self, offset: u8, value: u32);
}

/// The command register and, in the upper half, the status register. To
/// write 0 to a bit of the status register changes nothing.
pub const COMMAND: u8 = 0x04;
/// The function answers at the addresses in its memory bars.
pub const ANSWER: u32 = 1 << 1;
/// Bus mastering: the function may reach memory by itself.
pub const MASTER: u32 = 1 << 2;
/// Its old interrupt line stays silent.
pub const NO_LINE: u32 = 1 << 10;

const BARS: u8 = 0x10;
const FIRST_CAPABILITY: u8 = 0x34;
/// Capabilities lie behind the 64 bytes that every function has. Each takes
/// at least 4 bytes, so more than 48 of them do not fit.
const CAPABILITIES_FROM: u8 = 0x40;
const MOST_CAPABILITIES: u32 = 48;

// The two kinds of capabilities that matter here.
const VIRTIO: u8 = 0x09;
const MSIX: u8 = 0x11;

/// The four parts of the registers have the numbers 1 to 4 in the virtio
/// specification: common, notify, isr, config. Here they count from 0. These
/// two are special: the kernel uses the first, and the second has a multiplier.
pub const COMMON: usize = 0;
const NOTIFY: usize = 1;

/// The common registers have at least this many bytes (virtio 1.0).
const COMMON_LEN: u64 = 0x38;
/// More registers than this in one part: no such device is known.
const PART_MOST: u64 = 16 << 20;

/// A virtio device whose numbers have been checked.
pub struct Virtio {
    /// Where its registers lie in memory: common, notify, isr, config.
    pub parts: [Range; 4],
    /// The distance between the notify registers of two queues, see
    /// docs/build-notes/devices.md.
    pub notify_mul: u32,
    /// Where the MSI-X capability lies in the settings, and where its table
    /// lies in memory: 16 bytes for each entry.
    pub msix: u8,
    pub table: Range,
}

/// The memory bars of a function: address and length. Length 0 = not there,
/// not a memory bar, or one whose numbers cannot be true.
///
/// To measure a bar, all ones are written into it for a moment. So the
/// function must not answer to memory accesses while this runs.
pub fn bars(settings: &impl Settings) -> [Range; 6] {
    let mut bars = [Range { base: 0, len: 0 }; 6];
    let mut number = 0;
    while number < 6 {
        let at = BARS + 4 * number as u8;
        let kind = settings.read(at) & 7;
        // Kind 0: an address of 32 bits. Kind 4: of 64 bits, the upper half in the next bar.
        let halves = match kind {
            0 => 1,
            4 if number < 5 => 2,
            _ => 0,
        };
        let (mut base, mut can_be_set) = (0, 0);
        for half in 0..halves {
            let at = at + 4 * half;
            let before = settings.read(at);
            settings.write(at, u32::MAX);
            can_be_set |= (settings.read(at) as u64) << (32 * half);
            settings.write(at, before);
            base |= (before as u64) << (32 * half);
        }
        // The lowest four bits say what kind of bar it is.
        (base, can_be_set) = (base & !0xF, can_be_set & !0xF);
        // The lowest address bit that can be set is the length. An address is
        // a multiple of the length; 0 means that the firmware gave it none.
        let len = can_be_set & can_be_set.wrapping_neg();
        if len != 0 && len < 1 << 32 && base != 0 && base % len == 0 && base < 1 << 51 {
            bars[number] = Range { base, len };
        }
        number += halves.max(1) as usize;
    }
    bars
}

pub fn overlap(a: Range, b: Range) -> bool {
    a.base < b.base + b.len && b.base < a.base + a.len
}

/// Reads the list of capabilities: where the four parts of the registers and
/// the MSI-X table lie. `Err` says why this device cannot be used.
pub fn virtio(settings: &impl Settings, bars: &[Range; 6]) -> Result<Virtio, &'static str> {
    // A place inside a memory bar, as (bar, place). `None` = not in a memory
    // bar. The specification says: step over such an entry.
    let place = |bar: u32, offset: u32, len: u64| match bars.get(bar as usize) {
        Some(bar) if bar.len == 0 => Ok(None),
        Some(bar) if offset as u64 + len > bar.len => Err("a register lies outside its memory bar"),
        Some(bar) => Ok(Some((
            *bar,
            Range {
                base: bar.base + offset as u64,
                len,
            },
        ))),
        None => Ok(None),
    };
    let (mut parts, mut table, mut notify_mul) = ([None; 4], None, 0);
    let has_list = settings.read(COMMAND) >> 20 & 1 == 1;
    let mut next = if has_list {
        settings.read(FIRST_CAPABILITY) as u8 & !3
    } else {
        0
    };
    for _ in 0..MOST_CAPABILITIES {
        if next == 0 {
            break;
        }
        let at = next;
        if at < CAPABILITIES_FROM {
            return Err("its list of capabilities leads out of its place");
        }
        let head = settings.read(at);
        let [id, following, len, kind] = head.to_le_bytes();
        next = following & !3;
        let word = |n: u8| settings.read(at + 4 * n);
        let ends_inside = |bytes: u32| at as u32 + bytes <= 256;
        match id {
            // Of several entries of one kind the first that can be used counts.
            VIRTIO if (1..=4).contains(&kind) && parts[kind as usize - 1].is_none() => {
                let part = kind as usize - 1;
                let bytes = if part == NOTIFY { 20 } else { 16 };
                if len < bytes || !ends_inside(bytes as u32) {
                    return Err("one of its capabilities is cut off");
                }
                parts[part] = place(word(1) & 0xFF, word(2), word(3) as u64)?;
                if part == NOTIFY && parts[part].is_some() {
                    notify_mul = word(4);
                }
            }
            MSIX if table.is_none() => {
                if !ends_inside(12) {
                    return Err("one of its capabilities is cut off");
                }
                let entries = (head >> 16 & 0x7FF) as u64 + 1;
                table = place(word(1) & 7, word(1) & !7, 16 * entries)?.map(|found| (at, found));
            }
            _ => {}
        }
    }
    if next != 0 {
        return Err("its list of capabilities has no end");
    }

    let [Some(common), Some(notify), Some(isr), Some(config)] = parts else {
        return Err("it does not show its registers");
    };
    let Some((msix, (table_bar, table))) = table else {
        return Err("it has no MSI-X interrupts");
    };
    for (bar, part) in [common, notify, isr, config] {
        // Section 7.1. Two bars at one address would be the same thing.
        if overlap(bar, table_bar) {
            return Err("its MSI-X table lies in the same memory bar as its registers");
        }
        // A driver gets whole pages. A shorter bar could share its page with another device.
        if bar.len < PAGE {
            return Err("its registers do not have a page of memory for themselves");
        }
        if part.len == 0 || part.len > PART_MOST {
            return Err("the size of its registers cannot be true");
        }
    }
    if common.1.len < COMMON_LEN || !common.1.base.is_multiple_of(4) {
        return Err("its common registers are cut off");
    }
    Ok(Virtio {
        parts: [common.1, notify.1, isr.1, config.1],
        notify_mul,
        msix,
        table,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    /// A device made of plain memory. As in a real one, only some bits of a
    /// bar can be set, and some say what kind of bar it is.
    struct Fake {
        words: RefCell<[u32; 64]>,
        bar_bits: [u32; 6],
        bar_kinds: [u32; 6],
        reads: Cell<u32>,
        writes: RefCell<Vec<(u8, u32)>>,
    }

    impl Settings for Fake {
        fn read(&self, offset: u8) -> u32 {
            assert_eq!(offset % 4, 0);
            self.reads.set(self.reads.get() + 1);
            self.words.borrow()[offset as usize / 4]
        }

        fn write(&self, offset: u8, value: u32) {
            assert_eq!(offset % 4, 0);
            self.writes.borrow_mut().push((offset, value));
            let word = &mut self.words.borrow_mut()[offset as usize / 4];
            if (BARS..BARS + 24).contains(&offset) {
                let number = (offset - BARS) as usize / 4;
                *word = value & self.bar_bits[number] | self.bar_kinds[number];
            } else {
                *word = value;
            }
        }
    }

    impl Fake {
        fn set(&self, offset: u8, value: u32) {
            self.words.borrow_mut()[offset as usize / 4] = value;
        }

        fn change(&self, offset: u8, with: impl Fn(u32) -> u32) {
            let old = self.words.borrow()[offset as usize / 4];
            self.set(offset, with(old));
        }
    }

    /// The disk of QEMU 8.2.2 as the firmware left it, copied from a running PC.
    fn disk() -> Fake {
        let words = [
            0x10421AF4, 0x00100003, 0x01000001, 0, 0, 0x81012000, 0, 0, //
            0x0000000C, 0x000000C0, 0, 0x11001AF4, 0, 0x00000098, 0, 0x0000010B, //
            0x01100009, 0x00000004, 0x00000000, 0x00001000, 0x03104009, 0x00000004, 0x00001000,
            0x00001000, //
            0x04105009, 0x00000004, 0x00002000, 0x00001000, 0x02146009, 0x00000004, 0x00003000,
            0x00001000, //
            0x00000004, 0x05147009, 0, 0, 0, 0, 0x00018411, 0x00000001, //
            0x00000801, 0, 0, 0, 0, 0, 0, 0, //
            0, 0, 0, 0, 0, 0, 0, 0, //
            0, 0, 0, 0, 0, 0, 0, 0,
        ];
        Fake {
            words: RefCell::new(words),
            bar_bits: [0, 0xFFFF_F000, 0, 0, 0xFFFF_C000, 0xFFFF_FFFF],
            bar_kinds: [0, 0, 0, 0, 0xC, 0],
            reads: Cell::new(0),
            writes: RefCell::new(Vec::new()),
        }
    }

    fn read(device: &Fake) -> Result<Virtio, &'static str> {
        virtio(device, &bars(device))
    }

    /// Only whether it is accepted, and if not, why.
    fn answer(device: &Fake) -> Result<(), &'static str> {
        read(device).map(|_| ())
    }

    fn pairs(ranges: &[Range]) -> Vec<(u64, u64)> {
        ranges.iter().map(|r| (r.base, r.len)).collect()
    }

    #[test]
    fn the_disk_of_qemu_is_read_right() {
        let found = read(&disk()).unwrap();
        assert_eq!(
            pairs(&found.parts),
            [
                (0xC0_0000_0000, 0x1000),
                (0xC0_0000_3000, 0x1000),
                (0xC0_0000_1000, 0x1000),
                (0xC0_0000_2000, 0x1000)
            ]
        );
        assert_eq!(found.notify_mul, 4);
        assert_eq!(found.msix, 0x98);
        assert_eq!((found.table.base, found.table.len), (0x8101_2000, 32));
    }

    #[test]
    fn measuring_the_bars_leaves_them_as_they_were() {
        let device = disk();
        let before = *device.words.borrow();
        let found = bars(&device);
        assert_eq!(*device.words.borrow(), before);
        assert_eq!(
            pairs(&found),
            [
                (0, 0),
                (0x8101_2000, 0x1000),
                (0, 0),
                (0, 0),
                (0xC0_0000_0000, 0x4000),
                (0, 0)
            ]
        );
        // Nothing but bars was written.
        assert!(
            device
                .writes
                .borrow()
                .iter()
                .all(|(at, _)| (0x10..0x28).contains(at))
        );
    }

    #[test]
    fn odd_bars_do_not_count() {
        let device = disk();
        // An I/O bar is not touched at all.
        device.set(0x10, 0x6041);
        // Never given an address by the firmware.
        device.set(0x14, 0);
        // An address that is no multiple of the length.
        device.set(0x18, 0x8101_1000);
        let device = Fake {
            bar_bits: [0xFFFF_FFFC, 0xFFFF_F000, 0xFFFF_0000, 0, 0, 0],
            ..device
        };
        // 64 bits wide in the last place: there is no upper half.
        device.set(0x20, 0);
        device.set(0x24, 0x8000_0004);
        let found = bars(&device);
        assert_eq!(pairs(&found), [(0, 0); 6]);
        assert!(device.writes.borrow().iter().all(|(at, _)| *at != 0x10));
        assert_eq!(device.words.borrow()[4], 0x6041);
    }

    #[test]
    fn a_bar_of_4_gb_or_more_does_not_count() {
        let device = disk();
        let device = Fake {
            bar_bits: [0, 0xFFFF_F000, 0, 0, 0, 0xFFFF_FFFF],
            ..device
        };
        assert_eq!(bars(&device)[4].len, 0);
        // Then its registers are nowhere.
        assert_eq!(answer(&device), Err("it does not show its registers"));
    }

    #[test]
    fn a_list_that_goes_in_a_circle_ends() {
        for (at, back_to) in [(0x40u8, 0x98u32), (0x40, 0x40), (0x98, 0x98), (0x84, 0x98)] {
            let device = disk();
            device.change(at, |word| word & 0xFFFF_00FF | back_to << 8);
            let bars = bars(&device);
            device.reads.set(0);
            assert_eq!(
                virtio(&device, &bars).err(),
                Some("its list of capabilities has no end")
            );
            assert!(device.reads.get() < 300, "{} reads", device.reads.get());
        }
    }

    #[test]
    fn a_list_that_leads_nowhere_is_refused() {
        for (to, why) in [
            // Into the first 64 bytes.
            (0x10, "its list of capabilities leads out of its place"),
            (0x3C, "its list of capabilities leads out of its place"),
            // Ends at once.
            (0, "it does not show its registers"),
            // The lowest two bits do not count.
            (3, "it does not show its registers"),
        ] {
            let device = disk();
            device.set(0x34, to);
            assert_eq!(answer(&device), Err(why), "first capability at {to:#x}");
        }
        // The status register says: no list.
        let device = disk();
        device.set(COMMAND, 3);
        assert_eq!(answer(&device), Err("it does not show its registers"));
    }

    #[test]
    fn capabilities_that_are_cut_off_are_refused() {
        let cut = Err("one of its capabilities is cut off");
        // The common part as the last thing in the settings, one word too late.
        for (at, good) in [(0xF0, true), (0xF4, false), (0xFC, false)] {
            let device = disk();
            // From the isr part on to `at` instead of 0x40.
            device.change(0x50, |word| word & 0xFFFF_00FF | (at as u32) << 8);
            for (n, word) in [0x01100009, 0x00000004, 0, 0x1000].into_iter().enumerate() {
                if at as usize + 4 * n < 256 {
                    device.set(at + 4 * n as u8, word);
                }
            }
            let wanted = if good { Ok(()) } else { cut };
            assert_eq!(answer(&device), wanted, "at {at:#x}");
        }
        // It says itself that it is shorter than its kind must be.
        for (at, len) in [(0x40, 12), (0x70, 16)] {
            let device = disk();
            device.change(at, |word| word & 0xFF00_FFFF | len << 16);
            assert_eq!(answer(&device), cut, "length {len} at {at:#x}");
        }
        // MSI-X in the last 8 bytes.
        let device = disk();
        device.set(0x34, 0xF8);
        device.set(0xF8, 0x0001_8411);
        assert_eq!(answer(&device), cut);
    }

    #[test]
    fn no_register_lies_outside_its_bar() {
        let outside = Err("a register lies outside its memory bar");
        // Offset, length: bar 4 has 0x4000 bytes.
        for (offset, len, good) in [
            (0u32, 0x4000u32, true),
            (0x3000, 0x1000, true),
            (0x3000, 0x1001, false),
            (0x4000, 0x38, false),
            (0xFFFF_F000, 0x1000, false),
            (0xFFFF_FFFC, 0xFFFF_FFFC, false),
            (0, 0xFFFF_FFFF, false),
        ] {
            let device = disk();
            device.set(0x48, offset);
            device.set(0x4C, len);
            if good {
                let common = read(&device).unwrap().parts[COMMON];
                assert_eq!(common.base, 0xC0_0000_0000 + offset as u64);
            } else {
                assert_eq!(answer(&device), outside, "{len:#x} bytes at {offset:#x}");
            }
        }
        // The table: 2,048 entries need 32 KB, the bar has 4 KB.
        let device = disk();
        device.change(0x98, |word| word | 0x7FF << 16);
        assert_eq!(answer(&device), outside);
        // 256 entries are 4 KB and fit exactly. One place further they do not.
        for (offset, good) in [(0, true), (8, false)] {
            let device = disk();
            device.change(0x98, |word| word & 0xFFFF | 255 << 16);
            device.set(0x9C, offset | 1);
            assert_eq!(read(&device).is_ok(), good);
        }
    }

    #[test]
    fn a_table_in_the_same_bar_as_the_registers_is_refused() {
        let same = Err("its MSI-X table lies in the same memory bar as its registers");
        let device = disk();
        device.set(0x9C, 0x3800 | 4); // bar 4, behind the notify registers
        assert_eq!(answer(&device), same);
        // One part alone in the bar of the table is enough.
        for at in [0x44, 0x54, 0x64, 0x74] {
            let device = disk();
            device.set(at, 1);
            device.set(at + 4, 0);
            assert_eq!(answer(&device), same, "part at {at:#x}");
        }
        // Two bars that say the same address.
        let device = disk();
        device.set(0x20, 0x8101_0004);
        device.set(0x24, 0);
        assert_eq!(answer(&device), same);
    }

    #[test]
    fn odd_registers_are_refused() {
        // A bar of 256 bytes shares its page with something else.
        let device = disk();
        device.set(0x18, 0x8102_0100);
        let device = Fake {
            bar_bits: [0, 0xFFFF_F000, 0xFFFF_FF00, 0, 0xFFFF_C000, 0xFFFF_FFFF],
            ..device
        };
        device.set(0x54, 2);
        device.set(0x58, 0);
        device.set(0x5C, 1);
        assert_eq!(
            answer(&device),
            Err("its registers do not have a page of memory for themselves")
        );
        // Too short, or not where a register can be.
        for (offset, len) in [(0, 0x37), (2, 0x1000)] {
            let device = disk();
            device.set(0x48, offset);
            device.set(0x4C, len);
            assert_eq!(answer(&device), Err("its common registers are cut off"));
        }
        let device = disk();
        device.set(0x6C, 0);
        assert_eq!(
            answer(&device),
            Err("the size of its registers cannot be true")
        );
        // Far more registers than any device has. The bar has room for them: 64 MB.
        for (len, good) in [(PART_MOST, true), (PART_MOST + 1, false)] {
            let device = Fake {
                bar_bits: [0, 0xFFFF_F000, 0, 0, 0xFC00_0000, 0xFFFF_FFFF],
                ..disk()
            };
            device.set(0x6C, len as u32);
            assert_eq!(answer(&device).is_ok(), good, "{len:#x} bytes");
        }
        let device = disk();
        device.change(0x98, |word| word & !0xFF | 0x05); // MSI, not MSI-X
        assert_eq!(answer(&device), Err("it has no MSI-X interrupts"));
    }

    #[test]
    fn of_two_entries_the_first_that_can_be_used_counts() {
        // The entry at 0x84 (kind 5) becomes a second notify part, before the real one.
        let device = disk();
        device.set(0x84, 0x0214_7009);
        device.set(0x88, 4);
        device.set(0x8C, 0x2000);
        device.set(0x90, 0x800);
        let found = read(&device).unwrap();
        assert_eq!(found.parts[NOTIFY].base, 0xC0_0000_2000);
        // Its multiplier is the word at 0x94.
        assert_eq!(found.notify_mul, 0);
        // In a bar that is not there, or has an impossible number: the next one is taken.
        for bar in [0, 2, 6, 0xFF] {
            device.set(0x88, bar);
            let found = read(&device).unwrap();
            assert_eq!(found.parts[NOTIFY].base, 0xC0_0000_3000);
            assert_eq!(found.notify_mul, 4);
        }
    }

    /// Settings full of nonsense: never a panic, never a long run, and what
    /// is accepted keeps the rules. `SEED=N cargo test -p kernel` runs one
    /// seed again.
    #[test]
    fn nonsense_never_hurts() {
        let seed = std::env::var("SEED")
            .ok()
            .and_then(|seed| seed.parse().ok());
        let seed = seed.unwrap_or_else(|| {
            let now = std::time::SystemTime::now();
            now.duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos() as u64
        });
        println!("SEED={seed}");
        let mut state = seed | 1;
        let mut random = move || {
            // xorshift64*, a well-known small generator.
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            (state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
        };
        let mut accepted = 0;
        for round in 0..20_000 {
            let mut device = disk();
            if round % 4 == 0 {
                // Everything is random.
                for at in 0..64 {
                    device.set(at * 4, random());
                }
            } else {
                // A few words of the real device are changed, or only a few bits of them.
                for _ in 0..1 + random() % 4 {
                    let (at, bits) = (random() as u8 & !3, random() & random() & random());
                    device.change(at, |word| word ^ bits);
                }
            }
            for bits in &mut device.bar_bits {
                match random() % 8 {
                    0 => *bits = random(),
                    1 => *bits = !0 << (random() % 32),
                    _ => {}
                }
            }
            let bars = bars(&device);
            device.reads.set(0);
            if let Ok(found) = virtio(&device, &bars) {
                accepted += 1;
                let in_a_bar = |place: Range, least: u64| {
                    bars.iter().any(|bar| {
                        bar.len >= least
                            && bar.base <= place.base
                            && place.base + place.len <= bar.base + bar.len
                    })
                };
                for part in found.parts {
                    // What the driver gets: whole pages.
                    let base = part.base / PAGE * PAGE;
                    let len = (part.base + part.len).next_multiple_of(PAGE) - base;
                    assert!(!overlap(Range { base, len }, found.table));
                    assert!(in_a_bar(part, PAGE) && part.len > 0);
                }
                assert!(found.table.len.is_multiple_of(16) && found.table.len <= 32 << 10);
                assert!(in_a_bar(found.table, 0));
            }
            assert!(device.reads.get() < 300);
        }
        assert!(accepted > 100, "only {accepted} devices were accepted");
    }
}
