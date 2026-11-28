use std::path::{Path, PathBuf};

use playvas_clear_core::env::Env;
use playvas_clear_core::protect::{Guard, Reason};

/// A made-up Windows layout below `base`.
pub fn environment(base: &Path) -> Env {
    let profile = base.join("Users").join("me");
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    Env::from_pairs([
        ("SystemRoot", text(base.join("Windows"))),
        ("ProgramFiles", text(base.join("Program Files"))),
        ("ProgramFiles(x86)", text(base.join("Program Files (x86)"))),
        ("ProgramData", text(base.join("ProgramData"))),
        ("PUBLIC", text(base.join("Users").join("Public"))),
        ("USERPROFILE", text(profile.clone())),
        ("LOCALAPPDATA", text(profile.join("AppData").join("Local"))),
        ("APPDATA", text(profile.join("AppData").join("Roaming"))),
        ("OneDrive", text(profile.join("OneDrive"))),
    ])
}

fn base() -> PathBuf {
    if cfg!(windows) { PathBuf::from(r"C:\") } else { PathBuf::from("/") }
}

fn guard() -> Guard {
    Guard::new(&environment(&base()), &[base().join("Work").join("Keep")]).unwrap()
}

fn at(parts: &[&str]) -> PathBuf {
    parts.iter().fold(base(), |path, part| path.join(part))
}

#[test]
fn the_system_and_installed_programs_are_protected() {
    let guard = guard();
    assert_eq!(guard.check(&at(&["Windows"])), Err(Reason::System));
    assert_eq!(guard.check(&at(&["Windows", "System32", "kernel32.dll"])), Err(Reason::System));
    assert_eq!(guard.check(&at(&["Windows", "Temp", "x.tmp"])), Err(Reason::System));
    assert_eq!(guard.check(&at(&["Program Files", "App", "app.exe"])), Err(Reason::Programs));
    assert_eq!(guard.check(&at(&["Program Files (x86)", "Steam"])), Err(Reason::Programs));
    assert_eq!(guard.check(&at(&["ProgramData", "App", "data.bin"])), Err(Reason::Programs));
    assert_eq!(guard.check(&at(&["System Volume Information", "x"])), Err(Reason::System));
    assert_eq!(guard.check(&at(&["$Recycle.Bin", "S-1", "x"])), Err(Reason::System));
    assert_eq!(guard.check(&at(&["Windows.old", "Users"])), Err(Reason::System));
    assert_eq!(guard.check(&at(&["pagefile.sys"])), Err(Reason::System));
    assert_eq!(guard.check(&at(&["Users", "me", "NTUSER.DAT"])), Err(Reason::System));
    assert_eq!(guard.check(&base()), Err(Reason::DriveRoot));
}

#[test]
fn personal_folders_are_protected_but_their_contents_can_be_chosen() {
    let guard = guard();
    for folder in [&["Users"][..], &["Users", "me"], &["Users", "me", "Documents"], &["Users", "me", "Desktop"], &["Users", "me", "Downloads"], &["Users", "me", "AppData"], &["Users", "me", "AppData", "Local"], &["Users", "Public"]] {
        assert_eq!(guard.check(&at(folder)), Err(Reason::UserFolder), "{folder:?}");
    }
    assert_eq!(guard.check(&at(&["Users", "me", "Documents", "report.docx"])), Ok(()));
    assert_eq!(guard.check(&at(&["Users", "me", "Downloads", "setup.exe"])), Ok(()));
    assert_eq!(guard.check(&at(&["Data", "movie.mkv"])), Ok(()));
}

#[test]
fn cloud_folders_credentials_and_data_stores_are_protected() {
    let guard = guard();
    assert_eq!(guard.check(&at(&["Users", "me", "OneDrive", "a.docx"])), Err(Reason::CloudSync));
    assert_eq!(guard.check(&at(&["Users", "me", "Dropbox", "a.docx"])), Err(Reason::CloudSync));
    assert_eq!(guard.check(&at(&["Users", "me", ".ssh", "id_ed25519"])), Err(Reason::Credentials));
    assert_eq!(guard.check(&at(&["Users", "me", "AppData", "LocalLow", "NPKI", "x", "signCert.der"])), Err(Reason::Credentials));
    assert_eq!(guard.check(&at(&["Backup", "npki", "x.der"])), Err(Reason::Credentials));
    assert_eq!(guard.check(&at(&["Users", "me", "AppData", "Roaming", "Microsoft", "Protect", "k"])), Err(Reason::Credentials));
    let browser = ["Users", "me", "AppData", "Local", "Google", "Chrome", "User Data", "Default"];
    for name in ["Login Data", "Cookies", "Bookmarks", "History", "Web Data", "Preferences"] {
        let mut path = browser.to_vec();
        path.push(name);
        assert_eq!(guard.check(&at(&path)), Err(Reason::Credentials), "{name}");
    }
    assert_eq!(guard.check(&at(&["Data", "site.pfx"])), Err(Reason::Credentials));
    assert_eq!(guard.check(&at(&["Data", "vault.KDBX"])), Err(Reason::Credentials));
    assert_eq!(guard.check(&at(&["Data", "ubuntu.vhdx"])), Err(Reason::DataStore));
    assert_eq!(guard.check(&at(&["Data", "mail.pst"])), Err(Reason::DataStore));
    assert_eq!(guard.check(&at(&["Users", "me", "AppData", "Local", "Packages", "App", "x.dat"])), Err(Reason::DataStore));
    assert_eq!(guard.check(&at(&["Work", "Keep", "notes.txt"])), Err(Reason::UserProtected));
    assert_eq!(guard.check(&at(&["Work", "Other", "notes.txt"])), Ok(()));
    // Names that merely resemble a protected one are not caught.
    assert_eq!(guard.check(&at(&["Data", "history.txt"])), Ok(()));
    assert_eq!(guard.check(&at(&["Data", ".key"])), Ok(()));
}

#[test]
fn browser_profiles_are_protected_except_for_their_caches() {
    let guard = guard();
    let profile = ["Users", "me", "AppData", "Local", "Google", "Chrome", "User Data", "Default"];
    let inside = |names: &[&str]| at(&[&profile[..], names].concat());
    // Nothing in a profile may be removed at a user's request ...
    assert_eq!(guard.check(&inside(&["Extensions", "abc", "manifest.json"])), Err(Reason::Credentials));
    assert_eq!(guard.check(&inside(&["Cache", "Cache_Data", "f_0001"])), Err(Reason::Credentials));
    // ... but a cleanup rule may clean the cache directories it names.
    let cache = inside(&["Cache"]);
    assert_eq!(guard.check_cleanup_root(&cache), Ok(()));
    assert_eq!(guard.check_in_root(&cache.join("Cache_Data").join("f_0001"), &cache), Ok(()));
    // Sign-in data stays protected even inside such a directory.
    for name in ["Cookies", "Cookies-journal", "Login Data-journal", "History-wal", "Web Data-shm", "Secure Preferences"] {
        assert_eq!(guard.check_in_root(&cache.join(name), &cache), Err(Reason::Credentials), "{name}");
    }
    let firefox = ["Users", "me", "AppData", "Roaming", "Mozilla", "Firefox", "Profiles", "x.default"];
    assert_eq!(guard.check(&at(&[&firefox[..], &["cookies.sqlite"]].concat())), Err(Reason::Credentials));
    for name in ["cookies.sqlite", "logins-backup.json", "key3.db", "places.sqlite-wal"] {
        assert_eq!(guard.check(&at(&["Backup", name])), Err(Reason::Credentials), "{name}");
    }
    for name in ["desktop.ini", "Thumbs.db", "UsrClass.dat", "UsrClass.dat.LOG1"] {
        assert_eq!(guard.check(&at(&["Users", "me", "Downloads", name])), Err(Reason::System), "{name}");
    }
}

#[test]
fn names_that_windows_reads_as_something_else_are_refused() {
    let guard = guard();
    for parts in [&["Data", "report.docx."][..], &["Data", "report.docx "], &["Data.", "report.docx"], &["Data ", "x"], &["Data", "notes.txt:stream"], &["Data", "Cookies::$DATA"]] {
        assert_eq!(guard.check(&at(parts)), Err(Reason::InvalidPath), "{parts:?}");
    }
    // An ordinary name that merely contains a dot or a space is fine.
    assert_eq!(guard.check(&at(&["My Data", "report v1.2 final.docx"])), Ok(()));
}

#[test]
fn paths_that_cannot_be_judged_are_refused() {
    let guard = guard();
    assert_eq!(guard.check(Path::new("relative/file.txt")), Err(Reason::InvalidPath));
    assert_eq!(guard.check(Path::new("")), Err(Reason::InvalidPath));
    assert_eq!(guard.check(&at(&["Data", "..", "Windows", "x"])), Err(Reason::InvalidPath));
    assert_eq!(guard.check(&at(&["Data", ".", "x"])).is_ok(), true); // `.` segments are dropped by the path parser
}

#[test]
fn cleanup_rules_are_confined_to_application_data() {
    let guard = guard();
    let local = ["Users", "me", "AppData", "Local"];
    let temp = at(&[&local[..], &["Temp"]].concat());
    assert_eq!(guard.check_cleanup_root(&temp), Ok(()));
    assert_eq!(guard.check_cleanup_root(&at(&["Users", "me", "AppData", "Roaming", "Code", "Cache"])), Ok(()));
    assert_eq!(guard.check_cleanup_root(&at(&local)), Err(Reason::UserFolder));
    assert_eq!(guard.check_cleanup_root(&at(&["Users", "me", "Documents", "Cache"])), Err(Reason::OutsideCleanupArea));
    assert_eq!(guard.check_cleanup_root(&at(&["Users", "me", "Downloads"])), Err(Reason::UserFolder));
    assert_eq!(guard.check_cleanup_root(&at(&["Windows", "Temp"])), Err(Reason::System));
    assert_eq!(guard.check_cleanup_root(&at(&["Data", "Cache"])), Err(Reason::OutsideCleanupArea));
    assert_eq!(guard.check_cleanup_root(&at(&[&local[..], &["Packages", "App"]].concat())), Err(Reason::DataStore));

    assert_eq!(guard.check_in_root(&temp.join("a").join("b.tmp"), &temp), Ok(()));
    assert_eq!(guard.check_in_root(&temp, &temp), Err(Reason::OutsideCleanupArea));
    assert_eq!(guard.check_in_root(&at(&[&local[..], &["Temp2", "b.tmp"]].concat()), &temp), Err(Reason::OutsideCleanupArea));
    assert_eq!(guard.check_in_root(&at(&["Users", "me", "Documents", "b.tmp"]), &temp), Err(Reason::OutsideCleanupArea));
    assert_eq!(guard.check_in_root(&temp.join("Cookies"), &temp), Err(Reason::Credentials));
}

#[test]
fn an_incomplete_environment_yields_no_guard() {
    let complete = environment(&base());
    assert!(Guard::new(&complete, &[]).is_ok());
    for missing in ["SystemRoot", "USERPROFILE", "LOCALAPPDATA", "APPDATA"] {
        let pairs: Vec<(String, String)> = ["SystemRoot", "ProgramFiles", "USERPROFILE", "LOCALAPPDATA", "APPDATA"]
            .iter()
            .filter(|name| **name != missing)
            .map(|name| (name.to_string(), complete.get(name).unwrap().to_string()))
            .collect();
        assert!(Guard::new(&Env::from_pairs(pairs), &[]).is_err(), "{missing}");
    }
    let relative = Env::from_pairs([("SystemRoot", "Windows"), ("USERPROFILE", "Users/me"), ("LOCALAPPDATA", "a"), ("APPDATA", "b")]);
    assert!(Guard::new(&relative, &[]).is_err());
    assert!(Guard::new(&complete, &[PathBuf::from("relative")]).is_err());
}

#[cfg(windows)]
#[test]
fn windows_paths_are_compared_without_case_and_prefix() {
    let guard = guard();
    assert_eq!(guard.check(Path::new(r"c:\WINDOWS\system32\x.dll")), Err(Reason::System));
    assert_eq!(guard.check(Path::new(r"\\?\C:\Windows\x.dll")), Err(Reason::System));
    assert_eq!(guard.check(Path::new(r"C:/Users/ME/documents")), Err(Reason::UserFolder));
    assert_eq!(guard.check(Path::new(r"\\server\share\file.txt")), Err(Reason::Network));
    assert_eq!(guard.check(Path::new(r"\\?\UNC\server\share\file.txt")), Err(Reason::Network));
    assert_eq!(guard.check(Path::new(r"D:\")), Err(Reason::DriveRoot));
    assert_eq!(guard.check(Path::new(r"D:\System Volume Information\x")), Err(Reason::System));
    assert_eq!(guard.check(Path::new(r"D:\Media\movie.mkv")), Ok(()));
    // System and program directories of another Windows installation.
    assert_eq!(guard.check(Path::new(r"D:\Windows\System32\x.dll")), Err(Reason::System));
    assert_eq!(guard.check(Path::new(r"D:\Program Files\App\app.exe")), Err(Reason::Programs));
    assert_eq!(guard.check(Path::new(r"E:\Program Files (x86)\App")), Err(Reason::Programs));
    assert_eq!(guard.check(Path::new(r"E:\ProgramData\x")), Err(Reason::Programs));
    assert_eq!(guard.check(Path::new(r"C:\Windows.\System32\x.dll")), Err(Reason::InvalidPath));
    assert_eq!(guard.check(Path::new(r"C:\Windows::$INDEX_ALLOCATION")), Err(Reason::InvalidPath));
    assert_eq!(guard.check(Path::new(r"C:Windows")), Err(Reason::InvalidPath));
    assert_eq!(guard.check(Path::new(r"D:Media\movie.mkv")), Err(Reason::InvalidPath));
    assert_eq!(guard.check(Path::new(r"\Windows\x.dll")), Err(Reason::InvalidPath));
}
