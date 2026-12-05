use std::fs;
use std::path::{Path, PathBuf};

use playvas_clear_core::env::Env;
use playvas_clear_core::organize::{self, Action, Journal, OnConflict, Refusal};
use playvas_clear_core::protect::{Guard, Reason};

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

/// The temporary directory by the path the file system reports for it, so
/// that resolved and unresolved paths agree.
fn base(dir: &tempfile::TempDir) -> PathBuf {
    let real = fs::canonicalize(dir.path()).unwrap();
    let text = real.to_string_lossy();
    PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text).to_string())
}

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// Every entry below `root` with the content of files, sorted.
fn snapshot(root: &Path) -> Vec<String> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let shown = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            if path.is_dir() {
                out.push(format!("{shown}/"));
                walk(&path, root, out);
            } else {
                out.push(format!("{shown} = {}", fs::read_to_string(&path).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

#[test]
fn a_file_is_moved_and_nothing_is_ever_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let downloads = base.join("Users/me/Downloads");
    let documents = base.join("Users/me/Documents");
    write(&downloads.join("contract.pdf"), "new");
    write(&documents.join("contract.pdf"), "old");

    assert_eq!(organize::move_into(&downloads.join("contract.pdf"), &documents, OnConflict::Refuse, &guard), Err(Refusal::Exists));
    assert_eq!(fs::read_to_string(documents.join("contract.pdf")).unwrap(), "old");
    assert_eq!(fs::read_to_string(downloads.join("contract.pdf")).unwrap(), "new");

    let moved = organize::move_into(&downloads.join("contract.pdf"), &documents, OnConflict::KeepBoth, &guard).unwrap();
    assert_eq!(moved, documents.join("contract (2).pdf"));
    assert_eq!(fs::read_to_string(documents.join("contract.pdf")).unwrap(), "old");
    assert_eq!(fs::read_to_string(&moved).unwrap(), "new");
    assert!(!downloads.join("contract.pdf").exists());

    // A third one gets the next number; a folder is numbered at its end.
    write(&downloads.join("contract.pdf"), "newer");
    assert_eq!(organize::move_into(&downloads.join("contract.pdf"), &documents, OnConflict::KeepBoth, &guard).unwrap(), documents.join("contract (3).pdf"));
    fs::create_dir_all(downloads.join("v1.2")).unwrap();
    fs::create_dir_all(documents.join("v1.2")).unwrap();
    assert_eq!(organize::move_into(&downloads.join("v1.2"), &documents, OnConflict::KeepBoth, &guard).unwrap(), documents.join("v1.2 (2)"));
}

#[test]
fn requests_that_make_no_sense_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let work = base.join("Work");
    write(&work.join("a.txt"), "a");
    fs::create_dir_all(work.join("box/inner")).unwrap();

    assert_eq!(organize::move_into(&work.join("a.txt"), &work, OnConflict::KeepBoth, &guard), Err(Refusal::SamePlace));
    assert_eq!(organize::move_into(&work.join("box"), &work.join("box/inner"), OnConflict::KeepBoth, &guard), Err(Refusal::IntoItself));
    assert_eq!(organize::move_into(&work.join("box"), &work.join("box"), OnConflict::KeepBoth, &guard), Err(Refusal::IntoItself));
    assert_eq!(organize::move_into(&work.join("gone.txt"), &work.join("box"), OnConflict::KeepBoth, &guard), Err(Refusal::Missing));
    assert_eq!(organize::move_into(&work.join("a.txt"), &work.join("nowhere"), OnConflict::KeepBoth, &guard), Err(Refusal::NoDestination));
    assert_eq!(organize::move_into(&work.join("a.txt"), &work.join("a.txt"), OnConflict::KeepBoth, &guard), Err(Refusal::NoDestination));
    assert!(work.join("a.txt").exists() && work.join("box/inner").exists());
}

#[test]
fn protected_locations_can_be_neither_changed_nor_filled() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let work = base.join("Work");
    write(&work.join("a.txt"), "a");
    write(&base.join("Windows/System32/driver.sys"), "sys");
    write(&base.join("Users/me/Documents/NPKI/cert.der"), "key");
    write(&work.join("mail.pst"), "mail");

    // Out of, and into, the system and installed programs.
    assert_eq!(organize::move_into(&base.join("Windows/System32/driver.sys"), &work, OnConflict::KeepBoth, &guard), Err(Refusal::Protected(Reason::System)));
    assert_eq!(organize::move_into(&work.join("a.txt"), &base.join("Windows/System32"), OnConflict::KeepBoth, &guard), Err(Refusal::IntoProtected(Reason::System)));
    assert_eq!(organize::move_into(&work.join("a.txt"), &base.join("Program Files/App"), OnConflict::KeepBoth, &guard), Err(Refusal::IntoProtected(Reason::Programs)));
    assert_eq!(organize::rename(&base.join("Windows/System32/driver.sys"), "x.sys", &guard), Err(Refusal::Protected(Reason::System)));
    assert_eq!(organize::new_folder(&base.join("Windows"), "mine", &guard), Err(Refusal::IntoProtected(Reason::System)));
    // Certificates, personal folders themselves, protected kinds of files.
    assert_eq!(organize::move_into(&base.join("Users/me/Documents/NPKI"), &work, OnConflict::KeepBoth, &guard), Err(Refusal::Protected(Reason::Credentials)));
    assert_eq!(organize::move_into(&work.join("a.txt"), &base.join("Users/me/Documents/NPKI"), OnConflict::KeepBoth, &guard), Err(Refusal::IntoProtected(Reason::Credentials)));
    assert_eq!(organize::move_into(&base.join("Users/me/Documents"), &work, OnConflict::KeepBoth, &guard), Err(Refusal::Protected(Reason::UserFolder)));
    assert_eq!(organize::rename(&base.join("Users/me/Downloads"), "Stuff", &guard), Err(Refusal::Protected(Reason::UserFolder)));
    assert_eq!(organize::move_into(&work.join("mail.pst"), &base.join("Users/me/Documents"), OnConflict::KeepBoth, &guard), Err(Refusal::Protected(Reason::DataStore)));
    // A harmless file cannot be turned into a protected one by its name.
    assert_eq!(organize::rename(&work.join("a.txt"), "a.pst", &guard), Err(Refusal::IntoProtected(Reason::DataStore)));

    // Into a personal folder is what the organizer is for.
    assert!(organize::move_into(&work.join("a.txt"), &base.join("Users/me/Documents"), OnConflict::KeepBoth, &guard).is_ok());
    assert!(base.join("Windows/System32/driver.sys").exists());
    assert!(base.join("Users/me/Documents/NPKI/cert.der").exists());
}

