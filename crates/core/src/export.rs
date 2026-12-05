//! Lists saved as files for other programs, such as a spreadsheet.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::organize::is_valid_name;

/// More than any list of a scan needs; anything larger is refused unwritten.
pub const MAX_TEXT: usize = 256 * 1024 * 1024;
/// How many numbered names are tried before giving up.
const TRIES: u32 = 999;

/// Writes `text` to a new file in `folder` named `name`, or `name (2)` and so
/// on when that name is taken. A file that is already there is never
/// replaced or added to. The text starts with a byte order mark, which
/// spreadsheets need to read UTF-8 as such. Returns the path written.
pub fn write_new(folder: &Path, name: &str, text: &str) -> io::Result<PathBuf> {
    let invalid = |what: &str| io::Error::new(io::ErrorKind::InvalidInput, what.to_string());
    let (stem, extension) = name.rsplit_once('.').ok_or_else(|| invalid("name"))?;
    if !is_valid_name(name) || stem.trim().is_empty() || !extension.eq_ignore_ascii_case("csv") {
        return Err(invalid("name"));
    }
    if text.len() > MAX_TEXT {
        return Err(invalid("size"));
    }
    for number in 1..=TRIES {
        let candidate = if number == 1 { name.to_string() } else { format!("{stem} ({number}).{extension}") };
        if !is_valid_name(&candidate) {
            return Err(invalid("name"));
        }
        let path = folder.join(&candidate);
        // Created here or not at all: a file that appears in between is left alone.
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let written = file.write_all("\u{feff}".as_bytes()).and_then(|()| file.write_all(text.as_bytes())).and_then(|()| file.sync_all());
        if let Err(error) = written {
            drop(file);
            // Only the file made just now, which holds nothing of the user's.
            let _ = fs::remove_file(&path);
            return Err(error);
        }
        return Ok(path);
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "no free name"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_byte_order_mark_and_the_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_new(dir.path(), "PlayvasClear_큰파일_C_20261205-1010.csv", "a,b\r\n").unwrap();
        assert_eq!(path.file_name().unwrap(), "PlayvasClear_큰파일_C_20261205-1010.csv");
        assert_eq!(fs::read(&path).unwrap(), b"\xef\xbb\xbfa,b\r\n");
    }

    #[test]
    fn never_replaces_a_file_and_numbers_the_name_instead() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("list.csv"), "mine").unwrap();
        fs::write(dir.path().join("list (2).csv"), "mine too").unwrap();
        let path = write_new(dir.path(), "list.csv", "new").unwrap();
        assert_eq!(path.file_name().unwrap(), "list (3).csv");
        assert_eq!(fs::read_to_string(dir.path().join("list.csv")).unwrap(), "mine");
        assert_eq!(fs::read_to_string(dir.path().join("list (2).csv")).unwrap(), "mine too");
    }

    #[test]
    fn refuses_names_that_leave_the_folder_or_are_not_lists() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["..\\up.csv", "../up.csv", "sub/a.csv", "C:a.csv", "a.exe", "a.csv.lnk", ".csv", " .csv", "CON.csv", "a", ""] {
            let error = write_new(dir.path(), name, "x").unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{name}");
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn refuses_text_beyond_the_limit_without_writing() {
        let dir = tempfile::tempdir().unwrap();
        let text = "x".repeat(MAX_TEXT + 1);
        assert_eq!(write_new(dir.path(), "a.csv", &text).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn reports_a_folder_that_is_not_there() {
        let dir = tempfile::tempdir().unwrap();
        assert!(write_new(&dir.path().join("missing"), "a.csv", "x").is_err());
    }
}
