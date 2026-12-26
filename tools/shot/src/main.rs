//! Writes a picture of the owner's screen on an ordinary computer.
//!
//! ```text
//! cargo run -p shot -- stopped out/shots/view-stopped.png
//! cargo run -p shot -- running out/shots/view-running.png
//! cargo run -p shot -- test-strip out/shots/view-test-strip.png
//! cargo run -p shot -- stopped tools/shot/screens/stopped.txt
//! ```
//!
//! The first word is the scene, the second the file. A name that ends in
//! `.png` gets a picture of 1024 x 768 points; one that ends in `.txt` gets
//! the same screen as 48 lines of text.
//!
//! The picture is made by the code of the screen program itself: the library
//! of floor/screen draws the text, and its painter sets the points with the
//! font of bench/font8x16.bin. Only the PC is missing. So a picture shows
//! what the screen program would draw. It does not show that Pilot OS has
//! started on a PC: for that, take a screenshot of QEMU.
//!
//! The scenes:
//! - `stopped`: after a start, before G. No door has spoken.
//! - `running`: after G. No door has spoken.
//! - `test-strip`: a STRIP and a PAGE that this tool made up, to see every
//!   field of the strip and the view Steps. The warning field says in the
//!   picture itself that no door sent them.
//!
//! Next to this crate lies `barehost/barehost.py`. It goes one step further:
//! it runs the screen program as it was built for Pilot OS, on Linux, with a
//! stand-in for the kernel calls. Its first comment says how.

mod png;

use abi::FB_RGB;
use screen::font::{Frame, HEIGHT, Painter, WIDTH};
use screen::view::{Grid, View};
use std::path::Path;
use std::process::exit;

const SECOND: u64 = 1_000_000_000;

/// The time since 1970 at the start of every scene: a day in 2027. The door
/// sends times that count from 1970 (contract, section 11).
const START_1970: u64 = 1_800_000_000 * SECOND;

/// The scenes this tool can draw.
const SCENES: [&str; 3] = ["stopped", "running", "test-strip"];

/// The screen of a scene as text, and whether its gate is open.
fn scene(name: &str) -> Option<(Box<Grid>, bool)> {
    // Start 1, as on a fresh disk. The machine key is not shown anywhere.
    let mut view = View::new(1, [0; 32]);
    let (open, now) = match name {
        "stopped" => (false, 12 * SECOND),
        "running" => (true, 34 * SECOND),
        "test-strip" => {
            // The view then asks for the steps. Here nobody hears it.
            view.msg(&test_strip(), &mut Vec::new());
            view.msg(&test_page(), &mut Vec::new());
            (true, 100 * SECOND)
        }
        _ => return None,
    };
    view.gate(open);
    let mut grid = Box::new([[b' '; 128]; 48]);
    // The two clocks of the kernel call TIME: since the start, since 1970.
    view.draw((now, START_1970 + now), &mut grid);
    Some((grid, open))
}

/// A STRIP message (section 11) with the examples of sections 9.1 and 13.1.
/// No door sent it, and the picture says so where a warning would stand.
fn test_strip() -> Vec<u8> {
    rt::Put::new(abi::kinds::screen::STRIP, 0)
        .u64(2) // starts
        .u8(0) // older
        .u64(1234) // code_no
        .raw(&[0x7f, 0x3a, 0x9c, 0x21, 0xd0, 0xb4, 0xe6, 0xf8]) // code
        .u16(1) // waiting
        .u16(2) // two worlds: state, step, moment, saved_at
        .u8(2)
        .u32(12)
        .u32(57)
        .u64(START_1970 + 97 * SECOND)
        .u8(1)
        .u32(3)
        .u32(4)
        .u64(START_1970 + 40 * SECOND)
        .str(b"bank 12.34 of 100.00") // totals
        .str(b"TEST PICTURE: NO DOOR SENT THIS") // alert
        .done()
}

/// A PAGE of the view Steps (section 11), in the form of floor/door.
fn test_page() -> Vec<u8> {
    let lines: [&[u8]; 3] = [
        b"step 12    -            running        run make",
        b"-          moment 57    back           (before: moment 58) the build broke after the second patch",
        b"step 11    moment 58    exit 1         run printf 'a\\n'; false\n# a line break in a command shows",
    ];
    let mut m = rt::Put::new(abi::kinds::screen::PAGE, 0)
        .u8(1) // view: Steps
        .u32(0) // the first line of this page
        .u32(3) // lines in all
        .u16(3);
    for line in lines {
        m = m.u8(0).u32(57).str(line); // the world, the moment, the text
    }
    m.done()
}

