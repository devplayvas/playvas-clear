//! File management for the folder organizer: listing a directory, moving,
//! renaming, creating folders, and undoing all of it. Copying, and moving to
//! another drive, are in [`crate::transfer`].
//!
//! Nothing here acts on its own; every function carries out one explicit
//! request. No operation ever replaces an existing entry. Nothing is removed
//! except an empty folder that this module created itself; taking back a
//! copy sends the copy to the Recycle Bin.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::kind::Kind;
use crate::scan::display_path;
use crate::protect::{Guard, Reason};
use crate::recycle::{self, Sent, is_unsafe_windows_name};

/// Why a request was not carried out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The entry is on the protected list.
    Protected(Reason),
    /// The destination lies in a protected location.
    IntoProtected(Reason),
    /// The entry would leave a folder synchronized with cloud storage,
    /// which removes it from the cloud and from other devices.
    LeavesCloud,
    /// The entry does not exist any more.
    Missing,
    /// The destination is not an existing directory.
    NoDestination,
    /// The entry already is where it should go.
    SamePlace,
    /// A folder cannot be moved into itself.
    IntoItself,
    /// The destination is on another volume.
    OtherVolume,
    /// An entry of that name already exists.
    Exists,
    /// The name cannot be used on Windows.
    InvalidName,
    /// A folder created earlier is not empty any more.
    NotEmpty,
    /// The entry has changed since it was moved.
    Changed,
    /// A link, or a folder holding links, which is not copied to another drive.
    Link,
    /// The copy does not hold what the original holds; nothing was kept of it.
    Unverified,
    /// The destination drive has not enough free space.
    NoSpace,
    /// Stopped on request; nothing was kept of the entry under way.
    Cancelled,
    /// What has to be confirmed separately was not.
    Unconfirmed,
    /// The operating system refused; the text is its message.
    Failed(String),
}

/// What to do when the destination already holds an entry of the same name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnConflict {
    /// Refuse with [`Refusal::Exists`].
    Refuse,
    /// Keep both by appending a number to the name of the moved entry.
    KeepBoth,
}

/// One entry of a listed directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub name: OsString,
    pub dir: bool,
    pub link: bool,
    /// Hidden or system entry, or a dot file.
    pub hidden: bool,
    /// A system entry: never shown, whatever the settings say.
    pub system: bool,
    /// 0 for directories.
    pub size: u64,
    /// Seconds since the Unix epoch; 0 if unknown.
    pub modified: u32,
    pub kind: Kind,
    /// May be neither moved nor renamed.
    pub locked: bool,
    /// A directory nothing may be moved into.
    pub closed: bool,
}

/// Whether a request is refused because of the protected list alone.
/// Folders synchronized with cloud storage are not locked: entries may be
/// rearranged inside them.
pub(crate) fn locked(verdict: Result<(), Reason>) -> Option<Reason> {
    match verdict {
        Ok(()) | Err(Reason::CloudSync) => None,
        Err(reason) => Some(reason),
    }
}

/// Lists a directory. Entries that cannot be examined are left out.
pub fn list(dir: &Path, guard: &Guard) -> io::Result<Vec<Item>> {
    let mut items = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let Ok(entry) = entry else { continue };
        let Ok(metadata) = entry.metadata() else { continue };
        let path = entry.path();
        let name = entry.file_name();
        let link = metadata.file_type().is_symlink() || is_reparse_point(&metadata);
        let dir = metadata.is_dir() && !metadata.file_type().is_symlink();
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(0, |since| since.as_secs().min(u32::MAX as u64) as u32);
        items.push(Item {
            hidden: is_hidden(&name, &metadata),
            system: is_system(&metadata),
            size: if dir { 0 } else { metadata.len() },
            modified,
            kind: if dir { Kind::Other } else { Kind::of_name(&name) },
            locked: locked(guard.check(&path)).is_some(),
            closed: dir && locked(guard.check(&path.join("x"))).is_some(),
            name,
            dir,
            link,
        });
    }
    Ok(items)
}

#[cfg(windows)]
fn is_hidden(_: &std::ffi::OsStr, metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
    metadata.file_attributes() & HIDDEN_OR_SYSTEM != 0
}

#[cfg(windows)]
fn is_system(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const SYSTEM: u32 = 0x4;
    metadata.file_attributes() & SYSTEM != 0
}

