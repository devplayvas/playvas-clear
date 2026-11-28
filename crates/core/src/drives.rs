//! Enumeration of the drives that can be scanned.

use std::path::PathBuf;

/// How a drive is attached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveKind {
    Fixed,
    Removable,
    Network,
    Optical,
    Other,
}

/// One mounted drive.
#[derive(Clone, Debug)]
pub struct Drive {
    /// Root directory, for example `C:\`.
    pub root: PathBuf,
    /// Volume label; empty when the volume has none.
    pub label: String,
    /// File system name, for example `NTFS` or `exFAT`.
    pub file_system: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub kind: DriveKind,
}

/// Lists the drives that are ready. Drives without a medium, such as an
/// empty card reader, are left out.
#[cfg(windows)]
pub fn list() -> Vec<Drive> {
    use windows::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
    };
    use windows::core::PCWSTR;

    let text = |buffer: &[u16]| {
        let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..end])
    };
    let mut drives = Vec::new();
    // SAFETY: every buffer outlives its call and its length is passed along.
    let mask = unsafe { GetLogicalDrives() };
    for index in 0..26u8 {
        if mask & (1 << index) == 0 {
            continue;
        }
        let letter = (b'A' + index) as char;
        let wide: Vec<u16> = format!(r"{letter}:\").encode_utf16().chain(Some(0)).collect();
        let root = PCWSTR(wide.as_ptr());
        let (mut total, mut free) = (0u64, 0u64);
        let (mut label, mut file_system) = ([0u16; 261], [0u16; 261]);
        unsafe {
            if GetDiskFreeSpaceExW(root, None, Some(&mut total), Some(&mut free)).is_err() {
                continue;
            }
            let _ = GetVolumeInformationW(root, Some(&mut label), None, None, None, Some(&mut file_system));
            let kind = match GetDriveTypeW(root) {
                2 => DriveKind::Removable,
                3 => DriveKind::Fixed,
                4 => DriveKind::Network,
                5 => DriveKind::Optical,
                _ => DriveKind::Other,
            };
            drives.push(Drive {
                root: PathBuf::from(format!(r"{letter}:\")),
                label: text(&label),
                file_system: text(&file_system),
                total_bytes: total,
                free_bytes: free,
                kind,
            });
        }
    }
    drives
}

/// On other platforms the file system root stands in as the only drive.
#[cfg(not(windows))]
pub fn list() -> Vec<Drive> {
    vec![Drive {
        root: PathBuf::from("/"),
        label: String::new(),
        file_system: String::new(),
        total_bytes: 0,
        free_bytes: 0,
        kind: DriveKind::Fixed,
    }]
}
