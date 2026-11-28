//! Summaries of a scan: the folders that matter most, and what grew since
//! an earlier scan.

use serde::{Deserialize, Serialize};

use crate::kind::Kind;
use crate::scan::{NO_PARENT, Tree};

/// The folders that best explain where the space went.
///
/// Starting from the entries of the root, the largest folder is repeatedly
/// replaced by its own entries for as long as that reveals something more
/// specific: a folder dominated by one child says less than that child.
/// Returns node ids, largest first.
pub fn top_folders(tree: &Tree, limit: usize) -> Vec<u32> {
    if tree.is_empty() || limit == 0 {
        return Vec::new();
    }
    let size = |id: u32| tree.node(id).size;
    let mut chosen: Vec<u32> = tree.children(0).iter().copied().filter(|&id| size(id) > 0).collect();
    // Folders that have been examined and kept as they are.
    let mut settled: Vec<u32> = Vec::new();
    loop {
        chosen.sort_unstable_by(|a, b| size(*b).cmp(&size(*a)).then(a.cmp(b)));
        let Some(&candidate) = chosen.iter().find(|&&id| tree.node(id).is_dir() && !settled.contains(&id)) else {
            break;
        };
        let children: Vec<u32> = tree.children(candidate).iter().copied().filter(|&id| size(id) > 0).collect();
        let largest_child = children.iter().map(|&id| size(id)).max().unwrap_or(0);
        // Split when one child holds most of the folder, or while there are
        // still fewer entries than asked for and the folder is a large part
        // of what is shown.
        let dominated = largest_child * 10 >= size(candidate) * 7;
        let rank = chosen.iter().position(|&id| id == candidate).unwrap_or(usize::MAX);
        let worth_splitting = dominated || (rank < limit && children.len() > 1 && size(candidate) * 4 >= size(chosen[0]));
        let has_folder_child = children.iter().any(|&id| tree.node(id).is_dir());
        if worth_splitting && has_folder_child && settled.len() < 64 {
            chosen.retain(|&id| id != candidate);
            chosen.extend(children);
        } else {
            settled.push(candidate);
        }
        if settled.len() >= limit * 2 {
            break;
        }
    }
    chosen.sort_unstable_by(|a, b| size(*b).cmp(&size(*a)).then(a.cmp(b)));
    chosen.into_iter().filter(|&id| tree.node(id).is_dir()).take(limit).collect()
}

/// Path of a node relative to the scan root, parts joined with `/`.
pub fn relative_path(tree: &Tree, id: u32) -> String {
    let mut parts = Vec::new();
    let mut cursor = id;
    while cursor != 0 && tree.node(cursor).parent != NO_PARENT {
        parts.push(tree.name(cursor).to_string_lossy().into_owned());
        cursor = tree.node(cursor).parent;
    }
    parts.reverse();
    parts.join("/")
}

/// What is kept of a scan to compare a later scan against.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// Milliseconds since the Unix epoch at which the scan finished.
    pub finished_at: u64,
    pub bytes: u64,
    pub files: u64,
    pub kind_bytes: [u64; Kind::COUNT],
    /// Sizes of the larger folders down to a few levels, by relative path.
    pub folders: Vec<(String, u64)>,
}

/// Takes a snapshot: every folder of at least `min_bytes` down to `depth`
/// levels below the root, at most `limit` of them (the largest).
pub fn snapshot(tree: &Tree, finished_at: u64, depth: usize, min_bytes: u64, limit: usize) -> Snapshot {
    let mut folders: Vec<(u32, usize)> = Vec::new();
    let mut frontier: Vec<(u32, usize)> = vec![(0, 0)];
    while let Some((id, level)) = frontier.pop() {
        for &child in tree.children(id) {
            let node = tree.node(child);
            if node.is_dir() && node.size >= min_bytes {
                folders.push((child, level + 1));
                if level + 1 < depth {
                    frontier.push((child, level + 1));
                }
            }
        }
    }
    folders.sort_unstable_by(|a, b| tree.node(b.0).size.cmp(&tree.node(a.0).size).then(a.0.cmp(&b.0)));
    folders.truncate(limit);
    Snapshot {
        finished_at,
        bytes: tree.stats.bytes,
        files: tree.stats.files,
        kind_bytes: tree.stats.kind_bytes,
        folders: folders.into_iter().map(|(id, _)| (relative_path(tree, id), tree.node(id).size)).collect(),
    }
}

/// A folder that is larger than it was.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Growth {
    pub path: String,
    pub before: u64,
    pub after: u64,
}

/// The folders that grew by at least `min_bytes` between two snapshots,
/// largest growth first. A folder is left out when a folder inside it
/// already accounts for most of its growth, so that the list names the most
/// specific place. Folders absent from the older snapshot count from zero
/// only when their parent was present, i.e. when they are genuinely new.
pub fn growth(before: &Snapshot, after: &Snapshot, min_bytes: u64, limit: usize) -> Vec<Growth> {
    use std::collections::HashMap;
    let old: HashMap<&str, u64> = before.folders.iter().map(|(path, size)| (path.as_str(), *size)).collect();
    let parent_of = |path: &str| path.rsplit_once('/').map(|(parent, _)| parent.to_string());
    let mut grown: Vec<Growth> = Vec::new();
    for (path, size) in &after.folders {
        let was = match old.get(path.as_str()) {
            Some(&was) => was,
            // Too small to be recorded before, or below the recorded depth.
            None => match parent_of(path) {
                Some(parent) if !old.contains_key(parent.as_str()) => continue,
                _ => 0,
            },
        };
        if *size >= was.saturating_add(min_bytes) {
            grown.push(Growth {
                path: path.clone(),
                before: was,
                after: *size,
            });
        }
    }
    // Deepest first, so that a parent can be compared with what its
    // children already explain.
    grown.sort_by(|a, b| b.path.matches('/').count().cmp(&a.path.matches('/').count()).then(a.path.cmp(&b.path)));
    let mut kept: Vec<Growth> = Vec::new();
    for item in grown {
        let prefix = format!("{}/", item.path);
        let explained: u64 = kept.iter().filter(|child| child.path.starts_with(&prefix)).map(|child| child.after - child.before).sum();
        let own = (item.after - item.before).saturating_sub(explained);
        if explained == 0 || own >= min_bytes.max((item.after - item.before) / 2) {
            kept.push(item);
        }
    }
    kept.sort_by(|a, b| (b.after - b.before).cmp(&(a.after - a.before)).then(a.path.cmp(&b.path)));
    kept.truncate(limit);
    kept
}
