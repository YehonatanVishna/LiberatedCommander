# SPDX-License-Identifier: GPL-3.0-or-later
"""Independent verification of hash-locked INC-C1 golden oracles (no skips, stdlib only)."""

from __future__ import annotations

import hashlib
import json
import math
import unittest
from pathlib import Path

from tools.asset_gen.godot_port import gen_c1_oracles

REPO_ROOT = Path(__file__).resolve().parents[4]
ORACLE_LOCK_PATH = REPO_ROOT / "docs" / "godot-port" / "LOCKED_ORACLES.json"

EXPECTED_COUNTS = {
    "SQRT": 1399,
    "SIN": 65536,
    "COS": 8203,
    "ATAN": 6338,
    "VEC2": 707,
    "SCALE": 400,
}
# Counts of whitespace-separated tokens per line INCLUDING the leading tag (`len(line.split(" "))`).
EXPECTED_TOKEN_COUNTS = {"SQRT": 3, "SIN": 3, "COS": 3, "ATAN": 4, "VEC2": 14, "SCALE": 6}

C1_LOCKED_FILES = (
    "tools/asset_gen/godot_port/gen_c1_oracles.py",
    "crates/lc-math/src/trig_table.rs",
    "docs/godot-port/oracles/inc_c1_vectors.txt",
    "docs/godot-port/oracles/inc_c1_meta.json",
)


def _i32_sat(v: int) -> int:
    if v < -(1 << 31):
        return -(1 << 31)
    if v > (1 << 31) - 1:
        return (1 << 31) - 1
    return v


def _independent_fixed_mul(a: int, b: int) -> int:
    # Independent derivation: Q16.16 raw product scaled by 2^16 with symmetric half-up rounding.
    p = a * b
    q = (abs(p) * 2 + (1 << 16)) // (2 << 16)
    # Note: (abs(p) + 32768) // 65536 is identical for integer p; cross-check both forms below.
    q2 = (abs(p) + 32768) >> 16
    assert q == q2, (a, b, q, q2)
    return _i32_sat(q if p >= 0 else -q)


def _angle_err_units(a: int, b: int) -> int:
    diff = (a - b) % 65536
    return min(diff, 65536 - diff)


