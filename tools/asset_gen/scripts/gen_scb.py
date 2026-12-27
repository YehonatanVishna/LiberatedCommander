"""Generator for OpenCommand: Vanguard binary .scb script suites.

Produces:
  - <out_dir>/Data/Scripts/MultiplayerScripts.scb
  - <out_dir>/Data/Scripts/SkirmishScripts.scb

All condition/action enum IDs match GeneralsMD/Code/GameEngine/Include/GameLogic/Scripts.h
and all object, upgrade, science, and special power names are validated against roster.py.
"""

from __future__ import annotations

import argparse
from pathlib import Path
from typing import Dict, List, Mapping, Optional, Sequence, Tuple

from .. import roster
from ..formats.scb_writer import (
    ActionType,
    Comparison,
    CondType,
    ParamType,
    Script,
    ScriptAction,
    ScriptCondition,
    ScriptGroup,
    ScriptList,
    ScriptParam,
    TeamDict,
    build_default_multiplayer_scripts,
    read_scb,
    write_multiplayer_scripts_scb,
    write_skirmish_scripts_scb,
)

# Verified against GeneralsMD/Code/GameEngine/Include/GameLogic/Scripts.h
THIS_PLAYER = "<This Player>"
THIS_TEAM = "<This Team>"
MY_INNER_PERIMETER = "[Skirmish]MyInnerPerimeter"


class SkirmishCondType:
    """Exact Condition::ConditionType values verified from Scripts.h."""

    CONDITION_TRUE = CondType.CONDITION_TRUE  # 3
    PLAYER_HAS_CREDITS = 26
    PLAYER_HAS_POWER = 33
    SKIRMISH_SPECIAL_POWER_READY = 84
    SKIRMISH_PLAYER_HAS_PREREQUISITE_TO_BUILD = 92


SKIRMISH_COND_NAMES: Dict[int, str] = {
    SkirmishCondType.CONDITION_TRUE: "CONDITION_TRUE",
    SkirmishCondType.PLAYER_HAS_CREDITS: "PLAYER_HAS_CREDITS",
    SkirmishCondType.PLAYER_HAS_POWER: "PLAYER_HAS_POWER",
    SkirmishCondType.SKIRMISH_SPECIAL_POWER_READY: "SKIRMISH_SPECIAL_POWER_READY",
    SkirmishCondType.SKIRMISH_PLAYER_HAS_PREREQUISITE_TO_BUILD: "SKIRMISH_PLAYER_HAS_PREREQUISITE_TO_BUILD",
}


class SkirmishActionType:
    """Exact ScriptAction::ScriptActionType values verified from Scripts.h."""

    NO_OP = ActionType.NO_OP  # 5
    TEAM_HUNT = 60
    PLAYER_ENABLE_BASE_CONSTRUCTION = 65
    PLAYER_ENABLE_UNIT_CONSTRUCTION = 67
    TEAM_GUARD_AREA = 204
    SKIRMISH_FOLLOW_APPROACH_PATH = 245
    RESUME_SUPPLY_TRUCKING = 247
    SKIRMISH_BUILD_BASE_DEFENSE_FRONT = 250
    SKIRMISH_FIRE_SPECIAL_POWER_AT_MOST_COST = 251
    SKIRMISH_BUILD_BASE_DEFENSE_FLANK = 254
    AI_PLAYER_BUILD_SUPPLY_CENTER = 285
    AI_PLAYER_BUILD_UPGRADE = 286
    PLAYER_SELECT_SKILLSET = 301


