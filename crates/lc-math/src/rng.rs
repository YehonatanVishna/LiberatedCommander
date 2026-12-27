// SPDX-License-Identifier: GPL-3.0-or-later
use crate::Fixed;

/// Deterministic xoshiro256** PRNG with SplitMix64 seed expansion.
///
/// State is four plain `u64`s (trivially serializable and hashable). All arithmetic
/// uses explicit `wrapping_*` so debug and release builds produce identical streams.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogicRng {
    state: [u64; 4],
}

impl LogicRng {
    pub const fn from_state(state: [u64; 4]) -> Self {
        Self { state }
    }

    pub const fn state(&self) -> [u64; 4] {
        self.state
    }

    pub fn from_seed(seed: u64) -> Self {
        let mut sm = seed;
        let mut state = [0_u64; 4];
        for slot in &mut state {
            *slot = Self::splitmix64(&mut sm);
        }
        Self { state }
    }

    fn splitmix64(state: &mut u64) -> u64 {
        *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = *state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn next_u64(&mut self) -> u64 {
        let s = &mut self.state;
        let result = s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = s[1] << 17;

        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);

        result
    }

    /// Uniform integer in `0..bound` (Lemire multiply-high method, modulo-bias-free).
    /// Returns `0` when `bound` is `0` or `1` (never divides by zero).
    pub fn next_u32_below(&mut self, bound: u32) -> u32 {
        if bound <= 1 {
            return 0;
        }
        let prod = u128::from(self.next_u64()) * u128::from(bound);
        match u32::try_from(prod >> 64) {
            Ok(v) => v.min(bound - 1),
            Err(_) => bound - 1,
        }
    }

    /// Uniform Q16.16 value in `[0, 1)` in exact steps of `1/65536`.
    pub fn next_fixed_unit(&mut self) -> Fixed {
        let top16 = (self.next_u64() >> 48) as u16;
        Fixed::from_raw(i32::from(top16))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitmix64_matches_published_reference_vectors() {
        // Canonical SplitMix64(seed=0) reference outputs (stafford/vigna splitmix64.c vectors).
        let mut st = 0_u64;
        assert_eq!(LogicRng::splitmix64(&mut st), 0xE220_A839_7B1D_CDAF);
        assert_eq!(LogicRng::splitmix64(&mut st), 0x6E78_9E6A_A1B9_65F4);
    }

    #[test]
    fn matches_python_reference_xoshiro_golden_sequences() {
        let cases: [(u64, [u64; 5]); 3] = [
            (
                0,
                [
                    0x99EC_5F36_CB75_F2B4,
                    0xBF6E_1F78_4956_452A,
                    0x1A5F_849D_4933_E6E0,
                    0x6AA5_94F1_262D_2D2C,
                    0xBBA5_AD4A_1F84_2E59,
                ],
            ),
            (
                42,
                [
                    0x1578_0B2E_0C2E_C716,
                    0x6104_D986_6D11_3A7E,
                    0xAE17_5332_39E4_99A1,
                    0xECB8_AD47_03B3_60A1,
                    0xFDE6_DC7F_E2EC_5E64,
                ],
            ),
            (
                0xDEAD_BEEF,
                [
                    0xC555_5444_A74D_7E83,
                    0x65C3_0D37_B4B1_6E38,
                    0x54F7_7320_0A4E_FA23,
                    0x429A_ED75_FB95_8AF7,
                    0xFB0E_1DD6_9C25_5B2E,
                ],
            ),
        ];
        for (seed, expected) in cases {
            let mut rng = LogicRng::from_seed(seed);
            for want in expected {
                assert_eq!(rng.next_u64(), want);
            }
        }
    }

    fn draws(seed: u64, bound: u32, count: usize) -> Vec<u32> {
        let mut rng = LogicRng::from_seed(seed);
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            out.push(rng.next_u32_below(bound));
        }
        out
    }

    #[test]
    fn bounded_draws_match_python_lemire_vectors() {
        assert_eq!(
            draws(42, 7, 20),
            vec![0, 2, 4, 6, 6, 5, 5, 5, 5, 4, 4, 2, 5, 2, 4, 6, 4, 5, 4, 4]
        );
        assert_eq!(
            draws(1, 100, 12),
            vec![70, 52, 57, 39, 69, 14, 7, 38, 86, 55, 93, 95]
        );
        assert_eq!(
            draws(7, 1_000_000, 8),
            vec![
                700_576, 278_751, 839_627, 981_097, 990_860, 872_773, 60_752, 104_435
            ]
        );
        assert_eq!(
            draws(99, u32::MAX, 5),
            vec![
                1_497_671_658,
                2_422_361_660,
                1_624_419_167,
                3_674_894_372,
                3_375_637_903
            ]
        );
    }

    #[test]
    fn bounded_draws_are_not_degenerate() {
        let values = draws(42, 7, 20);
        let mut distinct = std::collections::BTreeSet::new();
        for &v in &values {
            assert!(v < 7);
            distinct.insert(v);
        }
        assert!(distinct.len() >= 4, "too few distinct values: {distinct:?}");
        assert!(values.iter().any(|&v| v > 0), "all draws were zero");
    }

    #[test]
    fn bounded_and_fixed_draws_are_reproducible() -> Result<(), Box<dyn std::error::Error>> {
        let mut a = LogicRng::from_seed(777);
        assert_eq!(a.next_u32_below(0), 0);
        assert_eq!(a.next_u32_below(1), 0);
        for _ in 0..10_000 {
            assert!(a.next_u32_below(7) < 7);
            let f = a.next_fixed_unit();
            assert!((Fixed::ZERO..Fixed::ONE).contains(&f));
        }

        let mut c = LogicRng::from_seed(1234);
        let mut d = LogicRng::from_seed(1234);
        for _ in 0..1_000 {
            assert_eq!(c.next_u64(), d.next_u64());
            assert_eq!(c.next_fixed_unit(), d.next_fixed_unit());
        }

        let snapshot = c.state();
        let mut restored = LogicRng::from_state(snapshot);
        assert_eq!(c.next_u64(), restored.next_u64());
        Ok(())
    }
}
