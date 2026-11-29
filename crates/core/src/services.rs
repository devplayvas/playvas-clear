//! Services of banking helpers that start with Windows.
//!
//! Only services named here are read or changed, and only between starting
//! with Windows and starting on demand. A service that runs goes on running
//! until the next start of the computer.

use crate::startup::{self, Hive, Registry, Value};

pub const AUTOMATIC: u32 = 2;
pub const ON_DEMAND: u32 = 3;

/// A known service: its name, and what follows the program directory in its path.
struct Known {
    name: &'static str,
    shown: &'static str,
    publisher: &'static str,
    program: &'static str,
}

const KNOWN: [Known; 2] = [
    Known { name: "AnySign4PC Launcher", shown: "AnySign4PC Launcher", publisher: "HANCOM WITH Inc.", program: r"softforum\xecureweb\anysign\dll\anysign4pclauncher.exe" },
    Known { name: "nossvc", shown: "nProtect Online Security", publisher: "INCA Internet Co., Ltd.", program: r"incainternet\nprotect online security\nossvc.exe" },
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Service {
    pub name: &'static str,
    pub shown: &'static str,
    pub publisher: &'static str,
    /// The program it runs.
    pub file: String,
    pub start: u32,
}

impl Service {
    pub fn is_enabled(&self) -> bool {
        self.start == AUTOMATIC
    }
}

/// What changes the start type of a service.
pub trait Control {
    fn set_start(&self, name: &str, start: u32) -> Result<(), String>;
}

/// The key Windows keeps services below.
pub fn windows_base() -> (Hive, String) {
    (Hive::Machine, r"SYSTEM\CurrentControlSet\Services".to_string())
}

/// One of the known services, if it is installed as it is known: an own
/// process, the expected program, and a start type this module changes.
pub fn find(registry: &dyn Registry, base: &(Hive, String), name: &str) -> Option<Service> {
    let known = KNOWN.iter().find(|known| known.name == name)?;
    let key = format!(r"{}\{}", base.1, known.name);
    let number = |value: &str| match registry.get(base.0, &key, value) {
        Ok(Some(Value::Number(number))) => Some(number),
        _ => None,
    };
    let Ok(Some(Value::Text(command))) = registry.get(base.0, &key, "ImagePath") else { return None };
    let file = startup::literal_target(&command)?.to_string_lossy().into_owned();
    let start = number("Start").filter(|start| [AUTOMATIC, ON_DEMAND].contains(start))?;
    (number("Type") == Some(0x10) && startup::is_program(&file, known.program)).then_some(Service {
        name: known.name,
        shown: known.shown,
        publisher: known.publisher,
        file,
        start,
    })
}

pub fn list(registry: &dyn Registry, base: &(Hive, String)) -> Vec<Service> {
    KNOWN.iter().filter_map(|known| find(registry, base, known.name)).collect()
}

/// Changes the start type of a known service from one of the two to the
/// other, if it still is what `from` says.
pub fn replace(registry: &dyn Registry, base: &(Hive, String), control: &dyn Control, name: &str, from: u32, to: u32) -> Result<(), startup::Refusal> {
    use startup::Refusal;
    let service = find(registry, base, name).ok_or(Refusal::Missing)?;
    if ![AUTOMATIC, ON_DEMAND].contains(&to) {
        return Err(Refusal::UnknownRecord);
    }
    if service.start != from {
        return Err(Refusal::Changed);
    }
    control.set_start(service.name, to).map_err(Refusal::Failed)?;
    match find(registry, base, name) {
        Some(now) if now.start == to => Ok(()),
        _ => Err(Refusal::Failed("the service was not changed".to_string())),
    }
}

/// The services of this computer.
#[cfg(windows)]
pub struct WindowsServices;

#[cfg(windows)]
impl Control for WindowsServices {
    fn set_start(&self, name: &str, start: u32) -> Result<(), String> {
        use windows::Win32::System::Services::{ChangeServiceConfigW, CloseServiceHandle, OpenSCManagerW, OpenServiceW, SC_MANAGER_CONNECT, SERVICE_CHANGE_CONFIG, SERVICE_NO_CHANGE, SERVICE_ERROR, SERVICE_START_TYPE, ENUM_SERVICE_TYPE};
        use windows::core::PCWSTR;

        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: the handles are closed again; the name is terminated.
        unsafe {
            let manager = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT).map_err(|err| err.message())?;
            let result = OpenServiceW(manager, PCWSTR(name.as_ptr()), SERVICE_CHANGE_CONFIG).and_then(|service| {
                // Everything but the start type stays as it is.
                let result = ChangeServiceConfigW(
                    service,
                    ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
                    SERVICE_START_TYPE(start),
                    SERVICE_ERROR(SERVICE_NO_CHANGE),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    None,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    PCWSTR::null(),
                );
                let _ = CloseServiceHandle(service);
                result
            });
            let _ = CloseServiceHandle(manager);
            result.map_err(|err| err.message())
        }
    }
}
