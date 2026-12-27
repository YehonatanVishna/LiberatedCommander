# Spec Card `INC-C3` — `lc-sim` Armor Matrix & Damage/Health Resolution Slice (Canary 3)

## Scope & allowed files (STRICT — touch no other files)
1. `crates/lc-sim/src/combat.rs` (new — all types, pure resolution functions, `DamageableState`, unit tests in `#[cfg(test)] mod tests`).
2. `crates/lc-sim/src/lib.rs` (EDIT ADDITIVELY ONLY: add `mod combat;` and `pub use combat::{...};` re-exporting all public types/functions listed below — keep every existing line untouched).
3. `crates/lc-sim/tests/c3_damage_golden.rs` (new integration test using crate-root imports from `lc_sim` and `include_str!("../../../docs/godot-port/oracles/inc_c3_damage_vectors.txt")`).
4. `docs/godot-port/SIM_INVARIANTS.tsv` (APPEND 9 new rows `SI-C3-01`..`SI-C3-09` at end — never edit existing lines; pure LF line endings, trailing `\n`, exact 11 tab-separated columns per row).

## NEVER-EDIT
- Hash-locked oracles: `tools/asset_gen/godot_port/gen_c3_oracles.py`, `docs/godot-port/oracles/inc_c3_damage_vectors.txt`, `docs/godot-port/oracles/inc_c3_meta.json` (and C1/C2 locked files, `docs/godot-port/LOCKED_ORACLES.json`). `review_guard` verifies SHA-256 locks.
- `crates/lc-sim/src/world.rs`, `crates/lc-sim/Cargo.toml`, `crates/lc-math/**` (reuse `Fixed`, `CanonicalWriter`, `xxhash64` — no new dependencies!). `serde` is already a dependency of `lc-sim` and `serde_json` is already in `[dev-dependencies]` — use them as specified below.

