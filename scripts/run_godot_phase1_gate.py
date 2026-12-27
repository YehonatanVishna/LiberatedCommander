#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Cross-platform runner for the Phase 1 Godot exit gate (PCK-only headless run)."""

from __future__ import annotations

import argparse
import glob
import importlib.util
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import List, Optional, Sequence

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from tools.asset_gen.godot_port import phase1_fixture

GATE_SCRIPT_SOURCE = REPO_ROOT / "Tests" / "godot_e2e" / "phase1_exit_gate.gd"
SHADER_SOURCE = REPO_ROOT / "godot" / "shaders" / "team_color.gdshader"
GODOT_DIR = REPO_ROOT / "godot"

ERROR_MARKERS = (
    "ERROR:",
    "SCRIPT ERROR",
    "Parse Error",
    "Failed to load GDExtension",
    "Can't open dynamic library",
    "PHASE1_GATE_FAIL:",
)

PRESET_NAME = "Phase1Gate"


class Phase1GateError(ValueError):
    """Typed error raised on any Phase 1 gate setup, export, or execution failure."""


def native_library_name() -> str:
    return "lc_gdext.dll" if os.name == "nt" else "liblc_gdext.so"


def find_godot(explicit: Optional[str]) -> Path:
    if explicit:
        path = Path(explicit)
        if not path.is_file():
            raise Phase1GateError(f"--godot path not found: {explicit}")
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
    raise Phase1GateError("Godot 4 executable not found; pass --godot or set GODOT_EXE")


def export_preset_text() -> str:
    return (
        "[preset.0]\n"
        f'name="{PRESET_NAME}"\n'
        'platform="Linux"\n'
        "runnable=true\n"
        'export_filter="all_resources"\n'
        'include_filter="*.data,*.gd,*.gdshader,*.txt"\n'
        'exclude_filter=""\n'
        'export_path="game.pck"\n'
        "\n"
        "[preset.0.options]\n"
        "binary_format/embed_pck=false\n"
    )


