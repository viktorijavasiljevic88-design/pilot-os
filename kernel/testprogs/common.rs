//! What the kernel's test programs share: saying a formatted line, and one
//! raw kernel call with its results as numbers.
#![allow(dead_code)]

/// One line through SAY, for example `say!("tick {n}")`.
#[macro_export]
macro_rules! say {
    ($($text:tt)*) => { rt::say(&alloc::format!($($text)*)) };
}

/// One kernel call. Gives rax (as a signed number, so errors are negative) and rdx.
pub fn call(number: u64, a: u64, b: u64, c: u64) -> (i64, u64) {
    // SAFETY: the test programs give wrong pointers on purpose. The kernel
    // must answer BAD and touch nothing; that is what they test.
    let (rax, rdx) = unsafe { rt::call(number, a, b, c) };
    (rax as i64, rdx)
}

pub const MS: u64 = 1_000_000;
pub const SECOND: u64 = 1_000_000_000;

/// Sleeps for this many nanoseconds.
pub fn sleep(ns: u64) {
    let until = rt::now().0 + ns;
    while rt::now().0 < until {
        rt::wait(0, until);
    }
}

/// Never returns and never runs again.
pub fn rest() -> ! {
    loop {
        rt::wait(0, abi::NO_LIMIT);
    }
}

/// Puts 16 bytes into the floating-point register xmm0. The test programs
/// are compiled without floating point, so nothing but this code and the
/// kernel's swap between programs (7.3) ever changes that register.
pub fn set_xmm0(value: u128) {
    // SAFETY: only xmm0 is changed, which the compiled code never uses.
    unsafe { core::arch::asm!("movdqu xmm0, [{}]", in(reg) &raw const value, out("xmm0") _) };
}

/// What is in xmm0 now.
pub fn xmm0() -> u128 {
    let mut value = 0u128;
    // SAFETY: only reads the register.
    unsafe { core::arch::asm!("movdqu [{}], xmm0", in(reg) &raw mut value) };
    value
}
