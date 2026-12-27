// SPDX-License-Identifier: GPL-3.0-or-later
use core::ops::{Add, Sub};

use crate::Fixed;

/// Binary angle unit: `0..=65535` covers `[0°, 360°)`. Wraps naturally on u16 overflow.
/// Quarter circle is `16384` (`90°`), half circle is `32768` (`180°`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Angle(u16);

impl Angle {
    pub const ZERO: Self = Self(0);
    pub const DEG_90: Self = Self(16_384);
    pub const DEG_180: Self = Self(32_768);
    pub const DEG_270: Self = Self(49_152);

    pub const fn from_raw(raw: u16) -> Self {
        Self(raw)
    }

    pub const fn to_raw(self) -> u16 {
        self.0
    }

    /// Builds from whole degrees (any positive or negative integer, modulo 360).
    pub fn from_degrees_int(deg: i32) -> Self {
        let norm = deg.rem_euclid(360);
        // norm is in 0..360, so norm * 65536 <= 23,593,984 (fits i32 easily).
        let scaled = (norm * 65_536 + 180) / 360;
        match u16::try_from(scaled) {
            Ok(v) => Self(v),
            Err(_) => Self::ZERO,
        }
    }

    /// Builds from a fixed-point number of degrees (`Fixed` degrees modulo 360).
    pub fn from_degrees_fixed(deg: Fixed) -> Self {
        // Q16.16 raw degrees * (65536 angle units / turn) / (360 deg/turn * 65536 Q16.16) = raw / 360.
        // Round half away from zero before modulo to avoid tiny bias at .5 units.
        let raw = i64::from(deg.to_raw());
        let angle_units = if raw >= 0 {
            (raw + 180) / 360
        } else {
            -((-raw + 180) / 360)
        };
        let rem = angle_units.rem_euclid(65_536);
        match u16::try_from(rem) {
            Ok(v) => Self(v),
            Err(_) => Self::ZERO,
        }
    }

    pub const fn wrapping_add(self, rhs: Self) -> Self {
        Self(self.0.wrapping_add(rhs.0))
    }

    pub const fn wrapping_sub(self, rhs: Self) -> Self {
        Self(self.0.wrapping_sub(rhs.0))
    }

    /// Shortest signed angular delta in `[-32768, +32767]` (`i16` angle units).
    /// For exact 180° opposition (`32768` delta), returns `-32768` deterministically.
    pub fn shortest_delta_to(self, target: Self) -> i16 {
        target.0.wrapping_sub(self.0) as i16
    }

    /// Rotates from `self` toward `target` by at most `max_step` angle units (no overshoot).
    pub fn advance_toward(self, target: Self, max_step: u16) -> Self {
        let delta = self.shortest_delta_to(target);
        if delta >= 0 {
            let mag = delta as u16;
            self.wrapping_add(Self::from_raw(mag.min(max_step)))
        } else {
            // i16::MIN (-32768) wrapping_neg stays -32768; `as u16` maps to 32768 = exact magnitude.
            let mag = delta.wrapping_neg() as u16;
            self.wrapping_sub(Self::from_raw(mag.min(max_step)))
        }
    }
}

impl Add for Angle {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        self.wrapping_add(rhs)
    }
}

impl Sub for Angle {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        self.wrapping_sub(rhs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn degree_conversions_and_cardinals() {
        assert_eq!(Angle::from_degrees_int(0), Angle::ZERO);
        assert_eq!(Angle::from_degrees_int(90), Angle::DEG_90);
        assert_eq!(Angle::from_degrees_int(180), Angle::DEG_180);
        assert_eq!(Angle::from_degrees_int(270), Angle::DEG_270);
        assert_eq!(Angle::from_degrees_int(-90), Angle::DEG_270);
        assert_eq!(Angle::from_degrees_int(360), Angle::ZERO);
        assert_eq!(Angle::from_degrees_int(-450), Angle::DEG_270);
        let ninety_f = Fixed::from_int(90);
        assert_eq!(Angle::from_degrees_fixed(ninety_f), Angle::DEG_90);
        let neg_ninety_f = Fixed::from_int(-90);
        assert_eq!(Angle::from_degrees_fixed(neg_ninety_f), Angle::DEG_270);
    }

    #[test]
    fn wrap_and_shortest_delta_across_zero() {
        let near_max = Angle::from_raw(65_530);
        let near_min = Angle::from_raw(4);
        assert_eq!(near_max + Angle::from_raw(10), near_min);
        assert_eq!(near_min - Angle::from_raw(10), near_max);
        assert_eq!(near_max.shortest_delta_to(near_min), 10);
        assert_eq!(near_min.shortest_delta_to(near_max), -10);
        assert_eq!(Angle::ZERO.shortest_delta_to(Angle::DEG_180), -32_768);
    }

    #[test]
    fn turret_advance_never_overshoots_or_wraps_wrong_way() {
        let from = Angle::from_raw(65_530);
        let to = Angle::from_raw(4); // shortest delta is +10 across wrap
        assert_eq!(from.advance_toward(to, 4), Angle::from_raw(65_534));
        assert_eq!(from.advance_toward(to, 100), to);
        assert_eq!(from.advance_toward(to, 0), from);

        let neg_from = Angle::from_raw(2);
        let neg_to = Angle::from_raw(65_530); // shortest delta is -8 across wrap
        assert_eq!(neg_from.advance_toward(neg_to, 3), Angle::from_raw(65_535));
        assert_eq!(neg_from.advance_toward(neg_to, 100), neg_to);

        // Exact 180-degree tie documented to step negative: 0 - 100 wraps to 65436.
        let half_tie = Angle::ZERO.advance_toward(Angle::DEG_180, 100);
        assert_eq!(half_tie.to_raw(), 65_436);
    }
}
