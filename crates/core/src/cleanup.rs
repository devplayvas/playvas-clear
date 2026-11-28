//! Cleanup rules: what can be removed, finding it, and removing it.
//!
//! Finding is read-only. Removing takes the exact files that were found and
//! re-checks each one immediately before it is removed: it must still be
//! the same file, still lie inside the rule's directory after resolving
//! links, and still pass the protected list.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use serde::Deserialize;

use crate::env::Env;
use crate::protect::{Guard, Reason};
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
    /// Only files not modified for this many days are covered.
    #[serde(default)]
    pub min_age_days: u32,
    /// Whether subdirectories are covered as well.
    #[serde(default = "yes")]
    pub recursive: bool,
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

fn collect(dir: &Path, recursive: bool, keep: &mut dyn FnMut(FileRef)) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            if recursive {
                collect(&entry.path(), recursive, keep);
            }
        } else if let Ok(meta) = entry.metadata() {
            keep(FileRef {
                path: entry.path(),
                size: meta.len(),
                modified: meta.modified().ok(),
            });
        }
    }
}

/// Finds what the rules cover. Nothing is changed.
///
/// Directories a rule is not allowed to touch are left out: safe rules are
/// limited to the cleanup area of the guard, and every single file has to
/// pass the protected list.
pub fn find(rules: &[Rule], env: &Env, guard: &Guard, now: SystemTime) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (index, rule) in rules.iter().enumerate() {
        let newest = now.checked_sub(Duration::from_secs(u64::from(rule.min_age_days) * 86_400));
        let mut locations = Vec::new();
        for root in rule.paths.iter().flat_map(|pattern| expand(pattern, env)) {
            if rule.method == Method::Delete && guard.check_cleanup_root(&root).is_err() {
                continue;
            }
            let mut files = Vec::new();
            collect(&root, rule.recursive, &mut |file| {
                let old_enough = match (rule.min_age_days, file.modified, newest) {
                    (0, _, _) => true,
                    (_, Some(modified), Some(newest)) => modified <= newest,
                    _ => false,
                };
                if old_enough && guard.check_in_root(&file.path, &root).is_ok() {
                    files.push(file);
                }
            });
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
}

impl RemoveProgress {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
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
    // Whether a directory, after resolving links, still lies inside the root.
    let mut contained: HashMap<PathBuf, bool> = HashMap::new();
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
        let inside = *contained
            .entry(parent.to_path_buf())
            .or_insert_with(|| fs::canonicalize(parent).is_ok_and(|real| real.starts_with(&root)));
        let allowed = match method {
            Method::Delete => guard.check_in_root(&file.path, &location.root),
            Method::Recycle => guard.check(&file.path),
        };
        if !inside || allowed.is_err() {
            outcome.refused += 1;
            continue;
        }
        let result = match method {
            Method::Delete => fs::remove_file(&file.path).map_err(|err| err.to_string()),
            Method::Recycle => {
                let report = recycle::send(std::slice::from_ref(&file.path));
                match report.failed.into_iter().next() {
                    Some((_, why)) => Err(why),
                    None if report.sent.is_empty() => Err("the item was not moved".to_string()),
                    None => Ok(()),
                }
            }
        };
        match result {
            Ok(()) => {
                if emptied.last().map(PathBuf::as_path) != Some(parent) {
                    emptied.push(parent.to_path_buf());
                }
                outcome.removed_files += 1;
                outcome.removed_bytes += file.size;
                progress.files.fetch_add(1, Ordering::Relaxed);
                progress.bytes.fetch_add(file.size, Ordering::Relaxed);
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
        while current != root && current.starts_with(root) && fs::remove_dir(current).is_ok() {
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
        Reason::UserProtected => "protected by the user",
        Reason::OutsideCleanupArea => "outside the cleanup area",
    }
}
