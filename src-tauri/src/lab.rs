//! Development laboratory commands. Compiled only with the `lab` feature.

use std::path::PathBuf;

/// Tells a laboratory build from a release by looking at the file. Other
/// texts of this module may be compiled away or compressed.
#[used]
static MARK: [u8; 28] = *b"PLAYVAS-CLEAR-LAB-BUILD-MARK";

/// Creates a small sample file in the temporary directory and starts
/// dragging it out of the window, so that dropping onto File Explorer or the
/// desktop can be tried without touching any real file.
#[tauri::command]
pub async fn lab_drag_out(app: tauri::AppHandle, window: tauri::Window) -> Result<String, String> {
    let dir = std::env::temp_dir().join("PlayvasClear-lab");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file: PathBuf = dir.join("PlayvasClear drag sample.txt");
    std::fs::write(&file, b"PlayvasClear drag-out sample\r\n").map_err(|e| e.to_string())?;

    let (sender, receiver) = std::sync::mpsc::channel();
    let shown = file.to_string_lossy().into_owned();
    app.run_on_main_thread(move || {
        let result = drag::start_drag(
            &window,
            drag::DragItem::Files(vec![file]),
            drag::Image::Raw(Vec::new()),
            |_, _| {},
            drag::Options::default(),
        );
        let _ = sender.send(result.map_err(|e| e.to_string()));
    })
    .map_err(|e| e.to_string())?;
    receiver.recv().map_err(|e| e.to_string())??;
    Ok(shown)
}

fn argument_after(flag: &str) -> Option<String> {
    let mut args = std::env::args();
    args.find(|arg| arg == flag)?;
    args.next()
}

/// The directory to scan when the application was started as
/// `--selftest <directory> --selftest-out <report file>`.
#[tauri::command]
pub fn selftest_config() -> Option<String> {
    argument_after("--selftest")
}

/// Whether the self-test should drive the real user interface instead of
/// calling the commands directly (`--selftest-ui`).
#[tauri::command]
pub fn selftest_ui() -> bool {
    std::env::args().any(|arg| arg == "--selftest-ui")
}

/// Appends one line to the heartbeat log next to the report. The log shows
/// how far the user interface got if it stops responding.
#[tauri::command]
pub fn selftest_beat(line: String) {
    use std::io::Write;
    if let Some(path) = argument_after("--selftest-out") {
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(format!("{path}.beat")) {
            let _ = writeln!(file, "{line}");
        }
    }
}

/// Whether the self-test should drive the cache cleanup screen against the
/// made-up profile (`--selftest-clean`).
#[tauri::command]
pub fn selftest_clean() -> bool {
    std::env::args().any(|arg| arg == "--selftest-clean")
}

/// The directory of the made-up profile, if one is in use.
#[tauri::command]
pub fn selftest_sandbox() -> Option<String> {
    std::env::var("PLAYVAS_CLEAR_SANDBOX").ok()
}

/// Takes files a self-test moved to the Recycle Bin back out of it, so that
/// nothing of the test stays there. Returns how many came back.
#[tauri::command]
pub fn lab_restore(paths: Vec<String>) -> Result<usize, String> {
    let locations: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    playvas_clear_core::recycle::restore(&locations).map(|report| report.restored.len()).map_err(|err| err.to_string())
}

/// Stores the report of the automated self-test and quits.
#[tauri::command]
pub fn selftest_done(app: tauri::AppHandle, report: String) {
    if let Some(path) = argument_after("--selftest-out") {
        let _ = std::fs::write(path, report);
    }
    app.exit(0);
}

/// In self-test mode the window stays hidden; a watchdog ends the process if
/// the test does not finish, so that no invisible instance is left behind.
pub fn start_selftest_watchdog() -> bool {
    if argument_after("--selftest").is_none() {
        return false;
    }
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(180));
        std::process::exit(3);
    });
    true
}

/// The directory of the made-up profile, if one is in use.
pub fn sandbox_dir() -> Option<PathBuf> {
    std::env::var_os("PLAYVAS_CLEAR_SANDBOX").map(PathBuf::from)
}

