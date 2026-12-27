# SPDX-License-Identifier: GPL-3.0-or-later
"""Curated deterministic parameters for all 11 special power handlers (`powers.data`).

Why curated parameters exist: Phase 0 C++ audit proved generated INIs attach `OCLSpecialPower`
with `OCL_OrbitalStrike` to all 3 superweapons and NO module at all to the 8 general powers.
C++ power classes that do exist (`ParticleUplinkCannonUpdate`, `NeutronMissileSlowDeathUpdate`,
`EMPUpdate`, `SpyVisionSpecialPower`) default most timing/damage fields to **0** without INIs.

All numbers here are therefore explicitly marked `port_defined` (except reloads/cursor radii
which come from `SpecialPower.ini` and OCL compositions which come from `ObjectCreationList.ini`),
and follow C++ formulas/mechanics where documented (`Fixed` math in `lc-sim`).

CRITICAL INVARIANT: every area effect's maximum footprint must fit inside the power's
`RadiusCursorRadius` from `SpecialPower.ini` so the ground target cursor circle is truthful.
`validate_power_params` enforces this with exact Decimal arithmetic on every build.
"""

from __future__ import annotations

from decimal import Decimal, InvalidOperation
from typing import Dict, List, Optional


# Exact tick schedules shared by `lc-sim` power systems and tooltip wording.
# All ranges are half-open `range(count)` so endpoint semantics are unambiguous.
POWER_SCHEDULE_RULES: Dict[str, str] = {
    "salvo_spawn_ticks": (
        "For salvo of count N with interval_ticks I starting at t0: rocket/shell i spawns at "
        "t0 + i*I for i in range(N) (i = 0..N-1 half-open). First at t0, last at t0 + (N-1)*I, "
        "span between first and last = (N-1)*I ticks (NOT N*I)."
    ),
    "periodic_pulses": (
        "For area effect with duration_ticks D and pulse_interval_ticks P (D % P == 0): "
        "num_pulses = D // P (exact integer), pulses fire at t0 + (k+1)*P for "
        "k in range(num_pulses) (k = 0..num_pulses-1 half-open). Pulses at t0+P, t0+2P, ..., t0+D "
        "— NEVER include an extra pulse at t0+0 AND t0+D (inclusive endpoints would give D/P + 1 "
        "pulses). Total damage/heal per target = num_pulses * amount."
    ),
    "airstrike_bombs": (
        "For bombs_per_jet B along line from -line_half_length to +line_half_length: "
        "bomb j at offset -L + j*(2*L)/(B-1) for j in range(B) in Fixed math "
        "(exact for B=5, L=42 -> offsets -42, -21, 0, +21, +42). Jet k drops bombs at "
        "t0_k + b*bomb_interval_ticks for b in range(B)."
    ),
    "missile_impact_tick": (
        "Missile strike impact_tick = cast_tick + launch_delay_ticks + flight_ticks "
        "(= cast + 30 + 150 = cast + 180 ticks = 6.0 s total after cast). "
        "Blast ring r detonates at impact_tick + ring.delay_ticks."
    ),
}


