//! Taking changes back later. The Recycle Bin tests use the real Recycle Bin
//! of the machine they run on, and only ever touch items created inside
//! their own temporary directory.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use playvas_clear_core::cleanup::{self, FileRef, Location, Method, RemoveProgress};
use playvas_clear_core::history::{self, ItemResult, Ledger, RunResult};
use playvas_clear_core::organize::{self, Journal, OnConflict, Whereabouts as Placed};
use playvas_clear_core::protect::Guard;
use playvas_clear_core::recycle::{self, Sent, Whereabouts};
use playvas_clear_core::revert::{self, Kept, State, Status, Step, World};
use playvas_clear_core::tune::{Change, Item, Setting};

mod protect_env {
    include!("support/protect_env.rs");
}

fn purge_below(dir: &Path) {
    let dir = dir.canonicalize().unwrap();
    let dir = dir.to_string_lossy().trim_start_matches(r"\\?\").to_lowercase();
    let items: Vec<_> = trash::os_limited::list()
        .unwrap()
        .into_iter()
        .filter(|item| item.original_path().to_string_lossy().to_lowercase().starts_with(&dir))
        .collect();
    if !items.is_empty() {
        trash::os_limited::purge_all(items).unwrap();
    }
}

#[test]
fn the_file_that_was_sent_comes_back_not_a_later_one_of_the_same_name() {
    let work = tempfile::tempdir().unwrap();
    let file = work.path().join("report.txt");
    fs::write(&file, b"first").unwrap();
    let first = recycle::send_one(&file).unwrap();
    assert_eq!(first.bytes, Some(5));
    // Another file of the same name, removed later: the latest one.
    fs::write(&file, b"the second one").unwrap();
    let second = recycle::send_one(&file).unwrap();
    assert_eq!(recycle::whereabouts(&[first.clone(), second]).unwrap(), [Whereabouts::InBin, Whereabouts::InBin]);

    assert_eq!(recycle::restore_sent(std::slice::from_ref(&first)).unwrap(), [Ok(())]);
    assert_eq!(fs::read(&file).unwrap(), b"first");
    // Back already: its place is taken by itself now, and nothing is replaced.
    assert_eq!(recycle::restore_sent(&[first]).unwrap(), [Err(Whereabouts::Gone)]);
    assert_eq!(fs::read(&file).unwrap(), b"first");
    purge_below(work.path());
}

#[test]
fn nothing_is_replaced_and_what_is_gone_is_said() {
    let work = tempfile::tempdir().unwrap();
    let file = work.path().join("photo.jpg");
    fs::write(&file, b"photo").unwrap();
    let sent = recycle::send_one(&file).unwrap();
    fs::write(&file, b"new").unwrap();
    assert_eq!(recycle::whereabouts(std::slice::from_ref(&sent)).unwrap(), [Whereabouts::Occupied]);
    assert_eq!(recycle::restore_sent(std::slice::from_ref(&sent)).unwrap(), [Err(Whereabouts::Occupied)]);
    assert_eq!(fs::read(&file).unwrap(), b"new");

    purge_below(work.path());
    assert_eq!(recycle::whereabouts(std::slice::from_ref(&sent)).unwrap(), [Whereabouts::Gone]);
    // Sent at another time, or of another size: not this one.
    let other = Sent { from: sent.from - 3600, to: sent.to - 3600, ..sent.clone() };
    assert_eq!(recycle::whereabouts(&[other]).unwrap(), [Whereabouts::Gone]);
}

#[test]
fn two_items_that_cannot_be_told_apart_are_left_alone() {
    let work = tempfile::tempdir().unwrap();
    let file = work.path().join("same.txt");
    fs::write(&file, b"same").unwrap();
    let one = recycle::send_one(&file).unwrap();
    fs::write(&file, b"same").unwrap();
    let two = recycle::send_one(&file).unwrap();
    let both = Sent { from: one.from.min(two.from), to: one.to.max(two.to), ..one };
    assert_eq!(recycle::restore_sent(&[both]).unwrap(), [Err(Whereabouts::Unclear)]);
    assert!(!file.exists());
    purge_below(work.path());
}

/// Steps as numbers: where each stands, and what restoring does.
struct Fake {
    status: RefCell<Vec<Status>>,
    restored: RefCell<Vec<i64>>,
}

fn number(step: &Step) -> usize {
    match step {
        Step::Recycled(sent) => sent.from as usize,
        _ => unreachable!(),
    }
}

impl World for Fake {
    fn status(&self, steps: &[&Step]) -> Vec<Status> {
        steps.iter().map(|step| self.status.borrow()[number(step)]).collect()
    }
    fn restore(&self, steps: &[&Step]) -> Vec<Status> {
        steps
            .iter()
            .map(|step| {
                self.restored.borrow_mut().push(number(step) as i64);
                if number(step) == 4 { Status::Failed } else { Status::Done }
            })
            .collect()
    }
}

fn kept(count: usize) -> Vec<Kept> {
    (0..count).map(|at| Kept { step: Step::Recycled(Sent { path: PathBuf::from(format!("/f{at}")), bytes: Some(1), from: at as i64, to: at as i64 }), state: State::Open }).collect()
}

#[test]
fn only_picked_open_steps_that_are_ready_are_taken_back_latest_first() {
    let mut steps = kept(6);
    steps[5].state = State::Restored;
    let world = Fake { status: RefCell::new(vec![Status::Ready, Status::Ready, Status::Gone, Status::Occupied, Status::Ready, Status::Ready]), restored: RefCell::new(Vec::new()) };
    let planned = revert::plan(&steps, &world);
    assert_eq!(planned.iter().map(|one| (one.index, one.status)).collect::<Vec<_>>(), [(0, Status::Ready), (1, Status::Ready), (2, Status::Gone), (3, Status::Occupied), (4, Status::Ready)]);

    let outcome = revert::run(&mut steps, &[0, 2, 3, 4, 5, 0], &world);
    assert_eq!(*world.restored.borrow(), [4, 0], "latest first, only what is ready");
    assert_eq!(outcome.restored, 1);
    assert_eq!(outcome.not, [(3, Status::Occupied), (2, Status::Gone), (4, Status::Failed)]);
    let states: Vec<State> = steps.iter().map(|kept| kept.state).collect();
    // What is gone is given up; what may change is left to be tried again.
    assert_eq!(states, [State::Restored, State::Open, State::GivenUp, State::Open, State::Open, State::Restored]);
    assert_eq!(revert::summary(&steps), revert::Summary { open: 3, restored: 2, given_up: 1 });
}

#[test]
fn a_step_taken_back_elsewhere_counts_as_restored() {
    let mut steps = kept(1);
    let world = Fake { status: RefCell::new(vec![Status::Done]), restored: RefCell::new(Vec::new()) };
    assert_eq!(revert::run(&mut steps, &[0], &world).restored, 1);
    assert!(world.restored.borrow().is_empty());
    assert_eq!(steps[0].state, State::Restored);
}

#[test]
fn steps_are_kept_across_starts_and_ids_are_checked() {
    let data = tempfile::tempdir().unwrap();
    assert_eq!(revert::load(data.path(), "1-2").unwrap(), None);
    let tune = Step::Tune(Change { item: Item::PowerPlan, before: Setting::Plan(1 << 100), after: Setting::Plan(7) });
    revert::add(data.path(), "1-2", [tune.clone()]).unwrap();
    revert::add(data.path(), "1-2", kept(1).into_iter().map(|kept| kept.step)).unwrap();
    let back = revert::load(data.path(), "1-2").unwrap().unwrap();
    assert_eq!(back.len(), 2);
    assert_eq!(back[0].step, tune);
    for wrong in ["", "../x", "a/b", "a\\b", "a.json"] {
        assert!(revert::add(data.path(), wrong, [tune.clone()]).is_err(), "{wrong}");
        assert_eq!(revert::load(data.path(), wrong).unwrap(), None);
    }
    fs::write(data.path().join("revert").join("9.json"), b"{").unwrap();
    assert!(revert::load(data.path(), "9").is_err(), "damaged is not empty");
}

#[test]
fn an_entry_written_again_takes_the_place_of_the_earlier_one() {
    let data = tempfile::tempdir().unwrap();
    let mut first = RunResult::change("s1", "startup", 10);
    first.names = vec!["Steam".into()];
    history::note(data.path(), &first).unwrap();
    history::note(data.path(), &RunResult::change("o1", "organize", 20)).unwrap();
    let mut later = RunResult::change("s1", "startup", 30);
    later.names = vec!["Steam".into(), "KakaoTalk".into()];
    history::note(data.path(), &later).unwrap();
    revert::add(data.path(), "s1", kept(2).into_iter().map(|kept| kept.step)).unwrap();

    let read = history::read(data.path()).unwrap();
    assert_eq!(read.entries.len(), 2);
    let startup = read.entries.iter().find(|entry| entry.id == "s1").unwrap();
    assert_eq!(startup.names, ["Steam", "KakaoTalk"]);
    assert_eq!(startup.finished_at, 30);
    assert_eq!(startup.revert, Some(revert::Summary { open: 2, restored: 0, given_up: 0 }));
    assert_eq!(read.entries.iter().find(|entry| entry.id == "o1").unwrap().revert, None);
    // What is kept to take it back is not written into the history itself.
    assert!(!fs::read_to_string(data.path().join("history.jsonl")).unwrap().contains("revert"));
}

/// Sends files to the Recycle Bin with a ledger attached, as the application does.
fn recycle_some(data: &Path, work: &Path, id: &str) -> (RemoveProgress, Vec<PathBuf>) {
    let root = work.join("Videos");
    fs::create_dir_all(&root).unwrap();
    let guard = Guard::new(&protect_env::environment(&work.join("sys")), &[]).unwrap();
    let paths: Vec<PathBuf> = (0..3).map(|at| root.join(format!("clip{at}.mp4"))).collect();
    let files = paths
        .iter()
        .map(|path| {
            fs::write(path, b"0123456789").unwrap();
            FileRef { size: 10, modified: fs::metadata(path).unwrap().modified().ok(), path: path.clone() }
        })
        .collect();
    let progress = RemoveProgress::default();
    progress.attach(Ledger::begin(data, id, "large").unwrap());
    progress.begin(&ItemResult::new("large", "", "", "recycle"));
    let outcome = cleanup::remove(&Location { root, bytes: 0, files }, Method::Recycle, &guard, &progress);
    assert_eq!(outcome.removed_files, 3, "{outcome:?}");
    (progress, paths)
}

#[test]
fn every_file_sent_by_a_removal_is_kept_to_be_taken_back() {
    let data = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let (progress, paths) = recycle_some(data.path(), work.path(), "r1");
    let mut done = RunResult::new("r1", "large", 5, false, Vec::new());
    history::finish(data.path(), progress.detach(), &mut done);
    let kept = revert::load(data.path(), "r1").unwrap().unwrap();
    assert_eq!(kept.len(), 3);
    let sent: Vec<Sent> = kept.into_iter().map(|kept| match kept.step {
        Step::Recycled(sent) => sent,
        other => panic!("{other:?}"),
    }).collect();
    assert!(paths.iter().all(|path| sent.iter().any(|one| one.path.file_name() == path.file_name() && one.bytes == Some(10))));
    assert_eq!(recycle::restore_sent(&sent).unwrap(), [Ok(()), Ok(()), Ok(())]);
    assert!(paths.iter().all(|path| path.exists()));
    purge_below(work.path());
}

#[test]
fn a_removal_cut_off_keeps_what_it_sent_as_well() {
    let data = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let (progress, _) = recycle_some(data.path(), work.path(), "r2");
    // The application ends here: the ledger is all there is.
    drop(progress);
    assert_eq!(history::recover(data.path()), 1);
    assert_eq!(revert::load(data.path(), "r2").unwrap().unwrap().len(), 3);
    assert_eq!(history::read(data.path()).unwrap().entries[0].revert, Some(revert::Summary { open: 3, restored: 0, given_up: 0 }));
    purge_below(work.path());
}

#[test]
fn where_an_organized_entry_is_now() {
    let work = tempfile::tempdir().unwrap();
    let guard = Guard::new(&protect_env::environment(&work.path().join("sys")), &[]).unwrap();
    let (from, into) = (work.path().join("a.txt"), work.path().join("box"));
    fs::write(&from, b"text").unwrap();
    fs::create_dir(&into).unwrap();
    let mut journal = Journal::default();
    let step = journal.begin();
    let to = organize::move_into(&from, &into, OnConflict::Refuse, &guard).unwrap();
    let record = journal.record(step, organize::Action::Move, &from, &to);
    // Kept as text and read back after a restart.
    let record: organize::Record = serde_json::from_str(&serde_json::to_string(&record).unwrap()).unwrap();
    assert_eq!(organize::whereabouts(&record), Placed::AsLeft);
    fs::write(&from, b"other").unwrap();
    assert_eq!(organize::whereabouts(&record), Placed::Occupied);
    fs::remove_file(&from).unwrap();
    fs::write(&to, b"changed!").unwrap();
    assert_eq!(organize::whereabouts(&record), Placed::Changed);
    fs::remove_file(&to).unwrap();
    assert_eq!(organize::whereabouts(&record), Placed::Gone);

    // Taken back elsewhere, for instance on the organizer screen.
    let step = journal.begin();
    fs::write(&from, b"again").unwrap();
    let to = organize::move_into(&from, &into, OnConflict::Refuse, &guard).unwrap();
    let record = journal.record(step, organize::Action::Move, &from, &to);
    assert_eq!(journal.undo_last(&guard).restored, 1);
    assert_eq!(organize::whereabouts(&record), Placed::Back);
}

#[test]
fn an_entry_goes_back_into_a_protected_folder_but_never_out_of_one() {
    let work = tempfile::tempdir().unwrap();
    let env = protect_env::environment(&work.path().join("sys"));
    let (home, out) = (work.path().join("photos"), work.path().join("sorted"));
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&out).unwrap();
    let from = home.join("a.jpg");
    fs::write(&from, b"jpg").unwrap();
    let mut journal = Journal::default();
    let step = journal.begin();
    let to = organize::move_into(&from, &out, OnConflict::Refuse, &Guard::new(&env, &[]).unwrap()).unwrap();
    let record = journal.record(step, organize::Action::Move, &from, &to);
    // Its old folder is protected afterwards: going back is allowed.
    organize::undo_record(&record, &Guard::new(&env, std::slice::from_ref(&home)).unwrap()).unwrap();
    assert!(from.exists() && !to.exists());

    let step = journal.begin();
    let to = organize::move_into(&from, &out, OnConflict::Refuse, &Guard::new(&env, &[]).unwrap()).unwrap();
    let record = journal.record(step, organize::Action::Move, &from, &to);
    // Where it is now is protected: it stays.
    assert!(organize::undo_record(&record, &Guard::new(&env, std::slice::from_ref(&out)).unwrap()).is_err());
    assert!(to.exists());
}

