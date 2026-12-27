//! Test helper of the screen library: views, STRIP messages, and rows of the
//! grid as text.
// Each test file uses its own part of this helper.
#![allow(dead_code, unused_imports)]

use rt::Put;
pub use screen::view::{Do, Grid, View};

pub const SECOND: u64 = 1_000_000_000;

/// The numbers of `state` in a STRIP message, as the strip reads them.
pub const EMPTY: u8 = 0;
pub const PAUSED: u8 = 1;
pub const RUNNING: u8 = 2;
pub const BROKEN: u8 = 3;

/// A view as the screen program makes it at start 1: stopped, no door yet.
pub fn view() -> View {
    View::new(1, [0; 32])
}

/// What these tests add to the time since the start to get the time since
/// 1970, as the kernel call TIME gives it in rdx: a day in 2027. Counted in
/// spans of two seconds it is an odd number, so a test notices when the two
/// warnings of the strip take their turns on the wrong clock.
pub const SINCE_1970: u64 = 1_800_000_002 * SECOND;

/// The screen of a view, `now` after the start. The grid starts as rubbish,
/// so a test also sees whether `draw` writes every cell.
pub fn drawn(view: &View, now: u64) -> Box<Grid> {
    drawn_at(view, (now, SINCE_1970 + now))
}

/// The screen of a view at these two times: since the start, since 1970.
pub fn drawn_at(view: &View, now: (u64, u64)) -> Box<Grid> {
    let mut grid = Box::new([[0xEE; 128]; 48]);
    view.draw(now, &mut grid);
    grid
}

/// Gives a view one message of the door, any but GOOK. The only thing that it
/// makes the view ask for is the list of steps, after the first STRIP.
pub fn tell(view: &mut View, m: &[u8]) {
    let mut out = Vec::new();
    view.msg(m, &mut out);
    if !out.is_empty() {
        assert_eq!(
            out,
            [show()],
            "a message of the door made the view ask for this"
        );
    }
}

/// SHOW (section 11): a page of a view, or in view 2 the card of a send.
pub fn show_of(view: u8, first: u32, send: u32) -> Do {
    let m = Put::new(abi::kinds::screen::SHOW, 0);
    Do::Msg(m.u8(view).u32(first).u8(0).u32(send).done())
}

/// The newest steps: what the first STRIP makes the view ask for.
pub fn show() -> Do {
    show_of(1, 0, 0)
}

/// A line of a PAGE: the world, the key and the text.
pub type Line<'a> = (u8, u32, &'a [u8]);

/// A PAGE: these lines are those from number `first` on, of `total`.
pub fn page_of(view: u8, first: u32, total: u32, lines: &[Line]) -> Vec<u8> {
    let m = Put::new(abi::kinds::screen::PAGE, 0).u8(view);
    let mut m = m.u32(first).u32(total).u16(lines.len() as u16);
    for (world, key, line) in lines {
        m = m.u8(*world).u32(*key).str(line);
    }
    m.done()
}

/// A PAGE with all steps that there are.
pub fn page(lines: &[Line]) -> Vec<u8> {
    page_of(1, 0, lines.len() as u32, lines)
}

// The codes of the keys that the tests press. A key going up sends its code plus `UP`.
pub const UP: u8 = 0x80;
pub const G: u8 = 0x22;
pub const LEFT_SHIFT: u8 = 0x2A;
pub const F12: u8 = 0x58;
pub const ENTER: &[u8] = &[0x1C, 0x9C];
pub const ESC: &[u8] = &[0x01, 0x81];
pub const BACKSPACE: &[u8] = &[0x0E, 0x8E];
pub const HOME: &[u8] = &[0xE0, 0x47, 0xE0, 0xC7];
pub const ARROW_UP: &[u8] = &[0xE0, 0x48, 0xE0, 0xC8];
pub const PAGE_UP: &[u8] = &[0xE0, 0x49, 0xE0, 0xC9];
pub const END: &[u8] = &[0xE0, 0x4F, 0xE0, 0xCF];
pub const ARROW_DOWN: &[u8] = &[0xE0, 0x50, 0xE0, 0xD0];
pub const PAGE_DOWN: &[u8] = &[0xE0, 0x51, 0xE0, 0xD1];

