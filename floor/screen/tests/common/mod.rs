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

/// Gives a view one message of the door. The only thing that a message makes
/// the view ask for is the list of steps, after the first STRIP. GOOK will
/// ask for more, when G goes through the door (13.1).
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

/// SHOW (section 11): view 1 from its first line on, no line in full.
pub fn show() -> Do {
    let m = Put::new(abi::kinds::screen::SHOW, 0);
    Do::Msg(m.u8(1).u32(0).u8(0).u32(0).done())
}

/// A PAGE of the view Steps: the world, the key (a moment) and the text of each line.
pub fn page(lines: &[(u8, u32, &[u8])]) -> Vec<u8> {
    let mut m = Put::new(abi::kinds::screen::PAGE, 0)
        .u8(1)
        .u32(0)
        .u32(lines.len() as u32)
        .u16(lines.len() as u16);
    for (world, key, line) in lines {
        m = m.u8(*world).u32(*key).str(line);
    }
    m.done()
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

/// While no door has spoken, this row counts the messages of the door.
pub const DOOR_ROW: usize = 16;

/// Where the messages of the door are counted, after `read` good ones and
/// `dropped` bad ones. `strips` = a good STRIP was one of them: then the view
/// Steps has these rows, and the bottom row names the bad ones.
pub fn check_counts(grid: &Grid, strips: bool, read: u32, dropped: u32, what: &str) {
    if !strips {
        assert_eq!(line(grid, DOOR_ROW), door_line(read, dropped), "{what}");
        return;
    }
    let keys = line(grid, 47);
    let said = format!("   {dropped} messages of the door could not be read   ");
    assert_eq!(keys.contains(&said), dropped > 0, "{what}: {keys:?}");
    assert_eq!(
        keys.contains("could not be read"),
        dropped > 0,
        "{what}: {keys:?}"
    );
}

/// What that row says after `read` good and `dropped` bad messages.
pub fn door_line(read: u32, dropped: u32) -> String {
    if read == 0 && dropped == 0 {
        row(&[(2, "Messages from the door: none")])
    } else {
        row(&[(
            2,
            &format!("Messages from the door: {read} read, {dropped} dropped"),
        )])
    }
}
