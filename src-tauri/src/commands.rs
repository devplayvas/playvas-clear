//! Commands of the disk usage screen. All of them are read-only.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use playvas_clear_core::advice::{self, Known, Verdict};
use playvas_clear_core::cleanup::{self, Level, Rule};
use playvas_clear_core::drives as core_drives;
use playvas_clear_core::protect::{Guard, Reason};
use playvas_clear_core::insight::{self, Growth, Snapshot};
use playvas_clear_core::scan::{self, NO_PARENT, Progress, Tree, display_path};
use playvas_clear_core::treemap::{self, OTHER};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Default)]
pub struct AppState {
    scan: Mutex<ScanState>,
    /// What is needed to judge entries; rebuilt after every scan.
    advisor: Mutex<Option<Arc<Advisor>>>,
}

/// The protected list and the cleanup rules, prepared for judging entries.
pub(crate) struct Advisor {
    pub(crate) guard: Guard,
    /// The folders the user protected when it was made.
    protected: Vec<PathBuf>,
    profile: Option<PathBuf>,
    rules: Vec<Rule>,
    /// Directories cleanup rules cover: path, rule index, and whether the
    /// rule covers the directory as a whole.
    roots: Vec<(PathBuf, usize, bool)>,
}

impl Advisor {
    fn new(protected: Vec<PathBuf>) -> Option<Advisor> {
        let env = crate::cleanup_cmd::environment();
        let guard = crate::cleanup_cmd::guard_for(&protected).ok()?;
        let rules = cleanup::builtin_rules();
        let roots = cleanup::roots(&rules, &env, &guard)
            .into_iter()
            .map(|(root, rule)| (root, rule, rules[rule].min_age_days == 0 && rules[rule].recursive))
            .collect();
        Some(Advisor {
            guard,
            protected,
            profile: env.path("USERPROFILE"),
            rules,
            roots,
        })
    }
}

/// Drops what judges entries, so that the next question builds it anew
/// with the folders the user protects now.
pub(crate) fn forget_advisor(state: &State<'_, AppState>) {
    if let Ok(mut slot) = state.advisor.lock() {
        *slot = None;
    }
}

/// What judges entries. The list of protected folders is read every time:
/// if it was changed from outside it is made anew, and if it cannot be read
/// there is none, so that nothing is moved or removed.
pub(crate) fn advisor(state: &State<'_, AppState>) -> Option<Arc<Advisor>> {
    let protected = crate::data::protected().ok()?;
    let mut slot = state.advisor.lock().ok()?;
    if slot.as_ref().is_none_or(|advisor| advisor.protected != protected) {
        *slot = Advisor::new(protected).map(Arc::new);
    }
    slot.clone()
}

#[derive(Serialize)]
pub struct AdviceDto {
    /// `protected`, `cleanable`, `partly`, `personal` or `unknown`.
    level: &'static str,
    /// Why the entry is protected.
    reason: Option<&'static str>,
    /// Name of the cleanup rule covering the entry.
    rule: Option<NameDto>,
    /// A well-known entry, such as the page file.
    known: Option<&'static str>,
}

#[derive(Clone, Serialize)]
pub struct NameDto {
    ko: String,
    en: String,
}

