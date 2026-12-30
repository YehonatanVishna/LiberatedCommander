# Spec Card `INC-P2-R` — Camera Rig Core (`CameraRig`) Driven by `gamedata.data`

- **id:** `INC-P2-R`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat & Debug Playable View)
- **title:** Camera rig core (`CameraRig` Node3D + `Camera3D` wrapper) with `gamedata.data` camera constants, map pivot clamping, terrain-height sampling, zoom/rotate/pan/reset operations, and a headless Godot fixture gate
- **depends_on:** `INC-P1-E` (`GameDatabase`, `GameDataTable`, `MapData`, `DataCatalog`), `INC-P2-O` (`MAP_XY_FACTOR_STR`, `MAP_HEIGHT_SCALE_STR`, map height geometry), Phase 0 Godot `SimRoot` E2E / Phase 1 fixture data (`crates/lc-data/tests/fixtures/data/**`)
- **non-goals:** **no** `InputMap` action polling / edge scroll / mouse drag / mouse button handling / click-vs-drag thresholds (wired later by `InputController`); **no** per-frame smooth damping or `_process` callback; **no** `ViewSync`, entity rendering, terrain mesh, water mesh, shroud shader, selection, orders, FX, HUD, or `MapView`; **no** sim changes (`lc-sim`/`lc-data`/`lc-math`/`lc-net`/`lc-soak` all untouched; `SNAPSHOT_FORMAT_VERSION` stays `12`; no `SIM_INVARIANTS.tsv` rows because camera state is client presentation state, never sim/save/hash state); **no** camera shake, bookmarks, camera lock/follow, scripted camera paths, replay camera saving, or terrain near-plane clipping; **no** `DataCatalog` JSON API changes; **no** edits to existing Phase 0/1 Godot scripts (`phase0_sim_root_e2e.gd`, `phase1_exit_gate.gd`) or existing Python tests.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-gdext/Cargo.toml` (**EDIT** — change `crate-type = ["cdylib"]` to `crate-type = ["cdylib", "rlib"]` so `cargo test -p lc-gdext` runs Rust unit tests; no dependency changes).
2. `crates/lc-gdext/src/camera_rig.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; pure camera core types/functions + `CameraRig` Godot class + 10 `#[cfg(test)]` unit tests).
3. `crates/lc-gdext/src/data_catalog.rs` (**EDIT** — add only `pub(crate) fn database(&self) -> Option<&GameDatabase> { self.db.as_ref() }` inside `impl DataCatalog`; existing funcs untouched).
4. `crates/lc-gdext/src/lib.rs` (**EDIT** — add `mod camera_rig;` and `pub use camera_rig::{CAMERA_DEGREES_PER_TURN, CameraMapData, CameraPose, CameraRig, CameraRigError, CameraSettings, CameraState, MAX_CAMERA_COORD_ABS, parse_plain_decimal_f64};`; existing exports/classes unchanged).
5. `godot/scenes/Main.tscn` (**EDIT** — replace the placeholder top-level `Camera3D` node with `CameraRig` parent and `Camera3D` child; keep `Main`, `SimRoot`, `StatusLabel` unchanged).
6. `Tests/godot_e2e/phase2_camera_rig.gd` (**NEW** — SPDX header comment; headless Godot camera gate script).
7. `scripts/run_godot_phase2_camera_gate.py` (**NEW** — SPDX header; cross-platform driver; pure stdlib; temp project with fixture `data/`).
8. `scripts/ci_phase0.py` (**EDIT** — add `"tools.asset_gen.tests.godot_port.test_phase2_camera_gate"` to `GODOT_PORT_TEST_MODULES` and add the new gate step after the Phase 1 exit gate; no other changes).
9. `tools/asset_gen/tests/godot_port/test_phase2_camera_gate.py` (**NEW** — SPDX header; pure stdlib, zero skips, temp dirs only).

## NEVER-EDIT / locked files

- `LICENSE.md`, `docs/godot-port/LOCKED_ORACLES.json`, `docs/godot-port/oracles/**`, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this already-committed card), `docs/godot-port/SIM_INVARIANTS.tsv`, `docs/godot-port/BEHAVIOR_PARITY.tsv`.
- `Cargo.toml`, `Cargo.lock` (no dependency changes expected), `crates/lc-data/**`, `crates/lc-math/**`, `crates/lc-net/**`, `crates/lc-sim/**`, `crates/lc-soak/**`.
- `scripts/run_godot_e2e.py`, `scripts/run_godot_phase1_gate.py`, `Tests/godot_e2e/phase0_sim_root_e2e.gd`, `Tests/godot_e2e/phase1_exit_gate.gd`, `tools/asset_gen/**` except the new Python test file.
- `godot/project.godot`, `godot/LiberatedCommander.gdextension`, `godot/bin/**`.

## Hard rules (machine gates enforce)

- **Subagents MUST NOT run `git`, `cargo`, `rustc`, `rustfmt`, `clippy`, or `godot`.** Orchestrator runs all builds/tests/commits serially (Rule 2).
- `lc-gdext` is the **presentation boundary** (`PLAN.md` §2 fixed-point rule applies to `lc-math`/`lc-sim`; `lc-gdext` converts to/from Godot `f32` here). Floats (`f64` core math, `f32` Godot `Vector3`/`Basis`) are permitted in `lc-gdext`, but **zero `std::fs` / `fs::`** (use `include_str!`/`include_bytes!` in tests, Godot `FileAccess` in `DataCatalog`) and no `unsafe` additions. `review_guard.py` enforces `NO_STD_FS_BRIDGE` for `lc-gdext`.
- No `todo!()`, `unimplemented!()`, stubs, dummy success, or paragraph-long excuse comments (Rules 6–7, 28). No `.unwrap()`/`.expect(` in new production code (use `Option`/`Result` + `match`/`?`; tests return `Result<(), String>` or use `assert!` without `unwrap`/`expect`).
- No `#[ignore]`; no deleted/weakened assertions; existing tests unchanged. SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` (Rust) / `# SPDX-License-Identifier: GPL-3.0-or-later` (Python/GDScript) at top of every new file; pure LF, no trailing whitespace, `cargo fmt --all -- --check` clean.
- Borrow discipline (Rule 19): in `CameraRig`, copy data out of `Gd<DataCatalog>`'s `Ref`/`GameDatabase` borrow and drop the catalog borrow (`let camera_def = ...; let map = ...;` inside a scoped block) before mutating `CameraRig` state or calling Godot node methods. Never hold a `Gd<CameraRig>` bind while calling another Godot object.
- Godot node lifetime (Rule 20): `CameraRig::ready()` stores at most one `Gd<Camera3D>`; `queue_free()` in the gate script; no duplicate node creation when a `Camera3D` child already exists.
- Tests must be non-tautological: expected numeric values in §5 are independent fixtures (computed from `gamedata.data`/map fixtures and standard trig), never computed by calling the production helper under test. Negative tests include positive counter-cases. Tolerance declared in §4/§5.

## Clean-room / spec references

