//! Every removal in these tests happens inside a temporary directory that
//! the test created itself.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use playvas_clear_core::cleanup::{self, FileRef, Level, Location, Method, RemoveProgress, Rule};
use playvas_clear_core::env::Env;
use playvas_clear_core::protect::Guard;

/// The built-in rules and one of the reviewable kind.
fn rules() -> Vec<cleanup::Rule> {
    let mut rules = cleanup::builtin_rules();
    rules.extend(cleanup::parse_rules(include_str!("../rules_sample.toml")).unwrap());
    rules
}

/// The tests cannot create files in the past, so they move "now" into the
/// future instead: every file a test writes was created `FUTURE_DAYS` days
/// before the pretended present.
const FUTURE_DAYS: u64 = 400;

struct Sandbox {
    _dir: tempfile::TempDir,
    base: PathBuf,
    env: Env,
    guard: Guard,
    /// The pretended present.
    now: SystemTime,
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
        let now = SystemTime::now() + Duration::from_secs(FUTURE_DAYS * 86_400);
        Sandbox { _dir: dir, base, env, guard, now }
    }

    fn local(&self) -> PathBuf {
        self.base.join("Users").join("me").join("AppData").join("Local")
    }

    /// Writes a file that, seen from the pretended present, was last
    /// modified `age_days` days ago (and created `FUTURE_DAYS` days ago).
    fn write(&self, path: &Path, contents: &[u8], age_days: u64) -> PathBuf {
        assert!(age_days < FUTURE_DAYS);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
        let modified = self.now - Duration::from_secs(age_days * 86_400 + 60);
        fs::File::options().write(true).open(path).unwrap().set_modified(modified).unwrap();
        path.to_path_buf()
    }

    fn find(&self) -> (Vec<Rule>, Vec<cleanup::Finding>) {
        let rules = rules();
        let findings = cleanup::find(&rules, &self.env, &self.guard, self.now);
        (rules, findings)
    }
}

fn finding<'a>(rules: &[Rule], findings: &'a [cleanup::Finding], id: &str) -> Option<&'a cleanup::Finding> {
    findings.iter().find(|finding| rules[finding.rule].id == id)
}

fn file_ref(path: &Path) -> FileRef {
    let meta = fs::symlink_metadata(path).unwrap();
    FileRef {
        path: path.to_path_buf(),
        size: meta.len(),
        modified: meta.modified().ok(),
    }
}

fn location(root: &Path, files: &[&Path]) -> Location {
    let files: Vec<FileRef> = files.iter().map(|path| file_ref(path)).collect();
    let bytes = files.iter().map(|file| file.size).sum();
    Location {
        root: root.to_path_buf(),
        files,
        bytes,
    }
}

#[test]
fn built_in_rules_are_well_formed_and_stay_inside_the_cleanup_area() {
    let sandbox = Sandbox::new();
    let rules = rules();
    let mut ids: Vec<&str> = rules.iter().map(|rule| rule.id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), rules.len(), "rule ids are unique");

    for rule in &rules {
        assert!(!rule.name.ko.is_empty() && !rule.name.en.is_empty(), "{}", rule.id);
        assert!(rule.running.iter().all(|name| *name == name.to_lowercase() && name.ends_with(".exe")), "{}", rule.id);
        for pattern in &rule.paths {
            let segments: Vec<&str> = pattern.split('/').collect();
            assert!(!pattern.contains('\\') && !segments.contains(&"..") && segments.len() >= 2, "{pattern}");
            assert!(segments[1..].iter().all(|segment| !segment.contains('%')), "{pattern}");
            match rule.level {
                Level::Safe => {
                    assert_eq!(rule.method, Method::Delete, "{}", rule.id);
                    assert!(matches!(segments[0], "%LOCALAPPDATA%" | "%APPDATA%"), "{pattern}");
                }
                Level::Review => assert_eq!(rule.method, Method::Recycle, "{}", rule.id),
            }
            // Materialise the pattern and make sure the rule finds its file
            // there and nowhere the guard objects to.
            let concrete = pattern.replace("/*/", "/Default/");
            let mut root = PathBuf::from(sandbox.env.expand(segments[0]).unwrap());
            for segment in concrete.split('/').skip(1) {
                root.push(segment);
            }
            sandbox.write(&root.join("sample.bin"), b"cache", 399);
            if rule.level == Level::Safe {
                assert_eq!(sandbox.guard.check_cleanup_root(&root), Ok(()), "{pattern}");
            }
        }
    }
    let (rules, findings) = sandbox.find();
    for (index, rule) in rules.iter().enumerate() {
        let found = findings.iter().find(|finding| finding.rule == index).unwrap_or_else(|| panic!("{} found nothing", rule.id));
        assert_eq!(found.locations.len(), rule.paths.len(), "{}", rule.id);
        assert_eq!(found.bytes(), 5 * rule.paths.len() as u64);
    }
}

