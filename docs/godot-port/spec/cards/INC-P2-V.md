# Spec Card `INC-P2-V` — InputController wiring (InputMap seeding, click-vs-drag, GUI→modal→selection routing)

- **id:** `INC-P2-V`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat & Debug Playable View)
- **title:** Pure input defaults parsing/seed planning, click-vs-drag classification, GUI→modal→selection/world pointer routing, and a Godot `InputController` Node wired into `Main.tscn` with a headless fixture gate
- **depends_on:** `INC-P1-E` (`InputDefaultsTable`, `DataCatalog`), `INC-P2-U` (`SelectionController` node location in `Main.tscn`, routing order), Phase 2 headless gate/driver conventions
- **non-goals:** **no** live `_input`/`_unhandled_input`, no ray picking, no box-select rendering, no cursor state machine, no sim order issuing, no control groups, no double-click/Alt-select behavior beyond reserved constants; **no** sim/data/Cargo changes (`crates/lc-sim`, `lc-data`, `lc-math`, `lc-net`, `lc-soak` untouched; `SNAPSHOT_FORMAT_VERSION` stays `12`; no `SIM_INVARIANTS.tsv` rows); **no** edits to existing camera/map-view/view-sync/selection source, drivers, gates, or Python tests

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-gdext/src/input_controller.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; pure input core + Godot `InputController` Node + 10 `#[cfg(test)]` unit tests).
2. `crates/lc-gdext/src/lib.rs` (**EDIT** — add `mod input_controller;` and re-export all public input symbols; existing `SimRoot`/`DataCatalog`/camera/map/view/selection behavior unchanged).
3. `godot/scenes/Main.tscn` (**EDIT** — add `[node name="InputController" type="InputController" parent="."]` after `SelectionController` and before `CameraRig`; keep all existing entries intact).
4. `Tests/godot_e2e/phase2_input_controller.gd` (**NEW** — SPDX header comment; headless Godot input-controller gate).
5. `scripts/run_godot_phase2_input_controller_gate.py` (**NEW** — SPDX header; pure-stdlib, temp-dir-only headless driver mirroring the selection driver; no synthetic model scenes/shaders required; no `--import`).
6. `tools/asset_gen/tests/godot_port/test_phase2_input_controller_gate.py` (**NEW** — SPDX header; pure stdlib, zero skips, temp dirs only, 6 tests).
7. `scripts/ci_phase0.py` (**EDIT** — add `"tools.asset_gen.tests.godot_port.test_phase2_input_controller_gate"` to `GODOT_PORT_TEST_MODULES` after the selection module; add the new gate step immediately after the selection gate; no other changes).

## NEVER-EDIT / locked files

- `LICENSE.md`, `docs/godot-port/LOCKED_ORACLES.json`, `docs/godot-port/oracles/**`, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this already-committed card), `docs/godot-port/SIM_INVARIANTS.tsv`, `docs/godot-port/BEHAVIOR_PARITY.tsv`.
- `Cargo.toml`, `Cargo.lock`, `crates/lc-data/**`, `crates/lc-math/**`, `crates/lc-net/**`, `crates/lc-sim/**`, `crates/lc-soak/**`, `crates/lc-gdext/Cargo.toml`, `crates/lc-gdext/src/{camera_rig.rs,data_catalog.rs,map_view.rs,view_sync.rs,selection.rs}`.
- `scripts/run_godot_e2e.py`, `scripts/run_godot_phase1_gate.py`, `scripts/run_godot_phase2_{camera,map_view,view_sync,selection}_gate.py`, `Tests/godot_e2e/{phase0_sim_root_e2e.gd,phase1_exit_gate.gd,phase2_{camera_rig,map_view,view_sync,selection}.gd}`, `tools/asset_gen/**` except the new Python test file.
- `godot/project.godot`, `godot/LiberatedCommander.gdextension`, `godot/bin/**`, `godot/shaders/**`.

## Hard rules (machine gates enforce)

