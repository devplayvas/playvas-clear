//! Every removal in these tests happens inside a temporary directory that
//! the test created itself. Removed files go to the Recycle Bin and are
//! restored or purged again by the test.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use playvas_clear_core::cleanup::RemoveProgress;
use playvas_clear_core::env::Env;
use playvas_clear_core::pick::{self, Picked};
use playvas_clear_core::protect::Guard;
use playvas_clear_core::recycle;

struct Sandbox {
    _dir: tempfile::TempDir,
    base: PathBuf,
    guard: Guard,
}

impl Sandbox {
    fn new() -> Sandbox {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let profile = base.join("Users").join("me");
        let text = |path: PathBuf| path.to_string_lossy().into_owned();
        let env = Env::from_pairs([
            ("SystemRoot", text(base.join("Windows"))),
            ("ProgramFiles", text(base.join("Program Files"))),
            ("ProgramData", text(base.join("ProgramData"))),
            ("USERPROFILE", text(profile.clone())),
            ("LOCALAPPDATA", text(profile.join("AppData").join("Local"))),
            ("APPDATA", text(profile.join("AppData").join("Roaming"))),
        ]);
        let guard = Guard::new(&env, &[]).unwrap();
        Sandbox { _dir: dir, base, guard }
    }

    fn videos(&self) -> PathBuf {
        self.base.join("Users").join("me").join("Videos")
    }

    fn write(&self, path: &Path, contents: &[u8]) -> PathBuf {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
        path.to_path_buf()
    }
}

/// The file as a list would show it right now.
fn shown(path: &Path) -> Picked {
    let meta = fs::symlink_metadata(path).unwrap();
    Picked {
        path: path.to_path_buf(),
        size: meta.len(),
        modified: meta.modified().unwrap().duration_since(UNIX_EPOCH).unwrap().as_secs() as u32,
    }
}

/// Takes the files back out of the Recycle Bin so that nothing of the test
/// stays behind there.
fn restore(paths: &[PathBuf]) {
    let back = recycle::restore(paths).unwrap();
    assert_eq!(back.restored.len(), paths.len(), "{back:?}");
}

#[test]
fn a_picked_file_goes_to_the_recycle_bin_and_can_be_restored() {
    let sandbox = Sandbox::new();
    let file = sandbox.write(&sandbox.videos().join("recording.mp4"), b"a long recording");
    let progress = RemoveProgress::default();

    let outcome = pick::recycle(&shown(&file), &sandbox.guard, &progress);

    assert_eq!((outcome.removed_files, outcome.removed_bytes), (1, 16), "{outcome:?}");
    assert!(!file.exists());
    assert!(sandbox.videos().is_dir());
    restore(std::slice::from_ref(&file));
    assert_eq!(fs::read(&file).unwrap(), b"a long recording");
}

#[test]
fn a_file_that_changed_since_it_was_listed_is_left_alone() {
    let sandbox = Sandbox::new();
    let file = sandbox.write(&sandbox.videos().join("draft.mp4"), b"first");
    let progress = RemoveProgress::default();

    let mut other_size = shown(&file);
    other_size.size += 1;
    assert_eq!(pick::recycle(&other_size, &sandbox.guard, &progress).changed, 1);

    let listed = shown(&file);
    let later = fs::metadata(&file).unwrap().modified().unwrap() + Duration::from_secs(90);
    fs::File::options().write(true).open(&file).unwrap().set_modified(later).unwrap();
    assert_eq!(pick::recycle(&listed, &sandbox.guard, &progress).changed, 1);

    let mut unknown_time = shown(&file);
    unknown_time.modified = 0;
    assert_eq!(pick::recycle(&unknown_time, &sandbox.guard, &progress).changed, 1);
    assert!(!pick::unchanged(&unknown_time));

    assert_eq!(fs::read(&file).unwrap(), b"first");
}

