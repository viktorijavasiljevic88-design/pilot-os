//! The font, the colours and the points: what reaches the screen.
//!
//! The tests read a painted screen back the way the test harness reads a
//! screenshot: they compare each block of 8 x 16 points with the font.

mod common;

use abi::{FB_BGR, FB_RGB};
use common::*;
use screen::font::{FONT, Frame, Painter};

// The colours, written down a second time for the test. The harness agent
// is told these numbers: red, green, blue.
const WHITE: [u8; 3] = [255, 255, 255];
const RED: [u8; 3] = [170, 0, 0];
const BLUE: [u8; 3] = [0, 0, 170];
const GREY: [u8; 3] = [192, 192, 192];
const BLACK: [u8; 3] = [0, 0, 0];

/// The colours a row must have: text, then ground.
fn pair(row: usize, open: bool) -> ([u8; 3], [u8; 3]) {
    match (row < 2, open) {
        (true, false) => (WHITE, RED),
        (true, true) => (WHITE, BLUE),
        (false, _) => (GREY, BLACK),
    }
}

/// A point that the painter never writes: its unused byte is not zero.
const UNTOUCHED: u32 = 0xEE12_3456;

/// A screen for the tests.
struct Screen {
    points: Vec<u32>,
    width: usize,
    stride: usize,
    format: u32,
}

impl Screen {
    fn new(width: usize, stride: usize, height: usize, format: u32) -> Screen {
        Screen {
            points: vec![UNTOUCHED; stride * height],
            width,
            stride,
            format,
        }
    }

    /// The usual one: 1024 x 768 points, bytes red, green, blue.
    fn usual() -> Screen {
        Screen::new(1024, 1024, 768, FB_RGB)
    }

    fn frame(&mut self) -> Frame<'_> {
        Frame::new(&mut self.points, self.width, self.stride, self.format).unwrap()
    }

    fn paint(&mut self, painter: &mut Painter, grid: &Grid, open: bool) {
        painter.paint(grid, open, &mut self.frame());
    }

    /// Makes every point untouched again, so that the next drawing shows.
    fn forget(&mut self) {
        self.points.fill(UNTOUCHED);
    }

    /// The colour of a point as red, green, blue. `None` if it was not drawn.
    fn colour(&self, x: usize, y: usize) -> Option<[u8; 3]> {
        let point = self.points[y * self.stride + x];
        if point == UNTOUCHED {
            return None;
        }
        let [first, green, third, unused] = point.to_le_bytes();
        assert_eq!(unused, 0, "the unused byte of a point");
        Some(if self.format == FB_BGR {
            [third, green, first]
        } else {
            [first, green, third]
        })
    }

    /// Was any point of this cell drawn?
    fn touched(&self, column: usize, row: usize) -> bool {
        (0..16).any(|line| (0..8).any(|n| self.colour(column * 8 + n, row * 16 + line).is_some()))
    }

    /// Reads one cell: which character of the font is it, in these colours?
    fn read(&self, column: usize, row: usize, (text, ground): ([u8; 3], [u8; 3])) -> u8 {
        let mut glyph = [0u8; 16];
        for (line, bits) in glyph.iter_mut().enumerate() {
            for n in 0..8 {
                let colour = self.colour(column * 8 + n, row * 16 + line);
                if colour == Some(text) {
                    *bits |= 0x80 >> n;
                } else {
                    assert_eq!(
                        colour,
                        Some(ground),
                        "cell {column},{row}: a point that is neither text nor ground"
                    );
                }
            }
        }
        let found: Vec<usize> = (0..95).filter(|i| FONT[i * 16..][..16] == glyph).collect();
        assert_eq!(
            found.len(),
            1,
            "cell {column},{row} is no character of the font"
        );
        0x20 + found[0] as u8
    }

    /// Reads the whole grid back.
    fn read_all(&self, open: bool) -> Box<Grid> {
        let mut grid = Box::new([[0u8; 128]; 48]);
        for (y, row) in grid.iter_mut().enumerate() {
            for (x, cell) in row.iter_mut().enumerate() {
                *cell = self.read(x, y, pair(y, open));
            }
        }
        grid
    }
}

#[test]
fn font_has_95_different_glyphs() {
    assert_eq!(FONT.len(), 95 * 16);
    let glyph = |c: u8| &FONT[(c - 0x20) as usize * 16..][..16];
    // A space has no point. Every other character has some.
    assert!(glyph(b' ').iter().all(|row| *row == 0));
    for c in 0x21..=0x7Eu8 {
        assert!(
            glyph(c).iter().any(|row| *row != 0),
            "{:?} is empty",
            c as char
        );
        // Two characters that look the same could not be told apart on a screenshot.
        for other in 0x20..c {
            assert_ne!(
                glyph(c),
                glyph(other),
                "{:?} and {:?}",
                c as char,
                other as char
            );
        }
    }
}

