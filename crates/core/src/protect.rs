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
    /// A directory the user asked to protect.
    UserProtected,
    /// A cleanup rule points outside the area cleanup rules may cover.
    OutsideCleanupArea,
}

/// Directory names directly below a drive root that belong to the system.
const SYSTEM_TOP_LEVEL: [&str; 9] = [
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

/// File names that are never removed, wherever they are.
const DENIED_NAMES: [&str; 16] = [
    "pagefile.sys",
    "hiberfil.sys",
    "swapfile.sys",
    "bootmgr",
    "login data",
    "login data for account",
    "web data",
    "cookies",
    "bookmarks",
    "history",
    "preferences",
    "local state",
    "key4.db",
    "logins.json",
    "places.sqlite",
    "cert9.db",
];

/// File extensions that are never removed: virtual disks, mail archives,
/// password databases and key material.
const DENIED_EXTENSIONS: [&str; 13] = [
    "vhd", "vhdx", "vmdk", "vdi", "pst", "ost", "kdbx", "wallet", "pfx", "p12", "pem", "key", "ppk",
];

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
            Component::Normal(name) => out.push(fold(&name.to_string_lossy())),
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
    /// Trees in which cleanup rules may operate.
    cleanup_areas: Vec<Vec<String>>,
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

        Ok(Guard {
            trees,
            selves,
            cleanup_areas: vec![local, roaming],
        })
    }

    /// Whether `path` may be removed at the explicit request of the user.
    pub fn check(&self, path: &Path) -> Result<(), Reason> {
        let path = parts(path).ok_or(Reason::InvalidPath)?;
        if path.first().is_some_and(|first| first.starts_with(r"\\") || first.starts_with("//")) {
            return Err(Reason::Network);
        }
        if path.len() < 2 {
            return Err(Reason::DriveRoot);
        }
        if SYSTEM_TOP_LEVEL.contains(&path[1].to_lowercase().as_str()) {
            return Err(Reason::System);
        }
        if let Some((_, reason)) = self.trees.iter().find(|(tree, _)| starts_with(&path, tree)) {
            return Err(*reason);
        }
        if let Some((_, reason)) = self.selves.iter().find(|(directory, _)| path == *directory) {
            return Err(*reason);
        }
        if path.iter().any(|part| part.eq_ignore_ascii_case("npki")) {
            return Err(Reason::Credentials);
        }
        let name = path.last().map(|name| name.to_lowercase()).unwrap_or_default();
        if matches!(name.as_str(), "pagefile.sys" | "hiberfil.sys" | "swapfile.sys" | "bootmgr") || name.starts_with("ntuser.") {
            return Err(Reason::System);
        }
        if DENIED_NAMES.contains(&name.as_str()) {
            return Err(Reason::Credentials);
        }
        if let Some((stem, extension)) = name.rsplit_once('.') {
            if !stem.is_empty() && DENIED_EXTENSIONS.contains(&extension) {
                return Err(match extension {
                    "vhd" | "vhdx" | "vmdk" | "vdi" | "pst" | "ost" => Reason::DataStore,
                    _ => Reason::Credentials,
                });
            }
        }
        Ok(())
    }

    /// Whether a cleanup rule may operate in `root`: only inside the
    /// per-user application data directories, at least one level deep, and
    /// never in a protected location.
    pub fn check_cleanup_root(&self, root: &Path) -> Result<(), Reason> {
        self.check(root)?;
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
        self.check(path)
    }
}
