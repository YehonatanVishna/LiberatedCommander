# Spec Card `INC-P2-T` — `ViewSync` Entity View Pools, Interpolation & Debug Scenario Bootstrap

- **id:** `INC-P2-T`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat & Debug Playable View)
- **title:** Rust entity-view core (`ViewCatalog`, pooled slot-indexed views, fixed-point→presentation sampling, previous/current pose interpolation, team color, turret/pitch and Walk/Idle animation selection), Godot `ViewSync` Node3D, and a deterministic snapshot-based 4-entity debug scenario bootstrap in `SimRoot`
- **depends_on:** `INC-P1-E` (`GameDatabase`, `ObjectsTable`, `FactionsTable`), `INC-P2-A`–`INC-P2-S` (`World` read-only entity queries, `MotionState`, `TurretState`, map world bootstrap), Phase 0/Phase 2 camera/map-view headless gate conventions
- **non-goals:** **no** `FXDirector`, muzzle flash, health bars, selection rings, shroud visibility culling/ghosts, projectile/explosion visuals, camera/input/selection/orders, terrain/splat/weather/lighting, save/load UI; **no** sim changes (`crates/lc-sim`, `lc-data`, `lc-math`, `lc-net`, `lc-soak` untouched; `SNAPSHOT_FORMAT_VERSION` stays `12`; no `SIM_INVARIANTS.tsv` rows); **no** public simulation spawn mutator (debug entities are built through a validated `WorldSnapshot` reconstruction); **no** Cargo/dependency changes; **no** edits to existing camera/map-view Python drivers, GDScript gates, or existing Python tests.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-gdext/src/view_sync.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; pure view core + Godot `ViewSync` class + debug-world snapshot builder + 10 `#[cfg(test)]` unit tests).
2. `crates/lc-gdext/src/lib.rs` (**EDIT** — add `mod view_sync;`, re-export all public view-sync symbols; add `SimRoot::get_render_alpha`, `SimRoot::load_debug_scenario_from_catalog`, and crate-private read access for `ViewSync` in §4; existing `load_map_from_catalog` / query behavior unchanged).
3. `godot/scenes/Main.tscn` (**EDIT** — add `[node name="ViewSync" type="ViewSync" parent="."]`; keep existing six node entries intact).
4. `Tests/godot_e2e/phase2_view_sync.gd` (**NEW** — SPDX header comment; headless Godot ViewSync/debug-scenario gate).
5. `scripts/run_godot_phase2_view_sync_gate.py` (**NEW** — SPDX header; pure-stdlib, temp-dir-only headless driver mirroring the map-view driver; writes minimal synthetic model `.tscn` fixtures, copies fixture `data/` and `shaders/`, no `--import`).
6. `tools/asset_gen/tests/godot_port/test_phase2_view_sync_gate.py` (**NEW** — SPDX header; pure stdlib, zero skips, temp dirs only, 6 tests).
7. `scripts/ci_phase0.py` (**EDIT** — add `"tools.asset_gen.tests.godot_port.test_phase2_view_sync_gate"` to `GODOT_PORT_TEST_MODULES`; add the new gate step immediately after the existing Phase 2 map-view gate; no other changes).

## NEVER-EDIT / locked files

- `LICENSE.md`, `docs/godot-port/LOCKED_ORACLES.json`, `docs/godot-port/oracles/**`, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this already-committed card), `docs/godot-port/SIM_INVARIANTS.tsv`, `docs/godot-port/BEHAVIOR_PARITY.tsv`.
- `Cargo.toml`, `Cargo.lock`, `crates/lc-data/**`, `crates/lc-math/**`, `crates/lc-net/**`, `crates/lc-sim/**`, `crates/lc-soak/**`, `crates/lc-gdext/Cargo.toml`, `crates/lc-gdext/src/{camera_rig.rs,data_catalog.rs,map_view.rs}`.
- `scripts/run_godot_e2e.py`, `scripts/run_godot_phase1_gate.py`, `scripts/run_godot_phase2_camera_gate.py`, `scripts/run_godot_phase2_map_view_gate.py`, `Tests/godot_e2e/{phase0_sim_root_e2e.gd,phase1_exit_gate.gd,phase2_camera_rig.gd,phase2_map_view.gd}`, `tools/asset_gen/**` except the new Python test file.
- `godot/project.godot`, `godot/LiberatedCommander.gdextension`, `godot/bin/**`, `godot/shaders/**`.

## Hard rules (machine gates enforce)

- **Subagents MUST NOT run `git`, `cargo`, `rustc`, `rustfmt`, `clippy`, or `godot`.** Orchestrator runs all builds/tests/commits serially (Rule 2).
- `lc-gdext` is the presentation boundary: `f64`/`f32` presentation conversions are allowed here; **zero `std::fs`/`fs::`** (`review_guard.py` `NO_STD_FS_BRIDGE`), no `unsafe`, no `todo!()`/`unimplemented!()`, no stubs, no `#[ignore]`, and **no `.unwrap()`/`.expect(`** in new production code or tests. Tests return `Result<(), String>` and use `.map_err(|e| e.to_string())?` / explicit `match`.
- No deleted/weakened assertions; existing tests unchanged; SPDX header on every new file; pure LF; no trailing whitespace; `cargo fmt --all -- --check` clean.
- Borrow discipline (Rule 19): never hold a `Gd<DataCatalog>`/`Gd<SimRoot>`/`Gd<Node3D>` borrow across Godot calls or across mutation of self. Copy owned metadata/samples out of `bind()` first, then drop the borrow before touching nodes or `self`. Never bind two `Gd` aliases to the same Godot object at once.
- Godot node lifetime (Rule 20): check `is_instance_valid()` before touching cached node handles; use `queue_free()` (never immediate `free()` inside callbacks) for nodes removed during reset; pooled nodes remain direct children of `ViewSync` with `visible = false` so they are scene-tree owned (no orphan leaks) and are reused without allocation churn. `ViewSync` owns exactly its `"View_{slot}"` / `"Pool_*"` direct children; never create duplicate active views for one entity slot.
- `ViewSync` reads only read-only sim queries (`World::live_entities`, `entity_transform`, `entity_owner`, `entity_template_index`, `entity_turret`, `entity_motion`). It never mutates `World`, never calls `step_tick`, never loads via `std::fs`, and never owns simulation tick timing.
- Non-tautological tests: expected numeric fixtures in §5 are independent literals (from committed `.data` JSON / fixed-point Q16.16 math), never computed by calling the production helper under test. Negative tests have positive counter-cases. GDScript numeric assertions use negated comparisons (`if not (absf(a - b) <= tol)`) so NaN fails closed.
- `cargo fmt` and `cargo clippy --workspace --all-targets -- -D warnings` must be clean; avoid `as` narrowing casts in production code where `try_from`/`From` applies (presentation `f64::from(i32)`/`f32` casts are fine). Keep helper functions private unless listed in §1/§2 public API.

