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
    use windows::Win32::Foundation::{
        CloseHandle, FILETIME, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{
        AttachThreadInput, GetCurrentThreadId, GetGuiResources, GetProcessTimes, OpenProcess,
        GR_GDIOBJECTS, GR_USEROBJECTS, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        keybd_event, RegisterHotKey, SetFocus, UnregisterHotKey, KEYEVENTF_KEYUP, MOD_ALT,
        MOD_CONTROL,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows,
        GetClassNameW, GetForegroundWindow, GetMessageW, GetWindow, GetWindowLongPtrW,
        GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsWindow, IsWindowVisible,
        PeekMessageW, PostMessageW, RegisterClassW, RegisterWindowMessageW, SendMessageW,
        SetForegroundWindow, SetWindowPos, ShowWindow, TranslateMessage, WindowFromPoint,
        GWL_EXSTYLE, GW_HWNDPREV, GW_OWNER, HWND_TOPMOST, MSG, PM_REMOVE, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWMAXIMIZED, WM_CLOSE,
        WM_LBUTTONDOWN, WM_NCHITTEST, WNDCLASSW, WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW,
    };

    use aim_anywhere::geometry::Rect;
    use aim_anywhere::hotkeys;
    use aim_anywhere::store::Store;
    use aim_anywhere::win::tray::{MENU_EXIT, MENU_TOGGLE_SHOW};
    use aim_anywhere::win::{sys, EventLog};

    const OVERLAY_CLASS: &str = "AimAnywhereOverlayPoc";
    const TRAY_CLASS: &str = "aim-anywhere-tray";
    const BASE_CLASS: &str = "AimAnywhereProbeBase";
    const PROBE_HOTKEY_ID: i32 = 9100;
    const HT_TRANSPARENT: i32 = -1;
    const HT_CLIENT: i32 = 1;
    const WM_COMMAND: u32 = 0x0111;
    const WM_DISPLAYCHANGE: u32 = 0x007E;
    const WM_DPICHANGED: u32 = 0x02E0;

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
                log.event(&format!(
                    "probe_check name={name} result={result} detail={detail}"
                ));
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
        let work_area = sys::primary_work_area()?;
        log.event(&format!(
            "probe_work_area left={} top={} right={} bottom={}",
            work_area.left, work_area.top, work_area.right, work_area.bottom
        ));

        let data_dir = fresh_data_dir("base");
        let log_path = options.log.clone();

        let base = create_base_window(work_area)?;
        let _base_guard = WindowGuard(base);
        // Create the second application window up front: creating it later
        // would activate it and pause the session before the probe is watching.
        let other = create_base_window(work_area)?;
        let _other_guard = WindowGuard(other);
        force_foreground(base);
        pump_loop(Duration::from_millis(200));
        let foreground = unsafe { GetForegroundWindow() };
        checks.record(
            "base-window-is-foreground",
            foreground == base,
            format!("foreground={}", hwnd_id(foreground)),
        );

        let overlay_exe = sibling_executable("aim-anywhere.exe")
            .ok_or("aim-anywhere.exe was not found next to poc-verify.exe")?;
        log.event(&format!(
            "probe_spawn_overlay path={}",
            overlay_exe.display()
        ));
        let mut overlay_child =
            ChildGuard::spawn_allowing_panic(&overlay_exe, &log_path, Some(&data_dir))?;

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

        checks.record(
            "overlay-starts-hidden",
            !is_visible(overlay),
            "window not visible before the first shortcut",
        );

        // A second launch must leave this instance, its shortcuts, and its log
        // alone.
        let starts_before = count_occurrences(&log_path, "start pid=");
        let mut second = ChildGuard::spawn(&overlay_exe, &log_path, Some(&data_dir))?;
        let second_exit = second.wait_exit(Duration::from_secs(10));
        second.disarm();
        let starts_after = count_occurrences(&log_path, "start pid=");
        checks.record(
            "second-instance-exits",
            second_exit == Some(0) && starts_after == starts_before,
            format!("exit={second_exit:?} start_lines={starts_after} (was {starts_before})"),
        );
        let still_owned = try_register_probe_hotkey();
        checks.record(
            "second-instance-keeps-shortcuts",
            still_owned.is_err(),
            match &still_owned {
                Ok(()) => "the first instance lost its shortcut".to_string(),
                Err(error) => format!("{} still owned: {error}", hotkeys::SHOW_HIDE_DESCRIPTION),
            },
        );
        if still_owned.is_ok() {
            unsafe {
                let _ = UnregisterHotKey(None, PROBE_HOTKEY_ID);
            }
        }

        // The resident half of the process: a tray window and its icon.
        let tray = poll_until(Duration::from_secs(5), Duration::from_millis(50), || {
            find_window_by_class(TRAY_CLASS)
        });
        checks.record(
            "tray-window-created",
            tray.is_some(),
            match tray {
                Some(hwnd) => format!("hwnd={}", hwnd_id(hwnd)),
                None => "no tray window".to_string(),
            },
        );
        checks.record(
            "tray-icon-installed",
            poll_log(&log_path, "tray_installed", Duration::from_secs(5)),
            "the shell accepted the notification icon",
        );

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

        // 1. Showing the overlay starts a session and keeps the base window in
        //    the foreground.
        let starts = count_occurrences(&log_path, "session_start");
        let shows = count_occurrences(&log_path, "state visible=1");
        log.event("probe_hotkey_sent show_hide");
        send_hotkey(hotkeys::SHOW_HIDE_VK);
        let shown = poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
            (is_visible(overlay)
                && count_occurrences(&log_path, "state visible=1") > shows
                && count_occurrences(&log_path, "session_start") > starts)
                .then_some(())
        });
        checks.record(
            "shortcut-shows-overlay",
            shown.is_some(),
            format!(
                "{} made the overlay visible",
                hotkeys::SHOW_HIDE_DESCRIPTION
            ),
        );
        checks.record(
            "session-starts-on-show",
            count_occurrences(&log_path, "session_start") > starts,
            "showing the overlay began a training session",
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
            checks.record(
                "overlay-covers-work-area",
                rect_matches(rect, work_area, 2),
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

        // 2. The first target is presented inside the work area.
        let first_target = wait_for_target(&log_path);
        match first_target {
            Some((x, y, r)) => {
                let inside = work_area.contains(x, y)
                    && x - r >= work_area.left
                    && x + r <= work_area.right
                    && y - r >= work_area.top
                    && y + r <= work_area.bottom;
                checks.record(
                    "target-inside-work-area",
                    inside,
                    format!("target=({x},{y}) r={r}"),
                );
            }
            None => checks.fail("target-inside-work-area", "no target was logged"),
        }

        // 3. A capturing overlay paints the target, the backdrop and the HUD.
        //    The backdrop arrives a snapshot later, so wait for the frame that
        //    actually carries it: a layered window is hit-tested per pixel, and
        //    only a painted gap belongs to the overlay (see step 4).
        let painted = poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
            let line = last_line_of(&read_log(&log_path), "paint_state")?;
            let backdrop_pixels = field_i64(&line, "backdrop_pixels=").unwrap_or(0);
            (backdrop_pixels > 10_000).then_some(line)
        })
        .or_else(|| last_line_of(&read_log(&log_path), "paint_state"))
        .unwrap_or_default();
        let nonzero = field_i64(&painted, "nonzero_pixels=").unwrap_or(0);
        let target_pixels = field_i64(&painted, "target_pixels=").unwrap_or(0);
        let backdrop_pixels = field_i64(&painted, "backdrop_pixels=").unwrap_or(0);
        let hud_pixels = field_i64(&painted, "hud_pixels=").unwrap_or(0);
        checks.record(
            "overlay-surface-painted",
            nonzero > 0,
            format!("{nonzero} non-transparent pixels"),
        );
        checks.record(
            "overlay-target-painted",
            target_pixels > 0,
            format!("{target_pixels} pixels inside the target radius"),
        );
        checks.record(
            "overlay-hud-painted",
            hud_pixels > 0,
            format!("{hud_pixels} pixels in the HUD panel"),
        );
        checks.record(
            "overlay-backdrop-blurs-while-capturing",
            backdrop_pixels > 10_000,
            format!("{backdrop_pixels} blurred backdrop pixels outside target and HUD"),
        );
        let capture_ms = last_field_of(&read_log(&log_path), "backdrop_captured", "elapsed_ms=")
            .and_then(|value| value.parse::<u64>().ok());
        checks.record(
            "backdrop-capture-latency-recorded",
            capture_ms.is_some(),
            format!("snapshot + blur took {:?} ms", capture_ms),
        );
        println!(
            "probe backdrop: snapshot+blur+upsample = {:?} ms (one capturing entry)",
            capture_ms
        );

        // 4. Pointer routing under the capture contract: the overlay owns every
        //    point in the work area, not only the target. `WM_NCHITTEST` answers
        //    from the capture state, while `WindowFromPoint` additionally asks
        //    the layered window whether that pixel is painted at all.
        let Some((target_x, target_y, target_radius)) = first_target else {
            return Ok(());
        };
        let gap = gap_point(work_area, (target_x, target_y), target_radius);
        let routed_target = hit_test(overlay, target_x, target_y);
        checks.record(
            "overlay-hittest-target-is-client",
            routed_target == HT_CLIENT,
            format!("WM_NCHITTEST({target_x}, {target_y}) = {routed_target}"),
        );
        let routed_gap = hit_test(overlay, gap.0, gap.1);
        checks.record(
            "overlay-hittest-gap-is-client",
            routed_gap == HT_CLIENT,
            format!("WM_NCHITTEST({}, {}) = {routed_gap}", gap.0, gap.1),
        );
        let point_gap = window_from_point(gap.0, gap.1);
        checks.record(
            "overlay-windowfrompoint-gap-is-overlay",
            point_gap == overlay,
            format!(
                "WindowFromPoint({}, {}) = {}",
                gap.0,
                gap.1,
                hwnd_id(point_gap)
            ),
        );
        let point_target = window_from_point(target_x, target_y);
        checks.record(
            "overlay-windowfrompoint-target-is-overlay",
            point_target == overlay,
            format!(
                "WindowFromPoint({target_x}, {target_y}) = {}",
                hwnd_id(point_target)
            ),
        );

        // 5. A click on the target is a hit and moves the target.
        let hud_before = hud_hash(&read_log(&log_path));
        let hits_before = count_occurrences(&log_path, "hit x=");
        post_click(overlay, (target_x, target_y), work_area);
        let hit_seen = poll_until(Duration::from_secs(3), Duration::from_millis(30), || {
            (count_occurrences(&log_path, "hit x=") > hits_before).then_some(())
        });
        checks.record(
            "session-counts-target-click",
            hit_seen.is_some(),
            format!("posted a click at ({target_x}, {target_y})"),
        );
        let hud_changed = poll_until(Duration::from_secs(3), Duration::from_millis(30), || {
            let current = hud_hash(&read_log(&log_path));
            (current.is_some() && current != hud_before).then_some(current)
        });
        checks.record(
            "hud-updates-with-session",
            hud_changed.is_some(),
            format!("HUD hash {hud_before:?} -> {:?}", hud_changed.flatten()),
        );
        let moved = poll_until(Duration::from_secs(3), Duration::from_millis(30), || {
            let current = wait_for_target(&log_path);
            (current != first_target).then_some(current)
        });
        checks.record(
            "target-moves-after-hit",
            moved.is_some(),
            format!("first={first_target:?} second={moved:?}"),
        );
        let Some((second_x, second_y, second_radius)) = moved.flatten() else {
            return Ok(());
        };

        // 6. A click off the target is recorded as a miss: the reason the
        //    overlay now captures the whole surface.
        let misses_before = count_occurrences(&log_path, "miss x=");
        let gap = gap_point(work_area, (second_x, second_y), second_radius);
        post_click(overlay, gap, work_area);
        let miss_seen = poll_until(Duration::from_secs(3), Duration::from_millis(30), || {
            (count_occurrences(&log_path, "miss x=") > misses_before).then_some(())
        });
        checks.record(
            "session-counts-gap-click-as-miss",
            miss_seen.is_some(),
            format!("posted a click at ({}, {})", gap.0, gap.1),
        );

        // 7. Pause releases the mouse and drops the backdrop, keeping targets.
        let pauses = count_occurrences(&log_path, "pause reason=shortcut");
        log.event("probe_hotkey_sent pause");
        send_hotkey(hotkeys::PAUSE_VK);
        let paused = poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
            (count_occurrences(&log_path, "pause reason=shortcut") > pauses).then_some(())
        });
        checks.record(
            "pause-shortcut-pauses-session",
            paused.is_some(),
            format!("{} paused the session", hotkeys::PAUSE_DESCRIPTION),
        );
        checks.record(
            "paused-overlay-stays-visible",
            is_visible(overlay),
            "paused overlay stays on screen but inert",
        );
        let (second_x, second_y, second_radius) =
            wait_for_target(&log_path).unwrap_or((second_x, second_y, second_radius));
        let routed_paused = hit_test(overlay, second_x, second_y);
        checks.record(
            "paused-overlay-hittest-is-transparent",
            routed_paused == HT_TRANSPARENT,
            format!("while paused WM_NCHITTEST({second_x}, {second_y}) = {routed_paused}"),
        );
        // A per-pixel-alpha layered window is still reported by
        // `WindowFromPoint` wherever it has any alpha, so the release evidence
        // is `WM_NCHITTEST` (asserted above) plus an unpainted point, where the
        // window is genuinely absent from the hit test.
        let paused_gap = gap_point(work_area, (second_x, second_y), second_radius);
        let paused_point = window_from_point(paused_gap.0, paused_gap.1);
        checks.record(
            "paused-unpainted-point-reaches-window-below",
            paused_point != overlay,
            format!(
                "WindowFromPoint({}, {}) = {}",
                paused_gap.0,
                paused_gap.1,
                hwnd_id(paused_point)
            ),
        );
        let paused_paint = last_line_of(&read_log(&log_path), "paint_state").unwrap_or_default();
        let paused_backdrop = field_i64(&paused_paint, "backdrop_pixels=").unwrap_or(-1);
        let paused_targets = field_i64(&paused_paint, "target_pixels=").unwrap_or(0);
        checks.record(
            "paused-overlay-drops-backdrop",
            paused_backdrop == 0,
            format!("{paused_backdrop} backdrop pixels while paused"),
        );
        checks.record(
            "paused-overlay-keeps-targets",
            paused_targets > 0,
            format!("{paused_targets} target pixels while paused"),
        );
        let hits_before = count_occurrences(&log_path, "hit x=");
        post_click(overlay, (second_x, second_y), work_area);
        std::thread::sleep(Duration::from_millis(250));
        checks.record(
            "paused-overlay-ignores-clicks",
            count_occurrences(&log_path, "hit x=") == hits_before,
            "paused overlay logged no hit",
        );

        // 8. Resume restores capture, including a fresh backdrop.
        let resumes = count_occurrences(&log_path, "resume");
        log.event("probe_hotkey_sent pause");
        send_hotkey(hotkeys::PAUSE_VK);
        let resumed = poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
            (count_occurrences(&log_path, "resume") > resumes).then_some(())
        });
        checks.record(
            "resume-shortcut-restores-capture",
            resumed.is_some(),
            format!("{} resumed the session", hotkeys::PAUSE_DESCRIPTION),
        );
        let (resumed_x, resumed_y, _) =
            wait_for_target(&log_path).unwrap_or((second_x, second_y, second_radius));
        let routed_resumed = hit_test(overlay, resumed_x, resumed_y);
        checks.record(
            "resumed-overlay-hittest-is-client",
            routed_resumed == HT_CLIENT,
            format!("after resume WM_NCHITTEST({resumed_x}, {resumed_y}) = {routed_resumed}"),
        );
        let backdrop_after_resume =
            poll_until(Duration::from_secs(3), Duration::from_millis(40), || {
                let line = last_line_of(&read_log(&log_path), "paint_state")?;
                (field_i64(&line, "backdrop_pixels=")? > 10_000).then_some(())
            });
        checks.record(
            "resume-restores-backdrop",
            backdrop_after_resume.is_some(),
            "a new blurred snapshot was taken on resume",
        );
        let hits_before = count_occurrences(&log_path, "hit x=");
        post_click(overlay, (resumed_x, resumed_y), work_area);
        let hit_after_resume =
            poll_until(Duration::from_secs(3), Duration::from_millis(30), || {
                (count_occurrences(&log_path, "hit x=") > hits_before).then_some(())
            });
        checks.record(
            "resumed-overlay-counts-target-click",
            hit_after_resume.is_some(),
            "click on a target was counted after resume",
        );

        // 9. Another application taking the foreground pauses the session, so
        //    the mouse is never captured while the user is elsewhere.
        let foreground_pauses = count_occurrences(&log_path, "pause reason=foreground");
        force_foreground(other);
        let paused_by_foreground =
            poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
                (count_occurrences(&log_path, "pause reason=foreground") > foreground_pauses)
                    .then_some(())
            });
        checks.record(
            "foreground-change-pauses-session",
            paused_by_foreground.is_some(),
            format!("foreground moved to {}", hwnd_id(other)),
        );
        let released = hit_test(overlay, resumed_x, resumed_y);
        checks.record(
            "foreground-change-releases-input",
            released == HT_TRANSPARENT,
            format!("WM_NCHITTEST({resumed_x}, {resumed_y}) = {released}"),
        );
        force_foreground(base);

        // 10. Hiding ends the session and stores its metrics.
        let hides = count_occurrences(&log_path, "state visible=0");
        let ends = count_occurrences(&log_path, "session_end");
        log.event("probe_hotkey_sent show_hide");
        send_hotkey(hotkeys::SHOW_HIDE_VK);
        let hidden = poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
            (!is_visible(overlay) && count_occurrences(&log_path, "session_end") > ends)
                .then_some(())
        });
        checks.record(
            "shortcut-hides-overlay",
            hidden.is_some(),
            format!("{} hid the overlay", hotkeys::SHOW_HIDE_DESCRIPTION),
        );
        checks.record(
            "session-ends-on-hide",
            count_occurrences(&log_path, "state visible=0") > hides,
            "hiding the overlay ended the session",
        );
        let end_line = last_line_of(&read_log(&log_path), "session_end").unwrap_or_default();
        let end_hits = field_i64(&end_line, "hits=").unwrap_or(-1);
        let end_misses = field_i64(&end_line, "misses=").unwrap_or(-1);
        checks.record(
            "session-metrics-match-clicks",
            end_hits >= 2 && end_misses >= 1,
            format!("hits={end_hits} misses={end_misses}"),
        );
        let stored = last_field_of(&end_line, "", "stored=").unwrap_or_default();
        checks.record(
            "session-result-stored",
            stored.starts_with("inserted"),
            format!("stored={stored}"),
        );
        let routed_hidden = hit_test(overlay, resumed_x, resumed_y);
        let cleared = last_line_of(&read_log(&log_path), "paint_state visible=0");
        checks.record(
            "hidden-overlay-clears-surface",
            cleared
                .as_ref()
                .and_then(|line| field_i64(line, "nonzero_pixels="))
                .is_some_and(|painted| painted == 0),
            match &cleared {
                Some(line) => line.clone(),
                None => "no hidden paint_state line".to_string(),
            },
        );
        checks.record(
            "hidden-overlay-hittest-is-transparent",
            routed_hidden == HT_TRANSPARENT,
            format!("while hidden WM_NCHITTEST({resumed_x}, {resumed_y}) = {routed_hidden}"),
        );

        // 11. Multi-monitor: the overlay covers the monitor the user is working
        //     on, and a session trained there routes its clicks through that
        //     monitor's work area.
        let monitors = sys::monitors()?;
        let secondary = monitors.iter().find(|monitor| !monitor.primary).cloned();
        checks.record(
            "secondary-monitor-present",
            secondary.is_some(),
            format!(
                "monitors={} ({})",
                monitors.len(),
                monitors
                    .iter()
                    .map(|monitor| format!(
                        "{}{}@{}",
                        monitor.device,
                        if monitor.primary { "*" } else { "" },
                        monitor.dpi
                    ))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
        );
        match &secondary {
            None => {
                for name in [
                    "overlay-follows-foreground-monitor",
                    "target-inside-secondary-work-area",
                    "session-counts-secondary-monitor-click",
                ] {
                    checks.fail(name, "this machine has a single monitor");
                }
            }
            Some(secondary) => {
                // Move the ordinary application there first: the overlay picks
                // the monitor of the foreground window when it is shown.
                if let Err(error) = move_window(base, secondary.work_area) {
                    checks.fail("overlay-follows-foreground-monitor", format!("{error}"));
                } else {
                    force_foreground(base);
                    pump_loop(Duration::from_millis(300));
                    let shown_again = count_occurrences(&log_path, "state visible=1");
                    let changes = count_occurrences(&log_path, "display_changed");
                    log.event("probe_hotkey_sent show_hide");
                    send_hotkey(hotkeys::SHOW_HIDE_VK);
                    poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
                        (is_visible(overlay)
                            && count_occurrences(&log_path, "state visible=1") > shown_again
                            && count_occurrences(&log_path, "display_changed") > changes)
                            .then_some(())
                    });
                    let moved_line =
                        last_line_of(&read_log(&log_path), "display_changed").unwrap_or_default();
                    let to_device =
                        last_field_of(&moved_line, "", "to=").unwrap_or_else(|| "none".to_string());
                    let rect = window_rect(overlay);
                    let covers =
                        rect.is_some_and(|rect| rect_matches(rect, secondary.work_area, 2));
                    checks.record(
                        "overlay-follows-foreground-monitor",
                        covers && to_device.starts_with(&secondary.device),
                        format!(
                            "to={to_device} window={} expected={},{},{},{}",
                            rect.map(|rect| format!(
                                "({},{},{},{})",
                                rect.left, rect.top, rect.right, rect.bottom
                            ))
                            .unwrap_or_else(|| "unavailable".to_string()),
                            secondary.work_area.left,
                            secondary.work_area.top,
                            secondary.work_area.right,
                            secondary.work_area.bottom
                        ),
                    );
                    match wait_for_target(&log_path) {
                        Some((x, y, radius)) => {
                            let area = secondary.work_area;
                            let inside = area.contains(x, y)
                                && x - radius >= area.left
                                && x + radius <= area.right
                                && y - radius >= area.top
                                && y + radius <= area.bottom;
                            checks.record(
                                "target-inside-secondary-work-area",
                                inside,
                                format!("target=({x},{y}) r={radius} area={area:?}"),
                            );
                            // A click posted through the secondary monitor's
                            // rectangle: the client offset uses that monitor's
                            // origin, which is the coordinate bug this catches.
                            let hits_before = count_occurrences(&log_path, "hit x=");
                            post_click(overlay, (x, y), area);
                            let counted = poll_until(
                                Duration::from_secs(3),
                                Duration::from_millis(30),
                                || {
                                    (count_occurrences(&log_path, "hit x=") > hits_before)
                                        .then_some(())
                                },
                            );
                            checks.record(
                                "session-counts-secondary-monitor-click",
                                counted.is_some(),
                                format!("posted a click at ({x}, {y}) on {}", secondary.device),
                            );
                        }
                        None => {
                            checks.fail(
                                "target-inside-secondary-work-area",
                                "no target was logged after the move",
                            );
                            checks.fail(
                                "session-counts-secondary-monitor-click",
                                "no target to click",
                            );
                        }
                    }
                }

                // A display change while resident is absorbed rather than
                // ignored: the handler re-reads the monitor list and, when
                // nothing moved, keeps the session.
                // `WM_DPICHANGED` carries a `RECT*` in `lparam`, so it is a
                // synchronous-only message: posting it fails with
                // `ERROR_MESSAGE_SYNC_ONLY` (0x487), and sending it with a null
                // pointer is dropped before dispatch. The suggested rectangle is
                // ignored by the handler, but it still has to be a real one.
                let suggested = RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                };
                for (name, message, reason, pointer) in [
                    (
                        "display-change-absorbed",
                        WM_DISPLAYCHANGE,
                        "displaychange",
                        LPARAM(0),
                    ),
                    (
                        "dpi-change-absorbed",
                        WM_DPICHANGED,
                        "dpichanged",
                        LPARAM((&suggested as *const RECT) as isize),
                    ),
                ] {
                    let seen = count_occurrences(
                        &log_path,
                        &format!("display_change_seen reason={reason}"),
                    );
                    let ends = count_occurrences(&log_path, "session_end mode=");
                    let sent =
                        unsafe { SendMessageW(overlay, message, Some(WPARAM(0)), Some(pointer)) };
                    let handled =
                        poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
                            (count_occurrences(
                                &log_path,
                                &format!("display_change_seen reason={reason}"),
                            ) > seen)
                                .then_some(())
                        });
                    let still_visible = is_visible(overlay);
                    // Absorbing the change must not end the session when the
                    // scale is unchanged, and the surface must still match the
                    // monitor the overlay is on.
                    let ended = count_occurrences(&log_path, "session_end mode=") != ends;
                    let painted =
                        last_line_of(&read_log(&log_path), "paint_state").unwrap_or_default();
                    let area = secondary.work_area;
                    let rect = format!("{},{},{},{}", area.left, area.top, area.right, area.bottom);
                    let on_monitor = painted.contains(&format!("rect={rect} "));
                    checks.record(
                        name,
                        handled.is_some() && still_visible && !ended && on_monitor,
                        format!(
                            "reason={reason} sent={} overlay_still_visible={still_visible} session_ended={ended} rect={rect}",
                            sent.0
                        ),
                    );
                }
            }
        }

        // 12. Input boundaries: the last client pixel still counts as ours and
        //     is accounted exactly once, while a point one pixel outside the
        //     occupied work area does not belong to the overlay at all.
        if !is_visible(overlay) {
            log.event("probe_hotkey_sent show_hide");
            send_hotkey(hotkeys::SHOW_HIDE_VK);
            poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
                is_visible(overlay).then_some(())
            });
        }
        match window_rect(overlay) {
            Some(rect) => {
                let area = Rect::new(rect.left, rect.top, rect.right, rect.bottom);
                let edge = (area.right - 1, area.bottom - 1);
                let marker = format!(" x={} y={} ", edge.0, edge.1);
                let before = count_occurrences(&log_path, &marker);
                post_click(overlay, edge, area);
                let arrived = poll_until(Duration::from_secs(3), Duration::from_millis(30), || {
                    (count_occurrences(&log_path, &marker) > before).then_some(())
                });
                // A duplicate would arrive immediately after the first line, so
                // give the message loop a moment before counting.
                pump_loop(Duration::from_millis(300));
                let after = count_occurrences(&log_path, &marker);
                checks.record(
                    "click-on-work-area-edge-counted-once",
                    arrived.is_some() && after == before + 1,
                    format!(
                        "edge=({}, {}) lines={} (was {before}) area={area:?}",
                        edge.0, edge.1, after
                    ),
                );

                let outside = (area.right, area.top + 100);
                let under = window_from_point(outside.0, outside.1);
                checks.record(
                    "click-outside-work-area-not-ours",
                    under != overlay,
                    format!(
                        "WindowFromPoint({}, {})={} overlay={}",
                        outside.0,
                        outside.1,
                        hwnd_id(under),
                        hwnd_id(overlay)
                    ),
                );
            }
            None => {
                checks.fail("click-on-work-area-edge-counted-once", "no window rect");
                checks.fail("click-outside-work-area-not-ours", "no window rect");
            }
        }

        // 13. A failure inside the window procedure is contained. The test
        //     message panics while the state lock is held, so this also proves
        //     that a poisoned lock does not leave the application mute.
        let panics = count_occurrences(&log_path, "wnd_proc_panic");
        let ends = count_occurrences(&log_path, "session_end mode=");
        post_panic_test(overlay);
        let contained = poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
            (count_occurrences(&log_path, "wnd_proc_panic") > panics).then_some(())
        });
        let alive = unsafe { IsWindow(Some(overlay)).as_bool() };
        let panic_line = last_line_of(&read_log(&log_path), "wnd_proc_panic").unwrap_or_default();
        checks.record(
            "panic-contained-keeps-running",
            contained.is_some() && alive,
            format!(
                "panic_lines={} window_alive={alive} {panic_line}",
                count_occurrences(&log_path, "wnd_proc_panic")
            ),
        );

        let ended_by_panic = poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
            let end = last_line_of(&read_log(&log_path), "session_end mode=")?;
            let ended = count_occurrences(&log_path, "session_end mode=") > ends
                && end.contains("reason=panic");
            ended.then_some(end)
        });
        let hidden_after_panic = last_line_of(&read_log(&log_path), "paint_state visible=0");
        let cleared = hidden_after_panic
            .as_ref()
            .and_then(|line| field_i64(line, "nonzero_pixels="))
            .is_some_and(|painted| painted == 0);
        // The escaping shortcut proves the poisoned lock did not mute the
        // application.
        let shown_after = count_occurrences(&log_path, "state visible=1");
        log.event("probe_hotkey_sent show_hide");
        send_hotkey(hotkeys::SHOW_HIDE_VK);
        let recovered = poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
            (is_visible(overlay) && count_occurrences(&log_path, "state visible=1") > shown_after)
                .then_some(())
        });
        checks.record(
            "panic-contained-ends-session",
            ended_by_panic.is_some() && cleared && recovered.is_some(),
            format!(
                "session_end={} paint_cleared={cleared} shortcut_after_panic={}",
                ended_by_panic
                    .map(|line| line
                        .split(' ')
                        .filter(|field| field.starts_with("reason="))
                        .collect::<Vec<_>>()
                        .join(" "))
                    .unwrap_or_else(|| "none".to_string()),
                recovered.is_some()
            ),
        );

        // 14. Resource budgets: ten show/hide cycles with a session and a
        //     backdrop each must not accumulate GDI or USER objects, and the
        //     working set must settle rather than climb.
        let handle = overlay_child.pid().and_then(process_handle);
        match handle {
            None => {
                for name in [
                    "gui-resources-stable",
                    "working-set-stable",
                    "idle-cpu-negligible",
                ] {
                    checks.fail(name, "the overlay process could not be opened");
                }
            }
            Some(handle) => {
                let mut samples: Vec<((u32, u32), usize)> = Vec::new();
                let mut cycles_ok = true;
                for cycle in 1..=10 {
                    for target_visible in [false, true] {
                        let marker = if target_visible {
                            "state visible=1"
                        } else {
                            "state visible=0"
                        };
                        let before = count_occurrences(&log_path, marker);
                        send_hotkey(hotkeys::SHOW_HIDE_VK);
                        let changed =
                            poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
                                (count_occurrences(&log_path, marker) > before
                                    && is_visible(overlay) == target_visible)
                                    .then_some(())
                            });
                        if changed.is_none() {
                            cycles_ok = false;
                            break;
                        }
                    }
                    if std::env::var("AIM_ANYWHERE_PROBE_VERBOSE").is_ok() {
                        log.event(&format!(
                            "probe_cycle index={cycle} gdi_user={:?} working_set={}",
                            gui_resources(handle),
                            working_set(handle)
                        ));
                    }
                    samples.push((gui_resources(handle), working_set(handle)));
                    if !cycles_ok {
                        break;
                    }
                }
                if samples.len() == 10 {
                    let (first_gdi, first_user) = samples[0].0;
                    let (last_gdi, last_user) = samples[9].0;
                    let gdi_delta = last_gdi as i64 - first_gdi as i64;
                    let user_delta = last_user as i64 - first_user as i64;
                    checks.record(
                        "gui-resources-stable",
                        cycles_ok && gdi_delta <= 4 && user_delta <= 4,
                        format!(
                            "gdi {first_gdi}->{last_gdi} ({gdi_delta:+}) user {first_user}->{last_user} ({user_delta:+}) cycles={}",
                            samples.len()
                        ),
                    );
                    let before = samples[2].1;
                    let after = samples[9].1;
                    let growth = after as i64 - before as i64;
                    let limit = 4 * 1024 * 1024;
                    checks.record(
                        "working-set-stable",
                        growth <= limit,
                        format!(
                            "working_set {} KiB after cycle 3, {} KiB after cycle 10 ({:+} KiB, limit {} KiB)",
                            before / 1024,
                            after / 1024,
                            growth / 1024,
                            limit / 1024
                        ),
                    );
                } else {
                    checks.fail(
                        "gui-resources-stable",
                        format!("only {} of 10 cycles completed", samples.len()),
                    );
                    checks.fail(
                        "working-set-stable",
                        format!("only {} of 10 cycles completed", samples.len()),
                    );
                }

                // Hidden and idle: the process must be asleep, not polling.
                if is_visible(overlay) {
                    let before = count_occurrences(&log_path, "state visible=0");
                    send_hotkey(hotkeys::SHOW_HIDE_VK);
                    poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
                        (count_occurrences(&log_path, "state visible=0") > before
                            && !is_visible(overlay))
                        .then_some(())
                    });
                }
                let start = processor_time(handle);
                std::thread::sleep(Duration::from_secs(3));
                let end = processor_time(handle);
                let spent = end.saturating_sub(start);
                checks.record(
                    "idle-cpu-negligible",
                    spent < 50,
                    format!("processor time grew {spent} ms over 3 s hidden"),
                );
                unsafe {
                    let _ = CloseHandle(handle);
                }
            }
        }

        // 15. Exit unregisters the shortcuts and stops the process.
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

        // 16. The stored row records the monitor DPI the session trained on, so
        //     two sessions trained at different scaling are distinguishable
        //     after the fact.
        let database = data_dir.join("sessions.db");
        match Store::open(&database) {
            Ok(store) => match store.read_all() {
                Ok(rows) => {
                    let last = rows.last();
                    checks.record(
                        "stored-session-records-monitor-dpi",
                        last.is_some_and(|row| row.monitor_dpi.is_some()),
                        format!(
                            "rows={} last_dpi={:?} last_scale={:?}",
                            rows.len(),
                            last.and_then(|row| row.monitor_dpi),
                            last.and_then(|row| row.sensitivity_scale)
                        ),
                    );
                }
                Err(error) => checks.fail("stored-session-records-monitor-dpi", error),
            },
            Err(error) => checks.fail("stored-session-records-monitor-dpi", error),
        }

        run_without_blur(options, log, checks, work_area)?;
        run_tray_exit(options, checks, work_area)?;
        run_sensitivity(options, checks, work_area)?;
        Ok(())
    }

    /// Third run: the tray menu drives the overlay, and exiting from it stores
    /// the session in progress before anything is released.
    fn run_tray_exit(options: &Options, checks: &mut Checks, work_area: Rect) -> AnyResult<()> {
        let data_dir = fresh_data_dir("tray-exit");
        let log_path = options.log.with_extension("trayexit.log");
        let mut log_handle = EventLog::create(&log_path)?;
        log_handle.event(&format!(
            "probe_run=tray-exit data_dir={}",
            data_dir.display()
        ));
        let overlay_exe = sibling_executable("aim-anywhere.exe")
            .ok_or("aim-anywhere.exe was not found next to poc-verify.exe")?;
        let mut overlay_child = ChildGuard::spawn(&overlay_exe, &log_path, Some(&data_dir))?;
        let Some(overlay) = poll_until(Duration::from_secs(10), Duration::from_millis(50), || {
            find_window_by_class(OVERLAY_CLASS)
        }) else {
            checks.fail("tray-menu-actions-logged", "overlay window never appeared");
            return Ok(());
        };
        let Some(tray) = poll_until(Duration::from_secs(5), Duration::from_millis(50), || {
            find_window_by_class(TRAY_CLASS)
        }) else {
            checks.fail("tray-menu-actions-logged", "tray window never appeared");
            return Ok(());
        };
        // A point in the corner of the work area: any target keeps at least its
        // radius from the edges, so this always records a miss.
        let corner = (work_area.left + 2, work_area.top + 2);

        // 0. The panic test message is inert unless the child was started with
        //    `AIM_ANYWHERE_ALLOW_PANIC_TEST=1`, which this run does not do.
        let panics = count_occurrences(&log_path, "wnd_proc_panic");
        let posted = post_panic_test(overlay);
        pump_loop(Duration::from_millis(400));
        checks.record(
            "panic-hook-inert-when-unset",
            posted != 0
                && count_occurrences(&log_path, "wnd_proc_panic") == panics
                && unsafe { IsWindow(Some(overlay)).as_bool() },
            format!(
                "message_id={posted} panic_lines={} window_alive={}",
                count_occurrences(&log_path, "wnd_proc_panic"),
                unsafe { IsWindow(Some(overlay)).as_bool() }
            ),
        );

        // 1. Show through the menu.
        let starts = count_occurrences(&log_path, "session_start");
        post_command(tray, MENU_TOGGLE_SHOW);
        let shown = poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
            (is_visible(overlay) && count_occurrences(&log_path, "session_start") > starts)
                .then_some(())
        });
        pump_loop(Duration::from_millis(200));
        let command_line = last_line_of(&read_log(&log_path), "name=toggle_show");
        checks.record(
            "tray-menu-actions-logged",
            shown.is_some() && command_line.is_some(),
            match &command_line {
                Some(line) => line.clone(),
                None => "no tray command in the log".to_string(),
            },
        );
        post_click(overlay, corner, work_area);
        pump_loop(Duration::from_millis(200));

        // 2. Hide through the same entry: the menu command toggles.
        post_command(tray, MENU_TOGGLE_SHOW);
        let hidden = poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
            (!is_visible(overlay)).then_some(())
        });
        checks.record(
            "tray-toggle-hides-overlay",
            hidden.is_some(),
            "a second toggle_show command hid the overlay",
        );

        // 3. Show again with one attempt, then exit from the menu: the session
        //    must be stored before the process goes away.
        let starts = count_occurrences(&log_path, "session_start");
        post_command(tray, MENU_TOGGLE_SHOW);
        let reshown = poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
            (is_visible(overlay) && count_occurrences(&log_path, "session_start") > starts)
                .then_some(())
        });
        pump_loop(Duration::from_millis(200));
        post_click(overlay, corner, work_area);
        pump_loop(Duration::from_millis(200));
        checks.record(
            "tray-menu-resumes-training",
            reshown.is_some(),
            "the menu started a fresh session after hiding",
        );
        post_command(tray, MENU_EXIT);
        let exited = overlay_child.wait_exit(Duration::from_secs(10));
        overlay_child.disarm();

        let text = read_log(&log_path);
        // `session_end mode=` rather than `session_end`, which would also match
        // the `session_ended=` field of the exit line.
        let session_end = text.find("session_end mode=");
        let exit_line = text.find("exit reason=tray");
        let ordered = session_end
            .zip(exit_line)
            .is_some_and(|(session_end, exit_line)| session_end < exit_line);
        let stored = last_line_of(&text, "session_end mode=")
            .map(|line| line.contains("stored=inserted"))
            .unwrap_or(false);
        checks.record(
            "exit-finalizes-session",
            exited == Some(0) && ordered && stored,
            format!("exit={exited:?} session_end_before_exit={ordered} stored={stored}"),
        );
        checks.record(
            "tray-icon-removed-on-exit",
            text.contains("tray_removed=1"),
            "the exit path removed the notification icon",
        );
        Ok(())
    }

    /// Second run with `overlay.blur = false`: the backdrop must disappear while
    /// the target and the HUD stay.
    fn run_without_blur(
        options: &Options,
        log: &mut EventLog,
        checks: &mut Checks,
        work_area: Rect,
    ) -> AnyResult<()> {
        let data_dir = fresh_data_dir("no-blur");
        std::fs::write(
            data_dir.join("config.json"),
            r#"{ "overlay": { "blur": false } }"#,
        )
        .map_err(|error| format!("cannot write the blur config: {error}"))?;
        let log_path = options.log.with_extension("noblur.log");
        let mut log_handle = EventLog::create(&log_path)?;
        log_handle.event(&format!(
            "probe_run=blur-disabled data_dir={}",
            data_dir.display()
        ));
        let overlay_exe = sibling_executable("aim-anywhere.exe")
            .ok_or("aim-anywhere.exe was not found next to poc-verify.exe")?;
        let mut overlay_child = ChildGuard::spawn(&overlay_exe, &log_path, Some(&data_dir))?;
        let Some(overlay) = poll_until(Duration::from_secs(10), Duration::from_millis(50), || {
            find_window_by_class(OVERLAY_CLASS)
        }) else {
            checks.fail("blur-disabled-overlay-created", "overlay never appeared");
            return Ok(());
        };
        let registered = poll_log(&log_path, "hotkeys_registered", Duration::from_secs(5));
        if !registered {
            checks.fail("blur-disabled-shortcuts", "hotkeys were not registered");
            return Ok(());
        }
        // Synthetic chords occasionally get swallowed; retry before failing.
        let mut painted = None;
        for _ in 0..3 {
            log.event("probe_hotkey_sent show_hide");
            send_hotkey(hotkeys::SHOW_HIDE_VK);
            painted = poll_until(Duration::from_secs(3), Duration::from_millis(40), || {
                let line = last_line_of(&read_log(&log_path), "paint_state")?;
                (is_visible(overlay) && field_i64(&line, "target_pixels=")? > 0).then_some(line)
            });
            if painted.is_some() {
                break;
            }
        }
        match painted {
            Some(line) => {
                let backdrop = field_i64(&line, "backdrop_pixels=").unwrap_or(-1);
                let targets = field_i64(&line, "target_pixels=").unwrap_or(0);
                let hud = field_i64(&line, "hud_pixels=").unwrap_or(0);
                checks.record(
                    "blur-disabled-paints-only-targets-and-hud",
                    backdrop == 0 && targets > 0 && hud > 0,
                    format!("backdrop={backdrop} target={targets} hud={hud}"),
                );
            }
            None => checks.fail(
                "blur-disabled-paints-only-targets-and-hud",
                "no painted frame while capturing",
            ),
        }
        log_handle.event(&format!(
            "probe_run=blur-disabled finished work_area={}x{}",
            work_area.width(),
            work_area.height()
        ));
        unsafe { PostMessageW(Some(overlay), WM_CLOSE, WPARAM(0), LPARAM(0))? };
        let _ = overlay_child.wait_exit(Duration::from_secs(5));
        overlay_child.disarm();
        Ok(())
    }

    /// What one overlay run reported about its training scale.
    struct ScaleRun {
        radius: i64,
        pixels_per_degree: f64,
        hud_pixels: i64,
        hud_sens_hash: u64,
    }

    /// Fourth run: a configured profile must change the target size and add the
    /// cm/360° HUD line, removing it must restore the default geometry, and the
    /// finished session must store the scale it trained at.
    fn run_sensitivity(options: &Options, checks: &mut Checks, work_area: Rect) -> AnyResult<()> {
        let scaled_dir = fresh_data_dir("sensitivity-profile");
        std::fs::write(
            scaled_dir.join("config.json"),
            r#"{ "overlay": { "blur": false },
                 "sensitivity": { "active": "scaled",
                   "profiles": { "scaled": { "dpi": 1600, "cm_per_360": 60 } } } }"#,
        )
        .map_err(|error| format!("cannot write the profile config: {error}"))?;
        // 60 cm/360° at 1600 DPI is 104.99 px/degree, so Classic's 0.6° target
        // is 63 px wide instead of the default 42 px.
        let scaled = run_scale_probe(options, &scaled_dir, "profile", true, checks, work_area)?;
        // Both runs carry the same `overlay` section with the backdrop off: with
        // a backdrop the pixels behind the HUD depend on whatever is on the
        // desktop, so the two cm/360° hashes would differ even if neither
        // overlay drew a line. A flat panel makes the hash comparison isolate
        // the line itself.
        let default_dir = fresh_data_dir("sensitivity-default");
        std::fs::write(
            default_dir.join("config.json"),
            r#"{ "overlay": { "blur": false } }"#,
        )
        .map_err(|error| format!("cannot write the default config: {error}"))?;
        let plain = run_scale_probe(options, &default_dir, "default", false, checks, work_area)?;

        let expected_pixels_per_degree = 104.986_88;
        match (&scaled, &plain) {
            (Some(scaled), Some(plain)) => {
                checks.record(
                    "profile-scales-target-and-hud",
                    scaled.radius == 63
                        && (scaled.pixels_per_degree - expected_pixels_per_degree).abs() < 0.02
                        && scaled.hud_pixels == plain.hud_pixels
                        && scaled.hud_sens_hash != plain.hud_sens_hash,
                    format!(
                        "profile radius={} px_per_degree={:.2} cm360_hash={:016x} | default radius={} px_per_degree={:.2} cm360_hash={:016x}",
                        scaled.radius,
                        scaled.pixels_per_degree,
                        scaled.hud_sens_hash,
                        plain.radius,
                        plain.pixels_per_degree,
                        plain.hud_sens_hash
                    ),
                );
                checks.record(
                    "profile-removal-restores-default-geometry",
                    plain.radius == 42 && (plain.pixels_per_degree - 70.0).abs() < 0.01,
                    format!(
                        "radius={} px_per_degree={:.2}",
                        plain.radius, plain.pixels_per_degree
                    ),
                );
            }
            _ => {
                checks.fail(
                    "profile-scales-target-and-hud",
                    "a scale run did not finish",
                );
                checks.fail(
                    "profile-removal-restores-default-geometry",
                    "a scale run did not finish",
                );
            }
        }

        // The session that trained at the scaled geometry stores that geometry.
        let stored =
            Store::open(&scaled_dir.join("sessions.db")).and_then(|store| store.read_all());
        checks.record(
            "stored-row-carries-session-scale",
            match &stored {
                Ok(rows) => rows
                    .last()
                    .and_then(|row| row.sensitivity_scale)
                    .is_some_and(|scale| (scale - expected_pixels_per_degree).abs() < 0.02),
                Err(_) => false,
            },
            match &stored {
                Ok(rows) => match rows.last() {
                    Some(row) => format!(
                        "rows={} sensitivity_scale={:?} hits={} misses={}",
                        rows.len(),
                        row.sensitivity_scale,
                        row.hits,
                        row.misses
                    ),
                    None => "no stored session".to_string(),
                },
                Err(error) => error.clone(),
            },
        );
        Ok(())
    }

    /// Start one overlay, train one hit, and report what its scale produced.
    fn run_scale_probe(
        options: &Options,
        data_dir: &Path,
        tag: &str,
        click_a_target: bool,
        checks: &mut Checks,
        work_area: Rect,
    ) -> AnyResult<Option<ScaleRun>> {
        let log_path = options.log.with_extension(format!("{tag}.log"));
        let mut log_handle = EventLog::create(&log_path)?;
        log_handle.event(&format!(
            "probe_run=scale data_dir={} tag={tag}",
            data_dir.display()
        ));
        let overlay_exe = sibling_executable("aim-anywhere.exe")
            .ok_or("aim-anywhere.exe was not found next to poc-verify.exe")?;
        let mut overlay_child = ChildGuard::spawn(&overlay_exe, &log_path, Some(data_dir))?;
        let Some(overlay) = poll_until(Duration::from_secs(10), Duration::from_millis(50), || {
            find_window_by_class(OVERLAY_CLASS)
        }) else {
            checks.fail(&format!("scale-run-{tag}"), "overlay window never appeared");
            return Ok(None);
        };
        let Some(tray) = poll_until(Duration::from_secs(5), Duration::from_millis(50), || {
            find_window_by_class(TRAY_CLASS)
        }) else {
            checks.fail(&format!("scale-run-{tag}"), "tray window never appeared");
            return Ok(None);
        };

        // Showing through the menu keeps the chord synthesis out of this run:
        // the scale is the subject, not the shortcut.
        post_command(tray, MENU_TOGGLE_SHOW);
        let session_start = poll_until(Duration::from_secs(5), Duration::from_millis(40), || {
            last_line_of(&read_log(&log_path), "session_start").filter(|_| is_visible(overlay))
        });
        let Some(session_start) = session_start else {
            checks.fail(&format!("scale-run-{tag}"), "the session never started");
            return Ok(None);
        };
        // `pixels_per_degree` is logged with two decimals.
        let pixels_per_degree = session_start
            .split_whitespace()
            .find_map(|part| part.strip_prefix("pixels_per_degree=")?.parse::<f64>().ok());
        let Some(pixels_per_degree) = pixels_per_degree else {
            checks.fail(
                &format!("scale-run-{tag}"),
                format!("no scale in `{session_start}`"),
            );
            return Ok(None);
        };
        let Some(radius) = wait_for_target(&log_path).map(|(_, _, radius)| i64::from(radius))
        else {
            checks.fail(&format!("scale-run-{tag}"), "no target was logged");
            return Ok(None);
        };

        // The cm/360° line is identified by the pixels drawn in its rectangle,
        // so a target sitting on that rectangle would pollute the evidence.
        // Hits move the target, so click until it is clear of the line.
        avoid_sensitivity_line(&log_path, overlay, work_area);

        // Let the frame settle so the HUD has its lines, then read the census
        // instead of guessing at pixels.
        pump_loop(Duration::from_millis(400));
        let painted = last_line_of(&read_log(&log_path), "paint_state").unwrap_or_default();
        let hud_pixels = field_i64(&painted, "hud_pixels=").unwrap_or(0);
        // The panel is the same rectangle either way, so the extra line is
        // detected through the hash of that line's pixels, not the pixel count.
        let hud_sens_hash = painted
            .split_whitespace()
            .find_map(|part| {
                let digits = part.strip_prefix("hud_sens_hash=")?;
                u64::from_str_radix(digits, 16).ok()
            })
            .unwrap_or(0);

        if click_a_target {
            if let Some((x, y, _)) = wait_for_target(&log_path) {
                post_click(overlay, (x, y), work_area);
                pump_loop(Duration::from_millis(300));
            }
            // Hiding finalizes and stores the session.
            post_command(tray, MENU_TOGGLE_SHOW);
            pump_loop(Duration::from_millis(300));
        }
        post_command(tray, MENU_EXIT);
        let _ = overlay_child.wait_exit(Duration::from_secs(10));
        overlay_child.disarm();
        drop(log_handle);
        Ok(Some(ScaleRun {
            radius,
            pixels_per_degree,
            hud_pixels,
            hud_sens_hash,
        }))
    }

    /// Click away a target that covers the cm/360° line.
    ///
    /// The line's evidence is a hash of the pixels in its rectangle, so a target
    /// drawn over that rectangle changes the hash for the wrong reason. A hit
    /// re-presents the target elsewhere, which is the cheapest way out.
    fn avoid_sensitivity_line(log_path: &Path, overlay: HWND, work_area: Rect) {
        let (left, top, right, bottom) =
            aim_anywhere::hud::line_region(aim_anywhere::hud::LINE_SENSITIVITY);
        for _ in 0..6 {
            let Some((x, y, radius)) = wait_for_target(log_path) else {
                return;
            };
            // The target is in screen coordinates, the line in client ones.
            let (centre_x, centre_y) = (x - work_area.left, y - work_area.top);
            let clear = centre_x + radius < left
                || centre_x - radius > right
                || centre_y + radius < top
                || centre_y - radius > bottom;
            if clear {
                return;
            }
            post_click(overlay, (x, y), work_area);
            pump_loop(Duration::from_millis(250));
        }
    }

    /// A point inside the work area that is comfortably away from the target.
    fn gap_point(work_area: Rect, target: (i32, i32), radius: i32) -> (i32, i32) {
        let margin = radius + 80;
        let candidates = [
            (work_area.left + 40, work_area.bottom - 40),
            (work_area.right - 40, work_area.bottom - 40),
            (work_area.left + 40, work_area.top + 40),
            (work_area.right - 40, work_area.top + 40),
        ];
        for candidate in candidates {
            let dx = i64::from(candidate.0) - i64::from(target.0);
            let dy = i64::from(candidate.1) - i64::from(target.1);
            if dx * dx + dy * dy > i64::from(margin) * i64::from(margin) {
                return candidate;
            }
        }
        (work_area.left + 40, work_area.bottom - 40)
    }

    /// The most recent HUD hash the overlay logged.
    fn hud_hash(log: &str) -> Option<u64> {
        let line = last_line_of(log, "paint_state")?;
        u64::from_str_radix(&last_field_of(&line, "", "hud_hash=")?, 16).ok()
    }

    /// The most recent target the overlay logged.
    fn wait_for_target(log_path: &Path) -> Option<(i32, i32, i32)> {
        let log = read_log(log_path);
        let line = last_line_of(&log, "target x=")?;
        Some((
            field_i64(&line, "x=")? as i32,
            field_i64(&line, "y=")? as i32,
            field_i64(&line, "r=")? as i32,
        ))
    }

    // -----------------------------------------------------------------------
    // External mode: a real application owns the foreground
    // -----------------------------------------------------------------------

    fn run_external(options: &Options, log: &mut EventLog, checks: &mut Checks) -> AnyResult<()> {
        let program = &options.external[0];
        let arguments = &options.external[1..];
        let before = enumerate_windows();
        log.event(&format!("probe_spawn_external program={program}"));

        let mut external = ChildGuard::spawn_with_args(program, arguments, &options.log, None)?;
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
        let data_dir = fresh_data_dir("external");
        let mut overlay_child = ChildGuard::spawn(&overlay_exe, &options.log, Some(&data_dir))?;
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
        if let Ok(work_area) = sys::primary_work_area() {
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

    /// Move an existing window onto a work area, keeping it visible and without
    /// activating it: activation is what the probe controls separately.
    fn move_window(hwnd: HWND, work_area: Rect) -> AnyResult<()> {
        unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                work_area.left,
                work_area.top,
                work_area.width(),
                work_area.height(),
                SWP_NOACTIVATE,
            )?;
        }
        Ok(())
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
        fn spawn(program: &Path, log: &Path, data_dir: Option<&Path>) -> AnyResult<Self> {
            Self::spawn_with_args(program.to_string_lossy().as_ref(), &[], log, data_dir)
        }

        /// Spawn with the panic test hook enabled. Only the run that posts the
        /// test message asks for it; every other run starts without it, which is
        /// how the probe shows the message is inert by default.
        fn spawn_allowing_panic(
            program: &Path,
            log: &Path,
            data_dir: Option<&Path>,
        ) -> AnyResult<Self> {
            Self::spawn_with_args_env(program.to_string_lossy().as_ref(), &[], log, data_dir, true)
        }

        fn spawn_with_args(
            program: &str,
            arguments: &[String],
            log: &Path,
            data_dir: Option<&Path>,
        ) -> AnyResult<Self> {
            Self::spawn_with_args_env(program, arguments, log, data_dir, false)
        }

        fn spawn_with_args_env(
            program: &str,
            arguments: &[String],
            log: &Path,
            data_dir: Option<&Path>,
            allow_panic: bool,
        ) -> AnyResult<Self> {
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
            let mut command = Command::new(program);
            command.args(arguments).env("AIM_ANYWHERE_POC_LOG", log);
            // The probe is headless by nature: never let a child open a message
            // box that nobody would dismiss.
            command.env("AIM_ANYWHERE_HEADLESS", "1");
            if allow_panic {
                command.env("AIM_ANYWHERE_ALLOW_PANIC_TEST", "1");
            }
            // Keep the run's settings and scores out of the real profile.
            if let Some(directory) = data_dir {
                command.env(aim_anywhere::paths::DATA_DIR_ENV, directory);
            }
            let child = command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(stderr)
                .spawn()
                .map_err(|error| format!("cannot start {program}: {error}"))?;
            Ok(Self { child: Some(child) })
        }

        fn pid(&self) -> Option<u32> {
            self.child.as_ref().map(Child::id)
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

    /// Choose a menu entry the way a click on a real menu does: the shell posts
    /// this to the tray window. Same code path, no pointer involved.
    fn post_command(hwnd: HWND, id: usize) {
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_COMMAND, WPARAM(id), LPARAM(0));
        }
    }

    /// Post the private message the overlay panics on. It only has an effect
    /// when the child was started with `AIM_ANYWHERE_ALLOW_PANIC_TEST=1`.
    fn post_panic_test(hwnd: HWND) -> i32 {
        let id = unsafe { RegisterWindowMessageW(w!("aim-anywhere.panic-test")) };
        if id != 0 {
            unsafe {
                let _ = PostMessageW(Some(hwnd), id, WPARAM(0), LPARAM(0));
            }
        }
        id as i32
    }

    /// Open the overlay process with the rights the resource counters need.
    fn process_handle(pid: u32) -> Option<HANDLE> {
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok() }
    }

    /// GDI and USER object counts for a process.
    fn gui_resources(handle: HANDLE) -> (u32, u32) {
        unsafe {
            (
                GetGuiResources(handle, GR_GDIOBJECTS),
                GetGuiResources(handle, GR_USEROBJECTS),
            )
        }
    }

    /// Current working set in bytes, or `0` when it cannot be read.
    fn working_set(handle: HANDLE) -> usize {
        let mut counters = PROCESS_MEMORY_COUNTERS::default();
        let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let read = unsafe { GetProcessMemoryInfo(handle, &mut counters, size) };
        if read.is_ok() {
            counters.WorkingSetSize
        } else {
            0
        }
    }

    fn filetime_ticks(time: FILETIME) -> u64 {
        ((time.dwHighDateTime as u64) << 32) | time.dwLowDateTime as u64
    }

    /// Processor time in milliseconds: kernel plus user, as `GetProcessTimes`
    /// reports it in 100 ns ticks.
    fn processor_time(handle: HANDLE) -> u64 {
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let read =
            unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) };
        if read.is_err() {
            return 0;
        }
        (filetime_ticks(kernel) + filetime_ticks(user)) / 10_000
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

    /// Parse `key=value` out of one log line.
    fn field_i64(line: &str, key: &str) -> Option<i64> {
        line.split_whitespace()
            .find_map(|part| part.strip_prefix(key)?.parse().ok())
    }

    fn last_line_of(log: &str, needle: &str) -> Option<String> {
        log.lines()
            .filter(|line| line.contains(needle))
            .next_back()
            .map(str::to_string)
    }

    fn last_field_of(line: &str, _marker: &str, key: &str) -> Option<String> {
        line.split_whitespace()
            .find_map(|part| part.strip_prefix(key))
            .map(str::to_string)
    }

    /// A per-run data directory so settings and scores never touch the profile.
    fn fresh_data_dir(tag: &str) -> PathBuf {
        let directory =
            std::env::temp_dir().join(format!("aim-anywhere-probe-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        let _ = std::fs::create_dir_all(&directory);
        directory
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
