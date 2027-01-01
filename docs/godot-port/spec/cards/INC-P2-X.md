# Spec Card `INC-P2-X` — Phase-1 Unit Order Command Dispatch (`SimCommand` → `BrainColumns`)

- **id:** `INC-P2-X`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat & Debug Playable View)
- **title:** Append order variants to `SimCommand` and dispatch them through `World::step_tick` phase 1 into `BrainColumns` with player-ownership validation, atomic multi-unit application, deterministic rejection counting, and canonical/snapshot coverage
- **depends_on:** `INC-P2-K` (`BrainColumns`, `BrainState`, `BrainOrder`, `BrainConfig::can_move`), `INC-P2-L`/`INC-P2-P` (phase-5 execution of `MoveTo`/`AttackMove`/`AttackTarget`/`Guard`/`Idle`), `INC-P2-A` (`EntityArena`, `EntityId`), `INC-P2-B` (`EntityColumns` owner/transform), `INC-P0-A` (`SimCommand`, `World::step_tick` phase 1, `hash_state`, `WorldSnapshot`)
- **non-goals:** **no** formation slot spreading (`formation_slots` remains unused by order dispatch; every ordered unit receives the same destination point), **no** `World` public spawn/mutator API, **no** building/unit production, capture, garrison, harvest, repair, or special-power orders (`SimCommand` order variants cover only `Move`/`AttackMove`/`Attack`/`Stop`/`Guard`), **no** visibility/shroud validation at dispatch time (existing phase-5 `BrainColumns::advance_all` shroud/valid-hostile rules still apply after dispatch), **no** attack-move mode or selection/input/UI/gdext changes (`WorldInput`/`SelectionController` untouched), **no** change to `step_tick` phase ordering, **no** changes to `WorldSnapshot` fields/`SNAPSHOT_FORMAT_VERSION` (`stays 12`), **no** changes to `lc-data`/`lc-math`/`lc-net`/`lc-gdext`/`lc-soak`/Cargo, **no** new `SIM_INVARIANTS.tsv` rows, **no** edits to existing `p2a..p2q` or `c3_damage_golden` tests.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-sim/src/orders.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; pure deterministic order validation/dispatch core (`UnitOrder`, `OrderError`, `dispatch_unit_order`) + 6 `#[cfg(test)]` unit tests).
2. `crates/lc-sim/src/world.rs` (**EDIT** — append 5 order variants to `SimCommand`; add `impl SimCommand` constructors; dispatch the new variants in `step_tick` phase 1 via `dispatch_unit_order`; extend `hash_state` command-queue canonical encoding with tags 3..=7; add required imports (`FixedVec2` to the existing `lc_math` import and `use crate::orders::{dispatch_unit_order, UnitOrder};`); existing phase ordering, snapshot fields, validation, and tests unchanged).
3. `crates/lc-sim/src/lib.rs` (**EDIT** — add `mod orders;` and re-export `OrderError`, `UnitOrder`, `dispatch_unit_order`; no other changes).
4. `crates/lc-sim/tests/p2x_unit_orders.rs` (**NEW** — SPDX header; 4 integration tests using `World`, `WorldSnapshot`, `SimCommand`, `BrainColumns`; zero `std::fs`).
5. `docs/godot-port/SIM_INVARIANTS.tsv` (**EDIT** — update only the `mutated_in_tick_phase` / `ordering_rule` / `snapshot_or_hash_impl` / `test_ids` cells of existing rows `SI-W-005`, `SI-W-006`, `SI-W-007`; no new rows; preserve header, row order, 11 tab-separated columns, pure LF, trailing newline, and all existing `test_ids`).

## NEVER-EDIT / locked files

- `LICENSE.md`, `docs/godot-port/LOCKED_ORACLES.json`, `docs/godot-port/oracles/**`, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this already-committed card), `docs/godot-port/BEHAVIOR_PARITY.tsv`.
- `Cargo.toml`, `Cargo.lock`, `crates/lc-data/**`, `crates/lc-math/**`, `crates/lc-net/**`, `crates/lc-gdext/**`, `crates/lc-soak/**`.
- Existing `crates/lc-sim/src/{brain,clock,combat,components,death,entity,execution,locomotor,map_load,motion,partition,path_grid,path_ops,pathfinder,physics,projectile,shroud,turret,weapon}.rs`.
- All existing `crates/lc-sim/tests/p2a..p2q*.rs` and `crates/lc-sim/tests/c3_damage_golden.rs`.
- `tools/**`, `scripts/**`, `godot/**`, `Tests/**`.

## Hard rules (machine gates enforce)

