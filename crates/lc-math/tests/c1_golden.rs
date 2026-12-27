// SPDX-License-Identifier: GPL-3.0-or-later
//! Golden-vector integration tests for INC-C1 (`lc-math` spatial/trig layer).

use lc_math::{Angle, Fixed, FixedVec2, atan2, cos, isqrt_u64, isqrt_u128, sin};

const ORACLE_TEXT: &str = include_str!("../../../docs/godot-port/oracles/inc_c1_vectors.txt");

const EXPECTED_COUNTS: [(&str, usize); 6] = [
    ("SQRT", 1399),
    ("SIN", 65536),
    ("COS", 8203),
    ("ATAN", 6338),
    ("VEC2", 707),
    ("SCALE", 400),
];

fn parse_i128(tok: &str) -> Result<i128, String> {
    tok.parse::<i128>()
        .map_err(|e| format!("bad i128 `{tok}`: {e}"))
}

fn parse_i32(tok: &str) -> Result<i32, String> {
    tok.parse::<i32>()
        .map_err(|e| format!("bad i32 `{tok}`: {e}"))
}

fn parse_u128(tok: &str) -> Result<u128, String> {
    tok.parse::<u128>()
        .map_err(|e| format!("bad u128 `{tok}`: {e}"))
}

fn parse_u32(tok: &str) -> Result<u32, String> {
    tok.parse::<u32>()
        .map_err(|e| format!("bad u32 `{tok}`: {e}"))
}

fn parse_angle(tok: &str) -> Result<Angle, String> {
    let raw = parse_u32(tok)?;
    let v = u16::try_from(raw).map_err(|_| format!("angle out of u16 range: {raw}"))?;
    Ok(Angle::from_raw(v))
}

fn oracle_lines() -> impl Iterator<Item = (usize, &'static str)> {
    ORACLE_TEXT.lines().enumerate().filter_map(|(idx, line)| {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            None
        } else {
            Some((idx + 1, trimmed))
        }
    })
}

#[test]
fn golden_isqrt_matches_oracle() -> Result<(), String> {
    let mut count = 0usize;
    for (line_no, line) in oracle_lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.first().copied() != Some("SQRT") {
            continue;
        }
        if parts.len() != 3 {
            return Err(format!(
                "line {line_no}: SQRT expected 3 tokens, got {}",
                parts.len()
            ));
        }
        let n = parse_u128(parts[1])?;
        let expected = parse_u128(parts[2])?;
        assert_eq!(isqrt_u128(n), expected, "line {line_no}: SQRT {n}");
        if let Ok(n64) = u64::try_from(n) {
            let expected64 = u64::try_from(expected)
                .map_err(|_| format!("line {line_no}: expected root {expected} overflows u64"))?;
            assert_eq!(isqrt_u64(n64), expected64, "line {line_no}: SQRT u64 {n64}");
        }
        count += 1;
    }
    assert_eq!(count, 1399, "SQRT vector count");
    Ok(())
}

#[test]
fn golden_sin_matches_oracle() -> Result<(), String> {
    let mut count = 0usize;
    for (line_no, line) in oracle_lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.first().copied() != Some("SIN") {
            continue;
        }
        if parts.len() != 3 {
            return Err(format!(
                "line {line_no}: SIN expected 3 tokens, got {}",
                parts.len()
            ));
        }
        let angle = parse_angle(parts[1])?;
        let expected = parse_i32(parts[2])?;
        assert_eq!(sin(angle).to_raw(), expected, "line {line_no}: SIN");
        count += 1;
    }
    assert_eq!(count, 65536, "SIN vector count");
    Ok(())
}

#[test]
fn golden_cos_matches_oracle() -> Result<(), String> {
    let mut count = 0usize;
    for (line_no, line) in oracle_lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.first().copied() != Some("COS") {
            continue;
        }
        if parts.len() != 3 {
            return Err(format!(
                "line {line_no}: COS expected 3 tokens, got {}",
                parts.len()
            ));
        }
        let angle = parse_angle(parts[1])?;
        let expected = parse_i32(parts[2])?;
        assert_eq!(cos(angle).to_raw(), expected, "line {line_no}: COS");
        count += 1;
    }
    assert_eq!(count, 8203, "COS vector count");
    Ok(())
}

#[test]
fn golden_atan_matches_oracle() -> Result<(), String> {
    let mut count = 0usize;
    for (line_no, line) in oracle_lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.first().copied() != Some("ATAN") {
            continue;
        }
        if parts.len() != 4 {
            return Err(format!(
                "line {line_no}: ATAN expected 4 tokens, got {}",
                parts.len()
            ));
        }
        let y = parse_i32(parts[1])?;
        let x = parse_i32(parts[2])?;
        let expected = parse_angle(parts[3])?;
        let actual = atan2(Fixed::from_raw(y), Fixed::from_raw(x));
        assert_eq!(actual, expected, "line {line_no}: ATAN({y}, {x})");
        count += 1;
    }
    assert_eq!(count, 6338, "ATAN vector count");
    Ok(())
}

