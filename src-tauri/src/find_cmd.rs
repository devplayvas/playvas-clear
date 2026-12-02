//! Commands of the large files and duplicate files screens.
//!
//! Listing is read-only. Removing takes files by their place in a list the
//! core produced, never by a path the user interface names, and always
//! moves them to the Recycle Bin.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use playvas_clear_core::dupes;
use playvas_clear_core::kind::Kind;
use playvas_clear_core::large;
use playvas_clear_core::pick::{self, Picked};
use playvas_clear_core::protect::{Guard, Reason};
use playvas_clear_core::scan::{Tree, display_path};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::cleanup_cmd::{self, CleanupState, Finished, ItemResult};
use crate::commands::{self, AppState};

/// Most files or groups a list holds.
const LIST_LIMIT: usize = 500;

#[derive(Clone, Serialize)]
pub struct FileDto {
    /// Scanned location the file was found in, and its id in that scan.
    drive: String,
    id: u32,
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
    /// Protected because it lies in a folder the user protects.
    user_protected: bool,
    /// In a cloud-synchronized folder; removal needs a separate confirmation.
    synced: bool,
    /// A document; removal needs a separate confirmation.
    document: bool,
}

fn file(tree: &Tree, id: u32, drive: &str, path: &Path, guard: Option<&Guard>) -> FileDto {
    let node = tree.node(id);
    let caution = guard.map(|guard| pick::caution(path, guard)).unwrap_or_default();
    FileDto {
        drive: drive.to_string(),
        id,
        name: commands::name_of(tree, id),
        path: display_path(path),
        folder: path.parent().map(display_path).unwrap_or_default(),
        size: node.size,
        modified: node.modified(),
        kind: node.kind() as u8,
        protected: guard.is_some_and(|guard| guard.check_picked(path).is_err()),
        user_protected: guard.is_some_and(|guard| guard.check_picked(path) == Err(Reason::UserProtected)),
        synced: caution.synced,
        document: caution.document,
    }
}

/// The largest files at or below directory `within` of a scanned drive,
/// optionally of one kind only and without files on the protected list.
/// Files removed since the scan are left out.
#[tauri::command]
pub fn large_files(state: State<'_, AppState>, find: State<'_, FindState>, drive: String, within: u32, kind: Option<u8>, removable_only: bool) -> Result<Vec<FileDto>, String> {
    let (tree, generation) = commands::stored(&state, &drive)?;
    let advisor = commands::advisor(&state);
    let wanted = kind.map(Kind::from_index);
    if within as usize >= tree.len() || !tree.node(within).is_dir() {
        return Err("unknown entry".to_string());
    }
    // Protected files are many among the largest; to still fill the list
    // without them, more candidates are taken than the list holds.
    let wide = if removable_only { LIST_LIMIT * 12 } else { LIST_LIMIT };
    let ids = large::largest_files_below(&tree, within, wide, |node| wanted.is_none_or(|kind| node.kind() == kind) && !(removable_only && node.is_cloud_only()));
    let removed = find.removed.lock().map_err(|e| e.to_string())?;
    let guard = advisor.as_deref().map(|advisor| &advisor.guard);
    let ids: Vec<u32> = ids
        .into_iter()
        .filter(|id| !removed.contains(&(generation, *id)))
        .filter(|id| !removable_only || guard.is_some_and(|guard| tree.path(*id).is_some_and(|path| guard.check_picked(&path).is_ok())))
        .take(LIST_LIMIT)
        .collect();
    {
        let mut listed = find.listed.lock().map_err(|e| e.to_string())?;
        // Other drives keep what was listed of them; only when the set has
        // grown large are the entries of other scans dropped.
        if listed.len() > 200_000 {
            listed.retain(|(of, _)| *of == generation);
        }
        listed.extend(ids.iter().map(|id| (generation, *id)));
    }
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
    /// Files removed from a scan result, as scan generation and node id.
    /// A new scan has a new generation, so stale entries never match.
    removed: Mutex<HashSet<(u64, u32)>>,
    /// Files the large files list has shown, as scan generation and node
    /// id. Only these can be removed by id.
    listed: Mutex<HashSet<(u64, u32)>>,
}

