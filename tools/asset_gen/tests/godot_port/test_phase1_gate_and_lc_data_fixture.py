# SPDX-License-Identifier: GPL-3.0-or-later
"""Pure-stdlib tests for INC-P1-E fixture data and Phase 1 Godot gate driver."""

from __future__ import annotations

import importlib.util
import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from tools.asset_gen.godot_port import phase1_fixture

REPO_ROOT = Path(__file__).resolve().parents[4]
FIXTURE_DIR = REPO_ROOT / "crates" / "lc-data" / "tests" / "fixtures" / "data"
ROOT_FILES = [
    "ai_profiles.data",
    "armor.data",
    "audio_events.data",
    "commands.data",
    "cursors.data",
    "factions.data",
    "fx.data",
    "gamedata.data",
    "input_defaults.data",
    "locomotors.data",
    "mapped_images.data",
    "maps_manifest.data",
    "objects.data",
    "ocl.data",
    "powers.data",
    "sciences.data",
    "strings_en.data",
    "upgrades.data",
    "weapons.data",
]
MAP_IDS = [
    "campaign_china",
    "campaign_gla",
    "campaign_usa",
    "dustbowl_valley",
    "emerald_crossing",
    "frostline_ridge",
    "iron_metropolis",
    "shellmapliberatedcommander",
    "six_peaks_basin",
]