#[test]
fn entries_stay_inside_a_synchronized_folder() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let cloud = base.join("Users/me/OneDrive");
    write(&cloud.join("Docs/report.docx"), "r");
    fs::create_dir_all(cloud.join("Archive")).unwrap();
    write(&base.join("Work/local.txt"), "l");

    assert_eq!(organize::move_into(&cloud.join("Docs/report.docx"), &base.join("Work"), OnConflict::KeepBoth, &guard), Err(Refusal::LeavesCloud));
    assert!(cloud.join("Docs/report.docx").exists());
    // Rearranging inside, renaming inside and moving in are fine.
    let moved = organize::move_into(&cloud.join("Docs/report.docx"), &cloud.join("Archive"), OnConflict::KeepBoth, &guard).unwrap();
    assert_eq!(organize::rename(&moved, "report 2026.docx", &guard).unwrap(), cloud.join("Archive/report 2026.docx"));
    assert!(organize::move_into(&base.join("Work/local.txt"), &cloud.join("Docs"), OnConflict::KeepBoth, &guard).is_ok());
    assert!(organize::new_folder(&cloud, "New", &guard).is_ok());
}

#[test]
fn renaming_checks_the_name_and_never_replaces() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let work = base.join("Work");
    write(&work.join("scan.pdf"), "scan");
    write(&work.join("taken.pdf"), "taken");

    for bad in ["", ".", "..", "a/b.pdf", "a\\b.pdf", "a:b", "what?.pdf", "star*.pdf", "con", "NUL.txt", "LPT1", "ends.", "ends ", "tab\there", "COM\u{b9}", "conin$", "CONOUT$.txt"] {
        assert_eq!(organize::rename(&work.join("scan.pdf"), bad, &guard), Err(Refusal::InvalidName), "{bad:?}");
    }
    assert_eq!(organize::rename(&work.join("scan.pdf"), "taken.pdf", &guard), Err(Refusal::Exists));
    assert_eq!(fs::read_to_string(work.join("taken.pdf")).unwrap(), "taken");
    assert_eq!(organize::rename(&work.join("scan.pdf"), "scan.pdf", &guard), Err(Refusal::SamePlace));
    assert_eq!(organize::rename(&work.join("gone.pdf"), "x.pdf", &guard), Err(Refusal::Missing));
    assert_eq!(organize::rename(&work.join("scan.pdf"), "2026 계약서.pdf", &guard).unwrap(), work.join("2026 계약서.pdf"));
    assert_eq!(fs::read_to_string(work.join("2026 계약서.pdf")).unwrap(), "scan");
}

