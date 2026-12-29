# Spec Card `INC-P2-G` — Deterministic Fixed-Point Physics and World Phase-6 Integration

- **id:** `INC-P2-G`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat)
- **title:** `lc-sim` deterministic fixed-point physics (`PhysicsConfig`, `PhysicsState`, `integrate_physics`, generation-owned `PhysicsColumns`), `World::step_tick` phase-6 physics integration, and `SNAPSHOT_FORMAT_VERSION == 6` snapshot/hash wiring
- **depends_on:** `INC-P2-A` (`EntityArena`, `EntityId`), `INC-P2-B` (`EntityColumns`, `EntityTransform`, `EntityColumns::set_transform`, `PartitionGrid`, `partition_cell_of`), `INC-P2-E` (`MotionColumns`, `SNAPSHOT_FORMAT_VERSION == 5` pattern for generation-owned slots), `INC-P2-F` (`World::step_tick` phase-6 `motions.advance_all`), `lc-math` (`Fixed`, `Angle`, `FixedVec2`, `cos`, `sin`, `CanonicalWriter`, `xxhash64`)
- **non-goals:** **no** rigid-body rotation/pitch/roll/yaw shock tumbling (`ShockMaxYaw`/`Pitch`/`Roll`), **no** terrain heightmap sampling (phase 6 passes `Fixed::ZERO` ground altitude), **no** unit-unit/building collision or crush damage (`AllowCollideForce`, overlap resolution deferred to phase 7), **no** falling damage (`MinFallHeightForDamage`), **no** `KillWhenRestingOnGround`, **no** `ExtraFriction`/`ExtraBounciness`/`Motive` state, **no** `lc-data` dependency or runtime JSON parsing, **no** new `SimCommand`/`PlayerCommand` variants or public `World` spawn/impulse mutators, **no** Godot/network changes, **no** edits to `motion.rs`, `locomotor.rs`, `entity.rs`, `partition.rs`, `combat.rs`, `clock.rs`, `path_grid.rs`, `path_ops.rs`, or `pathfinder.rs`.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-sim/src/physics.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`).
2. `crates/lc-sim/src/world.rs` (**EDIT** — `SNAPSHOT_FORMAT_VERSION = 6`, `WorldSnapshot.physics`, private `World.physics`, read-only `entity_physics`/`physics`, `to_snapshot`, `from_snapshot`, `hash_state`, phase-6 `self.physics.advance_all(...)`; keep all existing inline tests intact).
3. `crates/lc-sim/src/lib.rs` (**EDIT** — add `mod physics;` and `pub use physics::{...};`).
4. `crates/lc-sim/tests/p2g_physics.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`).
5. Minimal compatibility edits to existing integration tests (keep all existing test names and assertions intact):
   - `crates/lc-sim/tests/p2a_entity_arena_clock.rs` (version `5 -> 6`; `attach_default_components` populates `snap.physics` with `PhysicsColumnsSnapshot { format_version: PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, slots: vec![None; arena.slot_count()] }`).
   - `crates/lc-sim/tests/p2b_components_partition.rs` (version `5 -> 6`; `apply_to_world_snapshot` populates `snap.physics`; manual canonical bytes insert physics `[1, 0, 0, 0, 0]` after motions in one-entity test `204 -> 209` and `[0, 0, 0, 0]` in empty test `118 -> 122`).
   - `crates/lc-sim/tests/p2c_pathfinder.rs` (version `5 -> 6`; manual canonical bytes insert `[0, 0, 0, 0]` after motions in both tests `152 -> 156` and `118 -> 122`).
   - `crates/lc-sim/tests/p2e_motion_state.rs` (version `5 -> 6`; `apply_motion_entity` populates `snap.physics`; `stale_world` manual setup sets `stale_world.physics` with `format_version: PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, slots: vec![None]`; manual canonical bytes insert `[1, 0, 0, 0, 0]` after motions `225 -> 230`).
   - `crates/lc-sim/tests/p2f_motion_integration.rs` (version `5 -> 6`; `apply_world_parts` populates `snap.physics`; AND all three manual 1-slot setups in `p2f_world_step_tick_snapshot_continuation_and_stale_motion` — Part B1 `snap`, Part B2 `stale_snap`, Positive counter `positive_snap` — set `.physics = PhysicsColumnsSnapshot { format_version: PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, slots: vec![None] }`).
6. `docs/godot-port/SIM_INVARIANTS.tsv` (**EDIT** — append `SI-P2G-01..04` and apply exact ordering/size/phase-6/test_ids cell edits in section 6; preserve header, row order, 11 tab-separated columns, pure LF, trailing newline).

## NEVER-EDIT / locked files

- `crates/lc-sim/src/{clock,combat,components,entity,locomotor,motion,partition,path_grid,path_ops,pathfinder}.rs`; `crates/lc-math/**`, `crates/lc-data/**`, `crates/lc-net/**`, `crates/lc-gdext/**`, `crates/lc-soak/**`; all `Cargo.toml`/`Cargo.lock`.
- `docs/godot-port/LOCKED_ORACLES.json`, all hash-locked oracle files, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this already-committed card), `LICENSE.md`, `tools/**`, `scripts/**`, `godot/**`, `crates/lc-sim/tests/c3_damage_golden.rs`, `crates/lc-sim/tests/p2d_path_ops.rs`.

## Hard rules (machine gates enforce)

- **Do NOT run `cargo`, `rustc`, `rustfmt`, `clippy`, or `git`.** Orchestrator runs all builds/tests/rustfmt/commits serially.
- Non-test code in `lc-sim`: zero floats (`f32`/`f64` tokens or float literals — no decimal points in numeric literals), zero `HashMap`/`HashSet`, zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`/`Instant`/`SystemTime`, zero `std::fs` (also forbidden in tests by Clippy `disallowed_methods`), zero `.unwrap()`/`.expect(` in non-test code. Use `Result`/`Option` + `match`/`if let`/`?`.
- Avoid narrowing/raw `as` casts: use `i64::from`, `i32::try_from`, `u32::try_from`, `usize::try_from` with typed fallbacks/errors. Clippy `-D warnings` must be clean on all targets (watch `manual_unwrap_or`, `needless_range_loop`, `redundant_closure`, `too_many_arguments`, `bool_to_int_with_if`, `comparison_chain`, `unused_imports`).
- Debug vs release equivalence: use `Fixed`/`FixedVec2` saturating arithmetic (no unchecked `i32`/`u32` overflow). Never divide by an unchecked zero (`checked_div` returns `Option`).
- SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` at top of every new Rust file. Pure LF line endings, no trailing whitespace, `cargo fmt --all -- --check` clean. No `todo!()`/`unimplemented!()`/dummy success/paragraph excuse comments. Every private helper must be used.
- `serde` snapshots use raw primitive fields (`Fixed`/`Angle` do not derive `Serialize`/`Deserialize` per `PORTING.md` §5.1). Root versioned snapshot DTO (`PhysicsColumnsSnapshot`) does **NOT** carry `#[serde(deny_unknown_fields)]`; nested DTO (`PhysicsSlotSnapshot`) **DOES** carry `#[serde(deny_unknown_fields)]` (Rule 16).
- Tests must not be tautological: assert exact raw fixture integers (never built by calling production helpers); negative tests verify a valid counter-case succeeds; mutation-free preflight tests compare complete before/after snapshots and canonical bytes; tests return `Result<(), String>` and use `map_err(|e| e.to_string())?`; no `std::fs`, no floats, no `.unwrap()`/`.expect(` in new tests.

## Clean-room / spec references

- `PLAN.md` §7.2 (phase 6 "Movement & physics integration"), §7.4 (`PhysicsBehavior` → `PhysicsState`).
- `docs/godot-port/SPEC_FREEZE.md` §7 + `docs/godot-port/spec/cpp_verified_constants.json` (`builder_repair_and_physics.physics`):
  - Gravity: `-1.0` world units per frame² (`GlobalData.cpp:865`, Q16.16 `-65_536`).
  - Ground stiffness: `0.5` (`GlobalData.cpp:863`, Q16.16 `32_768`).
  - Default frictions per frame: Forward `0.15` (`9_830`), Lateral `0.15` (`9_830`), Aero `0.0` (`0`); `ZFriction` (`0.8`) is not applied in legacy `PhysicsUpdate.cpp` and is omitted.
  - Default `ShockResistance`: `0.0` (`0`); default `AllowBouncing`: `false`.
  - Masses (`gen_ini_objects.py:409`, `SPEC_FREEZE.md` §7–§8): infantry/hero/InsurgentWorker `10.0` (`655_360`), debris `25.0` (`1_638_400`, `OCL_GenericDebris`), vehicles/dozers/heli/VTOL `50.0` (`3_276_800`), aircraft `80.0` (`5_242_880`).
  - Velocity stop threshold: `0.001` (`PhysicsUpdate.cpp:657`, Q16.16 half-away-from-zero `66`).
- `REVIEW_RULES.md`: Rule 3 scope, Rule 8 no silent failure on invariants, Rule 9 zero floats, Rule 10 no unordered collections/interior mutability, Rule 12 panic-free sim, Rule 13 debug/release equivalence, Rule 14 rounding symmetry, Rule 16 append-only/deny_unknown_fields policy, Rule 17 `SIM_INVARIANTS.tsv` parity, Rule 18 World façade boundary, Rule 32 snapshot totality.

---

## 1. `crates/lc-sim/src/physics.rs` (exact API & semantics)

### Constants

```rust
pub const PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION: u32 = 1;
pub const PHYSICS_GRAVITY_RAW: i32 = -65_536;
pub const PHYSICS_GRAVITY: Fixed = Fixed::from_raw(PHYSICS_GRAVITY_RAW);
pub const PHYSICS_DEFAULT_FORWARD_FRICTION_RAW: i32 = 9_830;
pub const PHYSICS_DEFAULT_FORWARD_FRICTION: Fixed =
    Fixed::from_raw(PHYSICS_DEFAULT_FORWARD_FRICTION_RAW);
pub const PHYSICS_DEFAULT_LATERAL_FRICTION_RAW: i32 = 9_830;
pub const PHYSICS_DEFAULT_LATERAL_FRICTION: Fixed =
    Fixed::from_raw(PHYSICS_DEFAULT_LATERAL_FRICTION_RAW);
pub const PHYSICS_DEFAULT_AERO_FRICTION_RAW: i32 = 0;
pub const PHYSICS_DEFAULT_AERO_FRICTION: Fixed =
    Fixed::from_raw(PHYSICS_DEFAULT_AERO_FRICTION_RAW);
pub const PHYSICS_DEFAULT_SHOCK_RESISTANCE_RAW: i32 = 0;
pub const PHYSICS_DEFAULT_SHOCK_RESISTANCE: Fixed =
    Fixed::from_raw(PHYSICS_DEFAULT_SHOCK_RESISTANCE_RAW);
pub const PHYSICS_GROUND_STIFFNESS_RAW: i32 = 32_768;
pub const PHYSICS_GROUND_STIFFNESS: Fixed = Fixed::from_raw(PHYSICS_GROUND_STIFFNESS_RAW);
pub const PHYSICS_VELOCITY_STOP_THRESHOLD_RAW: i32 = 66;
pub const PHYSICS_VELOCITY_STOP_THRESHOLD: Fixed =
    Fixed::from_raw(PHYSICS_VELOCITY_STOP_THRESHOLD_RAW);
pub const PHYSICS_MASS_INFANTRY_RAW: i32 = 655_360;
pub const PHYSICS_MASS_INFANTRY: Fixed = Fixed::from_raw(PHYSICS_MASS_INFANTRY_RAW);
pub const PHYSICS_MASS_DEBRIS_RAW: i32 = 1_638_400;
pub const PHYSICS_MASS_DEBRIS: Fixed = Fixed::from_raw(PHYSICS_MASS_DEBRIS_RAW);
pub const PHYSICS_MASS_VEHICLE_RAW: i32 = 3_276_800;
pub const PHYSICS_MASS_VEHICLE: Fixed = Fixed::from_raw(PHYSICS_MASS_VEHICLE_RAW);
pub const PHYSICS_MASS_AIRCRAFT_RAW: i32 = 5_242_880;
pub const PHYSICS_MASS_AIRCRAFT: Fixed = Fixed::from_raw(PHYSICS_MASS_AIRCRAFT_RAW);
```

### `PhysicsError`

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PhysicsError {
    Desynchronized,
    InvalidEntity,
    AlreadyAttached,
    InvalidMass,
    InvalidFriction,
    InvalidShockResistance,
    InvalidSnapshot,
}
```
Implements `std::fmt::Display` (clear lowercase static messages) and `std::error::Error`.

### `PhysicsConfig`

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PhysicsConfig {
    pub mass: Fixed,
    pub shock_resistance: Fixed,
    pub forward_friction: Fixed,
    pub lateral_friction: Fixed,
    pub aero_friction: Fixed,
    pub allow_bouncing: bool,
}
```
With `pub const fn with_mass(mass: Fixed) -> Self` initializing `shock_resistance = PHYSICS_DEFAULT_SHOCK_RESISTANCE`, `forward_friction = PHYSICS_DEFAULT_FORWARD_FRICTION`, `lateral_friction = PHYSICS_DEFAULT_LATERAL_FRICTION`, `aero_friction = PHYSICS_DEFAULT_AERO_FRICTION`, `allow_bouncing = false`.

### Validation helper

`fn validate_config(config: PhysicsConfig) -> Result<(), PhysicsError>`:
1. If `config.mass <= Fixed::ZERO` → `Err(PhysicsError::InvalidMass)`.
2. If `config.shock_resistance < Fixed::ZERO || config.shock_resistance > Fixed::ONE` → `Err(PhysicsError::InvalidShockResistance)`.
3. If any of `config.forward_friction`, `config.lateral_friction`, `config.aero_friction` is `< Fixed::ZERO || > Fixed::ONE` → `Err(PhysicsError::InvalidFriction)`.
4. `Ok(())`.

### `PhysicsState`

`#[derive(Clone, Debug, PartialEq, Eq)]` (does **NOT** derive `Serialize`/`Deserialize`).
Private fields: `mass: Fixed`, `velocity_xy: FixedVec2`, `velocity_z: Fixed`, `shock_resistance: Fixed`, `forward_friction: Fixed`, `lateral_friction: Fixed`, `aero_friction: Fixed`, `allow_bouncing: bool`.

Methods:
- `pub fn new(mass: Fixed) -> Result<Self, PhysicsError>` (calls `Self::from_config(PhysicsConfig::with_mass(mass))`).
- `pub fn from_config(config: PhysicsConfig) -> Result<Self, PhysicsError>` (calls `Self::with_velocity(config, FixedVec2::ZERO, Fixed::ZERO)`).
- `pub fn with_velocity(config: PhysicsConfig, velocity_xy: FixedVec2, velocity_z: Fixed) -> Result<Self, PhysicsError>` (calls `validate_config(config)?`).
- Const getters: `mass(&self) -> Fixed`, `velocity_xy(&self) -> FixedVec2`, `velocity_z(&self) -> Fixed`, `shock_resistance(&self) -> Fixed`, `forward_friction(&self) -> Fixed`, `lateral_friction(&self) -> Fixed`, `aero_friction(&self) -> Fixed`, `allow_bouncing(&self) -> bool`, `config(&self) -> PhysicsConfig`.
- `pub fn apply_force(&mut self, force_xy: FixedVec2, force_z: Fixed)`:
  - `let dv_x = force_xy.x.checked_div(self.mass).unwrap_or(Fixed::ZERO);`
  - `let dv_y = force_xy.y.checked_div(self.mass).unwrap_or(Fixed::ZERO);`
  - `let dv_z = force_z.checked_div(self.mass).unwrap_or(Fixed::ZERO);`
  - `self.velocity_xy = self.velocity_xy + FixedVec2::new(dv_x, dv_y);`
  - `self.velocity_z = self.velocity_z + dv_z;`
  (`self.mass > Fixed::ZERO` is an invariant enforced by all constructors.)
- `pub fn apply_shock(&mut self, force_xy: FixedVec2, force_z: Fixed)`:
  - `let scale = Fixed::ONE - self.shock_resistance;`
  - Single-rounding exact `i128` impulse per axis (avoids double rounding and premature clamping of `force * scale` before dividing by `mass`): `dv_axis = clamp_i32(round_half_away(i128::from(force_axis.to_raw()) * i128::from(scale.to_raw()), i128::from(self.mass.to_raw())))`.
  - `self.velocity_xy = self.velocity_xy + FixedVec2::new(dv_x, dv_y);`
  - `self.velocity_z = self.velocity_z + dv_z;`

### `pub fn integrate_physics`

```rust
fn clamp_tiny_velocity(value: Fixed) -> Fixed {
    if value.abs() < PHYSICS_VELOCITY_STOP_THRESHOLD {
        Fixed::ZERO
    } else {
        value
    }
}

/// Integrates one tick of deterministic gravity, friction, knockback, and ground bounce.
/// Returns `true` iff horizontal position or altitude changed.
pub fn integrate_physics(
    ground_z: Fixed,
    transform: &mut EntityTransform,
    physics: &mut PhysicsState,
) -> bool
```

Exact algorithm:
1. `let position = transform.position(); let altitude = transform.altitude(); let yaw = transform.yaw();`
2. `let was_airborne = altitude > ground_z;`
3. `let mut vel_xy = physics.velocity_xy; let mut vel_z = physics.velocity_z;`
4. Apply friction and gravity:
   - If `was_airborne`:
     - `let aero_keep = Fixed::ONE - physics.aero_friction;`
     - `vel_xy = vel_xy.scale(aero_keep);`
     - `vel_z = (vel_z * aero_keep) + PHYSICS_GRAVITY;`
   - Else (grounded, `altitude <= ground_z`):
     - If `physics.forward_friction == physics.lateral_friction`:
       - `vel_xy = vel_xy.scale(Fixed::ONE - physics.lateral_friction);` (zero trig drift, consistent retain-factor rounding with anisotropic branch).
     - Else (anisotropic ground friction via exact `i128` basis projection normalized by `dir_sq = cx*cx + sy*sy`, avoiding intermediate `Fixed` dot-product saturation and diagonal LUT non-unit-length amplification/sign reversal):
       - `let cx = i128::from(cos(yaw).to_raw()); let sy = i128::from(sin(yaw).to_raw());`
       - `let dir_sq = cx * cx + sy * sy;` (always `> 0` for all `u16` angles; fallback to `vel_xy` if `0`).
       - `let keep_f = i128::from((Fixed::ONE - physics.forward_friction).to_raw()); let keep_l = i128::from((Fixed::ONE - physics.lateral_friction).to_raw());`
       - `let fwd_num = vx * cx + vy * sy; let lat_num = -vx * sy + vy * cx;`
       - `let den = dir_sq * i128::from(Fixed::SCALE);`
       - `let next_vx = clamp_i32(round_half_away(fwd_num * keep_f * cx - lat_num * keep_l * sy, den));`
       - `let next_vy = clamp_i32(round_half_away(fwd_num * keep_f * sy + lat_num * keep_l * cx, den));`
       - `vel_xy = FixedVec2::new(Fixed::from_raw(next_vx), Fixed::from_raw(next_vy));`
     - `vel_z = vel_z + PHYSICS_GRAVITY;`
5. Clamp tiny velocities to zero:
   - `vel_xy = FixedVec2::new(clamp_tiny_velocity(vel_xy.x), clamp_tiny_velocity(vel_xy.y));`
   - `vel_z = clamp_tiny_velocity(vel_z);`
   (Note: `Fixed::MIN.abs()` saturates to `Fixed::MAX >= 66`, never panics.)
6. Integrate position and altitude (saturating `Fixed`/`FixedVec2` add):
   - `let next_position = position + vel_xy;`
   - `let mut next_altitude = altitude + vel_z;`
7. Ground contact & optional bounce:
   - If `next_altitude <= ground_z`:
     - `next_altitude = ground_z;`
     - If `physics.allow_bouncing && was_airborne && vel_z < Fixed::ZERO`:
       - `let rebound = (-vel_z) * PHYSICS_GROUND_STIFFNESS;`
       - `vel_z = clamp_tiny_velocity(rebound);`
     - Else:
       - `vel_z = Fixed::ZERO;`
8. Write back `physics.velocity_xy = vel_xy; physics.velocity_z = vel_z; *transform = EntityTransform::new(next_position, next_altitude, yaw);` (yaw unchanged).
9. Return `next_position != position || next_altitude != altitude`.

### `PhysicsColumns`

Mirrors `MotionColumns` generation-owned slot semantics:
- Private `#[derive(Clone, Debug, PartialEq, Eq)] struct PhysicsSlot { owner: EntityId, state: PhysicsState }`.
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct PhysicsColumns { slots: Vec<Option<PhysicsSlot>> }`.
- `impl Default for PhysicsColumns` calls `Self::new()`.
- `pub fn new() -> Self`
- `pub fn slot_count(&self) -> usize`
- `pub fn live_count(&self) -> usize` (counts all `Some` slots including inert stale entries)
- `pub fn is_empty(&self) -> bool` (`self.live_count() == 0`)
- `pub fn attach(&mut self, arena: &EntityArena, id: EntityId, physics: PhysicsState) -> Result<(), PhysicsError>`:
  1. `validate_config(physics.config())?;`
  2. If `!arena.is_alive(id)` → `Err(InvalidEntity)`.
  3. `slot_idx = usize::try_from(id.slot()).map_err(|_| InvalidEntity)?;`
  4. If `slot_idx >= arena.slot_count()` → `Err(InvalidEntity)`.
  5. If `self.slots.len() > arena.slot_count()` → `Err(Desynchronized)`.
  6. If existing entry at `slot_idx` is `Some(e)` with `e.owner == id` → `Err(AlreadyAttached)`. (Different/stale owner generation is replaced.)
  7. `self.slots.resize(arena.slot_count(), None);` store `Some(PhysicsSlot { owner: id, state: physics })`.
- `pub fn detach(&mut self, id: EntityId) -> bool`: exact-owner clear (no arena arg; clears stale entries too; returns `false` on absent/mismatched/overflowing index).
- `pub fn get(&self, arena: &EntityArena, id: EntityId) -> Option<&PhysicsState>`: requires `arena.is_alive(id)` and exact `entry.owner == id`.
- `pub fn apply_force(&mut self, arena: &EntityArena, id: EntityId, force_xy: FixedVec2, force_z: Fixed) -> Result<(), PhysicsError>`:
  1. If `self.slots.len() > arena.slot_count()` → `Err(Desynchronized)`.
  2. If `!arena.is_alive(id)` → `Err(InvalidEntity)`.
  3. Look up `slot_idx`; require `Some(Some(entry))` with `entry.owner == id`, else `Err(InvalidEntity)`.
  4. Call `entry.state.apply_force(force_xy, force_z); Ok(())`.
- `pub fn apply_shock(&mut self, arena: &EntityArena, id: EntityId, force_xy: FixedVec2, force_z: Fixed) -> Result<(), PhysicsError>`: same guards as `apply_force`, calls `entry.state.apply_shock(force_xy, force_z)`.
- `pub fn advance_all(&mut self, ground_z: Fixed, arena: &EntityArena, components: &mut EntityColumns, partition: &mut PartitionGrid) -> Result<u32, PhysicsError>`:
  1. **Mutation-free preflight** (any failure returns `Err(PhysicsError::Desynchronized)` with zero mutation):
     - `self.slots.len() == arena.slot_count()`
     - `components.slot_count() == arena.slot_count()`
     - `partition.len() == arena.live_count()`
     - For every alive `id` from `arena.iter_alive()`:
       - `let Some(transform) = components.transform(arena, id) else { return Err(Desynchronized); };`
       - `partition.cell_of(id) == Some(partition_cell_of(transform.position()))`
  2. **Integration pass** over `arena.iter_alive()` ascending:
     - Convert `id.slot()` to `usize`; skip unless `self.slots.get_mut(slot_idx)` is `Some(Some(entry))` with `entry.owner == id` (stale/mismatched-owner entries and alive entities without physics are ignored, untouched, and not counted).
     - Copy `transform`, call `let _ = integrate_physics(ground_z, &mut transform, &mut entry.state);`, write `components.set_transform(arena, id, transform).map_err(|_| Desynchronized)?`, call `if !partition.move_entity(id, transform.position()) { return Err(Desynchronized); }`, increment `processed += 1`.
  3. Return `Ok(processed)`.
- `pub fn to_snapshot(&self, arena: &EntityArena) -> PhysicsColumnsSnapshot`: converts all slots and pads trailing `None` up to `arena.slot_count()`.
- `pub fn from_snapshot(arena: &EntityArena, snap: &PhysicsColumnsSnapshot) -> Result<Self, PhysicsError>`:
  1. `snap.format_version == PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION` else `InvalidSnapshot`.
  2. `snap.slots.len() <= MAX_ENTITY_SLOTS && snap.slots.len() == arena.slot_count()` else `InvalidSnapshot`.
  3. Build `in_free: Vec<bool>` from `arena.to_snapshot().free_list`.
  4. For each `(idx, slot_snap)`:
     - `None` → push `None`.
     - `Some(s)`:
       - `s.owner_generation == 0 || s.owner_generation > arena_slot.generation` → `InvalidSnapshot`.
       - Equal generation on dead slot in `free_list` (`s.owner_generation == arena_slot.generation && !arena_slot.alive && is_reusable_dead`) → `InvalidSnapshot` (covers reusable `u32::MAX` free-list slots).
       - Strictly stale (`< current`) generations and retired non-free-list `u32::MAX` dead-slot entries accepted inert.
       - Construct `PhysicsConfig { mass, shock_resistance, forward_friction, lateral_friction, aero_friction, allow_bouncing }` from `Fixed::from_raw(...)` and call `PhysicsState::with_velocity(config, FixedVec2::new(Fixed::from_raw(s.velocity_x), Fixed::from_raw(s.velocity_y)), Fixed::from_raw(s.velocity_z)).map_err(|_| InvalidSnapshot)?`.
       - Push `Some(PhysicsSlot { owner: EntityId::new(slot_u32, s.owner_generation), state })`.
- `pub fn write_canonical(&self, arena: &EntityArena, w: &mut CanonicalWriter)`:
  - `let slot_len = self.slots.len().max(arena.slot_count());`
  - `w.write_u32(u32::try_from(slot_len).unwrap_or(u32::MAX));`
  - For `idx in 0..slot_len`:
    - `None` → `w.write_bool(false);` (1 byte)
    - `Some(entry)` → `w.write_bool(true); w.write_u32(entry.owner.generation()); w.write_i32(entry.state.mass.to_raw()); w.write_i32(entry.state.velocity_xy.x.to_raw()); w.write_i32(entry.state.velocity_xy.y.to_raw()); w.write_i32(entry.state.velocity_z.to_raw()); w.write_i32(entry.state.shock_resistance.to_raw()); w.write_i32(entry.state.forward_friction.to_raw()); w.write_i32(entry.state.lateral_friction.to_raw()); w.write_i32(entry.state.aero_friction.to_raw()); w.write_bool(entry.state.allow_bouncing);` (**38 bytes** per present slot).

### Snapshot DTOs

```rust
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhysicsSlotSnapshot {
    pub owner_generation: u32,
    pub mass: i32,
    pub velocity_x: i32,
    pub velocity_y: i32,
    pub velocity_z: i32,
    pub shock_resistance: i32,
    pub forward_friction: i32,
    pub lateral_friction: i32,
    pub aero_friction: i32,
    pub allow_bouncing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhysicsColumnsSnapshot {
    pub format_version: u32,
    pub slots: Vec<Option<PhysicsSlotSnapshot>>,
}
```

---

## 2. `crates/lc-sim/src/world.rs` edits

- Bump `pub const SNAPSHOT_FORMAT_VERSION: u32 = 6;`.
- Add `use lc_math::{CanonicalWriter, Fixed, LogicRng, xxhash64};` and `use crate::physics::{PhysicsColumns, PhysicsColumnsSnapshot, PhysicsState};`.
- Add `pub physics: PhysicsColumnsSnapshot` to `WorldSnapshot` after `motions`, before `partition`.
- Add private `physics: PhysicsColumns` to `World` after `motions`, before `partition` (initialized to `PhysicsColumns::new()` in `World::new`).
- Read-only queries:
  - `pub fn entity_physics(&self, id: EntityId) -> Option<&PhysicsState> { self.physics.get(&self.entities, id) }`
  - `pub fn physics(&self) -> &PhysicsColumns { &self.physics }`
- `to_snapshot`: `physics: self.physics.to_snapshot(&self.entities),` after `motions`.
- `from_snapshot`: validate `physics` after `motions` and before `partition`:
  `let physics = PhysicsColumns::from_snapshot(&entities, &snap.physics).map_err(|_| SnapshotError("invalid physics columns snapshot"))?;`
- `hash_state`: write `self.physics.write_canonical(&self.entities, &mut w);` right after `self.motions.write_canonical(&self.entities, &mut w);` and before `self.partition.write_canonical(&mut w);`.
- `step_tick`: in phase 6 immediately after `self.motions.advance_all(...)` and before RNG draw:
  ```rust
        let _ = self.physics.advance_all(
            Fixed::ZERO,
            &self.entities,
            &mut self.components,
            &mut self.partition,
        );
  ```

---

## 3. `crates/lc-sim/src/lib.rs` edits

Add `mod physics;` (alphabetical between `partition` and `world`) and:
```rust
pub use physics::{
    PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, PHYSICS_DEFAULT_AERO_FRICTION,
    PHYSICS_DEFAULT_AERO_FRICTION_RAW, PHYSICS_DEFAULT_FORWARD_FRICTION,
    PHYSICS_DEFAULT_FORWARD_FRICTION_RAW, PHYSICS_DEFAULT_LATERAL_FRICTION,
    PHYSICS_DEFAULT_LATERAL_FRICTION_RAW, PHYSICS_DEFAULT_SHOCK_RESISTANCE,
    PHYSICS_DEFAULT_SHOCK_RESISTANCE_RAW, PHYSICS_GRAVITY, PHYSICS_GRAVITY_RAW,
    PHYSICS_GROUND_STIFFNESS, PHYSICS_GROUND_STIFFNESS_RAW, PHYSICS_MASS_AIRCRAFT,
    PHYSICS_MASS_AIRCRAFT_RAW, PHYSICS_MASS_DEBRIS, PHYSICS_MASS_DEBRIS_RAW,
    PHYSICS_MASS_INFANTRY, PHYSICS_MASS_INFANTRY_RAW, PHYSICS_MASS_VEHICLE,
    PHYSICS_MASS_VEHICLE_RAW, PHYSICS_VELOCITY_STOP_THRESHOLD,
    PHYSICS_VELOCITY_STOP_THRESHOLD_RAW, PhysicsColumns, PhysicsColumnsSnapshot, PhysicsConfig,
    PhysicsError, PhysicsSlotSnapshot, PhysicsState, integrate_physics,
};
```

---

## 4. Compatibility edits to existing integration tests

All existing test names and assertions remain intact; only version `5 -> 6`, aligned empty `physics` snapshot fields, and inserted empty `physics` canonical bytes change:
- `p2a_entity_arena_clock.rs`: import `PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, PhysicsColumnsSnapshot`; update `SNAPSHOT_FORMAT_VERSION` check `5 -> 6`; in `attach_default_components` set `snap.physics = PhysicsColumnsSnapshot { format_version: PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, slots: vec![None; arena.slot_count()] };`.
- `p2b_components_partition.rs`: import `PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, PhysicsColumnsSnapshot`; update version `5 -> 6`; in `apply_to_world_snapshot` set `snap.physics`; in `p2b_world_hash_matches_manual_canonical_bytes` insert `[1, 0, 0, 0, 0]` after motion columns (`204 -> 209`) and `[0, 0, 0, 0]` in `expected_empty` (`118 -> 122`).
- `p2c_pathfinder.rs`: update version `5 -> 6`; insert `[0, 0, 0, 0]` after motion columns in both `expected` (`152 -> 156`) and `expected_empty` (`118 -> 122`).
- `p2e_motion_state.rs`: import `PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, PhysicsColumnsSnapshot`; update version `5 -> 6`; in `apply_motion_entity` set `snap.physics`; in `stale_world` manual setup set `stale_world.physics = PhysicsColumnsSnapshot { format_version: PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, slots: vec![None] }`; insert `[1, 0, 0, 0, 0]` after motion (`225 -> 230`).
- `p2f_motion_integration.rs`: import `PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, PhysicsColumnsSnapshot`; update version `5 -> 6`; in `apply_world_parts` set `snap.physics`; in `p2f_world_step_tick_snapshot_continuation_and_stale_motion`, set `.physics = PhysicsColumnsSnapshot { format_version: PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, slots: vec![None] }` on ALL THREE manual 1-slot setups (Part B1 `snap`, Part B2 `stale_snap`, Positive counter `positive_snap`).

---

## 5. Exact verified fixtures (independently computed Q16.16 integers)

1. **Infantry ballistic arc + ground friction** (`mass = 655_360`, defaults, `allow_bouncing = false`, origin `alt = 0, yaw = 0`, `apply_shock((100, 0), 30)` → initial `vel = (655_360, 0, 196_608)`):
   - `t=1`: `changed=true, pos=(557_060, 0), alt=131_072, vel=(557_060, 0, 131_072)`
   - `t=2`: `changed=true, pos=(1_114_120, 0), alt=196_608, vel=(557_060, 0, 65_536)`
   - `t=3`: `changed=true, pos=(1_671_180, 0), alt=196_608, vel=(557_060, 0, 0)`
   - `t=4`: `changed=true, pos=(2_228_240, 0), alt=131_072, vel=(557_060, 0, -65_536)`
   - `t=5`: `changed=true, pos=(2_785_300, 0), alt=0, vel=(557_060, 0, 0)` (crosses partition cell `(0,0) -> (1,0)`)
   - `t=6`: `changed=true, pos=(3_258_804, 0), alt=0, vel=(473_504, 0, 0)`
   - `t=7`: `changed=true, pos=(3_661_285, 0), alt=0, vel=(402_481, 0, 0)`
2. **Shock resistance**: `shock_resistance = 16_384` (0.25), `mass = 655_360` (10), `apply_shock((100, 0), 40)` → `vel = (491_520, 0, 196_608)`; `shock_resistance = Fixed::ONE` → `vel = (0, 0, 0)`.
3. **Anisotropic ground friction** (`forward_friction = 32_768` [0.5], `lateral_friction = 6_554` [0.1], `vel = (655_360, 655_360, 0)`, `alt = 0`):
   - `yaw = 0`: `changed=true, pos=(327_680, 589_820), alt=0, vel=(327_680, 589_820, 0)`
   - `yaw = 16_384`: `changed=true, pos=(589_820, 327_680), alt=0, vel=(589_820, 327_680, 0)`
4. **Airborne aero drag + bounce** (`aero_friction = 13_107` [0.2], `allow_bouncing = true`, `alt = 655_360`, `vel = (655_360, 0, 0)`):
   - `t=1`: `pos=(524_290, 0), alt=589_824, vel=(524_290, 0, -65_536)`
   - `t=5`: `pos=(1_762_463, 0), alt=0, vel=(214_752, 0, 110_154)`
   - `t=6`: `pos=(1_945_004, 0), alt=44_618, vel=(182_541, 0, 44_618)`
   - `t=8`: `pos=(2_207_864, 0), alt=0, vel=(116_827, 0, 44_705)`
   - `t=9`: `pos=(2_307_168, 0), alt=0, vel=(99_304, 0, 0)`
5. **Pure bounce** (`aero_friction = 0`, `allow_bouncing = true`, `alt = 655_360`, `vel = (0, 0, 0)`):
   - `t=1`: `pos=(0,0), alt=589_824, vel_z=-65_536`
   - `t=4`: `changed=true, alt=0, vel_z=131_072`
   - `t=5`: `changed=true, alt=65_536, vel_z=65_536`
   - `t=6`: `changed=false, alt=65_536, vel_z=0`
   - `t=7`: `changed=true, alt=0, vel_z=32_768`
   - `t=8`: `changed=false, alt=0, vel_z=0`
   - `t=9`: `changed=false, alt=0, vel_z=0`
6. **Vehicle cell crossing** (`mass = 3_276_800` [50], `pos = (2_555_904, 0)`, `alt = 0`, `yaw = 0`, `apply_force((100, 0), 0)` → `vel = (131_072, 0, 0)`):
   - `t=1`: `changed=true, pos=(2_667_316, 0), alt=0, vel=(111_412, 0, 0)` (cell `(1, 0)`).

Canonical world byte lengths:
- empty world: `122`
- p2b one-entity (motion None, physics None): `209`
- p2c manual (empty entities/motions/physics): `156`
- p2e one-entity motion-present (physics None): `230`
- p2g one-entity physics-present (motion None): `246`

---

## 6. `docs/godot-port/SIM_INVARIANTS.tsv` edits

### New rows appended (`SI-P2G-01..04`, all `in_save_snapshot=Y`, `in_state_hash=Y`, `status=landed-phase2`)
- `SI-P2G-01`: `PhysicsColumns` / `slots[i] (owner + config + presence)` — generation-owned slot invariant, padding on `to_snapshot`/`write_canonical`, `owner_generation` + `free_list` validation rules, canonical 38-byte present record after `MotionColumns` before `PartitionGrid`.
- `SI-P2G-02`: `PhysicsColumns` / `slots[i].state.velocity_xy` — Q16.16 raw `(x, y)` updated by `apply_force`/`apply_shock` and phase-6 `PhysicsColumns::advance_all` (`integrate_physics`).
- `SI-P2G-03`: `PhysicsColumns` / `slots[i].state.velocity_z` — Q16.16 raw `z` updated by `apply_force`/`apply_shock` and phase-6 `PhysicsColumns::advance_all` (`integrate_physics`).
- `SI-P2G-04`: `World` / `physics` — `WorldSnapshot.physics`, `World::hash_state` ordering after `motions` before `partition`, `SNAPSHOT_FORMAT_VERSION == 6`, phase-6 `advance_all(Fixed::ZERO, ...)` after `motions.advance_all` and before RNG draw.

### Existing rows updated (ordering / size / phase-6 / `test_ids` cells only)
- `SI-P2B-01`: `EntityColumns.slots[i].transform` — note `PhysicsColumns::advance_all` phase-6 transform updates; ordering `before MotionColumns/PhysicsColumns/PartitionGrid/tick`; append `p2g_world_step_tick_phase_six_physics_motion_bounce_and_continuation` to `test_ids`.
- `SI-P2B-05`: `PartitionGrid.cells` — note `PhysicsColumns::advance_all` phase-6 moves; ordering `written after PhysicsColumns before PathGrid/tick`; append `physics_columns_advance_all_integrates_active_and_preflight_is_atomic,p2g_world_step_tick_phase_six_physics_motion_bounce_and_continuation` to `test_ids`.
- `SI-P2B-07`: `World.components` — note `PhysicsColumns::advance_all` phase-6 transform updates; ordering `before MotionColumns/PhysicsColumns/PartitionGrid/tick/seed/rng/treasuries/commands/counters`; append `p2g_world_step_tick_phase_six_physics_motion_bounce_and_continuation` to `test_ids`.
- `SI-P2B-08`: `World.partition` — note `PhysicsColumns::advance_all` phase-6 moves; ordering `directly after PhysicsColumns::write_canonical`; append `physics_columns_advance_all_integrates_active_and_preflight_is_atomic,p2g_world_step_tick_phase_six_physics_motion_bounce_and_continuation` to `test_ids`.
- `SI-P2C-09`: `World.path_grid` — update canonical size references (`122`, `209`) and `SNAPSHOT_FORMAT_VERSION == 6`.
- `SI-P2E-01`: `MotionColumns.slots[i]` — ordering `before PhysicsColumns/PartitionGrid in World::hash_state`.
- `SI-P2E-04`: `World.motions` — ordering `before PhysicsColumns::write_canonical; SNAPSHOT_FORMAT_VERSION == 6; ... empty world 122, one-entity motion-None world 209, p2c manual 156, one-entity motion-present world 230` (keep historical P2-F note factual).

---

## 7. Required tests (exact names; 10 new Rust tests: `146 -> 156`)

### Unit tests in `crates/lc-sim/src/physics.rs` (6)
1. `physics_state_validation_defaults_and_impulses` — constants, config validation errors (`InvalidMass` for 0 and negative, `InvalidShockResistance` for -1 and `SCALE + 1`, `InvalidFriction` for each of forward/lateral/aero out of `0..=ONE`) + valid boundary counter-cases (`shock_resistance` 0 and `ONE`, frictions 0 and `ONE`, mass raw 1), `apply_force`, `apply_shock` (0%, 25%, 100% resistance), saturation extremes (`Fixed::MAX` force/vel).
2. `physics_integration_ballistic_arc_friction_and_stop_threshold` — Fixture 1 full 7-tick arc, tiny velocity clamp (`65 -> 0` vs `66 -> 66` and `-65 -> 0` vs `-66 -> -66`), resting ground no-op returns `false`, `Fixed::MIN`/`Fixed::MAX` position/velocity saturation safety.
3. `physics_integration_anisotropic_friction_aero_drag_and_bounce` — Fixtures 3 (`yaw = 0` and `16_384`), 4 (`aero = 0.2` + bounce), 5 (pure bounce), plus sub-ground clamp (`altitude < ground_z` lifted to `ground_z` with `vel_z = 0`).
4. `physics_columns_attach_detach_impulses_and_stale_ownership` — `attach`/`detach`/`get`/`apply_force`/`apply_shock`, duplicate `AlreadyAttached`, dead/stale `InvalidEntity`, desync `Desynchronized` (`slots.len() > arena.slot_count()`), stale replacement on slot reuse, `live_count`/`slot_count`/`is_empty`.
5. `physics_columns_snapshot_canonical_bytes_and_corruption` — exact hand-assembled canonical bytes for empty, padded (arena grew past `slots`), present (38-byte record), and stale slots; root `PhysicsColumnsSnapshot` accepts unknown JSON field, nested `PhysicsSlotSnapshot` rejects unknown JSON field; corruption matrix (`format_version != 1`, slot count mismatch, `> MAX_ENTITY_SLOTS`, `owner_generation == 0`, `> current`, dead free-list equal gen incl. reusable `u32::MAX` free-list slot, invalid mass/friction/shock_resistance); positive retired non-free-list `u32::MAX` dead-slot stale entry accepted inert.
6. `physics_columns_advance_all_integrates_active_and_preflight_is_atomic` — active integration + Fixture 6 vehicle cell crossing + stale/absent entity preservation; positive counter-case; atomic zero-mutation preflight matrix covering all 5 guards (physics slot length mismatch [short/long/empty], components slot length mismatch, partition length mismatch [short/extra], partition cell mismatch [wrong id / moved transform], missing transform on reused alive slot), asserting full before/after snapshots and canonical bytes unchanged and slot 0 untouched.

### Integration tests in `crates/lc-sim/tests/p2g_physics.rs` (4)
7. `p2g_world_snapshot_and_hash_cover_physics` — `SNAPSHOT_FORMAT_VERSION == 6`, empty world, populated physics roundtrip + JSON roundtrip, hash sensitivity for every physics field (`mass`, `velocity_x`, `velocity_y`, `velocity_z`, `shock_resistance`, `forward_friction`, `lateral_friction`, `aero_friction`, `allow_bouncing`, slot removal).
8. `p2g_world_hash_matches_manual_canonical_bytes_with_physics` — exact 246-byte one-entity physics-present (motion None) manual byte vector and exact 122-byte empty world manual byte vector verified against `xxhash64(0x4C43_2026_0001_0001, &bytes)`.
9. `p2g_world_snapshot_validation_rejects_physics_inconsistency` — bad `format_version`, slot count mismatch, invalid mass/friction/shock_resistance, dead equal-gen free-list owner, future gen owner, nested unknown JSON field; positive root unknown JSON field + valid stale dead slot.
10. `p2g_world_step_tick_phase_six_physics_motion_bounce_and_continuation` — multi-tick World phase-6 test with: (a) ballistic infantry crossing cell `(0,0) -> (1,0)` (Fixture 1), (b) pure bounce entity (Fixture 5), (c) combined motion + physics entity (both `motions.advance_all` and `physics.advance_all` act in order in phase 6), (d) stale dead-slot and live mismatched-owner physics entries untouched, (e) RNG draw parity vs `LogicRng::from_seed(42)`, (f) mid-arc JSON snapshot continuation matching uninterrupted run across 40 ticks with scripted `SimCommand`s.
