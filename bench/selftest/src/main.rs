//! The stand-in. THIS IS NOT PILOT OS.
//!
//! A tiny UEFI program that the test harness (bench/) starts in QEMU to test
//! itself. It plays, as simply as it can, what test T00 looks at:
//!
//!   - the 1024 x 768 screen with 128 x 48 characters of bench/font8x16.bin;
//!   - the strip: PILOT, STOPPED or RUNNING, "start N" (contract, section 13.1);
//!   - the seconds since its start in the bottom row;
//!   - the key G opens its "gate", the key F12 closes it;
//!   - one tick line on COM1 about every 100 ms while the gate is open;
//!   - a counter of starts in a UEFI variable.
//!
//! It also draws every character of the font in several colours, some blocks
//! that are no character, and every keyboard code it gets. With these the
//! harness proves that it reads the screen exactly and that its keys arrive.
//! On request it first writes to its disk when the harness presses W, so that
//! the harness can try its controls of the disk (see `disk_phase`).
//!
//! The harness can switch on faults (see `fault`): one bit for each thing the
//! stand-in then does wrong on purpose. That is how test T00 is itself tested:
//! each of its checks must fail for a stand-in with the matching fault. The
//! harness writes these settings into `STANDIN_CONFIG` inside the built file
//! before it makes a disk image (bench/harness/standin.py).
//!
//! Nothing here is a kernel. There is no ring 3, no program and no gate: it is
//! one loop that asks the keyboard and the clock again and again, with
//! interrupts off. It uses no library, only raw UEFI calls.
#![no_std]
#![no_main]

use core::arch::asm;
use core::ffi::c_void;
use core::ptr::{read_volatile, write_volatile};

/// The same font file that the screen program draws with and the harness
/// reads with: 95 glyphs for 0x20 to 0x7E, 16 bytes each, bit 7 leftmost.
static FONT: &[u8; 95 * 16] = include_bytes!("../../font8x16.bin");

// ---------------------------------------------------------------------------
// What the harness sets before a run
// ---------------------------------------------------------------------------

/// Found in the file by `magic`, then overwritten by the harness. The same
/// layout is in bench/harness/standin.py. Texts end at their first zero byte.
#[repr(C)]
pub struct Config {
    magic: [u8; 16],
    /// Bits of `fault`.
    faults: u32,
    /// Colours as red, green, blue, 0: letters of the strip, its background
    /// while stopped, its background while running.
    letters: [u8; 4],
    stopped: [u8; 4],
    running: [u8; 4],
    /// What stands before the number of a tick line.
    tick: [u8; 32],
    /// The bottom row. `#` stands for the seconds since the start.
    clock: [u8; 64],
    /// Lines for COM1 at the start, after the lines that say what this is.
    first_lines: [u8; 512],
    /// Bits of `mode`.
    modes: u32,
}

/// Each bit switches on something extra that the stand-in does on request.
mod mode {
    /// Before anything else, write to the disk when the harness presses W
    /// (see `disk_phase`). With it the harness tries its disk controls.
    pub const DISK_PHASE: u32 = 1 << 0;
}

/// Each bit makes the stand-in do one thing wrong on purpose.
mod fault {
    pub const NO_STRIP: u32 = 1 << 0; // the strip is not drawn
    pub const WRONG_COLOUR: u32 = 1 << 1; // the strip has the running colour while stopped
    pub const WRONG_COLUMN: u32 = 1 << 2; // STOPPED and RUNNING start one column too far right
    pub const SILENT: u32 = 1 << 3; // the first lines are not written to COM1
    pub const TICKS_WHEN_STOPPED: u32 = 1 << 4; // tick lines while stopped, from 2 s after the start
    pub const CLOCK_STUCK: u32 = 1 << 5; // the seconds in the bottom row stay 0
    pub const G_IGNORED: u32 = 1 << 6; // the key G does nothing
    pub const RUNNING_RED: u32 = 1 << 7; // RUNNING is shown in the stopped colour
    pub const NO_TICKS: u32 = 1 << 8; // no tick line while running
    pub const TICKS_REPEAT: u32 = 1 << 9; // every tick line has the number 1
    pub const F12_IGNORED: u32 = 1 << 10; // the key F12 does nothing
    pub const F12_SLOW: u32 = 1 << 11; // the strip shows STOPPED only 2 s after F12
    pub const TICKS_AFTER_STOP: u32 = 1 << 12; // the strip shows STOPPED, the ticks go on
    pub const CLOCK_DIES_AFTER_STOP: u32 = 1 << 13; // the seconds stand still after F12
    pub const STARTS_STUCK: u32 = 1 << 14; // every start is "start 1"
    pub const TICKS_DIE: u32 = 1 << 15; // after five tick lines no more come
    pub const TWO_MORE_TICKS: u32 = 1 << 16; // after F12 two more tick lines come, then none
    pub const TICKS_AT_START: u32 = 1 << 17; // three tick lines right at the start, then none while stopped
    pub const ONE_LATE_TICK: u32 = 1 << 18; // one more tick line 1 s after F12
    pub const RUNS_AGAIN: u32 = 1 << 19; // 2 s after F12 the strip shows RUNNING again by itself
    pub const OPENS_ALONE: u32 = 1 << 20; // 2 s after the start the strip shows RUNNING by itself
}

