# SPDX-License-Identifier: GPL-3.0-or-later
"""Pure-stdlib tests for the Phase 2 world input gate driver and script contracts."""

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


class Phase2WorldInputGateTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.gate = _load_script_module(
            "run_godot_phase2_world_input_gate_script",
            "run_godot_phase2_world_input_gate.py",
        )

    def test_find_godot_and_error_lines(self) -> None:
        bogus = str(REPO_ROOT / "definitely_missing_godot_phase2_world_input.exe")
        with self.assertRaises(self.gate.Phase2WorldInputGateError):
            self.gate.find_godot(bogus)
        with tempfile.TemporaryDirectory() as td:
            fake = Path(td) / "godot_fake"
            fake.write_bytes(b"x")
            self.assertEqual(self.gate.find_godot(str(fake)), fake.resolve())
        expected_lib = "lc_gdext.dll" if os.name == "nt" else "liblc_gdext.so"
        self.assertEqual(self.gate.native_library_name(), expected_lib)
        error_lines = self.gate._find_error_lines(
            "ok\nERROR: x\nPHASE2_WORLD_INPUT_FAIL: y\nwarn"
        )
        self.assertEqual(len(error_lines), 2)

    def test_prepare_project_copies_fixture_data_scenes_and_script(self) -> None:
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
                b'[node name="InputController" type="InputController" parent="."]\n'
                b'[node name="WorldInput" type="WorldInput" parent="."]\n'
            )
            lib_name = self.gate.native_library_name()
            lib_bytes = b"fake extension library"
            (fake_godot / "project.godot").write_bytes(project_text)
            (fake_godot / "LiberatedCommander.gdextension").write_bytes(gdextension_text)
            (fake_godot / "icon.png").write_bytes(icon_bytes)
            (fake_godot / "scenes" / "Main.tscn").write_bytes(scene_text)
            (fake_godot / "bin" / lib_name).write_bytes(lib_bytes)

            gate_source = root / "phase2_world_source.gd"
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
                    b'type="WorldInput"',
                    (project_dir / "scenes" / "Main.tscn").read_bytes(),
                )
                self.assertEqual(
                    (project_dir / "bin" / lib_name).read_bytes(), lib_bytes
                )
                self.assertEqual(
                    (project_dir / "tests" / "phase2_world_input.gd").read_bytes(),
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
                self.assertFalse((project_dir / "shaders").exists())
                self.assertFalse((project_dir / "tests" / "models").exists())

                (fake_godot / "bin" / lib_name).unlink()
                with self.assertRaises(self.gate.Phase2WorldInputGateError):
                    self.gate.prepare_project(root / "project_missing")

    def test_run_step_normalizes_failures_and_timeouts(self) -> None:
        with mock.patch.object(
            self.gate.subprocess,
            "run",
            return_value=subprocess.CompletedProcess(["cmd"], 0, "ok", "ERROR: bad"),
        ):
            with self.assertRaises(self.gate.Phase2WorldInputGateError):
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
            with self.assertRaises(self.gate.Phase2WorldInputGateError):
                self.gate._run_step("test", ["cmd"], REPO_ROOT, 5)
        with mock.patch.object(self.gate.subprocess, "run", side_effect=OSError("nope")):
            with self.assertRaises(self.gate.Phase2WorldInputGateError):
                self.gate._run_step("test", ["cmd"], REPO_ROOT, 5)

    def test_main_error_path_returns_nonzero_no_traceback(self) -> None:
        buf = io.StringIO()
        with redirect_stderr(buf):
            code = self.gate.main(
                ["--godot", str(REPO_ROOT / "nope_godot_phase2_world_input.exe")]
            )
        self.assertEqual(code, 1)
        stderr_text = buf.getvalue()
        self.assertIn("phase2 world input gate error:", stderr_text)
        self.assertNotIn("Traceback", stderr_text)

    def test_gate_script_contract_and_ci_registration(self) -> None:
        gd = (REPO_ROOT / "Tests" / "godot_e2e" / "phase2_world_input.gd").read_text(
            encoding="utf-8"
        )
        for needle in (
            "# SPDX-License-Identifier: GPL-3.0-or-later",
            "extends SceneTree",
            'load("res://scenes/Main.tscn")',
            'ClassDB.instantiate("DataCatalog")',
            'load_data("res://data")',
            "PHASE2_WORLD_INPUT_PASS:",
            "PHASE2_WORLD_INPUT_FAIL:",
            "configure_from_catalog",
            "is_configured",
            "handle_input_event",
            "is_pointer_pressed",
            "get_press_button",
            "set_local_player",
            "get_local_player",
            "get_last_route",
            "get_last_pick_slot",
            "has_last_target",
            "get_last_target_x",
            "get_last_target_y",
            "get_last_error",
            "issue_context_order",
            "get_pending_command_count",
            "get_applied_command_count",
            "get_rejected_command_count",
            "get_entity_brain_order",
            "get_entity_brain_order_target_slot",
            "get_entity_brain_order_target_x_raw",
            "get_entity_brain_order_target_y_raw",
            '"unknown context order kind"',
            '"context order is not supported by simulation"',
            '"context order has no units"',
            '"context order target coordinate is invalid"',
            '"invalid local player"',
            '"context order target is invalid"',
            "load_debug_scenario_from_catalog",
            "queue_free()",
            "quit(1)",
            "quit(0)",
        ):
            self.assertIn(needle, gd)
        self.assertNotIn("set_process(", gd)
        self.assertTrue(gd.endswith("\n"))

        ci_text = (REPO_ROOT / "scripts" / "ci_phase0.py").read_text(encoding="utf-8")
        self.assertIn(
            "tools.asset_gen.tests.godot_port.test_phase2_world_input_gate", ci_text
        )
        self.assertIn("run_godot_phase2_world_input_gate.py", ci_text)

        input_idx = ci_text.index("run_godot_phase2_input_controller_gate.py")
        world_idx = ci_text.index("run_godot_phase2_world_input_gate.py")
        self.assertGreater(world_idx, input_idx)

        inp_mod_idx = ci_text.index(
            "tools.asset_gen.tests.godot_port.test_phase2_input_controller_gate"
        )
        world_mod_idx = ci_text.index(
            "tools.asset_gen.tests.godot_port.test_phase2_world_input_gate"
        )
        self.assertGreater(world_mod_idx, inp_mod_idx)

        tscn = (REPO_ROOT / "godot" / "scenes" / "Main.tscn").read_text(
            encoding="utf-8"
        )
        self.assertIn('[node name="WorldInput" type="WorldInput" parent="."]', tscn)
        ic_node_idx = tscn.index(
            '[node name="InputController" type="InputController" parent="."]'
        )
        wi_node_idx = tscn.index(
            '[node name="WorldInput" type="WorldInput" parent="."]'
        )
        cam_node_idx = tscn.index('[node name="CameraRig" type="CameraRig" parent="."]')
        self.assertLess(ic_node_idx, wi_node_idx)
        self.assertLess(wi_node_idx, cam_node_idx)

        rust_path = REPO_ROOT / "crates" / "lc-gdext" / "src" / "world_input.rs"
        if rust_path.is_file():
            rust = rust_path.read_text(encoding="utf-8")
            self.assertTrue(rust.startswith("// SPDX-License-Identifier: GPL-3.0-or-later"))
            self.assertNotIn("std::fs", rust)
            self.assertNotIn("fs::", rust)

        context_orders_rust_path = REPO_ROOT / "crates" / "lc-gdext" / "src" / "context_orders.rs"
        if context_orders_rust_path.is_file():
            context_orders_rust = context_orders_rust_path.read_text(encoding="utf-8")
            self.assertTrue(
                context_orders_rust.startswith("// SPDX-License-Identifier: GPL-3.0-or-later")
            )
            self.assertNotIn("std::fs", context_orders_rust)
            self.assertNotIn("fs::", context_orders_rust)
        driver = (
            REPO_ROOT / "scripts" / "run_godot_phase2_world_input_gate.py"
        ).read_text(encoding="utf-8")
        driver_lines = driver.splitlines()
        self.assertTrue(
            any(
                line.strip() == "# SPDX-License-Identifier: GPL-3.0-or-later"
                for line in driver_lines[:2]
            )
        )
        self.assertNotIn('"--import"', driver)

        self.assertTrue(gd.startswith("# SPDX-License-Identifier: GPL-3.0-or-later"))

        new_files = [
            REPO_ROOT / "Tests" / "godot_e2e" / "phase2_world_input.gd",
            REPO_ROOT / "scripts" / "run_godot_phase2_world_input_gate.py",
            REPO_ROOT
            / "tools"
            / "asset_gen"
            / "tests"
            / "godot_port"
            / "test_phase2_world_input_gate.py",
        ]
        if rust_path.is_file():
            new_files.append(rust_path)
        context_orders_path = REPO_ROOT / "crates" / "lc-gdext" / "src" / "context_orders.rs"
        if context_orders_path.is_file():
            new_files.append(context_orders_path)
        for path in new_files:
            text = path.read_text(encoding="utf-8")
            header_lines = [line.strip() for line in text.splitlines()[:2]]
            self.assertTrue(
                "// SPDX-License-Identifier: GPL-3.0-or-later" in header_lines
                or "# SPDX-License-Identifier: GPL-3.0-or-later" in header_lines,
                path,
            )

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
                (tests_dir / "phase2_world_input.gd").write_text(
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
                    except self.gate.Phase2WorldInputGateError:
                        code = None
                cmd = captured[0] if captured else []
                return code, root.exists(), cmd, bool(captured)

            code, exists, cmd, called = run_scenario(
                "no_marker", "PHASE2_WORLD_INPUT_FAIL: nope", keep_temp=False
            )
            self.assertIsNone(code)
            self.assertFalse(exists)
            self.assertTrue(called)
            self.assertIn("--headless", cmd)
            self.assertIn("--path", cmd)
            self.assertIn("--script", cmd)
            self.assertNotIn("--import", cmd)

            code, exists, cmd, called = run_scenario(
                "with_marker", "ok\nPHASE2_WORLD_INPUT_PASS: all good", keep_temp=False
            )
            self.assertEqual(code, 0)
            self.assertFalse(exists)
            self.assertTrue(called)
            self.assertIn("--headless", cmd)
            self.assertNotIn("--import", cmd)

            code, exists, cmd, called = run_scenario(
                "keep_temp", "ok\nPHASE2_WORLD_INPUT_PASS: all good", keep_temp=True
            )
            self.assertEqual(code, 0)
            self.assertTrue(exists)
            self.assertTrue(called)
            self.assertIn("--script", cmd)
            self.assertNotIn("--import", cmd)

            bad_root = base / "not_a_directory"
            bad_root.write_text("x", encoding="utf-8")
            with self.assertRaises(self.gate.Phase2WorldInputGateError):
                self.gate.run_gate(Path("fake_godot"), work_root=bad_root)


if __name__ == "__main__":
    unittest.main()
