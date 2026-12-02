//! Commands of the PC optimization screen.

use std::sync::{Mutex, MutexGuard};

use playvas_clear_core::tune::{self, BALANCED, Change, HIGH_PERFORMANCE, ITEMS, Item, Page, Refusal, Setting, System};
use playvas_clear_core::revert::{Status, Step};
use playvas_clear_core::undo::{self, Now};
use serde::Serialize;
use tauri::State;

#[derive(Default)]
pub struct TuneState {
    /// What was changed since the application started, oldest first.
    changes: Mutex<Vec<Change>>,
    /// The made-up settings of a self-test.
    #[cfg(feature = "lab")]
    sample: Sample,
}

impl TuneState {
    fn changes(&self) -> MutexGuard<'_, Vec<Change>> {
        self.changes.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[cfg(windows)]
    fn system(&self) -> &dyn System {
        #[cfg(feature = "lab")]
        if crate::lab::sandbox_environment().is_some() {
            return &self.sample;
        }
        &tune::WindowsSystem
    }

    #[cfg(not(windows))]
    fn system(&self) -> &dyn System {
        &Nothing
    }
}

#[cfg(feature = "lab")]
#[derive(Default)]
struct Sample(Mutex<Vec<(Item, Setting)>>);

#[cfg(feature = "lab")]
impl System for Sample {
    fn get(&self, item: Item) -> Result<Setting, String> {
        let stored = self.0.lock().map_err(|err| err.to_string())?.iter().rev().find(|(of, _)| *of == item).map(|(_, setting)| *setting);
        Ok(stored.unwrap_or(if item == Item::PowerPlan { Setting::Plan(BALANCED) } else { Setting::On(true) }))
    }
    fn set(&self, item: Item, setting: Setting) -> Result<(), String> {
        self.0.lock().map_err(|err| err.to_string())?.push((item, setting));
        Ok(())
    }
    fn plans(&self) -> Vec<u128> {
        vec![BALANCED, HIGH_PERFORMANCE]
    }
}

#[cfg(not(windows))]
struct Nothing;

#[cfg(not(windows))]
impl System for Nothing {
    fn get(&self, _: Item) -> Result<Setting, String> {
        Err("not available".to_string())
    }
    fn set(&self, _: Item, _: Setting) -> Result<(), String> {
        Err("not available".to_string())
    }
    fn plans(&self) -> Vec<u128> {
        Vec::new()
    }
}

#[derive(Serialize)]
pub struct SettingDto {
    key: &'static str,
    /// `on`, `off`, `balanced`, `high` or `other`; `None` if it cannot be read.
    value: Option<&'static str>,
    /// The values that can be chosen.
    choices: Vec<&'static str>,
    changed: bool,
}

#[derive(Serialize)]
pub struct TuneDto {
    settings: Vec<SettingDto>,
    undoable: bool,
}

fn name_of(setting: Setting) -> &'static str {
    match setting {
        Setting::On(true) => "on",
        Setting::On(false) => "off",
        Setting::Plan(BALANCED) => "balanced",
        Setting::Plan(HIGH_PERFORMANCE) => "high",
        Setting::Plan(_) => "other",
    }
}

fn listing(system: &dyn System, changes: &[Change]) -> TuneDto {
    let plans = system.plans();
    let settings = ITEMS
        .into_iter()
        .map(|item| {
            let now = system.get(item).ok();
            SettingDto {
                key: item.key(),
                value: now.map(name_of),
                choices: match item {
                    Item::PowerPlan => [BALANCED, HIGH_PERFORMANCE].into_iter().filter(|plan| plans.contains(plan)).map(|plan| name_of(Setting::Plan(plan))).collect(),
                    _ => vec!["on", "off"],
                },
                changed: changes.iter().find(|change| change.item == item).is_some_and(|first| now.is_some_and(|now| now != first.before)),
            }
        })
        .collect();
    TuneDto {
        settings,
        undoable: !changes.is_empty(),
    }
}

/// The settings as they are. Read-only.
#[tauri::command(async)]
pub fn tune_list(state: State<'_, TuneState>) -> TuneDto {
    let changes = state.changes().clone();
    listing(state.system(), &changes)
}

