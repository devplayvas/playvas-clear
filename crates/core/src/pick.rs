//! Removing files the user picked from a list.
//!
//! A picked file always goes to the Recycle Bin. It is identified by what
//! the list showed of it: its path, size and modification time. Immediately
//! before it is moved it must still match, and it passes the same checks as
//! a file removed by a cleanup rule.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::cleanup::{self, FileRef, Location, Outcome, RemoveProgress};
use crate::kind::Kind;
use crate::protect::{Guard, resolve};
use crate::scan;

const BUFFER: usize = 1024 * 1024;

/// A file as a list showed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picked {
    pub path: PathBuf,
    pub size: u64,
    /// Seconds since the Unix epoch; 0 if the list did not know it.
    pub modified: u32,
}

/// Why a picked file is not removed.
enum Unfit {
    Missing,
    /// No longer what the list showed.
    Changed,
    /// A placeholder of a file kept in the cloud: removing it would delete
    /// the file there as well.
    CloudOnly,
}

/// The file `picked` refers to, if it is still the regular file the list
/// showed: same size, same modification time. A file whose modification
/// time was unknown cannot be confirmed and never matches.
///
/// The list knows the time to the second only, so a change within the same
/// second that keeps the size goes unnoticed here.
fn current(picked: &Picked) -> Result<FileRef, Unfit> {
    let meta = fs::symlink_metadata(&picked.path).map_err(|err| if err.kind() == std::io::ErrorKind::NotFound { Unfit::Missing } else { Unfit::Changed })?;
    let modified = meta.modified().ok();
    let seconds = modified
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_secs().min(u64::from(u32::MAX)) as u32);
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() != picked.size || picked.modified == 0 || seconds != picked.modified {
        return Err(Unfit::Changed);
    }
    if scan::is_cloud_only(&meta) {
        return Err(Unfit::CloudOnly);
    }
    Ok(FileRef {
        path: picked.path.clone(),
        size: picked.size,
        modified,
    })
}

/// Whether the file is still as the list showed it.
pub fn unchanged(picked: &Picked) -> bool {
    current(picked).is_ok()
}

/// Moves one picked file to the Recycle Bin.
pub fn recycle(picked: &Picked, guard: &Guard, progress: &RemoveProgress) -> Outcome {
    let mut outcome = Outcome::default();
    let file = match current(picked) {
        Ok(file) => file,
        Err(Unfit::Missing) => {
            outcome.missing = 1;
            return outcome;
        }
        Err(Unfit::Changed) => {
            outcome.changed = 1;
            return outcome;
        }
        Err(Unfit::CloudOnly) => {
            outcome.refused = 1;
            return outcome;
        }
    };
    let Some(parent) = picked.path.parent() else {
        outcome.refused = 1;
        return outcome;
    };
    // The removal itself re-checks the file, resolves links and consults
    // the protected list, exactly as for a cleanup rule.
    let location = Location {
        root: parent.to_path_buf(),
        bytes: file.size,
        files: vec![file],
    };
    cleanup::recycle_picked(&location, guard, progress)
}

/// What the user has to confirm separately before a picked file is removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Caution {
    /// In a cloud-synchronized folder: removing it removes it everywhere.
    pub synced: bool,
    /// A document: it may hold personal information.
    pub document: bool,
}

/// Judges a file by its path, both as written and as the file system
/// resolves it.
pub fn caution(path: &Path, guard: &Guard) -> Caution {
    Caution {
        synced: guard.is_synced(path) || resolve(path).is_some_and(|real| guard.is_synced(&real)),
        document: path.file_name().is_some_and(Kind::looks_like_document),
    }
}

/// Whether two files hold the same bytes right now. `None` if either cannot
/// be read or the comparison was cancelled.
fn same_content(first: &Path, second: &Path, progress: &RemoveProgress) -> Option<bool> {
    let (mut first, mut second) = (File::open(first).ok()?, File::open(second).ok()?);
    if first.metadata().ok()?.len() != second.metadata().ok()?.len() {
        return Some(false);
    }
    let (mut left, mut right) = (vec![0u8; BUFFER], vec![0u8; BUFFER]);
    loop {
        if progress.is_cancelled() {
            return None;
        }
        let read = fill(&mut first, &mut left)?;
        if fill(&mut second, &mut right)? != read || left[..read] != right[..read] {
            return Some(false);
        }
        if read < BUFFER {
            return Some(true);
        }
    }
}

/// Reads until the buffer is full or the file ends.
fn fill(file: &mut File, buffer: &mut [u8]) -> Option<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match file.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(count) => filled += count,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    Some(filled)
}

/// Moves the chosen copies of one group of identical files to the Recycle
/// Bin and returns the indices of those that were moved.
///
/// The content must survive: a copy that is not chosen has to exist
/// unchanged, and immediately before a chosen copy is moved it is compared
/// byte by byte with that remaining copy. A copy that differs, or whose
/// remaining counterpart can no longer be read, stays where it is. Without
/// a remaining copy nothing is touched and every chosen copy is counted as
/// refused.
pub fn recycle_copies(group: &[Picked], chosen: &[usize], guard: &Guard, progress: &RemoveProgress) -> (Outcome, Vec<usize>) {
    let mut total = Outcome::default();
    let mut moved = Vec::new();
    let mut wanted: Vec<usize> = chosen.iter().copied().filter(|&index| index < group.len()).collect();
    wanted.sort_unstable();
    wanted.dedup();
    let Some(keeper) = (0..group.len()).filter(|index| !wanted.contains(index)).find(|&index| unchanged(&group[index])) else {
        total.refused = wanted.len() as u64;
        return (total, moved);
    };
    for index in wanted {
        if progress.is_cancelled() {
            total.cancelled = true;
            break;
        }
        match same_content(&group[keeper].path, &group[index].path, progress) {
            Some(true) => {}
            None if progress.is_cancelled() => {
                total.cancelled = true;
                break;
            }
            // Not a copy of what remains, or that cannot be told.
            Some(false) | None => {
                if group[index].path.exists() {
                    total.changed += 1;
                } else {
                    total.missing += 1;
                }
                continue;
            }
        }
        let outcome = recycle(&group[index], guard, progress);
        if outcome.removed_files == 1 {
            moved.push(index);
        }
        total.removed_files += outcome.removed_files;
        total.removed_bytes += outcome.removed_bytes;
        total.missing += outcome.missing;
        total.changed += outcome.changed;
        total.refused += outcome.refused;
        total.failed += outcome.failed;
        total.messages.extend(outcome.messages.into_iter().take(5usize.saturating_sub(total.messages.len())));
        if outcome.cancelled {
            total.cancelled = true;
            break;
        }
    }
    (total, moved)
}