## Clean-room / spec references

- `PLAN.md` §6.4 (no per-frame node callbacks for entities; pooled `Vec<ViewSlot>` in Rust; interpolation `lerp(prev, curr, alpha)`; borrow discipline; `lc-gdext` owns presentation floats), §9.2 (`ViewSync` pools: template model cache, active view map slot-indexed, inactive pool per template, team color instance shader parameter, `TURRET`/`PITCH` rotation, infantry `Walk`/`Idle`/`Fire`/`Die` clips), §9.3 (camera/input/selection deferred).
- `PORTING.md` §2 rule 6 (`to_godot(x,y,z) = Vector3(x, z, -y)`), §1 (`model_glb`, `weapon_mount` metadata are pure data; sim never inspects scene nodes), §5/§6 conventions.
- `SPEC_FREEZE.md`: Q16.16 `Fixed` raw `65536 = 1.0`; binary `Angle` raw `65536 = 360°`; object model/mount fields in `objects.data`; multiplayer colors in `factions.data` (`ColorGold` etc.); 30 Hz logic tick.
- `docs/godot-port/spec/cards/INC-P2-R.md`/`INC-P2-S.md` (headless fixture gate, `Main.tscn` node needles, `DataCatalog::database`, exact error strings, no-`--import` driver pattern).

---

## 1. Pure view core in `crates/lc-gdext/src/view_sync.rs` (public, re-exported from `lib.rs`)

### 1.1 Constants, error, catalog

```rust
pub const MAX_VIEW_SLOTS: usize = lc_sim::MAX_ENTITY_SLOTS; // 65_536
pub const VIEW_TEAM_COLOR_SHADER_PATH: &str = "res://shaders/team_color.gdshader";
pub const DEBUG_SCENARIO_ENTITY_COUNT: usize = 4;
pub const VIEW_ANIM_IDLE: &str = "Idle";
pub const VIEW_ANIM_WALK: &str = "Walk";

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ViewSyncError {
    InvalidCatalog,
}
```
- `Display` for `ViewSyncError` is exactly `"invalid view sync catalog"`; implement `std::error::Error`.

```rust
#[derive(Clone, Debug, PartialEq)]
pub struct ViewTemplateDef {
    pub template_index: u16,
    pub template_name: String,
    pub model_name: String,
    pub model_glb: String,       // "" for DefaultThingTemplate (no model)
    pub model_path: String,      // "" if no model_glb, else "res://assets/{model_glb}"
    pub has_turret: bool,
    pub turret_pivot: String,    // "" when no turret_pivot
    pub pitch_pivot: String,     // "" when no pitch_pivot
    pub muzzle_names: Vec<String>,
    pub animated: bool,          // object.model starts with "ui_"
    pub scale: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ViewCatalog {
    templates: Vec<ViewTemplateDef>, // private
    team_colors: Vec<[u8; 3]>,       // private
}
```
`ViewCatalog` methods:
- `pub fn from_database(db: &GameDatabase) -> Result<Self, ViewSyncError>`: delegate to `from_tables(&db.objects, &db.factions.multiplayer_colors)`.
- `pub fn from_tables(objects: &ObjectsTable, colors: &[MultiplayerColorDef]) -> Result<Self, ViewSyncError>`:
  - Require `colors.len() >= 1`; copy each `rgb` into `team_colors`; else `Err(InvalidCatalog)`.
  - Iterate `objects.objects.iter()` in `BTreeMap` key order starting at index `0`; template index is the 0-based sorted position including `DefaultThingTemplate`. If index does not fit `u16` -> `Err(InvalidCatalog)`.
  - For each `(name, obj)`: parse `obj.scale` with `parse_plain_decimal_f64`; require `Ok(scale)` with `scale.is_finite() && scale > 0.0`, else `Err(InvalidCatalog)`. `model_glb = obj.model_glb.clone().unwrap_or_default()`; `model_path = if model_glb.is_empty() { String::new() } else { format!("res://assets/{model_glb}") }`. `has_turret = obj.weapon_mount.has_turret`; `turret_pivot = obj.weapon_mount.turret_pivot.clone().unwrap_or_default()`; `pitch_pivot = obj.weapon_mount.pitch_pivot.clone().unwrap_or_default()`; `muzzle_names = obj.weapon_mount.muzzle_pivots.iter().map(|p| p.name.clone()).collect()`; `animated = obj.model.starts_with("ui_")`; `model_name = obj.model.clone()`; `template_name = name.clone()`.
  - Catalog fixture counts for the committed `objects.data`: **92** templates; `DefaultThingTemplate` has `model_glb == ""`/`model_path == ""`. `CoalitionMBT` index **15** (`model_path == "res://assets/models/uv_coa_mbt.glb"`, `has_turret == true`, pivots `"TURRET"`/`"PITCH"`, muzzle `["MUZZLEFX01"]`, `animated == false`, `scale == 1.0`); `SyndicateMBT` index **75**; `CoalitionAssaultTrooper` index **7** (`animated == true`, `has_turret == false`, `model_path == "res://assets/models/ui_coa_inf.glb"`); `SyndicateShockTrooper` index **80**. Team colors from `factions.data`: 8 entries in declared order; owner `0 -> [235,195,52]`, `1 -> [210,55,55]`, `2 -> [56,128,225]`, `8 -> [235,195,52]`, `9 -> [210,55,55]` (modulo wrap).
- `pub fn templates(&self) -> &[ViewTemplateDef]`;
- `pub fn template(&self, template_index: u16) -> Option<&ViewTemplateDef>` (direct index lookup);
- `pub fn template_index_for_name(&self, template_name: &str) -> Option<u16>`;
- `pub fn team_colors(&self) -> &[[u8; 3]]`;
- `pub fn team_color_rgb(&self, owner: u32) -> Option<[u8; 3]>`: `team_colors.get(usize::try_from(owner).ok()? % team_colors.len()).copied()`.

### 1.2 World sampling, poses & interpolation

