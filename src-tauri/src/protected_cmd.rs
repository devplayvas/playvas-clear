//! The folders the user protects: listing, adding, removing.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use playvas_clear_core::protected::{self, Refusal};
use playvas_clear_core::scan::display_path;
use playvas_clear_core::window;
use serde::Serialize;
use tauri::{State, WebviewWindow};

use crate::commands::{self, AppState};

/// Held while the list is read, changed and written, so that two changes
/// cannot undo each other.
static CHANGING: Mutex<()> = Mutex::new(());

#[derive(Serialize)]
pub struct FolderDto {
    path: String,
    /// The folder is there now; a folder on a drive that is not connected
    /// stays on the list.
    present: bool,
}

#[derive(Serialize)]
pub struct ProtectedDto {
    /// False when the list could not be read; nothing is removed then.
    readable: bool,
    folders: Vec<FolderDto>,
}

fn shown(folders: &[PathBuf]) -> ProtectedDto {
    ProtectedDto {
        readable: true,
        folders: folders.iter().map(|folder| FolderDto { path: display_path(folder), present: folder.is_dir() }).collect(),
    }
}

fn dir() -> Result<PathBuf, String> {
    crate::data::dir().ok_or_else(|| "failed".to_string())
}

#[tauri::command(async)]
pub fn protected_list() -> ProtectedDto {
    match crate::data::protected() {
        Ok(folders) => shown(&folders),
        Err(_) => ProtectedDto { readable: false, folders: Vec::new() },
    }
}

/// Changes the list and has every screen judge entries anew.
fn change(state: &State<'_, AppState>, edit: impl FnOnce(&mut Vec<PathBuf>) -> Result<(), String>) -> Result<ProtectedDto, String> {
    let _changing = CHANGING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let dir = dir()?;
    // A list that cannot be read is not replaced: it may hold folders that
    // would silently lose their protection.
    let mut folders = protected::read(&dir).map_err(|_| "unreadable".to_string())?;
    edit(&mut folders)?;
    protected::write(&dir, &folders).map_err(|_| "failed".to_string())?;
    commands::forget_advisor(state);
    Ok(shown(&folders))
}

/// Adds a folder that exists now.
#[tauri::command(async)]
pub fn protected_add(state: State<'_, AppState>, path: String) -> Result<ProtectedDto, String> {
    let path = PathBuf::from(path);
    if !path.is_dir() {
        return Err("missing".to_string());
    }
    change(&state, |folders| match protected::add(folders, &path) {
        Ok(()) => Ok(()),
        Err(Refusal::Listed) => Err("listed".to_string()),
        Err(Refusal::Invalid) => Err("invalid".to_string()),
    })
}

#[tauri::command(async)]
pub fn protected_remove(state: State<'_, AppState>, path: String) -> Result<ProtectedDto, String> {
    change(&state, |folders| if protected::remove(folders, Path::new(&path)) { Ok(()) } else { Err("missing".to_string()) })
}

/// Asks for a folder with the dialog of Windows. `None` if none was chosen.
#[tauri::command(async)]
pub fn protected_pick(window: WebviewWindow) -> Option<String> {
    window::pick_folder(crate::data::handle(&window)).map(|path| display_path(&path))
}

/// Whether each of the files may not be removed, as the lists judge files
/// picked from them. Used to show a change of the protected folders in a
/// list that was made before it.
#[tauri::command(async)]
pub fn files_protected(paths: Vec<String>) -> Result<Vec<[bool; 2]>, String> {
    let guard = crate::cleanup_cmd::guard()?;
    Ok(paths
        .iter()
        .map(|path| {
            let verdict = guard.check_picked(Path::new(path));
            [verdict.is_err(), verdict == Err(playvas_clear_core::protect::Reason::UserProtected)]
        })
        .collect())
}
