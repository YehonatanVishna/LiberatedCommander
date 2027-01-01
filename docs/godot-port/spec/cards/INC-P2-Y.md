# Spec Card `INC-P2-Y` — WorldInput Context-Order Issuance into `SimRoot` Command Queue

- **id:** `INC-P2-Y`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat & Debug Playable View)
- **title:** Convert resolved `WorldInput` context orders into deterministic `SimCommand` order submissions on `SimRoot`, expose read-only sim order/brain inspection for the debug gate, and attach order-ready brains to the four-entity debug scenario
- **depends_on:** `INC-P2-X` (`SimCommand` order variants + `order_*` constructors + phase-1 `dispatch_unit_order`), `INC-P2-W` (`WorldInput` context-order resolution and route dispatch), `INC-P2-U` (`SelectionController` selected slots / cached context target), `INC-P2-T` (`build_debug_world` four-entity debug fixture), `INC-P2-K` (`BrainColumns` / `BrainOrder`)
- **non-goals:** **no** new `SimCommand` variants and **no** `lc-sim` snapshot/hash/phase-order changes (`SNAPSHOT_FORMAT_VERSION` stays `12`); **no** formation spreading, spawning, production, capture, repair, garrison, transport, dock, harvest, stop/guard input hotkeys (`Stop`/`Guard` commands remain constructible in `lc-sim` but are not mapped from `ContextOrderKind`), cursors, overlays, keyboard/camera edge-scroll, selection highlights, or Godot node layout changes; **no** change to `SelectionController::resolve_context` resolution logic, `InputController` routing, `CameraRig`, `MapView`, `ViewSync` visual logic, `DataCatalog`, or `WorldInput` picking/raycast/camera behavior; **no** new headless gate driver or CI registration (extend the existing `phase2_world_input` gate); **no** edits to existing `lc-gdext` unit tests or existing `p2a..p2x` Rust tests; **no** changes to `lc-data`/`lc-math`/`lc-net`/`lc-soak`, `Cargo.toml`/`Cargo.lock`, `scripts/**`, `godot/**`, or `tools/**` other than the allowed Python contract test.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-gdext/src/context_orders.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; pure presentation-layer conversion/validation helpers + 8 `#[cfg(test)]` unit tests; no `std::fs`).
2. `crates/lc-gdext/src/lib.rs` (**EDIT** — `mod context_orders;`, re-export all new public items, add `SimRoot` `issue_context_order` + read-only order/brain getter `#[func]` methods; existing methods unchanged).
3. `crates/lc-gdext/src/world_input.rs` (**EDIT** — add imports and update `dispatch_context_order` to submit the resolved context order to `SimRoot` after successful resolution; existing pure helpers/tests unchanged).
4. `crates/lc-gdext/src/view_sync.rs` (**EDIT** — `build_debug_world` attaches `BrainSlotSnapshot`s for all 4 slots; add 1 new unit test; existing tests unchanged).
5. `crates/lc-sim/src/world.rs` (**EDIT** — add read-only `pub const fn applied_commands(&self) -> u64` and `pub const fn rejected_commands(&self) -> u64` accessors after `pending_commands`; append 1 unit test `world_command_count_getters_match_snapshot`; no snapshot/hash/phase/behavior changes).
6. `docs/godot-port/SIM_INVARIANTS.tsv` (**EDIT** — update only the `test_ids` cells of existing rows `SI-W-006` and `SI-W-007` by appending `,world_command_count_getters_match_snapshot`; no new rows; preserve header, row order, 11 tab-separated columns, pure LF, trailing newline, and existing test ids).
7. `Tests/godot_e2e/phase2_world_input.gd` (**EDIT** — extend existing headless gate with new `SimRoot` method checks, pending/applied/rejected assertions around the existing context-order clicks, and two tick-wait phases verifying queued order dispatch and stored brain orders; existing checks/behavior preserved).
8. `tools/asset_gen/tests/godot_port/test_phase2_world_input_gate.py` (**EDIT** — extend existing contract needles/path list for the new gate and `context_orders.rs`; no new test module).

## NEVER-EDIT / locked files

- `LICENSE.md`, `docs/godot-port/LOCKED_ORACLES.json`, `docs/godot-port/oracles/**`, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this already-committed card), `docs/godot-port/BEHAVIOR_PARITY.tsv`.
- `Cargo.toml`, `Cargo.lock`, `crates/lc-data/**`, `crates/lc-math/**`, `crates/lc-net/**`, `crates/lc-soak/**`.
- All other `crates/lc-gdext/src/*.rs` (`camera_rig.rs`, `data_catalog.rs`, `input_controller.rs`, `map_view.rs`, `selection.rs`) and all `crates/lc-sim/src/{brain,clock,combat,components,death,entity,execution,locomotor,map_load,motion,orders,partition,path_grid,path_ops,pathfinder,physics,projectile,shroud,turret,weapon}.rs`.
- All existing `crates/lc-sim/tests/**`, `crates/lc-sim/src/world.rs` existing tests.
- `scripts/**`, `godot/**`, `tools/**` except `tools/asset_gen/tests/godot_port/test_phase2_world_input_gate.py`.