#[cfg(not(windows))]
fn is_system(_: &std::fs::Metadata) -> bool {
    false
}

#[cfg(not(windows))]
fn is_hidden(name: &std::ffi::OsStr, _: &std::fs::Metadata) -> bool {
    name.to_string_lossy().starts_with('.')
}

#[cfg(windows)]
pub(crate) fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & REPARSE_POINT != 0
}

#[cfg(not(windows))]
pub(crate) fn is_reparse_point(_: &std::fs::Metadata) -> bool {
    false
}

/// Whether the content of an entry is somewhere else: a link or a mount
/// point, or a file of cloud storage that would be downloaded when it is
/// read. Other reparse points hold their content here, such as a file of
/// cloud storage that is kept on this computer, and are not elsewhere. A
/// reparse point whose kind cannot be told counts as elsewhere.
#[cfg(windows)]
pub(crate) fn is_elsewhere(path: &Path, metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW};
    use windows::core::HSTRING;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    /// Set in the tag of links and mount points (IsReparseTagNameSurrogate).
    const NAME_SURROGATE: u32 = 0x2000_0000;
    if metadata.file_type().is_symlink() || metadata.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0 {
        return true;
    }
    if !is_reparse_point(metadata) {
        return false;
    }
    let mut found = WIN32_FIND_DATAW::default();
    // SAFETY: the path and the structure outlive the call; the search handle
    // is closed right after. A path holds no wildcards: Windows names cannot.
    let tag = unsafe {
        match FindFirstFileW(&HSTRING::from(path.as_os_str()), &mut found) {
            Ok(search) => {
                let _ = FindClose(search);
                Some(found.dwReserved0)
            }
            Err(_) => None,
        }
    };
    tag.is_none_or(|tag| tag & NAME_SURROGATE != 0)
}

#[cfg(not(windows))]
pub(crate) fn is_elsewhere(_: &Path, metadata: &std::fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

/// Folders nested deeper are not walked: as deep as a scan goes.
pub(crate) const MAX_DEPTH: usize = crate::scan::MAX_DEPTH;

/// Whether `name` can be given to a file or folder on Windows.
pub fn is_valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 255
        && name != "."
        && name != ".."
        && !name.chars().any(|c| matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control())
        && !is_unsafe_windows_name(std::ffi::OsStr::new(name))
        && !is_device_name(name)
}

/// Device names the general check does not cover: the console devices, and
/// serial and parallel ports numbered with a superscript digit.
fn is_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let numbered = |port: &str| stem.strip_prefix(port).is_some_and(|rest| matches!(rest, "\u{b9}" | "\u{b2}" | "\u{b3}"));
    matches!(stem.as_str(), "CONIN$" | "CONOUT$") || numbered("COM") || numbered("LPT")
}

/// Moves or renames `from` to `to` without ever replacing an entry that is
/// already there, and without copying to another volume.
#[cfg(windows)]
fn move_no_replace(from: &Path, to: &Path) -> Result<(), Refusal> {
    use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};
    use windows::core::HSTRING;
    const FILE_EXISTS: u32 = 80;
    const ALREADY_EXISTS: u32 = 183;
    const NOT_SAME_DEVICE: u32 = 17;
    const FILE_NOT_FOUND: u32 = 2;
    const PATH_NOT_FOUND: u32 = 3;
    // SAFETY: both arguments are valid, terminated strings for the duration
    // of the call. Without flags the call fails if `to` exists and if the
    // move would have to copy to another volume.
    let moved = unsafe { MoveFileExW(&HSTRING::from(from.as_os_str()), &HSTRING::from(to.as_os_str()), MOVE_FILE_FLAGS(0)) };
    moved.map_err(|error| match error.code().0 as u32 & 0xffff {
        FILE_EXISTS | ALREADY_EXISTS => Refusal::Exists,
        NOT_SAME_DEVICE => Refusal::OtherVolume,
        FILE_NOT_FOUND | PATH_NOT_FOUND => Refusal::Missing,
        _ => Refusal::Failed(error.message()),
    })
}

/// On other platforms, which are used for development only, the check and
/// the move are two steps.
#[cfg(not(windows))]
fn move_no_replace(from: &Path, to: &Path) -> Result<(), Refusal> {
    if to.symlink_metadata().is_ok() {
        return Err(Refusal::Exists);
    }
    std::fs::rename(from, to).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => Refusal::Missing,
        io::ErrorKind::CrossesDevices => Refusal::OtherVolume,
        _ => Refusal::Failed(error.to_string()),
    })
}

