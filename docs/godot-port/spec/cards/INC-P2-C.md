# Spec Card `INC-P2-C` — 10-Unit Path Grid, Deterministic Zones, and Budgeted A* `Pathfinder`

- **id:** `INC-P2-C`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat)
- **title:** `lc-sim` 10-unit `PathGrid` (terrain passability, blocker rects, deterministic 4-connected zones with dirty/rebuild semantics) + resumable budgeted A* `Pathfinder` (FIFO request queue, indexed binary heap ordered by `(f, h, cell_index)`, integer costs `1000`/`1414`, deterministic snapshot/canonical hash continuation) + `World` snapshot/hash/tick integration (`SNAPSHOT_FORMAT_VERSION = 4`) + `SIM_INVARIANTS.tsv` rows
- **depends_on:** `INC-P0-A` (`World`, `WorldSnapshot`, `CanonicalWriter`, `xxhash64`), `INC-P2-A` (`EntityId`, `EntityArena`, `SimPhase`, `SNAPSHOT_FORMAT_VERSION == 3`), `INC-P2-B` (`EntityColumns`, `PartitionGrid`, `World` snapshot/hash integration)
- **non-goals:** `lc-data` map loading / deriving terrain cells from `MapData` heights or water polygons, bridges/layers, air/cliff surface masks, unit movement/locomotor integration, formation spread / `adjust_destination` / `tightenPath`, `PlayerCommand`, path results applied to entity brains, shroud, network/Godot changes. Those land in later Phase 2 increments.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-sim/src/path_grid.rs` (**new** — `PATHFIND_CELL_SIZE_RAW`, `PATHFIND_CELL_SIZE`, `MIN_WORLD_PATH_CELL`, `MAX_WORLD_PATH_CELL`, `MAX_PATH_GRID_DIMENSION`, `MAX_PATH_GRID_CELLS`, `ZONE_BLOCK_SIZE`, `PATH_GRID_SNAPSHOT_FORMAT_VERSION`, `PathCell`, `path_cell_of`, `zone_block_of`, `PathTerrain`, `PathGridError`, `PathGridSnapshot`, `PathGrid`, `#[cfg(test)] mod tests` unit tests).
2. `crates/lc-sim/src/pathfinder.rs` (**new** — `PATHFIND_COST_STRAIGHT`, `PATHFIND_COST_DIAGONAL`, `MAX_EXPANSIONS_PER_TICK`, `MAX_PATH_QUEUE_LEN`, `MAX_PATH_RESULTS`, `PATHFINDER_SNAPSHOT_FORMAT_VERSION`, `PathRequest`, `PathOutcome`, `PathResult`, `PathSearchCellSnapshot`, `ActivePathSearchSnapshot`, `PathfinderSnapshot`, `PathfinderError`, `Pathfinder`, `#[cfg(test)] mod tests` unit tests).
3. `crates/lc-sim/src/world.rs` (**EDIT** — bump `SNAPSHOT_FORMAT_VERSION` to `4`; add private `path_grid: PathGrid` + `pathfinder: Pathfinder` fields to `World`; add public `path_grid: PathGridSnapshot` + `pathfinder: PathfinderSnapshot` fields to `WorldSnapshot`; initialize/validate/serialize/hash; call budgeted pathfinder step in `World::step_tick`; add read-only `path_grid()`/`pathfinder()` queries. **Keep every existing inline test body and assertion unchanged** — only update imports if needed so they still compile).
4. `crates/lc-sim/src/lib.rs` (**EDIT** — add `mod path_grid; mod pathfinder;` and re-export all new public items listed below; keep all existing re-exports intact).
5. `crates/lc-sim/tests/p2c_pathfinder.rs` (**new** integration tests).
6. `crates/lc-sim/tests/p2b_components_partition.rs` (**EDIT — compatibility only**, exact minimal changes in section 6; preserve every existing test name and assertion intent).
7. `crates/lc-sim/tests/p2a_entity_arena_clock.rs` (**EDIT — compatibility only**, exact one-line change in section 6; preserve every existing test name and assertion).
8. `docs/godot-port/SIM_INVARIANTS.tsv` (**APPEND ONLY** — append exactly 10 new rows `SI-P2C-01`..`SI-P2C-10` at end; never edit existing lines/header; pure LF, trailing newline, each row exactly 11 tab-separated columns).

## NEVER-EDIT / locked files

- `crates/lc-sim/src/combat.rs`, `crates/lc-sim/src/entity.rs`, `crates/lc-sim/src/clock.rs`, `crates/lc-sim/src/components.rs`, `crates/lc-sim/src/partition.rs`, `crates/lc-math/**`, `crates/lc-data/**`, `crates/lc-net/**`, `crates/lc-gdext/**`, `crates/lc-soak/**`, all `Cargo.toml`/`Cargo.lock` (no new dependencies — `lc_math::{Fixed, FixedVec2, CanonicalWriter, xxhash64}` and `serde`/`serde_json` dev-dep already available in `lc-sim`).
- `docs/godot-port/LOCKED_ORACLES.json`, all hash-locked oracle files, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this card already committed), all other spec cards/oracles, `LICENSE.md`, `tools/**`, `scripts/**`, `godot/**`.

## Hard rules (machine gates enforce)

