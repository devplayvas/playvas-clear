use std::fs;
use std::path::Path;
use std::time::SystemTime;

use playvas_clear_core::cleanup::{self, FileRef, Location, Method, RemoveProgress};
use playvas_clear_core::env::Env;
use playvas_clear_core::history::{self, ItemResult, Ledger, RunResult};
use playvas_clear_core::instance;
use playvas_clear_core::protect::Guard;

fn result(id: &str, files: u64) -> RunResult {
    let mut item = ItemResult::new("temp", "임시 파일", "Temporary files", "delete");
    item.removed_files = files;
    item.removed_bytes = files * 10;
    RunResult::new(id, "cleanup", 5, false, vec![item])
}

fn ledgers(dir: &Path) -> usize {
    fs::read_dir(dir).unwrap().flatten().filter(|entry| entry.file_name().to_string_lossy().starts_with("removal-")).count()
}

/// Removes `count` files with a ledger attached, the way the application does.
fn remove_some(data: &Path, work: &Path, id: &str, count: usize) -> RemoveProgress {
    let local = work.join("Users").join("me").join("AppData").join("Local");
    let root = local.join("D3DSCache");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(work.join("Windows")).unwrap();
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let env = Env::from_pairs([
        ("SystemRoot", text(&work.join("Windows"))),
        ("ProgramFiles", text(&work.join("Program Files"))),
        ("ProgramData", text(&work.join("ProgramData"))),
        ("USERPROFILE", text(&work.join("Users").join("me"))),
        ("LOCALAPPDATA", text(&local)),
        ("APPDATA", text(&local.with_file_name("Roaming"))),
    ]);
    let guard = Guard::new(&env, &[]).unwrap();
    let files: Vec<FileRef> = (0..count)
        .map(|at| {
            let path = root.join(format!("f{at}"));
            fs::write(&path, b"0123456789").unwrap();
            FileRef { size: 10, modified: fs::metadata(&path).unwrap().modified().ok(), path }
        })
        .collect();
    let progress = RemoveProgress::default();
    progress.attach(Ledger::begin(data, id, "cleanup").unwrap());
    progress.begin(&ItemResult::new("shader.cache", "셰이더", "Shader", "delete"));
    let outcome = cleanup::remove(&Location { root, bytes: 0, files }, Method::Delete, &guard, &progress);
    assert_eq!(outcome.removed_files as usize, count, "{outcome:?}");
    progress
}