#[test]
fn a_missing_file_a_folder_and_a_link_are_not_removed() {
    let sandbox = Sandbox::new();
    let videos = sandbox.videos();
    let file = sandbox.write(&videos.join("gone.mp4"), b"gone");
    let listed = shown(&file);
    fs::remove_file(&file).unwrap();
    let progress = RemoveProgress::default();
    assert_eq!(pick::recycle(&listed, &sandbox.guard, &progress).missing, 1);

    let folder = videos.join("album");
    sandbox.write(&folder.join("a.jpg"), b"a");
    let as_file = Picked {
        path: folder.clone(),
        ..shown(&folder)
    };
    assert_eq!(pick::recycle(&as_file, &sandbox.guard, &progress).changed, 1);
    assert!(folder.join("a.jpg").exists());

    #[cfg(unix)]
    {
        let target = sandbox.write(&videos.join("target.mp4"), b"target");
        let listed = shown(&target);
        let link = videos.join("link.mp4");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let through_link = Picked { path: link.clone(), ..listed };
        assert_eq!(pick::recycle(&through_link, &sandbox.guard, &progress).changed, 1);
        assert!(target.exists() && link.exists());
    }
}

#[test]
fn protected_files_are_refused() {
    let sandbox = Sandbox::new();
    let progress = RemoveProgress::default();
    let protected = [
        sandbox.base.join("Windows").join("System32").join("big.dll"),
        sandbox.base.join("Program Files").join("App").join("data.bin"),
        sandbox.videos().join("disk.vhdx"),
        sandbox.base.join("Users").join("me").join("NPKI").join("cert.der"),
    ];
    for path in &protected {
        sandbox.write(path, b"keep");
        let outcome = pick::recycle(&shown(path), &sandbox.guard, &progress);
        assert_eq!((outcome.removed_files, outcome.refused), (0, 1), "{}: {outcome:?}", path.display());
        assert!(path.exists(), "{}", path.display());
    }
}

#[cfg(unix)]
#[test]
fn a_file_reached_through_a_linked_folder_is_judged_where_it_really_is() {
    let sandbox = Sandbox::new();
    let real = sandbox.write(&sandbox.base.join("Windows").join("System32").join("driver.sys"), b"driver");
    let alias = sandbox.videos().join("alias");
    fs::create_dir_all(sandbox.videos()).unwrap();
    std::os::unix::fs::symlink(real.parent().unwrap(), &alias).unwrap();

    let through = Picked {
        path: alias.join("driver.sys"),
        ..shown(&real)
    };
    let outcome = pick::recycle(&through, &sandbox.guard, &RemoveProgress::default());

    assert_eq!((outcome.removed_files, outcome.refused), (0, 1), "{outcome:?}");
    assert!(real.exists());
}

#[test]
fn chosen_copies_are_removed_while_one_copy_stays() {
    let sandbox = Sandbox::new();
    let videos = sandbox.videos();
    let copies = [
        sandbox.write(&videos.join("trip.mp4"), b"the same film"),
        sandbox.write(&videos.join("backup").join("trip.mp4"), b"the same film"),
        sandbox.write(&videos.join("trip (1).mp4"), b"the same film"),
    ];
    let group: Vec<Picked> = copies.iter().map(|path| shown(path)).collect();

    let (outcome, moved) = pick::recycle_copies(&group, &[2, 1, 2], &sandbox.guard, &RemoveProgress::default());

    assert_eq!((outcome.removed_files, outcome.removed_bytes), (2, 26), "{outcome:?}");
    assert_eq!(moved, vec![1, 2]);
    assert!(copies[0].exists() && !copies[1].exists() && !copies[2].exists());
    restore(&copies[1..]);
}

