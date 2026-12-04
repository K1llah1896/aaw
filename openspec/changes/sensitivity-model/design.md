# Design

## Context

See `proposal.md` for motivation. The constraints that shape the approach:

- The pointer the user aims with is the real system pointer. The archived
  `desktop-overlay` spec makes the overlay a layered, non-activating window that
  captures clicks only while it is capturing, and `classic-training` derives
  hits and misses from where those clicks land. Nothing in the current design
  ever draws a crosshair or touches the mouse.
- `src/mode.rs` carries the target radius as a compile-time constant
  (`DEFAULT_TARGET_RADIUS = 42`), `src/placement.rs` places the next target
  inside `Rect` with a fixed separation rule, and `src/session.rs` owns the
  metrics. All three are platform-neutral and unit-tested on Linux CI, so the
  scale belongs in the same layer.
- The HUD is drawn with `DrawTextW` into the layered surface and is already
  verified by a hash of its first two lines; adding a line is cheap.
- `sessions.db` is at `SCHEMA_VERSION = 1` with no migration path, and results
  already in it must not be lost.

## Goals / Non-Goals

**Goals:**
- One number derived from a profile (`pixels per degree of game view`) that
  drives both target size and target spacing, so "same scale" means the same
  thing everywhere in the layout.
- A profile that can be read, validated, and reported without any UI, and whose
  bad values degrade to the default scale with a named event.
- Stored sessions that record the scale, so a later history view can say which
  results are comparable.
- A scale that is *observable*: the HUD and the log both state it.

**Non-Goals:**
- A virtual crosshair, hidden system pointer, or any pointer-gain change (see
  Decision 1).
- Per-game presets. The profile is user-supplied; presets need verified data,
  which this change cannot produce.
- A settings UI. `config.json` is edited by hand and documented.
- Angular metrics beyond cm/360°: no per-session "degrees of hand travel" until
  a history view exists to show it.

## Decisions

### 1. The scale is a presentation transform, not an input transform

Deriving and applying `pixels_per_degree` changes where targets are drawn and
how big they are. It does not intercept, scale, or synthesize mouse input.