#[test]
fn what_was_removed_before_the_application_ended_is_in_the_history() {
    let (data, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let before = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis() as u64;
    // The end of the process: no result is ever written.
    std::mem::forget(remove_some(data.path(), work.path(), "1", 3));
    assert!(history::read(data.path()).unwrap().entries.is_empty());
    assert_eq!(history::recover(data.path()), 1);
    let found = history::read(data.path()).unwrap();
    assert_eq!((found.entries.len(), found.damaged), (1, 0));
    let entry = &found.entries[0];
    assert!(entry.interrupted && !entry.cancelled);
    assert_eq!((entry.removed_files, entry.removed_bytes), (3, 30));
    assert_eq!(entry.items[0].name_ko, "셰이더");
    assert!(entry.items[0].paths.is_empty(), "cache files are counted, not named");
    assert!(entry.finished_at + 2_000 >= before);
    assert_eq!(history::recover(data.path()), 0);
    assert_eq!(history::read(data.path()).unwrap().entries.len(), 1);
}

#[test]
fn a_removal_that_ended_leaves_no_ledger() {
    let (data, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let progress = remove_some(data.path(), work.path(), "1", 2);
    let mut done = result("1", 2);
    history::finish(data.path(), progress.detach(), &mut done);
    assert!(done.recorded);
    assert_eq!(ledgers(data.path()), 0);
    assert_eq!(history::recover(data.path()), 0);
}

#[test]
fn a_result_that_was_written_is_not_added_again_from_its_ledger() {
    let (data, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::mem::forget(remove_some(data.path(), work.path(), "1", 2));
    history::finish(data.path(), None, &mut result("1", 2));
    assert_eq!(ledgers(data.path()), 1);
    assert_eq!(history::recover(data.path()), 0);
    assert_eq!(ledgers(data.path()), 0);
    assert_eq!(history::read(data.path()).unwrap().entries.len(), 1);
}

#[test]
fn a_result_that_cannot_be_written_says_so_and_is_added_later() {
    let (data, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let obstacle = data.path().join("history.jsonl");
    fs::create_dir(&obstacle).unwrap();
    let progress = remove_some(data.path(), work.path(), "1", 2);
    let mut done = result("1", 2);
    history::finish(data.path(), progress.detach(), &mut done);
    drop(progress);
    assert!(!done.recorded);
    assert!(history::read(data.path()).is_err(), "unreadable is not empty");
    assert_eq!(history::recover(data.path()), 0);
    assert_eq!(ledgers(data.path()), 1, "kept until it can be added");
    fs::remove_dir(&obstacle).unwrap();
    assert_eq!(history::recover(data.path()), 1);
}

#[test]
fn a_damaged_entry_does_not_take_the_others_along() {
    let data = tempfile::tempdir().unwrap();
    history::finish(data.path(), None, &mut result("1", 1));
    let file = data.path().join("history.jsonl");
    let mut bytes = fs::read(&file).unwrap();
    bytes.extend_from_slice(b"{\"source\":\"\xff\xfe cut off");
    fs::write(&file, bytes).unwrap();
    history::finish(data.path(), None, &mut result("2", 1));
    let found = history::read(data.path()).unwrap();
    assert_eq!(found.damaged, 1);
    assert_eq!(found.entries.iter().map(|entry| entry.id.as_str()).collect::<Vec<_>>(), ["2", "1"]);
}

#[test]
fn entries_of_earlier_versions_are_read() {
    let data = tempfile::tempdir().unwrap();
    fs::write(data.path().join("history.jsonl"), "{\"finished_at\":1,\"cancelled\":false,\"removed_files\":2,\"removed_bytes\":3,\"items\":[]}\n").unwrap();
    let found = history::read(data.path()).unwrap();
    assert_eq!((found.entries.len(), found.damaged), (1, 0));
    assert!(found.entries[0].recorded && !found.entries[0].interrupted && found.entries[0].source == "cleanup");
}

#[test]
fn a_ledger_that_was_cut_off_is_read_up_to_there() {
    let (data, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    drop(remove_some(data.path(), work.path(), "1", 3));
    let file = data.path().join("removal-1.jsonl");
    let bytes = fs::read(&file).unwrap();
    for length in 0..bytes.len() {
        fs::write(&file, &bytes[..length]).unwrap();
        history::recover(data.path());
        let entries = history::read(data.path()).unwrap().entries;
        assert!(entries.iter().all(|entry| entry.removed_files <= 3));
        let _ = fs::remove_file(data.path().join("history.jsonl"));
    }
}

#[test]
fn files_picked_from_a_list_are_named() {
    let data = tempfile::tempdir().unwrap();
    let path = data.path().join("removal-1.jsonl");
    let item = serde_json::to_string(&ItemResult::new("large", "", "", "recycle")).unwrap();
    fs::write(&path, format!("{{\"start\":{{\"source\":\"large\"}}}}\n{{\"item\":{item}}}\n{{\"file\":{{\"rule\":\"large\",\"method\":\"recycle\",\"bytes\":7,\"path\":\"C:\\\\영상.mp4\"}}}}\n")).unwrap();
    assert_eq!(history::recover(data.path()), 1);
    assert_eq!(history::read(data.path()).unwrap().entries[0].items[0].paths, ["C:\\영상.mp4"]);
}

#[test]
fn an_empty_history_is_empty() {
    let data = tempfile::tempdir().unwrap();
    assert!(history::read(data.path()).unwrap().entries.is_empty());
    drop(Ledger::begin(data.path(), "1", "large").unwrap());
    assert_eq!(history::recover(data.path()), 0);
    assert_eq!(ledgers(data.path()), 0);
}

#[test]
fn the_application_is_claimed_once() {
    let data = tempfile::tempdir().unwrap();
    let first = instance::claim(data.path());
    assert!(first.is_some());
    assert!(instance::claim(data.path()).is_none());
    drop(first);
    assert!(instance::claim(data.path()).is_some());
    assert!(instance::claim(&data.path().join("missing")).is_some(), "an unusable lock does not keep the application from starting");
}

/// Takes the lines for which `lost` says so out of a ledger.
fn lose(dir: &Path, lost: impl Fn(usize, &str) -> bool) {
    let file = dir.join("removal-1.jsonl");
    let text = fs::read_to_string(&file).unwrap();
    let kept: Vec<&str> = text.lines().enumerate().filter(|(at, line)| !lost(*at, line)).map(|(_, line)| line).collect();
    fs::write(&file, kept.join("\n") + "\n").unwrap();
}

#[test]
fn a_ledger_without_its_beginning_still_tells_what_was_removed() {
    for lost in [vec![0], vec![1], vec![0, 1]] {
        let (data, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        drop(remove_some(data.path(), work.path(), "1", 3));
        lose(data.path(), |at, _| lost.contains(&at));
        assert_eq!(history::recover(data.path()), 1, "{lost:?}");
        let entry = history::read(data.path()).unwrap().entries.remove(0);
        assert_eq!((entry.removed_files, entry.items[0].rule.as_str(), entry.items[0].method.as_str()), (3, "shader.cache", "delete"), "{lost:?}");
        assert_eq!(entry.source, "cleanup");
    }
}

#[test]
fn files_are_never_counted_for_another_item() {
    let (data, work, more) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let first = fs::read_to_string({
        drop(remove_some(data.path(), work.path(), "1", 1));
        data.path().join("removal-1.jsonl")
    })
    .unwrap();
    drop(remove_some(more.path(), work.path(), "1", 2));
    let second = fs::read_to_string(more.path().join("removal-1.jsonl")).unwrap().replace("shader.cache", "crash.dumps");
    let files: Vec<&str> = second.lines().skip(2).collect();
    fs::write(data.path().join("removal-1.jsonl"), format!("{first}{}\n", files.join("\n"))).unwrap();
    history::recover(data.path());
    let entry = history::read(data.path()).unwrap().entries.remove(0);
    let items: Vec<_> = entry.items.iter().map(|item| (item.rule.as_str(), item.removed_files)).collect();
    assert_eq!(items, [("shader.cache", 1), ("crash.dumps", 2)]);
}

#[test]
fn a_damaged_ledger_is_put_aside_instead_of_removed() {
    let (data, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    drop(remove_some(data.path(), work.path(), "1", 2));
    let file = data.path().join("removal-1.jsonl");
    let mut bytes = fs::read(&file).unwrap();
    bytes.splice(0..0, [0u8, 0, 0, b'\n']);
    fs::write(&file, bytes).unwrap();
    assert_eq!(history::recover(data.path()), 1);
    assert!(!file.exists() && data.path().join("removal-1.damaged").exists());
    assert_eq!(history::recover(data.path()), 0);
}

#[test]
fn a_result_added_later_is_the_result_itself() {
    let (data, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let obstacle = data.path().join("history.jsonl");
    fs::create_dir(&obstacle).unwrap();
    let progress = remove_some(data.path(), work.path(), "1", 2);
    let mut done = result("1", 2);
    done.cancelled = true;
    done.items[0].failed = 4;
    history::finish(data.path(), progress.detach(), &mut done);
    assert!(!done.recorded);
    fs::remove_dir(&obstacle).unwrap();
    history::recover(data.path());
    let entry = history::read(data.path()).unwrap().entries.remove(0);
    assert!(entry.cancelled && !entry.interrupted && entry.recorded);
    assert_eq!(entry.items[0].failed, 4);
}

#[test]
fn a_result_is_written_as_soon_as_that_is_possible() {
    let (data, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let obstacle = data.path().join("history.jsonl");
    fs::create_dir(&obstacle).unwrap();
    let progress = remove_some(data.path(), work.path(), "1", 2);
    let mut done = result("1", 2);
    done.cancelled = true;
    let mut unwritten = Vec::from_iter(history::finish(data.path(), progress.detach(), &mut done));
    history::retry(data.path(), &mut unwritten);
    assert_eq!(unwritten.len(), 1);
    fs::remove_dir(&obstacle).unwrap();
    history::retry(data.path(), &mut unwritten);
    assert!(unwritten.is_empty());
    let entries = history::read(data.path()).unwrap().entries;
    assert!(entries.len() == 1 && entries[0].cancelled && entries[0].recorded);
    assert_eq!(ledgers(data.path()), 0);
}

#[test]
fn entries_added_at_the_same_time_do_not_overwrite_each_other() {
    let data = tempfile::tempdir().unwrap();
    std::thread::scope(|scope| {
        for writer in 0..2 {
            let dir = data.path();
            scope.spawn(move || (0..300).for_each(|at| assert!(history::finish(dir, None, &mut result(&format!("{writer}-{at}"), 1)).is_none())));
        }
    });
    let text = fs::read_to_string(data.path().join("history.jsonl")).unwrap();
    assert_eq!(text.lines().filter(|line| serde_json::from_str::<RunResult>(line).is_ok()).count(), 600);
}

#[test]
fn only_a_lock_that_is_held_allows_recovery() {
    let data = tempfile::tempdir().unwrap();
    assert!(instance::claim(data.path()).unwrap().is_held());
    fs::remove_file(data.path().join("instance.lock")).unwrap();
    fs::create_dir(data.path().join("instance.lock")).unwrap();
    assert!(!instance::claim(data.path()).unwrap().is_held());
}

/// On a disk that is really full, given by its path: what could not be
/// written comes as soon as there is space, and no half entry is left.
#[test]
fn a_full_disk_costs_no_entry() {
    let Some(dir) = std::env::var_os("PLAYVAS_FULL_DISK").map(std::path::PathBuf::from) else {
        eprintln!("skipped: PLAYVAS_FULL_DISK is not set");
        return;
    };
    let work = tempfile::tempdir().unwrap();
    history::finish(&dir, None, &mut result("0", 1));
    let filler = dir.join("filler");
    let mut bytes = Vec::new();
    while fs::write(&filler, { bytes.resize(bytes.len() + 4096, 1); &bytes }).is_ok() {}
    let progress = remove_some(&dir, work.path(), "1", 100);
    let mut done = result("1", 100);
    done.items[0].messages.push("x".repeat(9000));
    history::finish(&dir, None, &mut done);
    assert!(!done.recorded);
    let found = history::read(&dir).unwrap();
    assert_eq!((found.entries.len(), found.damaged), (1, 0), "no half entry");
    fs::remove_file(&filler).unwrap();
    progress.begin(&ItemResult::new("temp", "", "", "delete"));
    drop(progress);
    assert_eq!(history::recover(&dir), 1);
    let found = history::read(&dir).unwrap();
    assert_eq!((found.entries[0].removed_files, found.damaged), (100, 0));
}