fn advise(advisor: Option<&Advisor>, path: &std::path::Path) -> AdviceDto {
    let known = advice::known(path).map(|known| match known {
        Known::PageFile => "page_file",
        Known::HibernationFile => "hibernation",
        Known::ComponentStore => "component_store",
        Known::WindowsInstallerCache => "installer_cache",
        Known::PreviousWindows => "previous_windows",
        Known::RestorePoints => "restore_points",
        Known::RecycleBin => "recycle_bin",
        Known::LinuxDisk => "linux_disk",
        Known::SteamGames => "steam_games",
        Known::DriverStore => "driver_store",
    });
    let Some(advisor) = advisor else {
        return AdviceDto { level: "unknown", reason: None, rule: None, known };
    };
    let name = |rule: usize| NameDto {
        ko: advisor.rules[rule].name.ko.clone(),
        en: advisor.rules[rule].name.en.clone(),
    };
    match advice::judge(path, &advisor.guard, advisor.profile.as_deref(), &advisor.roots) {
        Verdict::Cleanable(rule) => AdviceDto { level: "cleanable", reason: None, rule: Some(name(rule)), known },
        Verdict::PartlyCleanable(rule) => AdviceDto { level: "partly", reason: None, rule: Some(name(rule)), known },
        Verdict::Personal => AdviceDto { level: "personal", reason: None, rule: None, known },
        Verdict::Unknown => AdviceDto { level: "unknown", reason: None, rule: None, known },
        // Synchronized folders hold personal files that can be removed from
        // the lists after a separate confirmation, unless something else
        // protects the entry.
        Verdict::Protected(Reason::CloudSync) if advisor.guard.check_picked(path).is_ok() => AdviceDto { level: "personal", reason: Some("cloud"), rule: None, known },
        Verdict::Protected(reason) => AdviceDto {
            level: "protected",
            reason: Some(match advisor.guard.check_picked(path).err().filter(|_| reason == Reason::CloudSync).unwrap_or(reason) {
                Reason::System => "system",
                Reason::Programs => "programs",
                Reason::UserFolder => "user_folder",
                Reason::CloudSync => "cloud",
                Reason::Credentials => "credentials",
                Reason::DataStore => "data_store",
                Reason::AppData => "app_data",
                Reason::UserProtected => "user_protected",
                Reason::DriveRoot => "drive_root",
                Reason::Network => "network",
                Reason::InvalidPath | Reason::OutsideCleanupArea => "system",
            }),
            rule: None,
            known,
        },
    }
}

#[derive(Serialize)]
pub struct CleanableDto {
    id: u32,
    /// Id of the cleanup rule that covers the folder.
    rule: String,
    name: NameDto,
    path: String,
    size: u64,
    files: u32,
    /// `safe` or `review`.
    level: &'static str,
    /// The rule covers the folder as a whole, not only its older files.
    whole: bool,
}

/// The folders cleanup rules cover at or below directory `within` of a
/// scanned drive, largest first. A covered folder that contains `within`
/// is listed too, since everything shown then belongs to it.
#[tauri::command]
pub fn cleanable(state: State<'_, AppState>, drive: String, within: u32) -> Result<Vec<CleanableDto>, String> {
    let tree = stored_tree(&state, &drive)?;
    if within as usize >= tree.len() {
        return Err("unknown entry".to_string());
    }
    // Whether `inner` is `outer` or lies below it.
    let below = |inner: u32, outer: u32| {
        let mut cursor = inner;
        loop {
            if cursor == outer {
                return true;
            }
            let parent = tree.node(cursor).parent;
            if parent == NO_PARENT {
                return false;
            }
            cursor = parent;
        }
    };
    let Some(advisor) = advisor(&state) else { return Ok(Vec::new()) };
    let mut found: Vec<CleanableDto> = advisor
        .roots
        .iter()
        .filter_map(|(root, rule, whole)| {
            let id = advice::locate(&tree, root)?;
            let node = tree.node(id);
            (node.size > 0 && (below(id, within) || below(within, id))).then(|| CleanableDto {
                id,
                rule: advisor.rules[*rule].id.clone(),
                name: NameDto {
                    ko: advisor.rules[*rule].name.ko.clone(),
                    en: advisor.rules[*rule].name.en.clone(),
                },
                path: display_path(root),
                size: node.size,
                files: node.files,
                level: if advisor.rules[*rule].level == Level::Safe { "safe" } else { "review" },
                whole: *whole,
            })
        })
        .collect();
    found.sort_by(|a, b| b.size.cmp(&a.size).then(a.id.cmp(&b.id)));
    Ok(found)
}

#[derive(Default)]
struct ScanState {
    /// Incremented for every scan; results of superseded scans are discarded.
    generation: u64,
    running: Option<Arc<Progress>>,
    /// The latest result of every scanned location, so that switching
    /// between drives does not lose what has been scanned.
    results: HashMap<String, Stored>,
}

struct Stored {
    tree: Arc<Tree>,
    summary: DoneEvent,
    /// What grew since the previous scan of the same location.
    growth: Vec<Growth>,
    /// When that previous scan finished, if there was one.
    previous_at: Option<u64>,
}

const MIB: u64 = 1 << 20;

/// File in which the summary of the latest scan of a location is kept.
fn snapshot_file(app: &AppHandle, drive: &str) -> Option<PathBuf> {
    let dir = app.path().app_data_dir().ok()?.join("scans");
    std::fs::create_dir_all(&dir).ok()?;
    let name: String = location_key(drive).chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    (!name.is_empty()).then(|| dir.join(format!("{name}.json")))
}

