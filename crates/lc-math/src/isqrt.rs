// SPDX-License-Identifier: GPL-3.0-or-later
//! Exact integer square root (floor) without division or input-dependent loops.

/// Returns `floor(sqrt(n))` for every `u128` value, using a fixed 64-iteration
/// bit-restoring loop.
pub const fn isqrt_u128(n: u128) -> u128 {
    let mut rem = n;
    let mut root: u128 = 0;
    let mut bit: u128 = 1u128 << 126;
    let mut i = 0u32;
    while i < 64 {
        let cand = root + bit;
        if rem >= cand {
            rem -= cand;
            root = (root >> 1) + bit;
        } else {
            root >>= 1;
        }
        bit >>= 2;
        i += 1;
    }
    root
}

/// Returns `floor(sqrt(n))` for every `u64` value (`sqrt(u64::MAX) = 2^32 - 1`
/// fits in `u64` exactly).
pub const fn isqrt_u64(n: u64) -> u64 {
    isqrt_u128(n as u128) as u64
}

#[cfg(test)]
mod tests {
    use super::{isqrt_u64, isqrt_u128};

    #[test]
    fn isqrt_u128_small_exhaustive() {
        for n in 0u128..100 {
            let r = isqrt_u128(n);
            assert!(r * r <= n, "r*r > n for n={n}");
            assert!((r + 1) * (r + 1) > n, "(r+1)^2 <= n for n={n}");
        }
    }

    #[test]
    fn isqrt_u128_power_of_two_boundaries() {
        for k in 0u32..=127 {
            let n = 1u128 << k;
            let r = isqrt_u128(n);
            assert!(r * r <= n, "r*r > n for k={k}");
            assert!((r + 1) * (r + 1) > n, "(r+1)^2 <= n for k={k}");
        }
    }

    #[test]
    fn isqrt_u128_special_values() {
        assert_eq!(isqrt_u128(0), 0);
        assert_eq!(isqrt_u128(1), 1);
        assert_eq!(isqrt_u128(4), 2);
        assert_eq!(isqrt_u128(9), 3);
        assert_eq!(isqrt_u128(15), 3);
        assert_eq!(isqrt_u128(16), 4);
        assert_eq!(isqrt_u128(17), 4);
        assert_eq!(isqrt_u128((1u128 << 64) - 1), (1u128 << 32) - 1);
        assert_eq!(isqrt_u128(1u128 << 64), 1u128 << 32);
        // floor(sqrt(2^128 - 1)) == 2^64 - 1 (never square r+1 at u128::MAX).
        assert_eq!(isqrt_u128(u128::MAX), (1u128 << 64) - 1);
    }

    #[test]
    fn isqrt_u64_boundaries() {
        assert_eq!(isqrt_u64(0), 0);
        assert_eq!(isqrt_u64(1), 1);
        assert_eq!(isqrt_u64(u64::from(u32::MAX)), 65_535);
        assert_eq!(isqrt_u64(1u64 << 32), 1u64 << 16);
        assert_eq!(isqrt_u64(u64::MAX), (1u64 << 32) - 1);
        for n in 0u64..100 {
            let r = isqrt_u64(n);
            assert!(r * r <= n, "r*r > n for n={n}");
            assert!((r + 1) * (r + 1) > n, "(r+1)^2 <= n for n={n}");
        }
    }
}
