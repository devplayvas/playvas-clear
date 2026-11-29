//! Folders that Windows knows to be synchronized with cloud storage.
//!
//! Synchronization programs that use the cloud files facility of Windows
//! register their folders with the system. Reading that registration finds
//! such a folder wherever the user placed it.

use std::path::PathBuf;

/// The registered synchronization folders of all accounts on this computer.
/// Empty when none is registered or the registration cannot be read.
#[cfg(windows)]
pub fn registered() -> Vec<PathBuf> {
    use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_SZ, RegCloseKey, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW};
    use windows::core::{PCWSTR, PWSTR, w};

    let mut roots = Vec::new();
    // SAFETY: every buffer is passed with its length, and each key that was
    // opened is closed again before returning.
    unsafe {
        let mut manager = HKEY::default();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager"), None, KEY_READ, &mut manager) != ERROR_SUCCESS {
            return roots;
        }
        // One key per registered folder; the paths are the values of its
        // `UserSyncRoots` key, one per account.
        for index in 0.. {
            let mut name = [0u16; 512];
            let mut length = name.len() as u32;
            if RegEnumKeyExW(manager, index, Some(PWSTR(name.as_mut_ptr())), &mut length, None, None, None, None) != ERROR_SUCCESS {
                break;
            }
            let mut subkey: Vec<u16> = name[..length as usize].to_vec();
            subkey.extend(r"\UserSyncRoots".encode_utf16());
            subkey.push(0);
            let mut accounts = HKEY::default();
            if RegOpenKeyExW(manager, PCWSTR(subkey.as_ptr()), None, KEY_READ, &mut accounts) != ERROR_SUCCESS {
                continue;
            }
            for value in 0.. {
                let mut value_name = [0u16; 512];
                let mut name_length = value_name.len() as u32;
                let mut kind = 0u32;
                let mut data = [0u16; 4096];
                let mut size = std::mem::size_of_val(&data) as u32;
                let status = RegEnumValueW(accounts, value, Some(PWSTR(value_name.as_mut_ptr())), &mut name_length, None, Some(&mut kind), Some(data.as_mut_ptr().cast()), Some(&mut size));
                if status == ERROR_MORE_DATA {
                    continue; // longer than any path; the other values still count
                }
                if status != ERROR_SUCCESS {
                    break;
                }
                if kind != REG_SZ.0 && kind != REG_EXPAND_SZ.0 {
                    continue;
                }
                let units = &data[..(size as usize / 2).min(data.len())];
                let end = units.iter().position(|&unit| unit == 0).unwrap_or(units.len());
                let text = String::from_utf16_lossy(&units[..end]);
                // A path with an unexpanded variable does not say where the folder is.
                if !text.is_empty() && !text.contains('%') {
                    roots.push(PathBuf::from(text));
                }
            }
            let _ = RegCloseKey(accounts);
        }
        let _ = RegCloseKey(manager);
    }
    roots.sort();
    roots.dedup();
    roots
}

#[cfg(not(windows))]
pub fn registered() -> Vec<PathBuf> {
    Vec::new()
}