def _load_script_module(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class FixtureDataContractTests(unittest.TestCase):
    def test_fixture_files_exact_lf_canonical_json_and_counts(self) -> None:
        expected = {name for name in ROOT_FILES} | {f"maps/{mid}.data" for mid in MAP_IDS}
        on_disk = {
            p.relative_to(FIXTURE_DIR).as_posix()
            for p in FIXTURE_DIR.rglob("*")
            if p.is_file()
        }
        self.assertEqual(on_disk, expected)
        parsed_by_name = {}
        for rel in sorted(expected):
            raw = (FIXTURE_DIR / rel).read_bytes()
            self.assertNotIn(b"\r", raw, rel)
            self.assertFalse(raw.startswith(b"\xef\xbb\xbf"), rel)
            parsed = json.loads(raw.decode("utf-8"))
            canonical = json.dumps(
                parsed,
                sort_keys=True,
                separators=(",", ":"),
                ensure_ascii=True,
                allow_nan=False,
            ).encode("utf-8")
            self.assertEqual(raw, canonical, rel)
            parsed_by_name[rel] = parsed

        # schema_version on all root tables (mapped_images is a list) and maps.
        for name in ROOT_FILES:
            obj = parsed_by_name[name]
            if name == "mapped_images.data":
                self.assertIsInstance(obj, list, name)
            else:
                self.assertIsInstance(obj, dict, name)
                self.assertEqual(obj.get("schema_version"), 1, name)
                self.assertIs(type(obj["schema_version"]), int)
        for mid in MAP_IDS:
            map_obj = parsed_by_name[f"maps/{mid}.data"]
            self.assertEqual(map_obj["schema_version"], 1, mid)
            self.assertEqual(map_obj["id"], mid)
            self.assertEqual(len(map_obj["heights"]), map_obj["width"] * map_obj["height"])
            self.assertEqual(
                len(map_obj["tile_class_index"]), map_obj["width"] * map_obj["height"]
            )

        counts = {
            "factions": len(parsed_by_name["factions.data"]["factions"]),
            "colors": len(parsed_by_name["factions.data"]["multiplayer_colors"]),
            "money_choices": len(parsed_by_name["factions.data"]["starting_money_choices"]),
            "campaigns": len(parsed_by_name["factions.data"]["campaigns"]),
            "objects": len(parsed_by_name["objects.data"]["objects"]),
            "weapons": len(parsed_by_name["weapons.data"]["weapons"]),
            "armors": len(parsed_by_name["armor.data"]["armors"]),
            "damage_types": len(parsed_by_name["armor.data"]["damage_types"]),
            "locomotors": len(parsed_by_name["locomotors.data"]["locomotors"]),
            "upgrades": len(parsed_by_name["upgrades.data"]["upgrades"]),
            "sciences": len(parsed_by_name["sciences.data"]["sciences"]),
            "grantable": sum(
                1
                for s in parsed_by_name["sciences.data"]["sciences"].values()
                if s["is_grantable"]
            ),
            "powers": len(parsed_by_name["powers.data"]["powers"]),
            "ocls": len(parsed_by_name["ocl.data"]["ocls"]),
            "fx_lists": len(parsed_by_name["fx.data"]["fx_lists"]),
            "particles": len(parsed_by_name["fx.data"]["particle_systems"]),
            "mapped_images": len(parsed_by_name["mapped_images.data"]),
            "cursors": len(parsed_by_name["cursors.data"]["cursors"]),
            "sound_effects": len(parsed_by_name["audio_events.data"]["sound_effects"]),
            "speech": len(parsed_by_name["audio_events.data"]["speech"]),
            "eva": len(parsed_by_name["audio_events.data"]["eva"]),
            "music": len(parsed_by_name["audio_events.data"]["music"]),
            "maps": len(parsed_by_name["maps_manifest.data"]["maps"]),
            "command_buttons": len(parsed_by_name["commands.data"]["command_buttons"]),
            "command_sets": len(parsed_by_name["commands.data"]["command_sets"]),
        }
        expected_counts = {
            "factions": 3,
            "colors": 8,
            "money_choices": 4,
            "campaigns": 3,
            "objects": 92,
            "weapons": 35,
            "armors": 10,
            "damage_types": 9,
            "locomotors": 7,
            "upgrades": 14,
            "sciences": 12,
            "grantable": 9,
            "powers": 11,
            "ocls": 4,
            "fx_lists": 12,
            "particles": 19,
            "mapped_images": 200,
            "cursors": 48,
            "sound_effects": 111,
            "speech": 28,
            "eva": 53,
            "music": 10,
            "maps": 9,
            "command_buttons": 125,
            "command_sets": 41,
        }
        self.assertEqual(counts, expected_counts)
        strings = parsed_by_name["strings_en.data"]["strings"]
        self.assertNotIn("GUI:Command&ConquerGenerals", strings)
        self.assertEqual(parsed_by_name["strings_en.data"]["locale"], "en")
        self.assertGreaterEqual(len(strings), 1200)


class Phase1FixtureModuleTests(unittest.TestCase):
    def test_fixture_helpers_and_full_export(self) -> None:
        wav = phase1_fixture._make_pcm_wav(samples=32)
        self.assertEqual(wav[:4], b"RIFF")
        self.assertEqual(wav, phase1_fixture._make_pcm_wav(samples=32))
        mp3 = phase1_fixture._make_mp3_bytes()
        self.assertEqual(len(mp3), 462)
        self.assertTrue(mp3.startswith(b"ID3"))
        self.assertEqual(mp3[45:49].hex(), "fffb9044")
        self.assertEqual(mp3, phase1_fixture._make_mp3_bytes(with_id3=False))
        sfnt = phase1_fixture._make_fake_sfnt()
        self.assertEqual(sfnt[:4], b"\x00\x01\x00\x00")

        export_spec = importlib.util.spec_from_file_location(
            "export_godot_script_for_fixture_test",
            REPO_ROOT / "tools" / "asset_gen" / "export_godot.py",
        )
        assert export_spec is not None and export_spec.loader is not None
        export_mod = importlib.util.module_from_spec(export_spec)
        export_spec.loader.exec_module(export_mod)

        with tempfile.TemporaryDirectory(prefix="lc_p1e_fixture_test_") as td:
            root = Path(td)
            assets_in = root / "assets_in"
            fonts_dir = root / "fonts"
            phase1_fixture.build_fixture_assets(assets_in, fonts_dir)
            self.assertEqual(
                sorted(p.name for p in fonts_dir.iterdir()),
                ["DejaVuSans-Bold.ttf", "DejaVuSans.ttf", "DejaVuSansMono.ttf"],
            )
            summary = export_mod.export_all(
                assets_in,
                root / "out" / "assets",
                root / "out" / "data",
                root / "out" / "licenses",
                font_search_dirs=[fonts_dir],
                require_all_fonts=True,
            )
            self.assertEqual(summary["validation"]["data_files"], 28)
            self.assertEqual(summary["validation"]["models"], 94)
            self.assertEqual(summary["validation"]["maps"], 9)
            self.assertEqual(summary["validation"]["cursors"], 48)
            self.assertEqual(summary["validation"]["mapped_images"], 200)
            self.assertEqual(summary["validation"]["audio_files"], 144)
            self.assertTrue((root / "out" / "data" / "maps" / "emerald_crossing.data").is_file())
            self.assertFalse((root / "out" / "assets" / "shaders").exists())

    def test_phase1_fixture_source_is_stdlib_only(self) -> None:
        for rel in (
            "tools/asset_gen/godot_port/phase1_fixture.py",
            "scripts/run_godot_phase1_gate.py",
        ):
            text = (REPO_ROOT / rel).read_text(encoding="utf-8")
            self.assertNotIn("import PIL", text, rel)
            self.assertNotIn("from PIL", text, rel)
            self.assertNotIn("gen_textures", text, rel)
            self.assertNotIn("ImageMagick", text, rel)
            self.assertTrue(text.startswith("#!" ) or text.startswith("# SPDX"), rel)
            self.assertNotIn("\r", text, rel)


class Phase1GateDriverTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.gate = _load_script_module(
            "run_godot_phase1_gate_script",
            REPO_ROOT / "scripts" / "run_godot_phase1_gate.py",
        )

    def test_find_godot_and_preset_and_errors(self) -> None:
        bogus = str(REPO_ROOT / "missing_godot_binary_98765.exe")
        with self.assertRaises(self.gate.Phase1GateError):
            self.gate.find_godot(bogus)
        with tempfile.TemporaryDirectory() as td:
            fake = Path(td) / "godot_fake"
            fake.write_bytes(b"x")
            self.assertEqual(self.gate.find_godot(str(fake)), fake.resolve())
        preset = self.gate.export_preset_text()
        self.assertIn("[preset.0]", preset)
        self.assertIn("[preset.0.options]", preset)
        self.assertIn('name="Phase1Gate"', preset)
        self.assertIn("*.data", preset)
        expected_lib = "lc_gdext.dll" if os.name == "nt" else "liblc_gdext.so"
        self.assertEqual(self.gate.native_library_name(), expected_lib)
        self.assertEqual(
            len(self.gate._find_error_lines("ok\nERROR: boom\nPHASE1_GATE_FAIL: x\nwarn")), 2
        )

    def test_run_step_normalizes_failures(self) -> None:
        with mock.patch.object(
            self.gate.subprocess,
            "run",
            return_value=subprocess.CompletedProcess(["cmd"], 0, "ok", "ERROR: bad"),
        ):
            with self.assertRaises(self.gate.Phase1GateError):
                self.gate._run_step("test", ["cmd"], REPO_ROOT, 5)
        with mock.patch.object(
            self.gate.subprocess,
            "run",
            return_value=subprocess.CompletedProcess(["cmd"], 0, "ok", ""),
        ):
            proc = self.gate._run_step("test", ["cmd"], REPO_ROOT, 5)
            self.assertEqual(proc.returncode, 0)
        with mock.patch.object(
            self.gate.subprocess, "run", side_effect=subprocess.TimeoutExpired(["cmd"], 5)
        ):
            with self.assertRaises(self.gate.Phase1GateError):
                self.gate._run_step("test", ["cmd"], REPO_ROOT, 5)
        with mock.patch.object(self.gate.subprocess, "run", side_effect=OSError("nope")):
            with self.assertRaises(self.gate.Phase1GateError):
                self.gate._run_step("test", ["cmd"], REPO_ROOT, 5)

    def test_main_error_path_returns_nonzero_no_traceback(self) -> None:
        import io
        from contextlib import redirect_stderr

        buf = io.StringIO()
        with redirect_stderr(buf):
            code = self.gate.main(["--godot", str(REPO_ROOT / "nope_godot_123.exe")])
        self.assertEqual(code, 1)
        self.assertIn("phase1 gate error:", buf.getvalue())
        self.assertNotIn("Traceback", buf.getvalue())

    def test_prepare_project_missing_library_error(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            fake_godot_dir = Path(td)
            (fake_godot_dir / "shaders").mkdir()
            (fake_godot_dir / "scenes").mkdir()
            (fake_godot_dir / "project.godot").write_text("config_version=5\n", encoding="utf-8")
            (fake_godot_dir / "LiberatedCommander.gdextension").write_text("", encoding="utf-8")
            (fake_godot_dir / "icon.png").write_bytes(b"\x89PNG\r\n\x1a\n")
            with mock.patch.object(self.gate, "GODOT_DIR", fake_godot_dir):
                with self.assertRaises(self.gate.Phase1GateError):
                    self.gate.prepare_project(Path(td) / "project", Path(td) / "work")

    def test_gate_script_and_shader_contract(self) -> None:
        gd = (REPO_ROOT / "Tests" / "godot_e2e" / "phase1_exit_gate.gd").read_text(
            encoding="utf-8"
        )
        for needle in (
            'ClassDB.instantiate("DataCatalog")',
            'load_data("res://data")',
            "PHASE1_GATE_PASS:",
            "PHASE1_GATE_FAIL:",
            'EXPECTED_ANIMS := ["Die", "Fire", "Idle", "Walk"]',
            "Geometry2D.triangulate_polygon",
            "AudioStreamPlayer",
            "set_instance_shader_parameter",
            "HOUSECOLOR_",
            "ArrayMesh.new()",
            "surface_get_array_len(0)",
            "WaterArea_River",
            "get_surface_override_material",
            "is MeshInstance3D",
            "pre-load summary_json",
            "quit(1)",
            "quit(0)",
        ):
            self.assertIn(needle, gd)
        self.assertNotIn("set_process(", gd)
        shader = (REPO_ROOT / "godot" / "shaders" / "team_color.gdshader").read_text(
            encoding="utf-8"
        )
        self.assertIn("instance uniform vec4 team_color", shader)
        self.assertIn("ALBEDO", shader)

    def test_ci_registers_module_and_runs_phase1_gate(self) -> None:
        text = (REPO_ROOT / "scripts" / "ci_phase0.py").read_text(encoding="utf-8")
        self.assertIn(
            "tools.asset_gen.tests.godot_port.test_phase1_gate_and_lc_data_fixture", text
        )
        self.assertIn("run_godot_phase1_gate.py", text)


if __name__ == "__main__":
    unittest.main()
