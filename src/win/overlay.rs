//! Overlay window: capture-state routing, blurred backdrop, HUD, and the
//! Classic training session it drives.
//!
//! Window behaviour (see `docs/poc/visibility-focus-checklist.md`):
//! - `WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`
//! - `WS_POPUP` covering the primary monitor work area
//! - per-pixel alpha via `UpdateLayeredWindow`
//! - `WM_NCHITTEST` answers `HTCLIENT` while the overlay is capturing and
//!   `HTTRANSPARENT` while paused or hidden, so a capturing overlay owns every
//!   click inside the work area and releases them the moment it is paused

use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, COLORREF, ERROR_ALREADY_EXISTS, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT,
    RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW, GetDC,
    ReleaseDC, SelectObject, SetBkMode, SetStretchBltMode, SetTextColor, StretchBlt,
    ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, CLIP_DEFAULT_PRECIS,
    COLORONCOLOR, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_LEFT, DT_SINGLELINE, DT_TOP,
    FF_DONTCARE, FW_BOLD, HALFTONE, HDC, HFONT, HGDIOBJ, OUT_TT_PRECIS, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClassNameW, GetCursorPos,
    GetForegroundWindow, GetMessageW, GetWindowRect, IsWindowVisible, PostMessageW,
    PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetWindowPos, ShowWindow,
    TranslateMessage, UpdateLayeredWindow, HWND_TOPMOST, MSG, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, ULW_ALPHA,
    WINEVENT_OUTOFCONTEXT, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_HOTKEY,
    WM_LBUTTONDOWN, WM_NCHITTEST, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

use crate::display::{self, Monitor};
use crate::geometry::{Circle, Rect};
use crate::hotkeys::{PAUSE_DESCRIPTION, PAUSE_VK, SHOW_HIDE_DESCRIPTION, SHOW_HIDE_VK};
use crate::hud;
use crate::mode::Mode;
use crate::paths;
use crate::sensitivity::Scale;
use crate::session::{Attempt, Phase, Session};
use crate::settings;
use crate::store::{SessionRecord, Store, Stored};
use crate::win::{sys, tray, EventLog};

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
const COLOR_HUD: (u8, u8, u8) = (236, 240, 244);
const COLOR_HUD_PAUSED: (u8, u8, u8) = (255, 196, 92);
const RING_WIDTH: f32 = 4.0;

/// Backdrop strength while capturing.
const BACKDROP_ALPHA: f32 = 0.85;
/// How much the backdrop darkens the desktop behind it.
const BACKDROP_DIM: f32 = 0.55;
/// The backdrop is captured at this divisor and upsampled, which is both
/// cheaper than blurring a full-resolution frame and visually identical once
/// blurred.
const BACKDROP_SCALE: i32 = 4;
const BACKDROP_BLUR_RADIUS: i32 = 10;
const BACKDROP_BLUR_PASSES: usize = 3;

const EVENT_MIN_FOREGROUND: u32 = 0x0003;

/// Name of the private message that the probe posts to raise a real panic
/// inside the window procedure. Registered by name so the id does not collide
/// with a system message and no other process can guess it.
const PANIC_TEST_MESSAGE_NAME: PCWSTR = w!("aim-anywhere.panic-test");

type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;

/// Process-wide state reachable from the window procedure.
struct App {
    hwnd: HWND,
    /// The monitor the overlay occupies. The work area, the DPI and the window
    /// rectangle all come from here, so there is one answer to "which screen".
    monitor: Monitor,
    session: Session,
    /// The profile-level scale: reference-DPI pixels per degree. The session
    /// runs at `scale.at_dpi(monitor.dpi)`, which is what the geometry uses.
    scale: Scale,
    /// Name of the profile behind that scale, or `none` for the default.
    profile_name: String,
    surface: Surface,
    text_surface: Surface,
    hud_font: HFONT,
    backdrop: Option<Vec<u32>>,
    blur_enabled: bool,
    log: EventLog,
    store: Option<Store>,
    started_at_ms: u64,
    /// The window that held the foreground when the current session started, or
    /// the last one it moved to. Repeats are ignored: some applications reassert
    /// the foreground many times a second, and each assertion would otherwise
    /// pause a session that the user never interrupted.
    last_foreground: isize,
    epoch: Instant,
}

impl App {
    fn work_area(&self) -> Rect {
        self.monitor.work_area
    }

    fn dpi(&self) -> u32 {
        self.monitor.dpi
    }

    /// The scale the geometry actually uses: the profile's, corrected for the
    /// monitor the overlay occupies.
    fn effective_scale(&self) -> Scale {
        self.scale.at_dpi(self.dpi())
    }

    fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }

    fn visible(&self) -> bool {
        self.session.phase() != Phase::Idle
    }

    fn capturing(&self) -> bool {
        self.session.phase() == Phase::Capturing
    }

    fn paused(&self) -> bool {
        self.session.phase() == Phase::Paused
    }
}

static APP: OnceLock<Mutex<App>> = OnceLock::new();

// All Win32 handles in `App` are used exclusively from the overlay thread; the
// mutex only exists so the window procedure can reach the state.
unsafe impl Send for App {}

/// What the user can ask the application to do. Every entry point -- a global
/// shortcut, the tray menu, or the probe -- produces one of these, so the
/// behaviour cannot drift between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Start a session, or end the running one.
    ToggleShow,
    /// Pause or resume without ending the session.
    TogglePause,
    /// Turn the blurred backdrop on or off and remember the choice.
    ToggleBlur,
    /// Open the window that lists the stored training sessions.
    OpenHistory,
    /// Write every stored session to a CSV file and reveal it.
    ExportHistory,
    /// Open the profile directory in the file manager.
    OpenDataFolder,
    /// End the session and quit.
    Exit,
}

impl Command {
    fn name(self) -> &'static str {
        match self {
            Command::ToggleShow => "toggle_show",
            Command::TogglePause => "toggle_pause",
            Command::ToggleBlur => "toggle_blur",
            Command::OpenHistory => "open_history",
            Command::ExportHistory => "export_history",
            Command::OpenDataFolder => "open_data_folder",
            Command::Exit => "exit",
        }
    }
}

/// The state the tray menu renders. A snapshot, so the menu never holds the
/// overlay's lock while it is on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuState {
    pub visible: bool,
    pub paused: bool,
    pub blur: bool,
}

/// Name of the mutex that marks the one running instance. `Local\` scopes it to
/// the logon session, which is the same scope a global shortcut lives in.
const INSTANCE_MUTEX: PCWSTR = w!("Local\\aim-anywhere.single-instance");

/// Set when the exit was asked for through the tray. The window procedure reads
/// it to say where the exit came from.
static EXIT_FROM_TRAY: AtomicBool = AtomicBool::new(false);

/// The installed foreground watch, kept so it can be released at exit. Held as
/// a raw pointer value, `0` for none, because `HWINEVENTHOOK` is not `Send`.
static FOREGROUND_HOOK: AtomicIsize = AtomicIsize::new(0);

/// Id of [`PANIC_TEST_MESSAGE_NAME`] once `run` has registered it, `0` before.
static PANIC_TEST_MESSAGE: AtomicU32 = AtomicU32::new(0);

