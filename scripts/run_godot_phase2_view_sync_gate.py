#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Cross-platform runner for the Phase 2 headless Godot view sync gate."""

from __future__ import annotations

import argparse
import glob
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import List, Optional, Sequence

REPO_ROOT = Path(__file__).resolve().parent.parent

GATE_SCRIPT_SOURCE = REPO_ROOT / "Tests" / "godot_e2e" / "phase2_view_sync.gd"
GODOT_DIR = REPO_ROOT / "godot"
FIXTURE_DATA_DIR = REPO_ROOT / "crates" / "lc-data" / "tests" / "fixtures" / "data"

ERROR_MARKERS = (
    "ERROR:",
    "SCRIPT ERROR",
    "Parse Error",
    "Failed to load GDExtension",
    "Can't open dynamic library",
    "PHASE2_VIEW_SYNC_FAIL:",
)


class Phase2ViewSyncGateError(ValueError):
    """Typed error raised on any Phase 2 view sync gate setup or execution failure."""


def native_library_name() -> str:
    return "lc_gdext.dll" if os.name == "nt" else "liblc_gdext.so"


def find_godot(explicit: Optional[str]) -> Path:
    if explicit:
        path = Path(explicit)
        if not path.is_file():
            raise Phase2ViewSyncGateError(f"--godot path not found: {explicit}")
        return path.resolve()
    env_godot = os.environ.get("GODOT_EXE")
    if env_godot and Path(env_godot).is_file():
        return Path(env_godot).resolve()
    local = os.environ.get("LOCALAPPDATA")
    if local:
        hits = sorted(
            glob.glob(str(Path(local) / "Programs" / "Godot" / "*" / "Godot_v*-stable_win64.exe"))
        )
        if hits:
            return Path(hits[-1]).resolve()
    for name in ("godot4", "godot"):
        found = shutil.which(name)
        if found:
            return Path(found).resolve()
    raise Phase2ViewSyncGateError("Godot 4 executable not found; pass --godot or set GODOT_EXE")


def _find_error_lines(text: str) -> List[str]:
    return [line for line in text.splitlines() if any(marker in line for marker in ERROR_MARKERS)]


def _run_step(
    name: str, cmd: Sequence[str], cwd: Path, timeout: int
) -> subprocess.CompletedProcess:
    try:
        proc = subprocess.run(
            list(cmd),
            cwd=str(cwd),
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout,
        )
    except subprocess.TimeoutExpired as exc:
        raise Phase2ViewSyncGateError(f"{name} timed out after {timeout}s") from exc
    except OSError as exc:
        raise Phase2ViewSyncGateError(f"{name} failed to start: {exc}") from exc
    combined = (proc.stdout or "") + "\n" + (proc.stderr or "")
    error_lines = _find_error_lines(combined)
    if proc.returncode != 0 or error_lines:
        tail = "\n".join(combined.splitlines()[-20:])
        raise Phase2ViewSyncGateError(
            f"{name} failed (exit={proc.returncode}, errors={error_lines[:3]}):\n{tail}"
        )
    return proc


_TURRETED_SCENE = """[gd_scene load_steps=3 format=3]

[sub_resource type="StandardMaterial3D" id="StandardMaterial3D_1"]
resource_name = "HOUSECOLOR_Test"

[sub_resource type="BoxMesh" id="BoxMesh_1"]
material = SubResource("StandardMaterial3D_1")

[node name="Root" type="Node3D"]

[node name="Body" type="MeshInstance3D" parent="."]
mesh = SubResource("BoxMesh_1")

[node name="Armor" type="MeshInstance3D" parent="."]
mesh = SubResource("BoxMesh_1")

[node name="TURRET" type="Node3D" parent="."]

[node name="PITCH" type="Node3D" parent="TURRET"]

[node name="MUZZLEFX01" type="Node3D" parent="TURRET/PITCH"]
"""

_ANIMATED_SCENE = """[gd_scene load_steps=8 format=3]

[sub_resource type="StandardMaterial3D" id="StandardMaterial3D_1"]
resource_name = "HOUSECOLOR_Test"

[sub_resource type="BoxMesh" id="BoxMesh_1"]
material = SubResource("StandardMaterial3D_1")

[sub_resource type="Animation" id="Animation_Idle"]
length = 1.0

[sub_resource type="Animation" id="Animation_Walk"]
length = 1.0

[sub_resource type="Animation" id="Animation_Fire"]
length = 1.0

[sub_resource type="Animation" id="Animation_Die"]
length = 1.0

[sub_resource type="AnimationLibrary" id="AnimationLibrary_1"]
_data = {
&"Idle": SubResource("Animation_Idle"),
&"Walk": SubResource("Animation_Walk"),
&"Fire": SubResource("Animation_Fire"),
&"Die": SubResource("Animation_Die")
}

[node name="Root" type="Node3D"]

[node name="Body" type="MeshInstance3D" parent="."]
mesh = SubResource("BoxMesh_1")

[node name="Armor" type="MeshInstance3D" parent="."]
mesh = SubResource("BoxMesh_1")

[node name="AnimationPlayer" type="AnimationPlayer" parent="."]
libraries = {
&"": SubResource("AnimationLibrary_1")
}
"""