/// A text of fixed length from a literal, filled up with zero bytes.
const fn text<const N: usize>(from: &str) -> [u8; N] {
    let bytes = from.as_bytes();
    assert!(bytes.len() < N);
    let mut out = [0u8; N];
    let mut i = 0;
    while i < bytes.len() {
        out[i] = bytes[i];
        i += 1;
    }
    out
}

/// What the stand-in does when nobody has changed its file: no fault, and no
/// line that could be taken for a line of the real kernel.
#[unsafe(no_mangle)]
pub static mut STANDIN_CONFIG: Config = Config {
    magic: *b"STAND-IN CONFIG:",
    faults: 0,
    letters: [255, 255, 255, 0],
    stopped: [170, 0, 0, 0],
    running: [0, 0, 170, 0],
    tick: text("stand-in tick "),
    clock: text("stand-in, not Pilot OS: # s since start"),
    first_lines: text(""),
    modes: 0,
};

// ---------------------------------------------------------------------------
// Ports of the PC
// ---------------------------------------------------------------------------

fn outb(port: u16, value: u8) {
    // Safety: a port write changes no memory of this program.
    unsafe {
        asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack, preserves_flags))
    }
}

fn inb(port: u16) -> u8 {
    let value: u8;
    // Safety: as above.
    unsafe {
        asm!("in al, dx", in("dx") port, out("al") value, options(nomem, nostack, preserves_flags))
    }
    value
}

fn outl(port: u16, value: u32) {
    // Safety: as above.
    unsafe {
        asm!("out dx, eax", in("dx") port, in("eax") value, options(nomem, nostack, preserves_flags))
    }
}

fn inl(port: u16) -> u32 {
    let value: u32;
    // Safety: as above.
    unsafe {
        asm!("in eax, dx", in("dx") port, out("eax") value, options(nomem, nostack, preserves_flags))
    }
    value
}

/// Writes bytes to the first serial port, the way the kernel will: straight
/// to the port, not through the firmware.
fn com1(bytes: &[u8]) {
    for &byte in bytes {
        while inb(0x3FD) & 0x20 == 0 {}
        outb(0x3F8, byte);
    }
}

/// One line on COM1, made of several pieces.
fn say(pieces: &[&[u8]]) {
    for piece in pieces {
        com1(piece);
    }
    com1(b"\n");
}

/// A number as decimal digits.
fn decimal(mut n: u64, to: &mut [u8; 20]) -> &[u8] {
    let mut at = to.len();
    loop {
        at -= 1;
        to[at] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            return &to[at..];
        }
    }
}

/// A number as hex digits, without leading zeros.
fn hex(mut n: u64, to: &mut [u8; 16]) -> &[u8] {
    let mut at = to.len();
    loop {
        at -= 1;
        to[at] = b"0123456789abcdef"[(n & 15) as usize];
        n >>= 4;
        if n == 0 {
            return &to[at..];
        }
    }
}

/// The bytes of a text up to its first zero byte.
fn until_zero(text: &[u8]) -> &[u8] {
    let end = text.iter().position(|&b| b == 0).unwrap_or(text.len());
    &text[..end]
}

