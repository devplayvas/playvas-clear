use std::fs;
use std::path::Path;

use playvas_clear_core::scan::{NO_PARENT, Progress, scan};

fn write(path: &Path, len: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![7u8; len]).unwrap();
}

fn child(tree: &playvas_clear_core::scan::Tree, parent: u32, name: &str) -> u32 {
    tree.children(parent)
        .iter()
        .copied()
        .find(|&id| tree.name(id) == name)
        .unwrap_or_else(|| panic!("missing child {name}"))
}

#[test]
fn counts_sizes_and_rolls_them_up() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(&root.join("a.bin"), 100);
    write(&root.join("docs/b.bin"), 2_000);
    write(&root.join("docs/deep/c.bin"), 30_000);
    write(&root.join("docs/deep/empty.bin"), 0);
    fs::create_dir_all(root.join("hollow/inner")).unwrap();

    let tree = scan(root, 4, &Progress::default()).unwrap();

    assert_eq!(tree.stats.files, 4);
    assert_eq!(tree.stats.dirs, 5); // root, docs, deep, hollow, inner
    assert_eq!(tree.stats.bytes, 32_100);
    assert_eq!(tree.stats.errors, 0);
    assert!(!tree.stats.cancelled);
    assert_eq!(tree.len(), 9);

    let docs = child(&tree, 0, "docs");
    let deep = child(&tree, docs, "deep");
    let hollow = child(&tree, 0, "hollow");
    assert!(tree.node(docs).is_dir());
    assert_eq!(tree.node(docs).size, 32_000);
    assert_eq!(tree.node(docs).files, 3);
    assert_eq!(tree.node(deep).size, 30_000);
    assert_eq!(tree.node(hollow).size, 0);
    assert_eq!(tree.node(hollow).files, 0);
    assert_eq!(tree.node(0).parent, NO_PARENT);
    assert_eq!(tree.node(0).files, 4);

    let c = child(&tree, deep, "c.bin");
    let canonical = root.canonicalize().unwrap();
    assert_eq!(tree.path(c).unwrap(), canonical.join("docs").join("deep").join("c.bin"));
    assert_eq!(tree.path(0).unwrap(), canonical);
    assert_eq!(tree.path(tree.len() as u32), None);
    assert!(tree.nodes().iter().all(|n| !n.is_incomplete()));
}

#[test]
fn every_child_has_a_larger_id_than_its_parent() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..40 {
        write(&dir.path().join(format!("d{}/e{}/f{}.bin", i % 5, i % 3, i)), i);
    }
    let tree = scan(dir.path(), 8, &Progress::default()).unwrap();
    for (id, node) in tree.nodes().iter().enumerate().skip(1) {
        assert!((node.parent as usize) < id, "node {id} precedes its parent");
    }
    assert_eq!(tree.stats.files, 40);
    assert_eq!(tree.stats.bytes, (0..40).sum::<usize>() as u64);
}

#[test]
fn result_does_not_depend_on_thread_count() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..200 {
        write(&dir.path().join(format!("x{}/y{}/z{}.bin", i % 7, i % 4, i)), i * 3);
    }
    let one = scan(dir.path(), 1, &Progress::default()).unwrap();
    let many = scan(dir.path(), 16, &Progress::default()).unwrap();
    assert_eq!(one.stats, many.stats);
    assert_eq!(one.len(), many.len());
}

#[cfg(unix)]
#[test]
fn links_are_recorded_but_never_followed() {
    use std::os::unix::fs::symlink;
    let outside = tempfile::tempdir().unwrap();
    write(&outside.path().join("secret.bin"), 9_999);
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("real.bin"), 10);
    symlink(outside.path(), dir.path().join("to_dir")).unwrap();
    symlink(outside.path().join("secret.bin"), dir.path().join("to_file")).unwrap();
    symlink(dir.path(), dir.path().join("loop")).unwrap();

    let tree = scan(dir.path(), 4, &Progress::default()).unwrap();

    assert_eq!(tree.stats.links_skipped, 3);
    assert_eq!(tree.stats.files, 1);
    assert_eq!(tree.stats.dirs, 1);
    assert_eq!(tree.stats.bytes, 10);
    let link = child(&tree, 0, "to_dir");
    assert!(tree.node(link).is_link());
    assert!(!tree.node(link).is_dir());
    assert!(tree.children(link).is_empty());
}

