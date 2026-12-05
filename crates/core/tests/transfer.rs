//! Copying, and moving to another drive. These tests use the real Recycle
//! Bin of the machine they run on, for items created inside their own
//! temporary directory only, which they remove from it again.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use playvas_clear_core::env::Env;
use playvas_clear_core::organize::{self, Action, Journal, Refusal, Whereabouts};
use playvas_clear_core::protect::Guard;
use playvas_clear_core::transfer::{self, Tally, Watch};

/// A made-up Windows layout below `base`, with real directories.
fn guard(base: &Path) -> Guard {
    let profile = base.join("Users").join("me");
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    for folder in ["Windows/System32", "Program Files/App", "Users/me/Documents", "Users/me/Downloads", "Users/me/OneDrive/Docs", "Users/me/AppData/Local", "Users/me/AppData/Roaming", "Work"] {
        fs::create_dir_all(base.join(folder)).unwrap();
    }
    let env = Env::from_pairs([
        ("SystemRoot", text(base.join("Windows"))),
        ("ProgramFiles", text(base.join("Program Files"))),
        ("ProgramData", text(base.join("ProgramData"))),
        ("USERPROFILE", text(profile.clone())),
        ("LOCALAPPDATA", text(profile.join("AppData").join("Local"))),
        ("APPDATA", text(profile.join("AppData").join("Roaming"))),
        ("OneDrive", text(profile.join("OneDrive"))),
    ]);
    Guard::new(&env, &[]).unwrap()
}

fn base(dir: &tempfile::TempDir) -> PathBuf {
    let real = fs::canonicalize(dir.path()).unwrap();
    let text = real.to_string_lossy();
    PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text).to_string())
}

/// Permanently removes what a test sent to the Recycle Bin, and only that.
fn purge_below(dir: &Path) {
    let dir = dir.to_string_lossy().to_lowercase();
    let items: Vec<_> = trash::os_limited::list().unwrap().into_iter().filter(|item| item.original_path().to_string_lossy().to_lowercase().starts_with(&dir)).collect();
    if !items.is_empty() {
        trash::os_limited::purge_all(items).unwrap();
    }
}

#[derive(Default)]
struct Counter {
    bytes: AtomicU64,
    stop_after: Option<u64>,
    stop: AtomicBool,
}

impl Watch for Counter {
    fn advance(&self, bytes: u64) {
        let now = self.bytes.fetch_add(bytes, Ordering::SeqCst) + bytes;
        if self.stop_after.is_some_and(|limit| now >= limit) {
            self.stop.store(true, Ordering::SeqCst);
        }
    }
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
}

fn go() -> Counter {
    Counter::default()
}

/// A folder with files at two levels and an empty folder: 2 files, 500 000 bytes.
fn album(parent: &Path) -> PathBuf {
    let album = parent.join("album");
    fs::create_dir_all(album.join("2025")).unwrap();
    fs::write(album.join("a.jpg"), vec![1u8; 300_000]).unwrap();
    fs::write(album.join("2025").join("b.jpg"), vec![2u8; 200_000]).unwrap();
    fs::create_dir(album.join("empty")).unwrap();
    album
}

fn names(dir: &Path) -> Vec<String> {
    let mut found: Vec<String> = fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
    found.sort();
    found
}

#[test]
fn a_folder_is_copied_with_everything_in_it_and_the_original_stays() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let source = album(&base.join("Users/me/Downloads"));
    let target = base.join("Work");
    let counter = go();
    let to = transfer::copy_into(&source, &target, &guard, &counter).unwrap();
    assert_eq!(to, target.join("album"));
    assert_eq!(transfer::tally(&to).unwrap(), Tally { files: 2, folders: 3, bytes: 500_000, links: 0 });
    assert_eq!(fs::read(to.join("2025/b.jpg")).unwrap(), vec![2u8; 200_000]);
    assert_eq!(counter.bytes.load(Ordering::SeqCst), 500_000);
    assert_eq!(transfer::tally(&source).unwrap().bytes, 500_000);
}