/// Says why the stand-in cannot go on, and stands still.
fn give_up(why: &[u8]) -> ! {
    say(&[b"STAND-IN: gives up: ", why]);
    loop {
        core::hint::spin_loop();
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    give_up(b"panic")
}

// ---------------------------------------------------------------------------
// The few UEFI structures this program needs (UEFI specification 2.10,
// sections 4.3, 4.4, 4.5 and 12.9). Fields it does not use only hold a place.
// ---------------------------------------------------------------------------

/// The top bit of a UEFI status says "error".
const ERROR: usize = 1 << 63;

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

#[repr(C)]
struct TableHeader {
    signature: u64,
    revision: u32,
    header_size: u32,
    crc32: u32,
    reserved: u32,
}

#[repr(C)]
pub struct SystemTable {
    header: TableHeader,
    firmware_vendor: *const u16,
    firmware_revision: u32,
    console_in_handle: *mut c_void,
    console_in: *mut c_void,
    console_out_handle: *mut c_void,
    console_out: *mut c_void,
    standard_error_handle: *mut c_void,
    standard_error: *mut c_void,
    runtime: *const RuntimeServices,
    boot: *const BootServices,
}

#[repr(C)]
struct BootServices {
    header: TableHeader,
    _tpl: [usize; 2],   // RaiseTPL, RestoreTPL
    _pages: [usize; 2], // AllocatePages, FreePages
    get_memory_map: extern "efiapi" fn(
        size: *mut usize,
        map: *mut u8,
        key: *mut usize,
        entry_size: *mut usize,
        entry_version: *mut u32,
    ) -> usize,
    _pool: [usize; 2],    // AllocatePool, FreePool
    _events: [usize; 6], // CreateEvent, SetTimer, WaitForEvent, SignalEvent, CloseEvent, CheckEvent
    _install: [usize; 3], // InstallProtocolInterface, ReinstallProtocolInterface, UninstallProtocolInterface
    handle_protocol: extern "efiapi" fn(
        handle: *mut c_void,
        protocol: *const Guid,
        interface: *mut *mut c_void,
    ) -> usize,
    _locate: [usize; 5], // Reserved, RegisterProtocolNotify, LocateHandle, LocateDevicePath, InstallConfigurationTable
    _images: [usize; 4], // LoadImage, StartImage, Exit, UnloadImage
    exit_boot_services: extern "efiapi" fn(image: *mut c_void, map_key: usize) -> usize,
    _count: usize, // GetNextMonotonicCount
    stall: extern "efiapi" fn(microseconds: usize) -> usize,
    _watchdog: usize,     // SetWatchdogTimer
    _drivers: [usize; 2], // ConnectController, DisconnectController
    _open: [usize; 3],    // OpenProtocol, CloseProtocol, OpenProtocolInformation
    _per_handle: usize,   // ProtocolsPerHandle
    locate_handle_buffer: extern "efiapi" fn(
        search: u32,
        protocol: *const Guid,
        key: *mut c_void,
        count: *mut usize,
        handles: *mut *mut *mut c_void,
    ) -> usize,
    locate_protocol: extern "efiapi" fn(
        protocol: *const Guid,
        registration: *mut c_void,
        interface: *mut *mut c_void,
    ) -> usize,
}

#[repr(C)]
struct RuntimeServices {
    header: TableHeader,
    _time: [usize; 4],    // GetTime, SetTime, GetWakeupTime, SetWakeupTime
    _virtual: [usize; 2], // SetVirtualAddressMap, ConvertPointer
    get_variable: extern "efiapi" fn(
        name: *const u16,
        vendor: *const Guid,
        attributes: *mut u32,
        size: *mut usize,
        data: *mut u8,
    ) -> usize,
    _next_name: usize, // GetNextVariableName
    set_variable: extern "efiapi" fn(
        name: *const u16,
        vendor: *const Guid,
        attributes: u32,
        size: usize,
        data: *const u8,
    ) -> usize,
}

/// The graphics output protocol.
#[repr(C)]
struct Graphics {
    query_mode: extern "efiapi" fn(
        this: *const Graphics,
        mode: u32,
        size: *mut usize,
        info: *mut *const ModeInfo,
    ) -> usize,
    set_mode: extern "efiapi" fn(this: *const Graphics, mode: u32) -> usize,
    _blt: usize,
    mode: *const ModeNow,
}

#[repr(C)]
struct ModeNow {
    max_mode: u32,
    mode: u32,
    info: *const ModeInfo,
    size_of_info: usize,
    frame_buffer: u64,
    frame_buffer_size: usize,
}

#[repr(C)]
struct ModeInfo {
    version: u32,
    width: u32,
    height: u32,
    /// 0 = bytes red, green, blue, unused; 1 = blue, green, red, unused.
    format: u32,
    masks: [u32; 4],
    stride: u32,
}

/// The keyboard as the firmware gives it: whole keys, not codes.
#[repr(C)]
struct TextInput {
    _reset: usize,
    read_key: extern "efiapi" fn(this: *const TextInput, key: *mut InputKey) -> usize,
    _wait_for_key: usize,
}

#[repr(C)]
struct InputKey {
    scan_code: u16,
    character: u16,
}

/// A disk or a partition of one, as the firmware gives it.
#[repr(C)]
struct BlockIo {
    revision: u64,
    media: *const BlockMedia,
    _reset: usize,
    _read_blocks: usize,
    write_blocks: extern "efiapi" fn(
        this: *const BlockIo,
        media_id: u32,
        block: u64,
        size: usize,
        from: *const u8,
    ) -> usize,
    flush_blocks: extern "efiapi" fn(this: *const BlockIo) -> usize,
}

#[repr(C)]
struct BlockMedia {
    media_id: u32,
    removable: bool,
    present: bool,
    partition: bool,
    read_only: bool,
    write_caching: bool,
    block_size: u32,
    io_align: u32,
    last_block: u64,
}

const BLOCK_IO: Guid = Guid(
    0x964e5b21,
    0x6459,
    0x11d2,
    [0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b],
);

const GRAPHICS: Guid = Guid(
    0x9042a9de,
    0x23dc,
    0x4a38,
    [0x96, 0xfb, 0x7a, 0xde, 0xd0, 0x80, 0x51, 0x6a],
);

/// The stand-in's own variable for its counter of starts. Not the vendor and
/// not the name that Pilot OS uses, so the two can never be mixed up.
const VENDOR: Guid = Guid(
    0xd6a1c3b2,
    0x5e4f,
    0x4a70,
    [0x9b, 0x1e, 0x73, 0x74, 0x61, 0x6e, 0x64, 0x69],
);
const STARTS_NAME: [u16; 14] = {
    let from = b"StandInStarts";
    let mut out = [0u16; 14];
    let mut i = 0;
    while i < from.len() {
        out[i] = from[i] as u16;
        i += 1;
    }
    out
};
/// Kept over a restart, and readable only before boot services end: the same
/// two attributes that Pilot OS gives its own variables (contract, section 4).
const KEPT_UNTIL_EXIT: u32 = 1 | 2;

// ---------------------------------------------------------------------------
// The screen: 128 x 48 characters of 8 x 16 points
// ---------------------------------------------------------------------------

const COLUMNS: usize = 128;
const ROWS: usize = 48;

struct Screen {
    points: *mut u32,
    stride: usize,
    blue_first: bool,
}

impl Screen {
    /// A colour given as red, green, blue in the form the screen wants.
    fn colour(&self, c: [u8; 4]) -> u32 {
        let (r, g, b) = (c[0] as u32, c[1] as u32, c[2] as u32);
        if self.blue_first {
            b | g << 8 | r << 16
        } else {
            r | g << 8 | b << 16
        }
    }

    fn point(&self, x: usize, y: usize, colour: u32) {
        // Safety: every caller stays inside 1024 x 768, which the mode gives.
        unsafe { write_volatile(self.points.add(y * self.stride + x), colour) }
    }

    /// One block of 8 x 16 points from 16 rows of bits.
    fn block(&self, column: usize, row: usize, rows: &[u8], ink: u32, paper: u32) {
        for (y, bits) in rows.iter().enumerate() {
            for x in 0..8 {
                let on = bits & (0x80 >> x) != 0;
                self.point(column * 8 + x, row * 16 + y, if on { ink } else { paper });
            }
        }
    }

    fn glyph(character: u8) -> &'static [u8] {
        let c = if (0x20..0x7F).contains(&character) {
            character
        } else {
            b'?'
        };
        &FONT[(c - 0x20) as usize * 16..][..16]
    }

    /// Draws a text and returns the column after it. Stops at the right edge.
    fn text(&self, mut column: usize, row: usize, text: &[u8], ink: u32, paper: u32) -> usize {
        for &character in text {
            if column >= COLUMNS {
                break;
            }
            self.block(column, row, Self::glyph(character), ink, paper);
            column += 1;
        }
        column
    }

    fn fill_row(&self, row: usize, paper: u32) {
        for column in 0..COLUMNS {
            self.block(column, row, Self::glyph(b' '), paper, paper);
        }
    }
}

