//! Text into cells of the grid.
//!
//! Every text that reaches the screen goes through `put`, also text that
//! comes from the door, a world or a server. Two rules keep such text from
//! hiding or faking anything:
//!
//! 1. Section 13.1: a byte that is not printable ASCII shows as `\x1b`: a
//!    backslash, an x, two hex digits. A backslash itself shows as `\x5c`.
//!    Shown as it is, the four characters `\x1b` typed by an agent would
//!    look exactly like one escaped byte 0x1b, and two different requests
//!    would look the same on a card. So every picture stands for exactly
//!    one text.
//! 2. A text that is longer than its field is cut, and the last cell of the
//!    field then holds `>`. An escape is never cut in two.

const HEX: &[u8; 16] = b"0123456789abcdef";

/// The mark in the last cell of a field whose text did not fit.
const CUT: u8 = b'>';

/// Writes `text` into `cells` from the left and fills the rest with spaces.
pub fn put(cells: &mut [u8], text: &[u8]) {
    cells.fill(b' ');
    let mut at = 0; // the next free cell
    let mut last = 0; // where the piece before it starts
    for &byte in text {
        let plain = [byte];
        let escape = [
            b'\\',
            b'x',
            HEX[usize::from(byte >> 4)],
            HEX[usize::from(byte & 15)],
        ];
        let piece: &[u8] = if (0x20..0x7F).contains(&byte) && byte != b'\\' {
            &plain
        } else {
            &escape
        };
        let Some(room) = cells.get_mut(at..at + piece.len()) else {
            // The text does not fit. The mark needs the last cell: if a piece
            // sits there, the whole piece goes.
            if at == cells.len() {
                cells[last..].fill(b' ');
            }
            if let Some(end) = cells.last_mut() {
                *end = CUT;
            }
            return;
        };
        room.copy_from_slice(piece);
        last = at;
        at += piece.len();
    }
}
