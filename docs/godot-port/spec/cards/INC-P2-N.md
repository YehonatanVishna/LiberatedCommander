# Spec Card `INC-P2-N` — Phase-11 Shroud Visibility Grid, `VisionColumns`, Temporary Reveals, and Dirty Rects

- **id:** `INC-P2-N`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat)
- **title:** Phase-11 shroud visibility grid, `VisionColumns`, temporary reveals, and per-player dirty rects
- **depends_on:** `INC-C3` (`DamageableState`), `INC-P2-A` (`EntityArena`, `EntityId`, `MAX_ENTITY_SLOTS`), `INC-P2-B` (`EntityColumns`, `PartitionGrid`, `PARTITION_CELL_SIZE_RAW`), `INC-P2-M` (`LifecycleColumns`, `DebrisStore`, `DeathEvent`, `SNAPSHOT_FORMAT_VERSION == 11`), `lc-math` (`CanonicalWriter`, `Fixed`, `FixedVec2`, `isqrt_u64`, `xxhash64`)
- **non-goals:** **no** map-derived `PathGrid`/`ShroudGrid` construction from `lc-data::MapData` (dedicated follow-up increment); **no** shroud-filtered AI targeting / `BrainColumns` / `advance_auto_fire` visibility checks (separate increment once map grids are loaded); **no** `GhostObject` / fog-memory building silhouettes (view layer `lc-gdext`, not `lc-sim`); **no** `SP_CoalitionRecon` or special power execution commands (Phase 3 powers — `INC-P2-N` exposes `ShroudGrid::add_temp_reveal` primitive only); **no** `StealthUpdate` / stealth detection (0 generated instances in `ini_tables_spec.json`); **no** `lc-data` dependency in `lc-sim`; **no** new `SimCommand` variants or public `World` mutators; **no** Tank turning-radius steering slowdown follow-up; **no** edits to `brain.rs`, `clock.rs`, `combat.rs`, `components.rs`, `death.rs`, `entity.rs`, `execution.rs`, `locomotor.rs`, `motion.rs`, `partition.rs`, `path_grid.rs`, `path_ops.rs`, `pathfinder.rs`, `physics.rs`, `projectile.rs`, `turret.rs`, or `weapon.rs`.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-sim/src/shroud.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; ~650–950 non-test lines + >= 6 unit tests).
2. `crates/lc-sim/src/world.rs` (**EDIT** — bump `SNAPSHOT_FORMAT_VERSION` `11 -> 12`; add `vision: VisionColumnsSnapshot` and `shroud: ShroudGridSnapshot` on `WorldSnapshot` and corresponding private fields on `World` immediately after `last_tick_death_events` and before `partition`; initialize `VisionColumns::new()` and `ShroudGrid::empty()` in `World::new`; add read-only getters `entity_vision`, `vision`, `shroud`; run Phase-11 `advance_shroud(&self.entities, &self.components, &mut self.vision, &mut self.shroud)` in `World::step_tick()` immediately after Phase-9 `advance_death_cleanup` and before `let _ = self.rng.next_u64()`; cross-check `!shroud.is_empty() => usize::try_from(shroud.player_count()).ok() == Some(snap.treasuries.len())` in `World::from_snapshot`; update `to_snapshot`, `from_snapshot`, `hash_state`).
3. `crates/lc-sim/src/lib.rs` (**EDIT** — add `mod shroud;` and re-export all public items from `shroud`).
4. `crates/lc-sim/tests/p2n_shroud.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; >= 4 integration tests).
5. Compatibility-only edits to existing integration tests (ONLY bump `SNAPSHOT_FORMAT_VERSION` `11 -> 12`, initialize `snap.vision` and `snap.shroud` to empty aligned snapshots where `WorldSnapshot`s are constructed/mutated, and splice the empty canonical bytes immediately after `last_tick_death_events` and before `partition` in manual byte buffers — `[0,0,0,0]` (4B) / `[1,0,0,0,0]` (5B) / `[2,0,0,0,0,0]` (6B) for `vision`, and 44B `[0,0,0,0, 0,0,0,0, 0,0,0,0, 30,0,0,0, 1,0,0,0,0,0,0,0, 0,0,0,0, 0,0,0,0, 0,0,0,0, 0,0,0,0, 0,0,0,0]` for `shroud`; keep every existing test name and behavioral assertion completely intact):
   - `crates/lc-sim/tests/p2a_entity_arena_clock.rs` (`L453`, helper `attach_default_components` near `L112`)
   - `crates/lc-sim/tests/p2b_components_partition.rs` (`L154`–`L155`, helper near `L81`, `L477` `257 -> 306`, `L528` `166 -> 214`)
   - `crates/lc-sim/tests/p2c_pathfinder.rs` (`L86`, `L302` `200 -> 248`, `L354` `166 -> 214`)
   - `crates/lc-sim/tests/p2e_motion_state.rs` (`L101`, helper near `L42`, `L272` `278 -> 327`, `stale_world` near `L434`)
   - `crates/lc-sim/tests/p2f_motion_integration.rs` (`L155`, helper near `L71`, inline builders `snap` near `L461`, `stale_snap` near `L532`, `positive_snap` near `L615`)
   - `crates/lc-sim/tests/p2g_physics.rs` (`L169`, helper near `L69`, `L345` `294 -> 343`, `L386` `166 -> 214`, `stale_world` near `L506`)
   - `crates/lc-sim/tests/p2h_weapons.rs` (`L136`, helper near `L61`, `L453` `274 -> 323`, `stale_world` near `L604`)
   - `crates/lc-sim/tests/p2i_projectiles_combat.rs` (`L104`, inline builders near `L97` and `L254`, `L213` `166 -> 214`, `L319` `315 -> 364`)
   - `crates/lc-sim/tests/p2j_turrets.rs` (`L150`–`L151`, helper near `L141`, `L185` `166 -> 214`, `L283` `303 -> 352`, inline builders near `L219`, `L504`, `L685`)
   - `crates/lc-sim/tests/p2k_brains.rs` (`L181`–`L182`, helper near `L172`, `L216` `166 -> 214`, `L368` `381 -> 431`, inline builders near `L282`, `L594`)
   - `crates/lc-sim/tests/p2l_execution.rs` (`L804`–`L805`, inline builders near `L123`, `L361`, `L473`, `L579`, `L814`)
   - `crates/lc-sim/tests/p2m_death_debris_lifetime.rs` (`L81`, `L84`, `L128` `166 -> 214`, `L300` `371 -> 420`, inline builders near `L198`, `L565`, `L723`, `L833`, `L951`)
6. `docs/godot-port/SIM_INVARIANTS.tsv` (**EDIT** — append `SI-P2N-01..06` and update canonical ordering/version/byte-length/phase notes on `SI-P2B-05`, `SI-P2B-07`, `SI-P2B-08`, `SI-P2C-09`, `SI-P2E-01`, `SI-P2E-04`, `SI-P2G-01`, `SI-P2G-04`, `SI-P2H-01`, `SI-P2H-04`, `SI-P2I-03`, `SI-P2J-01`, `SI-P2J-04`, `SI-P2K-01`, `SI-P2K-04`, `SI-P2M-03`, `SI-P2M-04`, `SI-P2M-05`, `SI-P2M-06`; preserve header, row order, 11 tab-separated columns, pure LF, trailing newline, and all existing `test_ids`).

## NEVER-EDIT / locked files

- `crates/lc-sim/src/{brain,clock,combat,components,death,entity,execution,locomotor,motion,partition,path_grid,path_ops,pathfinder,physics,projectile,turret,weapon}.rs`; `crates/lc-math/**`, `crates/lc-data/**`, `crates/lc-net/**`, `crates/lc-gdext/**`, `crates/lc-soak/**`; all `Cargo.toml`/`Cargo.lock`.
- `docs/godot-port/LOCKED_ORACLES.json`, `docs/godot-port/oracles/**`, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this already-committed card), `docs/godot-port/BEHAVIOR_PARITY.tsv`, `LICENSE.md`, `tools/**`, `scripts/**`, `godot/**`, `crates/lc-sim/tests/c3_damage_golden.rs`, `crates/lc-sim/tests/p2d_path_ops.rs`.

## Hard rules (machine gates enforce)

- **Do NOT run `cargo`, `rustc`, `rustfmt`, `clippy`, `godot`, or `git`.** Orchestrator runs all builds/tests/rustfmt/commits serially.
- Non-test code in `lc-sim`: zero floats (`f32`/`f64` tokens or float literals), zero `HashMap`/`HashSet`, zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`/`Instant`/`SystemTime`, zero `std::fs` (also forbidden in tests by Clippy `disallowed_methods`), zero `.unwrap()`/`.expect(`. Use `Result`/`Option` + `match`/`if let`/`?`.
- Avoid narrowing/raw `as` casts: use `i64::from`, `u64::from`, `u128::from`, `i32::try_from`, `u32::try_from`, `u16::try_from`, `usize::try_from` with typed fallbacks/errors. Clippy `-D warnings` must be clean on all targets (`too_many_arguments` limit 7).
- Debug vs release equivalence: explicit `wrapping_*`/`saturating_*`/`checked_*` arithmetic; zero side effects in `debug_assert!`. Never shift `1_u64 << 64`.
- SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` at top of every new Rust file. Pure LF line endings, no trailing whitespace, `cargo fmt --all -- --check` clean. No `todo!()`/`unimplemented!()`/dummy success/paragraph excuse comments. Every private helper must be used.
- `serde` snapshots use raw primitive fields (`Fixed`/`FixedVec2`/`EntityId` and runtime enums/structs do not derive `Serialize`/`Deserialize` per `PORTING.md` §5.1). Root versioned snapshot DTOs (`VisionColumnsSnapshot`, `ShroudGridSnapshot`) do **NOT** carry `#[serde(deny_unknown_fields)]`; nested DTOs (`VisionConfigSnapshot`, `VisionSightingSnapshot`, `VisionSlotSnapshot`, `TempShroudRevealSnapshot`, `PendingUnlookSnapshot`, `ShroudDirtyRectSnapshot`) **DO** carry `#[serde(deny_unknown_fields)]`. Use externally tagged enums only (no `#[serde(tag = "...")]`).
- Tests must not be tautological: assert exact raw fixture integers (never built by calling production helpers); negative tests verify a valid counter-case succeeds; mutation-free preflight tests compare complete before/after snapshots and canonical bytes; tests return `Result<(), String>` and use `map_err(|e| e.to_string())?`; no `std::fs`, no floats, no `.unwrap()`/`.expect(` in new tests.

## Clean-room / spec references

- `PLAN.md` §7.2 Phase 11 (`Shroud`): updates visibility contributions per player on a shroud byte grid (`0 = Shrouded`, `1 = Fogged`, `2 = Clear`), maps vision/shroud radii, emits per-player dirty rects for the renderer (`ShroudDirtyRect`), and keeps fog-memory ghost buildings in the view layer (`lc-gdext`).
- `SPEC_FREEZE.md` & `docs/godot-port/spec/cpp_verified_constants.json`: `UseShroud = Yes`, `PartitionCellSize = 40.0` (`PARTITION_CELL_SIZE_RAW = 2_621_440`), `SP_CoalitionRecon` reveals `radius = 200` (`5` shroud cells) for `300` ticks.
- `GeneralsMD/Code/GameEngine/Source/GameLogic/Object/PartitionManager.cpp:1248-1356,4047-4191` (clean-room open-source engine in repo): looker/shrouder state machine (`Shrouded`/`Fogged`/`Clear`, active shrouder re-shrouds fogged cells while actively looked cells stay `Clear` until unlooked), `worldToCell` floor division, `worldToCellDist` ceiling division (`max(1, ceil(range / cellSize))`), `m_pendingUndoShroudReveals` persisted for `m_unlookPersistDuration = 30` frames (`GlobalData.cpp:203`).
- `GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Object.cpp:5109-5256,5340-5368`: `under_construction` shrinks clearing radius to bounding radius; contained hidden units skip looking; destroyed/effectively dead units stop looking and trigger pending unlook.
- `tools/asset_gen/ini/gen_ini_objects.py` & `roster.py`: unit default `ShroudClearingRange = 250.0` (`16_384_000`), building default `ShroudClearingRange = 280.0` (`18_350_080`). Note: `World::new` supports up to `64` player slots (`u64` viewer masks).
- `PORTING.md` §5.1 (raw-primitive DTOs), §5.8 (dead objects mutate zero bytes), `REVIEW_RULES.md` Rules 3, 8, 9, 10, 11, 12, 13, 14, 16, 17, 18, 28, 32.

---

## 1. `crates/lc-sim/src/shroud.rs` (exact API & semantics)

### Constants

```rust
pub const SHROUD_GRID_SNAPSHOT_FORMAT_VERSION: u32 = 1;
pub const VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION: u32 = 1;
pub const SHROUD_CELL_SIZE_RAW: i32 = PARTITION_CELL_SIZE_RAW; // 2_621_440 (40.0)
pub const SHROUD_CELL_SIZE: Fixed = Fixed::from_raw(SHROUD_CELL_SIZE_RAW);
pub const SHROUD_HALF_CELL_RAW: i32 = SHROUD_CELL_SIZE_RAW / 2; // 1_310_720 (20.0)
pub const MIN_WORLD_SHROUD_CELL: i32 = -820;
pub const MAX_WORLD_SHROUD_CELL: i32 = 819;
pub const MAX_SHROUD_GRID_DIMENSION: u32 = 128;
pub const MAX_SHROUD_GRID_CELLS: usize = 128 * 128; // 16_384
pub const MAX_SHROUD_PLAYERS: u32 = 64;
pub const MAX_SHROUD_TOTAL_ENTRIES: usize = MAX_SHROUD_GRID_CELLS * (MAX_SHROUD_PLAYERS as usize); // 1_048_576
pub const MAX_SHROUD_REVEAL_RADIUS_CELLS: u32 = 128;
pub const MAX_TEMP_SHROUD_REVEALS: usize = 256;
pub const MAX_PENDING_UNLOOKS: usize = 4_096;
pub const DEFAULT_UNLOOK_PERSIST_TICKS: u32 = 30;
pub const DEFAULT_UNIT_SHROUD_CLEARING_RANGE_RAW: i32 = 250 * Fixed::SCALE; // 16_384_000
pub const DEFAULT_BUILDING_SHROUD_CLEARING_RANGE_RAW: i32 = 280 * Fixed::SCALE; // 18_350_080
```

### Runtime Types (no `Serialize`/`Deserialize` per `PORTING.md` §5.1)

- `#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub enum ShroudError { Desynchronized, InvalidDimensions, InvalidPlayer, InvalidAlliance, OutOfBounds, InvalidRadius, InvalidRange, InvalidViewerMask, ZeroDuration, CounterOverflow, CounterUnderflow, CapacityExceeded, IdExhausted, InvalidEntity, AlreadyAttached, InvalidCellState, InvalidSnapshot }` implementing `Display` and `std::error::Error`.
- `#[repr(u8)] #[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)] pub enum ShroudStatus { Shrouded = 0, Fogged = 1, Clear = 2 }` (append-only Rule 16) with `pub const fn code(self) -> u8` and `pub const fn from_code(code: u8) -> Option<Self>`.
- `#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)] pub struct ShroudCell { pub x: i32, pub y: i32 }`.
- `#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub struct ShroudCellState { status: ShroudStatus, active_shroud_level: u16 }`:
  - `pub fn from_parts(status: ShroudStatus, active_shroud_level: u16) -> Result<Self, ShroudError>` enforcing `!(active_shroud_level > 0 && status == ShroudStatus::Fogged)` (`InvalidCellState`).
  - Read-only `pub const fn status(self) -> ShroudStatus` and `pub const fn active_shroud_level(self) -> u16`.
- `#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub struct ShroudDirtyRect { pub min_x: u32, pub min_y: u32, pub max_x: u32, pub max_y: u32 }` with `pub const fn single(x: u32, y: u32) -> Self` and `pub fn expand(&mut self, x: u32, y: u32)`.
- `#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)] pub struct ShroudRevealId(u64);` with `pub const fn new(raw: u64) -> Option<Self>` (rejects `0`) and `pub const fn raw(self) -> u64`.
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct TempShroudReveal { id: ShroudRevealId, center: ShroudCell, radius_cells: u32, viewer_mask: u64, remaining_ticks: u32 }` with read-only getters `id`, `center`, `radius_cells`, `viewer_mask`, `remaining_ticks`.
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct PendingUnlook { pub center: ShroudCell, pub radius_cells: u32, pub viewer_mask: u64, pub remaining_ticks: u32 }`.
- `#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub struct VisionConfig { pub shroud_clearing_range: Fixed, pub construction_clearing_range: Fixed, pub reveal_to_all: bool }`:
  - `pub const fn default_unit() -> Self` (`shroud_clearing_range: 250.0`, `construction_clearing_range: 0.0`, `reveal_to_all: false`).
  - `pub const fn default_building() -> Self` (`shroud_clearing_range: 280.0`, `construction_clearing_range: 0.0`, `reveal_to_all: false`).
  - `pub fn validate(&self) -> Result<(), ShroudError>`: rejects negative `shroud_clearing_range` or `construction_clearing_range` (`InvalidRange`).
- `#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub struct VisionSighting { pub center: ShroudCell, pub radius_cells: u32, pub viewer_mask: u64 }`:
  - Validated on snapshot restore: `center.x`/`center.y` in `[MIN_WORLD_SHROUD_CELL, MAX_WORLD_SHROUD_CELL]`, `1 <= radius_cells <= MAX_SHROUD_REVEAL_RADIUS_CELLS`, `viewer_mask != 0`.
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct VisionState { config: VisionConfig, under_construction: bool, hidden_in_container: bool, last_sighting: Option<VisionSighting> }`:
  - `pub fn new(config: VisionConfig) -> Result<Self, ShroudError>`
  - `pub fn from_parts(config: VisionConfig, under_construction: bool, hidden_in_container: bool, last_sighting: Option<VisionSighting>) -> Result<Self, ShroudError>`
  - Read-only `pub const fn` getters: `config`, `under_construction`, `hidden_in_container`, `last_sighting`.
- `#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)] pub struct ShroudTickReport { pub active_lookers: u32, pub active_temp_reveals: u32, pub unlooks_queued: u32, pub unlooks_expired: u32, pub temp_reveals_expired: u32, pub cells_changed: u32 }`.
- `#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub struct ShroudScanline { pub y: i32, pub x_start: i32, pub x_end: i32 }`.

### Coordinate & Circle Helpers

- `pub fn valid_player_mask(player_count: u32) -> u64`: `0 => 0`, `1..=63 => (1_u64 << player_count) - 1`, `_ => u64::MAX` (never shifts by `64`).
- `pub fn shroud_cell_of(position: FixedVec2) -> ShroudCell`: `i64::from(raw).div_euclid(i64::from(SHROUD_CELL_SIZE_RAW))`, clamped to `[MIN_WORLD_SHROUD_CELL, MAX_WORLD_SHROUD_CELL]`.
- `pub fn shroud_cell_center(cell: ShroudCell) -> FixedVec2`: `i64::from(cell.x).saturating_mul(i64::from(SHROUD_CELL_SIZE_RAW)).saturating_add(i64::from(SHROUD_HALF_CELL_RAW)).clamp(i64::from(i32::MIN), i64::from(i32::MAX))` (same for `y`).
- `pub fn world_dist_to_shroud_cells(world_distance: Fixed) -> u32`: if `world_distance.to_raw() <= 0`, return `0`; else `u64::try_from(raw).unwrap_or(0).div_ceil(u64::try_from(SHROUD_CELL_SIZE_RAW).unwrap_or(1))` clamped to `1..=MAX_SHROUD_REVEAL_RADIUS_CELLS`.
- `pub fn circle_scanlines(center: ShroudCell, radius_cells: u32) -> Vec<ShroudScanline>`:
  - Exact Euclidean integer disk `dx^2 + dy^2 <= r^2` with `r = radius_cells.min(MAX_SHROUD_REVEAL_RADIUS_CELLS)`.
  - Uses `lc_math::isqrt_u64` (never reimplemented) and `i64::from(...)` / `u64::from(...)` (zero raw `as` casts).
  - For each `dy` in `-i64::from(r)..=i64::from(r)`: compute `dx_max = i64::try_from(isqrt_u64(r2 - dy2)).unwrap_or(0)`, `y_i64 = i64::from(center.y) + dy`, `x_start_i64 = i64::from(center.x) - dx_max`, `x_end_i64 = i64::from(center.x) + dx_max`.
  - **Skip** any row where `y_i64` is outside `[i64::from(i32::MIN), i64::from(i32::MAX)]`, or where `x_end_i64 < i64::from(i32::MIN)` or `x_start_i64 > i64::from(i32::MAX)`. Clamp `x_start`/`x_end` to `[i32::MIN, i32::MAX]`. This guarantees strictly ascending `y` rows symmetric around `(center.x, center.y)` with zero overflow or row collapse.
  - Keep private `rasterize_circle_mask` computing directly in `i64` and clipping to `0..i64::from(width)` and `0..i64::from(height)` so extreme centers near `MIN_WORLD_SHROUD_CELL`/`MAX_WORLD_SHROUD_CELL` never overflow or distort.

### `VisionColumns` (generation-owned dense slot column)

Mirrors `MotionColumns`..`LifecycleColumns`:
- `pub fn new() -> Self` (plus `Default`), `pub fn slot_count(&self) -> usize`, `pub fn live_count(&self, arena: &EntityArena) -> usize`.
- `pub fn attach(&mut self, arena: &EntityArena, id: EntityId, state: VisionState) -> Result<(), ShroudError>`: pre-resize validation (`Desynchronized` if `self.slots.len() > arena.slot_count()`, `InvalidEntity` if `!arena.is_alive(id)`, `AlreadyAttached` if exact `entry.owner == id`), resizes `slots` to `arena.slot_count()`, replaces `None` or stale different-generation entries.
- `pub fn detach(&mut self, id: EntityId) -> bool`: no arena arg; clears slot only if `entry.owner == id`.
- `pub fn get(&self, arena: &EntityArena, id: EntityId) -> Option<&VisionState>`: requires `arena.is_alive(id)` and exact `entry.owner == id`.
- `pub fn set_config(&mut self, arena: &EntityArena, id: EntityId, config: VisionConfig) -> Result<(), ShroudError>`: validates `config` (`InvalidRange`), checks `self.slots.len() > arena.slot_count()` (`Desynchronized`), requires `arena.is_alive(id)` and exact attached owner (returns `InvalidEntity` if dead/unattached).
- `pub fn set_under_construction(&mut self, arena: &EntityArena, id: EntityId, under_construction: bool) -> Result<(), ShroudError>`: checks `self.slots.len() > arena.slot_count()` (`Desynchronized`), requires `arena.is_alive(id)` and exact attached owner (`InvalidEntity`).
- `pub fn set_hidden_in_container(&mut self, arena: &EntityArena, id: EntityId, hidden_in_container: bool) -> Result<(), ShroudError>`: checks `self.slots.len() > arena.slot_count()` (`Desynchronized`), requires `arena.is_alive(id)` and exact attached owner (`InvalidEntity`).
- `pub fn to_snapshot(&self, arena: &EntityArena) -> VisionColumnsSnapshot`: padded with trailing `None` to `self.slots.len().max(arena.slot_count())`.
- `pub fn from_snapshot(arena: &EntityArena, player_count: usize, snap: &VisionColumnsSnapshot) -> Result<Self, ShroudError>`:
  - Maps ALL snapshot validation failures to `Err(ShroudError::InvalidSnapshot)`.
  - Validates `snap.format_version == VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION`, `snap.slots.len() <= MAX_ENTITY_SLOTS`, `snap.slots.len() == arena.slot_count()`, `player_count <= MAX_SHROUD_PLAYERS as usize`.
  - Builds `in_free` mask from `arena.to_snapshot().free_list`.
  - Rejects `owner_generation == 0`, `owner_generation > arena_slot.generation`, and `owner_generation == arena_slot.generation && !arena_slot.alive && in_free` (including reusable `u32::MAX` free-list entries). Strictly stale `< current` and retired non-free-list `u32::MAX` dead entries are accepted inert.
  - Constructs each entry via `VisionState::from_parts(...)` (validating `config` ranges, and if `last_sighting` is `Some(s)`, validating `s.center` in `[MIN_WORLD_SHROUD_CELL, MAX_WORLD_SHROUD_CELL]`, `1 <= s.radius_cells <= MAX_SHROUD_REVEAL_RADIUS_CELLS`, `s.viewer_mask != 0`) and additionally checks `(s.viewer_mask & !valid_player_mask(u32::try_from(player_count).unwrap_or(u32::MAX))) == 0`.
- `pub fn write_canonical(&self, arena: &EntityArena, w: &mut CanonicalWriter)`:
  - `slot_len = self.slots.len().max(arena.slot_count())`; `w.write_u32(u32::try_from(slot_len).unwrap_or(u32::MAX))`.
  - Per slot: `false` (1B) if absent; if present: `bool(true)` + `u32 owner_generation` + `i32 shroud_clearing_range` + `i32 construction_clearing_range` + `bool reveal_to_all` + `bool under_construction` + `bool hidden_in_container` + `bool has_sighting` + (if `Some(s)`: `i32 center.x` + `i32 center.y` + `u32 radius_cells` + `u64 viewer_mask`).
  - Sizes: empty `4B`; 1-slot absent `5B`; 2-slot absent `6B`; present without sighting `17B`; present with sighting `37B`.

### `ShroudGrid`

- Plane-major cell layout: `cells` has length `player_count * height * width`, with index `(player * height + y) * width + x` (matching `statuses`, `active_shroud_levels`, `player_status_bytes`, and `write_canonical`).
- `pub fn empty() -> Self` (plus `Default`): `width=0, height=0, player_count=0, unlook_persist_ticks=30, next_reveal_id=1`, all vecs empty.
- `pub fn new(width: u32, height: u32, player_count: u32) -> Result<Self, ShroudError>`: validates `1..=MAX_SHROUD_GRID_DIMENSION` for `width`/`height`, `1..=MAX_SHROUD_PLAYERS` for `player_count`; initializes `ally_vision_masks[p] = 1_u64 << p`, all cells `(Shrouded, 0)`, `last_tick_dirty = vec![None; player_count]`.
- Read-only getters: `is_empty`, `width`, `height`, `player_count`, `cell_count`, `unlook_persist_ticks`, `next_reveal_id`, `ally_vision_mask(player)`, `temp_reveals`, `pending_unlooks`, `last_tick_dirty_rect(player)`, `in_bounds(cell)`, `cell_status(player, cell)` (returns `Shrouded` on OOB/invalid player/empty), `active_shroud_level(player, cell)` (returns `0` on OOB/invalid player/empty), `status_at_world(player, pos)`, `is_position_clear(player, pos)`, `is_position_revealed(player, pos)` (`!= Shrouded`), `is_rect_clear(player, min_cell, max_cell)` (returns `false` on inverted/OOB/empty/invalid player or any non-`Clear` cell), `player_status_bytes(player) -> Option<Vec<u8>>`.
- Mutators:
  - `pub fn set_unlook_persist_ticks(&mut self, ticks: u32)`
  - `pub fn set_shared_vision(&mut self, from_player: u32, to_player: u32, shared: bool) -> Result<(), ShroudError>`: validates both players `< player_count` (`InvalidPlayer`); rejects disabling self-vision (`from_player == to_player && !shared` -> `InvalidAlliance`); sets or clears bit `to_player` in `ally_vision_masks[from_player]`.
  - `pub fn add_shrouder(&mut self, player: u32, cell: ShroudCell) -> Result<(), ShroudError>`: validates player & bounds; `checked_add(1)` (`CounterOverflow`); if `status == Fogged`, transitions to `Shrouded` and expands `last_tick_dirty[player]`.
  - `pub fn remove_shrouder(&mut self, player: u32, cell: ShroudCell) -> Result<(), ShroudError>`: validates player & bounds; `checked_sub(1)` (`CounterUnderflow`); status unchanged.
  - `pub fn add_temp_reveal(&mut self, center: ShroudCell, radius_cells: u32, viewer_mask: u64, duration_ticks: u32) -> Result<ShroudRevealId, ShroudError>`: rejects empty (`InvalidDimensions`), center outside `[MIN_WORLD_SHROUD_CELL, MAX_WORLD_SHROUD_CELL]` (`OutOfBounds`), `radius_cells == 0 || radius_cells > MAX_SHROUD_REVEAL_RADIUS_CELLS` (`InvalidRadius`), `viewer_mask == 0 || (viewer_mask & !valid_player_mask(player_count)) != 0` (`InvalidViewerMask`), `duration_ticks == 0` (`ZeroDuration`), `temp_reveals.len() >= MAX_TEMP_SHROUD_REVEALS` (`CapacityExceeded`), `next_reveal_id.checked_add(1)` (`IdExhausted`).
- `pub fn to_snapshot(&self) -> ShroudGridSnapshot` and `pub fn from_snapshot(snap: &ShroudGridSnapshot) -> Result<Self, ShroudError>`:
  - Maps ALL snapshot validation failures to `Err(ShroudError::InvalidSnapshot)`.
  - Checks `snap.format_version == SHROUD_GRID_SNAPSHOT_FORMAT_VERSION`.
  - Empty case (`width == 0 && height == 0 && player_count == 0`): requires `ally_vision_masks`, `statuses`, `active_shroud_levels`, `temp_reveals`, `pending_unlooks`, `last_tick_dirty` all empty and `next_reveal_id >= 1`.
  - Non-empty case: validates `1..=128` dims, `1..=64` players, `next_reveal_id >= 1`, `ally_vision_masks.len() == player_count`, each mask has its self-bit set and no bits outside `valid_player_mask(player_count)`, `statuses.len() == total_entries`, `active_shroud_levels.len() == total_entries`, valid `ShroudStatus::from_code` and `ShroudCellState::from_parts`, `temp_reveals.len() <= MAX_TEMP_SHROUD_REVEALS` with strictly ascending `id` in `1..next_reveal_id`, `center` in `[MIN_WORLD_SHROUD_CELL, MAX_WORLD_SHROUD_CELL]` (world-cell bounds, **not** `0..width`/`0..height`, preserving Rule 32 totality for off-grid centers whose radius overlaps the grid), `1 <= radius_cells <= MAX_SHROUD_REVEAL_RADIUS_CELLS`, `viewer_mask != 0 && (viewer_mask & !valid_player_mask(player_count)) == 0`, and `remaining_ticks >= 1`; `pending_unlooks.len() <= MAX_PENDING_UNLOOKS` with identical `center`/`radius_cells`/`viewer_mask`/`remaining_ticks >= 1` validation; `last_tick_dirty.len() == player_count` with each `Some(r)` satisfying `r.min_x <= r.max_x < width && r.min_y <= r.max_y < height`.
- `pub fn write_canonical(&self, w: &mut CanonicalWriter)`:
  - `u32 width`, `u32 height`, `u32 player_count`, `u32 unlook_persist_ticks`, `u64 next_reveal_id`,
  - `u32 ally_vision_masks.len()` + each `u64`,
  - `u32 cells.len()` + each `(u8 status.code(), u16 active_shroud_level)` in plane-major order `(player * height + y) * width + x`,
  - `u32 temp_reveals.len()` + each `(u64 id, i32 center.x, i32 center.y, u32 radius_cells, u64 viewer_mask, u32 remaining_ticks)` (32B each),
  - `u32 pending_unlooks.len()` + each `(i32 center.x, i32 center.y, u32 radius_cells, u64 viewer_mask, u32 remaining_ticks)` (24B each),
  - `u32 last_tick_dirty.len()` + each `bool` + (if `Some(r)`: `u32 min_x, min_y, max_x, max_y`).
  - Empty `ShroudGrid` canonical bytes = **44B**.

### Phase-11 `advance_shroud`

```rust
pub fn advance_shroud(
    arena: &EntityArena,
    components: &EntityColumns,
    vision: &mut VisionColumns,
    shroud: &mut ShroudGrid,
) -> Result<ShroudTickReport, ShroudError>
```
1. **Atomic mutation-free preflight:** require `components.slot_count() == arena.slot_count()` and `vision.slot_count() == arena.slot_count()`. If `!shroud.is_empty()`, for every alive `id` in `arena.iter_alive()`, require `transform`, `owner`, `health` are `Some`, and `owner < shroud.player_count()`. Any failure returns `Err(ShroudError::Desynchronized)` with **zero** mutation.
2. If `shroud.is_empty()`, return `Ok(ShroudTickReport::default())`.
3. Allocate `looked_masks = vec![0_u64; shroud.cell_count()]` (indexed `y * width + x`).
4. Scan `vision.slots` in ascending slot order:
   - **Note on Phase-9 `death.rs` (`NEVER-EDIT`):** `advance_death_cleanup` does **not** detach `vision` when an entity despawns. Therefore, after Phase-9 despawn, `vision.slots[slot]` still contains `Some(VisionEntry { owner: dead_id, ... })`. Step 4 MUST short-circuit `!arena.is_alive(entry.owner)` **before** reading `components` (which returns `None` for dead handles), queue `PendingUnlook(prev)` if `last_sighting == Some(prev)`, update `last_sighting = None`, and leave the stale `VisionEntry` in place (accepted inert by `VisionColumns::from_snapshot`, `live_count(&arena) == 0`, `entity_vision(dead_id) == None`) until overwritten by a future `attach`.
   - Compute `current_sighting`: `Some(...)` iff `arena.is_alive(entry.owner)` && `!health.is_effectively_dead()` && `!entry.state.hidden_in_container` && `radius_cells > 0` (where range = `if under_construction { construction_clearing_range } else { shroud_clearing_range }`, `radius_cells = world_dist_to_shroud_cells(range)`, `center = shroud_cell_of(transform.position())`, `viewer_mask = if reveal_to_all { valid_player_mask(player_count) } else { ally_vision_masks[owner] }`).
   - If `let Some(prev) = entry.state.last_sighting` and `Some(prev) != current_sighting`:
     - If `shroud.unlook_persist_ticks > 0 && shroud.pending_unlooks.len() < MAX_PENDING_UNLOOKS`: push `PendingUnlook { center: prev.center, radius_cells: prev.radius_cells, viewer_mask: prev.viewer_mask, remaining_ticks: shroud.unlook_persist_ticks }`, increment `unlooks_queued`.
   - Update `entry.state.last_sighting = current_sighting` **only** if changed (keeps already-`None` dead/stale slots untouched).
   - If `let Some(curr) = current_sighting`: rasterize circle scanlines clipped to `0..width, 0..height` OR-ing `curr.viewer_mask` into `looked_masks`, increment `active_lookers`.
5. Rasterize every item in `shroud.pending_unlooks` into `looked_masks`; then retain items with `remaining_ticks > 1` (decrementing `remaining_ticks -= 1`) and count `unlooks_expired`.
6. Record `active_temp_reveals = u32::try_from(shroud.temp_reveals.len()).unwrap_or(u32::MAX)`; rasterize every item in `shroud.temp_reveals` into `looked_masks`; then retain items with `remaining_ticks > 1` (decrementing `remaining_ticks -= 1`) and count `temp_reveals_expired`.
7. Reset `shroud.last_tick_dirty.fill(None)` and apply `looked_masks` across all players `p` in `0..player_count` and `(y, x)` in `0..height × 0..width`:
   - `is_looked = (looked_masks[y * width + x] & (1_u64 << p)) != 0`
   - `next_status = if is_looked { Clear } else if cell.active_shroud_level > 0 { Shrouded } else if cell.status == Shrouded { Shrouded } else { Fogged }`
   - Whenever `next_status != cell.status`: update `cell.status`, increment `cells_changed`, expand `last_tick_dirty[p]`.
8. Return `Ok(ShroudTickReport { active_lookers, active_temp_reveals, unlooks_queued, unlooks_expired, temp_reveals_expired, cells_changed })`.

### Snapshot DTOs (`PORTING.md` §5.1, Rule 16, externally tagged only)

- Root DTOs (**NO** `#[serde(deny_unknown_fields)]`):
  - `pub struct VisionColumnsSnapshot { pub format_version: u32, pub slots: Vec<Option<VisionSlotSnapshot>> }`
  - `pub struct ShroudGridSnapshot { pub format_version: u32, pub width: u32, pub height: u32, pub player_count: u32, pub unlook_persist_ticks: u32, pub next_reveal_id: u64, pub ally_vision_masks: Vec<u64>, pub statuses: Vec<u8>, pub active_shroud_levels: Vec<u16>, pub temp_reveals: Vec<TempShroudRevealSnapshot>, pub pending_unlooks: Vec<PendingUnlookSnapshot>, pub last_tick_dirty: Vec<Option<ShroudDirtyRectSnapshot>> }`
- Nested DTOs (all carry `#[serde(deny_unknown_fields)]`):
  - `pub struct VisionConfigSnapshot { pub shroud_clearing_range: i32, pub construction_clearing_range: i32, pub reveal_to_all: bool }`
  - `pub struct VisionSightingSnapshot { pub center_x: i32, pub center_y: i32, pub radius_cells: u32, pub viewer_mask: u64 }`
  - `pub struct VisionSlotSnapshot { pub owner_generation: u32, pub config: VisionConfigSnapshot, pub under_construction: bool, pub hidden_in_container: bool, pub last_sighting: Option<VisionSightingSnapshot> }`
  - `pub struct TempShroudRevealSnapshot { pub id: u64, pub center_x: i32, pub center_y: i32, pub radius_cells: u32, pub viewer_mask: u64, pub remaining_ticks: u32 }`
  - `pub struct PendingUnlookSnapshot { pub center_x: i32, pub center_y: i32, pub radius_cells: u32, pub viewer_mask: u64, pub remaining_ticks: u32 }`
  - `pub struct ShroudDirtyRectSnapshot { pub min_x: u32, pub min_y: u32, pub max_x: u32, pub max_y: u32 }`

---

## 2. `crates/lc-sim/src/world.rs` & `crates/lc-sim/src/lib.rs` edits

1. `SNAPSHOT_FORMAT_VERSION: u32 = 12` (was `11`).
2. Add `vision`, `shroud` to `WorldSnapshot` (`pub`) and `World` (private) immediately after `last_tick_death_events` and before `partition`.
3. Initialize `vision: VisionColumns::new()`, `shroud: ShroudGrid::empty()` in `World::new`.
4. Read-only accessors on `World`:
   - `pub fn entity_vision(&self, id: EntityId) -> Option<&VisionState>`
   - `pub fn vision(&self) -> &VisionColumns`
   - `pub fn shroud(&self) -> &ShroudGrid`
5. In `World::step_tick()`:
   - Phase 11 (`Shroud`): immediately after Phase-9 `advance_death_cleanup(...)` and **before** `let _ = self.rng.next_u64();`, call `let _ = advance_shroud(&self.entities, &self.components, &mut self.vision, &mut self.shroud);`. (Zero RNG draws.)
6. `to_snapshot`, `from_snapshot` (validate `vision` -> `shroud` immediately after `last_tick_death_events` and before `partition`; cross-check `!shroud.is_empty() => usize::try_from(shroud.player_count()).ok() == Some(snap.treasuries.len())`), and `hash_state` (write `vision`, `shroud` immediately after `last_tick_death_events` and before `partition`).
7. `crates/lc-sim/src/lib.rs`: add `mod shroud;` and re-export all public items from `shroud`.

---

## 3. Canonical World Byte-Length Deltas (`SNAPSHOT_FORMAT_VERSION = 12`)

Empty section additions (`vision` + `shroud 44B`):
- 0-slot world: `4 + 44 = +48B`
- 1-slot world: `5 + 44 = +49B`
- 2-slot world: `6 + 44 = +50B`

| Fixture | v11 bytes | v12 delta | v12 bytes |
|---|---:|---:|---:|
| Empty world (`0` slots) | 166 | +48 | **214** |
| `p2b` one-entity all-None (`1` slot) | 257 | +49 | **306** |
| `p2c` manual (`0` slots) | 200 | +48 | **248** |
| `p2e` motion-present (`1` slot) | 278 | +49 | **327** |
| `p2g` physics-present (`1` slot) | 294 | +49 | **343** |
| `p2h` weapons-present (`1` slot) | 274 | +49 | **323** |
| `p2i` projectile-present (`1` slot) | 315 | +49 | **364** |
| `p2j` turret-present (`1` slot) | 303 | +49 | **352** |
| `p2k` two-entity (`2` slots) | 381 | +50 | **431** |
| `p2m` one-entity populated (`1` slot) | 371 | +49 | **420** |

---

## 4. `docs/godot-port/SIM_INVARIANTS.tsv` edits

Append 6 new rows:
- `SI-P2N-01`: `VisionColumns` / `slots[i] (owner + config + flags + last_sighting)` (Y/Y, padded to `arena.slot_count()`, after `last_tick_death_events` before `ShroudGrid`).
- `SI-P2N-02`: `ShroudGrid` / `cells (status + active_shroud_level) + ally_vision_masks` (Y/Y, closed invariant `!(active_shroud_level > 0 && status == Fogged)`, self-vision bit always set, plane-major layout).
- `SI-P2N-03`: `ShroudGrid` / `temp_reveals + next_reveal_id` (Y/Y, `next_reveal_id >= 1`, strictly ascending ids, `len <= 256`, valid bounds/radius/mask/duration, expired in Phase 11).
- `SI-P2N-04`: `ShroudGrid` / `pending_unlooks + unlook_persist_ticks` (Y/Y, queued on looker move/death/hide/shrink, `len <= 4096`, keeps cells `Clear` until expiry in Phase 11).
- `SI-P2N-05`: `ShroudGrid` / `last_tick_dirty` (Y/Y, per-player dirty rect reset and expanded on cell status change during Phase 11, validated `< width`/`< height`).
- `SI-P2N-06`: `World` / `vision + shroud` (Y/Y, `SNAPSHOT_FORMAT_VERSION == 12`, Phase-11 `advance_shroud` after Phase-9 cleanup and before end-of-tick RNG draw, zero RNG draws, player count cross-check when non-empty).

Update ordering/size/version/phase notes on `SI-P2B-05`, `SI-P2B-07`, `SI-P2B-08`, `SI-P2C-09`, `SI-P2E-01`, `SI-P2E-04`, `SI-P2G-01`, `SI-P2G-04`, `SI-P2H-01`, `SI-P2H-04`, `SI-P2I-03`, `SI-P2J-01`, `SI-P2J-04`, `SI-P2K-01`, `SI-P2K-04`, `SI-P2M-03`, `SI-P2M-04`, `SI-P2M-05`, `SI-P2M-06` preserving all existing `test_ids`, 11 tab-separated columns, pure LF, and trailing newline.

---

## 5. Required Tests (>= 10 new: `223 -> >= 233`)

### Unit tests in `crates/lc-sim/src/shroud.rs` (>= 6 tests)
1. `shroud_coords_roundtrip_world_dist_and_circle_symmetry` — exact `shroud_cell_of`/`shroud_cell_center` roundtrip, `world_dist_to_shroud_cells` for `0`, `-1`, `0.01`, `200.0 (5)`, `250.0 (7)`, `280.0 (7)`, `420.0 (11)`, huge value clamp `128`, and exact 8-fold symmetry + scanline counts of `circle_scanlines` at `r = 0, 1, 2, 5`.
2. `shroud_grid_shrouder_state_machine_and_queries` — full `Shrouded -> Clear -> Fogged -> add_shrouder -> Shrouded -> remove_shrouder -> Shrouded` and `Clear + add_shrouder -> Clear -> unlook -> Shrouded` transitions, `CounterOverflow`/`CounterUnderflow`, `is_rect_clear`, `player_status_bytes`, and `deny_unknown_fields` checks.
3. `shroud_grid_alliances_temp_reveals_and_snapshot_validation` — `set_shared_vision` (including self-vision rejection), `add_temp_reveal` bounds/cap/`IdExhausted`, empty vs non-empty snapshot validation, forbidden `(Fogged, active_shroud_level > 0)` rejection, `last_tick_dirty` out-of-bounds rejection.
4. `vision_columns_lifecycle_stale_u32_max_and_snapshot_validation` — `attach` pre-resize `AlreadyAttached` immutability, `detach`, `set_config`/`set_under_construction`/`set_hidden_in_container`, padded `to_snapshot`/`write_canonical`, `owner_generation` + reusable free-list (incl. `u32::MAX`) rejection vs retired non-free-list `u32::MAX` acceptance, `viewer_mask` out-of-player-range rejection.
5. `advance_shroud_preflight_atomicity_unlook_persist_and_dirty_rects` — mutation-free preflight on desync (exact before/after snapshot + canonical byte parity), unit move queues `PendingUnlook` keeping old cells `Clear` for exact `unlook_persist_ticks` then falling to `Fogged` with exact `ShroudDirtyRect`, `under_construction` shrinking radius, `hidden_in_container` suppressing sight, `reveal_to_all` illuminating all players, zero mutation on empty grid and already-cleared stale/dead slots.
6. `shroud_and_vision_canonical_bytes_exact_asymmetric_fixtures` — manual raw-literal canonical byte verification with asymmetric nonzero fields (catching any field transpositions).

### Integration tests in `crates/lc-sim/tests/p2n_shroud.rs` (>= 4 tests)
1. `world_shroud_snapshot_hash_and_exact_manual_canonical_bytes` — `SNAPSHOT_FORMAT_VERSION == 12`, empty world (`214B`), populated world with non-empty `ShroudGrid` + `VisionColumns` + `TempShroudReveal` + `PendingUnlook` + `ShroudDirtyRect`, hash sensitivity on every field, roundtrip parity.
2. `world_shroud_snapshot_validation_matrix` — rejects player-count mismatch between non-empty `shroud` and `treasuries`, invalid `vision` owner/mask, invalid `shroud` cell state/dimensions/dirty rect, unknown nested fields while allowing unknown root fields.
3. `world_step_tick_phase11_movement_death_unlook_persist_and_temp_reveal` — full end-to-end `World::step_tick` exercising Phase 6 movement + Phase 9 death/despawn (verifying post-despawn `vision` slot stays stale with `last_sighting == None`, `live_count == 0`, `entity_vision(dead_id) == None`, and roundtrips through `to_snapshot`/`from_snapshot`) + Phase 11 shroud reveal, `PendingUnlook` countdown to `Fogged`, `TempShroudReveal` (recon radius `5` cells) expiry, allied shared vision, dirty rect updates, and zero RNG perturbation relative to unshrouded ticks.
4. `world_mid_shroud_snapshot_continuation_parity_and_u64_max_tick` — save/restore mid-unlook + mid-temp-reveal across `u64::MAX` tick wrap produces bit-identical `hash_state()` and `player_status_bytes` every tick vs uninterrupted run.

---

## 6. Machine gate expectations

1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `py -3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json`
4. `cargo test --workspace` (**>= 233 passed, 0 failed, 0 ignored**)
5. `py -3 scripts/ci_phase0.py` (`CI PHASE 0 PASSED (all self-contained checks green).`)
