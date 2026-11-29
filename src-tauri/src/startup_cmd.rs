//! Commands of the startup programs screen.
//!
//! Turning a program on or off writes the record Task Manager writes and
//! nothing else. The user interface names an entry by the id of a list the
//! core produced; the entry is looked up again, and judged again, before
//! anything is written.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;

use playvas_clear_core::env::Env;
use playvas_clear_core::scan::display_path;
use playvas_clear_core::startup::{self, Change, Entry, Key, Lock, Places, Refusal, Registry, Scope, Source, State as EntryState};
use serde::Serialize;
use tauri::State;

#[derive(Default)]
pub struct StartupState {
    /// What was changed since the application started, oldest first.
    changes: Mutex<Vec<Change>>,
}

impl StartupState {
    /// The changes, also after a panic elsewhere: the list itself is only
    /// ever pushed to and popped from, so it is never left half-written.
    fn changes(&self) -> MutexGuard<'_, Vec<Change>> {
        self.changes.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// The key the self-test of laboratory builds works below instead of the
/// real startup settings.
#[cfg(feature = "lab")]
pub(crate) const SELFTEST_KEY: &str = r"Software\PlayvasClear\SelfTest\app";

fn places() -> Places {
    #[cfg(feature = "lab")]
    if crate::lab::sandbox_environment().is_some() {
        return Places::below(SELFTEST_KEY, None, None);
    }
    let (user, common) = startup::folders();
    Places::windows(user, common)
}

#[cfg(windows)]
pub(crate) fn registry() -> impl Registry {
    startup::WindowsRegistry
}

/// On other systems there is nothing to list; the application only runs on Windows.
#[cfg(not(windows))]
pub(crate) fn registry() -> impl Registry {
    struct Nothing;
    impl Registry for Nothing {
        fn names(&self, _: startup::Hive, _: &str) -> Vec<String> {
            Vec::new()
        }
        fn subkeys(&self, _: startup::Hive, _: &str) -> Result<Vec<String>, String> {
            Ok(Vec::new())
        }
        fn get(&self, _: startup::Hive, _: &str, _: &str) -> Result<Option<startup::Value>, String> {
            Ok(None)
        }
        fn set_binary(&self, _: startup::Hive, _: &str, _: &str, _: &[u8]) -> Result<(), String> {
            Err("not available".to_string())
        }
        fn delete(&self, _: startup::Hive, _: &str, _: &str) -> Result<(), String> {
            Err("not available".to_string())
        }
    }
    Nothing
}

fn id_of(key: &Key) -> String {
    let scope = match key.scope {
        Scope::User => "user",
        Scope::Machine => "machine",
    };
    let source = match key.source {
        Source::Run => "run",
        Source::Run32 => "run32",
        Source::Folder => "folder",
    };
    format!("{scope}/{source}/{}", key.name)
}

#[derive(Serialize)]
pub struct EntryDto {
    id: String,
    /// What the program calls itself, or the name it is registered under.
    name: String,
    publisher: String,
    command: String,
    /// The program file, if the command names one by its full path.
    path: Option<String>,
    /// `user` or `machine`.
    scope: &'static str,
    /// `run`, `run32` or `folder`.
    source: &'static str,
    enabled: bool,
    /// Why the entry cannot be switched: `admin`, `system`, `security` or `unknown`.
    lock: Option<&'static str>,
    /// Differs from what it was when the application started.
    changed: bool,
}

#[derive(Serialize)]
pub struct ListDto {
    entries: Vec<EntryDto>,
    /// Number of entries that differ from what they were.
    changes: usize,
    /// Whether there is anything to take back.
    undoable: bool,
}

/// Everything needed to read and judge the entries.
struct Context {
    env: Env,
    places: Places,
}

impl Context {
    fn new() -> Context {
        Context {
            env: crate::cleanup_cmd::environment(),
            places: places(),
        }
    }

    fn variable(&self, name: &str) -> Option<String> {
        self.env.get(name).map(str::to_string)
    }

    fn entries(&self, registry: &dyn Registry) -> Vec<Entry> {
        startup::list(registry, &self.places, &|name| self.variable(name))
    }