- `PLAN.md` §9.3 (camera rig: pivot `(x, y)`, yaw, pitch default 37.5°, height above ground default 380, clamp 120..380, FOV 50°, pitch clamp 0.1..89.9, wheel zoom 10, edge scroll 3 px, pivot clamped to map bounds).
- `PLAN.md` §9.1 (shared terrain height sampling formula); `PORTING.md` §2 rule 6 (`to_godot(x, y, z) -> Vector3(x, z, -y)`; `+Y` map north = Godot `-Z`, `+Z` map up = Godot `+Y`).
- `SPEC_FREEZE.md` §16 (grid ↔ world XY: grid vertex `(gx, gy)` at world `((gx - border) * 10, (gy - border) * 10)`; height world Z = height byte × `0.625 = 5/8`; playable extent `0..playable_width*10`, `0..playable_height*10`).
- `SPEC_FREEZE.md` §18 + `docs/godot-port/spec/cpp_verified_constants.json` `input_camera_skirmish_cpp.camera_verified` (camera constants and citations `W3DView.cpp`, `View.cpp`, `LookAtXlat.cpp`).
- Portfolio note: legacy `W3DView::buildCameraPosition` uses a default-pitch look-at distance + zoom scaling; this card defines the **port's own** clean orbit camera formula (explicit in §3) rather than translating legacy zoom/FXPitch quirks.
- `docs/godot-port/spec/cards/INC-P2-Q.md` (card style precedent); `docs/godot-port/spec/cards/INC-P1-E.md` (Gate driver/GDScript conventions).

---

## 1. Pure camera core API in `crates/lc-gdext/src/camera_rig.rs` (public, re-exported from `lib.rs`)

```rust
pub const CAMERA_DEGREES_PER_TURN: f64 = 360.0;
pub const MAX_CAMERA_COORD_ABS: f64 = 1_000_000.0;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CameraRigError {
    InvalidDecimal,    // camera/map decimal string failed strict grammar
    InvalidSettings,   // camera settings failed validation invariants
    InvalidMap,        // MapData geometry/metadata invalid for camera use
    NonFiniteInput,    // NaN/infinity supplied to a mutating operation
    OutOfRangeInput,   // pivot/pan coordinate outside [-1_000_000, 1_000_000]
    MissingDatabase,   // DataCatalog has no loaded database
    MissingMap,        // requested map id not in database
}
```
- Implement `Display` (short exact messages, e.g. `"invalid camera decimal"`, `"invalid camera settings"`, `"invalid map data for camera"`, `"non-finite camera input"`, `"camera coordinate out of range"`, `"data catalog has no loaded database"`, `"map not found"`) and `std::error::Error`. No serde on this error.

```rust
#[derive(Clone, Debug, PartialEq)]
pub struct CameraSettings {
    pub edge_scroll_px: i64,
    pub fov_deg: f64,
    pub initial_height: f64,
    pub max_height: f64,
    pub min_height: f64,
    pub pitch_deg: f64,
    pub pitch_max_deg: f64,
    pub pitch_min_deg: f64,
    pub wheel_zoom_step: f64,
    pub yaw_deg: f64,
}
```
- `CameraSettings::port_defaults() -> Self`: exact defaults matching the committed `gamedata.data` fixture:
  `edge_scroll_px: 3`, `fov_deg: 50.0`, `initial_height: 380.0`, `max_height: 380.0`, `min_height: 120.0`, `pitch_deg: 37.5`, `pitch_max_deg: 89.9`, `pitch_min_deg: 0.1`, `wheel_zoom_step: 10.0`, `yaw_deg: 0.0`.
- `pub fn parse_plain_decimal_f64(raw: &str) -> Result<f64, CameraRigError>`: strict ASCII plain-decimal grammar matching `lc-data` table decimals:
  - Reject empty, non-ASCII, whitespace, `+`, exponent (`e`/`E`), underscores, NaN/inf.
  - Optional single leading `-`; integer part is either `"0"` or `[1-9][0-9]{0,11}` (max 12 integer digits; leading zeros rejected).
  - Optional fraction: `.` followed by `1..=12` ASCII digits (no trailing dot, no second dot, max 12 fractional digits). Trailing zeros allowed (e.g. `"1.0"`), unlike map coordinate grammar.
  - Reject negative zero (`"-0"`, `"-0.0"`, `"-0.000"` — value magnitude 0 with leading `-`).
  - After grammar validation parse with `str::parse::<f64>()`; return `Err(InvalidDecimal)` if parse fails or result is not finite.
- `CameraSettings::from_camera_def(def: &lc_data::CameraDef) -> Result<Self, CameraRigError>`: parses `fov_deg`, `initial_height`, `max_height`, `min_height`, `pitch_deg`, `pitch_max_deg`, `pitch_min_deg`, `wheel_zoom_step`, `yaw_deg` using `parse_plain_decimal_f64`; copies `edge_scroll_px`; then `settings.validate()?`.
- `CameraSettings::validate(&self) -> Result<(), CameraRigError>` exact rules (`Err(InvalidSettings)` on any failure):
  - every `f64` field is finite (`is_finite()`);
  - `0.0 < fov_deg && fov_deg < 180.0`;
  - `min_height > 0.0`, `max_height >= min_height`, `max_height <= MAX_CAMERA_COORD_ABS`, `min_height <= initial_height && initial_height <= max_height`;
  - `pitch_min_deg >= 0.001`, `pitch_max_deg <= 89.999`, `pitch_max_deg >= pitch_min_deg`, `pitch_min_deg <= pitch_deg && pitch_deg <= pitch_max_deg`;
  - `wheel_zoom_step > 0.0`; `edge_scroll_px >= 0`.

```rust
#[derive(Clone, Debug, PartialEq)]
pub struct CameraMapData {
    pub width: u32,           // full height-grid width including border
    pub height: u32,          // full height-grid height including border
    pub border: u32,
    pub playable_width: u32,  // playable cells in X
    pub playable_height: u32, // playable cells in Y
    pub heights: Vec<u8>,     // row-major width * height
    pub initial_x: f64,       // parsed map.initial_camera.x
    pub initial_y: f64,       // parsed map.initial_camera.y
}
```
- `CameraMapData::from_map(map: &lc_data::MapData) -> Result<Self, CameraRigError>`:
  - convert `width`, `height`, `border`, `playable_width`, `playable_height` to `u32` (`InvalidMap` if negative/out of range);
  - require `width > 0`, `height > 0`, `width <= 512`, `height <= 512`, `playable_width > 0`, `playable_height > 0`;
  - require `map.height_scale == "0.625"` and `map.world_xy_factor == "10"` (`InvalidMap` otherwise; the camera sampler uses those exact factors);
  - require exact dimension consistency using checked arithmetic (`InvalidMap` on overflow/mismatch): `width == playable_width + 2 * border` AND `height == playable_height + 2 * border`;
  - require `heights.len() == width * height` (checked) (`InvalidMap`);
  - parse `map.initial_camera.x`, `.y`, and `.z` with `parse_plain_decimal_f64` (`InvalidDecimal` on failure; `z` is parsed for grammar validation and then ignored); require `initial_x.abs() <= MAX_CAMERA_COORD_ABS` and `initial_y.abs() <= MAX_CAMERA_COORD_ABS` (`InvalidMap` otherwise).
