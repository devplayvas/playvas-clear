//! What the application keeps of its own on this computer: the history, the
//! record of errors, and the size and place of its window.

use std::path::PathBuf;

use playvas_clear_core::errors;
use playvas_clear_core::window::{self, Placement};
use serde::Serialize;
use tauri::WebviewWindow;

/// Must match `windowClassname` in `tauri.conf.json`.
pub const WINDOW_CLASS: &str = "PlayvasClearWindow";
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The folder of the application. A self-test against a made-up profile
/// keeps its data there, not among the real one.
pub fn dir() -> Option<PathBuf> {
    #[cfg(feature = "lab")]
    if let Some(base) = std::env::var_os("PLAYVAS_CLEAR_SANDBOX") {
        return Some(PathBuf::from(base));
    }
    let dir = window::roaming_data()?.join("com.playvas.clear");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// The folder, if this run may write to it: a self-test on the real computer
/// only looks.
pub fn own() -> Option<PathBuf> {
    #[cfg(feature = "lab")]
    if crate::lab::selftest_config().is_some() && crate::lab::sandbox_environment().is_none() {
        return None;
    }
    dir()
}

/// The folders the user protects. An error, never an empty list, when the
/// list cannot be read: nothing would be protected then.
pub fn protected() -> Result<Vec<PathBuf>, String> {
    let dir = dir().ok_or("protected")?;
    playvas_clear_core::protected::read(&dir).map_err(|_| "protected".to_string())
}

/// Writes down what ended the application.
pub fn record_panics() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(dir) = own() {
            let _ = errors::record(&dir, VERSION, "core", &info.to_string());
        }
        usual(info);
    }));
}

/// Writes down an error of a screen.
#[tauri::command]
pub fn error_report(text: String) {
    use std::collections::HashSet;
    use std::sync::Mutex;
    static KNOWN: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    let Ok(mut known) = KNOWN.lock() else { return };
    let known = known.get_or_insert_default();
    // One that repeats is known already.
    let key: String = text.chars().take(500).collect();
    if known.len() < 50
        && !known.contains(&key)
        && let Some(dir) = own()
        && errors::record(&dir, VERSION, "screen", &text).is_ok()
    {
        known.insert(key);
    }
}

#[derive(Serialize)]
pub struct AboutDto {
    version: &'static str,
    /// Whether an error has been recorded.
    errors: bool,
}

#[tauri::command]
pub fn about() -> AboutDto {
    AboutDto { version: VERSION, errors: dir().is_some_and(|dir| errors::path(&dir).is_file()) }
}

/// Saves a list as a new file in the Downloads folder and returns where.
/// Nothing that is there already is replaced; the list goes nowhere else.
#[tauri::command]
pub fn export_csv(name: String, text: String) -> Result<String, String> {
    let folder = downloads().ok_or("missing")?;
    playvas_clear_core::export::write_new(&folder, &name, &text)
        .map(|path| path.display().to_string())
        .map_err(|error| if error.kind() == std::io::ErrorKind::InvalidInput { "invalid" } else { "failed" }.to_string())
}

/// The Downloads folder; a self-test against a made-up profile uses its own.
fn downloads() -> Option<PathBuf> {
    #[cfg(feature = "lab")]
    if let Some(base) = std::env::var_os("PLAYVAS_CLEAR_SANDBOX") {
        let folder = PathBuf::from(base).join("Downloads");
        std::fs::create_dir_all(&folder).ok()?;
        return Some(folder);
    }
    use playvas_clear_core::organize::{known_folders, Place};
    known_folders().into_iter().find(|(place, _)| *place == Place::Downloads).map(|(_, path)| path)
}

#[derive(Serialize)]
pub struct NewerDto {
    version: String,
    tag: String,
}

/// Asks GitHub whether a version newer than this one is published: the
/// version and its tag, or nothing. "lab" when this run does not ask (test
/// builds, so that a self-test reaches nothing outside the computer),
/// "failed" when there was no answer.
#[tauri::command]
pub async fn update_check() -> Result<Option<NewerDto>, String> {
    if cfg!(feature = "lab") {
        return Err("lab".into());
    }
    // At most half a minute in all, redirects and waiting for the server
    // included; a request still under way ends by its own time limits.
    let answer = tauri::async_runtime::spawn_blocking(|| {
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = send.send(playvas_clear_core::update::fetch(&format!("PlayvasClear/{VERSION}")));
        });
        receive.recv_timeout(std::time::Duration::from_secs(30)).ok().flatten()
    })
    .await
    .map_err(|_| "failed".to_string())?
    .ok_or("failed")?;
    Ok(playvas_clear_core::update::newer_in(VERSION, &answer).map(|newer| NewerDto { version: newer.version, tag: newer.tag }))
}

/// Opens the release page of a version in the browser. Only the page of a
/// plain version tag on the project's own release list can be opened.
#[tauri::command]
pub fn update_open(tag: String) -> Result<(), String> {
    let page = playvas_clear_core::update::page_of(&tag).ok_or("invalid")?;
    tauri_plugin_opener::open_url(page, None::<&str>).map_err(|_| "failed".to_string())
}

/// Shows the record of errors in File Explorer.
#[tauri::command]
pub fn error_open() -> Result<(), String> {
    let path = errors::path(&dir().ok_or("no data directory")?);
    tauri_plugin_opener::reveal_item_in_dir(path).map_err(|err| err.to_string())
}

pub(crate) fn handle(window: &WebviewWindow) -> Option<isize> {
    #[cfg(windows)]
    return window.hwnd().ok().map(|handle| handle.0 as isize);
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

/// How large the page is drawn: the layout in CSS pixels is shown at 90%.
pub const ZOOM: f64 = 0.9;

/// Where the size and place of the window are kept. The name changed in
/// 0.4.0 with the smaller default window, so that the larger size kept by
/// earlier versions is not taken over.
const PLACEMENT: &str = "placement.json";

/// Gives the window, which is still hidden, the size and place it had.
pub fn restore_window(shown: &WebviewWindow) {
    if let Some(dir) = own() {
        let _ = std::fs::remove_file(dir.join("window.json"));
    }
    let saved = own().and_then(|dir| std::fs::read(dir.join(PLACEMENT)).ok()).and_then(|text| serde_json::from_slice::<Placement>(&text).ok());
    if let (Some(saved), Some(handle)) = (saved, handle(shown))
        && window::place(handle, &saved)
        && saved.maximized
    {
        let _ = shown.maximize();
    }
}

pub fn save_window(shown: &WebviewWindow) {
    if let (Some(dir), Some(placement)) = (own(), handle(shown).and_then(window::placement))
        && let Ok(text) = serde_json::to_vec(&placement)
    {
        let _ = std::fs::write(dir.join(PLACEMENT), text);
    }
}
