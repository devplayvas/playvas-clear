//! What the optimization screen reads about the computer, and running the
//! drive optimizer of Windows. Everything here only reads, except
//! `optimize_drives`, which runs `defrag.exe` of the system directory with
//! administrator rights and fixed arguments.

use std::collections::HashMap;
use std::path::Path;

/// Memory in use and in all, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memory {
    pub used: u64,
    pub total: u64,
}

/// What the signature of a file says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signature {
    /// Signed, and the signature holds.
    Valid,
    /// Not signed in the file itself. Files of Windows are often signed in
    /// a catalog instead, which is not looked at.
    Unsigned,
    /// Signed, but the signature does not hold: changed since it was signed,
    /// or revoked.
    Invalid,
    /// Not told: the file could not be read, or Windows could not check it.
    Unknown,
}

/// What a result of `WinVerifyTrust` says.
pub fn signature_of(result: i32) -> Signature {
    // The codes as Windows defines them.
    const NO_SIGNATURE: u32 = 0x800B_0100;
    const FORM_UNKNOWN: u32 = 0x800B_0003;
    // A missing certificate of the chain or root (only the cache is used,
    // not the internet) or an expired one without a time stamp is no sign
    // of a bad file: those are told as unknown.
    const NOT_HOLDING: [u32; 5] = [
        0x8009_6010, // TRUST_E_BAD_DIGEST
        0x8009_6004, // TRUST_E_CERT_SIGNATURE
        0x800B_010C, // CERT_E_REVOKED
        0x800B_0111, // TRUST_E_EXPLICIT_DISTRUST
        0x800B_010D, // CERT_E_UNTRUSTEDTESTROOT
    ];
    match result as u32 {
        0 => Signature::Valid,
        // A script or another kind of file that has no place for a signature.
        NO_SIGNATURE | FORM_UNKNOWN => Signature::Unsigned,
        code if NOT_HOLDING.contains(&code) => Signature::Invalid,
        _ => Signature::Unknown,
    }
}

/// Seconds since 1970 of a time as events write it, `2026-12-04T11:37:28.8897055Z`.
/// Only that form, in UTC, is accepted.
pub fn parse_utc(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() < 20 || bytes[4] != b'-' || bytes[7] != b'-' || bytes[10] != b'T' || bytes[13] != b':' || bytes[16] != b':' || !text.ends_with('Z') {
        return None;
    }
    let number = |from: usize, to: usize| -> Option<i64> { text.get(from..to)?.parse::<i64>().ok() };
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    // Days from the civil date (proleptic Gregorian calendar).
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = shifted.div_euclid(400);
    let of_era = shifted - era * 400;
    let of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let of_cycle = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    let days = era * 146_097 + of_cycle - 719_468;
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// The texts of the `<Data>` elements of an event, in order.
fn data_of(xml: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<Data>") {
        rest = &rest[start + 6..];
        let Some(end) = rest.find("</Data>") else { break };
        found.push(&rest[..end]);
        rest = &rest[end + 7..];
    }
    found
}

/// Drive letter and time of an event of the drive optimizer saying that it
/// finished (event 258 of `Microsoft-Windows-Defrag`). Its first data is the
/// task in the language of Windows, the second the volume as `(C:)`, or with
/// its label in front, `Data (D:)`.
pub fn defrag_event(xml: &str) -> Option<(char, i64)> {
    let data = data_of(xml);
    let volume = data.get(1)?.trim();
    let inner = volume.get(volume.rfind('(')?..)?.strip_prefix('(')?.strip_suffix(":)")?;
    let mut letters = inner.chars();
    let letter = letters.next().filter(char::is_ascii_alphabetic)?.to_ascii_uppercase();
    if letters.next().is_some() {
        return None;
    }
    let start = xml.find("SystemTime='").map(|at| at + 12).or_else(|| xml.find("SystemTime=\"").map(|at| at + 12))?;
    let end = start + xml[start..].find(['\'', '"'])?;
    Some((letter, parse_utc(&xml[start..end])?))
}