# Each entry: `handler` enum string matched exhaustively in Rust `lc-sim::systems::powers`.
POWER_EFFECT_PARAMS: Dict[str, Dict[str, object]] = {
    "SP_OrbitalBeam": {
        "handler": "orbital_beam",
        # Timeline: beam ignites after warmup, sweeps linearly along X across target for duration.
        "warmup_ticks": 45,              # 1.5 s warning before beam ignites
        "duration_ticks": 300,           # 10 s active firing
        "pulse_interval_ticks": 15,      # pulse every 0.5 s -> 20 pulses
        "sweep_half_extent": "50",       # sweeps from tx-50 to tx+50 along X -> max sweep reach = 50+beam_radius <= cursor 100
        "beam_damage_radius": "28",
        "damage_per_pulse": 180,         # 20 pulses * 180 = 3600 raw max on stationary target
        "damage_type": "DEFAULT",        # DEFAULT armor multiplier (avoids ArmorInfantry LASER=0% immunity loophole!)
        "death_type": "EXPLODED",
        "knockback_impulse": "30",
        "truthful_desc": "Superweapon: Ignites an orbital beam at target after 1.5s and sweeps across a 100-radius zone for 10s, firing 20 damage pulses against ground targets.",
    },
    "SP_BallisticMissile": {
        "handler": "missile_strike",
        "launch_delay_ticks": 30,        # 1 s before missile enters descent
        "flight_ticks": 150,             # 5 s descent to target
        # 3 timed blast rings following C++ NeutronMissileSlowDeathUpdate timed-blast concept:
        # d <= inner -> max_damage; inner < d < outer -> linear falloff to min_damage; d >= outer -> 0.
        "blast_rings": [
            {"delay_ticks": 0, "inner_radius": "60", "outer_radius": "150", "max_damage": 2500, "min_damage": 300},
            {"delay_ticks": 15, "inner_radius": "35", "outer_radius": "110", "max_damage": 800, "min_damage": 100},
            {"delay_ticks": 30, "inner_radius": "20", "outer_radius": "70", "max_damage": 300, "min_damage": 50},
        ],
        "damage_type": "EXPLOSION",
        "death_type": "EXPLODED",
        "knockback_impulse": "120",       # physics shock scaled by target mass
        "scorch_fx": "FX_ExplosionLarge",
        "truthful_desc": "Superweapon: Launches a strategic missile at target (6s to impact). Detonates in three expanding blast rings up to 150 radius with heavy blast damage and shockwaves.",
    },
    "SP_RocketBarrage": {
        "handler": "rocket_salvo",
        "start_delay_ticks": 20,
        "rocket_count": 16,
        "interval_ticks": 12,            # 16 rockets, i in range(16), span (16-1)*12 = 180 ticks = 6.0 s between first and last
        "spread_radius": "90",           # impact point scatter radius from target
        "splash_radius": "48",           # 90 + 48 = 138 <= cursor radius 150
        "damage": 300,
        "damage_type": "EXPLOSION",
        "death_type": "EXPLODED",
        "leave_hazard": True,
        "hazard_radius": "36",
        "hazard_duration_ticks": 150,    # 5 s residual chemical hazard per rocket
        "hazard_pulse_interval_ticks": 15,
        "hazard_damage_per_pulse": 18,   # POISON damage -> Armor POISON multipliers apply (HAZMAT protects infantry!)
        "hazard_damage_type": "POISON",
        # Deterministic scatter uses world LogicRng with fixed integer seed offset per cast (stored in event state & hashed).
        "truthful_desc": "Saturates target area (up to 150 radius) with 16 toxic rockets spaced 12 ticks apart (0.4s between rockets), causing explosive impacts and lingering poison hazard zones for 5s.",
    },
    "SP_CoalitionAirstrike": {
        "handler": "airstrike",
        "start_delay_ticks": 30,         # 1 s fly-in delay
        "jet_count": 2,                  # twin fighters (matches SCIENCE_COA_AIRSTRIKE desc)
        "parallel_spacing": "18",        # second strike line offset by +/-18 in Y
        "line_half_length": "42",        # bombs at exact integer offsets -42, -21, 0, +21, +42 along X
        "bombs_per_jet": 5,              # positions at -42, -21, 0, +21, +42 (exact integers)
        "bomb_interval_ticks": 8,        # 5 bombs over 32 ticks per jet
        "damage": 160,
        "damage_radius": "30",           # conservative extent 42 + 30 + 18 = 90 <= cursor radius 90 (matches validate_power_params)
        "damage_type": "EXPLOSION",
        "death_type": "EXPLODED",
        "truthful_desc": "Calls in twin fighter-bombers to strike along a target line, dropping 5 bombs per aircraft within a 90-radius target zone.",
    },
    "SP_CoalitionParadrop": {
        "handler": "spawn_ocl",
        "ocl": "OCL_ParadropCoalition",  # CoalitionAssaultTrooper x4 (verified ObjectCreationList.ini)
        "formation_spread_radius": "32", # units placed at passable positions within this radius of target (<= cursor 70)
        "reject_underwater": True,
        "drop_visual_ticks": 45,         # client-only parachute descent animation hint on SimEvent (no sim lock)
        "truthful_desc": "Airdrops a squad of 4 Assault Troopers at the target location.",
    },
    "SP_CoalitionRecon": {
        "handler": "area_reveal",
        "reveal_radius": "200",          # matches RadiusCursorRadius = 200
        "duration_ticks": 300,           # 10 s temporary shroud clear (port_defined; legacy SpyVision had different global behavior)
        "allow_target_in_shroud": True,  # matches C++ ActionManager putting SPECIAL_SPY_SATELLITE in anywhere-on-map group
        "truthful_desc": "Reveals fog of war in a 200-radius target zone for 10 seconds.",
    },
    "SP_SyndicateArtillery": {
        "handler": "artillery_barrage",
        "start_delay_ticks": 20,
        "shell_count": 16,
        "interval_ticks": 10,            # 16 shells, i in range(16), span (16-1)*10 = 150 ticks = 5.0 s between first and last
        "shell_flight_ticks": 30,        # 1 s shell travel from impact schedule to detonation
        "spread_radius": "80",           # scatter radius from target
        "splash_radius": "28",           # 80 + 28 = 108 <= cursor radius 110
        "damage": 190,
        "damage_type": "EXPLOSION",
        "death_type": "EXPLODED",
        "truthful_desc": "Fires a heavy off-map artillery barrage of 16 shells spaced 10 ticks apart into a 110-radius target zone.",
    },
    "SP_SyndicateMines": {
        "handler": "minefield",
        "mine_count": 24,
        "max_mine_site_radius": "68",    # canonical placement radius: mines spawn at passable sites with distance <= max_mine_site_radius from target
        "trigger_radius": "16",
        "blast_radius": "20",            # 68 max site radius + 20 blast = 88 <= cursor radius 90
        "damage": 130,
        "damage_type": "EXPLOSION",
        "emp_ticks": 0,
        "arm_ticks": 30,
        "detonation_inclusion_rule": "Mines spawn at passable sites with distance <= max_mine_site_radius (68) from target; trigger when enemy ground unit within trigger_radius (16) of mine; blast deals damage within blast_radius (20) of mine; max mine blast edge from target <= 68 + 20 = 88 <= cursor radius 90",
        "truthful_desc": "Airdrops a defensive minefield of 24 proximity mines within a 90-radius area. Mines arm after 1s and detonate on enemy ground units.",
    },
    "SP_SyndicateEMP": {
        "handler": "emp_pulse",
        "delay_ticks": 15,               # 0.5 s charge FX before pulse
        "effect_radius": "130",          # matches RadiusCursorRadius = 130
        "disabled_duration_ticks": 450,  # 15 s EMP disable (port_defined: C++ EMPUpdate DisabledDuration default is 0 without INI)
        "relationship_filter": "ENEMIES", # disables enemy vehicles & structures only (not caster's own or allies)
        "truthful_desc": "Disables enemy vehicles and structures in a 130-radius target zone for 15 seconds. Does not harm units or structures.",
    },
    "SP_InsurgentAmbush": {
        "handler": "spawn_ocl",
        "ocl": "OCL_AmbushInsurgents",   # InsurgentMilitia x5 (verified ObjectCreationList.ini)
        "formation_spread_radius": "32", # <= cursor radius 80
        "reject_underwater": True,
        "drop_visual_ticks": 0,
        "truthful_desc": "Spawns an ambush squad of 5 Militia fighters at the target location.",
    },
    "SP_InsurgentRepair": {
        "handler": "repair_zone",
        "radius": "120",                 # matches RadiusCursorRadius = 120
        "duration_ticks": 150,           # 5 s repair field
        "pulse_interval_ticks": 15,      # 10 pulses (150/15)
        "heal_per_pulse": 40,            # 10 * 40 = 400 HP max repair per vehicle
        "truthful_desc": "Rapidly repairs friendly vehicles in a 120-radius target zone, restoring up to 400 HP per vehicle over 10 pulses spaced 15 ticks apart (5s total).",
    },
}

