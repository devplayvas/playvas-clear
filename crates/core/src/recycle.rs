//! Recycle Bin operations.
//!
//! Items are moved with the operating system's own Recycle Bin facility, so
//! they appear in the Recycle Bin exactly as if removed in File Explorer and
//! can be restored from there as well.
//!
//! Every operation works item by item and reports each outcome separately.
//! A partial failure therefore never hides what did happen.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub use trash::Error;

/// Outcome of [`send`].
#[derive(Debug, Default)]
pub struct SendReport {
    /// Items now in the Recycle Bin, as the locations recorded there. Pass
    /// these to [`restore`] to bring them back.
    pub sent: Vec<PathBuf>,
    /// Items that were not handled on their own because a directory
    /// containing them was part of the same request.
    pub covered: Vec<PathBuf>,
    /// Items that are still in place, with the reason.
    pub failed: Vec<(PathBuf, String)>,
}

/// Outcome of [`restore`].
#[derive(Debug, Default)]
pub struct RestoreReport {
    /// Items that are back at their original location.
    pub restored: Vec<PathBuf>,
    /// Requested locations for which the Recycle Bin holds no item.
    pub not_found: Vec<PathBuf>,
    /// Items that are still in the Recycle Bin, with the reason.
    pub failed: Vec<(PathBuf, String)>,
}

/// Moves the given files or directories to the Recycle Bin.
///
/// Links are moved as links; their targets are not touched. An item counts
/// as sent only after it has been confirmed gone from its location.
pub fn send(paths: &[PathBuf]) -> SendReport {
    let mut report = SendReport::default();
    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut seen = HashSet::new();
    for path in paths {
        if let Err(err) = fs::symlink_metadata(path) {
            report.failed.push((path.clone(), err.to_string()));
            continue;
        }
        let location = match recorded_location(path) {
            Ok(location) => location,
            Err(err) => {
                report.failed.push((path.clone(), err.to_string()));
                continue;
            }
        };
        // Every part of the path counts: a directory named `dir.` would be
        // read as `dir` just the same.
        let unsafe_part = location.components().any(|part| matches!(part, std::path::Component::Normal(name) if is_unsafe_windows_name(name)));
        if cfg!(windows) && unsafe_part {
            let reason = "the name cannot be handled safely by the Recycle Bin";
            report.failed.push((location, reason.to_string()));
            continue;
        }
        if seen.insert(key(&location)) {
            candidates.push(location);
        }
    }

    // Shorter paths first, so that a directory is seen before its contents.
    candidates.sort_by_key(|p| p.components().count());
    let mut accepted: Vec<PathBuf> = Vec::new();
    for location in candidates {
        if accepted.iter().any(|dir| is_inside(&location, dir)) {
            report.covered.push(location);
        } else {
            accepted.push(location);
        }
    }

    for location in accepted {
        match recycle_one(&location) {
            Err(reason) => report.failed.push((location, reason)),
            Ok(()) => match fs::symlink_metadata(&location) {
                Err(err) if err.kind() == io::ErrorKind::NotFound => report.sent.push(location),
                _ => report.failed.push((location, "the item is still in place".to_string())),
            },
        }
    }
    report
}

/// Moves one item to the Recycle Bin, refusing to delete it permanently.
#[cfg(windows)]
fn recycle_one(location: &Path) -> Result<(), String> {
    windows_shell::recycle(location)
}

#[cfg(not(windows))]
fn recycle_one(location: &Path) -> Result<(), String> {
    trash::delete(location).map_err(|err| err.to_string())
}

/// Restores items to their original locations.
///
/// `locations` are original locations as returned in [`SendReport::sent`].
/// For each one the most recently removed matching item is restored. An
/// existing item at the destination is never overwritten. An error is
/// returned only when the Recycle Bin itself cannot be read.
pub fn restore(locations: &[PathBuf]) -> Result<RestoreReport, Error> {
    let listed = trash::os_limited::list()?;
    let mut report = RestoreReport::default();
    let mut seen = HashSet::new();
    for wanted in locations {
        let wanted = recorded_location(wanted).unwrap_or_else(|_| wanted.clone());
        let wanted_key = key(&wanted);
        if !seen.insert(wanted_key.clone()) {
            continue;
        }
        let newest = listed
            .iter()
            .filter(|item| key(&plain(item.original_path())) == wanted_key)
            .max_by_key(|item| item.time_deleted);
        let Some(item) = newest else {
            report.not_found.push(wanted);
            continue;
        };
        if fs::symlink_metadata(&wanted).is_ok() {
            report.failed.push((wanted, "an item already exists at the destination".to_string()));
            continue;
        }
        match trash::os_limited::restore_all([item.clone()]) {
            Err(err) => report.failed.push((wanted, err.to_string())),
            Ok(()) if fs::symlink_metadata(&wanted).is_ok() => report.restored.push(wanted),
            Ok(()) => report.failed.push((wanted, "the item did not reappear".to_string())),
        }
    }
    Ok(report)
}

