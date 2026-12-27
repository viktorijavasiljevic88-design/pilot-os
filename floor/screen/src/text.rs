//! Text into cells of the grid.
//!
//! Every text that reaches the screen goes through here, also text that
//! comes from the door, a world or a server. Three rules keep such text from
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
//! 3. A text that is shown whole (`wrap`) takes as many rows as it needs. A
//!    row that goes on in the next one ends with a single backslash, which
//!    nothing else looks like. A space at the very end shows as `\x20`.

use alloc::vec::Vec;
use core::mem::take;

const HEX: &[u8; 16] = b"0123456789abcdef";

/// The mark in the last cell of a field whose text did not fit.
const CUT: u8 = b'>';

/// The mark at the end of a row that goes on in the next one.
const GOES_ON: u8 = b'\\';

/// So many cells a row of `wrap` takes at most: from column 4 to the edge.
const ROW: usize = 124;

/// The cells that stand for one byte, and how many they are.
fn shown(byte: u8) -> ([u8; 4], usize) {
    if (0x20..0x7F).contains(&byte) && byte != b'\\' {
        return ([byte; 4], 1);
    }
    let digit = |n: u8| HEX[usize::from(n)];
    ([b'\\', b'x', digit(byte >> 4), digit(byte & 15)], 4)
}

/// Writes `text` into `cells` from the left and fills the rest with spaces.
pub fn put(cells: &mut [u8], text: &[u8]) {
    cells.fill(b' ');
    let mut at = 0; // the next free cell
    let mut last = 0; // where the piece before it starts
    for &byte in text {
        let (piece, len) = shown(byte);
        let Some(room) = cells.get_mut(at..at + len) else {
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
        room.copy_from_slice(&piece[..len]);
        last = at;
        at += len;
    }
}

/// Adds a text to `rows` that is shown whole: one row or more.
pub fn wrap(rows: &mut Vec<Vec<u8>>, text: &[u8]) {
    let mut row = Vec::new();
    for (i, &byte) in text.iter().enumerate() {
        let (piece, len) = match byte {
            b' ' if i + 1 == text.len() => (*b"\\x20", 4), // nobody would see it
            _ => shown(byte),
        };
        // The last cell is for the mark.
        if row.len() + len >= ROW {
            row.push(GOES_ON);
            rows.push(take(&mut row));
        }
        row.extend_from_slice(&piece[..len]);
    }
    rows.push(row);
}

/// Shows rows of `wrap` from column `at` on.
pub fn put_rows(to: &mut [[u8; 128]], at: usize, rows: &[Vec<u8>]) {
    for (to, row) in to.iter_mut().zip(rows) {
        to[at..at + row.len()].copy_from_slice(row);
    }
}
