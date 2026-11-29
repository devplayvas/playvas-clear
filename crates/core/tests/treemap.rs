use std::fs;
use std::path::Path;

use playvas_clear_core::scan::{Progress, Tree, scan};
use playvas_clear_core::treemap::{OTHER, Options, Tile, layout};

fn write(path: &Path, len: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![1u8; len]).unwrap();
}

/// A tree with a few large and many small entries on several levels.
fn sample() -> (tempfile::TempDir, Tree) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(&root.join("video.bin"), 400_000);
    write(&root.join("archive.bin"), 150_000);
    write(&root.join("empty.bin"), 0);
    for i in 0..30 {
        write(&root.join(format!("photos/p{i}.bin")), 3_000 + i * 500);
    }
    for i in 0..200 {
        write(&root.join(format!("cache/a{}/c{i}.bin", i % 8)), 50 + i);
    }
    write(&root.join("docs/deep/deeper/note.bin"), 60_000);
    write(&root.join("docs/plan.bin"), 20_000);
    fs::create_dir_all(root.join("hollow")).unwrap();
    let tree = scan(root, 4, &Progress::default()).unwrap();
    (dir, tree)
}

fn area(tile: &Tile) -> f64 {
    tile.w as f64 * tile.h as f64
}

fn overlap(a: &Tile, b: &Tile) -> f64 {
    let w = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
    let h = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
    if w > 0.0 && h > 0.0 { w as f64 * h as f64 } else { 0.0 }
}

fn child(tree: &Tree, parent: u32, name: &str) -> u32 {
    *tree.children(parent).iter().find(|&&id| tree.name(id) == name).unwrap()
}

#[test]
fn tiles_fill_the_area_in_proportion_to_size() {
    let (_guard, tree) = sample();
    let options = Options { min_side: 0.0, max_depth: 1, ..Options::default() };

    let tiles = layout(&tree, 0, 1000.0, 600.0, &options);

    // Every entry with a size gets a tile; empty ones get none.
    assert_eq!(tiles.len(), 5); // video, archive, photos, cache, docs
    let total: f64 = tiles.iter().map(area).sum();
    assert!((total - 600_000.0).abs() < 600.0, "covered {total}");
    let bytes: u64 = tiles.iter().map(|t| t.size).sum();
    assert_eq!(bytes, tree.node(0).size);
    for tile in &tiles {
        let expected = tile.size as f64 / bytes as f64 * 600_000.0;
        assert!((area(tile) - expected).abs() < expected * 0.005 + 1.0, "{tile:?}");
        assert_eq!(tile.size, tree.node(tile.id).size);
        assert_eq!(tile.depth, 0);
        assert_eq!(tile.parent, 0);
    }
}

#[test]
fn tiles_stay_inside_their_parent_and_never_overlap_siblings() {
    let (_guard, tree) = sample();
    let options = Options { min_side: 2.0, ..Options::default() };

    let tiles = layout(&tree, 0, 1200.0, 800.0, &options);

    assert!(tiles.iter().any(|t| t.depth >= 2), "expected nested levels");
    for tile in &tiles {
        assert!(tile.x.is_finite() && tile.y.is_finite() && tile.w > 0.0 && tile.h > 0.0, "{tile:?}");
        let (px, py, pw, ph) = match tiles.iter().find(|p| p.id == tile.parent && p.id != OTHER) {
            Some(parent) if tile.depth > 0 => (parent.x, parent.y, parent.w, parent.h),
            _ => (0.0, 0.0, 1200.0, 800.0),
        };
        let slack = 0.01;
        assert!(tile.x >= px - slack && tile.y >= py - slack, "{tile:?}");
        assert!(tile.x + tile.w <= px + pw + slack && tile.y + tile.h <= py + ph + slack, "{tile:?}");
    }
    for (i, a) in tiles.iter().enumerate() {
        for b in &tiles[i + 1..] {
            if a.parent == b.parent {
                assert!(overlap(a, b) < 0.05, "{a:?} overlaps {b:?}");
            }
        }
    }
}

#[test]
fn a_parent_is_listed_before_its_contents() {
    let (_guard, tree) = sample();
    let tiles = layout(&tree, 0, 1200.0, 800.0, &Options::default());
    for (index, tile) in tiles.iter().enumerate() {
        if tile.depth > 0 {
            let parent = tiles.iter().position(|p| p.id == tile.parent).unwrap();
            assert!(parent < index, "{tile:?}");
            assert_eq!(tiles[parent].depth + 1, tile.depth);
        }
    }
}

