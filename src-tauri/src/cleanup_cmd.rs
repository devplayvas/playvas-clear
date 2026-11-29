//! Cache cleanup commands.
//!
//! The user interface never names a path to remove. It selects rules and
//! locations by id and index from the last scan the core performed, and the
//! core removes exactly the files it recorded during that scan.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use playvas_clear_core::cleanup::{self, Finding, Level, Method, Outcome, RemoveProgress, Rule};
use playvas_clear_core::env::Env;
use playvas_clear_core::process;
use playvas_clear_core::protect::Guard;
use playvas_clear_core::scan::display_path;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Default)]
pub struct CleanupState {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    /// Incremented by every scan and every run; a selection is only valid
    /// for the scan it was made from.
    scan: u64,
    rules: Vec<Rule>,
    findings: Vec<Finding>,
    running: Option<Arc<RemoveProgress>>,
}

impl CleanupState {
    /// Reserves the removal slot: only one removal runs at a time, whichever
    /// screen started it.
    pub(crate) fn claim(&self) -> Result<Arc<RemoveProgress>, String> {
        let mut inner = self.inner.lock().map_err(|e| e.to_string())?;
        if inner.running.is_some() {
            return Err("a removal is already running".to_string());
        }
        let progress = Arc::new(RemoveProgress::default());
        inner.running = Some(progress.clone());
        Ok(progress)
    }
}

/// The environment the protected list and the rules are evaluated in.
pub(crate) fn environment() -> Env {
    #[cfg(feature = "lab")]
    if let Some(env) = crate::lab::sandbox_environment() {
        return env;
    }
    Env::from_process()
}

/// The cleanup rules. With a made-up profile there is one more, of the
/// reviewable kind, so that a self-test can exercise the Recycle Bin.
fn rules() -> Vec<cleanup::Rule> {
    let rules = cleanup::builtin_rules();
    #[cfg(feature = "lab")]
    if crate::lab::sandbox_environment().is_some() {
        return rules.into_iter().chain(cleanup::parse_rules(include_str!("../../crates/core/rules_sample.toml")).expect("the sample rule is valid")).collect();
    }
    rules
}

/// The protected list for this computer. Besides what the environment
/// names, it knows the synchronization folders registered with Windows.
pub(crate) fn guard() -> Result<Guard, String> {
    let mut guard = Guard::new(&environment(), &[])?;
    #[cfg(feature = "lab")]
    if crate::lab::sandbox_environment().is_some() {
        return Ok(guard); // a made-up profile has nothing to do with this computer
    }
    guard.add_synced(&playvas_clear_core::sync_roots::registered());
    Ok(guard)
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

#[derive(Serialize)]
pub struct TextDto {
    ko: String,
    en: String,
}

impl From<&cleanup::Text> for TextDto {
    fn from(text: &cleanup::Text) -> Self {
        TextDto {
            ko: text.ko.clone(),
            en: text.en.clone(),
        }
    }
}

#[derive(Serialize)]
pub struct LocationDto {
    index: usize,
    path: String,
    bytes: u64,
    files: usize,
}

#[derive(Serialize)]
pub struct CleanItemDto {
    id: String,
    level: &'static str,
    method: &'static str,
    name: TextDto,
    contents: TextDto,
    after: TextDto,
    keeps: TextDto,
    bytes: u64,
    files: usize,
    /// Programs of this rule that are running right now.
    running: Vec<String>,
    locations: Vec<LocationDto>,
}

#[derive(Serialize)]
pub struct CleanScanDto {
    scan: u64,
    items: Vec<CleanItemDto>,
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::Safe => "safe",
        Level::Review => "review",
    }
}

fn method_name(method: Method) -> &'static str {
    match method {
        Method::Delete => "delete",
        Method::Recycle => "recycle",
    }
}

/// Looks for what the cleanup rules cover. Read-only.
#[tauri::command(async)]
pub fn cleanup_scan(state: State<'_, CleanupState>) -> Result<CleanScanDto, String> {
    let env = environment();
    let guard = guard()?;
    let rules = rules();
    let findings = cleanup::find(&rules, &env, &guard, SystemTime::now());
    let running = process::running_names();

    let items = findings
        .iter()
        .map(|finding| {
            let rule = &rules[finding.rule];
            CleanItemDto {
                id: rule.id.clone(),
                level: level_name(rule.level),
                method: method_name(rule.method),
                name: (&rule.name).into(),
                contents: (&rule.contents).into(),
                after: (&rule.after).into(),
                keeps: (&rule.keeps).into(),
                bytes: finding.bytes(),
                files: finding.files(),
                // When the process list cannot be read, every program a rule
                // depends on is treated as running.
                running: rule.running.iter().filter(|name| running.as_ref().is_none_or(|list| list.contains(name))).cloned().collect(),
                locations: finding
                    .locations
                    .iter()
                    .enumerate()
                    .map(|(index, location)| LocationDto {
                        index,
                        path: display_path(&location.root),
                        bytes: location.bytes,
                        files: location.files.len(),
                    })
                    .collect(),
            }
        })
        .collect();

    let mut inner = state.inner.lock().map_err(|e| e.to_string())?;
    if inner.running.is_some() {
        return Err("a cleanup is running".to_string());
    }
    inner.scan += 1;
    inner.rules = rules;
    inner.findings = findings;
    Ok(CleanScanDto { scan: inner.scan, items })
}

