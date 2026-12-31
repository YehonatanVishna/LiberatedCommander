# Spec Card `INC-P2-S` — `MapView` Terrain Mesh, Water Mesh, Shared Height Sampling & Live `SimRoot` Map Bootstrap

- **id:** `INC-P2-S`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat & Debug Playable View)
- **title:** Rust terrain mesh builder (`MapView` Node3D with 32×32-quad chunks, border-aware world coordinates, gradient normals, tiled UVs), validated water polygon meshes at `surface_z`, shared exact height sampling through `CameraMapData`, and `SimRoot` map-world bootstrap from `DataCatalog`
- **depends_on:** `INC-P1-E` (`GameDatabase`, `MapData`, `DataCatalog`), `INC-P2-O` (map height/XY constants), `INC-P2-R` (`CameraMapData::height_at_world`, `parse_plain_decimal_f64`, headless fixture gate conventions), Phase 0 `SimRoot` E2E / Phase 1 fixture data (`crates/lc-data/tests/fixtures/data/**`)
- **non-goals:** **no** terrain splat textures/shader/lighting/weather/props/shroud/water animation or water material (rendered geometry only); **no** `ViewSync`, entity view pools, entity rendering, debug entity spawning, selection/input/orders/FX/HUD; **no** changes to `camera_rig.rs` (`CameraMapData`/`CameraRig` stay untouched and reuse its public height sampler); **no** sim changes (`lc-sim`/`lc-data`/`lc-math`/`lc-net`/`lc-soak` all untouched; `SNAPSHOT_FORMAT_VERSION` stays `12`; no `SIM_INVARIANTS.tsv` rows because all new state is client presentation state); **no** `DataCatalog` JSON API changes; **no** `Cargo.toml`/`Cargo.lock` changes; **no** edits to existing Phase 0/1/phase-2 camera Godot scripts or existing Python tests.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-gdext/src/map_view.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; pure `TerrainMap`/`TerrainChunk`/`TerrainMeshData`/`WaterPolygonView`/`MapViewError` core + Godot `MapView` class + 10 `#[cfg(test)]` unit tests).
2. `crates/lc-gdext/src/lib.rs` (**EDIT** — add `mod map_view;` and re-export `MapView`, `MapViewError`, `TerrainChunk`, `TerrainMap`, `TerrainMeshData`, `WaterPolygonView`, `MAX_WATER_COORD_ABS`, `MAX_WATER_POLYGONS`, `MAX_WATER_POLYGON_POINTS`, `MAX_WATER_SURFACE_Z_ABS`, `TERRAIN_CHUNK_CELLS`, `TERRAIN_NORMAL_Y`, `TERRAIN_UV_WORLD_UNITS`; add `SimRoot` fields/constants/methods in §4 using existing imports; existing `SimRoot` methods/signatures behavior unchanged apart from the new bootstrap path).
3. `godot/scenes/Main.tscn` (**EDIT** — add `[node name="MapView" type="MapView" parent="."]`; keep `Main`, `SimRoot`, `StatusLabel`, `CameraRig`, `Camera3D` unchanged).
4. `Tests/godot_e2e/phase2_map_view.gd` (**NEW** — SPDX header comment; headless Godot terrain/water/map-bootstrap gate script).
5. `scripts/run_godot_phase2_map_view_gate.py` (**NEW** — SPDX header; cross-platform driver; pure stdlib; temp project with fixture `data/`, no `--import`).
6. `scripts/ci_phase0.py` (**EDIT** — add `"tools.asset_gen.tests.godot_port.test_phase2_map_view_gate"` to `GODOT_PORT_TEST_MODULES` and add the new gate step immediately after the existing Phase 2 camera gate; no other changes).
7. `tools/asset_gen/tests/godot_port/test_phase2_map_view_gate.py` (**NEW** — SPDX header; pure stdlib, zero skips, temp dirs only).

## NEVER-EDIT / locked files

- `LICENSE.md`, `docs/godot-port/LOCKED_ORACLES.json`, `docs/godot-port/oracles/**`, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this already-committed card), `docs/godot-port/SIM_INVARIANTS.tsv`, `docs/godot-port/BEHAVIOR_PARITY.tsv`.
- `Cargo.toml`, `Cargo.lock`, `crates/lc-data/**`, `crates/lc-math/**`, `crates/lc-net/**`, `crates/lc-sim/**`, `crates/lc-soak/**`, `crates/lc-gdext/src/camera_rig.rs`, `crates/lc-gdext/src/data_catalog.rs`, `crates/lc-gdext/Cargo.toml`.
- `scripts/run_godot_e2e.py`, `scripts/run_godot_phase1_gate.py`, `scripts/run_godot_phase2_camera_gate.py`, `Tests/godot_e2e/phase0_sim_root_e2e.gd`, `Tests/godot_e2e/phase1_exit_gate.gd`, `Tests/godot_e2e/phase2_camera_rig.gd`, `tools/asset_gen/**` except the new Python test file.
- `godot/project.godot`, `godot/LiberatedCommander.gdextension`, `godot/bin/**`.

## Hard rules (machine gates enforce)

- **Subagents MUST NOT run `git`, `cargo`, `rustc`, `rustfmt`, `clippy`, or `godot`.** Orchestrator runs all builds/tests/commits serially (Rule 2).
- `lc-gdext` is the presentation boundary: `f64`/`f32` conversions are allowed here, but **zero `std::fs`/`fs::`** (`review_guard.py` `NO_STD_FS_BRIDGE`), no `unsafe` additions, no `todo!()`, no `unimplemented!()`, no stubs, and no `.unwrap()`/`.expect(` in new production code or tests. Tests return `Result<(), String>` where fallible and use `.map_err(|e| e.to_string())?` / explicit `match` (never `unwrap`/`expect`).
- No `#[ignore]`; no deleted/weakened assertions; existing tests unchanged. SPDX header on every new file; pure LF; no trailing whitespace; `cargo fmt --all -- --check` clean.
- Borrow discipline (Rule 19): copy `MapData`/catalog data out of `Gd<DataCatalog>`'s `bind()` (`let map = { let catalog_ref = catalog.bind(); ... map.clone() };`) and drop the catalog borrow before mutating `MapView`/`SimRoot` or calling Godot node methods. Never hold a `Gd<...>` borrow while calling another Godot object.
- Godot node lifetime (Rule 20): `MapView` reuses its direct `"TerrainMesh"` and `"WaterMesh"` `MeshInstance3D` children on repeated loads (never creates duplicates); gate script `queue_free()`s added nodes and waits 3 frames before `quit(0)`. No `std::fs` in `lc-gdext`; gate driver uses Python stdlib only.
- Tests must be non-tautological: expected numeric values in §5 are independent fixtures from committed map JSON/standard formulas, never computed by calling the production helper under test; negative tests include positive counter-cases. GDScript numeric assertions use negated comparisons (`if not (absf(a - b) <= tol)`) so NaN fails closed.
- `is_instance_valid` guards around any cached or freed Godot node before touching it in the gate cleanup.

