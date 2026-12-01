//! The history of removals.
//!
//! While a removal runs, every file it takes is written down at once in a
//! ledger of its own. When it ends, its result is appended to the history
//! and the ledger is dropped. A ledger that is still there when the
//! application starts belongs to a removal that was cut off, or to one whose
//! result could not be written: [`recover`] turns it into an entry.
//!
//! Not being able to write never stops a removal. The space needed for it
//! may be just what the user is about to free.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::cleanup::Outcome;
use crate::scan::display_path;

/// Most removed files an entry names.
const PATHS_KEPT: usize = 200;
/// Most entries that are shown.
const SHOWN: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemResult {
    /// Id of the cleanup rule, or `large` / `dupes` for files picked from a list.
    pub rule: String,
    pub name_ko: String,
    pub name_en: String,
    pub method: String,
    pub removed_files: u64,
    pub removed_bytes: u64,
    pub missing: u64,
    pub changed: u64,
    pub refused: u64,
    pub failed: u64,
    /// The rule was skipped because one of its programs was running.
    pub skipped_running: bool,
    pub messages: Vec<String>,
    /// The first files that were removed; kept for files picked from a list.
    #[serde(default)]
    pub paths: Vec<String>,
}

impl ItemResult {
    pub fn new(rule: &str, name_ko: &str, name_en: &str, method: &str) -> ItemResult {
        ItemResult {
            rule: rule.to_string(),
            name_ko: name_ko.to_string(),
            name_en: name_en.to_string(),
            method: method.to_string(),
            removed_files: 0,
            removed_bytes: 0,
            missing: 0,
            changed: 0,
            refused: 0,
            failed: 0,
            skipped_running: false,
            messages: Vec::new(),
            paths: Vec::new(),
        }
    }

    pub fn add(&mut self, outcome: Outcome) {
        self.removed_files += outcome.removed_files;
        self.removed_bytes += outcome.removed_bytes;
        self.missing += outcome.missing;
        self.changed += outcome.changed;
        self.refused += outcome.refused;
        self.failed += outcome.failed;
        self.messages.extend(outcome.messages.into_iter().take(5usize.saturating_sub(self.messages.len())));
    }

    pub fn refuse(&mut self, files: u64) {
        self.refused += files;
    }

    pub fn name_removed(&mut self, path: &Path) {
        self.name(display_path(path));
    }

    fn name(&mut self, path: String) {
        if self.paths.len() < PATHS_KEPT {
            self.paths.push(path);
        }
    }

    /// Files picked from a list are named in the history; what a rule covers is not.
    fn names_files(&self) -> bool {
        matches!(self.rule.as_str(), "large" | "dupes")
    }
}

fn cleanup_source() -> String {
    "cleanup".to_string()
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunResult {
    /// Tells removals apart; empty in entries of earlier versions.
    #[serde(default)]
    pub id: String,
    /// Which screen the removal was started from: `cleanup`, `large` or `dupes`.
    #[serde(default = "cleanup_source")]
    pub source: String,
    pub finished_at: u64,
    pub cancelled: bool,
    /// The application ended before the removal did.
    #[serde(default)]
    pub interrupted: bool,
    /// Whether the result is in the history.
    #[serde(default = "yes")]
    pub recorded: bool,
    pub removed_files: u64,
    pub removed_bytes: u64,
    pub items: Vec<ItemResult>,
}

impl RunResult {
    pub fn new(id: &str, source: &str, finished_at: u64, cancelled: bool, items: Vec<ItemResult>) -> RunResult {
        RunResult {
            id: id.to_string(),
            source: source.to_string(),
            finished_at,
            cancelled,
            interrupted: false,
            recorded: true,
            removed_files: items.iter().map(|item| item.removed_files).sum(),
            removed_bytes: items.iter().map(|item| item.removed_bytes).sum(),
            items,
        }
    }
}

/// What can be read of the history, newest first.
#[derive(Debug, Default, Serialize)]
pub struct Entries {
    pub entries: Vec<RunResult>,
    /// Entries that are there but cannot be read.
    pub damaged: usize,
}

fn history_path(dir: &Path) -> PathBuf {
    dir.join("history.jsonl")
}

/// Reads the history. One that was never written is empty; one that cannot
/// be read is an error.
pub fn read(dir: &Path) -> io::Result<Entries> {
    let mut found = read_all(dir)?;
    found.entries.reverse();
    found.entries.truncate(SHOWN);
    Ok(found)
}

fn read_all(dir: &Path) -> io::Result<Entries> {
    let bytes = match fs::read(history_path(dir)) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Entries::default()),
        Err(err) => return Err(err),
    };
    let mut found = Entries::default();
    // Line by line as bytes: one damaged entry does not take the others along.
    for line in bytes.split(|&byte| byte == b'\n').filter(|line| !line.trim_ascii().is_empty()) {
        match serde_json::from_slice(line) {
            Ok(entry) => found.entries.push(entry),
            Err(_) => found.damaged += 1,
        }
    }
    Ok(found)
}