/// An item that was sent to the Recycle Bin, as it is kept to bring it back
/// later: where it was, how large a file it was, and between which moments
/// it was sent, in seconds since 1970.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Sent {
    pub path: PathBuf,
    /// The size of a file; `None` for a directory.
    pub bytes: Option<u64>,
    pub from: i64,
    pub to: i64,
}

/// Where an item that was sent is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whereabouts {
    /// Exactly one item of the Recycle Bin matches it.
    InBin,
    /// None does: it was restored, emptied or removed from there.
    Gone,
    /// More than one does, so which one it is cannot be told.
    Unclear,
    /// Something is at its old location now; it would not be replaced.
    Occupied,
}

/// Leeway of the times compared, in seconds, for clocks of file systems.
const LEEWAY: i64 = 5;

/// The items of the Recycle Bin by the key of where they were, so that one
/// is found without going through all of them.
pub(crate) struct Listed<'a> {
    items: &'a [trash::TrashItem],
    by_place: std::collections::HashMap<std::ffi::OsString, Vec<usize>>,
}

impl<'a> Listed<'a> {
    pub(crate) fn new(items: &'a [trash::TrashItem]) -> Listed<'a> {
        let mut by_place: std::collections::HashMap<std::ffi::OsString, Vec<usize>> = std::collections::HashMap::new();
        for (at, item) in items.iter().enumerate() {
            by_place.entry(key(&plain(item.original_path()))).or_default().push(at);
        }
        Listed { items, by_place }
    }

    /// The one item that is `sent`: the same location, sent in the same
    /// moments, of the same size. Never just the latest of a name, which may
    /// be another file removed there later.
    pub(crate) fn matching(&self, sent: &Sent) -> Result<&'a trash::TrashItem, Whereabouts> {
        let candidates = self.by_place.get(&key(&sent.path)).map(Vec::as_slice).unwrap_or_default();
        let mut found = candidates.iter().map(|&at| &self.items[at]).filter(|item| {
            (sent.from - LEEWAY..=sent.to + LEEWAY).contains(&item.time_deleted)
                && match (sent.bytes, item_size(item)) {
                    (Some(bytes), Some(trash::TrashItemSize::Bytes(size))) => size == bytes,
                    (None, Some(trash::TrashItemSize::Entries(_))) => true,
                    _ => false,
                }
        });
        match (found.next(), found.next()) {
            (Some(item), None) => Ok(item),
            (None, _) => Err(Whereabouts::Gone),
            (Some(_), Some(_)) => Err(Whereabouts::Unclear),
        }
    }
}

/// Where the content of an item really lies, if it can be told: on Windows
/// the item names it; elsewhere it lies beside its information file.
pub(crate) fn content_of(item: &trash::TrashItem) -> Option<PathBuf> {
    let id = PathBuf::from(&item.id);
    if cfg!(windows) {
        return Some(id);
    }
    let info = id.file_stem()?.to_owned();
    Some(id.parent()?.parent()?.join("files").join(info))
}

/// The size of a file of the Recycle Bin, or that it is a directory, read
/// from its content. The shell cannot tell it for every file: it fails for
/// archives it shows as folders, such as `.zip` and `.cab`.
pub(crate) fn item_size(item: &trash::TrashItem) -> Option<trash::TrashItemSize> {
    if let Some(meta) = content_of(item).and_then(|content| fs::symlink_metadata(content).ok()) {
        return Some(if meta.is_dir() { trash::TrashItemSize::Entries(0) } else { trash::TrashItemSize::Bytes(meta.len()) });
    }
    trash::os_limited::metadata(item).ok().map(|meta| meta.size)
}

/// Where each of the items is now. An error only when the Recycle Bin
/// itself cannot be read.
pub fn whereabouts(sent: &[Sent]) -> Result<Vec<Whereabouts>, Error> {
    let items = trash::os_limited::list()?;
    let listed = Listed::new(&items);
    Ok(sent
        .iter()
        .map(|one| match listed.matching(one) {
            Ok(_) if fs::symlink_metadata(&one.path).is_ok() => Whereabouts::Occupied,
            Ok(_) => Whereabouts::InBin,
            Err(other) => other,
        })
        .collect())
}

