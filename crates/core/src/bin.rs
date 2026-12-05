//! Emptying the Recycle Bin, item by item.
//!
//! What is there is listed with where it came from, its size, and whether it
//! is or holds a document. Items that came from a folder the user protects
//! are left there, and so are items the history could still take back
//! unless the user confirms otherwise: removing them here is for good.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use crate::kind::Kind;
use crate::protect::Guard;
use crate::recycle::{self, Sent};
use crate::revert::{self, State, Step};

/// Entries below a folder that are looked at, for its size and documents.
const WALK_LIMIT: u64 = 50_000;

/// An item in the Recycle Bin.
#[derive(Clone, Debug)]
pub struct Binned {
    pub item: trash::TrashItem,
    /// Where it was before it was removed.
    pub original: PathBuf,
    /// Size of a file, or of everything in a folder as far as it was looked at.
    pub bytes: u64,
    pub dir: bool,
    /// It is a document, or a folder holding one.
    pub document: bool,
}

/// Where the content of an item really lies, if it can be told: on Windows
/// the item names it; elsewhere it lies beside its information file.
fn content_of(item: &trash::TrashItem) -> Option<PathBuf> {
    let id = PathBuf::from(&item.id);
    if cfg!(windows) {
        return Some(id);
    }
    let info = id.file_stem()?.to_owned();
    Some(id.parent()?.parent()?.join("files").join(info))
}

fn is_document(name: &OsStr) -> bool {
    Kind::of_name(name) == Kind::Document || Kind::looks_like_document(name)
}

/// Total size and whether a document is below `dir`; links are not followed.
/// What cannot be looked at all the way through counts as holding a document.
fn walk(dir: &Path, depth: usize, left: &mut u64, bytes: &mut u64, document: &mut bool) {
    if depth > crate::scan::MAX_DEPTH {
        *document = true;
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        *document = true;
        return;
    };
    for entry in entries {
        if *left == 0 {
            *document = true;
            return;
        }
        *left -= 1;
        let Ok(entry) = entry else {
            *document = true;
            continue;
        };
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            *document = true;
            continue;
        };
        if meta.is_dir() {
            walk(&entry.path(), depth + 1, left, bytes, document);
        } else {
            *bytes += meta.len();
            *document |= is_document(&entry.file_name());
        }
    }
}

/// What is in the Recycle Bin. An error only if it cannot be read at all.
pub fn list() -> Result<Vec<Binned>, trash::Error> {
    let listed = trash::os_limited::list()?;
    Ok(listed
        .into_iter()
        .map(|item| {
            let original = recycle::plain(item.original_path());
            let size = trash::os_limited::metadata(&item).map(|meta| meta.size);
            let (mut bytes, mut document, dir) = match size {
                Ok(trash::TrashItemSize::Bytes(bytes)) => (bytes, is_document(item.name.as_os_str()), false),
                _ => (0, false, true),
            };
            if dir {
                match content_of(&item) {
                    Some(content) => walk(&content, 0, &mut WALK_LIMIT.clone(), &mut bytes, &mut document),
                    None => document = true,
                }
                // A folder that was not looked into may hold anything.
                document |= is_document(item.name.as_os_str());
            }
            Binned { item, original, bytes, dir, document }
        })
        .collect())
}

/// The drive an item came from, such as `C:`; empty if there is none.
pub fn drive_of(path: &Path) -> String {
    match path.components().next() {
        Some(std::path::Component::Prefix(prefix)) => prefix.as_os_str().to_string_lossy().to_uppercase(),
        _ => String::new(),
    }
}

/// Whether an item came from a folder the user protects, or holds one.
pub fn from_protected(binned: &Binned, guard: &Guard) -> bool {
    guard.touches_user_protected(&binned.original)
}

/// Every step of the history that left a file in the Recycle Bin and can
/// still be taken back: files sent there, and originals of moves to
/// another drive. Kept steps that cannot be read count as none.
pub fn open_sent(dir: &Path) -> Vec<Sent> {
    let Ok(entries) = fs::read_dir(dir.join("revert")) else { return Vec::new() };
    let mut sent = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(|name| name.strip_suffix(".json")) else { continue };
        let Ok(Some(steps)) = revert::load(dir, id) else { continue };
        sent.extend(steps.into_iter().filter(|kept| kept.state == State::Open).filter_map(|kept| match kept.step {
            Step::Recycled(sent) => Some(sent),
            // The original of a move to another drive waits there to be taken back.
            Step::Organized(record) => record.sent,
            _ => None,
        }));
    }
    sent
}

/// Which of the items the history could still take back.
pub fn restorable(binned: &[Binned], sent: &[Sent]) -> Vec<bool> {
    let items: Vec<trash::TrashItem> = binned.iter().map(|one| one.item.clone()).collect();
    let listed = recycle::Listed::new(&items);
    let mut marked = vec![false; binned.len()];
    for one in sent {
        if let Ok(found) = listed.matching(one)
            && let Some(at) = items.iter().position(|item| item.id == found.id)
        {
            marked[at] = true;
        }
    }
    marked
}

/// Removes the items from the Recycle Bin for good, each only if it is still
/// there as listed. Returns, for each, whether it is gone afterwards.
pub fn purge(items: &[trash::TrashItem]) -> Result<Vec<bool>, trash::Error> {
    let same = |one: &trash::TrashItem, other: &trash::TrashItem| one.id == other.id && one.time_deleted == other.time_deleted && one.original_path() == other.original_path();
    let now = trash::os_limited::list()?;
    let found: Vec<trash::TrashItem> = now.iter().filter(|item| items.iter().any(|wanted| same(item, wanted))).cloned().collect();
    if !found.is_empty() && trash::os_limited::purge_all(found.clone()).is_err() {
        // One that cannot be removed does not keep the others.
        for item in found {
            let _ = trash::os_limited::purge_all([item]);
        }
    }
    let after = trash::os_limited::list()?;
    Ok(items.iter().map(|wanted| now.iter().any(|item| same(item, wanted)) && !after.iter().any(|item| same(item, wanted))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_too_deep_to_be_looked_through_counts_as_holding_a_document() {
        let dir = tempfile::tempdir().unwrap();
        let mut deep = dir.path().join("top");
        for _ in 0..(crate::scan::MAX_DEPTH + 20) {
            deep.push("d");
        }
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("data.bin"), b"12345").unwrap();
        fs::write(dir.path().join("top").join("data.bin"), b"123").unwrap();
        let (mut bytes, mut document) = (0, false);
        walk(&dir.path().join("top"), 0, &mut WALK_LIMIT.clone(), &mut bytes, &mut document);
        assert!(document);
        assert_eq!(bytes, 3);

        let shallow = dir.path().join("shallow");
        fs::create_dir_all(shallow.join("a")).unwrap();
        fs::write(shallow.join("a").join("data.bin"), b"12345").unwrap();
        let (mut bytes, mut document) = (0, false);
        walk(&shallow, 0, &mut WALK_LIMIT.clone(), &mut bytes, &mut document);
        assert!(!document);
        assert_eq!(bytes, 5);
    }
}
