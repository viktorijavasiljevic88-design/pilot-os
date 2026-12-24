//! Messages between floor programs (contract, section 11).
//!
//! Every message is `kind u16, zero u16, id u32`, then the fields one after
//! another without gaps. Numbers are little-endian. A `str` is a u32 length
//! and the bytes. A list is a u16 count and the items: write the count with
//! `u16`, then each item.
//!
//! `Put` builds a message. `Get` reads one and must cope with any bytes: a
//! message can come from a program that is broken or hostile. So `Get` never
//! panics. Every mistake is `None`, and a read that fails takes nothing.

use alloc::vec::Vec;

pub struct Put(Vec<u8>); // builds a message, section 11

impl Put {
    pub fn new(kind: u16, id: u32) -> Put {
        Put(Vec::new()).u16(kind).u16(0).u32(id)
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

    /// Bytes as they are, without a length: for fields of a fixed size.
    pub fn raw(self, v: &[u8]) -> Put {
        let mut put = self;
        put.0.extend_from_slice(v);
        put
    }

    /// A u32 length, then the bytes.
    pub fn str(self, v: &[u8]) -> Put {
        // No message is longer than 65,536 bytes, so a longer text is a mistake of the caller.
        let len = u32::try_from(v.len()).expect("a text of a message is too long");
        self.u32(len).raw(v)
    }

    pub fn done(self) -> Vec<u8> {
        self.0
    }
}

pub struct Get<'a>(&'a [u8]); // reads one; None on any mistake, never a panic

impl<'a> Get<'a> {
    /// Starts to read a message: gives its kind, its id, and a reader for
    /// its fields. `None` if the head is too short or its `zero` is not 0.
    pub fn open(m: &'a [u8]) -> Option<(u16, u32, Get<'a>)> {
        let mut get = Get(m);
        let kind = get.u16()?;
        if get.u16()? != 0 {
            return None;
        }
        let id = get.u32()?;
        Some((kind, id, get))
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

    /// A u32 length, then that many bytes. `None` if the length is above
    /// `most` or above what is left.
    pub fn str(&mut self, most: usize) -> Option<&'a [u8]> {
        // Read with a second reader, so that a failure takes nothing.
        let mut get = Get(self.0);
        let len = usize::try_from(get.u32()?).ok()?;
        if len > most {
            return None;
        }
        let bytes = get.raw(len)?;
        self.0 = get.0;
        Some(bytes)
    }

    pub fn end(self) -> Option<()> {
        // fails if bytes are left over
        self.0.is_empty().then_some(())
    }

    /// The next N bytes as an array.
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (bytes, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*bytes)
    }
}
