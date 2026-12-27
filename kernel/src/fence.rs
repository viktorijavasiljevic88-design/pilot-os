//! The fence for devices (section 5.5), as the IOMMU reads it from memory:
//! which device may reach which pages. And what the IOMMU writes down when it
//! refuses something.
//!
//! The IOMMU is an Intel VT-d. It finds a device in two steps: the root table
//! has one entry for each bus and leads to a context table with one entry for
//! each function of that bus. That entry names the "domain" of the device and
//! leads to three levels of page tables. An entry that is empty, at any
//! level, means: refused.
//!
//! Pure code, tested on an ordinary computer with tables of its own.

/// Where the tables lie: free memory of the PC, or a list in a test.
pub trait Tables {
    /// The address of a new, empty table of 512 entries.
    fn new_table(&mut self) -> u64;
    fn entry(&mut self, table: u64, index: u64) -> &mut u64;
}

const ADDRESS: u64 = 0x000F_FFFF_FFFF_F000;
/// Root and context entries: this entry counts.
const PRESENT: u64 = 1;
/// Page tables: the device may read (bit 0) and write (bit 1).
const READ_WRITE: u64 = 3;
/// Context entries: three levels of page tables, so 39 address bits.
const THREE_LEVELS: u64 = 1;

/// The table that entry `index` of `table` leads to. A missing one is made.
fn below(tables: &mut impl Tables, table: u64, index: u64, rights: u64) -> u64 {
    if *tables.entry(table, index) == 0 {
        *tables.entry(table, index) = tables.new_table() | rights;
    }
    *tables.entry(table, index) & ADDRESS
}

/// Puts the page of memory at `phys` where the devices of a domain see the
/// address `at`. `top` is the first of the three tables of that domain.
pub fn map(tables: &mut impl Tables, top: u64, at: u64, phys: u64) {
    let middle = below(tables, top, at >> 30 & 511, READ_WRITE);
    let last = below(tables, middle, at >> 21 & 511, READ_WRITE);
    *tables.entry(last, at >> 12 & 511) = phys | READ_WRITE;
}

/// Lets a device use the page tables at `top`, as domain `domain`. Domains
/// are told apart by their number, and 0 is not used.
pub fn let_in(tables: &mut impl Tables, root: u64, function: u16, domain: u8, top: u64) {
    let (bus, number) = (function as u64 >> 8, function as u64 & 0xFF);
    // Both kinds of entries are two words long.
    let contexts = below(tables, root, 2 * bus, PRESENT);
    *tables.entry(contexts, 2 * number + 1) = (domain as u64) << 8 | THREE_LEVELS;
    *tables.entry(contexts, 2 * number) = top | PRESENT;
}

/// What the IOMMU says about itself in its two capability registers.
#[derive(Debug, PartialEq)]
pub struct Abilities {
    pub three_levels: bool,
    /// It must be told when tables in memory have changed (`RWBF`).
    pub must_be_told: bool,
    /// Memory that the firmware can protect by two registers of their own.
    pub protected_memory: bool,
    /// How many fault records it has, and where the first one is, counted
    /// from the start of the registers. A record is 16 bytes long.
    pub records: u64,
    pub first_record: u64,
    /// Where the register is that empties its address cache.
    pub empty_cache: u64,
}

impl Abilities {
    pub fn read(capability: u64, extended: u64) -> Abilities {
        Abilities {
            three_levels: capability >> 9 & 1 == 1,
            must_be_told: capability >> 4 & 1 == 1,
            protected_memory: capability >> 5 & 3 != 0,
            records: (capability >> 40 & 0xFF) + 1,
            first_record: (capability >> 24 & 0x3FF) * 16,
            empty_cache: (extended >> 8 & 0x3FF) * 16 + 8,
        }
    }
}

/// No register lies further from the start than this: both places above have
/// 10 bits and count in steps of 16 bytes, and there are at most 256 records.
pub const REGISTERS: u64 = (0x3FF + 256) * 16;

/// Something that the IOMMU refused.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fault {
    /// Who wanted it: bus in the upper byte, then 5 bits for the device and
    /// 3 for the function.
    pub function: u16,
    /// The page that it wanted, and what for.
    pub page: u64,
    pub read: bool,
    /// The number of the reason in the VT-d specification. For example 5: it
    /// may not write there; 6: it may not read there; 2: it has no domain.
    pub reason: u8,
}

