//! One running application per user.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;

/// Held for as long as the application runs. The system releases it when the
/// process ends, however it ends.
#[derive(Debug)]
pub struct Claim {
    file: Option<File>,
}

impl Claim {
    /// Whether no other process can have claimed the application as well.
    pub fn is_held(&self) -> bool {
        self.file.is_some()
    }
}

/// Claims the application for this process. `None` if another process holds
/// it, whatever rights or session that process has. If the lock itself cannot
/// be used, for instance on a full disk, the application may start.
pub fn claim(dir: &Path) -> Option<Claim> {
    let Ok(file) = OpenOptions::new().create(true).truncate(false).read(true).write(true).open(dir.join("instance.lock")) else {
        return Some(Claim { file: None });
    };
    match file.try_lock() {
        Err(TryLockError::WouldBlock) => None,
        Ok(()) => Some(Claim { file: Some(file) }),
        Err(TryLockError::Error(_)) => Some(Claim { file: None }),
    }
}
