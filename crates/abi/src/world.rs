//! Section 8: what the kernel, a world kernel, history and the image tool
//! share about a world.

use core::mem::{align_of, offset_of, size_of};

pub const WBASE: u64 = 0x4000_0000;           // where the world kernel sees page 0 of its world
pub const USER_TOP: u64 = 0x7FFF_FFFF_F000;   // first address a Linux program cannot use
pub const MAX_SPACES: u32 = 256;
pub const MAP_MAX: usize = 256;
#[repr(C, align(16))] #[derive(Clone, Copy)]
pub struct WorldRegs {             // the registers of a world's one context
    pub gpr: [u64; 16],            // rax rbx rcx rdx rsi rdi rbp rsp r8 .. r15
    pub rip: u64, pub rflags: u64, pub fs_base: u64, pub gs_base: u64,
    pub fx: [u8; 512],             // as written by FXSAVE64
}
#[repr(C, align(1024))]
pub struct Frame {                 // the registers of one Linux thread, kept in world memory
    pub gpr: [u64; 16],            //   0  same order
    pub rip: u64, pub rflags: u64, pub fs_base: u64, pub gs_base: u64,
    pub reason: u64,               // 160  the kernel writes these four when ENTER comes back
    pub vector: u64,               // 168
    pub error: u64,                // 176
    pub addr: u64,                 // 184  the address that faulted
    pub zero: [u64; 40],
    pub fx: [u8; 512],             // 512
}
#[repr(C)] #[derive(Clone, Copy)]
pub struct MapEntry { pub vaddr: u64, pub wpage: u32, pub rights: u32 }   // 1 = write, 2 = run, reading always
#[repr(C)] #[derive(Default)]
pub struct WorldLook { pub state: u32, pub vector: u32, pub error: u64, pub addr: u64, pub rip: u64 }
#[repr(C)]
pub struct WorldInfo {             // start of world page 0
    pub magic: [u8; 8],            // "PILOTWLD"
    pub abi: u32, pub pages: u32,
    pub epoch: u64,                // a new number each time memory was put back
    pub moment: u32,               // which moment that was
    pub wire: u32,                 // this world's wire to the door
    pub seed: u64, pub seed_len: u64,   // byte offset and length of the first files
    pub name: [u8; 32],
}
#[repr(C)]
pub struct SeedHead { pub count: u32, pub strings: u32, pub strings_len: u32, pub zero: u32 }
#[repr(C)]
pub struct SeedEntry {             // follows SeedHead; offsets count from SeedHead
    pub kind: u16, pub mode: u16,  // 1 folder, 2 file, 3 link
    pub path: u32, pub path_len: u32, pub link: u32, pub link_len: u32,
    pub data_page: u32, pub data_len: u64,   // file bytes start at this world page
}

// The block above is the code of section 8, word for word. What follows are
// the other numbers of that section, which the contract gives in comments and
// in its text.
pub const WORLD_MAGIC: [u8; 8] = *b"PILOTWLD";
pub const MAP_WRITE: u32 = 1;  pub const MAP_RUN: u32 = 2;   // `MapEntry.rights`
pub const SEED_FOLDER: u16 = 1; pub const SEED_FILE: u16 = 2; pub const SEED_LINK: u16 = 3;   // `SeedEntry.kind`
pub const WORLDSYS_PAGE: u32 = 256;           // 8.1: the world kernel is linked at 4010_0000, world page 256
pub const WORLD_STACK: u64 = 256 * 1024;      // 8.1: its stack inside the image
pub const FCW_START: u16 = 0x37F;             // 8.1: registers of moment 0
pub const MXCSR_START: u32 = 0x1F80;

// The compiler checks the layout, and the offsets that the contract states.
const _: () = {
    assert!(size_of::<WorldRegs>() == 672 && align_of::<WorldRegs>() == 16);
    assert!(offset_of!(WorldRegs, rip) == 128);
    assert!(offset_of!(WorldRegs, fx) == 160);   // FXSAVE64 needs 16-byte alignment
    assert!(size_of::<Frame>() == 1024 && align_of::<Frame>() == 1024);
    assert!(offset_of!(Frame, gpr) == 0);
    assert!(offset_of!(Frame, rip) == 128);
    assert!(offset_of!(Frame, reason) == 160);
    assert!(offset_of!(Frame, vector) == 168);
    assert!(offset_of!(Frame, error) == 176);
    assert!(offset_of!(Frame, addr) == 184);
    assert!(offset_of!(Frame, zero) == 192);
    assert!(offset_of!(Frame, fx) == 512);
    assert!(size_of::<MapEntry>() == 16);
    assert!(size_of::<WorldLook>() == 32);
    assert!(size_of::<WorldInfo>() == 80);
    assert!(offset_of!(WorldInfo, epoch) == 16);
    assert!(offset_of!(WorldInfo, seed) == 32);
    assert!(offset_of!(WorldInfo, name) == 48);
    assert!(size_of::<SeedHead>() == 16);
    assert!(size_of::<SeedEntry>() == 32);
    assert!(offset_of!(SeedEntry, data_page) == 20);
    assert!(offset_of!(SeedEntry, data_len) == 24);
    assert!(WBASE + WORLDSYS_PAGE as u64 * 4096 == 0x4010_0000);
};
