//! Emptying the Recycle Bin. These tests use the real Recycle Bin of the
//! machine they run on, and only ever touch items created inside their own
//! temporary directory.

use std::fs;
use std::path::Path;

use playvas_clear_core::bin::{self, Binned};
use playvas_clear_core::protect::Guard;
use playvas_clear_core::recycle;

mod protect_env {
    include!("support/protect_env.rs");
}

fn key(path: &Path) -> String {
    path.to_string_lossy().trim_start_matches(r"\\?\").to_lowercase()
}

/// The items of the Recycle Bin that came from below `dir`.
fn below(dir: &Path) -> Vec<Binned> {
    let dir = key(&dir.canonicalize().unwrap());
    bin::list().unwrap().into_iter().filter(|one| key(&one.original).starts_with(&dir)).collect()
}

fn purge_below(dir: &Path) {
    let items: Vec<_> = below(dir).into_iter().map(|one| one.item).collect();
    if !items.is_empty() {
        trash::os_limited::purge_all(items).unwrap();
    }
}

#[test]
fn items_are_listed_with_size_and_documents() {
    let work = tempfile::tempdir().unwrap();
    let movie = work.path().join("movie.mp4");
    fs::write(&movie, b"0123456789").unwrap();
    let folder = work.path().join("papers");
    fs::create_dir_all(folder.join("inner")).unwrap();
    fs::write(folder.join("inner").join("contract.docx"), b"12345").unwrap();
    fs::write(folder.join("photo.jpg"), b"123").unwrap();
    recycle::send(&[movie, folder]);

    let found = below(work.path());
    assert_eq!(found.len(), 2, "{found:?}");
    let movie = found.iter().find(|one| one.item.name == "movie.mp4").unwrap();
    assert_eq!((movie.bytes, movie.dir, movie.document), (10, false, false));
    let papers = found.iter().find(|one| one.item.name == "papers").unwrap();
    assert_eq!((papers.bytes, papers.dir, papers.document), (8, true, true), "a folder holding a document");
    purge_below(work.path());
}

#[test]
fn only_the_items_asked_for_are_removed() {
    let work = tempfile::tempdir().unwrap();
    let (one, two) = (work.path().join("one.tmp"), work.path().join("two.tmp"));
    fs::write(&one, b"1").unwrap();
    fs::write(&two, b"2").unwrap();
    recycle::send(&[one, two]);
    let found = below(work.path());
    let first = found.iter().find(|item| item.item.name == "one.tmp").unwrap().item.clone();
    assert_eq!(bin::purge(std::slice::from_ref(&first)).unwrap(), [true]);
    let left: Vec<String> = below(work.path()).into_iter().map(|one| one.item.name.to_string_lossy().into_owned()).collect();
    assert_eq!(left, ["two.tmp"]);
    // Gone already: nothing else is taken in its place.
    assert_eq!(bin::purge(&[first]).unwrap(), [false]);
    assert_eq!(below(work.path()).len(), 1);
    purge_below(work.path());
}

#[test]
fn items_the_history_could_take_back_are_told_apart() {
    let work = tempfile::tempdir().unwrap();
    let file = work.path().join("report.txt");
    fs::write(&file, b"first").unwrap();
    let kept = recycle::send_one(&file).unwrap();
    fs::write(&file, b"the second one").unwrap();
    recycle::send_one(&file).unwrap();
    let found = below(work.path());
    let marked = bin::restorable(&found, &[kept]);
    let which: Vec<u64> = found.iter().zip(marked).filter(|(_, marked)| *marked).map(|(one, _)| one.bytes).collect();
    assert_eq!(which, [5], "the one the history kept, not the later one");
    purge_below(work.path());
}

#[test]
fn items_from_a_protected_folder_are_recognised() {
    let work = tempfile::tempdir().unwrap();
    let keep = work.path().join("keep");
    fs::create_dir_all(&keep).unwrap();
    let (inside, outside) = (keep.join("a.jpg"), work.path().join("b.jpg"));
    fs::write(&inside, b"a").unwrap();
    fs::write(&outside, b"b").unwrap();
    recycle::send(&[inside, outside]);
    let guard = Guard::new(&protect_env::environment(&work.path().join("sys")), &[keep.canonicalize().unwrap()]).unwrap();
    let found = below(work.path());
    let protected: Vec<String> = found.iter().filter(|one| bin::from_protected(one, &guard)).map(|one| one.item.name.to_string_lossy().into_owned()).collect();
    assert_eq!(protected, ["a.jpg"]);
    purge_below(work.path());
}

#[test]
fn the_drive_of_an_item() {
    assert_eq!(bin::drive_of(Path::new(r"c:\Users\me\a.txt")), if cfg!(windows) { "C:" } else { "" });
    assert_eq!(bin::drive_of(Path::new("/home/me/a.txt")), "");
}

#[cfg(unix)]
#[test]
fn a_folder_not_looked_through_counts_as_holding_a_document() {
    use std::os::unix::fs::PermissionsExt;
    let work = tempfile::tempdir().unwrap();
    let folder = work.path().join("photos");
    fs::create_dir_all(folder.join("locked")).unwrap();
    fs::write(folder.join("a.jpg"), b"1").unwrap();
    fs::write(folder.join("locked").join("b.jpg"), b"2").unwrap();
    recycle::send(std::slice::from_ref(&folder));
    let inside = below(work.path());
    let content = inside[0].item.id.clone();
    // The content lies beside the information file of the item.
    let info = std::path::PathBuf::from(&content);
    let locked = info.parent().unwrap().parent().unwrap().join("files").join(info.file_stem().unwrap()).join("locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let found = below(work.path());
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(found[0].document, "a folder that could not be read through");
    purge_below(work.path());
}
