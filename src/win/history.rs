//! The history window: stored sessions, one line each.
//!
//! A `LISTBOX` rather than the overlay's per-pixel surface: selection, scrolling
//! and text metrics come from user32, and the window is an ordinary opaque
//! top-level window, so nothing here touches `UpdateLayeredWindow`.
//!
//! Being a normal window is also what makes training behave: opening it makes it
//! the foreground window, and the overlay's foreground subscriber pauses the
//! session under the rule that already applies to switching to any application.

use std::sync::atomic::{AtomicIsize, Ordering};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetStockObject, DEFAULT_GUI_FONT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect,
    GetForegroundWindow, GetWindowThreadProcessId, IsWindow, RegisterClassW, SendMessageW,
    SetForegroundWindow, SetWindowPos, SetWindowTextW, ShowWindow, CW_USEDEFAULT, HMENU,
    HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOW, WM_CLOSE, WM_DESTROY, WM_SIZE,
    WNDCLASSW, WS_CHILD, WS_OVERLAPPEDWINDOW, WS_VISIBLE, WS_VSCROLL,
};

use crate::history::{self, StoredRows};
use crate::win::overlay;

const HISTORY_CLASS: PCWSTR = w!("AimAnywhereHistory");
const LIST_CLASS: PCWSTR = w!("LISTBOX");
const WINDOW_TITLE: &str = "训练记录";

/// The window handle, so a second open focuses the existing window instead of
/// creating another one.
static HISTORY_HWND: AtomicIsize = AtomicIsize::new(0);

/// List box messages, kept local so the intent of each call is visible here.
const LB_ADDSTRING: u32 = 0x0180;
const LB_SETTOPINDEX: u32 = 0x0197;
const LB_GETCOUNT: u32 = 0x018B;
const WM_SETFONT: u32 = 0x0030;

/// Opens the history window, or brings the existing one to the front.
///
/// `rows` is read before the window is touched: a read failure is reported in
/// the window body, and nothing here waits on the session while it draws.
pub fn show(rows: StoredRows, offset_minutes: i32) {
    let existing = HWND(HISTORY_HWND.load(Ordering::SeqCst) as *mut std::ffi::c_void);
    if !existing.0.is_null() && unsafe { IsWindow(Some(existing)) }.as_bool() {
        refill(existing, &rows, offset_minutes);
        raise(existing);
        activate(existing);
        log_shown(existing, &rows);
        return;
    }
    match unsafe { create(&rows, offset_minutes) } {
        Ok(hwnd) => {
            HISTORY_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
            raise(hwnd);
            activate(hwnd);
            log_shown(hwnd, &rows);
        }
        Err(error) => {
            overlay::log_event(&format!("history_window_failed error={error}"));
            overlay::notify("无法打开训练记录窗口。");
        }
    }
}

/// The handle of the open window, for the probe. `None` when it is closed.
pub fn hwnd() -> Option<HWND> {
    let raw = HISTORY_HWND.load(Ordering::SeqCst);
    if raw == 0 {
        return None;
    }
    let hwnd = HWND(raw as *mut std::ffi::c_void);
    unsafe { IsWindow(Some(hwnd)) }.as_bool().then_some(hwnd)
}

/// The list control inside the window, for the probe's row count.
pub fn list() -> Option<HWND> {
    let hwnd = hwnd()?;
    let list = unsafe { windows::Win32::UI::WindowsAndMessaging::GetDlgItem(Some(hwnd), LIST_ID) };
    list.ok()
}

/// How many rows the list currently shows.
pub fn row_count() -> Option<usize> {
    let list = list()?;
    let count = unsafe { SendMessageW(list, LB_GETCOUNT, None, None) };
    Some(count.0 as usize)
}

/// Keep the window above the overlay.
///
/// The overlay is `WS_EX_TOPMOST` and, while a session is paused, paints a
/// dimmed backdrop over the whole monitor. Without this the history window would
/// open *behind* that backdrop and look like nothing happened.
fn raise(hwnd: HWND) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// Bring the window to the foreground, which is what pauses a running session.
///
/// `SetForegroundWindow` is refused while another process owns the foreground,
/// so when it is refused the input queues are attached for the duration of one
/// more attempt. Without this the overlay would still be the foreground
/// application as far as the system is concerned, the foreground event would
/// never fire, and the session would keep capturing clicks behind the window.
fn activate(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        if SetForegroundWindow(hwnd).as_bool() {
            return;
        }
        let foreground = GetForegroundWindow();
        let foreground_thread = GetWindowThreadProcessId(foreground, None);
        let current = GetCurrentThreadId();
        if foreground_thread == 0 || foreground_thread == current {
            return;
        }
        let attached = AttachThreadInput(current, foreground_thread, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let raised = SetForegroundWindow(hwnd).as_bool();
        if attached {
            let _ = AttachThreadInput(current, foreground_thread, false);
        }
        overlay::log_event(&format!(
            "history_activated window={} attached={attached} raised={raised}",
            hwnd.0 as usize
        ));
    }
}

fn log_shown(hwnd: HWND, rows: &StoredRows) {
    let state = match rows {
        StoredRows::Rows(_) => "rows",
        StoredRows::Empty => "empty",
        StoredRows::Unavailable(_) => "unavailable",
    };
    let detail = match rows {
        StoredRows::Unavailable(reason) => format!(" reason={reason}"),
        _ => String::new(),
    };
    overlay::log_event(&format!(
        "history_shown window={} rows={} state={state}{detail}",
        hwnd.0 as usize,
        rows.len()
    ));
}

