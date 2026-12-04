//! Transparent, click-through, never-activating overlay for the PoC.
//!
//! Window behaviour (see `docs/poc/visibility-focus-checklist.md`):
//! - `WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`
//! - `WS_POPUP` covering the primary monitor work area
//! - per-pixel alpha via `UpdateLayeredWindow`, so unpainted pixels are fully
//!   transparent and do not intercept clicks
//! - `WM_NCHITTEST` answers `HTTRANSPARENT` outside interactive targets, and
//!   `WM_LBUTTONDOWN` on a target is recorded as a hit

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::{Mutex, OnceLock};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HDC, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    GetWindowRect, IsWindowVisible, PostQuitMessage, RegisterClassW, SetWindowPos, ShowWindow,
    TranslateMessage, UpdateLayeredWindow, HWND_TOPMOST, MSG, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WM_CLOSE, WM_DESTROY, WM_HOTKEY,
    WM_LBUTTONDOWN, WM_NCHITTEST, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

use crate::geometry::{Circle, Rect, TargetLayout};
use crate::state::OverlayState;
use crate::win::{sys, EventLog};

const WINDOW_CLASS: PCWSTR = w!("AimAnywhereOverlayPoc");

const HOTKEY_SHOW_HIDE: i32 = 1;
const HOTKEY_PAUSE: i32 = 2;

const HIT_TRANSPARENT: isize = -1;
const HIT_CLIENT: isize = 1;

const AC_SRC_OVER: u8 = 0x00;
const AC_SRC_ALPHA: u8 = 0x01;

const COLOR_IDLE: (u8, u8, u8) = (231, 76, 60);
const COLOR_RING: (u8, u8, u8) = (255, 226, 216);
const COLOR_CENTER: (u8, u8, u8) = (255, 255, 255);
const RING_WIDTH: f32 = 4.0;

type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;

/// Process-wide state reachable from the window procedure.
struct App {
    hwnd: HWND,
    layout: TargetLayout,
    state: OverlayState,
    surface: Surface,
    log: EventLog,
    hits: u64,
}

static APP: OnceLock<Mutex<App>> = OnceLock::new();

// All Win32 handles in `App` are used exclusively from the overlay thread; the
// mutex only exists so the window procedure can reach the state.
unsafe impl Send for App {}

/// Run the overlay until the process is asked to quit.
pub fn run() -> AnyResult<()> {
    let _ = sys::enable_per_monitor_dpi_awareness();
    let log_path = EventLog::default_path();
    let mut log = EventLog::open_append(&log_path)?;
    install_panic_hook(log_path.clone());

    log.event(&format!("start pid={}", std::process::id()));
    // Fail loudly instead of losing every later evidence line on an
    // unwritable log path.
    log.verify_written()?;

    let instance = unsafe { GetModuleHandleW(None)? };
    let instance = HINSTANCE(instance.0);

    register_window_class(instance)?;

    let work_area = sys::work_area()?;
    let layout = TargetLayout::for_work_area(work_area);
    log.event(&format!(
        "work_area left={} top={} right={} bottom={}",
        work_area.left, work_area.top, work_area.right, work_area.bottom
    ));
    for (index, target) in layout.targets.iter().enumerate() {
        log.event(&format!(
            "layout target={index} x={} y={} r={}",
            target.x, target.y, target.radius
        ));
    }

    let hwnd = create_overlay_window(instance, work_area)?;
    log.event(&format!("hwnd={}", hwnd.0 as usize));

    let surface = Surface::new(work_area.width(), work_area.height())?;

    APP.set(Mutex::new(App {
        hwnd,
        layout: layout.clone(),
        state: OverlayState::hidden(),
        surface,
        log,
        hits: 0,
    }))
    .map_err(|_| "overlay state was already initialised")?;

    {
        let app = APP.get().expect("overlay state initialised above");
        let mut app = app.lock().map_err(|_| "overlay state is poisoned")?;
        // The overlay starts hidden; render one all-transparent frame so the
        // layered surface is valid before the first show.
        app.render()?;
    }

    register_hotkeys(hwnd)?;

    run_message_loop()?;

    finalize();
    Ok(())
}

