//! Commands of the programs screen.
//!
//! The list is what Windows itself lists. The user interface names a
//! program by an id made here; nothing it sends is run. Removing a program
//! starts the uninstaller the program registered and nothing else.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use playvas_clear_core::env::Env;
use playvas_clear_core::programs::{self, Launch, Lock, NotStarted, Origin, Places, Program, Started, Uninstall};
use playvas_clear_core::process;
use playvas_clear_core::protect::Guard;
use playvas_clear_core::recommend::{self, Purpose};
use playvas_clear_core::scan::display_path;
use serde::Serialize;
use tauri::State;

/// The programs as the user interface was last shown them.
#[derive(Default)]
struct Shown {
    /// Counts up with every list, so that a request tells which one it is about.
    revision: u64,
    programs: Vec<Program>,
}

/// An uninstaller this application started.
struct Run {
    id: String,
    origin: Origin,
    key: String,
    /// The product code it is removed by, if that is registered apart from it.
    code: Option<String>,
    process: Started,
}

#[derive(Default)]
pub struct ProgramsState {
    shown: Mutex<Shown>,
    /// At most one for each program.
    runs: Mutex<Vec<Run>>,
    /// Held while an uninstaller is being started.
    starting: Mutex<()>,
}

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The key the self-test of laboratory builds works below instead of the
/// real registrations.
#[cfg(feature = "lab")]
pub(crate) const SELFTEST_KEY: &str = r"Software\PlayvasClear\SelfTest\programs";

fn places() -> Places {
    #[cfg(feature = "lab")]
    if crate::lab::sandbox_environment().is_some() {
        return Places::below(SELFTEST_KEY);
    }
    Places::windows()
}

fn id_of(program: &Program) -> String {
    let origin = match program.origin {
        Origin::Machine => "machine",
        Origin::Machine32 => "machine32",
        Origin::User => "user",
    };
    format!("{origin}/{}", program.key)
}

/// Whether removing the program reaches into a folder synchronized with
/// cloud storage.
fn is_synced(guard: &Guard, program: &Program, launch: &Launch, variable: &dyn Fn(&str) -> Option<String>) -> bool {
    // A place that is there but cannot be followed counts as synchronized.
    let reaches = |path: &Path| {
        guard.is_synced(path)
            || match std::fs::canonicalize(path) {
                Ok(real) => guard.is_synced(&real),
                Err(err) => err.kind() != std::io::ErrorKind::NotFound,
            }
    };
    reaches(Path::new(&launch.file)) || programs::location_of(program, variable).is_some_and(|path| crate::startup_cmd::local_file(&path) && reaches(&path))
}

#[derive(Serialize)]
pub struct ProgramDto {
    id: String,
    name: String,
    publisher: String,
    version: String,
    /// `YYYY-MM-DD`, if registered.
    installed: Option<String>,
    /// Bytes, as the program states it.
    size: Option<u64>,
    location: Option<String>,
    /// The folder of its uninstaller, on a local drive and outside Windows.
    /// Many programs register no location; their files are often here.
    /// Used only to tell which startup entries belong to the program.
    folder: Option<String>,
    /// What removing it runs, for display.
    command: Option<String>,
    /// `user` or `machine`.
    scope: &'static str,
    /// Lies in a folder synchronized with cloud storage.
    synced: bool,
    /// What it is for, if it is one of the programs recommended for removal:
    /// `certificate`, `keyboard`, `device` or `installer`.
    recommended: Option<&'static str>,
    /// One of its processes runs.
    running: bool,
    /// Of a kind that keeps personal data.
    personal: bool,
    /// Why it is not offered for removal: `system`, `security`, `none` or `unclear`.
    lock: Option<&'static str>,
}

#[derive(Serialize)]
pub struct ListDto {
    revision: u64,
    programs: Vec<ProgramDto>,
}