#[derive(Serialize)]
pub struct FileDto {
    path: String,
    size: u64,
}

#[derive(Serialize)]
pub struct FilesDto {
    total: usize,
    files: Vec<FileDto>,
}

/// One page of the files a rule found in one location, largest first.
#[tauri::command]
pub fn cleanup_files(state: State<'_, CleanupState>, rule: String, location: usize, offset: usize, limit: usize) -> Result<FilesDto, String> {
    let inner = state.inner.lock().map_err(|e| e.to_string())?;
    let finding = inner.findings.iter().find(|finding| inner.rules[finding.rule].id == rule).ok_or("unknown rule")?;
    let location = finding.locations.get(location).ok_or("unknown location")?;
    let mut files: Vec<&cleanup::FileRef> = location.files.iter().collect();
    files.sort_unstable_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    Ok(FilesDto {
        total: files.len(),
        files: files
            .into_iter()
            .skip(offset)
            .take(limit.min(500))
            .map(|file| FileDto {
                path: display_path(&file.path),
                size: file.size,
            })
            .collect(),
    })
}

#[derive(Deserialize)]
pub struct Selection {
    rule: String,
    locations: Vec<usize>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ItemResult {
    /// Id of the cleanup rule, or `large` / `dupes` for files picked from a list.
    rule: String,
    name_ko: String,
    name_en: String,
    method: String,
    removed_files: u64,
    removed_bytes: u64,
    missing: u64,
    changed: u64,
    refused: u64,
    failed: u64,
    /// The rule was skipped because one of its programs was running.
    skipped_running: bool,
    messages: Vec<String>,
    /// The first files that were removed; kept for files picked from a list.
    #[serde(default)]
    paths: Vec<String>,
}

/// Most removed files an entry of the history names.
const PATHS_KEPT: usize = 200;

impl ItemResult {
    pub(crate) fn new(rule: &str, name_ko: &str, name_en: &str, method: &str) -> ItemResult {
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

    pub(crate) fn add(&mut self, outcome: Outcome) {
        self.removed_files += outcome.removed_files;
        self.removed_bytes += outcome.removed_bytes;
        self.missing += outcome.missing;
        self.changed += outcome.changed;
        self.refused += outcome.refused;
        self.failed += outcome.failed;
        self.messages.extend(outcome.messages.into_iter().take(5usize.saturating_sub(self.messages.len())));
    }

    pub(crate) fn refuse(&mut self, files: u64) {
        self.refused += files;
    }

    pub(crate) fn name_removed(&mut self, path: &std::path::Path) {
        if self.paths.len() < PATHS_KEPT {
            self.paths.push(display_path(path));
        }
    }
}

fn cleanup_source() -> String {
    "cleanup".to_string()
}

#[derive(Clone, Serialize, Deserialize)]
pub struct RunResult {
    /// Which screen the removal was started from: `cleanup`, `large` or `dupes`.
    #[serde(default = "cleanup_source")]
    source: String,
    finished_at: u64,
    cancelled: bool,
    removed_files: u64,
    removed_bytes: u64,
    items: Vec<ItemResult>,
}

#[derive(Clone, Serialize)]
struct RunProgress {
    source: &'static str,
    files: u64,
    bytes: u64,
}

/// What a removal did.
pub(crate) struct Finished {
    pub(crate) items: Vec<ItemResult>,
    pub(crate) cancelled: bool,
}

fn history_file(app: &AppHandle) -> Option<PathBuf> {
    // A self-test against a made-up profile keeps its history there, not
    // among the real entries.
    #[cfg(feature = "lab")]
    if let Some(base) = std::env::var_os("PLAYVAS_CLEAR_SANDBOX") {
        return Some(PathBuf::from(base).join("history.jsonl"));
    }
    let dir = app.path().app_data_dir().ok()?;
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("history.jsonl"))
}

/// Runs a removal in the background. `progress` must come from
/// [`CleanupState::claim`]. Progress arrives as `cleanup-progress`, the
/// result as `cleanup-done`; the result is also appended to the history.
///
/// Without a protected list nothing is judged safe to remove: the call then
/// fails, releases the slot and removes nothing.
pub(crate) fn spawn_removal(app: AppHandle, source: &'static str, progress: Arc<RemoveProgress>, work: impl FnOnce(&Guard, &RemoveProgress) -> Finished + Send + 'static) -> Result<(), String> {
    let guard = match guard() {
        Ok(guard) => guard,
        Err(err) => {
            if let Ok(mut inner) = app.state::<CleanupState>().inner.lock() {
                inner.running = None;
            }
            return Err(err);
        }
    };
    let finished = Arc::new(AtomicBool::new(false));
    let ticker = {
        let (app, progress, finished) = (app.clone(), progress.clone(), finished.clone());
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(100));
                if finished.load(Ordering::Relaxed) {
                    break;
                }
                let _ = app.emit(
                    "cleanup-progress",
                    RunProgress {
                        source,
                        files: progress.files.load(Ordering::Relaxed),
                        bytes: progress.bytes.load(Ordering::Relaxed),
                    },
                );
            }
        })
    };

    std::thread::spawn(move || {
        let done = work(&guard, &progress);
        let result = RunResult {
            source: source.to_string(),
            finished_at: now_ms(),
            cancelled: done.cancelled,
            removed_files: done.items.iter().map(|item| item.removed_files).sum(),
            removed_bytes: done.items.iter().map(|item| item.removed_bytes).sum(),
            items: done.items,
        };

        if let Some(path) = history_file(&app) {
            if let Ok(line) = serde_json::to_string(&result) {
                use std::io::Write;
                if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                    let _ = writeln!(file, "{line}");
                }
            }
        }
        // No progress event may follow the result.
        finished.store(true, Ordering::Relaxed);
        let _ = ticker.join();
        if let Ok(mut inner) = app.state::<CleanupState>().inner.lock() {
            inner.running = None;
        }
        let _ = app.emit("cleanup-done", result);
    });
    Ok(())
}

