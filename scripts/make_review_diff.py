#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Orchestrator helper: builds a review diff file for a set of increment paths.

Used by the §13 incremental CR loop to hand reviewers a stable round-N diff file
(without reviewers running git themselves). Handles untracked new files and tracked
modifications, and skips binary files (listing them by size/hash instead).
"""

from __future__ import annotations

import argparse
import hashlib
import subprocess
from pathlib import Path
from typing import List

REPO_ROOT = Path(__file__).resolve().parent.parent


def build_diff(paths: List[str], out_path: Path) -> int:
    parts: List[str] = []
    tracked = subprocess.run(
        ["git", "diff", "--"] + paths,
        cwd=str(REPO_ROOT),
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    ).stdout
    if tracked:
        parts.append("=== TRACKED MODIFICATIONS DIFF ===\n" + tracked)

    for rel in paths:
        p = REPO_ROOT / rel
        files = [p] if p.is_file() else sorted(p.rglob("*"))
        for f in files:
            if not f.is_file():
                continue
            rel_posix = f.relative_to(REPO_ROOT).as_posix()
            # Skip files already present in `git diff` (tracked modified).
            st = subprocess.run(
                ["git", "status", "--porcelain", "--", rel_posix],
                cwd=str(REPO_ROOT),
                capture_output=True,
                text=True,
                encoding="utf-8",
            ).stdout
            # Only untracked files (`??`) are emitted in full; unchanged tracked
            # files have empty `git status --porcelain` and must NOT be dumped.
            is_untracked = st.startswith("??")
            raw = f.read_bytes()
            if f.suffix.lower() in (".png", ".jpg", ".ico", ".ttf", ".dll", ".so", ".pck"):
                parts.append(f"=== BINARY FILE: {rel_posix} ({len(raw)} bytes, sha256 {hashlib.sha256(raw).hexdigest()[:16]}) ===\n")
                continue
            if f.name == "Cargo.lock":
                parts.append(f"=== LOCKFILE SUMMARY: {rel_posix} ({len(raw)} bytes, sha256 {hashlib.sha256(raw).hexdigest()[:16]}) ===\n")
                continue
            text = raw.decode("utf-8", errors="replace")
            if not is_untracked:
                # Already in tracked diff above.
                continue
            parts.append(f"=== NEW UNTRACKED FILE: {rel_posix} ===\n{text}")

    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text("\n".join(parts), encoding="utf-8", newline="\n")
    return len("\n".join(parts))


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--out", required=True, type=Path)
    ap.add_argument("paths", nargs="+")
    args = ap.parse_args()
    n = build_diff(args.paths, args.out.resolve())
    print(f"Wrote {args.out} ({n} chars)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
