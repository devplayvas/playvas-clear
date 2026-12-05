//! Removing entries from the folder organizer. These tests use the Recycle
//! Bin of the computer they run on, and only ever send entries of their own
//! temporary directory there; every test brings back what it sent.

use std::fs;
use std::path::{Path, PathBuf};

use playvas_clear_core::discard::{self, Look};
use playvas_clear_core::env::Env;
use playvas_clear_core::organize::{self, Action, Journal, Refusal, Whereabouts};
use playvas_clear_core::protect::{Guard, Reason};

/// A made-up Windows layout below `base`, with real directories.
fn guard(base: &Path) -> Guard {
    guard_with(base, &[])
}

fn guard_with(base: &Path, protected: &[PathBuf]) -> Guard {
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
    Guard::new(&env, protected).unwrap()
}

fn base(dir: &tempfile::TempDir) -> PathBuf {
    let real = fs::canonicalize(dir.path()).unwrap();
    let text = real.to_string_lossy();
    PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text).to_string())
}

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

const ANY: fn(&Look) -> bool = |_| true;

#[test]
fn a_file_and_a_folder_go_to_the_recycle_bin_and_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let work = base.join("Work");
    write(&work.join("clip.mp4"), "video");
    write(&work.join("album/a.jpg"), "aa");
    write(&work.join("album/inner/b.jpg"), "bbb");

    let look = discard::look(&work.join("album"), &guard).unwrap();
    assert_eq!((look.dir, look.files, look.bytes, look.document, look.synced), (true, 2, 5, false, false));

    let mut journal = Journal::default();
    let step = journal.begin();
    for name in ["clip.mp4", "album"] {
        let done = discard::discard(&work.join(name), &guard, ANY).unwrap();
        let record = journal.record_recycle(step, &work.join(name), done.source, done.sent);
        assert_eq!(record.action, Action::Recycle);
        assert_eq!(organize::whereabouts(&record), Whereabouts::AsLeft);
    }
    assert!(!work.join("clip.mp4").exists() && !work.join("album").exists());
    let summary = journal.summary();
    assert_eq!((summary.deleted, summary.steps), (2, 1));
    let steps = journal.steps();
    assert_eq!((steps.len(), steps[0].action, steps[0].count), (1, Action::Recycle, 2));

    // One step: both come back together.
    let report = journal.undo_last(&guard);
    assert_eq!((report.restored, report.failed.len()), (2, 0), "{report:?}");
    assert_eq!(fs::read_to_string(work.join("clip.mp4")).unwrap(), "video");
    assert_eq!(fs::read_to_string(work.join("album/inner/b.jpg")).unwrap(), "bbb");
    assert_eq!(journal.summary().steps, 0);
}

#[test]
fn taking_back_never_replaces_what_took_the_place() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let file = base.join("Work").join("note.txt");
    write(&file, "old");
    let done = discard::discard(&file, &guard, ANY).unwrap();
    let mut journal = Journal::default();
    let step = journal.begin();
    let record = journal.record_recycle(step, &file, done.source, done.sent);

    write(&file, "new");
    assert_eq!(organize::whereabouts(&record), Whereabouts::Occupied);
    let report = journal.undo_last(&guard);
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.failed[0].1, Refusal::Exists);
    assert_eq!(fs::read_to_string(&file).unwrap(), "new");

    // Bring the old one back for good, so nothing of the test stays in the Recycle Bin.
    fs::remove_file(&file).unwrap();
    assert_eq!(organize::undo_record(&record, &guard), Ok(()));
    assert_eq!(fs::read_to_string(&file).unwrap(), "old");
    assert_eq!(organize::whereabouts(&record), Whereabouts::Back);
}

#[test]
fn what_may_not_be_removed_from_a_list_stays() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let profile = base.join("Users").join("me");
    write(&base.join("Windows/System32/kernel.dll"), "k");
    write(&base.join("Program Files/App/app.exe"), "x");
    write(&profile.join("AppData/Roaming/Messenger/chat.db"), "chats");
    write(&base.join("Work/certs/NPKI/cert.der"), "key");

    let refused = |path: PathBuf| discard::discard(&path, &guard, ANY).map(|_| ());
    assert_eq!(refused(base.join("Windows/System32/kernel.dll")), Err(Refusal::Protected(Reason::System)));
    assert!(matches!(refused(base.join("Program Files/App")), Err(Refusal::Protected(_))));
    // Programs keep what cannot be told apart from a list there.
    assert_eq!(refused(profile.join("AppData/Roaming/Messenger")), Err(Refusal::Protected(Reason::AppData)));
    // A personal folder itself, and a drive, stay.
    assert!(matches!(refused(profile.join("Documents")), Err(Refusal::Protected(_))));
    // A folder holding something protected, however deep.
    assert!(matches!(refused(base.join("Work/certs")), Err(Refusal::Protected(_))));
    assert_eq!(refused(base.join("Work/none.txt")), Err(Refusal::Missing));

    for kept in ["Windows/System32/kernel.dll", "Program Files/App/app.exe", "Users/me/AppData/Roaming/Messenger/chat.db", "Work/certs/NPKI/cert.der"] {
        assert!(base.join(kept).exists(), "{kept}");
    }
}

