//! Cleanup rules: what can be removed, finding it, and removing it.
//!
//! Finding is read-only. Removing takes the exact files that were found and
//! re-checks each one immediately before it is removed: it must still be
//! the same file, still lie inside the rule's directory after resolving
//! links, and still pass the protected list.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use serde::Deserialize;

use crate::env::Env;
use crate::history::{ItemResult, Ledger};
use crate::kind::Kind;
use crate::protect::{Guard, Reason, resolve};
use crate::recycle;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Regenerated automatically.
    Safe,
    /// May be user data; the user has to choose it deliberately.
    Review,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    /// Removed permanently.
    Delete,
    /// Moved to the Recycle Bin.
    Recycle,
}

/// A text in the supported display languages.
#[derive(Clone, Debug, Deserialize)]
pub struct Text {
    pub ko: String,
    pub en: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub level: Level,
    pub method: Method,
    pub paths: Vec<String>,
    #[serde(default)]
    pub running: Vec<String>,
    /// Only files created and last modified at least this many days ago
    /// are covered.
    #[serde(default)]
    pub min_age_days: u32,
    /// Judge every direct child of the directory as a unit: a folder is
    /// covered only if everything inside it is old enough.
    #[serde(default)]
    pub whole_entries: bool,
    /// Whether subdirectories are covered as well.
    #[serde(default = "yes")]
    pub recursive: bool,
    /// Leave documents alone: they may hold personal information.
    #[serde(default)]
    pub skip_documents: bool,
    pub name: Text,
    pub contents: Text,
    pub after: Text,
    pub keeps: Text,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
struct RuleFile {
    rule: Vec<Rule>,
}

/// Parses a rule file.
pub fn parse_rules(text: &str) -> Result<Vec<Rule>, String> {
    let file: RuleFile = toml::from_str(text).map_err(|err| err.to_string())?;
    for rule in &file.rule {
        if rule.paths.is_empty() {
            return Err(format!("rule {} has no paths", rule.id));
        }
        if rule.level == Level::Review && rule.method == Method::Delete {
            return Err(format!("rule {} would delete reviewable data permanently", rule.id));
        }
    }
    Ok(file.rule)
}

/// The rules shipped with the application.
pub fn builtin_rules() -> Vec<Rule> {
    parse_rules(include_str!("../rules.toml")).expect("built-in rules are valid")
}

/// One file found by a rule, with the state it had when it was found.
#[derive(Clone, Debug)]
pub struct FileRef {
    pub path: PathBuf,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// The files a rule covers in one directory.
#[derive(Clone, Debug)]
pub struct Location {
    pub root: PathBuf,
    pub files: Vec<FileRef>,
    pub bytes: u64,
}

/// What one rule found.
#[derive(Clone, Debug)]
pub struct Finding {
    /// Index of the rule in the rule list.
    pub rule: usize,
    pub locations: Vec<Location>,
}

impl Finding {
    pub fn bytes(&self) -> u64 {
        self.locations.iter().map(|location| location.bytes).sum()
    }

    pub fn files(&self) -> usize {
        self.locations.iter().map(|location| location.files.len()).sum()
    }
}

/// Directories matching a rule path: `%NAME%` is expanded and a `*` segment
/// stands for any one directory name. Links are not followed.
fn expand(pattern: &str, env: &Env) -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    for (index, segment) in pattern.split('/').enumerate() {
        if index == 0 {
            // The first segment names the base directory, e.g. %LOCALAPPDATA%.
            match env.expand(segment) {
                Some(base) if !base.is_empty() => candidates.push(PathBuf::from(base)),
                _ => return Vec::new(),
            }
            continue;
        }
        let mut next = Vec::new();
        for base in candidates {
            if segment == "*" {
                let Ok(entries) = fs::read_dir(&base) else { continue };
                for entry in entries.flatten() {
                    if entry.file_type().is_ok_and(|kind| kind.is_dir() && !kind.is_symlink()) {
                        next.push(entry.path());
                    }
                }
            } else if segment.contains('%') || segment.is_empty() || segment == ".." || segment == "." {
                return Vec::new();
            } else {
                next.push(base.join(segment));
            }
        }
        candidates = next;
    }
    candidates.sort();
    candidates
        .into_iter()
        .filter(|path| fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir() && !meta.file_type().is_symlink()))
        .collect()
}

