# Spec Card `INC-P2-I` — Combat Damage Delivery, Dumb Projectiles, 3D AoE Splash, and World Phase-8 Resolution

- **id:** `INC-P2-I`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat)
- **title:** Combat damage delivery, dumb projectiles, 3D AoE splash, and `World` phase-8 projectile resolution
- **depends_on:** `INC-C3` (`ArmorTable`, `DamageRules`, `DamageInput`, `DamageOutcome`, `DamageableState`, `UnitKindClass`), `INC-P2-A` (`EntityArena`, `EntityId`, `MAX_ENTITY_SLOTS`), `INC-P2-B` (`EntityColumns`, `PartitionGrid`, `partition_cell_of`), `INC-P2-H` (`WeaponKind`, `ProjectileKind`, `WeaponProfile`, `SNAPSHOT_FORMAT_VERSION == 7`, phase-8 cooldown ticking), `lc-math` (`Fixed`, `FixedVec2`, `CanonicalWriter`, `isqrt_u128`, `xxhash64`)
- **non-goals:** **no** unit AI target acquisition, turret rotation, or auto-firing loop; **no** phase-9 death cleanup, despawn, OCL debris, XP/veterancy awards, or container ejection; **no** per-template `EntityGeometry` columns or `lc-data` dependency in `lc-sim`; **no** explosion shockwave impulses (`weapons.data` emits none); **no** audio/FX event buffers or Godot rendering; **no** new `SimCommand` variants or public `World` combat mutators; **no** edits to `entity.rs`, `clock.rs`, `partition.rs`, `locomotor.rs`, `motion.rs`, `physics.rs`, `weapon.rs`, `path_grid.rs`, `path_ops.rs`, or `pathfinder.rs`.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-sim/src/combat.rs` (**EDIT** — make `ArmorProfile::from_resolved` `const fn`; add `default_armor_table()` and `default_damage_rules()`; add 1 unit test).
2. `crates/lc-sim/src/components.rs` (**EDIT** — add `EntityColumns::apply_damage`; add 1 unit test).
3. `crates/lc-sim/src/projectile.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; ~450–550 non-test lines + 6 unit tests).
4. `crates/lc-sim/src/world.rs` (**EDIT** — bump `SNAPSHOT_FORMAT_VERSION` `7 -> 8`; add `projectiles: ProjectileStoreSnapshot` / `projectiles: ProjectileStore` between `weapons` and `partition`; read-only `pub fn projectiles(&self) -> &ProjectileStore`; `to_snapshot`, `from_snapshot`, `hash_state`; phase-8 `self.projectiles.advance_all(...)` immediately after `self.weapons.tick_all_cooldowns(&self.entities)` and before RNG draw).
5. `crates/lc-sim/src/lib.rs` (**EDIT** — add `mod projectile;` and re-export all new public items from `combat` and `projectile`).
6. `crates/lc-sim/tests/p2i_projectiles_combat.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; 4 integration tests).
7. Compatibility-only edits to existing integration tests (ONLY bump `SNAPSHOT_FORMAT_VERSION` `7 -> 8` and insert the 12-byte empty `ProjectileStore` canonical section `[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]` immediately after `weapons` and before `partition` in manual byte buffers; keep all existing test names and assertions intact):
   - `crates/lc-sim/tests/p2a_entity_arena_clock.rs` (`L432`)
   - `crates/lc-sim/tests/p2b_components_partition.rs` (`L133`–`L134` `7 -> 8`, `L444` `214 -> 226`, `L483` `126 -> 138`)
   - `crates/lc-sim/tests/p2c_pathfinder.rs` (`L86`, `L290` `160 -> 172`, `L330` `126 -> 138`)
   - `crates/lc-sim/tests/p2e_motion_state.rs` (`L88`, `L247` `235 -> 247`)
   - `crates/lc-sim/tests/p2f_motion_integration.rs` (`L141`)
   - `crates/lc-sim/tests/p2g_physics.rs` (`L155`, `L319` `251 -> 263`, `L354` `126 -> 138`)
   - `crates/lc-sim/tests/p2h_weapons.rs` (`L122`, `L427` `231 -> 243`)
8. `docs/godot-port/SIM_INVARIANTS.tsv` (**EDIT** — append `SI-P2I-01..03` and update ordering/size/version/phase notes on `SI-P2B-04`, `SI-P2B-05`, `SI-P2B-07`, `SI-P2B-08`, `SI-P2C-09`, `SI-P2E-01`, `SI-P2E-04`, `SI-P2G-01`, `SI-P2G-04`, `SI-P2H-01`, `SI-P2H-04`; preserve header, row order, 11 tab-separated columns, pure LF, trailing newline).

## NEVER-EDIT / locked files

- `crates/lc-sim/src/{clock,entity,locomotor,motion,partition,path_grid,path_ops,pathfinder,physics,weapon}.rs`; `crates/lc-math/**`, `crates/lc-data/**`, `crates/lc-net/**`, `crates/lc-gdext/**`, `crates/lc-soak/**`; all `Cargo.toml`/`Cargo.lock`.
- `docs/godot-port/LOCKED_ORACLES.json`, all hash-locked oracle files (`docs/godot-port/oracles/**`), `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this already-committed card), `LICENSE.md`, `tools/**`, `scripts/**`, `godot/**`, `crates/lc-sim/tests/c3_damage_golden.rs`, `crates/lc-sim/tests/p2d_path_ops.rs`.

## Hard rules (machine gates enforce)

- **Do NOT run `cargo`, `rustc`, `rustfmt`, `clippy`, or `git`.** Orchestrator runs all builds/tests/rustfmt/commits serially.
- Non-test code in `lc-sim`: zero floats (`f32`/`f64` tokens or float literals), zero `HashMap`/`HashSet`, zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`/`Instant`/`SystemTime`, zero `std::fs` (also forbidden in tests by Clippy `disallowed_methods`), zero `.unwrap()`/`.expect(` in non-test code. Use `Result`/`Option` + `match`/`if let`/`?`.
- Avoid narrowing/raw `as` casts: use `i64::from`, `i128::from`, `u128::from`, `i32::try_from`, `u32::try_from`, `usize::try_from` with typed fallbacks/errors. Clippy `-D warnings` must be clean on all targets (watch `too_many_arguments` limit 7, `manual_unwrap_or`, `needless_range_loop`, `redundant_closure`, `bool_to_int_with_if`, `comparison_chain`, `unused_imports`).
- Debug vs release equivalence: explicit `i128`/`u128` widened arithmetic for squared distances, parabolic interpolation, and cell bounds; saturating/clamped outputs; never divide by an unchecked zero; no side effects in `debug_assert!`.
- SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` at top of every new Rust file. Pure LF line endings, no trailing whitespace, `cargo fmt --all -- --check` clean. No `todo!()`/`unimplemented!()`/dummy success/paragraph excuse comments. Every private helper must be used.
- `serde` snapshots use raw primitive fields (`Fixed`/`FixedVec2`/`EntityId` and runtime enums do not derive `Serialize`/`Deserialize` per `PORTING.md` §5.1). Root versioned snapshot DTO (`ProjectileStoreSnapshot`) does **NOT** carry `#[serde(deny_unknown_fields)]`; nested DTOs (`ActiveProjectileSnapshot`, `ProjectilePoint3Snapshot`, `ProjectileEntityIdSnapshot`) **DO** carry `#[serde(deny_unknown_fields)]` (Rule 16).
- Tests must not be tautological: assert exact raw fixture integers (never built by calling production helpers); negative tests verify a valid counter-case succeeds; mutation-free preflight tests compare complete before/after snapshots and canonical bytes; tests return `Result<(), String>` and use `map_err(|e| e.to_string())?`; no `std::fs`, no floats, no `.unwrap()`/`.expect(` in new tests.

## Clean-room / spec references

- `PLAN.md` §7.2 (phase 8: "Weapons & combat resolution": hitscan immediate damage, dumb projectile spawn/flight/detonation, hard-step 3D AoE splash, armor + modifiers, `Health` subtraction, `last_damage_tick`).
- `docs/godot-port/SPEC_FREEZE.md` §12:
  - **Splash:** no linear taper (`(distSq <= primaryRadiusSq) ? primaryDamage : secondaryDamage`, `Weapon.cpp:1551`); `SecondaryDamage == 0` -> full `damage` inside `damage_radius` and `0` outside. `damage_radius == 0` hits only `primary_target` (`Weapon.cpp:1399-1407`). Distance metric is **3D bounding sphere** (`FROM_BOUNDINGSPHERE_3D`, `PartitionManager.cpp:860-915`): `dz = (target.z + z_delta_to_center) - detonation.z`, edge distance `<= 0` when `dx^2 + dy^2 + dz^2 <= (splash_radius + target_bounding_sphere_radius)^2`.
  - **`RadiusDamageAffects`:** all 35 weapons emit `ALLIES ENEMIES NEUTRALS` (`gen_ini_combat.py:424`). Non-primary splash victims include allies, enemies, and neutrals, **skipping only the shooter's self entity** (`source == candidate && primary_target != candidate`). Explicit `primary_target` ignores self-exclusion (`Weapon.cpp:1429-1452`).
  - **Dumb projectiles (`DumbProjectileBehavior`):** 4 projectile objects (`Proj_TankShell`, `Proj_MissileSmall`, `Proj_MissileHeavy`, `Proj_Bomb`); detonation damage, radius, and `DamageType` come from the firing weapon's `WeaponProfile`.
  - **Parabolic arc & `flight_ticks`:** non-homing straight ground track from `launch` to fixed `target` captured at fire time; `flight_ticks = max(1, ceil(horiz_dist / speed_per_tick))`; `arc_peak = max(12.0, horiz_dist * 0.15)`; `xy(t) = lerp(launch.xy, target.xy, t)`; `z(t) = lerp(launch.z, target.z, t) + 4 * t * (1 - t) * arc_peak`; impact at exact tick `elapsed_ticks == flight_ticks`.
  - **Damage constants:** exact armor matrix (10 rows × 8 types) and `DamageRules` match `docs/godot-port/oracles/inc_c3_damage_vectors.txt` lines 8–18.
  - **Squared-distance overflow guard (`PORTING.md` §2.3):** compute all squared distances in widened `u128` raw Q16.16 integers, never `Fixed` squares.
- `REVIEW_RULES.md`: Rule 3 scope, Rule 8 no silent invariant failure, Rule 9 zero floats, Rule 10 no unordered collections/interior mutability, Rule 12 panic-free sim, Rule 13 debug/release equivalence, Rule 14 rounding symmetry (half away from zero), Rule 16 append-only/`deny_unknown_fields` policy, Rule 17 `SIM_INVARIANTS.tsv` parity, Rule 18 World façade boundary, Rule 32 snapshot totality.

---

## 1. `crates/lc-sim/src/combat.rs` edits

1. Change `pub fn from_resolved(multiples: [Fixed; 8]) -> Self` to `pub const fn from_resolved(multiples: [Fixed; 8]) -> Self`, replacing the `iter_mut()` / `Fixed::max` loop with a `const`-compatible `while i < 8` loop checking `if mults[i].to_raw() < 0 { mults[i] = Fixed::ZERO; }`.
2. Add `pub const fn default_armor_table() -> ArmorTable` with exact Q16.16 raw rows matching `docs/godot-port/oracles/inc_c3_damage_vectors.txt` lines 8–17:
   - `0 ArmorDefault`: `[65536, 65536, 65536, 65536, 65536, 65536, 65536, 65536]`
   - `1 ArmorCommandCenter`: `[42598, 52429, 22938, 16384, 13107, 0, 16384, 0]`
   - `2 ArmorStructure`: `[49152, 62259, 39322, 19661, 16384, 0, 19661, 0]`
   - `3 ArmorInfantry`: `[22938, 65536, 98304, 78643, 0, 85197, 65536, 131072]`
   - `4 ArmorHero`: `[26214, 52429, 52429, 45875, 0, 32768, 42598, 58982]`
   - `5 ArmorDozer`: `[55706, 58982, 26214, 26214, 65536, 0, 22938, 0]`
   - `6 ArmorVehicleLight`: `[65536, 62259, 39322, 42598, 65536, 0, 32768, 0]`
   - `7 ArmorVehicleMedium`: `[65536, 55706, 26214, 22938, 65536, 0, 16384, 0]`
   - `8 ArmorVehicleHeavy`: `[55706, 49152, 16384, 13107, 65536, 0, 9830, 0]`
   - `9 ArmorAircraft`: `[78643, 58982, 13107, 72090, 65536, 0, 19661, 0]`
3. Add `pub const fn default_damage_rules() -> DamageRules` matching `inc_c3_damage_vectors.txt` line 18:
   - `hazmat_target_kind: UnitKindClass::Infantry`
   - `hazmat_poison_armor_override: Fixed::ZERO`
   - `hazmat_flame_mult: Fixed::from_raw(32_768)`
   - `composite_target_kind: UnitKindClass::Vehicle`
   - `composite_taken_mult: Fixed::from_raw(52_429)`
   - `type_bonus_damage_type: DamageType::ArmorPiercing`
   - `type_bonus_mult: Fixed::from_raw(81_920)`
   - `veterancy_mults: [Fixed::from_raw(65_536), Fixed::from_raw(72_090), Fixed::from_raw(78_643), Fixed::from_raw(85_197)]`
   - `cohesion_squad_mult: Fixed::from_raw(78_643)`
   - `cohesion_iron_mult: Fixed::from_raw(88_474)`

---

## 2. `crates/lc-sim/src/components.rs` edits

Add:
```rust
pub fn apply_damage(
    &mut self,
    arena: &EntityArena,
    id: EntityId,
    input: &DamageInput,
    armor_table: &ArmorTable,
    rules: &DamageRules,
    tick: u64,
) -> Result<DamageOutcome, EntityColumnsError>
```
7 arguments including `&mut self` (passes Clippy `too_many_arguments` limit 7 without `#[allow]`).
Semantics:
- Mutation-free preflight: reject if `self.slots.len() != arena.slot_count()`, `!arena.is_alive(id)`, `usize::try_from(id.slot())` fails, or `self.slots.get_mut(slot_idx)` is not `Some(Some(entry))`. All failures return `Err(EntityColumnsError::Desynchronized)` with zero mutation.
- On success, delegate exclusively to `entry.health.apply_damage(input, armor_table, rules, tick)` and return `Ok(outcome)`. Does not touch `transform`, `owner`, `template_index`, `arena`, or `partition`.

---

## 3. `crates/lc-sim/src/projectile.rs` (exact API & semantics)

### Constants

```rust
pub const PROJECTILE_STORE_SNAPSHOT_FORMAT_VERSION: u32 = 1;
pub const MAX_ACTIVE_PROJECTILES: usize = 4_096;
pub const PROJECTILE_MIN_ARC_PEAK_RAW: i32 = 786_432; // 12.0 * 65_536
pub const PROJECTILE_MIN_ARC_PEAK: Fixed = Fixed::from_raw(PROJECTILE_MIN_ARC_PEAK_RAW);
pub const PROJECTILE_ARC_RATIO_RAW: i32 = 9_830; // 0.15 * 65_536, half-away-from-zero
pub const PROJECTILE_ARC_RATIO: Fixed = Fixed::from_raw(PROJECTILE_ARC_RATIO_RAW);
```

### Runtime Types (no `Serialize`/`Deserialize` per `PORTING.md` §5.1)

- `#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub struct SimPoint3 { pub xy: FixedVec2, pub z: Fixed }` with `pub const fn new(xy: FixedVec2, z: Fixed) -> Self`.
- `#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)] pub struct ProjectileId(u64);` with `pub const fn raw(self) -> u64` and `pub const fn from_raw(raw: u64) -> Option<Self>` (rejects `0`).
- `#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)] pub struct AttackerModifiers { pub veterancy_level: u8, pub has_type_bonus: bool }`.
- `#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub struct DamageTargetMeta { pub kind: UnitKindClass, pub z_delta_to_center: Fixed, pub bounding_sphere_radius: Fixed, pub under_construction: bool, pub has_hazmat: bool, pub has_composite: bool, pub cohesion_squad_active: bool, pub cohesion_iron_active: bool }`, implementing `Default` with `UnitKindClass::Other`, `Fixed::ZERO`, and `false`.
- `pub struct CombatContext<'a> { pub armor_table: &'a ArmorTable, pub rules: &'a DamageRules, pub tick: u64 }`.
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct WeaponDeliveryParams { pub weapon: WeaponKind, pub source: Option<EntityId>, pub primary_target: Option<EntityId>, pub detonation: SimPoint3, pub attacker_mods: AttackerModifiers, pub max_target_bounding_radius: Fixed }`.
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct ProjectileSpawnParams { pub weapon: WeaponKind, pub source: Option<EntityId>, pub primary_target: Option<EntityId>, pub launch: SimPoint3, pub target: SimPoint3, pub attacker_mods: AttackerModifiers }`.
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct FireShotParams { pub weapon: WeaponKind, pub source: Option<EntityId>, pub primary_target: Option<EntityId>, pub launch: SimPoint3, pub target: SimPoint3, pub attacker_mods: AttackerModifiers, pub max_target_bounding_radius: Fixed }`.
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct DamageHitRecord { pub target: EntityId, pub outcome: DamageOutcome }`.
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct DeliveryReport { pub hits: Vec<DamageHitRecord> }`.
- `#[derive(Clone, Debug, PartialEq, Eq)] pub enum FireShotOutcome { Hitscan(DeliveryReport), Projectile(ProjectileId) }`.
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct ProjectileDetonation { pub projectile_id: ProjectileId, pub weapon: WeaponKind, pub kind: ProjectileKind, pub impact: SimPoint3, pub hits: Vec<DamageHitRecord> }`.
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct ProjectileTickReport { pub advanced_in_flight: u32, pub detonations: Vec<ProjectileDetonation> }`.
- `#[derive(Copy, Clone, Debug, PartialEq, Eq)] pub enum ProjectileError { Desynchronized, CapacityExceeded, IdExhausted, NotAProjectileWeapon, InvalidParameter, InvalidSnapshot }` implementing `std::fmt::Display` (clear lowercase static messages) and `std::error::Error`.

### Pure Deterministic Math Helpers (zero floats, overflow-free `i128`/`u128`)

Private helpers:
- `horiz_dist_sq_u128(a: FixedVec2, b: FixedVec2) -> u128`: `(i128::from(b.x.to_raw()) - i128::from(a.x.to_raw())).unsigned_abs()` squared + same for `y` (never overflows `u128` since `max diff = 2^32`, `max sum sq = 2^65`).
- `round_div_half_away_i128(num: i128, den: u128) -> i128`: assumes `den > 0`; `a = num.unsigned_abs()`, `q = a / den`, `r = a % den`, if `r.saturating_mul(2) >= den { q = q.saturating_add(1) }` (for our bounded inputs `r < den <= 2^64`, exact), reapply sign of `num`.
- `clamp_i128_to_fixed(v: i128) -> Fixed`: clamp to `i128::from(i32::MIN)..=i128::from(i32::MAX)` then `i32::try_from(...).unwrap_or(0)`.
- `valid_entity_id_bounds(id: EntityId) -> bool`: `usize::try_from(id.slot()).is_ok_and(|s| s < MAX_ENTITY_SLOTS) && id.generation() >= 1`.

Public functions:
1. `pub fn compute_projectile_flight_ticks(launch_xy: FixedVec2, target_xy: FixedVec2, weapon_speed_per_tick: Fixed) -> u32`:
   - If `weapon_speed_per_tick <= Fixed::ZERO`, return `1`.
   - `let dist_sq = horiz_dist_sq_u128(launch_xy, target_xy);`
   - `let r = isqrt_u128(dist_sq);`
   - `let ceil_dist = if r.saturating_mul(r) < dist_sq { r.saturating_add(1) } else { r };`
   - `let speed_raw = u128::try_from(weapon_speed_per_tick.to_raw()).unwrap_or(1).max(1);`
   - `let ticks = ceil_dist.div_ceil(speed_raw).max(1);`
   - `u32::try_from(ticks).unwrap_or(u32::MAX)`
2. `pub fn compute_projectile_arc_peak(launch_xy: FixedVec2, target_xy: FixedVec2) -> Fixed`:
   - `let r = isqrt_u128(horiz_dist_sq_u128(launch_xy, target_xy));`
   - `let scaled = r.saturating_mul(u128::try_from(PROJECTILE_ARC_RATIO_RAW).unwrap_or(0)).saturating_add(32_768) / 65_536;`
   - `let peak_raw = i32::try_from(scaled).unwrap_or(i32::MAX).max(PROJECTILE_MIN_ARC_PEAK_RAW);`
   - `Fixed::from_raw(peak_raw)`
   - Note: `r * 9830 + 32768` for `dist = 100.0` (`r = 6_553_600`) yields `983_000` (exact `100 * 9830`, using Q16.16 `PROJECTILE_ARC_RATIO_RAW = 9_830`).
3. `pub fn sample_projectile_position(launch: SimPoint3, target: SimPoint3, arc_peak: Fixed, elapsed_ticks: u32, flight_ticks: u32) -> SimPoint3`:
   - If `flight_ticks == 0 || elapsed_ticks >= flight_ticks`, return `target`.
   - If `elapsed_ticks == 0`, return `launch`.
   - `let k = i128::from(elapsed_ticks); let n = i128::from(flight_ticks); let n_u = u128::from(flight_ticks);`
   - `lerp_i32(a, b) = clamp_i128_to_fixed(i128::from(a) + round_div_half_away_i128((i128::from(b) - i128::from(a)) * k, n_u))`
   - `let z_bump = round_div_half_away_i128(4_i128 * k * (n - k) * i128::from(arc_peak.to_raw()), u128::from(flight_ticks) * u128::from(flight_ticks));`
   - `x = lerp_i32(launch.xy.x.to_raw(), target.xy.x.to_raw())`
   - `y = lerp_i32(launch.xy.y.to_raw(), target.xy.y.to_raw())`
   - `z = clamp_i128_to_fixed(i128::from(lerp_i32(launch.z.to_raw(), target.z.to_raw()).to_raw()) + z_bump)`
   - Return `SimPoint3::new(FixedVec2::new(x, y), z)`.
   - Zero overflow guarantee: `k, n <= u32::MAX`, `4 * k * (n - k) <= 2^64`, times `|i32| <= 2^95 << i128::MAX`; `n * n < 2^64 << u128::MAX`.
4. `pub fn is_within_splash_sphere_3d(detonation: SimPoint3, splash_radius: Fixed, target_pos: SimPoint3, target_z_delta_to_center: Fixed, target_bounding_sphere_radius: Fixed) -> bool`:
   - If `splash_radius <= Fixed::ZERO`, return `false`.
   - `let dx = (i128::from(target_pos.xy.x.to_raw()) - i128::from(detonation.xy.x.to_raw())).unsigned_abs();`
   - `let dy = (i128::from(target_pos.xy.y.to_raw()) - i128::from(detonation.xy.y.to_raw())).unsigned_abs();`
   - `let center_z = i128::from(target_pos.z.to_raw()) + i128::from(target_z_delta_to_center.to_raw());`
   - `let dz = (center_z - i128::from(detonation.z.to_raw())).unsigned_abs();`
   - `let dist_sq = dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)).saturating_add(dz.saturating_mul(dz));`
   - `let sr = u128::try_from(splash_radius.to_raw()).unwrap_or(0);`
   - `let tr = u128::try_from(target_bounding_sphere_radius.max(Fixed::ZERO).to_raw()).unwrap_or(0);`
   - `let sum = sr.saturating_add(tr);`
   - `dist_sq <= sum.saturating_mul(sum)`
   - Note: `max(dx, dy) <= 2^32`, `max(dz) <= 2 * 2^31 + 2^31 = 3 * 2^31`, so `dist_sq <= 2^64 + 2^64 + 9*2^62 << u128::MAX`; `sum <= 2 * i32::MAX < 2^32`, so `sum^2 < 2^64 << u128::MAX`. Exact with zero overflow.

### Combat Delivery & Firing Functions

Helper `validate_world_combat_sync(arena: &EntityArena, components: &EntityColumns, partition: &PartitionGrid) -> Result<(), ProjectileError>`:
- Checks `components.slot_count() == arena.slot_count()`, `partition.len() == arena.live_count()`, and for every alive `id` in `arena.iter_alive()`: `components.transform(arena, id)` is `Some(t)`, `components.health(arena, id)` is `Some(_)`, and `partition.cell_of(id) == Some(partition_cell_of(t.position()))`. Any failure returns `Err(ProjectileError::Desynchronized)`.

Helper `collect_delivery_hits<F>(params: &WeaponDeliveryParams, arena: &EntityArena, components: &EntityColumns, partition: &PartitionGrid, target_meta: &mut F) -> Result<Vec<(EntityId, DamageInput)>, ProjectileError>` (pure, mutation-free):
- Validates `params.attacker_mods.veterancy_level <= 3`, `params.max_target_bounding_radius >= Fixed::ZERO`, and if `source`/`primary_target` are `Some(id)` then `valid_entity_id_bounds(id)` (else `InvalidParameter`).
- Looks up `profile = params.weapon.profile()`.
- Builds `DamageInput` helper closure taking `DamageTargetMeta`:
  `DamageInput { damage_type: profile.damage_type, base_damage: profile.damage, target_kind: meta.kind, target_under_construction: meta.under_construction, veterancy_level: params.attacker_mods.veterancy_level, target_has_hazmat: meta.has_hazmat, target_has_composite: meta.has_composite, attacker_has_type_bonus: params.attacker_mods.has_type_bonus, cohesion_squad_active: meta.cohesion_squad_active, cohesion_iron_active: meta.cohesion_iron_active }`.
- **Single-target branch (`profile.damage_radius <= Fixed::ZERO`):**
  - If `let Some(tid) = params.primary_target` and `arena.is_alive(tid)`:
    - Note: ignores self-exclusion per `Weapon.cpp:1429`.
    - `let meta = target_meta(tid);`
    - Validate `meta.bounding_sphere_radius >= Fixed::ZERO && meta.bounding_sphere_radius <= params.max_target_bounding_radius` (else `InvalidParameter`).
    - Return `Ok(vec![(tid, make_input(meta))])`.
  - Else return `Ok(Vec::new())`.
- **AoE splash branch (`profile.damage_radius > Fixed::ZERO`):**
  - Compute widened `i64` bounding box:
    - `let reach_raw = i64::from(profile.damage_radius.to_raw()) + i64::from(params.max_target_bounding_radius.to_raw());`
    - `let cell_size = i64::from(PARTITION_CELL_SIZE_RAW);`
    - `let min_x = (i64::from(params.detonation.xy.x.to_raw()) - reach_raw).div_euclid(cell_size).clamp(i64::from(MIN_PARTITION_CELL), i64::from(MAX_PARTITION_CELL));`
    - Same for `max_x` (`+ reach_raw`), `min_y`, `max_y`.
    - Convert to `PartitionCell` via `i32::try_from(...).unwrap_or(...)`.
  - Query `partition.query_cells(min_cell, max_cell)` (already sorted ascending `EntityId`).
  - For each `cand_id`:
    - Skip if `params.source == Some(cand_id) && params.primary_target != Some(cand_id)` (self-exclusion on non-primary victims; allies/enemies/neutrals hit per `RadiusDamageAffects = ALLIES ENEMIES NEUTRALS`).
    - Look up `transform = components.transform(arena, cand_id)` (if `None`, return `Err(ProjectileError::Desynchronized)`).
    - `let meta = target_meta(cand_id);`
    - Validate `meta.bounding_sphere_radius >= Fixed::ZERO && meta.bounding_sphere_radius <= params.max_target_bounding_radius` (else `InvalidParameter`).
    - Check `is_within_splash_sphere_3d(params.detonation, profile.damage_radius, SimPoint3::new(transform.position(), transform.altitude()), meta.z_delta_to_center, meta.bounding_sphere_radius)`.
    - If `cand_id` is explicitly `primary_target` and lies inside the splash sphere, it is included once (not excluded by self-exclusion). For splash weapons (`damage_radius > 0`), victims outside the splash sphere are not damaged (`Weapon.cpp:1396`, `SPEC_FREEZE.md` §12).
    - If inside, push `(cand_id, make_input(meta))`.
  - Return `Ok(planned)`.

Public functions:
1. `pub fn deliver_weapon_damage<F>(params: &WeaponDeliveryParams, arena: &EntityArena, components: &mut EntityColumns, partition: &PartitionGrid, ctx: &CombatContext<'_>, mut target_meta: F) -> Result<DeliveryReport, ProjectileError> where F: FnMut(EntityId) -> DamageTargetMeta`:
   - Calls `validate_world_combat_sync(arena, components, partition)?;`
   - Calls `let planned = collect_delivery_hits(params, arena, components, partition, &mut target_meta)?;`
   - **Zero mutation happened before this point.** Now applies `components.apply_damage(arena, tid, &input, ctx.armor_table, ctx.rules, ctx.tick)` in ascending `tid` order (mapping any error to `Desynchronized`) and collects `DamageHitRecord`.
2. `pub fn fire_weapon_shot<F>(params: &FireShotParams, arena: &EntityArena, components: &mut EntityColumns, partition: &PartitionGrid, projectiles: &mut ProjectileStore, ctx: &CombatContext<'_>, target_meta: F) -> Result<FireShotOutcome, ProjectileError> where F: FnMut(EntityId) -> DamageTargetMeta`:
   - If `params.weapon.profile().projectile.is_none()` (hitscan):
     - Builds `WeaponDeliveryParams` with `detonation: params.target` and calls `deliver_weapon_damage(...)`, returning `Ok(FireShotOutcome::Hitscan(report))`.
   - Else (dumb projectile):
     - Builds `ProjectileSpawnParams` and calls `projectiles.spawn(&spawn_params)?`, returning `Ok(FireShotOutcome::Projectile(id))`.

### `ActiveProjectile` & `ProjectileStore`

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveProjectile {
    id: ProjectileId,
    weapon: WeaponKind,
    kind: ProjectileKind,
    source: Option<EntityId>,
    primary_target: Option<EntityId>,
    launch: SimPoint3,
    target: SimPoint3,
    arc_peak: Fixed,
    elapsed_ticks: u32,
    flight_ticks: u32,
    attacker_mods: AttackerModifiers,
}
```
Read-only `const fn` getters for every field + `pub fn position(&self) -> SimPoint3` (calls `sample_projectile_position(self.launch, self.target, self.arc_peak, self.elapsed_ticks, self.flight_ticks)`).

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectileStore {
    next_id: u64,
    projectiles: Vec<ActiveProjectile>,
}
```
Implements `Default` (`next_id: 1`, `projectiles: Vec::new()`).
Methods:
- `pub const fn new() -> Self` (`next_id: 1, projectiles: Vec::new()`)
- `pub fn len(&self) -> usize`
- `pub fn is_empty(&self) -> bool`
- `pub const fn next_id(&self) -> u64`
- `pub fn projectiles(&self) -> &[ActiveProjectile]`
- `pub fn get(&self, id: ProjectileId) -> Option<&ActiveProjectile>` (`binary_search_by_key(&id, |p| p.id).ok().and_then(|i| self.projectiles.get(i))`)
- `pub fn spawn(&mut self, params: &ProjectileSpawnParams) -> Result<ProjectileId, ProjectileError>`:
  - Preflight (zero mutation on error):
    - `let Some(kind) = params.weapon.profile().projectile else { return Err(ProjectileError::NotAProjectileWeapon); };`
    - Check `self.projectiles.len() < MAX_ACTIVE_PROJECTILES` (else `CapacityExceeded`).
    - Check `let Some(new_next_id) = self.next_id.checked_add(1) else { return Err(ProjectileError::IdExhausted); };` so `next_id` is always strictly greater than every spawned `id` and the `from_snapshot` invariant `id < next_id` stays total per Rule 32.
    - Check `params.attacker_mods.veterancy_level <= 3`, and `source`/`primary_target` if `Some` satisfy `valid_entity_id_bounds` (else `InvalidParameter`).
  - Compute `flight_ticks = compute_projectile_flight_ticks(params.launch.xy, params.target.xy, params.weapon.profile().weapon_speed_per_tick)` (always `>= 1`).
  - Compute `arc_peak = compute_projectile_arc_peak(params.launch.xy, params.target.xy)`.
  - Assign `id = ProjectileId(self.next_id)`, `self.next_id = new_next_id`, push `ActiveProjectile` with `elapsed_ticks: 0` (always `< flight_ticks`, strictly ascending `id`).
  - Return `Ok(id)`.
- `pub fn advance_all<F>(&mut self, arena: &EntityArena, components: &mut EntityColumns, partition: &PartitionGrid, ctx: &CombatContext<'_>, max_target_bounding_radius: Fixed, mut target_meta: F) -> Result<ProjectileTickReport, ProjectileError> where F: FnMut(EntityId) -> DamageTargetMeta`:
  - **100% atomic mutation-free preflight:**
    - Validate `max_target_bounding_radius >= Fixed::ZERO` (else `InvalidParameter`). If `self.projectiles.is_empty()`, return `Ok(ProjectileTickReport { advanced_in_flight: 0, detonations: Vec::new() })` immediately without scanning all entities so empty `World::step_tick` ticks stay fast.
    - Otherwise, call `validate_world_combat_sync(arena, components, partition)?;`.
    - For each projectile `p` in `self.projectiles` (strictly ascending `p.id`):
      - `next_elapsed = p.elapsed_ticks.saturating_add(1)`.
      - If `next_elapsed >= p.flight_ticks`: call `collect_delivery_hits(...)` at `detonation: p.target` and append `(p_index, planned_hits)` to a plan vec.
    - **If ANY preflight check or `target_meta` radius check fails, return `Err(...)` with ZERO mutation to `self.projectiles` or `components`.**
  - **Commit phase:**
    - Apply planned detonations in ascending `ProjectileId` order (note: since `DamageableState::apply_damage` does not despawn entities in Phase 8, `arena` and `partition` stay completely valid across sequential detonations in the same tick; an entity killed by projectile 1 has `effectively_dead == true` and subsequent hits no-op cleanly).
    - Retain projectiles with `elapsed_ticks.saturating_add(1) < flight_ticks`, incrementing their `elapsed_ticks += 1`, and count `advanced_in_flight`.
    - Return `Ok(ProjectileTickReport { advanced_in_flight, detonations })`.
- `pub fn to_snapshot(&self) -> ProjectileStoreSnapshot`
- `pub fn from_snapshot(snap: &ProjectileStoreSnapshot) -> Result<Self, ProjectileError>`:
  - `snap.format_version == PROJECTILE_STORE_SNAPSHOT_FORMAT_VERSION`
  - `snap.next_id >= 1`
  - `snap.projectiles.len() <= MAX_ACTIVE_PROJECTILES`
  - Track `prev_id: Option<u64> = None`. For each `ps` in `&snap.projectiles`:
    - `ps.id >= 1 && ps.id < snap.next_id`
    - `prev_id.is_none_or(|prev| ps.id > prev)` (strictly ascending)
    - `let weapon = WeaponKind::from_code(ps.weapon_code).ok_or(InvalidSnapshot)?;`
    - `let kind = ProjectileKind::from_code(ps.kind_code).ok_or(InvalidSnapshot)?;`
    - `weapon.profile().projectile == Some(kind)` (rejects hitscan weapons and mismatched `kind_code`)
    - `let launch = SimPoint3::new(FixedVec2::new(Fixed::from_raw(ps.launch.x), Fixed::from_raw(ps.launch.y)), Fixed::from_raw(ps.launch.z));`
    - `let target = ...;`
    - `ps.flight_ticks == compute_projectile_flight_ticks(launch.xy, target.xy, weapon.profile().weapon_speed_per_tick)` (automatically enforces `>= 1`)
    - `ps.elapsed_ticks < ps.flight_ticks`
    - `ps.arc_peak == compute_projectile_arc_peak(launch.xy, target.xy).to_raw()`
    - `ps.veterancy_level <= 3`
    - `source` and `primary_target` if `Some(e)`: `valid_entity_id_bounds(EntityId::new(e.slot, e.generation))`
    - Update `prev_id = Some(ps.id)`.
- `pub fn write_canonical(&self, w: &mut CanonicalWriter)`:
  - `w.write_u64(self.next_id);`
  - `w.write_u32(u32::try_from(self.projectiles.len()).unwrap_or(u32::MAX));`
  - For each `p` in `&self.projectiles`:
    - `w.write_u64(p.id.raw());`
    - `w.write_u8(p.weapon.code());`
    - `w.write_u8(p.kind.code());`
    - For `opt_id` in `[p.source, p.primary_target]`:
      - `None` => `w.write_bool(false);` (1B)
      - `Some(id)` => `w.write_bool(true); w.write_u32(id.slot()); w.write_u32(id.generation());` (9B)
    - `w.write_i32(p.launch.xy.x.to_raw()); w.write_i32(p.launch.xy.y.to_raw()); w.write_i32(p.launch.z.to_raw());` (12B)
    - `w.write_i32(p.target.xy.x.to_raw()); w.write_i32(p.target.xy.y.to_raw()); w.write_i32(p.target.z.to_raw());` (12B)
    - `w.write_i32(p.arc_peak.to_raw());` (4B)
    - `w.write_u32(p.elapsed_ticks);` (4B)
    - `w.write_u32(p.flight_ticks);` (4B)
    - `w.write_u8(p.attacker_mods.veterancy_level);` (1B)
    - `w.write_bool(p.attacker_mods.has_type_bonus);` (1B)
  - Exact byte sizes: empty store = **12 bytes**; per projectile = **50 bytes** (neither source/target), **58 bytes** (one of source/target), **66 bytes** (both).

### Snapshot DTOs (Rule 16)

```rust
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectilePoint3Snapshot {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectileEntityIdSnapshot {
    pub slot: u32,
    pub generation: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActiveProjectileSnapshot {
    pub id: u64,
    pub weapon_code: u8,
    pub kind_code: u8,
    pub source: Option<ProjectileEntityIdSnapshot>,
    pub primary_target: Option<ProjectileEntityIdSnapshot>,
    pub launch: ProjectilePoint3Snapshot,
    pub target: ProjectilePoint3Snapshot,
    pub arc_peak: i32,
    pub elapsed_ticks: u32,
    pub flight_ticks: u32,
    pub veterancy_level: u8,
    pub has_type_bonus: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectileStoreSnapshot {
    pub format_version: u32,
    pub next_id: u64,
    pub projectiles: Vec<ActiveProjectileSnapshot>,
}
```
Root `ProjectileStoreSnapshot` has **NO** `deny_unknown_fields`; all nested DTOs carry `#[serde(deny_unknown_fields)]`.

---

## 4. `crates/lc-sim/src/world.rs` edits

1. Bump `pub const SNAPSHOT_FORMAT_VERSION: u32 = 8;`.
2. Import `default_armor_table`, `default_damage_rules` from `crate::combat`, and `CombatContext`, `DamageTargetMeta`, `ProjectileStore`, `ProjectileStoreSnapshot` from `crate::projectile`.
3. Add `pub projectiles: ProjectileStoreSnapshot` to `WorldSnapshot` immediately after `weapons` and before `partition`.
4. Add private `projectiles: ProjectileStore` field to `World` immediately after `weapons` and before `partition`. Initialize `ProjectileStore::new()` in `World::new`.
5. Add read-only getter: `pub fn projectiles(&self) -> &ProjectileStore { &self.projectiles }`.
6. In `step_tick`, inside Phase 8 immediately after `let _ = self.weapons.tick_all_cooldowns(&self.entities);` and before `let _ = self.rng.next_u64();`:
   ```rust
   let armor_table = default_armor_table();
   let damage_rules = default_damage_rules();
   let combat_ctx = CombatContext {
       armor_table: &armor_table,
       rules: &damage_rules,
       tick: self.tick,
   };
   let _ = self.projectiles.advance_all(
       &self.entities,
       &mut self.components,
       &self.partition,
       &combat_ctx,
       Fixed::ZERO,
       |_| DamageTargetMeta::default(),
   );
   ```
   (Preflight cannot fail on reachable validated `World` state; mirrors phase-5/6/8 `let _` pattern.)
7. In `to_snapshot`: `projectiles: self.projectiles.to_snapshot(),`.
8. In `from_snapshot`: validate `let projectiles = ProjectileStore::from_snapshot(&snap.projectiles).map_err(|_| SnapshotError("invalid projectile store snapshot"))?;` immediately after `weapons` and before `partition`.
9. In `hash_state`: write `self.projectiles.write_canonical(&mut w);` immediately after `self.weapons.write_canonical(&self.entities, &mut w);` and before `self.partition.write_canonical(&mut w);`.

---

## 5. `crates/lc-sim/src/lib.rs` edits

- Add `mod projectile;`.
- Export `default_armor_table`, `default_damage_rules` from `combat`.
- Export from `projectile`: `ActiveProjectile`, `ActiveProjectileSnapshot`, `AttackerModifiers`, `CombatContext`, `DamageHitRecord`, `DamageTargetMeta`, `DeliveryReport`, `FireShotOutcome`, `FireShotParams`, `MAX_ACTIVE_PROJECTILES`, `PROJECTILE_ARC_RATIO`, `PROJECTILE_ARC_RATIO_RAW`, `PROJECTILE_MIN_ARC_PEAK`, `PROJECTILE_MIN_ARC_PEAK_RAW`, `PROJECTILE_STORE_SNAPSHOT_FORMAT_VERSION`, `ProjectileDetonation`, `ProjectileEntityIdSnapshot`, `ProjectileError`, `ProjectileId`, `ProjectilePoint3Snapshot`, `ProjectileSpawnParams`, `ProjectileStore`, `ProjectileStoreSnapshot`, `ProjectileTickReport`, `SimPoint3`, `WeaponDeliveryParams`, `compute_projectile_arc_peak`, `compute_projectile_flight_ticks`, `deliver_weapon_damage`, `fire_weapon_shot`, `is_within_splash_sphere_3d`, `sample_projectile_position`.

---

## 6. Exact canonical world byte lengths (`SNAPSHOT_FORMAT_VERSION == 8`)

Empty `ProjectileStore` canonical section = **12 bytes**: `[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]` (`next_id = 1u64 LE`, `len = 0u32 LE`).

| World fixture | Prior (v7) | New (v8) | Delta |
|---|---:|---:|---|
| Empty world (`World::new(42, 2, 100)`) | 126 | **138** | +12 |
| `p2b` one-entity all-None | 214 | **226** | +12 |
| `p2c` manual 0-entity | 160 | **172** | +12 |
| `p2e` one-entity motion-present | 235 | **247** | +12 |
| `p2g` one-entity physics-present | 251 | **263** | +12 |
| `p2h` one-entity weapons-present (Primary-only) | 231 | **243** | +12 |
| `p2i` one-entity + 1 active projectile (`source=Some(id0)`, `primary_target=None`) | — | **284** | `226 + 58` |

---

## 7. `docs/godot-port/SIM_INVARIANTS.tsv` edits

Append 3 new rows (11 tab-separated columns, status `landed-phase2`):
- `SI-P2I-01`: `ProjectileStore` / `next_id` / monotonic u64 starting at 1, `checked_add(1)` on `spawn` (rejects `IdExhausted` before `u64::MAX`), canonical u64 LE / `Y`/`Y`
- `SI-P2I-02`: `ProjectileStore` / `projectiles` / `Vec<ActiveProjectile>` strictly ascending `id < next_id`, cap `MAX_ACTIVE_PROJECTILES = 4_096`, `elapsed_ticks < flight_ticks`, validated `arc_peak`/`flight_ticks`/projectile `WeaponKind`/`veterancy_level <= 3`/bounded `EntityId`s; root DTO no `deny_unknown_fields`, nested DTOs deny; canonical 12B header + 50/58/66B per projectile / `Y`/`Y`
- `SI-P2I-03`: `World` / `projectiles` / phase-8 `self.projectiles.advance_all(...)` immediately after `self.weapons.tick_all_cooldowns(&self.entities)` and before RNG draw; `SNAPSHOT_FORMAT_VERSION == 8`; canonical order `entities -> components -> motions -> physics -> weapons -> projectiles -> partition -> path_grid -> pathfinder -> scalar fields`; byte lengths `138/226/172/247/263/243/284` / `Y`/`Y`

Update ordering/size/version/phase text cells ONLY (preserve prior `test_ids`) on `SI-P2B-04`, `SI-P2B-05`, `SI-P2B-07`, `SI-P2B-08`, `SI-P2C-09`, `SI-P2E-01`, `SI-P2E-04`, `SI-P2G-01`, `SI-P2G-04`, `SI-P2H-01`, and `SI-P2H-04` to reflect `projectiles` between `weapons` and `partition`, `SNAPSHOT_FORMAT_VERSION == 8`, updated byte lengths (`138/226/172/247/263/243`), and phase-8 `advance_all` after `weapons.tick_all_cooldowns` before RNG draw (plus `EntityColumns::apply_damage` mutation note on `SI-P2B-04`).

---

## 8. Required tests (exact names; 12 new Rust tests: `166 -> 178`)

### Unit tests in `crates/lc-sim/src/combat.rs` (1)
1. `default_armor_table_and_rules_match_known_values` — asserts all 10 armor rows (80 raw Q16.16 entries), all `DamageRules` fields, and representative damage calculations (`Sniper` vs `ArmorInfantry` 2x, `Laser` vs `ArmorInfantry` 0x, `ArmorPiercing` vs `ArmorVehicleHeavy` 0.85x).

### Unit tests in `crates/lc-sim/src/components.rs` (1)
1. `entity_columns_apply_damage_and_desync_guards` — applies damage updating `health` (`damage_callback_count`, `last_damage_tick`, `current_hp`) while preserving `transform`/`owner`/`template_index`; verifies fail-closed `Desynchronized` with zero mutation on stale handle, dead entity, and `slots.len() != arena.slot_count()`.

### Unit tests in `crates/lc-sim/src/projectile.rs` (6)
1. `flight_ticks_and_arc_peak_exact_fixtures` — all 4 projectile kinds, zero-distance (`flight_ticks = 1`, `arc_peak = 786_432`), exact `WepCoalitionCannon` 42u (`flight_ticks = 3`, `arc_peak = 786_432`), `isqrt` boundary (`dx = 917_504, dy = 0` -> 1 tick vs `dx = 917_504, dy = 1` -> 2 ticks), large-distance `100u` (`arc_peak = 983_000`), zero/negative speed returns `1`.
2. `parabolic_arc_symmetry_endpoints_and_overflow_safety` — exact fixtures for `42u` (`k=0 -> (0,0,0)`, `k=1 -> (917_504,0,699_051)`, `k=2 -> (1_835_008,0,699_051)`, `k=3 -> (2_752_512,0,0)`), even-tick midpoint peak `mid_z + arc_peak`, symmetry `k` vs `n-k`, extreme `i32::MIN`/`i32::MAX` coords and `flight_ticks = u32::MAX` panic-free.
3. `splash_sphere_3d_exact_boundary_and_z_center_offset` — exact `<=` boundary accepted vs `+1 LSB` outside rejected, `z_delta_to_center` vertical offset brings high target into or out of sphere, `bounding_sphere_radius` extension, negative radius clamped to `0`, `splash_radius <= 0` always `false`, extreme coords no overflow.
4. `deliver_weapon_damage_hitscan_single_target_and_aoe_self_exclusion` — zero-radius `WepCoalitionSniper` hits only `primary_target` (+ under-construction guard); AoE hitscan (`WepInsurgentTrap`) hits ally/enemy/neutral inside 3D sphere, skips self when non-primary, hits self when explicit `primary_target`, skips outside sphere; atomic fail-closed preflight on desynced `partition` and invalid `target_meta` radius (`> max_target_bounding_radius` or negative) leaving all health unchanged.
5. `projectile_store_spawn_flight_detonation_and_fire_shot_dispatch` — `fire_weapon_shot` hitscan vs all 4 dumb projectile kinds, exact tick-by-tick arc advance and detonation at `elapsed_ticks == flight_ticks`, shooter dying mid-flight still lets projectile detonate safely, ascending `ProjectileId` + `EntityId` order, cap/error checks (`NotAProjectileWeapon`, `CapacityExceeded` or `IdExhausted`, invalid `veterancy_level`, invalid `EntityId`) mutation-free.
6. `projectile_store_snapshot_validation_and_canonical_bytes` — hand-assembled exact canonical bytes (empty 12B, single-entity source 58B, both source+target 66B), positive roundtrip including exact `MAX_ACTIVE_PROJECTILES` cap and unknown root JSON field, isolated negative matrix covering every `from_snapshot` guard (`format_version`, `next_id == 0`, len > cap, `id == 0`, `id >= next_id`, duplicate/non-ascending `id`, invalid `weapon_code`, invalid `kind_code`, hitscan weapon, mismatched `kind_code`, wrong `flight_ticks`, `elapsed_ticks >= flight_ticks`, wrong `arc_peak`, `veterancy_level > 3`, invalid `source`/`primary_target` slot or gen 0) + nested `deny_unknown_fields` on all 3 nested DTOs.

### Integration tests in `crates/lc-sim/tests/p2i_projectiles_combat.rs` (4)
1. `world_projectile_snapshot_roundtrip_and_hash_sensitivity` — verifies `SNAPSHOT_FORMAT_VERSION == 8`, read-only `projectiles()` getter, JSON roundtrip, hash sensitivity on every projectile field (`next_id`, `id`, `weapon`, `source`, `primary_target`, `launch`, `target`, `elapsed_ticks`, `veterancy_level`, `has_type_bonus`), and `from_snapshot` rejection on corrupt projectile snapshot.
2. `world_canonical_hash_exact_bytes_with_projectile` — hand-assembled exact `xxhash64(0x4C43_2026_0001_0001, &bytes)` for empty world (`138` bytes) and one-entity + one active projectile (`source = Some(id0)`, `primary_target = None`, `284` bytes).
3. `world_step_tick_phase8_projectile_flight_detonation_and_self_exclusion` — restores `World` with shooter (owner 0), enemy (owner 1), ally (owner 0), distant bystander (owner 1), and in-flight `WepCoalitionCannon` (`Proj_TankShell`, `flight_ticks = 3`) aimed near shooter+enemy+ally; steps ticks verifying parabolic position and no damage after ticks 0 and 1, exact hard-step AoE detonation on tick 2 (`elapsed 2 -> 3`), enemy and ally damaged per `default_armor_table()`, shooter skipped by self-exclusion, bystander untouched, projectile removed.
4. `world_mid_flight_snapshot_continuation_parity_and_u64_max_tick` — splits a `World` mid-flight via JSON snapshot roundtrip and asserts bit-identical `hash_state` through detonation and 20 post-detonation ticks; also verifies projectile flight and detonation across `tick = u64::MAX - 1 -> u64::MAX -> 0 -> 1` wrap (with `flight_ticks = 3`, the third `step_tick()` runs Phase 8 at `self.tick == 0` and wraps `world.tick()` to `1`, so assert `last_damage_tick == 0`).

---

## 9. Machine gate expectations

- `cargo fmt --all -- --check` clean
- `cargo clippy --workspace --all-targets -- -D warnings` clean
- `py -3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json` OK
- `cargo test --workspace` and `cargo test --workspace --release` pass (workspace total **178 passed, 0 failed, 0 ignored**)
- `c3_damage_golden` passes all 84,305 oracle assertions
- Full `py -3 scripts/ci_phase0.py` pass before final commit
