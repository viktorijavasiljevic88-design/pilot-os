//! The list of free memory that the kernel gets (section 4, step 6).
//!
//! Plain numbers, tested on an ordinary computer.

use abi::Range;

const MB: u64 = 1024 * 1024;
const PAGE: u64 = 4096;

pub struct Ram {
    pub list: [Range; 64],
    pub n: u32,
}

impl Ram {
    pub const fn new() -> Ram {
        Ram {
            list: [Range { base: 0, len: 0 }; 64],
            n: 0,
        }
    }

    /// Adds one piece of free memory. Only whole pages above 1 MB count: the
    /// first megabyte of a PC is full of old special places.
    pub fn add(&mut self, base: u64, len: u64) {
        let end = base.saturating_add(len) / PAGE * PAGE;
        let Some(base) = base.max(MB).checked_next_multiple_of(PAGE) else {
            return;
        };
        if end <= base {
            return;
        }
        let len = end - base;
        let used = &mut self.list[..self.n as usize];
        // A piece that goes on where the last one ended makes that one longer.
        if let Some(last) = used.last_mut()
            && last.base + last.len == base
        {
            last.len += len;
        } else if used.len() < 64 {
            self.list[used.len()] = Range { base, len };
            self.n += 1;
        } else if let Some(smallest) = used.iter_mut().min_by_key(|r| r.len)
            && smallest.len < len
        {
            // The list is full: keep the bigger pieces.
            *smallest = Range { base, len };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pieces(ram: &Ram) -> Vec<(u64, u64)> {
        ram.list[..ram.n as usize]
            .iter()
            .map(|r| (r.base, r.len))
            .collect()
    }

    #[test]
    fn nothing_below_one_megabyte() {
        let mut ram = Ram::new();
        ram.add(0, 0xA0000);
        assert_eq!(ram.n, 0);
        ram.add(0x80000, 2 * MB);
        assert_eq!(pieces(&ram), [(MB, MB + 0x80000)]);
    }

    #[test]
    fn only_whole_pages() {
        let mut ram = Ram::new();
        ram.add(2 * MB + 1, 3 * PAGE);
        assert_eq!(pieces(&ram), [(2 * MB + PAGE, 2 * PAGE)]);
        ram.add(8 * MB + 1, PAGE);
        ram.add(u64::MAX - 10, 100);
        assert_eq!(ram.n, 1);
    }

    #[test]
    fn neighbours_become_one_piece() {
        let mut ram = Ram::new();
        ram.add(2 * MB, MB);
        ram.add(3 * MB, MB);
        ram.add(5 * MB, MB);
        assert_eq!(pieces(&ram), [(2 * MB, 2 * MB), (5 * MB, MB)]);
    }

    #[test]
    fn a_full_list_keeps_the_bigger_pieces() {
        let mut ram = Ram::new();
        for i in 0..64 {
            ram.add((2 + 4 * i) * MB, if i == 7 { PAGE } else { MB });
        }
        assert_eq!(ram.n, 64);
        ram.add(1000 * MB, PAGE); // not bigger than the smallest: dropped
        assert!(pieces(&ram).iter().all(|p| p.0 != 1000 * MB));
        ram.add(2000 * MB, 8 * MB);
        assert_eq!(ram.n, 64);
        assert!(pieces(&ram).contains(&(2000 * MB, 8 * MB)));
        assert!(pieces(&ram).iter().all(|p| p.1 >= MB));
    }
}
