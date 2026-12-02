//! Programs that start with Windows.
//!
//! A program is registered in a `Run` key of the registry or as a file in a
//! startup folder. Whether a registered program actually starts is recorded
//! separately, under `Explorer\StartupApproved`: a value of 12 bytes with
//! the same name. This is what Task Manager changes when a startup program
//! is disabled, and it is all this module ever writes. The registration
//! itself is never touched, so nothing is lost by turning a program off.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::undo::{self, Now};

/// Whose setting an entry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Scope {
    /// The signed-in user; can be changed without elevation.
    User,
    /// Every user of the computer; changing it needs administrator rights.
    Machine,
}

/// Where an entry is registered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Source {
    Run,
    /// The `Run` key of 32-bit programs.
    Run32,
    /// A file in a startup folder.
    Folder,
}

/// What identifies an entry. The name is kept exactly as registered, since
/// the record of its state is found by that name.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Key {
    pub scope: Scope,
    pub source: Source,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub key: Key,
    /// The command line of a `Run` value, or the path of a startup file.
    pub command: String,
    /// The program the command starts, if it can be told.
    pub target: Option<PathBuf>,
    pub state: State,
    /// The record of its state as it is stored; `None` if there is none.
    pub record: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Enabled,
    Disabled,
    /// The record has a form this module does not know; shown as it most
    /// likely is, but never changed.
    Unknown { looks_enabled: bool },
}

impl State {
    pub fn is_enabled(self) -> bool {
        matches!(self, State::Enabled | State::Unknown { looks_enabled: true })
    }
}

/// Why an entry may not be switched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    /// Registered for every user; needs administrator rights.
    Admin,
    /// A part of Windows.
    System,
    /// A security program.
    Security,
    /// What the entry starts cannot be told, so it cannot be judged.
    Unclear,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Locked(Lock),
    /// No longer registered.
    Missing,
    /// The record of its state has an unknown form.
    UnknownRecord,
    /// Changed by something else since this module changed it.
    Changed,
    Failed(String),
}

/// A change this module made, with what is needed to take it back.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Change {
    pub key: Key,
    /// The record before the change; `None` if there was none.
    pub before: Option<Vec<u8>>,
    pub after: Vec<u8>,
}

impl undo::Change for Change {
    fn same(&self, other: &Change) -> bool {
        self.key == other.key
    }
    fn leads_to(&self, later: &Change) -> bool {
        later.before.as_deref() == Some(&self.after[..])
    }
    fn then(&mut self, later: Change) {
        self.after = later.after;
    }
    fn is_nothing(&self) -> bool {
        self.before.as_deref() == Some(&self.after[..])
    }
}

/// What a record is now, compared with a change of it.
pub fn now(registry: &dyn Registry, places: &Places, change: &Change) -> Now {
    match record_of(registry, places, &change.key) {
        Ok(now) if now == change.before => Now::Before,
        Ok(now) if now.as_deref() == Some(&change.after[..]) => Now::After,
        Ok(_) => Now::Other,
        Err(_) => Now::Unknown,
    }
}

/// The registry hive a key lies in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Hive {
    User,
    Machine,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Binary(Vec<u8>),
    /// A 32-bit number.
    Number(u32),
    Other,
}

/// The registry operations this module needs.
pub trait Registry {
    /// Names of the values of a key; empty if the key does not exist.
    fn names(&self, hive: Hive, key: &str) -> Vec<String>;
    /// Names of the keys directly below a key; empty if it does not exist.
    /// A key that cannot be read to its end is an error, never shorter.
    fn subkeys(&self, hive: Hive, key: &str) -> Result<Vec<String>, String>;
    /// A value; `Ok(None)` if it does not exist. A value that exists but
    /// cannot be read is an error, never "not there".
    fn get(&self, hive: Hive, key: &str, name: &str) -> Result<Option<Value>, String>;
    /// Writes a binary value, creating the key if need be.
    fn set_binary(&self, hive: Hive, key: &str, name: &str, data: &[u8]) -> Result<(), String>;
    /// Removes a value; a value that does not exist is not an error.
    fn delete(&self, hive: Hive, key: &str, name: &str) -> Result<(), String>;
}

/// Where registrations and their records are kept. Tests and self-tests
/// point this at a key of their own instead of the real locations.
#[derive(Clone, Debug)]
pub struct Places {
    pub user_run: (Hive, String),
    pub machine_run: (Hive, String),
    pub machine_run32: (Hive, String),
    /// The `StartupApproved` key of each scope; `Run`, `Run32` and
    /// `StartupFolder` lie below it.
    pub user_approved: (Hive, String),
    pub machine_approved: (Hive, String),
    pub user_folder: Option<PathBuf>,
    pub common_folder: Option<PathBuf>,
}

const CURRENT_VERSION: &str = r"Software\Microsoft\Windows\CurrentVersion";