```rust
#[derive(Clone, Debug, PartialEq)]
pub struct RenderEntitySample {
    pub id: EntityId,
    pub template_index: u16,
    pub owner: u32,
    pub world_x: f64,             // SAGE world X
    pub world_y: f64,             // SAGE world Y
    pub altitude: f64,            // SAGE Z (altitude)
    pub yaw_rad: f64,             // SAGE binary angle -> radians (CCW from +X)
    pub turret_rel_yaw_rad: f64,  // relative to hull, 0 when no turret attached
    pub turret_pitch_rad: f64,    // 0 when no turret attached
    pub speed_raw: i32,           // Q16.16 raw current speed; 0 when no motion attached
}

#[derive(Clone, Debug, PartialEq)]
pub struct ViewPose {
    pub position: [f64; 3],       // Godot (x, z, -y)
    pub yaw_rad: f64,
    pub turret_rel_yaw_rad: f64,
    pub turret_pitch_rad: f64,
}
```
- `pub fn clamp_view_alpha(alpha: f64) -> f64`: if `alpha.is_finite()` then `alpha.clamp(0.0, 1.0)` else `0.0`. (`NaN`/`±inf` -> `0.0`; never panics.)
- `pub fn sage_to_godot(x: f64, y: f64, z: f64) -> [f64; 3]`: exactly `[x, z, -y]` (`PORTING.md` §2.6).
- `pub fn interpolate_angle_rad(from: f64, to: f64, alpha: f64) -> f64`: `a = clamp_view_alpha(alpha)`; shortest signed delta `d = (to - from + PI).rem_euclid(TAU) - PI`; return `from + d * a`. No final normalization (so `0 -> PI/2` midpoint is `PI/4`; `350° -> 10°` midpoint is `TAU`; `10° -> 350°` midpoint is `0`; endpoints alpha 0/1 return exact `from`/`to`). Finite inputs only in fixtures; if a tainted non-finite value appears, arithmetic propagates NaN (never used for sim state).
- `pub fn interpolate_pose(previous: &ViewPose, current: &ViewPose, alpha: f64) -> ViewPose`: sanitize alpha once, linear lerp each `position` component and each angle via `interpolate_angle_rad`.
- `pub fn sample_world_entities(world: &World) -> Vec<RenderEntitySample>`: iterate `world.live_entities()` (already ascending `(slot, generation)`). For each alive id, require `world.entity_transform(id)`, `world.entity_owner(id)`, `world.entity_template_index(id)` (skip defensively if any is `None`). Convert Q16.16 raw to world units as `f64::from(raw) / 65536.0`, altitude likewise; yaw raw → radians as `f64::from(raw) * (TAU / 65536.0)`. If `world.entity_turret(id)` is `Some(t)`: `turret_rel_yaw_rad` from `f64::from(t.yaw().to_raw()) * (TAU / 65536.0)` and `turret_pitch_rad` from `f64::from(t.pitch_raw()) * (TAU / 65536.0)`; else both `0.0`. `speed_raw = world.entity_motion(id).map(|m| m.current_speed().to_raw()).unwrap_or(0)`.
- `pub fn view_animation_for_speed(speed_raw: i32) -> &'static str`: `"Walk"` if `speed_raw > 0` else `"Idle"`.

### 1.3 Slot-indexed `ViewSyncCore` interpolation state

```rust
#[derive(Clone, Debug, PartialEq)]
pub struct ViewSlotState {
    pub id: EntityId,
    pub template_index: u16,
    pub owner: u32,
    pub speed_raw: i32,
    pub previous: ViewPose,
    pub current: ViewPose,
}
impl ViewSlotState {
    pub fn interpolated_pose(&self, alpha: f64) -> ViewPose;
    pub fn animation_name(&self) -> &'static str; // view_animation_for_speed(self.speed_raw)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ViewSyncDelta {
    pub added: Vec<EntityId>,
    pub removed: Vec<EntityId>,
    pub retemplated: Vec<EntityId>,
    pub recolored: Vec<EntityId>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewSyncCore {
    slots: Vec<Option<ViewSlotState>>, // private, indexed by EntityId.slot()
}
```
`ViewSyncCore` methods:
- `pub fn new() -> Self`; `pub fn slot_count(&self) -> usize`; `pub fn slot(&self, slot: u32) -> Option<&ViewSlotState>`; `pub fn active_count(&self) -> usize`; `pub fn clear(&mut self)`.
- `pub fn sync_samples(&mut self, samples: &[RenderEntitySample]) -> ViewSyncDelta`:
  - Build an incoming slot table of size `max(current slots.len(), max valid sample slot + 1)`; samples with `slot >= MAX_VIEW_SLOTS` are ignored defensively (never allocate beyond `MAX_VIEW_SLOTS`). A pose is built from a sample via `sage_to_godot(sample.world_x, sample.world_y, sample.altitude)`, `sample.yaw_rad`, `sample.turret_rel_yaw_rad`, `sample.turret_pitch_rad`.
  - Reconcile every slot index in ascending order (deterministic output vectors):
    - old `None`, new `None`: stay `None`.
    - old `None`, new `Some(sample)`: `added.push(sample.id)`; slot = new state with `previous == current == sample pose`.
    - old `Some(old)`, new `None`: `removed.push(old.id)`; slot = `None`.
    - old `Some(old)`, new `Some(sample)` with `old.id != sample.id` (generation reuse): `removed.push(old.id)`, `added.push(sample.id)`; slot = new state with `previous == current == new pose` (old pose never interpolates into a different entity).
    - same id, `old.template_index != sample.template_index`: `retemplated.push(sample.id)`; replace slot with new state (`previous == current == new pose`, new owner/template/speed). Do **not** also push `recolored` for this entity.
    - same id and template: if `old.owner != sample.owner`, `recolored.push(sample.id)`. If new pose differs (`!=`) from `old.current`, set `old.previous = old.current` then `old.current = new_pose`; if equal leave `previous` unchanged (no interpolation drift on static/idle syncs). Always refresh `owner` and `speed_raw`.
  - Keep slot vector length at the reconciled length (do not shrink trailing `None` slots; subsequent syncs can grow it as needed). `active_count()` counts `Some`.
  - `interpolated_pose(alpha)` uses `interpolate_pose(&self.previous, &self.current, alpha)`.
- `clear()` resets `slots` to empty vector.

---

## 2. Godot `ViewSync` class in `view_sync.rs`

```rust
#[derive(GodotClass)]
#[class(base=Node3D)]
pub struct ViewSync {
    core: ViewSyncCore,
    catalog: Option<ViewCatalog>,
    team_shader: Option<Gd<Shader>>,
    scene_overrides: BTreeMap<u16, Gd<PackedScene>>,
    loaded_scenes: BTreeMap<u16, Gd<PackedScene>>,
    views: Vec<Option<ViewInstance>>,        // indexed by entity slot
    pools: BTreeMap<u16, Vec<ViewInstance>>, // template_index -> hidden direct children
    last_error: String,
    base: Base<Node3D>,
}
```
`ViewInstance` (private, not necessarily `Debug`) holds: `template_index: u16`, `root: Gd<Node3D>` (direct child of `ViewSync`, renamed `"View_{slot}"` when active / `"Pool_{template_index}_{n}"` when pooled, `visible` toggled), `model_root: Gd<Node3D>` (the instantiated scene root, same as `root`), optional `turret: Gd<Node3D>`, optional `pitch: Gd<Node3D>`, `muzzle_nodes: Vec<Gd<Node3D>>`, optional `anim_player: Gd<AnimationPlayer>`, `team_meshes: Vec<Gd<MeshInstance3D>>`, `current_animation: String`, and `pool_name: String` or equivalent unique pooled name. `INode3D::init` initializes empty/default state (`last_error = String::new()`).