#[test]
fn changes_of_the_same_thing_are_joined_and_back_as_before_is_nothing_to_take_back() {
    let data = tempfile::tempdir().unwrap();
    let off = Step::Tune(Change { item: Item::DragContents, before: Setting::On(true), after: Setting::On(false) });
    let on = Step::Tune(Change { item: Item::DragContents, before: Setting::On(false), after: Setting::On(true) });
    let plan = Step::Tune(Change { item: Item::PowerPlan, before: Setting::Plan(1), after: Setting::Plan(2) });
    let again = Step::Tune(Change { item: Item::PowerPlan, before: Setting::Plan(2), after: Setting::Plan(3) });
    revert::add(data.path(), "t", [off, plan]).unwrap();
    revert::add(data.path(), "t", [on, again]).unwrap();
    let kept = revert::load(data.path(), "t").unwrap().unwrap();
    assert_eq!(kept.len(), 2);
    // Switched off and on again: as before, nothing to take back.
    assert_eq!(kept[0].state, State::Restored);
    // Changed twice: taken back to how it was first.
    assert_eq!(kept[1].step, Step::Tune(Change { item: Item::PowerPlan, before: Setting::Plan(1), after: Setting::Plan(3) }));
    assert_eq!(kept[1].state, State::Open);
}

#[test]
fn a_name_changed_twice_goes_back_to_the_first() {
    let work = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let guard = Guard::new(&protect_env::environment(&work.path().join("sys")), &[]).unwrap();
    let a = work.path().join("a.txt");
    fs::write(&a, b"text").unwrap();
    let mut journal = Journal::default();
    let mut rename = |from: &Path, name: &str| {
        let step = journal.begin();
        let to = organize::rename(from, name, &guard).unwrap();
        revert::add(data.path(), "o", [Step::Organized(journal.record(step, organize::Action::Rename, from, &to))]).unwrap();
        to
    };
    let b = rename(&a, "b.txt");
    let c = rename(&b, "c.txt");
    let kept = revert::load(data.path(), "o").unwrap().unwrap();
    assert_eq!(kept.len(), 1);
    let Step::Organized(record) = &kept[0].step else { panic!() };
    assert_eq!((record.from.file_name().unwrap(), record.to.file_name().unwrap()), (std::ffi::OsStr::new("a.txt"), std::ffi::OsStr::new("c.txt")));
    rename(&c, "a.txt");
    assert_eq!(revert::load(data.path(), "o").unwrap().unwrap()[0].state, State::Restored);
}

#[test]
fn what_was_added_while_taking_back_is_kept() {
    let data = tempfile::tempdir().unwrap();
    revert::add(data.path(), "r", kept(2).into_iter().map(|kept| kept.step)).unwrap();
    let before = revert::load(data.path(), "r").unwrap().unwrap();
    let mut taken = before.clone();
    taken[1].state = State::Restored;
    // Meanwhile a screen adds a step.
    revert::add(data.path(), "r", kept(3).into_iter().skip(2).map(|kept| kept.step)).unwrap();
    revert::record_outcome(data.path(), "r", &taken, &before).unwrap();
    let now = revert::load(data.path(), "r").unwrap().unwrap();
    assert_eq!(now.iter().map(|kept| kept.state).collect::<Vec<_>>(), [State::Open, State::Restored, State::Open]);
}
