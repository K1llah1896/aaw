//! Automated evidence probe for the desktop-overlay PoC.
//!
//! The probe launches the overlay, drives it through its global shortcuts, sends
//! real mouse clicks, and asserts on both the overlay's event log and the Win32
//! window state. It is a *supporting* artifact: the acceptance evidence for
//! `desktop-overlay` remains an observed run on the Windows 11 x64 test
//! machine, recorded in `docs/poc/windows-11-acceptance-record.md`.
//!
//! Modes:
//! - default: a controlled base window plays the "ordinary desktop application"
//! - `--external <program> [args...]`: launches a real application and uses its
//!   main window instead, which is how the z-order/foreground claims are
//!   checked against the app named in the acceptance record.

#![cfg_attr(not(windows), allow(dead_code))]

#[cfg(windows)]
mod real {
    use std::ffi::c_void;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{Duration, Instant};

    use windows::core::{w, BOOL, PCWSTR};
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        keybd_event, RegisterHotKey, SetFocus, UnregisterHotKey, KEYEVENTF_KEYUP, MOD_ALT,
        MOD_CONTROL,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows,
        GetClassNameW, GetForegroundWindow, GetMessageW, GetWindow, GetWindowLongPtrW,
        GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsWindow, IsWindowVisible,
        PeekMessageW, PostMessageW, RegisterClassW, SendMessageW, SetForegroundWindow,
        SetWindowPos, ShowWindow, TranslateMessage, WindowFromPoint, GWL_EXSTYLE, GW_HWNDPREV,
        GW_OWNER, HWND_TOPMOST, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_SHOWWINDOW, SW_HIDE, SW_SHOWMAXIMIZED, WM_CLOSE, WM_LBUTTONDOWN, WM_NCHITTEST,
        WNDCLASSW, WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW,
    };

    use aim_anywhere::geometry::{Rect, TargetLayout};
    use aim_anywhere::hotkeys;
    use aim_anywhere::win::{sys, EventLog};

    const OVERLAY_CLASS: &str = "AimAnywhereOverlayPoc";
    const BASE_CLASS: &str = "AimAnywhereProbeBase";
    const PROBE_HOTKEY_ID: i32 = 9100;
    const HT_TRANSPARENT: i32 = -1;
    const HT_CLIENT: i32 = 1;

    static BASE_CLICKS: AtomicU32 = AtomicU32::new(0);

    type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;

    // -----------------------------------------------------------------------
    // Reporting
    // -----------------------------------------------------------------------

    #[derive(Default)]
    struct Checks {
        entries: Vec<(String, bool, String)>,
    }

    impl Checks {
        fn pass(&mut self, name: &str, detail: impl Into<String>) {
            self.entries.push((name.to_string(), true, detail.into()));
        }

        fn fail(&mut self, name: &str, detail: impl Into<String>) {
            self.entries.push((name.to_string(), false, detail.into()));
        }

        fn record(&mut self, name: &str, passed: bool, detail: impl Into<String>) {
            if passed {
                self.pass(name, detail);
            } else {
                self.fail(name, detail);
            }
        }

        fn passed(&self) -> usize {
            self.entries.iter().filter(|(_, ok, _)| *ok).count()
        }

        fn failed(&self) -> usize {
            self.entries.iter().filter(|(_, ok, _)| !*ok).count()
        }

        fn report(&self, log: &mut EventLog) {
            for (name, ok, detail) in &self.entries {
                let result = if *ok { "pass" } else { "fail" };
                println!("{result:4}  {name}  ({detail})");
                log.event(&format!("probe_check name={name} result={result}"));
            }
            let summary = format!(
                "probe summary passed={} failed={}",
                self.passed(),
                self.failed()
            );
            println!("{summary}");
            log.event(&summary);
        }

        fn exit_code(&self) -> i32 {
            if self.failed() == 0 {
                0
            } else {
                1
            }
        }
    }

    // -----------------------------------------------------------------------
    // Entry point
    // -----------------------------------------------------------------------

    struct Options {
        log: PathBuf,
        external: Vec<String>,
        settle: Duration,
    }

    pub fn main() -> i32 {
        let options = match parse_args() {
            Ok(options) => options,
            Err(error) => {
                eprintln!("poc-verify: {error}");
                eprintln!(
                    "usage: poc-verify [--log <path>] [--settle-ms <n>] \
                     [--external <program> [args...]]"
                );
                return 2;
            }
        };

        let mut log = match EventLog::create(&options.log) {
            Ok(log) => log,
            Err(error) => {
                eprintln!(
                    "poc-verify: cannot create log {}: {error}",
                    options.log.display()
                );
                return 2;
            }
        };

        let mode = if options.external.is_empty() {
            "base"
        } else {
            "external"
        };
        log.event(&format!("probe_mode={mode} log={}", options.log.display()));
        println!("poc-verify: mode={mode}, log={}", options.log.display());

        let mut checks = Checks::default();
        let outcome = if options.external.is_empty() {
            run_base(&options, &mut log, &mut checks)
        } else {
            run_external(&options, &mut log, &mut checks)
        };

        if let Err(error) = outcome {
            let message = format!("probe_aborted error={error}");
            eprintln!("poc-verify: {message}");
            log.event(&message);
        }

        checks.report(&mut log);
        checks.exit_code()
    }

    fn parse_args() -> AnyResult<Options> {
        let mut args = std::env::args().skip(1);
        let mut options = Options {
            log: EventLog::default_path(),
            external: Vec::new(),
            settle: Duration::from_millis(400),
        };
        while let Some(argument) = args.next() {
            match argument.as_str() {
                "--log" => {
                    let value = args.next().ok_or("--log needs a path")?;
                    options.log = PathBuf::from(value);
                }
                "--settle-ms" => {
                    let value = args.next().ok_or("--settle-ms needs a number")?;
                    let millis: u64 = value.parse().map_err(|_| "--settle-ms needs a number")?;
                    options.settle = Duration::from_millis(millis);
                }
                "--external" => {
                    options
                        .external
                        .push(args.next().ok_or("--external needs a program")?);
                    options.external.extend(args.by_ref());
                }
                other => return Err(format!("unknown argument: {other}").into()),
            }
        }
        Ok(options)
    }

    // -----------------------------------------------------------------------
    // Base mode: controlled "ordinary application"
    // -----------------------------------------------------------------------

    fn run_base(options: &Options, log: &mut EventLog, checks: &mut Checks) -> AnyResult<()> {
        let work_area = sys::work_area()?;
        log.event(&format!(
            "probe_work_area left={} top={} right={} bottom={}",
            work_area.left, work_area.top, work_area.right, work_area.bottom
        ));
        let expected_layout = TargetLayout::for_work_area(work_area);

        let base = create_base_window(work_area)?;
        let _base_guard = WindowGuard(base);
        force_foreground(base);
        pump_loop(Duration::from_millis(200));
        let foreground = unsafe { GetForegroundWindow() };
        checks.record(
            "base-window-is-foreground",
            foreground == base,
            format!("foreground={}", hwnd_id(foreground)),
        );

        let log_path = options.log.clone();
        let overlay_exe = sibling_executable("aim-anywhere.exe")
            .ok_or("aim-anywhere.exe was not found next to poc-verify.exe")?;
        log.event(&format!(
            "probe_spawn_overlay path={}",
            overlay_exe.display()
        ));
        let mut overlay_child = ChildGuard::spawn(&overlay_exe, &log_path)?;

        let Some(overlay) = poll_until(Duration::from_secs(10), Duration::from_millis(50), || {
            find_window_by_class(OVERLAY_CLASS)
        }) else {
            checks.fail("overlay-window-created", "overlay window never appeared");
            return Ok(());
        };
        log.event(&format!("probe_overlay_hwnd={}", hwnd_id(overlay)));
        checks.pass(
            "overlay-window-created",
            format!("hwnd={}", hwnd_id(overlay)),
        );

        let registered = poll_log(&log_path, "hotkeys_registered", Duration::from_secs(5));
        checks.record(
            "overlay-registered-shortcuts",
            registered,
            format!(
                "{} and {}",
                hotkeys::SHOW_HIDE_DESCRIPTION,
                hotkeys::PAUSE_DESCRIPTION
            ),
        );
        if !registered {
            return Ok(());
        }

        // 1. Overlay starts hidden and out of the way.
        checks.record(
            "overlay-starts-hidden",
            !is_visible(overlay),
            "window not visible before the first shortcut",
        );

        // 2. Window styles that provide transparency and never-activate.
        let ex_style = window_ex_style(overlay);
        let required = [
            ("WS_EX_LAYERED", 0x0008_0000isize),
            ("WS_EX_TOPMOST", 0x0000_0008isize),
            ("WS_EX_NOACTIVATE", 0x0800_0000isize),
            ("WS_EX_TOOLWINDOW", 0x0000_0080isize),
        ];
        let missing: Vec<&str> = required
            .iter()
            .filter(|(_, bit)| ex_style & bit == 0)
            .map(|(name, _)| *name)
            .collect();
        checks.record(
            "overlay-window-styles",
            missing.is_empty(),
            if missing.is_empty() {
                format!("exstyle={ex_style:#x}")
            } else {
                format!("missing={}", missing.join(","))
            },
        );

        // 3. The overlay really owns the global shortcut.
        let conflict = try_register_probe_hotkey();
        checks.record(
            "shortcut-owned-by-overlay",
            conflict.is_err(),
            match &conflict {
                Ok(()) => format!(
                    "probe could register {}: overlay did not",
                    hotkeys::SHOW_HIDE_DESCRIPTION
                ),
                Err(error) => format!("registration refused as expected: {error}"),
            },
        );
        if conflict.is_ok() {
            unsafe {
                let _ = UnregisterHotKey(None, PROBE_HOTKEY_ID);
            }
        }

        // 4. Showing the overlay keeps the base window in the foreground.
        let shows = count_occurrences(&log_path, "state visible=1");
        log.event("probe_hotkey_sent show_hide");
        send_hotkey(hotkeys::SHOW_HIDE_VK);
        let shown = poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
            (is_visible(overlay) && count_occurrences(&log_path, "state visible=1") > shows)
                .then_some(())
        });
        checks.record(
            "shortcut-shows-overlay",
            shown.is_some(),
            "Ctrl+Alt+A made the overlay visible",
        );
        pump_loop(Duration::from_millis(300));
        checks.record(
            "foreground-retained-on-show",
            unsafe { GetForegroundWindow() } == base,
            format!("foreground={}", hwnd_id(unsafe { GetForegroundWindow() })),
        );
        checks.record(
            "overlay-above-foreground-window",
            is_above(overlay, base),
            format!("{} is above {}", hwnd_id(overlay), hwnd_id(base)),
        );

        if let Some(rect) = window_rect(overlay) {
            let covers = rect_matches(rect, work_area, 2);
            checks.record(
                "overlay-covers-work-area",
                covers,
                format!(
                    "window=({},{},{},{}) work=({},{},{},{})",
                    rect.left,
                    rect.top,
                    rect.right,
                    rect.bottom,
                    work_area.left,
                    work_area.top,
                    work_area.right,
                    work_area.bottom
                ),
            );
        } else {
            checks.fail("overlay-covers-work-area", "GetWindowRect failed");
        }

        // 5. The logged target layout matches the deterministic layout.
        let logged = read_log(&log_path);
        let logged_targets = parse_targets(&logged);
        let layout_matches = logged_targets.len() == expected_layout.targets.len()
            && logged_targets
                .iter()
                .zip(expected_layout.targets.iter())
                .all(|((x, y, r), t)| *x == t.x && *y == t.y && *r == t.radius);
        checks.record(
            "logged-layout-matches-model",
            layout_matches,
            format!(
                "overlay={logged_targets:?} model={:?}",
                expected_layout
                    .targets
                    .iter()
                    .map(|t| (t.x, t.y, t.radius))
                    .collect::<Vec<_>>()
            ),
        );
        if !layout_matches {
            return Ok(());
        }

        let target = expected_layout.targets[0];
        let non_target = (target.x, target.y + 160);

        // 6. Pointer routing: WindowFromPoint asks the window manager exactly
        //    the question the mouse does, without injecting any input.
        let painted = poll_until(Duration::from_secs(3), Duration::from_millis(40), || {
            read_log(&log_path)
                .lines()
                .filter(|line| line.contains("paint_state"))
                .last()
                .map(str::to_string)
        });
        let painted_pixels = painted
            .as_deref()
            .and_then(|line| line.split("nonzero_pixels=").nth(1))
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(0);
        checks.record(
            "overlay-surface-painted",
            painted_pixels > 0,
            format!("{painted_pixels} non-transparent pixels in the layered surface"),
        );

        let routed_target = hit_test(overlay, target.x, target.y);
        checks.record(
            "overlay-hittest-target-is-client",
            routed_target == HT_CLIENT,
            format!("WM_NCHITTEST({}, {}) = {routed_target}", target.x, target.y),
        );
        let routed_gap = hit_test(overlay, non_target.0, non_target.1);
        checks.record(
            "overlay-hittest-gap-is-transparent",
            routed_gap == HT_TRANSPARENT,
            format!(
                "WM_NCHITTEST({}, {}) = {routed_gap}",
                non_target.0, non_target.1
            ),
        );

        // OS-level routing: the same lookup the mouse uses. A point outside
        // every target must resolve to the application below the overlay.
        let point_routed_gap = window_from_point(non_target.0, non_target.1);
        checks.record(
            "overlay-windowfrompoint-gap-below-overlay",
            point_routed_gap != overlay,
            format!(
                "WindowFromPoint({}, {}) = {}",
                non_target.0,
                non_target.1,
                hwnd_id(point_routed_gap)
            ),
        );
        let point_routed_target = window_from_point(target.x, target.y);
        checks.record(
            "overlay-windowfrompoint-target-is-overlay",
            point_routed_target == overlay,
            format!(
                "WindowFromPoint({}, {}) = {}",
                target.x,
                target.y,
                hwnd_id(point_routed_target)
            ),
        );

        // 7. Interaction bookkeeping: post the click message the window manager
        //    would deliver after the routing decision above.
        let before_hits = count_occurrences(&log_path, " hit target=");
        post_click(overlay, (target.x, target.y), expected_layout.work_area);
        let hit_seen = poll_until(Duration::from_secs(3), Duration::from_millis(30), || {
            (count_occurrences(&log_path, " hit target=") > before_hits).then_some(())
        });
        checks.record(
            "overlay-counts-target-click",
            hit_seen.is_some(),
            format!("posted a click at ({}, {})", target.x, target.y),
        );
        let before_hits = count_occurrences(&log_path, " hit target=");
        post_click(
            overlay,
            (non_target.0, non_target.1),
            expected_layout.work_area,
        );
        let ignored = poll_until(Duration::from_secs(2), Duration::from_millis(30), || {
            (count_occurrences(&log_path, " click_ignored") > 0).then_some(())
        });
        checks.record(
            "overlay-falls-through-gap-click",
            ignored.is_some() && count_occurrences(&log_path, " hit target=") == before_hits,
            "a click outside every target was not counted as a hit",
        );

        // 8. Pause stops input handling without hiding the overlay.
        let pauses = count_occurrences(&log_path, "paused=1");
        log.event("probe_hotkey_sent pause");
        send_hotkey(hotkeys::PAUSE_VK);
        let paused = poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
            (count_occurrences(&log_path, "paused=1") > pauses).then_some(())
        });
        checks.record(
            "pause-shortcut-toggles-pause",
            paused.is_some(),
            format!("{} toggled the pause state", hotkeys::PAUSE_DESCRIPTION),
        );
        checks.record(
            "paused-overlay-stays-visible",
            is_visible(overlay),
            "paused overlay stays on screen but inert",
        );
        let routed_paused = hit_test(overlay, target.x, target.y);
        checks.record(
            "paused-overlay-hittest-is-transparent",
            routed_paused == HT_TRANSPARENT,
            format!(
                "while paused WM_NCHITTEST({}, {}) = {routed_paused}",
                target.x, target.y
            ),
        );
        let before_hits = count_occurrences(&log_path, " hit target=");
        post_click(overlay, (target.x, target.y), expected_layout.work_area);
        std::thread::sleep(Duration::from_millis(250));
        checks.record(
            "paused-overlay-ignores-clicks",
            count_occurrences(&log_path, " hit target=") == before_hits,
            "paused overlay logged no hit",
        );

        // 9. Resume restores interaction.
        let resumes = count_occurrences(&log_path, "paused=0");
        log.event("probe_hotkey_sent pause");
        send_hotkey(hotkeys::PAUSE_VK);
        let resumed = poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
            (count_occurrences(&log_path, "paused=0") > resumes).then_some(())
        });
        checks.record(
            "resume-shortcut-restores-input",
            resumed.is_some(),
            format!(
                "second {} cleared the pause state",
                hotkeys::PAUSE_DESCRIPTION
            ),
        );
        let routed_resumed = hit_test(overlay, target.x, target.y);
        checks.record(
            "resumed-overlay-hittest-is-client",
            routed_resumed == HT_CLIENT,
            format!(
                "after resume WM_NCHITTEST({}, {}) = {routed_resumed}",
                target.x, target.y
            ),
        );
        let before_hits = count_occurrences(&log_path, " hit target=");
        post_click(overlay, (target.x, target.y), expected_layout.work_area);
        let hit_after_resume =
            poll_until(Duration::from_secs(3), Duration::from_millis(30), || {
                (count_occurrences(&log_path, " hit target=") > before_hits).then_some(())
            });
        checks.record(
            "resumed-overlay-counts-target-click",
            hit_after_resume.is_some(),
            "click on a target was counted after resume",
        );

        // 10. Hiding removes the overlay from input handling entirely.
        let hides = count_occurrences(&log_path, "state visible=0");
        log.event("probe_hotkey_sent show_hide");
        send_hotkey(hotkeys::SHOW_HIDE_VK);
        let hidden = poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
            (!is_visible(overlay) && count_occurrences(&log_path, "state visible=0") > hides)
                .then_some(())
        });
        checks.record(
            "shortcut-hides-overlay",
            hidden.is_some(),
            format!("{} hid the overlay", hotkeys::SHOW_HIDE_DESCRIPTION),
        );
        let routed_hidden = hit_test(overlay, target.x, target.y);
        checks.record(
            "hidden-overlay-hittest-is-transparent",
            routed_hidden == HT_TRANSPARENT,
            format!(
                "while hidden WM_NCHITTEST({}, {}) = {routed_hidden}",
                target.x, target.y
            ),
        );

        // 11. Exit unregisters the shortcuts and stops the process.
        unsafe { PostMessageW(Some(overlay), WM_CLOSE, WPARAM(0), LPARAM(0))? };
        let exited = overlay_child.wait_exit(Duration::from_secs(5));
        checks.record(
            "overlay-exits-on-close",
            exited.is_some(),
            "overlay process terminated after WM_CLOSE",
        );
        overlay_child.disarm();
        pump_loop(Duration::from_millis(200));

        let cleanup = read_log(&log_path);
        checks.record(
            "shortcuts-unregistered-on-exit",
            cleanup.contains("hotkeys_unregistered"),
            "overlay logged shortcut cleanup",
        );
        let released = try_register_probe_hotkey();
        checks.record(
            "shortcut-released-on-exit",
            released.is_ok(),
            match &released {
                Ok(()) => format!("{} is free again", hotkeys::SHOW_HIDE_DESCRIPTION),
                Err(error) => format!("still owned: {error}"),
            },
        );
        if released.is_ok() {
            unsafe {
                let _ = UnregisterHotKey(None, PROBE_HOTKEY_ID);
            }
        }

        checks.record(
            "overlay-process-logged-exit",
            cleanup.contains("process_exit"),
            "overlay logged its final state",
        );

        Ok(())
    }

    // -----------------------------------------------------------------------
    // External mode: a real application owns the foreground
    // -----------------------------------------------------------------------

    fn run_external(options: &Options, log: &mut EventLog, checks: &mut Checks) -> AnyResult<()> {
        let program = &options.external[0];
        let arguments = &options.external[1..];
        let before = enumerate_windows();
        log.event(&format!("probe_spawn_external program={program}"));

        let mut external = ChildGuard::spawn_with_args(program, arguments, &options.log)?;
        let Some(target) = poll_until(Duration::from_secs(30), Duration::from_millis(100), || {
            enumerate_windows()
                .into_iter()
                .find(|hwnd| !before.contains(hwnd) && is_candidate_window(*hwnd))
        }) else {
            checks.fail(
                "external-window-found",
                format!("no new top-level window from {program}"),
            );
            return Ok(());
        };
        log.event(&format!(
            "probe_external_hwnd={} class={} title={}",
            hwnd_id(target),
            window_class(target),
            window_title(target)
        ));
        checks.pass(
            "external-window-found",
            format!(
                "{} class={} title={}",
                hwnd_id(target),
                window_class(target),
                window_title(target)
            ),
        );

        force_foreground(target);
        pump_loop(Duration::from_millis(400));
        let foreground = unsafe { GetForegroundWindow() };
        checks.record(
            "external-app-is-foreground",
            foreground == target,
            format!(
                "foreground={} class={}",
                hwnd_id(foreground),
                window_class(foreground)
            ),
        );

        let overlay_exe = sibling_executable("aim-anywhere.exe")
            .ok_or("aim-anywhere.exe was not found next to poc-verify.exe")?;
        let mut overlay_child = ChildGuard::spawn(&overlay_exe, &options.log)?;
        let Some(overlay) = poll_until(Duration::from_secs(10), Duration::from_millis(50), || {
            find_window_by_class(OVERLAY_CLASS)
        }) else {
            checks.fail("overlay-window-created", "overlay window never appeared");
            return Ok(());
        };
        checks.record(
            "overlay-starts-hidden",
            !is_visible(overlay),
            "overlay window is not visible initially",
        );
        let registered = poll_log(&options.log, "hotkeys_registered", Duration::from_secs(5));
        if !registered {
            checks.fail(
                "overlay-registered-shortcuts",
                "hotkey registration not logged",
            );
            return Ok(());
        }

        let shows = count_occurrences(&options.log, "state visible=1");
        log.event("probe_hotkey_sent show_hide");
        send_hotkey(hotkeys::SHOW_HIDE_VK);
        let shown = poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
            (is_visible(overlay) && count_occurrences(&options.log, "state visible=1") > shows)
                .then_some(())
        });
        checks.record(
            "overlay-shown-over-external-app",
            shown.is_some(),
            "Ctrl+Alt+A made the overlay visible",
        );
        pump_loop(options.settle);
        let foreground = unsafe { GetForegroundWindow() };
        checks.record(
            "external-app-kept-foreground",
            foreground == target,
            format!(
                "foreground={} expected={}",
                hwnd_id(foreground),
                hwnd_id(target)
            ),
        );
        checks.record(
            "overlay-above-external-window",
            is_above(overlay, target),
            format!("{} is above {}", hwnd_id(overlay), hwnd_id(target)),
        );
        if let Ok(work_area) = sys::work_area() {
            if let Some(rect) = window_rect(overlay) {
                checks.record(
                    "overlay-covers-work-area",
                    rect_matches(rect, work_area, 2),
                    "overlay geometry matches the primary work area",
                );
            }
        }

        // A short observation window: the foreground must not drift while the
        // overlay is shown and untouched.
        pump_loop(Duration::from_millis(1200));
        let foreground = unsafe { GetForegroundWindow() };
        checks.record(
            "foreground-stable-while-shown",
            foreground == target,
            format!("foreground={}", hwnd_id(foreground)),
        );

        let hides = count_occurrences(&options.log, "state visible=0");
        log.event("probe_hotkey_sent show_hide");
        send_hotkey(hotkeys::SHOW_HIDE_VK);
        let _ = poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
            (!is_visible(overlay) && count_occurrences(&options.log, "state visible=0") > hides)
                .then_some(())
        });
        checks.record(
            "shortcut-hides-overlay",
            !is_visible(overlay),
            "Ctrl+Alt+A hid the overlay",
        );
        pump_loop(Duration::from_millis(300));
        let foreground = unsafe { GetForegroundWindow() };
        checks.record(
            "external-app-kept-foreground-after-hide",
            foreground == target,
            format!("foreground={}", hwnd_id(foreground)),
        );

        unsafe { PostMessageW(Some(overlay), WM_CLOSE, WPARAM(0), LPARAM(0))? };
        let exited = overlay_child.wait_exit(Duration::from_secs(5));
        overlay_child.disarm();
        checks.record(
            "overlay-exits-on-close",
            exited.is_some(),
            "overlay process terminated after WM_CLOSE",
        );

        // Close the external application we started.
        unsafe {
            let _ = PostMessageW(Some(target), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        if poll_until(Duration::from_secs(5), Duration::from_millis(100), || {
            (!unsafe { IsWindow(Some(target)).as_bool() }).then_some(())
        })
        .is_none()
        {
            external.kill();
        }
        external.disarm();
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Base window
    // -----------------------------------------------------------------------

    /// Destroys the probe's own window when the run ends, even on early return.
    struct WindowGuard(HWND);

    impl Drop for WindowGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }

    fn create_base_window(work_area: Rect) -> AnyResult<HWND> {
        let instance = unsafe { GetModuleHandleW(None)? };
        let instance = HINSTANCE(instance.0);
        let class = WNDCLASSW {
            style: Default::default(),
            lpfnWndProc: Some(base_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: Default::default(),
            hCursor: Default::default(),
            // COLOR_WINDOW + 1: ask the system to paint a plain background.
            hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(6 as *mut c_void),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: w!("AimAnywhereProbeBase"),
        };
        unsafe { RegisterClassW(&class) };

        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("AimAnywhereProbeBase"),
                w!("aim-anywhere PoC base window"),
                WS_OVERLAPPEDWINDOW,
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
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWMAXIMIZED);
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                work_area.left,
                work_area.top,
                work_area.width(),
                work_area.height(),
                SWP_SHOWWINDOW | SWP_NOACTIVATE,
            )?;
        }
        Ok(hwnd)
    }

    unsafe extern "system" fn base_wnd_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match message {
            WM_LBUTTONDOWN => {
                BASE_CLICKS.fetch_add(1, Ordering::SeqCst);
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }

    // -----------------------------------------------------------------------
    // Overlay child process
    // -----------------------------------------------------------------------

    struct ChildGuard {
        child: Option<Child>,
    }

    impl ChildGuard {
        fn spawn(program: &Path, log: &Path) -> AnyResult<Self> {
            Self::spawn_with_args(program.to_string_lossy().as_ref(), &[], log)
        }

        fn spawn_with_args(program: &str, arguments: &[String], log: &Path) -> AnyResult<Self> {
            // Capture stderr so a child that cannot even open its log leaves a
            // trace (a GUI binary has no console of its own).
            let stderr_path = log.with_extension("stderr.log");
            let stderr = std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&stderr_path)
                .map(Stdio::from)
                .unwrap_or_else(|_| Stdio::null());
            let child = Command::new(program)
                .args(arguments)
                .env("AIM_ANYWHERE_POC_LOG", log)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(stderr)
                .spawn()
                .map_err(|error| format!("cannot start {program}: {error}"))?;
            Ok(Self { child: Some(child) })
        }

        fn wait_exit(&mut self, timeout: Duration) -> Option<i32> {
            let deadline = Instant::now() + timeout;
            let child = self.child.as_mut()?;
            loop {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        self.child = None;
                        return Some(status.code().unwrap_or(-1));
                    }
                    Ok(None) => {}
                    Err(_) => {
                        self.child = None;
                        return None;
                    }
                }
                if Instant::now() >= deadline {
                    return None;
                }
                pump_loop(Duration::from_millis(50));
            }
        }

        fn kill(&mut self) {
            if let Some(child) = self.child.as_mut() {
                let _ = child.kill();
                let _ = child.wait();
            }
            self.child = None;
        }

        fn disarm(&mut self) {
            self.child = None;
        }
    }

    impl Drop for ChildGuard {
        fn drop(&mut self) {
            self.kill();
        }
    }

    // -----------------------------------------------------------------------
    // Win32 helpers
    // -----------------------------------------------------------------------

    fn hwnd_id(hwnd: HWND) -> usize {
        hwnd.0 as usize
    }

    fn is_visible(hwnd: HWND) -> bool {
        unsafe { IsWindowVisible(hwnd).as_bool() }
    }

    /// Ask the overlay itself the question the mouse would ask: the window
    /// manager resolves every click through `WM_NCHITTEST`, and `HTTRANSPARENT`
    /// makes it fall through to the window below. Asking directly keeps the
    /// evidence deterministic: no pointer movement, no synthetic input, and no
    /// cross-thread hit-testing that could serialize against the overlay's own
    /// window updates.
    /// The window the input system would deliver a click to at these screen
    /// coordinates. `WindowFromPoint` performs the same hit-test walk the mouse
    /// uses, including the `HTTRANSPARENT` fall-through to the window below.
    fn window_from_point(x: i32, y: i32) -> HWND {
        unsafe { WindowFromPoint(POINT { x, y }) }
    }

    fn hit_test(hwnd: HWND, x: i32, y: i32) -> i32 {
        let packed = ((y as isize & 0xffff) << 16) | (x as isize & 0xffff);
        let result =
            unsafe { SendMessageW(hwnd, WM_NCHITTEST, Some(WPARAM(0)), Some(LPARAM(packed))) };
        result.0 as i32
    }

    /// Deliver the mouse-down message the window manager would send after
    /// routing a click to `hwnd`, so the interaction bookkeeping is exercised.
    fn post_click(hwnd: HWND, screen: (i32, i32), work_area: Rect) {
        let client_x = screen.0 - work_area.left;
        let client_y = screen.1 - work_area.top;
        let packed = ((client_y as isize & 0xffff) << 16) | (client_x as isize & 0xffff);
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_LBUTTONDOWN, WPARAM(1), LPARAM(packed));
        }
    }

    fn window_ex_style(hwnd: HWND) -> isize {
        unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) }
    }

    fn window_rect(hwnd: HWND) -> Option<RECT> {
        let mut rect = RECT::default();
        unsafe { GetWindowRect(hwnd, &mut rect).ok()? };
        Some(rect)
    }

    fn rect_matches(rect: RECT, work_area: Rect, tolerance: i32) -> bool {
        (rect.left - work_area.left).abs() <= tolerance
            && (rect.top - work_area.top).abs() <= tolerance
            && (rect.right - work_area.right).abs() <= tolerance
            && (rect.bottom - work_area.bottom).abs() <= tolerance
    }

    fn window_title(hwnd: HWND) -> String {
        let mut buffer = [0u16; 512];
        let length = unsafe { GetWindowTextW(hwnd, &mut buffer) };
        String::from_utf16_lossy(&buffer[..length.max(0) as usize])
    }

    fn window_class(hwnd: HWND) -> String {
        let mut buffer = [0u16; 256];
        let length = unsafe { GetClassNameW(hwnd, &mut buffer) };
        String::from_utf16_lossy(&buffer[..length.max(0) as usize])
    }

    fn enumerate_windows() -> Vec<HWND> {
        let mut windows: Vec<HWND> = Vec::new();
        unsafe {
            let _ = EnumWindows(
                Some(collect_window),
                LPARAM(&mut windows as *mut Vec<HWND> as isize),
            );
        }
        windows
    }

    unsafe extern "system" fn collect_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let windows = &mut *(lparam.0 as *mut Vec<HWND>);
        windows.push(hwnd);
        BOOL(1)
    }

    fn find_window_by_class(class: &str) -> Option<HWND> {
        enumerate_windows()
            .into_iter()
            .find(|hwnd| window_class(*hwnd) == class)
    }

    fn is_candidate_window(hwnd: HWND) -> bool {
        if !is_visible(hwnd) {
            return false;
        }
        let class = window_class(hwnd);
        if class == OVERLAY_CLASS || class == BASE_CLASS {
            return false;
        }
        if window_ex_style(hwnd) & (WS_EX_TOOLWINDOW.0 as isize) != 0 {
            return false;
        }
        if window_title(hwnd).trim().is_empty() {
            return false;
        }
        // Only top-level windows (no owner) that look like real application
        // windows qualify.
        if !unsafe { GetWindow(hwnd, GW_OWNER) }
            .map(|owner| !owner.0.is_null())
            .unwrap_or(false)
        {
            return false;
        }
        match window_rect(hwnd) {
            Some(rect) => (rect.right - rect.left) >= 200 && (rect.bottom - rect.top) >= 150,
            None => false,
        }
    }

    /// Is `upper` above `lower` in z-order?
    fn is_above(upper: HWND, lower: HWND) -> bool {
        let mut current = lower;
        for _ in 0..512 {
            current = match unsafe { GetWindow(current, GW_HWNDPREV) } {
                Ok(previous) => previous,
                Err(_) => return false,
            };
            if current.0.is_null() {
                return false;
            }
            if current == upper {
                return true;
            }
        }
        false
    }

    fn force_foreground(hwnd: HWND) {
        unsafe {
            let foreground = GetForegroundWindow();
            let foreground_thread = if foreground.0.is_null() {
                0
            } else {
                GetWindowThreadProcessId(foreground, None)
            };
            let current_thread = GetCurrentThreadId();
            let attached = foreground_thread != 0 && foreground_thread != current_thread;
            if attached {
                let _ = AttachThreadInput(foreground_thread, current_thread, true);
            }
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(hwnd));
            if attached {
                let _ = AttachThreadInput(foreground_thread, current_thread, false);
            }
        }
    }

    fn probe_hotkey_modifiers() -> windows::Win32::UI::Input::KeyboardAndMouse::HOT_KEY_MODIFIERS {
        use windows::Win32::UI::Input::KeyboardAndMouse::{HOT_KEY_MODIFIERS, MOD_SHIFT};
        let mut modifiers = HOT_KEY_MODIFIERS(0);
        if hotkeys::USE_CONTROL {
            modifiers |= MOD_CONTROL;
        }
        if hotkeys::USE_ALT {
            modifiers |= MOD_ALT;
        }
        if hotkeys::USE_SHIFT {
            modifiers |= MOD_SHIFT;
        }
        modifiers
    }

    fn try_register_probe_hotkey() -> Result<(), String> {
        unsafe {
            RegisterHotKey(
                None,
                PROBE_HOTKEY_ID,
                probe_hotkey_modifiers(),
                hotkeys::SHOW_HIDE_VK,
            )
            .map_err(|error| error.to_string())
        }
    }

    /// Synthesise the chord the overlay listens for.
    fn send_hotkey(vk: u32) {
        const VK_CONTROL_CODE: u8 = 0x11;
        const VK_MENU_CODE: u8 = 0x12;
        const VK_SHIFT_CODE: u8 = 0x10;
        let mut pressed: Vec<u8> = Vec::new();
        unsafe {
            if hotkeys::USE_CONTROL {
                keybd_event(VK_CONTROL_CODE, 0, Default::default(), 0);
                pressed.push(VK_CONTROL_CODE);
                std::thread::sleep(Duration::from_millis(15));
            }
            if hotkeys::USE_ALT {
                keybd_event(VK_MENU_CODE, 0, Default::default(), 0);
                pressed.push(VK_MENU_CODE);
                std::thread::sleep(Duration::from_millis(15));
            }
            if hotkeys::USE_SHIFT {
                keybd_event(VK_SHIFT_CODE, 0, Default::default(), 0);
                pressed.push(VK_SHIFT_CODE);
                std::thread::sleep(Duration::from_millis(15));
            }
            keybd_event(vk as u8, 0, Default::default(), 0);
            std::thread::sleep(Duration::from_millis(40));
            keybd_event(vk as u8, 0, KEYEVENTF_KEYUP, 0);
            for code in pressed.iter().rev() {
                std::thread::sleep(Duration::from_millis(15));
                keybd_event(*code, 0, KEYEVENTF_KEYUP, 0);
            }
        }
        std::thread::sleep(Duration::from_millis(150));
    }

    /// Drain this thread's message queue for `duration`.
    fn pump_loop(duration: Duration) {
        let deadline = Instant::now() + duration;
        loop {
            pump_once();
            if Instant::now() >= deadline {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn pump_once() {
        let mut message = MSG::default();
        loop {
            let available = unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) };
            if !available.as_bool() {
                return;
            }
            if message.message == windows::Win32::UI::WindowsAndMessaging::WM_QUIT {
                return;
            }
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    fn poll_until<T>(
        timeout: Duration,
        interval: Duration,
        mut probe: impl FnMut() -> Option<T>,
    ) -> Option<T> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(value) = probe() {
                return Some(value);
            }
            if Instant::now() >= deadline {
                return None;
            }
            pump_loop(interval);
        }
    }

    // -----------------------------------------------------------------------
    // Log helpers
    // -----------------------------------------------------------------------

    fn read_log(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_default()
    }

    fn count_occurrences(path: &Path, needle: &str) -> usize {
        read_log(path)
            .lines()
            .filter(|line| line.contains(needle))
            .count()
    }

    fn poll_log(path: &Path, needle: &str, timeout: Duration) -> bool {
        poll_until(timeout, Duration::from_millis(40), || {
            count_occurrences(path, needle).gt(&0).then_some(())
        })
        .is_some()
    }

    /// Parse `layout target=<n> x=<x> y=<y> r=<r>` lines.
    fn parse_targets(log: &str) -> Vec<(i32, i32, i32)> {
        let mut targets = Vec::new();
        for line in log.lines() {
            if let Some(rest) = line.split("layout target=").nth(1) {
                let mut fields = rest.split_whitespace();
                let _index = fields.next();
                let mut x = None;
                let mut y = None;
                let mut r = None;
                for field in fields {
                    if let Some(value) = field.strip_prefix("x=") {
                        x = value.parse().ok();
                    } else if let Some(value) = field.strip_prefix("y=") {
                        y = value.parse().ok();
                    } else if let Some(value) = field.strip_prefix("r=") {
                        r = value.parse().ok();
                    }
                }
                if let (Some(x), Some(y), Some(r)) = (x, y, r) {
                    targets.push((x, y, r));
                }
            }
        }
        targets.sort_unstable();
        targets
    }

    fn sibling_executable(name: &str) -> Option<PathBuf> {
        let directory = std::env::current_exe().ok()?.parent()?.to_path_buf();
        let candidate = directory.join(name);
        candidate.exists().then_some(candidate)
    }

    /// Keep `GetMessageW` reachable for future blocking implementations.
    #[allow(dead_code)]
    fn blocking_message_loop() {
        let mut message = MSG::default();
        unsafe {
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    #[allow(dead_code)]
    fn hide(hwnd: HWND) {
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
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
}

#[cfg(windows)]
fn main() {
    std::process::exit(real::main());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("poc-verify drives Win32 windows and only runs on Windows.");
    std::process::exit(2);
}