## Clean-room / spec references

- `PLAN.md` §9.1 (terrain mesh chunks, height formula, water triangulation), §6.3 (sim `(x,y,z)` → Godot `(x,z,-y)`), §6.4 (gdext bridge rules).
- `SPEC_FREEZE.md` §16: height world Z = `height_byte × 0.625`; grid vertex `(gx, gy)` world = `((gx - border) * 10, (gy - border) * 10)`; playable extent `0..playable_width*10 / 0..playable_height*10`; water surface world Z = polygon `surface_z` (24.0 for the fixture maps).
- `PORTING.md` §2 rule 6 (`to_godot(x,y,z) = (x,z,-y)`); `docs/godot-port/spec/cards/INC-P2-R.md` (camera height sampler/fixtures + headless gate pattern); `docs/godot-port/spec/cards/INC-P2-O.md` (map geometry validation constants).

---

## 1. Pure terrain/water core in `crates/lc-gdext/src/map_view.rs` (public, re-exported from `lib.rs`)

```rust
pub const TERRAIN_CHUNK_CELLS: u32 = 32;
pub const TERRAIN_NORMAL_Y: f64 = 32.0;
pub const TERRAIN_UV_WORLD_UNITS: f64 = 40.0;
pub const MAX_WATER_POLYGONS: usize = 256;
pub const MAX_WATER_POLYGON_POINTS: usize = 4_096;
pub const MAX_WATER_COORD_ABS: i64 = 1_000_000_000;
pub const MAX_WATER_SURFACE_Z_ABS: f64 = 1_000_000.0;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MapViewError {
    InvalidMap,       // map geometry/heights/water polygon validation failed
    MissingDatabase,  // DataCatalog has no loaded database
    MissingMap,       // requested map id not in database
}
```
- `Display`: exact messages `"invalid map data for terrain view"`, `"data catalog has no loaded database"`, `"map not found"`; implement `std::error::Error`. No serde on this error.

```rust
#[derive(Clone, Debug, PartialEq)]
pub struct WaterPolygonView {
    pub name: String,
    pub points: Vec<[f64; 2]>, // SAGE world x, y in input vertex order
    pub surface_z: f64,        // world Z height of the water plane
}

#[derive(Clone, Debug, PartialEq)]
pub struct TerrainMap {
    grid: CameraMapData,                 // private
    water_polygons: Vec<WaterPolygonView>, // private
}
```
`TerrainMap` methods:
- `pub fn from_map(map: &MapData) -> Result<Self, MapViewError>`:
  - `let grid = CameraMapData::from_map(map).map_err(|_| MapViewError::InvalidMap)?;` (reuses the exact validated dimension/height/scale/initial-camera contract; any camera-map error becomes `InvalidMap`).
  - Validate water polygons (in input order): if `map.water_polygons.len() > MAX_WATER_POLYGONS` -> `Err(InvalidMap)`; for each polygon require `3 <= points.len() <= MAX_WATER_POLYGON_POINTS` and every point's all three coordinates `x`, `y`, `z` satisfy `i128::from(coord).abs() <= i128::from(MAX_WATER_COORD_ABS)` (parity with `lc-sim::map_load` water validation; safe for `i64::MIN`, never panics); parse `surface_z` with `parse_plain_decimal_f64(&poly.surface_z).map_err(|_| MapViewError::InvalidMap)?` and require `surface_z.abs() <= MAX_WATER_SURFACE_Z_ABS`; copy `name`, points as `[x as f64, y as f64]` (i64→f64 presentation conversion), surface_z. A polygon's `[2]` z component is validated but its value is not used for the rendered water plane (surface Z comes from `surface_z` per `SPEC_FREEZE.md` §16).
  - On success store validated grid + polygons.
- `pub fn width(&self) -> u32`, `height(&self) -> u32`, `border(&self) -> u32`, `playable_width(&self) -> u32`, `playable_height(&self) -> u32` (delegate to `CameraMapData` fields);
- `pub fn bounds_width_world(&self) -> f64` / `bounds_height_world(&self) -> f64` (delegate to `CameraMapData`);
- `pub fn height_at_world(&self, x: f64, y: f64) -> f64` (delegate to `CameraMapData::height_at_world`; this is the single shared exact bilinear×0.625 formula used by camera and terrain view);
- `pub fn water_polygons(&self) -> &[WaterPolygonView]`;
- `pub fn build_mesh_data(&self) -> TerrainMeshData`.