/// The two words of a fault record. `None` = the record is empty.
pub fn fault(low: u64, high: u64) -> Option<Fault> {
    (high & RECORD_IS_FULL != 0).then_some(Fault {
        function: high as u16,
        page: low & !0xFFF,
        read: high >> 62 & 1 == 1,
        reason: (high >> 32) as u8,
    })
}

/// This bit of the second word says that the record is full. To write 1 to
/// it empties the record.
pub const RECORD_IS_FULL: u64 = 1 << 63;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    /// Tables in a list, at addresses that look like those of real memory.
    #[derive(Default)]
    struct List(BTreeMap<u64, [u64; 512]>);

    impl Tables for List {
        fn new_table(&mut self) -> u64 {
            let at = 0x1234_5000 + self.0.len() as u64 * 0x1000;
            self.0.insert(at, [0; 512]);
            at
        }

        fn entry(&mut self, table: u64, index: u64) -> &mut u64 {
            let table = self.0.get_mut(&table).expect("no such table");
            &mut table[index as usize]
        }
    }

    const POOL: u64 = 0x3000_0000;
    const POOL_LEN: u64 = 4 << 20;
    const DISK: u16 = 2 << 3;
    const CARD: u16 = 3 << 3;

    /// Reads the tables as the specification says that the hardware does.
    /// It shares no code with the part above. Returns the memory behind an
    /// address, or the number of the reason why it is refused.
    fn walk(list: &List, root: u64, function: u16, at: u64) -> Result<u64, u8> {
        let word = |table: u64, index: u64| list.0[&table][index as usize];
        let address = 0x000F_FFFF_FFFF_F000;
        let (low, high) = (
            word(root, (function >> 8) as u64 * 2),
            word(root, (function >> 8) as u64 * 2 + 1),
        );
        if low & 1 == 0 {
            return Err(1);
        }
        assert_eq!((low & !address & !1, high), (0, 0), "reserved bits");
        let (context, index) = (low & address, (function & 0xFF) as u64 * 2);
        let (low, high) = (word(context, index), word(context, index + 1));
        if low & 1 == 0 {
            return Err(2);
        }
        // Kind 0 (use the page tables), faults are reported, no reserved bit.
        assert_eq!(low & !address, 1);
        assert_eq!(high & 7, 1, "three levels");
        assert_eq!(high & !0xFF07, 0, "reserved bits");
        if at >> 39 != 0 {
            return Err(4);
        }
        let mut table = low & address;
        for shift in [30, 21, 12] {
            let entry = word(table, at >> shift & 511);
            if entry & 3 == 0 {
                return Err(5);
            }
            assert_eq!(entry & !address, 3, "read and write, nothing else");
            table = entry & address;
        }
        Ok(table + at % 4096)
    }

    fn two_devices() -> (List, u64) {
        let mut list = List::default();
        let root = list.new_table();
        for (function, domain, phys) in [(DISK, 1, 0x0A00_0000), (CARD, 2, 0x0A40_0000)] {
            let top = list.new_table();
            for page in (0..POOL_LEN).step_by(4096) {
                map(&mut list, top, POOL + page, phys + page);
            }
            let_in(&mut list, root, function, domain, top);
        }
        (list, root)
    }

    #[test]
    fn empty_tables_refuse_everyone() {
        let mut list = List::default();
        let root = list.new_table();
        for function in [0, DISK, CARD, 0xFFFF] {
            assert_eq!(walk(&list, root, function, POOL), Err(1));
        }
    }

    #[test]
    fn each_device_reaches_its_pool_and_nothing_else() {
        let (list, root) = two_devices();
        for (function, phys) in [(DISK, 0x0A00_0000), (CARD, 0x0A40_0000)] {
            for at in (0..POOL_LEN).step_by(4096) {
                assert_eq!(walk(&list, root, function, POOL + at), Ok(phys + at));
            }
            // Every other page of the first 4 GB, and some far away.
            for at in (0..1 << 32).step_by(4096) {
                if !(POOL..POOL + POOL_LEN).contains(&at) {
                    assert_eq!(walk(&list, root, function, at), Err(5), "{at:#x}");
                }
            }
            for bit in 32..39 {
                assert_eq!(walk(&list, root, function, POOL | 1 << bit), Err(5));
            }
            assert_eq!(walk(&list, root, function, POOL | 1 << 39), Err(4));
        }
        // Every other function of every bus is refused.
        for function in 0..=0xFFFFu16 {
            if ![DISK, CARD].contains(&function) {
                let why = if function < 0x100 { 2 } else { 1 };
                assert_eq!(walk(&list, root, function, POOL), Err(why));
            }
        }
        // Root, one context table, and for each domain 1 + 1 + 2 tables.
        assert_eq!(list.0.len(), 2 + 2 * 4);
    }

    #[test]
    fn the_domains_have_different_numbers() {
        let (list, root) = two_devices();
        let context = list.0[&root][0] & ADDRESS;
        let numbers: BTreeSet<u64> = [DISK, CARD]
            .map(|function| list.0[&context][function as usize * 2 + 1] >> 8)
            .into();
        assert_eq!(numbers, BTreeSet::from([1, 2]));
    }

    #[test]
    fn a_device_on_another_bus_gets_a_context_table_of_its_own() {
        let (mut list, root) = two_devices();
        let top = list.new_table();
        map(&mut list, top, 0x7F_FFFF_F000, 0x5000);
        let_in(&mut list, root, 0xFFFF, 3, top);
        assert_eq!(walk(&list, root, 0xFFFF, 0x7F_FFFF_F123), Ok(0x5123));
        assert_eq!(walk(&list, root, 0xFFFF, POOL), Err(5));
        assert_eq!(walk(&list, root, DISK, POOL), Ok(0x0A00_0000));
    }

    #[test]
    fn a_page_that_is_mapped_again_is_replaced() {
        let (mut list, root) = two_devices();
        let context = list.0[&root][0] & ADDRESS;
        let top = list.0[&context][CARD as usize * 2] & ADDRESS;
        map(&mut list, top, POOL, 0x7000);
        assert_eq!(walk(&list, root, CARD, POOL), Ok(0x7000));
        assert_eq!(walk(&list, root, DISK, POOL), Ok(0x0A00_0000));
    }

    #[test]
    fn the_registers_of_qemu_are_read_right() {
        // Copied from a running PC (QEMU 8.2.2, `-device intel-iommu,intremap=off`).
        assert_eq!(
            Abilities::read(0x00D2_008C_2226_0206, 0xF42),
            Abilities {
                three_levels: true,
                must_be_told: false,
                protected_memory: false,
                records: 1,
                first_record: 0x220,
                empty_cache: 0xF8,
            }
        );
    }

    #[test]
    fn each_field_of_the_capability_registers() {
        let none = Abilities::read(0, 0);
        assert!(!none.three_levels && !none.must_be_told && !none.protected_memory);
        assert_eq!(
            (none.records, none.first_record, none.empty_cache),
            (1, 0, 8)
        );
        // Bits 8 to 12 say how many levels it offers: 9 = three, 10 = four, 11 = five.
        assert!(!Abilities::read(0b11101 << 8, 0).three_levels);
        assert!(Abilities::read(1 << 9, 0).three_levels);
        assert!(Abilities::read(1 << 4, 0).must_be_told);
        assert!(Abilities::read(1 << 5, 0).protected_memory);
        assert!(Abilities::read(1 << 6, 0).protected_memory);
        // Whatever it says, no register is outside of what the kernel maps.
        let all = Abilities::read(u64::MAX, u64::MAX);
        assert_eq!(all.records, 256);
        assert!(all.first_record + all.records * 16 <= REGISTERS);
        assert!(all.empty_cache + 8 <= REGISTERS);
    }

    #[test]
    fn fault_records_are_read_right() {
        assert_eq!(fault(0x1234_5000, 0x0000_0005_0000_0018), None);
        assert_eq!(fault(0, 0), None);
        // As QEMU writes them: device 3 wanted to write.
        assert_eq!(
            fault(0x1234_5000, 1 << 63 | 5 << 32 | 0x18),
            Some(Fault {
                function: CARD,
                page: 0x1234_5000,
                read: false,
                reason: 5
            })
        );
        assert_eq!(
            fault(0x2FFF_F000, 1 << 63 | 1 << 62 | 6 << 32 | 0x10),
            Some(Fault {
                function: DISK,
                page: 0x2FFF_F000,
                read: true,
                reason: 6
            })
        );
        // Bits that belong to later versions change nothing.
        let odd = fault(0xFFFF_FFFF_FFFF_FFFF, u64::MAX).unwrap();
        assert_eq!(
            (odd.function, odd.page, odd.read, odd.reason),
            (0xFFFF, !0xFFF, true, 0xFF)
        );
    }
}
