#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Deterministic oracle generator for Phase 1 canary `INC-C1` (`lc-math` spatial/trig layer).

Produces (as pure bytes so tests can verify freshness without writing files):
- `crates/lc-math/src/trig_table.rs` — SIN quarter-wave table (257 i32 Q16.16 entries) and
  CORDIC atan angle constants (16 i64 binary-angle units).
- `docs/godot-port/oracles/inc_c1_vectors.txt` — whitespace-delimited golden vectors.
- `docs/godot-port/oracles/inc_c1_meta.json` — measured bounds and vector counts.

Orchestrator-only: committed in a dedicated `spec-oracle` commit BEFORE implementation
and hash-locked in `docs/godot-port/LOCKED_ORACLES.json` (REVIEW_RULES.md Rule 4).
"""

from __future__ import annotations

import json
import math
import random
from decimal import Decimal, ROUND_HALF_UP
from pathlib import Path
from typing import Dict, List, Tuple

REPO_ROOT = Path(__file__).resolve().parents[3]

I32_MIN = -(1 << 31)
I32_MAX = (1 << 31) - 1

PREDECLARED_SIN_MAX_ABS_ERROR_LSB = 2
PREDECLARED_ATAN2_MAX_ERROR_ANGLE_UNITS = 8

TRIG_TABLE_REL = "crates/lc-math/src/trig_table.rs"
VECTORS_REL = "docs/godot-port/oracles/inc_c1_vectors.txt"
META_REL = "docs/godot-port/oracles/inc_c1_meta.json"


def round_half_up_nonneg(d: Decimal) -> int:
    """Half-up rounding for non-negative Decimals (= half away from zero for >= 0)."""
    if d < 0:
        raise ValueError("round_half_up_nonneg expects non-negative input")
    return int(d.to_integral_value(rounding=ROUND_HALF_UP))


def round_half_away_dec(d: Decimal) -> int:
    if d >= 0:
        return int(d.to_integral_value(rounding=ROUND_HALF_UP))
    return -int((-d).to_integral_value(rounding=ROUND_HALF_UP))


def build_sin_table() -> List[int]:
    out: List[int] = []
    for k in range(257):
        val = Decimal(math.sin(k * math.pi / 512.0)) * Decimal(65536)
        out.append(round_half_up_nonneg(val))
    if out[0] != 0 or out[256] != 65536:
        raise RuntimeError("sine table endpoint invariant violated")
    return out


def build_atan_table() -> List[int]:
    out: List[int] = []
    for i in range(16):
        units = math.atan(2.0 ** -i) / (2.0 * math.pi) * 65536.0
        frac = units - math.floor(units)
        if abs(frac - 0.5) < 1e-6:
            raise RuntimeError(f"CORDIC atan constant {i} too close to .5 rounding tie: {frac}")
        out.append(round_half_away_dec(Decimal(units)))
    expected_all = [8192, 4836, 2555, 1297, 651, 326, 163, 81, 41, 20, 10, 5, 3, 1, 1, 0]
    if out != expected_all:
        raise RuntimeError(f"unexpected CORDIC atan constants: {out} != {expected_all}")
    return out


def isqrt_u128_model(n: int) -> int:
    """Fixed 64-iteration bit-restoring integer square root on masked u128 (exact floor)."""
    rem = n & ((1 << 128) - 1)
    root = 0
    bit = 1 << 126
    for _ in range(64):
        if rem >= root + bit:
            rem -= root + bit
            root = (root >> 1) + bit
        else:
            root >>= 1
        bit >>= 2
    return root


def sin_model(raw: int, table: List[int]) -> int:
    a = raw & 0xFFFF
    q = (a >> 14) & 3
    offset = a & 0x3FFF
    pos = (16384 - offset) if (q & 1) else offset
    idx = pos >> 6
    rem = pos & 63
    if rem == 0:
        v = table[idx]
    else:
        t0 = table[idx]
        t1 = table[idx + 1]
        num = t0 * (64 - rem) + t1 * rem
        v = (num + 32) // 64
    if q & 2:
        v = -v
    return v


def atan2_model(y_raw: int, x_raw: int, atans: List[int]) -> int:
    if x_raw == 0 and y_raw == 0:
        return 0
    x0 = int(x_raw)
    y0 = int(y_raw)
    if x0 == 0:
        return 16384 if y0 > 0 else 49152
    max_mag = max(abs(x0), abs(y0))
    msb = max_mag.bit_length() - 1  # 0..=31
    shift = 48 - msb  # 17..=48: shared power-of-two left shift (both components scaled identically)
    x = abs(x0) << shift
    y = (-y0 if x0 < 0 else y0) << shift
    if x0 < 0 and y0 >= 0:
        z = 32768
    elif x0 < 0 and y0 < 0:
        z = -32768
    else:
        z = 0
    for i in range(16):
        xi = x >> i  # Python >> on negative int is arithmetic floor shift, same as Rust i64 >>
        yi = y >> i
        if y > 0:
            nx = x + yi
            ny = y - xi
            z = z + atans[i]
        else:
            nx = x - yi
            ny = y + xi
            z = z - atans[i]
        x = nx
        y = ny
    return z & 0xFFFF


def i32_saturating(v: int) -> int:
    return max(I32_MIN, min(I32_MAX, v))


def fixed_mul(a: int, b: int) -> int:
    prod = a * b
    if prod >= 0:
        scaled = (prod + 32768) >> 16
    else:
        scaled = -(((-prod) + 32768) >> 16)
    return i32_saturating(scaled)


def fixed_neg(a: int) -> int:
    return i32_saturating(-a)


def angle_diff_units(a: int, b: int) -> int:
    d = (a - b) & 0xFFFF
    if d > 32768:
        d -= 65536
    return abs(d)


def build_trig_table_rs(table: List[int], atans: List[int]) -> bytes:
    lines = [
        "// SPDX-License-Identifier: GPL-3.0-or-later",
        "// AUTO-GENERATED by tools/asset_gen/godot_port/gen_c1_oracles.py — DO NOT EDIT.",
        "// Hash-locked in docs/godot-port/LOCKED_ORACLES.json (spec-oracle commit).",
        "",
        "/// Quarter-wave sine raw Q16.16 values at `k * pi / 512` for `k` in `0..=256`.",
        "#[rustfmt::skip]",
        "pub(crate) const SIN_Q16_TABLE: [i32; 257] = [",
    ]
    for i in range(0, 257, 8):
        chunk = table[i : i + 8]
        lines.append("    " + ", ".join(str(v) for v in chunk) + ",")
    lines += [
        "];",
        "",
        "/// CORDIC `atan(2^-i)` pre-rotations in binary Angle units (round half away from zero).",
        "#[rustfmt::skip]",
        "pub(crate) const ATAN_CORDIC_ANGLES: [i64; 16] = [",
    ]
    for i in range(0, 16, 8):
        chunk = atans[i : i + 8]
        lines.append("    " + ", ".join(str(v) for v in chunk) + ",")
    lines += ["];", ""]
    return ("\n".join(lines)).encode("utf-8")


def build_vectors(table: List[int], atans: List[int]) -> Tuple[bytes, Dict[str, int], float, int]:
    rng = random.Random(20261227)
    sqrt_lines: List[str] = []
    sin_lines: List[str] = []
    cos_lines: List[str] = []
    atan_lines: List[str] = []
    vec_lines: List[str] = []
    scale_lines: List[str] = []

    # SQRT: exact math.isqrt cross-check on every vector.
    sqrt_ns = [
        0, 1, 2, 3, 4, 8, 9, 15, 16, 17, (1 << 126) - 1, 1 << 126, (1 << 126) + 1,
        (1 << 32) - 1, 1 << 32, (1 << 64) - 1, (1 << 64), (1 << 64) + 1, (1 << 128) - 1,
        3 * (1 << 126), 5 * (1 << 124),
    ]
    for k in range(126):
        v = 1 << k
        sqrt_ns.extend([max(0, v - 1), v, v + 1])
    for _ in range(1000):
        sqrt_ns.append(rng.getrandbits(rng.randint(0, 128)))
    for n in sqrt_ns:
        r_model = isqrt_u128_model(n)
        r_exact = math.isqrt(n)
        if r_model != r_exact:
            raise RuntimeError(f"isqrt model mismatch vs math.isqrt at n={n}: {r_model} != {r_exact}")
        sqrt_lines.append(f"SQRT {n} {r_exact}")

    # SIN: exhaustive over ALL 65,536 u16 Angle values; cross-check max error vs math.sin <= 2 LSB.
    max_sin_err_lsb = 0.0
    for a in range(65536):
        est = sin_model(a, table)
        ex_lsb = math.sin(a * 2.0 * math.pi / 65536.0) * 65536.0
        err = abs(est - ex_lsb)
        if err > max_sin_err_lsb:
            max_sin_err_lsb = err
        if not (abs(est) <= 65536):
            raise RuntimeError(f"sin model out of [-65536, 65536] bounds at angle {a}: {est}")
        sin_lines.append(f"SIN {a} {est}")
    if max_sin_err_lsb > PREDECLARED_SIN_MAX_ABS_ERROR_LSB:
        raise RuntimeError(f"sin max LSB error {max_sin_err_lsb} exceeds predeclared {PREDECLARED_SIN_MAX_ABS_ERROR_LSB}")

    # COS: sin(a + 16384) checked on 8192 stride angles + all quadrant edges.
    cos_angles = sorted(set(list(range(0, 65536, 8)) + [0, 1, 63, 64, 65, 16383, 16384, 16385, 32767, 32768, 32769, 49151, 49152, 49153, 65534, 65535]))
    for a in cos_angles:
        est_sin = sin_model((a + 16384) & 0xFFFF, table)
        ex = math.cos(a * 2.0 * math.pi / 65536.0) * 65536.0
        if abs(est_sin - ex) > PREDECLARED_SIN_MAX_ABS_ERROR_LSB:
            raise RuntimeError(f"cos error exceeds bound at {a}")
        cos_lines.append(f"COS {a} {est_sin}")

    # ATAN2: cardinal/extreme ratio + 360 degree sweep + multi-magnitude random; bit-exact model AND <=8 units vs math.atan2.
    atan_pairs: List[Tuple[int, int]] = [
        (0, 0), (0, 1), (0, -1), (1, 0), (-1, 0), (1, 1), (1, -1), (-1, 1), (-1, -1),
        (I32_MIN, I32_MIN), (I32_MIN, I32_MAX), (I32_MAX, I32_MIN), (I32_MAX, I32_MAX),
        (0, I32_MIN), (0, I32_MAX), (I32_MIN, 0), (I32_MAX, 0),
    ]
    for mag in (1, 2, 7, 65536, 1000000, 1 << 30, I32_MAX):
        for y in (-mag, 0, mag):
            for x in (-mag, 0, mag):
                atan_pairs.append((y, x))
    for x in (1, 2, 3, 5, 10, 100, 65536, 1000000, 1 << 30):
        for y in range(-2000, 2001, 25):
            atan_pairs.append((y, x))
            atan_pairs.append((x, y))
    for deg in range(360):
        rad = deg * math.pi / 180.0
        x = int(round(100 * 65536 * math.cos(rad)))
        y = int(round(100 * 65536 * math.sin(rad)))
        atan_pairs.append((y, x))
    for _ in range(3000):
        bx = rng.randint(1, 32)
        by = rng.randint(1, 32)
        x = rng.randint(-(1 << (bx - 1)), (1 << (bx - 1)) - 1)
        y = rng.randint(-(1 << (by - 1)), (1 << (by - 1)) - 1)
        atan_pairs.append((y, x))

    max_atan_err_units = 0
    for y_raw, x_raw in atan_pairs:
        y_raw = i32_saturating(y_raw)
        x_raw = i32_saturating(x_raw)
        est_u = atan2_model(y_raw, x_raw, atans)
        ex_units = math.atan2(y_raw, x_raw) / (2.0 * math.pi) * 65536.0
        ex_u = round_half_away_dec(Decimal(str(ex_units % 65536.0))) % 65536
        err_u = angle_diff_units(est_u, ex_u)
        if err_u > max_atan_err_units:
            max_atan_err_units = err_u
        if err_u > PREDECLARED_ATAN2_MAX_ERROR_ANGLE_UNITS:
            raise RuntimeError(f"atan2 error {err_u} exceeds predeclared {PREDECLARED_ATAN2_MAX_ERROR_ANGLE_UNITS} at ({y_raw},{x_raw})")
        atan_lines.append(f"ATAN {y_raw} {x_raw} {est_u}")

    # VEC2: dot (Fixed mul/add semantics), len (isqrt floor saturating at i32::MAX), dist, dist_sq_q32 (i128 exact), add, sub.
    fixed_vals = [
        I32_MIN, I32_MIN + 1, -2147483640, -100000000, -6553600, -98304, -65536, -32768, -1,
        0, 1, 2, 32767, 32768, 65535, 65536, 98304, 1000000, 6553600, 100000000, 2147483640, I32_MAX,
    ]
    vec_tuples: List[Tuple[int, int, int, int]] = [
        (0, 0, 0, 0), (65536, 0, 0, 65536), (65536, 65536, -65536, -65536),
        (3 * 65536, 4 * 65536, -3 * 65536, -4 * 65536),
        (I32_MAX, I32_MAX, I32_MIN, I32_MIN), (I32_MIN, I32_MIN, I32_MAX, I32_MAX),
        (I32_MAX, 1, -I32_MAX, -1),
    ]
    for _ in range(700):
        vec_tuples.append((rng.choice(fixed_vals), rng.choice(fixed_vals), rng.choice(fixed_vals), rng.choice(fixed_vals)))
    for x1, y1, x2, y2 in vec_tuples:
        dot = i32_saturating(fixed_mul(x1, x2) + fixed_mul(y1, y2))
        len1 = min(isqrt_u128_model(x1 * x1 + y1 * y1), I32_MAX)
        len2 = min(isqrt_u128_model(x2 * x2 + y2 * y2), I32_MAX)
        dx = x1 - x2
        dy = y1 - y2
        dist_sq = dx * dx + dy * dy
        dist = min(isqrt_u128_model(dist_sq), I32_MAX)
        ax, ay = i32_saturating(x1 + x2), i32_saturating(y1 + y2)
        sx, sy = i32_saturating(x1 - x2), i32_saturating(y1 - y2)
        if len1 != isqrt_u128_model(x1 * x1 + y1 * y1) and x1 * x1 + y1 * y1 < (I32_MAX * I32_MAX + 1):
            raise RuntimeError("len saturation invariant broken")
        vec_lines.append(f"VEC2 {x1} {y1} {x2} {y2} {dot} {len1} {len2} {dist} {dist_sq} {ax} {ay} {sx} {sy}")

    # SCALE: componentwise Fixed mul by scalar s.
    scale_scalars = [-I32_MAX, -131072, -65536, -32768, -1, 0, 1, 32768, 65536, 98304, 131072, I32_MAX]
    for _ in range(400):
        scale_lines_raw = (rng.choice(fixed_vals), rng.choice(fixed_vals), rng.choice(scale_scalars))
        x, y, s = scale_lines_raw
        scale_lines.append(f"SCALE {x} {y} {s} {fixed_mul(x, s)} {fixed_mul(y, s)}")

    all_lines = (
        ["# INC-C1 golden vectors — hash-locked oracle (tag + space-separated decimal integers)"]
        + sqrt_lines
        + sin_lines
        + cos_lines
        + atan_lines
        + vec_lines
        + scale_lines
    )
    counts = {
        "SQRT": len(sqrt_lines),
        "SIN": len(sin_lines),
        "COS": len(cos_lines),
        "ATAN": len(atan_lines),
        "VEC2": len(vec_lines),
        "SCALE": len(scale_lines),
    }
    text = "\n".join(all_lines) + "\n"
    return text.encode("utf-8"), counts, max_sin_err_lsb, max_atan_err_units


def build_oracle_payloads() -> Dict[str, bytes]:
    table = build_sin_table()
    atans = build_atan_table()
    vec_bytes, counts, max_sin_err, max_atan_err = build_vectors(table, atans)
    meta = {
        "schema_version": 1,
        "increment": "INC-C1",
        "sin_table_quarter_intervals": 256,
        "sin_angle_step_units": 64,
        "cordic_iterations": 16,
        "cordic_normalization_msb_bit": 48,
        "predeclared_sin_max_abs_error_lsb": PREDECLARED_SIN_MAX_ABS_ERROR_LSB,
        "measured_sin_max_abs_error_lsb_all_65536": round(max_sin_err, 6),
        "predeclared_atan2_max_error_angle_units": PREDECLARED_ATAN2_MAX_ERROR_ANGLE_UNITS,
        "measured_atan2_max_error_angle_units_vectors": max_atan_err,
        "counts": counts,
    }
    meta_bytes = (json.dumps(meta, indent=2, sort_keys=True) + "\n").encode("utf-8")
    return {
        TRIG_TABLE_REL: build_trig_table_rs(table, atans),
        VECTORS_REL: vec_bytes,
        META_REL: meta_bytes,
    }


def main() -> int:
    payloads = build_oracle_payloads()
    for rel, data in payloads.items():
        p = REPO_ROOT / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(data)
        print(f"Wrote {rel} ({len(data)} bytes)")
    meta = json.loads(payloads[META_REL].decode("utf-8"))
    print("Meta:", json.dumps(meta, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