```rust
#[derive(Clone, Debug, PartialEq)]
pub struct TerrainChunk {
    pub chunk_x: u32,
    pub chunk_y: u32,
    pub start_gx: u32,
    pub start_gy: u32,
    pub vertex_width: u32,
    pub vertex_height: u32,
    pub positions: Vec<[f64; 3]>, // (world_x, height_world, world_z_godot)
    pub normals: Vec<[f64; 3]>,
    pub uvs: Vec<[f64; 2]>,
    pub indices: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TerrainMeshData {
    pub chunks_x: u32,
    pub chunks_y: u32,
    pub chunks: Vec<TerrainChunk>,
    pub total_vertex_count: usize,   // sum of chunk.positions.len()
    pub total_triangle_count: usize, // sum of chunk.indices.len() / 3
}
```
Exact chunk/mesh rules (`build_mesh_data`):
- Cells along X = `width - 1`, along Y = `height - 1` (unsigned; `width/height >= 1` from `from_map`). `chunks_x = if cells_x == 0 { 0 } else { (cells_x + TERRAIN_CHUNK_CELLS - 1) / TERRAIN_CHUNK_CELLS }`; `chunks_y` same. `1×1` maps yield `chunks = []`, both totals `0`.
- Chunk enumeration is `cy` outer ascending `0..chunks_y`, `cx` inner ascending `0..chunks_x`. `start_gx = cx * 32`, `start_gy = cy * 32`; `cells_in_chunk_x = min(32, (width - 1) - start_gx)`, same for Y; `vertex_width = cells_in_chunk_x + 1`, `vertex_height = cells_in_chunk_y + 1`; local index `ly * vertex_width + lx` for `ly in 0..vertex_height`, `lx in 0..vertex_width` (row-major Y outer, X inner).
- For each local vertex at global `gx = start_gx + lx`, `gy = start_gy + ly`:
  - `world_x = (f64::from(gx) - f64::from(border)) * 10.0`;
  - `world_z = -(f64::from(gy) - f64::from(border)) * 10.0`;
  - `height_world = f64::from(heights[gy * width + gx]) * 0.625`;
  - `positions[idx] = [world_x, height_world, world_z]`.
  - Neighbor heights use full-grid clamped indices: `gx_left = gx.saturating_sub(1)`, `gx_right = (gx + 1).min(width - 1)`, `gy_down = gy.saturating_sub(1)`, `gy_up = (gy + 1).min(height - 1)`; `h_left = heights[gy*w + gx_left]`, `h_right = heights[gy*w + gx_right]`, `h_down = heights[gy_down*w + gx]`, `h_up = heights[gy_up*w + gx]`.
  - `nx = f64::from(h_left) - f64::from(h_right)`, `ny = TERRAIN_NORMAL_Y` (`32.0`), `nz = f64::from(h_up) - f64::from(h_down)`; `len = (nx*nx + ny*ny + nz*nz).sqrt()` (always `>= 32.0 > 0`); `normals[idx] = [nx/len, ny/len, nz/len]`.
  - `uvs[idx] = [(world_x / TERRAIN_UV_WORLD_UNITS), (-world_z / TERRAIN_UV_WORLD_UNITS)]` (equivalently `(world_x/40, world_y_sage/40)`).
- Indices per cell `(lx, ly)` in `0..cells_in_chunk_x`, `0..cells_in_chunk_y`, row-major Y outer/X inner: `i0 = ly*w + lx`, `i1 = i0 + 1`, `i2 = i0 + w`, `i3 = i2 + 1`; append `[i0, i1, i2, i1, i3, i2]` (Godot uses clockwise front-face winding; with x east, z south and y up this order is clockwise when viewed from above, so front faces point upward `+Y`). All indices are `u32` local vertex indices; `indices.len() = cells_x*cells_y*6`.
- Totals computed while building: `total_vertex_count` sum of chunk vertex counts, `total_triangle_count` sum of chunk triangle counts. Duplicate seam vertices across adjacent chunks are intentional (each chunk owns its 33×33 or edge-clipped vertices).

## 2. Godot `MapView` class in `map_view.rs`

```rust
#[derive(GodotClass)]
#[class(base=Node3D)]
pub struct MapView {
    terrain: Option<TerrainMap>,
    last_error: String,
    base: Base<Node3D>,
}
```
- `INode3D::init` initializes `terrain = None`, `last_error = String::new()`, `base`. `ready()` is not overridden (no scene-tree mutation before load).
- Private mesh construction:
  - `fn build_terrain_mesh(terrain: &TerrainMap) -> Gd<ArrayMesh>`: create `ArrayMesh::new_gd()`, for each `TerrainChunk` build `VarArray` sized to array-max with entries at engine indices `godot::classes::mesh::ArrayType::VERTEX`, `godot::classes::mesh::ArrayType::NORMAL`, `godot::classes::mesh::ArrayType::TEX_UV`, `godot::classes::mesh::ArrayType::INDEX` (use `godot::obj::EngineEnum::ord`/typed conversion; do not cast raw ordinals; `ArrayType::MAX.ord()` gives the required array size `13`) populated with `PackedVector3Array` positions/normals, `PackedVector2Array` UVs, `PackedInt32Array` indices converted with `i32::try_from(index).unwrap_or(0)` (indices are locally bounded `<= 1088`); call `mesh.add_surface_from_arrays(godot::classes::mesh::PrimitiveType::TRIANGLES, &arrays)`. Chunk order defines surface order. Empty chunks -> `ArrayMesh` with 0 surfaces.
  - `fn build_water_mesh(terrain: &TerrainMap) -> Result<Gd<ArrayMesh>, MapViewError>`: for each `WaterPolygonView` in order, build `PackedVector2Array` of `(x as f32, -y as f32)` (Godot XZ plane), call `Geometry2D::singleton().triangulate_polygon(&poly_2d)`; if returned indices length `< 3` or `% 3 != 0` or any index is negative / `>= points.len()`, return `Err(MapViewError::InvalidMap)`; build vertices `[x as f32, surface_z as f32, -y as f32]`, normals `[0.0, 1.0, 0.0]`, UVs `[x as f32 / 40.0, y as f32 / 40.0]`; for each triangle triple `(a,b,c)` compute Godot-space right-hand cross-product Y of `(v_b - v_a) × (v_c - v_a)`; if `> 0.0` swap `b` and `c` before pushing indices (Godot clockwise front faces: final right-hand cross Y must be `< 0.0`, pointing the front face upward `+Y`); if the cross Y is exactly `0.0`, skip the degenerate triangle; if a polygon produces no emitted triangles, return `Err(MapViewError::InvalidMap)`. Add one surface per polygon (`surface_count == water_polygons.len()`). Empty water -> `ArrayMesh` with 0 surfaces.
  - Both mesh builders validate all arithmetic as presentation f64/f32; materials/shaders are not assigned in this increment.