- `CameraMapData::bounds_width_world(&self) -> f64` = `f64::from(self.playable_width) * 10.0`; `bounds_height_world(&self) -> f64` = `f64::from(self.playable_height) * 10.0`.
- `CameraMapData::clamp_pivot(&self, x: f64, y: f64) -> (f64, f64)`: clamp `x` to `[0.0, bounds_width_world()]`, `y` to `[0.0, bounds_height_world()]` (inputs are already finite from callers).
- `CameraMapData::height_at_world(&self, x: f64, y: f64) -> f64`: exact bilinear height formula:
  - `u = x / 10.0 + f64::from(self.border)`, `v = y / 10.0 + f64::from(self.border)`;
  - clamp `u` to `[0.0, f64::from(self.width - 1)]`, `v` to `[0.0, f64::from(self.height - 1)]`;
  - `x0 = u.floor() as usize`, `y0 = v.floor() as usize` (values proven in `0..=width-1` / `0..=height-1` by clamp); `x1 = (x0 + 1).min(width - 1)`, `y1 = (y0 + 1).min(height - 1)`; `fx = u - x0 as f64`, `fy = v - y0 as f64`;
  - `h00 = f64::from(heights[y0 * w + x0])`, `h10 = heights[y0 * w + x1]`, `h01 = heights[y1 * w + x0]`, `h11 = heights[y1 * w + x1]`; linear interpolate X on top (`h00..h10`) and bottom (`h01..h11`), then Y; multiply by `0.625` (`MAP_HEIGHT_SCALE_STR` value; use literal `0.625` or `5.0 / 8.0`).
  - Edge behavior: out-of-map coordinates clamp to the border vertex (e.g. `(-500,-500)` clamps to grid `(0,0)`; `(5000,5000)` clamps to grid `(width-1,height-1)`).

```rust
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CameraPose {
    pub eye: [f64; 3],     // Godot space (x, height, -y)
    pub target: [f64; 3],  // Godot space (x, ground_z, -y)
    pub fov_deg: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CameraState {
    pub settings: CameraSettings,
    pub pivot_x: f64,
    pub pivot_y: f64,
    pub yaw_deg: f64,      // normalized [0, 360)
    pub pitch_deg: f64,    // clamped [settings.pitch_min_deg, settings.pitch_max_deg]
    pub height: f64,       // vertical height above ground, clamped [settings.min_height, settings.max_height]
    pub map: Option<CameraMapData>,
    pub ground_z: f64,     // terrain height at pivot (0.0 when map is None)
}
```
- `Default for CameraState`: settings = `CameraSettings::port_defaults()`, pivot `(0.0, 0.0)`, `yaw_deg = normalize(yaw_deg)` (0.0), `pitch_deg = settings.pitch_deg`, `height = settings.initial_height`, `map = None`, `ground_z = 0.0`.
- `CameraState::new(settings: CameraSettings) -> Result<Self, CameraRigError>`: validate settings; build default state with those settings (`pivot 0,0`, normalized yaw, pitch/height from settings, map None, ground_z 0).
- `CameraState::reset_orientation_and_zoom(&mut self)`: set `yaw_deg = normalize(self.settings.yaw_deg)`, `pitch_deg = self.settings.pitch_deg.clamp(pitch_min, pitch_max)`, `height = self.settings.initial_height.clamp(min_height, max_height)`; pivot/map/ground unchanged.
- `CameraState::set_map(&mut self, map: CameraMapData)`: store map; set `pivot_x = map.initial_x`, `pivot_y = map.initial_y`; clamp pivot to `map` bounds; set `ground_z = map.height_at_world(pivot_x, pivot_y)`; yaw/pitch/height unchanged.
- `CameraState::set_pivot(&mut self, x: f64, y: f64) -> Result<(), CameraRigError>`: `NonFiniteInput` if `!x.is_finite() || !y.is_finite()` (state unchanged); `OutOfRangeInput` if `x.abs() > MAX_CAMERA_COORD_ABS || y.abs() > MAX_CAMERA_COORD_ABS` (state unchanged); else if map Some clamp via `map.clamp_pivot(x, y)`, else store `(x, y)`; `ground_z = map.map_or(0.0, |m| m.height_at_world(pivot_x, pivot_y))`.
- `CameraState::pan(&mut self, dx: f64, dy: f64) -> Result<(), CameraRigError>`: `NonFiniteInput` if `!dx.is_finite() || !dy.is_finite()`; compute `nx = self.pivot_x + dx`, `ny = self.pivot_y + dy` in `f64`; if either non-finite -> `NonFiniteInput` (state unchanged); else delegate to `set_pivot(nx, ny)` (which applies `OutOfRangeInput` then map clamp; state unchanged on error).
- `CameraState::zoom_by_notches(&mut self, notches: i32)`: `height = (self.height - self.settings.wheel_zoom_step * f64::from(notches)).clamp(min_height, max_height)`. Positive notches zoom in (height decreases); clamps exact.
- `CameraState::rotate_yaw(&mut self, delta_deg: f64) -> Result<(), CameraRigError>`: `NonFiniteInput` if delta non-finite; `yaw_deg = normalize_degrees(self.yaw_deg + delta_deg)`; if sum non-finite reject without mutation. `normalize_degrees(deg)` returns `0.0` for negative-zero and values strictly in `[0.0, 360.0)` (including tiny negative inputs whose `rem + 360.0` rounds to `360.0`): `let rem = deg % 360.0; let out = if rem < 0.0 { rem + 360.0 } else { rem }; if out >= 360.0 || out == 0.0 { 0.0 } else { out }`.
- `CameraState::rotate_pitch(&mut self, delta_deg: f64) -> Result<(), CameraRigError>`: `NonFiniteInput` if delta non-finite; `pitch_deg = (self.pitch_deg + delta_deg).clamp(pitch_min, pitch_max)`; guard non-finite sum without mutation.
- `CameraState::pose(&self) -> CameraPose`: exact orbit formula:
  - `yaw_rad = self.yaw_deg.to_radians()`, `pitch_rad = self.pitch_deg.to_radians()`;
  - `forward_x = yaw_rad.sin()`, `forward_y = yaw_rad.cos()` (SAGE forward: yaw 0 = north `+Y`, yaw 90 = east `+X`);
  - `horizontal = self.height / pitch_rad.tan()`;
  - SAGE camera position: `cam_x = pivot_x - forward_x * horizontal`, `cam_y = pivot_y - forward_y * horizontal`, `cam_z = ground_z + self.height`;
  - `eye = [cam_x, cam_z, -cam_y]`, `target = [pivot_x, ground_z, -pivot_y]`, `fov_deg = settings.fov_deg`.

---

## 2. `CameraRig` Godot class and `DataCatalog` accessor