- **Subagents MUST NOT run `git`, `cargo`, `rustc`, `rustfmt`, `clippy`, or `godot`.** Orchestrator runs all builds/tests/commits serially (Rule 2).
- `lc-gdext` is the presentation boundary: `f64`/`f32` presentation conversions are allowed here; **zero `std::fs`/`fs::`**, no `unsafe`, no `todo!()`/`unimplemented!()`, no stubs, no `#[ignore]`, and **no `.unwrap()`/`.expect(`** in new production code or tests. Tests return `Result<(), String>` and use `.map_err(|e| e.to_string())?` / explicit `match`.
- No deleted/weakened assertions; existing tests unchanged; SPDX header on every new file; pure LF; no trailing whitespace; `cargo fmt --all -- --check` clean.
- Borrow discipline (Rule 19): never hold a `Gd<DataCatalog>`/`Gd<SimRoot>`/`Gd<Node>` borrow across Godot calls or across mutation of self. Clone the `InputDefaultsTable` out of a scoped `catalog.bind()` block first, then drop the borrow before validating/mutating. `InputController` holds no cached node handles.
- `InputController` reads only read-only catalog data; it never mutates `World`, never calls `step_tick`, and never issues orders in this increment.
- Non-tautological tests: expected action counts, binding counts, keycodes, and routing decisions in §5 are independent literals checked against committed `input_defaults.data`; never compute expected values by calling the helper under test. Negative tests have positive counter-cases. GDScript assertions use explicit comparisons and fail closed.
- `cargo fmt` and `cargo clippy --workspace --all-targets -- -D warnings` must be clean; avoid `as` narrowing casts in production code where `try_from`/`From` applies. Keep helper functions private unless listed in §1/§2.

## Clean-room / spec references

- `PLAN.md` §9.3 (GUI → modal placement/target → selection/world context routing order; `InputMap` seeding).
- `SPEC_FREEZE.md` §18 (selection modifier `SHIFT`, click/drag `8px`/`100ms`, double-click `500ms`; reserved here).
- `PORTING.md` §1 (`ObjectTemplateDef` fields are immutable data; presentation never mutates sim directly), §2 rule 6 (`to_godot` only at presentation boundary).
- `docs/godot-port/spec/cards/INC-P2-T.md` (fixture `include_bytes!` pattern, Godot 0.5.6 API/gate patterns).
- `docs/godot-port/spec/cards/INC-P2-U.md` (node placement, driver/gate/Python-test conventions, borrow discipline).
- `crates/lc-data/src/tables.rs` (`InputDefaultsTable`, `KeyBindingDef`), `crates/lc-gdext/src/selection.rs` (node/gate conventions), `Core/GameEngine/Source/GameClient/Input/Mouse.cpp:390-407` (legacy `Mouse::isClick` click-vs-drag rule).

---

## 1. Pure input core in `crates/lc-gdext/src/input_controller.rs` (public, re-exported from `lib.rs`)

### 1.1 Constants and error type

```rust
pub const INPUT_DEFAULTS_SCHEMA_VERSION: u32 = 1;
```

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum InputControllerError {
    MissingDatabase,
    NotConfigured,
    InvalidSchemaVersion,
    NegativeTolerance,
    EmptyActions,
    EmptyActionName,
    EmptyActionBindings,
    UnsupportedKey,
    UnsupportedModifier,
    DuplicateModifier,
    DuplicateBinding,
    EmptySelectionModifier,
    NegativeElapsed,
    InvalidInputMode,
    InvalidPointerButton,
    InvalidPointerGesture,
}
```

- `Display` exact strings:
  - `MissingDatabase` → `"data catalog has no loaded database"`
  - `NotConfigured` → `"input controller is not configured"`
  - `InvalidSchemaVersion` → `"unsupported input defaults schema version"`
  - `NegativeTolerance` → `"input defaults contain a negative tolerance"`
  - `EmptyActions` → `"input defaults actions are empty"`
  - `EmptyActionName` → `"input defaults contain an empty action name"`
  - `EmptyActionBindings` → `"input defaults action has no bindings"`
  - `UnsupportedKey` → `"unsupported key binding"`
  - `UnsupportedModifier` → `"unsupported modifier"`
  - `DuplicateModifier` → `"duplicate modifier"`
  - `DuplicateBinding` → `"duplicate input binding"`
  - `EmptySelectionModifier` → `"empty selection modifier"`
  - `NegativeElapsed` → `"negative elapsed time"`
  - `InvalidInputMode` → `"invalid input mode"`
  - `InvalidPointerButton` → `"invalid pointer button"`
  - `InvalidPointerGesture` → `"invalid pointer gesture"`
- Implement `std::error::Error`.

### 1.2 Modifiers, binding, seed plan

```rust
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct InputModifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
}

