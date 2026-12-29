# Spec Card `INC-P2-J` — Deterministic Turret Tracking, Pitch/Yaw Aiming, Hold/Recenter State Machine, and World Phase-5 Wiring

- **id:** `INC-P2-J`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat)
- **title:** Deterministic turret tracking, pitch/yaw aiming, hold/recenter state machine, and `World` phase-5 wiring
- **depends_on:** `INC-C1` (`Angle`, `lc_math::atan2`, `isqrt_u128`), `INC-C3` (`DamageableState`), `INC-P2-A` (`EntityArena`, `EntityId`, `MAX_ENTITY_SLOTS`), `INC-P2-B` (`EntityColumns`, `EntityTransform`), `INC-P2-I` (`SimPoint3`, `SNAPSHOT_FORMAT_VERSION == 8`, phase-8 projectile resolution), `lc-math` (`Fixed`, `FixedVec2`, `CanonicalWriter`, `xxhash64`)
- **non-goals:** **no** unit AI brain state machine (`Idle`/`MoveTo`/`AttackMove`/`AttackTarget`/`Guard`) or auto-target acquisition/firing loop (`INC-P2-K`); **no** phase-9 death cleanup, despawn, `LifetimeUpdate`, or `OCL_GenericDebris` (`INC-P2-L`); **no** multi-turret entities, idle scan, or fire-angle sweep; **no** `lc-data` dependency in `lc-sim`; **no** audio/FX events or Godot rendering; **no** new `SimCommand` variants or public `World` turret mutators; **no** edits to `clock.rs`, `combat.rs`, `components.rs`, `entity.rs`, `locomotor.rs`, `motion.rs`, `partition.rs`, `path_grid.rs`, `path_ops.rs`, `pathfinder.rs`, `physics.rs`, `projectile.rs`, or `weapon.rs`.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-sim/src/turret.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; ~500–650 non-test lines + 6 unit tests).
2. `crates/lc-sim/src/world.rs` (**EDIT** — bump `SNAPSHOT_FORMAT_VERSION` `8 -> 9`; add `turrets: TurretColumnsSnapshot` / `turrets: TurretColumns` between `projectiles` and `partition`; read-only `pub fn entity_turret(&self, id: EntityId) -> Option<&TurretState>` and `pub fn turrets(&self) -> &TurretColumns`; `to_snapshot`, `from_snapshot`, `hash_state`; phase-5 `self.turrets.advance_all(&self.entities, &self.components)` immediately after `self.pathfinder.process_tick(...)` and before phase-6 `motions.advance_all`).
3. `crates/lc-sim/src/lib.rs` (**EDIT** — add `mod turret;` and re-export all public items from `turret`).
4. `crates/lc-sim/tests/p2j_turrets.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; 4 integration tests).
5. Compatibility-only edits to existing integration tests (ONLY bump `SNAPSHOT_FORMAT_VERSION` `8 -> 9`, initialize `snap.turrets = TurretColumnsSnapshot { format_version: TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION, slots: ... }` where manual `WorldSnapshot`s are constructed, and splice the empty `TurretColumns` canonical bytes — `[0, 0, 0, 0]` (4B) for 0-slot worlds or `[1, 0, 0, 0, 0]` (5B) for 1-slot worlds — immediately after `projectiles` and before `partition` in manual byte buffers; keep every existing test name and assertion intact):
   - `crates/lc-sim/tests/p2a_entity_arena_clock.rs` (`L432`, helper `attach_default_components`)
   - `crates/lc-sim/tests/p2b_components_partition.rs` (`L133`–`L134` `8 -> 9`, helper `apply_to_world_snapshot`, `L446` `226 -> 231`, `L487` `138 -> 142`)
   - `crates/lc-sim/tests/p2c_pathfinder.rs` (`L86`, `L292` `172 -> 176`, `L334` `138 -> 142`)
   - `crates/lc-sim/tests/p2e_motion_state.rs` (`L88`, `L249` `247 -> 252`, `apply_motion_entity` `L15`–`L34`, manual snapshot around `L382`–`L405`)
   - `crates/lc-sim/tests/p2f_motion_integration.rs` (`L141`, helper + 3 manual 1-slot setups around `L432`, `L491`, `L562`)
   - `crates/lc-sim/tests/p2g_physics.rs` (`L155`, `L321` `263 -> 268`, `L357` `138 -> 142`, `apply_physics_entity` `L43`–`L60`, manual snapshot around `L442`–`L470`)
   - `crates/lc-sim/tests/p2h_weapons.rs` (`L122`, `L429` `243 -> 248`, `apply_weapon_world` `L36`–`L52`, manual snapshot around `L560`–`L580`)
   - `crates/lc-sim/tests/p2i_projectiles_combat.rs` (`L101`, `L205` `138 -> 142`, `L298` `284 -> 289`, `build_combat_world_snapshot` `L89`–`L95`, `world_canonical_hash_exact_bytes_with_projectile` `L238`–`L244`)
6. `docs/godot-port/SIM_INVARIANTS.tsv` (**EDIT** — append `SI-P2J-01..04` and update ordering/size/version/phase notes on `SI-P2B-05`, `SI-P2B-07`, `SI-P2B-08`, `SI-P2C-09`, `SI-P2E-01`, `SI-P2E-04`, `SI-P2G-01`, `SI-P2G-04`, `SI-P2H-01`, `SI-P2H-04`, `SI-P2I-03`; preserve header, row order, 11 tab-separated columns, pure LF, trailing newline, and all existing `test_ids`).

## NEVER-EDIT / locked files

- `crates/lc-sim/src/{clock,combat,components,entity,locomotor,motion,partition,path_grid,path_ops,pathfinder,physics,projectile,weapon}.rs`; `crates/lc-math/**`, `crates/lc-data/**`, `crates/lc-net/**`, `crates/lc-gdext/**`, `crates/lc-soak/**`; all `Cargo.toml`/`Cargo.lock`.
- `docs/godot-port/LOCKED_ORACLES.json`, `docs/godot-port/oracles/**`, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this already-committed card), `LICENSE.md`, `tools/**`, `scripts/**`, `godot/**`, `crates/lc-sim/tests/c3_damage_golden.rs`, `crates/lc-sim/tests/p2d_path_ops.rs`.

## Hard rules (machine gates enforce)

- **Do NOT run `cargo`, `rustc`, `rustfmt`, `clippy`, or `git`.** Orchestrator runs all builds/tests/rustfmt/commits serially.
- Non-test code in `lc-sim`: zero floats (`f32`/`f64` tokens or float literals), zero `HashMap`/`HashSet`, zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`/`Instant`/`SystemTime`, zero `std::fs` (also forbidden in tests by Clippy `disallowed_methods`), zero `.unwrap()`/`.expect(`. Use `Result`/`Option` + `match`/`if let`/`?`.
- Avoid narrowing/raw `as` casts: use `i64::from`, `i128::from`, `u128::from`, `i32::try_from`, `u32::try_from`, `usize::try_from` with typed fallbacks/errors. Clippy `-D warnings` must be clean on all targets (watch `too_many_arguments` limit 7, `manual_unwrap_or`, `needless_range_loop`, `redundant_closure`, `bool_to_int_with_if`, `comparison_chain`, `unused_imports`).
- Debug vs release equivalence: explicit `i64`/`i128`/`u128` widened arithmetic for delta subtraction, horizontal distance `isqrt_u128`, and sign-preserving shift normalization; saturating/clamped outputs; no side effects in `debug_assert!`.
- SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` at top of every new Rust file. Pure LF line endings, no trailing whitespace, `cargo fmt --all -- --check` clean. No `todo!()`/`unimplemented!()`/dummy success/paragraph excuse comments. Every private helper must be used.
- `serde` snapshots use raw primitive fields (`Fixed`/`FixedVec2`/`Angle`/`EntityId` and runtime enums/structs do not derive `Serialize`/`Deserialize` per `PORTING.md` §5.1). Root versioned snapshot DTO (`TurretColumnsSnapshot`) does **NOT** carry `#[serde(deny_unknown_fields)]`; nested DTOs (`TurretSlotSnapshot`, `TurretConfigSnapshot`, `TurretTargetSnapshot`) **DO** carry `#[serde(deny_unknown_fields)]` (Rule 16).
- Tests must not be tautological: assert exact raw fixture integers (never built by calling production helpers); negative tests verify a valid counter-case succeeds; mutation-free preflight tests compare complete before/after snapshots and canonical bytes; tests return `Result<(), String>` and use `map_err(|e| e.to_string())?`; no `std::fs`, no floats, no `.unwrap()`/`.expect(` in new tests.

## Clean-room / spec references

- `PLAN.md` §7.2 (phase 5: "Per-unit AI & turrets": turret rotation `TurretTurnRate = 180°/s`, `TurretPitchRate = 90°/s`, alignment within tolerance).
- `docs/godot-port/SPEC_FREEZE.md` §12: all 23 turreted objects in `objects.data` use uniform `TurretTurnRate = 180 deg/s` and `TurretPitchRate = 90 deg/s` (`gen_ini_objects.py:225-226, 402-403`).
- `TurretAI.cpp:219` (`m_recenterTime = 2 * LOGICFRAMES_PER_SECOND = 60` ticks), `TurretAI.cpp:393-460` (`friend_turnTowardsAngle`, `friend_turnTowardsPitch`), `TurretAI.cpp:1094` (`REL_THRESH = 0.035f` rad ≈ `2.005°` → `365` binary angle units), `TurretAI.cpp:1237-1238` (recenter rotates at `0.5f` rate modifier).
- `PORTING.md` §2 (`Angle::advance_toward` never overshoots), §5.1 (raw-primitive snapshot DTOs), §5.8 (dead objects mutate zero state bytes).
- `REVIEW_RULES.md`: Rule 3 scope, Rule 8 explicit transition when a tracked target entity dies/despawns, Rule 9 zero floats, Rule 10 no unordered collections/interior mutability, Rule 12 panic-free sim, Rule 13 debug/release equivalence, Rule 14 rounding symmetry, Rule 16 append-only/`deny_unknown_fields`, Rule 17 `SIM_INVARIANTS.tsv` parity, Rule 18 World façade boundary, Rule 32 snapshot totality.

---

## 1. `crates/lc-sim/src/turret.rs` (exact API & semantics)

### Constants

```rust
pub const TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION: u32 = 1;
/// 180 deg/s at 30 Hz: `(180 * 65_536 + 5_400) / 10_800 = 1_092` binary angle units/tick.
pub const TURRET_DEFAULT_TURN_RATE_RAW: u16 = 1_092;
/// 90 deg/s at 30 Hz: `(90 * 65_536 + 5_400) / 10_800 = 546` binary angle units/tick.
pub const TURRET_DEFAULT_PITCH_RATE_RAW: u16 = 546;
/// `2 * LOGICFRAMES_PER_SECOND` (`TurretAI.cpp:219`).
pub const TURRET_DEFAULT_RECENTER_TICKS: u32 = 60;
/// `REL_THRESH = 0.035 rad` (~2.005 deg, `TurretAI.cpp:1094`) in binary angle units.
pub const TURRET_ALIGN_TOLERANCE_RAW: u16 = 365;
/// -90 degrees in signed binary angle units.
pub const TURRET_MIN_PITCH_LIMIT_RAW: i16 = -16_384;
/// +90 degrees in signed binary angle units.
pub const TURRET_MAX_PITCH_LIMIT_RAW: i16 = 16_384;
```

### Runtime Types (no `Serialize`/`Deserialize` per `PORTING.md` §5.1)

- `#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub enum TurretError { InvalidConfig, InvalidState, InvalidEntity, AlreadyAttached, NotAttached, InvalidTarget, Desynchronized, InvalidSnapshot }` implementing `std::fmt::Display` and `std::error::Error`.
- `#[repr(u8)] #[derive(Copy, Clone, Debug, PartialEq, Eq)] pub enum TurretMode { Idle = 0, Aiming = 1, Holding = 2, Recentering = 3 }` with `const fn code(self) -> u8`, `const fn from_code(code: u8) -> Option<Self>`, `const fn as_str(self) -> &'static str`.
- `#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub enum TurretTarget { Entity(EntityId), Position(SimPoint3) }`.
- `#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub struct TurretConfig { pub turn_rate_raw: u16, pub pitch_rate_raw: u16, pub allows_pitch: bool, pub natural_yaw: Angle, pub natural_pitch_raw: i16, pub min_pitch_raw: i16, pub max_pitch_raw: i16, pub recenter_delay_ticks: u32, pub align_tolerance_raw: u16 }`.
  - `Default`: `turn_rate_raw: TURRET_DEFAULT_TURN_RATE_RAW`, `pitch_rate_raw: TURRET_DEFAULT_PITCH_RATE_RAW`, `allows_pitch: true`, `natural_yaw: Angle::ZERO`, `natural_pitch_raw: 0`, `min_pitch_raw: 0`, `max_pitch_raw: TURRET_MAX_PITCH_LIMIT_RAW`, `recenter_delay_ticks: TURRET_DEFAULT_RECENTER_TICKS`, `align_tolerance_raw: TURRET_ALIGN_TOLERANCE_RAW`.
  - `pub fn validate(&self) -> Result<(), TurretError>`:
    - `self.turn_rate_raw >= 1`
    - `self.align_tolerance_raw <= 16_384`
    - `self.min_pitch_raw >= TURRET_MIN_PITCH_LIMIT_RAW`
    - `self.max_pitch_raw <= TURRET_MAX_PITCH_LIMIT_RAW`
    - `self.min_pitch_raw <= self.max_pitch_raw`
    - `self.natural_pitch_raw >= self.min_pitch_raw && self.natural_pitch_raw <= self.max_pitch_raw`
    - If `self.allows_pitch`: `self.pitch_rate_raw >= 1`. Else: `self.natural_pitch_raw == 0`.
    - All failures return `Err(TurretError::InvalidConfig)`.
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct TurretState { config: TurretConfig, yaw: Angle, pitch_raw: i16, mode: TurretMode, target: Option<TurretTarget>, hold_ticks: u32, aligned: bool }`.
  - `pub fn new(config: TurretConfig) -> Result<Self, TurretError>`: validates `config`; returns `Idle` at `(config.natural_yaw, config.natural_pitch_raw)`, `target: None`, `hold_ticks: 0`, `aligned: false`.
  - `pub fn from_parts(config: TurretConfig, yaw: Angle, pitch_raw: i16, mode: TurretMode, target: Option<TurretTarget>, hold_ticks: u32, aligned: bool) -> Result<Self, TurretError>` (7 arguments, within Clippy limit):
    - Validates `config.validate()?`.
    - Pitch check: if `config.allows_pitch` requires `config.min_pitch_raw <= pitch_raw && pitch_raw <= config.max_pitch_raw`, else requires `pitch_raw == 0` (`InvalidState`).
    - If `let Some(TurretTarget::Entity(tid)) = target`, requires `valid_entity_id_bounds(tid)` (`InvalidTarget`).
    - Closed mode invariants (all failures return `Err(TurretError::InvalidState)`):
      - `TurretMode::Idle`: `target.is_none() && hold_ticks == 0 && !aligned && yaw == config.natural_yaw && pitch_raw == config.natural_pitch_raw`
      - `TurretMode::Aiming`: `target.is_some() && hold_ticks == 0`
      - `TurretMode::Holding`: `target.is_none() && hold_ticks > 0 && hold_ticks <= config.recenter_delay_ticks && !aligned && (yaw != config.natural_yaw || pitch_raw != config.natural_pitch_raw)`
      - `TurretMode::Recentering`: `target.is_none() && hold_ticks == 0 && !aligned && (yaw != config.natural_yaw || pitch_raw != config.natural_pitch_raw)`
  - `pub fn set_target(&mut self, target: TurretTarget) -> Result<(), TurretError>`: if `TurretTarget::Entity(tid)`, validates `valid_entity_id_bounds(tid)` (else `InvalidTarget`, zero mutation); sets `self.mode = TurretMode::Aiming`, `self.target = Some(target)`, `self.hold_ticks = 0`, `self.aligned = false`.
  - `pub fn clear_target(&mut self)`: sets `self.target = None`, `self.aligned = false`; if `self.yaw == self.config.natural_yaw && self.pitch_raw == self.config.natural_pitch_raw` sets `Idle` + `hold_ticks = 0`; else if `self.config.recenter_delay_ticks > 0` sets `Holding` + `hold_ticks = self.config.recenter_delay_ticks`; else sets `Recentering` + `hold_ticks = 0`.
  - Read-only `const fn` getters: `config(&self) -> &TurretConfig`, `yaw(&self) -> Angle`, `world_yaw(&self, hull_yaw: Angle) -> Angle` (`hull_yaw.wrapping_add(self.yaw)`), `pitch_raw(&self) -> i16`, `mode(&self) -> TurretMode`, `target(&self) -> Option<TurretTarget>`, `hold_ticks(&self) -> u32`, `is_aligned(&self) -> bool`.

### Pure Deterministic Helpers (zero floats, overflow-free `i64`/`i128`/`u128`)

Private helpers:
- `valid_entity_id_bounds(id: EntityId) -> bool`: `usize::try_from(id.slot()).is_ok_and(|s| s < MAX_ENTITY_SLOTS) && id.generation() >= 1`.
- `shift_i64_sym_to_i32(v: i64, shift: u32) -> i32`: symmetric toward-zero right shift so negative odd deltas never bias toward `-inf` (Rule 14) and `±(i32::MAX - i32::MIN)` with `shift = 1` maps symmetrically to `±i32::MAX`: `let mag = v.unsigned_abs() >> shift; let m = i32::try_from(mag).unwrap_or(i32::MAX); if v < 0 { -m } else { m }`.

Public helpers:
1. `pub fn compute_desired_turret_angles(origin: SimPoint3, hull_yaw: Angle, target: SimPoint3, current_rel_yaw: Angle, config: &TurretConfig) -> (Angle, i16)`:
   - `dx = i64::from(target.xy.x.to_raw()) - i64::from(origin.xy.x.to_raw())`
   - `dy = i64::from(target.xy.y.to_raw()) - i64::from(origin.xy.y.to_raw())`
   - `dz = i64::from(target.z.to_raw()) - i64::from(origin.z.to_raw())`
   - Desired yaw: if `dx == 0 && dy == 0`, `current_rel_yaw`. Else `max_xy = dx.unsigned_abs().max(dy.unsigned_abs())`, `shift = u32::from(max_xy > u64::try_from(i32::MAX).unwrap_or(0))` (`0` or `1`), `dx_s = shift_i64_sym_to_i32(dx, shift)`, `dy_s = shift_i64_sym_to_i32(dy, shift)`, `lc_math::atan2(Fixed::from_raw(dy_s), Fixed::from_raw(dx_s)).wrapping_sub(hull_yaw)`.
   - Desired pitch: if `!config.allows_pitch`, `0`. Else `horiz_sq = i128::from(dx).unsigned_abs().saturating_mul(i128::from(dx).unsigned_abs()).saturating_add(i128::from(dy).unsigned_abs().saturating_mul(i128::from(dy).unsigned_abs()))`, `horiz = isqrt_u128(horiz_sq)` (fits `u64` since `max horiz <= 6_074_000_998 < 2^33`); if `horiz == 0 && dz == 0`, `config.natural_pitch_raw`. Else `max_i32 = u128::try_from(i32::MAX).unwrap_or(0)`, `max_p = u128::from(dz.unsigned_abs()).max(horiz)`, `shift: u32 = if max_p <= max_i32 { 0 } else if (max_p >> 1) <= max_i32 { 1 } else { 2 }`, `horiz_s = i32::try_from(horiz >> shift).unwrap_or(i32::MAX)`, `dz_s = shift_i64_sym_to_i32(dz, shift)`, `pitch_angle = lc_math::atan2(Fixed::from_raw(dz_s), Fixed::from_raw(horiz_s))`, `Angle::ZERO.shortest_delta_to(pitch_angle).clamp(config.min_pitch_raw, config.max_pitch_raw)`. When `horiz <= 2` and `|dz| > i32::MAX`, `shift >= 1` intentionally collapses `horiz_s` to `0` so `atan2` saturates pitch to `±16_384` (clamped to `[min_pitch_raw, max_pitch_raw]`).
2. `pub fn advance_pitch_toward(current: i16, target: i16, max_step: u16) -> i16`:
   - `delta = i32::from(target) - i32::from(current)`, `step = i32::from(max_step)`.
   - `next = if delta >= 0 { i32::from(current) + delta.min(step) } else { i32::from(current) - (-delta).min(step) }`.
   - `i16::try_from(next).unwrap_or(target)`.
3. `pub fn step_turret(origin: SimPoint3, hull_yaw: Angle, resolved_target: Option<SimPoint3>, turret: &mut TurretState) -> bool`:
   - `TurretMode::Idle`: `turret.aligned = false; false`.
   - `TurretMode::Aiming`:
     - If `resolved_target` is `None`: `turret.clear_target(); return false;` (Rule 8 clean transition on dead/despawned entity).
     - Otherwise compute `(desired_yaw, desired_pitch) = compute_desired_turret_angles(origin, hull_yaw, target_pt, turret.yaw, &turret.config)`.
     - `turret.yaw = turret.yaw.advance_toward(desired_yaw, turret.config.turn_rate_raw);`
     - If `turret.config.allows_pitch`: `turret.pitch_raw = advance_pitch_toward(turret.pitch_raw, desired_pitch, turret.config.pitch_rate_raw);`.
     - `let yaw_ok = turret.yaw.shortest_delta_to(desired_yaw).unsigned_abs() <= turret.config.align_tolerance_raw;`
     - `let pitch_ok = !turret.config.allows_pitch || turret.pitch_raw == desired_pitch;`
     - `turret.aligned = yaw_ok && pitch_ok; turret.aligned`
   - `TurretMode::Holding`:
     - `turret.aligned = false;`
     - `turret.hold_ticks = turret.hold_ticks.saturating_sub(1);`
     - If `turret.hold_ticks == 0`: if `turret.yaw == turret.config.natural_yaw && turret.pitch_raw == turret.config.natural_pitch_raw` { `turret.mode = TurretMode::Idle;` } else { `turret.mode = TurretMode::Recentering;` }.
     - `false`
   - `TurretMode::Recentering`:
     - `turret.aligned = false;`
     - `let yaw_rate = (turret.config.turn_rate_raw / 2).max(1);`
     - `turret.yaw = turret.yaw.advance_toward(turret.config.natural_yaw, yaw_rate);`
     - If `turret.config.allows_pitch`: `let pitch_rate = (turret.config.pitch_rate_raw / 2).max(1); turret.pitch_raw = advance_pitch_toward(turret.pitch_raw, turret.config.natural_pitch_raw, pitch_rate);`.
     - If `turret.yaw == turret.config.natural_yaw && turret.pitch_raw == turret.config.natural_pitch_raw`: `turret.mode = TurretMode::Idle;`.
     - `false`

### Generation-Owned `TurretColumns`

Private `struct TurretEntry { owner: EntityId, state: TurretState }`.
`#[derive(Clone, Debug, Default, PartialEq, Eq)] pub struct TurretColumns { slots: Vec<Option<TurretEntry>> }`.

Methods:
- `pub const fn new() -> Self`
- `pub fn slot_count(&self) -> usize`
- `pub fn live_count(&self) -> usize` (counts `Some` entries, matching `MotionColumns`/`PhysicsColumns`/`WeaponColumns`)
- `pub fn is_empty(&self) -> bool`
- `pub fn attach(&mut self, arena: &EntityArena, id: EntityId, state: TurretState) -> Result<(), TurretError>`:
  - Preflight **before** resizing (zero mutation on error): `self.slots.len() > arena.slot_count()` → `Desynchronized`; `!arena.is_alive(id)` → `InvalidEntity`; `slot_idx >= arena.slot_count()` → `InvalidEntity`; existing entry with `owner == id` → `AlreadyAttached`; `state.target() == Some(TurretTarget::Entity(id))` → `InvalidTarget`.
  - Resizes to `arena.slot_count()` with `None`, writes `Some(TurretEntry { owner: id, state })`.
- `pub fn detach(&mut self, id: EntityId) -> bool`: clears entry only if `existing.owner == id` (takes no arena, matching sibling columns).
- `pub fn get(&self, arena: &EntityArena, id: EntityId) -> Option<&TurretState>`: requires `arena.is_alive(id)` and exact `owner == id`.
- `pub fn set_target(&mut self, arena: &EntityArena, id: EntityId, target: TurretTarget) -> Result<(), TurretError>`:
  - Checks `self.slots.len() > arena.slot_count()` → `Desynchronized`; `!arena.is_alive(id)` → `InvalidEntity`; if `TurretTarget::Entity(tid)`, checks `valid_entity_id_bounds(tid) && tid != id` → `InvalidTarget`; looks up `Some(Some(entry)) if entry.owner == id` (else `NotAttached`); delegates to `entry.state.set_target(target)`.
- `pub fn clear_target(&mut self, arena: &EntityArena, id: EntityId) -> Result<(), TurretError>`:
  - Checks `self.slots.len() > arena.slot_count()` → `Desynchronized`; `!arena.is_alive(id)` → `InvalidEntity`; looks up active entry matching `owner == id` (else `NotAttached`); calls `entry.state.clear_target()`.
- `pub fn advance_all(&mut self, arena: &EntityArena, components: &EntityColumns) -> Result<u32, TurretError>`:
  - **Atomic mutation-free preflight:** `self.slots.len() == arena.slot_count()` and `components.slot_count() == arena.slot_count()`, and for every alive `id` in `arena.iter_alive()`, both `components.transform(arena, id)` and `components.health(arena, id)` are `Some`. Any failure returns `Err(TurretError::Desynchronized)` with zero mutation.
  - Iterates ascending `arena.iter_alive()`:
    - Skips stale/mismatched owners and alive entities without turrets.
    - Skips entities whose own `health.is_effectively_dead()` is `true` (`PORTING.md` §5.8, zero mutation on dead owner; not counted).
    - Reads owner `origin = SimPoint3::new(transform.position(), transform.altitude())` and `hull_yaw = transform.yaw()`.
    - Resolves `target`:
      - `None` → `None`
      - `Some(TurretTarget::Position(pt))` → `Some(pt)`
      - `Some(TurretTarget::Entity(tid))` → `Some(SimPoint3::new(t.position(), t.altitude()))` iff `tid != id && arena.is_alive(tid)` and target's `health` has `!is_effectively_dead()`, else `None` (triggers `clear_target()` inside `step_turret` per Rule 8).
    - Calls `let _ = step_turret(origin, hull_yaw, resolved, &mut entry.state);` and increments `processed`.
  - Returns `Ok(processed)`.
- `pub fn to_snapshot(&self, arena: &EntityArena) -> TurretColumnsSnapshot`: pads trailing `None` to `arena.slot_count()`.
- `pub fn from_snapshot(arena: &EntityArena, snap: &TurretColumnsSnapshot) -> Result<Self, TurretError>`:
  - Rejects `snap.format_version != TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION`, `snap.slots.len() > MAX_ENTITY_SLOTS`, `snap.slots.len() != arena.slot_count()`.
  - Builds `in_free` mask from `arena.to_snapshot().free_list`.
  - For each `(idx, slot_snap)`:
    - Rejects `owner_generation == 0 || owner_generation > arena_slot.generation`.
    - Rejects `owner_generation == arena_slot.generation && !arena_slot.alive && is_reusable_dead` (including reusable `u32::MAX` free-list entries; strictly stale `< current` and retired non-free-list `u32::MAX` dead entries accepted inert).
    - Parses `TurretConfig` and optional `TurretTarget`, rejects unknown `mode` or `target` tags, builds `TurretState::from_parts(...)`.
    - Rejects self-target where `tid.slot() == slot_u32 && tid.generation() == owner_generation`.
- `pub fn write_canonical(&self, arena: &EntityArena, w: &mut CanonicalWriter)`:
  - `slot_len = self.slots.len().max(arena.slot_count())`; writes `u32 slot_len`.
  - Per slot:
    - Absent: `w.write_bool(false)` (1B).
    - Present: `w.write_bool(true)` (1B) + `owner_generation: u32` (4B) + config `19B` (`turn_rate_raw u16`, `pitch_rate_raw u16`, `allows_pitch u8`, `natural_yaw u16`, `natural_pitch_raw i16`, `min_pitch_raw i16`, `max_pitch_raw i16`, `recenter_delay_ticks u32`, `align_tolerance_raw u16`) + runtime `10B` (`yaw u16`, `pitch_raw i16`, `mode u8`, `hold_ticks u32`, `aligned u8`) + target (`0u8` 1B | `1u8 + slot u32 + gen u32` 9B | `2u8 + x i32 + y i32 + z i32` 13B).
  - Sizes: empty `4B`, 1-slot absent `5B`, present `35B` (`None`), `43B` (`Entity`), `47B` (`Position`).

### Snapshot DTOs (`PORTING.md` §5.1, Rule 16)

- Root (NO `deny_unknown_fields`):
  `pub struct TurretColumnsSnapshot { pub format_version: u32, pub slots: Vec<Option<TurretSlotSnapshot>> }`
- Nested (all carry `#[serde(deny_unknown_fields)]`):
  - `pub struct TurretConfigSnapshot { pub turn_rate_raw: u16, pub pitch_rate_raw: u16, pub allows_pitch: bool, pub natural_yaw: u16, pub natural_pitch_raw: i16, pub min_pitch_raw: i16, pub max_pitch_raw: i16, pub recenter_delay_ticks: u32, pub align_tolerance_raw: u16 }`
  - `#[serde(tag = "kind", deny_unknown_fields)] pub enum TurretTargetSnapshot { Entity { slot: u32, generation: u32 }, Position { x: i32, y: i32, z: i32 } }`
  - `pub struct TurretSlotSnapshot { pub owner_generation: u32, pub config: TurretConfigSnapshot, pub yaw: u16, pub pitch_raw: i16, pub mode: u8, pub target: Option<TurretTargetSnapshot>, pub hold_ticks: u32, pub aligned: bool }`

---

## 2. `crates/lc-sim/src/world.rs` & `crates/lc-sim/src/lib.rs` edits

1. `SNAPSHOT_FORMAT_VERSION: u32 = 9` (was `8`).
2. Add `pub turrets: TurretColumnsSnapshot` to `WorldSnapshot` and private `turrets: TurretColumns` to `World` immediately after `projectiles` (before `partition`).
3. Initialize `turrets: TurretColumns::new()` in `World::new`.
4. Add read-only accessors:
   - `pub fn entity_turret(&self, id: EntityId) -> Option<&TurretState>`
   - `pub fn turrets(&self) -> &TurretColumns`
5. In `World::step_tick()`, Phase 5 immediately after `self.pathfinder.process_tick(...)` and before Phase 6 `self.motions.advance_all(...)`:
   ```rust
   let _ = self.turrets.advance_all(&self.entities, &self.components);
   ```
6. `World::to_snapshot` writes `turrets: self.turrets.to_snapshot(&self.entities)`.
7. `World::from_snapshot` restores `turrets` immediately after `projectiles` and before `partition`.
8. `World::hash_state` writes `self.turrets.write_canonical(&self.entities, &mut w);` immediately after `self.projectiles.write_canonical(&mut w)` and before `self.partition.write_canonical(&mut w)`.
9. `crates/lc-sim/src/lib.rs`: add `mod turret;` and re-export all public constants, enums, structs, and functions from `turret`.

---

## 3. Canonical World Byte-Length Deltas (`SNAPSHOT_FORMAT_VERSION = 9`)

| Fixture | v8 bytes | v9 delta | v9 bytes |
|---|---:|---:|---:|
| Empty world (`0` slots) | 138 | +4 (`u32(0)`) | **142** |
| `p2b` one-entity all-None | 226 | +5 (`u32(1) + u8(0)`) | **231** |
| `p2c` manual (0 slots) | 172 | +4 (`u32(0)`) | **176** |
| `p2e` motion-present (1 slot) | 247 | +5 (`u32(1) + u8(0)`) | **252** |
| `p2g` physics-present (1 slot) | 263 | +5 (`u32(1) + u8(0)`) | **268** |
| `p2h` weapons-present (1 slot) | 243 | +5 (`u32(1) + u8(0)`) | **248** |
| `p2i` projectile-present (1 slot) | 284 | +5 (`u32(1) + u8(0)`) | **289** |
| `p2j` one-entity aiming at `Position` (0 projectiles, 1 slot) | — | `226 + 51` | **277** |

---

## 4. `docs/godot-port/SIM_INVARIANTS.tsv` edits

Append 4 new rows:
- `SI-P2J-01`: `TurretColumns` / `slots[i] (owner + config + presence)` (Y/Y, padded to `arena.slot_count()`, 35/43/47B present record, after `ProjectileStore` before `PartitionGrid`).
- `SI-P2J-02`: `TurretColumns` / `slots[i].state (yaw, pitch_raw, mode, hold_ticks, aligned)` (Y/Y, mutated by `set_target`/`clear_target` and Phase-5 `advance_all` on active non-dead owners).
- `SI-P2J-03`: `TurretColumns` / `slots[i].state.target` (Y/Y, `None`/`Entity`/`Position`, self-target rejected, dead/despawned entity triggers `clear_target()` in Phase 5).
- `SI-P2J-04`: `World` / `turrets` (Y/Y, Phase-5 `self.turrets.advance_all` after `pathfinder.process_tick` before Phase-6 `motions.advance_all`, `SNAPSHOT_FORMAT_VERSION == 9`, canonical order & byte lengths `142/231/176/252/268/248/289/277`).

Update ordering/size/version/phase notes on `SI-P2B-05`, `SI-P2B-07`, `SI-P2B-08`, `SI-P2C-09`, `SI-P2E-01`, `SI-P2E-04`, `SI-P2G-01`, `SI-P2G-04`, `SI-P2H-01`, `SI-P2H-04`, `SI-P2I-03` while preserving all existing `test_ids`.

---

## 5. Required Tests (10 new: `178 -> 188`)

### Unit tests in `crates/lc-sim/src/turret.rs` (6 tests)
1. `turret_config_defaults_and_validation_errors` — exact default constants (`1_092`, `546`, `60`, `365`, `0..=16_384`), rejects `turn_rate == 0`, `align_tolerance > 16_384`, pitch limit inversion/out-of-range, `natural_pitch` out of bounds, `allows_pitch && pitch_rate == 0`, `!allows_pitch && natural_pitch != 0`.
2. `compute_desired_turret_angles_and_advance_pitch_fixtures` — verified exact `lc-math` outputs: `(0,0,0)->(1000,1000,0)` hull `0` => `(8194, 0)`, hull `1000` => `(7194, 0)`, `(1000,0,1000)` => `(0, 8194)`, `(0,0,1000)->(1000,0,0)` clamped to `0` (and `-8190` with `min_pitch = -16_384`), overhead `(0,0,1000)` preserves `current_rel_yaw = 1234` with pitch `16_384`, same-point preserves `(1234, nat_pitch)`, extreme `(i32::MIN, i32::MIN, i32::MIN)->(i32::MAX, i32::MAX, i32::MAX)` => `(8194, 6418)` panic-free, `!allows_pitch` => `0`, `advance_pitch_toward` no-overshoot across negative/positive targets.
3. `step_turret_aiming_hold_recenter_and_zero_delay_cycles` — exact multi-tick fixture `turn=2500, pitch=2500, delay=2, target=(1000,1000,1000)` (`desired=(8194, 6420)`): ticks 1–4 reach `(2500,2500,false)`, `(5000,5000,false)`, `(7500,6420,false)`, `(8194,6420,true)`; `clear_target()` enters `Holding(2)` -> tick 1 `Holding(1)` -> tick 2 `Recentering(0)` -> 7 half-rate recenter ticks back to `Idle(0,0)`; zero-delay direct `Recentering`; already-natural immediate `Idle`.
4. `turret_columns_lifecycle_self_target_and_stale_owner` — `attach` pre-resize immutability on `AlreadyAttached` & self-target, `set_target`/`clear_target` errors (`NotAttached`, `InvalidTarget`, `Desynchronized`), `detach` exact-owner only, stale-owner entry preserved inert across slot reuse until replaced.
5. `turret_columns_advance_all_preflight_dead_owner_and_dead_target` — atomic mutation-free preflight (`slots.len() != arena.slot_count()`, `components.slot_count() != arena.slot_count()`, missing transform/health leaves earlier slot untouched), dead owner stays frozen (zero mutation, not counted), dead/despawned entity target triggers `clear_target()` (`Holding`/`Recentering`/`Idle`) cleanly.
6. `turret_columns_snapshot_validation_u32_max_and_deny_unknown_fields` — canonical lengths `4/5/35/43/47B`, version/length/owner_generation (`0`, `> current`, reusable dead free-list incl. `u32::MAX`)/retired non-free-list `u32::MAX` accepted inert, invalid mode/config/pitch/target/self-target, root accepts unknown JSON field while nested `TurretSlotSnapshot`/`TurretConfigSnapshot`/`TurretTargetSnapshot` reject unknown fields.

### Integration tests in `crates/lc-sim/tests/p2j_turrets.rs` (4 tests)
1. `world_turrets_snapshot_hash_and_exact_manual_canonical_bytes` — empty world `142B`, one-entity aiming at `Position(1000, 1000, 0)` `277B` matching exact `xxhash64(0x4C43_2026_0001_0001, &bytes)`, hash sensitivity across `yaw`, `pitch_raw`, `mode`, `target`, `hold_ticks`, `aligned`, `config`.
2. `world_turrets_snapshot_validation_matrix` — rejects unsupported `World` version, turret version/length mismatch, invalid config/mode/pitch/target/self-target, dead free-list owner, and nested unknown JSON fields (with positive counter-case succeeding).
3. `world_step_tick_phase5_turret_aiming_alignment_dead_target_hold_recenter_and_dead_owner_freeze` — World phase-5 progression for `(0,0,0)` turret aiming at entity at `(1000,1000,1000)` (`turn=1092, pitch=546, delay=2`): tick 1 `(1092, 546, false)`, tick 8 `(8194, 4368, false)`, tick 12 `(8194, 6420, true)`; kill target entity -> next tick transitions to `Holding(2)` -> `Holding(1)` -> `Recentering(0)` -> back to `Idle`; dead turret owner remains bit-identical across ticks.
4. `world_mid_turret_cycle_snapshot_continuation_parity_and_u64_max_tick` — JSON snapshot mid-aim matches continuous run across 35 ticks covering alignment, hold, and recenter; stepping across `u64::MAX - 1 -> u64::MAX -> 0 -> 1` advances turret state cleanly without wrap glitches.

---

## 6. Machine gate expectations

1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `py -3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json`
4. `cargo test --workspace` and `cargo test --workspace --release` (**188/188 passed, 0 failed, 0 ignored**, `c3_damage_golden` 84,305 oracle assertions)
5. `py -3 scripts/ci_phase0.py` (`CI PHASE 0 PASSED`)
