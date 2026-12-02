//! What is kept to take a change back later, also after the application
//! was closed: one file for each entry of the history that can be taken
//! back, named by its id.
//!
//! Nothing here replaces or removes anything of the user's. Every step is
//! taken back only if what it changed is still as it was left; whatever
//! changed since is left alone and said so.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

use crate::organize::{self, Record};
use crate::recycle::Sent;
use crate::startup;
use crate::tune;

const FOLDER: &str = "revert";

/// One thing that was changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Step {
    /// A file or folder sent to the Recycle Bin.
    Recycled(Sent),
    /// An entry moved, renamed or made by the organizer.
    Organized(Record),
    /// A startup entry switched on or off.
    Startup(startup::Change),
    /// The start type of a service changed.
    Service { name: String, before: u32, after: u32 },
    /// A setting of Windows changed.
    Tune(tune::Change),
}

/// What became of a step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Can be taken back.
    #[default]
    Open,
    /// Taken back.
    Restored,
    /// Changed by something else since, or gone; not taken back.
    GivenUp,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub step: Step,
    #[serde(default)]
    pub state: State,
}

/// Counts of the steps of an entry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub open: usize,
    pub restored: usize,
    pub given_up: usize,
}

/// Whether an id may name a file: letters, digits and `-` only.
fn usable(id: &str) -> bool {
    !id.is_empty() && id.len() <= 80 && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn path_of(dir: &Path, id: &str) -> Option<PathBuf> {
    usable(id).then(|| dir.join(FOLDER).join(format!("{id}.json")))
}

/// The steps kept for an entry; `None` if there are none.
pub fn load(dir: &Path, id: &str) -> io::Result<Option<Vec<Kept>>> {
    let Some(path) = path_of(dir, id) else { return Ok(None) };
    match fs::read(&path) {
        Ok(text) => serde_json::from_slice(&text).map(Some).map_err(|error| io::Error::new(ErrorKind::InvalidData, error)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Held while kept steps are read, changed and written, so that two changes
/// cannot undo each other.
fn writing() -> MutexGuard<'static, ()> {
    static WRITING: Mutex<()> = Mutex::new(());
    WRITING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keeps the steps of an entry, replacing what was kept for it.
pub fn save(dir: &Path, id: &str, steps: &[Kept]) -> io::Result<()> {
    let _writing = writing();
    write(dir, id, steps)
}

/// Written beside the old file and then put in its place, so that an
/// interruption leaves one or the other.
fn write(dir: &Path, id: &str, steps: &[Kept]) -> io::Result<()> {
    let path = path_of(dir, id).ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "the id cannot name a file"))?;
    fs::create_dir_all(dir.join(FOLDER))?;
    let text = serde_json::to_vec(steps).map_err(io::Error::other)?;
    let fresh = path.with_extension("json.new");
    {
        let mut file = File::create(&fresh)?;
        file.write_all(&text)?;
        file.sync_all()?;
    }
    fs::rename(&fresh, &path)
}

/// Joins `later` to `earlier` if it changed the very same thing on from
/// where `earlier` left it: taking back then goes to how it was first.
/// `None` if they are about different things or do not follow each other;
/// else whether the thing is as it was first.
fn follow(earlier: &mut Step, later: &Step) -> Option<bool> {
    match (earlier, later) {
        (Step::Startup(one), Step::Startup(two)) if one.key == two.key && two.before.as_deref() == Some(&one.after[..]) => {
            one.after = two.after.clone();
            Some(one.before.as_deref() == Some(&one.after[..]))
        }
        (Step::Service { name, before, after }, Step::Service { name: other, before: then, after: last }) if name == other && after == then => {
            *after = *last;
            Some(before == after)
        }
        (Step::Tune(one), Step::Tune(two)) if one.item == two.item && one.after == two.before => {
            one.after = two.after;
            Some(one.before == one.after)
        }
        (Step::Organized(one), Step::Organized(two)) => organize::follow(one, two),
        _ => None,
    }
}

/// Adds steps to those kept for an entry. A step that changes on what an
/// open step left is joined to it, as the screens do.
pub fn add(dir: &Path, id: &str, steps: impl IntoIterator<Item = Step>) -> io::Result<()> {
    let _writing = writing();
    let mut kept = load(dir, id)?.unwrap_or_default();
    for step in steps {
        let joined = kept.iter_mut().rev().filter(|one| one.state == State::Open).find_map(|one| follow(&mut one.step, &step).map(|back| (one, back)));
        match joined {
            // As it was before: nothing is left to take back.
            Some((one, true)) => one.state = State::Restored,
            Some((_, false)) => {}
            None => kept.push(Kept { step, state: State::Open }),
        }
    }
    write(dir, id, &kept)
}

/// Writes what became of steps taken back, onto the steps as they are kept
/// now: a step changed or joined meanwhile is left as it is.
pub fn record_outcome(dir: &Path, id: &str, taken: &[Kept], before: &[Kept]) -> io::Result<()> {
    let _writing = writing();
    let mut kept = load(dir, id)?.unwrap_or_default();
    for (index, (now, then)) in taken.iter().zip(before).enumerate() {
        if now.state != then.state
            && let Some(one) = kept.get_mut(index)
            && one.step == then.step
            && one.state == then.state
        {
            one.state = now.state;
        }
    }
    write(dir, id, &kept)
}

pub fn summary(steps: &[Kept]) -> Summary {
    let mut summary = Summary::default();
    for kept in steps {
        match kept.state {
            State::Open => summary.open += 1,
            State::Restored => summary.restored += 1,
            State::GivenUp => summary.given_up += 1,
        }
    }
    summary
}

/// Where a step stands, before or after an attempt to take it back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Can be taken back.
    Ready,
    /// Taken back already, here or elsewhere.
    Done,
    /// Not there any more, for good: emptied from the Recycle Bin, removed.
    Gone,
    /// Cannot be told now; may be tried again.
    Unclear,
    /// Its old place is taken; nothing is replaced.
    Occupied,
    /// Changed by something else since.
    Changed,
    /// Refused, for instance as a part of a protected folder.
    Refused,
    /// The request for administrator rights was declined.
    Declined,
    Failed,
}

/// What steps are done with: the Recycle Bin, the folders, the registry,
/// the settings of Windows.
pub trait World {
    /// Where each step stands now.
    fn status(&self, steps: &[&Step]) -> Vec<Status>;
    /// Takes the steps back, in the order given, and tells how each went:
    /// [`Status::Done`] once it is back.
    fn restore(&self, steps: &[&Step]) -> Vec<Status>;
}

/// A step that is still open, with where it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    /// Its place among the kept steps.
    pub index: usize,
    pub step: Step,
    pub status: Status,
}