impl InputModifiers {
    pub fn is_empty(&self) -> bool;
}
```

```rust
#[derive(Copy, Clone, PartialEq, Eq)]
pub struct InputBinding {
    pub key: godot::global::Key,
    pub modifiers: InputModifiers,
}
```

```rust
#[derive(Clone, PartialEq, Eq)]
pub struct InputSeedAction {
    pub action: String,
    pub bindings: Vec<InputBinding>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct InputSeedPlan {
    pub actions: Vec<InputSeedAction>,
    pub binding_count: usize,
}
```

`godot::global::Key` in godot-rust 0.5.6 derives only `Copy, Clone, Eq, PartialEq, Hash` (no `Debug`), so `InputBinding`/`InputSeedAction`/`InputSeedPlan` intentionally do **not** derive `Debug`; tests must compare fields individually (`assert!(binding.key == Key::A)`, `assert!(binding.modifiers == ...)`) instead of `assert_eq!` on `InputBinding`/`InputSeedPlan` values.

```rust
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ClickDragThresholds {
    pub drag_tolerance_px: i64,
    pub drag_tolerance_ms: i64,
    pub drag_tolerance_3d: i64,
    pub double_click_ms: i64,
}
```

- `pub fn from_input_defaults(table: &lc_data::InputDefaultsTable) -> Result<Self, InputControllerError>`: validate all four fields `>= 0` else `NegativeTolerance`; copy fields.

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputDefaultsConfig {
    pub thresholds: ClickDragThresholds,
    pub prefer_selection_modifier: String,
    pub default_use_alternate_mouse: bool,
    pub right_mouse_scroll_with_alternate_mouse: bool,
}
```

- `pub fn from_input_defaults(table: &lc_data::InputDefaultsTable) -> Result<Self, InputControllerError>`: thresholds from above; if `prefer_selection_modifier.trim().is_empty()` → `EmptySelectionModifier`; parse it through `parse_input_modifiers` (propagate `UnsupportedModifier`/`DuplicateModifier`); if parsed `is_empty()` → `EmptySelectionModifier`; preserve original string; copy booleans.

### 1.3 Parsing helpers

```rust
pub fn parse_input_modifiers(mods: &str) -> Result<InputModifiers, InputControllerError>
```

- `mods.trim().is_empty()` ⇒ all false.
- Split on `'+'`; each token trimmed + ASCII uppercased; empty token ⇒ `UnsupportedModifier`; `"CTRL"`/`"SHIFT"`/`"ALT"`/`"META"` set the corresponding flag; any other ⇒ `UnsupportedModifier`; setting an already-set flag ⇒ `DuplicateModifier`. Order independent.

```rust
pub fn parse_input_key(key_name: &str) -> Result<godot::global::Key, InputControllerError>
```

- Normalize `trim()` + ASCII uppercase. Accept exact names:
  - `A`..=`Z`, `0`..=`9`, `F1`..=`F12`, `UP`, `DOWN`, `LEFT`, `RIGHT`, `HOME`, `END`, `PAGEUP`, `PAGEDOWN`, `ESCAPE`, `ENTER`, `SPACE`, `TAB`, `BACKSPACE`, `INSERT`, `DELETE`, `MINUS`, `EQUAL`, `PERIOD`, `COMMA`, `SLASH`, `SEMICOLON`, `APOSTROPHE`, `BRACKETLEFT`, `BRACKETRIGHT`, `BACKSLASH`.
  - Map to exact `godot::global::Key` variants: letters `Key::A`..`Key::Z`; digits `Key::KEY_0`..`Key::KEY_9`; function keys `Key::F1`..`Key::F12`; named variants `Key::UP`, `Key::ESCAPE`, `Key::PAGEUP`, `Key::EQUAL`, etc.
  - Anything else (including empty, `"KEY_A"`, `"F13"`, `"UNKNOWN"`) ⇒ `UnsupportedKey`.

```rust
pub fn build_input_seed_plan(table: &lc_data::InputDefaultsTable) -> Result<InputSeedPlan, InputControllerError>
```

- `schema_version` must equal `INPUT_DEFAULTS_SCHEMA_VERSION` else `InvalidSchemaVersion`.
- `actions` empty ⇒ `EmptyActions`.
- Iterate `table.actions` (`BTreeMap` order): action name trim empty ⇒ `EmptyActionName`; bindings empty ⇒ `EmptyActionBindings`; for each binding parse key and mods (key first, then mods); track duplicate chords in `BTreeSet<(String, InputModifiers)>` using normalized key name `binding.key.trim().to_ascii_uppercase()` + modifiers; second occurrence ⇒ `DuplicateBinding`. Preserve action and binding order; `binding_count = sum bindings.len()`.

### 1.4 Click-vs-drag classification

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PointerGesture {
    Click,
    Drag,
}
```

- `pub const fn name(self) -> &'static str` ⇒ `"Click"` / `"Drag"`.
- `pub fn from_name(name: &str) -> Result<Self, InputControllerError>` exact names else `InvalidPointerGesture`.

```rust
pub fn classify_click_or_drag(
    dx: i64,
    dy: i64,
    elapsed_ms: i64,
    thresholds: ClickDragThresholds,
) -> Result<PointerGesture, InputControllerError>
```

- First reject any negative threshold field ⇒ `NegativeTolerance`; then `elapsed_ms < 0` ⇒ `NegativeElapsed`.
- Mirrors legacy `Mouse::isClick` (`Core/GameEngine/Source/GameClient/Input/Mouse.cpp:390-407`): Click iff `elapsed_ms <= drag_tolerance_ms` AND squared distance `<= drag_tolerance_px^2`; otherwise Drag. Use overflow-safe `u128` magnitude arithmetic on `dx.unsigned_abs()` / `dy.unsigned_abs()` (i64::MIN must not panic); do not use `i128` multiplication where the sum of two i64::MIN squares could exceed `i128::MAX`. Exact boundary is Click (strict `>` for Drag).

### 1.5 Input mode, button, routing

```rust
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum InputMode {
    #[default]
    Normal,
    Placement,
    TargetPower,
}
```

- `pub const fn name(self) -> &'static str` ⇒ `"Normal"` / `"Placement"` / `"TargetPower"`.
- `pub fn from_name(name: &str) -> Result<Self, InputControllerError>` exact else `InvalidInputMode`.
- `pub const fn is_modal(self) -> bool` (Placement/TargetPower true).

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Left,
    Right,
}
```

- `name` ⇒ `"Left"` / `"Right"`; `from_name` exact else `InvalidPointerButton`.

```rust
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum InputRouteDecision {
    Gui,
    ModalConfirm,
    ModalCancel,
    SelectWorld,
    ContextOrder,
    Deselect,
    BoxSelect,
    CameraScroll,
    #[default]
    None,
}
```

- `pub const fn name(self) -> &'static str` exact variant names (`"Gui"`, `"ModalConfirm"`, …, `"None"`).

