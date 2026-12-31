# Spec Card `INC-P2-U` — Selection State, Context-Order Resolution Core & `SelectionController`

- **id:** `INC-P2-U`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat & Debug Playable View)
- **title:** Pure selection state (`SelectionState`), right-click context-order resolver over `objects.data` capabilities (`resolve_context_order`), and a Godot `SelectionController` Node wired into `Main.tscn` with a headless fixture gate
- **depends_on:** `INC-P1-E` (`ObjectsTable`, `DataCatalog`), `INC-P2-A`–`INC-P2-T` (`World` read-only entity queries, `SimRoot::load_debug_scenario_from_catalog`, `ViewSync` debug fixture), Phase 2 headless gate/driver conventions
- **non-goals:** **no** OS input polling, `InputMap` seeding, mouse click/drag threshold, double-click/Alt-select, box-rectangle drawing, control groups, or cursor state machine; **no** sim order issue or `World` mutators; **no** upgrades/sciences/alliances/team model; **no** live garrison/transport occupancy query; **no** selection rings, health bars, HUD, or command card; **no** sim/data/Cargo changes (`crates/lc-sim`, `lc-data`, `lc-math`, `lc-net`, `lc-soak` untouched; `SNAPSHOT_FORMAT_VERSION` stays `12`; no `SIM_INVARIANTS.tsv` rows); **no** edits to existing camera/map-view/view-sync source, drivers, gates, or Python tests

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-gdext/src/selection.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; pure selection/context core + Godot `SelectionController` Node + 10 `#[cfg(test)]` unit tests).
2. `crates/lc-gdext/src/lib.rs` (**EDIT** — add `mod selection;` and re-export all public selection symbols; existing `SimRoot`/`DataCatalog`/camera/map/view behavior unchanged).
3. `godot/scenes/Main.tscn` (**EDIT** — add `[node name="SelectionController" type="SelectionController" parent="."]`; keep existing seven node entries intact).
4. `Tests/godot_e2e/phase2_selection.gd` (**NEW** — SPDX header comment; headless Godot selection/context-order gate).
5. `scripts/run_godot_phase2_selection_gate.py` (**NEW** — SPDX header; pure-stdlib, temp-dir-only headless driver mirroring the view-sync driver; no synthetic model scenes/shaders needed; no `--import`).
6. `tools/asset_gen/tests/godot_port/test_phase2_selection_gate.py` (**NEW** — SPDX header; pure stdlib, zero skips, temp dirs only, 6 tests).
7. `scripts/ci_phase0.py` (**EDIT** — add `"tools.asset_gen.tests.godot_port.test_phase2_selection_gate"` to `GODOT_PORT_TEST_MODULES`; add the new gate step immediately after the existing Phase 2 view-sync gate; no other changes).

## NEVER-EDIT / locked files

- `LICENSE.md`, `docs/godot-port/LOCKED_ORACLES.json`, `docs/godot-port/oracles/**`, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this already-committed card), `docs/godot-port/SIM_INVARIANTS.tsv`, `docs/godot-port/BEHAVIOR_PARITY.tsv`.
- `Cargo.toml`, `Cargo.lock`, `crates/lc-data/**`, `crates/lc-math/**`, `crates/lc-net/**`, `crates/lc-sim/**`, `crates/lc-soak/**`, `crates/lc-gdext/Cargo.toml`, `crates/lc-gdext/src/{camera_rig.rs,data_catalog.rs,map_view.rs,view_sync.rs}`.
- `scripts/run_godot_e2e.py`, `scripts/run_godot_phase1_gate.py`, `scripts/run_godot_phase2_{camera,map_view,view_sync}_gate.py`, `Tests/godot_e2e/{phase0_sim_root_e2e.gd,phase1_exit_gate.gd,phase2_{camera_rig,map_view,view_sync}.gd}`, `tools/asset_gen/**` except the new Python test file.
- `godot/project.godot`, `godot/LiberatedCommander.gdextension`, `godot/bin/**`, `godot/shaders/**`.

## Hard rules (machine gates enforce)

