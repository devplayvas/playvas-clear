//! Installed programs, as Windows lists them.
//!
//! A program registers itself with a key below one of three `Uninstall`
//! keys: its name, publisher, size and the command that removes it. This
//! module reads those keys. It removes nothing itself; removing a program
//! means running the command the program registered for that purpose.

use std::path::{Path, PathBuf};

use crate::recommend;
use crate::startup::{self, Hive, Registry, Value};

/// Which of the three `Uninstall` keys a program is registered below.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Origin {
    /// For all users, 64-bit.
    Machine,
    /// For all users, 32-bit.
    Machine32,
    /// For the signed-in user only.
    User,
}

/// How a program is removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Uninstall {
    /// Installed with Windows Installer; removed by product code.
    Installer(String),
    /// A package of the NVIDIA installer, by the drive that is on and its name.
    Nvidia(char, &'static str),
    /// The command line the program registered.
    Command(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub origin: Origin,
    /// Name of its key, which identifies it within its origin.
    pub key: String,
    pub name: String,
    pub publisher: String,
    pub version: String,
    /// Year, month and day it was installed, if registered.
    pub installed: Option<(u16, u8, u8)>,
    /// Size in bytes as the program states it, if it does.
    pub size: Option<u64>,
    pub location: Option<PathBuf>,
    pub uninstall: Option<Uninstall>,
}

/// Why this application does not offer to remove a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    /// Something other programs or the hardware depend on: a runtime, a
    /// driver, a part of Windows.
    System,
    /// A security program.
    Security,
    /// It registered no way to remove it, or asks not to be removed.
    NoUninstaller,
    /// Its removal command is not a program of its own but a shell or
    /// script host; what that would do cannot be judged.
    Unclear,
}

/// The three keys; tests point this at a key of their own.
#[derive(Clone, Debug)]
pub struct Places {
    pub machine: (Hive, String),
    pub machine32: (Hive, String),
    pub user: (Hive, String),
}

impl Places {
    /// The locations Windows uses.
    pub fn windows() -> Places {
        Places {
            machine: (Hive::Machine, r"Software\Microsoft\Windows\CurrentVersion\Uninstall".to_string()),
            machine32: (Hive::Machine, r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall".to_string()),
            user: (Hive::User, r"Software\Microsoft\Windows\CurrentVersion\Uninstall".to_string()),
        }
    }

    /// The same layout below a key of the user hive, for tests.
    pub fn below(base: &str) -> Places {
        Places {
            machine: (Hive::User, format!(r"{base}\Machine")),
            machine32: (Hive::User, format!(r"{base}\Machine32")),
            user: (Hive::User, format!(r"{base}\User")),
        }
    }

    fn of(&self, origin: Origin) -> &(Hive, String) {
        match origin {
            Origin::Machine => &self.machine,
            Origin::Machine32 => &self.machine32,
            Origin::User => &self.user,
        }
    }
}

/// A product code of Windows Installer: `{8-4-4-4-12}` hexadecimal digits.
fn product_code(text: &str) -> Option<&str> {
    let start = text.find('{')?;
    let code = text.get(start..start + 38)?;
    let bytes = code.as_bytes();
    let shaped = bytes[37] == b'}'
        && bytes[1..37].iter().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => *byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        });
    shaped.then_some(code)
}

/// A date written as `YYYYMMDD`.
fn date(text: &str) -> Option<(u16, u8, u8)> {
    let text = text.trim();
    if text.len() != 8 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let (year, month, day) = (text[..4].parse().ok()?, text[4..6].parse().ok()?, text[6..].parse().ok()?);
    ((1980..=2200).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day)).then_some((year, month, day))
}

