# Tasks

## 1. Profile and conversions

- [x] 1.1 Add `src/sensitivity.rs` with `SensitivityProfile` (dpi, game_sensitivity, yaw, fov, optional cm_per_360, optional ads_multiplier) and `Scale` (pixels_per_degree, cm_per_360, reported FOV and scoped value); register it in `src/lib.rs`. Verify with `cargo build` and a unit test that a complete profile resolves.
- [x] 1.2 Implement `resolve` so cm/360° follows from DPI, sensitivity and yaw, a supplied cm/360° overrides the derivation, and `pixels_per_degree = 1 / (game_sensitivity * yaw)` independent of DPI. Verify with unit tests asserting each formula on a hand-computed profile (1600 DPI, sensitivity 1.0, yaw 0.022, FOV 106.26 → 26.0 cm/360°, 45.45 px/degree, the screen spanning 56.3°).
- [x] 1.3 Make every unusable parameter a named `ProfileProblem` (non-finite, zero, negative, missing) and return it instead of clamping. Verify with unit tests for zero yaw, negative DPI, zero sensitivity, NaN FOV, and a profile that supplies no cm/360° and omits yaw.
- [x] 1.4 Implement the ADS multiplier so it changes only the reported cm/360° of the scoped state and leaves the unscoped value and `pixels_per_degree` untouched. Verify with a unit test that trains the same layout with and without it.

## 2. Reading the profile from configuration

- [x] 2.1 Extend `src/settings.rs` with the `sensitivity` section (`active` plus a `profiles` map) and resolve the active profile at load, keeping `overlay.blur` working unchanged. Verify with unit tests for a file holding both sections, a file holding only `overlay`, and an absent file.
- [x] 2.2 Report every inactive-profile reason as `profile_inactive reason=<problem> parameter=<name>` and an active one as `profile_active name=… cm_per_360=… pixels_per_degree=… screen_degrees=…`. Verify with unit tests on the formatting function and one startup log line from a run with a profile configured.
- [x] 2.3 Document the new keys, the conversions, the "one count is one pixel assumes the default pointer speed" assumption, and a worked example in `docs/config.md`. Verify by following the documented example and seeing `profile_active` in the log with the documented numbers.

## 3. Scale-dependent layout and session

- [x] 3.1 Replace `Mode::target_radius` with `Mode::target_degrees` (Classic 0.6°) and add `DEFAULT_PIXELS_PER_DEGREE = 70.0` so the default scale still yields a 42 px radius. Verify with a unit test asserting the default radius is unchanged and `cargo test` still passes the existing geometry and placement tests.
- [x] 3.2 Convert degrees to pixels in `src/placement.rs` so both the radius and the minimum separation between successive targets follow the scale, clamping the radius to `[MIN_TARGET_RADIUS, work_area.height / 6]`. Verify with unit tests: a scaled profile enlarges both, the clamp binds on an extreme profile, and the target still lies inside the work area.
- [x] 3.3 Thread the resolved scale through `Session::new` so one session keeps one scale for its whole life, and expose it for the HUD and the stored row. Verify with a unit test that a session created with a scale reports that scale and that hit geometry still follows the scaled radius.
- [x] 3.4 Record `scale_limited reason=… pixels_per_degree=… radius=…` when a clamp binds, and carry the flag into the session result. Verify with a unit test on the flag plus one logged line from an extreme profile.

## 4. Overlay HUD and evidence

- [x] 4.1 Add the HUD's cm/360° line (present only when a profile is active, absent otherwise) and confirm the hits+accuracy hash still covers only those two lines. Verify with unit tests on the HUD value list and on the hash ignoring the new line.
- [x] 4.2 Log `session_start … profile=… cm_per_360=… pixels_per_degree=… target_degrees=…` and the per-target `target … r=…` reflecting the scaled radius. Verify by comparing two logged runs, one with a profile and one without, and checking the radii differ.

## 5. Stored scale and schema migration

- [x] 5.1 Add the nullable `sensitivity_scale` column and move `SCHEMA_VERSION` to 2 behind a `PRAGMA user_version` guard that treats an already-present column as migrated. Verify with a unit test that opens a version-1 database with rows, migrates it, and reads the old rows back with an undefined scale and no lost data.
- [x] 5.2 Write the session's scale into each stored row and keep the empty-session skip unchanged. Verify with a unit test asserting the stored row's scale equals the session's scale, plus an insert with no profile recording the default scale.
- [x] 5.3 Handle a database whose `user_version` is higher than the build supports by logging `store_version_unsupported found=… supported=…` and keeping training usable without writing. Verify with a unit test that bumps `user_version` past the supported value and asserts the reported error and untouched file.
- [x] 5.4 Document the new column, the migration and what a `NULL` scale means in `docs/config.md`. Verify by reading the section against the migration test's expectations.

## 6. Probe and acceptance evidence

- [x] 6.1 Add a probe check that a profile in `config.json` changes the logged target radius and the HUD, and a second check that removing the profile restores the default geometry. Verify with `poc-verify --log …` reporting `passed` for both and no failure in the existing checks.
- [x] 6.2 Add a probe check that the stored row carries the session's scale, using a temporary data directory. Verify by querying the temporary `sessions.db` in the check and reporting the value in its detail.
- [x] 6.3 Run the probe on the Windows machine in debug and release with and without a profile, and record the numbers (radius, px/degree, cm/360°, stored row) in `docs/poc/windows-11-acceptance-record.md` under a new sensitivity section. Verify the record quotes the observed values, not the intended ones.
  - Recorded: `61/61` in debug and release; profile `radius=63 px_per_degree=104.99`, default `radius=42 px_per_degree=70.00`, `cm360_hash` identical across both builds and stable over four runs; stored row `sensitivity_scale=Some(104.98687664041995)`. The record also documents the two false-pass signals found on the way (pixel counts cannot see a line; a backdrop makes any two runs hash differently).
- [x] 6.4 Complete the manual checklist entries for a real profile edited by hand, including the "wrong by the pointer-speed notch" caveat, in `docs/poc/visibility-focus-checklist.md`. Verify the checklist names the exact config snippet and the log line to expect.

## Workflow follow-up

- Commit the implementation with the acceptance evidence, then push and confirm CI is green.
- Archive the change once every task is verified, and check `openspec validate --specs` afterwards.
