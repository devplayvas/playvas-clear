//! Settings of Windows that make it respond faster.
//!
//! Only settings with a documented function are changed, for the signed-in
//! user, and each change can be taken back. Everything else is left to the
//! settings of Windows, which are only opened.

use crate::undo::{self, Now};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Item {
    /// Windows growing and shrinking when minimized and restored.
    WindowAnimation,
    /// Fading and sliding of menus, buttons and lists.
    ControlAnimation,
    /// The content of a window while it is dragged.
    DragContents,
    PowerPlan,
}

pub const ITEMS: [Item; 4] = [Item::WindowAnimation, Item::ControlAnimation, Item::DragContents, Item::PowerPlan];

impl Item {
    pub fn key(self) -> &'static str {
        match self {
            Item::WindowAnimation => "windowAnimation",
            Item::ControlAnimation => "controlAnimation",
            Item::DragContents => "dragContents",
            Item::PowerPlan => "powerPlan",
        }
    }

    pub fn named(key: &str) -> Option<Item> {
        ITEMS.into_iter().find(|item| item.key() == key)
    }
}

/// The two power plans of Windows that are offered.
pub const BALANCED: u128 = 0x381b4222_f694_41f0_9685_ff5bb260df2e;
pub const HIGH_PERFORMANCE: u128 = 0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Setting {
    On(bool),
    /// Kept as text: JSON numbers are not that large.
    Plan(#[serde(with = "plan_text")] u128),
}

mod plan_text {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(plan: &u128, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&format!("{plan:032x}"))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<u128, D::Error> {
        let text = String::deserialize(from)?;
        u128::from_str_radix(&text, 16).map_err(D::Error::custom)
    }
}

pub trait System {
    fn get(&self, item: Item) -> Result<Setting, String>;
    fn set(&self, item: Item, setting: Setting) -> Result<(), String>;
    /// The power plans there are.
    fn plans(&self) -> Vec<u128>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Change {
    pub item: Item,
    pub before: Setting,
    pub after: Setting,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Not a value this item takes.
    Unsuitable,
    /// Changed by something else since.
    Changed,
    Failed(String),
}

/// Whether the setting is as asked afterwards; `None` if that cannot be read.
fn write(system: &dyn System, item: Item, after: Setting) -> Result<Option<bool>, Refusal> {
    system.set(item, after).map_err(Refusal::Failed)?;
    Ok(system.get(item).ok().map(|now| now == after))
}

/// Changes a setting. `Ok(None)` means that it already was as asked.
pub fn set(system: &dyn System, item: Item, after: Setting) -> Result<Option<Change>, Refusal> {
    let suitable = match (item, after) {
        (Item::PowerPlan, Setting::Plan(plan)) => [BALANCED, HIGH_PERFORMANCE].contains(&plan) && system.plans().contains(&plan),
        (Item::PowerPlan, _) | (_, Setting::Plan(_)) => false,
        _ => true,
    };
    if !suitable {
        return Err(Refusal::Unsuitable);
    }
    let before = system.get(item).map_err(Refusal::Failed)?;
    if before == after {
        return Ok(None);
    }
    match write(system, item, after)? {
        Some(false) => Err(Refusal::Failed("the setting was not changed".to_string())),
        // Not readable right now: handed back all the same, to be reverted.
        _ => Ok(Some(Change { item, before, after })),
    }
}

/// Takes a change back, if the setting still is what it was changed to.
pub fn restore(system: &dyn System, change: &Change) -> Result<(), Refusal> {
    if system.get(change.item).map_err(Refusal::Failed)? != change.after {
        return Err(Refusal::Changed);
    }
    match write(system, change.item, change.before)? {
        Some(true) => Ok(()),
        _ => Err(Refusal::Failed("the setting was not restored".to_string())),
    }
}

impl undo::Change for Change {
    fn same(&self, other: &Change) -> bool {
        self.item == other.item
    }
    fn leads_to(&self, later: &Change) -> bool {
        self.after == later.before
    }
    fn then(&mut self, later: Change) {
        self.after = later.after;
    }
    fn is_nothing(&self) -> bool {
        self.before == self.after
    }
}

/// What a setting is now, compared with a change of it.
pub fn now(system: &dyn System, change: &Change) -> Now {
    match system.get(change.item) {
        Ok(now) if now == change.before => Now::Before,
        Ok(now) if now == change.after => Now::After,
        Ok(_) => Now::Other,
        Err(_) => Now::Unknown,
    }
}

/// Takes changes back.
pub fn restore_all(system: &dyn System, changes: Vec<Change>) -> undo::Outcome<Change> {
    undo::restore_all(changes, &|change| now(system, change), |open| {
        for change in open {
            let _ = restore(system, change);
        }
    })
}

/// A page of the settings of Windows, or a tool of Windows, that can be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Transparency,
    PowerMode,
    Apps,
    Notifications,
    StorageSense,
    Drives,
    /// The Recycle Bin, in the file explorer.
    RecycleBin,
}

impl Page {
    pub fn named(key: &str) -> Option<Page> {
        Some(match key {
            "transparency" => Page::Transparency,
            "powerMode" => Page::PowerMode,
            "backgroundApps" => Page::Apps,
            "notifications" => Page::Notifications,
            "storageSense" => Page::StorageSense,
            "optimizeDrives" => Page::Drives,
            "recycleBin" => Page::RecycleBin,
            _ => return None,
        })
    }
}

#[cfg(windows)]
pub fn open(page: Page) -> Result<(), String> {
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::PCWSTR;

    let target = match page {
        Page::Transparency => "ms-settings:personalization-colors".to_string(),
        Page::PowerMode => "ms-settings:powersleep".to_string(),
        Page::Apps => "ms-settings:appsfeatures".to_string(),
        Page::Notifications => "ms-settings:notifications".to_string(),
        Page::StorageSense => "ms-settings:storagepolicies".to_string(),
        Page::RecycleBin => "shell:RecycleBinFolder".to_string(),
        Page::Drives => {
            let mut buffer = [0u16; 260];
            // SAFETY: the buffer is passed with its length.
            let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
            if length == 0 || length >= buffer.len() {
                return Err("the system directory is not known".to_string());
            }
            format!(r"{}\dfrgui.exe", String::from_utf16_lossy(&buffer[..length]))
        }
    };
    let target: Vec<u16> = target.encode_utf16().chain([0]).collect();
    // SAFETY: the text is terminated and outlives the call.
    let result = unsafe { ShellExecuteW(None, PCWSTR::null(), PCWSTR(target.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    // Values above 32 say that it worked.
    if result.0 as usize > 32 { Ok(()) } else { Err(format!("it cannot be opened ({})", result.0 as usize)) }
}

#[cfg(not(windows))]
pub fn open(_: Page) -> Result<(), String> {
    Err("not available".to_string())
}

/// The settings of this computer.
#[cfg(windows)]
pub struct WindowsSystem;

#[cfg(windows)]
impl System for WindowsSystem {
    fn get(&self, item: Item) -> Result<Setting, String> {
        use windows::Win32::Foundation::{ERROR_SUCCESS, HLOCAL, LocalFree};
        use windows::Win32::System::Power::PowerGetActiveScheme;
        use windows::Win32::UI::WindowsAndMessaging::{ANIMATIONINFO, SPI_GETANIMATION, SPI_GETCLIENTAREAANIMATION, SPI_GETDRAGFULLWINDOWS, SystemParametersInfoW};
        use windows::core::{BOOL, GUID};

        let no_update = Default::default();
        // SAFETY: each call gets a variable of the kind it fills; the plan
        // is copied and then released as the function requires.
        unsafe {
            match item {
                Item::WindowAnimation => {
                    let mut info = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: 0 };
                    SystemParametersInfoW(SPI_GETANIMATION, info.cbSize, Some((&raw mut info).cast()), no_update).map_err(|err| err.message())?;
                    Ok(Setting::On(info.iMinAnimate != 0))
                }
                Item::ControlAnimation | Item::DragContents => {
                    let mut on = BOOL(0);
                    let action = if item == Item::DragContents { SPI_GETDRAGFULLWINDOWS } else { SPI_GETCLIENTAREAANIMATION };
                    SystemParametersInfoW(action, 0, Some((&raw mut on).cast()), no_update).map_err(|err| err.message())?;
                    Ok(Setting::On(on.as_bool()))
                }
                Item::PowerPlan => {
                    let mut found: *mut GUID = std::ptr::null_mut();
                    let status = PowerGetActiveScheme(None, &mut found);
                    if status != ERROR_SUCCESS || found.is_null() {
                        return Err(format!("the power plan cannot be read ({})", status.0));
                    }
                    let plan = (*found).to_u128();
                    let _ = LocalFree(Some(HLOCAL(found.cast())));
                    Ok(Setting::Plan(plan))
                }
            }
        }
    }

    fn set(&self, item: Item, setting: Setting) -> Result<(), String> {
        use windows::Win32::Foundation::ERROR_SUCCESS;
        use windows::Win32::System::Power::PowerSetActiveScheme;
        use windows::Win32::UI::WindowsAndMessaging::{ANIMATIONINFO, SPI_SETANIMATION, SPI_SETCLIENTAREAANIMATION, SPI_SETDRAGFULLWINDOWS, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SystemParametersInfoW};
        use windows::core::GUID;

        // Kept for the next sign-in, and told to the windows that are open.
        let update = SPIF_UPDATEINIFILE | SPIF_SENDCHANGE;
        // SAFETY: each call gets what it reads, for as long as it takes.
        unsafe {
            match (item, setting) {
                (Item::WindowAnimation, Setting::On(on)) => {
                    let mut info = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: i32::from(on) };
                    SystemParametersInfoW(SPI_SETANIMATION, info.cbSize, Some((&raw mut info).cast()), update).map_err(|err| err.message())
                }
                // The value itself stands in the place of the pointer.
                (Item::ControlAnimation, Setting::On(on)) => SystemParametersInfoW(SPI_SETCLIENTAREAANIMATION, 0, Some(std::ptr::without_provenance_mut(usize::from(on))), update).map_err(|err| err.message()),
                (Item::DragContents, Setting::On(on)) => SystemParametersInfoW(SPI_SETDRAGFULLWINDOWS, u32::from(on), None, update).map_err(|err| err.message()),
                (Item::PowerPlan, Setting::Plan(plan)) => {
                    let plan = GUID::from_u128(plan);
                    let status = PowerSetActiveScheme(None, Some(&plan));
                    if status == ERROR_SUCCESS { Ok(()) } else { Err(format!("the power plan cannot be changed ({})", status.0)) }
                }
                _ => Err("not a value of this setting".to_string()),
            }
        }
    }

    fn plans(&self) -> Vec<u128> {
        use windows::Win32::Foundation::ERROR_SUCCESS;
        use windows::Win32::System::Power::{ACCESS_SCHEME, PowerEnumerate};
        use windows::core::GUID;

        let mut plans = Vec::new();
        for index in 0..64 {
            let mut plan = GUID::zeroed();
            let mut length = size_of::<GUID>() as u32;
            // SAFETY: the buffer is passed with its size.
            let status = unsafe { PowerEnumerate(None, None, None, ACCESS_SCHEME, index, Some((&raw mut plan).cast()), &mut length) };
            if status != ERROR_SUCCESS {
                break;
            }
            plans.push(plan.to_u128());
        }
        plans
    }
}
