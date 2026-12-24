//! Messages on the wire between the door and a world (contract, section 11).
//!
//! Every message is `kind u16, zero u16, id u32`, then the fields one after
//! another without gaps. Numbers are little-endian. A `str` is a u32 length
//! and the bytes. A list is a u16 count and the items.
//!
//! `Put` builds a message. `Get` reads one. A world is root's own, so its
//! messages can hold anything: `Get` never panics, and every mistake is `None`.

pub struct Put(Vec<u8>);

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

    /// Bytes as they are, without a length.
    pub fn raw(mut self, v: &[u8]) -> Put {
        self.0.extend_from_slice(v);
        self
    }

    /// A u32 length, then the bytes.
    pub fn str(self, v: &[u8]) -> Put {
        self.u32(v.len() as u32).raw(v)
    }

    pub fn done(self) -> Vec<u8> {
        self.0
    }
}

pub struct Get<'a>(&'a [u8]);

impl<'a> Get<'a> {
    /// Starts to read a message: its kind, its id, and a reader for its
    /// fields. `None` if the head is too short or its `zero` is not 0.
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

    pub fn raw(&mut self, n: usize) -> Option<&'a [u8]> {
        let (bytes, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(bytes)
    }

    /// A u32 length, then that many bytes. `None` if the length is above
    /// `most` or above what is left; then nothing was taken.
    pub fn str(&mut self, most: usize) -> Option<&'a [u8]> {
        let mut get = Get(self.0);
        let len = usize::try_from(get.u32()?).ok()?;
        if len > most {
            return None;
        }
        let bytes = get.raw(len)?;
        self.0 = get.0;
        Some(bytes)
    }

    /// Fails if bytes are left over.
    pub fn end(self) -> Option<()> {
        self.0.is_empty().then_some(())
    }

    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (bytes, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_comes_back_as_it_was_built() {
        let m = Put::new(0x0282, 65_536 + 7)
            .u8(1)
            .u32(0xFFFF_FFF9)
            .u32(0)
            .u64(111)
            .str(b"top 117614\n")
            .done();
        let (kind, id, mut get) = Get::open(&m).unwrap();
        assert_eq!((kind, id), (0x0282, 65_543));
        assert_eq!(get.u8(), Some(1));
        assert_eq!(get.u32().map(|v| v as i32), Some(-7));
        assert_eq!(get.u32(), Some(0));
        assert_eq!(get.u64(), Some(111));
        assert_eq!(get.str(100), Some(&b"top 117614\n"[..]));
        assert_eq!(get.end(), Some(()));
    }

    #[test]
    fn mistakes_are_none_and_take_nothing() {
        assert!(Get::open(&[1, 2, 3]).is_none());
        assert!(
            Get::open(&[1, 2, 1, 0, 0, 0, 0, 0]).is_none(),
            "the zero field must be 0"
        );
        let m = Put::new(1, 2).str(b"abc").done();
        let (_, _, mut get) = Get::open(&m).unwrap();
        assert_eq!(get.str(2), None, "longer than allowed");
        assert_eq!(
            get.str(3),
            Some(&b"abc"[..]),
            "the failed read took nothing"
        );
        assert_eq!(get.u8(), None);
        let (_, _, get) = Get::open(&m).unwrap();
        assert_eq!(get.end(), None, "bytes are left over");
        // A length that points past the end.
        let m = Put::new(1, 2).u32(1000).raw(b"xy").done();
        let (_, _, mut get) = Get::open(&m).unwrap();
        assert_eq!(get.str(usize::MAX), None);
    }
}