/// Log a fatal error outside the normal event log (best effort).
pub fn report_fatal(error: &dyn std::error::Error) {
    let message = format!("fatal error: {error}");
    eprintln!("{message}");
    if let Ok(mut log) = EventLog::open_append(EventLog::default_path()) {
        log.event(&message);
    }
}

fn install_panic_hook(log_path: std::path::PathBuf) {
    std::panic::set_hook(Box::new(move |info| {
        let message = format!("panic: {info}");
        eprintln!("{message}");
        if let Ok(mut log) = EventLog::open_append(&log_path) {
            log.event(&message);
        }
    }));
}

fn register_window_class(instance: HINSTANCE) -> AnyResult<()> {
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
        lpszClassName: WINDOW_CLASS,
    };
    let atom = unsafe { RegisterClassW(&class) };
    if atom == 0 {
        return Err("RegisterClassW failed".into());
    }
    Ok(())
}

fn create_overlay_window(instance: HINSTANCE, work_area: Rect) -> AnyResult<HWND> {
    let ex_style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            WINDOW_CLASS,
            w!("aim-anywhere overlay PoC"),
            WS_POPUP,
            work_area.left,
            work_area.top,
            work_area.width(),
            work_area.height(),
            None,
            None,
            Some(instance),
            None,
        )?
    };
    // Keep the overlay above the foreground application without activating it.
    unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )?;
    }
    Ok(hwnd)
}

fn hotkey_modifiers() -> HOT_KEY_MODIFIERS {
    use crate::hotkeys::{USE_ALT, USE_CONTROL, USE_SHIFT};
    let mut modifiers = MOD_NOREPEAT;
    if USE_CONTROL {
        modifiers |= MOD_CONTROL;
    }
    if USE_ALT {
        modifiers |= MOD_ALT;
    }
    if USE_SHIFT {
        modifiers |= MOD_SHIFT;
    }
    modifiers
}

fn register_hotkeys(hwnd: HWND) -> AnyResult<()> {
    use crate::hotkeys::{PAUSE_DESCRIPTION, PAUSE_VK, SHOW_HIDE_DESCRIPTION, SHOW_HIDE_VK};
    let modifiers = hotkey_modifiers();
    unsafe {
        RegisterHotKey(Some(hwnd), HOTKEY_SHOW_HIDE, modifiers, SHOW_HIDE_VK).map_err(|error| {
            format!("{SHOW_HIDE_DESCRIPTION} (show/hide) could not be registered: {error}")
        })?;
        if let Err(error) = RegisterHotKey(Some(hwnd), HOTKEY_PAUSE, modifiers, PAUSE_VK) {
            let _ = UnregisterHotKey(Some(hwnd), HOTKEY_SHOW_HIDE);
            return Err(
                format!("{PAUSE_DESCRIPTION} (pause) could not be registered: {error}").into(),
            );
        }
    }
    if let Some(app) = APP.get() {
        if let Ok(mut app) = app.lock() {
            app.log.event(&format!(
                "hotkeys_registered show_hide={SHOW_HIDE_DESCRIPTION} pause={PAUSE_DESCRIPTION}"
            ));
        }
    }
    Ok(())
}

