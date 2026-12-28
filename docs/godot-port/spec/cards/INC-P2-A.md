# Spec Card `INC-P2-A` — Deterministic `World` Entity Arena, Tick Clock Foundation & State Coverage

- **id:** `INC-P2-A`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat)
- **title:** `lc-sim` generational `EntityArena`/`EntityId`, core tick clock constants + phase schedule, `World` integration (snapshot + hash + read-only queries), `SIM_INVARIANTS.tsv` rows
- **depends_on:** `INC-P0-A` (`World`, `WorldSnapshot`, `CanonicalWriter`, `xxhash64`), `INC-P0-E` (`SIM_INVARIANTS.tsv`), `INC-C3` (`DamageableState` slice — existing code untouched)
- **non-goals:** component tables (`Position`/`Health`/etc.), `PlayerCommand`, partition grid, pathfinder, shroud, spawn/despawn gameplay commands, network queue changes. Those land in later Phase 2 increments.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-sim/src/entity.rs` (**new** — `EntityId`, `EntityArena`, `EntitySlotSnapshot`, `EntityArenaSnapshot`, `ArenaError`, constants, `#[cfg(test)] mod tests` unit tests).
2. `crates/lc-sim/src/clock.rs` (**new** — `LOGIC_TICKS_PER_SECOND`, `TICK_DURATION_RAW`, `TICK_DURATION`, `SimPhase`, `ms_to_ticks_ceil`, `#[cfg(test)] mod tests` unit tests).
3. `crates/lc-sim/src/world.rs` (**EDIT** — move `LOGIC_TICKS_PER_SECOND` out to `clock.rs`; add `entities: EntityArena` field to `World`; add `entities: EntityArenaSnapshot` field to `WorldSnapshot`; bump `SNAPSHOT_FORMAT_VERSION` from `1` to `2`; integrate arena into `to_snapshot`/`from_snapshot`/`hash_state`; add the three read-only entity query methods. **Keep every existing inline test body and assertion unchanged** — only update imports if needed so they still compile).
4. `crates/lc-sim/src/lib.rs` (**EDIT** — add `mod clock; mod entity;` and `pub use` all new public items listed below; keep all existing re-exports intact, including `LOGIC_TICKS_PER_SECOND` now re-exported from `clock`).
5. `crates/lc-sim/tests/p2a_entity_arena_clock.rs` (**new** integration tests).
6. `docs/godot-port/SIM_INVARIANTS.tsv` (**APPEND ONLY** — append 4 new rows `SI-P2A-01`..`SI-P2A-04` at end; never edit existing lines/header; pure LF, trailing newline, each row exactly 11 tab-separated columns).

## NEVER-EDIT / locked files

- `crates/lc-sim/src/combat.rs`, `crates/lc-sim/tests/c3_damage_golden.rs`, `crates/lc-math/**`, `crates/lc-data/**`, `crates/lc-net/**`, `crates/lc-gdext/**`, `crates/lc-soak/**`, all `Cargo.toml`/`Cargo.lock` (no new dependencies are needed — `serde`, `serde_json` dev-dep, and `lc-math` are already available in `lc-sim`).
- `docs/godot-port/LOCKED_ORACLES.json`, all hash-locked oracle files, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this card already committed), all other spec cards/oracles, `LICENSE.md`, `tools/**`, `scripts/**`, `godot/**`.

## Hard rules (machine gates enforce)