```rust
#[derive(GodotClass)]
#[class(base=Node3D)]
pub struct CameraRig {
    state: CameraState,
    camera: Option<Gd<Camera3D>>,
    last_error: String,
    base: Base<Node3D>,
}
```
- `INode3D::init(base)` initializes `state = CameraState::default()`, `camera = None`, `last_error = String::new()`.
- `INode3D::ready()`:
  - find existing child `Camera3D` named `"Camera3D"` via `self.base().try_get_node_as::<Camera3D>("Camera3D")`;
  - if absent, create `Camera3D::new_alloc()`, `set_name("Camera3D")`, add as child of `self.base_mut()`;
  - `camera.set_current(true)`; store `Some(camera)`; call `apply_pose()`.
- Private `apply_pose(&mut self)`:
  - check cached `self.camera` validity (`Gd::is_instance_valid()`); if cached handle exists but is no longer a valid Godot instance, clear `self.camera = None` and return without calling it (Rule 20);
  - compute `pose = self.state.pose()`;
  - if `self.camera` is `Some(cam)` (valid):
    - `eye = Vector3::new(pose.eye[0] as f32, pose.eye[1] as f32, pose.eye[2] as f32)`, `target` likewise;
    - `forward = (target - eye).normalized()`, `right = forward.cross(Vector3::new(0.0, 1.0, 0.0)).normalized()`, `up = right.cross(forward)`;
    - `basis = Basis::from_cols(right, up, -forward)`; `cam.set_transform(Transform3D::new(basis, eye))`; `cam.set_fov(pose.fov_deg as f32)`.
  - `pitch` is validated `> 0` and `< 90`, so `forward` is never parallel to world up and cross product is non-degenerate.
- Public `#[func]` methods (GDScript-visible; mutating methods return `bool`, set `last_error` empty on success and error text on failure; on failure **state and camera pose are unchanged** except `last_error`):
  - `configure_from_catalog(&mut self, catalog: Gd<DataCatalog>) -> bool`: read `catalog.bind().database()`; if `None` set error `"data catalog has no loaded database"` return false; parse `CameraSettings::from_camera_def(&db.gamedata.camera)` and `CameraState::new(settings)` in a scoped block so the catalog borrow ends before mutating self; on success replace `self.state`, clear error, `apply_pose()`, true. This resets map/bounds/ground/pivot to `(0,0)`.
  - `set_map_from_catalog(&mut self, catalog: Gd<DataCatalog>, map_id: GString) -> bool`: read `database()`; missing db -> error false; missing map -> error `"map not found"` false; `CameraMapData::from_map(map)` error -> error false; drop catalog borrow; `self.state.set_map(map_data)`; clear error; `apply_pose()`; true. On any failure leave existing map/pivot/ground unchanged.
  - `reset_camera(&mut self) -> bool`: `state.reset_orientation_and_zoom()`; clear error; `apply_pose()`; true.
  - `set_pivot(&mut self, x: f64, y: f64) -> bool`: `state.set_pivot(x, y)`; on Ok clear error + `apply_pose()` + true, on Err set error false (state unchanged).
  - `pan(&mut self, dx: f64, dy: f64) -> bool`: `state.pan(dx, dy)` same pattern.
  - `zoom_by_notches(&mut self, notches: i32) -> bool`: `state.zoom_by_notches(notches)`; clear error + `apply_pose()` + true (infallible).
  - `rotate_yaw(&mut self, delta_deg: f64) -> bool`: `state.rotate_yaw(delta_deg)` same pattern.
  - `rotate_pitch(&mut self, delta_deg: f64) -> bool`: `state.rotate_pitch(delta_deg)` same pattern.
  - `get_pivot_x(&self) -> f64`, `get_pivot_y(&self) -> f64`, `get_yaw_deg(&self) -> f64`, `get_pitch_deg(&self) -> f64`, `get_height(&self) -> f64`, `get_ground_z(&self) -> f64`, `get_fov_deg(&self) -> f64`, `get_min_height(&self) -> f64`, `get_max_height(&self) -> f64`, `get_pitch_min_deg(&self) -> f64`, `get_pitch_max_deg(&self) -> f64`, `get_wheel_zoom_step(&self) -> f64`, `get_edge_scroll_px(&self) -> i64`, `get_last_error(&self) -> GString`, `has_map(&self) -> bool`.
- `DataCatalog` addition: separate plain `impl DataCatalog { pub(crate) fn database(&self) -> Option<&GameDatabase> { self.db.as_ref() } }` block (outside the `#[godot_api] impl`; no change to `load_data`, JSON outputs, or error behavior).
- `godot/scenes/Main.tscn`: keep `Main` Node3D, `SimRoot`, `StatusLabel`; replace the placeholder `Camera3D` with:
  ```
  [node name="CameraRig" type="CameraRig" parent="."]

  [node name="Camera3D" type="Camera3D" parent="CameraRig"]
  ```
  (`CameraRig::ready` applies the default pose on scene ready; existing Phase 0 E2E still must pass unchanged.)

---

## 3. Geometry / test tolerances

- Core `f64` camera pose tests compare with absolute tolerance `1e-6` world units. Map height sampling tests use `1e-9`. Angle/state/clamp comparisons are exact (`assert_eq!` / direct equality).
- GDScript E2E checks camera transform with tolerance `0.01` world units except the pitch `0.1°` far camera position where tolerance is `1.0`; angle/scalar getters use `absf(a-b) <= 0.001`; forward-direction dot product check uses `> 0.9999`. All GDScript numeric assertions must use negated comparisons (`if not (absf(...) <= tol)` / `if not (dot > 0.9999)`) so NaN values fail closed.
- Expected GDScript f32 values may differ by float32 rounding; use the tolerances above (declared before implementation).

---

## 4. Fixture constants (from committed canonical fixtures; exact)

`crates/lc-data/tests/fixtures/data/gamedata.data` camera:
`edge_scroll_px=3`, `fov_deg="50"`, `initial_height="380"`, `max_height="380"`, `min_height="120"`, `pitch_deg="37.5"`, `pitch_max_deg="89.9"`, `pitch_min_deg="0.1"`, `wheel_zoom_step="10"`, `yaw_deg="0"`.

`crates/lc-data/tests/fixtures/data/maps/dustbowl_valley.data`:
`width=180`, `height=180`, `border=10`, `playable_width=160`, `playable_height=160`, `heights.len()=32400`, `initial_camera=(800, 800, 0)`.

Independent sampled heights (`height_at_world`):
- `(0, 0)` -> `52.5` (grid `(10,10)` byte `84` × `0.625`)
- `(5, 5)` -> `52.03125` (bilinear of `84,84,84,81` at `(0.5,0.5)` × `0.625`)
- `(800, 800)` -> `30.0` (grid `(90,90)` byte `48`)
- `(1600, 1600)` -> `51.25`
- `(1600, 0)` -> `55.0`
- `(-500, -500)` -> `69.375` (clamped to grid `(0,0)`)
- `(5000, 5000)` -> `67.5` (clamped to grid `(179,179)`)
- `(0, 1600)` -> `52.5`
- `(50, 1525)` -> `44.0625`
- `(850, 725)` -> `30.0`