#[test]
fn finding_respects_age_and_recursion_and_changes_nothing() {
    let sandbox = Sandbox::new();
    let temp = sandbox.local().join("Temp");
    let old = sandbox.write(&temp.join("old.tmp"), b"0123456789", 30);
    let deep = sandbox.write(&temp.join("job").join("deep.tmp"), b"01234", 8);
    let fresh = sandbox.write(&temp.join("fresh.tmp"), b"new", 1);
    let downloads = sandbox.base.join("Users").join("me").join("Downloads");
    let stale = sandbox.write(&downloads.join("setup.exe"), b"installer", 200);
    let recent = sandbox.write(&downloads.join("recent.zip"), b"zip", 10);
    let nested = sandbox.write(&downloads.join("album").join("photo.jpg"), b"photo", 300);

    let (rules, findings) = sandbox.find();

    let temp_found = finding(&rules, &findings, "temp").unwrap();
    let mut names: Vec<_> = temp_found.locations[0].files.iter().map(|file| file.path.clone()).collect();
    names.sort();
    assert_eq!(names, {
        let mut expected = vec![deep.clone(), old.clone()];
        expected.sort();
        expected
    });
    assert_eq!(temp_found.bytes(), 15);
    assert_eq!(temp_found.files(), 2);

    let downloads_found = finding(&rules, &findings, "downloads.old").unwrap();
    assert_eq!(rules[downloads_found.rule].level, Level::Review);
    assert_eq!(rules[downloads_found.rule].method, Method::Recycle);
    assert_eq!(downloads_found.locations[0].files.len(), 1);
    assert_eq!(downloads_found.locations[0].files[0].path, stale);

    for path in [&old, &deep, &fresh, &stale, &recent, &nested] {
        assert!(path.exists(), "{}", path.display());
    }
}

#[test]
fn protected_names_inside_a_cache_are_left_out() {
    let sandbox = Sandbox::new();
    let cache = sandbox.local().join("Google").join("Chrome").join("User Data").join("Default").join("Cache");
    sandbox.write(&cache.join("Cache_Data").join("f_0001"), b"cached", 0);
    sandbox.write(&cache.join("Cookies"), b"not a cache", 0);

    let (rules, findings) = sandbox.find();

    let found = finding(&rules, &findings, "chrome.cache").unwrap();
    assert_eq!(found.files(), 1);
    assert!(found.locations[0].files[0].path.ends_with("f_0001"));
}

