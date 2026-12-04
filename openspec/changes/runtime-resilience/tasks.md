# Tasks

## 1. Contain failures in the window procedures

- [x] 1.1 Add `src/resilience.rs` with `with_lock(&Mutex<T>, body)` that recovers a poisoned lock through `PoisonError::into_inner`, and `guarded(on_panic, fallback, body)` built on `catch_unwind(AssertUnwindSafe(..))`. Unit tests: a lock poisoned by a panicking thread still yields the inner value; `guarded` returns the body's value when nothing fails, and the fallback plus one report when it panics. Verify with `cargo test resilience`.
- [x] 1.2 Register the module in `src/lib.rs` and route `src/win/overlay.rs`'s `wnd_proc` body through `guarded`, reporting `wnd_proc_panic location=… message=…` through the event log. Verify: `cargo clippy --all-targets -- -D warnings` clean and the log line appears in the probe run of group 2.
- [x] 1.3 Route `src/win/tray.rs`'s window procedure through the same `guarded` helper, reporting `tray_proc_panic …`. Verify: the tray still opens its menu in the existing `tray-menu-*` probe checks.
- [x] 1.4 Replace every `if let Ok(mut app) = app.lock()` in `src/win/overlay.rs` with `with_lock(&app, …)`, so a contained panic cannot turn the state permanently mute. Verify: `grep -c "app.lock()" src/win/overlay.rs` reports only the recovered helper's own use, and every probe check that drives the overlay still passes.
- [x] 1.5 After a contained failure, end the session and hide the overlay before anything else runs, recording `session_end … reason=panic`, so a half-updated geometry is neither drawn nor stored. Verify: covered by the `panic-contained-ends-session` probe check in 2.3.

## 2. Prove containment end to end

- [x] 2.1 Register the private message name `aim-anywhere.panic-test` with `RegisterWindowMessageW` and keep its id in an atomic; the window procedure panics on it only when `AIM_ANYWHERE_ALLOW_PANIC_TEST=1`. Unit test the env gate parsing. Verify: with the variable unset the message is ignored (probe asserts no `wnd_proc_panic` line appears).
- [x] 2.2 Add probe support to post that message: `fn post_panic_test(hwnd)` registering the same name. Verify: `cargo test` and a probe run that reaches the new checks.
- [x] 2.3 Add checks `panic-contained-keeps-running` (process alive after the posted message, `wnd_proc_panic` present) and `panic-contained-ends-session` (`session_end … reason=panic` present, then a shortcut still toggles visibility). Verify: both reported `pass` in a debug probe run.

## 3. Report a degraded pause protection

- [x] 3.1 Make `watch_foreground` keep the `HWINEVENTHOOK`, and on failure log `foreground_watch_failed` plus `notify_user` naming the missing pause-on-focus-loss and the shortcut to use instead. Verify: `foreground_watch_installed` still appears in a normal run; the failure path is unit-testable only through the extracted message builder, which gets a test.
- [x] 3.2 Release the hook at exit (`finalize` and the `WM_DESTROY` path) through `UnhookWinEvent`, logging `foreground_watch_removed`. Verify: `process_exit` runs are preceded by that line in a probe run.
- [x] 3.3 Document the degradation and its manual check in `docs/poc/build.md` and `docs/poc/visibility-focus-checklist.md`. Verify: both files name `foreground_watch_failed` and what the user should do when it appears.

## 4. Bound the diagnostics

- [x] 4.1 Give `EventLog` an `Option<File>` handle, a `written` counter and a `limit` (`with_limit` for tests, default `MAX_LOG_BYTES`), and rotate on the write path: close, remove a stale `.old`, rename, reopen, write the triggering line, record `log_rotated bytes=… limit=…`. Unit tests: rotation happens at the limit, the triggering line lands in the new file, `.old` holds the earlier lines. Verify: `cargo test log`.
- [x] 4.2 Change `open_for_startup` to rotate an oversized previous log instead of truncating it, so the previous run survives as `.old`. Unit test: an oversized file ends up as `.old` with its content intact and the current file starts fresh. Verify: `cargo test log`.
- [x] 4.3 Keep writing when rotation fails (a `.old` that cannot be replaced), record `log_rotate_failed error=…` once per failure, and never drop a line. Unit test: make `<name>.old` a directory so the rename fails, assert the line still reached the current file and exactly one `log_rotate_failed` was recorded. Verify: `cargo test log`.
- [x] 4.4 Update the log section of `docs/poc/build.md` with the rotation behavior and the `.old` file. Verify: the documented file names match what a probe run leaves on disk.

## 5. Measure the resource budgets