impl Places {
    /// The locations Windows uses.
    pub fn windows(user_folder: Option<PathBuf>, common_folder: Option<PathBuf>) -> Places {
        Places {
            user_run: (Hive::User, format!(r"{CURRENT_VERSION}\Run")),
            machine_run: (Hive::Machine, format!(r"{CURRENT_VERSION}\Run")),
            machine_run32: (Hive::Machine, r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run".to_string()),
            user_approved: (Hive::User, format!(r"{CURRENT_VERSION}\Explorer\StartupApproved")),
            machine_approved: (Hive::Machine, format!(r"{CURRENT_VERSION}\Explorer\StartupApproved")),
            user_folder,
            common_folder,
        }
    }

    /// The same layout below a key of the user hive, for tests. Nothing of
    /// the real settings is read or written through it.
    pub fn below(base: &str, user_folder: Option<PathBuf>, common_folder: Option<PathBuf>) -> Places {
        Places {
            user_run: (Hive::User, format!(r"{base}\User\Run")),
            machine_run: (Hive::User, format!(r"{base}\Machine\Run")),
            machine_run32: (Hive::User, format!(r"{base}\Machine\Run32")),
            user_approved: (Hive::User, format!(r"{base}\User\StartupApproved")),
            machine_approved: (Hive::User, format!(r"{base}\Machine\StartupApproved")),
            user_folder,
            common_folder,
        }
    }

    fn registration(&self, key: &Key) -> Option<&(Hive, String)> {
        match (key.scope, key.source) {
            (Scope::User, Source::Run) => Some(&self.user_run),
            (Scope::Machine, Source::Run) => Some(&self.machine_run),
            (Scope::Machine, Source::Run32) => Some(&self.machine_run32),
            _ => None,
        }
    }

    fn folder(&self, scope: Scope) -> Option<&PathBuf> {
        match scope {
            Scope::User => self.user_folder.as_ref(),
            Scope::Machine => self.common_folder.as_ref(),
        }
    }

    /// The key that holds the record of an entry's state.
    fn record(&self, key: &Key) -> (Hive, String) {
        let (hive, base) = match key.scope {
            Scope::User => &self.user_approved,
            Scope::Machine => &self.machine_approved,
        };
        let part = match key.source {
            Source::Run => "Run",
            Source::Run32 => "Run32",
            Source::Folder => "StartupFolder",
        };
        (*hive, format!(r"{base}\{part}"))
    }
}

const RECORD_LENGTH: usize = 12;
/// First byte of a record: these two say "starts", the third "does not".
const ENABLED: [u8; 2] = [0x02, 0x06];
const DISABLED: u8 = 0x03;

/// What a record of 12 bytes says. Without a record a program starts.
/// Only the forms that have been seen are understood: a first byte from
/// the list above, three zero bytes, and then eight zero bytes or a time.
pub fn state_of(record: Option<&[u8]>) -> State {
    match record {
        None => State::Enabled,
        Some(bytes) if bytes.len() == RECORD_LENGTH && bytes[1..4] == [0, 0, 0] && ENABLED.contains(&bytes[0]) && bytes[4..].iter().all(|&byte| byte == 0) => State::Enabled,
        Some(bytes) if bytes.len() == RECORD_LENGTH && bytes[1..4] == [0, 0, 0] && bytes[0] == DISABLED => State::Disabled,
        // Records of disabled entries have been seen with an odd first byte only.
        Some(bytes) => State::Unknown {
            looks_enabled: bytes.first().is_none_or(|first| first % 2 == 0),
        },
    }
}

/// The record that says "starts".
fn enabled_record() -> Vec<u8> {
    let mut record = vec![0u8; RECORD_LENGTH];
    record[0] = ENABLED[0];
    record
}

/// The record that says "does not start", with the time it was turned off
/// as Windows counts it: 100-nanosecond steps since 1601.
fn disabled_record(now: SystemTime) -> Vec<u8> {
    const UNIX_EPOCH_IN_WINDOWS_SECONDS: u64 = 11_644_473_600;
    let since = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let ticks = (since.as_secs() + UNIX_EPOCH_IN_WINDOWS_SECONDS) * 10_000_000 + u64::from(since.subsec_nanos() / 100);
    let mut record = vec![0u8; RECORD_LENGTH];
    record[0] = DISABLED;
    record[4..].copy_from_slice(&ticks.to_le_bytes());
    record
}

/// Replaces `%NAME%` by what `variable` says about `NAME`. A name it does
/// not know stays as written.
pub fn expand(text: &str, variable: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 && !after[..end].contains(['\\', '/', ' ', '"']) => match variable(&after[..end]) {
                Some(value) => {
                    out.push_str(&value);
                    rest = &after[end + 1..];
                }
                None => {
                    out.push('%');
                    rest = after;
                }
            },
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// File name endings of things Windows starts directly.
const PROGRAM_ENDINGS: [&str; 13] = [".exe", ".com", ".bat", ".cmd", ".vbs", ".vbe", ".js", ".jse", ".wsf", ".ps1", ".lnk", ".scr", ".msi"];

/// Where the program of an unquoted command line ends: after the first
/// ending from the list that is followed by a space or by nothing. Works on
/// bytes and compares ASCII only, so that no letter of another alphabet can
/// shift a position.
pub(crate) fn program_end(command: &str) -> Option<usize> {
    let bytes = command.as_bytes();
    (0..bytes.len()).filter(|&at| bytes[at] == b'.').find_map(|at| {
        PROGRAM_ENDINGS.iter().find_map(|ending| {
            let end = at + ending.len();
            let matches = bytes.get(at..end).is_some_and(|found| found.eq_ignore_ascii_case(ending.as_bytes()));
            (matches && bytes.get(end).is_none_or(u8::is_ascii_whitespace)).then_some(end)
        })
    })
}

/// The program a command line starts, with `%NAME%` expanded: what stands
/// between the first pair of quotes, or otherwise everything up to the end
/// of the first program file name. Paths with spaces are registered both
/// ways. `None` if that cannot be told, which is better than a wrong path.
pub fn target_of(command: &str, variable: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let expanded = expand(command.trim(), variable);
    let command = expanded.as_str();
    let program = if let Some(rest) = command.strip_prefix('"') {
        &rest[..rest.find('"')?]
    } else if let Some(end) = program_end(command) {
        &command[..end]
    } else if command.contains(char::is_whitespace) {
        // Several words and no file name ending: where the program ends
        // depends on which files exist.
        return None;
    } else {
        command
    };
    let program = program.strip_prefix(r"\\?\").unwrap_or(program).trim();
    (!program.is_empty()).then(|| PathBuf::from(program))
}

/// Marks of security programs: antivirus, anti-cheat and the certificate
/// and banking helpers common on Korean computers. Turning these off is not
/// something to do from a list by accident. A mark of one word has to begin
/// a word of the registered name or of a folder or file name of the
/// program; a mark of several words has to occur in one of them.
const PROTECTION_MARKS: [&str; 51] = [
    "virobot",
    "hauri",
    "tachyon",
    "f-secure",
    "webroot",
    "wrsvc",
    "symantec",
    "faceit",
    "360safe",
    "360 total",
    "panda security",
    "comodo",
    "trellix",
    "sentinelone",
    "cybereason",
    "bullguard",
    "g data",
    "punkbuster",
    "wellbia",
    "hackshield",
    "알약",
    "estsecurity",
    "avg",
    "avira",
    "trend micro",
    "sophos",
    "crowdstrike",
    "microsoft defender",
    "easy anti-cheat",
    "easyanticheat",
    "battleye",
    "v3 lite",
    "xigncode",
    "securityhealth",
    "windows defender",
    "ahnlab",
    "alyac",
    "kaspersky",
    "norton",
    "avast",
    "bitdefender",
    "mcafee",
    "malwarebytes",
    "eset",
    "riot vanguard",
    "gameguard",
    "game guard",
    "antivirus",
    "anti-virus",
    "vaccine",
    "백신",
];

/// Marks of certificate, keyboard and banking helpers. They are of use while
/// a site asks for them; that site installs them again.
const BANKING_MARKS: [&str; 14] = [
    "anysign",
    "nprotect",
    "touchen",
    "xecure",
    "smartcert",
    "veraport",
    "ipinside",
    "wizvera",
    "dreamsecurity",
    "softforum",
    "initech",
    "raonsecure",
    "delfino",
    "crosscert",
];

pub(crate) fn folded(text: &str) -> String {
    text.replace('/', "\\").to_lowercase()
}

/// Whether one of the marks is in the registered name or the path of the
/// program. Arguments of the command line and the name of the user's own
/// folder say nothing about that and are not looked at.
fn marked(marks: &[&str], name: &str, target: Option<&Path>) -> bool {
    let mut parts = vec![name.to_lowercase()];
    if let Some(target) = target {
        let path = folded(&target.to_string_lossy());
        let components: Vec<&str> = path.split('\\').collect();
        for (index, component) in components.iter().enumerate() {
            // `C:\Users\<name>`: the account name is not a program.
            if index == 2 && components[1] == "users" {
                continue;
            }
            parts.push((*component).to_string());
        }
    }
    parts.iter().any(|part| {
        marks.iter().any(|mark| {
            if mark.contains([' ', '-']) {
                part.contains(mark)
            } else {
                part.split(|letter: char| !letter.is_alphanumeric()).any(|word| word.starts_with(mark))
            }
        })
    })
}

/// An antivirus or anti-cheat program.
pub(crate) fn is_protection(name: &str, target: Option<&Path>) -> bool {
    marked(&PROTECTION_MARKS, name, target)
}

/// Any security program, banking helpers included.
pub(crate) fn is_security(name: &str, target: Option<&Path>) -> bool {
    is_protection(name, target) || marked(&BANKING_MARKS, name, target)
}

/// Whether a path is exactly `<drive>:\Program Files\<rest>`, or the same
/// below the directory of 32-bit programs. No variable takes part in this.
pub(crate) fn is_program(path: &str, rest: &str) -> bool {
    let path = folded(path);
    let bytes = path.as_bytes();
    if bytes.len() < 3 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return false;
    }
    [r"\program files\", r"\program files (x86)\"].iter().any(|base| path[2..].strip_prefix(base).is_some_and(|found| found == rest))
}

/// What a command line starts, taken as it is written: no variable is expanded.
pub(crate) fn literal_target(command: &str) -> Option<PathBuf> {
    target_of(command, &|_| None)
}

/// Marks of what protects the computer as a part of Windows. Other security
/// programs are the choice of the user, and can be switched.
const WINDOWS_SECURITY_MARKS: [&str; 8] = ["securityhealth", "windows defender", "microsoft defender", "windows security", "microsoft security", "msmpeng", "mssense", "windefend"];

/// Short names can stand for anything; that of an account does not matter.
fn has_short_name(path: &str) -> bool {
    let parts: Vec<&str> = path.split('\\').collect();
    parts.iter().enumerate().any(|(at, part)| !(at == 2 && parts[1] == "users") && part.rsplit_once('~').is_some_and(|(_, number)| number.starts_with(|letter: char| letter.is_ascii_digit())))
}

/// Directories below the program directory that are parts of Windows; those
/// that begin with `windows` come on top.
const WINDOWS_DIRECTORIES: [&str; 12] = [
    r"internet explorer\",
    r"common files\system\",
    r"common files\services\",
    r"common files\microsoft shared\",
    r"microsoft.net\",
    r"microsoft update health tools\",
    r"microsoft security client\",
    r"modifiablewindowsapps\",
    r"pchealthcheck\",
    r"ruxim\",
    r"hyper-v\",
    r"reference assemblies\",
];

/// Whether an entry of all users starts a program that was installed: one
/// below a program directory that is not a part of Windows, written without
/// detours. The command is taken as it is written, so that no variable takes
/// part in this.
fn is_installed_program(entry: &Entry) -> bool {
    // What a file in the startup folder leads to is not looked at.
    if entry.key.source == Source::Folder || entry.command.contains('%') {
        return false;
    }
    let command = folded(entry.command.trim());
    let Some(written) = literal_target(&entry.command).map(|target| folded(&target.to_string_lossy())) else { return false };
    let Some(path) = crate::programs::plain(&written).filter(|path| *path == written) else { return false };
    let Some(rest) = [r"\program files\", r"\program files (x86)\"].iter().find_map(|base| path.get(2..).and_then(|path| path.strip_prefix(base))) else { return false };
    let windows = !rest.contains('\\') || rest.starts_with("windows") || WINDOWS_DIRECTORIES.iter().any(|directory| rest.starts_with(directory));
    let host = path.rsplit('\\').next().is_some_and(crate::programs::is_host);
    // What it is told to run: no other program, and nothing of Windows.
    let Some(arguments) = command.find(&path).and_then(|at| command.get(at + path.len()..)) else { return false };
    let other = arguments.split(|letter: char| letter.is_whitespace() || matches!(letter, '"' | '=' | ',' | ';')).any(|word| PROGRAM_ENDINGS.iter().chain([&".dll", &".cpl"]).any(|ending| word.ends_with(ending)));
    let into_windows = arguments.split('\\').any(|part| {
        let part = part.trim();
        part == "windows" || ["windows ", "microsoft security"].iter().any(|mark| part.starts_with(mark))
    });
    !windows && !host && !other && !into_windows && !has_short_name(&path) && path.ends_with(".exe")
}

/// Why an entry may not be switched, if it may not. What cannot be judged
/// is locked: an entry of all users that does not start an installed
/// program, one whose program cannot be told, and everything when the
/// Windows directory is not known.
pub fn lock_of(entry: &Entry, system_root: Option<&Path>, variable: &dyn Fn(&str) -> Option<String>) -> Option<Lock> {
    let is_windows_security = |target: Option<&Path>| marked(&WINDOWS_SECURITY_MARKS, &entry.key.name, target);
    if is_windows_security(entry.target.as_deref()) {
        return Some(Lock::Security);
    }
    let Some(root) = system_root else { return Some(Lock::Unclear) };
    let Some(target) = entry.target.as_ref() else { return Some(Lock::Unclear) };
    let target = folded(&target.to_string_lossy());
    // A bare file name is looked up by Windows, which finds its own tools first.
    if !target.contains('\\') {
        return Some(Lock::System);
    }
    let root = folded(&root.to_string_lossy());
    let below = format!(r"{}\", root.trim_end_matches('\\'));
    let command = folded(&expand(&entry.command, variable));
    // The program itself, or something of Windows that it is told to run
    // (`rundll32 C:\Windows\...`, `cmd /c ...`).
    if target.starts_with(&below) || command.contains(&below) || command.contains(r":\windows\") {
        return Some(Lock::System);
    }
    // Only a full path on a drive is judged, as it is without detours.
    let Some(target) = crate::programs::plain(&target) else { return Some(Lock::Unclear) };
    if target.starts_with(&below) || target[2..].starts_with(r"\windows\") {
        return Some(Lock::System);
    }
    if has_short_name(&target) || target.contains('%') || is_windows_security(Some(Path::new(&target))) {
        return Some(Lock::Unclear);
    }
    (entry.key.scope == Scope::Machine && !is_installed_program(entry)).then_some(Lock::Unclear)
}

/// The record of an entry's state. An error means that it could not be
/// read, which is not the same as there being none.
fn record_of(registry: &dyn Registry, places: &Places, key: &Key) -> Result<Option<Vec<u8>>, String> {
    let (hive, path) = places.record(key);
    Ok(match registry.get(hive, &path, &key.name)? {
        Some(Value::Binary(bytes)) => Some(bytes),
        // A record of another type is not a record this module understands.
        Some(_) => Some(Vec::new()),
        None => None,
    })
}

/// State and record of an entry for a list. A record that cannot be read
/// is shown as one this module does not understand, so that it is locked.
fn shown_record(registry: &dyn Registry, places: &Places, key: &Key) -> (State, Option<Vec<u8>>) {
    match record_of(registry, places, key) {
        Ok(record) => (state_of(record.as_deref()), record),
        Err(_) => (State::Unknown { looks_enabled: true }, Some(Vec::new())),
    }
}

/// A value name Windows can address: not the unnamed default value, and
/// without the character that would end it early.
fn usable_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('\0')
}

/// Every registered startup program, in the order of the locations.
/// `variable` resolves `%NAME%` in command lines.
pub fn list(registry: &dyn Registry, places: &Places, variable: &dyn Fn(&str) -> Option<String>) -> Vec<Entry> {
    let mut entries = Vec::new();
    for (scope, source, (hive, path)) in [
        (Scope::User, Source::Run, &places.user_run),
        (Scope::Machine, Source::Run, &places.machine_run),
        (Scope::Machine, Source::Run32, &places.machine_run32),
    ] {
        for name in registry.names(*hive, path) {
            if !usable_name(&name) {
                continue;
            }
            let Ok(Some(Value::Text(command))) = registry.get(*hive, path, &name) else { continue };
            let key = Key { scope, source, name };
            let (state, record) = shown_record(registry, places, &key);
            entries.push(Entry {
                target: target_of(&command, variable),
                state,
                record,
                command,
                key,
            });
        }
    }
    for scope in [Scope::User, Scope::Machine] {
        let Some(folder) = places.folder(scope) else { continue };
        let Ok(files) = std::fs::read_dir(folder) else { continue };
        let mut names: Vec<String> = files
            .flatten()
            .filter(|file| file.file_type().is_ok_and(|kind| !kind.is_dir()))
            .map(|file| file.file_name().to_string_lossy().into_owned())
            .filter(|name| usable_name(name) && !name.eq_ignore_ascii_case("desktop.ini"))
            .collect();
        names.sort();
        for name in names {
            let path = folder.join(&name);
            let key = Key { scope, source: Source::Folder, name };
            let (state, record) = shown_record(registry, places, &key);
            entries.push(Entry {
                state,
                record,
                command: path.to_string_lossy().into_owned(),
                target: Some(path),
                key,
            });
        }
    }
    entries
}

/// Whether an entry is still registered.
fn registered(registry: &dyn Registry, places: &Places, key: &Key) -> bool {
    match key.source {
        Source::Folder => places.folder(key.scope).is_some_and(|folder| folder.join(&key.name).is_file()),
        _ => places.registration(key).is_some_and(|(hive, path)| matches!(registry.get(*hive, path, &key.name), Ok(Some(Value::Text(_))))),
    }
}

/// Turns a startup program on or off. Only the record of its state is
/// written. `Ok(None)` means that it already was as asked.
///
/// `lock` is what [`lock_of`] says about the entry; a locked entry is
/// refused here as well, whatever the caller shows.
pub fn set_enabled(registry: &dyn Registry, places: &Places, key: &Key, lock: Option<Lock>, enabled: bool, now: SystemTime) -> Result<Option<Change>, Refusal> {
    if let Some(lock) = lock {
        return Err(Refusal::Locked(lock));
    }
    let change = plan(registry, places, key, enabled, now)?;
    let Some(change) = change else { return Ok(None) };
    if key.scope == Scope::Machine {
        return Err(Refusal::Locked(Lock::Admin));
    }
    write(registry, places, &change)?;
    Ok(Some(change))
}

/// What turning a program on or off would write; nothing is written.
pub fn plan(registry: &dyn Registry, places: &Places, key: &Key, enabled: bool, now: SystemTime) -> Result<Option<Change>, Refusal> {
    if !usable_name(&key.name) || !registered(registry, places, key) {
        return Err(Refusal::Missing);
    }
    // Without knowing what is there, nothing is written over it.
    let before = record_of(registry, places, key).map_err(Refusal::Failed)?;
    match state_of(before.as_deref()) {
        State::Unknown { .. } => return Err(Refusal::UnknownRecord),
        State::Enabled if enabled => return Ok(None),
        State::Disabled if !enabled => return Ok(None),
        _ => {}
    }
    let after = if enabled { enabled_record() } else { disabled_record(now) };
    Ok(Some(Change { key: key.clone(), before, after }))
}

/// Writes a change, if the record still is what it was when it was planned.
pub fn write(registry: &dyn Registry, places: &Places, change: &Change) -> Result<Written, Refusal> {
    replace(registry, places, &change.key, change.before.as_deref(), Some(&change.after))
}

/// Replaces a record, if it is what `from` says, by one that says on or off,
/// or by none. Nothing but a record of that form is ever written.
pub fn replace(registry: &dyn Registry, places: &Places, key: &Key, from: Option<&[u8]>, to: Option<&[u8]>) -> Result<Written, Refusal> {
    if !usable_name(&key.name) {
        return Err(Refusal::Missing);
    }
    // Neither is written what is not understood, nor over it.
    if matches!(state_of(to), State::Unknown { .. }) || matches!(state_of(from), State::Unknown { .. }) {
        return Err(Refusal::UnknownRecord);
    }
    if record_of(registry, places, key).map_err(Refusal::Failed)?.as_deref() != from {
        return Err(Refusal::Changed);
    }
    let (hive, path) = places.record(key);
    let put = |bytes: Option<&[u8]>| match bytes {
        Some(bytes) => registry.set_binary(hive, &path, &key.name, bytes),
        None => registry.delete(hive, &path, &key.name),
    };
    put(to).map_err(Refusal::Failed)?;
    match record_of(registry, places, key) {
        // Something else has written since. It is left alone.
        Ok(found) if found.as_deref() != to => Err(Refusal::Changed),
        Ok(_) => Ok(Written::Seen),
        Err(_) => Ok(Written::Unseen),
    }
}

/// Whether what was written could be read again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Written {
    Seen,
    Unseen,
}

/// The record of an entry as it is now.
pub fn record(registry: &dyn Registry, places: &Places, key: &Key) -> Result<Option<Vec<u8>>, String> {
    record_of(registry, places, key)
}

/// Takes a change back: the record becomes exactly what it was before. A
/// record that something else has changed in the meantime is left alone.
pub fn restore(registry: &dyn Registry, places: &Places, change: &Change) -> Result<(), Refusal> {
    if change.key.scope == Scope::Machine {
        return Err(Refusal::Locked(Lock::Admin));
    }
    match replace(registry, places, &change.key, Some(&change.after), change.before.as_deref())? {
        Written::Seen => Ok(()),
        Written::Unseen => Err(Refusal::Failed("the record cannot be read".to_string())),
    }
}

/// Name and publisher a program states about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Description {
    pub name: String,
    pub publisher: String,
}

/// Reads the description from the version information of a program file.
/// `None` if the file has none or cannot be read.
///
/// The file is whatever is registered to start, so nothing it states is
/// trusted: every answer of the query has to lie inside the block that was
/// read, and texts are copied unit by unit without assuming alignment.
#[cfg(windows)]
pub fn describe(path: &Path) -> Option<Description> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    use windows::core::PCWSTR;

    let wide = |text: &std::ffi::OsStr| -> Vec<u16> { text.encode_wide().chain(std::iter::once(0)).collect() };
    let file = wide(path.as_os_str());
    // SAFETY: the buffer has the size the first call asked for; what a
    // query returns is only read after it was checked to lie inside it.
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(file.as_ptr()), None);
        if size == 0 {
            return None;
        }
        let mut block = vec![0u8; size as usize];
        GetFileVersionInfoW(PCWSTR(file.as_ptr()), None, size, block.as_mut_ptr().cast()).ok()?;
        let (first, last) = (block.as_ptr() as usize, block.as_ptr() as usize + block.len());

