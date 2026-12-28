# Spec Card `INC-P2-B` — Entity Component Columns, 40-Unit `PartitionGrid`, and `World` State Coverage

- **id:** `INC-P2-B`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat)
- **title:** `lc-sim` entity component columns (`EntityTransform`, owner, template index, `DamageableState` health) + deterministic 40-unit `PartitionGrid` (insert/remove/move/cell queries ordered by `EntityId`) + `World` snapshot/hash/read-only query integration + `SIM_INVARIANTS.tsv` rows
- **depends_on:** `INC-P0-A` (`World`, `WorldSnapshot`, `CanonicalWriter`, `xxhash64`), `INC-C3` (`DamageableState`, `DamageableSnapshot`, `ArmorId`), `INC-P2-A` (`EntityId`, `EntityArena`, `SimPhase`, `SNAPSHOT_FORMAT_VERSION == 2`)
- **non-goals:** `World` public spawn/despawn mutators, `PlayerCommand`, movement/locomotor integration, pathfinder, shroud, combat/damage application through `World`, tick-phase mutation of components or partition cells, snapshot byte-serialization format (`bincode`/`.lcsave`), network/Godot changes. Those land in later Phase 2 increments.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-sim/src/components.rs` (**new** — `EntityTransform`, `TransformSnapshot`, `EntitySlotComponentsSnapshot`, `EntityColumnsSnapshot`, `EntityColumns`, `EntityColumnsError`, `ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION`, `#[cfg(test)] mod tests` unit tests).
2. `crates/lc-sim/src/partition.rs` (**new** — `PARTITION_CELL_SIZE_RAW`, `PARTITION_CELL_SIZE`, `MIN_PARTITION_CELL`, `MAX_PARTITION_CELL`, `PARTITION_GRID_SNAPSHOT_FORMAT_VERSION`, `PartitionCell`, `partition_cell_of`, `PartitionCellSnapshot`, `PartitionGridSnapshot`, `PartitionGrid`, `PartitionError`, `#[cfg(test)] mod tests` unit tests).
3. `crates/lc-sim/src/world.rs` (**EDIT** — bump `SNAPSHOT_FORMAT_VERSION` to `3`; add `components: EntityColumns` + `partition: PartitionGrid` private fields to `World`; add `components: EntityColumnsSnapshot` + `partition: PartitionGridSnapshot` public fields to `WorldSnapshot`; integrate creation/validation/hash; add read-only entity component/partition query methods. **Keep every existing inline test body and assertion unchanged** — only update imports if needed so they still compile).
4. `crates/lc-sim/src/lib.rs` (**EDIT** — add `mod components; mod partition;` and re-export all new public items listed below; keep all existing re-exports intact).
5. `crates/lc-sim/tests/p2b_components_partition.rs` (**new** integration tests).
6. `crates/lc-sim/tests/p2a_entity_arena_clock.rs` (**EDIT — compatibility only**, exact changes in section 4; preserve every existing test name and assertion intent, no test deletion/weakening).
7. `docs/godot-port/SIM_INVARIANTS.tsv` (**APPEND ONLY** — append exactly 8 new rows `SI-P2B-01`..`SI-P2B-08` at end; never edit existing lines/header; pure LF, trailing newline, each row exactly 11 tab-separated columns).

## NEVER-EDIT / locked files

- `crates/lc-sim/src/combat.rs`, `crates/lc-sim/src/entity.rs`, `crates/lc-sim/src/clock.rs`, `crates/lc-math/**`, `crates/lc-data/**`, `crates/lc-net/**`, `crates/lc-gdext/**`, `crates/lc-soak/**`, all `Cargo.toml`/`Cargo.lock` (no new dependencies — `lc_math::{Fixed, FixedVec2, Angle, CanonicalWriter, xxhash64}`, `serde`, `serde_json` dev-dep already available in `lc-sim`).
- `docs/godot-port/LOCKED_ORACLES.json`, all hash-locked oracle files, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this card already committed), all other spec cards/oracles, `LICENSE.md`, `tools/**`, `scripts/**`, `godot/**`.

## Hard rules (machine gates enforce)