- **Subagents MUST NOT run `git`, `cargo`, `rustc`, `rustfmt`, `clippy`, or `godot`.** Orchestrator runs all builds/tests/commits serially (Rule 2).
- `lc-gdext` is the presentation boundary: `f64`/`f32` presentation conversions are allowed here; **zero `std::fs`/`fs::`**, no `unsafe`, no `todo!()`/`unimplemented!()`, no stubs, no `#[ignore]`, and **no `.unwrap()`/`.expect(`** in new production code or tests. Tests return `Result<(), String>` and use `.map_err(|e| e.to_string())?` / explicit `match`.
- No deleted/weakened assertions; existing tests unchanged; SPDX header on every new file; pure LF; no trailing whitespace; `cargo fmt --all -- --check` clean.
- Borrow discipline (Rule 19): never hold a `Gd<DataCatalog>`/`Gd<SimRoot>`/`Gd<Node>` borrow across Godot calls or across mutation of self. Clone the `ObjectsTable` and copy plain `ContextEntity` values out of scoped `bind()` blocks first, then drop the borrow before touching `self`.
- Godot node lifetime (Rule 20): `SelectionController` holds no cached node handles; `resolve_context` only reads sibling `SimRoot`/`DataCatalog` parameters passed by the caller.
- `SelectionController` reads only read-only sim queries (`World::live_entities`, `entity_owner`, `entity_template_index`, `entity_health`, `treasury_credits`); it never mutates `World`, never calls `step_tick`, and never issues orders in this increment.
- Non-tautological tests: expected template indices and resolution kinds in §5 are independent literals checked against committed `objects.data`; never compute expected indices by calling the helper under test. Negative tests have positive counter-cases. GDScript assertions use explicit comparisons and fail closed.
- `cargo fmt` and `cargo clippy --workspace --all-targets -- -D warnings` must be clean; avoid `as` narrowing casts in production code where `try_from`/`From` applies. Keep helper functions private unless listed in §1/§2.

## Clean-room / spec references

- `PLAN.md` §9.3 (selection controller, input routing order, right-click context resolution priority table; GUI → modal → selection/world context).
- `SPEC_FREEZE.md` §18 Camera & Mouse Verified Constants (selection modifier `SHIFT`, click/drag `8px`/`100ms`, double-click `500ms`; not implemented here, reserved for `InputController`).
- `PORTING.md` §1 (`ObjectTemplateDef` fields are immutable data; presentation never mutates sim directly), §2 rule 6 (`to_godot` only at presentation boundary).
- `docs/godot-port/spec/cards/INC-P2-T.md` (fixture `build_debug_world` four entities, `include_bytes!` fixture pattern, Godot 0.5.6 API/gate patterns).
- `crates/lc-data/src/tables.rs` (`ObjectsTable`, `ObjectTemplateDef`), `crates/lc-gdext/src/view_sync.rs` (`ViewCatalog` sorted-template-index convention).

---

## 1. Pure selection/context core in `crates/lc-gdext/src/selection.rs` (public, re-exported from `lib.rs`)

### 1.1 Constants, errors, selection state

```rust
pub const MAX_SELECTION_SLOTS: usize = lc_sim::MAX_ENTITY_SLOTS; // 65_536

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SelectionError {
    InvalidSlot,
    SlotNotSelected,
}
```
- `Display` exact: `InvalidSlot` → `"invalid selection slot"`, `SlotNotSelected` → `"selection slot is not selected"`; implement `std::error::Error`.
- Validation helper: a slot is valid iff `usize::try_from(slot).ok().is_some_and(|s| s < MAX_SELECTION_SLOTS)` (i.e. `0..=65_535`). All mutating operations validate **every** argument before any mutation; an error leaves `SelectionState` unchanged.

```rust
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectionState {
    selected: BTreeSet<u32>, // private, always sorted/deduped
    primary: Option<u32>,    // private, invariant: None iff selected empty; else member of selected
    attack_move_mode: bool,  // private
}
```
Methods:
- `pub fn new() -> Self`: empty selection, no primary, `attack_move_mode == false`.
- `pub fn clear(&mut self)`: clears `selected` and `primary`; **keeps** `attack_move_mode`.
- `pub fn select_slot(&mut self, slot: u32) -> Result<(), SelectionError>`: validate; replace selection with `{slot}`; `primary = Some(slot)`; mode unchanged.
- `pub fn toggle_slot(&mut self, slot: u32) -> Result<(), SelectionError>`: validate; if selected, remove it and if it was primary set `primary = smallest remaining selected slot` (or `None`); if not selected, insert it and if `primary` was `None` set `primary = Some(slot)`; mode unchanged.
- `pub fn replace_with(&mut self, slots: &[u32]) -> Result<(), SelectionError>`: validate all slots first; selected becomes deduped `BTreeSet` of `slots`; `primary = slots.first().copied()` (input order, not sorted order) when non-empty, else `None`; mode unchanged.
- `pub fn add_slots(&mut self, slots: &[u32]) -> Result<(), SelectionError>`: validate all first; insert every slot; when `primary` was `None` **and** `slots` is non-empty set `primary = Some(slots[0])`; when `primary` is already `Some`, duplicates and additional slots never change it; empty input is a no-op; mode unchanged.
- `pub fn is_selected(&self, slot: u32) -> bool`: membership test only (`out-of-range` returns false).
- `pub fn selected_slots(&self) -> Vec<u32>`: ascending sorted copy.
- `pub fn selected_count(&self) -> usize`.
- `pub fn primary_slot(&self) -> Option<u32>`.
- `pub fn set_primary_slot(&mut self, slot: u32) -> Result<(), SelectionError>`: validate (`InvalidSlot`); require `is_selected(slot)` else `Err(SlotNotSelected)`; set primary.
- `pub fn set_attack_move_mode(&mut self, active: bool)`; `pub fn attack_move_mode(&self) -> bool`.

