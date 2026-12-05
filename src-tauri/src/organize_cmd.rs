//! Commands of the folder organizer. Every command carries out exactly one
//! request of the user; nothing is ever replaced.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use playvas_clear_core::discard;
use playvas_clear_core::drives as core_drives;
use playvas_clear_core::kind::Kind;
use playvas_clear_core::organize::{self, Action, Journal, OnConflict, Place, Refusal};
use playvas_clear_core::revert::Step;
use playvas_clear_core::scan::display_path;
use playvas_clear_core::transfer::{self, Watch};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::{self, AppState};

#[derive(Default)]
pub struct OrganizeState {
    journal: Mutex<Journal>,
    /// The copy or move to another drive under way, if any. Nothing else
    /// is changed meanwhile, so that steps are taken back in order.
    running: Mutex<Option<Arc<Carry>>>,
}

impl OrganizeState {
    /// Keeps copies and moves from starting while something else changes
    /// files (an operation of the organizer, or the history taking
    /// something back), if none is under way. Never waits, so the window
    /// does not stop.
    pub(crate) fn hold(&self) -> Option<std::sync::MutexGuard<'_, Option<Arc<Carry>>>> {
        self.running.try_lock().ok().filter(|running| running.is_none())
    }
}

/// How far a copy has come, and whether it is to stop.
#[derive(Default)]
pub struct Carry {
    done: AtomicU64,
    index: AtomicUsize,
    stop: AtomicBool,
}

impl Watch for Carry {
    fn advance(&self, bytes: u64) {
        self.done.fetch_add(bytes, Ordering::Relaxed);
    }
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// A short code for the user interface.
fn code(refusal: &Refusal) -> &'static str {
    match refusal {
        Refusal::Protected(_) => "protected",
        Refusal::IntoProtected(_) => "intoProtected",
        Refusal::LeavesCloud => "leavesCloud",
        Refusal::Missing => "missing",
        Refusal::NoDestination => "noDestination",
        Refusal::SamePlace => "samePlace",
        Refusal::IntoItself => "intoItself",
        Refusal::OtherVolume => "otherVolume",
        Refusal::Exists => "exists",
        Refusal::InvalidName => "invalidName",
        Refusal::NotEmpty => "notEmpty",
        Refusal::Changed => "changed",
        Refusal::Link => "link",
        Refusal::Unverified => "unverified",
        Refusal::NoSpace => "noSpace",
        Refusal::Cancelled => "cancelled",
        Refusal::Unconfirmed => "unconfirmed",
        Refusal::Failed(_) => "failed",
    }
}

fn guarded<T>(state: &State<'_, AppState>, run: impl FnOnce(&playvas_clear_core::protect::Guard) -> T) -> Result<T, String> {
    let advisor = commands::advisor(state).ok_or_else(|| "failed".to_string())?;
    Ok(run(&advisor.guard))
}

#[derive(Serialize)]
pub struct PlaceDto {
    /// `desktop`, `downloads`, `documents`, `pictures`, `videos`, `music`, or `drive`.
    key: &'static str,
    path: String,
    /// Volume label of a drive; empty otherwise.
    label: String,
}

/// The personal folders and the drives, for the folder tree.
#[tauri::command]
pub fn org_places() -> Vec<PlaceDto> {
    let mut places: Vec<PlaceDto> = organize::known_folders()
        .into_iter()
        .map(|(place, path)| PlaceDto {
            key: match place {
                Place::Desktop => "desktop",
                Place::Downloads => "downloads",
                Place::Documents => "documents",
                Place::Pictures => "pictures",
                Place::Videos => "videos",
                Place::Music => "music",
            },
            path: display_path(&path),
            label: String::new(),
        })
        .collect();
    places.extend(core_drives::list().into_iter().map(|drive| PlaceDto {
        key: "drive",
        path: display_path(&drive.root),
        label: drive.label,
    }));
    places
}

