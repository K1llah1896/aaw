//! Tray icon and its menu.
//!
//! The icon needs a window to receive its callback messages, and the popup menu
//! needs an owner that can become the foreground window (otherwise clicking
//! somewhere else does not dismiss it). Both are served by one hidden
//! top-level `WS_POPUP` window on the overlay thread, so the process still owns
//! a single mutex and a single message loop.
//!
//! The module owns no training state: it renders a [`MenuState`] snapshot and
//! reports the chosen [`Command`] back to the overlay.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::OnceLock;

use windows::core::HSTRING;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DefWindowProcW, DestroyMenu, GetCursorPos, LoadIconW,
    MessageBoxW, PostMessageW, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow,
    TrackPopupMenu, IDI_APPLICATION, MB_ICONINFORMATION, MB_OK, MF_CHECKED, MF_GRAYED, MF_STRING,
    TPM_RIGHTBUTTON, WM_APP, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};

use crate::win::overlay::{self, Command};

const TRAY_CLASS: PCWSTR = w!("aim-anywhere-tray");
const TRAY_ICON_ID: u32 = 1;
/// Callback message the shell sends to the tray window.
const TRAY_CALLBACK: u32 = WM_APP + 1;
/// Menu command ids. Small, stable numbers so a probe can post `WM_COMMAND`
/// with the same value a real click produces.
pub const MENU_TOGGLE_SHOW: usize = 1;
pub const MENU_TOGGLE_PAUSE: usize = 2;
pub const MENU_TOGGLE_BLUR: usize = 3;
pub const MENU_HISTORY: usize = 4;
pub const MENU_EXPORT: usize = 5;
pub const MENU_OPEN_DATA: usize = 6;
pub const MENU_EXIT: usize = 7;

/// Window handle of the tray window, in an `AtomicUsize` because `HWND` is a
/// raw pointer and statics need `Sync`.
static TRAY_WINDOW: AtomicUsize = AtomicUsize::new(0);
static ICON_ADDED: AtomicBool = AtomicBool::new(false);
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();

/// Register the tray window class and create the (never shown) tray window.
pub fn create(instance: HINSTANCE) -> windows::core::Result<HWND> {
    let class = WNDCLASSW {
        style: Default::default(),
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: Default::default(),
        hCursor: Default::default(),
        hbrBackground: Default::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: TRAY_CLASS,
    };
    unsafe {
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let hwnd = windows::Win32::UI::WindowsAndMessaging::CreateWindowExW(
            WS_EX_TOOLWINDOW,
            TRAY_CLASS,
            w!("aim-anywhere tray"),
            // A popup without `WS_VISIBLE`: never drawn, never in the taskbar.
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )?;
        TRAY_WINDOW.store(hwnd.0 as usize, Ordering::SeqCst);
        Ok(hwnd)
    }
}

pub fn hwnd() -> Option<HWND> {
    let value = TRAY_WINDOW.load(Ordering::SeqCst);
    if value == 0 {
        None
    } else {
        Some(HWND(value as *mut core::ffi::c_void))
    }
}

/// Add the icon to the notification area. Returns whether the shell accepted it.
pub fn install() -> bool {
    let Some(hwnd) = hwnd() else {
        return false;
    };
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: TRAY_CALLBACK,
        ..Default::default()
    };
    // The stock application icon: no resource compilation step for a PoC.
    match unsafe { LoadIconW(None, IDI_APPLICATION) } {
        Ok(icon) => data.hIcon = icon,
        Err(_) => data.uFlags = NIF_MESSAGE | NIF_TIP,
    }
    fill_wide(&mut data.szTip, "aim-anywhere");
    let added = unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool();
    ICON_ADDED.store(added, Ordering::SeqCst);
    added
}

/// Remove the icon. Safe to call when it was never added.
pub fn remove() -> bool {
    if !ICON_ADDED.swap(false, Ordering::SeqCst) {
        return false;
    }
    let Some(hwnd) = hwnd() else {
        return false;
    };
    let data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        ..Default::default()
    };
    unsafe { Shell_NotifyIconW(NIM_DELETE, &data) }.as_bool()
}

/// Show an information box. Used for startup failures and for a second launch;
/// the probe suppresses these with `AIM_ANYWHERE_HEADLESS=1`.
pub fn notify(message: &str) {
    unsafe {
        let text = HSTRING::from(message);
        let caption = HSTRING::from("aim-anywhere");
        let _ = MessageBoxW(None, &text, &caption, MB_OK | MB_ICONINFORMATION);
    }
}

fn fill_wide(target: &mut [u16], text: &str) {
    let mut units: Vec<u16> = text.encode_utf16().collect();
    units.truncate(target.len().saturating_sub(1));
    target[..units.len()].copy_from_slice(&units);
    target[units.len()] = 0;
}