### 1.2 Context-order resolution core

```rust
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ContextOrderKind {
    #[default]
    None,
    Move,
    Attack,
    ForceAttack,
    AttackMove,
    Repair,
    Capture,
    Garrison,
    EnterTransport,
    Dock,
    Harvest,
}
impl ContextOrderKind {
    pub const fn name(self) -> &'static str; // exact variant identifiers: "None", "Move", ...
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ContextModifiers {
    pub force_attack: bool,
    pub capture_unlocked: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ContextEntity {
    pub entity_slot: u32,
    pub owner: u32,
    pub template_index: u16,
    pub damaged: bool,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ContextResolution {
    pub kind: ContextOrderKind,
    pub target_entity_slot: Option<u32>,
}
impl ContextResolution {
    pub const fn none() -> Self; // { kind: ContextOrderKind::None, target_entity_slot: None }
}
```
- `pub fn object_template_by_index(objects: &ObjectsTable, template_index: u16) -> Option<&ObjectTemplateDef>`: 0-based sorted `BTreeMap` key position including `DefaultThingTemplate` (same ordering as `ViewCatalog`): `objects.objects.values().nth(usize::from(template_index))`.
- `pub fn resolve_context_order(objects: &ObjectsTable, selected_entities: &[ContextEntity], hovered_entity: Option<ContextEntity>, has_terrain_target: bool, local_player: u32, attack_move_mode: bool, modifiers: ContextModifiers) -> ContextResolution`:
  1. Build the controllable-selection predicate: iterate `selected_entities`; an entity is controllable iff `entity.owner == local_player`, `object_template_by_index(objects, entity.template_index)` is `Some(template)`, and `template.kind_of` contains `"SELECTABLE"` (implement kind checks as `.iter().any(|kind| kind == "SELECTABLE")` — `Vec<String>` has no `contains(&str)`). If there are **zero** controllable entities, return `ContextResolution::none()` regardless of hovered/terrain inputs.
  2. Selected capabilities (over controllable entities only): `any_can_heal` (`template.can_heal`), `any_can_capture` (`template.can_capture`), `any_infantry` (`kind_of` contains `"INFANTRY"`), `any_harvester` (`kind_of` contains `"HARVESTER"`).
  3. If `hovered_entity` is `Some(h)` and its template resolves:
     - classify: `neutral = template.side == "Civilian"`; `enemy = !neutral && h.owner != local_player`; `friendly = !neutral && h.owner == local_player`. (There is no team/alliance model yet; a Civilian-side template is neutral regardless of owner.)
     - Evaluate the ordered table and return the first match with `target_entity_slot = Some(h.entity_slot)`:
       1. `enemy`: `ForceAttack` when `modifiers.force_attack`, else `Attack`.
       2. `friendly && h.damaged && any_can_heal`: `Repair`.
       3. `friendly && template.transport_slots > 0 && kind_of contains "TRANSPORT" && any_infantry`: `EnterTransport`.
       4. `neutral && kind_of contains "CAPTURABLE" && any_can_capture && modifiers.capture_unlocked`: `Capture`.
       5. `template.is_garrison && template.garrison_max > 0 && any_infantry`: `Garrison` (applies to friendly or neutral targets; enemy targets already matched rule 1; live occupancy is deferred, structural capacity is `garrison_max > 0`).
       6. `kind_of contains "SUPPLY_SOURCE" && any_harvester`: `Dock`.
       7. `template.is_supply_center && any_harvester`: `Harvest`.
     - If no rule matches, fall through to step 4 (e.g. friendly undamaged target with a terrain target clicks the ground; without terrain it returns `None`).
  4. Terrain fallback: if `has_terrain_target`, return `AttackMove` when `attack_move_mode`, else `Move`, with `target_entity_slot = None`; otherwise return `ContextResolution::none()`.
  - `modifiers.force_attack` only affects enemy hovered targets; it does not alter terrain fallback. No shroud visibility filtering is applied in the resolver (the future input/pick layer only passes visible hovered entities). Missing/invalid hovered template index falls through to terrain fallback.