#[test]
fn entries_too_small_to_draw_are_merged_into_one_tile() {
    let (_guard, tree) = sample();
    let photos = child(&tree, 0, "photos"); // 30 files of 3,000 to 17,500 bytes
    let fine = Options { min_side: 0.0, max_depth: 1, ..Options::default() };
    let coarse = Options { min_side: 40.0, max_depth: 1, ..Options::default() };

    let all = layout(&tree, photos, 300.0, 200.0, &fine);
    let merged = layout(&tree, photos, 300.0, 200.0, &coarse);

    assert_eq!(all.len(), 30);
    assert!(all.iter().all(|t| t.id != OTHER));
    assert!(merged.len() < all.len(), "{} tiles", merged.len());
    assert!(merged.len() > 2, "{} tiles", merged.len());
    let others: Vec<_> = merged.iter().filter(|t| t.id == OTHER).collect();
    assert_eq!(others.len(), 1);
    // Every tile drawn on its own is large enough; only the merged one may not be.
    for tile in merged.iter().filter(|t| t.id != OTHER) {
        assert!(area(tile) >= 1_600.0 * 0.99, "{tile:?}");
    }
    // Nothing is lost: the tiles still add up to the directory.
    assert_eq!(merged.iter().map(|t| t.size).sum::<u64>(), tree.node(photos).size);
    let covered: f64 = merged.iter().map(area).sum();
    assert!((covered - 60_000.0).abs() < 60.0, "covered {covered}");

    // When everything is too small, a single tile stands for the directory.
    let tiny = layout(&tree, photos, 30.0, 20.0, &coarse);
    assert_eq!(tiny.len(), 1);
    assert_eq!(tiny[0].id, OTHER);
    assert_eq!(tiny[0].size, tree.node(photos).size);
}

#[test]
fn depth_and_tile_limits_are_respected() {
    let (_guard, tree) = sample();
    let shallow = Options { min_side: 0.0, max_depth: 2, ..Options::default() };
    let tiles = layout(&tree, 0, 2000.0, 2000.0, &shallow);
    assert!(tiles.iter().all(|t| t.depth <= 1));
    assert!(tiles.iter().any(|t| t.depth == 1));

    let capped = Options { min_side: 0.0, max_tiles: 6, ..Options::default() };
    let few = layout(&tree, 0, 2000.0, 2000.0, &capped);
    let unlimited = layout(&tree, 0, 2000.0, 2000.0, &Options { min_side: 0.0, ..Options::default() });
    assert!(few.len() < unlimited.len());
    assert_eq!(&few[..5], &unlimited[..5]);
}

#[test]
fn the_layout_is_deterministic() {
    let (_guard, tree) = sample();
    let a = layout(&tree, 0, 1366.0, 768.0, &Options::default());
    let b = layout(&tree, 0, 1366.0, 768.0, &Options::default());
    assert_eq!(a, b);
}

#[test]
fn degenerate_input_yields_no_tiles() {
    let (_guard, tree) = sample();
    let hollow = child(&tree, 0, "hollow");
    let file = child(&tree, 0, "video.bin");
    let options = Options::default();
    assert!(layout(&tree, hollow, 800.0, 600.0, &options).is_empty());
    assert!(layout(&tree, file, 800.0, 600.0, &options).is_empty());
    assert!(layout(&tree, 0, 0.0, 600.0, &options).is_empty());
    assert!(layout(&tree, 0, 800.0, -5.0, &options).is_empty());
    assert!(layout(&tree, 0, f32::NAN, 600.0, &options).is_empty());
    assert!(layout(&tree, tree.len() as u32 + 7, 800.0, 600.0, &options).is_empty());
    assert!(layout(&tree, 0, 800.0, 600.0, &Options { max_depth: 0, ..options }).is_empty());
}

#[test]
fn a_single_entry_takes_the_whole_area() {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("only.bin"), 1234);
    let tree = scan(dir.path(), 1, &Progress::default()).unwrap();
    let tiles = layout(&tree, 0, 640.0, 480.0, &Options::default());
    assert_eq!(tiles.len(), 1);
    assert_eq!((tiles[0].x, tiles[0].y, tiles[0].w, tiles[0].h), (0.0, 0.0, 640.0, 480.0));
}