- **Do NOT run `cargo`, `rustc`, or `git`.** Orchestrator runs all builds/tests/commits serially after you finish.
- Non-test code in `lc-sim`: zero floats (`f32`/`f64` tokens or float literals — no decimal points in numeric literals), zero `HashMap`/`HashSet` (`BTreeMap`/`BTreeSet`/`VecDeque`/`Vec` allowed), zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`/`Instant`/`SystemTime`, zero `std::fs` (also forbidden in integration tests by Clippy `disallowed_methods`), zero `.unwrap()`/`.expect(` in non-test code. Use `Result`/`Option` + `match`/`if let`/`?` in non-test code. Prefer `.get()`/`.get_mut()` with explicit `ok_or`/`let Some(..) = ... else` over unchecked indexing; any indexing must be provably in-bounds in the same function.
- Avoid narrowing `as` casts: use `usize::try_from`, `u32::try_from`, `i32::try_from` with typed fallbacks (`u32::MAX` length-prefix writers, `InvalidSnapshot`/`InvalidDimensions` for untrusted data). `PathTerrain::code()`/`SimPhase::number()`-style enum-to-integer casts are fine; do not use `as usize`/`as u32` on external/snapshot/coordinate values. Clippy `-D warnings` must be clean (watch `manual_unwrap_or`, `manual_div_ceil`, `needless_range_loop`, `redundant_closure`, `bool_to_int_with_if`, `comparison_chain`).
- Debug vs release must behave identically: no unchecked overflow. `PathCell` coordinate conversion uses floor division on widened `i64` (`div_euclid` with positive constant divisor) and bounded conversion; cell-index calculations use checked arithmetic after validated dimensions; g/f costs bounded by grid cell count (≤ 262,144 cells × 1,414 = 370,671,616 < `u32::MAX`) but use `checked_add`/saturating fallbacks where a corrupt snapshot could exceed bounds.
- SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` at top of every new Rust file. Pure LF line endings, no trailing whitespace. `cargo fmt --all -- --check` clean.
- Versioned snapshot DTOs must NOT carry `#[serde(deny_unknown_fields)]` on the versioned root struct (`REVIEW_RULES.md` Rule 16): `PathGridSnapshot` and `PathfinderSnapshot` have **NO** `deny_unknown_fields`; nested non-versioned element structs (`PathCell`, `PathRequest`, `PathResult`, `PathSearchCellSnapshot`, `ActivePathSearchSnapshot`) keep `#[serde(deny_unknown_fields)]` (same pattern as `EntityArenaSnapshot`/`PartitionGridSnapshot`; `EntityId` itself is pre-existing and left unchanged).
- Start with `EntityId` re-used as the request key (`PathRequest.unit_id: EntityId`); it is treated as an opaque deterministic key in this increment (no arena liveness check yet).
- **Approved budget note (spec review S8):** this increment intentionally combines `PathGrid` + budgeted resumable `Pathfinder` + `World` integration in one slice per the Phase 2 handoff because snapshot/hash continuation couples grid, active frontier, and world state; orchestrator-approved non-test target is ~700–950 lines total across new/edit files (split only if implementation would exceed ~1,000 non-test lines). No `todo!()`/`unimplemented!()`/dummy no-op success/paragraph excuse comments. Avoid `clippy::dead_code` warnings: every private helper must be used; all public items listed below are re-exported from the crate root and do not warn.
- Snapshot contract must be total over reachable API states (`REVIEW_RULES.md` Rule 32): every state reachable via `PathGrid::new`/`stamp_blocker_rect`/`clear_blocker_rect`/`rebuild_zones` and `Pathfinder::new`/`enqueue`/`process_tick`/`take_result` must serialize then restore successfully, and runtime caps must match snapshot caps exactly.

## Clean-room / spec references

- `PLAN.md` §7.1 lines 269–275: `World` owns `Pathfinder`; state hash covers pathfinder queue ordering / pending path requests; no `HashMap`/`HashSet`; no wall-clock time inside sim.
- `PLAN.md` §7.2 line 280–306: 12-phase tick order (`SimPhase::UnitAi = 5`, `SimPhase::Movement = 6`); `World::step_tick` behavior for Phase 0 command drain/RNG draw/tick increment stays identical apart from the new pathfinder step.
- `PLAN.md` §7.3 lines 308–315: path cell size `10.0` world units; per-cell passability (ground/water/cliff/impassable); structures stamp footprints (blocker rects); 8-directional A* with integer costs `straight = 1000`, `diagonal = 1414`, deterministic binary heap ordered by `(f, h, cell_index)` with lowest-`cell_index` tie-break; zones are connected components of passable cells rebuilt synchronously when dirty; `Pathfinder` holds a FIFO request queue and processes at most `MAX_EXPANSIONS_PER_TICK` node expansions per tick with resumable in-flight state; formation spread/`adjust_destination`/`tightenPath` are explicitly deferred.
- `PLAN.md` §10.1 line 472 and §14.1 line 924–927: snapshot must serialize pathfinder pending requests and partial A* frontier state; save/load at mid-pathfinding must produce identical future hashes; a recommendation there is to fully serialize partial state (this card chooses full serialization of the active search rather than recompute).
- `PORTING.md` §1 line 23: `AIPathfind` → `Pathfinder` with 10-unit cells, `u32` costs, deterministic heap `(f, h, cell_index)`, FIFO request queue with integer node-expansion budget per tick (never milliseconds); snapshot tests prove hash equality across mid-pathfinding snapshots.
- `PORTING.md` §2 rule 6 / §3 rule 1 / §5 rule 1: SAGE `(x, y)` ground plane, `Fixed` is Q16.16 raw `i32`; canonical little-endian fixed-width integers, bool `0`/`1`, `u32` length prefixes; runtime structs hold `Fixed`/`Angle`, snapshot DTOs store raw primitives (path cells are integer grid coordinates, not `Fixed`).
- `REVIEW_RULES.md` Rules 3 (`SIM_INVARIANTS.tsv` field coverage), 4 (derived cache Rule 17 exception documentation), 5 (deterministic ordering), 6 (no unsafe/floats/unordered collections), 7 (debug/release equivalence / bounded arithmetic), 8 (no panic / unwrap), 9 (ambiguity resolution — our strict diagonal rule is intentional and documented below), 16 (versioned snapshot serde), 17 (save/hash parity), 32 (snapshot total over reachable states).
- Verified repo facts (re-check if citing else): `PATHFIND_CELL_SIZE = 10` (`PATHFIND_CELL_SIZE_F = 10.0f`) and legacy `COST_ORTHOGONAL = 10`, `COST_DIAGONAL = 14`, `PATHFIND_QUEUE_LEN = 512`, `ZONE_BLOCK_SIZE = 10`, `PATHFIND_CELLS_PER_FRAME = 5000` in `Core/GameEngine/Include/GameLogic/Pathfinder/PathfindConstants.h`/`PathfindZoneManager.h`; legacy zone manager computes connected components of same-type cells and marks dirty on footprint changes (`Core/GameEngine/Source/GameLogic/AI/Pathfinder/PathfindZoneManager.cpp:300-430,500-580`); legacy ground surfaces `GROUND` only block `WATER`/`CLIFF`/`IMPASSABLE` (`AIPathfind.cpp:1055-1105`); all 9 maps have playable extent ≤ 240×240 cells (`docs/godot-port/spec/maps_spec.json`). The Rust plan's `straight = 1000`/`diagonal = 1414` and strict no-corner-cut diagonal rule (below) are authoritative over legacy micro-details (`10/14` costs, insertion-sort open list, tunnel/crush/ally-cost logic).

---

## 1. `crates/lc-sim/src/path_grid.rs` (exact public API & semantics)

```rust
use std::collections::VecDeque;

use lc_math::{CanonicalWriter, Fixed, FixedVec2, xxhash64};
use serde::{Deserialize, Serialize};

/// Private domain seeds for deterministic grid binding fingerprints.
const PATH_GRID_TERRAIN_FINGERPRINT_SEED: u64 = 0x4C43_2026_0001_0002;
const PATH_GRID_STATE_FINGERPRINT_SEED: u64 = 0x4C43_2026_0001_0003;

/// 10 world units in Q16.16: 10 * 65_536 = 655_360.
pub const PATHFIND_CELL_SIZE_RAW: i32 = 10 * Fixed::SCALE;
pub const PATHFIND_CELL_SIZE: Fixed = Fixed::from_raw(PATHFIND_CELL_SIZE_RAW);
/// Exact representable floor cell bounds for any Q16.16 `i32` coordinate:
/// floor(i32::MIN / 655_360) = -3277, floor(i32::MAX / 655_360) = 3276.
pub const MIN_WORLD_PATH_CELL: i32 = -3_277;
pub const MAX_WORLD_PATH_CELL: i32 = 3_276;
/// Grid dimension caps (max map playable extent is 240x240 cells).
pub const MAX_PATH_GRID_DIMENSION: u32 = 512;
pub const MAX_PATH_GRID_CELLS: usize = 512 * 512; // 262_144
/// Legacy `PathfindZoneManager::ZONE_BLOCK_SIZE = 10` cells per block side.
pub const ZONE_BLOCK_SIZE: u32 = 10;
pub const PATH_GRID_SNAPSHOT_FORMAT_VERSION: u32 = 1;
```

### `PathCell`, `path_cell_of`, `zone_block_of`

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathCell {
    pub x: i32,
    pub y: i32,
}
```
- Derived `Ord` is lexicographic `x` first, then `y` (field order).
- `pub fn path_cell_of(position: FixedVec2) -> PathCell`:
  - For each axis raw `r = component.to_raw()` (`i32`), compute `q = i64::from(r).div_euclid(i64::from(PATHFIND_CELL_SIZE_RAW))` (mathematical floor division because divisor is positive).
  - Convert `q` to `i32` via `i32::try_from(q).unwrap_or(if q < 0 { MIN_WORLD_PATH_CELL } else { MAX_WORLD_PATH_CELL })` (cannot fail for any `i32` raw; exact range `[-3277, 3276]`).
  - Required examples (test both axes): raw `0` → `(0,0)`; `655_359` → `(0,0)`; `655_360` → `(1,0)`; `-1` → `(-1,0)`; `-655_360` → `(-1,0)`; `-655_361` → `(-2,0)`; `i32::MAX` → `(3276,3276)`; `i32::MIN` → `(-3277,-3277)`.
- `pub fn zone_block_of(cell: PathCell) -> PathCell`:
  - Floor-divide each coordinate by `i64::from(ZONE_BLOCK_SIZE)` using `div_euclid` on widened `i64`, convert back via `i32::try_from(q).unwrap_or(...)` using clamped fallback (`MIN_WORLD_PATH_CELL`/`MAX_WORLD_PATH_CELL`); `PathCell { x: bx, y: by }`.
  - Examples: `(0,0)` → `(0,0)`; `(9,9)` → `(0,0)`; `(10,10)` → `(1,1)`; `(19,20)` → `(1,2)`; `(-1,-1)` → `(-1,-1)`; `(-10,-10)` → `(-1,-1)`; `(-11,-11)` → `(-2,-2)`.

### `PathTerrain`

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PathTerrain {
    Clear = 0,
    Water = 1,
    Cliff = 2,
    Impassable = 3,
}
```
- `pub const fn code(self) -> u8 { self as u8 }`.
- `pub const fn from_code(code: u8) -> Option<Self>` mapping `0..=3` to variants, all other `u8` → `None`.
- `pub const fn is_ground_passable(self) -> bool { matches!(self, Self::Clear) }` — all ground locomotors have `Surfaces = GROUND` only (`SPEC_FREEZE.md` water rule / `cpp_verified_constants.json` `locomotor_surfaces`); `Water`, `Cliff`, `Impassable` are not ground-passable in v1. No air/naval passability query in this increment; `PathTerrain` intentionally does not derive serde (snapshot DTO stores raw `u8` codes).

### `PathGridError`

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PathGridError {
    InvalidDimensions,
    InvalidRect,
    CounterOverflow,
    NoBlocker,
    InvalidSnapshot,
}
```
- `Display` exact static messages: `"invalid path grid dimensions"`, `"path grid rectangle is invalid or out of bounds"`, `"path grid blocker counter overflow"`, `"no blocker present in path grid rectangle"`, `"invalid path grid snapshot"`; implement `std::error::Error`.

### Snapshot DTO

```rust
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
// NO #[serde(deny_unknown_fields)] — versioned root DTO (Rule 16).
pub struct PathGridSnapshot {
    pub format_version: u32,
    pub width: u32,
    pub height: u32,
    pub terrain: Vec<u8>,     // row-major, len == width*height; values 0..=3
    pub blockers: Vec<u32>,   // row-major, len == width*height; count of blocking stamps per cell
    pub zones_dirty: bool,
}
```

### Runtime `PathGrid`

```rust
#[derive(Clone, Debug)]
pub struct PathGrid {
    width: u32,              // immutable after construction
    height: u32,             // immutable after construction
    terrain: Vec<PathTerrain>, // row-major index = y*width + x; immutable after construction
    blockers: Vec<u32>,      // row-major blocker stamp count per cell; blocked iff > 0
    zones: Vec<u32>,         // derived connected-component ids; 0 = not ground-passable; stale when zones_dirty
    zones_dirty: bool,       // mutated by stamp/clear (true) and rebuild_zones/ensure_zones (false)
}
```
- Manual `PartialEq`/`Eq`: compare `width`, `height`, `terrain`, `blockers`, `zones_dirty`; **do not compare `zones`** (derived cache deliberately excluded from snapshot/hash; see `SI-P2C-04` Rule 17 N/N exception). `#[derive(Clone, Debug)]` still derives debug containing zones.
- `impl Default for PathGrid` → `Self::empty()`.
- `pub fn empty() -> Self`: `width=0, height=0, terrain=[], blockers=[], zones=[], zones_dirty=false`. Equivalent to `new(0, 0, Vec::new())`.
- `pub fn new(width: u32, height: u32, terrain: Vec<PathTerrain>) -> Result<Self, PathGridError>`:
  Validate in this order:
  1. `width <= MAX_PATH_GRID_DIMENSION && height <= MAX_PATH_GRID_DIMENSION` else `Err(InvalidDimensions)`.
  2. `(width == 0) == (height == 0)` else `Err(InvalidDimensions)` (empty grid must be both zero; a non-empty grid has both > 0).
  3. `let cells_u32 = width.checked_mul(height).ok_or(InvalidDimensions)?;` convert `usize::try_from(cells_u32).map_err(|_| InvalidDimensions)?`; if `cells > MAX_PATH_GRID_CELLS` → `Err(InvalidDimensions)`.
  4. `terrain.len() == cells` else `Err(InvalidDimensions)`.
  5. Build `blockers = vec![0_u32; cells]`, `zones = compute_zones(width, height, &terrain, &blockers)`, `zones_dirty = false`; `Ok(Self { .. })`.
- Getters:
  - `pub fn width(&self) -> u32`, `pub fn height(&self) -> u32`, `pub fn cell_count(&self) -> usize` (`self.terrain.len()`), `pub fn zones_dirty(&self) -> bool`.
  - `pub fn in_bounds(&self, cell: PathCell) -> bool`: `u32::try_from(cell.x).ok().is_some_and(|x| x < self.width) && u32::try_from(cell.y).ok().is_some_and(|y| y < self.height)`. (Negative coordinates are out of bounds; empty grid returns false for all cells.)
  - `pub fn terrain(&self, cell: PathCell) -> Option<PathTerrain>`; `pub fn blocker_count(&self, cell: PathCell) -> Option<u32>` (both `None` out of bounds).
  - `pub fn is_ground_passable(&self, cell: PathCell) -> bool`: in bounds AND `terrain == Clear` AND `blocker_count == 0`.
  - `pub fn zone_of(&self, cell: PathCell) -> Option<u32>`: returns `None` if `self.zones_dirty` OR cell out of bounds; otherwise `Some(self.zones[index])` where `0` means not ground-passable and `>= 1` is the deterministic component id.
  - `pub fn zone_count(&self) -> Option<u32>`: `None` if `self.zones_dirty`; otherwise `Some(max zone id in zones, or 0 if zones empty)`. (Compute with iterator fold/max; no unwrap.)
  - `pub fn terrain_fingerprint(&self) -> u64`: computes a deterministic on-demand fingerprint of the immutable grid identity by building a temporary `CanonicalWriter` containing `write_u32(self.width)`, `write_u32(self.height)`, then one `write_u8(terrain.code())` per cell in row-major order, and returning `xxhash64(PATH_GRID_TERRAIN_FINGERPRINT_SEED, w.as_slice())`. (`width`/`height`/`terrain` are immutable after construction; computed on demand, never stored/serialized separately.)
  - `pub fn state_fingerprint(&self) -> u64`: computes a deterministic on-demand fingerprint of current effective passability inputs by building a temporary `CanonicalWriter` containing `write_u32(self.width)`, `write_u32(self.height)`, terrain code bytes row-major, then `write_u32(blocker_count)` per cell row-major, and returning `xxhash64(PATH_GRID_STATE_FINGERPRINT_SEED, w.as_slice())`. (Excludes `zones_dirty`/`zones`; stamping then clearing back to identical blocker counts restores the same state fingerprint; computed on demand, never stored/serialized separately.)
- `pub fn stamp_blocker_rect(&mut self, min: PathCell, max: PathCell) -> Result<(), PathGridError>`:
  1. If `min.x > max.x || min.y > max.y` → `Err(InvalidRect)`.
  2. If `!self.in_bounds(min) || !self.in_bounds(max)` → `Err(InvalidRect)`. (With `min <= max` and both corners in bounds, every cell in the inclusive rect is in bounds.)
  3. Pre-scan every cell in the inclusive rect `[min.x..=max.x] × [min.y..=max.y]`: if any `blocker_count == u32::MAX` → `Err(CounterOverflow)` **without mutating any cell or dirty flag**.
  4. Increment `blockers[cell]` by 1 for every cell in rect (provably no overflow after pre-scan); set `zones_dirty = true` (any successful stamp marks zones dirty, even if only already-impassable terrain cells were affected); `Ok(())`.
- `pub fn clear_blocker_rect(&mut self, min: PathCell, max: PathCell) -> Result<(), PathGridError>`:
  1. Same rect validation order (`InvalidRect`).
  2. Pre-scan every cell in inclusive rect: if any `blocker_count == 0` → `Err(NoBlocker)` **without mutating any cell or dirty flag** (fail closed whole rect).
  3. Decrement every cell in rect by 1; set `zones_dirty = true`; `Ok(())`.
- `pub fn rebuild_zones(&mut self)`: recompute `self.zones = compute_zones(self.width, self.height, &self.terrain, &self.blockers)`; set `self.zones_dirty = false`. (Infallible; deterministic.)
- `pub fn ensure_zones(&mut self)`: if `self.zones_dirty` then `self.rebuild_zones()`.
- Private `fn compute_zones(width: u32, height: u32, terrain: &[PathTerrain], blockers: &[u32]) -> Vec<u32>`:
  - `cells = width*height` (validated); allocate `zones = vec![0_u32; cells]`.
  - If `cells == 0` return empty vec.
  - Row-major scan `seed` in `0..cells`: if `zones[seed] != 0` continue; if `!(terrain[seed].is_ground_passable() && blockers[seed] == 0)` leave `0` and continue.
  - Assign next component id `next_zone` starting at `1` (saturating increment after each component; max components ≤ `MAX_PATH_GRID_CELLS = 262_144` so `u32` never saturates); set `zones[seed] = next_zone`; run BFS using `VecDeque<usize>` (reused or per-component; deterministic) over **4-connected orthogonal neighbors only** (left/right/up/down, fixed order e.g. left,right,up,down), marking unvisited ground-passable cells (`terrain == Clear && blockers == 0`) with the same zone id.
  - Result contract: two in-bounds cells have the same nonzero zone id **iff** they are 4-connected through ground-passable cells. Diagonal-only clear cells are NOT connected (no corner-cut connectivity; see section 2).
- `pub fn to_snapshot(&self) -> PathGridSnapshot`: `format_version: PATH_GRID_SNAPSHOT_FORMAT_VERSION`, `width`, `height`, `terrain: self.terrain.iter().map(|t| t.code()).collect()`, `blockers: self.blockers.clone()`, `zones_dirty: self.zones_dirty`.
- `pub fn from_snapshot(snap: &PathGridSnapshot) -> Result<Self, PathGridError>`:
  Validate in this order; return `Err(PathGridError::InvalidSnapshot)` on any failure (never panic, never silently normalize):
  1. `snap.format_version == PATH_GRID_SNAPSHOT_FORMAT_VERSION`.
  2. Same dimension rules as `new` (width/height ≤ `MAX_PATH_GRID_DIMENSION`; both zero or both nonzero; checked product ≤ `MAX_PATH_GRID_CELLS`; `usize::try_from` succeeds) — any failure → `InvalidSnapshot`.
  3. `snap.terrain.len() == cells && snap.blockers.len() == cells` (check lengths before allocating copies).
  4. Every `code` in `snap.terrain` maps via `PathTerrain::from_code`; any `None` → `InvalidSnapshot`.
  5. Build `terrain`, clone `blockers`, compute `zones = compute_zones(...)` eagerly (derived cache; deterministic), set `zones_dirty = snap.zones_dirty` (preserve flag even if true; `zone_of` stays unavailable until `rebuild_zones`/`ensure_zones` clears it). Return `Ok(Self { .. })`.
- `pub fn write_canonical(&self, w: &mut CanonicalWriter)` — exact stream appended to caller's writer (no domain hash inside):
  1. `w.write_u32(self.width)`.
  2. `w.write_u32(self.height)`.
  3. For each cell in row-major order `0..cells`: `w.write_u8(terrain.code())`.
  4. For each cell in row-major order: `w.write_u32(blockers[cell])`.
  5. `w.write_bool(self.zones_dirty)`.
  `zones` is NOT written (derived cache). Empty grid canonical bytes = `[0,0,0,0, 0,0,0,0, 0]` (9 bytes: width 0, height 0, dirty false).

## 2. `crates/lc-sim/src/pathfinder.rs` (exact public API & semantics)

```rust
use std::collections::{BTreeMap, VecDeque};

use lc_math::CanonicalWriter;
use serde::{Deserialize, Serialize};

use crate::entity::EntityId;
use crate::path_grid::{PathCell, PathGrid};

pub const PATHFIND_COST_STRAIGHT: u32 = 1_000;
pub const PATHFIND_COST_DIAGONAL: u32 = 1_414;
/// Maximum A* node expansions serviced per `process_tick` call / per World tick.
pub const MAX_EXPANSIONS_PER_TICK: u32 = 30_000;
/// Legacy `PATHFIND_QUEUE_LEN = 512`.
pub const MAX_PATH_QUEUE_LEN: usize = 512;
/// Max stored completed results (and max total pending+active+stored requests).
pub const MAX_PATH_RESULTS: usize = 1_024;
pub const PATHFINDER_SNAPSHOT_FORMAT_VERSION: u32 = 1;
```

### Requests, outcomes, results, and snapshot DTOs

```rust
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathRequest {
    pub unit_id: EntityId,
    pub start: PathCell,
    pub goal: PathCell,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PathOutcome {
    Found,
    Unreachable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathResult {
    pub unit_id: EntityId,
    pub start: PathCell,
    pub goal: PathCell,
    pub outcome: PathOutcome,
    pub path: Vec<PathCell>,  // Found: start..=goal simple path (len >= 1); Unreachable: empty
    pub expansions: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathSearchCellSnapshot {
    pub cell_index: u32, // row-major y*width + x
    pub g_score: u32,    // never u32::MAX for a touched cell
    pub parent: u32,     // u32::MAX = no parent (start only)
    pub closed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivePathSearchSnapshot {
    pub request: PathRequest,
    pub grid_terrain_fingerprint: u64, // must equal PathGrid::terrain_fingerprint() of the bound grid
    pub grid_state_fingerprint: u64,   // PathGrid::state_fingerprint() when this active search was created/restarted (may be stale after blocker mutation)
    pub expansions: u32,
    pub touched: Vec<PathSearchCellSnapshot>, // strictly ascending cell_index; only cells with g_score != u32::MAX
    pub open_heap: Vec<u32>,                  // cell_index values in exact binary-heap array order
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
// NO #[serde(deny_unknown_fields)] — versioned root DTO (Rule 16).
pub struct PathfinderSnapshot {
    pub format_version: u32,
    pub queue: Vec<PathRequest>,           // FIFO order
    pub active: Option<ActivePathSearchSnapshot>,
    pub results: Vec<PathResult>,          // sorted strictly ascending by unit_id
}
```
- `PathOutcome` serialized variants are append-only (`Found`, `Unreachable`); canonical tags are `1` for Found, `2` for Unreachable (via explicit `match`, never `as u8` on enum with unspecified repr). `PathOutcome` does not need `#[repr]`.
- `u32::MAX` is the sentinel for no parent (`NO_PARENT`) and no heap position (`NO_HEAP_INDEX`) and unseen g (`u32::MAX`); validated touched cells never store `g_score == u32::MAX`.
- `PathRequest` is both runtime queue element and snapshot element (non-versioned element with `deny_unknown_fields`); nested `PathCell` already denies unknown fields. **Strict nested `unit_id` deserialization (round-3 B2):** `PathRequest.unit_id` and `PathResult.unit_id` carry `#[serde(deserialize_with = "deserialize_entity_id")]` using a private `#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct StrictEntityId { slot: u32, generation: u32 }` converted via `EntityId::new(slot, generation)`; this rejects unknown JSON fields inside the nested `unit_id` object without modifying the locked `entity.rs` `EntityId` definition (serialization layout remains `{"slot":..,"generation":..}`).

### Error

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PathfinderError {
    OutOfBounds,
    DuplicateRequest,
    QueueFull,
    CapacityExceeded,
    GridMismatch,
    InvalidSnapshot,
}
```
- `Display` exact static messages: `"path request cell is out of grid bounds"`, `"duplicate path request for entity"`, `"path request queue is full"`, `"pathfinder capacity exceeded"`, `"pathfinder state or active search grid does not match supplied grid"`, `"invalid pathfinder snapshot"`; implement `std::error::Error`.

### Runtime `Pathfinder` & active search

```rust
#[derive(Clone, Debug)]
struct ActiveSearch {
    request: PathRequest,
    grid_width: u32,                  // DERIVED from bound grid at creation/restore (dims immutable per grid); not separately serialized/hashed
    grid_height: u32,                 // DERIVED from bound grid at creation/restore; not separately serialized/hashed
    grid_terrain_fingerprint: u64,    // serialized/snapshotted/hashed; checks bound grid identity (dims+terrain)
    grid_state_fingerprint: u64,      // serialized/snapshotted/hashed; state_fingerprint at creation/restart; mismatch => restart
    expansions: u32,                  // number of nodes popped/expanded so far (== count of closed touched cells)
    g_score: Vec<u32>,                // dense len == grid.cell_count(); u32::MAX = untouched; start g = 0
    parent: Vec<u32>,                 // dense len == cell_count(); u32::MAX = none; parent cell_index otherwise
    closed: Vec<bool>,                // dense len == cell_count(); true iff node popped/closed
    heap: Vec<u32>,                   // indexed binary min-heap of cell_index values; exact array order is semantic for hash/snapshot
    heap_pos: Vec<u32>,               // DERIVED inverse index: heap_pos[cell_index] = heap position or u32::MAX if absent
}

#[derive(Clone, Debug)]
pub struct Pathfinder {
    queue: VecDeque<PathRequest>,        // FIFO pending requests (active request is NOT in queue)
    active: Option<ActiveSearch>,        // at most one in-flight A* search
    results: BTreeMap<EntityId, PathResult>, // sorted by EntityId (slot, generation)
}
```
Invariants: `queue.len() <= MAX_PATH_QUEUE_LEN`; `results.len() <= MAX_PATH_RESULTS`; `queue.len() + results.len() + (active.is_some() as usize) <= MAX_PATH_RESULTS` (use an explicit `if active.is_some() { 1 } else { 0 }`, not bool cast); every `unit_id` appears at most once across queue + active + results; every request/result/active cell is in bounds of the grid used at enqueue/validation time; when `active` is `Some`, `heap` is a valid min-heap with unique cell indices and non-empty; `heap_pos` is the exact inverse of `heap` (rebuilt deterministically in `from_snapshot`); `results` key equals `PathResult.unit_id`.
- `impl Default for Pathfinder` → `Self::new()`.
- `pub fn new() -> Self` — empty queue, `active: None`, empty results.
- Getters (`&self`):
  - `pub fn pending_len(&self) -> usize` → `queue.len()` (does not include active).
  - `pub fn active_request(&self) -> Option<&PathRequest>` → `self.active.as_ref().map(|a| &a.request)`.
  - `pub fn result(&self, unit_id: EntityId) -> Option<&PathResult>` → `self.results.get(&unit_id)`.
  - `pub fn result_count(&self) -> usize` → `self.results.len()`.
- `pub fn take_result(&mut self, unit_id: EntityId) -> Option<PathResult>` → `self.results.remove(&unit_id)` (removing a stored result frees `unit_id` for re-enqueue and frees one result slot).
- `pub fn enqueue(&mut self, grid: &PathGrid, request: PathRequest) -> Result<(), PathfinderError>`:
  Validate in this exact order; on error no mutation:
  0. **State/grid compatibility preflight (same checks as `process_tick` preflight; Rule 32 total contract):** existing active (if any) must match `grid` width/height/terrain fingerprint; every existing queued request must be in bounds of `grid`; every stored result must be in bounds/compatible terrain-legal on `grid` (same helper as `process_tick`); otherwise `Err(GridMismatch)` with no mutation. This prevents mixing a queue entry on grid B with an active/results/state bound to grid A (which would make the snapshot unrestorable on every grid and wedge `process_tick`). A fresh empty `Pathfinder` is compatible with any grid.
  1. `if !grid.in_bounds(request.start) || !grid.in_bounds(request.goal) { return Err(OutOfBounds); }`.
  2. If `self.queue.iter().any(|r| r.unit_id == request.unit_id)` OR active request unit_id equals OR `self.results.contains_key(&request.unit_id)` → `Err(DuplicateRequest)`.
  3. If `self.queue.len() >= MAX_PATH_QUEUE_LEN` → `Err(QueueFull)`.
  4. `let total = self.results.len() + self.queue.len() + active_count; if total >= MAX_PATH_RESULTS { return Err(CapacityExceeded); }` (adding one stays ≤ `MAX_PATH_RESULTS`).
  5. `self.queue.push_back(request); Ok(())`.
  Note: enqueue does NOT require passability of the new request's start/goal (blockers/terrain may change before processing; immediate checks happen in `process_tick`); only existing stored results have the immutable-terrain legality preflight check.
- `pub fn process_tick(&mut self, grid: &mut PathGrid, budget: u32) -> Result<u32, PathfinderError>`:
  - **State/grid compatibility preflight first (no mutation on error):** before any grid/pathfinder mutation (including before `ensure_zones`):
    1. If `self.active` is `Some(active)`: require `active.grid_width == grid.width() && active.grid_height == grid.height() && active.grid_terrain_fingerprint == grid.terrain_fingerprint()`, else return `Err(PathfinderError::GridMismatch)` (prevents dense-array indexing on a different grid/dimensions/terrain and catches resuming an active search on an unrelated grid).
    2. Every queued request must have `grid.in_bounds(request.start) && grid.in_bounds(request.goal)`, else `Err(GridMismatch)` (no cross-grid queued requests outside the supplied grid can ever be processed/retained into an unrestorable snapshot).
    3. Every stored result must be compatible with `grid`: `grid.in_bounds(result.start) && grid.in_bounds(result.goal)`; `result.expansions <= u32::try_from(grid.cell_count()).unwrap_or(u32::MAX)` (same per-result expansion cap as snapshot validation; a result from a larger grid must not pass preflight on a smaller grid); if `Found`, every path cell must be in bounds and have `PathTerrain::Clear` terrain and every diagonal step's orthogonal cells must have `PathTerrain::Clear` terrain (same immutable-terrain legality as snapshot validation), else `Err(GridMismatch)`.
    On any preflight failure return `Err(PathfinderError::GridMismatch)` **without mutating grid or pathfinder**; this guarantees every `Ok` state remains snapshot-valid against the supplied grid (Rule 32). A fresh empty `Pathfinder` is compatible with any grid.
  - Always next call `grid.ensure_zones()` (synchronously rebuilds dirty zones; consumes no expansion budget; even when `budget == 0`).
  - **Blocker-mutation restart:** if `self.active` is `Some(active)` and `active.grid_state_fingerprint != grid.state_fingerprint()` (grid blockers changed since the active search started/restarted, e.g. `stamp_blocker_rect`/`clear_blocker_rect` between calls; zones already rebuilt above):
    - Remove `active` and re-run the same immediate checks used for queued requests on its request against the current grid: blocked start/goal or zone mismatch → record `Unreachable` with empty path and `expansions: 0`; else `request.start == request.goal` → record `Found` with path `[start]` expansions 0 (unreachable for an existing active request but handled uniformly); else create a fresh `ActiveSearch` for the same request (`expansions: 0`, fresh dense arrays, start-only heap) stamped with current grid `terrain_fingerprint()`/`state_fingerprint()`/`width()`/`height()`. No expansion budget is consumed by the restart. This guarantees an in-flight search never returns a path through a cell blocked by a mid-search footprint change, and snapshot continuation with stale active state restarts deterministically.
  - `let mut remaining = budget; let mut used: u32 = 0;`
  - While `remaining > 0`:
    1. If `self.active.is_none()`:
       - If queue empty → break.
       - Pop front request (FIFO): `let Some(request) = self.queue.pop_front() else { break; };`.
       - Immediate checks (in order, using clean zones; each consumes 0 budget and records a result then continues the loop):
         a. If `!grid.is_ground_passable(request.start) || !grid.is_ground_passable(request.goal)` OR `grid.zone_of(request.start) != grid.zone_of(request.goal)` → record result `PathResult { unit_id, start, goal, outcome: Unreachable, path: Vec::new(), expansions: 0 }`; continue.
         b. Else if `request.start == request.goal` → record `Found` with `path: vec![request.start]`, `expansions: 0`; continue.
         c. Else create `ActiveSearch` with dense arrays length `grid.cell_count()`, `g_score[start_idx] = 0`, `parent[start_idx] = NO_PARENT`, `closed` false, `heap = vec![start_idx_u32]`, `heap_pos[start_idx] = 0`, `expansions = 0`, `grid_width = grid.width()`, `grid_height = grid.height()`, `grid_terrain_fingerprint = grid.terrain_fingerprint()`, `grid_state_fingerprint = grid.state_fingerprint()`; set `self.active = Some(..)`.
       - Note: helper for immediate checks/result recording may be shared by restart and queue-pop paths; it must use clean zones (`ensure_zones` already called) and never consume budget.
    2. If `let Some(active) = self.active.as_mut()`:
       - Expand one node (consumes exactly 1 remaining budget):
         - If heap empty before pop (defensive; should not happen in valid states): complete `Unreachable` with `path: Vec::new()`, `expansions: 0` (all persisted `Unreachable` results must satisfy expansions == 0), insert result, set `self.active = None`, and continue **without** decrementing budget (or treat as one? **Spec rule: valid active always has non-empty heap; if empty, complete Unreachable without consuming budget**).
         - Pop minimum from indexed binary heap; set `heap_pos[popped] = NO_HEAP_INDEX`; increment `remaining -= 1`, `used = used.saturating_add(1)`, `active.expansions = active.expansions.saturating_add(1)`; mark `closed[popped] = true`.
         - If popped cell == goal cell: reconstruct `Found` path by walking `parent` from goal index back to start index (`NO_PARENT` stops), reverse to `start..=goal`; build `Vec<PathCell>` via row-major index → `(idx % width, idx / width)`; if `reconstruct_path` returns `None` (defensive; never in valid states), record `Unreachable` with empty path and `expansions: 0` (never `active.expansions`, so the result always satisfies persisted-result consistency); otherwise insert `Found` result with `expansions = active.expansions`; set `active = None`; continue.
         - Generate neighbors in fixed order: `[(1,0),(0,1),(-1,0),(0,-1),(1,1),(-1,1),(-1,-1),(1,-1)]` over `(parent.x + dx, parent.y + dy)`:
           - Compute neighbor coordinates with checked/widened arithmetic; if `!grid.in_bounds(neighbor)` skip.
           - **Strict no-corner-cut diagonal rule:** if `dx != 0 && dy != 0`, require BOTH orthogonal cells `PathCell { x: parent.x + dx, y: parent.y }` and `PathCell { x: parent.x, y: parent.y + dy }` to satisfy `grid.is_ground_passable(..)`; if either is not ground-passable skip (even if destination is passable).
           - Require `grid.is_ground_passable(neighbor)`; else skip.
           - Let `nidx` = neighbor row-major cell index; if `closed[nidx]` skip.
           - `step_cost = if dx != 0 && dy != 0 { PATHFIND_COST_DIAGONAL } else { PATHFIND_COST_STRAIGHT }`; `new_g = active.g_score[popped].checked_add(step_cost)`; if `None` skip (impossible within caps).
           - If `new_g >= active.g_score[nidx]` skip (strictly better only; equal-g does not change parent; unseen is `u32::MAX`).
           - Update `g_score[nidx] = new_g`, `parent[nidx] = popped_idx_u32`, and insert/decrease-key `nidx` in the indexed heap using priority `(f, h, cell_index)` where `h = octile_heuristic(neighbor, goal)` and `f = new_g.checked_add(h)` (if overflow skip relaxation; impossible within caps).
         - After neighbor generation: if `active.heap.is_empty()` (unreachable for valid connected searches because zones equal exact 4-connected reachability), complete `Unreachable` (`path: Vec::new()`, `expansions: 0`), insert result, set `active = None`, continue.
       - Loop continues while `remaining > 0`.
  - Return `Ok(used)` (number of node expansions performed; `0 <= used <= budget`). `Err(GridMismatch)` is the only error and is returned before mutation when active/queue/results state is incompatible with `grid`; World always passes its own grid so never errors. Every `Ok` result leaves active/queue/results cells in bounds of `grid` (and Found paths terrain-legal on `grid`), so `to_snapshot` -> `from_snapshot(&grid, ..)` succeeds for every reachable state (Rule 32).
- Fingerprint methods are deterministic and computed on demand from canonical bytes; no fingerprint field is stored on `PathGrid`. `state_fingerprint` excludes `zones_dirty`/`zones` and includes exact blocker counts, so any effective passability change alters it (including `stamp_blocker_rect`/`clear_blocker_rect` changes).
- Exact `octile_heuristic(a: PathCell, b: PathCell) -> u32`:
  - `dx = u64::from(a.x.abs_diff(b.x))`, `dy = u64::from(a.y.abs_diff(b.y))`, `max = dx.max(dy)`, `min = dx.min(dy)`.
  - `h = max * 1000 + min * 414` using widened arithmetic; convert via `u32::try_from(h).unwrap_or(u32::MAX)` (in-bounds grid coords fit easily; shared by unit tests via private fn).
  - Required examples: `(0,0)->(0,0)=0`; `(0,0)->(3,0)=3000`; `(0,0)->(0,4)=4000`; `(0,0)->(3,2)=3828`; `(0,0)->(2,3)=3828`; `(2,1)->(0,0)=2414`; symmetry `h(a,b)==h(b,a)`.
- Open heap / priority rules:
  - Min-heap ordering key is ascending lexicographic `(f, h, cell_index)`; pop minimum. For equal `f`, **smaller `h` pops first** (progress deeper along best-g path, mirroring legacy tie preference for greater cost-so-far); if still equal, **smaller `cell_index`** pop first. `cell_index = y * width + x` (row-major, `u32`).
  - Indexed binary heap supports push of unseen cell and decrease-key of open cell with no duplicate entries; sibling/array order is deterministic from insertion/update/pop operations. `heap_pos` is rebuilt from `heap` on `from_snapshot` (never independently mutated; see `SI-P2C-07` N/N).
- Result recording invariant: queue + active + results always have unique `unit_id`; result insertion fits capacity by enqueue reservation. `results.insert(result.unit_id, result)` is used; no unwrap.
- Path reconstruction: parent chain from goal to start; depth ≤ cell_count; use `.get()` lookups with fallback; return `Option<Vec<PathCell>>`; if parent chain unexpectedly fails (invalid internal state unreachable via public API), record `Unreachable` with empty path (fail-safe; never panic). Valid algorithm emits path with `len() <= grid.cell_count()`.
- `pub fn to_snapshot(&self) -> PathfinderSnapshot`:
  - `format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION`;
  - `queue: self.queue.iter().cloned().collect()`;
  - `active`: map active: `request.clone()`, `grid_terrain_fingerprint: active.grid_terrain_fingerprint`, `grid_state_fingerprint: active.grid_state_fingerprint`, `expansions`, `touched`: iterate dense cell indices `0..active.g_score.len()` in ascending order, include every index with `g_score[idx] != u32::MAX` as `PathSearchCellSnapshot { cell_index: idx_u32, g_score, parent: parent[idx], closed: closed[idx] }`; `open_heap: active.heap.clone()`.
  - `results: self.results.values().cloned().collect()` (BTreeMap iteration sorted by EntityId; `PathResult.unit_id` matches map key).
- `pub fn from_snapshot(grid: &PathGrid, snap: &PathfinderSnapshot) -> Result<Self, PathfinderError>`:
  Validate in this exact order; any failure returns `Err(PathfinderError::InvalidSnapshot)` (never panic, never normalize):
  1. `snap.format_version == PATHFINDER_SNAPSHOT_FORMAT_VERSION`.
  2. Caps before allocation: `snap.queue.len() <= MAX_PATH_QUEUE_LEN && snap.results.len() <= MAX_PATH_RESULTS`; `let active_count = if snap.active.is_some() { 1 } else { 0 };` `let total = snap.queue.len().checked_add(snap.results.len()).and_then(|n| n.checked_add(active_count)).ok_or(InvalidSnapshot)?; if total > MAX_PATH_RESULTS { Err(InvalidSnapshot) }`.
  3. Bounds: every queue request has `grid.in_bounds(start) && grid.in_bounds(goal)`; active request (if any) same; each result has start/goal in bounds. Let `cells = grid.cell_count()`; `let cells_u32 = u32::try_from(cells).unwrap_or(u32::MAX);`.
  4. Uniqueness across queue + active + results: use `BTreeSet<EntityId>` tracking all unit ids; reject any duplicate. (Also results must be strictly ascending by `unit_id`: for each consecutive pair require `prev < cur`; duplicates covered.)
  5. Validate each result (in order):
     - outcome/path:
       - If `Unreachable`: `path.is_empty()` must hold.
       - If `Found`: `path.len() <= cells` and `path` non-empty; `path.first() == Some(&start)` and `path.last() == Some(&goal)`; every path cell in bounds; every consecutive pair `(a,b)` has `dx = b.x - a.x`, `dy = b.y - a.y` computed in widened integer with `dx.abs() <= 1 && dy.abs() <= 1 && !(dx == 0 && dy == 0)`; all path cells distinct (use `Vec<bool>` of len `cells` after `path.len() <= cells` cap, index by row-major cell index; duplicate cell → invalid).
       - **Immutable terrain legality (Rule 32-safe after later blocker stamps):** for `Found` results, require `grid.terrain(cell) == Some(PathTerrain::Clear)` for every `path` cell AND for each diagonal consecutive step `(a,b)` (`dx != 0 && dy != 0`) require both orthogonal cells `(a.x + dx, a.y)` and `(a.x, a.y + dy)` to have `grid.terrain(..) == Some(PathTerrain::Clear)` (terrain never changes, so every reachable Found path satisfies this even if blockers were later stamped; Water/Cliff/Impassable cells in a corrupt result path are rejected). Do NOT validate `Unreachable` result start/goal terrain (immediate blocked/different-zone results may legitimately reference Water/impassable cells).
     - **Expansions/outcome consistency (reachable-algorithm invariant):**
       - `expansions <= cells_u32` always.
       - If `Unreachable`: `path.is_empty()` AND `expansions == 0` (all reachable Unreachable outcomes are immediate 0-expansion checks: blocked start/goal or zone mismatch).
       - If `Found` and `start == goal`: `path.len() == 1` (already implied by simple path first/last/distinct) AND `expansions == 0` (immediate same-cell outcome).
       - If `Found` and `start != goal`: `expansions >= u32::try_from(path.len()).unwrap_or(u32::MAX)` (A* pops/expands every node on the reconstructed path including start and goal, plus possibly off-path nodes).
  6. Validate active search (if `Some`):
     - `cells > 0`; `cells_u32 >= 1` (empty grid cannot have active).
     - **Grid binding:** require `active.grid_terrain_fingerprint == grid.terrain_fingerprint()`; `active.grid_state_fingerprint` is accepted as-is (may be stale vs current blockers; process_tick will restart on mismatch). Reject terrain/dimension mismatch as `InvalidSnapshot`. Compute `let state_matches = active.grid_state_fingerprint == grid.state_fingerprint();`.
     - Require active request `start` and `goal` terrain `PathTerrain::Clear` (the active search was created only when both were ground-passable; terrain is immutable; blockers may have changed later). **If `state_matches` is true**, also require `grid.is_ground_passable(active.request.start)` and `grid.is_ground_passable(active.request.goal)` (a corrupt snapshot claiming the current blocker state may not start on a currently blocked cell) AND require `start`/`goal` to be 4-connected through ground-passable cells under the current grid (`is_ground_passable` over orthogonal neighbors; same reachability relation as the zone BFS, independent of `zones_dirty`; a corrupt connected-looking active snapshot whose start/goal lie in different zones would otherwise exhaust the heap and produce an `Unreachable` result with `expansions > 0`). When `state_matches` is false only the terrain-Clear check applies (stale active state after a blocker stamp is reachable even if blockers now disconnect start/goal; `process_tick` restart completes it immediately as `Unreachable` expansions 0).
     - Caps before dense allocation: `active.touched.len() <= cells`, `active.open_heap.len() <= cells`, `active.expansions <= cells_u32`; `active.open_heap` non-empty.
     - Build dense validation arrays length `cells`: `g_dense = vec![u32::MAX; cells]`, `parent_dense = vec![NO_PARENT; cells]`, `closed_dense = vec![false; cells]`, `in_heap = vec![false; cells]`.
     - Validate `open_heap` entries: each `cell_index < cells_u32`; not already `in_heap[cell]` (duplicate heap cell rejected); set `in_heap[cell] = true`.
     - Validate `touched`: strictly ascending `cell_index` (`prev.is_none_or(|p| p < cell_index)`; reject `>=`), `cell_index < cells_u32`; `g_score != u32::MAX`; `parent == NO_PARENT || parent < cells_u32`; reject invalid; write `g_dense[cell]`, `parent_dense[cell]`, `closed_dense[cell]`. (Strict ascending plus `cell_index < cells` implies dense slot was previously `u32::MAX`.)
     - For every touched cell: require terrain `PathTerrain::Clear` (every expanded/discovered cell was ground-passable on immutable terrain; blockers may differ now) and, **if `state_matches` is true**, require `grid.is_ground_passable(cell)` (a snapshot claiming the current blocker state may not retain blocked cells in `touched`/`open_heap`; when `state_matches` is false blockers changed after active creation and touched cells only need Clear terrain); require `closed_dense[cell] == !in_heap[cell]` (open touched nodes exactly the heap set; closed nodes not in heap; every touched node is either open or closed). For every `open_heap` entry require `g_dense[heap_cell] != u32::MAX` (heap cell must be a touched node; explicit check catches heap cells absent from `touched`).
     - Require `active.request.start != active.request.goal` (immediate start==goal requests complete without creating an active search; active with equal start/goal is unreachable via public API).
     - Compute `start_idx` from `active.request.start` and `goal_idx` from `active.request.goal` using validated grid dimensions (helpers that return `Option`; bounds already validated so present). Require `g_dense[start_idx] != u32::MAX` (start touched), `g_dense[start_idx] == 0`, `parent_dense[start_idx] == NO_PARENT`.
     - For every touched cell other than start: require `parent_dense[cell] != NO_PARENT`, parent index valid and touched (`g_dense[parent] != u32::MAX`), parent != cell; **require `closed_dense[parent] == true`** (a node is relaxed only when its parent is popped/closed; a closed/open node may never have a still-open parent); compute parent cell and cell coordinates; require adjacent step (`abs dx <=1, abs dy <=1, not both 0`); **immutable diagonal terrain legality:** if the parent step is diagonal, require both orthogonal cells `(parent.x + dx, parent.y)` and `(parent.x, parent.y + dy)` (where `dx = cell.x - parent.x`, `dy = cell.y - parent.y`) have `grid.terrain(..) == Some(PathTerrain::Clear)`; **when `state_matches` is true**, also require both orthogonal cells satisfy `grid.is_ground_passable(..)`; cost = 1414 if diagonal else 1000; require `g_dense[parent].checked_add(cost) == Some(g_dense[cell])`. (Strictly increasing g along parent edges proves acyclicity; closed-parent rule matches relaxation order.)
     - Count `closed_count` while iterating touched; require `u32::try_from(closed_count) == Ok(active.expansions)`. Require `closed_dense[start_idx] == (active.expansions > 0)`. If `active.expansions == 0`: require `touched.len() == 1`, `open_heap.len() == 1`, `open_heap[0] == start_idx_u32`, and start closed false (initial state exactly). Require `!closed_dense[goal_idx]` (goal popped/completed would not be active).
     - Heap property: for each heap index `i` in `1..open_heap.len()`, let `p = (i - 1) / 2`; compute priority for `cell = open_heap[i]` and `pcell = open_heap[p]`: `g = g_dense[cell]`, `h = octile_heuristic(cell_cell, active.request.goal)`, `f = g.checked_add(h).ok_or(InvalidSnapshot)?`; same for parent heap cell; require `priority(pcell) <= priority(cell)` lexicographically `(f, h, cell_index)` (strictness implied by unique cell_index).
     - **Closed/open f monotonicity (compactness/consistency invariant):** compute `f = g_score.checked_add(octile_heuristic(cell_position, active.request.goal)).ok_or(InvalidSnapshot)?` for every touched cell and heap entry; let `max_closed_f` be max `f` over touched cells with `closed == true`, and `min_open_f` be min `f` over `open_heap` entries; require `max_closed_f <= min_open_f` when both exist (consistent octile heuristic guarantees expanded/closed nodes never have f exceeding every remaining open frontier f; rejects corrupt snapshots that close a more expensive node while a cheaper open node exists and would otherwise yield a non-optimal Found path).
     - **Frontier completeness when `state_matches` is true (final-verify B1):** for every touched cell with `closed == true`, enumerate all 8 `PATH_NEIGHBORS` `(dx, dy)` using the exact search legal-neighbor rule (in-bounds; diagonal requires both orthogonal cells ground-passable; destination ground-passable); every legal passable neighbor's row-major `cell_index` must be present in `touched` (`g_dense[index] != u32::MAX`), else `InvalidSnapshot`. (When an active search was created on the current blocker state, expanding a closed cell relaxes/preserves every legal passable neighbor in `touched`, so an omitted frontier cell is impossible; stale `state_matches == false` skips this check because blockers may have changed after creation.)
     - **Closed-edge relaxation optimality when `state_matches` is true (final-verify edge B1):** for every touched closed cell `C` and every legal passable neighbor `X` enumerated above, require `g_dense[X] <= g_dense[C].checked_add(move_cost)` where `move_cost` is 1414 diagonal / 1000 straight (`checked_add` overflow → `InvalidSnapshot`; `g_dense[C]` is the closed record's `g_score`); otherwise `InvalidSnapshot`. (A closed cell was popped/expanded under current passability, so relaxation guarantees every legal neighbor's `g` is at most `g[C] + cost`; stale `state_matches == false` skips this check.)
     - Construct `ActiveSearch`: `request`, `grid_width = grid.width()`, `grid_height = grid.height()`, `grid_terrain_fingerprint = active.grid_terrain_fingerprint`, `grid_state_fingerprint = active.grid_state_fingerprint`, `expansions`, `g_score = g_dense`, `parent = parent_dense`, `closed = closed_dense`, `heap = active.open_heap.clone()`, `heap_pos = vec![NO_HEAP_INDEX; cells]` then for `(pos, &cell)` in `heap.iter().enumerate()` set `heap_pos[usize_of(cell)] = u32::try_from(pos).unwrap_or(u32::MAX)`; `parent` sentinel preserved.
  7. Build `queue: VecDeque` from `snap.queue.iter().cloned().collect()`; build `results: BTreeMap` inserting each `result.clone()` keyed by its `unit_id` (duplicates already rejected by ascending check/seen).
  8. Return `Ok(Pathfinder { queue, active, results })`.
- `pub fn write_canonical(&self, w: &mut CanonicalWriter)` — exact stream appended to caller's writer (no domain hash inside):
  1. `w.write_u32(u32::try_from(self.queue.len()).unwrap_or(u32::MAX))`.
  2. For each request in FIFO order: `w.write_u32(unit_id.slot())`, `w.write_u32(unit_id.generation())`, `w.write_i32(start.x)`, `w.write_i32(start.y)`, `w.write_i32(goal.x)`, `w.write_i32(goal.y)`.
  3. `w.write_bool(self.active.is_some())`; if active: write request same 6 fields; `w.write_u64(grid_terrain_fingerprint)`; `w.write_u64(grid_state_fingerprint)`; `w.write_u32(expansions)`; write touched count `u32` (number of dense cells with `g_score != u32::MAX`); then for each dense cell index `0..g_score.len()` ascending with `g_score != u32::MAX`: `w.write_u32(cell_index)`, `w.write_u32(g_score)`, `w.write_u32(parent)`, `w.write_bool(closed)` (13 bytes per touched cell); then `w.write_u32(heap.len())`, then each `cell_index` in `heap` array order as `u32`.
  4. `w.write_u32(u32::try_from(self.results.len()).unwrap_or(u32::MAX))`; for each result in BTreeMap ascending `unit_id` order: `w.write_u32(unit_id.slot())`, `w.write_u32(unit_id.generation())`, `w.write_i32(start.x)`, `w.write_i32(start.y)`, `w.write_i32(goal.x)`, `w.write_i32(goal.y)`, `w.write_u8(outcome_tag)` (Found=1, Unreachable=2), `w.write_u32(expansions)`, `w.write_u32(path.len() as u32 via try_from/unwrap_or)` then each path cell `w.write_i32(x)`, `w.write_i32(y)`.
  Empty `Pathfinder` canonical bytes = `[0,0,0,0, 0, 0,0,0,0]` (9 bytes: queue count 0, active bool false, results count 0).

## 3. `crates/lc-sim/src/world.rs` edits (exact API/behavior)

Imports add:
```rust
use crate::path_grid::{PathGrid, PathGridSnapshot};
use crate::pathfinder::{MAX_EXPANSIONS_PER_TICK, Pathfinder, PathfinderSnapshot};
```
(no unused imports; keep existing imports).

- `pub const SNAPSHOT_FORMAT_VERSION: u32 = 4;` (was `3`).
- `World` gains private fields `path_grid: PathGrid`, `pathfinder: Pathfinder`, initialized `PathGrid::empty()` / `Pathfinder::new()` in `World::new`. All existing fields/behavior unchanged.
- `WorldSnapshot` gains public fields appended after `partition` (keep existing fields/types/order intact):
  ```rust
  pub path_grid: PathGridSnapshot,
  pub pathfinder: PathfinderSnapshot,
  ```
- `World::to_snapshot(&self) -> WorldSnapshot` populates `format_version: SNAPSHOT_FORMAT_VERSION` (4), existing fields unchanged, `path_grid: self.path_grid.to_snapshot()`, `pathfinder: self.pathfinder.to_snapshot()`.
- `World::from_snapshot(snap: &WorldSnapshot) -> Result<Self, SnapshotError>` validate in this exact order (existing errors unchanged):
  1. `snap.format_version == SNAPSHOT_FORMAT_VERSION` else `Err(SnapshotError("unsupported snapshot format_version"))`.
  2. Existing non-zero RNG check; existing `treasuries.len() > 64 || pending_commands.len() > MAX_PENDING_COMMANDS` check.
  3. `let entities = EntityArena::from_snapshot(&snap.entities).map_err(|_| SnapshotError("invalid entity arena snapshot"))?;`
  4. `let components = EntityColumns::from_snapshot(&entities, &snap.components).map_err(|_| SnapshotError("invalid entity columns snapshot"))?;`
  5. `let partition = PartitionGrid::from_snapshot(&snap.partition).map_err(|_| SnapshotError("invalid partition grid snapshot"))?;`
  6. `let path_grid = PathGrid::from_snapshot(&snap.path_grid).map_err(|_| SnapshotError("invalid path grid snapshot"))?;`
  7. `let pathfinder = Pathfinder::from_snapshot(&path_grid, &snap.pathfinder).map_err(|_| SnapshotError("invalid pathfinder snapshot"))?;`
  8. Existing cross-validation unchanged: `partition.len() == entities.live_count()`, then per live entity transform present, partition cell matches `partition_cell_of(transform.position())`, owner present and `< player_count`.
  9. Construct `World` with validated `entities`, `components`, `partition`, `path_grid`, `pathfinder` plus existing fields copied (treasuries, pending commands, counters, rng).
- `World::step_tick(&mut self)`:
  - Phase 1 command drain loop unchanged.
  - **New phase 5 (UnitAi) pathfinding step** inserted after the command drain loop and before the RNG draw/tick increment:
    `let _ = self.pathfinder.process_tick(&mut self.path_grid, MAX_EXPANSIONS_PER_TICK);`
    (`process_tick` now returns `Result<u32, PathfinderError>`; `World` ignores the `Ok` expansion count via `let _ =` because it always passes its own bound grid so `GridMismatch` is impossible. `World` does not expose results yet — future increments read `world.pathfinder().result(..)`/`take_result` through a future World API. Zone rebuild/blocker-restart inside `process_tick` happens here deterministically.)
  - RNG draw `let _ = self.rng.next_u64();` and `self.tick = self.tick.wrapping_add(1);` unchanged.
- `World::hash_state(&self) -> u64` canonical write order becomes:
  1. `self.entities.write_canonical(&mut w);` (unchanged first)
  2. `self.components.write_canonical(&mut w);` (unchanged second)
  3. `self.partition.write_canonical(&mut w);` (unchanged third)
  4. **`self.path_grid.write_canonical(&mut w);`**
  5. **`self.pathfinder.write_canonical(&mut w);`**
  6. existing unchanged: `write_u64(tick)`, `write_u64(seed)`, 4×`write_u64(rng state)`, `write_u32(treasuries.len)`, each `write_u32(credits)`, `write_u32(command_queue.len)`, tagged commands (`1`/`2`), `write_u64(applied_commands)`, `write_u64(rejected_commands)`, then `xxhash64(0x4C43_2026_0001_0001, w.as_slice())`.
  (Empty path grid writes 9 bytes: width 0, height 0, dirty false; empty pathfinder writes 9 bytes: queue 0, active false, results 0. So empty world bytes grow by 18: prior 96 → **114**; prior one-entity world 181 → **199**.)
- New read-only queries on `World` (`&self` only; no public World path mutators, façade rule):
  - `pub fn path_grid(&self) -> &PathGrid` → `&self.path_grid`
  - `pub fn pathfinder(&self) -> &Pathfinder` → `&self.pathfinder`
- No public `World::spawn_entity`/`despawn_entity`/path mutators in this increment. Integration tests populate worlds via `WorldSnapshot` fields (`path_grid`/`pathfinder` built with their public value APIs) then `World::from_snapshot`; stepping `World` advances budgeted pathfinding.

## 4. `crates/lc-sim/src/lib.rs` edits

Add `mod path_grid; mod pathfinder;` (alphabetical/consistent with existing module order) and re-export all new public items exactly:
- From `path_grid`: `MAX_PATH_GRID_CELLS`, `MAX_PATH_GRID_DIMENSION`, `MAX_WORLD_PATH_CELL`, `MIN_WORLD_PATH_CELL`, `PATHFIND_CELL_SIZE`, `PATHFIND_CELL_SIZE_RAW`, `PATH_GRID_SNAPSHOT_FORMAT_VERSION`, `PathCell`, `PathGrid`, `PathGridError`, `PathGridSnapshot`, `PathTerrain`, `ZONE_BLOCK_SIZE`, `path_cell_of`, `zone_block_of`.
- From `pathfinder`: `ActivePathSearchSnapshot`, `MAX_EXPANSIONS_PER_TICK`, `MAX_PATH_QUEUE_LEN`, `MAX_PATH_RESULTS`, `PATHFINDER_SNAPSHOT_FORMAT_VERSION`, `PATHFIND_COST_DIAGONAL`, `PATHFIND_COST_STRAIGHT`, `PathOutcome`, `PathRequest`, `PathResult`, `PathSearchCellSnapshot`, `Pathfinder`, `PathfinderError`, `PathfinderSnapshot`.

## 5. `SIM_INVARIANTS.tsv` rows to append (exact 10 rows, 11 tab-separated columns)

Append after `SI-P2B-08`, LF endings, final newline, never modify existing rows/header. All rows except derived-cache rows have `in_save_snapshot = in_state_hash = Y`; `SI-P2C-04` and `SI-P2C-07` are explicit Rule 17 N/N derived caches with justification; `status = landed-phase2`. Format: `field_id | struct_name | field_name | owner | mutated_in_tick_phase | ordering_rule | in_save_snapshot | in_state_hash | snapshot_or_hash_impl | test_ids | status`.

- `SI-P2C-01` | `PathGrid` | `terrain` | `PathGrid` | `immutable after PathGrid::new (map load); snapshot restore` | `row-major Vec<PathTerrain> width*height with validated dimensions <= 512 per axis and cells <= 262_144; snapshot stores terrain Vec<u8> codes 0..=3 plus width/height; canonical writes width u32, height u32, then one u8 terrain code per cell row-major` | `Y` | `Y` | `PathGrid::to_snapshot/from_snapshot and PathGrid::write_canonical via World::hash_state` | `path_cell_size_coords_and_zone_blocks,path_grid_canonical_bytes_and_snapshot_roundtrip,path_grid_snapshot_validation_rejects_corruption,path_grid_zone_rebuild_and_rect_blockers,p2c_world_hash_matches_manual_canonical_bytes,p2c_world_snapshot_and_hash_cover_path_grid_and_pathfinder` | `landed-phase2`
- `SI-P2C-02` | `PathGrid` | `blockers` | `PathGrid` | `stamp_blocker_rect/clear_blocker_rect (world setup and future structure footprint phases); snapshot restore` | `row-major Vec<u32> stamp counts len width*height; blocked iff count > 0; stamp/clear rect atomic fail-closed on overflow/no-blocker; any successful mutation sets zones_dirty = true; snapshot blockers Vec<u32>; canonical one u32 LE per cell row-major after terrain` | `Y` | `Y` | `PathGrid::to_snapshot/from_snapshot and PathGrid::write_canonical via World::hash_state` | `path_grid_zone_rebuild_and_rect_blockers,path_grid_canonical_bytes_and_snapshot_roundtrip,path_grid_snapshot_validation_rejects_corruption,p2c_world_snapshot_and_hash_cover_path_grid_and_pathfinder,p2c_world_step_tick_rebuilds_dirty_zones_and_processes_requests` | `landed-phase2`
- `SI-P2C-03` | `PathGrid` | `zones_dirty` | `PathGrid` | `stamp_blocker_rect/clear_blocker_rect set true; PathGrid::rebuild_zones/ensure_zones (called at start of Pathfinder::process_tick, World phase 5) clears false; snapshot restore` | `bool; true means zone cache is stale and zone_of/zone_count return None; snapshot field zones_dirty; canonical single bool byte after blockers` | `Y` | `Y` | `PathGrid::to_snapshot/from_snapshot and PathGrid::write_canonical via World::hash_state` | `path_grid_zone_rebuild_and_rect_blockers,path_grid_canonical_bytes_and_snapshot_roundtrip,p2c_world_snapshot_and_hash_cover_path_grid_and_pathfinder,p2c_world_step_tick_rebuilds_dirty_zones_and_processes_requests` | `landed-phase2`
- `SI-P2C-04` | `PathGrid` | `zones` | `PathGrid` | `derived cache rebuilt from terrain+blockers by compute_zones in PathGrid::new/rebuild_zones/from_snapshot; never independently mutated` | `EXPLICIT REVIEW_RULES Rule 17 derived-cache exception approved in spec review: zones is deterministic row-major-assigned 4-connected ground-passable component ids (0 = not ground-passable) computed from terrain+blockers; zone_of/zone_count refuse reads while zones_dirty; rebuilt identically in from_snapshot; NOT separately serialized or hashed (N/N intentional)` | `N` | `N` | `derived cache rebuilt from PathGrid terrain+blockers in PathGrid::new/rebuild_zones/from_snapshot (no snapshot/hash bytes)` | `path_grid_zone_rebuild_and_rect_blockers,path_grid_canonical_bytes_and_snapshot_roundtrip,path_grid_snapshot_validation_rejects_corruption,p2c_world_snapshot_and_hash_cover_path_grid_and_pathfinder` | `landed-phase2`
- `SI-P2C-05` | `Pathfinder` | `queue` | `Pathfinder` | `enqueue appends FIFO; process_tick pops front (world setup and future order phases); snapshot restore` | `VecDeque<PathRequest> in FIFO order; unique unit_id across queue/active/results; queue len <= 512 and total outstanding <= 1024; snapshot queue Vec preserving order; canonical u32 queue len then per request unit_id slot u32/gen u32 + start x/y i32 + goal x/y i32` | `Y` | `Y` | `Pathfinder::to_snapshot/from_snapshot and Pathfinder::write_canonical via World::hash_state` | `pathfinder_enqueue_capacity_and_immediate_outcomes,pathfinder_fifo_budget_and_resume_snapshot_parity,pathfinder_canonical_bytes_match_layout,pathfinder_snapshot_validation_rejects_corruption,p2c_world_mid_pathfinding_snapshot_continuation_matches_uninterrupted_ticks,p2c_world_hash_matches_manual_canonical_bytes` | `landed-phase2`
- `SI-P2C-06` | `Pathfinder` | `active` | `Pathfinder` | `process_tick budgeted A* expansions in World phase 5 / standalone calls; snapshot restore; blocker-state fingerprint mismatch restarts active search` | `Option<ActiveSearch>: request, runtime grid_width/grid_height derived from bound grid at creation/restore (not separately serialized/hashed), grid_terrain_fingerprint u64 + grid_state_fingerprint u64 (serialized/hashed; terrain fingerprint must match bound grid, stale state fingerprint restarts search), expansions u32, dense g_score/parent/closed arrays len grid cells, indexed binary heap of cell_index ordered ascending lexicographically by (f = g+h, h = octile, cell_index); snapshot ActivePathSearchSnapshot request + grid_terrain_fingerprint u64 + grid_state_fingerprint u64 + expansions/touched sorted ascending cell_index {cell_index,g_score,parent,closed}/open_heap in exact heap array order; canonical bool presence + request 6 fields + terrain fingerprint u64 + state fingerprint u64 + expansions u32 + touched count u32 + per touched cell (cell_index u32, g_score u32, parent u32, closed u8) ascending + heap count u32 + heap cell_index u32 array order; written after path_grid before world scalar fields` | `Y` | `Y` | `Pathfinder::to_snapshot/from_snapshot(grid, ...) and Pathfinder::write_canonical via World::hash_state` | `pathfinder_costs_heuristic_and_constants,pathfinder_tie_break_and_optimal_path,pathfinder_fifo_budget_and_resume_snapshot_parity,pathfinder_grid_mutation_restarts_active_search,pathfinder_canonical_bytes_match_layout,pathfinder_snapshot_validation_rejects_corruption,p2c_world_snapshot_and_hash_cover_path_grid_and_pathfinder,p2c_world_mid_pathfinding_snapshot_continuation_matches_uninterrupted_ticks` | `landed-phase2`
- `SI-P2C-07` | `Pathfinder` | `active.heap_pos` | `Pathfinder` | `derived inverse index maintained atomically with ActiveSearch.heap on push/decrease-key/pop; rebuilt deterministically in from_snapshot` | `EXPLICIT REVIEW_RULES Rule 17 derived-cache exception approved in spec review: heap_pos[cell_index] is the exact inverse position of cell in heap (u32::MAX if absent), never a source of truth; rebuilt by enumerating open_heap in from_snapshot; NOT separately serialized or hashed (N/N intentional)` | `N` | `N` | `derived cache rebuilt from ActiveSearch.heap in Pathfinder::from_snapshot (no snapshot/hash bytes)` | `pathfinder_fifo_budget_and_resume_snapshot_parity,pathfinder_snapshot_validation_rejects_corruption,p2c_world_mid_pathfinding_snapshot_continuation_matches_uninterrupted_ticks` | `landed-phase2`
- `SI-P2C-08` | `Pathfinder` | `results` | `Pathfinder` | `process_tick records completed Found/Unreachable result; take_result removes; snapshot restore` | `BTreeMap<EntityId, PathResult> sorted by EntityId (slot,generation); PathResult { unit_id, start, goal, outcome Found=1/Unreachable=2, path Found start..=goal simple path or empty Unreachable, expansions u32 }; snapshot results Vec sorted strictly ascending unit_id; canonical u32 results len then per result unit_id slot/gen u32 + start/goal 4 i32 + outcome u8 + expansions u32 + path len u32 + path cells x/y i32 pairs; snapshot validation checks Found path cells and diagonal orthogonals have Clear terrain (immutable) and structural legality` | `Y` | `Y` | `Pathfinder::to_snapshot/from_snapshot and Pathfinder::write_canonical via World::hash_state` | `pathfinder_enqueue_capacity_and_immediate_outcomes,pathfinder_tie_break_and_optimal_path,pathfinder_fifo_budget_and_resume_snapshot_parity,pathfinder_grid_mutation_restarts_active_search,pathfinder_canonical_bytes_match_layout,pathfinder_snapshot_validation_rejects_corruption,p2c_world_mid_pathfinding_snapshot_continuation_matches_uninterrupted_ticks` | `landed-phase2`
- `SI-P2C-09` | `World` | `path_grid` | `World` | `grid blockers/zones_dirty mutated via future structure phases; Pathfinder::process_tick rebuilds dirty zones in World phase 5; snapshot restore` | `WorldSnapshot.path_grid = PathGridSnapshot; World::hash_state writes PathGrid::write_canonical directly after PartitionGrid::write_canonical and before Pathfinder::write_canonical/tick; around canonical bytes: empty grid 9 bytes => empty world length 114 (was 96), one-entity world length 199 (was 181); SNAPSHOT_FORMAT_VERSION bumped to 4` | `Y` | `Y` | `World::to_snapshot/from_snapshot and World::hash_state` | `p2c_world_snapshot_and_hash_cover_path_grid_and_pathfinder,p2c_world_hash_matches_manual_canonical_bytes,p2c_world_snapshot_validation_rejects_pathfinder_inconsistency,p2c_world_step_tick_rebuilds_dirty_zones_and_processes_requests` | `landed-phase2`
- `SI-P2C-10` | `World` | `pathfinder` | `World` | `Pathfinder::process_tick budgeted expansions invoked once per World::step_tick (phase 5) after command drain before RNG draw; snapshot restore` | `WorldSnapshot.pathfinder = PathfinderSnapshot; World::hash_state writes Pathfinder::write_canonical directly after PathGrid::write_canonical and before tick/seed/rng/treasuries/commands/counters; World::from_snapshot validates path_grid then pathfinder against grid bounds/caps/terrain fingerprint before existing entity cross-checks; step_tick calls process_tick(&mut path_grid, MAX_EXPANSIONS_PER_TICK) ignoring Ok(used) and processes at most MAX_EXPANSIONS_PER_TICK node expansions per tick, rebuilding dirty zones and restarting active search if blocker state fingerprint changed` | `Y` | `Y` | `World::to_snapshot/from_snapshot and World::hash_state` | `p2c_world_snapshot_and_hash_cover_path_grid_and_pathfinder,p2c_world_hash_matches_manual_canonical_bytes,p2c_world_snapshot_validation_rejects_pathfinder_inconsistency,p2c_world_mid_pathfinding_snapshot_continuation_matches_uninterrupted_ticks,p2c_world_step_tick_rebuilds_dirty_zones_and_processes_requests` | `landed-phase2`

## 6. Compatibility edits (minimal, preserve all existing tests)

### `crates/lc-sim/tests/p2a_entity_arena_clock.rs`
- In `p2a_world_hash_and_snapshot_cover_entity_arena`: change `assert_eq!(SNAPSHOT_FORMAT_VERSION, 3);` → `assert_eq!(SNAPSHOT_FORMAT_VERSION, 4);`. No other changes (new snapshot fields already populate from `World::new().to_snapshot()`; old versions still rejected).

### `crates/lc-sim/tests/p2b_components_partition.rs`
- In `p2b_world_snapshot_and_hash_cover_components_and_partition`: change `assert_eq!(SNAPSHOT_FORMAT_VERSION, 3);` → `assert_eq!(SNAPSHOT_FORMAT_VERSION, 4);` and `assert_eq!(base_snapshot.format_version, 3);` → `4;`.
- In `p2b_world_hash_matches_manual_canonical_bytes`:
  - In both `expected` and `expected_empty`, after the partition bytes and before the world scalar fields, append the empty path-grid canonical bytes `[0,0,0,0, 0,0,0,0, 0]` (width 0, height 0, zones_dirty false = 9 bytes) then empty pathfinder bytes `[0,0,0,0, 0, 0,0,0,0]` (queue len 0, active false, results len 0 = 9 bytes).
  - Update `assert_eq!(expected.len(), 181);` → `199` and `assert_eq!(expected_empty.len(), 96);` → `114`.
  - Keep all other assertions/hash expectations (they recompute from manually assembled bytes).
- Do not change any other test/assertion.

## 7. Required tests (exact names — `SIM_INVARIANTS.tsv` `test_ids` reference these)

All tests avoid `.unwrap()`/`.expect(` in non-test code; tests use `Result<(), String>`, `map_err`, `?`, `match`/`let Some(..) = ... else`. No `std::fs`; `serde_json` dev-dep allowed. Every negative mutation test must assert the mutated value differs from the original before asserting the error (no no-op mutation tests); every guard test needs a valid counter-test; expected canonical bytes/values must be hand-assembled independently (never call production `write_canonical`/`to_snapshot` helpers to build expectations).

### Unit tests in `path_grid.rs` (`#[cfg(test)] mod tests`)

1. `path_cell_size_coords_and_zone_blocks`:
   - Assert `PATHFIND_CELL_SIZE_RAW == 655_360`, `PATHFIND_CELL_SIZE.to_raw() == 655_360`, `Fixed::from_int(10).to_raw() == 655_360`, `MIN_WORLD_PATH_CELL == -3_277`, `MAX_WORLD_PATH_CELL == 3_276`, `MAX_PATH_GRID_DIMENSION == 512`, `MAX_PATH_GRID_CELLS == 262_144`, `ZONE_BLOCK_SIZE == 10`, `PATH_GRID_SNAPSHOT_FORMAT_VERSION == 1`.
   - Assert `PathTerrain::Clear.code()==0`, Water `1`, Cliff `2`, Impassable `3`; `from_code` maps 0..=3 back to exact variants and returns `None` for 4, 5, 255; `is_ground_passable` true only for `Clear`.
   - Assert exact `path_cell_of` cases from section 1 on x and y independently (all raw values listed), combined `(655_360, -655_361)` → `(1,-2)`, and `i32::MAX`/`i32::MIN` corners; `PathCell { x: -1, y: 5 } < PathCell { x: 0, y: -5 }` (x-then-y order).
   - Assert exact `zone_block_of` cases from section 1 (including negative floor cases).

2. `path_grid_zone_rebuild_and_rect_blockers`:
   - `PathGrid::empty()`: width 0, height 0, `cell_count() == 0`, `is_ground_passable(PathCell{x:0,y:0}) == false`, `zone_of` `None`, `zone_count() == Some(0)`, `zones_dirty() == false`; `PathGrid::default() == PathGrid::empty()`; `PathGrid::new(0,0,vec![])` valid and equal; invalid dims/lengths return `Err(PathGridError::InvalidDimensions)` for `(0,1,vec![])`, `(1,0,vec![])`, `(0,0,vec![Clear])`, `(1,1,vec![])`, `(1,1,vec![Clear, Clear])`, `(513,1, vec![Clear;513])` (cap check before/with len), `(1,513, vec![Clear;513])`; valid max-dimension spot check `PathGrid::new(512,1, vec![Clear;512])` Ok.
   - Diagonal-only grid 2×2 terrain row-major `[Clear, Water, Water, Clear]`: `zone_of((0,0)) == Some(1)`, `zone_of((1,1)) == Some(2)` (NOT same zone), blocked cells `Some(0)`, `zone_count() == Some(2)`; demonstrate zone ids are row-major-first-cell order.
   - Main grid width 4, height 3 rows:
     `y0: [Clear, Water, Clear, Clear]`
     `y1: [Water, Water, Water, Clear]`
     `y2: [Clear, Water, Clear, Clear]`
     → flattened row-major: `[Clear, Water, Clear, Clear, Water, Water, Water, Clear, Clear, Water, Clear, Clear]`. Initial clean zones: `zone_of((0,0)) == Some(1)`; `zone_of((2,0)) == Some(2)`, `zone_of((3,0)) == Some(2)`, `zone_of((3,1)) == Some(2)`, `zone_of((3,2)) == Some(2)`, `zone_of((2,2)) == Some(2)`; `zone_of((0,2)) == Some(3)`; all Water cells `Some(0)`; `zone_count() == Some(3)`.
   - `stamp_blocker_rect(min=(3,1), max=(3,1))`: `blocker_count((3,1)) == Some(1)`, `is_ground_passable((3,1)) == false`, `zones_dirty() == true`, `zone_of((0,0)) == None`, `zone_count() == None`; call `rebuild_zones` → clean, zone count `Some(4)` with `(2,0)`/`(3,0)` in one zone and `(2,2)`/`(3,2)` in another distinct zone, `(3,1)` Some(0); rebuilding again yields same zone map (deterministic).
   - Stamp same single cell again → `blocker_count == Some(2)`; clear once → dirty, rebuild → `blocker_count == Some(1)`, `(3,1)` still not passable, zone count still `Some(4)`; clear again → `blocker_count == Some(0)`, dirty, rebuild → `(3,1)` passable and `zone_of((3,0)) == zone_of((3,2))`, `zone_count() == Some(3)`.
   - Stamp rect covering 2×2 cells including water `(2,0)-(3,1)` (both in bounds) succeeds on cells including water, increments counts; clear rect works; verify all 4 counts changed and other counts unchanged.
   - Fail-closed: `stamp_blocker_rect((2,1),(1,1))` inverted x → `Err(InvalidRect)`, snapshot unchanged (`assert_eq!(grid.to_snapshot(), before)`); inverted y; out-of-bounds min.x=-1; max.x=4; max.y=3; empty grid rect invalid. `clear_blocker_rect` on rect containing a zero-count cell (after stamping one cell in a 2-cell rect) → `Err(NoBlocker)` and snapshot unchanged (no partial decrement). Overflow: `PathGrid::from_snapshot` with a 2×2 grid snapshot whose blockers[0] == u32::MAX, dirty false restores Ok; `stamp_blocker_rect((0,0),(1,0))` → `Err(CounterOverflow)` and snapshot unchanged (cell1 still 0); counter-test stamping a different cell `(1,1)` works.
   - Fingerprints (deterministic, on-demand, Rule 32-safe): two separately constructed identical grids have equal `terrain_fingerprint()` and `state_fingerprint()`; empty grid vs non-empty / different terrain / different dimensions produce different `terrain_fingerprint()`; stamping a blocker leaves `terrain_fingerprint()` unchanged but changes `state_fingerprint()`; rebuilding zones / toggling `zones_dirty` does not change either fingerprint; clearing the blocker back to zero restores the original `state_fingerprint()` exactly.

3. `path_grid_canonical_bytes_and_snapshot_roundtrip`:
   - Build 2×2 grid terrain row-major `[Clear, Water, Cliff, Clear]` (`PathGrid::new(2,2, ...)`), single-cell `stamp_blocker_rect((0,0),(0,0))` so blockers `[1,0,0,0]`, zones_dirty true.
   - Assert exact snapshot: `PathGridSnapshot { format_version: 1, width: 2, height: 2, terrain: vec![0,1,2,0], blockers: vec![1,0,0,0], zones_dirty: true }`; assert `grid.to_snapshot()` equals it; JSON `serde_json` roundtrip equality; `PathGrid::from_snapshot(&snap)` Ok and equals `grid` (manual PartialEq auth state); restored snapshot equals snap; initial `zone_of((0,0)) == None` on restored dirty grid; `rebuild_zones()` then `zones_dirty == false`, `zone_of((1,1)) == Some(1)` (only remaining passable cell), blocked/water/cliff cells Some(0), `zone_count() == Some(1)`.
   - Assert canonical bytes exact for dirty state (29 bytes): `[2,0,0,0, 2,0,0,0, 0,1,2,0, 1,0,0,0, 0,0,0,0, 0,0,0,0, 0,0,0,0, 1]` (width u32 2, height u32 2, terrain `[0,1,2,0]`, blockers u32 `[1,0,0,0]`, dirty true).
   - Counter-tests (`assert_ne!` canonical bytes): after `rebuild_zones` (dirty byte 0); after changing terrain cell / blocker / width-height via a second `PathGrid` (e.g. 2×2 all Clear vs base).
   - Versioned JSON: string with `format_version == 1`, `width:0,height:0,terrain:[],blockers:[],zones_dirty:false, "unknown_current":true` deserializes into `PathGridSnapshot` and `from_snapshot` Ok equals empty; string with `format_version == 2` and unknown extra field deserializes (root no deny) then `from_snapshot` returns `Err(InvalidSnapshot)`.

4. `path_grid_snapshot_validation_rejects_corruption`:
   - Base valid snapshot 2×2: `format_version 1, width 2, height 2, terrain [0,1,2,0], blockers [1,0,0,0], zones_dirty false`. Each mutation asserts `mutated != base` then `PathGrid::from_snapshot(&mutated) == Err(PathGridError::InvalidSnapshot)`:
     `format_version += 1`; dims `(0,1)` with matching? use `width=0,height=1,terrain=[],blockers=[]`; `(1,0)`; width `MAX_PATH_GRID_DIMENSION+1` (513) with height 0/terrain empty (dims cap checked first); height 513; terrain len 3 & len 5; blockers len 3 & len 5; terrain code 4; terrain code 255; invalid dims product? both 512×512 valid max; `(512, 513, ...)` rejected dim cap before length; `(0,0)` with non-empty terrain; `(0,0)` with non-empty blockers.
   - Positive counter-tests: empty snapshot restores `PathGrid::empty()`; dirty true snapshot restores with `zones_dirty() == true` and `zone_of` None then after `rebuild_zones` works; inclusive max dimension snapshot `width 512, height 512` with 262,144 Clear terrain codes and blockers zeros (construct via `vec![0_u8; MAX_PATH_GRID_CELLS]` / `vec![0_u32; MAX_PATH_GRID_CELLS]`) restores Ok, `cell_count() == MAX_PATH_GRID_CELLS`, `zone_of((0,0)) == Some(1)`, `zone_of((511,511)) == Some(1)`, `to_snapshot()` equals input; base valid restores and `to_snapshot` equals base.

### Unit tests in `pathfinder.rs` (`#[cfg(test)] mod tests`)

1. `pathfinder_costs_heuristic_and_constants`:
   - Assert `PATHFIND_COST_STRAIGHT == 1_000`, `PATHFIND_COST_DIAGONAL == 1_414`, `MAX_EXPANSIONS_PER_TICK == 30_000`, `MAX_PATH_QUEUE_LEN == 512`, `MAX_PATH_RESULTS == 1_024`, `PATHFINDER_SNAPSHOT_FORMAT_VERSION == 1`.
   - Assert private `octile_heuristic` exact table from section 2 (including symmetry pairs) and monotonicity (larger dx at fixed dy not smaller for samples). (Unit test module can call private fn.)

2. `pathfinder_tie_break_and_optimal_path`:
   - Open 4×3 all-Clear grid; `Pathfinder::new()`; enqueue `PathRequest { unit_id: EntityId::new(0,1), start: (0,0), goal: (2,1) }`; `process_tick(&mut grid, 100)` returns `Ok(used)` with `used == 3` (enough budget) with result `PathResult { unit_id (0,1), start (0,0), goal (2,1), outcome Found, path [(0,0),(1,1),(2,1)], expansions 3 }`; assert `active_request() == None`, `pending_len() == 0`, `result_count() == 1`, `take_result(id) == Some(result)` then `None` and `result_count() == 0`. This proves `(f,h,cell_index)` tie-break: after expanding `(0,0)`, nodes `(1,0)` (f=2414,h=1414,idx1) and `(1,1)` (f=2414,h=1000,idx5) tie on f; deeper `(1,1)` pops first leading to diagonal path instead of via `(1,0)`.
   - Open 2×2 all-Clear: start `(0,0)` goal `(1,1)` → Found path `[(0,0),(1,1)]` (diagonal cost 1414 beats two straights 2000) and `expansions == 2`.
   - No-corner-cut: 2×2 terrain row-major `[Clear, Water, Clear, Clear]` (i.e. `(1,0)` Water, `(0,1)` Clear, `(1,1)` Clear; start `(0,0)`, goal `(1,1)`): result Found path `[(0,0),(0,1),(1,1)]` (diagonal `(0,0)->(1,1)` blocked because orthogonal `(1,0)` is Water), `expansions == 3`. Also 2×2 terrain `[Clear, Water, Water, Clear]` (both orthogonal neighbors Water; start `(0,0)`, goal `(1,1)`) → immediate zone mismatch Unreachable path empty expansions 0.
   - Test functions convert `PathfinderError` with `.map_err(|e| e.to_string())?` (unit tests return `Result<(), String>`); assert `process_tick` `Ok(used)` values exactly and assert the result snapshot `grid_terrain_fingerprint == grid.terrain_fingerprint()` / `grid_state_fingerprint == grid.state_fingerprint()` whenever active exists.

3. `pathfinder_fifo_budget_and_resume_snapshot_parity`:
   - Build a 6×6 grid with a vertical wall Water column x=3 except gap y=5 (rows 0..4 Water at x=3; row 5 Clear); start A `(0,2)` goal `(5,2)` (requires routing around gap, **22 expansions** per deterministic tie-break with closed-node set), B `(0,0)->(5,0)` (**25 expansions**). Clone `base_grid = grid.clone()` before processing. Enqueue request A unit `(0,1)`, then B unit `(1,1)`; `process_tick(&mut grid, 1)` returns `Ok(1)`, `active_request()` is Some with request A (FIFO), `pending_len() == 1` (B still queued); active snapshot fingerprints match current `grid.terrain_fingerprint()` / `grid.state_fingerprint()`; `process_tick(&mut grid, 2)` returns `Ok(2)`, active request remains A (22 expansions needed), pending_len still 1.
   - Zone rebuild on zero budget without restart: `let before_zero = pf.to_snapshot(); grid.stamp_blocker_rect(single cell, single cell)?; grid.clear_blocker_rect(same cell, same cell)?;` (blocker counts back to identical state so `grid.state_fingerprint()` equals active `grid_state_fingerprint`; `zones_dirty() == true`); `process_tick(&mut grid, 0)` returns `Ok(0)`, `grid.zones_dirty() == false`, active state NOT restarted/reset (`pf.to_snapshot() == before_zero`). Also check a dirty grid with no active and queue request triggers zone rebuild on budget 0 without popping queue.
   - Mid-search snapshot continuation: capture `snap = pf.to_snapshot()` after an active search with `expansions > 0`, touched len > 1, open_heap len ≥ 2 (advance with small budget e.g. 3 total if needed); assert active Some and fingerprint fields match grid; JSON serialize/deserialize snap equal; restore B = `Pathfinder::from_snapshot(&grid, &parsed)`; assert `B.to_snapshot() == snap`; canonical bytes equal (write both to writers). Then while A is not idle (`pending_len() > 0 || active_request().is_some()`, loop max 10_000 iterations) call `process_tick(&mut grid, budget_i)` on both with identical cyclic small budgets `[1,2,3,5,7]`; assert returned `Ok(used)` equal each call, `A.to_snapshot() == B.to_snapshot()`, and canonical bytes equal after each call; at end both idle, results equal, every result Found with non-empty path and exact same path, expansions > 0 for routed paths (A expansions **22**, B expansions **25**); verify distinct used values occurred (non-degeneracy) and active was observed mid-flight; `take_result` continuation parity: take result A/B same.
   - Unbudgeted control (PLAN §14.1 line 924): create fresh control `Pathfinder::new()` on `let mut control_grid = base_grid.clone();`, enqueue the same A/B requests, call `process_tick(&mut control_grid, 100_000)` once → `Ok(used)` with total expansions `22 + 25 = 47`; assert control is idle and its final `results` vector equals budgeted A's final `results` vector exactly (outcome, path, expansions per unit), and final canonical bytes equal (same grid state).

4. `pathfinder_grid_mutation_restarts_active_search`:
   - **Grid mismatch is a mutation-free error:** 2×2 all-Clear grid `g2`; enqueue unit `(0,1)` start `(0,0)` goal `(1,1)`; `process_tick(&mut g2, 1)` == `Ok(1)` active Some; capture `pf_before = pf.to_snapshot()` and `g2_before = g2.to_snapshot()`. Create `g_other = PathGrid::new(5, 4, vec![PathTerrain::Clear; 20])?`; stamp one blocker so it is dirty (`zones_dirty() == true`), capture `other_before = g_other.to_snapshot()`. Call `process_tick(&mut g_other, 10)` → `Err(PathfinderError::GridMismatch)`; assert `pf.to_snapshot() == pf_before`, `g2.to_snapshot() == g2_before`, `g_other.to_snapshot() == other_before` (no zone rebuild/restart/mutation on error). Same dimensions different terrain: `g_alt = PathGrid::new(2, 2, vec![Clear, Water, Clear, Clear])?`; process_tick(&mut g_alt, 10) → `Err(GridMismatch)` and both snapshots unchanged.
   - **`enqueue` rejects incompatible grids without wedging (B1 regression):** create grid A 2×1 all Clear and grid B 5×1 all Clear; enqueue on A unit `(0,1)` start `(0,0)` goal `(1,0)`; `process_tick(&mut ga, 1)` == `Ok(1)` active Some. Capture `pf_before = pf.to_snapshot()`, `ga_before = ga.to_snapshot()`, `gb_before = gb.to_snapshot()`. Call `pf.enqueue(&gb, PathRequest { unit_id: EntityId::new(1,1), start: PathCell{x:4,y:0}, goal: PathCell{x:4,y:0} })` (in B bounds but not A) → `Err(PathfinderError::GridMismatch)` and all three snapshots unchanged. Assert `Pathfinder::from_snapshot(&ga, &pf.to_snapshot())` is Ok (restorable on original grid A), and `process_tick(&mut ga, 100)` succeeds/continues on A (not wedged). Also: fresh pathfinder with queue-only request on A start==goal `(1,0)` (5×1 vs 2×1 scenario: use grid A5 5×1, grid B2 2×1) then `enqueue(&B2, valid B2 request)` → Err(GridMismatch) (existing queue out of B2 bounds); results from A5 Found path then enqueue on incompatible smaller grid with incompatible terrain → Err(GridMismatch) before mutation.
   - **Queued/result state must also remain grid-compatible (Rule 32):** (a) 5×1 all-Clear grid A, pathfinder with one stored Found immediate result unit `(0,1)` start==goal `(4,0)` (produce via enqueue+process); call `process_tick` with 2×1 all-Clear grid B → `Err(GridMismatch)` (result out of B bounds), pathfinder snapshot and grid B snapshot unchanged; then `to_snapshot` restores Ok on original grid A. (b) Fresh pathfinder on 5×1 grid A enqueue unit `(0,1)` active on `(0,0)->(1,0)`? To test queued out-of-bounds: on grid A enqueue unit `(0,1)` start `(0,0)` goal `(1,0)` and process budget 1 so it becomes active carrying A's terrain fingerprint; also enqueue unit `(1,1)` valid on A but request start/goal `(4,0)` start==goal; call process_tick with 2×1 grid B → `Err(GridMismatch)` (active fingerprint mismatch / queue bounds), no state/grid mutation. Separate fresh pathfinder with queue-only unit `(0,1)` request start==goal `(4,0)` on 5×1 grid A (never processed): call process_tick with 2×1 grid B → `Err(GridMismatch)` (queued request out of bounds of B); then processing with grid A returns `Ok(0)` and snapshot restores on A. (c) **Result expansion-cap preflight regression (A1 round2):** 4×6 grid A with terrain rows `[Clear,Clear,Clear,Water]`, `[Water,Clear,Clear,Clear]`, `[Water,Clear,Clear,Clear]`, `[Clear,Clear,Water,Clear]`, `[Clear,Water,Clear,Clear]`, `[Clear,Clear,Water,Clear]` (row-major 24 cells); enqueue unit `(0,1)` start `(0,0)` goal `(1,5)`; `process_tick(&mut grid_a, 1_000)` returns `Ok(14)` and result Found with path length 9 and `expansions == 14`. Build `grid_b = PathGrid::new(2, 6, vec![Clear; 12])` (all path cells in bounds and Clear, but `cells=12 < expansions 14`): `Pathfinder::from_snapshot(&grid_b, &pf.to_snapshot()) == Err(InvalidSnapshot)`; `pf.clone().enqueue(&grid_b, valid_b_request)` == `Err(GridMismatch)` and snapshot unchanged; `process_tick(&mut grid_b_clone, 0)` == `Err(GridMismatch)` and both snapshots unchanged; `Pathfinder::from_snapshot(&grid_a, &pf.to_snapshot())` Ok. This guarantees every `Ok` state snapshot-restores on the supplied grid.
   - **Blocker stamp invalidates stale active even on budget 0:** 3×1 all-Clear grid `g3`; enqueue unit `(0,1)` start `(0,0)` goal `(2,0)`; `process_tick(&mut g3, 1)` == `Ok(1)` active Some (expanded start, `(1,0)` open). Capture stale snapshot `stale = pf.to_snapshot(); assert!(stale.active.is_some());` Stamp blocker rect `(1,0)-(1,0)` (`g3.zones_dirty() == true`, state fingerprint changed). `restored = Pathfinder::from_snapshot(&g3, &stale)` must be `Ok` (same terrain fingerprint; stale state fingerprint accepted; structural/terrain validation passes) and `restored.to_snapshot() == stale`. Call `process_tick(&mut g3, 0)` on original → `Ok(0)`; because blockers changed, active restarts immediately: start `(0,0)` and goal `(2,0)` are passable but in different zones (wall splits 3×1 row) → result for unit `(0,1)` is `Unreachable` path empty expansions 0, `active_request() == None`, `pending_len() == 0`, `g3.zones_dirty() == false`; same processing on `restored` gives identical snapshot/canonical bytes/results. Assert no Found path includes `(1,0)`.
   - **Alternate route after blocker stamp:** 3×2 all-Clear grid `g32`; enqueue unit `(0,1)` start `(0,0)` goal `(2,0)`; `process_tick(&mut g32, 1)` == `Ok(1)` active Some; stamp blocker `(1,0)-(1,0)`; `process_tick(&mut g32, 100)` returns `Ok(used)` with `used > 0` (restarted search expansions counted normally) and result Found path starting `(0,0)`, ending `(2,0)`, not containing `(1,0)`, each consecutive step orth/diag adjacent with no step through blocked/wrong-passability cell; compare against a fresh control `Pathfinder::new()` enqueued with same request on the same blocked grid `process_tick(&mut control_grid, 100)` → identical `PathResult` (outcome, path, expansions). Separately on another 3×2 all-Clear grid after `process_tick(&mut grid, 1)`, stamp then clear a single blocker cell (blockers return to zero, `zones_dirty() == true`, `state_fingerprint()` equals active `grid_state_fingerprint`), then continue with the same budget sequence as an uninterrupted twin restored from the same snapshot before the stamp/clear: assert active was NOT restarted/reset (`to_snapshot` matches after budget-0 call) and final results/snapshots/canonical bytes match the uninterrupted twin exactly.

5. `pathfinder_enqueue_capacity_and_immediate_outcomes`:
   - Use the exact 4×3 split grid from the immediate-outcomes bullet below (`[Clear, Clear, Water, Clear]` rows) for all enqueue/immediate cases; `Pathfinder::new()` empty getters (`pending_len()==0`, `result_count()==0`, `active_request()==None`).
   - `enqueue` out-of-bounds start `(4,0)` and goal `(-1,0)` and on empty grid `PathGrid::empty()` → `Err(OutOfBounds)` and snapshot unchanged.
   - Duplicate: enqueue unit (0,1) valid; second within bounds different goal same unit → `Err(DuplicateRequest)` snapshot unchanged; after result produced and before `take_result`, same unit enqueue → DuplicateRequest; after `take_result` → enqueue succeeds Ok.
   - Queue full: on 4×3 grid enqueue 512 distinct units with `start == goal == (0,0)` (immediate-eligible) without processing (budget 0); assert `pending_len() == 512`; 513th distinct valid unit → `Err(QueueFull)` snapshot unchanged; process with budget 1 (all immediate complete with 0 expansions) → returns `used == 0`, pending 0, result_count 512, all Found path `[(0,0)]` expansions 0; `take_result` works on one. Then enqueue another batch of 512 distinct units → allowed total 1024 (results still 512 + queue 512 = 1024); process all with budget 1 → results 1024; now enqueue one more distinct unit → `Err(CapacityExceeded)` (total 1024) snapshot unchanged; after `take_result` one unit → enqueue same/different unit succeeds. (This tests queue cap vs capacity cap and Rule 32 total contract; loops use typed conversions.)
   - Immediate outcomes: use a 4×3 grid whose every row is `[Clear, Clear, Water, Clear]` (Water column x=2 splits left component `x in 0..=1` from right component `x == 3`; flattened row-major `[Clear, Clear, Water, Clear, Clear, Clear, Water, Clear, Clear, Clear, Water, Clear]`):
     - `start == goal` passable `(0,0)` → Found path `[(0,0)]`, expansions 0.
     - blocked start: request start `(2,1)` (Water), goal `(0,0)` → Unreachable empty path expansions 0.
     - blocked goal: request start `(0,0)`, goal `(2,1)` (Water) → Unreachable empty path expansions 0.
     - separate components: request start `(0,0)` (left component), goal `(3,2)` (right component, passable) → Unreachable empty path expansions 0 (distinct zones).
     - enqueue all four with unique unit ids, then `process_tick(&mut grid, 1)` returns `used == 0` (all immediate completions consume zero budget), `pending_len() == 0`, `active_request() == None`, `result_count() == 4`; assert each exact `PathResult` fields and `take_result`.
   - Enqueue into active state counts duplicate/cap correctly: while active exists with unit U, enqueue another request distinct unit allowed if total < cap; enqueue same U → DuplicateRequest.

6. `pathfinder_canonical_bytes_match_layout`:
   - Empty Pathfinder: `CanonicalWriter` bytes exact `[0,0,0,0, 0, 0,0,0,0]` (9 bytes); assert `to_snapshot()` equals `PathfinderSnapshot { format_version: 1, queue: vec![], active: None, results: vec![] }`.
   - Queue-only: grid 5×5 all Clear; enqueue `PathRequest { unit_id: EntityId::new(5,2), start: PathCell{x:1,y:2}, goal: PathCell{x:3,y:4} }`; exact canonical bytes 33 bytes: `[1,0,0,0, 5,0,0,0, 2,0,0,0, 1,0,0,0, 2,0,0,0, 3,0,0,0, 4,0,0,0, 0, 0,0,0,0]`; snapshot queue exact and active None/results empty.
   - Result Found: fresh pathfinder on 3×3 all Clear; enqueue unit `EntityId::new(1,1)`, start `(2,2)`, goal `(2,2)`; `process_tick(grid, 1)` returns `Ok(0)`; result Found path `[(2,2)]` expansions 0; canonical bytes exact 50 bytes: `[0,0,0,0, 0, 1,0,0,0, 1,0,0,0, 1,0,0,0, 2,0,0,0, 2,0,0,0, 2,0,0,0, 2,0,0,0, 1, 0,0,0,0, 1,0,0,0, 2,0,0,0, 2,0,0,0]`. (Queue len 0, active false, results len 1, unit slot1/gen1, start (2,2), goal (2,2), outcome Found tag1, expansions 0, path len1, path cell (2,2).) Assert snapshot result exact and JSON roundtrip; `from_snapshot` equals snapshot.
   - Result Unreachable: 2×2 grid with `(1,1)` Water (`terrain [Clear, Clear, Clear, Water]`), enqueue unit `EntityId::new(2,1)` start `(0,0)` goal `(1,1)`; process budget 1 returns `Ok(0)`; result Unreachable path empty expansions 0; canonical bytes exact 42 bytes: `[0,0,0,0, 0, 1,0,0,0, 2,0,0,0, 1,0,0,0, 0,0,0,0, 0,0,0,0, 1,0,0,0, 1,0,0,0, 2, 0,0,0,0, 0,0,0,0]` (queue 0; active false; results len 1; unit slot2/gen1; start (0,0); goal (1,1); outcome tag 2; expansions 0; path len 0). Wait count: queue4+active1+resultslen4 =9; result 8+8+8+1+4+4 =33; total42. Good.
   - **Exact active-search canonical layout (B2/A2):** on a 2×2 all-Clear grid, enqueue unit `EntityId::new(5,2)` start `(0,0)` goal `(1,1)`; `process_tick(&mut grid, 1)` == `Ok(1)` leaves active expansions 1, closed start, open nodes cells 1,2,3 with heap array order `[3,2,1]`. Hand-assemble the complete expected canonical byte vector (125 bytes) independently:
     - queue len 0 `[0,0,0,0]` (offset 0..4)
     - active presence true `[1]` (offset 4)
     - request (offset 5..29): slot 5 `[5,0,0,0]`, gen 2 `[2,0,0,0]`, start x/y `[0,0,0,0]`×2, goal x/y `[1,0,0,0]`×2
     - `grid_terrain_fingerprint.to_le_bytes()` (offset 29..37)
     - `grid_state_fingerprint.to_le_bytes()` (offset 37..45)
     - expansions 1 `[1,0,0,0]` (offset 45..49)
     - touched count 4 `[4,0,0,0]` (offset 49..53)
     - 4 touched records sorted ascending (13 bytes each, offset 53..105): cell 0 `[0,0,0,0]`,`[0,0,0,0]`,parent `[255,255,255,255]`,closed `[1]`; cell 1 `[1,0,0,0]`,g 1000 `[232,3,0,0]`,parent 0 `[0,0,0,0]`,closed `[0]`; cell 2 `[2,0,0,0]`,`[232,3,0,0]`,`[0,0,0,0]`,`[0]`; cell 3 `[3,0,0,0]`,g 1414 `[134,5,0,0]`,parent 0 `[0,0,0,0]`,closed `[0]`
     - heap count 3 `[3,0,0,0]` (offset 105..109), heap entries cell indices in heap array order `[3,0,0,0],[2,0,0,0],[1,0,0,0]` (offset 109..121)
     - results len 0 `[0,0,0,0]` (offset 121..125)
     Assert `w.as_slice().len() == 125`, exact byte equality (`assert_eq!`), explicit offset assertions (`bytes[4] == 1`, terrain fingerprint bytes at 29..37, state fingerprint bytes at 37..45 before expansions at 45..49), and that the 4 touched records appear in ascending cell-index order. Assert `to_snapshot()` active fields semantically; then `from_snapshot(&grid, &snap)` restores equal snapshot and identical canonical bytes.
   - Non-tautological counter-tests: active mid-search canonical bytes differ from queue-only and from empty (`assert_ne!`); reordering two queued requests changes bytes (`assert_ne!`); changing result outcome/path/expansions changes bytes (build separate valid Found vs Unreachable/other path); swapping/altering any single active field (e.g. compare with active from budget 2 or different goal) changes active canonical bytes.

7. `pathfinder_snapshot_validation_rejects_corruption`:
   - Construct rich valid base via public API: grid 5×4 all Clear (20 cells width 5 height 4); Pathfinder with requests in FIFO order: unit `(0,1)` start==goal `(0,0)`, unit `(3,1)` start `(0,0)` goal `(1,1)` (Found path len2), unit `(1,1)` start `(0,0)` goal `(4,3)` long active, unit `(2,1)` pending request start `(0,0)` goal `(4,0)`; all enqueued before processing; `process_tick(&mut grid, 4)` returns `Ok(4)` → results for unit0 and unit3, active for unit1 with expansions 2 and open_heap len ≥ 2, queue contains unit2. Assert base invariants: `results.len() == 2`, `queue.len() == 1`, active Some with `grid_terrain_fingerprint == grid.terrain_fingerprint()` and `grid_state_fingerprint == grid.state_fingerprint()`, `to_snapshot()` exact shape; `from_snapshot(&grid, &base_snap)` Ok and `to_snapshot()` equals base_snap; JSON roundtrip equals; canonical bytes equal after restore.
   - Use helper `assert_invalid(mutated, label)` asserting `mutated != base_snap` and `Pathfinder::from_snapshot(&grid, mutated) == Err(PathfinderError::InvalidSnapshot)`.
   - Mutations (all listed required):
     - Directly clone the rich `base_snap` and mutate `format_version += 1`; assert `mutated != base_snap` and `from_snapshot(&grid, &mutated) == Err(InvalidSnapshot)` (not only through the empty JSON fixture).
     - `queue` cleared vs base? (valid alternative, not invalid); invalid: add 513 queue requests with unique unit ids beyond base? Easier create `queue_cap` snapshot from empty base with queue of `MAX_PATH_QUEUE_LEN + 1 = 513` valid requests unique unit ids start==goal `(0,0)` → invalid (queue cap); `results_cap` snapshot with `MAX_PATH_RESULTS + 1 = 1025` sorted unique Found immediate results → invalid (results cap); `total_cap` snapshot with queue 512 unique requests + results 513 unique results (total 1025 > 1024) and no active → invalid (total cap; both individual caps satisfied: queue 512 ≤ 512, results 513 ≤ 1024). Each assert != base and invalid.
     - Queue request out of bounds (`queue[0].start.x = width as i32 + 0` = 5; mutated != base; invalid).
     - Active request out of bounds (`active.request.goal.y = height as i32` = 4; invalid).
     - Duplicate unit id: queue[0].unit_id = results[0].unit_id; active.request.unit_id = results[1].unit_id; second queue request same as first (push duplicate if needed; base queue len1 so set queue[0] unit to results unit or set results unit duplicate); simpler: set `queue[0].unit_id` to `active.request.unit_id` (duplicate queue/active) → invalid; set `results[1].unit_id = results[0].unit_id` → unsorted/duplicate invalid.
     - Results unsorted: swap `results[0]` and `results[1]` (mutated != base because unit ids differ) → invalid.
     - Result corruptions on results[0] (immediate start==goal `(0,0)` Found path `[(0,0)]`):
       - `path.clear()` (Found empty) invalid;
       - `outcome = Unreachable` with non-empty path invalid;
       - `start.x = -1` (out of bounds) invalid;
       - `expansions = cells_u32 + 1` (21) invalid;
       - `path = vec![PathCell{x:0,y:0}, PathCell{x:0,y:1}]` with goal left unchanged at `(0,0)` → last != goal invalid (mutated != base). (The valid variant with goal changed to `(0,1)` is a positive counter-test below.)
       - `path = vec![PathCell{x:0,y:0}, PathCell{x:2,y:2}]` (gap) with goal set `(2,2)` (so start/goal match but step non-adjacent) invalid; guard mutated != base.
       - `path = vec![PathCell{x:0,y:0}, PathCell{x:0,y:0}]` with goal `(0,0)` (duplicate/zero step) invalid.
       - `path = vec![PathCell{x:0,y:0}; cells + 1]` (len > cells) invalid (cap before allocation).
       - For results[1] (path `[(0,0),(1,1)]` Found): set `path = vec![PathCell{x:0,y:0}, PathCell{x:0,y:0}, PathCell{x:1,y:1}]` (duplicate interior cell, first start last goal) invalid.
       - **Expansions/outcome consistency fixtures (B2 round2):** on 4×1 all-Clear grid: (1) result-only Found result unit `(0,1)` start `(0,0)` goal `(3,0)` path `[(0,0),(1,0),(2,0),(3,0)]` expansions 0 → invalid (`expansions < path.len()`); (2) Found start==goal `(0,0)` path `[(0,0)]` expansions 1 → invalid (immediate must be 0); (3) Unreachable start `(0,0)` goal `(3,0)` path empty expansions 1 → invalid (Unreachable must be 0); positive counter-tests on same grid: Found start `(0,0)` goal `(3,0)` path `[(0,0),(1,0),(2,0),(3,0)]` expansions 4 restores Ok; Found immediate start==goal `(2,0)` path `[(2,0)]` expansions 0 restores Ok; Unreachable start `(0,0)` goal `(3,0)` path empty expansions 0 restores Ok.
     - Active corruptions:
       - `touched` clear → invalid (start missing);
       - `touched` swap first two entries (len ≥ 2) → unsorted invalid;
       - `touched[1].cell_index = touched[0].cell_index` → duplicate/non-strict invalid;
       - `touched[0].cell_index = cells_u32` → out of range invalid;
       - `touched[0].g_score = u32::MAX` → sentinel invalid (start g != 0);
       - find first touched record with `parent != u32::MAX && cell_index != start_cell` (non-start) and increment its `g_score` by 1 → parent cost mismatch invalid (`g_score` small, `+ 1` cannot overflow);
       - `active.expansions += 1` (closed count mismatch; ensure ≤ cells? 3 ≤ 20) invalid;
       - flip `closed` of a touched open node (find record with `closed == false`; set true) → XOR invalid; flip a closed record to false → XOR invalid;
       - `active.open_heap.clear()` → non-empty/heap set invalid;
       - `active.open_heap[0] = cells_u32` → out of range invalid;
       - `active.open_heap.push(active.open_heap[0])` → duplicate heap cell invalid (need clone first value to avoid borrow issues);
       - `active.open_heap.swap(0, 1)` → heap property violation invalid (base open_heap len ≥2 asserted);
       - remove a heap element while keeping touched unchanged (e.g. `open_heap.pop()`; if base len≥2 then popped node open in touched but not in heap → XOR invalid; assert mutated != base);
       - `active.open_heap = vec![]` plus clear? already empty heap case.
       - `active.open_heap` contains an in-range cell not present in `touched`: mutate `active.open_heap[0]` to the first `cell_index < cells_u32` absent from `active.touched` (find via loop; assert found) → explicit `g_dense[heap_cell] != u32::MAX` check rejects InvalidSnapshot.
       - `active.request.goal = active.request.start` (equal start/goal active) → InvalidSnapshot; assert mutated != base.
       - `active.grid_terrain_fingerprint ^= 1` → InvalidSnapshot (binding rejected).
       - **Closed child with open parent fixture (B1 round2):** on 4×1 all-Clear grid, construct `PathfinderSnapshot` with active request unit `(0,1)` start `(0,0)` goal `(3,0)`, `grid_terrain_fingerprint = grid.terrain_fingerprint()`, `grid_state_fingerprint = grid.state_fingerprint()`, `expansions: 2`, `touched: [{cell_index:0,g_score:0,parent:u32::MAX,closed:true},{cell_index:1,g_score:1000,parent:0,closed:false},{cell_index:2,g_score:2000,parent:1,closed:true}]`, `open_heap: vec![1]`, queue/results empty. All other structural checks pass (parent costs, XOR, closed_count 2, heap prop single, terrain Clear) except cell 2 is closed while its parent cell 1 is still open → must reject `InvalidSnapshot`. Valid counter-fixture: same but touched cell 2 closed false/open and open_heap `[2,1]`? Simpler base valid rich snapshot covers positive; or constructed valid state from public API with budget 2.
       - `touched` start record: find record with `cell_index == 0` (start of long request) and set `parent = u32::MAX - 1` (out-of-range parent) → InvalidSnapshot; another mutation set start `g_score = 1` → InvalidSnapshot; another set start `parent = 0` (self-parent) if start idx=0 → InvalidSnapshot.
       - **`goal_closed` otherwise-valid fixture:** on a separate 4×2 all-Clear grid, construct `PathfinderSnapshot { format_version: 1, queue: vec![], active: Some(ActivePathSearchSnapshot { request: PathRequest { unit_id: EntityId::new(0,1), start: PathCell{x:0,y:0}, goal: PathCell{x:1,y:0} }, grid_terrain_fingerprint: grid4x2.terrain_fingerprint(), grid_state_fingerprint: grid4x2.state_fingerprint(), expansions: 2, touched: vec![ {cell_index:0,g_score:0,parent:u32::MAX,closed:true}, {cell_index:1,g_score:1000,parent:0,closed:true}, {cell_index:2,g_score:2000,parent:1,closed:false}, {cell_index:4,g_score:1000,parent:0,closed:false}, {cell_index:5,g_score:1414,parent:0,closed:false}, {cell_index:6,g_score:2414,parent:1,closed:false} ], open_heap: vec![5,4,2,6] }), results: vec![] }` (cell 6 `(2,1)` supplies the remaining legal neighbor of closed cell 1 so frontier completeness passes); every structural check (sorted touched, parent cost, XOR open/closed, closed_count=2, start closed, frontier completeness, f-order, heap property priorities `(2414,1000,5) <= (2414,1414,4)`, `(2414,1000,5) <= (3000,1000,2)`, `(2414,1414,4) <= (3828,1414,6)`, terrain Clear) passes except goal cell_index 1 is closed → must reject `InvalidSnapshot` (assert snapshot != base_snap).
       - **Terrain corruptions (immutable terrain validation):** using a 2×2 `grid_water` with terrain row-major `[Clear, Water, Clear, Clear]`: (a) result-only snapshot with `results: [PathResult { unit_id (0,1), start (0,0), goal (1,0), outcome Found, path [(0,0),(1,0)], expansions 0 }]`, queue empty/active None → `from_snapshot(&grid_water, &snap) == Err(InvalidSnapshot)` (path cell Water); (b) result-only snapshot Found path `[(0,0),(1,1)]` start `(0,0)` goal `(1,1)` on same grid_water → invalid because diagonal orthogonal `(1,0)` is Water (even though endpoints Clear); (c) active fixture on `grid_water_active` 2×2 with terrain `[Clear, Clear, Water, Clear]` (cell index 2 = (0,1) Water): `active: Some(ActivePathSearchSnapshot { request start (0,1) goal (1,0), grid_terrain_fingerprint: grid_water_active.terrain_fingerprint(), grid_state_fingerprint: grid_water_active.state_fingerprint(), expansions: 0, touched: [{cell_index:2,g_score:0,parent:u32::MAX,closed:false}], open_heap: vec![2] })` → invalid (start/touched terrain Water); also mutate base active touched record's cell_index to a Water cell? Covered by fixture/fingerprint mismatch; both reject.
       - **Matching-state-fingerprint blocked-cell corruption (R3):** 3×1 all-Clear grid `g3`; stamp blocker on `(1,0)` (so blockers `[0,1,0]`, `state_fingerprint` current blocked state). Construct snapshot with `active: Some(ActivePathSearchSnapshot { request unit (0,1) start (0,0) goal (2,0), grid_terrain_fingerprint: g3.terrain_fingerprint(), grid_state_fingerprint: g3.state_fingerprint(), expansions: 1, touched: [{cell_index:0,g_score:0,parent:u32::MAX,closed:true},{cell_index:1,g_score:1000,parent:0,closed:false}], open_heap: vec![1] })`, queue/results empty. Structural/terrain checks pass (all terrain Clear; parent cost/XOR/closed_count/heap valid) but `state_matches == true` and touched cell 1 is not `is_ground_passable` (blocked) → `from_snapshot(&g3, &snap) == Err(InvalidSnapshot)`. Positive counter-test: same snapshot with `grid_state_fingerprint` set to a stale different value (e.g. `g3.state_fingerprint() ^ 1` and untouched grid `g3_unblocked`? Better: build active on unblocked grid state, then stamp blocker and restore with stale fingerprint; covered by grid mutation test; here also assert changing state fingerprint away from `g3.state_fingerprint()` makes fixture `Ok` with `g3` only if request start/goal passable and touched terrain Clear; yes touched cell1 Clear terrain, structural valid, stale fingerprint accepted → `from_snapshot(&g3, &snap)` Ok; process_tick will restart).
       - **Matching-state-fingerprint disconnected active corruption (round-3 B1):** 3×1 grid `[Clear, Water, Clear]`; active snapshot request unit `(0,1)` start `(0,0)` goal `(2,0)`, `grid_terrain_fingerprint = grid.terrain_fingerprint()`, `grid_state_fingerprint = grid.state_fingerprint()`, `expansions: 0`, `touched: [{cell_index:0,g_score:0,parent:u32::MAX,closed:false}]`, `open_heap: [0]`, queue/results empty. All other structural/terrain/state_matches checks pass but start and goal are not 4-connected through ground-passable cells → `from_snapshot(&grid, &snap) == Err(InvalidSnapshot)`. Positive counter-test: same snapshot with stale `grid_state_fingerprint = grid.state_fingerprint() ^ 1` restores Ok (stale active allowed) and `process_tick(&mut grid, 10)` returns Ok(0) recording `Unreachable` path empty `expansions == 0` (restart immediate), after which snapshot restores Ok on grid.
       - **Closed-f exceeds open-f corruption (final-verify B1):** 3×3 all-Clear grid; active request unit `(6,1)` start `(0,0)` goal `(2,2)`, matching fingerprints, `expansions: 5`, `open_heap: [8]`, `touched` sorted `[{0,g=0,parent=MAX,closed=true}, {1,g=1000,parent=0,closed=true}, {2,g=2000,parent=1,closed=true}, {4,g=4000,parent=5,closed=true}, {5,g=3000,parent=2,closed=true}, {8,g=4000,parent=5,closed=false}]`; all parent/closed/XOR/heap/connectivity/terrain checks pass but closed cell 4 has f=4000+1414=5414 while open goal cell 8 has f=4000 → `from_snapshot == Err(InvalidSnapshot)`. Positive counter: existing valid base restores; plus `xor_valid` built via public API on 3×1 all-Clear grid start `(0,0)` goal `(2,0)` with `process_tick(..., 2)` (touched start closed g0, cell1 closed g1000 parent0, cell2 open g2000 parent1, open_heap `[2]`, expansions2) restores Ok.
       - **Defensive `expand_node` reconstruction mismatch (final-verify B2):** on 2×1 all-Clear grid construct `ActiveSearch` directly with request unit `(9,1)` start `(0,0)` goal `(1,0)`, `expansions: 0`, `g_score: [0,1000]`, `parent: [NO_PARENT, NO_PARENT]`, `closed: [false,false]`, `heap: [1]`, `heap_pos: [NO_HEAP_INDEX,0]`; call `expand_node(&mut active, &grid)` → returns `Some(PathResult { outcome: Unreachable, path: [], expansions: 0 })` satisfying `result_outcome_consistent(&result, 2) == true` (no nonzero-expansion defensive Unreachable).
       - **Nested `unit_id` unknown fields (round-3 B2):** deserialize `PathRequest` JSON `{"unit_id":{"slot":0,"generation":1,"extra":true},"start":{"x":0,"y":0},"goal":{"x":0,"y":0}}` → serde error; deserialize `PathResult` JSON with same `unit_id` object plus valid fields/outcome/empty-ish path → serde error; valid JSON without extra fields deserializes Ok (counter-test).
       - **Test strength isolation (final-verify B3):** result path wrong-end/gap/duplicate/zero-step invalid fixtures use `results[1]` (the non-immediate result) with consistent `expansions` (wrong-end: `path [(0,0),(0,1)]`, goal unchanged `(1,1)`, exp 2; gap: goal `(2,2)`, path `[(0,0),(2,2)]`, exp 2; duplicate/zero-step: path `[(0,0),(0,0),(1,1)]`, exp 3) so `result_outcome_consistent` passes and `validate_found_path` rejects the targeted structural rule; `active_touched_oob` mutates the **last** touched record `cell_index = cells_u32` so sorted-strict passes and bounds rejects; XOR direction fixtures use the API-derived 3×1 `xor_valid` base: `open_closed` appends closed cell 1 to `open_heap` (`[2,1]`) so cell 1 is closed yet still in heap (heap property `(2000,0,2) <= (2000,1000,1)`, f-order, frontier completeness/parent/count all pass; XOR rejects alone); `closed_open` sets touched cell 1 `closed = false` and `expansions = 1` (rejected by XOR and later parent-closed; both assert `mutated != xor_valid` and `InvalidSnapshot`).
       - **Additional final-verify test isolation + frontier fixtures:** (a) matching-state blocked touched-cell guard isolated on 3×2 all-Clear grid with blocker at `(1,0)` (start/goal still 4-connected via row 1): request `(0,0)->(2,0)`, matching fingerprints, `expansions: 1`, `touched` sorted `[{0,g=0,parent=MAX,closed=true}, {1,g=1000,parent=0,closed=false}, {3,g=1000,parent=0,closed=false}]`, `open_heap: [1,3]`; closed start's only legal passable neighbor `(0,1)` (cell 3) is present, start/goal connected, f-order/parent/XOR/heap pass, but touched cell 1 is ground-blocked under `state_matches` → `InvalidSnapshot` (touched-passability guard rejects alone). (b) heap-cell-not-in-touched guard isolated by appending an in-range cell index absent from `touched` to base active `open_heap` (keeping all touched heap cells in place so XOR passes; explicit `g_dense[heap_cell] != u32::MAX` rejects). (c) frontier-completeness fixture on 4×2 grid terrain rows `[Clear,Clear,Clear,Clear]`, `[Clear,Water,Water,Water]` (row-major 8 cells): request `(0,0)->(3,0)`, matching fingerprints, `expansions: 1`, `touched: [{0,g=0,parent=MAX,closed=true}, {4,g=1000,parent=0,closed=false}]`, `open_heap: [4]`; omits legal neighbor cell 1 `(1,0)` → `InvalidSnapshot`. Positive counter same with `touched` `[0 closed, 1 open g1000 parent0, 4 open g1000 parent0]` and `open_heap: [1,4]` restores Ok (assert fixture != missing). (d) closed-edge relaxation fixture on 3×3 all-Clear grid (goal `(1,0)`): request `(0,0)->(1,0)`, matching fingerprints, `expansions: 3`, `open_heap: [1,2,5,6,7,8]`, `touched` sorted indices `0..=8` with `{0,g=0,parent=MAX,closed=true}, {1,g=3000,parent=4,closed=false}, {2,g=3414,parent=4,closed=false}, {3,g=1000,parent=0,closed=true}, {4,g=2000,parent=3,closed=true}, {5,g=3000,parent=4,closed=false}, {6,g=2000,parent=3,closed=false}, {7,g=3000,parent=4,closed=false}, {8,g=3414,parent=4,closed=false}`: parents/heap/frontier/closed-count/f-order all pass, but closed start 0 can reach open goal 1 for cost 1000 while `g[1]=3000` → `InvalidSnapshot` via closed-edge relaxation check.
       - active on empty grid: construct `PathfinderSnapshot` with format 1, queue empty, active copied from base? active touched indices valid for 20 cells >0; pass grid `PathGrid::empty()` to from_snapshot → cells 0, touched len 1 > cells or bounds invalid; assert invalid. Also active request cells out of bounds on empty grid; base active request start (0,0) out of bounds; invalid.
   - Positive counter-tests: base restores equal; empty snapshot `PathfinderSnapshot { format_version: 1, queue: [], active: None, results: [] }` restores empty on grid and on empty grid; snapshot with queue only restores; snapshot with results only restores; snapshot with valid 2-cell Found result `start (0,0), goal (0,1), path [(0,0),(0,1)], expansions 0` on base all-Clear grid restores Ok; snapshot with active valid mid-search restores; snapshot with active `grid_state_fingerprint` changed to an arbitrary stale value restores Ok (state fingerprint may be stale; process_tick restarts); JSON with unknown extra root field at current version deserializes and restores Ok; JSON with `format_version = PATHFINDER_SNAPSHOT_FORMAT_VERSION + 1` + unknown field deserializes (root no deny) then from_snapshot rejects InvalidSnapshot; nested `PathRequest` JSON with unknown field rejected by serde (deny_unknown_fields).

### Integration tests in `crates/lc-sim/tests/p2c_pathfinder.rs`

Helper pattern: build `PathGrid` / `Pathfinder` through their public APIs; for World tests populate `WorldSnapshot` fields `path_grid` / `pathfinder` from their value snapshots then `World::from_snapshot`; use `serde_json` dev-dep; no `std::fs`/floats. Use `EntityId::new` unique ids; guard every negative mutation with `assert_ne!(mutated, base)`.

1. `p2c_world_snapshot_and_hash_cover_path_grid_and_pathfinder`:
   - `World::new(7, 4, 1_000)`: snapshot format version `SNAPSHOT_FORMAT_VERSION == 4`; `path_grid` snapshot equals `PathGrid::empty().to_snapshot()` (format 1, width/height 0, terrain/blockers empty, zones_dirty false); `pathfinder` snapshot equals `Pathfinder::new().to_snapshot()` (format 1, queue empty, active None, results empty); queries `world.path_grid().cell_count() == 0`, `world.pathfinder().pending_len() == 0`, `result_count() == 0`, `active_request() == None`.
   - Build 5×4 grid with obstacle pattern (e.g. row-major terrain includes Water wall with gap) and `Pathfinder`: enqueue immediate result unit0 start==goal; enqueue long request unit1; apply `process_tick(&mut grid, 2)` returning `Ok(used)` to create partial active search expansions >=1 plus at least one result; enqueue pending unit2; set `snap.path_grid = grid.to_snapshot(); snap.pathfinder = pf.to_snapshot()`; `World::from_snapshot(&snap)` Ok; `world.to_snapshot() == snap`; JSON string roundtrip equals; queries match `grid`/`pf` snapshots and `pending_len`, `active_request`, `result(unit0)`; assert active snapshot fingerprints match grid. Also assert dirty grid snapshot accepted via `World::from_snapshot`: mutate `snap.path_grid.zones_dirty = true` (terrain/blockers unchanged; active fingerprints still valid) → restore Ok, `world.path_grid().zones_dirty() == true`. Assert hash differs from empty world hash.
   - Hash sensitivity (each mutation `assert_ne!(mutated, snap)`, `World::from_snapshot` Ok, `hash_state` differs from base world hash): (a) change a Water terrain cell to Cliff (both non-Clear so active/result terrain legality remains valid) and if active exists set its `grid_terrain_fingerprint` to `PathGrid::from_snapshot(&mutated.path_grid)?.terrain_fingerprint()` (required for valid binding; mutated != snap because terrain and fingerprint both change; restore Ok); (b) change blocker count of cell 0 from 0→1 (active state fingerprint may remain stale; valid; restore Ok); (c) toggle `zones_dirty` (valid); (d) append a valid pending request with new unique unit id (valid capacity); (e) replace pathfinder snapshot with one advanced by one more expansion on same grid/requests: restore `pf2 = Pathfinder::from_snapshot(&grid, &base_pf_snapshot)?`, clone grid, call `process_tick(&mut grid2, 1)` → `Ok(1)`, set `mutated.pathfinder = pf2.to_snapshot()` (grid unchanged; mutated != base because active advances; restore Ok); (f) remove stored result from a cloned pathfinder snapshot results vec preserving sorted order (valid snapshot; restore Ok). Assert empty world hash differs from base and each mutation hash differs.

2. `p2c_world_hash_matches_manual_canonical_bytes`:
   - Construct grid `PathGrid::new(2,1, vec![PathTerrain::Clear, PathTerrain::Water])` Ok; `Pathfinder::new()`; enqueue `PathRequest { unit_id: EntityId::new(0,1), start: PathCell{x:0,y:0}, goal: PathCell{x:1,y:0} }` Ok (goal water allowed by enqueue bounds check). Set `let mut snap = World::new(42,2,100).to_snapshot(); snap.path_grid = grid.to_snapshot(); snap.pathfinder = pf.to_snapshot(); let world = World::from_snapshot(&snap)...; assert_eq!(world.to_snapshot(), snap);`.
   - Manually assemble expected canonical bytes without calling production canonical/snapshot helpers for expected bytes (like p2b test): arena empty `[0,0,0,0]`×2 (8); components slot count `[0,0,0,0]` (4); partition cell count `[0,0,0,0]` (4); path_grid bytes: width `[2,0,0,0]`, height `[1,0,0,0]`, terrain `[0,1]`, blockers 8 zeros `[0,0,0,0, 0,0,0,0]`, dirty `[0]` (19); pathfinder bytes: queue len `[1,0,0,0]`, request unit slot `[0,0,0,0]`, gen `[1,0,0,0]`, start `[0,0,0,0, 0,0,0,0]`, goal `[1,0,0,0, 0,0,0,0]`, active `[0]`, results len `[0,0,0,0]` (33); world scalars: tick 8 zeros, seed 42 LE u64, 4× rng words from `LogicRng::from_seed(42).state()`, treasuries len `[2,0,0,0]` + credits `[100,0,0,0]` twice, pending command count `[0,0,0,0]`, applied u64 zeros 8, rejected u64 zeros 8. Assert `expected.len() == 148` and `world.hash_state() == xxhash64(0x4C43_2026_0001_0001, &expected)`.
   - Non-tautological counter: assemble `expected_empty` independently (do NOT derive it by deleting the 19-byte non-empty grid and 33-byte queue from `expected`; that would leave 96 bytes): empty arena 8 + empty components 4 + empty partition 4 + **empty path-grid canonical bytes `[0,0,0,0, 0,0,0,0, 0]` (9 bytes: width 0, height 0, dirty false)** + **empty pathfinder canonical bytes `[0,0,0,0, 0, 0,0,0,0]` (9 bytes: queue 0, active false, results 0)** + world scalars (tick 8 + seed 8 + rng 32 + treasuries 12 + pending 4 + applied 8 + rejected 8 = 80) = **114 bytes**; assert `expected_empty.len() == 114`, `World::new(42,2,100).hash_state() == xxhash64(0x4C43_2026_0001_0001, &expected_empty)`, and it differs from the 148-byte non-empty world hash. Do not call production canonical/snapshot helpers for expected bytes; hand-assembled only.

3. `p2c_world_snapshot_validation_rejects_pathfinder_inconsistency`:
   - Base valid world snapshot with non-empty grid (e.g. 4×3 with Water), pathfinder containing queue/active/result (construct via public APIs like test 1), world from_snapshot Ok; `assert_invalid(mutated)` asserts `mutated != base` and `World::from_snapshot(mutated).is_err()` (SnapshotError):
     - old world `format_version = 3`;
     - `path_grid.format_version += 1`;
     - `pathfinder.format_version += 1`;
     - path_grid bad dims (`width = 0, height = 1`), bad terrain length (`terrain.pop()`), invalid terrain code (`terrain[0] = 4`), width/height mismatch lengths;
     - pathfinder queue request out of bounds relative to world grid (`queue[0].start.x = width_i32`, e.g. 4);
     - pathfinder active touched cell_index = world grid cell count (`cells_u32`, e.g. 12) out of range;
     - pathfinder snapshot queue cap exceeded (`queue.len() == MAX_PATH_QUEUE_LEN + 1 == 513` valid requests on grid; construct snapshot from base by replacing queue with 513 unique valid start==goal requests and active None/results empty; mutated != base; `World::from_snapshot` rejects);
     - pathfinder active request out of bounds (`active.request.goal.y = height_i32`);
     - pathfinder result path invalid (e.g. clear result path on a Found result) — unit-level covers, cross-check one through `World::from_snapshot`;
     - pathfinder active `grid_terrain_fingerprint ^= 1` (binding mismatch rejected via pathfinder snapshot validation);
     - pathfinder `format_version += 1` already above plus `queue.len() == MAX_PATH_QUEUE_LEN + 1` and active out-of-bounds checks ensure World propagates pathfinder errors as `SnapshotError`.
   - Positive counter-tests: base restore Ok; dirty grid snapshot (zones_dirty true) restore Ok; empty grid + empty pathfinder restore Ok; JSON roundtrip of base Ok; `owner`/entity validations remain unaffected (a valid coupled snapshot with path grid/pathfinder accepted).

4. `p2c_world_mid_pathfinding_snapshot_continuation_matches_uninterrupted_ticks`:
   - Build 6×6 grid with obstacle wall/gap as in pathfinder test; enqueue requests in this explicit FIFO order: (1) immediate C unit `(2,1)` start==goal `(0,0)`, (2) routed A unit `(0,1)` start `(0,2)` goal `(5,2)`, (3) routed B unit `(1,1)` start `(0,0)` goal `(5,0)`; call `process_tick(&mut grid, 3)` → `Ok(3)`: C completes immediately with 0 expansions, A becomes active and consumes all 3 expansions (22 expansions needed), B remains queued. Assert active Some with active request unit A and `active.expansions == 3`, active grid fingerprints match current `grid.terrain_fingerprint()` / `grid.state_fingerprint()`, results contains C only, queue contains B only (`pending_len() == 1`), active open_heap non-empty.
   - Build `base = World::new(321, 4, 500).to_snapshot(); base.path_grid = grid.to_snapshot(); base.pathfinder = pf.to_snapshot();` restore world A from `base`; JSON serialize/deserialize `base` to `parsed`; restore world B from `parsed`; assert hashes equal, snapshots equal.
   - Capture `active_before = world_a.to_snapshot().pathfinder.active.clone(); assert!(active_before.is_some())`; `results_before = world_a.to_snapshot().pathfinder.results.clone(); assert_eq!(results_before.len(), 1)`; `grid_before = world_a.to_snapshot().path_grid.clone()`.
   - Step both worlds 40 ticks (World budget 30,000/tick; routed A/B complete within first tick or so) with identical scripted `SimCommand` enqueueing (GrantCredits every 7, SpendCredits every 11, invalid player 99 every 97) each tick; after every tick assert `hash_state` equal and `to_snapshot` equal; assert tick ends at 40; assert final `pathfinder().active_request() == None`, `pending_len() == 0`, results contain Found results for A/B/C (3 results sorted by unit_id) with exact same non-empty paths in both worlds, `path.first()/last()` match each request start/goal; assert at least one post-step hash differs from the initial hash and distinct hashes across ticks ≥2; assert `world_a.to_snapshot().path_grid == grid_before` (unchanged, zones_dirty false); assert `world_a.to_snapshot().pathfinder != base.pathfinder` (advanced).
   - Negative: from `parsed`, mutate `pathfinder.format_version += 1` and path_grid format version → rejected (guard !=).

5. `p2c_world_step_tick_rebuilds_dirty_zones_and_processes_requests`:
   - Build 5×4 all-Clear grid; enqueue unit U start `(0,0)` goal `(4,3)`; stamp blocker rect single cell `(1,1)-(1,1)` (sets `zones_dirty = true`, blocker count 1); build world snapshot base with this dirty grid + pathfinder queue request; restore world; assert `world.path_grid().zones_dirty() == true` before step; `world.step_tick()`; assert after step `world.path_grid().zones_dirty() == false` (process_tick rebuilt zones in phase 5), `world.pathfinder().active_request() == None`, `pending_len() == 0`, result for U is Some Found with path first `(0,0)`, last `(4,3)`, path does not contain `(1,1)` (blocked cell avoided), each consecutive step orth/diag adjacent; assert hash differs from pre-step and `world.tick() == 1`. Second case on same grid type: stamp blocker on `(1,1)` and enqueue request U `(0,0)->(1,1)` (blocked goal) with dirty grid; build/restore world; `step_tick()` once → result Unreachable path empty expansions 0, `zones_dirty == false`, active None, pending 0.
   - Also verify World uses `MAX_EXPANSIONS_PER_TICK` budget: build a larger open grid e.g. 40×40 all Clear? Path from (0,0)->(39,39) A* with good heuristic expands ~? likely ~79 expansions <<30k, completes first tick; cannot test budget limit directly with World. Instead assert constant `MAX_EXPANSIONS_PER_TICK == 30_000` (unit already) and standalone budget tests cover partial expiry; World test just verifies integration/result. Maybe ensure a request doesn't get processed twice: step two ticks, result same snapshots; add another pending request? Not necessary.
   - Also verify World step restart semantics indirectly: build dirty grid with an active search from a snapshot whose `grid_state_fingerprint` is stale (e.g. create active on clean grid, then snapshot world, mutate `path_grid` via a second `PathGrid` built from same terrain with blocker stamped and `zones_dirty = true` but active snapshot still old state fingerprint; `World::from_snapshot` accepts because terrain fingerprint matches; first `step_tick` rebuilds zones, restarts active due stale state fingerprint, completes result consistent with blocked grid and hash differs from pre-step); this proves `World::step_tick` passes `process_tick` Result ignored safely and dynamic restart integrates through World.

## 8. Machine gate expectations

- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (all existing 105 tests + new tests pass, 0 ignored/0 failed; p2a/p2b compatibility tests pass), `scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json` OK.
- `crates/lc-sim/src/world.rs` existing inline tests pass unmodified (they use World::new and don't assert fixed world hash); `p2a`/`p2b` minimal compatibility edits exact per section 6.
- `lc-soak` builds/tests and debug-vs-release hash-trace build remains identical (new world hash bytes deterministic); `lc-gdext` builds; Godot E2E and Phase 1 PCK exit gate remain green (they only construct `World::new` and hash readouts, no hardcoded world hash).
- `py -3 -m unittest tools.asset_gen.tests.godot_port.test_spec_freeze` passes (new `SIM_INVARIANTS.tsv` rows have 11 columns, save/hash flags equal, `test_ids` resolve to real `fn` names in `crates/**/*.rs`).
- Full `py -3 scripts/ci_phase0.py` green.
