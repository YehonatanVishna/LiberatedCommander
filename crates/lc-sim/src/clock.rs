// SPDX-License-Identifier: GPL-3.0-or-later
//! Core simulation tick clock constants, phase schedule, and exact time conversion.

use lc_math::Fixed;

pub const LOGIC_TICKS_PER_SECOND: u32 = 30;
/// 1/30 second in Q16.16 (`Fixed::from_ratio(1, 30)` = raw 2185, half-away-from-zero).
pub const TICK_DURATION_RAW: i32 = 2_185;
pub const TICK_DURATION: Fixed = Fixed::from_raw(TICK_DURATION_RAW);

/// Fixed 12-phase tick schedule order per the plan tick schedule.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum SimPhase {
    CommandDrain = 1,
    StrategicAi = 2,
    PlayerTimers = 3,
    Production = 4,
    UnitAi = 5,
    Movement = 6,
    PartitionContacts = 7,
    Combat = 8,
    DeathCleanup = 9,
    XpRanks = 10,
    Shroud = 11,
    VictoryBookkeeping = 12,
}

impl SimPhase {
    pub const ALL: [Self; 12] = [
        Self::CommandDrain,
        Self::StrategicAi,
        Self::PlayerTimers,
        Self::Production,
        Self::UnitAi,
        Self::Movement,
        Self::PartitionContacts,
        Self::Combat,
        Self::DeathCleanup,
        Self::XpRanks,
        Self::Shroud,
        Self::VictoryBookkeeping,
    ];

    pub const fn number(self) -> u8 {
        self as u8
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CommandDrain => "command_drain",
            Self::StrategicAi => "strategic_ai",
            Self::PlayerTimers => "player_timers",
            Self::Production => "production",
            Self::UnitAi => "unit_ai",
            Self::Movement => "movement",
            Self::PartitionContacts => "partition_contacts",
            Self::Combat => "combat",
            Self::DeathCleanup => "death_cleanup",
            Self::XpRanks => "xp_ranks",
            Self::Shroud => "shroud",
            Self::VictoryBookkeeping => "victory_bookkeeping",
        }
    }
}

/// Exact ceil(ms * 30 / 1000) using u128 intermediates; never panics or wraps.
pub fn ms_to_ticks_ceil(ms: u64) -> u64 {
    let scaled = u128::from(ms) * u128::from(LOGIC_TICKS_PER_SECOND);
    let ticks = scaled.div_ceil(1_000_u128);
    u64::try_from(ticks).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ms_to_ticks_ceil_exact_values_and_u64_max() -> Result<(), String> {
        let cases = [
            (0_u64, 0_u64),
            (1, 1),
            (33, 1),
            (34, 2),
            (1_000, 30),
            (1_500, 45),
            (2_001, 61),
            (2_999, 90),
            (3_000, 90),
            (3_001, 91),
            (1_000_000, 30_000),
        ];
        for (ms, expected) in cases {
            assert_eq!(ms_to_ticks_ceil(ms), expected, "ms={ms}");
        }
        const EXPECTED_MAX_TICKS: u64 = 553_402_322_211_286_549;
        assert_eq!(ms_to_ticks_ceil(u64::MAX), EXPECTED_MAX_TICKS);
        let samples = [
            0_u64,
            1,
            33,
            34,
            100,
            1_000,
            2_000,
            3_000,
            1_000_000,
            2_000_000,
            5_000_000,
            u64::MAX,
        ];
        let mut prev = 0_u64;
        let mut distinct: Vec<u64> = Vec::new();
        for ms in samples {
            let ticks = ms_to_ticks_ceil(ms);
            assert!(ticks >= prev, "not monotonic at ms={ms}");
            if !distinct.contains(&ticks) {
                distinct.push(ticks);
            }
            prev = ticks;
        }
        assert!(distinct.len() >= 5);
        Ok(())
    }

    #[test]
    fn sim_phase_schedule_is_contiguous_and_named() {
        let expected_names = [
            "command_drain",
            "strategic_ai",
            "player_timers",
            "production",
            "unit_ai",
            "movement",
            "partition_contacts",
            "combat",
            "death_cleanup",
            "xp_ranks",
            "shroud",
            "victory_bookkeeping",
        ];
        assert_eq!(SimPhase::ALL.len(), 12);
        assert_eq!(expected_names.len(), SimPhase::ALL.len());
        assert_eq!(SimPhase::CommandDrain.number(), 1);
        assert_eq!(SimPhase::VictoryBookkeeping.number(), 12);
        for (idx, phase) in SimPhase::ALL.iter().enumerate() {
            assert_eq!(usize::from(phase.number()), idx + 1);
            assert_eq!(phase.as_str(), expected_names[idx]);
            assert!(!phase.as_str().is_empty());
            if idx > 0 {
                let prev = SimPhase::ALL[idx - 1];
                assert!(prev < *phase);
                assert!(prev.number() < phase.number());
            }
        }
        let mut sorted_phases = SimPhase::ALL;
        sorted_phases.sort();
        assert_eq!(sorted_phases, SimPhase::ALL);
        let mut sorted_names = expected_names;
        sorted_names.sort();
        let mut unique_names = sorted_names.to_vec();
        unique_names.dedup();
        assert_eq!(unique_names.len(), expected_names.len());
    }
}