## Hard rules (machine gates enforce)

- **Subagents MUST NOT run `git`, `cargo`, `rustc`, `rustfmt`, `clippy`, or `godot`.** Orchestrator runs all builds/tests/formatting/commits serially (Rule 2).
- `lc-sim` non-test code keeps zero floats, zero `HashMap`/`HashSet`, zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`, zero `std::fs`, zero `.unwrap()`/`.expect(` (Rules 9–12). `lc-gdext` presentation code may use `f64`/`f32` only at the Godot boundary; no `std::fs` in new code/tests.
- Avoid raw `as` casts where typed conversions work (`u32::try_from`, `i32::try_from`, `usize::try_from`, `i64::from`, `f64::from`); the single float→raw boundary conversion in `world_coord_to_raw` may use a guarded `as i32` after explicit finite/range validation. Clippy `-D warnings` must be clean on all targets (watch `too_many_arguments` — `SimRoot::issue_context_order` has self + 6 parameters = 7 total; `manual_unwrap_or`; `redundant_closure`; `unused_imports`; `needless_borrow`; `float_cmp` if enabled by defaults not).
- SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` at top of every new Rust file. Pure LF, no trailing whitespace, `cargo fmt --all -- --check` clean. No `todo!()`/`unimplemented!()`/dummy success/paragraph excuse comments (Rules 6, 7, 28).
- Snapshot totality (Rule 32) and enum stability (Rule 16): no `SimCommand`, snapshot DTO, canonical hash, or phase-order changes; `SNAPSHOT_FORMAT_VERSION == 12`; existing world hashes unchanged for identical inputs except `build_debug_world` (which gains brains in its constructed snapshot by design).
- No silent failure (Rule 8): `WorldInput::dispatch_context_order` must return `false` and populate `WorldInput.last_error` (copying `SimRoot.get_last_error()`) whenever resolved-order submission fails; a successful `None` resolution is a no-op success with an empty error and **zero** enqueued commands.
- Tests must not be tautological: expected commands, raw coordinates, error strings, and brain orders are independent literals; negative tests have positive counter-cases; no `.unwrap()`/`.expect(` in new tests; Rust unit tests return `Result<(), String>` and use `.map_err(|e| e.to_string())?`.
- Every string asserted by the gate is part of the contract below; do not substitute synonyms.

## Clean-room / spec references

- `PLAN.md` §6.2 ("Presentation (`lc-gdext`) and networking (`lc-net`) ... can only submit `PlayerCommand`s into the tick-drain queue"), §7.1 (`PlayerCommand` enum `Move`, `Attack`, `AttackMove`, `Stop`, `Guard`), §7.2 phase 1 ("Drain due commands ... validate player alive, ownership of target entities ... command legality → apply or reject").
- `PORTING.md` §1 (`PlayerCommand` enters drained at tick phase 1; AI/player share validation).
- `crates/lc-gdext/src/selection.rs`: `ContextOrderKind` (`None`, `Move`, `Attack`, `ForceAttack`, `AttackMove`, `Repair`, `Capture`, `Garrison`, `EnterTransport`, `Dock`, `Harvest` + `name()`), `resolve_context` contract, `get_selected_slots`, `get_context_target_slot`, `get_context_kind`.
- `crates/lc-gdext/src/world_input.rs`: `dispatch_context_order`, `terrain_target_at`, `catalog_handle`, `local_player`, `last_pick_slot`, `last_target`, `last_error`.
- `crates/lc-sim/src/world.rs`: `SimCommand::{order_move, order_attack_move, order_attack, order_stop, order_guard}`, `World::enqueue_command`, `World::pending_commands`, phase-1 `dispatch_unit_order` validation semantics, `World::live_entities`, `World::entity_owner`, `World::entity_template_index`, `World::entity_brain`, `World::treasury_credits`.
- `crates/lc-sim/src/brain.rs`: `BrainOrder` (`Idle`/`MoveTo`/`AttackMove`/`AttackTarget`/`Guard`), `BrainOrder::as_str()`, `BrainConfig`, `BrainConfigSnapshot`, `BrainOrderSnapshot`, `BrainSlotSnapshot`, `BRAIN_DEFAULT_VISION_RANGE_RAW`, `BRAIN_DEFAULT_GUARD_RANGE_RAW`.
- `crates/lc-gdext/src/selection.rs::object_template_by_index` (0-based sorted template lookup; `kind_of` contains `"SELECTABLE"`).
- `REVIEW_RULES.md`: Rules 2, 3, 5, 6, 7, 8, 9, 10, 12, 13, 14, 17, 18, 28, 29, 32.

---

## 1. New module `crates/lc-gdext/src/context_orders.rs`

SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; add `use std::collections::BTreeSet;`, `use lc_data::ObjectsTable;`, `use lc_math::{Fixed, FixedVec2};`, `use lc_sim::{EntityId, SimCommand, World};`, and `use crate::selection::{ContextOrderKind, object_template_by_index};` (only import what is used).

### 1.1 Public constants & error type

```rust
pub const ORDER_COORD_SCALE: f64 = 65_536.0;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ContextOrderError {
    UnknownKind,
    UnsupportedKind,
    InvalidPlayer,
    NoUnits,
    InvalidCoordinate,
    InvalidTarget,
    QueueFull,
}
```

Exact `Display` strings (and `impl std::error::Error for ContextOrderError {}`):
- `UnknownKind` → `"unknown context order kind"`
- `UnsupportedKind` → `"context order is not supported by simulation"`
- `InvalidPlayer` → `"invalid local player"`
- `NoUnits` → `"context order has no units"`
- `InvalidCoordinate` → `"context order target coordinate is invalid"`
- `InvalidTarget` → `"context order target is invalid"`
- `QueueFull` → `"simulation command queue is full"`

### 1.2 Pure helpers

```rust
pub fn parse_context_order_kind(name: &str) -> Option<ContextOrderKind>
```
Exact, case-sensitive match on the 11 `ContextOrderKind::name()` strings: `"None"`, `"Move"`, `"Attack"`, `"ForceAttack"`, `"AttackMove"`, `"Repair"`, `"Capture"`, `"Garrison"`, `"EnterTransport"`, `"Dock"`, `"Harvest"`. Any other string (including `""`, `"move"`, `"Stop"`, `"Guard"`, `"Force"`) → `None`.

```rust
pub fn world_coord_to_raw(value: f64) -> Option<i32>
```
- Return `None` if `!value.is_finite()`.
- `let scaled = value * ORDER_COORD_SCALE;` if `!scaled.is_finite()` return `None`.
- `let rounded = scaled.round();` (Rust `f64::round`: halves round away from zero, e.g. `1.5 -> 2.0`, `-1.5 -> -2.0`; `-0.0 -> -0.0`).
- Return `None` if `!rounded.is_finite() || rounded < f64::from(i32::MIN) || rounded > f64::from(i32::MAX)`.
- Return `Some(rounded as i32)` (guarded; `-0.0` yields `0`).

```rust
pub fn collect_controllable_slots(
    objects: &ObjectsTable,
    world: &World,
    selected_slots: &[u32],
    local_player: u32,
) -> Vec<u32>
```
Matches `resolve_context_order`'s controllable gate: iterate `world.live_entities()` (already ascending slot order); keep an entity iff (a) `selected_slots` contains its `id.slot()` (use `BTreeSet<u32>`), (b) `world.entity_owner(id) == Some(local_player)`, (c) `world.entity_template_index(id)` resolves via `object_template_by_index(objects, index)` and `template.kind_of.iter().any(|kind| kind == "SELECTABLE")`. Return slots ascending, unique (duplicates in input ignored).

```rust
pub fn live_unit_ids_for_slots(world: &World, slots: &[u32], local_player: u32) -> Vec<EntityId>
```
Iterate `world.live_entities()` ascending; keep iff slot is in `slots` (`BTreeSet<u32>`) and `world.entity_owner(id) == Some(local_player)`. No template/selectable filtering here (defensive live/owner filter only). Returns ascending `EntityId`s.

```rust
pub fn live_entity_for_slot(world: &World, slot: i64) -> Option<EntityId>
```
If `slot < 0` return `None`; otherwise find the first live entity in `world.live_entities()` with `i64::from(id.slot()) == slot` (out-of-range/negative/huge -> `None`).

```rust
pub fn build_context_order_command(
    kind: ContextOrderKind,
    player: u32,
    units: Vec<EntityId>,
    target_entity: Option<EntityId>,
    target_world: Option<(f64, f64)>,
) -> Result<Option<SimCommand>, ContextOrderError>
```
Exact precedence:
1. `ContextOrderKind::None` → `Ok(None)`.
2. Unsupported kinds `Repair`, `Capture`, `Garrison`, `EnterTransport`, `Dock`, `Harvest` → `Err(ContextOrderError::UnsupportedKind)` (regardless of `units` or targets).
3. `units.is_empty()` → `Err(ContextOrderError::NoUnits)`.
4. `Move` / `AttackMove`: require `target_world = Some((x, y))` and both `world_coord_to_raw(x)`/`world_coord_to_raw(y)` `Some`; otherwise `Err(ContextOrderError::InvalidCoordinate)`. Build `SimCommand::order_move(player, units, FixedVec2::new(Fixed::from_raw(x_raw), Fixed::from_raw(y_raw)))` / `SimCommand::order_attack_move(...)`.
5. `Attack` / `ForceAttack`: require `target_entity = Some(target)`; otherwise `Err(ContextOrderError::InvalidTarget)`. Both build `SimCommand::order_attack(player, units, target)` (`ForceAttack` has no separate sim command).

`build_context_order_command` does **not** validate player range, unit liveness/ownership, target liveness/hostility, or queue capacity; those are validated by `SimRoot` / phase-1 `dispatch_unit_order`.

---

## 2. `crates/lc-gdext/src/lib.rs` — module exports and `SimRoot` API

### 2.1 Module + re-exports

Add `mod context_orders;` alongside existing modules and re-export:
```rust
pub use context_orders::{
    ContextOrderError, ORDER_COORD_SCALE, build_context_order_command, collect_controllable_slots,
    live_entity_for_slot, live_unit_ids_for_slots, parse_context_order_kind, world_coord_to_raw,
};
```

Add the required imports in `lib.rs`: `use lc_sim::BrainOrder;` (for the `BrainOrder::{AttackTarget, MoveTo, AttackMove, Guard}` matches in the new getters) and `use context_orders::live_entity_for_slot;` (or fully-qualified `context_orders::live_entity_for_slot`; `mod context_orders;` must be declared). Avoid unused imports for clippy.

### 2.2 Read-only `SimRoot` getters (`#[godot_api] impl SimRoot`)

- `#[func] pub fn get_pending_command_count(&self) -> i64` → `i64::try_from(self.world.pending_commands()).unwrap_or(i64::MAX)`.
- `#[func] pub fn get_applied_command_count(&self) -> i64` → `i64::try_from(self.world.applied_commands()).unwrap_or(i64::MAX)`.
- `#[func] pub fn get_rejected_command_count(&self) -> i64` → `i64::try_from(self.world.rejected_commands()).unwrap_or(i64::MAX)`.
- `#[func] pub fn get_entity_brain_order(&self, slot: i64) -> GString` → if `live_entity_for_slot(&self.world, slot)` resolves to a live entity with an attached brain, `GString::from(brain.order().as_str())` (`"idle"`, `"move_to"`, `"attack_move"`, `"attack_target"`, `"guard"`); otherwise `GString::from("")`.
- `#[func] pub fn get_entity_brain_order_target_slot(&self, slot: i64) -> i64` → for `BrainOrder::AttackTarget(target)` return `i64::from(target.slot())`; otherwise `-1` (no brain, no live entity, or non-attack order).
- `#[func] pub fn get_entity_brain_order_target_x_raw(&self, slot: i64) -> i64` → for `MoveTo(p)` / `AttackMove(p)` / `Guard(p)` return `i64::from(p.x.to_raw())`; otherwise `0`.
- `#[func] pub fn get_entity_brain_order_target_y_raw(&self, slot: i64) -> i64` → for `MoveTo(p)` / `AttackMove(p)` / `Guard(p)` return `i64::from(p.y.to_raw())`; otherwise `0`.

### 2.3 Order issuance method

```rust
#[func]
pub fn issue_context_order(
    &mut self,
    kind: GString,
    unit_slots: PackedInt32Array,
    target_slot: i64,
    target_x: f64,
    target_y: f64,
    local_player: i64,
) -> bool
```

Exact precedence and behavior (must use 6 parameters after self):
1. Parse `kind` (`let kind_name = kind.to_string();` → `parse_context_order_kind(kind_name.as_str())`). `None` parse result → set `self.last_error = ContextOrderError::UnknownKind.to_string()`, return `false`.
2. If parsed kind is `ContextOrderKind::None` → `self.last_error.clear(); return true;` (no player/unit/target validation, zero enqueue).
3. Validate `local_player`: `u32::try_from(local_player)` must succeed **and** `self.world.treasury_credits(player).is_some()`; otherwise set `self.last_error = ContextOrderError::InvalidPlayer.to_string()`, return `false`.
4. Gather units: convert `unit_slots.as_slice()` (`&[i32]`) to `Vec<u32>` keeping only `u32::try_from(*raw).ok()` (dereference each `&i32`; negative entries ignored); call `live_unit_ids_for_slots(&self.world, &slots, player)`. Do not error here if empty; `build_context_order_command` returns `NoUnits` (after `UnsupportedKind`).
5. For `Attack`/`ForceAttack` only, resolve `target_entity = live_entity_for_slot(&self.world, target_slot)`; for `Move`/`AttackMove` (and unsupported kinds) pass `None`.
6. Call `build_context_order_command(parsed, player, units, target_entity, Some((target_x, target_y)))`. On `Err(error)` set `self.last_error = error.to_string()`, return `false`.
7. On `Ok(None)` (unreachable after step 2) clear `last_error`, return `true`. On `Ok(Some(command))`, call `self.world.enqueue_command(command)`: on `false` set `self.last_error = ContextOrderError::QueueFull.to_string()`, return `false`; on `true` clear `self.last_error`, return `true`.

No `SimCommand` is validated at enqueue time beyond the above; phase-1 `dispatch_unit_order` still validates liveness/ownership/brain/`can_move`/target hostility at the next tick and counts rejections.

---

## 3. `crates/lc-gdext/src/world_input.rs`

Only `dispatch_context_order` changes; keep all existing candidate collection, picking, terrain raycast, `force_attack` detection, sibling error precedence, and `last_route`/`last_pick_slot`/`last_target` behavior.

1. Pass cloned handles to `SelectionController::resolve_context`: `sel.bind_mut().resolve_context(sim.clone(), catalog.clone(), hovered_slot, has_terrain_target, i64::from(self.local_player), force_attack)` so `sim` and `catalog` remain usable afterward. Keep existing empty-resolution error propagation (`self.last_error = sel.bind().get_last_error().to_string(); return false;`).
2. After a non-empty resolution, capture from `SelectionController` (in one scoped `bind()`): `let selected_packed = sel_ref.get_selected_slots();` and `let target_slot = sel_ref.get_context_target_slot();`. Convert `selected_packed.as_slice()` to `Vec<u32>` via `u32::try_from(*raw).ok()` (ignore negative/invalid).
3. Under scoped borrows of `catalog` and `sim` (no borrow held across later mutable calls), call `collect_controllable_slots(&catalog_ref.database()?.objects, sim_ref.world(), &selected_slots, self.local_player)`. If the catalog database became unavailable, set `self.last_error = "data catalog has no loaded database".to_string()` and return `false` (defensive; already checked earlier this call).
4. Build `PackedInt32Array` of those controllable slots (`i32::try_from(slot).unwrap_or(0)`), then call `sim.bind_mut().issue_context_order(resolved, controllable_packed, target_slot, target_x, target_y, i64::from(self.local_player))` where `target_x`/`target_y` are the terrain target coordinates if `Some` else `0.0` (the kind `"None"` path passes them unused; for `Attack`/`ForceAttack` only `target_slot` is used).
5. If `issue_context_order` returns `false`, copy `sim.bind().get_last_error().to_string()` into `self.last_error` and return `false`; otherwise clear `self.last_error` and return `true` (still true for `"None"` with zero commands).

Import `collect_controllable_slots` from `crate::context_orders`. Keep the file's existing SPDX header/tests.

---

## 4. `crates/lc-gdext/src/view_sync.rs` — order-ready debug brains

In `build_debug_world`, after existing column setup, replace `snap.brains.slots = vec![None; 4];` with 4 attached `BrainSlotSnapshot`s (owner generation `1` for all four slots):
- `config`: `vision_range_raw: BRAIN_DEFAULT_VISION_RANGE_RAW`, `guard_range_raw: BRAIN_DEFAULT_GUARD_RANGE_RAW`, `auto_acquire: true`, `can_move: true`, `weapon_slot: 0`.
- `order`: slot `0` `Idle`; slot `1` `Idle`; slot `2` `MoveTo { x: 950 << 16, y: 900 << 16 }` (matching the existing slot-2 motion waypoint target so phase-5 navigation keeps the debug walk direction); slot `3` `Idle`.
- `acquired_target: None` for all four.

Extend the `lc_sim::{...}` import in `view_sync.rs` to include `BrainConfigSnapshot`, `BrainOrderSnapshot`, `BrainSlotSnapshot`, `BRAIN_DEFAULT_GUARD_RANGE_RAW`, and `BRAIN_DEFAULT_VISION_RANGE_RAW`; the new unit test also imports `WeaponSlotIndex`, `BrainOrder`, and `BrainConfig` as needed from `lc_sim`.

Do not change `snap.brains` length/ownership validation beyond this; `World::from_snapshot` validates the resulting snapshot. Existing `debug_world_builds...` assertions (initial motion waypoint/speed/turret hold) stay valid; `debug_world_steps_infantry_motion_and_preserves_holding_turret` must still pass (slot 2 continues moving +X with `y == 900 << 16`, speed `>= 65_536`, partition cell updated; slot 1 turret remains `Holding`, `hold_ticks == 55`, yaw/pitch unchanged). Add 1 new unit test `debug_world_attaches_order_ready_brains` asserting all 4 slots have attached brains with the exact config fields and slot orders (`0/1/3` `Idle`, slot `2` `MoveTo` with raw `(950 << 16, 900 << 16)` `acquired_target == None`).

---

## 5. `crates/lc-sim/src/world.rs` + `SIM_INVARIANTS.tsv`

Add read-only accessors near `pending_commands`:
```rust
pub const fn applied_commands(&self) -> u64 { self.applied_commands }
pub const fn rejected_commands(&self) -> u64 { self.rejected_commands }
```
No other production changes. Append unit test `world_command_count_getters_match_snapshot` in the existing `#[cfg(test)] mod tests`: fresh `World::new(42, 2, 100)` reports `0/0`; enqueue `GrantCredits { player: 0, amount: 5 }` and `SpendCredits { player: 9, cost: 1 }` (invalid player for 2 players); `step_tick()` once; assert `world.applied_commands() == 1`, `world.rejected_commands() == 1`, `world.pending_commands() == 0`, and both equal the fields in `world.to_snapshot()`.

`SIM_INVARIANTS.tsv`: only append `,world_command_count_getters_match_snapshot` to the `test_ids` cell of `SI-W-006` (`World.applied_commands`) and `SI-W-007` (`World.rejected_commands`); no new rows, no other cell edits.

---

## 6. Gate updates (`Tests/godot_e2e/phase2_world_input.gd` + Python contract test)

### 6.1 `phase2_world_input.gd`

Preserve all existing checks. Extend the method-existence list with the 8 new `SimRoot` methods:
`issue_context_order`, `get_pending_command_count`, `get_applied_command_count`, `get_rejected_command_count`, `get_entity_brain_order`, `get_entity_brain_order_target_slot`, `get_entity_brain_order_target_x_raw`, `get_entity_brain_order_target_y_raw`.

Add initial-state checks right after debug load: pending/applied/rejected all `0`; `get_entity_brain_order(0) == "idle"`, slot2 `"move_to"` with target x raw `950 * 65536`, target y raw `900 * 65536` (`int`/i64 comparison), slot1 `"idle"`; `get_entity_brain_order(99) == ""`, target slot `-1`, target x/y raw `0`. Keep `_sim.set_paused(true)`.

In `_step5_context_orders`:
- Before first right-click assert pending `0`.
- After the enemy `Attack` click assert pending `1`; after `ForceAttack` assert pending `2`; after ground `Move` assert pending `3`; after `AttackMove` assert pending `4`; after cleared-selection `None` assert pending remains `4` and `_wi.get_last_error() == ""`.
- Keep all existing route/pick/target/context/target-slot assertions unchanged.

Insert new step(s) after step 5 and before the existing camera-controls step:
1. Paused `SimRoot.issue_context_order` error-path checks (pending stays `4`, `rejected` stays `0`):
   - `issue_context_order("Bogus", PackedInt32Array([]), -1, 0.0, 0.0, 0)` → `false`, `get_last_error() == "unknown context order kind"`.
   - `issue_context_order("None", PackedInt32Array([]), -1, 0.0, 0.0, 9)` → `true`, error `""`, pending stays `4`.
   - `issue_context_order("Capture", PackedInt32Array([]), -1, 0.0, 0.0, 0)` → `false`, error `"context order is not supported by simulation"`.
   - `issue_context_order("Move", PackedInt32Array([]), -1, 700.0, 700.0, 0)` → `false`, error `"context order has no units"`.
   - `issue_context_order("Move", PackedInt32Array([0]), -1, NAN, 700.0, 0)` → `false`, error `"context order target coordinate is invalid"`.
   - `issue_context_order("Move", PackedInt32Array([0]), -1, 700.0, 700.0, 9)` → `false`, error `"invalid local player"`.
   - `issue_context_order("Attack", PackedInt32Array([0]), -1, 0.0, 0.0, 0)` → `false`, error `"context order target is invalid"`.
   - `issue_context_order("Attack", PackedInt32Array([0]), 99, 0.0, 0.0, 0)` → `false`, error `"context order target is invalid"`.
2. Drain the 4 queued commands: unpause, wait ~8 process frames with `OS.delay_msec(35)` pacing (like the view-sync gate), pause; assert `tick > 0`, pending `0`, applied `4`, rejected `0`, `get_entity_brain_order(0) == "attack_move"`, target slot `-1`, target x raw/y raw each within `10 * 65536` of `700 * 65536` (raycast tolerance).
3. Direct valid issuance filtering: call `issue_context_order("Attack", PackedInt32Array([0, 1, 99]), 1, 0.0, 0.0, 0)` → `true`, error `""`, pending `1` (slot `1` enemy and slot `99` nonexistent ignored, leaving slot `0`). Unpause, wait ~4 frames with `OS.delay_msec(35)`, pause; assert pending `0`, applied `5`, rejected `0`, brain slot0 `"idle"`, target slot `-1`, target x/y raw `0` (the debug scenario shroud never reveals slot `1`, so phase-5 visibility gating clears the accepted `AttackTarget` order to `Idle` in the same tick; the `applied 5`/`rejected 0` counters prove the `OrderAttack` command with only the controllable unit was accepted by phase 1).
4. Continue the existing camera-controls checks and modal-routing checks and cleanup marker (renumber gate steps as needed; final `PHASE2_WORLD_INPUT_PASS:` marker remains).

### 6.2 `tools/asset_gen/tests/godot_port/test_phase2_world_input_gate.py`

Update existing contract list (`gd` needles) with the new gate phrases/methods (`issue_context_order`, `get_pending_command_count`, `get_applied_command_count`, `get_rejected_command_count`, `get_entity_brain_order`, `get_entity_brain_order_target_slot`, `get_entity_brain_order_target_x_raw`, `get_entity_brain_order_target_y_raw`, `"unknown context order kind"`, `"context order is not supported by simulation"`, `"context order has no units"`, `"context order target coordinate is invalid"`, `"invalid local player"`, `"context order target is invalid"`), add `crates/lc-gdext/src/context_orders.rs` to the checked new-file list with SPDX/no-`std::fs` checks, and keep the existing 6 test cases/CI registration checks intact (no new test module).

---

## 7. Required tests (10 new Rust tests: `333 -> 343`)

All new Rust tests return `Result<(), String>`, use `.map_err(|e| e.to_string())?`, no `.unwrap()`/`.expect(`, no `std::fs`, no floats in `lc-sim` tests. `lc-gdext` unit tests may use `f64` for coordinate conversion fixtures.

### Unit tests in `crates/lc-gdext/src/context_orders.rs` (8 new)

1. `parse_context_order_kind_accepts_all_names_and_rejects_unknown`: assert exact `Some(...)` for all 11 `ContextOrderKind::name()` strings and `None` for `""`, `"move"`, `"Stop"`, `"Guard"`, `"None "`, `"Force"`.
2. `world_coord_to_raw_rounds_half_away_and_enforces_bounds`: assert `0.0 -> 0`, `-0.0 -> 0`, `1.0 -> 65_536`, `-1.0 -> -65_536`, `0.5 -> 32_768`, one-LSB `1.0 / 65_536.0 -> 1`, half-LSB `1.5 / 65_536.0 -> 2`, `-1.5 / 65_536.0 -> -2`, `32_767.0 -> 2_147_418_112`, `-32_768.0 -> Some(i32::MIN)`, `32_768.0 -> None`; `NAN`, `INF`, `NEG_INF`, `1e300` -> `None`.
3. `build_context_order_move_and_attack_move_commands`: with `units = vec![EntityId::new(2, 3), EntityId::new(5, 7)]`, player `1`, `target_world = Some((10.25, -2.5))`: `Move` produces `SimCommand::OrderMove { player: 1, units: same, target_x_raw: 10.25*65536 = 671_744, target_y_raw: -2.5*65536 = -163_840 }`; `AttackMove` same units/coords with `OrderAttackMove`; verify via `assert_eq!` against exact constructed enum values (independent literals). `None` kind returns `Ok(None)` even with empty units/targets.
4. `build_context_order_attack_and_force_attack_commands`: `Attack` and `ForceAttack` with `units` and `target_entity = Some(EntityId::new(9, 4))` both equal `Ok(Some(SimCommand::OrderAttack { player: 0, units, target: EntityId::new(9, 4) }))`; `Attack`/`ForceAttack` with `target_entity = None` → `Err(InvalidTarget)`.
5. `build_context_order_error_precedence_and_error_text`: assert exact Display strings for all 7 `ContextOrderError` variants (plus `&dyn Error` coercion); `Repair/Capture/Garrison/EnterTransport/Dock/Harvest` with empty units/no target all → `UnsupportedKind` (unsupported beats no-units/target); `Move` with empty units and invalid coord `(NAN, 0.0)` → `NoUnits` (units beats coordinate); `Move` with units and `(NAN, 0.0)`, `(0.0, INF)`, `(32_768.0, 0.0)`, `target_world None` all → `InvalidCoordinate`; `AttackMove` with missing targets → `InvalidCoordinate`.
6. `collect_controllable_slots_filters_owner_and_selectable`: parse fixture files via exact relative `include_bytes!("../../lc-data/tests/fixtures/data/objects.data")` and `include_bytes!("../../lc-data/tests/fixtures/data/maps/dustbowl_valley.data")`, build base `World::from_map(0x4C43_2026_0000_0001, 2, 10_000, &map)` then `build_debug_world(&base, &objects)`; debug slots 0/2 owner0, 1/3 owner1, all SELECTABLE. Assert `collect_controllable_slots(&objects, &world, &[0, 1, 2, 99], 0) == vec![0, 2]` (ascending; enemy slot1 + nonexistent 99 ignored), `local_player 1` on `[2, 1, 3] == vec![1, 3]`, empty selected → empty, duplicates `[2, 0, 2]` → `[0, 2]`. Then build a snapshot from `world.to_snapshot()`, set slot2's `template_index` to index `0` (`CivilianBuilding01`, no `SELECTABLE` in the fixture) and `World::from_snapshot`, assert `collect_controllable_slots(&objects, &non_selectable_world, &[0, 2], 0) == vec![0]`.
7. `live_unit_ids_and_entity_lookup_filter_owner_and_slot`: on same debug world, assert `live_unit_ids_for_slots(&world, &[3, 0, 2, 1, 0, 99], 0) == vec![EntityId::new(0, 1), EntityId::new(2, 1)]` and for player 1 with `[0, 1, 3, 3]` → `vec![EntityId::new(1, 1), EntityId::new(3, 1)]`; `live_entity_for_slot(&world, 2) == Some(EntityId::new(2, 1))`, slot `99`, `-1`, `i64::from(u32::MAX) + 1` → `None`.
8. `context_order_error_display_strings_exhaustive`: assert exact 7 Display strings and `std::error::Error` trait object conversion for every variant. (Overlap with #5 acceptable; #5 focuses precedence/builder, #8 exhaustively pins error messages.)

### Unit test in `crates/lc-gdext/src/view_sync.rs` (1 new)

`debug_world_attaches_order_ready_brains`: build debug world from fixtures; assert all 4 live entity slots return `Some` from `world.entity_brain(id)`; for each slot verify `config.vision_range == Fixed::from_raw(BRAIN_DEFAULT_VISION_RANGE_RAW)`, `config.guard_range == Fixed::from_raw(BRAIN_DEFAULT_GUARD_RANGE_RAW)`, `config.auto_acquire`, `config.can_move`, `config.weapon_slot == WeaponSlotIndex::Primary`, `acquired_target().is_none()`; slot 0/1/3 orders `BrainOrder::Idle`; slot 2 order `BrainOrder::MoveTo(FixedVec2::new(Fixed::from_int(950), Fixed::from_int(900)))` with raw `(950 << 16, 900 << 16)`.

### Unit test in `crates/lc-sim/src/world.rs` (1 new)

`world_command_count_getters_match_snapshot`: described in §5.

### Gate + Python contract verification

Existing `phase2_world_input` gate remains 1 headless run; `test_phase2_world_input_gate.py` remains 6 tests with updated needles/file checks.

---

## 8. Machine gate expectations

After implementation and after any review fixes (orchestrator runs on the Linux host with `~/.cargo/bin` on PATH):
1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `python3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json` (71 Rust files checked; new `context_orders.rs` included)
4. `cargo test --workspace` (**343 passed, 0 failed, 0 ignored**; 10 new tests; 333 prior unchanged)
5. `cargo test --workspace --release` (**343 passed, 0 failed, 0 ignored**)
6. `python3 tools/asset_gen/tests/godot_port/test_phase2_world_input_gate.py` (pure stdlib unit tests pass)
7. Headless Godot gates with refreshed `godot/bin/liblc_gdext.so` from `cargo build -p lc-gdext`:
   - `python3 scripts/run_godot_phase2_world_input_gate.py` — PASS (`PHASE2_WORLD_INPUT_PASS:`)
   - Re-run existing `phase2_view_sync`, `phase2_selection`, and `phase2_input_controller` gates to confirm debug-brain attachment and WorldInput changes did not regress them (all PASS).
8. `git diff --stat` touches only the allowed paths in §Scope plus spec card/ledger/HANDOFF; `SNAPSHOT_FORMAT_VERSION == 12`; no existing test files edited except allowed gate/Python/world test append; `LICENSE.md` diff empty; no forbidden trademarks; no `build/`, `*.log`, `__pycache__/`, or temp artifacts staged.
9. Full `python3 scripts/ci_phase0.py` on this Linux host still has the two documented pre-existing host-specific failures (`Godot --import` editor-layout SIGABRT and Python 3.15 recursion-guard expectation); all increment-relevant gates (Rust tests, review_guard, both Python modules, all Phase 2 headless gates) must pass.