- **Subagents MUST NOT run `git`, `cargo`, `rustc`, `rustfmt`, `clippy`, or `godot`.** Orchestrator runs all builds/tests/formatting/commits serially (Rule 2).
- Non-test code in `lc-sim`: zero floats (`f32`/`f64` tokens or float literals), zero `HashMap`/`HashSet`, zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`/`Instant`/`SystemTime`, zero `std::fs` (also forbidden in tests by Clippy), zero `.unwrap()`/`.expect(` (Rules 9–12). Use `Result`/`Option` + `match`/`if let`/`?`; no indexing without proven bounds; no dividing by unchecked values.
- Avoid narrowing/raw `as` casts: use `i64::from`, `i128::from`, `u128::from`, `u32::try_from`, `usize::try_from` with typed errors/fallbacks. Clippy `-D warnings` must be clean on all targets (watch `too_many_arguments` — `dispatch_unit_order` has exactly 7 parameters; `manual_unwrap_or`; `redundant_closure`; `unused_imports`; `needless_borrow`).
- Debug vs release equivalence: no overflow-prone arithmetic; saturating/wrapping only where intentional; no side effects in `debug_assert!` (Rule 13).
- SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` at top of every new Rust file. Pure LF, no trailing whitespace, `cargo fmt --all -- --check` clean. No `todo!()`/`unimplemented!()`/dummy success/paragraph excuse comments (Rules 6, 7, 28).
- Enum stability (Rule 16): append the new `SimCommand` variants **after** `SpendCredits` in exactly the order listed in §2; never reorder or rename `GrantCredits`/`SpendCredits`; canonical tags 1/2 for existing commands and all existing canonical bytes/hashes remain byte-identical.
- Snapshot totality (Rule 32): `World::enqueue_command` accepts any `SimCommand` (including order variants with arbitrary unit lists) and `World::from_snapshot(to_snapshot(world))` must succeed for every reachable queued-command state; `from_snapshot` continues to accept queued commands without shape validation (validation happens at phase-1 drain, mirroring existing invalid-player/insufficient-credit commands).
- No silent failure (Rule 8): order validation is atomic — a rejected command mutates **zero** entries of `BrainColumns` and still increments `rejected_commands` by 1; only fully valid commands mutate brains and increment `applied_commands` by 1 (once per command, not per unit).
- Tests must not be tautological: expected order mutations, error strings, canonical command layouts, counters, and movement outcomes are independent fixtures/literals; negative tests have positive counter-cases; atomicity tests compare before/after `BrainColumns` snapshots and canonical bytes; tests return `Result<(), String>` and use `map_err(|e| e.to_string())?`; no `std::fs`, no floats, no `.unwrap()`/`.expect(` in new tests. Existing tests and assertions remain unchanged.

## Clean-room / spec references

- `PLAN.md` §6.2 ("Presentation (`lc-gdext`) and networking (`lc-net`) ... can only submit `PlayerCommand`s into the tick-drain queue"), §7.1 (`Brain` order queue; `PlayerCommand` enum with `Move`, `Attack`, `AttackMove`, `Stop`, `Guard`), §7.2 phase 1 ("Drain due commands ... Validate player alive, ownership of target entities ... command legality → apply or reject"), phase 5 (`Brain` state machine transitions).
- `PORTING.md` §1 (`PlayerCommand` enters as `PlayerCommand` drained at tick phase 1; AI/player share order validation), §3.3 (append-only serde enum variant tags), §5.1 (no `Serialize` on `Fixed`/`Angle`; raw `i32` Q16.16 in serializable command fields).
- `crates/lc-sim/src/brain.rs`: `BrainOrder::{Idle, MoveTo(FixedVec2), AttackMove(FixedVec2), AttackTarget(EntityId), Guard(FixedVec2)}`, `BrainState::set_order` (rejects `MoveTo`/`AttackMove` when `!config.can_move`; rejects out-of-bounds `AttackTarget`; clears `acquired_target`), `BrainState::stop` (`Idle`, clears `acquired_target`), `BrainColumns::{get, set_order, stop, to_snapshot, write_canonical}`.
- `crates/lc-sim/src/world.rs`: `SimCommand`, `World::step_tick` phase 1 command drain and `applied_commands`/`rejected_commands` counting, `World::hash_state` `command_queue` canonical encoding, `World::to_snapshot`/`from_snapshot`.
- `crates/lc-sim/src/components.rs`: `EntityColumns::{slot_count, owner, transform}`; `crates/lc-sim/src/entity.rs`: `EntityArena::{slot_count, is_alive}`, `EntityId::{slot, generation, new}`, `MAX_ENTITY_SLOTS`.
- `crates/lc-sim/src/execution.rs` / `brain.rs` phase-5 behavior after dispatch: `MoveTo`/`AttackMove`/`AttackTarget`/`Guard`/`Idle` execution, path request sync, arrival transitions.
- `REVIEW_RULES.md`: Rules 2, 3, 5, 6, 7, 8, 9, 10, 12, 13, 14, 16, 17, 18, 28, 29, 32.

---

## 1. New module `crates/lc-sim/src/orders.rs`

SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; add `use` lines for `lc_math::{Fixed, FixedVec2}`, `crate::brain::{BrainColumns, BrainConfig, BrainOrder, BrainState}` (only what is used), `crate::components::EntityColumns`, `crate::entity::{EntityArena, EntityId, MAX_ENTITY_SLOTS}` (only if used). No `lc-data`, no Godot, no floats/collections/IO.

### 1.1 Public types

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum UnitOrder {
    Move(FixedVec2),
    AttackMove(FixedVec2),
    Attack(EntityId),
    Stop,
    Guard,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum OrderError {
    NoUnits,
    InvalidPlayer,
    Desynchronized,
    InvalidUnit,
    UnitNotOwned,
    BrainNotAttached,
    UnitCannotMove,
    InvalidTarget,
}
```

Exact `Display` strings for `OrderError` (and `impl std::error::Error for OrderError {}`):
- `NoUnits` → `"order has no units"`
- `InvalidPlayer` → `"invalid order player"`
- `Desynchronized` → `"order columns are out of sync with world state"`
- `InvalidUnit` → `"invalid order unit"`
- `UnitNotOwned` → `"order unit is not owned by player"`
- `BrainNotAttached` → `"order unit has no brain attached"`
- `UnitCannotMove` → `"order unit cannot move"`
- `InvalidTarget` → `"invalid attack target"`

### 1.2 `dispatch_unit_order` signature

```rust
pub fn dispatch_unit_order(
    player: u32,
    player_count: u32,
    units: &[EntityId],
    order: UnitOrder,
    arena: &EntityArena,
    components: &EntityColumns,
    brains: &mut BrainColumns,
) -> Result<(), OrderError>
```

Exactly 7 parameters (Clippy `too_many_arguments` threshold). Pure deterministic validation + mutation of `brains` only; does not touch `arena`/`components`.

### 1.3 Atomic two-pass validation (exact precedence)

1. `units.is_empty()` → `Err(NoUnits)`.
2. `player >= player_count` → `Err(InvalidPlayer)`.
3. `components.slot_count() != arena.slot_count() || brains.slot_count() > arena.slot_count()` → `Err(Desynchronized)`.
4. Preflight pass over `units` in slice order (index 0..len), with **zero mutation** to `brains`:
   - `!arena.is_alive(id)` → `Err(InvalidUnit)`.
   - `components.owner(arena, id)` is `None` → `Err(Desynchronized)`.
   - `components.transform(arena, id)` is `None` → `Err(Desynchronized)`.
   - `owner >= player_count` → `Err(Desynchronized)` (fail-closed owner-range parity with `World::from_snapshot` and the attack-target check in step 5; checked before ownership mismatch).
   - `owner != player` → `Err(UnitNotOwned)`.
   - `brains.get(arena, id)` is `None` → `Err(BrainNotAttached)`.
   - For every non-`Stop` order, validate on an owned **clone** of the attached `BrainState` (`let mut probe = brain.clone();`) without mutating the real brain:
     - `UnitOrder::Move(dest)` → `probe.set_order(BrainOrder::MoveTo(dest))`
     - `UnitOrder::AttackMove(dest)` → `probe.set_order(BrainOrder::AttackMove(dest))`
     - `UnitOrder::Attack(target)` → `probe.set_order(BrainOrder::AttackTarget(target))`
     - `UnitOrder::Guard` → `probe.set_order(BrainOrder::Guard(transform.position()))`
     - Map `BrainError::InvalidState` to `OrderError::UnitCannotMove` (reachable for Move/AttackMove when `!can_move`), `BrainError::InvalidTarget` to `OrderError::InvalidTarget` (reachable for AttackTarget bounds), and any other error to `OrderError::Desynchronized`. (`UnitOrder::Stop` has no probe; `stop()` is infallible.)
   - For `UnitOrder::Attack(_)`, the probe validates target `EntityId` bounds before the target check in step 5; this means an invalid target bounds error is returned while validating the first unit, **after** that unit's alive/owner/transform/brain checks.
5. For `UnitOrder::Attack(target)`, after the preflight pass succeeds for all units:
   - `!arena.is_alive(target)` → `Err(InvalidTarget)` (covers dead/out-of-range/generation 0).
   - `components.owner(arena, target)` is `None` or `components.transform(arena, target)` is `None` → `Err(Desynchronized)`.
   - `target_owner == player` → `Err(InvalidTarget)` (friendly/self targets rejected; since every ordered unit is owned by `player`, this also rejects targeting any ordered unit).
   - `target_owner >= player_count` → `Err(Desynchronized)`.
   - All other orders skip step 5.

No entry of `brains` changes on any `Err` path. Duplicate unit entries in `units` are allowed (all entries are validated; see apply pass).

### 1.4 Apply pass (exact order)

After preflight (and step 5 for Attack) succeeds, iterate `units` in slice order and mutate `brains`:
- `UnitOrder::Move(dest)` → `brains.set_order(arena, id, BrainOrder::MoveTo(dest))`
- `UnitOrder::AttackMove(dest)` → `brains.set_order(arena, id, BrainOrder::AttackMove(dest))`
- `UnitOrder::Attack(target)` → `brains.set_order(arena, id, BrainOrder::AttackTarget(target))`
- `UnitOrder::Stop` → `brains.stop(arena, id)`
- `UnitOrder::Guard` → `let anchor = components.transform(arena, id).ok_or(OrderError::Desynchronized)?.position();` then `brains.set_order(arena, id, BrainOrder::Guard(anchor))` (each unit guards its **own current position**; positions are captured from the same immutable components used in preflight).

Any `BrainColumns` call returning `Err` in the apply pass maps to `Err(OrderError::Desynchronized)` (defensive; unreachable after preflight because preflight validates the exact same `BrainState::set_order`/`stop` conditions on the same arena/components and no state changes between passes). On success every ordered unit's `acquired_target` is `None` (both `set_order` and `stop` clear it); `MoveTo`/`AttackMove`/`AttackTarget`/`Guard` orders replace any prior order and its acquired target; duplicate unit entries are applied sequentially with the same result as one application (idempotent final order/anchor).

`dispatch_unit_order` does **not** clear motion waypoints, pathfinder requests/results, turret targets, or weapons; those remain owned by phase-5 `BrainColumns::advance_all`, `sync_brain_path_requests`, `apply_brain_path_results`, and `turrets.advance_all` in the same tick after phase 1.

---

## 2. `crates/lc-sim/src/world.rs`

### 2.1 Append-only `SimCommand` variants (exact order/fields)

Append after `SpendCredits` (never reorder existing variants):

```rust
    OrderMove {
        player: u32,
        units: Vec<EntityId>,
        target_x_raw: i32,
        target_y_raw: i32,
    },
    OrderAttackMove {
        player: u32,
        units: Vec<EntityId>,
        target_x_raw: i32,
        target_y_raw: i32,
    },
    OrderAttack {
        player: u32,
        units: Vec<EntityId>,
        target: EntityId,
    },
    OrderStop {
        player: u32,
        units: Vec<EntityId>,
    },
    OrderGuard {
        player: u32,
        units: Vec<EntityId>,
    },
```

Serde stays derived on `SimCommand` (externally tagged enum): JSON representation of the new variants uses exact variant names and field names above; `EntityId` serializes as `{"slot": u32, "generation": u32}`; coordinates serialize as raw `i32` JSON numbers (no `Fixed` derive). Existing `GrantCredits`/`SpendCredits` JSON/canonical behavior is unchanged.

### 2.2 `SimCommand` constructors (`impl SimCommand` in `world.rs`)

Add public inherent constructors (no validation; pure packing of `FixedVec2` raw components):
```rust
impl SimCommand {
    pub fn order_move(player: u32, units: Vec<EntityId>, target: FixedVec2) -> Self
    pub fn order_attack_move(player: u32, units: Vec<EntityId>, target: FixedVec2) -> Self
    pub fn order_attack(player: u32, units: Vec<EntityId>, target: EntityId) -> Self
    pub fn order_stop(player: u32, units: Vec<EntityId>) -> Self
    pub fn order_guard(player: u32, units: Vec<EntityId>) -> Self
}
```
`order_move`/`order_attack_move` set `target_x_raw: target.x.to_raw()`, `target_y_raw: target.y.to_raw()`; others set the exact fields above.

### 2.3 Phase-1 command drain dispatch in `World::step_tick`

At the top of `step_tick` phase 1 (before the `while let Some(cmd) = self.command_queue.pop_front()` loop), compute `let player_count = u32::try_from(self.treasuries.len()).unwrap_or(u32::MAX);` (copied value; no borrow held across dispatch). Extend the `match cmd` so the five new variants map to `dispatch_unit_order(...)` and contribute to the existing `applied` boolean:
- `OrderMove { player, units, target_x_raw, target_y_raw }` → `UnitOrder::Move(FixedVec2::new(Fixed::from_raw(target_x_raw), Fixed::from_raw(target_y_raw)))`
- `OrderAttackMove { ... }` → `UnitOrder::AttackMove(FixedVec2::new(Fixed::from_raw(target_x_raw), Fixed::from_raw(target_y_raw)))`
- `OrderAttack { player, units, target }` → `UnitOrder::Attack(target)`
- `OrderStop { player, units }` → `UnitOrder::Stop`
- `OrderGuard { player, units }` → `UnitOrder::Guard`

Each calls `dispatch_unit_order(player, player_count, &units, order, &self.entities, &self.components, &mut self.brains).is_ok()`. `applied_commands` increments by 1 and `rejected_commands` by 1 exactly as for existing commands, in FIFO command order; rejected order commands perform zero brain mutation. Phase 5 (`brains.advance_all` → `sync_brain_path_requests` → `pathfinder.process_tick` → `apply_brain_path_results` → `turrets.advance_all`), phase 6, phase 8, phase 9, phase 11, and the end-of-tick RNG draw run unchanged after phase 1, so an order applied at tick T can be acted on by the same tick's phase-5/6 systems.

### 2.4 Canonical `hash_state` encoding for queued commands

Keep existing encoding for tags 1/2 byte-identical:
- tag `1` (`GrantCredits`): `u8 1, u32 player, u32 amount`.
- tag `2` (`SpendCredits`): `u8 2, u32 player, u32 cost`.

Extend the command-queue match in `hash_state` with the appended variants (all integers little-endian via `CanonicalWriter`, unit count via `u32::try_from(units.len()).unwrap_or(u32::MAX)`, units in slice order with `u32 slot` then `u32 generation`):
- tag `3` (`OrderMove`): `u8 3, u32 player, u32 unit_count, [u32 unit_slot, u32 unit_generation]*, i32 target_x_raw, i32 target_y_raw`.
- tag `4` (`OrderAttackMove`): `u8 4, u32 player, u32 unit_count, [u32 unit_slot, u32 unit_generation]*, i32 target_x_raw, i32 target_y_raw`.
- tag `5` (`OrderAttack`): `u8 5, u32 player, u32 unit_count, [u32 unit_slot, u32 unit_generation]*, u32 target_slot, u32 target_generation`.
- tag `6` (`OrderStop`): `u8 6, u32 player, u32 unit_count, [u32 unit_slot, u32 unit_generation]*`.
- tag `7` (`OrderGuard`): `u8 7, u32 player, u32 unit_count, [u32 unit_slot, u32 unit_generation]*`.

A private helper in `world.rs` may implement the shared `unit_count + unit pairs` write; external callers see only the resulting bytes/hashes. Hand-assembled expected hashes in tests use raw literals, not this helper.

### 2.5 Snapshot/version invariants

- `SNAPSHOT_FORMAT_VERSION` remains **12**. `WorldSnapshot`, `to_snapshot`, `from_snapshot`, canonical section order, and all existing canonical byte lengths for empty/existing states remain unchanged; `pending_commands` is an existing `Vec<SimCommand>` field and serializes/deserializes the appended variants via serde without any new field.
- `World::from_snapshot` continues to accept any queued `SimCommand` (including order variants) without command-payload validation, preserving snapshot totality; invalid order payloads are rejected deterministically at phase-1 drain and counted in `rejected_commands`.
- Existing tests in `world.rs` (`twin_worlds_match...`, snapshot roundtrip, pending-command cap, queue-full) remain unchanged and green.

---

## 3. `crates/lc-sim/src/lib.rs`

Add `mod orders;` (alphabetically near `motion`/`partition`) and re-export:
```rust
pub use orders::{OrderError, UnitOrder, dispatch_unit_order};
```
No other exports change (`SimCommand` already re-exported from `world`).

---

## 4. `docs/godot-port/SIM_INVARIANTS.tsv` edits

No new rows (no new `World` fields; `SimCommand` is an existing queued-command element). Update only these existing rows' cells (preserve 11 tab-separated columns, pure LF, trailing newline, and existing test ids):
- `SI-W-005` (`World.command_queue`): note phase 1 also drains appended order command variants (`OrderMove` tag 3, `OrderAttackMove` tag 4, `OrderAttack` tag 5, `OrderStop` tag 6, `OrderGuard` tag 7) via `dispatch_unit_order` into `BrainColumns`; canonical payload layout `tag u8 + player u32 + unit_count u32 + (slot u32, gen u32)* + [x_raw i32, y_raw i32 | target slot u32, target gen u32 | none]`; tags 1/2 unchanged; append new test ids: `world_phase1_dispatches_unit_order_commands_and_counters`, `world_order_command_snapshot_json_hash_and_canonical_bytes`, `world_order_command_execution_and_snapshot_continuation_parity`, `sim_command_constructors_and_serde_roundtrip`, `dispatch_move_and_attack_move_validate_and_update_brains`.
- `SI-W-006` (`World.applied_commands`): note incremented once per successfully applied drained command (credits or valid unit order command); append new test ids `world_phase1_dispatches_unit_order_commands_and_counters`, `world_rejects_malformed_orders_atomically_and_counts_rejections`.
- `SI-W-007` (`World.rejected_commands`): note incremented once per rejected drained command including invalid order commands (empty units, invalid player, desync, invalid/dead unit, not owned, brain not attached, unit cannot move, invalid attack target); zero brain mutation on rejection; append new test ids `world_rejects_malformed_orders_atomically_and_counts_rejections`.

---

## 5. Required tests (10 new: `323 -> 333`)

All new tests use explicit raw integer fixtures, no floats, no `std::fs`, no `.unwrap()`/`.expect(`, and return `Result<(), String>` (integration tests `#[test] fn ...() -> Result<(), String>`). Helper entity creation uses `DamageableState::new(Fixed::from_int(100), Fixed::from_int(100), ArmorId::ArmorDefault)` and `EntityColumns::spawn` with `EntityTransform::new(pos, Fixed::ZERO, Angle::ZERO)`.

### Unit tests in `crates/lc-sim/src/orders.rs` (6 new)

Use a local helper to spawn an alive entity with transform/owner/health (no partition needed) and helper to attach default/immobile brains (`BrainConfig { can_move: false, ..BrainConfig::default() }`); compare brains before/after rejected calls via `brains.to_snapshot(&arena)` and canonical bytes (`let mut w = CanonicalWriter::new(); brains.write_canonical(&arena, &mut w); w.as_slice().to_vec()`).

1. `order_error_display_and_validation_precedence`:
   - Assert exact `to_string()` for all 8 `OrderError` variants and that `&dyn std::error::Error` coercion works.
   - `dispatch_unit_order(99, 2, &[], UnitOrder::Stop, ...)` → `NoUnits` (empty units beats invalid player).
   - `dispatch_unit_order(2, 2, &[valid_unit], UnitOrder::Stop, ...)` → `InvalidPlayer`.
   - Owner out of player range: spawn a unit owned by player 2 and dispatch player 0 with `player_count 2` → `Desynchronized` (checked before ownership mismatch).
   - Column desync: after spawning a valid unit, `arena.alloc()` adds an arena slot without components; dispatch with `[valid_unit]`, player 0, `player_count 2` → `Desynchronized` (beats unit-level errors).
   - Dead/nonexistent unit `EntityId::new(99, 1)` on a synced arena/components → `InvalidUnit`.
2. `dispatch_move_and_attack_move_validate_and_update_brains`:
   - Two players; spawn `u0`/`u1` (owner 0, mobile default brains), `u2` (owner 0, immobile `can_move:false` brain), `enemy` (owner 1, default brain), `brainless` (owner 0, no brain).
   - Valid `Move(dest_a)` on `[u0, u1]` → `Ok(())`; both orders `MoveTo(dest_a)`, acquired `None`. Record snapshot/canonical bytes.
   - Reject `[enemy]` Move → `UnitNotOwned`; `[brainless]` Move → `BrainNotAttached`; `[u2]` Move → `UnitCannotMove`; `[u2]` AttackMove → `UnitCannotMove`.
   - Atomic mixed batch `[u0, u2]` `Move(dest_b)` → `UnitCannotMove`; `u0` remains `MoveTo(dest_a)`, `u1` unchanged, canonical `BrainColumns` bytes and `to_snapshot(&arena)` identical before/after rejection.
   - Valid `AttackMove(dest_b)` on `[u0, u1]` → both orders `AttackMove(dest_b)`; positive counter-case after rejections.
3. `dispatch_attack_validates_friendly_dead_and_target_owner`:
   - Players 0..2; `u0` owner 0 mobile brain initialized with `BrainState::from_parts(default, BrainOrder::Guard(anchor), Some(enemy))` (non-empty acquired target), `u1` owner 0 immobile brain, `enemy` owner 1, `friendly` owner 0, `enemy_out_of_range_owner` owner 2.
   - `Attack(enemy)` on `[u0]` → `Ok(())`; order `AttackTarget(enemy)`, acquired `None`. `Attack(enemy)` on `[u1]` → `Ok(())` (immobile brains can attack); order `AttackTarget(enemy)`.
   - Reject `Attack(friendly)` on `[u0]` → `InvalidTarget`; `Attack(u0)` (self) → `InvalidTarget`; `Attack(EntityId::new(99, 1))` dead → `InvalidTarget`; `Attack(EntityId::new(70_000, 1))` out-of-bounds → `InvalidTarget`; `Attack(enemy_out_of_range_owner)` with `player_count = 2` → `Desynchronized`; `u0` order/acquired unchanged after each rejection (compare snapshot).
   - Atomic mixed `[u0, brainless]` `Attack(enemy)` → `BrainNotAttached`; u0 stays unchanged.
4. `dispatch_stop_and_guard_anchors_clear_orders_and_acquired`:
   - Players 0/1; spawn `u0` owner 0 at `(10,20)` with brain `Guard(anchor_old)` + acquired `Some(enemy)`, `u1` owner 0 at `(30,40)` with brain `AttackMove(dest_old)` + acquired `Some(enemy)` (`BrainState::from_parts`), `u2` owner 0 at `(50,60)` with immobile brain `Idle`; `enemy` owner 1.
   - `Stop` on `[u0, u1]` → both `Idle`, acquired `None`; `u2` unchanged.
   - Set `u0`/`u1` back to non-idle orders; `Guard` on `[u0, u1, u2]` → orders exactly `Guard(FixedVec2::new(Fixed::from_int(10), Fixed::from_int(20)))`, `Guard((30,40))`, `Guard((50,60))`, each unit's own anchor, acquired `None`; immobile `u2` accepts Guard.
5. `dispatch_duplicates_desync_and_slice_error_precedence`:
   - `[u0, u0]` duplicate entries `Move(dest)` → `Ok(())`, `u0` order `MoveTo(dest)`; `[u0, u1, u0]` AttackMove → both units `AttackMove(dest)`, applied once each.
   - Error precedence by slice order: `[brainless, enemy]` Move → `BrainNotAttached`; `[enemy, brainless]` Move → `UnitNotOwned`.
   - Fresh setup: grow arena with `arena.alloc()` (slot without components) → `Desynchronized`; separate setup with `brains` empty (`slot_count() == 0`) and valid components/arena → `BrainNotAttached` (not `Desynchronized`; `brains.slot_count() <= arena.slot_count()`).
6. `sim_command_constructors_and_serde_roundtrip`:
   - Assert exact field values produced by all five constructors with asymmetric raw values (`player 7`, `units [EntityId::new(1,2), EntityId::new(3,4)]`, `target FixedVec2::new(Fixed::from_raw(-5), Fixed::from_raw(70_000))`, target `EntityId::new(9,10)`); assert `order_move` vs `order_attack_move` differ only by variant discriminant/JSON tag.
   - `serde_json::to_string(&SimCommand::order_attack(0, vec![EntityId::new(1,2)], EntityId::new(3,4)))` equals exact literal `{"OrderAttack":{"player":0,"units":[{"slot":1,"generation":2}],"target":{"slot":3,"generation":4}}}`; each of the 7 `SimCommand` variants (2 credit + 5 order) roundtrips through `serde_json::to_string` → `serde_json::from_str` to the original value; unknown-variant JSON (`{"OrderFly":{}}`) fails deserialization.

### Integration tests in `crates/lc-sim/tests/p2x_unit_orders.rs` (4 new)

Build world snapshots from `World::new(seed, 2, 100).to_snapshot()` and set all entity-indexed columns padded to `arena.slot_count()` (`motions`, `physics`, `weapons`, `projectiles`, `turrets`, `brains`, `lifecycles`, `vision`, `shroud` empty, `partition` via `PartitionGrid::insert` matching transforms) so `World::from_snapshot` succeeds.

1. `world_phase1_dispatches_unit_order_commands_and_counters`:
   - World with `u0` (owner 0, mobile brain) at `(0,0)`, `u1` (owner 0, mobile brain) at `(10,0)`, enemy `e` (owner 1, default brain) at `(500,500)`; no motions/weapons/turrets.
   - Enqueue `order_move(0, vec![u0, u1], dest_a=(100,200))`, `step_tick()`. Assert both brains `MoveTo(dest_a)`, `pending_commands()==0`, snapshot `applied_commands==1`, `rejected_commands==0`.
   - Enqueue `order_attack_move(0, [u0,u1], dest_b=(300,400))`, step → both `AttackMove(dest_b)`; `applied==2`.
   - Enqueue `order_attack(0, [u0,u1], e)`, step → both `AttackTarget(e)`, acquired `None`; `applied==3`; enemy still alive/health unchanged.
   - Enqueue `order_guard(0, [u0,u1])`, step → both `Guard(own_position)` (`u0` anchor `(0,0)`, `u1` anchor `(10,0)`); `applied==4`.
   - Enqueue `order_stop(0, [u0,u1])`, step → both brain order `Idle`, acquired `None`; `applied==5`, `rejected==0`.
2. `world_rejects_malformed_orders_atomically_and_counts_rejections`:
   - World with `u0` (owner 0, mobile brain), `brainless` (owner 0, no brain), `e` (owner 1, default brain). First issue valid `order_move(0, [u0], far_dest)` and step → `u0` `MoveTo(far_dest)`, `applied==1`, `rejected==0`.
   - Enqueue in one tick: `order_stop(2, [u0])` (invalid player), `order_move(0, [], far_dest)` (empty units), `order_move(0, [e], far_dest)` (not owned), `order_move(0, [brainless], far_dest)` (no brain), `order_attack(0, [u0], u0)` (friendly/self target), `order_attack(0, [u0, brainless], e)` (mixed atomic rejection). Step once: `applied_commands==1`, `rejected_commands==6`, pending queue empty, `u0` still `MoveTo(far_dest)` (rejected commands mutated zero brain entries).
   - Enqueue valid `order_stop(0, [u0])` and step → `u0` `Idle`, `applied==2`, `rejected==6`, total `applied+rejected==8`.
3. `world_order_command_snapshot_json_hash_and_canonical_bytes`:
   - Build the exact 214-byte empty `World::new(42, 2, 100)` canonical bytes in-test (copy the established layout: empty arena/components/motions/physics/weapons, empty projectiles 12B, empty turrets/brains/lifecycles, empty debris 12B, empty death_events/vision, empty shroud dims/persist/vecs, empty partition, empty path_grid 9B, empty pathfinder 9B, tick 0 u64, seed 42 u64, `LogicRng::from_seed(42).state()` four u64 LE, treasuries `u32 len=2` + two `u32 100`, queue len + applied + rejected) and assert its length 214 and `World::new(42,2,100).hash_state() == xxhash64(0x4C43_2026_0001_0001, &empty_bytes)`.
   - Enqueue `order_move(0, vec![EntityId::new(5,6), EntityId::new(1,2)], FixedVec2::new(Fixed::from_raw(-7), Fixed::from_raw(98_304)))`; build expected bytes by replacing the 4-byte zero pending-queue length in `empty_bytes` with `u32 1` followed by the 33 command bytes `u8 3, u32 0, u32 2, u32 5, u32 6, u32 1, u32 2, i32 -7, i32 98_304` (expected total 214 - 4 + 4 + 33 = 247 bytes) and assert hash equals `xxhash64(0x4C43_2026_0001_0001, &expected)`.
   - Build hashes for single-command worlds from `World::new(42,2,100)` and assert pairwise distinct hashes across all appended variants and fields: `OrderMove` vs `OrderAttackMove` same args; Move with `target_x_raw` changed; Move with `target_y_raw` changed; Move with player changed (0 vs 1); Move with unit order swapped; Move with unit generation changed; `OrderAttack` target slot changed and target generation changed; `OrderStop` vs `OrderGuard`; also `GrantCredits`/`SpendCredits` hashes remain distinct from order hashes.
   - JSON roundtrip with all 7 command variants pending in one `World::new(42,2,100)` queue: `snap = world.to_snapshot()`, `bytes = serde_json::to_vec(&snap)`, `snap2: WorldSnapshot = serde_json::from_slice(&bytes)`, `restored = World::from_snapshot(&snap2)`; assert `restored.hash_state() == world.hash_state()`, `restored.to_snapshot() == snap`, `serde_json::to_vec(&restored.to_snapshot()) == bytes`, and `restored.pending_commands() == 7`. Also verify a JSON snapshot with only existing `GrantCredits`/`SpendCredits` pending commands still deserializes and restores at `format_version == 12` (compatibility).
4. `world_order_command_execution_and_snapshot_continuation_parity`:
   - 5×5 all-`Clear` `PathGrid`; one owner-0 unit at `path_cell_center((0,0))` = `(5,5)` with default mobile brain and `MotionState::new(LocomotorKind::BasicHuman, Vec::new()).map_err(|e| e.to_string())?`; partition inserted; snapshot with grid and empty pathfinder.
   - Enqueue `order_move(0, vec![unit], FixedVec2::new(Fixed::from_int(25), Fixed::from_int(5)))` (goal in cell `(2,0)`), step 4 ticks; assert brain order `MoveTo(dest)`, position moved east from `x_raw == 5 << 16` to `x_raw > 5 << 16` and `y_raw == 5 << 16` (straight east with BasicHuman), and pathfinding applied waypoints at least once.
   - At tick 4, JSON-snapshot/restore into `restored` (`World::from_snapshot`), assert equal hashes; step both worlds 80 further ticks asserting hash equality each tick. At the end (or during loop) assert the unit reached within `BRAIN_ARRIVAL_RADIUS` of `dest` while order was `MoveTo` and eventually transitioned to `BrainOrder::Idle` with `x_raw > 20 << 16`.
   - Stop effect on the same restored/original world after arrival: enqueue `order_move(0, vec![unit], FixedVec2::new(Fixed::from_int(45), Fixed::from_int(45)))`, step 5 ticks so the unit is mid-move with non-empty motion waypoints; enqueue `order_stop(0, vec![unit])`, step 1 tick; assert brain order `Idle`, `entity_motion(unit).waypoints().is_empty()`; step 30 more ticks and assert position changes between ticks until speed reaches 0 and then remains constant for the last 2 ticks (deceleration completes), while never reaching the cancelled second destination.

---

## 6. Machine gate expectations

After implementation and after any review fixes (orchestrator runs on the Linux host with `~/.cargo/bin` on PATH):
1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `python3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json` (68+1 = 69 Rust files checked; new `orders.rs` included)
4. `cargo test --workspace` (**>= 333 passed, 0 failed, 0 ignored**; 10 new tests; 323 prior unchanged)
5. `cargo test --workspace --release` (**333 passed, 0 failed, 0 ignored**)
6. `git diff --stat` touches only the 5 allowed paths in §Scope (plus spec card already committed); `crates/lc-sim/src/{brain,execution,world-snapshot}.*` unchanged; `SNAPSHOT_FORMAT_VERSION == 12`; existing tests unchanged; `LICENSE.md` diff empty; no forbidden trademarks.
7. (Optional/full CI on hosts where the Godot editor import and Python 3.12 baseline work) `python3 scripts/ci_phase0.py` — pass; on this Linux host the two pre-existing host-specific CI failures documented in HANDOFF (`Godot --import` editor-layout SIGABRT and Python 3.15 recursion-guard expectation) are unrelated to this pure `lc-sim` increment.