/// `name` with ` (n)` inserted before its extension; folders have none.
pub(crate) fn numbered(name: &str, dir: bool, n: u32) -> String {
    match name.rsplit_once('.') {
        Some((stem, extension)) if !dir && !stem.is_empty() => format!("{stem} ({n}).{extension}"),
        _ => format!("{name} ({n})"),
    }
}

/// Path components, compared the way the file system compares them.
pub(crate) fn folded(path: &Path) -> Vec<String> {
    path.components()
        .map(|part| {
            let text = part.as_os_str().to_string_lossy().into_owned();
            if cfg!(windows) { text.to_lowercase() } else { text }
        })
        .collect()
}

/// Entries below a directory that are examined before it is moved, and
/// counted to recognize it later.
const WALK_LIMIT: u64 = 50_000;

/// What an entry is on its volume; it stays the same when the entry is
/// moved or renamed there. `None` if it cannot be told.
#[cfg(windows)]
fn identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::windows::fs::OpenOptionsExt;
    // Opens directories too, does not follow a link, and asks for no access
    // to the content.
    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    let file = std::fs::OpenOptions::new().access_mode(0).custom_flags(BACKUP_SEMANTICS | OPEN_REPARSE_POINT).open(path).ok()?;
    crate::dupes::identity(&file)
}

#[cfg(not(windows))]
fn identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = path.symlink_metadata().ok()?;
    Some((metadata.dev(), metadata.ino()))
}

/// What an entry looked like right after an operation, to tell later
/// whether it still is the same entry with the same content.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Print {
    identity: Option<(u64, u64)>,
    dir: bool,
    /// Size and time of a file; of a directory, the number of entries below
    /// it and their total size, since its own time changes with its content.
    amount: u64,
    bytes: u64,
    modified: Option<SystemTime>,
    /// Of a directory: the names and times of the entries below it, mixed
    /// into one number, so that a file changed in place to the same size,
    /// or renamed, shows as well.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stamp: Option<u64>,
}

impl PartialEq for Print {
    /// The same entry with the same content. Records kept before the latest
    /// change below a directory was noted have none, and are compared
    /// without it, so that they can still be taken back.
    fn eq(&self, other: &Self) -> bool {
        self.identity == other.identity
            && self.dir == other.dir
            && self.amount == other.amount
            && self.bytes == other.bytes
            && self.modified == other.modified
            && (self.stamp.is_none() || other.stamp.is_none() || self.stamp == other.stamp)
    }
}

impl Eq for Print {}

/// One entry of a directory, its name and time, as a number to add up: the
/// sum does not depend on the order entries are listed in.
fn stamp_of(name: &std::ffi::OsStr, time: Option<SystemTime>) -> u64 {
    // FNV-1a over the name, then the time mixed in (SplitMix64).
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in name.as_encoded_bytes() {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
    }
    let nanos = time.and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |since| since.as_nanos() as u64);
    let mut mixed = (hash ^ nanos).wrapping_add(0x9e37_79b9_7f4a_7c15);
    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    mixed ^ (mixed >> 31)
}

/// Number and total size of the entries below `dir`, and their names and
/// times mixed into one number, up to [`WALK_LIMIT`] entries. Links are
/// counted but not followed.
fn contents(dir: &Path, depth: usize, count: &mut u64, bytes: &mut u64, stamp: &mut u64) {
    if depth >= MAX_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        if *count >= WALK_LIMIT {
            return;
        }
        *count += 1;
        let Ok(metadata) = entry.metadata() else { continue };
        *stamp = stamp.wrapping_add(stamp_of(&entry.file_name(), metadata.modified().ok()));
        if metadata.is_dir() && !is_elsewhere(&entry.path(), &metadata) {
            contents(&entry.path(), depth + 1, count, bytes, stamp);
        } else {
            *bytes += metadata.len();
        }
    }
}

pub(crate) fn print(path: &Path) -> Option<Print> {
    let metadata = path.symlink_metadata().ok()?;
    let dir = metadata.is_dir() && !is_elsewhere(path, &metadata);
    let (mut amount, mut bytes, mut stamp) = (0, metadata.len(), 0);
    if dir {
        bytes = 0;
        contents(path, 0, &mut amount, &mut bytes, &mut stamp);
    }
    Some(Print {
        identity: identity(path),
        dir,
        amount,
        bytes,
        modified: if dir { None } else { metadata.modified().ok() },
        stamp: dir.then_some(stamp),
    })
}

