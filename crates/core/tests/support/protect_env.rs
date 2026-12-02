use std::path::{Path, PathBuf};
use playvas_clear_core::env::Env;

pub fn environment(base: &Path) -> Env {
    let profile = base.join("Users").join("me");
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    Env::from_pairs([
        ("SystemRoot", text(base.join("Windows"))),
        ("ProgramFiles", text(base.join("Program Files"))),
        ("ProgramFiles(x86)", text(base.join("Program Files (x86)"))),
        ("ProgramData", text(base.join("ProgramData"))),
        ("PUBLIC", text(base.join("Users").join("Public"))),
        ("USERPROFILE", text(profile.clone())),
        ("LOCALAPPDATA", text(profile.join("AppData").join("Local"))),
        ("APPDATA", text(profile.join("AppData").join("Roaming"))),
        ("OneDrive", text(profile.join("OneDrive"))),
    ])
}
