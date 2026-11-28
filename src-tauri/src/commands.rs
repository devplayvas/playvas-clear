//! Commands the user interface can invoke. All of them are read-only.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use playvas_clear_core::kind::Kind;
use playvas_clear_core::scan::{self, Progress, Tree, display_path};
use playvas_clear_core::treemap::{self, OTHER};
use playvas_clear_core::{drives as core_drives, scan::NO_PARENT};
use serde::Serialize;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, State};

#[derive(Default)]
pub struct AppState {
    scan: Mutex<ScanState>,
}

#[derive(Default)]
struct ScanState {
    /// Incremented for every scan; results of older scans are discarded.
    generation: u64,
    running: Option<Arc<Progress>>,
    tree: Option<Arc<Tree>>,
}

#[derive(Serialize)]
pub struct DriveDto {
    root: String,
    label: String,
    file_system: String,
    total_bytes: u64,
    free_bytes: u64,
    kind: &'static str,
}

#[tauri::command]
pub fn drives() -> Vec<DriveDto> {
    core_drives::list()
        .into_iter()
        .map(|drive| DriveDto {
            root: drive.root.to_string_lossy().into_owned(),
            label: drive.label,
            file_system: drive.file_system,
            total_bytes: drive.total_bytes,
            free_bytes: drive.free_bytes,
            kind: match drive.kind {
                core_drives::DriveKind::Fixed => "fixed",
                core_drives::DriveKind::Removable => "removable",
                core_drives::DriveKind::Network => "network",
                core_drives::DriveKind::Optical => "optical",
                core_drives::DriveKind::Other => "other",
            },
        })
        .collect()
}

#[derive(Clone, Serialize)]
struct ProgressEvent {
    generation: u64,
    files: u64,
    dirs: u64,
    bytes: u64,
    seconds: f64,
}

#[derive(Clone, Serialize)]
struct DoneEvent {
    generation: u64,
    ok: bool,
    cancelled: bool,
    root: String,
    files: u64,
    dirs: u64,
    bytes: u64,
    cloud_only_bytes: u64,
    errors: u64,
    seconds: f64,
}

/// Starts a scan in the background and returns its generation number.
/// Progress arrives as `scan-progress` events, the result as `scan-done`.
#[tauri::command]
pub fn scan_start(app: AppHandle, state: State<'_, AppState>, root: String) -> Result<u64, String> {
    let progress = Arc::new(Progress::default());
    let generation = {
        let mut scan = state.scan.lock().map_err(|e| e.to_string())?;
        if let Some(previous) = scan.running.take() {
            previous.cancel();
        }
        scan.generation += 1;
        scan.running = Some(progress.clone());
        scan.generation
    };

    let ticker_progress = progress.clone();
    let ticker_app = app.clone();
    let started = Instant::now();
    let finished = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let ticker_finished = finished.clone();
    std::thread::spawn(move || {
        while !ticker_finished.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
            let _ = ticker_app.emit(
                "scan-progress",
                ProgressEvent {
                    generation,
                    files: ticker_progress.files.load(Ordering::Relaxed),
                    dirs: ticker_progress.dirs.load(Ordering::Relaxed),
                    bytes: ticker_progress.bytes.load(Ordering::Relaxed),
                    seconds: started.elapsed().as_secs_f64(),
                },
            );
        }
    });

    std::thread::spawn(move || {
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
        let result = scan::scan(&PathBuf::from(&root), threads, &progress);
        finished.store(true, Ordering::Relaxed);
        let seconds = started.elapsed().as_secs_f64();
        let state = tauri::Manager::state::<AppState>(&app);
        let mut guard = match state.scan.lock() {
            Ok(guard) => guard,
            Err(_) => return,
        };
        if guard.generation != generation {
            return; // superseded by a newer scan
        }
        guard.running = None;
        let event = match result {
            Ok(tree) => {
                let stats = tree.stats;
                let shown_root = display_path(tree.root_path());
                guard.tree = Some(Arc::new(tree));
                DoneEvent {
                    generation,
                    ok: true,
                    cancelled: stats.cancelled,
                    root: shown_root,
                    files: stats.files,
                    dirs: stats.dirs,
                    bytes: stats.bytes,
                    cloud_only_bytes: stats.cloud_only_bytes,
                    errors: stats.errors,
                    seconds,
                }
            }
            Err(_) => DoneEvent {
                generation,
                ok: false,
                cancelled: false,
                root,
                files: 0,
                dirs: 0,
                bytes: 0,
                cloud_only_bytes: 0,
                errors: 0,
                seconds,
            },
        };
        drop(guard);
        let _ = app.emit("scan-done", event);
    });
    Ok(generation)
}