/// A protected entry below `dir`, if there is one: a location the list
/// names, or an entry that is protected by its name. At most
/// [`WALK_LIMIT`] entries are examined; links are not followed. A folder
/// nested too deep to be looked through is refused.
fn locked_below(dir: &Path, guard: &Guard) -> Option<Refusal> {
    fn walk(dir: &Path, guard: &Guard, depth: usize, left: &mut u64) -> Option<Refusal> {
        if depth >= MAX_DEPTH {
            return Some(Refusal::Failed("nested too deep".to_string()));
        }
        for entry in std::fs::read_dir(dir).ok()?.flatten() {
            if *left == 0 {
                return None;
            }
            *left -= 1;
            let path = entry.path();
            if let Some(reason) = locked(guard.check(&path)) {
                return Some(Refusal::Protected(reason));
            }
            let Ok(metadata) = entry.metadata() else { continue };
            if metadata.is_dir() && !is_elsewhere(&path, &metadata) {
                if let Some(refusal) = walk(&path, guard, depth + 1, left) {
                    return Some(refusal);
                }
            }
        }
        None
    }
    // As written and as resolved: a path through a link or a short name
    // names its protected folders differently.
    let real = std::fs::canonicalize(dir).ok();
    let real = real.as_deref().unwrap_or(dir);
    guard
        .protected_below(dir)
        .or_else(|| guard.protected_below(real))
        .map(Refusal::Protected)
        .or_else(|| walk(real, guard, 0, &mut WALK_LIMIT.clone()))
}

/// Checks that `from` may go to `to` as far as the protected list is concerned.
fn permit(from: &Path, to: &Path, guard: &Guard) -> Result<(), Refusal> {
    permit_for(from, to, guard, false)
}

/// As [`permit`]; a copy (`copy`) may leave a synchronized folder, since the
/// original stays in it.
pub(crate) fn permit_for(from: &Path, to: &Path, guard: &Guard, copy: bool) -> Result<(), Refusal> {
    let source = guard.check_resolved(from);
    if let Some(reason) = locked(source) {
        return Err(Refusal::Protected(reason));
    }
    let metadata = from.symlink_metadata().map_err(|_| Refusal::Missing)?;
    if !is_elsewhere(from, &metadata) {
        // The entry by its real, long name, so that a short name such as
        // `PROGRA~1` is judged like the name it stands for.
        if let Some(reason) = std::fs::canonicalize(from).ok().and_then(|real| locked(guard.check(&real))) {
            return Err(Refusal::Protected(reason));
        }
        // A folder is moved with everything in it.
        if metadata.is_dir() {
            if let Some(refusal) = locked_below(from, guard) {
                return Err(refusal);
            }
        }
    }
    let target = guard.check_resolved(to);
    if let Some(reason) = locked(target) {
        return Err(Refusal::IntoProtected(reason));
    }
    if !copy && source == Err(Reason::CloudSync) && target != Err(Reason::CloudSync) {
        return Err(Refusal::LeavesCloud);
    }
    Ok(())
}

/// Moves `from` into the directory `dir`, keeping its name. Returns where
/// it is now.
pub fn move_into(from: &Path, dir: &Path, on_conflict: OnConflict, guard: &Guard) -> Result<PathBuf, Refusal> {
    let metadata = from.symlink_metadata().map_err(|_| Refusal::Missing)?;
    let name = from.file_name().ok_or(Refusal::Protected(Reason::InvalidPath))?.to_string_lossy().into_owned();
    if !dir.is_dir() {
        return Err(Refusal::NoDestination);
    }
    let (source, target) = (folded(from), folded(dir));
    if source.len() == target.len() + 1 && source.starts_with(&target) {
        return Err(Refusal::SamePlace);
    }
    if metadata.is_dir() && target.starts_with(&source) {
        return Err(Refusal::IntoItself);
    }
    permit(from, &dir.join(&name), guard)?;

    let is_dir = metadata.is_dir();
    let mut to = dir.join(&name);
    for n in 2..1000 {
        match move_no_replace(from, &to) {
            Err(Refusal::Exists) if on_conflict == OnConflict::KeepBoth => to = dir.join(numbered(&name, is_dir, n)),
            Ok(()) => return Ok(to),
            Err(refusal) => return Err(refusal),
        }
    }
    Err(Refusal::Exists)
}