#[test]
fn nothing_is_replaced_and_a_taken_name_gets_a_number_also_in_the_same_folder() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let work = base.join("Work");
    let note = work.join("note.txt");
    fs::write(&note, "mine").unwrap();
    assert_eq!(transfer::copy_into(&note, &work, &guard, &go()).unwrap().file_name().unwrap(), "note (2).txt");
    assert_eq!(transfer::copy_into(&note, &work, &guard, &go()).unwrap().file_name().unwrap(), "note (3).txt");
    assert_eq!(fs::read_to_string(&note).unwrap(), "mine");

    let source = album(&base.join("Users/me/Downloads"));
    fs::create_dir(work.join("album")).unwrap();
    fs::write(work.join("album/keep.txt"), "keep").unwrap();
    assert_eq!(transfer::copy_into(&source, &work, &guard, &go()).unwrap().file_name().unwrap(), "album (2)");
    assert_eq!(names(&work.join("album")), ["keep.txt"]);
}

#[test]
fn a_folder_cannot_be_copied_into_itself() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let source = album(&base.join("Work"));
    assert_eq!(transfer::copy_into(&source, &source.join("2025"), &guard, &go()), Err(Refusal::IntoItself));
    assert_eq!(transfer::copy_into(&source, &source, &guard, &go()), Err(Refusal::IntoItself));
    assert_eq!(names(&source.join("2025")), ["b.jpg"]);
}

#[test]
fn a_stopped_copy_leaves_nothing_behind_and_touches_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let source = album(&base.join("Users/me/Downloads"));
    let target = base.join("Work");
    fs::write(target.join("other.txt"), "other").unwrap();
    let counter = Counter { stop_after: Some(100_000), ..Counter::default() };
    assert_eq!(transfer::copy_into(&source, &target, &guard, &counter), Err(Refusal::Cancelled));
    assert_eq!(names(&target), ["other.txt"]);
    assert_eq!(transfer::tally(&source).unwrap().bytes, 500_000);
}

#[test]
fn protected_places_are_neither_copied_from_nor_filled() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let system = base.join("Windows/System32/kernel.dll");
    fs::write(&system, "x").unwrap();
    assert!(matches!(transfer::copy_into(&system, &base.join("Work"), &guard, &go()), Err(Refusal::Protected(_))));
    let note = base.join("Work/note.txt");
    fs::write(&note, "x").unwrap();
    assert!(matches!(transfer::copy_into(&note, &base.join("Program Files/App"), &guard, &go()), Err(Refusal::IntoProtected(_))));
    assert_eq!(names(&base.join("Program Files/App")), Vec::<String>::new());
    assert_eq!(names(&base.join("Work")), ["note.txt"]);
}

#[test]
fn a_copy_may_leave_a_synchronized_folder_and_a_move_may_not() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let synced = base.join("Users/me/OneDrive/Docs/plan.docx");
    fs::write(&synced, "plan").unwrap();
    assert!(transfer::copy_into(&synced, &base.join("Work"), &guard, &go()).is_ok());
    assert_eq!(transfer::transfer_into(&synced, &base.join("Users/me/Documents"), &guard, &go()).unwrap_err(), Refusal::LeavesCloud);
    assert!(synced.is_file());
}

#[cfg(unix)]
#[test]
fn neither_a_copy_nor_a_move_takes_a_folder_that_holds_links() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let source = album(&base.join("Users/me/Downloads"));
    std::os::unix::fs::symlink(base.join("Windows"), source.join("shortcut")).unwrap();
    assert_eq!(transfer::copy_into(&source, &base.join("Work"), &guard, &go()).unwrap_err(), Refusal::Link);
    assert!(names(&base.join("Work")).is_empty());
    assert_eq!(transfer::transfer_into(&source, &base.join("Users/me/Documents"), &guard, &go()).unwrap_err(), Refusal::Link);
    assert!(source.join("a.jpg").is_file());
}

