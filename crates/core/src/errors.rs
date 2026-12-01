//! The record of errors. It stays on this computer.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Longest text of one error, in characters.
const LONGEST: usize = 4000;
/// A record larger than this is put aside and a new one begun.
const LARGEST: u64 = 256 * 1024;

pub fn path(dir: &Path) -> PathBuf {
    dir.join("errors.log")
}

/// Date and time in UTC, e.g. `2026-12-01 09:30:00Z`.
pub fn stamp(time: SystemTime) -> String {
    let seconds = time.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Days since 1 March of the year 0; years begin in March, so that a leap
    // day is the last day of its year.
    let days = days + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let shifted = (5 * day + 2) / 153;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    let year = era * 400 + year + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{:02} {:02}:{:02}:{:02}Z", day - (153 * shifted + 2) / 5 + 1, rest / 3600, rest / 60 % 60, rest % 60)
}

pub fn record(dir: &Path, version: &str, kind: &str, text: &str) -> io::Result<()> {
    let file = path(dir);
    if fs::metadata(&file).is_ok_and(|meta| meta.len() > LARGEST) {
        let _ = fs::rename(&file, dir.join("errors.old.log"));
    }
    let text: String = text.chars().take(LONGEST).map(|c| if c.is_control() && c != '\n' { ' ' } else { c }).collect();
    let entry = format!("{} {version} {kind}: {}\n", stamp(SystemTime::now()), text.trim_end().replace('\n', "\n    "));
    OpenOptions::new().create(true).append(true).open(file)?.write_all(entry.as_bytes())
}
