# Proposal

## Why

The only preference the application can change on its own is the backdrop
blur, and sensitivity profiles can only be changed by hand-editing
`config.json`. That is the largest remaining gap for a user who is not a
developer: the sensitivity model is the product's differentiator, and right now
it is reachable only by writing JSON with the correct key names.

## What Changes

- Add a settings window, opened from the tray, that edits the preferences the
  configuration file holds: the backdrop blur, the active sensitivity profile,
  and every field of every profile.
- Let the window create a profile, rename one, delete one, and change the active
  selection, writing the result to `config.json` through the same
  read-merge-rename path the blur toggle already uses, so keys this build does
  not know about survive.
- Refuse to save input that is not a usable number, naming the profile and the
  field in the window instead of coercing a value; nothing reaches the file in
  that case.
- Apply a saved change to the running application: the blur takes effect on the
  next frame, and a session in progress ends and is recorded when the training
  scale it runs at changes.
- **BREAKING**: none for the file format and none for stored results; the
  configuration file keeps its shape and gains no required keys.

## Capabilities

### New Capabilities
- `settings-surface`: the window that edits preferences — which values it shows,
  what it admits as input, what it writes, and how a saved change reaches the
  running overlay.

### Modified Capabilities
- `local-persistence`: the requirement that a preference changed through the
  application is persisted now covers profiles and the active selection, not
  just the blur, and gains the rule that a refused save writes nothing.
- `tray-residency`: the tray menu gains the settings entry, so the requirement
  listing what the menu offers changes.

## Impact

- New platform-neutral `src/settings_form.rs` (form model, text parsing,
  validation, document merge) and new `src/win/settings.rs` (the window).
- `src/settings.rs`: `save` learns to write the sensitivity section.
- `src/win/overlay.rs`: a settings command, a scale re-resolution path and a new
  session end reason.
- `src/win/tray.rs`: one more menu entry and its id.
- `src/bin/poc_verify.rs`: a settings run driven through window messages.
- `docs/config.md`, `docs/poc/build.md`, the manual checklist and the acceptance
  record.
- No new dependencies, no schema change, no change to `README.md`.
