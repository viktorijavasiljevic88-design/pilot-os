//! The image tool: makes the disk of a PC from one JSON file (contract,
//! sections 8.1, 9 and 15.2), or shows what is on such a disk.
//!
//! ```text
//! image CONFIG.json --boot BOOTX64.EFI --worldsys FILE --out DIR [--keys DIR]
//!     writes DIR/disk.img, and DIR/BOOTX64.EFI: the boot file with the world sizes in it.
//!     For a disk without a world --worldsys may be left out
//! image --look DISK [--all]
//!     checks the disk with histfmt and prints its moments and its record
//! ```
//!
//! Paths in the JSON file count from the folder in which the tool runs,
//! which is the root of the repository. The keys of the test servers are read
//! from `bench/keys`, or from the folder after `--keys`.

mod config;
mod disk;
#[allow(dead_code)] // the test helper of that file
#[path = "../../../world/worldhost/src/first.rs"]
mod first;
mod look;
mod make;
#[cfg(test)]
mod tests;
#[path = "../../../world/worldhost/src/tree.rs"]
mod tree;

use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "image CONFIG.json --boot BOOTX64.EFI --worldsys FILE --out DIR [--keys DIR]
image --look DISK [--all]";

/// The words of the command line.
struct Words(Vec<String>);

impl Words {
    /// Takes out `name` and the word behind it.
    fn value(&mut self, name: &str) -> Result<Option<PathBuf>, String> {
        let Some(at) = self.0.iter().position(|word| word == name) else {
            return Ok(None);
        };
        self.0.remove(at);
        if at >= self.0.len() {
            return Err(format!("a name must follow {name}\n{USAGE}"));
        }
        Ok(Some(self.0.remove(at).into()))
    }

    /// Takes out `name`. True if it was there.
    fn flag(&mut self, name: &str) -> bool {
        let before = self.0.len();
        self.0.retain(|word| word != name);
        self.0.len() < before
    }

    /// Nothing but these many words may be left.
    fn rest(self, n: usize) -> Result<Vec<String>, String> {
        let good = self.0.len() == n && self.0.iter().all(|word| !word.starts_with('-'));
        good.then_some(self.0).ok_or(USAGE.to_string())
    }
}

fn work(mut words: Words) -> Result<String, String> {
    if let Some(disk) = words.value("--look")? {
        let all = words.flag("--all");
        words.rest(0)?;
        return look::look(&disk, all);
    }
    let missing = |name: &str| format!("{name} is missing\n{USAGE}");
    let worldsys = words.value("--worldsys")?;
    let boot = words.value("--boot")?.ok_or_else(|| missing("--boot"))?;
    let out = words.value("--out")?.ok_or_else(|| missing("--out"))?;
    let keys = words.value("--keys")?.unwrap_or("bench/keys".into());
    let file = PathBuf::from(words.rest(1)?.remove(0));
    let config = config::read(&make::read(&file)?, &keys);
    let config = config.and_then(|config| make::check_room(&config).map(|()| config));
    let config = config.map_err(|e| format!("{}: {e}", file.display()))?;
    if worldsys.is_none() && config.worlds.iter().any(|world| world.files.is_some()) {
        return Err(missing("--worldsys"));
    }
    make::make(&config, &boot, worldsys.as_deref(), &out)
}

fn main() -> ExitCode {
    match work(Words(std::env::args().skip(1).collect())) {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(text) => {
            eprintln!("image: {text}");
            ExitCode::FAILURE
        }
    }
}