/// Pop up the menu at the pointer. The chosen entry is delivered back to this
/// window as `WM_COMMAND`, which runs the same path a probe can drive directly.
fn show_menu(hwnd: HWND) {
    let Some(state) = overlay::menu_state() else {
        return;
    };
    let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
        overlay::log_event("tray_menu_failed stage=create");
        return;
    };
    let show = if state.visible {
        "隐藏叠加层"
    } else {
        "显示叠加层"
    };
    let pause = if state.paused {
        "继续训练"
    } else {
        "暂停训练"
    };
    // Built fresh on every popup: the menu is the state, so there is no second
    // copy of it to keep in sync.
    let entries: [(usize, &str, u32); 7] = [
        (MENU_TOGGLE_SHOW, show, 0),
        // Pausing nothing is not an action worth offering.
        (
            MENU_TOGGLE_PAUSE,
            pause,
            if state.visible { 0 } else { MF_GRAYED.0 },
        ),
        (
            MENU_TOGGLE_BLUR,
            "模糊背景",
            if state.blur { MF_CHECKED.0 } else { 0 },
        ),
        (MENU_HISTORY, "训练记录...", 0),
        (MENU_EXPORT, "导出训练记录", 0),
        (MENU_OPEN_DATA, "打开数据文件夹", 0),
        (MENU_EXIT, "退出", 0),
    ];
    unsafe {
        // A separator opens each group: training settings, results, exit.
        let separators = [3usize, 5, 6];
        for (index, (id, label, extra)) in entries.iter().enumerate() {
            if separators.contains(&index) {
                let _ = AppendMenuW(menu, MENU_ITEM_SEPARATOR, 0, PCWSTR::null());
            }
            let flags =
                windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_FLAGS(MF_STRING.0 | extra);
            let label = windows::core::HSTRING::from(*label);
            if let Err(error) = AppendMenuW(menu, flags, *id, &label) {
                overlay::log_event(&format!("tray_menu_failed stage=append error={error}"));
            }
        }
    }
    let mut point = POINT::default();
    let positioned = unsafe { GetCursorPos(&mut point) }.is_ok();
    // The owner must be foreground or the menu stays on screen after the user
    // clicks elsewhere; this is the documented Win32 requirement, not a hack.
    unsafe {
        let _ = SetForegroundWindow(hwnd);
        if positioned {
            let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, point.x, point.y, None, hwnd, None);
            // Without this the menu can reopen on the next click: the owner
            // stays in the shell's "menu active" state.
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        }
        let _ = DestroyMenu(menu);
    }
}

const MENU_ITEM_SEPARATOR: windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_FLAGS =
    windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_FLAGS(0x800);

const WM_NULL: u32 = 0x0000;
const WM_COMMAND: u32 = 0x0111;
const WM_DESTROY: u32 = 0x0002;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_CONTEXTMENU: u32 = 0x007B;

fn command_from_menu_id(id: usize) -> Option<Command> {
    match id {
        MENU_TOGGLE_SHOW => Some(Command::ToggleShow),
        MENU_TOGGLE_PAUSE => Some(Command::TogglePause),
        MENU_TOGGLE_BLUR => Some(Command::ToggleBlur),
        MENU_HISTORY => Some(Command::OpenHistory),
        MENU_EXPORT => Some(Command::ExportHistory),
        MENU_OPEN_DATA => Some(Command::OpenDataFolder),
        MENU_EXIT => Some(Command::Exit),
        _ => None,
    }
}

fn taskbar_created() -> u32 {
    *TASKBAR_CREATED.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Same containment as the overlay procedure: a panic here would abort the
    // resident process, and the tray is one of the two ways out of it.
    crate::resilience::guarded(
        |info| overlay::report_proc_panic("tray_proc", info),
        || unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
        || unsafe { handle_message(hwnd, message, wparam, lparam) },
    )
}

unsafe fn handle_message(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let fallback = || unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };

    // Explorer restarted: every notification icon is gone and must be re-added.
    if message == taskbar_created() && message != 0 {
        ICON_ADDED.store(false, Ordering::SeqCst);
        let added = install();
        overlay::log_event(if added {
            "tray_reinstalled reason=taskbar_created"
        } else {
            "tray_failed stage=reinstall reason=taskbar_created"
        });
        return LRESULT(0);
    }

    if message == TRAY_CALLBACK {
        // `lparam` carries the mouse message, `wparam` the icon id.
        match lparam.0 as u32 {
            WM_LBUTTONUP | WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
            _ => {}
        }
        return LRESULT(0);
    }

    if message == WM_COMMAND {
        // Low word is the identifier; high word is 0 for a menu item.
        let id = wparam.0 & 0xffff;
        if let Some(command) = command_from_menu_id(id) {
            overlay::handle_command("tray", command);
        }
        return LRESULT(0);
    }

    if message == WM_DESTROY {
        remove();
        return LRESULT(0);
    }

    fallback()
}

/// Whether the shell currently owns our icon.
pub fn icon_installed() -> bool {
    ICON_ADDED.load(Ordering::SeqCst)
}
