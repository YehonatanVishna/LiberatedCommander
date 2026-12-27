# Spec Card `INC-P0-A` — `lc-math` & Deterministic `World` Harness (+ `lc-soak`) (Post-Round-1 Contract)

## Scope & allowed files
- `crates/lc-math/**` (`Fixed` Q16.16, `Angle` u16, `LogicRng` xoshiro256**+SplitMix64, `xxhash64`, `CanonicalWriter` + `CanonicalWriteError`).
- `crates/lc-sim/**` (Phase 0 deterministic `World` harness + `WorldSnapshot` + `MAX_PENDING_COMMANDS`).
- `crates/lc-soak/**` (`hash-trace`, `self-check` CLI).

## Locked rules & invariants
- **30 Hz** fixed logic ticks. Non-test code in `lc-math`/`lc-sim`/`lc-soak` has zero floats, no `HashMap`/`HashSet`, no wall-clock time, no `unsafe`, no `Cell`/`RefCell`, no `.unwrap()`/`.expect()` (note `lc-math/src/lib.rs` denies clippy `unwrap_used`/`expect_used` even in tests — tests use `?` or `match` or `unwrap_or` on Option-returning test helpers, never `.unwrap()`).
- `Fixed` Q16.16: `from_int` clamps `[-32768, 32767]` via const-safe `if/else`; `from_ratio`/`checked_div` round half away from zero via `i128` and return `None` on `den == 0`; `mul` rounds half away from zero; add/sub/neg/abs saturate; `floor_int` toward `-∞`, `trunc_int` toward `0`.
- `Angle` u16 binary: wraps on add/sub, `shortest_delta_to` in `[-32768, 32767]` (`180°` → `-32768`), `advance_toward` shortest direction without overshoot (including `i16::MIN` magnitude 32768 handled via unsigned `wrapping_neg`).
- `LogicRng` xoshiro256** + SplitMix64 (`z >> 31` finalizer — matches published SplitMix64(0) vectors `0xE220A8397B1DCDAF`, `0x6E789E6AA1B965F4`).
  - **`next_u32_below(bound)`** MUST use **Lemire full-64-bit multiply-high**: `prod = u128::from(next_u64()) * u128::from(bound)` then `prod >> 64` (NOT `next_u64() >> 32` which makes `prod >> 64` always 0!). `bound <= 1` returns `0`.
  - Tests verify exact Python-computed golden vectors for `(seed=42, b=7)` 20 draws, `(1, 100)` 12 draws, `(7, 1_000_000)` 8 draws, `(99, u32::MAX)` 5 draws, plus **non-degeneracy** (at least 4 distinct values in 20 draws of bound=7 and at least one > 0 — range-only `< bound` tests are forbidden as insufficient).
- `xxhash64` matches published/Python reference vectors; `CanonicalWriter` little-endian canonical bytes; `write_str` returns `Result<(), CanonicalWriteError>` with checked `u32::try_from(s.len())` length prefix (no truncating `as u32`).
- `World`:
  - Treasuries `u32` credits never negative (`try_spend` checks `>=`, `deposit` saturates). Max 64 players on `World::new` (`min(64)`).
  - `MAX_PENDING_COMMANDS` constant (`1_000_000`); `enqueue_command(&mut self, cmd) -> bool` returns `false` (no push) when `command_queue.len() >= MAX_PENDING_COMMANDS`, else pushes and returns `true`.
  - `step_tick` drains FIFO command queue in phase 1 (counting `applied_commands`/`rejected_commands` — invalid player slot or insufficient credits reject), advances RNG once per tick, increments `tick` (wrapping_add).
  - Every mutable field of `World` (`tick`, `seed`, `rng` state, `treasuries` values in slot order, `command_queue` pending contents & length, `applied_commands`, `rejected_commands`) is in BOTH `hash_state` and `WorldSnapshot` (`SIM_INVARIANTS.tsv` rows `SI-W-001`..`SI-W-007` — matches implementation field-for-field).
  - `from_snapshot` rejects wrong `format_version`, `rng_state == [0; 4]` (absorbing zero xoshiro state), `treasuries.len() > 64`, and `pending_commands.len() > MAX_PENDING_COMMANDS` (`>` — a full queue of exactly `MAX_PENDING_COMMANDS` produced by `enqueue_command` must roundtrip `Ok`!). Round-trip test verifies post-load hashes match uninterrupted ticks with non-empty pending queue.

## Machine gate requirements
`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (0 failed, 0 ignored), `review_guard.py` clean, debug vs release `lc-soak hash-trace` byte-identical.