#[test]
fn a_new_folder_gets_a_free_name() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let work = base.join("Work");
    assert_eq!(organize::new_folder(&work, "New folder", &guard).unwrap(), work.join("New folder"));
    assert_eq!(organize::new_folder(&work, "New folder", &guard).unwrap(), work.join("New folder (2)"));
    assert_eq!(organize::new_folder(&work, "bad:name", &guard), Err(Refusal::InvalidName));
    assert_eq!(organize::new_folder(&work.join("missing"), "x", &guard), Err(Refusal::NoDestination));
}

#[test]
fn undoing_everything_restores_the_original_state() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let downloads = base.join("Users/me/Downloads");
    let documents = base.join("Users/me/Documents");
    for (name, content) in [("a.pdf", "a"), ("b.pdf", "b"), ("c.jpg", "c"), ("setup.exe", "s")] {
        write(&downloads.join(name), content);
    }
    write(&downloads.join("album/1.jpg"), "1");
    write(&documents.join("a.pdf"), "other a");
    let before = snapshot(&base);

    let mut journal = Journal::default();
    // Step 1: a new folder. Step 2: three files dropped into it.
    let step = journal.begin();
    let contracts = organize::new_folder(&documents, "Contracts", &guard).unwrap();
    journal.record(step, Action::NewFolder, &contracts, &contracts);
    let step = journal.begin();
    for name in ["a.pdf", "b.pdf", "c.jpg"] {
        let to = organize::move_into(&downloads.join(name), &contracts, OnConflict::KeepBoth, &guard).unwrap();
        journal.record(step, Action::Move, &downloads.join(name), &to);
    }
    // Step 3: rename one of them. Step 4: rename the folder that holds them.
    let step = journal.begin();
    let renamed = organize::rename(&contracts.join("b.pdf"), "lease.pdf", &guard).unwrap();
    journal.record(step, Action::Rename, &contracts.join("b.pdf"), &renamed);
    let step = journal.begin();
    let folder = organize::rename(&contracts, "2026", &guard).unwrap();
    journal.record(step, Action::Rename, &contracts, &folder);
    // Step 5: a whole folder, and a file that collides and is kept as a copy.
    let step = journal.begin();
    let album = organize::move_into(&downloads.join("album"), &folder, OnConflict::KeepBoth, &guard).unwrap();
    journal.record(step, Action::Move, &downloads.join("album"), &album);
    let step = journal.begin();
    let copy = organize::move_into(&folder.join("a.pdf"), &documents, OnConflict::KeepBoth, &guard).unwrap();
    assert_eq!(copy, documents.join("a (2).pdf"));
    journal.record(step, Action::Move, &folder.join("a.pdf"), &copy);

    let summary = journal.summary();
    assert_eq!((summary.moves, summary.renames, summary.folders, summary.steps), (5, 2, 1, 6));
    assert_ne!(snapshot(&base), before);

    // One step back undoes only the last one.
    let report = journal.undo_last(&guard);
    assert_eq!((report.restored, report.failed.len()), (1, 0));
    assert!(folder.join("a.pdf").exists() && !copy.exists());
    assert_eq!(journal.summary().steps, 5);

    let report = journal.undo_all(&guard);
    assert_eq!((report.restored, report.failed.len()), (7, 0));
    assert_eq!(snapshot(&base), before);
    assert_eq!(journal.summary(), organize::Summary::default());
    assert_eq!(journal.undo_last(&guard), organize::UndoReport::default());
}

