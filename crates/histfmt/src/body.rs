//! The fields of a record body (9.2): numbers are little-endian, a `str` is a
//! u32 length and the bytes, a `list` is a u16 count and the items. The same
//! rules as for the messages of section 11, and the same names as in `rt`.

use abi::Ref;
use alloc::vec::Vec;

/// Builds the body of a record.
#[derive(Default)]
pub struct Put(Vec<u8>);

impl Put {
    pub fn new() -> Put {
        Put::default()
    }

    /// Bytes as they are, without a length: for fields of a fixed size.
    pub fn raw(mut self, v: &[u8]) -> Put {
        self.0.extend_from_slice(v);
        self
    }

    pub fn u8(self, v: u8) -> Put {
        self.raw(&[v])
    }

    pub fn u16(self, v: u16) -> Put {
        self.raw(&v.to_le_bytes())
    }

    pub fn u32(self, v: u32) -> Put {
        self.raw(&v.to_le_bytes())
    }

    pub fn u64(self, v: u64) -> Put {
        self.raw(&v.to_le_bytes())
    }

    /// A u32 length, then the bytes. (A group of 4 GB is refused long before the length could overflow.)
    pub fn str(self, v: &[u8]) -> Put {
        self.u32(v.len() as u32).raw(v)
    }

    pub fn reference(self, v: &Ref) -> Put {
        self.u64(v.block).raw(&v.sum)
    }

    pub fn done(self) -> Vec<u8> {
        self.0
    }
}

/// Reads fields one after another. Bytes from a disk can be anything, so
/// every mistake is `None`, never a panic.
pub struct Get<'a>(pub &'a [u8]);

impl<'a> Get<'a> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (bytes, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*bytes)
    }

    pub fn u8(&mut self) -> Option<u8> {
        self.take().map(u8::from_le_bytes)
    }

    pub fn u16(&mut self) -> Option<u16> {
        self.take().map(u16::from_le_bytes)
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }

    pub fn u64(&mut self) -> Option<u64> {
        self.take().map(u64::from_le_bytes)
    }

    /// The next `n` bytes as they are.
    pub fn raw(&mut self, n: usize) -> Option<&'a [u8]> {
        let (bytes, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(bytes)
    }

    pub fn str(&mut self) -> Option<&'a [u8]> {
        let len = self.u32()?;
        self.raw(len as usize)
    }

    /// A block 0 means "all zero" (9.1). Its sum says nothing, so it reads as zero.
    pub fn reference(&mut self) -> Option<Ref> {
        let (block, sum) = (self.u64()?, self.take()?);
        let sum = if block == 0 { [0; 24] } else { sum };
        Some(Ref { block, sum })
    }

    /// `None` if bytes are left over.
    pub fn end(self) -> Option<()> {
        self.0.is_empty().then_some(())
    }
}