fn read(registry: &dyn Registry, origin: Origin, places: &Places, key: &str) -> Option<Program> {
    let (hive, base) = places.of(origin);
    let path = format!(r"{base}\{key}");
    // What decides whether the program may be removed has to be readable and
    // of the expected form; otherwise it counts as "may not".
    let unreadable = std::cell::Cell::new(false);
    let text = |name: &str| match registry.get(*hive, &path, name) {
        Ok(None) => String::new(),
        Ok(Some(Value::Text(text))) => text.trim().to_string(),
        _ => {
            unreadable.set(true);
            String::new()
        }
    };
    let number = |name: &str| match registry.get(*hive, &path, name) {
        Ok(None) => None,
        Ok(Some(Value::Number(number))) => Some(number),
        _ => {
            unreadable.set(true);
            None
        }
    };

    let name = match registry.get(*hive, &path, "DisplayName") {
        Ok(Some(Value::Text(text))) => text.trim().to_string(),
        Ok(_) => return None,
        // Shown under the name of its key rather than left out.
        Err(_) => {
            unreadable.set(true);
            key.to_string()
        }
    };
    // What Windows itself leaves out of its list: unnamed entries, parts of
    // the system, updates of another entry.
    if name.is_empty() || number("SystemComponent") == Some(1) || !text("ParentKeyName").is_empty() {
        return None;
    }
    if matches!(text("ReleaseType").to_lowercase().as_str(), "security update" | "update rollup" | "hotfix" | "update") {
        return None;
    }

    let (publisher, command) = (text("Publisher"), text("UninstallString"));
    let installer = number("WindowsInstaller") == Some(1);
    let kept = number("NoRemove").is_some_and(|number| number != 0);
    let location = text("InstallLocation");
    let own_code = product_code(key).is_some_and(|code| code.len() == key.len());
    let uninstall = if unreadable.get() || kept {
        None
    } else if own_code && (installer || installer_code(&command).is_some_and(|code| code.eq_ignore_ascii_case(key))) {
        // Registered with `/I`, which would open the installer to change
        // the program; removal goes by the product code. Only its own: what
        // another code stands for is not judged here.
        Some(Uninstall::Installer(key.to_string()))
    } else if let Some(code) = twin(registry, *hive, base, origin, &name, &publisher, &command) {
        Some(Uninstall::Installer(code))
    } else if let Some((drive, package)) = nvidia(&command).filter(|(_, package)| origin == Origin::Machine && key.eq_ignore_ascii_case(&format!("{NVIDIA_KEY}_{package}"))) {
        Some(Uninstall::Nvidia(drive, package))
    } else {
        (!command.is_empty()).then_some(Uninstall::Command(command))
    };
    let optional = |name: &str| registry.get(*hive, &path, name).ok().flatten();
    Some(Program {
        origin,
        key: key.to_string(),
        name,
        publisher,
        version: match optional("DisplayVersion") {
            Some(Value::Text(text)) => text.trim().to_string(),
            _ => String::new(),
        },
        installed: match optional("InstallDate") {
            Some(Value::Text(text)) => date(&text),
            _ => None,
        },
        // Registered in kilobytes.
        size: match optional("EstimatedSize") {
            Some(Value::Number(kilobytes)) if kilobytes > 0 => Some(u64::from(kilobytes) * 1024),
            _ => None,
        },
        location: (!location.is_empty()).then(|| PathBuf::from(location.trim_matches('"'))),
        uninstall,
    })
}

/// The product code a program of all users is really removed by, if it
/// registered itself a second time beside Windows Installer: `msiexec` with
/// that code and settings, and an entry under the code with the same name
/// and publisher. What is judged and shown is then the same product.
fn twin(registry: &dyn Registry, hive: Hive, base: &str, origin: Origin, name: &str, publisher: &str, command: &str) -> Option<String> {
    let (call, settings) = command.split_once('}')?;
    let call = format!("{call}}}");
    let code = installer_code(&call)?;
    let plain_settings = settings.split_whitespace().all(|setting| setting.split_once('=').is_some_and(|(name, value)| !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_uppercase() || byte == b'_') && value.len() == 1 && value.as_bytes()[0].is_ascii_digit()));
    if origin == Origin::User || !plain_settings {
        return None;
    }
    let path = format!(r"{base}\{code}");
    let same = |value: &str, text: &str| matches!(registry.get(hive, &path, value), Ok(Some(Value::Text(found))) if found.trim() == text);
    let installer = matches!(registry.get(hive, &path, "WindowsInstaller"), Ok(Some(Value::Number(1))));
    let may = matches!(registry.get(hive, &path, "NoRemove"), Ok(None | Some(Value::Number(0))));
    let of_its_own = ["ParentKeyName", "ReleaseType"].iter().all(|value| matches!(registry.get(hive, &path, value), Ok(None)));
    (installer && may && of_its_own && !publisher.is_empty() && same("DisplayName", name) && same("Publisher", publisher)).then(|| code.to_string())
}