#[test]
fn the_steam_web_cache_is_cleaned_and_its_sign_in_kept() {
    let sandbox = Sandbox::new();
    let web = sandbox.local().join("Steam").join("htmlcache");
    let cached = sandbox.write(&web.join("Default").join("Cache").join("Cache_Data").join("f_0001"), b"cached", 0);
    let code = sandbox.write(&web.join("Default").join("Code Cache").join("js").join("a"), b"code", 0);
    let cookies = sandbox.write(&web.join("Default").join("Network").join("Cookies"), b"sign-in", 0);
    let session = sandbox.write(&web.join("Default").join("Session Storage").join("000003.log"), b"session", 0);
    let (rules, findings) = sandbox.find();
    let found = finding(&rules, &findings, "steam.web.cache").unwrap();
    assert_eq!(found.files(), 2);
    let progress = RemoveProgress::default();
    for location in &found.locations {
        cleanup::remove(location, rules[found.rule].method, &sandbox.guard, &progress);
    }
    assert!(!cached.exists() && !code.exists());
    assert!(cookies.exists() && session.exists());
    // Outside the cache it is kept like the profile of any browser.
    assert!(sandbox.guard.check(&cookies).is_err());
    assert!(sandbox.guard.check(&session).is_err());
}

#[test]
fn removing_deletes_the_found_files_and_keeps_everything_else() {
    let sandbox = Sandbox::new();
    let temp = sandbox.local().join("Temp");
    let old = sandbox.write(&temp.join("old.tmp"), b"0123456789", 30);
    let deep = sandbox.write(&temp.join("job").join("inner").join("deep.tmp"), b"01234", 8);
    let fresh = sandbox.write(&temp.join("keep").join("fresh.tmp"), b"new", 1);
    fs::create_dir_all(temp.join("was-empty")).unwrap();
    let (rules, findings) = sandbox.find();
    let found = finding(&rules, &findings, "temp").unwrap();
    let progress = RemoveProgress::default();

    let outcome = cleanup::remove(&found.locations[0], rules[found.rule].method, &sandbox.guard, &progress);

    assert_eq!((outcome.removed_files, outcome.removed_bytes), (2, 15));
    assert_eq!((outcome.missing, outcome.changed, outcome.refused, outcome.failed), (0, 0, 0, 0));
    assert!(!old.exists() && !deep.exists());
    assert!(fresh.exists(), "a file that was not found must survive");
    assert!(temp.is_dir(), "the cleaned directory itself stays");
    assert!(!temp.join("job").exists(), "a directory emptied by the cleanup is removed");
    assert!(temp.join("was-empty").is_dir(), "a directory that was empty before is not touched");
    assert_eq!(progress.files.load(std::sync::atomic::Ordering::Relaxed), 2);
}

#[test]
fn a_file_that_changed_after_it_was_found_is_left_alone() {
    let sandbox = Sandbox::new();
    let temp = sandbox.local().join("Temp");
    let rewritten = sandbox.write(&temp.join("a.tmp"), b"original", 30);
    let touched = sandbox.write(&temp.join("b.tmp"), b"same size", 30);
    let gone = sandbox.write(&temp.join("c.tmp"), b"bye", 30);
    let (rules, findings) = sandbox.find();
    let found = finding(&rules, &findings, "temp").unwrap();

    fs::write(&rewritten, b"the user saved something new here").unwrap();
    fs::File::options().write(true).open(&touched).unwrap().set_modified(sandbox.now).unwrap();
    fs::remove_file(&gone).unwrap();
    let outcome = cleanup::remove(&found.locations[0], Method::Delete, &sandbox.guard, &RemoveProgress::default());

    assert_eq!((outcome.removed_files, outcome.changed, outcome.missing), (0, 2, 1));
    assert_eq!(fs::read(&rewritten).unwrap(), b"the user saved something new here");
    assert_eq!(fs::read(&touched).unwrap(), b"same size");
}

#[test]
fn files_outside_the_rule_directory_are_refused() {
    let sandbox = Sandbox::new();
    let temp = sandbox.local().join("Temp");
    let inside = sandbox.write(&temp.join("inside.tmp"), b"ok", 30);
    let document = sandbox.write(&sandbox.base.join("Users").join("me").join("Documents").join("thesis.docx"), b"years of work", 30);
    let sibling = sandbox.write(&sandbox.local().join("Temp2").join("x.tmp"), b"other", 30);
    let forged = location(&temp, &[&inside, &document, &sibling]);

    let outcome = cleanup::remove(&forged, Method::Delete, &sandbox.guard, &RemoveProgress::default());

    assert_eq!((outcome.removed_files, outcome.refused), (1, 2));
    assert!(document.exists() && sibling.exists());
    assert!(!inside.exists());
}

