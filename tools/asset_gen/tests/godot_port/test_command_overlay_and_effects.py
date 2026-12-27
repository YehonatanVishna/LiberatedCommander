# SPDX-License-Identifier: GPL-3.0-or-later
"""Tests for upgrade effect tables, curated power parameters, and Godot command overlay."""

from __future__ import annotations

import copy
import re
import unittest
from unittest import mock

from tools.asset_gen.godot_port.command_overlay import build_godot_command_overlay
from tools.asset_gen.godot_port import power_params
from tools.asset_gen.godot_port.upgrade_effects import (
    CAPTURE_PARAMS,
    GODOT_EXTRA_STRINGS,
    PASSIVE_SCIENCE_EFFECTS,
    TRUTHFUL_DESC_OVERRIDES,
    UPGRADE_EFFECTS,
)
from tools.asset_gen import spec_freeze, roster

FORBIDDEN_BRAND_RE = re.compile(
    r"(Command\s*&\s*Conquer|\bC&C\b|\bGenerals\b|Zero\s+Hour|Electronic\s+Arts|\bEA\s+Games\b)",
    re.IGNORECASE,
)

VALID_EFFECT_KINDS = {
    "unlock_capture",
    "auto_deposit_bonus",
    "damage_type_resist",
    "damage_taken_mult",
    "emp_mines_deploy",
    "cohesion_aura",
    "damage_type_bonus",
    "worker_speed_and_capacity",
    "out_of_combat_regen",
    "radar",
}


