# Design

## Context

See `proposal.md` — Why. Current state that matters here:

- `src/win/overlay.rs:740` `wnd_proc` runs an unlocked preamble (`WM_CLOSE`,
  `WM_DESTROY`, `WM_DISPLAYCHANGE`, `WM_DPICHANGED`, `WM_HOTKEY`), then takes
  `APP: OnceLock<Mutex<App>>` with `try_lock()` and handles `WM_NCHITTEST` and
  `WM_LBUTTONDOWN`.
- `src/win/overlay.rs:423` `install_panic_hook` records `panic: …` and nothing
  else. The process profile does not set `panic = "abort"`, so panics unwind —
  but they unwind out of an `extern "system"` frame, which the compiler turns
  into an abort. The blur underflow during tray-residency did exactly this and
  the run died with `panic in a function that cannot unwind`.
- `src/win/overlay.rs:606` `watch_foreground()` logs
  `foreground_watch_failed` and returns; the `HWINEVENTHOOK` is dropped on the
  floor and never released.
- `src/win/log.rs:70` `open_for_startup` truncates an oversized log once, at
  start; `event()` never looks at size again.
- `src/win/tray.rs` has its own small window procedure with no guard either.

## Goals / Non-Goals

**Goals**

- A contained failure never leaves the state lock unusable, because a poisoned
  lock would be worse than the crash: every later event would silently no-op.
- Prove the resource and idle-CPU budgets on real hardware, not by inspection.
- Keep the proof cheap enough to run in the existing probe run.

**Non-Goals**

- Recovering from failures that cannot unwind (stack overflow, abort profiles,
  failure inside a drop during unwind). Those still end the process; the panic
  hook keeps recording them.
- Restarting the process, watching it from outside, or adding an autostart /
  crash-loop guard.
- Changing any training, scoring, persistence, display or routing behavior.

## Decisions

### 1. Guard the window procedures, recover a poisoned state lock

New `src/resilience.rs` holds two platform-neutral helpers:

```rust
pub fn guarded<F: FnOnce() -> LRESULT>(fallback: impl FnOnce() -> LRESULT, body: F) -> LRESULT
pub fn with_lock<T, R>(mutex: &Mutex<T>, body: impl FnOnce(&mut T) -> R) -> Option<R>
```

`guarded` is `catch_unwind(AssertUnwindSafe(body))`; on `Err` it records
`wnd_proc_panic location={} message={}` and calls the caller's fallback so the
window still gets a valid `LRESULT`. Both `overlay::wnd_proc` and
`tray::wnd_proc` route their body through it.

`with_lock` is `mutex.lock().unwrap_or_else(PoisonError::into_inner)`. Every
`if let Ok(mut app) = app.lock()` in the overlay becomes `with_lock(&app, …)`.
Rationale: a panic that unwound while the guard was held poisons the mutex; with
the current `if let Ok` pattern the app would then ignore every hotkey, click
and tray command forever, which is a worse outcome than the crash the panic
caused. Recovering the inner value is safe here because every mutation is a
short critical section over plain state, and the next step repairs it anyway.

After a contained failure the overlay also ends the session and hides itself
(`wnd_proc_panic` then `session_end … reason=panic`), so a half-updated geometry
is never drawn and never stored as if it were a normal session.

*Alternatives considered.* An `extern "system"` wrapper that cannot unwind at
all (a second frame that only calls `guarded`) is what this amounts to; keeping
the guard inside the procedure is simpler and still leaves `DefWindowProc`
reachable. Catching at the message loop instead would lose the message that
failed and could not return a meaningful `LRESULT`.

### 2. Make containment provable end to end with an env-gated test message

Unit tests cannot reproduce the abort boundary, so the probe gets a way to raise
a real panic inside the real window procedure: `run()` registers the private
message name `aim-anywhere.panic-test` with `RegisterWindowMessageW`, and the
procedure panics on it only when `AIM_ANYWHERE_ALLOW_PANIC_TEST=1` is set. The
probe posts the message, then asserts the process is alive, the log holds
`wnd_proc_panic`, `session_end … reason=panic`, and a following hotkey still
toggles visibility.

*Alternatives considered.* A `--panic-test` flag (another way to misconfigure a
production binary), a debug-only `cfg(debug_assertions)` hook (the release run
is the interesting one), or unit tests alone (they cannot show that the process
survives). The env gate is the smallest switch that keeps the hook inert for
every normal run.

### 3. Report a missing foreground watch, release it at exit

