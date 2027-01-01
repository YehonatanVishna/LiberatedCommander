// SPDX-License-Identifier: GPL-3.0-or-later
//! Static 35-weapon catalog, range/domain helpers, and generation-owned weapon columns.

use lc_math::{CanonicalWriter, Fixed, FixedVec2};
use serde::{Deserialize, Serialize};

use crate::combat::{DamageType, UnitKindClass};
use crate::entity::{EntityArena, EntityId, MAX_ENTITY_SLOTS};

pub const WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION: u32 = 1;
pub const WEAPON_PROFILE_COUNT: usize = 35;
pub const WEAPON_SLOT_COUNT: usize = 3;
/// Range adjustment in raw Q16.16 units (2 * 65536 + 32768).
pub const WEAPON_RANGE_ADJUSTMENT_RAW: i32 = 163_840;
pub const WEAPON_RANGE_ADJUSTMENT: Fixed = Fixed::from_raw(WEAPON_RANGE_ADJUSTMENT_RAW);

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WeaponSlotIndex {
    Primary = 0,
    Secondary = 1,
    Tertiary = 2,
}

impl WeaponSlotIndex {
    pub const ALL: [Self; WEAPON_SLOT_COUNT] = [Self::Primary, Self::Secondary, Self::Tertiary];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn code(self) -> u8 {
        self as u8
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Primary),
            1 => Some(Self::Secondary),
            2 => Some(Self::Tertiary),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Primary => "PRIMARY",
            Self::Secondary => "SECONDARY",
            Self::Tertiary => "TERTIARY",
        }
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ProjectileKind {
    TankShell = 0,
    MissileSmall = 1,
    MissileHeavy = 2,
    Bomb = 3,
}

impl ProjectileKind {
    pub const ALL: [Self; 4] = [
        Self::TankShell,
        Self::MissileSmall,
        Self::MissileHeavy,
        Self::Bomb,
    ];

    pub const fn code(self) -> u8 {
        self as u8
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::TankShell),
            1 => Some(Self::MissileSmall),
            2 => Some(Self::MissileHeavy),
            3 => Some(Self::Bomb),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::TankShell => "Proj_TankShell",
            Self::MissileSmall => "Proj_MissileSmall",
            Self::MissileHeavy => "Proj_MissileHeavy",
            Self::Bomb => "Proj_Bomb",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WeaponKind {
    VehicleCrashesIntoBuildingWeapon = 0,
    VehicleCrashesIntoNonBuildingWeapon = 1,
    WepCoalitionAt = 2,
    WepCoalitionAirMissile = 3,
    WepCoalitionBomb = 4,
    WepCoalitionCannon = 5,
    WepCoalitionFb = 6,
    WepCoalitionHeavyCannon = 7,
    WepCoalitionHeliMissile = 8,
    WepCoalitionMg = 9,
    WepCoalitionRifle = 10,
    WepCoalitionSam = 11,
    WepCoalitionSniper = 12,
    WepCoalitionTomahawk = 13,
    WepInsurgentBuggyRocket = 14,
    WepInsurgentCannon = 15,
    WepInsurgentChem = 16,
    WepInsurgentHeavyCannon = 17,
    WepInsurgentMg = 18,
    WepInsurgentQuad = 19,
    WepInsurgentRpg = 20,
    WepInsurgentRifle = 21,
    WepInsurgentScud = 22,
    WepInsurgentSniper = 23,
    WepInsurgentStinger = 24,
    WepInsurgentTrap = 25,
    WepSyndicateAt = 26,
    WepSyndicateAirMissile = 27,
    WepSyndicateArtillery = 28,
    WepSyndicateCannon = 29,
    WepSyndicateDualCannon = 30,
    WepSyndicateEmp = 31,
    WepSyndicateFlame = 32,
    WepSyndicateGatling = 33,
    WepSyndicateRifle = 34,
}

impl WeaponKind {
    pub const ALL: [Self; WEAPON_PROFILE_COUNT] = [
        Self::VehicleCrashesIntoBuildingWeapon,
        Self::VehicleCrashesIntoNonBuildingWeapon,
        Self::WepCoalitionAt,
        Self::WepCoalitionAirMissile,
        Self::WepCoalitionBomb,
        Self::WepCoalitionCannon,
        Self::WepCoalitionFb,
        Self::WepCoalitionHeavyCannon,
        Self::WepCoalitionHeliMissile,
        Self::WepCoalitionMg,
        Self::WepCoalitionRifle,
        Self::WepCoalitionSam,
        Self::WepCoalitionSniper,
        Self::WepCoalitionTomahawk,
        Self::WepInsurgentBuggyRocket,
        Self::WepInsurgentCannon,
        Self::WepInsurgentChem,
        Self::WepInsurgentHeavyCannon,
        Self::WepInsurgentMg,
        Self::WepInsurgentQuad,
        Self::WepInsurgentRpg,
        Self::WepInsurgentRifle,
        Self::WepInsurgentScud,
        Self::WepInsurgentSniper,
        Self::WepInsurgentStinger,
        Self::WepInsurgentTrap,
        Self::WepSyndicateAt,
        Self::WepSyndicateAirMissile,
        Self::WepSyndicateArtillery,
        Self::WepSyndicateCannon,
        Self::WepSyndicateDualCannon,
        Self::WepSyndicateEmp,
        Self::WepSyndicateFlame,
        Self::WepSyndicateGatling,
        Self::WepSyndicateRifle,
    ];

    pub const fn code(self) -> u8 {
        self as u8
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::VehicleCrashesIntoBuildingWeapon),
            1 => Some(Self::VehicleCrashesIntoNonBuildingWeapon),
            2 => Some(Self::WepCoalitionAt),
            3 => Some(Self::WepCoalitionAirMissile),
            4 => Some(Self::WepCoalitionBomb),
            5 => Some(Self::WepCoalitionCannon),
            6 => Some(Self::WepCoalitionFb),
            7 => Some(Self::WepCoalitionHeavyCannon),
            8 => Some(Self::WepCoalitionHeliMissile),
            9 => Some(Self::WepCoalitionMg),
            10 => Some(Self::WepCoalitionRifle),
            11 => Some(Self::WepCoalitionSam),
            12 => Some(Self::WepCoalitionSniper),
            13 => Some(Self::WepCoalitionTomahawk),
            14 => Some(Self::WepInsurgentBuggyRocket),
            15 => Some(Self::WepInsurgentCannon),
            16 => Some(Self::WepInsurgentChem),
            17 => Some(Self::WepInsurgentHeavyCannon),
            18 => Some(Self::WepInsurgentMg),
            19 => Some(Self::WepInsurgentQuad),
            20 => Some(Self::WepInsurgentRpg),
            21 => Some(Self::WepInsurgentRifle),
            22 => Some(Self::WepInsurgentScud),
            23 => Some(Self::WepInsurgentSniper),
            24 => Some(Self::WepInsurgentStinger),
            25 => Some(Self::WepInsurgentTrap),
            26 => Some(Self::WepSyndicateAt),
            27 => Some(Self::WepSyndicateAirMissile),
            28 => Some(Self::WepSyndicateArtillery),
            29 => Some(Self::WepSyndicateCannon),
            30 => Some(Self::WepSyndicateDualCannon),
            31 => Some(Self::WepSyndicateEmp),
            32 => Some(Self::WepSyndicateFlame),
            33 => Some(Self::WepSyndicateGatling),
            34 => Some(Self::WepSyndicateRifle),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::VehicleCrashesIntoBuildingWeapon => "VehicleCrashesIntoBuildingWeapon",
            Self::VehicleCrashesIntoNonBuildingWeapon => "VehicleCrashesIntoNonBuildingWeapon",
            Self::WepCoalitionAt => "Wep_CoalitionAT",
            Self::WepCoalitionAirMissile => "Wep_CoalitionAirMissile",
            Self::WepCoalitionBomb => "Wep_CoalitionBomb",
            Self::WepCoalitionCannon => "Wep_CoalitionCannon",
            Self::WepCoalitionFb => "Wep_CoalitionFB",
            Self::WepCoalitionHeavyCannon => "Wep_CoalitionHeavyCannon",
            Self::WepCoalitionHeliMissile => "Wep_CoalitionHeliMissile",
            Self::WepCoalitionMg => "Wep_CoalitionMG",
            Self::WepCoalitionRifle => "Wep_CoalitionRifle",
            Self::WepCoalitionSam => "Wep_CoalitionSAM",
            Self::WepCoalitionSniper => "Wep_CoalitionSniper",
            Self::WepCoalitionTomahawk => "Wep_CoalitionTomahawk",
            Self::WepInsurgentBuggyRocket => "Wep_InsurgentBuggyRocket",
            Self::WepInsurgentCannon => "Wep_InsurgentCannon",
            Self::WepInsurgentChem => "Wep_InsurgentChem",
            Self::WepInsurgentHeavyCannon => "Wep_InsurgentHeavyCannon",
            Self::WepInsurgentMg => "Wep_InsurgentMG",
            Self::WepInsurgentQuad => "Wep_InsurgentQuad",
            Self::WepInsurgentRpg => "Wep_InsurgentRPG",
            Self::WepInsurgentRifle => "Wep_InsurgentRifle",
            Self::WepInsurgentScud => "Wep_InsurgentScud",
            Self::WepInsurgentSniper => "Wep_InsurgentSniper",
            Self::WepInsurgentStinger => "Wep_InsurgentStinger",
            Self::WepInsurgentTrap => "Wep_InsurgentTrap",
            Self::WepSyndicateAt => "Wep_SyndicateAT",
            Self::WepSyndicateAirMissile => "Wep_SyndicateAirMissile",
            Self::WepSyndicateArtillery => "Wep_SyndicateArtillery",
            Self::WepSyndicateCannon => "Wep_SyndicateCannon",
            Self::WepSyndicateDualCannon => "Wep_SyndicateDualCannon",
            Self::WepSyndicateEmp => "Wep_SyndicateEMP",
            Self::WepSyndicateFlame => "Wep_SyndicateFlame",
            Self::WepSyndicateGatling => "Wep_SyndicateGatling",
            Self::WepSyndicateRifle => "Wep_SyndicateRifle",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    pub fn profile(self) -> &'static WeaponProfile {
        match self {
            Self::VehicleCrashesIntoBuildingWeapon => &WEAPON_PROFILES[0],
            Self::VehicleCrashesIntoNonBuildingWeapon => &WEAPON_PROFILES[1],
            Self::WepCoalitionAt => &WEAPON_PROFILES[2],
            Self::WepCoalitionAirMissile => &WEAPON_PROFILES[3],
            Self::WepCoalitionBomb => &WEAPON_PROFILES[4],
            Self::WepCoalitionCannon => &WEAPON_PROFILES[5],
            Self::WepCoalitionFb => &WEAPON_PROFILES[6],
            Self::WepCoalitionHeavyCannon => &WEAPON_PROFILES[7],
            Self::WepCoalitionHeliMissile => &WEAPON_PROFILES[8],
            Self::WepCoalitionMg => &WEAPON_PROFILES[9],
            Self::WepCoalitionRifle => &WEAPON_PROFILES[10],
            Self::WepCoalitionSam => &WEAPON_PROFILES[11],
            Self::WepCoalitionSniper => &WEAPON_PROFILES[12],
            Self::WepCoalitionTomahawk => &WEAPON_PROFILES[13],
            Self::WepInsurgentBuggyRocket => &WEAPON_PROFILES[14],
            Self::WepInsurgentCannon => &WEAPON_PROFILES[15],
            Self::WepInsurgentChem => &WEAPON_PROFILES[16],
            Self::WepInsurgentHeavyCannon => &WEAPON_PROFILES[17],
            Self::WepInsurgentMg => &WEAPON_PROFILES[18],
            Self::WepInsurgentQuad => &WEAPON_PROFILES[19],
            Self::WepInsurgentRpg => &WEAPON_PROFILES[20],
            Self::WepInsurgentRifle => &WEAPON_PROFILES[21],
            Self::WepInsurgentScud => &WEAPON_PROFILES[22],
            Self::WepInsurgentSniper => &WEAPON_PROFILES[23],
            Self::WepInsurgentStinger => &WEAPON_PROFILES[24],
            Self::WepInsurgentTrap => &WEAPON_PROFILES[25],
            Self::WepSyndicateAt => &WEAPON_PROFILES[26],
            Self::WepSyndicateAirMissile => &WEAPON_PROFILES[27],
            Self::WepSyndicateArtillery => &WEAPON_PROFILES[28],
            Self::WepSyndicateCannon => &WEAPON_PROFILES[29],
            Self::WepSyndicateDualCannon => &WEAPON_PROFILES[30],
            Self::WepSyndicateEmp => &WEAPON_PROFILES[31],
            Self::WepSyndicateFlame => &WEAPON_PROFILES[32],
            Self::WepSyndicateGatling => &WEAPON_PROFILES[33],
            Self::WepSyndicateRifle => &WEAPON_PROFILES[34],
        }
    }
}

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