/// What the keys of the NVIDIA installer begin with.
const NVIDIA_KEY: &str = "{B2FE1952-0186-46C3-BAEC-A80AA35AC5B8}";

/// Packages of the NVIDIA installer that are programs. Drivers are not among them.
const NVIDIA_PACKAGES: [&str; 3] = ["Display.NvApp", "NVIDIABroadcast", "FrameViewSdk"];

fn nvidia_library(drive: char) -> String {
    format!(r"{drive}:\Program Files\NVIDIA Corporation\Installer2\InstallerCore\NVI2.DLL")
}

/// The drive and package of a command that has `rundll32` call the NVIDIA
/// installer, in exactly the form that installer registers.
fn nvidia(command: &str) -> Option<(char, &'static str)> {
    let drive = command.strip_prefix('"')?.chars().next().filter(char::is_ascii_alphabetic)?;
    let library = command.split('"').nth(3)?.chars().next().filter(char::is_ascii_alphabetic)?;
    NVIDIA_PACKAGES.into_iter().find_map(|package| {
        let expected = format!(r#""{drive}:\Windows\SysWOW64\RunDll32.EXE" "{}",UninstallPackage {package}"#, nvidia_library(library));
        command.eq_ignore_ascii_case(&expected).then_some((library, package))
    })
}

/// The product code of a command that is `msiexec`, `/i` or `/x` and one
/// code, and nothing else.
fn installer_code(command: &str) -> Option<&str> {
    let (program, rest) = command.split_once(|letter: char| letter == '/' || letter.is_whitespace())?;
    if !program.eq_ignore_ascii_case("msiexec") && !program.eq_ignore_ascii_case("msiexec.exe") {
        return None;
    }
    let rest = rest.trim().trim_start_matches('/');
    let code = rest.strip_prefix(['i', 'I', 'x', 'X'])?.trim();
    product_code(code).filter(|found| found.len() == code.len())
}

/// The installed programs, sorted by name. An error if one of the three
/// keys cannot be read: a list with programs missing looks complete.
pub fn list(registry: &dyn Registry, places: &Places) -> Result<Vec<Program>, String> {
    let mut programs = Vec::new();
    for origin in [Origin::Machine, Origin::Machine32, Origin::User] {
        let (hive, base) = places.of(origin);
        for key in registry.subkeys(*hive, base)? {
            // A key name that could lead elsewhere is not followed.
            if !key.is_empty() && !key.contains(['\\', '\0']) {
                programs.extend(read(registry, origin, places, &key));
            }
        }
    }
    programs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.key.cmp(&b.key)));
    Ok(programs)
}

/// The program with the given origin and key, as it is registered now.
pub fn find(registry: &dyn Registry, places: &Places, origin: Origin, key: &str) -> Option<Program> {
    let (hive, base) = places.of(origin);
    registry.subkeys(*hive, base).ok()?.iter().any(|other| other == key).then(|| read(registry, origin, places, key)).flatten()
}

/// Whether a program is no longer registered. What cannot be read is an
/// error, never "gone".
pub fn is_gone(registry: &dyn Registry, places: &Places, origin: Origin, key: &str) -> Result<bool, String> {
    let (hive, base) = places.of(origin);
    Ok(registry.get(*hive, &format!(r"{base}\{key}"), "DisplayName")?.is_none())
}

/// Marks of what other programs or the hardware depend on. One word has to
/// begin a word of the name; several words have to occur in it.
const SYSTEM_MARKS: [&str; 22] = [
    "vulkan",
    "windows subsystem",
    "amd software",
    "pc health check",
    "level zero",
    "update health tools",
    "compatibility fix database",
    "redistributable",
    "드라이버",
    "runtime",
    "shared framework",
    "visual c++",
    "webview2",
    "driver",
    "chipset",
    "firmware",
    "management engine",
    "windows sdk",
    "directx",
    "physx",
    "targeting pack",
    "windows software development kit",
];

/// Programs that run something else: a removal command that starts one of
/// these is not judged and not run. Those of Windows itself are refused by
/// their location already; these also exist elsewhere.
const HOSTS: [&str; 43] = [
    "pwsh-preview", "git-bash", "git-cmd",
    "cmd", "powershell", "pwsh", "wscript", "cscript", "mshta", "rundll32", "regsvr32", "explorer", "msiexec", "reg", "conhost", "bash", "sh", "zsh", "wsl", "java", "javaw", "javaws", "jre", "node", "deno", "bun", "dotnet", "py", "pyw", "perl", "wperl", "ruby", "rubyw", "php", "wish", "tclsh", "autohotkey", "autoit3", "msbuild", "winget", "installutil", "forfiles", "curl",
];