#[tauri::command]
pub fn scan_cancel(state: State<'_, AppState>) -> Result<(), String> {
    let scan = state.scan.lock().map_err(|e| e.to_string())?;
    if let Some(progress) = &scan.running {
        progress.cancel();
    }
    Ok(())
}

fn current_tree(state: &State<'_, AppState>) -> Result<Arc<Tree>, String> {
    let scan = state.scan.lock().map_err(|e| e.to_string())?;
    scan.tree.clone().ok_or_else(|| "no scan result".to_string())
}

fn kind_of(tree: &Tree, id: u32) -> u8 {
    Kind::of_name(tree.name(id)) as u8
}

#[derive(Serialize)]
pub struct TileDto {
    /// Node id; -1 for the tile that merges entries too small to draw.
    id: i64,
    parent: u32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    depth: u16,
    size: u64,
    name: String,
    dir: bool,
    kind: u8,
    incomplete: bool,
}

/// Treemap of directory `root` for a drawing area of the given size.
#[tauri::command]
pub fn treemap(state: State<'_, AppState>, root: u32, width: f32, height: f32) -> Result<Vec<TileDto>, String> {
    let tree = current_tree(&state)?;
    let options = treemap::Options {
        min_side: 4.0,
        header: 20.0,
        padding: 2.0,
        max_depth: 32,
        max_tiles: 20_000,
    };
    Ok(treemap::layout(&tree, root, width, height, &options)
        .into_iter()
        .map(|tile| {
            let other = tile.id == OTHER;
            let node = (!other).then(|| tree.node(tile.id));
            TileDto {
                id: if other { -1 } else { tile.id as i64 },
                parent: tile.parent,
                x: tile.x,
                y: tile.y,
                w: tile.w,
                h: tile.h,
                depth: tile.depth,
                size: tile.size,
                name: if other { String::new() } else { tree.name(tile.id).to_string_lossy().into_owned() },
                dir: node.is_some_and(|n| n.is_dir()),
                kind: if other || node.is_some_and(|n| n.is_dir()) { Kind::Other as u8 } else { kind_of(&tree, tile.id) },
                incomplete: node.is_some_and(|n| n.is_incomplete()),
            }
        })
        .collect())
}

#[derive(Serialize)]
pub struct EntryDto {
    id: u32,
    name: String,
    size: u64,
    files: u32,
    dir: bool,
    link: bool,
    cloud_only: bool,
    incomplete: bool,
    kind: u8,
}

fn entry(tree: &Tree, id: u32) -> EntryDto {
    let node = tree.node(id);
    EntryDto {
        id,
        name: tree.name(id).to_string_lossy().into_owned(),
        size: node.size,
        files: node.files,
        dir: node.is_dir(),
        link: node.is_link(),
        cloud_only: node.is_cloud_only(),
        incomplete: node.is_incomplete(),
        kind: if node.is_dir() { Kind::Other as u8 } else { kind_of(tree, id) },
    }
}

#[derive(Serialize)]
pub struct ChildrenDto {
    total: usize,
    entries: Vec<EntryDto>,
}

/// The largest `limit` children of a directory, largest first.
#[tauri::command]
pub fn children(state: State<'_, AppState>, id: u32, limit: usize) -> Result<ChildrenDto, String> {
    let tree = current_tree(&state)?;
    if id as usize >= tree.len() {
        return Err("unknown entry".to_string());
    }
    let mut ids = tree.children(id).to_vec();
    ids.sort_unstable_by(|a, b| tree.node(*b).size.cmp(&tree.node(*a).size).then(a.cmp(b)));
    Ok(ChildrenDto {
        total: ids.len(),
        entries: ids.into_iter().take(limit.min(2_000)).map(|child| entry(&tree, child)).collect(),
    })
}

#[derive(Serialize)]
pub struct CrumbDto {
    id: u32,
    name: String,
}

#[derive(Serialize)]
pub struct NodeDto {
    entry: EntryDto,
    path: String,
    /// The chain of directories from the scan root down to this entry.
    crumbs: Vec<CrumbDto>,
}

#[tauri::command]
pub fn node(state: State<'_, AppState>, id: u32) -> Result<NodeDto, String> {
    let tree = current_tree(&state)?;
    let path = tree.path(id).ok_or_else(|| "unknown entry".to_string())?;
    let mut crumbs = Vec::new();
    let mut cursor = id;
    loop {
        let name = if cursor == 0 {
            display_path(tree.root_path())
        } else {
            tree.name(cursor).to_string_lossy().into_owned()
        };
        crumbs.push(CrumbDto { id: cursor, name });
        let parent = tree.node(cursor).parent;
        if parent == NO_PARENT {
            break;
        }
        cursor = parent;
    }
    crumbs.reverse();
    Ok(NodeDto {
        entry: entry(&tree, id),
        path: display_path(&path),
        crumbs,
    })
}