Camera pose fixtures (`height=380.0`, `pitch=37.5°`, `yaw=0°`): `horizontal = 380 / tan(37.5°) = 495.22564167965817`.
- pivot `(800,800)` on dustbowl (`ground_z=30.0`): `eye = [800.0, 410.0, -304.77435832034183]`, `target = [800.0, 30.0, -800.0]`.
- same pivot, `yaw=90°`: `eye = [304.77435832034183, 410.0, -800.0]`, `target = [800.0, 30.0, -800.0]`.
- pivot `(0,1600)` on dustbowl (`ground_z=52.5`), yaw 0, default pitch/height: `eye = [0.0, 432.5, -1104.7743583203418]`, `target = [0.0, 52.5, -1600.0]`.
- pivot `(50,1525)` on dustbowl (`ground_z=44.0625`), yaw 0, default pitch/height: `eye = [50.0, 424.0625, -1029.7743583203418]`, `target = [50.0, 44.0625, -1525.0]`.
- pitch `45°`, height `380.0`, pivot `(0,0)`, ground `0.0`, yaw `0°`: `eye = [0.0, 380.0, 380.0]`, `target = [0.0, 0.0, 0.0]` (tan 45° = 1 exact).
- same pitch `45°`, yaw `90°`: `eye = [-380.0, 380.0, 0.0]`, `target = [0.0, 0.0, 0.0]`.
- pitch `89.9°`, height `380.0`, pivot `(800,800)` on dustbowl, yaw 0: `eye = [800.0, 410.0, -799.3367742108082]`.
- pitch `0.1°`, height `380.0`, pivot `(800,800)` on dustbowl, yaw 0: `eye = [800.0, 410.0, 216923.74107462933]`.
- default no-map pose pivot `(0,0)`: `eye = [0.0, 380.0, 495.22564167965817]`, `target = [0.0, 0.0, 0.0]`.

---

## 5. Required Tests

### Rust unit tests appended in `crates/lc-gdext/src/camera_rig.rs` (10 new: `263 -> 273`)

All tests are `#[cfg(test)] mod tests` in `camera_rig.rs`; use `include_str!("../../lc-data/tests/fixtures/data/gamedata.data")` and `include_bytes!("../../lc-data/tests/fixtures/data/maps/dustbowl_valley.data")` (no `std::fs`). Tests return `Result<(), String>` where fallible, mapping errors via `.map_err(|e| e.to_string())?`; no `unwrap`/`expect`. Use `super::*`; helper `assert_close(actual, expected, tol, label)` returning `Result<(), String>`.

1. `camera_settings_port_defaults_match_gamedata_fixture`:
   - Parse `GAMEDATA_JSON` as `lc_data::GameDataTable` via `serde_json::from_str`; call `CameraSettings::from_camera_def(&gd.camera)?`; assert equals `CameraSettings::port_defaults()` exactly (`assert_eq!`) and assert all 10 individual fields equal the values in §4; validate `port_defaults().validate().is_ok()`.
2. `camera_settings_decimal_parser_grammar_and_validation`:
   - `parse_plain_decimal_f64` accepts: `"0" -> 0.0`, `"10" -> 10.0`, `"37.5" -> 37.5`, `"0.1" -> 0.1`, `"89.9" -> 89.9`, `"-12.25" -> -12.25` (each within `1e-12` of the listed value); `"100000000000.123456789012"` -> finite and `> 100_000_000_000.0` (large-value parse accepted).
   - rejects (`Err(CameraRigError::InvalidDecimal)`): `""`, `" "`, `"+1"`, `"-0"`, `"-0.0"`, `"01"`, `"00"`, `".5"`, `"1."`, `"1e2"`, `"NaN"`, `"inf"`, `"1_0"`, `" 1"`, `"1 "`, `"1.1234567890123"` (13 frac), `"1234567890123"` (13 int), `"1..2"`, `"1,5"`.
   - validation negative cases on clones of `port_defaults()` (each `validate() == Err(CameraRigError::InvalidSettings)` and unmodified defaults validate Ok): `fov_deg=0.0`, `fov_deg=180.0`, `fov_deg=NAN`, `min_height=0.0`, `max_height=119.999`, `max_height=1_000_001.0`, `min_height=1_000_001.0, max_height=1_000_001.0, initial_height=1_000_001.0`, `initial_height=119.0`, `initial_height=381.0`, `pitch_min_deg=0.0`, `pitch_min_deg=0.0009`, `pitch_max_deg=90.0`, `pitch_max_deg=89.9991`, `pitch_max_deg=0.05`, `pitch_deg=0.05`, `pitch_deg=89.95`, `wheel_zoom_step=0.0`, `wheel_zoom_step=-1.0`, `edge_scroll_px=-1`, `yaw_deg=INFINITY`.
   - positive boundary: `min_height=120.0, max_height=120.0, initial_height=120.0, fov_deg=179.9, pitch_min_deg=0.001, pitch_max_deg=89.999, pitch_deg=45.0` validates Ok.
3. `camera_settings_from_camera_def_rejects_bad_decimal`:
   - Parse fixture `GameDataTable`; clone camera def; mutate `fov_deg="1e2"` -> `Err(CameraRigError::InvalidDecimal)`; restore and mutate `min_height="0"` -> `Err(CameraRigError::InvalidSettings)` (valid decimal, invalid settings); mutate `pitch_min_deg="-0"` -> `Err(InvalidDecimal)`; `edge_scroll_px=-1` -> `Err(InvalidSettings)`; unmodified fixture -> `Ok`.
4. `camera_map_from_map_validates_and_samples_heights_exactly`:
   - Parse `DUSTBOWL_JSON` as `lc_data::MapData`; `CameraMapData::from_map(&map)?`; assert fields `width=180,height=180,border=10,playable_width=160,playable_height=160,heights.len()=32400,initial_x=800.0,initial_y=800.0`; assert `bounds_width_world()==1600.0`, `bounds_height_world()==1600.0`; assert all §4 sampled heights via `height_at_world` within `1e-9` (exact equality allowed for exact binary values but tolerance declared); assert non-degeneracy: sample at `(0,0)`, `(800,800)`, `(1600,1600)` are at least 3 distinct values.
5. `camera_map_from_map_rejects_malformed_map_data`:
   - Start from parsed `MapData` clone; each mutation asserts `CameraMapData::from_map` is `Err(CameraRigError::InvalidMap)` and original still Ok: `heights.pop()`; `width=0`; `height=0`; `border=-1`; `playable_width=0`; `playable_height=0`; `playable_height=1` (height mismatch with `height=180`); `border=9` (width/height mismatch); `height_scale="0.5"`; `world_xy_factor="20"`; `width=513, height=513, border=10, playable_width=493, playable_height=493, heights=vec![0_u8; 513 * 513]` (dimension cap `> 512`). Positive boundary counter-case: `border=0, width=512, height=512, playable_width=512, playable_height=512, heights=vec![0_u8; 512 * 512]` -> `Ok` (512 cap accepted). Also `initial_camera.x="1e2"` -> `Err(CameraRigError::InvalidDecimal)`; `initial_camera.x="1000001"` -> `Err(InvalidMap)`; `initial_camera.y="-1000001"` -> `Err(InvalidMap)`; `initial_camera.z="1e2"` -> `Err(InvalidDecimal)`; original still Ok after each.
