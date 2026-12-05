//! Read-only directory scan.
//!
//! The scan walks a directory tree in parallel and records every entry in a
//! flat arena. It never opens file contents and never follows symbolic links,
//! junctions or other name-surrogate reparse points, so a link inside the
//! scanned tree cannot pull unrelated locations into the result.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crate::kind::Kind;

/// Parent id of the root node.
pub const NO_PARENT: u32 = u32::MAX;

const FLAG_DIR: u8 = 1;
const FLAG_CLOUD_ONLY: u8 = 2;
const FLAG_LINK: u8 = 4;
const FLAG_UNREADABLE: u8 = 8;
const FLAG_PARTIAL: u8 = 16;
const FLAG_REMOVED: u8 = 32;

/// One file or directory of the scanned tree.
#[derive(Clone, Copy, Debug, Default)]
pub struct Node {
    /// Id of the containing directory, or [`NO_PARENT`] for the root.
    pub parent: u32,
    /// The file size as reported by the file system, or for a directory the
    /// sum of everything below it. Cloud-only placeholders count as zero.
    /// Sparse or compressed files and additional hard links are not adjusted,
    /// so the value can exceed the space actually occupied.
    pub size: u64,
    /// Number of files at or below this node.
    pub files: u32,
    name_off: u32,
    name_len: u16,
    flags: u8,
    kind: u8,
    modified: u32,
}

impl Node {
    /// When the file was last modified, in seconds since the Unix epoch; for
    /// a directory, the latest such time of any file below it. 0 if unknown.
    pub fn modified(&self) -> u32 {
        self.modified
    }

    /// Category of a file, or for a directory the category that takes up
    /// most of the space below it.
    pub fn kind(&self) -> Kind {
        Kind::from_index(self.kind)
    }

    pub fn is_dir(&self) -> bool {
        self.flags & FLAG_DIR != 0
    }

    /// A symbolic link, junction or similar entry. Its target is not scanned.
    pub fn is_link(&self) -> bool {
        self.flags & FLAG_LINK != 0
    }

    /// The entry itself could not be read: a directory that could not be
    /// listed completely, or a file without readable metadata. Its size and
    /// file count are lower bounds, not facts.
    pub fn is_unreadable(&self) -> bool {
        self.flags & FLAG_UNREADABLE != 0
    }

    /// The entry or something below it could not be read, or the scan was
    /// cancelled before it was finished. An incomplete directory must never
    /// be treated as empty.
    pub fn is_incomplete(&self) -> bool {
        self.flags & (FLAG_UNREADABLE | FLAG_PARTIAL) != 0
    }

    /// The file exists only in cloud storage and occupies no local space.
    pub fn is_cloud_only(&self) -> bool {
        self.flags & FLAG_CLOUD_ONLY != 0
    }

    /// The file was removed after the scan; it counts as nothing.
    pub fn is_removed(&self) -> bool {
        self.flags & FLAG_REMOVED != 0
    }
}

/// Totals of a finished scan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub files: u64,
    pub dirs: u64,
    /// Sum of the file sizes, without cloud-only placeholders.
    pub bytes: u64,
    /// Logical size of cloud-only placeholders, not included in `bytes`.
    pub cloud_only_bytes: u64,
    /// Directories or files whose metadata could not be read.
    pub errors: u64,
    /// Links and junctions that were recorded but not followed.
    pub links_skipped: u64,
    /// `bytes` broken down by file category, indexed by [`Kind`].
    pub kind_bytes: [u64; Kind::COUNT],
    pub cancelled: bool,
}

/// Counters that can be observed from another thread while a scan runs.
#[derive(Debug, Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub dirs: AtomicU64,
    pub bytes: AtomicU64,
    cancel: AtomicBool,
}

