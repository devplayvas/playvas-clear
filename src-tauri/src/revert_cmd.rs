//! The history of changes other than removals, and taking changes back
//! from the history.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use playvas_clear_core::history::{self, RunResult};
use playvas_clear_core::organize::{self, Refusal, Whereabouts as Placed};
use playvas_clear_core::recycle::{self, Whereabouts};
use playvas_clear_core::revert::{self, Kept, Status, Step, World};
use playvas_clear_core::scan::display_path;
use serde::Serialize;
use tauri::State;

use crate::commands::{self, AppState};
use crate::startup_cmd::StartupState;
use crate::tune_cmd::TuneState;

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

/// The entries being added to while the application runs, one for each screen.
fn sessions() -> MutexGuard<'static, Vec<RunResult>> {
    static SESSIONS: Mutex<Vec<RunResult>> = Mutex::new(Vec::new());
    SESSIONS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Writes down a change: what can be taken back, and the entry of the
/// history, which all changes from one screen share while the application
/// runs. Not being able to write never stops a change.
pub(crate) fn note(source: &str, steps: Vec<Step>, edit: impl FnOnce(&mut RunResult)) {
    let Some(dir) = crate::data::dir() else { return };
    let mut sessions = sessions();
    let at = match sessions.iter().position(|entry| entry.source == source) {
        Some(at) => at,
        None => {
            sessions.push(RunResult::change(&crate::cleanup_cmd::removal_id(), source, now_ms()));
            sessions.len() - 1
        }
    };
    let entry = &mut sessions[at];
    edit(entry);
    entry.finished_at = now_ms();
    if !steps.is_empty() {
        let _ = revert::add(&dir, &entry.id, steps);
    }
    let _ = history::note(&dir, entry);
}

/// Writes down a change of its own entry, which cannot be taken back.
pub(crate) fn note_alone(source: &str, edit: impl FnOnce(&mut RunResult)) {
    let Some(dir) = crate::data::dir() else { return };
    let mut entry = RunResult::change(&crate::cleanup_cmd::removal_id(), source, now_ms());
    edit(&mut entry);
    let _ = history::note(&dir, &entry);
}

/// Adds a name once.
pub(crate) fn name(entry: &mut RunResult, name: &str) {
    if !entry.names.iter().any(|known| known == name) {
        entry.names.push(name.to_string());
    }
}

/// Held while steps are taken back, so that two attempts cannot overlap.
static REVERTING: Mutex<()> = Mutex::new(());

struct AppWorld<'a> {
    state: &'a State<'a, AppState>,
    startup: &'a State<'a, StartupState>,
    tune: &'a State<'a, TuneState>,
}

fn placed(where_now: Placed) -> Status {
    match where_now {
        Placed::AsLeft => Status::Ready,
        Placed::Back => Status::Done,
        Placed::Gone => Status::Gone,
        Placed::Changed => Status::Changed,
        Placed::Occupied => Status::Occupied,
    }
}

fn found(whereabouts: Whereabouts) -> Status {
    match whereabouts {
        Whereabouts::InBin => Status::Ready,
        Whereabouts::Gone => Status::Gone,
        Whereabouts::Unclear => Status::Unclear,
        Whereabouts::Occupied => Status::Occupied,
    }
}

impl AppWorld<'_> {
    /// Applies `each` to the steps of one kind, keeping the order of all.
    fn by_kind(&self, steps: &[&Step], out: &mut [Status], of: impl Fn(&Step) -> bool, each: impl FnOnce(&[&Step]) -> Vec<Status>) {
        let at: Vec<usize> = (0..steps.len()).filter(|&index| of(steps[index])).collect();
        if at.is_empty() {
            return;
        }
        let chosen: Vec<&Step> = at.iter().map(|&index| steps[index]).collect();
        for (index, status) in at.into_iter().zip(each(&chosen)) {
            out[index] = status;
        }
    }

    fn work(&self, steps: &[&Step], restore: bool) -> Vec<Status> {
        let mut out = vec![Status::Unclear; steps.len()];
        self.by_kind(steps, &mut out, |step| matches!(step, Step::Recycled(_)), |chosen| {
            let sent: Vec<recycle::Sent> = chosen.iter().filter_map(|step| if let Step::Recycled(sent) = step { Some(sent.clone()) } else { None }).collect();
            if restore {
                recycle::restore_sent(&sent).map(|all| all.into_iter().map(|one| one.map_or_else(found, |()| Status::Done)).collect()).unwrap_or_else(|_| vec![Status::Unclear; sent.len()])
            } else {
                recycle::whereabouts(&sent).map(|all| all.into_iter().map(found).collect()).unwrap_or_else(|_| vec![Status::Unclear; sent.len()])
            }
        });
        self.by_kind(steps, &mut out, |step| matches!(step, Step::Organized(_)), |chosen| {
            let advisor = commands::advisor(self.state);
            chosen
                .iter()
                .map(|step| {
                    let Step::Organized(record) = step else { return Status::Unclear };
                    if !restore {
                        return placed(organize::whereabouts(record));
                    }
                    // Without the list of protected folders nothing is moved.
                    let Some(advisor) = &advisor else { return Status::Unclear };
                    match organize::undo_record(record, &advisor.guard) {
                        Ok(()) => Status::Done,
                        Err(Refusal::Protected(_) | Refusal::IntoProtected(_)) => Status::Refused,
                        Err(Refusal::Changed | Refusal::NotEmpty) => Status::Changed,
                        Err(Refusal::Missing | Refusal::NoDestination) => Status::Gone,
                        Err(Refusal::Exists) => Status::Occupied,
                        Err(_) => Status::Failed,
                    }
                })
                .collect()
        });
        self.by_kind(steps, &mut out, |step| matches!(step, Step::Startup(_) | Step::Service { .. }), |chosen| {
            if restore { crate::startup_cmd::revert_restore(self.startup, chosen) } else { crate::startup_cmd::revert_status(chosen) }
        });
        self.by_kind(steps, &mut out, |step| matches!(step, Step::Tune(_)), |chosen| {
            if restore { crate::tune_cmd::revert_restore(self.tune, chosen) } else { crate::tune_cmd::revert_status(self.tune, chosen) }
        });
        out
    }
}