#[test]
fn colours_are_the_ones_the_harness_is_told() {
    use screen::font;
    assert_eq!(font::WHITE, WHITE);
    assert_eq!(font::RED, RED);
    assert_eq!(font::BLUE, BLUE);
    assert_eq!(font::GREY, GREY);
    assert_eq!(font::BLACK, BLACK);
    for row in 0..48 {
        for open in [false, true] {
            assert_eq!(
                font::colours(row, open),
                pair(row, open),
                "row {row}, open {open}"
            );
        }
    }
}

#[test]
fn picture_reads_back_as_the_grid() {
    for open in [false, true] {
        let mut view = example_view();
        view.gate(open);
        let grid = drawn(&view, 12 * SECOND);
        let mut screen = Screen::usual();
        screen.paint(&mut Painter::new(), &grid, open);
        let back = screen.read_all(open);
        for row in 0..48 {
            assert_eq!(line(&back, row), line(&grid, row), "row {row}, open {open}");
        }
        // Rows 0 and 1 hold only white and red (or blue), the others only grey and black.
        for y in 0..768 {
            let (text, ground) = pair(y / 16, open);
            for x in 0..1024 {
                let colour = screen.colour(x, y).expect("a point was not drawn");
                assert!(
                    colour == text || colour == ground,
                    "point {x},{y}: {colour:?}"
                );
            }
        }
    }
}

/// A view with every field of the strip filled.
fn example_view() -> View {
    Strip {
        starts: 2,
        code_no: 1234,
        code: [0x7f, 0x3a, 0x9c, 0x21, 0xd0, 0xb4, 0xe6, 0xf8],
        waiting: 1,
        worlds: vec![
            (RUNNING, 12, 57, SINCE_1970 + 9 * SECOND),
            (BROKEN, 3, 4, SINCE_1970),
        ],
        totals: b"bank 12.34 of 100.00 \x1b".to_vec(),
        ..Strip::quiet()
    }
    .shown()
}

#[test]
fn strip_is_white_on_red_while_stopped_and_white_on_blue_while_running() {
    let view = view();
    let grid = drawn(&view, 0);
    let mut screen = Screen::usual();
    screen.paint(&mut Painter::new(), &grid, false);
    // The points as they lie in memory: red, green, blue, unused.
    let red = u32::from_le_bytes([170, 0, 0, 0]);
    let white = u32::from_le_bytes([255, 255, 255, 0]);
    let strip = &screen.points[..32 * 1024];
    assert!(strip.iter().all(|p| *p == red || *p == white));
    assert!(strip.contains(&red) && strip.contains(&white));
    // Column 127 of row 0 is empty: all ground.
    assert_eq!(screen.colour(1023, 0), Some(RED));

    let mut running = Screen::usual();
    running.paint(&mut Painter::new(), &grid, true);
    let blue = u32::from_le_bytes([0, 0, 170, 0]);
    let strip = &running.points[..32 * 1024];
    assert!(strip.iter().all(|p| *p == blue || *p == white));
    assert!(strip.contains(&blue) && strip.contains(&white));

    // Below the strip: grey on black, whatever the gate does.
    let grey = u32::from_le_bytes([192, 192, 192, 0]);
    for screen in [&screen, &running] {
        let body = &screen.points[32 * 1024..];
        assert!(body.iter().all(|p| *p == 0 || *p == grey));
        assert!(body.contains(&0) && body.contains(&grey));
    }
}

#[test]
fn both_colour_formats_give_the_same_picture() {
    let grid = drawn(&view(), 0);
    let mut rgb = Screen::new(1024, 1024, 768, FB_RGB);
    let mut bgr = Screen::new(1024, 1024, 768, FB_BGR);
    rgb.paint(&mut Painter::new(), &grid, false);
    bgr.paint(&mut Painter::new(), &grid, false);
    for y in 0..768 {
        for x in 0..1024 {
            assert_eq!(rgb.colour(x, y), bgr.colour(x, y));
        }
    }
    // In memory the first and the third byte change places.
    assert_eq!(rgb.points[1023], u32::from_le_bytes([170, 0, 0, 0]));
    assert_eq!(bgr.points[1023], u32::from_le_bytes([0, 0, 170, 0]));
}

#[test]
fn stride_and_size_of_the_screen_are_honoured() {
    // A bigger screen with lines that are longer than what is seen.
    let (width, stride, height) = (1280, 1344, 800);
    let grid = drawn(&example_view(), 0);
    let mut screen = Screen::new(width, stride, height, FB_BGR);
    let mut painter = Painter::new();
    screen.paint(&mut painter, &grid, false);
    let back = screen.read_all(false);
    for row in 0..48 {
        assert_eq!(line(&back, row), line(&grid, row), "row {row}");
    }
    // The grid is at the top left. Nothing else is drawn.
    for y in 0..height {
        for x in 0..stride {
            let inside = x < 1024 && y < 768;
            assert_eq!(screen.colour(x, y).is_some(), inside, "point {x},{y}");
        }
    }
    // `clear` makes the whole screen black, so that nothing of the firmware
    // stays next to the grid. After it everything is drawn again.
    painter.clear(&mut screen.frame());
    assert!(screen.points.iter().all(|p| *p == 0));
    screen.forget();
    screen.paint(&mut painter, &grid, false);
    for y in 0..768 {
        for x in 0..1024 {
            assert!(screen.colour(x, y).is_some(), "point {x},{y} after clear");
        }
    }
}

