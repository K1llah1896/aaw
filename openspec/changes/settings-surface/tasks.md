# Tasks

## 1. Form model (platform neutral)

- [ ] 1.1 Add `src/settings_form.rs` with `ProfileDraft` (name plus one `String` per sensitivity parameter), `SettingsForm { blur, active, profiles }`, `from_settings`, and `draft_of`; verify `cargo test settings_form` shows a round trip of a two-profile `Settings` through `from_settings`/"parse` preserving names, values, the active name and the blur flag.
- [ ] 1.2 Implement `parse` → `Result<Settings, FormProblem>` with empty-means-absent, non-numeric and non-positive refusals, trimmed names, and `DuplicateName` for a repeated name; verify unit tests cover each `FormProblem` kind plus a successful mixed profile (DPI/sensitivity/yaw) and a cm/360-only profile.
- [ ] 1.3 Implement `patch(document: &mut serde_json::Value, settings: &Settings)` that rewrites `overlay.blur`, `sensitivity.active` and `sensitivity.profiles` in place; verify unit tests show a removed profile disappears, an omitted field's key is removed, and an unknown root key and an unknown key inside a profile both survive.
- [ ] 1.4 Add a `describe`/`message` helper that renders a `FormProblem` as one Chinese sentence naming the profile and the field, and a stable event string for the log; verify a unit test pins both strings for one problem of each kind.

## 2. Configuration write path

- [ ] 2.1 Extend `settings::save` to write the sensitivity section from `Settings` through `settings_form::patch`, keeping the temporary-file rename; verify `cargo test settings` covers blur-only saves (unchanged behaviour), a save with profiles, a save with no active profile, and a save that removes a profile.
- [ ] 2.2 Verify with a unit test that a save which removes a profile leaves the other profiles' unknown keys untouched, and that a `config.json` written this way loads back to the same `Settings` through `settings::load`.
- [ ] 2.3 Document the write rules in `docs/config.md` (which sections the application rewrites, what happens to keys it does not know, what a refused save does) and verify every documented rule appears in a unit test by name.

## 3. Settings window

- [ ] 3.1 Add `src/win/settings.rs`: `WNDCLASS` `AimAnywhereSettings`, `static SETTINGS_HWND: AtomicIsize`, and `pub fn show(settings: &Settings)` that re-opens the existing window or creates it, raises and activates it, mirroring `src/win/history.rs`; verify a second `show` keeps one window.
- [ ] 3.2 Lay out the controls — profile `LISTBOX`, name `EDIT`, six parameter `EDIT`s, blur `AUTOCHECKBOX`, buttons 新建/删除/保存/关闭, one error `STATIC` — and fill them from `SettingsForm` in `fill`/`fill_fields`; verify by reading each control's text back with `WM_GETTEXT` in the probe.
- [ ] 3.3 Handle selection change, 新建, 删除 and 保存 in `WM_COMMAND`, keeping edits in the form model before switching profiles so a selection change does not lose typed text; verify a unit-free check in the probe: edit a field, switch profile and back, the text is still there.
- [ ] 3.4 On 保存: parse, and on success `settings::save` then `overlay::apply_settings`; on a `FormProblem` show the message in the `STATIC`, keep the window open, and write nothing; verify the probe sees the refusal message and an unchanged `config.json`.
- [ ] 3.5 Handle `WM_CLOSE`/`WM_DESTROY` by clearing the static handle and writing nothing, and route the procedure through `resilience::guarded` with `report_proc_panic("settings_proc", …)`; verify closing and reopening the window twice leaves the file byte-identical.

## 4. Wiring into the overlay and tray

- [ ] 4.1 Add `Command::OpenSettings` to `src/win/overlay.rs` and call it from `handle_command` without holding the state lock, logging `settings_shown`/`settings_window_failed`; verify the tray entry opens the window and that the log records it.
- [ ] 4.2 Add `MENU_SETTINGS` to `src/win/tray.rs` between the blur entry and the history entry, keeping the separators consistent, and map it in `command_from_menu_id`; verify the menu still shows every entry in order by reading `menu_state` and the log.
- [ ] 4.3 Add `pub fn apply_settings(settings: &Settings)` to the overlay: assign blur, re-resolve `scale`/`profile_name`, and when the effective scale changed while capturing, record the session with `reason=settings` and start a new one carrying the pause state, mirroring `retarget`; verify with the probe that a scale change ends and stores the session and the next `session_start` reports the new `effective_pixels_per_degree`.
- [ ] 4.4 Log `settings_applied blur=… active=… profiles=… pixels_per_degree=… effective_pixels_per_degree=…` on every applied change and extend the `session_end` reason list to include `settings`; verify each line appears in a probe run.

## 5. Probe evidence

- [ ] 5.1 Add a `run_settings` section to `src/bin/poc_verify.rs` that waits for the window, reads the blur control and the profile list from the log/window, and checks `settings-window-shows-stored-values`; verify the check passes against a seeded `config.json` with two profiles.
- [ ] 5.2 Check `settings-save-writes-file` and `settings-save-applies-blur` by toggling the checkbox, pressing 保存 with `WM_COMMAND`/`BN_CLICKED`, and re-reading `config.json` plus the `settings_applied` line.
- [ ] 5.3 Check `settings-refuses-unusable-value` (type `abc`, save, expect the message in the `STATIC`, the file byte-identical, and no `settings_written` line) and `settings-refuses-empty-name`.
- [ ] 5.4 Check `settings-scale-change-restarts-session` (active profile edited to a different sensitivity while capturing, expect `session_end … reason=settings`, a stored row, and a new `session_start` with a different `effective_pixels_per_degree`) and `settings-keeps-session-when-scale-unchanged` (blur-only save).
- [ ] 5.5 Check `settings-add-and-delete-profile` (add a profile, save, confirm it is in the file; delete it, save, confirm it is gone), `settings-close-discards-edits` (edit, `WM_CLOSE`, file unchanged), and `settings-window-reused` (two opens, one window).
- [ ] 5.6 Run the whole probe in debug and release on the acceptance machine and record `probe summary passed=… failed=0` for both, plus the new checks' details, in `docs/poc/windows-11-acceptance-record.md`.

## 6. Documentation

- [ ] 6.1 Update `docs/poc/build.md`: the tray menu table gains 设置…, the log line table gains `settings_shown`, `settings_applied`, `settings_save_refused`, `settings_window_failed`, and the probe section names the new settings checks and how they are driven.
- [ ] 6.2 Update `docs/poc/visibility-focus-checklist.md`: a new section for the settings window — open it, confirm stored values, edit and close (file unchanged), save a change (blur, active profile), refuse a bad value, delete a profile, and confirm a running session is ended and recorded when the scale changes.
- [ ] 6.3 Update `docs/config.md` and `README.md` only where they describe what the user can change: the settings window is now the supported way, the file stays hand-editable. Verify no documented key is missing from a unit test and that neither file claims an unbuilt capability.

## Workflow follow-up

- Tick the last task with the CI run id, then archive the change and validate the main specs.
- Push the archive commit so `main` matches the archived state.