#[derive(Default)]
struct DupesState {
    /// Incremented for every run; results of superseded runs are discarded.
    generation: u64,
    running: Option<Arc<dupes::Progress>>,
    result: Option<DupesDto>,
    /// The files of `result.groups` as the comparison read them, in the
    /// same order. Removal works on these, not on the displayed paths.
    paths: Vec<Vec<PathBuf>>,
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
    /// Incremented whenever files are taken out of the result: places in
    /// the lists of an earlier revision no longer mean the same files.
    revision: u64,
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
        // Parts of Windows, installed programs and what programs keep for
        // themselves are left out: copies there are intended and none of
        // them can be removed.
        let candidates = dupes::candidates(&borrowed, min_size, |_, _, path| {
            guard.is_none_or(|guard| !matches!(guard.check_picked(path), Err(Reason::System | Reason::Programs | Reason::AppData)))
        });
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).min(4);
        let report = dupes::find(&candidates, threads, &progress);

        let total_groups = report.groups.len();
        let reclaimable = report.groups.iter().map(|group| group.reclaimable()).sum();
        let paths: Vec<Vec<PathBuf>> = report
            .groups
            .iter()
            .take(LIST_LIMIT)
            .map(|group| group.files.iter().map(|&index| candidates[index].path.clone()).collect())
            .collect();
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
            revision: 0,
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
                slot.paths = paths;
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

/// Moves files of a scanned drive to the Recycle Bin. The files are named
/// by their ids in the scan with the given generation. Progress and result
/// arrive as for a disk cleanup.
#[tauri::command]
pub fn files_remove(
    app: AppHandle,
    state: State<'_, AppState>,
    find: State<'_, FindState>,
    cleanup: State<'_, CleanupState>,
    drive: String,
    generation: u64,
    ids: Vec<u32>,
    confirmed: Vec<String>,
) -> Result<(), String> {
    let (tree, stored_generation) = commands::stored(&state, &drive)?;
    if stored_generation != generation {
        return Err("the list belongs to an older scan".to_string());
    }
    {
        // Only what a list showed can be chosen from it.
        let listed = find.listed.lock().map_err(|e| e.to_string())?;
        if let Some(id) = ids.iter().find(|id| (**id as usize) < tree.len() && !tree.node(**id).is_dir() && !listed.contains(&(generation, **id))) {
            return Err(format!("entry {id} was not listed"));
        }
    }
    let mut seen = HashSet::new();
    let mut files: Vec<(u32, Picked)> = Vec::new();
    // Placeholders of cloud files are never removed: that would delete the
    // file in the cloud as well.
    let mut cloud_only = 0u64;
    for id in ids {
        if !seen.insert(id) {
            continue;
        }
        if id as usize >= tree.len() {
            return Err("unknown entry".to_string());
        }
        let node = tree.node(id);
        if node.is_dir() || node.is_link() {
            return Err("not a file".to_string());
        }
        if node.is_cloud_only() {
            cloud_only += 1;
            continue;
        }
        let path = tree.path(id).ok_or("unknown entry")?;
        files.push((
            id,
            Picked {
                path,
                size: node.size,
                modified: node.modified(),
            },
        ));
    }
    if files.is_empty() && cloud_only == 0 {
        return Err("nothing selected".to_string());
    }
    require_confirmation(files.iter().map(|(_, file)| file.path.as_path()), &confirmed)?;

    let progress = cleanup.claim()?;
    let worker = app.clone();
    cleanup_cmd::spawn_removal(app, "large", progress, move |guard, progress| {
        let mut item = ItemResult::new("large", "", "", "recycle");
        progress.begin(&item);
        item.refuse(cloud_only);
        let mut cancelled = false;
        let mut gone = Vec::new();
        for (id, file) in &files {
            let outcome = pick::recycle(file, guard, progress);
            if outcome.removed_files == 1 {
                gone.push((generation, *id));
                item.name_removed(&file.path);
            }
            cancelled = outcome.cancelled;
            item.add(outcome);
            if cancelled {
                break;
            }
        }
        if let Ok(mut removed) = worker.state::<FindState>().removed.lock() {
            removed.extend(gone);
        }
        Finished { items: vec![item], cancelled }
    })
}

/// Files in synchronized folders and documents are only removed when the
/// request says that the user confirmed that kind of file separately. The
/// user interface asks; this makes sure it did.
fn require_confirmation<'a>(paths: impl Iterator<Item = &'a Path>, confirmed: &[String]) -> Result<(), String> {
    let guard = cleanup_cmd::guard()?;
    let has = |kind: &str| confirmed.iter().any(|name| name == kind);
    for path in paths {
        let caution = pick::caution(path, &guard);
        if caution.synced && !has("synced") {
            return Err("synchronized files were not confirmed".to_string());
        }
        if caution.document && !has("documents") {
            return Err("documents were not confirmed".to_string());
        }
    }
    Ok(())
}

