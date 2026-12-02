use std::fs;
use std::path::{Path, PathBuf};

use playvas_clear_core::protect::{Guard, Reason};
use playvas_clear_core::protected::{self, Refusal};

mod protect_env {
    include!("support/protect_env.rs");
}

fn root() -> PathBuf {
    if cfg!(windows) { PathBuf::from(r"C:\") } else { PathBuf::from("/") }
}

fn at(parts: &[&str]) -> PathBuf {
    parts.iter().fold(root(), |path, part| path.join(part))
}

#[test]
fn a_missing_list_is_empty_and_a_written_one_reads_back() {
    let dir = tempfile::tempdir().unwrap();
    assert!(protected::read(dir.path()).unwrap().is_empty());
    let folders = vec![at(&["Data", "가족사진"]), at(&["Work", "2026"])];
    protected::write(dir.path(), &folders).unwrap();
    assert_eq!(protected::read(dir.path()).unwrap(), folders);
    // Nothing is left beside the list.
    let names: Vec<_> = fs::read_dir(dir.path()).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    assert_eq!(names, [protected::FILE]);
}

#[test]
fn a_list_that_cannot_be_understood_is_an_error_not_an_empty_list() {
    let dir = tempfile::tempdir().unwrap();
    for text in ["", "{", "[]", r#"{"folders": "C:\\x"}"#, r#"{"folders": ["relative\\x"]}"#, r#"{"folders": [""]}"#] {
        fs::write(dir.path().join(protected::FILE), text).unwrap();
        assert!(protected::read(dir.path()).is_err(), "{text:?}");
    }
    // A list that is a folder cannot be read either.
    fs::remove_file(dir.path().join(protected::FILE)).unwrap();
    fs::create_dir(dir.path().join(protected::FILE)).unwrap();
    assert!(protected::read(dir.path()).is_err());
}

#[test]
fn adding_takes_absolute_folders_once() {
    let mut folders = Vec::new();
    assert_eq!(protected::add(&mut folders, Path::new("relative")), Err(Refusal::Invalid));
    assert_eq!(protected::add(&mut folders, Path::new("")), Err(Refusal::Invalid));
    assert_eq!(protected::add(&mut folders, &at(&["Data"])), Ok(()));
    assert_eq!(protected::add(&mut folders, &at(&["Data"])), Err(Refusal::Listed));
    let mut trailing = at(&["Data"]).into_os_string();
    trailing.push(std::path::MAIN_SEPARATOR_STR);
    assert_eq!(protected::add(&mut folders, Path::new(&trailing)), Err(Refusal::Listed));
    if cfg!(windows) {
        assert_eq!(protected::add(&mut folders, Path::new(r"c:\DATA")), Err(Refusal::Listed));
        assert_eq!(protected::add(&mut folders, Path::new(r"D:\")), Ok(()));
        assert_eq!(protected::add(&mut folders, Path::new(r"d:")), Err(Refusal::Invalid));
    }
    assert!(protected::remove(&mut folders, &at(&["Data"])));
    assert!(!protected::remove(&mut folders, &at(&["Data"])));
}

#[test]
fn everything_below_a_protected_folder_is_refused_however_it_is_judged() {
    let keep = at(&["Data", "Keep"]);
    let guard = Guard::new(&protect_env::environment(&root()), std::slice::from_ref(&keep)).unwrap();
    for path in [keep.clone(), keep.join("a.mp4"), keep.join("sub").join("b.docx")] {
        assert_eq!(guard.check(&path), Err(Reason::UserProtected), "{path:?}");
        assert_eq!(guard.check_picked(&path), Err(Reason::UserProtected), "{path:?}");
    }
    assert_eq!(guard.check(&at(&["Data", "Keeper.mp4"])), Ok(()));
    assert_eq!(guard.check(&at(&["Data", "other.mp4"])), Ok(()));
    // Moving the folder above would move what it holds.
    assert_eq!(guard.protected_below(&at(&["Data"])), Some(Reason::UserProtected));
}

#[test]
fn a_protected_drive_protects_all_of_it() {
    if !cfg!(windows) {
        return;
    }
    let guard = Guard::new(&protect_env::environment(&root()), &[PathBuf::from(r"D:\")]).unwrap();
    assert_eq!(guard.check_picked(Path::new(r"D:\movie.mkv")), Err(Reason::UserProtected));
    assert_eq!(guard.check_picked(Path::new(r"D:\a\b\c.txt")), Err(Reason::UserProtected));
    assert_eq!(guard.check_picked(Path::new(r"E:\movie.mkv")), Ok(()));
}

#[test]
fn a_program_touching_a_protected_folder_is_recognised_either_way() {
    let guard = Guard::new(&protect_env::environment(&root()), &[at(&["Games", "Saves"])]).unwrap();
    assert!(guard.touches_user_protected(&at(&["Games"])), "installed above it");
    assert!(guard.touches_user_protected(&at(&["Games", "Saves", "Tool"])), "installed inside it");
    assert!(guard.touches_user_protected(&at(&["Games", "Saves"])));
    assert!(!guard.touches_user_protected(&at(&["Games", "Other"])));
    assert!(!guard.touches_user_protected(&at(&["Program Files", "App"])));
    // A location that cannot be judged is taken to touch one.
    assert!(guard.touches_user_protected(std::path::Path::new("Games")));
    let none = Guard::new(&protect_env::environment(&root()), &[]).unwrap();
    assert!(!none.touches_user_protected(&at(&["Games"])));
    assert!(!none.touches_user_protected(std::path::Path::new("Games")), "nothing to touch");
}
