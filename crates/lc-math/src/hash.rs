// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{Angle, Fixed};

const P1: u64 = 11_400_714_785_074_694_791;
const P2: u64 = 14_029_467_366_897_019_727;
const P3: u64 = 1_609_587_929_392_839_161;
const P4: u64 = 9_650_029_242_287_828_579;
const P5: u64 = 2_870_177_450_012_600_261;

#[inline]
fn round(acc: u64, input: u64) -> u64 {
    acc.wrapping_add(input.wrapping_mul(P2))
        .rotate_left(31)
        .wrapping_mul(P1)
}

#[inline]
fn merge_round(acc: u64, val: u64) -> u64 {
    (acc ^ round(0, val)).wrapping_mul(P1).wrapping_add(P4)
}

#[inline]
fn avalanche(mut h: u64) -> u64 {
    h ^= h >> 33;
    h = h.wrapping_mul(P2);
    h ^= h >> 29;
    h = h.wrapping_mul(P3);
    h ^ (h >> 32)
}

/// Canonical xxHash64 implementation (64-bit hash, fixed endianness reads).
pub fn xxhash64(seed: u64, data: &[u8]) -> u64 {
    let len = data.len();
    let mut pos = 0_usize;

    let mut h = if len >= 32 {
        let mut v1 = seed.wrapping_add(P1).wrapping_add(P2);
        let mut v2 = seed.wrapping_add(P2);
        let mut v3 = seed;
        let mut v4 = seed.wrapping_sub(P1);
        while pos <= len - 32 {
            v1 = round(v1, read_u64_le(&data[pos..pos + 8]));
            v2 = round(v2, read_u64_le(&data[pos + 8..pos + 16]));
            v3 = round(v3, read_u64_le(&data[pos + 16..pos + 24]));
            v4 = round(v4, read_u64_le(&data[pos + 24..pos + 32]));
            pos += 32;
        }
        let acc = v1
            .rotate_left(1)
            .wrapping_add(v2.rotate_left(7))
            .wrapping_add(v3.rotate_left(12))
            .wrapping_add(v4.rotate_left(18));
        merge_round(merge_round(merge_round(merge_round(acc, v1), v2), v3), v4)
    } else {
        seed.wrapping_add(P5)
    };

    h = h.wrapping_add(u64::try_from(len).unwrap_or(u64::MAX));

    while pos + 8 <= len {
        let k = round(0, read_u64_le(&data[pos..pos + 8]));
        h ^= k;
        h = h.rotate_left(27).wrapping_mul(P1).wrapping_add(P4);
        pos += 8;
    }
    if pos + 4 <= len {
        h ^= read_u32_le(&data[pos..pos + 4]).wrapping_mul(P1);
        h = h.rotate_left(23).wrapping_mul(P2).wrapping_add(P3);
        pos += 4;
    }
    while pos < len {
        h ^= u64::from(data[pos]).wrapping_mul(P5);
        h = h.rotate_left(11).wrapping_mul(P1);
        pos += 1;
    }

    avalanche(h)
}

#[inline]
fn read_u64_le(bytes: &[u8]) -> u64 {
    u64::from(bytes[0])
        | (u64::from(bytes[1]) << 8)
        | (u64::from(bytes[2]) << 16)
        | (u64::from(bytes[3]) << 24)
        | (u64::from(bytes[4]) << 32)
        | (u64::from(bytes[5]) << 40)
        | (u64::from(bytes[6]) << 48)
        | (u64::from(bytes[7]) << 56)
}

#[inline]
fn read_u32_le(bytes: &[u8]) -> u64 {
    u64::from(bytes[0])
        | (u64::from(bytes[1]) << 8)
        | (u64::from(bytes[2]) << 16)
        | (u64::from(bytes[3]) << 24)
}

/// Error returned when a canonical write cannot be represented in the wire format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanonicalWriteError;

impl core::fmt::Display for CanonicalWriteError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "canonical write error: value exceeds u32 length prefix")
    }
}

impl std::error::Error for CanonicalWriteError {}

/// Canonical little-endian byte writer for deterministic state hashing and snapshots.
#[derive(Default, Debug)]
pub struct CanonicalWriter {
    buf: Vec<u8>,
}

impl CanonicalWriter {
    pub fn new() -> Self {
        Self { buf: Vec::new() }
    }

    pub fn write_u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    pub fn write_bool(&mut self, v: bool) {
        self.buf.push(u8::from(v));
    }

    pub fn write_u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_i32(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_fixed(&mut self, v: Fixed) {
        self.write_i32(v.to_raw());
    }

    pub fn write_angle(&mut self, v: Angle) {
        self.write_u16(v.to_raw());
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    pub fn write_str(&mut self, s: &str) -> Result<(), CanonicalWriteError> {
        let n = u32::try_from(s.len()).map_err(|_| CanonicalWriteError)?;
        self.write_u32(n);
        self.buf.extend_from_slice(s.as_bytes());
        Ok(())
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.buf
    }

    pub fn xxhash64(&self, seed: u64) -> u64 {
        xxhash64(seed, &self.buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xxhash64_matches_python_reference_vectors() {
        assert_eq!(xxhash64(0, b""), 0xEF46_DB37_51D8_E999);
        assert_eq!(xxhash64(0, b"a"), 0xD24E_C4F1_A98C_6E5B);
        assert_eq!(xxhash64(0, b"abc"), 0x44BC_2CF5_AD77_0999);
        assert_eq!(xxhash64(1, b""), 0xD5AF_BA13_36A3_BE4B);
        let bytes: Vec<u8> = (0..=255_u8).collect();
        assert_eq!(
            xxhash64(0x9E37_79B1_85EB_CA87, &bytes),
            0x0B8D_47FE_1516_AF3E
        );
        assert_eq!(
            xxhash64(42, b"LiberatedCommander fixed-point deterministic state"),
            0x6D2C_A443_FB30_A5FC
        );
    }

    #[test]
    fn canonical_writer_is_little_endian_and_deterministic() {
        let mut w = CanonicalWriter::new();
        w.write_u8(1);
        w.write_u16(0x0203);
        w.write_u32(0x0405_0607);
        assert_eq!(w.as_slice(), &[1, 3, 2, 7, 6, 5, 4]);
        assert_eq!(w.xxhash64(0), xxhash64(0, w.as_slice()));
    }

    #[test]
    fn write_str_prefixes_length_and_writes_bytes() -> Result<(), Box<dyn std::error::Error>> {
        let mut w = CanonicalWriter::new();
        w.write_str("abc")?;
        assert_eq!(w.as_slice(), &[3, 0, 0, 0, b'a', b'b', b'c']);
        Ok(())
    }
}
