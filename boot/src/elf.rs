//! Reading the kernel file (ELF), so that it can be put into memory.
//!
//! Plain bytes in, plain numbers out: tested on an ordinary computer. A file
//! that is cut off or wrong gives `None`, never a panic and never a part that
//! reaches outside the file.

/// One part of the file that goes into memory.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Part {
    /// Where it lies in memory, and how long it is there.
    pub addr: u64,
    pub len: u64,
    /// Where its bytes lie in the file. The rest of `len` is zero.
    pub offset: usize,
    pub file_len: usize,
    pub write: bool,
    pub run: bool,
}

pub struct Elf<'a> {
    pub entry: u64,
    file: &'a [u8],
    table: usize,
    count: usize,
}

const PART_HEAD: usize = 56;

fn field<const N: usize>(file: &[u8], at: usize) -> Option<[u8; N]> {
    file.get(at..at.checked_add(N)?)?.try_into().ok()
}

impl<'a> Elf<'a> {
    /// Checks the file: 64-bit, x86-64, linked at a fixed address, and every
    /// part starts at a page and lies inside the file.
    pub fn open(file: &'a [u8]) -> Option<Elf<'a>> {
        let fixed_x86_64 = field(file, 16)? == [2, 0, 62, 0];
        if field(file, 0)? != *b"\x7fELF\x02\x01" || !fixed_x86_64 {
            return None;
        }
        let elf = Elf {
            entry: u64::from_le_bytes(field(file, 24)?),
            file,
            table: usize::try_from(u64::from_le_bytes(field(file, 32)?)).ok()?,
            count: u16::from_le_bytes(field(file, 56)?) as usize,
        };
        if u16::from_le_bytes(field(file, 54)?) as usize != PART_HEAD {
            return None;
        }
        for i in 0..elf.count {
            elf.part(i)?;
        }
        Some(elf)
    }

    /// Part `i` of the table. `Some(None)` for an entry that is not loaded.
    fn part(&self, i: usize) -> Option<Option<Part>> {
        let at = self.table.checked_add(i.checked_mul(PART_HEAD)?)?;
        let head: [u8; PART_HEAD] = field(self.file, at)?;
        let word = |n: usize| u64::from_le_bytes(head[n..n + 8].try_into().unwrap());
        let (kind, flags) = (word(0) as u32, (word(0) >> 32) as u32);
        let (offset, addr, file_len, len) = (word(8), word(16), word(32), word(40));
        const LOAD: u32 = 1;
        if kind != LOAD || len == 0 {
            return Some(None);
        }
        let inside = offset.checked_add(file_len)? <= self.file.len() as u64;
        if !inside || file_len > len || addr % 4096 != 0 || addr.checked_add(len).is_none() {
            return None;
        }
        Some(Some(Part {
            addr,
            len,
            offset: offset as usize,
            file_len: file_len as usize,
            write: flags & 2 != 0,
            run: flags & 1 != 0,
        }))
    }

    pub fn parts(&self) -> impl Iterator<Item = Part> + '_ {
        (0..self.count).filter_map(|i| self.part(i).flatten())
    }

    /// The bytes of a part that are in the file.
    pub fn bytes(&self, part: &Part) -> &'a [u8] {
        &self.file[part.offset..part.offset + part.file_len]
    }

    /// First and last address of all parts, the last one rounded up to a page.
    pub fn span(&self) -> Option<(u64, u64)> {
        let start = self.parts().map(|p| p.addr).min()?;
        let end = self.parts().map(|p| p.addr + p.len).max()?;
        Some((start, end.checked_next_multiple_of(4096)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small file with code, constants and data, as the linker script makes it.
    fn file() -> Vec<u8> {
        let mut f = vec![0u8; 64 + 3 * PART_HEAD];
        f[..6].copy_from_slice(b"\x7fELF\x02\x01");
        f[16..20].copy_from_slice(&[2, 0, 62, 0]);
        f[24..32].copy_from_slice(&0xFFFF_FFFF_8000_0010u64.to_le_bytes());
        f[32..40].copy_from_slice(&64u64.to_le_bytes());
        f[54..56].copy_from_slice(&(PART_HEAD as u16).to_le_bytes());
        f[56..58].copy_from_slice(&3u16.to_le_bytes());
        f.resize(0x1000, 0);
        let parts = [
            (5u32, 0x100u64, 0x100u64),
            (4, 0x80, 0x80),
            (6, 0x40, 0x3000),
        ];
        for (i, (flags, file_len, len)) in parts.into_iter().enumerate() {
            let at = 64 + i * PART_HEAD;
            let addr = 0xFFFF_FFFF_8000_0000u64 + i as u64 * 0x1000;
            f[at..at + 4].copy_from_slice(&1u32.to_le_bytes());
            f[at + 4..at + 8].copy_from_slice(&flags.to_le_bytes());
            let offset = f.len() as u64;
            f[at + 8..at + 16].copy_from_slice(&offset.to_le_bytes());
            f[at + 16..at + 24].copy_from_slice(&addr.to_le_bytes());
            f[at + 32..at + 40].copy_from_slice(&file_len.to_le_bytes());
            f[at + 40..at + 48].copy_from_slice(&len.to_le_bytes());
            f.extend(std::iter::repeat_n(i as u8 + 1, file_len as usize));
        }
        f
    }

    #[test]
    fn reads_the_three_parts() {
        let f = file();
        let elf = Elf::open(&f).unwrap();
        assert_eq!(elf.entry, 0xFFFF_FFFF_8000_0010);
        let parts: Vec<Part> = elf.parts().collect();
        assert_eq!(parts.len(), 3);
        assert!(parts[0].run && !parts[0].write);
        assert!(!parts[1].run && !parts[1].write);
        assert!(!parts[2].run && parts[2].write);
        assert_eq!(elf.bytes(&parts[1]), &[2u8; 0x80][..]);
        assert_eq!(
            (parts[2].addr, parts[2].len),
            (0xFFFF_FFFF_8000_2000, 0x3000)
        );
        assert_eq!(
            elf.span(),
            Some((0xFFFF_FFFF_8000_0000, 0xFFFF_FFFF_8000_5000))
        );
    }

    #[test]
    fn a_cut_file_is_refused_and_never_panics() {
        let f = file();
        for cut in 0..f.len() {
            assert!(Elf::open(&f[..cut]).is_none(), "cut at {cut}");
        }
    }

    #[test]
    fn wrong_files_are_refused() {
        let good = file();
        let change = |at: usize, to: &[u8]| {
            let mut f = good.clone();
            f[at..at + to.len()].copy_from_slice(to);
            Elf::open(&f).is_none()
        };
        assert!(change(0, b"MZ"));
        assert!(change(16, &[3])); // can be moved: not linked at a fixed address
        assert!(change(18, &[3])); // another processor
        assert!(change(64 + 16, &[1])); // a part that does not start at a page
        assert!(change(64 + 8, &u64::MAX.to_le_bytes())); // bytes outside the file
        assert!(change(64 + 32, &0x200u64.to_le_bytes())); // more bytes in the file than in memory
        assert!(change(64 + 40, &u64::MAX.to_le_bytes())); // wraps round the end of memory
        assert!(!change(64 + 4, &[7])); // rights are not this module's rule
    }
}