# Per-power targeting policy from C++ ActionManager (verified by spec explorer D):
# All 11 are location-only (cannot target an object or no-target directly), 10 forbid casting into shroud,
# SPECIAL_SPY_SATELLITE allows targeting anywhere on the map.
POWER_TARGETING_RULES: Dict[str, object] = {
    "location_only": True,
    "default_requires_clear_shroud": True,
    "shroud_exempt_enums": ["SPECIAL_SPY_SATELLITE"],
    "paradrop_reject_underwater_enums": ["SPECIAL_PARADROP_AMERICA"],
    "citation": "GeneralsMD/Code/GameEngine/Source/Common/RTS/ActionManager.cpp:1500-1507,1511-1566,1780-1826,1908-1959",
}


def _d(v: object) -> Decimal:
    return Decimal(str(v))


_POSITIVE_TICK_KEYS = frozenset({
    "duration_ticks",
    "pulse_interval_ticks",
    "interval_ticks",
    "bomb_interval_ticks",
    "hazard_duration_ticks",
    "hazard_pulse_interval_ticks",
    "disabled_duration_ticks",
    "delay_ticks",
    "arm_ticks",
})
_NONNEGATIVE_TICK_KEYS = frozenset({
    "start_delay_ticks",
    "launch_delay_ticks",
    "warmup_ticks",
    "shell_flight_ticks",
    "flight_ticks",
    "drop_visual_ticks",
    "emp_ticks",
})
_POSITIVE_COUNT_FIELDS = {
    "orbital_beam": ("damage_per_pulse",),
    "rocket_salvo": ("rocket_count", "damage", "hazard_damage_per_pulse"),
    "airstrike": ("jet_count", "bombs_per_jet", "damage"),
    "artillery_barrage": ("shell_count", "damage"),
    "minefield": ("mine_count", "damage"),
    "repair_zone": ("heal_per_pulse",),
}


