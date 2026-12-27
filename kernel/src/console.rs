//! COM1, the first serial port: where the kernel and SAY write their lines.

use crate::cpu::{inb, outb};
use core::fmt::{self, Write};

const COM1: u16 = 0x3F8;
const COM2: u16 = 0x2F8;

pub struct Com1;

/// 115,200 bits per second, 8 data bits. The port never asks for an
/// interrupt: its line (4) belongs to COM3, which the program `port` owns.
/// COM2 was the firmware's (12) and nobody uses it now. Its line (3) is COM4's.
pub fn start() {
    outb(COM2 + 1, 0); // no interrupts
    outb(COM1 + 1, 0);
    outb(COM1 + 3, 0x80); // the next two bytes set the speed
    outb(COM1, 1);
    outb(COM1 + 1, 0);
    outb(COM1 + 3, 0x03); // 8 bits, no parity, one stop bit
    outb(COM1 + 2, 0x07); // use and empty the buffers
    outb(COM1 + 4, 0x03); // "ready" lines on; its interrupt line stays cut
}

impl Write for Com1 {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for byte in text.bytes() {
            // Wait until the port takes a byte. A port that is missing or
            // stuck must not hang the kernel, so the wait has an end.
            let mut tries = 100_000;
            while inb(COM1 + 5) & 0x20 == 0 && tries > 0 {
                tries -= 1;
            }
            outb(COM1, byte);
        }
        Ok(())
    }
}

/// One line on COM1.
pub fn line(text: fmt::Arguments) {
    let _ = Com1.write_fmt(text);
    let _ = Com1.write_str("\n");
}

#[macro_export]
macro_rules! println {
    ($($text:tt)*) => { $crate::console::line(format_args!($($text)*)) };
}

/// Text from a program, as SAY writes it (section 7): a byte that is not
/// printable ASCII is written as `\x` and two small hex digits, so no program
/// can start a line of its own or hide text. A backslash stays as it is;
/// only the screen changes that one too (13.1).
pub struct Plain<'a>(pub &'a [u8]);

impl fmt::Display for Plain<'_> {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        for byte in self.0 {
            match byte {
                0x20..=0x7E => to.write_char(*byte as char)?,
                _ => write!(to, "\\x{byte:02x}")?,
            }
        }
        Ok(())
    }
}