6. `camera_state_zoom_rotate_reset_and_ground_clamping`:
   - `let settings = CameraSettings::port_defaults(); let mut state = CameraState::new(settings.clone())?;` assert defaults: pivot 0,0 yaw 0 pitch 37.5 height 380 ground_z 0 map None.
   - `zoom_by_notches(1)` -> height 370.0; `zoom_by_notches(100)` -> 120.0; `zoom_by_notches(-100)` -> 380.0; `zoom_by_notches(i32::MAX)` -> 120.0; `zoom_by_notches(i32::MIN)` -> 380.0.
   - `rotate_yaw(90.0)?` -> 90.0; `rotate_yaw(-450.0)?` -> 0.0; `rotate_yaw(-1.0)?` -> 359.0; `rotate_yaw(720.0)?` -> 359.0; `rotate_yaw(1.0)?` -> 0.0; `rotate_yaw(-0.0)?` -> 0.0; `rotate_yaw(-1.0e-20)?` -> 0.0 (tiny negative wrapper clamps `>= 360.0` to `0.0`).
   - `rotate_pitch(1000.0)?` -> 89.9; `rotate_pitch(-1000.0)?` -> 0.1; `rotate_pitch(37.4)?` -> 37.5.
   - set pivot/zoom/rotate state then `reset_orientation_and_zoom()`: yaw 0.0, pitch 37.5, height 380.0, pivot unchanged (set `(12.0, 34.0)` first -> pivot still 12,34, ground 0 since no map).
7. `camera_state_rejects_non_finite_inputs_without_mutation`:
   - From `CameraState::default()`, call each invalid operation and assert error and full state equality unchanged (clone before): `set_pivot(NAN, 0.0)` -> `NonFiniteInput`; `set_pivot(0.0, INFINITY)` -> `NonFiniteInput`; `pan(0.0, NAN)` -> `NonFiniteInput`; `pan(f64::MAX, f64::MAX)` from default pivot `(0,0)` -> `OutOfRangeInput` (`0.0 + f64::MAX` is finite, delegated to `set_pivot` range check); `set_pivot(1_000_001.0, 0.0)` -> `OutOfRangeInput`; `set_pivot(0.0, -1_000_001.0)` -> `OutOfRangeInput`; `rotate_yaw(NAN)` -> `NonFiniteInput`; `rotate_yaw(f64::NEG_INFINITY)` -> `NonFiniteInput`; `rotate_pitch(NAN)` -> `NonFiniteInput`; `rotate_pitch(INFINITY)` -> `NonFiniteInput`. Separately, a `CameraState { pivot_x: f64::MAX, pivot_y: f64::MAX, ..CameraState::default() }` calling `pan(f64::MAX, f64::MAX)` -> `NonFiniteInput` (sum overflows) with state unchanged.
   - Positive counter-cases: `set_pivot(1.5, -2.5)` Ok and state updated; `set_pivot(1_000_000.0, -1_000_000.0)` Ok; `set_pivot(0.0, 0.0)` Ok; `pan(0.5, 0.5)` Ok; `rotate_yaw(10.0)` Ok; `rotate_pitch(1.0)` Ok.
8. `camera_state_pose_default_and_axis_aligned_exact`:
   - `CameraState::default().pose()` assert eye/target per §4 default no-map pose (tol 1e-6), fov 50.
   - `let mut s = CameraState::default(); s.rotate_pitch(7.5)?;` -> pitch 45; pose eye `[0,380,380]`, target `[0,0,0]` (tol 1e-6); `s.rotate_yaw(90.0)?;` pose eye `[-380,380,0]`, target `[0,0,0]`.
   - Map case: `let map = CameraMapData::from_map(&dustbowl)?; let mut s = CameraState::new(CameraSettings::port_defaults())?; s.set_map(map);` pose eye `[800,410,-304.77435832034183]`, target `[800,30,-800]`; `s.rotate_yaw(90.0)?;` eye `[304.77435832034183,410,-800]`; pitch clamp poses check `rotate_pitch(1000.0)` eye z `-799.3367742108082`, then `rotate_pitch(-1000.0)` after reset? Set pitch to 0.1: `s.reset_orientation_and_zoom(); s.rotate_pitch(-1000.0)?;` eye z `216923.74107462933` (tol 1.0 for large value? Core f64 exact enough 1e-6; use 1e-5).
9. `camera_state_set_map_clamps_pivot_and_tracks_terrain`:
   - Parse dustbowl `CameraMapData`; `state.set_map(map.clone())`: pivot `800,800`, ground_z 30.0, yaw/pitch/height unchanged (set yaw 30, pitch 50, height 250 before set_map to prove unchanged).
   - `state.set_pivot(-100.0, 99999.0)?`: pivot `(0.0,1600.0)`, ground_z 52.5; `state.set_pivot(1600.0, 1600.0)?`: ground 51.25; `state.set_pivot(5.0,5.0)?`: ground 52.03125.
   - `state.set_pivot(5000.0, -500.0)?`: clamp `(1600.0, 0.0)`, ground_z `55.0` (§4). Positive counter-case: `set_pivot(800.0, 800.0)` -> ground `30.0`.
10. `camera_state_pan_and_pivot_bounds_across_fixture_map`:
   - Same dustbowl map; `state.set_map(map)` -> `pan(50.0, -75.0)?` -> pivot `(850.0, 725.0)`, ground `30.0`; `pan(-10000.0, 10000.0)?` -> pivot `(0.0, 1600.0)` clamped, ground `52.5`; `pan(50.0, -75.0)?` -> `(50.0, 1525.0)`, ground `44.0625`; `pan(10_000.0, 10_000.0)?` -> pivot `(1600.0, 1600.0)`, ground `51.25`. Negative `pan(NAN, 0.0) == Err(CameraRigError::NonFiniteInput)` and state unchanged. Positive counter-case: `pan(-10.0, 0.0)?` from `(1600.0, 1600.0)` -> pivot `(1590.0, 1600.0)` (x decreases, y stays 1600) and exact ground `50.625` (grid vertex `(169,170)` byte `81` × `0.625`); check `state.set_pivot(5.0, 5.0)?` -> ground `52.03125` (exact fixture).

Let's compute sample(850,725) now quickly later; but we can put in card after compute.

### GDScript E2E gate (`Tests/godot_e2e/phase2_camera_rig.gd` + `scripts/run_godot_phase2_camera_gate.py`)