MODEL_SCENES = {
    "CoalitionMBT": _TURRETED_SCENE,
    "SyndicateMBT": _TURRETED_SCENE,
    "CoalitionAssaultTrooper": _ANIMATED_SCENE,
    "SyndicateShockTrooper": _ANIMATED_SCENE,
}


def prepare_project(project_dir: Path) -> None:
    """Populate a temporary Godot project with fixture data and synthetic model scenes."""
    project_dir.mkdir(parents=True, exist_ok=True)
    for name in ("project.godot", "LiberatedCommander.gdextension", "icon.png"):
        source = GODOT_DIR / name
        if not source.is_file():
            raise Phase2ViewSyncGateError(f"missing Godot project file: {source}")
        shutil.copy2(source, project_dir / name)

    scenes_source = GODOT_DIR / "scenes"
    if not scenes_source.is_dir():
        raise Phase2ViewSyncGateError(f"missing Godot scenes directory: {scenes_source}")
    shutil.copytree(scenes_source, project_dir / "scenes")

    shaders_source = GODOT_DIR / "shaders"
    if not shaders_source.is_dir():
        raise Phase2ViewSyncGateError(f"missing Godot shaders directory: {shaders_source}")
    shutil.copytree(shaders_source, project_dir / "shaders")

    bin_dir = project_dir / "bin"
    bin_dir.mkdir(parents=True, exist_ok=True)
    lib_name = native_library_name()
    lib_source = GODOT_DIR / "bin" / lib_name
    if not lib_source.is_file():
        raise Phase2ViewSyncGateError(
            f"GDExtension library missing at {lib_source} - run scripts/dev_build.ps1 / .sh first"
        )
    shutil.copy2(lib_source, bin_dir / lib_name)

    tests_dir = project_dir / "tests"
    tests_dir.mkdir(parents=True, exist_ok=True)
    if not GATE_SCRIPT_SOURCE.is_file():
        raise Phase2ViewSyncGateError(f"missing gate script: {GATE_SCRIPT_SOURCE}")
    shutil.copy2(GATE_SCRIPT_SOURCE, tests_dir / "phase2_view_sync.gd")

    models_dir = tests_dir / "models"
    models_dir.mkdir(parents=True, exist_ok=True)
    for model_name, content in MODEL_SCENES.items():
        (models_dir / (model_name + ".tscn")).write_text(
            content, encoding="utf-8", newline="\n"
        )

    if not FIXTURE_DATA_DIR.is_dir():
        raise Phase2ViewSyncGateError(f"missing fixture data directory: {FIXTURE_DATA_DIR}")
    shutil.copytree(FIXTURE_DATA_DIR, project_dir / "data")

    godot_meta = project_dir / ".godot"
    godot_meta.mkdir(parents=True, exist_ok=True)
    (godot_meta / "extension_list.cfg").write_text(
        "res://LiberatedCommander.gdextension\n", encoding="utf-8", newline="\n"
    )


def run_gate(
    godot: Path,
    *,
    keep_temp: bool = False,
    work_root: Optional[Path] = None,
) -> int:
    owns_temp = work_root is None
    root: Optional[Path] = None
    started = time.time()
    try:
        if owns_temp:
            root = Path(tempfile.mkdtemp(prefix="lc_phase2_view_sync_gate_"))
        else:
            root = Path(work_root)
            if root.is_file():
                raise Phase2ViewSyncGateError(f"work root is not a directory: {root}")
            root.mkdir(parents=True, exist_ok=True)
        project_dir = root / "project"
        prepare_project(project_dir)
        proc = _run_step(
            "Godot Phase 2 view sync gate",
            [
                str(godot),
                "--headless",
                "--path",
                str(project_dir),
                "--script",
                str(project_dir / "tests" / "phase2_view_sync.gd"),
            ],
            project_dir,
            120,
        )
        if "PHASE2_VIEW_SYNC_PASS:" not in (proc.stdout or ""):
            raise Phase2ViewSyncGateError("gate completed without PHASE2_VIEW_SYNC_PASS marker")
        elapsed = round(time.time() - started, 2)
        print((proc.stdout or "").strip())
        print(f"Phase 2 view sync gate: PASS (headless fixture run, {elapsed}s)")
        return 0
    except Phase2ViewSyncGateError:
        raise
    except (OSError, ValueError, KeyError, IndexError, TypeError, OverflowError, RecursionError) as exc:
        raise Phase2ViewSyncGateError(f"phase 2 view sync gate failed: {exc}") from exc
    finally:
        if owns_temp and root is not None:
            if keep_temp:
                print(f"[keep-temp] {root}")
            else:
                shutil.rmtree(root, ignore_errors=True)


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--godot", default=None)
    parser.add_argument("--keep-temp", action="store_true")
    args = parser.parse_args(argv)
    try:
        godot = find_godot(args.godot)
        return run_gate(godot, keep_temp=args.keep_temp)
    except Phase2ViewSyncGateError as exc:
        print(f"phase2 view sync gate error: {exc}", file=sys.stderr)
        return 1
    except (OSError, ValueError, KeyError, IndexError, TypeError, OverflowError, RecursionError) as exc:
        print(f"phase2 view sync gate error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())