#[test]
fn undo_never_replaces_and_reports_what_it_could_not_put_back() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let work = base.join("Work");
    fs::create_dir_all(work.join("to")).unwrap();
    for name in ["taken.txt", "changed.txt", "gone.txt", "fine.txt"] {
        write(&work.join(name), name);
    }
    let mut journal = Journal::default();
    let step = journal.begin();
    for name in ["taken.txt", "changed.txt", "gone.txt", "fine.txt"] {
        let to = organize::move_into(&work.join(name), &work.join("to"), OnConflict::KeepBoth, &guard).unwrap();
        journal.record(step, Action::Move, &work.join(name), &to);
    }
    let step = journal.begin();
    let made = organize::new_folder(&work, "made", &guard).unwrap();
    journal.record(step, Action::NewFolder, &made, &made);

    // Meanwhile: the old place of one is taken, one was edited, one is
    // gone, and the new folder has been filled.
    write(&work.join("taken.txt"), "someone else");
    write(&work.join("to/changed.txt"), "edited after the move, and longer");
    fs::remove_file(work.join("to/gone.txt")).unwrap();
    write(&made.join("kept.txt"), "kept");

    let report = journal.undo_all(&guard);
    assert_eq!(report.restored, 1);
    let mut failed: Vec<(String, Refusal)> = report.failed.into_iter().map(|(path, why)| (path.file_name().unwrap().to_string_lossy().into_owned(), why)).collect();
    failed.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        failed,
        vec![
            ("changed.txt".to_string(), Refusal::Changed),
            ("gone.txt".to_string(), Refusal::Missing),
            ("made".to_string(), Refusal::NotEmpty),
            ("taken.txt".to_string(), Refusal::Exists),
        ]
    );
    assert_eq!(fs::read_to_string(work.join("taken.txt")).unwrap(), "someone else");
    assert_eq!(fs::read_to_string(work.join("to/taken.txt")).unwrap(), "taken.txt");
    assert_eq!(fs::read_to_string(made.join("kept.txt")).unwrap(), "kept");
    assert_eq!(fs::read_to_string(work.join("fine.txt")).unwrap(), "fine.txt");
}

#[test]
fn a_link_is_moved_as_a_link_and_its_target_stays() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let work = base.join("Work");
    write(&work.join("real/file.txt"), "content");
    fs::create_dir_all(work.join("to")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(work.join("real"), work.join("shortcut")).unwrap();
    #[cfg(windows)]
    if std::os::windows::fs::symlink_dir(work.join("real"), work.join("shortcut")).is_err() {
        return; // creating links needs a privilege
    }
    let moved = organize::move_into(&work.join("shortcut"), &work.join("to"), OnConflict::KeepBoth, &guard).unwrap();
    assert!(moved.symlink_metadata().unwrap().file_type().is_symlink());
    assert_eq!(fs::read_to_string(work.join("real/file.txt")).unwrap(), "content");
    // A link into a protected folder does not open it up.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(base.join("Windows/System32"), work.join("door")).unwrap();
        write(&work.join("x.txt"), "x");
        assert_eq!(organize::move_into(&work.join("x.txt"), &work.join("door"), OnConflict::KeepBoth, &guard), Err(Refusal::IntoProtected(Reason::System)));
    }
}

#[test]
fn listing_marks_what_is_locked_and_what_is_closed() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    write(&base.join("Users/me/Documents/report.docx"), "12345");
    write(&base.join("Users/me/Documents/NPKI/cert.der"), "key");
    write(&base.join("Users/me/Documents/mail.pst"), "m");
    fs::create_dir_all(base.join("Users/me/Documents/Projects")).unwrap();

    let mut items = organize::list(&base.join("Users/me/Documents"), &guard).unwrap();
    items.sort_by(|a, b| a.name.cmp(&b.name));
    let shown: Vec<(String, bool, bool, bool, u64)> = items.iter().map(|item| (item.name.to_string_lossy().into_owned(), item.dir, item.locked, item.closed, item.size)).collect();
    assert_eq!(
        shown,
        vec![
            ("NPKI".to_string(), true, true, true, 0),
            ("Projects".to_string(), true, false, false, 0),
            ("mail.pst".to_string(), false, true, false, 1),
            ("report.docx".to_string(), false, false, false, 5),
        ]
    );
    // Personal folders are locked themselves but can be filled.
    let home = organize::list(&base.join("Users/me"), &guard).unwrap();
    let documents = home.iter().find(|item| item.name == "Documents").unwrap();
    assert!(documents.locked && !documents.closed);
    let top = organize::list(&base, &guard).unwrap();
    let windows = top.iter().find(|item| item.name == "Windows").unwrap();
    assert!(windows.locked && windows.closed);
    assert!(organize::list(&base.join("missing"), &guard).is_err());
}