#[test]
fn a_rule_directory_outside_the_cleanup_area_is_refused_entirely() {
    let sandbox = Sandbox::new();
    let documents = sandbox.base.join("Users").join("me").join("Documents");
    let thesis = sandbox.write(&documents.join("drafts").join("thesis.docx"), b"years of work", 30);
    let windows = sandbox.write(&sandbox.base.join("Windows").join("System32").join("kernel.dll"), b"system", 30);
    for (root, file) in [(documents.join("drafts"), &thesis), (sandbox.base.join("Windows").join("System32"), &windows)] {
        let forged = location(&root, &[file]);
        let outcome = cleanup::remove(&forged, Method::Delete, &sandbox.guard, &RemoveProgress::default());
        assert_eq!((outcome.removed_files, outcome.refused), (0, 1), "{}", root.display());
        assert!(file.exists());
    }
}

#[cfg(unix)]
#[test]
fn a_link_inside_the_rule_directory_cannot_lead_out_of_it() {
    use std::os::unix::fs::symlink;
    let sandbox = Sandbox::new();
    let temp = sandbox.local().join("Temp");
    fs::create_dir_all(&temp).unwrap();
    let documents = sandbox.base.join("Users").join("me").join("Documents");
    let thesis = sandbox.write(&documents.join("thesis.docx"), b"years of work", 30);
    symlink(&documents, temp.join("shortcut")).unwrap();
    let through_link = temp.join("shortcut").join("thesis.docx");
    // The path looks as if it were inside Temp.
    assert_eq!(sandbox.guard.check_in_root(&through_link, &temp), Ok(()));

    // Finding does not follow the link ...
    let (rules, findings) = sandbox.find();
    assert!(finding(&rules, &findings, "temp").is_none());
    // ... and a forged request for the file behind it is refused.
    let forged = location(&temp, &[&through_link]);
    let outcome = cleanup::remove(&forged, Method::Delete, &sandbox.guard, &RemoveProgress::default());

    assert_eq!((outcome.removed_files, outcome.refused), (0, 1));
    assert_eq!(fs::read(&thesis).unwrap(), b"years of work");

    // A link itself is never removed in place of the file it replaced.
    let victim = sandbox.write(&temp.join("victim.tmp"), b"x", 30);
    let recorded = file_ref(&victim);
    fs::remove_file(&victim).unwrap();
    symlink(&thesis, &victim).unwrap();
    let swapped = Location { root: temp.clone(), files: vec![recorded], bytes: 1 };
    let outcome = cleanup::remove(&swapped, Method::Delete, &sandbox.guard, &RemoveProgress::default());
    assert_eq!((outcome.removed_files, outcome.changed), (0, 1));
    assert!(thesis.exists());
}

#[test]
fn reviewable_files_go_to_the_recycle_bin_and_can_be_restored() {
    let sandbox = Sandbox::new();
    let downloads = sandbox.base.join("Users").join("me").join("Downloads");
    let stale = sandbox.write(&downloads.join("setup.exe"), b"installer", 200);
    let (rules, findings) = sandbox.find();
    let found = finding(&rules, &findings, "downloads.old").unwrap();

    let outcome = cleanup::remove(&found.locations[0], rules[found.rule].method, &sandbox.guard, &RemoveProgress::default());

    assert_eq!((outcome.removed_files, outcome.failed, outcome.refused), (1, 0, 0), "{outcome:?}");
    assert!(!stale.exists());
    assert!(downloads.is_dir());
    let back = playvas_clear_core::recycle::restore(std::slice::from_ref(&stale)).unwrap();
    assert_eq!(back.restored.len(), 1, "{back:?}");
    assert_eq!(fs::read(&stale).unwrap(), b"installer");
}

