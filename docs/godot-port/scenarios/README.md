# Protected Simulation Scenario Oracles

Declarative JSON scenarios (`SCN-*.json`) specified in **PLAN.md §13.6**.

- Written and owned in **Python/JSON**, independent of Rust source code.
- Executed headlessly by `lc-soak run-scenarios --dir docs/godot-port/scenarios` and asserted by Python `unittest` (`tools/asset_gen/tests/godot_port/`).
- Listed in `MANIFEST.json` (runner must execute **exactly** `len(scenarios)` scenarios — zero silent skips) and hash-locked in `../LOCKED_ORACLES.json` via SHA-256 (`review_guard.py --locked-manifest`).
- Implementer and fixer subagents are **forbidden** from modifying anything in this directory or `LOCKED_ORACLES.json`. Oracle changes happen only in orchestrator-authored `spec-oracle` commits **before** or separate from implementation commits, with source citations (see `REVIEW_RULES.md` Rule 4).
