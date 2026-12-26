#!/usr/bin/env python3
"""Unified E2E test runner for OpenCommand: Vanguard.

Runs static engine-contract E2E tests and/or live Flatpak/Proton E2E tests,
writes build/e2e/e2e_report.json and build/e2e/e2e_report.md, and guarantees
clean process teardown.
"""

from __future__ import annotations

import argparse
import json
import sys
import time
import unittest
from pathlib import Path
from typing import Any, Dict, List

REPO_ROOT = Path(__file__).resolve().parents[2]
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from tools.e2e import game_harness


class _RecordingResult(unittest.TextTestResult):
    def __init__(self, stream, descriptions, verbosity) -> None:
        super().__init__(stream, descriptions, verbosity)
        self.records: List[Dict[str, Any]] = []
        self._starts: Dict[str, float] = {}

    def startTest(self, test: unittest.TestCase) -> None:
        self._starts[test.id()] = time.perf_counter()
        super().startTest(test)

    def _finish(self, test: unittest.TestCase, status: str, detail: str = "") -> None:
        dur = time.perf_counter() - self._starts.get(test.id(), time.perf_counter())
        self.records.append({
            "id": test.id(),
            "name": getattr(test, "_testMethodName", str(test)),
            "status": status,
            "duration_s": round(dur, 2),
            "detail": detail,
        })

    def addSuccess(self, test: unittest.TestCase) -> None:
        super().addSuccess(test)
        self._finish(test, "PASS")

    def addFailure(self, test: unittest.TestCase, err) -> None:
        super().addFailure(test, err)
        self._finish(test, "FAIL", self._exc_info_to_string(err, test))

    def addError(self, test: unittest.TestCase, err) -> None:
        super().addError(test, err)
        self._finish(test, "ERROR", self._exc_info_to_string(err, test))

    def addSkip(self, test: unittest.TestCase, reason: str) -> None:
        super().addSkip(test, reason)
        self._finish(test, "SKIP", reason)


def _run_suite(module_name: str) -> Dict[str, Any]:
    loader = unittest.TestLoader()
    suite = loader.loadTestsFromName(module_name)
    runner = unittest.TextTestRunner(
        stream=sys.stdout,
        verbosity=2,
        resultclass=_RecordingResult,
    )
    t0 = time.perf_counter()
    res = runner.run(suite)
    dur = time.perf_counter() - t0
    assert isinstance(res, _RecordingResult)
    return {
        "module": module_name,
        "duration_s": round(dur, 2),
        "total": len(res.records),
        "passed": sum(1 for r in res.records if r["status"] == "PASS"),
        "failed": sum(1 for r in res.records if r["status"] == "FAIL"),
        "errors": sum(1 for r in res.records if r["status"] == "ERROR"),
        "skipped": sum(1 for r in res.records if r["status"] == "SKIP"),
        "tests": res.records,
    }


def _write_markdown(report: Dict[str, Any], out_md: Path) -> None:
    lines = ["# OpenCommand: Vanguard — E2E Test Report", ""]
    lines.append(f"Generated: `{report['timestamp']}`")
    lines.append("")
    for key in ("static", "live"):
        sec = report.get(key)
        if not sec:
            continue
        lines.append(
            f"## {key.capitalize()} E2E ({sec['passed']}/{sec['total']} PASS, "
            f"{sec['failed']} FAIL, {sec['errors']} ERROR, {sec['duration_s']}s)"
        )
        lines.append("")
        lines.append("| Test | Status | Duration |")
        lines.append("|---|---:|---:|")
        for t in sec["tests"]:
            lines.append(f"| `{t['name']}` | **{t['status']}** | {t['duration_s']}s |")
        lines.append("")
        failed = [t for t in sec["tests"] if t["status"] in ("FAIL", "ERROR")]
        if failed:
            lines.append("### Failure Details")
            lines.append("")
            for t in failed:
                lines.append(f"#### `{t['name']}` ({t['status']})")
                lines.append("```text")
                lines.append(t["detail"].strip())
                lines.append("```")
                lines.append("")
    if report.get("screenshots"):
        lines.append("## Screenshots")
        lines.append("")
        for s in report["screenshots"]:
            lines.append(f"- `{s}`")
        lines.append("")
    out_md.write_text("\n".join(lines), encoding="utf-8")


def main() -> int:
    ap = argparse.ArgumentParser(description="Run OpenCommand: Vanguard E2E suites.")
    grp = ap.add_mutually_exclusive_group()
    grp.add_argument("--static-only", action="store_true")
    grp.add_argument("--live-only", action="store_true")
    grp.add_argument("--all", action="store_true")
    ap.add_argument("--report-dir", type=Path, default=REPO_ROOT / "build" / "e2e")
    args = ap.parse_args()

    run_static = not args.live_only
    run_live = not args.static_only
    report_dir: Path = args.report_dir.resolve()
    report_dir.mkdir(parents=True, exist_ok=True)

    report: Dict[str, Any] = {
        "timestamp": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
        "static": None,
        "live": None,
        "screenshots": [],
        "crashes": [],
        "ini_snapshots": {},
    }

    try:
        if run_static:
            print("=== Running Static E2E Contract Suite ===")
            report["static"] = _run_suite("tools.e2e.test_static_e2e")
        if run_live:
            print("\n=== Building Win32 Automation Driver ===")
            game_harness.ensure_driver_built()
            print("=== Running Live Flatpak/Proton E2E Suite ===")
            from tools.e2e import test_live_e2e
            test_live_e2e.TestLiveE2E.screenshots = []
            test_live_e2e.TestLiveE2E.recorded_crashes = []
            test_live_e2e.TestLiveE2E.ini_snapshots = {}
            report["live"] = _run_suite("tools.e2e.test_live_e2e")
            report["screenshots"] = list(test_live_e2e.TestLiveE2E.screenshots)
            report["crashes"] = list(test_live_e2e.TestLiveE2E.recorded_crashes)
            report["ini_snapshots"] = dict(test_live_e2e.TestLiveE2E.ini_snapshots)
    finally:
        if run_live:
            game_harness.kill_game()

    out_json = report_dir / "e2e_report.json"
    out_md = report_dir / "e2e_report.md"
    out_json.write_text(json.dumps(report, indent=2), encoding="utf-8")
    _write_markdown(report, out_md)
    print(f"\nReports written to:\n  {out_json}\n  {out_md}")

    total_bad = 0
    for key in ("static", "live"):
        sec = report.get(key)
        if sec:
            total_bad += sec["failed"] + sec["errors"]
    return 1 if total_bad > 0 else 0


if __name__ == "__main__":
    raise SystemExit(main())
