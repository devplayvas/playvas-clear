//! Reading installed programs. The real registrations are only read; what
//! the tests write goes to a registry made up in memory or, on Windows, to
//! a key of this application that the test creates and removes.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;

use playvas_clear_core::programs::{self, Lock, Origin, Places, Program, Uninstall};
use playvas_clear_core::startup::{Hive, Registry, Value};

#[derive(Default)]
struct Memory {
    values: RefCell<BTreeMap<(Hive, String, String), Value>>,
}

impl Memory {
    fn program(&self, place: &(Hive, String), key: &str, values: &[(&str, Value)]) {
        for (name, value) in values {
            self.values.borrow_mut().insert((place.0, format!(r"{}\{key}", place.1), (*name).to_string()), value.clone());
        }
    }
}

impl Registry for Memory {
    fn names(&self, hive: Hive, key: &str) -> Vec<String> {
        self.values.borrow().keys().filter(|(of, path, _)| *of == hive && path == key).map(|(_, _, name)| name.clone()).collect()
    }

    fn subkeys(&self, hive: Hive, key: &str) -> Result<Vec<String>, String> {
        let prefix = format!(r"{key}\");
        let mut found: Vec<String> = self
            .values
            .borrow()
            .keys()
            .filter(|(of, path, _)| *of == hive && path.starts_with(&prefix))
            .map(|(_, path, _)| path[prefix.len()..].split('\\').next().unwrap_or_default().to_string())
            .collect();
        found.dedup();
        Ok(found)
    }

    fn get(&self, hive: Hive, key: &str, name: &str) -> Result<Option<Value>, String> {
        Ok(self.values.borrow().get(&(hive, key.to_string(), name.to_string())).cloned())
    }

    fn set_binary(&self, _: Hive, _: &str, _: &str, _: &[u8]) -> Result<(), String> {
        Err("this module never writes".to_string())
    }

    fn delete(&self, _: Hive, _: &str, _: &str) -> Result<(), String> {
        Err("this module never writes".to_string())
    }
}

fn text(value: &str) -> Value {
    Value::Text(value.to_string())
}

fn variable(name: &str) -> Option<String> {
    match name {
        "ProgramFiles" => Some(r"C:\Program Files".to_string()),
        "SystemRoot" => Some(r"D:\WinNT".to_string()),
        _ => None,
    }
}

fn find<'a>(programs: &'a [Program], name: &str) -> &'a Program {
    programs.iter().find(|program| program.name == name).unwrap_or_else(|| panic!("{name} is not listed"))
}