/// Brings items back to where they were, each only if it is found as
/// [`whereabouts`] tells and nothing is in its place. Returns what became of
/// each: `Ok` once it is back, or where it is instead.
pub fn restore_sent(sent: &[Sent]) -> Result<Vec<Result<(), Whereabouts>>, Error> {
    let items = trash::os_limited::list()?;
    let listed = Listed::new(&items);
    Ok(sent
        .iter()
        .map(|one| {
            let item = listed.matching(one)?;
            if fs::symlink_metadata(&one.path).is_ok() {
                return Err(Whereabouts::Occupied);
            }
            match trash::os_limited::restore_all([item.clone()]) {
                Ok(()) if fs::symlink_metadata(&one.path).is_ok() => Ok(()),
                // Not back, and maybe not in the Recycle Bin any more either.
                _ => Err(if fs::symlink_metadata(&one.path).is_ok() { Whereabouts::Occupied } else { Whereabouts::Unclear }),
            }
        })
        .collect())
}

/// The moment, in seconds since 1970, as the Recycle Bin records it.
pub fn now_seconds() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs() as i64)
}

/// Sends one file or directory and tells how to find it again.
pub fn send_one(path: &Path) -> Result<Sent, String> {
    let meta = fs::symlink_metadata(path).map_err(|err| err.to_string())?;
    let bytes = (!meta.is_dir()).then_some(meta.len());
    let from = now_seconds();
    let report = send(std::slice::from_ref(&path.to_path_buf()));
    if let Some((_, why)) = report.failed.into_iter().next() {
        return Err(why);
    }
    let location = report.sent.into_iter().next().ok_or_else(|| "the item was not moved".to_string())?;
    Ok(Sent { path: location, bytes, from, to: now_seconds() })
}

/// The location the Recycle Bin records for `path`: the canonical parent
/// directory joined with the item's own name. The item itself is not
/// resolved, so a link stays a link.
fn recorded_location(path: &Path) -> io::Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "the path has no parent or name");
    let name = absolute.file_name().ok_or_else(invalid)?;
    let parent = absolute.parent().ok_or_else(invalid)?;
    Ok(plain(fs::canonicalize(parent)?.join(name)))
}

/// Removes the Windows extended-length prefix, which the Recycle Bin does
/// not record.
#[cfg(windows)]
pub(crate) fn plain(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        PathBuf::from(rest.to_string())
    } else {
        path
    }
}

#[cfg(not(windows))]
pub(crate) fn plain(path: PathBuf) -> PathBuf {
    path
}

/// Comparison key of a location. Windows compares names without regard to
/// case; directories configured as case-sensitive are not distinguished.
#[cfg(windows)]
fn key(path: &Path) -> std::ffi::OsString {
    path.to_string_lossy().to_lowercase().into()
}

#[cfg(not(windows))]
fn key(path: &Path) -> std::ffi::OsString {
    path.as_os_str().to_owned()
}

fn is_inside(path: &Path, dir: &Path) -> bool {
    let (path, dir) = (PathBuf::from(key(path)), PathBuf::from(key(dir)));
    path != dir && path.starts_with(&dir)
}

/// Names that the regular Windows path syntax silently maps to a different
/// file: names ending in a dot or a space, and reserved device names.
pub fn is_unsafe_windows_name(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    if name.ends_with('.') || name.ends_with(' ') {
        return true;
    }
    let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0')
}

