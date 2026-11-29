//! Changes that need administrator rights.
//!
//! The application starts itself once more with those rights, hands over a
//! list of changes and ends; the window never runs with them. A change is of
//! the form "if it is this, make it that". What it is about is looked up and
//! judged again here: the list that was handed over is trusted with nothing.

use serde::{Deserialize, Serialize};

use crate::env::Env;
use crate::services::{self, Control};
use crate::startup::{self, Hive, Key, Places, Refusal, Registry, Scope, Source};

/// The argument that makes the application do this instead of opening a window.
pub const FLAG: &str = "--elevated-changes";

/// The same in a self-test, which never works on anything real.
pub const SELFTEST_FLAG: &str = "--elevated-selftest";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Job {
    /// The record of a startup program of all users.
    Record { source: String, name: String, from: Option<Vec<u8>>, to: Option<Vec<u8>> },
    /// The start type of a known service.
    Service { name: String, from: u32, to: u32 },
}

/// More changes than there can be in one go are no list this made.
const MOST: usize = 64;

/// The list as one argument without a character that would need quoting.
pub fn encode(jobs: &[Job]) -> String {
    serde_json::to_vec(jobs).unwrap_or_default().iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn decode(text: &str) -> Option<Vec<Job>> {
    if text.is_empty() || text.len() % 2 != 0 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let bytes: Vec<u8> = (0..text.len() / 2).map(|at| u8::from_str_radix(&text[at * 2..at * 2 + 2], 16)).collect::<Result<_, _>>().ok()?;
    let jobs: Vec<Job> = serde_json::from_slice(&bytes).ok()?;
    (!jobs.is_empty() && jobs.len() <= MOST).then_some(jobs)
}

/// Where the changes are made.
pub struct Target<'a> {
    pub registry: &'a dyn Registry,
    pub places: &'a Places,
    pub services: &'a (Hive, String),
    pub control: &'a dyn Control,
    pub env: &'a Env,
}

/// Makes one change, if the entry is registered and may be switched.
pub fn apply(job: &Job, target: &Target) -> Result<(), Refusal> {
    let variable = |name: &str| target.env.get(name).map(str::to_string);
    match job {
        Job::Record { source, name, from, to } => {
            let source = match source.as_str() {
                "run" => Source::Run,
                "run32" => Source::Run32,
                "folder" => Source::Folder,
                _ => return Err(Refusal::Missing),
            };
            let key = Key { scope: Scope::Machine, source, name: name.clone() };
            let entry = startup::list(target.registry, target.places, &variable).into_iter().find(|entry| entry.key == key).ok_or(Refusal::Missing)?;
            if let Some(lock) = startup::lock_of(&entry, target.env.path("SystemRoot").as_deref(), &variable) {
                return Err(Refusal::Locked(lock));
            }
            if matches!(entry.state, startup::State::Unknown { .. }) {
                return Err(Refusal::UnknownRecord);
            }
            startup::replace(target.registry, target.places, &key, from.as_deref(), to.as_deref()).map(|_| ())
        }
        Job::Service { name, from, to } => services::replace(target.registry, target.services, target.control, name, *from, *to),
    }
}

/// Starts this application once more to make the changes, and waits for it.
/// `elevate` asks for administrator rights; only self-tests go without.
/// `Err(true)` says that the request for them was declined.
#[cfg(windows)]
pub fn run(jobs: &[Job], elevate: bool) -> Result<(), bool> {
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::System::Threading::{INFINITE, WaitForSingleObject};
    use windows::Win32::UI::Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::core::PCWSTR;

    let own = std::env::current_exe().map_err(|_| false)?;
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (verb, file, arguments) = (wide(if elevate { "runas" } else { "open" }), wide(&own.to_string_lossy()), wide(&format!("{} {}", if elevate { FLAG } else { SELFTEST_FLAG }, encode(jobs))));
    std::thread::spawn(move || {
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI | SEE_MASK_NOCLOSEPROCESS,
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(arguments.as_ptr()),
            nShow: 0,
            ..Default::default()
        };
        // SAFETY: the texts are terminated and outlive the call; the handle
        // is closed again and COM is left if it was entered.
        unsafe {
            let entered = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let result = ShellExecuteExW(&mut info).map_err(|err| err.code() == ERROR_CANCELLED.to_hresult());
            if result.is_ok() && !info.hProcess.is_invalid() {
                // To its end: a change made later would not be known of.
                // What became of it is read from the settings themselves.
                WaitForSingleObject(info.hProcess, INFINITE);
                let _ = CloseHandle(info.hProcess);
            }
            if entered {
                CoUninitialize();
            }
            result
        }
    })
    .join()
    .unwrap_or(Err(false))
}

#[cfg(not(windows))]
pub fn run(_: &[Job], _: bool) -> Result<(), bool> {
    Err(false)
}
