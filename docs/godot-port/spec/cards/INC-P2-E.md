# Spec Card `INC-P2-E` — Seven Locomotor Profiles and Deterministic Per-Entity Motion Columns

- **id:** `INC-P2-E`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat)
- **title:** `lc-sim` typed integer 7-locomotor profile table (exact per-tick Q16.16 / binary-angle conversions of `locomotors.data`) + per-entity optional generation-owned `MotionColumns` state (attach/detach/get, bounded waypoint FIFO, snapshot/canonical bytes, stale-owner handling) + `World` snapshot/hash integration (`SNAPSHOT_FORMAT_VERSION = 5`) and `SIM_INVARIANTS.tsv` rows
- **depends_on:** `INC-P2-A` (`EntityId`, `EntityArena`), `INC-P2-B` (`EntityColumns`, `EntityTransform`, `PartitionGrid`, `World` snapshot/hash integration), `INC-P2-C` (`SNAPSHOT_FORMAT_VERSION == 4`), `INC-P1-E`/`locomotors.data` exported values (read-only reference), `lc-math` `Fixed`/`Angle`/`FixedVec2`
- **non-goals (deferred to `INC-P2-F` follow-up card):** `integrate_motion`, `MotionColumns::advance_all`, `EntityColumns::set_transform`, `World` phase-6 movement tick call, `MOTION_ARRIVAL_RADIUS` constants, waypoint popping, any motion mutation during `World::step_tick`; also no `lc-data` dependency/runtime JSON parsing in `lc-sim`, no terrain heightmap/altitude integration, no separation/collision avoidance, no physics knockback/gravity, no turret facing, no path-result-to-motion wiring, no new `PlayerCommand` variants, no `World` spawn/despawn/order mutators, no Godot/network changes.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-sim/src/locomotor.rs` (**new** — `LOCOMOTOR_PROFILE_COUNT`, `LocomotorKind`, `LocomotorSurface`, `ZAxisBehavior`, `LocomotorAppearance`, `GroupMovementPriority`, `LocomotorProfile`, `LOCOMOTOR_PROFILES`, `#[cfg(test)] mod tests` unit tests).
2. `crates/lc-sim/src/motion.rs` (**new** — `MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION`, `MAX_MOTION_WAYPOINTS`, `MotionState`, `MotionError`, `MotionWaypointSnapshot`, `MotionSlotSnapshot`, `MotionColumnsSnapshot`, `MotionColumns`, `#[cfg(test)] mod tests` unit tests). **No** `integrate_motion`/`advance_all`/arrival-radius items in this increment.
3. `crates/lc-sim/src/world.rs` (**EDIT** — bump `SNAPSHOT_FORMAT_VERSION` `4 -> 5`; add private `motions: MotionColumns`; add public `motions: MotionColumnsSnapshot` to `WorldSnapshot`; wire `to_snapshot`/`from_snapshot`/`hash_state`; add read-only `entity_motion`/`motions` queries; **do NOT change `step_tick`** and **keep every existing inline test body and assertion unchanged**).
4. `crates/lc-sim/src/lib.rs` (**EDIT** — add `mod locomotor; mod motion;` in alphabetical order and re-export listed items; keep all existing exports).
5. `crates/lc-sim/tests/p2e_motion_state.rs` (**new** integration tests).
6. `crates/lc-sim/tests/p2a_entity_arena_clock.rs`, `crates/lc-sim/tests/p2b_components_partition.rs`, `crates/lc-sim/tests/p2c_pathfinder.rs` (**MINIMAL compatibility edits only**, exact changes in section 8).
7. `docs/godot-port/SIM_INVARIANTS.tsv` (**APPEND** rows `SI-P2E-01`..`SI-P2E-04` plus exact cell edits to existing rows specified in section 7; preserve header, row order and 11 tab-separated columns; pure LF, trailing newline).

## NEVER-EDIT / locked files

- `crates/lc-sim/src/components.rs`, `combat.rs`, `entity.rs`, `clock.rs`, `partition.rs`, `path_grid.rs`, `path_ops.rs`, `pathfinder.rs`; `crates/lc-math/**`, `crates/lc-data/**`, `crates/lc-net/**`, `crates/lc-gdext/**`, `crates/lc-soak/**`; all `Cargo.toml`/`Cargo.lock` (no new dependencies; `lc-math`, `serde` and dev-dep `serde_json` already present).
- `docs/godot-port/LOCKED_ORACLES.json`, all hash-locked oracle files, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this already-committed card), all other spec cards/oracles, `LICENSE.md`, `tools/**`, `scripts/**`, `godot/**`, tests `c3_damage_golden.rs` and `p2d_path_ops.rs`.

## Hard rules (machine gates enforce)