#[cfg(unix)]
#[test]
fn a_link_is_rejected_as_scan_root() {
    use std::os::unix::fs::symlink;
    let target = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let link = dir.path().join("link");
    symlink(target.path(), &link).unwrap();
    assert!(scan(&link, 2, &Progress::default()).is_err());
}

#[test]
fn a_file_or_missing_path_is_rejected_as_scan_root() {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("f.bin"), 1);
    assert!(scan(&dir.path().join("f.bin"), 2, &Progress::default()).is_err());
    assert!(scan(&dir.path().join("missing"), 2, &Progress::default()).is_err());
}

#[cfg(unix)]
#[test]
fn unreadable_directories_are_counted_and_skipped() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("ok/a.bin"), 5);
    write(&dir.path().join("locked/b.bin"), 500);
    let locked = dir.path().join("locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let readable_anyway = fs::read_dir(&locked).is_ok(); // true when running as root

    let tree = scan(dir.path(), 4, &Progress::default()).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();

    if !readable_anyway {
        assert_eq!(tree.stats.errors, 1);
        assert_eq!(tree.stats.bytes, 5);
        assert_eq!(tree.stats.files, 1);
        // The locked directory looks empty but must not be reported as such.
        let locked_id = child(&tree, 0, "locked");
        assert_eq!(tree.node(locked_id).files, 0);
        assert!(tree.node(locked_id).is_unreadable());
        assert!(tree.node(locked_id).is_incomplete());
        assert!(tree.node(0).is_incomplete());
        assert!(!tree.node(0).is_unreadable());
        assert!(!tree.node(child(&tree, 0, "ok")).is_incomplete());
    }
    assert_eq!(tree.stats.dirs, 3);
}

#[cfg(unix)]
#[test]
fn names_that_are_not_valid_unicode_survive() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    let odd = OsStr::from_bytes(b"bad\xff\xfename.bin");
    fs::write(dir.path().join(odd), b"12345").unwrap();
    write(&dir.path().join("한글 이름.bin"), 3);

    let tree = scan(dir.path(), 2, &Progress::default()).unwrap();

    let names: Vec<_> = tree.children(0).iter().map(|&id| tree.name(id).to_owned()).collect();
    assert!(names.iter().any(|n| n == odd));
    assert!(names.iter().any(|n| n == "한글 이름.bin"));
    let id = tree.children(0).iter().copied().find(|&id| tree.name(id) == odd).unwrap();
    assert_eq!(fs::read(tree.path(id).unwrap()).unwrap(), b"12345");
}

#[test]
fn a_cancelled_scan_returns_without_walking() {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("a/b.bin"), 10);
    let progress = Progress::default();
    progress.cancel();

    let tree = scan(dir.path(), 2, &progress).unwrap();

    assert!(tree.stats.cancelled);
    assert_eq!(tree.stats.files, 0);
    assert_eq!(tree.len(), 1);
    assert!(tree.node(0).is_unreadable());
}

#[test]
fn progress_counters_match_the_result() {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    for i in 0..25 {
        write(&dir.path().join(format!("p{}/q{}.bin", i % 4, i)), 11);
    }
    let progress = Progress::default();
    let tree = scan(dir.path(), 4, &progress).unwrap();
    assert_eq!(progress.files.load(Ordering::Relaxed), tree.stats.files);
    assert_eq!(progress.dirs.load(Ordering::Relaxed), tree.stats.dirs);
    assert_eq!(progress.bytes.load(Ordering::Relaxed), tree.stats.bytes);
}

#[test]
fn an_empty_directory_scans_to_a_single_root() {
    let dir = tempfile::tempdir().unwrap();
    let tree = scan(dir.path(), 2, &Progress::default()).unwrap();
    assert_eq!(tree.len(), 1);
    assert_eq!(tree.stats.dirs, 1);
    assert_eq!(tree.stats.bytes, 0);
}

