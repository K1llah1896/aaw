# Design

## Context

See `proposal.md` for motivation and scope. The capability contracts are in `specs/classic-training/spec.md`, `specs/local-persistence/spec.md`, and the `desktop-overlay` delta.

The repository after `windows-overlay-poc` contains ~2500 lines of Rust and no session concept:

- `src/win/overlay.rs` owns the window, the DIB surface, and the window procedure. Rendering is pure CPU: `struct Surface` (line 474) wraps a `CreateDIBSection` buffer, `fn canvas(&mut self) -> &mut [u32]` (line 533) hands out the pixels, `fn present` (line 537) pushes them with one `UpdateLayeredWindow(ULW_ALPHA)` call, `fn draw_target` (line 583) fills a circle, and `fn blend_over` (line 628) composites. Direct2D from the README's stack list is not used anywhere yet.
- `src/win/overlay.rs:326` answers `WM_NCHITTEST` with `app.state.accepts_input() && app.layout.hit_test(x, y).is_some()` deciding `HTCLIENT` versus `HTTRANSPARENT`. `WS_EX_TRANSPARENT` is never set (line 176).
- `src/win/overlay.rs:347` already logs `click_ignored` with coordinates for clicks that do not land on a target. That branch is unreachable in practice today, because non-target clicks never reach the overlay.
- `src/state.rs:31` already defines the predicate this change needs: `accepts_input()` returns `self.visible && !self.paused`.
- `src/geometry.rs` (202 lines) and `src/state.rs` (117 lines) are platform-neutral and unit-tested on Linux CI; `src/bin/poc_verify.rs` (1296 lines) is the Windows acceptance probe with 31 checks whose names and log lines form the evidence trail.
- There is no persistence, no configuration file, and no RNG. `hits` is a bare counter on the window state, and the shortcuts are hardcoded in `src/hotkeys.rs` (`SHOW_HIDE_VK = 0x41`, `PAUSE_VK = 0x50`).

## Goals / Non-Goals

**Goals:**
- One predicate decides everything state-dependent: who gets the pointer, whether the backdrop is drawn, whether the timer runs.
- All session logic (accounting, timing, metrics, placement) lives in platform-neutral modules that unit-test on Linux CI, so Windows evidence is only needed for the window behavior that genuinely requires a desktop.
- Backdrop blur with no new third-party dependency and no new rendering framework.
- Keep the acceptance probe honest: every check that encodes the replaced contract is migrated in the same change, not left to rot.

**Non-Goals:**
- Real-time backdrop blur, per-frame screen capture, or any capture path with a steady frame budget.
- Direct2D migration. The CPU surface is sufficient at this size and keeps the diff reviewable.
- Multi-monitor, per-monitor DPI, tray integration, and a settings UI. All remain out of scope per the proposal.
- Additional modes. Only the mode seam and the Classic instance are built.

## Decisions

### Reuse `accepts_input()` as the single capture predicate

`src/state.rs:31` already returns `visible && !paused`. Every state-dependent decision should read it and nothing else: `WM_NCHITTEST`, backdrop presence, and timer accumulation. Add no second predicate with a different definition, because two definitions that drift is exactly how "paused but still eating clicks" bugs happen.

```
                     accepts_input()
                    /       |        \
            WM_NCHITTEST   backdrop   session clock
          HTCLIENT / HTTRANSPARENT
```

**Alternative considered:** a separate `capturing()` that also requires a session to be running. Rejected: with "showing the overlay starts a session", a running session is implied by visibility, so the extra flag would only add a state that can disagree with the timer.

### Flip `WM_NCHITTEST` instead of toggling `WS_EX_TRANSPARENT`

The change to pointer routing is one expression: drop the `hit_test` conjunct so the predicate alone decides. The target geometry stays in `WM_LBUTTONDOWN`, where `src/win/overlay.rs:338` already distinguishes a hit from a non-hit and where `click_ignored` (line 347) becomes the miss record's origin.

**Alternative considered:** set or clear `WS_EX_TRANSPARENT` when toggling pause. Rejected because it needs a style re-application on every transition, interacts badly with layered windows and repainting, and still cannot express the hidden case. `WM_NCHITTEST` is already the mechanism, so keeping the decision in one place is cheaper and easier to verify.

### Snapshot the desktop and blur it in-process

No Windows API blurs the windows beneath an arbitrary layered window:

| Approach | Blurs the application below? | Fits this overlay? |
| --- | --- | --- |
| `DwmEnableBlurBehindWindow` | No. Since Windows 8 it only marks a transparent region | Fits, but does nothing |
| `SetWindowCompositionAttribute` + `ACCENT_ENABLE_BLURBEHIND` | Partly, undocumented | Poor fit: unreliable on per-pixel-alpha layered windows |
| `DWMWA_SYSTEMBACKDROP_TYPE` (Windows 11 22H2+) | No. It samples the desktop wallpaper | Conflicts with `UpdateLayeredWindow` |
| Screen snapshot, blur, repaint | Yes, as a snapshot | Full fit: it is only our own pixels |

So the backdrop is: `BitBlt` the screen DC into a second DIB section, run a three-pass separable box blur over it (the standard Gaussian approximation), and composite the result into the canvas at the configured opacity before `draw_target` paints on top.

**Alternative considered:** a real-time backdrop refreshed every N milliseconds. Rejected per the accepted decision: it turns a one-shot cost into a continuous CPU load on 2.6M pixels at this display size and needs frame pacing inside the render path, for an effect the user is not looking at while aiming.

### Snapshot on entry to capturing, not per render

