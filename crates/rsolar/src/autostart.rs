//! Start-at-login (Windows registry Run key; `.desktop`/launch agent elsewhere)
//! and single-instance guard.

use std::fs::{self, File, TryLockError};

use auto_launch::{AutoLaunch, AutoLaunchBuilder};

fn launcher() -> Result<AutoLaunch, Box<dyn std::error::Error>> {
    let exe = std::env::current_exe()?;
    Ok(AutoLaunchBuilder::new()
        .set_app_name("RSolar")
        .set_app_path(&exe.to_string_lossy())
        .build()?)
}

#[must_use]
pub fn is_enabled() -> bool {
    launcher()
        .and_then(|l| Ok(l.is_enabled()?))
        .unwrap_or(false)
}

/// Enable or disable start at login.
///
/// # Errors
/// Registry / file-system failure.
pub fn set_enabled(enabled: bool) -> Result<(), Box<dyn std::error::Error>> {
    let l = launcher()?;
    if enabled {
        l.enable()?;
    } else {
        l.disable()?;
    }
    Ok(())
}

/// Hold this for the lifetime of the process.
pub struct InstanceLock(#[allow(dead_code)] File);

/// Take the single-instance lock. `None` means another instance is running.
/// If the lock file cannot be used at all we run anyway.
#[must_use]
pub fn acquire_lock() -> Option<InstanceLock> {
    let Some(dir) = dirs::data_dir().map(|d| d.join("rsolar")) else {
        return Some(InstanceLock(
            File::open(std::env::current_exe().ok()?).ok()?,
        ));
    };
    let _ = fs::create_dir_all(&dir);
    let Ok(file) = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("instance.lock"))
    else {
        return Some(InstanceLock(
            File::open(std::env::current_exe().ok()?).ok()?,
        ));
    };
    match file.try_lock() {
        Ok(()) => Some(InstanceLock(file)),
        Err(TryLockError::WouldBlock) => None,
        Err(TryLockError::Error(_)) => Some(InstanceLock(file)),
    }
}
