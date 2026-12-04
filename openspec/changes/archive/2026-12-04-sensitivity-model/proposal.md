# Proposal

## Why

The README describes the product's second core capability as sensitivity
simulation: training should reproduce the control scale of the game a user
actually plays, so practice transfers. Today a Classic session runs at whatever
scale the operating system pointer happens to have — a target 400 px away costs
the same hand movement whether the user plays at 20 cm/360 or 60 cm/360 — and
nothing records which scale a stored result was produced at, so two sessions are
not comparable.

## What Changes

- Add a sensitivity profile: mouse DPI, in-game sensitivity, per-game yaw
  (degrees per count at sensitivity 1), horizontal FOV, and an optional ADS
  multiplier, from which cm/360° is derived (or supplied directly).
- Derive a single **training scale** from a profile: the factor between the
  hand travel a screen pixel costs under the profile and the hand travel it
  costs with the current pointer settings. Applying it to target radius and
  placement reproduces the profile's angular scale on the desktop instead of
  silently using the OS pointer scale.
- Show the effective cm/360° and the active scale in the HUD, so the number is
  never invisible.
- Record the scale with each stored session (database schema version 2), so
  results produced at different scales can be told apart later.
- Read the profile from `config.json` alongside `overlay.blur`; hand-editing the
  file stays the only entry point in this change (a settings window is a
  separate change).

Explicitly **not** in this change: a virtual crosshair driven by Raw Input,
hiding the system pointer, or transforming pointer gain. The training pointer
remains the real system pointer, so capture, pause and hand-back semantics stay
exactly as the archived `desktop-overlay` and `classic-training` specs require.

## Capabilities

### New Capabilities
- `sensitivity-model`: how a sensitivity profile is described, what conversions
  are valid, how the training scale is derived from it, and how a target layout
  is expressed in that scale.

### Modified Capabilities
- `classic-training`: target size and placement become scale-dependent, and the
  HUD reports the scale it is training at.
- `local-persistence`: the stored session gains the training scale, and the
  schema version advances to 2.

## Impact

- `src/sensitivity.rs` (new): profile type, conversions, scale derivation, unit
  tests. Platform-neutral, so CI covers it.
- `src/settings.rs`: a `sensitivity` section in `config.json`, with defaults and
  the existing read-modify-write save path extended to the new keys.
- `src/mode.rs`, `src/placement.rs`, `src/session.rs`: radius and spacing come
  from the scale instead of the fixed `DEFAULT_TARGET_RADIUS`.
- `src/store.rs`: schema version 2, a `sensitivity_scale` column, and a
  migration for databases created at version 1.
- `src/win/overlay.rs`: HUD line for cm/360° and scale; startup logs the active
  profile.
- `docs/config.md`: the new keys and their conversions.
- `poc_verify`: checks that the scale reaches the layout, the HUD and the stored
  row, and that an absent profile leaves today's behaviour unchanged.