#[test]
fn a_cancelled_removal_stops_and_reports_it() {
    let sandbox = Sandbox::new();
    let temp = sandbox.local().join("Temp");
    let files: Vec<PathBuf> = (0..20).map(|i| sandbox.write(&temp.join(format!("f{i}.tmp")), b"x", 30)).collect();
    let (rules, findings) = sandbox.find();
    let found = finding(&rules, &findings, "temp").unwrap();
    let progress = RemoveProgress::default();
    progress.cancel();

    let outcome = cleanup::remove(&found.locations[0], Method::Delete, &sandbox.guard, &progress);

    assert!(outcome.cancelled);
    assert_eq!(outcome.removed_files, 0);
    assert!(files.iter().all(|file| file.exists()));
}

#[test]
fn rule_files_that_could_destroy_user_data_are_rejected() {
    let rule = |extra: &str| {
        format!(
            "[[rule]]\nid = \"x\"\nname = {{ ko = \"a\", en = \"a\" }}\ncontents = {{ ko = \"a\", en = \"a\" }}\nafter = {{ ko = \"a\", en = \"a\" }}\nkeeps = {{ ko = \"a\", en = \"a\" }}\n{extra}"
        )
    };
    assert!(cleanup::parse_rules(&rule("level = \"safe\"\nmethod = \"delete\"\npaths = [\"%LOCALAPPDATA%/X\"]")).is_ok());
    assert!(cleanup::parse_rules(&rule("level = \"review\"\nmethod = \"delete\"\npaths = [\"%USERPROFILE%/Downloads\"]")).is_err());
    assert!(cleanup::parse_rules(&rule("level = \"safe\"\nmethod = \"delete\"\npaths = []")).is_err());
    assert!(cleanup::parse_rules(&rule("level = \"safe\"\nmethod = \"delete\"\npaths = [\"%LOCALAPPDATA%/X\"]\nshred = true")).is_err());
    assert!(cleanup::parse_rules(&rule("level = \"safe\"\nmethod = \"wipe\"\npaths = [\"%LOCALAPPDATA%/X\"]")).is_err());
}

#[test]
fn a_rule_pointing_outside_the_cleanup_area_finds_nothing() {
    let sandbox = Sandbox::new();
    let documents = sandbox.base.join("Users").join("me").join("Documents");
    sandbox.write(&documents.join("thesis.docx"), b"years of work", 399);
    sandbox.write(&sandbox.base.join("Windows").join("Temp").join("x.tmp"), b"system", 399);
    let text = "[[rule]]\nid = \"bad\"\nlevel = \"safe\"\nmethod = \"delete\"\npaths = [\"%USERPROFILE%/Documents\", \"%SystemRoot%/Temp\", \"%MISSING%/Temp\", \"%LOCALAPPDATA%/../../Documents\"]\nname = { ko = \"a\", en = \"a\" }\ncontents = { ko = \"a\", en = \"a\" }\nafter = { ko = \"a\", en = \"a\" }\nkeeps = { ko = \"a\", en = \"a\" }\n";
    let rules = cleanup::parse_rules(text).unwrap();

    let findings = cleanup::find(&rules, &sandbox.env, &sandbox.guard, sandbox.now);

    assert!(findings.is_empty(), "{findings:?}");
}