`watch_foreground()` returns `Option<HWINEVENTHOOK>`; the handle is stored in a
`static FOREGROUND_HOOK: Mutex<Option<HWINEVENTHOOK>>`. On failure the overlay
logs `foreground_watch_failed`, calls `notify_user` saying that
pause-on-focus-loss is unavailable and that the shortcut must be used instead,
and keeps running: the shortcuts and the tray still work, whereas refusing to
start would leave the user with no trainer at all. `finalize()` (and the
`WM_DESTROY` path) calls `UnhookWinEvent` once and logs
`foreground_watch_removed`.

*Alternatives considered.* Failing startup (harsh: the app is still usable and
the user can hide it by hand), or falling back to a timer poll (adds the very
periodic work the idle-CPU requirement forbids).

### 4. Rotate the log on the write path, keep one previous file

`EventLog` gains `file: Option<File>`, `written: u64` and `limit: u64`
(`with_limit` for tests, default `MAX_LOG_BYTES` = 1 MiB). `event()` adds the
formatted length to `written`; when it passes `limit` it closes the handle
(`self.file = None`), removes a stale `<name>.old`, renames the current file to
`<name>.old`, reopens in append mode, and records `log_rotated bytes=… limit=…`.
The triggering line is written to the new file, so nothing is lost. If any step
fails, writing continues into the existing handle, `last_error` is set and
`log_rotate_failed error=…` is recorded once per failure (guarded by a flag so a
held file cannot spam the log).

`open_for_startup` now rotates instead of truncating, so the previous run
survives as `.old`; the probe's own `EventLog::create` still truncates because a
probe run wants a clean file.

*Alternatives considered.* Truncating on the write path (loses the evidence that
explains the failure), a background rotation thread (new thread, new lock, for a
rare event), a size check every N writes (a single 1 MiB line could overshoot;
costing one `len()` per write is not measurable at these volumes).

### 5. Measure the budgets with OS counters from the probe

The probe already owns the child process handle, so no extra plumbing:

- `GetGuiResources(handle, GR_GDIOBJECTS | GR_USEROBJECTS)` before the cycle
  loop and after ten show/hide cycles with a session each; assert each delta is
  at most 4. One leaked surface would show up as a GDI count of 2+ per cycle.
- `GetProcessMemoryInfo` → `WorkingSetSize` right after the third cycle and
  right after the tenth; assert the later value is not more than 4 MiB above the
  earlier one, which distinguishes a leak from allocator noise.
- `GetProcessTimes` kernel + user before and after 3 s of hidden idleness; assert
  the delta stays under 50 ms (a 1 ms tick from anything periodic would exceed
  it).

`Cargo.toml` gains `Win32_System_ProcessStatus` for `GetProcessMemoryInfo`; the
other two live in features already enabled (`Win32_System_Threading`).

Thresholds are stated as tolerances rather than exact values because the counts
are sampled while the process is running; they are loose enough for a loaded CI
machine and still catch a per-cycle leak.

### 6. Boundary clicks are checked where Windows routes them

`WM_LBUTTONDOWN` posted directly bypasses hit testing, so the "outside" case
cannot be proven by posting a click: the honest check is that
`WindowFromPoint` one pixel outside the work area does not return the overlay
while it is capturing, plus that a click posted at the last client pixel is
recorded exactly once (`count_occurrences` of `hit `/`miss ` lines with those
coordinates is 1). Both are cheap additions to the existing probe flow.

## Risks / Trade-offs

- [Containment cannot catch aborts] → the panic hook still records them; the
  requirement is worded for unwinding failures only, and `docs/poc/build.md`
  states the boundary.
- [Recovering a poisoned lock may read torn state] → after recovery the session
  is ended and the overlay hidden before anything else runs.
- [The panic test message ships in production code] → inert without the env
  variable, registered by name so no other process can guess the id, and covered
  by the probe plus a unit test on the guard helpers.
- [Rotation races another writer of the same file] → the probe and the overlay
  never share a log file in the same run except in the PoC's single-process
  design; a rename failure only costs a rotation, never a line.
- [Resource thresholds are machine dependent] → tolerances, and the probe prints
  the measured values so a failure names the numbers.
- [Idle CPU sampling can be too short to notice a slow timer] → 3 s is longer
  than any timer the app could reasonably use; a 1 s poll would already fail.

## Migration Plan

No persisted data changes, no config keys change, no schema bump. Deploying is a
straight replacement build. Rolling back is reverting the commit; a `.old` log
left behind is ignored by older versions, which only ever touch the current file.

## Open Questions

- Whether the periodic resource counters should be written to the log during
  normal runs (useful for user bug reports, costs two lines a session) — can be
  decided when the release phase adds the settings surface.
