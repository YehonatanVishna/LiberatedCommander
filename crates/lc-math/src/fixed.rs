// SPDX-License-Identifier: GPL-3.0-or-later
use core::ops::{Add, Mul, Neg, Sub};

/// Signed Q16.16 fixed-point value (range roughly [-32768, +32767.99998]).
///
/// Rounding policy for multiplication and division: round half away from zero
/// (symmetric on negative and positive inputs). Addition, subtraction, and
/// negation saturate to `i32` bounds so debug and release builds never diverge.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fixed(i32);

impl Fixed {
    pub const FRAC_BITS: u32 = 16;
    pub const SCALE: i32 = 1 << Self::FRAC_BITS;
    pub const HALF_SCALE: i32 = 1 << (Self::FRAC_BITS - 1);

    pub const ZERO: Self = Self(0);
    pub const ONE: Self = Self(Self::SCALE);
    pub const MIN: Self = Self(i32::MIN);
    pub const MAX: Self = Self(i32::MAX);

    /// Creates a fixed-point value from raw Q16.16 integer bits.
    pub const fn from_raw(raw: i32) -> Self {
        Self(raw)
    }

    /// Returns raw Q16.16 integer bits.
    pub const fn to_raw(self) -> i32 {
        self.0
    }

    /// Creates a fixed-point value from a whole integer (clamped to representable range).
    pub const fn from_int(value: i32) -> Self {
        let clamped = if value < -32768 {
            -32768
        } else if value > 32767 {
            32767
        } else {
            value
        };
        Self(clamped * Self::SCALE)
    }

    /// Creates a fixed-point value from `num / den` with half-away-from-zero rounding.
    /// Returns `None` if `den == 0` (never panics in debug or release).
    pub fn from_ratio(num: i64, den: i64) -> Option<Self> {
        if den == 0 {
            return None;
        }
        let mut n = i128::from(num);
        let mut d = i128::from(den);
        if d < 0 {
            n = -n;
            d = -d;
        }
        // abs(num) * 65536 fits i128 for any i64 num; use saturating arithmetic defensively.
        let scaled = n.saturating_mul(i128::from(Self::SCALE));
        let half = d / 2;
        let q = if scaled >= 0 {
            (scaled + half) / d
        } else {
            -((-scaled + half) / d)
        };
        Some(Self::from_i128_saturating(q))
    }

    /// Fixed-point division `self / rhs` (`None` when `rhs == 0`).
    pub fn checked_div(self, rhs: Self) -> Option<Self> {
        Self::from_ratio(i64::from(self.0), i64::from(rhs.0))
    }

    /// Multiply by a plain integer count with saturation (exact, no rounding loss).
    pub fn mul_int(self, factor: i32) -> Self {
        let prod = i128::from(self.0) * i128::from(factor);
        Self::from_i128_saturating(prod)
    }

    /// Floor to integer toward negative infinity (`-0.5` -> `-1`).
    pub const fn floor_int(self) -> i32 {
        self.0 >> Self::FRAC_BITS
    }

    /// Truncate fractional part toward zero (`-0.5` -> `0`).
    pub const fn trunc_int(self) -> i32 {
        if self.0 >= 0 {
            self.0 >> Self::FRAC_BITS
        } else {
            // Adding SCALE-1 never overflows i32 because self.0 < 0 here.
            (self.0 + (Self::SCALE - 1)) >> Self::FRAC_BITS
        }
    }

    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }

    pub const fn abs(self) -> Self {
        Self(self.0.saturating_abs())
    }

    pub const fn saturating_add(self, rhs: Self) -> Self {
        Self(self.0.saturating_add(rhs.0))
    }

    pub const fn saturating_sub(self, rhs: Self) -> Self {
        Self(self.0.saturating_sub(rhs.0))
    }

    fn from_i128_saturating(value: i128) -> Self {
        let lo = i128::from(i32::MIN);
        let hi = i128::from(i32::MAX);
        let clamped = value.clamp(lo, hi);
        match i32::try_from(clamped) {
            Ok(raw) => Self(raw),
            Err(_) => {
                if value < 0 {
                    Self::MIN
                } else {
                    Self::MAX
                }
            }
        }
    }
}

impl Add for Fixed {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        self.saturating_add(rhs)
    }
}

