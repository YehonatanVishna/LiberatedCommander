# SPDX-License-Identifier: GPL-3.0-or-later
"""Single source of truth for upgrade effects, passive science effects, and truthful descriptions.

Used by BOTH `spec_freeze.py` and Phase 1 `export_godot` (`upgrades.data` / `sciences.data` /
tooltip strings) so UI descriptions can never drift from implemented numbers (PLAN.md §4.2-4.3).

Values are strings of exact decimal/integer numbers so downstream Rust parses them with `Decimal`
/ `Fixed` without binary float rounding at generation time.
"""

from __future__ import annotations

from typing import Dict

# Effect kinds understood by `lc-sim` (exhaustive match on kind string in Rust `upgrade_effects`).
UPGRADE_EFFECTS: Dict[str, Dict[str, object]] = {
    "Upgrade_InfantryCaptureBuilding": {
        "kind": "unlock_capture",
        "prereq": None,
        "params": {},
        "truthful_desc": "Allows infantry to capture enemy and neutral structures (units with Capture ability).",
    },
    "Upgrade_AmericaSupplyLines": {
        "kind": "auto_deposit_bonus",
        "prereq": None,
        # Percent in integer basis points: 1000 bps = 10%.
        "params": {"bonus_bps": 1000},
        "truthful_desc": "Boosts Coalition supply drop income by 10% (Supply Drop Pad payouts increase by 10%).",
    },
    "Upgrade_AmericaChemicalSuits": {
        "kind": "damage_type_resist",
        "prereq": None,
        # `armor_override` replaces armor multiplier for that damage type (POISON 0 = immune).
        # `damage_mult` multiplies post-armor damage for that damage type (FLAME 0.5 = -50%).
        "params": {
            "armor_override": {"POISON": "0"},
            "damage_mult": {"FLAME": "0.5"},
            "target_kinds": ["infantry"],
        },
        "truthful_desc": "Makes Coalition infantry immune to poison damage and halves flame damage.",
    },
    "Upgrade_CoalitionComposite": {
        "kind": "damage_taken_mult",
        "prereq": None,
        "params": {"mult": "0.8", "target_kinds": ["vehicle"]},
        "truthful_desc": "Upgrades armor thickness on Coalition vehicles, reducing damage taken by 20%.",
    },
    "Upgrade_ChinaEMPMines": {
        "kind": "emp_mines_deploy",
        "prereq": None,
        "params": {
            "ring_structures": True,
            "ring_perimeter_spacing": "80",
            "ring_max_mines_per_structure": 8,
            "ring_radius_padding": "40",
            "ability_cooldown_ticks": 2700,  # 90 s at 30 Hz
            "ability_cost": 500,             # $500 per manual placement command
            "mines_per_ability": 6,
            "ability_spread_radius": "60",
            "trigger_radius": "24",
            "blast_radius": "70",
            "emp_ticks": 150,                # 5 s EMP disable
            "explosion_damage": 25,
            "arm_ticks": 30,                 # 1 s arming delay after spawn
        },
        "truthful_desc": "Deploys EMP mines around existing Syndicate base structures and unlocks a deployable EMP minefield command ($500, 90s cooldown). Mines disable vehicles and infantry hit for 5s.",
    },
    "Upgrade_Nationalism": {
        "kind": "cohesion_aura",
        "prereq": None,
        "params": {
            "cohesion_radius": "120",
            "min_group_size": 3,
            "damage_mult": "1.2",   # +20% weapon damage while in formation
            "speed_mult": "1.0",
            "check_interval_ticks": 15,
            "applies_to_sides": ["China"],
            "exclude_kinds": ["dozer", "harvester"],
        },
        "truthful_desc": "Grants Syndicate combat units +20% weapon damage while grouped with at least 3 nearby friendly combat units (within 120 range).",
    },
    "Upgrade_Fanaticism": {
        "kind": "cohesion_aura",
        "prereq": "Upgrade_Nationalism",
        "params": {
            "cohesion_radius": "120",
            "min_group_size": 3,
            "damage_mult": "1.35",  # replaces Nationalism's 1.20 (not stacked to 1.62)
            "speed_mult": "1.15",   # +15% speed while in formation
            "check_interval_ticks": 15,
            "applies_to_sides": ["China"],
            "exclude_kinds": ["dozer", "harvester"],
        },
        "truthful_desc": "Upgrades Squad Discipline's formation bonus to +35% weapon damage and adds +15% movement speed while in formation. Requires Squad Discipline.",
    },
    "Upgrade_SyndicateDUAmmo": {
        "kind": "damage_type_bonus",
        "prereq": None,
        "params": {"damage_types": ["ARMOR_PIERCING"], "damage_mult": "1.25"},
        "truthful_desc": "Increases damage of Syndicate armor-piercing weapons by 25%.",
    },
    "Upgrade_GLAWorkerShoes": {
        "kind": "worker_speed_and_capacity",
        "prereq": None,
        "params": {
            "target_unit": "InsurgentWorker",
            "speed_mult": "1.25",
            "extra_boxes": 1,  # base 2 boxes -> 3 boxes (+50% per trip)
        },
        "truthful_desc": "Increases Labor Worker movement speed by 25% and supply carry capacity by 1 box (from 2 to 3 boxes).",
    },
    "Upgrade_InsurgentAPAmmo": {
        "kind": "damage_type_bonus",
        "prereq": None,
        "params": {"damage_types": ["ARMOR_PIERCING"], "damage_mult": "1.25"},
        "truthful_desc": "Increases damage of Insurgent armor-piercing weapons by 25%.",
    },
    "Upgrade_InsurgentJunkRepair": {
        "kind": "out_of_combat_regen",
        "prereq": None,
        "params": {
            "target_kinds": ["vehicle"],
            "out_of_combat_delay_ticks": 150,   # 5 s without taking damage or firing a weapon (last_damage_or_shot_tick)
            "regen_bps_per_second": 200,        # 2% of max HP per second (200 basis points)
            "reset_on_weapon_fire": True,       # firing resets out-of-combat timer (tracks last_damage_or_shot_tick)
            "reset_on_damage_taken": True,      # taking damage resets out-of-combat timer
        },
        "truthful_desc": "Insurgent vehicles self-repair at 2% of max health per second when out of combat for 5 seconds (neither taking damage nor firing a weapon).",
    },
    "Upgrade_CoalitionRadar": {
        "kind": "radar",
        "prereq": None,
        "params": {"side": "America"},
        "truthful_desc": "Establishes the Coalition radar network, enabling the tactical minimap when powered.",
    },
    "Upgrade_SyndicateRadar": {
        "kind": "radar",
        "prereq": None,
        "params": {"side": "China"},
        "truthful_desc": "Establishes the Syndicate radar grid, enabling the tactical minimap when powered.",
    },
    "Upgrade_InsurgentRadar": {
        "kind": "radar",
        "prereq": None,
        "params": {"side": "GLA"},
        "truthful_desc": "Establishes the Insurgent radar net, enabling the tactical minimap.",
    },
}


