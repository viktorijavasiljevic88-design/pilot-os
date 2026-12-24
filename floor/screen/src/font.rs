//! The font, the colours, and the points on the screen.
//!
//! The screen program draws the grid with this code, and tools/shot writes
//! its pictures with it. The test harness reads screenshots by comparing
//! blocks of 8 x 16 points with the same font file, so the colours here are
//! part of what the tests rely on.

use crate::strip;
use crate::view::Grid;
use abi::{FB_BGR, FB_RGB};

/// 95 glyphs of 8 x 16 points for the characters 0x20 to 0x7E, 16 bytes
/// each, one byte per row from top to bottom, bit 7 the leftmost point.
/// tools/fontdump made the file from the Spleen font (bench/font8x16.LICENSE).
pub static FONT: &[u8; 95 * GLYPH_H] = include_bytes!("../../../bench/font8x16.bin");

/// A character is 8 points wide and 16 high (section 13.1).
pub const GLYPH_W: usize = 8;
pub const GLYPH_H: usize = 16;
/// The grid of 128 x 48 characters needs 1024 x 768 points.
pub const WIDTH: usize = 128 * GLYPH_W;
pub const HEIGHT: usize = 48 * GLYPH_H;

/// A colour: red, green, blue. The numbers are those of section 13.1. The
/// test harness has the same ones in its table.
pub type Rgb = [u8; 3];
pub const WHITE: Rgb = [255, 255, 255];
pub const RED: Rgb = [170, 0, 0];
pub const BLUE: Rgb = [0, 0, 170];
pub const GREY: Rgb = [192, 192, 192];
pub const BLACK: Rgb = [0, 0, 0];

/// The colours of a row: first the text, then the ground behind it.
/// The strip is white on blue while running and white on red while stopped
/// (section 13.1). The other rows are grey on black.
pub fn colours(row: usize, open: bool) -> (Rgb, Rgb) {
    match (strip::DRAWN && row < strip::ROWS, open) {
        (true, true) => (WHITE, BLUE),
        (true, false) => (WHITE, RED),
        (false, _) => (GREY, BLACK),
    }
}

/// A framebuffer: four bytes for each point, `stride` points in each line.
pub struct Frame<'a> {
    points: &'a mut [u32],
    stride: usize,
    format: u32,
}

impl<'a> Frame<'a> {
    /// `width`, `stride` and `format` as the kernel gives them in `StartInfo`.
    /// Refuses a screen that the grid does not fit on, and a format that is
    /// neither `FB_RGB` nor `FB_BGR`. After that no drawing can leave `points`.
    pub fn new(
        points: &'a mut [u32],
        width: usize,
        stride: usize,
        format: u32,
    ) -> Result<Frame<'a>, &'static str> {
        if format != FB_RGB && format != FB_BGR {
            return Err("the screen has a colour format that this program does not know");
        }
        if width < WIDTH || stride < width || points.len() / stride < HEIGHT {
            return Err("the screen is smaller than 1024 x 768 points");
        }
        Ok(Frame {
            points,
            stride,
            format,
        })
    }

    /// A colour as the four bytes of a point: red, green, blue, unused; or
    /// blue, green, red, unused.
    fn point(&self, [red, green, blue]: Rgb) -> u32 {
        if self.format == FB_BGR {
            u32::from_le_bytes([blue, green, red, 0])
        } else {
            u32::from_le_bytes([red, green, blue, 0])
        }
    }
}

/// Draws grids and remembers what is on the screen, so that only the cells
/// that changed are drawn again.
pub struct Painter {
    shown: Grid,
    open: bool,
    all: bool, // nothing of `shown` is on the screen: draw every cell
}

impl Painter {
    pub const fn new() -> Painter {
        Painter {
            shown: [[b' '; 128]; 48],
            open: false,
            all: true,
        }
    }

    /// Fills the whole screen with the ground colour of the rows below the
    /// strip. What the firmware left there must not stay next to the grid.
    pub fn clear(&mut self, to: &mut Frame) {
        let ground = to.point(BLACK);
        to.points.fill(ground);
        self.all = true;
    }

    /// Draws the cells of `grid` that are not on the screen yet. `open` is
    /// the state of the gate: it gives the strip its colour.
    pub fn paint(&mut self, grid: &Grid, open: bool, to: &mut Frame) {
        for (y, row) in grid.iter().enumerate() {
            let pair = colours(y, open);
            // A row that changes its colours is drawn again as a whole.
            let all = self.all || pair != colours(y, self.open);
            for (x, &character) in row.iter().enumerate() {
                if all || character != self.shown[y][x] {
                    cell(to, x, y, character, pair);
                }
            }
        }
        self.shown = *grid;
        self.open = open;
        self.all = false;
    }
}

impl Default for Painter {
    fn default() -> Painter {
        Painter::new()
    }
}

/// Draws one character of the grid.
fn cell(to: &mut Frame, x: usize, y: usize, character: u8, (text, ground): (Rgb, Rgb)) {
    // A byte without a glyph must not look like a space: it shows as a full
    // block. `View` never puts such a byte into a grid.
    let glyph: &[u8] = match character.checked_sub(0x20) {
        Some(n) if n < 95 => &FONT[usize::from(n) * GLYPH_H..][..GLYPH_H],
        _ => &[0xFF; GLYPH_H],
    };
    let (text, ground) = (to.point(text), to.point(ground));
    for (line, bits) in glyph.iter().enumerate() {
        let start = (y * GLYPH_H + line) * to.stride + x * GLYPH_W;
        for (n, point) in to.points[start..start + GLYPH_W].iter_mut().enumerate() {
            *point = if bits & (0x80 >> n) != 0 {
                text
            } else {
                ground
            };
        }
    }
}
