# Spec Card `INC-P2-W` — WorldInput live pointer intake, camera projection picking, box select, and controller dispatch

- **id:** `INC-P2-W`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat & Debug Playable View)
- **title:** Pure screen-space picking/box-select/terrain-ray/drag-pan helpers plus a Godot `WorldInput` Node that consumes live mouse-button/wheel events through `InputController` and dispatches to `SelectionController`/`CameraRig` with a headless fixture gate
- **depends_on:** `INC-P2-R` (`CameraRig`, `Camera3D`, map bounds/height), `INC-P2-S` (`MapView` terrain height/bounds), `INC-P2-T` (`SimRoot::load_debug_scenario_from_catalog` fixture), `INC-P2-U` (`SelectionController`), `INC-P2-V` (`InputController`), Phase 2 headless gate/driver conventions
- **non-goals:** **no** sim order issuing (`World`/`BrainColumns`/`PlayerCommand` untouched), no keyboard/shortcut/action dispatch beyond mouse buttons, no mouse-motion tracking or box-select/HUD drawing/overlay, no cursor state machine, no control groups, no double-click/Alt-select behavior, no shroud visibility filtering, no building placement/target-power confirm execution (`ModalConfirm` is recorded only), no camera edge-scroll/keyboard rotation, no camera motion smoothing; **no** `lc-sim`/`lc-data`/`lc-math`/`lc-net`/`lc-soak`/Cargo changes (`SNAPSHOT_FORMAT_VERSION` stays `12`; no `SIM_INVARIANTS.tsv` rows); **no** edits to existing camera/map-view/view-sync/selection/input-controller source, drivers, gates, or Python tests

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-gdext/src/world_input.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; pure picking/box-select/terrain-ray/drag-pan helpers + Godot `WorldInput` Node + 10 `#[cfg(test)]` unit tests).
2. `crates/lc-gdext/src/lib.rs` (**EDIT** — add `mod world_input;` and re-export all public world-input symbols; existing `SimRoot`/`DataCatalog`/camera/map/view/selection/input-controller behavior unchanged).
3. `godot/scenes/Main.tscn` (**EDIT** — add `[node name="WorldInput" type="WorldInput" parent="."]` after `InputController` and before `CameraRig`; keep all existing entries intact).
4. `Tests/godot_e2e/phase2_world_input.gd` (**NEW** — SPDX header comment; headless Godot world-input gate).
5. `scripts/run_godot_phase2_world_input_gate.py` (**NEW** — SPDX header; pure-stdlib, temp-dir-only headless driver mirroring the input-controller driver; no synthetic model scenes/shaders required; no `--import`).
6. `tools/asset_gen/tests/godot_port/test_phase2_world_input_gate.py` (**NEW** — SPDX header; pure stdlib, zero skips, temp dirs only, 6 tests).
7. `scripts/ci_phase0.py` (**EDIT** — add `"tools.asset_gen.tests.godot_port.test_phase2_world_input_gate"` to `GODOT_PORT_TEST_MODULES` after the input-controller module; add the new gate step immediately after the input-controller gate; no other changes).

## NEVER-EDIT / locked files

- `LICENSE.md`, `docs/godot-port/LOCKED_ORACLES.json`, `docs/godot-port/oracles/**`, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this already-committed card), `docs/godot-port/SIM_INVARIANTS.tsv`, `docs/godot-port/BEHAVIOR_PARITY.tsv`.
- `Cargo.toml`, `Cargo.lock`, `crates/lc-data/**`, `crates/lc-math/**`, `crates/lc-net/**`, `crates/lc-sim/**`, `crates/lc-soak/**`, `crates/lc-gdext/Cargo.toml`, `crates/lc-gdext/src/{camera_rig.rs,data_catalog.rs,map_view.rs,view_sync.rs,selection.rs,input_controller.rs}`.
- `scripts/run_godot_e2e.py`, `scripts/run_godot_phase1_gate.py`, `scripts/run_godot_phase2_{camera,map_view,view_sync,selection,input_controller}_gate.py`, `Tests/godot_e2e/{phase0_sim_root_e2e.gd,phase1_exit_gate.gd,phase2_{camera_rig,map_view,view_sync,selection,input_controller}.gd}`, `tools/asset_gen/**` except the new Python test file.
- `godot/project.godot`, `godot/LiberatedCommander.gdextension`, `godot/bin/**`, `godot/shaders/**`.

## Hard rules (machine gates enforce)