def _load_export_godot_module():
    spec = importlib.util.spec_from_file_location(
        "export_godot_script", REPO_ROOT / "tools" / "asset_gen" / "export_godot.py"
    )
    if spec is None or spec.loader is None:
        raise Phase1GateError("cannot load tools/asset_gen/export_godot.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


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
        raise Phase1GateError(f"{name} timed out after {timeout}s") from exc
    except OSError as exc:
        raise Phase1GateError(f"{name} failed to start: {exc}") from exc
    combined = (proc.stdout or "") + "\n" + (proc.stderr or "")
    error_lines = _find_error_lines(combined)
    if proc.returncode != 0 or error_lines:
        tail = "\n".join(combined.splitlines()[-20:])
        raise Phase1GateError(
            f"{name} failed (exit={proc.returncode}, errors={error_lines[:3]}):\n{tail}"
        )
    return proc


def prepare_project(project_dir: Path, work_root: Path) -> None:
    """Populate a temporary Godot project with the exported synthetic asset fixture."""
    project_dir.mkdir(parents=True, exist_ok=True)
    for name in ("project.godot", "LiberatedCommander.gdextension", "icon.png"):
        source = GODOT_DIR / name
        if not source.is_file():
            raise Phase1GateError(f"missing Godot project file: {source}")
        shutil.copy2(source, project_dir / name)
    for dirname in ("scenes", "shaders"):
        source = GODOT_DIR / dirname
        if not source.is_dir():
            raise Phase1GateError(f"missing Godot project directory: {source}")
        shutil.copytree(source, project_dir / dirname)
    bin_dir = project_dir / "bin"
    bin_dir.mkdir(parents=True, exist_ok=True)
    lib_name = native_library_name()
    lib_source = GODOT_DIR / "bin" / lib_name
    if not lib_source.is_file():
        raise Phase1GateError(
            f"GDExtension library missing at {lib_source} - run scripts/dev_build.ps1 / .sh first"
        )
    shutil.copy2(lib_source, bin_dir / lib_name)
    tests_dir = project_dir / "tests"
    tests_dir.mkdir(parents=True, exist_ok=True)
    if not GATE_SCRIPT_SOURCE.is_file():
        raise Phase1GateError(f"missing gate script: {GATE_SCRIPT_SOURCE}")
    shutil.copy2(GATE_SCRIPT_SOURCE, tests_dir / "phase1_exit_gate.gd")
    if not SHADER_SOURCE.is_file():
        raise Phase1GateError(f"missing team-color shader: {SHADER_SOURCE}")

    assets_in = work_root / "assets_in"
    fonts_dir = work_root / "fonts_src"
    phase1_fixture.build_fixture_assets(assets_in, fonts_dir)
    export_module = _load_export_godot_module()
    try:
        export_module.export_all(
            assets_in,
            project_dir / "assets",
            project_dir / "data",
            project_dir / "licenses",
            font_search_dirs=[fonts_dir],
            require_all_fonts=True,
        )
    except (OSError, ValueError, KeyError, IndexError, TypeError, OverflowError, RecursionError) as exc:
        raise Phase1GateError(f"fixture export failed: {exc}") from exc
    # Synthetic SFNT bytes pass the exporter's structural validator but are not
    # full font faces; keep Godot's importer from parsing them during the gate.
    (project_dir / "assets" / "fonts" / ".gdignore").write_text("", encoding="utf-8")
    (project_dir / "export_presets.cfg").write_text(
        export_preset_text(), encoding="utf-8", newline="\n"
    )


def run_gate(
    godot: Path,
    *,
    keep_temp: bool = False,
    work_root: Optional[Path] = None,
) -> int:
    owns_temp = work_root is None
    if owns_temp:
        root = Path(tempfile.mkdtemp(prefix="lc_phase1_gate_"))
    else:
        root = Path(work_root)
        root.mkdir(parents=True, exist_ok=True)
    started = time.time()
    try:
        project_dir = root / "project"
        prepare_project(project_dir, root)
        _run_step(
            "Godot --import",
            [str(godot), "--headless", "--path", str(project_dir), "--import"],
            REPO_ROOT,
            300,
        )
        run_dir = root / "run"
        (run_dir / "bin").mkdir(parents=True, exist_ok=True)
        pck_path = run_dir / "game.pck"
        _run_step(
            "Godot --export-pack",
            [
                str(godot),
                "--headless",
                "--path",
                str(project_dir),
                "--export-pack",
                PRESET_NAME,
                str(pck_path),
            ],
            REPO_ROOT,
            180,
        )
        if not pck_path.is_file() or pck_path.stat().st_size <= 0:
            raise Phase1GateError(f"PCK export did not produce {pck_path}")
        shutil.copy2(
            GODOT_DIR / "bin" / native_library_name(),
            run_dir / "bin" / native_library_name(),
        )
        proc = _run_step(
            "Godot Phase 1 gate (PCK)",
            [
                str(godot),
                "--headless",
                "--main-pack",
                str(pck_path),
                "--script",
                "res://tests/phase1_exit_gate.gd",
            ],
            run_dir,
            180,
        )
        if "PHASE1_GATE_PASS:" not in (proc.stdout or ""):
            raise Phase1GateError("gate completed without PHASE1_GATE_PASS marker")
        elapsed = round(time.time() - started, 2)
        print((proc.stdout or "").strip())
        print(f"Phase 1 gate: PASS (PCK-only headless run, {elapsed}s)")
        return 0
    except Phase1GateError:
        raise
    except (OSError, ValueError, KeyError, IndexError, TypeError, OverflowError, RecursionError) as exc:
        raise Phase1GateError(f"phase 1 gate failed: {exc}") from exc
    finally:
        if owns_temp:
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
    except Phase1GateError as exc:
        print(f"phase1 gate error: {exc}", file=sys.stderr)
        return 1
    except (OSError, ValueError, KeyError, IndexError, TypeError, OverflowError, RecursionError) as exc:
        print(f"phase1 gate error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