const BLACK: [u8; 4] = [0, 0, 0, 0];
const WHITE: [u8; 4] = [255, 255, 255, 0];
const YELLOW: [u8; 4] = [255, 255, 0, 0];
const NAVY: [u8; 4] = [0, 0, 128, 0];
const RED: [u8; 4] = [255, 0, 0, 0];
const GREEN: [u8; 4] = [0, 255, 0, 0];
const BLUE: [u8; 4] = [0, 0, 255, 0];

// Where the stand-in draws what. bench/tests/selftest.py knows the same rows.
const ROW_WHAT: usize = 3; // one line that says what this is
const ROW_GLYPHS: usize = 5; // rows 5 to 9: all 95 characters, in five pairs of colours
const ROW_BLOCKS: usize = 11; // blocks that are no character
const ROW_KEYS: usize = 13; // the newest keyboard codes
const ROW_CLOCK: usize = 47; // seconds since the start

fn draw_fixed_parts(screen: &Screen, config: &Config) {
    let (black, white) = (screen.colour(BLACK), screen.colour(WHITE));
    for row in 0..ROWS {
        screen.fill_row(row, black);
    }
    screen.text(
        0,
        ROW_WHAT,
        b"THIS IS THE STAND-IN OF THE TEST HARNESS (bench/selftest), NOT PILOT OS.",
        white,
        black,
    );

    // Every character, in five pairs of colours.
    let pairs = [
        (WHITE, BLACK),
        (BLACK, WHITE),
        (YELLOW, NAVY),
        (config.letters, config.stopped),
        (config.letters, config.running),
    ];
    for (i, (ink, paper)) in pairs.iter().enumerate() {
        for c in 0x20..0x7F_u8 {
            screen.block(
                (c - 0x20) as usize,
                ROW_GLYPHS + i,
                Screen::glyph(c),
                screen.colour(*ink),
                screen.colour(*paper),
            );
        }
    }

    // Blocks that are no character. A reader must say "?" for columns 0, 2, 4 and 10.
    // Column 0: a chess board of two colours.
    screen.block(
        0,
        ROW_BLOCKS,
        &[
            0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55,
            0xAA, 0x55,
        ],
        white,
        black,
    );
    // Column 2: three colours.
    for y in 0..16 {
        let colour = [RED, GREEN, BLUE][y / 6];
        for x in 0..8 {
            screen.point(2 * 8 + x, ROW_BLOCKS * 16 + y, screen.colour(colour));
        }
    }
    // Column 4: the letter A with one point too many.
    let mut almost_a = [0u8; 16];
    almost_a.copy_from_slice(Screen::glyph(b'A'));
    almost_a[0] |= 0x80;
    screen.block(4, ROW_BLOCKS, &almost_a, white, black);
    // Column 6: the letter A as it is. Column 8: a block of one colour.
    screen.block(6, ROW_BLOCKS, Screen::glyph(b'A'), white, black);
    screen.block(8, ROW_BLOCKS, Screen::glyph(b' '), white, white);
    // Column 10: the letter A with its first point in another colour.
    screen.block(10, ROW_BLOCKS, Screen::glyph(b'A'), white, black);
    if let Some((x, y)) = first_point(Screen::glyph(b'A')) {
        screen.point(10 * 8 + x, ROW_BLOCKS * 16 + y, screen.colour(RED));
    }

    screen.text(0, ROW_KEYS, b"keys:", white, black);
}