/// Appends an entry, or leaves the history as it was. A line that was cut
/// off before stays a line of its own.
fn append(dir: &Path, result: &RunResult) -> io::Result<()> {
    let path = history_path(dir);
    // Appending, so that nothing another process adds is ever overwritten.
    let mut file = OpenOptions::new().create(true).read(true).append(true).open(&path)?;
    let length = file.seek(SeekFrom::End(0))?;
    let mut text = Vec::new();
    if length > 0 {
        file.seek(SeekFrom::End(-1))?;
        let mut last = [0];
        file.read_exact(&mut last)?;
        if last != *b"\n" {
            text.push(b'\n');
        }
    }
    serde_json::to_writer(&mut text, result)?;
    text.push(b'\n');
    let mut written = 0;
    let outcome = loop {
        if written == text.len() {
            break file.sync_data();
        }
        match file.write(&text[written..]) {
            Ok(0) => break Err(ErrorKind::WriteZero.into()),
            Ok(count) => written += count,
            Err(err) if err.kind() == ErrorKind::Interrupted => {}
            Err(err) => break Err(err),
        }
    };
    if outcome.is_err() && written > 0 {
        // Appending does not include the right to shorten the file. Only
        // what was written here is taken back.
        if let Ok(file) = OpenOptions::new().write(true).open(&path)
            && file.metadata().is_ok_and(|meta| meta.len() == length + written as u64)
        {
            let _ = file.set_len(length);
        }
    }
    outcome
}

/// A line of a ledger. A file names the rule it was removed for itself, so
/// that it is never counted for another if a line before it is lost.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Line {
    Start { source: String },
    Item(ItemResult),
    File { rule: String, method: String, bytes: u64, path: Option<String> },
    /// How the removal ended, if only the history could not be written.
    End(Box<RunResult>),
}

/// Writes down what one removal takes while it runs.
#[derive(Debug)]
pub struct Ledger {
    path: PathBuf,
    file: File,
    /// Not written yet, for instance because the disk was full. It is
    /// written, from exactly where it stopped, with the next line.
    waiting: Vec<u8>,
    rule: String,
    method: String,
    names: bool,
    synced: Instant,
}

/// What is written is made safe against a power failure this often.
const SYNC_EVERY: Duration = Duration::from_secs(1);

impl Ledger {
    /// `id` must be different for every removal and fit into a file name.
    pub fn begin(dir: &Path, id: &str, source: &str) -> io::Result<Ledger> {
        let path = dir.join(format!("{PREFIX}{id}{SUFFIX}"));
        let file = OpenOptions::new().create_new(true).append(true).open(&path)?;
        let mut ledger = Ledger { path, file, waiting: Vec::new(), rule: String::new(), method: String::new(), names: false, synced: Instant::now() };
        ledger.write(&Line::Start { source: source.to_string() });
        Ok(ledger)
    }