- Helper `fn ensure_mesh_child(&mut self, name: &str) -> Gd<MeshInstance3D>`: if direct child `name` exists as `MeshInstance3D` via `self.base().try_get_node_as::<MeshInstance3D>(name)`, reuse it; else create `MeshInstance3D::new_alloc()`, `set_name(name)`, `self.base_mut().add_child(&node)`, return it. Both `"TerrainMesh"` and `"WaterMesh"` are direct children of `MapView`.
- `#[func] pub fn load_map_from_catalog(&mut self, catalog: Gd<DataCatalog>, map_id: GString) -> bool`:
  - In a scoped block borrowing `catalog.bind()`, get `database()`; missing -> error `"data catalog has no loaded database"` (or `MapViewError::MissingDatabase` Display); missing map -> error `"map not found"`; clone `MapData`; end borrow.
  - `let terrain = match TerrainMap::from_map(&map) { Ok(t)=>t, Err(e)=> { set last_error=e.to_string(); return false; } };`
  - Build terrain mesh and water mesh **before mutating self**; if `build_water_mesh` returns `Err(e)`, set `last_error = e.to_string()` and return false with previous terrain/meshes/last_error-unchanged-except-last_error (state unchanged).
  - On success: store `self.terrain = Some(terrain)`; get/create `TerrainMesh` and `WaterMesh` children; set each `mesh` (`set_mesh(&mesh)`); clear `last_error`; return true. On repeated load no duplicate child nodes are created.
- Read-only getters (`#[func]`):
  - `has_map(&self) -> bool`
  - `get_last_error(&self) -> GString`
  - `get_map_width(&self) -> i64`, `get_map_height(&self) -> i64`, `get_map_border(&self) -> i64` (return `0` when no map; conversions with `i64::from(u32)`);
  - `get_bounds_width_world(&self) -> f64`, `get_bounds_height_world(&self) -> f64` (`0.0` when no map);
  - `height_at_world(&self, x: f64, y: f64) -> f64` (`0.0` when no map; delegates to `TerrainMap::height_at_world`);
  - `get_chunk_count(&self) -> i64` (use stored `TerrainMap`: e.g. `terrain.map(|t| i64::try_from(t.build_mesh_data().chunks.len()).unwrap_or(i64::MAX)).unwrap_or(0)`, or add/use `TerrainMap` chunk-count accessors if desired), `get_total_vertex_count(&self) -> i64`, `get_total_triangle_count(&self) -> i64`;
  - `get_water_polygon_count(&self) -> i64`, `get_water_vertex_count(&self) -> i64`, `get_water_triangle_count(&self) -> i64`.
  - These counts are pure derived values from the stored `TerrainMap` (no mutable sim state; no SIM_INVARIANTS rows).

## 3. `MapView` scene integration

`godot/scenes/Main.tscn` adds exactly:
```
[node name="MapView" type="MapView" parent="."]
```
as a direct child of `Main` (order after `StatusLabel` and before `CameraRig` is illustrative; keep `Main`, `SimRoot`, `StatusLabel`, `CameraRig`, `Camera3D` intact). `MapView` has no `_ready` side effects; it starts unloaded until `load_map_from_catalog`.

## 4. `SimRoot` live map-world bootstrap in `crates/lc-gdext/src/lib.rs`

- Consts in `lib.rs`: `const DEFAULT_WORLD_SEED: u64 = 0x4C43_2026_0000_0001;`, `const DEFAULT_STARTING_CREDITS: u32 = 10_000;` (the existing `init` world uses the same literals; replace literals with constants without changing values).
- Add `last_error: String` field to `SimRoot` (initialized empty; presentation-only; not snapshot/sim state). Add `#[func] pub fn get_last_error(&self) -> GString`.
- Add `#[func] pub fn get_alive_entity_count(&self) -> i64` returning `i64::try_from(self.world.alive_entity_count()).unwrap_or(i64::MAX)`.
- Add `#[func] pub fn load_map_from_catalog(&mut self, catalog: Gd<DataCatalog>, map_id: GString) -> bool`:
  - Scoped borrow of `catalog.bind().database()`: missing -> set `last_error = "data catalog has no loaded database"` return false; missing map -> set `last_error = "map not found"` return false; clone `MapData`; drop borrow.
  - Convert `map.num_players` (`i64`) to `u32` via `u32::try_from`; require `1..=lc_sim::MAX_SHROUD_PLAYERS` (`64`; `lc_sim` re-exports `MAX_SHROUD_PLAYERS`; or fully qualify `lc_sim::shroud::MAX_SHROUD_PLAYERS`) else set `last_error = "invalid map player count"` return false.
  - `match World::from_map(DEFAULT_WORLD_SEED, players, DEFAULT_STARTING_CREDITS, &map)`: `Ok(world)` => replace `self.world = world`, `self.accumulator = 0.0`, `self.paused = false`, `self.initialized_once = true` (so `ready()` never re-runs the 30-tick warm-up on a loaded map), `self.last_error.clear()`, call `self.publish_status()` (updates `StatusLabel` + prints) and return true; `Err(err)` => set `last_error = format!("failed to load map world: {err}")`, leave world/accumulator/paused/initialized_once unchanged, return false.
  - Loaded map world starts at `tick == 0`, empty entity set, map-derived `path_grid`/`shroud`, 2 treasuries for fixture maps (player count from map `num_players`), deterministic seed/credits. This is the bootstrap hook the next `ViewSync` increment consumes; no sim mutator is added in this increment.
- Existing `SimRoot` `init`/`ready`/`process`/`get_tick`/`get_state_hash_hex`/`set_paused`/`publish_status` behavior is unchanged for the default world; phase0 E2E must still pass.

## 5. Geometry / test tolerances & fixture constants

- Core `TerrainMap`/`TerrainChunk` position/height/normal/UV comparisons use absolute tolerance `1e-9` for exact binary fixtures (or exact equality where listed as exact); `1e-12` for unit-length normal checks. GDScript uses tolerance `0.01` for vertex positions (`f32` rounding), `0.001` for UVs/normals/getters, and `1e-9` for core-height getters if compared in GDScript (or call with `absf <= 0.01`). All GDScript numeric assertions use negated comparisons (`if not (absf(...) <= tol)`) so NaN fails closed.

