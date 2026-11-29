//! What an entry of a scan is, and whether removing it is advisable.
//!
//! This is guidance for the reader of a disk usage view. It removes nothing
//! and grants nothing: removal is decided by the protected list alone.

use std::path::{Component, Path, PathBuf};

use crate::protect::{Guard, Reason};
use crate::scan::{Tree, display_path};

/// How an entry should be regarded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Removing it would damage Windows, programs or personal data stores.
    Protected(Reason),
    /// Covered by the cleanup rule with this index: regenerated when needed.
    Cleanable(usize),
    /// Inside a directory a cleanup rule covers only in part (by age).
    PartlyCleanable(usize),
    /// A personal file or folder; only its owner can tell.
    Personal,
    /// Nothing is known about it.
    Unknown,
}

/// A well-known file or folder worth explaining.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Known {
    PageFile,
    HibernationFile,
    ComponentStore,
    WindowsInstallerCache,
    PreviousWindows,
    RestorePoints,
    RecycleBin,
    LinuxDisk,
    SteamGames,
    DriverStore,
}

fn folded(path: &Path) -> Vec<String> {
    let text = display_path(path);
    Path::new(&text)
        .components()
        .filter_map(|part| match part {
            Component::Prefix(prefix) => Some(prefix.as_os_str().to_string_lossy().to_lowercase()),
            Component::Normal(name) => Some(name.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect()
}

/// Recognises a few entries that are large on most systems.
pub fn known(path: &Path) -> Option<Known> {
    let parts = folded(path);
    let name = parts.last()?.as_str();
    let ends_with = |tail: &[&str]| parts.len() >= tail.len() && parts[parts.len() - tail.len()..].iter().map(String::as_str).eq(tail.iter().copied());
    Some(match name {
        "pagefile.sys" | "swapfile.sys" => Known::PageFile,
        "hiberfil.sys" => Known::HibernationFile,
        "windows.old" => Known::PreviousWindows,
        "system volume information" => Known::RestorePoints,
        "$recycle.bin" => Known::RecycleBin,
        "ext4.vhdx" => Known::LinuxDisk,
        _ if ends_with(&["windows", "winsxs"]) => Known::ComponentStore,
        _ if ends_with(&["windows", "installer"]) => Known::WindowsInstallerCache,
        _ if ends_with(&["system32", "driverstore"]) => Known::DriverStore,
        _ if ends_with(&["steam", "steamapps"]) || ends_with(&["steamlibrary", "steamapps"]) => Known::SteamGames,
        _ => return None,
    })
}

/// Judges one path. `cleanup_roots` are the directories cleanup rules cover,
/// each with its rule index and whether the rule covers the directory as a
/// whole (as opposed to only files of a certain age).
pub fn judge(path: &Path, guard: &Guard, profile: Option<&Path>, cleanup_roots: &[(PathBuf, usize, bool)]) -> Verdict {
    let parts = folded(path);
    for (root, rule, whole) in cleanup_roots {
        let root = folded(root);
        if parts.len() >= root.len() && parts[..root.len()] == root[..] {
            return if *whole { Verdict::Cleanable(*rule) } else { Verdict::PartlyCleanable(*rule) };
        }
    }
    match guard.check(path) {
        Err(Reason::InvalidPath) => Verdict::Unknown,
        Err(reason) => Verdict::Protected(reason),
        Ok(()) => {
            let personal = profile.map(folded).is_some_and(|home| parts.len() > home.len() && parts[..home.len()] == home[..]);
            if personal { Verdict::Personal } else { Verdict::Unknown }
        }
    }
}

/// The node of `tree` at `path`, if the path lies inside the scanned tree.
pub fn locate(tree: &Tree, path: &Path) -> Option<u32> {
    let (root, wanted) = (folded(tree.root_path()), folded(path));
    if wanted.len() < root.len() || wanted[..root.len()] != root[..] {
        return None;
    }
    let mut id = 0;
    for part in &wanted[root.len()..] {
        id = *tree.children(id).iter().find(|&&child| tree.name(child).to_string_lossy().to_lowercase() == *part)?;
    }
    Some(id)
}