#[cfg(windows)]
#[test]
fn a_name_can_change_in_letter_case_only() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let work = base.join("Work");
    write(&work.join("report.pdf"), "r");
    write(&work.join("other.pdf"), "o");
    assert_eq!(organize::rename(&work.join("report.pdf"), "Report.PDF", &guard).unwrap(), work.join("Report.PDF"));
    let names: Vec<String> = fs::read_dir(&work).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert!(names.contains(&"Report.PDF".to_string()), "{names:?}");
    // Another entry is still not replaced when only the case differs.
    assert_eq!(organize::rename(&work.join("Report.PDF"), "OTHER.pdf", &guard), Err(Refusal::Exists));
    assert_eq!(fs::read_to_string(work.join("other.pdf")).unwrap(), "o");
}

#[test]
fn a_folder_that_holds_something_protected_stays_where_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let work = base.join("Work");
    write(&work.join("box/deep/NPKI/cert.der"), "key");
    write(&work.join("keys/old/me.pfx"), "pfx");
    write(&work.join("plain/deep/a.txt"), "a");
    fs::create_dir_all(base.join("Users/me/AppData/Local/Google/Chrome/User Data/Default")).unwrap();
    fs::create_dir_all(base.join("Elsewhere")).unwrap();

    // By a protected name somewhere below.
    assert_eq!(organize::move_into(&work.join("box"), &base.join("Elsewhere"), OnConflict::KeepBoth, &guard), Err(Refusal::Protected(Reason::Credentials)));
    assert_eq!(organize::rename(&work.join("box"), "crate", &guard), Err(Refusal::Protected(Reason::Credentials)));
    assert_eq!(organize::rename(&work.join("keys"), "locks", &guard), Err(Refusal::Protected(Reason::Credentials)));
    // By a location the protected list names below it: a browser profile,
    // a personal folder, a synchronized folder.
    assert!(matches!(organize::move_into(&base.join("Users/me/AppData/Local/Google"), &base.join("Elsewhere"), OnConflict::KeepBoth, &guard), Err(Refusal::Protected(_))));
    assert!(matches!(organize::rename(&base.join("Users/me/AppData/Local/Google"), "G", &guard), Err(Refusal::Protected(_))));
    assert!(matches!(organize::rename(&base.join("Users"), "People", &guard), Err(Refusal::Protected(_))));
    assert!(work.join("box/deep/NPKI/cert.der").exists() && work.join("keys/old/me.pfx").exists());
    assert!(base.join("Users/me/AppData/Local/Google/Chrome").exists());

    // A folder without anything protected moves, with its contents.
    let moved = organize::move_into(&work.join("plain"), &base.join("Elsewhere"), OnConflict::KeepBoth, &guard).unwrap();
    assert_eq!(fs::read_to_string(moved.join("deep/a.txt")).unwrap(), "a");
}

#[test]
fn a_folder_too_deep_to_be_looked_through_stays_where_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let mut deep = base.join("Work").join("tower");
    for _ in 0..200 {
        deep.push("d");
    }
    // Something protected by its name, deeper than the folders are looked through.
    write(&deep.join("NPKI").join("cert.der"), "key");
    fs::create_dir_all(base.join("Elsewhere")).unwrap();

    let refused = organize::move_into(&base.join("Work").join("tower"), &base.join("Elsewhere"), OnConflict::KeepBoth, &guard);
    assert!(matches!(refused, Err(Refusal::Failed(_))), "{refused:?}");
    assert!(matches!(organize::rename(&base.join("Work").join("tower"), "spire", &guard), Err(Refusal::Failed(_))));
    assert!(deep.join("NPKI").join("cert.der").exists());
}

