# Escape & Review Process Log

Per PLAN.md §13.7: tracks defects caught by adversarial review / oracles that passed earlier machine gates, and the process or test changes made so the same class cannot silently pass again.

## Entry 1 — Phase 0 Round-1 blind adversarial review (8 reviewers on `opencode-go/deepseek-v4.1-flash`)

Scope reviewed: 4 Phase 0 increment diff files (`INC-P0-A`..`INC-P0-D`), each reviewed by two independent fresh-context reviewers (A = spec/parity with spec card; B = blind cross-cutting diff+rules only, neither seeing implementer reasoning or each other). Machine gates (fmt, clippy `-D warnings`, 24 unit tests, `review_guard`, 44 Python tests) were all green before review.

### Notable confirmed catches that machine gates and existing tests missed

1. **`LogicRng::next_u32_below` always returned 0 (`INC-P0-A`, caught independently by BOTH Reviewer A and Reviewer B — blocker):**
   - Code fed a 32-bit value (`next_u64() >> 32`) into Lemire multiply-high and shifted `>> 64` → product `< 2^64` so `prod >> 64 == 0` always.
   - **Why tests missed it:** unit test only asserted `next_u32_below(7) < 7` — a tautological upper-bound check trivially satisfied by constant `0`.
   - **Process fix (applied to `REVIEW_RULES.md` and test author cards):**
     - Rule added: range/uniformity tests must assert **non-degeneracy** (at least K distinct outputs over N draws and hits of non-zero values) and compare against **independent cross-language golden vectors** (exact Python `((x * bound) >> 64)` over full 64-bit xoshiro outputs), never just `< bound`.
     - Also `review_guard.py` test quality review prompt for Reviewer A now explicitly asks for tautological range checks (`assert!(x < bound)` on unsigned draws without lower-bound/diversity check).
2. **`canonical_sort_commands` depended on packet arrival order when `(slot, seq)` tied (`INC-P0-B`, caught independently by BOTH Reviewer A and Reviewer B — major desync risk):**
   - Stable `sort_by_key` on `(slot, seq)` left equal-key entries in input arrival order.
   - **Process fix:** canonical sort must use a **total order** over all compared fields (`(slot, seq, payload_bytes)`), and tests must permute input order (`reverse()`) and assert identical outputs. Added to `REVIEW_RULES.md` network rule.
3. **Windows path canonicalization bypasses in `lc-data` (`INC-P0-B`):** trailing-space/dot segments (`".. "`), case-variant collisions (`Foo.data`/`foo.data`), control/wildcard chars, reserved device names (`CON.data`) accepted.
   - **Process fix:** canonical data paths restricted to **lowercase ASCII allowlist** segment grammar (no dots/spaces/uppercase in stems, `.data`/`.json` extension only, reserved device stems blocked), and test suite includes Win32 normalization cases.
4. **Static review gate (`review_guard.py`) bypasses and false positives (found by both reviewers on `INC-P0-C` — 14 distinct concrete cases):**
   - Escaped backslash char literal `'\\'` lexer off-by-one swallowed code up to next apostrophe; `cr#"..."#` raw C-strings unhandled.
   - `1.` and `1.e3` float literals bypassed `NO_FLOAT_LITERALS`; hex integers like `0xf32` and char escapes `'\u{1f32}'` falsely flagged.
   - UFCS `Option::unwrap(o)` and `core::ffi::c_float` bypassed `NO_UNWRAP_EXPECT` / `NO_FLOAT_TYPES`.
   - `debug_assert![...]` / `debug_assert!{...}` delimiters skipped; mutating methods like `.or_insert` missed.
   - `use std::{fs}` bypassed `std::fs` ban in `lc-gdext`; `#[cfg_attr(test, ignore)]` bypassed `NO_IGNORED_TESTS`; non-`#[cfg(test)]` `#[test]` fns and `crates/*/tests/*.rs` false-positived; doc/non-doc comment paragraph merging hid excuse comments; `verify_phase0.py` Godot gate missed generic `ERROR:` lines on import/run.
   - **Process fix:** all 14 repro cases turned into permanent regression tests in `test_review_guard.py` (written before/alongside fix and verified to catch old behavior — see fix commit diff). Also added `clippy.toml` defense-in-depth for disallowed filesystem/types/methods.