Driver `scripts/run_godot_phase2_camera_gate.py`:
- Pure stdlib; `import argparse, glob, os, shutil, subprocess, sys, tempfile, time, Path, Optional, Sequence`. `REPO_ROOT = Path(__file__).resolve().parent.parent`.
- Constants: `GATE_SCRIPT_SOURCE = REPO_ROOT / "Tests" / "godot_e2e" / "phase2_camera_rig.gd"`, `GODOT_DIR = REPO_ROOT / "godot"`, `FIXTURE_DATA_DIR = REPO_ROOT / "crates" / "lc-data" / "tests" / "fixtures" / "data"`, `ERROR_MARKERS = ("ERROR:", "SCRIPT ERROR", "Parse Error", "Failed to load GDExtension", "Can't open dynamic library", "PHASE2_CAMERA_FAIL:")`.
- `class Phase2CameraGateError(ValueError)`.
- `native_library_name() -> str` (`lc_gdext.dll` on `os.name == "nt"` else `liblc_gdext.so`).
- `find_godot(explicit: Optional[str]) -> Path` (same resolution order as Phase 1 driver; explicit nonexistent raises `Phase2CameraGateError`; does not fall back when explicit provided).
- `_find_error_lines(text: str) -> List[str]`.
- `_run_step(name, cmd, cwd, timeout) -> subprocess.CompletedProcess`: `subprocess.run(... capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=timeout)`; catch `TimeoutExpired`/`OSError` -> `Phase2CameraGateError`; scan combined output with `_find_error_lines`; non-zero exit or error lines -> `Phase2CameraGateError` with concise tail.
- `prepare_project(project_dir: Path) -> None`: `mkdir(parents=True, exist_ok=True)`; copy `project.godot`, `LiberatedCommander.gdextension`, `icon.png` from `GODOT_DIR`; copytree `GODOT_DIR/scenes` -> `project_dir/scenes`; ensure `GODOT_DIR/bin/<native_library_name()>` exists else raise `Phase2CameraGateError` and copy into `project_dir/bin/`; ensure `GATE_SCRIPT_SOURCE` exists else raise; copy into `project_dir/tests/phase2_camera_rig.gd`; ensure `FIXTURE_DATA_DIR` exists else raise; copytree `FIXTURE_DATA_DIR` -> `project_dir/data`; create `project_dir/.godot/extension_list.cfg` containing exactly `"res://LiberatedCommander.gdextension\n"` (LF). No editor import is run: the gate only reads plain JSON `.data` via `FileAccess` and loads a text scene/script, and a fresh minimal temp project crashes Godot 4.7.2's `--import` on `loading_editor_layout`; writing the extension registry directly loads the GDExtension for `--path` script runs. (All missing prerequisites -> typed `Phase2CameraGateError`, no traceback.)
- `run_gate(godot: Path, *, keep_temp: bool = False, work_root: Optional[Path] = None) -> int`: create temp root `lc_phase2_camera_gate_` unless `work_root` given; `prepare_project(root / "project")`; run `[str(godot), "--headless", "--path", str(project_dir), "--script", str(project_dir / "tests" / "phase2_camera_rig.gd")]` cwd `project_dir` timeout 120 (no `--import` step); require returncode 0 and `"PHASE2_CAMERA_PASS:"` in stdout; print stdout + `Phase 2 camera gate: PASS (headless fixture run, {elapsed}s)`; cleanup temp unless `keep_temp`; on error raise `Phase2CameraGateError`; unexpected exceptions mapped to `Phase2CameraGateError` in `main` (catch `(OSError, ValueError, KeyError, IndexError, TypeError, OverflowError, RecursionError)`).
- `main(argv)`: `--godot`, `--keep-temp`; on `Phase2CameraGateError` print `f"phase2 camera gate error: {exc}"` stderr return 1; on success return 0.
- `scripts/ci_phase0.py`: add module to `GODOT_PORT_TEST_MODULES`; add step after `Godot Phase 1 exit gate (.pck)`:
  ```python
  p_cam_gate = run_step(
      "Godot Phase 2 camera gate",
      [sys.executable, "scripts/run_godot_phase2_camera_gate.py", "--godot", godot],
      env,
      timeout=240,
  )
  check(p_cam_gate.returncode == 0, "Godot Phase 2 camera gate")
  ```

Gate GDScript sequence (`phase2_camera_rig.gd`, extends `SceneTree`, guard `_failed` in `_process`, no `set_process(`):
- `_initialize`: load `res://scenes/Main.tscn`, instantiate, verify not null; `get_root().add_child(_main)`; get `CameraRig` child (`_main.get_node_or_null("CameraRig")`) and `SimRoot`/`StatusLabel` presence (existing nodes still there); create `DataCatalog` via `ClassDB.instantiate("DataCatalog")`, add to root; assert `load_data("res://data") == true`; else fail marker. `_step = 1`.
- `_process`: if `_failed` return true; frame 1:
  - verify `_rig != null`, `has_method` list includes `configure_from_catalog`, `set_map_from_catalog`, `reset_camera`, `set_pivot`, `pan`, `zoom_by_notches`, `rotate_yaw`, `rotate_pitch`, `get_pivot_x`, `get_pivot_y`, `get_ground_z`, `get_yaw_deg`, `get_pitch_deg`, `get_height`, `get_fov_deg`, `get_min_height`, `get_max_height`, `get_pitch_min_deg`, `get_pitch_max_deg`, `get_wheel_zoom_step`, `get_edge_scroll_px`, `get_last_error`, `has_map`.
  - child `Camera3D` exists under rig (`_rig.get_node_or_null("Camera3D") is Camera3D`), `cam.current == true`, and `_rig.find_children("*", "Camera3D", true, false).size() == 1` (no duplicate children); check default settings via getters: fov 50, height 380, yaw 0, pitch 37.5, min 120, max 380, pitch_min 0.1, pitch_max 89.9, wheel 10, edge 3, has_map false, ground 0; child `cam.fov` ≈ 50; default no-map pose camera position ≈ `(0,380,495.22564167965817)` tol 0.01; forward `-cam.global_transform.basis.z` dot toward `(0,0,0)` > 0.9999.
  - `configure_from_catalog(catalog)` true; last_error empty; re-check all settings getters (fov 50, height 380, yaw 0, pitch 37.5, min 120, max 380, pitch_min 0.1, pitch_max 89.9, wheel 10, edge 3, ground 0) and `has_map` false.
  - `set_map_from_catalog(catalog, "dustbowl_valley")` true; last_error empty; pivot 800,800; ground 30; has_map true; camera pos `(800,410,-304.77435832034183)` tol 0.01; forward dot target `(800,30,-800)` > 0.9999; `cam.fov` ≈ 50.
  - `rotate_yaw(90.0)` true -> yaw 90; camera pos `(304.77435832034183,410,-800)` tol 0.01; forward dot target > 0.9999.
  - `rotate_yaw(-450.0)` true -> yaw 0; camera pos back default map pose tol 0.01.
  - `rotate_pitch(1000.0)` true -> pitch 89.9; camera pos `(800,410,-799.3367742108082)` tol 0.01.
  - `rotate_pitch(-1000.0)` true -> pitch 0.1; camera pos `(800,410,216923.74107462933)` tol 1.0.
  - `reset_camera()` true -> yaw 0, pitch 37.5, height 380, pivot unchanged 800,800, camera pos default map pose tol 0.01.
  - `zoom_by_notches(1)` -> height 370; camera pos y 400.0 tol 0.01; `zoom_by_notches(100)` -> height 120, camera pos y 150.0 tol 0.01; `zoom_by_notches(-100)` -> height 380, camera pos y 410.0 tol 0.01; fov still 50.
  - `set_pivot(-100.0, 99999.0)` true -> pivot 0,1600; ground 52.5; camera pos `(0,432.5,-1104.7743583203418)` tol 0.01.
  - `pan(50.0, -75.0)` true -> pivot 50,1525; ground 44.0625; camera pos `(50,424.0625,-1029.7743583203418)` tol 0.01.
  - `set_pivot(NAN, 0.0)` false; `get_last_error()` non-empty; pivot still 50,1525; `rotate_yaw(INF)` false; pivot still 50,1525, yaw still 0; `pan(0.0, -INF)` false; pivot/ground still 50,1525/44.0625.
  - `set_map_from_catalog(catalog, "missing_map")` false; last_error non-empty; state still has_map true, pivot 50,1525, ground 44.0625; `rotate_yaw(1.0)` true -> clears last_error; rotate back `rotate_yaw(-1.0)`.
  - standalone creation check: `_solo = ClassDB.instantiate("CameraRig")`; `_solo.name = "SoloCameraRig"`; `get_root().add_child(_solo)`; set `_step = 2` and `_frame = 0`; return false.