/// The screen as 48 lines of text, without the spaces at their ends.
fn text(grid: &Grid) -> String {
    grid.iter()
        .map(|row| String::from_utf8_lossy(row).trim_end().to_string() + "\n")
        .collect()
}

/// The screen as a PNG picture of 1024 x 768 points.
fn picture(grid: &Grid, open: bool) -> Vec<u8> {
    let mut points = vec![0u32; WIDTH * HEIGHT];
    let mut frame = Frame::new(&mut points, WIDTH, WIDTH, FB_RGB).expect("a screen of 1024 x 768");
    let mut painter = Painter::new();
    painter.clear(&mut frame);
    painter.paint(grid, open, &mut frame);
    // In memory a point is red, green, blue, unused. PNG takes the first three.
    let rgb: Vec<u8> = points
        .iter()
        .flat_map(|point| point.to_le_bytes().into_iter().take(3))
        .collect();
    png::encode(WIDTH as u32, HEIGHT as u32, &rgb)
}

fn usage() -> ! {
    eprintln!("usage: cargo run -p shot -- SCENE FILE.png    (or FILE.txt for the screen as text)");
    eprintln!("scenes: {}", SCENES.join(", "));
    exit(2)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [name, path] = &args[..] else { usage() };
    let Some((grid, open)) = scene(name) else {
        usage()
    };
    let bytes = match Path::new(path).extension().and_then(|e| e.to_str()) {
        Some("png") => picture(&grid, open),
        Some("txt") => text(&grid).into_bytes(),
        _ => usage(),
    };
    if let Some(folder) = Path::new(path).parent()
        && let Err(error) = std::fs::create_dir_all(folder)
    {
        eprintln!("cannot make the folder {}: {error}", folder.display());
        exit(1);
    }
    if let Err(error) = std::fs::write(path, &bytes) {
        eprintln!("cannot write {path}: {error}");
        exit(1);
    }
    println!("{path}: the scene {name}, {} bytes", bytes.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The screens as text, kept in the repository. They show a reader what
    /// each scene looks like, and this test fails when the screen changes.
    /// To write them again:
    /// `cargo run -p shot -- stopped tools/shot/screens/stopped.txt`, and so on.
    #[test]
    fn screens_are_the_ones_kept_in_the_repository() {
        for name in SCENES {
            let path = format!("{}/screens/{name}.txt", env!("CARGO_MANIFEST_DIR"));
            let kept = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("cannot read {path}: {e}"));
            let (grid, _) = scene(name).unwrap();
            assert!(
                text(&grid) == kept,
                "the scene {name} is no longer what {path} holds. It is now:\n{}",
                text(&grid)
            );
        }
    }

    #[test]
    fn unknown_scene_is_refused() {
        assert!(scene("").is_none());
        assert!(scene("Stopped").is_none());
        assert!(scene("stopped ").is_none());
    }

    #[test]
    fn picture_holds_the_points_of_the_painter() {
        for name in SCENES {
            let (grid, open) = scene(name).unwrap();
            let (width, height, rgb) = png::tests::decode(&picture(&grid, open));
            assert_eq!((width, height), (1024, 768));
            // Read the picture as the test harness reads a screenshot: each
            // block of 8 x 16 points is one character of the font, in the
            // colours of its row.
            let mut read = Box::new([[0u8; 128]; 48]);
            for (y, row) in read.iter_mut().enumerate() {
                let (text, ground) = screen::font::colours(y, open);
                for (x, cell) in row.iter_mut().enumerate() {
                    let mut glyph = [0u8; 16];
                    for (line, bits) in glyph.iter_mut().enumerate() {
                        for n in 0..8 {
                            let at = ((y * 16 + line) * 1024 + x * 8 + n) * 3;
                            let colour = &rgb[at..at + 3];
                            assert!(colour == text || colour == ground, "{name}: point {at}");
                            *bits |= u8::from(colour == text) << (7 - n);
                        }
                    }
                    let found = screen::font::FONT
                        .chunks(16)
                        .position(|shape| shape == glyph)
                        .unwrap_or_else(|| panic!("{name}: cell {x},{y} is no character"));
                    *cell = 0x20 + found as u8;
                }
            }
            assert!(
                read == grid,
                "{name}: the picture does not read back as its text"
            );
        }
    }
}
