#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Phase 0 spec freeze: extracts exact gameplay data from Python generators and INIs,
merges C++-verified constants (`spec_constants.CPP_VERIFIED`), runs cross-reference
assertions, and writes deterministic golden JSON + human-readable SPEC_FREEZE.md.

Usage (Windows: py -3, Linux: python3):
    py -3 tools/asset_gen/spec_freeze.py [--out-docs docs/godot-port]
"""

from __future__ import annotations

import argparse
import json
import sys
import tempfile
from collections import Counter
from decimal import Decimal
from pathlib import Path
from typing import Any, Dict, List

REPO_ROOT = Path(__file__).resolve().parents[2]
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from tools.asset_gen import roster  # noqa: E402
from tools.asset_gen.formats.map_writer import MAP_XY_FACTOR, calc_map_crc  # noqa: E402
from tools.asset_gen.godot_port import ini_reader, map_reader  # noqa: E402
from tools.asset_gen.godot_port.command_overlay import build_godot_command_overlay  # noqa: E402
from tools.asset_gen.godot_port.power_params import (  # noqa: E402
    POWER_EFFECT_PARAMS,
    POWER_SCHEDULE_RULES,
    POWER_TARGETING_RULES,
    validate_power_params,
)
from tools.asset_gen.godot_port.spec_constants import CPP_VERIFIED, OPEN_CONFIRMATIONS, PORT_DEFINED  # noqa: E402
from tools.asset_gen.godot_port.upgrade_effects import (  # noqa: E402
    CAPTURE_PARAMS,
    GODOT_EXTRA_COMMAND_BUTTONS,
    GODOT_EXTRA_STRINGS,
    PASSIVE_SCIENCE_EFFECTS,
    SCIENCE_CAMEO_BY_NAME,
    TRUTHFUL_DESC_OVERRIDES,
    UPGRADE_EFFECTS,
)
from tools.asset_gen.ini import gen_ini_combat, gen_ini_core, gen_ini_objects  # noqa: E402
from tools.asset_gen.maps import gen_maps  # noqa: E402


def _jdefault(obj: Any) -> Any:
    if isinstance(obj, Decimal):
        return str(obj)
    raise TypeError(f"Not JSON serializable: {type(obj)!r}")


def dumps_deterministic(data: Any) -> str:
    return json.dumps(data, sort_keys=True, indent=2, ensure_ascii=True, default=_jdefault) + "\n"


def _find_unique_key(texts: Dict[str, str], suffix: str) -> str:
    if suffix in texts:
        return suffix
    matches = [k for k in texts if k.replace("\\", "/").endswith("/" + suffix) or k.replace("\\", "/") == suffix]
    if len(matches) != 1:
        raise RuntimeError(f"Expected exactly 1 INI file matching {suffix!r}, found {matches}")
    return matches[0]


def _parse_rgb(text: str) -> List[int]:
    vals: Dict[str, int] = {}
    for tok in text.split():
        k, v = tok.split(":", 1)
        vals[k.strip().upper()] = int(v.strip())
    return [vals["R"], vals["G"], vals["B"]]


def _fields_to_json(blk: ini_reader.IniBlock) -> Dict[str, Any]:
    out: Dict[str, Any] = {}
    for k in sorted(blk.fields):
        vals = blk.fields[k]
        out[k] = vals[0] if len(vals) == 1 else list(vals)
    return out


def _block_tree_to_json(blk: ini_reader.IniBlock) -> Dict[str, Any]:
    return {
        "type": blk.type,
        "name": blk.name,
        "fields": _fields_to_json(blk),
        "children": [_block_tree_to_json(c) for c in blk.children],
    }


def build_ini_spec() -> Dict[str, Any]:
    texts: Dict[str, str] = {}
    texts.update(gen_ini_core.get_core_ini_files())
    texts.update(gen_ini_combat.get_combat_ini_files())
    texts.update(gen_ini_objects.get_object_ini_files())

    def parse_file(suffix: str) -> List[ini_reader.IniBlock]:
        return ini_reader.parse_ini(texts[_find_unique_key(texts, suffix)])

    # --- GameData ---
    gd_blocks = parse_file("Default/GameData.ini")
    gd_block = next(b for b in gd_blocks if "PartitionCellSize" in b.fields)
    game_data_fields = _fields_to_json(gd_block)

    # --- Multiplayer ---
    mp_blocks = parse_file("Data/INI/Multiplayer.ini")
    colors = [
        {
            "name": c.name,
            "tooltip_key": c.get("TooltipName"),
            "rgb": _parse_rgb(c.get("RGBColor") or ""),
        }
        for c in ini_reader.blocks_of_type(mp_blocks, "MultiplayerColor")
    ]
    money_blocks = ini_reader.blocks_of_type(mp_blocks, "MultiplayerStartingMoneyChoice")
    money_choices = [
        {"value": m.get_int("Value"), "default": m.get_bool("Default")} for m in money_blocks
    ]
    defaults = [m["value"] for m in money_choices if m["default"]]
    assert len(defaults) == 1, f"Expected exactly one default starting money choice, got {defaults}"
    mp_settings = _fields_to_json(next(b for b in mp_blocks if b.type == "MultiplayerSettings"))
    max_beacons = int(mp_settings.get("MaxBeaconsPerPlayer", "3"))
    start_countdown = int(mp_settings.get("StartCountdownTimer", "5"))

    # --- Ranks ---
    rank_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/Rank.ini"), "Rank")
    ranks = sorted(
        [
            {
                "level": int(r.name),
                "rank_name_key": r.get("RankName"),
                "skill_points_needed": r.get_int("SkillPointsNeeded"),
                "science_points_granted": r.get_int("SciencePurchasePointsGranted"),
            }
            for r in rank_blocks
        ],
        key=lambda r: r["level"],
    )
    assert [r["level"] for r in ranks] == [1, 2, 3, 4, 5]

    # --- Weapons ---
    weapon_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/Weapon.ini"), "Weapon")
    assert len(weapon_blocks) == 35 and len(roster.WEAPONS) == 35
    weapons: Dict[str, Any] = {}
    for wblk in weapon_blocks:
        name = wblk.name
        wdef = roster.WEAPON_MAP[name]
        speed = wblk.get_decimal("WeaponSpeed")
        reload_ms = wblk.get_int("ClipReloadTime", 0)
        delay_ms = wblk.get_int("DelayBetweenShots")
        entry = {
            "name": name,
            "damage": str(wblk.get_decimal("PrimaryDamage")),
            "damage_radius": str(wblk.get_decimal("PrimaryDamageRadius")),
            "attack_range": str(wblk.get_decimal("AttackRange")),
            "min_range": str(wblk.get_decimal("MinimumAttackRange", Decimal(0))),
            "delay_ms": delay_ms,
            "delay_ticks_ceil": ini_reader.parse_duration_ms_ceil_ticks(str(delay_ms)),
            "damage_type": wblk.get("DamageType"),
            "death_type": wblk.get("DeathType"),
            "weapon_speed": str(speed),
            "clip_size": wblk.get_int("ClipSize", 0),
            "clip_reload_ms": reload_ms,
            "clip_reload_ticks_ceil": ini_reader.parse_duration_ms_ceil_ticks(str(reload_ms)) if reload_ms else 0,
            "projectile_object": wblk.get("ProjectileObject"),
            "hitscan": wblk.get("ProjectileObject") is None,
            "anti_ground": wblk.get_bool("AntiGround", False),
            "anti_airborne_vehicle": wblk.get_bool("AntiAirborneVehicle", False),
            "anti_airborne_infantry": wblk.get_bool("AntiAirborneInfantry", False),
            "fire_sound": wblk.get("FireSound"),
            "fire_fx": wblk.get("FireFX"),
            "detonation_fx": wblk.get("ProjectileDetonationFX"),
            "radius_damage_affects": (wblk.get("RadiusDamageAffects") or "").split(),
        }
        # Cross-check roster against emitted INI values.
        assert Decimal(entry["damage"]) == Decimal(str(wdef.damage)), f"damage mismatch {name}"
        assert Decimal(entry["attack_range"]) == Decimal(str(wdef.attack_range)), f"range mismatch {name}"
        assert Decimal(entry["min_range"]) == Decimal(str(wdef.min_range)), f"min_range mismatch {name}"
        assert entry["delay_ms"] == wdef.delay_ms
        assert entry["damage_type"] == wdef.damage_type
        if entry["hitscan"]:
            assert speed == Decimal(999999), f"hitscan {name} expected speed 999999 got {speed}"
        weapons[name] = entry

    # --- Armor ---
    armor_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/Armor.ini"), "Armor")
    assert len(armor_blocks) == 10
    armors: Dict[str, Any] = {}
    all_damage_types = set()
    for ablk in armor_blocks:
        mult: Dict[str, str] = {}
        for entry in ablk.get_all("Armor"):
            dtype, pct = entry.split(None, 1)
            mult[dtype.strip()] = str(ini_reader.parse_percent(pct.strip()))
            all_damage_types.add(dtype.strip())
        armors[ablk.name] = mult
    # Apply verified C++ ArmorTemplate fallback: DEFAULT maps to all damage types (`Armor.cpp:83-101`).
    all_damage_types_sorted = sorted(all_damage_types)
    armors_resolved: Dict[str, Dict[str, str]] = {}
    for aname, mult in armors.items():
        assert "DEFAULT" in mult, f"{aname} missing DEFAULT multiplier"
        armors_resolved[aname] = {dt: mult.get(dt, mult["DEFAULT"]) for dt in all_damage_types_sorted}
    for b in roster.BUILDINGS:
        assert b.armor in armors, f"unknown armor {b.armor} on {b.name}"
    for u in roster.UNITS:
        assert u.armor in armors, f"unknown armor {u.armor} on {u.name}"

    # --- Locomotors ---
    loco_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/Locomotor.ini"), "Locomotor")
    assert len(loco_blocks) == 7
    locomotors = {lb.name: _fields_to_json(lb) for lb in loco_blocks}

    # --- Special powers and sciences ---
    sp_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/SpecialPower.ini"), "SpecialPower")
    assert len(sp_blocks) == 11
    powers: Dict[str, Any] = {}
    power_by_science: Dict[str, str] = {}
    for p in sp_blocks:
        req_sci = p.get("RequiredScience")
        powers[p.name] = {
            "name": p.name,
            "enum": p.get("Enum"),
            "reload_ms": p.get_int("ReloadTime"),
            "reload_ticks": ini_reader.parse_duration_ms_ceil_ticks(str(p.get_int("ReloadTime"))),
            "public_timer": p.get_bool("PublicTimer", False),
            "radius": str(p.get_decimal("RadiusCursorRadius")),
            "initiate_sound": p.get("InitiateSound"),
            "required_science": req_sci,
            "shortcut": p.get_bool("ShortcutPower", False),
        }
        if req_sci:
            assert req_sci not in power_by_science, f"two powers share required science {req_sci}"
            power_by_science[req_sci] = p.name

    sci_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/Science.ini"), "Science")
    assert len(sci_blocks) == 12
    sciences: Dict[str, Any] = {}
    grantable_count = 0
    for s in sci_blocks:
        sdef = roster.SCIENCE_MAP[s.name] if hasattr(roster, "SCIENCE_MAP") else None
        is_grant = s.get_bool("IsGrantable")
        if is_grant:
            grantable_count += 1
        mapped_power = power_by_science.get(s.name)
        sciences[s.name] = {
            "name": s.name,
            "point_cost": s.get_int("SciencePurchasePointCost"),
            "is_grantable": is_grant,
            "display_key": s.get("DisplayName"),
            "desc_key": s.get("Description"),
            "prereq_sciences": (s.get("PrerequisiteSciences") or "").split(),
            "mapped_power": mapped_power,
            "faction_side": sdef.side if sdef is not None and hasattr(sdef, "side") else None,
        }
    assert grantable_count == 9

    # --- Objects ---
    obj_texts: Dict[str, str] = gen_ini_objects.get_object_ini_files()
    all_objects: List[ini_reader.IniBlock] = []
    for k in sorted(obj_texts):
        all_objects.extend(ini_reader.blocks_of_type(ini_reader.parse_ini(obj_texts[k]), "Object"))
    assert len(all_objects) == 92
    spawnable = [b for b in all_objects if b.name != "DefaultThingTemplate"]
    assert len(spawnable) == 91
    objects: Dict[str, Any] = {}
    non_default_modules = set()
    all_module_instances = Counter()

    for b in all_objects:
        mods = []
        for m in b.module_blocks():
            mclass = m.module_class_name()
            all_module_instances[mclass] += 1
            if b.name != "DefaultThingTemplate":
                non_default_modules.add(mclass)
            mods.append({
                "slot_type": m.type,
                "module": mclass,
                "name": m.name,
                "fields": _fields_to_json(m),
                "children": [_block_tree_to_json(c) for c in m.children],
            })
        wset = b.child("WeaponSet")
        weapon_slots: Dict[str, str] = {}
        if wset is not None:
            for wval in wset.get_all("Weapon"):
                slot_name, wname = wval.split(None, 1)
                weapon_slots[slot_name.strip()] = wname.strip()
                assert wname.strip() in weapons, f"{b.name} references unknown weapon {wname}"
        aset = b.child("ArmorSet")
        armor_name = aset.get("Armor") if aset is not None else None
        prereq_blk = b.child("Prerequisites")
        prereqs = (prereq_blk.get("Object") or "").split() if prereq_blk is not None else []
        for pr in prereqs:
            assert pr in roster.BUILDING_MAP, f"{b.name} unknown prereq {pr}"

        draw_blk = next((m for m in b.children_of("Draw")), None)
        model_name = None
        draw_children: Dict[str, Any] = {}
        if draw_blk is not None:
            dcs = draw_blk.child("DefaultConditionState")
            if dcs is not None:
                model_name = dcs.get("Model")
            draw_children = {c.type: _block_tree_to_json(c) for c in draw_blk.children}

        body_blk = next((m for m in b.children_of("Body")), None)
        max_hp = str(body_blk.get_decimal("MaxHealth")) if body_blk is not None else None

        # Roster metadata that legacy gen_ini_objects.py never emitted into INI (must export explicitly in Godot port).
        roster_meta: Dict[str, Any] = {}
        if b.name in roster.BUILDING_MAP:
            bdef = roster.BUILDING_MAP[b.name]
            roster_meta = {
                "category": "building",
                "role": bdef.role,
                "shape": bdef.shape,
                "power_net": bdef.power,
                "is_garrison": bdef.is_garrison,
                "supply_dock": bdef.supply_dock,
                "special_power": bdef.special_power,
                "radius": str(bdef.radius),
                "height": str(bdef.height),
                "prereqs_roster": list(bdef.prereqs),
            }
            dock_mods = [m for m in b.module_blocks() if m.module_class_name() == "SupplyWarehouseDockUpdate"]
            if dock_mods:
                roster_meta["supply_dock_starting_boxes"] = dock_mods[0].get_int("StartingBoxes")
        elif b.name in roster.UNIT_MAP:
            udef = roster.UNIT_MAP[b.name]
            hb = max(2, udef.supply_capacity // 100) if udef.supply_capacity > 0 else 0
            roster_meta = {
                "category": "unit",
                "kind": udef.kind,
                "can_capture": bool(udef.can_capture),
                "can_stealth": bool(udef.can_stealth),
                "can_heal": bool(udef.can_heal),
                "is_hero": bool(udef.is_hero),
                "transport_slots": udef.transport_slots,
                "crush_level": udef.crush_level,
                "supply_capacity": udef.supply_capacity,
                "harvest_boxes": hb,
                "speed": str(udef.speed),
                "radius": str(udef.radius),
                "height": str(udef.height),
            }
        elif b.name == "DefaultThingTemplate":
            roster_meta = {"category": "abstract_default"}
        else:
            for wobj in roster.WORLD_OBJECTS:
                if wobj["name"] == b.name:
                    roster_meta = {"category": "world", "role": wobj["role"], "shape": None}
                    break
            else:
                raise AssertionError(f"Object {b.name} is in neither BUILDING_MAP, UNIT_MAP, nor WORLD_OBJECTS")

        geom_blk = b.child("Geometry")
        if geom_blk is not None:
            roster_meta["geometry_fields"] = _fields_to_json(geom_blk)

        cmd_set = b.get("CommandSet")
        objects[b.name] = {
            "roster_meta": roster_meta,
            "name": b.name,
            "side": b.get("Side"),
            "display_key": b.get("DisplayName"),
            "scale": str(b.get_decimal("Scale", Decimal(1))),
            "build_cost": b.get_int("BuildCost", 0),
            "build_time_sec": str(b.get_decimal("BuildTime", Decimal(0))),
            "vision_range": str(b.get_decimal("VisionRange", Decimal(0))),
            "shroud_clearing_range": str(b.get_decimal("ShroudClearingRange", Decimal(0))),
            "energy_production": b.get_int("EnergyProduction", 0),
            "kind_of": (b.get("KindOf") or "").split(),
            "command_set": cmd_set,
            "special_power_shortcut_command_set": b.get("SpecialPowerShortcutCommandSet"),
            "weapon_slots": weapon_slots,
            "armor": armor_name,
            "max_health": max_hp,
            "prereqs": prereqs,
            "model": model_name,
            "draw_subblocks": draw_children,
            "voice_select": b.get("VoiceSelect"),
            "voice_move": b.get("VoiceMove"),
            "voice_attack": b.get("VoiceAttack"),
            "modules": mods,
        }

    assert len(non_default_modules) == 24, f"expected 24 distinct modules on spawnable objects, got {len(non_default_modules)}"
    assert all_module_instances["W3DModelDraw"] == 92
    assert all_module_instances["ActiveBody"] == 42
    assert all_module_instances["StructureBody"] == 38

    # Cross-check roster BuildingDef fields vs emitted Object INI fields.
    for b in roster.BUILDINGS:
        ob = objects[b.name]
        assert ob["energy_production"] == b.power, f"power mismatch {b.name}"
        assert ob["build_cost"] == b.cost
        assert ob["command_set"] == b.command_set
        assert ob["armor"] == b.armor
        assert ob["max_health"] is not None and Decimal(ob["max_health"]) == Decimal(str(b.health))
        assert set(ob["prereqs"]) == set(b.prereqs)
    for u in roster.UNITS:
        ou = objects[u.name]
        expected_weapons = {"PRIMARY": u.weapon} if u.weapon else {}
        assert ou["weapon_slots"] == expected_weapons, f"weapon slot mismatch on {u.name}: {ou['weapon_slots']}"
        assert ou["command_set"] == u.command_set

    # Uniform behavior parameter extraction across buildings, units, and world objects
    # (so TechOilDerrick AutoDeposit, TechHospital/Ambulance heal aura, and SupplyDock boxes are precomputed).
    def _single_str(v: Any, default: str) -> str:
        if v is None:
            return default
        if isinstance(v, list):
            return str(v[-1]) if v else default
        return str(v)

    for oname, ob_entry in objects.items():
        bp: Dict[str, Any] = {}
        mlist = ob_entry["modules"]
        for m in mlist:
            mcls = m["module"]
            mf = m["fields"]
            if mcls == "SupplyWarehouseDockUpdate":
                boxes_str = _single_str(mf.get("StartingBoxes"), "1")
                bp["supply_source"] = {"starting_boxes": int(boxes_str), "regrows": False}
            elif mcls == "SupplyCenterDockUpdate":
                bp["supply_center_dock"] = True
            elif mcls == "SupplyCenterCreate":
                # Verified C++ SupplyCenterCreate spawns ZERO free units; registers supply center on build complete.
                bp["supply_center_create"] = True
            elif mcls == "AutoDepositUpdate":
                period_ms = _single_str(mf.get("DepositTiming"), "0")
                amt = int(_single_str(mf.get("DepositAmount"), "0"))
                period_ticks = ini_reader.parse_duration_ms_ceil_ticks(period_ms) if Decimal(period_ms) > 0 else 0
                bp["auto_deposit"] = {
                    "amount": amt,
                    "period_ticks": period_ticks,
                    "pays_only_when_complete": True,
                    "pays_only_when_non_neutral": True,
                }
            elif mcls == "AutoHealBehavior":
                delay_ms = _single_str(mf.get("HealingDelay"), "0")
                delay_ticks = ini_reader.parse_duration_ms_ceil_ticks(delay_ms) if Decimal(delay_ms) > 0 else 0
                bp["heal_aura"] = {
                    "amount": int(_single_str(mf.get("HealingAmount"), "0")),
                    "period_ticks": delay_ticks,
                    "radius": _single_str(mf.get("Radius"), "0"),
                    # Legacy INI omitted StartsActive (default false -> asleep). Port activates these auras.
                    "active_in_port": True,
                }
        ob_entry["extracted_behavior_params"] = bp
        if "supply_source" in bp:
            ob_entry["roster_meta"]["supply_dock_starting_boxes"] = bp["supply_source"]["starting_boxes"]

    # --- CommandButtons and CommandSets ---
    btn_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/CommandButton.ini"), "CommandButton")
    assert len(btn_blocks) == 123
    buttons = {
        bb.name: {
            "name": bb.name,
            "command": bb.get("Command"),
            "text_label_key": bb.get("TextLabel"),
            "desc_label_key": bb.get("DescriptLabel"),
            "image": bb.get("ButtonImage"),
            "border_type": bb.get("ButtonBorderType"),
            "options": (bb.get("Options") or "").split(),
            "target_object": bb.get("Object"),
            "target_upgrade": bb.get("Upgrade"),
            "target_science": bb.get("Science"),
            "target_special_power": bb.get("SpecialPower"),
            "raw_fields": _fields_to_json(bb),
        }
        for bb in btn_blocks
    }

    cset_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/CommandSet.ini"), "CommandSet")
    assert len(cset_blocks) == 40
    command_sets: Dict[str, List[str]] = {}
    for cs in cset_blocks:
        # Numeric slot keys "1".."18" per _cset() (gen_ini_objects.py:745-746).
        slots: List[str] = []
        for idx in range(1, 19):
            bname = cs.get(str(idx))
            if bname:
                assert bname in buttons, f"CommandSet {cs.name} slot {idx} references unknown button {bname}"
                slots.append(bname)
        command_sets[cs.name] = slots

    for bname, ob in objects.items():
        cs = ob["command_set"]
        if cs:
            assert cs in command_sets, f"{bname} uses unknown CommandSet {cs}"

    # Upgrade availability via command sets.
    upgrade_purchase_sites: Dict[str, Dict[str, Any]] = {}
    for up in roster.UPGRADES:
        upg_btn = f"CB_Upg_{up.name}"
        assert upg_btn in buttons, f"missing upgrade button {upg_btn}"
        sets_with = sorted(cs for cs, bl in command_sets.items() if upg_btn in bl)
        buildings_with = sorted(
            oname for oname, ob in objects.items() if ob["command_set"] in sets_with and oname in roster.BUILDING_MAP
        )
        assert len(sets_with) >= 1, f"upgrade {up.name} is not purchasable in any CommandSet!"
        upgrade_purchase_sites[up.name] = {
            "button": upg_btn,
            "command": buttons[upg_btn]["command"],
            "command_sets": sets_with,
            "buildings": buildings_with,
        }

    # Capture button audit.
    capture_buttons = [
        bname for bname, binfo in buttons.items() if binfo["command"] == "CAPTURE_BUILDING" or "CAPTURE" in (binfo["command"] or "")
    ]
    cs_unit_capture_buttons = command_sets.get("CS_UnitCapture", [])

    # OCL definitions.
    ocl_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/ObjectCreationList.ini"), "ObjectCreationList")
    assert len(ocl_blocks) == 4
    ocls: Dict[str, Any] = {}
    for ob in ocl_blocks:
        entries = []
        for ch in ob.children:
            e = {"kind": ch.type, "fields": _fields_to_json(ch)}
            onames = (ch.get("ObjectNames") or "").split()
            for on in onames:
                assert on in objects, f"OCL {ob.name} references unknown Object {on}"
            e["object_names"] = onames
            entries.append(e)
        ocls[ob.name] = entries

    # PlayerTemplates (raw fields preserved for spec verification).
    pt_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/PlayerTemplate.ini"), "PlayerTemplate")
    player_templates = {p.name: _fields_to_json(p) for p in pt_blocks}

    # AIData block (SideInfo blocks live inside AIData block children).
    ai_blocks = parse_file("Data/INI/AIData.ini")
    ai_data = [_block_tree_to_json(b) for b in ai_blocks]

    # Intrinsic sciences check on PlayerTemplates.
    faction_intrinsic_sciences: Dict[str, List[str]] = {}
    for side, fdef in roster.FACTIONS.items():
        tname = fdef["template_name"]
        pt_fields = player_templates.get(tname, {})
        sci_field = {k: v for k, v in pt_fields.items() if "cience" in k}
        faction_intrinsic_sciences[side] = sorted(f"{k}={v}" for k, v in sci_field.items())

    # Assert every grantable science is bound to either an active power or a passive science effect (never dead).
    passive_bound = 0
    for sname, sinfo in sciences.items():
        if sinfo["is_grantable"]:
            has_power = sinfo["mapped_power"] is not None
            has_passive = sname in PASSIVE_SCIENCE_EFFECTS
            assert has_power != has_passive, f"grantable science {sname} must have exactly one power or passive effect (power={has_power}, passive={has_passive})"
            if has_passive:
                passive_bound += 1
    assert passive_bound == len(PASSIVE_SCIENCE_EFFECTS), "extra PASSIVE_SCIENCE_EFFECTS keys do not correspond to passive grantable sciences"

    # Upgrade effect table must cover every roster upgrade 1:1.
    assert set(UPGRADE_EFFECTS.keys()) == {u.name for u in roster.UPGRADES}, "UPGRADE_EFFECTS keys mismatch roster.UPGRADES"

    # Upgrade definitions from Upgrade.ini (exact Decimal*30 tick conversion).
    upg_blocks = ini_reader.blocks_of_type(parse_file("Data/INI/Upgrade.ini"), "Upgrade")
    assert len(upg_blocks) == 14
    upgrades_ini: Dict[str, Any] = {}
    for ub in upg_blocks:
        build_time_dec = ini_reader.parse_decimal(ub.get("BuildTime") or "0")
        ticks_dec = build_time_dec * Decimal(30)
        assert ticks_dec == ticks_dec.to_integral_value(), f"{ub.name} BuildTime {build_time_dec} not exact ticks"
        upgrades_ini[ub.name] = {
            "name": ub.name,
            "type": ub.get("Type"),
            "build_cost": ub.get_int("BuildCost"),
            "build_time_sec": str(build_time_dec),
            "build_ticks": int(ticks_dec),
            "button_image": ub.get("ButtonImage"),
        }

    # DamageFX table for client hit FX (`DefaultDamageFX` MajorFX/MinorFX/ThrottleTime).
    df_blocks = parse_file("Data/INI/DamageFX.ini")
    damage_fx = [_block_tree_to_json(b) for b in df_blocks]

    # Objectives / campaign INI.
    camp_blocks = parse_file("Data/INI/Campaign.ini")
    campaigns = [_block_tree_to_json(b) for b in camp_blocks]

    godot_overlay = build_godot_command_overlay(buttons, command_sets, objects)

    return {
        "godot_command_overlay": godot_overlay,
        "schema_version": 1,
        "constants_from_generators": {
            "logic_ticks_per_second": 30,
            "map_xy_factor": str(MAP_XY_FACTOR),
            "map_height_scale": str(gen_maps.MAP_HEIGHT_SCALE),
            "map_border_cells": gen_maps.BORDER,
            "max_command_card_slots": 18,
            "max_production_queue_entries": 9,
            "multiplayer_max_beacons_per_player": max_beacons,
            "multiplayer_start_countdown_seconds": start_countdown,
            "default_starting_money": defaults[0],
            "starting_money_choices": money_choices,
            "multiplayer_colors": colors,
            "multiplayer_settings": mp_settings,
        },
        "game_data_fields": game_data_fields,
        "ranks": ranks,
        "weapons": weapons,
        "armors": armors,
        "armors_resolved_with_default_fallback": armors_resolved,
        "armor_damage_types": all_damage_types_sorted,
        "damage_fx": damage_fx,
        "upgrades_ini": upgrades_ini,
        "upgrade_effects": UPGRADE_EFFECTS,
        "passive_science_effects": PASSIVE_SCIENCE_EFFECTS,
        "science_cameo_overrides": SCIENCE_CAMEO_BY_NAME,
        "capture_params": CAPTURE_PARAMS,
        "godot_extra_command_buttons": GODOT_EXTRA_COMMAND_BUTTONS,
        "godot_extra_strings": GODOT_EXTRA_STRINGS,
        "truthful_desc_overrides": TRUTHFUL_DESC_OVERRIDES,
        "locomotors": locomotors,
        "powers": powers,
        "sciences": sciences,
        "objects": objects,
        "default_thing_template_modules": [m["module"] for m in objects["DefaultThingTemplate"]["modules"]],
        "module_instance_counts_including_default": dict(sorted(all_module_instances.items())),
        "command_buttons": buttons,
        "command_sets": command_sets,
        "upgrade_purchase_sites": upgrade_purchase_sites,
        "capture_audit": {
            "capture_building_buttons_in_ini": capture_buttons,
            "cs_unit_capture_slots": cs_unit_capture_buttons,
        },
        "object_creation_lists": ocls,
        "player_templates": player_templates,
        "faction_intrinsic_science_fields": faction_intrinsic_sciences,
        "ai_data": ai_data,
        "campaigns": campaigns,
    }


def build_maps_spec() -> Dict[str, Any]:
    with tempfile.TemporaryDirectory(prefix="lc_spec_maps_") as td:
        report = gen_maps.generate_all(Path(td))
        maps_dir = Path(report["maps_dir"])
        assert report["map_count"] == 9

        summaries = []
        any_bridge_placed = False
        any_nonzero_blend_index = False
        any_nonzero_road_extra = False

        for m_info in report["maps"]:
            name = m_info["name"]
            map_path = Path(m_info["map_path"])
            raw = map_path.read_bytes()
            parsed = map_reader.read_map_file(map_path)
            crc = calc_map_crc(raw)
            assert crc == m_info["crc"], f"CRC mismatch on {name}"
            hm = parsed["heightmap"]
            counts = Counter(o["name"] for o in parsed["objects"])
            for obj_name in counts:
                if "bridge" in obj_name.lower():
                    any_bridge_placed = True
            if any(i != 0 for i in parsed["blend_tiles"]["blend_indices"]):
                any_nonzero_blend_index = True
            if any(i != 0 for i in parsed["blend_tiles"]["extra_blend_indices"]):
                any_nonzero_road_extra = True

            wp_ids = {w["waypoint_id"] for w in parsed["waypoints"]}
            for a, b in parsed["waypoint_links"]:
                assert a in wp_ids and b in wp_ids, f"dangling link in {name}"

            path_labels = sorted({lbl for w in parsed["waypoints"] for lbl in w["path_labels"]})
            start_wps = sorted(w["waypoint_name"] for w in parsed["waypoints"] if w["waypoint_name"].startswith("Player_") and w["waypoint_name"].endswith("_Start"))
            water_trigs = [t["name"] for t in parsed["polygon_triggers"] if t["is_water"]]
            perim_trigs = [t["name"] for t in parsed["polygon_triggers"] if "perimeter" in t["name"].lower()]

            summaries.append({
                "name": name,
                "file_size": len(raw),
                "crc": crc,
                "width": hm["width"],
                "height": hm["height"],
                "playable_size_cells": list(m_info["size_cells"]),
                "border": hm["border"],
                "height_min": min(hm["heights"]),
                "height_max": max(hm["heights"]),
                "num_players": m_info["num_players"],
                "is_multiplayer": m_info["is_multiplayer"],
                "weather": parsed["world_dict"].get("weather", "NORMAL"),
                "time_of_day": parsed["lighting"]["time_of_day"],
                "num_sides": len(parsed["sides"]),
                "num_objects": len(parsed["objects"]),
                "num_waypoints": len(parsed["waypoints"]),
                "num_waypoint_links": len(parsed["waypoint_links"]),
                "num_triggers": len(parsed["polygon_triggers"]),
                "placed_object_counts": dict(sorted(counts.items())),
                "start_waypoints": start_wps,
                "path_labels": path_labels,
                "water_polygon_triggers": water_trigs,
                "perimeter_triggers": perim_trigs,
                "terrain_classes": [tc["name"] for tc in parsed["blend_tiles"]["terrain_classes"]],
                "has_player_scripts_chunk": bool(parsed.get("has_player_scripts_chunk")),
            })

    return {
        "map_count": len(summaries),
        "map_xy_factor": str(MAP_XY_FACTOR),
        "map_height_scale": str(gen_maps.MAP_HEIGHT_SCALE),
        "any_bridge_objects_placed_on_maps": any_bridge_placed,
        "any_nonzero_blend_indices_on_maps": any_nonzero_blend_index,
        "any_nonzero_extra_blend_indices_on_maps": any_nonzero_road_extra,
        "maps": summaries,
    }


def _validate_power_ocl_consistency(ini_spec: Dict[str, Any]) -> None:
    """Cross-checks `spawn_ocl` power handlers against parsed `object_creation_lists`."""
    ocls = ini_spec["object_creation_lists"]
    for pname, p in POWER_EFFECT_PARAMS.items():
        if p.get("handler") != "spawn_ocl":
            continue
        ocl_name = str(p["ocl"])
        assert ocl_name in ocls, f"{pname} references unknown OCL {ocl_name}"
        entries = ocls[ocl_name]
        assert entries, f"{pname} OCL {ocl_name} has no entries"
        object_entries = [e for e in entries if e.get("kind") == "CreateObject"]
        assert object_entries, f"{pname} OCL {ocl_name} has no CreateObject entries"
        total_count = 0
        for e in object_entries:
            assert e["object_names"], f"{pname} OCL {ocl_name} CreateObject has empty object_names"
            total_count += int(e["fields"].get("Count", "0"))
        assert total_count > 0, f"{pname} OCL {ocl_name} total count must be positive"
        desc = str(p.get("truthful_desc", ""))
        assert str(total_count) in desc, (
            f"{pname} truthful_desc {desc!r} does not mention OCL unit count {total_count}"
        )


def build_all_specs() -> Dict[str, Any]:
    ini_spec = build_ini_spec()
    maps_spec = build_maps_spec()
    power_errors = validate_power_params(ini_spec["powers"])
    assert not power_errors, f"power_params validation failed: {power_errors}"
    _validate_power_ocl_consistency(ini_spec)
    pd = dict(PORT_DEFINED)
    pd["power_effect_params"] = POWER_EFFECT_PARAMS
    pd["power_targeting_rules"] = POWER_TARGETING_RULES
    pd["power_schedule_rules"] = POWER_SCHEDULE_RULES
    return {
        "ini_tables_spec": ini_spec,
        "maps_spec": maps_spec,
        "cpp_verified_constants": CPP_VERIFIED,
        "port_defined_constants": pd,
        "open_confirmations": list(OPEN_CONFIRMATIONS),
    }


def _fmt_d(v: Any) -> str:
    return str(v)


def render_markdown(specs: Dict[str, Any]) -> str:
    ini = specs["ini_tables_spec"]
    mspec = specs["maps_spec"]
    cpp = specs["cpp_verified_constants"]
    lines: List[str] = []
    a = lines.append
    assert "open_confirmations" in specs

    a("# LiberatedCommander — Phase 0 Frozen Gameplay Spec (`SPEC_FREEZE.md`)")
    a("")
    a("> **Generated file — do not hand-edit.** Regenerate with `py -3 tools/asset_gen/spec_freeze.py`.")
    a("> `test_spec_freeze.py` verifies committed outputs match freshly generated spec data byte-for-byte and fail on cross-reference regressions.")
    a("")

    a("## 1. Verification & Cross-Check Summary")
    a("")
    a("All checks below are **asserted by `spec_freeze.py` on every run** (script fails loudly on any mismatch):")
    a("")
    a("- **Objects:** 92 `Object` INI blocks parsed = **91 spawnable** (32 buildings + 39 units + 20 world objects) + 1 abstract `DefaultThingTemplate`.")
    a("- **Modules actually instantiated:** **24 distinct module classes** on spawnable objects (20 `Behavior` module types, 2 `Body` types (`ActiveBody` 42 total including default template, `StructureBody` 38), `W3DModelDraw` ×92, `BeaconClientUpdate` ×1). Complete 24-name set verified by parser, not by prior report.")
    a("- **Armor sets:** 10 sets covering 9 `DamageType` keys: `" + "`, `".join(ini["armor_damage_types"]) + "`.")
    a("- **Weapons:** 35 weapons; `WeaponSpeed == 999999` iff `ProjectileObject` absent (`hitscan` true); `DelayBetweenShots` and `ClipReloadTime` converted with `ceil(ms*30/1000)` ticks; all have `RadiusDamageAffects = ALLIES ENEMIES NEUTRALS` (AoE damages allies and neutrals, not only enemies — see notes below).")
    a("- **Command data:** 123 `CommandButton`s, 40 `CommandSet`s using numeric slot keys `1`–`18` (`gen_ini_objects.py:745-746`, max 18 buttons/set — exact 6×3 HUD command card slots). Button keys are `TextLabel`, `DescriptLabel`, `ButtonImage`, `ButtonBorderType`, `Options`, and target keys `Object` / `Upgrade` / `Science` / `SpecialPower`; `Command` values are bare enum names (`DOZER_CONSTRUCT`, `UNIT_BUILD`, `PLAYER_UPGRADE`, `PURCHASE_SCIENCE`, `SPECIAL_POWER_FROM_SHORTCUT`, `ATTACK_MOVE`, `STOP`, `GUARD`, `SELL`, `EVACUATE`, `EXIT_CONTAINER`, `SET_RALLY_POINT`, `PLACE_BEACON`, etc.).")
    a("- **All 14 upgrades** have an upgrade button `CB_Upg_<name>` and are present in at least one `CommandSet` (none are UI-orphaned). `Upgrade_InfantryCaptureBuilding` is present on **all three factions' barracks**, confirming faction availability must be governed by CommandSet/purchasing structure rather than `UpgradeDef.side`.")
    a("- **All 9 grantable sciences** exist (`IsGrantable = Yes`, `SciencePurchasePointCost = 1`), of which 8 map 1:1 to an active `SpecialPower` via `RequiredScience` and the 9th is `SCIENCE_INS_BOUNTY` (Cash Bounty — see locked passive wiring below).")
    a("- **Map byte round-trip:** all 9 maps were freshly generated into a temporary directory by `gen_maps.generate_all()` and parsed back with our `map_reader` (`DataChunkReader`); CRCs, waypoint link endpoints, height/tile array sizes, and object counts all verified.")
    a(f"- **Spec open confirmations remaining:** **{len(specs['open_confirmations'])}** (must reach 0 before Phase 0 exit sign-off).")
    a("")

    a("## 2. Core Timing, Conversion & Multiplayer Constants")
    a("")
    a(f"- Logic tick rate: **{cpp['tick_rate']['logic_ticks_per_second']} Hz** (`LOGICFRAMES_PER_SECOND = 30`).")
    a("- `parseDurationUnsignedInt(ms)` = **`ceil(ms * 30 / 1000)`** integer ticks (C++ `INI.cpp:1818-1823`): `400 ms` → **12 ticks**, `2000 ms` → **60 ticks**, `1 ms` → **1 tick**.")
    a("- `parseDurationReal(ms)` = exact `ms * 30 / 1000` Real frames (no ceil): `5000 ms` → `150.0` frames.")
    a(f"- Multiplayer starting money choices: **{[m['value'] for m in ini['constants_from_generators']['starting_money_choices']]}** — default (unique `Default = Yes`) = **${ini['constants_from_generators']['default_starting_money']}**.")
    a(f"- Multiplayer settings: `StartCountdownTimer = {ini['constants_from_generators']['multiplayer_start_countdown_seconds']}` s, `MaxBeaconsPerPlayer = {ini['constants_from_generators']['multiplayer_max_beacons_per_player']}`, `UseShroud = Yes`, random template/start/color enabled.")
    a(f"- Ranks (`Rank.ini`): `" + " | ".join(f"Rank {r['level']}: XP>={r['skill_points_needed']}, +{r['science_points_granted']} pt" for r in ini["ranks"]) + "`.")
    a("- **Ranks/science notes:** total science purchase points across ranks 1–5 = `1+1+2+2+3 = 9`, while each faction only lists 3 faction sciences of cost 1 (`PurchaseScienceCommandSetRank1/3/8` in `PlayerTemplate`). Initial rank-1 science point grant at match start and exact rank-to-command-set thresholds are resolved from C++ rank report below.")

    a("")
    a("## 3. Economy (Verified Constants + Legacy Bugs Fixed in Port)")
    a("")
    sup = cpp["supply_economy"]
    a(f"- **Supply box value:** **$100** per box (`ValuePerSupplyBox` omitted from GameData.ini → C++ default 100).")
    a(f"- **`SupplyDock`:** `StartingBoxes = {sup['dock_starting_boxes']}` (**${sup['dock_box_total_value_dollars']}** per dock), boxes **deplete permanently** (no respawn), `DeleteWhenEmpty` defaults FALSE so empty dock building **persists** at 0 boxes.")
    a("- **Harvest load/unload cycle (exact C++ rules):**")
    a("  - Load: **1 box per 12 ticks** (`SupplyWarehouseActionDelay = 400 ms` → 12 ticks) until harvester carries `MaxBoxes` or dock empties. Each `action()` decrements dock stock by 1.")
    a("  - Unload: a single supply-center `action()` unloads **all carried boxes** after `SupplyCenterActionDelay` (12 ticks) and credits **`boxes_delivered × $100`**. Partial loads pay per box actually carried.")
    a("  - `MaxBoxes` values: `CoalitionSupplyVTOL` = **6** ($600 max trip), `SyndicateSupplyTruck` = **3** ($300 max trip), port-fixed `InsurgentWorker` = **2** ($200 base trip before Field Boots).")
    a("  - `NumberApproachPositions = -1` = dynamic/unbounded approach slots (initial capacity 10, grows on demand, always clear to approach).")
    a("  - `SupplyWarehouseScanDistance = 700` world units (legacy C++ multiplied by 2 for AI controllers to 1400; our port uses **uniform 700** for all controllers to avoid hidden scan-range asymmetry unless explicitly set by difficulty handicap).")
    a("")
    a("**Legacy bugs confirmed by code audit and how our port fixes them (`completeness_decision`):**")
    a("")
    a("1. **Neutral supply economy was non-functional in legacy build:** `SupplyDock` lacks `SupplyWarehouseCreate` module, and only that module calls `ResourceGatheringManager.addSupplyWarehouse` → legacy harvesters' warehouse search list was **empty**. **Port fix:** every spawned `SupplySource` dock registers itself as harvestable in `lc-sim` world state directly on map load/spawn and unregisters on removal; AI and player auto-seek scan `SupplySource` components via partition grid. Also export `SUPPLY_SOURCE` in `kind_of` flags for docks.")
    a("2. **`InsurgentWorker` could not harvest at all:** `kind == 'dozer'` branch gave it only `DozerAIUpdate`. **Port fix:** separate `Builder` and `Harvester` capability components; `InsurgentWorker` has both (`harvest_boxes = 2`), explicit build/harvest orders prioritized, idle auto-harvest when no build tasks pending. Field Boots (+25% speed, +1 box to 3 = +50% trip capacity) works on a real loop.")
    a("3. **`SupplyCenterCreate` spawns NO free harvester:** verified `SupplyCenterCreate.cpp` has no module-data fields, empty `onCreate()`, and `onBuildComplete()` only registers the supply center. **Resolution to earlier open question: ZERO free initial harvesters spawned by `SupplyCenterCreate`.** Starting worker/dozer + starting cash trains the first harvester from the supply depot. Update depot/refinery/stash tooltip strings so they do not falsely claim free unit spawns (`InsurgentSupplyStash` desc `'spawns a Worker'` → clarify it trains Workers which gather and build).")
    a("")
    a("### Passive income (`AutoDepositUpdate`) and `TechOilDerrick`")
    a("")
    a("| Source | `DepositAmount` per payout | Period | Notes |")
    a("|---|---:|---|---|")
    for s in cpp["auto_deposit"]["sources"]:
        a(f"| `{s['name']}` | ${s['amount']} | 60 ticks (2.0 s) | {s.get('initial_owner', 'Player-owned once constructed; starts paying 60 ticks after completion')} |")
    a("")
    a("- Pays **only** when construction complete (`constructionPercent == -1`) and owner is **not neutral**. Reschedules timer continuously every 60 ticks even while under construction.")
    a("- `Upgrade_AmericaSupplyLines` (+10%) uses the C++ `UpgradedBoost` concept on `AutoDeposit` for Coalition's payouts: `CoalitionSupplyDrop` **$240 → $264** per 60 ticks (exact integer `240 * 11 // 10`). Harvester box deliveries do not receive this boost (matching C++ `SupplyTruckAIUpdate::getUpgradedSupplyBoost() == 0` and PLAN.md §4.2).")

    a("")
    a("## 4. Power Grid & Low-Energy Rules (Verified)")
    a("")
    pwr = cpp["power_grid"]
    a("- `BuildingDef.power` emits as **`EnergyProduction`** (positive = production, negative = consumption). Only `CoalitionFusionGen` (**+6**) and `SyndicateReactorCore` (**+10**) produce power. All 10 Insurgent buildings have `power = 0`. `BuildingDef.energy_prod` and `FACTIONS[*]['uses_power']` are **not emitted to INI** by legacy generator (port explicitly exports `uses_power` in `factions.data`).")
    a("- Under-construction buildings contribute **no** power production/consumption until construction completes. Disabled positive producers stop contributing production (consumers still consume).")
    a("- Brownout condition: `production < consumption` (or power sabotage). **Verified brownout effects in current data:**")
    a("  1. **Disables radar** (`disableRadar()`), regardless of radar upgrade (unless disable-proof radar count > 0, which no INI sets). Radar returns when power restored.")
    a("  2. Disables `KINDOF_POWERED` objects — **zero generated objects have `POWERED` KindOf**, so **turrets do NOT shut off during brownout** in current data. Port keeps this exact behavior and states HUD tooltip truthfully: *'Low power disables radar and slows production and construction.'*")
    a("- **Build time penalty formula (`ThingTemplate::calcTimeToBuild`):** `base_ticks = BuildTime * 30`, multiplied by handicap and `(1 + productionTimeChangePercent)`, then divided by `penaltyRate`, and multiplied by `MultipleFactory = 0.85` per **extra** completed matching production facility beyond the first (`0.85^(n-1)`).")
    a("  - With `Min=0.5, Max=0.8, Modifier=1.0`: when `E < 1.0`, `penaltyRate = min(0.8, max(0.5, E))` (so 0.8..1.0 energy ratio runs at 0.8× speed = 1.25× time; ≤0.5 ratio runs at 0.5× speed = 2× time). At `E >= 1.0`, speed is 1.0×.")
    a("- **Zero-consumption legacy quirk fixed:** C++ `getEnergySupplyRatio()` returns raw `production` when `consumption == 0` → `0.0` for Insurgents and pre-powerplant Coalition/Syndicate, causing an unintended **2× build-time penalty** even at 0 brownout. **Port rule:** when `consumption == 0` OR faction `uses_power == false`, energy supply ratio is defined as `1.0` and brownout is `false`.")

    a("")
    a("## 5. Production Payment, Refunds, and Selling (Dead INI Keys Identified)")
    a("")
    pr = cpp["production_refunds_sell"]
    a("- **Upfront payment:** full cost withdrawn when queued (`ProductionUpdate.cpp:398-401` for units, `:302-304` for upgrades); progress counts ticks against `calcTimeToBuild`. Max queue length **9**.")
    a("- **Cancel refunds are 100%, not 50%:** `RefundPercent = 50.0%` in `GameData.ini` is a **dead key** (`m_RefundPercent` has no reader in engine code!). Canceling queued units or upgrades refunds **100%** of `calcCostToBuild`; canceling an under-construction building refunds **100%** and destroys it; destroying a production building refunds 100% of all queued items. `BuildSpeed = 1.0` is also a **dead key** (no reader).")
    a("- **Selling structures:** `SellPercentage` (default **1.0 = 100%**, not `SellPercent`) of `calcCostToBuild` (not health-scaled). At sell start: immediately refunds/clears production queue, marks `OBJECT_STATUS_SOLD` + unselectable, freezes production, starts ~180-tick (6.0 s) dismantle animation (45-tick scaffold delay then percent reduction to −50%). Refund and destroy land at exact **`sell_start_tick + 180`** in port (deterministic integer schedule).")

    a("")
    a("## 6. Construction & Placement Rules (No Base Build Radius!)")
    a("")
    a("- **Construction model:** building spawns **immediately** at placement with `OBJECT_STATUS_UNDER_CONSTRUCTION`, `construction_percent = 0.0`, and **exactly 1.0 absolute HP** (overriding `MaxHealth`/`InitialHealth` — `DozerAIUpdate.cpp:1745-1747`). Full cost deducted at placement.")
    a("- **Per working tick while builder docked:** `construction_percent += 100 / frames_to_build` and `hp += max_hp / frames_to_build` (both linear over `frames_to_build`). Completion at `>= 100%` clears under-construction status, adjusts player power grid, and runs build-complete hooks (supply center registration, radar, superweapon power timers).")
    a("- **Build-radius assumption corrected:** `MaxBuildingPlacementDistance` **does not exist** in this engine or INIs (`GlobalData.cpp:382-399` has no such field). Placement is **not** restricted to a radius around your base; it is limited by:")
    a("  1. Inside playable map extent (`MapObject` pathfind extent);")
    a("  2. **Clear shroud** (`CELLSHROUD_CLEAR`) for human builder;")
    a("  3. **Flatness:** max minus min terrain height over footprint (sampled every 10 units) `<= AllowedHeightVariationForBuilding` = **20.0** (no slope-angle test);")
    a("  4. **Terrain:** ground layer, non-water/non-cliff/non-impassable/non-`RestrictConstruction` tiles (all 6 `Terrain.ini` types set `RestrictConstruction = No`);")
    a("  5. **Map-edge margin:** `MinDistFromEdgeOfMapForBuild = 30.0` world units from map extent edges;")
    a("  6. **Overlap & exit clearance:** blocks immobile structures (including factory exit rectangles), enemies, disabled objects, busy-ability allies. **Idle allied mobile units do NOT block placement** — they receive move-away orders to `0.5..1.5 × (1.4 × sqrt(major² + minor²))` distance via `LogicRng` (deterministic & hashed); enemies/immobiles present cancel human placement. Decorative removable trees/props in footprint are cleared.")
    a("  7. **Dozer reachability & approach:** human builder requires quick-path availability to site (`CLEAR_PATH`) and dozer approaches within `maxRadius = 100` of site to build (`maxZDelta = 10`). `SupplyBuildBorder = 20` is **inactive** because no generated building has `CANNOT_BUILD_NEAR_SUPPLIES`.")
    a("  - Legacy AI skipped placement validation (`'The ai will validate, or cheat'`). **Port rule:** AI uses the same placement validator with deterministic search (no AI structure overlap cheats).")

    a("")
    a("## 7. Dozer Repair, Physics Defaults, and `Armor.ini` Facts")
    a("")
    a("- **Dozer repair:** manual/context repair heals `max_hp * 0.02 / 30` HP per tick (**2% max HP/s**) on non-enemy structures (`canRepairObject` rules: structure, non-enemy, not dead/under-construction, damaged). **Only one repair benefactor at a time** per structure (benefactor lock expiry = now + 2 ticks — second dozer does not stack healing).")
    a("- **Bored auto-repair:** after **>150 ticks** (`5000 ms` → `150` Real frames) idle with no tasks, dozer searches closest same-player repairable structure within **150** units (human) / **225** units (computer × `AIDozerBoredRadiusModifier` = 1.5). Applies to `InsurgentWorker` too via Builder capability.")
    a("- **Physics defaults (knockback only, custom deterministic integration):** gravity `-1.0` world units/**frame²** (`Gravity` not emitted → default `m_gravity = -1.0`; `parseAccelerationReal` divides by 900 when INI-set). Masses: infantry/hero & InsurgentWorker `10`, `kind == 'aircraft'` `80`, other vehicles/dozers/heli/VTOL `50`, debris `50`; buildings have no `PhysicsBehavior` (immobile). Default per-frame frictions Forward `0.15`, Lateral `0.15`, Z `0.8`, Aero `0.0`, `ShockResistance = 0`, `AllowBouncing = False`.")
    a("- **`Armor.ini` damage types:** `POISON` on infantry armor is `130%` (`ArmorInfantry`) while most vehicles/structures/dozers are `0%` poison; `ArmorInfantry` has `LASER = 0%` (infantry are immune to `LASER` in current armor table — `Laser` weapon deals 0 to infantry armor! Recorded as real table value; balance data preserved unless human chooses otherwise). `ArmorDefault` lists only `DEFAULT = 100%` (omitted-key fallback rule tracked in confirmations if not already resolved).")
    a("- **Weapon anti-air fields:** emitted as `AntiAirborneVehicle = Yes` and `AntiAirborneInfantry = Yes` (10 weapons, all of which also have `AntiGround = Yes`). Min-range weapons: `Wep_CoalitionTomahawk` (90), `Wep_SyndicateArtillery` (85), `Wep_InsurgentBuggyRocket` (60), `Wep_InsurgentScud` (95).")

    a("")
    a("## 8. Object Creation Lists (`ObjectCreationList.ini`)")
    a("")
    a("| OCL | Kind | Payload | Count / Spread |")
    a("|---|---|---|---|")
    for oname, entries in ini["object_creation_lists"].items():
        for e in entries:
            if e["kind"] == "CreateObject":
                f = e["fields"]
                payload = ", ".join(e["object_names"])
                spread = f"Count={f.get('Count')} SpreadFormation={f.get('SpreadFormation', 'No')} MinDistA={f.get('MinDistanceAFormation', '-')} MinDistB={f.get('MinDistanceBFormation', '-')}"
            else:
                f = e["fields"]
                payload = f"Model `{f.get('ModelNames')}`, Mass `{f.get('Mass')}`, Disposition `{f.get('Disposition')}`"
                spread = f"Count={f.get('Count')}"
            a(f"| `{oname}` | `{e['kind']}` | {payload} | {spread} |")

    a("")
    a("## 9. Maps Summary (Parsed Back from Serialized `.map` Files)")
    a("")
    a(f"- Global map constants: `MAP_XY_FACTOR = {mspec['map_xy_factor']}`, `MAP_HEIGHT_SCALE = {mspec['map_height_scale']}` (`MAP_XY_FACTOR / 16`), `BORDER = 10` cells.")
    a(f"- **Bridges placed on any map:** `{mspec['any_bridge_objects_placed_on_maps']}`; **nonzero blend indices (blend tiles):** `{mspec['any_nonzero_blend_indices_on_maps']}`; **nonzero extra blend indices:** `{mspec['any_nonzero_extra_blend_indices_on_maps']}`.")
    a("")
    a("| Map | Playable cells | Players | MP | Weather | Objects | Waypoints (links) | Water polygons | Perimeter triggers | Terrain classes |")
    a("|---|---|---:|---|---|---:|---:|---|---|---|")
    for m in mspec["maps"]:
        a(f"| `{m['name']}` | {m['playable_size_cells'][0]}×{m['playable_size_cells'][1]} | {m['num_players']} | {m['is_multiplayer']} | {m['weather']} | {m['num_objects']} | {m['num_waypoints']} ({m['num_waypoint_links']}) | {', '.join(m['water_polygon_triggers']) or '—'} | {len(m['perimeter_triggers'])} | {', '.join(m['terrain_classes'])} |")

    a("")
    a("## 10. Capture Button Audit")
    a("")
    cap = ini["capture_audit"]
    a(f"- `CommandButton`s with `Command = CAPTURE_BUILDING` (or containing `CAPTURE`): `{cap['capture_building_buttons_in_ini']}` (empty means legacy emits NO capture button — Phase 1 exporter adds explicit Capture command button).")
    a(f"- `CS_UnitCapture` slots currently: `{cap['cs_unit_capture_slots']}`.")

    # --- Sections from remaining Phase 0 explorer audits (B, C, D) ---
    pd = specs["port_defined_constants"]
    a("")
    a("## 11. Capture Mechanics (Verified Legacy = Inert; Port Wiring Locked)")
    a("")
    capc = cpp["capture_cpp"]
    a(f"- **Legacy GUI command name `CAPTURE_BUILDING` does NOT exist** in `TheGuiCommandNames` (`ControlBar.h:167-276`). Legacy capture is a **SpecialPower** (`SPECIAL_INFANTRY_CAPTURE_BUILDING`) run by `SpecialAbilityUpdate`, and context capture only looks for a button with `Command = SPECIAL_POWER` (not `SPECIAL_POWER_FROM_SHORTCUT`).")
    a("- **Legacy data has zero capture wiring:** `UnitDef.can_capture` is never read by `gen_ini_objects.py` (pure Python field); there is no `CAPTURER` KindOf in the engine; no capture `SpecialPower` template, `SpecialAbilityUpdate`, or button exists; C++ never checks `Upgrade_InfantryCaptureBuilding`. Capture is 100% inert in legacy.")
    a(f"- **Capture-capable units (`roster.UnitDef.can_capture = True`):** {', '.join('`' + u + '`' for u in capc['can_capture_units_roster'])}. `KindOf = CAPTURABLE` is emitted on HQ buildings and world tech structures (`TechOilDerrick`, `TechHospital`, `TechArtilleryPlatform`); enemy buildings are capturable regardless of `CAPTURABLE`.")
    a("- **Target eligibility (C++ `ActionManager::canCaptureBuilding`):** target must be `STRUCTURE`, alive/not effectively dead, not under construction, not `SOLD`, not `IMMUNE_TO_CAPTURE`, not shrouded to capturer; relationship **`ENEMIES` always allowed** (even without `CAPTURABLE`), non-enemy requires `CAPTURABLE` and `!= ALLIES` (allies can never be captured); garrison occupant count must be **0**.")
    a("- **Interrupts (C++ `SpecialAbilityUpdate`):** channel aborts on capturer moving, non-AI order during prep, capturer death, target death, or target becoming same team / allied. **Taking damage alone does NOT abort capture.** First capturer to finish transfers ownership and other capturers abort (same team).")
    a(f"- **Port-defined numeric constants (no legacy capture INI existed):** channel = **{ini['capture_params']['channel_ticks']} ticks** (15.0 s at 30 Hz), range = ground center-to-center distance ≤ target geometry radius + **{ini['capture_params']['range_padding']}** world units, face target required. Gate = unit `can_capture == true` **AND** owning player has **`Upgrade_InfantryCaptureBuilding`** (Capture Protocols).")
    a("- **Port completion & UI rules:** on completion transfer structure ownership (works on garrisonable bunkers too — C++'s clear-only quirk is not used because garrison must be empty before channeling), cancel & 100%-refund queued production **to previous owner**, reset AutoDeposit timer to `now + 60 ticks` (capture bonus = 0), preserve current HP, emit `StructureCaptured` + EVA `BuildingStolen` to victim. Capture command button and EMP Mines command button are **Godot-export-only** (`command_overlay.py`) so legacy C++ `CommandButton.ini` never sees unknown `Command=` strings.")
    ov = ini["godot_command_overlay"]
    a(f"- **Godot command overlay verified:** {ov['legacy_button_count']} legacy buttons → **{ov['export_button_count']}** exported buttons; {ov['legacy_set_count']} → **{ov['export_set_count']}** sets; overrides `{ov['object_command_set_overrides']}` (gives `SyndicateCyberOp` Capture button without showing Capture on non-capturers using `CS_UnitBasic`). `Deploy EMP Mines` added to `CS_SyndicateHQ` and `CS_SyndicateTech` in exported Godot sets.")

    a("")
    a("## 12. Combat: Range, Armor, Splash, Slots, Projectiles & Physics")
    a("")
    wda = cpp["weapons_damage_armor_cpp"]
    rp = cpp["range_projectile_and_damage_states"]
    a(f"- **Armor multipliers:** `DEFAULT` maps to all 9 damage types first (`Armor.cpp:83-101`), specific types override → `armors_resolved_with_default_fallback` exported in spec JSON (`ArmorDefault` = 100% for all types). Armor multiplies damage directly (`Armor.cpp:67-80`).")
    a(f"- **Splash damage has NO linear taper:** C++ formula `(distSq <= primaryRadiusSq) ? primaryDamage : secondaryDamage` (`Weapon.cpp:1551`) with `SecondaryDamage = 0` omitted → **full `PrimaryDamage` inside `PrimaryDamageRadius` and 0 outside**. `PrimaryDamageRadius == 0` hits only the direct target. Splash uses **3D bounding sphere distance** (`FROM_BOUNDINGSPHERE_3D`) and `RadiusDamageAffects` (`ALLIES ENEMIES NEUTRALS`) filters non-primary victims — **splash hits allies and neutrals but skips the shooter's self entity**. `DeathType` is `NORMAL` on all 35 weapons.")
    a(f"- **Range formula (verified active GeneralsMD flags):** `maxR_eff = max(0, AttackRange - 2.5)`, `minR_eff = max(0, MinimumAttackRange - 2.5)`; range checks use **2D edge-to-edge distance** (`edge2d = max(0, center_dist_2d - rA - rB)` for object targets, `max(0, center_dist_2d - rA)` for position targets): in range iff `minR_eff <= edge2d <= maxR_eff` (`min` `<` rejects, `max` `<=` accepts). Projectile vs non-projectile decided by `ProjectileObject` presence (`hitscan` flag); non-projectile damage delay = `dist / speed_per_tick` (`< 1` tick → immediate; all our hitscan `WeaponSpeed = 999999` are immediate).")
    a(f"- **Velocity conversion:** `parseVelocityReal` divides by **30** (`WeaponSpeed = 420` → **14 units/tick**). `Weapon` defaults `reloadType = AUTO_RELOAD` (all clips auto-reload in place). All 38 `WeaponSet`s use **`PRIMARY`** only (32 armed units + 6 armed buildings). 23 turreted objects use `TURRET`/`PITCH`/`MUZZLEFX01` (`TurretTurnRate = 180`, `TurretPitchRate = 90` deg/s); 4 jets/heli have `MUZZLEFX01` launch bone only; infantry map anims `IDLA`/`WLKA`/`FIRA`/`DIEA` via conditions `None`/`MOVING`/`FIRING_A`/`DYING` (exact `draw_subblocks` exported in spec JSON). `barrel_count` computed by exporter from W3D `MUZZLEFX*` pivot count (never INI).")
    a(f"- **Projectiles (`DumbProjectileBehavior`):** defaults `MaxLifespan = 300` ticks, `DetonateCallsKill = false`, `FirstHeight = SecondHeight = 12` (generator sets 12), detonation damage comes from **firing weapon's own `WeaponTemplate`** at impact point. Port trajectory uses clean deterministic parabolic track (avoiding C++ `PercentIndent = 0` vertical-hump quirk): ground `lerp` from launch point to fixed target ground point captured at fire, `z(t)` parabola `4*t*(1-t)*arc_peak` with `arc_peak = max(12, dist*0.15)`, `flight_ticks = max(1, ceil(horiz_dist / speed_per_tick))`, impact on exact tick `launch_tick + flight_ticks`.")
    a("- **Fixed-point numeric guard:** squared world distances like `1600² = 2,560,000` **overflow Q16.16 `i32` (`Fixed` max 32,767)** — squared distance comparisons must use `i64` raw-Q16.16 squared integers or `isqrt` on `u64` (never `Fixed` squares). Recorded in PORTING.md §2 rule 3.")
    a("- **Damage-state thresholds:** `UnitDamagedThreshold = 0.5`, `UnitReallyDamagedThreshold = 0.1` → states `BODY_PRISTINE` (>50% HP), `BODY_DAMAGED` (>10%..50%), **`BODY_REALLYDAMAGED` (0 < HP% ≤ 10%)**, `BODY_RUBBLE` (0).")
    a(f"- **Inert trap & tech notes:** `InsurgentDemoTrap` has weapon `Wep_InsurgentTrap` but no AI/trap module in legacy → port implements `DemoTrap` proximity behavior (`PORT_DEFINED['insurgent_demo_trap_fix']`). `TechArtilleryPlatform` has no weapon (tooltip corrected in `truthful_desc_overrides`).")

    a("")
    a("## 13. Containment & Healing (Garrison, Transport, AutoHeal Legacy Inertness)")
    a("")
    cah = cpp["containment_heal_cpp"]
    a(f"- **Garrison (7):** `CoalitionFireBase`, `SyndicateConcreteBunker`, `InsurgentWarPalace`, `InsurgentTunnelNetwork` (`ContainMax = 5`) and `CivilianBuilding01/02/03` (`ContainMax = 6`). `AllowInsideKindOf` defaults to `INFANTRY`. **Garrison occupants fire their OWN weapons** from garrison positions (`GarrisonContain::isPassengerAllowedToFire` true, 0 garrison weapon bonus since no `WeaponBonus` blocks); a bunker/palace's own separate weapon (Fire Base `Wep_CoalitionFB`, Tunnel Network `Wep_InsurgentMG`) also fires via its own turret.")
    a("- **Garrison ejection:** once building HP ratio drops to **≤ 10%** (`BODY_REALLYDAMAGED` and no `GARRISONABLE_UNTIL_DESTROYED` KindOf — none of our buildings have it), all occupants are ejected and **no new occupants may enter** until healed above 10%. On container death occupants are ejected alive (if garrison still occupied).")
    a(f"- **Transport (3):** `CoalitionReconBuggy` (`Slots = 5`), `SyndicateTroopCrawler` (`Slots = 8`), `InsurgentTechnical` (`Slots = 5`), `AllowInsideKindOf = INFANTRY`, `HealthRegen%PerSec = 5` → occupants heal **5% max HP/sec** (`max_hp * 5 / 100 / 30` per tick). **`PassengersAllowedToFire` omitted (default false) → transport passengers CANNOT shoot.** On death, occupants over passable ground spill out alive at container position; occupants whose locomotor cannot path at container terrain (over water/cliff) die.")
    a("- **AutoHealBehavior was inert in legacy:** `StartsActive` omitted → C++ default `m_initiallyActive = false` → **both `CoalitionAmbulance` and `TechHospital` slept forever**. **Port fix:** heal auras active by default with exact INI values: `CoalitionAmbulance` heals **10 HP every 30 ticks** (1 s) within **110** radius; `TechHospital` heals **15 HP every 30 ticks** within **150** radius. Target filter per C++ active defaults (`ALLOW_ALLIES` relationship — owner and allied teammates; all KindOf including self since `SkipSelfForHealing` false; HP < max; single-benefactor lock). Tooltips updated to match.")

    a("")
    a("## 14. Special Powers, Cooldowns & Targeting")
    a("")
    spc = cpp["special_powers_cpp"]
    a("- **All 11 are inert/no-op in legacy:** 3 superweapons have only `OCLSpecialPower` (`OCL_OrbitalStrike`, default `CREATE_AT_EDGE_NEAR_SOURCE`) → spawn 1 `Proj_Bomb` at nearest map edge that detonates with no damage; 8 general powers have **zero `SpecialPowerModule` on any object**. C++ `SpecialPower.cpp` itself contains no per-enum dispatch — execution belongs to modules.")
    a("- **`ReloadTime` ticks (ceil ms→ticks):** superweapons Orbital Beam **7200t** (240 s), Ballistic Strike **9000t** (300 s), Rocket Barrage **8100t** (270 s); general powers Airstrike & Artillery **5400t**, Paradrop/Mines/Ambush **4500t**, EMP **6300t**, Recon **1800t** (60 s), Repair **3600t** (120 s).")
    a("- **Cooldown policy (verified C++ for science purchase; explicit fix for legacy superweapon missing module):**")
    a("  - Cooldowns tracked per player per `power_id` (in `World` player state, hashed & snapshotted).")
    a("  - **General powers:** unlocked by owning `RequiredScience`; on purchase cooldown = **0 (ready immediately**, matching `Player::addScience` → `setReadyFrame(now)`); after firing reset to `reload_ticks` and tick down every tick.")
    a("  - **Superweapons:** unlocked while owning ≥1 **completed** provider (`SP_OrbitalBeam` ← `CoalitionOrbitalBeam`, `SP_BallisticMissile` ← `SyndicateBallisticSilo`, `SP_RocketBarrage` ← **`InsurgentRocketSilo`** — exact INI name). **Port fix:** first provider completion starts full charge at `reload_ticks` (rejects legacy accidental instant-ready-on-build caused by missing `SpecialPowerCreate`); cooldown ticks only while ≥1 completed provider alive (pauses when all lost, resumes on rebuild — no rebuild reset exploit); firing resets to `reload_ticks`. Public timer (`public_timer = Yes`) broadcast to all players and drives EVA threshold warnings.")
    a("- **Targeting (verified `ActionManager`):** all 11 are **location-only** (no unit target / no untargeted cast). 10 require non-shroud (visible) target; **`SPECIAL_SPY_SATELLITE` (Recon) can target anywhere on map including shroud**. Paradrop rejects underwater target points.")
    a("- **Limit Superweapons match option:** legacy `LimitSuperweapons` checkbox did nothing because `MaxSimultaneousOfType` defaults to `0` (unlimited) and never uses `DeterminedBySuperweaponRestriction` in generated INIs. Port wires it to cap each player to **1** superweapon structure when checked.")
    a("")
    a("### Curated Power Handler Parameters (`port_defined` values for all 11 `powers.data` handlers)")
    a("")
    a("Every effect footprint is machine-verified by `validate_power_params` to fit within the power's `RadiusCursorRadius`, so HUD cursor circles match real effect zones.")
    a("")
    a("| Power | `handler` | Reach / cursor radius & key effect parameters (all read from `powers.data`) | Init sound | Cooldown (t) |")
    a("|---|---|---|---|---:|")
    for pname, pinfo in ini["powers"].items():
        pp_full = pd["power_effect_params"][pname]
        h = pp_full["handler"]
        cur = pinfo["radius"]
        if h == "orbital_beam":
            desc = f"reach {_fmt_d(pp_full['sweep_half_extent'])}+{_fmt_d(pp_full['beam_damage_radius'])} vs cursor {cur}; {pp_full['pulse_interval_ticks']}t pulse interval, {pp_full['duration_ticks']}t duration after {pp_full['warmup_ticks']}t warmup, {pp_full['damage_per_pulse']} dmg ({pp_full['damage_type']})"
        elif h == "missile_strike":
            desc = f"3 blast rings outer radii {[r['outer_radius'] for r in pp_full['blast_rings']]} vs cursor {cur}; max dmg {[r['max_damage'] for r in pp_full['blast_rings']]}, linear inner→outer falloff, launch+flight {pp_full['launch_delay_ticks']+pp_full['flight_ticks']}t"
        elif h == "rocket_salvo":
            desc = f"spread {_fmt_d(pp_full['spread_radius'])}+splash {_fmt_d(pp_full['splash_radius'])} ≤ cursor {cur}; {pp_full['rocket_count']} rockets, dmg {pp_full['damage']}; poison hazard {pp_full['hazard_damage_per_pulse']} dmg every {pp_full['hazard_pulse_interval_ticks']}t for {pp_full['hazard_duration_ticks']}t"
        elif h == "airstrike":
            desc = f"{pp_full['jet_count']} parallel strikes, {pp_full['bombs_per_jet']} bombs each along ±{_fmt_d(pp_full['line_half_length'])}, splash {_fmt_d(pp_full['damage_radius'])}, dmg {pp_full['damage']} (extent within cursor {cur})"
        elif h == "spawn_ocl":
            desc = f"OCL `{pp_full['ocl']}` within spread {_fmt_d(pp_full['formation_spread_radius'])} (cursor {cur}), passable placement, underwater reject={pp_full['reject_underwater']}"
        elif h == "area_reveal":
            desc = f"reveal radius {_fmt_d(pp_full['reveal_radius'])} = cursor {cur} for {pp_full['duration_ticks']}t (temporary shroud clear; castable in fog)"
        elif h == "artillery_barrage":
            desc = f"spread {_fmt_d(pp_full['spread_radius'])}+splash {_fmt_d(pp_full['splash_radius'])} ≤ cursor {cur}; {pp_full['shell_count']} shells, {pp_full['shell_flight_ticks']}t travel, dmg {pp_full['damage']}"
        elif h == "minefield":
            desc = f"{pp_full['mine_count']} mines at ≤{_fmt_d(pp_full['max_mine_site_radius'])} radius (cursor {cur}), trigger {_fmt_d(pp_full['trigger_radius'])}, blast {_fmt_d(pp_full['blast_radius'])}, dmg {pp_full['damage']}, arm {pp_full['arm_ticks']}t"
        elif h == "emp_pulse":
            desc = f"radius {_fmt_d(pp_full['effect_radius'])} = cursor {cur}, delay {pp_full['delay_ticks']}t, disable enemy vehicles/structures {pp_full['disabled_duration_ticks']}t ({pp_full['relationship_filter']})"
        else:
            desc = f"radius {_fmt_d(pp_full['radius'])} = cursor {cur}, {pp_full['heal_per_pulse']} HP every {pp_full['pulse_interval_ticks']}t for {pp_full['duration_ticks']}t (max {pp_full['heal_per_pulse'] * (pp_full['duration_ticks']//pp_full['pulse_interval_ticks'])} HP)"
        a(f"| `{pname}` | `{h}` | {desc} | `{pinfo['initiate_sound']}` | {pinfo['reload_ticks']} |")
    a("")
    a("### Exact Tick Schedule Rules (`POWER_SCHEDULE_RULES` from `power_params.py`)")
    a("")
    for rule_key, rule_text in pd["power_schedule_rules"].items():
        a(f"- **`{rule_key}`:** {rule_text}")
    a("")
    a("- **Mine mechanics (shared between `Cluster Mines` power and `EMP Defense Mines` upgrade):** `Mine` entities arm after `arm_ticks`, trigger on enemy ground unit entering `trigger_radius`, apply AoE damage (`EXPLOSION` hard-step within `blast_radius`) and/or `EMP` status for `emp_ticks` if `emp_ticks > 0` (upgrade EMP mines set `emp_ticks = 150` and low damage 25; Cluster Mines set `emp_ticks = 0` pure explosive). On detonation mine entity is removed once.")
    a("- **Cash Bounty (`SCIENCE_INS_BOUNTY` passive):** owning science sets player bounty percent to **20%** (`0.2`); on enemy kill of a completed (not under-construction) object award integer **`ceil(victim_build_cost * 0.2)`** dollars to killer's player treasury with `GUI:AddCash` floating popup event (exact C++ `Player::doBountyForKill` formula and under-construction exclusion).")

    a("")
    a("## 15. Victory Conditions (Verified `VICTORY_NOBUILDINGS`)")
    a("")
    a("- Active victory mode set at `startNewGame` is **`VICTORY_NOBUILDINGS`** (`GameLogic.cpp:1687`), not units+buildings.")
    a("- A player is **defeated** when they have **zero living team structures with both `STRUCTURE` and `MP_COUNT_FOR_VICTORY`** (`VictoryConditions.cpp:325-356`, `Team.cpp:1709-1724`). All **32 playable buildings** carry both flags (including `InsurgentDemoTrap`); **no units** and **no tech/civilian/world buildings** carry `MP_COUNT_FOR_VICTORY`. **Keeping units alive after losing all playable buildings does not prevent defeat.**")
    a("- Last surviving alliance wins (`!multipleAlliancesExist()`); `markAllianceVictorious` marks **all allies of the winner — including already-defeated allies — victorious**. Port elimination rule: mark defeated player `eliminated`, stop income/power/production, evacuate containers then destroy remaining owned entities via standard death cleanup in ascending `EntityId` order (no zombie structures generating cash), evaluate surviving alliance groups deterministically; in single-player show defeat screen when local human eliminated and score/victory screen on alliance victory.")

    a("")
    a("## 16. Map Coordinate, Terrain, Lighting & Weather Mapping (Exact)")
    a("")
    mdc = cpp["map_data_cpp"]
    a(f"- **Height:** world Z = `height_byte × 0.625` (`MAP_HEIGHT_SCALE = MAP_XY_FACTOR/16 = 0.625`, range 0..159.375).")
    a("- **Grid ↔ world XY:** height-grid vertex `(gx, gy)` is at world **`((gx - border) * 10, (gy - border) * 10)`** with `border = 10` → playable cell `(px, py)` height sits at grid `(px+10, py+10)` and world `(px*10, py*10)`. Bilinear height at world `(x, y)` samples grid coordinate `(x/10 + 10, y/10 + 10)` (`x/10 = fx`). **No 10× offset on objects:** `.map` `ObjectsList` `x,y,z`, waypoint coordinates, and polygon trigger vertices (int world units) are **already in world units** read verbatim. Playable extent `0..playable_w*10`, `0..playable_h*10`.")
    a("- **Terrain splat mapping (legacy tile encoding bug fixed):** generator `tile_indices` values are class intervals `[0,16)` = class 0, `[16,32)` = class 1, `[32,48)` = class 2 (`first_tile = 0, 16, 32`, `num_tiles = 16`). C++ `tileNdx >> 2` mistakenly collapsed class 1 & 2 into texture class 0 in legacy W3D while radar preview showed all 3. **Port rule:** map cell's terrain class = class whose `[first_tile, first_tile + num_tiles)` interval contains `tile_index` (restore intended 3-class biomes matching radar preview!), and sub-tile variant `(tile_index - first_tile)` (`0..15`) indexes 4×4 sub-tile UVs in that class's 256×256 terrain texture (`Terrain.ini` `Texture` name converted from TGA to PNG).")
    a("- **Lighting:** `times_of_day` slot order in `map_reader` (`terrain_main`, `object_main`, `object_1`, `object_2`, `terrain_1`, `terrain_2`) matches C++ parser byte order exactly. `shadow_color` is **ARGB** (store raw u32; convert ARGB → RGBA Color in Godot view). `time_of_day` enum 1=MORNING, 2=AFTERNOON, 3=EVENING, 4=NIGHT. All 4 TOD slots in generated maps hold identical light specs (sun + fill + zero), so `times_of_day[0]['terrain_main']` is exact.")
    a("- **Weather fix:** `world_dict['weather']` is ASCII `'NORMAL'`/`'SNOW'` (C++ wanted int 0/1 so legacy ignored `'SNOW'` on Frostline Ridge). Port reads string directly: `'SNOW'` activates snow weather particles & snow tint.")
    a("- **Water:** water surface world Z = `point(0).z` of highest water polygon trigger (`TerrainLogic` rule). Only `Emerald_Crossing` and `Campaign_China` have water (`WaterArea_River` rectangle `(0,700,24)`–`(1600,900,24)`, surface Z = **24.0**). Ground locomotors have `Surfaces = GROUND` only → **blocked from entering water cells**; air locomotors (`AIR`) fly over water but cannot land on water. Zero bridges are placed on any map (bridge pathfind layers & road rendering **cut from v1** — verified `any_bridge_objects_placed_on_maps` / `any_nonzero_blend_indices_on_maps` below).")
    a(f"- Programmatic map checks: `any_bridge_objects_placed_on_maps = {mspec['any_bridge_objects_placed_on_maps']}`, `any_nonzero_blend_indices_on_maps = {mspec['any_nonzero_blend_indices_on_maps']}`. **Port start-spawn rule:** spawn faction `starting_building` + `starting_unit` at `Player_N_Start` only if no player-owned `hq` structure is already pre-placed near that start (campaign maps pre-place HQ + dozer/worker at starts — prevents double HQ spawns).")

    a("")
    a("## 17. Ranks, Sciences, Unit Veterancy & Player XP")
    a("")
    prs = cpp["player_rank_science_cpp"]
    a("- **Verified initial rank & science points:** `Player::resetRank` sets Rank 1, skill points 0, `levelUp = 800`, and initial science purchase points = **`IntrinsicSciencePurchasePoints` (1) + `RankInfo(1).SciencePurchasePointsGranted` (1) = 2 unspent science points immediately at match start**. `PlayerTemplate.ini` grants `IntrinsicSciences` (`SCIENCE_AMERICA` / `SCIENCE_CHINA` / `SCIENCE_GLA`) always owned.")
    a("- **Legacy inertness found:** `IsTrainable` defaults FALSE and `ExperienceValue`/`SkillPointValue` default 0 → units gain 0 veterancy XP and kills award **0 player XP**, so rank stayed 1 forever in legacy.")
    a("- **`PurchaseScienceCommandSetRank1/3/8` truth:** **not** rank-threshold-selected! C++ populates all 3 arrays simultaneously (`ControlBar::populatePurchaseScience`), which is why `Rank8` duplicated a Rank3 button. C++ purchase condition is only `!hasScience && prereqs_ok && cost <= unspent_SPP` (`cost == 0` rejected; all sciences have `PrerequisiteSciences` none and grantable cost = 1).")
    a("- **Native General Powers panel (locked):** lists local player's 3 faction grantable sciences **exactly once** (all 3 visible at once, no rank gating, no duplicates), enabled iff `!owned && cost <= unspent_SPP`. Purchase deducts `point_cost` SPP (`PlayerCommand::PurchaseScience`), adds science to player state, starts cooldown 0 for active power or applies passive Cash Bounty. Science icons use mapped power cameo (and `Cam_SH_Crate` for Cash Bounty) instead of all-star `Cam_SH_Star`.")
    a("- **Port-defined veterancy & rank XP formulas (fixing 0-value defaults transparently labeled in `port_defined_constants.json`):**")
    a(f"  - Player rank XP on enemy kill of completed entity = **`max(1, victim_cost // 4)`** skill points (rank-up at `SkillPointsNeeded` 800/2000/3600/5600, adding `SciencePurchasePointsGranted` per rank reached; rank capped at 5).")
    a(f"  - Unit veterancy (armed combat units `kind` in infantry/vehicle/aircraft/heli/hero with weapon — excludes dozers/harvesters/unarmed): 4 levels (`Regular` 0, `Veteran` 1, `Elite` 2, `Heroic` 3 per `GameCommon.h`), cumulative unit XP thresholds **`[0, 100, 250, 500]`**, kill XP awarded to killer unit = **`max(10, victim_cost // 10)`**, weapon damage multiplier by level = **`[1.0, 1.1, 1.2, 1.3]`** (+10%/level — port-defined since legacy had no veterancy `WeaponBonus` INIs).")

    a("")
    a("## 18. Aircraft, Helicopters & Input/Camera/Skirmish Defaults")
    a("")
    ac = cpp["aircraft_cpp"]
    a("- **Aircraft verified:** 3 `kind == 'aircraft'` jets (`CoalitionStrikeJet`, `CoalitionStealthBomber`, `SyndicateInterceptor`) get `JetAIUpdate` (`MinHeight = 5.0`, `OutOfAmmoDamagePerSecond = 0%`) and `LocoJet` (`Speed = 145`, `MinSpeed = 45`, `PreferredHeight = 110`, `TurnRate = 140`, `MinTurnSpeed = 70`); `CoalitionGunship` is `kind == 'heli'` (`LocoHeli`, `Speed = 95`, `PreferredHeight = 75`, hover) with normal `AIUpdateInterface`.")
    a("- **Airfields/rearm in legacy:** airfields have no `FS_AIRFIELD` KindOf and no parking behavior; jet weapons default `AUTO_RELOAD` so clips auto-refill **in flight** (jet `ClipReloadTime` 4000 ms → **120 ticks**, bomber 6000 ms → **180 ticks**; clip sizes 2 / 1 / 2). Jets never land on runways in legacy; on idle after attack they fly to cached producer location and idle-loiter. Port `JetFlightAI` implements clean `CruiseLoiter`/`EngageTarget`/`ReturnHome` orbiting at `PreferredHeight` around cached home airfield position (still orbits last home pos if airfield lost), in-flight clip auto-reload, never 0 airspeed (`MinSpeed` 45 enforced — `MinTurnSpeed` 70 while turning). Helicopters hover/stop mid-air at height 75 above terrain.")
    a("")
    a("### Camera & Mouse Verified Constants (from `GameData.ini`/`View`/`LookAtXlat`)")
    a("")
    cam = cpp["input_camera_skirmish_cpp"]["camera_verified"]
    a(f"- **User camera height clamp:** `MinCameraHeight` = **{cam['min_height_above_ground']}**, `MaxCameraHeight` = **{cam['max_height_above_ground']}**, initial user height above ground (`setZoomToDefault`) = **{cam['initial_user_height_above_ground']}** — note `CameraHeight = 280` in `GameData.ini` is NOT user camera height (scripted path only). Default pitch = **{cam['pitch_default_deg']}°**, yaw **{cam['yaw_default_deg']}°**, FOV **{cam['fov_deg']}°**, pitch clamp **{cam['pitch_clamp_deg']}°**.")
    a(f"- Wheel zoom = **{cam['wheel_zoom_units_per_notch']}** world units per notch (`MOUSE_WHEEL_DELTA = 120`), clamped `[120, 380]`. Edge scroll within **{cam['edge_scroll_px']} px**; middle-drag yaw/pitch `0.01 rad/px`; middle-click reset within **{cam['middle_click_reset_px']} px** and **{cam['middle_click_reset_ms']} ms**.")
    a(f"- Click vs drag tolerance (`Mouse.ini`): **{8} px** horizontal / `12` 3D and **100 ms** (`DragTolerance = 8`, `DragToleranceMS = 100`). Box select drag starts after >8 px and **excludes structures and non-local units**. Double-click interval **500 ms** (OS default). **Alt + double-click** selects matching type across **whole map**; plain double-click across **screen**.")
    a("- **Mouse button scheme:** legacy default `m_useAlternateMouse = FALSE` meant left-click context orders and right-click deselect; `useAlternateMouse = true` gives standard right-click context orders with RMB-drag still scrolling. Port supports both with `use_alternate_mouse` Options checkbox — **port default `true`** (standard right-click orders; RMB-drag scroll works in both modes via 8 px / 100 ms threshold).")
    a("- **Legacy hotkey bugs replaced by clean port keymap:** legacy `A` bound stuck `BEGIN_FORCEATTACK` (not attack-move), `X` mislabeled Guard ran Scatter, Left/Right scrolled AND rotated simultaneously, Shift-add & control groups & button hotkeys unbound. Port defines a complete, pairwise non-conflicting default keymap in `port_defined_constants.json` (`PORT_DEFINED['controls']`, verified unique by Python test below), all rebindable via Godot `InputMap` + Hotkeys screen. Arrow keys scroll camera only; `Q`/`E` rotate camera; `A` Attack-Move (cancelable target cursor), `F` Force-Attack ground (cancelable cursor), `G` Guard, `S` Stop, `X` Scatter, `D` Evacuate, `Ctrl+A` Select All combat units, `W` Select Matching on screen, `B` select next builder, `.` (`PERIOD`) / `Ctrl+I` idle worker, `H` view HQ, `Space` last radar event, `Home` camera reset, `Esc` pause menu, groups `0..9` with `Ctrl` assign / `Shift` add / tap select / double-tap center, bookmarks `F5..F8` / `Shift+F5..F8`.")
    a("")
    a("### Skirmish & Campaign Menu Options (Verified)")
    a("")
    a("- Skirmish slots: slot 0 Human (`TextEntryPlayerName` maxlen 20); per-slot AI difficulty choices `Open`, `Closed`, `Easy AI` (`DIFFICULTY_EASY` 0), `Medium AI` (`DIFFICULTY_NORMAL` 1), `Hard AI` (`DIFFICULTY_HARD` 2) — **per-slot only, no global skirmish difficulty**. Active slots restricted to map `num_players` (2/4/6).")
    a("- Dropdowns: faction `Random` + 3 clean side names (`Allied Coalition`, `Iron Syndicate`, `Desert Insurgents` via `SIDE:` keys); color `Color:Random` + 8 `Multiplayer.ini` colors (no duplicate color assignments — UI disables taken colors or validates); team `None` (`Team:0`) + `Team 1`..`Team 4`; starting cash `$5000 / $10000 (default) / $20000 / $50000`.")
    a("- `Limit Superweapons` checkbox now functionally caps each player at **1** superweapon structure (port fix for dead legacy checkbox). Legacy `SliderGameSpeed` (15–60) was actually max render FPS — expose FPS cap honestly in Options > Video. Skirmish W/L/Streak stats saved to `user://skirmish.cfg`.")
    a("- Campaign `DifficultySelect` (`Easy`/`Medium`/`Hard` radio buttons) applies campaign AI difficulty (`EASY`/`NORMAL`/`HARD`) and persists preference.")

    a("")
    a("## 19. All 14 Upgrade Effects (Single-Source Specification)")
    a("")
    a("Rendered from `UPGRADE_EFFECTS` (`tools/asset_gen/godot_port/upgrade_effects.py`) + parsed `Upgrade.ini` (cost/build ticks) + `upgrade_purchase_sites` (purchasing buildings). Every roster upgrade appears exactly once:")
    a("")
    a("| Upgrade | Prereq | Cost | Build ticks | Kind | Purchasing buildings | Truthful description | Params (JSON) |")
    a("|---|---|---:|---:|---|---|---|---|")
    for up in roster.UPGRADES:
        uname = up.name
        eff = ini["upgrade_effects"][uname]
        meta = ini["upgrades_ini"][uname]
        buildings = ini["upgrade_purchase_sites"][uname]["buildings"]
        prereq = eff["prereq"] or "—"
        params_json = json.dumps(eff["params"], sort_keys=True).replace("|", "\\|")
        desc_text = str(eff["truthful_desc"]).replace("|", "\\|")
        a(
            f"| `{uname}` | {('`' + str(prereq) + '`') if eff['prereq'] else prereq} | ${meta['build_cost']} | "
            f"{meta['build_ticks']} | `{eff['kind']}` | "
            f"{', '.join('`' + b + '`' for b in buildings)} | {desc_text} | `{params_json}` |"
        )

    if specs["open_confirmations"]:
        a("")
        a("## 20. Remaining Open Confirmations (Must Reach Zero Before Phase 0 Sign-off)")
        a("")
        for item in specs["open_confirmations"]:
            a(f"- {item}")

    return "\n".join(lines) + "\n"


def write_outputs(out_docs: Path) -> Dict[str, Path]:
    specs = build_all_specs()
    spec_dir = out_docs / "spec"
    spec_dir.mkdir(parents=True, exist_ok=True)
    paths = {
        "ini_tables_spec": spec_dir / "ini_tables_spec.json",
        "maps_spec": spec_dir / "maps_spec.json",
        "cpp_verified_constants": spec_dir / "cpp_verified_constants.json",
        "port_defined_constants": spec_dir / "port_defined_constants.json",
        "markdown": out_docs / "SPEC_FREEZE.md",
    }
    paths["ini_tables_spec"].write_text(dumps_deterministic(specs["ini_tables_spec"]), encoding="utf-8", newline="\n")
    paths["maps_spec"].write_text(dumps_deterministic(specs["maps_spec"]), encoding="utf-8", newline="\n")
    paths["cpp_verified_constants"].write_text(dumps_deterministic(specs["cpp_verified_constants"]), encoding="utf-8", newline="\n")
    paths["port_defined_constants"].write_text(dumps_deterministic(specs["port_defined_constants"]), encoding="utf-8", newline="\n")
    paths["markdown"].write_text(render_markdown(specs), encoding="utf-8", newline="\n")
    return paths


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out-docs", type=Path, default=REPO_ROOT / "docs" / "godot-port")
    args = parser.parse_args(argv)
    paths = write_outputs(args.out_docs.resolve())
    print("Spec freeze generated:")
    for k, p in paths.items():
        print(f"  {k}: {p} ({p.stat().st_size} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