#[cfg(windows)]
#[test]
fn junctions_are_recorded_but_never_followed() {
    let outside = tempfile::tempdir().unwrap();
    write(&outside.path().join("secret.bin"), 9_999);
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("real.bin"), 10);
    let junction = dir.path().join("to_dir");
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&junction)
        .arg(outside.path())
        .output()
        .unwrap();
    assert!(made.status.success(), "mklink failed: {made:?}");

    let tree = scan(dir.path(), 4, &Progress::default()).unwrap();

    assert_eq!(tree.stats.links_skipped, 1);
    assert_eq!(tree.stats.files, 1);
    assert_eq!(tree.stats.dirs, 1);
    assert_eq!(tree.stats.bytes, 10);
    let link = child(&tree, 0, "to_dir");
    assert!(tree.node(link).is_link());
    assert!(tree.children(link).is_empty());
    assert!(scan(&junction, 2, &Progress::default()).is_err());
}

#[cfg(windows)]
#[test]
fn long_and_non_ascii_paths_are_scanned() {
    let dir = tempfile::tempdir().unwrap();
    let mut deep = dir.path().to_path_buf();
    for i in 0..12 {
        deep.push(format!("아주 긴 폴더 이름 {i:02} 0123456789 0123456789"));
    }
    assert!(deep.as_os_str().len() > 300);
    write(&deep.join("끝 파일.bin"), 77);

    let tree = scan(dir.path(), 4, &Progress::default()).unwrap();

    assert_eq!(tree.stats.files, 1);
    assert_eq!(tree.stats.dirs, 13);
    assert_eq!(tree.stats.bytes, 77);
    assert_eq!(tree.stats.errors, 0);
}

#[test]
fn a_scan_cancelled_midway_marks_every_unfinished_directory() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..3_000 {
        write(&dir.path().join(format!("a{}/b{}/c{}/f{}.bin", i % 10, i % 7, i % 5, i)), 1);
    }
    let progress = Progress::default();
    let tree = std::thread::scope(|s| {
        s.spawn(|| {
            use std::sync::atomic::Ordering;
            while progress.dirs.load(Ordering::Relaxed) < 40 {
                std::thread::yield_now();
            }
            progress.cancel();
        });
        scan(dir.path(), 2, &progress).unwrap()
    });

    assert!(tree.stats.cancelled);
    // Whatever the timing was: a directory that is not marked incomplete
    // must list exactly what is on the disk.
    for id in 0..tree.len() as u32 {
        let node = tree.node(id);
        let Some(path) = tree.path(id) else { continue };
        if node.is_dir() && !node.is_incomplete() {
            let on_disk = fs::read_dir(&path).unwrap().count();
            assert_eq!(tree.children(id).len(), on_disk, "{}", path.display());
        }
    }
    if tree.stats.files < 3_000 {
        assert!(tree.node(0).is_incomplete());
    }
}

#[cfg(unix)]
#[test]
fn a_root_reached_through_a_link_is_reported_by_its_real_path() {
    use std::os::unix::fs::symlink;
    let real = tempfile::tempdir().unwrap();
    write(&real.path().join("sub/a.bin"), 3);
    let other = tempfile::tempdir().unwrap();
    symlink(real.path(), other.path().join("alias")).unwrap();

    let tree = scan(&other.path().join("alias/sub"), 2, &Progress::default()).unwrap();

    assert_eq!(tree.root_path(), real.path().canonicalize().unwrap().join("sub"));
}

#[cfg(windows)]
#[test]
fn names_ending_in_a_dot_stay_separate_from_their_neighbours() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap(); // extended-length form
    fs::create_dir(root.join("plain")).unwrap();
    fs::write(root.join("plain").join("in_plain.bin"), vec![1u8; 100]).unwrap();
    fs::create_dir(root.join("plain.")).unwrap();
    fs::write(root.join("plain.").join("in_dotted.bin"), vec![2u8; 7]).unwrap();

    let tree = scan(dir.path(), 4, &Progress::default()).unwrap();

    let plain = child(&tree, 0, "plain");
    let dotted = child(&tree, 0, "plain.");
    assert_eq!(tree.node(plain).size, 100);
    assert_eq!(tree.node(dotted).size, 7);
    assert_eq!(tree.stats.bytes, 107);
    let inner = child(&tree, dotted, "in_dotted.bin");
    assert_eq!(fs::read(tree.path(inner).unwrap()).unwrap(), vec![2u8; 7]);
    fs::remove_dir_all(root.join("plain.")).unwrap();
}

