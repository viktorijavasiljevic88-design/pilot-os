//! The memory of a fake world. A page is not kept as bytes but as one number,
//! from which its bytes are made. So a world of 40,000 pages costs little,
//! and two pages are compared with one look.

use histfmt::Pages;
use std::rc::Rc;

pub type Block = [u8; 4096];
/// The numbers of the pages below one leaf of the tree.
pub type Leaf = [u64; 128];
/// The place in page 0 where history writes: epoch u64 and moment u32 (section 8, `WorldInfo`).
pub const OWN: std::ops::Range<usize> = 16..28;

/// The bytes of the page with this number. 0 is the page that is all zero.
pub fn page(number: u64) -> Block {
    let mut bytes = [0; 4096];
    if number != 0 {
        let mut x = number;
        for word in bytes.chunks_exact_mut(8) {
            word.copy_from_slice(&x.to_le_bytes());
            x = (x ^ (x >> 29))
                .wrapping_mul(0xBF58_476D_1CE4_E5B9)
                .wrapping_add(number);
        }
    }
    bytes
}

/// Which page is this? Its number, and the bytes at `OWN` if they are not
/// those of the number. None if these are the bytes of no page.
pub fn number_of(bytes: &Block) -> Option<(u64, Option<[u8; 12]>)> {
    let number = u64::from_le_bytes(bytes[..8].try_into().ok()?);
    let real = page(number);
    if real == *bytes {
        return Some((number, None));
    }
    let same = real[..OWN.start] == bytes[..OWN.start] && real[OWN.end..] == bytes[OWN.end..];
    same.then(|| (number, bytes[OWN].try_into().ok()))
}

/// All pages of a world at one moment. Copies share what is equal.
#[derive(Clone, PartialEq)]
pub struct Image {
    pub pages: u32,
    pub leaves: Vec<Rc<Leaf>>,
    /// The bytes at `OWN` in page 0.
    pub own: [u8; 12],
}

impl Image {
    pub fn new(pages: u32) -> Image {
        let leaf = Rc::new([0; 128]);
        Image {
            pages,
            leaves: vec![leaf; pages.div_ceil(128) as usize],
            own: [0; 12],
        }
    }

    pub fn get(&self, page: u32) -> u64 {
        self.leaves[page as usize / 128][page as usize % 128]
    }

    pub fn set(&mut self, page: u32, number: u64) {
        Rc::make_mut(&mut self.leaves[page as usize / 128])[page as usize % 128] = number;
    }

    pub fn bytes(&self, at: u32) -> Block {
        let mut bytes = page(self.get(at));
        if at == 0 {
            bytes[OWN].copy_from_slice(&self.own);
        }
        bytes
    }

    /// The first page that is not the same, and how many there are.
    pub fn differs(&self, other: &Image) -> Option<(u32, u32)> {
        let mut found: Option<(u32, u32)> = None;
        for (i, (a, b)) in self.leaves.iter().zip(&other.leaves).enumerate() {
            if Rc::ptr_eq(a, b) && i != 0 {
                continue;
            }
            for (at, (a, b)) in a.iter().zip(b.iter()).enumerate() {
                if a != b || (i == 0 && at == 0 && self.own != other.own) {
                    let page = (i * 128 + at) as u32;
                    found = Some(found.map_or((page, 1), |(first, n)| (first, n + 1)));
                }
            }
        }
        found
    }
}

/// The memory of a running world: what is in it, and which pages were written since `take`.
pub struct Memory {
    pub image: Image,
    pub written: Vec<u64>,
    /// History wrote bytes that no world ever had.
    pub strange: Option<u32>,
}

impl Memory {
    pub fn new(pages: u32) -> Memory {
        Memory {
            image: Image::new(pages),
            written: vec![0; pages.div_ceil(64) as usize],
            strange: None,
        }
    }

    /// The world writes a page.
    pub fn store(&mut self, page: u32, number: u64) {
        self.image.set(page, number);
        self.written[page as usize / 64] |= 1 << (page % 64);
    }

    /// TAKE: which pages were written since the last time (section 7).
    pub fn take(&mut self) -> Vec<u64> {
        let words = self.written.len();
        std::mem::replace(&mut self.written, vec![0; words])
    }
}

impl Pages for Memory {
    fn count(&self) -> u32 {
        self.image.pages
    }

    fn read(&self, page: u32, to: &mut Block) {
        *to = self.image.bytes(page);
    }

    fn write(&mut self, page: u32, from: &Block) {
        match number_of(from) {
            Some((number, None)) => {
                self.image.set(page, number);
                if page == 0 {
                    self.image.own.copy_from_slice(&from[OWN]);
                }
            }
            Some((number, Some(own))) if page == 0 => {
                self.image.set(0, number);
                self.image.own = own;
            }
            _ => self.strange = self.strange.or(Some(page)),
        }
    }
}