```rust
pub fn resolve_pointer_route(
    gui_hovered: bool,
    mode: InputMode,
    button: PointerButton,
    gesture: PointerGesture,
    use_alternate_mouse: bool,
    right_mouse_scroll_with_alternate_mouse: bool,
) -> InputRouteDecision
```

1. If `gui_hovered` ⇒ `Gui` (absolute highest priority, all modes/buttons/gestures).
2. `camera_scroll = gesture == Drag && button == Right && (!use_alternate_mouse || right_mouse_scroll_with_alternate_mouse)`.
3. If `mode.is_modal()`:
   - `(Left, Click)` ⇒ `ModalConfirm`;
   - `(Right, Click)` ⇒ `ModalCancel`;
   - `(Right, Drag)` ⇒ if `camera_scroll` { `CameraScroll` } else { `None` };
   - all other combos (including Left Drag) ⇒ `None`.
4. Normal mode:
   - Drag: Left ⇒ `BoxSelect`; Right ⇒ if `camera_scroll` { `CameraScroll` } else { `None` }.
   - Click + `use_alternate_mouse == true`: Left ⇒ `SelectWorld`; Right ⇒ `ContextOrder`.
   - Click + `use_alternate_mouse == false`: Left ⇒ `ContextOrder`; Right ⇒ `Deselect`.
GUI always wins. Modal clicks beat alternate-mouse ordering. Mirrors PLAN.md §9.3.

---

## 2. Godot `InputController` Node in `input_controller.rs`

```rust
#[derive(GodotClass)]
#[class(base=Node)]
pub struct InputController {
    config: Option<InputDefaultsConfig>,
    input_mode: InputMode,
    seeded_action_count: usize,
    seeded_binding_count: usize,
    last_error: String,
    base: Base<Node>,
}
```

