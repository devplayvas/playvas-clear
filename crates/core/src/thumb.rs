//! Thumbnails of pictures and videos, as File Explorer shows them.
//!
//! They come from the thumbnail facility of Windows. A file that is only
//! in cloud storage is not downloaded for it: only a thumbnail Windows has
//! made already is used then. Files on network drives get none, since the
//! whole file may have to travel to make one.

use std::path::Path;

/// A thumbnail as pixels, row by row from the top, four bytes each in the
/// order red, green, blue, alpha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Larger pictures are not asked for: what is shown is small.
pub const MAX_SIZE: u32 = 256;

/// Converts pixels as Windows gives them (blue, green, red, alpha) and
/// makes them opaque when the picture carries no alpha at all.
pub fn from_bgra(width: u32, height: u32, mut pixels: Vec<u8>) -> Option<Thumbnail> {
    if width == 0 || height == 0 || pixels.len() != (width * height * 4) as usize {
        return None;
    }
    let opaque = pixels.chunks_exact(4).all(|pixel| pixel[3] == 0);
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        if opaque {
            pixel[3] = 255;
        }
    }
    Some(Thumbnail { width, height, rgba: pixels })
}

/// The thumbnail of a file, at most `size` pixels wide and high, or `None`
/// if Windows has none for it.
#[cfg(windows)]
pub fn thumbnail(path: &Path, size: u32) -> Option<Thumbnail> {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits, GetObjectW, HGDIOBJ};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_INCACHEONLY, SIIGBF_THUMBNAILONLY};
    use windows::core::HSTRING;

    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_FIXED: u32 = 3;
    let text = path.to_str()?;
    let root = text.get(..3).filter(|root| root.as_bytes()[0].is_ascii_alphabetic() && &root[1..] == ":\\")?;
    // SAFETY: the root is a valid string for the call.
    let drive = unsafe { GetDriveTypeW(&HSTRING::from(root)) };
    if drive != DRIVE_FIXED && drive != DRIVE_REMOVABLE {
        return None;
    }
    let attributes = std::fs::symlink_metadata(path).ok()?.file_attributes();
    let cloud_only = attributes & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0;
    let side = size.clamp(16, MAX_SIZE) as i32;

    // SAFETY: COM is set up for this thread and taken down only if it was
    // set up here; every handle obtained is released before returning.
    unsafe {
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let result = (|| {
            let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).ok()?;
            let flags = if cloud_only { SIIGBF_THUMBNAILONLY | SIIGBF_INCACHEONLY } else { SIIGBF_THUMBNAILONLY };
            let bitmap = factory.GetImage(SIZE { cx: side, cy: side }, flags).ok()?;
            let object = HGDIOBJ(bitmap.0);
            let mut info = BITMAP::default();
            let read = GetObjectW(object, std::mem::size_of::<BITMAP>() as i32, Some(&mut info as *mut BITMAP as *mut core::ffi::c_void));
            let (width, height) = (info.bmWidth.unsigned_abs(), info.bmHeight.unsigned_abs());
            let fits = read > 0 && width > 0 && height > 0 && width <= MAX_SIZE * 2 && height <= MAX_SIZE * 2;
            let mut pixels = vec![0u8; if fits { (width * height * 4) as usize } else { 0 }];
            let mut header = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    // Negative: rows from the top.
                    biHeight: -(height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let context = CreateCompatibleDC(None);
            let lines = if fits {
                GetDIBits(context, bitmap, 0, height, Some(pixels.as_mut_ptr() as *mut core::ffi::c_void), &mut header, DIB_RGB_COLORS)
            } else {
                0
            };
            let _ = DeleteDC(context);
            let _ = DeleteObject(object);
            if !fits || lines != height as i32 {
                return None;
            }
            from_bgra(width, height, pixels)
        })();
        if initialized {
            CoUninitialize();
        }
        result
    }
}

#[cfg(not(windows))]
pub fn thumbnail(_: &Path, _: u32) -> Option<Thumbnail> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swaps_blue_and_red_and_makes_a_picture_without_alpha_opaque() {
        let thumb = from_bgra(2, 1, vec![1, 2, 3, 0, 4, 5, 6, 0]).unwrap();
        assert_eq!(thumb.rgba, vec![3, 2, 1, 255, 6, 5, 4, 255]);
        let kept = from_bgra(1, 1, vec![1, 2, 3, 128]).unwrap();
        assert_eq!(kept.rgba, vec![3, 2, 1, 128]);
    }

    #[test]
    fn refuses_pixels_that_do_not_fit_the_size() {
        assert_eq!(from_bgra(2, 2, vec![0; 12]), None);
        assert_eq!(from_bgra(0, 0, Vec::new()), None);
    }

    #[cfg(windows)]
    #[test]
    fn a_file_without_a_thumbnail_has_none_and_a_missing_file_too() {
        let dir = tempfile::tempdir().unwrap();
        let text = dir.path().join("note.txt");
        std::fs::write(&text, "x").unwrap();
        assert_eq!(thumbnail(&text, 64), None);
        assert_eq!(thumbnail(&dir.path().join("missing.jpg"), 64), None);
    }

    /// A picture of `side` by `side` pixels, red on the left and blue on the right.
    #[cfg(windows)]
    fn bmp(side: u32) -> Vec<u8> {
        let row = (side * 3).div_ceil(4) * 4;
        let size = 54 + row * side;
        let mut data = Vec::new();
        data.extend_from_slice(b"BM");
        data.extend_from_slice(&size.to_le_bytes());
        data.extend_from_slice(&[0, 0, 0, 0]);
        data.extend_from_slice(&54u32.to_le_bytes());
        data.extend_from_slice(&40u32.to_le_bytes());
        data.extend_from_slice(&(side as i32).to_le_bytes());
        data.extend_from_slice(&(side as i32).to_le_bytes());
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&24u16.to_le_bytes());
        data.extend_from_slice(&[0; 24]);
        for _ in 0..side {
            for x in 0..side {
                data.extend_from_slice(if x < side / 2 { &[0, 0, 255] } else { &[255, 0, 0] });
            }
            data.resize(data.len() + (row - side * 3) as usize, 0);
        }
        data
    }

    #[cfg(windows)]
    #[test]
    fn a_picture_has_a_thumbnail_no_larger_than_asked_with_its_colours() {
        let dir = tempfile::tempdir().unwrap();
        let picture = dir.path().join("picture.bmp");
        std::fs::write(&picture, bmp(200)).unwrap();
        let thumb = thumbnail(&picture, 64).expect("Windows makes thumbnails of pictures");
        assert!(thumb.width <= 64 && thumb.height <= 64 && thumb.width > 0, "{}x{}", thumb.width, thumb.height);
        let middle = (thumb.height / 2 * thumb.width) as usize * 4;
        let (left, right) = (&thumb.rgba[middle..middle + 4], &thumb.rgba[middle + (thumb.width as usize - 1) * 4..middle + thumb.width as usize * 4]);
        assert!(left[0] > 200 && left[2] < 60 && left[3] == 255, "{left:?}");
        assert!(right[2] > 200 && right[0] < 60, "{right:?}");
    }
}
