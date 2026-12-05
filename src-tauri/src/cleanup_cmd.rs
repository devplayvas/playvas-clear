//! Cache cleanup commands.
//!
//! The user interface never names a path to remove. It selects rules and
//! locations by id and index from the last scan the core performed, and the
//! core removes exactly the files it recorded during that scan.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use playvas_clear_core::bin;
use playvas_clear_core::cleanup::{self, Finding, Level, Method, Outcome, RemoveProgress, Rule};
use playvas_clear_core::env::Env;
use playvas_clear_core::history::{self, Ledger, Unwritten};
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
    /// What the scan found in the Recycle Bin that may be emptied.
    bin: Vec<BinItem>,
    running: Option<Arc<RemoveProgress>>,
}

/// An item of the Recycle Bin as the scan judged it.
#[derive(Clone)]
struct BinItem {
    binned: bin::Binned,
    drive: String,
    /// The history could still take it back.
    restorable: bool,
}

/// The id of the Recycle Bin among the items of the cache cleanup.
const BIN: &str = "recycle.bin";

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
/// names, it knows the folders the user protects and the synchronization
/// folders registered with Windows. Fails when the folders the user
/// protects cannot be read, so that nothing is removed or moved then.
pub(crate) fn guard() -> Result<Guard, String> {
    guard_for(&crate::data::protected()?)
}

/// What judges entries, with the given folders the user protects.
pub(crate) fn guard_for(protected: &[std::path::PathBuf]) -> Result<Guard, String> {
    let mut guard = Guard::new(&environment(), protected)?;
    #[cfg(feature = "lab")]
    if crate::lab::sandbox_environment().is_some() {
        return Ok(guard); // a made-up profile has nothing to do with this computer
    }
    guard.add_synced(&playvas_clear_core::sync_roots::registered());
    // Where Windows keeps the personal folders, which may have been moved.
    let personal: Vec<_> = playvas_clear_core::organize::known_folders().into_iter().map(|(_, path)| path).collect();
    guard.add_personal(&personal);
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
    /// Of the Recycle Bin: what has to be confirmed apart.
    #[serde(skip_serializing_if = "Option::is_none")]
    /// For the Recycle Bin only, one for each location: what has to be
    /// confirmed apart before it is emptied.
    cautions: Option<Vec<BinCautionsDto>>,
}

#[derive(Serialize)]
pub struct BinCautionsDto {
    documents: usize,
    /// The name of the first document.
    document: String,
    /// Items the history could still take back.
    restorable: usize,
}

/// What the Recycle Bin holds that may be emptied, and how many items are
/// left because they came from a protected folder. Empty if it cannot be read.
fn bin_items(guard: &Guard) -> (Vec<BinItem>, usize) {
    let Ok(listed) = bin::list() else { return (Vec::new(), 0) };
    #[cfg(feature = "lab")]
    let listed = match lab_bin(listed) {
        Some(listed) => listed,
        None => return (Vec::new(), 0),
    };
    let sent = crate::data::dir().map(|dir| bin::open_sent(&dir)).unwrap_or_default();
    let restorable = bin::restorable(&listed, &sent);
    let mut kept = 0;
    let mut items = Vec::new();
    for (binned, restorable) in listed.into_iter().zip(restorable) {
        let drive = bin::drive_of(&binned.original);
        // Without a drive it cannot be told which Recycle Bin it lies in.
        if bin::from_protected(&binned, guard) || drive.is_empty() {
            kept += 1;
            continue;
        }
        items.push(BinItem { binned, drive, restorable });
    }
    (items, kept)
}

/// A self-test sees only what came to the Recycle Bin from its own made-up
/// profile, and nothing at all without one: the real Recycle Bin of the
/// computer it runs on is never emptied by a test.
#[cfg(feature = "lab")]
fn lab_bin(listed: Vec<bin::Binned>) -> Option<Vec<bin::Binned>> {
    if crate::lab::selftest_config().is_none() && crate::lab::sandbox_environment().is_none() {
        return Some(listed);
    }
    let base = crate::lab::sandbox_dir()?.to_string_lossy().trim_end_matches('\\').to_lowercase() + "\\";
    // Only a profile the self-test made itself, never a whole drive or folder of the user.
    if !base.contains("\\playvas-clear-selftest\\") {
        return None;
    }
    Some(listed.into_iter().filter(|one| one.original.to_string_lossy().to_lowercase().starts_with(&base)).collect())
}