/// The US layout, written down a second time for the test: the code of each
/// character key, its character, and its character with Shift.
pub const LAYOUT: &[(u8, char, char)] = &[
    (0x02, '1', '!'),
    (0x03, '2', '@'),
    (0x04, '3', '#'),
    (0x05, '4', '$'),
    (0x06, '5', '%'),
    (0x07, '6', '^'),
    (0x08, '7', '&'),
    (0x09, '8', '*'),
    (0x0A, '9', '('),
    (0x0B, '0', ')'),
    (0x0C, '-', '_'),
    (0x0D, '=', '+'),
    (0x10, 'q', 'Q'),
    (0x11, 'w', 'W'),
    (0x12, 'e', 'E'),
    (0x13, 'r', 'R'),
    (0x14, 't', 'T'),
    (0x15, 'y', 'Y'),
    (0x16, 'u', 'U'),
    (0x17, 'i', 'I'),
    (0x18, 'o', 'O'),
    (0x19, 'p', 'P'),
    (0x1A, '[', '{'),
    (0x1B, ']', '}'),
    (0x1E, 'a', 'A'),
    (0x1F, 's', 'S'),
    (0x20, 'd', 'D'),
    (0x21, 'f', 'F'),
    (0x22, 'g', 'G'),
    (0x23, 'h', 'H'),
    (0x24, 'j', 'J'),
    (0x25, 'k', 'K'),
    (0x26, 'l', 'L'),
    (0x27, ';', ':'),
    (0x28, '\'', '"'),
    (0x29, '`', '~'),
    (0x2B, '\\', '|'),
    (0x2C, 'z', 'Z'),
    (0x2D, 'x', 'X'),
    (0x2E, 'c', 'C'),
    (0x2F, 'v', 'V'),
    (0x30, 'b', 'B'),
    (0x31, 'n', 'N'),
    (0x32, 'm', 'M'),
    (0x33, ',', '<'),
    (0x34, '.', '>'),
    (0x35, '/', '?'),
    (0x39, ' ', ' '),
];

/// The codes that a keyboard sends when somebody types this text.
pub fn codes(text: &str) -> Vec<u8> {
    let mut codes = Vec::new();
    for c in text.chars() {
        let (code, plain, _) = *LAYOUT
            .iter()
            .find(|(_, plain, shifted)| c == *plain || c == *shifted)
            .unwrap();
        if c == plain {
            codes.extend([code, code | UP]);
        } else {
            codes.extend([LEFT_SHIFT, code, code | UP, LEFT_SHIFT | UP]);
        }
    }
    codes
}

/// Most keys need no random bytes.
pub fn no_random(_: &mut [u8]) {
    panic!("the view asked for random bytes");
}

/// Presses keys, and gives what the view asks for.
pub fn press_with(view: &mut View, codes: &[u8], random: &mut dyn FnMut(&mut [u8])) -> Vec<Do> {
    let mut out = Vec::new();
    for code in codes {
        view.key(*code, 0, random, &mut out);
    }
    out
}

pub fn press(view: &mut View, codes: &[u8]) -> Vec<Do> {
    press_with(view, codes, &mut no_random)
}

/// The rows `first` to `last` without the spaces at their ends.
pub fn rows(grid: &Grid, first: usize, last: usize) -> Vec<String> {
    let row = |row| line(grid, row).trim_end().to_string();
    (first..=last).map(row).collect()
}

/// One row of the grid as text.
pub fn line(grid: &Grid, row: usize) -> String {
    String::from_utf8(grid[row].to_vec()).expect("a cell holds a byte that is not ASCII")
}

/// The columns `first` to `last` of a row, both counted, as section 13.1
/// names them.
pub fn cells(grid: &Grid, row: usize, first: usize, last: usize) -> String {
    line(grid, row)[first..=last].to_string()
}

/// A row of 128 characters: spaces, with each text at its column.
pub fn row(texts: &[(usize, &str)]) -> String {
    let mut cells = vec![b' '; 128];
    for (column, text) in texts {
        cells[*column..*column + text.len()].copy_from_slice(text.as_bytes());
    }
    String::from_utf8(cells).unwrap()
}

/// The fields of a STRIP message (section 11).
#[derive(Clone)]
pub struct Strip {
    pub starts: u64,
    pub older: u8,
    pub code_no: u64,
    pub code: [u8; 8],
    pub waiting: u16,
    pub worlds: Vec<(u8, u32, u32, u64)>, // state, step, moment, saved_at (counts from 1970)
    pub totals: Vec<u8>,
    pub alert: Vec<u8>,
}

impl Strip {
    /// A strip with nothing to say: no world, no record, no warning.
    pub fn quiet() -> Strip {
        Strip {
            starts: 1,
            older: 0,
            code_no: 0,
            code: [0; 8],
            waiting: 0,
            worlds: Vec::new(),
            totals: Vec::new(),
            alert: Vec::new(),
        }
    }

    /// The message as the door would send it: the fields of section 11, one
    /// after another.
    pub fn message(&self) -> Vec<u8> {
        let mut put = Put::new(abi::kinds::screen::STRIP, 0)
            .u64(self.starts)
            .u8(self.older)
            .u64(self.code_no)
            .raw(&self.code)
            .u16(self.waiting)
            .u16(self.worlds.len() as u16);
        for (state, step, moment, saved_at) in &self.worlds {
            put = put.u8(*state).u32(*step).u32(*moment).u64(*saved_at);
        }
        put.str(&self.totals).str(&self.alert).done()
    }

    /// A view that has got this message.
    pub fn shown(&self) -> View {
        let mut view = view();
        tell(&mut view, &self.message());
        view
    }
}

/// Row 46 counts the messages of the door that could not be read, as long as
/// nothing else has to be said there.
pub fn check_dropped(grid: &Grid, dropped: u32, what: &str) {
    let wanted = match dropped {
        0 => String::new(),
        n => format!("  {n} messages of the door could not be read"),
    };
    assert_eq!(line(grid, 46).trim_end(), wanted, "{what}");
}
