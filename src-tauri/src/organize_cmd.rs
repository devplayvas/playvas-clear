//! Commands of the folder organizer. Every command carries out exactly one
//! request of the user; nothing is ever replaced.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use playvas_clear_core::drives as core_drives;
use playvas_clear_core::kind::Kind;
use playvas_clear_core::organize::{self, Action, Journal, OnConflict, Place, Refusal};
use playvas_clear_core::revert::Step;
use playvas_clear_core::scan::display_path;
use serde::Serialize;
use tauri::State;

use crate::commands::{self, AppState};

#[derive(Default)]
pub struct OrganizeState {
    journal: Mutex<Journal>,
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

/// The contents of a folder. Hidden and system entries are left out.
#[tauri::command]
pub fn org_list(state: State<'_, AppState>, path: String) -> Result<ListDto, String> {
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
                .filter(|item| !item.hidden)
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
                })
                .collect(),
        })
    })?
}

#[derive(Serialize)]
pub struct SummaryDto {
    moves: usize,
    renames: usize,
    folders: usize,
    steps: usize,
}

fn summary(journal: &Journal) -> SummaryDto {
    let summary = journal.summary();
    SummaryDto {
        moves: summary.moves,
        renames: summary.renames,
        folders: summary.folders,
        steps: summary.steps,
    }
}

#[derive(Serialize)]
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

#[tauri::command]
pub fn org_summary(organizer: State<'_, OrganizeState>) -> Result<SummaryDto, String> {
    Ok(summary(&*organizer.journal.lock().map_err(|e| e.to_string())?))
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
