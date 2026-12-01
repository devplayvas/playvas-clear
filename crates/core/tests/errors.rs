use std::fs;
use std::time::{Duration, UNIX_EPOCH};

use playvas_clear_core::errors;
use playvas_clear_core::window::Placement;

#[test]
fn times_are_calendar_dates() {
    for (seconds, text) in [(0, "1970-01-01 00:00:00Z"), (951_782_400, "2000-02-29 00:00:00Z"), (1_709_251_199, "2024-02-29 23:59:59Z"), (1_796_083_200, "2026-12-01 00:00:00Z"), (4_107_542_400, "2100-03-01 00:00:00Z")] {
        assert_eq!(errors::stamp(UNIX_EPOCH + Duration::from_secs(seconds)), text);
    }
}

#[test]
fn errors_are_recorded_and_the_record_stays_small() {
    let dir = tempfile::tempdir().unwrap();
    errors::record(dir.path(), "0.1.2", "screen", "첫 줄\n둘째\u{7}줄").unwrap();
    let text = fs::read_to_string(errors::path(dir.path())).unwrap();
    assert!(text.contains("0.1.2 screen: 첫 줄\n    둘째 줄\n"), "{text}");
    for _ in 0..200 {
        errors::record(dir.path(), "0.1.2", "screen", &"가".repeat(10_000)).unwrap();
    }
    let total: u64 = fs::read_dir(dir.path()).unwrap().flatten().map(|entry| entry.metadata().unwrap().len()).sum();
    assert!(total < 800 * 1024, "{total}");
}

#[test]
fn a_placement_that_cannot_be_is_not_used() {
    let placed = |left, top, right, bottom| Placement { left, top, right, bottom, maximized: false }.is_plausible();
    assert!(placed(0, 0, 1280, 800) && placed(-1900, 20, -600, 800));
    assert!(!placed(-32000, -32000, -31840, -31972) && !placed(0, 0, 10, 10) && !placed(100, 100, 0, 0));
    assert!(!placed(i32::MIN, 0, i32::MAX, 800));
}