### 2.1 Configuration & model registration

- `#[func] pub fn configure_from_catalog(&mut self, catalog: Gd<DataCatalog>) -> bool`:
  - Scoped borrow of `catalog.bind().database()`: `None` -> `last_error = "data catalog has no loaded database"`, return `false` (state unchanged). Build `ViewCatalog::from_database(db)`; `Err(_)` -> `last_error = "invalid view sync catalog"`, return `false` (state unchanged).
  - Load team shader via `godot::tools::try_load::<Shader>(VIEW_TEAM_COLOR_SHADER_PATH)`: `Err(_)` -> `last_error = "team color shader not found"`, return `false` (state unchanged). Do not hold the catalog borrow while loading or mutating self.
  - On success: release all existing active/pooled nodes (`clear_views`: for every valid root call `queue_free()`, clear `views`/`pools`/`core`, drop scene overrides/loaded scenes), set `catalog = Some(view_catalog)`, `team_shader = Some(shader)`, clear `last_error`, return `true`. Reconfiguring is atomic on failure and resets views on success.
- `#[func] pub fn register_model_scene(&mut self, template_name: GString, scene: Gd<PackedScene>) -> bool`:
  - If catalog is `None`: `last_error = "view sync catalog is not configured"`, `false`.
  - Look up template by `template_name.to_string()`; missing -> `last_error = format!("view template not found: {name}")`, `false`.
  - On success store `scene_overrides.insert(template_index, scene)` (replaces any prior override), clear `last_error`, `true`. No node instantiation here.
- Model scene resolution for a template: `scene_overrides.get(template_index).cloned()`; else `loaded_scenes.get(template_index).cloned()`; else require non-empty `template.model_path` and `try_load::<PackedScene>(&template.model_path)`; cache on success; on failure return error string `format!("failed to load model scene: {}", template.model_path)` (and `last_error` set by caller). `try_load` failure must not print/abort.
- Instantiating a scene: `scene.instantiate()` returns `Option<Gd<Node>>`; `None` -> error `format!("failed to instantiate model scene: {}", template.template_name)`. The instantiated root must cast to `Node3D`, else error `format!("model scene root is not Node3D: {}", template.template_name)`. Set root name/visibility; `add_child` to `ViewSync` (base). All failure paths after instantiation must `queue_free()` the new root before returning (never immediate `free()`). Find children recursively:
  - If template `has_turret`: `find_child(template.turret_pivot, true, false)` and `find_child(template.pitch_pivot, true, false)` must both cast to `Node3D`; missing -> error `format!("model missing turret node: {}", template.template_name)` with `queue_free()` on the new root before returning failure. Store both; turret/pitch nodes may be `Node3D` or any subclass (`MeshInstance3D` included).
  - For every `muzzle_names` entry, `find_child`; store valid `Node3D` handles (missing muzzle nodes are non-fatal and skipped in this increment; no muzzle flash behavior yet).
  - If template `animated`: find `"AnimationPlayer"` recursively; cast to `AnimationPlayer`; missing -> error `format!("model missing AnimationPlayer: {}", template.template_name)` with `queue_free()` on the new root. Store player; on creation check `has_animation` for `Idle`/`Walk` and start `"Idle"` if present (`current_animation = "Idle"` after calling `play("Idle")`, else empty string). Other clips are not played in this increment.
  - Team color: find all `MeshInstance3D` descendants of root recursively (`find_children` or equivalent). For each `MeshInstance3D`, read its `mesh` resource (`get_mesh()`); if absent, skip it (non-fatal, `team_meshes` may be empty). With the `Mesh` resource, loop `surface in 0..mesh.get_surface_count()`, read `mesh.surface_get_material(surface)`; if its `resource_name()` starts with `"HOUSECOLOR_"`, create one `ShaderMaterial` for this `ViewInstance` (a fresh `ShaderMaterial::new_gd()` with `set_shader(team_shader)` is sufficient), call the **MeshInstance3D** `set_surface_override_material(surface, &mat)` and collect the mesh instance handle once in `team_meshes`. Team color application sets the **MeshInstance3D** `set_instance_shader_parameter("team_color", &Color)` for every collected mesh instance (same `Color` for all meshes of the instance). If a template has no HOUSECOLOR surface, `team_meshes` may be empty (no error).
- `fn set_team_color(&self, instance: &ViewInstance, owner: u32)`: look up `catalog.team_color_rgb(owner)` and set `Color::from_rgb(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)` on every `team_meshes` entry. Clear `last_error` on successful sync.

### 2.2 Per-frame sync, pooling, transforms & animations

