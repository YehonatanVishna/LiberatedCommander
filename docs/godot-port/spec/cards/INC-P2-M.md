# Spec Card `INC-P2-M` — Phase-9 Death Cleanup, `DestroyDie`/`FXListDie`, `LifetimeUpdate`, and `OCL_GenericDebris`

- **id:** `INC-P2-M`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat)
- **title:** Phase-9 death cleanup, `DestroyDie`/`FXListDie`, `LifetimeUpdate`, and `OCL_GenericDebris`
- **depends_on:** `INC-C3` (`DamageableState`, `UnitKindClass`), `INC-P2-A` (`EntityArena`, `EntityId`, `MAX_ENTITY_SLOTS`), `INC-P2-B` (`EntityColumns`, `PartitionGrid`, `partition_cell_of`), `INC-P2-C` (`Pathfinder::cancel`), `INC-P2-E`/`INC-P2-F` (`MotionColumns::detach`), `INC-P2-G` (`PhysicsConfig`, `PhysicsState`, `PHYSICS_MASS_DEBRIS`, `integrate_physics`, `PhysicsColumns::detach`), `INC-P2-H` (`WeaponColumns::detach`), `INC-P2-J` (`TurretColumns::detach`), `INC-P2-K` (`BrainColumns::detach`, `SNAPSHOT_FORMAT_VERSION == 10`), `INC-P2-L` (Phase-5 brain/pathfinder/turret execution, Phase-8 cooldowns/projectiles/auto-fire), `lc-math` (`Angle`, `CanonicalWriter`, `Fixed`, `FixedVec2`, `LogicRng`, `cos`, `sin`, `xxhash64`)
- **non-goals:** **no** `SlowDeath` or `CreateObjectDie` (0 generated instances in `ini_tables_spec.json`); **no** `OCL_ParadropCoalition`, `OCL_AmbushInsurgents`, or `OCL_OrbitalStrike` (Phase 3 powers); **no** container occupant ejection/death (`GarrisonContain`/`TransportContain`, Phase 3); **no** XP/rank/Cash Bounty awards (Phase 10); **no** shroud updates (Phase 11); **no** victory checking (Phase 12); **no** `lc-data` dependency in `lc-sim`; **no** audio/particle/FX playback or Godot rendering; **no** new `SimCommand` variants or public `World` mutators; **no** Tank turning-radius steering slowdown follow-up; **no** edits to `brain.rs`, `clock.rs`, `combat.rs`, `components.rs`, `entity.rs`, `execution.rs`, `locomotor.rs`, `motion.rs`, `partition.rs`, `path_grid.rs`, `path_ops.rs`, `pathfinder.rs`, `physics.rs`, `projectile.rs`, `turret.rs`, or `weapon.rs`.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-sim/src/death.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; ~550–800 non-test lines + >= 6 unit tests).
2. `crates/lc-sim/src/world.rs` (**EDIT** — bump `SNAPSHOT_FORMAT_VERSION` `10 -> 11`; add `lifecycles: LifecycleColumnsSnapshot`, `debris: DebrisStoreSnapshot`, `last_tick_death_events: Vec<DeathEventSnapshot>` on `WorldSnapshot` and corresponding private fields on `World` immediately after `brains` and before `partition`; add read-only getters `entity_lifecycle`, `lifecycles`, `debris`, `last_tick_death_events`; Phase-6 `self.debris.advance_physics(Fixed::ZERO)` immediately after `self.physics.advance_all(...)`; Phase-9 `advance_death_cleanup(...)` immediately after Phase-8 `advance_auto_fire(...)` and before the end-of-tick `self.rng.next_u64()` draw; update `World::new`, `to_snapshot`, `from_snapshot`, `hash_state`).
3. `crates/lc-sim/src/lib.rs` (**EDIT** — add `mod death;` and re-export all public items from `death`).
4. `crates/lc-sim/tests/p2m_death_debris_lifetime.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; >= 4 integration tests).
5. Compatibility-only edits to existing integration tests (ONLY bump `SNAPSHOT_FORMAT_VERSION` `10 -> 11`, initialize `snap.lifecycles`, `snap.debris`, `snap.last_tick_death_events` to empty aligned snapshots where `WorldSnapshot`s are constructed/mutated, and splice the empty canonical bytes immediately after `brains` and before `partition` in manual byte buffers — `[0,0,0,0]`/`[1,0,0,0,0]`/`[2,0,0,0,0,0]` for `lifecycles`, `[1,0,0,0,0,0,0,0,0,0,0,0]` (12B) for `debris`, `[0,0,0,0]` (4B) for `last_tick_death_events`; keep every existing test name and behavioral assertion completely intact):
   - `crates/lc-sim/tests/p2a_entity_arena_clock.rs` (`L442`, helper `attach_default_components` near `L98`)
   - `crates/lc-sim/tests/p2b_components_partition.rs` (`L142`–`L143`, helper near `L66`, `L459` `236 -> 257`, `L504` `146 -> 166`)
   - `crates/lc-sim/tests/p2c_pathfinder.rs` (`L86`, `L296` `180 -> 200`, `L342` `146 -> 166`)
   - `crates/lc-sim/tests/p2e_motion_state.rs` (`L96`, helper near `L37`, `L261` `257 -> 278`, `stale_world` near `L419`)
   - `crates/lc-sim/tests/p2f_motion_integration.rs` (`L150`, helper near `L66`, inline builders `snap` near `L452`, `stale_snap` near `L519`, `positive_snap` near `L598`)
   - `crates/lc-sim/tests/p2g_physics.rs` (`L164`, helper near `L64`, `L334` `273 -> 294`, `L372` `146 -> 166`, `stale_world` near `L488`)
   - `crates/lc-sim/tests/p2h_weapons.rs` (`L132`, helper near `L57`, `L443` `253 -> 274`, `stale_world` near `L590`)
   - `crates/lc-sim/tests/p2i_projectiles_combat.rs` (`L103`, `L209` `146 -> 166`, `L308` `294 -> 315`, inline builders near `L96` and `L249`)
   - `crates/lc-sim/tests/p2j_turrets.rs` (`L148`–`L149`, helper near `L139`, `L180` `146 -> 166`, `L271` `282 -> 303`, inline builders near `L213`, `L488`, `L665`)
   - `crates/lc-sim/tests/p2k_brains.rs` (`L179`–`L180`, helper near `L170`, `L211` `146 -> 166`, `L356` `359 -> 381`, inline builders near `L276`, `L582`)
   - `crates/lc-sim/tests/p2l_execution.rs` (`L800`–`L801`, inline builders near `L122`, `L359`, `L470`, `L575`, `L809`)
6. `docs/godot-port/SIM_INVARIANTS.tsv` (**EDIT** — append `SI-P2M-01..06` and update ordering/size/version/phase notes on `SI-P2B-05`, `SI-P2B-07`, `SI-P2B-08`, `SI-P2C-09`, `SI-P2E-01`, `SI-P2E-04`, `SI-P2G-01`, `SI-P2G-04`, `SI-P2H-01`, `SI-P2H-04`, `SI-P2I-03`, `SI-P2J-01`, `SI-P2J-04`, `SI-P2K-01`, `SI-P2K-04`; preserve header, row order, 11 tab-separated columns, pure LF, trailing newline, and all existing `test_ids`).

## NEVER-EDIT / locked files

- `crates/lc-sim/src/{brain,clock,combat,components,entity,execution,locomotor,motion,partition,path_grid,path_ops,pathfinder,physics,projectile,turret,weapon}.rs`; `crates/lc-math/**`, `crates/lc-data/**`, `crates/lc-net/**`, `crates/lc-gdext/**`, `crates/lc-soak/**`; all `Cargo.toml`/`Cargo.lock`.
- `docs/godot-port/LOCKED_ORACLES.json`, `docs/godot-port/oracles/**`, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this already-committed card), `docs/godot-port/BEHAVIOR_PARITY.tsv`, `LICENSE.md`, `tools/**`, `scripts/**`, `godot/**`, `crates/lc-sim/tests/c3_damage_golden.rs`, `crates/lc-sim/tests/p2d_path_ops.rs`.

## Hard rules (machine gates enforce)

- **Do NOT run `cargo`, `rustc`, `rustfmt`, `clippy`, or `git`.** Orchestrator runs all builds/tests/rustfmt/commits serially.
- Non-test code in `lc-sim`: zero floats (`f32`/`f64` tokens or float literals), zero `HashMap`/`HashSet`, zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`/`Instant`/`SystemTime`, zero `std::fs` (also forbidden in tests by Clippy `disallowed_methods`), zero `.unwrap()`/`.expect(`. Use `Result`/`Option` + `match`/`if let`/`?`.
- Avoid narrowing/raw `as` casts: use `i64::from`, `i128::from`, `u128::from`, `i32::try_from`, `u32::try_from`, `u16::try_from`, `usize::try_from` with typed fallbacks/errors. Clippy `-D warnings` must be clean on all targets (`too_many_arguments` limit 7 — bundle parameters in a context struct where needed; `manual_unwrap_or`, `needless_range_loop`, `redundant_closure`, `bool_to_int_with_if`, `comparison_chain`, `unused_imports`, `type_complexity`).
- Debug vs release equivalence: explicit `wrapping_*`/`saturating_*`/`checked_*` arithmetic; zero side effects in `debug_assert!`.
- SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` at top of every new Rust file. Pure LF line endings, no trailing whitespace, `cargo fmt --all -- --check` clean. No `todo!()`/`unimplemented!()`/dummy success/paragraph excuse comments. Every private helper must be used.
- `serde` snapshots use raw primitive fields (`Fixed`/`FixedVec2`/`Angle`/`EntityId` and runtime enums/structs do not derive `Serialize`/`Deserialize` per `PORTING.md` §5.1). Root versioned snapshot DTOs (`LifecycleColumnsSnapshot`, `DebrisStoreSnapshot`) do **NOT** carry `#[serde(deny_unknown_fields)]`; nested DTOs (`LifecycleSlotSnapshot`, `DeathBehaviorSnapshot`, `ActiveDebrisSnapshot`, `DeathEventSnapshot`) **DO** carry `#[serde(deny_unknown_fields)]`. Use externally tagged enums only (no `#[serde(tag = "...")]`).
- Tests must not be tautological: assert exact raw fixture integers (never built by calling production helpers); negative tests verify a valid counter-case succeeds; mutation-free preflight tests compare complete before/after snapshots and canonical bytes; RNG tests verify non-degeneracy across multiple distinct outputs (Rule 29); tests return `Result<(), String>` and use `map_err(|e| e.to_string())?`; no `std::fs`, no floats, no `.unwrap()`/`.expect(` in new tests.

## Clean-room / spec references

- `PLAN.md` §7.2 Phase 9 (`DestroyDie` + `FXListDie` + `LifetimeUpdate` + `OCL_GenericDebris`): process dead entities once in ascending slot order, emit death FX event, spawn OCL debris, remove from partition/pathfinder/columns, free entity slot; expire temporary lifetime objects directly.
- `docs/godot-port/spec/ini_tables_spec.json` & `tools/asset_gen/ini/gen_ini_objects.py:215-221,413-419,588-599`:
  - `DestroyDie` = 71, `FXListDie` = 71 (32 buildings -> `FX_ExplosionLarge`, 11 infantry/hero -> `FX_BulletHit`, 28 non-infantry -> `FX_ExplosionMed`), `LifetimeUpdate` = 1 (`GenericDebris`: `MinLifetime = 3000 ms` -> `90` ticks, `MaxLifetime = 6000 ms` -> `180` ticks), `SlowDeath` = 0, `CreateObjectDie` = 0.
  - The 20 world objects lack `DestroyDie`/`FXListDie`; entities with `None` in `LifecycleColumns` are left untouched in Phase 9 (preserving `p2j_turrets.rs` & `p2k_brains.rs` dead-owner freeze assertions with zero weakening).
- `tools/asset_gen/ini/gen_ini_combat.py:529-536` & `SPEC_FREEZE.md` §8: `OCL_GenericDebris` (`CreateDebris`, `ModelNames = prop_debris`, `Count = 3`, `Mass = 25.0` -> `PHYSICS_MASS_DEBRIS_RAW = 1_638_400`, `Disposition = LIKE_EXISTING RANDOM_FORCE`). Because the generated INI omits force magnitude/pitch fields, `INC-P2-M` defines explicit fixed-point launch constants (`50..=125` force -> `2..=5 u/tick`, `30..=70 deg` pitch).
- `GeneralsMD/.../Update/LifetimeUpdate.cpp:68-84` & `Object/ObjectCreationList.cpp:588-604,1043-1211` (clean-room open-source engine in repo): `LifetimeUpdate` clamps delay `>= 1` tick; OCL `CreateDebris` uses `LIKE_EXISTING` origin, sets `Mass = 25.0` & `allow_bouncing = true`, applies spherical random force `(mag * cos(pitch) * cos(az), mag * cos(pitch) * sin(az), mag * sin(pitch))`, and inherits `GenericDebris` lifetime `[90, 180]`.
- `PORTING.md` §5.1 (raw-primitive DTOs), §5.8 (dead objects mutate zero bytes; LIFO slot reuse via `EntityArena`), `REVIEW_RULES.md` Rules 3, 8, 9, 10, 11, 12, 13, 14, 16, 17, 18, 28, 29, 32.

---

## 1. `crates/lc-sim/src/death.rs` (exact API & semantics)

### Constants

```rust
pub const LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION: u32 = 1;
pub const DEBRIS_STORE_SNAPSHOT_FORMAT_VERSION: u32 = 1;
pub const MAX_ACTIVE_DEBRIS: usize = 2_048;
pub const OCL_GENERIC_DEBRIS_COUNT: u32 = 3;
/// `ceil(3000ms * 30 / 1000)` ticks (`GenericDebris` `MinLifetime`).
pub const DEBRIS_MIN_LIFETIME_TICKS: u32 = 90;
/// `ceil(6000ms * 30 / 1000)` ticks (`GenericDebris` `MaxLifetime`).
pub const DEBRIS_MAX_LIFETIME_TICKS: u32 = 180;
/// Minimum debris impulse magnitude (`50.0` Q16.16 -> `2.0 u/tick` at mass `25.0`).
pub const DEBRIS_MIN_FORCE_MAG_RAW: i32 = 3_276_800;
/// Maximum debris impulse magnitude (`125.0` Q16.16 -> `5.0 u/tick` at mass `25.0`).
pub const DEBRIS_MAX_FORCE_MAG_RAW: i32 = 8_192_000;
/// Minimum debris launch pitch (`30 deg` in binary angle units).
pub const DEBRIS_MIN_FORCE_PITCH_RAW: u16 = 5_461;
/// Maximum debris launch pitch (`70 deg` in binary angle units).
pub const DEBRIS_MAX_FORCE_PITCH_RAW: u16 = 12_743;
```

### Runtime Types (no `Serialize`/`Deserialize` per `PORTING.md` §5.1)

- `#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub enum DeathError { Desynchronized, InvalidEntity, AlreadyAttached, EmptyLifecycle, InvalidLifecycleState, ZeroLifetime, CapacityExceeded, IdExhausted, InvalidSnapshot }` implementing `Display` and `std::error::Error`.
- Append-only `u8` enums (Rule 16), each with `pub const fn code(self) -> u8`, `pub const fn from_code(code: u8) -> Option<Self>`, `pub const fn name(self) -> &'static str`, `pub fn from_name(name: &str) -> Option<Self>`:
  - `DeathFxKind`: `BulletHit = 0` (`"FX_BulletHit"`), `ExplosionMed = 1` (`"FX_ExplosionMed"`), `ExplosionLarge = 2` (`"FX_ExplosionLarge"`).
  - `DeathOclKind`: `GenericDebris = 0` (`"OCL_GenericDebris"`).
  - `DebrisModelKind`: `PropDebris = 0` (`"prop_debris"`).
- `#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub struct DeathBehavior { pub destroy_on_death: bool, pub death_fx: Option<DeathFxKind>, pub death_ocl: Option<DeathOclKind> }`.
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct LifecycleState { death: Option<DeathBehavior>, death_processed: bool, lifetime_ticks: Option<u32> }`:
  - `pub fn new(death: Option<DeathBehavior>, lifetime_ticks: Option<u32>) -> Result<Self, DeathError>` (calls `Self::from_parts(death, false, lifetime_ticks)`).
  - `pub fn from_parts(death: Option<DeathBehavior>, death_processed: bool, lifetime_ticks: Option<u32>) -> Result<Self, DeathError>` enforcing closed invariants:
    1. `death.is_none() && lifetime_ticks.is_none()` → `Err(DeathError::EmptyLifecycle)`
    2. `death.is_none() && death_processed` → `Err(DeathError::InvalidLifecycleState)`
    3. `death.is_some_and(|d| d.destroy_on_death) && death_processed` → `Err(DeathError::InvalidLifecycleState)` (an alive entity with `destroy_on_death` would already have been despawned on processing; Rule 32 totality)
    4. `lifetime_ticks == Some(0)` → `Err(DeathError::ZeroLifetime)`
  - Read-only `pub const fn` getters: `death(&self) -> Option<DeathBehavior>`, `death_processed(&self) -> bool`, `lifetime_ticks(&self) -> Option<u32>`.
- `#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)] pub struct DebrisId(u64);` with `pub const fn new(raw: u64) -> Option<Self>` (rejects `0`) and `pub const fn raw(self) -> u64`.
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct ActiveDebris { id: DebrisId, model: DebrisModelKind, transform: EntityTransform, physics: PhysicsState, remaining_ticks: u32 }` with read-only getters `id`, `model`, `transform`, `physics`, `remaining_ticks`.
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct DeathEvent { pub entity_id: EntityId, pub owner: u32, pub template_index: u16, pub position: FixedVec2, pub altitude: Fixed, pub death_fx: Option<DeathFxKind>, pub death_ocl: Option<DeathOclKind>, pub tick: u64 }`.
- `#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)] pub struct DeathCleanupReport { pub deaths_processed: u32, pub entities_despawned: u32, pub lifetime_expired: u32, pub debris_spawned: u32, pub debris_expired: u32 }`.

### `LifecycleColumns` (generation-owned dense slot column)

Mirrors `MotionColumns`/`PhysicsColumns`/`WeaponColumns`/`TurretColumns`/`BrainColumns`:
- `pub fn new() -> Self` (plus `Default`)
- `pub fn slot_count(&self) -> usize`
- `pub fn live_count(&self, arena: &EntityArena) -> usize` (counts entries where `arena.is_alive(entry.owner)` — strictly matches live owned entries)
- `pub fn attach(&mut self, arena: &EntityArena, id: EntityId, state: LifecycleState) -> Result<(), DeathError>`: pre-resize validation (`InvalidEntity` if `!arena.is_alive(id)`, `AlreadyAttached` if exact `entry.owner == id`), resizes `slots` to `arena.slot_count()`, replaces `None` or stale different-generation entries.
- `pub fn detach(&mut self, id: EntityId) -> bool`: no arena arg; clears slot only if `entry.owner == id`.
- `pub fn get(&self, arena: &EntityArena, id: EntityId) -> Option<&LifecycleState>`: requires `arena.is_alive(id)` and exact `entry.owner == id`.
- `pub fn to_snapshot(&self, arena: &EntityArena) -> LifecycleColumnsSnapshot`: padded with trailing `None` to `self.slots.len().max(arena.slot_count())`.
- `pub fn from_snapshot(arena: &EntityArena, snap: &LifecycleColumnsSnapshot) -> Result<Self, DeathError>`:
  - Validates `snap.format_version == LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION`, `snap.slots.len() <= MAX_ENTITY_SLOTS`, `snap.slots.len() == arena.slot_count()`.
  - Builds `in_free` mask from `arena.to_snapshot().free_list`.
  - Rejects `owner_generation == 0`, `owner_generation > arena_slot.generation`, and `owner_generation == arena_slot.generation && !arena_slot.alive && is_reusable_dead` (including reusable `u32::MAX` free-list entries). Strictly stale `< current` and retired non-free-list `u32::MAX` dead entries are accepted inert.
  - Parses `DeathBehaviorSnapshot` (rejecting invalid `death_fx_code` / `death_ocl_code`) and constructs `LifecycleState::from_parts(...)`.
- `pub fn write_canonical(&self, arena: &EntityArena, w: &mut CanonicalWriter)`:
  - `slot_len = self.slots.len().max(arena.slot_count())`; `w.write_u32(u32::try_from(slot_len).unwrap_or(u32::MAX))`.
  - Per slot: `false` (1B) if absent; if present: `w.write_bool(true)` + `w.write_u32(owner.generation())` + `w.write_bool(death.is_some())` + (if `Some(d)`: `w.write_bool(d.destroy_on_death)` + `write_opt_u8(fx.map(code))` + `write_opt_u8(ocl.map(code))`) + `w.write_bool(death_processed)` + `w.write_bool(lifetime_ticks.is_some())` + (if `Some(t)`: `w.write_u32(t)`).
  - Sizes: empty `4B`; 1-slot absent `5B`; 2-slot absent `6B`.

### `DebrisStore` (dedicated store; zero `EntityArena`/`PartitionGrid`/AI pollution)

- `pub fn new() -> Self` (plus `Default`; `next_id: 1`, `items: Vec::new()`).
- `pub fn len(&self) -> usize`, `pub fn is_empty(&self) -> bool`, `pub fn next_id(&self) -> u64`, `pub fn items(&self) -> &[ActiveDebris]`.
- `pub fn spawn(&mut self, model: DebrisModelKind, transform: EntityTransform, physics: PhysicsState, remaining_ticks: u32) -> Result<DebrisId, DeathError>`: checks `remaining_ticks >= 1` (`ZeroLifetime`), `self.items.len() < MAX_ACTIVE_DEBRIS` (`CapacityExceeded`), `self.next_id.checked_add(1)` (`IdExhausted`).
- `pub fn spawn_ocl_generic_debris(&mut self, origin: EntityTransform, rng: &mut LogicRng) -> u32`:
  - Loops `0..OCL_GENERIC_DEBRIS_COUNT` (`3`).
  - **Before** drawing from `rng`, checks `if self.items.len() >= MAX_ACTIVE_DEBRIS || self.next_id == u64::MAX { break; }` (zero stray RNG draws when capped or exhausted).
  - Exact RNG draw order per piece:
    1. `lifetime = DEBRIS_MIN_LIFETIME_TICKS + rng.next_u32_below(DEBRIS_MAX_LIFETIME_TICKS - DEBRIS_MIN_LIFETIME_TICKS + 1)` (`90 + [0..=90]`).
    2. `azimuth = Angle::from_raw(u16::try_from(rng.next_u32_below(65_536)).unwrap_or(0))`.
    3. `pitch_span = u32::from(DEBRIS_MAX_FORCE_PITCH_RAW - DEBRIS_MIN_FORCE_PITCH_RAW) + 1`; `pitch = Angle::from_raw(DEBRIS_MIN_FORCE_PITCH_RAW.saturating_add(u16::try_from(rng.next_u32_below(pitch_span)).unwrap_or(0)))`.
    4. `mag_span = u32::try_from(DEBRIS_MAX_FORCE_MAG_RAW - DEBRIS_MIN_FORCE_MAG_RAW).unwrap_or(0) + 1`; `mag = Fixed::from_raw(DEBRIS_MIN_FORCE_MAG_RAW.saturating_add(i32::try_from(rng.next_u32_below(mag_span)).unwrap_or(0)))`.
    5. `horiz = mag * cos(pitch)`, `fx = horiz * cos(azimuth)`, `fy = horiz * sin(azimuth)`, `fz = mag * sin(pitch)`.
    6. `let mut cfg = PhysicsConfig::with_mass(PHYSICS_MASS_DEBRIS); cfg.allow_bouncing = true;` -> `PhysicsState::from_config(cfg)` -> `physics.apply_force(FixedVec2::new(fx, fy), fz)`.
    7. Calls `self.spawn(DebrisModelKind::PropDebris, origin, physics, lifetime)` and increments `spawned` on `Ok`.
- `pub fn advance_physics(&mut self, ground_z: Fixed) -> u32`: calls `integrate_physics(ground_z, &mut item.transform, &mut item.physics)` for every item in ascending `id` order; returns count that moved (`true`).
- `pub fn tick_lifetimes(&mut self) -> u32`: retains items with `remaining_ticks > 1` (decrementing `remaining_ticks -= 1`), drops items with `remaining_ticks <= 1`, returns expired count.
- `pub fn to_snapshot(&self) -> DebrisStoreSnapshot` and `pub fn from_snapshot(snap: &DebrisStoreSnapshot) -> Result<Self, DeathError>`:
  - Validates `snap.format_version == DEBRIS_STORE_SNAPSHOT_FORMAT_VERSION`, `snap.next_id >= 1`, `snap.items.len() <= MAX_ACTIVE_DEBRIS`.
  - For each item: strictly ascending `id`, `1 <= id < snap.next_id`, valid `model_code`, valid `PhysicsConfig` (`mass > 0`, `shock_resistance` & frictions in `[0, Fixed::ONE]`), `remaining_ticks >= 1`.
- `pub fn write_canonical(&self, w: &mut CanonicalWriter)`:
  - `w.write_u64(self.next_id)` (8B) + `w.write_u32(len)` (4B) + per item **60B**: `u64 id`, `u8 model_code`, `i32 pos_x`, `i32 pos_y`, `i32 alt`, `u16 yaw`, `i32 mass`, `i32 vx`, `i32 vy`, `i32 vz`, `i32 shock`, `i32 fwd`, `i32 lat`, `i32 aero`, `bool allow_bouncing`, `u32 remaining_ticks`. Empty = **12B**.

### `DeathEvent` canonical & snapshot helpers

- `pub fn write_death_events_canonical(events: &[DeathEvent], w: &mut CanonicalWriter)`:
  - `w.write_u32(len)` + per event: `u32 slot`, `u32 gen`, `u32 owner`, `u16 template_index`, `i32 position_x`, `i32 position_y`, `i32 altitude`, `bool` + opt `u8 death_fx`, `bool` + opt `u8 death_ocl`, `u64 tick`. Empty = **4B**.
- `pub fn death_events_to_snapshot(events: &[DeathEvent]) -> Vec<DeathEventSnapshot>`
- `pub fn death_events_from_snapshot(arena: &EntityArena, player_count: usize, snaps: &[DeathEventSnapshot]) -> Result<Vec<DeathEvent>, DeathError>`:
  - Validates `snaps.len() <= MAX_ENTITY_SLOTS`, strictly ascending `(entity_slot, entity_generation)`, `entity_slot < arena.slot_count()`, `1 <= entity_generation <= arena_slot_gen`, `owner < player_count`, valid `death_fx_code`/`death_ocl_code`. (Rule 32 total: `slot_count` never shrinks, `generation` never decreases, `player_count` never shrinks.)

### Phase-9 `advance_death_cleanup`

Bundle mutable world parts cleanly into `pub struct DeathCleanupTargets<'a>` to stay under Clippy's `too_many_arguments` (7) limit:
```rust
pub struct DeathCleanupTargets<'a> {
    pub entities: &'a mut EntityArena,
    pub components: &'a mut EntityColumns,
    pub motions: &'a mut MotionColumns,
    pub physics: &'a mut PhysicsColumns,
    pub weapons: &'a mut WeaponColumns,
    pub turrets: &'a mut TurretColumns,
    pub brains: &'a mut BrainColumns,
    pub lifecycles: &'a mut LifecycleColumns,
    pub partition: &'a mut PartitionGrid,
    pub pathfinder: &'a mut Pathfinder,
    pub debris: &'a mut DebrisStore,
    pub death_events: &'a mut Vec<DeathEvent>,
    pub rng: &'a mut LogicRng,
}

pub fn advance_death_cleanup(
    tick: u64,
    targets: &mut DeathCleanupTargets<'_>,
) -> Result<DeathCleanupReport, DeathError>
```
1. **Atomic mutation-free preflight:** require `components.slot_count() == entities.slot_count()`, `lifecycles.slot_count() == entities.slot_count()`, `partition.len() == entities.live_count()`, and for every alive `id` in `entities.iter_alive()` require `transform`, `owner`, `template_index`, `health` are `Some` and `partition.cell_of(id) == Some(partition_cell_of(transform.position()))`. Any mismatch returns `Err(DeathError::Desynchronized)` with **zero** mutation.
2. `targets.death_events.clear();`
3. `let debris_expired = targets.debris.tick_lifetimes();` (expire old debris **before** spawning new debris so freshly spawned debris keeps full `90..=180` ticks).
4. Snapshot `alive_ids: Vec<EntityId> = targets.entities.iter_alive().collect();` (strictly ascending slot order).
5. Single ascending pass over `alive_ids`:
   - Skip if `targets.lifecycles` has no active entry matching exact `id` (absent or stale different-generation entry).
   - If `health.is_effectively_dead()`:
     - If `let Some(behavior) = state.death` and `!state.death_processed`:
       - Push `DeathEvent` to `targets.death_events`, increment `deaths_processed`.
       - If `behavior.death_ocl == Some(DeathOclKind::GenericDebris)`: `debris_spawned = debris_spawned.saturating_add(targets.debris.spawn_ocl_generic_debris(transform, targets.rng))`.
       - If `behavior.destroy_on_death`: push `id` to `to_despawn`.
       - Else: set `state.death_processed = true`.
   - If not scheduled for despawn and `let Some(rem) = state.lifetime_ticks`:
     - If `rem <= 1`: push `id` to `to_despawn`, increment `lifetime_expired`.
     - Else: set `state.lifetime_ticks = Some(rem - 1)`.
6. For each `id` in `to_despawn` (ascending slot order):
   - `targets.partition.remove(id);`
   - `targets.pathfinder.cancel(id);`
   - `targets.motions.detach(id);`
   - `targets.physics.detach(id);`
   - `targets.weapons.detach(id);`
   - `targets.turrets.detach(id);`
   - `targets.brains.detach(id);`
   - `targets.lifecycles.detach(id);`
   - `let _ = targets.components.despawn(targets.entities, id);`
   - `entities_despawned = entities_despawned.saturating_add(1);`
7. Return `Ok(DeathCleanupReport { deaths_processed, entities_despawned, lifetime_expired, debris_spawned, debris_expired })`.

### Snapshot DTOs (`PORTING.md` §5.1, Rule 16, externally tagged only)

- Root DTOs (**NO** `#[serde(deny_unknown_fields)]`):
  - `pub struct LifecycleColumnsSnapshot { pub format_version: u32, pub slots: Vec<Option<LifecycleSlotSnapshot>> }`
  - `pub struct DebrisStoreSnapshot { pub format_version: u32, pub next_id: u64, pub items: Vec<ActiveDebrisSnapshot> }`
- Nested DTOs (all carry `#[serde(deny_unknown_fields)]`):
  - `pub struct DeathBehaviorSnapshot { pub destroy_on_death: bool, pub death_fx_code: Option<u8>, pub death_ocl_code: Option<u8> }`
  - `pub struct LifecycleSlotSnapshot { pub owner_generation: u32, pub death: Option<DeathBehaviorSnapshot>, pub death_processed: bool, pub lifetime_ticks: Option<u32> }`
  - `pub struct ActiveDebrisSnapshot { pub id: u64, pub model_code: u8, pub position_x: i32, pub position_y: i32, pub altitude: i32, pub yaw: u16, pub mass: i32, pub velocity_x: i32, pub velocity_y: i32, pub velocity_z: i32, pub shock_resistance: i32, pub forward_friction: i32, pub lateral_friction: i32, pub aero_friction: i32, pub allow_bouncing: bool, pub remaining_ticks: u32 }`
  - `pub struct DeathEventSnapshot { pub entity_slot: u32, pub entity_generation: u32, pub owner: u32, pub template_index: u16, pub position_x: i32, pub position_y: i32, pub altitude: i32, pub death_fx_code: Option<u8>, pub death_ocl_code: Option<u8>, pub tick: u64 }`

---

## 2. `crates/lc-sim/src/world.rs` & `crates/lc-sim/src/lib.rs` edits

1. `SNAPSHOT_FORMAT_VERSION: u32 = 11` (was `10`).
2. Add `lifecycles`, `debris`, `last_tick_death_events` to `WorldSnapshot` (`pub`) and `World` (private) immediately after `brains` and before `partition`.
3. Initialize `lifecycles: LifecycleColumns::new()`, `debris: DebrisStore::new()`, `last_tick_death_events: Vec::new()` in `World::new`.
4. Read-only accessors on `World`:
   - `pub fn entity_lifecycle(&self, id: EntityId) -> Option<&LifecycleState>`
   - `pub fn lifecycles(&self) -> &LifecycleColumns`
   - `pub fn debris(&self) -> &DebrisStore`
   - `pub fn last_tick_death_events(&self) -> &[DeathEvent]`
5. In `World::step_tick()`:
   - Phase 6 (`Movement`): immediately after `self.physics.advance_all(...)`, call `let _ = self.debris.advance_physics(Fixed::ZERO);`.
   - Phase 9 (`DeathCleanup`): immediately after Phase-8 `advance_auto_fire(...)` and **before** `let _ = self.rng.next_u64();`, construct `DeathCleanupTargets` over `self`'s fields and call `let _ = advance_death_cleanup(self.tick, &mut targets);`. (Zero RNG draws when no `OCL_GenericDebris` spawns.)
6. `to_snapshot`, `from_snapshot` (validate `lifecycles` -> `debris` -> `death_events_from_snapshot` immediately after `brains` and before `partition`), and `hash_state` (write `lifecycles`, `debris`, `last_tick_death_events` immediately after `brains` and before `partition`).
7. `crates/lc-sim/src/lib.rs`: add `mod death;` and re-export all public items from `death`.

---

## 3. Canonical World Byte-Length Deltas (`SNAPSHOT_FORMAT_VERSION = 11`)

Empty section additions (`lifecycles` + `debris 12B` + `last_tick_death_events 4B`):
- 0-slot world: `4 + 12 + 4 = +20B`
- 1-slot world: `5 + 12 + 4 = +21B`
- 2-slot world: `6 + 12 + 4 = +22B`

| Fixture | v10 bytes | v11 delta | v11 bytes |
|---|---:|---:|---:|
| Empty world (`0` slots) | 146 | +20 | **166** |
| `p2b` one-entity all-None (`1` slot) | 236 | +21 | **257** |
| `p2c` manual (`0` slots) | 180 | +20 | **200** |
| `p2e` motion-present (`1` slot) | 257 | +21 | **278** |
| `p2g` physics-present (`1` slot) | 273 | +21 | **294** |
| `p2h` weapons-present (`1` slot) | 253 | +21 | **274** |
| `p2i` projectile-present (`1` slot) | 294 | +21 | **315** |
| `p2j` turret-present (`1` slot) | 282 | +21 | **303** |
| `p2k` two-entity (`2` slots) | 359 | +22 | **381** |

---

## 4. `docs/godot-port/SIM_INVARIANTS.tsv` edits

Append 6 new rows:
- `SI-P2M-01`: `LifecycleColumns` / `slots[i] (owner + death + death_processed + lifetime_ticks)` (Y/Y, padded to `arena.slot_count()`, after `BrainColumns` before `DebrisStore`).
- `SI-P2M-02`: `DebrisStore` / `next_id + items` (Y/Y, `next_id >= 1`, strictly ascending ids, `len <= 2048`, 60B/item, Phase-6 `advance_physics` and Phase-9 `tick_lifetimes`, after `LifecycleColumns` before `last_tick_death_events`).
- `SI-P2M-03`: `World` / `last_tick_death_events` (Y/Y, cleared each Phase 9, strictly ascending `EntityId`, validated against `arena` and `player_count`, after `DebrisStore` before `PartitionGrid`).
- `SI-P2M-04`: `World` / `lifecycles` (Y/Y, `SNAPSHOT_FORMAT_VERSION == 11`, Phase-9 `advance_death_cleanup`).
- `SI-P2M-05`: `World` / `debris` (Y/Y, Phase-6 `advance_physics` + Phase-9 `tick_lifetimes` + `OCL_GenericDebris`).
- `SI-P2M-06`: `World` / `Phase-9 cleanup` (Y/Y, exact despawn cleanup across `partition`, `pathfinder`, `motions`, `physics`, `weapons`, `turrets`, `brains`, `lifecycles`, `components`/`entities`, zero RNG draws on zero-OCL ticks).

Update ordering/size/version/phase notes on `SI-P2B-05`, `SI-P2B-07`, `SI-P2B-08`, `SI-P2C-09`, `SI-P2E-01`, `SI-P2E-04`, `SI-P2G-01`, `SI-P2G-04`, `SI-P2H-01`, `SI-P2H-04`, `SI-P2I-03`, `SI-P2J-01`, `SI-P2J-04`, `SI-P2K-01`, `SI-P2K-04` preserving all existing `test_ids`, 11 tab-separated columns, pure LF, and trailing newline.

---

## 5. Required Tests (>= 10 new: `213 -> >= 223`)

### Unit tests in `crates/lc-sim/src/death.rs` (>= 6 tests)
1. `death_enums_codes_and_names_roundtrip` — exact codes/names for `DeathFxKind`, `DeathOclKind`, `DebrisModelKind`; rejects invalid codes/names.
2. `lifecycle_state_closed_invariants` — rejects empty lifecycle, `death.is_none() && death_processed`, `destroy_on_death && death_processed`, `lifetime_ticks == Some(0)`; accepts `!destroy_on_death && death_processed` and valid combinations.
3. `lifecycle_columns_attach_detach_stale_and_snapshot_validation` — pre-resize immutability on `InvalidEntity`/`AlreadyAttached`, exact-owner `detach`, stale-owner preserved inert, canonical lengths `4/5/6B` + present record bytes, `owner_generation` (`0`, `> current`, reusable free-list incl. `u32::MAX`), retired non-free-list `u32::MAX` accepted inert, root accepts unknown JSON field while nested DTOs reject unknown JSON fields.
4. `debris_store_ocl_rng_non_degeneracy_cap_and_physics_lifetime` — exact RNG formula verification against independent `LogicRng` replica, non-degeneracy check (Rule 29: multiple distinct lifetimes in `90..=180` and distinct nonzero velocity vectors), zero stray RNG draws at `MAX_ACTIVE_DEBRIS` / `u64::MAX`, `advance_physics` gravity/bounce, `tick_lifetimes` exact expiry, `DebrisStore` canonical `12B + 60B*n` and snapshot corruption rejection.
5. `death_events_canonical_and_snapshot_validation` — exact manual bytes with asymmetric nonzero values and raw literals, rejects unsorted/duplicate ids, invalid slot/gen, `owner >= player_count`, invalid fx/ocl codes.
6. `advance_death_cleanup_preflight_atomicity_and_modes` — atomic mutation-free preflight failure leaves `entities`, `components`, `lifecycles`, `debris`, `death_events`, `rng` untouched; ascending despawn order; `!destroy_on_death` emits `DeathEvent` once and sets `death_processed = true` without despawning; `lifetime_ticks` decrements to exact tick expiry; stale lifecycle entries skipped; zero RNG draws when no OCL fires.

### Integration tests in `crates/lc-sim/tests/p2m_death_debris_lifetime.rs` (>= 4 tests)
1. `world_death_debris_events_snapshot_hash_and_manual_canonical_bytes` — empty world `166B`, populated world with asymmetric nonzero `LifecycleState`, `ActiveDebris`, and `DeathEvent` matching exact manual `xxhash64(0x4C43_2026_0001_0001, &bytes)`, hash sensitivity across every new field, nested `deny_unknown_fields` rejection on `LifecycleSlotSnapshot`, `DeathBehaviorSnapshot`, `ActiveDebrisSnapshot`, `DeathEventSnapshot`, and root tolerance for unknown JSON fields.
2. `world_phase8_lethal_hit_phase9_destroy_ocl_debris_arc_expiry_and_refs` — full live `World::step_tick` sequence: armed unit kills enemy with `DestroyDie` + `FX_ExplosionMed` + `OCL_GenericDebris` and pending `Pathfinder` request/result -> Phase 9 emits exact `DeathEvent`, spawns 3 `PropDebris` items, cancels `Pathfinder` request, removes from `PartitionGrid` and detaches all columns, frees entity slot; Phase 6 advances debris ballistic arc/bounce across ticks; debris expires cleanly on its exact `remaining_ticks`; next tick Phase 5 brain/turret clears dead target cleanly.
3. `world_lifetime_expiry_single_fire_fx_lifo_reuse_and_debris_cap` — `LifetimeUpdate` entity despawns on exact tick; `!destroy_on_death` entity emits `FX_ExplosionLarge` exactly once and remains alive with `death_processed = true` on subsequent ticks; `EntityArena` LIFO slot reuse returns expected generation after despawn; `MAX_ACTIVE_DEBRIS` cap prevents spawning beyond `2048` and draws 0 RNG values while full.
4. `world_mid_debris_snapshot_continuation_parity_and_u64_max_tick` — JSON snapshot mid-debris/mid-lifetime matches uninterrupted run across 25 ticks; stepping across `u64::MAX - 1 -> u64::MAX -> 0 -> 1` preserves `DeathEvent.tick`, debris physics/lifetimes, and lifecycle countdowns cleanly.

---

## 6. Machine gate expectations

1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `py -3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json`
4. `cargo test --workspace` (**>= 223 passed, 0 failed, 0 ignored**)
5. `py -3 scripts/ci_phase0.py` (`CI PHASE 0 PASSED (all self-contained checks green).`)