#[cfg(windows)]
#[test]
fn a_junction_inside_the_rule_directory_cannot_lead_out_of_it() {
    let sandbox = Sandbox::new();
    let temp = sandbox.local().join("Temp");
    fs::create_dir_all(&temp).unwrap();
    let documents = sandbox.base.join("Users").join("me").join("Documents");
    let thesis = sandbox.write(&documents.join("thesis.docx"), b"years of work", 30);
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(temp.join("shortcut"))
        .arg(&documents)
        .output()
        .unwrap();
    assert!(made.status.success(), "mklink failed: {made:?}");
    let through_junction = temp.join("shortcut").join("thesis.docx");
    assert!(through_junction.exists());

    let (rules, findings) = sandbox.find();
    assert!(finding(&rules, &findings, "temp").is_none(), "finding must not follow the junction");
    let forged = location(&temp, &[&through_junction]);
    let outcome = cleanup::remove(&forged, Method::Delete, &sandbox.guard, &RemoveProgress::default());

    assert_eq!((outcome.removed_files, outcome.refused), (0, 1), "{outcome:?}");
    assert_eq!(fs::read(&thesis).unwrap(), b"years of work");
    fs::remove_dir(temp.join("shortcut")).unwrap();
}

#[cfg(windows)]
#[test]
fn a_file_in_use_is_reported_and_left_in_place() {
    use std::os::windows::fs::OpenOptionsExt;
    let sandbox = Sandbox::new();
    let temp = sandbox.local().join("Temp");
    let busy = sandbox.write(&temp.join("busy.tmp"), b"locked", 30);
    let free = sandbox.write(&temp.join("free.tmp"), b"free", 30);
    let (rules, findings) = sandbox.find();
    let found = finding(&rules, &findings, "temp").unwrap();
    // Open without sharing for deletion, as a running program would.
    let handle = fs::File::options().read(true).share_mode(1).open(&busy).unwrap();

    let outcome = cleanup::remove(&found.locations[0], Method::Delete, &sandbox.guard, &RemoveProgress::default());
    drop(handle);

    assert_eq!((outcome.removed_files, outcome.failed), (1, 1), "{outcome:?}");
    assert!(busy.exists() && !free.exists());
    assert_eq!(outcome.messages.len(), 1);
}

#[test]
fn a_freshly_created_file_with_an_old_timestamp_is_not_old() {
    // Unpacking or copying keeps the original modification time: an
    // installer's files in Temp look years old the moment they appear.
    let sandbox = Sandbox::new();
    let temp = sandbox.local().join("Temp");
    let unpacked = temp.join("_MEI12345").join("library.dat");
    fs::create_dir_all(unpacked.parent().unwrap()).unwrap();
    fs::write(&unpacked, b"needed by a running program").unwrap();
    let long_ago = SystemTime::now() - Duration::from_secs(900 * 86_400);
    fs::File::options().write(true).open(&unpacked).unwrap().set_modified(long_ago).unwrap();
    let downloads = sandbox.base.join("Users").join("me").join("Downloads");
    let received = downloads.join("from-phone.jpg");
    fs::create_dir_all(&downloads).unwrap();
    fs::write(&received, b"arrived today").unwrap();
    fs::File::options().write(true).open(&received).unwrap().set_modified(long_ago).unwrap();

    let rules = rules();
    let findings = cleanup::find(&rules, &sandbox.env, &sandbox.guard, SystemTime::now());

    assert!(finding(&rules, &findings, "temp").is_none(), "{findings:?}");
    assert!(finding(&rules, &findings, "downloads.old").is_none(), "{findings:?}");
}

#[test]
fn a_temp_folder_with_anything_recent_is_left_alone_as_a_whole() {
    let sandbox = Sandbox::new();
    let temp = sandbox.local().join("Temp");
    let stale_in_live_job = sandbox.write(&temp.join("live-job").join("old.dat"), b"old", 60);
    sandbox.write(&temp.join("live-job").join("deep").join("new.dat"), b"new", 1);
    let finished = sandbox.write(&temp.join("finished-job").join("a").join("old.dat"), b"old", 60);
    let loose = sandbox.write(&temp.join("loose.tmp"), b"old", 60);

    let (rules, findings) = sandbox.find();

    let found = finding(&rules, &findings, "temp").unwrap();
    let mut paths: Vec<_> = found.locations[0].files.iter().map(|file| file.path.clone()).collect();
    paths.sort();
    let mut expected = vec![finished, loose];
    expected.sort();
    assert_eq!(paths, expected);
    assert!(!paths.contains(&stale_in_live_job));
}