#[test]
fn only_cells_that_changed_are_drawn_again() {
    let view = view();
    let first = drawn(&view, 9 * SECOND);
    let mut screen = Screen::usual();
    let mut painter = Painter::new();
    screen.paint(&mut painter, &first, false);

    // The same grid again: not one point is written.
    screen.forget();
    screen.paint(&mut painter, &first, false);
    assert!(screen.points.iter().all(|p| *p == UNTOUCHED));

    // One second later only the clock in the bottom row has changed.
    let second = drawn(&view, 10 * SECOND);
    screen.paint(&mut painter, &second, false);
    let mut changed = 0;
    for row in 0..48 {
        for column in 0..128 {
            let differs = first[row][column] != second[row][column];
            assert_eq!(screen.touched(column, row), differs, "cell {column},{row}");
            changed += usize::from(differs);
            if differs {
                assert_eq!(
                    screen.read(column, row, pair(row, false)),
                    second[row][column]
                );
            }
        }
    }
    // "on for 9 s" became "on for 10 s": the text moved one cell to the left.
    assert!((1..=11).contains(&changed), "{changed} cells changed");
    assert_eq!(
        line(&second, 47).trim_end().rsplit("  ").next(),
        Some("on for 10 s")
    );
}

#[test]
fn change_of_the_gate_draws_the_strip_again_as_a_whole() {
    let mut view = view();
    let stopped = drawn(&view, 0);
    let mut screen = Screen::usual();
    let mut painter = Painter::new();
    screen.paint(&mut painter, &stopped, false);

    view.gate(true);
    let running = drawn(&view, 0);
    screen.forget();
    screen.paint(&mut painter, &running, true);
    for row in 0..48 {
        for column in 0..128 {
            // Rows 0 and 1 change their colour, so every cell of them is
            // drawn. Below them only the cells with another character are.
            let differs = stopped[row][column] != running[row][column];
            assert_eq!(
                screen.touched(column, row),
                row < 2 || differs,
                "cell {column},{row}"
            );
        }
    }
    for column in 0..128 {
        for row in 0..2 {
            assert_eq!(
                screen.read(column, row, (WHITE, BLUE)),
                running[row][column]
            );
        }
    }

    // And back to red.
    view.gate(false);
    screen.forget();
    screen.paint(&mut painter, &drawn(&view, 0), false);
    for column in 0..128 {
        for row in 0..2 {
            assert_eq!(screen.read(column, row, (WHITE, RED)), stopped[row][column]);
        }
    }
}

#[test]
fn byte_without_a_glyph_shows_as_a_full_block() {
    let mut grid = Box::new([[b' '; 128]; 48]);
    let odd = [0x00, 0x1F, 0x7F, 0x80, 0xFF];
    for (column, byte) in odd.iter().enumerate() {
        grid[5][column] = *byte;
    }
    let mut screen = Screen::usual();
    screen.paint(&mut Painter::new(), &grid, false);
    for column in 0..odd.len() {
        for line in 0..16 {
            for n in 0..8 {
                assert_eq!(screen.colour(column * 8 + n, 5 * 16 + line), Some(GREY));
            }
        }
    }
    // The cell after them is a space: all ground.
    assert_eq!(screen.read(odd.len(), 5, (GREY, BLACK)), b' ');
}

#[test]
fn frame_refuses_a_screen_that_does_not_fit() {
    let mut points = vec![0u32; 1344 * 800];
    let mut frame = |width: usize, stride: usize, height: usize, format: u32| {
        Frame::new(&mut points[..stride * height], width, stride, format).is_ok()
    };
    assert!(frame(1024, 1024, 768, FB_RGB));
    assert!(frame(1024, 1024, 768, FB_BGR));
    assert!(frame(1280, 1344, 800, FB_BGR));
    // Formats that UEFI knows and this program does not.
    assert!(!frame(1024, 1024, 768, 2));
    assert!(!frame(1024, 1024, 768, 3));
    assert!(!frame(1024, 1024, 768, u32::MAX));
    // Too narrow, too low, or lines shorter than the screen is wide.
    assert!(!frame(1023, 1024, 768, FB_RGB));
    assert!(!frame(1024, 1024, 767, FB_RGB));
    assert!(!frame(1024, 1023, 768, FB_RGB));
    assert!(!frame(1280, 1024, 800, FB_RGB));
    assert!(!frame(0, 0, 0, FB_RGB));
    assert!(!frame(800, 800, 600, FB_RGB));
    // Fewer points than the numbers promise.
    assert!(Frame::new(&mut points[..1024 * 768 - 1], 1024, 1024, FB_RGB).is_err());
}