`dustbowl_valley.data` fixture (`crates/lc-data/tests/fixtures/data/maps/dustbowl_valley.data`):
`width=180, height=180, border=10, playable_width=160, playable_height=160, heights.len()=32400`, heights `[0]=111`, `[10*180+10]=84`, `[90*180+90]=48`, `[179*180+179]=108`; no water polygons.
- World extent of full mesh: grid `gx=0..179` → world x `-100..1690` (179 cells ×10 = 1790 span); `gy=0..179` → world z `+100..-1690`.
- Chunk layout: `chunks_x=6, chunks_y=6, chunks.len()=36, total_vertex_count=34225, total_triangle_count=64082`; chunk `0` (`cx=0,cy=0,start=0,0`) `vertex_width=33, vertex_height=33`, positions len `1089`, indices len `6144`; chunk `5` (`cx=5,cy=0,start=160,0`) `20×33`, positions `660`, indices `19*32*6=3648`; chunk `30` (`cx=0,cy=5`) `33×20`, positions `660`, indices `3648`; chunk `35` (`cx=5,cy=5,start=160,160`) `20×20`, positions `400`, indices `19*19*6=2166`; surface/chunk order `cy*6+cx`.
- Sampled positions: chunk `0` local index `0` (grid `0,0`) = `[-100.0, 69.375, 100.0]`; chunk `0` local index `340` (grid `10,10`) = `[0.0, 52.5, 0.0]`; chunk `14` (`cx=2,cy=2,start=64,64`) local index `884` (grid `90,90`) = `[800.0, 30.0, -800.0]`; chunk `35` local index `399` (grid `179,179`) = `[1690.0, 67.5, -1690.0]`.
- Sampled normals: grid `(10,10)` = `[0.09293673162131846, 0.9913251372940636, -0.09293673162131846]`; grid `(10,11)` = `[0.18428853505018536, 0.9828721869343219, 0.0]`; grid `(11,10)` = `[0.0, 0.9828721869343219, -0.18428853505018536]`; grid `(90,90)` = `[0.0, 1.0, 0.0]`; grid `(0,0)` = `[0.0, 1.0, 0.0]`; grid `(179,179)` = `[0.0, 1.0, 0.0]`.
- Sampled UVs: grid `(0,0)` = `[-2.5, -2.5]`; grid `(10,10)` = `[0.0, 0.0]`; grid `(90,90)` = `[20.0, 20.0]`; grid `(179,179)` = `[42.25, 42.25]`.
- Independent `height_at_world` fixtures (same as camera): `(0,0)=52.5`, `(5,5)=52.03125`, `(800,800)=30.0`, `(1600,1600)=51.25`, `(1600,0)=55.0`, `(0,1600)=52.5`, `(50,1525)=44.0625`, `(850,725)=30.0`, `(-500,-500)=69.375`, `(5000,5000)=67.5`.

Synthetic fixtures (clone parsed dustbowl `MapData`, overwrite dimensions/heights/initial camera):
- `3×3`, `border=0`, `playable_width=3`, `playable_height=3`, `heights=[0,10,20, 0,10,20, 0,10,20]` (row-major): one chunk `0` with `3×3` vertices (9), `2×2` cells, indices `24`; positions row 0: `[0,0,0]`, `[10,6.25,0]`, `[20,12.5,0]`; row 1: `[0,0,-10]`, `[10,6.25,-10]`, `[20,12.5,-10]`; center grid `(1,1)` normal = `[-0.52999894000318, 0.847998304005088, 0.0]`; edge grid `(2,0)` normal = `[-0.2982749931359468, 0.9544799780350297, 0.0]` (all normalized).
- `2×2`, `border=0`, `playable=2×2`, `heights=[0,0,0,0]`: one chunk, positions `[0,0,0]`, `[10,0,0]`, `[0,0,-10]`, `[10,0,-10]`; indices exactly `[0, 1, 2, 1, 3, 2]`; UVs `[0,0]`, `[0.25,0]`, `[0,0.25]`, `[0.25,0.25]`.
- `1×1`, `border=0`, `playable=1×1`, `heights=[7]`: `from_map` Ok; `build_mesh_data` chunks `0`, totals `0`, `height_at_world(0,0)=4.375`.
- `65×33`, `border=0`, `playable=65×33`, `heights=vec![0; 65*33]`: `chunks_x=2, chunks_y=1`; chunk `0` `start_gx=0,start_gy=0,33×33`, chunk `1` `start_gx=32,start_gy=0,33×33` (shared column grid `x=32` where both chunks have identical positions/normals/UVs at local `x=32` for chunk0 and local `x=0` for chunk1).
- `512×512`, `border=0`, `playable=512×512`, `heights=vec![0; 512*512]`: `chunks_x=16,chunks_y=16,chunks.len()=256`, chunk `0` `33×33`, chunk `255` (`cx=15,cy=15,start=480,480`) `32×32` (`cells=31`), `total_triangle_count=511*511*2=522242`, `total_vertex_count=527*527=277729`.

`emerald_crossing.data` water fixture: one polygon `WaterArea_River`, points `[[0,700,24],[1600,700,24],[1600,900,24],[0,900,24]]`, `surface_z="24"`; `TerrainMap::from_map` yields `water_polygons().len()==1`, `points == [[0.0,700.0],[1600.0,700.0],[1600.0,900.0],[0.0,900.0]]`, `surface_z=24.0`; Godot water vertex positions `[0,24,-700]`, `[1600,24,-700]`, `[1600,24,-900]`, `[0,24,-900]`; normals all `[0,1,0]`; UVs `[0,17.5]`, `[40,17.5]`, `[40,22.5]`, `[0,22.5]`; 4 vertices, 2 triangles (`indices.len()==6`) and every emitted triangle Godot-space right-hand cross-product Y `< 0.0` (clockwise front face viewed from `+Y`).

---

## 6. Required Tests

### Rust unit tests appended in `crates/lc-gdext/src/map_view.rs` (10 new: `273 -> 283`)

Use `include_bytes!("../../lc-data/tests/fixtures/data/maps/dustbowl_valley.data")` and `include_bytes!("../../lc-data/tests/fixtures/data/maps/emerald_crossing.data")` (no `std::fs`). Tests return `Result<(), String>` where fallible; no `unwrap`/`expect`; use `super::*`; helper `assert_close(actual, expected, tol, label) -> Result<(), String>`.