#[derive(Serialize)]
pub struct ItemDto {
    name: String,
    path: String,
    dir: bool,
    link: bool,
    size: u64,
    modified: u32,
    kind: u8,
    /// May be neither moved nor renamed.
    locked: bool,
    /// A folder nothing may be moved into.
    closed: bool,
    /// Hidden: shown only when asked for.
    hidden: bool,
}

#[derive(Serialize)]
pub struct CrumbDto {
    name: String,
    path: String,
}

#[derive(Serialize)]
pub struct ListDto {
    path: String,
    parent: Option<String>,
    crumbs: Vec<CrumbDto>,
    /// Nothing may be moved into this folder or created in it.
    closed: bool,
    items: Vec<ItemDto>,
}

/// The contents of a folder. System entries are left out, and hidden ones
/// unless `hidden` asks for them.
#[tauri::command]
pub fn org_list(state: State<'_, AppState>, path: String, hidden: Option<bool>) -> Result<ListDto, String> {
    let show_hidden = hidden.unwrap_or(false);
    let dir = PathBuf::from(&path);
    if !dir.is_absolute() {
        return Err("noDestination".to_string());
    }
    guarded(&state, |guard| {
        let items = organize::list(&dir, guard).map_err(|_| "noDestination".to_string())?;
        let mut crumbs = Vec::new();
        let mut at = PathBuf::new();
        for part in dir.components() {
            at.push(part);
            if matches!(part, std::path::Component::Prefix(_)) {
                continue; // shown together with the root that follows it
            }
            let name = match part {
                std::path::Component::RootDir => display_path(&at),
                _ => part.as_os_str().to_string_lossy().into_owned(),
            };
            crumbs.push(CrumbDto { name, path: display_path(&at) });
        }
        Ok(ListDto {
            path: display_path(&dir),
            parent: dir.parent().map(display_path),
            crumbs,
            closed: !matches!(guard.check(&dir.join("x")), Ok(()) | Err(playvas_clear_core::protect::Reason::CloudSync)),
            items: items
                .into_iter()
                .filter(|item| !item.hidden || (show_hidden && !item.system))
                .map(|item| ItemDto {
                    path: display_path(&dir.join(&item.name)),
                    name: item.name.to_string_lossy().into_owned(),
                    dir: item.dir,
                    link: item.link,
                    size: item.size,
                    modified: item.modified,
                    kind: item.kind as u8,
                    locked: item.locked,
                    closed: item.closed,
                    hidden: item.hidden,
                })
                .collect(),
        })
    })?
}

#[derive(Serialize, Clone)]
pub struct SummaryDto {
    moves: usize,
    renames: usize,
    folders: usize,
    copies: usize,
    deleted: usize,
    steps: usize,
}

fn summary(journal: &Journal) -> SummaryDto {
    let summary = journal.summary();
    SummaryDto {
        moves: summary.moves,
        renames: summary.renames,
        folders: summary.folders,
        copies: summary.copies,
        deleted: summary.deleted,
        steps: summary.steps,
    }
}

#[derive(Serialize, Clone)]
pub struct RefusedDto {
    path: String,
    reason: &'static str,
}

#[derive(Serialize)]
pub struct MoveDto {
    /// Where the moved entries are now.
    moved: Vec<String>,
    /// Entries left where they were because the destination holds an entry
    /// of the same name.
    conflicts: Vec<String>,
    refused: Vec<RefusedDto>,
    /// The step the moves belong to; pass it on to add to the same step.
    step: u64,
    summary: SummaryDto,
}