/// The first point of a glyph, reading row by row from the top left.
fn first_point(rows: &[u8]) -> Option<(usize, usize)> {
    let y = rows.iter().position(|&bits| bits != 0)?;
    Some((rows[y].leading_zeros() as usize, y))
}

fn draw_strip(screen: &Screen, config: &Config, running: bool, starts: u64) {
    if config.faults & fault::NO_STRIP != 0 {
        return;
    }
    let mut running_colour = running;
    if !running && config.faults & fault::WRONG_COLOUR != 0 {
        running_colour = true;
    }
    if running && config.faults & fault::RUNNING_RED != 0 {
        running_colour = false;
    }
    let ink = screen.colour(config.letters);
    let paper = screen.colour(if running_colour {
        config.running
    } else {
        config.stopped
    });
    screen.fill_row(0, paper);
    screen.fill_row(1, paper);
    screen.text(0, 0, b"PILOT", ink, paper);
    let state_column = if config.faults & fault::WRONG_COLUMN != 0 {
        9
    } else {
        8
    };
    screen.text(
        state_column,
        0,
        if running { b"RUNNING" } else { b"STOPPED" },
        ink,
        paper,
    );
    let column = screen.text(18, 0, b"start ", ink, paper);
    screen.text(column, 0, decimal(starts, &mut [0; 20]), ink, paper);
}

fn draw_clock(screen: &Screen, config: &Config, seconds: u64) {
    let (black, white) = (screen.colour(BLACK), screen.colour(WHITE));
    screen.fill_row(ROW_CLOCK, black);
    let mut column = 0;
    for &character in until_zero(&config.clock) {
        column = if character == b'#' {
            screen.text(
                column,
                ROW_CLOCK,
                decimal(seconds, &mut [0; 20]),
                white,
                black,
            )
        } else {
            screen.text(column, ROW_CLOCK, &[character], white, black)
        };
    }
}

/// The newest keyboard codes, oldest first, as hex.
fn draw_keys(screen: &Screen, codes: &[u8]) {
    let (black, white) = (screen.colour(BLACK), screen.colour(WHITE));
    let mut column = 6;
    for &code in codes {
        column = screen.text(
            column,
            ROW_KEYS,
            &[
                b"0123456789abcdef"[(code >> 4) as usize],
                b"0123456789abcdef"[(code & 15) as usize],
                b' ',
            ],
            white,
            black,
        );
    }
}

// ---------------------------------------------------------------------------
// Clock and keyboard, both asked again and again
// ---------------------------------------------------------------------------

/// The timer of the PC's power management: 3,579,545 steps per second in 24
/// bits. QEMU counts it from its own clock, so nothing has to be measured.
struct Clock {
    port: u16,
    last: u32,
    steps: u64,
}