- `#[func] pub fn sync_from_sim(&mut self, sim: Gd<SimRoot>) -> bool`:
  - Preconditions: catalog configured (else `last_error = "view sync catalog is not configured"`, false). Read from `sim.bind()` in a scoped block: `samples = sample_world_entities(sim_ref.world())` and `alpha = sim_ref.get_render_alpha()`; drop borrow before any Godot call or self mutation.
  - Preflight before mutating core/views/nodes: every sample's `template_index` must exist in `catalog.templates`; and for every added or retemplated slot (compare against current `core.slot(slot)`), the required model scene must resolve (`scene_overrides` or cached or `try_load`). On any failure set `last_error` (exact messages above / `format!("unknown entity template index: {idx}")`) and return `false` with core/views/nodes/pools unchanged. Successful `try_load` cache insert is allowed before failure of a later preflight item (cache is not visible state), but no node/core mutation happens until all preflight checks pass.
  - `let delta = self.core.sync_samples(&samples);` then apply:
    - For every id in `delta.removed`: take slot `id.slot()`, if present and valid root, hide it, rename to unique pooled name (`Pool_{template_index}_{counter}`), clear animation/current_animation, push into `pools[template_index]`; set `views[slot] = None`. If root invalid, just drop slot.
    - Resize `views` to `core.slot_count()` with `None`. For every slot where `core.slot(slot)` is `Some(state)` and `views[slot]` is `None` OR its `template_index != state.template_index` OR its cached id differs (retemplate/reuse): release old instance into pool if different template, acquire pooled instance for `state.template_index` (pop from `pools[template_index]`) or instantiate a new one; rename root `"View_{slot}"`, `set_visible(true)`, store `views[slot] = Some(instance)`. Newly acquired/reused instances must clear `current_animation` to force animation re-evaluation on the next application step (or set from scratch). Acquiring for added/re-templated slots must never fail after preflight.
    - For every active slot when `core.slot(slot)` is `Some(state)`: compute `pose = state.interpolated_pose(alpha)`. Apply to root: `set_position(Vector3::new(pose.position[0] as f32, pose.position[1] as f32, pose.position[2] as f32))`, `set_rotation(Vector3::new(0.0, pose.yaw_rad as f32, 0.0))` (temporary zero `Euler` with only Y yaw; model root has no base rotation in exported assets). Apply turret: `turret.set_rotation(Vector3::new(0.0, pose.turret_rel_yaw_rad as f32, 0.0))`; pitch: `pitch.set_rotation(Vector3::new(0.0, 0.0, pose.turret_pitch_rad as f32))` (positive pitch raises the +X barrel toward +Y; pitch is relative to PITCH local axes). Apply team color when instance was just acquired or `delta.recolored` contains `state.id`. Apply animation when template `animated` and `anim_player` valid: `wanted = state.animation_name()`; if `wanted != current_animation` and `has_animation(wanted)` call `play(wanted)` and update `current_animation = wanted`; never call `play` every frame for an unchanged animation.
    - Release trailing/released view slots not present in core? Core never shrinks trailing `None` but removing entities pushes `removed` so handled. If `views.len() > core.slot_count()`, truncate safely (should not happen).
  - Clear `last_error` and return `true` after successful application. `INode3D::process(&mut self, _delta: f32)` auto-syncs when catalog is configured: look up sibling `"../SimRoot"` via `try_get_node_as::<SimRoot>`; if valid call `sync_from_sim(sim)` and ignore bool (errors surface through `last_error`/getter; never panic). If no catalog, `_process` is a no-op. No `set_process` required.
- Read-only `#[func]` getters: `has_catalog(&self) -> bool`; `get_last_error(&self) -> GString`; `get_active_view_count(&self) -> i64`; `get_pooled_view_count(&self) -> i64`; `get_entity_slot_active(&self, entity_slot: i64) -> bool` (valid conversion to `usize` and `views[slot].is_some()`; invalid/negative -> false); `get_entity_slot_owner(&self, entity_slot: i64) -> i64` (0 when absent; via `core.slot(slot).map(|s| i64::from(s.owner)).unwrap_or(0)`).

---

## 3. Debug world snapshot builder in `view_sync.rs`

```rust
pub fn build_debug_world(base_world: &World, objects: &ObjectsTable) -> Result<World, String>;
```
- Preconditions: `base_world.alive_entity_count() == 0`, else `Err("debug base world is not empty".to_string())`. Take `let mut snap = base_world.to_snapshot();` and never mutate `base_world`.
- Debug entities are appended to the arena in slots `0..4`, generation `1`, alive `true`; `snap.entities.free_list` stays empty; all existing world state (seed/tick/rng/treasuries/map shroud/path_grid/pathfinder) is preserved from `base_world`. Every per-slot snapshot column (`components`, `motions`, `physics`, `weapons`, `turrets`, `brains`, `lifecycles`, `vision`) is sized to exactly 4 slots with `None` except the specific entries below; `projectiles`, `debris`, `last_tick_death_events` are unchanged empty. Build `snap.partition` from `PartitionGrid::new()` inserting each entity at its raw position via `insert(id, position).map_err(|e| format!("debug partition insert failed: {e}"))?` (validated `partition_cell_of`) — never hand-edit cells.
- Resolve every template index by 0-based sorted `BTreeMap` position (`objects.objects.keys().position(|k| k == name)`); missing -> `Err(format!("debug template not found: {name}"))`; index overflow -> `Err(format!("debug template index overflow: {name}"))`.
- Health/armor from object template: parse `max_health` and `initial_health` with an exact strict grammar: non-empty ASCII digits only, no leading zero for multi-digit values (i.e. `"0"` is allowed syntactically but fails the `> 0` check; `"05"` is invalid), no `+`/`-`, no whitespace, no exponent, no decimal point; parse with `i32::from_str` and require `value > 0`. Any overflow or other form returns `Err(format!("debug template health invalid: {name}"))`. Valid example `"480"` -> `Fixed::from_int(480)` raw `31_457_280`. Armor: map `obj.armor.as_ref()` name via `lc_sim::ArmorId::ALL` (`a.as_str() == id.as_str()`), `None` -> `ArmorDefault`; if `Some(name)` has no matching `ArmorId` -> `Err(format!("debug template armor invalid: {name}"))`. Build `DamageableState::new(max_hp, initial_hp, armor_id)` and convert to snapshot; any combat error -> `Err(format!("debug template health invalid: {name}"))`.
- Exact fixture specs (positions/altitudes/yaws are raw Q16.16/u16, i.e. `Fixed::from_int(x).to_raw()` / literal raw angle):
  | slot | template (index) | owner | pos SAGE (x,y), alt | yaw raw | health (max=initial) | armor | optional state |
  |---|---|---|---|---|---|---|---|
  | 0 | `CoalitionMBT` (15) | 0 | (800,800), 0 | 0 | 480 (`31_457_280`) | `ArmorVehicleMedium` | none |
  | 1 | `SyndicateMBT` (75) | 1 | (900,800), 0 | 16384 (90°) | 460 (`30_146_560`) | `ArmorVehicleMedium` | turret snapshot below |
  | 2 | `CoalitionAssaultTrooper` (7) | 0 | (850,900), 0 | 0 | 120 (`7_864_320`) | `ArmorInfantry` | motion snapshot below |
  | 3 | `SyndicateShockTrooper` (80) | 1 | (950,900), 0 | 32768 (180°) | 110 (`7_208_960`) | `ArmorInfantry` | none |
- Slot 1 turret snapshot: `owner_generation: 1`, config equal to `lc_sim::TurretConfig::default()` (`turn_rate_raw: 1092`, `pitch_rate_raw: 546`, `allows_pitch: true`, `natural_yaw: 0`, `natural_pitch_raw: 0`, `min_pitch_raw: 0`, `max_pitch_raw: 16384`, `recenter_delay_ticks: 60`, `align_tolerance_raw: 365`), `yaw: 8192` (45° relative), `pitch_raw: 4096` (22.5°), `mode: TurretMode::Holding.code()` (2), `target: None`, `hold_ticks: 60`, `aligned: false`. This satisfies `TurretState::from_parts` Holding invariants (non-natural yaw/pitch, `1 <= hold_ticks <= recenter_delay_ticks`).
- Slot 2 motion snapshot: `owner_generation: 1`, `locomotor_code: LocomotorKind::Infantry.code()` (3), `current_speed: Fixed::from_int(1).to_raw()` (`65_536`), one waypoint `{ x: 950 << 16 = 62_259_200, y: 900 << 16 = 58_982_400 }`. This satisfies `MotionState::with_speed` bounds and drives forward movement on `step_tick`.
- Build `World::from_snapshot(&snap).map_err(|e| e.to_string())?` and return it. Exact raw position fixtures: `(800,800) = (52_428_800, 52_428_800)`, `(900,800) = (58_982_400, 52_428_800)`, `(850,900) = (55_705_600, 58_982_400)`, `(950,900) = (62_259_200, 58_982_400)`. Partition cells: slot0 `(20,20)`, slot1 `(22,20)`, slot2 `(21,22)`, slot3 `(23,22)`.

