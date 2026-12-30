# Spec Card `INC-P2-P` — Shroud-Filtered AI Targeting (`BrainColumns`, Navigation, and `advance_auto_fire` Visibility Gating)

- **id:** `INC-P2-P`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat)
- **title:** Shroud-filtered AI targeting in `BrainColumns`, navigation requests, and Phase-8 automatic weapon firing
- **depends_on:** `INC-P2-K` (`BrainColumns`, `BrainState`, `acquire_nearest_enemy`, `target_kind`), `INC-P2-L` (`NavContext`, `AutoFireContext`, `desired_brain_destination`, `sync_brain_path_requests`, `apply_brain_path_results`, `advance_auto_fire`), `INC-P2-N` (`ShroudGrid`, `ShroudStatus`, `shroud_cell_of`, `SNAPSHOT_FORMAT_VERSION == 12`), `INC-P2-O` (`World::from_map`, map-derived `ShroudGrid`), `INC-P2-H` (`WeaponColumns`, `WeaponKind`), `INC-P2-J` (`TurretColumns`)
- **non-goals:** **no** changes to `SNAPSHOT_FORMAT_VERSION` (`12`), `WorldSnapshot`, `to_snapshot`, `from_snapshot`, `hash_state`, canonical bytes/lengths, or `step_tick` phase order; **no** new `World` snapshot fields; **no** terrain line-of-sight / occlusion ray-casts (only the shroud `Clear` cell status); **no** structure "fog ghost" memory; **no** UI target legality, selection filters, or view-layer changes; **no** diplomacy/ally relationship matrix (visibility gating still uses hostile = different owner); **no** changes to `ShroudGrid::advance_shroud`, vision radii, or visibility propagation; **no** edits to existing `p2a..p2o` or `c3_damage_golden` integration tests; **no** Tank steering slowdown or camera rig work.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-sim/src/shroud.rs` (**EDIT** — add `ShroudGrid::is_position_visible_for_targeting(&self, player: u32, position: FixedVec2) -> bool` only + 1 new unit test; existing functions, snapshot DTOs, canonical bytes, and existing tests unchanged).
2. `crates/lc-sim/src/brain.rs` (**EDIT** — add public `BrainContext<'a>`; add `shroud: &ShroudGrid` parameter to `acquire_nearest_enemy`; change `BrainColumns::advance_all` to accept `&BrainContext<'_>` instead of separate `arena`/`components`/`partition`/`weapons` arguments; add visibility gating and shroud owner preflight; add 3 new unit tests; update existing unit-test call sites only with `&ShroudGrid::empty()` / `BrainContext { ..., shroud: &ShroudGrid::empty() }` and no assertion changes; `BrainState`/`BrainOrder`/snapshot DTOs/canonical bytes unchanged).
3. `crates/lc-sim/src/execution.rs` (**EDIT** — add `pub shroud: &'a ShroudGrid` field to `NavContext` and `AutoFireContext`; add visibility gating in `desired_brain_destination`'s `chase_target` and in `advance_auto_fire`'s per-target gate; add non-empty-shroud owner-bound preflight in `preflight_nav` and `advance_auto_fire`; add 2 new unit tests; update existing unit-test `NavContext`/`AutoFireContext` literals only with `shroud: &ShroudGrid::empty()` and no assertion changes).
4. `crates/lc-sim/src/world.rs` (**EDIT** — pass `&self.shroud` into the Phase-5 `BrainContext`, both `NavContext` values, and `AutoFireContext`; no other changes).
5. `crates/lc-sim/src/lib.rs` (**EDIT** — add `BrainContext` to the `pub use brain::{...}` re-export list).
6. `crates/lc-sim/tests/p2p_shroud_targeting.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; 4 integration tests using `ShroudGrid` / `WorldSnapshot` APIs; zero `std::fs`).
7. `docs/godot-port/SIM_INVARIANTS.tsv` (**EDIT** — update only `mutated_in_tick_phase` and `test_ids` cells of existing rows `SI-P2B-07`, `SI-P2H-04`, `SI-P2I-03`, `SI-P2K-02`, `SI-P2K-03`, `SI-P2K-04`, `SI-P2N-02`, `SI-P2N-06`; NO new rows; preserve header, row order, 11 tab-separated columns, pure LF, trailing newline, and all existing `test_ids`).

## NEVER-EDIT / locked files

- `LICENSE.md`, `docs/godot-port/LOCKED_ORACLES.json`, `docs/godot-port/oracles/**`, `docs/godot-port/scenarios/**`, `docs/godot-port/BEHAVIOR_PARITY.tsv`, `docs/godot-port/spec/**` (except this already-committed card).
- `Cargo.toml`, `Cargo.lock`, `crates/lc-data/**`, `crates/lc-math/**`, `crates/lc-net/**`, `crates/lc-gdext/**`, `crates/lc-soak/**`.
- `crates/lc-sim/src/{clock,combat,components,death,entity,locomotor,map_load,motion,partition,path_grid,path_ops,pathfinder,physics,projectile,turret,weapon}.rs`.
- All existing `crates/lc-sim/tests/p2a..p2o*.rs` and `crates/lc-sim/tests/c3_damage_golden.rs`.
- `tools/**`, `scripts/**`, `godot/**`.

## Hard rules (machine gates enforce)

- **Subagents MUST NOT run `cargo`, `rustc`, `rustfmt`, `clippy`, `godot`, or `git`.** Orchestrator runs all builds, tests, formatting, and commits serially (Rule 2).
- Non-test code in `lc-sim`: zero floats (`f32`/`f64` tokens or float literals), zero `HashMap`/`HashSet`, zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`/`Instant`/`SystemTime`, zero `std::fs` (also forbidden in tests by Clippy `disallowed_methods`), zero `.unwrap()`/`.expect(`. Use `Result`/`Option` + `match`/`if let`/`?` (Rules 9–12).
- Avoid narrowing/raw `as` casts: use `i64::from`, `i128::from`, `u128::from`, `u32::try_from`, `usize::try_from` with typed errors/fallbacks. Clippy `-D warnings` must pass on all targets (watch `too_many_arguments` — hence `BrainContext`; `needless_borrow`; `redundant_closure`; `unused_imports`; `type_complexity`).
- Debug vs release equivalence: no overflow-prone arithmetic; no side effects in `debug_assert!`.
- SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` at top of every new Rust file. Pure LF line endings, no trailing whitespace, `cargo fmt --all -- --check` clean. No `todo!()`/`unimplemented!()`/dummy success/paragraph excuse comments (Rules 6, 7, 28).
- Tests must not be tautological: assert exact raw fixture integers (never computed by calling production helpers); negative tests verify a valid counter-case succeeds; mutation-free preflight tests compare complete before/after snapshots and canonical bytes; tests return `Result<(), String>` and use `map_err(|e| e.to_string())?`; no `std::fs`, no floats, no `.unwrap()`/`.expect(` in new tests. Do not weaken or delete any existing assertion.
- Visibility gating contract (explicit): gating is **active exactly when `!shroud.is_empty()`**; an empty `ShroudGrid` (`World::new` headless/legacy worlds and pre-map tests) means no shroud system is configured and is treated as "all positions visible" (`is_position_visible_for_targeting` returns `true`). Every non-empty grid is fail-closed: only `ShroudStatus::Clear` cells are visible; `Fogged`, `Shrouded`, out-of-grid positions, and invalid player indices are not visible.

## Clean-room / spec references

- `PLAN.md` §7.2 (phase 5 unit AI + turrets; phase 8 weapon slots "anti-ground / anti-air filters, target visibility in player's shroud"), §9.1 ("view layer hides enemy mobile units when their position is not in `Clear` shroud ... Target lines/cursors never target non-visible enemies (sim also enforces visibility legality so cheating via UI is impossible)").
- `PLAN.md` §7.2 phase 11 runs after phases 1–9: Phase-5 brains/nav and Phase-8 auto fire read the shroud status computed by the previous tick's Phase-11 `advance_shroud` (newly revealed cells become targetable on the next tick). This ordering is deterministic and unchanged.
- `crates/lc-sim/src/shroud.rs`: `ShroudStatus::{Shrouded, Fogged, Clear}`, `ShroudGrid::is_position_clear(player, position)` = `cell_status(player, shroud_cell_of(position)) == Clear`; `ShroudGrid::empty()` sentinel; `ShroudGrid::player_count()`.
- `crates/lc-sim/src/brain.rs`: `BrainColumns::advance_all`, `acquire_nearest_enemy`, `valid_hostile` closure, `BrainOrder::{Idle, MoveTo, AttackMove, AttackTarget, Guard}`.
- `crates/lc-sim/src/execution.rs`: `NavContext`, `AutoFireContext`, `desired_brain_destination` (`chase_target`), `preflight_nav`, `sync_brain_path_requests`, `apply_brain_path_results`, `advance_auto_fire`.
- `crates/lc-sim/src/world.rs`: `World::step_tick` Phase-5 order (`brains.advance_all` -> `sync_brain_path_requests` -> `pathfinder.process_tick` -> `apply_brain_path_results` -> `turrets.advance_all`), Phase-8 order (`weapons.tick_all_cooldowns` -> `projectiles.advance_all` -> `advance_auto_fire`), Phase-11 `advance_shroud`.
- `REVIEW_RULES.md`: Rules 1, 2, 3, 5, 6, 7, 8, 9, 10, 12, 13, 14, 17, 18, 28, 29, 32, 40.

---

## 1. `crates/lc-sim/src/shroud.rs` — visibility helper

Add to `impl ShroudGrid` (public, `&self`):

```rust
/// Returns true when `position` is visible for targeting by `player` (a `Clear`
/// shroud cell), or when this grid is empty (no shroud configured).
pub fn is_position_visible_for_targeting(&self, player: u32, position: FixedVec2) -> bool {
    self.is_empty() || self.is_position_clear(player, position)
}
```

- Empty grid (`self.is_empty() == true`) => always `true`, for any `player`/`position` (gating inactive).
- Non-empty grid => delegates to `is_position_clear` (`status_at_world == Clear`); `Fogged`/`Shrouded`, out-of-grid cells, and `player >= player_count` return `false` (existing `cell_status`/`cell_index` bounds behavior).
- Do **not** modify `advance_shroud`, `ShroudGrid::to_snapshot`/`from_snapshot`/`write_canonical`, or any snapshot DTO.

---

## 2. `crates/lc-sim/src/brain.rs` — `BrainContext`, visibility-filtered acquisition/retention, and `advance_all`

### New public context type

```rust
#[derive(Copy, Clone, Debug)]
pub struct BrainContext<'a> {
    pub arena: &'a EntityArena,
    pub components: &'a EntityColumns,
    pub partition: &'a PartitionGrid,
    pub weapons: &'a WeaponColumns,
    pub shroud: &'a ShroudGrid,
}
```

Add `use crate::shroud::ShroudGrid;`. Export `BrainContext` via `lib.rs`.

### `acquire_nearest_enemy` signature & semantics

Change signature to (6 parameters total, within Clippy limit):

```rust
pub fn acquire_nearest_enemy<F>(
    query: &TargetQuery,
    arena: &EntityArena,
    components: &EntityColumns,
    partition: &PartitionGrid,
    shroud: &ShroudGrid,
    mut target_kind: F,
) -> Result<Option<EntityId>, BrainError>
where
    F: FnMut(EntityId) -> UnitKindClass,
```

- Keep existing preflight order: components/partition sync (`Desynchronized`) -> negative search radius (`InvalidConfig`) -> attacker alive (`InvalidEntity`) -> attacker owner lookup (`Desynchronized`). Then add: if `!shroud.is_empty() && attacker_owner >= shroud.player_count()` return `Err(BrainError::Desynchronized)` (check before `query_cells`/any mutation; function is read-only).
- Per candidate, after skipping `cand == query.attacker`, checking `cand` alive and components present (`Desynchronized`), and reading `cand_owner`: if `!shroud.is_empty() && cand_owner >= shroud.player_count()` return `Err(BrainError::Desynchronized)` (fail-closed candidate owner-plane parity with `BrainColumns::advance_all`, `preflight_nav`, and `advance_auto_fire`); then skip if `cand_owner == attacker_owner` or `cand_health.is_effectively_dead()`, then **skip** if `!shroud.is_position_visible_for_targeting(attacker_owner, cand_transform.position())` (checked before the weapon domain filter and before distance/radius/tie-break). Visibility uses the candidate's current world position mapped to a shroud cell in the **attacker owner's** plane. Returned target selection, `u128` distance math, and deterministic `(d_sq, EntityId)` tie-break are otherwise unchanged.
- Update all existing unit-test call sites in `brain.rs` to pass `&ShroudGrid::empty()` in the `shroud` position (empty-shroud behavior is identical to the pre-change behavior, so no existing assertion changes).

### `BrainColumns::advance_all` signature & semantics

Change to:

```rust
pub fn advance_all<F>(
    &mut self,
    ctx: &BrainContext<'_>,
    turrets: &mut TurretColumns,
    mut target_kind: F,
) -> Result<u32, BrainError>
where
    F: FnMut(EntityId) -> UnitKindClass,
```

Replace uses of the old parameters with `ctx.arena`, `ctx.components`, `ctx.partition`, `ctx.weapons`, `ctx.shroud` (all existing behavior otherwise preserved):

1. **Atomic mutation-free preflight (extended):**
   - Existing checks unchanged: `self.slots.len() == ctx.arena.slot_count()`, `ctx.components.slot_count() == ctx.arena.slot_count()`, `ctx.partition.len() == ctx.arena.live_count()`, `ctx.weapons.slot_count() <= ctx.arena.slot_count()`, `turrets.slot_count() <= ctx.arena.slot_count()`.
   - For every alive `id` in `ctx.arena.iter_alive()`: `components.transform`, `components.owner`, `components.health` must be `Some`; `partition.cell_of(id) == Some(partition_cell_of(transform.position()))`; AND when `!ctx.shroud.is_empty()` require `owner < ctx.shroud.player_count()`. Any failure returns `Err(BrainError::Desynchronized)` with **zero** mutation to `self` or `turrets`.
2. **Hostile validity closure (`valid_hostile`)** — used for both acquired-target retention and explicit `AttackTarget` validity — now requires target visibility:
   - Existing rejections in order: `tid == id || !arena.is_alive(tid)`; `owner` absent or `== self_owner`; `health` absent or `is_effectively_dead`; `transform` absent => `None`.
   - **New:** if `!ctx.shroud.is_position_visible_for_targeting(self_owner, t_transform.position())` (equivalently `is_position_clear` when non-empty) return `None`, checked **before** the weapon-domain `can_target_domain` check.
   - Then existing active-weapon domain check; return `Some(t_transform.position())`.
3. **Behavior consequences (exact):**
   - `BrainOrder::AttackTarget(tid)`: if `tid` is not visible to `self_owner` (e.g. its cell is `Fogged`/`Shrouded`/out-of-grid, or target moved under fog), `valid_hostile` returns `None` and the order transitions to `BrainOrder::Idle` (Rule 8 explicit transition; same as dead/friendly/domain mismatch). No half-updated target left behind.
   - `BrainOrder::Idle` / `AttackMove` / `Guard`: an existing `acquired_target` that is no longer visible (or leaves vision/guard range, dies, becomes friendly, loses domain, or active weapon absent) is cleared to `None`; with no target and `auto_acquire && active weapon`, acquisition calls `acquire_nearest_enemy(&query, ctx.arena, ctx.components, ctx.partition, ctx.shroud, &mut target_kind)` so invisible candidates are skipped. `Guard` continues to search around the anchor (`guard_range`), `Idle`/`AttackMove` around `self_pos` (`vision_range`).
   - Turret sync behavior unchanged: attached brains set `TurretTarget::Entity(tid)` when `effective_target()` is `Some(tid)` (preserving existing target when unchanged), and clear the target when `effective_target()` becomes `None`; an invisible target therefore also clears the turret target in the same Phase-5 step.
   - Processed count / dead-owner freeze / stale-owner inert behavior unchanged (dead owners and stale/mismatched-owner entries untouched and uncounted).
- Update existing unit-test call sites in `brain.rs` to build `BrainContext { arena, components, partition, weapons, shroud: &ShroudGrid::empty() }` and call `advance_all(&ctx, &mut turrets, ...)`; do not change existing assertions.

---

## 3. `crates/lc-sim/src/execution.rs` — navigation & Phase-8 auto-fire visibility gating

Add `use crate::shroud::ShroudGrid;`.

### Context structs

- `NavContext<'a>`: add `pub shroud: &'a ShroudGrid`.
- `AutoFireContext<'a>`: add `pub shroud: &'a ShroudGrid` (struct keeps `Copy, Clone` only — `CombatContext` lacks `Debug`).

### `preflight_nav`

Existing checks unchanged (`components.slot_count`, `brains.slot_count`, `motions.slot_count`, `weapons.slot_count`, per-alive transform/owner/health present, `pathfinder.is_grid_compatible`). In the alive-entity loop capture `owner` and add: if `!ctx.shroud.is_empty() && owner >= ctx.shroud.player_count()` return `Err(ExecutionError::Desynchronized)` (mutation-free direction check; called at start of `sync_brain_path_requests` and `apply_brain_path_results`).

### `desired_brain_destination` (`chase_target` closure)

- Existing target validation order remains: `tid == id || !alive` -> `None`; missing/non-hostile owner -> `None`; missing/dead health -> `None`; target transform lookup (`?`).
- **New:** after obtaining `target_t`, if `!ctx.shroud.is_position_visible_for_targeting(self_owner, target_t.position())` return `None` (checked before weapon profile lookup, domain check, and weapon max-range check).
- Consequences: while a chase/attack target is not visible to the unit owner, `desired_brain_destination` returns `None`:
  - `sync_brain_path_requests`: enters the existing `desired == None` branch, which calls only `clear_nav_if_any` (clears existing waypoints/pending request/result and increments `paths_cleared` when anything was present), then `continue`; it does **not** enqueue a path, set a direct route, or call `stop_if_unengaged_move` (keep the existing code's behavior unchanged).
  - `apply_brain_path_results`: drops stale results whose desired destination is `None` and clears waypoints (existing branch).
- `MoveTo`/`AttackMove` with no acquired target, `Idle`, and `Guard` without acquired target destination logic is unchanged (note `Guard` still moves back to anchor when no target).

### `advance_auto_fire`

- **Preflight (extended):** in the alive-entity preflight loop, keep existing component presence/partition-cell/target-meta/attacker-mods validation; capture owner and add: if `!ctx.shroud.is_empty() && owner >= ctx.shroud.player_count()` return `Err(ExecutionError::Desynchronized)` (check after the partition-cell check and before invoking `target_meta(id)`; zero mutation).
- **Per-target visibility gate:** in the per-entity firing loop, after existing attacker health/weapon/effective-target/owner/target-health/transforms/target-meta/`can_target_domain` checks and **before** `profile.is_position_in_range(...)` / turret gate / `fire_weapon_shot`:
  ```rust
  if !ctx.shroud.is_position_visible_for_targeting(attacker_owner, target_t.position()) {
      continue;
  }
  ```
  - An invisible target (any non-empty shroud cell not `Clear` for attacker owner's plane) produces **no** shot record, **no** projectile spawn, **no** damage, **no** ammo decrement and **no** cooldown set; `report.processed` still counts the live brained weapon-attached attacker, `report.shots` omits it, `shots_deferred_capacity` unchanged.
  - Turret alignment/target checks, min/max range checks, anti-domain checks, same-tick anti-overkill, capacity deferral, and hitscan/projectile routing are unchanged for visible targets.
- Update all existing unit-test `NavContext`/`AutoFireContext` literals in `execution.rs` to include `shroud: &ShroudGrid::empty()` (using a local `let empty_shroud = ShroudGrid::empty();` per test where needed); no existing assertions change.

---

## 4. `crates/lc-sim/src/world.rs` & `crates/lc-sim/src/lib.rs`

### `world.rs` (only Phase-5/Phase-8 context wiring; zero snapshot/hash/version/order changes)

- In Phase 5, replace the `self.brains.advance_all(...)` call with a `BrainContext` borrowing `&self.entities`, `&self.components`, `&self.partition`, `&self.weapons`, `&self.shroud` and `&mut self.turrets` (then `sync_brain_path_requests`, `pathfinder.process_tick`, `apply_brain_path_results`, `turrets.advance_all` order unchanged).
- Add `shroud: &self.shroud` to both `NavContext { ... }` constructions in Phase 5.
- Add `shroud: &self.shroud` to the Phase-8 `AutoFireContext { ... }` construction; keep Phase-8 order `weapons.tick_all_cooldowns` -> `projectiles.advance_all` -> `advance_auto_fire` unchanged.
- Do **not** alter `SNAPSHOT_FORMAT_VERSION` (`12`), `WorldSnapshot`, `to_snapshot`, `from_snapshot`, `hash_state`, canonical writer order, or the end-of-tick RNG draw.
- Determinism note for card readers: within tick `T`, both Phase-5 targeting and Phase-8 auto fire read the shroud status from the end of tick `T-1` (Phase 11 runs later in tick `T`), so newly revealed cells affect targeting from tick `T+1`, and existing tests using an empty shroud keep visibility gating inactive.

### `lib.rs`

Add `BrainContext` to the `pub use brain::{...}` list (no other re-export changes).

---

## 5. `docs/godot-port/SIM_INVARIANTS.tsv` edits

No new rows (no new mutable fields; visibility is a pure read of existing `ShroudGrid` state). Update only `mutated_in_tick_phase` and `test_ids` cells (append new test ids, keep all existing ids and 11 tab-separated columns):
- `SI-P2N-02` (`ShroudGrid.cells`): note `cells[].status` is read by Phase-5 `BrainColumns::advance_all`/`desired_brain_destination` and Phase-8 `advance_auto_fire` for targeting visibility (`Clear` only when non-empty; empty grid disables gating); append new `p2p_*`/unit test ids.
- `SI-P2N-06` (`World.vision + shroud`): note Phase 5/8 pass `&self.shroud` via `BrainContext`/`NavContext`/`AutoFireContext`; visibility gating uses previous tick's shroud status; no snapshot/canonical changes (`SNAPSHOT_FORMAT_VERSION == 12`); append new test ids.
- `SI-P2K-02` (`BrainColumns.slots[i].state.order`): note `AttackTarget` clears to `Idle` when target is not visible (shroud-filtered `valid_hostile`); append new test ids.
- `SI-P2K-03` (`BrainColumns.slots[i].state.acquired_target`): note acquired targets clear when not visible and acquisition skips non-visible candidates via `acquire_nearest_enemy(..., shroud, ...)`; append new test ids.
- `SI-P2K-04` (`World.brains`): note Phase-5 `self.brains.advance_all(&BrainContext { arena, components, partition, weapons, shroud: &self.shroud }, &mut self.turrets, ...)`; append new test ids.
- `SI-P2B-07`, `SI-P2H-04`, `SI-P2I-03`: note Phase-8 `advance_auto_fire` skips invisible targets via `AutoFireContext.shroud` without consuming ammo/cooldown/damage; keep exact existing snapshot/canonical notes; append new test ids.

---

## 6. Required Tests (10 new: `243 -> 253`)

All new tests use exact raw integer fixtures and no floats/`std::fs`/`.unwrap()`/`.expect(`. Where a test needs an explicit shroud status layout, build a `ShroudGrid` via `ShroudGrid::new` + `add_temp_reveal`+`advance_shroud`, or via `ShroudGrid::from_snapshot(&ShroudGridSnapshot { ... })` with `format_version: SHROUD_GRID_SNAPSHOT_FORMAT_VERSION`, plane-major `statuses` (length `width * height * players`, index `(player * height + y) * width + x`, 0=Shrouded,1=Fogged,2=Clear), `active_shroud_levels: vec![0; width * height * players]`, `ally_vision_masks: (0..players).map(|p| 1_u64 << p).collect()`, empty `temp_reveals`/`pending_unlooks`, `unlook_persist_ticks: 0`, `next_reveal_id: 1`, and `last_tick_dirty: vec![None; players]`. Every test that builds a `WorldSnapshot` from `World::new(42, 2, 100).to_snapshot()` and then populates a multi-entity `arena` must set `snap.vision = VisionColumns::new().to_snapshot(&arena)` (padded to `arena.slot_count()`) before `World::from_snapshot`, otherwise `VisionColumns::from_snapshot` rejects the slot-length mismatch.

### Unit tests in `crates/lc-sim/src/shroud.rs` (1 new)
1. `target_visibility_helper_empty_clear_fogged_and_bounds`:
   - `ShroudGrid::empty()`: `is_position_visible_for_targeting(0, any)` and `(99, extreme i32 coords)` return `true`.
   - Non-empty `ShroudGrid::new(4, 4, 2)` + `add_temp_reveal(ShroudCell { x: 1, y: 1 }, 1, 0b01, 1)` (player 0) + `add_temp_reveal(ShroudCell { x: 3, y: 3 }, 1, 0b10, 1)` (player 1 positive non-zero owner plane) + `advance_shroud(&empty_arena, &empty_components, &mut empty_vision, &mut grid)` => cell `(1,1)` at `shroud_cell_center` is visible for player 0 (`true`), not for player 1 (`false`, Shrouded); cell `(3,3)` is visible for player 1 (`true`) but not player 0 (`false`); out-of-grid position false for player 0; invalid player `99` false.
   - Second `advance_shroud` with both temp reveals expired => cell `(1,1)` becomes `Fogged` for player 0 and cell `(3,3)` becomes `Fogged` for player 1 => both helper checks return `false`; invalid player `99` returns `false`; empty arena/components/vision slots counts align (`EntityColumns::new()` has slot_count 0 vs `EntityArena::new()` 0).

### Unit tests in `crates/lc-sim/src/brain.rs` (3 new)
1. `acquire_nearest_enemy_filters_by_shroud_visibility`:
   - Arena with attacker owner 0 at `(0,0)`, nearer enemy owner 1 at `(0, 50 * 65_536)` (shroud cell `(0,1)`), farther enemy owner 1 at `(100 * 65_536, 0)` (shroud cell `(2,0)`), grid `4x4`, 2 players.
   - Statuses: player 0 cell `(0,1)` = `Fogged` (1), cell `(2,0)` = `Clear` (2); player 1 cell `(0,1)` = `Clear` (2) to prove attacker-owner plane is used. Query `WepCoalitionRifle`, radius `14_417_920` around origin: returns farther enemy `(2,0)` (skips Fogged nearer enemy even though player 1 sees it clear).
   - Change player 0 cell `(0,1)` to `Shrouded` (0) => same farther result.
   - Positive counter-case with `ShroudGrid::empty()` => returns nearer enemy at `(0,1)`.
   - Owner out of shroud range: attacker owner 1 with grid `player_count = 1` (and candidates owner 0) => `Err(BrainError::Desynchronized)` without panic; candidate owner 1 with attacker owner 0 and grid `player_count = 1` => also `Err(BrainError::Desynchronized)`; also verify negative radius (`InvalidConfig`) and dead attacker (`InvalidEntity`) precedence unchanged with non-empty grid.
2. `brain_advance_all_shroud_gates_acquisition_retention_and_explicit_attack`:
   - Shooter owner 0 at `(0,0)` with `WeaponSetState::primary(WepCoalitionRifle)` and `BrainState::new(default)`; enemy owner 1 at `(0, 100 * 65_536)` (cell `(0,2)`), grid `8x8` 2 players with player 0 all `Shrouded` except controlled cell statuses.
   - With enemy cell `Shrouded` or `Fogged`: `advance_all` returns `processed == 1`; brain stays `Idle`, `acquired_target == None`; turret target stays `None`; enemy remains alive.
   - With enemy cell `Clear` (player 0): acquires `Some(enemy)` in one tick; with a turret attached, `turrets.get(...).target() == Some(TurretTarget::Entity(enemy))`.
   - Retention: change enemy cell to `Fogged` in a new shroud grid (or same arena with a new `BrainContext.shroud`), run `advance_all` with `acquired_target == Some(enemy)` => cleared to `None`, turret target cleared (compare `TurretState::target() == None`).
   - Explicit `BrainOrder::AttackTarget(enemy)` (`BrainState::new` then `set_order`): with enemy cell `Fogged` => one `advance_all` transitions order to `BrainOrder::Idle` and `effective_target() == None`; positive control with enemy cell `Clear` retains `AttackTarget(enemy)` and effective target `Some(enemy)`.
3. `brain_advance_all_shroud_guard_search_and_owner_desync_preflight`:
   - Brain in `Guard(anchor)` with `anchor = (0, 50 * 65_536)` (within guard range of enemy at `(0, 100 * 65_536)`), shooter owner 0 at `(0,0)`; with enemy cell `Fogged` no acquisition; with enemy cell `Clear` acquires `Some(enemy)` even though shooter's own cell is irrelevant (search centered on anchor).
   - Preflight atomicity: grid `player_count = 1` while arena has live owner 1 entity => `advance_all` returns `Err(BrainError::Desynchronized)` and complete before/after `BrainColumns::to_snapshot(&arena)`, `TurretColumns::to_snapshot(&arena)`, and canonical bytes (`write_canonical`) are equal (no brain/turret mutation). Positive control with 2-player grid succeeds.

### Unit tests in `crates/lc-sim/src/execution.rs` (2 new)
1. `advance_auto_fire_shroud_gating_blocks_invisible_target_without_side_effects`:
   - Shooter owner 0 at `(0,0)` with `WepCoalitionRifle` primary and brain `BrainOrder::AttackTarget(enemy)`; enemy owner 1 at `(100 * 65_536, 0)` (cell `(2,0)`); `TurretColumns::new()` (no turret gate); grid `4x4` 2 players.
   - Grid player 0 cell `(2,0)` = `Fogged` (and player 1 = `Clear` to prove owner plane): `advance_auto_fire` returns `processed == 1`, `shots.is_empty()`, `shots_deferred_capacity == 0`; enemy HP unchanged (raw `6_553_600` on max 100); weapon slot still `(ammo 6, cooldown 0)`; projectiles empty. Repeat with `Shrouded` cell => same.
   - Positive control with player 0 cell `(2,0)` = `Clear`: report has 1 shot (`attacker == shooter`, `target == enemy`, `WepCoalitionRifle`), hitscan outcome, weapon slot `(5, 10)`, target current HP raw `6_553_600 - 917_504 = 5_636_096` (14.0 rifle damage), proving exact gating and no side effects when blocked.
   - Projectile weapon parity: repeat in the same test with a second 2-entity world (`WepCoalitionHeliMissile` primary, brain `AttackTarget(enemy)`, no turret): Fogged target => `processed == 1`, no shots, empty `ProjectileStore`, weapon slot `(ammo 4, cooldown 0)`, target HP raw `6_553_600`; Clear target => 1 shot with `FireShotOutcome::Projectile(_)`, `ProjectileStore::len() == 1`, weapon slot `(ammo 3, cooldown 36)`, target HP still raw `6_553_600` before impact.
   - Preflight desync: non-empty grid `player_count = 1` with live owner-1 enemy => `Err(ExecutionError::Desynchronized)` and before/after components snapshot+bytes, weapons snapshot+bytes, projectiles snapshot+bytes unchanged.
2. `sync_and_apply_brain_path_requests_shroud_gate_chase_targets_and_preflight`:
   - Shooter owner 0 at `path_cell_center((0,0))` with `WeaponSetState::primary(WeaponKind::WepCoalitionRifle)` attached (and supplied via `NavContext.weapons`), `MotionState::new(LocomotorKind::Tank, vec![])` attached, brain attached with `BrainOrder::AttackTarget(enemy)`; enemy owner 1 at world `(500 * 65_536, 0)` (500 units, outside rifle `150`-unit max range, shroud cell `(12,0)` on `16x2` grid, 2 players); `PathGrid::empty()` and empty `Pathfinder::new()` (compatible; the Tank surface with `cell_count() == 0` takes the direct-route branch at `execution.rs:374`).
   - With grid player 0 cell `(12,0)` = `Fogged`: `desired_brain_destination` rejects invisible target => `sync_brain_path_requests` returns `paths_cleared == 0`, `requests_enqueued == 0`, `direct_routes_set == 0`, and `motions.get(...).waypoints().is_empty()`.
   - Positive control with player 0 cell `(12,0)` = `Clear`: `sync_brain_path_requests` sets one waypoint equal to enemy position (`direct_routes_set == 1`), waypoints `[enemy_pos]`.
   - Preflight desync: non-empty grid `player_count = 1` with live owner-1 entity => both `sync_brain_path_requests` and `apply_brain_path_results` return `Err(ExecutionError::Desynchronized)` with before/after motions snapshot+canonical bytes and pathfinder snapshot+canonical bytes unchanged.

### Integration tests in `crates/lc-sim/tests/p2p_shroud_targeting.rs` (4 new)
1. `world_step_tick_shroud_blocks_until_temp_reveal_clears_then_forgets_on_fog`:
   - Build a v12 World snapshot (`World::new(42, 2, 100).to_snapshot()`, `SNAPSHOT_FORMAT_VERSION == 12`) with shooter owner 0 at `(0,0)` (rifle weapon, default turret config, default brain Idle), enemy owner 1 at `(0, 6_553_600)` (100 world units north; shroud cell `(0,2)`), `snap.vision = VisionColumns::new().to_snapshot(&arena)` (padded to 2 slots), and an `8x8` 2-player `ShroudGrid` with all cells initially `Shrouded`, `unlook_persist_ticks = 0`, one `add_temp_reveal(ShroudCell { x: 0, y: 2 }, 1, 0b01, 2)` (duration 2 ticks, player 0 only).
   - After 1 step (`world.tick() == 1`): Phase 5 saw all-Shrouded => brain `acquired_target == None`, turret `(yaw 0, target None)`, enemy HP raw `6_553_600`, ammo 6; Phase 11 made cell `(0,2)` `Clear` for player 0 and still `Shrouded` for player 1; temp reveal remains with `remaining_ticks == 1`.
   - After 2 steps (`tick == 2`): Phase 5 acquired `Some(enemy)`, turret target `Some(TurretTarget::Entity(enemy))`, yaw `1_092`; no shot yet (not aligned), HP raw `6_553_600`; temp reveal expired (`temp_reveals().is_empty()`), cell `(0,2)` still `Clear` for player 0 this tick.
   - After 3 steps (`tick == 3`): Phase 5 used last tick's `Clear` => retains `acquired_target == Some(enemy)`, yaw `2_184`, target still `Entity(enemy)`, HP raw `6_553_600`; Phase 11 (no lookers) transitions cell `(0,2)` to `Fogged` for player 0.
   - After 4 steps (`tick == 4`): Phase 5 sees `Fogged` => `acquired_target == None`, order `Idle`, turret target `None`, yaw unchanged `2_184` (no target to rotate toward), HP raw `6_553_600`, ammo 6.
2. `world_shroud_targeting_owner_plane_empty_shroud_counter_case_and_fire`:
   - Base world: shooter owner 0 at `(0,0)` (`WepCoalitionRifle` primary, `TurretConfig` with default rates, brain default Idle), enemy owner 1 at `(0, 6_553_600)`; `8x8` 2-player shroud grid, `unlook_persist_ticks = 0`; every snapshot sets `snap.vision = VisionColumns::new().to_snapshot(&arena)` (padded to 2 slots), `snap.lifecycles = LifecycleColumns::new().to_snapshot(&arena)`, etc. matching column lengths.
   - (a) Clear-via-player-0: grid with all player-0 cells `Shrouded` and player-1 cells `Shrouded`, plus `add_temp_reveal(center (0,2), radius 1, viewer_mask 0b01, duration 30)`. Step 16 ticks: tick 0 reveals only; tick 1 acquires/yaw `1_092`; tick 15 (16th step) yaw `16_380` aligned and fires Phase 8: enemy HP raw `5_636_096` (14.0 damage from 100 max), weapon slot `(ammo 5, cooldown 10)`, brain still acquired `Some(enemy)`.
   - (b) Blocked-by-owner-plane: identical entities and grid but `add_temp_reveal(..., viewer_mask 0b10, duration 30)` and player-0 target cell `(0,2)` initially `Fogged` (player-1 cells initially `Shrouded`). Step 16 ticks: player-0 cell stays `Fogged` while player-1 cell `(0,2)` becomes `Clear`, proving owner plane: brain `acquired_target == None`, order `Idle`, turret `(yaw 0, target None)`, enemy HP raw `6_553_600`, weapon slot `(ammo 6, cooldown 0)`, `projectiles().is_empty()`.
   - (c) Empty-shroud counter-case: same entities with `ShroudGrid::empty()`; step 15 ticks (acquires tick 0, aligned/fires on 15th step tick 14): enemy HP raw `5_636_096`, weapon slot `(ammo 5, cooldown 10)` — proves headless empty-grid gating-inactive compatibility.
3. `world_shroud_gating_snapshot_continuation_parity_and_divergence`:
   - Clear world from test 2(a); step 3 ticks (`tick == 3`: reveal applied tick 0, acquired tick 1, turret yaw `2_184` after tick 2). Assert temp reveal `remaining_ticks == 27`, JSON-serialize `to_snapshot()`, deserialize, `World::from_snapshot`, hashes equal, `to_snapshot()` JSON roundtrip stable. Run 20 further ticks on continuous vs restored worlds: hashes equal every tick; final shroud cell `(0,2)` still `Clear` for player 0 (`temp_reveal` still active).
   - Blocked world from test 2(b) stepped the same total number of ticks: final hash differs from the clear world, brain still `acquired_target == None`, HP raw `6_553_600`, ammo 6.
4. `world_shroud_gating_blocks_explicit_attack_target_until_visible`:
   - Visible case: shooter owner 0 at `(0,0)` with rifle, default turret, brain `BrainState::from_parts(default, BrainOrder::AttackTarget(enemy), None)`, `VisionColumns` with `VisionState::new(VisionConfig::default_unit())` attached to shooter (250 world units => 7 shroud cells, keeps shooter vicinity `Clear` on Phase 11), enemy owner 1 at `(0, 6_553_600)`, `8x8` 2-player grid initialized with player 0 cell `(0,2)` `Clear` (others Shrouded); snapshots set `snap.vision = vision.to_snapshot(&arena)` and padded `lifecycles`/other columns. Step 15 ticks: explicit `AttackTarget(enemy)` retained; turret aligned and fires on 15th step (tick 14 -> 15): enemy HP raw `5_636_096`, ammo 5, cooldown 10; `vision` last_sighting present for shooter.
   - Blocked case: identical world without vision entries (`VisionColumns::new().to_snapshot(&arena)`) and with player-0 cell `(0,2)` `Shrouded` (player-1 plane all `Shrouded`); keep an un-stepped clone `blocked_initial = snap.clone()` before stepping. Step 15 ticks: at tick 0 Phase 5 `valid_hostile` rejects invisible target => brain order becomes `BrainOrder::Idle`, `acquired_target == None`, turret target None, enemy HP raw `6_553_600`, ammo 6, cooldown 0.
   - Positive counter-case: take `blocked_initial` (pre-step snapshot, initial `AttackTarget(enemy)`), replace only `shroud` with `ShroudGrid::empty().to_snapshot()`, restore via `World::from_snapshot`, and step 15 ticks: retains `AttackTarget(enemy)` and fires within 15 steps (HP raw `5_636_096`, ammo 5), proving the blocked case failed only due to visibility gating.

---

## 7. Machine gate expectations

Orchestrator runs after implementation and after any review fixes:
1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `py -3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json`
4. `cargo test --workspace` (**>= 253 passed, 0 failed, 0 ignored**, `c3_damage_golden` 84,305 oracle assertions)
5. `cargo test --workspace --release`
6. `py -3 scripts/ci_phase0.py` (`CI PHASE 0 PASSED (all self-contained checks green).`, Godot E2E + PCK Phase 1 exit gate PASS)
7. `git diff --stat` touches only the 7 allowed paths in §Scope; `SNAPSHOT_FORMAT_VERSION == 12` and all existing `p2a..p2o` integration tests unmodified and green.