- `INode::init` initializes `config = None`, `input_mode = InputMode::Normal`, counts `0`, `last_error = ""`.
- Helpers: on error set `last_error = err.to_string()`; on success clear `last_error`; getters do not mutate `last_error`. Methods return `GString` for strings; invalid operation returns empty `GString::from("")` and sets `last_error` (never panics).
- Borrow discipline: clone `InputDefaultsTable` from scoped `catalog.bind()` and drop borrow before mutating self.

```rust
#[func]
pub fn configure_from_catalog(&mut self, catalog: Gd<DataCatalog>) -> bool
```

1. Scoped catalog `bind()` clone `input_defaults` table; `None` ⇒ `MissingDatabase`.
2. Validate `config` + seed plan BEFORE mutating `InputMap`; any error sets `last_error`, returns `false`, leaves previous config/counts/mode/`InputMap` untouched.
3. Seed Godot `InputMap`: for each plan action in order, if `InputMap::singleton().has_action` then `erase_action` (idempotent rebind), `add_action`; for each binding create `InputEventKey::new_gd()`, set keycode and ctrl/shift/alt/meta pressed flags, add event in binding order. (Leave pressed/echo defaults; only keycode + modifier flags.)
4. Success: store config, action_count, binding_count; set `input_mode = Normal`; clear error; return `true`.

Exact Godot methods (`#[func]`):

- `is_configured() -> bool`
- `get_seeded_action_count() -> i64`
- `get_seeded_binding_count() -> i64`
- `get_drag_tolerance_px() -> i64`
- `get_drag_tolerance_ms() -> i64`
- `get_drag_tolerance_3d() -> i64`
- `get_double_click_ms() -> i64` (0 when unconfigured)
- `get_prefer_selection_modifier() -> GString` (`""` unconfigured)
- `get_default_use_alternate_mouse() -> bool`
- `get_right_mouse_scroll_with_alternate_mouse() -> bool` (false unconfigured)
- `classify_pointer(&mut self, dx: i64, dy: i64, elapsed_ms: i64) -> GString`: require config else `NotConfigured` → empty; call pure classifier; success returns gesture name and clears error; error returns empty + sets error.
- `set_input_mode(&mut self, mode_name: GString) -> bool`: parse exact name; error leaves mode unchanged; success sets mode + clears error.
- `get_input_mode() -> GString`
- `is_modal_mode() -> bool`
- `cancel_modal_mode(&mut self) -> bool`: set Normal + clear error, return `true`.
- `route_pointer_action(&mut self, gui_hovered: bool, button: GString, gesture: GString) -> GString`: error precedence require config (`NotConfigured`) → parse button (`InvalidPointerButton`) → parse gesture (`InvalidPointerGesture`); call pure route using stored mode + flags; success returns decision name and clears error; error returns empty + sets error, no state mutation.
- `get_last_error() -> GString`

---

## 3. Scene integration (`godot/scenes/Main.tscn`)

Add exactly `[node name="InputController" type="InputController" parent="."]` as a direct child of `Main` after `SelectionController` and before `CameraRig`; keep `Main`, `SimRoot`, `StatusLabel`, `MapView`, `ViewSync`, `SelectionController`, `CameraRig`, `Camera3D` entries intact.

---

## 4. Headless gate (`Tests/godot_e2e/phase2_input_controller.gd`) & driver (`scripts/run_godot_phase2_input_controller_gate.py`)

### 4.1 Driver (`scripts/run_godot_phase2_input_controller_gate.py`)

Mirror `scripts/run_godot_phase2_selection_gate.py` structure/classes/CLI (`--godot`, `--keep-temp`, `Phase2InputControllerGateError`, `native_library_name`, `find_godot`, `_find_error_lines`, `_run_step`, `prepare_project`, `run_gate`, `main`; pure stdlib; temp prefix `lc_phase2_input_controller_gate_`; no `--import`; writes `.godot/extension_list.cfg` with exact `"res://LiberatedCommander.gdextension\n"`; error prefix `phase2 input controller gate error:`; required marker `PHASE2_INPUT_CONTROLLER_PASS:`; error markers include `"PHASE2_INPUT_CONTROLLER_FAIL:"`). Differences: `prepare_project` copies `project.godot`, `LiberatedCommander.gdextension`, `icon.png`, `GODOT_DIR/scenes`, `bin/<native_library_name()>`, fixture `data/`, and copies the gate script to `tests/phase2_input_controller.gd`; **no** `shaders/` directory and **no** synthetic model scenes required.

### 4.2 Gate sequence (`phase2_input_controller.gd`)