/// The latest time each drive was optimized, from events newest first.
pub fn last_optimized<'a>(events: impl IntoIterator<Item = &'a str>) -> HashMap<char, i64> {
    let mut latest = HashMap::new();
    for (letter, time) in events.into_iter().filter_map(defrag_event) {
        latest.entry(letter).and_modify(|known: &mut i64| *known = (*known).max(time)).or_insert(time);
    }
    latest
}

/// The events of the drive optimizer that tell a finished run, newest first.
#[cfg(windows)]
pub fn defrag_events(limit: usize) -> Result<Vec<String>, String> {
    use windows::Win32::System::EventLog::{EVT_HANDLE, EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection, EvtRender, EvtRenderEventXml};
    use windows::core::w;

    let mut found = Vec::new();
    // SAFETY: every handle that is opened is closed; buffers are passed with
    // their sizes and only the part that was written is read.
    unsafe {
        let query = EvtQuery(None, w!("Application"), w!("*[System[Provider[@Name='Microsoft-Windows-Defrag'] and EventID=258]]"), EvtQueryChannelPath.0 | EvtQueryReverseDirection.0).map_err(|err| err.message())?;
        'read: while found.len() < limit {
            let mut handles = [0isize; 16];
            let mut returned = 0u32;
            if EvtNext(query, &mut handles, 2_000, 0, &mut returned).is_err() {
                break;
            }
            let returned = (returned as usize).min(handles.len());
            for (at, &handle) in handles[..returned].iter().enumerate() {
                let event = EVT_HANDLE(handle);
                let mut used = 0u32;
                let mut count = 0u32;
                // Asked for the size first.
                let _ = EvtRender(None, event, EvtRenderEventXml.0, 0, None, &mut used, &mut count);
                let mut buffer = vec![0u16; (used as usize).div_ceil(2) + 1];
                let rendered = EvtRender(None, event, EvtRenderEventXml.0, (buffer.len() * 2) as u32, Some(buffer.as_mut_ptr().cast()), &mut used, &mut count);
                let _ = EvtClose(event);
                if rendered.is_ok() {
                    let units = (used as usize / 2).min(buffer.len());
                    let end = buffer[..units].iter().position(|&unit| unit == 0).unwrap_or(units);
                    found.push(String::from_utf16_lossy(&buffer[..end]));
                }
                if found.len() >= limit {
                    // The handles not looked at yet are closed too; those before were closed above.
                    for &rest in &handles[at + 1..returned] {
                        let _ = EvtClose(EVT_HANDLE(rest));
                    }
                    break 'read;
                }
            }
        }
        let _ = EvtClose(query);
    }
    Ok(found)
}

#[cfg(not(windows))]
pub fn defrag_events(_limit: usize) -> Result<Vec<String>, String> {
    Err("not available".to_string())
}

#[cfg(windows)]
pub fn memory() -> Option<Memory> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: the structure is passed with its size set, as required.
    unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
    (status.ullTotalPhys > 0).then(|| Memory { used: status.ullTotalPhys.saturating_sub(status.ullAvailPhys), total: status.ullTotalPhys })
}

#[cfg(not(windows))]
pub fn memory() -> Option<Memory> {
    None
}

/// Whether the computer has a battery; `None` if Windows does not know.
#[cfg(windows)]
pub fn battery() -> Option<bool> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: the structure is filled by the call.
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    battery_of(status.BatteryFlag)
}

#[cfg(not(windows))]
pub fn battery() -> Option<bool> {
    None
}

/// 128 means "no system battery", 255 "unknown status".
pub fn battery_of(flag: u8) -> Option<bool> {
    match flag {
        255 => None,
        flag => Some(flag & 128 == 0),
    }
}

