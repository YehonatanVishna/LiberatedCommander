# Spec Card `INC-P2-Z` — Template-Based Entity Spawning (`World::spawn_from_template`)

- **id:** `INC-P2-Z`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat & Debug Playable View)
- **title:** Resolve `lc-data` object templates into deterministic sim component states and spawn fully-attached entities atomically through `World::spawn_from_template`
- **depends_on:** `INC-P2-O` (`lc-sim` depends on `lc-data`; `World::from_map`), `INC-P2-A` (`EntityArena`, `EntityId`), `INC-P2-B` (`EntityColumns`/`EntityTransform`), `INC-P2-E`/`INC-P2-F` (`MotionState`/`LocomotorKind`), `INC-P2-G` (`PhysicsState`), `INC-P2-H` (`WeaponSetState`/`WeaponKind`), `INC-P2-J` (`TurretState`/`TurretConfig`), `INC-P2-K` (`BrainState`/`BrainConfig`), `INC-P2-M` (`LifecycleState`/`DeathBehavior`), `INC-P2-N` (`VisionState`/`VisionConfig`)
- **non-goals:** **no** changes to `SNAPSHOT_FORMAT_VERSION` (`stays 12`), `WorldSnapshot` fields, `to_snapshot`, `from_snapshot`, `hash_state`, `step_tick`, phase order, or RNG draws; **no** changes to `SIM_INVARIANTS.tsv` rows (all mutated fields already have rows; no new mutable fields); **no** map-object auto-spawning in `World::from_map`; **no** `SimCommand`/`PlayerCommand` spawn variant; **no** production/build/OCL/ambush spawner; **no** `lc-gdext`/`SimRoot`/Godot integration, UI, `godot/**`, `Tests/**`, `scripts/**`, or `tools/**` changes; **no** formation spreading, `adjust_destination`, `tighten_path`, collision/flank/armorless static-prop representation (`armor == None` or nonpositive health templates are rejected with typed errors), or despawn mutator beyond private spawn-failure rollback; **no** changes to `lc-data`/`lc-math`/`lc-net`/`lc-soak`/Cargo files; **no** edits to existing tests or existing `World` methods/behavior (existing tests/assertions unchanged).

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-sim/src/spawn.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; pure template parser/resolver + 5 `#[cfg(test)]` unit tests; no `std::fs`, no floats).
2. `crates/lc-sim/src/world.rs` (**EDIT** — import `lc_data::{LocomotorsTable, ObjectsTable, WeaponsTable}` and `crate::spawn::{SpawnError, resolve_template_spawn}`; add `World::spawn_from_template`, private `World::rollback_spawn`, and 2 `#[cfg(test)]` unit tests; zero changes to existing methods, phase order, snapshot/hash layout, or existing tests).
3. `crates/lc-sim/src/motion.rs` (**EDIT** — add only `pub(crate) fn align_to_arena(&mut self, arena: &EntityArena) -> Result<(), MotionError>` on `MotionColumns`).
4. `crates/lc-sim/src/physics.rs` (**EDIT** — add only `pub(crate) fn align_to_arena(&mut self, arena: &EntityArena) -> Result<(), PhysicsError>` on `PhysicsColumns`).
5. `crates/lc-sim/src/weapon.rs` (**EDIT** — add only `pub(crate) fn align_to_arena(&mut self, arena: &EntityArena) -> Result<(), WeaponError>` on `WeaponColumns`).
6. `crates/lc-sim/src/turret.rs` (**EDIT** — add only `pub(crate) fn align_to_arena(&mut self, arena: &EntityArena) -> Result<(), TurretError>` on `TurretColumns`).
7. `crates/lc-sim/src/brain.rs` (**EDIT** — add only `pub(crate) fn align_to_arena(&mut self, arena: &EntityArena) -> Result<(), BrainError>` on `BrainColumns`).
8. `crates/lc-sim/src/death.rs` (**EDIT** — add only `pub(crate) fn align_to_arena(&mut self, arena: &EntityArena) -> Result<(), DeathError>` on `LifecycleColumns`; do not change `DebrisStore`).
9. `crates/lc-sim/src/shroud.rs` (**EDIT** — add only `pub(crate) fn align_to_arena(&mut self, arena: &EntityArena) -> Result<(), ShroudError>` on `VisionColumns`).
10. `crates/lc-sim/src/lib.rs` (**EDIT** — add `mod spawn;` and `pub use spawn::SpawnError;` only; do not export resolver internals).
11. `crates/lc-sim/tests/p2z_spawn.rs` (**NEW** — SPDX header; `include_str!` fixtures from `crates/lc-data/tests/fixtures/data/` only; >= 5 integration tests; zero `std::fs`, zero floats).

## NEVER-EDIT / locked files

- `LICENSE.md`, `docs/godot-port/LOCKED_ORACLES.json`, `docs/godot-port/oracles/**`, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this already-committed card), `docs/godot-port/BEHAVIOR_PARITY.tsv`, `docs/godot-port/SIM_INVARIANTS.tsv`.
- `Cargo.toml`, `Cargo.lock`, `crates/lc-data/**`, `crates/lc-math/**`, `crates/lc-net/**`, `crates/lc-gdext/**`, `crates/lc-soak/**`.
- Existing `crates/lc-sim/src/{clock,combat,components,entity,execution,locomotor,map_load,orders,partition,path_grid,path_ops,pathfinder,projectile}.rs`.
- All existing `crates/lc-sim/tests/**` and existing tests inside edited modules.
- `tools/**`, `scripts/**`, `godot/**`, `Tests/**`.