The gate extends `SceneTree` and drives steps from `_process(delta)` returning `false`/`true` exactly like `phase2_selection.gd`; it never calls `set_process(`.

1. `_initialize`: load `res://scenes/Main.tscn`, instantiate/add; verify `SimRoot`, `StatusLabel`, `MapView`, `ViewSync`, `SelectionController`, `InputController`, `CameraRig`, `Camera3D` exist. Assert `InputController` exposes 18 methods: `configure_from_catalog`, `is_configured`, `get_seeded_action_count`, `get_seeded_binding_count`, `get_drag_tolerance_px`, `get_drag_tolerance_ms`, `get_drag_tolerance_3d`, `get_double_click_ms`, `get_prefer_selection_modifier`, `get_default_use_alternate_mouse`, `get_right_mouse_scroll_with_alternate_mouse`, `classify_pointer`, `set_input_mode`, `get_input_mode`, `is_modal_mode`, `cancel_modal_mode`, `route_pointer_action`, `get_last_error`. Create loaded + unloaded `DataCatalog` (`load_data("res://data")`). Load debug scenario into `SimRoot` (`load_debug_scenario_from_catalog(catalog, "dustbowl_valley") == true`) and pause immediately.
   - Initial: getters default (`is_configured() == false`, counts 0, thresholds 0, prefer `""`, booleans false, mode `"Normal"`, `is_modal_mode() == false`, error `""`).
   - Unconfigured: `classify_pointer(0,0,0) == ""` and error `"input controller is not configured"`; `route_pointer_action(false, "Left", "Click") == ""` same error.
   - `InputMap.has_action("attack_move") == false`.
   - `configure_from_catalog(unloaded) == false`, error nonempty, counts 0/0, still unconfigured.
2. Configure loaded catalog: `configure_from_catalog(loaded) == true`; counts 63/66; thresholds 8/100/12/500; prefer `"SHIFT"`; default_use_alternate_mouse true; right_mouse_scroll_with_alternate_mouse true; error `""`.
   - Seed checks: all 63 fixture action names exist in `InputMap`; exactly 66 total events across those actions; 2 events each for `camera_zoom_in`, `camera_zoom_out`, `idle_worker_next` and 1 for every other action.
   - Spot-check exact keycodes/modifier flags:
     - `attack_move` [KEY_A no mods]
     - `camera_zoom_in` [KEY_EQUAL, KEY_PAGEUP] both no mods
     - `camera_zoom_out` [KEY_MINUS, KEY_PAGEDOWN]
     - `select_all_army` [KEY_A ctrl only]
     - `bookmark_1_save` [KEY_F5 shift only]
     - `group_3_assign` [KEY_3 ctrl only]
     - `group_3_add` [KEY_3 shift only]
     - `group_3_select` [KEY_3 no mods]
     - `idle_worker_next` [KEY_PERIOD no mods, KEY_I ctrl only]
     - `pause_menu` [KEY_ESCAPE]
     - `camera_down` [KEY_DOWN]
     - `camera_left` [KEY_LEFT]
     - `view_last_radar_event` [KEY_SPACE]
     - `toggle_hud` [KEY_F9]
     - `camera_reset` [KEY_HOME]
     - `chat_all` [KEY_ENTER]
     - `camera_rotate_left` [KEY_Q]
     - `evacuate` [KEY_D]
     - `force_attack` [KEY_F]
     - `guard` [KEY_G]
     - `stop` [KEY_S]
     - `scatter` [KEY_X]
     - `view_command_center` [KEY_H]
     - `select_builder_next` [KEY_B]
     - `select_matching` [KEY_W]
   - Idempotent reconfigure: `configure_from_catalog(loaded) == true` leaves counts 63/66 and `camera_zoom_in` still exactly 2 events `EQUAL`/`PAGEUP`.
   - Failed reconfigure with unloaded catalog returns false, error nonempty, leaves counts/thresholds and `InputMap` unchanged. Subsequent valid reconfigure clears error.
3. Pointer classification:
   - Click at `(0,0,0)`, `(8,0,0)`, `(0,8,100)`, `(5,6,100)`.
   - Drag at `(8,1,0)`, `(-8,-1,50)`, `(0,0,101)`, `(7,7,100)`.
   - Negative elapsed returns `""` with error `"negative elapsed time"`, then valid call clears error.
