# Spec Card `INC-P2-K` — Deterministic Unit AI Brain State Machine, Spatial Target Acquisition, `BrainColumns`, and World Phase-5 Wiring

- **id:** `INC-P2-K`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat)
- **title:** Deterministic unit AI brain state machine, spatial target acquisition, `BrainColumns`, and `World` phase-5 wiring
- **depends_on:** `INC-C3` (`DamageableState`, `UnitKindClass`), `INC-P2-A` (`EntityArena`, `EntityId`, `MAX_ENTITY_SLOTS`), `INC-P2-B` (`EntityColumns`, `PartitionGrid`, `PartitionCell`, `PARTITION_CELL_SIZE_RAW`, `MIN_PARTITION_CELL`, `MAX_PARTITION_CELL`, `partition_cell_of`), `INC-P2-F` (`MOTION_ARRIVAL_RADIUS_RAW`), `INC-P2-H` (`WeaponColumns`, `WeaponKind`, `WeaponSlotIndex`, `can_target_domain`), `INC-P2-J` (`TurretColumns`, `TurretTarget`, `SNAPSHOT_FORMAT_VERSION == 9`, phase-5 turret advance), `lc-math` (`Fixed`, `FixedVec2`, `CanonicalWriter`, `xxhash64`)
- **non-goals:** **no** Phase-8 automatic weapon firing / projectile spawning from brain orders (`INC-P2-L`); **no** driving `MotionColumns` waypoints or `Pathfinder` request enqueue/result consumption (`INC-P2-L`); **no** Phase-9 death cleanup, despawn, `LifetimeUpdate`, or `OCL_GenericDebris` (`INC-P2-M`); **no** specialized AI modules (`DozerAIUpdate`, `SupplyTruckAIUpdate`, `JetAIUpdate`, `DemoTrap`); **no** shroud visibility gating; **no** alliance/diplomacy matrix (hostile means `target_owner != self_owner`); **no** `lc-data` dependency in `lc-sim`; **no** audio/FX events or Godot rendering; **no** new `SimCommand` variants or public `World` brain mutators; **no** edits to `clock.rs`, `combat.rs`, `components.rs`, `entity.rs`, `locomotor.rs`, `motion.rs`, `partition.rs`, `path_grid.rs`, `path_ops.rs`, `pathfinder.rs`, `physics.rs`, `projectile.rs`, `turret.rs`, or `weapon.rs`.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-sim/src/brain.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; ~550–650 non-test lines + 6 unit tests).
2. `crates/lc-sim/src/world.rs` (**EDIT** — bump `SNAPSHOT_FORMAT_VERSION` `9 -> 10`; add `brains: BrainColumnsSnapshot` / `brains: BrainColumns` between `turrets` and `partition`; read-only `pub fn entity_brain(&self, id: EntityId) -> Option<&BrainState>` and `pub fn brains(&self) -> &BrainColumns`; `to_snapshot`, `from_snapshot`, `hash_state`; phase-5 `self.brains.advance_all(...)` after `self.pathfinder.process_tick(...)` and immediately before `self.turrets.advance_all(...)`).
3. `crates/lc-sim/src/lib.rs` (**EDIT** — add `mod brain;` and re-export all public items from `brain`).
4. `crates/lc-sim/tests/p2k_brains.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; 4 integration tests).
5. Compatibility-only edits to existing integration tests (ONLY bump `SNAPSHOT_FORMAT_VERSION` `9 -> 10`, initialize `snap.brains = BrainColumnsSnapshot { format_version: BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION, slots: ... }` where manual `WorldSnapshot`s are constructed, and splice the empty `BrainColumns` canonical bytes — `[0, 0, 0, 0]` (4B) for 0-slot worlds or `[1, 0, 0, 0, 0]` (5B) for 1-slot worlds — immediately after `turrets` and before `partition` in manual byte buffers; keep every existing test name and assertion intact):
   - `crates/lc-sim/tests/p2a_entity_arena_clock.rs` (`L437`, helper `attach_default_components` near `L93`)
   - `crates/lc-sim/tests/p2b_components_partition.rs` (`L138`–`L139`, helper near `L62`, `L453` `231 -> 236`, `L496` `142 -> 146`)
   - `crates/lc-sim/tests/p2c_pathfinder.rs` (`L86`, `L294` `176 -> 180`, `L338` `142 -> 146`)
   - `crates/lc-sim/tests/p2e_motion_state.rs` (`L92`, `L255` `252 -> 257`, helper near `L33`, `stale_world` near `L409`)
   - `crates/lc-sim/tests/p2f_motion_integration.rs` (`L146`, helper near `L62`, 3 inline 1-slot builders: `snap` near `L444`, `stale_snap` near `L507`, `positive_snap` near `L582`)
   - `crates/lc-sim/tests/p2g_physics.rs` (`L160`, `L328` `268 -> 273`, `L365` `142 -> 146`, helper near `L60`, `stale_world` near `L477`)
   - `crates/lc-sim/tests/p2h_weapons.rs` (`L127`, `L436` `248 -> 253`, helper near `L52`, `stale_world` near `L579`)
   - `crates/lc-sim/tests/p2i_projectiles_combat.rs` (`L102`, `L207` `142 -> 146`, `L303` `289 -> 294`, 2 inline builders near `L95` and `L246`)
   - `crates/lc-sim/tests/p2j_turrets.rs` (`L146`–`L147`, `L177` `142 -> 146`, `L265` `277 -> 282`, helper near `L137`, inline builder near `L209`, `gen_snap` near `L482`, `free_snap` near `L655`)
6. `docs/godot-port/SIM_INVARIANTS.tsv` (**EDIT** — append `SI-P2K-01..04` and update ordering/size/version/phase notes on `SI-P2B-05`, `SI-P2B-07`, `SI-P2B-08`, `SI-P2C-09`, `SI-P2E-01`, `SI-P2E-04`, `SI-P2G-01`, `SI-P2G-04`, `SI-P2H-01`, `SI-P2H-04`, `SI-P2I-03`, `SI-P2J-01`, `SI-P2J-04`; preserve header, row order, 11 tab-separated columns, pure LF, trailing newline, and all existing `test_ids`).

## NEVER-EDIT / locked files

- `crates/lc-sim/src/{clock,combat,components,entity,locomotor,motion,partition,path_grid,path_ops,pathfinder,physics,projectile,turret,weapon}.rs`; `crates/lc-math/**`, `crates/lc-data/**`, `crates/lc-net/**`, `crates/lc-gdext/**`, `crates/lc-soak/**`; all `Cargo.toml`/`Cargo.lock`.
- `docs/godot-port/LOCKED_ORACLES.json`, `docs/godot-port/oracles/**`, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this already-committed card), `LICENSE.md`, `tools/**`, `scripts/**`, `godot/**`, `crates/lc-sim/tests/c3_damage_golden.rs`, `crates/lc-sim/tests/p2d_path_ops.rs`.

## Hard rules (machine gates enforce)

- **Do NOT run `cargo`, `rustc`, `rustfmt`, `clippy`, or `git`.** Orchestrator runs all builds/tests/rustfmt/commits serially.
- Non-test code in `lc-sim`: zero floats (`f32`/`f64` tokens or float literals), zero `HashMap`/`HashSet`, zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`/`Instant`/`SystemTime`, zero `std::fs` (also forbidden in tests by Clippy `disallowed_methods`), zero `.unwrap()`/`.expect(`. Use `Result`/`Option` + `match`/`if let`/`?`.
- Avoid narrowing/raw `as` casts: use `i64::from`, `i128::from`, `u128::from`, `i32::try_from`, `u32::try_from`, `usize::try_from` with typed fallbacks/errors. Clippy `-D warnings` must be clean on all targets (watch `too_many_arguments` limit 7, `manual_unwrap_or`, `needless_range_loop`, `redundant_closure`, `bool_to_int_with_if`, `comparison_chain`, `unused_imports`, `type_complexity`).
- Debug vs release equivalence: explicit `i64`/`i128`/`u128` widened arithmetic for delta subtraction, squared distance, and partition cell bounds; zero side effects in `debug_assert!`.
- SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` at top of every new Rust file. Pure LF line endings, no trailing whitespace, `cargo fmt --all -- --check` clean. No `todo!()`/`unimplemented!()`/dummy success/paragraph excuse comments. Every private helper must be used.
- `serde` snapshots use raw primitive fields (`Fixed`/`FixedVec2`/`EntityId` and runtime enums/structs do not derive `Serialize`/`Deserialize` per `PORTING.md` §5.1). Root versioned snapshot DTO (`BrainColumnsSnapshot`) does **NOT** carry `#[serde(deny_unknown_fields)]`; nested DTOs (`BrainSlotSnapshot`, `BrainConfigSnapshot`, `BrainOrderSnapshot`, `BrainEntityIdSnapshot`) **DO** carry `#[serde(deny_unknown_fields)]`. Use **externally tagged** serde enums (NO `#[serde(tag = "...")]`) for binary serializer compatibility (`bincode` v2, per `INC-P2-J` lesson).
- Tests must not be tautological: assert exact raw fixture integers (never built by calling production helpers); negative tests verify a valid counter-case succeeds; mutation-free preflight tests compare complete before/after snapshots and canonical bytes; tests return `Result<(), String>` and use `map_err(|e| e.to_string())?`; no `std::fs`, no floats, no `.unwrap()`/`.expect(` in new tests.

## Clean-room / spec references

- `PLAN.md` §7.2 (phase 5: "Per-unit AI & turrets": `Brain` state machine transitions `Idle`, `MoveTo`, `AttackMove`, `AttackTarget`, `Guard`; turret tracking runs after brain target selection so turrets track newly acquired targets on the same tick).
- `PLAN.md` §7.4 (`AIUpdateInterface (36)` → `Brain { state, target, goal_pos, ... }` + `Turret`).
- `crates/lc-data/tests/fixtures/data/objects.data`: all 39 units use `vision_range = "220"` (`220 * 65_536 = 14_417_920` raw Q16.16); no separate `guard_range`/`auto_acquire` fields exist in `objects.data`, so default `guard_range` matches `vision_range` (`220.0`).
- `PORTING.md` §2 (Rule 3: never store squared distances in `Fixed`, use `i128`/`u128`), §5.1 (raw-primitive snapshot DTOs), §5.8 (dead objects mutate zero state bytes).
- `REVIEW_RULES.md`: Rule 3 scope, Rule 8 explicit transition when a tracked/acquired target dies or despawns, Rule 9 zero floats, Rule 10 no unordered collections/interior mutability and deterministic `EntityId` tie-break on distance ties, Rule 12 panic-free sim, Rule 13 debug/release equivalence, Rule 16 append-only/`deny_unknown_fields`, Rule 17 `SIM_INVARIANTS.tsv` parity, Rule 18 World façade boundary, Rule 32 snapshot totality.

---

## 1. `crates/lc-sim/src/brain.rs` (exact API & semantics)

### Constants

```rust
pub const BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION: u32 = 1;
/// Default unit vision range matching `objects.data` (`220.0` world units in Q16.16).
pub const BRAIN_DEFAULT_VISION_RANGE_RAW: i32 = 14_417_920;
pub const BRAIN_DEFAULT_VISION_RANGE: Fixed = Fixed::from_raw(BRAIN_DEFAULT_VISION_RANGE_RAW);
/// Default unit guard range (`220.0` world units in Q16.16).
pub const BRAIN_DEFAULT_GUARD_RANGE_RAW: i32 = 14_417_920;
pub const BRAIN_DEFAULT_GUARD_RANGE: Fixed = Fixed::from_raw(BRAIN_DEFAULT_GUARD_RANGE_RAW);
/// Arrival radius shared with motion waypoint popping (`1.0` world unit in Q16.16).
pub const BRAIN_ARRIVAL_RADIUS_RAW: i32 = MOTION_ARRIVAL_RADIUS_RAW;
pub const BRAIN_ARRIVAL_RADIUS: Fixed = Fixed::from_raw(BRAIN_ARRIVAL_RADIUS_RAW);
```

### Runtime Types (no `Serialize`/`Deserialize` per `PORTING.md` §5.1)

- `#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub enum BrainError { InvalidConfig, InvalidState, InvalidEntity, AlreadyAttached, NotAttached, InvalidTarget, Desynchronized, InvalidSnapshot }` implementing `std::fmt::Display` and `std::error::Error`.
- `#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub enum BrainOrder { Idle, MoveTo(FixedVec2), AttackMove(FixedVec2), AttackTarget(EntityId), Guard(FixedVec2) }`:
  - `pub const fn kind_code(self) -> u8`: `Idle => 0`, `MoveTo(_) => 1`, `AttackMove(_) => 2`, `AttackTarget(_) => 3`, `Guard(_) => 4`.
  - `pub const fn as_str(self) -> &'static str`: `"idle"`, `"move_to"`, `"attack_move"`, `"attack_target"`, `"guard"`.
- `#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub struct BrainConfig { pub vision_range: Fixed, pub guard_range: Fixed, pub auto_acquire: bool, pub can_move: bool, pub weapon_slot: WeaponSlotIndex }`:
  - `Default`: `vision_range: BRAIN_DEFAULT_VISION_RANGE`, `guard_range: BRAIN_DEFAULT_GUARD_RANGE`, `auto_acquire: true`, `can_move: true`, `weapon_slot: WeaponSlotIndex::Primary`.
  - `pub fn validate(&self) -> Result<(), BrainError>`: requires `self.vision_range >= Fixed::ZERO && self.guard_range >= Fixed::ZERO` (else `Err(BrainError::InvalidConfig)`).
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct BrainState { config: BrainConfig, order: BrainOrder, acquired_target: Option<EntityId> }`:
  - `pub fn new(config: BrainConfig) -> Result<Self, BrainError>`: validates `config`; returns `order: BrainOrder::Idle`, `acquired_target: None`.
  - `pub fn from_parts(config: BrainConfig, order: BrainOrder, acquired_target: Option<EntityId>) -> Result<Self, BrainError>`:
    1. `config.validate()?`
    2. If `!config.can_move && matches!(order, BrainOrder::MoveTo(_) | BrainOrder::AttackMove(_))` → `Err(BrainError::InvalidState)`.
    3. Match `order`:
       - `BrainOrder::AttackTarget(tid)`: require `valid_entity_id_bounds(tid)` (`InvalidTarget`) AND `acquired_target.is_none()` (`InvalidState`).
       - `BrainOrder::MoveTo(_)`: require `acquired_target.is_none()` (`InvalidState`).
       - `BrainOrder::Idle | BrainOrder::AttackMove(_) | BrainOrder::Guard(_)`: if `let Some(tid) = acquired_target`, require `config.auto_acquire` (`InvalidState`) AND `valid_entity_id_bounds(tid)` (`InvalidTarget`).
  - `pub fn set_order(&mut self, order: BrainOrder) -> Result<(), BrainError>`: validates `!self.config.can_move && matches!(order, MoveTo(_) | AttackMove(_))` (`InvalidState`) and `AttackTarget(tid)` bounds (`InvalidTarget`) **before** mutating; sets `self.order = order` and `self.acquired_target = None`.
  - `pub fn stop(&mut self)`: sets `self.order = BrainOrder::Idle` and `self.acquired_target = None`.
  - Read-only `pub const fn` getters:
    - `config(&self) -> &BrainConfig`
    - `order(&self) -> BrainOrder`
    - `acquired_target(&self) -> Option<EntityId>`
    - `effective_target(&self) -> Option<EntityId>`: `match self.order { BrainOrder::AttackTarget(tid) => Some(tid), _ => self.acquired_target }`.
- `#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub struct TargetQuery { pub attacker: EntityId, pub search_origin: FixedVec2, pub search_radius: Fixed, pub weapon: WeaponKind }`.

### Pure Deterministic Helpers (zero floats, exact `i128`/`u128` squared math)

Private helpers:
- `fn valid_entity_id_bounds(id: EntityId) -> bool`: `usize::try_from(id.slot()).is_ok_and(|s| s < MAX_ENTITY_SLOTS) && id.generation() >= 1`.
- `fn dist_sq_u128(a: FixedVec2, b: FixedVec2) -> u128`: `let dx = (i128::from(b.x.to_raw()) - i128::from(a.x.to_raw())).unsigned_abs(); let dy = (i128::from(b.y.to_raw()) - i128::from(a.y.to_raw())).unsigned_abs(); dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))`. (Note: exact because max `|dx| = 2^32 - 1`, so `dx^2 + dy^2 < 2^65 << u128::MAX`.)
- `fn radius_sq_u128(radius: Fixed) -> u128`: `let r = u128::try_from(radius.max(Fixed::ZERO).to_raw()).unwrap_or(0); r.saturating_mul(r)`.
- `fn clamped_search_cells(origin: FixedVec2, radius: Fixed) -> (PartitionCell, PartitionCell)`: computes `ox = i64::from(origin.x.to_raw())`, `oy = i64::from(origin.y.to_raw())`, `r = i64::from(radius.max(Fixed::ZERO).to_raw())`, `cell_size = i64::from(PARTITION_CELL_SIZE_RAW)`, `min_c = i64::from(MIN_PARTITION_CELL)`, `max_c = i64::from(MAX_PARTITION_CELL)`; clamps `(o ± r).div_euclid(cell_size)` into `[min_c, max_c]` and converts via `i32::try_from(...).unwrap_or(...)`.

Public helpers:
1. `pub fn is_within_radius_2d(origin: FixedVec2, point: FixedVec2, radius: Fixed) -> bool`:
   - If `radius < Fixed::ZERO`, returns `false`.
   - Returns `dist_sq_u128(origin, point) <= radius_sq_u128(radius)`.
2. `pub fn acquire_nearest_enemy<F>(query: &TargetQuery, arena: &EntityArena, components: &EntityColumns, partition: &PartitionGrid, mut target_kind: F) -> Result<Option<EntityId>, BrainError> where F: FnMut(EntityId) -> UnitKindClass`:
   - Fail-closed validation (zero mutation):
     - `components.slot_count() == arena.slot_count()` and `partition.len() == arena.live_count()` (else `Desynchronized`).
     - `query.search_radius >= Fixed::ZERO` (else `InvalidConfig`).
     - `arena.is_alive(query.attacker)` (else `InvalidEntity`).
     - `let attacker_owner = components.owner(arena, query.attacker).ok_or(BrainError::Desynchronized)?;`
   - Calls `let (min_cell, max_cell) = clamped_search_cells(query.search_origin, query.search_radius);` and `partition.query_cells(min_cell, max_cell)`.
   - `let radius_sq = radius_sq_u128(query.search_radius);`
   - `let profile = query.weapon.profile();`
   - `let mut best: Option<(u128, EntityId)> = None;`
   - For each `cand` in candidates:
     - If `cand == query.attacker` { `continue;` }
     - Require `arena.is_alive(cand)` and `components.owner`, `components.transform`, `components.health` all `Some` (else `Err(BrainError::Desynchronized)`).
     - Skip if `cand_owner == attacker_owner` or `cand_health.is_effectively_dead()`.
     - Skip if `!profile.can_target_domain(cand_transform.altitude() > Fixed::ZERO, target_kind(cand))`.
     - `let d_sq = dist_sq_u128(query.search_origin, cand_transform.position());`
     - If `d_sq > radius_sq` { `continue;` }
     - Update `best` if `best.is_none_or(|(best_d, best_id)| (d_sq, cand) < (best_d, best_id))` (deterministic `EntityId` tie-break per Rule 10).
   - Returns `Ok(best.map(|(_, id)| id))`.

### Generation-Owned `BrainColumns`

Private `struct BrainEntry { owner: EntityId, state: BrainState }`.
`#[derive(Clone, Debug, Default, PartialEq, Eq)] pub struct BrainColumns { slots: Vec<Option<BrainEntry>> }`.

Methods:
- `pub const fn new() -> Self`
- `pub fn slot_count(&self) -> usize`
- `pub fn live_count(&self) -> usize` (counts `Some` entries, matching sibling columns)
- `pub fn is_empty(&self) -> bool`
- `pub fn attach(&mut self, arena: &EntityArena, id: EntityId, state: BrainState) -> Result<(), BrainError>`:
  - Preflight **before** resizing (zero mutation on error): `self.slots.len() > arena.slot_count()` → `Desynchronized`; `!arena.is_alive(id)` → `InvalidEntity`; `slot_idx >= arena.slot_count()` → `InvalidEntity`; existing entry with `owner == id` → `AlreadyAttached`; `state.effective_target() == Some(id)` → `InvalidTarget`.
  - Resizes to `arena.slot_count()` with `None`, writes `Some(BrainEntry { owner: id, state })`.
- `pub fn detach(&mut self, id: EntityId) -> bool`: clears entry only if `existing.owner == id` (takes no arena, matching sibling columns).
- `pub fn get(&self, arena: &EntityArena, id: EntityId) -> Option<&BrainState>`: requires `arena.is_alive(id)` and exact `owner == id`.
- `pub fn set_order(&mut self, arena: &EntityArena, id: EntityId, order: BrainOrder) -> Result<(), BrainError>`:
  - Checks `self.slots.len() > arena.slot_count()` → `Desynchronized`; `!arena.is_alive(id)` → `InvalidEntity`; if `BrainOrder::AttackTarget(tid)` and `(!valid_entity_id_bounds(tid) || tid == id)` → `InvalidTarget`; looks up `Some(Some(entry)) if entry.owner == id` (else `NotAttached`); delegates to `entry.state.set_order(order)`.
- `pub fn stop(&mut self, arena: &EntityArena, id: EntityId) -> Result<(), BrainError>`:
  - Checks `self.slots.len() > arena.slot_count()` → `Desynchronized`; `!arena.is_alive(id)` → `InvalidEntity`; looks up active entry matching `owner == id` (else `NotAttached`); calls `entry.state.stop()`.
- `pub fn advance_all<F>(&mut self, arena: &EntityArena, components: &EntityColumns, partition: &PartitionGrid, weapons: &WeaponColumns, turrets: &mut TurretColumns, mut target_kind: F) -> Result<u32, BrainError> where F: FnMut(EntityId) -> UnitKindClass` (6 non-self args, within Clippy 7-arg limit):
  - **Atomic mutation-free preflight:**
    - Require `self.slots.len() == arena.slot_count()`, `components.slot_count() == arena.slot_count()`, `partition.len() == arena.live_count()`, `weapons.slot_count() <= arena.slot_count()`, `turrets.slot_count() <= arena.slot_count()`.
    - For every `id` in `arena.iter_alive()`: require `components.transform(arena, id)`, `components.owner(arena, id)`, and `components.health(arena, id)` are all `Some`, and `partition.cell_of(id) == Some(partition_cell_of(transform.position()))`.
    - Any failure returns `Err(BrainError::Desynchronized)` with zero mutation to `self` or `turrets`.
  - Collect ascending `alive_ids: Vec<EntityId> = arena.iter_alive().collect();` (already ascending by slot).
  - For each `id` in `alive_ids`:
    - Skip if slot absent or `entry.owner != id` (untouched, uncounted).
    - Read `self_owner`, `self_pos = self_transform.position()`, `self_health`.
    - Skip if `self_health.is_effectively_dead()` (`PORTING.md` §5.8, untouched, uncounted — neither brain nor turret is modified).
    - Increment `processed += 1`.
    - Look up `active_weapon: Option<WeaponKind> = weapons.get(arena, id).and_then(|ws| ws.slot(config.weapon_slot)).map(|s| s.weapon())`.
    - Hostile validity check for a candidate `tid`: `tid != id && arena.is_alive(tid) && components.owner(arena, tid).is_some_and(|o| o != self_owner) && components.health(arena, tid).is_some_and(|h| !h.is_effectively_dead()) && components.transform(arena, tid).is_some_and(|t| active_weapon.is_none_or(|w| w.profile().can_target_domain(t.altitude() > Fixed::ZERO, target_kind(tid))))`. (When `active_weapon` is `None`, auto-acquisition does not fire because it requires `Some(wep)`, while an existing explicit `AttackTarget` remains tracked unless dead/friendly/invalid.)
    - Order step (read-only snapshot of config/order/acquired first, then apply update to `self.slots[slot_idx]`; propagate `acquire_nearest_enemy(...)?` with `?`):
      - `BrainOrder::MoveTo(dest)`: if `is_within_radius_2d(self_pos, dest, BRAIN_ARRIVAL_RADIUS)` → `order = BrainOrder::Idle` (no same-tick auto-acquire).
      - `BrainOrder::AttackTarget(tid)`: if `!is_valid_hostile(tid)` → `order = BrainOrder::Idle` (Rule 8).
      - `BrainOrder::Idle`:
        - If `let Some(tid) = acquired_target`: if `!is_valid_hostile(tid)` or `!is_within_radius_2d(self_pos, target_pos, config.vision_range)` → `acquired_target = None`.
        - If `acquired_target.is_none() && config.auto_acquire`: if `let Some(wep) = active_weapon`, run `acquire_nearest_enemy` with `(id, self_pos, config.vision_range, wep)` and set `acquired_target`.
      - `BrainOrder::AttackMove(dest)`:
        - If `let Some(tid) = acquired_target`: if `!is_valid_hostile(tid)` or `!is_within_radius_2d(self_pos, target_pos, config.vision_range)` → `acquired_target = None`.
        - If `acquired_target.is_none() && config.auto_acquire`: if `let Some(wep) = active_weapon`, run `acquire_nearest_enemy` with `(id, self_pos, config.vision_range, wep)` and set `acquired_target`.
        - If `acquired_target.is_none() && is_within_radius_2d(self_pos, dest, BRAIN_ARRIVAL_RADIUS)` → `order = BrainOrder::Idle`.
      - `BrainOrder::Guard(anchor)`:
        - If `let Some(tid) = acquired_target`: if `!is_valid_hostile(tid)` or `!is_within_radius_2d(anchor, target_pos, config.guard_range)` → `acquired_target = None`.
        - If `acquired_target.is_none() && config.auto_acquire`: if `let Some(wep) = active_weapon`, run `acquire_nearest_enemy` with `(id, anchor, config.guard_range, wep)` and set `acquired_target`.
    - Turret aim sync (preserve `TurretState::aligned` on steady targets; copy `let current_target = turrets.get(arena, id).map(TurretState::target);` before calling `set_target`/`clear_target`):
      - If `let Some(current_target) = current_target`:
        - `Some(tid) = effective_target`: if `current_target != Some(TurretTarget::Entity(tid))`, call `let _ = turrets.set_target(arena, id, TurretTarget::Entity(tid));`.
        - `None`: if `current_target.is_some()`, call `let _ = turrets.clear_target(arena, id);`.
  - Note: in `acquire_nearest_enemy`, `target_kind` closure is called only for candidate checks; avoid double-borrowing `self.slots` across the closure/helper call by computing the updated `(order, acquired_target)` using a short borrow before writing back to `entry.state`.
  - Returns `Ok(processed)`.
- `pub fn to_snapshot(&self, arena: &EntityArena) -> BrainColumnsSnapshot`: pads trailing `None` to `arena.slot_count()`.
- `pub fn from_snapshot(arena: &EntityArena, snap: &BrainColumnsSnapshot) -> Result<Self, BrainError>`:
  - Rejects `snap.format_version != BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION`, `snap.slots.len() > MAX_ENTITY_SLOTS`, `snap.slots.len() != arena.slot_count()`.
  - Builds `in_free` mask from `arena.to_snapshot().free_list`.
  - For each `(idx, slot_snap)`:
    - Rejects `owner_generation == 0 || owner_generation > arena_slot.generation`.
    - Rejects `owner_generation == arena_slot.generation && !arena_slot.alive && is_reusable_dead` (including reusable `u32::MAX` free-list entries; strictly stale `< current` and retired non-free-list `u32::MAX` dead entries accepted inert).
    - Parses `weapon_slot` via `WeaponSlotIndex::from_code`, builds `BrainConfig`, parses `BrainOrderSnapshot`, builds `BrainState::from_parts(...)`.
    - Rejects self-target where `state.effective_target() == Some(owner)`.
- `pub fn write_canonical(&self, arena: &EntityArena, w: &mut CanonicalWriter)`:
  - `slot_len = self.slots.len().max(arena.slot_count())`; writes `u32 slot_len`.
  - Per slot:
    - Absent: `w.write_bool(false)` (1B).
    - Present: `w.write_bool(true)` (1B) + `owner_generation: u32` (4B) + config `11B` (`vision_range i32`, `guard_range i32`, `auto_acquire u8`, `can_move u8`, `weapon_slot u8`) + order (`0u8` 1B | `1u8 + x i32 + y i32` 9B | `2u8 + x i32 + y i32` 9B | `3u8 + slot u32 + gen u32` 9B | `4u8 + x i32 + y i32` 9B) + acquired (`false` 1B | `true + slot u32 + gen u32` 9B).
  - Sizes: empty `4B`, 1-slot absent `5B`, present `18B` (`Idle`+`None`), `26B` (`Idle`+`Some` or non-`Idle`+`None`), `34B` (non-`Idle`+`Some`).

### Snapshot DTOs (`PORTING.md` §5.1, Rule 16, externally tagged enums)

- Root (NO `deny_unknown_fields`):
  `pub struct BrainColumnsSnapshot { pub format_version: u32, pub slots: Vec<Option<BrainSlotSnapshot>> }`
- Nested (all carry `#[serde(deny_unknown_fields)]`):
  - `pub struct BrainConfigSnapshot { pub vision_range_raw: i32, pub guard_range_raw: i32, pub auto_acquire: bool, pub can_move: bool, pub weapon_slot: u8 }`
  - `pub struct BrainEntityIdSnapshot { pub slot: u32, pub generation: u32 }`
  - `#[serde(deny_unknown_fields)] pub enum BrainOrderSnapshot { Idle, MoveTo { x: i32, y: i32 }, AttackMove { x: i32, y: i32 }, AttackTarget { slot: u32, generation: u32 }, Guard { x: i32, y: i32 } }`
  - `pub struct BrainSlotSnapshot { pub owner_generation: u32, pub config: BrainConfigSnapshot, pub order: BrainOrderSnapshot, pub acquired_target: Option<BrainEntityIdSnapshot> }`

---

## 2. `crates/lc-sim/src/world.rs` & `crates/lc-sim/src/lib.rs` edits

1. `SNAPSHOT_FORMAT_VERSION: u32 = 10` (was `9`).
2. Add `pub brains: BrainColumnsSnapshot` to `WorldSnapshot` and private `brains: BrainColumns` to `World` immediately after `turrets` (before `partition`).
3. Initialize `brains: BrainColumns::new()` in `World::new`.
4. Add read-only accessors:
   - `pub fn entity_brain(&self, id: EntityId) -> Option<&BrainState>`
   - `pub fn brains(&self) -> &BrainColumns`
5. In `World::step_tick()`, Phase 5 immediately after `self.pathfinder.process_tick(...)` and immediately before `self.turrets.advance_all(...)`:
   ```rust
   let _ = self.brains.advance_all(
       &self.entities,
       &self.components,
       &self.partition,
       &self.weapons,
       &mut self.turrets,
       |_| UnitKindClass::Other,
   );
   ```
   (Note: `UnitKindClass::Other` matches `DamageTargetMeta::default().kind` in `projectile.rs` until unit template metadata is wired in a later increment; `World` has no `lc-data` dependency.)
6. `World::to_snapshot` writes `brains: self.brains.to_snapshot(&self.entities)`.
7. `World::from_snapshot` restores `brains` immediately after `turrets` and before `partition`.
8. `World::hash_state` writes `self.brains.write_canonical(&self.entities, &mut w);` immediately after `self.turrets.write_canonical(&self.entities, &mut w)` and before `self.partition.write_canonical(&mut w)`.
9. `crates/lc-sim/src/lib.rs`: add `mod brain;` and re-export all public constants, enums, structs, and functions from `brain`.

---

## 3. Canonical World Byte-Length Deltas (`SNAPSHOT_FORMAT_VERSION = 10`)

| Fixture | v9 bytes | v10 delta | v10 bytes |
|---|---:|---:|---:|
| Empty world (`0` slots) | 142 | +4 (`u32(0)`) | **146** |
| `p2b` one-entity all-None | 231 | +5 (`u32(1) + u8(0)`) | **236** |
| `p2c` manual (`0` slots) | 176 | +4 (`u32(0)`) | **180** |
| `p2e` motion-present (`1` slot) | 252 | +5 (`u32(1) + u8(0)`) | **257** |
| `p2g` physics-present (`1` slot) | 268 | +5 (`u32(1) + u8(0)`) | **273** |
| `p2h` weapons-present (`1` slot) | 248 | +5 (`u32(1) + u8(0)`) | **253** |
| `p2i` projectile-present (`1` slot) | 289 | +5 (`u32(1) + u8(0)`) | **294** |
| `p2j` one-entity turret aiming at `Position` (`1` slot) | 277 | +5 (`u32(1) + u8(0)`) | **282** |
| `p2k` two-entity (`player_count = 2`, distinct cells `(0,0)` & `(1,0)`, slot 0 `Guard`+`Some(id1)` `34B`, slot 1 `None` `1B`) | — | exact manual sum | **359** |

Verify `p2k` sum: `arena 18 + components 124 + motions 6 + physics 6 + weapons 6 + projectiles 12 + turrets 6 + brains 39 + partition 44 + path_grid 9 + pathfinder 9 + scalars 80 (player_count=2) = 359`.

---

## 4. `docs/godot-port/SIM_INVARIANTS.tsv` edits

Append 4 new rows:
- `SI-P2K-01`: `BrainColumns` / `slots[i] (owner + config + presence)` (Y/Y, padded to `arena.slot_count()`, 18/26/34B present record, after `TurretColumns` before `PartitionGrid`).
- `SI-P2K-02`: `BrainColumns` / `slots[i].state.order` (Y/Y, closed invariants in `BrainState::from_parts`, externally tagged `BrainOrderSnapshot`, Phase-5 `advance_all` transitions `MoveTo`/`AttackMove` arrival → `Idle`, dead/friendly/invalid `AttackTarget` → `Idle`).
- `SI-P2K-03`: `BrainColumns` / `slots[i].state.acquired_target` (Y/Y, `None` when `MoveTo`/`AttackTarget` or `!auto_acquire`, self-target rejected, cleared on dead/friendly/out-of-range/wrong-domain in Phase 5).
- `SI-P2K-04`: `World` / `brains` (Y/Y, Phase-5 `self.brains.advance_all` after `pathfinder.process_tick` and before `turrets.advance_all`, `SNAPSHOT_FORMAT_VERSION == 10`, canonical order & byte lengths `146/236/180/257/273/253/294/282/359`).

Update ordering/size/version/phase notes on `SI-P2B-05`, `SI-P2B-07`, `SI-P2B-08`, `SI-P2C-09`, `SI-P2E-01`, `SI-P2E-04`, `SI-P2G-01`, `SI-P2G-04`, `SI-P2H-01`, `SI-P2H-04`, `SI-P2I-03`, `SI-P2J-01`, `SI-P2J-04` while preserving all existing `test_ids`, 11 tab-separated columns, pure LF, and trailing newline.

---

## 5. Required Tests (10 new: `188 -> 198`)

### Unit tests in `crates/lc-sim/src/brain.rs` (6 tests)
1. `brain_config_defaults_and_state_invariants` — exact default constants (`14_417_920`, `14_417_920`, `65_536`), rejects negative vision/guard range, rejects `!can_move` with `MoveTo`/`AttackMove`, rejects `MoveTo`/`AttackTarget` with `acquired_target.is_some()`, rejects `!auto_acquire` with `acquired_target.is_some()`, rejects out-of-bounds/gen-0 target ids, verifies `set_order` mutation-free error and `stop()` clearing.
2. `is_within_radius_2d_exact_boundary_and_extreme_coords` — negative radius returns `false`, exact `(3, 4)` vs radius `5` returns `true`, `(3, 4)` vs `5 - 1 raw` returns `false`, extreme `i32::MIN..=i32::MAX` coords stay panic-free with exact `u128` comparison.
3. `acquire_nearest_enemy_tiebreak_domain_dead_and_friendly_filters` — skips self/friendly/effectively-dead/non-targetable-airborne (rifle vs airborne infantry), picks strictly closer enemy, deterministic lower `EntityId` tie-break when equidistant, negative-coord search cells across cell boundaries, rejects negative radius/`InvalidEntity`/`Desynchronized`.
4. `brain_columns_lifecycle_self_target_and_stale_owner` — `attach` pre-resize immutability on `AlreadyAttached` & self-target, `set_order`/`stop` errors (`NotAttached`, `InvalidTarget`, `Desynchronized`), `detach` exact-owner only, stale-owner preserved inert across slot reuse until replaced.
5. `brain_columns_advance_all_preflight_orders_and_turret_sync` — atomic mutation-free preflight (`slots.len()`, `components.slot_count()`, `partition.len()`, `weapons.slot_count()`, `turrets.slot_count()`, missing component, mismatched partition cell leave earlier brain & turret untouched); `MoveTo` arrival → `Idle` without same-tick acquire; `AttackTarget` clears on dead/friendly/domain-mismatch; `AttackMove` holds order while target acquired and clears to `Idle` once arrived with no target; `Guard` searches around anchor (not self pos); dead owner frozen & uncounted; steady target preserves `TurretState::is_aligned()`.
6. `brain_columns_snapshot_validation_u32_max_and_deny_unknown_fields` — canonical lengths `4/5/18/26/34B`, version/length/`owner_generation` (`0`, `> current`, reusable dead free-list incl. `u32::MAX`), retired non-free-list `u32::MAX` accepted inert, invalid `weapon_slot`/config/order/self-target, root accepts unknown JSON field while nested DTOs reject unknown fields, externally tagged `BrainOrderSnapshot` JSON shape check.

### Integration tests in `crates/lc-sim/tests/p2k_brains.rs` (4 tests)
1. `world_brains_snapshot_hash_and_exact_manual_canonical_bytes` — empty world `146B`, 2-entity (`player_count = 2`) distinct-cell `(0,0)` & `(1,0)` world with slot 0 `Guard(anchor)` + `acquired_target = Some(id1)` (`34B`) and distinct nonzero values in every field `359B` matching exact `xxhash64(0x4C43_2026_0001_0001, &bytes)`, hash sensitivity across `vision_range`, `guard_range`, `auto_acquire`, `can_move`, `weapon_slot`, `order` variant/coords/target, `acquired_target`.
2. `world_brains_snapshot_validation_matrix` — rejects unsupported `World` version, brain version/length mismatch, invalid `weapon_slot`/config/order/self-target, dead reusable free-list owner (`generation = 2, alive = false, free_list = [0]` with empty `components`/`partition`), and nested unknown JSON fields (with positive counter-case succeeding).
3. `world_step_tick_phase5_brain_acquires_syncs_turret_and_clears_on_death` — World with armed turreted unit at `(0,0)` (primary rifle, `BrainOrder::Idle`, default `natural_yaw = 0`, `recenter_delay_ticks = 2`) and enemy off the natural bearing at `(0,100)` (`z = 0`, within `220` vision range): tick 1 acquires enemy, sets turret target, AND advances turret tracking toward `yaw = 16384` on the same tick; once aligned, subsequent ticks keep `TurretState::is_aligned()` true without resetting alignment; kill enemy → next tick clears `acquired_target` and transitions turret to `Holding(2)` → `Holding(1)` → `Recentering(0)` → `Idle`; dead brain owner stays bit-identical across ticks.
4. `world_mid_brain_snapshot_continuation_parity_and_u64_max_tick` — JSON snapshot mid-engagement matches continuous run across 25 ticks; stepping across `u64::MAX - 1 -> u64::MAX -> 0 -> 1` advances brain + turret state cleanly without wrap glitches.

---

## 6. Machine gate expectations

1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `py -3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json`
4. `cargo test --workspace` and `cargo test --workspace --release` (**198/198 passed, 0 failed, 0 ignored**, `c3_damage_golden` 84,305 oracle assertions)
5. `py -3 scripts/ci_phase0.py` (`CI PHASE 0 PASSED`)