/// Copies chosen in one group of duplicates: the group by its index in the
/// result, the copies by their index in the group.
#[derive(Deserialize)]
pub struct CopyPick {
    group: usize,
    files: Vec<usize>,
}

/// Moves chosen copies of duplicate files to the Recycle Bin. The choice
/// refers to the result with the given generation and revision. A group
/// never loses all of its copies. Progress and result arrive as for a disk cleanup; the
/// stored result no longer lists what was removed.
#[tauri::command]
pub fn dupes_remove(app: AppHandle, find: State<'_, FindState>, cleanup: State<'_, CleanupState>, generation: u64, revision: u64, picks: Vec<CopyPick>, confirmed: Vec<String>) -> Result<(), String> {
    let mut work: Vec<(usize, Vec<Picked>, Vec<usize>)> = Vec::new();
    {
        let slot = find.dupes.lock().map_err(|e| e.to_string())?;
        let result = slot
            .result
            .as_ref()
            .filter(|result| result.generation == generation && result.revision == revision)
            .ok_or("the list belongs to an older comparison")?;
        let mut seen = HashSet::new();
        for pick in &picks {
            let (Some(group), Some(paths)) = (result.groups.get(pick.group), slot.paths.get(pick.group)) else {
                return Err("unknown group".to_string());
            };
            if !seen.insert(pick.group) || group.files.len() != paths.len() {
                return Err("unknown group".to_string());
            }
            let mut chosen = pick.files.clone();
            chosen.sort_unstable();
            chosen.dedup();
            if chosen.iter().any(|&index| index >= paths.len()) {
                return Err("unknown file".to_string());
            }
            if chosen.len() >= paths.len() {
                return Err("a group must keep one copy".to_string());
            }
            if chosen.is_empty() {
                continue;
            }
            let files = group
                .files
                .iter()
                .zip(paths)
                .map(|(shown, path)| Picked {
                    path: path.clone(),
                    size: shown.size,
                    modified: shown.modified,
                })
                .collect();
            work.push((pick.group, files, chosen));
        }
    }
    if work.is_empty() {
        return Err("nothing selected".to_string());
    }
    require_confirmation(work.iter().flat_map(|(_, files, chosen)| chosen.iter().map(|&index| files[index].path.as_path())), &confirmed)?;

    let progress = cleanup.claim()?;
    let worker = app.clone();
    cleanup_cmd::spawn_removal(app, "dupes", progress, move |guard, progress| {
        let mut item = ItemResult::new("dupes", "", "", "recycle");
        progress.begin(&item);
        let mut cancelled = false;
        let mut gone: Vec<(usize, Vec<usize>)> = Vec::new();
        for (group, files, chosen) in &work {
            let (outcome, moved) = pick::recycle_copies(files, chosen, guard, progress);
            for &index in &moved {
                item.name_removed(&files[index].path);
            }
            if !moved.is_empty() {
                gone.push((*group, moved));
            }
            cancelled = outcome.cancelled;
            item.add(outcome);
            if cancelled {
                break;
            }
        }
        if let Ok(mut slot) = worker.state::<FindState>().dupes.lock() {
            forget_removed(&mut slot, generation, revision, gone);
        }
        Finished { items: vec![item], cancelled }
    })
}

/// Takes removed copies out of the stored result. Groups left with a single
/// file are no longer duplicates and are dropped.
fn forget_removed(slot: &mut DupesState, generation: u64, revision: u64, mut gone: Vec<(usize, Vec<usize>)>) {
    let Some(result) = slot.result.as_mut().filter(|result| result.generation == generation && result.revision == revision) else {
        return; // replaced by a newer comparison
    };
    if gone.is_empty() {
        return;
    }
    // Indices shift below; a selection made from the old lists is void.
    result.revision += 1;
    // From the back, so that earlier indices stay valid.
    gone.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    for (group_index, mut files) in gone {
        let (Some(group), Some(paths)) = (result.groups.get_mut(group_index), slot.paths.get_mut(group_index)) else {
            continue;
        };
        files.sort_unstable_by(|a, b| b.cmp(a));
        files.dedup();
        for index in files {
            if index < group.files.len() && index < paths.len() {
                group.files.remove(index);
                paths.remove(index);
                result.reclaimable = result.reclaimable.saturating_sub(group.size);
            }
        }
        group.reclaimable = group.size * (group.files.len() as u64).saturating_sub(1);
        if group.files.len() < 2 {
            result.groups.remove(group_index);
            slot.paths.remove(group_index);
            result.total_groups = result.total_groups.saturating_sub(1);
        }
    }
}