class C1OracleTests(unittest.TestCase):
    def test_all_locked_manifest_hashes_match(self):
        lock = json.loads(ORACLE_LOCK_PATH.read_text(encoding="utf-8"))
        files = lock["files"]
        for rel in C1_LOCKED_FILES:
            self.assertIn(rel, files, f"C1 oracle file missing from LOCKED_ORACLES.json: {rel}")
        for rel, expected_sha in files.items():
            p = REPO_ROOT / rel
            self.assertTrue(p.is_file(), f"locked file missing on disk: {rel}")
            actual_sha = hashlib.sha256(p.read_bytes()).hexdigest()
            self.assertEqual(actual_sha, expected_sha, f"SHA-256 mismatch for locked file {rel}")

    def test_locked_oracles_match_generator_bytes_exactly(self):
        trig_txt = (REPO_ROOT / "crates" / "lc-math" / "src" / "trig_table.rs").read_text(encoding="utf-8")
        self.assertEqual(
            trig_txt.count("#[rustfmt::skip]"), 2,
            "locked Rust tables must carry #[rustfmt::skip] so cargo fmt never reflows and changes SHA-256",
        )
        payloads = gen_c1_oracles.build_oracle_payloads()
        self.assertEqual(len(payloads), 3)
        for rel, expected_bytes in payloads.items():
            on_disk = (REPO_ROOT / rel).read_bytes()
            self.assertEqual(on_disk, expected_bytes, f"oracle file stale or hand-edited: {rel}")

    def test_vector_file_semantics_and_counts_against_math_reference(self):
        meta = json.loads((REPO_ROOT / gen_c1_oracles.META_REL).read_text(encoding="utf-8"))
        self.assertEqual(meta["counts"], EXPECTED_COUNTS)
        self.assertLessEqual(meta["measured_sin_max_abs_error_lsb_all_65536"], 2.0)
        self.assertLessEqual(meta["measured_atan2_max_error_angle_units_vectors"], 8)
        self.assertEqual(meta["predeclared_sin_max_abs_error_lsb"], 2)
        self.assertEqual(meta["predeclared_atan2_max_error_angle_units"], 8)

        raw_text = (REPO_ROOT / gen_c1_oracles.VECTORS_REL).read_bytes().decode("utf-8")
        self.assertNotIn("\r", raw_text, "oracle vector file must be pure LF")

        seen_counts = {k: 0 for k in EXPECTED_COUNTS}
        sin_angles = set()
        atan_outputs = set()
        max_sin_err = 0.0
        max_atan_err = 0

        for lineno, line in enumerate(raw_text.split("\n"), start=1):
            if not line or line.startswith("#"):
                continue
            parts = line.split(" ")
            tag = parts[0]
            self.assertIn(tag, EXPECTED_COUNTS, f"unknown tag at line {lineno}: {tag}")
            self.assertEqual(
                len(parts), EXPECTED_TOKEN_COUNTS[tag],
                f"wrong token count for {tag} at line {lineno}: {len(parts)}",
            )
            nums = [int(tok) for tok in parts[1:]]
            seen_counts[tag] += 1

            if tag == "SQRT":
                (n, root) = nums
                self.assertGreaterEqual(n, 0)
                self.assertLess(n, 1 << 128)
                self.assertEqual(root, math.isqrt(n), f"SQRT mismatch at line {lineno}")
            elif tag == "SIN":
                (a, val) = nums
                self.assertTrue(0 <= a < 65536)
                sin_angles.add(a)
                err = abs(val - math.sin(a * 2.0 * math.pi / 65536.0) * 65536.0)
                if err > max_sin_err:
                    max_sin_err = err
                self.assertLessEqual(err, 2.0, f"SIN error {err} > 2 LSB at line {lineno}")
            elif tag == "COS":
                (a, val) = nums
                self.assertTrue(0 <= a < 65536)
                err = abs(val - math.cos(a * 2.0 * math.pi / 65536.0) * 65536.0)
                self.assertLessEqual(err, 2.0, f"COS error {err} > 2 LSB at line {lineno}")
            elif tag == "ATAN":
                (y, x, ang) = nums
                self.assertTrue(0 <= ang < 65536)
                atan_outputs.add(ang)
                ex = (math.atan2(y, x) / (2.0 * math.pi)) * 65536.0
                ex_u = int(DecimalRoundHalfAway(ex % 65536.0)) % 65536
                err_u = _angle_err_units(ang, ex_u)
                if err_u > max_atan_err:
                    max_atan_err = err_u
                self.assertLessEqual(err_u, 8, f"ATAN error {err_u} > 8 units at line {lineno}: ({y},{x})")
            elif tag == "VEC2":
                x1, y1, x2, y2, dot, len1, len2, dist, dist_sq, ax, ay, sx, sy = nums
                self.assertEqual(dot, _i32_sat(_independent_fixed_mul(x1, x2) + _independent_fixed_mul(y1, y2)))
                self.assertEqual(len1, min(math.isqrt(x1 * x1 + y1 * y1), (1 << 31) - 1))
                self.assertEqual(len2, min(math.isqrt(x2 * x2 + y2 * y2), (1 << 31) - 1))
                self.assertEqual(dist_sq, (x1 - x2) * (x1 - x2) + (y1 - y2) * (y1 - y2))
                self.assertEqual(dist, min(math.isqrt(dist_sq), (1 << 31) - 1))
                self.assertEqual(ax, _i32_sat(x1 + x2))
                self.assertEqual(ay, _i32_sat(y1 + y2))
                self.assertEqual(sx, _i32_sat(x1 - x2))
                self.assertEqual(sy, _i32_sat(y1 - y2))
            elif tag == "SCALE":
                x, y, s, ex, ey = nums
                self.assertEqual(ex, _independent_fixed_mul(x, s))
                self.assertEqual(ey, _independent_fixed_mul(y, s))

        self.assertEqual(seen_counts, EXPECTED_COUNTS)
        self.assertEqual(sin_angles, set(range(65536)), "SIN golden file must cover all 65,536 angles")
        self.assertGreater(len(atan_outputs), 1000, "ATAN outputs degenerate")
        # Non-degeneracy: ATAN must include both near-0 and far-quadrant directions.
        self.assertIn(0, atan_outputs)
        self.assertIn(16384, atan_outputs)
        self.assertIn(32768, atan_outputs)
        self.assertIn(49152, atan_outputs)


def DecimalRoundHalfAway(u: float) -> float:
    return math.floor(u + 0.5) if u >= 0 else math.ceil(u - 0.5)


if __name__ == "__main__":
    unittest.main()
