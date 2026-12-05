//! The protected list: locations and files that are never removed.
//!
//! Every removal passes through a [`Guard`]. The guard is built from the
//! environment once and cannot be relaxed by the user interface; users can
//! only add further protected directories.

use std::path::{Component, Path, PathBuf};

use crate::env::Env;
use crate::scan::display_path;

/// Why a path may not be removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The path is relative, contains `..` or cannot be interpreted.
    InvalidPath,
    /// A drive root.
    DriveRoot,
    /// A network location; it has no Recycle Bin.
    Network,
    /// The Windows directory or another part of the operating system.
    System,
    /// A program installation directory or shared program data.
    Programs,
    /// A personal folder itself, such as Documents or Desktop.
    UserFolder,
    /// A folder synchronized with cloud storage; removing a file there
    /// removes it everywhere.
    CloudSync,
    /// Certificates, keys, password stores and browser sign-in data.
    Credentials,
    /// Virtual disks and mail archives.
    DataStore,
    /// What a program keeps for itself in the per-user application data
    /// directories: messenger and mail stores, device backups, wallets.
    /// Only cleanup rules, which name what is regenerated, remove there.
    AppData,
    /// A directory the user asked to protect.
    UserProtected,
    /// A cleanup rule points outside the area cleanup rules may cover.
    OutsideCleanupArea,
}

/// Directory names directly below any drive root that belong to the system.
const SYSTEM_TOP_LEVEL: [&str; 10] = [
    "windows",
    "system volume information",
    "$recycle.bin",
    "recovery",
    "boot",
    "efi",
    "$windows.~bt",
    "$windows.~ws",
    "windows.old",
    "$winreagent",
];

/// Program directories directly below any drive root.
const PROGRAMS_TOP_LEVEL: [&str; 3] = ["program files", "program files (x86)", "programdata"];

/// File names of the system that are never removed, wherever they are.
const SYSTEM_NAMES: [&str; 6] = ["pagefile.sys", "hiberfil.sys", "swapfile.sys", "bootmgr", "desktop.ini", "thumbs.db"];

/// File names holding sign-in data that are never removed, wherever they
/// are. Their database side files (`-journal`, `-wal`, `-shm`) count too.
const CREDENTIAL_NAMES: [&str; 23] = [
    "wallet.dat",
    "id_rsa",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    "authorized_keys",
    "login data",
    "login data for account",
    "web data",
    "cookies",
    "bookmarks",
    "history",
    "preferences",
    "secure preferences",
    "local state",
    "key3.db",
    "key4.db",
    "cert9.db",
    "logins.json",
    "logins-backup.json",
    "places.sqlite",
    "cookies.sqlite",
    "formhistory.sqlite",
];

/// File extensions of virtual disks, virtual machine state and mail
/// archives. Never removed.
const DATA_STORE_EXTENSIONS: [&str; 16] = [
    "vhd", "vhdx", "avhd", "avhdx", "vmdk", "vdi", "qcow2", "vmem", "vmsn", "vmss", "nvram", "pst", "ost", "nst", "mbox", "edb",
];

/// File extensions of password databases, certificates and key material.
/// Never removed.
const CREDENTIAL_EXTENSIONS: [&str; 19] = [
    "kdbx", "kdb", "wallet", "pfx", "p12", "p8", "p7b", "pem", "key", "ppk", "jks", "keystore", "cer", "crt", "der", "gpg", "pgp", "asc", "ovpn",
];

/// Directory names that hold keys wherever they are.
const CREDENTIAL_DIRECTORIES: [&str; 3] = ["npki", ".ssh", ".gnupg"];

/// A path split into comparable parts: the drive or share first, then one
/// part per directory level. Letter case is ignored on Windows.
fn parts(path: &Path) -> Option<Vec<String>> {
    let text = display_path(path);
    let fold = |text: &str| if cfg!(windows) { text.to_lowercase() } else { text.to_string() };
    let mut out = Vec::new();
    let mut absolute = false;
    let mut has_prefix = false;
    for component in Path::new(&text).components() {
        match component {
            // A drive prefix alone does not make a path absolute: `C:name`
            // is relative to the current directory of that drive.
            Component::Prefix(prefix) => {
                has_prefix = true;
                out.push(fold(&prefix.as_os_str().to_string_lossy()));
            }
            Component::RootDir => {
                absolute = true;
                // Without a drive prefix the root itself is the first part.
                if out.is_empty() {
                    out.push(String::new());
                }
            }
            Component::Normal(name) => {
                let name = name.to_string_lossy();
                // Windows silently drops a trailing dot or space and treats
                // `name:stream` as a stream of `name`, so such a part does
                // not say which file is meant.
                if name.ends_with('.') || name.ends_with(' ') || name.contains(':') {
                    return None;
                }
                out.push(fold(&name));
            }
            Component::CurDir | Component::ParentDir => return None,
        }
    }
    // On Windows a path without a drive or share (`\name`) depends on the
    // current drive and is not accepted either.
    (absolute && (has_prefix || !cfg!(windows))).then_some(out)
}