## Hard rules (machine gates enforce)

- **Subagents MUST NOT run `git`, `cargo`, `rustc`, `rustfmt`, `clippy`, or `godot`.** Orchestrator runs all builds/tests/formatting/commits serially (Rule 2).
- Non-test code in `lc-sim`: zero floats (`f32`/`f64` tokens/literals, `PORTING.md` Rule 9), zero `HashMap`/`HashSet`, zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`/`Instant`/`SystemTime`, zero `std::fs` (also forbidden in tests by Clippy), zero `.unwrap()`/`.expect(` (Rules 9–12). No `as` casts; use `i64::from`, `i128::from`, `u128::from`, `u32::try_from`, `usize::try_from`, etc. Clippy `-D warnings` must be clean on all targets (watch `too_many_arguments` — `World::spawn_from_template` has self + 6 parameters = 7 total; `resolve_template_spawn` has 6 parameters; `manual_unwrap_or`; `unused_imports`; `needless_borrow`).
- SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` at top of every new Rust file. Pure LF, no trailing whitespace, `cargo fmt --all -- --check` clean. No `todo!()`/`unimplemented!()`/dummy success/paragraph excuse comments (Rules 6, 7, 28).
- Snapshot totality (Rule 32) and enum stability (Rule 16): every successful spawn must satisfy `World::from_snapshot(&world.to_snapshot()).is_ok()` and all per-slot columns must be aligned (`slot_count() == entities.slot_count()`) after spawn; `SNAPSHOT_FORMAT_VERSION == 12` and all existing canonical bytes/hash behavior for identical states remain unchanged.
- Atomicity (Rule 8): all template/owner/world-preflight errors occur before any World mutation (snapshot and `hash_state` byte-identical before/after an `Err`); a successful spawn creates exactly one entity with all template-derived components attached and present in the partition grid; no partial entity is left on any failure path.
- Tests must not be tautological: exact fixture values are independent literals (armor, health, speeds/mass, weapon kind, turret rates, vision ranges, template indices); negative tests have positive counter-cases; error strings/variants are asserted exactly; tests return `Result<(), String>` where fallible and use `.map_err(|e| e.to_string())?`; never `.unwrap()`/`.expect(`; use `include_str!` fixtures only (no `std::fs`).

## Clean-room / spec references

- `PLAN.md` §7.1 (`ThingTemplate`/`objects.data` typed templates, entity/component storage, deterministic `Fixed`/`Angle` math), §7.4 (module mapping: `ActiveBody`, `AIUpdateInterface`, `PhysicsBehavior`, `Turret`, `Vision`, `DestroyDie`/`FXListDie`/`LifetimeUpdate`).
- `PORTING.md` §1 (templates immutable; `template_index: u16` into dense sorted object table; component columns; `EntityId`), §2 (fixed-point conventions; `Fixed` Q16.16 raw values), §5.1 (runtime structs vs snapshots).
- `crates/lc-data/src/tables.rs`: `ObjectsTable.objects: BTreeMap<String, ObjectTemplateDef>` (sorted keys; 92 entries; `DefaultThingTemplate` index 27), `ObjectTemplateDef` fields (`armor`, `death_fx`, `death_ocl`, `initial_health`, `lifetime_ticks`, `locomotor`, `max_health`, `modules`, `physics_mass`, `shroud_clearing_range`, `vision_range`, `weapon_mount`, `weapon_slots`), `WeaponMountDef`, `LocomotorsTable.locomotors`, `WeaponsTable.weapons`.
- Fixture values pinned by tests (`crates/lc-data/tests/fixtures/data/{objects,weapons,locomotors}.data`): `CoalitionAssaultTrooper` index 7; `CoalitionMBT` index 15; `CoalitionFireBase` index 12; `CoalitionCommandHQ` index 9; `SupplyDock` index 61; `InsurgentMilitia` index 41; `GenericDebris` index 30 (rejected: `armor == None`, health `0`).
- `crates/lc-sim/src/{combat,components,entity,locomotor,motion,physics,weapon,turret,brain,death,shroud,world}.rs` existing public constructors/accessors/errors.
- `REVIEW_RULES.md`: Rules 2, 3, 5, 6, 7, 8, 9, 10, 12, 13, 14, 16, 17, 18, 28, 29, 32.

---

## 1. New module `crates/lc-sim/src/spawn.rs`

SPDX header; imports:
`use lc_data::{LocomotorsTable, ObjectsTable, WeaponsTable};`
`use lc_math::{Fixed, FixedVec2};` (only if needed)
`use crate::brain::{BRAIN_DEFAULT_GUARD_RANGE, BrainConfig, BrainState};`
`use crate::combat::{ArmorId, DamageableState};`
`use crate::death::{DeathBehavior, DeathError, DeathFxKind, DeathOclKind, LifecycleState};`
`use crate::locomotor::LocomotorKind;`
`use crate::motion::MotionState;`
`use crate::physics::PhysicsState;`
`use crate::shroud::{ShroudError, VisionConfig, VisionState};`
`use crate::turret::{TURRET_ALIGN_TOLERANCE_RAW, TURRET_DEFAULT_PITCH_RATE_RAW, TURRET_DEFAULT_RECENTER_TICKS, TURRET_MAX_PITCH_LIMIT_RAW, TurretConfig, TurretState};`
`use crate::weapon::{WeaponKind, WeaponSetState, WeaponSlotIndex, WeaponSlotState};`
`use lc_math::Angle;` (for `natural_yaw: Angle::ZERO`). Only import what is used.

### 1.1 `SpawnError`

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SpawnError {
    InvalidOwner,
    TemplateNotFound,
    MissingArmor,
    InvalidArmor,
    InvalidHealth,
    UnknownLocomotor,
    InvalidPhysicsMass,
    UnknownWeaponSlot,
    UnknownWeapon,
    InvalidTurret,
    InvalidVision,
    InvalidLifecycle,
    Desynchronized,
    CapacityExceeded,
}
```
Exact `Display` strings (and `impl std::error::Error for SpawnError {}`):
- `InvalidOwner` → `"invalid spawn owner"`
- `TemplateNotFound` → `"spawn template not found"`
- `MissingArmor` → `"spawn template has no armor"`
- `InvalidArmor` → `"invalid spawn template armor"`
- `InvalidHealth` → `"invalid spawn template health"`
- `UnknownLocomotor` → `"unknown spawn template locomotor"`
- `InvalidPhysicsMass` → `"invalid spawn template physics mass"`
- `UnknownWeaponSlot` → `"unknown spawn template weapon slot"`
- `UnknownWeapon` → `"unknown spawn template weapon"`
- `InvalidTurret` → `"invalid spawn template turret"`
- `InvalidVision` → `"invalid spawn template vision"`
- `InvalidLifecycle` → `"invalid spawn template lifecycle"`
- `Desynchronized` → `"spawn state is out of sync with world state"`
- `CapacityExceeded` → `"entity capacity exceeded"`

### 1.2 Private strict decimal parser

`fn parse_non_negative_fixed_decimal(raw: &str) -> Option<Fixed>`
- Accept only ASCII grammar `(0|[1-9][0-9]{0,11})(\.[0-9]{1,12})?`:
  - no empty string, no sign, no leading/trailing space, no exponent, no `+`, no `-`, no leading zero when integer part length > 1 (`"00"`/`"01"` rejected), no trailing dot, no bare `.5`.
  - integer part 1..=12 ASCII digits; optional fractional part `.` plus 1..=12 ASCII digits.
- Compute exact Q16.16 raw in `i128`/`u128`:
  - `int_raw = i128::from(int_u64) * 65_536`.
  - If fractional part exists with `n` digits (`1..=12`), value fraction `frac_u64 / 10^n`; rounded fractional raw = `((frac_u128 * 65_536) + (10^n / 2)) / 10^n` (positive half-away-from-zero; `10^n / 2` is exact since `10^n` is even); add to `int_raw`.
  - Reject if raw > `i128::from(i32::MAX)`; return `Some(Fixed::from_raw(i32::try_from(raw).ok()?))`.
- Examples: `"0" -> 0`, `"1" -> 65_536`, `"1.5" -> 98_304`, `"0.5" -> 32_768`, `"220" -> 14_417_920`, `"250" -> 16_384_000`, `"32767.9999" -> 2_147_483_641` (`i32::MAX` raw is `2_147_483_647`), `"32767.999999" -> None` (would round to raw `2_147_483_648`), `"-1"`/`"+1"`/`"1."`/`".5"`/`"01"`/`"1e3"`/`"32768"` -> `None`.

`fn degrees_per_second_to_turn_rate_raw(raw: &str) -> Option<u16>`
- Parse via `parse_non_negative_fixed_decimal(raw)?`; require `deg > Fixed::ZERO`.
- `let x = i128::from(deg.to_raw());` raw Q16.16 degrees; per-tick binary angle = `deg * 65_536 / (360 * 30) = deg_raw / 10_800`.
- Return rounded half-away-from-zero positive: `((x + 5_400) / 10_800)` converted to `u16` with `u16::try_from(...).ok()`, rejecting `0`; `"180" -> 1_092`, `"90" -> 546`; `"0"`, `"abc"`, overly large -> `None`.

### 1.3 `ResolvedTemplateSpawn` (crate-visible)

```rust
pub(crate) struct ResolvedTemplateSpawn {
    pub(crate) template_index: u16,
    pub(crate) health: DamageableState,
    pub(crate) motion: Option<MotionState>,
    pub(crate) physics: Option<PhysicsState>,
    pub(crate) weapons: Option<WeaponSetState>,
    pub(crate) turret: Option<TurretState>,
    pub(crate) brain: Option<BrainState>,
    pub(crate) lifecycle: Option<LifecycleState>,
    pub(crate) vision: Option<VisionState>,
}
```
(Do not derive serde. Debug optional.)

### 1.4 `resolve_template_spawn` (crate-visible, pure)

```rust
pub(crate) fn resolve_template_spawn(
    objects: &ObjectsTable,
    weapons: &WeaponsTable,
    locomotors: &LocomotorsTable,
    template_name: &str,
    owner: u32,
    player_count: u32,
) -> Result<ResolvedTemplateSpawn, SpawnError>
```
Exact precedence and rules:

1. **Owner:** `if owner >= player_count { return Err(SpawnError::InvalidOwner); }`.
2. **Template lookup & index:** Iterate `objects.objects.iter().enumerate()`, find first `(index, (name, def))` with `name == template_name`. Missing → `Err(SpawnError::TemplateNotFound)`. Convert index to `u16` via `u16::try_from(index).map_err(|_| SpawnError::TemplateNotFound)?` (sorted `BTreeMap` key position = template index; includes `DefaultThingTemplate`).
3. **Armor:** `template.armor`:
   - `None` → `Err(SpawnError::MissingArmor)`.
   - Find `ArmorId::ALL` entry with `.as_str() == armor.as_str()`, else `Err(SpawnError::InvalidArmor)`.
4. **Health:**
   - Parse `template.max_health` and `template.initial_health` with `parse_non_negative_fixed_decimal`; either invalid → `Err(SpawnError::InvalidHealth)`.
   - Require `max_hp > Fixed::ZERO`, `initial_hp > Fixed::ZERO`, and `initial_hp <= max_hp`; otherwise `Err(SpawnError::InvalidHealth)`.
   - `DamageableState::new(max_hp, initial_hp, armor_id).map_err(|_| SpawnError::InvalidHealth)?`.
5. **Locomotor / motion:** If `template.locomotor = Some(loco_id)`:
   - Require `locomotors.locomotors.contains_key(loco_id.as_str())` AND `LocomotorKind::from_name(loco_id.as_str())` is `Some(kind)`; else `Err(SpawnError::UnknownLocomotor)`.
   - `let motion = MotionState::new(kind, Vec::new()).map_err(|_| SpawnError::UnknownLocomotor)?;` (speed 0, empty waypoints; the error mapping is defensive).
   - Keep `locomotor_kind: Option<LocomotorKind>` for the brain rule. If `template.locomotor` is `None` → no motion and `locomotor_kind = None`.
6. **Physics:** If `template.physics_mass = Some(mass_str)`:
   - Parse via `parse_non_negative_fixed_decimal`; require `mass > Fixed::ZERO`; else `Err(SpawnError::InvalidPhysicsMass)`.
   - `PhysicsState::new(mass).map_err(|_| SpawnError::InvalidPhysicsMass)?` (initial velocity zero, default config).
   - `None` → no physics state.
7. **Weapons:** Initialize `slots: [Option<WeaponSlotState>; 3] = [None, None, None];` and iterate `template.weapon_slots` in BTreeMap key order:
   - Map key exactly `"PRIMARY"` → Primary, `"SECONDARY"` → Secondary, `"TERTIARY"` → Tertiary; any other key → `Err(SpawnError::UnknownWeaponSlot)`.
   - Require `weapons.weapons.contains_key(weapon_id.as_str())` AND `WeaponKind::from_name(weapon_id.as_str())` is `Some(kind)`; else `Err(SpawnError::UnknownWeapon)`.
   - Assign `WeaponSlotState::new(kind)` to the corresponding fixed slot.
   - `let primary_present = slots[0].is_some();`
   - If any slot is `Some`: `Some(WeaponSetState::from_slots(slots).map_err(|_| SpawnError::Desynchronized)?)`; else `None`.
   - (Primary/Secondary/Tertiary slot ordering is fixed; BTreeMap iteration only determines error precedence.)
8. **Turret:** If `template.weapon_mount.has_turret`:
   - Require `template.weapon_mount.turret_turn_rate_deg_per_sec = Some(turn_str)` and `degrees_per_second_to_turn_rate_raw(turn_str) = Some(turn_rate_raw)`; else `Err(SpawnError::InvalidTurret)`.
   - `allows_pitch = template.weapon_mount.pitch_pivot.is_some()`.
   - If `allows_pitch`: require `pitch_rate_deg_per_sec = Some(pitch_str)` with `degrees_per_second_to_turn_rate_raw(pitch_str) = Some(pitch_rate_raw)`; else `Err(SpawnError::InvalidTurret)`.
   - If `!allows_pitch`: `pitch_rate_raw = TURRET_DEFAULT_PITCH_RATE_RAW`.
   - Build `TurretConfig { turn_rate_raw, pitch_rate_raw, allows_pitch, natural_yaw: Angle::ZERO, natural_pitch_raw: 0, min_pitch_raw: 0, max_pitch_raw: TURRET_MAX_PITCH_LIMIT_RAW, recenter_delay_ticks: TURRET_DEFAULT_RECENTER_TICKS, align_tolerance_raw: TURRET_ALIGN_TOLERANCE_RAW }` (all defaults identical to `TurretConfig::default()`; construct explicitly or mutate a default copy).
   - `TurretState::new(config).map_err(|_| SpawnError::InvalidTurret)?`.
   - If `has_turret == false` → no turret state regardless of optional rate fields.
9. **Vision range & vision state:**
   - Always parse `template.vision_range` via `parse_non_negative_fixed_decimal`, else `Err(SpawnError::InvalidVision)`; call it `vision_range`.
   - Parse `template.shroud_clearing_range` via `parse_non_negative_fixed_decimal`, else `Err(SpawnError::InvalidVision)`; call it `shroud_range`.
   - If `shroud_range > Fixed::ZERO`: `VisionState::new(VisionConfig { shroud_clearing_range: shroud_range, construction_clearing_range: Fixed::ZERO, reveal_to_all: false }).map_err(|_| SpawnError::InvalidVision)?`; else `None`.
10. **Brain:** Attach a `BrainState` iff `locomotor_kind.is_some() || template.modules.iter().any(|m| m == "AIUpdateInterface" || m == "JetAIUpdate")`:
    - `BrainConfig { vision_range, guard_range: BRAIN_DEFAULT_GUARD_RANGE, auto_acquire: primary_present, can_move: locomotor_kind.is_some(), weapon_slot: WeaponSlotIndex::Primary }`.
    - `BrainState::new(config).map_err(|_| SpawnError::InvalidVision)?` (defensive; vision_range is nonnegative and guard default positive).
    - Otherwise no brain state.
11. **Lifecycle:**
    - `has_destroy = template.modules.iter().any(|m| m == "DestroyDie")`;
    - `has_fx_module = template.modules.iter().any(|m| m == "FXListDie")`;
    - `death_fx`: `None` if `template.death_fx == None`; otherwise `DeathFxKind::from_name(id.as_str()).ok_or(SpawnError::InvalidLifecycle)?` wrapped `Some`.
    - `death_ocl`: `None` if `template.death_ocl == None`; otherwise `DeathOclKind::from_name(id.as_str()).ok_or(SpawnError::InvalidLifecycle)?` wrapped `Some`.
    - `death = if has_destroy || has_fx_module || death_fx.is_some() || death_ocl.is_some() { Some(DeathBehavior { destroy_on_death: has_destroy, death_fx, death_ocl }) } else { None }`.
    - `lifetime_ticks = match template.lifetime_ticks { Some(ticks) => Some(u32::try_from(ticks).map_err(|_| SpawnError::InvalidLifecycle)?), None => None }` (values <= 0 are rejected below by `LifecycleState`; also reject `ticks <= 0` explicitly to keep error deterministic: `Some(0)`/negative → `InvalidLifecycle`).
    - If `death.is_none() && lifetime_ticks.is_none()` → `None`; else `LifecycleState::new(death, lifetime_ticks).map_err(|_| SpawnError::InvalidLifecycle)?`.
12. Return `Ok(ResolvedTemplateSpawn { template_index, health, motion, physics, weapons, turret, brain, lifecycle, vision })`.

Resolution performs zero World mutation and uses no RNG.

---

## 2. `align_to_arena` helpers in existing column modules

For each of `MotionColumns`, `PhysicsColumns`, `WeaponColumns`, `TurretColumns`, `BrainColumns`, `LifecycleColumns`, `VisionColumns`, add exactly:

```rust
pub(crate) fn align_to_arena(&mut self, arena: &EntityArena) -> Result<(), <Module>Error> {
    if self.slots.len() > arena.slot_count() {
        return Err(<Module>Error::Desynchronized);
    }
    self.slots.resize(arena.slot_count(), None);
    Ok(())
}
```
No other changes in those modules (`MotionError`, `PhysicsError`, `WeaponError`, `TurretError`, `BrainError`, `DeathError`, `ShroudError` all already have `Desynchronized`). This pads absent slots with `None` when the arena grows and fails closed without mutation when the column is longer than the arena. Existing `attach`/`detach`/snapshot methods remain unchanged.

---

## 3. `World::spawn_from_template` and rollback (`crates/lc-sim/src/world.rs`)

### 3.1 Public method

```rust
pub fn spawn_from_template(
    &mut self,
    objects: &ObjectsTable,
    weapons: &WeaponsTable,
    locomotors: &LocomotorsTable,
    template_name: &str,
    owner: u32,
    transform: EntityTransform,
) -> Result<EntityId, SpawnError>
```

Exact behavior and precedence:
1. `let player_count = u32::try_from(self.treasuries.len()).unwrap_or(u32::MAX);`
2. `let resolved = resolve_template_spawn(objects, weapons, locomotors, template_name, owner, player_count)?;` (owner/template/component-data errors happen here before any mutation).
3. Defensive shroud-player parity check: if `!self.shroud.is_empty() && owner >= self.shroud.player_count()` → `Err(SpawnError::InvalidOwner)` (unreachable for validated worlds because `from_snapshot`/`from_map` enforce shroud player count == treasuries len).
4. World-state preflight (zero mutation): `let slots = self.entities.slot_count();` require ALL of:
   - `self.components.slot_count() == slots`
   - `self.partition.len() == self.entities.live_count()`
   - `self.motions.slot_count() == slots`
   - `self.physics.slot_count() == slots`
   - `self.weapons.slot_count() == slots`
   - `self.turrets.slot_count() == slots`
   - `self.brains.slot_count() == slots`
   - `self.lifecycles.slot_count() == slots`
   - `self.vision.slot_count() == slots`
   Any mismatch → `Err(SpawnError::Desynchronized)` before any mutation.
5. Allocate/insert components: `let id = self.components.spawn(&mut self.entities, transform, owner, resolved.template_index, resolved.health).map_err(|err| match err { EntityColumnsError::CapacityExceeded => SpawnError::CapacityExceeded, EntityColumnsError::Desynchronized | EntityColumnsError::InvalidSnapshot => SpawnError::Desynchronized })?;`
   (`EntityColumns::spawn` calls `EntityArena::alloc`; capacity failure happens before mutation. On success `components.slot_count() == self.entities.slot_count()`.)
6. Apply all remaining mutations through a fallible closure with cleanup:
   - `self.motions.align_to_arena(&self.entities)` → map any error to `SpawnError::Desynchronized` (and same for physics, weapons, turrets, brains, lifecycles, vision). This pads every column to the new arena slot count before optional attachments.
   - Attach optional states in this fixed order using the new `id`: motion, physics, weapons, turret, brain, lifecycle, vision. Each is `if let Some(state) = resolved.<field> { self.<col>.attach(&self.entities, id, state).map_err(|_| SpawnError::Desynchronized)?; }`.
   - `self.partition.insert(id, transform.position()).map_err(|err| match err { PartitionError::CapacityExceeded => SpawnError::CapacityExceeded, PartitionError::DuplicateEntity | PartitionError::InvalidEntityId | PartitionError::InvalidSnapshot => SpawnError::Desynchronized })?;`
7. If the closure returns `Err(error)`, call private `self.rollback_spawn(id)` then return `Err(error)`:
   ```rust
   fn rollback_spawn(&mut self, id: EntityId) {
       let _ = self.motions.detach(id);
       let _ = self.physics.detach(id);
       let _ = self.weapons.detach(id);
       let _ = self.turrets.detach(id);
       let _ = self.brains.detach(id);
       let _ = self.lifecycles.detach(id);
       let _ = self.vision.detach(id);
       let _ = self.partition.remove(id);
       let _ = self.components.despawn(&mut self.entities, id);
   }
   ```
8. Return `Ok(id)`.

Notes:
- No `pathfinder`/`projectiles`/`debris`/`events`/RNG/shroud-grid/treasury changes; new id does not collide with existing pathfinder keys (generation-qualified) and phase-9 death cleanup still owns despawn.
- After success: entity alive with `owner`, `template_index`, exact transform and health; partition cell == `partition_cell_of(transform.position())`; every column `slot_count() == entities.slot_count()`; `to_snapshot`/`from_snapshot` roundtrips.
- Add `EntityColumnsError` to the existing `use crate::components::{...}` import and `PartitionError` to the existing `use crate::partition::{...}` import in `world.rs`; do not alter any other import's items. `lib.rs` changes only `mod spawn;` and `pub use spawn::SpawnError;`.

---

## 4. Tests (minimum 12 new Rust tests: 7 unit + 5 integration)

Use `include_str!("../../lc-data/tests/fixtures/data/objects.data")`, `.../weapons.data`, `.../locomotors.data` parsed with `serde_json::from_str` (from `src/spawn.rs` path is `../../lc-data/...`; from `tests/p2z_spawn.rs` also `../../lc-data/...`). No `std::fs`.

### Unit tests in `crates/lc-sim/src/spawn.rs` (5)
1. `parse_non_negative_fixed_decimal_grammar_and_rounding`: exact cases in §1.2 plus `"10"`, `"120"`, `"480"`, `"3200"`, `"250"`, `"420"`, `"32767"`; reject empty, sign, whitespace, leading zero, trailing dot, `.5`, exponent, `i32::MAX` overflow, non-digits.
2. `resolve_template_spawn_parses_unit_building_and_world_fixtures`: parse all three fixture tables and assert exact resolved values (use independent literals):
   - `CoalitionAssaultTrooper`: index 7, max/current hp 7_864_320 (120), armor `ArmorInfantry`, motion `Infantry` speed 0 empty waypoints, physics mass `655_360` with defaults, weapon Primary `WepCoalitionRifle`, no turret, brain vision/guard `14_417_920`, auto true, can_move true, weapon_slot Primary, vision clearing `16_384_000`, lifecycle death Some destroy true/fx `BulletHit`/ocl None and lifetime None.
   - `CoalitionMBT`: index 15, hp `31_457_280`, armor `ArmorVehicleMedium`, motion `Tank`, mass `3_276_800`, Primary `WepCoalitionCannon`, turret config `turn_rate_raw 1092`, `pitch_rate_raw 546`, `allows_pitch true`, natural yaw 0, natural/min pitch 0, max pitch 16_384, recenter 60, align tolerance 365; mode Idle, yaw/pitch/target/hold/aligned zeros; brain same 14_417_920 defaults; vision `16_384_000`; lifecycle destroy true/fx `ExplosionMed`.
   - `CoalitionCommandHQ`: index 9, hp `209_715_200`, armor `ArmorCommandCenter`, no motion/physics/weapons/turret/brain, vision clearing `27_525_120`, lifecycle destroy true/fx `ExplosionLarge`.
   - `CoalitionFireBase`: index 12, hp `91_750_400`, armor `ArmorStructure`, no motion/physics, Primary `WepCoalitionFb`, turret default config, brain `vision_range 19_660_800`, guard `14_417_920`, auto true, `can_move false`, weapon Primary, vision clearing `20_971_520`, lifecycle destroy true/fx `ExplosionLarge`.
   - `SupplyDock`: index 61, hp `327_680_000`, armor `ArmorStructure`, no motion/physics/weapons/turret/brain/vision/lifecycle (all `None`).
3. `resolve_template_spawn_handles_weapon_slots_and_synthetic_lifecycle`: clone fixture tables; take `CoalitionAssaultTrooper`, set `weapon_slots` to PRIMARY `Wep_CoalitionRifle`, SECONDARY `Wep_CoalitionCannon`, TERTIARY `Wep_CoalitionMG`; resolve and assert three `WeaponSlotState`s with exact kinds and initial ammo/cooldown (from `WeaponSlotState::new` / profiles; assert kinds and `is_ready`), and `primary_present=true`; then set `lifetime_ticks = Some(90)` and `death_ocl = Some(OclId::new("OCL_GenericDebris"))`; resolve and assert lifecycle lifetime `Some(90)` and death_ocl `Some(DeathOclKind::GenericDebris)`; clear `weapon_slots` (keep locomotor so brain stays attached), resolve and assert weapons `None` and brain `auto_acquire == false`, `can_move == true`.
4. `resolve_template_spawn_rejects_invalid_owner_and_missing_template`: owner == player_count (2) / player_count 0 → `InvalidOwner`; missing name `"NoSuchTemplate"` → `TemplateNotFound`; clone tables remove `"Wep_CoalitionRifle"` from weapons table for trooper → `UnknownWeapon`; remove `"LocoInfantry"` from locomotors table → `UnknownLocomotor`; also add fake weapon to table? (optional; static enum lacks → `UnknownWeapon`; use `WeaponId::new("Wep_DoesNotExist")`).
5. `resolve_template_spawn_rejects_invalid_template_fields`: mutate fixture clones one field at a time and assert exact error:
   - `armor = None` → `MissingArmor`; `armor = Some(ArmorId::new("ArmorUnknown"))` → `InvalidArmor`.
   - `max_health = "0"` / `"abc"` / initial `"0"` / `"121"` (>max) / `"100.5"` valid? test `"121"` greater → InvalidHealth; `"-1"` invalid; `max_health` `"32768"` overflow.
   - locomotor `Some(LocomotorId::new("LocoUnknown"))` → UnknownLocomotor.
   - physics_mass `Some("0")` / `Some("abc")` / `Some("-5")` → InvalidPhysicsMass.
   - weapon_slots insert `"QUATERNARY"` → UnknownWeaponSlot; replace primary id with `"Wep_Unknown"` → UnknownWeapon.
   - has_turret true with missing/turn=0/invalid pitch rate → InvalidTurret (use `CoalitionMBT` clone; also `allows_pitch false` with `pitch_pivot=None` should succeed with default pitch rate 546 and config allows_pitch false — positive counter-case).
   - vision_range `"abc"` / `"-1"` → InvalidVision; shroud_clearing_range `"abc"` → InvalidVision.
   - death_fx `Some(FxListId::new("FX_Unknown"))` → InvalidLifecycle; death_ocl `Some(OclId::new("OCL_Unknown"))` → InvalidLifecycle; lifetime_ticks `Some(0)` / `Some(-1)` / `Some(4_294_967_296)` → InvalidLifecycle.
   - Positive counter-case after each mutation class restored resolves Ok (at least one per test helper).

### Unit tests in `crates/lc-sim/src/world.rs` (2)
6. `spawn_column_alignment_helpers_pad_and_reject_oversized`: create `EntityArena` with 2 allocated slots; each of the 7 columns `align_to_arena` pads `slot_count()` to 2; create another empty arena (`0` slots) and assert each returns its `Desynchronized` error when column length 2 > 0 and column state remains unchanged (`slot_count()==2`).
7. `spawn_from_template_rejects_desync_without_mutation`: parse fixture tables inside test; build `World::new(42,2,100)`; corrupt `world` alignment by allocating an extra arena slot (`let _ = world.entities.alloc().map_err(|e| e.to_string())?;` — private field access allowed in `world.rs` tests) so components len 0 != arena 1; record `to_snapshot` and `hash_state`; call `spawn_from_template` with `CoalitionAssaultTrooper` owner 0 transform (0,0) yaw 0 → `Err(SpawnError::Desynchronized)` and snapshot/hash unchanged. Also test a clean world with same call succeeds after? Could leave positive to integration.

### Integration tests in `crates/lc-sim/tests/p2z_spawn.rs` (>=5)
Use fixture tables; load `MapData` dustbowl via `include_str!("../../lc-data/tests/fixtures/data/maps/dustbowl_valley.data")` and `World::from_map(42, 2, 10_000, &map)?` where needed. Helper `fixed(x: i32, y: i32, yaw: u16)` builds `EntityTransform::new(FixedVec2::new(Fixed::from_int(x), Fixed::from_int(y)), Fixed::ZERO, Angle::from_raw(yaw))`; positions all within dustbowl playable 0..1600.

8. `spawn_template_attaches_components_snapshot_and_continuation_parity`:
   - Assert `SNAPSHOT_FORMAT_VERSION == 12`.
   - Map world; spawn `CoalitionAssaultTrooper` owner0 at (700,700,yaw0) and `CoalitionCommandHQ` owner0 at (1300,1300) and `SupplyDock` owner1 at (200,200) (player count 2). Assert returned ids `(0,1)`, `(1,1)`, `(2,1)`; `alive_entity_count==3`; template indices 7/9/61; exact health/max/armor; public component getters agree/mismatch (motion present only trooper; physics only trooper; weapons only trooper; turret absent for all three; brain present only trooper; lifecycle present for trooper and HQ, absent only for SupplyDock; vision present for trooper and HQ, absent only SupplyDock); partition cells match transforms; all snapshot column `slots.len()==3`; `World::from_snapshot(&world.to_snapshot())` returns Ok; JSON serialize/deserialize `WorldSnapshot` roundtrip and restored hash == original hash; compare `hash_state` against empty map world hash different and against twin with different spawn positions (spawn second world with unit at 701 instead of 700) hash different; run 20 ticks on original and restored world; hashes equal each tick (or final); idle brains/no targets and only shroud updates run deterministically; twin parity holds.
9. `spawn_invalid_requests_are_atomic`:
   - `World::from_map` or `World::new`; record `snap_before = world.to_snapshot()` and `hash_before = world.hash_state()`.
   - Call invalid cases: owner2, template `"NoSuchTemplate"`, cloned fixture `armor=None` on `CoalitionAssaultTrooper`, cloned weapon replaced unknown, cloned health zero, cloned locomotive unknown, cloned physics mass `"0"`, cloned vision invalid, cloned death fx unknown; each assert exact `SpawnError` and snapshot/hash unchanged and `alive_entity_count()==0`. Then spawn valid `CoalitionAssaultTrooper` succeeds and hash changes; snapshot valid. Also test `World::new(42, 0, 0)` spawn owner0 -> `InvalidOwner` (player count 0).
   - Include at least one `InvalidTuple`? no.
10. `spawned_unit_moves_on_map_and_snapshot_continuation_parity`:
    - Map world; spawn `CoalitionAssaultTrooper` owner0 at (700,700); `let id = ...`; enqueue `SimCommand::order_move(0, vec![id], FixedVec2::new(Fixed::from_int(760), Fixed::from_int(700)))`; step 8 ticks; assert `world.entity_transform(id).position().x > Fixed::from_int(700)` and `partition().cell_of(id) == Some(partition_cell_of(...))`; assert brain order `MoveTo`? after 8 ticks hasn't reached 60 units; `entity_brain(id).order()` matches `BrainOrder::MoveTo(target)` with target x 760; assert motion current_speed > 0. Save snapshot at tick 8; step 20 more ticks on original and restored `World::from_snapshot`; hashes equal every tick or final and both entity positions equal.
11. `spawned_tank_fires_kills_enemy_records_death_and_reuses_slot`:
    - Map world; spawn `CoalitionMBT` owner0 at (800,800) and `InsurgentMilitia` owner1 at (880,800); step up to 600 ticks until target dead; assert died within bound; on death tick assert `last_tick_death_events().len()==1`, event fields (`entity_id==target`, owner 1, template_index 41, position (880<<16,800<<16), altitude 0, death_fx Some(BulletHit), death_ocl None, tick == world.tick()-1); assert attacker alive, `alive_entity_count()==1`, partition len 1; assert attacker weapon cooldown? maybe just `entity_brain(attacker).is_some()`; spawn `CoalitionAssaultTrooper` owner0 at (700,700) → expect `EntityId::new(1,2)` (dead slot1 reused, generation 2), assert template index7/health120/motion/brain present and `world.entity_is_alive(target)==false`; step 1 tick more and snapshot roundtrip Ok. Also assert `SNAPSHOT_FORMAT_VERSION==12`.
12. `spawned_lifetime_expires_and_static_vision_and_brain_attach`:
    - Clone fixture objects; set `CoalitionAssaultTrooper.lifetime_ticks = Some(3)`; spawn in `World::new(42,2,100)` at (100,100); step 2 ticks -> alive and `entity_lifecycle(id).and_then(LifecycleState::lifetime_ticks) == Some(1)`; step 1 more tick -> dead, alive count 0, partition len 0.
    - Map world: spawn `CoalitionCommandHQ` owner0 at (800,800), `SupplyDock` owner0 at (1400,1400), `CoalitionFireBase` owner0 at (400,800); assert before step shroud at HQ position is not clear for player0 (initial shrouded); step 1 tick -> `world.shroud().is_position_clear(0, hq_pos)` true; `SupplyDock` position `!world.shroud().is_position_clear(0, dock_pos)` (far from 420/320/300 vision range; 1400 vs 800 distance ~848 > 420+ margin; 1400,1400 to 800,800 ~848); verify HQ has vision, no brain, no motion; SupplyDock has no vision/brain/lifecycle; FireBase has vision config clearing 20_971_520, brain config `can_move false`, auto_acquire true, vision_range 19_660_800, guard 14_417_920, weapon Primary `WepCoalitionFb`, turret Some, motion None; snapshot roundtrip Ok.

Also ensure integration test 11 doesn't become flaky due target dying before first tick? no; 600 ticks enough. If behavior timing differs we'll adjust after running.

Metrics expected: non_test_diff_lines maybe ~600; tests_added 12; cargo_tests 343+12 = 355. Review rounds etc later.

---

## 5. Validation commands (orchestrator only)

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace` and `cargo test --workspace --release` (expect 355 passed, 0 failed, 0 ignored if 12 tests; exact count recorded in ledger)
- `python3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json` (expect 73 Rust files: 71 prior + `spawn.rs` + `p2z_spawn.rs`)
- `git diff LICENSE.md` empty; `git status` no unrelated files.