#[cfg(unix)]
#[test]
fn a_folder_is_not_copied_into_itself_through_a_link_either() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let source = album(&base.join("Users/me/Downloads"));
    let way_in = base.join("Work/way-in");
    std::os::unix::fs::symlink(source.join("2025"), &way_in).unwrap();
    assert_eq!(transfer::copy_into(&source, &way_in, &guard, &go()).unwrap_err(), Refusal::IntoItself);
    assert_eq!(names(&source.join("2025")), ["b.jpg"]);
}

/// Writes other bytes of the same length into a file and gives it another time.
fn rewrite(path: &Path) -> bool {
    let length = fs::metadata(path).map(|metadata| metadata.len()).unwrap_or(0) as usize;
    let Ok(file) = fs::OpenOptions::new().write(true).open(path) else { return false };
    use std::io::Write;
    let written = (&file).write_all(&vec![9u8; length]).is_ok();
    written && file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(86_400)).is_ok()
}

/// Changes the files of a folder once the first bytes have been copied.
struct Meddler {
    folder: PathBuf,
    done: AtomicBool,
    changed: AtomicU64,
}

impl Watch for Meddler {
    fn advance(&self, _: u64) {
        if !self.done.swap(true, Ordering::SeqCst) {
            // The file being copied may be held open; the others are not.
            for file in [self.folder.join("a.jpg"), self.folder.join("2025/b.jpg")] {
                if rewrite(&file) {
                    self.changed.fetch_add(1, Ordering::SeqCst);
                }
            }
        }
    }
    fn stopped(&self) -> bool {
        false
    }
}

#[test]
fn a_move_whose_original_changes_to_the_same_size_while_it_is_copied_keeps_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let source = album(&base.join("Users/me/Downloads"));
    let target = base.join("Work");
    let meddler = Meddler { folder: source.clone(), done: AtomicBool::new(false), changed: AtomicU64::new(0) };
    assert_eq!(transfer::transfer_into(&source, &target, &guard, &meddler).unwrap_err(), Refusal::Changed);
    assert!(meddler.changed.load(Ordering::SeqCst) >= 1);
    assert_eq!(transfer::tally(&source).unwrap().files, 2);
    assert!(names(&target).is_empty(), "{:?}", names(&target));
    // A copy that is no copy of one moment of the original is not kept either.
    let meddler = Meddler { folder: source.clone(), done: AtomicBool::new(false), changed: AtomicU64::new(0) };
    assert_eq!(transfer::copy_into(&source, &target, &guard, &meddler).unwrap_err(), Refusal::Changed);
    assert!(names(&target).is_empty());
    purge_below(&base);
}

#[test]
fn a_copied_folder_changed_inside_to_the_same_size_is_not_taken_back() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let source = album(&base.join("Users/me/Downloads"));
    let mut journal = Journal::default();
    let step = journal.begin();
    let copy = transfer::copy_into(&source, &base.join("Work"), &guard, &go()).unwrap();
    let record = journal.record(step, Action::Copy, &source, &copy);
    assert!(rewrite(&copy.join("2025/b.jpg")));
    assert_eq!(organize::whereabouts(&record), Whereabouts::Changed);
    assert_eq!(journal.undo_last(&guard).failed, vec![(copy.clone(), Refusal::Changed)]);
    assert_eq!(fs::read(copy.join("2025/b.jpg")).unwrap(), vec![9u8; 200_000]);
    purge_below(&base);
}

#[test]
fn a_file_copied_onto_the_name_of_an_empty_folder_gets_a_number_and_the_folder_stays() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let report = base.join("Users/me/Downloads/report");
    fs::write(&report, "text").unwrap();
    fs::create_dir(base.join("Work/report")).unwrap();
    let to = transfer::copy_into(&report, &base.join("Work"), &guard, &go()).unwrap();
    assert_eq!(to, base.join("Work/report (2)"));
    assert!(base.join("Work/report").is_dir());
    // And a stopped copy there leaves the folder too.
    let stop = Counter { stop: AtomicBool::new(true), ..Counter::default() };
    assert_eq!(transfer::copy_into(&report, &base.join("Work"), &guard, &stop).unwrap_err(), Refusal::Cancelled);
    assert!(base.join("Work/report").is_dir());
}

