// SPDX-License-Identifier: GPL-3.0-or-later
//! 2D fixed-point spatial vector helpers.

use core::ops::{Add, Neg, Sub};

use crate::{Fixed, isqrt_u128};

/// 2D vector of Q16.16 fixed-point components.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct FixedVec2 {
    pub x: Fixed,
    pub y: Fixed,
}

impl FixedVec2 {
    pub const ZERO: Self = Self {
        x: Fixed::ZERO,
        y: Fixed::ZERO,
    };

    pub const fn new(x: Fixed, y: Fixed) -> Self {
        Self { x, y }
    }

    /// Dot product using `Fixed` multiply and saturating add.
    pub fn dot(self, other: Self) -> Fixed {
        self.x * other.x + self.y * other.y
    }

    /// Componentwise multiplication by a scalar.
    pub fn scale(self, s: Fixed) -> Self {
        Self::new(self.x * s, self.y * s)
    }

    /// Exact unrounded sum of squared raw components, in Q32.32 (fits `i128`
    /// for all `i32` raw inputs; never saturates).
    pub fn len_sq_q32(self) -> i128 {
        let x = i128::from(self.x.to_raw());
        let y = i128::from(self.y.to_raw());
        x * x + y * y
    }

    /// Exact squared distance in Q32.32 computed from raw component differences
    /// widened to `i128` before subtracting (never saturates).
    pub fn dist_sq_q32(self, other: Self) -> i128 {
        let dx = i128::from(self.x.to_raw()) - i128::from(other.x.to_raw());
        let dy = i128::from(self.y.to_raw()) - i128::from(other.y.to_raw());
        dx * dx + dy * dy
    }

    /// Floor-rounded Q16.16 length, saturating at `Fixed::MAX`.
    pub fn len(self) -> Fixed {
        let r = isqrt_u128(self.len_sq_q32() as u128);
        Fixed::from_raw(r.min(i32::MAX as u128) as i32)
    }

    /// Floor-rounded Q16.16 distance, saturating at `Fixed::MAX`.
    pub fn dist(self, other: Self) -> Fixed {
        let r = isqrt_u128(self.dist_sq_q32(other) as u128);
        Fixed::from_raw(r.min(i32::MAX as u128) as i32)
    }
}

impl Add for FixedVec2 {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl Sub for FixedVec2 {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl Neg for FixedVec2 {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y)
    }
}

#[cfg(test)]
mod tests {
    use super::FixedVec2;
    use crate::Fixed;

    #[test]
    fn zero_and_new() {
        assert_eq!(FixedVec2::ZERO, FixedVec2::new(Fixed::ZERO, Fixed::ZERO));
        assert_eq!(FixedVec2::default(), FixedVec2::ZERO);
    }

    #[test]
    fn add_sub_neg_saturating() {
        let a = FixedVec2::new(Fixed::MAX, Fixed::MIN);
        let addend = FixedVec2::new(Fixed::ONE, Fixed::from_raw(-1));
        let sum = a + addend;
        assert_eq!(sum.x, Fixed::MAX);
        assert_eq!(sum.y, Fixed::MIN);
        let sub_from = FixedVec2::new(Fixed::from_raw(-1), Fixed::ONE);
        let diff = sub_from - a;
        assert_eq!(diff.x, Fixed::MIN);
        assert_eq!(diff.y, Fixed::MAX);
        // Fixed::MIN negates saturating to Fixed::MAX.
        let neg = -FixedVec2::new(Fixed::MIN, Fixed::MAX);
        assert_eq!(neg.x, Fixed::MAX);
        assert_eq!(neg.y, Fixed::from_raw(-i32::MAX));
    }

    #[test]
    fn dot_and_scale() {
        let a = FixedVec2::new(Fixed::ONE, Fixed::ZERO);
        let b = FixedVec2::new(Fixed::ONE, Fixed::ONE);
        assert_eq!(a.dot(b), Fixed::ONE);
        assert_eq!(FixedVec2::ZERO.dot(b), Fixed::ZERO);

        let v = FixedVec2::new(Fixed::from_raw(3 * 65_536), Fixed::from_raw(-4 * 65_536));
        let scaled = v.scale(Fixed::from_raw(65_536));
        assert_eq!(scaled.x, v.x);
        assert_eq!(scaled.y, v.y);

        let halved = v.scale(Fixed::from_raw(32_768));
        assert_eq!(halved.x, Fixed::from_raw(3 * 32_768));
        assert_eq!(halved.y, Fixed::from_raw(-4 * 32_768));
    }

    #[test]
    fn len_sq_and_dist_sq_exact_extremes() {
        let min = i128::from(i32::MIN);
        let max = i128::from(i32::MAX);

        let v = FixedVec2::new(Fixed::MIN, Fixed::MIN);
        assert_eq!(v.len_sq_q32(), min * min + min * min);

        let p = FixedVec2::new(Fixed::MIN, Fixed::ZERO);
        let q = FixedVec2::new(Fixed::MAX, Fixed::ZERO);
        let dx = min - max;
        assert_eq!(p.dist_sq_q32(q), dx * dx);

        let r = FixedVec2::new(Fixed::MAX, Fixed::MIN);
        let s = FixedVec2::new(Fixed::MIN, Fixed::MAX);
        let dy = min - max;
        assert_eq!(r.dist_sq_q32(s), dx * dx + dy * dy);
    }

    #[test]
    fn len_and_dist_results() {
        let three = Fixed::from_raw(3 * 65_536);
        let four = Fixed::from_raw(4 * 65_536);
        let five = Fixed::from_raw(5 * 65_536);
        let a = FixedVec2::new(three, four);
        assert_eq!(a.len(), five);
        assert_eq!(FixedVec2::ZERO.dist(a), five);
        assert_eq!(a.dist(FixedVec2::ZERO), five);
        assert_eq!(a.dist(a), Fixed::ZERO);

        // Saturation at Fixed::MAX for huge magnitudes.
        let far = FixedVec2::new(Fixed::MAX, Fixed::ZERO);
        assert_eq!(far.len(), Fixed::MAX);
        let near = FixedVec2::new(Fixed::MIN, Fixed::ZERO);
        assert_eq!(far.dist(near), Fixed::MAX);
    }
}
