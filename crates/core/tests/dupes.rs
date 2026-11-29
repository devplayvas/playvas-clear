use std::fs;
use std::path::Path;

use playvas_clear_core::dupes::{self, Candidate};
use playvas_clear_core::large::largest_files;
use playvas_clear_core::scan::{Progress, Tree, scan};

fn write(path: &Path, content: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// `len` bytes that differ from another call with a different `seed` from
/// position `from` on.
fn bytes(len: usize, seed: u8, from: usize) -> Vec<u8> {
    (0..len).map(|at| if at >= from { seed.wrapping_add((at % 251) as u8) } else { (at % 251) as u8 }).collect()
}

fn tree_of(root: &Path) -> Tree {
    scan(root, 4, &Progress::default()).unwrap()
}

/// The groups as sorted lists of file names relative to nothing but the name.
fn names(candidates: &[Candidate], report: &dupes::Report) -> Vec<Vec<String>> {
    let mut groups: Vec<Vec<String>> = report
        .groups
        .iter()
        .map(|group| {
            let mut names: Vec<String> = group
                .files
                .iter()
                .map(|&index| candidates[index].path.file_name().unwrap().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        })
        .collect();
    groups.sort();
    groups
}

#[test]
fn only_files_with_identical_content_are_grouped() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    // Three copies under different names and in different folders.
    let movie = bytes(300_000, 1, 0);
    write(&root.join("a/movie.mp4"), &movie);
    write(&root.join("b/movie (1).mp4"), &movie);
    write(&root.join("b/deep/final.mp4"), &movie);
    // Same size, different from the first byte on.
    write(&root.join("a/other.mp4"), &bytes(300_000, 2, 0));
    // Same size and same first block, different near the end.
    write(&root.join("a/tail1.bin"), &bytes(200_000, 3, 0));
    write(&root.join("a/tail2.bin"), &bytes(200_000, 4, 199_990));
    write(&root.join("a/tail3.bin"), &{
        let mut same_start = bytes(200_000, 3, 0);
        same_start[199_999] ^= 0xff;
        same_start
    });
    // Two small identical files, shorter than the first block.
    write(&root.join("a/note.txt"), b"same words");
    write(&root.join("b/note copy.txt"), b"same words");
    // A size of its own.
    write(&root.join("a/single.bin"), &bytes(12_345, 5, 0));

    let tree = tree_of(root);
    let candidates = dupes::candidates(&[&tree], 1, |_, _, _| true);
    assert!(candidates.iter().all(|candidate| candidate.path.file_name().unwrap() != "single.bin"));
    let report = dupes::find(&candidates, 4, &dupes::Progress::default());

    assert_eq!(
        names(&candidates, &report),
        vec![
            vec!["final.mp4".to_string(), "movie (1).mp4".to_string(), "movie.mp4".to_string()],
            vec!["note copy.txt".to_string(), "note.txt".to_string()],
        ]
    );
    assert_eq!(report.skipped, 0);
    assert!(!report.cancelled);
    // Largest reclaimable size first.
    assert_eq!(report.groups[0].size, 300_000);
    assert_eq!(report.groups[0].reclaimable(), 600_000);
    assert_eq!(report.groups[1].reclaimable(), 10);
}

#[test]
fn small_files_are_left_out_by_the_minimum_size() {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("a.txt"), b"tiny");
    write(&dir.path().join("b.txt"), b"tiny");
    write(&dir.path().join("c.bin"), &bytes(5_000, 1, 0));
    write(&dir.path().join("d.bin"), &bytes(5_000, 1, 0));
    let tree = tree_of(dir.path());
    let candidates = dupes::candidates(&[&tree], 1_000, |_, _, _| true);
    assert_eq!(candidates.len(), 2);
    let report = dupes::find(&candidates, 2, &dupes::Progress::default());
    assert_eq!(names(&candidates, &report), vec![vec!["c.bin".to_string(), "d.bin".to_string()]]);
}

#[test]
fn copies_in_different_trees_are_found() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    write(&first.path().join("photo.jpg"), &bytes(70_000, 9, 0));
    write(&second.path().join("backup/photo.jpg"), &bytes(70_000, 9, 0));
    let (one, two) = (tree_of(first.path()), tree_of(second.path()));
    let candidates = dupes::candidates(&[&one, &two], 1, |_, _, _| true);
    let report = dupes::find(&candidates, 2, &dupes::Progress::default());
    assert_eq!(report.groups.len(), 1);
    let sources: Vec<usize> = report.groups[0].files.iter().map(|&index| candidates[index].source).collect();
    assert_eq!(sources, vec![0, 1]);
}

#[test]
fn files_left_out_by_the_caller_are_not_candidates() {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("keep/a.bin"), &bytes(4_000, 1, 0));
    write(&dir.path().join("skip/a.bin"), &bytes(4_000, 1, 0));
    let tree = tree_of(dir.path());
    let candidates = dupes::candidates(&[&tree], 1, |_, _, path| !path.components().any(|part| part.as_os_str() == "skip"));
    assert_eq!(candidates.len(), 1);
    assert!(dupes::find(&candidates, 2, &dupes::Progress::default()).groups.is_empty());
}