/// Run the overlay until the process is asked to quit.
pub fn run() -> AnyResult<()> {
    // Claim the instance before touching the log: a second launch must leave
    // the running copy's files alone.
    let Some(_instance) = claim_single_instance()? else {
        notify_user(
            "aim-anywhere 已在运行。\n\n请使用任务栏通知区域中的图标来控制它；\
             若要重新开始，请先从该菜单退出。",
        );
        return Ok(());
    };

    // Every coordinate below is a physical pixel only while this succeeds, so
    // the result belongs in the log rather than in a discarded `Result`. The log
    // does not exist yet, which is why the outcome is carried down to it.
    let dpi_awareness = sys::enable_per_monitor_dpi_awareness();
    let log_path = EventLog::default_path();
    let mut log = EventLog::open_for_startup(&log_path)?;
    install_panic_hook(log_path.clone());

    log.event(&format!("start pid={}", std::process::id()));
    match &dpi_awareness {
        Ok(()) => log.event("dpi_awareness context=per-monitor-v2"),
        Err(error) => log.event(&format!("dpi_awareness_failed error={error}")),
    }
    // Fail loudly instead of losing every later evidence line on an
    // unwritable log path.
    log.verify_written()?;

    let settings = load_settings(&mut log);
    let store = open_store(&mut log);

    let instance = unsafe { GetModuleHandleW(None)? };
    let instance = HINSTANCE(instance.0);

    register_window_class(instance)?;
    register_panic_test_message(&mut log);

    let monitors = sys::monitors()?;
    for monitor in &monitors {
        log.event(&format!(
            "monitor index={} device={} dpi={} primary={} work={},{},{},{}",
            monitor.index,
            monitor.device,
            monitor.dpi,
            monitor.primary as u8,
            monitor.work_area.left,
            monitor.work_area.top,
            monitor.work_area.right,
            monitor.work_area.bottom
        ));
    }
    let monitor = select_monitor(&monitors, &mut log)?;
    let work_area = monitor.work_area;
    // The scale depends on the work area (the screen spans some number of
    // degrees), so its line comes after the work area is known.
    // A profile that resolves names itself; anything else is reported as the
    // default, so `session_start` never claims a profile it did not use.
    let (scale, problem) = settings.sensitivity.active_scale();
    let profile_name = match problem {
        Some(problem) => {
            log.event(&problem.event());
            "none".to_string()
        }
        None => {
            let name = settings
                .sensitivity
                .active
                .clone()
                .unwrap_or_else(|| "none".to_string());
            log.event(&scale.active_event(&name, work_area.width()));
            name
        }
    };

    let hwnd = create_overlay_window(instance, &monitor)?;
    log.event(&format!("hwnd={}", hwnd.0 as usize));

    // The tray window must exist before the first icon, and a missing tray is
    // not fatal: the shortcuts alone still control the overlay.
    if let Err(error) = tray::create(instance) {
        log.event(&format!("tray_failed stage=window error={error}"));
    }

    let surface = Surface::new(work_area.width(), work_area.height())?;
    let text_surface = Surface::new(work_area.width(), work_area.height())?;
    let hud_font = create_font(hud::HUD_FONT_HEIGHT)?;

    // The profile itself was reported right after the work area was read; what
    // is decided here is the geometry the scale produces on this monitor.
    let effective = scale.at_dpi(monitor.dpi);
    let session = Session::new(Mode::classic(), effective, work_area, seed());
    if let Some(limited) = session.geometry().limit_event(effective.pixels_per_degree) {
        log.event(&limited);
    }

    APP.set(Mutex::new(App {
        hwnd,
        monitor,
        session,
        scale,
        profile_name,
        surface,
        text_surface,
        hud_font,
        backdrop: None,
        blur_enabled: settings.overlay.blur,
        log,
        store,
        started_at_ms: 0,
        last_foreground: 0,
        epoch: Instant::now(),
    }))
    .map_err(|_| "overlay state was already initialised")?;

    {
        let app = APP.get().expect("overlay state initialised above");
        let mut app = crate::resilience::lock_recovering_poison(app);
        // The overlay starts hidden; render one all-transparent frame so the
        // layered surface is valid before the first show.
        app.render()?;
    }

    register_hotkeys(hwnd).map_err(|error| {
        // A shortcut that cannot be registered is the one startup failure the
        // user must see: silently running with no way to show the overlay is
        // exactly the "I pressed the keys and nothing happened" symptom. The
        // attempt itself is logged in `register_hotkeys`, where the shortcut
        // that failed is still known.
        notify_user(&format!(
            "aim-anywhere 无法启动：无法注册全局快捷键。\n\n{error}\n\n\
             这通常意味着另一个程序已经占用了该组合键。"
        ));
        error
    })?;

    log_event(if tray::install() {
        "tray_installed"
    } else {
        "tray_failed stage=icon"
    });
    watch_foreground();

    run_message_loop()?;

    finalize();
    Ok(())
}

fn load_settings(log: &mut EventLog) -> settings::Settings {
    let Some(path) = paths::config_path() else {
        log.event("settings_unavailable reason=no_data_dir");
        return settings::Settings::default();
    };
    let loaded = settings::load(&path);
    if let Some(problem) = &loaded.problem {
        log.event(problem);
    }
    log.event(&format!(
        "settings blur={} path={}",
        loaded.settings.overlay.blur as u8,
        path.display()
    ));
    loaded.settings
}

fn open_store(log: &mut EventLog) -> Option<Store> {
    let Some(path) = paths::database_path() else {
        log.event("storage_unavailable reason=no_data_dir");
        return None;
    };
    match Store::open(&path) {
        Ok(store) => {
            log.event(&format!("store_opened path={}", path.display()));
            Some(store)
        }
        Err(error) => {
            // Training continues; only persistence is lost.
            log.event(&error);
            None
        }
    }
}

fn seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos() as u64)
        .unwrap_or(0x5eed)
}

fn create_font(height: i32) -> AnyResult<HFONT> {
    let font = unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            FW_BOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_TT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            (DEFAULT_PITCH.0 as u32) | (FF_DONTCARE.0 as u32),
            w!("Segoe UI"),
        )
    };
    if font.is_invalid() {
        return Err("CreateFontW failed".into());
    }
    Ok(font)
}

/// Log a fatal error outside the normal event log (best effort).
pub fn report_fatal(error: &dyn std::error::Error) {
    let message = format!("fatal error: {error}");
    eprintln!("{message}");
    if let Ok(mut log) = EventLog::open_append(EventLog::default_path()) {
        log.event(&message);
    }
}

fn install_panic_hook(log_path: PathBuf) {
    std::panic::set_hook(Box::new(move |info| {
        // `catch_unwind` only hands back the payload, so the location has to be
        // remembered here for the containment report to name it.
        crate::resilience::note_panic_location(info.location());
        let message = format!("panic: {info}");
        eprintln!("{message}");
        if let Ok(mut log) = EventLog::open_append(&log_path) {
            log.event(&message);
        }
    }));
}

/// The id of the panic test message, `0` when it was never registered.
fn panic_test_message() -> u32 {
    PANIC_TEST_MESSAGE.load(Ordering::Relaxed)
}

/// Register the private panic test message. Inert unless the environment
/// variable is set, so a normal run has no way to trigger it.
fn register_panic_test_message(log: &mut EventLog) {
    let id = unsafe { RegisterWindowMessageW(PANIC_TEST_MESSAGE_NAME) };
    PANIC_TEST_MESSAGE.store(id, Ordering::Relaxed);
    if crate::resilience::panic_test_enabled() {
        log.event(&format!("panic_test_hook enabled=1 message_id={id}"));
    }
}

