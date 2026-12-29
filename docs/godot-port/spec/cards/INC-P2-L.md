# Spec Card `INC-P2-L` — Brain-to-Motion/Pathfinder Order Execution & Phase-8 Automatic Weapon Firing

- **id:** `INC-P2-L`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat)
- **title:** Brain-to-motion/pathfinder order execution and Phase-8 automatic weapon firing / projectile spawning
- **depends_on:** `INC-C3` (`DamageableState`, `UnitKindClass`), `INC-P2-A` (`EntityArena`, `EntityId`), `INC-P2-B` (`EntityColumns`, `PartitionGrid`, `partition_cell_of`), `INC-P2-C` (`PathGrid`, `Pathfinder`, `PathRequest`, `PathResult`, `PathOutcome`, `MAX_EXPANSIONS_PER_TICK`), `INC-P2-D` (`adjust_destination`, `tighten_path`), `INC-P2-E`/`INC-P2-F` (`MotionColumns`, `MotionState`, `LocomotorSurface`, `MAX_MOTION_WAYPOINTS`), `INC-P2-H` (`WeaponColumns`, `WeaponKind`, `WeaponProfile`, `is_position_in_range`, `can_target_domain`), `INC-P2-I` (`ProjectileStore`, `fire_weapon_shot`, `CombatContext`, `DamageTargetMeta`, `AttackerModifiers`, `default_armor_table`, `default_damage_rules`), `INC-P2-J` (`TurretColumns`, `TurretTarget`, `is_aligned`), `INC-P2-K` (`BrainColumns`, `BrainOrder`, `BrainState`, `BRAIN_ARRIVAL_RADIUS`, `is_within_radius_2d`, `SNAPSHOT_FORMAT_VERSION == 10`)
- **non-goals:** **no** Phase-9 death cleanup, despawn, `LifetimeUpdate`, or `OCL_GenericDebris` (`INC-P2-M`); **no** changes to `world::SNAPSHOT_FORMAT_VERSION` (stays `10`), `WorldSnapshot`, `World::to_snapshot`, `World::from_snapshot`, `World::hash_state`, or the single end-of-tick `rng.next_u64()` draw; **no** edits to existing `p2a..p2k` integration tests; **no** formation spread command wiring (`formation_slots` stays standalone until unit order commands are added); **no** shroud visibility gating; **no** alliance/diplomacy matrix (hostile means `target_owner != self_owner`); **no** `lc-data` dependency in `lc-sim`; **no** new `SimCommand` variants or public `World` mutators; **no** edits to `brain.rs`, `clock.rs`, `combat.rs`, `components.rs`, `entity.rs`, `locomotor.rs`, `partition.rs`, `path_ops.rs`, `physics.rs`, `projectile.rs`, `turret.rs`, or `weapon.rs`.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-sim/src/path_grid.rs` (**EDIT** — add `PATHFIND_HALF_CELL_RAW`, `path_cell_center` + 1 unit test).
2. `crates/lc-sim/src/motion.rs` (**EDIT** — add `MotionError::NotAttached`, `MotionState::{set_waypoints, clear_waypoints}`, `MotionColumns::{set_waypoints, clear_waypoints}` + 2 unit tests).
3. `crates/lc-sim/src/pathfinder.rs` (**EDIT** — add `Pathfinder::{is_grid_compatible, pending_request, cancel}` + 2 unit tests).
4. `crates/lc-sim/src/execution.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; ~360–420 non-test lines + 6 unit tests).
5. `crates/lc-sim/src/world.rs` (**EDIT** — wire Phase 5 navigation and Phase 8 auto-firing in `World::step_tick`; zero snapshot/hash/version changes).
6. `crates/lc-sim/src/lib.rs` (**EDIT** — add `mod execution;` and re-export all new public items from `execution` and `path_grid`).
7. `crates/lc-sim/tests/p2l_execution.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; 4 integration tests).
8. `docs/godot-port/SIM_INVARIANTS.tsv` (**EDIT** — cell updates ONLY on existing rows `SI-P2B-04`, `SI-P2B-07`, `SI-P2C-05`, `SI-P2C-06`, `SI-P2C-08`, `SI-P2C-10`, `SI-P2E-03`, `SI-P2E-04`, `SI-P2H-02`, `SI-P2H-03`, `SI-P2H-04`, `SI-P2I-01`, `SI-P2I-02`, `SI-P2I-03`, `SI-P2J-04`, `SI-P2K-02`, `SI-P2K-04`; no new rows; preserve header, row order, 11 tab-separated columns, pure LF, trailing newline, and all existing `test_ids`).

## NEVER-EDIT / locked files

- `crates/lc-sim/src/{brain,clock,combat,components,entity,locomotor,partition,path_ops,physics,projectile,turret,weapon}.rs`; `crates/lc-math/**`, `crates/lc-data/**`, `crates/lc-net/**`, `crates/lc-gdext/**`, `crates/lc-soak/**`; all `Cargo.toml`/`Cargo.lock`.
- All existing integration tests `crates/lc-sim/tests/{c3_damage_golden,p2a_entity_arena_clock,p2b_components_partition,p2c_pathfinder,p2d_path_ops,p2e_motion_state,p2f_motion_integration,p2g_physics,p2h_weapons,p2i_projectiles_combat,p2j_turrets,p2k_brains}.rs`.
- `docs/godot-port/LOCKED_ORACLES.json`, `docs/godot-port/oracles/**`, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this already-committed card), `LICENSE.md`, `tools/**`, `scripts/**`, `godot/**`.

## Hard rules (machine gates enforce)

- **Do NOT run `cargo`, `rustc`, `rustfmt`, `clippy`, or `git`.** Orchestrator runs all builds/tests/rustfmt/commits serially.
- Non-test code in `lc-sim`: zero floats (`f32`/`f64` tokens or float literals), zero `HashMap`/`HashSet`, zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`/`Instant`/`SystemTime`, zero `std::fs` (also forbidden in tests by Clippy `disallowed_methods`), zero `.unwrap()`/`.expect(`. Use `Result`/`Option` + `match`/`if let`/`?`.
- Avoid narrowing/raw `as` casts: use `i64::from`, `i128::from`, `u128::from`, `i32::try_from`, `u32::try_from`, `usize::try_from` with typed fallbacks/errors. Clippy `-D warnings` must be clean on all targets (watch `too_many_arguments` limit 7, `manual_unwrap_or`, `needless_range_loop`, `redundant_closure`, `bool_to_int_with_if`, `comparison_chain`, `unused_imports`, `type_complexity`).
- Debug vs release equivalence: explicit `i64`/`i128`/`u128` widened arithmetic for cell-center conversion and squared distance comparisons; zero side effects in `debug_assert!`.
- SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` at top of every new Rust file. Pure LF line endings, no trailing whitespace, `cargo fmt --all -- --check` clean. No `todo!()`/`unimplemented!()`/dummy success/paragraph excuse comments. Every private helper must be used.
- Tests must not be tautological: assert exact raw fixture integers (never derived by calling private production helpers); negative tests verify a valid counter-case succeeds; mutation-free preflight tests compare complete before/after snapshots and canonical bytes; tests return `Result<(), String>` and use `map_err(|e| e.to_string())?`; no `std::fs`, no floats, no `.unwrap()`/`.expect(` in new tests.

## Clean-room / spec references

- `PLAN.md` §7.2 (Phase 5: per-unit AI, pathing, turret tracking; Phase 6: movement & physics; Phase 8: weapon cooldowns, projectile advancement, hitscan vs ballistic firing gated on alignment, range, domain, and ammo/cooldown).
- `PLAN.md` §7.3 (10-unit `PathGrid`, budgeted A*, `adjust_destination`, `tighten_path`, `PathOutcome::Unreachable` handling).
- `PORTING.md` §2 (Rule 3: never store squared distances in `Fixed`, use `i128`/`u128`; §2.4 verified range formula `maxR_eff = max(0, AttackRange - 2.5)`), §5.8 (dead objects mutate zero state bytes).
- `REVIEW_RULES.md`: Rule 3 scope, Rule 8 explicit transition/clearing when a target dies or path becomes unreachable, Rule 9 zero floats, Rule 10 no unordered collections/interior mutability and deterministic ascending `EntityId` order, Rule 12 panic-free sim, Rule 13 debug/release equivalence, Rule 17 `SIM_INVARIANTS.tsv` parity, Rule 18 World façade boundary, Rule 32 snapshot totality (no new snapshot fields; all mutations stay within existing column invariants).

---

## 1. `crates/lc-sim/src/path_grid.rs`

Add constant and helper:

```rust
/// Half a pathfinding cell in fixed-point raw: 5 * 65_536 = 327_680.
pub const PATHFIND_HALF_CELL_RAW: i32 = PATHFIND_CELL_SIZE_RAW / 2;

pub fn path_cell_center(cell: PathCell) -> FixedVec2
```

- Computes each axis as:
  `i64::from(cell.x).saturating_mul(i64::from(PATHFIND_CELL_SIZE_RAW)).saturating_add(i64::from(PATHFIND_HALF_CELL_RAW)).clamp(i64::from(i32::MIN), i64::from(i32::MAX))`
  (and identically for `cell.y`), converting via `i32::try_from(...).unwrap_or(0)` into `Fixed::from_raw`.
- Losslessly round-trips through `path_cell_of(path_cell_center(cell)) == cell` for every `cell` with coordinates in `[MIN_WORLD_PATH_CELL, MAX_WORLD_PATH_CELL]` (`-3_277..=3_276`) — **note:** verify `cell.x == -3_277`: `-3_277 * 655_360 + 327_680 = -2_147_287_040 >= i32::MIN (-2_147_483_648)`; `cell.x == 3_276`: `3_276 * 655_360 + 327_680 = 2_147_287_040 <= i32::MAX (2_147_483_647)`. Neither saturates!

## 2. `crates/lc-sim/src/motion.rs`

- Add variant `NotAttached` to `MotionError` with `Display` text `"motion entity has no attached motion state"`.
- On `MotionState`:
  - `pub fn set_waypoints(&mut self, waypoints: Vec<FixedVec2>) -> Result<(), MotionError>`: if `waypoints.len() > MAX_MOTION_WAYPOINTS` return `Err(MotionError::TooManyWaypoints)` (zero mutation); else `self.waypoints = waypoints; Ok(())`.
  - `pub fn clear_waypoints(&mut self)`: `self.waypoints.clear();`.
- On `MotionColumns`:
  - `pub fn set_waypoints(&mut self, arena: &EntityArena, id: EntityId, waypoints: Vec<FixedVec2>) -> Result<(), MotionError>`:
    1. If `waypoints.len() > MAX_MOTION_WAYPOINTS` → `Err(MotionError::TooManyWaypoints)`.
    2. If `self.slots.len() > arena.slot_count()` → `Err(MotionError::Desynchronized)`.
    3. If `!arena.is_alive(id)` → `Err(MotionError::InvalidEntity)`.
    4. `slot_idx = usize::try_from(id.slot()).map_err(|_| MotionError::InvalidEntity)?`; require `Some(Some(entry)) if entry.owner == id`, else `Err(MotionError::NotAttached)`.
    5. Call `entry.state.set_waypoints(waypoints)` (preserves `locomotor`, `current_speed`, `owner`; never resizes `self.slots`).
  - `pub fn clear_waypoints(&mut self, arena: &EntityArena, id: EntityId) -> Result<(), MotionError>`: same guards 2–4, calls `entry.state.clear_waypoints()`.

## 3. `crates/lc-sim/src/pathfinder.rs`

Add three methods on `Pathfinder`:
- `pub fn is_grid_compatible(&self, grid: &PathGrid) -> bool { self.preflight_grid(grid).is_ok() }`
- `pub fn pending_request(&self, unit_id: EntityId) -> Option<&PathRequest>`: returns `self.active.as_ref().map(|a| &a.request).filter(|r| r.unit_id == unit_id).or_else(|| self.queue.iter().find(|r| r.unit_id == unit_id))`.
- `pub fn cancel(&mut self, unit_id: EntityId) -> bool`: clears `self.active` if `active.request.unit_id == unit_id`, removes matching entries from `self.queue` via `retain`, removes `unit_id` from `self.results`; returns `true` iff at least one entry was removed. Preserves all `Pathfinder` snapshot/canonical invariants (`queue`, `active`, `results` remain disjoint on `unit_id`).

## 4. `crates/lc-sim/src/execution.rs` (new module)

### Public Types

- `#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub enum ExecutionError { Desynchronized, InvalidParameter }` implementing `std::fmt::Display` and `std::error::Error`.
- `#[derive(Copy, Clone, Debug)] pub struct NavContext<'a> { pub arena: &'a EntityArena, pub components: &'a EntityColumns, pub weapons: &'a WeaponColumns, pub path_grid: &'a PathGrid }`
- `#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)] pub struct NavigationSyncReport { pub processed: u32, pub requests_enqueued: u32, pub requests_deferred: u32, pub direct_routes_set: u32, pub paths_cleared: u32 }`
- `#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)] pub struct NavigationApplyReport { pub applied_found: u32, pub applied_unreachable: u32 }`
- `#[derive(Copy, Clone)] pub struct AutoFireContext<'a> { pub arena: &'a EntityArena, pub brains: &'a BrainColumns, pub turrets: &'a TurretColumns, pub partition: &'a PartitionGrid, pub combat: &'a CombatContext<'a>, pub max_target_bounding_radius: Fixed }`
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct AutoFireShotRecord { pub attacker: EntityId, pub target: EntityId, pub weapon: WeaponKind, pub outcome: FireShotOutcome }`
- `#[derive(Clone, Debug, Default, PartialEq, Eq)] pub struct AutoFireTickReport { pub processed: u32, pub shots: Vec<AutoFireShotRecord>, pub shots_deferred_capacity: u32 }`

### Private Helpers

- `fn is_within_weapon_max_range_2d(profile: &WeaponProfile, shooter_pos: FixedVec2, shooter_radius: Fixed, target_pos: FixedVec2, target_radius: Fixed) -> bool`:
  - Clamps negative `shooter_radius` and `target_radius` to `0`.
  - Computes `max_r = u128::try_from(profile.effective_max_range().to_raw().max(0)).unwrap_or(0)` plus clamped radii (using saturating `u128` add).
  - Computes exact `u128` `dx^2 + dy^2` from `i128` delta subtraction (`unsigned_abs`).
  - Returns `dist_sq <= max_total.saturating_mul(max_total)`.
  - Intentionally ignores `min_range` so artillery whose target is already inside `min_range` stops chasing rather than advancing closer; Phase-8 firing checks full `profile.is_position_in_range(...)`.
- `fn desired_brain_destination<Fr, Fk>(ctx: &NavContext<'_>, id: EntityId, brain: &BrainState, self_pos: FixedVec2, self_owner: u32, entity_radius: &mut Fr, target_kind: &mut Fk) -> Option<FixedVec2>`:
  - If `!brain.config().can_move` → `None`.
  - `chase_target(tid)`: requires `tid != id`, `ctx.arena.is_alive(tid)`, `ctx.components.owner(ctx.arena, tid).is_some_and(|o| o != self_owner)`, `ctx.components.health(ctx.arena, tid).is_some_and(|h| !h.is_effectively_dead())`, `ctx.components.transform(ctx.arena, tid)` is `Some(target_t)`, active weapon `profile = ctx.weapons.get(ctx.arena, id).and_then(|ws| ws.slot(brain.config().weapon_slot)).map(|s| s.weapon().profile())` is `Some(profile)`, and `profile.can_target_domain(target_t.altitude() > Fixed::ZERO, target_kind(tid))`. If `is_within_weapon_max_range_2d(profile, self_pos, entity_radius(id), target_t.position(), entity_radius(tid))` → `None` (stop & engage); else `Some(target_t.position())`.
  - `BrainOrder::Idle` → `None`.
  - `BrainOrder::MoveTo(dest)` → `None` if `is_within_radius_2d(self_pos, dest, BRAIN_ARRIVAL_RADIUS)` else `Some(dest)`.
  - `BrainOrder::AttackMove(dest)` → if `let Some(tid) = brain.acquired_target()` { `chase_target(tid)` } else if `is_within_radius_2d(self_pos, dest, BRAIN_ARRIVAL_RADIUS)` { `None` } else { `Some(dest)` }.
  - `BrainOrder::AttackTarget(tid)` → `chase_target(tid)`.
  - `BrainOrder::Guard(anchor)` → if `let Some(tid) = brain.acquired_target()` { `chase_target(tid)` } else if `is_within_radius_2d(self_pos, anchor, BRAIN_ARRIVAL_RADIUS)` { `None` } else { `Some(anchor)` }.
- `fn preflight_nav(ctx: &NavContext<'_>, brains: &BrainColumns, motions: &MotionColumns, pathfinder: &Pathfinder) -> Result<(), ExecutionError>`:
  - Requires `ctx.components.slot_count() == ctx.arena.slot_count()`, `brains.slot_count() <= ctx.arena.slot_count()`, `motions.slot_count() <= ctx.arena.slot_count()`, `ctx.weapons.slot_count() <= ctx.arena.slot_count()`, every alive entity in `ctx.arena.iter_alive()` has `transform`/`owner`/`health`, and `pathfinder.is_grid_compatible(ctx.path_grid)`. Else `Err(ExecutionError::Desynchronized)`.
- `fn clear_nav_if_any(arena: &EntityArena, id: EntityId, motions: &mut MotionColumns, pathfinder: &mut Pathfinder) -> Result<bool, ExecutionError>`:
  - Checks if `motions.get(arena, id).is_some_and(|m| !m.waypoints().is_empty()) || pathfinder.pending_request(id).is_some() || pathfinder.result(id).is_some()`.
  - If true: calls `motions.clear_waypoints(arena, id).map_err(|_| ExecutionError::Desynchronized)?` and `pathfinder.cancel(id)`; returns `Ok(true)`. Else `Ok(false)`.

### Public Functions

1. `pub fn sync_brain_path_requests<Fr, Fk>(ctx: &NavContext<'_>, brains: &mut BrainColumns, motions: &mut MotionColumns, pathfinder: &mut Pathfinder, mut entity_radius: Fr, mut target_kind: Fk) -> Result<NavigationSyncReport, ExecutionError> where Fr: FnMut(EntityId) -> Fixed, Fk: FnMut(EntityId) -> UnitKindClass`:
   - Calls `preflight_nav(...)` (atomic, zero mutation on error).
   - Iterates `ctx.arena.iter_alive()` ascending:
     - Skips entities without an attached `Brain` (protects brainless `Pathfinder` entries in `p2c`/`p2f`).
     - Skips `health.is_effectively_dead()` (`PORTING.md` §5.8, dead-owner freeze).
     - Skips entities without an attached `Motion`.
     - Increments `report.processed = report.processed.saturating_add(1)`.
     - Computes `desired = desired_brain_destination(...)`.
     - If `desired.is_none()`: if `clear_nav_if_any(...)?` increments `report.paths_cleared`.
     - If `Some(dest)`:
       - **Air or empty grid** (`motion.locomotor().profile().surface == LocomotorSurface::Air || ctx.path_grid.cell_count() == 0`):
         - `pathfinder.cancel(id);`
         - If `motions.get(ctx.arena, id).is_some_and(|m| m.waypoints() != [dest])`: `motions.set_waypoints(ctx.arena, id, vec![dest])`, `report.direct_routes_set += 1`.
       - **Ground on non-empty grid**:
         - `start_cell = path_cell_of(self_pos)`, `raw_goal_cell = path_cell_of(dest)`.
         - If `!ctx.path_grid.in_bounds(start_cell)`: if `clear_nav_if_any(...)?` increments `report.paths_cleared`; `stop_if_unengaged_move(...)` (stops `MoveTo` and targetless `AttackMove` to `Idle`); `continue`.
         - `let Some(goal_cell) = adjust_destination(ctx.path_grid, raw_goal_cell) else { if clear_nav_if_any(...)? { report.paths_cleared += 1; } stop_if_unengaged_move(...)?; continue; };`
         - `final_world_pos = if goal_cell == raw_goal_cell { dest } else { path_cell_center(goal_cell) };`
         - **Same passable cell fast path** (`start_cell == goal_cell && ctx.path_grid.is_ground_passable(start_cell)`):
           - If `is_within_radius_2d(self_pos, final_world_pos, BRAIN_ARRIVAL_RADIUS)`: if `clear_nav_if_any(...)?` increments `report.paths_cleared`; `stop_if_unengaged_move(...)?;` (so `MoveTo` to a blocked cell completes cleanly once at its adjusted center).
           - Else: `pathfinder.cancel(id);` if `waypoints != [final_world_pos]` → `set_waypoints(vec![final_world_pos])`, `report.direct_routes_set += 1`.
           - `continue`.
         - **O(1) disconnected-zone pre-check** (runs **before** already-routed dedup; exact iff for no-corner-cut 8-connected A* reachability): if `!ctx.path_grid.zones_dirty() && ctx.path_grid.zone_of(start_cell) != ctx.path_grid.zone_of(goal_cell)`:
           - If `clear_nav_if_any(...)?` increments `report.paths_cleared`.
           - `stop_if_unengaged_move(...)?;` (stops `MoveTo`/targetless `AttackMove` to `Idle`; leaves `AttackTarget`/`Guard`/target-holding `AttackMove` active with zero A* queue churn).
           - `continue`.
         - **Already routed to `goal_cell`** (`motion.waypoints().last().is_some_and(|&last| path_cell_of(last) == goal_cell)`):
           - `pathfinder.cancel(id);`
           - If `motion.waypoints().last().copied() != Some(final_world_pos)`: clone `waypoints`, replace last element with `final_world_pos`, `set_waypoints`, `report.direct_routes_set += 1`.
           - `continue`.
         - **Existing matching result or pending request** (`pathfinder.result(id).is_some_and(|r| r.goal == goal_cell) || pathfinder.pending_request(id).is_some_and(|r| r.goal == goal_cell)`): `continue`.
         - **Enqueue new request**: `pathfinder.cancel(id);` (drops any stale search/result for an old goal while leaving existing `motion.waypoints` intact if deferred) then `pathfinder.enqueue(ctx.path_grid, PathRequest { unit_id: id, start: start_cell, goal: goal_cell })`:
           - `Ok(())` → `report.requests_enqueued += 1`
           - `Err(PathfinderError::QueueFull | PathfinderError::CapacityExceeded)` → `report.requests_deferred += 1`
           - `Err(_)` → `return Err(ExecutionError::Desynchronized)`.

2. `pub fn apply_brain_path_results<Fr, Fk>(ctx: &NavContext<'_>, brains: &mut BrainColumns, motions: &mut MotionColumns, pathfinder: &mut Pathfinder, mut entity_radius: Fr, mut target_kind: Fk) -> Result<NavigationApplyReport, ExecutionError> where Fr: FnMut(EntityId) -> Fixed, Fk: FnMut(EntityId) -> UnitKindClass`:
   - Calls `preflight_nav(...)` (atomic, zero mutation on error).
   - Iterates `ctx.arena.iter_alive()` ascending:
     - Skips entities without attached `Brain`, `health.is_effectively_dead()`, or without attached `Motion`.
     - Peeks `pathfinder.result(id)` (never touches brainless `pathfinder.results`).
     - If the unit's locomotor surface is `LocomotorSurface::Air`, consumes & discards `take_result(id)` without applying ground waypoints or stopping orders.
     - **Stale / unwanted result guard:** computes `desired = desired_brain_destination(...)` and `expected_goal = desired.and_then(|d| adjust_destination(ctx.path_grid, path_cell_of(d)))`. If `desired.is_none()` or `expected_goal != Some(result.goal)`: consumes `take_result(id)`, clears waypoints if `desired.is_none()`, and `continue` (does not increment `applied_found`/`applied_unreachable` or overwrite active routes/orders).
     - **`PathOutcome::Found`**:
       - `tightened = tighten_path(ctx.path_grid, &result.path);`
       - If `tightened.is_empty()` → `take_result(id)`, `motions.clear_waypoints(ctx.arena, id)`, `report.applied_found += 1`.
       - Else computes `anchor_idx = tightened.iter().rposition(|&c| c == start_cell)`.
       - **Contiguous chunk provenance check (`> MAX_MOTION_WAYPOINTS` tightened paths):** if `tightened.len() > MAX_MOTION_WAYPOINTS + 1` and current `motion.waypoints()` is a non-empty contiguous slice of `tightened` cell centers with `slice_end >= MAX_MOTION_WAYPOINTS` and `slice_end <= tightened.len() - 2` (and when `anchor_idx` is `Some(anchor)`, `slice_start` in `anchor.max(1) ..= anchor + 2` and `slice_end <= anchor + MAX_MOTION_WAYPOINTS`; when `anchor_idx` is `None`, any valid `slice_start >= 1` so chunk 2+ survives intermediate string-pulled cells), keeps `result` cached in `pathfinder.results` and skips without overwriting or incrementing `applied_found`.
       - Else if `tightened.len() > MAX_MOTION_WAYPOINTS + 1` and `anchor_idx.is_none()`, discards `take_result(id)` so the next tick re-paths cleanly.
       - Computes `remaining` after `anchor_idx` (or `tightened[1..]` / `tightened`).
       - If `remaining.is_empty()`: `take_result(id)`, computes `final_pos` (exact `dest` if in `result.goal`, else `path_cell_center(result.goal)`), clears waypoints + `stop_if_unengaged_move` if within `BRAIN_ARRIVAL_RADIUS` else sets `[final_pos]`, increments `report.applied_found += 1`.
       - If `remaining.len() > MAX_MOTION_WAYPOINTS`: **keeps `result` cached in `pathfinder.results`** (no per-tick A* re-enqueue), sets the first `MAX_MOTION_WAYPOINTS` cell centers, and increments `report.applied_found += 1`.
       - Else (`1 <= remaining.len() <= MAX_MOTION_WAYPOINTS`): `take_result(id)`, maps `remaining` via `path_cell_center`, replaces last waypoint with exact `dest` when `path_cell_of(dest) == result.goal`, calls `motions.set_waypoints(ctx.arena, id, waypoints)`, increments `report.applied_found += 1`.
     - **`PathOutcome::Unreachable`**:
       - `take_result(id)`, `motions.clear_waypoints(ctx.arena, id)`, calls `stop_if_unengaged_move(ctx.arena, id, brains)?` (stops `MoveTo` and targetless `AttackMove` to `Idle`; leaves `AttackTarget`/`Guard`/target-holding `AttackMove` active), increments `report.applied_unreachable += 1`.

3. `pub fn advance_auto_fire<Fr, Fm, Fa>(ctx: &AutoFireContext<'_>, components: &mut EntityColumns, weapons: &mut WeaponColumns, projectiles: &mut ProjectileStore, mut entity_radius: Fr, mut target_meta: Fm, mut attacker_mods: Fa) -> Result<AutoFireTickReport, ExecutionError> where Fr: FnMut(EntityId) -> Fixed, Fm: FnMut(EntityId) -> DamageTargetMeta, Fa: FnMut(EntityId) -> AttackerModifiers`:
   - **Atomic mutation-free preflight:**
     - Require `components.slot_count() == ctx.arena.slot_count()`, `ctx.partition.len() == ctx.arena.live_count()`, `ctx.brains.slot_count() <= ctx.arena.slot_count()`, `ctx.turrets.slot_count() <= ctx.arena.slot_count()`, `weapons.slot_count() <= ctx.arena.slot_count()` (else `Desynchronized`).
     - Require `ctx.max_target_bounding_radius >= Fixed::ZERO` (else `InvalidParameter`).
     - For every `id` in `ctx.arena.iter_alive()`:
       - Require `transform`, `owner`, `health` present and `ctx.partition.cell_of(id) == Some(partition_cell_of(transform.position()))` (else `Desynchronized`).
       - `let meta = target_meta(id);` require `meta.bounding_sphere_radius >= Fixed::ZERO && meta.bounding_sphere_radius <= ctx.max_target_bounding_radius` (else `InvalidParameter`).
       - If `ctx.brains.get(ctx.arena, id).is_some() && weapons.get(ctx.arena, id).is_some()` and `attacker_mods(id).veterancy_level > 3` → `Err(ExecutionError::InvalidParameter)`.
   - **Ascending alive entity loop:**
     - Require attached `Brain`, `!health.is_effectively_dead()`, attached `WeaponSetState`.
     - Increment `report.processed = report.processed.saturating_add(1)`.
     - Require `let Some(target_id) = brain.effective_target()`.
     - Require `slot_idx = brain.config().weapon_slot`, `let Some(slot) = weapon_set.slot(slot_idx)`, `slot.is_ready()`.
     - Live target checks (re-read each iteration so earlier hitscan kills prevent same-tick overkill): `target_id != id`, `ctx.arena.is_alive(target_id)`, `target_owner != attacker_owner`, `!target_health.is_effectively_dead()`.
     - Domain check: `profile.can_target_domain(target_t.altitude() > Fixed::ZERO, target_meta(target_id).kind)`.
     - Range check (both `min_range` and `max_range`): `profile.is_position_in_range(attacker_t.position(), entity_radius(id), target_t.position(), entity_radius(target_id))`.
     - Turret gate: if `let Some(turret) = ctx.turrets.get(ctx.arena, id)`, require `turret.is_aligned() && turret.target() == Some(TurretTarget::Entity(target_id))`. (Non-turreted units fire without turret gate.)
     - Fire via `fire_weapon_shot(&FireShotParams { weapon, source: Some(id), primary_target: Some(target_id), launch: SimPoint3::new(attacker_t.position(), attacker_t.altitude()), target: SimPoint3::new(target_t.position(), target_t.altitude()), attacker_mods: attacker_mods(id), max_target_bounding_radius: ctx.max_target_bounding_radius }, ctx.arena, components, ctx.partition, projectiles, ctx.combat, &mut target_meta)`:
       - `Ok(outcome)`: call `weapons.try_fire(ctx.arena, id, slot_idx)` (if not `Ok(true)` return `Err(ExecutionError::Desynchronized)`), push `AutoFireShotRecord { attacker: id, target: target_id, weapon, outcome }` to `report.shots`.
       - `Err(ProjectileError::CapacityExceeded | ProjectileError::IdExhausted)`: increment `report.shots_deferred_capacity`, do NOT consume ammo/cooldown.
       - `Err(ProjectileError::InvalidParameter)` → `Err(ExecutionError::InvalidParameter)`.
       - `Err(ProjectileError::Desynchronized | ProjectileError::NotAProjectileWeapon | ProjectileError::InvalidSnapshot)` → `Err(ExecutionError::Desynchronized)`.
   - Note: both `desired_brain_destination` and `advance_auto_fire` have exactly 7 non-self parameters (at Clippy `too_many_arguments` limit); do not add an 8th parameter.

## 5. `crates/lc-sim/src/world.rs` & `crates/lc-sim/src/lib.rs`

- **`world.rs`** (`SNAPSHOT_FORMAT_VERSION` stays `10`, no snapshot/hash/field changes):
  - **Phase 5 exact sub-order:**
    1. `let _ = self.brains.advance_all(&self.entities, &self.components, &self.partition, &self.weapons, &mut self.turrets, |_| UnitKindClass::Other);`
    2. Construct `nav_ctx = NavContext { arena: &self.entities, components: &self.components, weapons: &self.weapons, path_grid: &self.path_grid }` and run `let _ = sync_brain_path_requests(&nav_ctx, &mut self.brains, &mut self.motions, &mut self.pathfinder, |_| Fixed::ZERO, |_| UnitKindClass::Other);`
    3. `let _ = self.pathfinder.process_tick(&mut self.path_grid, MAX_EXPANSIONS_PER_TICK);`
    4. Construct `nav_ctx` and run `let _ = apply_brain_path_results(&nav_ctx, &mut self.brains, &mut self.motions, &mut self.pathfinder, |_| Fixed::ZERO, |_| UnitKindClass::Other);`
    5. `let _ = self.turrets.advance_all(&self.entities, &self.components);`
  - **Phase 6 unchanged:** `motions.advance_all` → `physics.advance_all`.
  - **Phase 8 exact sub-order:**
    1. `let _ = self.weapons.tick_all_cooldowns(&self.entities);`
    2. `let _ = self.projectiles.advance_all(&self.entities, &mut self.components, &self.partition, &combat_ctx, Fixed::ZERO, |_| DamageTargetMeta::default());`
    3. Construct `auto_fire_ctx = AutoFireContext { arena: &self.entities, brains: &self.brains, turrets: &self.turrets, partition: &self.partition, combat: &combat_ctx, max_target_bounding_radius: Fixed::ZERO }` and run `let _ = advance_auto_fire(&auto_fire_ctx, &mut self.components, &mut self.weapons, &mut self.projectiles, |_| Fixed::ZERO, |_| DamageTargetMeta::default(), |_| AttackerModifiers::default());`
  - Single `self.rng.next_u64()` and `self.tick = self.tick.wrapping_add(1)` unchanged.
- **`lib.rs`**:
  - Add `mod execution;`
  - Re-export `PATHFIND_HALF_CELL_RAW`, `path_cell_center` from `path_grid`.
  - Re-export `AutoFireContext`, `AutoFireShotRecord`, `AutoFireTickReport`, `ExecutionError`, `NavContext`, `NavigationApplyReport`, `NavigationSyncReport`, `advance_auto_fire`, `apply_brain_path_results`, `sync_brain_path_requests` from `execution`.

## 6. `docs/godot-port/SIM_INVARIANTS.tsv`

Update ONLY `mutated_in_tick_phase` and `test_ids` cells on existing rows (no new rows, no snapshot/hash format changes):
- `SI-P2B-04`, `SI-P2B-07`, `SI-P2C-05`, `SI-P2C-06`, `SI-P2C-08`, `SI-P2C-10`, `SI-P2E-03`, `SI-P2E-04`, `SI-P2H-02`, `SI-P2H-03`, `SI-P2H-04`, `SI-P2I-01`, `SI-P2I-02`, `SI-P2I-03`, `SI-P2J-04`, `SI-P2K-02`, `SI-P2K-04`.
Preserve header, row order, 11 tab-separated columns, pure LF, trailing newline, and all existing `test_ids`.

## 7. Required Tests (15 new: `198 -> 213`)

### Unit tests (11 tests)
1. `path_grid::path_cell_center_roundtrips_world_bounds_and_clamps` — verifies `PATHFIND_HALF_CELL_RAW == 327_680`, exact raw centers for `(0,0)`, `(-1,-1)`, `MIN_WORLD_PATH_CELL`, `MAX_WORLD_PATH_CELL`, round-trip `path_cell_of(path_cell_center(c)) == c`, and clamping on extreme out-of-range coordinates without panic.
2. `motion::motion_state_set_and_clear_waypoints_enforces_cap` — replaces waypoints, preserves `locomotor`/`current_speed`, rejects `MAX_MOTION_WAYPOINTS + 1` mutation-free, clears to empty.
3. `motion::motion_columns_set_and_clear_waypoints_guards` — rejects `TooManyWaypoints`, `Desynchronized`, `InvalidEntity`, `NotAttached` (including stale different-generation entry), preserves non-waypoint fields and slot count.
4. `pathfinder::pathfinder_pending_request_and_grid_compatibility` — checks `pending_request` across active and queued entries, returns `None` for results-only/unknown, verifies `is_grid_compatible` true/false across mismatched dims/terrain.
5. `pathfinder::pathfinder_cancel_removes_active_queued_and_result` — cancels active, queued, and stored result cleanly, returns `false` when absent, keeps remaining entries intact and snapshot-valid.
6. `execution::sync_brain_path_requests_preflight_and_brainless_isolation` — verifies atomic mutation-free preflight (`Desynchronized` for mismatched components/grid/slot counts leaving earlier motions & pathfinder untouched); verifies brainless entities' pending requests & results are never touched; verifies dead owner frozen & uncounted.
7. `execution::sync_brain_path_requests_air_empty_grid_same_cell_and_chase_max_range` — verifies Air and empty-grid direct routes, same-passable-cell fast path vs arrival clear, `adjust_destination` fallback center, deduplication when matching goal already routed/pending/completed, and artillery chase stopping inside `min_range` (`is_within_weapon_max_range_2d` ignores `min_range`).
8. `execution::sync_brain_path_requests_queue_full_defers_cleanly` — fills queue to `MAX_PATH_QUEUE_LEN` and verifies overflow brain increments `requests_deferred` without error or partial corruption.
9. `execution::apply_brain_path_results_exact_dest_cap_and_unreachable_stop` — verifies `Found` path tightened + final cell center replaced by exact `dest` when cell matches (on a short path within `MAX_MOTION_WAYPOINTS`), waypoint truncation to `MAX_MOTION_WAYPOINTS` (on a separate >256-cell path fixture), `Unreachable` clears waypoints and stops `MoveTo` / targetless `AttackMove` while leaving `AttackTarget`/`Guard` orders active, brainless result preserved.
10. `execution::advance_auto_fire_preflight_gates_and_anti_overkill` — verifies atomic mutation-free preflight (`Desynchronized`, negative/excess `bounding_sphere_radius`, `veterancy_level > 3`); verifies turret alignment + target equality gate, non-turreted fire, `min_range` blocking, anti-domain filtering, dead-owner freeze, same-tick anti-overkill when earlier hitscan shooter kills target.
11. `execution::advance_auto_fire_capacity_deferral_preserves_ammo_and_cooldown` — fills `ProjectileStore` to `MAX_ACTIVE_PROJECTILES` and verifies ballistic auto-fire increments `shots_deferred_capacity` without decrementing clip ammo or starting cooldown (positive control succeeds when capacity available).

### Integration tests in `crates/lc-sim/tests/p2l_execution.rs` (4 tests)
1. `world_step_tick_phase5_moveto_routes_around_wall_and_reaches_exact_dest` — ground unit with `MoveTo(dest)` (non-cell-center exact coord) and wall obstacle on `PathGrid`: Phase 5 enqueues/solves/applies tightened path with exact `dest`, Phase 6 moves unit around wall into `BRAIN_ARRIVAL_RADIUS`, clears waypoints, and the subsequent tick's Phase 5 `brains.advance_all` transitions brain to `Idle` (step at least 1 tick past arrival).
2. `world_step_tick_phase5_unreachable_stops_moveto_and_preserves_brainless_result` — walled-off `MoveTo` resolves `Unreachable` in Phase 5, clears waypoints and transitions to `Idle`, while an unrelated brainless entity's `Pathfinder` result stays intact in `world.pathfinder()`.
3. `world_step_tick_phase8_hitscan_and_ballistic_auto_fire_respect_turret_and_order` — armed turreted hitscan unit + armed non-turreted ballistic unit: verifies turret unit waits until aligned (`yaw = 16384`) before firing, ballistic unit spawns projectile at `elapsed_ticks == 0` (does NOT detonate/advance on spawn tick because `projectiles.advance_all` runs before auto-fire), and projectile flies & damages on subsequent ticks; verifies `weapons.tick_all_cooldowns` does not decrement same-tick cooldown.
4. `world_mid_execution_snapshot_continuation_parity_and_u64_max_tick` — mid-pathfinding + mid-engagement JSON snapshot/restore continuation parity across 30 ticks with `SNAPSHOT_FORMAT_VERSION == 10` and `u64::MAX - 1 -> u64::MAX -> 0 -> 1` wrap check.

## 8. Machine gate expectations

1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `py -3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json`
4. `cargo test --workspace` and `cargo test --workspace --release` (**213/213 passed, 0 failed, 0 ignored**, `c3_damage_golden` 84,305 oracle assertions)
5. `py -3 scripts/ci_phase0.py` (`CI PHASE 0 PASSED`)
