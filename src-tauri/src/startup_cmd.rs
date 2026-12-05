//! Commands of the startup programs screen.
//!
//! Turning a program on or off writes the record Task Manager writes and
//! nothing else. The user interface names an entry by the id of a list the
//! core produced; the entry is looked up again, and judged again, before
//! anything is written.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;

use playvas_clear_core::elevated::{self, Job};
use playvas_clear_core::env::Env;
use playvas_clear_core::scan::display_path;
use playvas_clear_core::services;
use playvas_clear_core::startup::{self, Change, Entry, Key, Lock, Places, Refusal, Registry, Scope, Source, State as EntryState};
use playvas_clear_core::revert::{Status, Step};
use playvas_clear_core::undo::{self, Now};
use serde::Serialize;
use tauri::State;

/// A change that was made.
#[derive(Clone)]
enum Done {
    Record(Change),
    Service { name: &'static str, before: u32, after: u32 },
}

impl Done {
    /// The change as the helper with administrator rights makes it, or, if
    /// `back`, takes it back. `None` if it needs no such rights.
    fn job(&self, back: bool) -> Option<Job> {
        match self {
            Done::Record(change) if change.key.scope == Scope::User => None,
            Done::Record(change) => {
                let (from, to) = (change.before.clone(), Some(change.after.clone()));
                let (from, to) = if back { (to, from) } else { (from, to) };
                Some(Job::Record { source: source_name(change.key.source).to_string(), name: change.key.name.clone(), from, to })
            }
            Done::Service { name, before, after } => {
                let (from, to) = if back { (*after, *before) } else { (*before, *after) };
                Some(Job::Service { name: name.to_string(), from, to })
            }
        }
    }

    fn now(&self, registry: &dyn Registry, context: &Context) -> Now {
        match self {
            Done::Record(change) => {
                let now = startup::now(registry, &context.places, change);
                // An entry of all users that is gone or locked by now would be
                // refused each time, after a request for rights.
                let possible = change.key.scope == Scope::User || context.entries(registry).iter().any(|entry| entry.key == change.key && context.lock_of(entry).1.is_none());
                if now == Now::After && !possible { Now::Other } else { now }
            }
            Done::Service { name, before, after } => match services::find(registry, &context.services, name) {
                Some(service) if service.start == *before => Now::Before,
                Some(service) if service.start == *after => Now::After,
                Some(_) => Now::Other,
                // Not readable, or else gone or changed beyond what is known.
                None if registry.get(context.services.0, &format!(r"{}\{name}", context.services.1), "Start").is_err() => Now::Unknown,
                None => Now::Other,
            },
        }
    }
}

impl undo::Change for Done {
    fn same(&self, other: &Done) -> bool {
        match (self, other) {
            (Done::Record(one), Done::Record(two)) => one.same(two),
            (Done::Service { name: one, .. }, Done::Service { name: two, .. }) => one == two,
            _ => false,
        }
    }
    fn leads_to(&self, later: &Done) -> bool {
        match (self, later) {
            (Done::Record(one), Done::Record(two)) => one.leads_to(two),
            (Done::Service { after, .. }, Done::Service { before, .. }) => after == before,
            _ => false,
        }
    }
    fn then(&mut self, later: Done) {
        match (self, later) {
            (Done::Record(one), Done::Record(two)) => one.then(two),
            (Done::Service { after, .. }, Done::Service { after: last, .. }) => *after = last,
            _ => {}
        }
    }
    fn is_nothing(&self) -> bool {
        match self {
            Done::Record(change) => change.is_nothing(),
            Done::Service { before, after, .. } => before == after,
        }
    }
}

fn source_name(source: Source) -> &'static str {
    match source {
        Source::Run => "run",
        Source::Run32 => "run32",
        Source::Folder => "folder",
    }
}