---

## 4. `SimRoot` additions in `crates/lc-gdext/src/lib.rs`

- Keep existing fields/constants/methods unchanged (`DEFAULT_WORLD_SEED = 0x4C43_2026_0000_0001`, `DEFAULT_STARTING_CREDITS = 10_000`, `load_map_from_catalog` error strings/semantics). Add:
  - `pub(crate) fn world(&self) -> &World` returning `&self.world`.
  - `#[func] pub fn get_render_alpha(&self) -> f64`: `clamp_view_alpha(self.accumulator / TICK_SECONDS)` (always finite `[0.0, 1.0]`; paused does not zero a frozen accumulator).
  - `#[func] pub fn load_debug_scenario_from_catalog(&mut self, catalog: Gd<DataCatalog>, map_id: GString) -> bool`:
    - Under a scoped `catalog.bind()` borrow, resolve database/map/player count exactly like `load_map_from_catalog` (`"data catalog has no loaded database"`, `"map not found"`, `"invalid map player count"` on failure, leaving state unchanged). Build `World::from_map(DEFAULT_WORLD_SEED, players, DEFAULT_STARTING_CREDITS, &map)`; map error -> `self.last_error = format!("failed to load map world: {err}")`, false. Then `build_debug_world(&base, &db.objects)`; map error -> `self.last_error = format!("failed to build debug scenario: {err}")`, false, state unchanged. Drop catalog borrow before mutating self.
    - On success replace `self.world` with the debug world, set `accumulator = 0.0`, `paused = false`, `initialized_once = true`, clear `last_error`, call `publish_status()`, return true. Debug world starts at `tick == 0`, `alive_entity_count() == 4`, player treasuries from map, map shroud/path_grid preserved.
- Re-export from `lib.rs`: `ViewSync`, `ViewSyncCore`, `ViewSyncDelta`, `ViewSyncError`, `ViewCatalog`, `ViewTemplateDef`, `ViewSlotState`, `ViewPose`, `RenderEntitySample`, `build_debug_world`, `sample_world_entities`, `sage_to_godot`, `interpolate_angle_rad`, `interpolate_pose`, `view_animation_for_speed`, `clamp_view_alpha`, `MAX_VIEW_SLOTS`, `VIEW_TEAM_COLOR_SHADER_PATH`, `DEBUG_SCENARIO_ENTITY_COUNT`, `VIEW_ANIM_IDLE`, `VIEW_ANIM_WALK`.

---

## 5. Scene integration & headless gate

### 5.1 `Main.tscn`

Add exactly `[node name="ViewSync" type="ViewSync" parent="."]` as a direct child of `Main` (place after `MapView` and before `CameraRig`; keep `Main`, `SimRoot`, `StatusLabel`, `MapView`, `CameraRig`, `Camera3D` unchanged).

### 5.2 Gate driver (`scripts/run_godot_phase2_view_sync_gate.py`)