SKIRMISH_ACTION_NAMES: Dict[int, str] = {
    SkirmishActionType.NO_OP: "NO_OP",
    SkirmishActionType.TEAM_HUNT: "TEAM_HUNT",
    SkirmishActionType.PLAYER_ENABLE_BASE_CONSTRUCTION: "PLAYER_ENABLE_BASE_CONSTRUCTION",
    SkirmishActionType.PLAYER_ENABLE_UNIT_CONSTRUCTION: "PLAYER_ENABLE_UNIT_CONSTRUCTION",
    SkirmishActionType.TEAM_GUARD_AREA: "TEAM_GUARD_AREA",
    SkirmishActionType.SKIRMISH_FOLLOW_APPROACH_PATH: "SKIRMISH_FOLLOW_APPROACH_PATH",
    SkirmishActionType.RESUME_SUPPLY_TRUCKING: "RESUME_SUPPLY_TRUCKING",
    SkirmishActionType.SKIRMISH_BUILD_BASE_DEFENSE_FRONT: "SKIRMISH_BUILD_BASE_DEFENSE_FRONT",
    SkirmishActionType.SKIRMISH_FIRE_SPECIAL_POWER_AT_MOST_COST: "SKIRMISH_FIRE_SPECIAL_POWER_AT_MOST_COST",
    SkirmishActionType.SKIRMISH_BUILD_BASE_DEFENSE_FLANK: "SKIRMISH_BUILD_BASE_DEFENSE_FLANK",
    SkirmishActionType.AI_PLAYER_BUILD_SUPPLY_CENTER: "AI_PLAYER_BUILD_SUPPLY_CENTER",
    SkirmishActionType.AI_PLAYER_BUILD_UPGRADE: "AI_PLAYER_BUILD_UPGRADE",
    SkirmishActionType.PLAYER_SELECT_SKILLSET: "PLAYER_SELECT_SKILLSET",
}


# ---------------------------------------------------------------------------
# Typed Parameter / Condition / Action Helpers
# ---------------------------------------------------------------------------

def _p_int(val: int) -> ScriptParam:
    return ScriptParam(ParamType.INT, int_val=val)


def _p_bool(val: bool) -> ScriptParam:
    return ScriptParam(ParamType.BOOLEAN, int_val=1 if val else 0)


def _p_cmp(cmp_val: int) -> ScriptParam:
    return ScriptParam(ParamType.COMPARISON, int_val=cmp_val)


def _p_side(side: str = THIS_PLAYER) -> ScriptParam:
    return ScriptParam(ParamType.SIDE, string_val=side)


def _p_team(team: str = THIS_TEAM) -> ScriptParam:
    return ScriptParam(ParamType.TEAM, string_val=team)


def _p_obj(obj_name: str) -> ScriptParam:
    if obj_name not in roster.BUILDING_MAP and obj_name not in roster.UNIT_MAP:
        raise ValueError(f"Unknown roster object in script: {obj_name!r}")
    return ScriptParam(ParamType.OBJECT_TYPE, string_val=obj_name)


def _p_upgrade(upgrade_name: str) -> ScriptParam:
    if upgrade_name not in roster.UPGRADE_MAP:
        raise ValueError(f"Unknown roster upgrade in script: {upgrade_name!r}")
    return ScriptParam(ParamType.UPGRADE, string_val=upgrade_name)


def _p_power(power_name: str) -> ScriptParam:
    if power_name not in roster.POWER_MAP:
        raise ValueError(f"Unknown roster special power in script: {power_name!r}")
    return ScriptParam(ParamType.SPECIAL_POWER, string_val=power_name)


def _p_path(path_label: str) -> ScriptParam:
    if path_label not in ("Center", "Flank", "Backdoor"):
        raise ValueError(f"Invalid skirmish approach path label: {path_label!r}")
    return ScriptParam(ParamType.SKIRMISH_WAYPOINT_PATH, string_val=path_label)


def _p_area(area_name: str) -> ScriptParam:
    return ScriptParam(ParamType.TRIGGER_AREA, string_val=area_name)


def _cond(ctype: int, params: Optional[Sequence[ScriptParam]] = None) -> ScriptCondition:
    return ScriptCondition(
        condition_type=ctype,
        params=list(params or ()),
        internal_name=SKIRMISH_COND_NAMES[ctype],
    )


def _act(atype: int, params: Optional[Sequence[ScriptParam]] = None) -> ScriptAction:
    return ScriptAction(
        action_type=atype,
        params=list(params or ()),
        internal_name=SKIRMISH_ACTION_NAMES[atype],
    )


def _cond_true() -> ScriptCondition:
    return _cond(SkirmishCondType.CONDITION_TRUE)


def _cond_credits_gt(amount: int, side: str = THIS_PLAYER) -> ScriptCondition:
    # NOTE: ScriptConditions.cpp evaluatePlayerHasCredits evaluates
    #   pCreditsParm < player->getMoney()->countMoney()
    # for Parameter::LESS_THAN, so (amount, LESS_THAN, side) means credits > amount!
    return _cond(
        SkirmishCondType.PLAYER_HAS_CREDITS,
        [_p_int(amount), _p_cmp(Comparison.LESS_THAN), _p_side(side)],
    )


