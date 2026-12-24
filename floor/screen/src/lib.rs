//! The library half of the screen program (contract, sections 13.1 and 14.1).
//!
//! Nothing here makes a kernel call. So the same code runs inside Pilot OS,
//! in the tests on an ordinary computer, and in tools/shot, which writes
//! pictures of the screen without a PC.
//!
//! | Module  | What it is                                                    |
//! |---------|---------------------------------------------------------------|
//! | `view`  | what the owner sees, as text: the interface of section 14.2    |
//! | `keys`  | the keyboard table: codes of the keyboard to keys (US layout)  |
//! | `font`  | the font, the colours, and the points on the screen            |
//! | `strip` | rows 0 and 1: the fixed columns of 13.1, the STRIP message     |
//! | `body`  | rows 2 to 47 of the first slice; the views and cards come here |
//! | `text`  | text into cells, with the escape rule of 13.1                  |
//!
//! `view` is the module `screen::view` of section 14.2 and holds exactly the
//! interface that is written there. Section 14.1 puts "`view`, keyboard
//! table, font" into floor/screen: these are three modules of this one crate.
//!
//! FIRST SLICE ("first light"). Built: the strip, the key G, the bottom row
//! with its clock. Not built: the four views, the cards, the typing of keys,
//! and every message of the door except STRIP. What is missing is absent; it
//! is not played.
#![no_std]

extern crate alloc;

mod body;
pub mod font;
pub mod keys;
mod strip;
mod text;
pub mod view;

/// Times are nanoseconds (contract, first lines).
const SECOND: u64 = 1_000_000_000;