/// Moves entries into the folder `to`. With `keep_both`, an entry whose
/// name is taken gets a number appended; otherwise it is reported as a
/// conflict and stays. `step` adds to a step begun by an earlier call.
#[tauri::command]
pub fn org_move(state: State<'_, AppState>, organizer: State<'_, OrganizeState>, items: Vec<String>, to: String, keep_both: bool, step: Option<u64>) -> Result<MoveDto, String> {
    // Held while this runs, so that no copy or move starts meanwhile.
    let Some(_held) = organizer.hold() else { return Err("busy".to_string()) };
    let dir = PathBuf::from(&to);
    let on_conflict = if keep_both { OnConflict::KeepBoth } else { OnConflict::Refuse };
    guarded(&state, |guard| {
        let mut journal = organizer.journal.lock().map_err(|e| e.to_string())?;
        // Adding to an earlier step is only possible while it is the latest one.
        let step = step.filter(|step| journal.last_step() == Some(*step)).unwrap_or_else(|| journal.begin());
        let (mut moved, mut conflicts, mut refused, mut kept) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for item in &items {
            let from = Path::new(item);
            match organize::move_into(from, &dir, on_conflict, guard) {
                Ok(now) => {
                    kept.push(Step::Organized(journal.record(step, Action::Move, from, &now)));
                    moved.push(display_path(&now));
                }
                Err(Refusal::Exists) => conflicts.push(item.clone()),
                Err(Refusal::SamePlace) => {}
                Err(refusal) => refused.push(RefusedDto { path: item.clone(), reason: code(&refusal) }),
            }
        }
        if !kept.is_empty() {
            let count = kept.len() as u64;
            crate::revert_cmd::note("organize", kept, |entry| entry.moves += count);
        }
        Ok(MoveDto {
            moved,
            conflicts,
            refused,
            step,
            summary: summary(&journal),
        })
    })?
}

#[derive(Serialize)]
pub struct DoneDto {
    path: String,
    summary: SummaryDto,
}

#[tauri::command]
pub fn org_rename(state: State<'_, AppState>, organizer: State<'_, OrganizeState>, path: String, name: String) -> Result<DoneDto, String> {
    // Held while this runs, so that no copy or move starts meanwhile.
    let Some(_held) = organizer.hold() else { return Err("busy".to_string()) };
    let from = PathBuf::from(&path);
    guarded(&state, |guard| {
        let mut journal = organizer.journal.lock().map_err(|e| e.to_string())?;
        let now = organize::rename(&from, name.trim(), guard).map_err(|refusal| code(&refusal).to_string())?;
        let step = journal.begin();
        let record = journal.record(step, Action::Rename, &from, &now);
        crate::revert_cmd::note("organize", vec![Step::Organized(record)], |entry| entry.renames += 1);
        Ok(DoneDto { path: display_path(&now), summary: summary(&journal) })
    })?
}

#[tauri::command]
pub fn org_new_folder(state: State<'_, AppState>, organizer: State<'_, OrganizeState>, parent: String, name: String) -> Result<DoneDto, String> {
    // Held while this runs, so that no copy or move starts meanwhile.
    let Some(_held) = organizer.hold() else { return Err("busy".to_string()) };
    guarded(&state, |guard| {
        let mut journal = organizer.journal.lock().map_err(|e| e.to_string())?;
        let now = organize::new_folder(Path::new(&parent), name.trim(), guard).map_err(|refusal| code(&refusal).to_string())?;
        let step = journal.begin();
        let record = journal.record(step, Action::NewFolder, &now, &now);
        crate::revert_cmd::note("organize", vec![Step::Organized(record)], |entry| entry.folders += 1);
        Ok(DoneDto { path: display_path(&now), summary: summary(&journal) })
    })?
}

#[derive(Serialize)]
pub struct UndoDto {
    restored: usize,
    failed: Vec<RefusedDto>,
    summary: SummaryDto,
}

/// Undoes the last step, or with `all` every step of this session.
#[tauri::command]
pub fn org_undo(state: State<'_, AppState>, organizer: State<'_, OrganizeState>, all: bool) -> Result<UndoDto, String> {
    // Held while this runs, so that no copy or move starts meanwhile.
    let Some(_held) = organizer.hold() else { return Err("busy".to_string()) };
    guarded(&state, |guard| {
        let mut journal = organizer.journal.lock().map_err(|e| e.to_string())?;
        let report = if all { journal.undo_all(guard) } else { journal.undo_last(guard) };
        Ok(UndoDto {
            restored: report.restored,
            failed: report.failed.iter().map(|(path, refusal)| RefusedDto { path: display_path(path), reason: code(refusal) }).collect(),
            summary: summary(&journal),
        })
    })?
}