impl Progress {
    /// Asks the running scan to stop. The scan returns what it has so far.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// Result of a scan: every entry below the root, addressable by id.
///
/// Ids are assigned so that a child always has a larger id than its parent.
#[derive(Clone)]
pub struct Tree {
    root: PathBuf,
    nodes: Vec<Node>,
    names: Vec<u8>,
    /// `child_ids[child_start[id]..child_start[id + 1]]` are the children of `id`.
    child_start: Vec<u32>,
    child_ids: Vec<u32>,
    pub stats: Stats,
}

impl Tree {
    pub fn root_path(&self) -> &Path {
        &self.root
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn node(&self, id: u32) -> &Node {
        &self.nodes[id as usize]
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// File name of a node. The root node has an empty name.
    pub fn name(&self, id: u32) -> &OsStr {
        let n = &self.nodes[id as usize];
        let bytes = &self.names[n.name_off as usize..n.name_off as usize + n.name_len as usize];
        // SAFETY: every slice was produced by `OsStr::as_encoded_bytes` in this
        // process and is stored whole, which is the documented requirement.
        unsafe { OsStr::from_encoded_bytes_unchecked(bytes) }
    }

    /// Full path of a node, rebuilt from the root path and the parent chain.
    ///
    /// Returns `None` for an id that is not part of the tree, so that such an
    /// id can never be mistaken for the root.
    pub fn path(&self, id: u32) -> Option<PathBuf> {
        let mut parts: Vec<&OsStr> = Vec::new();
        let mut cur = id;
        while cur != 0 {
            let node = self.nodes.get(cur as usize)?;
            if node.parent == NO_PARENT {
                return None;
            }
            parts.push(self.name(cur));
            cur = node.parent;
        }
        let mut path = self.root.clone();
        for part in parts.iter().rev() {
            path.push(part);
        }
        Some(path)
    }

    /// The node of a path below the root, if the scan saw it. Names are
    /// compared ignoring case, as Windows does.
    pub fn find(&self, path: &Path) -> Option<u32> {
        let same = |a: &OsStr, b: &OsStr| a == b || a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase();
        // The root is kept in its canonical form, `\\?\C:\` on Windows;
        // paths are compared in the form people write them.
        let (root, path) = (PathBuf::from(display_path(&self.root)), PathBuf::from(display_path(path)));
        let mut root = root.components();
        let mut rest = path.components();
        for part in root.by_ref() {
            if !same(part.as_os_str(), rest.next()?.as_os_str()) {
                return None;
            }
        }
        let mut id = 0;
        for part in rest {
            let std::path::Component::Normal(name) = part else { return None };
            let children = self.children(id);
            // Written the same way almost always; only then by ignoring case.
            id = *children.iter().find(|&&child| self.name(child) == name).or_else(|| children.iter().find(|&&child| same(self.name(child), name)))?;
        }
        Some(id)
    }

    /// The files among `paths` that the scan saw and that are not taken
    /// out yet. Paths are grouped by folder, so that many files of one
    /// folder cost one look at it.
    pub fn files_of(&self, paths: &[PathBuf]) -> Vec<u32> {
        let mut by_folder: std::collections::HashMap<&Path, Vec<&OsStr>> = std::collections::HashMap::new();
        for path in paths {
            if let (Some(folder), Some(name)) = (path.parent(), path.file_name()) {
                by_folder.entry(folder).or_default().push(name);
            }
        }
        let mut found = Vec::new();
        for (folder, names) in by_folder {
            let Some(dir) = self.find(folder) else { continue };
            let children = self.children(dir);
            let exact: std::collections::HashMap<&OsStr, u32> = children.iter().map(|&child| (self.name(child), child)).collect();
            let mut folded: Option<std::collections::HashMap<String, u32>> = None;
            for name in names {
                let id = exact.get(name).copied().or_else(|| {
                    let folded = folded.get_or_insert_with(|| children.iter().map(|&child| (self.name(child).to_string_lossy().to_lowercase(), child)).collect());
                    folded.get(&name.to_string_lossy().to_lowercase()).copied()
                });
                if let Some(id) = id.filter(|&id| !self.nodes[id as usize].is_dir() && !self.nodes[id as usize].is_removed()) {
                    found.push(id);
                }
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    /// Takes files removed after the scan out of the sizes and counts, their
    /// own and those of every directory above them, so that the result shows
    /// what is left without scanning again. Ids stay as they are. Returns the
    /// bytes taken out; what the scan did not see counts as nothing.
    pub fn forget(&mut self, paths: &[PathBuf]) -> u64 {
        self.files_of(paths).into_iter().map(|id| self.forget_id(id)).sum()
    }

    fn forget_id(&mut self, id: u32) -> u64 {
        let node = self.nodes[id as usize];
        if id == 0 || node.is_dir() || node.is_removed() {
            return 0;
        }
        let (size, files) = (node.size, node.files);
        let removed = &mut self.nodes[id as usize];
        removed.size = 0;
        removed.files = 0;
        removed.flags |= FLAG_REMOVED;
        let mut parent = node.parent;
        while parent != NO_PARENT {
            let above = &mut self.nodes[parent as usize];
            above.size = above.size.saturating_sub(size);
            above.files = above.files.saturating_sub(files);
            parent = above.parent;
        }
        self.stats.bytes = self.stats.bytes.saturating_sub(size);
        self.stats.files = self.stats.files.saturating_sub(u64::from(files));
        let kind = &mut self.stats.kind_bytes[node.kind as usize];
        *kind = kind.saturating_sub(size);
        size
    }

    /// Ids of the direct children of a directory, in ascending id order.
    pub fn children(&self, id: u32) -> &[u32] {
        let start = self.child_start[id as usize] as usize;
        let end = self.child_start[id as usize + 1] as usize;
        &self.child_ids[start..end]
    }

    /// Approximate heap memory held by the tree.
    pub fn heap_bytes(&self) -> usize {
        self.nodes.capacity() * std::mem::size_of::<Node>()
            + self.names.capacity()
            + (self.child_start.capacity() + self.child_ids.capacity()) * std::mem::size_of::<u32>()
    }
}

struct Raw {
    id: u32,
    parent: u32,
    size: u64,
    flags: u8,
    kind: u8,
    modified: u32,
    name_off: u32,
    name_len: u16,
}

#[derive(Default)]
struct Batch {
    raws: Vec<Raw>,
    names: Vec<u8>,
}

struct Ctx<'a> {
    next_id: AtomicU32,
    batches: Mutex<Vec<Batch>>,
    errors: AtomicU64,
    links: AtomicU64,
    /// Directories that were not listed completely.
    unread_dirs: Mutex<Vec<u32>>,
    overflow: AtomicBool,
    progress: &'a Progress,
}

/// Scans `root` using `threads` worker threads (0 selects the CPU count).
///
/// Directories that cannot be read are counted in [`Stats::errors`] and
/// marked with [`Node::is_unreadable`]; their ancestors report
/// [`Node::is_incomplete`].
///
/// The root is resolved to its canonical form first. On Windows that is an
/// extended-length (`\\?\`) path, which keeps names that the regular path
/// syntax cannot express, such as names ending in a dot or a space, distinct
/// from their neighbours.
pub fn scan(root: &Path, threads: usize, progress: &Progress) -> std::io::Result<Tree> {
    let meta = fs::symlink_metadata(root)?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "scan root must be a directory and not a link",
        ));
    }
    let root = &fs::canonicalize(root)?;
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .map_err(std::io::Error::other)?;
    let ctx = Ctx {
        next_id: AtomicU32::new(1),
        batches: Mutex::new(Vec::new()),
        errors: AtomicU64::new(0),
        links: AtomicU64::new(0),
        unread_dirs: Mutex::new(Vec::new()),
        overflow: AtomicBool::new(false),
        progress,
    };
    progress.dirs.fetch_add(1, Ordering::Relaxed);
    pool.scope(|s| walk(root.to_path_buf(), 0, 0, &ctx, s));

    if ctx.overflow.load(Ordering::Relaxed) {
        return Err(std::io::Error::other("too many entries for one scan"));
    }
    assemble(root, ctx)
}

/// Folders deeper than this are not listed and show as not read. What is
/// built from a scan walks the tree recursively; without a limit a folder
/// nested thousands of levels deep would overflow the stack and end the
/// program.
pub const MAX_DEPTH: usize = 128;

fn walk<'s>(dir: PathBuf, dir_id: u32, depth: usize, ctx: &'s Ctx<'s>, scope: &rayon::Scope<'s>) {
    if ctx.progress.is_cancelled() {
        ctx.unread_dirs.lock().unwrap().push(dir_id);
        return;
    }
    if depth >= MAX_DEPTH {
        ctx.errors.fetch_add(1, Ordering::Relaxed);
        ctx.unread_dirs.lock().unwrap().push(dir_id);
        return;
    }
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(_) => {
            ctx.errors.fetch_add(1, Ordering::Relaxed);
            ctx.unread_dirs.lock().unwrap().push(dir_id);
            return;
        }
    };
    let mut complete = true;
    let mut batch = Batch::default();
    let (mut files, mut dirs, mut bytes) = (0u64, 0u64, 0u64);
    for entry in entries {
        let Ok(entry) = entry else {
            ctx.errors.fetch_add(1, Ordering::Relaxed);
            complete = false;
            continue;
        };
        let Ok(file_type) = entry.file_type() else {
            ctx.errors.fetch_add(1, Ordering::Relaxed);
            complete = false;
            continue;
        };
        let id = ctx.next_id.fetch_add(1, Ordering::Relaxed);
        if id >= NO_PARENT - 1 {
            ctx.overflow.store(true, Ordering::Relaxed);
            ctx.progress.cancel();
            ctx.unread_dirs.lock().unwrap().push(dir_id);
            return;
        }
        let name = entry.file_name();
        let mut flags = 0u8;
        let mut size = 0u64;
        let mut modified = 0u32;
        if file_type.is_symlink() {
            // Recorded as a zero-size entry; the target is never visited.
            flags |= FLAG_LINK;
            ctx.links.fetch_add(1, Ordering::Relaxed);
        } else if file_type.is_dir() {
            flags |= FLAG_DIR;
            dirs += 1;
            let path = entry.path();
            scope.spawn(move |s| walk(path, id, depth + 1, ctx, s));
        } else {
            match entry.metadata() {
                Ok(meta) => {
                    size = meta.len();
                    modified = meta
                        .modified()
                        .ok()
                        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |since| since.as_secs().min(u64::from(u32::MAX)) as u32);
                    if is_cloud_only(&meta) {
                        flags |= FLAG_CLOUD_ONLY;
                    } else {
                        bytes += size;
                    }
                }
                Err(_) => {
                    ctx.errors.fetch_add(1, Ordering::Relaxed);
                    flags |= FLAG_UNREADABLE;
                }
            }
            files += 1;
        }
        push(&mut batch, id, dir_id, size, flags, modified, &name);
    }
    if !complete {
        ctx.unread_dirs.lock().unwrap().push(dir_id);
    }
    ctx.progress.files.fetch_add(files, Ordering::Relaxed);
    ctx.progress.dirs.fetch_add(dirs, Ordering::Relaxed);
    ctx.progress.bytes.fetch_add(bytes, Ordering::Relaxed);
    if !batch.raws.is_empty() {
        ctx.batches.lock().unwrap().push(batch);
    }
}