#[test]
fn undo_leaves_an_entry_that_is_not_what_was_moved() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let work = base.join("Work");
    let cloud = base.join("Users/me/OneDrive");
    fs::create_dir_all(work.join("to")).unwrap();

    // A folder moved into a synchronized folder, into which a synchronized
    // file was put afterwards: undoing would take that file out of the cloud.
    write(&work.join("album/1.jpg"), "1");
    let mut journal = Journal::default();
    let step = journal.begin();
    let album = organize::move_into(&work.join("album"), &cloud, OnConflict::KeepBoth, &guard).unwrap();
    journal.record(step, Action::Move, &work.join("album"), &album);
    write(&album.join("synced.docx"), "from another device");
    let report = journal.undo_all(&guard);
    assert_eq!((report.restored, report.failed.len()), (0, 1));
    assert_eq!(report.failed[0].1, Refusal::Changed);
    assert!(album.join("synced.docx").exists() && !work.join("album").exists());

    // A moved folder that was replaced by another folder of the same name.
    write(&work.join("photos/a.jpg"), "a");
    let mut journal = Journal::default();
    let step = journal.begin();
    let photos = organize::move_into(&work.join("photos"), &work.join("to"), OnConflict::KeepBoth, &guard).unwrap();
    journal.record(step, Action::Move, &work.join("photos"), &photos);
    fs::rename(&photos, work.join("put aside")).unwrap();
    write(&photos.join("a.jpg"), "a");
    let report = journal.undo_all(&guard);
    assert_eq!((report.restored, report.failed.len()), (0, 1));
    assert_eq!(report.failed[0].1, Refusal::Changed);
    assert!(photos.join("a.jpg").exists() && !work.join("photos").exists());

    // A file moved untouched into the synchronized folder can be taken back.
    write(&work.join("note.txt"), "n");
    let mut journal = Journal::default();
    let step = journal.begin();
    let note = organize::move_into(&work.join("note.txt"), &cloud, OnConflict::KeepBoth, &guard).unwrap();
    journal.record(step, Action::Move, &work.join("note.txt"), &note);
    assert_eq!(journal.undo_all(&guard).restored, 1);
    assert!(work.join("note.txt").exists());
}

#[test]
fn undo_only_removes_the_folder_it_created() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let work = base.join("Work");
    fs::create_dir_all(work.join("to")).unwrap();

    let mut journal = Journal::default();
    let step = journal.begin();
    let made = organize::new_folder(&work, "made", &guard).unwrap();
    journal.record(step, Action::NewFolder, &made, &made);
    let step = journal.begin();
    let moved = organize::move_into(&made, &work.join("to"), OnConflict::KeepBoth, &guard).unwrap();
    journal.record(step, Action::Move, &made, &moved);
    // Meanwhile the user creates an empty folder of the same name there.
    fs::create_dir(&made).unwrap();

    let report = journal.undo_all(&guard);
    assert_eq!(report.restored, 0);
    let mut reasons: Vec<Refusal> = report.failed.into_iter().map(|(_, why)| why).collect();
    reasons.sort_by_key(|why| format!("{why:?}"));
    assert_eq!(reasons, vec![Refusal::Changed, Refusal::Exists]);
    assert!(made.is_dir(), "the folder of the user was removed");
    assert!(moved.is_dir());
}

#[cfg(windows)]
#[test]
fn a_junction_does_not_open_up_a_protected_folder() {
    let dir = tempfile::tempdir().unwrap();
    let base = base(&dir);
    let guard = guard(&base);
    let work = base.join("Work");
    write(&work.join("x.txt"), "x");
    write(&base.join("Windows/System32/driver.sys"), "sys");
    let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(work.join("door")).arg(base.join("Windows").join("System32")).output().unwrap();
    assert!(made.status.success(), "mklink failed: {made:?}");

    assert_eq!(organize::move_into(&work.join("x.txt"), &work.join("door"), OnConflict::KeepBoth, &guard), Err(Refusal::IntoProtected(Reason::System)));
    assert_eq!(organize::move_into(&work.join("door/driver.sys"), &work, OnConflict::KeepBoth, &guard), Err(Refusal::Protected(Reason::System)));
    assert_eq!(organize::rename(&work.join("door/driver.sys"), "d.sys", &guard), Err(Refusal::Protected(Reason::System)));
    assert_eq!(organize::new_folder(&work.join("door"), "mine", &guard), Err(Refusal::IntoProtected(Reason::System)));
    assert!(work.join("x.txt").exists() && base.join("Windows/System32/driver.sys").exists());
    // The junction itself is an ordinary entry and can be moved as a link.
    fs::create_dir_all(work.join("to")).unwrap();
    assert!(organize::move_into(&work.join("door"), &work.join("to"), OnConflict::KeepBoth, &guard).is_ok());
    assert!(base.join("Windows/System32/driver.sys").exists());
}
