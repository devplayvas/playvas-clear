//! Copying for the folder organizer, and moving to another drive.
//!
//! A move to another drive is a copy, compared with its original, after
//! which the original goes to the Recycle Bin, never removed for good.
//! Nothing that is there already is replaced: a taken name gets a number.
//! When a copy fails or is stopped, only what this module created for it
//! is removed again, file by file and empty folder by empty folder.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::organize::{MAX_DEPTH, Print, Refusal, folded, is_elsewhere, locked, numbered, permit_for, print};
use crate::protect::{Guard, Reason};
use crate::recycle::{self, Sent};

/// Told how far a copy has come, and asked whether to go on.
pub trait Watch: Sync {
    /// `bytes` more have been copied.
    fn advance(&self, bytes: u64);
    /// Whether the copy is to stop.
    fn stopped(&self) -> bool;
}

/// What a file or folder holds. Links are counted, not followed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub files: u64,
    pub folders: u64,
    pub bytes: u64,
    pub links: u64,
}

impl Tally {
    fn add(&mut self, other: Tally) {
        self.files += other.files;
        self.folders += other.folders;
        self.bytes += other.bytes;
        self.links += other.links;
    }
}

/// Counts everything below `path`, however many. Fails if any part cannot
/// be read or folders are nested deeper than [`MAX_DEPTH`]. Links and files
/// of cloud storage count as links.
pub fn tally(path: &Path) -> io::Result<Tally> {
    tally_below(path, 0, &|| false)
}

fn tally_below(path: &Path, depth: usize, stopped: &dyn Fn() -> bool) -> io::Result<Tally> {
    if stopped() {
        return Err(io::Error::from(io::ErrorKind::Interrupted));
    }
    let metadata = path.symlink_metadata()?;
    let mut found = Tally::default();
    if is_elsewhere(path, &metadata) {
        found.links = 1;
    } else if metadata.is_dir() {
        if depth >= MAX_DEPTH {
            return Err(io::Error::other("nested too deep"));
        }
        found.folders = 1;
        for entry in fs::read_dir(path)? {
            found.add(tally_below(&entry?.path(), depth + 1, stopped)?);
        }
    } else {
        found.files = 1;
        found.bytes = metadata.len();
    }
    Ok(found)
}

/// What the entries hold together, as far as they can be read: for the
/// confirmation before they are carried.
pub fn measure(paths: &[PathBuf]) -> Tally {
    measure_until(paths, &|| false).unwrap_or_default()
}

/// As [`measure`], until `stopped` says so: then nothing.
pub fn measure_until(paths: &[PathBuf], stopped: &dyn Fn() -> bool) -> Option<Tally> {
    let mut total = Tally::default();
    for path in paths {
        if let Ok(found) = tally_below(path, 0, stopped) {
            total.add(found);
        }
        if stopped() {
            return None;
        }
    }
    Some(total)
}

/// Copies `from` into the directory `dir`. A taken name gets a number, as
/// does a copy into the folder `from` is in. Links inside folders are not
/// copied. Returns where the copy is.
pub fn copy_into(from: &Path, dir: &Path, guard: &Guard, watch: &dyn Watch) -> Result<PathBuf, Refusal> {
    let (to, _, _) = carry(from, dir, guard, watch, true)?;
    Ok(to)
}

/// The outcome of [`transfer_into`].
#[derive(Debug)]
pub struct Transferred {
    pub to: PathBuf,
    /// The original as it was when it was sent to the Recycle Bin, and how to find it there.
    pub source: Print,
    pub sent: Sent,
}

/// Moves `from` into `dir` on another drive: copies it, compares the copy
/// with the original, and sends the original to the Recycle Bin. If any of
/// this fails, the copy is taken away again and the original stays.
pub fn transfer_into(from: &Path, dir: &Path, guard: &Guard, watch: &dyn Watch) -> Result<Transferred, Refusal> {
    // The original as it was last compared, sent right away.
    let (to, made, source) = carry(from, dir, guard, watch, false)?;
    match recycle::send_one(from) {
        Ok(sent) => Ok(Transferred { to, source, sent }),
        Err(why) => {
            clean(&made);
            Err(Refusal::Failed(why))
        }
    }
}

/// One entry below what is carried, by its path relative to it.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Entry {
    path: PathBuf,
    dir: bool,
    bytes: u64,
    modified: Option<SystemTime>,
}