#[test]
fn golden_vec2_matches_oracle() -> Result<(), String> {
    let mut count = 0usize;
    for (line_no, line) in oracle_lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.first().copied() != Some("VEC2") {
            continue;
        }
        if parts.len() != 14 {
            return Err(format!(
                "line {line_no}: VEC2 expected 14 tokens, got {}",
                parts.len()
            ));
        }
        let x1 = parse_i32(parts[1])?;
        let y1 = parse_i32(parts[2])?;
        let x2 = parse_i32(parts[3])?;
        let y2 = parse_i32(parts[4])?;
        let expected_dot = parse_i32(parts[5])?;
        let expected_len1 = parse_i32(parts[6])?;
        let expected_len2 = parse_i32(parts[7])?;
        let expected_dist = parse_i32(parts[8])?;
        let expected_dist_sq = parse_i128(parts[9])?;
        let expected_ax = parse_i32(parts[10])?;
        let expected_ay = parse_i32(parts[11])?;
        let expected_sx = parse_i32(parts[12])?;
        let expected_sy = parse_i32(parts[13])?;

        let v1 = FixedVec2::new(Fixed::from_raw(x1), Fixed::from_raw(y1));
        let v2 = FixedVec2::new(Fixed::from_raw(x2), Fixed::from_raw(y2));

        let tag = format!("line {line_no}: VEC2 ({x1},{y1}) ({x2},{y2})");
        assert_eq!(v1.dot(v2).to_raw(), expected_dot, "{tag} dot");
        assert_eq!(v1.len().to_raw(), expected_len1, "{tag} len1");
        assert_eq!(v2.len().to_raw(), expected_len2, "{tag} len2");
        assert_eq!(v1.dist(v2).to_raw(), expected_dist, "{tag} dist");
        assert_eq!(v1.dist_sq_q32(v2), expected_dist_sq, "{tag} dist_sq_q32");

        let sum = v1 + v2;
        assert_eq!(sum.x.to_raw(), expected_ax, "{tag} add.x");
        assert_eq!(sum.y.to_raw(), expected_ay, "{tag} add.y");

        let diff = v1 - v2;
        assert_eq!(diff.x.to_raw(), expected_sx, "{tag} sub.x");
        assert_eq!(diff.y.to_raw(), expected_sy, "{tag} sub.y");

        if count < 10 {
            let xr1 = i128::from(x1);
            let yr1 = i128::from(y1);
            let xr2 = i128::from(x2);
            let yr2 = i128::from(y2);
            assert_eq!(
                v1.len_sq_q32(),
                xr1 * xr1 + yr1 * yr1,
                "{tag} len_sq_q32 v1"
            );
            assert_eq!(
                v2.len_sq_q32(),
                xr2 * xr2 + yr2 * yr2,
                "{tag} len_sq_q32 v2"
            );
        }
        count += 1;
    }
    assert_eq!(count, 707, "VEC2 vector count");
    Ok(())
}

#[test]
fn golden_scale_matches_oracle() -> Result<(), String> {
    let mut count = 0usize;
    for (line_no, line) in oracle_lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.first().copied() != Some("SCALE") {
            continue;
        }
        if parts.len() != 6 {
            return Err(format!(
                "line {line_no}: SCALE expected 6 tokens, got {}",
                parts.len()
            ));
        }
        let x = parse_i32(parts[1])?;
        let y = parse_i32(parts[2])?;
        let s = parse_i32(parts[3])?;
        let expected_sx = parse_i32(parts[4])?;
        let expected_sy = parse_i32(parts[5])?;
        let scaled =
            FixedVec2::new(Fixed::from_raw(x), Fixed::from_raw(y)).scale(Fixed::from_raw(s));
        assert_eq!(scaled.x.to_raw(), expected_sx, "line {line_no}: SCALE sx");
        assert_eq!(scaled.y.to_raw(), expected_sy, "line {line_no}: SCALE sy");
        count += 1;
    }
    assert_eq!(count, 400, "SCALE vector count");
    Ok(())
}

#[test]
fn golden_every_line_is_known_tag_and_counts_match() -> Result<(), String> {
    let mut counts = [0usize; 6];
    let mut total = 0usize;
    for (line_no, line) in oracle_lines() {
        total += 1;
        let tag = line
            .split_whitespace()
            .next()
            .ok_or_else(|| format!("line {line_no}: missing tag"))?;
        let idx = EXPECTED_COUNTS
            .iter()
            .position(|(known, _)| *known == tag)
            .ok_or_else(|| format!("line {line_no}: unknown tag `{tag}`"))?;
        counts[idx] += 1;
    }
    for (i, (tag, expected)) in EXPECTED_COUNTS.iter().enumerate() {
        assert_eq!(counts[i], *expected, "tag {tag} count");
    }
    assert_eq!(total, 82583, "total non-comment non-blank vector count");
    Ok(())
}