/// Gives `path` the name `name` in the same directory. Returns the new path.
pub fn rename(path: &Path, name: &str, guard: &Guard) -> Result<PathBuf, Refusal> {
    if !is_valid_name(name) {
        return Err(Refusal::InvalidName);
    }
    path.symlink_metadata().map_err(|_| Refusal::Missing)?;
    let parent = path.parent().ok_or(Refusal::Protected(Reason::InvalidPath))?;
    let to = parent.join(name);
    if path.file_name().is_some_and(|current| current == std::ffi::OsStr::new(name)) {
        return Err(Refusal::SamePlace);
    }
    permit(path, &to, guard)?;
    move_no_replace(path, &to)?;
    Ok(to)
}

/// Creates a folder named `name` in `parent`; if the name is taken, a
/// number is appended. Returns its path.
pub fn new_folder(parent: &Path, name: &str, guard: &Guard) -> Result<PathBuf, Refusal> {
    if !is_valid_name(name) {
        return Err(Refusal::InvalidName);
    }
    if !parent.is_dir() {
        return Err(Refusal::NoDestination);
    }
    if let Some(reason) = locked(guard.check_resolved(&parent.join(name))) {
        return Err(Refusal::IntoProtected(reason));
    }
    let mut path = parent.join(name);
    for n in 2..1000 {
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => path = parent.join(numbered(name, true, n)),
            Err(error) => return Err(Refusal::Failed(error.to_string())),
        }
    }
    Err(Refusal::Exists)
}

/// What was done, so that it can be undone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Move,
    Rename,
    NewFolder,
    /// A copy was made; `from` is the original.
    Copy,
    /// Moved to another drive: copied, then the original sent to the Recycle Bin.
    Transfer,
    /// Sent to the Recycle Bin; `from` and `to` are where it was.
    Recycle,
}

/// One operation, with what is needed to take it back, also later.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Record {
    batch: u64,
    pub action: Action,
    /// Where the entry was before; unused for a new folder.
    pub from: PathBuf,
    /// Where it is now.
    pub to: PathBuf,
    /// What the entry looked like right after the operation.
    print: Option<Print>,
    /// Of a move to another drive: the original as it was sent to the
    /// Recycle Bin, and how to find it there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<Print>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) sent: Option<Sent>,
}

/// Counts of what the journal holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Moves, to another drive as well.
    pub moves: usize,
    pub renames: usize,
    pub folders: usize,
    pub copies: usize,
    /// Entries sent to the Recycle Bin.
    pub deleted: usize,
    /// Number of steps that can be undone.
    pub steps: usize,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct UndoReport {
    pub restored: usize,
    /// What could not be put back, by its current path.
    pub failed: Vec<(PathBuf, Refusal)>,
}

/// One step of the journal as it is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepView {
    batch: u64,
    /// What the first operation of the step did; a step does one kind of thing.
    pub action: Action,
    pub count: usize,
    /// Of the first operation: where the entry was, and where it is now.
    pub from: PathBuf,
    pub to: PathBuf,
}

/// Everything done in one session, in order. One user action, such as
/// dropping several files, is one step.
#[derive(Debug, Default)]
pub struct Journal {
    records: Vec<Record>,
    next_batch: u64,
}

impl Journal {
    /// The number of the latest step that can be undone.
    pub fn last_step(&self) -> Option<u64> {
        self.records.last().map(|record| record.batch)
    }

    /// Starts a new step and returns its number.
    pub fn begin(&mut self) -> u64 {
        self.next_batch += 1;
        self.next_batch
    }

    /// Notes that `from` now is `to`, as part of step `batch`.
    /// Returns the record, to be kept for later as well.
    pub fn record(&mut self, batch: u64, action: Action, from: &Path, to: &Path) -> Record {
        let record = Record {
            batch,
            action,
            from: from.to_path_buf(),
            to: to.to_path_buf(),
            print: print(to),
            source: None,
            sent: None,
        };
        self.records.push(record.clone());
        record
    }