/// A made-up user profile for self-tests. When `PLAYVAS_CLEAR_SANDBOX` names
/// a directory, cleanup rules and the protected list are evaluated against a
/// profile inside it instead of the real one, so that the removal path can
/// be exercised end to end without touching real files.
pub fn sandbox_environment() -> Option<playvas_clear_core::env::Env> {
    let base = std::path::PathBuf::from(std::env::var_os("PLAYVAS_CLEAR_SANDBOX")?);
    let profile = base.join("Users").join("me");
    let text = |path: std::path::PathBuf| path.to_string_lossy().into_owned();
    Some(playvas_clear_core::env::Env::from_pairs([
        ("SystemRoot", text(base.join("Windows"))),
        ("ProgramFiles", text(base.join("Program Files"))),
        ("ProgramData", text(base.join("ProgramData"))),
        ("USERPROFILE", text(profile.clone())),
        ("LOCALAPPDATA", text(profile.join("AppData").join("Local"))),
        ("APPDATA", text(profile.join("AppData").join("Roaming"))),
    ]))
}

/// Registers made-up startup programs below the key of the self-test, so
/// that turning them on and off can be exercised without touching the real
/// startup settings. Only available with a made-up profile.
#[tauri::command]
pub fn lab_startup_seed() -> Result<(), String> {
    if sandbox_environment().is_none() {
        return Err("no made-up profile".to_string());
    }
    #[cfg(windows)]
    {
        use playvas_clear_core::startup::{Places, Registry, WindowsRegistry};
        let registry = WindowsRegistry;
        registry.remove_own_tree(crate::startup_cmd::SELFTEST_KEY)?;
        let places = Places::below(crate::startup_cmd::SELFTEST_KEY, None, None);
        registry.set_text(places.user_run.0, &places.user_run.1, "Sample Chat", r#""C:\Program Files\Sample\chat.exe" --tray"#)?;
        registry.set_text(places.user_run.0, &places.user_run.1, "Sample Updater ", r"C:\Tools\Sample Updater\update.exe /background")?;
        registry.set_binary(places.user_approved.0, &format!(r"{}\Run", places.user_approved.1), "Sample Updater ", &[3, 0, 0, 0, 0x7D, 0x19, 0xE5, 0x65, 0x46, 0xE1, 0xDC, 0x01])?;
        registry.set_text(places.user_run.0, &places.user_run.1, "Sample Guard", r#""C:\Program Files\Windows Defender\guard.exe""#)?;
        registry.set_text(places.machine_run.0, &places.machine_run.1, "Sample Driver", r"%SystemRoot%\System32\sample.exe")?;
        registry.set_text(places.machine_run32.0, &places.machine_run32.1, "SmartCert", r"C:\Program Files (x86)\DreamSecurity\SmartCert\SmartCert.exe")?;
        for (name, kind) in [("nossvc", 0x10), ("WinDefend", 0x10)] {
            let key = format!(r"{}\Services\{name}", crate::startup_cmd::SELFTEST_KEY);
            registry.set_text(playvas_clear_core::startup::Hive::User, &key, "ImagePath", r#""C:\Program Files (x86)\INCAInternet\nProtect Online Security\nossvc.exe" /SVC"#)?;
            registry.set_number(playvas_clear_core::startup::Hive::User, &key, "Type", kind)?;
            registry.set_number(playvas_clear_core::startup::Hive::User, &key, "Start", 2)?;
        }
    }
    Ok(())
}

/// Removes what [`lab_startup_seed`] created, with the keys above it that are empty then.
#[tauri::command]
pub fn lab_startup_clear() -> Result<(), String> {
    #[cfg(windows)]
    playvas_clear_core::startup::WindowsRegistry.remove_own_tree(crate::startup_cmd::SELFTEST_KEY)?;
    Ok(())
}

/// Plays the uninstaller of a made-up program: started by the self-test as
/// `uninstall.exe --lab-uninstall <key>`, it removes that made-up
/// registration and ends without opening a window.
pub fn acted_as_uninstaller() -> bool {
    let Some(_key) = argument_after("--lab-uninstall") else {
        return false;
    };
    #[cfg(windows)]
    if sandbox_environment().is_some() && matches!(_key.as_str(), "Sample One" | "Sample Cloud" | "Sample Messenger" | "Sample Cloud Messenger" | "AnySign4PC Sample") {
        // Later than its start, as uninstallers are.
        std::thread::sleep(std::time::Duration::from_millis(700));
        let _ = playvas_clear_core::startup::WindowsRegistry.remove_own_tree(&format!(r"{}\User\{_key}", crate::programs_cmd::SELFTEST_KEY));
    }
    true
}

/// Registers made-up programs below the key of the self-test. Their
/// uninstaller is a copy of this application that only removes such a
/// registration. Only available with a made-up profile.
#[tauri::command]
pub fn lab_programs_seed() -> Result<(), String> {
    let Some(env) = sandbox_environment() else {
        return Err("no made-up profile".to_string());
    };
    #[cfg(windows)]
    {
        use playvas_clear_core::programs::Places;
        use playvas_clear_core::startup::WindowsRegistry;
        let own = std::env::current_exe().map_err(|err| err.to_string())?;
        let app = own.with_file_name("Sample App");
        let cloud = env.path("USERPROFILE").ok_or("no profile")?.join("OneDrive").join("Sample Tool");
        let registry = WindowsRegistry;
        registry.remove_own_tree(crate::programs_cmd::SELFTEST_KEY)?;
        let places = Places::below(crate::programs_cmd::SELFTEST_KEY);
        for directory in [&app, &cloud] {
            std::fs::create_dir_all(directory).map_err(|err| err.to_string())?;
            std::fs::copy(&own, directory.join("uninstall.exe")).map_err(|err| err.to_string())?;
        }
        let command = |directory: &std::path::Path, key: &str| format!(r#""{}" --lab-uninstall "{key}""#, directory.join("uninstall.exe").display());
        for (name, command) in [
            ("Sample One", command(&app, "Sample One")),
            ("Sample Cloud", command(&cloud, "Sample Cloud")),
            ("Sample Messenger", command(&app, "Sample Messenger")),
            ("Sample Cloud Messenger", command(&cloud, "Sample Cloud Messenger")),
            ("AnySign4PC Sample", command(&app, "AnySign4PC Sample")),
            // Its uninstaller ends without removing anything.
            ("Sample Stays", command(&app, "Nothing")),
            ("Sample Missing", format!(r#""{}""#, app.join("none.exe").display())),
            ("Sample Runtime", command(&app, "Sample One")),
            ("Sample Shell", r"C:\Windows\System32\cmd.exe /c exit".to_string()),
        ] {
            let key = format!(r"{}\{name}", places.user.1);
            registry.set_text(places.user.0, &key, "DisplayName", name)?;
            registry.set_text(places.user.0, &key, "UninstallString", &command)?;
        }
    }
    let _ = env;
    Ok(())
}

/// Changes the registered command of a made-up program behind the list.
#[tauri::command]
pub fn lab_programs_change() -> Result<(), String> {
    if sandbox_environment().is_none() {
        return Err("no made-up profile".to_string());
    }
    #[cfg(windows)]
    playvas_clear_core::startup::WindowsRegistry.set_text(
        playvas_clear_core::startup::Hive::User,
        &format!(r"{}\User\Sample Stays", crate::programs_cmd::SELFTEST_KEY),
        "UninstallString",
        r#""C:\Other\uninstall.exe""#,
    )?;
    Ok(())
}

/// Removes what [`lab_programs_seed`] registered.
#[tauri::command]
pub fn lab_programs_clear() -> Result<(), String> {
    if sandbox_environment().is_none() {
        return Err("no made-up profile".to_string());
    }
    #[cfg(windows)]
    playvas_clear_core::startup::WindowsRegistry.remove_own_tree(crate::programs_cmd::SELFTEST_KEY)?;
    Ok(())
}
