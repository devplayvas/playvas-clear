use playvas_clear_core::drives;
#[cfg(windows)]
use playvas_clear_core::drives::DriveKind;

#[test]
fn at_least_one_ready_drive_is_listed() {
    let drives = drives::list();
    assert!(!drives.is_empty());
    for drive in &drives {
        assert!(drive.root.is_absolute(), "{drive:?}");
        assert!(drive.free_bytes <= drive.total_bytes, "{drive:?}");
    }
}

#[cfg(windows)]
#[test]
fn the_system_drive_is_a_fixed_drive_with_a_size() {
    let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let drives = drives::list();
    let drive = drives
        .iter()
        .find(|d| d.root.to_string_lossy().eq_ignore_ascii_case(&format!(r"{system}\")))
        .expect("system drive is listed");
    assert_eq!(drive.kind, DriveKind::Fixed);
    assert!(drive.total_bytes > 1 << 30);
    assert!(!drive.file_system.is_empty());
    assert!(drive.root.is_dir());
}