def _is_int(v: object) -> bool:
    return isinstance(v, int) and not isinstance(v, bool)


def _dec_field(pname: str, owner: Dict[str, object], key: str, errors: List[str]) -> Optional[Decimal]:
    raw = owner.get(key)
    try:
        return Decimal(str(raw))
    except (InvalidOperation, ValueError, TypeError):
        errors.append(f"{pname} invalid numeric value {key}={raw!r}")
        return None


def validate_power_params(powers_ini: Dict[str, Dict[str, object]]) -> List[str]:
    """Cross-checks `POWER_EFFECT_PARAMS` against parsed `SpecialPower.ini` spec dict.

    Validates all positive/non-negative integer tick fields BEFORE any division or modulo so
    invalid parameters can never crash validation with `ZeroDivisionError`/`TypeError`.
    """
    errors: List[str] = []
    if set(POWER_EFFECT_PARAMS.keys()) != set(powers_ini.keys()):
        errors.append(
            f"power param keys mismatch SpecialPower.ini names: "
            f"missing={sorted(set(powers_ini) - set(POWER_EFFECT_PARAMS))}, "
            f"extra={sorted(set(POWER_EFFECT_PARAMS) - set(powers_ini))}"
        )
        return errors

    for pname, ini in powers_ini.items():
        p = POWER_EFFECT_PARAMS[pname]
        h = p["handler"]

        # 1. Validate every direct tick field and required count field FIRST (no arithmetic yet).
        invalid_params = False
        for key in sorted(p):
            if not key.endswith("_ticks"):
                continue
            val = p[key]
            if not _is_int(val):
                errors.append(f"{pname} {key} must be an integer tick count, got {val!r}")
                invalid_params = True
                continue
            if key in _POSITIVE_TICK_KEYS and val <= 0:
                errors.append(f"{pname} {key} must be > 0, got {val}")
                invalid_params = True
            elif key in _NONNEGATIVE_TICK_KEYS and val < 0:
                errors.append(f"{pname} {key} must be >= 0, got {val}")
                invalid_params = True
        for ring in p.get("blast_rings") or []:
            d = ring.get("delay_ticks") if isinstance(ring, dict) else None
            if not _is_int(d) or d < 0:
                errors.append(f"{pname} blast ring delay_ticks must be a non-negative integer, got {d!r}")
                invalid_params = True
        for key in _POSITIVE_COUNT_FIELDS.get(h, ()):
            val = p.get(key)
            if not _is_int(val) or val <= 0:
                errors.append(f"{pname} {key} must be a positive integer, got {val!r}")
                invalid_params = True
        if invalid_params:
            # Skip all divisions/modulos on rejected parameters; report errors collected so far.
            continue

        cursor_r = _dec_field(pname, ini, "radius", errors)
        if cursor_r is None:
            continue

        if h == "orbital_beam":
            half = _dec_field(pname, p, "sweep_half_extent", errors)
            beam_r = _dec_field(pname, p, "beam_damage_radius", errors)
            if half is None or beam_r is None:
                continue
            reach = half + beam_r
            if reach > cursor_r:
                errors.append(f"{pname} beam max sweep reach {reach} exceeds cursor radius {cursor_r}")
            dur = int(p["duration_ticks"])
            iv = int(p["pulse_interval_ticks"])
            if dur % iv != 0:
                errors.append(
                    f"{pname} duration_ticks {dur} must be divisible by pulse_interval_ticks {iv} (exact integer pulses)"
                )
            else:
                num_pulses = dur // iv
                if str(num_pulses) not in str(p.get("truthful_desc", "")):
                    errors.append(f"{pname} truthful_desc missing pulse count {num_pulses}")
        elif h == "missile_strike":
            rings = p.get("blast_rings") or []
            if not rings:
                errors.append(f"{pname} blast_rings must not be empty")
            for idx, ring in enumerate(rings):
                label = f"{pname} blast_rings[{idx}]"
                outer = _dec_field(label, ring, "outer_radius", errors)
                inner = _dec_field(label, ring, "inner_radius", errors)
                if outer is None or inner is None:
                    continue
                if outer <= 0 or inner < 0 or inner >= outer:
                    errors.append(f"{label} radii must satisfy 0 <= inner < outer, got inner={inner} outer={outer}")
                if outer > cursor_r:
                    errors.append(f"{pname} blast outer_radius {outer} exceeds cursor radius {cursor_r}")
        elif h == "rocket_salvo":
            spread = _dec_field(pname, p, "spread_radius", errors)
            splash = _dec_field(pname, p, "splash_radius", errors)
            if spread is None or splash is None:
                continue
            if spread + splash > cursor_r:
                errors.append(f"{pname} rocket spread+splash {spread + splash} exceeds cursor radius {cursor_r}")
            desc = str(p.get("truthful_desc", ""))
            if str(p["rocket_count"]) not in desc:
                errors.append(f"{pname} truthful_desc missing rocket_count {p['rocket_count']}")
            if str(p["interval_ticks"]) not in desc:
                errors.append(f"{pname} truthful_desc missing interval_ticks {p['interval_ticks']}")
        elif h == "airstrike":
            half_l = _dec_field(pname, p, "line_half_length", errors)
            dmg_r = _dec_field(pname, p, "damage_radius", errors)
            spacing = _dec_field(pname, p, "parallel_spacing", errors)
            if half_l is None or dmg_r is None or spacing is None:
                continue
            max_reach = half_l + dmg_r + spacing
            if max_reach > cursor_r:
                errors.append(f"{pname} airstrike extent+radius+spacing {max_reach} exceeds cursor radius {cursor_r}")
            if int(p["bombs_per_jet"]) < 2:
                errors.append(f"{pname} bombs_per_jet must be >= 2 for exact linspace endpoints, got {p['bombs_per_jet']}")
            if str(p["bombs_per_jet"]) not in str(p.get("truthful_desc", "")):
                errors.append(f"{pname} truthful_desc missing bombs_per_jet {p['bombs_per_jet']}")
        elif h == "spawn_ocl":
            spread = _dec_field(pname, p, "formation_spread_radius", errors)
            if spread is None:
                continue
            if spread > cursor_r:
                errors.append(f"{pname} formation spread {spread} exceeds cursor radius {cursor_r}")
            ocl_name = str(p.get("ocl", ""))
            if not ocl_name.startswith("OCL_"):
                errors.append(f"{pname} invalid OCL reference {ocl_name}")
        elif h == "area_reveal":
            reveal = _dec_field(pname, p, "reveal_radius", errors)
            if reveal is None:
                continue
            if reveal != cursor_r:
                errors.append(f"{pname} reveal_radius should equal cursor radius {cursor_r}")
        elif h == "artillery_barrage":
            spread = _dec_field(pname, p, "spread_radius", errors)
            splash = _dec_field(pname, p, "splash_radius", errors)
            if spread is None or splash is None:
                continue
            if spread + splash > cursor_r:
                errors.append(f"{pname} artillery spread+splash {spread + splash} exceeds cursor radius {cursor_r}")
            desc = str(p.get("truthful_desc", ""))
            if str(p["shell_count"]) not in desc:
                errors.append(f"{pname} truthful_desc missing shell_count {p['shell_count']}")
            if str(p["interval_ticks"]) not in desc:
                errors.append(f"{pname} truthful_desc missing interval_ticks {p['interval_ticks']}")
        elif h == "minefield":
            msite = _dec_field(pname, p, "max_mine_site_radius", errors)
            trigger = _dec_field(pname, p, "trigger_radius", errors)
            blast = _dec_field(pname, p, "blast_radius", errors)
            if msite is None or trigger is None or blast is None:
                continue
            if msite <= 0:
                errors.append(f"{pname} max_mine_site_radius must be > 0, got {msite}")
            if trigger <= 0:
                errors.append(f"{pname} trigger_radius must be > 0, got {trigger}")
            if blast <= 0:
                errors.append(f"{pname} blast_radius must be > 0, got {blast}")
            if msite + blast > cursor_r:
                errors.append(f"{pname} max mine site radius + blast {msite + blast} exceeds cursor radius {cursor_r}")
            if str(p["mine_count"]) not in str(p.get("truthful_desc", "")):
                errors.append(f"{pname} truthful_desc missing mine_count {p['mine_count']}")
        elif h == "emp_pulse":
            eff_r = _dec_field(pname, p, "effect_radius", errors)
            if eff_r is None:
                continue
            if eff_r != cursor_r:
                errors.append(f"{pname} effect_radius should equal cursor radius {cursor_r}")
        elif h == "repair_zone":
            rad = _dec_field(pname, p, "radius", errors)
            if rad is None:
                continue
            if rad != cursor_r:
                errors.append(f"{pname} repair radius should equal cursor radius {cursor_r}")
            dur = int(p["duration_ticks"])
            iv = int(p["pulse_interval_ticks"])
            if dur % iv != 0:
                errors.append(
                    f"{pname} duration_ticks {dur} must be divisible by pulse_interval_ticks {iv} (exact integer pulses)"
                )
            else:
                num_pulses = dur // iv
                total_heal = num_pulses * int(p["heal_per_pulse"])
                expected_hint = 400
                if total_heal != expected_hint:
                    errors.append(f"{pname} total heal {total_heal} != tooltip value {expected_hint}")
                desc = str(p.get("truthful_desc", ""))
                if str(num_pulses) not in desc:
                    errors.append(f"{pname} truthful_desc missing pulse count {num_pulses}")
                if str(total_heal) not in desc:
                    errors.append(f"{pname} truthful_desc missing total_heal {total_heal}")
        else:
            errors.append(f"{pname} unknown power handler {h!r}")

    return errors
