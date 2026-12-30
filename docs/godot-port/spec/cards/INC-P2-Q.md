# Spec Card `INC-P2-Q` — Turning-Radius Steering Slowdown and Intermediate Waypoint Arrival Radius

- **id:** `INC-P2-Q`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat)
- **title:** Heading-alignment steering slowdown in `integrate_motion` and a widened intermediate-waypoint arrival radius
- **depends_on:** `INC-P2-E` (`LocomotorKind`, `LocomotorProfile`, `MotionState`, `MotionColumns`), `INC-P2-F` (`integrate_motion`, `MOTION_ARRIVAL_RADIUS`, `MotionColumns::advance_all`, World phase-6 wiring), `INC-P2-C` (`PathGrid`, path waypoints), `INC-P2-L` (`apply_brain_path_results` waypoint assignment), `INC-P2-P` (`SNAPSHOT_FORMAT_VERSION == 12`)
- **non-goals:** **no** changes to `SNAPSHOT_FORMAT_VERSION` (`12`), `WorldSnapshot`, `to_snapshot`, `from_snapshot`, `hash_state`, canonical bytes/lengths, or `step_tick` phase order; **no** new `World`/`MotionState`/`MotionColumns` fields or snapshot DTO changes; **no** change to `MotionState` invariants or `MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION`; **no** collision checks or `PathGrid` queries inside `integrate_motion`; **no** local-separation steering between units (`PLAN.md` §7.2 future work); **no** three-point turns/backing up; **no** per-locomotor behavior tables beyond the existing `min_speed`/`min_turn_speed` gates and the floor rule below; **no** edits to `BrainColumns`, `execution`, `TurretColumns`, weapons, projectiles, shroud, map loading, or any other sim subsystem; **no** edits to existing tests (`p2a..p2p`, `c3_damage_golden`, or existing unit tests in `motion.rs`); **no** camera rig or `ViewSync` work.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-sim/src/motion.rs` (**EDIT** — add public constants `MOTION_INTERMEDIATE_ARRIVAL_RADIUS_RAW`, `MOTION_INTERMEDIATE_ARRIVAL_RADIUS`, `MOTION_STEERING_SLOWDOWN_ANGLE_RAW`; add private `steering_speed_limit`; modify only the waypoint-pop loop and the desired-speed computation in `integrate_motion`; add 5 new unit tests at the end of the existing `#[cfg(test)] mod tests`; existing functions, signatures, snapshot DTOs, canonical bytes, and all existing test functions/assertions unchanged).
2. `crates/lc-sim/src/lib.rs` (**EDIT** — add the 3 new `motion` constants to the existing `pub use motion::{...}` re-export list; no other changes).
3. `crates/lc-sim/tests/p2q_steering.rs` (**NEW** — SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later`; 5 integration tests; zero `std::fs`).
4. `docs/godot-port/SIM_INVARIANTS.tsv` (**EDIT** — update only `mutated_in_tick_phase`, `ordering_rule` (if needed for exact wording), and `test_ids` cells of existing rows `SI-P2E-02`, `SI-P2E-03`, `SI-P2E-04`; NO new rows; preserve header, row order, 11 tab-separated columns, pure LF, trailing newline, and all existing `test_ids`).

## NEVER-EDIT / locked files

- `LICENSE.md`, `docs/godot-port/LOCKED_ORACLES.json`, `docs/godot-port/oracles/**`, `docs/godot-port/scenarios/**`, `docs/godot-port/BEHAVIOR_PARITY.tsv`, `docs/godot-port/spec/**` (except this already-committed card).
- `Cargo.toml`, `Cargo.lock`, `crates/lc-data/**`, `crates/lc-math/**`, `crates/lc-net/**`, `crates/lc-gdext/**`, `crates/lc-soak/**`.
- `crates/lc-sim/src/{brain,clock,combat,components,death,entity,execution,locomotor,map_load,partition,path_grid,path_ops,pathfinder,physics,projectile,shroud,turret,weapon,world}.rs`.
- All existing `crates/lc-sim/tests/p2a..p2p*.rs` and `crates/lc-sim/tests/c3_damage_golden.rs` (must remain unmodified and green).
- Existing unit tests in `crates/lc-sim/src/motion.rs` (must remain unmodified and green; only append new tests).
- `tools/**`, `scripts/**`, `godot/**`.

## Hard rules (machine gates enforce)

- **Subagents MUST NOT run `cargo`, `rustc`, `rustfmt`, `clippy`, `godot`, or `git`.** Orchestrator runs all builds, tests, formatting, and commits serially (Rule 2).
- Non-test code in `lc-sim`: zero floats (`f32`/`f64` tokens or float literals), zero `HashMap`/`HashSet`, zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`/`Instant`/`SystemTime`, zero `std::fs` (also forbidden in tests by Clippy `disallowed_methods`), zero `.unwrap()`/`.expect(`. Use `Result`/`Option` + `match`/`if let`/`?` (Rules 9–12).
- Avoid narrowing/raw `as` casts: use `i32::from`, `i64::from`, `i128::from`, `u128::from`, `u32::try_from`, `usize::try_from` with typed errors/fallbacks; in tests use `Fixed::from_raw(...)` / `to_raw()` and `Fixed::from_int(...)` as existing fixtures do. Clippy `-D warnings` must pass on all targets (watch `too_many_arguments`, `needless_borrow`, `unused_imports`, `identity_op`, `cast_possible_truncation` if enabled).
- Debug vs release equivalence: no overflow-prone arithmetic; use saturating/wrapping ops explicitly where needed; no side effects in `debug_assert!` (Rule 13).
- SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` at top of the new Rust file. Pure LF line endings, no trailing whitespace, `cargo fmt --all -- --check` clean. No `todo!()`/`unimplemented!()`/dummy success/paragraph excuse comments (Rules 6, 7, 28).
- Tests must not be tautological: assert exact raw fixture integers given in §6 (never computed by calling production helpers such as `steering_speed_limit` for expected values — call `integrate_motion` / `steering_speed_limit` only for the actual value); negative tests include a positive counter-case; tests return `Result<(), String>` and use `map_err(|e| e.to_string())?`; new tests contain no `std::fs`, no floats, no `.unwrap()`/`.expect(`. Do not weaken or delete any existing assertion.
- Determinism contract: the steering slowdown and pop radius are pure functions of existing `MotionState`, `EntityTransform`, and `LocomotorProfile` values; they add **zero** mutable state, zero RNG draws, zero snapshot/canonical bytes, and keep `SNAPSHOT_FORMAT_VERSION == 12`.

## Clean-room / spec references

- `PLAN.md` §7.2 (phase 6 motion integration: follow current path waypoints with locomotor turn-rate/speed/acceleration limits; local separation steering is future work outside this card).
- Clean-room motivation: `GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Locomotor.cpp` `moveTowardsPositionTreads` (lines ~1287–1299) modulates goal speed linearly with heading error over a 45-degree (`PI/4`) coefficient and `moveTowardsPositionWheels` (lines ~1435–1442) caps desired speed at a turn speed for larger heading errors. This card defines the **port's own** deterministic integer formulation (exact formula in §3), not an exact translation of those legacy functions.
- `crates/lc-sim/src/motion.rs`: `MOTION_ARRIVAL_RADIUS_RAW = 65_536` (1 world unit), `MOTION_ARRIVAL_RADIUS`, `braking_speed_limit`, `integrate_motion`, `MotionColumns::advance_all`.
- `crates/lc-sim/src/locomotor.rs`: `LOCOMOTOR_PROFILES` — only `LocomotorKind::Jet` has `min_speed > 0` (`98_304`); `LocomotorKind::Wheeled` has `min_speed == 0` and `min_turn_speed == 21_845`; the other five profiles have `min_speed == 0 && min_turn_speed == 0`.
- `crates/lc-math/src/angle.rs`: `Angle::shortest_delta_to -> i16` (exact 180-degree tie returns `-32_768`; `i16::unsigned_abs()` yields `u16` `32_768`), `Angle::advance_toward`, `Fixed` multiplication (half away from zero), `lc_math::atan2`, `cos`, `sin`.
- `crates/lc-sim/src/brain.rs`: `BRAIN_ARRIVAL_RADIUS_RAW == MOTION_ARRIVAL_RADIUS_RAW == 65_536` (1 unit) — unchanged; final destination precision still requires reaching within 1 unit in `BrainOrder::MoveTo` and execution sync.
- `REVIEW_RULES.md`: Rules 1, 2, 3, 5, 6, 7, 8, 9, 10, 12, 13, 14, 17, 18, 28, 29, 32, 40.

---

## 1. Constants in `crates/lc-sim/src/motion.rs` (public, re-exported from `lib.rs`)

```rust
/// Arrival radius for popping non-final (intermediate) waypoints: 2 world units in Q16.16.
pub const MOTION_INTERMEDIATE_ARRIVAL_RADIUS_RAW: i32 = 2 * MOTION_ARRIVAL_RADIUS_RAW; // 131_072
pub const MOTION_INTERMEDIATE_ARRIVAL_RADIUS: Fixed =
    Fixed::from_raw(MOTION_INTERMEDIATE_ARRIVAL_RADIUS_RAW);
/// Heading error at and beyond which the steering speed limit is zero: 45 degrees (8_192 binary angle units).
pub const MOTION_STEERING_SLOWDOWN_ANGLE_RAW: u16 = 8_192;
```

- `MOTION_ARRIVAL_RADIUS_RAW` stays `65_536`; `MOTION_INTERMEDIATE_ARRIVAL_RADIUS_RAW` is exactly `131_072`; `MOTION_STEERING_SLOWDOWN_ANGLE_RAW` is exactly `8_192`.
- Add all three names to the `pub use motion::{...}` list in `crates/lc-sim/src/lib.rs` (keep existing re-exports unchanged).

---

## 2. `integrate_motion` — intermediate waypoint pop loop (exact)

Replace only the existing front-waypoint pop loop (currently counting `pop_count` and removing from the front while `position.dist(front) <= MOTION_ARRIVAL_RADIUS`) with the following exact semantics:

```rust
while let Some(&front) = motion.waypoints.first() {
    let arrival = if motion.waypoints.len() >= 2 {
        MOTION_INTERMEDIATE_ARRIVAL_RADIUS
    } else {
        MOTION_ARRIVAL_RADIUS
    };
    if position.dist(front) <= arrival {
        let _ = motion.waypoints.remove(0);
    } else {
        break;
    }
}
```

- `position` is the **pre-move** transform position (`transform.position()` captured before any movement this tick). Each removal re-evaluates the remaining waypoint count: while at least two waypoints remain, the front waypoint is an intermediate waypoint and pops when `position.dist(front) <= 2` units (`<= MOTION_INTERMEDIATE_ARRIVAL_RADIUS`); when only one waypoint remains it is the final waypoint and pops only when `position.dist(front) <= 1` unit (`<= MOTION_ARRIVAL_RADIUS`). Boundary equality pops (`<=`).
- Consecutive front waypoints within their current radius all pop in the same tick before target selection, using the same pre-move `position`. Removing waypoints is FIFO (preserves order of remaining entries); max waypoint count (`256`) and `MotionState` validation are unchanged.
- If popping empties `motion.waypoints`, the existing no-waypoint branch runs unchanged (`desired_speed = min_speed`, yaw unchanged, `position += direction * current_speed` after speed update).
- Do not change the pop behavior when there is only one waypoint: single/final waypoints still use `MOTION_ARRIVAL_RADIUS` (1 unit), preserving `BRAIN_ARRIVAL_RADIUS` and exact-destination tests.

---

## 3. `integrate_motion` — heading-alignment steering slowdown (exact)

Add private helper (in `motion.rs`, not public):

```rust
/// Linear heading-alignment speed limit: `max_speed` at 0 error, tapering to `0` at
/// `MOTION_STEERING_SLOWDOWN_ANGLE_RAW` (45 degrees) and beyond.
fn steering_speed_limit(max_speed: Fixed, heading_error_raw: u16) -> Fixed {
    let remaining = i32::from(MOTION_STEERING_SLOWDOWN_ANGLE_RAW)
        .saturating_sub(i32::from(heading_error_raw))
        .max(0);
    let alignment = Fixed::from_raw(remaining.saturating_mul(8));
    max_speed * alignment
}
```

- `remaining` is in `0..=8192`; `remaining * 8` maps `8192 -> 65_536 == Fixed::ONE` and `0 -> 0`, producing Q16.16 alignment `(8192 - min(error, 8192)) / 8192` exactly. `max_speed * alignment` uses `Fixed` multiplication (half away from zero). At error `0` the result is exactly `max_speed`; at error `>= 8192` it is exactly `0`.

In the `Some(target)` branch of `integrate_motion`, change the desired-speed computation exactly to:

```rust
let delta = target - position;
let desired_yaw = atan2(delta.y, delta.x);
let can_turn = motion.current_speed >= profile.min_turn_speed;
if can_turn {
    yaw = yaw.advance_toward(desired_yaw, profile.effective_turn_rate(damaged).to_raw());
}
let limit = braking_speed_limit(profile.braking, position.dist(target));
let base_desired = limit.max(min_speed).min(max_speed);
if profile.min_speed == Fixed::ZERO && can_turn {
    let heading_error = yaw.shortest_delta_to(desired_yaw).unsigned_abs();
    let steering_limit = steering_speed_limit(max_speed, heading_error);
    let floor = if profile.min_turn_speed > min_speed {
        profile.min_turn_speed.min(max_speed)
    } else {
        min_speed
    };
    let steering_desired = steering_limit.max(floor).min(max_speed);
    base_desired.min(steering_desired)
} else {
    base_desired
}
```

Exact rules:

- `can_turn` is computed from the starting `motion.current_speed` (the same value the existing turn gate used) and gates both yaw rotation and steering slowdown; speed changes later in the tick do not affect `can_turn`.
- `heading_error` is computed from the **post-rotation `yaw`** (after `advance_toward` this tick) toward `desired_yaw`: `yaw.shortest_delta_to(desired_yaw).unsigned_abs()` gives `u16` in `0..=32_768` (for the `i16::MIN = -32_768` 180-degree tie the magnitude is `32_768`).
- Steering slowdown is applied **only** when `profile.min_speed == Fixed::ZERO && can_turn`. Consequently `LocomotorKind::Jet` (`min_speed = 98_304 > 0`) keeps its pre-change braking-distance-only desired speed exactly; `BasicHuman`, `Dozer`, `Heli`, `Infantry`, `Tank`, and `Wheeled` (all have `min_speed == 0`) apply steering slowdown once `current_speed >= min_turn_speed`.
- Floor rule: if `profile.min_turn_speed > min_speed`, the floor is `profile.min_turn_speed.min(max_speed)` (for `Wheeled`: `21_845`), so steering slowdown never forces a turning wheeled unit below its turning speed; otherwise the floor is `min_speed` (0 for the other five grounded/hover profiles), allowing them to brake to zero and pivot toward the waypoint. `steering_desired = max(steering_limit, floor).min(max_speed)` and final `desired_speed = min(base_desired, steering_desired)`.
- `base_desired` is the existing braking-distance-limited speed, still clamped to `[min_speed, max_speed]` (`max_speed = profile.effective_speed(damaged)`). Acceleration/braking speed movement, direction vector, saturating position update, transform writeback (preserving altitude), and return value remain exactly as in `INC-P2-F`. The `MotionState` invariant `0 <= current_speed <= max_speed_bound()` remains intact (current speed can still be above `desired_speed` and brakes by `profile.braking`).
- Wheeled below `min_turn_speed` (`can_turn == false`) is not slowed and not rotated (existing gate behavior): it continues accelerating along its current heading until speed reaches `min_turn_speed`.
- Zero new state, zero snapshot/canonical/hash changes, zero RNG draws.
- Known limitation (out of scope for this increment): a `min_turn_speed > 0` profile keeps its floor, so `Wheeled` has a minimum turning radius of about 2.6 world units (speed `21_845` raw / (turn rate `1_335` raw/tick * 2*pi)). A waypoint or destination lying inside that turning circle is not guaranteed to be captured within the 1-unit final arrival radius; tight-target pivoting, per-profile capture radii, or changing Brain/execution arrival tolerances are deferred to a future steering increment (changing the turn gate below `min_turn_speed` is explicitly excluded by the locked `INC-P2-F` turn-gate test).

---

## 4. `docs/godot-port/SIM_INVARIANTS.tsv` edits

No new rows (no new mutable fields; only existing `MotionColumns` fields change values under the new deterministic phase-6 integration rule). Update only existing rows (preserve 11 tab-separated columns, all existing `test_ids`, and header/order):
- `SI-P2E-02` (`MotionColumns.slots[i].state.current_speed`): extend `mutated_in_tick_phase` to note that Phase-6 `MotionColumns::advance_all`/`integrate_motion` applies the heading-alignment steering slowdown for `min_speed == 0 && current_speed >= min_turn_speed` (desired speed further capped by `steering_speed_limit = max_speed * ((8192 - min(heading_error, 8192)) / 8192)`, floored at `min_turn_speed.min(max_speed)` when `min_turn_speed > min_speed` else `min_speed`; heading error is post-rotation `yaw.shortest_delta_to(desired_yaw).unsigned_abs()`; Jet `min_speed > 0` unchanged); append new unit/integration test ids.
- `SI-P2E-03` (`MotionColumns.slots[i].state.waypoints`): replace the pop wording with: front waypoints pop in FIFO order using the pre-move position; while `waypoints.len() >= 2` the front is intermediate and pops when `position.dist(front) <= MOTION_INTERMEDIATE_ARRIVAL_RADIUS` (`2` units, raw `131_072`), while the single remaining final waypoint pops only when `position.dist(front) <= MOTION_ARRIVAL_RADIUS` (`1` unit, raw `65_536`); consecutive pops re-evaluate remaining length; append new test ids.
- `SI-P2E-04` (`World.motions`): note World phase-6 `self.motions.advance_all` now applies steering slowdown and the 2-unit intermediate pop radius (no snapshot/canonical/field/version change; `SNAPSHOT_FORMAT_VERSION` remains `12`; canonical byte lengths unchanged); append new integration test ids.

---

## 5. Required Tests (10 new: `253 -> 263`)

All new tests use exact raw integer fixtures listed below, no floats, no `std::fs`, no `.unwrap()`/`.expect(`. Existing `motion.rs` helper functions (`wp`, `transform_at`, `motion_with_speed`, `assert_transform`) may be reused; existing tests must not be modified. `Fixed::from_raw` / `to_raw()` / `Fixed::from_int` are used as in existing fixtures. Integration tests build v12 World snapshots (see §6 notes) with `World::new(seed, 2, 100).to_snapshot()`, all columns padded to `arena.slot_count()` where applicable, `snap.shroud = ShroudGrid::empty().to_snapshot()`, and empty/default `Pathfinder`/`PathGrid` where specified. Every new test name must be unique.

### Unit tests appended in `crates/lc-sim/src/motion.rs` (5 new)

1. `steering_speed_limit_constants_and_taper` (plain `#[test] fn ...()`, no `Result` needed):
   - Assert `MOTION_ARRIVAL_RADIUS_RAW == 65_536`, `MOTION_INTERMEDIATE_ARRIVAL_RADIUS_RAW == 131_072`, `MOTION_INTERMEDIATE_ARRIVAL_RADIUS == Fixed::from_raw(131_072)`, `MOTION_STEERING_SLOWDOWN_ANGLE_RAW == 8_192`.
   - Exact `steering_speed_limit(Fixed::from_raw(max), err).to_raw()` table:
     - `max = 96_119` (Tank): `err -> expected`: `0 -> 96_119`, `1 -> 96_107`, `2_048 -> 72_089`, `4_096 -> 48_060`, `6_144 -> 24_030`, `8_192 -> 0`, `8_193 -> 0`, `16_384 -> 0`, `32_768 -> 0`.
     - `max = 65_536` (Tank damaged): `0 -> 65_536`, `1 -> 65_528`, `2_048 -> 49_152`, `4_096 -> 32_768`, `6_144 -> 16_384`, `8_192 -> 0`.
     - `max = 148_548` (Wheeled): `0 -> 148_548`, `1 -> 148_530`, `2_048 -> 111_411`, `4_096 -> 74_274`, `6_144 -> 37_137`, `8_192 -> 0`.
   - Assert `steering_speed_limit(Fixed::ZERO, 0) == Fixed::ZERO`; assert non-increasing outputs across `[0, 1, 2, 1024, 2048, 4096, 6144, 8191, 8192, 9000, 32768]` for `max = 96_119` and at least 4 distinct outputs (non-degeneracy, Rule 29).

2. `integrate_motion_tank_steering_pivots_in_place_and_converges` (`-> Result<(), String>`):
   - Tank at `(0,0)`, altitude 0, yaw 0, speed 0, single waypoint `wp(0, 655_360)` (10 units north). Tick 1..=9: `integrate_motion(false, ...)` returns `false`, transform raw `(0, 0, 0, yaw = 850 * tick)` (`850, 1700, ..., 7650`), speed raw `0`, waypoint count `1` (pivots in place, does not orbit or drift).
   - Tick 10: returns `true`; transform raw `(2_479, 2_630, 0, 8_500)`; speed raw `3_614`; waypoint count `1`.
   - Tick 26: transform raw `(7_930, 613_701, 0, 18_346)`, speed raw `36_086`, waypoint count `1`; tick 27: returns `true`, transform raw `(2_544, 641_997, 0, 18_346)`, speed raw `28_804`, `waypoints().is_empty()` (final waypoint popped; no orbit).
   - Damaged Tank (`integrate_motion(true, ...)`) from `(0,0)` yaw 0 speed raw `80_000`, waypoint `wp(0, 655_360)`: after 1 tick transform raw `(72_607, 4_013, 0, 576)`, speed raw `72_718`, waypoint count `1`, returns `true`.
   - Non-damaged Tank from `(0,0)` yaw 0 speed raw `80_000`, same waypoint: after 1 tick transform raw `(72_476, 5_920, 0, 850)`, speed raw `72_718`, waypoint count `1`, returns `true`.

3. `integrate_motion_wheeled_min_turn_floor_and_low_speed_gate` (`-> Result<(), String>`):
   - Assert `LocomotorKind::Wheeled.profile().min_turn_speed.to_raw() == 21_845` and `min_speed.to_raw() == 0`; assert `LocomotorKind::Jet.profile().min_speed.to_raw() == 98_304`; assert for each `LocomotorKind` in `[BasicHuman, Dozer, Heli, Infantry, Tank]` that `min_speed.to_raw() == 0 && min_turn_speed.to_raw() == 0`.
   - Wheeled speed raw `21_844` (< min_turn_speed), yaw 0, waypoint `wp(0, 655_360)`: one tick returns `true`; transform raw `(29_854, 0, 0, 0)`, speed raw `29_854`, waypoint count `1` (steering and turning skipped while below min_turn_speed; legacy acceleration preserved).
   - Wheeled speed raw `30_000`, yaw 0, same waypoint: one tick returns `true`; transform raw `(21_666, 2_788, 0, 1_335)`, speed raw `21_845`, waypoint count `1` (steering slowdown floored at min_turn_speed while yaw advances 1_335).

4. `integrate_motion_intermediate_pop_radius_and_final_precision` (`-> Result<(), String>`):
   - Intermediate boundary/pop: Tank at `(0,0)` yaw 0 speed 0, waypoints `[wp(131_072, 0), wp(131_073, 0)]`: one tick returns `true`; remaining waypoints exactly `[wp(131_073, 0)]` (first popped at `<= 2` units, second is now final and stays); transform raw `(5_097, 0, 0, 0)`, speed raw `5_097`.
   - Intermediate non-pop at 2 units + 1 raw unit: same pose, waypoints `[wp(131_073, 0), wp(0, 655_360)]`: one tick returns `true`; remaining waypoints len `2`, front raw `(131_073, 0)`; transform raw `(5_097, 0, 0, 0)`, speed raw `5_097`.
   - Consecutive pops: same pose, waypoints `[wp(131_072, 0), wp(100_000, 0), wp(200_000, 0)]`: one tick returns `true`; remaining waypoints exactly `[wp(200_000, 0)]` (first and second popped as intermediate; third final remains); transform raw `(5_097, 0, 0, 0)`, speed raw `5_097`.
   - Final exact boundary: same pose, single waypoint `[wp(65_536, 0)]`: one tick returns `false`; waypoints empty; transform raw `(0, 0, 0, 0)`, speed raw `0`.
   - Final just outside 1 unit: same pose, single waypoint `[wp(65_537, 0)]`: one tick returns `true`; remaining `[wp(65_537, 0)]`; transform raw `(5_097, 0, 0, 0)`, speed raw `5_097`.
   - Final at 1.526 units (would be inside the 2-unit intermediate radius): same pose, single waypoint `[wp(100_000, 0)]`: one tick returns `true`; remaining len `1` with x raw `100_000` (final waypoint still uses 1-unit radius, not 2); transform raw `(5_097, 0, 0, 0)`, speed raw `5_097`.

5. `integrate_motion_jet_nonzero_min_speed_skips_steering` (`-> Result<(), String>`):
   - Jet at `(0,0)` yaw 0 speed raw `200_000`, waypoint `wp(0, 65_536_000)` (1000 units north, 90-degree heading error): one tick returns `true`; transform raw `(208_769, 17_052, 0, 850)`, speed raw `209_466` (accelerated by 9_466; no steering slowdown despite 90-degree error), waypoint count `1`.
   - Tank at `(0,0)` yaw 0 speed raw `80_000`, same waypoint `wp(0, 65_536_000)`: one tick returns `true`; transform raw `(72_476, 5_920, 0, 850)`, speed raw `72_718` (steering limit 0 at 90-degree error; brakes by 7_282), waypoint count `1`.

### Integration tests in `crates/lc-sim/tests/p2q_steering.rs` (5 new)

World-snapshot setup notes (matching `p2l_execution.rs` style): build `snap = World::new(seed, 2, 100).to_snapshot()`; populate `snap.entities`, `snap.components`, `snap.motions`, `snap.physics = PhysicsColumns::new().to_snapshot(&arena)`, `snap.weapons = WeaponColumns::new().to_snapshot(&arena)`, `snap.projectiles = ProjectileStore::new().to_snapshot()`, `snap.turrets = TurretColumns::new().to_snapshot(&arena)`, `snap.brains = brains.to_snapshot(&arena)`, `snap.lifecycles = LifecycleColumns::new().to_snapshot(&arena)`, `snap.vision = VisionColumns::new().to_snapshot(&arena)`, `snap.shroud = ShroudGrid::empty().to_snapshot()`, `snap.partition = partition.to_snapshot()`, `snap.path_grid = grid.to_snapshot()`, `snap.pathfinder = pathfinder.to_snapshot()`. Entity owner 0, health `DamageableState::new(Fixed::from_int(100), Fixed::from_int(100), ArmorId::ArmorDefault)`. Brain `BrainState::new(BrainConfig::default())` with `set_order(BrainOrder::MoveTo(dest))`. The wall map fixture is identical to `p2l_execution.rs`: 5x5 `PathGrid` all `PathTerrain::Clear` except Water at cells `(2,0)`, `(2,1)`, `(2,2)`; start cell `(0,1)` center raw `(327_680, 983_040)`; `exact_dest = vec2(3_145_728, 1_179_648)` (`48.0`, `18.0`, cell `(4,1)`). Assert `SNAPSHOT_FORMAT_VERSION == 12` in each setup. Exact tightened waypoints set by Phase 5 (`apply_brain_path_results`) are `[vec2(983_040, 2_293_760), vec2(2_293_760, 2_293_760), vec2(3_145_728, 1_179_648)]` (centers of cells `(1,3)` and `(3,3)` then exact destination replacing the goal-cell center).

1. `world_step_tick_tank_steering_routes_around_wall_and_reaches_exact_dest` (`-> Result<(), String>`):
   - Build wall World with one Tank entity (`MotionState::new(LocomotorKind::Tank, vec![])`, brain `MoveTo(exact_dest)`). Assert snapshot formation version `12`.
   - After 1 step (`world.step_tick(); world.tick() == 1`): transform raw `(327_680, 983_040)`, altitude 0, yaw `850`; motion speed raw `0`; waypoints len `3` with exact raw entries `[(983_040, 2_293_760), (2_293_760, 2_293_760), (3_145_728, 1_179_648)]` (steering slowdown pivots in place).
   - After 4 total steps (`world.step_ticks(3)`; `world.tick() == 4`): transform raw `(328_147, 983_198)`, yaw `3_400`; motion speed raw `493`; waypoints len `3`.
   - Loop up to 300 ticks (checking state before each `world.step_tick()`, same pattern as `p2l_execution.rs`): while order is not `BrainOrder::Idle`, assert entity's current path cell is never `(2,0)`, `(2,1)`, or `(2,2)` (water); set `saw_in_arrival_while_moveto = true` when order is `MoveTo(exact_dest)` and `is_within_radius_2d(pos, exact_dest, BRAIN_ARRIVAL_RADIUS)`; break when order is `Idle`.
   - Assert reached `Idle` within 300 ticks; order `Idle`; `entity_motion(unit).map(MotionState::waypoints) == Some([].as_slice())`; `saw_in_arrival_while_moveto` is `true`; final position satisfies `is_within_radius_2d(final_pos, exact_dest, BRAIN_ARRIVAL_RADIUS)` and `!is_within_radius_2d(final_pos, path_cell_center(PathCell { x: 4, y: 1 }), BRAIN_ARRIVAL_RADIUS)`.

2. `world_step_tick_wheeled_min_turn_floor_routes_around_wall` (`-> Result<(), String>`):
   - Same wall World with `LocomotorKind::Wheeled`. After 1 step: transform raw `(335_690, 983_040)`, yaw `0`, motion speed raw `8_010`, waypoints len `3` (below min_turn_speed 21_845: accelerates straight along yaw 0 without turning/slowing). After 2 steps: transform raw `(351_710, 983_040)`, yaw `0`, speed `16_020`. After 3 steps: transform raw `(375_740, 983_040)`, yaw `0`, speed `24_030`. After 4 steps: transform raw `(397_406, 985_828)`, yaw `1_335`, motion speed raw `21_845` (steering slowdown floored at min_turn_speed 21_845 while yaw advances 1_335).
   - Continue same 300-tick loop as test 1 asserting no water cell, final `Idle`, empty waypoints, `is_within_radius_2d(final_pos, exact_dest, BRAIN_ARRIVAL_RADIUS)` true, and not within 1 unit of cell `(4,1)` center.

3. `world_step_tick_tank_mid_turn_snapshot_continuation_parity` (`-> Result<(), String>`):
   - Build wall Tank World; `world.step_ticks(4)`; assert tick `4`, transform raw `(328_147, 983_198)`, yaw `3_400`, motion speed raw `493`, waypoints len `3`.
   - Capture `before_snap = world.to_snapshot()`; JSON-serialize `before_snap` with `serde_json::to_string`, deserialize `WorldSnapshot`, `World::from_snapshot`; assert `before_snap.format_version == 12`, parsed snapshot equals `before_snap`, restored `to_snapshot()` equals `before_snap`, and `restored.hash_state() == world.hash_state()`.
   - Run 120 ticks on both continuous and restored worlds (`step_tick()` each); assert `hash_state()` equal and `to_snapshot()` equal at every tick; assert both end at tick `124`, both brain order `Idle`, both motion waypoints empty, both final transforms equal and within `BRAIN_ARRIVAL_RADIUS` of `exact_dest`.
   - Serialize final snapshot JSON and parse back to assert stable roundtrip.

4. `world_step_tick_tank_180_degree_reversal_reaches_dest` (`-> Result<(), String>`):
   - Build World with one Tank at raw `(0,0)`, yaw `0`, `MotionState::new(LocomotorKind::Tank, vec![])`, brain `MoveTo(dest)` where `dest = vec2(-6_553_600, 0)` (100 units west), `PathGrid::empty()` (cell_count 0, so `sync_brain_path_requests` uses the direct-route branch setting one waypoint `[dest]`), empty `Pathfinder`.
   - Step 1..=5 ticks: after each tick, transform raw position `(0, 0)`, altitude `0`, yaw raw `64_686`, `63_836`, `62_986`, `62_136`, `61_286` respectively (turning clockwise in place at 850 angle units/tick with zero speed because steering limit is 0 while heading error >= 8192); motion speed raw `0`; waypoints len `1` equal `[dest]`; brain order remains `MoveTo(dest)`.
   - Loop up to 200 ticks (checking before each step) until brain order is `Idle`; assert reached `Idle` within 200 ticks; motion waypoints empty; final position within `BRAIN_ARRIVAL_RADIUS` of `dest`; final position x raw `< -5_897_728` (-90 units, proving it traveled west after turning); `entity_motion(unit)` present.

5. `world_step_tick_straight_tank_and_unaligned_jet_preserve_motion` (`-> Result<(), String>`):
   - Build World with two entities (no brains): Tank owner 0 at `(0,0)` yaw 0, `MotionState::with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![vec2(131_072, 0)])`; Jet owner 0 at raw `(20_000_000, 0)` yaw 0, `MotionState::with_speed(LocomotorKind::Jet, Fixed::from_raw(200_000), vec![vec2(20_000_000, 65_536_000)])` (waypoint 1000 units north of the Jet, 90-degree heading error). Partition and columns padded; assert snapshot version `12`.
   - After 1 step: Tank transform raw `(5_097, 0, 0, 0)`, motion speed raw `5_097`, waypoints len `1` equal `[vec2(131_072, 0)]` (straight behavior bit-identical to `INC-P2-F`); Jet transform raw `(20_208_769, 17_052, 0, 850)`, motion speed raw `209_466`, waypoints len `1` equal `[vec2(20_000_000, 65_536_000)]` (Jet `min_speed > 0` skips steering slowdown: accelerates 200_000 -> 209_466 while turning 850).
   - After 2 total steps: Tank transform raw `(15_291, 0, 0, 0)`, motion speed raw `10_194`, waypoints len `1` (unchanged from `INC-P2-F` straight-line expectations).

---

## 6. Machine gate expectations

Orchestrator runs after implementation and after any review fixes:
1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `py -3 scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json`
4. `cargo test --workspace` (**>= 263 passed, 0 failed, 0 ignored**, `c3_damage_golden` 84,305 oracle assertions)
5. `cargo test --workspace --release`
6. `py -3 scripts/ci_phase0.py` (`CI PHASE 0 PASSED (all self-contained checks green).`, 263/263, Godot E2E + PCK Phase 1 exit gate PASS)
7. `git diff --stat` touches only the 4 allowed paths in §Scope; `SNAPSHOT_FORMAT_VERSION == 12`; all existing `p2a..p2p` integration tests and existing `motion.rs` unit tests unchanged and green.
