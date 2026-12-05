# Design

## Context

See proposal.md — Why. What shapes the approach:

- The window pattern already exists in `src/win/history.rs`: an ordinary opaque
  top-level `WNDCLASS`, native controls, a `static AtomicIsize` holding the one
  handle, re-open raising the existing window, a `guarded` window procedure, and
  an `activate` step that relies on the foreground subscriber to pause training.
- Preferences are already loaded by `src/settings.rs` (`load`, `from_json`,
  `save`) and already merged into `config.json` rather than rewritten from
  scratch, so unknown keys survive. `save` writes only `overlay.blur` today.
- `SensitivityProfile` is six `Option<f64>` fields; `resolve()` already reports
  `Missing`/`Unusable(Parameter)`. Nothing in the codebase clamps a value.
- The overlay holds `scale` (profile-level) and `profile_name`, resolves the
  effective scale through `scale.at_dpi(monitor.dpi)`, and `retarget` already
  implements "scale changed while capturing → record the session and start a new
  one, carrying the pause state".

## Goals / Non-Goals

**Goals:**
- One place where a non-developer can set every preference the file holds.
- Validation that names the profile and the field, and writes nothing when it
  refuses.
- Saving applies immediately, through the same code path a display change uses.
- The model, the parsing and the document merge are testable on Linux.

**Non-Goals:**
- Editing the database location, the log budget, or the hotkeys from the window;
  they stay file-and-build facts for this change.
- Numeric spinners, unit conversion, or sliders for the sensitivity fields: a
  text field plus a named refusal is enough to be correct, and a slider would
  invent bounds the product has not defined.
- A settings file format change. The file keeps its shape.

## Decisions

**The window is a thin shell over a platform-neutral form model.**
`src/settings_form.rs` owns `SettingsForm` (blur, active name, an ordered list of
`ProfileDraft { name: String, dpi: String, … }`), `from_settings`, `parse` →
`Result<Settings, FormProblem>`, and `patch` (the JSON merge). `src/win/settings.rs`
only moves text between controls and that model. Alternative rejected: parse in
the window procedure — it would put the only testable part behind `cfg(windows)`
and behind a message loop, exactly the mistake the log writer made before
`src/log.rs` became platform neutral.

**Fields are text, empty means absent, and refusal is per-field.**
A field holds the characters the user typed, so a half-typed `1.` is not a parse
error until save. At save, empty → `None`, and otherwise the value must parse and
be positive. `FormProblem { profile, parameter, kind }` with
`kind ∈ { NotANumber, NotPositive, EmptyName, DuplicateName }`, because the
window must say *which* rule was broken, not just "invalid". Alternative
rejected: clamping (a user who types `0` gets `1` silently — the sensitivity
model's whole point is that values are user-supplied data).

**`settings::save` rewrites the sections it manages and merges the rest.**
It already starts from the document on disk. It now also rewrites
`sensitivity.active` (omitting the key when no profile is active) and
`sensitivity.profiles`: keys absent from the model are deleted, each kept
profile's six known fields are set or removed, and any unknown key inside a
profile object is preserved. Alternative rejected: regenerate `config.json` from
`Settings` only — it would silently delete a newer build's keys, which the
local-persistence capability forbids.

**A saved change is applied in one step, mirroring `retarget`.**
`apply_settings` is called with the parsed settings after a successful save: blur
is assigned; `scale` and `profile_name` are re-resolved through
`sensitivity::active_scale()`; if the effective scale changed and a session is
capturing, the session is recorded with `reason=settings` and a new one starts
with the paused state carried over. One event, `settings_applied blur=… active=…
profiles=… pixels_per_degree=… effective_pixels_per_degree=…`, records the result,
and `profile_inactive` (already emitted by `active_scale`) explains a profile
that cannot resolve. Alternative rejected: restart-on-any-change — a rename of a
non-active profile would end a session for nothing.

**Two independent save triggers, one write path.**
The tray's blur toggle keeps working and keeps writing through `settings::save`
with `..Default::default()`; the window writes the whole model. Both share the
same atomic temporary-file rename, so there is one place where a half-written
file could appear.

**The probe drives the window through messages, not the mouse.**
`WM_SETTEXT`/`BM_SETCHECK`/`WM_COMMAND` with `BN_CLICKED` to the window, and
`WM_GETTEXT` to read values back. Rejected: synthesized pointer clicks — the
existing harness already has to work around a physical mouse and a package
manager that steals `Ctrl+Alt+Shift+A`.

## Risks / Trade-offs

- [A refactor of `save` could drop a key that only a newer build writes] → the
  merge is test-by-test explicit, one test per managed path, plus a test that an
  unknown key inside a profile and at the root survives a full save.
- [The window is the first editor with focusable text controls, so it takes
  keyboard focus and the overlay's foreground subscriber will pause training] →
  that is the existing, intended rule; the spec's "closing discards unsaved
  edits" makes losing focus harmless, and the record documents it.
- [Applying settings mid-session ends a training run] → only when the effective
  scale actually changed, the run is recorded rather than dropped, and the log
  names `reason=settings`.
- [A profile name with leading/trailing spaces could create two visually equal
  profiles] → names are trimmed on save and an empty result is refused.
- [`DuplicateName` cannot be caught by comparing text mid-edit] → decided at save
  only, so the user is not interrupted while renaming.

## Migration Plan

1. Land `src/settings_form.rs` with its tests; nothing else changes.
2. Extend `settings::save` and its tests; the tray toggle goes through it
   unchanged.
3. Add the window and the tray entry behind `Command::OpenSettings`; the
   application behaves as before until the entry is chosen.
4. Add the probe run and the documentation; CI stays green at each step.

Rollback: revert the change. No file format, database schema or stored value
changes, so an older build reads a file this build wrote.