Take the snapshot on `hidden -> capturing` and on `paused -> capturing`, before `present` is called so the first painted frame already has its backdrop. Within a session the backdrop is frozen. This bounds staleness to one session, and re-snapshotting on resume is what the pause contract implies: while paused the user is working in other windows, so any snapshot is stale by definition.

**Alternative considered:** debounce and re-snapshot on foreground changes during a session. Rejected together with the real-time option; if a session's foreground changes the session is being auto-paused anyway (see below), which triggers a fresh snapshot on resume.

### Keep session logic out of the window procedure

New platform-neutral modules own the state machine and the arithmetic: a session module for the state machine, timestamps, and metrics; a mode descriptor for accounting; a placement helper for target coordinates; a store module for SQLite; a settings module for the JSON file. `src/win/overlay.rs` keeps only translation: Win32 messages in, session events out, session state to pixels.

**Alternative considered:** keep counters on the window state as today. Rejected because accounting, accuracy, and duration arithmetic then need a Windows desktop to test, and CI would lose its only meaningful coverage.

### Declare attempt accounting per mode

A mode carries its accounting rule, and the session derives its records from that rule rather than hardcoding one:

```
Mode { name, accounting, target_radius, .. }
AttemptAccounting::Pointer { record_misses: bool }   <- Classic: record_misses = true
AttemptAccounting::None                              <- modes that do not use clicks
```

Accuracy is therefore `Option<f32>`: it exists only when `hits + misses > 0`. That keeps "no attempts" distinct from "zero accuracy" at the type level instead of relying on a sentinel value.

**Alternative considered:** a global `record_misses` setting. Rejected because the decision belongs to the mode's rules, and a user-tunable flag would make two sessions of the same mode incomparable.

### Deterministic placement with an in-crate generator

Target positions come from a small seedable generator implemented in-crate rather than a new dependency, so placement is reproducible in unit tests and the dependency list stays as the README describes. Uniform placement inside the work area inset by the target radius, with a bounded retry when a candidate lands too close to the previous position. If the retries are exhausted, the last candidate is used: a slightly repeated position is better than a stalled session.

**Alternative considered:** add `rand`. Rejected only because one PRNG algorithm of ~15 lines covers the requirement and keeps `cargo.audit` surface unchanged.

### Time from a monotonic clock, wall clock only for storage

Duration and reaction times use the monotonic clock; the stored session start is a UTC wall-clock timestamp for display only. Pausing stops a running stopwatch rather than recording a delta at the end, so a session left paused overnight cannot inflate its duration.

### Pause automatically when the foreground window changes during a session

While capturing, the overlay eats every click over the work area. If the user Alt-Tabs away, that is the worst possible moment to still be capturing. Observing foreground changes and transitioning to paused keeps the escape hatch real: the taskbar is outside the covered work area, `WS_EX_NOACTIVATE` leaves keyboard switching usable, and a lost foreground now also drops pointer capture.

**Alternative considered:** keep capturing until the user presses pause. Rejected as a lockout hazard: the project already has a recorded `RegisterHotKey` failure (`0x80070581`, shortcut taken by another process), and a hotkey that dies at runtime must not be the only way out.

### Persist with `rusqlite` bundled, settings in JSON

`rusqlite` with the `bundled` feature avoids depending on a system SQLite, which matters on the Windows CI runner. Settings stay a small JSON file: they are read at startup, are user-editable, and one file per concern is simpler than a table for a handful of keys. Neither the settings file nor the database is written when nothing changed, and a storage failure only produces a log event.

**Alternative considered:** put settings in SQLite too. Rejected: it makes a hand-editable preference require a database tool, and the README lists Serde/JSON for configuration explicitly.

## Risks / Trade-offs

- [Capturing state can trap the pointer] -> The backdrop covers the work area only, so the taskbar stays reachable; `WS_EX_NOACTIVATE` keeps keyboard switching; foreground changes auto-pause; a failed shortcut registration already aborts startup with a named error.
- [Backdrop staleness within a session] -> Accepted by decision; freshness is restored on every resume, and the paused state shows no backdrop at all.
- [Snapshot plus blur may exceed a comfortable show latency at 2560x1080] -> Measure on the acceptance machine before choosing; if it is slow, paint the session immediately and refresh the backdrop on the next render pass, then record the measured cost in the acceptance record.
- [Protected or hardware-overlay content can snapshot as black] -> Document it as a known limitation; a dark backdrop is not a correctness failure for training.
- [The probe currently asserts the contract being replaced] -> Migrate the affected checks inside this change; leaving them would make the acceptance record contradict the spec.
- [`rusqlite` bundled increases Windows CI build time] -> Accept it; the alternative is a system dependency on the runner.
- [Windows 10 remains untested] -> Do not claim Windows 10 support; the change does not alter that status.

## Migration Plan

This is a contract change with one internal consumer and no persisted data.

1. Land the spec delta, then the code that implements it, then the migrated probe checks in the same change so the contract, the behavior, and the evidence agree.
2. Annotate `docs/poc/windows-11-acceptance-record.md` to state that its pointer pass-through conclusions are superseded by this change, and update the README wording that describes target-only pointer interaction.
3. Rollback: revert the change and the previous `HTTRANSPARENT` routing returns. No data migration is needed either way, and no stored session exists before this change.

## Open Questions

- Default target radius and HUD placement are tuning values, adjustable without touching the contract.
- Whether mean reaction time should include the first target after a resume, or skip targets the user had no chance to see yet.
- Whether blur strength should be binary or a 0.0-1.0 preference, and which opacity value reads best against light and dark applications.