    /// Notes a move to another drive: `from` was copied to `to`, and the
    /// original, which looked like `source`, was sent to the Recycle Bin.
    pub fn record_transfer(&mut self, batch: u64, from: &Path, to: &Path, source: Print, sent: Sent) -> Record {
        let mut record = self.record(batch, Action::Transfer, from, to);
        record.source = Some(source);
        record.sent = Some(sent);
        if let Some(last) = self.records.last_mut() {
            *last = record.clone();
        }
        record
    }

    /// Notes that `from`, which looked like `source`, was sent to the
    /// Recycle Bin as `sent`, as part of step `batch`.
    pub fn record_recycle(&mut self, batch: u64, from: &Path, source: Print, sent: Sent) -> Record {
        let record = Record {
            batch,
            action: Action::Recycle,
            from: from.to_path_buf(),
            to: from.to_path_buf(),
            print: None,
            source: Some(source),
            sent: Some(sent),
        };
        self.records.push(record.clone());
        record
    }

    /// The steps that can be undone, latest first: what each did, to how
    /// many entries, and its first record.
    pub fn steps(&self) -> Vec<StepView> {
        let mut views: Vec<StepView> = Vec::new();
        for record in &self.records {
            match views.last_mut() {
                Some(view) if view.batch == record.batch => view.count += 1,
                _ => views.push(StepView { batch: record.batch, action: record.action, count: 1, from: record.from.clone(), to: record.to.clone() }),
            }
        }
        views.reverse();
        views
    }

    pub fn summary(&self) -> Summary {
        let count = |action: Action| self.records.iter().filter(|record| record.action == action).count();
        let mut steps: Vec<u64> = self.records.iter().map(|record| record.batch).collect();
        steps.dedup();
        Summary {
            moves: count(Action::Move) + count(Action::Transfer),
            renames: count(Action::Rename),
            folders: count(Action::NewFolder),
            copies: count(Action::Copy),
            deleted: count(Action::Recycle),
            steps: steps.len(),
        }
    }

    /// Undoes the last step, latest operation first.
    pub fn undo_last(&mut self, guard: &Guard) -> UndoReport {
        let mut report = UndoReport::default();
        let Some(batch) = self.records.last().map(|record| record.batch) else { return report };
        while self.records.last().is_some_and(|record| record.batch == batch) {
            let Some(record) = self.records.pop() else { break };
            match undo(&record, guard) {
                Ok(()) => report.restored += 1,
                Err(refusal) => report.failed.push((record.to, refusal)),
            }
        }
        report
    }

    /// Undoes every step, latest first.
    pub fn undo_all(&mut self, guard: &Guard) -> UndoReport {
        let mut report = UndoReport::default();
        while !self.records.is_empty() {
            let step = self.undo_last(guard);
            report.restored += step.restored;
            report.failed.extend(step.failed);
        }
        report
    }
}

/// Where an entry that was moved, renamed or made is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whereabouts {
    /// Where it was left, as it was left: can be taken back.
    AsLeft,
    /// Not there any more.
    Gone,
    /// There, but changed since, or another entry of that name.
    Changed,
    /// Its old place is taken.
    Occupied,
    /// Back where it was, as it was: taken back already.
    Back,
}

/// Where the entry of a record is now, before it is taken back.
pub fn whereabouts(record: &Record) -> Whereabouts {
    if record.action == Action::Recycle {
        return recycled_whereabouts(record);
    }
    if matches!(record.action, Action::Copy | Action::Transfer) {
        return copy_whereabouts(record);
    }
    let Some(now) = print(&record.to) else {
        let back = record.action == Action::NewFolder || (record.print.is_some() && print(&record.from) == record.print);
        return if back { Whereabouts::Back } else { Whereabouts::Gone };
    };
    if record.print.as_ref().is_some_and(|then| *then != now) {
        return Whereabouts::Changed;
    }
    if record.action != Action::NewFolder && std::fs::symlink_metadata(&record.from).is_ok() {
        return Whereabouts::Occupied;
    }
    Whereabouts::AsLeft
}

/// Of an entry sent to the Recycle Bin: back once its place holds it as it
/// was, else as the Recycle Bin tells.
fn recycled_whereabouts(record: &Record) -> Whereabouts {
    if std::fs::symlink_metadata(&record.from).is_ok() {
        return if record.source.is_some() && print(&record.from) == record.source { Whereabouts::Back } else { Whereabouts::Occupied };
    }
    let Some(sent) = &record.sent else { return Whereabouts::Gone };
    match recycle::whereabouts(std::slice::from_ref(sent)).ok().and_then(|found| found.into_iter().next()) {
        Some(recycle::Whereabouts::InBin) => Whereabouts::AsLeft,
        Some(recycle::Whereabouts::Occupied) => Whereabouts::Occupied,
        Some(recycle::Whereabouts::Gone) => Whereabouts::Gone,
        Some(recycle::Whereabouts::Unclear) | None => Whereabouts::Changed,
    }
}