---

## 2. Godot `SelectionController` Node in `selection.rs`

```rust
#[derive(GodotClass)]
#[class(base=Node)]
pub struct SelectionController {
    state: SelectionState,
    capture_unlocked: bool,             // explicit presentation input, default false
    last_context_kind: ContextOrderKind, // default None
    last_context_target_slot: Option<u32>,
    last_error: String,
    base: Base<Node>,
}
```
`INode::init` initializes defaults (`state` empty, `capture_unlocked = false`, context `None`/`None`, empty error). Helper rules:
- Any successful selection/mode/primary mutation clears `last_error` and clears the cached context resolution (`last_context_kind = None`, `last_context_target_slot = None`) so stale cursor state never survives a selection change.
- Any failed mutation sets `last_error` to the exact `SelectionError` Display string and leaves state **and** cached context unchanged.
- Slot conversion helper for Godot `i64`/`PackedInt32Array`: negative or `>= MAX_SELECTION_SLOTS` → invalid slot error (`"invalid selection slot"`). `PackedInt32Array` operations validate every element before mutating (no partial selection on error).

`#[func]` methods:
- `pub fn clear_selection(&mut self)`: `state.clear()`; clears `last_error` + cached context.
- `pub fn select_slot(&mut self, slot: i64) -> bool`
- `pub fn toggle_slot(&mut self, slot: i64) -> bool`
- `pub fn replace_selection(&mut self, slots: PackedInt32Array) -> bool`: converts all elements (dedupe handled by pure state); on success clears error/cache.
- `pub fn add_to_selection(&mut self, slots: PackedInt32Array) -> bool`
- `pub fn is_selected(&self, slot: i64) -> bool`: false for invalid/out-of-range, does not mutate `last_error`.
- `pub fn get_selected_count(&self) -> i64` (non-negative; `i64::try_from(...).unwrap_or(i64::MAX)`).
- `pub fn get_selected_slots(&self) -> PackedInt32Array` (ascending sorted).
- `pub fn get_primary_slot(&self) -> i64`: `-1` when none.
- `pub fn set_primary_slot(&mut self, slot: i64) -> bool`: invalid slot or unselected slot set exact error and return false; success clears error/cache.
- `pub fn set_attack_move_mode(&mut self, active: bool)` and `pub fn get_attack_move_mode(&self) -> bool`: setter clears `last_error` + cached context.
- `pub fn set_capture_unlocked(&mut self, active: bool)` and `pub fn get_capture_unlocked(&self) -> bool`: setter clears `last_error` + cached context.
- `pub fn resolve_context(&mut self, sim: Gd<SimRoot>, catalog: Gd<DataCatalog>, hovered_entity_slot: i64, has_terrain_target: bool, local_player: i64, force_attack: bool) -> GString`:
  1. Scoped `catalog.bind()`: `database()` must be `Some`; clone `db.objects.clone()`. `None` → set `last_error = "data catalog has no loaded database"`, return empty `GString::from("")`, leave cached context unchanged.
  2. Scoped `sim.bind()`: convert `local_player` (`0..=u32::MAX` and `world.treasury_credits(player).is_some()`; else error `"invalid local player"`); convert `hovered_entity_slot` (`-1` means none; values `< -1` or `> i64::from(u32::MAX)` → error `"invalid hovered entity slot"`); build a `BTreeMap<u32, ContextEntity>` from `world.live_entities()` (for each alive id, skip the entity if `entity_owner` or `entity_template_index` is `None`; otherwise `damaged = entity_health(id).is_some_and(|h| h.current_hp() < h.max_hp())` and key = `id.slot()`); collect selected entities by looking up `state.selected_slots()` in that map (missing/dead selected slots are skipped); hovered entity = map lookup of the requested slot (missing slot is treated as no hovered entity, not an error). Drop the sim borrow before resolver call/self mutation.
  3. On any error: set `last_error`, return empty `GString`, leave cached context unchanged. On success: call `resolve_context_order(&objects, &selected_entities, hovered, has_terrain_target, local_player, self.state.attack_move_mode(), ContextModifiers { force_attack, capture_unlocked: self.capture_unlocked })`; store `last_context_kind`/`last_context_target_slot`; clear `last_error`; return `GString::from(kind.name())`.
