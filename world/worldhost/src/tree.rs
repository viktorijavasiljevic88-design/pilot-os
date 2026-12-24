//! Reads a folder of the host as the seed of a world: every folder, file and
//! link below it, with its rights. Links are kept as links, never followed.

use crate::first::{Entry, Kind};
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::Path;

/// All entries below `root`, sorted by path. The paths start with `/`.
/// Anything that is not a folder, a file or a link (a device, a pipe) is an
/// error: a seed cannot hold it.
pub fn read_folder(root: &Path) -> io::Result<Vec<Entry>> {
    if !fs::metadata(root)?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            format!("{} is not a folder", root.display()),
        ));
    }
    let mut found = Vec::new();
    walk(root, b"", &mut found)?;
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(found)
}

fn walk(folder: &Path, inside: &[u8], found: &mut Vec<Entry>) -> io::Result<()> {
    for item in fs::read_dir(folder)? {
        let item = item?;
        let mut path = inside.to_vec();
        path.push(b'/');
        path.extend_from_slice(item.file_name().as_bytes());
        let full = item.path();
        let meta = fs::symlink_metadata(&full)?;
        let kind = meta.file_type();
        let mode = (meta.permissions().mode() & 0o7777) as u16;
        if kind.is_symlink() {
            let to = fs::read_link(&full)?;
            found.push(Entry {
                path,
                mode: 0o777,
                kind: Kind::Link(to.as_os_str().as_bytes().to_vec()),
            });
        } else if kind.is_dir() {
            found.push(Entry {
                path: path.clone(),
                mode,
                kind: Kind::Folder,
            });
            walk(&full, &path, found)?;
        } else if kind.is_file() {
            found.push(Entry {
                path,
                mode,
                kind: Kind::File(fs::read(&full)?),
            });
        } else {
            let what = if kind.is_fifo() {
                "a pipe"
            } else if kind.is_socket() {
                "a socket"
            } else {
                "a device"
            };
            return Err(io::Error::other(format!(
                "{} is {what}; a seed holds only folders, files and links",
                full.display()
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn a_folder_is_read_with_rights_and_links() {
        let root = std::env::temp_dir().join(format!("worldhost-tree-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::create_dir_all(root.join("tmp")).unwrap();
        fs::write(root.join("bin/tool"), b"#!/bin/sh\n").unwrap();
        fs::set_permissions(root.join("bin/tool"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(root.join("tmp"), fs::Permissions::from_mode(0o1777)).unwrap();
        symlink("/bin/tool", root.join("bin/sh")).unwrap();
        symlink("nowhere", root.join("broken")).unwrap();
        let got = read_folder(&root);
        fs::remove_dir_all(&root).unwrap();
        let got = got.unwrap();
        let show: Vec<(String, u16, String)> = got
            .iter()
            .map(|e| {
                let kind = match &e.kind {
                    Kind::Folder => "folder".to_string(),
                    Kind::File(b) => format!("file {}", b.len()),
                    Kind::Link(to) => format!("link {}", String::from_utf8_lossy(to)),
                };
                (String::from_utf8_lossy(&e.path).into_owned(), e.mode, kind)
            })
            .collect();
        let want = [
            ("/bin", 0o755, "folder"),
            ("/bin/sh", 0o777, "link /bin/tool"),
            ("/bin/tool", 0o755, "file 10"),
            ("/broken", 0o777, "link nowhere"),
            ("/tmp", 0o1777, "folder"),
        ];
        assert_eq!(show.len(), want.len());
        for (got, want) in show.iter().zip(want) {
            assert_eq!((got.0.as_str(), got.1, got.2.as_str()), want);
        }
    }

    #[test]
    fn a_file_is_not_a_folder() {
        let file = std::env::temp_dir().join(format!("worldhost-tree-file-{}", std::process::id()));
        fs::write(&file, b"x").unwrap();
        let got = read_folder(&file);
        fs::remove_file(&file).unwrap();
        assert!(got.is_err());
    }
}