/// What is run to remove a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    /// Full path of an `.exe` on a local drive.
    pub file: String,
    /// Everything after the program, exactly as registered.
    pub arguments: String,
}

impl Launch {
    /// The command line, as it is shown before it is run.
    pub fn shown(&self) -> String {
        format!("\"{}\" {}", self.file, self.arguments).trim_end().to_string()
    }
}

/// `C:\a\..\b` as `C:\b`. `None` unless it is a full path on a drive.
pub(crate) fn plain(path: &str) -> Option<String> {
    let path = path.replace('/', "\\");
    let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
    let bytes = path.as_bytes();
    if !(bytes.len() > 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\') || path[2..].contains([':', '"', '*', '?', '<', '>', '|', '\0']) {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in path[3..].split('\\') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part if part.ends_with(['.', ' ']) => return None,
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| format!(r"{}\{}", &path[..2], parts.join("\\")))
}

/// Whether a file may be run as an uninstaller: an `.exe` outside of the
/// Windows directory that does not run something else.
fn runnable(file: &str, variable: &dyn Fn(&str) -> Option<String>) -> bool {
    let path = startup::folded(file);
    let name = path.rsplit('\\').next().unwrap_or_default();
    let windows = path.get(2..).is_some_and(|rest| rest.starts_with(r"\windows\"))
        || variable("SystemRoot").and_then(|root| plain(&root)).is_some_and(|root| path.starts_with(&format!(r"{}\", startup::folded(&root))));
    name.ends_with(".exe") && !windows && !is_host(name)
}

/// Characters that make a command look different from what it is: control
/// characters, and those that are invisible or turn the direction of text.
fn deceptive(letter: char) -> bool {
    letter.is_control() || matches!(letter, '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}')
}

/// What removing the program would run, or why that is not known.
fn launch_of(uninstall: &Uninstall, variable: &dyn Fn(&str) -> Option<String>) -> Option<Launch> {
    // Without knowing where Windows is, nothing can be kept away from it.
    let windows = plain(&variable("SystemRoot")?)?;
    match uninstall {
        Uninstall::Installer(code) => Some(Launch {
            file: format!(r"{windows}\System32\msiexec.exe"),
            arguments: format!("/x {code}"),
        }),
        Uninstall::Nvidia(drive, package) => Some(Launch {
            file: format!(r"{windows}\SysWOW64\rundll32.exe"),
            arguments: format!(r#""{}",UninstallPackage {package}"#, nvidia_library(*drive)),
        }),
        Uninstall::Command(command) => {
            let expanded = startup::expand(command.trim(), variable);
            let (file, arguments) = match expanded.strip_prefix('"') {
                Some(rest) => rest.split_once('"')?,
                None => expanded.split_at(startup::program_end(&expanded)?),
            };
            let file = plain(file.trim())?;
            (!expanded.chars().any(deceptive) && runnable(&file, variable)).then(|| Launch {
                file,
                arguments: arguments.trim().to_string(),
            })
        }
    }
}

/// Whether a file of this name runs something else.
pub(crate) fn is_host(name: &str) -> bool {
    let name = name.to_lowercase();
    let stem = name.strip_suffix(".exe").unwrap_or(&name);
    stem.starts_with("python") || stem.starts_with("autohotkey") || HOSTS.contains(&stem)
}

fn is_system(name: &str, publisher: &str) -> bool {
    let name = name.to_lowercase();
    // Parts of Windows itself, and Korean names, whose words are not always
    // set apart.
    if name.contains("드라이버") || (name.starts_with("windows ") && publisher.to_lowercase().starts_with("microsoft")) {
        return true;
    }
    // `.NET` standing alone, not the end of another name (`Battle.net`).
    if name.starts_with(".net") || name.contains(" .net") || name.contains("asp.net") {
        return true;
    }
    // An update of Windows, named by its article number.
    if name.split("(kb").skip(1).any(|rest| rest.starts_with(|letter: char| letter.is_ascii_digit())) {
        return true;
    }
    SYSTEM_MARKS.iter().any(|mark| {
        if mark.contains(' ') {
            name.contains(mark)
        } else {
            name.split(|letter: char| !letter.is_alphanumeric()).any(|word| word.starts_with(mark))
        }
    })
}

/// Programs known to keep what people write, receive or save themselves.
/// One of these has to be a word of the name.
const PERSONAL_WORDS: [&str; 124] = [
    // Conversations and saved connections.
    "copilot", "heidisql", "dbeaver", "filezilla", "putty", "postman",
    // Messengers.
    "kakaotalk", "telegram", "whatsapp", "signal", "discord", "slack", "skype", "line", "wechat", "viber", "zalo", "teams", "zoom", "element", "nateon",
    // Mail.
    "outlook", "thunderbird", "mailbird", "mailspring", "foxmail", "becky",
    // Browsers: bookmarks, passwords, sign-ins.
    "chrome", "chromium", "brave", "edge", "firefox", "opera", "vivaldi", "whale", "waterfox", "librewolf", "browser",
    // Passwords and certificates.
    "1password", "bitwarden", "keepass", "keepassxc", "dashlane", "lastpass", "authy", "kleopatra", "gpg4win",
    // Notes, diaries and calendars.
    "evernote", "notion", "obsidian", "onenote", "joplin", "logseq", "anki",
    // Synchronization and backups of phones.
    "onedrive", "dropbox", "megasync", "icloud", "itunes", "nextcloud", "syncthing", "mybox", "smartswitch",
    // Games and their saves, kept below the program.
    "steam", "blizzard", "launcher", "minecraft", "riot", "ldplayer", "bluestacks", "noxplayer", "memu",
    // Virtual machines, containers and databases.
    "virtualbox", "vmware", "docker", "mariadb", "mysql", "postgresql", "mongodb",
    // Wallets.
    "wallet", "electrum", "exodus", "ledger",
    "mail", "password", "passwords", "messenger", "chat", "webex", "kakaowork", "jandi", "qq", "weixin", "dingtalk", "lark", "feishu", "threema", "wire", "pidgin", "trillian", "mattermost", "zulip", "beeper", "franz", "ferdium", "session", "caprine", "postbox", "betterbird", "seamonkey", "spark", "arc", "maxthon", "yandex", "comet", "floorp", "zen", "thorium", "duckduckgo", "alpass", "nordpass", "roboform", "enpass", "keeper",
];

/// The same for names of several words and Korean names, whose words are
/// not always set apart: one of these has to occur in the name.
const PERSONAL_PARTS: [&str; 69] = [
    "polaris office", "libreoffice", "한컴오피스", "visual studio code",
    "microsoft 365", "microsoft office", "google drive", "smart switch", "messenger", "battle.net", "backup", "synology drive", "sticky notes", "epic games", "ea app", "ubisoft connect", "gog galaxy", "카카오톡", "라인", "네이트온", "텔레그램", "디스코드", "메신저", "메일", "웨일", "브라우저", "아웃룩", "인증서", "비밀번호", "메모", "일기", "노트", "캘린더", "달력", "마이박스", "드롭박스", "원드라이브", "클라우드", "백업", "가계부", "지갑", "스마트스위치", "앱플레이어",
    "naver works", "rocket.chat", "em client", "the bat", "windows live", "pale moon", "proton pass", "password safe", "ente auth", "카카오", "잔디", "네이버웍스", "微信", "알패스", "크롬", "파이어폭스", "엣지", "왓츠앱", "시그널", "슬랙", "스카이프", "줌", "팀즈", "위챗", "한글과컴퓨터", "한글 20",
];

/// Whether the program is of a kind that keeps personal data, which its
/// uninstaller may remove as well. Other programs may do so too: this cannot
/// be told from a registration, so a `false` promises nothing.
pub fn keeps_personal_data(program: &Program, variable: &dyn Fn(&str) -> Option<String>) -> bool {
    // The name may be translated; the folder of the program and the program
    // that removes it are not.
    let location = location_of(program, variable).map(|path| telling_folder(&path.to_string_lossy()));
    let launch = program.uninstall.as_ref().and_then(|uninstall| launch_of(uninstall, variable)).map(|launch| startup::folded(&launch.file));
    let (folder, file) = launch.as_deref().and_then(|file| file.rsplit_once('\\')).unwrap_or_default();
    let texts = [program.name.to_lowercase(), location.unwrap_or_default(), telling_folder(folder), file.to_string()];
    texts.iter().any(|text| {
        PERSONAL_PARTS.iter().any(|part| text.contains(part))
            || text.split(|letter: char| !letter.is_alphanumeric()).any(|word| {
                PERSONAL_WORDS.iter().any(|mark| {
                    // Short marks begin too many other words; only a number may follow them.
                    word.strip_prefix(mark).is_some_and(|rest| mark.len() >= 5 || rest.chars().all(|letter| letter.is_ascii_digit()))
                })
            })
    })
}

/// The folder of a path that tells what is in it: the last one, or the one
/// above if that is of a kind every program has.
fn telling_folder(path: &str) -> String {
    let path = startup::folded(path);
    let parts: Vec<&str> = path.split('\\').map(str::trim).filter(|part| !part.is_empty() && *part != ".").collect();
    let common = |part: &str| matches!(part, "application" | "app" | "bin" | "installer" | "uninstall" | "uninstaller" | "program" | "current" | "x64" | "x86") || part.starts_with(|letter: char| letter.is_ascii_digit() && part.contains('.'));
    parts.iter().rev().find(|part| !common(part)).map(|part| (*part).to_string()).unwrap_or_default()
}

/// Where the program is installed, with `%NAME%` expanded.
pub fn location_of(program: &Program, variable: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    program.location.as_deref().map(|path| PathBuf::from(startup::expand(&path.to_string_lossy(), variable)))
}

/// Why this application does not offer to remove a program, if it does not.
/// `variable` resolves `%NAME%` in the removal command.
pub fn lock_of(program: &Program, variable: &dyn Fn(&str) -> Option<String>) -> Option<Lock> {
    if is_system(&program.name, &program.publisher) {
        return Some(Lock::System);
    }
    let location = location_of(program, variable);
    // A listed banking helper is not locked for being one; what protects the
    // computer is, whatever it is called.
    let listed = recommend::item_of(program).is_some();
    let security = |name: &str, path: Option<&Path>| if listed { startup::is_protection(name, path) } else { startup::is_security(name, path) };
    if security(&program.name, location.as_deref()) || security(&program.publisher, None) {
        return Some(Lock::Security);
    }
    // Removing this application while it runs is left to Windows.
    let Some(uninstall) = program.uninstall.as_ref().filter(|_| !program.name.eq_ignore_ascii_case("PlayvasClear")) else {
        return Some(Lock::NoUninstaller);
    };
    let Some(launch) = launch_of(uninstall, variable) else {
        return Some(Lock::Unclear);
    };
    security("", Some(Path::new(&launch.file))).then_some(Lock::Security)
}

/// What removing the program runs. Refuses a locked program.
pub fn launch(program: &Program, variable: &dyn Fn(&str) -> Option<String>) -> Result<Launch, Lock> {
    match lock_of(program, variable) {
        Some(lock) => Err(lock),
        None => program.uninstall.as_ref().and_then(|uninstall| launch_of(uninstall, variable)).ok_or(Lock::Unclear),
    }
}

/// Why an uninstaller was not started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotStarted {
    /// The file is not there, or really is another one.
    File,
    /// The user declined the request for administrator rights.
    Declined,
    Failed(String),
}

/// An uninstaller that was started. Many hand the work to another process,
/// so its end does not say that it is done.
#[derive(Debug, Default)]
pub struct Started(#[cfg(windows)] Option<isize>);

#[cfg(windows)]
impl Started {
    fn handle(&self) -> Option<windows::Win32::Foundation::HANDLE> {
        self.0.map(|handle| windows::Win32::Foundation::HANDLE(handle as *mut _))
    }

    pub fn is_running(&self) -> bool {
        // SAFETY: the handle is open as long as this value exists.
        self.handle().is_some_and(|handle| unsafe { windows::Win32::System::Threading::WaitForSingleObject(handle, 0) } == windows::Win32::Foundation::WAIT_TIMEOUT)
    }
}

#[cfg(windows)]
impl Drop for Started {
    fn drop(&mut self) {
        if let Some(handle) = self.handle() {
            // SAFETY: the handle is owned by this value.
            let _ = unsafe { windows::Win32::Foundation::CloseHandle(handle) };
        }
    }
}

#[cfg(not(windows))]
impl Started {
    pub fn is_running(&self) -> bool {
        false
    }
}

/// Starts an uninstaller and returns without waiting for it. `windows` says
/// that a program of Windows does the removal, `listed` says
/// that the program is one of [`recommend`].
#[cfg(windows)]
pub fn start(launch: &Launch, windows: bool, listed: bool, variable: &dyn Fn(&str) -> Option<String>) -> Result<Started, NotStarted> {
    use windows::Win32::Foundation::{ERROR_CANCELLED, GetLastError};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::System::SystemInformation::{GetSystemDirectoryW, GetSystemWow64DirectoryW};
    use windows::Win32::UI::Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::core::PCWSTR;

    // Judged again where links and short names really lead, and run there:
    // a link that changes in the meantime changes nothing.
    let real = std::fs::canonicalize(&launch.file).map_err(|_| NotStarted::File)?;
    let file = plain(&real.to_string_lossy()).ok_or(NotStarted::File)?;
    let allowed = if windows {
        // A program of Windows, where Windows itself says it is, and only
        // with what is made here.
        let mut buffer = [0u16; 260];
        // SAFETY: the buffer is passed with its length.
        let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
        let system = String::from_utf16_lossy(&buffer[..length.min(buffer.len())]);
        // SAFETY: as above.
        let length = unsafe { GetSystemWow64DirectoryW(Some(&mut buffer)) } as usize;
        let system32 = String::from_utf16_lossy(&buffer[..length.min(buffer.len())]);
        let is = |directory: &str, name: &str| !directory.is_empty() && startup::folded(&file) == startup::folded(&format!(r"{directory}\{name}"));
        if is(&system, "msiexec.exe") {
            launch.arguments.strip_prefix("/x ").and_then(product_code).is_some_and(|code| launch.arguments.len() == code.len() + 3)
        } else if is(&system32, "rundll32.exe") {
            // The library is run as much as the program is: no link may lead
            // elsewhere from its place.
            NVIDIA_PACKAGES.iter().any(|package| {
                launch.arguments.strip_prefix('"').and_then(|rest| rest.chars().next()).is_some_and(|drive| {
                    let library = nvidia_library(drive);
                    launch.arguments == format!(r#""{library}",UninstallPackage {package}"#) && std::fs::canonicalize(&library).ok().and_then(|real| plain(&real.to_string_lossy())).is_some_and(|real| startup::folded(&real) == startup::folded(&library))
                })
            })
        } else {
            false
        }
    } else {
        runnable(&file, variable) && !(startup::is_protection("", Some(Path::new(&file))) || (!listed && startup::is_security("", Some(Path::new(&file)))))
    };
    if !real.is_file() || !allowed {
        return Err(NotStarted::File);
    }
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let directory = file.rsplit_once('\\').map_or("", |(directory, _)| directory);
    let directory = if directory.ends_with(':') { format!(r"{directory}\") } else { directory.to_string() };
    let (file, arguments, directory) = (wide(&file), wide(&launch.arguments), wide(&directory));
    // A thread of its own, so that its COM mode does not depend on the caller.
    std::thread::spawn(move || {
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI | SEE_MASK_NOCLOSEPROCESS,
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(arguments.as_ptr()),
            lpDirectory: PCWSTR(directory.as_ptr()),
            nShow: 1,
            ..Default::default()
        };
        // SAFETY: the strings are terminated and outlive the call; COM is
        // left again if it was entered.
        unsafe {
            let entered = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let result = match ShellExecuteExW(&mut info) {
                Ok(()) => Ok(Started((!info.hProcess.is_invalid()).then_some(info.hProcess.0 as isize))),
                Err(_) if GetLastError() == ERROR_CANCELLED => Err(NotStarted::Declined),
                Err(err) if err.code() == ERROR_CANCELLED.to_hresult() => Err(NotStarted::Declined),
                Err(err) => Err(NotStarted::Failed(err.message())),
            };
            if entered {
                CoUninitialize();
            }
            result
        }
    })
    .join()
    .unwrap_or_else(|_| Err(NotStarted::Failed("the start ended unexpectedly".to_string())))
}

#[cfg(not(windows))]
pub fn start(_: &Launch, _: bool, _: bool, _: &dyn Fn(&str) -> Option<String>) -> Result<Started, NotStarted> {
    Err(NotStarted::Failed("not available".to_string()))
}