class UpgradeAndPowerTableTests(unittest.TestCase):
    def assert_trademark_free(self, label: str, text: str):
        self.assertIsInstance(text, str)
        self.assertTrue(text.strip(), f"{label} empty text")
        self.assertIsNone(FORBIDDEN_BRAND_RE.search(text), f"{label} contains forbidden trademark: {text}")

    def test_all_14_upgrades_have_valid_effects_prereqs_and_trademark_free_desc(self):
        self.assertEqual(len(UPGRADE_EFFECTS), 14)
        self.assertEqual(set(UPGRADE_EFFECTS.keys()), {u.name for u in roster.UPGRADES})
        for uname, spec in UPGRADE_EFFECTS.items():
            self.assertIn(spec["kind"], VALID_EFFECT_KINDS, f"{uname} unknown effect kind")
            prereq = spec["prereq"]
            if prereq is not None:
                self.assertIn(prereq, UPGRADE_EFFECTS)
                self.assertNotEqual(prereq, uname)
            self.assert_trademark_free(uname, spec["truthful_desc"])
        self.assertEqual(UPGRADE_EFFECTS["Upgrade_Fanaticism"]["prereq"], "Upgrade_Nationalism")
        # Radar upgrades present and marked radar.
        self.assertEqual(UPGRADE_EFFECTS["Upgrade_CoalitionRadar"]["kind"], "radar")
        # HAZMAT parameters exact.
        hz = UPGRADE_EFFECTS["Upgrade_AmericaChemicalSuits"]["params"]
        self.assertEqual(hz["armor_override"]["POISON"], "0")
        self.assertEqual(hz["damage_mult"]["FLAME"], "0.5")
        # EMP mines timing exact.
        emp = UPGRADE_EFFECTS["Upgrade_ChinaEMPMines"]["params"]
        self.assertEqual(emp["ability_cooldown_ticks"], 2700)
        self.assertEqual(emp["emp_ticks"], 150)
        self.assertEqual(CAPTURE_PARAMS["channel_ticks"], 450)
        # Junk Repair out-of-combat timer resets on BOTH damage taken and firing a weapon.
        jr = UPGRADE_EFFECTS["Upgrade_InsurgentJunkRepair"]["params"]
        self.assertEqual(jr["out_of_combat_delay_ticks"], 150)
        self.assertEqual(jr["regen_bps_per_second"], 200)
        self.assertIs(jr["reset_on_weapon_fire"], True)
        self.assertIs(jr["reset_on_damage_taken"], True)
        self.assertIn("firing a weapon", UPGRADE_EFFECTS["Upgrade_InsurgentJunkRepair"]["truthful_desc"])

    def test_all_strings_and_descs_trademark_free(self):
        for label, d in (
            ("PASSIVE_SCIENCE_EFFECTS", {k: v["truthful_desc"] for k, v in PASSIVE_SCIENCE_EFFECTS.items()}),
            ("UPGRADE_EFFECTS", {k: v["truthful_desc"] for k, v in UPGRADE_EFFECTS.items()}),
            ("POWER_EFFECT_PARAMS", {k: v["truthful_desc"] for k, v in power_params.POWER_EFFECT_PARAMS.items()}),
            ("GODOT_EXTRA_STRINGS", GODOT_EXTRA_STRINGS),
            ("TRUTHFUL_DESC_OVERRIDES", TRUTHFUL_DESC_OVERRIDES),
        ):
            for k, txt in d.items():
                self.assert_trademark_free(f"{label}:{k}", txt)

    def test_power_params_validation_passes_and_catches_cursor_overflow(self):
        powers_ini = spec_freeze.build_ini_spec()["powers"]
        self.assertEqual(len(powers_ini), 11)
        self.assertEqual(power_params.validate_power_params(powers_ini), [])
        # Every superweapon has public timer and no required science; general powers opposite.
        for pname, pinfo in powers_ini.items():
            self.assertGreater(pinfo["reload_ticks"], 0)
            if pinfo["public_timer"]:
                self.assertIsNone(pinfo["required_science"])
            else:
                self.assertIsNotNone(pinfo["required_science"])

        with mock.patch.dict(power_params.POWER_EFFECT_PARAMS["SP_RocketBarrage"], {"spread_radius": "200"}):
            errs = power_params.validate_power_params(powers_ini)
            self.assertTrue(any("exceeds cursor radius" in e for e in errs), errs)

    def test_power_schedule_rules_exported_and_nonempty(self):
        rules = power_params.POWER_SCHEDULE_RULES
        self.assertEqual(
            set(rules.keys()),
            {"salvo_spawn_ticks", "periodic_pulses", "airstrike_bombs", "missile_impact_tick"},
        )
        for key, text in rules.items():
            self.assertIsInstance(text, str, key)
            self.assertTrue(text.strip(), key)
        self.assertIn("range(N)", rules["salvo_spawn_ticks"])
        self.assertIn("range(num_pulses)", rules["periodic_pulses"])
        self.assertIn("range(B)", rules["airstrike_bombs"])
        self.assertIn("cast + 180 ticks", rules["missile_impact_tick"])

    def test_minefield_single_canonical_radius_and_bad_radius_returns_errors(self):
        powers_ini = spec_freeze.build_ini_spec()["powers"]
        mines = power_params.POWER_EFFECT_PARAMS["SP_SyndicateMines"]
        self.assertNotIn("spread_radius", mines)
        self.assertEqual(mines["max_mine_site_radius"], "68")
        for bad, needle in (("200", "exceeds cursor radius"), ("-5", "must be > 0")):
            with mock.patch.dict(mines, {"max_mine_site_radius": bad}):
                errs = power_params.validate_power_params(powers_ini)
                self.assertIsInstance(errs, list)
                self.assertTrue(any(needle in e for e in errs), (bad, errs))

    def test_validator_rejects_nonpositive_ticks_before_division(self):
        powers_ini = spec_freeze.build_ini_spec()["powers"]
        cases = [
            ("SP_InsurgentRepair", {"pulse_interval_ticks": 0}, "must be > 0"),
            ("SP_InsurgentRepair", {"duration_ticks": 0}, "must be > 0"),
            ("SP_InsurgentRepair", {"pulse_interval_ticks": "15"}, "integer tick count"),
            ("SP_OrbitalBeam", {"pulse_interval_ticks": -5}, "must be > 0"),
            ("SP_RocketBarrage", {"start_delay_ticks": -1}, "must be >= 0"),
        ]
        for pname, patch, needle in cases:
            with mock.patch.dict(power_params.POWER_EFFECT_PARAMS[pname], patch):
                errs = power_params.validate_power_params(powers_ini)
                self.assertIsInstance(errs, list)
                self.assertTrue(any(needle in e for e in errs), (pname, patch, errs))
        # Non-divisible duration/interval must be reported, never silently accepted or crash.
        for pname in ("SP_InsurgentRepair", "SP_OrbitalBeam"):
            with mock.patch.dict(power_params.POWER_EFFECT_PARAMS[pname], {"duration_ticks": 305}):
                errs = power_params.validate_power_params(powers_ini)
                self.assertTrue(any("must be divisible" in e and "305" in e for e in errs), (pname, errs))

    def test_validator_airstrike_requires_at_least_two_bombs(self):
        powers_ini = spec_freeze.build_ini_spec()["powers"]
        with mock.patch.dict(power_params.POWER_EFFECT_PARAMS["SP_CoalitionAirstrike"], {"bombs_per_jet": 1}):
            errs = power_params.validate_power_params(powers_ini)
            self.assertTrue(any("bombs_per_jet must be >= 2" in e for e in errs), errs)

    def test_validator_desc_sync_catches_pulse_and_heal_totals(self):
        powers_ini = spec_freeze.build_ini_spec()["powers"]
        self.assertEqual(power_params.validate_power_params(powers_ini), [])
        # Beam: 450 ticks / 15 = 30 pulses but desc still says 20.
        with mock.patch.dict(power_params.POWER_EFFECT_PARAMS["SP_OrbitalBeam"], {"duration_ticks": 450}):
            errs = power_params.validate_power_params(powers_ini)
            self.assertTrue(any("truthful_desc missing pulse count 30" in e for e in errs), errs)
        # Repair: heal_per_pulse change breaks total heal + desc totals.
        with mock.patch.dict(power_params.POWER_EFFECT_PARAMS["SP_InsurgentRepair"], {"heal_per_pulse": 41}):
            errs = power_params.validate_power_params(powers_ini)
            self.assertTrue(any("total heal 410" in e for e in errs), errs)
            self.assertTrue(any("missing total_heal 410" in e for e in errs), errs)
        # Rocket/artillery intervals must appear in truthful_desc.
        with mock.patch.dict(power_params.POWER_EFFECT_PARAMS["SP_RocketBarrage"], {"interval_ticks": 10}):
            errs = power_params.validate_power_params(powers_ini)
            self.assertTrue(any("truthful_desc missing interval_ticks 10" in e for e in errs), errs)
        with mock.patch.dict(power_params.POWER_EFFECT_PARAMS["SP_SyndicateArtillery"], {"interval_ticks": 12}):
            errs = power_params.validate_power_params(powers_ini)
            self.assertTrue(any("truthful_desc missing interval_ticks 12" in e for e in errs), errs)