/// The directories the rules cover that exist right now, each with the
/// index of its rule. Only locations a rule is allowed to touch are listed.
pub fn roots(rules: &[Rule], env: &Env, guard: &Guard) -> Vec<(PathBuf, usize)> {
    let mut found = Vec::new();
    for (index, rule) in rules.iter().enumerate() {
        for root in rule.paths.iter().flat_map(|pattern| expand(pattern, env)) {
            let allowed = match rule.method {
                Method::Delete => guard.check_cleanup_root(&root).is_ok() && fs::canonicalize(&root).is_ok_and(|real| guard.check_cleanup_root(&real).is_ok()),
                Method::Recycle => true,
            };
            if allowed {
                found.push((root, index));
            }
        }
    }
    found
}

/// A file together with what deciding about it needs.
struct Candidate {
    file: FileRef,
    /// The later of creation and modification time. A file that was copied
    /// or unpacked keeps an old modification time but is newly created, so
    /// both have to be old. `None` when either cannot be read.
    last_touched: Option<SystemTime>,
    /// Hidden or system file (Windows).
    hidden: bool,
}

#[cfg(windows)]
fn is_hidden(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
    meta.file_attributes() & HIDDEN_OR_SYSTEM != 0
}

#[cfg(not(windows))]
fn is_hidden(_meta: &fs::Metadata) -> bool {
    false
}

/// Gathers the files below `dir`. False if a folder cannot be read or lies
/// deeper than can be looked into, so that what was gathered is not the whole.
fn collect(dir: &Path, recursive: bool, depth: usize, out: &mut Vec<Candidate>) -> bool {
    let Ok(entries) = fs::read_dir(dir) else { return false };
    let mut whole = true;
    for entry in entries {
        let Ok(entry) = entry else {
            whole = false;
            continue;
        };
        let Ok(kind) = entry.file_type() else {
            whole = false;
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            if recursive {
                if depth >= crate::scan::MAX_DEPTH {
                    whole = false;
                } else {
                    whole &= collect(&entry.path(), recursive, depth + 1, out);
                }
            }
        } else if let Ok(meta) = entry.metadata() {
            let modified = meta.modified().ok();
            out.push(Candidate {
                last_touched: modified.zip(meta.created().ok()).map(|(modified, created)| modified.max(created)),
                hidden: is_hidden(&meta),
                file: FileRef {
                    path: entry.path(),
                    size: meta.len(),
                    modified,
                },
            });
        } else {
            whole = false;
        }
    }
    whole
}

/// Finds what the rules cover. Nothing is changed.
///
/// Directories a rule is not allowed to touch are left out: rules that
/// delete are limited to the cleanup area of the guard, judged both as
/// written and as the file system resolves it, and every single file has
/// to pass the protected list.
pub fn find(rules: &[Rule], env: &Env, guard: &Guard, now: SystemTime) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (index, rule) in rules.iter().enumerate() {
        let newest = now.checked_sub(Duration::from_secs(u64::from(rule.min_age_days) * 86_400));
        let old_enough = |candidate: &Candidate| match (rule.min_age_days, candidate.last_touched, newest) {
            (0, _, _) => true,
            (_, Some(touched), Some(newest)) => touched <= newest,
            _ => false,
        };
        let mut locations = Vec::new();
        for root in rule.paths.iter().flat_map(|pattern| expand(pattern, env)) {
            if rule.method == Method::Delete {
                let real = fs::canonicalize(&root);
                if guard.check_cleanup_root(&root).is_err() || !real.is_ok_and(|real| guard.check_cleanup_root(&real).is_ok()) {
                    continue;
                }
            }
            let mut candidates = Vec::new();
            if rule.whole_entries {
                // One unit per direct child: a folder with anything recent
                // in it is left alone as a whole.
                let Ok(entries) = fs::read_dir(&root) else { continue };
                for entry in entries.flatten() {
                    let Ok(kind) = entry.file_type() else { continue };
                    if kind.is_symlink() {
                        continue;
                    }
                    let mut unit = Vec::new();
                    // A folder that cannot be seen through, being unreadable
                    // or too deep, may hold something recent: it is left alone.
                    let mut whole = true;
                    if kind.is_dir() {
                        whole = collect(&entry.path(), true, 1, &mut unit);
                    } else if let Some(parent) = entry.path().parent() {
                        let name = entry.file_name();
                        collect(parent, false, 0, &mut unit);
                        unit.retain(|candidate| candidate.file.path.file_name() == Some(name.as_os_str()));
                    }
                    if whole && unit.iter().all(&old_enough) {
                        candidates.extend(unit);
                    }
                }
            } else {
                collect(&root, rule.recursive, 0, &mut candidates);
                candidates.retain(&old_enough);
            }
            let files: Vec<FileRef> = candidates
                .into_iter()
                // Hidden and system files in a user folder are not clutter.
                .filter(|candidate| !(rule.level == Level::Review && candidate.hidden))
                .filter(|candidate| !(rule.skip_documents && candidate.file.path.file_name().is_some_and(Kind::looks_like_document)))
                .filter(|candidate| guard.check_in_root(&candidate.file.path, &root).is_ok())
                .map(|candidate| candidate.file)
                .collect();
            if !files.is_empty() {
                let bytes = files.iter().map(|file| file.size).sum();
                locations.push(Location { root, files, bytes });
            }
        }
        if !locations.is_empty() {
            findings.push(Finding { rule: index, locations });
        }
    }
    findings
}

