//! Classification of files by extension.

use std::ffi::OsStr;

/// Broad category of a file, used for colouring and filtering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Kind {
    Video = 0,
    Image = 1,
    Audio = 2,
    Document = 3,
    Archive = 4,
    Program = 5,
    System = 6,
    Other = 7,
}

impl Kind {
    pub const COUNT: usize = 8;

    /// The category with the given index; unknown indexes map to `Other`.
    pub fn from_index(index: u8) -> Kind {
        match index {
            0 => Kind::Video,
            1 => Kind::Image,
            2 => Kind::Audio,
            3 => Kind::Document,
            4 => Kind::Archive,
            5 => Kind::Program,
            6 => Kind::System,
            _ => Kind::Other,
        }
    }

    /// Category of a file name. Only the last extension is considered and
    /// letter case is ignored.
    pub fn of_name(name: &OsStr) -> Kind {
        let name = name.to_string_lossy();
        match name.rsplit_once('.') {
            Some((stem, extension)) if !stem.is_empty() => Kind::of_extension(extension),
            _ => Kind::Other,
        }
    }

    /// Category of an extension given without the leading dot.
    pub fn of_extension(extension: &str) -> Kind {
        let extension = extension.to_ascii_lowercase();
        match extension.as_str() {
            "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "flv" | "m4v" | "ts" | "m2ts" | "mts" | "mpg"
            | "mpeg" | "3gp" | "vob" | "ogv" => Kind::Video,
            "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "heic" | "heif" | "tif" | "tiff" | "raw" | "cr2"
            | "cr3" | "nef" | "arw" | "dng" | "psd" | "svg" | "ico" | "avif" => Kind::Image,
            "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg" | "opus" | "wma" | "aiff" | "mid" | "midi" => Kind::Audio,
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "hwp" | "hwpx" | "txt" | "md" | "rtf"
            | "csv" | "odt" | "ods" | "odp" | "epub" | "json" | "xml" | "html" | "htm" => Kind::Document,
            "zip" | "7z" | "rar" | "tar" | "gz" | "bz2" | "xz" | "zst" | "iso" | "img" | "cab" | "egg" | "alz" => Kind::Archive,
            "exe" | "msi" | "msix" | "appx" | "dll" | "bat" | "cmd" | "ps1" | "jar" | "apk" | "pak" | "bin"
            | "dat" | "so" | "node" => Kind::Program,
            // Virtual disks count as system data rather than as archives.
            "sys" | "drv" | "mui" | "cat" | "inf" | "manifest" | "etl" | "dmp" | "log" | "tmp" | "cache" | "vhd" | "vhdx" | "vmdk" | "vdi" => Kind::System,
            _ => Kind::Other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Kind;

    #[test]
    fn names_are_classified_by_their_last_extension() {
        assert_eq!(Kind::of_name("trip.MP4".as_ref()), Kind::Video);
        assert_eq!(Kind::of_name("IMG_0001.heic".as_ref()), Kind::Image);
        assert_eq!(Kind::of_name("회의록.hwpx".as_ref()), Kind::Document);
        assert_eq!(Kind::of_name("backup.tar.gz".as_ref()), Kind::Archive);
        assert_eq!(Kind::of_name("setup.exe".as_ref()), Kind::Program);
        assert_eq!(Kind::of_name("pagefile.sys".as_ref()), Kind::System);
        assert_eq!(Kind::of_name("song.flac".as_ref()), Kind::Audio);
        assert_eq!(Kind::of_name("ext4.vhdx".as_ref()), Kind::System);
    }

    #[test]
    fn names_without_a_usable_extension_are_other() {
        for name in ["README", ".gitignore", "archive.", "", "weird.unknownext", "."] {
            assert_eq!(Kind::of_name(name.as_ref()), Kind::Other, "{name:?}");
        }
    }
}