const fn make_profile(
    kind: WeaponKind,
    damage_type: DamageType,
    stats: (i32, i32, i32, i32, i32),
    projectile: Option<ProjectileKind>,
    timing: (u32, u32, u32),
    domains: (bool, bool, bool),
) -> WeaponProfile {
    WeaponProfile {
        kind,
        damage: Fixed::from_raw(stats.0),
        damage_radius: Fixed::from_raw(stats.1),
        damage_type,
        attack_range: Fixed::from_raw(stats.2),
        min_range: Fixed::from_raw(stats.3),
        weapon_speed_per_tick: Fixed::from_raw(stats.4),
        hitscan: projectile.is_none(),
        projectile,
        delay_ticks: timing.0,
        clip_size: timing.1,
        clip_reload_ticks: timing.2,
        anti_ground: domains.0,
        anti_airborne_infantry: domains.1,
        anti_airborne_vehicle: domains.2,
    }
}

pub const WEAPON_PROFILES: [WeaponProfile; WEAPON_PROFILE_COUNT] = [
    make_profile(
        WeaponKind::VehicleCrashesIntoBuildingWeapon,
        DamageType::Explosion,
        (5_242_880, 1_048_576, 0, 0, i32::MAX),
        None,
        (3, 0, 0),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::VehicleCrashesIntoNonBuildingWeapon,
        DamageType::Explosion,
        (3_932_160, 786_432, 0, 0, i32::MAX),
        None,
        (3, 0, 0),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepCoalitionAt,
        DamageType::ArmorPiercing,
        (3_604_480, 524_288, 12_779_520, 0, 655_360),
        Some(ProjectileKind::MissileSmall),
        (60, 0, 0),
        (true, true, true),
    ),
    make_profile(
        WeaponKind::WepCoalitionAirMissile,
        DamageType::ArmorPiercing,
        (5_570_560, 1_048_576, 17_039_360, 0, 917_504),
        Some(ProjectileKind::MissileSmall),
        (54, 2, 120),
        (true, true, true),
    ),
    make_profile(
        WeaponKind::WepCoalitionBomb,
        DamageType::Explosion,
        (14_417_920, 3_407_872, 14_417_920, 0, 611_669),
        Some(ProjectileKind::Bomb),
        (135, 1, 180),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepCoalitionCannon,
        DamageType::ArmorPiercing,
        (4_456_448, 524_288, 11_468_800, 0, 917_504),
        Some(ProjectileKind::TankShell),
        (48, 0, 0),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepCoalitionFb,
        DamageType::Explosion,
        (4_915_200, 1_441_792, 17_039_360, 0, 742_741),
        Some(ProjectileKind::TankShell),
        (63, 0, 0),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepCoalitionHeavyCannon,
        DamageType::ArmorPiercing,
        (6_029_312, 655_360, 12_451_840, 0, 961_195),
        Some(ProjectileKind::TankShell),
        (53, 0, 0),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepCoalitionHeliMissile,
        DamageType::ArmorPiercing,
        (3_407_872, 655_360, 13_762_560, 0, 786_432),
        Some(ProjectileKind::MissileSmall),
        (36, 4, 90),
        (true, true, true),
    ),
    make_profile(
        WeaponKind::WepCoalitionMg,
        DamageType::SmallArms,
        (1_179_648, 0, 12_124_160, 0, i32::MAX),
        None,
        (7, 10, 30),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepCoalitionRifle,
        DamageType::SmallArms,
        (917_504, 0, 9_830_400, 0, i32::MAX),
        None,
        (10, 6, 27),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepCoalitionSam,
        DamageType::ArmorPiercing,
        (4_259_840, 655_360, 18_022_400, 0, 830_123),
        Some(ProjectileKind::MissileSmall),
        (45, 0, 0),
        (true, true, true),
    ),
    make_profile(
        WeaponKind::WepCoalitionSniper,
        DamageType::Sniper,
        (10_485_760, 0, 19_660_800, 0, i32::MAX),
        None,
        (66, 0, 0),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepCoalitionTomahawk,
        DamageType::Explosion,
        (11_796_480, 3_145_728, 27_525_120, 5_898_240, 567_979),
        Some(ProjectileKind::MissileHeavy),
        (126, 0, 0),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepInsurgentBuggyRocket,
        DamageType::Explosion,
        (2_752_512, 1_179_648, 20_971_520, 3_932_160, 677_205),
        Some(ProjectileKind::MissileSmall),
        (78, 4, 96),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepInsurgentCannon,
        DamageType::ArmorPiercing,
        (3_538_944, 393_216, 10_813_440, 0, 873_813),
        Some(ProjectileKind::TankShell),
        (45, 0, 0),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepInsurgentChem,
        DamageType::Poison,
        (4_587_520, 2_752_512, 19_005_440, 0, 524_288),
        Some(ProjectileKind::TankShell),
        (96, 0, 0),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepInsurgentHeavyCannon,
        DamageType::ArmorPiercing,
        (5_767_168, 786_432, 12_124_160, 0, 939_349),
        Some(ProjectileKind::TankShell),
        (53, 0, 0),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepInsurgentMg,
        DamageType::SmallArms,
        (1_114_112, 0, 11_796_480, 0, i32::MAX),
        None,
        (6, 12, 30),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepInsurgentQuad,
        DamageType::SmallArms,
        (1_441_792, 393_216, 14_090_240, 0, i32::MAX),
        None,
        (6, 0, 0),
        (true, true, true),
    ),
    make_profile(
        WeaponKind::WepInsurgentRpg,
        DamageType::ArmorPiercing,
        (3_276_800, 524_288, 12_124_160, 0, 633_515),
        Some(ProjectileKind::MissileSmall),
        (59, 0, 0),
        (true, true, true),
    ),
    make_profile(
        WeaponKind::WepInsurgentRifle,
        DamageType::SmallArms,
        (720_896, 0, 9_175_040, 0, i32::MAX),
        None,
        (8, 6, 24),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepInsurgentScud,
        DamageType::Explosion,
        (12_779_520, 3_801_088, 26_214_400, 6_225_920, 546_133),
        Some(ProjectileKind::MissileHeavy),
        (132, 0, 0),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepInsurgentSniper,
        DamageType::Sniper,
        (9_502_720, 0, 19_005_440, 0, i32::MAX),
        None,
        (69, 0, 0),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepInsurgentStinger,
        DamageType::ArmorPiercing,
        (3_670_016, 655_360, 17_367_040, 0, 830_123),
        Some(ProjectileKind::MissileSmall),
        (44, 0, 0),
        (true, true, true),
    ),
    make_profile(
        WeaponKind::WepInsurgentTrap,
        DamageType::Explosion,
        (15_728_640, 3_670_016, 1_966_080, 0, i32::MAX),
        None,
        (150, 0, 0),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepSyndicateAt,
        DamageType::ArmorPiercing,
        (3_407_872, 524_288, 12_451_840, 0, 655_360),
        Some(ProjectileKind::MissileSmall),
        (57, 0, 0),
        (true, true, true),
    ),
    make_profile(
        WeaponKind::WepSyndicateAirMissile,
        DamageType::Explosion,
        (4_915_200, 1_179_648, 16_384_000, 0, 917_504),
        Some(ProjectileKind::MissileSmall),
        (48, 2, 120),
        (true, true, true),
    ),
    make_profile(
        WeaponKind::WepSyndicateArtillery,
        DamageType::Explosion,
        (10_485_760, 3_670_016, 24_903_680, 5_570_560, 524_288),
        Some(ProjectileKind::TankShell),
        (114, 0, 0),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepSyndicateCannon,
        DamageType::ArmorPiercing,
        (4_063_232, 524_288, 11_141_120, 0, 917_504),
        Some(ProjectileKind::TankShell),
        (47, 0, 0),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepSyndicateDualCannon,
        DamageType::ArmorPiercing,
        (9_502_720, 1_179_648, 13_107_200, 0, 983_040),
        Some(ProjectileKind::TankShell),
        (59, 0, 0),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepSyndicateEmp,
        DamageType::Laser,
        (1_638_400, 1_441_792, 11_796_480, 0, i32::MAX),
        None,
        (54, 0, 0),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepSyndicateFlame,
        DamageType::Flame,
        (2_490_368, 1_835_008, 7_864_320, 0, i32::MAX),
        None,
        (14, 0, 0),
        (true, false, false),
    ),
    make_profile(
        WeaponKind::WepSyndicateGatling,
        DamageType::Gattling,
        (1_310_720, 262_144, 13_762_560, 0, i32::MAX),
        None,
        (5, 0, 0),
        (true, true, true),
    ),
    make_profile(
        WeaponKind::WepSyndicateRifle,
        DamageType::SmallArms,
        (786_432, 0, 9_502_720, 0, i32::MAX),
        None,
        (9, 6, 26),
        (true, false, false),
    ),
];

