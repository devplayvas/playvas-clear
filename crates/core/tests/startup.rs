//! The real startup settings of the computer are never written by these
//! tests. Records are written to a registry made up in memory and, on
//! Windows, to a key of this application that the test creates and removes.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use playvas_clear_core::startup::{self, Entry, Hive, Key, Lock, Places, Refusal, Registry, Scope, Source, State, Value};

#[derive(Default)]
struct Memory {
    values: RefCell<BTreeMap<(Hive, String, String), Value>>,
    /// Keys that refuse to be written, as the machine hive does without elevation.
    read_only: Vec<String>,
    /// Number of reads of records that still succeed; after that they fail.
    readable: std::cell::Cell<Option<usize>>,
}

impl Memory {
    fn text(&self, place: &(Hive, String), name: &str, text: &str) {
        self.values.borrow_mut().insert((place.0, place.1.clone(), name.to_string()), Value::Text(text.to_string()));
    }

    fn record(&self, place: &(Hive, String), part: &str, name: &str, bytes: &[u8]) {
        self.values.borrow_mut().insert((place.0, format!(r"{}\{part}", place.1), name.to_string()), Value::Binary(bytes.to_vec()));
    }

    fn bytes(&self, place: &(Hive, String), part: &str, name: &str) -> Option<Vec<u8>> {
        match self.values.borrow().get(&(place.0, format!(r"{}\{part}", place.1), name.to_string())) {
            Some(Value::Binary(bytes)) => Some(bytes.clone()),
            _ => None,
        }
    }
}

impl Registry for Memory {
    fn names(&self, hive: Hive, key: &str) -> Vec<String> {
        self.values.borrow().keys().filter(|(of, path, _)| *of == hive && path == key).map(|(_, _, name)| name.clone()).collect()
    }

    fn subkeys(&self, _: Hive, _: &str) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }

    fn get(&self, hive: Hive, key: &str, name: &str) -> Result<Option<Value>, String> {
        if key.contains("StartupApproved") {
            if let Some(left) = self.readable.get() {
                if left == 0 {
                    return Err("access denied".to_string());
                }
                self.readable.set(Some(left - 1));
            }
        }
        Ok(self.values.borrow().get(&(hive, key.to_string(), name.to_string())).cloned())
    }

    fn set_binary(&self, hive: Hive, key: &str, name: &str, data: &[u8]) -> Result<(), String> {
        if self.read_only.iter().any(|locked| key.starts_with(locked.as_str())) {
            return Err("access denied".to_string());
        }
        self.values.borrow_mut().insert((hive, key.to_string(), name.to_string()), Value::Binary(data.to_vec()));
        Ok(())
    }

    fn delete(&self, hive: Hive, key: &str, name: &str) -> Result<(), String> {
        self.values.borrow_mut().remove(&(hive, key.to_string(), name.to_string()));
        Ok(())
    }
}

const ON: [u8; 12] = [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const ON_OTHER: [u8; 12] = [6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const OFF: [u8; 12] = [3, 0, 0, 0, 0x7D, 0x19, 0xE5, 0x65, 0x46, 0xE1, 0xDC, 0x01];

/// The variables of a made-up computer.
fn variable(name: &str) -> Option<String> {
    match name.to_lowercase().as_str() {
        "windir" | "systemroot" => Some(r"C:\Windows".to_string()),
        "programfiles" => Some(r"C:\Program Files".to_string()),
        _ => None,
    }
}

fn user(name: &str) -> Key {
    Key { scope: Scope::User, source: Source::Run, name: name.to_string() }
}

fn find<'a>(entries: &'a [Entry], name: &str) -> &'a Entry {
    entries.iter().find(|entry| entry.key.name == name).unwrap_or_else(|| panic!("{name} is not listed"))
}