# Passive (non-special-power) science effects — `SCIENCE_INS_BOUNTY` has no active SP power.
PASSIVE_SCIENCE_EFFECTS: Dict[str, Dict[str, object]] = {
    "SCIENCE_INS_BOUNTY": {
        "kind": "kill_cost_bounty",
        "point_cost": 1,
        "params": {
            # Matches C++ Player::doBountyForKill formula ceil(costToBuild * m_cashBountyPercent)
            # skipping under-construction victims (Player.cpp:2454-2486), with port-chosen 20% rate.
            "bounty_fraction": "0.2",
            "rounding": "ceil",
            "skip_under_construction": True,
            "popup_text_key": "GUI:AddCash",
        },
        "truthful_desc": "Earn bonus credits equal to 20% of the build cost of enemy units and structures you destroy (rounded up).",
    },
}

# Cameo overrides for General Powers panel icons (legacy gave every CB_Sci_* button `Cam_SH_Star`).
SCIENCE_CAMEO_BY_NAME: Dict[str, str] = {
    "SCIENCE_INS_BOUNTY": "Cam_SH_Crate",
}

# Capture mechanic port-defined numeric constants (legacy had NO capture INI attached at all,
# so StartAbilityRange/PreparationTime defaults were 1e7 / 0 in unattached C++ defaults).
CAPTURE_PARAMS: Dict[str, object] = {
    "channel_ticks": 450,          # 15.0 s at 30 Hz (PreparationTime equivalent)
    "range_padding": "30.0",       # ground center-to-center distance <= target geometry radius + 30
    "face_target_required": True,
    "refund_queue_to_previous_owner": True,
    "queue_refund_percent": "1.0",
    "clear_emp_on_capture": False,
    "capture_requires_upgrade": "Upgrade_InfantryCaptureBuilding",
}

