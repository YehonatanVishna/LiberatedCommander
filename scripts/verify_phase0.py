#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""End-to-end Phase 0 verification gate (machine checks, zero LLM involvement).

Checks:
1. cargo fmt --all -- --check
2. cargo clippy --workspace --all-targets -- -D warnings
3. cargo test --workspace (parses summaries, asserts >0 tests and 0 ignored in new Rust crates)
4. scripts/review_guard.py --all + --locked-manifest docs/godot-port/LOCKED_ORACLES.json
5. Debug vs Release `lc-soak hash-trace` byte-identical determinism
6. Python unittest suite (legacy asset tests + new godot_port tests)
7. Godot headless import + main scene run: SimRoot executes, status marker present, exit 0,
   zero script/parse/extension errors; trademark-clean project metadata.

Writes build/phase0_report.json (gitignored).
"""

from __future__ import annotations

import argparse
import glob
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path
from typing import Dict, List, Optional, Sequence

REPO_ROOT = Path(__file__).resolve().parent.parent
FORBIDDEN_TRADEMARKS = [
    r"Command\s*&\s*Conquer",
    r"\bC&C\b",
    r"\bGenerals\b",
    r"Zero\s+Hour",
    r"Electronic\s+Arts",
    r"\bEA\s+Games\b",
]


GODOT_ERROR_MARKERS = (
    "ERROR:",
    "SCRIPT ERROR",
    "Parse Error",
    "Failed to load GDExtension",
    "Can't open dynamic library",
    'Condition "!ok" is true',
)


def find_godot_error_lines(outputs: Sequence[str]) -> List[str]:
    """Return any stdout/stderr lines containing Godot script/parse/engine errors."""
    found: List[str] = []
    for output in outputs:
        for line in output.splitlines():
            if any(marker in line for marker in GODOT_ERROR_MARKERS):
                found.append(line.strip())
    return found


def find_cargo() -> str:
    home_cargo = Path.home() / ".cargo" / "bin" / "cargo.exe"
    if home_cargo.is_file():
        return str(home_cargo)
    home_cargo_unix = Path.home() / ".cargo" / "bin" / "cargo"
    if home_cargo_unix.is_file():
        return str(home_cargo_unix)
    import shutil

    found = shutil.which("cargo")
    if not found:
        raise RuntimeError("cargo not found on PATH or ~/.cargo/bin")
    return found


def find_godot(explicit: Optional[str]) -> str:
    if explicit:
        p = Path(explicit)
        if p.is_file():
            return str(p)
        raise RuntimeError(f"--godot path does not exist: {explicit}")
    env_godot = os.environ.get("GODOT_EXE")
    if env_godot and Path(env_godot).is_file():
        return env_godot
    local = Path(os.environ.get("LOCALAPPDATA", str(Path.home() / "AppData" / "Local")))
    candidates = sorted(glob.glob(str(local / "Programs" / "Godot" / "*" / "Godot_v*-stable_win64.exe")))
    if candidates:
        return candidates[-1]
    import shutil

    for name in ("godot4", "godot"):
        found = shutil.which(name)
        if found:
            return found
    raise RuntimeError("Godot 4 executable not found; pass --godot <path> or set GODOT_EXE")


def parse_cargo_test_counts(output: str) -> Dict[str, int]:
    passed = 0
    ignored = 0
    suites = 0
    for line in output.splitlines():
        m = re.search(r"test result:\s+(\w+)\.\s+(\d+) passed;\s+(\d+) failed;\s+(\d+) ignored", line)
        if m:
            suites += 1
            passed += int(m.group(2))
            ignored += int(m.group(4))
    return {"suites": suites, "passed": passed, "ignored": ignored}


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--godot", default=None, help="Path to Godot 4 executable")
    args = parser.parse_args(argv)

    cargo = find_cargo()
    godot = find_godot(args.godot)
    cargo_dir = str(Path(cargo).parent)
    env = os.environ.copy()
    env["PATH"] = cargo_dir + os.pathsep + env.get("PATH", "")
    env["PYTHONIOENCODING"] = "utf-8"
    env["CARGO_TERM_COLOR"] = "never"
    env["RUSTUP_AUTO_INSTALL"] = "0"

    os.environ["PATH"] = env["PATH"]
    os.environ["RUSTUP_AUTO_INSTALL"] = "0"

    results: List[Dict] = []

    def record(r: Dict) -> bool:
        results.append(r)
        status = "PASS" if r["passed"] else "FAIL"
        exit_code = r.get("exit_code", 0 if r["passed"] else 1)
        print(f"[{status}] {r['name']} ({r.get('elapsed_s', 0)}s, exit={exit_code})")
        if not r["passed"]:
            raw_out = r.get("stdout", "")
            raw_err = r.get("stderr", "")
            tail_out = (raw_out if isinstance(raw_out, str) else str(raw_out))[-3500:]
            tail_err = (raw_err if isinstance(raw_err, str) else str(raw_err))[-3500:]
            if tail_out:
                print("--- stdout tail ---\n" + tail_out)
            if tail_err:
                print("--- stderr tail ---\n" + tail_err)
        return r["passed"]

    def run_env(cmd: Sequence[str], timeout: int = 900) -> subprocess.CompletedProcess:
        return subprocess.run(list(cmd), cwd=str(REPO_ROOT), env=env, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=timeout)

    # 1. fmt
    t0 = time.time()
    p = run_env([cargo, "fmt", "--all", "--", "--check"])
    record({"name": "cargo fmt --check", "passed": p.returncode == 0, "exit_code": p.returncode, "elapsed_s": round(time.time() - t0, 2), "stdout": p.stdout, "stderr": p.stderr})

    # 2. clippy
    t0 = time.time()
    p = run_env([cargo, "clippy", "--workspace", "--all-targets", "--", "-D", "warnings"])
    record({"name": "cargo clippy -D warnings", "passed": p.returncode == 0, "exit_code": p.returncode, "elapsed_s": round(time.time() - t0, 2), "stdout": p.stdout, "stderr": p.stderr})

    # 3. cargo test
    t0 = time.time()
    p = run_env([cargo, "test", "--workspace"])
    combined = p.stdout + "\n" + p.stderr
    counts = parse_cargo_test_counts(combined)
    tests_ok = p.returncode == 0 and counts["passed"] >= 20 and counts["ignored"] == 0
    r = {
        "name": "cargo test --workspace",
        "passed": tests_ok,
        "exit_code": p.returncode,
        "elapsed_s": round(time.time() - t0, 2),
        "counts": counts,
        "stdout": p.stdout,
        "stderr": p.stderr,
    }
    if not tests_ok:
        print("Cargo test summary counts:", counts)
    record(r)

    # 4. review_guard (default discovery across all crates/**/*.rs) plus locked oracle manifest
    t0 = time.time()
    p = run_env([
        sys.executable,
        str(REPO_ROOT / "scripts" / "review_guard.py"),
        "--locked-manifest",
        str(REPO_ROOT / "docs" / "godot-port" / "LOCKED_ORACLES.json"),
    ])
    record({"name": "review_guard", "passed": p.returncode == 0, "exit_code": p.returncode, "elapsed_s": round(time.time() - t0, 2), "stdout": p.stdout, "stderr": p.stderr})

    # 5. Debug vs release hash trace equivalence
    traces = {}
    for mode, extra in (("debug", []), ("release", ["--release"])):
        t0 = time.time()
        p = run_env([cargo, "run", "-q", "-p", "lc-soak", *extra, "--", "hash-trace", "20000", "42"])
        ok = p.returncode == 0 and "FINAL\t" in p.stdout
        traces[mode] = p.stdout
        record({"name": f"hash-trace {mode}", "passed": ok, "exit_code": p.returncode, "elapsed_s": round(time.time() - t0, 2), "stdout": p.stdout[-500:], "stderr": p.stderr[-2000:]})
    t0 = time.time()
    same = traces.get("debug") == traces.get("release") and len(traces.get("debug", "")) > 0
    record({"name": "debug-vs-release hash-trace identical", "passed": same, "elapsed_s": round(time.time() - t0, 3), "stdout": "", "stderr": "" if same else "debug and release hash traces differ!", "exit_code": 0 if same else 1})

    # 6. Python unit tests
    t0 = time.time()
    p = run_env([sys.executable, "-m", "unittest", "discover", "-s", "tools/asset_gen/tests", "-v"])
    combined_py = p.stdout + "\n" + p.stderr
    m_ran = re.search(r"Ran (\d+) tests", combined_py)
    ran_count = int(m_ran.group(1)) if m_ran else 0
    py_ok = p.returncode == 0 and ran_count >= 35  # 30 legacy + >=5 new tests
    record({"name": "python unittest discover", "passed": py_ok, "exit_code": p.returncode, "elapsed_s": round(time.time() - t0, 2), "ran_count": ran_count, "stdout": p.stdout[-1500:], "stderr": p.stderr[-2500:]})

    # 7. Trademark & Godot scene boot checks
    t0 = time.time()
    brand_hits = []
    for rel in ["godot/project.godot", "godot/scenes/Main.tscn", "godot/LiberatedCommander.gdextension"]:
        text = (REPO_ROOT / rel).read_text(encoding="utf-8")
        for pat in FORBIDDEN_TRADEMARKS:
            if re.search(pat, text, re.IGNORECASE):
                brand_hits.append(f"{rel}: matched {pat}")
    # `--import` already waits for import and quits automatically (adding --quit crashes mid-layout).
    p_import = run_env([godot, "--headless", "--path", str(REPO_ROOT / "godot"), "--import"], timeout=180)
    p_run = run_env([godot, "--headless", "--path", str(REPO_ROOT / "godot"), "--quit-after", "120"], timeout=120)
    import_out = p_import.stdout + "\n" + p_import.stderr
    godot_out = p_run.stdout + "\n" + p_run.stderr
    has_marker = "LiberatedCommander sim core ready" in godot_out
    found_bad = find_godot_error_lines((import_out, godot_out))
    godot_ok = (
        not brand_hits
        and p_import.returncode == 0
        and p_run.returncode == 0
        and has_marker
        and not found_bad
    )
    record({
        "name": "Godot headless boot & SimRoot smoke",
        "passed": godot_ok,
        "exit_code": p_run.returncode,
        "elapsed_s": round(time.time() - t0, 2),
        "stdout": godot_out[-4000:],
        "stderr": (p_import.stderr + "\n" + p_run.stderr)[-4000:],
        "brand_hits": brand_hits,
        "found_bad_tokens": found_bad,
        "stdout_tail": godot_out[-2000:],
    })

    build_dir = REPO_ROOT / "build"
    build_dir.mkdir(parents=True, exist_ok=True)
    report_path = build_dir / "phase0_report.json"
    report_path.write_text(json.dumps({"all_passed": all(r["passed"] for r in results), "results": results}, indent=2), encoding="utf-8")

    failed = [r["name"] for r in results if not r["passed"]]
    print("=" * 60)
    if failed:
        print(f"PHASE 0 VERIFICATION FAILED ({len(failed)} gate(s)): {', '.join(failed)}")
        print(f"Full report: {report_path}")
        return 1
    print(f"PHASE 0 VERIFICATION PASSED ({len(results)}/{len(results)} gates). Report: {report_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