#[test]
fn two_names_of_one_file_are_not_two_copies() {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("original.bin");
    write(&original, &bytes(90_000, 1, 0));
    if fs::hard_link(&original, dir.path().join("link.bin")).is_err() {
        return; // the file system has no hard links
    }
    let tree = tree_of(dir.path());
    let candidates = dupes::candidates(&[&tree], 1, |_, _, _| true);
    assert_eq!(candidates.len(), 2);
    assert!(dupes::find(&candidates, 2, &dupes::Progress::default()).groups.is_empty());

    // A real copy next to them is still found, once.
    write(&dir.path().join("copy.bin"), &bytes(90_000, 1, 0));
    let tree = tree_of(dir.path());
    let candidates = dupes::candidates(&[&tree], 1, |_, _, _| true);
    let report = dupes::find(&candidates, 2, &dupes::Progress::default());
    assert_eq!(report.groups.len(), 1);
    assert_eq!(report.groups[0].files.len(), 2);
}

#[test]
fn files_changed_or_removed_after_the_scan_are_skipped() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["a.bin", "b.bin", "c.bin", "d.bin"] {
        write(&dir.path().join(name), &bytes(80_000, 1, 0));
    }
    let tree = tree_of(dir.path());
    let candidates = dupes::candidates(&[&tree], 1, |_, _, _| true);
    fs::remove_file(dir.path().join("c.bin")).unwrap();
    write(&dir.path().join("d.bin"), &bytes(80_001, 1, 0));
    let report = dupes::find(&candidates, 2, &dupes::Progress::default());
    assert_eq!(names(&candidates, &report), vec![vec!["a.bin".to_string(), "b.bin".to_string()]]);
    assert_eq!(report.skipped, 2);
}

#[test]
fn a_cancelled_run_reports_nothing() {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("a.bin"), &bytes(80_000, 1, 0));
    write(&dir.path().join("b.bin"), &bytes(80_000, 1, 0));
    let tree = tree_of(dir.path());
    let candidates = dupes::candidates(&[&tree], 1, |_, _, _| true);
    let progress = dupes::Progress::default();
    progress.cancel();
    let report = dupes::find(&candidates, 2, &progress);
    assert!(report.cancelled);
    assert!(report.groups.is_empty());
    assert_eq!(report.skipped, 0);
}

#[test]
fn progress_counts_every_byte_of_the_last_step() {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("a.bin"), &bytes(150_000, 1, 0));
    write(&dir.path().join("b.bin"), &bytes(150_000, 1, 0));
    let tree = tree_of(dir.path());
    let candidates = dupes::candidates(&[&tree], 1, |_, _, _| true);
    let progress = dupes::Progress::default();
    dupes::find(&candidates, 2, &progress);
    use std::sync::atomic::Ordering;
    assert_eq!(progress.total_bytes.load(Ordering::Relaxed), 300_000);
    assert_eq!(progress.read_bytes.load(Ordering::Relaxed), 300_000);
    assert_eq!(progress.step.load(Ordering::Relaxed), 2);
}

#[test]
fn the_largest_files_come_first_and_links_are_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(&root.join("big.iso"), &vec![0u8; 9_000]);
    write(&root.join("deep/er/mid.mp4"), &vec![0u8; 5_000]);
    write(&root.join("deep/small.txt"), &vec![0u8; 100]);
    write(&root.join("empty.txt"), b"");
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("big.iso"), root.join("link.iso")).unwrap();
    let tree = tree_of(root);

    let name = |id: u32| tree.name(id).to_string_lossy().into_owned();
    let all: Vec<String> = largest_files(&tree, 10, |_| true).into_iter().map(name).collect();
    assert_eq!(all, vec!["big.iso", "mid.mp4", "small.txt"]);
    let two: Vec<String> = largest_files(&tree, 2, |_| true).into_iter().map(name).collect();
    assert_eq!(two, vec!["big.iso", "mid.mp4"]);
    let small: Vec<String> = largest_files(&tree, 10, |node| node.size < 6_000).into_iter().map(name).collect();
    assert_eq!(small, vec!["mid.mp4", "small.txt"]);
    assert!(largest_files(&tree, 0, |_| true).is_empty());
}

#[test]
fn a_file_rewritten_with_the_same_length_after_the_scan_is_not_grouped() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["a.bin", "b.bin", "c.bin"] {
        write(&dir.path().join(name), &bytes(90_000, 1, 0));
    }
    let tree = tree_of(dir.path());
    let candidates = dupes::candidates(&[&tree], 1, |_, _, _| true);
    write(&dir.path().join("c.bin"), &bytes(90_000, 2, 80_000));
    let report = dupes::find(&candidates, 2, &dupes::Progress::default());
    assert_eq!(names(&candidates, &report), vec![vec!["a.bin".to_string(), "b.bin".to_string()]]);
}

#[test]
fn a_run_cancelled_on_the_way_reports_no_groups() {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("small1.txt"), b"same words");
    write(&dir.path().join("small2.txt"), b"same words");
    let large = vec![5u8; 24 * 1024 * 1024];
    for name in ["l1.bin", "l2.bin", "l3.bin", "l4.bin"] {
        write(&dir.path().join(name), &large);
    }
    let tree = tree_of(dir.path());
    let candidates = dupes::candidates(&[&tree], 1, |_, _, _| true);
    let progress = dupes::Progress::default();
    let report = std::thread::scope(|scope| {
        scope.spawn(|| {
            use std::sync::atomic::Ordering;
            // Wait until whole files are compared, then cancel.
            while progress.step.load(Ordering::Relaxed) < 2 {
                std::thread::yield_now();
            }
            progress.cancel();
        });
        dupes::find(&candidates, 1, &progress)
    });
    // Whether the cancellation came in time or not, a cancelled run never
    // reports groups, not even the small ones settled before it.
    assert!(report.cancelled);
    assert!(report.groups.is_empty());
}