#[test]
fn copies_are_kept_when_no_other_copy_would_remain() {
    let sandbox = Sandbox::new();
    let videos = sandbox.videos();
    let copies = [
        sandbox.write(&videos.join("a.mp4"), b"same"),
        sandbox.write(&videos.join("b.mp4"), b"same"),
        sandbox.write(&videos.join("c.mp4"), b"same"),
    ];
    let group: Vec<Picked> = copies.iter().map(|path| shown(path)).collect();
    let progress = RemoveProgress::default();

    // Every copy chosen.
    let (outcome, moved) = pick::recycle_copies(&group, &[0, 1, 2], &sandbox.guard, &progress);
    assert_eq!((outcome.removed_files, outcome.refused, moved.len()), (0, 3, 0));

    // The copy that was to stay is gone.
    fs::remove_file(&copies[0]).unwrap();
    let (outcome, moved) = pick::recycle_copies(&group, &[1, 2], &sandbox.guard, &progress);
    assert_eq!((outcome.removed_files, outcome.refused, moved.len()), (0, 2, 0));

    // The copy that was to stay has other content now.
    fs::write(&copies[0], b"edited!").unwrap();
    let (outcome, _) = pick::recycle_copies(&group, &[1, 2], &sandbox.guard, &progress);
    assert_eq!((outcome.removed_files, outcome.refused), (0, 2));

    // An index outside the group chooses nothing.
    let (outcome, moved) = pick::recycle_copies(&group, &[7], &sandbox.guard, &progress);
    assert_eq!((outcome.removed_files, moved.len()), (0, 0));
    assert!(copies[1].exists() && copies[2].exists());
}

/// Rewrites a file with other bytes of the same length and gives it back
/// the modification time it had, as a change within the same second would.
fn rewrite_unnoticed(path: &Path, contents: &[u8]) {
    let modified = fs::metadata(path).unwrap().modified().unwrap();
    assert_eq!(fs::metadata(path).unwrap().len(), contents.len() as u64);
    fs::write(path, contents).unwrap();
    fs::File::options().write(true).open(path).unwrap().set_modified(modified).unwrap();
}

#[test]
fn a_copy_is_kept_when_the_remaining_copy_no_longer_has_the_same_content() {
    let sandbox = Sandbox::new();
    let videos = sandbox.videos();
    let copies = [sandbox.write(&videos.join("a.mp4"), b"the film"), sandbox.write(&videos.join("b.mp4"), b"the film")];
    let group: Vec<Picked> = copies.iter().map(|path| shown(path)).collect();
    // Size and time still match what was listed; only the bytes differ.
    rewrite_unnoticed(&copies[1], b"new film");
    assert!(pick::unchanged(&group[1]));

    let (outcome, moved) = pick::recycle_copies(&group, &[0], &sandbox.guard, &RemoveProgress::default());

    assert_eq!((outcome.removed_files, outcome.changed, moved.len()), (0, 1, 0), "{outcome:?}");
    assert_eq!(fs::read(&copies[0]).unwrap(), b"the film");
}

#[test]
fn a_chosen_copy_that_no_longer_matches_is_kept() {
    let sandbox = Sandbox::new();
    let videos = sandbox.videos();
    let copies = [
        sandbox.write(&videos.join("a.mp4"), b"the film"),
        sandbox.write(&videos.join("b.mp4"), b"the film"),
        sandbox.write(&videos.join("c.mp4"), b"the film"),
    ];
    let group: Vec<Picked> = copies.iter().map(|path| shown(path)).collect();
    rewrite_unnoticed(&copies[1], b"my notes");

    let (outcome, moved) = pick::recycle_copies(&group, &[1, 2], &sandbox.guard, &RemoveProgress::default());

    assert_eq!((outcome.removed_files, outcome.changed), (1, 1), "{outcome:?}");
    assert_eq!(moved, vec![2]);
    assert_eq!(fs::read(&copies[1]).unwrap(), b"my notes");
    assert!(copies[0].exists());
    restore(&copies[2..]);
}

#[test]
fn a_cancelled_removal_of_copies_stops() {
    let sandbox = Sandbox::new();
    let videos = sandbox.videos();
    let copies = [sandbox.write(&videos.join("a.mp4"), b"same"), sandbox.write(&videos.join("b.mp4"), b"same")];
    let group: Vec<Picked> = copies.iter().map(|path| shown(path)).collect();
    let progress = RemoveProgress::default();
    progress.cancel();

    let (outcome, moved) = pick::recycle_copies(&group, &[1], &sandbox.guard, &progress);

    assert!(outcome.cancelled);
    assert_eq!((outcome.removed_files, moved.len()), (0, 0));
    assert!(copies[1].exists());
}