        // The 16-bit units of an answer; `units` says how many it claims.
        let query = |name: &str, bytes_per_count: usize| -> Option<Vec<u16>> {
            let name = wide(std::ffi::OsStr::new(name));
            let mut found = std::ptr::null_mut();
            let mut count = 0u32;
            if !VerQueryValueW(block.as_ptr().cast(), PCWSTR(name.as_ptr()), &mut found, &mut count).as_bool() || found.is_null() {
                return None;
            }
            let start = found as usize;
            let bytes = (count as usize).checked_mul(bytes_per_count)?;
            let end = start.checked_add(bytes)?;
            if start < first || end > last || bytes < 2 {
                return None;
            }
            let pointer = found as *const u8;
            Some((0..bytes / 2).map(|index| u16::from_le_bytes([pointer.add(index * 2).read(), pointer.add(index * 2 + 1).read()])).collect())
        };
        // The texts are stored once per language. The file's own list of
        // languages comes first, then the ones most files use.
        let mut languages: Vec<(u16, u16)> = query(r"\VarFileInfo\Translation", 1).map(|units| units.chunks_exact(2).map(|pair| (pair[0], pair[1])).collect()).unwrap_or_default();
        languages.extend([(0x0409, 0x04B0), (0x0409, 0x04E4), (0x0000, 0x04B0)]);
        let text = |field: &str| -> String {
            languages
                .iter()
                .find_map(|(language, code_page)| {
                    let units = query(&format!(r"\StringFileInfo\{language:04x}{code_page:04x}\{field}"), 2)?;
                    let end = units.iter().position(|&unit| unit == 0).unwrap_or(units.len());
                    let text = String::from_utf16_lossy(&units[..end]).trim().to_string();
                    (!text.is_empty()).then_some(text)
                })
                .unwrap_or_default()
        };
        let description = Description {
            name: text("FileDescription"),
            publisher: text("CompanyName"),
        };
        (!description.name.is_empty() || !description.publisher.is_empty()).then_some(description)
    }
}

