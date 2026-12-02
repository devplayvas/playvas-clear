//! Size and place of the window, and the folder the application keeps its
//! own data in.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Size and place of the window when it is neither maximized nor minimized,
/// in the coordinates Windows uses for that.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub maximized: bool,
}

impl Placement {
    /// Whether this can be the size and place of a window at all.
    pub fn is_plausible(&self) -> bool {
        let near = |value: i32| (-30_000..=60_000).contains(&value);
        let long = |from: i32, to: i32, least: i32| near(from) && near(to) && to - from >= least;
        long(self.left, self.right, 400) && long(self.top, self.bottom, 300)
    }
}

/// Reads the placement of a window.
#[cfg(windows)]
pub fn placement(window: isize) -> Option<Placement> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowPlacement, SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED};
    let mut found = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    // SAFETY: the structure carries its size and outlives the call.
    unsafe { GetWindowPlacement(HWND(window as *mut _), &mut found) }.ok()?;
    let area = found.rcNormalPosition;
    let minimized = found.showCmd == SW_SHOWMINIMIZED.0 as u32;
    let maximized = found.showCmd == SW_SHOWMAXIMIZED.0 as u32 || (minimized && found.flags.contains(WPF_RESTORETOMAXIMIZED));
    Some(Placement { left: area.left, top: area.top, right: area.right, bottom: area.bottom, maximized }).filter(Placement::is_plausible)
}

/// Gives a hidden window a size and place; it stays hidden. One that would
/// not be on any screen is moved onto one by Windows.
#[cfg(windows)]
pub fn place(window: isize, wanted: &Placement) -> bool {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SetWindowPlacement, WINDOWPLACEMENT};
    if !wanted.is_plausible() {
        return false;
    }
    let wanted = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        showCmd: SW_HIDE.0 as u32,
        rcNormalPosition: RECT { left: wanted.left, top: wanted.top, right: wanted.right, bottom: wanted.bottom },
        ..Default::default()
    };
    // Moving onto a screen of another scale makes the window resize itself.
    // The second time it is there already and keeps the size it is given.
    // SAFETY: the structure carries its size and outlives the calls.
    (0..2).all(|_| unsafe { SetWindowPlacement(HWND(window as *mut _), &wanted) }.is_ok())
}

/// Brings the window of the application that runs already to the front.
/// Whether there is such a window.
#[cfg(windows)]
pub fn raise(class: &str) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindowAsync};
    use windows::core::{HSTRING, PCWSTR};
    // SAFETY: the name is terminated and outlives the call; a handle that is
    // no longer valid makes the calls fail, nothing else.
    unsafe {
        let Ok(window) = FindWindowW(&HSTRING::from(class), PCWSTR::null()) else { return false };
        if IsIconic(window).as_bool() {
            let _ = ShowWindowAsync(window, SW_RESTORE);
        }
        let _ = SetForegroundWindow(window);
        true
    }
}

/// The folder for application data of this user, as Windows knows it.
#[cfg(windows)]
pub fn roaming_data() -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_RoamingAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    // SAFETY: the returned text is copied before it is freed.
    unsafe {
        let text = SHGetKnownFolderPath(&FOLDERID_RoamingAppData, KF_FLAG_DEFAULT, None).ok()?;
        let path = text.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(text.0 as *const core::ffi::c_void));
        path
    }
}

#[cfg(not(windows))]
pub fn placement(_: isize) -> Option<Placement> {
    None
}

#[cfg(not(windows))]
pub fn place(_: isize, _: &Placement) -> bool {
    false
}

#[cfg(not(windows))]
pub fn raise(_: &str) -> bool {
    false
}

#[cfg(not(windows))]
pub fn roaming_data() -> Option<PathBuf> {
    None
}

/// Asks for a folder with the dialog of Windows, in front of `owner`.
/// `None` if the dialog was closed without one, or could not be shown.
#[cfg(windows)]
pub fn pick_folder(owner: Option<isize>) -> Option<PathBuf> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
    use windows::Win32::UI::Shell::{FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
    // SAFETY: the dialog lives on this thread, which enters and leaves COM
    // around it; the returned text is copied before it is freed.
    unsafe {
        let entered = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let picked = (|| {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let options = dialog.GetOptions().ok()?;
            dialog.SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST).ok()?;
            dialog.Show(owner.map(|handle| HWND(handle as *mut _))).ok()?;
            let text = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let path = text.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(text.0 as *const core::ffi::c_void));
            path
        })();
        if entered {
            CoUninitialize();
        }
        picked
    }
}

#[cfg(not(windows))]
pub fn pick_folder(_owner: Option<isize>) -> Option<PathBuf> {
    None
}