4. Mode: initial Normal; `set_input_mode("Placement") == true` → getter/`is_modal_mode()` true; invalid `"Bogus"` returns false → error `"invalid input mode"`, mode remains Placement; `cancel_modal_mode() == true` → Normal, `is_modal_mode() == false`, error `""`; `set_input_mode("TargetPower") == true`; `set_input_mode("Normal") == true`.
5. Routing under fixture flags (alternate=true, scroll=true):
   - Normal: Left Click ⇒ `SelectWorld`; Right Click ⇒ `ContextOrder`; Left Drag ⇒ `BoxSelect`; Right Drag ⇒ `CameraScroll`; `gui_hovered == true` wins for Left/Right Click/Drag ⇒ `Gui`.
   - Placement: Left Click ⇒ `ModalConfirm`; Right Click ⇒ `ModalCancel`; Left Drag ⇒ `None`; Right Drag ⇒ `CameraScroll`; `gui_hovered == true` ⇒ `Gui`.
   - TargetPower: same Left/Right Click confirm/cancel and GUI priority.
   - Invalid `button "Middle"` ⇒ `""` error `"invalid pointer button"`; invalid `gesture "Hold"` ⇒ `""` error `"invalid pointer gesture"`; valid call clears error.
6. Cleanup: `queue_free()` unloaded catalog, loaded catalog, main (guarded with `is_instance_valid`), wait 3 frames; print `PHASE2_INPUT_CONTROLLER_PASS: input seeding, click/drag thresholds, and pointer routing verified`; `quit(0)`; return true. Any failed assertion calls `_fail(msg)` setting `_failed=true`, printing `PHASE2_INPUT_CONTROLLER_FAIL: <msg>`, `quit(1)`, returning true.

### 4.3 Python tests (`test_phase2_input_controller_gate.py`, 6 tests, pure stdlib, zero skips)

1. `test_find_godot_and_error_lines`: bogus explicit path raises `Phase2InputControllerGateError`; temp file resolves; `native_library_name()` matches `os.name`; `_find_error_lines("ok\nERROR: x\nPHASE2_INPUT_CONTROLLER_FAIL: y\nwarn")` length 2.
2. `test_prepare_project_copies_fixture_data_scenes_and_script`: with patched module globals (fake `GODOT_DIR` temp project with `project.godot`, `.gdextension`, `icon.png`, `scenes/Main.tscn` including `type="InputController"`, `bin/<native_library_name()>`; `GATE_SCRIPT_SOURCE`; `FIXTURE_DATA_DIR`), call `prepare_project`; assert copied `data/maps/dustbowl_valley.data`, `scenes/Main.tscn`, `tests/phase2_input_controller.gd`, `.godot/extension_list.cfg` exact content, and no `tests/models` requirement; missing library raises.
3. `test_run_step_normalizes_failures_and_timeouts`: mock `subprocess.run` return 0/`ERROR:` raises; clean 0 returns; `TimeoutExpired` raises; `OSError` raises.
4. `test_main_error_path_returns_nonzero_no_traceback`: invalid `--godot` path -> `main(...) == 1`, stderr contains `phase2 input controller gate error:`, no `Traceback`.
5. `test_gate_script_contract_and_ci_registration`: assert gate/driver/CI/Main.tscn contracts from §2–§4 (`InputController` 18 method names, `PHASE2_INPUT_CONTROLLER_PASS:`, `PHASE2_INPUT_CONTROLLER_FAIL:`, no `set_process(` in GDScript, no `"--import"` in driver, CI module id + gate step ordering after `run_godot_phase2_selection_gate.py`, exact Main.tscn node needles including `[node name="InputController" type="InputController" parent="."]`); neither `std::fs` nor `fs::` in `input_controller.rs`; SPDX headers in new files.
6. `test_run_gate_marker_rejection_cleanup_and_keep_temp`: patch `prepare_project`/`tempfile.mkdtemp`/`_run_step`: missing marker raises and removes owned temp; marker present returns 0 and removes temp; `keep_temp=True` keeps; command has `--headless`, `--path`, `--script` and not `--import`; `work_root` existing regular file raises.

---

## 5. Required Rust unit tests appended in `input_controller.rs` (10 new: `303 -> 313`)