Mirror `scripts/run_godot_phase2_map_view_gate.py` structure/classes/CLI (`--godot`, `--keep-temp`, `Phase2ViewSyncGateError`, `native_library_name`, `find_godot`, `_find_error_lines`, `_run_step`, `prepare_project`, `run_gate`, `main`; pure stdlib; temp prefix `lc_phase2_view_sync_gate_`; no `--import`; writes `.godot/extension_list.cfg` with exact `"res://LiberatedCommander.gdextension\n"`; error prefix `phase2 view sync gate error:`; required marker `PHASE2_VIEW_SYNC_PASS:`; error markers include `"PHASE2_VIEW_SYNC_FAIL:"`). Differences:
- `prepare_project` copies `project.godot`, `LiberatedCommander.gdextension`, `icon.png`, `GODOT_DIR/scenes`, `GODOT_DIR/shaders` (including `shaders/team_color.gdshader`), `bin/<native_library_name()>`, fixture `data/`, and copies the gate script to `tests/phase2_view_sync.gd`.
- `prepare_project` also writes four minimal Godot text scenes under `project_dir/tests/models/`: `CoalitionMBT.tscn`, `SyndicateMBT.tscn` (turreted, non-animated) and `CoalitionAssaultTrooper.tscn`, `SyndicateShockTrooper.tscn` (animated, non-turreted). Each scene must load with `load("res://tests/models/<name>.tscn")` as a `PackedScene` and instantiate as a `Node3D` root with: a direct child `MeshInstance3D` named `Body` whose mesh has a material with `resource_name = "HOUSECOLOR_Test"`; turreted scenes also have child `Node3D` `TURRET` containing child `Node3D` `PITCH` containing child `Node3D` `MUZZLEFX01`; animated scenes also have a direct child `AnimationPlayer` with animations named `Idle`, `Walk`, `Fire`, `Die`, each length `> 0`. (Use minimal valid `.tscn` text with `[gd_scene format=3]`, `sub_resource` BoxMesh/StandardMaterial3D/Animation/AnimationLibrary as needed; scenes need no imported assets.)
- Gate sequence:
  1. `_initialize`: load `res://scenes/Main.tscn`, instantiate/add; verify `SimRoot`, `StatusLabel`, `MapView`, `CameraRig`, `Camera3D`, and `ViewSync` exist (ViewSync not null). Assert `ViewSync` exposes methods `configure_from_catalog`, `register_model_scene`, `sync_from_sim`, `has_catalog`, `get_last_error`, `get_active_view_count`, `get_pooled_view_count`, `get_entity_slot_active`, `get_entity_slot_owner`; `SimRoot` exposes `load_debug_scenario_from_catalog`, `get_render_alpha` plus existing methods. Create `DataCatalog` via `ClassDB.instantiate("DataCatalog")`, add to root, `load_data("res://data") == true`. Initially `view.has_catalog() == false`, active/pooled counts 0, `get_last_error() == ""`; `sim.get_alive_entity_count() == 0`. Set `_step = 1`.
  2. Frame 1 (`_step == 1`): call `view.sync_from_sim(sim)` before configure -> false, nonempty `get_last_error()`, active 0. Debug scenario load checks:
     - `sim.load_debug_scenario_from_catalog(unloaded_catalog, "dustbowl_valley") == false`, error nonempty; `sim.load_debug_scenario_from_catalog(catalog, "missing_map") == false`, error nonempty; tick/hash/alive unchanged.
     - `sim.load_debug_scenario_from_catalog(catalog, "dustbowl_valley") == true`, error empty, `sim.get_tick() == 0`, `sim.get_alive_entity_count() == 4`, hash length 16; immediately `sim.set_paused(true)`, `get_render_alpha()` in `[0.0,1.0]`; call `view.configure_from_catalog(unloaded_catalog) == false`, error nonempty, still `has_catalog() == false`; call `view.configure_from_catalog(catalog) == true`, error empty, `has_catalog() == true`.
     - Register synthetic scenes: load four `res://tests/models/<name>.tscn` PackedScenes and `view.register_model_scene("<name>", scene) == true`; `view.register_model_scene("NoSuchTemplate", scene) == false`, error nonempty.
     - `view.sync_from_sim(sim) == true`, error empty, active 4, pooled 0. Direct children `View_0..View_3` exist as visible `Node3D`s; no duplicate names.
     - Transforms (tolerance `0.001`): `View_0.position ≈ (800,0,-800)`, rotation.y ≈ 0; `View_1.position ≈ (900,0,-800)`, rotation.y ≈ `deg_to_rad(90)`; child `View_1/TURRET` rotation.y ≈ `deg_to_rad(45)`; child `View_1/TURRET/PITCH` rotation.z ≈ `deg_to_rad(22.5)`; `View_2.position ≈ (850,0,-900)`, rotation.y ≈ 0; `View_3.position ≈ (950,0,-900)`, rotation.y ≈ `PI` (assert with abs difference <= 0.001).
     - Team colors: `View_0/Body` surface 0 override material is `ShaderMaterial` whose shader equals loaded/res shader `res://shaders/team_color.gdshader`; `View_0/Body.get_instance_shader_parameter("team_color")` is `Color` equal within `0.001` to `Color(235/255, 195/255, 52/255)`; `View_1/Body` color equal to `Color(210/255,55/255,55/255)`.
     - Animation: `View_2` `AnimationPlayer` exists and `current_animation == "Walk"` (slot 2 motion speed 1.0 > 0); `View_3` `AnimationPlayer.current_animation == "Idle"`.
     - Repeated sync with unchanged paused sim returns true, active 4, pooled 0, positions unchanged (`View_0.position` identical), child count stable (no duplicate View_* nodes).
     - Unpause: `sim.set_paused(false)`; wait/step frames with `OS.delay_msec(35)` for ~8 `_process` frames; `sim.set_paused(true)`; `sim.get_tick() > 0`; record `View_2` position.x before sync? Before unpause it was 850.0. Call `view.sync_from_sim(sim) == true`; assert `View_2.position.x > 850.0` and `absf(View_2.position.z - (-900.0)) <= 0.05` (moving +X on this segment), and `View_2` anim still `"Walk"`. `View_0.position` stays `(800,0,-800)` (static entity). Set `_step = 2`.
  3. Frame(s) `_step == 2` (pool release/reuse): record `View_0` and `View_1` `get_instance_id()`. Call `sim.load_map_from_catalog(catalog, "dustbowl_valley") == true` (empty map world, tick 0, alive 0); immediately `sim.set_paused(true)`. `view.sync_from_sim(sim) == true`; active 0, pooled 4, `View_0` node absent/not visible. Call `sim.load_debug_scenario_from_catalog(catalog, "dustbowl_valley") == true`; immediately `sim.set_paused(true)`. `view.sync_from_sim(sim) == true`; active 4, pooled 0; `View_0` and `View_1` visible again with same `get_instance_id()` values as recorded (pool reuse, no new instance needed) and same transforms/colors/turret/animation as initial. Set `_step = 3`.
  4. Frame `_step == 3`: cleanup: `queue_free()` unloaded catalog, catalog, main (guarded with `is_instance_valid`), wait 3 frames; print `PHASE2_VIEW_SYNC_PASS: 4 pooled entity views, interpolation transforms, team colors, turret/pitch, animation, and debug bootstrap verified`; `quit(0)`; return true. Any failed assertion calls `_fail(msg)` setting `_failed=true`, printing `PHASE2_VIEW_SYNC_FAIL: <msg>`, `quit(1)`, returning true.

### 5.3 Python tests (`test_phase2_view_sync_gate.py`, 6 tests, pure stdlib, zero skips)

1. `test_find_godot_and_error_lines`: bogus explicit path raises `Phase2ViewSyncGateError`; temp file resolves; `native_library_name()` matches `os.name`; `_find_error_lines("ok\nERROR: x\nPHASE2_VIEW_SYNC_FAIL: y\nwarn")` length 2.
2. `test_prepare_project_copies_fixture_data_shaders_models_and_script`: with patched module globals (`GODOT_DIR` fake temp project with `project.godot`, `.gdextension`, `icon.png`, `scenes/Main.tscn` including `type="ViewSync"`, `shaders/team_color.gdshader`, `bin/<native_library_name()>`; `GATE_SCRIPT_SOURCE`; `FIXTURE_DATA_DIR`), call `prepare_project`; assert copied `data/maps/dustbowl_valley.data`, `shaders/team_color.gdshader`, `tests/phase2_view_sync.gd`, `.godot/extension_list.cfg` exact content, and all four synthetic `.tscn` files exist under `tests/models/` containing `HOUSECOLOR_Test`; missing library raises.
3. `test_run_step_normalizes_failures_and_timeouts`: mock `subprocess.run` return 0/`ERROR:` raises; clean 0 returns; `TimeoutExpired` raises; `OSError` raises.
4. `test_main_error_path_returns_nonzero_no_traceback`: invalid `--godot` path -> `main(...) == 1`, stderr contains `phase2 view sync gate error:`, no `Traceback`.
5. `test_gate_script_contract_and_ci_registration`: assert gate/driver/CI/Main.tscn contracts from §5 (`ViewSync` method names, `register_model_scene`, `sync_from_sim`, `load_debug_scenario_from_catalog`, `PHASE2_VIEW_SYNC_PASS:`, four model names, `team_color.gdshader`, no `set_process(` in GDScript, no `"--import"` in driver, CI module id + gate step ordering after `run_godot_phase2_map_view_gate.py`, exact Main.tscn node needles including `[node name="ViewSync" type="ViewSync" parent="."]`); no `std::fs` in `view_sync.rs`; SPDX headers in new files.
6. `test_run_gate_marker_rejection_cleanup_and_keep_temp`: patch `prepare_project`/`tempfile.mkdtemp`/`_run_step`: missing marker raises and removes owned temp; marker present returns 0 and removes temp; `keep_temp=True` keeps; command has `--headless`, `--path`, `--script` and not `--import`; `work_root` existing regular file raises.