- **Subagents MUST NOT run `git`, `cargo`, `rustc`, `rustfmt`, `clippy`, or `godot`.** Orchestrator runs all builds/tests/commits serially (Rule 2).
- `lc-gdext` is the presentation boundary: `f64`/`f32` presentation conversions are allowed here; **zero `std::fs`/`fs::`**, no `unsafe`, no `todo!()`/`unimplemented!()`, no stubs, no `#[ignore]`, and **no `.unwrap()`/`.expect(`** in new production code or tests. Tests return `Result<(), String>` and use explicit `match`/`unwrap_or`.
- Tests and gate code must not use `std::fs`; Rust unit tests use literals only (they do not need fixture files except optional parse via `include_bytes!`; this card's pure helpers need no fixture).
- No deleted/weakened assertions; existing tests unchanged; SPDX header on every new file; pure LF; no trailing whitespace; `cargo fmt --all -- --check` clean.
- Borrow discipline (Rule 19): never hold a `Gd<DataCatalog>`/`Gd<SimRoot>`/`Gd<SelectionController>`/`Gd<InputController>`/`Gd<CameraRig>`/`Gd<MapView>` borrow across another Godot call or across mutation of self. Read `bind()`/`bind_mut()` values into plain locals, drop the borrow, then call the next sibling/Godot API. `WorldInput` caches no sibling-node handles; it stores only the configured `Gd<DataCatalog>` (validity-checked with `is_instance_valid()` on every use and after `configure_from_catalog`).
- `WorldInput` reads only read-only sim/catalog data; it never mutates `World`, never calls `step_tick`, and never issues sim orders in this increment.
- Non-tautological tests: expected routing decisions, selection changes, picks, target coordinates, and camera pivots are independent literals/fixtures. Negative tests have positive counter-cases. GDScript assertions use explicit comparisons and fail closed on NaN; gate screen coordinates are derived from the engine camera projection of known debug-scenario SAGE positions `(800,800)`, `(900,800)`, `(850,900)`, `(950,900)` (not from `WorldInput`'s own code).
- `cargo fmt` and `cargo clippy --workspace --all-targets -- -D warnings` must be clean; keep helper functions private unless listed in §1/§2.

## Clean-room / spec references

- `PLAN.md` §9.3 (camera controls, input routing GUI → modal → selection/world, selection picks own units preferred then others, drag rectangle selects owned mobile units, right-click context resolution, screen ray/pick hovered object & terrain).
- `PORTING.md` §1/§2 (presentation boundary, `to_godot` only at presentation boundary).
- `docs/godot-port/spec/cards/INC-P2-V.md` (InputController decision-only API and node conventions), `INC-P2-U.md` (SelectionController API and fixtures), `INC-P2-R.md` (CameraRig pose/bounds/pan), `INC-P2-S.md` (MapView height/bounds), `INC-P2-T.md` (debug scenario 4 entities).
- `crates/lc-gdext/src/{input_controller.rs,selection.rs,camera_rig.rs,map_view.rs,view_sync.rs,lib.rs}`.
- `crates/lc-data/src/tables.rs` (`ObjectTemplateDef.kind_of` / `locomotor`), `docs/godot-port/REVIEW_RULES.md`.

---

## 1. Pure world-input core in `crates/lc-gdext/src/world_input.rs` (public, re-exported from `lib.rs`)

### 1.1 Constants and pure types

```rust
pub const WORLD_PICK_RADIUS_PX: f64 = 24.0;
pub const WORLD_RAY_MAX_DISTANCE: f64 = 8192.0;
pub const WORLD_RAY_MARCH_STEP: f64 = 4.0;
pub const WORLD_RAY_BISECT_ITERATIONS: u32 = 24;
pub const WORLD_INPUT_DEFAULT_VIEWPORT_HEIGHT: f64 = 720.0;

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PickCandidate {
    pub entity_slot: u32,
    pub screen_x: f64,
    pub screen_y: f64,
    pub owner: u32,
    pub mobile: bool,
}
```

- `pub fn route_decision_from_name(name: &str) -> Option<InputRouteDecision>`: exact names from `InputRouteDecision::name()` (`"Gui"`, `"ModalConfirm"`, `"ModalCancel"`, `"SelectWorld"`, `"ContextOrder"`, `"Deselect"`, `"BoxSelect"`, `"CameraScroll"`, `"None"`); anything else (including empty/case variants) returns `None`.

### 1.2 Screen-space entity picking

```rust
pub fn pick_best_candidate(
    candidates: &[PickCandidate],
    click_x: f64,
    click_y: f64,
    local_player: u32,
    radius_px: f64,
) -> Option<u32>
```

- Invalid input (`click_x`/`click_y`/`radius_px` non-finite or `radius_px < 0.0`) ⇒ `None`. `radius_px == 0.0` accepts exact hits only.
- Skip any candidate with non-finite `screen_x`/`screen_y`; compute `dx = screen_x - click_x`, `dy = screen_y - click_y`, `dist_sq = dx*dx + dy*dy`; skip non-finite `dist_sq` or `dist_sq > radius_px * radius_px` (boundary `==` is accepted).
- Preference order: **own** (`owner == local_player`) always beats every non-own candidate regardless of distance; within the same preference class choose smaller `dist_sq`, then smaller `entity_slot` (deterministic tie-break, no unordered iteration). Duplicate slots never occur from the node, but if passed the deterministic key still chooses the same slot; return the winning slot.
- Own candidate outside radius is ignored and a non-own candidate inside radius may win (radius filter happens before preference).

### 1.3 Box-selection membership

```rust
pub fn box_select_candidates(
    candidates: &[PickCandidate],
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    local_player: u32,
) -> Vec<u32>
```

- Any non-finite rectangle coordinate ⇒ `Vec::new()`. Normalize each axis with `min`/`max` (inverted drags work); boundaries are inclusive (`min <= coord <= max`).
- Include a candidate iff `owner == local_player && mobile && screen_x/screen_y finite && inside rect`. Exclude enemy-owned and immobile (`mobile == false`) candidates even if inside the rectangle.
- Return ascending sorted unique `entity_slot` list (use `sort_unstable` + `dedup`; deterministic order).

### 1.4 Terrain ray march (Godot world space)

```rust
pub fn raycast_terrain<F: Fn(f64, f64) -> f64>(
    origin: [f64; 3],
    direction: [f64; 3],
    max_distance: f64,
    bounds_min: [f64; 2],
    bounds_max: [f64; 2],
    ground_y_at: F,
) -> Option<[f64; 3]>
```

- All inputs must be finite; `max_distance > 0.0`; `bounds_min[0] <= bounds_max[0]` and `bounds_min[1] <= bounds_max[1]`; direction length must be `> 0.0` and finite. Normalize direction by its Euclidean length. Return `None` on invalid input.
- `bounds_min`/`bounds_max` are `[min_x, min_z]` / `[max_x, max_z]` in **Godot** XZ coordinates. `ground_y_at(gx, gz)` returns Godot terrain Y (if non-finite, return `None`).
- March from `t = 0.0` in `WORLD_RAY_MARCH_STEP` increments up to `WORLD_RAY_MAX_DISTANCE` (bounded by `max_distance`; include the final `max_distance` sample). At each sample `p = origin + normalized_direction * t`: if `p.x`/`p.z` is outside the XZ bounds, this sample is not a hit and resets "previous inside sample". If inside, evaluate `ground = ground_y_at(p.x, p.z)` and `diff = p.y - ground`.
  - If `diff <= 0.0` and there was a previous inside sample with `prev_diff > 0.0`: bisect `t` between the previous inside sample and this sample for `WORLD_RAY_BISECT_ITERATIONS` iterations; choose the side with `diff <= 0.0` as upper bound; return the hit at the upper-bound XZ with Y replaced by `ground_y_at(hit_x, hit_z)` (so the result is on the sampled surface).
  - If the first inside sample already has `diff <= 0.0` (e.g., ray starts inside terrain or enters bounds below ground): return `[p.x, ground, p.z]` for that sample (defensive, still on the sampled surface).
  - Otherwise remember this inside sample (`prev_diff = diff`, previous `t`) and continue.
- No hit within `max_distance` or no inside-bounds crossing ⇒ `None`. The function is pure, deterministic, and makes no Godot calls.

### 1.5 Screen-drag to camera pan

```rust
pub fn drag_delta_to_pan(
    dx_px: f64,
    dy_px: f64,
    camera_height: f64,
    fov_deg: f64,
    viewport_height: f64,
    yaw_deg: f64,
) -> Option<(f64, f64)>
```

- Validate finite inputs; `camera_height > 0.0`, `viewport_height > 0.0`, `0.0 < fov_deg < 180.0`; return `None` otherwise.
- `world_per_px = 2.0 * camera_height * (fov_deg.to_radians() * 0.5).tan() / viewport_height`; must be finite and `> 0.0`.
- Camera forward/right in SAGE `(x, y)` for `yaw_deg`: `forward = (sin(yaw), cos(yaw))`, `right = (cos(yaw), -sin(yaw))` (matches `CameraState::pose`: yaw 0 looks north `+y`, screen right is east `+x`).
- Drag-to-pan moves the camera pivot in the drag direction: `dx_world = (dx_px * right.x + (-dy_px) * forward.x) * world_per_px`, `dy_world = (dx_px * right.y + (-dy_px) * forward.y) * world_per_px` (dragging right pans east; dragging up pans forward/north; dragging down pans backward). Return `Some((dx_world, dy_world))` only if both are finite.
- Reference clean values: `(10.0, -20.0, 100.0, 90.0, 200.0, 0.0)` ⇒ `(10.0, 20.0)`; yaw 90 with same drag ⇒ `(20.0, -10.0)`; yaw 180 ⇒ `(-10.0, -20.0)`; yaw 270 ⇒ `(-20.0, 10.0)` (scale is exactly `1.0` because `2*100*tan(45°)/200 = 1`).

---

## 2. Godot `WorldInput` Node in `world_input.rs`

```rust
#[derive(GodotClass)]
#[class(base=Node)]
pub struct WorldInput {
    catalog: Option<Gd<DataCatalog>>,
    local_player: u32,
    press: Option<PointerPress>,
    last_route: String,
    last_pick_slot: Option<u32>,
    last_target: Option<(f64, f64)>,
    last_error: String,
    base: Base<Node>,
}
```

- Private `PointerPress { button: PointerButton, x: f64, y: f64, at_ms: u64 }`.
- `INode::init`: `catalog = None`, `local_player = 0`, `press = None`, `last_route = ""`, `last_pick_slot = None`, `last_target = None`, `last_error = ""`.
- `INode::ready`: call `self.base_mut().set_process_unhandled_input(true)`.
- `INode::unhandled_input(&mut self, event: Gd<InputEvent>)`: call `self.handle_input_event(event)` and ignore the boolean result (live engine path). No other Node virtuals are needed.
- Sibling lookup uses relative paths from `self.base()` (no cached handles): `../InputController` (`InputController`), `../SelectionController` (`SelectionController`), `../CameraRig` (`CameraRig`), `../CameraRig/Camera3D` (`Camera3D`), `../SimRoot` (`SimRoot`), `../MapView` (`MapView`).
- Every `#[func]` that returns a status returns `false`/empty and sets `last_error` on failure; success clears `last_error`. Getters never mutate `last_error`. String return values are `GString::from(...)`.
- New files must not use `.unwrap()`/`.expect(`; zero `std::fs`/`fs::`.

Exact `#[func]` methods:

1. `configure_from_catalog(&mut self, catalog: Gd<DataCatalog>) -> bool`
   - If `catalog` invalid (`!catalog.is_instance_valid()`) or its `database()` is `None` ⇒ `last_error = "data catalog has no loaded database"`, return `false`, leave previous catalog unchanged.
   - Otherwise store `Some(catalog)`, clear error, return `true`. (No input map work here; `InputController` owns seeding.)
2. `is_configured(&self) -> bool` — `true` iff `catalog` is `Some` and still `is_instance_valid()`.
3. `handle_input_event(&mut self, event: Gd<InputEvent>) -> bool`
   - Try `InputEventMouseButton` (clone `event` then `try_cast::<InputEventMouseButton>()`; non-mouse or other mouse button indices such as middle/X buttons ⇒ return `false`, leave state/error unchanged).
   - Supported `MouseButton` values: `LEFT`, `RIGHT`, `WHEEL_UP`, `WHEEL_DOWN` (use `godot::global::MouseButton`).
   - **Wheel** (`WHEEL_UP`/`WHEEL_DOWN`): only when `event.is_pressed()`; call `CameraRig::zoom_by_notches(+1 for WHEEL_UP, -1 for WHEEL_DOWN)`; on success clear error, return `true`; missing camera rig / failed call sets error and returns `false` (engine `zoom_by_notches` currently always returns true). Wheel events do not alter `press`, `last_route`, `last_pick_slot`, `last_target`. Wheel release (`is_pressed()==false`) returns `false` with no error/state change.
   - **Left/Right press** (`is_pressed()==true`): if a press is already active ⇒ `last_error = "pointer press already active"`, return `false` (keep existing press). Read `event.get_position()` into `f64`; if either coordinate non-finite ⇒ `last_error = "non-finite pointer position"`, return `false`. Store `press = Some(PointerPress { button: Left/Right, x, y, at_ms: Time::singleton().get_ticks_msec() })`, clear error, return `true`. Press does **not** change selection/camera/last_route outputs.
   - **Left/Right release**: take `press`; if none ⇒ `last_error = "no active pointer press"`, return `false`. If released button differs from the stored press button ⇒ restore the stored press, `last_error = "pointer release button mismatch"`, return `false`. Read release position; non-finite ⇒ `last_error = "non-finite pointer position"`, return `false` (press remains consumed). Compute `dx = round(release_x - press.x)` and `dy = round(release_y - press.y)` as `i64` (saturating/`round()` conversion; all display f64 math allowed in `lc-gdext`), and `elapsed_ms = u64-to-i64 saturating(Time::singleton().get_ticks_msec().saturating_sub(press.at_ms))` (`i64::MAX` on overflow).
   - **Route through sibling `InputController`**: compute `gui_hovered = self.base().get_viewport().is_some_and(|vp| vp.gui_get_hovered_control().is_some())`; call `InputController::classify_pointer(dx, dy, elapsed_ms)`; if it returns empty ⇒ set `last_route = ""`, `last_pick_slot = None`, `last_target = None`, `last_error = InputController.get_last_error()` (exact string), return `false`. Otherwise call `InputController::route_pointer_action(gui_hovered, button.name(), gesture)`; if empty ⇒ same reset + propagate error, return `false`. Parse the returned route string with `route_decision_from_name`; unknown ⇒ reset + `"unsupported route decision"`, return `false`. Missing `../InputController` ⇒ reset + `"missing InputController sibling"`, return `false`.
   - On successful routing: set `last_route = decision.name()`, `last_pick_slot = None`, `last_target = None`, clear error, then dispatch by decision (§2.1). Return the dispatch result.
4. `is_pointer_pressed(&self) -> bool`
5. `get_press_button(&self) -> GString` — `"Left"`, `"Right"`, or `""` when no active press (uses `PointerButton::name()`).
6. `set_local_player(&mut self, local_player: i64) -> bool` — `local_player < 0` or `u32::try_from` failure ⇒ `last_error = "invalid local player"`, leave value unchanged, return `false`; else store, clear error, return `true` (does not validate against the current world).
7. `get_local_player(&self) -> i64` — `i64::from(self.local_player)`.
8. `get_last_route(&self) -> GString` — `""` initially; after a completed release gesture the `InputRouteDecision::name()` string even if dispatch later failed; reset to `""` on classification/routing error.
9. `get_last_pick_slot(&self) -> i64` — picked slot (`0..=u32::MAX` as `i64`) or `-1`.
10. `has_last_target(&self) -> bool` — whether `last_target` is `Some`.
11. `get_last_target_x(&self) -> f64` — SAGE world X of `last_target` or `0.0` when absent.
12. `get_last_target_y(&self) -> f64` — SAGE world Y of `last_target` or `0.0` when absent.
13. `get_last_error(&self) -> GString`.

### 2.1 Node dispatch by route decision

- **`Gui`**: no selection/camera/state change beyond setting `last_route`/clearing error; return `true`.
- **`ModalConfirm`**: record only (no mode change, no selection/camera change); return `true`. (Placement confirmation belongs to a future placement increment.)
- **`ModalCancel`**: call sibling `InputController::cancel_modal_mode()`; return `true`, propagate missing sibling error `"missing InputController sibling"` if absent.
- **`Deselect`**: call sibling `SelectionController::clear_selection()`; return `true` (missing sibling ⇒ `"missing SelectionController sibling"` error, `false`). Selection clear never touches camera/catalog.
- **`None`**: no-op (e.g., modal left-drag), return `true`.
- **`SelectWorld`**:
  - Build candidates via `collect_projected_candidates` (below), pick with `pick_best_candidate(&candidates, release_x, release_y, local_player, WORLD_PICK_RADIUS_PX)`; store `last_pick_slot = picked`.
  - With `shift = event.is_shift_pressed()`: if `picked` is `Some(slot)` call `SelectionController::toggle_slot(i64::from(slot))` when shift or `replace_selection(PackedInt32Array containing that one slot)` when not shift; if `picked` is `None`: when not shift call `clear_selection()`, when shift do nothing. If the selection call returns `false`, set `last_error` from `SelectionController.get_last_error()` and return `false`.
  - Success clears error, returns `true`.
- **`BoxSelect`**:
  - Normalize the rectangle from `(press.x, press.y)` to `(release_x, release_y)` in `box_select_candidates(&candidates, press.x, press.y, release_x, release_y, local_player)`; convert slots to `PackedInt32Array` (i32 values; all slots are `< 65536`).
  - `shift == true` ⇒ `SelectionController::add_to_selection(packed)`; `shift == false` ⇒ `SelectionController::replace_selection(packed)` (empty rectangle therefore clears selection when unshifted). `last_pick_slot` remains `None`; `last_target` remains `None`. Propagate selection failure/error as above.
- **`ContextOrder`**:
  - Compute pick at release position (`pick_best_candidate`); compute terrain target at release position (`terrain_target_at`, below; `Ok(None)` if MapView has no map). Store `last_pick_slot = picked`, `last_target = terrain_target`.
  - `hovered_slot_i64 = picked.map(i64::from).unwrap_or(-1)`, `has_terrain_target = terrain_target.is_some()`.
  - `force_attack = InputMap::singleton().has_action("force_attack") && Input::singleton().is_action_pressed("force_attack")` (using `StringName::from("force_attack")`; missing InputMap action ⇒ `false`).
  - Fetch configured `DataCatalog` handle (`catalog_handle`: missing → `"data catalog is not configured"`, invalid → `"data catalog has no loaded database"`), sibling `SimRoot`, sibling `SelectionController`; call `SelectionController::resolve_context(sim, catalog, hovered_slot_i64, has_terrain_target, i64::from(local_player), force_attack)`. Empty return ⇒ set `last_error` from `SelectionController.get_last_error()`, return `false`; non-empty ⇒ clear error, return `true` (the resolved `ContextOrderKind` stays in `SelectionController`; no sim order is issued).
- **`CameraScroll`**:
  - Fetch sibling `CameraRig`; read `height = get_height()`, `fov = get_fov_deg()`, `yaw = get_yaw_deg()`; `viewport_height = self.base().get_viewport().map(|vp| f64::from(vp.get_visible_rect().size.y)).filter(|v| v.is_finite() && *v > 0.0).unwrap_or(WORLD_INPUT_DEFAULT_VIEWPORT_HEIGHT)`.
  - Call `drag_delta_to_pan(release_x - press.x, release_y - press.y, height, fov, viewport_height, yaw)`; `None` ⇒ `last_error = "invalid camera drag parameters"`, return `false`. Call `CameraRig::pan(dx_world, dy_world)`; `false` ⇒ set `last_error` from `CameraRig.get_last_error()`, return `false`; success clears error, returns `true`. Camera pan/clamping/pose updating is entirely `CameraRig`'s responsibility.

### 2.2 Candidate collection and terrain target helpers (private to node)

- `collect_projected_candidates(&self) -> Result<Vec<PickCandidate>, String>`:
  1. Require configured valid catalog (`"data catalog is not configured"` / `"data catalog has no loaded database"` when its database is missing) and sibling `SimRoot` (`"missing SimRoot sibling"`).
  2. Under a scoped `sim.bind()`, iterate `world.live_entities()` ascending; for each entity with transform/owner/template_index present collect `(slot, owner, template_index, world_x, world_y, altitude)` converting fixed raw values with `f64::from(raw) / 65536.0` (same conversion as `sample_world_entities`). Drop sim borrow before catalog work.
  3. Under a scoped `catalog.bind()`, look up each template via `object_template_by_index(&db.objects, template_index)` (the 0-based sorted template index used by `SelectionController`). Skip missing templates and templates whose `kind_of` does not contain `"SELECTABLE"`. `mobile = template.locomotor.is_some()`. Drop catalog borrow before any Godot call.
  4. Fetch `../CameraRig/Camera3D` (`"missing Camera3D node"` if absent) and `../MapView` (`"missing MapView sibling"` if absent). For each filtered entity compute ground height with `map_view.bind().height_at_world(world_x, world_y)` (short borrow per call; `0.0` when MapView has no map), world position `Vector3::new(world_x as f32, (ground + altitude) as f32, (-world_y) as f32)`; skip if `camera.is_position_behind(point)`; project with `camera.unproject_position(point)`; push `PickCandidate { entity_slot, screen_x: f64::from(screen.x), screen_y: f64::from(screen.y), owner, mobile }`.
- `terrain_target_at(&self, screen_x: f64, screen_y: f64) -> Result<Option<(f64, f64)>, String>`:
  - Fetch camera (`"missing Camera3D node"`) and MapView (`"missing MapView sibling"`). Read MapView `has_map()`, `get_bounds_width_world()`, `get_bounds_height_world()` under a short bind; if `!has_map()` return `Ok(None)`.
  - Godot ray: `origin = camera.project_ray_origin(Vector2::new(screen_x as f32, screen_y as f32))`, `direction = camera.project_ray_normal(same point)`. Convert to `[f64;3]`. Call `raycast_terrain(origin, direction, WORLD_RAY_MAX_DISTANCE, [0.0, -bounds_height_world], [bounds_width_world, 0.0], |gx, gz| map_view.bind().height_at_world(gx, -gz))`.
  - `Some(hit)` ⇒ `Ok(Some((hit[0], -hit[2])))` (Godot XZ → SAGE XY); `None` ⇒ `Ok(None)`.
- `catalog_handle(&self) -> Result<Gd<DataCatalog>, String>`: invalid/absent configured handle ⇒ `"data catalog is not configured"`; bound database `None` ⇒ `"data catalog has no loaded database"`; otherwise clone handle.
- Missing sibling error strings: `"missing InputController sibling"`, `"missing SelectionController sibling"`, `"missing CameraRig sibling"`, `"missing Camera3D node"`, `"missing SimRoot sibling"`, `"missing MapView sibling"`.
- Clock: use `godot::obj::Singleton` + `Time::singleton().get_ticks_msec()` only in the event handler; no elapsed-time state is hashed or persisted.

---

## 3. Scene integration (`godot/scenes/Main.tscn`)

Add exactly `[node name="WorldInput" type="WorldInput" parent="."]` as a direct child of `Main` after `InputController` and before `CameraRig`; keep `Main`, `SimRoot`, `StatusLabel`, `MapView`, `ViewSync`, `SelectionController`, `InputController`, `CameraRig`, `Camera3D` entries intact. Resulting order: `SelectionController` → `InputController` → `WorldInput` → `CameraRig`.

---

## 4. Headless gate (`Tests/godot_e2e/phase2_world_input.gd`) & driver (`scripts/run_godot_phase2_world_input_gate.py`)

### 4.1 Driver (`scripts/run_godot_phase2_world_input_gate.py`)

Mirror `scripts/run_godot_phase2_input_controller_gate.py` structure/classes/CLI (`--godot`, `--keep-temp`, `Phase2WorldInputGateError`, `native_library_name`, `find_godot`, `_find_error_lines`, `_run_step`, `prepare_project`, `run_gate`, `main`; pure stdlib; temp prefix `lc_phase2_world_input_gate_`; no `--import`; writes `.godot/extension_list.cfg` with exact `"res://LiberatedCommander.gdextension\n"`; error prefix `phase2 world input gate error:`; required marker `PHASE2_WORLD_INPUT_PASS:`; error markers include `"PHASE2_WORLD_INPUT_FAIL:"`). `prepare_project` copies `project.godot`, `LiberatedCommander.gdextension`, `icon.png`, `GODOT_DIR/scenes`, `bin/<native_library_name()>`, fixture `data/`, and copies the gate script to `tests/phase2_world_input.gd`; **no** `shaders/` directory and **no** synthetic model scenes required.

### 4.2 Gate sequence (`phase2_world_input.gd`)

The gate extends `SceneTree` and drives steps from `_process(delta)` returning `false`/`true` exactly like `phase2_input_controller.gd`; it never calls `set_process(`. It loads `Main.tscn`, gets `SimRoot`, `MapView`, `SelectionController`, `InputController`, `WorldInput`, `CameraRig`, `Camera3D`, creates loaded + unloaded `DataCatalog`, loads debug scenario + pauses, loads `dustbowl_valley` into `MapView` and `CameraRig` (`configure_from_catalog` + `set_map_from_catalog`), configures `InputController`, then configures `WorldInput` with the loaded catalog. Helper functions compute screen coordinates from known debug positions using the engine camera (`cam.unproject_position(Vector3(sx, map_view.height_at_world(sx, sy), -sy))`) and drive `WorldInput.handle_input_event` with newly constructed `InputEventMouseButton`s (set `button_index`, `pressed`, `position`, optionally `shift_pressed`). Check order:

1. **Node/method surface:** `WorldInput` exists after `InputController` before `CameraRig`, exposes all 13 methods (`configure_from_catalog`, `is_configured`, `handle_input_event`, `is_pointer_pressed`, `get_press_button`, `set_local_player`, `get_local_player`, `get_last_route`, `get_last_pick_slot`, `has_last_target`, `get_last_target_x`, `get_last_target_y`, `get_last_error`), `is_processing_unhandled_input() == true`. Initial state: `is_configured() == false`, not pressed, press button `""`, local player 0, route `""`, pick `-1`, `has_last_target()==false`, targets `0.0`, error `""`.
2. **Unconfigured/error paths (exact order):** both `InputController` and `WorldInput` start unconfigured. Click at center (Left press/release) ⇒ release returns `false`, `last_route == ""`, `get_last_error() == "input controller is not configured"`. Configure `InputController` with the loaded catalog (leave `WorldInput` unconfigured). Click at center again ⇒ release returns `false`, `last_route == "SelectWorld"`, `get_last_error() == "data catalog is not configured"`, selection unchanged. `WorldInput.configure_from_catalog(unloaded) == false` with error `"data catalog has no loaded database"`, `is_configured() == false`; valid `configure_from_catalog(loaded) == true` clears error. Then test: release without press ⇒ `false`, `"no active pointer press"`; press Left twice ⇒ second `false` `"pointer press already active"` and `is_pointer_pressed()` remains true; release consumes press. Test mismatch: Left press then Right release ⇒ `false`, error `"pointer release button mismatch"`, press remains active, then Left release succeeds/clears (dispatch may select if at entity or clear if empty). Test non-mouse event (`InputEventKey.new()`) returns `false` with error unchanged. `set_local_player(-1) == false` error `"invalid local player"` keeps 0; `set_local_player(1) == true` updates and clears; reset to 0.
3. **Left-click selection:** click slot0 screen ⇒ `handle` release returns true, `last_route == "SelectWorld"`, `last_pick_slot == 0`, `SelectionController.get_selected_slots()` is `[0]`, primary 0, error `""`. Click enemy slot1 ⇒ selected `[1]`, primary 1, `last_pick_slot == 1`. Shift-click slot0 ⇒ `last_pick_slot == 0`, selected `[0,1]`, primary stays 1 (shift event sets `shift_pressed = true` on press and release). Shift-click slot1 ⇒ toggles off 1, selected `[0]`, primary 0. Unshifted click empty terrain screen (world ground point `(700,700)`) ⇒ route `"SelectWorld"`, `last_pick_slot == -1`, selection cleared (`get_selected_count() == 0`, primary `-1`). Select slot0 again then shift-click empty ⇒ selection remains `[0]`.
4. **Box select:** drag-rectangle from `(min screen x - 20, min screen y - 20)` to `(max screen x + 20, max screen y + 20)` covering all 4 entity projections (positions 800/900 etc.): Left press at corner A, release at corner B ⇒ true, `last_route == "BoxSelect"`, selected slots exactly `[0, 2]` (owned mobile only; sorted), primary 0, error `""`. Then click enemy slot1 to select `[1]`, shift-drag the same rectangle ⇒ selected `[0,1,2]`, primary remains 1. Unshifted box over an empty far rectangle (e.g., world ground `(300,300)` to `(350,350)` screen corners) ⇒ `get_selected_count() == 0`.
5. **Context orders:** select slot0 (owner 0). Right-click enemy slot1 screen ⇒ true, `last_route == "ContextOrder"`, `last_pick_slot == 1`, `has_last_target() == true`, target near `(900,800)` within 5 world units, `SelectionController.get_context_kind() == "Attack"`, target slot 1. With `Input.action_press("force_attack")` (action was seeded by `InputController`) right-click enemy slot1 ⇒ `"ForceAttack"`; `Input.action_release("force_attack")`. Right-click ground point `(700,700)` screen ⇒ `last_pick_slot == -1`, `has_last_target() == true`, target `(x,y)` within 5 of `(700,700)`, context `"Move"`. `_sel.set_attack_move_mode(true)`, right-click same ground ⇒ `"AttackMove"`; reset false. Right-click ground with selection cleared ⇒ context `"None"`.
6. **Camera controls:** wheel up event (pressed WHEEL_UP) ⇒ true, `CameraRig.get_height()` decreases by wheel step (`380 -> 370`), error `""`; wheel down ⇒ back to 380. Right press at `(400,400)`, right release `(500,400)` (`+100 px` in X, same Y) ⇒ `last_route == "CameraScroll"`, selection unchanged, camera pivot `x` increases by `2*380*tan(25°)/vp_h*100` where `vp_h = root.get_visible_rect().size.y` (expected 720 ⇒ `49.221...`, tolerance 0.05) and pivot `y` unchanged (tolerance 0.001); error `""`. Wheel events preserve `last_route`/`last_pick_slot`/`last_target`.
7. **Modal routing:** select slot0; `_ic.set_input_mode("Placement")`; left-click at `(300,300)` ⇒ `last_route == "ModalConfirm"`, selection still `[0]`, mode still `"Placement"`. Left-drag `(100,100)` to `(300,300)` ⇒ `last_route == "None"`, selection still `[0]`, mode still `"Placement"`. Right-click anywhere (e.g., `(300,300)`) ⇒ `last_route == "ModalCancel"`, mode `"Normal"`, selection still `[0]`, error `""`.
8. **Cleanup:** `queue_free()` unloaded catalog, loaded catalog, main (guarded with `is_instance_valid`), wait 3 frames; print `PHASE2_WORLD_INPUT_PASS: live pointer intake, picking, selection, context orders, and camera controls verified`; `quit(0)`; return true. Any failed assertion calls `_fail(msg)` setting `_failed=true`, printing `PHASE2_WORLD_INPUT_FAIL: <msg>`, `quit(1)`, returning true.

### 4.3 Python tests (`test_phase2_world_input_gate.py`, 6 tests, pure stdlib, zero skips)

1. `test_find_godot_and_error_lines`: bogus explicit path raises `Phase2WorldInputGateError`; temp file resolves; `native_library_name()` matches `os.name`; `_find_error_lines("ok\nERROR: x\nPHASE2_WORLD_INPUT_FAIL: y\nwarn")` length 2.
2. `test_prepare_project_copies_fixture_data_scenes_and_script`: with patched module globals (fake `GODOT_DIR` temp project with `project.godot`, `.gdextension`, `icon.png`, `scenes/Main.tscn` including `type="WorldInput"`, `bin/<native_library_name()>`; `GATE_SCRIPT_SOURCE`; `FIXTURE_DATA_DIR`), call `prepare_project`; assert copied `data/maps/dustbowl_valley.data`, `scenes/Main.tscn`, `tests/phase2_world_input.gd`, `.godot/extension_list.cfg` exact content, and no `tests/models` requirement; missing library raises.
3. `test_run_step_normalizes_failures_and_timeouts`: mock `subprocess.run` return 0/`ERROR:` raises; clean 0 returns; `TimeoutExpired` raises; `OSError` raises.
4. `test_main_error_path_returns_nonzero_no_traceback`: invalid `--godot` path -> `main(...) == 1`, stderr contains `phase2 world input gate error:`, no `Traceback`.
5. `test_gate_script_contract_and_ci_registration`: assert gate/driver/CI/Main.tscn contracts from §2–§4 (13 method names, `PHASE2_WORLD_INPUT_PASS:`, `PHASE2_WORLD_INPUT_FAIL:`, no `set_process(` in GDScript, no `"--import"` in driver, CI module id + gate step ordering after `run_godot_phase2_input_controller_gate.py`, exact Main.tscn node needles including `[node name="WorldInput" type="WorldInput" parent="."]` and ordering `InputController` < `WorldInput` < `CameraRig`); neither `std::fs` nor `fs::` in `world_input.rs`; SPDX headers in new files.
6. `test_run_gate_marker_rejection_cleanup_and_keep_temp`: patch `prepare_project`/`tempfile.mkdtemp`/`_run_step`: missing marker raises and removes owned temp; marker present returns 0 and removes temp; `keep_temp=True` keeps; command has `--headless`, `--path`, `--script` and not `--import`; `work_root` existing regular file raises.

---

## 5. Required Rust unit tests appended in `world_input.rs` (10 new: `313 -> 323`)

Tests return `Result<(), String>`; no `unwrap`/`expect`; no `std::fs`; use `super::*`; pure helpers only (no Godot runtime needed beyond `InputRouteDecision`/`PointerButton` types already compiled).

1. `pick_prefers_own_over_closer_enemy_and_respects_radius`: own candidate farther than enemy still wins; own outside radius ignored so inside enemy wins; exact boundary distance `radius` accepted; `radius_px == 0.0` exact hit only.
2. `pick_distance_tiebreak_slot_and_invalid_inputs`: closer non-own wins; equal-distance tie picks smaller slot; non-finite candidate skipped; non-finite click/negative/non-finite radius ⇒ `None`; empty candidates ⇒ `None`.
3. `box_select_normalizes_rect_filters_owned_mobile_and_dedupes`: inverted rect normalizes; inclusive edges; includes owned mobile; excludes enemy/immobile/outside; duplicate slot entries deduplicated; ascending sorted output.
4. `box_select_rejects_nonfinite_and_empty`: non-finite rectangle coordinate ⇒ empty; non-finite candidate skipped; zero-area rect includes exact coordinate; empty input ⇒ empty.
5. `drag_delta_to_pan_scale_yaw_and_directions`: clean fov-90 scale fixtures for yaw `0, 90, 180, 270`; zero drag ⇒ `(0,0)`; non-zero x/y combinations match formulas.
6. `drag_delta_to_pan_rejects_nonfinite_and_out_of_range`: non-finite drag/height/fov/viewport/yaw ⇒ `None`; `camera_height <= 0`, `viewport_height <= 0`, `fov <= 0`, `fov >= 180` ⇒ `None`.
7. `raycast_terrain_flat_plane_and_max_distance`: vertical ray hits flat ground at `[0,0,0]`; diagonal `[1,-1,0]` from `[-10,10,0]` hits `[0,0,0]`; `max_distance` shorter than crossing ⇒ `None`; `max_distance` exactly reaching crossing accepted.
8. `raycast_terrain_sloped_surface_and_bounds`: vertical ray on `ground = 0.25*gx` hits `[10,2.5,0]`; out-of-bounds ray ⇒ `None`; ray crossing at bounds edge accepted.
9. `raycast_terrain_rejects_invalid_and_nonfinite_ground`: zero-length/non-finite direction, non-finite origin/max distance/bounds, inverted bounds, `max_distance <= 0`, non-finite ground return ⇒ `None`; below-ground first inside sample returns a hit on sampled surface.
10. `route_decision_from_name_exhaustive_and_unknown`: all nine exact route names map to the matching `InputRouteDecision`; empty, lowercase, `"0"`, `"Bogus"` => `None`.

---

## 6. Machine gate expectations

After implementation and after any review fixes:
1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `py -3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json`
4. `cargo test --workspace` (**>= 323 passed, 0 failed, 0 ignored**; 10 new `lc-gdext` tests; 313 prior unchanged)
5. `cargo test --workspace --release` (**323 passed, 0 failed, 0 ignored**)
6. `py -3 scripts/run_godot_phase2_world_input_gate.py` — PASS (`PHASE2_WORLD_INPUT_PASS:` headless fixture run)
7. `py -3 scripts/ci_phase0.py` — PASS (`CI PHASE 0 PASSED (all self-contained checks green).`; cargo 323/323; `godot_port` Python tests 0 skips including new module; Godot E2E + PCK Phase 1 + camera + map-view + view-sync + selection + input-controller + new world-input gates PASS; note: on this machine the combined Python test step can take several minutes and has a 900 s timeout — measure/confirm the heavy exporter modules finish before judging a timeout as a regression)
8. `git diff --stat` touches only the 7 allowed paths; `crates/lc-sim`/`lc-data`/`lc-math`/`lc-net`/`lc-soak`/`camera_rig.rs`/`map_view.rs`/`view_sync.rs`/`data_catalog.rs`/`selection.rs`/`input_controller.rs` unchanged; `SNAPSHOT_FORMAT_VERSION == 12`; existing tests unchanged; `LICENSE.md` diff empty; no forbidden trademarks.