Use `include_bytes!("../../lc-data/tests/fixtures/data/input_defaults.data")` (no `std::fs`), parse with `serde_json::from_slice::<lc_data::InputDefaultsTable>`; tests return `Result<(), String>`; no `unwrap`/`expect`; use `super::*`. Helper `fixture_input_defaults() -> Result<lc_data::InputDefaultsTable, String>`. Because `godot::global::Key` has no `Debug`, never pass `Key`/`InputBinding`/`InputSeedAction`/`InputSeedPlan` to `assert_eq!`; assert keys/modifiers/fields individually with `assert!`.

1. `config_fixture_exact_thresholds_booleans_modifier`: fixture config exact thresholds `8/100/12/500`, booleans true/true, modifier `"SHIFT"` parsed non-empty with ctrl false/shift true/alt false/meta false.
2. `seed_plan_fixture_counts_and_bindings`: fixture seed plan 63 actions / 66 bindings; exact bindings listed in §4.2 spot-checks (including `camera_zoom_in`/`camera_zoom_out`/`idle_worker_next` 2 events); plan order sorted first/last action names.
3. `parse_input_key_and_modifiers`: all 40 fixture distinct keys mapped; normalization/trim/lowercase accepted; reject `""`, `"KEY_A"`, `"F13"`, `"UNKNOWN"`; `parse_input_modifiers` none/CTRL/SHIFT/ALT/META/combined order-independent/duplicate/malformed/unknown.
4. `build_input_seed_plan_rejects_invalid_inputs`: rejects invalid schema, empty actions, empty action name, empty binding list, unsupported key, unsupported/duplicate modifiers, duplicate chord (same normalized key+mods within/across actions) with exact error variants/Display.
5. `input_defaults_config_rejects_invalid`: negative values of each of 4 tolerance fields → `NegativeTolerance`; empty/whitespace and invalid and duplicate prefer modifier; exact Display for `MissingDatabase`/`NotConfigured`/`NegativeTolerance`/`EmptySelectionModifier`.
6. `classify_click_or_drag_boundaries`: Click at `(0,0)`, `(8,0)`, `(0,8)`, `(5,6)` with `8px`/`100ms`; Drag at `(8,1)`, `(-8,-1)`, `(7,7)`; boundary exact `8px`/`100ms` is Click; `PointerGesture::name` exact.
7. `classify_overflow_negative_zero_thresholds`: `i64::MIN`/`i64::MAX` dx/dy, elapsed `i64::MAX`, negative elapsed ⇒ `NegativeElapsed`, negative thresholds ⇒ `NegativeTolerance`, zero thresholds boundary; exact error Display; `PointerGesture::from_name`.
8. `input_mode_button_route_names_and_defaults`: `InputMode`/`PointerButton`/`PointerGesture` names + `from_name`/`Default`/error Display coverage; `InputRouteDecision` names only (`InputRouteDecision::None` default); default `InputMode::Normal`.
9. `resolve_pointer_route_normal_matrix`: normal-mode matrix for alternate true/false × scroll true/false × Left/Right × Click/Drag.
10. `resolve_pointer_route_gui_modal_priority_and_error_display`: GUI priority + modal Placement/TargetPower priority (confirm/cancel/left-drag none/right-drag scroll rule) and Gui beats modal; also error Display for `InvalidInputMode`/`InvalidPointerButton`/`InvalidPointerGesture`.

---

## 6. Machine gate expectations

After implementation and after any review fixes:
1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `py -3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json`
4. `cargo test --workspace` (**>= 313 passed, 0 failed, 0 ignored**; 10 new `lc-gdext` tests; 303 prior unchanged)
5. `cargo test --workspace --release` (**313 passed, 0 failed, 0 ignored**)
6. `py -3 scripts/run_godot_phase2_input_controller_gate.py` — PASS (`PHASE2_INPUT_CONTROLLER_PASS:` headless fixture run)
7. `py -3 scripts/ci_phase0.py` — PASS (`CI PHASE 0 PASSED (all self-contained checks green).`; cargo 313/313; `godot_port` Python tests 0 skips including new module; Godot E2E + PCK Phase 1 + camera + map-view + view-sync + selection + new input-controller gates PASS)
8. `git diff --stat` touches only the 7 allowed paths; `crates/lc-sim`/`lc-data`/`lc-math`/`lc-net`/`lc-soak`/`camera_rig.rs`/`map_view.rs`/`view_sync.rs`/`data_catalog.rs`/`selection.rs` unchanged; `SNAPSHOT_FORMAT_VERSION == 12`; existing tests unchanged; `LICENSE.md` diff empty; no forbidden trademarks.