---

## 6. Required Rust unit tests appended in `crates/lc-gdext/src/view_sync.rs` (10 new: `283 -> 293`)

Use `include_bytes!("../../lc-data/tests/fixtures/data/objects.data")`, `factions.data`, and `maps/dustbowl_valley.data` (no `std::fs`). Parse with `serde_json::from_slice`; tests return `Result<(), String>`; no `unwrap`/`expect`; use `super::*`; helper `assert_close(actual, expected, tol, label) -> Result<(), String>` and helper parsing dustbowl/object tables. Test names/coverage:
1. `view_catalog_from_fixture_tables_maps_templates_and_team_colors`: 92 templates, DefaultThingTemplate empty path, exact indices/models/pivots/muzzle/scale/animated flags for the four debug templates, 8 colors with owner mapping `0,1,2,8,9` exact; `template_index_for_name`.
2. `view_catalog_rejects_invalid_scale_and_missing_colors`: cloned objects with `CoalitionMBT.scale` set `"0"`, `"-1"`, `"1e2"` (scale parser rejects exponent), `"abc"` all `Err(InvalidCatalog)`; empty colors `Err(InvalidCatalog)`; unmodified tables Ok; Display exact.
3. `debug_world_builds_expected_four_entities_and_columns`: base `World::from_map(0x4C43_2026_0000_0001, 2, 10_000, &dustbowl)?` (verify `alive_entity_count == 0`), `build_debug_world(&base, &objects)?`; assert live ids `0:1..3:1`; exact template indices, owners, transform raw positions/alt/yaw, health raw max/current and armor, turret slot 1 fields, motion slot 2 fields, partition cells `(20,20),(22,20),(21,22),(23,22)`, shroud/path_grid preservation via snapshot equality with base, `World::from_snapshot(&world.to_snapshot())` hash equality.
4. `debug_world_rejects_bad_inputs_and_leaves_base_unchanged`: base snapshot/hash before/after successful build equal; non-empty base (`build_debug_world(&debug_world, &objects)`) Err contains `"debug base world is not empty"`; cloned objects missing `CoalitionMBT` Err `"debug template not found: CoalitionMBT"`; `max_health` `"0"`, `"abc"`, `"-5"`, `"+5"` Err; `initial_health` `"abc"` Err; `armor` `"NoSuchArmor"` Err; positive unmodified Ok.
5. `sample_world_entities_converts_fixed_transforms_turrets_and_speed`: build debug world; `sample_world_entities` yields 4 ascending; assert exact `id/template/owner/world_x/world_y/altitude`; slot0 yaw 0/turret 0/speed 0; slot1 yaw `PI/2`, turret `PI/4`, pitch `PI/8`, speed 0; slot2 speed `65_536`, turret 0; slot3 yaw `PI`; `sage_to_godot(800.0, 800.0, 25.0) == [800.0,25.0,-800.0]`.
6. `view_sync_core_tracks_added_removed_recolor_and_retemplate`: sync 4 samples -> delta add 4 (ordered 0..3), active 4, slot0 pose `[800,0,-800]`, `previous == current`; sync same -> delta default empty; modify owner slot0=1, template slot3=15, position slot2 x=900 -> delta `recolored=[id0]`, `retemplated=[id3]`, no added/removed; slot0 pose unchanged; slot3 reset new pose prev==curr; slot2 previous old pose/current new; remove slot2 -> removed `[id2]`, active 3, slot2 None; re-add slot2 same id -> added `[id2]`; replace slot3 id generation 2 -> removed old id3, added new id3.
7. `view_sync_core_interpolates_pose_and_wrapped_yaw`: `interpolate_angle_rad(0, PI/2, 0.5) == PI/4`; `350° -> 10°` midpoint `TAU`; `10° -> 350°` midpoint `0`; endpoints exact; `interpolate_pose` [0,0,0] -> [10,20,-30] midpoint `[5,10,-15]`; alpha clamp; NaN alpha -> 0/previous; `ViewSlotState::interpolated_pose` uses it.
8. `view_sync_core_time_step_updates_previous_only_on_pose_change`: two samples; first sync; second sync with yaw changed `350° -> 10°` updates previous=old current/current=new; third sync same samples leaves `previous` unchanged (no reset to current); `animation_name` Walk for speed_raw>0, Idle for 0/negative; helper `view_animation_for_speed`.
9. `debug_world_steps_infantry_motion_and_preserves_holding_turret`: build debug world, record hash; `step_ticks(5)`; tick 5; slot2 raw x increased from `55_705_600`, y unchanged `58_982_400`, motion speed `>= 65_536`; partition cell matches `partition_cell_of(transform.position())`; slot1 turret is still Holding with hold_ticks 55 (from 60 after 5 ticks), yaw 8192 and pitch_raw 4096 unchanged; world hash changed and `World::from_snapshot(&world.to_snapshot())?.hash_state() == world.hash_state()`.
10. `view_sync_helpers_clamp_alpha_and_select_animation`: `clamp_view_alpha(-1) == 0`, `0.25 == 0.25`, `2 -> 1`, `NaN -> 0`, `inf -> 0`, `-inf -> 0`; `MAX_VIEW_SLOTS == 65_536`; `DEBUG_SCENARIO_ENTITY_COUNT == 4`; `VIEW_TEAM_COLOR_SHADER_PATH` exact; `ViewSyncError::InvalidCatalog.to_string()` exact; `ViewPose` interpolation endpoints exact.

---

## 7. Machine gate expectations

After implementation and after any review fixes:
1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `py -3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json`
4. `cargo test --workspace` (**>= 293 passed, 0 failed, 0 ignored**; 10 new `lc-gdext` tests; 283 prior unchanged)
5. `cargo test --workspace --release` (**293 passed, 0 failed, 0 ignored**)
6. `py -3 scripts/ci_phase0.py` (`CI PHASE 0 PASSED (all self-contained checks green).`; cargo 293/293; `godot_port` Python tests 0 skips including new module; Godot E2E + PCK Phase 1 + Phase 2 camera + map-view + new view-sync gates PASS)
7. `git diff --stat` touches only the 7 allowed paths; `crates/lc-sim`/`lc-data`/`lc-math`/`lc-net`/`lc-soak`/`camera_rig.rs`/`map_view.rs`/`data_catalog.rs` unchanged; `SNAPSHOT_FORMAT_VERSION == 12`; existing tests unchanged; `LICENSE.md` diff empty; no forbidden trademarks.