# Godot-only extra CommandButton entries and command-set additions.
# IMPORTANT: These are added ONLY by `export_godot` into `godot/data/commands.data`, NEVER into
# legacy `Data/INI/CommandButton.ini`, because legacy C++ `ControlBar` parses `Command` via
# `stricmp` against `TheGuiCommandNames` (which has no CAPTURE_BUILDING or DEPLOY_EMP_MINES strings).
GODOT_EXTRA_COMMAND_BUTTONS: Dict[str, Dict[str, object]] = {
    "Command_CaptureBuilding": {
        "name": "Command_CaptureBuilding",
        "command": "CAPTURE_BUILDING",
        "text_label_key": "GUI:CaptureBuilding",
        "desc_label_key": "GUI:CaptureBuildingDesc",
        "image": "Cam_SH_Flag",
        "border_type": "ACTION",
        "options": ["TARGET_OBJECT", "OK_FOR_MULTI_SELECT"],
        "target_object": None,
        "target_upgrade": None,
        "target_science": None,
        "target_special_power": None,
        "ui_kind": "Capture",
        "cost": 0,
    },
    "Command_DeployEMPMines": {
        "name": "Command_DeployEMPMines",
        "command": "DEPLOY_EMP_MINES",
        "text_label_key": "GUI:DeployEMPMines",
        "desc_label_key": "GUI:DeployEMPMinesDesc",
        "image": "Cam_SH_EMP",
        "border_type": "ACTION",
        "options": ["NEED_TARGET_POS"],
        "target_object": None,
        "target_upgrade": None,
        "target_science": None,
        "target_special_power": None,
        "ui_kind": "DeployEMPMines",
        "cost": 500,
    },
}

GODOT_EXTRA_STRINGS: Dict[str, str] = {
    "GUI:CaptureBuilding": "Capture",
    "GUI:CaptureBuildingDesc": "Order selected infantry to capture an enemy or neutral structure. Requires Capture Protocols upgrade.",
    "GUI:DeployEMPMines": "Deploy EMP Mines",
    "GUI:DeployEMPMinesDesc": "Deploy a cluster of 6 EMP landmines at target location. Cost $500. Cooldown 90s. Requires EMP Defense Mines upgrade.",
    "GUI:InsufficientUpgrade": "Required upgrade not researched",
    "GUI:AlreadyResearched": "Already researched",
    "GUI:LowPowerNotice": "Low power: radar offline, production slowed",
    "GUI:RadarOffline": "Radar offline — build Radar Uplink and maintain power",
    "GUI:LimitSuperweaponsHint": "Limits each player to 1 superweapon structure",
}

# Truthful description overrides for existing strings whose legacy INI left behavior inert or text overpromised.
TRUTHFUL_DESC_OVERRIDES: Dict[str, str] = {
    # Supply depots/refineries/stashes do NOT spawn a free unit on build complete (verified SupplyCenterCreate.cpp).
    "OBJECT:InsurgentSupplyStash_DESC": "Collects supplies delivered by Workers and trains additional Labor Workers.",
    "OBJECT:CoalitionSupplyDepot_DESC": "Refinery drop-off that receives harvested supplies and constructs Supply VTOLs.",
    "OBJECT:SyndicateSupplyRefinery_DESC": "Refinery drop-off that receives harvested supplies and constructs Armored Supply Trucks.",
    # TechArtilleryPlatform has no weapon module in generated INI (tech_artillery role has no weapon field).
    "OBJECT:TechArtilleryPlatform_DESC": "Capturable tech platform providing forward territory control and line-of-sight.",
    # InsurgentTunnelNetwork is a garrisonable MG bunker (no TunnelContain module emitted).
    "OBJECT:InsurgentTunnelNetwork_DESC": "Garrisonable fortified bunker with an MG turret. Houses infantry squads.",
    # AutoHealBehavior was inert without StartsActive in legacy; port activates these auras and descriptions match.
    "OBJECT:CoalitionAmbulance_DESC": "Support vehicle that heals nearby allied units for 10 HP every second within 110 range.",
    "OBJECT:TechHospital_DESC": "Capturable hospital that heals allied units and structures for 15 HP every second within 150 range.",
}