/// Key under which the result for a scan location is stored.
fn location_key(location: &str) -> String {
    location.trim_end_matches(['\\', '/']).to_uppercase()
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
    drive: String,
    files: u64,
    dirs: u64,
    bytes: u64,
    seconds: f64,
}

#[derive(Clone, Serialize)]
pub struct DoneEvent {
    generation: u64,
    /// The location as it was requested, e.g. `C:\`.
    drive: String,
    ok: bool,
    cancelled: bool,
    /// The scanned location in display form.
    root: String,
    files: u64,
    dirs: u64,
    bytes: u64,
    cloud_only_bytes: u64,
    errors: u64,
    kind_bytes: Vec<u64>,
    seconds: f64,
    /// Milliseconds since the Unix epoch at which the scan finished.
    finished_at: u64,
}

/// Starts a scan in the background and returns its generation number.
/// Progress arrives as `scan-progress` events, the result as `scan-done`.
/// A scan that is still running is cancelled first.
#[tauri::command]
pub fn scan_start(app: AppHandle, state: State<'_, AppState>, drive: String) -> Result<u64, String> {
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

    let started = Instant::now();
    let finished = Arc::new(AtomicBool::new(false));
    let ticker = {
        let (app, progress, finished, drive) = (app.clone(), progress.clone(), finished.clone(), drive.clone());
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(100));
                if finished.load(Ordering::Relaxed) {
                    break;
                }
                let _ = app.emit(
                    "scan-progress",
                    ProgressEvent {
                        generation,
                        drive: drive.clone(),
                        files: progress.files.load(Ordering::Relaxed),
                        dirs: progress.dirs.load(Ordering::Relaxed),
                        bytes: progress.bytes.load(Ordering::Relaxed),
                        seconds: started.elapsed().as_secs_f64(),
                    },
                );
            }
        })
    };

    std::thread::spawn(move || {
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
        let result = scan::scan(&PathBuf::from(&drive), threads, &progress);
        // The progress thread must have stopped before the result is
        // announced: a progress event arriving after `scan-done` would make
        // the user interface believe that the scan is still running.
        finished.store(true, Ordering::Relaxed);
        let _ = ticker.join();
        let mut event = DoneEvent {
            generation,
            drive: drive.clone(),
            ok: false,
            cancelled: false,
            root: drive.clone(),
            files: 0,
            dirs: 0,
            bytes: 0,
            cloud_only_bytes: 0,
            errors: 0,
            kind_bytes: Vec::new(),
            seconds: started.elapsed().as_secs_f64(),
            finished_at: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64),
        };
        let state = app.state::<AppState>();
        let Ok(mut guard) = state.scan.lock() else { return };
        if guard.generation != generation {
            return; // superseded by a newer scan
        }
        guard.running = None;
        if let Ok(tree) = result {
            let stats = tree.stats;
            event.ok = true;
            event.cancelled = stats.cancelled;
            event.root = display_path(tree.root_path());
            event.files = stats.files;
            event.dirs = stats.dirs;
            event.bytes = stats.bytes;
            event.cloud_only_bytes = stats.cloud_only_bytes;
            event.errors = stats.errors;
            event.kind_bytes = stats.kind_bytes.to_vec();
            // Compare with the previous scan of this location, then keep
            // the summary of this one for the next comparison. A cancelled
            // scan is incomplete and is neither compared nor kept.
            let (mut growth, mut previous_at) = (Vec::new(), None);
            if !stats.cancelled {
                let taken = insight::snapshot(&tree, event.finished_at, 5, 20 * MIB, 4_000);
                if let Some(path) = snapshot_file(&app, &drive) {
                    let previous = std::fs::read_to_string(&path).ok().and_then(|text| serde_json::from_str::<Snapshot>(&text).ok());
                    if let Some(previous) = previous {
                        growth = insight::growth(&previous, &taken, 50 * MIB, 8);
                        previous_at = Some(previous.finished_at);
                    }
                    if let Ok(text) = serde_json::to_string(&taken) {
                        let _ = std::fs::write(&path, text);
                    }
                }
            }
            guard.results.insert(
                location_key(&drive),
                Stored {
                    tree: Arc::new(tree),
                    summary: event.clone(),
                    growth,
                    previous_at,
                },
            );
        }
        drop(guard);
        // Cleanup locations may have appeared or gone; judge afresh.
        if let Ok(mut slot) = app.state::<AppState>().advisor.lock() {
            *slot = None;
        }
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

/// Summaries of all stored scan results.
#[tauri::command]
pub fn results(state: State<'_, AppState>) -> Result<Vec<DoneEvent>, String> {
    let scan = state.scan.lock().map_err(|e| e.to_string())?;
    Ok(scan.results.values().map(|stored| stored.summary.clone()).collect())
}

#[derive(Serialize)]
pub struct TopFolderDto {
    id: u32,
    /// Path relative to the scanned location, parts joined with `\`.
    path: String,
    size: u64,
    kind: u8,
}

#[derive(Serialize)]
pub struct GrowthDto {
    path: String,
    before: u64,
    after: u64,
}

#[derive(Serialize)]
pub struct OverviewDto {
    top: Vec<TopFolderDto>,
    growth: Vec<GrowthDto>,
    /// When the scan this one was compared with finished, if any.
    previous_at: Option<u64>,
}

/// The folders that matter most in a scanned location and what grew since
/// its previous scan.
#[tauri::command]
pub fn overview(state: State<'_, AppState>, drive: String) -> Result<OverviewDto, String> {
    let scan = state.scan.lock().map_err(|e| e.to_string())?;
    let stored = scan.results.get(&location_key(&drive)).ok_or("no scan result")?;
    let tree = &stored.tree;
    Ok(OverviewDto {
        top: insight::top_folders(tree, 6)
            .into_iter()
            .map(|id| TopFolderDto {
                id,
                path: insight::relative_path(tree, id).replace('/', "\\"),
                size: tree.node(id).size,
                kind: tree.node(id).kind() as u8,
            })
            .collect(),
        growth: stored
            .growth
            .iter()
            .map(|item| GrowthDto {
                path: item.path.replace('/', "\\"),
                before: item.before,
                after: item.after,
            })
            .collect(),
        previous_at: stored.previous_at,
    })
}

/// Takes files removed after a scan out of the stored results, so that the
/// map and the sizes show what is left. Returns the locations that changed.
pub(crate) fn forget_removed(state: &AppState, paths: &[PathBuf]) -> Vec<String> {
    let Ok(mut scan) = state.scan.lock() else { return Vec::new() };
    let mut changed = Vec::new();
    for stored in scan.results.values_mut() {
        // Looked up first, so that a result shared with a running task is
        // only copied when it really changes.
        if stored.tree.files_of(paths).is_empty() {
            continue;
        }
        let tree = Arc::make_mut(&mut stored.tree);
        tree.forget(paths);
        let summary = &mut stored.summary;
        summary.files = tree.stats.files;
        summary.bytes = tree.stats.bytes;
        summary.kind_bytes = tree.stats.kind_bytes.to_vec();
        changed.push(summary.drive.clone());
    }
    changed
}

pub(crate) fn stored_tree(state: &State<'_, AppState>, drive: &str) -> Result<Arc<Tree>, String> {
    let scan = state.scan.lock().map_err(|e| e.to_string())?;
    scan.results
        .get(&location_key(drive))
        .map(|stored| stored.tree.clone())
        .ok_or_else(|| "no scan result".to_string())
}

/// The stored tree of a scanned location and the generation of its scan.
pub(crate) fn stored(state: &State<'_, AppState>, drive: &str) -> Result<(Arc<Tree>, u64), String> {
    let scan = state.scan.lock().map_err(|e| e.to_string())?;
    scan.results
        .get(&location_key(drive))
        .map(|stored| (stored.tree.clone(), stored.summary.generation))
        .ok_or_else(|| "no scan result".to_string())
}

pub(crate) fn name_of(tree: &Tree, id: u32) -> String {
    tree.name(id).to_string_lossy().into_owned()
}

#[derive(Serialize)]
pub struct TileDto {
    /// Node id; -1 for the tile that merges entries too small to draw.
    id: i64,
    /// Id of the tile this tile lies in; the layout root for top-level tiles.
    parent: u32,
    /// The directory whose contents the tile shows; differs from `id` when a
    /// chain of single directories is shown as one tile.
    enter: i64,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    depth: u16,
    size: u64,
    /// Display name; the names of a collapsed chain joined together.
    name: String,
    dir: bool,
    kind: u8,
    unreadable: bool,
    /// Seconds since the Unix epoch; for a folder the latest time below it.
    modified: u32,
}

/// Treemap of directory `root` for a drawing area of the given size.
#[tauri::command]
pub fn treemap(state: State<'_, AppState>, drive: String, root: u32, width: f32, height: f32) -> Result<Vec<TileDto>, String> {
    let tree = stored_tree(&state, &drive)?;
    let options = treemap::Options {
        min_side: 4.0,
        header: 20.0,
        padding: 2.0,
        max_depth: 3,
        deep_side: 110.0,
        max_tiles: 20_000,
        collapse_chains: true,
    };
    Ok(treemap::layout(&tree, root, width, height, &options)
        .into_iter()
        .map(|tile| {
            if tile.id == OTHER {
                return TileDto {
                    id: -1,
                    parent: tile.parent,
                    enter: -1,
                    x: tile.x,
                    y: tile.y,
                    w: tile.w,
                    h: tile.h,
                    depth: tile.depth,
                    size: tile.size,
                    name: String::new(),
                    dir: false,
                    kind: tree.node(tile.parent).kind() as u8,
                    unreadable: false,
                    modified: 0,
                };
            }
            // Names and state along a collapsed chain, from `id` to `enter`.
            let mut chain = vec![tile.enter];
            while *chain.last().unwrap() != tile.id {
                chain.push(tree.node(*chain.last().unwrap()).parent);
            }
            chain.reverse();
            let node = tree.node(tile.id);
            TileDto {
                id: tile.id as i64,
                parent: tile.parent,
                enter: tile.enter as i64,
                x: tile.x,
                y: tile.y,
                w: tile.w,
                h: tile.h,
                depth: tile.depth,
                size: tile.size,
                name: chain.iter().map(|&id| name_of(&tree, id)).collect::<Vec<_>>().join(" › "),
                dir: node.is_dir(),
                kind: node.kind() as u8,
                unreadable: chain.iter().any(|&id| tree.node(id).is_unreadable()),
                modified: node.modified(),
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
    /// The entry itself could not be read.
    unreadable: bool,
    /// Something below the entry could not be read.
    partial: bool,
    kind: u8,
    modified: u32,
}

fn entry(tree: &Tree, id: u32) -> EntryDto {
    let node = tree.node(id);
    EntryDto {
        id,
        name: name_of(tree, id),
        size: node.size,
        files: node.files,
        dir: node.is_dir(),
        link: node.is_link(),
        cloud_only: node.is_cloud_only(),
        unreadable: node.is_unreadable(),
        partial: node.is_incomplete() && !node.is_unreadable(),
        kind: node.kind() as u8,
        modified: node.modified(),
    }
}

#[derive(Serialize)]
pub struct ChildrenDto {
    /// Name and size of the directory whose children these are.
    name: String,
    size: u64,
    total: usize,
    entries: Vec<EntryDto>,
}

/// The largest `limit` children of a directory, largest first.
#[tauri::command]
pub fn children(state: State<'_, AppState>, drive: String, id: u32, limit: usize) -> Result<ChildrenDto, String> {
    let tree = stored_tree(&state, &drive)?;
    if id as usize >= tree.len() {
        return Err("unknown entry".to_string());
    }
    // What was removed after the scan is no longer listed.
    let mut ids: Vec<u32> = tree.children(id).iter().copied().filter(|&child| !tree.node(child).is_removed()).collect();
    ids.sort_unstable_by(|a, b| tree.node(*b).size.cmp(&tree.node(*a).size).then(a.cmp(b)));
    Ok(ChildrenDto {
        name: if id == 0 { display_path(tree.root_path()) } else { name_of(&tree, id) },
        size: tree.node(id).size,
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
    advice: AdviceDto,
    path: String,
    /// The chain of directories from the scan root down to this entry.
    crumbs: Vec<CrumbDto>,
}

#[tauri::command]
pub fn node(state: State<'_, AppState>, drive: String, id: u32) -> Result<NodeDto, String> {
    let tree = stored_tree(&state, &drive)?;
    let path = tree.path(id).ok_or_else(|| "unknown entry".to_string())?;
    let mut crumbs = Vec::new();
    let mut cursor = id;
    loop {
        let name = if cursor == 0 { display_path(tree.root_path()) } else { name_of(&tree, cursor) };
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
        advice: advise(advisor(&state).as_deref(), &path),
        path: display_path(&path),
        crumbs,
    })
}