#[test]
fn the_original_of_a_move_waits_in_the_recycle_bin_as_something_the_history_can_take_back() {
    use playvas_clear_core::revert::{self, Kept, State, Step};
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let note = base.join("Users/me/Downloads/note.txt");
    fs::write(&note, "mine").unwrap();
    let mut journal = Journal::default();
    let step = journal.begin();
    let moved = transfer::transfer_into(&note, &base.join("Work"), &guard, &go()).unwrap();
    let sent = moved.sent.clone();
    let record = journal.record_transfer(step, &note, &moved.to, moved.source, moved.sent);
    let data = base.join("data");
    fs::create_dir(&data).unwrap();
    revert::save(&data, "1", &[Kept { step: Step::Organized(record), state: State::Open }]).unwrap();
    assert_eq!(playvas_clear_core::bin::open_sent(&data), vec![sent]);
    purge_below(&base);
}

#[test]
fn taking_back_a_copy_sends_the_copy_to_the_recycle_bin_unless_it_changed() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let note = base.join("Users/me/Downloads/note.txt");
    fs::write(&note, "mine").unwrap();
    let mut journal = Journal::default();

    let step = journal.begin();
    let copy = transfer::copy_into(&note, &base.join("Work"), &guard, &go()).unwrap();
    let record = journal.record(step, Action::Copy, &note, &copy);
    assert_eq!(journal.summary().copies, 1);
    assert_eq!(organize::whereabouts(&record), Whereabouts::AsLeft);
    assert_eq!(journal.undo_last(&guard).restored, 1);
    assert!(!copy.exists());
    assert_eq!(fs::read_to_string(&note).unwrap(), "mine");
    assert_eq!(organize::whereabouts(&record), Whereabouts::Back);

    // A copy written to since is the user's now: it stays.
    let step = journal.begin();
    let copy = transfer::copy_into(&note, &base.join("Work"), &guard, &go()).unwrap();
    journal.record(step, Action::Copy, &note, &copy);
    fs::write(&copy, "changed afterwards").unwrap();
    let report = journal.undo_last(&guard);
    assert_eq!(report.failed, vec![(copy.clone(), Refusal::Changed)]);
    assert_eq!(fs::read_to_string(&copy).unwrap(), "changed afterwards");
    purge_below(&base);
}

#[test]
fn a_move_sends_the_original_to_the_recycle_bin_and_taking_it_back_restores_it_first() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let source = album(&base.join("Users/me/Downloads"));
    let target = base.join("Work");
    let mut journal = Journal::default();

    let step = journal.begin();
    let moved = transfer::transfer_into(&source, &target, &guard, &go()).unwrap();
    assert!(!source.exists());
    assert_eq!(transfer::tally(&moved.to).unwrap().bytes, 500_000);
    let record = journal.record_transfer(step, &source, &moved.to, moved.source, moved.sent);
    assert_eq!(journal.summary().moves, 1);
    assert_eq!(organize::whereabouts(&record), Whereabouts::AsLeft);

    // Kept for later, as the history keeps it, and read back.
    let kept: organize::Record = serde_json::from_str(&serde_json::to_string(&record).unwrap()).unwrap();
    assert_eq!(kept, record);

    assert_eq!(journal.undo_last(&guard).restored, 1);
    assert_eq!(transfer::tally(&source).unwrap(), Tally { files: 2, folders: 3, bytes: 500_000, links: 0 });
    assert!(!moved.to.exists());
    assert_eq!(organize::whereabouts(&record), Whereabouts::Back);
    purge_below(&base);
}