/// The open steps of an entry and where each stands, to be shown before
/// anything is taken back.
pub fn plan(steps: &[Kept], world: &dyn World) -> Vec<Planned> {
    let open: Vec<(usize, &Step)> = steps.iter().enumerate().filter(|(_, kept)| kept.state == State::Open).map(|(index, kept)| (index, &kept.step)).collect();
    let status = world.status(&open.iter().map(|(_, step)| *step).collect::<Vec<_>>());
    open.into_iter().zip(status).map(|((index, step), status)| Planned { index, step: step.clone(), status }).collect()
}

/// How taking back went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub restored: usize,
    /// What was not taken back, by its place among the kept steps.
    pub not: Vec<(usize, Status)>,
}

/// Takes back the picked steps that are still open. Where each stands is
/// looked at again right before, and the latest step goes first. A step
/// that only becomes possible once a later one is back, such as removing a
/// folder made for files moved into it, is taken back by a second run. The states are
/// changed in `steps`; the caller keeps them.
pub fn run(steps: &mut [Kept], picked: &[usize], world: &dyn World) -> Outcome {
    let mut outcome = Outcome::default();
    let mut wanted: Vec<usize> = picked.iter().copied().filter(|&index| steps.get(index).is_some_and(|kept| kept.state == State::Open)).collect();
    wanted.sort_unstable();
    wanted.dedup();
    wanted.reverse();
    let now = world.status(&wanted.iter().map(|&index| &steps[index].step).collect::<Vec<_>>());
    let mut ready = Vec::new();
    for (index, status) in wanted.into_iter().zip(now) {
        match status {
            Status::Ready => ready.push(index),
            other => settle(steps, index, other, &mut outcome),
        }
    }
    let results = world.restore(&ready.iter().map(|&index| &steps[index].step).collect::<Vec<_>>());
    for (index, status) in ready.into_iter().zip(results) {
        settle(steps, index, status, &mut outcome);
    }
    outcome
}

fn settle(steps: &mut [Kept], index: usize, status: Status, outcome: &mut Outcome) {
    match status {
        Status::Done => {
            steps[index].state = State::Restored;
            outcome.restored += 1;
        }
        Status::Gone => {
            steps[index].state = State::GivenUp;
            outcome.not.push((index, status));
        }
        // May change: left open, to be tried again.
        other => outcome.not.push((index, other)),
    }
}
