// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic armor matrix and damage/health resolution slice (Phase 1 canary `INC-C3`).
//!
//! Clean-room parity notes (verified against the open-source C++ in this repo):
//! - `Armor.cpp:83-101`: `DEFAULT` sets all damage coefficients, specific types override.
//! - `Armor.cpp:67-80`: damage is multiplied by armor coefficient and floored at zero.
//! - `ActiveBody.cpp:304-310`: sniper damage on under-construction structures is blocked.
//! - `ActiveBody.cpp:104-127`: damage states from HP ratio thresholds 1/2 and 1/10.
//! - `ActiveBody.cpp:359-362`: already-dead objects take no further damage (no second death).
//! - `ActiveBody.cpp:520-545`: damage applies only when final amount > 0.
//! - `ActiveBody.cpp:1221-1261`: HP clamps to `[0, max_hp]` and effectively_dead is HP <= 0.
//!
//! No floating point, no maps, no wall-clock time, no unsafe code.

use lc_math::{CanonicalWriter, Fixed, xxhash64};
use serde::{Deserialize, Serialize};

pub const COMBAT_SNAPSHOT_FORMAT_VERSION: u32 = 1;
pub const COMBAT_STATE_HASH_SEED: u64 = 0x0000_0000_C351_7E01;

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[repr(u8)]
pub enum DamageType {
    ArmorPiercing = 0,
    Explosion = 1,
    Flame = 2,
    Gattling = 3,
    Laser = 4,
    Poison = 5,
    SmallArms = 6,
    Sniper = 7,
}

impl DamageType {
    pub const ALL: [Self; 8] = [
        Self::ArmorPiercing,
        Self::Explosion,
        Self::Flame,
        Self::Gattling,
        Self::Laser,
        Self::Poison,
        Self::SmallArms,
        Self::Sniper,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ArmorPiercing => "ARMOR_PIERCING",
            Self::Explosion => "EXPLOSION",
            Self::Flame => "FLAME",
            Self::Gattling => "GATTLING",
            Self::Laser => "LASER",
            Self::Poison => "POISON",
            Self::SmallArms => "SMALL_ARMS",
            Self::Sniper => "SNIPER",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|dt| dt.as_str() == name)
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum ArmorId {
    ArmorDefault = 0,
    ArmorCommandCenter = 1,
    ArmorStructure = 2,
    ArmorInfantry = 3,
    ArmorHero = 4,
    ArmorDozer = 5,
    ArmorVehicleLight = 6,
    ArmorVehicleMedium = 7,
    ArmorVehicleHeavy = 8,
    ArmorAircraft = 9,
}

impl ArmorId {
    pub const ALL: [Self; 10] = [
        Self::ArmorDefault,
        Self::ArmorCommandCenter,
        Self::ArmorStructure,
        Self::ArmorInfantry,
        Self::ArmorHero,
        Self::ArmorDozer,
        Self::ArmorVehicleLight,
        Self::ArmorVehicleMedium,
        Self::ArmorVehicleHeavy,
        Self::ArmorAircraft,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ArmorDefault => "ArmorDefault",
            Self::ArmorCommandCenter => "ArmorCommandCenter",
            Self::ArmorStructure => "ArmorStructure",
            Self::ArmorInfantry => "ArmorInfantry",
            Self::ArmorHero => "ArmorHero",
            Self::ArmorDozer => "ArmorDozer",
            Self::ArmorVehicleLight => "ArmorVehicleLight",
            Self::ArmorVehicleMedium => "ArmorVehicleMedium",
            Self::ArmorVehicleHeavy => "ArmorVehicleHeavy",
            Self::ArmorAircraft => "ArmorAircraft",
        }
    }