#[cfg(not(windows))]
pub fn describe(_path: &Path) -> Option<Description> {
    None
}

/// The startup folders of the user and of all users.
#[cfg(windows)]
pub fn folders() -> (Option<PathBuf>, Option<PathBuf>) {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_CommonStartup, FOLDERID_Startup, KF_FLAG_DEFAULT, SHGetKnownFolderPath};

    let find = |id: &windows::core::GUID| -> Option<PathBuf> {
        // SAFETY: the returned text is copied and then released as the function requires.
        unsafe {
            let text = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
            let path = text.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(text.0.cast()));
            path
        }
    };
    (find(&FOLDERID_Startup), find(&FOLDERID_CommonStartup))
}

#[cfg(not(windows))]
pub fn folders() -> (Option<PathBuf>, Option<PathBuf>) {
    (None, None)
}

/// The registry of this computer.
#[cfg(windows)]
pub struct WindowsRegistry;

#[cfg(windows)]
mod windows_registry {
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteTreeW,
        RegDeleteValueW, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    };
    use windows::core::{PCWSTR, PWSTR};

    use super::{Hive, Registry, Value, WindowsRegistry};

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn root(hive: Hive) -> HKEY {
        match hive {
            Hive::User => HKEY_CURRENT_USER,
            Hive::Machine => HKEY_LOCAL_MACHINE,
        }
    }

    /// Opens a key for reading, runs `with` on it and closes it again.
    fn read<T>(hive: Hive, key: &str, with: impl FnOnce(HKEY) -> T) -> Option<T> {
        let path = wide(key);
        let mut handle = HKEY::default();
        // SAFETY: the handle is only used while open and closed afterwards.
        unsafe {
            if RegOpenKeyExW(root(hive), PCWSTR(path.as_ptr()), None, KEY_READ, &mut handle) != ERROR_SUCCESS {
                return None;
            }
            let result = with(handle);
            let _ = RegCloseKey(handle);
            Some(result)
        }
    }

    impl Registry for WindowsRegistry {
        fn names(&self, hive: Hive, key: &str) -> Vec<String> {
            read(hive, key, |handle| {
                let mut names = Vec::new();
                for index in 0.. {
                    // A value name is at most 16,383 characters long.
                    let mut name = vec![0u16; 16_384];
                    let mut length = name.len() as u32;
                    // SAFETY: the buffer is passed with its length in characters.
                    let status = unsafe { RegEnumValueW(handle, index, Some(PWSTR(name.as_mut_ptr())), &mut length, None, None, None, None) };
                    if status != ERROR_SUCCESS {
                        break;
                    }
                    names.push(String::from_utf16_lossy(&name[..length as usize]));
                }
                names
            })
            .unwrap_or_default()
        }

        fn subkeys(&self, hive: Hive, key: &str) -> Result<Vec<String>, String> {
            let path = wide(key);
            let mut handle = HKEY::default();
            let mut names = Vec::new();
            // SAFETY: the handle is closed again; each buffer is passed with
            // its length in characters. A key name has at most 255.
            unsafe {
                let status = RegOpenKeyExW(root(hive), PCWSTR(path.as_ptr()), None, KEY_READ, &mut handle);
                if status == ERROR_FILE_NOT_FOUND {
                    return Ok(names);
                }
                if status != ERROR_SUCCESS {
                    return Err(format!("the key cannot be read ({})", status.0));
                }
                let mut end = ERROR_NO_MORE_ITEMS;
                for index in 0.. {
                    let mut name = [0u16; 256];
                    let mut length = name.len() as u32;
                    let status = RegEnumKeyExW(handle, index, Some(PWSTR(name.as_mut_ptr())), &mut length, None, None, None, None);
                    if status != ERROR_SUCCESS {
                        end = status;
                        break;
                    }
                    names.push(String::from_utf16_lossy(&name[..length as usize]));
                }
                let _ = RegCloseKey(handle);
                if end == ERROR_NO_MORE_ITEMS { Ok(names) } else { Err(format!("the key cannot be listed ({})", end.0)) }
            }
        }

        fn get(&self, hive: Hive, key: &str, name: &str) -> Result<Option<Value>, String> {
            let (path, value) = (wide(key), wide(name));
            let mut handle = HKEY::default();
            // SAFETY: the handle is closed again; the first query asks for
            // the size, the second fills a buffer of that size.
            unsafe {
                let status = RegOpenKeyExW(root(hive), PCWSTR(path.as_ptr()), None, KEY_READ, &mut handle);
                if status == ERROR_FILE_NOT_FOUND {
                    return Ok(None);
                }
                if status != ERROR_SUCCESS {
                    return Err(format!("the key cannot be read ({})", status.0));
                }
                let mut kind = REG_VALUE_TYPE(0);
                let mut size = 0u32;
                let mut data = Vec::new();
                let mut status = RegQueryValueExW(handle, PCWSTR(value.as_ptr()), None, Some(&mut kind), None, Some(&mut size));
                if status == ERROR_SUCCESS && size > 0 {
                    data = vec![0u8; size as usize];
                    status = RegQueryValueExW(handle, PCWSTR(value.as_ptr()), None, Some(&mut kind), Some(data.as_mut_ptr()), Some(&mut size));
                }
                let _ = RegCloseKey(handle);
                if status == ERROR_FILE_NOT_FOUND {
                    return Ok(None);
                }
                if status != ERROR_SUCCESS {
                    return Err(format!("the value cannot be read ({})", status.0));
                }
                data.truncate(size as usize);
                Ok(Some(if kind == REG_DWORD && data.len() == 4 {
                    Value::Number(u32::from_le_bytes([data[0], data[1], data[2], data[3]]))
                } else if kind == REG_BINARY {
                    Value::Binary(data)
                } else if kind == REG_SZ || kind == REG_EXPAND_SZ {
                    let units: Vec<u16> = data.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
                    let end = units.iter().position(|&unit| unit == 0).unwrap_or(units.len());
                    Value::Text(String::from_utf16_lossy(&units[..end]))
                } else {
                    Value::Other
                }))
            }
        }

        fn set_binary(&self, hive: Hive, key: &str, name: &str, data: &[u8]) -> Result<(), String> {
            let (path, value) = (wide(key), wide(name));
            let mut handle = HKEY::default();
            // SAFETY: the key is created or opened for setting values only and closed again.
            unsafe {
                let status = RegCreateKeyExW(root(hive), PCWSTR(path.as_ptr()), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut handle, None);
                if status != ERROR_SUCCESS {
                    return Err(format!("the key cannot be opened ({})", status.0));
                }
                let status = RegSetValueExW(handle, PCWSTR(value.as_ptr()), None, REG_BINARY, Some(data));
                let _ = RegCloseKey(handle);
                if status != ERROR_SUCCESS {
                    return Err(format!("the value cannot be written ({})", status.0));
                }
            }
            Ok(())
        }

        fn delete(&self, hive: Hive, key: &str, name: &str) -> Result<(), String> {
            let (path, value) = (wide(key), wide(name));
            let mut handle = HKEY::default();
            // SAFETY: as above.
            unsafe {
                let status = RegOpenKeyExW(root(hive), PCWSTR(path.as_ptr()), None, KEY_SET_VALUE, &mut handle);
                if status == ERROR_FILE_NOT_FOUND {
                    return Ok(());
                }
                if status != ERROR_SUCCESS {
                    return Err(format!("the key cannot be opened ({})", status.0));
                }
                let status = RegDeleteValueW(handle, PCWSTR(value.as_ptr()));
                let _ = RegCloseKey(handle);
                if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
                    return Err(format!("the value cannot be removed ({})", status.0));
                }
            }
            Ok(())
        }
    }

    impl WindowsRegistry {
        /// Writes a text value. Used by tests to register made-up programs
        /// below a key of their own; nothing else writes registrations.
        pub fn set_text(&self, hive: Hive, key: &str, name: &str, text: &str) -> Result<(), String> {
            let (path, value) = (wide(key), wide(name));
            let data: Vec<u8> = wide(text).iter().flat_map(|unit| unit.to_le_bytes()).collect();
            let mut handle = HKEY::default();
            // SAFETY: as in `set_binary`.
            unsafe {
                let status = RegCreateKeyExW(root(hive), PCWSTR(path.as_ptr()), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut handle, None);
                if status != ERROR_SUCCESS {
                    return Err(format!("the key cannot be opened ({})", status.0));
                }
                let status = RegSetValueExW(handle, PCWSTR(value.as_ptr()), None, REG_SZ, Some(&data));
                let _ = RegCloseKey(handle);
                if status != ERROR_SUCCESS {
                    return Err(format!("the value cannot be written ({})", status.0));
                }
            }
            Ok(())
        }

        /// Writes a 32-bit number. Used by tests, like [`WindowsRegistry::set_text`].
        pub fn set_number(&self, hive: Hive, key: &str, name: &str, number: u32) -> Result<(), String> {
            let (path, value) = (wide(key), wide(name));
            let mut handle = HKEY::default();
            // SAFETY: as in `set_binary`.
            unsafe {
                let status = RegCreateKeyExW(root(hive), PCWSTR(path.as_ptr()), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut handle, None);
                if status != ERROR_SUCCESS {
                    return Err(format!("the key cannot be opened ({})", status.0));
                }
                let status = RegSetValueExW(handle, PCWSTR(value.as_ptr()), None, REG_DWORD, Some(&number.to_le_bytes()));
                let _ = RegCloseKey(handle);
                if status != ERROR_SUCCESS {
                    return Err(format!("the value cannot be written ({})", status.0));
                }
            }
            Ok(())
        }

        /// Whether a key of the user hive exists.
        pub fn key_exists(&self, key: &str) -> bool {
            read(Hive::User, key, |_| ()).is_some()
        }

        /// Removes a key of the user hive with everything below it. Refuses
        /// anything but a key of this application, so that a mistake in a
        /// test cannot remove settings of Windows.
        pub fn remove_own_tree(&self, key: &str) -> Result<(), String> {
            // `Software`, the key of the application, and at least one
            // key below it: the key of the application itself is never
            // named here, and no part may be empty or point elsewhere.
            let parts: Vec<&str> = key.split('\\').collect();
            let own = parts.len() >= 3 && parts[0].eq_ignore_ascii_case("software") && parts[1].eq_ignore_ascii_case("playvasclear");
            if !own || parts.iter().any(|part| part.is_empty() || part.trim() != *part || part.contains(['.', '/', '\0'])) {
                return Err("not a key of this application".to_string());
            }
            let path = wide(key);
            // SAFETY: the path is a terminated wide string.
            let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr())) };
            if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
                return Err(format!("the key cannot be removed ({})", status.0));
            }
            // Parents that are empty now go as well, up to and including the
            // key of the application. A key that still has subkeys or
            // values refuses to be removed this way, which ends the walk.
            let mut parent = key;
            while let Some((upper, _)) = parent.rsplit_once('\\') {
                if !upper.to_lowercase().starts_with(r"software\playvasclear") {
                    break;
                }
                let upper_path = wide(upper);
                // SAFETY: the path is a terminated wide string. A key with
                // subkeys is not removed by this call.
                if !self.names(Hive::User, upper).is_empty() || unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(upper_path.as_ptr())) } != ERROR_SUCCESS {
                    break;
                }
                parent = upper;
            }
            Ok(())
        }
    }
}
