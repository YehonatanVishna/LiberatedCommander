# SPDX-License-Identifier: GPL-3.0-or-later
"""Self-contained pure-stdlib tests for INC-P1-C (`data_tables.py`).

Zero skips, zero Pillow dependency, temp dirs only (never relies on pre-existing `build/`).
"""

from __future__ import annotations

import copy
import decimal
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from tools.asset_gen.export_godot import data_tables
from tools.asset_gen.models import gen_models
from tools.asset_gen.ui import gen_strings

REPO_ROOT = Path(__file__).resolve().parents[4]

CANONICAL_DATA_FILENAME_RE = re.compile(r"[a-z0-9_][a-z0-9_-]*\.data")
RESERVED_STEMS = (
    {"con", "prn", "aux", "nul"}
    | {f"com{i}" for i in range(1, 10)}
    | {f"lpt{i}" for i in range(1, 10)}
)


def _tree_sha256_map(root: Path) -> dict[str, str]:
    return {
        p.relative_to(root).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
        for p in sorted(root.rglob("*"))
        if p.is_file()
    }


def _default_inis() -> dict[str, str]:
    return data_tables._default_ini_files()  # noqa: SLF001


class DataTablesExporterTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls._w3d_tmp = tempfile.TemporaryDirectory(prefix="lc_dt_test_w3d_")
        w3d_root = Path(cls._w3d_tmp.name)
        gen_models.generate_all(w3d_root)
        cls.w3d_dir = w3d_root / "Art" / "W3D"

    @classmethod
    def tearDownClass(cls) -> None:
        cls._w3d_tmp.cleanup()

    def test_full_15_table_export_determinism_and_schemas(self):
        with tempfile.TemporaryDirectory(prefix="lc_dt_exp_") as td:
            root = Path(td)
            out_a = root / "a"
            out_b = root / "b"
            out_auto = root / "auto"

            man_a = data_tables.export_data_tables(out_a, w3d_dir=self.w3d_dir)
            man_b = data_tables.export_data_tables(out_b, w3d_dir=self.w3d_dir)
            # Also exercise w3d_dir=None fallback (generates into internal temp dir).
            man_auto = data_tables.export_data_tables(out_auto)

            self.assertEqual(man_a["files_count"], 15)
            self.assertEqual(man_a, man_b)
            self.assertEqual(man_a, man_auto)
            self.assertEqual(_tree_sha256_map(out_a), _tree_sha256_map(out_b))
            self.assertEqual(_tree_sha256_map(out_a), _tree_sha256_map(out_auto))
            self.assertEqual(sorted(p.name for p in out_a.iterdir()), list(data_tables.DATA_TABLE_FILENAMES))

            loaded: dict[str, dict] = {}
            for fname in data_tables.DATA_TABLE_FILENAMES:
                self.assertRegex(fname, CANONICAL_DATA_FILENAME_RE)
                self.assertNotIn(fname[:-5], RESERVED_STEMS)
                raw = (out_a / fname).read_bytes()
                self.assertNotIn(b"\r", raw, fname)
                self.assertIsNone(data_tables.FORBIDDEN_TRADEMARK_RE.search(raw.decode("utf-8")), fname)
                doc = json.loads(raw.decode("utf-8"))
                self.assertEqual(doc["schema_version"], 1)
                loaded[fname] = doc

            # objects.data invariants
            objs = loaded["objects.data"]["objects"]
            self.assertEqual(len(objs), 92)
            spawnable = {k: v for k, v in objs.items() if k != "DefaultThingTemplate"}
            self.assertEqual(len(spawnable), 91)
            self.assertEqual(sum(1 for o in spawnable.values() if o["weapon_mount"]["has_turret"]), 23)
            self.assertEqual(sum(1 for o in spawnable.values() if o["weapon_mount"]["barrel_count"] > 0), 38)
            self.assertTrue(objs["InsurgentWorker"]["can_build"])
            self.assertEqual(objs["InsurgentWorker"]["harvest_boxes"], 2)
            self.assertEqual(objs["InsurgentWorker"]["max_boxes"], 2)
            self.assertEqual(objs["CoalitionSupplyVTOL"]["harvest_boxes"], 6)
            self.assertEqual(objs["SyndicateSupplyTruck"]["harvest_boxes"], 3)
            self.assertIn("SUPPLY_SOURCE", objs["SupplyDock"]["kind_of"])
            self.assertEqual(objs["SupplyDock"]["supply_source_boxes"], 200)
            self.assertEqual(objs["SyndicateCyberOp"]["command_set"], "CS_UnitBasic_Capture")
            capturers = sorted(k for k, v in objs.items() if v["can_capture"])
            self.assertEqual(
                capturers,
                ["CoalitionAssaultTrooper", "InsurgentMilitia", "SyndicateCyberOp", "SyndicateShockTrooper"],
            )
            self.assertTrue(objs["CoalitionAmbulance"]["heal_aura"]["active_in_port"])
            self.assertTrue(objs["TechHospital"]["heal_aura"]["active_in_port"])
            self.assertIsNotNone(objs["InsurgentDemoTrap"]["demo_trap"])
            self.assertEqual(objs["TechOilDerrick"]["auto_deposit"]["amount"], 20)
            # Geometry read from top-level Geometry* fields (non-zero!).
            self.assertEqual(
                objs["CoalitionMBT"]["geometry"],
                {"height": "12", "major_radius": "15", "minor_radius": "11.2", "shape": "BOX"},
            )
            self.assertEqual(
                objs["SupplyDock"]["geometry"],
                {"height": "26", "major_radius": "38", "minor_radius": "38", "shape": "BOX"},
            )
            # Top-level Locomotor = SET_NORMAL <name> parsed directly from INI.
            self.assertEqual(objs["InsurgentWorker"]["locomotor"], "LocoInfantry")
            self.assertEqual(objs["CoalitionMBT"]["locomotor"], "LocoTank")
            # Weapon mount coordinates & production offsets & containment & death_fx/physics/lifetime.
            mbt_muzzle = objs["CoalitionMBT"]["weapon_mount"]["muzzle_pivots"][0]
            self.assertEqual(len(mbt_muzzle["offset_sage"]), 3)
            self.assertEqual(len(mbt_muzzle["offset_godot"]), 3)
            self.assertEqual(mbt_muzzle["offset_godot"][0], mbt_muzzle["offset_sage"][0])
            self.assertEqual(mbt_muzzle["offset_godot"][1], mbt_muzzle["offset_sage"][2])
            self.assertEqual(
                decimal.Decimal(mbt_muzzle["offset_godot"][2]),
                -decimal.Decimal(mbt_muzzle["offset_sage"][1]),
            )
            self.assertIsNotNone(objs["CoalitionBarracks"]["production"])
            self.assertEqual(objs["CoalitionBarracks"]["production"]["max_queue"], 9)
            self.assertNotEqual(objs["CoalitionBarracks"]["production"]["exit_offset"], ["0", "0", "0"])
            self.assertEqual(objs["CoalitionFireBase"]["garrison_max"], 5)
            self.assertEqual(objs["SyndicateTroopCrawler"]["transport_slots"], 8)
            self.assertTrue(objs["CoalitionMBT"]["death_fx"])
            self.assertEqual(objs["GenericDebris"]["physics_mass"], "50")
            self.assertGreater(objs["GenericDebris"]["lifetime_ticks"], 0)

            # weapons / armor / locomotors (check snake_case ZAxisBehavior!)
            self.assertEqual(len(loaded["weapons.data"]["weapons"]), 35)
            self.assertEqual(len(loaded["armor.data"]["armors"]), 10)
            self.assertEqual(len(loaded["armor.data"]["damage_types"]), 9)
            self.assertEqual(len(loaded["armor.data"]["armors"]["ArmorDefault"]["resolved_multipliers"]), 9)
            locos = loaded["locomotors.data"]["locomotors"]
            self.assertEqual(len(locos), 7)
            self.assertIn("z_axis_behavior", locos["LocoTank"])
            self.assertNotIn("zaxis_behavior", locos["LocoTank"])
            self.assertEqual(locos["LocoTank"]["z_axis_behavior"], "NO_Z_MOTIVE_FORCE")
            self.assertEqual(locos["LocoJet"]["preferred_height"], "110")

            # upgrades / sciences / powers
            upgrades = loaded["upgrades.data"]["upgrades"]
            self.assertEqual(len(upgrades), 14)
            self.assertEqual(upgrades["Upgrade_Fanaticism"]["prereq"], "Upgrade_Nationalism")
            for u in upgrades.values():
                self.assertTrue(u["effect"]["kind"])
                self.assertTrue(u["purchase_sites"]["buildings"])

            sciences = loaded["sciences.data"]["sciences"]
            self.assertEqual(len(sciences), 12)
            grantables = [s for s in sciences.values() if s["is_grantable"]]
            self.assertEqual(len(grantables), 9)
            self.assertEqual(sciences["SCIENCE_INS_BOUNTY"]["cameo"], "Cam_SH_Crate")
            self.assertEqual(sciences["SCIENCE_INS_BOUNTY"]["faction_side"], "GLA")
            self.assertEqual(sciences["SCIENCE_COA_RECON"]["faction_side"], "America")
            self.assertEqual(sciences["SCIENCE_SYN_EMP"]["faction_side"], "China")
            self.assertIsNotNone(sciences["SCIENCE_INS_BOUNTY"]["passive_effect"])
            self.assertIsNone(sciences["SCIENCE_INS_BOUNTY"]["mapped_power"])

            powers = loaded["powers.data"]["powers"]
            self.assertEqual(len(powers), 11)
            self.assertEqual(powers["SP_OrbitalBeam"]["provider_building"], "CoalitionOrbitalBeam")
            self.assertEqual(powers["SP_BallisticMissile"]["provider_building"], "SyndicateBallisticSilo")
            self.assertEqual(powers["SP_RocketBarrage"]["provider_building"], "InsurgentRocketSilo")

            # ocl / fx / commands / factions / ai / gamedata / input / strings
            self.assertEqual(len(loaded["ocl.data"]["ocls"]), 4)
            self.assertEqual(len(loaded["fx.data"]["fx_lists"]), 12)
            self.assertEqual(len(loaded["fx.data"]["particle_systems"]), 19)
            self.assertEqual(loaded["fx.data"]["damage_fx"]["name"], "DefaultDamageFX")

            cmds = loaded["commands.data"]
            self.assertEqual(len(cmds["command_buttons"]), 125)
            self.assertEqual(len(cmds["command_sets"]), 41)
            self.assertIn("Command_CaptureBuilding", cmds["command_buttons"])
            self.assertIn("Command_DeployEMPMines", cmds["command_buttons"])
            self.assertEqual(cmds["command_buttons"]["Command_CaptureBuilding"]["ui_kind"], "Capture")
            self.assertEqual(cmds["command_buttons"]["Command_DeployEMPMines"]["ui_kind"], "DeployEMPMines")
            self.assertIn("Command_DeployEMPMines", cmds["command_sets"]["CS_SyndicateHQ"])
            self.assertIn("Command_DeployEMPMines", cmds["command_sets"]["CS_SyndicateTech"])
            self.assertEqual(cmds["object_command_set_overrides"], {"SyndicateCyberOp": "CS_UnitBasic_Capture"})

            factions = loaded["factions.data"]
            self.assertEqual(len(factions["factions"]), 3)
            self.assertEqual(factions["default_starting_money"], 10000)
            self.assertFalse(factions["factions"]["GLA"]["uses_power"])
            self.assertTrue(factions["factions"]["America"]["uses_power"])
            self.assertEqual(len(factions["factions"]["America"]["grantable_sciences"]), 3)
            self.assertEqual(factions["factions"]["America"]["initial_science_purchase_points"], 2)
            self.assertEqual(len(factions["campaigns"]), 3)

            ai = loaded["ai_profiles.data"]["factions"]
            self.assertEqual(set(ai.keys()), {"America", "China", "GLA"})
            self.assertEqual(ai["America"]["upgrade_priorities"][0], "Upgrade_CoalitionRadar")
            self.assertEqual(ai["China"]["upgrade_priorities"][0], "Upgrade_SyndicateRadar")
            self.assertEqual(ai["GLA"]["upgrade_priorities"][0], "Upgrade_InsurgentRadar")
            self.assertEqual(len(ai["America"]["teams"]), 5)

            gd = loaded["gamedata.data"]
            self.assertEqual(gd["timing"]["logic_ticks_per_second"], 30)
            self.assertEqual(gd["camera"]["initial_height"], "380")
            self.assertEqual(len(gd["ranks"]), 5)
            self.assertGreater(len(gd["credits"]["lines"]), 5)
            self.assertEqual(gd["credits"]["lines"][0], {"style": "TITLE", "text": "LIBERATEDCOMMANDER"})
            self.assertEqual(gd["credits"]["lines"][1], {"style": "BLANK", "text": ""})
            self.assertEqual(loaded["fx.data"]["damage_fx"]["amount_for_major_fx"]["DEFAULT"], 50)

            inp = loaded["input_defaults.data"]
            self.assertEqual(len(inp["actions"]), 63)
            self.assertTrue(inp["default_use_alternate_mouse"])
            self.assertEqual(inp["drag_tolerance_px"], 8)
            seen_combos = set()
            for act_name, blist in inp["actions"].items():
                for b in blist:
                    combo = (b["key"], b["mods"])
                    self.assertNotIn(combo, seen_combos, f"duplicate binding on {act_name}")
                    seen_combos.add(combo)

            strs = loaded["strings_en.data"]["strings"]
            for skey, sval in strs.items():
                self.assertIsNone(data_tables.FORBIDDEN_VALUE_TRADEMARK_RE.search(sval), skey)
            self.assertNotIn("GUI:Command&ConquerGenerals", strs)
            self.assertIn("GUI:CaptureBuilding", strs)
            self.assertIn("GUI:DeployEMPMines", strs)
            self.assertEqual(
                strs["OBJECT:InsurgentSupplyStash_DESC"],
                "Collects supplies delivered by Workers and trains additional Labor Workers.",
            )

    def test_negative_and_security_rejections_zero_partial_writes(self):
        base_tables = data_tables.build_all_data_tables(w3d_dir=self.w3d_dir)

        # Unknown CommandButton.Command in INI
        bad_cmd_inis = _default_inis()
        bad_cmd_inis["Data/INI/CommandButton.ini"] = bad_cmd_inis["Data/INI/CommandButton.ini"].replace(
            "Command = STOP", "Command = BOGUS_CMD", 1
        )
        with tempfile.TemporaryDirectory() as td:
            out_dir = Path(td) / "out"
            with self.assertRaises(data_tables.DataTablesExportError):
                data_tables.export_data_tables(out_dir, w3d_dir=self.w3d_dir, ini_files=bad_cmd_inis)
            self.assertFalse(out_dir.exists())

        # Broken cross-references in validate_data_tables
        mutations = [
            lambda t: t["objects.data"]["objects"]["CoalitionMBT"]["weapon_slots"].__setitem__("PRIMARY", "Wep_Nope"),
            lambda t: t["objects.data"]["objects"]["CoalitionMBT"].__setitem__("armor", "ArmorNope"),
            lambda t: t["ocl.data"]["ocls"]["OCL_AmbushInsurgents"]["entries"][0]["object_names"].append("NoSuchUnit"),
            lambda t: t["fx.data"]["fx_lists"]["FX_BulletFire"]["particle_systems"].append("PS_Missing"),
            lambda t: t["fx.data"]["damage_fx"]["major_fx"].__setitem__("DEFAULT", "FX_Nope"),
            lambda t: t["upgrades.data"]["upgrades"]["Upgrade_Fanaticism"].__setitem__("prereq", "Upgrade_Missing"),
            lambda t: t["sciences.data"]["sciences"]["SCIENCE_INS_BOUNTY"].__setitem__("passive_effect", None),
            lambda t: t["sciences.data"]["sciences"]["SCIENCE_INS_BOUNTY"].__setitem__("faction_side", None),
            lambda t: t["commands.data"]["object_command_set_overrides"].__setitem__("NoSuchObj", "NoSuchSet"),
            lambda t: t["commands.data"]["command_buttons"]["Command_Stop"].__setitem__("ui_kind", "Sell"),
            lambda t: t["factions.data"].__setitem__("default_starting_money", 5000),
            lambda t: t["powers.data"]["powers"]["SP_OrbitalBeam"].__setitem__("required_science", ""),
            lambda t: t["powers.data"]["powers"]["SP_SyndicateMines"]["power_params"].__setitem__("emp_ticks", False),
            lambda t: t["armor.data"]["damage_types"].append("DEFAULT"),
            lambda t: t["weapons.data"]["weapons"]["VehicleCrashesIntoBuildingWeapon"].__setitem__("projectile_object", ""),
            lambda t: t["strings_en.data"]["strings"].pop("GUI:CaptureBuilding"),
            lambda t: t["input_defaults.data"]["actions"]["guard"].__setitem__(0, {"key": "S", "mods": ""}),
            lambda t: t["objects.data"].__setitem__("schema_version", True),
            lambda t: t["objects.data"].__setitem__("objects", None),
            lambda t: t["weapons.data"].__setitem__("weapons", None),
            lambda t: t["strings_en.data"].__setitem__("locale", "Command and Conquer"),
            lambda t: t["powers.data"]["powers"]["SP_OrbitalBeam"]["power_params"].__setitem__("sweep_half_extent", "9999"),
            lambda t: t["powers.data"]["powers"]["SP_OrbitalBeam"]["power_params"].__setitem__("duration_ticks", 0),
            lambda t: t["powers.data"]["powers"]["SP_CoalitionRecon"].__setitem__("required_science", None),
            lambda t: t["upgrades.data"]["upgrades"]["Upgrade_CoalitionRadar"]["purchase_sites"].__setitem__("button", "Command_Stop"),
            lambda t: t["factions.data"]["starting_money_choices"][0].__setitem__("default", True),
            lambda t: t["ai_profiles.data"]["factions"].pop("GLA"),
            lambda t: t["gamedata.data"]["ranks"].pop(1),
            lambda t: t["factions.data"]["campaigns"][0].__setitem__("id", "China"),
            lambda t: t["factions.data"]["campaigns"][0]["missions"][0].__setitem__("map_id", "../evil"),
            lambda t: (
                t["input_defaults.data"]["actions"]["guard"].__setitem__(0, {"key": "0", "mods": "SHIFT+CTRL"}),
                t["input_defaults.data"]["actions"]["attack_move"].__setitem__(0, {"key": "0", "mods": "CTRL+SHIFT"}),
            ),
        ]
        for idx, mutate in enumerate(mutations):
            clone = copy.deepcopy(base_tables)
            mutate(clone)
            with self.assertRaises(data_tables.DataTablesExportError, msg=f"mutation {idx}"):
                data_tables.validate_data_tables(clone)

        # Top-level Locomotor override is honored (and invalid override fails validation)
        bad_loco_inis = _default_inis()
        orig_coa = bad_loco_inis["Data/INI/Object/Coalition.ini"]
        mut_coa = orig_coa.replace("Locomotor = SET_NORMAL LocoTank", "Locomotor = SET_NORMAL BogusLoco", 1)
        self.assertNotEqual(mut_coa, orig_coa)
        bad_loco_inis["Data/INI/Object/Coalition.ini"] = mut_coa
        with self.assertRaises(data_tables.DataTablesExportError):
            data_tables.build_all_data_tables(w3d_dir=self.w3d_dir, ini_files=bad_loco_inis)

        # GameData.ini overrides Default/GameData.ini; Rank 1 SPP flows into factions.data
        ov_inis = _default_inis()
        ov_inis["Data/INI/GameData.ini"] = ov_inis["Data/INI/GameData.ini"].replace(
            "MaxCameraHeight = 380.0", "MaxCameraHeight = 420.0"
        )
        ov_inis["Data/INI/Rank.ini"] = ov_inis["Data/INI/Rank.ini"].replace(
            "SciencePurchasePointsGranted = 1", "SciencePurchasePointsGranted = 2", 1
        )
        ov_tables = data_tables.build_all_data_tables(w3d_dir=self.w3d_dir, ini_files=ov_inis)
        self.assertEqual(ov_tables["gamedata.data"]["camera"]["max_height"], "420")
        self.assertEqual(ov_tables["factions.data"]["factions"]["America"]["initial_science_purchase_points"], 3)

        # Credits.ini quoted semicolon preserved; missing and unclosed End rejected
        cr_inis = _default_inis()
        cr_inis["Data/INI/Credits.ini"] = cr_inis["Data/INI/Credits.ini"].replace(
            'Text = "LIBERATEDCOMMANDER"', 'Text = "A; B"'
        )
        cr_tables = data_tables.build_all_data_tables(w3d_dir=self.w3d_dir, ini_files=cr_inis)
        self.assertEqual(cr_tables["gamedata.data"]["credits"]["lines"][0]["text"], "A; B")
        no_cr_inis = _default_inis()
        del no_cr_inis["Data/INI/Credits.ini"]
        with self.assertRaises(data_tables.DataTablesExportError):
            data_tables.build_all_data_tables(w3d_dir=self.w3d_dir, ini_files=no_cr_inis)
        unclosed_cr = _default_inis()
        unclosed_cr["Data/INI/Credits.ini"] = unclosed_cr["Data/INI/Credits.ini"].rsplit("End", 1)[0]
        with self.assertRaises(data_tables.DataTablesExportError):
            data_tables.build_all_data_tables(w3d_dir=self.w3d_dir, ini_files=unclosed_cr)

        # Negative numerics rejected (Upgrade.BuildTime, Armor %, Weapon damage)
        for key, old, new in (
            ("Data/INI/Upgrade.ini", "BuildTime = 10.0", "BuildTime = -5.0"),
            ("Data/INI/Armor.ini", "DEFAULT 100%", "DEFAULT -50%"),
            ("Data/INI/Weapon.ini", "PrimaryDamage = 80", "PrimaryDamage = -1.0"),
        ):
            neg_inis = _default_inis()
            mut = neg_inis[key].replace(old, new, 1)
            self.assertNotEqual(mut, neg_inis[key])
            neg_inis[key] = mut
            with self.assertRaises(data_tables.DataTablesExportError):
                data_tables.build_all_data_tables(w3d_dir=self.w3d_dir, ini_files=neg_inis)

        # Reordered DefaultProductionExitUpdate before ProductionUpdate preserves offsets
        reord_inis = _default_inis()
        coa_txt = reord_inis["Data/INI/Object/Coalition.ini"]
        m_prod = re.search(r"(  Behavior = ProductionUpdate ModuleTag_\d+\n.*?  End\n)(  Behavior = DefaultProductionExitUpdate ModuleTag_\d+\n.*?  End\n)", coa_txt, re.S)
        self.assertIsNotNone(m_prod)
        reord_inis["Data/INI/Object/Coalition.ini"] = coa_txt.replace(m_prod.group(0), m_prod.group(2) + m_prod.group(1), 1)
        reord_tables = data_tables.build_all_data_tables(w3d_dir=self.w3d_dir, ini_files=reord_inis)
        self.assertEqual(
            reord_tables["objects.data"]["objects"]["CoalitionCommandHQ"]["production"],
            base_tables["objects.data"]["objects"]["CoalitionCommandHQ"]["production"],
        )

        # Case-variant duplicate keys in GameData.ini rejected
        dup_gd_inis = _default_inis()
        orig_gd = dup_gd_inis["Data/INI/GameData.ini"]
        mut_gd = orig_gd.replace(
            "MaxCameraHeight = 380.0", "MaxCameraHeight = 380.0\n  maxcameraheight = 999.0", 1
        )
        self.assertNotEqual(mut_gd, orig_gd)
        dup_gd_inis["Data/INI/GameData.ini"] = mut_gd
        with self.assertRaises(data_tables.DataTablesExportError):
            data_tables.build_all_data_tables(w3d_dir=self.w3d_dir, ini_files=dup_gd_inis)

        # Credits.ini non-str, trailing second block, unknown key, bad style, unclosed quote
        bad_cr_non_str = _default_inis()
        bad_cr_non_str["Data/INI/Credits.ini"] = 123  # type: ignore[assignment]
        with self.assertRaises(data_tables.DataTablesExportError):
            data_tables.build_all_data_tables(w3d_dir=self.w3d_dir, ini_files=bad_cr_non_str)
        for suffix in (
            '\nCredits\n  Text = "EVIL"\n',
            '\nGARBAGE = 1\n',
        ):
            bad_cr = _default_inis()
            bad_cr["Data/INI/Credits.ini"] = bad_cr["Data/INI/Credits.ini"] + suffix
            with self.assertRaises(data_tables.DataTablesExportError):
                data_tables.build_all_data_tables(w3d_dir=self.w3d_dir, ini_files=bad_cr)
        for old, new in (
            ("ScrollRate = 1", "ScrolRate = 1"),
            ("Style = TITLE", "Style = BOGUS"),
            ('Text = "LIBERATEDCOMMANDER"', 'Text = "UNCLOSED'),
        ):
            bad_cr2 = _default_inis()
            mut_cr2 = bad_cr2["Data/INI/Credits.ini"].replace(old, new, 1)
            self.assertNotEqual(mut_cr2, bad_cr2["Data/INI/Credits.ini"])
            bad_cr2["Data/INI/Credits.ini"] = mut_cr2
            with self.assertRaises(data_tables.DataTablesExportError):
                data_tables.build_all_data_tables(w3d_dir=self.w3d_dir, ini_files=bad_cr2)

        # CommandSet slot out of range / leading-zero, Armor %% double-percent, empty Scale = , traversal paths
        for bad_slot in ("19", "01"):
            bad_cs = _default_inis()
            mut_cs = bad_cs["Data/INI/CommandSet.ini"].replace(
                "End", f"  {bad_slot} = Command_Stop\nEnd", 1
            )
            self.assertNotEqual(mut_cs, bad_cs["Data/INI/CommandSet.ini"])
            bad_cs["Data/INI/CommandSet.ini"] = mut_cs
            with self.assertRaises(data_tables.DataTablesExportError):
                data_tables.build_all_data_tables(w3d_dir=self.w3d_dir, ini_files=bad_cs)
        # Empty ProjectileObject = and Count = rejected
        bad_proj = _default_inis()
        mut_proj = bad_proj["Data/INI/Weapon.ini"].replace(
            "WeaponSpeed = 999999", "WeaponSpeed = 999999\n  ProjectileObject = ", 1
        )
        self.assertNotEqual(mut_proj, bad_proj["Data/INI/Weapon.ini"])
        bad_proj["Data/INI/Weapon.ini"] = mut_proj
        with self.assertRaises(data_tables.DataTablesExportError):
            data_tables.build_all_data_tables(w3d_dir=self.w3d_dir, ini_files=bad_proj)
        bad_cnt = _default_inis()
        mut_cnt = bad_cnt["Data/INI/ObjectCreationList.ini"].replace("Count = 4", "Count = ", 1)
        if mut_cnt != bad_cnt["Data/INI/ObjectCreationList.ini"]:
            bad_cnt["Data/INI/ObjectCreationList.ini"] = mut_cnt
            with self.assertRaises(data_tables.DataTablesExportError):
                data_tables.build_all_data_tables(w3d_dir=self.w3d_dir, ini_files=bad_cnt)
        bad_armor_pct = _default_inis()
        mut_ap = bad_armor_pct["Data/INI/Armor.ini"].replace(
            "DEFAULT 100%", "DEFAULT 100%%", 1
        )
        self.assertNotEqual(mut_ap, bad_armor_pct["Data/INI/Armor.ini"])
        bad_armor_pct["Data/INI/Armor.ini"] = mut_ap
        with self.assertRaises(data_tables.DataTablesExportError):
            data_tables.build_all_data_tables(w3d_dir=self.w3d_dir, ini_files=bad_armor_pct)
        empty_scale = _default_inis()
        mut_es = empty_scale["Data/INI/Default/Object.ini"].replace(
            "Scale = 1.0", "Scale = ", 1
        )
        self.assertNotEqual(mut_es, empty_scale["Data/INI/Default/Object.ini"])
        empty_scale["Data/INI/Default/Object.ini"] = mut_es
        with self.assertRaises(data_tables.DataTablesExportError):
            data_tables.build_all_data_tables(w3d_dir=self.w3d_dir, ini_files=empty_scale)
        for bad_tex in ("../../etc/fx_smoke.tga", r"C:\secret\fx_smoke.tga", None):
            with self.assertRaises(data_tables.DataTablesExportError):
                data_tables._texture_to_png_name(bad_tex, "test")  # type: ignore[arg-type]

        # Ambient low Decimal precision does not corrupt canonical formatting
        with decimal.localcontext() as dctx:
            dctx.prec = 4
            self.assertEqual(data_tables._format_canonical_decimal(decimal.Decimal("1234567")), "1234567")

        # _extract_map_id rejects invalid, traversal, drive-letter, and reserved map IDs
        for bad_map in (
            r"Maps\con.map",
            r"Maps\C:evil.map",
            r"C:\evil\Campaign_USA.map",
            r"Maps\..\..\secret\evil.map",
            r"Maps\bad .map",
            r"Maps\a/b..map",
        ):
            with self.assertRaises(data_tables.DataTablesExportError):
                data_tables._extract_map_id(bad_map, "test")

        # Forbidden trademark in strings_map (each variant tested individually)
        for bad_kv in (
            ("GUI:BadVal", "Play Command & Conquer now"),
            ("GUI:BadAnd", "Play Command and Conquer now"),
            ("GUI:BadZH", "Zero_Hour"),
            ("GUI:BadCCMod", "C&C_Mod"),
            ("GUI:BadCC3", "C&C3"),
            ("GUI:BadCCGen", "C&CGenerals"),
            ("GUI:BadGenData", "GeneralsData"),
            ("GUI:BadEA", "Electronic_Arts"),
            ("GUI:BadZHNoSep", "ZeroHour"),
            ("GUI:BadEAG", "EAGames"),
            ("GUI:Zero Hour", "ok"),
        ):
            bad_strings = dict(gen_strings.build_strings())
            bad_strings[bad_kv[0]] = bad_kv[1]
            with tempfile.TemporaryDirectory() as td:
                out_dir = Path(td) / "tm"
                with self.assertRaises(data_tables.DataTablesExportError):
                    data_tables.export_data_tables(out_dir, w3d_dir=self.w3d_dir, strings_map=bad_strings)
                self.assertFalse(out_dir.exists())

        # Invalid data_out paths (None, empty, PathLike returning "", embedded NUL, symlink)
        class _EmptyPathLike:
            def __fspath__(self) -> str:
                return ""

        for bad_out in (None, "", "   ", _EmptyPathLike(), "bad\x00out"):
            with self.assertRaises(data_tables.DataTablesExportError):
                data_tables.export_data_tables(bad_out, w3d_dir=self.w3d_dir)  # type: ignore[arg-type]
        with mock.patch.object(Path, "is_symlink", return_value=True):
            with self.assertRaises(data_tables.DataTablesExportError):
                data_tables.export_data_tables(Path(self.w3d_dir) / "sym_out", w3d_dir=self.w3d_dir)

        # Targeted per-file symlink rejection inside _write_staged_files and W3D scan
        orig_is_symlink = Path.is_symlink

        def _fake_child_w3d_sym(self_path: Path) -> bool:
            if self_path.suffix.lower() == ".w3d":
                return True
            return orig_is_symlink(self_path)

        with mock.patch.object(Path, "is_symlink", autospec=True, side_effect=_fake_child_w3d_sym):
            with self.assertRaises(data_tables.DataTablesExportError):
                data_tables.extract_weapon_mounts_from_w3d_dir(self.w3d_dir, ["hq_coa"])

        def _fake_child_data_sym(self_path: Path) -> bool:
            if self_path.name == "objects.data":
                return True
            return orig_is_symlink(self_path)

        with tempfile.TemporaryDirectory() as td:
            out_dir = Path(td) / "sym_child"
            with mock.patch.object(Path, "is_symlink", autospec=True, side_effect=_fake_child_data_sym):
                with self.assertRaises(data_tables.DataTablesExportError):
                    data_tables.export_data_tables(out_dir, w3d_dir=self.w3d_dir)
            self.assertFalse(out_dir.exists())

        # Mid-export OSError cleans up staged temp files and creates zero partial outputs
        orig_os_write = os.write
        write_calls = 0

        def _fail_fifth_write(fd: int, data: bytes) -> int:
            nonlocal write_calls
            write_calls += 1
            if write_calls == 5:
                raise OSError("simulated disk full")
            return orig_os_write(fd, data)

        with tempfile.TemporaryDirectory() as td:
            out_dir = Path(td) / "mid_fail"
            with mock.patch.object(os, "write", side_effect=_fail_fifth_write):
                with self.assertRaises(data_tables.DataTablesExportError):
                    data_tables.export_data_tables(out_dir, w3d_dir=self.w3d_dir)
            self.assertFalse(out_dir.exists())

        # Non-ASCII model stem & non-collection model_names & case-variant duplicate model_names
        with self.assertRaises(data_tables.DataTablesExportError):
            data_tables.extract_weapon_mounts_from_w3d_dir(self.w3d_dir, ["\u212a_bad"])
        with self.assertRaises(data_tables.DataTablesExportError):
            data_tables.extract_weapon_mounts_from_w3d_dir(self.w3d_dir, "hq_coa")
        with self.assertRaises(data_tables.DataTablesExportError):
            data_tables.extract_weapon_mounts_from_w3d_dir(self.w3d_dir, ["hq_coa", "HQ_COA"])

        # Non-ASCII digits rejected in numeric INI fields
        bad_digit_inis = _default_inis()
        orig_wep = bad_digit_inis["Data/INI/Weapon.ini"]
        mut_wep = orig_wep.replace("DelayBetweenShots = 100", "DelayBetweenShots = \u0661\u0660\u0660", 1)
        self.assertNotEqual(mut_wep, orig_wep)
        bad_digit_inis["Data/INI/Weapon.ini"] = mut_wep
        with self.assertRaises(data_tables.DataTablesExportError):
            data_tables.build_all_data_tables(w3d_dir=self.w3d_dir, ini_files=bad_digit_inis)

    def test_dos_watchdog_subprocess_huge_exponent(self):
        for ini_key, old, new in (
            ("Data/INI/Weapon.ini", "PrimaryDamage = 80", "PrimaryDamage = 1e9999999"),
            ("Data/INI/Armor.ini", "DEFAULT 100%", "DEFAULT 1e9999999%"),
        ):
            script = (
                "from pathlib import Path\n"
                "from tools.asset_gen.export_godot import data_tables\n"
                "inis = data_tables._default_ini_files()\n"
                f"inis[{ini_key!r}] = inis[{ini_key!r}].replace({old!r}, {new!r}, 1)\n"
                "try:\n"
                f"  data_tables.build_all_data_tables(w3d_dir=Path({str(self.w3d_dir)!r}), ini_files=inis)\n"
                "except data_tables.DataTablesExportError:\n"
                "  raise SystemExit(0)\n"
                "raise SystemExit('huge exponent did not raise DataTablesExportError')\n"
            )
            try:
                proc = subprocess.run(
                    [sys.executable, "-c", script],
                    cwd=str(REPO_ROOT),
                    capture_output=True,
                    text=True,
                    timeout=3,
                )
            except subprocess.TimeoutExpired as exc:
                self.fail(f"data_tables DoS watchdog timed out for {ini_key}: {exc}")
            self.assertEqual(proc.returncode, 0, proc.stderr + proc.stdout)


if __name__ == "__main__":
    unittest.main()