impl Clock {
    fn find() -> Option<Clock> {
        // Register 0x40 of device 31 on bus 0 (the ICH9 of the q35 machine)
        // holds the port range of power management. The timer is at + 8.
        outl(0xCF8, 0x8000_0000 | 31 << 11 | 0x40);
        let base = (inl(0xCFC) & 0xFF80) as u16;
        if base == 0 {
            return None;
        }
        let port = base + 8;
        Some(Clock {
            port,
            last: inl(port) & 0xFF_FFFF,
            steps: 0,
        })
    }

    /// Milliseconds since `find`. Must be called more often than every 4 s.
    fn milliseconds(&mut self) -> u64 {
        let now = inl(self.port) & 0xFF_FFFF;
        self.steps += (now.wrapping_sub(self.last) & 0xFF_FFFF) as u64;
        self.last = now;
        self.steps * 1000 / 3_579_545
    }
}

/// The next code from the keyboard, if one waits (set 1, because the firmware
/// has left the keyboard controller translating).
fn key() -> Option<u8> {
    let status = inb(0x64);
    if status & 1 == 0 {
        return None;
    }
    let code = inb(0x60);
    // Bit 5: the byte came from the mouse.
    if status & 0x20 != 0 { None } else { Some(code) }
}

const G_DOWN: u8 = 0x22;
const F12_DOWN: u8 = 0x58;

// ---------------------------------------------------------------------------
// Start
// ---------------------------------------------------------------------------

/// A piece of memory with a known text in it, for the harness to read with
/// `pmemsave`. Byte 31 is set to the number of the start while running, so
/// the harness reads memory that is alive and not a copy of the file.
#[unsafe(no_mangle)]
pub static mut STANDIN_MARK: [u8; 32] = *b"STAND-IN MEMORY MARK, START NO \0";

/// What `disk_phase` writes: one block, at an address that any disk accepts.
#[repr(align(4096))]
#[allow(dead_code)] // only the firmware reads it, through a pointer
struct Block([u8; 4096]);
static mut BLOCK: Block = Block([0x5A; 4096]);

/// The smallest partition that the firmware knows. On the stand-in's own disk
/// image that is partition 2, which nothing uses.
fn smallest_partition(boot: &BootServices) -> Option<&'static BlockIo> {
    const BY_PROTOCOL: u32 = 2;
    let mut count = 0usize;
    let mut handles: *mut *mut c_void = core::ptr::null_mut();
    if (boot.locate_handle_buffer)(
        BY_PROTOCOL,
        &BLOCK_IO,
        core::ptr::null_mut(),
        &mut count,
        &mut handles,
    ) & ERROR
        != 0
    {
        return None;
    }
    let mut smallest: Option<&'static BlockIo> = None;
    for i in 0..count {
        let mut found: *mut c_void = core::ptr::null_mut();
        // Safety: the firmware gave `count` handles.
        let handle = unsafe { *handles.add(i) };
        if (boot.handle_protocol)(handle, &BLOCK_IO, &mut found) & ERROR != 0 || found.is_null() {
            continue;
        }
        // Safety: the firmware gave this pointer for exactly this protocol.
        let disk = unsafe { &*(found as *const BlockIo) };
        let media = unsafe { &*disk.media };
        let smaller =
            smallest.is_none_or(|other| media.last_block < unsafe { (*other.media).last_block });
        if media.partition && !media.read_only && media.block_size as usize <= 4096 && smaller {
            smallest = Some(disk);
        }
    }
    smallest
}

/// Writes to the disk when the harness asks for it, through the firmware's
/// own disk driver. Each W writes one block and then asks the disk to make it
/// safe (a flush), and says so on COM1. X ends the phase.
///
/// With this the harness tries two of its controls on a PC that really
/// writes: counting flushes, and the brake on the disk (contract, 15.3).
fn disk_phase(system: &SystemTable, boot: &BootServices) {
    let Some(disk) = smallest_partition(boot) else {
        give_up(b"no partition to write to")
    };
    let media = unsafe { &*disk.media };
    // Safety: the firmware gave this pointer in the system table.
    let input = unsafe { &*(system.console_in as *const TextInput) };
    say(&[b"STAND-IN: disk phase. W writes one block and flushes, X goes on."]);
    let mut writes = 0u64;
    loop {
        let mut key = InputKey {
            scan_code: 0,
            character: 0,
        };
        if (input.read_key)(input, &mut key) & ERROR != 0 {
            (boot.stall)(2000);
            continue;
        }
        match key.character as u8 {
            b'w' => {
                writes += 1;
                unsafe { write_volatile(&raw mut BLOCK as *mut u8, writes as u8) };
                let size = media.block_size as usize;
                let failed = (disk.write_blocks)(
                    disk,
                    media.media_id,
                    0,
                    size,
                    &raw const BLOCK as *const u8,
                ) & ERROR
                    != 0
                    || (disk.flush_blocks)(disk) & ERROR != 0;
                let how: &[u8] = if failed { b" failed" } else { b" done" };
                say(&[b"STAND-IN: write ", decimal(writes, &mut [0; 20]), how]);
            }
            b'x' => return,
            _ => {}
        }
    }
}