/// Of a copy, or a move to another drive: a copy that is gone is taken back
/// (or removed by the user, which leaves nothing to take back either).
fn copy_whereabouts(record: &Record) -> Whereabouts {
    let original_back = || record.source.is_some() && print(&record.from) == record.source;
    let Some(now) = print(&record.to) else {
        return if record.action == Action::Copy || original_back() { Whereabouts::Back } else { Whereabouts::Gone };
    };
    if record.print.as_ref().is_some_and(|then| *then != now) {
        return Whereabouts::Changed;
    }
    if record.action == Action::Transfer && std::fs::symlink_metadata(&record.from).is_ok() && !original_back() {
        return Whereabouts::Occupied;
    }
    Whereabouts::AsLeft
}

/// Joins `later` to `earlier` if it moved or renamed the very entry
/// `earlier` left, so that taking back goes to where it was first: a name
/// changed from A to B and back to A ends as A. Returns `None` if they are
/// about different entries, else whether the entry is back where it was.
pub fn follow(earlier: &mut Record, later: &Record) -> Option<bool> {
    let same = |one: &Path, other: &Path| {
        let key = |path: &Path| if cfg!(windows) { display_path(path).to_lowercase() } else { display_path(path) };
        key(one) == key(other)
    };
    // A copy is taken back on its own: what came of it later is another step.
    let apart = |action: Action| matches!(action, Action::NewFolder | Action::Copy | Action::Transfer | Action::Recycle);
    if apart(earlier.action) || apart(later.action) || !same(&earlier.to, &later.from) {
        return None;
    }
    earlier.to = later.to.clone();
    earlier.print = later.print.clone();
    earlier.action = later.action;
    Some(same(&earlier.from, &earlier.to))
}

/// Takes one operation back, as [`Journal::undo_last`] does.
pub fn undo_record(record: &Record, guard: &Guard) -> Result<(), Refusal> {
    undo(record, guard)
}

/// Puts one entry back. Nothing is replaced: if its old place is taken, or
/// the entry is not what was moved or holds something else by now, it
/// stays where it is.
fn undo(record: &Record, guard: &Guard) -> Result<(), Refusal> {
    if record.action == Action::Recycle {
        return undo_recycle(record, guard);
    }
    if matches!(record.action, Action::Copy | Action::Transfer) {
        return undo_copy(record, guard);
    }
    let now = print(&record.to).ok_or(Refusal::Missing)?;
    if record.print.as_ref().is_some_and(|then| *then != now) {
        // Another entry of that name, or the same one with other content:
        // for example a file that was put into a moved folder afterwards.
        return Err(if record.action == Action::NewFolder && now.dir && now.amount > 0 { Refusal::NotEmpty } else { Refusal::Changed });
    }
    if record.action == Action::NewFolder {
        // `remove_dir` only ever removes an empty directory.
        return std::fs::remove_dir(&record.to).map_err(|error| match error.kind() {
            io::ErrorKind::DirectoryNotEmpty => Refusal::NotEmpty,
            io::ErrorKind::NotFound => Refusal::Missing,
            _ => Refusal::Failed(error.to_string()),
        });
    }
    if !record.from.parent().is_some_and(Path::is_dir) {
        return Err(Refusal::NoDestination);
    }
    if let Some(reason) = locked(guard.check_resolved(&record.to)) {
        return Err(Refusal::Protected(reason));
    }
    // Going back into a folder the user protects removes nothing there.
    if let Some(reason) = locked(guard.check_resolved(&record.from)).filter(|reason| *reason != Reason::UserProtected) {
        return Err(Refusal::IntoProtected(reason));
    }
    move_no_replace(&record.to, &record.from)
}