- **Do NOT run `cargo`, `rustc`, or `git`.** Orchestrator runs all builds/tests/commits serially after you finish.
- Non-test code in `lc-sim`: zero floats (`f32`/`f64` tokens or float literals — no decimal points in numeric literals), zero `HashMap`/`HashSet` (`std::collections::BTreeMap` is allowed; no `BTreeSet` needed), zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`/`Instant`/`SystemTime`, zero `std::fs` (also forbidden in integration tests by Clippy `disallowed_methods`), zero `.unwrap()`/`.expect(`. Use `Result`/`Option` + `match`/`if let`/`?` in non-test code. Prefer `.get()`/`.get_mut()` with explicit `ok_or`/`let Some(..) = ... else` over unchecked indexing; any indexing must be provably in-bounds in the same function.
- Avoid narrowing `as` casts: use `usize::try_from`, `u32::try_from`, `u16::try_from`, `i32::try_from` with typed fallbacks (`unwrap_or(u32::MAX)` for length-prefix writers, `InvalidSnapshot`/`CapacityExceeded` for untrusted data). Do not use `as usize`/`as u32`/`as i32` on external/snapshot/free-list/query values. `phase.number()`/`as u8`-style existing code untouched. Clippy `-D warnings` must be clean (watch `manual_unwrap_or`, `manual_div_ceil`, `needless_range_loop`, `redundant_closure`).
- Debug vs release must behave identically: no unchecked overflow. `Fixed`/`Angle` arithmetic uses existing saturating/wrapping ops. No `i32`/`u32`/`i64` `+`/`-`/`*` on potentially unbounded snapshot values without `checked_*`/`saturating_*` or a proven bound. Cell coordinate computation uses floor division on widened `i64` (`div_euclid` with positive constant divisor) and bounded conversion; no float/rounding ambiguity.
- SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` at top of every new Rust file. Pure LF line endings, no trailing whitespace. `cargo fmt --all -- --check` clean.
- Versioned snapshot DTOs must NOT carry `#[serde(deny_unknown_fields)]` on the versioned root struct (`REVIEW_RULES.md` Rule 16): `EntityColumnsSnapshot` and `PartitionGridSnapshot` have NO `deny_unknown_fields`; nested non-versioned element structs (`TransformSnapshot`, `EntitySlotComponentsSnapshot`, `PartitionCellSnapshot`) keep `#[serde(deny_unknown_fields)]` (same pattern as `EntityArenaSnapshot`/`EntitySlotSnapshot` from `INC-P2-A`).
- Keep non-test additions within ~650 lines total across new/edit files (target ~500–600); no `todo!()`/`unimplemented!()`/dummy no-op success/paragraph excuse comments. Avoid `clippy::dead_code` warnings: every private helper must be used; all public items listed below are re-exported from the crate root and do not warn.

## Clean-room / spec references

- `PLAN.md` §6.3 lines 238–243: sim coordinates are SAGE `(x, y)` ground plane + altitude `z`; map cell `10.0`, **partition cell size `40.0`**, pathfinding cell `10.0`; no floats in sim state.
- `PLAN.md` §7.1 lines 269–275: `World` owns components as slot-indexed dense/Option columns; all iteration walks slots `0..slots.len()` ascending; no `HashMap`/`HashSet`; hash covers living entities (position, yaw, health, owner, ...) and partition/shroud state; snapshot covers every mutable field.
- `PLAN.md` §7.2 line 296 (phase 7): partition occupancy updates from entity positions; queries deterministic ordered by `EntityId` with full `(slot, generation)` tie-break.
- `PLAN.md` §10.1 line 470–472: explicit snapshot serialization of slot generations + free-list order; all components by slot; post-load continuation must allocate identical entity identities and produce identical hashes.
- `PORTING.md` §1 lines 14–22: `EntityId` comparisons/sorting use `(slot, generation)`; templates referenced by dense `template_index` (never cloned per entity); `PartitionGrid` uses deterministic `BTreeMap`/fixed-grid arrays with `PartitionCellSize = 40` from `GameData.ini`; queries return candidates sorted by `(EntityId.slot, EntityId.generation)`.
- `PORTING.md` §2 rule 3 (squared distances must not live in `Fixed`), rule 6 (coordinate convention), §3 rule 1 (canonical little-endian fixed-width ints, bool `0`/`1`, `u32` length prefixes), §5 rule 1 (`Fixed`/`Angle` do NOT derive `Serialize`/`Deserialize` — runtime structs hold `Fixed`/`Angle`; snapshot DTOs store raw `i32`/`u16`).
- `REVIEW_RULES.md` Rules 10 (no unordered collections), 12 (panic-free sim), 13 (debug/release equivalence), 14 (no unchecked rounding/narrowing), 16 (versioned enum/snapshot serde stability), 17 (SIM_INVARIANTS save/hash parity), 18 (`World` façade boundary), 32 (snapshot contract total over reachable API states).
- Exported `gamedata.data` validates `partition_cell_size == "40"` (`INC-P1-E`, `lc-data/src/validate.rs`); `PARTITION_CELL_SIZE` is `Fixed::from_raw(40 * 65_536)` = raw `2_621_440`.

---

## 1. `crates/lc-sim/src/components.rs` (exact public API & semantics)

```rust
use lc_math::{Angle, CanonicalWriter, Fixed, FixedVec2};
use serde::{Deserialize, Serialize};

use crate::combat::{DamageableSnapshot, DamageableState};
use crate::entity::{EntityArena, EntityId};

pub const ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION: u32 = 1;
```

### Runtime `EntityTransform`

```rust
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct EntityTransform {
    position: FixedVec2, // private; horizontal (x, y) world units
    altitude: Fixed,     // private; SAGE z altitude
    yaw: Angle,          // private; u16 binary angle
}
```
- `pub fn new(position: FixedVec2, altitude: Fixed, yaw: Angle) -> Self`.
- `pub fn position(&self) -> FixedVec2` (returns by value; `FixedVec2` is `Copy`).
- `pub fn altitude(&self) -> Fixed`.
- `pub fn yaw(&self) -> Angle`.
- `pub fn to_snapshot(&self) -> TransformSnapshot`:
  `position_x: self.position.x.to_raw()`, `position_y: self.position.y.to_raw()`, `altitude: self.altitude.to_raw()`, `yaw: self.yaw.to_raw()`.
- `pub fn from_snapshot(snap: &TransformSnapshot) -> Self`: converts raw fields via `Fixed::from_raw` / `Angle::from_raw`. No fields can be invalid.

### Snapshot DTOs

```rust
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransformSnapshot {
    pub position_x: i32,
    pub position_y: i32,
    pub altitude: i32,
    pub yaw: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntitySlotComponentsSnapshot {
    pub transform: TransformSnapshot,
    pub owner: u32,
    pub template_index: u16,
    pub health: DamageableSnapshot,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
// NO #[serde(deny_unknown_fields)] — versioned root DTO (Rule 16).
pub struct EntityColumnsSnapshot {
    pub format_version: u32,
    pub slots: Vec<Option<EntitySlotComponentsSnapshot>>,
}
```

### Error

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum EntityColumnsError {
    CapacityExceeded,
    Desynchronized,
    InvalidSnapshot,
}
```
- `Display` exact static messages: `"entity columns capacity exceeded"`, `"entity columns are out of sync with entity arena"`, `"invalid entity columns snapshot"`; implement `std::error::Error`.

### Runtime `EntityColumns`

Private per-slot component struct (all four columns share one presence `Option` so partial presence is unrepresentable):
```rust
#[derive(Clone, Debug, PartialEq, Eq)]
struct EntitySlotComponents {
    transform: EntityTransform,
    owner: u32,
    template_index: u16,
    health: DamageableState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityColumns {
    slots: Vec<Option<EntitySlotComponents>>, // index = arena slot; len == arena.slot_count() when synced
}
```
- `impl Default for EntityColumns` → `Self::new()`.
- `pub fn new() -> Self` — empty `slots`.
- `pub fn slot_count(&self) -> usize` → `self.slots.len()`.
- `pub fn live_count(&self) -> usize` → count of `Some`.
- `pub fn is_empty(&self) -> bool` → `self.live_count() == 0`.
- `pub fn spawn(&mut self, arena: &mut EntityArena, transform: EntityTransform, owner: u32, template_index: u16, health: DamageableState) -> Result<EntityId, EntityColumnsError>`:
  1. If `self.slots.len() != arena.slot_count()`, return `Err(EntityColumnsError::Desynchronized)` **without mutating arena or columns**.
  2. `let id = arena.alloc().map_err(...)` mapping `ArenaError::CapacityExceeded` → `EntityColumnsError::CapacityExceeded`, `ArenaError::InvalidSnapshot` → `EntityColumnsError::InvalidSnapshot`. On error no columns mutation.
  3. Convert `id.slot()` to `usize` via `usize::try_from(...).map_err(|_| InvalidSnapshot)?`. Since `arena` enforces `MAX_ENTITY_SLOTS`, this cannot fail. If `slot_idx == self.slots.len()` (fresh slot), `self.slots.push(None)`. If `slot_idx > self.slots.len()` return `Err(InvalidSnapshot)` (unreachable via valid arena; note arena was already mutated only in impossible case). Obtain slot via `self.slots.get_mut(slot_idx)`; if missing return `Err(InvalidSnapshot)`.
  4. Store `Some(EntitySlotComponents { transform, owner, template_index, health })` and return `Ok(id)`. (Reused slot overwrites no stale entry because `despawn` cleared it; if a caller mutated `arena` directly behind the columns' back, overwriting with fresh components keeps the columns aligned with the new live generation.)
- `pub fn despawn(&mut self, arena: &mut EntityArena, id: EntityId) -> bool`:
  - If `self.slots.len() != arena.slot_count()` → `false` (no mutation to arena or columns).
  - If `!arena.is_alive(id)` → `false` (no mutation).
  - Convert `id.slot()` to `usize`; `self.slots.get(slot_idx)` must be `Some(Some(_))`; if missing/`None` → `false` **without freeing arena** (fail closed before mutation).
  - Call `if !arena.free(id) { return false; }`; then set `slots[slot_idx] = None`; return `true`. (On success both arena slot is dead/incremented/possibly free-listed and columns slot is `None`.)
- Read-only getters (all take `&self, arena: &EntityArena, id: EntityId`; return `Option`; resolve generational identity through `arena.is_alive(id)` first so stale/wrong-generation/foreign ids always return `None`):
  - `pub fn transform(&self, arena: &EntityArena, id: EntityId) -> Option<&EntityTransform>`
  - `pub fn owner(&self, arena: &EntityArena, id: EntityId) -> Option<u32>` (copied `u32`)
  - `pub fn template_index(&self, arena: &EntityArena, id: EntityId) -> Option<u16>` (copied `u16`)
  - `pub fn health(&self, arena: &EntityArena, id: EntityId) -> Option<&DamageableState>`
  - Implementation: if `!arena.is_alive(id)` return `None`; convert `id.slot()` to `usize` via `usize::try_from(id.slot()).ok()?`; `self.slots.get(idx)?.as_ref()` then project field. Never panic or index unchecked.
- `pub fn to_snapshot(&self) -> EntityColumnsSnapshot`:
  - `format_version: ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION`;
  - `slots`: map each `Option<EntitySlotComponents>` in ascending slot order to `Option<EntitySlotComponentsSnapshot>` via `as_ref().map(...)` with `transform.to_snapshot()`, same `owner`, `template_index`, `health.to_snapshot()`.
- `pub fn from_snapshot(arena: &EntityArena, snap: &EntityColumnsSnapshot) -> Result<Self, EntityColumnsError>`:
  Validate in this order, returning `Err(EntityColumnsError::InvalidSnapshot)` on any failure (never panic, never silently normalize):
  1. `snap.format_version == ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION`.
  2. `snap.slots.len() <= MAX_ENTITY_SLOTS` (import from `crate::entity::MAX_ENTITY_SLOTS`) — bounds check before allocating.
  3. `snap.slots.len() == arena.slot_count()`.
  4. Build `alive_mask: Vec<bool>` of length `snap.slots.len()` (allocation after caps): iterate `arena.iter_alive()` (ascending slot order); convert `id.slot()` to usize; mark `alive_mask[idx] = true` via `.get_mut(idx)` (error if out of range). Count of live ids ≤ slots.len by arena invariant.
  5. For each index `i` in `0..snap.slots.len()`:
     - `Some(slot_snap)`: `alive_mask[i]` must be `true` (else dead slot has components → invalid); validate health via `DamageableState::from_snapshot(&slot_snap.health).map_err(|_| InvalidSnapshot)?`; build `EntitySlotComponents { transform: EntityTransform::from_snapshot(&slot_snap.transform), owner: slot_snap.owner, template_index: slot_snap.template_index, health }`.
     - `None`: `alive_mask[i]` must be `false` (else live slot missing components → invalid).
     Return `Ok(EntityColumns { slots })` with exact slot alignment. Do not recompute/alter component values.
- `pub fn write_canonical(&self, w: &mut CanonicalWriter)` — exact stream appended to caller's writer (no domain hash inside):
  1. `w.write_u32(u32::try_from(self.slots.len()).unwrap_or(u32::MAX))`.
  2. For each slot in ascending index order `0..slots.len()`:
     - `None`: `w.write_bool(false)` (1 byte `0`).
     - `Some(c)`: `w.write_bool(true)` (1 byte `1`); then `w.write_fixed(c.transform.position.x)` (raw i32 LE), `w.write_fixed(c.transform.position.y)` (raw i32 LE), `w.write_fixed(c.transform.altitude)` (raw i32 LE), `w.write_angle(c.transform.yaw)` (raw u16 LE), `w.write_u32(c.owner)`, `w.write_u16(c.template_index)`, `w.write_bytes(&c.health.state_bytes())` (exactly the 39-byte `DamageableState::state_bytes()` layout documented in `SI-C3-01..09`; do not duplicate/reimplement the field layout).
  Present slot record size = `1 + 14 (transform) + 4 + 2 + 39 = 60` bytes; absent slot = 1 byte; prefix = 4 bytes.
- All state is covered by `to_snapshot`/`from_snapshot` and `write_canonical`.

## 2. `crates/lc-sim/src/partition.rs` (exact public API & semantics)

```rust
use std::collections::BTreeMap;

use lc_math::{CanonicalWriter, Fixed, FixedVec2};
use serde::{Deserialize, Serialize};

use crate::entity::{EntityId, MAX_ENTITY_SLOTS};

/// 40 world units in Q16.16: 40 * 65_536 = 2_621_440.
pub const PARTITION_CELL_SIZE_RAW: i32 = 40 * Fixed::SCALE;
pub const PARTITION_CELL_SIZE: Fixed = Fixed::from_raw(PARTITION_CELL_SIZE_RAW);
/// Exact representable cell coordinate bounds for any `FixedVec2` input:
/// floor(i32::MIN / 2_621_440) = -820, floor(i32::MAX / 2_621_440) = 819.
pub const MIN_PARTITION_CELL: i32 = -820;
pub const MAX_PARTITION_CELL: i32 = 819;
pub const PARTITION_GRID_SNAPSHOT_FORMAT_VERSION: u32 = 1;
```

### `PartitionCell` & `partition_cell_of`

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartitionCell {
    pub x: i32,
    pub y: i32,
}
```
- Derived `Ord` is lexicographic `x` first, then `y` (field order).
- `pub fn partition_cell_of(position: FixedVec2) -> PartitionCell`:
  - For each axis raw `r = component.to_raw()` (`i32`), compute `q = i64::from(r).div_euclid(i64::from(PARTITION_CELL_SIZE_RAW))` (mathematical floor division since divisor is positive; note `div_euclid` rounds toward negative infinity for positive divisor).
  - Convert `q` to `i32` via `i32::try_from(q).unwrap_or(...)` (cannot fail: `q` ∈ `[-820, 819]`); result `PartitionCell { x, y }`.
  - Examples (must be tested): raw `0` → cell `(0,0)`; raw `2_621_439` (40 − 1 LSB) → `(0,0)`; raw `2_621_440` (40) → `(1,0)`; raw `-1` → `(-1,0)`; raw `-2_621_440` (−40) → `(-1,0)`; raw `-2_621_441` (−40 − 1 LSB) → `(-2,0)`; same on y; `FixedVec2::new(Fixed::from_raw(i32::MAX), Fixed::from_raw(i32::MAX))` → `(819,819)`; `i32::MIN` components → `(-820,-820)`.

### Snapshot DTOs

```rust
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartitionCellSnapshot {
    pub x: i32,
    pub y: i32,
    pub entities: Vec<EntityId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
// NO #[serde(deny_unknown_fields)] — versioned root DTO (Rule 16).
pub struct PartitionGridSnapshot {
    pub format_version: u32,
    pub cells: Vec<PartitionCellSnapshot>,
}
```

### Error

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PartitionError {
    DuplicateEntity,
    CapacityExceeded,
    InvalidEntityId,
    InvalidSnapshot,
}
```
- `Display` exact static messages: `"entity already present in partition grid"`, `"partition grid capacity exceeded"`, `"invalid entity id for partition grid"`, `"invalid partition grid snapshot"`; implement `std::error::Error`.

### Runtime `PartitionGrid`

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartitionGrid {
    cells: BTreeMap<PartitionCell, Vec<EntityId>>, // every Vec is non-empty and strictly ascending by EntityId
    locations: BTreeMap<EntityId, PartitionCell>,  // derived inverse index, always in sync with cells
}
```
Invariants: every cell vector is non-empty and strictly ascending by `EntityId`; every tracked entity occurs in exactly one cell; `locations` is the exact inverse of `cells`; `cells.len() <= MAX_ENTITY_SLOTS`; total tracked entities `<= MAX_ENTITY_SLOTS`. Uniqueness is by full `EntityId` (a standalone grid may hold two different generations of the same slot, e.g. `(0,1)` and `(0,2)`, as distinct keys; valid `World` cross-validation ensures only live arena ids occur there).
- `impl Default for PartitionGrid` → `Self::new()`.
- `pub fn new() -> Self` — empty maps.
- `pub fn len(&self) -> usize` — tracked entity count (`locations.len()`).
- `pub fn is_empty(&self) -> bool` — `self.len() == 0`.
- `pub fn cell_count(&self) -> usize` — number of non-empty cells (`cells.len()`).
- `pub fn contains(&self, id: EntityId) -> bool` — `locations.contains_key(&id)`.
- `pub fn cell_of(&self, id: EntityId) -> Option<PartitionCell>` — `locations.get(&id).copied()`.
- Private helper `fn is_valid_entity_id(id: EntityId) -> bool`: `id.slot() < u32::try_from(MAX_ENTITY_SLOTS).unwrap_or(u32::MAX)` AND `id.generation() >= 1` (generation `0` is never a live arena entity).
- `pub fn insert(&mut self, id: EntityId, position: FixedVec2) -> Result<(), PartitionError>`:
  1. If `!is_valid_entity_id(id)` → `Err(InvalidEntityId)`.
  2. If `self.locations.contains_key(&id)` → `Err(DuplicateEntity)` (no mutation).
  3. If `self.locations.len() >= MAX_ENTITY_SLOTS` → `Err(CapacityExceeded)` (no mutation).
  4. `cell = partition_cell_of(position)`; insert `id` into `cells[cell]` keeping strict ascending `EntityId` order (binary search/partition point then `Vec::insert`; duplicate impossible after step 2 but treat binary-search `Ok` as `Err(DuplicateEntity)` without mutation); insert `locations[id] = cell`. Return `Ok(())`.
- `pub fn remove(&mut self, id: EntityId) -> bool`:
  - `let Some(cell) = self.locations.get(&id).copied() else { return false; };` (do not mutate yet).
  - Look up `cells.get_mut(&cell)` and binary-search `id`; if either lookup fails return `false` **without mutating `cells` or `locations`** (fail closed; never leave `locations` out of sync).
  - Remove `id` from the cell vector keeping order; if the vector becomes empty remove the cell entry from `cells` (never keep empty cells); then remove `id` from `locations`; return `true`.
- `pub fn move_entity(&mut self, id: EntityId, new_position: FixedVec2) -> bool`:
  - If `id` not tracked (`locations.get(&id)` None) → `false`, no mutation.
  - `new_cell = partition_cell_of(new_position)`. If `new_cell == old_cell` → return `true` with no structural change (grid stores only cell membership, not sub-cell coordinates).
  - Otherwise validate that the old cell exists in `cells` and contains `id` before mutating (if not, return `false` with no mutation); remove `id` from old cell (cleanup old cell if empty), insert into new cell preserving strict ascending `EntityId` order (duplicate impossible because `id` was removed from old cell and is not yet in new cell), update `locations[id] = new_cell`; return `true`.
- `pub fn entities_in_cell(&self, cell: PartitionCell) -> &[EntityId]` — sorted ascending slice for that cell; empty slice `&[]` when absent.
- `pub fn query_cells(&self, min: PartitionCell, max: PartitionCell) -> Vec<EntityId>`:
  - If `min.x > max.x || min.y > max.y` → return empty `Vec` (never panic; bounds inverted).
  - Collect every entity from every non-empty cell whose `cell.x >= min.x && cell.x <= max.x && cell.y >= min.y && cell.y <= max.y`. (Use `self.cells.range(min..=max)` then filter `y`; BTreeMap range is lexicographic and safe because `min <= max` is guaranteed by the earlier per-axis check; or iterate/filter if clearer — either way no huge coordinate loops and no overflow.) Sort collected ids ascending via `out.sort()` (total `EntityId` order `(slot, generation)`); return `Vec<EntityId>` with no duplicates.
- `pub fn to_snapshot(&self) -> PartitionGridSnapshot`:
  - `format_version: PARTITION_GRID_SNAPSHOT_FORMAT_VERSION`;
  - `cells`: map cells in `BTreeMap` ascending `(x, y)` order to `PartitionCellSnapshot { x: cell.x, y: cell.y, entities: vec.clone() }` (entities already sorted ascending).
- `pub fn from_snapshot(snap: &PartitionGridSnapshot) -> Result<Self, PartitionError>`:
  Validate in this order, returning `Err(PartitionError::InvalidSnapshot)` on any failure (no panic, no silent normalization):
  1. `snap.format_version == PARTITION_GRID_SNAPSHOT_FORMAT_VERSION`.
  2. `snap.cells.len() <= MAX_ENTITY_SLOTS` (bounds check before allocation).
  3. Iterate `snap.cells` in order maintaining `prev_cell: Option<PartitionCell>` and `total_entities: usize = 0`:
     - `snap.x` and `snap.y` each must be within `MIN_PARTITION_CELL..=MAX_PARTITION_CELL`.
     - Cell `(x, y)` must be strictly greater than `prev_cell` if present (rejects unsorted and duplicate cell coordinates); set `prev_cell = Some(cell)`.
     - `entities` must be non-empty.
     - Every entry's `id` must satisfy `is_valid_entity_id(id)`.
     - Reset `prev_id: Option<EntityId> = None` at the start of each cell. For each `id`, reject if `let Some(prev) = prev_id` and `prev >= id` (equivalently require `prev_id.is_none_or(|p| p < id)` / `prev_id.map_or(true, |p| p < id)` — note `map_or(false, ...)` would reject the first entry of every cell); then set `prev_id = Some(id)`. This enforces strictly ascending entries (rejects unsorted and duplicates within a cell).
     - `total_entities = total_entities.checked_add(entities.len()).ok_or(InvalidSnapshot)?`; if `total_entities > MAX_ENTITY_SLOTS` → `InvalidSnapshot`. Check **before** inserting/cloning into result maps (bounded allocation).
     - Insert each id into `locations`; if `locations.insert(id, cell).is_some()` → `InvalidSnapshot` (duplicate entity id across cells).
     - Insert `(cell, entities.clone())` into `cells`.
  4. Return `Ok(PartitionGrid { cells, locations })`; `locations` is rebuilt deterministically from the snapshot (never serialized separately).
- `pub fn write_canonical(&self, w: &mut CanonicalWriter)` — exact stream appended to caller's writer (no domain hash inside):
  1. `w.write_u32(u32::try_from(self.cells.len()).unwrap_or(u32::MAX))`.
  2. For each cell in ascending `PartitionCell` order `(x, y)`: `w.write_i32(cell.x)`, `w.write_i32(cell.y)`, `w.write_u32(u32::try_from(entities.len()).unwrap_or(u32::MAX))`; then for each `id` in the cell's sorted vector: `w.write_u32(id.slot())`, `w.write_u32(id.generation())`.
- `pub fn from_snapshot` total contract: every grid reachable through public `new`/`insert`/`remove`/`move_entity` must serialize then restore identically (`from_snapshot(&to_snapshot()) == Ok(grid)`), because `insert` rejects invalid ids, empty cells are never produced, sorting/order invariants are maintained, and caps match `MAX_ENTITY_SLOTS`.
- All state (`cells` + derived `locations`) is covered by `to_snapshot`/`from_snapshot` and `write_canonical`. `locations` is an explicit **derived-cache exception under `REVIEW_RULES.md` Rule 17**: it is never independently mutable, every mutation updates it atomically with `cells`, it is rebuilt identically from `cells` inside `from_snapshot`, and it is intentionally omitted from snapshot/hash (`SIM_INVARIANTS.tsv` row `SI-P2B-06` records N/N with this justification).

## 3. `crates/lc-sim/src/world.rs` edits (exact API/behavior)

Imports add:
```rust
use crate::components::{EntityColumns, EntityColumnsSnapshot, EntityTransform};
use crate::combat::DamageableState;
use crate::partition::{PartitionGrid, PartitionGridSnapshot, partition_cell_of};
```
(adjust existing imports; avoid unused imports — do not import `FixedVec2` in `world.rs`, it is unused there).

- `pub const SNAPSHOT_FORMAT_VERSION: u32 = 3;` (was `2`; incompatible layout gained `components` + `partition`).
- `World` gains private fields `components: EntityColumns`, `partition: PartitionGrid`, initialized `EntityColumns::new()` / `PartitionGrid::new()` in `World::new`. All existing fields/behavior unchanged.
- `WorldSnapshot` gains public fields appended after existing `entities` (keep existing field names/types/order intact):
  ```rust
  pub components: EntityColumnsSnapshot,
  pub partition: PartitionGridSnapshot,
  ```
- `World::to_snapshot(&self) -> WorldSnapshot` populates `format_version: 3`, existing fields unchanged, `components: self.components.to_snapshot()`, `partition: self.partition.to_snapshot()`.
- `World::from_snapshot(snap: &WorldSnapshot) -> Result<Self, SnapshotError>`:
  Validate in this order (existing errors unchanged):
  1. `snap.format_version == SNAPSHOT_FORMAT_VERSION` else `Err(SnapshotError("unsupported snapshot format_version"))`.
  2. existing non-zero RNG check, existing `treasuries.len() > 64 || pending_commands.len() > MAX_PENDING_COMMANDS` check.
  3. `let entities = EntityArena::from_snapshot(&snap.entities).map_err(|_| SnapshotError("invalid entity arena snapshot"))?;`
  4. `let components = EntityColumns::from_snapshot(&entities, &snap.components).map_err(|_| SnapshotError("invalid entity columns snapshot"))?;`
  5. `let partition = PartitionGrid::from_snapshot(&snap.partition).map_err(|_| SnapshotError("invalid partition grid snapshot"))?;`
  6. Cross-validation (fail closed, no mutation):
     - `if partition.len() != entities.live_count() { return Err(SnapshotError("partition grid does not match entities")); }`
     - `let player_count = u32::try_from(snap.treasuries.len()).unwrap_or(u32::MAX);`
     - For every `id` in `entities.iter_alive()` (ascending slot order):
       - `let Some(transform) = components.transform(&entities, id) else { return Err(SnapshotError("invalid entity columns snapshot")); };`
       - `if partition.cell_of(id) != Some(partition_cell_of(transform.position())) { return Err(SnapshotError("partition grid does not match entities")); }`
       - `let Some(owner) = components.owner(&entities, id) else { return Err(SnapshotError("invalid entity columns snapshot")); };`
       - `if owner >= player_count { return Err(SnapshotError("entity owner out of range")); }`
     (Because `partition.len() == entities.live_count()` and every live id is checked present, the grid cannot contain extra non-live entities.)
  7. Construct `World` with validated `entities`, `components`, `partition` and existing fields copied as before (treasuries, pending commands, counters, rng). `EntityId`/component values are never renumbered or normalized.
- `World::hash_state(&self) -> u64` — canonical write order becomes:
  1. **`self.entities.write_canonical(&mut w);` FIRST (unchanged prefix)**
  2. **`self.components.write_canonical(&mut w);`**
  3. **`self.partition.write_canonical(&mut w);`**
  4. existing order unchanged: `write_u64(tick)`, `write_u64(seed)`, 4×`write_u64(rng state)`, `write_u32(treasuries.len)`, each `write_u32(credits)`, `write_u32(command_queue.len)`, tagged commands (`1`/`2`), `write_u64(applied_commands)`, `write_u64(rejected_commands)`, then `xxhash64(0x4C43_2026_0001_0001, w.as_slice())`.
  (Arena remains the first write; `rejected_commands` remains the last `write_u64`; empty world still writes 4 zero bytes for components slot count and 4 zero bytes for partition cell count between arena bytes and tick.)
- New read-only queries on `World` (`&self` only):
  - `pub fn entity_transform(&self, id: EntityId) -> Option<&EntityTransform>` → `self.components.transform(&self.entities, id)`
  - `pub fn entity_owner(&self, id: EntityId) -> Option<u32>` → `self.components.owner(&self.entities, id)`
  - `pub fn entity_template_index(&self, id: EntityId) -> Option<u16>` → `self.components.template_index(&self.entities, id)`
  - `pub fn entity_health(&self, id: EntityId) -> Option<&DamageableState>` → `self.components.health(&self.entities, id)`
  - `pub fn partition(&self) -> &PartitionGrid` → `&self.partition` (read-only reference; `PartitionGrid` query methods take `&self`, mutators require `&mut` which external crates cannot obtain through `World`).
- No public `World::spawn_entity`/`despawn_entity`/component/partition mutators in this increment (façade rule). Internal/world unit tests / integration tests populate worlds by building `EntityArena` + `EntityColumns` + `PartitionGrid` via their public value APIs and placing their snapshots into a `WorldSnapshot` before `World::from_snapshot` (validates continuation exactly as real saves will).
- `World::step_tick` behavior unchanged (drains FIFO commands, draws one RNG u64, increments tick): components and partition are not mutated by ticks in this increment and persist unchanged across ticks.

## 4. `p2a_entity_arena_clock.rs` compatibility edits (minimal, preserve all tests)

Because `SNAPSHOT_FORMAT_VERSION` becomes `3` and `World::from_snapshot` now requires components + partition consistency for live arena entities, update **only**:
1. Existing import list: add `FixedVec2` from `lc_math` and `ArmorId, DamageableState, ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION, EntityColumnsSnapshot, EntitySlotComponentsSnapshot, PartitionGrid, TransformSnapshot` from `lc_sim`.
2. Add one test helper (name not referenced by invariants):
   ```rust
   fn attach_default_components(snap: &mut WorldSnapshot) -> Result<(), String> {
       // Validate arena snapshot first.
       let arena = EntityArena::from_snapshot(&snap.entities).map_err(|e| e.to_string())?;
       let health = DamageableState::new(
           Fixed::from_int(100),
           Fixed::from_int(100),
           ArmorId::ArmorDefault,
       ).map_err(|e| e.to_string())?;
       let mut slots: Vec<Option<EntitySlotComponentsSnapshot>> = vec![None; arena.slot_count()];
       let mut grid = PartitionGrid::new();
       for id in arena.iter_alive() {
           let idx = usize::try_from(id.slot()).map_err(|_| "slot index".to_string())?;
           let Some(slot) = slots.get_mut(idx) else { return Err("slot out of range".to_string()); };
           *slot = Some(EntitySlotComponentsSnapshot {
               transform: TransformSnapshot { position_x: 0, position_y: 0, altitude: 0, yaw: 0 },
               owner: 0,
               template_index: 0,
               health: health.to_snapshot(),
           });
           grid.insert(id, FixedVec2::ZERO).map_err(|e| e.to_string())?;
       }
       snap.components = EntityColumnsSnapshot {
           format_version: ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION,
           slots,
       };
       snap.partition = grid.to_snapshot();
       Ok(())
   }
   ```
3. In `p2a_world_hash_and_snapshot_cover_entity_arena`:
   - `assert_eq!(SNAPSHOT_FORMAT_VERSION, 2);` → `assert_eq!(SNAPSHOT_FORMAT_VERSION, 3);` (update to the new format version; keep assertion).
   - After `populated_snap.entities = arena.to_snapshot();` call `attach_default_components(&mut populated_snap)?;` before the first `World::from_snapshot`.
   - After each of the existing mutations (`toggle_alive`, `different_generation`, `extra_slot`, `order_a`, `order_b`), call `attach_default_components(&mut ...)?;` before the corresponding `World::from_snapshot` (the existing `assert_ne!(mutated, original)` checks stay in place before/after as originally ordered; helper only fills the two new fields consistently with the mutated arena). `old_version` and `bad_entities` stay rejected as before (no helper needed; old version check comes first, bad free-list fails arena validation).
   - Keep all existing hash-inequality assertions and snapshot assertion checks.
4. In `p2a_world_snapshot_continuation_matches_uninterrupted_ticks`:
   - After `base.entities = arena.to_snapshot();` call `attach_default_components(&mut base)?;` before JSON serialization. Everything else unchanged (the `arena_before` assertion checks `to_snapshot().entities`; components/partition also remain constant across ticks but do not weaken existing test).
5. Do not change any other test, assertion, or helper in this file.

## 5. `SIM_INVARIANTS.tsv` rows to append (exact 8 rows, 11 tab-separated columns)

Append after `SI-P2A-04`, LF endings, final newline, `in_save_snapshot == in_state_hash` for every row (`test_spec_freeze.py` enforces equality), `status = landed-phase2`. Never modify existing rows/header.

- `SI-P2B-01` | `EntityColumns` | `slots[i].transform` | `EntityColumns` | `spawn/despawn component lifecycle (world setup and future spawn/death phases 1/9); snapshot restore` | `dense Vec<Option<EntitySlotComponents>> indexed by arena slot 0..slot_count; Some iff arena slot alive; runtime EntityTransform holds FixedVec2 position + Fixed altitude + Angle yaw; snapshot TransformSnapshot stores raw i32 position_x/position_y/altitude + raw u16 yaw; canonical writes u32 slot count then per slot presence u8 and, when present, i32 x LE, i32 y LE, i32 altitude LE, u16 yaw LE, u32 owner LE, u16 template_index LE, 39-byte DamageableState::state_bytes; written after EntityArena and before PartitionGrid/tick in World::hash_state` | `Y` | `Y` | `EntityColumns::to_snapshot/from_snapshot(arena, ...) and EntityColumns::write_canonical via World::hash_state` | `transform_snapshot_roundtrip_and_accessors,entity_columns_spawn_despawn_and_stale_handles,entity_columns_canonical_bytes_match_layout,p2b_world_snapshot_and_hash_cover_components_and_partition,p2b_world_hash_matches_manual_canonical_bytes` | `landed-phase2`
- `SI-P2B-02` | `EntityColumns` | `slots[i].owner` | `EntityColumns` | `spawn/despawn component lifecycle (world setup and future spawn/death phases 1/9); snapshot restore` | `u32 player slot stored in EntitySlotComponents.owner; must be < World treasuries.len() on World::from_snapshot; snapshot field EntitySlotComponentsSnapshot.owner; canonical u32 LE after transform yaw` | `Y` | `Y` | `EntityColumns::to_snapshot/from_snapshot(arena, ...) and EntityColumns::write_canonical via World::hash_state; World::from_snapshot owner range check` | `entity_columns_spawn_despawn_and_stale_handles,entity_columns_canonical_bytes_match_layout,p2b_world_snapshot_and_hash_cover_components_and_partition,p2b_world_hash_matches_manual_canonical_bytes,p2b_world_snapshot_validation_rejects_inconsistency` | `landed-phase2`
- `SI-P2B-03` | `EntityColumns` | `slots[i].template_index` | `EntityColumns` | `spawn/despawn component lifecycle (world setup and future spawn/death phases 1/9); snapshot restore` | `u16 dense-index into GameDatabase object table; immutable after spawn in this increment; snapshot EntitySlotComponentsSnapshot.template_index; canonical u16 LE after owner` | `Y` | `Y` | `EntityColumns::to_snapshot/from_snapshot(arena, ...) and EntityColumns::write_canonical via World::hash_state` | `entity_columns_spawn_despawn_and_stale_handles,entity_columns_canonical_bytes_match_layout,p2b_world_snapshot_and_hash_cover_components_and_partition,p2b_world_hash_matches_manual_canonical_bytes` | `landed-phase2`
- `SI-P2B-04` | `EntityColumns` | `slots[i].health` | `EntityColumns` | `spawn/despawn component lifecycle (world setup and future spawn/death phases 1/9); snapshot restore` | `DamageableState from combat.rs (inner fields documented in SI-C3-01..09); snapshot embeds DamageableSnapshot validated by DamageableState::from_snapshot; canonical embeds its exact 39-byte state_bytes at end of present slot record` | `Y` | `Y` | `EntityColumns::to_snapshot/from_snapshot(arena, ...) and EntityColumns::write_canonical via World::hash_state (state_bytes)` | `entity_columns_spawn_despawn_and_stale_handles,entity_columns_canonical_bytes_match_layout,entity_columns_snapshot_validation_rejects_corruption,p2b_world_snapshot_and_hash_cover_components_and_partition,p2b_world_hash_matches_manual_canonical_bytes` | `landed-phase2`
- `SI-P2B-05` | `PartitionGrid` | `cells` | `PartitionGrid` | `insert/remove/move_entity spatial membership updates (future partition phase 7); snapshot restore` | `BTreeMap<PartitionCell, Vec<EntityId>> sorted ascending (x,y); each Vec non-empty and strictly ascending by EntityId (slot,generation); unique entity id across cells; cells bounded [-820,819] per axis; total entities <= MAX_ENTITY_SLOTS; snapshot PartitionGridSnapshot.cells sorted (x,y) with sorted entities; canonical u32 cell count then per cell i32 x LE, i32 y LE, u32 entity count, per entity u32 slot LE, u32 generation LE; written after EntityColumns before tick` | `Y` | `Y` | `PartitionGrid::to_snapshot/from_snapshot and PartitionGrid::write_canonical via World::hash_state` | `partition_grid_insert_remove_move_and_sorted_queries,partition_grid_query_cells_sorted_and_bounded,partition_grid_canonical_bytes_match_layout,partition_grid_snapshot_validation_rejects_corruption,p2b_world_snapshot_and_hash_cover_components_and_partition,p2b_world_hash_matches_manual_canonical_bytes` | `landed-phase2`
- `SI-P2B-06` | `PartitionGrid` | `locations` | `PartitionGrid` | `derived inverse index from cells; kept atomically in sync on insert/remove/move_entity; rebuilt deterministically in from_snapshot` | `EXPLICIT REVIEW_RULES Rule 17 derived-cache exception approved in spec review: locations is the pure inverse of cells, never independently mutated (every insert/remove/move updates both atomically), and is rebuilt identically by iterating PartitionGridSnapshot.cells in ascending order in from_snapshot; NOT separately serialized or hashed (N/N intentional)` | `N` | `N` | `derived cache rebuilt from PartitionGrid::cells in PartitionGrid::from_snapshot (no separate snapshot/hash bytes)` | `partition_grid_insert_remove_move_and_sorted_queries,partition_grid_snapshot_validation_rejects_corruption,p2b_world_snapshot_and_hash_cover_components_and_partition` | `landed-phase2`
- `SI-P2B-07` | `World` | `components` | `World` | `spawn/despawn component lifecycle (world setup and future spawn/death phases 1/9); snapshot restore` | `WorldSnapshot.components = EntityColumnsSnapshot; World::hash_state writes EntityColumns::write_canonical directly after EntityArena::write_canonical and before PartitionGrid/tick/seed/rng/treasuries/commands/counters` | `Y` | `Y` | `World::to_snapshot/from_snapshot and World::hash_state (SNAPSHOT_FORMAT_VERSION bumped to 3; components written after entities before partition)` | `p2b_world_snapshot_and_hash_cover_components_and_partition,p2b_world_hash_matches_manual_canonical_bytes,p2b_world_snapshot_validation_rejects_inconsistency,p2b_world_snapshot_continuation_matches_uninterrupted_ticks` | `landed-phase2`
- `SI-P2B-08` | `World` | `partition` | `World` | `spawn/despawn component lifecycle + future partition occupancy phase 7; snapshot restore` | `WorldSnapshot.partition = PartitionGridSnapshot; World::hash_state writes PartitionGrid::write_canonical directly after EntityColumns::write_canonical and before tick/seed/rng/treasuries/commands/counters; World::from_snapshot validates every live arena entity has components, grid cell == partition_cell_of(transform.position()), and owner < treasuries.len()` | `Y` | `Y` | `World::to_snapshot/from_snapshot and World::hash_state (SNAPSHOT_FORMAT_VERSION bumped to 3; partition written after components before tick)` | `p2b_world_snapshot_and_hash_cover_components_and_partition,p2b_world_hash_matches_manual_canonical_bytes,p2b_world_snapshot_validation_rejects_inconsistency,p2b_world_snapshot_continuation_matches_uninterrupted_ticks` | `landed-phase2`

## 6. Required tests (exact names — `SIM_INVARIANTS.tsv` `test_ids` reference these)

All tests avoid `.unwrap()`/`.expect(` (use `Result<(), String>`, `map_err`, `?`, `match`/`let Some(..) = ... else`), avoid `std::fs` and floats. Every negative mutation test must assert the mutated value differs from the original before asserting the error (no no-op mutation tests); every guard test needs a valid counter-test; prefer independent hand-assembled expected bytes/values over calling production helpers.

### Unit tests in `components.rs` (`#[cfg(test)] mod tests`)

1. `transform_snapshot_roundtrip_and_accessors`:
   - Construct `EntityTransform::new(FixedVec2::new(Fixed::from_raw(0x0001_0000), Fixed::from_raw(-0x0001_0000)), Fixed::from_raw(0x0002_0000), Angle::from_raw(0x4000))`; assert getters exact raws, `Default` is all-zero, `to_snapshot()` exact raw fields, `EntityTransform::from_snapshot(&snap) == transform`; test extreme raws (`i32::MIN`, `i32::MAX`, yaw `u16::MAX`) roundtrip; serde JSON roundtrip `TransformSnapshot` equals snapshot; `deny_unknown_fields` rejects an extra JSON field on `TransformSnapshot` (assert deserialization error).
2. `entity_columns_spawn_despawn_and_stale_handles`:
   - `EntityColumns::new()` + `EntityArena::new()`: `slot_count==0`, `live_count==0`, `is_empty()`, `Default` equals `new()`.
   - Spawn two entities with distinct transforms/owners/templates/health; assert alloc ids `(0,1)`, `(1,1)` and slot/live counts; getters return exact values for both; stale id `(0,2)`, `(2,1)`, and generation-0 id `(0,0)` return `None` from all four getters.
   - `despawn(id0)==true`; second `despawn(id0)==false`; columns `live_count==1`, `slot_count==2`; getters for id0 `None`; despawn stale id while other alive doesn't affect other.
   - Spawn again reuses LIFO slot `(0,2)` with fresh components; old `(0,1)` still `None`; `despawn(EntityId::new(0,1))==false` leaves new entity untouched.
   - Despawn remaining entities; all getters `None`; `is_empty()`; arena free list order consistent.
3. `entity_columns_canonical_bytes_match_layout`:
   - Build arena + columns with two spawns; despawn second (slots: slot0 alive gen1 `Some`, slot1 dead gen2 `None`, free_list `[1]`).
   - Use known slot0 components: transform x raw `0x0001_0000`, y raw `-0x0001_0000`, altitude raw `0x0002_0000`, yaw raw `0x4000`; owner `3`; template_index `42`; health `DamageableState::new(Fixed::from_raw(100 * 65_536), Fixed::from_raw(100 * 65_536), ArmorId::ArmorDefault)`.
   - `write_canonical` expected bytes exactly: `[2,0,0,0, 1, 0,0,1,0, 0,0,255,255, 0,0,2,0, 0,64, 3,0,0,0, 42,0]` + 39 health bytes (`current_hp`, `prev_hp`, `max_hp` each raw `6_553_600` LE bytes `[0,0,100,0]`, then `[0,0,0]` for armor_id/damage_state/effectively_dead, then 24 zero bytes for the three u64 counters) + `[0]` (absent slot1). Total 65 bytes. Assert exact vector equality (and length 65). Also assert `to_snapshot()` exact slots `[Some(...), None]` values and version.
   - Non-tautological counter-test: change transform yaw/position or owner/template/health in a second columns instance and assert canonical bytes differ (guard `assert_ne!`).
4. `entity_columns_snapshot_validation_rejects_corruption`:
   - Base: arena `[slot0 alive gen1, slot1 dead gen2]` free_list `[1]`; columns snapshot slots `[Some(default valid comps), None]`. Assert `EntityColumns::from_snapshot(&arena, &base)` equals columns used.
   - Each mutation must assert `mutated != base` then return `Err(EntityColumnsError::InvalidSnapshot)`:
     - `format_version += 1`;
     - `slots` truncated to 1 (length mismatch) and extended with an extra `None` (length mismatch);
     - slot0 set `None` (live slot missing components);
     - slot1 set `Some(valid)` (dead slot has components);
     - slot0 health `max_hp = 0` (invalid `DamageableSnapshot`);
     - slot0 health `effectively_dead = true` while `current_hp > 0` (inconsistent snapshot);
     - `slots` length `MAX_ENTITY_SLOTS + 1` of `None` (over cap rejected without panic).
   - Counter-tests that must succeed: base valid; empty slots with empty arena; dead slots `None`; alive generation `u32::MAX` slot with valid components (restore arena snapshot valid); versioned JSON with extra unknown field and `format_version == ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION + 1` deserializes into `EntityColumnsSnapshot` (no root `deny_unknown_fields`) then `from_snapshot` rejects `InvalidSnapshot`; valid JSON with unknown extra field at current version deserializes and restores successfully.
5. `entity_columns_capacity_desync_and_exact_cap_roundtrip`:
   - Exact inclusive cap: spawn `MAX_ENTITY_SLOTS` entities from empty `EntityColumns`/`EntityArena` (verify slot0 gen1 and last slot index `MAX_ENTITY_SLOTS - 1` gen1); `to_snapshot()` → `from_snapshot(&arena, &snap)` equals columns and slot/live counts; next `spawn` returns `Err(EntityColumnsError::CapacityExceeded)` and leaves arena snapshot and columns snapshot unchanged. Free one id (despawn) then spawn succeeds reusing that slot with incremented generation.
   - Desync: after one valid spawn, call `arena.alloc()` directly (bypassing columns) to make lengths differ; assert columns `to_snapshot()` and arena snapshot before; `spawn` returns `Err(EntityColumnsError::Desynchronized)` and both arena/columns snapshots unchanged; `despawn` of the live id returns `false` and arena still reports id alive, columns snapshot unchanged. (Also inside module construct `EntityColumns { slots: vec![None] }` with an alive arena entity and assert `despawn` returns `false` without freeing the arena entity.)
   - Also test spawning into a corrupt direct-arena state? Not required beyond desync (corrupt arena free list only constructible inside entity module).

### Unit tests in `partition.rs` (`#[cfg(test)] mod tests`)

1. `partition_cell_floor_boundaries_and_bounds`:
   - Assert `PARTITION_CELL_SIZE_RAW == 2_621_440`, `PARTITION_CELL_SIZE.to_raw() == 2_621_440`, `Fixed::from_int(40).to_raw() == 2_621_440`, `MIN_PARTITION_CELL == -820`, `MAX_PARTITION_CELL == 819`.
   - Assert exact cell examples from section 2 on x and y independently (including negative floor: `-1` raw → `-1`, `-2_621_440` → `-1`, `-2_621_441` → `-2`, `2_621_439` → `0`, `2_621_440` → `1`), combined `(x,y)`, and `i32::MAX`/`i32::MIN` corners → `(819,819)` / `(-820,-820)`.
2. `partition_grid_insert_remove_move_and_sorted_queries`:
   - New grid: `len()==0`, `is_empty()`, `cell_count()==0`, `contains` false, `cell_of` None, `entities_in_cell` empty.
   - Insert multiple entities out of `EntityId` order into same cell and across cells (including same slot different generations `(0,2)` then `(0,1)` to verify `(slot, generation)` ordering); assert `len`, `cell_count`, `contains`, `cell_of`, `entities_in_cell` returns ascending sorted slice; duplicate insert returns `Err(PartitionError::DuplicateEntity)` with exact snapshot unchanged; invalid id `EntityId::new(u32::try_from(MAX_ENTITY_SLOTS).map_err(|_| "MAX_ENTITY_SLOTS must fit u32".to_string())?, 1)` and `EntityId::new(0, 0)` return `Err(PartitionError::InvalidEntityId)` (snapshot unchanged).
   - `move_entity` untracked returns false; move within same cell (e.g., position raw 1 → raw 39 inside cell 0) returns true with unchanged snapshot; moving an entity into another already-populated cell updates cell membership, removes its empty old cell when it was the sole occupant (`cell_count` decreases by 1), and preserves ascending order in the destination; moving the sole occupant of a cell into a new empty cell removes the old cell and creates the new cell so `cell_count` is unchanged (assert both cases explicitly); move back works.
   - `remove` absent false; remove from multi-entity cell removes only that id and keeps order; remove last entity removes cell from `cells` (`cell_count` decreases); reinsert works.
3. `partition_grid_query_cells_sorted_and_bounded`:
   - Grid with entities across cells `(-1,-1)`, `(0,0)`, `(1,0)`, `(0,1)`, `(1,1)`, `(0,5)`, `(2,2)` (multiple entities in some cells, inserted out of order). Query `(0,0)..=(1,1)` returns exact sorted `EntityId` list for the four in-range cells (excludes `(0,5)` even though x in range, and excludes out-of-range cells); assert result sorted ascending and no duplicates.
   - Query single cell `(0,1)..=(0,1)`; query with inverted bounds returns empty for both x inversion and y inversion (and both); query with no cells returns empty; query covering all cells returns all entities sorted; cell query `entities_in_cell` on absent cell empty.
4. `partition_grid_canonical_bytes_match_layout`:
   - Build grid: cell `(-1,-1)` with `EntityId::new(1,1)`; cell `(0,0)` with ids `(0,1)` and `(2,1)` inserted in reverse order; assert canonical bytes exact:
     `u32 2, i32 -1, i32 -1, u32 1, u32 1, u32 1, i32 0, i32 0, u32 2, u32 0, u32 1, u32 2, u32 1`
     encoded little-endian (list exact bytes in test). Assert `to_snapshot()` exact cells `[(-1,-1,[1:1]), (0,0,[0:1,2:1])]` with version; JSON roundtrip; `from_snapshot` equals grid. Non-tautological counter-test: moving one entity to another cell or inserting another entity changes canonical bytes (`assert_ne!`).
5. `partition_grid_snapshot_validation_rejects_corruption`:
   - Base valid snapshot: cells `[(-1,-1,[1:1]), (0,0,[0:1,2:1])]`. Each mutation asserts `mutated != base` then returns `Err(PartitionError::InvalidSnapshot)`:
     - `format_version += 1`;
     - cells swapped (unsorted by `(x,y)`);
     - duplicate cell coordinates `(0,0)` twice;
     - cell with empty `entities`;
     - entities descending in a cell;
     - duplicate entity within a cell;
     - same entity id appearing in two different cells;
     - out-of-range cell `x = MAX_PARTITION_CELL + 1` (820), `x = MIN_PARTITION_CELL - 1` (-821), `y = 820`, `y = -821`;
     - invalid entity id (`slot == u32::try_from(MAX_ENTITY_SLOTS).map_err(|_| "MAX_ENTITY_SLOTS must fit u32".to_string())?` (65_536), generation 0);
     - total-entity cap (must reach the total-cap check, not the invalid-id check): snapshot with one cell containing `MAX_ENTITY_SLOTS + 1` (65_537) strictly ascending **valid** ids all sharing slot 0 with generations `1..=65_537` (e.g. `for i in 0..=MAX_ENTITY_SLOTS { let gen = u32::try_from(i).map_err(|_| "...".to_string())? + 1; EntityId::new(0, gen) }`) rejected without panic;
     - cell-count cap: snapshot with `MAX_ENTITY_SLOTS + 1` (65_537) strictly ascending valid cells within `[MIN_PARTITION_CELL, MAX_PARTITION_CELL]^2` (e.g. nested x/y from `MIN_PARTITION_CELL` ascending until 65_537 cells, each containing one unique valid id `EntityId::new(0, gen)` with generations `1..=65_537` in ascending order) rejected without panic.
   - Counter-tests that must succeed: empty snapshot; cell bounds at exactly `MIN_PARTITION_CELL` and `MAX_PARTITION_CELL`; entity IDs at `(MAX_ENTITY_SLOTS - 1, 1)` and `(0, u32::MAX)`; exact cap of `MAX_ENTITY_SLOTS` unique valid ids (slot 0, generations `1..=65_536` via `u32::try_from` in ascending order) in one sorted cell restores with `len()==MAX_ENTITY_SLOTS`, `to_snapshot()` equal, then `insert` of a new valid id returns `Err(PartitionError::CapacityExceeded)` and leaves grid snapshot unchanged; versioned JSON with unknown extra field and `format_version == PARTITION_GRID_SNAPSHOT_FORMAT_VERSION + 1` deserializes (no root `deny_unknown_fields`) then `from_snapshot` rejects `InvalidSnapshot`.

### Integration tests in `crates/lc-sim/tests/p2b_components_partition.rs`

Helper pattern: build `EntityArena` + `EntityColumns` + `PartitionGrid` via public spawn/insert APIs; helper `apply_to_world_snapshot(&mut WorldSnapshot, &arena, &columns, &grid)` sets `entities/components/partition`; build worlds via `World::from_snapshot` (no public World spawn). Use distinct transforms/owners/templates/health; create at least one health via `DamageableState::new` + `apply_damage`? (if changing health between worlds, easiest is construct second health with different max/initial or apply damage using `ArmorTable`/`DamageRules`/`DamageInput` from `lc_sim`; or spawn with different initial health values—both valid `DamageableState`; exact damage state changes not needed). Use `serde_json` for roundtrip tests (dev-dep available).

1. `p2b_world_snapshot_and_hash_cover_components_and_partition`:
   - `World::new(7, 4, 1_000)`: empty components snapshot (`format_version == 1`, `slots.is_empty()`), empty partition snapshot (`format_version == 1`, `cells.is_empty()`), `partition()` empty, queries return `None`; snapshot format version `== 3`.
   - Build arena/columns with 4 spawns, despawn one to leave live/dead/reusable slots; positions across multiple cells including negative cell (e.g., entity at `FixedVec2::new(Fixed::from_raw(-1), Fixed::from_raw(-1))` → cell `(-1,-1)`), distinct owners/templates/health. Build `PartitionGrid` inserting each live entity at its transform position.
   - Populate a `WorldSnapshot` from `World::new(7, 4, 1_000).to_snapshot()`, restore `World`; assert:
     - `world.to_snapshot().entities == arena.to_snapshot()`, `.components == columns.to_snapshot()`, `.partition == grid.to_snapshot()`; JSON serialize/deserialize world snapshot equality.
     - For every live id: `entity_is_alive`, `entity_transform(id) == columns.transform(&arena,id)`, `entity_owner(id)`, `entity_template_index(id)`, `entity_health(id) == columns.health(&arena,id)`; dead/stale/wrong-generation/out-of-range ids return `None` from all four queries.
     - `world.partition()` queries match grid (`len`, `cell_count`, `cell_of(id)`, `entities_in_cell`, `query_cells` sorted).
   - Hash sensitivity (each mutated snapshot must differ, restore Ok, `hash_state` differs from base): (a) change a live entity's transform position *within the same cell* (e.g., x raw 0 → 1 raw); (b) move a live entity across cells by changing transform position AND moving grid entity to new cell (valid coupled update); (c) change owner to another valid player `< 4`; (d) change template_index; (e) replace health snapshot with a different valid `DamageableState` (e.g., initial hp 50 vs 100 or damage state); (f) change arena structure (free list / generation) while rebuilding components/partition consistently (or add another live entity component+grid entry validly) — ensures all integrated pieces affect hash. Also assert empty world hash != populated hash.
2. `p2b_world_hash_matches_manual_canonical_bytes`:
   - Build a known one-entity world from snapshot: `World::new(42, 2, 100)`, arena with one spawn → `EntityId::new(0,1)`; transform x raw `0x0001_0000`, y raw `0x0002_0000`, altitude raw `0x0003_0000`, yaw `0x1234`; owner `1`; template_index `7`; health `DamageableState::new(Fixed::from_raw(100*65_536), Fixed::from_raw(100*65_536), ArmorId::ArmorDefault)`; grid insert id at that transform position (cell `(0,0)`).
   - Manually assemble expected canonical byte vector **without calling production `write_canonical`/`to_snapshot` helpers for the expected bytes** (raw `Vec<u8>` with explicit `to_le_bytes`/literal arrays): arena bytes (`u32 1` slot count, `u32 1` gen, `u8 1` alive, `u32 0` free-list len), components bytes (`u32 1` slot count, `u8 1` present, transform 14 bytes: i32 x `0x0001_0000`, i32 y `0x0002_0000`, i32 altitude `0x0003_0000`, u16 yaw `0x1234`; owner `u32 1`; template `u16 7`; 39 literal health bytes in exact `state_bytes` order: `current_hp`, `prev_hp`, `max_hp` each raw 100 (`100 * 65_536 = 6_553_600 = [0,0,100,0]` LE, ×3), then armor_id `0`, damage_state `0`, effectively_dead `0`, then 24 zero bytes for `last_damage_tick`, `damage_callback_count`, `death_event_count`), partition bytes (`u32 1` cell count, `i32 0` x, `i32 0` y, `u32 1` entity count, `u32 0` slot, `u32 1` generation), then tick `u64 0`, seed `u64 42`, 4× rng state `u64` explicitly from `LogicRng::from_seed(42).state()` (import `LogicRng` from `lc_math`; do not read from production snapshot state), then `u32 2`, `u32 100`, `u32 100`, `u32 0` pending command count, `u64 0` applied, `u64 0` rejected. Assert exact `expected_bytes.len() == 181` and `world.hash_state() == lc_math::xxhash64(0x4C43_2026_0001_0001, &expected_bytes)`. Non-tautological counter-check: empty second world (`World::new(42, 2, 100)`) hash differs (and equals xxhash of manually assembled empty-world bytes: arena `u32 0` slot count + `u32 0` free-list len (8 bytes total), components `u32 0` slot count, partition `u32 0` cell count, tick/seed/`LogicRng::from_seed(42).state()`/treasuries/pending/counters as above; assert `expected_empty_bytes.len() == 96`). Do not use production canonical methods for expected byte assembly.
3. `p2b_world_snapshot_validation_rejects_inconsistency`:
   - Start from valid populated snapshot (several entities across cells, multiple players, and at least one dead/reusable arena slot whose components snapshot slot is `None` with the slot present in the arena free list). For each mutation assert `mutated != base` then `World::from_snapshot(&mutated).is_err()` (`Result<World, SnapshotError>`):
     - old `format_version = 2`; components `format_version += 1`; partition `format_version += 1`;
     - entity arena corrupt (e.g., `free_list` duplicate);
     - components slot for a live entity set to `None`; dead slot set to `Some`; invalid health snapshot (`max_hp = 0`); components `slots` vector length mismatched against `arena.slot_count()`;
     - partition missing a live entity (remove its id from its cell, cleaning empty cell as needed); partition extra entity id not in arena; partition cell mismatch (move a live entity to a different cell without updating its transform); partition unsorted/duplicate/out-of-range cell (also covered unit-level); partition snapshot with duplicate entity ids across cells or duplicate cell coordinates (NOTE: multiple live entities MAY legitimately share the same cell and even the same `FixedVec2` position — `PartitionGrid` stores `Vec<EntityId>` per cell and world cross-validation only requires each entity's cell match `partition_cell_of(transform.position())`, so do NOT require or test position uniqueness rejection);
     - owner out of range (`owner = u32::try_from(treasuries.len()).map_err(|_| "treasuries len must fit u32".to_string())?` and `owner = u32::MAX`);
     - zero-player snapshot (`treasuries = []`) with a live entity rejected; zero-player empty-world snapshot accepted.
   - Counter-tests valid: base restore Ok; owner == `treasuries.len() - 1` accepted; moving entity transform AND partition cell together accepted (valid coupled update).
4. `p2b_world_snapshot_continuation_matches_uninterrupted_ticks`:
   - Build populated world from valid snapshot (mix live/dead/reusable arena slots, multiple cells, multiple owners); serialize `WorldSnapshot` through `serde_json` string roundtrip; restore twin worlds A/B; assert hashes equal immediately and snapshots equal.
   - Capture `components_before = world_a.to_snapshot().components`, `partition_before = world_a.to_snapshot().partition`.
   - Step both worlds 300 ticks with identical scripted `SimCommand` enqueueing (`GrantCredits` every 7, `SpendCredits` every 11, invalid player 99 every 97, idle otherwise — reuse pattern from P2-A); assert `hash_state()` equal after every tick and `to_snapshot().components == components_before`, `to_snapshot().partition == partition_before`, `to_snapshot().entities` unchanged across ticks. Assert final tick == 300 and distinct hash values occur across ticks (non-degeneracy).
   - Negative: from the post-JSON base, mutating components or partition version yields rejected snapshot (assert `mutated != original`, `is_err()`).

## 7. Machine gate expectations

- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (all existing 91 tests + new tests pass, 0 ignored/0 failed; p2a compatibility tests still pass), `scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json` OK.
- `crates/lc-sim/src/world.rs` existing inline tests pass unmodified (they use `..base`/World::new and do not touch snapshot version constant except p2a integration test).
- `lc-soak` builds/tests and debug-vs-release hash-trace build; `lc-gdext` builds; Godot E2E and Phase 1 PCK exit gate remain green (they only construct `World::new` and hash readouts, no hardcoded world hash).
- `py -3 -m unittest tools.asset_gen.tests.godot_port.test_spec_freeze` passes (new `SIM_INVARIANTS.tsv` rows have 11 columns, save/hash flags equal, `test_ids` resolve to real `fn` names in `crates/**/*.rs`).
- Full `py -3 scripts/ci_phase0.py` green.