#[cfg(windows)]
#[test]
fn a_drive_root_is_accepted_as_scan_root() {
    let drive = std::env::temp_dir().to_string_lossy()[..2].to_string(); // e.g. "C:"
    let progress = Progress::default();
    progress.cancel(); // only the root is resolved; nothing is walked
    let tree = scan(Path::new(&format!(r"{drive}\")), 1, &progress).unwrap();
    assert!(tree.root_path().to_string_lossy().ends_with(&format!(r"{drive}\")));
}

#[test]
fn directories_report_the_category_that_fills_them() {
    use playvas_clear_core::kind::Kind;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(&root.join("media/clip.mp4"), 9_000);
    write(&root.join("media/cover.jpg"), 1_000);
    write(&root.join("media/sub/song.mp3"), 500);
    write(&root.join("papers/a.pdf"), 300);
    write(&root.join("papers/b.pdf"), 300);
    write(&root.join("papers/big.zip"), 500);
    write(&root.join("zero/empty.mp4"), 0);
    fs::create_dir_all(root.join("hollow")).unwrap();

    let tree = scan(root, 4, &Progress::default()).unwrap();

    let media = child(&tree, 0, "media");
    assert_eq!(tree.node(child(&tree, media, "clip.mp4")).kind(), Kind::Video);
    assert_eq!(tree.node(media).kind(), Kind::Video);
    assert_eq!(tree.node(child(&tree, media, "sub")).kind(), Kind::Audio);
    // Two documents of 300 bytes together outweigh one archive of 500.
    assert_eq!(tree.node(child(&tree, 0, "papers")).kind(), Kind::Document);
    assert_eq!(tree.node(child(&tree, 0, "zero")).kind(), Kind::Other);
    assert_eq!(tree.node(child(&tree, 0, "hollow")).kind(), Kind::Other);
    assert_eq!(tree.node(0).kind(), Kind::Video);

    let totals = tree.stats.kind_bytes;
    assert_eq!(totals[Kind::Video as usize], 9_000);
    assert_eq!(totals[Kind::Image as usize], 1_000);
    assert_eq!(totals[Kind::Audio as usize], 500);
    assert_eq!(totals[Kind::Document as usize], 600);
    assert_eq!(totals[Kind::Archive as usize], 500);
    assert_eq!(totals.iter().sum::<u64>(), tree.stats.bytes);
}

#[test]
fn modification_times_are_recorded_and_rolled_up() {
    use std::time::{Duration, UNIX_EPOCH};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(&root.join("old/a.bin"), 1);
    write(&root.join("old/deep/b.bin"), 1);
    write(&root.join("new/c.bin"), 1);
    fs::create_dir_all(root.join("hollow")).unwrap();
    let set = |path: &str, seconds: u64| {
        fs::File::options().write(true).open(root.join(path)).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(seconds)).unwrap();
    };
    set("old/a.bin", 1_000_000_000);
    set("old/deep/b.bin", 1_200_000_000);
    set("new/c.bin", 1_700_000_000);

    let tree = scan(root, 2, &Progress::default()).unwrap();

    let old = child(&tree, 0, "old");
    assert_eq!(tree.node(child(&tree, old, "a.bin")).modified(), 1_000_000_000);
    assert_eq!(tree.node(child(&tree, old, "deep")).modified(), 1_200_000_000);
    assert_eq!(tree.node(old).modified(), 1_200_000_000, "a folder carries the latest time below it");
    assert_eq!(tree.node(child(&tree, 0, "new")).modified(), 1_700_000_000);
    assert_eq!(tree.node(child(&tree, 0, "hollow")).modified(), 0, "nothing inside, nothing known");
    assert_eq!(tree.node(0).modified(), 1_700_000_000);
    assert_eq!(std::mem::size_of::<playvas_clear_core::scan::Node>(), 32);
}

#[test]
fn a_file_removed_after_the_scan_is_taken_out_of_every_size_above_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(&root.join("a.bin"), 100);
    write(&root.join("docs/b.bin"), 2_000);
    write(&root.join("docs/deep/c.bin"), 30_000);
    let mut tree = scan(root, 2, &Progress::default()).unwrap();
    // As removals name them: not in the canonical form the scan keeps.
    let canonical = std::path::PathBuf::from(playvas_clear_core::scan::display_path(&root.canonicalize().unwrap()));
    let (docs, kinds_before) = (child(&tree, 0, "docs"), tree.stats.kind_bytes.iter().sum::<u64>());
    let deep = child(&tree, docs, "deep");
    let c = child(&tree, deep, "c.bin");

    assert_eq!(tree.forget(&[canonical.join("docs").join("deep").join("c.bin")]), 30_000);
    assert_eq!((tree.node(deep).size, tree.node(deep).files), (0, 0));
    assert_eq!((tree.node(docs).size, tree.node(docs).files), (2_000, 1));
    assert_eq!((tree.node(0).size, tree.node(0).files), (2_100, 2));
    assert_eq!((tree.stats.bytes, tree.stats.files), (2_100, 2));
    assert_eq!(tree.stats.kind_bytes.iter().sum::<u64>(), kinds_before - 30_000);
    assert!(tree.node(c).is_removed());
    // The ids stay; the entry is still there and named.
    assert_eq!(child(&tree, deep, "c.bin"), c);

    // Nothing is taken twice, nor for what the scan did not see or a folder.
    assert_eq!(tree.forget(&[canonical.join("docs").join("deep").join("c.bin")]), 0);
    assert_eq!(tree.forget(&[canonical.join("docs").join("missing.bin")]), 0);
    assert_eq!(tree.forget(&[canonical.join("docs")]), 0);
    assert_eq!(tree.forget(&[Path::new("/elsewhere/a.bin").to_path_buf()]), 0);
    assert_eq!(tree.node(0).size, 2_100);
}

#[test]
fn names_are_found_ignoring_case() {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("Docs/Report.bin"), 10);
    let tree = scan(dir.path(), 1, &Progress::default()).unwrap();
    let canonical = dir.path().canonicalize().unwrap();
    let docs = child(&tree, 0, "Docs");
    // Both the canonical form and the one people write are found.
    assert!(tree.find(&std::path::PathBuf::from(playvas_clear_core::scan::display_path(&canonical)).join("Docs")).is_some());
    assert_eq!(tree.find(&canonical.join("docs").join("REPORT.BIN")), Some(child(&tree, docs, "Report.bin")));
}

#[test]
fn many_files_of_one_folder_are_taken_out_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    for at in 0..20_000 {
        write(&cache.join(format!("f_{at:06}")), 1);
    }
    write(&dir.path().join("keep.bin"), 5);
    let mut tree = scan(dir.path(), 4, &Progress::default()).unwrap();
    let canonical = std::path::PathBuf::from(playvas_clear_core::scan::display_path(&dir.path().canonicalize().unwrap()));
    // Twice the same file, and one written in other case.
    let mut gone: Vec<_> = (0..20_000).map(|at| canonical.join("cache").join(format!("f_{at:06}"))).collect();
    gone.push(canonical.join("cache").join("f_000000"));
    gone.push(canonical.join("CACHE").join("F_000001"));
    let started = std::time::Instant::now();
    assert_eq!(tree.forget(&gone), 20_000);
    assert!(started.elapsed() < std::time::Duration::from_secs(2), "took {:?}", started.elapsed());
    assert_eq!((tree.node(0).size, tree.node(0).files), (5, 1));
}

#[test]
fn a_folder_nested_thousands_of_levels_deep_is_read_to_a_limit_and_shown_as_not_read() {
    use playvas_clear_core::scan::MAX_DEPTH;
    let dir = tempfile::tempdir().unwrap();
    let mut deep = dir.path().to_path_buf();
    for _ in 0..1500 {
        deep.push("d");
    }
    fs::create_dir_all(&deep).unwrap();
    write(&deep.join("lost.bin"), 5);
    write(&dir.path().join("kept.bin"), 7);

    let tree = scan(dir.path(), 4, &Progress::default()).unwrap();
    assert_eq!(tree.stats.bytes, 7);
    assert!(tree.stats.errors >= 1);
    assert!(tree.node(0).is_incomplete());
    let depth = |mut id: u32| {
        let mut levels = 0;
        while tree.node(id).parent != NO_PARENT {
            id = tree.node(id).parent;
            levels += 1;
        }
        levels
    };
    let deepest = (0..tree.len() as u32).max_by_key(|&id| depth(id)).unwrap();
    assert_eq!(depth(deepest), MAX_DEPTH);
    assert!(tree.node(deepest).is_unreadable());
    assert!(tree.path(deepest).is_some());
    // The rest of the deep chain is left undone, not lost from view.
    let _ = fs::remove_dir_all(dir.path().join("d"));
}
