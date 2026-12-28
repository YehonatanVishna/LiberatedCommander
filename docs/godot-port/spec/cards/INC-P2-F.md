# Spec Card `INC-P2-F` — Deterministic Motion Integrator and World Phase-6 Wiring

- **id:** `INC-P2-F`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat)
- **title:** `lc-sim` deterministic fixed-point motion integrator (`integrate_motion`, `MOTION_ARRIVAL_RADIUS`, braking-distance speed limit), `MotionColumns::advance_all` (mutation-free preflight, ascending-slot active integration, partition-cell moves), `EntityColumns::set_transform`, and `World::step_tick` phase-6 movement wiring (no snapshot format change)
- **depends_on:** `INC-P2-A` (`EntityArena`, `EntityId`), `INC-P2-B` (`EntityColumns`, `EntityTransform`, `PartitionGrid`, `partition_cell_of`, `World` snapshot/hash), `INC-P2-E` (`LocomotorKind`/`LocomotorProfile`, `MotionState`, `MotionColumns`, `SNAPSHOT_FORMAT_VERSION == 5`), `INC-C3`/`INC-P2-B` (`DamageableState::damage_state`, `BodyDamageState`), `lc-math` `Fixed`/`Angle`/`FixedVec2`/`sin`/`cos`/`atan2`/`isqrt_u128`
- **non-goals:** **no** snapshot DTO/format changes, **no** `SNAPSHOT_FORMAT_VERSION` bump (stays `5`), **no** new persisted fields, **no** new `MotionError`/`EntityColumnsError` variants, **no** `MotionColumns::attach`/`detach`/`get`/snapshot semantics changes, **no** terrain heightmap/altitude integration (altitude is copied unchanged), **no** separation/collision avoidance, gravity, physics knockback, turret facing, path-result-to-motion wiring, new `SimCommand`/`PlayerCommand` variants, public `World` spawn/despawn/order mutators, `lc-data` dependency/runtime JSON parsing in `lc-sim`, or Godot/network changes.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-sim/src/components.rs` (**EDIT** — add `EntityColumns::set_transform` and one unit test `entity_columns_set_transform_updates_transform_and_fails_closed`; keep every existing item and existing test unchanged).
2. `crates/lc-sim/src/motion.rs` (**EDIT** — add `MOTION_ARRIVAL_RADIUS_RAW`, `MOTION_ARRIVAL_RADIUS`, private `braking_speed_limit`, public `integrate_motion`, `MotionColumns::advance_all`, and unit tests listed in section 7; keep existing items/tests unchanged).
3. `crates/lc-sim/src/world.rs` (**EDIT** — only the phase-6 call in `World::step_tick` per section 3; keep all inline test bodies and assertions unchanged; no snapshot/version/query changes).
4. `crates/lc-sim/src/lib.rs` (**EDIT** — add `MOTION_ARRIVAL_RADIUS`, `MOTION_ARRIVAL_RADIUS_RAW`, `integrate_motion` to the existing `pub use motion::{...}` block; keep all existing modules/exports unchanged).
5. `crates/lc-sim/tests/p2f_motion_integration.rs` (**new** integration tests).
6. `docs/godot-port/SIM_INVARIANTS.tsv` (**EDIT** — exact cell edits in section 6 only; preserve header, row order, 11 tab-separated columns, pure LF, trailing newline).

## NEVER-EDIT / locked files

- `crates/lc-sim/src/locomotor.rs`, `entity.rs`, `partition.rs`, `combat.rs`, `clock.rs`, `path_grid.rs`, `path_ops.rs`, `pathfinder.rs`; `crates/lc-math/**`, `crates/lc-data/**`, `crates/lc-net/**`, `crates/lc-gdext/**`, `crates/lc-soak/**`; all `Cargo.toml`/`Cargo.lock` (no new dependencies; `lc-math`, `serde` and dev-dep `serde_json` already present).
- `docs/godot-port/LOCKED_ORACLES.json`, all hash-locked oracle files, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this already-committed card), all other spec cards/oracles, `LICENSE.md`, `tools/**`, `scripts/**`, `godot/**`, existing tests `crates/lc-sim/tests/p2a_entity_arena_clock.rs`, `p2b_components_partition.rs`, `p2c_pathfinder.rs`, `p2d_path_ops.rs`, `p2e_motion_state.rs`, `c3_damage_golden.rs`. (No compatibility edits are needed in any existing test because the snapshot format stays `5` and phase 6 is a no-op for worlds with empty motions.)

## Hard rules (machine gates enforce)

- **Do NOT run `cargo`, `rustc`, `rustfmt`, `clippy`, or `git`.** Orchestrator runs all builds/tests/rustfmt/commits serially after you finish.
- Non-test code in `lc-sim`: zero floats (`f32`/`f64` tokens or float literals — no decimal points in numeric literals), zero `HashMap`/`HashSet`, zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`/`Instant`/`SystemTime`, zero `std::fs` (also forbidden in tests by Clippy `disallowed_methods`), zero `.unwrap()`/`.expect(` in non-test code. Use `Result`/`Option` + `match`/`if let`/`?`.
- Avoid narrowing/raw `as` casts: use `i64::from`, `i32::try_from`, `u32::try_from`, `usize::try_from`, `u128::from(u32::try_from(...))` etc. with typed fallbacks/errors; no enum-to-integer `as` needed. Clippy `-D warnings` must be clean on all targets (watch `manual_unwrap_or`, `needless_range_loop`, `redundant_closure`, `too_many_arguments`, `bool_to_int_with_if`, `comparison_chain`, `unused_imports`).
- Debug vs release must behave identically: no unchecked overflow on any input (including `i32::MIN`/`i32::MAX` positions and raw values, saturated `FixedVec2` subtraction, 256 waypoints, huge braking distance). `u128` widening before `2 * braking * distance`; `Fixed` add/sub/mul already saturate. Never divide by an unchecked zero.
- SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` at top of every new Rust file. Pure LF line endings, no trailing whitespace, `cargo fmt --all -- --check` clean. No `todo!()`/`unimplemented!()`/dummy success/paragraph excuse comments. Every private helper must be used.
- Tests must not be tautological: exact fixture numbers below are asserted as exact raw values (never built by calling the production function under test); negative tests assert a valid counter-case passes and mutation-free preflight tests compare complete before/after snapshots; tests return `Result<(), String>` and use `map_err(|e| e.to_string())?`; no `std::fs`, no floats, no `.unwrap()`/`.expect(` in new tests.

## Clean-room / spec references

- `PLAN.md` §7.2 lines 292–295: phase 6 "Movement & physics integration" — "Follow current path waypoints with locomotor turn-rate/speed/accel limits"; local separation/physics knockback deferred.
- `PLAN.md` §7.4 line 323: `LocomotorDef` + per-entity `Motion { vel, heading: Angle, current_speed }`.
- `PORTING.md` §2 rules 1–6: Q16.16 `Fixed` saturating add/sub/mul, `Angle` u16 binary angles (`advance_toward` never overshoots), speed = `units/sec / 30` per tick, acceleration = `units/s^2 / 900` per tick^2, angular rate converted per tick, squared distances in `i128`/integer `isqrt` (never `Fixed`).
- `docs/godot-port/SPEC_FREEZE.md` lines 1041–1042 + `crates/lc-data/tests/fixtures/data/locomotors.data`: 7 locomotor profiles already converted in `INC-P2-E` (`locomotor.rs`); this increment consumes `profile.speed`, `speed_damaged`, `min_speed`, `min_turn_speed`, `turn_rate`, `turn_rate_damaged`, `acceleration`, `braking`.
- Legacy clean-room context (not exact parity; simplified deterministic integrator defined below): `GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Locomotor.cpp` `getMaxSpeedForCondition` (lines 868–882, damaged speed), `getMaxTurnRate` (lines 903–920), `getBraking` (939–947), `locoUpdate_moveTowardsPosition` acceleration/braking and stay-at-min-speed behavior (lines 990–1001, 1349–1373), treaded/wheeled braking curves (1274–1383, 1388–1600). The Rust rules in this card are authoritative over legacy x87/physics details.
- `REVIEW_RULES.md` current numbering: Rule 3 scope, Rule 8 no silent failure on internal invariants, Rule 9 zero floats, Rule 10 no unordered collections/interior mutability, Rule 12 panic-free sim, Rule 13 debug/release equivalence, Rule 14 rounding symmetry, Rule 17 `SIM_INVARIANTS.tsv` parity, Rule 18 World façade boundary, Rule 32 snapshot contracts total over reachable API states.

---

## 1. `crates/lc-sim/src/components.rs` edits

Add this method to `impl EntityColumns` (keep all existing methods unchanged):

```rust
pub fn set_transform(
    &mut self,
    arena: &EntityArena,
    id: EntityId,
    transform: EntityTransform,
) -> Result<(), EntityColumnsError>
```

Exact semantics (fail-closed, never partially mutates any slot; every failure returns `Err(EntityColumnsError::Desynchronized)`):
1. If `self.slots.len() != arena.slot_count()` → `Err(Desynchronized)`.
2. If `!arena.is_alive(id)` → `Err(Desynchronized)` (covers stale/wrong generation/dead/out-of-range slot ids).
3. `let slot_idx = usize::try_from(id.slot()).map_err(|_| EntityColumnsError::Desynchronized)?;`
4. `let Some(slot) = self.slots.get_mut(slot_idx) else { return Err(Desynchronized); }; let Some(slot) = slot.as_mut() else { return Err(Desynchronized); };`
5. Assign `slot.transform = transform; Ok(())`. Only the transform changes; `owner`, `template_index`, `health` are preserved. `set_transform` does not touch `EntityArena` or `PartitionGrid` (the caller updates partition membership).

`EntityTransform` and `EntityColumnsError` already exist; no new public items or derives are added.

---

## 2. `crates/lc-sim/src/motion.rs` edits (exact API & semantics)

Add imports (combine with existing imports, keep existing ones used):
`lc_math::{Angle, CanonicalWriter, Fixed, FixedVec2, atan2, cos, isqrt_u128, sin}`,
`crate::combat::BodyDamageState`,
`crate::components::{EntityColumns, EntityTransform}`,
`crate::partition::{PartitionGrid, partition_cell_of}` (alongside existing `EntityArena`/`EntityId`/`MAX_ENTITY_SLOTS`/`LocomotorKind`/serde imports). Test module may additionally import `crate::combat::{ArmorId, DamageableState}`, `crate::components::EntityColumnsSnapshot`, `crate::partition::{PartitionCell, PartitionGrid}` and existing entity snapshot helpers.

### Constants

```rust
/// Arrival radius for popping reached front waypoints: 1 world unit in Q16.16.
pub const MOTION_ARRIVAL_RADIUS_RAW: i32 = 65_536;
pub const MOTION_ARRIVAL_RADIUS: Fixed = Fixed::from_raw(MOTION_ARRIVAL_RADIUS_RAW);
```

### Private helper `braking_speed_limit`

```rust
/// Maximum speed from which the profile can brake to rest within `distance`:
/// floor(sqrt(2 * braking * distance)) in Q16.16 raw units; zero/negative braking is unlimited.
fn braking_speed_limit(braking: Fixed, distance: Fixed) -> Fixed
```

Exact rules:
1. `let braking_raw = braking.to_raw().max(0);` If `braking_raw == 0` → return `Fixed::MAX` (cannot brake → no limit).
2. `let distance_raw = distance.to_raw().max(0);` (negative distance treated as 0).
3. Widen before multiplying: `let braking_w = u128::from(u32::try_from(braking_raw).unwrap_or(0)); let distance_w = u128::from(u32::try_from(distance_raw).unwrap_or(0)); let radicand = 2_u128.saturating_mul(braking_w).saturating_mul(distance_w);`
4. `let root = isqrt_u128(radicand); let raw = i32::try_from(root).unwrap_or(i32::MAX); Fixed::from_raw(raw)`.
5. Exact fixture values: `(braking_raw, distance_raw) -> raw`:
   - `(7282, 0) -> 0`; `(7282, 65_537) -> 30_894`; `(7282, 100_000) -> 38_162`; `(7282, 131_072) -> 43_691`; `(7282, 200_000) -> 53_970`; `(7282, 1_000_000) -> 120_681`;
   - `(10_194, 131_200) -> 51_719`; `(10_194, 200_000) -> 63_856`; `(10_194, 1_000_000) -> 142_786`;
   - `(1, 2_147_483_647) -> 65_535`; `(i32::MAX, i32::MAX) -> i32::MAX` (clamped `Fixed::MAX`);
   - `braking_raw = 0` or negative (e.g. `Fixed::ZERO`, `Fixed::from_raw(-1)`) → `Fixed::MAX` regardless of distance; positive braking with negative or zero distance → `Fixed::ZERO`.

### `pub fn integrate_motion`

```rust
/// Integrates one tick of deterministic waypoint-following motion into `transform`/`motion`.
/// Returns `true` iff the entity's horizontal position changed.
pub fn integrate_motion(
    damaged: bool,
    transform: &mut EntityTransform,
    motion: &mut MotionState,
) -> bool
```

Exact algorithm (sequential; all `Fixed`/`Angle` operations use existing saturating/wrapping semantics):
1. `let profile = motion.locomotor.profile(); let max_speed = profile.effective_speed(damaged); let min_speed = profile.min_speed.min(max_speed);`
2. `let mut position = transform.position(); let mut yaw: Angle = transform.yaw();`
3. **Arrival pop** (against pre-move `position`, before any movement):
   While `motion.waypoints.first()` is `Some(&front)` and `position.dist(front) <= MOTION_ARRIVAL_RADIUS`: remove that front waypoint (index 0; remaining waypoints keep FIFO order). Stop when empty or front is farther than `MOTION_ARRIVAL_RADIUS`. (Multiple consecutive reachable waypoints are all popped in the same tick; each check uses the same pre-move position.)
4. **Desired speed & yaw update**:
   - If `motion.waypoints.first()` is `None` (no remaining waypoints): `desired_speed = min_speed`; `yaw` is unchanged.
   - If `Some(&target)`:
     - `let delta = target - position;` (saturating `FixedVec2` subtraction).
     - `let desired_yaw = atan2(delta.y, delta.x);` (`lc_math::atan2(y, x)`).
     - Turn only when the **starting** `motion.current_speed >= profile.min_turn_speed` (the speed gate uses `current_speed` before step 5's speed update):
       `yaw = yaw.advance_toward(desired_yaw, profile.effective_turn_rate(damaged).to_raw());`
       Otherwise `yaw` is unchanged.
     - `let limit = braking_speed_limit(profile.braking, position.dist(target));`
     - `desired_speed = limit.max(min_speed).min(max_speed);`
5. **Speed update toward desired (no overshoot)**:
   - If `motion.current_speed < desired_speed`: `motion.current_speed = (motion.current_speed + profile.acceleration).min(desired_speed);` (saturating `Fixed` add, then clamp)
   - Else if `motion.current_speed > desired_speed`: `motion.current_speed = (motion.current_speed - profile.braking).max(desired_speed);` (saturating `Fixed` sub, then floor)
   - Else unchanged. (Note `profile.braking` may be zero only in synthetic table values; the real 7 profiles all have positive braking; `braking_speed_limit` handles zero defensively.)
6. **Movement** using the updated `motion.current_speed` and updated `yaw`:
   `let direction = FixedVec2::new(cos(yaw), sin(yaw)); let next_position = position + direction.scale(motion.current_speed);`
7. Write back `*transform = EntityTransform::new(next_position, transform.altitude(), yaw);` (altitude copied unchanged).
8. Return `next_position != position` (position changed by this tick; yaw/speed-only changes and saturating position clamp to the identical value return `false`).

No other state changes: `motion.locomotor` unchanged, waypoint elements/order unchanged except pops, `current_speed` stays `>= 0` and `<= max_speed_bound()` (see invariants below).

### `MotionColumns::advance_all`

```rust
pub fn advance_all(
    &mut self,
    arena: &EntityArena,
    components: &mut EntityColumns,
    partition: &mut PartitionGrid,
) -> Result<u32, MotionError>
```

Exact semantics:
1. **Mutation-free preflight** (do all checks before any mutation; any failure returns `Err(MotionError::Desynchronized)` and leaves `self`, `components`, `partition`, `arena` byte-for-byte unchanged):
   - `self.slots.len() == arena.slot_count()`
   - `components.slot_count() == arena.slot_count()`
   - `partition.len() == arena.live_count()`
   - For every alive `id` from `arena.iter_alive()` (ascending slot order):
     - `components.transform(arena, id).is_some()` (transform exists)
     - `components.health(arena, id).is_some()` (health exists)
     - `partition.cell_of(id) == Some(partition_cell_of(transform.position()))`
2. **Integration pass** iterating `arena.iter_alive()` in ascending `EntityId` (slot) order:
   - Convert `id.slot()` to `usize`; look up `self.slots` entry. Unless the entry is `Some(entry)` with `entry.owner == id` (active attached motion owned by this exact live generation), skip it: alive entities without an active motion entry and stale/mismatched-owner entries are ignored, never mutated, and never counted.
   - For an active entry:
     - `damaged = components.health(arena, id).damage_state() != BodyDamageState::Pristine` (any of `Damaged`, `ReallyDamaged`, `Rubble` counts as damaged; `Pristine` is undamaged; effectively-dead/alive entities are not filtered in this increment).
     - Copy `transform` (public `EntityTransform` is `Copy`), call `integrate_motion(damaged, &mut transform, &mut entry.state)` (ignore the bool return).
     - Write back via `components.set_transform(arena, id, transform)`.
     - Update spatial membership via `partition.move_entity(id, transform.position())` (same-cell position may be a no-op returning `true`; crossing cells moves the entity deterministically). No other partition/slot mutation.
     - Increment the processed counter by 1.
   - Any defensive mid-loop failure (`set_transform`/`move_entity` returning error/false, or conversion/lookup failure) returns `Err(MotionError::Desynchronized)`; preflight guarantees these are unreachable for consistently aligned state (all invariants are checked before the first mutation).
3. Return `Ok(processed)` where `processed: u32` is the number of active motion entries integrated this call (stale/mismatched-owner slots and entities without motion are not counted; maximum is `MAX_ENTITY_SLOTS`, well within `u32`).
4. Stale slots (`Some(entry)` with owner not equal to any alive id, including dead/reused slots) remain untouched in `MotionColumns`, preserved by snapshot/canonical bytes (rule 32 / P2-E contract). No slot is created, removed, resized, or re-owned.
5. Active motion state mutations remain within existing `MotionState` invariants: `current_speed` in `0..=profile.max_speed_bound()`, `waypoints.len() <= MAX_MOTION_WAYPOINTS` (only pops allowed). Speed invariant proof: `desired_speed <= max_speed = effective_speed(damaged) <= max_speed_bound()`, and speed moves toward desired by non-negative `acceleration`/`braking` without overshoot; starting speed is already `>= 0` and `<= max_speed_bound()`, so the result stays in range.

---

## 3. `crates/lc-sim/src/world.rs` edits

- **No changes** to `SNAPSHOT_FORMAT_VERSION` (stays `5`), `WorldSnapshot`, `World` fields, `to_snapshot`, `from_snapshot`, `hash_state`, query methods, or existing inline tests.
- In `World::step_tick`, after the phase-5 pathfinder block and before the RNG advance comment/`self.rng.next_u64()`, insert:

```rust
        // Phase 6 (Movement): integrate active motion state and update transforms/partition cells.
        let _ = self
            .motions
            .advance_all(&self.entities, &mut self.components, &mut self.partition);
```

- Rationale for `let _`: every `World` is constructible only via `World::new` (empty aligned state) or `World::from_snapshot` (which validates arena/components/motions/partition/path state and all cross-checks), so `advance_all` preflight cannot fail for any reachable `World`; this mirrors the existing phase-5 `let _ = self.pathfinder.process_tick(...)` pattern. The phase runs after phase 5 and before the per-tick RNG draw and `tick` increment.
- World snapshot/canonical byte layouts are unchanged (`empty world 118`, one-entity motion-None world `204`, p2c manual `152`, one-entity motion-present world `225` from P2-E still exact). `World::from_snapshot` still validates the same fields; post-step worlds remain restorable because `advance_all` updates transform and partition atomically and keeps motion state valid.
- `lc-soak` hash-trace world has no entities/motions, so phase 6 is a no-op and its hash trace remains byte-identical in debug/release.

---

## 4. `crates/lc-sim/src/lib.rs` edits

Update the existing `pub use motion::{...};` block to include the three new public items (keep all existing re-exports unchanged; formatting by rustfmt):

```rust
pub use motion::{
    MAX_MOTION_WAYPOINTS, MOTION_ARRIVAL_RADIUS, MOTION_ARRIVAL_RADIUS_RAW,
    MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION, MotionColumns, MotionColumnsSnapshot, MotionError,
    MotionSlotSnapshot, MotionState, MotionWaypointSnapshot, integrate_motion,
};
```

`EntityColumns::set_transform` and `MotionColumns::advance_all` are methods on already re-exported types; no additional module/import changes.

---

## 5. Snapshot / canonical compatibility

- **No snapshot format changes**; no edits to `p2a_entity_arena_clock.rs`, `p2b_components_partition.rs`, `p2c_pathfinder.rs`, `p2d_path_ops.rs`, `p2e_motion_state.rs`, or `c3_damage_golden.rs`.
- Existing canonical byte lengths and manual hashes remain exactly as P2-E left them (`SNAPSHOT_FORMAT_VERSION == 5`).
- Phase 6 only mutates existing persisted/hashed fields: `EntityColumns.slots[i].transform`, `MotionColumns.slots[i].state.current_speed`, `MotionColumns.slots[i].state.waypoints`, and `PartitionGrid.cells/locations` (derived `locations` stays the documented P2-B Rule 17 N/N cache).

---

## 6. `SIM_INVARIANTS.tsv` edits (exact cell edits; preserve all other cells/rows/tabs)

No new rows are added (no new mutable fields or snapshot fields; new constants only). Apply these exact cell updates (all `test_ids` must remain exact Rust `fn` names; append with a leading comma to the existing `test_ids` list):

1. **`SI-P2B-01`** (`EntityColumns.slots[i].transform`):
   - `mutated_in_tick_phase`: replace `spawn/despawn component lifecycle (world setup and future spawn/death phases 1/9); snapshot restore` with `spawn/despawn component lifecycle (world setup and future spawn/death phases 1/9); EntityColumns::set_transform updates transforms of active entities during MotionColumns::advance_all (World phase 6 movement integration); snapshot restore`.
   - `ordering_rule`: replace `written after EntityArena and before PartitionGrid/tick in World::hash_state` with `written after EntityArena and before MotionColumns/PartitionGrid/tick in World::hash_state`.
   - `test_ids`: append `,entity_columns_set_transform_updates_transform_and_fails_closed,p2f_world_step_tick_phase_six_integrates_active_motions,p2f_world_step_tick_arrival_pop_jet_min_speed_and_rng_draw,p2f_world_step_tick_snapshot_continuation_and_stale_motion`.
2. **`SI-P2B-05`** (`PartitionGrid.cells`):
   - `mutated_in_tick_phase`: replace `insert/remove/move_entity spatial membership updates (future partition phase 7); snapshot restore` with `insert/remove/move_entity spatial membership updates (world setup, World phase 6 MotionColumns::advance_all moves active entities between cells, future partition phase 7); snapshot restore`.
   - `test_ids`: append `,motion_columns_advance_all_integrates_active_and_moves_partition,motion_columns_advance_all_preflight_failures_are_atomic,p2f_world_step_tick_phase_six_integrates_active_motions`.
3. **`SI-P2B-07`** (`World.components`):
   - `mutated_in_tick_phase`: replace `spawn/despawn component lifecycle (world setup and future spawn/death phases 1/9); snapshot restore` with `spawn/despawn component lifecycle (world setup and future spawn/death phases 1/9); EntityColumns::set_transform updates active transforms in MotionColumns::advance_all (World phase 6 movement integration); snapshot restore`.
   - `test_ids`: append `,entity_columns_set_transform_updates_transform_and_fails_closed,p2f_world_step_tick_phase_six_integrates_active_motions,p2f_world_step_tick_arrival_pop_jet_min_speed_and_rng_draw,p2f_world_step_tick_snapshot_continuation_and_stale_motion`.
4. **`SI-P2B-08`** (`World.partition`):
   - `mutated_in_tick_phase`: replace `spawn/despawn component lifecycle + future partition occupancy phase 7; snapshot restore` with `spawn/despawn component lifecycle, PartitionGrid::move_entity calls from MotionColumns::advance_all in World phase 6, future partition occupancy phase 7; snapshot restore`.
   - `test_ids`: append `,motion_columns_advance_all_integrates_active_and_moves_partition,motion_columns_advance_all_preflight_failures_are_atomic,p2f_world_step_tick_phase_six_integrates_active_motions`.
5. **`SI-P2E-02`** (`MotionColumns.slots[i].state.current_speed`):
   - `mutated_in_tick_phase`: replace `set only by MotionState constructor / snapshot restore in this increment (World phase 6 integrator mutation lands in INC-P2-F); immutable while attached` with `MotionState constructor / snapshot restore; MotionColumns::advance_all calls integrate_motion to update current_speed for active entries (owner == alive EntityId) in World phase 6 movement integration; stale/mismatched-owner entries are never mutated`.
   - `ordering_rule`: append `; integrate_motion moves current_speed toward desired_speed by acceleration (up) or braking (down) without overshoot and clamps desired_speed to [min_speed, effective_speed(damaged)], so current_speed always stays in 0..=max_speed_bound() (during a damaged transition deceleration may leave current_speed > effective_speed(damaged) until braking catches up)`.
   - `test_ids`: append `,braking_speed_limit_zero_negative_and_saturation,motion_integration_pop_arrival_and_empty_waypoints,motion_integration_turn_gate_acceleration_and_braking_limit,motion_integration_damaged_stats_saturation_and_altitude,motion_columns_advance_all_integrates_active_and_moves_partition,p2f_world_step_tick_phase_six_integrates_active_motions,p2f_world_step_tick_arrival_pop_jet_min_speed_and_rng_draw,p2f_world_step_tick_snapshot_continuation_and_stale_motion`.
6. **`SI-P2E-03`** (`MotionColumns.slots[i].state.waypoints`):
   - `mutated_in_tick_phase`: replace `set by MotionState constructor / snapshot restore in this increment (World phase 6 popping lands in INC-P2-F); immutable while attached` with `MotionState constructor / snapshot restore; MotionColumns::advance_all calls integrate_motion to pop reached front waypoints (position.dist(front) <= MOTION_ARRIVAL_RADIUS) for active entries in World phase 6 movement integration; stale/mismatched-owner entries are never mutated`.
   - `test_ids`: append `,motion_integration_pop_arrival_and_empty_waypoints,motion_integration_turn_gate_acceleration_and_braking_limit,motion_columns_advance_all_integrates_active_and_moves_partition,p2f_world_step_tick_phase_six_integrates_active_motions,p2f_world_step_tick_arrival_pop_jet_min_speed_and_rng_draw,p2f_world_step_tick_snapshot_continuation_and_stale_motion`.
7. **`SI-P2E-04`** (`World.motions`):
   - `mutated_in_tick_phase`: replace `attach/detach only through standalone MotionColumns + World snapshot restore in this increment; World::step_tick does not mutate motions yet (phase 6 wiring lands in INC-P2-F); snapshot restore` with `attach/detach through standalone MotionColumns, World snapshot restore, and World::step_tick phase 6 self.motions.advance_all(&self.entities, &mut self.components, &mut self.partition) after phase-5 Pathfinder::process_tick and before RNG draw (preflight failures return Desynchronized mutation-free; unreachable for validated World state and ignored with let _ like phase 5); snapshot restore`.
   - `ordering_rule`: append `; INC-P2-F adds no snapshot/canonical fields and keeps SNAPSHOT_FORMAT_VERSION == 5 (phase 6 mutates existing motion/transform/partition fields only)`.
   - `test_ids`: append `,motion_columns_advance_all_integrates_active_and_moves_partition,motion_columns_advance_all_preflight_failures_are_atomic,p2f_world_step_tick_phase_six_integrates_active_motions,p2f_world_step_tick_arrival_pop_jet_min_speed_and_rng_draw,p2f_world_step_tick_snapshot_continuation_and_stale_motion`.

Do not edit `SI-P2E-01` or any other existing cell/row. Do not add new rows.

---

## 7. Required tests (exact names; all 10 new tests)

All tests use typed assertions, `Result<(), String>` with `?`/`map_err`, no `std::fs`, no floats, no `.unwrap()`/`.expect(`; compare `Fixed`/`Angle` via `.to_raw()` and construct expected values with `Fixed::from_raw(...)`/`Angle::from_raw(...)` (no `Fixed == i32` comparisons). Every negative/mutation test also verifies a valid counter-case succeeds. New test imports must be used (Clippy `-D warnings`).

### Unit test in `crates/lc-sim/src/components.rs` (`#[cfg(test)] mod tests`)

1. **`entity_columns_set_transform_updates_transform_and_fails_closed`**:
   - Build arena+columns; spawn id0 = `(0,1)` at `t0 = EntityTransform::new(FixedVec2::new(Fixed::from_raw(10), Fixed::from_raw(20)), Fixed::from_raw(30), Angle::from_raw(40))`, owner 1, template 11, health `DamageableState::new(Fixed::from_int(100), Fixed::from_int(100), ArmorId::ArmorDefault)?`; spawn id1 = `(1,1)` at `t1` (distinct position/altitude/yaw, owner 2, template 22, health `new(Fixed::from_int(50), Fixed::from_int(50), ArmorId::ArmorDefault)?`).
   - `set_transform(&arena, id0, t_new)` where `t_new = EntityTransform::new(FixedVec2::new(Fixed::from_raw(100), Fixed::from_raw(200)), Fixed::from_raw(300), Angle::from_raw(400))` → `Ok(())`; assert `columns.transform(&arena, id0) == Some(&t_new)`; owner still 1, template 11, health unchanged; id1 transform/owner/template/health unchanged.
   - Error cases each assert `Err(EntityColumnsError::Desynchronized)` plus `columns.to_snapshot()` and `arena.to_snapshot()` unchanged: stale gen `EntityId::new(0, 2)`; out-of-range slot `EntityId::new(99, 1)` with `arena` slot_count 2 (capture baseline first); after `columns.despawn(&mut arena, id1)` (slot1 dead gen 2 in free_list, columns slot1 None), `set_transform(&arena, id1, t_new)` → Err and snapshots unchanged; then grow arena past columns: `let reused = arena.alloc()?` equals `EntityId::new(1, 2)` (pops free-list slot1; `arena.slot_count()` stays 2), then `let extra = arena.alloc()?` equals `EntityId::new(2, 1)` (appends slot 2; `arena.slot_count() == 3` vs columns 2); capture baseline and `set_transform(&arena, id0, t_new)` → Err(Desynchronized), columns/arena snapshots unchanged. Positive counter: id1 still updateable before despawn, and id0's successful `t_new` update remains visible after the failed attempts.

### Unit tests in `crates/lc-sim/src/motion.rs` (`#[cfg(test)] mod tests`)

Helper functions may be added in the test module to build arena/columns/partition/motions and capture before-state; all production helpers remain private and used.

2. **`motion_integration_pop_arrival_and_empty_waypoints`**:
   - Assert `MOTION_ARRIVAL_RADIUS_RAW == 65_536`, `MOTION_ARRIVAL_RADIUS.to_raw() == 65_536`, `MOTION_ARRIVAL_RADIUS == Fixed::from_raw(65_536)`.
   - (a) Tank at origin yaw 0 altitude `Fixed::from_int(5)` (raw 327_680), motion `MotionState::new(Tank, vec![FixedVec2::new(Fixed::from_raw(65_536), Fixed::ZERO)])?` (speed 0): `integrate_motion(false, &mut transform, &mut motion)` returns `false`; position `FixedVec2::ZERO`; altitude raw 327_680; yaw 0; waypoints empty; speed raw 0.
   - (b) Tank at origin yaw 0 altitude 0, motion `new(Tank, vec![FixedVec2::new(Fixed::from_raw(65_537), Fixed::ZERO)])?`: returns `true`; waypoints len 1 (front x raw 65_537); yaw 0; speed raw 5_097; position `(5_097, 0)` (limit at 65_537 is 30_894 so acceleration 5_097 applies, not limit-clamped below acceleration).
   - (c) Consecutive pops against pre-move position: Tank at origin yaw 0, speed 0, waypoint list `[(65_536, 0), (0, 65_536), (65_537, 0)]` (raw coordinates): returns `true`; first two popped, remaining len 1 with front `(65_537, 0)`; yaw 0; speed raw 5_097; position `(5_097, 0)`.
   - (d) Empty waypoints with nonzero yaw: Tank at origin yaw `Angle::from_raw(12_345)`, speed 0, `new(Tank, vec![])`: returns `false`; position unchanged; yaw still 12_345; speed 0.
   - (e) Empty waypoints with speed 10_000 Tank yaw 0: desired 0; speed = `10_000 - 7_282 = 2_718`; position `(2_718, 0)`; returns `true`; yaw 0.
   - (f) Exact braking to zero: Tank yaw 0 speed `Fixed::from_raw(7_282)`, empty waypoints: speed becomes 0; position unchanged; returns `false`.
   - (g) Jet min-speed behavior: Jet at origin yaw `Angle::from_raw(16_384)` (north), speed 0, empty waypoints: desired `min_speed.min(max_speed) = 98_304`; speed `0 + 9_466 = 9_466`; position `(0, 9_466)`; yaw still 16_384; returns `true`. Jet speed `Fixed::from_raw(229_376)` empty waypoints yaw 0: desired 98_304; speed `229_376 - 8_010 = 221_366`; position `(221_366, 0)`; returns `true`. Jet speed `Fixed::from_raw(98_304)` empty waypoints yaw 0: desired equals speed; speed stays 98_304; position `(98_304, 0)`; returns `true`.
   - (h) Jet min_speed floor vs braking limit: Jet speed `Fixed::from_raw(98_304)` yaw 0, waypoint `(65_537, 0)`: braking limit raw is `32_402` (`< 98_304`), so `desired = max(32_402, 98_304).min(316_757) = 98_304`; speed stays 98_304; position `(98_304, 0)`; returns `true`; waypoint remains len 1.
3. **`motion_integration_turn_gate_acceleration_and_braking_limit`**:
   - Tank turn toward north from `yaw = Angle::from_raw(15_984)` speed 0 waypoint `(0, 200_000)` origin: dist 200_000 limit 53_970; desired 53_970; speed 0→5_097; yaw advances 400 to 16_384 (turn rate 850); position `(0, 5_097)`; returns `true`. Same fixture `damaged = true`: turn rate 576 still reaches 16_384; damaged max speed 65_536 still ≥ limit 53_970 so desired 53_970; speed 5_097; position `(0, 5_097)`; returns `true`.
   - Diagonal target (atan2): Tank at origin yaw 0 speed 0 waypoint `(200_000, 200_000)`: yaw advances by 850 to `Angle::from_raw(850)` (target yaw 8194 in positive direction); dist 282_842 limit 64_181 → desired 64_181; speed 5_097; movement at yaw 850: position `(5_080, 415)`; returns `true`.
   - Wheeled min_turn_speed gate: `min_turn_speed = 21_845`. Below: Wheeled at origin yaw 0 speed `Fixed::from_raw(21_844)` waypoint `(0, 200_000)`: yaw stays 0; dist 200_000 limit 63_856 → desired 63_856; speed `21_844 + 8_010 = 29_854`; position `(29_854, 0)`; returns `true`. At/above: Wheeled at origin yaw `Angle::from_raw(15_049)` speed `Fixed::from_raw(29_854)` waypoint `(0, 200_000)`: yaw advances by 1_335 (delta 1_335) to 16_384; desired 63_856; speed `29_854 + 8_010 = 37_864`; position `(0, 37_864)`; returns `true`.
   - Braking limit below current speed: Tank at origin yaw 0 speed `Fixed::from_raw(50_000)` waypoint `(100_000, 0)`: limit 38_162; desired 38_162; speed `50_000 - 7_282 = 42_718` (still above desired, no overshoot clamp needed); position `(42_718, 0)`; returns `true`. Tank speed `Fixed::from_raw(40_000)` same waypoint: `40_000 - 7_282 = 32_718 < 38_162` → clamped to desired 38_162; position `(38_162, 0)`; returns `true`.
   - Acceleration cap and damaged max speed: Tank at origin yaw 0 speed `Fixed::from_raw(65_536)` waypoint `(1_000_000, 0)`:
     - `damaged = false`: limit 120_681; desired `min(120_681, 96_119) = 96_119`; speed `65_536 + 5_097 = 70_633`; position `(70_633, 0)`.
     - `damaged = true`: desired `min(120_681, 65_536) = 65_536`; speed stays 65_536; position `(65_536, 0)`.
     - Tank speed `Fixed::from_raw(96_119)` same waypoint `damaged = true`: desired 65_536; speed `96_119 - 7_282 = 88_837`; position `(88_837, 0)`.
4. **`motion_integration_damaged_stats_saturation_and_altitude`**:
   - Damaged turn rate partial: Tank at origin yaw `Angle::from_raw(15_684)` speed 0 waypoint `(0, 1_000_000)`: `damaged = true` turn rate 576 advances delta 700 to yaw `Angle::from_raw(16_260)`; limit 120_681, damaged max 65_536 → desired 65_536; speed 5_097; movement at yaw 16_260 yields position `(61, 5_097)`; returns `true`. Same fixture `damaged = false`: yaw reaches 16_384; position `(0, 5_097)`; returns `true`.
   - Diagonal 45-degree movement at exact yaw: Wheeled at origin yaw `Angle::from_raw(8_192)`, altitude `Fixed::from_raw(123_456)`, speed 0 (< min_turn_speed 21_845 so yaw stays 8_192), waypoint `(1_000_000, 1_000_000)` (`damaged = false`): dist 1_414_213 limit 169_802 > max 148_548 → desired 148_548; speed 0→8_010; cos(8192)=sin(8192)=46_341 raw gives position `(5_664, 5_664)`; yaw stays 8_192; altitude raw stays 123_456; returns `true`.
   - Position saturation east: Tank at `FixedVec2::new(Fixed::MAX, Fixed::ZERO)` yaw 0 altitude `Fixed::from_raw(123_456)`, speed `Fixed::from_raw(96_119)`, waypoint same as position `(Fixed::MAX, Fixed::ZERO)`: waypoint pops; desired 0; speed `96_119 - 7_282 = 88_837`; east movement saturates x at `Fixed::MAX`; y stays 0; position equals pre-call position; returns `false`; yaw 0; altitude raw 123_456; speed raw 88_837; waypoints empty.
   - Position saturation west (mirror): Tank at `FixedVec2::new(Fixed::MIN, Fixed::ZERO)` yaw `Angle::from_raw(32_768)`, speed 96_119, waypoint same position: waypoint pops; speed 88_837; west movement saturates x at `Fixed::MIN`; y stays 0; position equals pre-call; returns `false`; altitude copied unchanged.
5. **`braking_speed_limit_zero_negative_and_saturation`**:
   - Direct private-helper assertions using the exact table in section 2: all `(braking_raw, distance_raw) -> expected` fixtures: `(7282, 0)->0`, `(7282, 65_537)->30_894`, `(7282, 100_000)->38_162`, `(7282, 131_072)->43_691`, `(7282, 200_000)->53_970`, `(7282, 1_000_000)->120_681`, `(10_194, 131_200)->51_719`, `(10_194, 200_000)->63_856`, `(10_194, 1_000_000)->142_786`, `(1, 2_147_483_647)->65_535`, `(i32::MAX, i32::MAX)->i32::MAX`.
   - Zero/negative braking: `braking_speed_limit(Fixed::ZERO, Fixed::from_int(100)) == Fixed::MAX`; `braking_speed_limit(Fixed::from_raw(-1), Fixed::from_int(100)) == Fixed::MAX`.
   - Non-positive distance with positive braking: `braking_speed_limit(Fixed::from_raw(7_282), Fixed::ZERO) == Fixed::ZERO`; `braking_speed_limit(Fixed::from_raw(7_282), Fixed::from_raw(-5)) == Fixed::ZERO`.
   - Monotonic non-degeneracy: for Tank braking 7_282, limits at distances `[0, 65_537, 100_000, 200_000, 1_000_000]` are strictly increasing; assert the exact sequence equals `[0, 30_894, 38_162, 53_970, 120_681]` and contains at least 4 distinct values.
6. **`motion_columns_advance_all_integrates_active_and_moves_partition`**:
   - Build arena+columns with 4 spawns (all owner 0, template 0):
     - id0 `(0,1)`: origin, yaw 0, altitude 0, health `DamageableState::new(Fixed::from_int(100), Fixed::from_int(100), ArmorId::ArmorDefault)?` (Pristine), partition insert origin.
     - id1 `(1,1)`: transform position `(100, 200)` raw, yaw 0, altitude 0, pristine health, no motion, partition insert `(100,200)` (cell (0,0)).
     - id2 `(2,1)`: position `(2_555_904, 0)` raw (cell (0,0); one partition cell is 2_621_440 raw), yaw 0, altitude 0, health `new(Fixed::from_int(100), Fixed::from_int(40), ArmorId::ArmorDefault)?` (current hp 40/100 → `BodyDamageState::Damaged`), partition insert position. Attach motion `MotionState::with_speed(Wheeled, Fixed::from_raw(148_548), vec![FixedVec2::new(Fixed::from_raw(3_555_904), Fixed::ZERO)])?` (target dist 1_000_000 raw; speed at max bound 148_548).
     - id3 `(3,1)`: origin, pristine health, partition insert origin, attach a distinct motion (`MotionState::new(Tank, vec![])?`), then `columns.despawn(&mut arena, id3)` returns true and `partition.remove(id3)` returns true → arena slot 3 dead gen 2 in free_list, columns slot 3 None, motions slot 3 retains stale `Some(owner (3,1))`.
     - Attach id0 motion `MotionState::new(Tank, vec![FixedVec2::new(Fixed::from_raw(131_072), Fixed::ZERO)])?` (pristine).
   - Capture `before_motions = motions.to_snapshot(&arena)`; assert `motions.live_count() == 3` (id0, id2, id3 slots present).
   - Call `motions.advance_all(&arena, &mut columns, &mut partition)` → `Ok(2)` (only id0 and id2 active; id1 no motion; id3 stale not counted).
   - Assert id0: transform position `(5_097, 0)`, yaw 0, altitude 0; motion speed raw `5_097`, waypoints len 1 (x 131_072), partition cell `(0,0)`.
   - Assert id1: transform unchanged `(100, 200)` / yaw 0 / altitude 0; owner/template/health unchanged; partition cell `(0,0)`.
   - Assert id2: transform position `(2_694_258, 0)`, yaw 0, altitude 0; motion speed raw `138_354` (damaged Wheeled max 104_858, braking 10_194, braking limit 142_786 → desired 104_858 → `148_548 - 10_194 = 138_354`), waypoints len 1 (x 3_555_904), partition cell `(1,0)`; `partition.entities_in_cell(PartitionCell{x:0,y:0}) == [id0, id1]`; `partition.entities_in_cell(PartitionCell{x:1,y:0}) == [id2]`; `partition.len() == 3`, `partition.cell_count() == 2`.
   - Assert stale id3: `motions.get(&arena, id3) == None`; `motions.slots.get(3)` still `Some` owner `(3,1)`; `motions.to_snapshot(&arena).slots[3] == before_motions.slots[3]`; slot1 stays `None`; `motions.live_count() == 3` (stale preserved). Also assert owner/template/health unchanged for all live ids.
7. **`motion_columns_advance_all_preflight_failures_are_atomic`**:
   - Base valid fixture helper: 2 entities id0 `(0,1)` Tank at origin yaw 0 pristine health with motion `new(Tank, vec![(131_072,0)])?`; id1 `(1,1)` at `(1_000_000, 0)` raw yaw 0 pristine health with motion `new(Tank, vec![(1_100_000,0)])?`; partition inserts both at their positions (both cell (0,0)). Valid counter: `advance_all` returns `Ok(2)` and mutates id0 position x 5_097 / speed 5_097 (run once on a separate clone/fixture and assert; ensures the error fixtures would mutate if preflight failed).
   - For each failure case below, construct fresh base fixture, apply the corruption, capture complete before-state: `arena.to_snapshot()`, `components.to_snapshot()`, `motions.to_snapshot(&arena)`, `partition.to_snapshot()`, plus canonical byte vectors for components (`components.write_canonical`), motions (`motions.write_canonical(&arena, ...)`), partition (`partition.write_canonical`); call `advance_all` and assert `Err(MotionError::Desynchronized)`; assert every after snapshot and canonical byte vector equals before, and specifically id0 transform/motion unchanged (proves preflight runs before integrating earlier slot id0):
     - (a) MotionColumns slot-length mismatch: `motions.slots` truncated to len 1 (same-module test can mutate private `slots` or replace with `MotionColumns::new()`); also a separate case with `motions.slots.push(None)` (len 3 vs arena 2) and a separate case `MotionColumns::new()` (len 0) — all Err and no mutation.
     - (b) Components desync: after valid base, `let new_id = arena.alloc()?;` (slot 2 gen1 alive), attach motion to `new_id` (resizes motions slots to 3), `partition.insert(new_id, FixedVec2::ZERO)?`; now only `components.slot_count() == 2 != arena.slot_count() == 3`; `advance_all` → Err(Desynchronized); all before-state (captured after these setup mutations) unchanged and id0 not integrated.
     - (c) Partition length mismatch: remove id1 from partition (`partition.remove(id1)` true → len 1 vs live_count 2); Err, all state unchanged, id0 unchanged. Separate case: add extra partition entity `EntityId::new(10,1)` at origin without removing (len 3 vs 2); Err, unchanged.
     - (d) Partition membership/cell mismatch: remove id1 then insert fake `EntityId::new(10,1)` at origin (len 2 == live_count 2 but id1 cell None); Err unchanged. Separate case: `components.set_transform(&arena, id1, moved_transform)` where moved position x = `3_000_000` raw (cell (1,0)) while partition still has id1 in cell (0,0); Err unchanged; id0 motion/transform unchanged.
     - (e) Alive entity missing components: fresh build with spawn id0 at origin pristine health, spawn id1 at origin pristine health; `columns.despawn(&mut arena, id1)` true (slot1 dead gen2 free); `let reused = arena.alloc()?` equals `EntityId::new(1, 2)` (alive, no components); attach motion to id0 only (motions slots len 2 == arena slot_count 2); `partition.insert(id0, origin)?` and `partition.insert(reused, origin)?` (len 2 == live_count 2; id0 cell matches, reused has no transform); capture before-state and `advance_all` → Err(Desynchronized); all state unchanged and id0 motion/transform not integrated.

### Integration tests in `crates/lc-sim/tests/p2f_motion_integration.rs`

Shared helpers may build worlds from arena/components/partition/motions snapshots and apply motion state; keep imports used and no `as` casts/floats/unwrap.

8. **`p2f_world_step_tick_phase_six_integrates_active_motions`**:
   - Build a `WorldSnapshot` from `World::new(42, 2, 100).to_snapshot()` with 2 entities:
     - id0 `(0,1)`: Tank at origin yaw 0 altitude 0, owner 0, template 0, pristine health 100/100, partition cell (0,0), motion `MotionState::with_speed(Tank, Fixed::ZERO, vec![FixedVec2::new(Fixed::from_raw(131_072), Fixed::ZERO)])?`.
     - id1 `(1,1)`: position `(1_000, 0)` raw, yaw 0 altitude 0, owner 0, template 0, pristine health 100/100, partition cell (0,0), no motion.
     - Add a path request to exercise phase 5 alongside phase 6 in the same tick: `PathGrid::new(8, 8, vec![PathTerrain::Clear; 64])?`; `Pathfinder::new()`; `enqueue(&grid, PathRequest { unit_id: id0, start: PathCell{x:0,y:0}, goal: PathCell{x:3,y:0} })`; set `snap.path_grid`/`snap.pathfinder`. Restore `World::from_snapshot(&snap)` Ok; assert `SNAPSHOT_FORMAT_VERSION == 5` and `world.to_snapshot() == snap`.
   - `step_tick()` once: assert `world.tick() == 1`; pathfinder phase 5 completed the request (`world.pathfinder().pending_len() == 0`, `result(id0)` outcome `PathOutcome::Found`, path len 4 first `(0,0)` last `(3,0)`); phase 6 moved id0: transform position `(5_097, 0)`, yaw 0, altitude 0, entity_motion(id0) speed raw 5_097 with 1 waypoint, id0 partition cell (0,0); id1 transform unchanged `(1_000, 0)`, no motion; RNG state equals `LogicRng::from_seed(42)` after one `next_u64()` draw; snapshot roundtrip (`serde_json::to_vec` + parse) equals `world.to_snapshot()`.
   - `step_tick()` again: assert `world.tick() == 2`; id0 transform position `(15_291, 0)`, motion speed `10_194`, waypoint len 1; id1 unchanged; pathfinder result still Found; partition cell (0,0).

9. **`p2f_world_step_tick_arrival_pop_jet_min_speed_and_rng_draw`**:
   - Build world with 4 entities (all owner 0, template 0, pristine health 100/100, origin cell (0,0)):
     - id0 `(0,1)` Tank at origin yaw 0 speed 0 waypoint `(65_536, 0)`.
     - id1 `(1,1)` Tank at origin yaw 0 speed 0 waypoint `(65_537, 0)`.
     - id2 `(2,1)` Jet at origin yaw `Angle::from_raw(16_384)` speed 0, no waypoints.
     - id3 `(3,1)` no motion, transform position `(100, 200)` raw, yaw 0, altitude 0.
   - Restore World Ok, step once; assert tick 1; RNG state equals one `next_u64()` from `LogicRng::from_seed(42)`.
   - id0: transform still origin, yaw 0; motion waypoints empty, speed 0.
   - id1: transform position `(5_097, 0)`, yaw 0; motion speed 5_097, waypoints len 1 front x 65_537.
   - id2: transform position `(0, 9_466)`, yaw still 16_384, altitude 0; motion speed 9_466, waypoints empty.
   - id3: transform unchanged `(100, 200)`, entity_motion(id3) None.
   - Partition: len 4, cell_count 1, `entities_in_cell((0,0)) == [id0, id1, id2, id3]` sorted by EntityId; all cells (0,0). Snapshot roundtrip after step equals `world.to_snapshot()`; `world.hash_state()` differs from pre-step hash.

10. **`p2f_world_step_tick_snapshot_continuation_and_stale_motion`**:
    - **Part A — mid-motion continuation:** build world with 2 entities at origin cell (0,0):
      - id0 `(0,1)` Tank at origin yaw 0 altitude 0 pristine health 100/100, motion speed 0 waypoint `(10_000_000, 0)` raw.
      - id1 `(1,1)` Jet at origin yaw `Angle::from_raw(16_384)` (north) altitude 0 pristine health 100/100, motion speed 0 waypoint `(0, 100_000_000)` raw.
      Step 7 ticks on the original. Assert mid-motion snapshot state: id0 speed raw `35_679`, position `(142_716, 0)`, yaw 0, waypoint len 1; id1 speed raw `66_262` (`9_466 * 7`), yaw raw `16_384`, position `(0, 265_048)` (`9_466 * (1+2+3+4+5+6+7) = 265_048` north), waypoint len 1. Build `snap = original.to_snapshot()`; roundtrip through `serde_json` bytes to `WorldSnapshot`; restore `restored = World::from_snapshot(&parsed)?`; assert `restored.to_snapshot() == snap` and `restored.hash_state() == original.hash_state()`.
      Continue both worlds for 40 ticks; before each tick `t in 0..40`, when `t % 7 == 0` enqueue `SimCommand::GrantCredits { player: 0, amount: 50 }` on both; call `step_tick()` on both and assert equal `hash_state()` every tick. After loop assert `original.to_snapshot() == restored.to_snapshot()`; tick == 47. Final Tank (id0) exact state: transform position `(3_659_038, 0)` raw, yaw 0, altitude 0; motion speed raw `96_119`, waypoint len 1; partition cell of id0 == `PartitionCell{x:1,y:0}` and equals `partition_cell_of(position)`. Final Jet (id1) exact state: yaw raw `16_384`, speed raw `316_757` (speed acceleration capped at max after tick 34), position `(0, 9_745_024)` raw (`9_466 * 561 + 14 * 316_757 = 9_745_024`), waypoint len 1 (target at 100_000_000 is still far beyond arrival radius and braking limit exceeds max speed); partition cell of id1 == `PartitionCell{x:0,y:3}` and equals `partition_cell_of(position)`. All live entities remain present in partition (len 2). Snapshot JSON roundtrip after continuation equals final snapshot.
    - **Part B — stale motion entries untouched during `step_tick`:**
      - B1 dead slot with stale motion: `snap = World::new(42,2,100).to_snapshot()`; arena `EntityArena::new()` alloc `(0,1)` then `free` it true (slot 0 dead gen 2, free_list [0]); set `snap.entities = arena.to_snapshot()`; `snap.components = EntityColumnsSnapshot { format_version: 1, slots: vec![None] }`; `snap.partition = PartitionGrid::new().to_snapshot()`; `snap.motions = MotionColumnsSnapshot { format_version: 1, slots: vec![Some(MotionSlotSnapshot { owner_generation: 1, locomotor_code: 5, current_speed: 0, waypoints: vec![] })] }`. Restore World Ok (`world.to_snapshot() == snap`); capture `before = world.hash_state()`; `step_tick()`; assert tick 1, `hash_state() != before` (tick/RNG changed), `entity_motion(EntityId::new(0,1)) == None`, `motions().live_count() == 1`, and `world.to_snapshot().motions == snap.motions`, `.entities == snap.entities`, `.components == snap.components`, `.partition == snap.partition`.
      - B2 live reused slot with mismatched-owner stale motion: use arena+columns `spawn` id `(0,1)` at origin pristine health, `despawn` it (free list [0]), `spawn` again → `(0,2)` at `(5, 0)` raw position (cell (0,0)) pristine health; partition insert `(0,2)` at that position. Build snapshot from `World::new(42,2,100)` with those `entities`/`components`/`partition` snapshots and `motions = MotionColumnsSnapshot { format_version: 1, slots: vec![Some(MotionSlotSnapshot { owner_generation: 1, locomotor_code: 5, current_speed: 0, waypoints: vec![MotionWaypointSnapshot { x: 131_072, y: 0 }] })] }` (stale gen 1 on alive gen-2 slot with a waypoint that would move if integrated). Restore World Ok (from_snapshot accepts strictly stale generation). Step once: tick 1, `entity_motion((0,2)) == None`, `entity_motion((0,1)) == None`, `motions().live_count() == 1`, snapshot motions equals the stale snapshot (still owner_generation 1, waypoint preserved), transform of `(0,2)` unchanged position `(5,0)`, partition cell still (0,0). Positive counter (build a separate fresh arena+columns fixture at origin, not by editing the `(5,0)` B2 snapshot in place): `spawn`/`despawn`/`spawn` reuse at origin gives `(0,2)`, matching `owner_generation: 2` Tank motion (speed 0, waypoint `(131_072, 0)`) restores Ok and after one `step_tick` moves to position `(5_097, 0)` with speed raw `5_097` and waypoint len 1.

---

## 8. Machine gate expectations

- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (all existing 136 tests plus 10 new tests = **146 passed**, 0 failed, 0 ignored), `py -3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json` OK.
- `py -3 -m unittest tools.asset_gen.tests.godot_port.test_spec_freeze` passes (all `SIM_INVARIANTS.tsv` rows 11 columns, save/hash flags equal, every `test_ids` token resolves to a real Rust `fn` name).
- `lc-soak` debug vs release hash-trace remains identical (world has no entities/motions); `lc-gdext` builds; existing Godot E2E and Phase 1 PCK exit gate remain green (no world hash change for empty worlds).
- Full `py -3 scripts/ci_phase0.py` green with `cargo_tests_passed = 146`, 0 ignored, 0 skipped Python.