fn starts_with(path: &[String], tree: &[String]) -> bool {
    path.len() >= tree.len() && path[..tree.len()] == *tree
}

/// Decides whether a path may be removed.
#[derive(Clone, Debug)]
pub struct Guard {
    /// Trees that are protected as a whole.
    trees: Vec<(Vec<String>, Reason)>,
    /// Directories that are protected themselves; their contents are not.
    selves: Vec<(Vec<String>, Reason)>,
    /// Browser profiles: protected as a whole, except for the cache
    /// directories inside them that cleanup rules name.
    profiles: Vec<Vec<String>>,
    /// Trees in which cleanup rules may operate.
    cleanup_areas: Vec<Vec<String>>,
    /// The per-user application data directories.
    app_data: Vec<Vec<String>>,
}

impl Guard {
    /// Builds the guard for a Windows environment. Fails when the
    /// environment does not describe the system and the user profile, in
    /// which case nothing can be judged safe to remove.
    pub fn new(env: &Env, user_protected: &[PathBuf]) -> Result<Guard, String> {
        let required = |name: &str| {
            env.path(name)
                .and_then(|path| parts(&path))
                .filter(|path| path.len() >= 2)
                .ok_or_else(|| format!("environment variable {name} is missing or not an absolute path"))
        };
        let optional = |name: &str| env.path(name).and_then(|path| parts(&path)).filter(|path| path.len() >= 2);
        let below = |base: &[String], names: &[&str]| {
            let mut path = base.to_vec();
            path.extend(names.iter().map(|name| if cfg!(windows) { name.to_lowercase() } else { name.to_string() }));
            path
        };

        let system_root = required("SystemRoot")?;
        let profile = required("USERPROFILE")?;
        let local = required("LOCALAPPDATA")?;
        let roaming = required("APPDATA")?;

        let mut trees = vec![(system_root, Reason::System)];
        for name in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "ProgramData", "ALLUSERSPROFILE"] {
            if let Some(path) = optional(name) {
                trees.push((path, Reason::Programs));
            }
        }
        for name in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
            if let Some(path) = optional(name) {
                trees.push((path, Reason::CloudSync));
            }
        }
        for name in ["Dropbox", "Google Drive", "iCloudDrive", "OneDrive"] {
            trees.push((below(&profile, &[name]), Reason::CloudSync));
        }
        for names in [&[".ssh"][..], &[".gnupg"], &["AppData", "LocalLow", "NPKI"]] {
            trees.push((below(&profile, names), Reason::Credentials));
        }
        for names in [&["Microsoft", "Crypto"][..], &["Microsoft", "Protect"], &["Microsoft", "Credentials"], &["Microsoft", "SystemCertificates"], &["gnupg"]] {
            trees.push((below(&roaming, names), Reason::Credentials));
        }
        for names in [&["Microsoft", "Credentials"][..], &["Microsoft", "Vault"]] {
            trees.push((below(&local, names), Reason::Credentials));
        }
        // Store apps and the Windows Subsystem for Linux keep their data here.
        trees.push((below(&local, &["Packages"]), Reason::DataStore));
        for path in user_protected {
            let path = parts(path).ok_or_else(|| format!("protected directory {} is not an absolute path", path.display()))?;
            trees.push((path, Reason::UserProtected));
        }

        let mut selves = vec![(profile.clone(), Reason::UserFolder), (local.clone(), Reason::UserFolder), (roaming.clone(), Reason::UserFolder)];
        for names in [&["Documents"][..], &["Desktop"], &["Pictures"], &["Videos"], &["Music"], &["Downloads"], &["AppData"], &["AppData", "LocalLow"], &["Favorites"], &["Contacts"], &["Saved Games"]] {
            selves.push((below(&profile, names), Reason::UserFolder));
        }
        if let Some(public) = optional("PUBLIC") {
            selves.push((public, Reason::UserFolder));
        }
        // The directory that contains all profiles, e.g. C:\Users.
        selves.push((profile[..profile.len() - 1].to_vec(), Reason::UserFolder));

        let mut profiles = Vec::new();
        for names in [&["Google", "Chrome", "User Data"][..], &["Microsoft", "Edge", "User Data"], &["Naver", "Naver Whale", "User Data"], &["BraveSoftware", "Brave-Browser", "User Data"], &["Mozilla", "Firefox", "Profiles"]] {
            profiles.push(below(&local, names));
        }
        profiles.push(below(&roaming, &["Mozilla", "Firefox", "Profiles"]));
        // The browser built into Steam keeps its sign-in there.
        profiles.push(below(&local, &["Steam", "htmlcache"]));

        // The same locations as the file system reports them, so that a
        // path written differently (short names, a relocated folder) is
        // still recognised once it has been resolved.
        let resolved = |path: &[String]| {
            let text = if cfg!(windows) { path.join("\\") } else { format!("/{}", path[1..].join("/")) };
            std::fs::canonicalize(text).ok().and_then(|real| parts(&real)).filter(|real| real != path)
        };
        let extra: Vec<_> = trees.iter().filter_map(|(path, reason)| Some((resolved(path)?, *reason))).collect();
        trees.extend(extra);
        let extra: Vec<_> = selves.iter().filter_map(|(path, reason)| Some((resolved(path)?, *reason))).collect();
        selves.extend(extra);
        let extra: Vec<_> = profiles.iter().filter_map(|path| resolved(path)).collect();
        profiles.extend(extra);
        let mut app_data = vec![local.clone(), roaming.clone(), below(&profile, &["AppData"])];
        let extra: Vec<_> = app_data.iter().filter_map(|path| resolved(path)).collect();
        app_data.extend(extra);
        let mut cleanup_areas = vec![local, roaming];
        let extra: Vec<_> = cleanup_areas.iter().filter_map(|path| resolved(path)).collect();
        cleanup_areas.extend(extra);

        Ok(Guard {
            trees,
            selves,
            profiles,
            cleanup_areas,
            app_data,
        })
    }

    /// Whether `path` may be removed by a rule or moved by the organizer.
    pub fn check(&self, path: &Path) -> Result<(), Reason> {
        self.judge(path, true, false)
    }

    /// Whether a file the user picked from a list may be removed. Unlike
    /// [`Guard::check`] this lets files in cloud-synchronized folders
    /// through: they do not affect the system, and the user confirms them
    /// separately. It refuses everything in the application data
    /// directories instead: what programs keep there cannot be told apart
    /// by looking at a list. Everything else is judged the same.
    pub fn check_picked(&self, path: &Path) -> Result<(), Reason> {
        self.judge(path, true, true)
    }

    /// Whether `path` lies in a folder synchronized with cloud storage.
    pub fn is_synced(&self, path: &Path) -> bool {
        parts(path).is_some_and(|path| self.trees.iter().any(|(tree, reason)| *reason == Reason::CloudSync && starts_with(&path, tree)))
    }

    /// Adds folders synchronized with cloud storage that the environment
    /// does not name, such as a synchronization folder on another drive or
    /// a drive that is synchronized as a whole. The drive Windows is on is
    /// never taken as a whole.
    pub fn add_synced(&mut self, roots: &[PathBuf]) {
        let system_drive = self.trees.iter().find(|(_, reason)| *reason == Reason::System).map(|(tree, _)| tree[0].clone());
        let usable = |path: &Vec<String>| path.len() >= 2 || (path.len() == 1 && Some(&path[0]) != system_drive.as_ref());
        for root in roots {
            let Some(path) = parts(root).filter(usable) else { continue };
            if let Some(real) = std::fs::canonicalize(root).ok().and_then(|real| parts(&real)).filter(|real| *real != path && usable(real)) {
                self.trees.push((real, Reason::CloudSync));
            }
            self.trees.push((path, Reason::CloudSync));
        }
    }

    /// Adds the personal folders Windows reports, such as a Documents
    /// folder moved to another drive or into OneDrive. Like the ones the
    /// environment names, they are protected themselves, and so is every
    /// folder that holds one.
    pub fn add_personal(&mut self, folders: &[PathBuf]) {
        for folder in folders {
            let Some(path) = parts(folder).filter(|path| path.len() >= 2) else { continue };
            if let Some(real) = std::fs::canonicalize(folder).ok().and_then(|real| parts(&real)).filter(|real| *real != path) {
                self.selves.push((real, Reason::UserFolder));
            }
            self.selves.push((path, Reason::UserFolder));
        }
    }

    /// A protected location that lies below the directory `path`, if the
    /// list names one. Moving or renaming such a directory would move what
    /// it holds.
    pub fn protected_below(&self, path: &Path) -> Option<Reason> {
        let path = parts(path)?;
        let below = |other: &[String]| other.len() > path.len() && starts_with(other, &path);
        self.trees
            .iter()
            .chain(&self.selves)
            .find(|(location, _)| below(location))
            .map(|(_, reason)| *reason)
            .or_else(|| self.profiles.iter().any(|profile| below(profile)).then_some(Reason::Credentials))
    }

    /// Whether `path` lies in a folder the user protects, or holds one.
    /// A program installed there is not removed: its uninstaller would
    /// remove what the user asked to keep. A path that cannot be judged
    /// counts as touching one, as long as there is one.
    pub fn touches_user_protected(&self, path: &Path) -> bool {
        let Some(path) = parts(path) else { return self.trees.iter().any(|(_, reason)| *reason == Reason::UserProtected) };
        self.trees.iter().any(|(tree, reason)| *reason == Reason::UserProtected && (starts_with(&path, tree) || starts_with(tree, &path)))
    }

    /// Like [`Guard::check`], and additionally judges the location the path
    /// really refers to once links and short names are resolved. The parent
    /// directory has to exist.
    pub fn check_resolved(&self, path: &Path) -> Result<(), Reason> {
        self.check(path)?;
        self.check(&resolve(path).ok_or(Reason::InvalidPath)?)
    }

    /// `picked` judges a file the user picked from a list rather than one
    /// a rule or the organizer names.
    fn judge(&self, path: &Path, with_profiles: bool, picked: bool) -> Result<(), Reason> {
        let path = parts(path).ok_or(Reason::InvalidPath)?;
        if path.first().is_some_and(|first| first.starts_with(r"\\") || first.starts_with("//")) {
            return Err(Reason::Network);
        }
        if path.len() < 2 {
            return Err(Reason::DriveRoot);
        }
        let top = path[1].to_lowercase();
        if SYSTEM_TOP_LEVEL.contains(&top.as_str()) {
            return Err(Reason::System);
        }
        if PROGRAMS_TOP_LEVEL.contains(&top.as_str()) {
            return Err(Reason::Programs);
        }
        let barred = |reason: &Reason| !(picked && *reason == Reason::CloudSync);
        if let Some((_, reason)) = self.trees.iter().find(|(tree, reason)| barred(reason) && starts_with(&path, tree)) {
            return Err(*reason);
        }
        if let Some((_, reason)) = self.selves.iter().find(|(directory, _)| path == *directory) {
            return Err(*reason);
        }
        // The top of a synchronized folder holds everything synchronized:
        // it is never removed from a list as a whole.
        if picked && self.trees.iter().any(|(tree, reason)| *reason == Reason::CloudSync && path == *tree) {
            return Err(Reason::CloudSync);
        }
        if with_profiles && self.profiles.iter().any(|profile| starts_with(&path, profile)) {
            return Err(Reason::Credentials);
        }
        if path.iter().any(|part| CREDENTIAL_DIRECTORIES.iter().any(|name| part.eq_ignore_ascii_case(name))) {
            return Err(Reason::Credentials);
        }
        if picked && self.app_data.iter().any(|area| starts_with(&path, area)) {
            return Err(Reason::AppData);
        }
        let name = path.last().map(|name| name.to_lowercase()).unwrap_or_default();
        if SYSTEM_NAMES.contains(&name.as_str()) || name.starts_with("ntuser.") || name.starts_with("usrclass.dat") {
            return Err(Reason::System);
        }
        let base = ["-journal", "-wal", "-shm"].iter().find_map(|suffix| name.strip_suffix(suffix)).unwrap_or(&name);
        if CREDENTIAL_NAMES.contains(&base) {
            return Err(Reason::Credentials);
        }
        if let Some((stem, extension)) = name.rsplit_once('.') {
            if !stem.is_empty() && DATA_STORE_EXTENSIONS.contains(&extension) {
                return Err(Reason::DataStore);
            }
            if !stem.is_empty() && CREDENTIAL_EXTENSIONS.contains(&extension) {
                return Err(Reason::Credentials);
            }
        }
        Ok(())
    }

    /// Whether a cleanup rule may operate in `root`: only inside the
    /// per-user application data directories, at least one level deep, and
    /// never in a protected location.
    pub fn check_cleanup_root(&self, root: &Path) -> Result<(), Reason> {
        // A cache directory inside a browser profile is a legitimate root.
        self.judge(root, false, false)?;
        let path = parts(root).ok_or(Reason::InvalidPath)?;
        let inside = self.cleanup_areas.iter().any(|area| starts_with(&path, area) && path.len() > area.len());
        if inside { Ok(()) } else { Err(Reason::OutsideCleanupArea) }
    }

    /// Whether `path` may be removed as part of cleaning `root`: it must
    /// lie below `root` and pass every other check.
    pub fn check_in_root(&self, path: &Path, root: &Path) -> Result<(), Reason> {
        let (inner, outer) = (parts(path).ok_or(Reason::InvalidPath)?, parts(root).ok_or(Reason::InvalidPath)?);
        if !(starts_with(&inner, &outer) && inner.len() > outer.len()) {
            return Err(Reason::OutsideCleanupArea);
        }
        self.judge(path, false, false)
    }
}

/// The location a path really refers to: the canonical form of its parent
/// directory joined with its own name. The entry itself is not resolved, so
/// a link stays a link.
pub fn resolve(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?;
    Some(std::fs::canonicalize(path.parent()?).ok()?.join(name))
}
