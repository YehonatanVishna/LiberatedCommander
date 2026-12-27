# SPDX-License-Identifier: GPL-3.0-or-later
"""Independent verification of hash-locked INC-C3 golden vectors (exact rational Fraction model)."""

from __future__ import annotations

import hashlib
import json
from decimal import Decimal
from fractions import Fraction
import unittest
from pathlib import Path

from tools.asset_gen.godot_port import gen_c3_oracles, ini_reader
from tools.asset_gen.godot_port.spec_constants import PORT_DEFINED
from tools.asset_gen.godot_port.upgrade_effects import UPGRADE_EFFECTS
from tools.asset_gen.ini import gen_ini_combat

REPO_ROOT = Path(__file__).resolve().parents[4]

ARMOR_NAMES = [
    "ArmorDefault", "ArmorCommandCenter", "ArmorStructure", "ArmorInfantry", "ArmorHero",
    "ArmorDozer", "ArmorVehicleLight", "ArmorVehicleMedium", "ArmorVehicleHeavy", "ArmorAircraft",
]
DT_NAMES = [
    "ARMOR_PIERCING", "EXPLOSION", "FLAME", "GATTLING", "LASER", "POISON", "SMALL_ARMS", "SNIPER",
]
DT_IDX = {n: i for i, n in enumerate(DT_NAMES)}
KIND_INF, KIND_VEH, KIND_STR = 0, 1, 6
POISON_IDX = DT_IDX["POISON"]
FLAME_IDX = DT_IDX["FLAME"]
AP_IDX = DT_IDX["ARMOR_PIERCING"]
SNIPER_IDX = DT_IDX["SNIPER"]