impl WeaponProfile {
    pub fn effective_max_range(&self) -> Fixed {
        self.attack_range
            .saturating_sub(WEAPON_RANGE_ADJUSTMENT)
            .max(Fixed::ZERO)
    }

    pub fn effective_min_range(&self) -> Fixed {
        self.min_range
            .saturating_sub(WEAPON_RANGE_ADJUSTMENT)
            .max(Fixed::ZERO)
    }

    pub const fn can_target_domain(
        &self,
        target_airborne: bool,
        target_kind: UnitKindClass,
    ) -> bool {
        if !target_airborne {
            self.anti_ground
        } else if matches!(target_kind, UnitKindClass::Infantry | UnitKindClass::Hero) {
            self.anti_airborne_infantry
        } else {
            self.anti_airborne_vehicle
        }
    }

    pub fn is_in_range_edge_2d(
        &self,
        center_dist_2d: Fixed,
        shooter_radius: Fixed,
        target_radius: Fixed,
    ) -> bool {
        if center_dist_2d < Fixed::ZERO {
            return false;
        }
        let sr = shooter_radius.max(Fixed::ZERO).to_raw();
        let tr = target_radius.max(Fixed::ZERO).to_raw();
        let edge_raw = (i64::from(center_dist_2d.to_raw()) - i64::from(sr) - i64::from(tr)).max(0);
        i64::from(self.effective_min_range().to_raw()) <= edge_raw
            && edge_raw <= i64::from(self.effective_max_range().to_raw())
    }

    pub fn is_position_in_range(
        &self,
        shooter_pos: FixedVec2,
        shooter_radius: Fixed,
        target_pos: FixedVec2,
        target_radius: Fixed,
    ) -> bool {
        let dist_sq = u128::try_from(shooter_pos.dist_sq_q32(target_pos)).unwrap_or(0);
        let sr = u128::try_from(shooter_radius.max(Fixed::ZERO).to_raw()).unwrap_or(0);
        let tr = u128::try_from(target_radius.max(Fixed::ZERO).to_raw()).unwrap_or(0);
        let radii = sr.saturating_add(tr);
        let max_eff = u128::try_from(self.effective_max_range().to_raw()).unwrap_or(0);
        let max_sum = max_eff.saturating_add(radii);
        if dist_sq > max_sum.saturating_mul(max_sum) {
            return false;
        }
        let min_eff = u128::try_from(self.effective_min_range().to_raw()).unwrap_or(0);
        if min_eff > 0 {
            let min_sum = min_eff.saturating_add(radii);
            if dist_sq < min_sum.saturating_mul(min_sum) {
                return false;
            }
        }
        true
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WeaponError {
    Desynchronized,
    InvalidEntity,
    AlreadyAttached,
    EmptyWeaponSet,
    InvalidSlotState,
    InvalidSnapshot,
}

impl std::fmt::Display for WeaponError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Desynchronized => write!(f, "weapon columns are out of sync with arena"),
            Self::InvalidEntity => write!(f, "weapon entity is not alive or not attached"),
            Self::AlreadyAttached => write!(f, "weapon set already attached to entity"),
            Self::EmptyWeaponSet => write!(f, "weapon set must contain at least one slot"),
            Self::InvalidSlotState => write!(f, "invalid weapon slot clip or cooldown state"),
            Self::InvalidSnapshot => write!(f, "invalid weapon columns snapshot"),
        }
    }
}

impl std::error::Error for WeaponError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponSlotState {
    weapon: WeaponKind,
    ammo_in_clip: u32,
    cooldown_ticks: u32,
    reloading: bool,
}

impl WeaponSlotState {
    pub fn new(weapon: WeaponKind) -> Self {
        Self {
            weapon,
            ammo_in_clip: weapon.profile().clip_size,
            cooldown_ticks: 0,
            reloading: false,
        }
    }

    pub fn from_parts(
        weapon: WeaponKind,
        ammo_in_clip: u32,
        cooldown_ticks: u32,
        reloading: bool,
    ) -> Result<Self, WeaponError> {
        let profile = weapon.profile();
        let valid = if profile.clip_size == 0 {
            ammo_in_clip == 0 && !reloading && cooldown_ticks <= profile.delay_ticks
        } else if reloading {
            ammo_in_clip == 0
                && profile.clip_reload_ticks > 0
                && (1..=profile.clip_reload_ticks).contains(&cooldown_ticks)
        } else {
            (1..=profile.clip_size).contains(&ammo_in_clip) && cooldown_ticks <= profile.delay_ticks
        };
        if !valid {
            return Err(WeaponError::InvalidSlotState);
        }
        Ok(Self {
            weapon,
            ammo_in_clip,
            cooldown_ticks,
            reloading,
        })
    }

    pub const fn weapon(&self) -> WeaponKind {
        self.weapon
    }

    pub const fn ammo_in_clip(&self) -> u32 {
        self.ammo_in_clip
    }

    pub const fn cooldown_ticks(&self) -> u32 {
        self.cooldown_ticks
    }

    pub const fn is_reloading(&self) -> bool {
        self.reloading
    }

    pub const fn is_ready(&self) -> bool {
        self.cooldown_ticks == 0
    }

    pub fn try_fire(&mut self) -> bool {
        if self.cooldown_ticks > 0 {
            return false;
        }
        let profile = self.weapon.profile();
        if profile.clip_size == 0 {
            self.cooldown_ticks = profile.delay_ticks;
            self.reloading = false;
            return true;
        }
        self.ammo_in_clip = self.ammo_in_clip.saturating_sub(1);
        if self.ammo_in_clip == 0 {
            if profile.clip_reload_ticks > 0 {
                self.cooldown_ticks = profile.clip_reload_ticks;
                self.reloading = true;
            } else {
                self.ammo_in_clip = profile.clip_size;
                self.cooldown_ticks = profile.delay_ticks;
                self.reloading = false;
            }
        } else {
            self.cooldown_ticks = profile.delay_ticks;
            self.reloading = false;
        }
        true
    }