5. **INI & map reader robustness gaps (`INC-P0-D`):**
   - `parse_ini` failed on 3 of 78 generator-emitted core INIs (`Credits.ini` bare `Blank`, `GameLODPresets.ini` single-line `LODPreset` records) and `MapCache.ini` uppercase `END`; `parse_percent('50')` missed C++ always-divide-by-100 rule; `//` wrongly treated as inline comment (C++ uses `;` only) and `\` wrongly treated as quote escape; `map_reader` assumed `HeightMapData` chunk order before `BlendTileData`, trusted negative counts/lengths from `DataChunkReader`, coerced string `'No'` with `bool()` to `True`, and silently discarded non-empty `PlayerScriptsList` bodies.
   - **Process fix:** added regression test iterating **all 78+ generator INI files** through `parse_ini` (zero exceptions allowed), uppercase `END` via `MapCache.ini` round-trip, chunk-order permutation test, negative-length fuzz checks (`MapFormatError`), string bool coercion tests, and raw preservation of `PlayerScriptsList` bytes. Spec card `INC-P0-D.md` updated to C++ `;`-only comment parity and `END` case-insensitivity.

### Machine-caught oracle mismatch (earlier in Phase 0 setup, pre-review)
- During `lc-math` bring-up, golden xoshiro test failed: Python reference generator had a typo `z >> 32` instead of canonical SplitMix64 finalizer `z >> 31`. Investigation proved Rust matched published canonical SplitMix64(0) reference vectors (`0xE220A8397B1DCDAF`, `0x6E789E6AA1B965F4`). Fixed Python generator values and added explicit SplitMix64 published-vector test to lock algorithm identity. Lesson: cross-language golden vectors must themselves be anchored to at least one published specification test vector, not two copies of the same potentially-typo'd formula.

## Entry 2 — Round-2 fresh blind review catches (input DoS & spec consistency)

### A. Round-2 D reviewers found denial-of-service and silent data-loss bugs (verified with watchdog subprocess tests)
1. **Infinite-loop hang on negative chunk size in map reader (`blocker`):**
   - Reviewer B crafted a `.map` containing a nested `PlayerScriptsList` chunk header with `size = -10` and confirmed `read_map_bytes` **hung indefinitely** (watchdog killed process after 2 s). Root cause in legacy `DataChunkReader`: `open_chunk` accepted negative `size` (`end_pos = _pos + size < _pos`), and `_read_raw(n)` accepted negative `n` (rewinding `_pos` backwards), so `read_remaining()` rewound to the same offset forever inside `while not r.at_end_of_chunk()`.
   - **Process / code fix:**
     - Fix **at the lowest shared primitive** (`DataChunkReader._read_raw` and `open_chunk`), not just at one caller: reject `n < 0` in `_read_raw` (`ValueError`), reject `size < 0` in `open_chunk` (`ValueError`), and reject child `end_pos` beyond parent chunk `end_pos`.
     - Proof of termination: every `open_chunk` consumes 10 header bytes and with `size >= 0`, `end_pos >= pos_after_header` = `pos_before_open + 10`; `close_chunk` never moves `_pos` backwards — so each open/close pair advances `_pos` by **≥ 10 bytes**, making infinite chunk loops mathematically impossible.
     - Also `map_reader` validates `sub_size >= 0` before reading sub-chunk bodies and wraps inner errors into `MapFormatError` via top-level boundary wrapper.
2. **Billion-digit integer expansion hang in `parse_int('1e1000000000')` (DoS, GIL-blocked >10 s):**
   - Python `Decimal` happily parses `1E+1000000000` and `int(d)` expands it into a 1,000,000,001-digit integer blocking CPU/memory.
   - **Fix & rule:** numeric INI parsers must validate **grammar and input string length BEFORE numeric conversion** (`re.fullmatch(r"[+-]?\d+", s)` and digit count ≤ 20 for SAGE integers, rejecting `1e2`, underscores, and exponent strings; duration helpers cap magnitude e.g. `|ms| <= 1e9` before `ceil`/int math). Never run `int(Decimal(untrusted))` on unbounded exponent strings.
3. **`NaN`/`sNaN`/`Infinity` leaked through `Decimal`:**
   - `Decimal('NaN')` is a valid Decimal object; comparisons raise `InvalidOperation` and `int()` raises `OverflowError` instead of `IniParseError`.
   - **Fix & rule:** `parse_decimal` checks `d.is_finite()` immediately after construction (raising `IniParseError` otherwise), and duration helpers wrap `decimal`/`overflow` errors into `IniParseError`.
4. **Silent data loss & parser bounds gaps:**
   - `parse_ini` returned `root.children` only, dropping `root.fields` → top-level `LODPreset` records in `GameLODPresets.ini` vanished (`parse_ini` returned `[]`). Our earlier test only asserted *absence of exceptions* across 75 INIs — **not content preservation**.
   - `n_blend_slots` / `n_cliff_slots` = 0 accepted (`range(count - 1)` negative → 0 items read, `close_chunk` skipped leftover payload); multiple `PlayerScriptsList` chunks overwrote one key; `HeightMapData` accepted `width = height = 2e9` with `data_size = 1` without checking `width * height == data_size`.
   - **Fixes & rules:**
     - Root-level fields preserved in returned list via explicit `GlobalFields` block; test asserts exact `LODPreset` count and values accessible, not just no-exception.
     - Slot counts enforced `>= 1` (reserved slot 0 invariant); `width * height == data_size` checked in exact Python integers before reading bytes; multiple `PlayerScriptsList` bodies accumulated in ordered `player_scripts_bodies` list (nothing overwritten).
     - **New rule (to merge into `REVIEW_RULES.md` after active reviewers finish reading it):** parser tests must assert **semantic content and round-trip completeness**, not merely `parse() does not raise`. Every `while` loop reading untrusted stream headers must have a provable strict cursor-progress invariant per iteration. Denial-of-service regression tests must run inside `subprocess.run(..., timeout=N)` so a future regression fails fast instead of hanging CI forever.

### B. Other Round-2 & spec-review catches recorded for triage
- `INC-P0-A` `MAX_PENDING_COMMANDS` `pub const` in private `world` module omitted from `lib.rs` `pub use` → fixed by adding `MAX_PENDING_COMMANDS` to `pub use world::{...}` in `crates/lc-sim/src/lib.rs` (verified with `cargo test -p lc-sim` green). Rule: any `pub const`/type listed in spec card deliverables must be reachable from crate root (add crate-root import compile test).
- `INC-P0-E` Reviewer 1 found 8 spec/rulebook inconsistencies (being fixed after Reviewer E2 finishes reading same files):
  - HAZMAT `FLAME` multiplier conflict: `PLAN.md` §4.2 line had draft `0.25` (−75%) while locked `upgrade_effects.py`/tests/desc had `0.5` (−50%). Decision: **align `PLAN.md` to locked `0.5`** (poison immunity + 50% flame reduction) so PLAN, single-source table, tooltips, and `SPEC_FREEZE.md` all agree.
  - `SPEC_FREEZE.md` missing the full 14-upgrade parameter table (`render_markdown` stored `upgrade_effects` but never rendered it) → add rendered 14-row upgrade table with params, prereq, purchasing buildings, and truthful description directly from `UPGRADE_EFFECTS`.
  - EMP Mines button set placement wording vs overlay (`CS_SyndicateHQ` + `CS_SyndicateTech` — avoid shared `CS_StructureSell` used by non-Syndicate buildings); align `PLAN.md` and `SPEC_FREEZE.md` text to exact sets (or explicit clone sets).
  - Junk Repair out-of-combat flag explicit `resets_on_firing` / `last_damage_or_shot_tick` parameter and spec wording ("neither took damage nor fired a weapon").
  - `SIM_INVARIANTS.tsv` `test_ids` had `test_` prefix not matching Rust `fn` names (Rust test functions have no `test_` prefix in our code) → fix all IDs to exact Rust function names and add Python test asserting every `test_ids` entry in TSV resolves to a real `fn <name>(` in `crates/**/*.rs`.
  - Power pulse/interval schedule ambiguity (`count * interval` vs `(count-1) * interval` wording `6.4s`/`5.3s`, inclusive pulse indices giving 11 pulses instead of 10): specify exact half-open schedule in `power_params.py` and `SPEC_FREEZE.md` — impacts/salvos spawn at `t0 + i*interval_ticks` for `i in range(count)` (span between first and last = `(count-1)*interval`), and periodic pulses fire at `t0 + (i+1)*interval_ticks` for `i in range(duration_ticks // interval_ticks)` (strictly `0..num_pulses` half-open count, never `0..=` inclusive!). Document exact formulas and make `truthful_desc` match computed spans.
  - Stale `power_params` airstrike comment (`45` instead of `42`) and `BEHAVIOR_PARITY.tsv` `planned_test_id` prefix `'py ...'` / duplicate ID row — clean up and enforce TSV column validators in Python tests.
- `INC-P0-C` Round-2 spec reviewer found 5 additional gate/report bugs (to fix once C blind reviewer finishes reading them):
  - `verify_phase0.py` Gate 7 result dict omitted `stdout`/`stderr` keys → failure path `record()` raised `KeyError` and never wrote `build/phase0_report.json` (masked because Godot passed). Also 4 gates called `results.append(r)` AND `record(r)` (which appends internally) duplicating entries so 9 checks reported `13/13` — clean single-append ownership via `record()` and ensure every result dict includes `stdout`/`stderr` keys. Lesson: **failure reporting paths must be exercised by tests** (inject synthetic failed gate result and assert JSON report written and exit code nonzero — happy-path tests never touch failure branch!).
  - `review_guard.py` `strip_cfg_test_items` stopped at `;` inside `[T; N]` array types before `{`, leaving partial item tokens and false `NO_FLOAT_LITERALS` on `#[cfg(test)] static E: [f32; 4] = ...` → fix item skipper to track bracket/paren depth (`[]` and `()`) and only treat `;` as item terminator when `brace_depth == 0 and bracket_depth == 0 and paren_depth == 0`.
  - `////` four-slash comments treated as doc (`rest.startswith("/")` matched all slash runs) → Rust doc comments are exactly `///` (but not `////`) or `//!`; set `is_doc` accordingly.
  - Bare prefix mutator calls inside `debug_assert!(set_foo(3))` / `add_energy(5)` missed because prefix check required preceding `.`/`::` → flag any ident starting mutating prefix followed by `(` regardless of preceding token.

## Entry 3 — Round-3 verification, clippy activation, and tooling gotchas

1. **`parse_decimal` accepted PEP 515 underscores and Unicode digits (Round-3 fuzz minor):**
   - `Decimal("1_0")` = 10 and `Decimal("١٢٣")` = 123 succeeded while `parse_int` rejected both — inconsistent with SAGE ASCII `scanReal`.
   - **Fix:** `_PLAIN_DECIMAL_RE` (`^[+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?$`), `len(s) <= 64`, and `abs(d.adjusted()) <= 100` exponent cap inside `parse_decimal` itself (so even callers doing `int(parse_decimal(x))` are protected in O(1) from exponent bombs). Permanent tests cover underscores, Arabic-Indic/fullwidth digits, `1e101`, `1e-101`.
2. **`clippy.toml` alone does not enable lints (`E2` B3 catch):**
   - `clippy.toml` defines configuration for `disallowed_methods`/`disallowed_types`, but Clippy leaves those lints at `allow` unless Cargo/compiler lint levels opt in. None of our manifests enabled them → config was silently inert.
   - **Fix & lesson:** root `Cargo.toml` declares `[workspace.lints.clippy] disallowed_methods = "deny"` and `disallowed_types = "deny"`, and every crate's `Cargo.toml` has `[lints] workspace = true`. Verified empirically with a temporary negative probe (`std::fs::read` + `HashMap` failed clippy with exit 101 citing both disallowed lints, then probe deleted) and clean workspace clippy (`-D warnings` exit 0).
   - **Gotcha:** Cargo 1.101 deprecates kebab-case `disallowed-methods` / `disallowed-types` keys in **`Cargo.toml`** in favor of underscore names (emits manifest warnings); `clippy.toml` keys remain kebab-case `disallowed-methods` / `disallowed-types`. Also aligned `PLAN.md` §6.4 (`user://` I/O uses Godot `FileAccess`/`DirAccess`, never `std::fs`) and `REVIEW_RULES.md` Rule 21 so docs do not contradict the ban.
3. **`make_review_diff.py` dumped unchanged tracked files as "NEW UNTRACKED":**
   - Line `is_untracked = st.startswith("??") or st == ""` treated clean tracked files (empty `git status --porcelain`) as untracked and appended their full contents to review diffs.
   - **Fix:** `is_untracked = st.startswith("??")` only — unchanged tracked files are omitted from diffs.
4. **Windows case-insensitive directory collision (`tests/` vs `Tests/`):**
   - Repo already has tracked `Tests/` (capital T) directory for legacy test scripts. On Windows writing `tests/godot_e2e/...` landed physically in `Tests/godot_e2e/` while git pathspec `tests/godot_e2e` failed `ls-files`.
   - **Rule:** on Windows hosts with existing capital-case directories, verify physical `git ls-files` casing before writing cross-platform paths; canonical E2E path is `Tests/godot_e2e/` and all scripts/workflow/card references must use exact `Tests/godot_e2e/` so Linux CI finds the file.
5. **Godot headless `--import` must never be combined with `--quit`:**
   - Combining `--import --quit` crashes Godot 4.7.2 at `0xC0000005` during layout load. Passing `--import` alone imports resources, writes `.godot/extension_list.cfg` (required at runtime to load `.gdextension` files — running Godot without ever importing fails to load GDExtensions!), and exits cleanly with code 0.
   - Encoded in `scripts/verify_phase0.py`, `scripts/run_godot_e2e.py`, `scripts/ci_phase0.py`, and `scripts/dev_build.ps1`/`.sh`. Also documented gdext 0.5.6 API details in `TOOLCHAIN.md` (`WithBaseField`, `try_get_node_as`, `delta: f32`, `gdext_rust_init`).

## Entry 4 — Round-3 fix-verification catches and sentinel-test rule

1. **Generic angle-bracket commas truncated `#[test]` item skipping (`INC-P0-C` R3 reviewer C3-1):**
   - `#[test] fn t() -> Result<(), String> { let _ = Some(1).unwrap(); Ok(()) }` stopped skipping at the `,` inside `Result<(), String>` and flagged `.unwrap()` inside the test body (`NO_UNWRAP_EXPECT`). Similarly `fn helper<T, U>()` stopped at `,` inside `<T, U>`.
   - **Fix:** bounded lookahead `_looks_like_generic_open` (≤200 tokens, bails on `;`/`{`/`}` at local depth 0) plus `d_angle` tracking on `<` (following header ident) and `>`/`>>`; `,` terminates only when `d_angle == 0`, while `;` at brace/paren/bracket depth 0 always terminates as a safety bailout. `<` comparisons like `const C: bool = A < B;` do not start angle groups because lookahead hits `;` without `>`.
2. **Vacuous test masked the skipper bug (`C3-2`) — sentinel-token test rule:**
   - Existing test used `#[test] fn t() -> Result<(), [u8; 4]> { Ok([]) }` — body contained NO banned tokens, so partial stripping that left `{ Ok([]) }` unstripped still returned `[]` and passed!
   - **Rule & fix:** every code-stripping/skipping test must place **sentinel forbidden tokens inside** the region expected to be skipped (e.g. `let x: f32 = 1.0; Some(1).unwrap()` inside the test body) AND assert clean output, PLUS place **sentinel violation code immediately after** the skipped item (e.g. `fn bad_prod() { let y: f32 = 1.0; }`) and assert it IS still caught (proving neither over-swallowing nor under-swallowing). Applied to `Result<(), [u8; 4]>`, `Result<(), String>`, `<T, U>`, nested `>>` generics, struct field `Result<u32, u32>,`, `A < B` const control.
3. **Clean Round-3 closures:**
   - `INC-P0-F` R3 blind verification reviewer returned **clean (0 findings)** after `_failed`/null guards, untyped `_sim` Variant handle, `Tests/godot_e2e/` canonical casing, strict `--godot` explicit checks, and workflow `Tests/**` filters.
   - `INC-P0-D` R3 reviewers returned clean / 1 minor (ASCII decimal grammar — fixed). `INC-P0-A`/`B` clean in R2.
   - Full `ci_phase0.py` and `verify_phase0.py` (9/9 unique gates) run green locally including live Godot 4.7.2 engine E2E (tick advance, pause freeze of tick+hash, resume, exit 0, zero error lines).

## Entry 5 — Phase 1 Canary preparation & INC-C1 escapes (oracle locks & CORDIC underflow)

1. **`cargo fmt --all` reflowed a hash-locked `.rs` oracle table (caught by `review_guard` `LOCKED_MANIFEST`):**
   - `trig_table.rs` (257-entry sine table + 16 CORDIC constants) was generated with 8 values/row and its LF byte SHA-256 locked in `LOCKED_ORACLES.json`. Machine gate ran `cargo fmt --all` (orchestrator formatting step before `fmt --check`), which reflowed rows to 16 values/row — identical values, different bytes → `review_guard` failed `LOCKED_MANIFEST: locked file hash mismatch`. `git status` ran BEFORE `cargo fmt` in the script, masking that `cargo fmt` was the writer!
   - **Process & code fixes:**
     - Locked Rust `.rs` table files must emit **`#[rustfmt::skip]`** on each table const, and orchestrator must run `cargo fmt --all` BEFORE verifying `review_guard` hash locks when validating a `spec-oracle` commit (never trust `git status` taken before formatting).
     - Added `test_c1_oracle.py` assertion requiring `#[rustfmt::skip]` count == 2 on `trig_table.rs`; Rule 4 updated. Locked text/JSON oracles (`.txt`/`.json`) are never touched by `rustfmt` (C1 `.txt` and C3 `.txt` vectors unaffected).
2. **CORDIC `atan2` without input normalization loses 1798 Angle units (~10°) on extreme aspect ratios (caught by orchestrator pre-lock math test):**
   - Raw Q16.16 CORDIC vectoring directly on `i32` raws had max angular error **1798 Angle units** on extreme pairs like `y = 2^31, x = 1` — `y >> i` right-shift underflowed to 0 so `y` never converged.
   - **Fix verified BEFORE oracle lock:** shared power-of-two left-shift pre-normalization of both `x` and `y` placing highest bit of `max(|x|,|y|)` at bit **48** (`shift = 48 - msb` in `17..=48`, always positive left shift — scales both components by exact `2^shift`, preserves all ratio bits, max post-rotation magnitude `< 2^50` vs `i64::MAX` `9.2e18` so >13 bits of headroom). Error dropped from 1798 to **3 Angle units** on locked vectors (4 on 200k multi-magnitude stress corpus); locked tolerance predeclared `<= 8` Angle units. Lesson: pre-lock oracle self-tests must include extreme aspect ratios and non-degeneracy checks, not just typical-unit samples.
3. **`u128` vs `i128` clamp type slip in spec-card pseudocode caught immediately by machine gate:**
   - Card wrote `r.min(i128::from(i32::MAX))` where `r = isqrt_u128(...)` is `u128`; implementer copied it literally → `E0308` on machine gate (fix: `r.min(i32::MAX as u128)` in both code and card). Also `scripts/make_review_diff.py` and PowerShell quoting gotchas handled by using `git commit -F build/<msg>.txt` for multi-line commit messages with exact explicit staging lists.

## Entry 6 — INC-C2 Round-1 review (differential & codec fuzz catches)

1. **Grouped `IniBlock.fields` loses cross-key line interleaving → stale value on mixed-case duplicates (A-1/B-1, major):**
   - `_field` iterated `blk.fields.items()` and overwrote `val` per matching key, returning `vals[-1]` of whichever distinct-case key appeared last in dict insertion order. For `TextureWidth=32`, `texturewidth=64`, `TextureWidth=16`, it returned `64` (stale!) instead of the last line's `16`.
   - **Fix & rule:** since `IniBlock.fields` groups by exact key and drops cross-key line ordering, **ambiguous multi-case-spelling duplicates are rejected** (`MappedImageError`) in BOTH production and reference (never silently pick stale values). Repeated identical-case key still uses `vals[-1]` (line order preserved within a single exact-case key list). Documented in Rule 35 and `INC-C2.md`.
2. **Toy reference INI scanner diverged from Phase 0 `ini_reader` (A-4/A-5):**
   - Oracle generator had written its own quick `line.split(";", 1)[0]` line scanner to be "independent", which wrongly stripped `;` inside quotes (`Status = "A;B"`) and kept quotes on block names (`MappedImage "Icon Quad"`) — diverging from C++-verified `ini_reader` behavior.
   - **Fix & rule (Rule 35):** independence belongs in the *validation/semantics* logic, NOT in writing a second inferior INI lexer! Oracle reference parsers must tokenize via the verified Phase 0 `ini_reader.parse_ini` and apply spec validation rules on parsed blocks. After switching reference to `ini_reader`, all original 4 positive `expected_data_utf8` remained byte-identical and all 17 original negatives still failed (verified programmatically before lock commit `9d3522adc`).
3. **More numeric/canonical/parser hardening catches (B-2..B-6, A-3):**
   - `\d` in `Coords` / `TextureWidth` accepted Arabic-Indic (`٣٢`) and fullwidth (`０`) digits → ASCII `[0-9]` everywhere (Rule 35).
   - `int(dims[0])` on `available_textures` accepted `(32.9, 32.9)` as `(32, 32)` and coerced `bool` → strict `type(d) is int` check.
   - `STEM_RE` allowed Windows reserved device names (`con.tga` → `textures/con.png` which Windows reserves even with extension) → block `con/prn/aux/nul/com1..9/lpt1..9` stems (Rule 31 parity).
   - TGA RLE branch allocated `bytearray(total_px*4)` (~64 MB for `4000x4000`) *before* checking any RLE packet bytes exist — uncompressed path checked length first (`1 KB` peak), RLE didn't. **Fix:** O(1) lower bound `remaining >= ceil(total_px/128) * (1 + bytes_pp)` before allocation, verified by `tracemalloc` peak `< 1 MB` test plus valid long-run RLE counter-test (must not false-reject highly compressed valid RLE!).
   - PNG `tRNS` transparency-key chunk silently ignored → `alpha=255` for transparent pixels. **Fix:** explicitly reject `tRNS` with `PngDecodeError` (unsupported feature must raise typed error — Rule 17 — never silently return wrong pixels; both production and reference model updated + locked negative case).
   - `mapped_images_to_data_json` leaked raw `TypeError` on non-serializable entries → wraps `(TypeError, ValueError)` into `MappedImageError` (single declared error type contract).

**C2 Round-2 fresh blind review addendum (R2B-1..R2B-5):**
- **Fake-success `list(entries)` on wrong container types:** `mapped_images_to_data_json` called `list(entries)` blindly — passing a `dict` produced a JSON array of its keys, a `str` produced an array of chars, and `bytes` an array of byte ints (silent fake-success data corruption!). **Rule for all `.data` JSON writers in Phase 1:** validate top-level container type (`isinstance(entries, (list, tuple))` — never strings/dicts/bytes/sets) and element shape (`isinstance(e, Mapping)` with string keys) BEFORE serializing; never wrap arbitrary iterables with `list()` and call it valid data.
- **`json.dumps` defaults are not canonical-safe:** `allow_nan` defaults to `True`, emitting bare `NaN`/`Infinity`/`-Infinity` which are invalid RFC 8259 JSON. Every `.data` serializer must pass **`allow_nan=False`** and catch `(TypeError, ValueError, RecursionError)` into the typed domain error (`RecursionError` subclasses `RuntimeError`, NOT `ValueError` — serializer wrappers must list `RecursionError` explicitly!).
- **Optional truecolor `PLTE` still has mandatory structural rules:** ignoring `PLTE` pixel use on RGB/RGBA is right, but length must be non-zero multiple of 3 `<= 768`, at most one, and before first `IDAT` (with `continue` so `PLTE` before `IDAT` doesn't trip non-consecutive-`IDAT` state and `PLTE` after `IDAT` fails). Locked a valid `PLTE` positive case plus 5 discriminating negatives (including `771` bytes = multiple of 3 but >768 cap, proving cap is tested independently of `% 3`!).
- **Every integer coordinate group needs a digit cap before `int()`:** `TextureWidth` had a 10-digit cap but `Coords` `(-?[0-9]+)` did not — `Left:` + `'9'*100000` reached `int()` conversion. Fixed in regex (`{1,10}`). **Discriminating test pattern for digit caps (non-timing!):** test with `Left:` + `'0'*99999` and `Left:` + `'0'*19 + '16'` — values `0` and `16` that **pass** numeric bounds checks if `int()` runs! Only a true pre-conversion length cap rejects them, so the test cannot be fooled by interpreter `int` error-wrapping or fast timings.