fn bin_dto(items: &[BinItem], kept: usize) -> Option<CleanItemDto> {
    if items.is_empty() {
        return None;
    }
    let drives = bin_drives(items);
    let text = |ko: &str, en: &str| TextDto { ko: ko.to_string(), en: en.to_string() };
    Some(CleanItemDto {
        id: BIN.to_string(),
        level: "review",
        method: "delete",
        name: text("휴지통", "Recycle Bin"),
        contents: text("휴지통의 파일", "Files in the Recycle Bin"),
        after: text("되돌릴 수 없음", "Cannot be undone"),
        keeps: if kept > 0 { text(&format!("보호 폴더에서 온 항목 {kept}"), &format!("{kept} items from protected folders")) } else { text("-", "-") },
        bytes: items.iter().map(|item| item.binned.bytes).sum(),
        files: items.len(),
        running: Vec::new(),
        locations: drives
            .iter()
            .enumerate()
            .map(|(index, drive)| {
                let here = items.iter().filter(|item| &item.drive == drive);
                LocationDto { index, path: drive.clone(), bytes: here.clone().map(|item| item.binned.bytes).sum(), files: here.count() }
            })
            .collect(),
        cautions: Some(
            drives
                .iter()
                .map(|drive| {
                    let here: Vec<&BinItem> = items.iter().filter(|item| &item.drive == drive).collect();
                    let documents: Vec<&&BinItem> = here.iter().filter(|item| item.binned.document).collect();
                    BinCautionsDto {
                        documents: documents.len(),
                        document: documents.first().map(|item| item.binned.item.name.to_string_lossy().into_owned()).unwrap_or_default(),
                        restorable: here.iter().filter(|item| item.restorable).count(),
                    }
                })
                .collect(),
        ),
    })
}

/// The drives of the Recycle Bin item, sorted by name; the location numbers of
/// the scan, the file list and the removal all come from here.
fn bin_drives(items: &[BinItem]) -> Vec<String> {
    let mut drives: Vec<String> = items.iter().map(|item| item.drive.clone()).collect();
    drives.sort();
    drives.dedup();
    drives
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
                cautions: None,
            }
        })
        .collect();
    let mut items: Vec<CleanItemDto> = items;
    let (bin, kept) = bin_items(&guard);
    items.extend(bin_dto(&bin, kept));

    let mut inner = state.inner.lock().map_err(|e| e.to_string())?;
    if inner.running.is_some() {
        return Err("a cleanup is running".to_string());
    }
    inner.scan += 1;
    inner.rules = rules;
    inner.findings = findings;
    inner.bin = bin;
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
    if rule == BIN {
        let drive = bin_drives(&inner.bin).into_iter().nth(location).ok_or("unknown location")?;
        let mut here: Vec<&BinItem> = inner.bin.iter().filter(|item| item.drive == drive).collect();
        here.sort_unstable_by(|a, b| b.binned.bytes.cmp(&a.binned.bytes).then_with(|| a.binned.original.cmp(&b.binned.original)));
        return Ok(FilesDto {
            total: here.len(),
            files: here.into_iter().skip(offset).take(limit.min(500)).map(|item| FileDto { path: display_path(&item.binned.original), size: item.binned.bytes }).collect(),
        });
    }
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

pub(crate) use playvas_clear_core::history::{ItemResult, RunResult};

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

/// Results the history has not taken yet, for instance on a full disk.
fn unwritten() -> MutexGuard<'static, Vec<Unwritten>> {
    static UNWRITTEN: Mutex<Vec<Unwritten>> = Mutex::new(Vec::new());
    UNWRITTEN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Tells removals apart, also across starts of the application.
pub(crate) fn removal_id() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    format!("{:013}-{}-{}", now_ms(), std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed))
}

