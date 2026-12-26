//! Writes the first moment of a world (contract, section 8.1) into one file.
//!
//! ```text
//! firstmoment WORLDSYS SEED PAGES NUMBER OUT
//!     WORLDSYS   the world kernel file, linked at 4010_0000
//!     SEED       a folder with the first files of the world
//!     PAGES      the size of the world in pages
//!     NUMBER     the number of the world: 0 or 1
//! ```
//!
//! The file, for floor/history: one page that starts with the registers
//! (`WorldRegs`), then the pages of the world from page 0 up to the last one
//! that is in use. All pages behind them are zero in the world.
//!
//! tools/build.py calls it for the image `world-slice`. When the real image
//! tool exists, it writes moment 0 onto the disk instead (section 8.1).

#[allow(dead_code)] // the test helper of that file
#[path = "../../../world/worldhost/src/first.rs"]
mod first;
#[path = "../../../world/worldhost/src/tree.rs"]
mod tree;

use abi::{WORLDS, WorldRegs};
use std::path::Path;
use std::process::ExitCode;

fn work(arguments: &[String]) -> Result<String, String> {
    let [worldsys, seed, pages, number, out] = arguments else {
        return Err("write: firstmoment WORLDSYS SEED PAGES NUMBER OUT".into());
    };
    let pages: u32 = pages.parse().map_err(|_| "PAGES is not a number")?;
    let number: u32 = number.parse().map_err(|_| "NUMBER is not a number")?;
    if number >= WORLDS {
        return Err(format!("there is no world {number}"));
    }
    let kernel = std::fs::read(worldsys).map_err(|e| format!("cannot read {worldsys}: {e}"))?;
    let files =
        tree::read_folder(Path::new(seed)).map_err(|e| format!("cannot read {seed}: {e}"))?;

    let mut memory = vec![0u8; pages as usize * first::PAGE as usize];
    let (wire, name) = (abi::W_WORLD + number, format!("world {number}"));
    let (regs, plan) =
        first::first_moment(pages, wire, name.as_bytes(), &kernel, &files, &mut memory)
            .map_err(|e| e.to_string())?;
    // SAFETY: WorldRegs is plain numbers without gaps; the bytes are read once, right here.
    let regs = unsafe {
        std::slice::from_raw_parts((&raw const regs).cast::<u8>(), size_of::<WorldRegs>())
    };
    let mut file = vec![0u8; first::PAGE as usize];
    file[..regs.len()].copy_from_slice(regs);
    file.extend_from_slice(&memory[..plan.free_page as usize * first::PAGE as usize]);
    std::fs::write(out, &file).map_err(|e| format!("cannot write {out}: {e}"))?;
    Ok(format!(
        "{} files, folders and links; {} of {pages} pages in use",
        files.len(),
        plan.free_page
    ))
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match work(&arguments) {
        Ok(text) => {
            println!("firstmoment: {text}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("firstmoment: {why}");
            ExitCode::FAILURE
        }
    }
}