/// Changes a setting and returns all of them as they are then.
#[tauri::command(async)]
pub fn tune_set(state: State<'_, TuneState>, key: String, value: String) -> Result<TuneDto, String> {
    // A self-test that shows the real settings changes none of them.
    #[cfg(feature = "lab")]
    if crate::lab::selftest_config().is_some() && crate::lab::sandbox_environment().is_none() {
        return Err("locked".to_string());
    }
    let item = Item::named(&key).ok_or("missing")?;
    let setting = match value.as_str() {
        "on" => Setting::On(true),
        "off" => Setting::On(false),
        "balanced" => Setting::Plan(BALANCED),
        "high" => Setting::Plan(HIGH_PERFORMANCE),
        _ => return Err("unsuitable".to_string()),
    };
    let system = state.system();
    let changes = {
        // Held across the change, so that two requests cannot interleave.
        let mut changes = state.changes();
        let change = tune::set(system, item, setting).map_err(|refusal| match refusal {
            Refusal::Unsuitable => "unsuitable".to_string(),
            Refusal::Changed => "changed".to_string(),
            Refusal::Failed(why) => format!("failed: {why}"),
        })?;
        if let Some(change) = change {
            crate::revert_cmd::note("tune", vec![Step::Tune(change)], |entry| crate::revert_cmd::name(entry, change.item.key()));
            undo::remember(&mut changes, change);
        }
        changes.clone()
    };
    Ok(listing(system, &changes))
}

#[derive(Serialize)]
pub struct TuneUndoDto {
    list: TuneDto,
    /// Not taken back.
    left: usize,
}

/// Takes back every change made since the application started, latest first.
#[tauri::command(async)]
pub fn tune_undo(state: State<'_, TuneState>) -> TuneUndoDto {
    let system = state.system();
    let (changes, left) = {
        let mut changes = state.changes();
        let outcome = tune::restore_all(system, std::mem::take(&mut *changes));
        let left = outcome.left.len() + outcome.given_up;
        *changes = outcome.left;
        (changes.clone(), left)
    };
    TuneUndoDto {
        list: listing(system, &changes),
        left,
    }
}

fn on_real_settings() -> bool {
    #[cfg(feature = "lab")]
    if crate::lab::selftest_config().is_some() && crate::lab::sandbox_environment().is_none() {
        return true;
    }
    false
}

fn changes_of<'a>(steps: &'a [&Step]) -> impl Iterator<Item = Option<&'a Change>> {
    steps.iter().map(|step| if let Step::Tune(change) = step { Some(change) } else { None })
}

/// Where kept settings steps stand now.
pub(crate) fn revert_status(state: &TuneState, steps: &[&Step]) -> Vec<Status> {
    let system = state.system();
    changes_of(steps)
        .map(|change| match change.map(|change| tune::now(system, change)) {
            Some(Now::Before) => Status::Done,
            Some(Now::After) => Status::Ready,
            Some(Now::Other) | None => Status::Changed,
            Some(Now::Unknown) => Status::Unclear,
        })
        .collect()
}

/// Takes kept settings steps back.
pub(crate) fn revert_restore(state: &TuneState, steps: &[&Step]) -> Vec<Status> {
    if on_real_settings() {
        return vec![Status::Refused; steps.len()];
    }
    let system = state.system();
    // Held across, so that a change on the screen cannot come in between.
    let _changes = state.changes();
    changes_of(steps)
        .map(|change| match change.map(|change| tune::restore(system, change)) {
            Some(Ok(())) => Status::Done,
            Some(Err(Refusal::Changed)) | None => Status::Changed,
            Some(Err(_)) => Status::Failed,
        })
        .collect()
}

/// Opens a page of the settings of Windows.
#[tauri::command(async)]
pub fn tune_open(page: String) -> Result<(), String> {
    #[cfg(feature = "lab")]
    if crate::lab::selftest_config().is_some() {
        return Err("locked".to_string());
    }
    tune::open(Page::named(&page).ok_or("missing")?)
}
