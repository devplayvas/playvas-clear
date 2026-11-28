//! These tests use the real Recycle Bin of the machine they run on. They only
//! ever touch items created inside their own temporary directory.

use std::fs;
use std::path::{Path, PathBuf};

use playvas_clear_core::recycle::{self, is_unsafe_windows_name};

/// Permanently removes leftovers of a test from the Recycle Bin.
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

/// A scratch directory, deliberately NOT canonicalized: callers pass paths
/// the way an application would.
fn scratch() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    (dir, root)
}

#[test]
fn a_file_is_removed_and_restored_unchanged() {
    let (_guard, root) = scratch();
    let file = root.join("report.txt");
    fs::write(&file, b"quarterly numbers").unwrap();

    let sent = recycle::send(&[file.clone()]);
    assert_eq!(sent.sent.len(), 1, "{sent:?}");
    assert!(sent.failed.is_empty() && sent.covered.is_empty());
    assert!(!file.exists());

    let back = recycle::restore(&sent.sent).unwrap();
    assert_eq!(back.restored, sent.sent);
    assert!(back.failed.is_empty() && back.not_found.is_empty());
    assert_eq!(fs::read(&file).unwrap(), b"quarterly numbers");
    purge_below(&root);
}

#[test]
fn a_directory_is_restored_with_its_contents() {
    let (_guard, root) = scratch();
    let dir = root.join("album");
    fs::create_dir_all(dir.join("2026").join("trip")).unwrap();
    fs::write(dir.join("cover.jpg"), b"cover").unwrap();
    fs::write(dir.join("2026").join("trip").join("day1.jpg"), b"day one").unwrap();

    let sent = recycle::send(&[dir.clone()]);
    assert_eq!(sent.sent.len(), 1, "{sent:?}");
    assert!(!dir.exists());

    assert_eq!(recycle::restore(&sent.sent).unwrap().restored.len(), 1);
    assert_eq!(fs::read(dir.join("cover.jpg")).unwrap(), b"cover");
    assert_eq!(fs::read(dir.join("2026").join("trip").join("day1.jpg")).unwrap(), b"day one");
    purge_below(&root);
}

#[test]
fn a_partial_failure_reports_each_item() {
    let (_guard, root) = scratch();
    let present = root.join("present.bin");
    let missing = root.join("missing.bin");
    fs::write(&present, b"data").unwrap();

    let sent = recycle::send(&[missing.clone(), present.clone()]);

    assert_eq!(sent.sent.len(), 1, "{sent:?}");
    assert_eq!(sent.failed.len(), 1);
    assert_eq!(sent.failed[0].0, missing);
    assert!(!present.exists());
    assert_eq!(recycle::restore(&sent.sent).unwrap().restored.len(), 1);
    assert_eq!(fs::read(&present).unwrap(), b"data");
    purge_below(&root);
}

#[test]
fn a_directory_and_its_own_contents_in_one_request() {
    let (_guard, root) = scratch();
    let dir = root.join("project");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("src").join("main.rs"), b"fn main() {}").unwrap();
    fs::write(dir.join("notes.txt"), b"notes").unwrap();

    let sent = recycle::send(&[dir.join("src").join("main.rs"), dir.clone(), dir.join("notes.txt")]);

    assert_eq!(sent.sent.len(), 1, "{sent:?}");
    assert_eq!(sent.covered.len(), 2);
    assert!(sent.failed.is_empty());
    assert!(!dir.exists());

    assert_eq!(recycle::restore(&sent.sent).unwrap().restored.len(), 1);
    assert_eq!(fs::read(dir.join("src").join("main.rs")).unwrap(), b"fn main() {}");
    assert_eq!(fs::read(dir.join("notes.txt")).unwrap(), b"notes");
    purge_below(&root);
}

#[test]
fn the_same_item_requested_twice_is_handled_once() {
    let (_guard, root) = scratch();
    let file = root.join("twice.txt");
    fs::write(&file, b"once").unwrap();

    let sent = recycle::send(&[file.clone(), file.clone()]);
    assert_eq!(sent.sent.len(), 1, "{sent:?}");
    assert!(sent.failed.is_empty());

    let twice = [sent.sent[0].clone(), sent.sent[0].clone()];
    let back = recycle::restore(&twice).unwrap();
    assert_eq!(back.restored.len(), 1, "{back:?}");
    assert!(back.failed.is_empty());
    assert_eq!(fs::read(&file).unwrap(), b"once");
    purge_below(&root);
}