/// Counters of a removal, observable from another thread.
#[derive(Debug, Default)]
pub struct RemoveProgress {
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    cancel: AtomicBool,
    ledger: Mutex<Option<Ledger>>,
    /// What was removed, so that scan results can be brought up to date.
    gone: Mutex<Vec<PathBuf>>,
}

impl RemoveProgress {
    /// From here on every file that is removed is written down.
    pub fn attach(&self, ledger: Ledger) {
        *self.ledger() = Some(ledger);
    }

    pub fn detach(&self) -> Option<Ledger> {
        self.ledger().take()
    }

    /// The files removed from here on belong to `item`.
    pub fn begin(&self, item: &ItemResult) {
        if let Some(ledger) = self.ledger().as_mut() {
            ledger.item(item);
        }
    }

    /// Counts and writes down something removed for good by other means,
    /// such as an item emptied from the Recycle Bin.
    pub fn removed_for_good(&self, path: &Path, bytes: u64) {
        self.removed(path, bytes, None);
    }

    fn removed(&self, path: &Path, bytes: u64, sent: Option<recycle::Sent>) {
        if let Some(ledger) = self.ledger().as_mut() {
            ledger.removed(path, bytes, sent);
        }
        self.gone.lock().unwrap_or_else(PoisonError::into_inner).push(path.to_path_buf());
        self.files.fetch_add(1, Ordering::Relaxed);
        self.bytes.fetch_add(bytes, Ordering::Relaxed);
    }