def _cond_has_power(side: str = THIS_PLAYER) -> ScriptCondition:
    return _cond(SkirmishCondType.PLAYER_HAS_POWER, [_p_side(side)])


def _cond_power_ready(power_name: str, side: str = THIS_PLAYER) -> ScriptCondition:
    return _cond(SkirmishCondType.SKIRMISH_SPECIAL_POWER_READY, [_p_side(side), _p_power(power_name)])


def _cond_has_prereq(obj_name: str, side: str = THIS_PLAYER) -> ScriptCondition:
    return _cond(SkirmishCondType.SKIRMISH_PLAYER_HAS_PREREQUISITE_TO_BUILD, [_p_side(side), _p_obj(obj_name)])


# ---------------------------------------------------------------------------
# Faction Blueprints (strictly referencing roster.py identifiers)
# ---------------------------------------------------------------------------

FACTION_AI_SPECS: Dict[str, Dict[str, object]] = {
    "America": {
        "side": "SkirmishAmerica",
        "prefix": "COA",
        "uses_power": True,
        "supply_building": "CoalitionSupplyDepot",
        "superweapon": "SP_OrbitalBeam",
        "general_powers": ["SP_CoalitionAirstrike", "SP_CoalitionParadrop"],
        "upgrades": [
            "Upgrade_InfantryCaptureBuilding",
            "Upgrade_AmericaSupplyLines",
            "Upgrade_AmericaChemicalSuits",
            "Upgrade_CoalitionComposite",
        ],
        "teams": [
            {
                "key": "InfantrySquad",
                "units": [("CoalitionAssaultTrooper", 3, 4), ("CoalitionATSpecialist", 2, 3)],
                "path": "Center",
                "prereq_obj": "CoalitionAssaultTrooper",
                "min_credits": 900,
                "priority": 60,
                "max_instances": 2,
                "delay": 10,
                "is_defense": False,
            },
            {
                "key": "RaiderSquad",
                "units": [("CoalitionReconBuggy", 2, 3)],
                "path": "Flank",
                "prereq_obj": "CoalitionReconBuggy",
                "min_credits": 1200,
                "priority": 65,
                "max_instances": 2,
                "delay": 12,
                "is_defense": False,
            },
            {
                "key": "HeavyArmor",
                "units": [("CoalitionMBT", 2, 3), ("CoalitionDualTank", 1, 2)],
                "path": "Center",
                "prereq_obj": "CoalitionDualTank",
                "min_credits": 2200,
                "priority": 80,
                "max_instances": 2,
                "delay": 15,
                "is_defense": False,
            },
            {
                "key": "ArtilleryAir",
                "units": [("CoalitionMissileLauncher", 1, 2), ("CoalitionGunship", 1, 2)],
                "path": "Backdoor",
                "prereq_obj": "CoalitionMissileLauncher",
                "min_credits": 2000,
                "priority": 75,
                "max_instances": 2,
                "delay": 18,
                "is_defense": False,
            },
            {
                "key": "BaseDefense",
                "units": [
                    ("CoalitionAssaultTrooper", 2, 3),
                    ("CoalitionATSpecialist", 2, 2),
                    ("CoalitionReconBuggy", 1, 2),
                ],
                "path": None,
                "prereq_obj": "CoalitionAssaultTrooper",
                "min_credits": 600,
                "priority": 70,
                "max_instances": 1,
                "delay": 8,
                "is_defense": True,
            },
        ],
    },
    "China": {
        "side": "SkirmishChina",
        "prefix": "SYN",
        "uses_power": True,
        "supply_building": "SyndicateSupplyRefinery",
        "superweapon": "SP_BallisticMissile",
        "general_powers": ["SP_SyndicateArtillery", "SP_SyndicateEMP"],
        "upgrades": [
            "Upgrade_InfantryCaptureBuilding",
            "Upgrade_Nationalism",
            "Upgrade_Fanaticism",
            "Upgrade_SyndicateDUAmmo",
            "Upgrade_ChinaEMPMines",
        ],
        "teams": [
            {
                "key": "InfantrySquad",
                "units": [("SyndicateShockTrooper", 4, 5), ("SyndicateRocketTrooper", 2, 3)],
                "path": "Center",
                "prereq_obj": "SyndicateShockTrooper",
                "min_credits": 900,
                "priority": 60,
                "max_instances": 2,
                "delay": 10,
                "is_defense": False,
            },
            {
                "key": "RaiderSquad",
                "units": [("SyndicateAutocannonAPC", 2, 3), ("SyndicateFlameTank", 1, 2)],
                "path": "Flank",
                "prereq_obj": "SyndicateAutocannonAPC",
                "min_credits": 1300,
                "priority": 65,
                "max_instances": 2,
                "delay": 12,
                "is_defense": False,
            },
            {
                "key": "HeavyArmor",
                "units": [("SyndicateMBT", 2, 3), ("SyndicateMammoth", 1, 2)],
                "path": "Center",
                "prereq_obj": "SyndicateMammoth",
                "min_credits": 2400,
                "priority": 85,
                "max_instances": 2,
                "delay": 16,
                "is_defense": False,
            },
            {
                "key": "ArtilleryAir",
                "units": [("SyndicateHowitzer", 1, 2), ("SyndicateInterceptor", 1, 2)],
                "path": "Backdoor",
                "prereq_obj": "SyndicateHowitzer",
                "min_credits": 2000,
                "priority": 75,
                "max_instances": 2,
                "delay": 18,
                "is_defense": False,
            },
            {
                "key": "BaseDefense",
                "units": [
                    ("SyndicateShockTrooper", 2, 3),
                    ("SyndicateRocketTrooper", 2, 2),
                    ("SyndicateAutocannonAPC", 1, 2),
                ],
                "path": None,
                "prereq_obj": "SyndicateShockTrooper",
                "min_credits": 600,
                "priority": 70,
                "max_instances": 1,
                "delay": 8,
                "is_defense": True,
            },
        ],
    },
    "GLA": {
        "side": "SkirmishGLA",
        "prefix": "INS",
        "uses_power": False,
        "supply_building": "InsurgentSupplyStash",
        "superweapon": "SP_RocketBarrage",
        "general_powers": ["SP_InsurgentAmbush"],
        "upgrades": [
            "Upgrade_InfantryCaptureBuilding",
            "Upgrade_GLAWorkerShoes",
            "Upgrade_InsurgentAPAmmo",
            "Upgrade_InsurgentJunkRepair",
        ],
        "teams": [
            {
                "key": "InfantrySquad",
                "units": [("InsurgentMilitia", 4, 6), ("InsurgentRPG", 2, 3)],
                "path": "Center",
                "prereq_obj": "InsurgentMilitia",
                "min_credits": 800,
                "priority": 60,
                "max_instances": 2,
                "delay": 9,
                "is_defense": False,
            },
            {
                "key": "RaiderSquad",
                "units": [("InsurgentTechnical", 2, 3), ("InsurgentQuadAA", 1, 2)],
                "path": "Flank",
                "prereq_obj": "InsurgentTechnical",
                "min_credits": 1100,
                "priority": 70,
                "max_instances": 2,
                "delay": 11,
                "is_defense": False,
            },
            {
                "key": "HeavyArmor",
                "units": [("InsurgentLightTank", 2, 3), ("InsurgentHeavyTank", 1, 2)],
                "path": "Center",
                "prereq_obj": "InsurgentHeavyTank",
                "min_credits": 2000,
                "priority": 80,
                "max_instances": 2,
                "delay": 15,
                "is_defense": False,
            },
            {
                "key": "ArtilleryStrike",
                "units": [("InsurgentRocketBuggy", 1, 2), ("InsurgentRocketLauncher", 1, 2)],
                "path": "Backdoor",
                "prereq_obj": "InsurgentRocketBuggy",
                "min_credits": 1900,
                "priority": 75,
                "max_instances": 2,
                "delay": 18,
                "is_defense": False,
            },
            {
                "key": "BaseDefense",
                "units": [
                    ("InsurgentMilitia", 2, 3),
                    ("InsurgentRPG", 2, 2),
                    ("InsurgentQuadAA", 1, 2),
                ],
                "path": None,
                "prereq_obj": "InsurgentMilitia",
                "min_credits": 600,
                "priority": 70,
                "max_instances": 1,
                "delay": 8,
                "is_defense": True,
            },
        ],
    },
}


