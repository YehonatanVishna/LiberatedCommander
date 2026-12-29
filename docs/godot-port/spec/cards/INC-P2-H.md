# Spec Card `INC-P2-H` — 35-Weapon Catalog, Range/Domain Helpers, Generation-Owned `WeaponColumns`, and World Phase-8 Cooldown Wiring

- **id:** `INC-P2-H`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat)
- **title:** `lc-sim` 35-weapon catalog (`WeaponSlotIndex`, `ProjectileKind`, `WeaponKind`, `WeaponProfile`, `WEAPON_PROFILES`), range/anti-domain helpers, generation-owned `WeaponColumns`, `World::step_tick` phase-8 cooldown ticking, and `SNAPSHOT_FORMAT_VERSION == 7` snapshot/hash wiring
- **depends_on:** `INC-C3` (`DamageType`, `UnitKindClass`), `INC-P2-A` (`EntityArena`, `EntityId`, `MAX_ENTITY_SLOTS`), `INC-P2-E` (`MotionColumns` generation-owned slot/snapshot pattern), `INC-P2-G` (`PhysicsColumns`, `SNAPSHOT_FORMAT_VERSION == 6`, phase-6 wiring), `lc-math` (`Fixed`, `FixedVec2`, `CanonicalWriter`, `xxhash64`)
- **non-goals:** **no** projectile entities or parabolic trajectory integration, **no** hitscan damage delivery, **no** 3D AoE splash resolution, **no** `EntityColumns::apply_damage` / `health_mut`, **no** turret rotation or pitch tracking, **no** unit AI target acquisition or auto-fire loop, **no** shroud visibility checks, **no** `DemoTrap` proximity behavior, **no** weapon-bonus/veterancy/upgrade multipliers in `weapon.rs`, **no** `lc-data` dependency or runtime JSON parsing, **no** new `SimCommand` variants or public `World` weapon mutators, **no** Godot/network changes, **no** edits to `combat.rs`, `components.rs`, `entity.rs`, `locomotor.rs`, `motion.rs`, `physics.rs`, `partition.rs`, `clock.rs`, `path_grid.rs`, `path_ops.rs`, or `pathfinder.rs`.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-sim/src/weapon.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`).
2. `crates/lc-sim/src/world.rs` (**EDIT** — `SNAPSHOT_FORMAT_VERSION = 7`, `WorldSnapshot.weapons`, private `World.weapons`, read-only `entity_weapons`/`weapons`, `to_snapshot`, `from_snapshot`, `hash_state`, phase-8 `self.weapons.tick_all_cooldowns(&self.entities)`; keep all existing inline tests intact).
3. `crates/lc-sim/src/lib.rs` (**EDIT** — add `mod weapon;` and `pub use weapon::{...};`).
4. `crates/lc-sim/tests/p2h_weapons.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`).
5. Minimal compatibility edits to existing integration tests (keep all existing test names and assertions intact):
   - `crates/lc-sim/tests/p2a_entity_arena_clock.rs` (version `6 -> 7`; `attach_default_components` populates `snap.weapons = WeaponColumnsSnapshot { format_version: WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION, slots: vec![None; arena.slot_count()] }`).
   - `crates/lc-sim/tests/p2b_components_partition.rs` (version `6 -> 7` on lines 129 and 130; `apply_to_world_snapshot` populates `snap.weapons`; manual canonical bytes insert weapons `[1, 0, 0, 0, 0]` after physics in one-entity test `209 -> 214` and `[0, 0, 0, 0]` in empty test `122 -> 126`).
   - `crates/lc-sim/tests/p2c_pathfinder.rs` (version `6 -> 7`; manual canonical bytes insert `[0, 0, 0, 0]` after physics in both tests `156 -> 160` and `122 -> 126`).
   - `crates/lc-sim/tests/p2e_motion_state.rs` (version `6 -> 7`; `apply_motion_entity` populates `snap.weapons`; `stale_world` manual setup sets `stale_world.weapons` with `format_version: WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION, slots: vec![None]`; manual canonical bytes insert `[1, 0, 0, 0, 0]` after physics `230 -> 235`).
   - `crates/lc-sim/tests/p2f_motion_integration.rs` (version `6 -> 7`; `apply_world_parts` populates `snap.weapons`; AND all three manual 1-slot setups `snap`, `stale_snap`, `positive_snap` in `p2f_world_step_tick_snapshot_continuation_and_stale_motion` set `.weapons = WeaponColumnsSnapshot { format_version: WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION, slots: vec![None] }`).
   - `crates/lc-sim/tests/p2g_physics.rs` (version `6 -> 7`; `apply_physics_entity` populates `snap.weapons`; `expected` manual canonical bytes insert `[1, 0, 0, 0, 0]` after physics `246 -> 251`; `expected_empty` inserts `[0, 0, 0, 0]` after physics `122 -> 126`; `stale_world` manual setup sets `stale_world.weapons = WeaponColumnsSnapshot { format_version: WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION, slots: vec![None] }`).
6. `docs/godot-port/SIM_INVARIANTS.tsv` (**EDIT** — append `SI-P2H-01..04` and apply exact ordering/size/phase cells in section 6; preserve header, row order, 11 tab-separated columns, pure LF, trailing newline).

## NEVER-EDIT / locked files

- `crates/lc-sim/src/{clock,combat,components,entity,locomotor,motion,partition,path_grid,path_ops,pathfinder,physics}.rs`; `crates/lc-math/**`, `crates/lc-data/**`, `crates/lc-net/**`, `crates/lc-gdext/**`, `crates/lc-soak/**`; all `Cargo.toml`/`Cargo.lock`.
- `docs/godot-port/LOCKED_ORACLES.json`, all hash-locked oracle files, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this already-committed card), `LICENSE.md`, `tools/**`, `scripts/**`, `godot/**`, `crates/lc-sim/tests/c3_damage_golden.rs`, `crates/lc-sim/tests/p2d_path_ops.rs`.

## Hard rules (machine gates enforce)

- **Do NOT run `cargo`, `rustc`, `rustfmt`, `clippy`, or `git`.** Orchestrator runs all builds/tests/rustfmt/commits serially.
- Non-test code in `lc-sim`: zero floats (`f32`/`f64` tokens or float literals), zero `HashMap`/`HashSet`, zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`/`Instant`/`SystemTime`, zero `std::fs` (also forbidden in tests by Clippy `disallowed_methods`), zero `.unwrap()`/`.expect(` in non-test code. Use `Result`/`Option` + `match`/`if let`/`?`.
- Avoid narrowing/raw `as` casts: use `i64::from`, `u128::try_from`, `i32::try_from`, `u32::try_from`, `usize::try_from` with typed fallbacks/errors. Clippy `-D warnings` must be clean on all targets (watch `manual_unwrap_or`, `needless_range_loop`, `redundant_closure`, `too_many_arguments`, `bool_to_int_with_if`, `comparison_chain`, `unused_imports`).
- Debug vs release equivalence: use `Fixed`/`FixedVec2` saturating/widened arithmetic (no unchecked `i32`/`u32` overflow, no squared `Fixed` distances). Never divide by an unchecked zero.
- SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` at top of every new Rust file. Pure LF line endings, no trailing whitespace, `cargo fmt --all -- --check` clean. No `todo!()`/`unimplemented!()`/dummy success/paragraph excuse comments. Every private helper must be used.
- `serde` snapshots use raw primitive fields (`Fixed`/`FixedVec2` and runtime enums do not derive `Serialize`/`Deserialize` per `PORTING.md` §5.1). Root versioned snapshot DTO (`WeaponColumnsSnapshot`) does **NOT** carry `#[serde(deny_unknown_fields)]`; nested DTOs (`WeaponEntitySlotSnapshot`, `WeaponSlotStateSnapshot`) **DO** carry `#[serde(deny_unknown_fields)]` (Rule 16).
- Tests must not be tautological: assert exact raw fixture integers (never built by calling production helpers); negative tests verify a valid counter-case succeeds; mutation-free preflight tests compare complete before/after snapshots and canonical bytes; tests return `Result<(), String>` and use `map_err(|e| e.to_string())?`; no `std::fs`, no floats, no `.unwrap()`/`.expect(` in new tests.

## Clean-room / spec references

- `PLAN.md` §7.2 (phase 8 "Weapons & combat resolution"), §7.4 (weapon slots, clip/reload, anti-domain, range).
- `docs/godot-port/SPEC_FREEZE.md` §12:
  - 35 weapons, 3 weapon slots (`PRIMARY`/`SECONDARY`/`TERTIARY`), 4 dumb projectile kinds (`Proj_TankShell`, `Proj_MissileSmall`, `Proj_MissileHeavy`, `Proj_Bomb`).
  - Range adjustment (active `GeneralsMD` flags): `maxR_eff = max(0, AttackRange - 2.5)`, `minR_eff = max(0, MinimumAttackRange - 2.5)`; 2D edge-to-edge distance `edge2d = max(0, center_dist_2d - rA - rB)`; in range iff `minR_eff <= edge2d <= maxR_eff`.
  - Squared-distance overflow guard (`PORTING.md` §2.3): compare squared distances in widened `u128`/`i128` raw Q16.16 integers, never `Fixed` squares.
  - Velocity conversion: `parseVelocityReal` divides by 30 (`WeaponSpeed = 420` -> `14.0 u/tick`; `999999` saturates to `Fixed::MAX` = `2_147_483_647`).
  - Durations: `ceil(ms * 30 / 1000)` integer ticks (exact values exported in `weapons.data`).
  - All 35 weapons have `anti_ground = true`; 10 have `anti_airborne_infantry = true` and `anti_airborne_vehicle = true`; all 35 have `death_type = NORMAL` and `radius_damage_affects = ["ALLIES", "ENEMIES", "NEUTRALS"]`.
- Data source: `crates/lc-data/tests/fixtures/data/weapons.data` (schema_version 1, 35 sorted keys).
- `REVIEW_RULES.md`: Rule 3 scope, Rule 8 no silent failure on invariants, Rule 9 zero floats, Rule 10 no unordered collections/interior mutability, Rule 12 panic-free sim, Rule 13 debug/release equivalence, Rule 14 rounding symmetry, Rule 16 append-only/`deny_unknown_fields` policy, Rule 17 `SIM_INVARIANTS.tsv` parity, Rule 18 World façade boundary, Rule 32 snapshot totality.

---

## 1. `crates/lc-sim/src/weapon.rs` (exact API & semantics)

### Constants

```rust
pub const WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION: u32 = 1;
pub const WEAPON_PROFILE_COUNT: usize = 35;
pub const WEAPON_SLOT_COUNT: usize = 3;
pub const WEAPON_RANGE_ADJUSTMENT_RAW: i32 = 163_840; // 2.5 * 65_536
pub const WEAPON_RANGE_ADJUSTMENT: Fixed = Fixed::from_raw(WEAPON_RANGE_ADJUSTMENT_RAW);
```

### Enums

#### `WeaponSlotIndex`
`#[repr(u8)]`, `#[derive(Copy, Clone, Debug, PartialEq, Eq)]`:
- `Primary = 0` (`"PRIMARY"`), `Secondary = 1` (`"SECONDARY"`), `Tertiary = 2` (`"TERTIARY"`).
- `pub const ALL: [Self; WEAPON_SLOT_COUNT] = [Self::Primary, Self::Secondary, Self::Tertiary];`
- `pub const fn index(self) -> usize`
- `pub const fn code(self) -> u8`
- `pub const fn from_code(code: u8) -> Option<Self>`
- `pub const fn as_str(self) -> &'static str`

#### `ProjectileKind`
`#[repr(u8)]`, `#[derive(Copy, Clone, Debug, PartialEq, Eq)]`:
- `TankShell = 0` (`"Proj_TankShell"`), `MissileSmall = 1` (`"Proj_MissileSmall"`), `MissileHeavy = 2` (`"Proj_MissileHeavy"`), `Bomb = 3` (`"Proj_Bomb"`).
- `pub const ALL: [Self; 4] = [Self::TankShell, Self::MissileSmall, Self::MissileHeavy, Self::Bomb];`
- `pub const fn code(self) -> u8`
- `pub const fn from_code(code: u8) -> Option<Self>`
- `pub const fn name(self) -> &'static str`
- `pub fn from_name(name: &str) -> Option<Self>`

#### `WeaponKind`
`#[repr(u8)]`, `#[derive(Copy, Clone, Debug, PartialEq, Eq)]` — exact alphabetical order of `weapons.data` keys (`0..=34`), Clippy-clean CamelCase identifiers:
- `0..=34`: `VehicleCrashesIntoBuildingWeapon`, `VehicleCrashesIntoNonBuildingWeapon`, `WepCoalitionAt`, `WepCoalitionAirMissile`, `WepCoalitionBomb`, `WepCoalitionCannon`, `WepCoalitionFb`, `WepCoalitionHeavyCannon`, `WepCoalitionHeliMissile`, `WepCoalitionMg`, `WepCoalitionRifle`, `WepCoalitionSam`, `WepCoalitionSniper`, `WepCoalitionTomahawk`, `WepInsurgentBuggyRocket`, `WepInsurgentCannon`, `WepInsurgentChem`, `WepInsurgentHeavyCannon`, `WepInsurgentMg`, `WepInsurgentQuad`, `WepInsurgentRpg`, `WepInsurgentRifle`, `WepInsurgentScud`, `WepInsurgentSniper`, `WepInsurgentStinger`, `WepInsurgentTrap`, `WepSyndicateAt`, `WepSyndicateAirMissile`, `WepSyndicateArtillery`, `WepSyndicateCannon`, `WepSyndicateDualCannon`, `WepSyndicateEmp`, `WepSyndicateFlame`, `WepSyndicateGatling`, `WepSyndicateRifle`.
- Methods:
  - `pub const ALL: [Self; WEAPON_PROFILE_COUNT]`
  - `pub const fn code(self) -> u8`
  - `pub const fn from_code(code: u8) -> Option<Self>`
  - `pub const fn name(self) -> &'static str` (exact `weapons.data` string, e.g. `"Wep_CoalitionAT"`, `"Wep_SyndicateEMP"`)
  - `pub fn from_name(name: &str) -> Option<Self>`
  - `pub fn profile(self) -> &'static WeaponProfile` (exhaustive `match` over all 35 variants indexing `&WEAPON_PROFILES[i]`).

### `WeaponProfile` & `WEAPON_PROFILES`

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct WeaponProfile {
    pub kind: WeaponKind,
    pub damage: Fixed,
    pub damage_radius: Fixed,
    pub damage_type: DamageType,
    pub attack_range: Fixed,
    pub min_range: Fixed,
    pub weapon_speed_per_tick: Fixed,
    pub hitscan: bool,
    pub projectile: Option<ProjectileKind>,
    pub delay_ticks: u32,
    pub clip_size: u32,
    pub clip_reload_ticks: u32,
    pub anti_ground: bool,
    pub anti_airborne_infantry: bool,
    pub anti_airborne_vehicle: bool,
}
```
Use a private `const fn` constructor to keep `WEAPON_PROFILES: [WeaponProfile; WEAPON_PROFILE_COUNT]` compact and readable. Every raw value below is exact half-away-from-zero Q16.16 from `weapons.data` (`weapon_speed_per_tick = round_half_away(speed * 65536 / 30)` clamped to `i32::MAX`; `999999` saturates to `2_147_483_647`):

| Code | Variant | `weapons.data` key | `damage` | `damage_radius` | `damage_type` | `attack_range` | `min_range` | `speed/tick` | `hitscan` | `projectile` | `delay` | `clip` | `reload` | `G/AI/AV` |
|---:|---|---|---:|---:|---|---:|---:|---:|---|---|---:|---:|---:|---|
| 0 | `VehicleCrashesIntoBuildingWeapon` | `VehicleCrashesIntoBuildingWeapon` | 5242880 | 1048576 | `Explosion` | 0 | 0 | 2147483647 | true | `None` | 3 | 0 | 0 | 1/0/0 |
| 1 | `VehicleCrashesIntoNonBuildingWeapon` | `VehicleCrashesIntoNonBuildingWeapon` | 3932160 | 786432 | `Explosion` | 0 | 0 | 2147483647 | true | `None` | 3 | 0 | 0 | 1/0/0 |
| 2 | `WepCoalitionAt` | `Wep_CoalitionAT` | 3604480 | 524288 | `ArmorPiercing` | 12779520 | 0 | 655360 | false | `MissileSmall` | 60 | 0 | 0 | 1/1/1 |
| 3 | `WepCoalitionAirMissile` | `Wep_CoalitionAirMissile` | 5570560 | 1048576 | `ArmorPiercing` | 17039360 | 0 | 917504 | false | `MissileSmall` | 54 | 2 | 120 | 1/1/1 |
| 4 | `WepCoalitionBomb` | `Wep_CoalitionBomb` | 14417920 | 3407872 | `Explosion` | 14417920 | 0 | 611669 | false | `Bomb` | 135 | 1 | 180 | 1/0/0 |
| 5 | `WepCoalitionCannon` | `Wep_CoalitionCannon` | 4456448 | 524288 | `ArmorPiercing` | 11468800 | 0 | 917504 | false | `TankShell` | 48 | 0 | 0 | 1/0/0 |
| 6 | `WepCoalitionFb` | `Wep_CoalitionFB` | 4915200 | 1441792 | `Explosion` | 17039360 | 0 | 742741 | false | `TankShell` | 63 | 0 | 0 | 1/0/0 |
| 7 | `WepCoalitionHeavyCannon` | `Wep_CoalitionHeavyCannon` | 6029312 | 655360 | `ArmorPiercing` | 12451840 | 0 | 961195 | false | `TankShell` | 53 | 0 | 0 | 1/0/0 |
| 8 | `WepCoalitionHeliMissile` | `Wep_CoalitionHeliMissile` | 3407872 | 655360 | `ArmorPiercing` | 13762560 | 0 | 786432 | false | `MissileSmall` | 36 | 4 | 90 | 1/1/1 |
| 9 | `WepCoalitionMg` | `Wep_CoalitionMG` | 1179648 | 0 | `SmallArms` | 12124160 | 0 | 2147483647 | true | `None` | 7 | 10 | 30 | 1/0/0 |
| 10 | `WepCoalitionRifle` | `Wep_CoalitionRifle` | 917504 | 0 | `SmallArms` | 9830400 | 0 | 2147483647 | true | `None` | 10 | 6 | 27 | 1/0/0 |
| 11 | `WepCoalitionSam` | `Wep_CoalitionSAM` | 4259840 | 655360 | `ArmorPiercing` | 18022400 | 0 | 830123 | false | `MissileSmall` | 45 | 0 | 0 | 1/1/1 |
| 12 | `WepCoalitionSniper` | `Wep_CoalitionSniper` | 10485760 | 0 | `Sniper` | 19660800 | 0 | 2147483647 | true | `None` | 66 | 0 | 0 | 1/0/0 |
| 13 | `WepCoalitionTomahawk` | `Wep_CoalitionTomahawk` | 11796480 | 3145728 | `Explosion` | 27525120 | 5898240 | 567979 | false | `MissileHeavy` | 126 | 0 | 0 | 1/0/0 |
| 14 | `WepInsurgentBuggyRocket` | `Wep_InsurgentBuggyRocket` | 2752512 | 1179648 | `Explosion` | 20971520 | 3932160 | 677205 | false | `MissileSmall` | 78 | 4 | 96 | 1/0/0 |
| 15 | `WepInsurgentCannon` | `Wep_InsurgentCannon` | 3538944 | 393216 | `ArmorPiercing` | 10813440 | 0 | 873813 | false | `TankShell` | 45 | 0 | 0 | 1/0/0 |
| 16 | `WepInsurgentChem` | `Wep_InsurgentChem` | 4587520 | 2752512 | `Poison` | 19005440 | 0 | 524288 | false | `TankShell` | 96 | 0 | 0 | 1/0/0 |
| 17 | `WepInsurgentHeavyCannon` | `Wep_InsurgentHeavyCannon` | 5767168 | 786432 | `ArmorPiercing` | 12124160 | 0 | 939349 | false | `TankShell` | 53 | 0 | 0 | 1/0/0 |
| 18 | `WepInsurgentMg` | `Wep_InsurgentMG` | 1114112 | 0 | `SmallArms` | 11796480 | 0 | 2147483647 | true | `None` | 6 | 12 | 30 | 1/0/0 |
| 19 | `WepInsurgentQuad` | `Wep_InsurgentQuad` | 1441792 | 393216 | `SmallArms` | 14090240 | 0 | 2147483647 | true | `None` | 6 | 0 | 0 | 1/1/1 |
| 20 | `WepInsurgentRpg` | `Wep_InsurgentRPG` | 3276800 | 524288 | `ArmorPiercing` | 12124160 | 0 | 633515 | false | `MissileSmall` | 59 | 0 | 0 | 1/1/1 |
| 21 | `WepInsurgentRifle` | `Wep_InsurgentRifle` | 720896 | 0 | `SmallArms` | 9175040 | 0 | 2147483647 | true | `None` | 8 | 6 | 24 | 1/0/0 |
| 22 | `WepInsurgentScud` | `Wep_InsurgentScud` | 12779520 | 3801088 | `Explosion` | 26214400 | 6225920 | 546133 | false | `MissileHeavy` | 132 | 0 | 0 | 1/0/0 |
| 23 | `WepInsurgentSniper` | `Wep_InsurgentSniper` | 9502720 | 0 | `Sniper` | 19005440 | 0 | 2147483647 | true | `None` | 69 | 0 | 0 | 1/0/0 |
| 24 | `WepInsurgentStinger` | `Wep_InsurgentStinger` | 3670016 | 655360 | `ArmorPiercing` | 17367040 | 0 | 830123 | false | `MissileSmall` | 44 | 0 | 0 | 1/1/1 |
| 25 | `WepInsurgentTrap` | `Wep_InsurgentTrap` | 15728640 | 3670016 | `Explosion` | 1966080 | 0 | 2147483647 | true | `None` | 150 | 0 | 0 | 1/0/0 |
| 26 | `WepSyndicateAt` | `Wep_SyndicateAT` | 3407872 | 524288 | `ArmorPiercing` | 12451840 | 0 | 655360 | false | `MissileSmall` | 57 | 0 | 0 | 1/1/1 |
| 27 | `WepSyndicateAirMissile` | `Wep_SyndicateAirMissile` | 4915200 | 1179648 | `Explosion` | 16384000 | 0 | 917504 | false | `MissileSmall` | 48 | 2 | 120 | 1/1/1 |
| 28 | `WepSyndicateArtillery` | `Wep_SyndicateArtillery` | 10485760 | 3670016 | `Explosion` | 24903680 | 5570560 | 524288 | false | `TankShell` | 114 | 0 | 0 | 1/0/0 |
| 29 | `WepSyndicateCannon` | `Wep_SyndicateCannon` | 4063232 | 524288 | `ArmorPiercing` | 11141120 | 0 | 917504 | false | `TankShell` | 47 | 0 | 0 | 1/0/0 |
| 30 | `WepSyndicateDualCannon` | `Wep_SyndicateDualCannon` | 9502720 | 1179648 | `ArmorPiercing` | 13107200 | 0 | 983040 | false | `TankShell` | 59 | 0 | 0 | 1/0/0 |
| 31 | `WepSyndicateEmp` | `Wep_SyndicateEMP` | 1638400 | 1441792 | `Laser` | 11796480 | 0 | 2147483647 | true | `None` | 54 | 0 | 0 | 1/0/0 |
| 32 | `WepSyndicateFlame` | `Wep_SyndicateFlame` | 2490368 | 1835008 | `Flame` | 7864320 | 0 | 2147483647 | true | `None` | 14 | 0 | 0 | 1/0/0 |
| 33 | `WepSyndicateGatling` | `Wep_SyndicateGatling` | 1310720 | 262144 | `Gattling` | 13762560 | 0 | 2147483647 | true | `None` | 5 | 0 | 0 | 1/1/1 |
| 34 | `WepSyndicateRifle` | `Wep_SyndicateRifle` | 786432 | 0 | `SmallArms` | 9502720 | 0 | 2147483647 | true | `None` | 9 | 6 | 26 | 1/0/0 |

#### `WeaponProfile` helper methods
- `pub fn effective_max_range(&self) -> Fixed`: `self.attack_range.saturating_sub(WEAPON_RANGE_ADJUSTMENT).max(Fixed::ZERO)`
- `pub fn effective_min_range(&self) -> Fixed`: `self.min_range.saturating_sub(WEAPON_RANGE_ADJUSTMENT).max(Fixed::ZERO)`
- `pub const fn can_target_domain(&self, target_airborne: bool, target_kind: UnitKindClass) -> bool`:
  - `!target_airborne` => `self.anti_ground`
  - `target_airborne` and `matches!(target_kind, UnitKindClass::Infantry | UnitKindClass::Hero)` => `self.anti_airborne_infantry`
  - `target_airborne` otherwise => `self.anti_airborne_vehicle`
- `pub fn is_in_range_edge_2d(&self, center_dist_2d: Fixed, shooter_radius: Fixed, target_radius: Fixed) -> bool`:
  - If `center_dist_2d < Fixed::ZERO`, return `false`.
  - `let sr = shooter_radius.max(Fixed::ZERO).to_raw();`
  - `let tr = target_radius.max(Fixed::ZERO).to_raw();`
  - `let edge_raw = (i64::from(center_dist_2d.to_raw()) - i64::from(sr) - i64::from(tr)).max(0);`
  - `i64::from(self.effective_min_range().to_raw()) <= edge_raw && edge_raw <= i64::from(self.effective_max_range().to_raw())`
- `pub fn is_position_in_range(&self, shooter_pos: FixedVec2, shooter_radius: Fixed, target_pos: FixedVec2, target_radius: Fixed) -> bool`:
  - Exact `u128` squared-distance comparison (zero `isqrt` floor bias, zero overflow/saturation):
    - `dist_sq = u128::try_from(shooter_pos.dist_sq_q32(target_pos)).unwrap_or(0)`
    - `sr = u128::try_from(shooter_radius.max(Fixed::ZERO).to_raw()).unwrap_or(0)`
    - `tr = u128::try_from(target_radius.max(Fixed::ZERO).to_raw()).unwrap_or(0)`
    - `radii = sr.saturating_add(tr)`
    - `max_eff = u128::try_from(self.effective_max_range().to_raw()).unwrap_or(0)`
    - `max_sum = max_eff.saturating_add(radii)`
    - `if dist_sq > max_sum.saturating_mul(max_sum) { return false; }`
    - `min_eff = u128::try_from(self.effective_min_range().to_raw()).unwrap_or(0)`
    - `if min_eff > 0 { let min_sum = min_eff.saturating_add(radii); if dist_sq < min_sum.saturating_mul(min_sum) { return false; } }`
    - `true`
  - Note: since `sr`, `tr`, `max_eff`, `min_eff` are all `<= i32::MAX` (`~2.15e9`), `max_sum <= 3 * i32::MAX` (`~6.44e9`), so `max_sum * max_sum <= ~4.15e19 << u128::MAX` (`~3.4e38`). Neither `max_sum` nor its square ever overflows.

### `WeaponError`

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WeaponError {
    Desynchronized,
    InvalidEntity,
    AlreadyAttached,
    EmptyWeaponSet,
    InvalidSlotState,
    InvalidSnapshot,
}
```
Implements `std::fmt::Display` (clear lowercase static messages) and `std::error::Error`.

### `WeaponSlotState`

Private fields: `weapon: WeaponKind`, `ammo_in_clip: u32`, `cooldown_ticks: u32`, `reloading: bool` (no `Serialize`/`Deserialize`).
- `pub fn new(weapon: WeaponKind) -> Self`: `ammo_in_clip = weapon.profile().clip_size`, `cooldown_ticks = 0`, `reloading = false`.
- `pub fn from_parts(weapon: WeaponKind, ammo_in_clip: u32, cooldown_ticks: u32, reloading: bool) -> Result<Self, WeaponError>`:
  - `let profile = weapon.profile();`
  - If `profile.clip_size == 0`: valid iff `ammo_in_clip == 0 && !reloading && cooldown_ticks <= profile.delay_ticks`.
  - If `profile.clip_size > 0`:
    - If `reloading`: valid iff `ammo_in_clip == 0 && profile.clip_reload_ticks > 0 && (1..=profile.clip_reload_ticks).contains(&cooldown_ticks)`.
    - If `!reloading`: valid iff `(1..=profile.clip_size).contains(&ammo_in_clip) && cooldown_ticks <= profile.delay_ticks`.
  - Otherwise return `Err(WeaponError::InvalidSlotState)`.
- `const fn` getters: `weapon(&self) -> WeaponKind`, `ammo_in_clip(&self) -> u32`, `cooldown_ticks(&self) -> u32`, `is_reloading(&self) -> bool`, `is_ready(&self) -> bool` (`self.cooldown_ticks == 0`).
- `pub fn try_fire(&mut self) -> bool`:
  - If `self.cooldown_ticks > 0`, return `false`.
  - `let profile = self.weapon.profile();`
  - If `profile.clip_size == 0`: `self.cooldown_ticks = profile.delay_ticks; self.reloading = false; return true;`
  - Decrement `self.ammo_in_clip = self.ammo_in_clip.saturating_sub(1);`
  - If `self.ammo_in_clip == 0`:
    - If `profile.clip_reload_ticks > 0`: `self.cooldown_ticks = profile.clip_reload_ticks; self.reloading = true;`
    - Else: `self.ammo_in_clip = profile.clip_size; self.cooldown_ticks = profile.delay_ticks; self.reloading = false;`
  - Else: `self.cooldown_ticks = profile.delay_ticks; self.reloading = false;`
  - Return `true`.
- `pub fn tick_cooldown(&mut self)`:
  - If `self.cooldown_ticks > 0`:
    - `self.cooldown_ticks -= 1;`
    - If `self.cooldown_ticks == 0 && self.reloading`:
      - `self.ammo_in_clip = self.weapon.profile().clip_size;`
      - `self.reloading = false;`

### `WeaponSetState`

Private field: `slots: [Option<WeaponSlotState>; WEAPON_SLOT_COUNT]`.
- `pub fn primary(weapon: WeaponKind) -> Self`: `[Some(WeaponSlotState::new(weapon)), None, None]`.
- `pub fn from_slots(slots: [Option<WeaponSlotState>; WEAPON_SLOT_COUNT]) -> Result<Self, WeaponError>`: returns `Err(WeaponError::EmptyWeaponSet)` if all 3 entries are `None`, else `Ok(Self { slots })`.
- `pub fn slot(&self, idx: WeaponSlotIndex) -> Option<&WeaponSlotState>`
- `pub fn slot_mut(&mut self, idx: WeaponSlotIndex) -> Option<&mut WeaponSlotState>`
- `pub const fn slots(&self) -> &[Option<WeaponSlotState>; WEAPON_SLOT_COUNT]`
- `pub fn is_slot_ready(&self, idx: WeaponSlotIndex) -> bool` (`self.slot(idx).is_some_and(WeaponSlotState::is_ready)`)
- `pub fn try_fire(&mut self, idx: WeaponSlotIndex) -> bool` (`self.slot_mut(idx).is_some_and(WeaponSlotState::try_fire)`)
- `pub fn tick_cooldowns(&mut self)`: ticks each `Some(slot)` in order `Primary`, `Secondary`, `Tertiary`.

### `WeaponColumns` (generation-owned, mirrors `MotionColumns` / `PhysicsColumns`)

Private `struct WeaponEntry { owner: EntityId, set: WeaponSetState }`; `pub struct WeaponColumns { slots: Vec<Option<WeaponEntry>> }` (`#[derive(Clone, Debug, Default, PartialEq, Eq)]`).
- `pub const fn new() -> Self`
- `pub fn slot_count(&self) -> usize` (`self.slots.len()`)
- `pub fn live_count(&self) -> usize` (count of `Some(_)` entries)
- `pub fn is_empty(&self) -> bool` (`self.live_count() == 0`)
- `pub fn attach(&mut self, arena: &EntityArena, id: EntityId, set: WeaponSetState) -> Result<(), WeaponError>`:
  - Reject if `self.slots.len() > arena.slot_count()` (`Desynchronized`).
  - Reject if `!arena.is_alive(id)` (`InvalidEntity`).
  - Convert `slot_idx = usize::try_from(id.slot()).map_err(|_| WeaponError::InvalidEntity)?`; reject if `slot_idx >= arena.slot_count()` (`InvalidEntity`).
  - Check **before** resizing: if `self.slots.get(slot_idx)` holds `Some(Some(existing))` with `existing.owner == id`, return `Err(WeaponError::AlreadyAttached)` (zero mutation on error).
  - Resize `self.slots` to `arena.slot_count()` with `None` if shorter.
  - Write `Some(WeaponEntry { owner: id, set })` into `self.slots.get_mut(slot_idx)` (replacing any stale different-generation entry).
- `pub fn detach(&mut self, id: EntityId) -> bool`:
  - Takes NO arena arg. If `slot_idx` exists and holds `Some(existing)` with `existing.owner == id`, set to `None` and return `true`; else `false`.
- `pub fn get(&self, arena: &EntityArena, id: EntityId) -> Option<&WeaponSetState>`:
  - Requires `arena.is_alive(id)` AND `entry.owner == id`.
- `pub fn try_fire(&mut self, arena: &EntityArena, id: EntityId, idx: WeaponSlotIndex) -> Result<bool, WeaponError>`:
  - Reject if `self.slots.len() > arena.slot_count()` (`Desynchronized`).
  - Reject if `!arena.is_alive(id)` (`InvalidEntity`).
  - Lookup `slot_idx`: if `Some(Some(entry))` with `entry.owner == id`, return `Ok(entry.set.try_fire(idx))`; else `Err(WeaponError::InvalidEntity)`.
- `pub fn tick_all_cooldowns(&mut self, arena: &EntityArena) -> Result<u32, WeaponError>`:
  - Mutation-free preflight: if `self.slots.len() != arena.slot_count()`, return `Err(WeaponError::Desynchronized)`.
  - Loop `id` in `arena.iter_alive()` (ascending slot order): if `self.slots.get_mut(slot_idx)` holds `Some(Some(entry))` with `entry.owner == id`, call `entry.set.tick_cooldowns()` and increment `processed`. Stale/mismatched-owner entries and absent slots are skipped untouched and NOT counted. Return `Ok(processed)`.
- `pub fn to_snapshot(&self, arena: &EntityArena) -> WeaponColumnsSnapshot`:
  - Maps each slot to `Option<WeaponEntitySlotSnapshot>` and pads trailing `None` up to `arena.slot_count()`.
- `pub fn from_snapshot(arena: &EntityArena, snap: &WeaponColumnsSnapshot) -> Result<Self, WeaponError>`:
  - Requires `snap.format_version == WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION`, `snap.slots.len() <= MAX_ENTITY_SLOTS`, `snap.slots.len() == arena.slot_count()`.
  - Builds `in_free: Vec<bool>` from `arena.to_snapshot().free_list`.
  - For each `(idx, slot_snap)`:
    - `None` => push `None`.
    - `Some(s)`: validate `s.owner_generation != 0 && s.owner_generation <= arena_slot.generation`; compute `is_reusable_dead = in_free.get(idx).copied().unwrap_or(false)`; reject if `s.owner_generation == arena_slot.generation && !arena_slot.alive && is_reusable_dead` (reusable dead slot, including `u32::MAX` free-list entries); strictly stale (`< current`) and retired non-free-list `u32::MAX` dead slots are accepted inert.
    - Decode each optional `WeaponSlotStateSnapshot` via `WeaponKind::from_code` + `WeaponSlotState::from_parts` (mapping errors to `InvalidSnapshot`).
    - Construct `WeaponSetState::from_slots([primary, secondary, tertiary])` (mapping `EmptyWeaponSet` to `InvalidSnapshot`).
- `pub fn write_canonical(&self, arena: &EntityArena, w: &mut CanonicalWriter)`:
  - `slot_len = self.slots.len().max(arena.slot_count())`; write `u32` `slot_len`.
  - For each `idx in 0..slot_len`:
    - `None` => `w.write_bool(false)` (1 byte).
    - `Some(entry)` => `w.write_bool(true)`, `w.write_u32(entry.owner.generation())`, then for each of `Primary`, `Secondary`, `Tertiary`:
      - `None` => `w.write_bool(false)` (1 byte).
      - `Some(slot)` => `w.write_bool(true)`, `w.write_u8(slot.weapon.code())`, `w.write_u32(slot.ammo_in_clip)`, `w.write_u32(slot.cooldown_ticks)`, `w.write_bool(slot.reloading)` (11 bytes).
  - Present record size for Primary-only (`[Some, None, None]`): `1 + 4 + 11 + 1 + 1 = 18` bytes. Present record size for 3 populated slots: `1 + 4 + 33 = 38` bytes.

### Snapshot DTOs

```rust
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeaponSlotStateSnapshot {
    pub weapon_code: u8,
    pub ammo_in_clip: u32,
    pub cooldown_ticks: u32,
    pub reloading: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeaponEntitySlotSnapshot {
    pub owner_generation: u32,
    pub primary: Option<WeaponSlotStateSnapshot>,
    pub secondary: Option<WeaponSlotStateSnapshot>,
    pub tertiary: Option<WeaponSlotStateSnapshot>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaponColumnsSnapshot {
    pub format_version: u32,
    pub slots: Vec<Option<WeaponEntitySlotSnapshot>>,
}
```
Root `WeaponColumnsSnapshot` has **NO** `deny_unknown_fields` (Rule 16); nested DTOs carry `#[serde(deny_unknown_fields)]`.

---

## 2. `crates/lc-sim/src/world.rs` edits

1. Bump `pub const SNAPSHOT_FORMAT_VERSION: u32 = 7;`.
2. Import `WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION`, `WeaponColumns`, `WeaponColumnsSnapshot`, `WeaponSetState`.
3. Add `pub weapons: WeaponColumnsSnapshot` to `WorldSnapshot` immediately after `physics` and before `partition`.
4. Add private `weapons: WeaponColumns` field to `World` immediately after `physics` and before `partition`. Initialize `WeaponColumns::new()` in `World::new`.
5. Add read-only getters:
   - `pub fn entity_weapons(&self, id: EntityId) -> Option<&WeaponSetState> { self.weapons.get(&self.entities, id) }`
   - `pub fn weapons(&self) -> &WeaponColumns { &self.weapons }`
6. In `step_tick`, after phase-6 `self.physics.advance_all(...)` and before `self.rng.next_u64()`:
   ```rust
   // Phase 8 (Weapons): tick active weapon slot cooldowns and clip reloads.
   let _ = self.weapons.tick_all_cooldowns(&self.entities);
   ```
7. In `to_snapshot`: `weapons: self.weapons.to_snapshot(&self.entities),`.
8. In `from_snapshot`: validate `let weapons = WeaponColumns::from_snapshot(&entities, &snap.weapons).map_err(|_| SnapshotError("invalid weapon columns snapshot"))?;` immediately after `physics` and before `partition`.
9. In `hash_state`: write `self.weapons.write_canonical(&self.entities, &mut w);` immediately after `self.physics.write_canonical(&self.entities, &mut w);` and before `self.partition.write_canonical(&mut w);`.

---

## 3. `crates/lc-sim/src/lib.rs` edits

Add `mod weapon;` and re-export:
`ProjectileKind`, `WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION`, `WEAPON_PROFILES`, `WEAPON_PROFILE_COUNT`, `WEAPON_RANGE_ADJUSTMENT`, `WEAPON_RANGE_ADJUSTMENT_RAW`, `WEAPON_SLOT_COUNT`, `WeaponColumns`, `WeaponColumnsSnapshot`, `WeaponEntitySlotSnapshot`, `WeaponError`, `WeaponKind`, `WeaponProfile`, `WeaponSetState`, `WeaponSlotIndex`, `WeaponSlotState`, `WeaponSlotStateSnapshot`.

---

## 4. Compatibility edits to existing integration tests

- Update `SNAPSHOT_FORMAT_VERSION` assertion `6 -> 7` in `p2a`, `p2b` (lines 129 and 130), `p2c`, `p2e`, `p2f`, `p2g`.
- Populate aligned `snap.weapons = WeaponColumnsSnapshot { format_version: WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION, slots: vec![None; arena.slot_count()] }` in helper functions and manual 1-slot setups (including all three manual setups `snap`, `stale_snap`, `positive_snap` in `p2f_motion_integration.rs`, `stale_world` in `p2e_motion_state.rs`, and `stale_world` in `p2g_physics.rs`).
- Insert empty weapons canonical bytes `[0, 0, 0, 0]` (0 slots) or `[1, 0, 0, 0, 0]` (1 absent slot) immediately after physics bytes in manual canonical hash tests (including both `expected` `246 -> 251` and `expected_empty` `122 -> 126` in `p2g_physics.rs`).

---

## 5. Exact canonical world byte lengths (`SNAPSHOT_FORMAT_VERSION == 7`)

| World fixture | Prior (v6) | New (v7) | Delta |
|---|---:|---:|---|
| Empty world (`World::new(42, 2, 100)`) | 122 | **126** | +4 (`[0,0,0,0]`) |
| `p2b` one-entity all-None | 209 | **214** | +5 (`[1,0,0,0,0]`) |
| `p2c` manual 0-entity | 156 | **160** | +4 (`[0,0,0,0]`) |
| `p2e` one-entity motion-present | 230 | **235** | +5 (`[1,0,0,0,0]`) |
| `p2g` one-entity physics-present | 246 | **251** | +5 (`[1,0,0,0,0]`) |
| `p2h` one-entity weapons-present (Primary-only, motion-None, physics-None) | — | **231** | `214 - 1 + 18` |

---

## 6. `docs/godot-port/SIM_INVARIANTS.tsv` edits

Append 4 new rows (11 tab-separated columns, status `landed-phase2`):
- `SI-P2H-01`: `WeaponColumns` / `slots[i] (owner + presence + weapon codes)` / `attach`/`detach`/stale preservation/snapshot padding/canonical layout (18B primary-only, 38B full 3-slot) / `Y`/`Y`
- `SI-P2H-02`: `WeaponColumns` / `slots[i].set[s].ammo_in_clip` / `try_fire` decrement & `tick_cooldown` reload refill; clip validation invariants / `Y`/`Y`
- `SI-P2H-03`: `WeaponColumns` / `slots[i].set[s].cooldown_ticks + reloading` / `try_fire` delay/reload transition & phase-8 `tick_all_cooldowns` decrement / `Y`/`Y`
- `SI-P2H-04`: `World` / `weapons` / phase-8 `self.weapons.tick_all_cooldowns(&self.entities)` after phase 6 before RNG draw; `SNAPSHOT_FORMAT_VERSION == 7`; canonical order `entities -> components -> motions -> physics -> weapons -> partition -> path_grid -> pathfinder -> scalar fields`; byte lengths `126/214/160/235/251/231` / `Y`/`Y`

Update ordering/size/version/phase text cells ONLY (preserve prior `test_ids`) on `SI-P2B-01`, `SI-P2B-05`, `SI-P2B-07`, `SI-P2B-08`, `SI-P2C-09`, `SI-P2E-01`, `SI-P2E-04`, `SI-P2G-01`, and `SI-P2G-04` to reflect `weapons` between `physics` and `partition`, `SNAPSHOT_FORMAT_VERSION == 7`, updated byte lengths (`126/214/160/235/251`), and phase-8 `tick_all_cooldowns` running after phase 6 and before the RNG draw. (For `SI-P2B-07`/`SI-P2B-08` col 9, preserve or annotate historical v3 origin while noting current v7.)

---

## 7. Required tests (exact names; 10 new Rust tests: `156 -> 166`)

### Unit tests in `crates/lc-sim/src/weapon.rs` (6)
1. `weapon_catalog_codes_names_and_key_stats_exact` — all 35 codes round-trip, unique names matching exact raw table, `hitscan == projectile.is_none()`, counts (14 hitscan, 9 TankShell, 9 MissileSmall, 2 MissileHeavy, 1 Bomb, 10 anti-air, 4 min_range > 0, 10 clip_size > 0, 35 anti_ground).
2. `weapon_profile_range_and_domain_helpers_exact` — `effective_max_range`/`effective_min_range` (`-2.5` clamped at `0`, including `0`-range crash weapons), `can_target_domain` (ground vs airborne infantry/hero vs airborne vehicle), `is_in_range_edge_2d` (min boundary `<` rejects / `==` accepts, max boundary `==` accepts / `+1` rejects, negative distance rejected, negative radii clamped), `is_position_in_range` (exact `u128` squared distance without `isqrt` floor bias, large distance near `i32::MAX` bounds with no overflow).
3. `weapon_slot_state_fire_reload_and_validation` — non-clip (`WepCoalitionCannon`), multi-shot clip (`WepCoalitionRifle` 6/10/27), single-shot clip (`WepCoalitionBomb` 1/135/180), `from_parts` rejection matrix (non-clip ammo/reload/cooldown, clip ammo 0 not reloading, reloading ammo != 0, reloading cooldown 0 or > reload, non-reloading cooldown > delay) with valid counter-cases.
4. `weapon_set_state_primary_multi_slot_and_empty_error` — `EmptyWeaponSet` rejected, `primary` creates `[Some, None, None]`, multi-slot independent fire/cooldown ticks across `Primary`/`Secondary`/`Tertiary`.
5. `weapon_columns_attach_detach_fire_tick_and_stale_ownership` — attach/detach/get/try_fire, `AlreadyAttached` rejection, stale different-generation entry preserved inert on `tick_all_cooldowns` and replaced on new `attach`, mutation-free preflight `Desynchronized` when `slots.len() != arena.slot_count()`.
6. `weapon_columns_snapshot_canonical_bytes_and_corruption` — exact canonical bytes (absent 1B, primary-only 18B, 3-slot 38B), padded `to_snapshot(&arena)`/`write_canonical(&arena)` parity when arena grew, root unknown JSON field accepted, nested unknown JSON fields rejected on **both** `WeaponEntitySlotSnapshot` (`/slots/0`) and `WeaponSlotStateSnapshot` (`/slots/0/primary`), corruption matrix (`format_version`, slot len mismatch, `owner_generation == 0`, `> current`, reusable dead free-list slot including `u32::MAX` free-list, retired non-free-list `u32::MAX` dead slot accepted inert, invalid weapon code, empty weapon set, invalid slot state).

### Integration tests in `crates/lc-sim/tests/p2h_weapons.rs` (4)
1. `p2h_world_snapshot_and_hash_cover_weapons` — round-trip JSON + struct snapshot with Primary-only and multi-slot weapons, hash sensitivity to `weapon_code`, `ammo_in_clip`, `cooldown_ticks`, `reloading`, `owner_generation`, and slot presence.
2. `p2h_world_hash_matches_manual_canonical_bytes_with_weapons` — hand-assembled exact 231-byte canonical world buffer (one entity, motion-None, physics-None, `WepCoalitionRifle` in Primary with `ammo=5`, `cooldown=7`, `reloading=false`) compared directly against `xxhash64(0x4C43_2026_0001_0001, &expected)` and `world.hash_state()`.
3. `p2h_world_snapshot_validation_rejects_weapon_inconsistency` — rejects wrong `weapons.format_version`, wrong slot count, invalid weapon code, empty weapon set, `owner_generation == 0`, future `owner_generation`, reusable dead free-list entry, invalid clip/reload state, and nested unknown JSON fields on **both** `/weapons/slots/0` (`WeaponEntitySlotSnapshot`) and `/weapons/slots/0/primary` (`WeaponSlotStateSnapshot`); accepts `/weapons` root unknown JSON field and stale lower-generation entry.
4. `p2h_world_step_tick_phase_eight_cooldowns_reload_and_continuation` — multi-entity world (active clip weapon mid-reload, active non-clip weapon cooling down, stale mismatched-owner entry on LIFO-reused slot, dead slot stale entry) stepped across ticks verifying exact cooldown decrement, reload refill on tick 0, stale entries untouched, RNG parity, and mid-run snapshot/JSON continuation matching uninterrupted run.

---

## 8. Machine gate expectations

- `cargo fmt --all -- --check` clean
- `cargo clippy --workspace --all-targets -- -D warnings` clean
- `py -3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json` OK
- `cargo test -p lc-sim` and `cargo test --release -p lc-sim` pass (`lc-sim` total **105 passed, 0 failed, 0 ignored**)
- `cargo test --workspace` passes (workspace total **166 passed, 0 failed, 0 ignored**)
- `py -3 -m unittest tools.asset_gen.tests.godot_port.test_spec_freeze -v` pass
- Full `py -3 scripts/ci_phase0.py` pass before final commit