/// Checks the signature embedded in a file, without asking the network.
#[cfg(windows)]
pub fn signature(path: &Path) -> Signature {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Security::WinTrust::{
        WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOCATION_CHECK_NONE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE, WinVerifyTrust,
    };
    use windows::core::PCWSTR;

    let file: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut info = WINTRUST_FILE_INFO { cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32, pcwszFilePath: PCWSTR(file.as_ptr()), ..Default::default() };
    // SAFETY: zero is a valid start for every field; the ones used are set below.
    let mut data: WINTRUST_DATA = unsafe { std::mem::zeroed() };
    data.cbStruct = size_of::<WINTRUST_DATA>() as u32;
    data.dwUIChoice = WTD_UI_NONE;
    data.fdwRevocationChecks = WTD_REVOKE_NONE;
    data.dwUnionChoice = WTD_CHOICE_FILE;
    data.Anonymous.pFile = &mut info;
    data.dwStateAction = WTD_STATEACTION_VERIFY;
    data.dwProvFlags = WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE;
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: the structures and the path outlive both calls; the state the
    // first call keeps is released by the second.
    let result = unsafe { WinVerifyTrust(HWND(std::ptr::null_mut()), &mut action, (&raw mut data).cast()) };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    unsafe { WinVerifyTrust(HWND(std::ptr::null_mut()), &mut action, (&raw mut data).cast()) };
    signature_of(result)
}

#[cfg(not(windows))]
pub fn signature(_path: &Path) -> Signature {
    Signature::Unsigned
}

/// Why the drive optimizer did not run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotRun {
    /// The request for administrator rights was declined.
    Declined,
    Failed(String),
}

/// The arguments of the drive optimizer for the given drives: each as `C:`,
/// then `/O`, which trims a solid-state drive and defragments a hard disk, as
/// Windows itself does on its schedule. `None` unless each is a letter.
pub fn defrag_arguments(letters: &[char]) -> Option<String> {
    if letters.is_empty() || !letters.iter().all(char::is_ascii_alphabetic) {
        return None;
    }
    let mut drives: Vec<char> = letters.iter().map(char::to_ascii_uppercase).collect();
    drives.sort_unstable();
    drives.dedup();
    Some(drives.iter().map(|letter| format!("{letter}: ")).collect::<String>() + "/O")
}

