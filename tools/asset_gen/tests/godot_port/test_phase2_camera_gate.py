# SPDX-License-Identifier: GPL-3.0-or-later
"""Pure-stdlib tests for the Phase 2 camera rig gate driver and script contracts."""

from __future__ import annotations

import importlib.util
import io
import os
import subprocess
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from unittest import mock

REPO_ROOT = Path(__file__).resolve().parents[4]


def _load_script_module(name: str, filename: str):
    spec = importlib.util.spec_from_file_location(name, REPO_ROOT / "scripts" / filename)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class Phase2CameraGateTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.gate = _load_script_module(
            "run_godot_phase2_camera_gate_script",
            "run_godot_phase2_camera_gate.py",
        )

    def test_find_godot_and_error_lines(self) -> None:
        bogus = str(REPO_ROOT / "definitely_missing_godot_phase2.exe")
        with self.assertRaises(self.gate.Phase2CameraGateError):
            self.gate.find_godot(bogus)
        with tempfile.TemporaryDirectory() as td:
            fake = Path(td) / "godot_fake"
            fake.write_bytes(b"x")
            self.assertEqual(self.gate.find_godot(str(fake)), fake.resolve())
        expected_lib = "lc_gdext.dll" if os.name == "nt" else "liblc_gdext.so"
        self.assertEqual(self.gate.native_library_name(), expected_lib)
        error_lines = self.gate._find_error_lines(
            "ok\nERROR: x\nPHASE2_CAMERA_FAIL: y\nwarn"
        )
        self.assertEqual(len(error_lines), 2)

    def test_prepare_project_copies_fixture_data_and_script(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            fake_godot = root / "fake_godot"
            (fake_godot / "scenes").mkdir(parents=True)
            (fake_godot / "bin").mkdir()
            project_text = b"config_version=5\n"
            gdextension_text = b"[configuration]\nentry_symbol = \"gdext_rust_init\"\n"
            icon_bytes = b"\x89PNG\r\n\x1a\n"
            scene_text = (
                b'[node name="Main" type="Node3D"]\n'
                b'[node name="CameraRig" type="CameraRig" parent="."]\n'
            )
            lib_name = self.gate.native_library_name()
            lib_bytes = b"fake extension library"
            (fake_godot / "project.godot").write_bytes(project_text)
            (fake_godot / "LiberatedCommander.gdextension").write_bytes(gdextension_text)
            (fake_godot / "icon.png").write_bytes(icon_bytes)
            (fake_godot / "scenes" / "Main.tscn").write_bytes(scene_text)
            (fake_godot / "bin" / lib_name).write_bytes(lib_bytes)

            gate_source = root / "phase2_source.gd"
            gate_source_text = b"# SPDX-License-Identifier: GPL-3.0-or-later\nextends SceneTree\n"
            gate_source.write_bytes(gate_source_text)

            fixture_dir = root / "fixture"
            (fixture_dir / "maps").mkdir(parents=True)
            gamedata_bytes = b'{"camera":{"fov_deg":"50"}}\n'
            dustbowl_bytes = b'{"id":"dustbowl_valley"}\n'
            (fixture_dir / "gamedata.data").write_bytes(gamedata_bytes)
            (fixture_dir / "maps" / "dustbowl_valley.data").write_bytes(dustbowl_bytes)

            with (
                mock.patch.object(self.gate, "GODOT_DIR", fake_godot),
                mock.patch.object(self.gate, "GATE_SCRIPT_SOURCE", gate_source),
                mock.patch.object(self.gate, "FIXTURE_DATA_DIR", fixture_dir),
            ):
                project_dir = root / "project"
                self.gate.prepare_project(project_dir)
                self.assertEqual((project_dir / "project.godot").read_bytes(), project_text)
                self.assertEqual(
                    (project_dir / "LiberatedCommander.gdextension").read_bytes(),
                    gdextension_text,
                )
                self.assertEqual((project_dir / "icon.png").read_bytes(), icon_bytes)
                self.assertEqual(
                    (project_dir / "scenes" / "Main.tscn").read_bytes(), scene_text
                )
                self.assertIn(
                    b'type="CameraRig"',
                    (project_dir / "scenes" / "Main.tscn").read_bytes(),
                )
                self.assertEqual(
                    (project_dir / "bin" / lib_name).read_bytes(), lib_bytes
                )
                self.assertEqual(
                    (project_dir / "tests" / "phase2_camera_rig.gd").read_bytes(),
                    gate_source_text,
                )
                self.assertEqual(
                    (project_dir / "data" / "gamedata.data").read_bytes(), gamedata_bytes
                )
                self.assertEqual(
                    (
                        project_dir / "data" / "maps" / "dustbowl_valley.data"
                    ).read_bytes(),
                    dustbowl_bytes,
                )
                self.assertEqual(
                    (project_dir / ".godot" / "extension_list.cfg").read_text(
                        encoding="utf-8"
                    ),
                    "res://LiberatedCommander.gdextension\n",
                )

                (fake_godot / "bin" / lib_name).unlink()
                with self.assertRaises(self.gate.Phase2CameraGateError):
                    self.gate.prepare_project(root / "project_missing")

    def test_run_step_normalizes_failures_and_timeouts(self) -> None:
        with mock.patch.object(
            self.gate.subprocess,
            "run",
            return_value=subprocess.CompletedProcess(["cmd"], 0, "ok", "ERROR: bad"),
        ):
            with self.assertRaises(self.gate.Phase2CameraGateError):
                self.gate._run_step("test", ["cmd"], REPO_ROOT, 5)
        with mock.patch.object(
            self.gate.subprocess,
            "run",
            return_value=subprocess.CompletedProcess(["cmd"], 0, "ok", ""),
        ):
            proc = self.gate._run_step("test", ["cmd"], REPO_ROOT, 5)
            self.assertEqual(proc.returncode, 0)
        with mock.patch.object(
            self.gate.subprocess,
            "run",
            side_effect=subprocess.TimeoutExpired(["cmd"], 5),
        ):
            with self.assertRaises(self.gate.Phase2CameraGateError):
                self.gate._run_step("test", ["cmd"], REPO_ROOT, 5)
        with mock.patch.object(self.gate.subprocess, "run", side_effect=OSError("nope")):
            with self.assertRaises(self.gate.Phase2CameraGateError):
                self.gate._run_step("test", ["cmd"], REPO_ROOT, 5)

    def test_main_error_path_returns_nonzero_no_traceback(self) -> None:
        buf = io.StringIO()
        with redirect_stderr(buf):
            code = self.gate.main(
                ["--godot", str(REPO_ROOT / "nope_godot_phase2.exe")]
            )
        self.assertEqual(code, 1)
        stderr_text = buf.getvalue()
        self.assertIn("phase2 camera gate error:", stderr_text)
        self.assertNotIn("Traceback", stderr_text)

    def test_gate_script_contract_and_ci_registration(self) -> None:
        gd = (REPO_ROOT / "Tests" / "godot_e2e" / "phase2_camera_rig.gd").read_text(
            encoding="utf-8"
        )
        for needle in (
            "# SPDX-License-Identifier: GPL-3.0-or-later",
            "extends SceneTree",
            'load("res://scenes/Main.tscn")',
            'ClassDB.instantiate("DataCatalog")',
            'load_data("res://data")',
            'ClassDB.instantiate("CameraRig")',
            "PHASE2_CAMERA_PASS:",
            "PHASE2_CAMERA_FAIL:",
            "configure_from_catalog",
            "set_map_from_catalog",
            "dustbowl_valley",
            "missing_map",
            "reset_camera",
            "set_pivot",
            "_rig.pan(",
            "find_children",
            ".current",
            "zoom_by_notches",
            "rotate_yaw",
            "rotate_pitch",
            "get_last_error",
            "has_map",
            "has_method",
            "get_pivot_x",
            "get_pivot_y",
            "get_ground_z",
            "get_yaw_deg",
            "get_pitch_deg",
            "get_height",
            "get_fov_deg",
            "get_min_height",
            "get_max_height",
            "get_pitch_min_deg",
            "get_pitch_max_deg",
            "get_wheel_zoom_step",
            "get_edge_scroll_px",
            "get_node_or_null(\"Camera3D\") is Camera3D",
            "queue_free()",
            "quit(1)",
            "quit(0)",
        ):
            self.assertIn(needle, gd)
        self.assertNotIn("set_process(", gd)
        proc_idx = gd.index("func _process(")
        body = gd[proc_idx:]
        guard_idx = body.index("if _failed:")
        first_step_idx = body.index("if _step == 1:")
        self.assertLess(guard_idx, first_step_idx)

        ci_text = (REPO_ROOT / "scripts" / "ci_phase0.py").read_text(encoding="utf-8")
        self.assertIn(
            "tools.asset_gen.tests.godot_port.test_phase2_camera_gate", ci_text
        )
        self.assertIn("run_godot_phase2_camera_gate.py", ci_text)

        tscn = (REPO_ROOT / "godot" / "scenes" / "Main.tscn").read_text(
            encoding="utf-8"
        )
        self.assertIn('[node name="CameraRig" type="CameraRig" parent="."]', tscn)
        self.assertIn(
            '[node name="Camera3D" type="Camera3D" parent="CameraRig"]', tscn
        )
        self.assertIn('type="SimRoot"', tscn)
        self.assertIn('[node name="StatusLabel" type="Label3D" parent="."]', tscn)

        rust = (REPO_ROOT / "crates" / "lc-gdext" / "src" / "camera_rig.rs").read_text(
            encoding="utf-8"
        )
        self.assertTrue(rust.startswith("// SPDX-License-Identifier: GPL-3.0-or-later"))
        self.assertNotIn("std::fs", rust)
        self.assertNotIn("fs::", rust)
        self.assertTrue(gd.startswith("# SPDX-License-Identifier: GPL-3.0-or-later"))

        driver = (
            REPO_ROOT / "scripts" / "run_godot_phase2_camera_gate.py"
        ).read_text(encoding="utf-8")
        driver_lines = driver.splitlines()
        self.assertTrue(
            any(
                line.strip() == "# SPDX-License-Identifier: GPL-3.0-or-later"
                for line in driver_lines[:2]
            )
        )
        self.assertNotIn('"--import"', driver)

    def test_run_gate_marker_rejection_cleanup_and_keep_temp(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            base = Path(td)

            def make_owned_root(label: str) -> Path:
                root = base / label
                root.mkdir(parents=True, exist_ok=True)
                return root

            def fake_prepare_project(project_dir: Path) -> None:
                tests_dir = project_dir / "tests"
                tests_dir.mkdir(parents=True, exist_ok=True)
                (tests_dir / "phase2_camera_rig.gd").write_text(
                    "# minimal gate script\n", encoding="utf-8"
                )

            def run_scenario(
                label: str, stdout_text: str, keep_temp: bool
            ) -> tuple[int | None, bool, list[str], bool]:
                root = make_owned_root(label)
                captured: list[list[str]] = []

                def fake_run_step(
                    name: str, cmd, cwd: Path, timeout: int
                ) -> subprocess.CompletedProcess:
                    captured.append(list(cmd))
                    return subprocess.CompletedProcess(
                        list(cmd), 0, stdout_text, ""
                    )

                with (
                    mock.patch.object(
                        self.gate, "prepare_project", side_effect=fake_prepare_project
                    ),
                    mock.patch.object(
                        self.gate.tempfile,
                        "mkdtemp",
                        side_effect=lambda prefix="": str(root),
                    ),
                    mock.patch.object(self.gate, "_run_step", side_effect=fake_run_step),
                    redirect_stdout(io.StringIO()),
                ):
                    try:
                        code = self.gate.run_gate(
                            Path("fake_godot"), keep_temp=keep_temp
                        )
                    except self.gate.Phase2CameraGateError:
                        code = None
                cmd = captured[0] if captured else []
                return code, root.exists(), cmd, bool(captured)

            # (a) exit 0 but missing PASS marker raises and removes owned root.
            code, exists, cmd, called = run_scenario(
                "no_marker", "PHASE2_CAMERA_FAIL: nope", keep_temp=False
            )
            self.assertIsNone(code)
            self.assertFalse(exists)
            self.assertTrue(called)
            self.assertIn("--headless", cmd)
            self.assertIn("--path", cmd)
            self.assertIn("--script", cmd)
            self.assertNotIn("--import", cmd)

            # (b) PASS marker returns 0 and removes owned root.
            code, exists, cmd, called = run_scenario(
                "with_marker", "ok\nPHASE2_CAMERA_PASS: all good", keep_temp=False
            )
            self.assertEqual(code, 0)
            self.assertFalse(exists)
            self.assertTrue(called)
            self.assertIn("--headless", cmd)
            self.assertNotIn("--import", cmd)

            # (c) keep_temp returns 0 and keeps owned root.
            code, exists, cmd, called = run_scenario(
                "keep_temp", "PHASE2_CAMERA_PASS: all good", keep_temp=True
            )
            self.assertEqual(code, 0)
            self.assertTrue(exists)
            self.assertTrue(called)
            self.assertIn("--script", cmd)
            self.assertNotIn("--import", cmd)

            # (d) an unusable work_root normalizes to Phase2CameraGateError.
            bad_root = base / "not_a_directory"
            bad_root.write_text("x", encoding="utf-8")
            with self.assertRaises(self.gate.Phase2CameraGateError):
                self.gate.run_gate(Path("fake_godot"), work_root=bad_root)


if __name__ == "__main__":
    unittest.main()