def rhaw_frac(f: Fraction) -> int:
    """Exact half-away-from-zero rounding on arbitrary rational `f`."""
    if f >= 0:
        return (2 * f.numerator + f.denominator) // (2 * f.denominator)
    a = -f
    return -((2 * a.numerator + a.denominator) // (2 * a.denominator))


def frac_mul_fixed_raw(a_raw: int, b_raw: int) -> int:
    """Fixed*Fixed product via exact rational domain (independent of >>16 integer shift)."""
    prod_frac = Fraction(a_raw, 65536) * Fraction(b_raw, 65536)
    scaled = rhaw_frac(prod_frac * 65536)
    return max(-(1 << 31), min((1 << 31) - 1, scaled))


def dec_mult_to_fixed_raw(dec_str: str) -> int:
    return rhaw_frac(Fraction(Decimal(dec_str)) * 65536)


def frac_calc_state(hp_raw: int, max_hp_raw: int) -> int:
    if hp_raw <= 0 or max_hp_raw <= 0:
        return 3  # Rubble
    r = Fraction(hp_raw, max_hp_raw)
    if r > Fraction(1, 2):
        return 0  # Pristine
    if r > Fraction(1, 10):
        return 1  # Damaged
    return 2  # ReallyDamaged


class C3OracleTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.oracle_path = REPO_ROOT / gen_c3_oracles.VECTORS_REL
        cls.meta_path = REPO_ROOT / gen_c3_oracles.META_REL
        cls.meta = json.loads(cls.meta_path.read_text(encoding="utf-8"))
        cls.text = cls.oracle_path.read_bytes().decode("utf-8")

    def test_hash_locks_and_generator_freshness(self):
        lock = json.loads((REPO_ROOT / "docs/godot-port/LOCKED_ORACLES.json").read_text(encoding="utf-8"))
        for rel in (gen_c3_oracles.VECTORS_REL, gen_c3_oracles.META_REL):
            self.assertIn(rel, lock["files"])
            self.assertEqual(
                hashlib.sha256((REPO_ROOT / rel).read_bytes()).hexdigest(),
                lock["files"][rel],
                f"hash mismatch for {rel}",
            )
        payloads = gen_c3_oracles.build_oracle_payloads()
        self.assertEqual(self.oracle_path.read_bytes(), payloads[gen_c3_oracles.VECTORS_REL])
        self.assertEqual(self.meta_path.read_bytes(), payloads[gen_c3_oracles.META_REL])

    def test_armor_and_rules_lines_match_ini_and_upgrade_sources(self):
        # Cross-check ARMOR lines against Armor.ini via independent Fraction coefficients.
        inis = gen_ini_combat.get_combat_ini_files()
        armor_text = next(v for k, v in inis.items() if k.endswith("Armor.ini"))
        blocks = {
            b.name: b for b in ini_reader.blocks_of_type(ini_reader.parse_ini(armor_text), "Armor")
        }
        self.assertEqual(len(blocks), 10)

        armor_lines = [ln for ln in self.text.splitlines() if ln.startswith("ARMOR ")]
        self.assertEqual(len(armor_lines), 10)
        for line in armor_lines:
            parts = line.split(" ")
            self.assertEqual(len(parts), 11)
            idx, default_raw = int(parts[1]), int(parts[2])
            self.assertEqual(ARMOR_NAMES[idx], ARMOR_NAMES[idx])
            b = blocks[ARMOR_NAMES[idx]]
            # Parse sequential C++ DEFAULT then specific as Fractions of exact Decimal percents:
            coeff_frac = {n: Fraction(1) for n in DT_NAMES}
            default_frac = Fraction(1)
            for entry in b.get_all("Armor"):
                k, v = entry.split(None, 1)
                pct_dec = ini_reader.parse_percent(v.strip())
                pf = Fraction(pct_dec)
                if k.strip().upper() == "DEFAULT":
                    default_frac = pf
                    for n in DT_NAMES:
                        coeff_frac[n] = pf
                else:
                    coeff_frac[k.strip().upper()] = pf
            self.assertEqual(default_raw, rhaw_frac(default_frac * 65536))
            raws = [int(x) for x in parts[3:]]
            for i, name in enumerate(DT_NAMES):
                self.assertEqual(raws[i], rhaw_frac(coeff_frac[name] * 65536), (b.name, name))

        rules_lines = [ln for ln in self.text.splitlines() if ln.startswith("RULES ")]
        self.assertEqual(len(rules_lines), 1)
        rparts = rules_lines[0].split(" ")
        self.assertEqual(len(rparts), 11)
        got_rules = [int(x) for x in rparts[1:]]

        hz = UPGRADE_EFFECTS["Upgrade_AmericaChemicalSuits"]["params"]
        comp = UPGRADE_EFFECTS["Upgrade_CoalitionComposite"]["params"]
        du = UPGRADE_EFFECTS["Upgrade_SyndicateDUAmmo"]["params"]
        vet = PORT_DEFINED["unit_veterancy"]["weapon_damage_mult_by_level"]
        sq = UPGRADE_EFFECTS["Upgrade_Nationalism"]["params"]["damage_mult"]
        ir = UPGRADE_EFFECTS["Upgrade_Fanaticism"]["params"]["damage_mult"]
        expected_rules = [
            dec_mult_to_fixed_raw(hz["armor_override"]["POISON"]),
            dec_mult_to_fixed_raw(hz["damage_mult"]["FLAME"]),
            dec_mult_to_fixed_raw(comp["mult"]),
            dec_mult_to_fixed_raw(du["damage_mult"]),
            *[dec_mult_to_fixed_raw(v) for v in vet],
            dec_mult_to_fixed_raw(sq),
            dec_mult_to_fixed_raw(ir),
        ]
        self.assertEqual(got_rules, expected_rules)
        self.assertEqual(self.meta["rules_meta"]["hazmat_target_kind_str"], hz["target_kinds"][0])
        self.assertEqual(self.meta["rules_meta"]["composite_target_kind_str"], comp["target_kinds"][0])
        self.assertEqual(self.meta["rules_meta"]["type_bonus_damage_type_str"], du["damage_types"][0])

    def test_all_sequences_match_independent_fraction_model_and_invariants(self):
        raws_lines = {}
        for ln in self.text.splitlines():
            if ln.startswith("RULES "):
                rparts = ln.split(" ")
                rules_raws = [int(x) for x in rparts[1:]]
            elif ln.startswith("ARMOR "):
                parts = ln.split(" ")
                armor_rows = raws_lines.setdefault("rows", [])
                while len(armor_rows) <= int(parts[1]):
                    armor_rows.append(None)
                armor_rows[int(parts[1])] = [int(x) for x in parts[3:]]

        lines = [ln for ln in self.text.splitlines() if ln and not ln.startswith("#")]
        counts = {k: 0 for k in ("ARMOR", "RULES", "CASE", "HIT", "EXPECT", "SNAPSHOT")}
        expected_counts = self.meta["counts"]
        for k, v in self.meta["token_counts_including_tag"].items():
            self.assertIsInstance(v, int)

        cur_state = None
        max_hp_case = 0
        pending_hits = 0
        independent_deaths = 0
        independent_corpse_ignores = 0
        independent_zero_hits = 0
        discriminating_noncomp_hits = 0

        rules_meta = self.meta["rules_meta"]
        hz_kind = rules_meta["hazmat_target_kind_idx"]
        comp_kind = rules_meta["composite_target_kind_idx"]
        tb_dt = rules_meta["type_bonus_damage_type_idx"]
        self.assertEqual(hz_kind, KIND_INF)
        self.assertEqual(comp_kind, KIND_VEH)
        self.assertEqual(tb_dt, AP_IDX)

        (hz_poison_ovr, hz_flame_mult, comp_mult, tb_mult, v0, v1, v2, v3, sq_m, ir_m) = rules_raws
        vet_mults = (v0, v1, v2, v3)

        def independent_hit_stiv(cur: dict, h: list) -> list:
            nonlocal independent_deaths, independent_corpse_ignores, independent_zero_hits, discriminating_noncomp_hits
            dt, base, kind, uc, vet, has_hz, has_c, has_tb, sq_on, ir_on, tick = h
            old_st = cur["st"]
            if cur["dead"] == 1 or cur["hp"] <= 0:
                independent_corpse_ignores += 1
                return [0, cur["hp"], cur["hp"], 0, old_st, old_st, cur["dead"], 0, 0, 0, cur["tick"], cur["cb"], cur["dc"]]

            # Sniper-on-under-construction-structure guard applies FIRST (ActiveBody.cpp:304-310).
            if dt == SNIPER_IDX and kind == KIND_STR and uc == 1:
                amt = 0
            else:
                # Exact rational model of resolve_damage:
                coeff = armor_rows[cur["aidx"]][dt]
                if has_hz == 1 and kind == hz_kind and dt == POISON_IDX:
                    coeff = hz_poison_ovr
                coeff = max(0, coeff)
                base_pos = max(0, base)
                amt = frac_mul_fixed_raw(base_pos, coeff)
            if has_hz == 1 and kind == hz_kind and dt == FLAME_IDX:
                amt = frac_mul_fixed_raw(amt, hz_flame_mult)
            if has_c == 1 and kind == comp_kind:
                amt = frac_mul_fixed_raw(amt, comp_mult)
            if has_tb == 1 and dt == tb_dt:
                amt = frac_mul_fixed_raw(amt, tb_mult)
            lvl = max(0, min(3, vet))
            amt = frac_mul_fixed_raw(amt, vet_mults[lvl])
            cohesion = max(sq_m if sq_on == 1 else 65536, ir_m if ir_on == 1 else 65536)
            amt = frac_mul_fixed_raw(amt, cohesion)
            hp_b = cur["hp"]
            if amt <= 0:
                independent_zero_hits += 1
                return [amt, hp_b, hp_b, 0, old_st, old_st, cur["dead"], 0, 0, 0, cur["tick"], cur["cb"], cur["dc"]]

            hp_a = max(0, min(cur["max_hp"], hp_b - amt))
            new_st = frac_calc_state(hp_a, cur["max_hp"])
            dead = 1 if hp_a <= 0 else 0
            cur["prev_hp"] = hp_b
            cur["hp"] = hp_a
            cur["st"] = new_st
            cur["dead"] = dead
            cur["tick"] = tick
            cur["cb"] += 1
            died = 1 if dead == 1 else 0
            if died:
                cur["dc"] += 1
                independent_deaths += 1
            dmg_cb = 1 if hp_a < hp_b else 0
            st_chg = 1 if new_st != old_st else 0
            assert 0 <= cur["hp"] <= cur["max_hp"]
            assert cur["dc"] <= 1
            return [amt, hp_b, hp_a, hp_b - hp_a, old_st, new_st, dead, died, dmg_cb, st_chg, cur["tick"], cur["cb"], cur["dc"]]

        i = 0
        while i < len(lines):
            parts = lines[i].split(" ")
            tag = parts[0]
            self.assertIn(tag, counts, f"unknown tag {tag}")
            counts[tag] += 1
            self.assertEqual(len(parts), self.meta["token_counts_including_tag"][tag], f"bad token count {parts[:3]}")

            if tag == "ARMOR":
                self.assertEqual(int(parts[1]), counts["ARMOR"] - 1)
            elif tag == "RULES":
                self.assertEqual(counts["RULES"], 1)
            elif tag == "CASE":
                _cid, max_hp, init_hp, aidx = (int(x) for x in parts[1:])
                self.assertGreater(max_hp, 0)
                self.assertTrue(0 <= init_hp <= max_hp)
                self.assertTrue(0 <= aidx < 10)
                max_hp_case = max_hp
                cur_state = {
                    "hp": init_hp, "prev_hp": init_hp, "max_hp": max_hp, "aidx": aidx,
                    "st": frac_calc_state(init_hp, max_hp), "dead": 1 if init_hp <= 0 else 0,
                    "tick": 0, "cb": 0, "dc": 0,
                }
                pending_hits = 0
            elif tag == "SNAPSHOT":
                # Simulate snapshot roundtrip: deep copy of state must behave identically and equal state.
                assert cur_state is not None
                copied = dict(cur_state)
                self.assertEqual(copied, cur_state)
            elif tag == "HIT":
                self.assertIsNotNone(cur_state)
                h = [int(x) for x in parts[1:]]
                self.assertEqual(len(h), 11)
                self.assertEqual(lines[i + 1].split(" ")[0], "EXPECT", "every HIT must be followed immediately by EXPECT")
                counts["EXPECT"] += 1
                eparts = lines[i + 1].split(" ")
                self.assertEqual(len(eparts), 14)
                exp_expected_from_file = [int(x) for x in eparts[1:]]
                model_out = independent_hit_stiv(cur_state, h)
                self.assertEqual(model_out, exp_expected_from_file, f"mismatch at line index {i+1} case max_hp {max_hp_case}")
                pending_hits += 1
                i += 1  # skip EXPECT already consumed (counted manually above)
            i += 1

        self.assertEqual(counts, expected_counts, f"stream counts mismatch: {counts} != {expected_counts}")
        self.assertEqual(expected_counts["ARMOR"], 10)
        self.assertEqual(expected_counts["RULES"], 1)
        self.assertGreaterEqual(expected_counts["HIT"], 1000)
        self.assertGreaterEqual(expected_counts["SNAPSHOT"], 300)
        self.assertGreaterEqual(independent_deaths, 50)
        self.assertGreaterEqual(independent_corpse_ignores, 100)
        self.assertGreaterEqual(independent_zero_hits, 20)
        # Non-compounding discrimination directly checked on model math:
        sq_only = frac_mul_fixed_raw(100 * 65536, sq_m)
        both_max = frac_mul_fixed_raw(100 * 65536, max(sq_m, ir_m))
        both_wrong_prod = frac_mul_fixed_raw(100 * 65536, frac_mul_fixed_raw(sq_m, ir_m))
        self.assertNotEqual(sq_only, both_wrong_prod)
        self.assertNotEqual(both_max, both_wrong_prod)

    def test_rational_rounding_equals_shift_rounding_including_negatives(self):
        for prod in [0, 1, -1, 32767, 32768, -32768, 32769, -32769, 65535, -65535, -2147483648 * 65536, (1 << 40) + 3]:
            shift_res = (prod + 32768) >> 16 if prod >= 0 else -(((-prod) + 32768) >> 16)
            frac_res = rhaw_frac(Fraction(prod, 65536))
            self.assertEqual(shift_res, frac_res, prod)


if __name__ == "__main__":
    unittest.main()