/// Whether the program is installed in a folder the user protects, or in
/// one that holds such a folder: its uninstaller would remove what the user
/// keeps. Both the recorded location and the folder of the uninstaller are
/// looked at, unless that is a part of Windows such as `msiexec`. The place
/// a program keeps its data elsewhere is not known.
fn touches_protected(guard: &Guard, program: &Program, env: &Env) -> bool {
    let variable = variable(env);
    let lower = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    let windows = variable("SystemRoot").map(|root| lower(Path::new(&root)));
    let uninstaller = programs::launch(program, &variable)
        .ok()
        .and_then(|launch| Path::new(&launch.file).parent().map(Path::to_path_buf))
        .filter(|folder| windows.as_ref().is_none_or(|root| !lower(folder).starts_with(root)));
    // A location may be registered in quotes or with spaces around it.
    let location = programs::location_of(program, &variable).map(|path| PathBuf::from(path.to_string_lossy().trim().trim_matches('"').trim()));
    location.into_iter().chain(uninstaller).any(|folder| {
        guard.touches_user_protected(&folder) || std::fs::canonicalize(&folder).is_ok_and(|real| guard.touches_user_protected(&real))
    })
}

/// Whether a folder lies outside the Windows folder; `false` if that is not known.
fn outside_windows(folder: &Path, env: &Env) -> bool {
    let lower = |path: &Path| path.to_string_lossy().to_lowercase();
    variable(env)("SystemRoot").is_some_and(|root| !lower(folder).starts_with(&lower(Path::new(&root))))
}

fn variable(env: &Env) -> impl Fn(&str) -> Option<String> + '_ {
    |name| env.get(name).map(str::to_string)
}

/// The installed programs. Read-only. Rejects if nothing could be read,
/// which is not the same as nothing being installed.
#[tauri::command(async)]
pub fn programs_list(state: State<'_, ProgramsState>) -> Result<ListDto, String> {
    let env = crate::cleanup_cmd::environment();
    let guard = crate::cleanup_cmd::guard()?;
    let listed = programs::list(&crate::startup_cmd::registry(), &places())?;
    if listed.is_empty() {
        return Err("unread".to_string());
    }
    let processes = process::running_names().unwrap_or_default();
    let dtos: Vec<ProgramDto> = listed
        .iter()
        .map(|program| {
            let launch = programs::launch(program, &variable(&env));
            ProgramDto {
                id: id_of(program),
                recommended: recommend::item_of(program).map(|item| match item.purpose {
                    Purpose::Certificate => "certificate",
                    Purpose::Keyboard => "keyboard",
                    Purpose::Device => "device",
                    Purpose::Installer => "installer",
                }),
                running: recommend::item_of(program).is_some_and(|item| processes.iter().any(|name| item.processes.iter().any(|known| known.eq_ignore_ascii_case(name)))),
                personal: programs::keeps_personal_data(program, &variable(&env)),
                synced: launch.as_ref().is_ok_and(|launch| is_synced(&guard, program, launch, &variable(&env))),
                command: launch.as_ref().ok().map(Launch::shown),
                folder: launch
                    .as_ref()
                    .ok()
                    .and_then(|launch| Path::new(&launch.file).parent().map(Path::to_path_buf))
                    .filter(|folder| crate::startup_cmd::local_file(folder) && outside_windows(folder, &env))
                    .map(|folder| display_path(&folder)),
                lock: match launch {
                    Err(lock) => Some(match lock {
                        Lock::System => "system",
                        Lock::Security => "security",
                        Lock::NoUninstaller => "none",
                        Lock::Unclear => "unclear",
                    }),
                    Ok(_) if touches_protected(&guard, program, &env) => Some("protected"),
                    Ok(_) => None,
                },
                installed: program.installed.map(|(year, month, day)| format!("{year:04}-{month:02}-{day:02}")),
                size: program.size,
                // Only a folder on a local drive is opened from the list.
                location: programs::location_of(program, &variable(&env)).filter(|path| crate::startup_cmd::local_file(path)).map(|path| display_path(&path)),
                scope: if program.origin == Origin::User { "user" } else { "machine" },
                name: program.name.clone(),
                publisher: program.publisher.clone(),
                version: program.version.clone(),
            }
        })
        .collect();
    let mut shown = held(&state.shown);
    shown.revision += 1;
    shown.programs = listed;
    Ok(ListDto {
        revision: shown.revision,
        programs: dtos,
    })
}

