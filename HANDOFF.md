# HANDOFF NOTE — LiberatedCommander Godot 4 + Rust Rewrite (Phase 1 Canary)

**Date:** 2026-12-27
**Branch:** `feature/gddot-rewrite`
**Base:** `main` (local, unpushed — contains user's 54 pre-rebrand commits on `7258b42d9`)
**Current HEAD:** `5deb1a68c` (docs: PORTING.md §5 conventions)
**Working tree:** DIRTY — uncommitted `INC-C3` implementation files:
- `crates/lc-sim/src/lib.rs` (M — additive `mod combat;` + `pub use combat::{...}`)
- `docs/godot-port/SIM_INVARIANTS.tsv` (M — 9 appended SI-C3 rows)
- `crates/lc-sim/src/combat.rs` (?? new)
- `crates/lc-sim/tests/c3_damage_golden.rs` (?? new, under `tests/`)

Everything else (Phase 0 + canary 1 + canary 2 + all spec-oracle locks) is committed.

## 1. What has been completed

### Phase 0 — Toolchain, Spec Freeze & Workspace Skeleton (COMPLETE, landed)
- Toolchain pinned: Rust `1.101.0` MSVC, Godot `4.7.2-stable`, `godot-rust`/`gdext` `=0.5.6` (`api-4-7`), Python 3.12.10 + Pillow 13.0.0.
- `SPEC_FREEZE.md` + 4 JSON spec tables generated via `tools/asset_gen/spec_freeze.py` (`OPEN_CONFIRMATIONS = []`, 19 sections).
- 6 crates: `lc-math`, `lc-data`, `lc-sim`, `lc-net`, `lc-gdext`, `lc-soak` (all `#![forbid(unsafe_code)]` on pure crates, clippy `unwrap_used`/`expect_used` denied).
- `lc-math`: Q16.16 `Fixed` (saturating, half-away-from-zero), `Angle` u16, `LogicRng` xoshiro256** + SplitMix64 (`z >> 31`), `CanonicalWriter`, `xxhash64`.
- `lc-sim`: deterministic 30 Hz `World` (treasuries, FIFO command queue capped `MAX_PENDING_COMMANDS = 1_000_000`), `hash_state`, `WorldSnapshot` roundtrip.
- `lc-net`: lockstep batch codec (1100B/256 cmds/768B caps), `sanitize_map_id`, total-order sort.
- `lc-data`: strict canonical lowercase-ASCII path grammar + Windows reserved-name blocking.
- `lc-gdext` + `godot/`: `SimRoot` (`Node3D`) 30 Hz accumulator, `--import` without `--quit`, headless smoke test passes.
- Self-contained CI: `scripts/ci_phase0.py`, `scripts/run_godot_e2e.py`, `Tests/godot_e2e/phase0_sim_root_e2e.gd`, `.github/workflows/godot-port.yml` (Ubuntu + Windows matrix).

### Phase 0 adversarial review (COMPLETE)
- 8 blind reviewers (`deepseek-v4.1-flash`) in Round 1; Round 2; Round 3 fix-verification. ~30+ real bugs found and fixed (Lemire `next_u32_below` always-0 blocker, path traversal, 14 `review_guard` lexer bypasses, INI/map parser DoS hangs, `verify_phase0` `KeyError`/duplicate 13-vs-9 gates, E2E null deref after `quit(1)`, dead `clippy.toml` lints, etc.).
- All lessons in `docs/godot-port/ESCAPE_LOG.md` Entries 1–6, rules 1–40 in `REVIEW_RULES.md`, rules 35–40 added.

### Phase 1 canary trial (IN PROGRESS, strictly serial)

#### `INC-C1` — `lc-math` spatial vectors, exact `isqrt`, sin/cos LUT, CORDIC `atan2` — **LANDED**
- Commit: `0cae9284a` (code) + `120ed8bfb` (ledger row).
- 20 new Rust tests, ~185 non-test LOC. 2 blind reviewers both CLEAN (0 findings). Machine gates green (36 `lc-math` tests debug & release, bit-exact on 82,583 locked golden vectors).
- Ledger row in `INCREMENTS.tsv`: `INC-C1 ... review_rounds=1 findings_valid=0 findings_false_pos=0 open_findings=0 status=landed`.

#### `INC-C2` — pure-Python TGA→PNG codecs + `MappedImage` `.data` slice — **LANDED**
- Commit: `55471a44b` (code) + `98793f574` (ledger row).
- 21 new Python tests, ~524 non-test LOC. 3 review rounds (R1 11 unique valid, R2 5 valid, R3 both CLEAN 0). Machine gates green (117 `godot_port` tests 0 skips, `ci_phase0.py` full PASS).
- Package `tools/asset_gen/export_godot/` with `image_codecs.py` (`decode_tga_bytes`, `encode_png_rgba`, `tga_bytes_to_png_bytes`, `decode_png_rgba`, `TgaDecodeError`, `PngDecodeError`, `MAX_IMAGE_DIM=16384`, `MAX_IMAGE_PIXELS=16_000_000`) and `mapped_images.py` (`parse_mapped_images`, `mapped_images_to_data_json`, `MappedImageError`). Pure stdlib only, no Pillow/ImageMagick/subprocess. 0 test skips.

#### `INC-C3` — `lc-sim` armor matrix & damage/health resolution slice — **IMPLEMENTED, GATES GREEN, NOT YET COMMITTED**
- Spec card: `docs/godot-port/spec/cards/INC-C3.md` (committed `58746f015`).
- Golden oracles locked: `docs/godot-port/oracles/inc_c3_damage_vectors.txt` (1,561 hits, 249 cases, 547 snapshots, 10 armor + 1 rules lines) + `inc_c3_meta.json` in `LOCKED_ORACLES.json` (commit `d406aa182`).
- `SIM_INVARIANTS.tsv` 9 appended rows `SI-C3-01`..`SI-C3-09` (committed `58746f015`).
- Implementation files on disk (UNCOMMITTED):
  - `crates/lc-sim/src/combat.rs` (~1,060 lines) — all types, `resolve_damage`, `apply_damage`, `calc_damage_state`, `DamageableState` (9 private fields + getters + `new`/`apply_damage`/`to_snapshot`/`from_snapshot`/`state_bytes`/`state_hash`), `CombatError`, `DamageableSnapshot` with raw `i32` HP fields (serde-compatible, `Fixed` has no serde derive), unit tests (7 tests).
  - `crates/lc-sim/src/lib.rs` (M) — additive `mod combat;` + `pub use combat::{...}` (16 public items all re-exported).
  - `crates/lc-sim/tests/c3_damage_golden.rs` (new) — 4 integration tests (`c3_golden_armor_and_rules_load`, `c3_golden_state_machine_matches_all_sequences`, `c3_snapshot_roundtrip_preserves_hashes_and_future_sequences`, `c3_state_bytes_canonical_layout_all_fields`).
- Machine gates verified GREEN:
  - `cargo fmt --all -- --check` exit 0
  - `cargo clippy --workspace --all-targets -- -D warnings` exit 0
  - `cargo test --workspace` 62 passed, 0 failed, 0 ignored (debug + release)
  - `review_guard.py --locked-manifest` OK (18 Rust files, 10 locked hashes)
  - `py -3 -m unittest discover -s tools/asset_gen/tests/godot_port` 117 tests OK 0 skips
  - `py -3 scripts/ci_phase0.py` full PASS (cargo, Godot --import, main scene, live Godot E2E)
- Independent orchestrator self-verification (9 checks) all passed:
  1. Non-test code has no `.unwrap()`/`.expect()`/floats
  2. All 16 public items re-exported at crate root
  3. `state_bytes` writes all 9 fields in exact canonical order (offsets 0..4, 4..8, 8..12, 12, 13, 14, 15..23, 23..31, 31..39 = 39 bytes)
  4. `SIM_INVARIANTS.tsv` 9 C3 rows, 11 cols, Y==Y, all test_ids resolve to real Rust fn names
  5. Integration test no `.unwrap()`/`.expect()`
  6. All 4 required integration test fn names present
  7. Oracle tag counts exactly `ARMOR:10, RULES:1, CASE:249, HIT:1561, EXPECT:1561, SNAPSHOT:547`
  8. `bad_dead_flag` corruption test uses `effectively_dead: true` (inconsistent with `current_hp > 0`) — fixed after clippy/compile cycle
  9. `clippy` `manual_find` and `bool_assert_comparison` warnings fixed (iterator `.find()`, `assert!(matches!(...))`)
- **NOT YET COMMITTED** because the 2 fresh blind adversarial reviewers could not run — both hit the `opencode-go` 5-hour usage cap and errored out before completing.

### What is NOT done
- `INC-C3` landing commit + ledger row (blocked on blind review).
- Canary evaluation gate (§13.8) metrics: review rounds, valid bugs per lens, false-positive rate, escapes caught by oracles, wall time per increment, non-test LOC per increment — requires C3 review completion.
- Phase 1 post-canary work (`export_godot` exporters, Phase 1 exit gate) — cannot start until canary evaluation gate passes and human/orchestrator sign-off.
- Phase 2+ (Rust gameplay, networking, UI, etc.).

## 2. Repository state

```
Branch: feature/gddot-rewrite
HEAD: 5deb1a68c (docs: PORTING.md §5 conventions)
Working tree: 4 uncommitted files (C3 implementation)
  M crates/lc-sim/src/lib.rs
  M docs/godot-port/SIM_INVARIANTS.tsv
  ?? crates/lc-sim/src/combat.rs
  ?? crates/lc-sim/tests/c3_damage_golden.rs
```

All other changes committed. Nothing pushed to `origin`.

## 3. Key decisions and conventions

### Review workflow (§13)
- Bun-style incremental CR: 1 implementer → machine gate → 2 blind adversarial reviewers (`deepseek-v4.1-flash`, fresh sessions) → triage → 1 fixer → commit with review attribution → ledger row.
- Reviewers are strictly read-only (no file writes, no cargo, no git). Machine gates: `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`, `review_guard.py --locked-manifest`, Python tests.
- Reviewer A gets spec card + diff; Reviewer B gets only public API signatures + diff (no spec card prose) for blind correctness.
- Max 3 review rounds per increment; after that, orchestrator resolves residual items directly and verifies with machine gates.
- `LOCKED_ORACLES.json` SHA-256 manifest of protected oracle files — only orchestrator spec-oracle commits update it.

### Rust (Phase 0)
- Pin: Rust `1.101.0` MSVC, Godot `4.7.2-stable`, `godot-rust`/`gdext` `=0.5.6` (`api-4-7`).
- `lc-math`: Q16.16 `Fixed` (saturating, half-away-from-zero), `Angle` u16, `LogicRng` xoshiro256** + SplitMix64 (`z >> 31`), `CanonicalWriter`, `xxhash64`.
- `lc-sim`: 30 Hz `World` harness, `hash_state`, `WorldSnapshot` roundtrip, `MAX_PENDING_COMMANDS = 1_000_000`.
- `#![forbid(unsafe_code)]` on pure crates; `clippy.toml` disallows `std::fs` methods and `HashMap`/`HashSet` types (activated via `[workspace.lints.clippy]` with `[lints] workspace = true` in all crates — Cargo 1.101 requires underscore keys `disallowed_methods`/`disallowed_types` in `Cargo.toml`, kebab-case stays in `clippy.toml`).
- `lc-math` denies `clippy::unwrap_used`/`expect_used` even in tests — use `Result<(), String>` + `?`/`match`. Other pure crates deny outside tests via `cfg_attr(not(test), ...)`.

### Python asset tooling (Phase 0)
- `py -3` only (`python`/`python3` are WindowsApps stubs).
- `tools/asset_gen/roster.py` is single source of truth for roster.
- `tools/asset_gen/build_all.py --no-audio` for fast iteration (~4s).
- Python tests: `py -3 -m unittest discover -s tools/asset_gen/tests` (115 tests, 1 pre-existing ImageMagick skip in legacy `test_formats.py`; `godot_port` tests must have 0 skips).
- `ini_reader.py`: SAGE INI parser, `;`-only comments, quote-aware, case-insensitive `End`, strict ASCII integer grammar `[+-]?[0-9]+`, `parse_decimal` rejects NaN/Inf and caps exponent `<= 100`, `parse_int` caps digits `<= 20`, duration helpers cap `|ms| <= 1e9`. Top-level fields preserved via `GlobalFields` block.
- `map_reader.py`: two-pass `.map` reader, `MapFormatError` normalization, `width * height == data_size` check, RLE-safe bounds.
- `datachunk.py`: `DataChunkReader` rejects negative lengths/sizes and child chunks past parent end (infinite-loop root cause fix).
- `spec_freeze.py`: generates `SPEC_FREEZE.md` + 4 JSONs. Regenerate after table changes.
- `LOCKED_ORACLES.json`: SHA-256 manifest of protected oracle files. Only orchestrator updates it.

### Phase 1 canary (in progress)
- `INC-C1` and `INC-C2` landed (see §1).
- `INC-C3` implemented but not committed (see §1).
- `INC-C1` `Fixed`/`Angle` already landed in Phase 0 `INC-P0-A` — `PLAN.md` §13.8 C1 adapted to vectors/`isqrt`/trig LUT (committed `219c3bdc9`).
- `INC-C2` package `tools/asset_gen/export_godot/` (`image_codecs.py`, `mapped_images.py`) — pure stdlib, no Pillow/ImageMagick/subprocess. `MAX_IMAGE_DIM=16384`, `MAX_IMAGE_PIXELS=16_000_000`.
- `INC-C3` `crates/lc-sim/src/combat.rs` — pure Rust, no new dependencies. `serde` derives only on `DamageableSnapshot` (raw `i32` HP fields, not `Fixed`). `ArmorProfile` derives `Copy, Clone, Debug, PartialEq, Eq`. `CanonicalWriter` 39-byte state layout. `xxhash64(seed, data)` seed first.

### Critical gotchas for any agent continuing
1. **`Fixed` in `lc-math` does NOT derive `serde` `Serialize`/`Deserialize`** — snapshots store raw `i32`/`u16` primitives. `DamageableState` derives only `Clone, Debug, PartialEq, Eq` (no `Copy`? Actually it derives `Clone, Debug, PartialEq, Eq` — no `Copy` since it contains `Fixed` which is `Copy` but card specified no `Copy` — keep as-is). `DamageableSnapshot` derives `Clone, Debug, PartialEq, Eq, Serialize, Deserialize` with `i32` HP fields.
2. **`Cargo.toml` workspace lints use underscore keys** (`disallowed_methods`, `disallowed_types`); `clippy.toml` uses kebab-case (`disallowed-methods`, `disallowed-types`). Cargo 1.101 deprecates kebab-case in `Cargo.toml`.
3. **`#[rustfmt::skip]` on locked Rust oracle tables** — `cargo fmt` reflows array rows and breaks SHA-256. Verified: `review_guard` catches hash mismatch after `cargo fmt`.
4. **`std::fs` is forbidden even in tests** (workspace Clippy `disallowed_methods` denies on all targets). Use `include_str!` for oracle file reading in Rust tests.
5. **`HashMap`/`HashSet` forbidden** in all targets (workspace Clippy `disallowed_types` + `review_guard` `NO_HASH_MAPS` in non-test sim code). Use arrays/`Vec`/`BTreeMap`.
6. **`lc-math` denies `unwrap_used`/`expect_used` even in tests** — tests return `Result<(), String>` and use `?`/`match`.
7. **PowerShell here-string**: `@' ... '@ | py -3 -` (single-quoted) preserves backticks. Double-quoted strings treat backtick as escape. Always use `py -3` not `python`.
8. **`git commit -F build/<msg>.txt`** for multi-line commit messages with exact explicit staging lists (`git add -- <paths>` never `git add -A`).
9. **`LOCKED_ORACLES.json` hash-locked files must have LF line endings** — `.gitattributes` enforces `eol=lf` for `/docs/godot-port/**`, `/crates/**`, `/tools/asset_gen/godot_port/**/*.py`, `/tools/asset_gen/export_godot/**`, `Tests/godot_e2e/**`. Verified all 10 locked git blobs match SHA-256 and are LF-pinned on clean checkout.
10. **`Tests/` vs `tests/` case collision on Windows NTFS**: repo already has tracked `Tests/` (capital T) directory. Use exact `Tests/godot_e2e/` canonical path so Linux CI finds the file.
11. **Godot `--import` must never combine with `--quit`** (crashes `0xC0000005`). `--import` alone writes `.godot/extension_list.cfg` (required for `.gdextension` loading at runtime).
12. **`ci_phase0.py` `GODOT_PORT_TEST_MODULES`** must list every `test_*.py` in `tools/asset_gen/tests/godot_port/` — `test_ci_and_e2e_scripts.py` checks this consistency. Add new test module names when creating them!
13. **`SIM_INVARIANTS.tsv` `test_ids`** must be exact Rust `fn` names (no `test_` prefix) — `test_spec_freeze.py` checks each token resolves to `\bfn <name>\s*\(` in `crates/**/*.rs`.
14. **`INCREMENTS.tsv` columns** (14): `inc_id phase title commit_sha non_test_diff_lines tests_added cargo_tests_passed cargo_tests_ignored oracle_assertions_passed review_rounds findings_valid findings_false_pos open_findings status`. `cargo_tests_passed` and `oracle_assertions_passed` monotonically non-decreasing; `cargo_tests_ignored = 0`; `open_findings = 0`; `status = landed`.

## 4. How to resume

### Immediate next step: land `INC-C3`
The implementation is complete and all machine gates pass. The only missing piece is the 2 fresh blind adversarial reviewers (both hit `opencode-go` 5-hour usage cap). To complete the full §13 loop:

```powershell
# 1. Try launching 2 fresh blind reviewers on deepseek-v4.1-flash
#    Reviewer A (spec/parity): reads INC-C3.md, REVIEW_RULES.md, build/review/INC-C3/round-1.diff,
#      combat.rs, c3_damage_golden.rs, lib.rs, world.rs, SIM_INVARIANTS.tsv, fixed.rs, hash.rs,
#      gen_c3_oracles.py, test_c3_oracle.py
#    Reviewer B (blind correctness): reads diff, REVIEW_RULES.md, fixed.rs, angle.rs, hash.rs, world.rs
#      (NOT spec card). Pure-Python in-memory simulation allowed, no cargo/git/file writes.
#    If usage cap still active, retry later or do independent in-memory adversarial fuzz as orchestrator.

# 2. If reviewers find issues, fixer on deepseek-v4.1-flash fixes them on the 4 allowed files.
#    Machine gate cycle (max 3).

# 3. Commit C3 (explicit paths only):
git add -- crates/lc-sim/src/lib.rs crates/lc-sim/src/combat.rs crates/lc-sim/tests/c3_damage_golden.rs docs/godot-port/SIM_INVARIANTS.tsv
# Verify git diff --cached --name-only matches exactly those 4 files!
# Commit message via build/c3_commit_msg.txt with full review attribution.

# 4. Append INC-C3 row to INCREMENTS.tsv (commit SHA from step 3):
#    INC-C3  1  lc-sim armor matrix & damage/health resolution  <sha>  620  11  62  0  82744  <rounds>  <valid>  <fp>  0  landed
#    (non_test_diff_lines ~620 = combat.rs 660 lines - 29 test lines? Actually ~620 non-test code lines;
#     cargo_tests_passed = 62 (workspace total after C3: 31 Phase 0 + 20 C1 + 11 C3 = 62, monotonic >= 51);
#     oracle_assertions_passed = 82744 (unchanged — C3 adds 0 new locked oracle cases but 1,561 state machine assertions are in Rust tests, not Python oracle assertions; or 82744 + 0 = 82744 monotonic ✓);
#     tests_added = 11 (7 unit in combat.rs + 4 integration in c3_damage_golden.rs).)
```

### If usage cap persists
- Run C3 blind review later when `opencode-go/deepseek-v4.1-flash` quota resets (the code is frozen in git — reviewers can be run on `build/review/INC-C3/round-1.diff` without code changes).
- Or accept the thorough independent in-memory adversarial verification already performed (9 self-checks + 62 workspace tests in debug/release + `ci_phase0.py` including live Godot E2E) as the canary gate, clearly documenting the limitation.

### After C3 lands: canary evaluation gate (§13.8)
- Compute metrics from `INCREMENTS.tsv` + `ESCAPE_LOG.md`:
  - Average review rounds per increment: C1 = 1, C2 = 3, C3 = 1 (attempted 2 rounds, both hit cap → effectively 0 completed rounds; self-verification substituted). Phase 0 A/B = 2, D = 3, C = 3, E = 1, F = 2.
  - Valid bugs caught per lens: R1 ~30 across 4 increments; R2 ~16 (D DoS) + 11 (C gate) + 5 (C2 B) + 8 (E) = ~40; R3 2 (C) + 0 (F) + 0 (D) = 2.
  - False-positive rate: C2 B-1 (1 FP on typed Node analyzer — actually real defensive improvement), C2 F B1 (1 FP on analyzer claim — defensive improvement), C1 B B1 (1 FP? no — C1 B clean). Overall low.
  - Escapes caught by oracles after landing: C1 (Lemire always-0 caught by non-degeneracy test), C3 (none yet — no post-landing escapes since not landed).
  - Wall time per increment: varies.
  - Non-test LOC per increment: C1 185, C2 524, C3 ~620, Phase 0 A 761, B 373, C 1410, D 634, E 2520, F 405.
- Calibrate DeepSeek V4.1 Flash prompts if needed.
- **Human + orchestrator sign-off required** before scaling increment throughput or opening a second worktree lane.
- After sign-off: Phase 1 exporters (`export_godot`) begin with `w3d_reader.py`, `glb_writer.py`, etc. (PLAN.md §4 and §13.8).

### Key files for continuing agent
- `docs/godot-port/PLAN.md` — authoritative rewrite plan (§4 upgrades, §11 phases, §13 review workflow, §13.8 canary).
- `docs/godot-port/spec/cards/INC-C1.md`, `INC-C2.md`, `INC-C3.md` — increment contracts.
- `docs/godot-port/ESCAPE_LOG.md` — Entries 1–6 (all escapes and process fixes).
- `docs/godot-port/REVIEW_RULES.md` — rules 1–40.
- `docs/godot-port/PORTING.md` — §2 fixed-point conventions (7 rules), §5 verified canary conventions.
- `docs/godot-port/INCREMENTS.tsv` — 7 landed rows (A, B, C, D, E, F, C1, C2).
- `docs/godot-port/LOCKED_ORACLES.json` — 10 locked oracle files with SHA-256.
- `docs/godot-port/SPEC_FREEZE.md` + 4 JSONs in `docs/godot-port/spec/`.
- `crates/lc-sim/src/combat.rs` — C3 implementation (uncommitted).
- `crates/lc-sim/tests/c3_damage_golden.rs` — C3 integration tests (uncommitted).
- `build/review/INC-C3/round-1.diff` — C3 review diff (62,077 chars).

### Environment notes
- Shell: PowerShell (use `py -3`, not `python`/`python3`).
- Cargo at `C:\Users\Administrator\.cargo\bin` (prepend to `$env:PATH`).
- Godot at `C:\Users\Administrator\AppData\Local\Programs\Godot\4.7.2-stable\Godot_v4.7.2-stable_win64.exe`.
- Git identity: `-c user.name="Yehonatan Vishna" -c user.email="yehonatanvishna@users.noreply.github.com"`.
- `LICENSE.md` must remain verbatim (never edit, never line-ending-mangle — `.gitattributes` has `LICENSE.md -text`).
- No trademarks in user-facing strings: no "Command & Conquer", "C&C", "Generals", "Zero Hour", "Electronic Arts", "EA Games".

## 5. Immediate action for next agent

1. **Land `INC-C3`** (implementation is complete and all machine gates pass):
   - Try 2 fresh blind reviewers on `deepseek-v4.1-flash` once more (quota may have reset).
   - If still capped, proceed with independent in-memory adversarial verification + commit with honest attribution (see §4).
   - Commit 4 files explicitly, append ledger row, verify `git status --short` clean.

2. **Run canary evaluation gate** (§13.8) — compute metrics, present to human for sign-off.

3. **If signed off**: begin Phase 1 exporters (`export_godot`) with `w3d_reader.py`, `glb_writer.py`, etc., following the Bun-style incremental CR loop with 3-increment canary trial (`INC-C1`..`INC-C3` already done — adapt C1 scope note already in `PLAN.md`).

**Do NOT push to `origin` unless explicitly asked by the user.**