#[test]
fn documents_and_synchronized_entries_go_only_once_confirmed() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let report = base.join("Work/papers/2026/report.docx");
    write(&report, "personal");
    let synced = base.join("Users/me/OneDrive/Docs/photo.jpg");
    write(&synced, "p");

    // A folder holding a document counts as a document.
    let look = discard::look(&base.join("Work/papers"), &guard).unwrap();
    assert!(look.document && !look.synced);
    let look = discard::look(&synced, &guard).unwrap();
    assert!(look.synced && !look.document);

    let confirmed = |documents: bool, synced: bool| move |look: &Look| (documents || !look.document) && (synced || !look.synced);
    assert_eq!(discard::discard(&base.join("Work/papers"), &guard, confirmed(false, true)).map(|_| ()), Err(Refusal::Unconfirmed));
    assert_eq!(discard::discard(&synced, &guard, confirmed(true, false)).map(|_| ()), Err(Refusal::Unconfirmed));
    assert!(report.exists() && synced.exists());

    // Once confirmed they go, and come back.
    let mut journal = Journal::default();
    let step = journal.begin();
    for path in [base.join("Work/papers"), synced.clone()] {
        let done = discard::discard(&path, &guard, confirmed(true, true)).unwrap();
        journal.record_recycle(step, &path, done.source, done.sent);
    }
    assert!(!report.exists() && !synced.exists());
    assert_eq!(journal.undo_all(&guard).restored, 2);
    assert!(report.exists() && synced.exists());
}

#[test]
fn a_link_or_a_folder_holding_one_stays() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let work = base.join("Work");
    write(&work.join("real/file.txt"), "content");
    write(&work.join("box/a.txt"), "a");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(work.join("real"), work.join("shortcut")).unwrap();
        std::os::unix::fs::symlink(work.join("real"), work.join("box/inside")).unwrap();
    }
    #[cfg(windows)]
    {
        if std::os::windows::fs::symlink_dir(work.join("real"), work.join("shortcut")).is_err() {
            return; // creating links needs a privilege
        }
        std::os::windows::fs::symlink_dir(work.join("real"), work.join("box/inside")).unwrap();
    }
    assert_eq!(discard::discard(&work.join("shortcut"), &guard, ANY).map(|_| ()), Err(Refusal::Link));
    assert_eq!(discard::discard(&work.join("box"), &guard, ANY).map(|_| ()), Err(Refusal::Link));
    assert!(work.join("box/a.txt").exists() && work.join("real/file.txt").exists());
}

#[test]
fn a_folder_too_deep_to_be_looked_through_stays() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let mut deep = base.join("Work").join("tower");
    for _ in 0..200 {
        deep.push("d");
    }
    write(&deep.join("cert.der"), "key");
    assert!(matches!(discard::discard(&base.join("Work/tower"), &guard, ANY), Err(Refusal::Failed(_))));
    assert!(deep.join("cert.der").exists());
}

#[test]
fn steps_removed_one_after_another_all_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let work = base.join("Work");
    fs::create_dir_all(&work).unwrap();
    fs::write(work.join("archive.zip"), vec![0u8; 120_000]).unwrap();
    write(&work.join("docs/deep/note.pdf"), "pdf");
    write(&work.join("docs/copy.mp4"), "mp4");

    let mut journal = Journal::default();
    let first = journal.begin();
    let done = discard::discard(&work.join("archive.zip"), &guard, ANY).unwrap();
    journal.record_recycle(first, &work.join("archive.zip"), done.source, done.sent);
    let second = journal.begin();
    let done = discard::discard(&work.join("docs"), &guard, ANY).unwrap();
    journal.record_recycle(second, &work.join("docs"), done.source, done.sent);

    let report = journal.undo_all(&guard);
    assert_eq!((report.restored, report.failed.len()), (2, 0), "{report:?}");
    assert_eq!(fs::metadata(work.join("archive.zip")).unwrap().len(), 120_000);
    assert!(work.join("docs/deep/note.pdf").exists());
}

#[test]
fn the_top_of_a_synchronized_folder_and_a_moved_personal_folder_stay() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let mut guard = guard(&base);
    let profile = base.join("Users").join("me");
    write(&profile.join("OneDrive/Docs/photo.jpg"), "p");
    // The Documents folder moved to another drive, as Windows reports it.
    let moved = base.join("Data").join("My Documents");
    write(&moved.join("note.txt"), "n");
    guard.add_personal(std::slice::from_ref(&moved));

    let refused = |path: PathBuf| discard::discard(&path, &guard, ANY).map(|_| ());
    assert_eq!(refused(profile.join("OneDrive")), Err(Refusal::Protected(Reason::CloudSync)));
    assert_eq!(refused(moved.clone()), Err(Refusal::Protected(Reason::UserFolder)));
    // Nor a folder holding it.
    assert_eq!(refused(base.join("Data")), Err(Refusal::Protected(Reason::UserFolder)));
    assert!(profile.join("OneDrive/Docs/photo.jpg").exists() && moved.join("note.txt").exists());

    // What is inside both still goes once confirmed, and comes back.
    let mut journal = Journal::default();
    let step = journal.begin();
    for path in [profile.join("OneDrive/Docs"), moved.join("note.txt")] {
        let done = discard::discard(&path, &guard, ANY).unwrap();
        journal.record_recycle(step, &path, done.source, done.sent);
    }
    assert_eq!(journal.undo_all(&guard).restored, 2);
    assert!(profile.join("OneDrive/Docs/photo.jpg").exists() && moved.join("note.txt").exists());
}

#[test]
fn a_protected_folder_reached_through_a_link_stays() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let keep = base.join("Work/Photos/2024/Keep");
    write(&keep.join("a.jpg"), "a");
    let guard = guard_with(&base, std::slice::from_ref(&keep));
    let alias = base.join("Work").join("alias");
    #[cfg(unix)]
    std::os::unix::fs::symlink(base.join("Work/Photos"), &alias).unwrap();
    #[cfg(windows)]
    if std::os::windows::fs::symlink_dir(base.join("Work/Photos"), &alias).is_err() {
        return; // creating links needs a privilege
    }
    assert!(matches!(discard::discard(&alias.join("2024"), &guard, ANY), Err(Refusal::Protected(_))));
    assert!(keep.join("a.jpg").exists());
}