/// Every entry below `root` and `root` itself, sorted. Fails on what cannot
/// be read, on links and files of cloud storage (their content is not
/// here), on folders nested too deep and, given a guard, on an entry below
/// `root` that is protected.
fn inventory(root: &Path, guard: Option<&Guard>) -> Result<Vec<Entry>, Refusal> {
    fn walk(root: &Path, path: &Path, depth: usize, guard: Option<&Guard>, found: &mut Vec<Entry>) -> Result<(), Refusal> {
        let metadata = path.symlink_metadata().map_err(refusal)?;
        if is_elsewhere(path, &metadata) {
            return Err(Refusal::Link);
        }
        let relative = path.strip_prefix(root).unwrap_or(path).to_path_buf();
        if !metadata.is_dir() {
            found.push(Entry { path: relative, dir: false, bytes: metadata.len(), modified: metadata.modified().ok() });
            return Ok(());
        }
        if depth >= MAX_DEPTH {
            return Err(Refusal::Failed("nested too deep".to_string()));
        }
        found.push(Entry { path: relative, dir: true, bytes: 0, modified: None });
        for entry in fs::read_dir(path).map_err(refusal)? {
            let child = entry.map_err(refusal)?.path();
            if let Some(reason) = guard.and_then(|guard| locked(guard.check(&child))) {
                return Err(Refusal::Protected(reason));
            }
            walk(root, &child, depth + 1, guard, found)?;
        }
        Ok(())
    }
    let mut found = Vec::new();
    walk(root, root, 0, guard, &mut found)?;
    found.sort();
    Ok(found)
}

/// The copy of [`copy_into`] and [`transfer_into`]; returns where it is and
/// what was created for it. The original may hold no links or files of
/// cloud storage, and must not change while it is copied: every file is
/// compared by size and time before and after. The copy must hold the
/// same entries of the same sizes. For a move (`!copy`), nothing below the
/// original may be protected, however deep.
fn carry(from: &Path, dir: &Path, guard: &Guard, watch: &dyn Watch, copy: bool) -> Result<(PathBuf, Vec<PathBuf>, Print), Refusal> {
    let metadata = from.symlink_metadata().map_err(|_| Refusal::Missing)?;
    if is_elsewhere(from, &metadata) {
        return Err(Refusal::Link);
    }
    let name = from.file_name().ok_or(Refusal::Protected(Reason::InvalidPath))?.to_string_lossy().into_owned();
    if !dir.is_dir() {
        return Err(Refusal::NoDestination);
    }
    let (source, target) = (folded(from), folded(dir));
    // By the written path and by the real one, which a link on the way changes.
    let real = |path: &Path| fs::canonicalize(path).map(|path| folded(&path)).ok();
    let inside = |source: &[String], target: &[String]| target.starts_with(source);
    if metadata.is_dir() && (inside(&source, &target) || real(from).zip(real(dir)).is_some_and(|(source, target)| inside(&source, &target))) {
        return Err(Refusal::IntoItself);
    }
    if !copy && source.len() == target.len() + 1 && source.starts_with(&target) {
        return Err(Refusal::SamePlace);
    }
    permit_for(from, &dir.join(&name), guard, copy)?;
    let below = (!copy).then_some(guard);
    let before = inventory(from, below)?;
    let before_print = print(from).ok_or(Refusal::Missing)?;

    let is_dir = metadata.is_dir();
    let mut made = Vec::new();
    let mut to = dir.join(&name);
    let mut n = 2;
    loop {
        match copy_tree(from, &to, 0, &mut made, watch) {
            Ok(()) => break,
            // Only the very first step can meet a taken name: below it, everything is new.
            Err(Refusal::Exists) if made.is_empty() && n < 1000 => {
                to = dir.join(numbered(&name, is_dir, n));
                n += 1;
            }
            Err(refusal) => {
                clean(&made);
                return Err(refusal);
            }
        }
    }
    // The copy holds what the original held. Times are not compared: drives
    // formatted otherwise keep them less precisely.
    let copied = inventory(&to, None);
    let same = copied.as_ref().is_ok_and(|copied| copied.len() == before.len() && copied.iter().zip(&before).all(|(copy, original)| copy.path == original.path && copy.dir == original.dir && copy.bytes == original.bytes));
    if !same {
        clean(&made);
        return Err(Refusal::Unverified);
    }
    // And the original is still what was copied.
    if inventory(from, below).ok().as_ref() != Some(&before) || print(from).as_ref() != Some(&before_print) {
        clean(&made);
        return Err(Refusal::Changed);
    }
    Ok((to, made, before_print))
}

/// Copies one entry to `to`, which must not exist, noting in `made` what
/// it creates. Links are skipped. Going deeper than any folder that was
/// counted means the copy is landing inside what it copies: it stops.
fn copy_tree(from: &Path, to: &Path, depth: usize, made: &mut Vec<PathBuf>, watch: &dyn Watch) -> Result<(), Refusal> {
    if watch.stopped() {
        return Err(Refusal::Cancelled);
    }
    let metadata = from.symlink_metadata().map_err(|_| Refusal::Missing)?;
    if is_elsewhere(from, &metadata) {
        return Ok(());
    }
    // What is there already is never taken for something made here.
    if to.symlink_metadata().is_ok() {
        return Err(Refusal::Exists);
    }
    if metadata.is_dir() {
        if depth >= MAX_DEPTH {
            return Err(Refusal::IntoItself);
        }
        fs::create_dir(to).map_err(refusal)?;
        made.push(to.to_path_buf());
        for entry in fs::read_dir(from).map_err(refusal)? {
            let entry = entry.map_err(refusal)?;
            copy_tree(&entry.path(), &to.join(entry.file_name()), depth + 1, made, watch)?;
        }
        return Ok(());
    }
    let copied = copy_file(from, to, watch);
    // Nothing was there a moment ago: a file there now is the one begun here.
    // A folder is not, whatever the copy says.
    if to.symlink_metadata().is_ok_and(|now| !now.is_dir()) && !matches!(copied, Err(Refusal::Exists)) {
        made.push(to.to_path_buf());
    }
    copied?;
    if fs::metadata(to).map(|written| written.len()).ok() != Some(metadata.len()) {
        return Err(Refusal::Unverified);
    }
    Ok(())
}