#[test]
fn restore_never_overwrites_and_still_restores_the_rest() {
    let (_guard, root) = scratch();
    let blocked = root.join("notes.txt");
    let free = root.join("other.txt");
    fs::write(&blocked, b"old").unwrap();
    fs::write(&free, b"other").unwrap();
    let sent = recycle::send(&[blocked.clone(), free.clone()]);
    assert_eq!(sent.sent.len(), 2, "{sent:?}");
    fs::write(&blocked, b"new and important").unwrap();

    let back = recycle::restore(&sent.sent).unwrap();

    assert_eq!(back.restored.len(), 1, "{back:?}");
    assert_eq!(back.failed.len(), 1);
    assert_eq!(fs::read(&blocked).unwrap(), b"new and important");
    assert_eq!(fs::read(&free).unwrap(), b"other");
    purge_below(&root);
}

#[test]
fn locations_missing_from_the_recycle_bin_are_listed() {
    let (_guard, root) = scratch();
    let file = root.join("kept.txt");
    fs::write(&file, b"kept").unwrap();
    let sent = recycle::send(&[file.clone()]);
    let never = root.join("never-existed.txt");

    let back = recycle::restore(&[never.clone(), sent.sent[0].clone()]).unwrap();

    assert_eq!(back.restored.len(), 1, "{back:?}");
    assert_eq!(back.not_found.len(), 1);
    assert!(back.not_found[0].ends_with("never-existed.txt"));
    purge_below(&root);
}

#[test]
fn the_most_recently_removed_version_is_restored() {
    let (_guard, root) = scratch();
    let file = root.join("draft.txt");
    fs::write(&file, b"first").unwrap();
    assert_eq!(recycle::send(&[file.clone()]).sent.len(), 1);
    // The Recycle Bin records deletion time in whole seconds.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    fs::write(&file, b"second").unwrap();
    let sent = recycle::send(&[file.clone()]);

    assert_eq!(recycle::restore(&sent.sent).unwrap().restored.len(), 1);
    assert_eq!(fs::read(&file).unwrap(), b"second");
    purge_below(&root);
}

#[cfg(unix)]
#[test]
fn an_item_sent_through_a_linked_path_can_be_restored() {
    use std::os::unix::fs::symlink;
    let (_guard, root) = scratch();
    fs::create_dir(root.join("real")).unwrap();
    symlink(root.join("real"), root.join("alias")).unwrap();
    let through_link = root.join("alias").join("a.txt");
    fs::write(&through_link, b"via link").unwrap();

    let sent = recycle::send(&[through_link.clone()]);
    assert_eq!(sent.sent.len(), 1, "{sent:?}");

    // Both the reported location and the path originally used must work.
    let back = recycle::restore(&[through_link.clone()]).unwrap();
    assert_eq!(back.restored.len(), 1, "{back:?}");
    assert_eq!(fs::read(root.join("real").join("a.txt")).unwrap(), b"via link");
    purge_below(&root);
}

#[cfg(unix)]
#[test]
fn a_link_is_removed_without_touching_its_target() {
    use std::os::unix::fs::symlink;
    let (_guard, root) = scratch();
    fs::create_dir(root.join("target")).unwrap();
    fs::write(root.join("target").join("precious.txt"), b"precious").unwrap();
    symlink(root.join("target"), root.join("shortcut")).unwrap();

    let sent = recycle::send(&[root.join("shortcut")]);

    assert_eq!(sent.sent.len(), 1, "{sent:?}");
    assert!(fs::symlink_metadata(root.join("shortcut")).is_err());
    assert_eq!(fs::read(root.join("target").join("precious.txt")).unwrap(), b"precious");
    purge_below(&root);
}

#[test]
fn names_windows_cannot_address_safely_are_recognised() {
    for name in ["report.", "report ", "NUL", "nul.txt", "COM1", "lpt9.log", "aux"] {
        assert!(is_unsafe_windows_name(name.as_ref()), "{name}");
    }
    for name in ["report.txt", ".gitignore", "COM0", "COM10", "console.log", "auxiliary", "null"] {
        assert!(!is_unsafe_windows_name(name.as_ref()), "{name}");
    }
}

/// A location without a Recycle Bin must never lose the item silently.
/// The WSL file system, seen from Windows, is such a location.
#[cfg(windows)]
#[test]
fn an_item_on_a_volume_without_recycle_bin_is_not_destroyed() {
    let Some(dir) = std::env::var_os("PLAYVAS_NO_RECYCLE_DIR").map(PathBuf::from) else {
        eprintln!("skipped: PLAYVAS_NO_RECYCLE_DIR is not set");
        return;
    };
    let file = dir.join("must-survive.txt");
    fs::write(&file, b"must survive").unwrap();

    let sent = recycle::send(&[file.clone()]);

    assert_eq!(fs::read(&file).unwrap(), b"must survive", "{sent:?}");
    assert!(sent.sent.is_empty(), "{sent:?}");
    assert_eq!(sent.failed.len(), 1, "{sent:?}");
    eprintln!("refused as expected: {}", sent.failed[0].1);
    let _ = fs::remove_file(&file);
}