    fn ledger(&self) -> MutexGuard<'_, Option<Ledger>> {
        self.ledger.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The paths removed so far, handed over once.
    pub fn take_gone(&self) -> Vec<PathBuf> {
        std::mem::take(&mut *self.gone.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// Result of removing the files of one location.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub removed_files: u64,
    pub removed_bytes: u64,
    /// Files that were gone already.
    pub missing: u64,
    /// Files that changed after they were found and were left alone.
    pub changed: u64,
    /// Files the protected list or the containment check refused.
    pub refused: u64,
    /// Files that could not be removed, typically because they are in use.
    pub failed: u64,
    pub cancelled: bool,
    /// The first few failures, for display.
    pub messages: Vec<String>,
}

/// Removes the files of `location` that are still as they were found.
///
/// The directory itself is kept. With `Method::Delete`, subdirectories that
/// end up empty are removed as well.
pub fn remove(location: &Location, method: Method, guard: &Guard, progress: &RemoveProgress) -> Outcome {
    remove_with(location, method, guard, progress, false)
}

/// Moves files the user picked from a list to the Recycle Bin. The same
/// checks apply as for a rule, except that files in cloud-synchronized
/// folders are let through.
pub(crate) fn recycle_picked(location: &Location, guard: &Guard, progress: &RemoveProgress) -> Outcome {
    remove_with(location, Method::Recycle, guard, progress, true)
}

fn remove_with(location: &Location, method: Method, guard: &Guard, progress: &RemoveProgress, picked: bool) -> Outcome {
    let mut outcome = Outcome::default();
    let note = |outcome: &mut Outcome, path: &Path, why: &str| {
        if outcome.messages.len() < 5 {
            outcome.messages.push(format!("{}: {why}", path.display()));
        }
    };
    let Ok(root) = fs::canonicalize(&location.root) else {
        outcome.failed = location.files.len() as u64;
        note(&mut outcome, &location.root, "the directory is not available");
        return outcome;
    };
    if method == Method::Delete && guard.check_cleanup_root(&root).is_err() {
        outcome.refused = location.files.len() as u64;
        return outcome;
    }
    // Directories that lost a file; only these are candidates for pruning.
    let mut emptied: Vec<PathBuf> = Vec::new();

    for file in &location.files {
        if progress.cancel.load(Ordering::Relaxed) {
            outcome.cancelled = true;
            break;
        }
        let meta = match fs::symlink_metadata(&file.path) {
            Ok(meta) => meta,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                outcome.missing += 1;
                continue;
            }
            Err(err) => {
                outcome.failed += 1;
                note(&mut outcome, &file.path, &err.to_string());
                continue;
            }
        };
        if meta.file_type().is_symlink() || meta.is_dir() || meta.len() != file.size || meta.modified().ok() != file.modified {
            outcome.changed += 1;
            continue;
        }
        let Some(parent) = file.path.parent() else {
            outcome.refused += 1;
            continue;
        };
        // Judge the file where it really is, with links and short names
        // resolved, as well as the way its path was written.
        let Some(real) = resolve(&file.path) else {
            outcome.refused += 1;
            continue;
        };
        let allowed = match method {
            Method::Delete => guard.check_in_root(&file.path, &location.root).and_then(|()| guard.check_in_root(&real, &root)),
            Method::Recycle if picked => guard.check_picked(&file.path).and_then(|()| guard.check_picked(&real)),
            Method::Recycle => guard.check(&file.path).and_then(|()| guard.check(&real)),
        };
        if !real.starts_with(&root) || allowed.is_err() {
            outcome.refused += 1;
            continue;
        }
        let result = match method {
            Method::Delete => fs::remove_file(&file.path).map(|()| None).map_err(|err| err.to_string()),
            // Kept with where and when it went, to find this very file again.
            Method::Recycle => recycle::send_one(&file.path).map(Some),
        };
        match result {
            Ok(sent) => {
                if emptied.last().map(PathBuf::as_path) != Some(parent) {
                    emptied.push(parent.to_path_buf());
                }
                outcome.removed_files += 1;
                outcome.removed_bytes += file.size;
                progress.removed(&file.path, file.size, sent);
            }
            Err(why) => {
                outcome.failed += 1;
                note(&mut outcome, &file.path, &why);
            }
        }
    }
    if method == Method::Delete {
        prune_emptied(&emptied, &location.root);
    }
    outcome
}

/// Removes directories that became empty because their files were removed,
/// walking upwards but never reaching `root`. `remove_dir` refuses anything
/// that still has contents, so only empty directories can be lost here.
/// Directories that were empty before are not touched.
fn prune_emptied(directories: &[PathBuf], root: &Path) {
    for directory in directories {
        let mut current = directory.as_path();
        // `remove_dir` would also remove a junction whose target still has
        // contents, so only real directories are considered.
        let real_directory = |path: &Path| fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir() && !meta.file_type().is_symlink());
        while current != root && current.starts_with(root) && real_directory(current) && fs::remove_dir(current).is_ok() {
            match current.parent() {
                Some(parent) => current = parent,
                None => break,
            }
        }
    }
}

/// Explains a refusal by the protected list in a few words.
pub fn reason_text(reason: Reason) -> &'static str {
    match reason {
        Reason::InvalidPath => "invalid path",
        Reason::DriveRoot => "drive root",
        Reason::Network => "network location",
        Reason::System => "part of Windows",
        Reason::Programs => "program files",
        Reason::UserFolder => "personal folder",
        Reason::CloudSync => "cloud-synchronized folder",
        Reason::Credentials => "sign-in data or keys",
        Reason::DataStore => "virtual disk or mail archive",
        Reason::AppData => "data of a program",
        Reason::UserProtected => "protected by the user",
        Reason::OutsideCleanupArea => "outside the cleanup area",
    }
}