    pub fn tick_cooldown(&mut self) {
        if self.cooldown_ticks > 0 {
            self.cooldown_ticks -= 1;
            if self.cooldown_ticks == 0 && self.reloading {
                self.ammo_in_clip = self.weapon.profile().clip_size;
                self.reloading = false;
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponSetState {
    slots: [Option<WeaponSlotState>; WEAPON_SLOT_COUNT],
}

impl WeaponSetState {
    pub fn primary(weapon: WeaponKind) -> Self {
        Self {
            slots: [Some(WeaponSlotState::new(weapon)), None, None],
        }
    }

    pub fn from_slots(
        slots: [Option<WeaponSlotState>; WEAPON_SLOT_COUNT],
    ) -> Result<Self, WeaponError> {
        if slots.iter().all(Option::is_none) {
            return Err(WeaponError::EmptyWeaponSet);
        }
        Ok(Self { slots })
    }

    pub fn slot(&self, idx: WeaponSlotIndex) -> Option<&WeaponSlotState> {
        self.slots.get(idx.index()).and_then(Option::as_ref)
    }

    pub fn slot_mut(&mut self, idx: WeaponSlotIndex) -> Option<&mut WeaponSlotState> {
        self.slots.get_mut(idx.index()).and_then(Option::as_mut)
    }

    pub const fn slots(&self) -> &[Option<WeaponSlotState>; WEAPON_SLOT_COUNT] {
        &self.slots
    }

    pub fn is_slot_ready(&self, idx: WeaponSlotIndex) -> bool {
        self.slot(idx).is_some_and(WeaponSlotState::is_ready)
    }

    pub fn try_fire(&mut self, idx: WeaponSlotIndex) -> bool {
        self.slot_mut(idx).is_some_and(WeaponSlotState::try_fire)
    }

    pub fn tick_cooldowns(&mut self) {
        for idx in WeaponSlotIndex::ALL {
            if let Some(slot) = self.slot_mut(idx) {
                slot.tick_cooldown();
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WeaponEntry {
    owner: EntityId,
    set: WeaponSetState,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WeaponColumns {
    slots: Vec<Option<WeaponEntry>>,
}

impl WeaponColumns {
    pub const fn new() -> Self {
        Self { slots: Vec::new() }
    }

    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    pub fn live_count(&self) -> usize {
        self.slots.iter().filter(|slot| slot.is_some()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.live_count() == 0
    }

    pub fn attach(
        &mut self,
        arena: &EntityArena,
        id: EntityId,
        set: WeaponSetState,
    ) -> Result<(), WeaponError> {
        if self.slots.len() > arena.slot_count() {
            return Err(WeaponError::Desynchronized);
        }
        if !arena.is_alive(id) {
            return Err(WeaponError::InvalidEntity);
        }
        let slot_idx = usize::try_from(id.slot()).map_err(|_| WeaponError::InvalidEntity)?;
        if slot_idx >= arena.slot_count() {
            return Err(WeaponError::InvalidEntity);
        }
        let already_attached = matches!(
            self.slots.get(slot_idx),
            Some(Some(existing)) if existing.owner == id
        );
        if already_attached {
            return Err(WeaponError::AlreadyAttached);
        }
        if self.slots.len() < arena.slot_count() {
            self.slots.resize(arena.slot_count(), None);
        }
        let Some(slot) = self.slots.get_mut(slot_idx) else {
            return Err(WeaponError::InvalidEntity);
        };
        *slot = Some(WeaponEntry { owner: id, set });
        Ok(())
    }

    pub fn detach(&mut self, id: EntityId) -> bool {
        let Ok(slot_idx) = usize::try_from(id.slot()) else {
            return false;
        };
        let Some(entry) = self.slots.get_mut(slot_idx) else {
            return false;
        };
        let matches_owner = matches!(entry.as_ref(), Some(existing) if existing.owner == id);
        if matches_owner {
            *entry = None;
            true
        } else {
            false
        }
    }

    pub fn get(&self, arena: &EntityArena, id: EntityId) -> Option<&WeaponSetState> {
        if !arena.is_alive(id) {
            return None;
        }
        let slot_idx = usize::try_from(id.slot()).ok()?;
        match self.slots.get(slot_idx) {
            Some(Some(entry)) if entry.owner == id => Some(&entry.set),
            _ => None,
        }
    }

    pub fn try_fire(
        &mut self,
        arena: &EntityArena,
        id: EntityId,
        idx: WeaponSlotIndex,
    ) -> Result<bool, WeaponError> {
        if self.slots.len() > arena.slot_count() {
            return Err(WeaponError::Desynchronized);
        }
        if !arena.is_alive(id) {
            return Err(WeaponError::InvalidEntity);
        }
        let slot_idx = usize::try_from(id.slot()).map_err(|_| WeaponError::InvalidEntity)?;
        match self.slots.get_mut(slot_idx) {
            Some(Some(entry)) if entry.owner == id => Ok(entry.set.try_fire(idx)),
            _ => Err(WeaponError::InvalidEntity),
        }
    }

    pub fn tick_all_cooldowns(&mut self, arena: &EntityArena) -> Result<u32, WeaponError> {
        if self.slots.len() != arena.slot_count() {
            return Err(WeaponError::Desynchronized);
        }
        let mut processed = 0_u32;
        for id in arena.iter_alive() {
            let slot_idx = usize::try_from(id.slot()).map_err(|_| WeaponError::Desynchronized)?;
            if let Some(Some(entry)) = self.slots.get_mut(slot_idx)
                && entry.owner == id
            {
                entry.set.tick_cooldowns();
                processed = processed.saturating_add(1);
            }
        }
        Ok(processed)
    }

    pub(crate) fn align_to_arena(&mut self, arena: &EntityArena) -> Result<(), WeaponError> {
        if self.slots.len() > arena.slot_count() {
            return Err(WeaponError::Desynchronized);
        }
        self.slots.resize(arena.slot_count(), None);
        Ok(())
    }

    pub fn to_snapshot(&self, arena: &EntityArena) -> WeaponColumnsSnapshot {
        let mut slots: Vec<Option<WeaponEntitySlotSnapshot>> = self
            .slots
            .iter()
            .map(|entry| {
                entry.as_ref().map(|e| WeaponEntitySlotSnapshot {
                    owner_generation: e.owner.generation(),
                    primary: e.set.slot(WeaponSlotIndex::Primary).map(slot_to_snapshot),
                    secondary: e.set.slot(WeaponSlotIndex::Secondary).map(slot_to_snapshot),
                    tertiary: e.set.slot(WeaponSlotIndex::Tertiary).map(slot_to_snapshot),
                })
            })
            .collect();
        let arena_slots = arena.slot_count();
        if slots.len() < arena_slots {
            slots.resize(arena_slots, None);
        }
        WeaponColumnsSnapshot {
            format_version: WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots,
        }
    }

    pub fn from_snapshot(
        arena: &EntityArena,
        snap: &WeaponColumnsSnapshot,
    ) -> Result<Self, WeaponError> {
        if snap.format_version != WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION {
            return Err(WeaponError::InvalidSnapshot);
        }
        if snap.slots.len() > MAX_ENTITY_SLOTS || snap.slots.len() != arena.slot_count() {
            return Err(WeaponError::InvalidSnapshot);
        }
        let arena_snap = arena.to_snapshot();
        let mut in_free = vec![false; arena_snap.slots.len()];
        for index in &arena_snap.free_list {
            if let Ok(slot_index) = usize::try_from(*index)
                && let Some(flag) = in_free.get_mut(slot_index)
            {
                *flag = true;
            }
        }
        let mut slots = Vec::with_capacity(snap.slots.len());
        for (idx, slot_snap) in snap.slots.iter().enumerate() {
            let Some(slot_snap) = slot_snap else {
                slots.push(None);
                continue;
            };
            let Some(arena_slot) = arena_snap.slots.get(idx) else {
                return Err(WeaponError::InvalidSnapshot);
            };
            if slot_snap.owner_generation == 0 || slot_snap.owner_generation > arena_slot.generation
            {
                return Err(WeaponError::InvalidSnapshot);
            }
            let is_reusable_dead = in_free.get(idx).copied().unwrap_or(false);
            if slot_snap.owner_generation == arena_slot.generation
                && !arena_slot.alive
                && is_reusable_dead
            {
                return Err(WeaponError::InvalidSnapshot);
            }
            let primary = slot_from_snapshot(slot_snap.primary.as_ref())?;
            let secondary = slot_from_snapshot(slot_snap.secondary.as_ref())?;
            let tertiary = slot_from_snapshot(slot_snap.tertiary.as_ref())?;
            let set = WeaponSetState::from_slots([primary, secondary, tertiary])
                .map_err(|_| WeaponError::InvalidSnapshot)?;
            let slot_u32 = u32::try_from(idx).map_err(|_| WeaponError::InvalidSnapshot)?;
            slots.push(Some(WeaponEntry {
                owner: EntityId::new(slot_u32, slot_snap.owner_generation),
                set,
            }));
        }
        Ok(Self { slots })
    }

    pub fn write_canonical(&self, arena: &EntityArena, w: &mut CanonicalWriter) {
        let slot_len = self.slots.len().max(arena.slot_count());
        w.write_u32(u32::try_from(slot_len).unwrap_or(u32::MAX));
        for idx in 0..slot_len {
            match self.slots.get(idx).and_then(Option::as_ref) {
                None => w.write_bool(false),
                Some(entry) => {
                    w.write_bool(true);
                    w.write_u32(entry.owner.generation());
                    for slot_idx in WeaponSlotIndex::ALL {
                        match entry.set.slot(slot_idx) {
                            None => w.write_bool(false),
                            Some(slot) => {
                                w.write_bool(true);
                                w.write_u8(slot.weapon.code());
                                w.write_u32(slot.ammo_in_clip);
                                w.write_u32(slot.cooldown_ticks);
                                w.write_bool(slot.reloading);
                            }
                        }
                    }
                }
            }
        }
    }
}

fn slot_to_snapshot(slot: &WeaponSlotState) -> WeaponSlotStateSnapshot {
    WeaponSlotStateSnapshot {
        weapon_code: slot.weapon.code(),
        ammo_in_clip: slot.ammo_in_clip,
        cooldown_ticks: slot.cooldown_ticks,
        reloading: slot.reloading,
    }
}

fn slot_from_snapshot(
    snap: Option<&WeaponSlotStateSnapshot>,
) -> Result<Option<WeaponSlotState>, WeaponError> {
    let Some(snap) = snap else {
        return Ok(None);
    };
    let kind = WeaponKind::from_code(snap.weapon_code).ok_or(WeaponError::InvalidSnapshot)?;
    WeaponSlotState::from_parts(kind, snap.ammo_in_clip, snap.cooldown_ticks, snap.reloading)
        .map(Some)
        .map_err(|_| WeaponError::InvalidSnapshot)
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{
        ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION, EntityArenaSnapshot, EntitySlotSnapshot,
    };

    fn alloc_ok(arena: &mut EntityArena) -> Result<EntityId, String> {
        arena.alloc().map_err(|e| e.to_string())
    }

    fn canonical_bytes(columns: &WeaponColumns, arena: &EntityArena) -> Vec<u8> {
        let mut writer = CanonicalWriter::new();
        columns.write_canonical(arena, &mut writer);
        writer.as_slice().to_vec()
    }

    fn entry_mut(
        snap: &mut WeaponColumnsSnapshot,
        idx: usize,
    ) -> Result<&mut WeaponEntitySlotSnapshot, String> {
        match snap.slots.get_mut(idx) {
            Some(Some(entry)) => Ok(entry),
            _ => Err(format!("missing weapon slot entry {idx}")),
        }
    }

    #[test]
    fn weapon_catalog_codes_names_and_key_stats_exact() -> Result<(), String> {
        assert_eq!(WEAPON_PROFILE_COUNT, 35);
        assert_eq!(WEAPON_SLOT_COUNT, 3);
        assert_eq!(WEAPON_RANGE_ADJUSTMENT_RAW, 163_840);
        assert_eq!(WEAPON_RANGE_ADJUSTMENT, Fixed::from_raw(163_840));
        assert_eq!(WeaponSlotIndex::ALL.len(), 3);
        for (idx, slot) in WeaponSlotIndex::ALL.iter().enumerate() {
            assert_eq!(slot.index(), idx);
            let code = u8::try_from(idx).map_err(|_| "slot index".to_string())?;
            assert_eq!(slot.code(), code);
            assert_eq!(WeaponSlotIndex::from_code(code), Some(*slot));
        }
        assert_eq!(WeaponSlotIndex::from_code(3), None);
        assert_eq!(WeaponSlotIndex::Primary.as_str(), "PRIMARY");
        assert_eq!(WeaponSlotIndex::Secondary.as_str(), "SECONDARY");
        assert_eq!(WeaponSlotIndex::Tertiary.as_str(), "TERTIARY");

        assert_eq!(ProjectileKind::ALL.len(), 4);
        let proj_names = [
            "Proj_TankShell",
            "Proj_MissileSmall",
            "Proj_MissileHeavy",
            "Proj_Bomb",
        ];
        for (idx, kind) in ProjectileKind::ALL.iter().enumerate() {
            let code = u8::try_from(idx).map_err(|_| "proj code".to_string())?;
            assert_eq!(kind.code(), code);
            assert_eq!(ProjectileKind::from_code(code), Some(*kind));
            assert_eq!(kind.name(), proj_names[idx]);
            assert_eq!(ProjectileKind::from_name(proj_names[idx]), Some(*kind));
        }
        assert_eq!(ProjectileKind::from_code(4), None);
        assert_eq!(ProjectileKind::from_name("Proj_Unknown"), None);

        type ExpectedRow = (
            u8,
            &'static str,
            i32,
            i32,
            DamageType,
            i32,
            i32,
            i32,
            bool,
            Option<ProjectileKind>,
            u32,
            u32,
            u32,
            bool,
            bool,
            bool,
        );
        let expected: [ExpectedRow; 35] = [
            (
                0,
                "VehicleCrashesIntoBuildingWeapon",
                5_242_880,
                1_048_576,
                DamageType::Explosion,
                0,
                0,
                2_147_483_647,
                true,
                None,
                3,
                0,
                0,
                true,
                false,
                false,
            ),
            (
                1,
                "VehicleCrashesIntoNonBuildingWeapon",
                3_932_160,
                786_432,
                DamageType::Explosion,
                0,
                0,
                2_147_483_647,
                true,
                None,
                3,
                0,
                0,
                true,
                false,
                false,
            ),
            (
                2,
                "Wep_CoalitionAT",
                3_604_480,
                524_288,
                DamageType::ArmorPiercing,
                12_779_520,
                0,
                655_360,
                false,
                Some(ProjectileKind::MissileSmall),
                60,
                0,
                0,
                true,
                true,
                true,
            ),
            (
                3,
                "Wep_CoalitionAirMissile",
                5_570_560,
                1_048_576,
                DamageType::ArmorPiercing,
                17_039_360,
                0,
                917_504,
                false,
                Some(ProjectileKind::MissileSmall),
                54,
                2,
                120,
                true,
                true,
                true,
            ),
            (
                4,
                "Wep_CoalitionBomb",
                14_417_920,
                3_407_872,
                DamageType::Explosion,
                14_417_920,
                0,
                611_669,
                false,
                Some(ProjectileKind::Bomb),
                135,
                1,
                180,
                true,
                false,
                false,
            ),
            (
                5,
                "Wep_CoalitionCannon",
                4_456_448,
                524_288,
                DamageType::ArmorPiercing,
                11_468_800,
                0,
                917_504,
                false,
                Some(ProjectileKind::TankShell),
                48,
                0,
                0,
                true,
                false,
                false,
            ),
            (
                6,
                "Wep_CoalitionFB",
                4_915_200,
                1_441_792,
                DamageType::Explosion,
                17_039_360,
                0,
                742_741,
                false,
                Some(ProjectileKind::TankShell),
                63,
                0,
                0,
                true,
                false,
                false,
            ),
            (
                7,
                "Wep_CoalitionHeavyCannon",
                6_029_312,
                655_360,
                DamageType::ArmorPiercing,
                12_451_840,
                0,
                961_195,
                false,
                Some(ProjectileKind::TankShell),
                53,
                0,
                0,
                true,
                false,
                false,
            ),
            (
                8,
                "Wep_CoalitionHeliMissile",
                3_407_872,
                655_360,
                DamageType::ArmorPiercing,
                13_762_560,
                0,
                786_432,
                false,
                Some(ProjectileKind::MissileSmall),
                36,
                4,
                90,
                true,
                true,
                true,
            ),
            (
                9,
                "Wep_CoalitionMG",
                1_179_648,
                0,
                DamageType::SmallArms,
                12_124_160,
                0,
                2_147_483_647,
                true,
                None,
                7,
                10,
                30,
                true,
                false,
                false,
            ),
            (
                10,
                "Wep_CoalitionRifle",
                917_504,
                0,
                DamageType::SmallArms,
                9_830_400,
                0,
                2_147_483_647,
                true,
                None,
                10,
                6,
                27,
                true,
                false,
                false,
            ),
            (
                11,
                "Wep_CoalitionSAM",
                4_259_840,
                655_360,
                DamageType::ArmorPiercing,
                18_022_400,
                0,
                830_123,
                false,
                Some(ProjectileKind::MissileSmall),
                45,
                0,
                0,
                true,
                true,
                true,
            ),
            (
                12,
                "Wep_CoalitionSniper",
                10_485_760,
                0,
                DamageType::Sniper,
                19_660_800,
                0,
                2_147_483_647,
                true,
                None,
                66,
                0,
                0,
                true,
                false,
                false,
            ),
            (
                13,
                "Wep_CoalitionTomahawk",
                11_796_480,
                3_145_728,
                DamageType::Explosion,
                27_525_120,
                5_898_240,
                567_979,
                false,
                Some(ProjectileKind::MissileHeavy),
                126,
                0,
                0,
                true,
                false,
                false,
            ),
            (
                14,
                "Wep_InsurgentBuggyRocket",
                2_752_512,
                1_179_648,
                DamageType::Explosion,
                20_971_520,
                3_932_160,
                677_205,
                false,
                Some(ProjectileKind::MissileSmall),
                78,
                4,
                96,
                true,
                false,
                false,
            ),
            (
                15,
                "Wep_InsurgentCannon",
                3_538_944,
                393_216,
                DamageType::ArmorPiercing,
                10_813_440,
                0,
                873_813,
                false,
                Some(ProjectileKind::TankShell),
                45,
                0,
                0,
                true,
                false,
                false,
            ),
            (
                16,
                "Wep_InsurgentChem",
                4_587_520,
                2_752_512,
                DamageType::Poison,
                19_005_440,
                0,
                524_288,
                false,
                Some(ProjectileKind::TankShell),
                96,
                0,
                0,
                true,
                false,
                false,
            ),
            (
                17,
                "Wep_InsurgentHeavyCannon",
                5_767_168,
                786_432,
                DamageType::ArmorPiercing,
                12_124_160,
                0,
                939_349,
                false,
                Some(ProjectileKind::TankShell),
                53,
                0,
                0,
                true,
                false,
                false,
            ),
            (
                18,
                "Wep_InsurgentMG",
                1_114_112,
                0,
                DamageType::SmallArms,
                11_796_480,
                0,
                2_147_483_647,
                true,
                None,
                6,
                12,
                30,
                true,
                false,
                false,
            ),
            (
                19,
                "Wep_InsurgentQuad",
                1_441_792,
                393_216,
                DamageType::SmallArms,
                14_090_240,
                0,
                2_147_483_647,
                true,
                None,
                6,
                0,
                0,
                true,
                true,
                true,
            ),
            (
                20,
                "Wep_InsurgentRPG",
                3_276_800,
                524_288,
                DamageType::ArmorPiercing,
                12_124_160,
                0,
                633_515,
                false,
                Some(ProjectileKind::MissileSmall),
                59,
                0,
                0,
                true,
                true,
                true,
            ),
            (
                21,
                "Wep_InsurgentRifle",
                720_896,
                0,
                DamageType::SmallArms,
                9_175_040,
                0,
                2_147_483_647,
                true,
                None,
                8,
                6,
                24,
                true,
                false,
                false,
            ),
            (
                22,
                "Wep_InsurgentScud",
                12_779_520,
                3_801_088,
                DamageType::Explosion,
                26_214_400,
                6_225_920,
                546_133,
                false,
                Some(ProjectileKind::MissileHeavy),
                132,
                0,
                0,
                true,
                false,
                false,
            ),
            (
                23,
                "Wep_InsurgentSniper",
                9_502_720,
                0,
                DamageType::Sniper,
                19_005_440,
                0,
                2_147_483_647,
                true,
                None,
                69,
                0,
                0,
                true,
                false,
                false,
            ),
            (
                24,
                "Wep_InsurgentStinger",
                3_670_016,
                655_360,
                DamageType::ArmorPiercing,
                17_367_040,
                0,
                830_123,
                false,
                Some(ProjectileKind::MissileSmall),
                44,
                0,
                0,
                true,
                true,
                true,
            ),
            (
                25,
                "Wep_InsurgentTrap",
                15_728_640,
                3_670_016,
                DamageType::Explosion,
                1_966_080,
                0,
                2_147_483_647,
                true,
                None,
                150,
                0,
                0,
                true,
                false,
                false,
            ),
            (
                26,
                "Wep_SyndicateAT",
                3_407_872,
                524_288,
                DamageType::ArmorPiercing,
                12_451_840,
                0,
                655_360,
                false,
                Some(ProjectileKind::MissileSmall),
                57,
                0,
                0,
                true,
                true,
                true,
            ),
            (
                27,
                "Wep_SyndicateAirMissile",
                4_915_200,
                1_179_648,
                DamageType::Explosion,
                16_384_000,
                0,
                917_504,
                false,
                Some(ProjectileKind::MissileSmall),
                48,
                2,
                120,
                true,
                true,
                true,
            ),
            (
                28,
                "Wep_SyndicateArtillery",
                10_485_760,
                3_670_016,
                DamageType::Explosion,
                24_903_680,
                5_570_560,
                524_288,
                false,
                Some(ProjectileKind::TankShell),
                114,
                0,
                0,
                true,
                false,
                false,
            ),
            (
                29,
                "Wep_SyndicateCannon",
                4_063_232,
                524_288,
                DamageType::ArmorPiercing,
                11_141_120,
                0,
                917_504,
                false,
                Some(ProjectileKind::TankShell),
                47,
                0,
                0,
                true,
                false,
                false,
            ),
            (
                30,
                "Wep_SyndicateDualCannon",
                9_502_720,
                1_179_648,
                DamageType::ArmorPiercing,
                13_107_200,
                0,
                983_040,
                false,
                Some(ProjectileKind::TankShell),
                59,
                0,
                0,
                true,
                false,
                false,
            ),
            (
                31,
                "Wep_SyndicateEMP",
                1_638_400,
                1_441_792,
                DamageType::Laser,
                11_796_480,
                0,
                2_147_483_647,
                true,
                None,
                54,
                0,
                0,
                true,
                false,
                false,
            ),
            (
                32,
                "Wep_SyndicateFlame",
                2_490_368,
                1_835_008,
                DamageType::Flame,
                7_864_320,
                0,
                2_147_483_647,
                true,
                None,
                14,
                0,
                0,
                true,
                false,
                false,
            ),
            (
                33,
                "Wep_SyndicateGatling",
                1_310_720,
                262_144,
                DamageType::Gattling,
                13_762_560,
                0,
                2_147_483_647,
                true,
                None,
                5,
                0,
                0,
                true,
                true,
                true,
            ),
            (
                34,
                "Wep_SyndicateRifle",
                786_432,
                0,
                DamageType::SmallArms,
                9_502_720,
                0,
                2_147_483_647,
                true,
                None,
                9,
                6,
                26,
                true,
                false,
                false,
            ),
        ];

        let mut names = Vec::with_capacity(WEAPON_PROFILE_COUNT);
        let mut hitscan_count = 0_usize;
        let mut tank_shell_count = 0_usize;
        let mut missile_small_count = 0_usize;
        let mut missile_heavy_count = 0_usize;
        let mut bomb_count = 0_usize;
        let mut anti_air_count = 0_usize;
        let mut min_range_count = 0_usize;
        let mut clip_count = 0_usize;
        let mut anti_ground_count = 0_usize;

        for (idx, row) in expected.iter().enumerate() {
            let kind = WeaponKind::ALL[idx];
            assert_eq!(kind.code(), row.0);
            assert_eq!(WeaponKind::from_code(row.0), Some(kind));
            assert_eq!(kind.name(), row.1);
            assert_eq!(WeaponKind::from_name(row.1), Some(kind));
            if idx > 0 {
                assert!(expected[idx - 1].1 < row.1, "names must be sorted");
            }
            names.push(row.1);

            let p = kind.profile();
            assert_eq!(p, &WEAPON_PROFILES[idx]);
            assert_eq!(p.kind, kind);
            assert_eq!(p.damage.to_raw(), row.2);
            assert_eq!(p.damage_radius.to_raw(), row.3);
            assert_eq!(p.damage_type, row.4);
            assert_eq!(p.attack_range.to_raw(), row.5);
            assert_eq!(p.min_range.to_raw(), row.6);
            assert_eq!(p.weapon_speed_per_tick.to_raw(), row.7);
            assert_eq!(p.hitscan, row.8);
            assert_eq!(p.projectile, row.9);
            assert_eq!(p.hitscan, p.projectile.is_none());
            assert_eq!(p.delay_ticks, row.10);
            assert_eq!(p.clip_size, row.11);
            assert_eq!(p.clip_reload_ticks, row.12);
            assert_eq!(p.anti_ground, row.13);
            assert_eq!(p.anti_airborne_infantry, row.14);
            assert_eq!(p.anti_airborne_vehicle, row.15);

            if p.hitscan {
                hitscan_count += 1;
            }
            match p.projectile {
                None => {}
                Some(ProjectileKind::TankShell) => tank_shell_count += 1,
                Some(ProjectileKind::MissileSmall) => missile_small_count += 1,
                Some(ProjectileKind::MissileHeavy) => missile_heavy_count += 1,
                Some(ProjectileKind::Bomb) => bomb_count += 1,
            }
            if p.anti_airborne_infantry && p.anti_airborne_vehicle {
                anti_air_count += 1;
            }
            if p.min_range > Fixed::ZERO {
                min_range_count += 1;
            }
            if p.clip_size > 0 {
                clip_count += 1;
            }
            if p.anti_ground {
                anti_ground_count += 1;
            }
        }
        names.dedup();
        assert_eq!(names.len(), 35);
        assert_eq!(WeaponKind::from_code(35), None);
        assert_eq!(WeaponKind::from_name("Wep_Unknown"), None);
        assert_eq!(hitscan_count, 14);
        assert_eq!(tank_shell_count, 9);
        assert_eq!(missile_small_count, 9);
        assert_eq!(missile_heavy_count, 2);
        assert_eq!(bomb_count, 1);
        assert_eq!(anti_air_count, 10);
        assert_eq!(min_range_count, 4);
        assert_eq!(clip_count, 10);
        assert_eq!(anti_ground_count, 35);
        Ok(())
    }

    #[test]
    fn weapon_profile_range_and_domain_helpers_exact() {
        let crash = WeaponKind::VehicleCrashesIntoBuildingWeapon.profile();
        assert_eq!(crash.effective_max_range(), Fixed::ZERO);
        assert_eq!(crash.effective_min_range(), Fixed::ZERO);

        let rifle = WeaponKind::WepCoalitionRifle.profile();
        // attack_range 9_830_400 - 163_840 = 9_666_560
        assert_eq!(rifle.effective_max_range().to_raw(), 9_666_560);
        assert_eq!(rifle.effective_min_range(), Fixed::ZERO);
        assert!(rifle.can_target_domain(false, UnitKindClass::Infantry));
        assert!(rifle.can_target_domain(false, UnitKindClass::Vehicle));
        assert!(!rifle.can_target_domain(true, UnitKindClass::Infantry));
        assert!(!rifle.can_target_domain(true, UnitKindClass::Hero));
        assert!(!rifle.can_target_domain(true, UnitKindClass::Aircraft));

        let sam = WeaponKind::WepCoalitionSam.profile();
        assert!(sam.can_target_domain(false, UnitKindClass::Structure));
        assert!(sam.can_target_domain(true, UnitKindClass::Infantry));
        assert!(sam.can_target_domain(true, UnitKindClass::Hero));
        assert!(sam.can_target_domain(true, UnitKindClass::Aircraft));
        assert!(sam.can_target_domain(true, UnitKindClass::Heli));

        // Domain split when anti_airborne_infantry != anti_airborne_vehicle.
        let air_inf_only = make_profile(
            WeaponKind::WepCoalitionSam,
            DamageType::ArmorPiercing,
            (0, 0, 100, 0, 100),
            Some(ProjectileKind::MissileSmall),
            (10, 0, 0),
            (false, true, false),
        );
        assert!(!air_inf_only.can_target_domain(false, UnitKindClass::Infantry));
        assert!(air_inf_only.can_target_domain(true, UnitKindClass::Infantry));
        assert!(air_inf_only.can_target_domain(true, UnitKindClass::Hero));
        assert!(!air_inf_only.can_target_domain(true, UnitKindClass::Aircraft));

        // WepCoalitionTomahawk: max = 27_525_120 - 163_840 = 27_361_280;
        // min = 5_898_240 - 163_840 = 5_734_400.
        let tomahawk = WeaponKind::WepCoalitionTomahawk.profile();
        assert_eq!(tomahawk.effective_max_range().to_raw(), 27_361_280);
        assert_eq!(tomahawk.effective_min_range().to_raw(), 5_734_400);

        let sr = Fixed::from_raw(65_536);
        let tr = Fixed::from_raw(131_072);
        let radii = 196_608_i32;
        assert!(!tomahawk.is_in_range_edge_2d(Fixed::from_raw(5_734_400 + radii - 1), sr, tr));
        assert!(tomahawk.is_in_range_edge_2d(Fixed::from_raw(5_734_400 + radii), sr, tr));
        assert!(tomahawk.is_in_range_edge_2d(Fixed::from_raw(27_361_280 + radii), sr, tr));
        assert!(!tomahawk.is_in_range_edge_2d(Fixed::from_raw(27_361_280 + radii + 1), sr, tr));
        assert!(!tomahawk.is_in_range_edge_2d(Fixed::from_raw(-1), sr, tr));
        // Negative radii clamped to zero in both edge-distance and squared-distance helpers.
        let neg_sr = Fixed::from_raw(-100);
        let neg_tr = Fixed::from_raw(-200);
        assert!(rifle.is_in_range_edge_2d(Fixed::from_raw(9_666_560), neg_sr, neg_tr));
        assert!(!rifle.is_in_range_edge_2d(Fixed::from_raw(9_666_561), neg_sr, neg_tr));

        // Overlapping bodies (center_dist < shooter_radius + target_radius) clamp edge distance to
        // zero: accepted when min_range == 0, rejected when effective_min_range > 0.
        let origin = FixedVec2::ZERO;
        let overlap_dist = Fixed::from_raw(100_000);
        let overlap_pos = FixedVec2::new(overlap_dist, Fixed::ZERO);
        assert!(overlap_dist.to_raw() < sr.to_raw() + tr.to_raw());
        assert!(rifle.is_in_range_edge_2d(overlap_dist, sr, tr));
        assert!(rifle.is_position_in_range(origin, sr, overlap_pos, tr));
        assert!(!tomahawk.is_in_range_edge_2d(overlap_dist, sr, tr));
        assert!(!tomahawk.is_position_in_range(origin, sr, overlap_pos, tr));

        // Exact u128 squared distance avoids isqrt floor bias:
        // dist = sqrt(max_eff^2 + 1) -> floor(dist) == max_eff, but dist_sq > max_eff^2.
        let max_exact = FixedVec2::new(Fixed::from_raw(9_666_560), Fixed::ZERO);
        let just_outside_diag = FixedVec2::new(Fixed::from_raw(9_666_560), Fixed::from_raw(1));
        assert_eq!(origin.dist(just_outside_diag).to_raw(), 9_666_560);
        assert!(rifle.is_position_in_range(origin, Fixed::ZERO, max_exact, Fixed::ZERO));
        assert!(!rifle.is_position_in_range(origin, Fixed::ZERO, just_outside_diag, Fixed::ZERO));
        assert!(rifle.is_position_in_range(origin, neg_sr, max_exact, neg_tr));
        assert!(!rifle.is_position_in_range(origin, neg_sr, just_outside_diag, neg_tr));

        // Min-range exact squared comparison (Tomahawk at origin, target at (min_eff, 1)).
        let min_exact = FixedVec2::new(Fixed::from_raw(5_734_400), Fixed::ZERO);
        let min_minus_one = FixedVec2::new(Fixed::from_raw(5_734_399), Fixed::ZERO);
        let min_diag_inside = FixedVec2::new(Fixed::from_raw(5_734_399), Fixed::from_raw(10_000));
        assert!(tomahawk.is_position_in_range(origin, Fixed::ZERO, min_exact, Fixed::ZERO));
        assert!(!tomahawk.is_position_in_range(origin, Fixed::ZERO, min_minus_one, Fixed::ZERO));
        assert!(tomahawk.is_position_in_range(origin, Fixed::ZERO, min_diag_inside, Fixed::ZERO));
        assert!(tomahawk.is_position_in_range(origin, neg_sr, min_exact, neg_tr));
        assert!(!tomahawk.is_position_in_range(origin, neg_sr, min_minus_one, neg_tr));

        // Inverted range (effective_min_range > effective_max_range) rejects all distances.
        let inverted = make_profile(
            WeaponKind::WepCoalitionCannon,
            DamageType::ArmorPiercing,
            (0, 0, 655_360, 3_276_800, 100),
            Some(ProjectileKind::TankShell),
            (10, 0, 0),
            (true, false, false),
        );
        assert!(inverted.effective_min_range() > inverted.effective_max_range());
        for dist_raw in [0_i32, 491_520, 1_000_000, 3_112_960, 4_000_000] {
            let dist = Fixed::from_raw(dist_raw);
            let target = FixedVec2::new(dist, Fixed::ZERO);
            assert!(!inverted.is_in_range_edge_2d(dist, Fixed::ZERO, Fixed::ZERO));
            assert!(!inverted.is_position_in_range(origin, Fixed::ZERO, target, Fixed::ZERO));
        }

        // Large coordinates near i32::MAX / i32::MIN must not overflow.
        let far_a = FixedVec2::new(Fixed::MIN, Fixed::MIN);
        let far_b = FixedVec2::new(Fixed::MAX, Fixed::MAX);
        assert!(!tomahawk.is_position_in_range(far_a, Fixed::MAX, far_b, Fixed::MAX));
        assert!(rifle.is_position_in_range(far_b, Fixed::MAX, far_b, Fixed::MAX));
    }

    #[test]
    fn weapon_slot_state_fire_reload_and_validation() -> Result<(), String> {
        // Non-clip weapon: WepCoalitionCannon (delay 48, clip 0, reload 0).
        let mut cannon = WeaponSlotState::new(WeaponKind::WepCoalitionCannon);
        assert_eq!(cannon.weapon(), WeaponKind::WepCoalitionCannon);
        assert_eq!(cannon.ammo_in_clip(), 0);
        assert_eq!(cannon.cooldown_ticks(), 0);
        assert!(!cannon.is_reloading());
        assert!(cannon.is_ready());
        assert!(cannon.try_fire());
        assert_eq!(cannon.ammo_in_clip(), 0);
        assert_eq!(cannon.cooldown_ticks(), 48);
        assert!(!cannon.is_reloading());
        assert!(!cannon.is_ready());
        assert!(!cannon.try_fire());
        for _ in 0..47 {
            cannon.tick_cooldown();
        }
        assert_eq!(cannon.cooldown_ticks(), 1);
        assert!(!cannon.try_fire());
        cannon.tick_cooldown();
        assert!(cannon.is_ready());
        cannon.tick_cooldown();
        assert_eq!(cannon.cooldown_ticks(), 0);
        assert!(cannon.try_fire());

        // Multi-shot clip weapon: WepCoalitionRifle (delay 10, clip 6, reload 27).
        let mut rifle = WeaponSlotState::new(WeaponKind::WepCoalitionRifle);
        assert_eq!(rifle.ammo_in_clip(), 6);
        for shot in 0..5_u32 {
            assert!(rifle.try_fire());
            assert_eq!(rifle.ammo_in_clip(), 5 - shot);
            assert_eq!(rifle.cooldown_ticks(), 10);
            assert!(!rifle.is_reloading());
            for _ in 0..10 {
                rifle.tick_cooldown();
            }
            assert!(rifle.is_ready());
        }
        assert_eq!(rifle.ammo_in_clip(), 1);
        assert!(rifle.try_fire());
        assert_eq!(rifle.ammo_in_clip(), 0);
        assert_eq!(rifle.cooldown_ticks(), 27);
        assert!(rifle.is_reloading());
        for _ in 0..26 {
            rifle.tick_cooldown();
        }
        assert_eq!(rifle.cooldown_ticks(), 1);
        assert_eq!(rifle.ammo_in_clip(), 0);
        assert!(rifle.is_reloading());
        rifle.tick_cooldown();
        assert_eq!(rifle.cooldown_ticks(), 0);
        assert_eq!(rifle.ammo_in_clip(), 6);
        assert!(!rifle.is_reloading());

        // Single-shot clip weapon: WepCoalitionBomb (delay 135, clip 1, reload 180).
        let mut bomb = WeaponSlotState::new(WeaponKind::WepCoalitionBomb);
        assert_eq!(bomb.ammo_in_clip(), 1);
        assert!(bomb.try_fire());
        assert_eq!(bomb.ammo_in_clip(), 0);
        assert_eq!(bomb.cooldown_ticks(), 180);
        assert!(bomb.is_reloading());
        for _ in 0..180 {
            bomb.tick_cooldown();
        }
        assert!(bomb.is_ready());
        assert_eq!(bomb.ammo_in_clip(), 1);
        assert!(!bomb.is_reloading());

        // from_parts validation matrix with valid counter-cases.
        assert!(WeaponSlotState::from_parts(WeaponKind::WepCoalitionCannon, 0, 48, false).is_ok());
        assert_eq!(
            WeaponSlotState::from_parts(WeaponKind::WepCoalitionCannon, 1, 0, false),
            Err(WeaponError::InvalidSlotState)
        );
        assert_eq!(
            WeaponSlotState::from_parts(WeaponKind::WepCoalitionCannon, 0, 1, true),
            Err(WeaponError::InvalidSlotState)
        );
        assert_eq!(
            WeaponSlotState::from_parts(WeaponKind::WepCoalitionCannon, 0, 49, false),
            Err(WeaponError::InvalidSlotState)
        );

        assert!(WeaponSlotState::from_parts(WeaponKind::WepCoalitionRifle, 6, 10, false).is_ok());
        assert!(WeaponSlotState::from_parts(WeaponKind::WepCoalitionRifle, 0, 1, true).is_ok());
        assert!(WeaponSlotState::from_parts(WeaponKind::WepCoalitionRifle, 0, 27, true).is_ok());
        assert_eq!(
            WeaponSlotState::from_parts(WeaponKind::WepCoalitionRifle, 0, 0, false),
            Err(WeaponError::InvalidSlotState)
        );
        assert_eq!(
            WeaponSlotState::from_parts(WeaponKind::WepCoalitionRifle, 7, 0, false),
            Err(WeaponError::InvalidSlotState)
        );
        assert_eq!(
            WeaponSlotState::from_parts(WeaponKind::WepCoalitionRifle, 1, 10, true),
            Err(WeaponError::InvalidSlotState)
        );
        assert_eq!(
            WeaponSlotState::from_parts(WeaponKind::WepCoalitionRifle, 0, 0, true),
            Err(WeaponError::InvalidSlotState)
        );
        assert_eq!(
            WeaponSlotState::from_parts(WeaponKind::WepCoalitionRifle, 0, 28, true),
            Err(WeaponError::InvalidSlotState)
        );
        assert_eq!(
            WeaponSlotState::from_parts(WeaponKind::WepCoalitionRifle, 3, 11, false),
            Err(WeaponError::InvalidSlotState)
        );
        Ok(())
    }

    #[test]
    fn weapon_set_state_primary_multi_slot_and_empty_error() -> Result<(), String> {
        assert_eq!(
            WeaponSetState::from_slots([None, None, None]),
            Err(WeaponError::EmptyWeaponSet)
        );

        let primary_only = WeaponSetState::primary(WeaponKind::WepCoalitionCannon);
        assert!(primary_only.slot(WeaponSlotIndex::Primary).is_some());
        assert!(primary_only.slot(WeaponSlotIndex::Secondary).is_none());
        assert!(primary_only.slot(WeaponSlotIndex::Tertiary).is_none());
        assert!(primary_only.is_slot_ready(WeaponSlotIndex::Primary));
        assert!(!primary_only.is_slot_ready(WeaponSlotIndex::Secondary));
        assert_eq!(primary_only.slots().len(), WEAPON_SLOT_COUNT);

        let mut multi = WeaponSetState::from_slots([
            Some(WeaponSlotState::new(WeaponKind::WepCoalitionRifle)),
            Some(WeaponSlotState::new(WeaponKind::WepCoalitionAt)),
            Some(WeaponSlotState::new(WeaponKind::WepSyndicateGatling)),
        ])
        .map_err(|e| e.to_string())?;
        assert!(multi.try_fire(WeaponSlotIndex::Primary));
        assert!(!multi.is_slot_ready(WeaponSlotIndex::Primary));
        assert!(multi.is_slot_ready(WeaponSlotIndex::Secondary));
        assert!(multi.is_slot_ready(WeaponSlotIndex::Tertiary));

        assert!(multi.try_fire(WeaponSlotIndex::Secondary));
        assert!(multi.try_fire(WeaponSlotIndex::Tertiary));
        for _ in 0..5 {
            multi.tick_cooldowns();
        }
        assert!(!multi.is_slot_ready(WeaponSlotIndex::Primary));
        assert!(!multi.is_slot_ready(WeaponSlotIndex::Secondary));
        assert!(multi.is_slot_ready(WeaponSlotIndex::Tertiary));
        assert_eq!(
            multi
                .slot(WeaponSlotIndex::Primary)
                .map(|s| s.cooldown_ticks()),
            Some(5)
        );
        assert_eq!(
            multi
                .slot(WeaponSlotIndex::Secondary)
                .map(|s| s.cooldown_ticks()),
            Some(55)
        );
        assert_eq!(
            multi
                .slot(WeaponSlotIndex::Tertiary)
                .map(|s| s.cooldown_ticks()),
            Some(0)
        );
        Ok(())
    }

    #[test]
    fn weapon_columns_attach_detach_fire_tick_and_stale_ownership() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let id0 = alloc_ok(&mut arena)?;
        let id1 = alloc_ok(&mut arena)?;
        assert_eq!(id0, EntityId::new(0, 1));
        assert_eq!(id1, EntityId::new(1, 1));

        let mut cols = WeaponColumns::new();
        assert!(cols.is_empty());
        assert_eq!(cols.slot_count(), 0);
        assert_eq!(cols.live_count(), 0);

        // Unattached arena mismatch fails preflight cleanly.
        let before_sync = cols.to_snapshot(&arena);
        assert_eq!(
            cols.tick_all_cooldowns(&arena),
            Err(WeaponError::Desynchronized)
        );
        assert_eq!(cols.to_snapshot(&arena), before_sync);

        // Attach id0 resizes to arena.slot_count() == 2.
        cols.attach(
            &arena,
            id0,
            WeaponSetState::primary(WeaponKind::WepCoalitionRifle),
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(cols.slot_count(), 2);
        assert_eq!(cols.live_count(), 1);
        assert!(!cols.is_empty());
        assert_eq!(
            cols.attach(
                &arena,
                id0,
                WeaponSetState::primary(WeaponKind::WepCoalitionAt)
            ),
            Err(WeaponError::AlreadyAttached)
        );
        assert_eq!(
            cols.get(&arena, id0)
                .and_then(|s| s.slot(WeaponSlotIndex::Primary))
                .map(WeaponSlotState::weapon),
            Some(WeaponKind::WepCoalitionRifle)
        );
        assert_eq!(
            cols.try_fire(&arena, id0, WeaponSlotIndex::Primary),
            Ok(true)
        );
        assert_eq!(
            cols.try_fire(&arena, id0, WeaponSlotIndex::Primary),
            Ok(false)
        );
        assert_eq!(
            cols.try_fire(&arena, id1, WeaponSlotIndex::Primary),
            Err(WeaponError::InvalidEntity)
        );
        assert_eq!(
            cols.try_fire(&arena, EntityId::new(9, 1), WeaponSlotIndex::Primary),
            Err(WeaponError::InvalidEntity)
        );

        // Attach id1, detach wrong generation is false, detach right id succeeds.
        cols.attach(
            &arena,
            id1,
            WeaponSetState::primary(WeaponKind::WepCoalitionCannon),
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(cols.live_count(), 2);
        assert!(!cols.detach(EntityId::new(1, 2)));
        assert!(cols.detach(id1));
        assert!(!cols.detach(id1));
        assert_eq!(cols.live_count(), 1);

        // Free id0 and allocate reused id0_gen2: stale gen-1 entry is preserved inert.
        assert!(arena.free(id0));
        let id0_gen2 = alloc_ok(&mut arena)?;
        assert_eq!(id0_gen2, EntityId::new(0, 2));
        assert_eq!(cols.get(&arena, id0), None);
        assert_eq!(cols.get(&arena, id0_gen2), None);
        let stale_snap_before = cols.to_snapshot(&arena);
        assert_eq!(cols.tick_all_cooldowns(&arena), Ok(0));
        assert_eq!(cols.to_snapshot(&arena), stale_snap_before);

        // Attaching new generation replaces stale entry.
        cols.attach(
            &arena,
            id0_gen2,
            WeaponSetState::primary(WeaponKind::WepCoalitionSam),
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            cols.try_fire(&arena, id0_gen2, WeaponSlotIndex::Primary),
            Ok(true)
        );
        assert_eq!(cols.tick_all_cooldowns(&arena), Ok(1));
        assert_eq!(
            cols.get(&arena, id0_gen2)
                .and_then(|s| s.slot(WeaponSlotIndex::Primary))
                .map(WeaponSlotState::cooldown_ticks),
            Some(44)
        );

        // Attach, tick_all_cooldowns, and try_fire on smaller arena return Desynchronized
        // without mutating slots.
        let small_arena = EntityArena::new();
        let before_small = cols.clone();
        assert_eq!(
            cols.attach(
                &small_arena,
                id0_gen2,
                WeaponSetState::primary(WeaponKind::WepCoalitionAt)
            ),
            Err(WeaponError::Desynchronized)
        );
        assert_eq!(cols, before_small);
        assert_eq!(
            cols.tick_all_cooldowns(&small_arena),
            Err(WeaponError::Desynchronized)
        );
        assert_eq!(cols, before_small);
        assert_eq!(
            cols.try_fire(&small_arena, id0, WeaponSlotIndex::Primary),
            Err(WeaponError::Desynchronized)
        );
        assert_eq!(cols, before_small);

        // Dead entity attach rejected without resizing.
        let mut grow_arena = EntityArena::new();
        let alive = alloc_ok(&mut grow_arena)?;
        let dead = alloc_ok(&mut grow_arena)?;
        assert!(grow_arena.free(dead));
        let mut fresh_cols = WeaponColumns::new();
        assert_eq!(
            fresh_cols.attach(
                &grow_arena,
                dead,
                WeaponSetState::primary(WeaponKind::WepCoalitionRifle)
            ),
            Err(WeaponError::InvalidEntity)
        );
        assert_eq!(fresh_cols.slot_count(), 0);
        // Valid counter-case: attach alive succeeds and resizes to 2.
        fresh_cols
            .attach(
                &grow_arena,
                alive,
                WeaponSetState::primary(WeaponKind::WepCoalitionRifle),
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(fresh_cols.slot_count(), 2);

        // Already-attached check fires before resizing when cols.slot_count() < arena.slot_count().
        let _reused = alloc_ok(&mut grow_arena)?;
        let _grown = alloc_ok(&mut grow_arena)?;
        assert_eq!(grow_arena.slot_count(), 3);
        assert_eq!(fresh_cols.slot_count(), 2);
        let before_already = fresh_cols.clone();
        assert_eq!(
            fresh_cols.attach(
                &grow_arena,
                alive,
                WeaponSetState::primary(WeaponKind::WepCoalitionAt)
            ),
            Err(WeaponError::AlreadyAttached)
        );
        assert_eq!(fresh_cols.slot_count(), 2);
        assert_eq!(fresh_cols, before_already);
        Ok(())
    }

    #[test]
    fn weapon_columns_snapshot_canonical_bytes_and_corruption() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let id0 = alloc_ok(&mut arena)?;
        let mut cols = WeaponColumns::new();
        let primary_slot = WeaponSlotState::from_parts(WeaponKind::WepCoalitionRifle, 5, 7, false)
            .map_err(|e| e.to_string())?;
        cols.attach(
            &arena,
            id0,
            WeaponSetState::from_slots([Some(primary_slot.clone()), None, None])
                .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

        // Exact canonical bytes for Primary-only (4-byte len + 18-byte record = 22).
        let bytes_primary = canonical_bytes(&cols, &arena);
        let expected_primary: Vec<u8> = vec![
            1, 0, 0, 0, // slot count 1
            1, // slot 0 present
            1, 0, 0, 0, // owner_generation 1
            1, 10, 5, 0, 0, 0, 7, 0, 0, 0,
            0, // primary: rifle(10), ammo 5, cd 7, reload false
            0, // secondary absent
            0, // tertiary absent
        ];
        assert_eq!(bytes_primary, expected_primary);
        assert_eq!(bytes_primary.len(), 22);

        // Arena grew to 2 slots without touching cols: snapshot & canonical pad trailing None.
        let id1 = alloc_ok(&mut arena)?;
        let padded_snap = cols.to_snapshot(&arena);
        assert_eq!(padded_snap.slots.len(), 2);
        assert_eq!(padded_snap.slots.get(1), Some(&None));
        let padded_bytes = canonical_bytes(&cols, &arena);
        let mut expected_padded = expected_primary.clone();
        expected_padded[0] = 2;
        expected_padded.push(0); // slot 1 absent (1 byte)
        assert_eq!(padded_bytes, expected_padded);

        // Full 3-slot record on slot 1 (38 bytes).
        let full_set = WeaponSetState::from_slots([
            Some(primary_slot),
            Some(
                WeaponSlotState::from_parts(WeaponKind::WepCoalitionAt, 0, 12, false)
                    .map_err(|e| e.to_string())?,
            ),
            Some(
                WeaponSlotState::from_parts(WeaponKind::WepCoalitionBomb, 0, 180, true)
                    .map_err(|e| e.to_string())?,
            ),
        ])
        .map_err(|e| e.to_string())?;
        cols.attach(&arena, id1, full_set)
            .map_err(|e| e.to_string())?;
        let full_bytes = canonical_bytes(&cols, &arena);
        let mut expected_full = expected_primary;
        expected_full[0] = 2;
        expected_full.extend_from_slice(&[
            1, // slot 1 present
            1, 0, 0, 0, // owner_generation 1
            1, 10, 5, 0, 0, 0, 7, 0, 0, 0, 0, // primary
            1, 2, 0, 0, 0, 0, 12, 0, 0, 0, 0, // secondary: AT(2), ammo 0, cd 12, reload false
            1, 4, 0, 0, 0, 0, 180, 0, 0, 0,
            1, // tertiary: Bomb(4), ammo 0, cd 180, reload true
        ]);
        assert_eq!(full_bytes, expected_full);
        assert_eq!(full_bytes.len(), 4 + 18 + 38);

        // Round-trip via JSON and verify unknown-field policies.
        let one_slot_arena = EntityArena::from_snapshot(&EntityArenaSnapshot {
            format_version: ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION,
            slots: vec![EntitySlotSnapshot {
                generation: 1,
                alive: true,
            }],
            free_list: Vec::new(),
        })
        .map_err(|e| e.to_string())?;
        let mut one_cols = WeaponColumns::new();
        one_cols
            .attach(
                &one_slot_arena,
                EntityId::new(0, 1),
                WeaponSetState::primary(WeaponKind::WepCoalitionRifle),
            )
            .map_err(|e| e.to_string())?;
        let base_snap = one_cols.to_snapshot(&one_slot_arena);
        let base_json = serde_json::to_value(&base_snap).map_err(|e| e.to_string())?;

        // Root accepts unknown fields.
        let mut root_extra = base_json.clone();
        let Some(root_obj) = root_extra.as_object_mut() else {
            return Err("root JSON not object".to_string());
        };
        root_obj.insert("future_field".to_string(), serde_json::Value::Bool(true));
        let parsed_root: WeaponColumnsSnapshot =
            serde_json::from_value(root_extra).map_err(|e| e.to_string())?;
        assert_eq!(parsed_root, base_snap);
        assert_eq!(
            WeaponColumns::from_snapshot(&one_slot_arena, &parsed_root),
            Ok(one_cols)
        );

        // Nested WeaponEntitySlotSnapshot rejects unknown fields.
        let mut entity_extra = base_json.clone();
        let Some(entity_obj) = entity_extra
            .pointer_mut("/slots/0")
            .and_then(serde_json::Value::as_object_mut)
        else {
            return Err("missing /slots/0".to_string());
        };
        entity_obj.insert("extra".to_string(), serde_json::Value::Bool(true));
        assert!(serde_json::from_value::<WeaponColumnsSnapshot>(entity_extra).is_err());

        // Nested WeaponSlotStateSnapshot rejects unknown fields.
        let mut state_extra = base_json;
        let Some(state_obj) = state_extra
            .pointer_mut("/slots/0/primary")
            .and_then(serde_json::Value::as_object_mut)
        else {
            return Err("missing /slots/0/primary".to_string());
        };
        state_obj.insert("extra".to_string(), serde_json::Value::Bool(true));
        assert!(serde_json::from_value::<WeaponColumnsSnapshot>(state_extra).is_err());

        // Corruption matrix.
        let mut bad_ver = base_snap.clone();
        bad_ver.format_version = 2;
        assert_eq!(
            WeaponColumns::from_snapshot(&one_slot_arena, &bad_ver),
            Err(WeaponError::InvalidSnapshot)
        );

        let mut bad_len = base_snap.clone();
        bad_len.slots.clear();
        assert_eq!(
            WeaponColumns::from_snapshot(&one_slot_arena, &bad_len),
            Err(WeaponError::InvalidSnapshot)
        );

        let mut bad_len_long = base_snap.clone();
        bad_len_long.slots.push(None);
        assert_eq!(
            WeaponColumns::from_snapshot(&one_slot_arena, &bad_len_long),
            Err(WeaponError::InvalidSnapshot)
        );

        let mut zero_gen = base_snap.clone();
        entry_mut(&mut zero_gen, 0)?.owner_generation = 0;
        assert_eq!(
            WeaponColumns::from_snapshot(&one_slot_arena, &zero_gen),
            Err(WeaponError::InvalidSnapshot)
        );

        let mut future_gen = base_snap.clone();
        entry_mut(&mut future_gen, 0)?.owner_generation = 2;
        assert_eq!(
            WeaponColumns::from_snapshot(&one_slot_arena, &future_gen),
            Err(WeaponError::InvalidSnapshot)
        );

        let mut bad_code = base_snap.clone();
        if let Some(primary) = entry_mut(&mut bad_code, 0)?.primary.as_mut() {
            primary.weapon_code = 35;
        }
        assert_eq!(
            WeaponColumns::from_snapshot(&one_slot_arena, &bad_code),
            Err(WeaponError::InvalidSnapshot)
        );

        let mut empty_set = base_snap.clone();
        entry_mut(&mut empty_set, 0)?.primary = None;
        assert_eq!(
            WeaponColumns::from_snapshot(&one_slot_arena, &empty_set),
            Err(WeaponError::InvalidSnapshot)
        );

        let mut bad_state = base_snap.clone();
        if let Some(primary) = entry_mut(&mut bad_state, 0)?.primary.as_mut() {
            primary.ammo_in_clip = 0;
            primary.reloading = false;
        }
        assert_eq!(
            WeaponColumns::from_snapshot(&one_slot_arena, &bad_state),
            Err(WeaponError::InvalidSnapshot)
        );

        // Reusable dead free-list slot including u32::MAX free-list rejected; retired u32::MAX accepted inert.
        let free_max_arena = EntityArena::from_snapshot(&EntityArenaSnapshot {
            format_version: ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION,
            slots: vec![EntitySlotSnapshot {
                generation: u32::MAX,
                alive: false,
            }],
            free_list: vec![0],
        })
        .map_err(|e| e.to_string())?;
        let mut free_max_snap = base_snap.clone();
        entry_mut(&mut free_max_snap, 0)?.owner_generation = u32::MAX;
        assert_eq!(
            WeaponColumns::from_snapshot(&free_max_arena, &free_max_snap),
            Err(WeaponError::InvalidSnapshot)
        );

        let retired_max_arena = EntityArena::from_snapshot(&EntityArenaSnapshot {
            format_version: ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION,
            slots: vec![EntitySlotSnapshot {
                generation: u32::MAX,
                alive: false,
            }],
            free_list: Vec::new(),
        })
        .map_err(|e| e.to_string())?;
        let restored_retired = WeaponColumns::from_snapshot(&retired_max_arena, &free_max_snap)
            .map_err(|e| e.to_string())?;
        assert_eq!(restored_retired.live_count(), 1);
        assert_eq!(
            restored_retired.get(&retired_max_arena, EntityId::new(0, u32::MAX)),
            None
        );

        // Strictly stale lower-generation entry accepted inert.
        let stale_gen_snap = base_snap;
        let restored_stale = WeaponColumns::from_snapshot(&retired_max_arena, &stale_gen_snap)
            .map_err(|e| e.to_string())?;
        assert_eq!(restored_stale.live_count(), 1);
        assert_eq!(
            restored_stale.get(&retired_max_arena, EntityId::new(0, 1)),
            None
        );
        Ok(())
    }
}