#[test]
fn a_move_whose_original_cannot_be_brought_back_keeps_the_copy() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let note = base.join("Users/me/Downloads/note.txt");
    fs::write(&note, "mine").unwrap();
    let mut journal = Journal::default();
    let step = journal.begin();
    let moved = transfer::transfer_into(&note, &base.join("Work"), &guard, &go()).unwrap();
    journal.record_transfer(step, &note, &moved.to, moved.source, moved.sent);
    // The Recycle Bin was emptied of it.
    purge_below(&base);
    let report = journal.undo_last(&guard);
    assert_eq!(report.failed, vec![(moved.to.clone(), Refusal::Missing)]);
    assert_eq!(fs::read_to_string(&moved.to).unwrap(), "mine");

    // Something else took the old place: nothing is replaced, the copy stays.
    let step = journal.begin();
    let again = transfer::transfer_into(&moved.to, &base.join("Users/me/Documents"), &guard, &go()).unwrap();
    journal.record_transfer(step, &moved.to, &again.to, again.source, again.sent);
    fs::write(&moved.to, "another file").unwrap();
    let report = journal.undo_last(&guard);
    assert_eq!(report.failed, vec![(again.to.clone(), Refusal::Exists)]);
    assert_eq!(fs::read_to_string(&again.to).unwrap(), "mine");
    assert_eq!(fs::read_to_string(&moved.to).unwrap(), "another file");
    purge_below(&base);
}

#[test]
fn what_entries_hold_is_counted_for_the_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let source = album(&base.join("Work"));
    let total = transfer::measure(&[source.clone(), source.join("a.jpg"), base.join("missing")]);
    assert_eq!((total.files, total.bytes), (3, 800_000));
}

#[test]
fn measuring_stops_when_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let source = album(&base.join("Work"));
    let asked = std::cell::Cell::new(0);
    let stopped = || {
        asked.set(asked.get() + 1);
        asked.get() > 2
    };
    assert_eq!(transfer::measure_until(&[source.clone(), source.clone()], &stopped), None);
    assert!(asked.get() < 10, "{}", asked.get());
    assert_eq!(transfer::measure_until(&[source.clone()], &|| false).map(|found| found.files), Some(2));
}

#[test]
fn a_folder_nested_thousands_of_levels_deep_is_refused_without_ending_the_program() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let top = base.join("Users/me/Downloads/deep");
    let mut deep = top.clone();
    for _ in 0..1500 {
        deep.push("d");
    }
    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join("x.txt"), "x").unwrap();
    assert!(transfer::tally(&top).is_err());
    assert_eq!(transfer::measure(&[top.clone()]), Tally::default());
    assert!(transfer::copy_into(&top, &base.join("Work"), &guard, &go()).is_err());
    assert!(transfer::transfer_into(&top, &base.join("Users/me/Documents"), &guard, &go()).is_err());
    assert!(names(&base.join("Work")).is_empty());
    assert!(deep.join("x.txt").is_file());
    // Moving it within the drive is refused too: it cannot be looked through.
    let moved = organize::move_into(&top, &base.join("Users/me/Documents"), organize::OnConflict::Refuse, &guard);
    assert!(matches!(moved, Err(Refusal::Failed(_))), "{moved:?}");
    assert!(deep.join("x.txt").is_file());
    let _ = fs::remove_dir_all(&top);
}

#[cfg(windows)]
#[test]
fn neither_a_copy_nor_a_move_takes_a_folder_that_holds_a_junction() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let source = album(&base.join("Users/me/Downloads"));
    // `cmd` reads a forward slash as the start of an option.
    let native = |path: PathBuf| path.to_string_lossy().replace('/', "\\");
    let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(native(source.join("way"))).arg(native(base.join("Windows"))).output().unwrap();
    assert!(made.status.success(), "mklink failed: {made:?}");
    assert_eq!(transfer::copy_into(&source, &base.join("Work"), &guard, &go()).unwrap_err(), Refusal::Link);
    assert_eq!(transfer::transfer_into(&source, &base.join("Users/me/Documents"), &guard, &go()).unwrap_err(), Refusal::Link);
    assert!(names(&base.join("Work")).is_empty());
    assert!(source.join("a.jpg").is_file());
    fs::remove_dir(source.join("way")).unwrap();
}