class CommandOverlayTests(unittest.TestCase):
    def test_overlay_pure_immutable_and_complete(self):
        ini = spec_freeze.build_ini_spec()
        legacy_buttons = ini["command_buttons"]
        legacy_sets = ini["command_sets"]
        objects = ini["objects"]

        buttons_snap = copy.deepcopy(legacy_buttons)
        sets_snap = copy.deepcopy(legacy_sets)

        out = build_godot_command_overlay(legacy_buttons, legacy_sets, objects)

        # Inputs never mutated.
        self.assertEqual(legacy_buttons, buttons_snap)
        self.assertEqual(legacy_sets, sets_snap)

        self.assertEqual(out["legacy_button_count"], 123)
        self.assertEqual(out["export_button_count"], 125)  # + Capture + DeployEMP
        self.assertIn("Command_CaptureBuilding", out["command_sets"]["CS_UnitCapture"])
        # Legacy CS_UnitBasic must NOT gain Capture button for non-capturers.
        self.assertNotIn("Command_CaptureBuilding", out["command_sets"]["CS_UnitBasic"])
        # SyndicateCyberOp (can_capture on CS_UnitBasic) gets a cloned command set with Capture.
        overrides = out["object_command_set_overrides"]
        self.assertIn("SyndicateCyberOp", overrides)
        cyber_set = overrides["SyndicateCyberOp"]
        self.assertEqual(cyber_set, "CS_UnitBasic_Capture")
        self.assertIn("Command_CaptureBuilding", out["command_sets"][cyber_set])
        # Base buttons of CyberOp preserved (AttackMove, Guard, Stop present).
        for b in legacy_sets["CS_UnitBasic"]:
            self.assertIn(b, out["command_sets"][cyber_set])

        self.assertIn("Command_DeployEMPMines", out["command_sets"]["CS_SyndicateHQ"])
        for cs_name, slots in out["command_sets"].items():
            self.assertLessEqual(len(slots), 18, cs_name)
            self.assertEqual(len(slots), len(set(slots)), f"duplicate slot buttons in {cs_name}")

        # All 14 upgrades still purchasable in overlaid sets.
        for up in roster.UPGRADES:
            bname = f"CB_Upg_{up.name}"
            self.assertTrue(any(bname in slots for slots in out["command_sets"].values()), up.name)

    def test_overlay_rejects_capturer_with_missing_or_empty_command_set(self):
        ini = spec_freeze.build_ini_spec()
        for bad in (None, ""):
            objects = copy.deepcopy(ini["objects"])
            objects["SyndicateCyberOp"]["command_set"] = bad
            with self.assertRaisesRegex(ValueError, r"SyndicateCyberOp.*missing or empty command_set"):
                build_godot_command_overlay(ini["command_buttons"], ini["command_sets"], objects)


if __name__ == "__main__":
    unittest.main()
