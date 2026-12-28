// SPDX-License-Identifier: GPL-3.0-or-later
//! Seven deterministic locomotor profiles converted to per-tick fixed-point units.

use lc_math::{Angle, Fixed};

pub const LOCOMOTOR_PROFILE_COUNT: usize = 7;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LocomotorKind {
    BasicHuman,
    Dozer,
    Heli,
    Infantry,
    Jet,
    Tank,
    Wheeled,
}

impl LocomotorKind {
    pub const fn code(self) -> u8 {
        match self {
            Self::BasicHuman => 0,
            Self::Dozer => 1,
            Self::Heli => 2,
            Self::Infantry => 3,
            Self::Jet => 4,
            Self::Tank => 5,
            Self::Wheeled => 6,
        }
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::BasicHuman),
            1 => Some(Self::Dozer),
            2 => Some(Self::Heli),
            3 => Some(Self::Infantry),
            4 => Some(Self::Jet),
            5 => Some(Self::Tank),
            6 => Some(Self::Wheeled),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::BasicHuman => "BasicHumanLocomotor",
            Self::Dozer => "LocoDozer",
            Self::Heli => "LocoHeli",
            Self::Infantry => "LocoInfantry",
            Self::Jet => "LocoJet",
            Self::Tank => "LocoTank",
            Self::Wheeled => "LocoWheeled",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "BasicHumanLocomotor" => Some(Self::BasicHuman),
            "LocoDozer" => Some(Self::Dozer),
            "LocoHeli" => Some(Self::Heli),
            "LocoInfantry" => Some(Self::Infantry),
            "LocoJet" => Some(Self::Jet),
            "LocoTank" => Some(Self::Tank),
            "LocoWheeled" => Some(Self::Wheeled),
            _ => None,
        }
    }

    pub fn profile(self) -> &'static LocomotorProfile {
        match self {
            Self::BasicHuman => &LOCOMOTOR_PROFILES[0],
            Self::Dozer => &LOCOMOTOR_PROFILES[1],
            Self::Heli => &LOCOMOTOR_PROFILES[2],
            Self::Infantry => &LOCOMOTOR_PROFILES[3],
            Self::Jet => &LOCOMOTOR_PROFILES[4],
            Self::Tank => &LOCOMOTOR_PROFILES[5],
            Self::Wheeled => &LOCOMOTOR_PROFILES[6],
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LocomotorSurface {
    Ground,
    Air,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ZAxisBehavior {
    NoZMotiveForce,
    SurfaceRelativeHeight,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LocomotorAppearance {
    TwoLegs,
    Treads,
    FourWheels,
    Hover,
    Wings,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GroupMovementPriority {
    MovesFront,
    MovesMiddle,
    MovesBack,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LocomotorProfile {
    pub speed: Fixed,
    pub speed_damaged: Fixed,
    pub min_speed: Fixed,
    pub min_turn_speed: Fixed,
    pub turn_rate: Angle,
    pub turn_rate_damaged: Angle,
    pub acceleration: Fixed,
    pub braking: Fixed,
    pub lift: Fixed,
    pub lift_damaged: Fixed,
    pub preferred_height: Fixed,
    pub stick_to_ground: bool,
    pub surface: LocomotorSurface,
    pub z_axis_behavior: ZAxisBehavior,
    pub appearance: LocomotorAppearance,
    pub group_priority: Option<GroupMovementPriority>,
}

impl LocomotorProfile {
    pub fn effective_speed(&self, damaged: bool) -> Fixed {
        if damaged {
            self.speed_damaged
        } else {
            self.speed
        }
    }

    pub fn effective_turn_rate(&self, damaged: bool) -> Angle {
        if damaged {
            self.turn_rate_damaged
        } else {
            self.turn_rate
        }
    }

    pub fn max_speed_bound(&self) -> Fixed {
        if self.speed >= self.speed_damaged {
            self.speed
        } else {
            self.speed_damaged
        }
    }
}

#[rustfmt::skip]
pub const LOCOMOTOR_PROFILES: [LocomotorProfile; LOCOMOTOR_PROFILE_COUNT] = [
    LocomotorProfile {
        speed: Fixed::from_raw(69_905),
        speed_damaged: Fixed::from_raw(52_429),
        min_speed: Fixed::from_raw(0),
        min_turn_speed: Fixed::from_raw(0),
        turn_rate: Angle::from_raw(3_034),
        turn_rate_damaged: Angle::from_raw(2_427),
        acceleration: Fixed::from_raw(10_923),
        braking: Fixed::from_raw(10_923),
        lift: Fixed::from_raw(0),
        lift_damaged: Fixed::from_raw(0),
        preferred_height: Fixed::from_raw(0),
        stick_to_ground: true,
        surface: LocomotorSurface::Ground,
        z_axis_behavior: ZAxisBehavior::NoZMotiveForce,
        appearance: LocomotorAppearance::TwoLegs,
        group_priority: Some(GroupMovementPriority::MovesMiddle),
    },
    LocomotorProfile {
        speed: Fixed::from_raw(87_381),
        speed_damaged: Fixed::from_raw(61_167),
        min_speed: Fixed::from_raw(0),
        min_turn_speed: Fixed::from_raw(0),
        turn_rate: Angle::from_raw(1_092),
        turn_rate_damaged: Angle::from_raw(728),
        acceleration: Fixed::from_raw(5_825),
        braking: Fixed::from_raw(8_738),
        lift: Fixed::from_raw(0),
        lift_damaged: Fixed::from_raw(0),
        preferred_height: Fixed::from_raw(0),
        stick_to_ground: true,
        surface: LocomotorSurface::Ground,
        z_axis_behavior: ZAxisBehavior::NoZMotiveForce,
        appearance: LocomotorAppearance::Treads,
        group_priority: Some(GroupMovementPriority::MovesBack),
    },
    LocomotorProfile {
        speed: Fixed::from_raw(207_531),
        speed_damaged: Fixed::from_raw(148_548),
        min_speed: Fixed::from_raw(0),
        min_turn_speed: Fixed::from_raw(0),
        turn_rate: Angle::from_raw(1_092),
        turn_rate_damaged: Angle::from_raw(728),
        acceleration: Fixed::from_raw(6_190),
        braking: Fixed::from_raw(6_190),
        lift: Fixed::from_raw(8_738),
        lift_damaged: Fixed::from_raw(5_825),
        preferred_height: Fixed::from_raw(4_915_200),
        stick_to_ground: false,
        surface: LocomotorSurface::Air,
        z_axis_behavior: ZAxisBehavior::SurfaceRelativeHeight,
        appearance: LocomotorAppearance::Hover,
        group_priority: None,
    },
    LocomotorProfile {
        speed: Fixed::from_raw(69_905),
        speed_damaged: Fixed::from_raw(52_429),
        min_speed: Fixed::from_raw(0),
        min_turn_speed: Fixed::from_raw(0),
        turn_rate: Angle::from_raw(3_034),
        turn_rate_damaged: Angle::from_raw(2_427),
        acceleration: Fixed::from_raw(10_923),
        braking: Fixed::from_raw(10_923),
        lift: Fixed::from_raw(0),
        lift_damaged: Fixed::from_raw(0),
        preferred_height: Fixed::from_raw(0),
        stick_to_ground: true,
        surface: LocomotorSurface::Ground,
        z_axis_behavior: ZAxisBehavior::NoZMotiveForce,
        appearance: LocomotorAppearance::TwoLegs,
        group_priority: Some(GroupMovementPriority::MovesMiddle),
    },
    LocomotorProfile {
        speed: Fixed::from_raw(316_757),
        speed_damaged: Fixed::from_raw(229_376),
        min_speed: Fixed::from_raw(98_304),
        min_turn_speed: Fixed::from_raw(152_917),
        turn_rate: Angle::from_raw(850),
        turn_rate_damaged: Angle::from_raw(607),
        acceleration: Fixed::from_raw(9_466),
        braking: Fixed::from_raw(8_010),
        lift: Fixed::from_raw(0),
        lift_damaged: Fixed::from_raw(0),
        preferred_height: Fixed::from_raw(7_208_960),
        stick_to_ground: false,
        surface: LocomotorSurface::Air,
        z_axis_behavior: ZAxisBehavior::SurfaceRelativeHeight,
        appearance: LocomotorAppearance::Wings,
        group_priority: None,
    },
    LocomotorProfile {
        speed: Fixed::from_raw(96_119),
        speed_damaged: Fixed::from_raw(65_536),
        min_speed: Fixed::from_raw(0),
        min_turn_speed: Fixed::from_raw(0),
        turn_rate: Angle::from_raw(850),
        turn_rate_damaged: Angle::from_raw(576),
        acceleration: Fixed::from_raw(5_097),
        braking: Fixed::from_raw(7_282),
        lift: Fixed::from_raw(0),
        lift_damaged: Fixed::from_raw(0),
        preferred_height: Fixed::from_raw(0),
        stick_to_ground: true,
        surface: LocomotorSurface::Ground,
        z_axis_behavior: ZAxisBehavior::NoZMotiveForce,
        appearance: LocomotorAppearance::Treads,
        group_priority: Some(GroupMovementPriority::MovesFront),
    },
    LocomotorProfile {
        speed: Fixed::from_raw(148_548),
        speed_damaged: Fixed::from_raw(104_858),
        min_speed: Fixed::from_raw(0),
        min_turn_speed: Fixed::from_raw(21_845),
        turn_rate: Angle::from_raw(1_335),
        turn_rate_damaged: Angle::from_raw(910),
        acceleration: Fixed::from_raw(8_010),
        braking: Fixed::from_raw(10_194),
        lift: Fixed::from_raw(0),
        lift_damaged: Fixed::from_raw(0),
        preferred_height: Fixed::from_raw(0),
        stick_to_ground: true,
        surface: LocomotorSurface::Ground,
        z_axis_behavior: ZAxisBehavior::NoZMotiveForce,
        appearance: LocomotorAppearance::FourWheels,
        group_priority: Some(GroupMovementPriority::MovesFront),
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [LocomotorKind; LOCOMOTOR_PROFILE_COUNT] = [
        LocomotorKind::BasicHuman,
        LocomotorKind::Dozer,
        LocomotorKind::Heli,
        LocomotorKind::Infantry,
        LocomotorKind::Jet,
        LocomotorKind::Tank,
        LocomotorKind::Wheeled,
    ];

    struct ExpectedProfile {
        kind: LocomotorKind,
        code: u8,
        name: &'static str,
        speed: i32,
        speed_damaged: i32,
        min_speed: i32,
        min_turn_speed: i32,
        turn_rate: u16,
        turn_rate_damaged: u16,
        acceleration: i32,
        braking: i32,
        lift: i32,
        lift_damaged: i32,
        preferred_height: i32,
        stick_to_ground: bool,
        surface: LocomotorSurface,
        z_axis_behavior: ZAxisBehavior,
        appearance: LocomotorAppearance,
        group_priority: Option<GroupMovementPriority>,
    }

    struct DataInputs {
        kind: LocomotorKind,
        speed_sec: i64,
        speed_damaged_sec: i64,
        turn_deg: i64,
        turn_deg_damaged: i64,
        acceleration_scalar: i64,
        braking_scalar: i64,
        lift_scalar: i64,
        lift_damaged_scalar: i64,
        min_speed_sec: i64,
        min_turn_speed_sec: i64,
        preferred_height_units: i32,
    }

    #[test]
    fn locomotor_profiles_exact_values_and_metadata() -> Result<(), String> {
        assert_eq!(LOCOMOTOR_PROFILE_COUNT, 7);
        assert_eq!(LOCOMOTOR_PROFILES.len(), 7);

        let expected_profiles = [
            ExpectedProfile {
                kind: LocomotorKind::BasicHuman,
                code: 0,
                name: "BasicHumanLocomotor",
                speed: 69_905,
                speed_damaged: 52_429,
                min_speed: 0,
                min_turn_speed: 0,
                turn_rate: 3_034,
                turn_rate_damaged: 2_427,
                acceleration: 10_923,
                braking: 10_923,
                lift: 0,
                lift_damaged: 0,
                preferred_height: 0,
                stick_to_ground: true,
                surface: LocomotorSurface::Ground,
                z_axis_behavior: ZAxisBehavior::NoZMotiveForce,
                appearance: LocomotorAppearance::TwoLegs,
                group_priority: Some(GroupMovementPriority::MovesMiddle),
            },
            ExpectedProfile {
                kind: LocomotorKind::Dozer,
                code: 1,
                name: "LocoDozer",
                speed: 87_381,
                speed_damaged: 61_167,
                min_speed: 0,
                min_turn_speed: 0,
                turn_rate: 1_092,
                turn_rate_damaged: 728,
                acceleration: 5_825,
                braking: 8_738,
                lift: 0,
                lift_damaged: 0,
                preferred_height: 0,
                stick_to_ground: true,
                surface: LocomotorSurface::Ground,
                z_axis_behavior: ZAxisBehavior::NoZMotiveForce,
                appearance: LocomotorAppearance::Treads,
                group_priority: Some(GroupMovementPriority::MovesBack),
            },
            ExpectedProfile {
                kind: LocomotorKind::Heli,
                code: 2,
                name: "LocoHeli",
                speed: 207_531,
                speed_damaged: 148_548,
                min_speed: 0,
                min_turn_speed: 0,
                turn_rate: 1_092,
                turn_rate_damaged: 728,
                acceleration: 6_190,
                braking: 6_190,
                lift: 8_738,
                lift_damaged: 5_825,
                preferred_height: 4_915_200,
                stick_to_ground: false,
                surface: LocomotorSurface::Air,
                z_axis_behavior: ZAxisBehavior::SurfaceRelativeHeight,
                appearance: LocomotorAppearance::Hover,
                group_priority: None,
            },
            ExpectedProfile {
                kind: LocomotorKind::Infantry,
                code: 3,
                name: "LocoInfantry",
                speed: 69_905,
                speed_damaged: 52_429,
                min_speed: 0,
                min_turn_speed: 0,
                turn_rate: 3_034,
                turn_rate_damaged: 2_427,
                acceleration: 10_923,
                braking: 10_923,
                lift: 0,
                lift_damaged: 0,
                preferred_height: 0,
                stick_to_ground: true,
                surface: LocomotorSurface::Ground,
                z_axis_behavior: ZAxisBehavior::NoZMotiveForce,
                appearance: LocomotorAppearance::TwoLegs,
                group_priority: Some(GroupMovementPriority::MovesMiddle),
            },
            ExpectedProfile {
                kind: LocomotorKind::Jet,
                code: 4,
                name: "LocoJet",
                speed: 316_757,
                speed_damaged: 229_376,
                min_speed: 98_304,
                min_turn_speed: 152_917,
                turn_rate: 850,
                turn_rate_damaged: 607,
                acceleration: 9_466,
                braking: 8_010,
                lift: 0,
                lift_damaged: 0,
                preferred_height: 7_208_960,
                stick_to_ground: false,
                surface: LocomotorSurface::Air,
                z_axis_behavior: ZAxisBehavior::SurfaceRelativeHeight,
                appearance: LocomotorAppearance::Wings,
                group_priority: None,
            },
            ExpectedProfile {
                kind: LocomotorKind::Tank,
                code: 5,
                name: "LocoTank",
                speed: 96_119,
                speed_damaged: 65_536,
                min_speed: 0,
                min_turn_speed: 0,
                turn_rate: 850,
                turn_rate_damaged: 576,
                acceleration: 5_097,
                braking: 7_282,
                lift: 0,
                lift_damaged: 0,
                preferred_height: 0,
                stick_to_ground: true,
                surface: LocomotorSurface::Ground,
                z_axis_behavior: ZAxisBehavior::NoZMotiveForce,
                appearance: LocomotorAppearance::Treads,
                group_priority: Some(GroupMovementPriority::MovesFront),
            },
            ExpectedProfile {
                kind: LocomotorKind::Wheeled,
                code: 6,
                name: "LocoWheeled",
                speed: 148_548,
                speed_damaged: 104_858,
                min_speed: 0,
                min_turn_speed: 21_845,
                turn_rate: 1_335,
                turn_rate_damaged: 910,
                acceleration: 8_010,
                braking: 10_194,
                lift: 0,
                lift_damaged: 0,
                preferred_height: 0,
                stick_to_ground: true,
                surface: LocomotorSurface::Ground,
                z_axis_behavior: ZAxisBehavior::NoZMotiveForce,
                appearance: LocomotorAppearance::FourWheels,
                group_priority: Some(GroupMovementPriority::MovesFront),
            },
        ];

        for (idx, expected) in expected_profiles.iter().enumerate() {
            let kind = expected.kind;
            assert_eq!(kind, KINDS[idx], "profile order mismatch at index {idx}");
            assert_eq!(kind.code(), expected.code);
            assert_eq!(
                kind.code(),
                u8::try_from(idx).map_err(|_| "code".to_string())?
            );
            assert_eq!(LocomotorKind::from_code(expected.code), Some(kind));
            assert_eq!(LocomotorKind::from_code(7), None);
            assert_eq!(LocomotorKind::from_code(255), None);
            assert_eq!(kind.name(), expected.name);
            assert_eq!(LocomotorKind::from_name(expected.name), Some(kind));
            assert_eq!(LocomotorKind::from_name("unknown"), None);
            assert_eq!(kind.profile(), &LOCOMOTOR_PROFILES[idx]);

            let profile = kind.profile();
            assert_eq!(profile.speed.to_raw(), expected.speed);
            assert_eq!(profile.speed_damaged.to_raw(), expected.speed_damaged);
            assert_eq!(profile.min_speed.to_raw(), expected.min_speed);
            assert_eq!(profile.min_turn_speed.to_raw(), expected.min_turn_speed);
            assert_eq!(profile.turn_rate.to_raw(), expected.turn_rate);
            assert_eq!(
                profile.turn_rate_damaged.to_raw(),
                expected.turn_rate_damaged
            );
            assert_eq!(profile.acceleration.to_raw(), expected.acceleration);
            assert_eq!(profile.braking.to_raw(), expected.braking);
            assert_eq!(profile.lift.to_raw(), expected.lift);
            assert_eq!(profile.lift_damaged.to_raw(), expected.lift_damaged);
            assert_eq!(profile.preferred_height.to_raw(), expected.preferred_height);
            assert_eq!(profile.stick_to_ground, expected.stick_to_ground);
            assert_eq!(profile.surface, expected.surface);
            assert_eq!(profile.z_axis_behavior, expected.z_axis_behavior);
            assert_eq!(profile.appearance, expected.appearance);
            assert_eq!(profile.group_priority, expected.group_priority);
        }

        let data_inputs = [
            DataInputs {
                kind: LocomotorKind::BasicHuman,
                speed_sec: 32,
                speed_damaged_sec: 24,
                turn_deg: 500,
                turn_deg_damaged: 400,
                acceleration_scalar: 150,
                braking_scalar: 150,
                lift_scalar: 0,
                lift_damaged_scalar: 0,
                min_speed_sec: 0,
                min_turn_speed_sec: 0,
                preferred_height_units: 0,
            },
            DataInputs {
                kind: LocomotorKind::Dozer,
                speed_sec: 40,
                speed_damaged_sec: 28,
                turn_deg: 180,
                turn_deg_damaged: 120,
                acceleration_scalar: 80,
                braking_scalar: 120,
                lift_scalar: 0,
                lift_damaged_scalar: 0,
                min_speed_sec: 0,
                min_turn_speed_sec: 0,
                preferred_height_units: 0,
            },
            DataInputs {
                kind: LocomotorKind::Heli,
                speed_sec: 95,
                speed_damaged_sec: 68,
                turn_deg: 180,
                turn_deg_damaged: 120,
                acceleration_scalar: 85,
                braking_scalar: 85,
                lift_scalar: 120,
                lift_damaged_scalar: 80,
                min_speed_sec: 0,
                min_turn_speed_sec: 0,
                preferred_height_units: 75,
            },
            DataInputs {
                kind: LocomotorKind::Infantry,
                speed_sec: 32,
                speed_damaged_sec: 24,
                turn_deg: 500,
                turn_deg_damaged: 400,
                acceleration_scalar: 150,
                braking_scalar: 150,
                lift_scalar: 0,
                lift_damaged_scalar: 0,
                min_speed_sec: 0,
                min_turn_speed_sec: 0,
                preferred_height_units: 0,
            },
            DataInputs {
                kind: LocomotorKind::Jet,
                speed_sec: 145,
                speed_damaged_sec: 105,
                turn_deg: 140,
                turn_deg_damaged: 100,
                acceleration_scalar: 130,
                braking_scalar: 110,
                lift_scalar: 0,
                lift_damaged_scalar: 0,
                min_speed_sec: 45,
                min_turn_speed_sec: 70,
                preferred_height_units: 110,
            },
            DataInputs {
                kind: LocomotorKind::Tank,
                speed_sec: 44,
                speed_damaged_sec: 30,
                turn_deg: 140,
                turn_deg_damaged: 95,
                acceleration_scalar: 70,
                braking_scalar: 100,
                lift_scalar: 0,
                lift_damaged_scalar: 0,
                min_speed_sec: 0,
                min_turn_speed_sec: 0,
                preferred_height_units: 0,
            },
            DataInputs {
                kind: LocomotorKind::Wheeled,
                speed_sec: 68,
                speed_damaged_sec: 48,
                turn_deg: 220,
                turn_deg_damaged: 150,
                acceleration_scalar: 110,
                braking_scalar: 140,
                lift_scalar: 0,
                lift_damaged_scalar: 0,
                min_speed_sec: 0,
                min_turn_speed_sec: 10,
                preferred_height_units: 0,
            },
        ];

        for input in &data_inputs {
            let profile = input.kind.profile();
            let label = input.kind.name();
            let speed = Fixed::from_ratio(input.speed_sec, 30)
                .ok_or_else(|| format!("speed ratio failed for {label}"))?;
            let speed_damaged = Fixed::from_ratio(input.speed_damaged_sec, 30)
                .ok_or_else(|| format!("speed damaged ratio failed for {label}"))?;
            let min_speed = Fixed::from_ratio(input.min_speed_sec, 30)
                .ok_or_else(|| format!("min speed ratio failed for {label}"))?;
            let min_turn_speed = Fixed::from_ratio(input.min_turn_speed_sec, 30)
                .ok_or_else(|| format!("min turn speed ratio failed for {label}"))?;
            let acceleration = Fixed::from_ratio(input.acceleration_scalar, 900)
                .ok_or_else(|| format!("acceleration ratio failed for {label}"))?;
            let braking = Fixed::from_ratio(input.braking_scalar, 900)
                .ok_or_else(|| format!("braking ratio failed for {label}"))?;
            let lift = Fixed::from_ratio(input.lift_scalar, 900)
                .ok_or_else(|| format!("lift ratio failed for {label}"))?;
            let lift_damaged = Fixed::from_ratio(input.lift_damaged_scalar, 900)
                .ok_or_else(|| format!("lift damaged ratio failed for {label}"))?;
            let turn_rate = Angle::from_raw(
                u16::try_from((input.turn_deg * 65_536 + 5_400) / 10_800)
                    .map_err(|_| format!("turn rate failed for {label}"))?,
            );
            let turn_rate_damaged = Angle::from_raw(
                u16::try_from((input.turn_deg_damaged * 65_536 + 5_400) / 10_800)
                    .map_err(|_| format!("turn rate damaged failed for {label}"))?,
            );
            let preferred_height = Fixed::from_int(input.preferred_height_units);

            assert_eq!(profile.speed.to_raw(), speed.to_raw(), "speed {label}");
            assert_eq!(
                profile.speed_damaged.to_raw(),
                speed_damaged.to_raw(),
                "speed damaged {label}"
            );
            assert_eq!(
                profile.min_speed.to_raw(),
                min_speed.to_raw(),
                "min speed {label}"
            );
            assert_eq!(
                profile.min_turn_speed.to_raw(),
                min_turn_speed.to_raw(),
                "min turn speed {label}"
            );
            assert_eq!(
                profile.acceleration.to_raw(),
                acceleration.to_raw(),
                "acceleration {label}"
            );
            assert_eq!(
                profile.braking.to_raw(),
                braking.to_raw(),
                "braking {label}"
            );
            assert_eq!(profile.lift.to_raw(), lift.to_raw(), "lift {label}");
            assert_eq!(
                profile.lift_damaged.to_raw(),
                lift_damaged.to_raw(),
                "lift damaged {label}"
            );
            assert_eq!(
                profile.turn_rate.to_raw(),
                turn_rate.to_raw(),
                "turn rate {label}"
            );
            assert_eq!(
                profile.turn_rate_damaged.to_raw(),
                turn_rate_damaged.to_raw(),
                "turn rate damaged {label}"
            );
            assert_eq!(
                profile.preferred_height.to_raw(),
                preferred_height.to_raw(),
                "preferred height {label}"
            );
        }

        let mut distinct_speeds: Vec<i32> = Vec::new();
        for kind in KINDS {
            let raw_speed = kind.profile().speed.to_raw();
            if !distinct_speeds.contains(&raw_speed) {
                distinct_speeds.push(raw_speed);
            }
        }
        assert!(distinct_speeds.len() >= 5);

        let mut ground_count = 0_usize;
        let mut air_count = 0_usize;
        let mut seen_no_z = false;
        let mut seen_surface_relative = false;
        let mut seen_appearances: Vec<LocomotorAppearance> = Vec::new();
        for kind in KINDS {
            let profile = kind.profile();
            match profile.surface {
                LocomotorSurface::Ground => ground_count += 1,
                LocomotorSurface::Air => air_count += 1,
            }
            assert_eq!(
                profile.stick_to_ground,
                profile.surface == LocomotorSurface::Ground
            );
            match profile.z_axis_behavior {
                ZAxisBehavior::NoZMotiveForce => seen_no_z = true,
                ZAxisBehavior::SurfaceRelativeHeight => seen_surface_relative = true,
            }
            if !seen_appearances.contains(&profile.appearance) {
                seen_appearances.push(profile.appearance);
            }
            let expected_no_priority = matches!(kind, LocomotorKind::Heli | LocomotorKind::Jet);
            assert_eq!(profile.group_priority.is_none(), expected_no_priority);
        }
        assert_eq!(ground_count, 5);
        assert_eq!(air_count, 2);
        assert!(seen_no_z && seen_surface_relative);
        assert_eq!(seen_appearances.len(), 5);
        for appearance in [
            LocomotorAppearance::TwoLegs,
            LocomotorAppearance::Treads,
            LocomotorAppearance::FourWheels,
            LocomotorAppearance::Hover,
            LocomotorAppearance::Wings,
        ] {
            assert!(seen_appearances.contains(&appearance));
        }
        assert!(
            LocomotorKind::Jet.profile().speed.to_raw()
                > LocomotorKind::Tank.profile().speed.to_raw()
        );
        Ok(())
    }

    #[test]
    fn locomotor_effective_damaged_stats_and_lookup() -> Result<(), String> {
        let expected_bounds = [
            (LocomotorKind::BasicHuman, 69_905),
            (LocomotorKind::Dozer, 87_381),
            (LocomotorKind::Heli, 207_531),
            (LocomotorKind::Infantry, 69_905),
            (LocomotorKind::Jet, 316_757),
            (LocomotorKind::Tank, 96_119),
            (LocomotorKind::Wheeled, 148_548),
        ];
        assert_eq!(expected_bounds.len(), LOCOMOTOR_PROFILE_COUNT);
        for (idx, (kind, expected_bound)) in expected_bounds.iter().enumerate() {
            assert_eq!(*kind, KINDS[idx]);
            let profile = kind.profile();
            assert_eq!(
                profile.effective_speed(false).to_raw(),
                profile.speed.to_raw()
            );
            assert_eq!(
                profile.effective_speed(true).to_raw(),
                profile.speed_damaged.to_raw()
            );
            assert_eq!(
                profile.effective_turn_rate(false).to_raw(),
                profile.turn_rate.to_raw()
            );
            assert_eq!(
                profile.effective_turn_rate(true).to_raw(),
                profile.turn_rate_damaged.to_raw()
            );
            let independent_max = profile.speed.to_raw().max(profile.speed_damaged.to_raw());
            assert_eq!(profile.max_speed_bound().to_raw(), independent_max);
            assert_eq!(profile.max_speed_bound().to_raw(), *expected_bound);
            assert!(profile.speed_damaged.to_raw() < profile.speed.to_raw());
            assert!(profile.turn_rate_damaged.to_raw() < profile.turn_rate.to_raw());
        }
        Ok(())
    }
}