/// Windows shell access.
///
/// When the shell runs without user interface it answers "yes" to its own
/// "this item will be permanently deleted" prompt, which appears wherever
/// the Recycle Bin cannot take an item: volumes without a Recycle Bin, a
/// Recycle Bin that is switched off, or an item larger than its capacity.
/// The operation flags alone do not prevent this. The progress sink below
/// therefore inspects every item immediately before it is removed and aborts
/// unless the shell has marked it as going to the Recycle Bin.
#[cfg(windows)]
mod windows_shell {
    use std::cell::Cell;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows::Win32::Foundation::E_ABORT;
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    };
    use windows::Win32::UI::Shell::{
        FOF_NO_UI, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation, IFileOperation,
        IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem, SHCreateItemFromParsingName,
        TSF_DELETE_RECYCLE_IF_POSSIBLE,
    };
    use windows::core::{ComObject, HRESULT, PCWSTR, Ref, implement};

    #[implement(IFileOperationProgressSink)]
    struct RecycleOnly {
        refused: Cell<bool>,
        lost: Cell<bool>,
    }

    #[allow(non_snake_case)] // the method names are COM's
    impl IFileOperationProgressSink_Impl for RecycleOnly_Impl {
        fn PreDeleteItem(&self, flags: u32, _item: Ref<'_, IShellItem>) -> windows::core::Result<()> {
            if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
                self.refused.set(true);
                return Err(E_ABORT.into());
            }
            Ok(())
        }
        fn PostDeleteItem(
            &self,
            _flags: u32,
            _item: Ref<'_, IShellItem>,
            result: HRESULT,
            new_item: Ref<'_, IShellItem>,
        ) -> windows::core::Result<()> {
            // A recycled item is reported with its new place in the Recycle Bin.
            if result.is_ok() && new_item.is_none() {
                self.lost.set(true);
            }
            Ok(())
        }
        fn StartOperations(&self) -> windows::core::Result<()> {
            Ok(())
        }
        fn FinishOperations(&self, _result: HRESULT) -> windows::core::Result<()> {
            Ok(())
        }
        fn PreRenameItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
            Ok(())
        }
        fn PostRenameItem(
            &self,
            _: u32,
            _: Ref<'_, IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<'_, IShellItem>,
        ) -> windows::core::Result<()> {
            Ok(())
        }
        fn PreMoveItem(
            &self,
            _: u32,
            _: Ref<'_, IShellItem>,
            _: Ref<'_, IShellItem>,
            _: &PCWSTR,
        ) -> windows::core::Result<()> {
            Ok(())
        }
        fn PostMoveItem(
            &self,
            _: u32,
            _: Ref<'_, IShellItem>,
            _: Ref<'_, IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<'_, IShellItem>,
        ) -> windows::core::Result<()> {
            Ok(())
        }
        fn PreCopyItem(
            &self,
            _: u32,
            _: Ref<'_, IShellItem>,
            _: Ref<'_, IShellItem>,
            _: &PCWSTR,
        ) -> windows::core::Result<()> {
            Ok(())
        }
        fn PostCopyItem(
            &self,
            _: u32,
            _: Ref<'_, IShellItem>,
            _: Ref<'_, IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<'_, IShellItem>,
        ) -> windows::core::Result<()> {
            Ok(())
        }
        fn PreNewItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
            Ok(())
        }
        fn PostNewItem(
            &self,
            _: u32,
            _: Ref<'_, IShellItem>,
            _: &PCWSTR,
            _: &PCWSTR,
            _: u32,
            _: HRESULT,
            _: Ref<'_, IShellItem>,
        ) -> windows::core::Result<()> {
            Ok(())
        }
        fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
            Ok(())
        }
        fn ResetTimer(&self) -> windows::core::Result<()> {
            Ok(())
        }
        fn PauseTimer(&self) -> windows::core::Result<()> {
            Ok(())
        }
        fn ResumeTimer(&self) -> windows::core::Result<()> {
            Ok(())
        }
    }

    pub fn recycle(location: &Path) -> Result<(), String> {
        let wide: Vec<u16> = location.as_os_str().encode_wide().chain(Some(0)).collect();
        // SAFETY: plain COM calls; `wide` is NUL-terminated and outlives them,
        // and COM is uninitialized only when this call initialized it.
        unsafe {
            let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let outcome = perform(&wide);
            if initialized {
                CoUninitialize();
            }
            outcome
        }
    }

    unsafe fn perform(wide: &[u16]) -> Result<(), String> {
        let text = |err: windows::core::Error| err.to_string();
        unsafe {
            let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).map_err(text)?;
            operation
                .SetOperationFlags(FOF_NO_UI | FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE)
                .map_err(text)?;
            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).map_err(text)?;
            operation.DeleteItem(&item, None).map_err(text)?;

            let sink = ComObject::new(RecycleOnly { refused: Cell::new(false), lost: Cell::new(false) });
            let sink_interface: IFileOperationProgressSink = sink.to_interface();
            let cookie = operation.Advise(&sink_interface).map_err(text)?;
            let performed = operation.PerformOperations();
            let aborted = operation.GetAnyOperationsAborted().map(|flag| flag.as_bool());
            // Detach before returning: the operation holds a reference to the sink.
            let _ = operation.Unadvise(cookie);

            if sink.refused.get() {
                return Err("this location has no Recycle Bin for the item; it was left in place".to_string());
            }
            if sink.lost.get() {
                return Err("the item was removed without reaching the Recycle Bin".to_string());
            }
            performed.map_err(text)?;
            if aborted.map_err(text)? {
                return Err("the Recycle Bin did not accept the item".to_string());
            }
            Ok(())
        }
    }
}
