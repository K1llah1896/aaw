//! DPI awareness and work-area helpers.

use std::ffi::c_void;

use windows::Win32::Foundation::RECT;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

use crate::geometry::Rect;

/// Make the process per-monitor DPI aware (v2) so every coordinate used by the
/// PoC is a physical pixel. Returns the result of the call; a failure is
/// recorded but not fatal on older systems.
pub fn enable_per_monitor_dpi_awareness() -> windows::core::Result<()> {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
}

/// The primary monitor work area in physical pixels.
pub fn work_area() -> windows::core::Result<Rect> {
    let mut rect = RECT::default();
    unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rect as *mut RECT as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )?;
    }
    Ok(Rect::new(rect.left, rect.top, rect.right, rect.bottom))
}
