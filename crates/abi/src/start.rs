//! Section 4: what the boot program gives to the kernel, and what the kernel
//! gives to each floor program.

use crate::calls::WORLDS;
use core::mem::{offset_of, size_of};

#[repr(C)] #[derive(Clone, Copy)]
pub struct Range { pub base: u64, pub len: u64 }
#[repr(C)]
pub struct BootInfo {              // boot program to kernel
    pub magic: [u8; 8],            // "PILOTBOO"
    pub abi: u32, pub n_ram: u32,
    pub ram: [Range; 64],          // free memory, whole pages
    pub kernel: Range,             // where the kernel image lies
    pub programs: [Range; 6],      // ELF files: screen, history, door, sender, net, port
    pub fb: u64, pub fb_width: u32, pub fb_height: u32, pub fb_stride: u32, pub fb_format: u32,
    pub iommu: u64, pub ioapic: u64, pub kbd_pin: u32, pub kbd_flags: u32,
    pub world_pages: [u32; WORLDS as usize],
    pub starts: u64, pub floor_sum: [u8; 32], pub key: [u8; 32],
}
#[repr(C)]
pub struct StartInfo {             // kernel to each floor program, one read-only page
    pub magic: [u8; 8],            // "PILOTSTA"
    pub abi: u32, pub me: u32,     // me = program number
    pub heap: u64, pub heap_len: u64,
    pub dma: u64, pub dma_len: u64,                 // history and net only
    pub fb: u64, pub fb_width: u32, pub fb_height: u32, pub fb_stride: u32, pub fb_format: u32,  // screen only
    pub dev_common: u64, pub dev_notify: u64, pub dev_isr: u64, pub dev_cfg: u64, pub dev_notify_mul: u32, pub zero: u32,
    pub world_base: [u64; WORLDS as usize], pub world_pages: [u32; WORLDS as usize],   // world_base: history only
    pub starts: u64,               // how often this PC has started
    pub floor_sum: [u8; 32],       // SHA-256 of kernel and programs
    pub key: [u8; 32],             // machine key; zero except for screen and senders
}

// What the comments above say in words, as numbers.
pub const BOOT_MAGIC: [u8; 8] = *b"PILOTBOO";
pub const START_MAGIC: [u8; 8] = *b"PILOTSTA";
/// The six files of `BootInfo.programs`, in their order. The four senders share one file.
pub const PROGRAM_FILES: [&str; 6] = ["screen", "history", "door", "sender", "net", "port"];

// Section 4, below its code: `abi` is 1 in BootInfo, StartInfo and WorldInfo. The kernel, each floor program
// and the world kernel check their own one and stop at another number. The floor never reads WorldInfo's.
pub const ABI: u32 = 1;

// Section 4, below its code: `fb_format` is UEFI's number for the layout of a
// point, and `fb_stride` counts the points of one line (a point is 4 bytes).
pub const FB_RGB: u32 = 0;   // bytes of a point in memory: red, green, blue, unused
pub const FB_BGR: u32 = 1;   // bytes of a point in memory: blue, green, red, unused

// The compiler checks the layout. Neither structure has a gap between fields.
// The sizes and offsets are those of two worlds: they belong to ABI 1.
const _: () = {
    assert!(size_of::<Range>() == 16);
    assert!(size_of::<BootInfo>() == 1280);
    assert!(offset_of!(BootInfo, ram) == 16);
    assert!(offset_of!(BootInfo, kernel) == 1040);
    assert!(offset_of!(BootInfo, programs) == 1056);
    assert!(offset_of!(BootInfo, fb) == 1152);
    assert!(offset_of!(BootInfo, iommu) == 1176);
    assert!(offset_of!(BootInfo, world_pages) == 1200);
    assert!(offset_of!(BootInfo, starts) == 1208);
    assert!(offset_of!(BootInfo, key) == 1248);
    assert!(size_of::<StartInfo>() == 208);
    assert!(size_of::<StartInfo>() <= 4096);   // "one read-only page"
    assert!(offset_of!(StartInfo, heap) == 16);
    assert!(offset_of!(StartInfo, dma) == 32);
    assert!(offset_of!(StartInfo, fb) == 48);
    assert!(offset_of!(StartInfo, dev_common) == 72);
    assert!(offset_of!(StartInfo, world_base) == 112);
    assert!(offset_of!(StartInfo, starts) == 136);
    assert!(offset_of!(StartInfo, floor_sum) == 144);
    assert!(offset_of!(StartInfo, key) == 176);
};