- frame 2 of `_step == 2`: verify `_solo.get_node_or_null("Camera3D") is Camera3D`, `solo_cam.current == true`, and `_solo.find_children("*", "Camera3D", true, false).size() == 1`; `_solo.configure_from_catalog(catalog) == true`; `_solo.set_map_from_catalog(catalog, "dustbowl_valley") == true`; `_solo.get_ground_z()` ≈ 30.0; create unloaded DataCatalog `_unloaded = ClassDB.instantiate("DataCatalog")` add root; call `_rig.configure_from_catalog(_unloaded)` false and `_rig.get_last_error()` non-empty; verify `_rig` unchanged (fov 50, has_map true, pivot 50,1525); cleanup: `_unloaded.queue_free()`, `_solo.queue_free()`, `_catalog.queue_free()`, `_main.queue_free()`; `_step = 3`, `_frame = 0`.
- `_step == 3`: wait 3 frames then print `PHASE2_CAMERA_PASS: camera rig constants, 2D map clamp/terrain, pan/zoom/rotate/reset, and error guards verified`; `quit(0)`; return true. Any failed assertion calls `_fail(msg)`: sets `_failed=true`, prints `PHASE2_CAMERA_FAIL: <msg>`, `quit(1)`, returns true. Cleanup of null/instance validity guarded.

### Python tests (`test_phase2_camera_gate.py`, 6 tests, pure stdlib, 0 skips)

- `test_find_godot_and_error_lines`: bogus explicit path raises `Phase2CameraGateError`; temp file resolves; `native_library_name()` matches `os.name`; `_find_error_lines("ok\nERROR: x\nPHASE2_CAMERA_FAIL: y\nwarn")` length 2.
- `test_prepare_project_copies_fixture_data_and_script`: with `tempfile.TemporaryDirectory()` and patched module globals `GODOT_DIR` (fake temp tree with `project.godot`, `.gdextension`, `icon.png`, `scenes/Main.tscn` containing `type="CameraRig"`, `bin/<native_library_name()>` bytes), `GATE_SCRIPT_SOURCE` (temp file), `FIXTURE_DATA_DIR` (temp dir with `gamedata.data` and `maps/dustbowl_valley.data`), call `prepare_project(project_dir)`; assert copied files exist and byte-identical, `data/maps/dustbowl_valley.data` present, and `.godot/extension_list.cfg` contains exactly `"res://LiberatedCommander.gdextension\n"`. Missing library variant: remove bin file -> raises `Phase2CameraGateError`.
- `test_run_step_normalizes_failures_and_timeouts`: mock `subprocess.run` returning `CompletedProcess(["cmd"],0,"ok","ERROR: bad")` -> raises; return 0 clean -> returns proc; `TimeoutExpired` -> raises; `OSError` -> raises.
- `test_main_error_path_returns_nonzero_no_traceback`: invalid `--godot` path -> `main(...) == 1`, redirected stderr contains `phase2 camera gate error:` and `Traceback` absent.
- `test_gate_script_contract_and_ci_registration`: read `Tests/godot_e2e/phase2_camera_rig.gd` and assert needles in §6 (including `pan(`, `find_children`, `.current`); read `scripts/ci_phase0.py` and assert new module id and `run_godot_phase2_camera_gate.py`; read the driver and assert it has no `"--import"` argument; read `godot/scenes/Main.tscn` and assert `type="CameraRig"` and `type="Camera3D"` child under `CameraRig`, `type="SimRoot"` and `type="StatusLabel"` still present; no `set_process(` in GDScript; no `std::fs` in `crates/lc-gdext/src/camera_rig.rs`; SPDX header present.
- `test_run_gate_marker_rejection_cleanup_and_keep_temp`: patch `prepare_project` to create a minimal project dir, patch `tempfile.mkdtemp` to return a temp-owned root, and patch `_run_step`; (a) `_run_step` returns exit 0 with stdout lacking `PHASE2_CAMERA_PASS:` -> `run_gate` raises `Phase2CameraGateError` and removes the owned temp root; (b) stdout contains `PHASE2_CAMERA_PASS:` -> returns 0 and removes owned temp root; (c) with `keep_temp=True` -> returns 0 and keeps the owned temp root; verify the command passed to `_run_step` contains `--headless`, `--path`, `--script` and not `--import`; (d) `work_root` pointing to an existing regular file raises `Phase2CameraGateError`.

---

## 6. Machine gate expectations

Orchestrator runs after implementation and after any review fixes:
1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `py -3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json`
4. `cargo test --workspace` (**>= 273 passed, 0 failed, 0 ignored**; includes 10 new `lc-gdext` Rust unit tests; `c3_damage_golden` 84,305 oracle assertions)
5. `cargo test --workspace --release` (273 passed, 0 failed, 0 ignored)
6. `py -3 scripts/ci_phase0.py` (`CI PHASE 0 PASSED (all self-contained checks green).`; cargo 273/273; `godot_port` Python tests 0 skips including new module; Godot E2E + PCK Phase 1 exit gate PASS + new headless Phase 2 camera gate PASS)
7. `git diff --stat` touches only the 9 allowed paths in §Scope; `crates/lc-sim`/`lc-data`/`lc-math`/`lc-net`/`lc-soak` unchanged; `SNAPSHOT_FORMAT_VERSION == 12` and all existing p2 tests unchanged and green; `LICENSE.md` diff empty; no forbidden trademarks in added files.