- **Do NOT run `cargo`, `rustc`, `rustfmt`, `clippy`, or `git`.** Orchestrator runs all builds/tests/rustfmt/commits serially after you finish.
- Non-test code in `lc-sim`: zero floats (`f32`/`f64` tokens or float literals — no decimal points in numeric literals), zero `HashMap`/`HashSet`, zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`/`Instant`/`SystemTime`, zero `std::fs` (also forbidden in tests by Clippy `disallowed_methods`), zero `.unwrap()`/`.expect(` in non-test code. Use `Result`/`Option` + `match`/`if let`/`?`.
- Avoid narrowing/raw `as` casts: use `i64::from`, `u32::try_from`, `i32::try_from`, `usize::try_from` with typed fallbacks/errors; enum-to-u8 `code` uses exhaustive `match`, not `as`. Clippy `-D warnings` must be clean (watch `manual_unwrap_or`, `needless_range_loop`, `redundant_closure`, `too_many_arguments`, `bool_to_int_with_if`).
- Debug vs release must behave identically: no unchecked overflow on any input (including `i32::MIN`/`i32::MAX` raw values, empty arena, 256 waypoints). Never divide by an unchecked zero.
- SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` at top of every new Rust file. Pure LF line endings, no trailing whitespace, `cargo fmt --all -- --check` clean. No `todo!()`/`unimplemented!()`/dummy success/paragraph excuse comments. Every private helper must be used.
- Tests must not be tautological: every exact fixture number below is asserted as exact raw values (never built by calling the production function under test); negative tests assert a valid counter-case passes; tests return `Result<(), String>` or assert directly and use `map_err(|e| e.to_string())?`; no `std::fs`, no floats.

## Clean-room / spec references

- `PLAN.md` §7.1 line 269–270 (`Motion { vel, heading: Angle, current_speed }` per entity component state; deterministic slot-order iteration), §7.4 line 323 (`Locomotor` 7 profiles → `LocomotorDef` fixed-point parameters + per-entity `Motion` state), §7.2 line 292 (phase 6 will consume motion state in `INC-P2-F`).
- `docs/godot-port/SPEC_FREEZE.md` lines 1041–1042 and `tools/asset_gen/godot_port/spec_constants.py` `port_jet_rule`: jets `MinSpeed = 45` units/s, `PreferredHeight = 110`; helicopters `PreferredHeight = 75`; all values come from `tools/asset_gen/ini/gen_ini_combat.py` `_locomotor()` / exported `crates/lc-data/tests/fixtures/data/locomotors.data`.
- `crates/lc-data/src/tables.rs` lines 288–315 (`LocomotorsTable`/`LocomotorDef` field set) and `crates/lc-data/tests/fixtures/data/locomotors.data` (exact 7 profile values reproduced in section 1).
- `PORTING.md` §2 rules 1–6: Q16.16 `Fixed` (round half away from zero, saturating add/sub), `Angle` u16 binary angles (`65536` = 360°), speed = `units/sec / 30` per tick, acceleration = `units/s² / 900` per tick², angular velocity = `deg/sec * 65536 / (360 * 30)` binary angle units per tick.
- `REVIEW_RULES.md` current numbering: Rule 3 scope, Rule 8 no silent failure on internal invariants, Rule 9 zero floats, Rule 10 no unordered collections/interior mutability, Rule 12 panic-free sim, Rule 13 debug/release equivalence, Rule 14 rounding symmetry, Rule 16 enum/serde stability (versioned snapshot roots have NO `deny_unknown_fields`; non-versioned nested DTOs DO), Rule 17 `SIM_INVARIANTS.tsv` parity, Rule 18 World façade boundary (fields private; external callers use read-only queries), Rule 32 snapshot contracts total over reachable API states (generation-owned motion slots must snapshot/restore even after their owning entity is freed).

---

## 1. `crates/lc-sim/src/locomotor.rs` (exact public API, constants & values)

```rust
// SPDX-License-Identifier: GPL-3.0-or-later
//! Seven deterministic locomotor profiles converted to per-tick fixed-point units.
```

No external imports beyond `lc_math::{Angle, Fixed}`.

### Types

```rust
pub const LOCOMOTOR_PROFILE_COUNT: usize = 7;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LocomotorKind {
    BasicHuman,
    Dozer,
    Heli,
    Infantry,
    Jet,
    Tank,
    Wheeled,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LocomotorSurface {
    Ground,
    Air,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ZAxisBehavior {
    NoZMotiveForce,
    SurfaceRelativeHeight,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LocomotorAppearance {
    TwoLegs,
    Treads,
    FourWheels,
    Hover,
    Wings,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GroupMovementPriority {
    MovesFront,
    MovesMiddle,
    MovesBack,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LocomotorProfile {
    pub speed: Fixed,
    pub speed_damaged: Fixed,
    pub min_speed: Fixed,
    pub min_turn_speed: Fixed,
    pub turn_rate: Angle,
    pub turn_rate_damaged: Angle,
    pub acceleration: Fixed,
    pub braking: Fixed,
    pub lift: Fixed,
    pub lift_damaged: Fixed,
    pub preferred_height: Fixed,
    pub stick_to_ground: bool,
    pub surface: LocomotorSurface,
    pub z_axis_behavior: ZAxisBehavior,
    pub appearance: LocomotorAppearance,
    pub group_priority: Option<GroupMovementPriority>,
}
```

`LocomotorKind` methods (all exhaustive `match`, no `as` casts):
- `pub const fn code(self) -> u8`: `BasicHuman=0, Dozer=1, Heli=2, Infantry=3, Jet=4, Tank=5, Wheeled=6`.
- `pub const fn from_code(code: u8) -> Option<Self>`: exact inverse of `code`; `None` for `7..=255`.
- `pub const fn name(self) -> &'static str`: exact exported keys `"BasicHumanLocomotor"`, `"LocoDozer"`, `"LocoHeli"`, `"LocoInfantry"`, `"LocoJet"`, `"LocoTank"`, `"LocoWheeled"`.
- `pub fn from_name(name: &str) -> Option<Self>`: exact inverse of `name`.
- `pub fn profile(self) -> &'static LocomotorProfile`: **exhaustive `match`** returning `&LOCOMOTOR_PROFILES[literal_index]` per arm (`BasicHuman => &LOCOMOTOR_PROFILES[0]`, ... `Wheeled => &LOCOMOTOR_PROFILES[6]`) so the `'static` lifetime is guaranteed to compile (do NOT runtime-index the `const` array).

`LocomotorProfile` methods:
- `pub fn effective_speed(&self, damaged: bool) -> Fixed`: `if damaged { self.speed_damaged } else { self.speed }`.
- `pub fn effective_turn_rate(&self, damaged: bool) -> Angle`: `if damaged { self.turn_rate_damaged } else { self.turn_rate }`.
- `pub fn max_speed_bound(&self) -> Fixed`: `if self.speed >= self.speed_damaged { self.speed } else { self.speed_damaged }` (monotone upper bound for both damage states).

### Exact profile table (`pub const LOCOMOTOR_PROFILES: [LocomotorProfile; LOCOMOTOR_PROFILE_COUNT]`, index order `BasicHuman..Wheeled`)

All numeric literals below are raw Q16.16 `Fixed::from_raw(...)` / raw binary-angle `Angle::from_raw(...)` values (constructed with `const fn`).

| kind / name | speed | speed_damaged | min_speed | min_turn_speed | turn_rate | turn_rate_damaged | acceleration | braking | lift | lift_damaged | preferred_height | stick_to_ground | surface | z_axis_behavior | appearance | group_priority |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|---|---|---|
| `BasicHuman` / `BasicHumanLocomotor` | 69905 | 52429 | 0 | 0 | 3034 | 2427 | 10923 | 10923 | 0 | 0 | 0 | true | Ground | NoZMotiveForce | TwoLegs | Some(MovesMiddle) |
| `Dozer` / `LocoDozer` | 87381 | 61167 | 0 | 0 | 1092 | 728 | 5825 | 8738 | 0 | 0 | 0 | true | Ground | NoZMotiveForce | Treads | Some(MovesBack) |
| `Heli` / `LocoHeli` | 207531 | 148548 | 0 | 0 | 1092 | 728 | 6190 | 6190 | 8738 | 5825 | 4915200 | false | Air | SurfaceRelativeHeight | Hover | None |
| `Infantry` / `LocoInfantry` | 69905 | 52429 | 0 | 0 | 3034 | 2427 | 10923 | 10923 | 0 | 0 | 0 | true | Ground | NoZMotiveForce | TwoLegs | Some(MovesMiddle) |
| `Jet` / `LocoJet` | 316757 | 229376 | 98304 | 152917 | 850 | 607 | 9466 | 8010 | 0 | 0 | 7208960 | false | Air | SurfaceRelativeHeight | Wings | None |
| `Tank` / `LocoTank` | 96119 | 65536 | 0 | 0 | 850 | 576 | 5097 | 7282 | 0 | 0 | 0 | true | Ground | NoZMotiveForce | Treads | Some(MovesFront) |
| `Wheeled` / `LocoWheeled` | 148548 | 104858 | 0 | 21845 | 1335 | 910 | 8010 | 10194 | 0 | 0 | 0 | true | Ground | NoZMotiveForce | FourWheels | Some(MovesFront) |

Exported `locomotors.data` input integers for independent conversion cross-checks:
`(kind; speed_sec, speed_damaged_sec, turn_deg, turn_deg_damaged, acceleration_scalar, braking_scalar, lift_scalar, lift_damaged_scalar, min_speed_sec, min_turn_speed_sec, preferred_height_units)`:
- `BasicHuman`: `32, 24, 500, 400, 150, 150, 0, 0, 0, 0, 0`
- `Dozer`: `40, 28, 180, 120, 80, 120, 0, 0, 0, 0, 0`
- `Heli`: `95, 68, 180, 120, 85, 85, 120, 80, 0, 0, 75`
- `Infantry`: `32, 24, 500, 400, 150, 150, 0, 0, 0, 0, 0`
- `Jet`: `145, 105, 140, 100, 130, 110, 0, 0, 45, 70, 110`
- `Tank`: `44, 30, 140, 95, 70, 100, 0, 0, 0, 0, 0`
- `Wheeled`: `68, 48, 220, 150, 110, 140, 0, 0, 0, 10, 0`

Conversion formulas (tests compute independently from these input integers with `lc-math`):
- `speed`/`speed_damaged`/`min_speed`/`min_turn_speed`: `Fixed::from_ratio(units_per_sec_integer, 30)` (returns `Option<Fixed>`; tests use `.ok_or_else(...)?`).
- `acceleration`/`braking`/`lift`/`lift_damaged`: `Fixed::from_ratio(scalar_integer, 900)` (same `Option` handling).
- `turn_rate`/`turn_rate_damaged`: binary angle units per tick = `(deg_per_sec_integer * 65536 + 5400) / 10800` (integer floor of the rounded quotient for the non-negative data values).
- `preferred_height`: `Fixed::from_int(preferred_height_units)`.
- Metadata mapping from data strings: `GROUND -> Ground`, `AIR -> Air`; `NO_Z_MOTIVE_FORCE -> NoZMotiveForce`, `SURFACE_RELATIVE_HEIGHT -> SurfaceRelativeHeight`; `TWO_LEGS -> TwoLegs`, `TREADS -> Treads`, `FOUR_WHEELS -> FourWheels`, `HOVER -> Hover`, `WINGS -> Wings`; `MOVES_FRONT/MIDDLE/BACK` -> `MovesFront/MovesMiddle/MovesBack`; absent group priority -> `None` (Heli and Jet).

---

## 2. `crates/lc-sim/src/motion.rs` (exact public API, storage, snapshot, canonical bytes)

```rust
// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic per-entity motion state columns with generation-owned slots.
```

Imports allowed: `lc_math::{CanonicalWriter, Fixed, FixedVec2}`, `serde::{Deserialize, Serialize}`, `crate::entity::{EntityArena, EntityId, MAX_ENTITY_SLOTS}`, `crate::locomotor::LocomotorKind`.

### Constants

```rust
pub const MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION: u32 = 1;
pub const MAX_MOTION_WAYPOINTS: usize = 256;
```

### `MotionError`

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MotionError {
    Desynchronized,
    InvalidEntity,
    AlreadyAttached,
    TooManyWaypoints,
    InvalidSpeed,
    InvalidSnapshot,
}
```
Exact `Display` strings: `Desynchronized` → `"motion columns are out of sync with world state"`; `InvalidEntity` → `"motion entity is not alive"`; `AlreadyAttached` → `"motion component already attached"`; `TooManyWaypoints` → `"motion waypoint count exceeds maximum"`; `InvalidSpeed` → `"motion speed out of range"`; `InvalidSnapshot` → `"invalid motion columns snapshot"`. Implement `std::error::Error`.

### `MotionState`

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MotionState {
    locomotor: LocomotorKind,
    current_speed: Fixed,
    waypoints: Vec<FixedVec2>,
}

impl MotionState {
    pub fn new(locomotor: LocomotorKind, waypoints: Vec<FixedVec2>) -> Result<Self, MotionError>;
    pub fn with_speed(
        locomotor: LocomotorKind,
        current_speed: Fixed,
        waypoints: Vec<FixedVec2>,
    ) -> Result<Self, MotionError>;
    pub fn locomotor(&self) -> LocomotorKind;
    pub fn current_speed(&self) -> Fixed;
    pub fn waypoints(&self) -> &[FixedVec2];
}
```
Validation order (exact, used by both constructors and snapshot restore):
1. `waypoints.len() > MAX_MOTION_WAYPOINTS` → `Err(MotionError::TooManyWaypoints)` (before any speed check).
2. `current_speed < Fixed::ZERO || current_speed > locomotor.profile().max_speed_bound()` → `Err(MotionError::InvalidSpeed)`.
3. Otherwise `Ok`. `new` delegates to `with_speed(locomotor, Fixed::ZERO, waypoints)`.
`waypoints` are remaining world-space targets in FIFO order (index 0 is the current target). `current_speed` is a non-negative forward scalar along `EntityTransform::yaw` (no reverse motion in v1).

### Generation-owned slot storage (Rule 32 total snapshot contract)

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
struct MotionSlot {
    owner: EntityId, // exact owned entity handle; owner.slot() == slot index
    state: MotionState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MotionColumns {
    slots: Vec<Option<MotionSlot>>, // dense slot-indexed by arena slot high-water mark
}
```
Insertion order in `slots` is **ascending slot index**. A slot entry may become **stale** if its owning entity is freed (or its slot reused with a new generation) through `EntityArena`/`EntityColumns` without detaching: the entry is retained as inert state (preserved by snapshot/canonical/hash), never returned by `get`, never mutated, and replaceable by a new `attach` on the same slot with a different generation. This keeps `to_snapshot`/`from_snapshot` total over every reachable API state (Rule 32).

### Snapshot DTOs (serde)

```rust
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionWaypointSnapshot {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionSlotSnapshot {
    pub owner_generation: u32,
    pub locomotor_code: u8,
    pub current_speed: i32,
    pub waypoints: Vec<MotionWaypointSnapshot>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MotionColumnsSnapshot {
    pub format_version: u32,
    pub slots: Vec<Option<MotionSlotSnapshot>>,
}
```
- `MotionColumnsSnapshot` is a versioned snapshot root: it MUST NOT carry `deny_unknown_fields` (Rule 16). Nested `MotionSlotSnapshot` and `MotionWaypointSnapshot` MUST carry `deny_unknown_fields`.
- The owning entity slot index is implicit in the `slots` vector index; only `owner_generation: u32` is stored (`owner = EntityId::new(u32::try_from(slot_index)…, owner_generation)`).
- Raw primitive fields only — never derive serde on `MotionState`/`Fixed`.

### `MotionColumns` API

```rust
impl Default for MotionColumns {
    fn default() -> Self { Self::new() }
}

impl MotionColumns {
    pub fn new() -> Self;                                  // slots: Vec::new()
    pub fn slot_count(&self) -> usize;                     // self.slots.len()
    pub fn live_count(&self) -> usize;                     // count of Some entries (including stale)
    pub fn is_empty(&self) -> bool;                        // live_count() == 0
    pub fn attach(&mut self, arena: &EntityArena, id: EntityId, motion: MotionState) -> Result<(), MotionError>;
    pub fn detach(&mut self, id: EntityId) -> bool;
    pub fn get(&self, arena: &EntityArena, id: EntityId) -> Option<&MotionState>;
    pub fn to_snapshot(&self, arena: &EntityArena) -> MotionColumnsSnapshot;
    pub fn from_snapshot(arena: &EntityArena, snap: &MotionColumnsSnapshot) -> Result<Self, MotionError>;
    pub fn write_canonical(&self, arena: &EntityArena, w: &mut CanonicalWriter);
}
```

**`attach`** (fail-closed, validates all error conditions before mutating):
1. Validate `motion` with the same two-step rule as `MotionState::with_speed` (waypoint cap then speed range); propagate `TooManyWaypoints`/`InvalidSpeed`.
2. `arena.is_alive(id)` must be true else `Err(MotionError::InvalidEntity)`.
3. Convert `id.slot()` to `usize` with `usize::try_from` (failure → `InvalidEntity`); index must be `< arena.slot_count()` else `InvalidEntity`.
4. If `self.slots.len() > arena.slot_count()` → `Err(MotionError::Desynchronized)`.
5. If `self.slots.get(slot_idx)` is `Some(Some(existing))` and `existing.owner == id` → `Err(MotionError::AlreadyAttached)`.
6. Resize `self.slots` with `None` up to `arena.slot_count()` (if shorter), then set `self.slots[slot_idx] = Some(MotionSlot { owner: id, state: motion })` (replacing any stale entry with a different generation on that slot); return `Ok(())`.

**`detach(&mut self, id: EntityId) -> bool`**: convert `id.slot()` to `usize` (failure → `false`); if `self.slots.get(slot_idx)` is `Some(Some(existing))` and `existing.owner == id` → set that slot to `None` and return `true`; otherwise return `false` with no mutation. (No arena liveness check: detaching the exact stored owner clears a stale entry even after the arena freed it; a newer generation id never detaches an older generation's entry.)

**`get(&self, arena: &EntityArena, id: EntityId) -> Option<&MotionState>`**: if `!arena.is_alive(id)` → `None`; convert slot index (failure → `None`); `match self.slots.get(idx) { Some(Some(entry)) if entry.owner == id => Some(&entry.state), _ => None }`. (A stale entry on a reused slot never aliases the new generation.)

**`to_snapshot(&self, arena: &EntityArena)`**: `format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION`; `slots`: map each `Option<MotionSlot>` in ascending slot order: `None -> None`; `Some(entry)` → `Some(MotionSlotSnapshot { owner_generation: entry.owner.generation(), locomotor_code: entry.state.locomotor.code(), current_speed: entry.state.current_speed.to_raw(), waypoints: entry.state.waypoints.iter().map(|p| MotionWaypointSnapshot { x: p.x.to_raw(), y: p.y.to_raw() }).collect() })`. Then, if `slots.len() < arena.slot_count()`, append trailing `None` entries up to `arena.slot_count()` (`slots.resize(arena.slot_count(), None)` — exact target, no cap), so serialized snapshots always satisfy `slots.len() == arena.slot_count()` even when the arena grew after the last `attach` (Rule 32 total snapshot contract). If `self.slots.len() > arena.slot_count()` (unreachable through the public API because the arena never shrinks), leave the longer vector unchanged so `from_snapshot` rejects it fail-closed.

**`from_snapshot(arena, snap)`** — return `Err(MotionError::InvalidSnapshot)` on any failure; validate in this order (never panic, never silently normalize):
1. `snap.format_version == MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION`.
2. `snap.slots.len() <= MAX_ENTITY_SLOTS` and `snap.slots.len() == arena.slot_count()`.
3. Let `arena_snap = arena.to_snapshot()` (current per-slot `{generation, alive}`; its length equals `snap.slots.len()`).
4. For each slot index `idx` ascending (`0..snap.slots.len()`): `None` → push `None`. `Some(slot_snap)`:
   - `slot_snap.owner_generation == 0` → `InvalidSnapshot`; read `arena_slot = arena_snap.slots.get(idx)` else `InvalidSnapshot`; `slot_snap.owner_generation > arena_slot.generation` → `InvalidSnapshot` (future generation cannot be resurrected by later slot reuse); build `in_free: Vec<bool>` over `arena_snap.slots.len()` by marking each valid `arena_snap.free_list` index `true`; if `slot_snap.owner_generation == arena_slot.generation && !arena_slot.alive && in_free[idx]` → `InvalidSnapshot` (any dead free-list slot is reusable with exactly its stored generation — including `u32::MAX` free-list entries, which `EntityArena::alloc` reuses at generation `u32::MAX` — so equal-generation ownership would resurrect without `attach`; a dead `u32::MAX` slot NOT in `free_list` is retired and never reused, so equal generation is allowed there). Stale generations strictly less than the current slot generation (freed or reused slots) and retired non-free-list `u32::MAX` dead-slot entries are accepted and remain inert — Rule 32;
   - `slot_snap.waypoints.len() <= MAX_MOTION_WAYPOINTS` checked BEFORE building the waypoint `Vec`;
   - `LocomotorKind::from_code(slot_snap.locomotor_code)` else `InvalidSnapshot`;
   - build `Vec<FixedVec2>` with `Fixed::from_raw(w.x)`, `Fixed::from_raw(w.y)`;
   - `MotionState::with_speed(kind, Fixed::from_raw(slot_snap.current_speed), waypoints)`; any `Err` → `InvalidSnapshot` (enforces `0 <= current_speed <= profile.max_speed_bound()`);
   - convert `idx` to `u32` (`u32::try_from(idx).map_err(|_| InvalidSnapshot)?`); construct `MotionSlot { owner: EntityId::new(idx_u32, slot_snap.owner_generation), state }`; push `Some(...)`.
4. Return `MotionColumns { slots }` preserving slot order/values. (No alive-mask check: stale entries on dead or reused slots are valid preserved state; `arena.is_alive(owner)` determines active entries in later increments.)

**`write_canonical(&self, arena: &EntityArena, w: &mut CanonicalWriter)`** (appended to caller's writer; no domain hash; same Rule 17/32 serialized slot set as `to_snapshot(arena)`):
1. `slot_len = if self.slots.len() > arena.slot_count() { self.slots.len() } else { arena.slot_count() }`; write `u32::try_from(slot_len).unwrap_or(u32::MAX)` (slot count). For every reachable state `self.slots.len() <= arena.slot_count()`, so `slot_len == arena.slot_count()`, exactly matching the `to_snapshot(arena)` padded slot count.
2. For index `idx` in `0..slot_len`: look up `self.slots.get(idx)`; if `Some(Some(entry))` write `write_bool(true)` and the present record (step 3); otherwise write `write_bool(false)` (covers `Some(None)` and padded trailing indices).
3. Present record: `write_u32(entry.owner.generation())`, `write_u8(entry.state.locomotor.code())`, `write_i32(entry.state.current_speed.to_raw())`, `write_u32(u32::try_from(entry.state.waypoints.len()).unwrap_or(u32::MAX))`, then per waypoint `x` i32 LE then `y` i32 LE.
Exact per-present record length: `1 (presence) + 4 (owner_generation) + 1 (locomotor code) + 4 (current_speed) + 4 (waypoint count) + 8 * waypoints.len()` bytes. Empty columns on an empty arena canonical bytes are exactly `[0, 0, 0, 0]`; one slot with `None` is `[1, 0, 0, 0, 0]`. For a lagging standalone `MotionColumns` (attached before `arena.alloc()` grew the arena), `write_canonical(arena, w)` emits the padded slot count and trailing absence bytes so canonical hash bytes equal the hash of the snapshot-restored columns (`from_snapshot(to_snapshot(&columns, &arena))` parity, Rule 17/32).

---

## 3. `crates/lc-sim/src/world.rs` edits (exact API/behavior)

Imports add `use crate::motion::{MotionColumns, MotionColumnsSnapshot, MotionState};`.

- `pub const SNAPSHOT_FORMAT_VERSION: u32 = 5;` (was `4`).
- `WorldSnapshot`: keep all existing fields/types/order; add `pub motions: MotionColumnsSnapshot` immediately after `pub components: EntityColumnsSnapshot` (and before `pub partition`). `WorldSnapshot` is versioned so it keeps NO `deny_unknown_fields`.
- `World` (private fields): add `motions: MotionColumns` immediately after `components`, initialized `MotionColumns::new()` in `World::new`. All existing fields/behavior unchanged. **`step_tick` is not changed in this increment.**
- `World::to_snapshot`: adds `motions: self.motions.to_snapshot(&self.entities)`.
- `World::from_snapshot` validation order (existing errors unchanged):
  1. format_version == 5 else `SnapshotError("unsupported snapshot format_version")`;
  2. existing RNG/treasuries/pending checks;
  3. `EntityArena::from_snapshot`; `EntityColumns::from_snapshot`;
  4. **new**: `let motions = MotionColumns::from_snapshot(&entities, &snap.motions).map_err(|_| SnapshotError("invalid motion columns snapshot"))?;`
  5. `PartitionGrid::from_snapshot`; `PathGrid::from_snapshot`; `Pathfinder::from_snapshot`;
  6. existing cross-checks (partition len == live count; per alive id transform exists, partition cell matches `partition_cell_of(transform.position())`, owner < player_count). Add `motions` to constructed `World`.
- `World::hash_state` canonical write order (**exact**):
  `entities.write_canonical` → `components.write_canonical` → **`motions.write_canonical(&self.entities, &mut w)`** → `partition.write_canonical` → `path_grid.write_canonical` → `pathfinder.write_canonical` → `tick` u64 → `seed` u64 → rng 4 u64 → treasuries len u32 + credits → command queue len u32 + commands → `applied_commands` u64 → `rejected_commands` u64; hash with the existing seed `0x4C43_2026_0001_0001`.
- New read-only queries (Rule 18):
  ```rust
  pub fn entity_motion(&self, id: EntityId) -> Option<&MotionState> {
      self.motions.get(&self.entities, id)
  }

  pub fn motions(&self) -> &MotionColumns {
      &self.motions
  }
  ```

---

## 4. `crates/lc-sim/src/lib.rs` edits

Add `mod locomotor;` and `mod motion;` in alphabetical module order (`clock, combat, components, entity, locomotor, motion, partition, path_grid, path_ops, pathfinder, world`). Re-export exactly:
- from `locomotor`: `LOCOMOTOR_PROFILES`, `LOCOMOTOR_PROFILE_COUNT`, `GroupMovementPriority`, `LocomotorAppearance`, `LocomotorKind`, `LocomotorProfile`, `LocomotorSurface`, `ZAxisBehavior`.
- from `motion`: `MAX_MOTION_WAYPOINTS`, `MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION`, `MotionColumns`, `MotionColumnsSnapshot`, `MotionError`, `MotionSlotSnapshot`, `MotionState`, `MotionWaypointSnapshot`.
Keep every existing module/export intact.

---

## 5. Canonical/snapshot byte effects on existing worlds

- Empty `World::new(42, 2, 100)` canonical bytes: previous `114` + empty motion section `[0,0,0,0]` (4 bytes) = **`118`**.
- p2b one-entity world (`arena` 1 slot alive, components present, no motion component): previous `199` + motion section `[1,0,0,0, 0]` (slot count 1 + present false = 5 bytes) = **`204`**.
- p2c manual world (empty arena, path grid 2×1 + one queued path request): previous `148` + `[0,0,0,0]` = **`152`**.
- p2c empty world: previous `114` + `[0,0,0,0]` = **`118`**.
- One-entity world with motion attached (section 8 test `p2e_world_hash_matches_manual_canonical_bytes_with_motion`): `13` (arena) + `64` (components) + `26` (motion: `4` slot count + `1` present + `4` owner_generation 1 + `1` Tank code `5` + `4` speed `0` + `4` waypoint count `1` + `8` waypoint x raw `131072` LE `[0,0,2,0]` y `0` `[0,0,0,0]`) + `24` (partition) + `9` (empty path grid) + `9` (empty pathfinder) + `80` (scalars) = **`225`**.

---

## 6. Required compatibility edits (exact; preserve all other assertions)

### `crates/lc-sim/tests/p2a_entity_arena_clock.rs`
- Update the `use lc_sim::{...}` import to also include `MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION, MotionColumnsSnapshot`.
- In helper `attach_default_components(snap: &mut WorldSnapshot) -> Result<(), String>`, after `snap.partition = grid.to_snapshot();` (or before returning `Ok(())`), add:
  ```rust
  snap.motions = MotionColumnsSnapshot {
      format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
      slots: vec![None; arena.slot_count()],
  };
  ```
  (Every helper call site populates `entities` before calling it, including `toggle_alive`, `different_generation`, `extra_slot`, `order_a`/`order_b`, and `p2a_world_snapshot_continuation_matches_uninterrupted_ticks`; this keeps `motions.slots.len() == arena.slot_count()`.)
- Change `assert_eq!(SNAPSHOT_FORMAT_VERSION, 4);` → `assert_eq!(SNAPSHOT_FORMAT_VERSION, 5);` (one occurrence).

### `crates/lc-sim/tests/p2b_components_partition.rs`
- Update the `use lc_sim::{...}` import to also include `MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION, MotionColumnsSnapshot`.
- In helper `apply_to_world_snapshot(snap: &mut WorldSnapshot, arena: &EntityArena, columns: &EntityColumns, grid: &PartitionGrid)`, add after `snap.partition = grid.to_snapshot();`:
  ```rust
  snap.motions = MotionColumnsSnapshot {
      format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
      slots: vec![None; arena.slot_count()],
  };
  ```
  (All `apply_to_world_snapshot` call sites — including the `extra_live` hash-sensitivity case that allocates one extra arena id, `moved_across`, `coupled_move`, snapshot roundtrip and continuation — then have matching motion slot count; `extra_live` adds no motion entry so its `motions.slots` of `[None, None, None]` remains valid for the 3-slot arena.)
- In `p2b_world_snapshot_and_hash_cover_components_and_partition`: `assert_eq!(SNAPSHOT_FORMAT_VERSION, 4);` → `5`; `assert_eq!(base_snapshot.format_version, 4);` → `5`.
- In `p2b_world_hash_matches_manual_canonical_bytes`:
  - In `expected` (after the components bytes and before the partition bytes) insert the 5-byte motion section `[1, 0, 0, 0, 0]` (slot count 1, present false); change `assert_eq!(expected.len(), 199);` → `204`.
  - In `expected_empty` (after the four zero component bytes and before the empty path-grid bytes) insert the 4-byte empty motion section `[0, 0, 0, 0]`; change `assert_eq!(expected_empty.len(), 114);` → `118`.

### `crates/lc-sim/tests/p2c_pathfinder.rs`
- Change `assert_eq!(SNAPSHOT_FORMAT_VERSION, 4);` → `5` (one occurrence).
- In `p2c_world_hash_matches_manual_canonical_bytes`:
  - In `expected` (after the zero-slot components `[0, 0, 0, 0]` and before the partition zero-cells bytes) insert `[0, 0, 0, 0]`; change `assert_eq!(expected.len(), 148);` → `152`.
  - In `expected_empty` (after the four zero component bytes and before the empty path-grid bytes) insert `[0, 0, 0, 0]`; change `assert_eq!(expected_empty.len(), 114);` → `118`.

Any other existing test that builds/replaces `WorldSnapshot.entities`/`.components` while restoring through `World::from_snapshot` must also set `snap.motions` to `MotionColumnsSnapshot { format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION, slots: vec![None; arena.slot_count()] }`; verify by running the full workspace tests (p2c uses only empty arenas in its manual snapshot tests so its motion slots stay empty).

---

## 7. `SIM_INVARIANTS.tsv` edits (append 4 rows + exact existing-row cell edits)

Append these 4 rows at end (11 tab-separated columns, header untouched; write real TSV cells without markdown backticks):

- `SI-P2E-01` | `MotionColumns` | `slots[i]` (owner + locomotor + presence) | `MotionColumns` | `attach sets Some with exact owning EntityId + locomotor; detach(id) clears exact owner; stale entries whose owner was freed/reused are preserved inert (read-only until replaced by attach of a new generation); to_snapshot(arena) pads trailing absent slots up to arena.slot_count(); snapshot restore` | `Vec<Option<MotionSlot>> dense slot-indexed, len <= arena.slot_count() between calls (attach resizes to arena.slot_count(); to_snapshot(arena) pads trailing None entries to exact arena.slot_count(); write_canonical(arena, w) uses the same padded slot count); private MotionSlot { owner: EntityId (slot == index, generation >= 1), state: MotionState }; from_snapshot rejects owner_generation 0, owner_generation > arena slot generation, and equal-generation ownership on a dead slot present in arena free_list (reusable, including u32::MAX free-list entries); stale generations < current slot gen and retired non-free-list u32::MAX dead-slot entries accepted inert; snapshot slots Vec<Option<MotionSlotSnapshot>> with owner_generation u32 + locomotor_code u8 (nested deny_unknown_fields; root versioned without deny_unknown_fields); canonical writes u32 slot count (= max(self.slots.len(), arena.slot_count())), then per slot bool presence and when present u32 owner_generation LE + u8 locomotor code 0..=6 + u32 current_speed raw LE + u32 waypoint count + waypoint x/y i32 LE pairs; written after EntityColumns and before PartitionGrid in World::hash_state` | `Y` | `Y` | `MotionColumns::to_snapshot/from_snapshot and MotionColumns::write_canonical via World::hash_state` | `motion_columns_attach_detach_and_stale_ownership,motion_columns_snapshot_canonical_bytes_and_corruption,p2e_world_snapshot_and_hash_cover_motions,p2e_world_hash_matches_manual_canonical_bytes_with_motion` | `landed-phase2`
- `SI-P2E-02` | `MotionColumns` | `slots[i].state.current_speed` | `MotionColumns` | `set only by MotionState constructor / snapshot restore in this increment (World phase 6 integrator mutation lands in INC-P2-F); immutable while attached` | `raw Q16.16 i32 in 0..=locomotor profile max_speed_bound() (max of speed and speed_damaged); snapshot MotionSlotSnapshot.current_speed raw i32; canonical i32 LE at offset after owner_generation u32 + locomotor code u8` | `Y` | `Y` | `MotionColumns::to_snapshot/from_snapshot and MotionColumns::write_canonical via World::hash_state` | `motion_state_validation_and_getters,motion_columns_snapshot_canonical_bytes_and_corruption,p2e_world_snapshot_and_hash_cover_motions,p2e_world_hash_matches_manual_canonical_bytes_with_motion` | `landed-phase2`
- `SI-P2E-03` | `MotionColumns` | `slots[i].state.waypoints` | `MotionColumns` | `set by MotionState constructor / snapshot restore in this increment (World phase 6 popping lands in INC-P2-F); immutable while attached` | `Vec<FixedVec2> remaining world-space targets in FIFO order, length <= MAX_MOTION_WAYPOINTS = 256; snapshot waypoints Vec<MotionWaypointSnapshot{x i32, y i32}> preserving order; canonical u32 count then per waypoint i32 x LE, i32 y LE; raw FixedVec2 x/y i32` | `Y` | `Y` | `MotionColumns::to_snapshot/from_snapshot and MotionColumns::write_canonical via World::hash_state` | `motion_state_validation_and_getters,motion_columns_snapshot_canonical_bytes_and_corruption,p2e_world_snapshot_and_hash_cover_motions,p2e_world_hash_matches_manual_canonical_bytes_with_motion` | `landed-phase2`
- `SI-P2E-04` | `World` | `motions` | `World` | `attach/detach only through standalone MotionColumns + World snapshot restore in this increment; World::step_tick does not mutate motions yet (phase 6 wiring lands in INC-P2-F); snapshot restore` | `WorldSnapshot.motions = MotionColumnsSnapshot (format_version 1, slots Vec<Option<MotionSlotSnapshot>>); World::hash_state writes MotionColumns::write_canonical directly after EntityColumns::write_canonical and before PartitionGrid::write_canonical; SNAPSHOT_FORMAT_VERSION bumped to 5; World::from_snapshot validates motions after components before partition grid/path state; entity_motion/motions are read-only queries; canonical byte effects: empty world 118, one-entity motion-None world 204, p2c manual 152, one-entity motion-present world 225` | `Y` | `Y` | `World::to_snapshot/from_snapshot and World::hash_state` | `p2e_world_snapshot_and_hash_cover_motions,p2e_world_hash_matches_manual_canonical_bytes_with_motion,p2e_world_snapshot_validation_rejects_motion_inconsistency` | `landed-phase2`

Existing-row cell edits (update only the named cells; keep all other cells and column tabs intact):
- `SI-P2B-05` (`PartitionGrid.cells`): in `ordering_rule`, replace the substring `written after EntityColumns before tick` with `written after MotionColumns before PathGrid/tick` (present current text: `... canonical u32 cell count then per cell i32 x LE, i32 y LE, u32 entity count, per entity u32 slot LE, u32 generation LE; written after EntityColumns before tick`).
- `SI-P2B-07` (`World.components`): in `ordering_rule`, replace `EntityColumns::write_canonical directly after EntityArena::write_canonical and before PartitionGrid/tick/seed/rng/treasuries/commands/counters` with `EntityColumns::write_canonical directly after EntityArena::write_canonical and before MotionColumns/PartitionGrid/tick/seed/rng/treasuries/commands/counters`.
- `SI-P2B-08` (`World.partition`): in `ordering_rule`, replace `PartitionGrid::write_canonical directly after EntityColumns::write_canonical and before tick/seed/rng/treasuries/commands/counters` with `PartitionGrid::write_canonical directly after MotionColumns::write_canonical and before PathGrid::write_canonical/tick/seed/rng/treasuries/commands/counters`.
- `SI-P2C-09` (`World.path_grid`): in `ordering_rule`, replace `empty grid 9 bytes => empty world length 114 (was 96), one-entity world length 199 (was 181); SNAPSHOT_FORMAT_VERSION bumped to 4` with `empty grid 9 bytes => empty world length 118 (was 114), one-entity world length 204 (was 199); SNAPSHOT_FORMAT_VERSION bumped to 5 (motion section inserted between components and partition)`.
- Do not edit any `test_ids` cell of existing rows in this increment (phase-6 test ids are added by `INC-P2-F`).

(All `test_ids` tokens must be exact existing `fn` names in `crates/**/*.rs`; `test_spec_freeze.py` checks this.)

---

## 8. Required tests (exact names; add all 8 new tests)

All tests use typed assertions, no `std::fs`, no floats, no network/Godot. Every negative test asserts a valid counter-case passes. Tests must compare `Fixed`/`Angle` via `.to_raw()` and construct expected values with `Fixed::from_raw(...)`/`Angle::from_raw(...)` (no `Fixed == i32` comparisons).

### Unit tests in `crates/lc-sim/src/locomotor.rs` (`#[cfg(test)] mod tests`)

1. `locomotor_profiles_exact_values_and_metadata`:
   - Assert `LOCOMOTOR_PROFILE_COUNT == 7`, `LOCOMOTOR_PROFILES.len() == 7`.
   - For every `LocomotorKind` in order `[BasicHuman, Dozer, Heli, Infantry, Jet, Tank, Wheeled]`: assert `code()` equals 0..=6, `from_code(code) == Some(kind)`, `from_code(7) == None`, `from_code(255) == None`, `name()` exact key, `from_name(name) == Some(kind)`, `from_name("unknown") == None`, `profile() == &LOCOMOTOR_PROFILES[usize]` (index via independent order array, not `code`).
   - Assert every raw literal in the section 1 table for all 7 profiles using `.to_raw()` for `Fixed`/`Angle` fields (`speed`, `speed_damaged`, `min_speed`, `min_turn_speed`, `turn_rate`, `turn_rate_damaged`, `acceleration`, `braking`, `lift`, `lift_damaged`, `preferred_height`) plus `stick_to_ground`, `surface`, `z_axis_behavior`, `appearance`, `group_priority`.
   - Independent conversion cross-checks from the section 1 input-integer table: for each kind compute expected via `Fixed::from_ratio(sec, 30).ok_or_else(|| "ratio".to_string())?` (speed/speed_damaged/min_speed/min_turn_speed), `Fixed::from_ratio(scalar, 900).ok_or_else(...)?` (acceleration/braking/lift/lift_damaged), `Fixed::from_int(preferred_units)` (preferred_height), and `Angle::from_raw(u16::try_from((deg * 65_536 + 5_400) / 10_800).map_err(|_| "angle".to_string())?)` (turn rates); assert equality (`to_raw()` where `Fixed`/`Angle`).
   - Non-degeneracy: assert at least 5 distinct `speed` raw values across the 7 profiles, surfaces count `(5 Ground, 2 Air)`, `stick_to_ground == (surface == LocomotorSurface::Ground)` for all 7, both `ZAxisBehavior` variants present, all 5 `LocomotorAppearance` variants present, `group_priority.is_none()` exactly for Heli and Jet, `Jet.profile().speed > Tank.profile().speed`.
2. `locomotor_effective_damaged_stats_and_lookup`:
   - For all 7 kinds assert `effective_speed(false) == speed`, `effective_speed(true) == speed_damaged`, `effective_turn_rate(false) == turn_rate`, `effective_turn_rate(true) == turn_rate_damaged`.
   - Assert `max_speed_bound().to_raw()` equals independent max of `(speed.to_raw(), speed_damaged.to_raw())` for all 7, plus explicit literals: Dozer `87381`, Tank `96119`, Jet `316757`, Wheeled `148548`, Heli `207531`, BasicHuman `69905`, Infantry `69905`.
   - Assert `speed_damaged.to_raw() < speed.to_raw()` and `turn_rate_damaged.to_raw() < turn_rate.to_raw()` for all 7 kinds.

### Unit tests in `crates/lc-sim/src/motion.rs` (`#[cfg(test)] mod tests`)

3. `motion_state_validation_and_getters`:
   - `MotionState::new(Tank, vec![])` Ok with speed raw 0, waypoints empty, locomotor Tank.
   - `MotionState::with_speed(Wheeled, Fixed::from_raw(148548), vec![FixedVec2::ZERO; 256])` Ok (cap boundary, speed at bound); `with_speed(Tank, Fixed::from_raw(96119), vec![])` Ok; `with_speed(Tank, Fixed::from_raw(96120), vec![])` Err(InvalidSpeed); `with_speed(Tank, Fixed::from_raw(-1), vec![])` Err(InvalidSpeed); `with_speed(Tank, Fixed::from_raw(96120), vec![FixedVec2::ZERO; 257])` Err(TooManyWaypoints) (waypoint cap checked first); `new(Tank, vec![FixedVec2::ZERO; 257])` Err(TooManyWaypoints); `with_speed(Heli, Fixed::from_raw(207531), vec![])` Ok and `207532` Err(InvalidSpeed).
   - Getters return exact stored values (nonzero waypoint raw x/y e.g. `(Fixed::from_raw(123), Fixed::from_raw(-456))`, speed raw 789, locomotor Jet via `with_speed(Jet, Fixed::from_raw(789), ...)`).
   - Assert all six `MotionError` `Display` strings exactly and `let _: &dyn std::error::Error = &MotionError::InvalidSpeed;`.
4. `motion_columns_attach_detach_and_stale_ownership`:
   - Fresh `MotionColumns::new()`: `slot_count()==0`, `live_count()==0`, `is_empty()==true`, `default()==new()`.
   - `attach` on empty arena with `EntityId::new(0,1)` → Err(InvalidEntity).
   - `arena.alloc()?` gives id0=(0,1); attach `MotionState::new(Tank, vec![])` Ok; `slot_count()==1`, `live_count()==1`, `is_empty()==false`, `get(&arena,id0)==Some(&state)`; attach same id0 again → Err(AlreadyAttached) with state unchanged; `detach(id0)` true then `get` None, `live_count()==0`, `slot_count()==1`; `detach(id0)` again false; attach id0 again Ok.
   - Allocate second id1=(1,1): before attach `columns.slot_count()==1`; `get(&arena,id1)` returns None (live id beyond `slots.len()`); Rule 32 lagging-arena snapshot check: `let lag = columns.to_snapshot(&arena)` has `slots.len()==2` with slot0 `Some(owner_generation 1)` and slot1 `None`; `MotionColumns::from_snapshot(&arena, &lag)` Ok and restored `to_snapshot(&arena) == lag`, restored `slot_count()==2`; Rule 17 parity: `canonical_bytes(&columns, &arena) == canonical_bytes(&restored, &arena)` (both serialize padded slot count 2: present record + trailing absence byte); the original `columns` still has `slot_count()==1` and `get(&arena,id1)==None`; attach id1 Ok grows `slot_count()==2`; get both Some; detach id1 true; detach id0 true (`live_count()==0`).
   - Stale-on-free + detach: attach id0; `arena.free(id0)` while attached; `get(&arena,id0)` returns None (not alive); `live_count()==1` (stale entry preserved); `detach(EntityId::new(0,2))` (wrong generation) returns false with no mutation; `to_snapshot(&arena)` still has slot0 `Some` with `owner_generation==1`; `detach(id0)` returns true and clears stale slot (`live_count()==0`, snapshot slot0 None). Positive counter: attach before free roundtrips.
   - Generation reuse (fresh arena + columns): alloc id0=(0,1), attach; `arena.free(id0)`; `new_id = arena.alloc()?` equals `EntityId::new(0,2)`; `get(&arena,new_id)` returns None (stale gen1 entry does not alias gen2); attach `MotionState::new(Wheeled, vec![])` for `new_id` succeeds (replaces stale entry); `get(&arena,new_id)` returns the Wheeled state; `get(&arena,id0)` None; snapshot slot0 `Some` has `owner_generation==2`.
5. `motion_columns_snapshot_canonical_bytes_and_corruption`:
   - Arena alloc id(0,1); columns attach `MotionState::with_speed(Heli, Fixed::from_raw(1234), vec![FixedVec2::new(Fixed::from_raw(1), Fixed::from_raw(2)), FixedVec2::new(Fixed::from_raw(-3), Fixed::from_raw(4))])?`.
   - Snapshot: `format_version==1`, `slots.len()==1`, slot0 `Some(MotionSlotSnapshot { owner_generation: 1, locomotor_code: 2, current_speed: 1234, waypoints: vec![MotionWaypointSnapshot{x:1,y:2}, MotionWaypointSnapshot{x:-3,y:4}] })`; `serde_json` roundtrip equal; `MotionColumns::from_snapshot(&arena, &snap)? == columns`.
   - Exact canonical bytes (34 bytes): `[1,0,0,0, 1, 1,0,0,0, 2, 210,4,0,0, 2,0,0,0, 1,0,0,0, 2,0,0,0, 253,255,255,255, 4,0,0,0]` (slot count 1; present; owner_generation 1; Heli code 2; speed 1234; waypoint count 2; two waypoints); assert `CanonicalWriter` output equals exact vector.
   - Empty columns canonical `[0,0,0,0]`; empty snapshot `MotionColumnsSnapshot{format_version:1, slots:vec![]}` restores on empty arena; on 1-slot arena rejected; positive counter `MotionColumnsSnapshot{format_version:1, slots:vec![None]}` restores on 1-slot arena with canonical `[1,0,0,0, 0]` and `live_count()==0`.
   - Corruption matrix (each `assert_ne!` mutated vs valid base and `== Err(InvalidSnapshot)`): version 2; slots len 2 on 1-slot arena; slots len 0 on 1-slot arena; `owner_generation = 0`; `owner_generation = 2` (future generation on live gen-1 arena slot); `owner_generation = u32::MAX` on live gen-1 arena slot; invalid locomotor_code 7 and 255; current_speed -1; Tank speed 96120; waypoints len 257 (construct 257 `MotionWaypointSnapshot{x:0,y:0}`).
   - Positive boundary/stale cases (restore Ok and equal expected): Tank speed 96119 with 0 waypoints; Tank with 256 waypoints and speed 0; freed-arena stale entry: alloc id(0,1) then `arena.free(id)` (slot0 dead gen2, free list [0]); snapshot with slot0 `Some(owner_generation 1, Tank speed 0, no waypoints)` restores Ok, `live_count()==1`, `get(&arena,id)==None`, canonical roundtrips `owner_generation 1`, and after `arena.alloc()` returns new id(0,2) the stale entry remains inert (`get(&arena,new_id)==None`, `attach(&arena,new_id,...)` succeeds replacing stale entry); corruption counter on the same dead-gen2 arena: slot0 `Some(owner_generation 2, ...)` is rejected (equal dead reusable generation would resurrect on next alloc); retired-arena entry: build `EntityArena::from_snapshot` with one dead slot `generation = u32::MAX`, `alive = false`, `free_list = []`, attach snapshot slot0 `Some(owner_generation u32::MAX, Tank, speed 0, no waypoints)` → restores Ok, `get` None, canonical roundtrips `u32::MAX` generation; reusable-max counter: build `EntityArena::from_snapshot` with one dead slot `generation = u32::MAX`, `alive = false`, `free_list = [0]` (valid, alloc reuses at generation `u32::MAX`), snapshot slot0 `Some(owner_generation u32::MAX, Tank, speed 0, no waypoints)` → `Err(InvalidSnapshot)` (equal dead free-list generation would resurrect on next `alloc`).
   - JSON shape: root `MotionColumnsSnapshot` JSON with unknown extra field at current version deserializes and restores Ok; `format_version:2` + unknown root field deserializes then `from_snapshot` rejects; nested slot JSON with unknown field rejected by serde; nested waypoint JSON with unknown field rejected by serde.

### Integration tests in `crates/lc-sim/tests/p2e_motion_state.rs` (`p2e_world_snapshot_and_hash_cover_motions` referenced below)

6. `p2e_world_snapshot_and_hash_cover_motions`:
   - `World::new(42, 2, 100)`: `SNAPSHOT_FORMAT_VERSION == 5`; snapshot `motions == MotionColumns::new().to_snapshot(&EntityArena::new())` (`format_version==1`, slots empty); `world.motions().slot_count()==0`, `live_count()==0`; `world.entity_motion(EntityId::new(0,1))==None`.
   - Build helper `apply_motion_entity`: arena+columns+grid+motions with one Tank entity id(0,1) at origin yaw 0 altitude 0, owner 0, template 0, health `DamageableState::new(Fixed::from_int(100), Fixed::from_int(100), ArmorId::ArmorDefault)`; motion `MotionState::with_speed(Tank, Fixed::ZERO, vec![FixedVec2::new(Fixed::from_raw(131_072), Fixed::ZERO)])`; partition insert at origin; apply `snap.entities`/`components`/`motions`/`partition` from `World::new(42, 2, 100).to_snapshot()`; `World::from_snapshot(&snap)` Ok; `world.to_snapshot() == snap`; `serde_json` bytes roundtrip equals snap; `world.entity_motion(id) == Some(&motion_state)`; `world.motions().live_count()==1`; base hash differs from empty world hash.
   - Hash sensitivity (each mutated `assert_ne!(mutated, snap)`, `World::from_snapshot(&mutated)` Ok, recovered `hash_state() != base_hash`): (a) waypoint x raw `131_072 -> 131_073`; (b) current_speed `0 -> 500`; (c) locomotor code Tank(5) -> Heli(2) with speed 500; (d) remove motion (`motions.slots[0] = None`); (e) waypoint y raw `0 -> 7`; (f) waypoints cleared to `vec![]` (valid). Also assert JSON encoding of mutated snapshot differs. (Owner-generation mutations on the live gen-1 slot are invalid and covered in test 8.)
7. `p2e_world_hash_matches_manual_canonical_bytes_with_motion`:
   - Same one-entity Tank-with-one-waypoint world as test 6. Build manual `expected` `Vec<u8>` exactly as section 5:
     - Arena 13 bytes `[1,0,0,0, 1,0,0,0, 1, 0,0,0,0]`.
     - Components 64 bytes: slot count `[1,0,0,0]`, presence `[1]`, transform x `[0,0,0,0]`, y `[0,0,0,0]`, altitude `[0,0,0,0]`, yaw `[0,0]`, owner `[0,0,0,0]`, template `[0,0]`, health state bytes `[0,0,100,0, 0,0,100,0, 0,0,100,0, 0,0,0]` + 24 zero bytes.
     - Motion 26 bytes: `[1,0,0,0, 1, 1,0,0,0, 5, 0,0,0,0, 1,0,0,0, 0,0,2,0, 0,0,0,0]`.
     - Partition 24 bytes: `[1,0,0,0, 0,0,0,0, 0,0,0,0, 1,0,0,0, 0,0,0,0, 1,0,0,0]`.
     - Empty path grid 9 bytes `[0,0,0,0, 0,0,0,0, 0]`; empty pathfinder 9 bytes `[0,0,0,0, 0, 0,0,0,0]`.
     - World scalars 80 bytes: tick 0 (8 zero), seed 42 u64 LE, `LogicRng::from_seed(42).state()` four u64 LE, treasuries len 2 `[2,0,0,0]`, credits 100 ×2 `[100,0,0,0]`, command queue len 0 `[0,0,0,0]`, applied 0 (8 zero), rejected 0 (8 zero).
     - Assert `expected.len() == 225`; assert `world.hash_state() == xxhash64(0x4C43_2026_0001_0001, &expected)`; assert hash differs from same world with motion detached (204-byte layout).
8. `p2e_world_snapshot_validation_rejects_motion_inconsistency`:
   - Base valid world from test 6. Each corrupted snapshot `assert_ne!(corrupted, base)` and `World::from_snapshot(&corrupted).is_err()`: old `format_version` 4; `motions.format_version = 2`; `motions.slots.clear()`; `motions.slots.push(None)` making len 2 vs arena 1; `slot.owner_generation = 0`; `slot.locomotor_code = 7`; `slot.locomotor_code = 255`; `slot.current_speed = -1`; `slot.current_speed = 96_120` (Tank bound 96_119); `slot.waypoints = vec![MotionWaypointSnapshot{x:0,y:0}; 257]`.
   - Additional corrupted cases (assert_invalid): `slot.owner_generation = 2` (future generation on live gen-1 slot); `slot.owner_generation = u32::MAX` on live gen-1 slot.
   - Positive counter-cases restoring Ok: slot `None` (motion absent); `slot.current_speed = 96_119`; 256 waypoints; `slot.locomotor_code = 2` (Heli) with `current_speed = 500`.
   - Stale-motion-on-dead-slot World counter-test: construct a snapshot from `World::new(42, 2, 100).to_snapshot()` with arena from `EntityArena::new()` + alloc id(0,1) + free id (slot0 dead gen2, free_list [0]), `components = EntityColumnsSnapshot { format_version: 1, slots: vec![None] }`, partition empty, `motions.slots = vec![Some(MotionSlotSnapshot { owner_generation: 1, locomotor_code: 5, current_speed: 0, waypoints: vec![] })]`; `World::from_snapshot` Ok; `world.to_snapshot() == stale_snap`; `world.entity_motion(EntityId::new(0,1)) == None`; `world.motions().live_count()==1`; mutate stale slot `owner_generation = 2` (equal dead reusable gen) → `World::from_snapshot` Err; mutate `owner_generation = 3` → Err.
   - JSON checks: root world snapshot JSON with unknown extra root field at version 5 deserializes and restores Ok; nested `motions` slot unknown field rejected by serde; `motions` root unknown field at format_version 1 deserializes and restores Ok; at format_version 2 + unknown root field deserializes then world restore rejects.

---

## 9. Machine gate expectations

- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (all existing 128 tests plus 8 new tests = 136 passed, 0 failed, 0 ignored), `py -3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json` OK.
- `py -3 -m unittest tools.asset_gen.tests.godot_port.test_spec_freeze` passes (all `SIM_INVARIANTS.tsv` rows 11 columns, save/hash flags equal, all `test_ids` resolve to real Rust `fn` names).
- `lc-soak` debug vs release hash-trace remains identical; `lc-gdext` builds; existing Godot E2E and Phase 1 PCK exit gate remain green (no world hash hardcoded there).
- Full `py -3 scripts/ci_phase0.py` green with `cargo_tests_passed = 136`, 0 ignored, 0 skipped Python.