#[test]
fn a_temp_folder_too_deep_to_be_seen_through_is_left_alone() {
    let sandbox = Sandbox::new();
    let temp = sandbox.local().join("Temp");
    let mut deep = temp.join("deep-job");
    for _ in 0..200 {
        deep.push("d");
    }
    let hidden_old = sandbox.write(&deep.join("old.dat"), b"old", 60);
    let shallow_old = sandbox.write(&temp.join("deep-job").join("old.dat"), b"old", 60);
    let finished = sandbox.write(&temp.join("finished-job").join("old.dat"), b"old", 60);

    let (rules, findings) = sandbox.find();

    let found = finding(&rules, &findings, "temp").unwrap();
    let paths: Vec<_> = found.locations[0].files.iter().map(|file| file.path.clone()).collect();
    assert_eq!(paths, vec![finished]);
    assert!(!paths.contains(&hidden_old) && !paths.contains(&shallow_old));
}

#[cfg(unix)]
#[test]
fn a_temp_folder_with_an_unreadable_folder_is_left_alone() {
    use std::os::unix::fs::PermissionsExt;
    let sandbox = Sandbox::new();
    let temp = sandbox.local().join("Temp");
    let readable_old = sandbox.write(&temp.join("job").join("old.dat"), b"old", 60);
    let closed = temp.join("job").join("closed");
    sandbox.write(&closed.join("new.dat"), b"new", 1);
    let finished = sandbox.write(&temp.join("finished-job").join("old.dat"), b"old", 60);
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
    // Someone who can read anything (root) cannot test this.
    let readable_anyway = fs::read_dir(&closed).is_ok();

    let (rules, findings) = sandbox.find();
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o755)).unwrap();
    if readable_anyway {
        return;
    }

    let found = finding(&rules, &findings, "temp").unwrap();
    let paths: Vec<_> = found.locations[0].files.iter().map(|file| file.path.clone()).collect();
    assert_eq!(paths, vec![finished]);
    assert!(!paths.contains(&readable_old));
}

#[test]
fn old_downloads_never_include_the_folder_settings_file() {
    let sandbox = Sandbox::new();
    let downloads = sandbox.base.join("Users").join("me").join("Downloads");
    sandbox.write(&downloads.join("desktop.ini"), b"[.ShellClassInfo]", 300);
    sandbox.write(&downloads.join("Thumbs.db"), b"thumbs", 300);
    let stale = sandbox.write(&downloads.join("setup.exe"), b"installer", 300);

    let (rules, findings) = sandbox.find();

    let found = finding(&rules, &findings, "downloads.old").unwrap();
    assert_eq!(found.locations[0].files.iter().map(|file| file.path.clone()).collect::<Vec<_>>(), vec![stale]);
}

#[test]
fn built_in_rule_directories_do_not_contain_each_other() {
    let rules = rules();
    let patterns: Vec<&String> = rules.iter().flat_map(|rule| rule.paths.iter()).collect();
    for (i, a) in patterns.iter().enumerate() {
        for (j, b) in patterns.iter().enumerate() {
            let (a, b): (Vec<&str>, Vec<&str>) = (a.split('/').collect(), b.split('/').collect());
            let covers = a.len() <= b.len() && a.iter().zip(&b).all(|(x, y)| x.eq_ignore_ascii_case(y) || *x == "*" || *y == "*");
            assert!(i == j || !covers, "{} contains {}", a.join("/"), b.join("/"));
        }
    }
}