    fn write(&mut self, line: &Line) {
        if serde_json::to_writer(&mut self.waiting, line).is_ok() {
            self.waiting.push(b'\n');
        }
        while !self.waiting.is_empty() {
            match self.file.write(&self.waiting) {
                Ok(0) => break,
                Ok(written) => drop(self.waiting.drain(..written)),
                Err(err) if err.kind() == ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        if self.synced.elapsed() >= SYNC_EVERY {
            let _ = self.file.sync_data();
            self.synced = Instant::now();
        }
    }

    pub(crate) fn item(&mut self, item: &ItemResult) {
        self.rule = item.rule.clone();
        self.method = item.method.clone();
        self.names = item.names_files();
        self.write(&Line::Item(item.clone()));
    }

    pub(crate) fn removed(&mut self, path: &Path, bytes: u64) {
        let path = self.names.then(|| display_path(path));
        self.write(&Line::File { rule: self.rule.clone(), method: self.method.clone(), bytes, path });
    }
}

const PREFIX: &str = "removal-";
const SUFFIX: &str = ".jsonl";

/// A result that could not be written to the history yet.
#[derive(Debug)]
pub struct Unwritten {
    ledger: Option<Ledger>,
    result: RunResult,
}

/// Adds the result of a removal to the history. Whether that worked is set
/// in the result. If not, it is left in the ledger for [`recover`] and also
/// returned for [`retry`]: the disk may have no space for the ledger either.
pub fn finish(dir: &Path, ledger: Option<Ledger>, result: &mut RunResult) -> Option<Unwritten> {
    result.recorded = true;
    let mut unwritten = Unwritten { ledger, result: result.clone() };
    if unwritten.settle(dir) {
        return None;
    }
    result.recorded = false;
    if let Some(ledger) = &mut unwritten.ledger {
        ledger.write(&Line::End(Box::new(unwritten.result.clone())));
        let _ = ledger.file.sync_data();
    }
    Some(unwritten)
}

/// Tries again to write results that could not be written before.
pub fn retry(dir: &Path, unwritten: &mut Vec<Unwritten>) {
    unwritten.retain_mut(|one| !one.settle(dir));
}

impl Unwritten {
    fn settle(&mut self, dir: &Path) -> bool {
        if append(dir, &self.result).is_err() {
            return false;
        }
        if let Some(Ledger { path, file, .. }) = self.ledger.take() {
            drop(file);
            let _ = fs::remove_file(path);
        }
        true
    }
}

/// What a ledger tells, and whether a part of it cannot be read. The last
/// line of one that was cut off is not such a part.
fn replay(id: &str, bytes: &[u8], finished_at: u64) -> (RunResult, bool) {
    let mut damaged = false;
    let mut source = None;
    let mut items: Vec<ItemResult> = Vec::new();
    let mut lines = bytes.split(|&byte| byte == b'\n').peekable();
    while let Some(text) = lines.next() {
        if text.is_empty() {
            continue;
        }
        match serde_json::from_slice(text) {
            Ok(Line::Start { source: from }) => source = Some(from),
            Ok(Line::Item(item)) => {
                if !items.iter().any(|known| known.rule == item.rule) {
                    items.push(item);
                }
            }
            Ok(Line::File { rule, method, bytes, path }) => {
                let at = items.iter().position(|item| item.rule == rule).unwrap_or_else(|| {
                    items.push(ItemResult::new(&rule, &rule, &rule, &method));
                    items.len() - 1
                });
                items[at].removed_files += 1;
                items[at].removed_bytes += bytes;
                if let Some(path) = path {
                    items[at].name(path);
                }
            }
            Ok(Line::End(result)) => return (*result, damaged),
            Err(_) => damaged |= lines.peek().is_some(),
        }
    }
    items.retain(|item| item.removed_files > 0);
    let source = source.unwrap_or_else(|| items.first().filter(|item| item.names_files()).map_or_else(cleanup_source, |item| item.rule.clone()));
    let mut result = RunResult::new(id, &source, finished_at, false, items);
    result.interrupted = true;
    (result, damaged)
}

/// Adds removals to the history that were cut off. Only to be called while
/// no removal runs. Returns how many were added.
pub fn recover(dir: &Path) -> usize {
    let Ok(listed) = fs::read_dir(dir) else { return 0 };
    let mut ledgers: Vec<PathBuf> = listed
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter(|entry| entry.file_name().to_str().is_some_and(|name| name.starts_with(PREFIX) && name.ends_with(SUFFIX)))
        .map(|entry| entry.path())
        .collect();
    ledgers.sort();
    let mut added = 0;
    for path in ledgers {
        let Ok(bytes) = fs::read(&path) else { continue };
        let modified = fs::metadata(&path).and_then(|meta| meta.modified()).ok();
        let finished_at = modified.and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |since| since.as_millis() as u64);
        let Some(id) = path.file_name().and_then(|name| name.to_str()).and_then(|name| name.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)) else { continue };
        let (result, damaged) = replay(id, &bytes, finished_at);
        if result.removed_files > 0 || !result.interrupted {
            // The result may have been written and only the ledger be left.
            // If that cannot be told, the ledger waits for the next start.
            let Ok(known) = read_all(dir) else { continue };
            if !known.entries.iter().any(|entry| entry.id == result.id) {
                if append(dir, &result).is_err() {
                    continue;
                }
                added += 1;
            }
        }
        if damaged {
            let _ = fs::rename(&path, path.with_extension("damaged"));
        } else {
            let _ = fs::remove_file(&path);
        }
    }
    added
}
