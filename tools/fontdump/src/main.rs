//! Writes the font file of Pilot OS from the Spleen 8x16 font.
//!
//! ```text
//! cargo run -p fontdump -- bench/font8x16.bin
//! ```
//!
//! The file holds 95 glyphs, for the characters 0x20 (space) to 0x7E (~) in
//! order. Each glyph is 16 bytes: one byte per row from top to bottom, and
//! bit 7 of a byte is the leftmost point. That makes 1,520 bytes. The glyph
//! of character `c` starts at byte `(c - 0x20) * 16`.
//!
//! The screen program draws with this file and the test harness reads
//! screenshots with it, so both always mean the same points. The file is
//! kept in the repository; a test here fails if it is not what this tool
//! writes.
//!
//! Where the glyphs come from: the library `spleen-font` 0.2.0 (feature
//! `s8x16`) carries the Spleen 8x16 font by Frederic Cambus as a file in the
//! old PSF1 form. The library's own reader gets the head of that file wrong:
//! it takes the two bytes `mode` and `height` the other way round, so it
//! believes that a glyph has 3 rows. (A test below shows it.) So this tool
//! takes only the bytes of the file from the library, `FONT_8X16`, and reads
//! them itself. The Spleen licence (BSD 2-Clause) is kept next to our file,
//! as bench/font8x16.LICENSE.

use spleen_font::FONT_8X16;

const FIRST: u8 = 0x20;
const LAST: u8 = 0x7E;
const ROWS: usize = 16;

/// The parts of a PSF1 file: the glyphs, and for each ASCII code the number
/// of its glyph.
///
/// A PSF1 file is: the bytes 0x36 0x04, a mode byte, the number of rows of a
/// glyph; then the glyphs, one byte per row, bit 7 the leftmost point; then,
/// for each glyph, the 16-bit codes of the characters it stands for, ended by
/// 0xFFFF. In the mode byte, bit 0 says "512 glyphs, not 256" and bit 1 says
/// "the list of characters is there".
fn read_psf1(file: &[u8]) -> (&[u8], [Option<usize>; 128]) {
    assert!(
        file.len() > 4 && file[..2] == [0x36, 0x04],
        "this is not a PSF1 font file"
    );
    let (mode, rows) = (file[2], file[3] as usize);
    assert_eq!(rows, ROWS, "the font does not have 16 rows");
    assert!(mode & 2 != 0, "the font has no list of characters");
    let count = if mode & 1 != 0 { 512 } else { 256 };
    let (glyphs, lists) = file[4..].split_at(count * rows);

    let mut glyph_of = [None; 128];
    let mut glyph = 0;
    let mut single = true; // after 0xFFFE come characters that only count together
    for pair in lists.chunks_exact(2) {
        match u16::from_le_bytes([pair[0], pair[1]]) {
            0xFFFF => {
                glyph += 1;
                single = true;
            }
            0xFFFE => single = false,
            code if code < 128 && single => {
                // A glyph may name a character twice; two glyphs must not name the same one.
                assert!(
                    glyph_of[code as usize].is_none_or(|other| other == glyph),
                    "two glyphs for character {code:#x}"
                );
                glyph_of[code as usize] = Some(glyph);
            }
            _ => {}
        }
    }
    assert_eq!(
        glyph, count,
        "the list of characters does not have one entry per glyph"
    );
    (glyphs, glyph_of)
}

/// The whole file: 95 glyphs of 16 bytes.
fn dump() -> Vec<u8> {
    let (glyphs, glyph_of) = read_psf1(FONT_8X16);
    let mut out = Vec::new();
    for character in FIRST..=LAST {
        let glyph = glyph_of[character as usize]
            .unwrap_or_else(|| panic!("the font has no character {character:#x}"));
        out.extend_from_slice(&glyphs[glyph * ROWS..][..ROWS]);
    }
    out
}

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: cargo run -p fontdump -- bench/font8x16.bin");
        std::process::exit(2);
    };
    let font = dump();
    if let Err(error) = std::fs::write(&path, &font) {
        eprintln!("cannot write {path}: {error}");
        std::process::exit(1);
    }
    println!("{path}: {} glyphs, {} bytes", font.len() / ROWS, font.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glyph(font: &[u8], character: u8) -> &[u8] {
        let at = (character - FIRST) as usize * ROWS;
        &font[at..at + ROWS]
    }

    fn picture(glyph: &[u8]) -> Vec<String> {
        glyph
            .iter()
            .map(|row| format!("{row:08b}").replace('0', ".").replace('1', "#"))
            .collect()
    }

    #[test]
    fn file_in_the_repository_is_what_this_tool_writes() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../bench/font8x16.bin");
        let kept = std::fs::read(path).expect(
            "bench/font8x16.bin is missing: run `cargo run -p fontdump -- bench/font8x16.bin`",
        );
        assert!(
            kept == dump(),
            "bench/font8x16.bin is not what fontdump writes: run it again"
        );
    }

    #[test]
    fn has_95_glyphs_of_16_bytes() {
        assert_eq!(dump().len(), 95 * 16);
    }

    #[test]
    fn rows_run_from_top_to_bottom_and_bit_7_is_the_leftmost_point() {
        // The letter L: a bar on the left side, a foot at the bottom.
        let expected = [
            "........", "........", "##......", "##......", "##......", "##......", "##......",
            "##......", "##......", "##......", "##......", ".######.", "........", "........",
            "........", "........",
        ];
        let font = dump();
        let l = picture(glyph(&font, b'L'));
        assert_eq!(l, expected, "the letter L is:\n{}", l.join("\n"));
    }

    #[test]
    fn every_ascii_glyph_sits_at_its_own_code() {
        // Not needed for the file, but good to know: the font keeps the
        // printable ASCII characters in their order.
        let (_, glyph_of) = read_psf1(FONT_8X16);
        for character in FIRST..=LAST {
            assert_eq!(glyph_of[character as usize], Some(character as usize));
        }
    }

    #[test]
    fn the_librarys_own_reader_gets_this_file_wrong() {
        // This is why the tool reads the file itself. Should the library be
        // corrected one day, this test fails and the tool can become simpler.
        let font = spleen_font::PSF2Font::new(FONT_8X16).unwrap();
        assert_eq!(
            (
                font.width,
                font.height,
                font.bytes_per_glyph,
                font.num_glyphs
            ),
            (8, 3, 3, 256)
        );
    }

    #[test]
    fn space_is_empty_and_every_other_glyph_has_points() {
        let font = dump();
        assert_eq!(glyph(&font, b' '), [0; 16]);
        for character in FIRST + 1..=LAST {
            assert!(
                glyph(&font, character).iter().any(|row| *row != 0),
                "character {character:#x} is empty"
            );
        }
    }

    #[test]
    fn no_two_glyphs_are_the_same() {
        // The harness reads text from screenshots by comparing glyphs, so
        // each character must look different from every other one.
        let font = dump();
        for a in FIRST..=LAST {
            for b in a + 1..=LAST {
                assert_ne!(
                    glyph(&font, a),
                    glyph(&font, b),
                    "{:?} and {:?} look the same",
                    a as char,
                    b as char
                );
            }
        }
    }
}