#[derive(Serialize)]
pub struct MeasureDto {
    files: u64,
    folders: u64,
    bytes: u64,
    /// Free space of the drive of the destination; `None` if it is not known.
    free: Option<u64>,
}

/// The drive a path is on, by its root, as the list of drives names it.
fn free_space(path: &Path) -> Option<u64> {
    let key = |path: &Path| display_path(path).to_lowercase();
    let target = key(path);
    core_drives::list().into_iter().filter(|drive| target.starts_with(&key(&drive.root))).max_by_key(|drive| key(&drive.root).len()).map(|drive| drive.free_bytes)
}

/// What the entries hold, and the free space where they would go: for the
/// confirmation of a move to another drive.
#[tauri::command(async)]
pub fn org_measure(items: Vec<String>, to: String) -> MeasureDto {
    let found = transfer::measure(&items.iter().map(PathBuf::from).collect::<Vec<_>>());
    MeasureDto { files: found.files, folders: found.folders, bytes: found.bytes, free: free_space(Path::new(&to)) }
}

#[derive(Serialize, Clone)]
struct CarryProgress {
    done: u64,
    total: u64,
    /// The entry under way, counted from 0, of `count`.
    index: usize,
    count: usize,
}

#[derive(Serialize, Clone)]
struct CarryDone {
    copy: bool,
    /// Where the copies, or the moved entries, are now.
    moved: Vec<String>,
    refused: Vec<RefusedDto>,
    cancelled: bool,
    summary: SummaryDto,
}

/// Copies entries into `to`, or with `copy` false moves them there from
/// another drive: each is copied, compared, and its original sent to the
/// Recycle Bin. Runs on its own; reports with `org-progress` and, once,
/// `org-done`. Nothing is replaced: a taken name gets a number.
#[tauri::command(async)]
pub fn org_carry(app: AppHandle, state: State<'_, AppState>, organizer: State<'_, OrganizeState>, items: Vec<String>, to: String, copy: bool) -> Result<(), String> {
    let dir = PathBuf::from(&to);
    let paths: Vec<PathBuf> = items.iter().map(PathBuf::from).collect();
    // Under way from here on, measuring included: a cancel meanwhile counts,
    // and nothing else starts.
    let carry = Arc::new(Carry::default());
    {
        // Not waited for: something else may be changing files.
        let Ok(mut running) = organizer.running.try_lock() else { return Err("busy".to_string()) };
        if running.is_some() {
            return Err("busy".to_string());
        }
        *running = Some(carry.clone());
    }
    let release = |answer: &str| {
        if let Ok(mut running) = organizer.running.lock() {
            *running = None;
        }
        Err(answer.to_string())
    };
    let Some(advisor) = commands::advisor(&state) else { return release("failed") };
    // Cancelled while measuring: the work below stops before it begins and
    // reports so.
    let total = transfer::measure_until(&paths, &|| carry.stopped()).map_or(0, |found| found.bytes);
    if !carry.stopped() && free_space(&dir).is_some_and(|free| free < total) {
        return release("noSpace");
    }
    let count = paths.len();
    let finished = Arc::new(AtomicBool::new(false));
    {
        let (app, carry, finished) = (app.clone(), carry.clone(), finished.clone());
        std::thread::spawn(move || {
            while !finished.load(Ordering::Relaxed) {
                let _ = app.emit("org-progress", CarryProgress { done: carry.done.load(Ordering::Relaxed), total, index: carry.index.load(Ordering::Relaxed), count });
                std::thread::sleep(Duration::from_millis(150));
            }
        });
    }
    std::thread::spawn(move || {
        let organizer = app.state::<OrganizeState>();
        let step = organizer.journal.lock().map(|mut journal| journal.begin()).unwrap_or(0);
        let (mut moved, mut refused, mut kept, mut cancelled) = (Vec::new(), Vec::new(), Vec::new(), false);
        for (index, from) in paths.iter().enumerate() {
            carry.index.store(index, Ordering::Relaxed);
            if carry.stopped() {
                cancelled = true;
                break;
            }
            let done = if copy {
                transfer::copy_into(from, &dir, &advisor.guard, &*carry).map(|now| organizer.journal.lock().map(|mut journal| journal.record(step, Action::Copy, from, &now)))
            } else {
                transfer::transfer_into(from, &dir, &advisor.guard, &*carry).map(|done| organizer.journal.lock().map(|mut journal| journal.record_transfer(step, from, &done.to, done.source, done.sent)))
            };
            match done {
                Ok(Ok(record)) => {
                    moved.push(display_path(&record.to));
                    kept.push(Step::Organized(record));
                }
                Ok(Err(_)) => {}
                Err(Refusal::Cancelled) => {
                    cancelled = true;
                    break;
                }
                Err(Refusal::SamePlace) => {}
                Err(refusal) => refused.push(RefusedDto { path: display_path(from), reason: code(&refusal) }),
            }
        }
        if !kept.is_empty() {
            let added = kept.len() as u64;
            crate::revert_cmd::note("organize", kept, |entry| if copy { entry.copies += added } else { entry.moves += added });
        }
        let summary = organizer.journal.lock().map(|journal| summary(&journal)).unwrap_or(SummaryDto { moves: 0, renames: 0, folders: 0, copies: 0, deleted: 0, steps: 0 });
        if let Ok(mut running) = organizer.running.lock() {
            *running = None;
        }
        finished.store(true, Ordering::Relaxed);
        let _ = app.emit("org-done", CarryDone { copy, moved, refused, cancelled, summary });
    });
    Ok(())
}

