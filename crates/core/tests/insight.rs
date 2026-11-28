use std::fs;
use std::path::Path;

use playvas_clear_core::insight::{Growth, Snapshot, growth, relative_path, snapshot, top_folders};
use playvas_clear_core::scan::{Progress, Tree, scan};

fn write(path: &Path, len: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![1u8; len]).unwrap();
}

fn scanned(dir: &Path) -> Tree {
    scan(dir, 2, &Progress::default()).unwrap()
}

#[test]
fn top_folders_name_the_specific_places() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    // One user folder holds nearly everything below Users.
    write(&root.join("Users/me/Videos/rec/a.mp4"), 500_000);
    write(&root.join("Users/me/Videos/rec/b.mp4"), 400_000);
    write(&root.join("Users/me/Downloads/setup.zip"), 300_000);
    write(&root.join("Users/me/Pictures/trip/p.jpg"), 150_000);
    write(&root.join("Program Files/Game/data.pak"), 250_000);
    write(&root.join("Windows/system.dll"), 100_000);
    write(&root.join("pagefile.sys"), 900_000);
    let tree = scanned(root);

    let top: Vec<String> = top_folders(&tree, 5).into_iter().map(|id| relative_path(&tree, id)).collect();

    assert_eq!(top.len(), 5);
    assert_eq!(top[0], "Users/me/Videos/rec", "{top:?}");
    assert!(top.contains(&"Users/me/Downloads".to_string()), "{top:?}");
    assert!(!top.contains(&"Users".to_string()) && !top.contains(&"Users/me".to_string()), "{top:?}");
    // Files are not folders, however large.
    assert!(top.iter().all(|path| path != "pagefile.sys"));
    let sizes: Vec<u64> = top_folders(&tree, 5).into_iter().map(|id| tree.node(id).size).collect();
    assert!(sizes.windows(2).all(|pair| pair[0] >= pair[1]), "{sizes:?}");
}

#[test]
fn top_folders_handle_small_and_empty_trees() {
    let dir = tempfile::tempdir().unwrap();
    assert!(top_folders(&scanned(dir.path()), 5).is_empty());
    write(&dir.path().join("only/file.bin"), 10);
    let tree = scanned(dir.path());
    assert_eq!(top_folders(&tree, 5).len(), 1);
    assert!(top_folders(&tree, 0).is_empty());
}

#[test]
fn a_snapshot_records_the_larger_folders_down_to_a_depth() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(&root.join("a/b/c/d/deep.bin"), 5_000);
    write(&root.join("a/small/x.bin"), 10);
    write(&root.join("e/f.bin"), 2_000);
    let tree = scanned(root);

    let taken = snapshot(&tree, 42, 3, 1_000, 100);

    assert_eq!(taken.finished_at, 42);
    assert_eq!(taken.bytes, 7_010);
    assert_eq!(taken.files, 3);
    assert_eq!(taken.kind_bytes.iter().sum::<u64>(), 7_010);
    let paths: Vec<&str> = taken.folders.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(paths, ["a", "a/b", "a/b/c", "e"], "depth 3, no folder below the minimum, largest first");
    assert_eq!(snapshot(&tree, 0, 3, 1_000, 2).folders.len(), 2);

    let text = serde_json::to_string(&taken).unwrap();
    assert_eq!(serde_json::from_str::<Snapshot>(&text).unwrap(), taken);
}

fn shot(folders: &[(&str, u64)]) -> Snapshot {
    Snapshot {
        folders: folders.iter().map(|(path, size)| (path.to_string(), *size)).collect(),
        ..Snapshot::default()
    }
}

#[test]
fn growth_names_the_most_specific_folder() {
    let before = shot(&[("Users", 1_000), ("Users/me", 900), ("Users/me/Videos", 500), ("Users/me/Downloads", 300), ("Windows", 400)]);
    let after = shot(&[("Users", 1_650), ("Users/me", 1_550), ("Users/me/Videos", 1_100), ("Users/me/Downloads", 350), ("Windows", 390)]);

    let grown = growth(&before, &after, 40, 10);

    assert_eq!(
        grown,
        vec![
            Growth { path: "Users/me/Videos".into(), before: 500, after: 1_100 },
            Growth { path: "Users/me/Downloads".into(), before: 300, after: 350 },
        ]
    );
}

#[test]
fn a_parent_is_listed_when_it_grew_by_itself() {
    let before = shot(&[("Data", 1_000), ("Data/a", 400)]);
    let after = shot(&[("Data", 2_000), ("Data/a", 500)]);
    let grown = growth(&before, &after, 50, 10);
    assert_eq!(grown.iter().map(|g| g.path.as_str()).collect::<Vec<_>>(), ["Data", "Data/a"]);
}

#[test]
fn new_folders_count_from_zero_and_unknown_ones_are_ignored() {
    let before = shot(&[("Users", 1_000)]);
    let after = shot(&[("Users", 1_900), ("Users/new", 900), ("Elsewhere/deep", 5_000)]);

    let grown = growth(&before, &after, 100, 10);

    assert_eq!(grown, vec![Growth { path: "Users/new".into(), before: 0, after: 900 }]);
    // Nothing grew: nothing is reported, and shrinking is not growth.
    assert!(growth(&after, &after, 100, 10).is_empty());
    assert!(growth(&after, &before, 100, 10).is_empty());
    assert_eq!(growth(&before, &after, 100, 0).len(), 0);
}