## Hard rules (machine gates enforce!)
- **Do NOT run `cargo` or `git`.** Orchestrator runs all builds/tests serially after you finish.
- Non-test code in `lc-sim`: zero floats (`f32`/`f64` types or float literals), zero `HashMap`/`HashSet` (use arrays/fixed indices — this slice needs NO maps!), zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`/`Instant`/`SystemTime`/wall clock, zero `.unwrap()`/`.expect(`, zero `std::fs` (Clippy `disallowed_methods` forbids `std::fs` **in tests too** — use `include_str!` for the golden vector file!).
- Clippy `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]` in `lc-sim/src/lib.rs` — avoid `.unwrap()`/`.expect()` in unit and integration tests too (use `Result<(), String>` test functions with `.map_err(|e| format!("{e}"))?` or `match`; for `Option` use `.ok_or_else(|| "msg".to_string())?`). Avoid array `.get(i).unwrap()` — use `.get(i).ok_or_else(...)?` or fixed-size arrays indexed by enum `.index()` where index is provably `< array.len()`. Note `review_guard` scans `src` non-test tokens for ident `unwrap`/`expect` followed by `(` — never write those tokens in non-test `src` code (doc comments are fine, string literals not needed).
- Rust operator precedence: `+`/`-` bind tighter than `<<`/`>>` — always parenthesize shifts. Avoid `dead_code` warnings (all private helpers must be used or be `pub` re-exported from crate root).

## Verified C++ & spec references (clean-room citations)
- `GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Armor.cpp:83-101` (`parseArmorCoefficients`): `Default` token sets all damage coefficients to `pct` at point parsed; specific tokens set single coefficient. Verified all 10 `Armor.ini` blocks emit `DEFAULT` first (once). Also `ArmorDefault` has ONLY `DEFAULT = 1` (`DEFAULT` resolves to 100% for all 8 specific types).
- `Armor.cpp:67-80` (`adjustDamage`): multiplies damage by coefficient and clamps negative result to `0`.
- `ActiveBody.cpp:304-310` (`getDamageAmountForSpecific`): `DAMAGE_SNIPER` (`SNIPER`) against a `KINDOF_STRUCTURE` with `OBJECT_STATUS_UNDER_CONSTRUCTION` returns `0.0f` **before** armor/multiplier evaluation.
- `ActiveBody.cpp:104-127` (`calcDamageState`) + `SPEC_FREEZE.md` §12: `UnitDamagedThreshold = 0.5` (strict `>`), `UnitReallyDamagedThreshold = 0.1` (strict `>`), `0` floor → `BODY_PRISTINE` (`ratio > 0.5`), `BODY_DAMAGED` (`0.1 < ratio <= 0.5`), `BODY_REALLYDAMAGED` (`0 < ratio <= 0.1`), `BODY_RUBBLE` (`ratio <= 0`).
- `ActiveBody.cpp:359-362` (`attemptDamage`): already-dead (`isEffectivelyDead`) objects take NO further damage (`m_actualDamageDealt = 0`, immediate return — no second kill/death event).
- `ActiveBody.cpp:520-545` (`attemptDamage`): damage applied only if `amount > 0` (`0` damage after armor/modifiers causes NO `internalChangeHealth` and NO `onDamage` callback).
- `ActiveBody.cpp:1221-1261` (`internalChangeHealth`): `m_prevHealth = m_currentHealth`, `m_currentHealth` clamped to `[0, m_maxHealth]` (**never negative — no HP underflow**), `damage_state` recalculated via `calcDamageState`, `effectively_dead` set to `m_currentHealth <= 0`. `m_actualDamageClipped = m_prevHealth - m_currentHealth` (`:571`).
- `ActiveBody.cpp:616-625`: `onDamage` callbacks run only when `m_currentHealth < m_prevHealth`.
- Upgrade & veterancy parameters (single-source `UPGRADE_EFFECTS` + `PORT_DEFINED['unit_veterancy']` exported into `RULES` oracle line):
  - HAZMAT (`Upgrade_AmericaChemicalSuits`, `PLAN.md:101`): targets `kind == "infantry"` (`UnitKindClass::Infantry`); `POISON` armor coefficient overridden to `0` (replaces `1.3`), `FLAME` post-armor `damage_mult = 0.5`.
  - Composite Plating (`Upgrade_CoalitionComposite`, `PLAN.md:102`): targets `kind == "vehicle"` (`UnitKindClass::Vehicle`, NOT dozer or structure); `damage_taken_mult = 0.8` after armor/resist.
  - Ammo type bonus (`Upgrade_SyndicateDUAmmo` & `Upgrade_InsurgentAPAmmo`, both identical `damage_types = ["ARMOR_PIERCING"]`, `damage_mult = 1.25` `PLAN.md:106,108`): attacker multiplier on `ARMOR_PIERCING`.
  - Unit veterancy (`PORT_DEFINED['unit_veterancy']`): `weapon_damage_mult_by_level = [1.0, 1.1, 1.2, 1.3]` (level index `0..=3`; higher `u8` input levels clamp to `3`).
  - Squad Cohesion / Iron Resolve (`Upgrade_Nationalism` `1.2` → `Upgrade_Fanaticism` `1.35`, `PLAN.md:104-105`): **non-compounding upgrade** — Iron Resolve upgrades Squad Discipline from `+20%` to `+35%` (strongest active cohesion multiplier wins via `max`, never `1.2 * 1.35 = 1.62`).
  - **Quantization rule (critical for bit parity):** armor coefficients and all multipliers are `Fixed` Q16.16 values converted ONCE from Decimal multiplier strings with half-away-from-zero rounding (already done for you in locked `ARMOR` and `RULES` oracle integer columns — tests build `Fixed::from_raw` from those integers!). Each pipeline multiplication is a single `Fixed` `*` `Fixed` (`fixed.rs` `Mul` half-away-from-zero Q16.16 saturating). Never keep unrounded fractional intermediates across steps!

## Exact public types, enums, and signatures (crate root `lc_sim` re-exports ALL of these)

### Constants
- `pub const COMBAT_SNAPSHOT_FORMAT_VERSION: u32 = 1;`
- `pub const COMBAT_STATE_HASH_SEED: u64 = 0x0000_0000_C351_7E01;`
- `pub const CANONICAL_HP_STATES: ...` — no extra unneeded consts (avoid dead_code warnings).

### `DamageType` (`#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]` — note: deriving `Hash` on enum is fine, `HashMap` type is NOT used! Simpler omit `Hash` derive and derive `Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize`)
- `#[repr(u8)] pub enum DamageType { ArmorPiercing = 0, Explosion = 1, Flame = 2, Gattling = 3, Laser = 4, Poison = 5, SmallArms = 6, Sniper = 7 }`
- `pub const ALL: [DamageType; 8]` (associated const on `DamageType`: `[Self::ArmorPiercing, Self::Explosion, Self::Flame, Self::Gattling, Self::Laser, Self::Poison, Self::SmallArms, Self::Sniper]`).
- `pub const fn index(self) -> usize` (`self as usize`), `pub const fn as_str(self) -> &'static str` (exact SAGE strings `"ARMOR_PIERCING"`, `"EXPLOSION"`, `"FLAME"`, `"GATTLING"`, `"LASER"`, `"POISON"`, `"SMALL_ARMS"`, `"SNIPER"`), `pub fn from_name(name: &str) -> Option<Self>` (exact match on those 8 strings; also accept `"DEFAULT"`? NO — `from_name` returns `Some` only for the 8 specific types, `None` for `"DEFAULT"`/unknown — specify this clearly so tests pass!).

### `ArmorId` (`#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]`, `#[repr(u8)]`)
- Variants in exact discriminant order `0..=9`:
  `ArmorDefault = 0, ArmorCommandCenter = 1, ArmorStructure = 2, ArmorInfantry = 3, ArmorHero = 4, ArmorDozer = 5, ArmorVehicleLight = 6, ArmorVehicleMedium = 7, ArmorVehicleHeavy = 8, ArmorAircraft = 9`
- `pub const ALL: [ArmorId; 10]` (in that exact order), `pub const fn index(self) -> usize`, `pub const fn as_str(self) -> &'static str` (exact strings matching variant names, e.g. `"ArmorDefault"`, `"ArmorAircraft"`), `pub fn from_index(raw: u8) -> Option<Self>` (`0..=9` → Some, else `None`).

### `UnitKindClass` (`#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]`, `#[repr(u8)]`)
- Variants in exact discriminant order `0..=7`:
  `Infantry = 0, Vehicle = 1, Dozer = 2, Aircraft = 3, Heli = 4, Hero = 5, Structure = 6, Other = 7`
- `pub const ALL: [UnitKindClass; 8]`, `pub const fn index(self) -> usize`, `pub const fn as_str(self) -> &'static str` (lowercase strings `"infantry"`, `"vehicle"`, `"dozer"`, `"aircraft"`, `"heli"`, `"hero"`, `"structure"`, `"other"` matching `UPGRADE_EFFECTS` `kind` strings), `pub fn from_index(raw: u8) -> Option<Self>` (`0..=7` → Some else `None`).

### `BodyDamageState` (`#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]`, `#[repr(u8)]`)
- Variants: `Pristine = 0, Damaged = 1, ReallyDamaged = 2, Rubble = 3`
- `pub const fn index(self) -> usize`, `pub const fn as_str(self) -> &'static str` returning exact C++ `BodyDamageType` names `"BODY_PRISTINE"`, `"BODY_DAMAGED"`, `"BODY_REALLYDAMAGED"`, `"BODY_RUBBLE"`.
- `pub fn calc_damage_state(hp: Fixed, max_hp: Fixed) -> BodyDamageState` (free function re-exported at crate root): exact integer cross-multiplication on `i64` raws — if `hp_raw <= 0 || max_hp_raw <= 0` return `Rubble`; else if `2 * hp_r > max_r` return `Pristine`; else if `10 * hp_r > max_r` return `Damaged`; else return `ReallyDamaged`. (`i64::from(hp.to_raw())` — no overflow, no division, no floats!)

### `ArmorProfile` & `ArmorTable`
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct ArmorProfile { mults: [Fixed; 8] }` (private field `mults` indexed by `DamageType::index()` — always length 8 so indexing by `dt.index()` is in-bounds; or use `.get` with fallback — direct `[dt.index()]` on `[Fixed; 8]` with `dt.index() <= 7` is provably in-bounds and panic-free).
- `impl ArmorProfile`:
  - `pub fn from_default_and_overrides(default_mult: Fixed, overrides: &[(DamageType, Fixed)]) -> Self` — initialize all 8 entries to `default_mult` then for each `(dt, val)` in `overrides` in slice order set `mults[dt.index()] = val` (`let mut m = default_mult;` clamp each stored mult to `>= Fixed::ZERO` via `.max(Fixed::ZERO)` — test negative override clamps to `Fixed::ZERO`). Implements `Armor.cpp:83-101` DEFAULT-then-specific semantics exactly.
  - `pub fn from_resolved(multiples: [Fixed; 8]) -> Self` — direct construction from resolved `[dt0..dt7]` array (clamping negative entries to `Fixed::ZERO`).
  - `pub const fn multiplier(&self, dt: DamageType) -> Fixed` (`self.mults[dt.index()]`).
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct ArmorTable { rows: [ArmorProfile; 10] }` (private field).
  - `pub fn new(rows: [ArmorProfile; 10]) -> Self` (indexed by `ArmorId::index()` — or takes `[ArmorProfile; 10]` in `ArmorId::ALL` order `0..=9`; document clearly: index in array IS `ArmorId` discriminant `0..=9`, tests build array ordered by `armor_idx` from `ARMOR` oracle lines! Check array order in golden test: oracle `ARMOR` lines have `armor_idx` 0..9 matching `ArmorId` discriminants — sort/map into `[Option<ArmorProfile>; 10]` or `[ArmorProfile; 10]` filled by `armor_idx` — `core::array::from_fn` or collect into fixed array safely).
  - `pub fn get(&self, id: ArmorId) -> &ArmorProfile` (`&self.rows[id.index()]` — `id.index()` in `0..=9` always valid).

### `DamageRules` (`#[derive(Copy, Clone, Debug, PartialEq, Eq)]` — plain struct with all `pub` fields)
```rust
pub struct DamageRules {
    pub hazmat_target_kind: UnitKindClass,          // UnitKindClass::Infantry
    pub hazmat_poison_armor_override: Fixed,        // RULES[0]
    pub hazmat_flame_mult: Fixed,                   // RULES[1]
    pub composite_target_kind: UnitKindClass,       // UnitKindClass::Vehicle
    pub composite_taken_mult: Fixed,                // RULES[2]
    pub type_bonus_damage_type: DamageType,         // DamageType::ArmorPiercing
    pub type_bonus_mult: Fixed,                     // RULES[3]
    pub veterancy_mults: [Fixed; 4],                // [RULES[4], RULES[5], RULES[6], RULES[7]]
    pub cohesion_squad_mult: Fixed,                 // RULES[8]
    pub cohesion_iron_mult: Fixed,                  // RULES[9]
}
```
(All `Fixed` fields are public so callers populate them from exported `.data` config — production code hardcodes NO balance numbers!)

### `DamageInput` (`#[derive(Copy, Clone, Debug, PartialEq, Eq)]` — all `pub` fields)
Fields in exact order (matches `HIT` column order below!):
```rust
pub struct DamageInput {
    pub damage_type: DamageType,
    pub base_damage: Fixed,
    pub target_kind: UnitKindClass,
    pub target_under_construction: bool,
    pub veterancy_level: u8,
    pub target_has_hazmat: bool,
    pub target_has_composite: bool,
    pub attacker_has_type_bonus: bool,
    pub cohesion_squad_active: bool,
    pub cohesion_iron_active: bool,
}
```

### `DamageOutcome` (`#[derive(Copy, Clone, Debug, PartialEq, Eq)]` — all `pub` fields, exact order matching first 10 `EXPECT` ints)
```rust
pub struct DamageOutcome {
    pub final_amount: Fixed,          // EXPECT[0] — final post-all-multiplier damage amount (>= Fixed::ZERO)
    pub hp_before: Fixed,             // EXPECT[1]
    pub hp_after: Fixed,              // EXPECT[2]
    pub hp_lost: Fixed,               // EXPECT[3] — actual clipped HP lost (hp_before - hp_after, >= 0)
    pub old_state: BodyDamageState,   // EXPECT[4] (as u8 code 0..3)
    pub new_state: BodyDamageState,   // EXPECT[5]
    pub effectively_dead: bool,       // EXPECT[6] (u8 0/1 in file)
    pub died: bool,                   // EXPECT[7] — true ONLY on living -> dead transition this call
    pub damage_callback: bool,        // EXPECT[8] — true iff hp_after < hp_before (ActiveBody onDamage gate)
    pub state_changed: bool,          // EXPECT[9] — old_state != new_state
}
```

### Pure `resolve_damage` function
`pub fn resolve_damage(input: &DamageInput, armor: &ArmorProfile, rules: &DamageRules) -> Fixed` (returns final `Fixed` damage amount `>= Fixed::ZERO`; unit tests also test it directly). Exact step order (mirrors `model_resolve_damage` in `gen_c3_oracles.py` 1:1):
1. **Sniper guard first:** if `input.damage_type == DamageType::Sniper && input.target_kind == UnitKindClass::Structure && input.target_under_construction` → return `Fixed::ZERO` immediately.
2. `let mut coeff = armor.multiplier(input.damage_type);` if `input.target_has_hazmat && input.target_kind == rules.hazmat_target_kind && input.damage_type == DamageType::Poison` → `coeff = rules.hazmat_poison_armor_override`. Clamp `coeff = coeff.max(Fixed::ZERO)`.
3. `let mut amt = input.base_damage.max(Fixed::ZERO) * coeff;` clamp `.max(Fixed::ZERO)`.
4. Defender post-armor in order:
   - if `input.target_has_hazmat && input.target_kind == rules.hazmat_target_kind && input.damage_type == DamageType::Flame` → `amt = (amt * rules.hazmat_flame_mult).max(Fixed::ZERO)`.
   - if `input.target_has_composite && input.target_kind == rules.composite_target_kind` → `amt = (amt * rules.composite_taken_mult).max(Fixed::ZERO)`.
5. Attacker multipliers in order:
   - if `input.attacker_has_type_bonus && input.damage_type == rules.type_bonus_damage_type` → `amt = (amt * rules.type_bonus_mult).max(Fixed::ZERO)`.
   - `let lvl = usize::from(input.veterancy_level.min(3));` → `amt = (amt * rules.veterancy_mults[lvl]).max(Fixed::ZERO)` (`veterancy_mults` is `[Fixed; 4]` so `lvl` in `0..=3` is always in-bounds!).
   - Non-compounding strongest cohesion: `let cand_squad = if input.cohesion_squad_active { rules.cohesion_squad_mult } else { Fixed::ONE }; let cand_iron = if input.cohesion_iron_active { rules.cohesion_iron_mult } else { Fixed::ONE }; let cohesion = cand_squad.max(cand_iron);` → `amt = (amt * cohesion).max(Fixed::ZERO)`.
6. Return `amt.max(Fixed::ZERO)`.

### `DamageableState`, `DamageableSnapshot`, `CombatError`
- `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum CombatError { InvalidHealth, InvalidSnapshot }` — implement `std::fmt::Display` and `std::error::Error` (mirror `SnapshotError` pattern in `world.rs` lines 62–70 — match on `self` returning `&'static str` messages without allocation).
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct DamageableState` (**NO serde derives on `DamageableState`** — `Fixed` does not derive `Serialize`/`Deserialize`, so serde derives live ONLY on `DamageableSnapshot` with primitive integer HP fields, matching `world.rs` `World` vs `WorldSnapshot` pattern!) with **private** fields:
  `current_hp: Fixed, prev_hp: Fixed, max_hp: Fixed, armor_id: ArmorId, damage_state: BodyDamageState, effectively_dead: bool, last_damage_tick: u64, damage_callback_count: u64, death_event_count: u64`.
- Public getters returning copies: `current_hp() -> Fixed`, `prev_hp() -> Fixed`, `max_hp() -> Fixed`, `armor_id() -> ArmorId`, `damage_state() -> BodyDamageState`, `is_effectively_dead() -> bool`, `last_damage_tick() -> u64`, `damage_callback_count() -> u64`, `death_event_count() -> u64`.
- `pub fn new(max_hp: Fixed, initial_hp: Fixed, armor_id: ArmorId) -> Result<Self, CombatError>`:
  - Require `max_hp.to_raw() > 0` else `Err(CombatError::InvalidHealth)`.
  - Clamp `initial_hp` raw to `0..=max_hp.to_raw()` (`let init_raw = initial_hp.to_raw().clamp(0, max_hp.to_raw());` — `i32::clamp` stable and const-safe).
  - `current_hp = Fixed::from_raw(init_raw)`, `prev_hp = current_hp`, `damage_state = calc_damage_state(current_hp, max_hp)`, `effectively_dead = current_hp.to_raw() <= 0`, `last_damage_tick = 0`, `damage_callback_count = 0`, `death_event_count = 0` (even if constructed at `initial_hp == 0`, `death_event_count` starts `0` — it counts killing blows inflicted via `apply_damage`).
- `pub fn apply_damage(&mut self, input: &DamageInput, armor_table: &ArmorTable, rules: &DamageRules, tick: u64) -> DamageOutcome` — exact behavior:
  - `let old_state = self.damage_state; let was_dead = self.effectively_dead || self.current_hp.to_raw() <= 0;`
  - If `was_dead`: **mutate NOTHING on `self`**; return `DamageOutcome` with `final_amount = Fixed::ZERO, hp_before = self.current_hp, hp_after = self.current_hp, hp_lost = Fixed::ZERO, old_state, new_state: self.damage_state, effectively_dead: self.effectively_dead, died: false, damage_callback: false, state_changed: false`.
  - Else (`!was_dead`): compute `let final_amount = resolve_damage(input, armor_table.get(self.armor_id), rules);` and `let hp_before = self.current_hp;`.
    - If `final_amount.to_raw() <= 0` (zero damage / immunity): **mutate NOTHING on `self`** (`prev_hp`, `last_damage_tick`, counters all untouched!); return `DamageOutcome { final_amount: Fixed::ZERO, hp_before, hp_after: hp_before, hp_lost: Fixed::ZERO, old_state, new_state: old_state, effectively_dead: self.effectively_dead, died: false, damage_callback: false, state_changed: false }` (`final_amount` is already `Fixed::ZERO` here — return `final_amount` variable directly).
    - Else (`final_amount > 0`): compute `let next_raw = (i64::from(hp_before.to_raw()) - i64::from(final_amount.to_raw())).clamp(0, i64::from(self.max_hp.to_raw())) as i32; let hp_after = Fixed::from_raw(next_raw);` (`next_raw` in `0..=max_hp_raw` and `max_hp_raw <= i32::MAX` so `as i32` exact). Compute `let new_state = calc_damage_state(hp_after, self.max_hp); let eff_dead = hp_after.to_raw() <= 0; let hp_lost = hp_before - hp_after; let damage_callback = hp_after.to_raw() < hp_before.to_raw(); let died = !was_dead && eff_dead; let state_changed = new_state != old_state;` then write fields on `self`:
      `self.prev_hp = hp_before; self.current_hp = hp_after; self.damage_state = new_state; self.effectively_dead = eff_dead; self.last_damage_tick = tick; self.damage_callback_count = self.damage_callback_count.saturating_add(1); if died { self.death_event_count = self.death_event_count.saturating_add(1); }`
      Return `DamageOutcome { final_amount, hp_before, hp_after, hp_lost, old_state, new_state, effectively_dead: eff_dead, died, damage_callback, state_changed }`.
- `#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)] pub struct DamageableSnapshot` with **public** fields (`pub format_version: u32` + 9 fields corresponding 1:1 to `DamageableState`, where the three HP fields are stored as **raw Q16.16 `i32` integers** so serde works without `Fixed` serde impls):
  `pub current_hp: i32, pub prev_hp: i32, pub max_hp: i32, pub armor_id: ArmorId, pub damage_state: BodyDamageState, pub effectively_dead: bool, pub last_damage_tick: u64, pub damage_callback_count: u64, pub death_event_count: u64`
- `pub fn to_snapshot(&self) -> DamageableSnapshot` — `format_version: COMBAT_SNAPSHOT_FORMAT_VERSION`, `current_hp: self.current_hp.to_raw()`, `prev_hp: self.prev_hp.to_raw()`, `max_hp: self.max_hp.to_raw()`, and copies of the remaining 6 fields.
- `pub fn from_snapshot(snap: &DamageableSnapshot) -> Result<Self, CombatError>` — validate (returning `Err(CombatError::InvalidSnapshot)` on any failure):
  - `snap.format_version == COMBAT_SNAPSHOT_FORMAT_VERSION`
  - `snap.max_hp > 0` (raw `i32` field — direct integer comparison, `.to_raw()` is NOT a method on `i32`!)
  - `snap.current_hp >= 0 && snap.current_hp <= snap.max_hp`
  - `snap.prev_hp >= 0 && snap.prev_hp <= snap.max_hp` (**only range check — do NOT require `prev_hp >= current_hp`**, because snapshot bytes test varies `prev_hp` independently!)
  - `snap.effectively_dead == (snap.current_hp <= 0)`
  - `snap.damage_state == calc_damage_state(Fixed::from_raw(snap.current_hp), Fixed::from_raw(snap.max_hp))`
  - `snap.death_event_count <= 1` and if `snap.death_event_count == 1` then `snap.effectively_dead` must be `true` (also `snap.damage_callback_count >= snap.death_event_count` — sensible consistent guard: can't have death without ≥1 damage callback! Verify valid states satisfy: death sets `damage_callback_count += 1` and `death_event_count = 1` → always `cb >= dc` ✓ and initial `0 >= 0` ✓).
  - Construct directly from `snap` with `current_hp: Fixed::from_raw(snap.current_hp)`, `prev_hp: Fixed::from_raw(snap.prev_hp)`, `max_hp: Fixed::from_raw(snap.max_hp)` and `armor_id: snap.armor_id`, `damage_state: snap.damage_state`, `effectively_dead: snap.effectively_dead`, `last_damage_tick: snap.last_damage_tick`, `damage_callback_count: snap.damage_callback_count`, `death_event_count: snap.death_event_count` copied verbatim (already validated above ? never recalculate away `prev_hp` or `last_damage_tick`).
- `pub fn state_bytes(&self) -> Vec<u8>` — canonical `CanonicalWriter::new()` writing **all 9 fields in exact order** (`w.write_fixed(self.current_hp)`, `w.write_fixed(self.prev_hp)`, `w.write_fixed(self.max_hp)`, `w.write_u8(self.armor_id as u8)`, `w.write_u8(self.damage_state as u8)`, `w.write_bool(self.effectively_dead)`, `w.write_u64(self.last_damage_tick)`, `w.write_u64(self.damage_callback_count)`, `w.write_u64(self.death_event_count)`), then `w.as_slice().to_vec()`. Exact byte offsets and total length (39 bytes):
  - `0..4` `current_hp` (`write_i32` LE raw), `4..8` `prev_hp` LE, `8..12` `max_hp` LE, `12` `armor_id` u8, `13` `damage_state` u8, `14` `effectively_dead` bool byte (`0`/`1`), `15..23` `last_damage_tick` u64 LE, `23..31` `damage_callback_count` u64 LE, `31..39` `death_event_count` u64 LE.
- `pub fn state_hash(&self) -> u64` — `lc_math::xxhash64(COMBAT_STATE_HASH_SEED, &self.state_bytes())` (or `CanonicalWriter` method — using free `xxhash64(COMBAT_STATE_HASH_SEED, &self.state_bytes())` with `use lc_math::xxhash64;` exact signature `pub fn xxhash64(seed: u64, data: &[u8]) -> u64` in `hash.rs` line 32 ✓).

## `SIM_INVARIANTS.tsv` rows to append (exact `test_ids` — these exact test fn names MUST exist in `crates/lc-sim/tests/c3_damage_golden.rs`!)
Append 9 rows (keep existing header and all existing rows byte-identical; each row has 11 tab-separated columns, no tabs inside cells, LF endings, `in_save_snapshot` = `Y`, `in_state_hash` = `Y`):
Columns are:
`field_id	struct_name	field_name	owner	mutated_in_tick_phase	ordering_rule	in_save_snapshot	in_state_hash	snapshot_or_hash_impl	test_ids	status`
- `field_id` = `SI-C3-01`..`SI-C3-09`; `struct_name` = `DamageableState`; `field_name` = exact Rust field name (`current_hp`, `prev_hp`, `max_hp`, `armor_id`, `damage_state`, `effectively_dead`, `last_damage_tick`, `damage_callback_count`, `death_event_count`); `owner` = `DamageableState`; `mutated_in_tick_phase` = `apply_damage (phase 4 combat resolution slice; constructor/snapshot init also set field)` (put brief per-field description without tabs); `ordering_rule` = per-field deterministic ordering note (`Fixed Q16.16 raw i32 clamped [0, max_hp]`, `written to state_bytes at exact fixed offset`, etc.); `in_save_snapshot` = `Y`; `in_state_hash` = `Y`; `snapshot_or_hash_impl` = `DamageableState::to_snapshot/from_snapshot and DamageableState::state_bytes/state_hash`; `test_ids` = `c3_state_bytes_canonical_layout_all_fields,c3_snapshot_roundtrip_preserves_hashes_and_future_sequences,c3_golden_state_machine_matches_all_sequences`; `status` = `landed-canary-c3`.

## Required Rust tests
### Integration tests in `crates/lc-sim/tests/c3_damage_golden.rs` (MUST include these exact `fn` names used in `test_ids`!)
Return `Result<(), String>` from tests that parse tokens (no `.unwrap()`/`.expect()`; no `std::fs` — read oracle text via `const ORACLE: &str = include_str!("../../../docs/godot-port/oracles/inc_c3_damage_vectors.txt");`).
Parse helpers with `map_err`:
- `parse_i32(tok: &str) -> Result<i32, String>`, `parse_u8(tok: &str) -> Result<u8, String>`, `parse_u64(tok: &str) -> Result<u64, String>`, `parse_usize` via `tok.parse::<usize>()`.
1. `c3_golden_armor_and_rules_load`: parse the 10 `ARMOR` lines (`11` tokens each: `[armor_idx, default_raw, dt0..dt7]`) and single `RULES` line (`11` tokens: tag + 10 raw ints) and assert:
   - Exact counts: `10` `ARMOR` lines, `1` `RULES` line, and overall tag counts equal `ARMOR:10, RULES:1, CASE:249, HIT:1561, EXPECT:1561, SNAPSHOT:547` (hardcode those exact integers so truncated file fails!).
   - Build `ArmorTable` with rows placed at `armor_idx` (`ArmorId::from_index(armor_idx as u8)` checked matches `as u8`), each `ArmorProfile::from_resolved([dt0..dt7 Fixed::from_raw])`, and verify `armor.multiplier(dt)` equals parsed raw for all 80 (armor, dt) combinations. Also verify `ArmorProfile::from_default_and_overrides` on `ArmorDefault` (default raw with empty overrides gives all 8 multipliers equal to default raw — `ArmorDefault` resolved all `1.0` = 65536) and on `ArmorInfantry`? Note `ARMOR` lines `dt0..dt7` are already resolved — test `from_default_and_overrides` separately in a unit test with synthetic overrides to verify DEFAULT-then-specific order!
   - Build `DamageRules` from `RULES` ints with `hazmat_target_kind = UnitKindClass::Infantry`, `composite_target_kind = UnitKindClass::Vehicle`, `type_bonus_damage_type = DamageType::ArmorPiercing`.
2. `c3_golden_state_machine_matches_all_sequences` (and `c3_snapshot_roundtrip_preserves_hashes_and_future_sequences` — see split below: implement ONE shared helper `run_sequences(check_snapshots: bool) -> Result<(), String>` called by both tests OR have `c3_golden_state_machine_matches_all_sequences` run all cases checking every `HIT`/`EXPECT` and `SNAPSHOT` roundtrip, and `c3_snapshot_roundtrip_preserves_hashes_and_future_sequences` specifically run all `SNAPSHOT` markers checking roundtrip + **future-hash equality on twin branches** + `serde_json` serialization roundtrip — make them non-redundant!):
   - Walk lines in order (filter non-empty lines not starting with `#`):
     - `CASE` (5 tokens) → create fresh `DamageableState::new(Fixed::from_raw(max_hp), Fixed::from_raw(init_hp), ArmorId::from_index(armor_idx as u8).ok_or_else(...)?)`.map_err(...)?` and reset case counters; verify initial getters match `init_hp` (clamped) etc.
     - `HIT` (12 tokens: tag + 11 ints) → build `DamageInput` mapping ints via checked conversions (`DamageType` via index `0..7` using `DamageType::ALL` — `DamageType::ALL` length 8, index `dt_idx` checked `< 8` via `.get(dt_idx).copied().ok_or_else(...)?` (never `.unwrap()`!); `UnitKindClass` via `.get(kind_idx).copied().ok_or_else(...)?`; bool flags `u8 != 0` via `v == 1` after asserting `v in (0, 1)` for flag columns!). Call `state.apply_damage(&input, &table, &rules, tick)` and read the IMMEDIATELY NEXT line which MUST start with `"EXPECT "` (14 tokens: tag + 13 ints) — assert:
       - All 10 `DamageOutcome` fields equal columns `0..10` (`final_amount.to_raw()`, `hp_before.to_raw()`, `hp_after.to_raw()`, `hp_lost.to_raw()`, `old_state as u8` or `old_state.index()`, `new_state`, `effectively_dead` as u8, `died` as u8, `damage_callback` as u8, `state_changed` as u8).
       - `state.last_damage_tick()` == `EXPECT` int `10` (u64), `state.damage_callback_count()` == `EXPECT` int `11`, `state.death_event_count()` == `EXPECT` int `12`.
       - State getters invariants: `0 <= state.current_hp().to_raw() <= state.max_hp().to_raw()`, `state.prev_hp().to_raw() == state.current_hp().to_raw()`? NO — `prev_hp` is pre-hit HP on hits that changed HP, or pre-last-change HP after zero-damage hits — check `0 <= prev_hp.to_raw() <= max_hp.to_raw()` only. Also `state.death_event_count() <= 1`.
       - On corpse/zero-damage outcome (`damage_callback == false` → outcome `hp_after == hp_before`), verify `state.state_hash()` **equals hash recorded just before this `apply_damage` call** (proves corpse & 0-damage hits never mutate any state bytes — strong `SIM_INVARIANTS` check!). Careful: if `damage_callback` true then state hash MAY change (HP always changes when `damage_callback` true so hash MUST differ from pre-hit hash — assert `hash_after != hash_before` when `damage_callback == true`! Since `current_hp` bytes are in hash at offsets 0..4 and `hp_after != hp_before`, deterministic bytes differ so xxhash64 of different 39-byte buffers — hash collision theoretically possible for 64-bit xxhash? Don't assert `hash_after != hash_before` on cryptographic hash to avoid 2^-64 flake — instead assert `state_bytes()` slices `0..4` differ (`bytes[0..4] != pre_bytes[0..4]`) which is exact integer certainty! Use `state_bytes()` for byte comparisons and `state_hash` for roundtrip equality!).
     - `SNAPSHOT` (1 token) → take `snap = state.to_snapshot()`, restore `restored = DamageableState::from_snapshot(&snap)` and assert `restored.state_bytes() == state.state_bytes()` and `restored == state` (`PartialEq` derived on `DamageableState` ✓) and `restored.state_hash() == state.state_hash()`, and also `serde_json::from_str::<DamageableSnapshot>(&serde_json::to_string(&snap).map_err(...)?)` roundtrip produces identical snapshot struct (`== snap`). Then ALSO verify future-tick twin parity: clone `state` into `branch_orig` and `restored` into `branch_restored`, apply a small fixed probe `DamageInput` (`Sniper`, `base = 7*65536` on target's armor — pure read `apply_damage` on both with `tick + 999`) and assert `branch_orig.state_hash() == branch_restored.state_hash()` (proves roundtripped snapshot has identical future dynamics!). Do not mutate `state` itself in `SNAPSHOT` handler (or reassign `state = restored` after equality — either fine if twin probe uses separate clones).
   - Track running counts of `CASE`/`HIT`/`EXPECT`/`SNAPSHOT` lines and assert exact expected totals at end (`249, 1561, 1561, 547`) and assert every non-comment line was matched by one of the known tags (unknown tag → `return Err(...)` immediately so zero unparsed lines!). Also assert global `HP` never negative across all `1,561` hits (`all_hits_checked >= 1561`).
   - Have `c3_golden_state_machine_matches_all_sequences` run the full sequence check (including `SNAPSHOT` roundtrip checks inline), and `c3_snapshot_roundtrip_preserves_hashes_and_future_sequences` run a focused deep snapshot test: run 10 multi-hit cases (or all cases) verifying on every `SNAPSHOT` marker that modifying a copy's `death_event_count`? Simpler: in `c3_snapshot_roundtrip_preserves_hashes_and_future_sequences`, parse all `CASE`/`HIT` sequences and at every `HIT` (all 1,561 steps!) do snapshot → `serde_json` string roundtrip → `from_snapshot` → assert equal bytes/hash/snapshot fields AND apply the SAME next real oracle `HIT` to both original `state` and `restored` (store both per case, step both through all 1,561 hits and compare `state_bytes()` equality after EVERY hit!). That tests future-hash equality on the ACTUAL remaining sequence for all 1,561 hits — non-tautological and thorough! (Runs in milliseconds.)
3. `c3_state_bytes_canonical_layout_all_fields`: construct a `DamageableState` via `new` and `apply_damage` so fields have non-trivial distinct values (e.g. `max_hp = 500*65536`, `init = 500*65536`, hit reduces HP so `current_hp != prev_hp != max_hp`, set `tick = 0x0102_0304_0506_0708`, apply damage twice so `damage_callback_count = 2`), assert `state.state_bytes().len() == 39` and assert each exact byte slice equals expected little-endian bytes computed in the test with `.to_le_bytes()` (`current_hp.to_raw().to_le_bytes()`, `prev_hp.to_raw().to_le_bytes()`, `max_hp.to_raw().to_le_bytes()`, `[armor_id as u8]`, `[damage_state as u8]`, `[u8::from(effectively_dead)]`, `last_damage_tick.to_le_bytes()`, `damage_callback_count.to_le_bytes()`, `death_event_count.to_le_bytes()` at offsets `0..4, 4..8, 8..12, 12, 13, 14, 15..23, 23..31, 31..39` — note slice comparison `&b[0..4] == &expected[..]` no `.unwrap()` needed on slices since length 39 already asserted with `assert_eq!(b.len(), 39)` — `assert_eq!` panics only if bug which fails test cleanly, allowed!). Also assert `from_snapshot` rejects corrupt snapshots (`snap.format_version + 1`, `snap.max_hp = 0`, `snap.current_hp = -1` ? raw `i32` snapshot fields assigned directly, `effectively_dead` inconsistent with `current_hp > 0`, wrong `damage_state` for `current_hp`, `death_event_count = 2`) — build a valid `DamageableSnapshot` struct literal then mutate individual `pub` fields and assert `from_snapshot` returns `Err(CombatError::InvalidSnapshot)` for each corruption. Also test `DamageableState::new(Fixed::ZERO, ...)` and `Fixed::from_raw(-1)` returns `Err(CombatError::InvalidHealth)`.
   - Also in this test (or `c3_snapshot_roundtrip_preserves_hashes_and_future_sequences`) verify `to_snapshot()` copies all 9 fields to matching snapshot field names (`snap.current_hp == state.current_hp().to_raw()` and likewise `.to_raw()` for `prev_hp`/`max_hp`, direct `==` for the other 6 fields etc. — explicit assertions on all 9 fields so omitted snapshot field caught by test!).

### Unit tests in `crates/lc-sim/src/combat.rs` `#[cfg(test)] mod tests`
- `from_default_and_overrides` DEFAULT-then-specific order: `default = Fixed::from_ratio(3, 2)` (1.5 — or `Fixed::from_raw(98304)`), overrides `[(Flame, 0.5 raw 32768), (Poison, 0)]` → `Flame` = 32768, `Poison` = 0, all other 6 types = 98304; negative override `-5` clamps to `0`; sequential second override on same type last wins (`from_default_and_overrides(65536, &[(Flame, 100), (Flame, 200)])` → `Flame == 200`).
- `DamageType::from_name` roundtrip all 8 + `None` on `"DEFAULT"`/`"BOGUS"`/`""`; `ArmorId::from_index` `0..=9` Some and `10` None + `ALL`/`as_str` match; `UnitKindClass::from_index` `0..=7` Some and `8` None; `BodyDamageState::as_str` exact 4 strings.
- `calc_damage_state` exact boundaries: `max_hp = 100 * 65536` → `hp` `50*65536 + 1` Pristine, `50*65536` Damaged, `10*65536 + 1` Damaged, `10*65536` ReallyDamaged, `1` ReallyDamaged, `0` Rubble; `max_hp = Fixed::ZERO` or negative returns Rubble.
- `resolve_damage` exact targeted cases: HAZMAT Poison override vs non-infantry ignore, Composite on Vehicle vs Dozer ignore, non-compounding `squad+iron` = `1.35` not `1.62`, veterancy `255` clamps to `veterancy_mults[3]`, sniper under-construction structure blocked vs sniper on unbuilt vehicle not blocked.