# ---------------------------------------------------------------------------
# Per-Faction ScriptList & ScriptTeams Builder
# ---------------------------------------------------------------------------

def _build_faction_scripts_and_teams(faction_key: str) -> Tuple[str, ScriptList, List[TeamDict]]:
    spec = FACTION_AI_SPECS[faction_key]
    side = str(spec["side"])
    prefix = str(spec["prefix"])
    uses_power = bool(spec["uses_power"])
    supply_bldg = str(spec["supply_building"])
    superweapon = str(spec["superweapon"])
    general_powers = list(spec["general_powers"])  # type: ignore[arg-type]
    upgrades = list(spec["upgrades"])  # type: ignore[arg-type]
    team_specs = list(spec["teams"])  # type: ignore[arg-type]

    core_scripts: List[Script] = []

    # 1. Startup / Economy script
    core_scripts.append(
        Script(
            name=f"{prefix}_Startup_Economy",
            comment="Enable AI base/unit construction, skillset, and supply collection.",
            is_active=True,
            is_one_shot=True,
            conditions=[[_cond_true()]],
            actions=[
                _act(SkirmishActionType.PLAYER_ENABLE_BASE_CONSTRUCTION, [_p_side(THIS_PLAYER)]),
                _act(SkirmishActionType.PLAYER_ENABLE_UNIT_CONSTRUCTION, [_p_side(THIS_PLAYER)]),
                _act(SkirmishActionType.PLAYER_SELECT_SKILLSET, [_p_side(THIS_PLAYER), _p_int(1)]),
                _act(
                    SkirmishActionType.AI_PLAYER_BUILD_SUPPLY_CENTER,
                    [_p_side(THIS_PLAYER), _p_obj(supply_bldg), _p_int(1500)],
                ),
                _act(SkirmishActionType.RESUME_SUPPLY_TRUCKING),
            ],
        )
    )

    # Periodic economy maintenance (expand supply center & resume idle harvesters)
    core_scripts.append(
        Script(
            name=f"{prefix}_Maintain_Supply",
            comment="Periodically resume idle harvesters and build extra supply centers.",
            is_active=True,
            is_one_shot=False,
            delay_seconds=30,
            conditions=[[_cond_credits_gt(2500)]],
            actions=[
                _act(SkirmishActionType.RESUME_SUPPLY_TRUCKING),
                _act(
                    SkirmishActionType.AI_PLAYER_BUILD_SUPPLY_CENTER,
                    [_p_side(THIS_PLAYER), _p_obj(supply_bldg), _p_int(2500)],
                ),
            ],
        )
    )

    # 2. Base Defense script (front & flank)
    defense_conds = [_cond_credits_gt(1200)]
    if uses_power:
        defense_conds.insert(0, _cond_has_power())
    core_scripts.append(
        Script(
            name=f"{prefix}_Build_Defenses",
            comment="Periodically fortify front and flank base perimeters.",
            is_active=True,
            is_one_shot=False,
            delay_seconds=45,
            conditions=[defense_conds],
            actions=[
                _act(SkirmishActionType.SKIRMISH_BUILD_BASE_DEFENSE_FRONT),
                _act(SkirmishActionType.SKIRMISH_BUILD_BASE_DEFENSE_FLANK),
            ],
        )
    )

    # 3. Superweapon & General Powers scripts
    core_scripts.append(
        Script(
            name=f"{prefix}_Fire_{superweapon}",
            comment="Launch faction superweapon at enemy high-value target when ready.",
            is_active=True,
            is_one_shot=False,
            delay_seconds=5,
            conditions=[[_cond_power_ready(superweapon)]],
            actions=[
                _act(
                    SkirmishActionType.SKIRMISH_FIRE_SPECIAL_POWER_AT_MOST_COST,
                    [_p_side(THIS_PLAYER), _p_power(superweapon)],
                ),
            ],
        )
    )
    for gp in general_powers:
        core_scripts.append(
            Script(
                name=f"{prefix}_Fire_{gp}",
                comment="Fire general support power when ready.",
                is_active=True,
                is_one_shot=False,
                delay_seconds=10,
                conditions=[[_cond_power_ready(gp)]],
                actions=[
                    _act(
                        SkirmishActionType.SKIRMISH_FIRE_SPECIAL_POWER_AT_MOST_COST,
                        [_p_side(THIS_PLAYER), _p_power(gp)],
                    ),
                ],
            )
        )

    # 4. Upgrade research script (periodic)
    upgrade_actions = [
        _act(SkirmishActionType.AI_PLAYER_BUILD_UPGRADE, [_p_side(THIS_PLAYER), _p_upgrade(upg)])
        for upg in upgrades
    ]
    core_scripts.append(
        Script(
            name=f"{prefix}_Research_Upgrades",
            comment="Periodically research key faction upgrades when treasury allows.",
            is_active=True,
            is_one_shot=False,
            delay_seconds=60,
            conditions=[[_cond_credits_gt(1800)]],
            actions=upgrade_actions,
        )
    )

    # 5. Attack & Defense ScriptTeams + Subroutine condition/order scripts
    subroutine_scripts: List[Script] = []
    team_dicts: List[TeamDict] = []

    idle_hunt_name = f"{prefix}_Idle_Hunt"
    subroutine_scripts.append(
        Script(
            name=idle_hunt_name,
            comment="Fallback hunt order when an attack team becomes idle.",
            is_active=True,
            is_one_shot=False,
            is_subroutine=True,
            conditions=[[_cond_true()]],
            actions=[_act(SkirmishActionType.TEAM_HUNT, [_p_team(THIS_TEAM)])],
        )
    )

    idle_guard_name = f"{prefix}_Idle_GuardPerimeter"
    subroutine_scripts.append(
        Script(
            name=idle_guard_name,
            comment="Fallback guard order keeping base defense inside inner perimeter.",
            is_active=True,
            is_one_shot=False,
            is_subroutine=True,
            conditions=[[_cond_true()]],
            actions=[
                _act(
                    SkirmishActionType.TEAM_GUARD_AREA,
                    [_p_team(THIS_TEAM), _p_area(MY_INNER_PERIMETER)],
                )
            ],
        )
    )

    for ts in team_specs:
        team_name = f"{prefix}_{ts['key']}"
        cond_name = f"{team_name}_ProdCond"
        is_def = bool(ts["is_defense"])
        path_label = ts["path"]
        units: List[Tuple[str, int, int]] = list(ts["units"])  # type: ignore[arg-type]

        # Build valid teamProductionCondition subroutine (never empty!)
        conds: List[ScriptCondition] = [
            _cond_has_prereq(str(ts["prereq_obj"])),
            _cond_credits_gt(int(ts["min_credits"])),  # type: ignore[arg-type]
        ]

        if is_def:
            order_actions = [
                _act(
                    SkirmishActionType.TEAM_GUARD_AREA,
                    [_p_team(THIS_TEAM), _p_area(MY_INNER_PERIMETER)],
                )
            ]
            idle_script = idle_guard_name
        else:
            order_actions = [
                _act(
                    SkirmishActionType.SKIRMISH_FOLLOW_APPROACH_PATH,
                    [_p_team(THIS_TEAM), _p_path(str(path_label)), _p_bool(True)],
                ),
                _act(SkirmishActionType.TEAM_HUNT, [_p_team(THIS_TEAM)]),
            ]
            idle_script = idle_hunt_name

        # AIPlayer.cpp:2560/2821 runs actions on m_productionCondition when
        # teamExecutesActionsOnCreate=True, and Team.cpp runs m_scriptOnIdle.
        subroutine_scripts.append(
            Script(
                name=cond_name,
                comment=f"Production condition and launch orders for {team_name}.",
                is_active=True,
                is_one_shot=False,
                is_subroutine=True,
                delay_seconds=int(ts["delay"]),  # type: ignore[arg-type]
                conditions=[conds],
                actions=order_actions,
            )
        )

        extra: Dict[str, object] = {
            "teamDescription": f"Auto-generated skirmish team for {side}",
            "teamProductionCondition": cond_name,
            "teamExecutesActionsOnCreate": True,
            "teamOnIdleScript": idle_script,
            "teamInitialIdleFrames": 90,
            "teamAutoReinforce": False,
            "teamIsAIRecruitable": True,
            "teamIsBaseDefense": is_def,
            "teamIsPerimeterDefense": is_def,
            "teamAggressiveness": 1 if is_def else 2,
            "teamAttackCommonTarget": True,
            "teamAvoidThreats": False,
            "teamMaxInstances": int(ts["max_instances"]),  # type: ignore[arg-type]
            "teamProductionPriority": int(ts["priority"]),  # type: ignore[arg-type]
            "teamProductionPrioritySuccessIncrease": 10,
            "teamProductionPriorityFailureDecrease": 10,
        }
        for idx, (unit_name, u_min, u_max) in enumerate(units, start=1):
            if unit_name not in roster.UNIT_MAP:
                raise ValueError(f"Unknown roster unit in team {team_name}: {unit_name!r}")
            extra[f"teamUnitType{idx}"] = unit_name
            extra[f"teamUnitMinCount{idx}"] = int(u_min)
            extra[f"teamUnitMaxCount{idx}"] = int(u_max)

        team_dicts.append(
            TeamDict(
                name=team_name,
                owner=side,
                is_singleton=False,
                extra=extra,
            )
        )

    script_list = ScriptList(
        groups=[
            ScriptGroup(name=f"{prefix}_CoreAI", scripts=core_scripts, is_active=True, is_subroutine=False),
            ScriptGroup(name=f"{prefix}_TeamSubroutines", scripts=subroutine_scripts, is_active=True, is_subroutine=True),
        ]
    )
    return side, script_list, team_dicts


