#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Cross-platform runner for the Godot 4 + Rust engine E2E test (headless, native engine)."""

from __future__ import annotations

import argparse
import glob
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path
from typing import Optional, Sequence

REPO_ROOT = Path(__file__).resolve().parent.parent
E2E_SCRIPT = REPO_ROOT / "Tests" / "godot_e2e" / "phase0_sim_root_e2e.gd"
REPORT_PATH = REPO_ROOT / "build" / "e2e" / "godot_port_e2e_report.json"


def find_godot(explicit: Optional[str]) -> Path:
    if explicit:
        p = Path(explicit)
        if p.is_file():
            return p.resolve()
        raise RuntimeError(f"--godot path not found: {explicit}")
    env_g = os.environ.get("GODOT_EXE")
    if env_g and Path(env_g).is_file():
        return Path(env_g)
    local = os.environ.get("LOCALAPPDATA")
    if local:
        hits = sorted(glob.glob(str(Path(local) / "Programs" / "Godot" / "*" / "Godot_v*-stable_win64.exe")))
        if hits:
            return Path(hits[-1])
    for name in ("godot4", "godot"):
        found = shutil.which(name)
        if found:
            return Path(found)
    raise RuntimeError("Godot 4 executable not found; pass --godot or set GODOT_EXE")


def main(argv: Optional[Sequence[str]] = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--godot", default=None)
    args = ap.parse_args(argv)

    if not E2E_SCRIPT.is_file():
        print(f"E2E script missing: {E2E_SCRIPT}", file=sys.stderr)
        return 2

    godot = find_godot(args.godot)
    # Ensure GDExtension library exists where .gdextension expects it (caller builds via cargo/build script).
    ext_dir = REPO_ROOT / "godot" / "bin"
    if os.name == "nt":
        lib_path = ext_dir / "lc_gdext.dll"
    else:
        lib_path = ext_dir / "liblc_gdext.so"
    if not lib_path.is_file():
        print(f"GDExtension library missing at {lib_path} — run scripts/dev_build.ps1 or scripts/dev_build.sh first", file=sys.stderr)
        return 2

    cmd = [
        str(godot),
        "--headless",
        "--path",
        str(REPO_ROOT / "godot"),
        "--script",
        str(E2E_SCRIPT),
    ]
    t0 = time.time()
    proc = subprocess.run(cmd, cwd=str(REPO_ROOT), capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=120)
    dt = round(time.time() - t0, 3)
    combined = proc.stdout + "\n" + proc.stderr
    error_lines = [
        line for line in combined.splitlines()
        if any(tok in line for tok in ("ERROR:", "SCRIPT ERROR", "Parse Error", "E2E_FAIL:", "Failed to load GDExtension"))
    ]
    passed = proc.returncode == 0 and "E2E_PASS:" in proc.stdout and not error_lines

    report = {
        "suite": "godot_port_headless_engine_e2e",
        "command": cmd,
        "exit_code": proc.returncode,
        "duration_s": dt,
        "passed": passed,
        "error_lines": error_lines,
        "stdout": proc.stdout,
        "stderr": proc.stderr,
    }
    REPORT_PATH.parent.mkdir(parents=True, exist_ok=True)
    REPORT_PATH.write_text(json.dumps(report, indent=2), encoding="utf-8")

    print(proc.stdout, end="")
    if proc.stderr:
        print(proc.stderr, end="", file=sys.stderr)
    print(f"Godot port E2E: {'PASS' if passed else 'FAIL'} (exit={proc.returncode}, {dt}s). Report: {REPORT_PATH}")
    return 0 if passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
