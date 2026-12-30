# Spec Card `INC-P2-O` — Map-Derived `PathGrid` & `ShroudGrid` Construction from `lc-data::MapData` and `World::from_map`

- **id:** `INC-P2-O`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat)
- **title:** Map-derived `PathGrid` and `ShroudGrid` construction from `lc-data::MapData` and `World::from_map`
- **depends_on:** `INC-P1-E` (`lc_data::MapData`, `lc_data::WaterPolygonDef`), `INC-P2-C` (`PathGrid`, `PathTerrain`, `PathGridError`, `MAX_PATH_GRID_DIMENSION`), `INC-P2-N` (`ShroudGrid`, `ShroudError`, `MAX_SHROUD_GRID_DIMENSION`, `MAX_SHROUD_PLAYERS`, `SNAPSHOT_FORMAT_VERSION == 12`)
- **non-goals:** **no** changes to `SNAPSHOT_FORMAT_VERSION` (`12`), `WorldSnapshot`, `to_snapshot`, `from_snapshot`, `hash_state`, or `step_tick`; **no** shroud-filtered AI targeting / `BrainColumns` / `advance_auto_fire` visibility checks (deferred to `INC-P2-P`); **no** terrain heightmap altitude sampling in Phase-6 motion/physics; **no** spawning map `objects`, `supply_positions`, `tech_positions`, or `player_starts` entities into `World`; **no** bridge layers (`any_bridge_objects_placed_on_maps == false` in `maps_spec.json`); **no** Tank turning-radius steering slowdown follow-up; **no** edits to existing `p2a..p2n` or `c3_damage_golden` tests or any other `crates/lc-sim/src/*.rs` module.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-sim/Cargo.toml` (**EDIT** — add `lc-data.workspace = true` under `[dependencies]`).
2. `Cargo.lock` (**EDIT** — updated by Cargo only to add `"lc-data"` to `lc-sim`'s dependency list; minimal diff).
3. `crates/lc-sim/src/map_load.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; ~260–350 non-test lines + >= 6 unit tests).
4. `crates/lc-sim/src/world.rs` (**EDIT** — add `pub fn from_map(seed: u64, player_count: u32, starting_credits: u32, map: &MapData) -> Result<Self, MapLoadError>` only; zero changes to `SNAPSHOT_FORMAT_VERSION`, `WorldSnapshot`, `to_snapshot`, `from_snapshot`, `hash_state`, or `step_tick`).
5. `crates/lc-sim/src/lib.rs` (**EDIT** — add `mod map_load;` and `pub use map_load::{...};` re-exporting all public items from `map_load`).
6. `crates/lc-sim/tests/p2o_map_load.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; >= 4 integration tests using `include_str!` on real `crates/lc-data/tests/fixtures/data/maps/*.data` fixtures — zero `std::fs`).
7. `docs/godot-port/SIM_INVARIANTS.tsv` (**EDIT** — update only the `mutated_in_tick_phase` and `test_ids` cells of `SI-P2C-09` and `SI-P2N-06` to record `World::from_map` construction and the new `p2o_*` tests; NO new rows; preserve header, row order, 11 tab-separated columns, pure LF, trailing newline, and all existing `test_ids`).

## NEVER-EDIT / locked files

- `LICENSE.md`, `docs/godot-port/LOCKED_ORACLES.json`, `docs/godot-port/oracles/**`, `docs/godot-port/scenarios/**`, `docs/godot-port/BEHAVIOR_PARITY.tsv`, `docs/godot-port/spec/**` (except this already-committed card).
- `crates/lc-data/**`, `crates/lc-math/**`, `crates/lc-net/**`, `crates/lc-gdext/**`, `crates/lc-soak/**`.
- `crates/lc-sim/src/{brain,clock,combat,components,death,entity,execution,locomotor,motion,partition,path_grid,path_ops,pathfinder,physics,projectile,shroud,turret,weapon}.rs`.
- All existing `crates/lc-sim/tests/p2a..p2n*.rs` and `crates/lc-sim/tests/c3_damage_golden.rs`.
- `tools/**`, `scripts/**`, `godot/**`.

## Hard rules (machine gates enforce)

- **Subagents MUST NOT run `cargo`, `rustc`, `rustfmt`, `clippy`, `godot`, or `git`.** Orchestrator runs all builds, tests, formatting, and commits serially (Rule 2).
- Non-test code in `lc-sim`: zero floats (`f32`/`f64` tokens or float literals), zero `HashMap`/`HashSet`, zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`/`Instant`/`SystemTime`, zero `std::fs` (also forbidden in tests by Clippy `disallowed_methods`), zero `.unwrap()`/`.expect(`. Use `Result`/`Option` + `match`/`if let`/`?` (Rules 9–12).
- Avoid narrowing/raw `as` casts: use `i64::from`, `i128::from`, `u128::from`, `u32::try_from`, `usize::try_from` with typed errors. Clippy `-D warnings` must pass on all targets (Rules 13–14).
- Debug vs release equivalence: explicit `wrapping_*`/`saturating_*`/`checked_*` arithmetic; zero side effects in `debug_assert!`.
- SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` at top of every new Rust file. Pure LF line endings, no trailing whitespace, `cargo fmt --all -- --check` clean. No `todo!()`/`unimplemented!()`/dummy success/paragraph excuse comments (Rules 6, 7, 28).
- `MapLoadError` does NOT derive `Serialize`/`Deserialize` (`PORTING.md` §5.1). `World::from_map` must satisfy Rule 32 snapshot totality (`World::from_snapshot(&world.to_snapshot())` is guaranteed `Ok`).
- Tests must not be tautological: assert exact pinned fixture integers (never computed by calling production helpers); negative tests verify a valid counter-case succeeds; use `include_str!` (never `std::fs`); return `Result<(), String>` where fallible and avoid `.unwrap()`/`.expect(`.

## Clean-room / spec references

- `PLAN.md` §6.1/§6.4 & `PORTING.md` §1: `lc-sim` may depend on pure-Rust `lc-data` (`serde`/`serde_json`, zero `godot`, zero `std::fs`, zero floats in `maps.rs`).
- `SPEC_FREEZE.md` §6/§9/§16 & `docs/godot-port/spec/maps_spec.json` (`"map_xy_factor": "10.0"`, canonicalized to `"world_xy_factor": "10"` in `crates/lc-data/src/validate.rs:3488` and all 9 `.data` fixtures): `MAP_XY_FACTOR = 10.0`, `MAP_HEIGHT_SCALE = 0.625` (`5/8`), `BORDER = 10`, playable cell `(px, py)` maps to height-grid vertex `(px + border, py + border)` and covers world `[px*10, (px+1)*10] x [py*10, (py+1)*10]`.
- `Core/GameEngineDevice/Source/W3DDevice/GameClient/WorldHeightMap.cpp:2400-2418`: `PATHFIND_CLIFF_SLOPE_LIMIT_F = 9.8f`; `isCliff = (maxZ - minZ > 9.8)` over the 4 corners `(x,y), (x+1,y), (x,y+1), (x+1,y+1)`. Exact integer form with `0.625 = 5/8`: `(max_h - min_h) * 5/8 > 9.8 <=> 25 * delta > 392 <=> delta >= 16`. (Note: for `border == 0`, `sample_height` intentionally clamps edge lookups to `width - 1`/`height - 1` rather than returning `0` as in `WorldHeightMap.h:274-281`, avoiding artificial cliff walls at the map edge; on `border >= 1` maps clamping never triggers.)
- `Core/GameEngine/Source/GameLogic/AI/AIPathfind.cpp:809-842`: cell is `CELL_WATER` if any of its 4 corners is underwater (water overrides cliff), else `CELL_CLIFF`, else `CELL_CLEAR`.
- `Core/GameEngine/Source/GameLogic/Map/PolygonTrigger.cpp:461-497`: `pointInTrigger` AABB rejection + even-odd ray-cast excluding horizontal edges and using half-open Y intervals. (Note: `lc-sim` uses exact signed 256-bit rational comparison rather than C++ 32-bit `Int`/`f32` math per Rule 9.)
- `Core/GameEngine/Source/GameLogic/Map/TerrainLogic.cpp:2174-2240`: `isUnderwater` / `getWaterHandle` selects highest water polygon `surface_z` at `(x, y)` and checks `terrainHeight < waterZ`. (Intentional clean-room divergences from `TerrainLogic.cpp:2219,2238`: uses `best_z: Option<i64>` without a `0.0f` floor so negative `surface_z` works cleanly, and uses `surface_z == max(p[2])` matching `crates/lc-data/src/validate.rs:3644-3649` rather than `getPoint(0)->z`; all 9 real fixtures have flat `surface_z = 24`.)
- `crates/lc-data/src/maps.rs`: `MapData` and `WaterPolygonDef` schemas.
- `crates/lc-data/src/validate.rs:3644-3649`: `water.surface_z` equals the max `p[2]` across `water.points`.
- `REVIEW_RULES.md`: Rules 1, 2, 3, 5, 6, 7, 9, 10, 12, 13, 14, 17, 18, 26, 28, 29, 32, 40.

---

## 1. `crates/lc-sim/src/map_load.rs` (exact API & semantics)

### Constants

```rust
pub const MAP_XY_FACTOR_STR: &str = "10";
pub const MAP_HEIGHT_SCALE_STR: &str = "0.625";
pub const MAP_HEIGHT_SCALE_NUM: i128 = 5; // exact 0.625 = 5/8
pub const MAP_HEIGHT_SCALE_DEN: i128 = 8;
pub const MAP_PATH_CELLS_PER_SHROUD_CELL: u32 = 4; // 40.0 / 10.0
pub const MAP_CLIFF_DELTA_HEIGHT_THRESHOLD: u8 = 16; // exact (max_h - min_h) * 5/8 > 9.8 <=> 25*delta > 392 <=> delta >= 16
pub const MAX_MAP_WATER_POLYGONS: usize = 256;
pub const MAX_MAP_WATER_POLYGON_POINTS: usize = 4_096;
pub const MAX_MAP_WATER_COORD_ABS: i64 = 1_000_000_000;
```

### Error Type

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MapLoadError {
    InvalidDimensions,
    InvalidHeightsLength,
    UnsupportedScale,
    InvalidWaterPolygon,
    TooManyWaterPolygons,
    InvalidPlayerCount,
    PathGridFailed(PathGridError),
    ShroudGridFailed(ShroudError),
}
```
Implement `std::fmt::Display` and `std::error::Error`.

### Public Functions

1. `pub fn shroud_dimensions_for_playable(playable_width: u32, playable_height: u32) -> Result<(u32, u32), MapLoadError>`
   - Reject `playable_width == 0 || playable_height == 0 || playable_width > MAX_PATH_GRID_DIMENSION || playable_height > MAX_PATH_GRID_DIMENSION` (`InvalidDimensions`).
   - Compute `sw = playable_width.div_ceil(MAP_PATH_CELLS_PER_SHROUD_CELL)`, `sh = playable_height.div_ceil(MAP_PATH_CELLS_PER_SHROUD_CELL)`.
   - Defensively verify `sw <= MAX_SHROUD_GRID_DIMENSION && sh <= MAX_SHROUD_GRID_DIMENSION` (`InvalidDimensions`).
   - Return `Ok((sw, sh))`.

2. `pub const fn is_cliff_cell_heights(h00: u8, h10: u8, h01: u8, h11: u8) -> bool`
   - Compute `min_h` and `max_h` over the 4 corners using `u8` comparisons (zero floats, zero overflow).
   - Return `max_h.saturating_sub(min_h) >= MAP_CLIFF_DELTA_HEIGHT_THRESHOLD` (`16`).
   - Exact match to C++ `WorldHeightMap.cpp:2400-2418`: `delta = 15 => 9.375 <= 9.8` (`false`), `delta = 16 => 10.0 > 9.8` (`true`).

3. `pub fn point_in_water_polygon(points: &[[i64; 3]], world_x: i64, world_y: i64) -> bool`
   - Exact rational integer equivalent of C++ `PolygonTrigger::pointInTrigger` (`PolygonTrigger.cpp:461-497`), avoiding C++ 32-bit `Int`/`f32` overflow and rounding.
   - If `points.len() < 3`, return `false`.
   - Compute AABB `[min_x, max_x] x [min_y, max_y]`; if `(world_x, world_y)` is outside AABB, return `false`.
   - For each edge `pt1 = points[i]`, `pt2 = points[(i + 1) % points.len()]`:
     - `if y1 == y2 { continue; }`
     - `if y1 < world_y && y2 < world_y { continue; }`
     - `if y1 >= world_y && y2 >= world_y { continue; }`
     - `if x1 < world_x && x2 < world_x { continue; }`
     - `dy = i128::from(y2) - i128::from(y1)` (nonzero), `dx = i128::from(x2) - i128::from(x1)`.
     - Compare `a * b` vs `c * d` where `a = dx`, `b = i128::from(world_y) - i128::from(y1)`, `c = i128::from(world_x) - i128::from(x1)`, `d = dy` using private exact `cmp_i128_product(a, b, c, d) -> Ordering`: fast path via `checked_mul`, fallback via exact signed 256-bit multiplication (`u128` split into 64-bit hi/lo limbs) so arbitrary `i64::MIN`/`i64::MAX` inputs never panic or lose precision.
     - If `(dy > 0 && ord != Ordering::Less) || (dy < 0 && ord != Ordering::Greater)`, toggle `inside = !inside`.
   - Return `inside`.

4. Shared private `validate_map_geometry(map: &MapData) -> Result<ValidatedMapGeometry, MapLoadError>`
   - Require `map.world_xy_factor == MAP_XY_FACTOR_STR && map.height_scale == MAP_HEIGHT_SCALE_STR` (`UnsupportedScale`).
   - Require `playable_width` and `playable_height` convert to `u32` in `1..=MAX_PATH_GRID_DIMENSION` (`InvalidDimensions`).
   - Require `border` converts to `u32` in `0..=MAX_PATH_GRID_DIMENSION` (`InvalidDimensions`).
   - Checked `expected_w = playable_width + 2 * border`, `expected_h = playable_height + 2 * border`; require `u32::try_from(map.width) == Ok(expected_w)` and `u32::try_from(map.height) == Ok(expected_h)` (`InvalidDimensions`).
   - Checked `expected_cells = usize::try_from(expected_w).map_err(|_| MapLoadError::InvalidDimensions)?.checked_mul(usize::try_from(expected_h).map_err(|_| MapLoadError::InvalidDimensions)?).ok_or(MapLoadError::InvalidDimensions)?;`; require `map.heights.len() == expected_cells` (`InvalidHeightsLength`).

5. `pub fn build_path_grid_from_map(map: &MapData) -> Result<PathGrid, MapLoadError>`
   - Call `validate_map_geometry(map)?`.
   - Validate `map.water_polygons.len() <= MAX_MAP_WATER_POLYGONS` (`TooManyWaterPolygons`).
   - Pre-validate and prepare each `WaterPolygonDef`:
     - Require `3 <= wp.points.len() <= MAX_MAP_WATER_POLYGON_POINTS` (`InvalidWaterPolygon`).
     - Require every coordinate `[x, y, z]` is within `-MAX_MAP_WATER_COORD_ABS..=MAX_MAP_WATER_COORD_ABS` (`InvalidWaterPolygon`).
     - Require `wp.surface_z` parses strictly as canonical ASCII `i64` (`wp.surface_z.parse::<i64>()` succeeds AND `parsed.to_string() == wp.surface_z`) AND `parsed == max_z` (max of `p[2]` across `wp.points`, matching `lc-data/src/validate.rs:3644-3649`) (`InvalidWaterPolygon`).
     - Precompute AABB `(min_x, max_x, min_y, max_y, surface_z)`.
   - Helper `sample_height(vx: u32, vy: u32) -> u8`:
     - `gx = vx.saturating_add(border).min(width - 1)`, `gy = vy.saturating_add(border).min(height - 1)` (handles `border == 0` cleanly without OOB; on `border >= 1` maps, never clamps).
     - Index `map.heights[gy * width + gx]` via safe `.get(...).copied().unwrap_or(0)` (bounds guaranteed by validation).
   - Precompute `underwater: Vec<bool>` of size `(playable_w + 1) * (playable_h + 1)`:
     - Skip polygon loop when `prepared_waters.is_empty()`.
     - For `vy in 0..=playable_h`, `vx in 0..=playable_w`:
       - `wx = i64::from(vx) * 10`, `wy = i64::from(vy) * 10`.
       - Find highest `surface_z: Option<i64>` among prepared polygons whose AABB contains `(wx, wy)` and `point_in_water_polygon(wp.points, wx, wy)` is `true` (`best_z.is_none_or(|z| wp.surface_z >= z)`).
       - If `Some(water_z)`: check `i128::from(sample_height(vx, vy)) * MAP_HEIGHT_SCALE_NUM < i128::from(water_z) * MAP_HEIGHT_SCALE_DEN`. If true, mark vertex underwater.
   - Classify each playable cell `(px, py)` in row-major order (`py in 0..playable_h`, `px in 0..playable_w`):
     - If any of the 4 corner vertices `(px, py)`, `(px + 1, py)`, `(px, py + 1)`, `(px + 1, py + 1)` is underwater -> `PathTerrain::Water` (water overrides cliff, matching `AIPathfind.cpp:826-835`).
     - Else if `is_cliff_cell_heights(h00, h10, h01, h11)` -> `PathTerrain::Cliff`.
     - Else -> `PathTerrain::Clear`.
   - Return `PathGrid::new(playable_w, playable_h, terrain).map_err(MapLoadError::PathGridFailed)`.

6. `pub fn build_shroud_grid_from_map(map: &MapData, player_count: u32) -> Result<ShroudGrid, MapLoadError>`
   - Reject `player_count == 0 || player_count > MAX_SHROUD_PLAYERS` (`InvalidPlayerCount`).
   - Call `validate_map_geometry(map)?`.
   - Compute `(sw, sh) = shroud_dimensions_for_playable(geom.playable_width, geom.playable_height)?`.
   - Return `ShroudGrid::new(sw, sh, player_count).map_err(MapLoadError::ShroudGridFailed)`.

---

## 2. `crates/lc-sim/src/world.rs` & `crates/lc-sim/src/lib.rs` edits

### `crates/lc-sim/src/world.rs`
Add `use lc_data::MapData;` and `use crate::map_load::{MapLoadError, build_path_grid_from_map, build_shroud_grid_from_map};` (and `MAX_SHROUD_PLAYERS` from `crate::shroud`), and add:

```rust
pub fn from_map(
    seed: u64,
    player_count: u32,
    starting_credits: u32,
    map: &MapData,
) -> Result<Self, MapLoadError>
```
- Reject `player_count == 0 || player_count > MAX_SHROUD_PLAYERS` (`MapLoadError::InvalidPlayerCount`).
- Build `path_grid = build_path_grid_from_map(map)?` and `shroud = build_shroud_grid_from_map(map, player_count)?`.
- Construct `let mut world = Self::new(seed, player_count, starting_credits); world.path_grid = path_grid; world.shroud = shroud; Ok(world)`.
- Do **NOT** alter `SNAPSHOT_FORMAT_VERSION` (`12`), `WorldSnapshot`, `to_snapshot`, `from_snapshot`, `hash_state`, or `step_tick`.
- Because `treasuries.len() == player_count as usize == shroud.player_count() as usize`, `World::from_snapshot(&world.to_snapshot())` is guaranteed `Ok` (Rule 32).

### `crates/lc-sim/src/lib.rs`
Add `mod map_load;` and re-export:
`MAP_CLIFF_DELTA_HEIGHT_THRESHOLD`, `MAP_HEIGHT_SCALE_DEN`, `MAP_HEIGHT_SCALE_NUM`, `MAP_HEIGHT_SCALE_STR`, `MAP_PATH_CELLS_PER_SHROUD_CELL`, `MAP_XY_FACTOR_STR`, `MAX_MAP_WATER_COORD_ABS`, `MAX_MAP_WATER_POLYGON_POINTS`, `MAX_MAP_WATER_POLYGONS`, `MapLoadError`, `build_path_grid_from_map`, `build_shroud_grid_from_map`, `is_cliff_cell_heights`, `point_in_water_polygon`, `shroud_dimensions_for_playable`.

---

## 3. `docs/godot-port/SIM_INVARIANTS.tsv` edits

No new rows (no new mutable `World` fields or snapshot fields). Update only:
- `SI-P2C-09` (`mutated_in_tick_phase` and `test_ids` cells): mention `World::from_map` construction via `build_path_grid_from_map` and append new `p2o_*` test IDs.
- `SI-P2N-06` (`mutated_in_tick_phase` and `test_ids` cells): mention `World::from_map` construction via `build_shroud_grid_from_map` and append new `p2o_*` test IDs.

Preserve header, row order, 11 tab-separated columns, pure LF, trailing newline, and all existing `test_ids`.

---

## 4. Required Tests (`>= 10` new: `233 -> >= 243`)

### Unit tests in `crates/lc-sim/src/map_load.rs` (`>= 6`)
1. `shroud_dimensions_ceiling_and_bounds`: exact values `1->1`, `4->1`, `5->2`, `120->30`, `160->40`, `200->50`, `240->60`, `512->128`, plus `0` and `513` return `InvalidDimensions`.
2. `cliff_threshold_exact_boundary_and_water_override`: `delta=15` is `Clear`, `delta=16` is `Cliff`, and an underwater corner overrides a cliff cell to `Water`.
3. `point_in_water_polygon_rect_concave_slanted_and_extreme_i64`: rect half-open edge parity (`(0,700)`, `(0,800)`, `(10,700)` false; `(10,710)`, `(1600,900)` true), concave L-shape interior/notch, slanted triangle, and extreme `i64::MIN`/`i64::MAX` coordinates without panic/overflow.
4. `build_path_grid_overlapping_water_polygons_and_negative_surface_z`: highest `surface_z` wins even when a lower polygon would fail `h < z`, and negative `surface_z` works cleanly without being masked by a `0` sentinel.
5. `build_path_grid_zero_border_edge_clamping_and_zones`: minimal synthetic map with `border == 0`, verifying right/top edge cells classify without panic and 4-connected zones build cleanly.
6. `map_load_validation_rejects_malformed_inputs`: covers `InvalidDimensions`, `InvalidHeightsLength`, `UnsupportedScale`, `InvalidWaterPolygon` (`< 3` points, non-canonical `surface_z`, `surface_z != max_z`, coord `> MAX_MAP_WATER_COORD_ABS`), `TooManyWaterPolygons`, `InvalidPlayerCount` (`0` and `65`), with a valid positive counter-case succeeding.

### Integration tests in `crates/lc-sim/tests/p2o_map_load.rs` (`>= 4`, using `include_str!` only)
1. `p2o_all_nine_map_fixtures_exact_path_and_shroud_counts`: loads all 9 fixtures from `crates/lc-data/tests/fixtures/data/maps/*.data`, asserts exact pinned dimensions, shroud dims, `Clear`/`Water`/`Cliff` counts, `zones_dirty() == false`, and `zone_count() == Some(1)`:
   - `campaign_china`, `emerald_crossing`: `160x160`, shroud `40x40`, `23_686` clear, `1_914` water, `0` cliff
   - `campaign_usa`, `dustbowl_valley`: `160x160`, shroud `40x40`, `25_600` clear, `0` water, `0` cliff
   - `frostline_ridge`, `iron_metropolis`: `200x200`, shroud `50x50`, `40_000` clear, `0` water, `0` cliff
   - `campaign_gla`, `six_peaks_basin`: `240x240`, shroud `60x60`, `57_600` clear, `0` water, `0` cliff
   - `shellmapliberatedcommander`: `120x120`, shroud `30x30`, `14_400` clear, `0` water, `0` cliff
2. `p2o_emerald_crossing_player_starts_and_river_ford_pathfinding`: verifies `player_starts` `(32,32)` and `(128,128)` on `emerald_crossing` are `Clear` in zone `1`, river center cells are `Water`, and `Pathfinder` routes `(32,32) -> (128,128)` across the ford with `PathOutcome::Found` and zero `Water` cells in the returned path.
3. `p2o_world_from_map_snapshot_json_roundtrip_and_twin_continuation`: `World::from_map` on `emerald_crossing` with `player_count = 2`, checks `path_grid` & `shroud` dimensions, `SNAPSHOT_FORMAT_VERSION == 12`, `World::from_snapshot(&w.to_snapshot())` + `serde_json` roundtrip exact hash parity, 30-tick twin continuation parity, and `player_count` `0`/`65` rejection.
4. `p2o_world_from_map_shroud_reveal_and_pathfind_integration`: loads `emerald_crossing` via `World::from_map`, attaches a unit with vision + path request via snapshot roundtrip, runs `step_ticks` to confirm real map `PathGrid` + `ShroudGrid` operate end-to-end inside `World::step_tick()` with zero desync.

---

## 5. Machine gate expectations

Orchestrator runs after implementation and after any review fixes:
1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `py -3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json`
4. `cargo test --workspace` (`>= 243` passed, 0 failed, 0 ignored)
5. `cargo test --workspace --release`
6. `py -3 scripts/ci_phase0.py` (`CI PHASE 0 PASSED`, Godot E2E + Phase 1 PCK gate PASS)
7. `git diff Cargo.lock` touches only `lc-sim`'s dependency list (`"lc-data"` added).
