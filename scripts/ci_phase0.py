#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Self-contained Phase 0 CI verification (works on clean checkout without pre-existing build/).

Runs on Windows and Linux. Does not write tracked files into the repository.
"""

from __future__ import annotations

import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import Dict, List, Optional, Sequence

REPO_ROOT = Path(__file__).resolve().parent.parent

GODOT_PORT_TEST_MODULES = [
    "tools.asset_gen.tests.godot_port.test_review_guard",
    "tools.asset_gen.tests.godot_port.test_ini_and_map_readers",
    "tools.asset_gen.tests.godot_port.test_command_overlay_and_effects",
    "tools.asset_gen.tests.godot_port.test_spec_freeze",
    "tools.asset_gen.tests.godot_port.test_ci_and_e2e_scripts",
    "tools.asset_gen.tests.godot_port.test_c1_oracle",
    "tools.asset_gen.tests.godot_port.test_c2_oracle",
    "tools.asset_gen.tests.godot_port.test_c3_oracle",
    "tools.asset_gen.tests.godot_port.test_image_codecs_and_mapped_images",
    "tools.asset_gen.tests.godot_port.test_w3d_and_glb_exporter",
    "tools.asset_gen.tests.godot_port.test_media_and_cursor_exporters",
    "tools.asset_gen.tests.godot_port.test_data_tables_exporter",
    "tools.asset_gen.tests.godot_port.test_maps_and_orchestrator_exporters",
    "tools.asset_gen.tests.godot_port.test_phase1_gate_and_lc_data_fixture",
    "tools.asset_gen.tests.godot_port.test_phase2_camera_gate",
    "tools.asset_gen.tests.godot_port.test_phase2_map_view_gate",
    "tools.asset_gen.tests.godot_port.test_phase2_view_sync_gate",
    "tools.asset_gen.tests.godot_port.test_phase2_selection_gate",
    "tools.asset_gen.tests.godot_port.test_phase2_input_controller_gate",
    "tools.asset_gen.tests.godot_port.test_phase2_world_input_gate",
]


def find_cargo() -> str:
    for candidate in (
        Path.home() / ".cargo" / "bin" / ("cargo.exe" if os.name == "nt" else "cargo"),
    ):
        if candidate.is_file():
            return str(candidate)
    found = shutil.which("cargo")
    if not found:
        raise RuntimeError("cargo not found")
    return found


def find_godot(explicit: Optional[str]) -> str:
    if explicit:
        p = Path(explicit)
        if not p.is_file():
            raise RuntimeError(f"--godot path not found: {explicit}")
        return str(p.resolve())
    env_g = os.environ.get("GODOT_EXE")
    if env_g and Path(env_g).is_file():
        return env_g
    for name in ("godot4", "godot"):
        found = shutil.which(name)
        if found:
            return found
    local = Path(os.environ.get("LOCALAPPDATA", ""))
    if str(local):
        import glob

        hits = sorted(glob.glob(str(local / "Programs" / "Godot" / "*" / "Godot_v*-stable_win64.exe")))
        if hits:
            return hits[-1]
    raise RuntimeError("Godot 4 not found; pass --godot or set GODOT_EXE")


def run_step(name: str, cmd: Sequence[str], env: Dict[str, str], timeout: int = 900) -> subprocess.CompletedProcess:
    t0 = time.time()
    p = subprocess.run(
        list(cmd),
        cwd=str(REPO_ROOT),
        env=env,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=timeout,
    )
    dt = round(time.time() - t0, 2)
    ok = p.returncode == 0
    print(f"[{'PASS' if ok else 'FAIL'}] {name} ({dt}s, exit={p.returncode})", flush=True)
    if not ok:
        print("CMD:", " ".join(cmd))
        print("STDOUT tail:\n", p.stdout[-3000:])
        print("STDERR tail:\n", p.stderr[-3000:])
    return p


def main(argv: Optional[Sequence[str]] = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--godot", default=None)
    args = ap.parse_args(argv)

    cargo = find_cargo()
    godot = find_godot(args.godot)
    env = os.environ.copy()
    env["PATH"] = str(Path(cargo).parent) + os.pathsep + env.get("PATH", "")
    env["PYTHONIOENCODING"] = "utf-8"
    env["CARGO_TERM_COLOR"] = "never"
    env["RUSTUP_AUTO_INSTALL"] = "0"

    ok_all = True

    def check(cond: bool, label: str):
        nonlocal ok_all
        if not cond:
            ok_all = False
            print(f"[FAIL-ASSERT] {label}", flush=True)

    p = run_step("cargo fmt --check", [cargo, "fmt", "--all", "--", "--check"], env)
    check(p.returncode == 0, "fmt")

    p = run_step("cargo clippy -D warnings", [cargo, "clippy", "--workspace", "--all-targets", "--", "-D", "warnings"], env)
    check(p.returncode == 0, "clippy")

    p = run_step("cargo test --workspace", [cargo, "test", "--workspace"], env)
    counts = []
    for line in (p.stdout + "\n" + p.stderr).splitlines():
        m = re.search(r"test result:\s+\w+\.\s+(\d+) passed;\s+(\d+) failed;\s+(\d+) ignored", line)
        if m:
            counts.append((int(m.group(1)), int(m.group(2)), int(m.group(3))))
    total_passed = sum(c[0] for c in counts)
    total_failed = sum(c[1] for c in counts)
    total_ignored = sum(c[2] for c in counts)
    print(f"Cargo tests: passed={total_passed}, failed={total_failed}, ignored={total_ignored}")
    check(p.returncode == 0 and total_passed >= 20 and total_failed == 0 and total_ignored == 0, "cargo test counts")

    p = run_step("review_guard", [sys.executable, "scripts/review_guard.py", "--locked-manifest", "docs/godot-port/LOCKED_ORACLES.json"], env)
    check(p.returncode == 0, "review_guard")

    # New godot_port tests must pass with ZERO skips (self-contained, temp-dir only).
    p = run_step("godot_port Python tests (0 skips)", [sys.executable, "-m", "unittest", *GODOT_PORT_TEST_MODULES], env)
    combined = p.stdout + "\n" + p.stderr
    check(p.returncode == 0 and "skipped" not in combined.lower(), "godot_port 0 skips")

    # Self-contained legacy binary-format round-trip tests (has optional ImageMagick skip).
    p = run_step("legacy test_formats", [sys.executable, "-m", "unittest", "tools.asset_gen.tests.test_formats"], env)
    check(p.returncode == 0, "test_formats")

    # Build GDExtension and place into godot/bin/.
    p = run_step("cargo build -p lc-gdext", [cargo, "build", "-p", "lc-gdext"], env)
    check(p.returncode == 0, "build lc-gdext")

    bin_dir = REPO_ROOT / "godot" / "bin"
    bin_dir.mkdir(parents=True, exist_ok=True)
    if os.name == "nt":
        src_lib = REPO_ROOT / "target" / "debug" / "lc_gdext.dll"
        dst_lib = bin_dir / "lc_gdext.dll"
    else:
        src_lib = REPO_ROOT / "target" / "debug" / "liblc_gdext.so"
        dst_lib = bin_dir / "liblc_gdext.so"
    shutil.copy2(src_lib, dst_lib)

    # Debug vs release binary hash trace (run executables directly, no cargo locks during run).
    for mode, extra in (("debug", []), ("release", ["--release"])):
        p = run_step(f"cargo build lc-soak ({mode})", [cargo, "build", "-p", "lc-soak", *extra], env)
        check(p.returncode == 0, f"build lc-soak {mode}")
    exe_name = "lc-soak.exe" if os.name == "nt" else "lc-soak"
    dbg_exe = REPO_ROOT / "target" / "debug" / exe_name
    rel_exe = REPO_ROOT / "target" / "release" / exe_name
    r1 = run_step("hash-trace debug binary", [str(dbg_exe), "hash-trace", "20000", "42"], env)
    r2 = run_step("hash-trace release binary", [str(rel_exe), "hash-trace", "20000", "42"], env)
    check(r1.returncode == 0 and r2.returncode == 0 and r1.stdout == r2.stdout and "FINAL\t" in r1.stdout, "debug/release hash trace equality")

    # Spec freeze determinism / staleness check into temp dir (no repo writes).
    with tempfile.TemporaryDirectory(prefix="lc_ci_spec_") as td:
        tmp_docs = Path(td) / "godot-port"
        p = run_step("spec_freeze generation", [sys.executable, "tools/asset_gen/spec_freeze.py", "--out-docs", str(tmp_docs)], env)
        check(p.returncode == 0, "spec_freeze run")
        repo_docs = REPO_ROOT / "docs" / "godot-port"
        for rel in (
            "SPEC_FREEZE.md",
            "spec/ini_tables_spec.json",
            "spec/maps_spec.json",
            "spec/cpp_verified_constants.json",
            "spec/port_defined_constants.json",
        ):
            a = (tmp_docs / rel).read_bytes()
            b = (repo_docs / rel).read_bytes()
            check(a == b, f"spec file byte parity: {rel}")

    # Godot headless import + main scene run (never combine --import with --quit).
    godot_dir = str(REPO_ROOT / "godot")
    p_imp = run_step("Godot --import", [godot, "--headless", "--path", godot_dir, "--import"], env, timeout=180)
    p_run = run_step("Godot main scene --quit-after 120", [godot, "--headless", "--path", godot_dir, "--quit-after", "120"], env, timeout=120)
    imp_all = p_imp.stdout + "\n" + p_imp.stderr
    run_all = p_run.stdout + "\n" + p_run.stderr
    error_lines = [
        l for l in (imp_all + "\n" + run_all).splitlines()
        if any(tok in l for tok in ("ERROR:", "SCRIPT ERROR", "Parse Error", "Failed to load GDExtension"))
    ]
    check(p_imp.returncode == 0 and p_run.returncode == 0, "Godot exit codes")
    check("LiberatedCommander sim core ready" in run_all, "Godot SimRoot marker")
    check(len(error_lines) == 0, f"Godot error lines found: {error_lines}")

    # Live engine E2E driving actual scene frames, tick advancement, pause/resume, and Rust methods.
    p_e2e = run_step("Godot live scene E2E", [sys.executable, "scripts/run_godot_e2e.py", "--godot", godot], env, timeout=150)
    check(p_e2e.returncode == 0, "Godot live scene E2E")

    # Phase 1 exit gate: PCK-only headless Godot loads all 28 .data via FileAccess and
    # exercises models/team-color/turrets/clips/terrain/water/audio on a synthetic export fixture.
    p_gate = run_step(
        "Godot Phase 1 exit gate (.pck)",
        [sys.executable, "scripts/run_godot_phase1_gate.py", "--godot", godot],
        env,
        timeout=360,
    )
    check(p_gate.returncode == 0, "Godot Phase 1 exit gate")

    p_cam_gate = run_step(
        "Godot Phase 2 camera gate",
        [sys.executable, "scripts/run_godot_phase2_camera_gate.py", "--godot", godot],
        env,
        timeout=240,
    )
    check(p_cam_gate.returncode == 0, "Godot Phase 2 camera gate")

    p_map_gate = run_step(
        "Godot Phase 2 map view gate",
        [sys.executable, "scripts/run_godot_phase2_map_view_gate.py", "--godot", godot],
        env,
        timeout=240,
    )
    check(p_map_gate.returncode == 0, "Godot Phase 2 map view gate")

    p_view_sync_gate = run_step(
        "Godot Phase 2 view sync gate",
        [sys.executable, "scripts/run_godot_phase2_view_sync_gate.py", "--godot", godot],
        env,
        timeout=240,
    )
    check(p_view_sync_gate.returncode == 0, "Godot Phase 2 view sync gate")

    p_selection_gate = run_step(
        "Godot Phase 2 selection gate",
        [sys.executable, "scripts/run_godot_phase2_selection_gate.py", "--godot", godot],
        env,
        timeout=240,
    )
    check(p_selection_gate.returncode == 0, "Godot Phase 2 selection gate")

    p_input_controller_gate = run_step(
        "Godot Phase 2 input controller gate",
        [sys.executable, "scripts/run_godot_phase2_input_controller_gate.py", "--godot", godot],
        env,
        timeout=240,
    )
    check(p_input_controller_gate.returncode == 0, "Godot Phase 2 input controller gate")

    p_world_input_gate = run_step(
        "Godot Phase 2 world input gate",
        [sys.executable, "scripts/run_godot_phase2_world_input_gate.py", "--godot", godot],
        env,
        timeout=240,
    )
    check(p_world_input_gate.returncode == 0, "Godot Phase 2 world input gate")
    print("=" * 60)
    if not ok_all:
        print("CI PHASE 0 FAILED")
        return 1
    print("CI PHASE 0 PASSED (all self-contained checks green).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
