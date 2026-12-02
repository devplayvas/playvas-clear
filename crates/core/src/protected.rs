//! The folders the user protects. Nothing in them, or below them, is
//! removed, moved or renamed by this application.
//!
//! The list is kept in a file of its own. A list that cannot be read is an
//! error, never an empty list: what it protects would otherwise be open to
//! removal without anybody noticing.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The name of the file in the folder of the application.
pub const FILE: &str = "protected.json";

#[derive(Serialize, Deserialize)]
struct Stored {
    folders: Vec<String>,
}

/// Why a folder was not added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Not an absolute path.
    Invalid,
    /// On the list already.
    Listed,
}

/// The protected folders, in the order they were added. A missing file is
/// an empty list; a file that cannot be read or understood is an error.
pub fn read(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let text = match fs::read(dir.join(FILE)) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let stored: Stored = serde_json::from_slice(&text).map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?;
    let folders: Vec<PathBuf> = stored.folders.into_iter().map(PathBuf::from).collect();
    if folders.iter().any(|folder| !usable(folder)) {
        return Err(io::Error::new(ErrorKind::InvalidData, "a protected folder is not an absolute path"));
    }
    Ok(folders)
}

/// Replaces the list. The new list is written beside the old one and then
/// put in its place, so that an interruption leaves one or the other.
pub fn write(dir: &Path, folders: &[PathBuf]) -> io::Result<()> {
    let stored = Stored { folders: folders.iter().map(|folder| folder.to_string_lossy().into_owned()).collect() };
    let text = serde_json::to_vec_pretty(&stored).map_err(io::Error::other)?;
    let fresh = dir.join(format!("{FILE}.new"));
    {
        let mut file = File::create(&fresh)?;
        file.write_all(&text)?;
        file.sync_all()?;
    }
    fs::rename(&fresh, dir.join(FILE))
}

/// Adds a folder to the list.
pub fn add(folders: &mut Vec<PathBuf>, folder: &Path) -> Result<(), Refusal> {
    if !usable(folder) {
        return Err(Refusal::Invalid);
    }
    if folders.iter().any(|listed| same(listed, folder)) {
        return Err(Refusal::Listed);
    }
    folders.push(folder.to_path_buf());
    Ok(())
}

/// Takes a folder off the list. Returns whether it was on it.
pub fn remove(folders: &mut Vec<PathBuf>, folder: &Path) -> bool {
    let before = folders.len();
    folders.retain(|listed| !same(listed, folder));
    folders.len() != before
}

fn usable(folder: &Path) -> bool {
    let text = folder.to_string_lossy();
    folder.is_absolute() && !text.contains('\0') && text.trim() == text
}

/// Whether both name the same folder, as Windows compares names.
fn same(a: &Path, b: &Path) -> bool {
    let key = |path: &Path| {
        let text = path.to_string_lossy();
        let text = text.trim_end_matches(['\\', '/']);
        // A drive root keeps its separator: `C:` alone is not `C:\`.
        let text = if text.ends_with(':') { format!("{text}\\") } else { text.to_string() };
        if cfg!(windows) { text.replace('/', "\\").to_lowercase() } else { text }
    };
    key(a) == key(b)
}