def build_skirmish_payload() -> Tuple[Dict[str, ScriptList], List[TeamDict]]:
    """Build complete player ScriptLists and TeamDicts for all 3 skirmish factions."""
    player_scripts: Dict[str, ScriptList] = {}
    # Match the map's per-side default teams so skirmish AI players can bind
    # their qualified default team (teamSkirmish<Side><startPos>).
    all_teams: List[TeamDict] = []
    for faction_key in roster.PLAYABLE_FACTIONS:
        side_name = str(FACTION_AI_SPECS[faction_key]["side"])
        all_teams.append(TeamDict(name=f"team{side_name}", owner=side_name, is_singleton=True))
    for faction_key in roster.PLAYABLE_FACTIONS:
        side, sl, teams = _build_faction_scripts_and_teams(faction_key)
        player_scripts[side] = sl
        all_teams.extend(teams)
    return player_scripts, all_teams


def generate_all(out_dir: Path) -> Dict[str, object]:
    """Generate MultiplayerScripts.scb and SkirmishScripts.scb into <out_dir>/Data/Scripts/."""
    out_dir = Path(out_dir)
    scripts_dir = out_dir / "Data" / "Scripts"
    scripts_dir.mkdir(parents=True, exist_ok=True)

    mp_path = scripts_dir / "MultiplayerScripts.scb"
    mp_scripts = build_default_multiplayer_scripts()
    mp_bytes = write_multiplayer_scripts_scb(mp_path, mp_scripts)

    sk_path = scripts_dir / "SkirmishScripts.scb"
    player_scripts, all_teams = build_skirmish_payload()
    sk_bytes = write_skirmish_scripts_scb(sk_path, player_scripts, all_teams)

    # Round-trip self-verification via read_scb()
    mp_parsed = read_scb(mp_bytes)
    sk_parsed = read_scb(sk_bytes)

    return {
        "multiplayer_path": str(mp_path),
        "multiplayer_size": len(mp_bytes),
        "multiplayer_script_count": len(mp_parsed["script_lists"][0].scripts),  # type: ignore[index]
        "skirmish_path": str(sk_path),
        "skirmish_size": len(sk_bytes),
        "skirmish_players": list(sk_parsed["players"]),  # type: ignore[arg-type]
        "skirmish_team_count": len(sk_parsed["teams"]),  # type: ignore[arg-type]
        "skirmish_script_lists": len(sk_parsed["script_lists"]),  # type: ignore[arg-type]
    }


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description="Generate OpenCommand: Vanguard .scb scripts.")
    parser.add_argument("--out", required=True, help="Output root directory (e.g. build/content).")
    args = parser.parse_args(argv)
    info = generate_all(Path(args.out))
    print(f"MultiplayerScripts.scb: {info['multiplayer_size']} bytes ({info['multiplayer_script_count']} scripts)")
    print(
        f"SkirmishScripts.scb: {info['skirmish_size']} bytes "
        f"(players={info['skirmish_players']}, teams={info['skirmish_team_count']})"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