/// Stops the copy or move under way after the file being copied; what was
/// done of that entry is taken away again.
#[tauri::command]
pub fn org_cancel(organizer: State<'_, OrganizeState>) {
    // The lock is held only for moments while a copy runs, and for long
    // only while nothing is copied: not waited for, so the window never stops.
    for _ in 0..50 {
        match organizer.running.try_lock() {
            Ok(running) => {
                if let Some(carry) = running.as_ref() {
                    carry.stop.store(true, Ordering::Relaxed);
                }
                return;
            }
            Err(_) => std::thread::sleep(Duration::from_millis(2)),
        }
    }
}

#[derive(Serialize)]
pub struct LookDto {
    path: String,
    name: String,
    dir: bool,
    files: u64,
    bytes: u64,
    synced: bool,
    document: bool,
    /// Why it may not be removed; `None` if it may.
    refused: Option<&'static str>,
}

/// Most entries removed in one request.
const RECYCLE_LIMIT: usize = 10_000;

/// What the entries the user chose to remove hold, and which of them may
/// not be removed: for the confirmation. Changes nothing.
#[tauri::command(async)]
pub fn org_recycle_plan(state: State<'_, AppState>, items: Vec<String>) -> Result<Vec<LookDto>, String> {
    if items.len() > RECYCLE_LIMIT {
        return Err("tooMany".to_string());
    }
    guarded(&state, |guard| {
        items
            .iter()
            .map(|item| {
                let path = PathBuf::from(item);
                let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| item.clone());
                let (look, refused) = match discard::look(&path, guard) {
                    Ok(look) => (look, None),
                    Err(refusal) => (discard::Look::default(), Some(code(&refusal))),
                };
                LookDto { path: display_path(&path), name, dir: look.dir, files: look.files, bytes: look.bytes, synced: look.synced, document: look.document, refused }
            })
            .collect()
    })
}

#[derive(Serialize)]
pub struct RecycleDto {
    /// Where the removed entries were.
    removed: Vec<String>,
    refused: Vec<RefusedDto>,
    summary: SummaryDto,
}