/// Starts the uninstaller of the program with the given id of the list with
/// the given revision. Returns once it is started, or rejects with a short
/// code and starts nothing.
#[tauri::command(async)]
pub fn programs_uninstall(state: State<'_, ProgramsState>, revision: u64, id: String, confirmed: Vec<String>) -> Result<(), String> {
    // A self-test that shows the real programs never runs an uninstaller.
    #[cfg(feature = "lab")]
    if crate::lab::selftest_config().is_some() && crate::lab::sandbox_environment().is_none() {
        return Err("locked".to_string());
    }
    let _starting = state.starting.try_lock().map_err(|_| "busy")?;
    let shown = {
        let shown = held(&state.shown);
        // What was confirmed is what that list showed, not a later one.
        if shown.revision != revision {
            return Err("changed".to_string());
        }
        shown.programs.iter().find(|program| id_of(program) == id).cloned().ok_or("missing")?
    };
    if held(&state.runs).iter().any(|run| run.id == id && run.process.is_running()) {
        return Err("busy".to_string());
    }
    // The registration as it is right now. If it is not what the
    // confirmation showed, something else would be run than was agreed to.
    let now = programs::find(&crate::startup_cmd::registry(), &places(), shown.origin, &shown.key).ok_or("missing")?;
    if now != shown {
        return Err("changed".to_string());
    }
    let env = crate::cleanup_cmd::environment();
    let launch = programs::launch(&now, &variable(&env)).map_err(|_| "locked")?;
    let guard = crate::cleanup_cmd::guard()?;
    if touches_protected(&guard, &now, &env) {
        return Err("locked".to_string());
    }
    if is_synced(&guard, &now, &launch, &variable(&env)) && !confirmed.iter().any(|kind| kind == "synced") {
        return Err("unconfirmed".to_string());
    }
    if programs::keeps_personal_data(&now, &variable(&env)) && !confirmed.iter().any(|kind| kind == "personal") {
        return Err("unconfirmed".to_string());
    }
    let windows = matches!(now.uninstall, Some(Uninstall::Installer(_) | Uninstall::Nvidia(..)));
    let process = programs::start(&launch, windows, recommend::item_of(&now).is_some(), &variable(&env)).map_err(|why| match why {
        NotStarted::File => "file".to_string(),
        NotStarted::Declined => "declined".to_string(),
        NotStarted::Failed(why) => format!("failed: {why}"),
    })?;
    // The uninstaller is the program's own and may still be cancelled in
    // it; what is written down is that it was started.
    crate::revert_cmd::note_alone("uninstall", |entry| crate::revert_cmd::name(entry, &now.name));
    let mut runs = held(&state.runs);
    runs.retain(|run| run.id != id);
    runs.push(Run {
        id,
        origin: now.origin,
        code: match now.uninstall {
            Some(Uninstall::Installer(code)) if code != now.key => Some(code),
            _ => None,
        },
        key: now.key,
        process,
    });
    Ok(())
}

/// Whether a program whose uninstaller was started is no longer registered.
#[tauri::command(async)]
pub fn programs_gone(state: State<'_, ProgramsState>, id: String) -> Result<bool, String> {
    let (origin, key, code) = held(&state.runs).iter().find(|run| run.id == id).map(|run| (run.origin, run.key.clone(), run.code.clone())).ok_or("missing")?;
    let gone = |key: &str| programs::is_gone(&crate::startup_cmd::registry(), &places(), origin, key);
    // With the product gone, the entry beside it is only a remnant.
    Ok(gone(&key)? || code.is_some_and(|code| gone(&code).unwrap_or(false)))
}
