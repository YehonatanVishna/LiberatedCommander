// SPDX-License-Identifier: GPL-3.0-or-later
//! Fixed-point sine/cosine (quarter-wave linear-interpolated LUT) and CORDIC `atan2`.

use crate::trig_table::{ATAN_CORDIC_ANGLES, SIN_Q16_TABLE};
use crate::{Angle, Fixed};

/// Sine of a binary `Angle`, returned as Q16.16 raw value in `[-65536, 65536]`.
pub fn sin(angle: Angle) -> Fixed {
    let a = u32::from(angle.to_raw());
    let q = (a >> 14) & 3;
    let offset = a & 0x3FFF;
    let pos: u32 = if (q & 1) != 0 { 16384 - offset } else { offset };
    let idx = (pos >> 6) as usize;
    let rem = i128::from(pos & 63);
    let v: i128 = if rem == 0 {
        i128::from(SIN_Q16_TABLE[idx])
    } else {
        // rem != 0 implies pos <= 16383, so idx <= 255 and idx + 1 <= 256 is in bounds.
        let t0 = i128::from(SIN_Q16_TABLE[idx]);
        let t1 = i128::from(SIN_Q16_TABLE[idx + 1]);
        (t0 * (64 - rem) + t1 * rem + 32) / 64
    };
    let signed = if (q & 2) != 0 { -v } else { v };
    Fixed::from_raw(signed as i32)
}

/// Cosine of a binary `Angle` (sine shifted by 90 degrees).
pub fn cos(angle: Angle) -> Fixed {
    sin(angle.wrapping_add(Angle::DEG_90))
}

/// Fixed-point `atan2(y, x)` in binary angle units (0..=65535 covering `[0, 360°)`).
///
/// Parameter order is `y` first, `x` second (matching `libm`/`math.atan2`).
/// Uses a 16-iteration CORDIC vectoring loop after a shared power-of-two
/// pre-normalization shift.
pub fn atan2(y: Fixed, x: Fixed) -> Angle {
    let x_raw = x.to_raw();
    let y_raw = y.to_raw();
    if x_raw == 0 && y_raw == 0 {
        return Angle::ZERO;
    }
    if x_raw == 0 {
        return if y_raw > 0 {
            Angle::DEG_90
        } else {
            Angle::DEG_270
        };
    }

    let x0 = i64::from(x_raw);
    let y0 = i64::from(y_raw);
    // Both raw values fit in i32, so abs() <= 2^31 fits i64.
    let max_mag: u64 = x0.unsigned_abs().max(y0.unsigned_abs());
    let msb: u32 = 63 - max_mag.leading_zeros();
    // msb in 0..=31 -> shift in 17..=48; shared by both components.
    let shift: u32 = 48 - msb;
    // After shifting, max(|x|, |y|) < 2^49, which fits i64 with ample headroom.
    let mut xv: i64 = x0.abs() << shift;
    let mut yv: i64 = (if x0 < 0 { -y0 } else { y0 }) << shift;
    let mut z: i64 = if x0 < 0 && y0 >= 0 {
        32768
    } else if x0 < 0 && y0 < 0 {
        -32768
    } else {
        0
    };

    for (i, &atan_i) in ATAN_CORDIC_ANGLES.iter().enumerate() {
        let sh = i as u32;
        let xi = xv >> sh;
        let yi = yv >> sh;
        if yv > 0 {
            let nx = xv + yi;
            let ny = yv - xi;
            xv = nx;
            yv = ny;
            z += atan_i;
        } else {
            let nx = xv - yi;
            let ny = yv + xi;
            xv = nx;
            yv = ny;
            z -= atan_i;
        }
    }

    Angle::from_raw((z & 0xFFFF) as u16)
}

#[cfg(test)]
mod tests {
    use super::{atan2, cos, sin};
    use crate::{Angle, Fixed};

    #[test]
    fn sin_cardinals_exact() {
        assert_eq!(sin(Angle::ZERO).to_raw(), 0);
        assert_eq!(sin(Angle::DEG_90).to_raw(), 65_536);
        assert_eq!(sin(Angle::DEG_180).to_raw(), 0);
        assert_eq!(sin(Angle::DEG_270).to_raw(), -65_536);
        assert_eq!(sin(Angle::from_raw(16_384)).to_raw(), 65_536);
        assert_eq!(sin(Angle::from_raw(49_152)).to_raw(), -65_536);
    }

    #[test]
    fn cos_cardinals_exact() {
        assert_eq!(cos(Angle::ZERO).to_raw(), 65_536);
        assert_eq!(cos(Angle::DEG_90).to_raw(), 0);
        assert_eq!(cos(Angle::DEG_180).to_raw(), -65_536);
        assert_eq!(cos(Angle::DEG_270).to_raw(), 0);
    }

    #[test]
    fn sin_cos_bounds_all_angles() {
        for raw in 0..=u16::MAX {
            let a = Angle::from_raw(raw);
            let s = sin(a).to_raw();
            let c = cos(a).to_raw();
            assert!((-65_536..=65_536).contains(&s), "sin out of bounds: {s}");
            assert!((-65_536..=65_536).contains(&c), "cos out of bounds: {c}");
        }
    }

    #[test]
    fn atan2_cardinals_exact() {
        let zero = Fixed::ZERO;
        let pos1 = Fixed::from_raw(65_536);
        let neg1 = Fixed::from_raw(-65_536);
        let min1 = Fixed::from_raw(-1);
        assert_eq!(atan2(zero, zero), Angle::ZERO);
        // y = 0, x > 0 -> 0
        assert_eq!(atan2(zero, pos1), Angle::ZERO);
        // y > 0, x = 0 -> 90 degrees
        assert_eq!(atan2(pos1, zero), Angle::DEG_90);
        // y = 0, x < 0 -> 180 degrees
        assert_eq!(atan2(zero, neg1), Angle::DEG_180);
        // y < 0, x = 0 -> 270 degrees
        assert_eq!(atan2(min1, zero), Angle::DEG_270);
        // y = Fixed::MIN raw, x = 0 -> 270 degrees
        assert_eq!(atan2(Fixed::MIN, zero), Angle::DEG_270);
        // y = 0, x = Fixed::MIN raw -> 180 degrees
        assert_eq!(atan2(zero, Fixed::MIN), Angle::DEG_180);
    }
}