/// Runs a removal in the background. `progress` must come from
/// [`CleanupState::claim`]. Progress arrives as `cleanup-progress`, the
/// result as `cleanup-done`; the result is also appended to the history.
/// What is removed is written down file by file, so that the history knows of
/// it even if the application ends before the removal does.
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
        let id = removal_id();
        let dir = crate::data::dir();
        if let Some(ledger) = dir.as_deref().and_then(|dir| Ledger::begin(dir, &id, source).ok()) {
            progress.attach(ledger);
        }
        let done = work(&guard, &progress);
        let mut result = RunResult::new(&id, source, now_ms(), done.cancelled, done.items);
        match &dir {
            Some(dir) => {
                let mut unwritten = unwritten();
                history::retry(dir, &mut unwritten);
                unwritten.extend(history::finish(dir, progress.detach(), &mut result));
            }
            None => result.recorded = false,
        }
        // No progress event may follow the result.
        finished.store(true, Ordering::Relaxed);
        let _ = ticker.join();
        // The stored scans show what is left, before anyone is told it is done.
        let changed = crate::commands::forget_removed(&app.state::<crate::commands::AppState>(), &progress.take_gone());
        if !changed.is_empty() {
            let _ = app.emit("scan-changed", changed);
        }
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
pub fn cleanup_run(app: AppHandle, state: State<'_, CleanupState>, organizer: State<'_, crate::organize_cmd::OrganizeState>, scan: u64, selection: Vec<Selection>, confirmed: Option<Vec<String>>) -> Result<(), String> {
    // Not while a move to another drive is under way: the originals it sends
    // to the Recycle Bin are not in the history yet, so emptying could not
    // tell them apart.
    if organizer.hold().is_none() {
        return Err("busy".to_string());
    }
    let progress = Arc::new(RemoveProgress::default());
    let confirmed = confirmed.unwrap_or_default();
    let (rules, findings, binned) = {
        let mut inner = state.inner.lock().map_err(|e| e.to_string())?;
        if inner.running.is_some() {
            return Err("a removal is already running".to_string());
        }
        if scan != inner.scan || scan == 0 {
            return Err("the selection belongs to an older scan".to_string());
        }
        // Of the Recycle Bin, the items of the chosen drives. Documents and
        // what the history could take back are only emptied once confirmed.
        let drives = bin_drives(&inner.bin);
        let binned: Vec<BinItem> = selection
            .iter()
            .filter(|chosen| chosen.rule == BIN)
            .flat_map(|chosen| chosen.locations.iter().filter_map(|&index| drives.get(index)))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .flat_map(|drive| inner.bin.iter().filter(move |item| &item.drive == drive))
            .cloned()
            .collect();
        let has = |kind: &str| confirmed.iter().any(|one| one == kind);
        if binned.iter().any(|item| item.binned.document) && !has("documents") || binned.iter().any(|item| item.restorable) && !has("history") {
            return Err("unconfirmed".to_string());
        }
        inner.scan += 1; // the findings are consumed
        inner.running = Some(progress.clone());
        (std::mem::take(&mut inner.rules), std::mem::take(&mut inner.findings), binned)
    };

    spawn_removal(app, "cleanup", progress, move |guard, progress| {
        let mut done = Finished { items: Vec::new(), cancelled: false };
        let running = process::running_names();
        for chosen in selection.iter().filter(|chosen| chosen.rule != BIN) {
            let Some(finding) = findings.iter().find(|finding| rules[finding.rule].id == chosen.rule) else {
                continue;
            };
            let rule = &rules[finding.rule];
            let mut item = ItemResult::new(&rule.id, &rule.name.ko, &rule.name.en, method_name(rule.method));
            item.skipped_running = rule.running.iter().any(|name| running.as_ref().is_none_or(|list| list.contains(name)));
            if !item.skipped_running {
                progress.begin(&item);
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
        done.cancelled |= progress.is_cancelled();
        if !binned.is_empty() && !done.cancelled {
            let item = empty_bin(&binned, guard, progress);
            done.cancelled |= item.skipped_cancelled;
            done.items.push(item.result);
        }
        done
    })
}

struct Emptied {
    result: ItemResult,
    /// Cancelled before anything was removed.
    skipped_cancelled: bool,
}

/// Empties the items of the Recycle Bin, each judged again right before:
/// one that now counts as protected, or that became a document or something
/// the history could take back, is left there.
fn empty_bin(chosen: &[BinItem], guard: &Guard, progress: &RemoveProgress) -> Emptied {
    let mut item = ItemResult::new(BIN, "휴지통", "Recycle Bin", "delete");
    progress.begin(&item);
    let (now, _) = bin_items(guard);
    // Judging again can take a while; a cancel pressed meanwhile is the last
    // chance not to remove anything for good.
    if progress.is_cancelled() {
        return Emptied { result: item, skipped_cancelled: true };
    }
    let mut purge = Vec::new();
    for wanted in chosen {
        let same = now.iter().find(|item| item.binned.item.id == wanted.binned.item.id && item.binned.item.time_deleted == wanted.binned.item.time_deleted);
        match same {
            Some(found) if (!found.binned.document || wanted.binned.document) && (!found.restorable || wanted.restorable) => purge.push(found.clone()),
            Some(_) => item.refused += 1,
            None => item.missing += 1,
        }
    }
    let items: Vec<_> = purge.iter().map(|found| found.binned.item.clone()).collect();
    match bin::purge(&items) {
        Ok(gone) => {
            for (found, gone) in purge.iter().zip(gone) {
                if gone {
                    item.removed_files += 1;
                    item.removed_bytes += found.binned.bytes;
                    progress.removed_for_good(&found.binned.original, found.binned.bytes);
                } else {
                    item.failed += 1;
                }
            }
        }
        Err(error) => {
            item.failed += purge.len() as u64;
            item.messages.push(error.to_string());
        }
    }
    Emptied { result: item, skipped_cancelled: false }
}

#[tauri::command]
pub fn cleanup_cancel(state: State<'_, CleanupState>) -> Result<(), String> {
    let inner = state.inner.lock().map_err(|e| e.to_string())?;
    if let Some(progress) = &inner.running {
        progress.cancel();
    }
    Ok(())
}

/// Past removals, newest first. Fails if they cannot be read.
#[tauri::command]
pub fn history() -> Result<history::Entries, String> {
    let dir = crate::data::dir().ok_or("no data directory")?;
    history::retry(&dir, &mut unwritten());
    history::read(&dir).map_err(|err| err.to_string())
}
