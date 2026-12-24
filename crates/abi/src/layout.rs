//! Section 5: where things lie in memory.
//!
//! The boot program, the kernel, `rt` and the build tool must all use the
//! same addresses, so they are written down once, here.

use crate::calls::WORLDS;

// 5.1 Kernel half, the same in every address space, closed to ring 3.
/// All RAM in 2 MB pages (the direct map).
pub const DIRECT_MAP: u64 = 0xFFFF_8000_0000_0000;
/// Registers of APIC, I/O APIC, IOMMU and the MSI-X tables; the framebuffer.
pub const KERNEL_IO: u64 = 0xFFFF_FF00_0000_0000;
/// Kernel code, constants and data. Also the BASE the kernel is linked at.
pub const KERNEL_BASE: u64 = 0xFFFF_FFFF_8000_0000;
/// Kernel stack and the four emergency stacks, each with an empty page below.
pub const KERNEL_STACKS: u64 = 0xFFFF_FFFF_C000_0000;
pub const KERNEL_STACK_LEN: u64 = 32 * 1024;
pub const EMERGENCY_STACK_LEN: u64 = 16 * 1024;

// 5.2 Floor program.
/// Its file: code, constants, data. Also the BASE floor programs are linked at.
pub const FLOOR_BASE: u64 = 0x0040_0000;
/// The heap. Its size comes from the table in section 3.
pub const HEAP: u64 = 0x1000_0000;
/// The stack ends here and grows down. An empty page lies below it.
pub const STACK_TOP: u64 = 0x2000_0000;
/// One read-only page with the `StartInfo`.
pub const START_INFO: u64 = 0x2FFF_0000;
/// Device pool of history and net. The device uses the same addresses.
pub const POOL: u64 = 0x3000_0000;
pub const POOL_LEN: u64 = 4 * 1024 * 1024;
/// Registers of the program's device (history, net).
pub const DEVICE: u64 = 0x4000_0000;
/// The framebuffer (screen).
pub const FRAMEBUFFER: u64 = 0x5000_0000;
/// All memory of world 0 and of world 1, as history sees it.
pub const WORLD_VIEW: [u64; WORLDS as usize] = [0x0100_0000_0000, 0x0200_0000_0000];

// 5.3 and 5.4 are in `world.rs`: `WBASE` and `USER_TOP`.