- [x] 5.1 Add the `Win32_System_ProcessStatus` feature to `Cargo.toml`. Verify: `cargo build --target x86_64-pc-windows-gnu` succeeds without a new crate in `Cargo.lock`.
- [x] 5.2 Add probe helpers `fn gui_resources(handle) -> (u32, u32)` (`GetGuiResources` for `GR_GDIOBJECTS` and `GR_USEROBJECTS`), `fn working_set(handle) -> usize` (`GetProcessMemoryInfo`) and `fn processor_time(handle) -> u64` (`GetProcessTimes` kernel plus user). Verify: `cargo clippy --all-targets -- -D warnings` clean on both targets.
- [x] 5.3 Add check `gui-resources-stable`: ten show/hide cycles with a session each, assert the GDI and USER deltas are at most 4 each, and print the measured values in the detail. Verify: reported `pass` in a release probe run.
- [x] 5.4 Add check `working-set-stable`: compare the working set after the third cycle with the working set after the tenth, assert growth is at most 4 MiB. Verify: reported `pass` in a release probe run.
- [x] 5.5 Add check `idle-cpu-negligible`: with the overlay hidden, sample `processor_time`, wait 3 s, assert the delta is under 50 ms. Verify: reported `pass` in both debug and release runs.

## 6. Check the input boundaries and record the phase

- [x] 6.1 Add check `click-on-work-area-edge-counted-once`: while capturing, post a click at the last client pixel and assert exactly one `hit`/`miss` line carries those coordinates. Verify: reported `pass` in a probe run.
- [x] 6.2 Add check `click-outside-work-area-not-ours`: while capturing, `WindowFromPoint` one pixel outside the occupied work area must not return the overlay. Verify: reported `pass` in a probe run.
- [x] 6.3 Add a new section to `docs/poc/windows-11-acceptance-record.md` with the measured resource numbers, the containment evidence and the boundary checks, and extend `docs/poc/visibility-focus-checklist.md` with a manual residency run (leave it resident for an hour; check the log stays inside its budget and Task Manager shows no CPU). Verify: both documents name the new checks and the recorded values.
- [x] 6.4 Run the full probe in debug and release, record `probe summary passed=… failed=0` and the measured GDI/USER/working-set/CPU numbers in `tasks.md` evidence, then tick every task. Verify: `openspec validate runtime-resilience --strict` passes with all boxes ticked.
- [x] 6.5 Commit, push, and confirm both CI jobs are green. Verify: `gh run view <id>` reports success for `logic` and `windows x64 build`.

## Evidence

- `cargo test` — 106 passed, including 6 in `resilience` and 5 in `log`
  (rotation, stale `.old` replaced, oversized log on startup, failed rotation
  keeps writing, a single line does not rotate).
- `cargo clippy --all-targets -- -D warnings` — clean on the host and on
  `x86_64-pc-windows-gnu`.
- Debug probe run: `probe summary passed=76 failed=0` (exit 0).
- Release probe run: `probe summary passed=76 failed=0` (exit 0).
- Containment: `wnd_proc_panic location=src/win/overlay.rs:855:9 message=panic
  test requested by AIM_ANYWHERE_ALLOW_PANIC_TEST`, then
  `session_end=reason=panic paint_cleared=true shortcut_after_panic=true`, with
  `window_alive=true`. The inert variant reported `message_id=49758
  panic_lines=0 window_alive=true`.
- Resources (debug / release): GDI `10->10 (+0)` / `6->6 (+0)`, USER
  `5->5 (+0)` / `5->5 (+0)` over ten cycles; working set `65208 -> 65384 KiB
  (+176 KiB)` / `59744 -> 59756 KiB (+12 KiB)` between cycle 3 and cycle 10;
  `processor time grew 0 ms over 3 s hidden` in both runs.
- Boundaries: `click-on-work-area-edge-counted-once` reported
  `edge=(3639, 1245) lines=1 (was 0)` on the secondary monitor, and
  `click-outside-work-area-not-ours` reported
  `WindowFromPoint(3640, -526)=983286 overlay=1901740`.
- Log rotation on the machine: a 1,200,000-byte `rot.log` became `rot.log.old`
  (1,200,000 bytes) and a fresh `rot.log` started with `t=1 start pid=…`.
- CI: run 47297420257 — `logic (linux, no OS APIs)` success,
  `windows x64 build` success.
- Hook lifetime: `foreground_watch_installed` at `t=72`, and
  `hotkeys_unregistered tray_removed=1 foreground_watch_removed=1` followed by
  `foreground_watch_removed` and `process_exit` at the end of the run.

## Workflow follow-up

- Archive this change with `openspec archive runtime-resilience --yes` once 6.5 is green, then commit and push the archive.
- The release-preparation phase (settings surface, data export, installer and uninstall, user documentation) is the next change after this one.