/// Report a contained failure and repair what it may have left behind.
///
/// Runs after the unwind, so the state lock is free again (and poisoned, which
/// the resilience helpers recover). The session is ended and the overlay hidden:
/// a half-updated geometry must neither stay on screen nor be stored as if the
/// session had finished normally.
pub(crate) fn report_proc_panic(procedure: &str, info: &crate::resilience::PanicInfo) {
    log_event(&format!("{procedure}_panic {}", info.fields()));
    // This runs inside the window procedure that just proved it can panic, so a
    // second failure while repairing must not escape either.
    let repaired = std::panic::catch_unwind(std::panic::AssertUnwindSafe(repair_after_panic));
    if repaired.is_err() {
        log_event(&format!("{procedure}_panic_repair_failed"));
    }
}

fn repair_after_panic() {
    let Some(app) = APP.get() else { return };
    crate::resilience::with_lock(app, |app| {
        let now = app.now_ms();
        app.end_session(now, "panic")
    });
    // Always repaint: even a session that had already ended may be showing the
    // frame from before the failure, and a stale capturing frame would lie
    // about what the overlay is doing.
    sync_window();
}

/// `None` when another instance already owns the name. The handle is kept open
/// for the life of the process: closing it would release the name.
fn claim_single_instance() -> AnyResult<Option<HANDLE>> {
    let handle = unsafe { CreateMutexW(None, false, INSTANCE_MUTEX)? };
    // `CreateMutexW` succeeds and reports the existing object through the last
    // error, so this is the documented way to detect the second instance.
    let already_running = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if already_running {
        return Ok(None);
    }
    Ok(Some(handle))
}

/// Append a line to the event log from outside the state lock.
pub fn log_event(message: &str) {
    let Some(app) = APP.get() else { return };
    crate::resilience::with_lock(app, |app| app.log.event(message));
}

/// Snapshot the state the tray menu shows, so the menu never holds the lock.
pub fn menu_state() -> Option<MenuState> {
    let app = APP.get()?;
    let app = crate::resilience::lock_recovering_poison(app);
    Some(MenuState {
        visible: app.visible(),
        paused: app.paused(),
        blur: app.blur_enabled,
    })
}

/// Show a message box, unless the caller is a headless run (the probe).
fn headless() -> bool {
    std::env::var_os("AIM_ANYWHERE_HEADLESS").is_some_and(|value| value == "1")
}

