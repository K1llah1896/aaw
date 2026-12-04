# Proposal

## Why

The application now stays resident, but every failure it can suffer is still
terminal or silent. A panic inside the window procedure aborts the process: the
blur bug during tray-residency development did exactly that, and the app died
mid-session with no record of the session. If the foreground watch cannot be
installed, the overlay keeps intercepting clicks with nothing telling the user
that the pause protection is gone. The event log is only trimmed at startup, so
a resident instance that runs for weeks grows without bound. None of these are
visible in a short test run, which is why the stability phase has to measure
them instead of waiting for a user to report them.

## What Changes

- Contain an unwinding panic in the window procedure: log it, keep answering
  messages, and keep the state lock usable after a panic unwound while held.
- Report a failed foreground watch at startup instead of silently running
  without pause-on-focus-loss; release the hook at exit.
- Rotate the event log while the process runs, keeping one previous file, and
  stop truncating the log at startup so the previous run survives in `.old`.
- Publish measured resource budgets and prove them in the probe: GDI and USER
  object counts across repeated show/hide cycles, working set after a session,
  and processor time while hidden and idle.
- Add probe coverage for the input boundaries the stability phase names: a click
  on the outermost work-area pixel is accounted exactly once, a click one pixel
  outside it is not accounted at all, and a click is never counted twice.

## Capabilities

### New Capabilities

- `runtime-resilience`: how a resident run contains its own failures, reports a
  degraded safety net, keeps its diagnostics bounded, and stays within measured
  resource budgets.

### Modified Capabilities

<!-- None: attempt accounting and pointer routing are unchanged. The boundary
     checks are evidence for behavior the specs already require. -->

## Impact

- `src/win/overlay.rs`: window procedure wrapping, panic and poison handling,
  foreground hook lifecycle.
- `src/win/log.rs`: write-path rotation instead of startup-only truncation.
- New `src/resilience.rs`: platform-neutral lock/guard helpers, unit tested.
- `src/bin/poc_verify.rs`: resource and boundary checks.
- `Cargo.toml`: `Win32_System_ProcessStatus` feature for working-set measurement.
- `docs/poc/build.md`, `docs/config.md`, `docs/poc/windows-11-acceptance-record.md`,
  `docs/poc/visibility-focus-checklist.md`.
- No behavior change to training, scoring, persistence, display selection or
  pointer routing.