- `pub fn get_context_kind(&self) -> GString`: `self.last_context_kind.name()` (initial/cleared `"None"`).
- `pub fn get_context_target_slot(&self) -> i64`: `-1` when `None`, else `i64::from(slot)`.
- `pub fn get_last_error(&self) -> GString`.

Borrow discipline: never bind `sim`/`catalog` while mutating `self`; copy owned data first.

---

## 3. Scene integration (`godot/scenes/Main.tscn`)

Add exactly `[node name="SelectionController" type="SelectionController" parent="."]` as a direct child of `Main` after `ViewSync` and before `CameraRig`; keep `Main`, `SimRoot`, `StatusLabel`, `MapView`, `ViewSync`, `CameraRig`, `Camera3D` entries intact.

---

## 4. Headless gate (`Tests/godot_e2e/phase2_selection.gd`) & driver (`scripts/run_godot_phase2_selection_gate.py`)

### 4.1 Driver (`scripts/run_godot_phase2_selection_gate.py`)

Mirror `scripts/run_godot_phase2_view_sync_gate.py` structure/classes/CLI (`--godot`, `--keep-temp`, `Phase2SelectionGateError`, `native_library_name`, `find_godot`, `_find_error_lines`, `_run_step`, `prepare_project`, `run_gate`, `main`; pure stdlib; temp prefix `lc_phase2_selection_gate_`; no `--import`; writes `.godot/extension_list.cfg` with exact `"res://LiberatedCommander.gdextension\n"`; error prefix `phase2 selection gate error:`; required marker `PHASE2_SELECTION_PASS:`; error markers include `"PHASE2_SELECTION_FAIL:"`). Differences: `prepare_project` copies `project.godot`, `LiberatedCommander.gdextension`, `icon.png`, `GODOT_DIR/scenes`, `bin/<native_library_name()>`, fixture `data/`, and copies the gate script to `tests/phase2_selection.gd`; **no** `shaders/` directory and **no** synthetic model scenes required.

### 4.2 Gate sequence (`phase2_selection.gd`)

The gate extends `SceneTree` and drives steps from `_process(delta)` returning `false`/`true` exactly like `phase2_view_sync.gd`; it never calls `set_process(`.