1. `terrain_map_from_dustbowl_matches_geometry_and_heights`: parse dustbowl as `lc_data::MapData`; `TerrainMap::from_map(&map)?`; assert width/height/border/playable/bounds exact; `water_polygons().is_empty()`; assert all §5 `height_at_world` fixtures against independent literal constants within `1e-9` (never compare against `CameraMapData::height_at_world` or any production helper); assert at least 3 distinct sampled heights.
2. `terrain_map_from_map_rejects_malformed_maps_and_water`: clone parsed dustbowl; each mutation asserts `TerrainMap::from_map(&m) == Err(MapViewError::InvalidMap)` and unmodified clone still Ok: heights.pop, width=0, height=0, border=-1, playable_width=0, playable_height=1, border=9, height_scale="0.5", world_xy_factor="20", width=513/height=513/playable=493/border=10/heights vec 513*513, initial_camera.x="1e2". Water cases on emerald clone: points truncated to 2 -> Err; 4097 points (valid coord 0) -> Err; >256 polygons -> Err; coord `x=1_000_000_001` -> Err; `x=-1_000_000_001` -> Err; `y=1_000_000_001` -> Err; `z=1_000_000_001` -> Err; `x=i64::MIN` -> Err (no panic); `z=i64::MIN` -> Err (no panic); `surface_z=""`, `"1e2"`, `"1000001"`, `"-1000001"` -> Err. Positive boundary counter-cases: valid emerald clone Ok; copy water polygon 256 times Ok; 4096 points with coords alternating 0/1 and surface_z `"0"` Ok; each of `x`, `y`, `z` exactly `1_000_000_000` and `-1_000_000_000` Ok; surface_z exactly `"1000000"` and `"-1000000"` Ok; `surface_z="24.0"` Ok.
3. `terrain_chunk_layout_dustbowl_exact`: assert §5 `chunks_x/y`, `chunks.len`, totals, chunk 0/5/30/35 fields + positions/indices lengths; assert every chunk's `positions.len()==vertex_width*vertex_height`, `normals.len` same, `uvs.len` same, `indices.len()==(vertex_width-1)*(vertex_height-1)*6`; assert all indices `< positions.len()`; assert `start_gx == chunk_x*32`, `start_gy == chunk_y*32` for every chunk; assert chunk order loop `cy` outer/`cx` inner matches `.chunk_x/.chunk_y`.
4. `terrain_chunk_vertex_positions_and_uvs_apply_border_exact`: §5 sampled positions for chunk 0 idx0, chunk0 idx340, chunk14 idx884, chunk35 idx399; sampled UVs same; assert chunk14 `vertex_width=33, vertex_height=33`; assert `positions[0]` etc exact/tolerance `1e-9`; non-degeneracy: compare chunk0 idx0 height vs chunk14 idx884 height differ, and x/z distinct.
5. `terrain_chunk_normals_match_height_gradient_fixtures`: §5 dustbowl normals for grid `(10,10)` (chunk0 idx340), `(10,11)` (chunk0 idx `11*33+10=373`), `(11,10)` (chunk0 idx `10*33+11=341`), `(90,90)` (chunk14 idx884), `(0,0)` (chunk0 idx0), `(179,179)` (chunk35 idx399) within `1e-9`; assert every sampled normal length is within `1e-12` of `1.0`; assert center flat normal exactly `[0.0,1.0,0.0]` on grid `(90,90)`.
6. `terrain_chunk_indices_winding_and_synthetic_two_by_two`: §5 `2×2` synthetic fixture: one chunk `2×2` vertices, positions exact, UVs exact, indices exactly `[0,1,2,1,3,2]`; for each triangle compute right-handed cross `(p[b]-p[a]) × (p[c]-p[a])` and assert its Y component `< 0.0` (Godot clockwise front face viewed from above, facing `+Y`); assert supplied vertex normals are `+Y` for the flat fixture. (Also test `1×1` synthetic: Ok, chunks empty, totals 0, height 4.375.)
7. `terrain_synthetic_slope_normals_are_exact`: §5 `3×3` slope fixture: one chunk `3×3`, positions row0/row1 exact within `1e-9`, center normal and edge `(2,0)` normal within `1e-9` of listed literals, all normals unit length within `1e-12`; assert at least 2 distinct normals.
8. `terrain_chunk_seams_share_positions_normals_and_uvs`: §5 `65×33` synthetic fixture: chunks_x=2, chunks_y=1; chunk1 `start_gx=32`; for every `ly in 0..33`, chunk0 local `(32,ly)` and chunk1 local `(0,ly)` have identical position/normal/uv (within `1e-12`), proving seam continuity; assert chunk0/chunk1 both 33×33; assert total vertices `2*33*33`.
9. `terrain_large_512_map_is_bounded_and_exact`: §5 `512×512` synthetic fixture: `chunks_x=16, chunks_y=16, chunks.len=256`, chunk0 `33×33`, chunk255 `start=480,480`, `vertex_width=32, vertex_height=32`, totals `277729`/`522242`; assert every chunk fits dimensions and all indices in range; assert last chunk last vertex position `[5110.0, 0.0, -5110.0]`? Grid `(511,511)` world x=`(511-0)*10=5110`, z=`-5110`; verify exact; `height_at_world(5110,5110)=0.0`.
10. `terrain_water_polygons_validate_and_project_exactly`: parse emerald `MapData`; `TerrainMap::from_map`; assert §5 water polygon fields and exact points/surface_z; assert `height_at_world(800,800)=21.25`; `TerrainMeshData` for emerald `chunks.len=36`, `total_vertex_count=34225`, `total_triangle_count=64082`; `MapViewError` Display strings exact for all 3 variants and all implement `std::error::Error` (e.g. `fn assert_error<T: std::error::Error>() {}` no need; assert `to_string()`).

### GDScript E2E gate (`Tests/godot_e2e/phase2_map_view.gd` + `scripts/run_godot_phase2_map_view_gate.py`)

