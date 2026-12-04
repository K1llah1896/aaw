# Tasks

## 1. Monitor selection and DPI, without Windows

- [x] 1.1 Add `src/display.rs` with `Monitor` (index, device name, work area, dpi, primary flag) and `choose(monitors: &[Monitor], foreground: Option<usize>, cursor: Option<usize>) -> Option<usize>`, implementing foreground → pointer → primary and returning `None` only for an empty list; register it in `src/lib.rs`. Verify with unit tests for each fallback and for an empty list.
- [x] 1.2 Add the DPI correction as a pure function (`display::effective_pixels_per_degree(pixels_per_degree, dpi) -> f64`, 96 is a no-op) and `display::dpi_factor`. Verify with unit tests: 96 returns the input unchanged, 144 returns 1.5x, 192 returns 2x, and a zero or absurd DPI falls back to the reference rather than to zero.
- [x] 1.3 Add `display::same_monitor(previous: &Monitor, next: &Monitor) -> bool` matching on device name, so a display change keeps a session for a monitor that was re-plugged rather than re-enumerated in a new position. Verify with a unit test that two entries with the same device name at different indices match, and different names do not.

## 2. Per-monitor work area and DPI from Windows

- [x] 2.1 Replace `sys::work_area()` with `sys::monitors() -> AnyResult<Vec<Monitor>>` using `EnumDisplayMonitors` + `GetMonitorInfoW` + `GetDpiForMonitor(MDT_EFFECTIVE_DPI)`, keeping enumeration order as the index and normalising the device name; a DPI lookup failure falls back to 96 and is recorded rather than failing. Verify by logging the list at startup and comparing it with `System.Windows.Forms.Screen::AllScreens` on the acceptance machine, including the portrait monitor at (2560,-626).
- [x] 2.2 Log the DPI-awareness result instead of discarding it (`dpi_awareness context=per-monitor-v2` or `dpi_awareness_failed error=…`), because every other coordinate assumption depends on it. Verify with the startup log line and a run where the call is denied if one can be produced; otherwise verify the success line and note the gap.
- [x] 2.3 Log the chosen monitor as `monitor_chosen index=… device=… dpi=… primary=… work=l,t,r,b` at startup, replacing `work_area left=…`. Verify the line against the enumerations from 2.1.

## 3. Overlay ownership of one monitor

- [x] 3.1 Make window creation, both surfaces, the session and the backdrop rectangle all take the chosen `Monitor` rather than a bare `Rect`, so no caller can pass a work area that belongs to a different monitor. Verify by compiling with `work_area()` deleted and by a run that logs the same work area for the window and for the layout.
- [x] 3.2 Implement retargeting on `App`: drop and recreate the surfaces at the new work area, move the window with `SetWindowPos(SWP_NOACTIVATE | SWP_NOZORDER)`, re-place the target inside the new work area, and recapture the backdrop when capturing. Verify by a synthetic `WM_DISPLAYCHANGE` during a session: the log shows the rebuild and a `paint_state` whose `surface=` matches the new work area.
- [x] 3.3 Handle `WM_DISPLAYCHANGE` and `WM_DPICHANGED` in the same pre-lock section as `WM_HOTKEY`, re-reading the monitor list and reselecting the monitor for the window's current position. Verify by posting both messages to the overlay with the probe and checking `display_changed reason=…` in the log without a hang or a lost session.
- [x] 3.4 End the running session and store it when a retarget changes the effective scale, and carry the session when it does not. Verify with unit tests on the session-level rule (unchanged scale keeps counters and duration, changed scale reports a finished result and starts a fresh one) plus one logged retarget of each kind.

## 4. Training geometry at the monitor's DPI