#[derive(Default)]
pub struct StartupState {
    /// What was changed since the application started, oldest first.
    changes: Mutex<Vec<Done>>,
    /// Held while something is being changed.
    working: Mutex<()>,
}

impl StartupState {
    /// The changes, also after a panic elsewhere: the list itself is only
    /// ever pushed to and popped from, so it is never left half-written.
    fn changes(&self) -> MutexGuard<'_, Vec<Done>> {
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

fn services_base() -> (startup::Hive, String) {
    #[cfg(feature = "lab")]
    if crate::lab::sandbox_environment().is_some() {
        return (startup::Hive::User, format!(r"{SELFTEST_KEY}\Services"));
    }
    services::windows_base()
}

/// Changes services; with a made-up profile, the made-up ones.
#[cfg(windows)]
struct Services;

#[cfg(windows)]
impl services::Control for Services {
    fn set_start(&self, name: &str, start: u32) -> Result<(), String> {
        #[cfg(feature = "lab")]
        if crate::lab::sandbox_environment().is_some() {
            return startup::WindowsRegistry.set_number(startup::Hive::User, &format!(r"{SELFTEST_KEY}\Services\{name}"), "Start", start);
        }
        services::WindowsServices.set_start(name, start)
    }
}

/// Makes the changes handed over on the command line, if that is what the
/// application was started for. Returns the exit code then.
pub(crate) fn acted_as_helper() -> Option<i32> {
    let mut arguments = std::env::args().skip(1);
    let flag = arguments.next()?;
    if flag != elevated::FLAG && flag != elevated::SELFTEST_FLAG {
        return None;
    }
    // A self-test works on a made-up profile and nothing else, and whoever
    // works on one has no business with the real settings.
    #[cfg(feature = "lab")]
    let sandbox = crate::lab::sandbox_environment().is_some();
    #[cfg(not(feature = "lab"))]
    let sandbox = false;
    if (flag == elevated::SELFTEST_FLAG) != sandbox {
        return Some(3);
    }
    let (list, rest) = (arguments.next(), arguments.next());
    let Some(jobs) = list.filter(|_| rest.is_none()).as_deref().and_then(elevated::decode) else {
        return Some(2);
    };
    #[cfg(windows)]
    {
        let (registry, context) = (registry(), Context::new());
        let target = elevated::Target { registry: &registry, places: &context.places, services: &context.services, control: &Services, env: &context.env };
        let failed = jobs.iter().filter(|job| elevated::apply(job, &target).is_err()).count();
        Some(if failed == 0 { 0 } else { 1 })
    }
    #[cfg(not(windows))]
    {
        let _ = jobs;
        Some(2)
    }
}

/// A self-test that shows the real settings changes none of them.
fn selftest_on_real_settings() -> bool {
    #[cfg(feature = "lab")]
    return crate::lab::selftest_config().is_some() && crate::lab::sandbox_environment().is_none();
    #[cfg(not(feature = "lab"))]
    false
}

/// Has the helper make changes. Whether they were made is read afterwards.
fn with_rights(jobs: &[Job]) -> Result<(), String> {
    #[cfg(feature = "lab")]
    let elevate = crate::lab::sandbox_environment().is_none();
    #[cfg(not(feature = "lab"))]
    let elevate = true;
    elevated::run(jobs, elevate).map_err(|declined| if declined { "declined" } else { "failed" }.to_string())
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
    /// `run`, `run32`, `folder` or `service`.
    source: &'static str,
    enabled: bool,
    /// Switching it needs administrator rights.
    admin: bool,
    /// Why the entry cannot be switched: `system`, `security` or `unknown`.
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
    services: (startup::Hive, String),
}

impl Context {
    fn new() -> Context {
        Context {
            env: crate::cleanup_cmd::environment(),
            places: places(),
            services: services_base(),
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
            Some(Lock::System) => Some("system"),
            Some(Lock::Security) => Some("security"),
            Some(Lock::Unclear | Lock::Admin) => Some("unknown"),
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

fn listing(registry: &dyn Registry, context: &Context, changes: &[Done]) -> ListDto {
    let mut entries: Vec<EntryDto> = context
        .entries(registry)
        .into_iter()
        .map(|entry| {
            let file = entry.target.as_deref().filter(|path| local_file(path));
            let described = file.and_then(startup::describe).unwrap_or_default();
            let (_, lock) = context.lock_of(&entry);
            // Compared with what it was before the first change of this
            // entry: turned off and on again, it starts as it did. (The
            // bytes of the record may differ; a revert restores those too.)
            let changed = changes.iter().find_map(|change| match change {
                Done::Record(change) if change.key == entry.key => Some(change),
                _ => None,
            }).is_some_and(|first| startup::state_of(first.before.as_deref()).is_enabled() != entry.state.is_enabled());
            EntryDto {
                id: id_of(&entry.key),
                name: if described.name.is_empty() { entry.key.name.trim().to_string() } else { described.name },
                publisher: described.publisher,
                path: file.map(display_path),
                scope: if entry.key.scope == Scope::User { "user" } else { "machine" },
                source: source_name(entry.key.source),
                admin: entry.key.scope == Scope::Machine,
                enabled: entry.state.is_enabled(),
                lock,
                changed,
                command: entry.command,
            }
        })
        .collect();
    for service in services::list(registry, &context.services) {
        let first = changes.iter().find_map(|change| match change {
            Done::Service { name, before, .. } if *name == service.name => Some(*before),
            _ => None,
        });
        entries.push(EntryDto {
            id: format!("machine/service/{}", service.name),
            name: service.shown.to_string(),
            publisher: service.publisher.to_string(),
            path: Some(service.file.clone()),
            scope: "machine",
            source: "service",
            admin: true,
            enabled: service.is_enabled(),
            lock: None,
            changed: first.is_some_and(|first| first != service.start),
            command: service.file,
        });
    }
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

/// The id the list shows for the entry a change is of.
fn id_of_done(done: &Done) -> String {
    match done {
        Done::Record(change) => id_of(&change.key),
        Done::Service { name, .. } => format!("machine/service/{name}"),
    }
}

/// What turning the entry with the given id on or off changes. An entry of
/// the user is written right away; one of all users or a service is only
/// planned, to be made by the helper with administrator rights.
fn change_of<R: Registry>(registry: &R, context: &Context, id: &str, enabled: bool) -> Result<Option<Done>, String> {
    if let Some(name) = id.strip_prefix("machine/service/") {
        let service = services::find(registry, &context.services, name).ok_or("missing")?;
        let after = if enabled { services::AUTOMATIC } else { services::ON_DEMAND };
        return Ok((service.start != after).then_some(Done::Service { name: service.name, before: service.start, after }));
    }
    // The entry as it is registered right now, not as the list showed it.
    let entry = context.entries(registry).into_iter().find(|entry| id_of(&entry.key) == id).ok_or("missing")?;
    let (lock, shown) = context.lock_of(&entry);
    if lock.is_none() && shown.is_some() {
        return Err("unknownRecord".to_string());
    }
    Ok(if entry.key.scope == Scope::User || lock.is_some() {
        startup::set_enabled(registry, &context.places, &entry.key, lock, enabled, SystemTime::now()).map_err(code)?.map(Done::Record)
    } else {
        startup::plan(registry, &context.places, &entry.key, enabled, SystemTime::now()).map_err(code)?.map(Done::Record)
    })
}

/// Records a change that was made, in the history and to be taken back.
fn keep(state: &StartupState, done: Done) {
    let (step, name) = match &done {
        Done::Record(change) => (Step::Startup(change.clone()), change.key.name.clone()),
        Done::Service { name, before, after } => (Step::Service { name: name.to_string(), before: *before, after: *after }, name.to_string()),
    };
    crate::revert_cmd::note("startup", vec![step], |entry| crate::revert_cmd::name(entry, &name));
    undo::remember(&mut *state.changes(), done);
}

/// Turns the entry with the given id on or off and returns the list as it
/// is afterwards. Rejects with a short code if the entry is locked, gone or
/// cannot be written.
#[tauri::command(async)]
pub fn startup_set(state: State<'_, StartupState>, id: String, enabled: bool) -> Result<ListDto, String> {
    if selftest_on_real_settings() {
        return Err("locked".to_string());
    }
    let _working = state.working.try_lock().map_err(|_| "busy")?;
    let (registry, context) = (registry(), Context::new());
    if let Some(done) = change_of(&registry, &context, &id, enabled)? {
        if let Some(job) = done.job(false) {
            with_rights(&[job])?;
            // What cannot be read right now may have been made: it is kept,
            // to be taken back.
            if !matches!(done.now(&registry, &context), Now::After | Now::Unknown) {
                return Err("failed".to_string());
            }
        }
        keep(&state, done);
    }
    let changes = state.changes().clone();
    Ok(listing(&registry, &context, &changes))
}

#[derive(Serialize)]
pub struct ManyDto {
    list: ListDto,
    /// Off now, including those that were off already.
    done: Vec<String>,
    /// Those of them this call turned off, which can be taken back.
    changed: Vec<String>,
    failed: Vec<String>,
    /// Left as they were because the request for rights was declined.
    declined: Vec<String>,
}

/// Turns several entries off: those of the user right away, those of all
/// users and services together with one request for administrator rights.
#[tauri::command(async)]
pub fn startup_off_many(state: State<'_, StartupState>, ids: Vec<String>) -> Result<ManyDto, String> {
    set_many(&state, ids, false)
}

/// Turns several entries on, as `startup_off_many` turns them off. The
/// optimization takes back what it turned off with it: each entry is
/// turned on again, as it was just before, whatever was changed earlier.
#[tauri::command(async)]
pub fn startup_on_many(state: State<'_, StartupState>, ids: Vec<String>) -> Result<ManyDto, String> {
    set_many(&state, ids, true)
}

fn set_many(state: &StartupState, ids: Vec<String>, enabled: bool) -> Result<ManyDto, String> {
    if selftest_on_real_settings() {
        return Err("locked".to_string());
    }
    let _working = state.working.try_lock().map_err(|_| "busy")?;
    let (registry, context) = (registry(), Context::new());
    let (mut done, mut changed, mut failed, mut declined, mut waiting) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for id in ids {
        match change_of(&registry, &context, &id, enabled) {
            Ok(None) => done.push(id),
            Ok(Some(change)) if change.job(false).is_none() => {
                keep(state, change);
                changed.push(id.clone());
                done.push(id);
            }
            Ok(Some(change)) => waiting.push((id, change)),
            Err(_) => failed.push(id),
        }
    }
    if !waiting.is_empty() {
        let jobs: Vec<Job> = waiting.iter().filter_map(|(_, change)| change.job(false)).collect();
        let refused = with_rights(&jobs).err();
        for (id, change) in waiting {
            match change.now(&registry, &context) {
                Now::After => {
                    keep(state, change);
                    changed.push(id.clone());
                    done.push(id);
                    continue;
                }
                // What cannot be read right now may have been made: it is
                // kept, to be taken back, but not shown as done.
                Now::Unknown => {
                    keep(state, change);
                    changed.push(id.clone());
                    failed.push(id);
                    continue;
                }
                _ => {}
            }
            if refused.as_deref() == Some("declined") {
                declined.push(id);
            } else {
                failed.push(id);
            }
        }
    }
    let changes = state.changes().clone();
    Ok(ManyDto { list: listing(&registry, &context, &changes), done, changed, failed, declined })
}

/// The change a kept step stands for; `None` for a service that is not
/// one of those this application changes.
fn done_of(step: &Step, registry: &dyn Registry, context: &Context) -> Option<Done> {
    match step {
        Step::Startup(change) => Some(Done::Record(change.clone())),
        Step::Service { name, before, after } => services::find(registry, &context.services, name).map(|service| Done::Service { name: service.name, before: *before, after: *after }),
        _ => None,
    }
}

fn status_of(now: Now) -> Status {
    match now {
        Now::Before => Status::Done,
        Now::After => Status::Ready,
        Now::Other => Status::Changed,
        Now::Unknown => Status::Unclear,
    }
}

/// Where kept startup steps stand now.
pub(crate) fn revert_status(steps: &[&Step]) -> Vec<Status> {
    let (registry, context) = (registry(), Context::new());
    steps.iter().map(|step| done_of(step, &registry, &context).map_or(Status::Changed, |done| status_of(done.now(&registry, &context)))).collect()
}

/// Takes kept startup steps back, as the undo of this screen does: the
/// entries of all users and services with one request for rights.
pub(crate) fn revert_restore(state: &StartupState, steps: &[&Step]) -> Vec<Status> {
    if selftest_on_real_settings() {
        return vec![Status::Refused; steps.len()];
    }
    let Ok(_working) = state.working.try_lock() else { return vec![Status::Unclear; steps.len()] };
    let (registry, context) = (registry(), Context::new());
    let done: Vec<Option<Done>> = steps.iter().map(|step| done_of(step, &registry, &context)).collect();
    let mut jobs = Vec::new();
    for change in done.iter().flatten() {
        match change {
            Done::Record(record) if record.key.scope == Scope::User => {
                let _ = startup::restore(&registry, &context.places, record);
            }
            other => jobs.extend(other.job(true)),
        }
    }
    // Declining the request for rights is not a failure: the steps stay open.
    let declined = !jobs.is_empty() && with_rights(&jobs).is_err_and(|why| why == "declined");
    done.iter()
        .map(|change| match change.as_ref().map(|change| (change.job(true).is_some(), change.now(&registry, &context))) {
            Some((_, Now::Before)) => Status::Done,
            Some((_, Now::Other)) | None => Status::Changed,
            Some((true, Now::After)) if declined => Status::Declined,
            Some((_, Now::After | Now::Unknown)) => Status::Failed,
        })
        .collect()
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
    /// The ids of those, as the list shows them.
    left: Vec<String>,
}

/// Restores the open changes: those of the user directly, the others
/// together with one request for rights.
fn restore_open<R: Registry>(registry: &R, context: &Context, open: &[Done]) {
    for change in open {
        if let Done::Record(record) = change
            && record.key.scope == Scope::User
        {
            let _ = startup::restore(registry, &context.places, record);
        }
    }
    let jobs: Vec<Job> = open.iter().filter_map(|change| change.job(true)).collect();
    if !jobs.is_empty() {
        let _ = with_rights(&jobs);
    }
}

/// Takes back every change made since the application started.
#[tauri::command(async)]
pub fn startup_undo(state: State<'_, StartupState>) -> Result<UndoDto, String> {
    if selftest_on_real_settings() {
        return Err("locked".to_string());
    }
    let _working = state.working.try_lock().map_err(|_| "busy")?;
    let (registry, context) = (registry(), Context::new());
    // A copy: what is shown meanwhile stays as it is.
    let changes = state.changes().clone();
    let outcome = undo::restore_all(changes, &|change: &Done| change.now(&registry, &context), |open| restore_open(&registry, &context, open));
    let (restored, kept, failed) = (outcome.restored, outcome.given_up, outcome.left.len());
    let left = outcome.left.iter().map(id_of_done).collect();
    *state.changes() = outcome.left;
    let remaining = state.changes().clone();
    Ok(UndoDto {
        list: listing(&registry, &context, &remaining),
        restored,
        kept,
        failed,
        left,
    })
}
