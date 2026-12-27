#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Deterministic golden oracle generator for Phase 1 canary `INC-C3` (armor & damage slice).

Pulls armor multipliers from `Armor.ini` (via Phase 0 `ini_reader`) and upgrade/veterancy
multipliers from `UPGRADE_EFFECTS` / `PORT_DEFINED` (single source of truth), converts
Decimal multipliers to raw Q16.16 `Fixed` integers with half-away-from-zero rounding, and
emits pure-integer golden vector sequences checked by an explicit integer model.

Hash-locked in `docs/godot-port/LOCKED_ORACLES.json` by an orchestrator `spec-oracle`
commit BEFORE `INC-C3` implementation (REVIEW_RULES.md Rule 4).
"""

from __future__ import annotations

import json
import random
import sys
from decimal import Decimal, ROUND_HALF_UP
from pathlib import Path
from typing import Dict, List, Tuple

REPO_ROOT = Path(__file__).resolve().parents[3]
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from tools.asset_gen.godot_port import ini_reader
from tools.asset_gen.godot_port.spec_constants import PORT_DEFINED
from tools.asset_gen.godot_port.upgrade_effects import UPGRADE_EFFECTS
from tools.asset_gen.ini import gen_ini_combat

VECTORS_REL = "docs/godot-port/oracles/inc_c3_damage_vectors.txt"
META_REL = "docs/godot-port/oracles/inc_c3_meta.json"

I32_MIN = -(1 << 31)
I32_MAX = (1 << 31) - 1

ARMOR_SPECS: List[Tuple[str, str]] = [
    ("ArmorDefault", "ArmorDefault"),
    ("ArmorCommandCenter", "ArmorCommandCenter"),
    ("ArmorStructure", "ArmorStructure"),
    ("ArmorInfantry", "ArmorInfantry"),
    ("ArmorHero", "ArmorHero"),
    ("ArmorDozer", "ArmorDozer"),
    ("ArmorVehicleLight", "ArmorVehicleLight"),
    ("ArmorVehicleMedium", "ArmorVehicleMedium"),
    ("ArmorVehicleHeavy", "ArmorVehicleHeavy"),
    ("ArmorAircraft", "ArmorAircraft"),
]

DAMAGE_TYPE_SPECS: List[Tuple[str, str]] = [
    ("ArmorPiercing", "ARMOR_PIERCING"),
    ("Explosion", "EXPLOSION"),
    ("Flame", "FLAME"),
    ("Gattling", "GATTLING"),
    ("Laser", "LASER"),
    ("Poison", "POISON"),
    ("SmallArms", "SMALL_ARMS"),
    ("Sniper", "SNIPER"),
]
DT_NAME_TO_IDX = {name: idx for idx, (_, name) in enumerate(DAMAGE_TYPE_SPECS)}

UNIT_KIND_SPECS: List[Tuple[str, str]] = [
    ("Infantry", "infantry"),
    ("Vehicle", "vehicle"),
    ("Dozer", "dozer"),
    ("Aircraft", "aircraft"),
    ("Heli", "heli"),
    ("Hero", "hero"),
    ("Structure", "structure"),
    ("Other", "other"),
]
KIND_STR_TO_IDX = {s: idx for idx, (_, s) in enumerate(UNIT_KIND_SPECS)}

# BodyDamageState: Pristine=0, Damaged=1, ReallyDamaged=2, Rubble=3
BODY_PRISTINE = 0
BODY_DAMAGED = 1
BODY_REALLYDAMAGED = 2
BODY_RUBBLE = 3


def dec_to_q16_raw(s: str) -> int:
    d = Decimal(s) * Decimal(65536)
    # Half-away-from-zero rounding (all our multipliers >= 0; handle negatives symmetrically too).
    if d >= 0:
        return int(d.to_integral_value(rounding=ROUND_HALF_UP))
    return -int((-d).to_integral_value(rounding=ROUND_HALF_UP))


def i32_sat(v: int) -> int:
    return max(I32_MIN, min(I32_MAX, v))


def fixed_mul(a: int, b: int) -> int:
    """Exact `Fixed` Mul (fixed.rs lines 147-158): half-away-from-zero in i128, saturating i32."""
    prod = a * b
    if prod >= 0:
        scaled = (prod + 32768) >> 16
    else:
        scaled = -(((-prod) + 32768) >> 16)
    return i32_sat(scaled)


def calc_damage_state(hp_raw: int, max_hp_raw: int) -> int:
    """Exact cross-multiplied C++ thresholds: PRISTINE iff ratio > 1/2, DAMAGED iff ratio > 1/10, RUBBLE iff hp <= 0."""
    if hp_raw <= 0 or max_hp_raw <= 0:
        return BODY_RUBBLE
    if 2 * hp_raw > max_hp_raw:
        return BODY_PRISTINE
    if 10 * hp_raw > max_hp_raw:
        return BODY_DAMAGED
    return BODY_REALLYDAMAGED


def load_armor_resolved_raw() -> Dict[str, Dict[str, int]]:
    inis = gen_ini_combat.get_combat_ini_files()
    armor_text = next(v for k, v in inis.items() if k.endswith("Armor.ini"))
    blocks = ini_reader.blocks_of_type(ini_reader.parse_ini(armor_text), "Armor")
    out: Dict[str, Dict[str, int]] = {}
    for b in blocks:
        coeff: Dict[str, Decimal] = {}
        # Replicate sequential Armor.cpp:83-101 parse: DEFAULT sets all coefficients at point parsed,
        # specific entries set single coefficient (verified DEFAULT appears first in all 10 blocks).
        coeff_names = [n for n in DT_NAME_TO_IDX.keys()]
        coeff_names_with_default = coeff_names + ["DEFAULT"]
        for name in coeff_names_with_default:
            coeff[name] = Decimal(1)
        for entry in b.get_all("Armor"):
            parts = entry.split()
            if len(parts) != 2:
                raise RuntimeError(f"bad Armor entry: {entry!r}")
            dtype = parts[0].strip().upper()
            pct = ini_reader.parse_percent(parts[1].strip())
            if dtype == "DEFAULT":
                for k in coeff_names:
                    coeff[k] = pct
            else:
                if dtype not in DT_NAME_TO_IDX:
                    raise RuntimeError(f"unexpected damage type in Armor.ini: {dtype}")
                coeff[dtype] = pct
        out[b.name] = {name: dec_to_q16_raw(str(coeff[name])) for name in DT_NAME_TO_IDX}
    if len(out) != 10:
        raise RuntimeError(f"expected 10 armor blocks, got {len(out)}")
    return out


def build_rules_raw() -> Tuple[List[int], Dict[str, object]]:
    hz = UPGRADE_EFFECTS["Upgrade_AmericaChemicalSuits"]["params"]
    comp = UPGRADE_EFFECTS["Upgrade_CoalitionComposite"]["params"]
    du = UPGRADE_EFFECTS["Upgrade_SyndicateDUAmmo"]["params"]
    ap = UPGRADE_EFFECTS["Upgrade_InsurgentAPAmmo"]["params"]
    # Both ammo upgrades must target identical damage types and multiplier so one rule slot serves both.
    assert du["damage_types"] == ap["damage_types"] and du["damage_mult"] == ap["damage_mult"], (du, ap)
    assert du["damage_types"] == ["ARMOR_PIERCING"], du
    assert hz["target_kinds"] == ["infantry"], hz
    assert comp["target_kinds"] == ["vehicle"], comp
    assert hz["armor_override"]["POISON"] == "0", hz
    assert hz["damage_mult"]["FLAME"] == "0.5", hz
    vet = PORT_DEFINED["unit_veterancy"]["weapon_damage_mult_by_level"]
    squad = UPGRADE_EFFECTS["Upgrade_Nationalism"]["params"]["damage_mult"]
    iron = UPGRADE_EFFECTS["Upgrade_Fanaticism"]["params"]["damage_mult"]

    raws = [
        dec_to_q16_raw(hz["armor_override"]["POISON"]),
        dec_to_q16_raw(hz["damage_mult"]["FLAME"]),
        dec_to_q16_raw(comp["mult"]),
        dec_to_q16_raw(du["damage_mult"]),
        dec_to_q16_raw(vet[0]),
        dec_to_q16_raw(vet[1]),
        dec_to_q16_raw(vet[2]),
        dec_to_q16_raw(vet[3]),
        dec_to_q16_raw(squad),
        dec_to_q16_raw(iron),
    ]
    meta = {
        "hazmat_target_kind_str": hz["target_kinds"][0],
        "hazmat_target_kind_idx": KIND_STR_TO_IDX[hz["target_kinds"][0]],
        "composite_target_kind_str": comp["target_kinds"][0],
        "composite_target_kind_idx": KIND_STR_TO_IDX[comp["target_kinds"][0]],
        "type_bonus_damage_type_str": du["damage_types"][0],
        "type_bonus_damage_type_idx": DT_NAME_TO_IDX[du["damage_types"][0]],
        "hazmat_armor_override_damage_type": "POISON",
        "hazmat_damage_mult_damage_type": "FLAME",
        "armor_coeff_override_rule": "HAZMAT replaces effective armor coefficient for POISON directly with hazmat_poison_armor_override before base_damage multiply",
    }
    return raws, meta


def model_resolve_damage(
    hit: List[int],
    armor_dt_raws: List[int],
    rules_raws: List[int],
) -> Tuple[int, int]:
    """Returns (final_amount_raw, armor_coeff_raw). Mirrors spec card exactly."""
    (dt_idx, base_raw, kind_idx, under_constr, vet_level, has_hz, has_comp, has_tbonus, squad_on, iron_on, _tick) = hit
    (hz_poison_ovr, hz_flame_mult, comp_mult, tbonus_mult, v0, v1, v2, v3, squad_m, iron_m) = rules_raws
    vet_mults = [v0, v1, v2, v3]
    poison_dt = DT_NAME_TO_IDX["POISON"]
    flame_dt = DT_NAME_TO_IDX["FLAME"]
    tbonus_dt = DT_NAME_TO_IDX["ARMOR_PIERCING"]
    infantry_idx = KIND_STR_TO_IDX["infantry"]
    vehicle_idx = KIND_STR_TO_IDX["vehicle"]
    structure_idx = KIND_STR_TO_IDX["structure"]

    # ActiveBody.cpp:304-310 sniper on under-construction structure returns 0 before armor.
    if dt_idx == DT_NAME_TO_IDX["SNIPER"] and kind_idx == structure_idx and under_constr == 1:
        return 0, 0

    armor_coeff = armor_dt_raws[dt_idx]
    if has_hz == 1 and kind_idx == infantry_idx and dt_idx == poison_dt:
        armor_coeff = hz_poison_ovr
    if armor_coeff < 0:
        armor_coeff = 0

    base = max(0, base_raw)
    amt = max(0, fixed_mul(base, armor_coeff))
    # Defender post-armor multipliers in fixed order: HAZMAT flame then Composite taken_mult.
    if has_hz == 1 and kind_idx == infantry_idx and dt_idx == flame_dt:
        amt = max(0, fixed_mul(amt, hz_flame_mult))
    if has_comp == 1 and kind_idx == vehicle_idx:
        amt = max(0, fixed_mul(amt, comp_mult))

    # Attacker multipliers in fixed order: type bonus, veterancy (level clamped 0..3), strongest cohesion (non-compounding max).
    if has_tbonus == 1 and dt_idx == tbonus_dt:
        amt = max(0, fixed_mul(amt, tbonus_mult))
    lvl = min(max(int(vet_level), 0), 3)
    amt = max(0, fixed_mul(amt, vet_mults[lvl]))

    cand_squad = squad_m if squad_on == 1 else 65536  # Fixed::ONE raw = 65536
    cand_iron = iron_m if iron_on == 1 else 65536
    cohesion = max(cand_squad, cand_iron)  # non-compounding: max, never product!
    amt = max(0, fixed_mul(amt, cohesion))
    return amt, armor_coeff


def model_apply_hit(state: Dict[str, int], hit: List[int], armor_rows: List[List[int]], rules_raws: List[int]) -> List[int]:
    """Mutates integer `state` dict and returns the 13 EXPECT ints after `EXPECT` tag."""
    armor_idx = state["armor_idx"]
    max_hp = state["max_hp_raw"]
    was_dead = state["effectively_dead"] == 1 or state["current_hp_raw"] <= 0
    old_state = state["damage_state"]

    if was_dead:
        # Corpse immunity (ActiveBody.cpp:359-362): zero outcome, zero state mutation.
        return [
            0, state["current_hp_raw"], state["current_hp_raw"], 0,
            old_state, old_state, state["effectively_dead"], 0, 0, 0,
            state["last_damage_tick"], state["damage_callback_count"], state["death_event_count"],
        ]

    final_amt, _coeff = model_resolve_damage(hit, armor_rows[armor_idx], rules_raws)
    hp_before = state["current_hp_raw"]
    tick = hit[10]

    if final_amt <= 0:
        # Zero damage (ActiveBody.cpp:531 `amount > 0`): no internalChangeHealth, prev_hp & last_damage_tick unchanged.
        return [
            final_amt, hp_before, hp_before, 0,
            old_state, old_state, state["effectively_dead"], 0, 0, 0,
            state["last_damage_tick"], state["damage_callback_count"], state["death_event_count"],
        ]

    hp_after = max(0, min(max_hp, hp_before - final_amt))
    new_state = calc_damage_state(hp_after, max_hp)
    eff_dead = 1 if hp_after <= 0 else 0
    state["prev_hp_raw"] = hp_before
    state["current_hp_raw"] = hp_after
    state["damage_state"] = new_state
    state["effectively_dead"] = eff_dead
    state["last_damage_tick"] = tick
    state["damage_callback_count"] += 1
    hp_lost = hp_before - hp_after
    damage_cb = 1 if hp_after < hp_before else 0
    state_chg = 1 if new_state != old_state else 0
    died = 1 if (not was_dead and hp_after <= 0) else 0
    if died:
        state["death_event_count"] = min(state["death_event_count"] + 1, (1 << 64) - 1)

    return [
        final_amt, hp_before, hp_after, hp_lost,
        old_state, new_state, eff_dead, died, damage_cb, state_chg,
        state["last_damage_tick"], state["damage_callback_count"], state["death_event_count"],
    ]


def build_vectors_and_meta() -> Tuple[bytes, Dict[str, object]]:
    armor_resolved = load_armor_resolved_raw()
    rules_raws, rules_meta = build_rules_raw()

    lines: List[str] = [
        "# INC-C3 golden vectors — hash-locked oracle (space-separated decimal integers)",
        "# ARMOR: armor_idx default_raw dt0..dt7 resolved raws (default_raw = Armor.ini DEFAULT raw; dt0..dt7 already DEFAULT-fallback resolved)",
        "# RULES: hz_poison_ovr hz_flame_mult comp_mult type_bonus_mult vet0 vet1 vet2 vet3 squad iron (10 raw Q16.16)",
        "# CASE: case_id max_hp_raw init_hp_raw armor_idx",
        "# HIT: dt_idx base_raw kind_idx under_constr vet_level hazmat composite type_bonus squad iron tick",
        "# EXPECT: final_amount hp_before hp_after hp_lost old_st new_st eff_dead died dmg_cb state_chg last_tick cb_count death_count",
        "# SNAPSHOT: marker — test snapshots+restores state here and asserts hash & fields identical and future hashes match",
    ]

    armor_rows: List[List[int]] = []
    inis = gen_ini_combat.get_combat_ini_files()
    armor_text = next(v for k, v in inis.items() if k.endswith("Armor.ini"))
    armor_blocks_by_name = {
        b.name: b for b in ini_reader.blocks_of_type(ini_reader.parse_ini(armor_text), "Armor")
    }
    default_raws: List[int] = []
    for armor_idx, (variant_name, ini_name) in enumerate(ARMOR_SPECS):
        assert variant_name == ini_name
        resolved = armor_resolved[ini_name]
        row = [resolved[name] for _, name in DAMAGE_TYPE_SPECS]
        armor_rows.append(row)
        ablk = armor_blocks_by_name[ini_name]
        default_raw = 0
        for e in ablk.get_all("Armor"):
            p = e.split()
            if p[0].strip().upper() == "DEFAULT":
                default_raw = dec_to_q16_raw(str(ini_reader.parse_percent(p[1].strip())))
        default_raws.append(default_raw)
        lines.append("ARMOR " + " ".join(str(x) for x in [armor_idx, default_raw] + row))

    lines.append("RULES " + " ".join(str(x) for x in rules_raws))

    max_hp_common = 1000 * 65536  # 1000.0 HP in raw Q16.16 (65,536,000)

    cases: List[Tuple[int, int, int, List[List[int]]]] = []  # (max_hp, init_hp, armor_idx, list of hit field lists)

    def mk_hit(dt_idx: int, base_raw: int, kind_idx: int = 1, uc: int = 0, vet: int = 0,
               hz: int = 0, comp: int = 0, tb: int = 0, squad: int = 0, iron: int = 0, tick: int = 1) -> List[int]:
        return [dt_idx, base_raw, kind_idx, uc, vet, hz, comp, tb, squad, iron, tick]

    # 1. Full 10 armors x 8 damage types matrix single hits at 100% HP and multi-hit followups at thresholds.
    cid = 1
    base_test_dmg = 137 * 65536  # non-round base damage to exercise half-away-from-zero
    for armor_idx in range(10):
        for dt_idx in range(8):
            hits = [
                mk_hit(dt_idx, base_test_dmg, kind_idx=1, tick=10 + dt_idx),
            ]
            cases.append((max_hp_common, max_hp_common, armor_idx, hits))
            cid += 1

    # 2. Threshold precision cases (exact 50%, exact 10%, just above/below via ±1 raw LSB).
    for armor_idx in (3, 0, 8):
        hp_max = 100 * 65536  # 6,553,600
        for target_ratio_num, target_ratio_den in [(1, 2), (1, 10)]:
            for delta in (-1, 0, 1):
                target_hp = (hp_max * target_ratio_num) // target_ratio_den + delta
                # Single hit leaving exactly target_hp: pick armor type where mult can be neutralized? Easier set init_hp slightly higher and compute hit — instead craft CASE with init_hp = target_hp directly (tests init calc_damage_state!) then 1 small hit:
                init_hp = min(hp_max, max(1, target_hp))
                # Damage of 1 LSB so next state also tested.
                hits = [mk_hit(DT_NAME_TO_IDX["SMALL_ARMS"], 1, kind_idx=1, tick=50)]
                cases.append((hp_max, init_hp, armor_idx, hits))
                cid += 1

    # 3. Multi-hit attrition to death + overkill + repeated corpse hits (death once, state hash unchanged on corpse hits).
    for armor_idx in range(10):
        hits = []
        t = 100
        for k in range(14):
            # Mix damage types, some immune (LASER on Infantry armor = 0), some normal.
            dt = (k * 3 + armor_idx) % 8
            hits.append(mk_hit(dt, 40 * 65536, kind_idx=3 if armor_idx == 3 else 1, tick=t))
            t += 7
        # Explicit massive overkill finish and 6 post-death corpse hits with varying inputs/ticks:
        hits.append(mk_hit(DT_NAME_TO_IDX["EXPLOSION"], 999999 * 65536 if 999999 * 65536 <= I32_MAX else I32_MAX, kind_idx=1, tick=t + 5))
        for c in range(6):
            hits.append(mk_hit((c * 2) % 8, (50000 + c * 12345) * 65536 % I32_MAX, kind_idx=1, tick=t + 10 + c))
        cases.append((max_hp_common, max_hp_common, armor_idx, hits))
        cid += 1

    # 4. Upgrade & modifier composition cases (target kind filtering + non-compounding cohesion + vet clamping).
    dt_ap = DT_NAME_TO_IDX["ARMOR_PIERCING"]
    dt_flame = DT_NAME_TO_IDX["FLAME"]
    dt_poison = DT_NAME_TO_IDX["POISON"]
    dt_sniper = DT_NAME_TO_IDX["SNIPER"]
    infantry_armor = next(i for i, (_, n) in enumerate(ARMOR_SPECS) if n == "ArmorInfantry")
    veh_med_armor = next(i for i, (_, n) in enumerate(ARMOR_SPECS) if n == "ArmorVehicleMedium")
    structure_armor = next(i for i, (_, n) in enumerate(ARMOR_SPECS) if n == "ArmorStructure")
    kind_inf = KIND_STR_TO_IDX["infantry"]
    kind_veh = KIND_STR_TO_IDX["vehicle"]
    kind_dozer = KIND_STR_TO_IDX["dozer"]
    kind_str = KIND_STR_TO_IDX["structure"]

    comp_specs = [
        # HAZMAT on Infantry vs Poison (normal 1.3 -> 0 immunity) and Flame (1.0 * 0.5)
        (infantry_armor, kind_inf, mk_hit(dt_poison, 50 * 65536, kind_idx=kind_inf, hz=1, tick=1)),
        (infantry_armor, kind_inf, mk_hit(dt_flame, 80 * 65536, kind_idx=kind_inf, hz=1, tick=2)),
        # HAZMAT flag set on non-infantry target kind must NOT apply even if armor set differs (target kind filter!)
        (veh_med_armor, kind_veh, mk_hit(dt_poison, 50 * 65536, kind_idx=kind_veh, hz=1, tick=3)),
        (veh_med_armor, kind_veh, mk_hit(dt_flame, 80 * 65536, kind_idx=kind_veh, hz=1, tick=4)),
        # HAZMAT armor check target kind mismatch on Infantry armor set (e.g. hero body with hazmat flag)
        (infantry_armor, KIND_STR_TO_IDX["hero"], mk_hit(dt_poison, 50 * 65536, kind_idx=KIND_STR_TO_IDX["hero"], hz=1, tick=5)),
        # Composite on Vehicle applies 0.8; on Dozer and Structure does NOT apply even with flag 1
        (veh_med_armor, kind_veh, mk_hit(dt_ap, 100 * 65536, kind_idx=kind_veh, comp=1, tick=6)),
        (veh_med_armor, kind_dozer, mk_hit(dt_ap, 100 * 65536, kind_idx=kind_dozer, comp=1, tick=7)),
        (structure_armor, kind_str, mk_hit(dt_ap, 100 * 65536, kind_idx=kind_str, comp=1, tick=8)),
        # Sniper on under-construction structure -> 0 damage (guard), vs completed structure -> normal
        (structure_armor, kind_str, mk_hit(dt_sniper, 200 * 65536, kind_idx=kind_str, uc=1, tick=9)),
        (structure_armor, kind_str, mk_hit(dt_sniper, 200 * 65536, kind_idx=kind_str, uc=0, tick=10)),
        # Sniper under construction on Vehicle (not structure) must NOT be blocked by structure guard
        (veh_med_armor, kind_veh, mk_hit(dt_sniper, 200 * 65536, kind_idx=kind_veh, uc=1, tick=11)),
        # Non-compounding cohesion: squad only, iron only, both together (must be max 1.35, NOT 1.2*1.35 = 1.62)
        (veh_med_armor, kind_veh, mk_hit(dt_ap, 100 * 65536, kind_idx=kind_veh, squad=1, iron=0, tick=12)),
        (veh_med_armor, kind_veh, mk_hit(dt_ap, 100 * 65536, kind_idx=kind_veh, squad=0, iron=1, tick=13)),
        (veh_med_armor, kind_veh, mk_hit(dt_ap, 100 * 65536, kind_idx=kind_veh, squad=1, iron=1, tick=14)),
        # Full combo stacking exact order: hazmat flame + composite? Different target kinds — test composite + AP type bonus + vet + iron + squad:
        (veh_med_armor, kind_veh, mk_hit(dt_ap, 123 * 65536, kind_idx=kind_veh, vet=2, comp=1, tb=1, squad=1, iron=1, tick=15)),
        # Veteran level clamp: level 7 must equal level 3
        (veh_med_armor, kind_veh, mk_hit(dt_ap, 100 * 65536, kind_idx=kind_veh, vet=3, tick=16)),
        (veh_med_armor, kind_veh, mk_hit(dt_ap, 100 * 65536, kind_idx=kind_veh, vet=7, tick=17)),
        (veh_med_armor, kind_veh, mk_hit(dt_ap, 100 * 65536, kind_idx=kind_veh, vet=255, tick=18)),
        # Base damage 0 and negative base damage clamp to 0
        (veh_med_armor, kind_veh, mk_hit(dt_ap, 0, kind_idx=kind_veh, tick=19)),
        (veh_med_armor, kind_veh, mk_hit(dt_ap, -100000, kind_idx=kind_veh, tick=20)),
        # All flags on AP on Vehicle with hazmat on Infantry + composite + type bonus + vet 3 + iron+squad:
        (veh_med_armor, kind_veh, mk_hit(dt_ap, 333 * 65536 + 12345, kind_idx=kind_veh, vet=3, hz=1, comp=1, tb=1, squad=1, iron=1, tick=21)),
    ]
    for armor_idx, _kind, one_hit in comp_specs:
        # Multi-hit sequence of 4 hits including snapshot mid-way: repeat related variants so death & snapshot occur
        h2 = list(one_hit)
        h2[10] = one_hit[10] + 100
        h3 = list(one_hit)
        h3[10] = one_hit[10] + 200
        cases.append((max_hp_common, max_hp_common, armor_idx, [one_hit, h2, h3]))
        cid += 1

    # Verify level 3 vs level 7 non-clamping discrimination: our two cases produce equal expected outputs (assert in test).
    # Deterministic random multi-hit fuzz sequences for broad state-machine coverage.
    rng = random.Random(0xC3C3)
    for _ in range(120):
        armor_idx = rng.randrange(10)
        max_hp = rng.choice([1000 * 65536, 500 * 65536 + 12345, 100 * 65536, 77 * 65536 + 99, 32767 * 65536])
        init_hp = rng.randint(0, max_hp)
        kind_idx = rng.randrange(len(UNIT_KIND_SPECS))
        hits = []
        tick = rng.randint(0, 100000)
        for _k in range(rng.randint(3, 16)):
            dt = rng.randrange(8)
            base = rng.choice([0, 1, 65536, rng.randint(0, 500 * 65536), rng.randint(1000 * 65536, I32_MAX)])
            hits.append(mk_hit(
                dt, base, kind_idx=kind_idx,
                uc=rng.randint(0, 1), vet=rng.choice([0, 1, 2, 3, 4, 7, 255]),
                hz=rng.randint(0, 1), comp=rng.randint(0, 1), tb=rng.randint(0, 1),
                squad=rng.randint(0, 1), iron=rng.randint(0, 1), tick=tick,
            ))
            tick += rng.randint(0, 25)
        cases.append((max_hp, init_hp, armor_idx, hits))
        cid += 1

    # Verify non-compounding is discriminating on both-flags cases (max != product) and in actual final damage vector:
    squad_raw = rules_raws[8]
    iron_raw = rules_raws[9]
    prod_cohesion = fixed_mul(squad_raw, iron_raw)
    assert max(squad_raw, iron_raw) != prod_cohesion
    sample_both = [DT_NAME_TO_IDX["ARMOR_PIERCING"], 123 * 65536, KIND_STR_TO_IDX["vehicle"], 0, 0, 0, 0, 0, 1, 1, 1]
    amt_max, _ = model_resolve_damage(sample_both, armor_rows[veh_med_armor], rules_raws)
    # Counterfactual product cohesion:
    saved_iron = rules_raws[9]
    rules_raws[9] = prod_cohesion  # if code wrongly multiplied both, effective multiplier differs
    amt_wrong_prod, _ = model_resolve_damage(sample_both, armor_rows[veh_med_armor], rules_raws)
    rules_raws[9] = saved_iron
    assert amt_max != amt_wrong_prod, "non-compounding golden vector must discriminate max from product"


    n_hit = 0
    n_snapshot = 0
    n_corpse_hits = 0
    n_zero_dmg_hits = 0
    n_death_events = 0
    n_both_cohesion = 0

    for case_id_seq, (max_hp, init_hp, armor_idx, hits) in enumerate(cases, start=1):
        lines.append(f"CASE {case_id_seq} {max_hp} {init_hp} {armor_idx}")
        state = {
            "current_hp_raw": init_hp,
            "prev_hp_raw": init_hp,
            "max_hp_raw": max_hp,
            "armor_idx": armor_idx,
            "damage_state": calc_damage_state(init_hp, max_hp),
            "effectively_dead": 1 if init_hp <= 0 else 0,
            "last_damage_tick": 0,
            "damage_callback_count": 0,
            "death_event_count": 0,
        }
        for h_i, hit in enumerate(hits, start=1):
            if hit[8] == 1 and hit[9] == 1:
                n_both_cohesion += 1
            exp = model_apply_hit(state, hit, armor_rows, rules_raws)
            lines.append("HIT " + " ".join(str(x) for x in hit))
            lines.append("EXPECT " + " ".join(str(x) for x in exp))
            n_hit += 1
            # Physical invariants checked in generator:
            assert 0 <= state["current_hp_raw"] <= max_hp
            assert exp[2] == state["current_hp_raw"] and exp[3] == exp[1] - exp[2] and exp[3] >= 0
            assert state["death_event_count"] <= 1
            if exp[4] != exp[5] and exp[9] != 1:
                raise RuntimeError("state_changed flag mismatch")
            # Track special coverage counters by comparing to pre-state:
            if exp[8] == 0 and exp[1] == exp[2]:
                if exp[0] == 0 and exp[7] == 0 and exp[6] == 0:
                    n_zero_dmg_hits += 1
                if exp[6] == 1 and exp[7] == 0:
                    n_corpse_hits += 1
            if exp[7] == 1:
                n_death_events += 1
            # Snapshot marker after ~every 3rd hit and before final corpse hits:
            if (h_i % 3 == 0) or (h_i == 2 and state["effectively_dead"] == 0):
                lines.append("SNAPSHOT")
                n_snapshot += 1

    vec_bytes = ("\n".join(lines) + "\n").encode("utf-8")
    meta = {
        "schema_version": 1,
        "increment": "INC-C3",
        "counts": {
            "ARMOR": 10,
            "RULES": 1,
            "CASE": len(cases),
            "HIT": n_hit,
            "EXPECT": n_hit,
            "SNAPSHOT": n_snapshot,
        },
        "token_counts_including_tag": {
            "ARMOR": 11, "RULES": 11, "CASE": 5, "HIT": 12, "EXPECT": 14, "SNAPSHOT": 1,
        },
        "coverage": {
            "death_events_once": n_death_events,
            "corpse_hits_ignored": n_corpse_hits,
            "zero_damage_hits_no_state_change": n_zero_dmg_hits,
            "both_cohesion_flags_hits_non_compounding": n_both_cohesion,
        },
        "rules_meta": rules_meta,
        "fixed_q16_scale": 65536,
        "armor_dt_raws_by_armor_id_index": armor_rows,
        "armor_default_raw_by_armor_id_index": default_raws,
        "rules_raws": rules_raws,
    }
    return vec_bytes, meta


def build_oracle_payloads() -> Dict[str, bytes]:
    vec_bytes, meta = build_vectors_and_meta()
    meta_bytes = (json.dumps(meta, indent=2, sort_keys=True) + "\n").encode("utf-8")
    return {VECTORS_REL: vec_bytes, META_REL: meta_bytes}


def main() -> int:
    payloads = build_oracle_payloads()
    for rel, data in payloads.items():
        p = REPO_ROOT / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(data)
        print(f"Wrote {rel} ({len(data)} bytes)")
    meta = json.loads(payloads[META_REL].decode("utf-8"))
    print("C3 counts:", meta["counts"])
    print("C3 coverage:", meta["coverage"])
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