/// Create the window and its list in one step, so a failure leaves nothing open.
unsafe fn create(rows: &StoredRows, offset_minutes: i32) -> windows::core::Result<HWND> {
    register_class()?;
    let instance = GetModuleHandleW(None)?;
    let hwnd = CreateWindowExW(
        Default::default(),
        HISTORY_CLASS,
        &windows::core::HSTRING::from(WINDOW_TITLE),
        WS_OVERLAPPEDWINDOW,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        980,
        560,
        None,
        None,
        Some(instance.into()),
        None,
    )?;
    let list = CreateWindowExW(
        Default::default(),
        LIST_CLASS,
        PCWSTR::null(),
        WS_CHILD | WS_VISIBLE | WS_VSCROLL,
        0,
        0,
        0,
        0,
        Some(hwnd),
        Some(HMENU(LIST_ID as *mut std::ffi::c_void)),
        Some(instance.into()),
        None,
    )?;
    // The stock GUI font: the control does its own text metrics, and using the
    // system default keeps the window looking like a normal application.
    let font = GetStockObject(DEFAULT_GUI_FONT);
    SendMessageW(
        list,
        WM_SETFONT,
        Some(WPARAM(font.0 as usize)),
        Some(LPARAM(1)),
    );
    resize(hwnd, list);
    refill(hwnd, rows, offset_minutes);
    Ok(hwnd)
}

fn register_class() -> windows::core::Result<()> {
    let instance = unsafe { GetModuleHandleW(None)? };
    let class = WNDCLASSW {
        style: Default::default(),
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance.into(),
        hIcon: Default::default(),
        hCursor: Default::default(),
        hbrBackground: Default::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: HISTORY_CLASS,
    };
    // Registering twice is not an error worth reporting: the class is enough.
    unsafe { RegisterClassW(&class) };
    Ok(())
}

/// Replace the list contents with these rows, newest first.
fn refill(hwnd: HWND, rows: &StoredRows, offset_minutes: i32) {
    let Some(list) =
        (unsafe { windows::Win32::UI::WindowsAndMessaging::GetDlgItem(Some(hwnd), LIST_ID) }).ok()
    else {
        return;
    };
    unsafe {
        SendMessageW(list, LB_RESET_CONTENT, None, None);
    }
    let lines: Vec<String> = match rows {
        StoredRows::Rows(rows) => {
            // The store returns oldest first; the list is read newest first.
            rows.iter()
                .rev()
                .map(|session| history::format_row(session, offset_minutes))
                .collect()
        }
        StoredRows::Empty => {
            vec!["还没有训练记录。按 Ctrl+Alt+Shift+A 显示叠加层开始训练。".to_string()]
        }
        StoredRows::Unavailable(reason) => {
            vec![format!("训练记录暂时无法读取。原因见日志：{reason}")]
        }
    };
    for line in &lines {
        let text = windows::core::HSTRING::from(line.as_str());
        unsafe {
            SendMessageW(
                list,
                LB_ADDSTRING,
                None,
                Some(LPARAM(text.as_ptr() as isize)),
            );
        }
    }
    unsafe {
        SendMessageW(list, LB_SETTOPINDEX, Some(WPARAM(0)), None);
        let title = match rows {
            StoredRows::Rows(rows) => format!("{WINDOW_TITLE} - {}", history::summary(rows)),
            StoredRows::Empty => format!("{WINDOW_TITLE} - 暂无记录"),
            StoredRows::Unavailable(_) => format!("{WINDOW_TITLE} - 不可用"),
        };
        let _ = SetWindowTextW(hwnd, &windows::core::HSTRING::from(title));
    }
    overlay::log_event(&format!(
        "history_filled window={} lines={}",
        hwnd.0 as usize,
        lines.len()
    ));
}

fn resize(hwnd: HWND, list: HWND) {
    let mut bounds = windows::Win32::Foundation::RECT::default();
    unsafe {
        if GetClientRect(hwnd, &mut bounds).is_err() {
            return;
        }
        let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
            list,
            None,
            0,
            0,
            bounds.right - bounds.left,
            bounds.bottom - bounds.top,
            windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER
                | windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE,
        );
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Same containment as the other procedures: a panic while drawing the list
    // must not abort the resident process.
    crate::resilience::guarded(
        |info| overlay::report_proc_panic("history_proc", info),
        || unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
        || unsafe { handle_message(hwnd, message, wparam, lparam) },
    )
}

unsafe fn handle_message(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_SIZE => {
            if let Ok(list) =
                windows::Win32::UI::WindowsAndMessaging::GetDlgItem(Some(hwnd), LIST_ID)
            {
                resize(hwnd, list);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            // Destroyed rather than hidden, so the next open reads the store
            // again instead of showing a list that may be out of date.
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            // Only the current window clears the slot: a stale handle from an
            // earlier window must not be erased by a later one closing.
            let _ = HISTORY_HWND.compare_exchange(
                hwnd.0 as isize,
                0,
                Ordering::SeqCst,
                Ordering::SeqCst,
            );
            overlay::log_event(&format!("history_closed window={}", hwnd.0 as usize));
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

/// Control id of the list, and the identifier `GetDlgItem` addresses.
const LIST_ID: i32 = 1000;
/// Reset the list before refilling it.
const LB_RESET_CONTENT: u32 = 0x0184;
