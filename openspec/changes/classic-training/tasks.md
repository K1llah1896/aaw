# Tasks

## 1. Local settings file

- [x] 1.1 Add a settings module that reads the JSON configuration with built-in defaults, and add unit tests for a missing file, an unusable value, and a valid value; verify `cargo test` covers all three cases on Linux.
- [x] 1.2 Document the configuration path (`%LOCALAPPDATA%\aim-anywhere\config.json`), the `overlay.blur` key, and its default in `docs/config.md`; verify every documented key exists in the parser and every default matches its test.

## 2. Capture-state pointer contract

- [x] 2.1 Change `WM_NCHITTEST` in `src/win/overlay.rs` to answer from the capture predicate alone instead of also requiring a target hit; verify the probe reports a click in a gap between targets as received by the overlay.
- [x] 2.2 Migrate the three probe checks that encode the replaced contract (`overlay-hittest-gap-is-transparent`, `overlay-windowfrompoint-gap-below-overlay`, `overlay-falls-through-gap-click`) into capture-era checks, and keep `paused-overlay-hittest-is-transparent` and `hidden-overlay-hittest-is-transparent`; verify `poc-verify.exe --log` exits clean with every capture and pass-through check passing.
- [x] 2.3 Update the README statements that describe target-only pass-through (`README.md:15`, `README.md:37`) to describe capture-state routing; verify no remaining README sentence claims that non-target areas pass clicks through during a session.

## 3. Backdrop blur

- [x] 3.1 Implement the screen snapshot and three-pass box blur over it; verify the probe shows non-transparent backdrop pixels outside the target circles while capturing.
- [x] 3.2 Take the snapshot on entry to capturing (hidden to capturing and paused to capturing) and present no backdrop while paused or hidden; verify the probe shows only target pixels while paused and a cleared surface while hidden.
- [x] 3.3 Honour `overlay.blur = false` from the settings file; verify a probe run with that setting shows only target pixels while capturing.
- [x] 3.4 Measure snapshot-plus-blur latency on the acceptance machine and record the number, applying the design's paint-first fallback if it exceeds one comfortable frame; verify the acceptance record states the measured value and which path is in use.

## 4. Session engine

- [x] 4.1 Add the mode descriptor with `AttemptAccounting::Pointer { record_misses }` and `AttemptAccounting::None`, and instantiate Classic with misses recorded; verify unit tests show Classic recording misses and a mode with no pointer attempts recording neither hits nor misses.
- [x] 4.2 Add the session state machine (start on show, end on hide, pause and resume) driven by a monotonic clock; verify unit tests show a paused session's duration excluding the paused period and a show during a paused-and-hidden session ending the old session and starting a new one.
- [x] 4.3 Add session metrics: hit count, miss count, `Option` accuracy, mean reaction time, capturing duration; verify unit tests cover the accuracy value, the undefined case when there are no attempts, and the per-target reaction interval.
- [x] 4.4 Add target placement inside the work area inset by the target radius, using a seedable in-crate generator with a bounded retry for minimum separation; verify unit tests show a stable sequence for a fixed seed, every position inside the work area, and the separation rule holding.

## 5. Overlay wiring

- [x] 5.1 Route overlay events into the session: showing starts it, hiding ends it, the pause shortcut freezes it, and a capturing click records a hit or a miss; verify the probe's log shows session start, end, hit, and miss events whose counts match the injected clicks.
- [x] 5.2 Replace the target at a new position after each hit; verify consecutive hits in the probe log report different coordinates.
- [x] 5.3 Pause automatically when the foreground window changes during a session; verify the probe shows a foreground change producing a paused session followed by a click reaching the window below.

## 6. Overlay HUD

- [x] 6.1 Draw the HUD on the overlay surface with hit count, accuracy, elapsed capturing duration, and paused indication; verify the probe shows HUD pixels drawn outside the target and the live values matching the log.

## 7. Result persistence

- [x] 7.1 Add `rusqlite` with the bundled feature, create the session table with a recorded schema version, and add an insert path; verify a unit test writes to a temporary database and reads the row back on Linux CI.
- [x] 7.2 Store a finalized session and discard one with no hits and no misses; verify unit tests show the kept session present in the database and the empty session absent.
- [x] 7.3 Make a settings or database failure produce a diagnosable event instead of a blocking stop; verify a unit test with an unusable database path still completes the session and records the failure.
- [x] 7.4 Document the database location and the stored session columns in `docs/config.md`; verify the documented columns match the schema created by the store module.

## 8. Integration acceptance

- [x] 8.1 Run the full probe on the Windows 11 x64 acceptance machine with the accepted configuration; verify it reports `passed=` with `failed=0` and the log contains a complete session with hits, misses, and a stored result.
- [x] 8.2 Add a `classic-training` section to `docs/poc/windows-11-acceptance-record.md` with the capture, backdrop, timing, and persistence evidence, and mark the target-only pass-through conclusions as superseded by this change; verify the record states both the superseded status and the new measured values.
- [x] 8.3 Push the change and confirm both CI jobs pass; verify the Linux logic job and the Windows x64 build job report success on the pushed commit.

## Workflow follow-up

- Archive this change and sync the `desktop-overlay` delta into the main spec.
- Plan the next change (`tray-residency`) once sessions no longer need a console-launched foreground process.