fn run_message_loop() -> AnyResult<()> {
    let mut message = MSG::default();
    loop {
        let result = unsafe { GetMessageW(&mut message, None, 0, 0) };
        if result.0 == -1 {
            return Err("GetMessageW failed".into());
        }
        if result.0 == 0 {
            return Ok(());
        }
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

fn finalize() {
    if let Some(app) = APP.get() {
        if let Ok(mut app) = app.lock() {
            let visible = app.state.is_visible() as u8;
            let paused = app.state.is_paused() as u8;
            let hits = app.hits;
            app.log.event(&format!(
                "process_exit visible={visible} paused={paused} hits={hits}"
            ));
        }
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let fallback = || unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };

    if message == WM_CLOSE {
        // Teardown must not need the state lock: `DestroyWindow` sends
        // `WM_DESTROY` back into this procedure before it returns.
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return LRESULT(0);
    }

    if message == WM_DESTROY {
        unsafe {
            let _ = UnregisterHotKey(Some(hwnd), HOTKEY_SHOW_HIDE);
            let _ = UnregisterHotKey(Some(hwnd), HOTKEY_PAUSE);
        }
        if let Some(app) = APP.get() {
            if let Ok(mut app) = app.lock() {
                app.log.event("hotkeys_unregistered");
            }
        }
        unsafe { PostQuitMessage(0) };
        return LRESULT(0);
    }

    if message == WM_HOTKEY {
        // State change and window syncing happen outside the window procedure
        // lock: ShowWindow and UpdateLayeredWindow send messages back into this
        // procedure, and a re-entrant `lock()` on the same thread would block.
        handle_hotkey(wparam.0 as i32);
        return LRESULT(0);
    }

    let Some(app) = APP.get() else {
        return fallback();
    };
    // `try_lock` never blocks: nested messages raised by our own window
    // operations fall through to the default procedure instead of deadlocking.
    let Ok(mut app) = app.try_lock() else {
        return fallback();
    };

    match message {
        WM_NCHITTEST => {
            let (x, y) = screen_point_from_lparam(lparam);
            // Only interactive pixels are hit-tested as ours; everything else
            // is transparent so the click reaches the application underneath.
            if app.state.accepts_input() && app.layout.hit_test(x, y).is_some() {
                LRESULT(HIT_CLIENT)
            } else {
                LRESULT(HIT_TRANSPARENT)
            }
        }
        WM_LBUTTONDOWN => {
            let (client_x, client_y) = client_point_from_lparam(lparam);
            let screen_x = client_x + app.layout.work_area.left;
            let screen_y = client_y + app.layout.work_area.top;
            if let Some(index) = app.state.hit_test(&app.layout, screen_x, screen_y) {
                app.hits += 1;
                let hits = app.hits;
                app.log.event(&format!(
                    "hit target={index} x={screen_x} y={screen_y} hits={hits}"
                ));
            } else {
                let visible = app.state.is_visible() as u8;
                let paused = app.state.is_paused() as u8;
                app.log.event(&format!(
                    "click_ignored x={screen_x} y={screen_y} visible={visible} paused={paused}"
                ));
            }
            LRESULT(0)
        }
        _ => fallback(),
    }
}

/// Apply a global shortcut. Runs outside the window-procedure lock.
fn handle_hotkey(hotkey: i32) {
    let Some(app) = APP.get() else { return };
    if let Ok(mut app) = app.lock() {
        app.log.event(&format!("hotkey_received id={hotkey}"));
        match hotkey {
            HOTKEY_SHOW_HIDE => {
                app.state.toggle_visible();
                let shown = app.state.is_visible() as u8;
                let paused = app.state.is_paused() as u8;
                app.log
                    .event(&format!("state visible={shown} paused={paused}"));
            }
            HOTKEY_PAUSE => {
                if !app.state.is_visible() {
                    // Pausing while hidden is meaningless; record it so the
                    // probe can tell the user pressed the key.
                    app.log.event("pause_ignored reason=hidden");
                } else {
                    app.state.toggle_paused();
                    let shown = app.state.is_visible() as u8;
                    let paused = app.state.is_paused() as u8;
                    app.log
                        .event(&format!("state visible={shown} paused={paused}"));
                }
            }
            other => {
                app.log.event(&format!("hotkey_unknown id={other}"));
            }
        }
    }
    sync_window();
}

/// Bring the layered surface up to date with the overlay state, then show or
/// hide the window. The surface must be re-rendered on every state change:
/// a layered window only shows what was last passed to `UpdateLayeredWindow`.
fn sync_window() {
    let Some(app) = APP.get() else { return };
    let Ok(mut app) = app.lock() else { return };
    let visible = app.state.is_visible();
    if visible {
        if let Err(error) = app.render() {
            app.log.event(&format!("render_error {error}"));
        }
    }
    if let Err(error) = app.apply_visibility(visible) {
        app.log.event(&format!("visibility_error {error}"));
    }
    // Paint evidence: a layered window that was never given pixels stays
    // invisible even when shown, so record what the surface actually holds.
    let nonzero = {
        let canvas = app.surface.canvas();
        canvas.iter().filter(|pixel| **pixel != 0).count()
    };
    let (shown, rect) = unsafe {
        (IsWindowVisible(app.hwnd).as_bool(), {
            let mut rect = RECT::default();
            let _ = GetWindowRect(app.hwnd, &mut rect);
            rect
        })
    };
    let (surface_width, surface_height) = (app.surface.width, app.surface.height);
    app.log.event(&format!(
        "paint_state visible={} is_window_visible={shown} nonzero_pixels={nonzero} rect={},{},{},{} surface={surface_width}x{surface_height}",
        visible as u8,
        rect.left,
        rect.top,
        rect.right,
        rect.bottom
    ));
}

impl App {
    fn render(&mut self) -> windows::core::Result<()> {
        let canvas = self.surface.canvas();
        for pixel in canvas.iter_mut() {
            *pixel = 0;
        }
        if self.state.is_visible() {
            // Paused draws the same layout dimmed, so the user still sees where
            // the targets were while the overlay ignores input.
            let dim = if self.state.is_paused() { 0.35 } else { 1.0 };
            for target in &self.layout.targets {
                draw_target(&mut self.surface, target, self.layout.work_area, dim);
            }
        }
        self.surface.present(self.hwnd, self.layout.work_area)
    }

    fn apply_visibility(&mut self, visible: bool) -> windows::core::Result<()> {
        unsafe {
            if visible {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )?;
            } else {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Pixel surface
// ---------------------------------------------------------------------------

struct Surface {
    dc: HDC,
    bitmap: HGDIOBJ,
    previous: HGDIOBJ,
    bits: *mut u32,
    width: i32,
    height: i32,
}

// The surface owns GDI handles and a raw pixel pointer; it is only ever used
// from the overlay thread, which serialises access through `APP`.
unsafe impl Send for Surface {}

impl Surface {
    fn new(width: i32, height: i32) -> AnyResult<Self> {
        let width = width.max(1);
        let height = height.max(1);
        let screen = unsafe { GetDC(None) };
        if screen.is_invalid() {
            return Err("GetDC failed".into());
        }
        let dc = unsafe { CreateCompatibleDC(Some(screen)) };
        unsafe { ReleaseDC(None, screen) };
        if dc.is_invalid() {
            return Err("CreateCompatibleDC failed".into());
        }

        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = width;
        // Negative height selects a top-down DIB, matching screen coordinates.
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB.0;

        let mut bits: *mut c_void = null_mut();
        let bitmap = unsafe {
            CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                .map_err(|error| format!("CreateDIBSection failed: {error}"))?
        };
        if bits.is_null() {
            unsafe {
                let _ = DeleteDC(dc);
            }
            return Err("CreateDIBSection returned no pixels".into());
        }
        let previous = unsafe { SelectObject(dc, bitmap.into()) };

        Ok(Self {
            dc,
            bitmap: bitmap.into(),
            previous,
            bits: bits.cast::<u32>(),
            width,
            height,
        })
    }

    fn canvas(&mut self) -> &mut [u32] {
        let len = (self.width as usize) * (self.height as usize);
        unsafe { std::slice::from_raw_parts_mut(self.bits, len) }
    }

    fn present(&self, hwnd: HWND, work_area: Rect) -> windows::core::Result<()> {
        let destination = POINT {
            x: work_area.left,
            y: work_area.top,
        };
        let size = SIZE {
            cx: self.width,
            cy: self.height,
        };
        let source = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA,
        };
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                None,
                Some(&destination),
                Some(&size),
                Some(self.dc),
                Some(&source),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if !self.previous.is_invalid() {
                SelectObject(self.dc, self.previous);
            }
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.dc);
        }
    }
}

/// Draw one target: soft-edged filled circle, a light ring and a centre dot.
fn draw_target(surface: &mut Surface, target: &Circle, work_area: Rect, dim: f32) {
    let cx = target.x - work_area.left;
    let cy = target.y - work_area.top;
    let radius = target.radius as f32;
    let outer = radius + 1.0;

    let min_x = (cx as f32 - outer).floor().max(0.0) as i32;
    let max_x = (cx as f32 + outer).ceil().min((surface.width - 1) as f32) as i32;
    let min_y = (cy as f32 - outer).floor().max(0.0) as i32;
    let max_y = (cy as f32 + outer).ceil().min((surface.height - 1) as f32) as i32;
    if min_x > max_x || min_y > max_y {
        return;
    }

    let width = surface.width as usize;
    let canvas = surface.canvas();
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let dx = x as f32 + 0.5 - cx as f32;
            let dy = y as f32 + 0.5 - cy as f32;
            let distance = (dx * dx + dy * dy).sqrt();
            // One-pixel antialiased coverage at the circle edge.
            let coverage = (radius + 0.5 - distance).clamp(0.0, 1.0);
            let mut alpha = coverage;
            if alpha <= 0.0 {
                continue;
            }

            let (mut red, mut green, mut blue) = COLOR_IDLE;
            if distance >= radius - RING_WIDTH {
                (red, green, blue) = COLOR_RING;
            }
            alpha *= 0.85 * dim;

            if distance <= 3.0 {
                (red, green, blue) = COLOR_CENTER;
                alpha = coverage;
            }

            let index = (y as usize) * width + (x as usize);
            blend_over(&mut canvas[index], alpha, red, green, blue);
        }
    }
}