Driver `scripts/run_godot_phase2_map_view_gate.py` (copy `run_godot_phase2_camera_gate.py` structure/pattern, pure stdlib, no `--import`):
- `GATE_SCRIPT_SOURCE = REPO_ROOT / "Tests" / "godot_e2e" / "phase2_map_view.gd"`, `GODOT_DIR = REPO_ROOT / "godot"`, `FIXTURE_DATA_DIR = REPO_ROOT / "crates" / "lc-data" / "tests" / "fixtures" / "data"`, `ERROR_MARKERS = ("ERROR:", "SCRIPT ERROR", "Parse Error", "Failed to load GDExtension", "Can't open dynamic library", "PHASE2_MAP_VIEW_FAIL:")`.
- `class Phase2MapViewGateError(ValueError)`, `native_library_name`, `find_godot`, `_find_error_lines`, `_run_step`, `prepare_project`, `run_gate`, `main` mirroring camera driver (`--godot`, `--keep-temp`, temp prefix `lc_phase2_map_view_gate_`, `prepare_project` copies `project.godot`, `LiberatedCommander.gdextension`, `icon.png`, `scenes`, `bin/<lib>`, `data`, gate script into `tests/phase2_map_view.gd`, writes `.godot/extension_list.cfg` with exact `"res://LiberatedCommander.gdextension\n"`; runs `[godot, "--headless", "--path", project_dir, "--script", project_dir/"tests"/"phase2_map_view.gd"]` cwd project_dir timeout 120; requires `"PHASE2_MAP_VIEW_PASS:"` in stdout; prints stdout + `Phase 2 map view gate: PASS (headless fixture run, {elapsed}s)`; cleans owned temp unless `keep_temp`; maps unexpected exceptions to `Phase2MapViewGateError`; error prefix `phase2 map view gate error:`).
- `scripts/ci_phase0.py`: add module to `GODOT_PORT_TEST_MODULES`; add step after camera gate:
  ```python
  p_map_gate = run_step(
      "Godot Phase 2 map view gate",
      [sys.executable, "scripts/run_godot_phase2_map_view_gate.py", "--godot", godot],
      env,
      timeout=240,
  )
  check(p_map_gate.returncode == 0, "Godot Phase 2 map view gate")
  ```

Gate GDScript sequence (`phase2_map_view.gd`, extends `SceneTree`, guard `_failed` in `_process`/cleanup, no `set_process(`):
- `_initialize`: load `res://scenes/Main.tscn`, instantiate, add child; verify `Main`, `SimRoot`, `StatusLabel`, `CameraRig` still present; get `_map_view = _main.get_node_or_null("MapView")` and assert not null; assert `has_method` list in §2/§4 (MapView: `load_map_from_catalog`, `has_map`, `get_last_error`, `get_map_width`, `get_map_height`, `get_map_border`, `get_bounds_width_world`, `get_bounds_height_world`, `height_at_world`, `get_chunk_count`, `get_total_vertex_count`, `get_total_triangle_count`, `get_water_polygon_count`, `get_water_vertex_count`, `get_water_triangle_count`; SimRoot: `load_map_from_catalog`, `get_last_error`, `get_alive_entity_count`, existing `get_tick`, `get_state_hash_hex`, `set_paused`); create `DataCatalog` via `ClassDB.instantiate("DataCatalog")`, add to root, `load_data("res://data") == true`; `_step = 1`.
- Frame 1 (`_step == 1`): assert `_map_view.has_map() == false`; getters return 0/0.0; `height_at_world(10.0,20.0) == 0.0`; `get_last_error() == ""`; `find_children("*","MeshInstance3D",true,false).size() == 0`. Create unloaded `DataCatalog` `_unloaded` add root; `_map_view.load_map_from_catalog(_unloaded,"dustbowl_valley") == false`, `get_last_error()` nonempty, still no map / no children. Then `_map_view.load_map_from_catalog(_catalog,"missing_map") == false`, error nonempty, still no map. Then load dustbowl: true; error empty; `has_map()==true`; getters `width=180,height=180,border=10,bounds=1600/1600,chunk_count=36,total_vertex_count=34225,total_triangle_count=64082,water_polygon_count=0,water_vertex_count=0,water_triangle_count=0`; height checks `(0,0)=52.5`, `(5,5)=52.03125`, `(800,800)=30.0`, `(-500,-500)=69.375`, `(5000,5000)=67.5` (tolerance `1e-9` for the f64 height getter). Find direct child `TerrainMesh` and `WaterMesh` both `MeshInstance3D`; total `find_children("*","MeshInstance3D",true,false).size() == 2`; `TerrainMesh.mesh` is `ArrayMesh`; surface_count 36; `surface_get_array_len(0)==1089`, `surface_get_array_index_len(0)==6144`, `surface_get_array_len(35)==400`, surface 35 index len 2166; `mesh.get_aabb()` `size.x >= 1789.9` and `size.z >= 1789.9`; water mesh surface_count 0. Inspect `arrays = mesh.surface_get_arrays(14)`: `verts=arrays[Mesh.ARRAY_VERTEX]`, `normals=arrays[Mesh.ARRAY_NORMAL]`, `uvs=arrays[Mesh.ARRAY_TEX_UV]`, `idx=arrays[Mesh.ARRAY_INDEX]`; sizes `1089/1089/1089/6144`; `verts[884]` ≈ `Vector3(800,30,-800)` tol 0.01; `normals[884]` ≈ `Vector3(0,1,0)` tol 0.001; `uvs[884]` ≈ `Vector2(20,20)` tol 0.001; `idx[0..5]` exactly `[0,1,33,1,34,33]` (first six); surface 0 `verts[0]` ≈ `(-100,69.375,100)`, `verts[340]` ≈ `(0,52.5,0)`, `normals[340]` ≈ `(0.09293673162131846,0.9913251372940636,-0.09293673162131846)` tol 0.001, `uvs[0]` ≈ `(-2.5,-2.5)`; surface 35 `verts[399]` ≈ `(1690,67.5,-1690)`, `uvs[399]` ≈ `(42.25,42.25)`.
  - Reload emerald: `_map_view.load_map_from_catalog(_catalog,"emerald_crossing") == true`; error empty; same 180/180/border/bounds/chunk/total counts; `water_polygon_count=1`, `water_vertex_count=4`, `water_triangle_count=2`; still exactly 2 `MeshInstance3D` descendants; water mesh `ArrayMesh` surface_count 1, surface 0 vertex len 4, index len 6; arrays vertices match section 5 positions (set/order check: each input vertex position present; `verts[0]≈(0,24,-700)`, `verts[1]≈(1600,24,-700)`, `verts[2]≈(1600,24,-900)`, `verts[3]≈(0,24,-900)`), normals all `(0,1,0)` tol 0.001, UVs listed; for each triangle in water indices compute Godot right-hand cross `(verts[b]-verts[a]).cross(verts[c]-verts[a]).y < 0.0` (clockwise front face viewed from `+Y`, mesh normals `+Y`).
  - Reload dustbowl: `load_map_from_catalog(_catalog,"dustbowl_valley") == true`; `water_polygon_count=0`, water mesh surface_count 0; still 2 mesh children; `get_chunk_count=36`. Then `load_map_from_catalog(_catalog,"missing_map") == false`; error nonempty; previous dustbowl state still active (`has_map=true`, width 180, chunk count 36, water 0, terrain surface count 36, still 2 mesh children); successful reload after error clears `get_last_error() == ""`.
  - SimRoot bootstrap checks in same or next step: `_sim.get_alive_entity_count() == 0`; `_sim.load_map_from_catalog(_unloaded,"dustbowl_valley") == false`, `_sim.get_last_error()` nonempty, tick/hash unchanged from before; `_sim.load_map_from_catalog(_catalog,"missing_map") == false`, error nonempty, unchanged; `_sim.set_paused(true)`; `tick_before=int(_sim.get_tick())`, `hash_before=str(_sim.get_state_hash_hex())`; `_sim.load_map_from_catalog(_catalog,"dustbowl_valley") == true`, `_sim.get_last_error() == ""`; `int(_sim.get_tick()) == 0`; `_sim.get_alive_entity_count() == 0`; `str(_sim.get_state_hash_hex()).length() == 16` and hash != `hash_before`; then `_sim.set_paused(true)` immediately (load resets `paused=false`, rebind freeze at tick 0); set `_step=2`.
