# SPDX-License-Identifier: GPL-3.0-or-later
"""Unit tests for Phase 0 CI, review-diff, and Godot E2E runner scripts (no builds, no skips)."""

from __future__ import annotations

import importlib.util
import os
import tempfile
import unittest
from pathlib import Path
from unittest import mock

REPO_ROOT = Path(__file__).resolve().parents[4]
SCRIPTS_DIR = REPO_ROOT / "scripts"


def _load_script_module(name: str, filename: str):
    spec = importlib.util.spec_from_file_location(name, SCRIPTS_DIR / filename)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class CiAndE2EScriptTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.ci_phase0 = _load_script_module("ci_phase0", "ci_phase0.py")
        cls.run_e2e = _load_script_module("run_godot_e2e", "run_godot_e2e.py")
        cls.make_diff = _load_script_module("make_review_diff", "make_review_diff.py")

    def test_explicit_nonexistent_godot_path_raises_never_falls_back(self):
        bogus = str(REPO_ROOT / "definitely_missing_godot_binary_12345.exe")
        with mock.patch.dict(os.environ, {"GODOT_EXE": bogus}):
            with self.assertRaises(RuntimeError):
                self.ci_phase0.find_godot(bogus)
            with self.assertRaises(RuntimeError):
                self.run_e2e.find_godot(bogus)
        # Even when a real Godot binary exists at GODOT_EXE, a bogus explicit --godot must fail.
        env_real = os.environ.get("GODOT_EXE", "")
        with mock.patch.dict(os.environ, {"GODOT_EXE": env_real}):
            with self.assertRaises(RuntimeError):
                self.ci_phase0.find_godot(bogus)
            with self.assertRaises(RuntimeError):
                self.run_e2e.find_godot(bogus)

    def test_explicit_valid_godot_path_resolves(self):
        with tempfile.TemporaryDirectory() as td:
            fake_exe = Path(td) / "fake_godot"
            fake_exe.write_bytes(b"stub")
            self.assertEqual(Path(self.ci_phase0.find_godot(str(fake_exe))), fake_exe.resolve())
            self.assertEqual(self.run_e2e.find_godot(str(fake_exe)), fake_exe.resolve())

    def test_e2e_script_path_matches_tracked_case_and_location(self):
        self.assertEqual(
            self.run_e2e.E2E_SCRIPT,
            REPO_ROOT / "Tests" / "godot_e2e" / "phase0_sim_root_e2e.gd",
        )
        self.assertTrue(self.run_e2e.E2E_SCRIPT.is_file(), self.run_e2e.E2E_SCRIPT)

    def test_gdscript_e2e_null_and_failure_guards_present(self):
        text = self.run_e2e.E2E_SCRIPT.read_text(encoding="utf-8")
        # _sim is untyped (Variant) so GDExtension methods never trip static Node member checks.
        self.assertIn("var _sim = null", text)
        self.assertNotIn("var _sim: Node", text)
        # _fail sets _failed and requests exit code 1.
        self.assertIn("_failed = true", text)
        self.assertIn("quit(1)", text)
        # _process guards _failed and null references before touching _sim methods.
        proc_idx = text.index("func _process(")
        body = text[proc_idx:]
        guard_idx = body.index("if _failed:")
        first_tick_idx = body.index("_sim.get_tick()")
        self.assertLess(guard_idx, first_tick_idx)
        self.assertIn("if _sim == null or _label == null", body)
        # Never call Node-only set_process on SceneTree (MainLoop has no set_process).
        self.assertNotIn("set_process(", text)

    def test_workflow_triggers_cover_e2e_scripts_and_matrix(self):
        wf = (REPO_ROOT / ".github" / "workflows" / "godot-port.yml").read_text(encoding="utf-8")
        self.assertIn("ubuntu-latest", wf)
        self.assertIn("windows-latest", wf)
        self.assertIn("Godot_v4.7.2-stable_linux.x86_64.zip", wf)
        self.assertIn("Godot_v4.7.2-stable_win64.exe.zip", wf)
        self.assertIn("python scripts/ci_phase0.py", wf)
        # Extract both path filter blocks (push and pull_request) and assert Tests/** covered.
        self.assertGreaterEqual(wf.count('"Tests/**"'), 2, "both push and pull_request must watch Tests/**")

    def test_all_godot_port_test_modules_listed_in_ci_script(self):
        test_dir = REPO_ROOT / "tools" / "asset_gen" / "tests" / "godot_port"
        on_disk = sorted(
            f"tools.asset_gen.tests.godot_port.{p.stem}"
            for p in test_dir.glob("test_*.py")
        )
        self.assertEqual(sorted(self.ci_phase0.GODOT_PORT_TEST_MODULES), on_disk)

    def test_make_review_diff_skips_unchanged_tracked_files(self):
        with tempfile.TemporaryDirectory() as td:
            out = Path(td) / "review.diff"
            # LICENSE.md is tracked and unmodified (verified via diff output exclusion below).
            self.make_diff.build_diff(["LICENSE.md", ".github/workflows/godot-port.yml"], out)
            content = out.read_text(encoding="utf-8")
        self.assertNotIn("=== NEW UNTRACKED FILE: LICENSE.md ===", content)
        self.assertNotIn("=== NEW UNTRACKED FILE: .gitattributes ===", content)


if __name__ == "__main__":
    unittest.main()
