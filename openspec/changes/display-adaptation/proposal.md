# Proposal

## Why

The overlay only ever covers the primary monitor's work area
(`SystemParametersInfoW(SPI_GETWORKAREA)`), so on a multi-monitor desk the person
is pulled off the screen they are working on, and the training geometry ignores
the monitor's DPI, which changes what a degree of aim is worth in physical
pixels. Nothing rebuilds the window, the surfaces or the work area when a display
is added, removed, resized, rotated or rescaled while the application is
resident, so those events leave it painting stale geometry.

This is the multi-monitor and DPI part of the stability stage: the product claim
"train wherever you already work" is currently only true on one screen, and the
sensitivity work made the gap visible by giving the geometry a physical meaning.

## What Changes

- The overlay targets the monitor the user is working on: the monitor of the
  foreground window when the overlay is shown, falling back to the monitor under
  the cursor and then the primary monitor.
- The work area is read per monitor (`MonitorFromWindow` + `GetMonitorInfoW`),
  in physical pixels, including monitors placed at negative coordinates.
- Training geometry is corrected for the monitor's DPI, so a target of a given
  angular size keeps that size on a 150% or 200% monitor instead of shrinking in
  physical pixels.
- Display and DPI changes (`WM_DISPLAYCHANGE`, `WM_DPICHANGED`) are absorbed
  while the application is resident: the monitor list is re-read, the overlay is
  rebuilt for the monitor it now belongs to, and the event is logged.
- A retarget that changes the effective scale ends the running session and starts
  a fresh one, so a stored row never mixes two scales; a retarget that keeps the
  scale carries the running session to the new work area.
- Stored rows gain the monitor DPI, and the process's DPI-awareness result is
  logged instead of being discarded.
- The acceptance probe covers a second monitor and a synthetic display change;
  the manual checklist gains the mixed-DPI and monitor-layout steps.

## Capabilities

### New Capabilities

- `display-adaptation`: which monitor the overlay occupies, how its work area is
  derived for that monitor, how training geometry follows the monitor's DPI, and
  how display and DPI changes are absorbed at runtime.

### Modified Capabilities

- `classic-training`: the target is presented inside the work area of the
  monitor the overlay currently occupies, and a retarget either carries or ends
  the session depending on whether the effective scale changed.
- `sensitivity-model`: the training scale gains a monitor-DPI correction, and the
  reported scale distinguishes the profile-level value from the effective one.
- `local-persistence`: stored sessions record the monitor DPI alongside the
  effective scale, so a row trained on a scaled monitor stays interpretable.

## Impact

- `src/win/sys.rs`: monitor enumeration, per-monitor work area and DPI, DPI
  awareness result. `SPI_GETWORKAREA` is removed.
- `src/win/overlay.rs`: window creation takes a monitor, `App` can be retargeted
  (surfaces rebuilt, window repositioned, target re-placed, backdrop
  recaptured), `wnd_proc` handles `WM_DISPLAYCHANGE` and `WM_DPICHANGED` on the
  same lock-free prelude as `WM_HOTKEY`.
- New `src/display.rs`: monitor selection and DPI scaling as platform-neutral
  logic, unit-testable on Linux.
- `src/session.rs`, `src/placement.rs`: work area replacement and the
  DPI-corrected scale; session ending on a scale change.
- `src/store.rs`: schema version 3 with a nullable `monitor_dpi` column.
- `src/bin/poc_verify.rs`: second-monitor and display-change checks.
- `docs/poc/build.md`, `docs/config.md`, `docs/poc/windows-11-acceptance-record.md`,
  `docs/poc/visibility-focus-checklist.md`.
- No new dependency. No change to pointer handling, focus behaviour, hotkeys, the
  tray, or the storage format beyond one nullable column.