- Frame(s) `_step == 2`: wait 3 process frames with `OS.delay_msec(35)`; assert `_sim.get_tick()==0` and hash unchanged (paused at loaded tick 0); then `_sim.set_paused(false)`, set `_step=3`, `_frame=0`.
- `_step == 3`: each frame `OS.delay_msec(35)`, after 10 frames assert `_sim.get_tick() > 0` and hash length 16; cleanup (guard `is_instance_valid` for `_unloaded`, `_catalog`, `_main`): `queue_free()` each; wait 3 frames; print `PHASE2_MAP_VIEW_PASS: terrain 36 chunks, border-aware geometry/normals/UVs, water mesh, and SimRoot map bootstrap verified`; `quit(0)`; return true. Any failed assertion calls `_fail(msg)` setting `_failed=true`, printing `PHASE2_MAP_VIEW_FAIL: <msg>`, `quit(1)`, returning true.

### Python tests (`test_phase2_map_view_gate.py`, 6 tests, pure stdlib, 0 skips)

- `test_find_godot_and_error_lines`: bogus explicit path raises `Phase2MapViewGateError`; temp file resolves; `native_library_name()` matches `os.name`; `_find_error_lines("ok\nERROR: x\nPHASE2_MAP_VIEW_FAIL: y\nwarn")` length 2.
- `test_prepare_project_copies_fixture_data_and_script`: with `tempfile.TemporaryDirectory()` and patched module globals `GODOT_DIR` (fake temp tree with `project.godot`, `.gdextension`, `icon.png`, `scenes/Main.tscn` containing `type="MapView"`, `bin/<native_library_name()>` bytes), `GATE_SCRIPT_SOURCE` (temp file), `FIXTURE_DATA_DIR` (temp dir with `maps/dustbowl_valley.data` etc), call `prepare_project(project_dir)`; assert copied files exist and byte-identical, `data/maps/dustbowl_valley.data` present, and `.godot/extension_list.cfg` contains exact `"res://LiberatedCommander.gdextension\n"`. Missing library variant raises `Phase2MapViewGateError`.
- `test_run_step_normalizes_failures_and_timeouts`: mock `subprocess.run` returning `CompletedProcess(["cmd"],0,"ok","ERROR: bad")` raises; clean return 0 returns proc; `TimeoutExpired` raises; `OSError` raises.
- `test_main_error_path_returns_nonzero_no_traceback`: invalid `--godot` path -> `main(...) == 1`, redirected stderr contains `phase2 map view gate error:` and no `Traceback`.
- `test_gate_script_contract_and_ci_registration`: read `Tests/godot_e2e/phase2_map_view.gd` and assert needles from §6 (including `load_map_from_catalog`, `TerrainMesh`, `WaterMesh`, `surface_get_arrays`, `height_at_world`, `PHASE2_MAP_VIEW_PASS:`); read `scripts/ci_phase0.py` and assert new module id and `run_godot_phase2_map_view_gate.py` and ordering after camera gate; read driver and assert no `"--import"` argument; read `godot/scenes/Main.tscn` and assert exact nodes `[node name="MapView" type="MapView" parent="."]`, `[node name="SimRoot" type="SimRoot" parent="."]`, `[node name="StatusLabel" type="Label3D" parent="."]`, `[node name="CameraRig" type="CameraRig" parent="."]`, `[node name="Camera3D" type="Camera3D" parent="CameraRig"]`; no `set_process(` in GDScript; no `std::fs` in `crates/lc-gdext/src/map_view.rs`; SPDX header present in new Rust/Python/GDScript files.
- `test_run_gate_marker_rejection_cleanup_and_keep_temp`: patch `prepare_project` to create minimal project dir, patch `tempfile.mkdtemp` to return temp-owned root, patch `_run_step`: (a) exit 0 omitting `PHASE2_MAP_VIEW_PASS:` raises `Phase2MapViewGateError` and removes owned temp root; (b) marker present returns 0 and removes owned temp root; (c) `keep_temp=True` returns 0 and keeps root; (d) command contains `--headless`, `--path`, `--script` and not `--import`; (e) `work_root` pointing to existing regular file raises `Phase2MapViewGateError`.

---

## 7. Machine gate expectations

Orchestrator runs after implementation and after any review fixes:
1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `py -3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json`
4. `cargo test --workspace` (**>= 283 passed, 0 failed, 0 ignored**; includes 10 new `lc-gdext` Rust unit tests; `c3_damage_golden` 84,305 oracle assertions)
5. `cargo test --workspace --release` (283 passed, 0 failed, 0 ignored)
6. `py -3 scripts/ci_phase0.py` (`CI PHASE 0 PASSED (all self-contained checks green).`; cargo 283/283; `godot_port` Python tests 0 skips including new module; Godot E2E + PCK Phase 1 exit gate PASS + Phase 2 camera gate PASS + new Phase 2 map view gate PASS)
7. `git diff --stat` touches only the 7 allowed paths in §Scope; `crates/lc-sim`/`lc-data`/`lc-math`/`lc-net`/`lc-soak`/`camera_rig.rs` unchanged; `SNAPSHOT_FORMAT_VERSION == 12` and all existing p2 tests unchanged and green; `LICENSE.md` diff empty; no forbidden trademarks in added files.