- **Do NOT run `cargo`, `rustc`, or `git`.** Orchestrator runs all builds/tests/commits serially after you finish.
- Non-test code in `lc-sim`: zero floats (`f32`/`f64` tokens or float literals — no decimal points in numeric literals), zero `HashMap`/`HashSet`, zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`/`Instant`/`SystemTime`, zero `std::fs` (also forbidden in integration tests by Clippy `disallowed_methods`), zero `.unwrap()`/`.expect(`. Use `Result`/`Option` + `match`/`if let`/`?` in non-test code. Prefer `.get()`/`.get_mut()` with explicit `ok_or`/`let Some(..) = ... else` over unchecked indexing; any indexing must be provably in-bounds in the same function.
- Avoid narrowing `as` casts: use `usize::try_from`, `u32::try_from`, `u64::try_from` with typed fallbacks (`ArenaError::InvalidSnapshot`/`CapacityExceeded` or `unwrap_or(u32::MAX)` for length-prefix writers) rather than `x as usize` on external/free-list values. `EntityId::slot()` is a `u32`; convert with `usize::try_from`.
- Debug vs release must behave identically: no unchecked overflow. Generation increment is only performed after checking `generation < u32::MAX` (so `+ 1` is provably safe). Tick continues existing `wrapping_add(1)`. Time conversion uses `u128` intermediates (never overflows `u128`).
- SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` at top of every new Rust file. Pure LF line endings, no trailing whitespace. `cargo fmt --all -- --check` clean.
- Keep non-test additions within ~450 lines; no `todo!()`/`unimplemented!()`/dummy no-op success/paragraph excuse comments.
- Avoid `clippy::dead_code` warnings: every private helper must be used; public items listed below are re-exported from crate root and do not warn.

## Clean-room / spec references

- `PLAN.md` §7.1 lines 269–275: `World` owns `tick: u64`, `rng`, `entities: EntityArena`; generational `EntityId(index/slot: u32, generation: u32)` over dense slots with deterministic LIFO free list; all iteration walks slots `0..slots.len()` ascending; `state_hash` covers all living entities/arena state and matches snapshot coverage.
- `PLAN.md` §7.2 lines 277–306: fixed 30 Hz tick loop with 12 ordered tick phases (phase 1 command drain .. phase 12 victory/bookkeeping + tick increment). This increment only defines the immutable phase schedule enum/constants; World behavior for existing Phase 0 command drain/RNG draw/tick increment stays byte-for-byte identical apart from adding the entity arena to hash/snapshot.
- `PLAN.md` §6.4 lines 252–253 and `REVIEW_RULES.md` Rule 18: `World` fields stay private (`pub(crate)` or module-private; do NOT expose `entities` for external mutation); external crates get read-only `&self` queries only. New entity lifecycle mutators are inherent methods on the public `EntityArena` value type; `World` itself only exposes read-only entity queries in this increment.
- `PLAN.md` §10.1 lines 470–474: snapshot must explicitly serialize slot generations + free-list order so post-load spawn reuses the exact same slot/generation as an uninterrupted run; bump snapshot format version on incompatible layout changes.
- `PORTING.md` §1 line 14: generational `EntityId` comparisons/sorting use `(slot, generation)`; no raw pointer/reference identity.
- `PORTING.md` §2 line 44 / §5 rule 1: `ms -> ticks` is `ceil(ms * 30 / 1000)` exact integer; simulation tick rate is 30 Hz (`LOGIC_TICKS_PER_SECOND = 30`); `Fixed` is not serde-serialized (irrelevant for these primitive snapshots).
- `PORTING.md` §3 line 56: canonical hashing uses `CanonicalWriter` little-endian fixed-width ints, bool as `0`/`1` byte, u32 length prefixes before collections.

## 1. `crates/lc-sim/src/entity.rs` (exact public API names)

Constants:
```rust
pub const MAX_ENTITY_SLOTS: usize = 1 << 16;
pub const ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION: u32 = 1;
```
`MAX_ENTITY_SLOTS = 65536` is the deterministic hard cap on `slots.len()` (both live allocation and snapshot restore). Tests allocate up to the cap; snapshot restore rejects `slots.len() > MAX_ENTITY_SLOTS` with `ArenaError::InvalidSnapshot`.

### `EntityId`
```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EntityId {
    slot: u32,
    generation: u32,
}
```
- Private fields, exact field order `slot` then `generation` (derived `Ord` is lexicographic `slot` first, then `generation` — this is the required tie-break order per `PORTING.md`).
- `pub const fn new(slot: u32, generation: u32) -> Self`
- `pub const fn slot(self) -> u32`
- `pub const fn generation(self) -> u32`
- `impl core::fmt::Display for EntityId` → `write!(f, "{}:{}", self.slot, self.generation)` (no allocation required beyond formatter).
- Serde derives produce `{"slot":..,"generation":..}`; no custom wire format.

### `ArenaError`
```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ArenaError {
    CapacityExceeded,
    InvalidSnapshot,
}
```
- Implement `core::fmt::Display` with static messages (`"entity arena capacity exceeded"`, `"invalid entity arena snapshot"`) and `std::error::Error`.

### `EntityArena` (metric/semantics)
```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityArena {
    slots: Vec<EntitySlot>,       // private runtime slot: { generation: u32, alive: bool }
    free_list: Vec<u32>,          // private LIFO stack of reusable dead slot indices (top = end)
}
```
- `#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)] #[serde(deny_unknown_fields)] pub struct EntitySlotSnapshot { pub generation: u32, pub alive: bool }` (non-versioned element; unknown fields fail closed).
- `#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)] pub struct EntityArenaSnapshot { pub format_version: u32, pub slots: Vec<EntitySlotSnapshot>, pub free_list: Vec<u32> }` (**NO `#[serde(deny_unknown_fields)]`** — this is a versioned snapshot DTO; per `REVIEW_RULES.md` Rule 16, unknown-field rejection belongs on non-versioned structs only, and a future additive field must deserialize far enough to be rejected by `format_version` in `from_snapshot` rather than by serde).
- Implement `Default` for `EntityArena` → `Self::new()`.
- `pub fn new() -> Self` — empty slots, empty free list.
- `pub fn slot_count(&self) -> usize` — `slots.len()` (high-water mark of ever-created slots).
- `pub fn live_count(&self) -> usize` — count of slots with `alive == true`.
- `pub fn is_empty(&self) -> bool` — `live_count() == 0`.
- `pub fn alloc(&mut self) -> Result<EntityId, ArenaError>`:
  - If `free_list` non-empty, inspect the top (`free_list.last()`) BEFORE popping:
    - validate top index converts to `usize` and indexes `slots` via `.get_mut()`, slot is `!alive` and `generation >= 2` (a legitimate freed slot was incremented at least once on free); otherwise return `Err(ArenaError::InvalidSnapshot)` **without mutating** `free_list` or `slots`.
    - set `slot.alive = true`; pop the free list (it must remove the same validated entry); return `Ok(EntityId::new(slot_idx_u32, slot.generation))`. Generation of a reused slot is NOT incremented on alloc (it was already incremented on free).
  - Else (no reusable slot): if `slots.len() >= MAX_ENTITY_SLOTS` return `Err(ArenaError::CapacityExceeded)`; else convert `slots.len()` to `u32` (fallback `CapacityExceeded`), push new slot `{ generation: 1, alive: true }`, return `Ok(EntityId::new(idx_u32, 1))`.
- `pub fn free(&mut self, id: EntityId) -> bool`:
  - Convert `id.slot()` to `usize`; `.get_mut(idx)`; if slot missing, `!slot.alive`, or `slot.generation != id.generation()` return `false` (no mutation; stale/double free/foreign generation must never touch state).
  - Otherwise set `slot.alive = false`; if `slot.generation < u32::MAX` then `slot.generation += 1` and `free_list.push(id.slot())`; if `slot.generation == u32::MAX`, do **not** push/retire the slot (its generation stays `u32::MAX`, slot is dead forever and never reused). Return `true`.
- `pub fn is_alive(&self, id: EntityId) -> bool` — true iff slot in range, alive, and `slot.generation == id.generation()`.
- `pub fn iter_alive(&self) -> impl Iterator<Item = EntityId> + '_` — iterates alive slots in **ascending slot index order** (`slots.iter().enumerate()`, filter alive). Convert index via `u32::try_from(idx).ok()` inside `filter_map` (never direct `as` cast). Yields `EntityId { slot, generation: slot.generation }`.
- `pub fn write_canonical(&self, w: &mut CanonicalWriter)` — exact canonical byte stream (appended to caller's writer, no domain hash inside):
  1. `w.write_u32(slots.len() as u32 length prefix)` (`u32::try_from(self.slots.len()).unwrap_or(u32::MAX)`).
  2. For each slot in ascending index order `0..slots.len()`: `w.write_u32(slot.generation)`, then `w.write_bool(slot.alive)` (bool byte `0`/`1`). Total `5` bytes per slot.
  3. `w.write_u32(free_list.len() length prefix)`.
  4. For each `slot_idx: u32` in `free_list` **exact stack order bottom→top** (insertion order): `w.write_u32(slot_idx)`.
- `pub fn to_snapshot(&self) -> EntityArenaSnapshot` — `format_version: ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION`, `slots` mapped in index order to public `EntitySlotSnapshot { generation, alive }`, `free_list: self.free_list.clone()`.
- `pub fn from_snapshot(snap: &EntityArenaSnapshot) -> Result<Self, ArenaError>` — validate in this order, returning `Err(ArenaError::InvalidSnapshot)` on any failure (never panic, never silently normalize):
  1. `snap.format_version == ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION`.
  2. `snap.slots.len() <= MAX_ENTITY_SLOTS` and `snap.free_list.len() <= snap.slots.len()` (bounds checked BEFORE allocating `Vec`s of that size). Also if `slots.is_empty()` then `free_list` must be empty (covered by `free_list.len() <= slots.len() == 0`).
  3. Every slot has `generation != 0` (generation `1..=u32::MAX`).
  4. Build a temporary `in_free: Vec<bool>` of length `slots.len()` (allocation after step 2 cap check). For each raw index in `snap.free_list` in order:
     - `usize::try_from` must succeed and be `< slots.len()`;
     - must not already have `in_free[idx] == true` (duplicate free-list entry rejected);
     - target slot must have `alive == false` (alive slot cannot be on free list);
     - target slot generation must be `>= 2` (a freed slot's generation was incremented at least once; fresh generation-1 slot can never legitimately be on the free list).
     - Mark `in_free[idx] = true`. Preserve exact `snap.free_list` order (do NOT sort/dedupe).
  5. For every slot index: a dead slot (`alive == false`) that is NOT in `free_list` must have `generation == u32::MAX` (only retired slots may be dead outside free list); any dead slot with `generation < u32::MAX` must appear in `free_list`. (Dead `generation == u32::MAX` may be either retired without free-list membership OR present in free-list as the last-reuse generation from `MAX-1 -> MAX`; both are valid.)
  6. Construct `EntityArena` with `slots` exactly copied (`generation`, `alive`) and `free_list: snap.free_list.clone()` preserving order. Do not recompute/renumber generations.
- All state is covered by `to_snapshot`/`from_snapshot` and `write_canonical`.

## 2. `crates/lc-sim/src/clock.rs` (exact public API)

```rust
use lc_math::Fixed;

pub const LOGIC_TICKS_PER_SECOND: u32 = 30;
/// 1/30 second in Q16.16 (`Fixed::from_ratio(1, 30)` = raw 2185, half-away-from-zero).
pub const TICK_DURATION_RAW: i32 = 2_185;
pub const TICK_DURATION: Fixed = Fixed::from_raw(TICK_DURATION_RAW);
```
- `world.rs` previously defined `pub const LOGIC_TICKS_PER_SECOND: u32 = 30;` — delete that definition from `world.rs` and let `lib.rs` re-export `clock::LOGIC_TICKS_PER_SECOND` so `lc_sim::LOGIC_TICKS_PER_SECOND` remains identical for existing callers.

### `SimPhase` (PLAN §7.2 12-phase tick schedule)
```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum SimPhase {
    CommandDrain = 1,
    StrategicAi = 2,
    PlayerTimers = 3,
    Production = 4,
    UnitAi = 5,
    Movement = 6,
    PartitionContacts = 7,
    Combat = 8,
    DeathCleanup = 9,
    XpRanks = 10,
    Shroud = 11,
    VictoryBookkeeping = 12,
}
```
- `pub const ALL: [SimPhase; 12]` in that exact variant order.
- `pub const fn number(self) -> u8 { self as u8 }` (returns `1..=12`; `CommandDrain.number() == 1`, `VictoryBookkeeping.number() == 12`).
- `pub const fn as_str(self) -> &'static str` exact lowercase snake strings, one per variant in order:
  `"command_drain"`, `"strategic_ai"`, `"player_timers"`, `"production"`, `"unit_ai"`, `"movement"`, `"partition_contacts"`, `"combat"`, `"death_cleanup"`, `"xp_ranks"`, `"shroud"`, `"victory_bookkeeping"`.

### Time conversion
```rust
/// Exact ceil(ms * 30 / 1000) using u128 intermediates; never panics or wraps.
pub fn ms_to_ticks_ceil(ms: u64) -> u64 {
    let scaled = u128::from(ms) * u128::from(LOGIC_TICKS_PER_SECOND);
    let ticks = scaled.div_ceil(1_000_u128);
    u64::try_from(ticks).unwrap_or(u64::MAX)
}
```
- Semantics: `ms == 0 -> 0`; `ms = 1..=33 -> 1`; `34 -> 2`; `1000 -> 30`; `2000 -> 60`. For `ms = u64::MAX`, exact expected value is `((u64::MAX as u128) * 30 + 999) / 1000` which fits in `u64` (≈ 5.53e17).

## 3. `crates/lc-sim/src/world.rs` edits (exact API/behavior)

Imports: `use crate::clock::LOGIC_TICKS_PER_SECOND;` is not required unless used; `use crate::entity::{EntityArena, EntityArenaSnapshot, EntityId};`.

- `pub const SNAPSHOT_FORMAT_VERSION: u32 = 2;` (was `1`; incompatible layout gained `entities`).
- `World` gains private field `entities: EntityArena`, initialized to `EntityArena::new()` in `World::new`. All existing fields/behavior unchanged.
- `WorldSnapshot` gains public field `pub entities: EntityArenaSnapshot` (append at end of struct fields; no serde attrs changes required beyond existing derive). Keep existing fields/types/order intact.
- `World::to_snapshot(&self) -> WorldSnapshot`: populate `format_version: SNAPSHOT_FORMAT_VERSION` (2), `entities: self.entities.to_snapshot()`, all other fields unchanged.
- `World::from_snapshot(snap: &WorldSnapshot) -> Result<Self, SnapshotError>`:
  - existing checks unchanged (`format_version == SNAPSHOT_FORMAT_VERSION`, non-zero RNG state, `treasuries.len() <= 64`, `pending_commands.len() <= MAX_PENDING_COMMANDS`);
  - add entity arena validation: `let entities = EntityArena::from_snapshot(&snap.entities).map_err(|_| SnapshotError("invalid entity arena snapshot"))?;` and store it.
- `World::hash_state(&self) -> u64`: canonical write order becomes:
  1. **`self.entities.write_canonical(&mut w);` FIRST (new prefix, before tick)**,
  2. existing order unchanged: `write_u64(tick)`, `write_u64(seed)`, 4×`write_u64(rng state)`, `write_u32(treasuries.len)`, each `write_u32(credits)`, `write_u32(command_queue.len)`, tagged commands (existing tags `1`/`2` exactly as before), `write_u64(applied_commands)`, `write_u64(rejected_commands)`, then `xxhash64(0x4C43_2026_0001_0001, w.as_slice())`.
  - This keeps every existing `SIM_INVARIANTS.tsv` description (`rejected_commands` remains the last `write_u64`) true while making arena state part of the world hash.
- `World::step_tick` behavior unchanged: drain FIFO commands, draw one `LogicRng::next_u64`, `tick = tick.wrapping_add(1)`. Entity arena is not mutated by ticks in this increment; entities persist unchanged across ticks.
- New read-only queries on `World` (all `&self`):
  - `pub fn entity_is_alive(&self, id: EntityId) -> bool` → `self.entities.is_alive(id)`
  - `pub fn alive_entity_count(&self) -> usize` → `self.entities.live_count()`
  - `pub fn live_entities(&self) -> impl Iterator<Item = EntityId> + '_` → `self.entities.iter_alive()`
- Do NOT add public `World::spawn_entity`/`despawn_entity` mutators in this increment (façade rule). Internal/world unit tests can access the private `world.entities` field directly (child test module); integration tests create populated worlds through `WorldSnapshot { entities: ..., ..base }` + `World::from_snapshot` (validates roundtrip continuation exactly as real saves will). `World::new` produces an empty arena snapshot (`slots: []`, `free_list: []`, `format_version: 1`).

## 4. `SIM_INVARIANTS.tsv` rows to append

Append exactly these 4 rows after the last existing row (`SI-C3-09`), all with 11 tab-separated columns, `in_save_snapshot = Y`, `in_state_hash = Y`, `status = landed-phase2`, LF endings and final newline. Never modify existing rows. Column schema: `field_id | struct_name | field_name | owner | mutated_in_tick_phase | ordering_rule | in_save_snapshot | in_state_hash | snapshot_or_hash_impl | test_ids | status`.

- `SI-P2A-01` | `EntityArena` | `slots[i].generation` | `EntityArena` | `alloc/free entity lifecycle (world setup and future spawn/death phases 1/9); snapshot restore` | `Vec indexed by dense slot 0..slots.len(); u32 >= 1; fresh slot starts at 1, incremented by 1 on free when < u32::MAX, retired without reuse at u32::MAX; canonical stream writes slot count then per slot in ascending index (u32 generation LE + u8 alive)` | `Y` | `Y` | `EntityArena::to_snapshot/from_snapshot and EntityArena::write_canonical via World::hash_state (arena written first before tick)` | `p2a_entity_arena_alloc_free_lifo_and_stale_handles,p2a_entity_generation_retires_at_u32_max_without_reuse,p2a_arena_snapshot_roundtrip_preserves_future_allocations,p2a_world_hash_and_snapshot_cover_entity_arena` | `landed-phase2`
- `SI-P2A-02` | `EntityArena` | `slots[i].alive` | `EntityArena` | `alloc/free entity lifecycle (world setup and future spawn/death phases 1/9); snapshot restore` | `bool parallel to dense slot Vec; u8 0/1 in canonical stream immediately after each slot generation; alive slots never appear in free_list` | `Y` | `Y` | `EntityArena::to_snapshot/from_snapshot and EntityArena::write_canonical via World::hash_state (arena written first before tick)` | `p2a_entity_arena_alloc_free_lifo_and_stale_handles,p2a_world_hash_and_snapshot_cover_entity_arena,p2a_arena_snapshot_validation_rejects_corruption` | `landed-phase2`
- `SI-P2A-03` | `EntityArena` | `free_list` | `EntityArena` | `free pushes reusable slot index LIFO; alloc pops validated top; snapshot restore` | `Vec<u32> stack in exact push order (top = end, bottom-to-top serialized and hashed after slots); no duplicates; only dead slots with generation >= 2` | `Y` | `Y` | `EntityArena::to_snapshot/from_snapshot and EntityArena::write_canonical via World::hash_state (arena written first before tick)` | `p2a_entity_arena_alloc_free_lifo_and_stale_handles,p2a_arena_snapshot_roundtrip_preserves_future_allocations,p2a_world_hash_and_snapshot_cover_entity_arena` | `landed-phase2`
- `SI-P2A-04` | `World` | `entities` | `World` | `arena mutation via EntityArena lifecycle (world setup and future spawn/death phases 1/9); snapshot restore` | `WorldSnapshot.entities = EntityArenaSnapshot; World::hash_state writes EntityArena::write_canonical first before tick/seed/rng/treasuries/commands/counters` | `Y` | `Y` | `World::to_snapshot/from_snapshot and World::hash_state (entities written first; SNAPSHOT_FORMAT_VERSION bumped to 2)` | `p2a_world_hash_and_snapshot_cover_entity_arena,p2a_world_snapshot_continuation_matches_uninterrupted_ticks` | `landed-phase2`

## 5. Required tests (exact names — `SIM_INVARIANTS.tsv` `test_ids` reference these)

All integration tests in `crates/lc-sim/tests/p2a_entity_arena_clock.rs`. No `std::fs`; no external dependencies beyond `lc_math::Fixed`, `lc_sim::*`, `serde_json` (dev-dep). Tests may return `Result<(), String>` or use `match` to avoid `.unwrap()`/`.expect()`. Every negative mutation test must assert the mutated value differs from the original before asserting the error (no no-op mutation tests).

1. `p2a_entity_arena_alloc_free_lifo_and_stale_handles`:
   - New arena: `slot_count()==0`, `live_count()==0`, `is_empty()`, `iter_alive().count()==0`.
   - Alloc 3 → exact ids `(0,1)`, `(1,1)`, `(2,1)`; `live_count()==3`, `slot_count()==3`; `iter_alive()` yields exact ascending order `[(0,1),(1,1),(2,1)]`; `EntityId::new(0,2)` and `EntityId::new(3,1)` `is_alive == false`.
   - `free(id0)==true`, second `free(id0)==false`, `is_alive(id0)==false`, `live_count()==2`, `slot_count()==3`.
   - `free(id1)==true`; then alloc returns `(1,2)` (LIFO top), next alloc returns `(0,2)`, next alloc returns fresh `(3,1)` with `slot_count()==4`; verify old ids `(1,1)`/`(0,1)`/`(1,2)`? note `(1,2)` is alive after first realloc; keep a stale copy after freeing it later.
   - Free `(2,1)` then free `(1,2)`; alloc returns `(1,3)` (LIFO, generation continues), then alloc returns `(2,2)`; `is_alive((1,2))==false`, `is_alive((1,1))==false`, `free(EntityId::new(9_999,1))==false`, `free(EntityId::new(0,0))==false`, `free((2,1))==false` (stale generation after reuse).
2. `p2a_entity_generation_retires_at_u32_max_without_reuse`:
   - Restore arena from valid snapshot with one slot `{ generation: u32::MAX - 1, alive: true }`, free list empty.
   - `free(EntityId::new(0, u32::MAX-1)) == true`; arena snapshot shows slot0 dead generation `u32::MAX` and `free_list == [0]`.
   - `alloc()` returns `EntityId::new(0, u32::MAX)`; snapshot slot0 alive gen MAX, free_list empty.
   - `free(that) == true`; snapshot slot0 dead gen MAX, `free_list.is_empty()` (retired, not pushed). `alloc()` then returns fresh `EntityId::new(1, 1)` (slot0 never reused; `slot_count()==2`). `is_alive((0, MAX)) == false`; `free((0, MAX)) == false`.
   - Non-tautological counter-test: restore snapshot with slot0 dead gen MAX and `free_list == [0]` → valid, `alloc()` returns `(0, MAX)` alive.
3. `p2a_arena_snapshot_roundtrip_preserves_future_allocations`:
   - Run alloc/free script on arena A (mix to get several live slots, dead reusable slots, multiple generations); `snap = A.to_snapshot()`; assert every `EntitySlotSnapshot` matches `EntityArena` getters indirectly via a fresh `EntityArena::from_snapshot(&snap) == A`; `serde_json` serialize/deserialize `EntityArenaSnapshot` roundtrip equals `snap`; restore arena B from deserialized snapshot.
   - Run identical deterministic mixed alloc/free script (>= 50 steps with branching on step index, including frees of previously recorded live ids and stale frees) on both A and B: at every step assert both return equal `Result`/`bool`, equal snapshots, equal `write_canonical` bytes, equal `live_count`, equal `slot_count`, and equal `iter_alive` vector. This proves free-list order/generation persistence across save/load.
4. `p2a_arena_snapshot_validation_rejects_corruption`:
   - Start from a valid arena snapshot with 2 slots (slot0 alive gen1, slot1 dead gen2, `free_list == [1]`).
   - Assert all corruptions return `Err(ArenaError::InvalidSnapshot)` (guard each mutation asserts != original):
     - `format_version += 1`;
     - slot generation `0` (alive variant and dead variant);
     - `free_list` out-of-range index (`slots.len()`);
     - `free_list` duplicate entry (`[1,1]` with two dead valid slots or `[1,1]`);
     - `free_list` referencing alive slot0;
     - `free_list` referencing dead slot1 whose generation is 1 (change slot1 gen to 1 but keep free_list [1]);
     - dead slot with generation 2 and `free_list` empty (dead non-retired slot missing from free list);
     - `slots.len() == MAX_ENTITY_SLOTS + 1` (construct `vec![EntitySlotSnapshot { generation: 1, alive: true }; MAX_ENTITY_SLOTS + 1]`, free_list empty) rejected without panic;
     - `free_list` non-empty with empty slots (`slots: []`, `free_list: [0]`).
   - Counter-tests that MUST succeed (include the exact inclusive cap): the valid base snapshot; dead gen `u32::MAX` with `free_list` empty (retired); dead gen `u32::MAX` with `free_list == [idx]` (last reuse); alive gen `u32::MAX`; zero-slot empty arena snapshot; and a snapshot at **exactly** `MAX_ENTITY_SLOTS` slots both (a) built by allocating `MAX_ENTITY_SLOTS` entities from `EntityArena::new()` with `EntityArena::from_snapshot(&arena.to_snapshot()) == Ok(arena)` and (b) an all-retired snapshot `vec![EntitySlotSnapshot { generation: u32::MAX, alive: false }; MAX_ENTITY_SLOTS]` with `free_list` empty restoring successfully. (Guards against an off-by-one `>= MAX_ENTITY_SLOTS` rejection.)
   - Also assert a JSON object with an extra unknown field and `format_version == ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION + 1` deserializes into `EntityArenaSnapshot` (versioned DTO has no `deny_unknown_fields`) and is then rejected by `from_snapshot` with `InvalidSnapshot`.
5. `p2a_world_hash_and_snapshot_cover_entity_arena`:
   - `World::new(7, 4, 1_000)`: `alive_entity_count()==0`, `live_entities().count()==0`; snapshot format version equals `SNAPSHOT_FORMAT_VERSION == 2`; snapshot `entities` equals `EntityArena::new().to_snapshot()`.
   - Build arena via alloc/free (include at least one live and >=2 dead reusable slots so free-list order is meaningful). Replace `world.to_snapshot().entities = arena.to_snapshot()`; `World::from_snapshot` succeeds; assert `world.alive_entity_count() == arena.live_count()`, `world.live_entities().collect::<Vec<_>>() == arena.iter_alive().collect::<Vec<_>>()`, `world.entity_is_alive(id)` matches for live and stale ids, and `world.to_snapshot().entities == arena.to_snapshot()`.
   - Assert world hash differs from empty-arena world hash; assert hash changes for valid snapshot variants with: different alive flag on a slot (toggle validly), different generation on an alive slot, different number of slots (append fresh alive slot), and **same slots but reversed free-list order** (two dead reusable slots `free_list [0,1]` vs `[1,0]`) — both valid snapshots, hashes must differ.
   - Assert `WorldSnapshot` rejected when `format_version == 1` (old version) and when `entities` is invalid (e.g. duplicate free-list entry) → `Err(SnapshotError)`.
6. `p2a_world_snapshot_continuation_matches_uninterrupted_ticks`:
   - Create populated world from a valid world snapshot with arena (mix live/dead/reusable), serialize `WorldSnapshot` through `serde_json` string roundtrip, restore world B; assert hashes equal immediately and snapshots equal.
   - Step both worlds 300 ticks with identical scripted `SimCommand` enqueueing each tick (e.g. GrantCredits every 7 ticks, SpendCredits every 11, invalid player every 97, some ticks idle) and assert `hash_state()` equal after every tick and `to_snapshot().entities` unchanged (arena persists unchanged across ticks).
   - Tick wrap test: take a valid snapshot with `tick = u64::MAX`, restore, `step_tick()`, assert `tick() == 0`; twin does same; compare hashes; also ensure `world.tick() == u64::MAX` before step.
   - Negative World snapshot: valid base with invalid `entities.format_version` rejected.
7. `p2a_clock_constants_phases_and_ms_conversion`:
   - Assert `LOGIC_TICKS_PER_SECOND == 30`, `TICK_DURATION_RAW == 2_185`, `TICK_DURATION.to_raw() == 2_185`, and `Fixed::from_ratio(1, 30).map(|v| v.to_raw()) == Some(2_185)`.
   - Assert `SimPhase::ALL.len() == 12`; for each `(idx, phase)` assert `usize::from(phase.number()) == idx + 1` (no `usize == u8` type mismatch), `phase.as_str()` equals exact expected string list; assert all 12 strings distinct and non-empty; assert `SimPhase::CommandDrain.number() == 1`, `SimPhase::VictoryBookkeeping.number() == 12`, and `SimPhase::ALL` ordered strictly ascending by `number()`/Ord.
   - Assert exact `ms_to_ticks_ceil` table: `0→0`, `1→1`, `33→1`, `34→2`, `1000→30`, `1500→45`, `2001→61`, `2999→90`, `3000→90`, `3001→91`, `1_000_000→30_000`, `u64::MAX→expected_max` where `let expected_max = u64::try_from((u128::from(u64::MAX) * 30 + 999) / 1000).map_err(|_| "...".to_string())?;` (checked conversion, no `as` cast); assert monotonic non-decreasing and at least 5 distinct output values (non-degeneracy).

### Unit tests (inside `#[cfg(test)] mod tests` in new files)
- `entity.rs`: `entity_id_orders_by_slot_then_generation_and_displays`, `arena_alloc_free_roundtrip_snapshot_and_canonical_bytes` (assert exact `write_canonical` byte layout against manually assembled little-endian bytes for a known state, e.g. slots `[(1,true),(2,false)]`, free_list `[1]` → `[2,0,0,0, 1,0,0,0,1, 2,0,0,0,0, 1,0,0,0, 1,0,0,0]`), `arena_capacity_enforced_at_max_entity_slots` (loop `MAX_ENTITY_SLOTS` allocs succeed; assert `from_snapshot(&arena.to_snapshot()) == Ok(arena)` at the exact inclusive cap; next alloc returns `Err(ArenaError::CapacityExceeded)`; free one id then alloc succeeds reusing that slot with incremented generation), `arena_alloc_rejects_corrupt_free_list_without_mutating` (inside the module construct `EntityArena { slots: vec![EntitySlot { generation: 1, alive: false }], free_list: vec![0] }` via private fields; assert `alloc()` returns `Err(ArenaError::InvalidSnapshot)` and the arena equals its pre-call snapshot/state — also test a corrupt alive slot on free list and out-of-range index).
- `clock.rs`: `ms_to_ticks_ceil_exact_values_and_u64_max`, `sim_phase_schedule_is_contiguous_and_named`.

## 6. Machine gate expectations

- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (all existing 78 tests + new tests pass, 0 ignored/0 failed), `scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json` OK.
- Existing `crates/lc-sim/src/world.rs` inline tests still pass unmodified (they use `..base` struct update so the added `WorldSnapshot.entities` field compiles), `lc-soak` tests and Godot E2E/Phase 1 gate remain green (hash values change but only relative/roundtrip properties are asserted externally).
- `python -m unittest tools.asset_gen.tests.godot_port.test_spec_freeze` passes (new SIM_INVARIANTS rows have valid 11 columns, `test_ids` resolve to real `fn` names in `crates/**/*.rs`).
