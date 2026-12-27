//! The kernel calls as functions (contract, sections 7 and 14.2).
//!
//! `syscall` with the number in rax and the arguments in rdi, rsi, rdx. The
//! result is in rax, a second one in rdx. An error is a negative rax.

use abi::layout::START_INFO;
use abi::{
    BAD, BIG, LOOK, MSG_MAX, RANDOM, RANDOM_MAX, RECV, SAY, SAY_MAX, SEND, StartInfo, TIME, WAIT,
    WorldLook,
};
use alloc::vec::Vec;
use core::arch::asm;

/// One kernel call, as it is: gives rax and rdx. The functions below are
/// built on it. A program uses it directly for the calls that belong to it
/// alone: GO and KEY (screen), RESET (door),
/// PAUSE, TAKE, PUT and RUN (history).
///
/// # Safety
/// The kernel reads and writes the memory that the arguments name. The
/// caller must give pointers and lengths that are right for the call.
pub unsafe fn call(number: u64, a: u64, b: u64, c: u64) -> (u64, u64) {
    let (rax, rdx): (u64, u64);
    // SAFETY: `syscall` enters the kernel. It loses rcx and r11 and keeps
    // every other register (section 7). The stack is not touched.
    unsafe {
        asm!("syscall",
            inlateout("rax") number => rax, in("rdi") a, in("rsi") b, inlateout("rdx") c => rdx,
            lateout("rcx") _, lateout("r11") _, options(nostack));
    }
    (rax, rdx)
}

/// Puts a message of 1 to 65,536 bytes into a wire: all of it or nothing.
/// Errors: BAD, NO (not your wire), FULL.
pub fn send(wire: u32, m: &[u8]) -> Result<(), i64> {
    // SAFETY: the kernel only reads the bytes of `m`.
    let (result, _) = unsafe { call(SEND, wire as u64, m.as_ptr() as u64, m.len() as u64) };
    if result == 0 {
        Ok(())
    } else {
        Err(result as i64)
    }
}

/// Takes the oldest message out of a wire into `to`, which is emptied first.
/// Errors: BAD, NO, EMPTY. Keep one `to` for many calls: then it grows once
/// and the kernel is asked once per message.
pub fn recv(wire: u32, to: &mut Vec<u8>) -> Result<(), i64> {
    to.clear();
    if to.capacity() == 0 {
        to.reserve(1024);
    }
    // One more try if the message is bigger than the room: BIG leaves the
    // message in the wire and says how long it is.
    for _ in 0..2 {
        // SAFETY: the kernel writes at most `capacity` bytes into the room
        // that belongs to `to`.
        let (result, needed) = unsafe {
            call(
                RECV,
                wire as u64,
                to.as_mut_ptr() as u64,
                to.capacity() as u64,
            )
        };
        let result = result as i64;
        if result >= 0 {
            if result as usize > to.capacity() {
                return Err(BAD);
            }
            // SAFETY: the kernel has filled this many bytes, and they fit.
            unsafe { to.set_len(result as usize) };
            return Ok(());
        }
        if result != BIG || needed as usize > MSG_MAX {
            return Err(result);
        }
        to.reserve(needed as usize);
    }
    Err(BIG)
}

/// Sleeps until an event in `mask` is true or the time `until` has come (`abi::NO_LIMIT` =
/// no limit). Gives the chosen events that are true: 0 if the time came and `UNTIL` was not chosen.
pub fn wait(mask: u64, until: u64) -> u64 {
    // SAFETY: the call touches no memory.
    unsafe { call(WAIT, mask, until, 0).0 }
}

/// The time in nanoseconds: since the start (for `wait`), and since 1970 (to store or send).
pub fn now() -> (u64, u64) {
    // since start, since 1970
    // SAFETY: the call touches no memory.
    let (since_start, add_for_1970) = unsafe { call(TIME, 0, 0, 0) };
    (since_start, since_start.wrapping_add(add_for_1970))
}

/// Fills `to` with random bytes from the kernel.
pub fn random(to: &mut [u8]) {
    for part in to.chunks_mut(RANDOM_MAX) {
        // SAFETY: the kernel writes exactly the bytes of `part`.
        let (result, _) = unsafe { call(RANDOM, part.as_mut_ptr() as u64, part.len() as u64, 0) };
        // Going on with bytes that are not random would be worse than stopping.
        assert!(result == 0, "the kernel gave no random bytes");
    }
}

/// What the kernel told this program at its start.
pub fn info() -> &'static StartInfo {
    // SAFETY: before a program starts, the kernel maps one read-only page
    // with its StartInfo at this address and never changes it (5.2).
    unsafe { &*(START_INFO as *const StartInfo) }
}

/// Writes one line `name: text` on COM1. A longer text becomes several lines
/// of up to 200 bytes.
pub fn say(text: &str) {
    for part in text.as_bytes().chunks(SAY_MAX) {
        say_bytes(part);
    }
}

/// LOOK at a world, the network card or the gate (section 7).
pub fn look(what: u64) -> WorldLook {
    let mut look = WorldLook::default();
    // SAFETY: the kernel writes one `WorldLook` to the address it gets.
    let (result, _) = unsafe { call(LOOK, what, &raw mut look as u64, 0) };
    // Guessing would be worse than stopping. Only the door and the screen may look.
    assert!(result == 0, "LOOK at {what}: error {}", result as i64);
    look
}

/// One SAY call. Also used by the panic handler, which has bytes, not a str.
pub(crate) fn say_bytes(line: &[u8]) {
    // SAFETY: the kernel only reads the bytes of `line`.
    unsafe { call(SAY, line.as_ptr() as u64, line.len() as u64, 0) };
}