    /// Why an entry may not be switched: the lock of the core, or a record
    /// of a form that is not understood.
    fn lock_of(&self, entry: &Entry) -> (Option<Lock>, Option<&'static str>) {
        let lock = startup::lock_of(entry, self.env.path("SystemRoot").as_deref(), &|name| self.variable(name));
        let shown = match lock {
            Some(Lock::Admin) => Some("admin"),
            Some(Lock::System) => Some("system"),
            Some(Lock::Security) => Some("security"),
            Some(Lock::Unclear) => Some("unknown"),
            None if matches!(entry.state, EntryState::Unknown { .. }) => Some("unknown"),
            None => None,
        };
        (lock, shown)
    }
}

/// A program file on a local drive, named by its full path. Only such a
/// file is opened to read what it says about itself: a bare name would be
/// looked up along the search path, and a network path can take long.
pub(crate) fn local_file(path: &Path) -> bool {
    let text = path.to_string_lossy();
    let bytes = text.as_bytes();
    bytes.len() > 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && (bytes[2] == b'\\' || bytes[2] == b'/')
}

fn listing(registry: &dyn Registry, context: &Context, changes: &[Change]) -> ListDto {
    let entries: Vec<EntryDto> = context
        .entries(registry)
        .into_iter()
        .map(|entry| {
            let file = entry.target.as_deref().filter(|path| local_file(path));
            let described = file.and_then(startup::describe).unwrap_or_default();
            let (_, lock) = context.lock_of(&entry);
            // Compared with what it was before the first change of this
            // entry: turned off and on again, it starts as it did. (The
            // bytes of the record may differ; a revert restores those too.)
            let changed = changes.iter().find(|change| change.key == entry.key).is_some_and(|first| startup::state_of(first.before.as_deref()).is_enabled() != entry.state.is_enabled());
            EntryDto {
                id: id_of(&entry.key),
                name: if described.name.is_empty() { entry.key.name.trim().to_string() } else { described.name },
                publisher: described.publisher,
                path: file.map(display_path),
                scope: if entry.key.scope == Scope::User { "user" } else { "machine" },
                source: match entry.key.source {
                    Source::Run => "run",
                    Source::Run32 => "run32",
                    Source::Folder => "folder",
                },
                enabled: entry.state.is_enabled(),
                lock,
                changed,
                command: entry.command,
            }
        })
        .collect();
    ListDto {
        changes: entries.iter().filter(|entry| entry.changed).count(),
        undoable: !changes.is_empty(),
        entries,
    }
}

/// The programs that start with Windows. Read-only.
#[tauri::command(async)]
pub fn startup_list(state: State<'_, StartupState>) -> ListDto {
    // The registry and the program files are read without holding the lock.
    let changes = state.changes().clone();
    listing(&registry(), &Context::new(), &changes)
}

fn code(refusal: Refusal) -> String {
    match refusal {
        Refusal::Locked(_) => "locked".to_string(),
        Refusal::Missing => "missing".to_string(),
        Refusal::UnknownRecord => "unknownRecord".to_string(),
        Refusal::Changed => "changed".to_string(),
        Refusal::Failed(why) => format!("failed: {why}"),
    }
}

/// Turns the entry with the given id on or off and returns the list as it
/// is afterwards. Rejects with a short code if the entry is locked, gone or
/// cannot be written.
#[tauri::command(async)]
pub fn startup_set(state: State<'_, StartupState>, id: String, enabled: bool) -> Result<ListDto, String> {
    let (registry, context) = (registry(), Context::new());
    // The entry as it is registered right now, not as the list showed it.
    let entry = context.entries(&registry).into_iter().find(|entry| id_of(&entry.key) == id).ok_or("missing")?;
    let (lock, shown) = context.lock_of(&entry);
    if lock.is_none() && shown.is_some() {
        return Err("unknownRecord".to_string());
    }
    let changes = {
        // Held across the write, so that two requests cannot interleave.
        let mut changes = state.changes();
        if let Some(change) = startup::set_enabled(&registry, &context.places, &entry.key, lock, enabled, SystemTime::now()).map_err(code)? {
            changes.push(change);
        }
        changes.clone()
    };
    Ok(listing(&registry, &context, &changes))
}

#[derive(Serialize)]
pub struct UndoDto {
    list: ListDto,
    restored: usize,
    /// Not taken back because something else changed the entry in the
    /// meantime; these are given up.
    kept: usize,
    /// Not taken back because the record could not be written; these can
    /// be tried again.
    failed: usize,
}

/// Takes back every change made since the application started, latest first.
#[tauri::command(async)]
pub fn startup_undo(state: State<'_, StartupState>) -> UndoDto {
    let (registry, context) = (registry(), Context::new());
    let (mut restored, mut kept) = (0, 0);
    let remaining = {
        let mut changes = state.changes();
        let mut retry = Vec::new();
        while let Some(change) = changes.pop() {
            match startup::restore(&registry, &context.places, &change) {
                Ok(()) => restored += 1,
                Err(Refusal::Failed(_)) => retry.push(change),
                Err(_) => kept += 1,
            }
        }
        // In their original order, oldest first.
        retry.reverse();
        *changes = retry;
        changes.clone()
    };
    UndoDto {
        list: listing(&registry, &context, &remaining),
        restored,
        kept,
        failed: remaining.len(),
    }
}