    pub fn from_index(raw: u8) -> Option<Self> {
        Self::ALL.get(usize::from(raw)).copied()
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum UnitKindClass {
    Infantry = 0,
    Vehicle = 1,
    Dozer = 2,
    Aircraft = 3,
    Heli = 4,
    Hero = 5,
    Structure = 6,
    Other = 7,
}

impl UnitKindClass {
    pub const ALL: [Self; 8] = [
        Self::Infantry,
        Self::Vehicle,
        Self::Dozer,
        Self::Aircraft,
        Self::Heli,
        Self::Hero,
        Self::Structure,
        Self::Other,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Infantry => "infantry",
            Self::Vehicle => "vehicle",
            Self::Dozer => "dozer",
            Self::Aircraft => "aircraft",
            Self::Heli => "heli",
            Self::Hero => "hero",
            Self::Structure => "structure",
            Self::Other => "other",
        }
    }

    pub fn from_index(raw: u8) -> Option<Self> {
        Self::ALL.get(usize::from(raw)).copied()
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum BodyDamageState {
    Pristine = 0,
    Damaged = 1,
    ReallyDamaged = 2,
    Rubble = 3,
}

impl BodyDamageState {
    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pristine => "BODY_PRISTINE",
            Self::Damaged => "BODY_DAMAGED",
            Self::ReallyDamaged => "BODY_REALLYDAMAGED",
            Self::Rubble => "BODY_RUBBLE",
        }
    }
}

/// Exact integer cross-multiplied thresholds (no division, no floats).
pub fn calc_damage_state(hp: Fixed, max_hp: Fixed) -> BodyDamageState {
    let hp_r = i64::from(hp.to_raw());
    let max_r = i64::from(max_hp.to_raw());
    if hp_r <= 0 || max_r <= 0 {
        return BodyDamageState::Rubble;
    }
    if 2 * hp_r > max_r {
        return BodyDamageState::Pristine;
    }
    if 10 * hp_r > max_r {
        return BodyDamageState::Damaged;
    }
    BodyDamageState::ReallyDamaged
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ArmorProfile {
    mults: [Fixed; 8],
}

impl ArmorProfile {
    /// `Armor.cpp:83-101` sequential semantics: DEFAULT first, then specific overrides in order.
    pub fn from_default_and_overrides(
        default_mult: Fixed,
        overrides: &[(DamageType, Fixed)],
    ) -> Self {
        let mut mults = [default_mult.max(Fixed::ZERO); 8];
        for (dt, value) in overrides {
            mults[dt.index()] = Fixed::max(*value, Fixed::ZERO);
        }
        Self { mults }
    }

    pub const fn from_resolved(multiples: [Fixed; 8]) -> Self {
        let mut mults = multiples;
        let mut i = 0_usize;
        while i < 8 {
            if mults[i].to_raw() < 0 {
                mults[i] = Fixed::ZERO;
            }
            i += 1;
        }
        Self { mults }
    }

    pub const fn multiplier(&self, dt: DamageType) -> Fixed {
        self.mults[dt.index()]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArmorTable {
    rows: [ArmorProfile; 10],
}

impl ArmorTable {
    /// Row order matches `ArmorId` discriminants `0..=9`.
    pub const fn new(rows: [ArmorProfile; 10]) -> Self {
        Self { rows }
    }

    pub const fn get(&self, id: ArmorId) -> &ArmorProfile {
        &self.rows[id.index()]
    }
}

const fn armor_row_from_raw(raw: [i32; 8]) -> ArmorProfile {
    ArmorProfile::from_resolved([
        Fixed::from_raw(raw[0]),
        Fixed::from_raw(raw[1]),
        Fixed::from_raw(raw[2]),
        Fixed::from_raw(raw[3]),
        Fixed::from_raw(raw[4]),
        Fixed::from_raw(raw[5]),
        Fixed::from_raw(raw[6]),
        Fixed::from_raw(raw[7]),
    ])
}

/// Default 10-row armor matrix matching `docs/godot-port/oracles/inc_c3_damage_vectors.txt`.
pub const fn default_armor_table() -> ArmorTable {
    ArmorTable::new([
        // 0 ArmorDefault
        armor_row_from_raw([
            65_536, 65_536, 65_536, 65_536, 65_536, 65_536, 65_536, 65_536,
        ]),
        // 1 ArmorCommandCenter
        armor_row_from_raw([42_598, 52_429, 22_938, 16_384, 13_107, 0, 16_384, 0]),
        // 2 ArmorStructure
        armor_row_from_raw([49_152, 62_259, 39_322, 19_661, 16_384, 0, 19_661, 0]),
        // 3 ArmorInfantry
        armor_row_from_raw([22_938, 65_536, 98_304, 78_643, 0, 85_197, 65_536, 131_072]),
        // 4 ArmorHero
        armor_row_from_raw([26_214, 52_429, 52_429, 45_875, 0, 32_768, 42_598, 58_982]),
        // 5 ArmorDozer
        armor_row_from_raw([55_706, 58_982, 26_214, 26_214, 65_536, 0, 22_938, 0]),
        // 6 ArmorVehicleLight
        armor_row_from_raw([65_536, 62_259, 39_322, 42_598, 65_536, 0, 32_768, 0]),
        // 7 ArmorVehicleMedium
        armor_row_from_raw([65_536, 55_706, 26_214, 22_938, 65_536, 0, 16_384, 0]),
        // 8 ArmorVehicleHeavy
        armor_row_from_raw([55_706, 49_152, 16_384, 13_107, 65_536, 0, 9_830, 0]),
        // 9 ArmorAircraft
        armor_row_from_raw([78_643, 58_982, 13_107, 72_090, 65_536, 0, 19_661, 0]),
    ])
}

/// Default damage composition rules matching `docs/godot-port/oracles/inc_c3_damage_vectors.txt`.
pub const fn default_damage_rules() -> DamageRules {
    DamageRules {
        hazmat_target_kind: UnitKindClass::Infantry,
        hazmat_poison_armor_override: Fixed::ZERO,
        hazmat_flame_mult: Fixed::from_raw(32_768),
        composite_target_kind: UnitKindClass::Vehicle,
        composite_taken_mult: Fixed::from_raw(52_429),
        type_bonus_damage_type: DamageType::ArmorPiercing,
        type_bonus_mult: Fixed::from_raw(81_920),
        veterancy_mults: [
            Fixed::from_raw(65_536),
            Fixed::from_raw(72_090),
            Fixed::from_raw(78_643),
            Fixed::from_raw(85_197),
        ],
        cohesion_squad_mult: Fixed::from_raw(78_643),
        cohesion_iron_mult: Fixed::from_raw(88_474),
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DamageRules {
    pub hazmat_target_kind: UnitKindClass,
    pub hazmat_poison_armor_override: Fixed,
    pub hazmat_flame_mult: Fixed,
    pub composite_target_kind: UnitKindClass,
    pub composite_taken_mult: Fixed,
    pub type_bonus_damage_type: DamageType,
    pub type_bonus_mult: Fixed,
    pub veterancy_mults: [Fixed; 4],
    pub cohesion_squad_mult: Fixed,
    pub cohesion_iron_mult: Fixed,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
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

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DamageOutcome {
    pub final_amount: Fixed,
    pub hp_before: Fixed,
    pub hp_after: Fixed,
    pub hp_lost: Fixed,
    pub old_state: BodyDamageState,
    pub new_state: BodyDamageState,
    pub effectively_dead: bool,
    pub died: bool,
    pub damage_callback: bool,
    pub state_changed: bool,
}

/// Full armor + upgrade + veterancy + cohesion composition, always `>= Fixed::ZERO`.
pub fn resolve_damage(input: &DamageInput, armor: &ArmorProfile, rules: &DamageRules) -> Fixed {
    // Sniper-on-under-construction-structure guard (ActiveBody.cpp:304-310) applied first.
    if input.damage_type == DamageType::Sniper
        && input.target_kind == UnitKindClass::Structure
        && input.target_under_construction
    {
        return Fixed::ZERO;
    }

    let mut coeff = armor.multiplier(input.damage_type);
    if input.target_has_hazmat
        && input.target_kind == rules.hazmat_target_kind
        && input.damage_type == DamageType::Poison
    {
        coeff = rules.hazmat_poison_armor_override;
    }
    coeff = coeff.max(Fixed::ZERO);

    let mut amt = (input.base_damage.max(Fixed::ZERO) * coeff).max(Fixed::ZERO);

    if input.target_has_hazmat
        && input.target_kind == rules.hazmat_target_kind
        && input.damage_type == DamageType::Flame
    {
        amt = (amt * rules.hazmat_flame_mult).max(Fixed::ZERO);
    }
    if input.target_has_composite && input.target_kind == rules.composite_target_kind {
        amt = (amt * rules.composite_taken_mult).max(Fixed::ZERO);
    }

    if input.attacker_has_type_bonus && input.damage_type == rules.type_bonus_damage_type {
        amt = (amt * rules.type_bonus_mult).max(Fixed::ZERO);
    }
    let level = usize::from(input.veterancy_level.min(3));
    amt = (amt * rules.veterancy_mults[level]).max(Fixed::ZERO);

    // Non-compounding cohesion: strongest active multiplier wins (Iron Resolve upgrades Squad
    // Discipline instead of multiplying with it) — never 1.2 * 1.35.
    let cohesion = match (input.cohesion_squad_active, input.cohesion_iron_active) {
        (false, false) => Fixed::ONE,
        (true, false) => rules.cohesion_squad_mult,
        (false, true) => rules.cohesion_iron_mult,
        (true, true) => rules.cohesion_squad_mult.max(rules.cohesion_iron_mult),
    };
    (amt * cohesion).max(Fixed::ZERO)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombatError {
    InvalidHealth,
    InvalidSnapshot,
}

impl std::fmt::Display for CombatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidHealth => write!(f, "invalid health: max health must be positive"),
            Self::InvalidSnapshot => {
                write!(f, "invalid snapshot: inconsistent or unsupported state")
            }
        }
    }
}

impl std::error::Error for CombatError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DamageableState {
    current_hp: Fixed,
    prev_hp: Fixed,
    max_hp: Fixed,
    armor_id: ArmorId,
    damage_state: BodyDamageState,
    effectively_dead: bool,
    last_damage_tick: u64,
    damage_callback_count: u64,
    death_event_count: u64,
}

impl DamageableState {
    pub const fn current_hp(&self) -> Fixed {
        self.current_hp
    }

    pub const fn prev_hp(&self) -> Fixed {
        self.prev_hp
    }

    pub const fn max_hp(&self) -> Fixed {
        self.max_hp
    }

    pub const fn armor_id(&self) -> ArmorId {
        self.armor_id
    }

    pub const fn damage_state(&self) -> BodyDamageState {
        self.damage_state
    }

    pub const fn is_effectively_dead(&self) -> bool {
        self.effectively_dead
    }

    pub const fn last_damage_tick(&self) -> u64 {
        self.last_damage_tick
    }

    pub const fn damage_callback_count(&self) -> u64 {
        self.damage_callback_count
    }

    pub const fn death_event_count(&self) -> u64 {
        self.death_event_count
    }

    pub fn new(max_hp: Fixed, initial_hp: Fixed, armor_id: ArmorId) -> Result<Self, CombatError> {
        if max_hp.to_raw() <= 0 {
            return Err(CombatError::InvalidHealth);
        }
        let init_raw = initial_hp.to_raw().clamp(0, max_hp.to_raw());
        let current_hp = Fixed::from_raw(init_raw);
        Ok(Self {
            current_hp,
            prev_hp: current_hp,
            max_hp,
            armor_id,
            damage_state: calc_damage_state(current_hp, max_hp),
            effectively_dead: current_hp.to_raw() <= 0,
            last_damage_tick: 0,
            damage_callback_count: 0,
            death_event_count: 0,
        })
    }

    pub fn apply_damage(
        &mut self,
        input: &DamageInput,
        armor_table: &ArmorTable,
        rules: &DamageRules,
        tick: u64,
    ) -> DamageOutcome {
        let old_state = self.damage_state;
        let was_dead = self.effectively_dead || self.current_hp.to_raw() <= 0;
        if was_dead {
            return DamageOutcome {
                final_amount: Fixed::ZERO,
                hp_before: self.current_hp,
                hp_after: self.current_hp,
                hp_lost: Fixed::ZERO,
                old_state,
                new_state: self.damage_state,
                effectively_dead: self.effectively_dead,
                died: false,
                damage_callback: false,
                state_changed: false,
            };
        }

        let final_amount = resolve_damage(input, armor_table.get(self.armor_id), rules);
        let hp_before = self.current_hp;
        if final_amount.to_raw() <= 0 {
            return DamageOutcome {
                final_amount,
                hp_before,
                hp_after: hp_before,
                hp_lost: Fixed::ZERO,
                old_state,
                new_state: old_state,
                effectively_dead: self.effectively_dead,
                died: false,
                damage_callback: false,
                state_changed: false,
            };
        }

        let hp_after = hp_before
            .saturating_sub(final_amount)
            .max(Fixed::ZERO)
            .min(self.max_hp);
        let new_state = calc_damage_state(hp_after, self.max_hp);
        let eff_dead = hp_after.to_raw() <= 0;
        let hp_lost = hp_before - hp_after;
        let damage_callback = hp_after.to_raw() < hp_before.to_raw();
        let died = !was_dead && eff_dead;
        let state_changed = new_state != old_state;

        self.prev_hp = hp_before;
        self.current_hp = hp_after;
        self.damage_state = new_state;
        self.effectively_dead = eff_dead;
        self.last_damage_tick = tick;
        self.damage_callback_count = self.damage_callback_count.saturating_add(1);
        if died {
            self.death_event_count = self.death_event_count.saturating_add(1);
        }

        DamageOutcome {
            final_amount,
            hp_before,
            hp_after,
            hp_lost,
            old_state,
            new_state,
            effectively_dead: eff_dead,
            died,
            damage_callback,
            state_changed,
        }
    }

    pub fn to_snapshot(&self) -> DamageableSnapshot {
        DamageableSnapshot {
            format_version: COMBAT_SNAPSHOT_FORMAT_VERSION,
            current_hp: self.current_hp.to_raw(),
            prev_hp: self.prev_hp.to_raw(),
            max_hp: self.max_hp.to_raw(),
            armor_id: self.armor_id,
            damage_state: self.damage_state,
            effectively_dead: self.effectively_dead,
            last_damage_tick: self.last_damage_tick,
            damage_callback_count: self.damage_callback_count,
            death_event_count: self.death_event_count,
        }
    }

    pub fn from_snapshot(snap: &DamageableSnapshot) -> Result<Self, CombatError> {
        if snap.format_version != COMBAT_SNAPSHOT_FORMAT_VERSION
            || snap.max_hp <= 0
            || snap.current_hp < 0
            || snap.current_hp > snap.max_hp
            || snap.prev_hp < 0
            || snap.prev_hp > snap.max_hp
            || snap.effectively_dead != (snap.current_hp <= 0)
            || snap.damage_state
                != calc_damage_state(
                    Fixed::from_raw(snap.current_hp),
                    Fixed::from_raw(snap.max_hp),
                )
            || snap.death_event_count > 1
            || (snap.death_event_count == 1 && !snap.effectively_dead)
            || snap.damage_callback_count < snap.death_event_count
            || (snap.damage_callback_count == 0
                && (snap.prev_hp != snap.current_hp || snap.last_damage_tick != 0))
        {
            return Err(CombatError::InvalidSnapshot);
        }
        Ok(Self {
            current_hp: Fixed::from_raw(snap.current_hp),
            prev_hp: Fixed::from_raw(snap.prev_hp),
            max_hp: Fixed::from_raw(snap.max_hp),
            armor_id: snap.armor_id,
            damage_state: snap.damage_state,
            effectively_dead: snap.effectively_dead,
            last_damage_tick: snap.last_damage_tick,
            damage_callback_count: snap.damage_callback_count,
            death_event_count: snap.death_event_count,
        })
    }

    pub fn state_bytes(&self) -> Vec<u8> {
        let mut w = CanonicalWriter::new();
        w.write_fixed(self.current_hp);
        w.write_fixed(self.prev_hp);
        w.write_fixed(self.max_hp);
        w.write_u8(self.armor_id as u8);
        w.write_u8(self.damage_state as u8);
        w.write_bool(self.effectively_dead);
        w.write_u64(self.last_damage_tick);
        w.write_u64(self.damage_callback_count);
        w.write_u64(self.death_event_count);
        w.as_slice().to_vec()
    }

    pub fn state_hash(&self) -> u64 {
        xxhash64(COMBAT_STATE_HASH_SEED, &self.state_bytes())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DamageableSnapshot {
    pub format_version: u32,
    pub current_hp: i32,
    pub prev_hp: i32,
    pub max_hp: i32,
    pub armor_id: ArmorId,
    pub damage_state: BodyDamageState,
    pub effectively_dead: bool,
    pub last_damage_tick: u64,
    pub damage_callback_count: u64,
    pub death_event_count: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_rules() -> DamageRules {
        DamageRules {
            hazmat_target_kind: UnitKindClass::Infantry,
            hazmat_poison_armor_override: Fixed::ZERO,
            hazmat_flame_mult: Fixed::from_raw(32768),
            composite_target_kind: UnitKindClass::Vehicle,
            composite_taken_mult: Fixed::from_raw(52429),
            type_bonus_damage_type: DamageType::ArmorPiercing,
            type_bonus_mult: Fixed::from_raw(81920),
            veterancy_mults: [
                Fixed::from_raw(65536),
                Fixed::from_raw(72090),
                Fixed::from_raw(78643),
                Fixed::from_raw(85197),
            ],
            cohesion_squad_mult: Fixed::from_raw(78643),
            cohesion_iron_mult: Fixed::from_raw(88474),
        }
    }

    fn input_with(dt: DamageType, base: i32, kind: UnitKindClass) -> DamageInput {
        DamageInput {
            damage_type: dt,
            base_damage: Fixed::from_raw(base),
            target_kind: kind,
            target_under_construction: false,
            veterancy_level: 0,
            target_has_hazmat: false,
            target_has_composite: false,
            attacker_has_type_bonus: false,
            cohesion_squad_active: false,
            cohesion_iron_active: false,
        }
    }

    #[test]
    fn armor_profile_default_and_override_order() {
        let p = ArmorProfile::from_default_and_overrides(
            Fixed::from_raw(98304),
            &[
                (DamageType::Flame, Fixed::from_raw(32768)),
                (DamageType::Poison, Fixed::ZERO),
            ],
        );
        assert_eq!(p.multiplier(DamageType::Flame).to_raw(), 32768);
        assert_eq!(p.multiplier(DamageType::Poison).to_raw(), 0);
        for dt in [
            DamageType::ArmorPiercing,
            DamageType::Explosion,
            DamageType::Gattling,
            DamageType::Laser,
            DamageType::SmallArms,
            DamageType::Sniper,
        ] {
            assert_eq!(p.multiplier(dt).to_raw(), 98304);
        }
        let p2 = ArmorProfile::from_default_and_overrides(
            Fixed::from_raw(65536),
            &[
                (DamageType::Flame, Fixed::from_raw(100)),
                (DamageType::Flame, Fixed::from_raw(200)),
                (DamageType::Laser, Fixed::from_raw(-5)),
            ],
        );
        assert_eq!(p2.multiplier(DamageType::Flame).to_raw(), 200);
        assert_eq!(p2.multiplier(DamageType::Laser).to_raw(), 0);
        let p3 = ArmorProfile::from_resolved([
            Fixed::from_raw(-1),
            Fixed::ONE,
            Fixed::ONE,
            Fixed::ONE,
            Fixed::ONE,
            Fixed::ONE,
            Fixed::ONE,
            Fixed::ONE,
        ]);
        assert_eq!(p3.multiplier(DamageType::ArmorPiercing).to_raw(), 0);
        assert_eq!(p3.multiplier(DamageType::Explosion).to_raw(), 65536);
    }

    #[test]
    fn damage_type_names_and_indices_roundtrip() {
        let expected_names = [
            "ARMOR_PIERCING",
            "EXPLOSION",
            "FLAME",
            "GATTLING",
            "LASER",
            "POISON",
            "SMALL_ARMS",
            "SNIPER",
        ];
        for (idx, dt) in DamageType::ALL.into_iter().enumerate() {
            assert_eq!(dt.index(), idx);
            assert_eq!(dt.as_str(), expected_names[idx]);
            assert_eq!(DamageType::from_name(expected_names[idx]), Some(dt));
        }
        assert_eq!(DamageType::from_name("DEFAULT"), None);
        assert_eq!(DamageType::from_name("BOGUS"), None);
        assert_eq!(DamageType::from_name(""), None);
    }

    #[test]
    fn armor_id_and_unit_kind_from_index_and_as_str() {
        let expected_armors = [
            "ArmorDefault",
            "ArmorCommandCenter",
            "ArmorStructure",
            "ArmorInfantry",
            "ArmorHero",
            "ArmorDozer",
            "ArmorVehicleLight",
            "ArmorVehicleMedium",
            "ArmorVehicleHeavy",
            "ArmorAircraft",
        ];
        for (idx, id) in ArmorId::ALL.into_iter().enumerate() {
            assert_eq!(id.index(), idx);
            assert_eq!(id.as_str(), expected_armors[idx]);
            assert_eq!(
                u8::try_from(idx).ok().and_then(ArmorId::from_index),
                Some(id)
            );
        }
        assert_eq!(ArmorId::from_index(10), None);
        assert_eq!(ArmorId::from_index(255), None);

        let expected_kinds = [
            "infantry",
            "vehicle",
            "dozer",
            "aircraft",
            "heli",
            "hero",
            "structure",
            "other",
        ];
        for (idx, k) in UnitKindClass::ALL.into_iter().enumerate() {
            assert_eq!(k.index(), idx);
            assert_eq!(k.as_str(), expected_kinds[idx]);
            assert_eq!(
                u8::try_from(idx).ok().and_then(UnitKindClass::from_index),
                Some(k)
            );
        }
        assert_eq!(UnitKindClass::from_index(8), None);

        let expected_states = [
            (BodyDamageState::Pristine, "BODY_PRISTINE"),
            (BodyDamageState::Damaged, "BODY_DAMAGED"),
            (BodyDamageState::ReallyDamaged, "BODY_REALLYDAMAGED"),
            (BodyDamageState::Rubble, "BODY_RUBBLE"),
        ];
        for (i, (s, name)) in expected_states.into_iter().enumerate() {
            assert_eq!(s.index(), i);
            assert_eq!(s.as_str(), name);
        }
    }

    #[test]
    fn calc_damage_state_boundaries_exact() {
        let max_hp = Fixed::from_raw(100 * 65536);
        assert_eq!(
            calc_damage_state(Fixed::from_raw(50 * 65536 + 1), max_hp),
            BodyDamageState::Pristine
        );
        assert_eq!(
            calc_damage_state(Fixed::from_raw(50 * 65536), max_hp),
            BodyDamageState::Damaged
        );
        assert_eq!(
            calc_damage_state(Fixed::from_raw(10 * 65536 + 1), max_hp),
            BodyDamageState::Damaged
        );
        assert_eq!(
            calc_damage_state(Fixed::from_raw(10 * 65536), max_hp),
            BodyDamageState::ReallyDamaged
        );
        assert_eq!(
            calc_damage_state(Fixed::from_raw(1), max_hp),
            BodyDamageState::ReallyDamaged
        );
        assert_eq!(
            calc_damage_state(Fixed::ZERO, max_hp),
            BodyDamageState::Rubble
        );
        assert_eq!(
            calc_damage_state(Fixed::ONE, Fixed::ZERO),
            BodyDamageState::Rubble
        );
        assert_eq!(
            calc_damage_state(Fixed::ONE, Fixed::from_raw(-5)),
            BodyDamageState::Rubble
        );
    }

    #[test]
    fn resolve_damage_upgrade_and_guard_cases() {
        let r = test_rules();
        let infantry_armor = ArmorProfile::from_default_and_overrides(
            Fixed::ONE,
            &[
                (DamageType::Poison, Fixed::from_raw(85197)),
                (DamageType::Laser, Fixed::ZERO),
            ],
        );
        let poison = resolve_damage(
            &input_with(DamageType::Poison, 50 * 65536, UnitKindClass::Infantry),
            &infantry_armor,
            &r,
        );
        assert_eq!(
            poison.to_raw(),
            (Fixed::from_raw(50 * 65536) * Fixed::from_raw(85197)).to_raw()
        );
        let mut hz = input_with(DamageType::Poison, 50 * 65536, UnitKindClass::Infantry);
        hz.target_has_hazmat = true;
        assert_eq!(resolve_damage(&hz, &infantry_armor, &r).to_raw(), 0);

        let flame_armor = ArmorProfile::from_resolved([Fixed::ONE; 8]);
        let mut hzf = input_with(DamageType::Flame, 80 * 65536, UnitKindClass::Infantry);
        hzf.target_has_hazmat = true;
        let after_flame = resolve_damage(&hzf, &flame_armor, &r);
        assert_eq!(
            after_flame.to_raw(),
            (Fixed::from_raw(80 * 65536) * Fixed::from_raw(32768)).to_raw()
        );

        // Non-infantry with HAZMAT flag must ignore both Poison override and Flame reduction
        // (tested against non-zero armor multipliers so removing the kind check fails).
        let mut hz_wrong_kind = input_with(DamageType::Poison, 50 * 65536, UnitKindClass::Vehicle);
        hz_wrong_kind.target_has_hazmat = true;
        let hz_wrong_out = resolve_damage(&hz_wrong_kind, &infantry_armor, &r);
        assert_eq!(
            hz_wrong_out.to_raw(),
            (Fixed::from_raw(50 * 65536) * Fixed::from_raw(85197)).to_raw()
        );
        assert!(hz_wrong_out.to_raw() > 0);

        let mut hzf_wrong_kind = input_with(DamageType::Flame, 80 * 65536, UnitKindClass::Vehicle);
        hzf_wrong_kind.target_has_hazmat = true;
        assert_eq!(
            resolve_damage(&hzf_wrong_kind, &flame_armor, &r).to_raw(),
            80 * 65536
        );

        let ap_armor = ArmorProfile::from_resolved([Fixed::ONE; 8]);
        let mut composite = input_with(
            DamageType::ArmorPiercing,
            100 * 65536,
            UnitKindClass::Vehicle,
        );
        composite.target_has_composite = true;
        assert_eq!(
            resolve_damage(&composite, &ap_armor, &r).to_raw(),
            (Fixed::from_raw(100 * 65536) * Fixed::from_raw(52429)).to_raw()
        );

        let mut dozer_composite =
            input_with(DamageType::ArmorPiercing, 100 * 65536, UnitKindClass::Dozer);
        dozer_composite.target_has_composite = true;
        assert_eq!(
            resolve_damage(&dozer_composite, &ap_armor, &r).to_raw(),
            100 * 65536
        );

        let mut both = input_with(
            DamageType::ArmorPiercing,
            100 * 65536,
            UnitKindClass::Vehicle,
        );
        both.cohesion_squad_active = true;
        both.cohesion_iron_active = true;
        assert_eq!(
            resolve_damage(&both, &ap_armor, &r).to_raw(),
            (Fixed::from_raw(100 * 65536) * Fixed::from_raw(88474)).to_raw()
        );
        let expected_wrong =
            Fixed::from_raw(100 * 65536) * (Fixed::from_raw(78643) * Fixed::from_raw(88474));
        assert_ne!(
            resolve_damage(&both, &ap_armor, &r).to_raw(),
            expected_wrong.to_raw()
        );

        let mut vet7 = input_with(
            DamageType::ArmorPiercing,
            100 * 65536,
            UnitKindClass::Vehicle,
        );
        vet7.veterancy_level = 7;
        let mut vet255 = vet7;
        vet255.veterancy_level = 255;
        let mut vet3 = vet7;
        vet3.veterancy_level = 3;
        assert_eq!(
            resolve_damage(&vet7, &ap_armor, &r),
            resolve_damage(&vet3, &ap_armor, &r)
        );
        assert_eq!(
            resolve_damage(&vet255, &ap_armor, &r),
            resolve_damage(&vet3, &ap_armor, &r)
        );
        assert_eq!(
            resolve_damage(&vet3, &ap_armor, &r).to_raw(),
            (Fixed::from_raw(100 * 65536) * Fixed::from_raw(85197)).to_raw()
        );

        let mut sniper_uc = input_with(DamageType::Sniper, 200 * 65536, UnitKindClass::Structure);
        sniper_uc.target_under_construction = true;
        assert_eq!(resolve_damage(&sniper_uc, &ap_armor, &r).to_raw(), 0);
        let mut sniper_done = sniper_uc;
        sniper_done.target_under_construction = false;
        assert_eq!(
            resolve_damage(&sniper_done, &ap_armor, &r).to_raw(),
            200 * 65536
        );
        let mut sniper_veh = input_with(DamageType::Sniper, 200 * 65536, UnitKindClass::Vehicle);
        sniper_veh.target_under_construction = true;
        assert_eq!(
            resolve_damage(&sniper_veh, &ap_armor, &r).to_raw(),
            200 * 65536
        );

        let mut type_bonus_ap = input_with(
            DamageType::ArmorPiercing,
            100 * 65536,
            UnitKindClass::Vehicle,
        );
        type_bonus_ap.attacker_has_type_bonus = true;
        assert_eq!(
            resolve_damage(&type_bonus_ap, &ap_armor, &r).to_raw(),
            (Fixed::from_raw(100 * 65536) * Fixed::from_raw(81920)).to_raw()
        );
        let mut type_bonus_other =
            input_with(DamageType::SmallArms, 100 * 65536, UnitKindClass::Vehicle);
        type_bonus_other.attacker_has_type_bonus = true;
        assert_eq!(
            resolve_damage(&type_bonus_other, &ap_armor, &r).to_raw(),
            100 * 65536
        );

        let zero = input_with(DamageType::ArmorPiercing, 0, UnitKindClass::Vehicle);
        assert_eq!(resolve_damage(&zero, &ap_armor, &r).to_raw(), 0);
        let neg = input_with(DamageType::ArmorPiercing, -100000, UnitKindClass::Vehicle);
        assert_eq!(resolve_damage(&neg, &ap_armor, &r).to_raw(), 0);

        // Cohesion multipliers < 1.0 or negative must NOT be masked by an inactive flag.
        let mut sub_one_rules = r;
        sub_one_rules.cohesion_squad_mult = Fixed::from_raw(32768); // 0.5
        sub_one_rules.cohesion_iron_mult = Fixed::from_raw(16384); // 0.25
        let mut sq_only = input_with(
            DamageType::ArmorPiercing,
            100 * 65536,
            UnitKindClass::Vehicle,
        );
        sq_only.cohesion_squad_active = true;
        assert_eq!(
            resolve_damage(&sq_only, &ap_armor, &sub_one_rules).to_raw(),
            50 * 65536
        );
        let mut ir_only = sq_only;
        ir_only.cohesion_squad_active = false;
        ir_only.cohesion_iron_active = true;
        assert_eq!(
            resolve_damage(&ir_only, &ap_armor, &sub_one_rules).to_raw(),
            25 * 65536
        );
        let mut sq_and_ir = sq_only;
        sq_and_ir.cohesion_iron_active = true;
        assert_eq!(
            resolve_damage(&sq_and_ir, &ap_armor, &sub_one_rules).to_raw(),
            50 * 65536
        );
        let mut neg_cohesion_rules = r;
        neg_cohesion_rules.cohesion_squad_mult = Fixed::from_raw(-65536);
        assert_eq!(
            resolve_damage(&sq_only, &ap_armor, &neg_cohesion_rules).to_raw(),
            0
        );
    }

    #[test]
    fn damageable_state_new_clamps_initial_hp_and_zero_init_dead() -> Result<(), CombatError> {
        let r = test_rules();
        let table = ArmorTable::new([ArmorProfile::from_resolved([Fixed::ONE; 8]); 10]);
        let hit = input_with(
            DamageType::ArmorPiercing,
            25 * 65536,
            UnitKindClass::Vehicle,
        );

        let mut neg = DamageableState::new(
            Fixed::from_raw(100 * 65536),
            Fixed::from_raw(-50),
            ArmorId::ArmorDefault,
        )?;
        assert_eq!(neg.current_hp(), Fixed::ZERO);
        assert_eq!(neg.prev_hp(), Fixed::ZERO);
        assert_eq!(neg.damage_state(), BodyDamageState::Rubble);
        assert!(neg.is_effectively_dead());
        assert_eq!(neg.death_event_count(), 0);
        assert_eq!(neg.damage_callback_count(), 0);
        let neg_before = neg.state_bytes();
        let neg_out = neg.apply_damage(&hit, &table, &r, 12);
        assert!(!neg_out.died);
        assert!(!neg_out.damage_callback);
        assert_eq!(neg.state_bytes(), neg_before);

        let over = DamageableState::new(
            Fixed::from_raw(100 * 65536),
            Fixed::from_raw(999 * 65536),
            ArmorId::ArmorDefault,
        )?;
        assert_eq!(over.current_hp().to_raw(), 100 * 65536);
        assert_eq!(over.prev_hp().to_raw(), 100 * 65536);
        assert_eq!(over.damage_state(), BodyDamageState::Pristine);
        assert!(!over.is_effectively_dead());

        let mut zero = DamageableState::new(
            Fixed::from_raw(100 * 65536),
            Fixed::ZERO,
            ArmorId::ArmorDefault,
        )?;
        assert!(zero.is_effectively_dead());
        assert_eq!(zero.death_event_count(), 0);
        let zero_before = zero.state_bytes();
        let zero_out = zero.apply_damage(&hit, &table, &r, 24);
        assert!(!zero_out.died);
        assert!(!zero_out.damage_callback);
        assert_eq!(zero.state_bytes(), zero_before);
        Ok(())
    }

    #[test]
    fn corpse_and_zero_damage_never_mutate() {
        let r = test_rules();
        let rows: [ArmorProfile; 10] = [
            ArmorProfile::from_resolved([Fixed::ONE; 8]),
            ArmorProfile::from_resolved([Fixed::ONE; 8]),
            ArmorProfile::from_resolved([Fixed::ONE; 8]),
            ArmorProfile::from_default_and_overrides(
                Fixed::ONE,
                &[(DamageType::Laser, Fixed::ZERO)],
            ),
            ArmorProfile::from_resolved([Fixed::ONE; 8]),
            ArmorProfile::from_resolved([Fixed::ONE; 8]),
            ArmorProfile::from_resolved([Fixed::ONE; 8]),
            ArmorProfile::from_resolved([Fixed::ONE; 8]),
            ArmorProfile::from_resolved([Fixed::ONE; 8]),
            ArmorProfile::from_resolved([Fixed::ONE; 8]),
        ];
        let table = ArmorTable::new(rows);
        let mut st = match DamageableState::new(
            Fixed::from_raw(100 * 65536),
            Fixed::from_raw(100 * 65536),
            ArmorId::ArmorInfantry,
        ) {
            Ok(s) => s,
            Err(e) => panic!("unexpected health error: {e}"),
        };
        let big = input_with(DamageType::Explosion, i32::MAX, UnitKindClass::Vehicle);
        let out = st.apply_damage(&big, &table, &r, 77);
        assert!(out.died);
        assert_eq!(out.hp_after.to_raw(), 0);
        assert_eq!(out.hp_lost.to_raw(), out.hp_before.to_raw());
        assert_eq!(st.death_event_count(), 1);
        assert_eq!(st.damage_callback_count(), 1);
        let corpse_bytes = st.state_bytes();
        for i in 0..6 {
            let tick = 100 + i;
            let out2 = st.apply_damage(&big, &table, &r, tick);
            assert!(!out2.died);
            assert!(!out2.damage_callback);
            assert_eq!(out2.hp_lost.to_raw(), 0);
            assert_eq!(st.state_bytes(), corpse_bytes);
        }
        assert_eq!(st.death_event_count(), 1);

        let mut st2 = match DamageableState::new(
            Fixed::from_raw(100 * 65536),
            Fixed::from_raw(100 * 65536),
            ArmorId::ArmorInfantry,
        ) {
            Ok(s) => s,
            Err(e) => panic!("unexpected health error: {e}"),
        };
        let before = st2.state_bytes();
        let laser = input_with(DamageType::Laser, 900 * 65536, UnitKindClass::Infantry);
        let out3 = st2.apply_damage(&laser, &table, &r, 55);
        assert_eq!(out3.final_amount.to_raw(), 0);
        assert_eq!(out3.hp_lost.to_raw(), 0);
        assert!(!out3.died);
        assert!(!out3.damage_callback);
        assert_eq!(st2.state_bytes(), before);
        assert_eq!(st2.last_damage_tick(), 0);
    }

    #[test]
    fn snapshot_roundtrip_and_corruption_rejection() {
        let mut st = match DamageableState::new(
            Fixed::from_raw(500 * 65536),
            Fixed::from_raw(500 * 65536),
            ArmorId::ArmorVehicleMedium,
        ) {
            Ok(s) => s,
            Err(e) => panic!("unexpected health error: {e}"),
        };
        let r = test_rules();
        let table = ArmorTable::new([ArmorProfile::from_resolved([Fixed::ONE; 8]); 10]);
        let hit = input_with(
            DamageType::ArmorPiercing,
            100 * 65536,
            UnitKindClass::Vehicle,
        );
        let _ = st.apply_damage(&hit, &table, &r, 0x0102_0304_0506_0708);
        let snap = st.to_snapshot();
        let restored = match DamageableState::from_snapshot(&snap) {
            Ok(s) => s,
            Err(e) => panic!("unexpected snapshot error: {e}"),
        };
        assert_eq!(restored, st);
        assert_eq!(restored.state_bytes(), st.state_bytes());
        assert_eq!(restored.state_hash(), st.state_hash());
        let bytes = st.state_bytes();
        assert_eq!(bytes.len(), 39);
        assert_eq!(&bytes[0..4], &st.current_hp().to_raw().to_le_bytes()[..]);
        assert_eq!(&bytes[4..8], &st.prev_hp().to_raw().to_le_bytes()[..]);
        assert_eq!(&bytes[8..12], &st.max_hp().to_raw().to_le_bytes()[..]);
        assert_eq!(bytes[12], st.armor_id() as u8);
        assert_eq!(bytes[13], st.damage_state() as u8);
        assert_eq!(bytes[14], u8::from(st.is_effectively_dead()));
        assert_eq!(&bytes[15..23], &st.last_damage_tick().to_le_bytes()[..]);
        assert_eq!(
            &bytes[23..31],
            &st.damage_callback_count().to_le_bytes()[..]
        );
        assert_eq!(&bytes[31..39], &st.death_event_count().to_le_bytes()[..]);

        let bad_version = DamageableSnapshot {
            format_version: snap.format_version + 1,
            ..snap.clone()
        };
        assert!(matches!(
            DamageableState::from_snapshot(&bad_version),
            Err(CombatError::InvalidSnapshot)
        ),);
        let bad_max = DamageableSnapshot {
            max_hp: 0,
            ..snap.clone()
        };
        assert!(matches!(
            DamageableState::from_snapshot(&bad_max),
            Err(CombatError::InvalidSnapshot)
        ),);
        let bad_hp = DamageableSnapshot {
            current_hp: -1,
            ..snap.clone()
        };
        assert!(matches!(
            DamageableState::from_snapshot(&bad_hp),
            Err(CombatError::InvalidSnapshot)
        ),);
        let bad_dead_flag = DamageableSnapshot {
            effectively_dead: true,
            ..snap.clone()
        };
        assert!(matches!(
            DamageableState::from_snapshot(&bad_dead_flag),
            Err(CombatError::InvalidSnapshot)
        ),);
        let bad_death_count = DamageableSnapshot {
            death_event_count: 2,
            ..snap.clone()
        };
        assert!(matches!(
            DamageableState::from_snapshot(&bad_death_count),
            Err(CombatError::InvalidSnapshot)
        ),);
        assert!(matches!(
            DamageableState::new(Fixed::ZERO, Fixed::ONE, ArmorId::ArmorDefault),
            Err(CombatError::InvalidHealth)
        ),);
        assert!(matches!(
            DamageableState::new(Fixed::from_raw(-1), Fixed::ONE, ArmorId::ArmorDefault),
            Err(CombatError::InvalidHealth)
        ),);
    }

    #[test]
    fn default_armor_table_and_rules_match_known_values() {
        let table = default_armor_table();
        let expected_rows: [[i32; 8]; 10] = [
            [
                65_536, 65_536, 65_536, 65_536, 65_536, 65_536, 65_536, 65_536,
            ],
            [42_598, 52_429, 22_938, 16_384, 13_107, 0, 16_384, 0],
            [49_152, 62_259, 39_322, 19_661, 16_384, 0, 19_661, 0],
            [22_938, 65_536, 98_304, 78_643, 0, 85_197, 65_536, 131_072],
            [26_214, 52_429, 52_429, 45_875, 0, 32_768, 42_598, 58_982],
            [55_706, 58_982, 26_214, 26_214, 65_536, 0, 22_938, 0],
            [65_536, 62_259, 39_322, 42_598, 65_536, 0, 32_768, 0],
            [65_536, 55_706, 26_214, 22_938, 65_536, 0, 16_384, 0],
            [55_706, 49_152, 16_384, 13_107, 65_536, 0, 9_830, 0],
            [78_643, 58_982, 13_107, 72_090, 65_536, 0, 19_661, 0],
        ];
        for (armor, expected) in ArmorId::ALL.into_iter().zip(expected_rows) {
            let profile = table.get(armor);
            for (dt, raw) in DamageType::ALL.into_iter().zip(expected) {
                assert_eq!(profile.multiplier(dt).to_raw(), raw);
            }
        }

        let rules = default_damage_rules();
        assert_eq!(rules.hazmat_target_kind, UnitKindClass::Infantry);
        assert_eq!(rules.hazmat_poison_armor_override, Fixed::ZERO);
        assert_eq!(rules.hazmat_flame_mult.to_raw(), 32_768);
        assert_eq!(rules.composite_target_kind, UnitKindClass::Vehicle);
        assert_eq!(rules.composite_taken_mult.to_raw(), 52_429);
        assert_eq!(rules.type_bonus_damage_type, DamageType::ArmorPiercing);
        assert_eq!(rules.type_bonus_mult.to_raw(), 81_920);
        assert_eq!(
            rules.veterancy_mults.map(Fixed::to_raw),
            [65_536, 72_090, 78_643, 85_197]
        );
        assert_eq!(rules.cohesion_squad_mult.to_raw(), 78_643);
        assert_eq!(rules.cohesion_iron_mult.to_raw(), 88_474);

        // Sniper vs ArmorInfantry: 2x (160 * 131_072 = 20_971_520)
        let sniper = input_with(DamageType::Sniper, 10_485_760, UnitKindClass::Infantry);
        assert_eq!(
            resolve_damage(&sniper, table.get(ArmorId::ArmorInfantry), &rules).to_raw(),
            20_971_520
        );
        // Laser vs ArmorInfantry: 0x
        let laser = input_with(DamageType::Laser, 1_638_400, UnitKindClass::Infantry);
        assert_eq!(
            resolve_damage(&laser, table.get(ArmorId::ArmorInfantry), &rules).to_raw(),
            0
        );
        // ArmorPiercing vs ArmorVehicleHeavy: 0.85x (68 * 55_706 = 3_788_008)
        let ap = input_with(DamageType::ArmorPiercing, 4_456_448, UnitKindClass::Vehicle);
        assert_eq!(
            resolve_damage(&ap, table.get(ArmorId::ArmorVehicleHeavy), &rules).to_raw(),
            3_788_008
        );
    }
}