/// Removes the selected locations of the scan with the given id in the
/// background. The scan is used up by this call.
#[tauri::command]
pub fn cleanup_run(app: AppHandle, state: State<'_, CleanupState>, scan: u64, selection: Vec<Selection>) -> Result<(), String> {
    let progress = Arc::new(RemoveProgress::default());
    let (rules, findings) = {
        let mut inner = state.inner.lock().map_err(|e| e.to_string())?;
        if inner.running.is_some() {
            return Err("a removal is already running".to_string());
        }
        if scan != inner.scan || scan == 0 {
            return Err("the selection belongs to an older scan".to_string());
        }
        inner.scan += 1; // the findings are consumed
        inner.running = Some(progress.clone());
        (std::mem::take(&mut inner.rules), std::mem::take(&mut inner.findings))
    };

    spawn_removal(app, "cleanup", progress, move |guard, progress| {
        let mut done = Finished { items: Vec::new(), cancelled: false };
        let running = process::running_names();
        for chosen in &selection {
            let Some(finding) = findings.iter().find(|finding| rules[finding.rule].id == chosen.rule) else {
                continue;
            };
            let rule = &rules[finding.rule];
            let mut item = ItemResult::new(&rule.id, &rule.name.ko, &rule.name.en, method_name(rule.method));
            item.skipped_running = rule.running.iter().any(|name| running.as_ref().is_none_or(|list| list.contains(name)));
            if !item.skipped_running {
                let mut seen = Vec::new();
                for &index in &chosen.locations {
                    if seen.contains(&index) {
                        continue;
                    }
                    seen.push(index);
                    let Some(location) = finding.locations.get(index) else { continue };
                    let outcome: Outcome = cleanup::remove(location, rule.method, guard, progress);
                    done.cancelled |= outcome.cancelled;
                    item.add(outcome);
                }
            }
            done.items.push(item);
            if done.cancelled {
                break;
            }
        }
        done
    })
}

#[tauri::command]
pub fn cleanup_cancel(state: State<'_, CleanupState>) -> Result<(), String> {
    let inner = state.inner.lock().map_err(|e| e.to_string())?;
    if let Some(progress) = &inner.running {
        progress.cancel();
    }
    Ok(())
}

/// Past cleanups, newest first.
#[tauri::command]
pub fn history(app: AppHandle) -> Vec<RunResult> {
    let Some(path) = history_file(&app) else { return Vec::new() };
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    let mut entries: Vec<RunResult> = text.lines().filter_map(|line| serde_json::from_str(line).ok()).collect();
    entries.reverse();
    entries.truncate(200);
    entries
}