Why: the game's rate is `degrees = counts × sens × yaw`. The desktop pointer
moves one pixel per count, so the desktop's rate is `degrees = pixels ×
sens × yaw` once we *declare* the screen to span `width × sens × yaw` degrees.
Multiplying target size and spacing by `1 / (sens × yaw)` pixels per degree makes
the desktop geometry represent the game's angular geometry exactly. Physical hand
travel per pixel is unchanged (`2.54 / dpi` cm) — which is the point: the user
practises with their own muscle memory instead of a trainer-invented gain.

The DPI cancels out of the layout entirely: `pixels = degrees / (sens × yaw)`.
DPI is still needed to report cm/360°, because that number is physical.

Alternative considered and rejected: **virtual crosshair** (`RIDEV_INPUTSINK`
raw input, hidden system pointer, crosshair drawn from scaled deltas). It is the
only way to change actual pointer gain, but it breaks the archived contracts: the
click's screen position would no longer be the aim position, so hit-testing would
have to trust a virtual cursor while the OS still delivers `WM_LBUTTONDOWN` at
the real one; hiding the pointer removes the user's ability to see where they
are on the desktop; and pause/hide would have to restore a pointer whose position
drifted from the crosshair. That is a separate capability with its own
acceptance criteria, not a slice of this change.

### 2. `pixels_per_degree` is the single derived quantity

```
counts_per_360   = 360 / (sens × yaw)
cm_per_360       = counts_per_360 / dpi × 2.54
pixels_per_degree = 1 / (sens × yaw)          // dpi cancels
screen_degrees    = work_area.width / pixels_per_degree
```

`screen_degrees` is reported, not enforced: it tells the user how much of their
game's FOV the monitor covers, which is what makes two profiles comparable at a
glance. Target geometry is expressed in degrees (`Mode::target_degrees`), and the
layout converts with `pixels_per_degree`, so a mode's identity is independent of
the profile.

Alternative considered: scale the *radius only* and keep spacing fixed. Rejected
because a bigger target at fixed spacing changes difficulty in a way the profile
did not ask for; spacing and size must move together or the scale is not a scale.

Alternative considered: express the scale relative to a reference profile baked
into the binary (e.g. "CS-like"). Rejected: it hides the formula behind a magic
constant and makes a wrong reference silently wrong for every user.

### 3. Default scale reproduces today's geometry

With no profile, `pixels_per_degree = DEFAULT_PIXELS_PER_DEGREE` and
`Mode::classic()` declares `target_degrees` such that
`DEFAULT_PIXELS_PER_DEGREE × target_degrees = DEFAULT_TARGET_RADIUS` (42 px).
Choices: `DEFAULT_PIXELS_PER_DEGREE = 70.0` and `target_degrees = 0.6`.

Why: the archived acceptance evidence (pixel counts, hit geometry, the probe's
expected target pixels) stays valid, and a user who never configures a profile
sees no change. The constants are documented as tunable defaults, not derived
truths.

### 4. Validation lives in one place and reports by parameter name

`SensitivityProfile::resolve(raw) -> Result<Resolved, ProfileProblem>` where
`ProfileProblem` names the parameter (`dpi`, `game_sensitivity`, `yaw`, `fov`,
`cm_per_360`, `ads_multiplier`). Startup logs
`profile_inactive reason=<problem> parameter=<name>` and trains at the default.

Why a `Result` instead of clamping: a zero `yaw` or a negative DPI has no sensible
clamp — any value picked would be a guess presented as the user's own scale.
Reporting the parameter is also how the user finds the typo.

### 5. Clamping happens in the layout, not the profile

The profile produces an unbounded `pixels_per_degree`; the layout clamps the
resulting radius to `[MIN_TARGET_RADIUS, work_area.height / 6]` and, when the
clamp binds, logs `scale_limited reason=radius_clamped pixels_per_degree=…`.

Why: a legal profile can still be absurd (a 60 cm/360 profile on a 1080-wide
window). Clamping there keeps the profile honest — the resolver reports what the
user asked for — while the layout stays drawable and the limitation is visible
in the log instead of silent.

### 6. Scale is stored per session; schema version 2 with an additive migration

`ALTER TABLE sessions ADD COLUMN sensitivity_scale REAL` (nullable), then
`PRAGMA user_version = 2`. Rows written at version 1 read back with an undefined
scale, which the spec states explicitly.

Why nullable rather than backfilled with the default: backfilling would claim
those sessions were produced at the default scale, which is not known. `NULL`
means "produced before scales were recorded", and the future history view can
say so. Why `ALTER TABLE` rather than a rebuild: the table is append-only and the
column is nullable, so a rebuild would only add risk.

A database whose `user_version` is *higher* than the build supports is opened
read-only-in-practice: log `store_version_unsupported found=N supported=2`, keep
training usable, never write a lower version into it. Downgrade data loss is
worse than a refusal.

### 7. Profile storage: named profiles with one active name

```json
"sensitivity": {
  "active": "cs2",
  "profiles": {
    "cs2": { "dpi": 1600, "game_sensitivity": 1.0, "yaw": 0.022, "fov": 106.26 }
  }
}
```

Why named profiles: the README's MVP item is "建立配置档案" (build profiles), and
a user comparing two games must not retype numbers to switch. Why not a top-level
single profile: it forces an edit-and-lose-the-other-fields workflow, and the
save path already preserves unknown keys, so the structure costs nothing.

The active name resolving to nothing, or `profiles` being empty, is the
"no profile" case, not an error — the default scale applies.

### 8. HUD shows cm/360°, not the raw scale

The HUD's fourth line reads `43.0 cm/360°` when a profile is active and is absent
otherwise. `pixels_per_degree` stays in the log, not on screen.

Why: cm/360° is the number users know and compare; pixels per degree is an
intermediate that means nothing outside the layout code. The HUD hash used by the
probe covers hits and accuracy only, so an added line cannot make an unrelated
check pass by accident.

## Risks / Trade-offs

- [The user's Windows pointer speed is not 100 %, so "one count = one pixel" is
  false and the scale is off by that notch] → Document the assumption in
  `docs/config.md` and log the effective `pixels_per_degree` so a mismatch is
  diagnosable; a pointer-speed compensation is a later change, not a silent
  guess. The alternative — reading `SPI_GETMOUSESPEED` and dividing by it —
  bakes in an unverifiable arithmacceleration model.
- [A profile with a large yaw (e.g. 0.09 for a fast game) yields a tiny
  `pixels_per_degree`, so targets become microscopic] → The layout's
  `MIN_TARGET_RADIUS` clamp binds and logs `scale_limited`, so the trainer stays
  usable and the log says the profile is extreme.
- [Storing scale with `REAL` invites float comparison in a future history view]
  → Store it as written and compare with a tolerance; the column is for
  reporting, not for joining.
- [A migration that runs on every start re-adds a column and errors] → Guard on
  `PRAGMA user_version` (< 2 means migrate), and treat "duplicate column" as
  already migrated; the existing store error path already keeps training usable.
- [Two sessions trained at different scales now share one table] → That is the
  intent: the column is what lets a later view separate them. Until that view
  exists, the acceptance record documents that mixed-scale rows are expected.

## Migration Plan

1. Land the layout and profile work behind the default scale: no configuration
   produces today's geometry, so the probe's existing checks keep passing.
2. Land the store column with the guarded migration; a database created by the
   previous build is opened once, migrated, and its rows preserved.
3. Ship `docs/config.md` alongside, because the profile is hand-edited.
4. Rollback: removing the profile from `config.json` returns the trainer to the
   default scale; the extra column is nullable and harmless to an older binary
   that reads by name (`SELECT` lists its columns). Reverting the binary on a
   version-2 database is safe for the same reason, though the older build will
   read `user_version = 2` and must not refuse to open it — it does not today,
   and this change does not add such a refusal.

## Open Questions

- Whether `REFERENCE_TARGET_DEGREES = 0.6` is the right pair with
  `DEFAULT_PIXELS_PER_DEGREE = 70.0` is a feel question for the user once a
  profile is configured; both live in one constant each, so tuning costs nothing.
- Whether the acceptance HUD should also show `screen_degrees` is deferred until
  the user sees a real profile on a real monitor.