impl Sub for Fixed {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        self.saturating_sub(rhs)
    }
}

impl Neg for Fixed {
    type Output = Self;
    fn neg(self) -> Self {
        Self(self.0.saturating_neg())
    }
}

impl Mul for Fixed {
    type Output = Self;
    fn mul(self, rhs: Self) -> Self {
        let prod = i128::from(self.0) * i128::from(rhs.0);
        let half = i128::from(Self::HALF_SCALE);
        let scaled = if prod >= 0 {
            (prod + half) >> Self::FRAC_BITS
        } else {
            -((-prod + half) >> Self::FRAC_BITS)
        };
        Self::from_i128_saturating(scaled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_and_integer_construction() {
        assert_eq!(Fixed::from_int(1), Fixed::ONE);
        assert_eq!(Fixed::from_int(-1).to_raw(), -65_536);
        assert_eq!(Fixed::from_int(100_000).floor_int(), 32_767);
        assert_eq!(Fixed::from_int(-100_000).floor_int(), -32_768);
    }

    #[test]
    fn ratio_rounds_half_away_from_zero_symmetrically() {
        // scaled LSB value = num/den * 65536. Exact +0.5 LSB tie is num/den = 1/131072.
        assert_eq!(Fixed::from_ratio(1, 131_072).map(|v| v.to_raw()), Some(1));
        assert_eq!(Fixed::from_ratio(-1, 131_072).map(|v| v.to_raw()), Some(-1));
        assert_eq!(Fixed::from_ratio(1, 131_073).map(|v| v.to_raw()), Some(0));
        assert_eq!(Fixed::from_ratio(1, 131_071).map(|v| v.to_raw()), Some(1));
        assert_eq!(Fixed::from_ratio(1, -2), Fixed::from_ratio(-1, 2));
        assert_eq!(Fixed::from_ratio(1, 0), None);
        assert_eq!(Fixed::ONE.checked_div(Fixed::ZERO), None);
    }

    #[test]
    fn mul_div_and_negative_floor_trunc() {
        let half = Fixed::from_ratio(1, 2).unwrap_or(Fixed::ZERO);
        let quarter = Fixed::from_ratio(1, 4).unwrap_or(Fixed::ZERO);
        assert_eq!(half.to_raw(), 32_768);
        assert_eq!(quarter.to_raw(), 16_384);
        assert_eq!(half * half, quarter);

        let third = Fixed::from_ratio(1, 3).unwrap_or(Fixed::ZERO);
        assert_eq!(third.to_raw(), 21_845);
        let neg_third = -third;
        assert_eq!(neg_third.to_raw(), -21_845);

        // -1.5 has raw value -98304: floor = -2, trunc = -1.
        let neg_one_half = Fixed::from_ratio(-3, 2).unwrap_or(Fixed::ZERO);
        assert_eq!(neg_one_half.to_raw(), -98_304);
        assert_eq!(neg_one_half.floor_int(), -2);
        assert_eq!(neg_one_half.trunc_int(), -1);
        assert_eq!(neg_one_half.abs(), Fixed::from_int(1) + half);

        // 0.25 / 0.5 = 0.5 (raw 32768).
        let div = quarter.checked_div(half);
        assert_eq!(div.map(|v| v.to_raw()), Some(32_768));
        assert_eq!(neg_third.checked_div(Fixed::ONE), Some(neg_third));
    }

    #[test]
    fn arithmetic_saturates_identically_in_debug_and_release() {
        assert_eq!(Fixed::MAX + Fixed::ONE, Fixed::MAX);
        assert_eq!(Fixed::MIN - Fixed::ONE, Fixed::MIN);
        assert_eq!(-Fixed::MIN, Fixed::MAX); // saturating_neg on i32::MIN
        assert_eq!(Fixed::MAX * Fixed::from_int(2), Fixed::MAX);
        assert_eq!(Fixed::MIN * Fixed::from_int(2), Fixed::MIN);
        assert_eq!(Fixed::MIN.abs(), Fixed::MAX);
    }

    #[test]
    fn mul_int_is_exact_for_counts() {
        let v = Fixed::from_ratio(3, 2).unwrap_or(Fixed::ZERO);
        assert_eq!(v.mul_int(4).floor_int(), 6);
        assert_eq!(v.mul_int(-4), Fixed::from_int(-6));
    }
}