/// Sends the entries to the Recycle Bin, as one step that can be undone.
/// Everything is judged again; an entry in a synchronized folder, or one
/// that is or holds a document, goes only if `confirmed` names `synced` or
/// `documents`.
#[tauri::command(async)]
pub fn org_recycle(state: State<'_, AppState>, organizer: State<'_, OrganizeState>, items: Vec<String>, confirmed: Vec<String>) -> Result<RecycleDto, String> {
    if items.len() > RECYCLE_LIMIT {
        return Err("tooMany".to_string());
    }
    // Held while this runs, so that nothing else changes files meanwhile.
    let Some(_held) = organizer.hold() else { return Err("busy".to_string()) };
    let (synced, documents) = (confirmed.iter().any(|key| key == "synced"), confirmed.iter().any(|key| key == "documents"));
    guarded(&state, |guard| {
        let step = organizer.journal.lock().map_err(|e| e.to_string())?.begin();
        let (mut removed, mut refused, mut kept) = (Vec::new(), Vec::new(), Vec::new());
        for item in &items {
            let path = Path::new(item);
            match discard::discard(path, guard, |look| (synced || !look.synced) && (documents || !look.document)) {
                Ok(done) => {
                    // The journal is locked for moments only: the window reads it.
                    if let Ok(mut journal) = organizer.journal.lock() {
                        kept.push(Step::Organized(journal.record_recycle(step, path, done.source, done.sent)));
                    }
                    removed.push(display_path(path));
                }
                Err(refusal) => refused.push(RefusedDto { path: item.clone(), reason: code(&refusal) }),
            }
        }
        if !kept.is_empty() {
            let count = kept.len() as u64;
            crate::revert_cmd::note("organize", kept, |entry| entry.deleted += count);
        }
        Ok(RecycleDto { removed, refused, summary: summary(&*organizer.journal.lock().map_err(|e| e.to_string())?) })
    })?
}

#[derive(Serialize)]
pub struct StepDto {
    /// `move`, `rename`, `folder`, `copy`, `transfer` or `recycle`.
    action: &'static str,
    count: usize,
    from: String,
    to: String,
}

/// The steps that can be undone, latest first.
#[tauri::command]
pub fn org_steps(organizer: State<'_, OrganizeState>) -> Result<Vec<StepDto>, String> {
    let journal = organizer.journal.lock().map_err(|e| e.to_string())?;
    Ok(journal
        .steps()
        .into_iter()
        .map(|view| StepDto {
            action: match view.action {
                Action::Move => "move",
                Action::Rename => "rename",
                Action::NewFolder => "folder",
                Action::Copy => "copy",
                Action::Transfer => "transfer",
                Action::Recycle => "recycle",
            },
            count: view.count,
            from: display_path(&view.from),
            to: display_path(&view.to),
        })
        .collect())
}

#[tauri::command]
pub fn org_summary(organizer: State<'_, OrganizeState>) -> Result<SummaryDto, String> {
    Ok(summary(&*organizer.journal.lock().map_err(|e| e.to_string())?))
}

/// The thumbnail of a picture or video of a local drive, as File Explorer
/// shows it: width and height as two little-endian 32-bit numbers, then the
/// pixels in red, green, blue, alpha. Empty if there is none.
#[tauri::command]
pub async fn org_thumb(path: String, size: u32) -> tauri::ipc::Response {
    let made = tauri::async_runtime::spawn_blocking(move || {
        let path = PathBuf::from(path);
        let local = matches!(path.components().next(), Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(), std::path::Prefix::Disk(_)));
        let kind = Kind::of_name(path.file_name()?);
        if !local || !path.is_absolute() || !matches!(kind, Kind::Image | Kind::Video) {
            return None;
        }
        playvas_clear_core::thumb::thumbnail(&path, size)
    })
    .await
    .ok()
    .flatten();
    let bytes = made.map_or_else(Vec::new, |thumb| {
        let mut bytes = Vec::with_capacity(8 + thumb.rgba.len());
        bytes.extend_from_slice(&thumb.width.to_le_bytes());
        bytes.extend_from_slice(&thumb.height.to_le_bytes());
        bytes.extend_from_slice(&thumb.rgba);
        bytes
    });
    tauri::ipc::Response::new(bytes)
}

