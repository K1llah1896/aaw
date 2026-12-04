//! DPI awareness and monitor geometry.

use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, SYSTEMTIME};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HDC, HMONITOR,
    MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow};

use crate::display::{Monitor, REFERENCE_DPI};
use crate::geometry::Rect;

/// `MONITORINFOF_PRIMARY`: the monitor's `dwFlags` bit for the primary display.
const MONITORINFOF_PRIMARY: u32 = 1;

/// Make the process per-monitor DPI aware (v2) so every coordinate used by the
/// PoC is a physical pixel. Returns the result of the call; a failure is
/// recorded but not fatal on older systems.
pub fn enable_per_monitor_dpi_awareness() -> windows::core::Result<()> {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
}

/// Every monitor on the desk, in the order the system enumerates them.
///
/// A monitor whose DPI cannot be read is reported at the reference DPI rather
/// than dropped, because a monitor with no work area would leave the overlay
/// with nowhere to go.
pub fn monitors() -> windows::core::Result<Vec<Monitor>> {
    let mut found: Vec<Monitor> = Vec::new();
    let ok = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(collect_monitor),
            LPARAM(&mut found as *mut Vec<Monitor> as isize),
        )
    };
    if !ok.as_bool() {
        return Err(windows::core::Error::from_thread());
    }
    if found.is_empty() {
        return Err(windows::core::Error::new(
            windows::Win32::Foundation::E_FAIL,
            "EnumDisplayMonitors reported no monitors",
        ));
    }
    Ok(found)
}

unsafe extern "system" fn collect_monitor(
    hmonitor: HMONITOR,
    _dc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let found = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if !unsafe { GetMonitorInfoW(hmonitor, &mut info.monitorInfo) }.as_bool() {
        // Skipping one monitor still lets the others be tried; the caller
        // fails only if none survives.
        return BOOL(1);
    }
    let (mut dpi_x, mut dpi_y) = (0u32, 0u32);
    let dpi = match unsafe { GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }
    {
        Ok(()) if dpi_x >= 1 => dpi_x,
        _ => REFERENCE_DPI,
    };
    let index = found.len();
    found.push(Monitor::new(
        index,
        device_name(&info.szDevice),
        Rect::new(
            info.monitorInfo.rcWork.left,
            info.monitorInfo.rcWork.top,
            info.monitorInfo.rcWork.right,
            info.monitorInfo.rcWork.bottom,
        ),
        dpi,
        info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY == MONITORINFOF_PRIMARY,
    ));
    BOOL(1)
}

/// The device name the system reported, e.g. `\\.\DISPLAY1`.
fn device_name(raw: &[u16]) -> String {
    let length = raw.iter().position(|unit| *unit == 0).unwrap_or(raw.len());
    String::from_utf16_lossy(&raw[..length])
}

/// The index of the monitor the given window occupies, in [`monitors`] order.
pub fn monitor_of_window(window: HWND) -> Option<usize> {
    if window.is_invalid() {
        return None;
    }
    index_of(unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONULL) })
}

/// The index of the monitor under a screen point, in [`monitors`] order.
pub fn monitor_of_point(x: i32, y: i32) -> Option<usize> {
    index_of(unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL) })
}

/// The index of the monitor under the current pointer position.
pub fn monitor_of_cursor() -> Option<usize> {
    let mut point = POINT::default();
    if unsafe { GetCursorPos(&mut point) }.is_err() {
        return None;
    }
    monitor_of_point(point.x, point.y)
}

/// The index of the monitor the foreground window occupies, when there is one.
pub fn monitor_of_foreground() -> Option<usize> {
    monitor_of_window(unsafe { GetForegroundWindow() })
}

/// The work area of one monitor, by device name, from a fresh enumeration.
pub fn work_area_of_device(device: &str) -> Option<Rect> {
    monitors()
        .ok()?
        .into_iter()
        .find(|monitor| monitor.device == device)
        .map(|monitor| monitor.work_area)
}

/// The work area of the monitor with the given handle.
pub fn work_area_of(handle: HMONITOR) -> Option<Rect> {
    monitor_info(handle).map(|info| {
        Rect::new(
            info.rcWork.left,
            info.rcWork.top,
            info.rcWork.right,
            info.rcWork.bottom,
        )
    })
}

/// The primary monitor's work area, as a last resort when nothing else resolves.
pub fn primary_work_area() -> windows::core::Result<Rect> {
    let handle = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    work_area_of(handle).ok_or_else(|| {
        windows::core::Error::new(
            windows::Win32::Foundation::E_FAIL,
            "the primary monitor reported no work area",
        )
    })
}

/// The index of the monitor with the given handle, by matching its work area
/// against a fresh enumeration.
fn index_of(handle: HMONITOR) -> Option<usize> {
    // `MONITOR_DEFAULTTONULL` yields a null handle when the point or window is
    // on no monitor, which happens for a window being destroyed.
    if handle.is_invalid() {
        return None;
    }
    let work_area = work_area_of(handle)?;
    let monitors = monitors().ok()?;
    // Matching by rectangle rather than by re-enumerating handles keeps one
    // source of monitor identity: `Monitor::index`.
    monitors
        .iter()
        .position(|monitor| monitor.work_area == work_area)
}

fn monitor_info(handle: HMONITOR) -> Option<MONITORINFO> {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetMonitorInfoW(handle, &mut info) }
        .as_bool()
        .then_some(info)
}

/// How far local time is ahead of UTC, in minutes, right now.
///
/// Two readings taken a fraction apart: the arithmetic that turns them into an
/// offset lives in [`crate::history`] so it can be tested at any fixed offset.
/// A machine whose clock changes between the two calls reports a wrong offset
/// for this view only, which is why real time zones are read this way rather
/// than from the stored session.
pub fn local_offset_minutes() -> i32 {
    let (local, utc) = unsafe { (GetLocalTime(), GetSystemTime()) };
    crate::history::offset_minutes(clock(local), clock(utc))
}

fn clock(time: SYSTEMTIME) -> crate::history::WallClock {
    crate::history::WallClock {
        year: i64::from(time.wYear),
        month: u32::from(time.wMonth),
        day: u32::from(time.wDay),
        hour: u32::from(time.wHour),
        minute: u32::from(time.wMinute),
        second: u32::from(time.wSecond),
    }
}