/// Registrations of the kinds found on a real computer.
fn sample() -> (Memory, Places) {
    let places = Places::windows();
    let memory = Memory::default();
    memory.program(
        &places.machine,
        "KakaoTalk",
        &[
            ("DisplayName", text("카카오톡")),
            ("Publisher", text("Kakao Corp.")),
            ("DisplayVersion", text("4.2.1")),
            ("InstallDate", text("20261118")),
            ("EstimatedSize", Value::Number(512_000)),
            ("InstallLocation", text(r"C:\Program Files\Kakao\KakaoTalk")),
            ("UninstallString", text(r#""C:\Program Files\Kakao\KakaoTalk\uninstall.exe" /S"#)),
        ],
    );
    memory.program(
        &places.machine,
        "{7B1F2A3C-0000-4D5E-9ABC-1234567890AB}",
        &[("DisplayName", text("Sample Tool")), ("Publisher", text("Sample Co.")), ("WindowsInstaller", Value::Number(1)), ("UninstallString", text("MsiExec.exe /I{7B1F2A3C-0000-4D5E-9ABC-1234567890AB}"))],
    );
    memory.program(&places.machine32, "Steam", &[("DisplayName", text("Steam")), ("Publisher", text("Valve Corporation")), ("UninstallString", text(r"C:\Program Files (x86)\Steam\uninstall.exe"))]);
    memory.program(&places.user, "OP.GG", &[("DisplayName", text("OP.GG 1.5.9")), ("UninstallString", text(r#""C:\Users\me\AppData\Local\Programs\OP.GG\Uninstall OP.GG.exe" /currentuser"#)), ("InstallDate", text("not a date"))]);
    // Left out, as Windows leaves them out.
    memory.program(&places.machine, "Hidden", &[("DisplayName", text("Hidden Component")), ("SystemComponent", Value::Number(1)), ("UninstallString", text(r"C:\x\u.exe"))]);
    memory.program(&places.machine, "NoName", &[("UninstallString", text(r"C:\x\u.exe"))]);
    memory.program(&places.machine, "KB500", &[("DisplayName", text("Update for Sample Tool")), ("ParentKeyName", text("Sample Tool")), ("UninstallString", text(r"C:\x\u.exe"))]);
    memory.program(&places.machine, "KB501", &[("DisplayName", text("Security Update")), ("ReleaseType", text("Security Update")), ("UninstallString", text(r"C:\x\u.exe"))]);
    (memory, places)
}

#[test]
fn programs_are_listed_as_windows_lists_them() {
    let (memory, places) = sample();
    let listed = programs::list(&memory, &places).unwrap();

    let names: Vec<&str> = listed.iter().map(|program| program.name.as_str()).collect();
    assert_eq!(names, vec!["OP.GG 1.5.9", "Sample Tool", "Steam", "카카오톡"]);

    let kakao = find(&listed, "카카오톡");
    assert_eq!((kakao.origin, kakao.key.as_str()), (Origin::Machine, "KakaoTalk"));
    assert_eq!((kakao.publisher.as_str(), kakao.version.as_str()), ("Kakao Corp.", "4.2.1"));
    assert_eq!(kakao.installed, Some((2026, 11, 18)));
    assert_eq!(kakao.size, Some(512_000 * 1024));
    assert_eq!(kakao.location.as_deref(), Some(Path::new(r"C:\Program Files\Kakao\KakaoTalk")));
    assert_eq!(kakao.uninstall, Some(Uninstall::Command(r#""C:\Program Files\Kakao\KakaoTalk\uninstall.exe" /S"#.to_string())));

    let steam = find(&listed, "Steam");
    assert_eq!(steam.origin, Origin::Machine32);
    assert_eq!((steam.size, steam.installed, steam.location.clone()), (None, None, None));
    assert_eq!(find(&listed, "OP.GG 1.5.9").installed, None);
    assert_eq!(find(&listed, "OP.GG 1.5.9").origin, Origin::User);
}

#[test]
fn windows_installer_products_are_removed_by_product_code() {
    let (memory, places) = sample();
    let code = "{7B1F2A3C-0000-4D5E-9ABC-1234567890AB}";
    // Registered with `/I`, which would only open the installer.
    assert_eq!(find(&programs::list(&memory, &places).unwrap(), "Sample Tool").uninstall, Some(Uninstall::Installer(code.to_string())));

    // Without the flag, only `msiexec`, `/i` or `/x` and its own code will do.
    let other = "{00000000-1111-2222-3333-444444444444}";
    let case = |command: String| {
        memory.program(&places.user, code, &[("DisplayName", text("Other Tool")), ("UninstallString", text(&command))]);
        let listed = programs::list(&memory, &places).unwrap();
        let program = find(&listed, "Other Tool").clone();
        (program.uninstall.clone(), programs::lock_of(&program, &variable))
    };
    for command in [format!("msiexec /x {code}"), format!("MsiExec.exe /I{code}"), format!("msiexec.exe /X{}", code.to_lowercase())] {
        assert_eq!(case(command.clone()), (Some(Uninstall::Installer(code.to_string())), None), "{command}");
    }
    for command in [
        format!("MsiExecHelper.exe /clean {code}"),
        format!("msiexec /i TRANSFORMS={code} /x {other}"),
        format!("msiexec /x {other} /package {code}"),
        format!("msiexec /x {other}"),
        format!("msiexec /p {code}"),
        format!("msiexec /x {code} /qn"),
        "msiexec /x {not-a-code}".to_string(),
        format!("msiexec {code}"),
    ] {
        assert_eq!(case(command.clone()).1, Some(Lock::Unclear), "{command}");
    }
}

#[test]
fn a_single_program_is_found_as_it_is_registered_now() {
    let (memory, places) = sample();
    assert_eq!(programs::find(&memory, &places, Origin::Machine32, "Steam").map(|program| program.name), Some("Steam".to_string()));
    // The same key below another origin is another program, or none.
    assert_eq!(programs::find(&memory, &places, Origin::User, "Steam"), None);
    assert_eq!(programs::find(&memory, &places, Origin::Machine, "Hidden"), None);
    assert_eq!(programs::find(&memory, &places, Origin::Machine, r"..\Run"), None);
    assert_eq!(programs::find(&memory, &places, Origin::Machine, ""), None);
}

#[test]
fn runtimes_drivers_security_programs_and_unclear_commands_are_locked() {
    let program = |name: &str, publisher: &str, uninstall: Option<Uninstall>| Program {
        origin: Origin::Machine,
        key: name.to_string(),
        name: name.to_string(),
        publisher: publisher.to_string(),
        version: String::new(),
        installed: None,
        size: None,
        location: None,
        uninstall,
    };
    let own = |command: &str| Some(Uninstall::Command(command.to_string()));
    let fine = own(r#""C:\Program Files\App\uninstall.exe""#);
    let lock = |name: &str, publisher: &str, uninstall: Option<Uninstall>| programs::lock_of(&program(name, publisher, uninstall), &variable);

    for name in [
        "Microsoft Visual C++ v14 Redistributable (x64) - 14.51.36247",
        "Microsoft Windows Desktop Runtime - 9.0.3 (x64)",
        "Microsoft .NET Runtime - 8.0.14 (x64)",
        "Microsoft ASP.NET Core 8.0.14 - Shared Framework (x86)",
        "Microsoft Edge WebView2 Runtime",
        "Realtek Audio Driver",
        "Intel(R) Graphics Software & Drivers",
        "Intel(R) Management Engine Components",
        "oneAPI Level Zero",
        "Vulkan Run Time Libraries",
        "Windows Subsystem for Linux",
        "AMD Software",
        "NVIDIA그래픽드라이버",
        "Microsoft Update Health Tools",
        "NVIDIA PhysX System Software 9.23",
        "Microsoft XNA Framework Redistributable 4.0",
        "NVIDIA 그래픽 드라이버 621.24",
        "Windows 드라이버 패키지 - MediaTek, Inc. Net  (10/28/2015 5.01.25.0)",
        "Update for x64-based Windows Systems (KB5001716)",
        ".NET Framework 4.8",
    ] {
        assert_eq!(lock(name, "Vendor", fine.clone()), Some(Lock::System), "{name}");
    }
    for (name, publisher) in [("V3 Lite", "AhnLab, Inc."), ("AnySign Helper", "Hancom Secure"), ("nProtect GameGuard", "INCA Internet"), ("AnySign4PC", "AhnLab, Inc."), ("AnySign4PCx", ""), ("ESET Security", "ESET, spol. s r.o."), ("Riot Vanguard", "Riot Games, Inc."), ("알약", ""), ("AVG Antivirus", ""), ("Sophos Home", ""), ("Microsoft Defender", ""), ("Easy Anti-Cheat", ""), ("V3 Lite", "")] {
        assert_eq!(lock(name, publisher, fine.clone()), Some(Lock::Security), "{name}");
    }
    for name in ["카카오톡", "Steam", "Google Chrome", "Bandicam", "Typesetter", "Netflix", "Battle.net", "Paint.NET", "Tool (KBD edition)", "Driverless Racing"] {
        let expected = if name == "Driverless Racing" { Some(Lock::System) } else { None };
        assert_eq!(lock(name, "Vendor", fine.clone()), expected, "{name}");
    }

    assert_eq!(lock("Old Tool", "Vendor", None), Some(Lock::NoUninstaller));
    assert_eq!(lock("Tool", "Vendor", Some(Uninstall::Installer("{7B1F2A3C-0000-4D5E-9ABC-1234567890AB}".to_string()))), None);
    assert_eq!(lock("Tool", "Vendor", own(r#"cmd /c "C:\Program Files\App\remove.bat""#)), Some(Lock::Unclear));
    assert_eq!(lock("Tool", "Vendor", own(r#""C:\Windows\System32\cmd.exe" /c del x"#)), Some(Lock::Unclear));
    assert_eq!(lock("Tool", "Vendor", own("powershell.exe -File remove.ps1")), Some(Lock::Unclear));
    assert_eq!(lock("Tool", "Vendor", own(r#""C:\Windows\System32\rundll32.exe" shell32.dll,Control_RunDLL"#)), Some(Lock::Unclear));
    assert_eq!(lock("Tool", "Vendor", own(r#""C:/Windows/System32/WindowsPowerShell/v1.0/PowerShell.EXE" -c x"#)), Some(Lock::Unclear));
    assert_eq!(lock("Tool", "Vendor", own("uninstall.exe")), Some(Lock::Unclear));
    assert_eq!(lock("Tool", "Vendor", own(r"C:\Program Files\Java\bin\javaw -jar remove.jar")), Some(Lock::Unclear));
    assert_eq!(lock("Tool", "Vendor", own(r"%ProgramFiles%\App\uninstall.exe /S")), None);
    assert_eq!(lock("Tool", "Vendor", own(r"C:\Program Files (x86)\Steam\uninstall.exe")), None);
}

#[test]
fn odd_registrations_do_no_harm() {
    let (memory, places) = sample();
    memory.program(&places.user, "Odd", &[("DisplayName", Value::Number(7)), ("UninstallString", text(r"C:\x\u.exe"))]);
    memory.program(&places.user, "Spaces", &[("DisplayName", text("   ")), ("UninstallString", text(r"C:\x\u.exe"))]);
    memory.program(&places.user, "NoRemove", &[("DisplayName", text("Stays")), ("NoRemove", Value::Number(1)), ("UninstallString", text(r"C:\x\u.exe"))]);
    memory.program(&places.user, "Zero", &[("DisplayName", text("Zero Size")), ("EstimatedSize", Value::Number(0)), ("InstallDate", text("20261340")), ("InstallLocation", text(r#""C:\Quoted Folder""#))]);

    let listed = programs::list(&memory, &places).unwrap();
    assert!(listed.iter().all(|program| program.key != "Odd" && program.key != "Spaces"));
    assert_eq!(find(&listed, "Stays").uninstall, None);
    let zero = find(&listed, "Zero Size");
    assert_eq!((zero.size, zero.installed, zero.uninstall.clone()), (None, None, None));
    assert_eq!(zero.location.as_deref(), Some(Path::new(r"C:\Quoted Folder")));
}

#[test]
fn only_a_named_uninstaller_outside_of_windows_is_run() {
    let launch = |command: &str| {
        let program = Program { origin: Origin::User, key: "k".into(), name: "Tool".into(), publisher: String::new(), version: String::new(), installed: None, size: None, location: None, uninstall: Some(Uninstall::Command(command.into())) };
        programs::launch(&program, &variable).map(|launch| (launch.file.clone(), launch.arguments.clone(), launch.shown()))
    };
    let runs = |command: &str, file: &str, arguments: &str| {
        let (found, rest, shown) = launch(command).unwrap_or_else(|lock| panic!("{command}: {lock:?}"));
        assert_eq!((found.as_str(), rest.as_str()), (file, arguments));
        assert_eq!(shown, format!("\"{file}\" {arguments}").trim_end());
    };
    runs(r#""C:\App One\u.exe" --name="A B" /S"#, r"C:\App One\u.exe", r#"--name="A B" /S"#);
    runs(r"C:\App One\u.exe /S", r"C:\App One\u.exe", "/S");
    runs(r"%ProgramFiles%\App\u.EXE", r"C:\Program Files\App\u.EXE", "");
    runs(r#""C:\Users\me\AppData\Roaming\..\Local\App\u.exe" /currentuser"#, r"C:\Users\me\AppData\Local\App\u.exe", "/currentuser");
    runs(r#""C:/App/u.exe" steam://uninstall/1"#, r"C:\App\u.exe", "steam://uninstall/1");
    runs(r#""C:\제거\İu.exe" /S"#, r"C:\제거\İu.exe", "/S");

    for command in [
        r#""C:\Windows\System32\sdbinst.exe" -u x"#,
        r#""C:\App\..\Windows\System32\format.exe" d:"#,
        r#""d:\winnt\tool.exe""#,
        r#""\\?\C:\Windows\tool.exe""#,
        r#""\\server\share\u.exe""#,
        r#""C:\..\..\u.exe""#,
        r#""C:\Windows.\System32\u.exe""#,
        r#""C:\App\u.exe:stream.exe""#,
        r#""C:\App\u.bat""#,
        r#""C:\App\u.msi""#,
        r#""C:\App\u""#,
        r#""C:\App\u.exe"#,
        r#""C:\Tools\python.exe" remove.py"#,
        r#""C:\Tools\python3.14.exe" remove.py"#,
        r#""C:\Tools\node.exe" remove.js"#,
        r#""C:\Git\bin\sh.exe" remove.sh"#,
        "\"C:\\App\\u.exe\" /a \u{202E}gnp.",
        "\"C:\\App\\u.exe\" /a\n/b",
        r#""%Unknown%\u.exe""#,
        r#""C:u.exe""#,
        "\"\"",
    ] {
        assert_eq!(launch(command), Err(Lock::Unclear), "{command}");
    }
    assert_eq!(launch(r#""C:\Program Files\AhnLab\V3\Uninst.exe""#), Err(Lock::Security));

    let (memory, places) = sample();
    let product = programs::launch(find(&programs::list(&memory, &places).unwrap(), "Sample Tool"), &variable).unwrap();
    assert_eq!(product.shown(), r#""D:\WinNT\System32\msiexec.exe" /x {7B1F2A3C-0000-4D5E-9ABC-1234567890AB}"#);
    // Without the Windows directory there is no installer to name.
    assert_eq!(programs::launch(find(&programs::list(&memory, &places).unwrap(), "Sample Tool"), &|_| None), Err(Lock::Unclear));
    assert_eq!(programs::launch(find(&programs::list(&memory, &places).unwrap(), "Steam"), &|_| None), Err(Lock::Unclear));
}

/// A registry of which some values exist but cannot be read.
struct Broken(Memory, &'static str);

impl Registry for Broken {
    fn names(&self, hive: Hive, key: &str) -> Vec<String> {
        self.0.names(hive, key)
    }
    fn subkeys(&self, hive: Hive, key: &str) -> Result<Vec<String>, String> {
        if self.1 == "*" { Err("unreadable".to_string()) } else { self.0.subkeys(hive, key) }
    }
    fn get(&self, hive: Hive, key: &str, name: &str) -> Result<Option<Value>, String> {
        if name == self.1 { Err("unreadable".to_string()) } else { self.0.get(hive, key, name) }
    }
    fn set_binary(&self, _: Hive, _: &str, _: &str, _: &[u8]) -> Result<(), String> {
        Err("never".to_string())
    }
    fn delete(&self, _: Hive, _: &str, _: &str) -> Result<(), String> {
        Err("never".to_string())
    }
}

#[test]
fn what_cannot_be_read_is_neither_removable_nor_gone() {
    for name in ["NoRemove", "SystemComponent", "ParentKeyName", "WindowsInstaller", "Publisher", "InstallLocation", "ReleaseType", "UninstallString", "DisplayName"] {
        let (memory, places) = sample();
        let listed = programs::list(&Broken(memory, name), &places).unwrap();
        assert!(!listed.is_empty() && listed.iter().all(|program| program.uninstall.is_none()), "{name}");
    }
    // The same for a value of another form than expected.
    for (name, value) in [("SystemComponent", text("1")), ("SystemComponent", Value::Other), ("NoRemove", text("1")), ("ParentKeyName", Value::Other), ("Publisher", Value::Binary(vec![1]))] {
        let (memory, places) = sample();
        memory.program(&places.machine32, "Steam", &[(name, value.clone())]);
        assert_eq!(find(&programs::list(&memory, &places).unwrap(), "Steam").uninstall, None, "{name} {value:?}");
    }
    // A key that cannot be listed is an error, not a shorter list.
    let (memory, places) = sample();
    assert!(programs::list(&Broken(memory, "*"), &places).is_err());
    let (memory, places) = sample();
    assert_eq!(programs::is_gone(&memory, &places, Origin::Machine32, "Steam"), Ok(false));
    assert_eq!(programs::is_gone(&memory, &places, Origin::User, "Steam"), Ok(true));
    assert!(programs::is_gone(&Broken(memory, "DisplayName"), &places, Origin::Machine32, "Steam").is_err());
}

#[test]
fn this_application_does_not_remove_itself() {
    let (memory, places) = sample();
    memory.program(&places.user, "PlayvasClear", &[("DisplayName", text("PlayvasClear")), ("UninstallString", text(r#""C:\App\uninstall.exe""#))]);
    assert_eq!(programs::lock_of(find(&programs::list(&memory, &places).unwrap(), "PlayvasClear"), &variable), Some(Lock::NoUninstaller));
}

#[test]
fn programs_that_keep_personal_data_are_told_by_name_or_folder() {
    let keeps = |name: &str, command: &str, location: Option<&str>| {
        programs::keeps_personal_data(&Program { origin: Origin::User, key: "k".into(), name: name.into(), publisher: String::new(), version: String::new(), installed: None, size: None, location: location.map(Into::into), uninstall: Some(Uninstall::Command(command.into())) }, &variable)
    };
    let plain = r#""C:\App\u.exe""#;
    for name in [
        "카카오톡", "Telegram Desktop", "Google Chrome", "네이버 웨일", "Brave", "Mozilla Firefox (x64 ko)", "Microsoft OneDrive", "Microsoft 365 - ko-kr", "Mozilla Thunderbird", "Bitwarden", "Obsidian 1.10", "LDPlayer 9", "Steam", "캘린더 목록", "Battle.net", "MariaDB 11.8 (x64)", "DISCORD",
    ] {
        assert!(keeps(name, plain, None), "{name}");
    }
    for name in ["Git", "Notepad++ (64-bit x64)", "Blender", "Node.js", "반디캠", "팟플레이어-64비트", "Online Game", "Linework", "Wired Tool", "Arcade", "Edgecraft"] {
        assert!(!keeps(name, plain, None), "{name}");
    }
    // Named otherwise, but in a folder that tells.
    assert!(keeps("톡", r"C:\Program Files\Kakao\KakaoTalk\uninstall.exe", None));
    assert!(keeps("톡", plain, Some(r"C:\Program Files\Kakao\KakaoTalk\")));
    // Removed through a program that keeps saves: games of Steam and Blizzard.
    assert!(keeps("Some Game", r#""C:\Program Files (x86)\Steam\steam.exe" steam://uninstall/1"#, None));
    assert!(keeps("스타크래프트", r#""C:\ProgramData\Agent\Blizzard Uninstaller.exe" --uid=s1"#, None));
    for name in [
        "KakaoWork", "JANDI", "NAVER WORKS", "Cisco Webex", "微信", "DingTalk", "eM Client", "Proton Mail", "SeaMonkey", "Arc", "Pale Moon", "NordPass", "Sticky Password", "크롬", "카카오 톡", "팀즈", "한글 2022", "LDPlayer9", "KeePass2", "Outlook2019", "TelegramDesktop", "Chrome용", "Line2",
    ] {
        assert!(keeps(name, plain, None), "{name}");
    }
    for command in [
        r"C:\Kakao\KakaoTalk\bin\u.exe",
        r"C:\Google\Chrome\Application\158.0.1\Installer\setup.exe --uninstall",
        r"C:\Kakao\KakaoTalk\\u.exe",
        r#""C:\Kakao\KakaoTalk\.\u.exe""#,
        r#""C:\my.exe.d\KakaoTalk\u.exe""#,
    ] {
        assert!(keeps("톡", command, None), "{command}");
    }
    for location in [r"C:\Kakao\KakaoTalk\Application", r"C:\Kakao\KakaoTalk\ ", "C:/Kakao/KakaoTalk//"] {
        assert!(keeps("톡", plain, Some(location)), "{location}");
    }
    // Odd values do no harm.
    for odd in ["", "\"", ".exe", "İ.exe", "\u{1F600}", "\\\\\\", "\0"] {
        keeps(odd, odd, Some(odd));
    }
    // A folder further up says nothing: a game below Steam is not Steam.
    assert!(!keeps("Tool", r"C:\Steam\Tools\Tool\u.exe", None));
    assert!(!keeps("Tool", "", Some("")));
}

#[test]
fn listed_banking_helpers_can_be_removed_and_nothing_else_of_their_kind() {
    use playvas_clear_core::recommend;

    let program = |name: &str, file: &str| Program { origin: Origin::Machine32, key: "k".into(), name: name.into(), publisher: String::new(), version: String::new(), installed: None, size: None, location: None, uninstall: Some(Uninstall::Command(format!("\"{file}\""))) };
    for (name, file) in [
        ("AnySign4PC 1.1.5.0", r"C:\Program Files (x86)\SoftForum\XecureWeb\AnySign\uninst.exe"),
        ("nProtect Online Security V1.0(PFS)", r"C:\Program Files (x86)\INCAInternet UnInstall\nProtect Online Security\nProtectUninstaller.exe"),
        ("스마트공동인증", r"C:\Program Files (x86)\DreamSecurity\SmartCert\SmartCert_Uninstall.exe"),
    ] {
        let program = program(name, file);
        assert!(recommend::item_of(&program).is_some(), "{name}");
        assert_eq!(programs::lock_of(&program, &variable), None, "{name}");
    }
    for name in ["nProtect GameGuard", "nProtect Anti-Virus", "AnySign4PCx", "My AnySign4PC", "V3 Lite", "Veraportal", ""] {
        assert!(recommend::item_of(&program(name, r"C:\App\u.exe")).is_none(), "{name}");
    }
    // Listed by name, but what would run belongs to what protects the computer.
    assert_eq!(programs::lock_of(&program("AnySign4PC", r"C:\Program Files\AhnLab\V3\Uninst.exe"), &variable), Some(Lock::Security));
}

#[test]
fn a_second_registration_of_an_installer_product_is_removed_by_its_code() {
    let code = "{7B382909-B257-4F14-A338-F0A2A8F1FF7D}";
    let lock = |origin: Origin, command: &str, name: &str, publisher: &str, extra: &[(&str, Value)]| {
        let (memory, places) = sample();
        let place = if origin == Origin::User { &places.user } else { &places.machine };
        memory.program(place, "Surfshark 6.22.1999", &[("DisplayName", text("Surfshark")), ("Publisher", text("Surfshark")), ("UninstallString", text(command))]);
        memory.program(place, code, &[("DisplayName", text(name)), ("Publisher", text(publisher)), ("SystemComponent", Value::Number(1)), ("WindowsInstaller", Value::Number(1)), ("UninstallString", text(&format!("MsiExec.exe /I{code}")))]);
        memory.program(place, code, extra);
        let listed = programs::list(&memory, &places).unwrap();
        let program = listed.iter().find(|program| program.key == "Surfshark 6.22.1999").unwrap();
        programs::launch(program, &variable).map(|launch| launch.shown())
    };
    let good = format!("msiexec.exe /i {code} AI_UNINSTALLER_CTP=1");
    assert_eq!(lock(Origin::Machine, &good, "Surfshark", "Surfshark", &[]), Ok(format!(r#""D:\WinNT\System32\msiexec.exe" /x {code}"#)));
    for command in [
        format!("msiexec.exe /i {code} TRANSFORMS=evil.mst"),
        format!("msiexec.exe /i {code} A=1 /qn"),
        format!("msiexec.exe /i {code} PROP=12"),
        format!("msiexec.exe /i {code} {{00000000-1111-2222-3333-444444444444}}"),
        format!("msiexec.exe /p {code} A=1"),
        format!("evil.exe /i {code} A=1"),
        "msiexec.exe /i {00000000-1111-2222-3333-444444444444} A=1".to_string(),
    ] {
        assert_eq!(lock(Origin::Machine, &command, "Surfshark", "Surfshark", &[]), Err(Lock::Unclear), "{command}");
    }
    assert_eq!(lock(Origin::Machine, &good, "Other Product", "Surfshark", &[]), Err(Lock::Unclear));
    assert_eq!(lock(Origin::Machine, &good, "Surfshark", "Someone", &[]), Err(Lock::Unclear));
    assert_eq!(lock(Origin::Machine, &good, "Surfshark", "Surfshark", &[("NoRemove", Value::Number(1))]), Err(Lock::Unclear));
    assert_eq!(lock(Origin::Machine, &good, "Surfshark", "Surfshark", &[("WindowsInstaller", Value::Number(0))]), Err(Lock::Unclear));
    assert_eq!(lock(Origin::Machine, &good, "Surfshark", "Surfshark", &[("ParentKeyName", text("x"))]), Err(Lock::Unclear));
    assert_eq!(lock(Origin::Machine, &good, "Surfshark", "Surfshark", &[("ReleaseType", text("Hotfix"))]), Err(Lock::Unclear));
    // A registration of the user could name any product.
    assert_eq!(lock(Origin::User, &good, "Surfshark", "Surfshark", &[]), Err(Lock::Unclear));
}

#[test]
fn only_programs_of_the_nvidia_installer_are_removed_through_rundll32() {
    let lock = |place: fn(&Places) -> &(Hive, String), key: &str, name: &str, command: &str| {
        let (memory, places) = sample();
        memory.program(place(&places), key, &[("DisplayName", text(name)), ("Publisher", text("NVIDIA Corporation")), ("UninstallString", text(command))]);
        programs::launch(find(&programs::list(&memory, &places).unwrap(), name), &variable).map(|launch| launch.shown())
    };
    let machine: fn(&Places) -> &(Hive, String) = |places| &places.machine;
    let key = |package: &str| format!("{{B2FE1952-0186-46C3-BAEC-A80AA35AC5B8}}_{package}");
    let command = |package: &str| format!(r#""C:\WINDOWS\SysWOW64\RunDll32.EXE" "C:\Program Files\NVIDIA Corporation\Installer2\InstallerCore\NVI2.DLL",UninstallPackage {package}"#);
    for (package, name) in [("Display.NvApp", "NVIDIA App 11.0.9.585"), ("NVIDIABroadcast", "NVIDIA Broadcast 2.1.0"), ("FrameViewSdk", "NVIDIA FrameView SDK 1.9")] {
        assert_eq!(lock(machine, &key(package), name, &command(package)), Ok(format!(r#""D:\WinNT\SysWOW64\rundll32.exe" "C:\Program Files\NVIDIA Corporation\Installer2\InstallerCore\NVI2.DLL",UninstallPackage {package}"#)));
    }
    let app = "NVIDIA App";
    for (key, command) in [
        (key("Display.Driver"), command("Display.Driver")),
        (key("Display.NvApp"), command("Display.Driver")),
        (key("Display.NvApp"), command("NVIDIABroadcast")),
        ("Other".to_string(), command("Display.NvApp")),
        (key("Display.NvApp"), command("Display.NvApp & calc")),
        (key("Display.NvApp"), command("Display.NvApp").replace("NVI2.DLL", r"..\evil.DLL")),
        (key("Display.NvApp"), command("Display.NvApp").replace(r"C:\Program Files\", r"C:\Temp\")),
        (key("Display.NvApp"), command("Display.NvApp").replace("RunDll32", "evil")),
        (key("Display.NvApp"), command("Display.NvApp").replace("UninstallPackage", "Other")),
        (key("Display.NvApp"), "\"한".to_string()),
    ] {
        assert_eq!(lock(machine, &key, app, &command), Err(Lock::Unclear), "{key} {command}");
    }
    assert_eq!(lock(|places| &places.user, &key("Display.NvApp"), app, &command("Display.NvApp")), Err(Lock::Unclear));
    // A driver stays a driver, whatever its command.
    assert_eq!(lock(machine, &key("Display.NvApp"), "NVIDIA 그래픽 드라이버", &command("Display.NvApp")), Err(Lock::System));
}

/// The same reading through the real registry functions, below a key of
/// this application.
#[cfg(windows)]
#[test]
fn programs_are_read_from_the_real_registry_below_a_key_of_its_own() {
    use playvas_clear_core::startup::WindowsRegistry;

    let base = format!(r"Software\PlayvasClear\SelfTest\programs-{}", std::process::id());
    let registry = WindowsRegistry;
    registry.remove_own_tree(&base).unwrap();
    let places = Places::below(&base);
    let key = format!(r"{}\한글 프로그램", places.user.1);
    registry.set_text(Hive::User, &key, "DisplayName", "한글 프로그램").unwrap();
    registry.set_text(Hive::User, &key, "Publisher", "만든 곳").unwrap();
    registry.set_text(Hive::User, &key, "InstallDate", "20261129").unwrap();
    registry.set_text(Hive::User, &key, "UninstallString", r#""C:\Program Files\Sample\uninstall.exe" /S"#).unwrap();
    registry.set_number(Hive::User, &key, "EstimatedSize", 2_048).unwrap();
    let hidden = format!(r"{}\Hidden", places.machine.1);
    registry.set_text(Hive::User, &hidden, "DisplayName", "Hidden").unwrap();
    registry.set_number(Hive::User, &hidden, "SystemComponent", 1).unwrap();

    let listed = programs::list(&registry, &places).unwrap();
    assert_eq!(listed.len(), 1, "{listed:?}");
    let program = &listed[0];
    assert_eq!((program.name.as_str(), program.publisher.as_str(), program.origin), ("한글 프로그램", "만든 곳", Origin::User));
    assert_eq!((program.size, program.installed), (Some(2_048 * 1024), Some((2026, 11, 29))));
    assert_eq!(programs::lock_of(program, &variable), None);

    registry.remove_own_tree(&base).unwrap();
    assert!(!registry.key_exists(r"Software\PlayvasClear"));
}

/// Reading the real registrations must work and must not change them.
#[cfg(windows)]
#[test]
fn the_real_registrations_can_be_read() {
    use playvas_clear_core::startup::WindowsRegistry;

    let first = programs::list(&WindowsRegistry, &Places::windows()).unwrap();
    let second = programs::list(&WindowsRegistry, &Places::windows()).unwrap();
    assert_eq!(first, second);
    assert!(!first.is_empty());
    assert!(first.iter().all(|program| !program.name.is_empty()));
}

#[cfg(windows)]
#[test]
fn a_file_that_is_missing_or_really_is_another_one_is_not_started() {
    use playvas_clear_core::programs::{Launch, NotStarted, start};

    // Files that are no programs: even if one were let through, nothing
    // would run, and the outcome would be `Failed` instead.
    let directory = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(directory.path()).unwrap();
    let file = |path: &str| {
        let file = base.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"not a program").unwrap();
        Launch { file: file.to_string_lossy().into_owned(), arguments: String::new() }
    };
    let root = base.join("Root").to_string_lossy().into_owned();
    let variable = |name: &str| (name == "SystemRoot").then(|| root.clone());
    let outcome = |launch: &Launch, installer: bool| start(launch, installer, false, &variable).map(|_| ()).unwrap_err();

    let tool = file(r"Root\System32\tool.exe");
    assert_eq!(outcome(&tool, false), NotStarted::File);
    assert_eq!(outcome(&file(r"AhnLab\u.exe"), false), NotStarted::File);
    // An installer that is not the one of Windows.
    assert_eq!(outcome(&file(r"Root\System32\msiexec.exe"), true), NotStarted::File);
    assert_eq!(outcome(&Launch { file: base.join("none.exe").to_string_lossy().into_owned(), arguments: String::new() }, false), NotStarted::File);
    assert_eq!(outcome(&Launch { file: base.to_string_lossy().into_owned(), arguments: String::new() }, false), NotStarted::File);
    // Behind a link that does not show where it leads.
    let link = base.join("Plain");
    let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(link.to_string_lossy().trim_start_matches(r"\\?\")).arg(base.join("AhnLab").to_string_lossy().trim_start_matches(r"\\?\")).output().unwrap();
    assert!(made.status.success());
    assert_eq!(outcome(&Launch { file: link.join("u.exe").to_string_lossy().into_owned(), arguments: String::new() }, false), NotStarted::File);
}