/// Source-over compositing for premultiplied BGRA pixels.
fn blend_over(pixel: &mut u32, alpha: f32, red: u8, green: u8, blue: u8) {
    let alpha = alpha.clamp(0.0, 1.0);
    if alpha <= 0.0 {
        return;
    }
    let destination_alpha = ((*pixel >> 24) & 0xff) as f32 / 255.0;
    let destination_red = ((*pixel >> 16) & 0xff) as f32 / 255.0;
    let destination_green = ((*pixel >> 8) & 0xff) as f32 / 255.0;
    let destination_blue = (*pixel & 0xff) as f32 / 255.0;

    let inverse = 1.0 - alpha;
    let out_alpha = alpha + destination_alpha * inverse;
    let out_red = (red as f32 / 255.0) * alpha + destination_red * inverse;
    let out_green = (green as f32 / 255.0) * alpha + destination_green * inverse;
    let out_blue = (blue as f32 / 255.0) * alpha + destination_blue * inverse;

    let channel = |value: f32| -> u32 { (value.clamp(0.0, 1.0) * 255.0).round() as u32 };
    *pixel = (channel(out_alpha) << 24)
        | (channel(out_red) << 16)
        | (channel(out_green) << 8)
        | channel(out_blue);
}

fn client_point_from_lparam(lparam: LPARAM) -> (i32, i32) {
    let value = lparam.0;
    let x = (value & 0xffff) as u16 as i16 as i32;
    let y = ((value >> 16) & 0xffff) as u16 as i16 as i32;
    (x, y)
}

fn screen_point_from_lparam(lparam: LPARAM) -> (i32, i32) {
    client_point_from_lparam(lparam)
}

#[allow(dead_code)]
fn cursor_position() -> windows::core::Result<POINT> {
    let mut point = POINT::default();
    unsafe { GetCursorPos(&mut point)? };
    Ok(point)
}

#[allow(dead_code)]
fn null_hwnd() -> HWND {
    HWND(null_mut())
}

#[allow(dead_code)]
fn null_ptr() -> *const c_void {
    null()
}