1. `_initialize`: load `res://scenes/Main.tscn`, instantiate/add; verify `SimRoot`, `StatusLabel`, `MapView`, `ViewSync`, `CameraRig`, `Camera3D`, and `SelectionController` exist. Assert `SelectionController` exposes methods `clear_selection`, `select_slot`, `toggle_slot`, `replace_selection`, `add_to_selection`, `is_selected`, `get_selected_count`, `get_selected_slots`, `get_primary_slot`, `set_primary_slot`, `set_attack_move_mode`, `get_attack_move_mode`, `set_capture_unlocked`, `get_capture_unlocked`, `resolve_context`, `get_context_kind`, `get_context_target_slot`, `get_last_error`. Create loaded `DataCatalog` via `ClassDB.instantiate("DataCatalog")`, add to root, `load_data("res://data") == true`; create unloaded catalog similarly. Load debug scenario into `SimRoot` (`load_debug_scenario_from_catalog(catalog, "dustbowl_valley") == true`) and pause immediately. Initial getters: selected count 0, selected slots empty, primary `-1`, attack mode false, capture unlocked false, context kind `"None"`, context target `-1`, last error empty.
2. Frame step 1:
   - Selection: `select_slot(0) == true` → count 1, `is_selected(0)`, primary 0, error empty; `toggle_slot(2) == true` → count 2, slots `[0,2]`, primary 0; `toggle_slot(0) == true` → count 1, `is_selected(0) == false`, primary 2; `toggle_slot(2) == true` → count 0, primary -1; `replace_selection(PackedInt32Array([0,2,2])) == true` → count 2, slots `[0,2]`, primary 0; `add_to_selection(PackedInt32Array([3])) == true` → count 3, slots `[0,2,3]`, primary 0; `set_primary_slot(3) == true` → primary 3; `set_primary_slot(1) == false` → error nonempty, primary remains 3; `set_primary_slot(2) == true` → primary 2, error empty.
   - Invalid slots: `select_slot(-1) == false`, error nonempty, count/primary unchanged; `select_slot(65536) == false`; `toggle_slot(65536) == false`; `replace_selection(PackedInt32Array([0,-1])) == false`, error nonempty, count/primary unchanged; `add_to_selection(PackedInt32Array([1,65536])) == false`, count/primary unchanged; `set_primary_slot(65536) == false`, primary unchanged; followed by a valid `set_primary_slot(2) == true` with empty error.
   - Context: `clear_selection()` → count 0; `resolve_context(sim, catalog, 1, true, 0, false) == "None"`, target -1, error empty. `replace_selection(PackedInt32Array([0,2])) == true`.
     - `resolve_context(sim, unloaded, 1, true, 0, false) == ""` and error nonempty (cached kind remains `"None"`/target -1).
     - `resolve_context(sim, catalog, 1, true, -1, false) == ""` and error nonempty; `local_player = 2` (2-player map) also `""` + error.
     - `resolve_context(sim, catalog, -2, true, 0, false) == ""` + error.
     - `resolve_context(sim, catalog, 999, true, 0, false) == "Move"`, target -1, error empty.
     - `resolve_context(sim, catalog, 1, true, 0, false) == "Attack"`, target 1, error empty (slot 1 `SyndicateMBT` owner 1 enemy).
     - `resolve_context(sim, catalog, 1, true, 0, true) == "ForceAttack"`, target 1, error empty.
     - `resolve_context(sim, catalog, 0, true, 0, false) == "Move"`, target -1, error empty (friendly undamaged slot 0 falls through to terrain).
     - `set_attack_move_mode(true)`; `get_attack_move_mode() == true`; `resolve_context(sim, catalog, 0, true, 0, false) == "AttackMove"`, target -1; `resolve_context(sim, catalog, -1, false, 0, false) == "None"`, target -1; `set_attack_move_mode(false)`.
     - Context cache invalidation: resolve enemy slot 1 → `"Attack"`/target 1; `toggle_slot(2)` → `get_context_kind() == "None"` and `get_context_target_slot() == -1`; `toggle_slot(2)` restores `[0,2]`.
     - `set_capture_unlocked(true)` and getter true; set false and getter false; successful setters clear error.
   - Cleanup: `queue_free()` unloaded catalog, catalog, main (guarded with `is_instance_valid`), wait 3 frames; print `PHASE2_SELECTION_PASS: selection state and context-order resolution verified`; `quit(0)`; return true. Any failed assertion calls `_fail(msg)` setting `_failed=true`, printing `PHASE2_SELECTION_FAIL: <msg>`, `quit(1)`, returning true.

### 4.3 Python tests (`test_phase2_selection_gate.py`, 6 tests, pure stdlib, zero skips)

1. `test_find_godot_and_error_lines`: bogus explicit path raises `Phase2SelectionGateError`; temp file resolves; `native_library_name()` matches `os.name`; `_find_error_lines("ok\nERROR: x\nPHASE2_SELECTION_FAIL: y\nwarn")` length 2.
2. `test_prepare_project_copies_fixture_data_scenes_and_script`: with patched module globals (fake `GODOT_DIR` temp project with `project.godot`, `.gdextension`, `icon.png`, `scenes/Main.tscn` including `type="SelectionController"`, `bin/<native_library_name()>`; `GATE_SCRIPT_SOURCE`; `FIXTURE_DATA_DIR`), call `prepare_project`; assert copied `data/maps/dustbowl_valley.data`, `scenes/Main.tscn`, `tests/phase2_selection.gd`, `.godot/extension_list.cfg` exact content, and no `tests/models` requirement; missing library raises.
3. `test_run_step_normalizes_failures_and_timeouts`: mock `subprocess.run` return 0/`ERROR:` raises; clean 0 returns; `TimeoutExpired` raises; `OSError` raises.
4. `test_main_error_path_returns_nonzero_no_traceback`: invalid `--godot` path -> `main(...) == 1`, stderr contains `phase2 selection gate error:`, no `Traceback`.
5. `test_gate_script_contract_and_ci_registration`: assert gate/driver/CI/Main.tscn contracts from §2–§4 (`SelectionController` method names, `PHASE2_SELECTION_PASS:`, `PHASE2_SELECTION_FAIL:`, no `set_process(` in GDScript, no `"--import"` in driver, CI module id + gate step ordering after `run_godot_phase2_view_sync_gate.py`, exact Main.tscn node needles including `[node name="SelectionController" type="SelectionController" parent="."]`); no `std::fs` in `selection.rs`; SPDX headers in new files.
6. `test_run_gate_marker_rejection_cleanup_and_keep_temp`: patch `prepare_project`/`tempfile.mkdtemp`/`_run_step`: missing marker raises and removes owned temp; marker present returns 0 and removes temp; `keep_temp=True` keeps; command has `--headless`, `--path`, `--script` and not `--import`; `work_root` existing regular file raises.

