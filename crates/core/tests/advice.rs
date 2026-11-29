use std::fs;
use std::path::{Path, PathBuf};

use playvas_clear_core::advice::{Known, Verdict, judge, known, locate};
use playvas_clear_core::cleanup;
use playvas_clear_core::env::Env;
use playvas_clear_core::protect::{Guard, Reason};
use playvas_clear_core::scan::{Progress, scan};

/// The built-in rules and one of the reviewable kind.
fn rules() -> Vec<cleanup::Rule> {
    let mut rules = cleanup::builtin_rules();
    rules.extend(cleanup::parse_rules(include_str!("../rules_sample.toml")).unwrap());
    rules
}

fn write(path: &Path, len: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![1u8; len]).unwrap();
}

struct World {
    _dir: tempfile::TempDir,
    base: PathBuf,
    env: Env,
    guard: Guard,
}

fn world() -> World {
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
    World { _dir: dir, base, env, guard }
}

#[test]
fn entries_are_judged_by_what_they_are() {
    let world = world();
    let profile = world.base.join("Users").join("me");
    let local = profile.join("AppData").join("Local");
    let cache = local.join("Google").join("Chrome").join("User Data").join("Default").join("Cache");
    write(&cache.join("Cache_Data").join("f_1"), 10);
    write(&local.join("Temp").join("old.tmp"), 10);
    write(&profile.join("Downloads").join("setup.exe"), 10);
    let rules = rules();
    let roots: Vec<(PathBuf, usize, bool)> = cleanup::roots(&rules, &world.env, &world.guard)
        .into_iter()
        .map(|(root, rule)| (root, rule, rules[rule].min_age_days == 0))
        .collect();
    let rule = |id: &str| rules.iter().position(|rule| rule.id == id).unwrap();
    let verdict = |path: PathBuf| judge(&path, &world.guard, Some(&profile), &roots);

    assert_eq!(verdict(cache.clone()), Verdict::Cleanable(rule("chrome.cache")));
    assert_eq!(verdict(cache.join("Cache_Data").join("f_1")), Verdict::Cleanable(rule("chrome.cache")));
    // Age-limited rules cover their directory only in part.
    assert_eq!(verdict(local.join("Temp")), Verdict::PartlyCleanable(rule("temp")));
    assert_eq!(verdict(profile.join("Downloads").join("setup.exe")), Verdict::PartlyCleanable(rule("downloads.old")));
    // The rest of a browser profile is protected.
    assert_eq!(verdict(cache.parent().unwrap().join("Extensions")), Verdict::Protected(Reason::Credentials));
    assert_eq!(verdict(world.base.join("Windows").join("System32")), Verdict::Protected(Reason::System));
    assert_eq!(verdict(world.base.join("Program Files").join("App")), Verdict::Protected(Reason::Programs));
    assert_eq!(verdict(profile.join("Documents")), Verdict::Protected(Reason::UserFolder));
    assert_eq!(verdict(profile.join("Documents").join("thesis.docx")), Verdict::Personal);
    assert_eq!(verdict(profile.join("Videos").join("rec")), Verdict::Personal);
    assert_eq!(verdict(world.base.join("Games").join("data.pak")), Verdict::Unknown);
    assert_eq!(verdict(world.base.join("Data").join("disk.vhdx")), Verdict::Protected(Reason::DataStore));
}

#[test]
fn well_known_entries_are_recognised() {
    let at = |text: &str| known(Path::new(text));
    if cfg!(windows) {
        assert_eq!(at(r"C:\pagefile.sys"), Some(Known::PageFile));
        assert_eq!(at(r"C:\HIBERFIL.SYS"), Some(Known::HibernationFile));
        assert_eq!(at(r"\\?\C:\Windows\WinSxS"), Some(Known::ComponentStore));
        assert_eq!(at(r"C:\Windows\Installer"), Some(Known::WindowsInstallerCache));
        assert_eq!(at(r"C:\Windows.old"), Some(Known::PreviousWindows));
        assert_eq!(at(r"D:\System Volume Information"), Some(Known::RestorePoints));
        assert_eq!(at(r"C:\Users\me\AppData\Local\wsl\{id}\ext4.vhdx"), Some(Known::LinuxDisk));
        assert_eq!(at(r"C:\Program Files (x86)\Steam\steamapps"), Some(Known::SteamGames));
        assert_eq!(at(r"C:\Windows\System32\DriverStore"), Some(Known::DriverStore));
        assert_eq!(at(r"C:\Users\me\Installer"), None);
    } else {
        assert_eq!(at("/c/pagefile.sys"), Some(Known::PageFile));
        assert_eq!(at("/c/Windows/WinSxS"), Some(Known::ComponentStore));
        assert_eq!(at("/c/Users/me/Installer"), None);
    }
    assert_eq!(at("notes.txt"), None);
}

#[test]
fn a_path_is_located_in_a_scanned_tree() {
    let world = world();
    write(&world.base.join("Users").join("me").join("AppData").join("Local").join("Temp").join("a.tmp"), 7);
    let tree = scan(&world.base, 2, &Progress::default()).unwrap();

    let temp = locate(&tree, &world.base.join("Users").join("me").join("AppData").join("Local").join("Temp")).unwrap();
    assert_eq!(tree.node(temp).size, 7);
    assert!(tree.node(temp).is_dir());
    assert_eq!(locate(&tree, &world.base), Some(0));
    assert_eq!(locate(&tree, &world.base.join("Missing")), None);
    assert_eq!(locate(&tree, world.base.parent().unwrap()), None);
}