/// Brings an entry back from the Recycle Bin to where it was. Nothing is
/// replaced: if its place is taken, it stays in the Recycle Bin.
fn undo_recycle(record: &Record, guard: &Guard) -> Result<(), Refusal> {
    let Some(sent) = &record.sent else { return Err(Refusal::Missing) };
    if std::fs::symlink_metadata(&record.from).is_ok() {
        return if record.source.is_some() && print(&record.from) == record.source { Ok(()) } else { Err(Refusal::Exists) };
    }
    if !record.from.parent().is_some_and(Path::is_dir) {
        return Err(Refusal::NoDestination);
    }
    // Going back into a folder the user protects removes nothing there.
    if let Some(reason) = locked(guard.check_resolved(&record.from)).filter(|reason| *reason != Reason::UserProtected) {
        return Err(Refusal::IntoProtected(reason));
    }
    let restored = recycle::restore_sent(std::slice::from_ref(sent)).map_err(|error| Refusal::Failed(error.to_string()))?;
    match restored.into_iter().next() {
        Some(Ok(())) => Ok(()),
        Some(Err(recycle::Whereabouts::Occupied)) => Err(Refusal::Exists),
        Some(Err(recycle::Whereabouts::Gone)) | None => Err(Refusal::Missing),
        Some(Err(_)) => Err(Refusal::Failed("the entry could not be told apart in the Recycle Bin".to_string())),
    }
}

/// Takes back a copy by sending it to the Recycle Bin, if it is still as it
/// was made. Of a move to another drive, the original is brought back from
/// the Recycle Bin first, and the copy goes only once the original is back
/// as it was: the user never ends up without either.
fn undo_copy(record: &Record, guard: &Guard) -> Result<(), Refusal> {
    let now = print(&record.to).ok_or(Refusal::Missing)?;
    if record.print.as_ref().is_some_and(|then| *then != now) {
        return Err(Refusal::Changed);
    }
    if let Some(reason) = locked(guard.check_resolved(&record.to)) {
        return Err(Refusal::Protected(reason));
    }
    if record.action == Action::Transfer {
        let (Some(source), Some(sent)) = (&record.source, &record.sent) else { return Err(Refusal::Missing) };
        if std::fs::symlink_metadata(&record.from).is_err() {
            if !record.from.parent().is_some_and(Path::is_dir) {
                return Err(Refusal::NoDestination);
            }
            let restored = recycle::restore_sent(std::slice::from_ref(sent)).map_err(|error| Refusal::Failed(error.to_string()))?;
            match restored.into_iter().next() {
                Some(Ok(())) => {}
                Some(Err(recycle::Whereabouts::Occupied)) => return Err(Refusal::Exists),
                Some(Err(recycle::Whereabouts::Gone)) | None => return Err(Refusal::Missing),
                Some(Err(_)) => return Err(Refusal::Failed("the original could not be told apart in the Recycle Bin".to_string())),
            }
        }
        if print(&record.from).as_ref() != Some(source) {
            return Err(if std::fs::symlink_metadata(&record.from).is_ok() { Refusal::Exists } else { Refusal::Missing });
        }
    }
    recycle::send_one(&record.to).map(|_| ()).map_err(Refusal::Failed)
}

/// A personal folder Windows knows the location of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Desktop,
    Downloads,
    Documents,
    Pictures,
    Videos,
    Music,
}

/// Where the personal folders of the user are. They are asked from Windows
/// instead of being derived from the profile directory, because every one
/// of them can be relocated.
#[cfg(windows)]
pub fn known_folders() -> Vec<(Place, PathBuf)> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Videos, KF_FLAG_DEFAULT, SHGetKnownFolderPath};

    let wanted = [
        (Place::Desktop, FOLDERID_Desktop),
        (Place::Downloads, FOLDERID_Downloads),
        (Place::Documents, FOLDERID_Documents),
        (Place::Pictures, FOLDERID_Pictures),
        (Place::Videos, FOLDERID_Videos),
        (Place::Music, FOLDERID_Music),
    ];
    let mut found = Vec::new();
    for (place, id) in wanted {
        // SAFETY: the identifier outlives the call; the returned string is
        // valid until it is freed below, after it has been copied.
        let Ok(text) = (unsafe { SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None) }) else { continue };
        let path = unsafe { text.to_string() }.ok().map(PathBuf::from);
        unsafe { CoTaskMemFree(Some(text.0 as *const core::ffi::c_void)) };
        if let Some(path) = path.filter(|path| path.is_dir()) {
            found.push((place, path));
        }
    }
    found
}

#[cfg(not(windows))]
pub fn known_folders() -> Vec<(Place, PathBuf)> {
    Vec::new()
}
