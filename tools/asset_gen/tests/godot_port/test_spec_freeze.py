# SPDX-License-Identifier: GPL-3.0-or-later
"""Tests for Phase 0 spec_freeze.py: cross-references, determinism, and committed freshness."""

from __future__ import annotations

import hashlib
import json
import re
import tempfile
import unittest
from decimal import Decimal
from pathlib import Path

from tools.asset_gen import spec_freeze, roster

REPO_ROOT = Path(__file__).resolve().parents[4]


def _docs_dir() -> Path:
    return REPO_ROOT / "docs" / "godot-port"


def _read_tsv_rows(filename: str):
    raw = (_docs_dir() / filename).read_text(encoding="utf-8")
    return [line.split("\t") for line in raw.splitlines()]


class SpecFreezeTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.specs = spec_freeze.build_all_specs()

    def test_zero_open_confirmations_and_roster_counts(self):
        self.assertEqual(self.specs["open_confirmations"], [], "Phase 0 requires all C++ confirmations resolved")
        ini = self.specs["ini_tables_spec"]
        self.assertEqual(len(ini["objects"]), 92)
        spawnable = [o for n, o in ini["objects"].items() if n != "DefaultThingTemplate"]
        self.assertEqual(len(spawnable), 91)
        self.assertEqual(len(ini["weapons"]), 35)
        self.assertEqual(len(ini["armors"]), 10)
        self.assertEqual(len(ini["powers"]), 11)
        self.assertEqual(len(ini["locomotors"]), 7)
        self.assertEqual(ini["module_instance_counts_including_default"]["W3DModelDraw"], 92)

    def test_armor_default_fallback_resolves_all_9_types(self):
        ini = self.specs["ini_tables_spec"]
        dtypes = ini["armor_damage_types"]
        self.assertEqual(len(dtypes), 9)
        for aname, mult in ini["armors_resolved_with_default_fallback"].items():
            self.assertEqual(set(mult.keys()), set(dtypes), aname)
        default_armor = ini["armors_resolved_with_default_fallback"]["ArmorDefault"]
        for dt in dtypes:
            self.assertEqual(Decimal(default_armor[dt]), Decimal("1"))

    def test_weapons_timing_and_hitscan_consistency(self):
        ini = self.specs["ini_tables_spec"]
        for name, w in ini["weapons"].items():
            self.assertGreaterEqual(w["delay_ticks_ceil"], 1, f"{name} delay rounds to <1 tick")
            self.assertEqual(w["hitscan"], w["projectile_object"] is None, name)
            if w["hitscan"]:
                self.assertEqual(Decimal(w["weapon_speed"]), Decimal(999999))
            if w["clip_size"] > 0:
                self.assertGreaterEqual(w["clip_reload_ticks_ceil"], 1)
            self.assertEqual(w["radius_damage_affects"], ["ALLIES", "ENEMIES", "NEUTRALS"])

    def test_all_14_upgrades_purchasable_and_effects_complete(self):
        ini = self.specs["ini_tables_spec"]
        self.assertEqual(set(ini["upgrade_purchase_sites"].keys()), {u.name for u in roster.UPGRADES})
        for uname, site in ini["upgrade_purchase_sites"].items():
            self.assertGreaterEqual(len(site["command_sets"]), 1, uname)
            self.assertGreaterEqual(len(site["buildings"]), 1, f"{uname} has no purchasing buildings!")
            self.assertIn(uname, ini["upgrade_effects"])
        # Can capture exported from roster metadata for exact 4 units.
        capturers = sorted(n for n, o in ini["objects"].items() if o["roster_meta"].get("can_capture"))
        self.assertEqual(capturers, ["CoalitionAssaultTrooper", "InsurgentMilitia", "SyndicateCyberOp", "SyndicateShockTrooper"])
        # Supply dock harvest registration facts exported on world object.
        self.assertEqual(ini["objects"]["SupplyDock"]["roster_meta"]["supply_dock_starting_boxes"], 200)
        self.assertEqual(ini["objects"]["SupplyDock"]["extracted_behavior_params"]["supply_source"]["starting_boxes"], 200)
        # TechOilDerrick and TechHospital & Ambulance behavior params extracted for Phase 1.
        self.assertEqual(ini["objects"]["TechOilDerrick"]["extracted_behavior_params"]["auto_deposit"]["amount"], 20)
        self.assertEqual(ini["objects"]["TechHospital"]["extracted_behavior_params"]["heal_aura"]["amount"], 15)
        self.assertTrue(ini["objects"]["TechHospital"]["extracted_behavior_params"]["heal_aura"]["active_in_port"])
        self.assertEqual(ini["objects"]["CoalitionAmbulance"]["extracted_behavior_params"]["heal_aura"]["amount"], 10)
        self.assertEqual(ini["objects"]["CoalitionAmbulance"]["extracted_behavior_params"]["heal_aura"]["radius"], "110")

    def test_grantable_sciences_all_bound(self):
        ini = self.specs["ini_tables_spec"]
        grantables = [s for s in ini["sciences"].values() if s["is_grantable"]]
        self.assertEqual(len(grantables), 9)
        for s in grantables:
            has_power = s["mapped_power"] is not None
            has_passive = s["name"] in ini["passive_science_effects"]
            self.assertTrue(has_power != has_passive, s["name"])

    def test_maps_facts_and_scope_cuts_verified_from_serialized_maps(self):
        mspec = self.specs["maps_spec"]
        self.assertEqual(mspec["map_count"], 9)
        self.assertFalse(mspec["any_bridge_objects_placed_on_maps"])
        self.assertFalse(mspec["any_nonzero_blend_indices_on_maps"])
        self.assertAlmostEqual(float(mspec["map_height_scale"]), 0.625)

        by_name = {m["name"]: m for m in mspec["maps"]}
        expected_starts = {
            "Dustbowl_Valley": 2,
            "Emerald_Crossing": 2,
            "Frostline_Ridge": 4,
            "Iron_Metropolis": 4,
            "Six_Peaks_Basin": 6,
        }
        for name, n in expected_starts.items():
            m = by_name[name]
            self.assertEqual(m["num_players"], n)
            self.assertEqual(len(m["start_waypoints"]), n)
            # AI approach path labels exist for skirmish attack paths (Center/Flank/Backdoor families).
            labels = " ".join(m["path_labels"])
            self.assertIn("Center", labels, name)
            self.assertIn("Flank", labels, name)
            self.assertIn("Backdoor", labels, name)

        water_maps = [m["name"] for m in mspec["maps"] if m["water_polygon_triggers"]]
        self.assertEqual(sorted(water_maps), ["Campaign_China", "Emerald_Crossing"])
        frost = by_name["Frostline_Ridge"]
        self.assertEqual(frost["weather"], "SNOW")  # string weather read by our map_reader (legacy C++ ignored string weather)
        self.assertEqual(by_name["Campaign_GLA"]["num_players"], 2)
        self.assertEqual(len(by_name["Campaign_GLA"]["start_waypoints"]), 6)  # documented retained base-map waypoints

    def test_deterministic_bytes_no_temp_paths(self):
        s1 = spec_freeze.dumps_deterministic(self.specs)
        s2 = spec_freeze.dumps_deterministic(spec_freeze.build_all_specs())
        self.assertEqual(s1, s2)
        self.assertNotIn(tempfile.gettempdir(), s1)
        self.assertNotIn("PLACEHOLDER", s1)

    def test_committed_spec_files_are_fresh_and_lock_manifest_valid(self):
        with tempfile.TemporaryDirectory(prefix="lc_spec_check_") as td:
            tmp_docs = Path(td) / "docs_port"
            gen_paths = spec_freeze.write_outputs(tmp_docs)

            repo_docs = REPO_ROOT / "docs" / "godot-port"
            repo_pairs = [
                (gen_paths["ini_tables_spec"], repo_docs / "spec" / "ini_tables_spec.json"),
                (gen_paths["maps_spec"], repo_docs / "spec" / "maps_spec.json"),
                (gen_paths["cpp_verified_constants"], repo_docs / "spec" / "cpp_verified_constants.json"),
                (gen_paths["port_defined_constants"], repo_docs / "spec" / "port_defined_constants.json"),
                (gen_paths["markdown"], repo_docs / "SPEC_FREEZE.md"),
            ]
            for gen_p, repo_p in repo_pairs:
                self.assertTrue(repo_p.is_file(), f"missing committed spec file {repo_p} — run py -3 tools/asset_gen/spec_freeze.py")
                self.assertEqual(gen_p.read_bytes(), repo_p.read_bytes(), f"stale spec file {repo_p} — regenerate spec_freeze.py")

        # Verify LOCKED_ORACLES.json hashes directly with hashlib.
        lock_path = repo_docs / "LOCKED_ORACLES.json"
        lock_data = json.loads(lock_path.read_text(encoding="utf-8"))
        self.assertIn("files", lock_data)
        self.assertIsInstance(lock_data["files"], dict)
        for rel, expected in lock_data["files"].items():
            target = (REPO_ROOT / rel).resolve()
            target.relative_to(REPO_ROOT.resolve())  # must not escape repo root
            self.assertTrue(target.is_file(), f"locked file missing: {rel}")
            self.assertNotIn("PLACEHOLDER", expected)
            self.assertEqual(hashlib.sha256(target.read_bytes()).hexdigest(), expected, f"locked hash mismatch: {rel}")

    def test_capture_override_identifier_synced_in_spec_constants_and_markdown(self):
        ini = self.specs["ini_tables_spec"]
        overrides = ini["godot_command_overlay"]["object_command_set_overrides"]
        self.assertEqual(overrides["SyndicateCyberOp"], "CS_UnitBasic_Capture")
        cpp_text = self.specs["cpp_verified_constants"]["capture_cpp"]["port_decision"]["ui_and_data_layer"]
        self.assertIn("CS_UnitBasic_Capture", cpp_text)
        self.assertNotIn("CS_UnitBasic_CyberCapture", cpp_text)
        md = (_docs_dir() / "SPEC_FREEZE.md").read_text(encoding="utf-8")
        self.assertIn("CS_UnitBasic_Capture", md)
        self.assertNotIn("CS_UnitBasic_CyberCapture", md)

    def test_full_14_upgrades_table_and_consecutive_markdown_sections(self):
        ini = self.specs["ini_tables_spec"]
        upgrades_ini = ini["upgrades_ini"]
        self.assertEqual(len(upgrades_ini), 14)
        self.assertEqual(set(upgrades_ini.keys()), {u.name for u in roster.UPGRADES})
        for uname, meta in upgrades_ini.items():
            self.assertEqual(meta["build_ticks"], int(Decimal(meta["build_time_sec"]) * 30), uname)
            self.assertGreater(meta["build_ticks"], 0, uname)
            self.assertGreater(meta["build_cost"], 0, uname)

        md = (_docs_dir() / "SPEC_FREEZE.md").read_text(encoding="utf-8")
        for up in roster.UPGRADES:
            self.assertIn(up.name, md, f"upgrade {up.name} missing from SPEC_FREEZE.md")
            meta = upgrades_ini[up.name]
            self.assertIn(f"${meta['build_cost']}", md, up.name)
        self.assertIn("## 19. All 14 Upgrade Effects", md)

        nums = [int(n) for n in re.findall(r"^## (\d+)\.", md, re.M)]
        self.assertEqual(nums, list(range(1, len(nums) + 1)), f"SPEC_FREEZE section numbers not consecutive: {nums}")
        self.assertEqual(nums, list(range(1, 20)))

    def test_porting_section_2_numbered_rules_and_squared_distance_rule(self):
        porting = (_docs_dir() / "PORTING.md").read_text(encoding="utf-8")
        section_match = re.search(r"^## 2\..*?$(.*?)^## 3\.", porting, re.M | re.S)
        self.assertIsNotNone(section_match, "PORTING.md §2 heading not found")
        section = section_match.group(1)
        parts = re.split(r"^(\d+)\. ", section, flags=re.M)
        nums = [parts[i] for i in range(1, len(parts), 2)]
        self.assertEqual(nums, [str(i) for i in range(1, 8)], f"PORTING.md §2 numbering: {nums}")
        items = {parts[i]: parts[i + 1] for i in range(1, len(parts), 2)}
        self.assertIn("squared", items["3"].lower())
        self.assertIn("i64", items["3"])
        self.assertIn("minR_eff <= edge_2d <= maxR_eff", items["4"])
        self.assertIn("ceil(ms * 30 / 1000)", items["5"])
        self.assertIn("to_godot(x, y, z) -> Vector3(x, z, -y)", items["6"])
        self.assertIn("fractions.Fraction", items["7"])
        md = (_docs_dir() / "SPEC_FREEZE.md").read_text(encoding="utf-8")
        self.assertIn("PORTING.md §2 rule 3", md)

    def test_tsv_column_counts(self):
        expectations = [
            ("SIM_INVARIANTS.tsv", 11, True),
            ("BEHAVIOR_PARITY.tsv", 8, True),
            ("INCREMENTS.tsv", 14, False),
        ]
        for filename, ncols, require_rows in expectations:
            raw = (_docs_dir() / filename).read_text(encoding="utf-8")
            self.assertTrue(raw.endswith("\n"), filename)
            rows = raw.splitlines()
            if require_rows:
                self.assertGreaterEqual(len(rows), 2, filename)
            else:
                self.assertGreaterEqual(len(rows), 1, filename)
            for idx, line in enumerate(rows, 1):
                self.assertEqual(len(line.split("\t")), ncols, f"{filename}:{idx} wrong column count")

    def test_sim_invariants_test_ids_exist_and_save_hash_parity(self):
        rows = _read_tsv_rows("SIM_INVARIANTS.tsv")
        header = rows[0]
        self.assertIn("test_ids", header)
        self.assertIn("in_save_snapshot", header)
        self.assertIn("in_state_hash", header)
        all_rs = "\n".join(p.read_text(encoding="utf-8") for p in (REPO_ROOT / "crates").rglob("*.rs"))
        self.assertTrue(all_rs.strip())
        for row in rows[1:]:
            d = dict(zip(header, row))
            self.assertIn(d["in_save_snapshot"], ("Y", "N"), d["field_id"])
            self.assertEqual(
                d["in_save_snapshot"],
                d["in_state_hash"],
                f"{d['field_id']}: save snapshot flag must equal state hash flag",
            )
            tokens = [t.strip() for t in d["test_ids"].split(",") if t.strip()]
            self.assertTrue(tokens, f"{d['field_id']} has no test_ids")
            for token in tokens:
                self.assertRegex(token, r"^[a-z_][a-z0-9_]*$", f"{d['field_id']} bad test id {token!r}")
                self.assertIsNotNone(
                    re.search(rf"\bfn\s+{re.escape(token)}\s*\(", all_rs),
                    f"{d['field_id']} test id {token} does not exist as a Rust fn in crates/**/*.rs",
                )

    def test_behavior_parity_planned_test_ids_format_and_unique(self):
        rows = _read_tsv_rows("BEHAVIOR_PARITY.tsv")
        header = rows[0]
        self.assertIn("planned_test_id", header)
        seen = {}
        by_id = {}
        for row in rows[1:]:
            d = dict(zip(header, row))
            by_id[d["parity_id"]] = d
            cell = d["planned_test_id"]
            self.assertTrue(cell.strip(), d["parity_id"])
            self.assertEqual(cell, cell.strip(), d["parity_id"])
            self.assertNotIn(" ", cell, f"{d['parity_id']} planned_test_id contains whitespace/annotation: {cell!r}")
            for token in cell.split(","):
                self.assertRegex(token, r"^test_[a-z0-9_]+$", f"{d['parity_id']} planned_test_id {token!r}")
                self.assertNotIn(token, seen, f"duplicate planned_test_id {token} on {seen.get(token)} and {d['parity_id']}")
                seen[token] = d["parity_id"]
        self.assertEqual(
            by_id["BP-MOD-23"]["planned_test_id"],
            "test_objects_export_mount_fields_and_models_exist",
        )
        self.assertNotIn("in-progress-design-locked", {r["status"] for r in by_id.values()})
        self.assertIn("active_in_port", by_id["BP-MOD-11"]["spec_rule_ref"])

    def test_power_schedule_rules_and_ocl_wiring(self):
        pd = self.specs["port_defined_constants"]
        rules = pd["power_schedule_rules"]
        self.assertEqual(
            set(rules.keys()),
            {"salvo_spawn_ticks", "periodic_pulses", "airstrike_bombs", "missile_impact_tick"},
        )
        md = (_docs_dir() / "SPEC_FREEZE.md").read_text(encoding="utf-8")
        for key in rules:
            self.assertIn(f"`{key}`", md)

        ini = self.specs["ini_tables_spec"]
        ocls = ini["object_creation_lists"]
        checked = 0
        for pname, params in pd["power_effect_params"].items():
            if params.get("handler") != "spawn_ocl":
                continue
            checked += 1
            ocl_name = params["ocl"]
            self.assertIn(ocl_name, ocls, pname)
            entries = [e for e in ocls[ocl_name] if e["kind"] == "CreateObject"]
            self.assertTrue(entries, f"{pname} OCL {ocl_name} has no CreateObject entry")
            self.assertTrue(all(e["object_names"] for e in entries), f"{pname} OCL {ocl_name} empty object_names")
            total = sum(int(e["fields"]["Count"]) for e in entries)
            self.assertIn(str(total), params["truthful_desc"], f"{pname} desc missing unit count {total}")
        self.assertEqual(checked, 2)
        self.assertEqual(ocls["OCL_ParadropCoalition"][0]["fields"]["Count"], "4")
        self.assertEqual(ocls["OCL_AmbushInsurgents"][0]["fields"]["Count"], "5")

    def test_review_rules_numbering_and_workspace_lint_wording(self):
        rules = (_docs_dir() / "REVIEW_RULES.md").read_text(encoding="utf-8")
        nums = [int(n) for n in re.findall(r"^(\d+)\. ", rules, re.M)]
        self.assertEqual(nums, list(range(1, 41)), f"REVIEW_RULES rule numbering: {nums}")
        self.assertIn('disallowed_methods = "deny"', rules)
        self.assertIn('disallowed_types = "deny"', rules)
        self.assertNotIn('disallowed-methods = "deny"', rules)
        self.assertNotIn('disallowed-types = "deny"', rules)


if __name__ == "__main__":
    unittest.main()