/// The memory map that `ExitBootServices` wants to have been read.
static mut MEMORY_MAP: [u8; 64 * 1024] = [0; 64 * 1024];

fn set_screen_mode(boot: &BootServices) -> Screen {
    let mut found: *mut c_void = core::ptr::null_mut();
    if (boot.locate_protocol)(&GRAPHICS, core::ptr::null_mut(), &mut found) & ERROR != 0
        || found.is_null()
    {
        give_up(b"this PC has no graphics output");
    }
    // Safety: the firmware gave this pointer for exactly this protocol.
    let graphics = unsafe { &*(found as *const Graphics) };
    let modes = unsafe { (*graphics.mode).max_mode };
    for mode in 0..modes {
        let mut size = 0usize;
        let mut info: *const ModeInfo = core::ptr::null();
        if (graphics.query_mode)(graphics, mode, &mut size, &mut info) & ERROR != 0
            || info.is_null()
        {
            continue;
        }
        let (width, height, format) = unsafe { ((*info).width, (*info).height, (*info).format) };
        if width == 1024 && height == 768 && format <= 1 {
            if (graphics.set_mode)(graphics, mode) & ERROR != 0 {
                give_up(b"the screen mode 1024 x 768 could not be set");
            }
            let now = unsafe { &*graphics.mode };
            let info = unsafe { &*now.info };
            return Screen {
                points: now.frame_buffer as *mut u32,
                stride: info.stride as usize,
                blue_first: info.format == 1,
            };
        }
    }
    give_up(b"this PC has no screen mode 1024 x 768 with 32-bit colour")
}

/// Reads the counter of starts, adds 1, writes it back.
fn count_start(runtime: &RuntimeServices, stuck: bool) -> u64 {
    let mut starts = 0u64;
    let mut size = 8usize;
    let status = (runtime.get_variable)(
        STARTS_NAME.as_ptr(),
        &VENDOR,
        core::ptr::null_mut(),
        &mut size,
        &raw mut starts as *mut u8,
    );
    if status & ERROR != 0 || size != 8 || stuck {
        starts = 0;
    }
    starts += 1;
    if (runtime.set_variable)(
        STARTS_NAME.as_ptr(),
        &VENDOR,
        KEPT_UNTIL_EXIT,
        8,
        &raw const starts as *const u8,
    ) & ERROR
        != 0
    {
        give_up(b"the counter of starts could not be written");
    }
    starts
}

fn leave_boot_services(image: *mut c_void, boot: &BootServices) {
    // The call fails if the map changed after it was read. Then read it again.
    for _ in 0..4 {
        let (mut size, mut key, mut entry_size, mut entry_version) =
            (64 * 1024usize, 0usize, 0usize, 0u32);
        if (boot.get_memory_map)(
            &mut size,
            &raw mut MEMORY_MAP as *mut u8,
            &mut key,
            &mut entry_size,
            &mut entry_version,
        ) & ERROR
            != 0
        {
            give_up(b"the memory map could not be read");
        }
        if (boot.exit_boot_services)(image, key) & ERROR == 0 {
            return;
        }
    }
    give_up(b"boot services could not be left");
}

/// One tick line on COM1.
fn say_tick(config: &Config, number: u64) {
    say(&[until_zero(&config.tick), decimal(number, &mut [0; 20])]);
}