/// Runs the drive optimizer of Windows on the given drives with
/// administrator rights, which it needs, and waits for it. Windows asks the
/// user once. Its exit code says nothing (it is 0 also when it was refused):
/// whether a drive was optimized is read from its events afterwards.
#[cfg(windows)]
pub fn optimize_drives(letters: &[char]) -> Result<(), NotRun> {
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
    use windows::Win32::System::Threading::{INFINITE, WaitForSingleObject};
    use windows::Win32::UI::Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::core::PCWSTR;

    let arguments = defrag_arguments(letters).ok_or_else(|| NotRun::Failed("invalid drive".to_string()))?;
    let mut buffer = [0u16; 260];
    // SAFETY: the buffer is passed with its length.
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(NotRun::Failed("the system directory is not known".to_string()));
    }
    let program = Path::new(&String::from_utf16_lossy(&buffer[..length])).join("defrag.exe");
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (verb, file, arguments) = (wide("runas"), wide(&program.to_string_lossy()), wide(&arguments));
    std::thread::spawn(move || {
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI | SEE_MASK_NOCLOSEPROCESS,
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(arguments.as_ptr()),
            // Hidden: it is a console program.
            nShow: 0,
            ..Default::default()
        };
        // SAFETY: the texts are terminated and outlive the call; the handle
        // is closed again and COM is left if it was entered.
        unsafe {
            let entered = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let result = ShellExecuteExW(&mut info).map_err(|err| if err.code() == ERROR_CANCELLED.to_hresult() { NotRun::Declined } else { NotRun::Failed(err.message()) });
            if result.is_ok() && !info.hProcess.is_invalid() {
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
    .unwrap_or_else(|_| Err(NotRun::Failed("stopped".to_string())))
}

#[cfg(not(windows))]
pub fn optimize_drives(_letters: &[char]) -> Result<(), NotRun> {
    Err(NotRun::Failed("not available".to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVENT: &str = "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='Microsoft-Windows-Defrag'/><EventID Qualifiers='0'>258</EventID><TimeCreated SystemTime='2026-12-04T11:37:28.8897055Z'/><Channel>Application</Channel></System><EventData><Data>조각 모음</Data><Data>(E:)</Data><Binary>00</Binary></EventData></Event>";

    #[test]
    fn times_of_events_are_read_in_utc() {
        assert_eq!(parse_utc("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_utc("2026-12-04T11:37:28.8897055Z"), Some(1_796_384_248));
        assert_eq!(parse_utc("2024-02-29T00:00:00Z"), Some(1_709_164_800));
        assert_eq!(parse_utc("2026-12-04 11:37:28Z"), None);
        assert_eq!(parse_utc("2026-13-04T11:37:28Z"), None);
        assert_eq!(parse_utc("2026-12-04T11:37:28+09:00"), None);
    }

    #[test]
    fn a_finished_run_names_its_drive_and_time() {
        assert_eq!(defrag_event(EVENT), Some(('E', 1_796_384_248)));
        assert_eq!(defrag_event(&EVENT.replace("(E:)", "(c:)")), Some(('C', 1_796_384_248)));
        // A label in front of the letter is passed over.
        assert_eq!(defrag_event(&EVENT.replace("(E:)", "LaCie (G:)")), Some(('G', 1_796_384_248)));
        // A volume without a letter, or a different form, says nothing.
        assert_eq!(defrag_event(&EVENT.replace("(E:)", "(GH:)")), None);
        assert_eq!(defrag_event(&EVENT.replace("(E:)", "G:")), None);
        assert_eq!(defrag_event(&EVENT.replace("(E:)", "(\\\\?\\Volume{1}\\)")), None);
        assert_eq!(defrag_event(&EVENT.replace("<Data>(E:)</Data>", "")), None);
        assert_eq!(defrag_event(&EVENT.replace("SystemTime='2026-12-04T11:37:28.8897055Z'", "")), None);
    }

    #[test]
    fn the_latest_run_of_each_drive_counts() {
        let older = EVENT.replace("2026-12-04T11", "2026-11-20T11");
        let other = EVENT.replace("(E:)", "(C:)");
        let latest = last_optimized([older.as_str(), EVENT, other.as_str(), "nonsense"]);
        assert_eq!(latest.len(), 2);
        assert_eq!(latest[&'E'], 1_796_384_248);
        assert_eq!(latest[&'C'], 1_796_384_248);
    }

    #[test]
    fn the_optimizer_is_given_letters_only() {
        assert_eq!(defrag_arguments(&['c']).as_deref(), Some("C: /O"));
        assert_eq!(defrag_arguments(&['D', 'c', 'd']).as_deref(), Some("C: D: /O"));
        assert_eq!(defrag_arguments(&[]), None);
        assert_eq!(defrag_arguments(&['C', '/']), None);
        assert_eq!(defrag_arguments(&['1']), None);
    }

    #[test]
    fn only_a_signature_that_does_not_hold_is_called_so() {
        let code = |value: u32| value as i32;
        assert_eq!(signature_of(0), Signature::Valid);
        assert_eq!(signature_of(code(0x800B_0100)), Signature::Unsigned);
        // A script cannot hold a signature of this kind.
        assert_eq!(signature_of(code(0x800B_0003)), Signature::Unsigned);
        assert_eq!(signature_of(code(0x8009_6010)), Signature::Invalid);
        assert_eq!(signature_of(code(0x800B_010C)), Signature::Invalid);
        // A file that could not be read is not called forged.
        assert_eq!(signature_of(code(0x8009_2003)), Signature::Unknown);
        assert_eq!(signature_of(code(0x8007_0005)), Signature::Unknown);
        assert_eq!(signature_of(code(0x800B_010A)), Signature::Unknown);
        assert_eq!(signature_of(code(0x800B_0101)), Signature::Unknown);
        assert_eq!(signature_of(code(0x800B_0109)), Signature::Unknown);
    }

    #[test]
    fn a_battery_is_told_by_its_flag() {
        assert_eq!(battery_of(128), Some(false));
        assert_eq!(battery_of(255), None);
        assert_eq!(battery_of(1), Some(true));
        assert_eq!(battery_of(8), Some(true));
    }
}