/// A registry with the kinds of entries found on a real computer.
fn sample() -> (Memory, Places) {
    let places = Places::windows(None, None);
    let memory = Memory::default();
    memory.text(&places.user_run, "KakaoTalk", r#""C:\Program Files\Kakao\KakaoTalk\KakaoTalk.exe" -bystartup"#);
    memory.record(&places.user_approved, "Run", "KakaoTalk", &ON);
    memory.text(&places.user_run, "Teams", r#""C:\Users\me\AppData\Local\Microsoft\WindowsApps\ms-teams.exe" msteams:system-initiated"#);
    memory.record(&places.user_approved, "Run", "Teams", &OFF);
    // Registered without a record: it starts.
    memory.text(&places.user_run, "OP.GG", r#""C:\Users\me\AppData\Local\Programs\OP.GG\OP.GG.exe""#);
    // A name that ends in a space, as one program registers itself.
    memory.text(&places.user_run, "NVIDIA Broadcast ", r#"C:\Program Files\NVIDIA Corporation\NVIDIA Broadcast\NVIDIA Broadcast.exe --process-start-args "--launch-hidden""#);
    memory.record(&places.user_approved, "Run", "NVIDIA Broadcast ", &OFF);
    // A record without a registration is not an entry.
    memory.record(&places.user_approved, "Run", "DskManager", &OFF);
    memory.text(&places.machine_run, "SecurityHealth", r"C:\WINDOWS\system32\SecurityHealthSystray.exe");
    memory.record(&places.machine_approved, "Run", "SecurityHealth", &ON_OTHER);
    memory.text(&places.machine_run32, "AnySign4PC", r#""C:\Program Files (x86)\SoftForum\XecureWeb\AnySign\dll\AnySign4PC.exe" "port=10530""#);
    memory.record(&places.machine_approved, "Run32", "AnySign4PC", &ON);
    (memory, places)
}

#[test]
fn records_are_read_as_task_manager_writes_them() {
    assert_eq!(startup::state_of(None), State::Enabled);
    assert_eq!(startup::state_of(Some(&ON)), State::Enabled);
    assert_eq!(startup::state_of(Some(&ON_OTHER)), State::Enabled);
    assert_eq!(startup::state_of(Some(&OFF)), State::Disabled);
    // Forms that were never seen are reported, not interpreted.
    assert_eq!(startup::state_of(Some(&[2, 0, 0, 0])), State::Unknown { looks_enabled: true });
    assert_eq!(startup::state_of(Some(&[7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])), State::Unknown { looks_enabled: false });
    assert_eq!(startup::state_of(Some(&[])), State::Unknown { looks_enabled: true });
    assert!(startup::state_of(Some(&ON_OTHER)).is_enabled());
    assert!(!startup::state_of(Some(&OFF)).is_enabled());
}

#[test]
fn the_program_is_taken_from_the_command_line() {
    let target = |command: &str| startup::target_of(command, &variable).map(|path| path.to_string_lossy().into_owned());
    assert_eq!(target(r#""C:\Program Files\Kakao\KakaoTalk\KakaoTalk.exe" -bystartup"#).as_deref(), Some(r"C:\Program Files\Kakao\KakaoTalk\KakaoTalk.exe"));
    assert_eq!(target(r"C:\Riot Games\Riot Client\RiotClientServices.exe --launch-background-mode").as_deref(), Some(r"C:\Riot Games\Riot Client\RiotClientServices.exe"));
    assert_eq!(
        target(r#"C:\Program Files\NVIDIA Corporation\NVIDIA Broadcast\NVIDIA Broadcast.exe --process-start-args "--launch-hidden""#).as_deref(),
        Some(r"C:\Program Files\NVIDIA Corporation\NVIDIA Broadcast\NVIDIA Broadcast.exe")
    );
    assert_eq!(target(r"C:\Program Files\Surfshark\Surfshark.exe ").as_deref(), Some(r"C:\Program Files\Surfshark\Surfshark.exe"));
    assert_eq!(target(r"C:\Tools\App.EXE /tray").as_deref(), Some(r"C:\Tools\App.EXE"));
    // ".exe" inside a longer word does not end the path.
    assert_eq!(target(r"C:\Tools\my.exefiles\run.exe -x").as_deref(), Some(r"C:\Tools\my.exefiles\run.exe"));
    assert_eq!(target("  "), None);
    assert_eq!(target(r#""""#), None);
    assert_eq!(target(r#""C:\Tools\never closed.exe"#), None);
    // Variables are resolved; one that is not known stays as written.
    assert_eq!(target(r"%windir%\system32\ctfmon.exe").as_deref(), Some(r"C:\Windows\system32\ctfmon.exe"));
    assert_eq!(target(r"%ProgramFiles%\App\app.exe -x").as_deref(), Some(r"C:\Program Files\App\app.exe"));
    assert_eq!(target(r"%NoSuchVariable%\app.exe").as_deref(), Some(r"%NoSuchVariable%\app.exe"));
    assert_eq!(target(r"100% sure.exe").as_deref(), Some("100% sure.exe"));
    // Other things Windows starts directly.
    assert_eq!(target(r"C:\Program Files\App\run.bat /min").as_deref(), Some(r"C:\Program Files\App\run.bat"));
    assert_eq!(target(r"C:\Users\me\tool.vbs").as_deref(), Some(r"C:\Users\me\tool.vbs"));
    assert_eq!(target(r"\\?\C:\Tools\a.exe /x").as_deref(), Some(r"C:\Tools\a.exe"));
    assert_eq!(target("ctfmon.exe").as_deref(), Some("ctfmon.exe"));
    assert_eq!(target(r"C:\Tools\run").as_deref(), Some(r"C:\Tools\run"));
    // Where the program ends cannot be told: no answer rather than a wrong one.
    assert_eq!(target(r"C:\Program Files\Java\bin\javaw -jar app.jar"), None);
    assert_eq!(target(r"rundll32 shell32.dll,Control_RunDLL"), None);
    assert_eq!(target(r"msiexec /i product"), None);
    // Letters whose lower case has another length must not shift anything.
    assert_eq!(target("C:\\\u{130}\u{130}\\a.exe \u{ac00}").as_deref(), Some("C:\\\u{130}\u{130}\\a.exe"));
    assert_eq!(target("C:\\\u{212a}\\a.exe /x").as_deref(), Some("C:\\\u{212a}\\a.exe"));
}

#[test]
fn entries_are_listed_with_their_state() {
    let (memory, places) = sample();
    let entries = startup::list(&memory, &places, &variable);

    assert_eq!(entries.len(), 6);
    assert_eq!(find(&entries, "KakaoTalk").state, State::Enabled);
    assert_eq!(find(&entries, "Teams").state, State::Disabled);
    assert_eq!(find(&entries, "OP.GG").state, State::Enabled);
    assert_eq!(find(&entries, "NVIDIA Broadcast ").state, State::Disabled);
    assert_eq!(find(&entries, "SecurityHealth").key.scope, Scope::Machine);
    assert_eq!(find(&entries, "AnySign4PC").key.source, Source::Run32);
    assert!(entries.iter().all(|entry| entry.key.name != "DskManager"));
}

#[test]
fn turning_off_writes_only_the_record_and_can_be_taken_back() {
    let (memory, places) = sample();
    let before = memory.values.borrow().clone();
    let now = UNIX_EPOCH + Duration::from_secs(1_795_000_000);

    let change = startup::set_enabled(&memory, &places, &user("KakaoTalk"), None, false, now).unwrap().unwrap();

    let record = memory.bytes(&places.user_approved, "Run", "KakaoTalk").unwrap();
    assert_eq!(record.len(), 12);
    assert_eq!(&record[..4], &[3, 0, 0, 0]);
    // The time it was turned off, as Windows counts it.
    assert_eq!(u64::from_le_bytes(record[4..].try_into().unwrap()), (1_795_000_000 + 11_644_473_600) * 10_000_000);
    assert_eq!(startup::state_of(Some(&record)), State::Disabled);
    assert_eq!(change.before.as_deref(), Some(&ON[..]));
    // Nothing but that one record differs; the registration is as it was.
    let after = memory.values.borrow().clone();
    let differing: Vec<_> = after.iter().filter(|(key, value)| before.get(*key) != Some(*value)).map(|(key, _)| key.2.clone()).collect();
    assert_eq!(differing, vec!["KakaoTalk".to_string()]);
    assert_eq!(after.len(), before.len());

    startup::restore(&memory, &places, &change).unwrap();
    assert_eq!(*memory.values.borrow(), before);
}

#[test]
fn an_entry_without_a_record_gets_one_and_loses_it_again_when_restored() {
    let (memory, places) = sample();
    let before = memory.values.borrow().clone();

    let change = startup::set_enabled(&memory, &places, &user("OP.GG"), None, false, UNIX_EPOCH).unwrap().unwrap();
    assert_eq!(change.before, None);
    assert_eq!(find(&startup::list(&memory, &places, &variable), "OP.GG").state, State::Disabled);

    startup::restore(&memory, &places, &change).unwrap();
    assert_eq!(*memory.values.borrow(), before);
}

#[test]
fn turning_on_writes_the_plain_record() {
    let (memory, places) = sample();
    let key = user("NVIDIA Broadcast ");

    let change = startup::set_enabled(&memory, &places, &key, None, true, UNIX_EPOCH).unwrap().unwrap();

    assert_eq!(memory.bytes(&places.user_approved, "Run", "NVIDIA Broadcast ").as_deref(), Some(&ON[..]));
    assert_eq!(change.before.as_deref(), Some(&OFF[..]));
    // Asking for the state it already has changes nothing.
    assert_eq!(startup::set_enabled(&memory, &places, &key, None, true, UNIX_EPOCH), Ok(None));
    assert_eq!(startup::set_enabled(&memory, &places, &user("Teams"), None, false, UNIX_EPOCH), Ok(None));
}

#[test]
fn locked_missing_and_unknown_entries_are_refused() {
    let (memory, places) = sample();
    let before = memory.values.borrow().clone();
    let machine = Key { scope: Scope::Machine, source: Source::Run, name: "SecurityHealth".to_string() };

    assert_eq!(startup::set_enabled(&memory, &places, &machine, None, false, UNIX_EPOCH), Err(Refusal::Locked(Lock::Admin)));
    assert_eq!(startup::set_enabled(&memory, &places, &user("KakaoTalk"), Some(Lock::Security), false, UNIX_EPOCH), Err(Refusal::Locked(Lock::Security)));
    assert_eq!(startup::set_enabled(&memory, &places, &user("NoSuchProgram"), None, false, UNIX_EPOCH), Err(Refusal::Missing));
    // A record without a registration cannot be switched either.
    assert_eq!(startup::set_enabled(&memory, &places, &user("DskManager"), None, true, UNIX_EPOCH), Err(Refusal::Missing));
    assert_eq!(startup::set_enabled(&memory, &places, &user(""), None, false, UNIX_EPOCH), Err(Refusal::Missing));

    memory.record(&places.user_approved, "Run", "OP.GG", &[9, 9]);
    assert_eq!(startup::set_enabled(&memory, &places, &user("OP.GG"), None, false, UNIX_EPOCH), Err(Refusal::UnknownRecord));
    memory.values.borrow_mut().remove(&(places.user_approved.0, format!(r"{}\Run", places.user_approved.1), "OP.GG".to_string()));
    assert_eq!(*memory.values.borrow(), before);
}

#[test]
fn a_record_changed_by_something_else_is_not_restored() {
    let (memory, places) = sample();
    let change = startup::set_enabled(&memory, &places, &user("KakaoTalk"), None, false, UNIX_EPOCH).unwrap().unwrap();
    // The user turns it back on in Task Manager.
    memory.record(&places.user_approved, "Run", "KakaoTalk", &ON_OTHER);

    assert_eq!(startup::restore(&memory, &places, &change), Err(Refusal::Changed));
    assert_eq!(memory.bytes(&places.user_approved, "Run", "KakaoTalk").as_deref(), Some(&ON_OTHER[..]));
}

#[test]
fn a_failure_to_write_is_reported() {
    let (mut memory, places) = sample();
    memory.read_only.push(places.user_approved.1.clone());

    let refused = startup::set_enabled(&memory, &places, &user("KakaoTalk"), None, false, UNIX_EPOCH);

    assert!(matches!(refused, Err(Refusal::Failed(_))), "{refused:?}");
    assert_eq!(memory.bytes(&places.user_approved, "Run", "KakaoTalk").as_deref(), Some(&ON[..]));
}

#[test]
fn machine_entries_windows_parts_and_security_programs_are_locked() {
    let (memory, places) = sample();
    let entries = startup::list(&memory, &places, &variable);
    let root = PathBuf::from(r"C:\Windows");
    let lock = |name: &str| startup::lock_of(find(&entries, name), Some(&root), &variable);

    assert!(lock("SecurityHealth").is_some());
    assert_eq!(lock("AnySign4PC"), None);
    assert_eq!(lock("KakaoTalk"), None);
    assert_eq!(lock("OP.GG"), None);

    let entry = |name: &str, command: &str| Entry { key: user(name), command: command.to_string(), target: startup::target_of(command, &variable), state: State::Enabled, record: None };
    let judged = |name: &str, command: &str| startup::lock_of(&entry(name, command), Some(&root), &variable);
    // Parts of Windows, however they are registered.
    assert_eq!(judged("ctfmon", r"C:\WINDOWS\system32\ctfmon.exe"), Some(Lock::System));
    assert_eq!(judged("ctfmon", r"%windir%\system32\ctfmon.exe"), Some(Lock::System));
    assert_eq!(judged("ctfmon", "ctfmon.exe"), Some(Lock::System));
    assert_eq!(judged("Helper", r"rundll32.exe C:\Windows\System32\foo.dll,Entry"), Some(Lock::System));
    assert_eq!(judged("Helper", r#""C:\Tools\launch.exe" "C:\Windows\System32\foo.exe""#), Some(Lock::System));
    assert_eq!(judged("Helper", r"\\?\C:\Windows\System32\a.exe"), Some(Lock::System));
    assert_eq!(judged("Tool", r"C:\WindowsApps\tool.exe"), None);
    // What cannot be judged is locked.
    assert_eq!(judged("Java", r"C:\Program Files\Java\bin\javaw -jar app.jar"), Some(Lock::Unclear));
    assert_eq!(startup::lock_of(&entry("Steam", r#""C:\Program Files (x86)\Steam\steam.exe""#), None, &variable), Some(Lock::Unclear));
    // What protects the computer as a part of Windows.
    for (name, command) in [
        ("SecurityHealth", r"C:\Tools\a.exe"),
        ("Defender", r#""C:\Program Files\Windows Defender\MSASCuiL.exe""#),
        ("Windows Defender", r"C:\Tools\a.exe"),
        ("Microsoft Defender", r#""C:\Program Files\Microsoft Defender\a.exe""#),
        ("Platform", r"C:\ProgramData\Microsoft\Windows Defender\Platform\4.18\MsMpEng.exe"),
    ] {
        assert_eq!(judged(name, command), Some(Lock::Security), "{name} {command}");
    }
    // Other security programs are the choice of the user.
    for (name, command) in [
        ("Riot Vanguard", r#""C:\Program Files\Riot Vanguard\vgtray.exe""#),
        ("V3 Lite", r#""C:\Program Files\AhnLab\V3Lite40\V3LTray.exe""#),
        ("SmartCert", r"C:\Program Files (x86)\DreamSecurity\SmartCert\SmartCert.exe"),
        ("ViRobot", r"C:\Program Files\HAURI\ViRobot\v.exe"),
    ] {
        assert_eq!(judged(name, command), None, "{name} {command}");
    }
    // Ordinary programs are not locked by an argument, an account name or a word that merely contains a mark.
    assert_eq!(judged("App", r#""C:\Program Files\App\app.exe" --windefender"#), None);
    assert_eq!(judged("KakaoTalk", r"C:\Users\Windefend\AppData\Local\Kakao\KakaoTalk.exe"), None);
    // Paths that lead elsewhere than they look.
    for command in [r"C:\\Windows\\System32\\x.exe", r"C:\Temp\..\Windows\System32\x.exe", r"%NoSuch%\System32\x.exe", r"C:\PROGRA~1\RIOTVA~1\x.exe", r"D:\Windows\System32\x.exe"] {
        assert!(judged("Odd", command).is_some(), "{command}");
    }
    for command in [r"한글\app.exe", r"\Windows\System32\x.exe", r"C:\Windows.\System32\x.exe", r"C:\Windows \System32\x.exe", r"\\localhost\C$\Windows\System32\x.exe", r"é\x.exe", "\"\"", "%", r"C:", r"\"] {
        assert!(judged("Odd", command).is_some(), "{command}");
    }
    for command in [r"C:\Program Files\App\\app.exe", r"C:\Users\HONGGI~1\AppData\Local\App\app.exe", r"C:\프로그램\앱.exe", r"C:\Users\me\AppData\Local\Discord\Update.exe --processStart Discord.exe"] {
        assert_eq!(judged("App", command), None, "{command}");
    }
    // Of all users, only programs below a program directory, as written.
    let machine = |source: Source, name: &str, command: &str| startup::lock_of(&Entry { key: Key { scope: Scope::Machine, source, name: name.to_string() }, ..entry(name, command) }, Some(&root), &variable);
    let cert = r"C:\Program Files (x86)\DreamSecurity\SmartCert\SmartCert.exe";
    for (source, name, command) in [
        (Source::Run32, "SmartCert", cert),
        (Source::Run32, "AnySign4PC", r#""C:\Program Files (x86)\SoftForum\XecureWeb\AnySign\dll\AnySign4PC.exe" "port=10530""#),
        (Source::Run32, "Intel® Graphics Software", r#""C:\Program Files\Intel\Intel Graphics Software\IntelGraphicsSoftware.exe" -s"#),
        (Source::Run, "Riot Vanguard", r#""C:\Program Files\Riot Vanguard\vgtray.exe""#),
        (Source::Run, "ViRobot", r"C:\Program Files\HAURI\ViRobot\v.exe"),
        (Source::Run, "Any", r#""C:\Program Files\프로그램\앱.exe" --tray /start:1"#),
        (Source::Run, "Any", r"C:/Program Files/App/a.exe -silent"),
        (Source::Run, "OneDrive", r#""C:\Program Files\Microsoft OneDrive\OneDrive.exe" /background"#),
    ] {
        assert_eq!(machine(source, name, command), None, "{name} {command}");
    }
    for (source, name, command) in [
        (Source::Folder, "SmartCert", cert),
        (Source::Folder, "Tray.lnk", r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\StartUp\Tray.lnk"),
        (Source::Run, "SecurityHealth", r"%windir%\system32\SecurityHealthSystray.exe"),
        (Source::Run, "RtkAudUService", r#""C:\WINDOWS\System32\DriverStore\FileRepository\r\RtkAudUService64.exe" -background"#),
        (Source::Run, "Any", r"C:\Temp\DreamSecurity\SmartCert.exe"),
        (Source::Run, "Any", r"C:\ProgramData\Any\any.exe"),
        (Source::Run, "Any", r"C:\Program Files\any.exe"),
        (Source::Run, "Any", r"C:\Program Files\x\..\Windows Defender\a.exe"),
        (Source::Run, "Any", r"C:\Program Files\x\..\..\Windows\System32\a.exe"),
        (Source::Run, "Any", r"C:\Program Files\Windows Defender Advanced Threat Protection\MsSense.exe"),
        (Source::Run, "Any", r"C:\Program Files\Windows NT\a.exe"),
        (Source::Run, "Any", r"C:\Program Files (x86)\Common Files\Microsoft Shared\a.exe"),
        (Source::Run, "Any", r"C:\PROGRA~1\WINDOW~1\a.exe"),
        (Source::Run, "Any", r"C:\Program Files\WINDOW~1\a.exe"),
        (Source::Run, "Any", r"%ProgramFiles%\Any\any.exe"),
        (Source::Run, "Any", r#""C:\Program Files\Any\any.exe" %windir%\system32\x.dll"#),
        (Source::Run, "Any", r#""C:\Program Files\Any\any.exe" C:\Windows\System32\x.dll"#),
        (Source::Run, "Any", r#""C:\Program Files\Python\python.exe" C:\x.py"#),
        (Source::Run, "Any", r"C:\Program Files\Any\any.bat"),
        (Source::Run32, "SmartCert", r"C:\Program Files (x86)\x\..\DreamSecurity\SmartCert\SmartCert.exe"),
        (Source::Run32, "SmartCert", r#"C:\Windows\System32\cmd.exe /c "C:\Program Files (x86)\DreamSecurity\SmartCert\SmartCert.exe""#),
        (Source::Run, "Any", r"C:\Temp\..\Program Files\App\a.exe"),
        (Source::Run, "Any", r"C:\Program Files\App\\a.exe"),
        (Source::Run, "Any", r"C:\Program Files\Internet Explorer\iexplore.exe"),
        (Source::Run, "Any", r"C:\Program Files\Common Files\System\a.exe"),
        (Source::Run, "Any", r"C:\Program Files\Common Files\Services\a.exe"),
        (Source::Run, "Any", r"C:\Program Files\Microsoft Update Health Tools\a.exe"),
        (Source::Run, "Any", r"C:\Program Files\PCHealthCheck\a.exe"),
        (Source::Run, "Any", r"C:\Program Files\RUXIM\a.exe"),
        (Source::Run, "Any", r"C:\Program Files\Hyper-V\a.exe"),
        (Source::Run, "Any", r"C:\Program Files\ModifiableWindowsApps\a\a.exe"),
        (Source::Run, "Any", r"C:\Program Files\Users\Windows Defender\a.exe"),
        (Source::Run, "Any", r#""C:\Program Files\App\run.exe" C:\\Windows\\System32\\ctfmon.exe"#),
        (Source::Run, "Any", r#""C:\Program Files\App\run.exe" C:\.\Windows\System32\x"#),
        (Source::Run, "Any", r#""C:\Program Files\App\run.exe" "C:\Program Files\Windows Defender\x""#),
        (Source::Run, "Any", r#""C:\Program Files\App\run.exe" ctfmon.exe"#),
        (Source::Run, "Any", r#""C:\Program Files\App\run.exe" --run=ctfmon.exe"#),
        (Source::Run, "Any", r#""C:\Program Files\App\run.exe" a.dll,Entry"#),
        (Source::Run, "Any", r#""C:\Program Files\Git\git-bash.exe""#),
        (Source::Run, "Any", "\""),
        (Source::Run, "Any", "\0"),
        (Source::Run, "Any", "C:\\"),
        (Source::Run, "Any", "C:한\\"),
        (Source::Run, "Any", r"한글\any.exe"),
        (Source::Run, "Any", ""),
    ] {
        assert!(machine(source, name, command).is_some(), "{name} {command}");
    }
}

#[test]
fn a_record_that_cannot_be_read_is_never_written_over() {
    let (memory, places) = sample();
    let before = memory.values.borrow().clone();
    memory.readable.set(Some(0));

    // Not readable at all: shown as unknown, and nothing is written.
    assert!(matches!(find(&startup::list(&memory, &places, &variable), "KakaoTalk").state, State::Unknown { .. }));
    assert!(matches!(startup::set_enabled(&memory, &places, &user("KakaoTalk"), None, false, UNIX_EPOCH), Err(Refusal::Failed(_))));
    assert_eq!(*memory.values.borrow(), before);

    // Readable when planned but not right before the write: nothing is written.
    memory.readable.set(Some(1));
    assert!(matches!(startup::set_enabled(&memory, &places, &user("KakaoTalk"), None, false, UNIX_EPOCH), Err(Refusal::Failed(_))));
    assert_eq!(*memory.values.borrow(), before);

    // Readable before the write but not after it: the change is handed
    // back all the same, so that it can be reverted.
    memory.readable.set(Some(2));
    let change = startup::set_enabled(&memory, &places, &user("KakaoTalk"), None, false, UNIX_EPOCH).unwrap().unwrap();
    assert_eq!(change.before.as_deref(), Some(&ON[..]));
    memory.readable.set(None);
    startup::restore(&memory, &places, &change).unwrap();
    assert_eq!(*memory.values.borrow(), before);
}

#[test]
fn names_that_cannot_be_addressed_are_left_alone() {
    let (memory, places) = sample();
    memory.text(&places.user_run, "", r"C:\Tools\default.exe");
    memory.text(&places.user_run, "abc\0def", r"C:\Tools\odd.exe");
    let before = memory.values.borrow().clone();

    assert_eq!(startup::list(&memory, &places, &variable).len(), 6);
    assert_eq!(startup::set_enabled(&memory, &places, &user("abc\0def"), None, false, UNIX_EPOCH), Err(Refusal::Missing));
    let made_up = startup::Change { key: user(""), before: None, after: vec![3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] };
    assert_eq!(startup::restore(&memory, &places, &made_up), Err(Refusal::Missing));
    assert_eq!(*memory.values.borrow(), before);
}

#[test]
fn records_of_a_form_never_seen_are_not_interpreted() {
    for record in [[2u8, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0], [3, 0xFF, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8], [6, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8]] {
        assert!(matches!(startup::state_of(Some(&record)), State::Unknown { .. }), "{record:?}");
    }
}

#[test]
fn startup_folders_are_listed_and_switched_by_file_name() {
    let dir = tempfile::tempdir().unwrap();
    let (user_folder, common_folder) = (dir.path().join("user"), dir.path().join("common"));
    std::fs::create_dir_all(user_folder.join("a folder")).unwrap();
    std::fs::create_dir_all(&common_folder).unwrap();
    for file in [user_folder.join("wsl-autostart.vbs"), user_folder.join("desktop.ini"), user_folder.join("Tool.lnk"), common_folder.join("Shared.lnk")] {
        std::fs::write(file, b"x").unwrap();
    }
    let places = Places::windows(Some(user_folder.clone()), Some(common_folder));
    let memory = Memory::default();
    memory.record(&places.user_approved, "StartupFolder", "Tool.lnk", &OFF);

    let entries = startup::list(&memory, &places, &variable);
    let names: Vec<(&str, Scope, State)> = entries.iter().map(|entry| (entry.key.name.as_str(), entry.key.scope, entry.state)).collect();
    assert_eq!(names, vec![("Tool.lnk", Scope::User, State::Disabled), ("wsl-autostart.vbs", Scope::User, State::Enabled), ("Shared.lnk", Scope::Machine, State::Enabled)]);
    assert_eq!(find(&entries, "wsl-autostart.vbs").target.as_deref(), Some(user_folder.join("wsl-autostart.vbs").as_path()));

    let key = Key { scope: Scope::User, source: Source::Folder, name: "wsl-autostart.vbs".to_string() };
    let change = startup::set_enabled(&memory, &places, &key, None, false, UNIX_EPOCH).unwrap().unwrap();
    assert_eq!(memory.bytes(&places.user_approved, "StartupFolder", "wsl-autostart.vbs").map(|bytes| bytes[0]), Some(3));
    assert!(user_folder.join("wsl-autostart.vbs").is_file());
    startup::restore(&memory, &places, &change).unwrap();
    assert_eq!(memory.bytes(&places.user_approved, "StartupFolder", "wsl-autostart.vbs"), None);

    let gone = Key { scope: Scope::User, source: Source::Folder, name: "desktop.ini.bak".to_string() };
    assert_eq!(startup::set_enabled(&memory, &places, &gone, None, false, UNIX_EPOCH), Err(Refusal::Missing));
}

/// The same round trip through the real registry functions, below a key of
/// this application.
#[cfg(windows)]
#[test]
fn the_round_trip_works_in_the_real_registry_below_a_key_of_its_own() {
    use playvas_clear_core::startup::WindowsRegistry;

    let base = format!(r"Software\PlayvasClear\SelfTest\core-{}", std::process::id());
    let registry = WindowsRegistry;
    registry.remove_own_tree(&base).unwrap();
    let places = Places::below(&base, None, None);
    registry.set_text(places.user_run.0, &places.user_run.1, "Sample Program ", r#""C:\Program Files\Sample\sample.exe" --tray"#).unwrap();
    registry.set_text(places.user_run.0, &places.user_run.1, "한글 프로그램", r"C:\Tools\한글.exe").unwrap();
    registry.set_binary(places.user_approved.0, &format!(r"{}\Run", places.user_approved.1), "한글 프로그램", &OFF).unwrap();

    let entries = startup::list(&registry, &places, &variable);
    assert_eq!(entries.len(), 2, "{entries:?}");
    assert_eq!(find(&entries, "Sample Program ").state, State::Enabled);
    assert_eq!(find(&entries, "Sample Program ").target.as_deref(), Some(std::path::Path::new(r"C:\Program Files\Sample\sample.exe")));
    assert_eq!(find(&entries, "한글 프로그램").state, State::Disabled);

    let off = startup::set_enabled(&registry, &places, &user("Sample Program "), None, false, std::time::SystemTime::now()).unwrap().unwrap();
    assert_eq!(off.before, None);
    assert_eq!(find(&startup::list(&registry, &places, &variable), "Sample Program ").state, State::Disabled);
    let on = startup::set_enabled(&registry, &places, &user("한글 프로그램"), None, true, std::time::SystemTime::now()).unwrap().unwrap();
    assert_eq!(on.before.as_deref(), Some(&OFF[..]));
    assert_eq!(find(&startup::list(&registry, &places, &variable), "한글 프로그램").state, State::Enabled);

    startup::restore(&registry, &places, &on).unwrap();
    startup::restore(&registry, &places, &off).unwrap();
    let entries = startup::list(&registry, &places, &variable);
    assert_eq!(find(&entries, "Sample Program ").state, State::Enabled);
    assert_eq!(find(&entries, "한글 프로그램").state, State::Disabled);
    // Restoring an entry that had no record removes the record again.
    assert_eq!(registry.get(places.user_approved.0, &format!(r"{}\Run", places.user_approved.1), "Sample Program "), Ok(None));

    // Only keys of this application can be removed as a tree.
    assert!(registry.remove_own_tree(r"Software\Microsoft\Windows\CurrentVersion\Run").is_err());
    assert!(registry.remove_own_tree(r"Software\PlayvasClear\..\Microsoft").is_err());
    for refused in [r"Software\PlayvasClear", r"Software\PlayvasClear\", r"Software\PlayvasClear\\x", r"software/playvasclear/x", r"Software\PlayvasClearX\x", r"Software\PlayvasClear\ x", ""] {
        assert!(registry.remove_own_tree(refused).is_err(), "{refused:?}");
    }
    registry.remove_own_tree(&base).unwrap();
    assert!(startup::list(&registry, &places, &variable).is_empty());
    // Nothing of the test is left: the empty parents are gone as well.
    assert!(!registry.key_exists(r"Software\PlayvasClear"));
    assert!(registry.key_exists(r"Software\Microsoft"));
}

/// Reading the real settings must work and must not change them.
#[cfg(windows)]
#[test]
fn the_real_settings_can_be_read() {
    use playvas_clear_core::startup::WindowsRegistry;

    let (user_folder, common_folder) = startup::folders();
    assert!(user_folder.is_some_and(|folder| folder.is_absolute()));
    let places = Places::windows(startup::folders().0, common_folder);
    let first = startup::list(&WindowsRegistry, &places, &variable);
    let second = startup::list(&WindowsRegistry, &places, &variable);
    assert_eq!(first, second);
    for entry in &first {
        assert!(!entry.key.name.is_empty());
        assert!(!entry.command.is_empty());
    }
}

#[test]
fn a_record_is_only_replaced_by_one_that_says_on_or_off() {
    let (memory, places) = sample();
    let key = user("KakaoTalk");
    let now = startup::record(&memory, &places, &key).unwrap();
    let on = [2u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    for odd in [&b""[..], b"x", &[9; 12], &[2, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0], &[2; 4096]] {
        assert_eq!(startup::replace(&memory, &places, &key, now.as_deref(), Some(odd)), Err(Refusal::UnknownRecord));
    }
    // Nor over one that is not understood.
    assert_eq!(startup::replace(&memory, &places, &key, Some(&[1, 2, 3]), Some(&on)), Err(Refusal::UnknownRecord));
    assert_eq!(startup::replace(&memory, &places, &key, Some(&[]), Some(&on)), Err(Refusal::UnknownRecord));
    assert_eq!(startup::replace(&memory, &places, &key, Some(&OFF), Some(&on)), Err(Refusal::Changed));
    assert_eq!(startup::record(&memory, &places, &key).unwrap(), now);
    startup::replace(&memory, &places, &key, now.as_deref(), Some(&on)).unwrap();
    startup::replace(&memory, &places, &key, Some(&on), None).unwrap();
    assert_eq!(startup::record(&memory, &places, &key).unwrap(), None);
}

#[test]
fn the_elevated_helper_only_makes_what_may_be_made() {
    use playvas_clear_core::elevated::{self, Job, Target};
    use playvas_clear_core::env::Env;
    use playvas_clear_core::services::Control;

    struct Nothing;
    impl Control for Nothing {
        fn set_start(&self, _: &str, _: u32) -> Result<(), String> {
            panic!("no service may be touched here")
        }
    }
    let (memory, places) = sample();
    let env = Env::from_pairs([("SystemRoot", r"C:\Windows"), ("windir", r"C:\Windows")]);
    let services = (Hive::Machine, "Services".to_string());
    let target = Target { registry: &memory, places: &places, services: &services, control: &Nothing, env: &env };
    let record = |source: &str, name: &str, from: Option<Vec<u8>>, to: Option<Vec<u8>>| elevated::apply(&Job::Record { source: source.into(), name: name.into(), from, to }, &target);

    let entries = startup::list(&memory, &places, &variable);
    let entry = find(&entries, "AnySign4PC");
    let source = if entry.key.source == Source::Run32 { "run32" } else { "run" };
    let now = entry.record.clone();
    let before = memory.values.borrow().clone();
    for refused in [
        record("run", "SecurityHealth", find(&entries, "SecurityHealth").record.clone(), Some(OFF.to_vec())),
        record(source, "No Such", None, Some(OFF.to_vec())),
        // An entry of the user is not one of all users.
        record("run", "KakaoTalk", Some(ON.to_vec()), Some(OFF.to_vec())),
        record("service", "AnySign4PC", now.clone(), Some(OFF.to_vec())),
        record(source, "AnySign4PC", Some(vec![1]), Some(OFF.to_vec())),
        record(source, "AnySign4PC", now.clone(), Some(b"calc.exe".to_vec())),
        elevated::apply(&Job::Service { name: "WinDefend".into(), from: 2, to: 3 }, &target),
    ] {
        assert!(refused.is_err());
    }
    assert_eq!(*memory.values.borrow(), before);
    record(source, "AnySign4PC", now.clone(), Some(OFF.to_vec())).unwrap();
    record(source, "AnySign4PC", Some(OFF.to_vec()), now).unwrap();
    assert_eq!(*memory.values.borrow(), before);

    let jobs = vec![Job::Service { name: "한글 \" --x".into(), from: 2, to: 3 }, Job::Record { source: "run".into(), name: "a".into(), from: None, to: Some(ON.to_vec()) }];
    let text = elevated::encode(&jobs);
    assert!(text.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(elevated::decode(&text), Some(jobs.clone()));
    for odd in ["", "a", "zz", "é", "5b5d", "7b7d", "+1", &elevated::encode(&vec![jobs[0].clone(); 65])] {
        assert_eq!(elevated::decode(odd), None, "{odd}");
    }
}

#[test]
fn one_change_of_each_entry_is_remembered() {
    use playvas_clear_core::undo::{self, Now};

    let (memory, places) = sample();
    let key = user("KakaoTalk");
    let before = startup::record(&memory, &places, &key).unwrap();
    let mut changes = Vec::new();
    for enabled in [false, true, false] {
        undo::remember(&mut changes, startup::set_enabled(&memory, &places, &key, None, enabled, UNIX_EPOCH).unwrap().unwrap());
    }
    assert_eq!((changes.len(), changes[0].before.clone()), (1, before.clone()));
    let take_back = |changes: Vec<startup::Change>| {
        undo::restore_all(changes, &|change| startup::now(&memory, &places, change), |open| {
            for change in open {
                let _ = startup::restore(&memory, &places, change);
            }
        })
    };
    // Switched on by something else since: left alone.
    memory.record(&places.user_approved, "Run", "KakaoTalk", &ON_OTHER);
    let outcome = take_back(changes.clone());
    assert_eq!((outcome.restored, outcome.given_up, outcome.left.len()), (0, 1, 0));
    assert_eq!(startup::record(&memory, &places, &key).unwrap().as_deref(), Some(&ON_OTHER[..]));
    // Not readable: kept.
    memory.readable.set(Some(0));
    assert_eq!(startup::now(&memory, &places, &changes[0]), Now::Unknown);
    assert_eq!(take_back(changes.clone()).left.len(), 1);
    memory.readable.set(None);
    memory.record(&places.user_approved, "Run", "KakaoTalk", &changes[0].after.clone());
    assert_eq!(take_back(changes).restored, 1);
    assert_eq!(startup::record(&memory, &places, &key).unwrap(), before);
}