- [x] 4.1 Apply the DPI correction when the overlay targets a monitor, keeping the profile-level scale for cm/360° and the effective scale for geometry, storage and the `scale_limited` line. Verify with a unit test that a session created at 144 DPI gets 1.5x the radius of the same profile at 96 DPI, and one at 96 DPI gets exactly the previous radius.
- [x] 4.2 Extend `session_start` to `… profile=… dpi=… pixels_per_degree=… effective_pixels_per_degree=… target_degrees=…` so both values are visible. Verify by comparing a logged run at the default DPI with a run whose monitor reports a different DPI, and by confirming a default-DPI run reports the two values as equal.

## 5. Stored monitor DPI

- [x] 5.1 Move `SCHEMA_VERSION` to 3 and add the nullable `monitor_dpi` column behind the same `PRAGMA user_version` + `PRAGMA table_info` guard used for version 2. Verify with a unit test that opens a version-2 database with rows, migrates it, reads the old rows back with a `NULL` DPI and no lost data, and reports `store_version_unsupported found=99 supported=3` for a newer file.
- [x] 5.2 Write the session's monitor DPI into each stored row. Verify with a unit test asserting the stored value equals the DPI the session was created with, and a probe check that reads the value back from a temporary database.
- [x] 5.3 Document the new column, the migration, what a `NULL` DPI means, and why the stored scale is the effective one in `docs/config.md`. Verify by reading the section against the migration test's expectations.

## 6. Probe, acceptance and manual evidence

- [x] 6.1 Add a probe check that moves the base window onto a second monitor, shows the overlay, and asserts the overlay's rectangle equals that monitor's work area and not the primary's, skipping with a recorded reason when only one monitor exists. Verify with `poc-verify --log …` reporting the check as passed on the two-monitor acceptance machine and its detail naming both rectangles.
- [x] 6.2 Add a probe check that a click on the overlay while it occupies the second monitor is counted as a hit, proving the client-to-screen conversion uses that monitor's origin. Verify with the check's detail showing `hit …` with coordinates inside the second monitor.
- [x] 6.3 Add a probe check that posting `WM_DISPLAYCHANGE` and `WM_DPICHANGED` rebuilds the overlay: the log gains `display_changed`, the next `paint_state` matches the current work area, and the session counters are unchanged. Verify with the check's detail quoting the log lines.

  Verified: `display-change-absorbed (reason=displaychange sent=0 overlay_still_visible=true session_ended=false rect=2560,-626,3640,1246)` and `dpi-change-absorbed (reason=dpichanged …)`. `WM_DPICHANGED` had to be sent with a real suggested `RECT*`: posting it fails with `ERROR_MESSAGE_SYNC_ONLY` and a null pointer is dropped before dispatch, which the check detail now reports as `sent=…`.
- [x] 6.4 Add a probe check that the stored row of a session trained on the second monitor carries `monitor_dpi`, reading it back from a temporary database. Verify with the check's detail quoting the value.

  Verified: `stored-session-records-monitor-dpi (rows=2 last_dpi=Some(96) last_scale=Some(70.0))`.
- [x] 6.5 Run the probe in debug and release on the acceptance machine and record the numbers (both monitors, the chosen work areas, DPI, the rebuild, the stored row) in a new `docs/poc/windows-11-acceptance-record.md` section that quotes observed values rather than intended ones. Verify the record names the machine's real monitor layout.
- [x] 6.6 Add the mixed-DPI and monitor-layout steps to `docs/poc/visibility-focus-checklist.md`: show the overlay from a window on each monitor, confirm the work area and taskbar exclusion, change the scaling of one monitor while resident and confirm the overlay rebuilds, unplug the occupied monitor and confirm it moves, and physically measure whether one count equals `dpi/96` physical pixels at the default pointer speed. Verify the checklist names the log line to expect for each step.
- [x] 6.7 Document the new log lines and the DPI assumption in `docs/poc/build.md` and `docs/config.md`, including the two-value scale (`pixels_per_degree` and `effective_pixels_per_degree`) and what to check when they disagree with a physical measurement. Verify by following the documented example and finding each line in a run's log.

## Workflow follow-up

- Commit the implementation with the acceptance evidence, then push and confirm CI is green.
- Archive the change once every task is verified, and check `openspec validate --specs` afterwards.