#[cfg(unix)]
#[test]
fn a_rule_path_that_runs_through_a_link_is_judged_by_where_it_leads() {
    use std::os::unix::fs::symlink;
    let sandbox = Sandbox::new();
    // %LOCALAPPDATA%/NVIDIA is a link to a folder in Documents.
    let documents = sandbox.base.join("Users").join("me").join("Documents");
    let project = sandbox.write(&documents.join("render").join("DXCache").join("scene.blend"), b"my project", 300);
    fs::create_dir_all(sandbox.local()).unwrap();
    symlink(documents.join("render"), sandbox.local().join("NVIDIA")).unwrap();

    let (rules, findings) = sandbox.find();
    assert!(finding(&rules, &findings, "shader.cache").is_none(), "{findings:?}");

    // A forged request for the same place is refused as well.
    let root = sandbox.local().join("NVIDIA").join("DXCache");
    let forged = location(&root, &[&root.join("scene.blend")]);
    let outcome = cleanup::remove(&forged, Method::Delete, &sandbox.guard, &RemoveProgress::default());
    assert_eq!((outcome.removed_files, outcome.refused), (0, 1), "{outcome:?}");
    assert_eq!(fs::read(&project).unwrap(), b"my project");
}

#[cfg(unix)]
#[test]
fn a_user_protected_directory_is_honoured_behind_a_link() {
    use std::os::unix::fs::symlink;
    let sandbox = Sandbox::new();
    let real = sandbox.base.join("Users").join("me").join("AppData").join("Roaming").join("MyApp");
    let kept = sandbox.write(&real.join("DXCache").join("project").join("work.dat"), b"keep me", 300);
    fs::create_dir_all(sandbox.local()).unwrap();
    symlink(&real, sandbox.local().join("NVIDIA")).unwrap();
    let guard = Guard::new(&sandbox.env, &[real.join("DXCache").join("project")]).unwrap();

    let root = sandbox.local().join("NVIDIA").join("DXCache");
    let through_link = root.join("project").join("work.dat");
    assert_eq!(guard.check_in_root(&through_link, &root), Ok(()), "the written path alone looks harmless");
    let forged = location(&root, &[&through_link]);
    let outcome = cleanup::remove(&forged, Method::Delete, &guard, &RemoveProgress::default());

    assert_eq!((outcome.removed_files, outcome.refused), (0, 1), "{outcome:?}");
    assert_eq!(fs::read(&kept).unwrap(), b"keep me");
}

#[test]
fn old_downloads_leave_documents_alone() {
    let sandbox = Sandbox::new();
    let downloads = sandbox.base.join("Users").join("me").join("Downloads");
    let installer = sandbox.write(&downloads.join("setup.exe"), b"installer", 200);
    let documents: Vec<PathBuf> = ["resume.docx", "accounts.xlsx", "passwords.txt", "contract.pdf", "letter.hwp"]
        .iter()
        .map(|name| sandbox.write(&downloads.join(name), b"personal", 200))
        .collect();

    let (rules, findings) = sandbox.find();
    let found = finding(&rules, &findings, "downloads.old").unwrap();
    let listed: Vec<&PathBuf> = found.locations.iter().flat_map(|location| location.files.iter().map(|file| &file.path)).collect();

    assert_eq!(listed, vec![&installer]);
    assert!(documents.iter().all(|path| path.exists()));
}

#[test]
fn a_rule_never_removes_from_a_synchronized_folder() {
    let sandbox = Sandbox::new();
    let cloud = sandbox.base.join("Users").join("me").join("OneDrive").join("Downloads");
    let file = sandbox.write(&cloud.join("setup.exe"), b"installer", 200);

    let outcome = cleanup::remove(&location(&cloud, &[&file]), Method::Recycle, &sandbox.guard, &RemoveProgress::default());

    assert_eq!((outcome.removed_files, outcome.refused), (0, 1), "{outcome:?}");
    assert!(file.exists());
}

#[test]
fn the_built_in_rules_only_cover_what_is_rebuilt() {
    for rule in cleanup::builtin_rules() {
        assert_eq!(rule.level, Level::Safe, "{}", rule.id);
        assert!(!rule.paths.iter().any(|path| path.to_lowercase().contains("downloads")), "{}", rule.id);
    }
}