/// Kinds of files that are shown, not run, when they are opened.
const VIEWABLE: [&str; 44] = [
    "jpg", "jpeg", "png", "gif", "bmp", "webp", "heic", "tif", "tiff", "mp4", "mkv", "avi", "mov", "wmv", "webm", "m4v", "mp3", "wav", "flac", "m4a", "ogg", "aac", "wma", "pdf", "txt", "md", "csv", "rtf", "doc",
    "docx", "xls", "xlsx", "ppt", "pptx", "hwp", "hwpx", "odt", "ods", "odp", "epub", "zip", "7z", "rar", "srt",
];

/// Opens a file with the program Windows associates with it. Only kinds of
/// files that are shown are opened; programs, scripts, shortcuts and
/// anything unknown are not started from here.
#[tauri::command]
pub fn org_open(path: String) -> Result<(), String> {
    let path = PathBuf::from(path);
    let name = path.file_name().ok_or_else(|| "missing".to_string())?.to_string_lossy().into_owned();
    // A local, absolute path whose name means what it says: no network
    // location, no trailing dot or space, no alternate data stream.
    let local = matches!(path.components().next(), Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(), std::path::Prefix::Disk(_)));
    if !local || !path.is_absolute() || !organize::is_valid_name(&name) {
        return Err("protected".to_string());
    }
    let extension = path.extension().map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !VIEWABLE.contains(&extension.as_str()) || matches!(Kind::of_name(std::ffi::OsStr::new(&name)), Kind::Program | Kind::System) {
        return Err("protected".to_string());
    }
    if !path.is_file() {
        return Err("missing".to_string());
    }
    tauri_plugin_opener::open_path(&path, None::<&str>).map_err(|_| "failed".to_string())
}

/// Drags entries out of the window, to File Explorer or another program.
/// Windows is told they may only be copied, so the originals stay where
/// they are whatever takes them. Returns when the drag is over.
#[tauri::command]
pub async fn org_drag_out(app: tauri::AppHandle, window: tauri::Window, paths: Vec<String>) -> Result<(), String> {
    let files: Vec<PathBuf> = paths
        .iter()
        .take(1000)
        .map(PathBuf::from)
        .filter(|path| matches!(path.components().next(), Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(), std::path::Prefix::Disk(_))) && path.is_absolute() && path.exists())
        .collect();
    if files.is_empty() {
        return Err("missing".to_string());
    }
    let (sender, receiver) = std::sync::mpsc::channel();
    // The drag runs the message loop of the window, so it starts on the main thread.
    app.run_on_main_thread(move || {
        let options = drag::Options { mode: drag::DragMode::Copy, ..drag::Options::default() };
        let result = drag::start_drag(&window, drag::DragItem::Files(files), drag::Image::Raw(Vec::new()), |_, _| {}, options);
        let _ = sender.send(result.map(|_| ()).map_err(|_| "failed".to_string()));
    })
    .map_err(|_| "failed".to_string())?;
    tauri::async_runtime::spawn_blocking(move || receiver.recv().unwrap_or_else(|_| Err("failed".to_string()))).await.map_err(|_| "failed".to_string())?
}

/// Shows a folder in the file manager of Windows. Only a folder on a drive
/// letter that is there is opened; nothing is run. Off the main thread: a
/// sleeping or disconnected drive may take long to answer.
#[tauri::command(async)]
pub fn org_open_folder(path: String) -> Result<(), String> {
    let path = PathBuf::from(path);
    let local = matches!(path.components().next(), Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(), std::path::Prefix::Disk(_)));
    if !local || !path.is_absolute() {
        return Err("protected".to_string());
    }
    if !path.is_dir() {
        return Err("missing".to_string());
    }
    tauri_plugin_opener::open_path(&path, None::<&str>).map_err(|_| "failed".to_string())
}