fn push(batch: &mut Batch, id: u32, parent: u32, size: u64, flags: u8, modified: u32, name: &OsString) {
    let kind = if flags & (FLAG_DIR | FLAG_LINK) == 0 { Kind::of_name(name) } else { Kind::Other };
    let bytes = name.as_encoded_bytes();
    let name_off = batch.names.len() as u32;
    batch.names.extend_from_slice(bytes);
    batch.raws.push(Raw {
        id,
        parent,
        size,
        flags,
        kind: kind as u8,
        modified,
        name_off,
        name_len: bytes.len() as u16,
    });
}

#[cfg(windows)]
pub(crate) fn is_cloud_only(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_OFFLINE: u32 = 0x0000_1000;
    const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    meta.file_attributes() & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS) != 0
}

#[cfg(not(windows))]
pub(crate) fn is_cloud_only(_meta: &fs::Metadata) -> bool {
    false
}

fn assemble(root: &Path, ctx: Ctx) -> std::io::Result<Tree> {
    let batches = ctx.batches.into_inner().unwrap();
    let count = ctx.next_id.load(Ordering::Relaxed) as usize;
    let name_bytes: usize = batches.iter().map(|b| b.names.len()).sum();
    if name_bytes > u32::MAX as usize {
        return Err(std::io::Error::other("too many entries for one scan"));
    }
    // Ids handed out but never recorded stay unlinked (`NO_PARENT`), so they
    // are not mistaken for children of the root.
    let unlinked = Node {
        parent: NO_PARENT,
        ..Node::default()
    };
    let mut nodes = vec![unlinked; count];
    nodes[0].flags = FLAG_DIR;
    let mut names = Vec::with_capacity(name_bytes);
    let mut stats = Stats {
        errors: ctx.errors.load(Ordering::Relaxed),
        links_skipped: ctx.links.load(Ordering::Relaxed),
        cancelled: ctx.progress.is_cancelled(),
        ..Stats::default()
    };
    for batch in batches {
        let base = names.len() as u32;
        names.extend_from_slice(&batch.names);
        for raw in batch.raws {
            let cloud_only = raw.flags & FLAG_CLOUD_ONLY != 0;
            if cloud_only {
                stats.cloud_only_bytes += raw.size;
            }
            nodes[raw.id as usize] = Node {
                parent: raw.parent,
                size: if cloud_only { 0 } else { raw.size },
                files: (raw.flags & (FLAG_DIR | FLAG_LINK) == 0) as u32,
                name_off: base + raw.name_off,
                name_len: raw.name_len,
                flags: raw.flags,
                kind: raw.kind,
                modified: raw.modified,
            };
        }
    }

    for id in ctx.unread_dirs.into_inner().unwrap() {
        nodes[id as usize].flags |= FLAG_UNREADABLE;
    }

    // Per-directory byte totals by category, kept only while rolling up.
    let mut slot = vec![u32::MAX; nodes.len()];
    let mut directories = 0u32;
    for (id, node) in nodes.iter().enumerate() {
        if node.is_dir() && (id == 0 || node.parent != NO_PARENT) {
            slot[id] = directories;
            directories += 1;
        }
    }
    let mut by_kind = vec![[0u64; Kind::COUNT]; directories as usize];
    let dominant = |totals: &[u64; Kind::COUNT]| {
        let (index, &most) = totals.iter().enumerate().max_by_key(|&(index, &bytes)| (bytes, std::cmp::Reverse(index))).unwrap();
        if most == 0 { Kind::Other as u8 } else { index as u8 }
    };

    // A child always has a larger id than its parent, so one reverse pass
    // rolls every size, and every "not fully read" mark, up to the root.
    for id in (1..nodes.len()).rev() {
        let node = nodes[id];
        if node.parent == NO_PARENT {
            continue;
        }
        let parent_slot = slot[node.parent as usize] as usize;
        if node.is_dir() {
            stats.dirs += 1;
            let totals = by_kind[slot[id] as usize];
            nodes[id].kind = dominant(&totals);
            for (sum, bytes) in by_kind[parent_slot].iter_mut().zip(totals) {
                *sum += bytes;
            }
        } else if !node.is_link() {
            stats.files += 1;
            by_kind[parent_slot][node.kind as usize] += node.size;
        }
        let parent = &mut nodes[node.parent as usize];
        parent.size += node.size;
        parent.files += node.files;
        // Read again: a directory's own value was completed by its children.
        let latest = nodes[id].modified;
        let parent = &mut nodes[node.parent as usize];
        parent.modified = parent.modified.max(latest);
        if node.is_incomplete() {
            parent.flags |= FLAG_PARTIAL;
        }
    }
    stats.dirs += 1;
    stats.bytes = nodes[0].size;
    stats.kind_bytes = by_kind[0];
    nodes[0].kind = dominant(&by_kind[0]);
    let (child_start, child_ids) = index_children(&nodes);
    Ok(Tree {
        root: root.to_path_buf(),
        nodes,
        names,
        child_start,
        child_ids,
        stats,
    })
}

/// Builds the per-directory child lists with a counting sort over parents.
fn index_children(nodes: &[Node]) -> (Vec<u32>, Vec<u32>) {
    let mut start = vec![0u32; nodes.len() + 1];
    for node in nodes.iter().skip(1).filter(|n| n.parent != NO_PARENT) {
        start[node.parent as usize + 1] += 1;
    }
    for i in 1..start.len() {
        start[i] += start[i - 1];
    }
    let mut next = start.clone();
    let mut ids = vec![0u32; *start.last().unwrap() as usize];
    for (id, node) in nodes.iter().enumerate().skip(1) {
        if node.parent != NO_PARENT {
            let slot = &mut next[node.parent as usize];
            ids[*slot as usize] = id as u32;
            *slot += 1;
        }
    }
    (start, ids)
}

/// Text form of a path for display, without the Windows extended-length
/// prefix that scan results carry.
pub fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        text.into_owned()
    }
}
