//! Commands of the optimization screen that read the computer, and the run
//! of the drive optimizer of Windows.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use playvas_clear_core::drives::{self, DriveKind};
use playvas_clear_core::health::{self, NotRun, Signature};
use playvas_clear_core::recommend::{self, Purpose};
use serde::Serialize;

#[derive(Serialize)]
pub struct MemoryDto {
    used: u64,
    total: u64,
}

#[derive(Serialize)]
pub struct DriveDto {
    /// `C`.
    letter: String,
    label: String,
    total: u64,
    free: u64,
    /// Windows is installed on it.
    system: bool,
    /// Seconds since 1970 of the last finished optimization, if Windows recorded one.
    last: Option<i64>,
}

#[derive(Serialize)]
pub struct ScanDto {
    memory: Option<MemoryDto>,
    battery: Option<bool>,
    /// Fixed drives the optimizer of Windows can work on.
    drives: Vec<DriveDto>,
    /// The record of runs could not be read.
    unread: bool,
}

/// Fixed drives with a file system the optimizer handles.
fn optimizable() -> Vec<drives::Drive> {
    drives::list()
        .into_iter()
        .filter(|drive| drive.kind == DriveKind::Fixed && matches!(drive.file_system.to_ascii_uppercase().as_str(), "NTFS" | "REFS"))
        .collect()
}

fn letter_of(drive: &drives::Drive) -> Option<char> {
    drive.root.to_string_lossy().chars().next().filter(char::is_ascii_alphabetic).map(|letter| letter.to_ascii_uppercase())
}

/// What the optimization screen shows about the computer. Read-only.
#[tauri::command(async)]
pub fn tune_scan() -> ScanDto {
    let events = health::defrag_events(400);
    let unread = events.is_err();
    let events = events.unwrap_or_default();
    let last = health::last_optimized(events.iter().map(String::as_str));
    let system = crate::cleanup_cmd::environment().get("SystemDrive").and_then(|drive| drive.chars().next()).map(|letter| letter.to_ascii_uppercase());
    let drives = optimizable()
        .iter()
        .filter_map(|drive| {
            let letter = letter_of(drive)?;
            Some(DriveDto {
                letter: letter.to_string(),
                label: drive.label.clone(),
                total: drive.total_bytes,
                free: drive.free_bytes,
                system: Some(letter) == system,
                last: last.get(&letter).copied(),
            })
        })
        .collect();
    ScanDto {
        memory: health::memory().map(|memory| MemoryDto { used: memory.used, total: memory.total }),
        battery: health::battery(),
        drives,
        unread,
    }
}

/// Held while the drive optimizer runs: it is not started twice.
static OPTIMIZING: Mutex<()> = Mutex::new(());

#[derive(Serialize)]
pub struct OptimizedDto {
    /// Letters of the drives with a finished run recorded since the start.
    done: Vec<String>,
    failed: Vec<String>,
    /// The request for administrator rights was declined; nothing ran.
    declined: bool,
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs() as i64)
}

/// Runs the drive optimizer of Windows on fixed drives, with one request for
/// administrator rights, and waits for it. Which drives it optimized is read
/// from its events afterwards.
#[tauri::command(async)]
pub fn tune_optimize(letters: Vec<String>) -> Result<OptimizedDto, String> {
    let _running = OPTIMIZING.try_lock().map_err(|_| "busy".to_string())?;
    let known: Vec<char> = optimizable().iter().filter_map(letter_of).collect();
    let mut asked: Vec<char> = Vec::new();
    for text in &letters {
        let mut chars = text.chars();
        let (Some(letter), None) = (chars.next().map(|letter| letter.to_ascii_uppercase()), chars.next()) else {
            return Err("invalid".to_string());
        };
        if !known.contains(&letter) {
            return Err("missing".to_string());
        }
        if !asked.contains(&letter) {
            asked.push(letter);
        }
    }
    if asked.is_empty() {
        return Err("invalid".to_string());
    }
    let names = |list: &[char]| list.iter().map(char::to_string).collect::<Vec<_>>();
    // A self-test never runs the optimizer on the drives of the computer.
    #[cfg(feature = "lab")]
    if crate::lab::selftest_config().is_some() {
        std::thread::sleep(Duration::from_millis(300));
        return Ok(OptimizedDto { done: names(&asked), failed: Vec::new(), declined: false });
    }
    // Event times are whole seconds.
    let started = now() - 1;
    match health::optimize_drives(&asked) {
        Err(NotRun::Declined) => return Ok(OptimizedDto { done: Vec::new(), failed: Vec::new(), declined: true }),
        Err(NotRun::Failed(_)) => return Ok(OptimizedDto { done: Vec::new(), failed: names(&asked), declined: false }),
        Ok(()) => {}
    }
    // The service of the optimizer may write its events a moment later.
    let mut done = Vec::new();
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_secs(1));
        }
        let events = health::defrag_events(400).unwrap_or_default();
        let last = health::last_optimized(events.iter().map(String::as_str));
        done = asked.iter().copied().filter(|letter| last.get(letter).is_some_and(|&time| time >= started)).collect();
        if done.len() == asked.len() {
            break;
        }
    }
    let failed: Vec<char> = asked.iter().copied().filter(|letter| !done.contains(letter)).collect();
    Ok(OptimizedDto { done: names(&done), failed: names(&failed), declined: false })
}

#[derive(Serialize)]
pub struct FileFactsDto {
    size: Option<u64>,
    /// `valid`, `unsigned` or `invalid`; `None` if the file is not there or Windows could not tell.
    signature: Option<&'static str>,
}

/// Size and signature of a program file on a local drive. Read-only.
#[tauri::command(async)]
pub fn file_facts(path: String) -> FileFactsDto {
    let path = Path::new(&path);
    let metadata = crate::startup_cmd::local_file(path).then(|| path.metadata().ok()).flatten().filter(|metadata| metadata.is_file());
    FileFactsDto {
        size: metadata.as_ref().map(|metadata| metadata.len()),
        signature: metadata.and_then(|_| match health::signature(path) {
            Signature::Valid => Some("valid"),
            Signature::Unsigned => Some("unsigned"),
            Signature::Invalid => Some("invalid"),
            Signature::Unknown => None,
        }),
    }
}

#[derive(Serialize)]
pub struct CatalogDto {
    label: &'static str,
    purpose: &'static str,
}

/// The products the recommended cleanup looks for.
#[tauri::command]
pub fn programs_catalog() -> Vec<CatalogDto> {
    recommend::catalog()
        .iter()
        .map(|item| CatalogDto {
            label: item.label,
            purpose: match item.purpose {
                Purpose::Certificate => "certificate",
                Purpose::Keyboard => "keyboard",
                Purpose::Device => "device",
                Purpose::Installer => "installer",
            },
        })
        .collect()
}
