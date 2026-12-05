//! Removing entries the user chose in the folder organizer. They only ever
//! go to the Recycle Bin, and only what may be removed from a list does:
//! nothing protected, nothing in the application data directories, no link
//! and no file of cloud storage whose content is not here, and no folder
//! that holds any of those. Everything is judged again right before it is
//! sent.

use std::fs;
use std::path::{Path, PathBuf};

use crate::kind::Kind;
use crate::organize::{MAX_DEPTH, Print, Refusal, is_elsewhere, print};
use crate::pick;
use crate::protect::{Guard, Reason};
use crate::recycle::{self, Sent, is_unsafe_windows_name};

/// Folders holding more entries are not looked through, and so not removed.
pub const ENTRY_LIMIT: u64 = 1_000_000;

/// What an entry holds, for the confirmation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub dir: bool,
    /// The files below a folder; 1 for a file.
    pub files: u64,
    pub bytes: u64,
    /// In a folder synchronized with cloud storage: removing it removes it
    /// everywhere.
    pub synced: bool,
    /// A document, or a folder holding one.
    pub document: bool,
}

fn is_document(name: &std::ffi::OsStr) -> bool {
    Kind::of_name(name) == Kind::Document || Kind::looks_like_document(name)
}

/// Whether a path may be removed when picked from a list, as written and
/// as the file system resolves it. Returns where it really is.
fn judge(path: &Path, guard: &Guard) -> Result<PathBuf, Refusal> {
    guard.check_picked(path).map_err(Refusal::Protected)?;
    let real = fs::canonicalize(path).map_err(|error| Refusal::Failed(error.to_string()))?;
    guard.check_picked(&real).map_err(Refusal::Protected)?;
    Ok(real)
}

/// Looks at an entry the user wants to remove and refuses what may not be
/// removed. A folder is looked through all the way: what cannot be read,
/// is nested too deep or holds too much is refused, so that nothing is
/// removed unseen.
pub fn look(path: &Path, guard: &Guard) -> Result<Look, Refusal> {
    let metadata = path.symlink_metadata().map_err(|_| Refusal::Missing)?;
    if path.file_name().is_none_or(is_unsafe_windows_name) {
        return Err(Refusal::Protected(Reason::InvalidPath));
    }
    let real = judge(path, guard)?;
    if is_elsewhere(path, &metadata) {
        return Err(Refusal::Link);
    }
    let mut found = Look {
        dir: metadata.is_dir(),
        synced: pick::caution(path, guard).synced,
        ..Look::default()
    };
    if !found.dir {
        found.files = 1;
        found.bytes = metadata.len();
        found.document = path.file_name().is_some_and(is_document);
        return Ok(found);
    }
    // As written and as resolved: a path through a link or a short name
    // names its protected folders differently.
    if let Some(reason) = guard.protected_below(path).or_else(|| guard.protected_below(&real)) {
        return Err(Refusal::Protected(reason));
    }
    let mut seen = 0;
    walk(&real, 0, guard, &mut seen, &mut found)?;
    Ok(found)
}

fn walk(dir: &Path, depth: usize, guard: &Guard, seen: &mut u64, found: &mut Look) -> Result<(), Refusal> {
    if depth >= MAX_DEPTH {
        return Err(Refusal::Failed("nested too deep".to_string()));
    }
    for entry in fs::read_dir(dir).map_err(|error| Refusal::Failed(error.to_string()))? {
        let entry = entry.map_err(|error| Refusal::Failed(error.to_string()))?;
        *seen += 1;
        if *seen > ENTRY_LIMIT {
            return Err(Refusal::Failed("too many entries".to_string()));
        }
        let path = entry.path();
        guard.check_picked(&path).map_err(Refusal::Protected)?;
        let metadata = path.symlink_metadata().map_err(|error| Refusal::Failed(error.to_string()))?;
        if is_elsewhere(&path, &metadata) {
            return Err(Refusal::Link);
        }
        if metadata.is_dir() {
            walk(&path, depth + 1, guard, seen, found)?;
        } else {
            found.files += 1;
            found.bytes += metadata.len();
            found.document |= is_document(&entry.file_name());
        }
    }
    Ok(())
}

/// What was removed, to take it back.
#[derive(Debug)]
pub struct Discarded {
    pub look: Look,
    /// The entry as it was right before it went.
    pub source: Print,
    pub sent: Sent,
}

/// Sends an entry to the Recycle Bin after judging it again. `allowed`
/// tells whether the user confirmed what has to be confirmed separately:
/// it gets the look and answers whether to go on.
pub fn discard(path: &Path, guard: &Guard, allowed: impl Fn(&Look) -> bool) -> Result<Discarded, Refusal> {
    let look = look(path, guard)?;
    if !allowed(&look) {
        return Err(Refusal::Unconfirmed);
    }
    let source = print(path).ok_or(Refusal::Missing)?;
    let sent = recycle::send_one(path).map_err(Refusal::Failed)?;
    Ok(Discarded { look, source, sent })
}
