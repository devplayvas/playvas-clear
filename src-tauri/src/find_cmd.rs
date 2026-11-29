//! Commands of the large files and duplicate files screens. Read-only.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use playvas_clear_core::dupes;
use playvas_clear_core::kind::Kind;
use playvas_clear_core::large;
use playvas_clear_core::protect::{Guard, Reason};
use playvas_clear_core::scan::{Tree, display_path};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::{self, AppState};

/// Most files or groups a list holds.
const LIST_LIMIT: usize = 500;

#[derive(Clone, Serialize)]
pub struct FileDto {
    /// Scanned location the file was found in.
    drive: String,
    name: String,
    /// Full path of the file, and of the folder it lies in.
    path: String,
    folder: String,
    size: u64,
    /// Seconds since the Unix epoch; 0 if unknown.
    modified: u32,
    kind: u8,
    /// The file is on the protected list and cannot be removed.
    protected: bool,
}

fn file(tree: &Tree, id: u32, drive: &str, path: &Path, guard: Option<&Guard>) -> FileDto {
    let node = tree.node(id);
    FileDto {
        drive: drive.to_string(),
        name: commands::name_of(tree, id),
        path: display_path(path),
        folder: path.parent().map(display_path).unwrap_or_default(),
        size: node.size,
        modified: node.modified(),
        kind: node.kind() as u8,
        protected: guard.is_some_and(|guard| guard.check(path).is_err()),
    }
}

/// The largest files of a scanned drive, optionally of one kind only.
#[tauri::command]
pub fn large_files(state: State<'_, AppState>, drive: String, kind: Option<u8>) -> Result<Vec<FileDto>, String> {
    let tree = commands::stored_tree(&state, &drive)?;
    let advisor = commands::advisor(&state);
    let wanted = kind.map(Kind::from_index);
    let ids = large::largest_files(&tree, LIST_LIMIT, |node| wanted.is_none_or(|kind| node.kind() == kind));
    Ok(ids
        .into_iter()
        .filter_map(|id| {
            let path = tree.path(id)?;
            Some(file(&tree, id, &drive, &path, advisor.as_deref().map(|advisor| &advisor.guard)))
        })
        .collect())
}

#[derive(Default)]
pub struct FindState {
    dupes: Mutex<DupesState>,
}

#[derive(Default)]
struct DupesState {
    /// Incremented for every run; results of superseded runs are discarded.
    generation: u64,
    running: Option<Arc<dupes::Progress>>,
    result: Option<DupesDto>,
}

#[derive(Clone, Serialize)]
pub struct GroupDto {
    /// Size of each file, and what removing all but one would free.
    size: u64,
    reclaimable: u64,
    kind: u8,
    files: Vec<FileDto>,
}

#[derive(Clone, Serialize)]
pub struct DupesDto {
    generation: u64,
    drives: Vec<String>,
    cancelled: bool,
    /// Files that could not be read or changed while they were compared.
    skipped: usize,
    /// Totals over all groups; `groups` holds the largest ones only.
    total_groups: usize,
    reclaimable: u64,
    groups: Vec<GroupDto>,
    seconds: f64,
    finished_at: u64,
}

#[derive(Clone, Serialize)]
struct DupesProgressEvent {
    generation: u64,
    /// 0 while candidates are collected, 1 while first blocks are compared, 2 while whole files are.
    step: u64,
    read_bytes: u64,
    total_bytes: u64,
    seconds: f64,
}

/// Compares the files of the given scanned drives that are at least
/// `min_size` bytes long. A run that is still going on is cancelled first.
#[tauri::command]
pub fn dupes_start(app: AppHandle, state: State<'_, AppState>, find: State<'_, FindState>, drives: Vec<String>, min_size: u64) -> Result<u64, String> {
    let mut trees = Vec::new();
    for drive in &drives {
        trees.push(commands::stored_tree(&state, drive)?);
    }
    if trees.is_empty() {
        return Err("no drive".to_string());
    }
    let advisor = commands::advisor(&state);
    let progress = Arc::new(dupes::Progress::default());
    let generation = {
        let mut slot = find.dupes.lock().map_err(|e| e.to_string())?;
        if let Some(previous) = slot.running.take() {
            previous.cancel();
        }
        slot.generation += 1;
        slot.running = Some(progress.clone());
        slot.generation
    };

    let started = Instant::now();
    let finished = Arc::new(AtomicBool::new(false));
    let ticker = {
        let (app, progress, finished) = (app.clone(), progress.clone(), finished.clone());
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(150));
                if finished.load(Ordering::Relaxed) {
                    break;
                }
                let _ = app.emit(
                    "dupes-progress",
                    DupesProgressEvent {
                        generation,
                        step: progress.step.load(Ordering::Relaxed),
                        read_bytes: progress.read_bytes.load(Ordering::Relaxed),
                        total_bytes: progress.total_bytes.load(Ordering::Relaxed),
                        seconds: started.elapsed().as_secs_f64(),
                    },
                );
            }
        })
    };

    std::thread::spawn(move || {
        let guard = advisor.as_deref().map(|advisor| &advisor.guard);
        let borrowed: Vec<&Tree> = trees.iter().map(|tree| tree.as_ref()).collect();
        // Parts of Windows and installed programs are left out: copies there
        // are intended and none of them can be removed.
        let candidates = dupes::candidates(&borrowed, min_size, |_, _, path| {
            guard.is_none_or(|guard| !matches!(guard.check(path), Err(Reason::System | Reason::Programs)))
        });
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).min(4);
        let report = dupes::find(&candidates, threads, &progress);

        let total_groups = report.groups.len();
        let reclaimable = report.groups.iter().map(|group| group.reclaimable()).sum();
        let groups = report
            .groups
            .iter()
            .take(LIST_LIMIT)
            .map(|group| {
                let files: Vec<FileDto> = group
                    .files
                    .iter()
                    .map(|&index| {
                        let candidate = &candidates[index];
                        file(borrowed[candidate.source], candidate.id, &drives[candidate.source], &candidate.path, guard)
                    })
                    .collect();
                GroupDto {
                    size: group.size,
                    reclaimable: group.reclaimable(),
                    kind: files.first().map_or(Kind::Other as u8, |file| file.kind),
                    files,
                }
            })
            .collect();
        let result = DupesDto {
            generation,
            drives: drives.clone(),
            cancelled: report.cancelled,
            skipped: report.skipped,
            total_groups,
            reclaimable,
            groups,
            seconds: started.elapsed().as_secs_f64(),
            finished_at: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64),
        };

        // The progress thread must have stopped before the end is announced.
        finished.store(true, Ordering::Relaxed);
        let _ = ticker.join();
        let state = app.state::<FindState>();
        {
            let Ok(mut slot) = state.dupes.lock() else { return };
            if slot.generation != generation {
                return; // superseded by a newer run
            }
            slot.running = None;
            // A cancelled run does not replace an earlier complete result.
            if !result.cancelled {
                slot.result = Some(result);
            }
        }
        let _ = app.emit("dupes-done", generation);
    });
    Ok(generation)
}

#[tauri::command]
pub fn dupes_cancel(find: State<'_, FindState>) -> Result<(), String> {
    let slot = find.dupes.lock().map_err(|e| e.to_string())?;
    if let Some(progress) = &slot.running {
        progress.cancel();
    }
    Ok(())
}

/// The result of the last completed run, if there is one.
#[tauri::command]
pub fn dupes_result(find: State<'_, FindState>) -> Result<Option<DupesDto>, String> {
    Ok(find.dupes.lock().map_err(|e| e.to_string())?.result.clone())
}
