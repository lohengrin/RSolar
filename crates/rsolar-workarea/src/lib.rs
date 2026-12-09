//! Work area of the primary monitor (the screen minus the taskbar).

/// Rectangle in physical pixels, virtual-screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Work area of the primary monitor, or `None` when unknown (non-Windows platforms).
///
/// The values are physical pixels when the process is DPI aware, which eframe/winit ensure.
#[cfg(windows)]
#[must_use]
pub fn primary_work_area() -> Option<Rect> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
    };

    // SAFETY: plain Win32 calls; `info` is a properly sized, initialised MONITORINFO.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        if monitor.is_null() {
            return None;
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let r = info.rcWork;
        Some(Rect {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        })
    }
}

#[cfg(not(windows))]
#[must_use]
pub fn primary_work_area() -> Option<Rect> {
    None
}