impl World for AppWorld<'_> {
    fn status(&self, steps: &[&Step]) -> Vec<Status> {
        self.work(steps, false)
    }
    fn restore(&self, steps: &[&Step]) -> Vec<Status> {
        self.work(steps, true)
    }
}

#[derive(Serialize)]
pub struct StepDto {
    index: usize,
    /// `recycled`, `moved`, `renamed`, `folder`, `startup`, `service` or `tune`.
    kind: &'static str,
    /// A file name, a startup entry, a service or a setting.
    name: String,
    /// The folder it goes back to; empty for what is not a file.
    place: String,
    bytes: Option<u64>,
    status: Status,
}

fn shown(index: usize, step: &Step, status: Status) -> StepDto {
    let file = |path: &Path| (path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| display_path(path)), path.parent().map(display_path).unwrap_or_default());
    let (kind, (name, place), bytes) = match step {
        Step::Recycled(sent) => ("recycled", file(&sent.path), sent.bytes),
        Step::Organized(record) => match record.action {
            organize::Action::Move => ("moved", file(&record.from), None),
            organize::Action::Rename => ("renamed", (format!("{} → {}", file(&record.to).0, file(&record.from).0), file(&record.from).1), None),
            organize::Action::NewFolder => ("folder", file(&record.to), None),
            organize::Action::Copy => ("copied", file(&record.to), None),
            organize::Action::Transfer => ("moved", file(&record.from), None),
            organize::Action::Recycle => ("recycled", file(&record.from), None),
        },
        Step::Startup(change) => ("startup", (change.key.name.clone(), String::new()), None),
        Step::Service { name, .. } => ("service", (name.clone(), String::new()), None),
        Step::Tune(change) => ("tune", (change.item.key().to_string(), String::new()), None),
    };
    StepDto { index, kind, name, place, bytes, status }
}

fn kept(id: &str) -> Result<Vec<Kept>, String> {
    let dir = crate::data::dir().ok_or("failed")?;
    revert::load(&dir, id).map_err(|_| "unreadable".to_string())?.ok_or_else(|| "missing".to_string())
}

/// The steps of an entry that are still open and where each stands, to be
/// shown before anything is taken back. Changes nothing.
#[tauri::command(async)]
pub fn revert_plan(state: State<'_, AppState>, startup: State<'_, StartupState>, tune: State<'_, TuneState>, id: String) -> Result<Vec<StepDto>, String> {
    let steps = kept(&id)?;
    let world = AppWorld { state: &state, startup: &startup, tune: &tune };
    Ok(revert::plan(&steps, &world).into_iter().map(|planned| shown(planned.index, &planned.step, planned.status)).collect())
}

#[derive(Serialize)]
pub struct RevertDto {
    restored: usize,
    /// What was not taken back, and why.
    not: Vec<StepDto>,
}

/// Takes back the picked steps of an entry. Each is looked at again right
/// before; what changed since is left alone.
#[tauri::command(async)]
pub fn revert_run(state: State<'_, AppState>, startup: State<'_, StartupState>, tune: State<'_, TuneState>, organizer: State<'_, crate::organize_cmd::OrganizeState>, id: String, picked: Vec<usize>) -> Result<RevertDto, String> {
    let _reverting = REVERTING.try_lock().map_err(|_| "busy".to_string())?;
    // Not while a copy or move is under way, nor one starting meanwhile.
    let _organizing = organizer.hold().ok_or("busy")?;
    let dir = crate::data::dir().ok_or("failed")?;
    let before = kept(&id)?;
    let mut steps = before.clone();
    let world = AppWorld { state: &state, startup: &startup, tune: &tune };
    let outcome = revert::run(&mut steps, &picked, &world);
    // Onto the steps as they are kept by now, which a screen may have added
    // to meanwhile. What was taken back stays taken back even if this cannot
    // be written; looking again next time finds it so.
    let _ = revert::record_outcome(&dir, &id, &steps, &before);
    Ok(RevertDto {
        restored: outcome.restored,
        not: outcome.not.into_iter().map(|(index, status)| shown(index, &steps[index].step, status)).collect(),
    })
}