fn refusal(error: io::Error) -> Refusal {
    match error.kind() {
        io::ErrorKind::AlreadyExists => Refusal::Exists,
        io::ErrorKind::NotFound => Refusal::Missing,
        io::ErrorKind::StorageFull => Refusal::NoSpace,
        _ => Refusal::Failed(error.to_string()),
    }
}

/// Removes what a copy created, latest first: files, then folders only if
/// they are empty. Nothing else is touched.
fn clean(made: &[PathBuf]) {
    for path in made.iter().rev() {
        match path.symlink_metadata() {
            Ok(metadata) if metadata.is_dir() => {
                let _ = fs::remove_dir(path);
            }
            Ok(_) => {
                let _ = fs::remove_file(path);
            }
            Err(_) => {}
        }
    }
}

/// Copies a file with its attributes and times, failing if `to` exists.
#[cfg(windows)]
fn copy_file(from: &Path, to: &Path, watch: &dyn Watch) -> Result<(), Refusal> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{COPY_FILE_FAIL_IF_EXISTS, COPYPROGRESSROUTINE_PROGRESS, CopyFileExW, LPPROGRESS_ROUTINE_CALLBACK_REASON, PROGRESS_CANCEL, PROGRESS_CONTINUE};
    use windows::core::HSTRING;

    struct Context<'a> {
        watch: &'a dyn Watch,
        done: i64,
    }
    unsafe extern "system" fn progress(
        _total: i64,
        transferred: i64,
        _stream_size: i64,
        _stream_transferred: i64,
        _stream: u32,
        _reason: LPPROGRESS_ROUTINE_CALLBACK_REASON,
        _source: HANDLE,
        _destination: HANDLE,
        data: *const core::ffi::c_void,
    ) -> COPYPROGRESSROUTINE_PROGRESS {
        // SAFETY: `data` is the context passed below, alive for the whole call.
        let context = unsafe { &mut *(data as *mut Context) };
        if transferred > context.done {
            context.watch.advance((transferred - context.done) as u64);
            context.done = transferred;
        }
        if context.watch.stopped() { PROGRESS_CANCEL } else { PROGRESS_CONTINUE }
    }

    const FILE_NOT_FOUND: u32 = 2;
    const PATH_NOT_FOUND: u32 = 3;
    const FILE_EXISTS: u32 = 80;
    const ALREADY_EXISTS: u32 = 183;
    const DISK_FULL: u32 = 112;
    const REQUEST_ABORTED: u32 = 1235;
    let mut context = Context { watch, done: 0 };
    // SAFETY: the strings and the context outlive the call; the callback
    // only reads and updates the context.
    let copied = unsafe {
        CopyFileExW(
            &HSTRING::from(from.as_os_str()),
            &HSTRING::from(to.as_os_str()),
            Some(progress),
            Some(&mut context as *mut Context as *const core::ffi::c_void),
            None,
            COPY_FILE_FAIL_IF_EXISTS,
        )
    };
    copied.map_err(|error| match error.code().0 as u32 & 0xffff {
        FILE_EXISTS | ALREADY_EXISTS => Refusal::Exists,
        FILE_NOT_FOUND | PATH_NOT_FOUND => Refusal::Missing,
        DISK_FULL => Refusal::NoSpace,
        REQUEST_ABORTED => Refusal::Cancelled,
        _ => Refusal::Failed(error.message()),
    })
}

/// On other platforms, which are used for development only: the content,
/// in pieces, into a file that is created new.
#[cfg(not(windows))]
fn copy_file(from: &Path, to: &Path, watch: &dyn Watch) -> Result<(), Refusal> {
    use std::io::{Read, Write};
    let mut source = fs::File::open(from).map_err(refusal)?;
    let mut target = fs::OpenOptions::new().write(true).create_new(true).open(to).map_err(refusal)?;
    let mut buffer = vec![0u8; 1 << 16];
    loop {
        if watch.stopped() {
            return Err(Refusal::Cancelled);
        }
        let read = source.read(&mut buffer).map_err(refusal)?;
        if read == 0 {
            break;
        }
        target.write_all(&buffer[..read]).map_err(refusal)?;
        watch.advance(read as u64);
    }
    target.sync_all().map_err(refusal)
}