fn notify_user(message: &str) {
    let headless = headless();
    if headless {
        eprintln!("{message}");
        return;
    }
    tray::notify(message);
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

/// Pick the monitor the overlay should occupy and record the choice.
///
/// The rule itself lives in `display::choose` so it can be tested without a
/// monitor attached; this only supplies the two hints and writes the line.
fn select_monitor(monitors: &[Monitor], log: &mut EventLog) -> AnyResult<Monitor> {
    let chosen = display::choose(
        monitors,
        sys::monitor_of_foreground(),
        sys::monitor_of_cursor(),
    );
    let monitor = chosen
        .and_then(|index| monitors.iter().find(|monitor| monitor.index == index))
        .or_else(|| monitors.first())
        .cloned()
        .ok_or("no monitor to place the overlay on")?;
    log.event(&format!(
        "monitor_chosen index={} device={} dpi={} primary={} work={},{},{},{}",
        monitor.index,
        monitor.device,
        monitor.dpi,
        monitor.primary as u8,
        monitor.work_area.left,
        monitor.work_area.top,
        monitor.work_area.right,
        monitor.work_area.bottom
    ));
    Ok(monitor)
}

fn create_overlay_window(instance: HINSTANCE, monitor: &Monitor) -> AnyResult<HWND> {
    let work_area = monitor.work_area;
    let ex_style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            WINDOW_CLASS,
            w!("aim-anywhere overlay"),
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
    let modifiers = hotkey_modifiers();
    unsafe {
        if let Err(error) = RegisterHotKey(Some(hwnd), HOTKEY_SHOW_HIDE, modifiers, SHOW_HIDE_VK) {
            log_event(&format!(
                "startup_failed reason=hotkey shortcut=\"{SHOW_HIDE_DESCRIPTION}\" error={error}"
            ));
            return Err(format!(
                "{SHOW_HIDE_DESCRIPTION} (show/hide) could not be registered: {error}"
            )
            .into());
        }
        if let Err(error) = RegisterHotKey(Some(hwnd), HOTKEY_PAUSE, modifiers, PAUSE_VK) {
            let _ = UnregisterHotKey(Some(hwnd), HOTKEY_SHOW_HIDE);
            log_event(&format!(
                "startup_failed reason=hotkey shortcut=\"{PAUSE_DESCRIPTION}\" error={error}"
            ));
            return Err(
                format!("{PAUSE_DESCRIPTION} (pause) could not be registered: {error}").into(),
            );
        }
    }
    if let Some(app) = APP.get() {
        crate::resilience::with_lock(app, |app| {
            app.log.event(&format!(
                "hotkeys_registered show_hide={SHOW_HIDE_DESCRIPTION} pause={PAUSE_DESCRIPTION}"
            ));
        });
    }
    Ok(())
}

/// Pause a running session as soon as another application takes the
/// foreground, so an Alt-Tab never leaves the overlay eating clicks.
///
/// Losing this watch silently would be the worst outcome: the overlay keeps
/// eating clicks with nothing telling the user that the protection is gone. So
/// a failure is both logged and said out loud, and the rest of the application
/// keeps working — the shortcuts and the tray still stop the trainer.
fn watch_foreground() {
    let hook = unsafe {
        SetWinEventHook(
            EVENT_MIN_FOREGROUND,
            EVENT_MIN_FOREGROUND,
            None,
            Some(foreground_changed),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    };
    let installed = !hook.is_invalid();
    if installed {
        FOREGROUND_HOOK.store(hook.0 as isize, Ordering::SeqCst);
    }
    if let Some(app) = APP.get() {
        crate::resilience::with_lock(app, |app| {
            app.log.event(if installed {
                "foreground_watch_installed"
            } else {
                "foreground_watch_failed"
            });
        });
    }
    if !installed {
        notify_user(&crate::resilience::foreground_watch_notice(
            SHOW_HIDE_DESCRIPTION,
            PAUSE_DESCRIPTION,
        ));
    }
}

/// Release the foreground watch. Returns whether there was one to release, so
/// the caller can log the fact once rather than on every exit path.
fn release_foreground_watch() -> bool {
    let raw = FOREGROUND_HOOK.swap(0, Ordering::SeqCst);
    if raw == 0 {
        return false;
    }
    unsafe {
        let _ = UnhookWinEvent(HWINEVENTHOOK(raw as *mut c_void));
    }
    true
}

/// The foreground window as a raw handle value, which is all this module needs.
fn foreground_window_raw() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

/// A window's class name, for the log: it says *what* took the foreground, which
/// is the difference between "the user switched to their editor" and "a
/// notification window appeared".
unsafe fn window_class(hwnd: HWND) -> String {
    let mut buffer = [0u16; 128];
    let length = GetClassNameW(hwnd, &mut buffer).max(0) as usize;
    String::from_utf16_lossy(&buffer[..length])
}

unsafe extern "system" fn foreground_changed(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _window: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    let Some(app) = APP.get() else { return };
    // Outside the window procedure: the hook is delivered through this thread's
    // message queue, so no lock is held when it runs.
    let mut app = crate::resilience::lock_recovering_poison(app);
    if !app.capturing() {
        return;
    }
    let window = unsafe { GetForegroundWindow() };
    let raw = window.0 as isize;
    if raw == app.hwnd.0 as isize || raw == app.last_foreground {
        // Our own overlay, or the same window asserting itself again: neither is
        // the user moving to another application.
        return;
    }
    app.last_foreground = raw;
    let now = app.now_ms();
    app.session.pause(now);
    app.log.event(&format!(
        "pause reason=foreground window={raw} class={}",
        unsafe { window_class(window) }
    ));
    app.log_state();
    drop(app);
    sync_window();
}

/// Re-read the monitor list and move the overlay to the monitor the user is
/// working on, if that changed.
///
/// Called in the unlocked section of the window procedure, because it rebuilds
/// surfaces and moves the window.
fn handle_display_change(reason: &str) {
    let Some(app) = APP.get() else { return };
    let mut app = crate::resilience::lock_recovering_poison(app);
    // Logged before anything can fail: this is the only proof the message
    // reached us at all, which matters when nothing needed to change.
    let current = app.monitor.device.clone();
    app.log.event(&format!(
        "display_change_seen reason={reason} current={current}"
    ));
    let monitors = match sys::monitors() {
        Ok(monitors) => monitors,
        Err(error) => {
            // Keeping the geometry we have beats dropping the overlay: it may
            // still be the right one, and the next change will re-read it.
            app.log.event(&format!(
                "display_change_failed reason={reason} error={error}"
            ));
            return;
        }
    };
    let chosen = display::choose(
        &monitors,
        sys::monitor_of_foreground(),
        sys::monitor_of_cursor(),
    );
    // Staying on the current device beats jumping to a monitor the selection
    // rule picked from a stale foreground window; only a monitor that is gone
    // forces a move.
    let target = monitors
        .iter()
        .find(|monitor| monitor.device == app.monitor.device)
        .or_else(|| chosen.and_then(|index| monitors.iter().find(|monitor| monitor.index == index)))
        .or_else(|| monitors.first())
        .cloned();
    let Some(target) = target else {
        app.log.event(&format!(
            "display_change_failed reason={reason} error=no monitor"
        ));
        return;
    };
    if let Err(error) = app.retarget(target, reason) {
        app.log.event(&format!(
            "display_change_failed reason={reason} error={error}"
        ));
    }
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
    // Harmless when `WM_DESTROY` already released the watch: the slot is empty
    // and nothing is logged twice.
    release_foreground_watch();
    if let Some(app) = APP.get() {
        {
            let mut app = crate::resilience::lock_recovering_poison(app);
            let now = app.now_ms();
            let ended = app.end_session(now, "exit");
            let visible = app.visible() as u8;
            let paused = app.paused() as u8;
            let (hits, misses) = (app.session.hits(), app.session.misses());
            app.log.event(&format!(
                "process_exit visible={visible} paused={paused} hits={hits} misses={misses} session_ended={ended}"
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
    // A panic that unwinds out of an `extern "system"` function aborts the
    // process, so the whole body runs behind the containment guard. The guard
    // covers the unlocked preamble too, which is exactly where a re-entrant
    // window operation can fail.
    crate::resilience::guarded(
        |info| report_proc_panic("wnd_proc", info),
        || unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
        || unsafe { handle_message(hwnd, message, wparam, lparam) },
    )
}

/// The message handling itself, kept apart so the guard above wraps every path.
unsafe fn handle_message(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let fallback = || unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };

    if message != 0 && message == panic_test_message() && crate::resilience::panic_test_enabled() {
        // Only reachable with `AIM_ANYWHERE_ALLOW_PANIC_TEST=1`: this is how the
        // probe proves that a failure inside the window procedure is contained
        // instead of aborting the process. The state lock is taken first, so the
        // test also covers the aftermath of a panic that poisons it.
        let _guard = APP.get().map(crate::resilience::lock_recovering_poison);
        panic!("panic test requested by AIM_ANYWHERE_ALLOW_PANIC_TEST");
    }

    if message == WM_CLOSE {
        // Teardown must not need the state lock: `DestroyWindow` sends
        // `WM_DESTROY` back into this procedure before it returns, so every
        // state change happens first and the lock is released.
        let reason = if EXIT_FROM_TRAY.swap(false, Ordering::SeqCst) {
            "tray"
        } else {
            "close"
        };
        finish_training(reason);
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
        let removed = tray::remove();
        let unwatched = release_foreground_watch();
        if let Some(app) = APP.get() {
            crate::resilience::with_lock(app, |app| {
                app.log.event(&format!(
                    "hotkeys_unregistered tray_removed={} foreground_watch_removed={}",
                    removed as u8, unwatched as u8
                ));
                if unwatched {
                    app.log.event("foreground_watch_removed");
                }
            });
        }
        unsafe { PostQuitMessage(0) };
        return LRESULT(0);
    }

    if message == WM_DISPLAYCHANGE || message == WM_DPICHANGED {
        // Same reason as `WM_HOTKEY`: retargeting rebuilds the window and the
        // surfaces, and both send messages back into this procedure.
        let reason = if message == WM_DPICHANGED {
            "dpichanged"
        } else {
            "displaychange"
        };
        handle_display_change(reason);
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
            // While capturing the overlay owns every click in the work area,
            // which is what makes a miss observable at all. Paused and hidden
            // states release the mouse to the application below.
            if app.capturing() {
                LRESULT(HIT_CLIENT)
            } else {
                LRESULT(HIT_TRANSPARENT)
            }
        }
        WM_LBUTTONDOWN => {
            let (client_x, client_y) = client_point_from_lparam(lparam);
            let screen_x = client_x + app.work_area().left;
            let screen_y = client_y + app.work_area().top;
            let now = app.now_ms();
            let attempt = app.session.click(now, screen_x, screen_y);
            let (hits, misses) = (app.session.hits(), app.session.misses());
            match attempt {
                Attempt::Hit => {
                    app.log.event(&format!(
                        "hit x={screen_x} y={screen_y} hits={hits} misses={misses}"
                    ));
                    app.log_target();
                }
                Attempt::Miss => {
                    app.log.event(&format!(
                        "miss x={screen_x} y={screen_y} hits={hits} misses={misses}"
                    ));
                }
                Attempt::Unaccounted => {
                    app.log.event(&format!(
                        "click_ignored x={screen_x} y={screen_y} reason=not_capturing"
                    ));
                }
            }
            drop(app);
            sync_window();
            LRESULT(0)
        }
        _ => fallback(),
    }
}

/// End any running session and record where the exit came from. Runs before the
/// window is destroyed so the order is always session, then resources.
fn finish_training(reason: &str) {
    let Some(app) = APP.get() else { return };
    let mut app = crate::resilience::lock_recovering_poison(app);
    let now = app.now_ms();
    let ended = app.end_session(now, reason);
    app.log
        .event(&format!("exit reason={reason} session_ended={ended}"));
}

/// Apply a global shortcut. Runs outside the window-procedure lock.
fn handle_hotkey(hotkey: i32) {
    log_event(&format!("hotkey_received id={hotkey}"));
    let command = match hotkey {
        HOTKEY_SHOW_HIDE => Command::ToggleShow,
        HOTKEY_PAUSE => Command::TogglePause,
        other => {
            log_event(&format!("hotkey_unknown id={other}"));
            return;
        }
    };
    handle_command("hotkey", command);
}

/// Run one command and bring the surface up to date. Every entry point lands
/// here, so a shortcut and a menu click cannot behave differently.
pub fn handle_command(source: &str, command: Command) {
    log_event(&format!("command source={source} name={}", command.name()));
    match command {
        // These touch the shell, the window manager, or a read-only view of the
        // store rather than the training state, so they never hold its lock.
        Command::OpenHistory => {
            open_history();
            return;
        }
        Command::ExportHistory => {
            export_history();
            return;
        }
        Command::OpenDataFolder => {
            open_data_folder();
            return;
        }
        Command::Exit => {
            request_exit();
            return;
        }
        Command::ToggleShow | Command::TogglePause | Command::ToggleBlur => {}
    }
    let Some(app) = APP.get() else { return };
    crate::resilience::with_lock(app, |app| apply(app, command));
    sync_window();
}

fn apply(app: &mut App, command: Command) {
    let now = app.now_ms();
    match command {
        Command::ToggleShow => {
            if app.visible() {
                app.end_session(now, "hide");
            } else {
                // Which monitor to occupy is decided while showing, because
                // that is when the user's foreground window matters. A failure
                // to re-read the list leaves the geometry we already have.
                app.refresh_monitor("show");
                app.start_session(now);
                app.paint_then_capture_backdrop();
            }
            app.log_state();
        }
        Command::TogglePause => {
            if !app.visible() {
                // Pausing while hidden is meaningless; record it so a probe or a
                // reader of the log can tell the key was pressed.
                app.log.event("pause_ignored reason=hidden");
            } else if app.paused() {
                app.session.resume(now);
                app.log.event("resume");
                app.log_target();
                app.log_state();
                app.paint_then_capture_backdrop();
            } else {
                app.session.pause(now);
                app.log.event("pause reason=shortcut");
                app.log_state();
            }
        }
        Command::ToggleBlur => {
            app.blur_enabled = !app.blur_enabled;
            app.log
                .event(&format!("settings blur={}", app.blur_enabled as u8));
            match paths::config_path() {
                None => app.log.event("settings_write_skipped reason=no_data_dir"),
                Some(path) => {
                    let settings = settings::Settings {
                        overlay: settings::OverlaySettings {
                            blur: app.blur_enabled,
                        },
                        ..settings::Settings::default()
                    };
                    match settings::save(&path, &settings) {
                        Ok(()) => app.log.event(&format!(
                            "settings_written blur={} path={}",
                            app.blur_enabled as u8,
                            path.display()
                        )),
                        // The new value still applies for this run; only the
                        // next start falls back to the previous file.
                        Err(error) => app.log.event(&format!(
                            "settings_write_failed path={} error={error}",
                            path.display()
                        )),
                    }
                }
            }
            if app.capturing() {
                app.backdrop = None;
                if app.blur_enabled {
                    app.paint_then_capture_backdrop();
                }
            }
        }
        Command::OpenHistory | Command::ExportHistory | Command::OpenDataFolder | Command::Exit => {
        }
    }
}

/// Ask the window to close, which is the single exit path.
fn request_exit() {
    EXIT_FROM_TRAY.store(true, Ordering::SeqCst);
    let Some(app) = APP.get() else { return };
    let hwnd = crate::resilience::with_lock(app, |app| app.hwnd);
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

/// Open the history window over the stored sessions.
///
/// The rows are read first, so the window can report "nothing stored" and
/// "cannot read" differently, and the lock is released before the window is
/// created: drawing must never wait on a session.
fn open_history() {
    let offset = sys::local_offset_minutes();
    let rows = stored_rows();
    crate::win::history::show(rows, offset);
}

/// The stored sessions, as the overlay's own connection sees them.
fn stored_rows() -> crate::history::StoredRows {
    let Some(app) = APP.get() else {
        return crate::history::StoredRows::Unavailable("no overlay state".to_string());
    };
    crate::resilience::with_lock(app, |app| crate::history::rows(app.store.as_ref()))
}

/// Write every stored session to `sessions.csv` and reveal the file.
///
/// The file is written and renamed before anything is opened, so a machine with
/// no `.csv` handler still ends up with the export. The reveal runs after the
/// lock is released, so a slow shell cannot hold up a shortcut.
fn export_history() {
    let offset = sys::local_offset_minutes();
    let rows = stored_rows();
    let Some(dir) = paths::data_dir() else {
        let error = "no profile directory on this machine";
        log_event(&format!("history_export_failed stage=read error={error}"));
        notify_user("导出失败：这台机器上没有可用的数据目录。");
        return;
    };
    let path = dir.join("sessions.csv");
    let written: Result<(), (String, String)> = match &rows {
        crate::history::StoredRows::Unavailable(reason) => {
            Err(("read".to_string(), reason.clone()))
        }
        stored => {
            let text = crate::history::csv(stored.rows(), offset);
            let temporary = dir.join("sessions.csv.tmp");
            std::fs::create_dir_all(&dir)
                .and_then(|()| std::fs::write(&temporary, text))
                .and_then(|()| std::fs::rename(&temporary, &path))
                .map_err(|error| ("write".to_string(), error.to_string()))
        }
    };
    if let Err((stage, error)) = written {
        log_event(&format!(
            "history_export_failed stage={stage} error={error}"
        ));
        notify_user("导出训练记录失败，原因见日志。");
        return;
    }
    log_event(&format!(
        "history_exported rows={} path={}",
        rows.len(),
        path.display()
    ));
    // The probe runs headless: revealing the file would open a spreadsheet and
    // steal the foreground the probe is using, so the same switch that silences
    // message boxes also skips the reveal.
    if headless() {
        log_event("history_export_reveal_skipped reason=headless");
        return;
    }
    if let Err(error) = reveal(&path) {
        log_event(&format!("history_export_failed stage=reveal error={error}"));
        notify_user("训练记录已导出，但无法用默认程序打开。");
    }
}

/// Ask the shell to open a file with whatever handles its type.
fn reveal(path: &std::path::Path) -> AnyResult<()> {
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &windows::core::HSTRING::from(path.to_string_lossy().as_ref()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        return Err(format!("ShellExecuteW failed with {}", result.0 as isize).into());
    }
    Ok(())
}

/// Show a message to the user, honouring headless mode. Shared with the history
/// window, which reports its own failures.
pub(crate) fn notify(message: &str) {
    notify_user(message);
}

fn open_data_folder() {
    let opened = (|| -> AnyResult<()> {
        let dir = paths::data_dir().ok_or("no profile directory on this machine")?;
        std::fs::create_dir_all(&dir)?;
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &windows::core::HSTRING::from(dir.to_string_lossy().as_ref()),
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
        // `ShellExecuteW` reports values above 32 on success.
        if result.0 as isize <= 32 {
            return Err(format!("ShellExecuteW failed with {}", result.0 as isize).into());
        }
        Ok(())
    })();
    match opened {
        Ok(()) => log_event("data_folder_opened"),
        Err(error) => log_event(&format!("data_folder_open_failed error={error}")),
    }
}
impl App {
    /// Re-run the monitor selection rule and retarget if it moved.
    ///
    /// Called while the overlay is hidden, so the retarget itself has nothing
    /// to repaint; `start_session` paints the frame that follows.
    fn refresh_monitor(&mut self, reason: &str) {
        let monitors = match sys::monitors() {
            Ok(monitors) => monitors,
            Err(error) => {
                self.log.event(&format!(
                    "display_change_failed reason={reason} error={error}"
                ));
                return;
            }
        };
        let chosen = display::choose(
            &monitors,
            sys::monitor_of_foreground(),
            sys::monitor_of_cursor(),
        );
        let Some(monitor) = chosen
            .and_then(|index| monitors.iter().find(|monitor| monitor.index == index))
            .cloned()
        else {
            return;
        };
        if let Err(error) = self.retarget(monitor, reason) {
            self.log.event(&format!(
                "display_change_failed reason={reason} error={error}"
            ));
        }
    }

    /// Move the overlay to `monitor` and absorb the change.
    ///
    /// The session survives when the effective scale is unchanged: the counters,
    /// the clock and the pause state carry over and the next target is
    /// presented inside the new work area. A different effective scale ends the
    /// session and stores it, because one row must not mix two geometries.
    fn retarget(&mut self, monitor: Monitor, reason: &str) -> AnyResult<()> {
        let now_ms = self.now_ms();
        let previous = self.monitor.clone();
        let old_effective = self.effective_scale();
        let new_effective = self.scale.at_dpi(monitor.dpi);
        let scale_changed =
            (old_effective.pixels_per_degree - new_effective.pixels_per_degree).abs() > 1e-9;
        let unchanged = display::same_monitor(&previous, &monitor)
            && previous.work_area == monitor.work_area
            && !scale_changed;
        if unchanged {
            return Ok(());
        }

        let was_visible = self.visible();
        let was_paused = self.paused();
        self.monitor = monitor.clone();

        // Rebuild rather than resize: a reused surface would give the overlay a
        // second painting path, and every piece of evidence we have was taken on
        // the freshly created one.
        let width = monitor.work_area.width();
        let height = monitor.work_area.height();
        if width != self.surface.width || height != self.surface.height {
            self.surface = Surface::new(width, height)?;
            self.text_surface = Surface::new(width, height)?;
        }

        let outcome = if scale_changed {
            if let Some(result) = self.session.hide(now_ms) {
                self.record(&result, "retarget");
            }
            self.session = Session::new(Mode::classic(), new_effective, monitor.work_area, seed());
            if was_visible {
                self.started_at_ms = unix_ms();
                let ended = self.session.show(now_ms);
                debug_assert!(ended.is_none());
                if was_paused {
                    self.session.pause(now_ms);
                }
                self.log.event(&format!(
                    "session_start started_at_ms={} blur={} profile={} cm_per_360=none dpi={} pixels_per_degree={:.2} effective_pixels_per_degree={:.2} target_degrees={}",
                    self.started_at_ms,
                    self.blur_enabled as u8,
                    self.profile_name,
                    monitor.dpi,
                    self.scale.pixels_per_degree,
                    new_effective.pixels_per_degree,
                    self.session.mode().target_degrees
                ));
                self.log_target();
            }
            if was_visible {
                "restarted"
            } else {
                "ended"
            }
        } else {
            self.session.retarget(now_ms, monitor.work_area);
            if was_visible {
                self.log_target();
                "kept"
            } else {
                "idle"
            }
        };

        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                monitor.work_area.left,
                monitor.work_area.top,
                width,
                height,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
        self.log.event(&format!(
            "display_changed reason={reason} from={}/{} to={}/{} work={},{},{},{} dpi={} effective_pixels_per_degree={:.2} session={outcome}",
            previous.device,
            previous.dpi,
            monitor.device,
            monitor.dpi,
            monitor.work_area.left,
            monitor.work_area.top,
            monitor.work_area.right,
            monitor.work_area.bottom,
            monitor.dpi,
            new_effective.pixels_per_degree
        ));

        // The snapshot belongs to the screen it was taken from, so it is dropped
        // and, while capturing, retaken from the monitor we just moved to.
        self.backdrop = None;
        if self.capturing() {
            self.paint_then_capture_backdrop();
        } else {
            if let Err(error) = self.render() {
                self.log.event(&format!("render_error {error}"));
            }
            if let Err(error) = self.apply_visibility(was_visible) {
                self.log.event(&format!("visibility_error {error}"));
            }
            self.log_paint_evidence();
        }
        Ok(())
    }

    fn start_session(&mut self, now_ms: u64) {
        let ended = self.session.show(now_ms);
        if let Some(result) = ended {
            self.record(&result, "hide");
        }
        self.started_at_ms = unix_ms();
        self.backdrop = None;
        // Recorded here so a repeat assertion for this same window is not
        // mistaken for the user moving to another application.
        self.last_foreground = foreground_window_raw();
        let cm_per_360 = self
            .scale
            .cm_per_360
            .map(|value| format!("{value:.1}"))
            .unwrap_or_else(|| "none".to_string());
        // Both scales are printed: the profile-level one is what the user's
        // settings describe, the effective one is what the geometry uses. A
        // disagreement between them and a physical measurement is then one log
        // line apart rather than a guess.
        self.log.event(&format!(
            "session_start started_at_ms={} blur={} profile={} cm_per_360={cm_per_360} dpi={} pixels_per_degree={:.2} effective_pixels_per_degree={:.2} target_degrees={}",
            self.started_at_ms,
            self.blur_enabled as u8,
            self.profile_name,
            self.dpi(),
            self.scale.pixels_per_degree,
            self.effective_scale().pixels_per_degree,
            self.session.mode().target_degrees
        ));
        self.log_target();
    }

    fn end_session(&mut self, now_ms: u64, reason: &str) -> bool {
        let Some(result) = self.session.hide(now_ms) else {
            return false;
        };
        self.record(&result, reason);
        self.backdrop = None;
        true
    }

    fn record(&mut self, result: &crate::session::SessionResult, reason: &str) {
        let record = SessionRecord {
            result: *result,
            started_at_ms: self.started_at_ms,
            monitor_dpi: Some(self.dpi()),
        };
        let accuracy = result
            .accuracy
            .map(|value| format!("{:.3}", value))
            .unwrap_or_else(|| "none".to_string());
        let stored = match self.store.as_ref() {
            None => "unavailable".to_string(),
            Some(store) => match store.record(&record) {
                Ok(Stored::Inserted(id)) => format!("inserted row={id}"),
                Ok(Stored::Skipped) => "skipped".to_string(),
                Err(error) => {
                    self.log.event(&error);
                    "failed".to_string()
                }
            },
        };
        self.log.event(&format!(
            "session_end mode={} hits={} misses={} accuracy={accuracy} duration_ms={} dpi={} reason={reason} stored={stored}",
            result.mode,
            result.hits,
            result.misses,
            result.duration_ms,
            self.dpi()
        ));
    }

    fn log_target(&mut self) {
        if let Some(target) = self.session.target() {
            self.log.event(&format!(
                "target x={} y={} r={}",
                target.x, target.y, target.radius
            ));
        }
    }

    fn log_state(&mut self) {
        self.log.event(&format!(
            "state visible={} paused={} hits={} misses={}",
            self.visible() as u8,
            self.paused() as u8,
            self.session.hits(),
            self.session.misses()
        ));
    }

    /// Paint the first capturing frame, then take the backdrop snapshot. The
    /// snapshot blocks this thread for around 0.1 s, so the target and the HUD
    /// are presented first and the blur arrives in the following frame.
    fn paint_then_capture_backdrop(&mut self) {
        // Present the first frame without a backdrop: it must be on screen
        // before the snapshot blocks this thread.
        if let Err(error) = self.render() {
            self.log.event(&format!("render_error {error}"));
            return;
        }
        if let Err(error) = self.apply_visibility(true) {
            self.log.event(&format!("visibility_error {error}"));
            return;
        }
        self.log_paint_evidence();
        self.backdrop = self.capture_backdrop();
    }

    /// Capture the desktop behind the overlay and blur it, once per capturing
    /// entry. Paused and hidden frames copy nothing.
    fn capture_backdrop(&mut self) -> Option<Vec<u32>> {
        if !self.blur_enabled {
            return None;
        }
        let started = Instant::now();
        let width = self.surface.width;
        let height = self.surface.height;
        let small_width = (width / BACKDROP_SCALE).max(1);
        let small_height = (height / BACKDROP_SCALE).max(1);
        let mut small = match Surface::new(small_width, small_height) {
            Ok(surface) => surface,
            Err(error) => {
                self.log
                    .event(&format!("backdrop_failed stage=surface error={error}"));
                return None;
            }
        };
        match small.grab_screen(self.work_area(), width, height) {
            Ok(()) => {}
            Err(error) => {
                self.log
                    .event(&format!("backdrop_failed stage=grab error={error}"));
                return None;
            }
        }
        let grabbed = started.elapsed();
        blur(&mut small, BACKDROP_BLUR_RADIUS, BACKDROP_BLUR_PASSES);
        let blurred = started.elapsed();
        let canvas = match compose_backdrop(&mut small, width, height, BACKDROP_ALPHA, BACKDROP_DIM)
        {
            Some(canvas) => canvas,
            None => {
                self.log
                    .event("backdrop_failed stage=compose error=could not scale the snapshot");
                return None;
            }
        };
        let composed = started.elapsed();
        self.log.event(&format!(
            "backdrop_captured scale={BACKDROP_SCALE} radius={BACKDROP_BLUR_RADIUS} passes={BACKDROP_BLUR_PASSES} grab_ms={} blur_ms={} compose_ms={} elapsed_ms={}",
            grabbed.as_millis(),
            (blurred - grabbed).as_millis(),
            (composed - blurred).as_millis(),
            composed.as_millis()
        ));
        Some(canvas)
    }

    fn render(&mut self) -> windows::core::Result<()> {
        let canvas = self.surface.canvas();
        for pixel in canvas.iter_mut() {
            *pixel = 0;
        }
        if self.visible() {
            if self.capturing() {
                if let Some(backdrop) = &self.backdrop {
                    self.surface.canvas().copy_from_slice(backdrop);
                }
            }
            // Paused keeps the targets on screen but dims them, so the user
            // still sees where they were while input is released.
            let dim = if self.paused() { 0.35 } else { 1.0 };
            let work_area = self.work_area();
            if let Some(target) = self.session.target() {
                draw_target(&mut self.surface, &target, work_area, dim);
            }
            self.paint_hud();
        }
        let work_area = self.work_area();
        self.surface.present(self.hwnd, work_area)
    }

    fn paint_hud(&mut self) {
        let values = self.session.hud(self.now_ms());
        let (hits, accuracy, elapsed, cm_per_360, paused) = (
            values.hits,
            values.accuracy,
            values.elapsed_ms,
            values.cm_per_360,
            values.paused,
        );
        // A dark panel keeps the readout legible over any backdrop.
        for y in hud::HUD_Y..(hud::HUD_Y + hud::HUD_HEIGHT) {
            for x in hud::HUD_X..(hud::HUD_X + hud::HUD_WIDTH) {
                let index = (y as usize) * (self.surface.width as usize) + (x as usize);
                if index < self.surface.canvas_len() {
                    blend_over(&mut self.surface.canvas()[index], 0.45, 12, 14, 18);
                }
            }
        }
        let accuracy = match accuracy {
            Some(value) => format!("{:.0}%", value * 100.0),
            None => "-".to_string(),
        };
        let elapsed = format!("{}:{:02}", elapsed / 60_000, (elapsed / 1_000) % 60);
        let mut lines = vec![
            format!("HITS {hits}"),
            format!("ACC {accuracy}"),
            format!("TIME {elapsed}"),
        ];
        // Only a profile knows the physical distance, so the line exists only
        // when one is active rather than showing a made-up figure.
        if let Some(cm_per_360) = cm_per_360 {
            lines.push(format!("{cm_per_360:.1} cm/360"));
        }
        for (line, text) in lines.iter().enumerate() {
            let offset = hud::HUD_X + 14;
            let y = hud::line_top(line as i32);
            self.draw_text(text, offset, y, COLOR_HUD, 1.0);
        }
        if paused {
            self.draw_text(
                "PAUSED",
                hud::HUD_X + 14,
                hud::line_top(hud::LINE_PAUSED),
                COLOR_HUD_PAUSED,
                1.0,
            );
        }
    }

    /// Draw one line of text by rendering it white-on-black into the scratch
    /// surface and using its luminance as per-pixel alpha. GDI writes no alpha
    /// into a DIB, so the readout would be invisible in a layered window
    /// without this step.
    fn draw_text(&mut self, text: &str, x: i32, y: i32, color: (u8, u8, u8), alpha: f32) {
        let width = 220;
        let height = hud::HUD_FONT_HEIGHT + 8;
        if x < 0
            || y < 0
            || x + width > self.text_surface.width
            || y + height > self.text_surface.height
        {
            return;
        }
        {
            let stride = self.text_surface.width as usize;
            let canvas = self.text_surface.canvas();
            for row in y..(y + height) {
                let start = (row as usize) * stride + x as usize;
                for pixel in &mut canvas[start..start + width as usize] {
                    *pixel = 0;
                }
            }
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut wide = wide;
        let mut rect = RECT {
            left: x,
            top: y,
            right: x + width,
            bottom: y + height,
        };
        unsafe {
            let previous = SelectObject(self.text_surface.dc, self.hud_font.into());
            SetBkMode(self.text_surface.dc, TRANSPARENT);
            SetTextColor(self.text_surface.dc, COLORREF(0x00ff_ffff));
            DrawTextW(
                self.text_surface.dc,
                &mut wide,
                &mut rect,
                DT_LEFT | DT_TOP | DT_SINGLELINE,
            );
            SelectObject(self.text_surface.dc, previous);
        }
        let width_px = self.text_surface.width as usize;
        let surface_stride = self.surface.width as usize;
        let scratch = self.text_surface.canvas();
        let canvas = self.surface.canvas();
        for row in y..(y + height) {
            for column in x..(x + width) {
                let index = (row as usize) * width_px + column as usize;
                let pixel = scratch[index];
                let red = ((pixel >> 16) & 0xff) as f32;
                let green = ((pixel >> 8) & 0xff) as f32;
                let blue = (pixel & 0xff) as f32;
                let coverage = (red.max(green).max(blue) / 255.0) * alpha;
                if coverage > 0.0 {
                    let target = (row as usize) * surface_stride + column as usize;
                    blend_over(&mut canvas[target], coverage, color.0, color.1, color.2);
                }
            }
        }
    }

    fn apply_visibility(&mut self, visible: bool) -> windows::core::Result<()> {
        unsafe {
            if visible {
                let was_visible = IsWindowVisible(self.hwnd).as_bool();
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                // Raised only when the window becomes visible: re-asserting the
                // topmost position on every repaint would lift the overlay above
                // the history window the user just opened.
                if !was_visible {
                    SetWindowPos(
                        self.hwnd,
                        Some(HWND_TOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    )?;
                }
            } else {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        Ok(())
    }
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

/// Bring the layered surface up to date with the overlay state, then show or
/// hide the window. The surface must be re-rendered on every state change:
/// a layered window only shows what was last passed to `UpdateLayeredWindow`.
fn sync_window() {
    let Some(app) = APP.get() else { return };
    let mut app = crate::resilience::lock_recovering_poison(app);
    let visible = app.visible();
    // Always re-render: a hidden frame must be cleared, otherwise the stale
    // picture reappears for one frame the next time the window is shown.
    if let Err(error) = app.render() {
        app.log.event(&format!("render_error {error}"));
    }
    if let Err(error) = app.apply_visibility(visible) {
        app.log.event(&format!("visibility_error {error}"));
    }
    app.log_paint_evidence();
}

impl App {
    /// Record what the surface actually holds. A layered window that was never
    /// given pixels stays invisible even when shown, so this is the only proof
    /// that a frame reached the screen.
    fn log_paint_evidence(&mut self) {
        let (target_pixels, backdrop_pixels, hud_pixels, nonzero) = self.pixel_census();
        // A hash of the counter lines lets the probe prove the readout changed,
        // which pixel counts alone cannot show.
        let hud_hash = self.hud_hash();
        let mut rect = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut rect);
        }
        let (surface_width, surface_height) = (self.surface.width, self.surface.height);
        let hud_sens_hash = self.sensitivity_hash();
        let (visible, capturing, paused) = (
            self.visible() as u8,
            self.capturing() as u8,
            self.paused() as u8,
        );
        self.log.event(&format!(
            "paint_state visible={visible} capturing={capturing} paused={paused} nonzero_pixels={nonzero} target_pixels={target_pixels} backdrop_pixels={backdrop_pixels} hud_pixels={hud_pixels} hud_hash={hud_hash:016x} hud_sens_hash={hud_sens_hash:016x} rect={},{},{},{} surface={surface_width}x{surface_height}",
            rect.left, rect.top, rect.right, rect.bottom
        ));
    }

    /// FNV-1a over the hit and accuracy lines of the HUD, used as paint
    /// evidence by the probe. `crate::hud::hashed_region` decides what counts:
    /// the elapsed-time line changes every frame and the sensitivity line can
    /// exist or not, so neither may feed an "unchanged" verdict.
    fn hud_hash(&mut self) -> u64 {
        let width = self.surface.width as usize;
        crate::hud::region_hash(self.surface.canvas(), width, crate::hud::hashed_region())
    }

    /// The pixels of the cm/360° line, hashed separately from the hit/accuracy
    /// evidence: that line exists only when a profile is active, so folding it
    /// into `hud_hash` would make two runs incomparable.
    fn sensitivity_hash(&mut self) -> u64 {
        let width = self.surface.width as usize;
        crate::hud::region_hash(
            self.surface.canvas(),
            width,
            crate::hud::line_region(crate::hud::LINE_SENSITIVITY),
        )
    }

    /// Count painted pixels by region so the probe can tell the target, the
    /// backdrop, and the HUD apart.
    fn pixel_census(&mut self) -> (usize, usize, usize, usize) {
        let width = self.surface.width as usize;
        let target = self.session.target();
        let work_area = self.work_area();
        let canvas = self.surface.canvas();
        let mut target_pixels = 0;
        let mut backdrop_pixels = 0;
        let mut hud_pixels = 0;
        let mut nonzero = 0;
        for (index, pixel) in canvas.iter().enumerate() {
            if *pixel == 0 {
                continue;
            }
            nonzero += 1;
            let x = (index % width) as i32;
            let y = (index / width) as i32;
            let in_hud = (hud::HUD_X..hud::HUD_X + hud::HUD_WIDTH).contains(&x)
                && (hud::HUD_Y..hud::HUD_Y + hud::HUD_HEIGHT).contains(&y);
            if in_hud {
                hud_pixels += 1;
            } else if let Some(target) = target {
                let dx = x - (target.x - work_area.left);
                let dy = y - (target.y - work_area.top);
                let radius = target.radius + 2;
                if dx * dx + dy * dy <= radius * radius {
                    target_pixels += 1;
                } else {
                    backdrop_pixels += 1;
                }
            } else {
                backdrop_pixels += 1;
            }
        }
        (target_pixels, backdrop_pixels, hud_pixels, nonzero)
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

    fn canvas_len(&self) -> usize {
        (self.width as usize) * (self.height as usize)
    }

    /// Copy the work area of the screen into this (smaller) surface.
    fn grab_screen(
        &mut self,
        work_area: Rect,
        source_width: i32,
        source_height: i32,
    ) -> AnyResult<()> {
        let screen = unsafe { GetDC(None) };
        if screen.is_invalid() {
            return Err("GetDC failed".into());
        }
        let ok = unsafe {
            let _ = SetStretchBltMode(self.dc, COLORONCOLOR);
            StretchBlt(
                self.dc,
                0,
                0,
                self.width,
                self.height,
                Some(screen),
                work_area.left,
                work_area.top,
                source_width,
                source_height,
                SRCCOPY,
            )
        };
        unsafe { ReleaseDC(None, screen) };
        if !ok.as_bool() {
            return Err("StretchBlt failed".into());
        }
        Ok(())
    }

    /// Scale this surface into `destination` with the GDI blitter.
    fn stretch_from(&mut self, source: &mut Surface) -> AnyResult<()> {
        let ok = unsafe {
            let _ = SetStretchBltMode(self.dc, HALFTONE);
            StretchBlt(
                self.dc,
                0,
                0,
                self.width,
                self.height,
                Some(source.dc),
                0,
                0,
                source.width,
                source.height,
                SRCCOPY,
            )
        };
        if !ok.as_bool() {
            return Err("StretchBlt scaling failed".into());
        }
        Ok(())
    }

    /// Free the GDI objects early, for a surface that is discarded before the
    /// end of the scope.
    fn release(&mut self) {
        unsafe {
            if !self.previous.is_invalid() {
                SelectObject(self.dc, self.previous);
                self.previous = HGDIOBJ::default();
            }
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(self.bitmap);
                self.bitmap = HGDIOBJ::default();
            }
            if !self.dc.is_invalid() {
                let _ = DeleteDC(self.dc);
                self.dc = HDC::default();
            }
        }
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
        self.release();
    }
}

/// Three-pass box blur of the snapshot surface, a cheap gaussian
/// approximation. The pixel loop itself lives in [`crate::blur`] so it can be
/// tested without a window; this is only the surface adapter.
fn blur(surface: &mut Surface, radius: i32, passes: usize) {
    let (width, height) = (surface.width as usize, surface.height as usize);
    crate::blur::blur(surface.canvas(), width, height, radius, passes);
}

/// Scale the blurred backdrop to full size, darken it, and premultiply it, so a
/// capturing frame only has to copy the result. The scaling is done by the GDI
/// blitter, which is far cheaper than interpolating millions of pixels in Rust.
fn compose_backdrop(
    small: &mut Surface,
    width: i32,
    height: i32,
    alpha: f32,
    dim: f32,
) -> Option<Vec<u32>> {
    let mut wide = Surface::new(width, height).ok()?;
    if wide.stretch_from(small).is_err() {
        wide.release();
        return None;
    }
    let mut canvas = vec![0u32; (width as usize) * (height as usize)];
    {
        let source = wide.canvas();
        for (target, pixel) in canvas.iter_mut().zip(source.iter()) {
            let red = (((pixel >> 16) & 0xff) as f32 * dim).clamp(0.0, 255.0);
            let green = (((pixel >> 8) & 0xff) as f32 * dim).clamp(0.0, 255.0);
            let blue = ((pixel & 0xff) as f32 * dim).clamp(0.0, 255.0);
            // Premultiplied BGRA: alpha stays uniform, colour is scaled by it.
            let channel = |value: f32| (value * alpha).round() as u32;
            *target = (channel(255.0) << 24)
                | (channel(red) << 16)
                | (channel(green) << 8)
                | channel(blue);
        }
    }
    wide.release();
    Some(canvas)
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