#[test]
fn tiles_are_reasonably_square() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..64 {
        write(&dir.path().join(format!("f{i}.bin")), 10_000);
    }
    let tree = scan(dir.path(), 2, &Progress::default()).unwrap();
    let tiles = layout(&tree, 0, 800.0, 800.0, &Options { min_side: 0.0, ..Options::default() });
    assert_eq!(tiles.len(), 64);
    for tile in &tiles {
        let ratio = (tile.w / tile.h).max(tile.h / tile.w);
        assert!(ratio < 1.5, "{tile:?}");
    }
}

#[test]
fn a_chain_of_single_directories_becomes_one_tile() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(&root.join("Users/me/AppData/Local/cache.bin"), 5_000);
    write(&root.join("Users/me/AppData/Local/data.bin"), 3_000);
    write(&root.join("Users/me/AppData/Local/empty.bin"), 0);
    write(&root.join("other.bin"), 4_000);
    let tree = scan(root, 2, &Progress::default()).unwrap();
    let users = child(&tree, 0, "Users");
    let local = child(&tree, child(&tree, child(&tree, users, "me"), "AppData"), "Local");
    let options = Options { min_side: 0.0, ..Options::default() };

    let tiles = layout(&tree, 0, 800.0, 600.0, &options);

    // Users, other.bin, and the two files of Local directly inside Users.
    assert_eq!(tiles.len(), 4);
    let tile = tiles.iter().find(|t| t.id == users).unwrap();
    assert_eq!(tile.enter, local);
    assert_eq!(tile.depth, 0);
    let inside: Vec<_> = tiles.iter().filter(|t| t.parent == users).collect();
    assert_eq!(inside.len(), 2);
    assert!(inside.iter().all(|t| t.depth == 1 && t.enter == t.id));
    assert_eq!(inside.iter().map(|t| t.size).sum::<u64>(), 8_000);
    let file = tiles.iter().find(|t| t.id == child(&tree, 0, "other.bin")).unwrap();
    assert_eq!(file.enter, file.id);

    let nested = layout(&tree, 0, 800.0, 600.0, &Options { collapse_chains: false, ..options });
    assert_eq!(nested.len(), 7); // Users, me, AppData, Local, two files, other.bin
    assert!(nested.iter().all(|t| t.enter == t.id));
    assert_eq!(nested.iter().map(|t| t.depth).max(), Some(4));
}

#[test]
fn a_directory_with_a_file_beside_its_only_folder_is_not_collapsed() {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("a/b/x.bin"), 100);
    write(&dir.path().join("a/readme.txt"), 10);
    let tree = scan(dir.path(), 2, &Progress::default()).unwrap();
    let a = child(&tree, 0, "a");
    let tiles = layout(&tree, 0, 800.0, 600.0, &Options { min_side: 0.0, ..Options::default() });
    assert_eq!(tiles.iter().find(|t| t.id == a).unwrap().enter, a);
}

#[test]
fn roomy_tiles_are_laid_out_beyond_the_depth_limit() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    // One branch takes nearly the whole area and goes deep; another is tiny.
    for i in 0..6 {
        write(&root.join(format!("big/x{i}/y/z/w/f{i}.bin")), 50_000 + i * 10);
        write(&root.join(format!("big/x{i}/y/sibling{i}.bin")), 20_000);
    }
    for i in 0..4 {
        write(&root.join(format!("small/a{i}/b/c/d/f{i}.bin")), 40);
        write(&root.join(format!("small/a{i}/b/sibling{i}.bin")), 40);
    }
    let tree = scan(root, 2, &Progress::default()).unwrap();
    let limited = Options { min_side: 0.0, max_depth: 2, ..Options::default() };
    let roomy = Options { deep_side: 60.0, ..limited };

    let shallow = layout(&tree, 0, 1200.0, 800.0, &limited);
    let deep = layout(&tree, 0, 1200.0, 800.0, &roomy);

    assert_eq!(shallow.iter().map(|t| t.depth).max(), Some(1));
    assert!(deep.iter().map(|t| t.depth).max().unwrap() >= 2);
    // Everything deeper than the limit sits inside the large branch.
    let big = child(&tree, 0, "big");
    let big_tile = *deep.iter().find(|t| t.id == big).unwrap();
    for tile in deep.iter().filter(|t| t.depth >= 2) {
        assert!(tile.x >= big_tile.x - 0.01 && tile.x + tile.w <= big_tile.x + big_tile.w + 0.01, "{tile:?}");
        assert!(tile.w.min(tile.h) > 0.0);
    }
    assert!(deep.len() > shallow.len());
}