---

## 5. Required Rust unit tests appended in `selection.rs` (10 new: `293 -> 303`)

Use `include_bytes!("../../lc-data/tests/fixtures/data/objects.data")` (no `std::fs`), parse with `serde_json::from_slice::<ObjectsTable>`; tests return `Result<(), String>`; no `unwrap`/`expect`; use `super::*`. Helper `fixture_objects() -> Result<ObjectsTable, String>` and `entity(slot: u32, owner: u32, template_index: u16, damaged: bool) -> ContextEntity`. Test names/coverage:
1. `selection_state_select_slot_and_replace_dedupe_primary_rules`: default empty/no primary/false mode; `select_slot(4)` → selected `[4]`, primary 4; `replace_with(&[3, 1, 3])` → `[1, 3]`, primary 3 (first input), count 2; `replace_with(&[])` → empty/primary None; `clear()`; invalid-slot calls return `Err(InvalidSlot)` and leave state unchanged; `selected_count`/`is_selected`/`selected_slots` checks.
2. `selection_state_add_toggle_primary_and_mode_invariants`: `toggle_slot(2)` → primary 2; `toggle_slot(5)` keeps primary 2; `add_slots(&[1, 5, 1])` → sorted `[1, 2, 5]`, primary unchanged 2; adding to empty picks first input as primary; `toggle_slot(2)` removes primary → new primary is smallest remaining 1; `toggle_slot(1)`/`toggle_slot(5)` → primary None; `set_primary_slot(5)` on unselected → `Err(SlotNotSelected)` unchanged; `select_slot(5)` then `set_primary_slot(5)` Ok; `set_attack_move_mode(true)` survives `clear()`/`select_slot`/`toggle_slot`; `Default` equals `new()`.
3. `selection_state_rejects_invalid_slots_atomically_and_error_text`: for each of `select_slot`, `toggle_slot`, `replace_with`, `add_slots`, `set_primary_slot`, passing slot `65_536`, `65_537`, `u32::MAX` returns `Err(InvalidSlot)`; mixed input `&[0, MAX_SELECTION_SLOTS]` fails with prior selection/primary intact; `set_primary_slot` unselected error `SlotNotSelected`; exact `to_string()` for both error variants and `std::error::Error` trait usable.
4. `object_template_by_index_matches_fixture_ordering`: fixture `objects.objects.len() == 92`; exact pinned indices `0 CivilianBuilding01`, `5 CoalitionAmbulance`, `7 CoalitionAssaultTrooper`, `15 CoalitionMBT`, `18 CoalitionReconBuggy`, `23 CoalitionSupplyDepot`, `25 CoalitionSupplyVTOL`, `27 DefaultThingTemplate`, `61 SupplyDock`, `75 SyndicateMBT`, `80 SyndicateShockTrooper`, `87 TechHospital`, `86 TechArtilleryPlatform`; index `92` and `u16::MAX` return `None`; verify selected templates' key capabilities (`CoalitionAssaultTrooper.can_capture`, `CoalitionAmbulance.can_heal`, `CivilianBuilding01.is_garrison && garrison_max == 6`, `SupplyDock.kind_of` contains `SUPPLY_SOURCE`, `CoalitionSupplyDepot.is_supply_center`).
5. `context_resolution_enemy_modifiers_and_controllable_gate`: empty selected + hovered enemy → `None`; selected enemy-owned (`owner 1` when local 0), CivilianBuilding01 local-owned (not `SELECTABLE`), and missing-template-index selection all fail controllable gate → `None`; selected `CoalitionMBT(15)` owner 0 + hovered `SyndicateMBT(75)` owner 1 → `Attack` target Some(hovered slot); `force_attack` → `ForceAttack`; selected trooper(7) + hovered enemy → `Attack`; hovered `CivilianBuilding01(0)` owner 1 is neutral (not enemy): with selected non-infantry/non-capture `CoalitionMBT(15)` and no terrain → `None`, and with terrain → `Move` (not `Attack`).
6. `context_resolution_repair_and_transport_priorities`: friendly damaged `CoalitionMBT(15)` owner 0 with selected `CoalitionAmbulance(5)` owner 0 → `Repair` target Some; same target undamaged → terrain `Move`; damaged target with selected MBT (no can_heal) → terrain `Move`; friendly `CoalitionReconBuggy(18)` owner 0 (`transport_slots == 5`, `TRANSPORT`) with selected trooper(7) → `EnterTransport`; with selected MBT(15) → terrain `Move`; enemy `CoalitionReconBuggy` owner 1 with trooper → `Attack` (enemy priority beats transport); friendly damaged transport analog if available not required.
7. `context_resolution_capture_unlock_and_garrison`: neutral `TechHospital(87)` (side Civilian, `CAPTURABLE`) with selected trooper(7) owner 0: `capture_unlocked=true` → `Capture` target Some; `capture_unlocked=false` with terrain → `Move`; selected MBT(15) + capture unlocked → `Move` (no can_capture); neutral `CivilianBuilding01(0)` (garrison 6) + selected trooper + capture unlocked → `Garrison` (not CAPTURABLE); selected MBT → `Move`; friendly `CoalitionFireBase(12)` (side America, `is_garrison`, `garrison_max == 5`) owner 0 + trooper → `Garrison`; verify non-infantry selection does not garrison; `TechHospital(87)` owner 1 remains neutral by Civilian side (with `capture_unlocked=true` + trooper → `Capture`, not `Attack`); terrain/no-terrain fallbacks.
8. `context_resolution_dock_and_harvest_capabilities`: neutral `SupplyDock(61)` (side Civilian, `SUPPLY_SOURCE`) with selected harvester `CoalitionSupplyVTOL(25)` owner 0 → `Dock` target Some; with selected trooper(7) → terrain `Move`; friendly `CoalitionSupplyDepot(23)` owner 0 (`is_supply_center`) + selected `SyndicateSupplyTruck(83)` owner 0 → `Harvest`; with selected MBT → `Move`; enemy `CoalitionSupplyDepot(23)` owner 1 + harvester owner 0 → `Attack` (enemy priority); SupplyDock + non-harvester + no terrain → `None`.
9. `context_resolution_terrain_fallback_attack_move_and_empty_target`: selected MBT owner 0, no hovered, `has_terrain_target=true`, attack mode false → `Move` target None; attack mode true → `AttackMove`; `force_attack=true` + no hovered + terrain → still `Move` (or `AttackMove` when mode true); no terrain → `None`; invalid hovered template index (e.g. 9999) with terrain → `Move`; selected entity with invalid template index plus valid selected entity still lets valid one control.
10. `context_resolution_missing_template_and_empty_slot_edge_cases`: `ContextEntity` with template index `u16::MAX` hovered + terrain → fallback `Move`; duplicate selected entries don't change result; selected owner filtering ignores local_player other than 0 (e.g. local 1 selected owner1 works, owner0 ignored); `ContextOrderKind::name()` exact mapping for all 11 variants; `ContextResolution::none()` fields; `ContextModifiers::default()` false/false.

---

## 6. Machine gate expectations

After implementation and after any review fixes:
1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `py -3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json`
4. `cargo test --workspace` (**>= 303 passed, 0 failed, 0 ignored**; 10 new `lc-gdext` tests; 293 prior unchanged)
5. `cargo test --workspace --release` (**303 passed, 0 failed, 0 ignored**)
6. `py -3 scripts/run_godot_phase2_selection_gate.py` — PASS (`PHASE2_SELECTION_PASS:` headless fixture run)
7. `py -3 scripts/ci_phase0.py` — PASS (`CI PHASE 0 PASSED (all self-contained checks green).`; cargo 303/303; `godot_port` Python tests 0 skips including new module; Godot E2E + PCK Phase 1 + camera + map-view + view-sync + new selection gates PASS)
8. `git diff --stat` touches only the 7 allowed paths; `crates/lc-sim`/`lc-data`/`lc-math`/`lc-net`/`lc-soak`/`camera_rig.rs`/`map_view.rs`/`view_sync.rs`/`data_catalog.rs` unchanged; `SNAPSHOT_FORMAT_VERSION == 12`; existing tests unchanged; `LICENSE.md` diff empty; no forbidden trademarks.
