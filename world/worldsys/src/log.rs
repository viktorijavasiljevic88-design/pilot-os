//! The world kernel's log: a ring of text in world pages 1 to 16.
//!
//! The contract leaves pages 1 to 255 of a world zero and free (8.1). The
//! world kernel keeps its log there, so that it can be read from outside
//! without any help from the world: worldhost prints it (`--log`), a test in
//! QEMU can read it with `pmemsave`, and root reads it through `/dev/world`.
//! It is part of world memory, so it goes back with the world.
//!
//! ```text
//! byte 4096          "PILOTLOG"
//! byte 4104   u64    written: how many bytes were ever logged
//! byte 4112   u32    level: 0 = quiet, 1 = one line for every Linux call, 2 = more
//! byte 4116          zero
//! byte 4128          the ring: byte i of the log lies at 4128 + i % 65,504
//! ```
//!
//! The level can be set from outside before the world starts, or later by
//! root. The world kernel only reads it.

use core::fmt;

pub const LOG_AT: usize = 4096;
pub const LOG_MAGIC: [u8; 8] = *b"PILOTLOG";
pub const LOG_HEAD: usize = 32;
pub const LOG_BYTES: usize = 16 * 4096 - LOG_HEAD;

/// Writes into the log: `writeln!(Log, "...")`, or the macro `log!`.
pub struct Log;

impl fmt::Write for Log {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        write(text.as_bytes());
        Ok(())
    }
}

/// Appends bytes to the ring that starts at `base` (world byte 4096).
///
/// # Safety
/// `base` must point to 16 pages that this program may write.
pub unsafe fn write_at(base: *mut u8, bytes: &[u8]) {
    // SAFETY: the caller gives 16 writable pages; every index below stays inside them.
    unsafe {
        let head = core::slice::from_raw_parts_mut(base, LOG_HEAD);
        if head[..8] != LOG_MAGIC {
            head[..8].copy_from_slice(&LOG_MAGIC);
            head[8..16].fill(0);
        }
        let mut written = u64::from_le_bytes(head[8..16].try_into().unwrap());
        for &b in bytes {
            *base.add(LOG_HEAD + (written % LOG_BYTES as u64) as usize) = b;
            written += 1;
        }
        head[8..16].copy_from_slice(&written.to_le_bytes());
    }
}

/// The level that stands in the head of the ring at `base`.
///
/// # Safety
/// As for `write_at`.
pub unsafe fn level_at(base: *const u8) -> u32 {
    // SAFETY: the caller gives 16 readable pages.
    unsafe {
        u32::from_le_bytes(
            core::slice::from_raw_parts(base.add(16), 4)
                .try_into()
                .unwrap(),
        )
    }
}

/// Appends bytes to the log of this world.
#[cfg(target_os = "none")]
pub fn write(bytes: &[u8]) {
    // SAFETY: in the flat view all world pages are present and writable (5.3).
    unsafe { write_at((abi::WBASE as usize + LOG_AT) as *mut u8, bytes) }
}

/// How much the world kernel shall log.
#[cfg(target_os = "none")]
pub fn level() -> u32 {
    // SAFETY: as above.
    unsafe { level_at((abi::WBASE as usize + LOG_AT) as *const u8) }
}

// On an ordinary computer (host tests) there is no world memory at a fixed
// address. The log goes to the test's error output, and the level comes from
// the environment variable PILOT_LOG.
#[cfg(not(target_os = "none"))]
pub fn write(bytes: &[u8]) {
    use std::io::Write;
    let _ = std::io::stderr().write_all(bytes);
}

#[cfg(not(target_os = "none"))]
pub fn level() -> u32 {
    std::env::var("PILOT_LOG")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

/// One line into the world kernel's log.
#[macro_export]
macro_rules! log {
    ($($arg:tt)*) => {{
        use ::core::fmt::Write as _;
        let _ = ::core::writeln!($crate::log::Log, $($arg)*);
    }};
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec;

    fn text(ring: &[u8]) -> (u64, std::vec::Vec<u8>) {
        let written = u64::from_le_bytes(ring[8..16].try_into().unwrap());
        let from = written.saturating_sub(LOG_BYTES as u64);
        (
            written,
            (from..written)
                .map(|i| ring[LOG_HEAD + (i % LOG_BYTES as u64) as usize])
                .collect(),
        )
    }

    #[test]
    fn lines_go_into_the_ring_and_old_ones_fall_out() {
        let mut ring = vec![0u8; 16 * 4096];
        unsafe { write_at(ring.as_mut_ptr(), b"first\n") };
        assert_eq!(&ring[..8], b"PILOTLOG");
        assert_eq!(text(&ring), (6, b"first\n".to_vec()));
        // Fill it more than once.
        for i in 0..10_000u32 {
            unsafe { write_at(ring.as_mut_ptr(), std::format!("line {i:06}\n").as_bytes()) };
        }
        let (written, kept) = text(&ring);
        assert_eq!(written, 6 + 10_000 * 12);
        assert_eq!(kept.len(), LOG_BYTES);
        assert!(kept.ends_with(b"line 009999\n"));
    }

    #[test]
    fn the_level_is_kept_when_the_ring_is_started() {
        let mut ring = vec![0u8; 16 * 4096];
        ring[16] = 2; // set from outside before the world starts
        unsafe { write_at(ring.as_mut_ptr(), b"x") };
        assert_eq!(unsafe { level_at(ring.as_ptr()) }, 2);
    }
}
