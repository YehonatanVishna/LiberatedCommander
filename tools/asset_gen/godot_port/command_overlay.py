# SPDX-License-Identifier: GPL-3.0-or-later
"""Pure function computing Godot-only command button and command-set additions.

Never touches legacy `Data/INI/CommandButton.ini` or `CommandSet.ini` files (legacy C++
`ControlBar` rejects unknown `Command =` strings via `stricmp` against `TheGuiCommandNames`).
Phase 1 `export_godot` calls this to produce Godot's `commands.data`; Phase 0 `spec_freeze.py`
runs and tests the exact same function so the exported command contract is frozen early.

Input dicts are NEVER mutated (returns fresh dicts/lists).
"""

from __future__ import annotations

import copy
from typing import Any, Dict, List

from .upgrade_effects import GODOT_EXTRA_COMMAND_BUTTONS

MAX_COMMAND_CARD_SLOTS = 18

# Syndicate command sets (in exported Godot data only) that get the Deploy EMP Mines button.
EMP_MINES_BUTTON_SETS = ("CS_SyndicateHQ", "CS_SyndicateTech")
CAPTURE_SHARED_SET = "CS_UnitCapture"


def build_godot_command_overlay(
    legacy_buttons: Dict[str, Dict[str, Any]],
    legacy_sets: Dict[str, List[str]],
    objects: Dict[str, Dict[str, Any]],
) -> Dict[str, Any]:
    buttons: Dict[str, Dict[str, Any]] = {k: copy.deepcopy(v) for k, v in legacy_buttons.items()}
    sets: Dict[str, List[str]] = {k: list(v) for k, v in legacy_sets.items()}
    overrides: Dict[str, str] = {}

    # 1. Add new Godot command buttons.
    for bname, bspec in GODOT_EXTRA_COMMAND_BUTTONS.items():
        if bname in buttons:
            raise ValueError(f"Godot extra button collides with legacy button name: {bname}")
        buttons[bname] = copy.deepcopy(bspec)

    # 2. Add Capture button to CS_UnitCapture (used exclusively by capture-capable basic infantry:
    # CoalitionAssaultTrooper, SyndicateShockTrooper, InsurgentMilitia — verified in objects).
    if CAPTURE_SHARED_SET not in sets:
        raise ValueError(f"Missing expected legacy command set {CAPTURE_SHARED_SET}")
    users_of_capture_set = sorted(
        name for name, obj in objects.items() if obj.get("command_set") == CAPTURE_SHARED_SET
    )
    non_capturers_on_capture_set = [
        n for n in users_of_capture_set if not objects[n].get("roster_meta", {}).get("can_capture", False)
    ]
    if non_capturers_on_capture_set:
        raise ValueError(
            f"{CAPTURE_SHARED_SET} also used by non-capturers {non_capturers_on_capture_set}; cannot append capture directly"
        )
    if "Command_CaptureBuilding" not in sets[CAPTURE_SHARED_SET]:
        _append_checked(sets[CAPTURE_SHARED_SET], "Command_CaptureBuilding", CAPTURE_SHARED_SET)

    # 3. Handle capture-capable units on SHARED command sets (e.g. SyndicateCyberOp on CS_UnitBasic)
    # without giving Capture button to non-capturers sharing that set: create suffixed clone set.
    all_capturers = sorted(
        name for name, obj in objects.items() if obj.get("roster_meta", {}).get("can_capture", False)
    )
    for unit_name in all_capturers:
        orig_cs = objects[unit_name].get("command_set")
        if not orig_cs:
            raise ValueError(f"can_capture unit {unit_name} has missing or empty command_set")
        if orig_cs == CAPTURE_SHARED_SET:
            continue  # Already covered by CS_UnitCapture
        if orig_cs not in sets:
            raise ValueError(f"{unit_name} references unknown command set {orig_cs}")
        shared_users = [n for n, o in objects.items() if o.get("command_set") == orig_cs]
        all_users_capturers = all(o.get("roster_meta", {}).get("can_capture", False) for o in (objects[n] for n in shared_users))
        if all_users_capturers:
            if "Command_CaptureBuilding" not in sets[orig_cs]:
                _append_checked(sets[orig_cs], "Command_CaptureBuilding", orig_cs)
        else:
            clone_name = f"{orig_cs}_Capture"
            base_clone = list(sets[orig_cs])
            if "Command_CaptureBuilding" not in base_clone:
                if len(base_clone) + 1 > MAX_COMMAND_CARD_SLOTS:
                    raise ValueError(f"Cloned set {clone_name} exceeds 18 slots")
                base_clone.append("Command_CaptureBuilding")
            if clone_name in sets and sets[clone_name] != base_clone:
                raise ValueError(f"Cloned command set name collision with different content: {clone_name}")
            sets[clone_name] = base_clone
            overrides[unit_name] = clone_name

    # 4. Add Deploy EMP Mines button to designated Syndicate command sets (exported Godot only).
    for cs_name in EMP_MINES_BUTTON_SETS:
        if cs_name not in sets:
            raise ValueError(f"Missing expected EMP Mines target command set {cs_name}")
        if "Command_DeployEMPMines" not in sets[cs_name]:
            _append_checked(sets[cs_name], "Command_DeployEMPMines", cs_name)

    # Validate final graph integrity and 18-slot HUD limit.
    for cs_name, bl in sets.items():
        if len(bl) > MAX_COMMAND_CARD_SLOTS:
            raise ValueError(f"CommandSet {cs_name} has {len(bl)} slots (>{MAX_COMMAND_CARD_SLOTS})")
        if len(set(bl)) != len(bl):
            raise ValueError(f"CommandSet {cs_name} contains duplicate buttons: {bl}")
        for b in bl:
            if b not in buttons:
                raise ValueError(f"CommandSet {cs_name} references unknown button {b}")
    for unit_name, cs_name in overrides.items():
        if cs_name not in sets:
            raise ValueError(f"Override for {unit_name} points to missing set {cs_name}")

    return {
        "command_buttons": buttons,
        "command_sets": sets,
        "object_command_set_overrides": overrides,
        "legacy_button_count": len(legacy_buttons),
        "export_button_count": len(buttons),
        "legacy_set_count": len(legacy_sets),
        "export_set_count": len(sets),
    }


def _append_checked(slots: List[str], button: str, set_name: str) -> None:
    if len(slots) >= MAX_COMMAND_CARD_SLOTS:
        raise ValueError(f"CommandSet {set_name} full ({MAX_COMMAND_CARD_SLOTS} slots), cannot add {button}")
    slots.append(button)
