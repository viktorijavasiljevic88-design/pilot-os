//! The boot program, `\EFI\BOOT\BOOTX64.EFI` (contract, section 4, "Boot program").
//!
//! One file with the kernel and the floor programs inside. The firmware of
//! the PC starts it. It checks the PC, sets the screen mode, reads where the
//! IOMMU and the keyboard interrupt are, counts the start, loads the kernel,
//! sends the firmware away, builds the kernel half of the page tables, and
//! jumps to the kernel with a `BootInfo` in rdi. The steps are in `start.rs`,
//! in the order of the contract.
//!
//! What the kernel finds when it starts (section 4, "The kernel starts"; the
//! two sides are written together):
//! - rdi is the address of the `BootInfo` in the direct map, so that it stays
//!   good when the kernel removes the 1:1 map;
//! - rsp is the top of the kernel stack of section 5.1, with a return
//!   address of 0 on it;
//! - the page tables hold the direct map of all RAM, the kernel file with
//!   the rights of its parts, the five stacks with an empty page below each,
//!   an empty table for `abi::layout::KERNEL_IO`, and a 1:1 map of the first
//!   4 GB that the kernel removes;
//! - interrupts are off, and the firmware's own tables for segments and
//!   interrupts are still loaded.
//!
//! How the files get inside: tools/build.py builds the kernel and the floor
//! programs first and names each file in an environment variable
//! (`PILOT_KERNEL`, `PILOT_SCREEN`, ...). A program that is not built yet is
//! an empty file and becomes `Range { base: 0, len: 0 }`.
//!
//! The parts that only work with bytes and numbers (`acpi`, `elf`, `ram`,
//! `tables`) are tested on an ordinary computer with `cargo test -p boot`.
#![cfg_attr(target_os = "uefi", no_std, no_main)]
// On an ordinary computer only the tests use these parts.
#![cfg_attr(not(target_os = "uefi"), allow(dead_code))]

mod acpi;
mod elf;
mod ram;
#[cfg(target_os = "uefi")]
mod start;
mod tables;

#[cfg(not(target_os = "uefi"))]
fn main() {}