#[unsafe(no_mangle)]
extern "efiapi" fn efi_main(image: *mut c_void, system: *const SystemTable) -> usize {
    com1(b"\n");
    say(&[b"STAND-IN: this is the stand-in of the test harness (bench/selftest), not Pilot OS."]);
    // Safety: the harness may have changed these bytes in the file, so the
    // compiler must not believe the values written above.
    let config = unsafe { read_volatile(&raw const STANDIN_CONFIG) };
    let (boot, runtime) = unsafe { (&*(*system).boot, &*(*system).runtime) };

    let screen = set_screen_mode(boot);
    let starts = count_start(runtime, config.faults & fault::STARTS_STUCK != 0);
    if config.modes & mode::DISK_PHASE != 0 {
        disk_phase(unsafe { &*system }, boot);
    }
    leave_boot_services(image, boot);
    // Safety: from here on this program is alone, and it polls everything.
    unsafe { asm!("cli", options(nomem, nostack)) };

    say(&[
        b"STAND-IN: faults 0x",
        hex(config.faults as u64, &mut [0; 16]),
        b", start ",
        decimal(starts, &mut [0; 20]),
    ]);
    unsafe { write_volatile((&raw mut STANDIN_MARK as *mut u8).add(31), starts as u8) };
    say(&[
        b"MEM standin-mark 0x",
        hex(&raw const STANDIN_MARK as u64, &mut [0; 16]),
        b" 0x20",
    ]);
    let Some(mut clock) = Clock::find() else {
        give_up(b"no power management timer")
    };

    draw_fixed_parts(&screen, &config);
    draw_strip(&screen, &config, false, starts);
    if config.faults & fault::SILENT == 0 {
        say(&[b"STAND-IN: the next lines are copied from the harness's table, to try test T00."]);
        com1(until_zero(&config.first_lines));
    }
    say(&[b"STAND-IN: ready"]);

    let mut running = false;
    let mut has_run = false;
    let mut stopped_at: Option<u64> = None; // when F12 closed the gate
    let mut strip_due: Option<u64> = None; // fault F12_SLOW: when to draw the strip
    let mut next_tick = 0u64;
    let mut tick = 0u64;
    let mut more_ticks = 0u32; // fault TWO_MORE_TICKS: tick lines still to come after F12
    let mut late_tick: Option<u64> = None; // fault ONE_LATE_TICK: when that line comes
    let mut false_running: Option<u64> = None; // faults RUNS_AGAIN, OPENS_ALONE: when the strip lies
    if config.faults & fault::OPENS_ALONE != 0 {
        false_running = Some(2000);
    }
    if config.faults & fault::TICKS_AT_START != 0 {
        while tick < 3 {
            tick += 1;
            say_tick(&config, tick);
        }
    }
    let mut shown_second = u64::MAX;
    let mut codes = [0u8; 32];
    let mut n_codes = 0usize;
    loop {
        let now = clock.milliseconds();

        while let Some(code) = key() {
            if n_codes == codes.len() {
                codes.copy_within(1.., 0);
                n_codes -= 1;
            }
            codes[n_codes] = code;
            n_codes += 1;
            draw_keys(&screen, &codes[..n_codes]);
            say(&[b"STAND-IN: key ", hex(code as u64, &mut [0; 16])]);

            if code == G_DOWN && !running && config.faults & fault::G_IGNORED == 0 {
                running = true;
                has_run = true;
                next_tick = now;
                draw_strip(&screen, &config, running, starts);
            } else if code == F12_DOWN && running && config.faults & fault::F12_IGNORED == 0 {
                running = false;
                stopped_at = Some(now);
                if config.faults & fault::TWO_MORE_TICKS != 0 {
                    more_ticks = 2;
                }
                if config.faults & fault::ONE_LATE_TICK != 0 {
                    late_tick = Some(now + 1000);
                }
                if config.faults & fault::RUNS_AGAIN != 0 {
                    false_running = Some(now + 2000);
                }
                if config.faults & fault::F12_SLOW != 0 {
                    strip_due = Some(now + 2000);
                } else {
                    draw_strip(&screen, &config, running, starts);
                }
            }
        }
        if strip_due.is_some_and(|due| now >= due) {
            strip_due = None;
            draw_strip(&screen, &config, running, starts);
        }

        if false_running.is_some_and(|due| now >= due) {
            false_running = None;
            if !running {
                draw_strip(&screen, &config, true, starts);
            }
        }
        if late_tick.is_some_and(|due| now >= due) {
            late_tick = None;
            tick += 1;
            say_tick(&config, tick);
        }

        let ticking = running
            || more_ticks > 0
            || (now >= 2000 && config.faults & fault::TICKS_WHEN_STOPPED != 0)
            || (has_run && config.faults & fault::TICKS_AFTER_STOP != 0);
        let dead = config.faults & fault::NO_TICKS != 0
            || (tick >= 5 && config.faults & fault::TICKS_DIE != 0);
        if ticking && !dead && now >= next_tick {
            tick = if config.faults & fault::TICKS_REPEAT != 0 {
                1
            } else {
                tick + 1
            };
            say_tick(&config, tick);
            next_tick = now + 100;
            if !running {
                more_ticks = more_ticks.saturating_sub(1);
            }
        }

        let mut second = now / 1000;
        if config.faults & fault::CLOCK_STUCK != 0 {
            second = 0;
        }
        if let Some(at) = stopped_at.filter(|_| config.faults & fault::CLOCK_DIES_AFTER_STOP != 0) {
            second = at / 1000;
        }
        if second != shown_second {
            shown_second = second;
            draw_clock(&screen, &config, second);
        }
    }
}
