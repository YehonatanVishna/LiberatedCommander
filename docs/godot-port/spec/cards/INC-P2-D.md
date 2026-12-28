# Spec Card `INC-P2-D` — Deterministic Formation Spread, Destination Adjustment, and Path Tightening

- **id:** `INC-P2-D`
- **phase:** Phase 2 (Core Sim, Movement, Pathing, Combat)
- **title:** Stateless deterministic path post-processing helpers in `lc-sim`: formation slot spread (`formation_slots`), nearest-passable destination adjustment (`adjust_destination`) mirroring the legacy counter-clockwise spiral, exact supercover grid line-of-sight (`line_of_sight`), and greedy string-pull path tightening (`tighten_path`) over the existing `PathGrid`/`PathCell`
- **depends_on:** `INC-P2-C` (`PathCell`, `PathGrid`, `PathGrid::is_ground_passable`, `PathGrid::in_bounds`, `Pathfinder`/`PathResult` for integration tests), `INC-P2-B`/`INC-P2-A` unchanged
- **non-goals:** No changes to `World`, `WorldSnapshot`, `SNAPSHOT_FORMAT_VERSION` (stays `4`), `Pathfinder`/`PathGrid`/`Entity`/`components`/`partition` files, locomotion, motion integrator, entity orders/brains, `PlayerCommand` variants, `SIM_INVARIANTS.tsv` rows (no persistent/mutable state is added — all functions are pure over `&PathGrid`/slices and return owned values), `lc-data` map loading, air/cliff surfaces, Godot/network.

## Scope & allowed files (STRICT — touch no other files)

1. `crates/lc-sim/src/path_ops.rs` (**new** — `MAX_ADJUSTMENT_CELL_COUNT`, `MAX_TIGHTEN_LOOKAHEAD`, `MAX_TIGHTEN_PATH_LEN`, `MAX_FORMATION_UNITS`, `PathOpsError`, private `quantize_direction`, `formation_slots`, `adjust_destination`, `line_of_sight`, `tighten_path`, `#[cfg(test)] mod tests` unit tests).
2. `crates/lc-sim/src/lib.rs` (**EDIT** — add `mod path_ops;` in alphabetical module order between `path_grid` and `pathfinder`, and re-export all nine new public items; keep every existing module/export intact).
3. `crates/lc-sim/tests/p2d_path_ops.rs` (**new** integration tests).

## NEVER-EDIT / locked files

- `crates/lc-sim/src/world.rs`, `path_grid.rs`, `pathfinder.rs`, `entity.rs`, `clock.rs`, `components.rs`, `partition.rs`, `combat.rs`; `crates/lc-math/**`, `crates/lc-data/**`, `crates/lc-net/**`, `crates/lc-gdext/**`, `crates/lc-soak/**`; all `Cargo.toml`/`Cargo.lock` (no new dependencies; `lc_math::Fixed`, `serde_json` dev-dep already available in `lc-sim`).
- `docs/godot-port/SIM_INVARIANTS.tsv` (not edited this increment: no persistent state, snapshot, or hash fields added), `docs/godot-port/LOCKED_ORACLES.json`, all hash-locked oracle files, `docs/godot-port/scenarios/**`, `docs/godot-port/spec/**` (except this card already committed), all other spec cards/oracles, `LICENSE.md`, `tools/**`, `scripts/**`, `godot/**`, existing tests `crates/lc-sim/tests/p2*.rs`.

## Hard rules (machine gates enforce)

- **Do NOT run `cargo`, `rustc`, or `git`.** Orchestrator runs all builds/tests/commits serially after you finish.
- Non-test code in `lc-sim`: zero floats (`f32`/`f64` tokens or float literals — no decimal points in numeric literals), zero `HashMap`/`HashSet`, zero `unsafe`, zero `Cell`/`RefCell`, zero `std::time`/`Instant`/`SystemTime`, zero `std::fs` (also forbidden in tests by Clippy `disallowed_methods`), zero `.unwrap()`/`.expect(` in non-test code. Use `Result`/`Option` + `match`/`if let`/`?` in non-test code. Prefer `.get()`/`.get_mut()` with explicit handling; any unchecked indexing must be provably in-bounds in the same function.
- Avoid narrowing `as` casts: use `i64::from`, `usize::try_from`, `u32::try_from`, `i32::try_from` with typed fallbacks or explicit error. Enum-to-integer casts are not needed in this module. Clippy `-D warnings` must be clean (watch `manual_unwrap_or`, `manual_div_ceil`, `needless_range_loop`, `redundant_closure`, `bool_to_int_with_if`, `comparison_chain`, `too_many_arguments`).
- Debug vs release must behave identically: compute all coordinate arithmetic in widened `i64`/`i128`; no unchecked `i32`/`u32` `+`/`-`/`*` that can overflow on untrusted `PathCell` coordinates or large `spacing`; use `checked_*`/`saturating_*` where needed. No panics on any input (including `i32::MIN`/`i32::MAX` coordinates, empty grids, huge slices).
- SPDX header `// SPDX-License-Identifier: GPL-3.0-or-later` at top of every new Rust file. Pure LF line endings, no trailing whitespace. `cargo fmt --all -- --check` clean.
- No `todo!()`/`unimplemented!()`/dummy success/paragraph excuse comments. Every private helper must be used (avoid `dead_code` warnings); all listed public items are re-exported from crate root.
- Tests must not be tautological: exact expected values are hand-computed in the card/table below (never built by calling the production function being tested); every negative/mutation test asserts a valid counter-test passes and that the input grid snapshot is unchanged where mutation is a risk. Tests return `Result<(), String>` or assert directly, use `?`/`map_err` and typed conversions; no `std::fs`; no floats.

## Clean-room / spec references

- `PLAN.md` §7.3 lines 308–315 (line 315): "Formation spread & destination adjustment: multi-unit move orders assign slot positions in a deterministic grid formation around target point (oriented perpendicular to group approach direction), then `adjust_destination` finds nearest passable cell within expanding spiral radius; final-waypoint `tightenPath` string-pulls with grid line-of-sight checks."
- `PLAN.md` §7.3 line 310: dynamic blockers stamp footprints onto path cells; `adjustDestination` handles local blocking.
- Legacy reference facts (re-check if citing): `Core/GameEngine/Include/GameLogic/Pathfinder/PathfindConstants.h` line 40 `MAX_ADJUSTMENT_CELL_COUNT = 400`; `Core/GameEngine/Source/GameLogic/AI/AIPathfind.cpp` lines 1639–1716 `Pathfinder::adjustDestination` expanding counter-clockwise spiral `right -> up -> left -> down` (directions `{1,0},{0,1},{-1,0},{0,-1}`, segment length starts at 1 and increments after up and down) with `limit = MAX_ADJUSTMENT_CELL_COUNT`; `AIPathfind.cpp` lines 4550–4623 `tightenPath`/`tightenPathCallback` line-of-sight callback over `iterateCellsAlongLine`. The Rust rules below (integer 8-way quantized directions, pure cell-space formation, exact supercover LOS with strict no-corner-cut, capped lookahead) are authoritative over legacy low-level details.
- `PORTING.md` §2 rule 6 / §3 rule 1: SAGE `(x, y)` ground plane, canonical little-endian integers; no floats/`Fixed` in these cell-space helpers; `PathCell` coordinates are integer grid cells.
- `REVIEW_RULES.md` Rule 3 (scope discipline), Rule 9 (zero floats), Rule 10 (no unordered collections/interior mutability), Rule 12 (panic-free sim), Rule 13 (debug/release equivalence), Rule 17 (`SIM_INVARIANTS.tsv` parity — no change needed because these helpers are stateless and add no persistent/mutable state), Rule 32 (snapshot/save contracts total — unaffected because no snapshot changes). Strict no-corner-cut and the 8-way quantization thresholds below are explicit intentional card decisions resolving ambiguity.

---

## 1. `crates/lc-sim/src/path_ops.rs` (exact public API & semantics)

```rust
// SPDX-License-Identifier: GPL-3.0-or-later
//! Stateless deterministic formation, destination-adjustment, and path-tightening helpers.
```

No external crate imports are required for non-test code beyond `crate::path_grid::{PathCell, PathGrid}`; no `serde` derives needed (no snapshots); all functions are pure (no mutation of `PathGrid`; `&PathGrid` inputs only).

### Constants

```rust
/// Legacy `PathfindConstants.h` MAX_ADJUSTMENT_CELL_COUNT = 400 spiral candidates after the center cell.
pub const MAX_ADJUSTMENT_CELL_COUNT: u32 = 400;
/// Maximum number of input path cells accepted for tightening; longer paths are returned unchanged.
pub const MAX_TIGHTEN_PATH_LEN: usize = 2_048;
/// Maximum forward index lookahead when string-pulling each anchor (cells).
pub const MAX_TIGHTEN_LOOKAHEAD: usize = 32;
/// Maximum number of formation slots that may be requested.
pub const MAX_FORMATION_UNITS: usize = 256;
```

### `PathOpsError`

```rust
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PathOpsError {
    TooManyUnits,
    ZeroSpacing,
}
```
- `Display` exact static messages: `TooManyUnits` → `"formation unit count exceeds maximum"`, `ZeroSpacing` → `"formation spacing must be positive"`; implement `std::error::Error`.

### `quantize_direction` (private)

```rust
/// Quantizes an approach delta to one of the 8 unit cell directions.
/// `(0,0)` falls back to `(1,0)` (East).
fn quantize_direction(approach: PathCell) -> (i64, i64)
```
Exact rules, computed with `i64`:
- `ax = i64::from(approach.x).abs()`, `ay = i64::from(approach.y).abs()` (`i64::from(i32::MIN).abs()` is exact, no overflow).
- `sx = if approach.x > 0 { 1 } else if approach.x < 0 { -1 } else { 0 }`; `sy` likewise.
- If `ax == 0 && ay == 0` → `(1, 0)`.
- Else if `ax == 0` → `(0, sy)`.
- Else if `ay == 0` → `(sx, 0)`.
- Else if `ax >= ay.saturating_mul(2)` → `(sx, 0)` (cardinal when dominant axis is at least twice the minor axis).
- Else if `ay >= ax.saturating_mul(2)` → `(0, sy)`.
- Else → `(sx, sy)` (diagonal).
- Required examples: `(0,0)->(1,0)`; `(5,0)->(1,0)`; `(-5,0)->(-1,0)`; `(0,-7)->(0,-1)`; `(2,1)->(1,0)` (cardinal boundary `2>=2*1`); `(1,2)->(0,1)`; `(3,2)->(1,1)` (diagonal); `(2,2)->(1,1)`; `(-3,2)->(-1,1)`; `(-3,-2)->(-1,-1)`; `(3,-2)->(1,-1)`; `(i32::MIN,0)->(-1,0)`; `(i32::MIN,i32::MAX)->(-1,1)`.

### `formation_slots`

```rust
pub fn formation_slots(
    target: PathCell,
    approach: PathCell,
    count: u32,
    spacing: u32,
) -> Result<Vec<PathCell>, PathOpsError>
```
Semantics: `approach` is the group's travel/approach direction (from group centroid toward the target point; only its 8-way quantized direction is used). `count` is the number of slots, `spacing` is cell spacing between adjacent slots along both formation axes.

Validation order (exact):
1. If `usize::try_from(count).unwrap_or(usize::MAX) > MAX_FORMATION_UNITS` (or `count > MAX_FORMATION_UNITS as u32`) → `Err(PathOpsError::TooManyUnits)`.
2. If `spacing == 0` → `Err(PathOpsError::ZeroSpacing)`.
3. If `count == 0` → `Ok(Vec::new())` (returns after spacing validation; `count == 0, spacing == 0` is `Err(ZeroSpacing)`).

For `count >= 1`:
- `(fx, fy) = quantize_direction(approach)` (each in `{-1,0,1}`).
- Perpendicular (left/CCW in +y-north cell space): `px = -fy`, `py = fx`.
- `cols` = smallest positive `u32` with `cols * cols >= count` (integer ceil-sqrt; values: `1->1,2->2,3->2,4->2,5->3,6->3,9->3,10->4,256->16`; loop uses saturating/checked arithmetic but result max 16 after cap validation).
- `rows = (count + cols - 1) / cols` (ceiling division; max 16).
- `lateral_span = i64::from(cols - 1) * i64::from(spacing)`.
- `depth_span = i64::from(rows - 1) * i64::from(spacing)`.
- Allocate `Vec::with_capacity(usize::try_from(count).unwrap_or(0))`; for each slot `i` in `0..count` in ascending order:
  - `row = i / cols`, `col = i % cols` (`u32`; row 0 = front rank, col 0 = lowest perpendicular coordinate).
  - `lateral = i64::from(col) * i64::from(spacing) - lateral_span / 2` (integer division floor since `lateral_span >= 0`; preserves exact adjacent spacing while allowing deterministic one-cell asymmetry for odd spans/even counts).
  - `depth = depth_span / 2 - i64::from(row) * i64::from(spacing)` (row 0 ahead of target along `(fx, fy)`; rear rows behind; preserves exact spacing).
  - `x64 = i64::from(target.x) + i64::from(fx) * depth + i64::from(px) * lateral`; `y64` likewise with `fy`, `py`.
  - Clamp to `i32` via `i32::try_from(x64).unwrap_or(if x64 < 0 { i32::MIN } else { i32::MAX })` (same for y; never panics, saturates near `i32` limits).
  - Push `PathCell { x, y }`.
- Partial last row is left-aligned (col 0 upward); no re-centering.
- Required exact fixtures:
  - `formation_slots((10,10), (1,0), 4, 2)` → `[(11,9),(11,11),(9,9),(9,11)]`.
  - `formation_slots((5,5), (-1,-1), 5, 2)` → `[(2,6),(4,4),(6,2),(4,8),(6,6)]`.
  - `formation_slots((5,5), (1,0), 3, 1)` → `[(5,5),(5,6),(4,5)]`.
  - `formation_slots((5,5), (1,0), 2, 3)` → `[(5,4),(5,7)]`.
  - `formation_slots((i32::MAX, i32::MIN), (1,0), 2, 2)` → `[(i32::MAX, i32::MIN), (i32::MAX, i32::MIN + 1)]` (clamped).
  - `formation_slots(target, dir, 1, spacing)` → `[target]` for any valid direction/spacing.
  - `formation_slots(target, dir, 0, 1)` → `Ok([])`; `count 257` → `Err(TooManyUnits)` even if `spacing == 0`; `count 0, spacing 0` → `Err(ZeroSpacing)`; `count 256, spacing 1` → `Ok` with len 256; repeated calls identical.

### `adjust_destination`

```rust
pub fn adjust_destination(grid: &PathGrid, desired: PathCell) -> Option<PathCell>
```
Semantics: returns `desired` if `grid.is_ground_passable(desired)`; otherwise searches an expanding counter-clockwise square spiral around `desired` and returns the first ground-passable (in-bounds, terrain `Clear`, blocker count 0) cell, examining at most `MAX_ADJUSTMENT_CELL_COUNT = 400` spiral positions after the center. Returns `None` if no passable cell is found within that limit (including empty grids and far out-of-bounds `desired`). Does not mutate `grid`, does not require/rebuild zones, and works on dirty grids (uses `is_ground_passable` only).

Exact spiral algorithm:
- Let `(cx, cy) = (i64::from(desired.x), i64::from(desired.y))`.
- Check center first: if `grid.is_ground_passable(desired)` → `Some(desired)` (does not consume the 400 budget).
- Otherwise iterate the legacy spiral:
  - `directions = [(1,0), (0,1), (-1,0), (0,-1)]` (right, up, left, down in cell coordinates where +y is up).
  - `segment_length: i64 = 1`; `checked: u32 = 0`.
  - Loop over `dir in 0..4`; repeat `segment_length` times:
    - If `checked >= MAX_ADJUSTMENT_CELL_COUNT` → return `None`.
    - `cx += dir.x; cy += dir.y; checked += 1;`
    - Convert candidate safely: if `cx`/`cy` fit in `i32`, build `PathCell`; call `grid.is_ground_passable(candidate)`; if true → return `Some(candidate)`. If `i32::try_from` fails, skip (cannot be in bounds).
  - After each direction, if `dir == 1 || dir == 3` (after up and after down), `segment_length += 1`.
- Spiral cell order (offsets from desired): 1 `(1,0)`, 2 `(1,1)`, 3 `(0,1)`, 4 `(-1,1)`, 5 `(-1,0)`, 6 `(-1,-1)`, 7 `(0,-1)`, 8 `(1,-1)`, 9 `(2,-1)`, 10 `(2,0)`, 11 `(2,1)`, 12 `(2,2)`, ..., 400th offset `(-10,+10)`, 401st offset `(-10,+9)` (never examined).
- Boundary facts required by tests: on a 21×21 grid of all `Water` except one `Clear` cell at desired `(10,10)` offset 400 → `(0,20)`, `adjust_destination` returns `Some((0,20))`; if the only `Clear` cell is the 401st offset cell `(0,19)` → returns `None`. Exact tie/order test: 11×11 all `Water` with `Clear` at `(4,6)` (offset 4) and `(4,5)` (offset 5) and desired `(5,5)` → returns `Some((4,6))`; with only `(4,5)` `Clear` → `Some((4,5))`; with `Clear` at `(0,20)` and `(0,19)` on the 21×21 fixture → `Some((0,20))`.
- Exact first-12 offset coordinate list for desired `(5,5)`: `(6,5),(6,6),(5,6),(4,6),(4,5),(4,4),(5,4),(6,4),(7,4),(7,5),(7,6),(7,7)`.
- Out-of-bounds start fact: 3×3 all `Clear`, desired `(4,1)` → spiral reaches in-bounds cell offset 17 `(-2,+1)` = `(2,2)` first → `Some((2,2))`.
- Blocker fact: 3×3 all `Clear` with blocker stamp on `(1,1)` (dirty zones) and desired `(1,1)` → `Some((2,1))` (offset 1); grid snapshot unchanged before/after all calls.
- Extreme fact: desired `(i32::MAX, i32::MIN)` on 3×3 grid → `None` without overflow/panic; empty grid `PathGrid::empty()` with desired `(0,0)` → `None`.

### `line_of_sight`

```rust
pub fn line_of_sight(grid: &PathGrid, from: PathCell, to: PathCell) -> bool
```
Semantics: exact deterministic supercover grid line-of-sight between cell centers using strict no-corner-cut rules; true iff the line may legally be traversed (all touched cells ground-passable and every exact-corner crossing has both orthogonal side cells ground-passable). Pure; no zone dependency; does not mutate.

Exact algorithm:
1. If `from == to`: return `grid.is_ground_passable(from)`.
2. If `!grid.is_ground_passable(from) || !grid.is_ground_passable(to)` → `false` (this also rejects out-of-bounds endpoints).
3. Let `dx = i64::from(to.x) - i64::from(from.x)`, `dy = i64::from(to.y) - i64::from(from.y)`; `adx = dx.abs()`, `ady = dy.abs()` (`dx` is at most 511 in-bounds; `abs()` on i64 safe); `sx = sign(dx)` (`1`/`-1`/`0`), `sy = sign(dy)`.
4. `cx = i64::from(from.x)`, `cy = i64::from(from.y)`, `ix: i64 = 0`, `iy: i64 = 0`.
5. While `ix < adx || iy < ady`:
   - Vertical boundary crossing parameter numerator `tx_num = 2 * ix + 1` (valid only if `ix < adx`) and horizontal `ty_num = 2 * iy + 1` (valid only if `iy < ady`). Compare fractions `tx = tx_num / (2*adx)` and `ty = ty_num / (2*ady)` using `i128` cross-products `tx_num * ady` vs `ty_num * adx` (i.e., compare `tx_num * i128::from(ady)` with `ty_num * i128::from(adx)`).
   - Case both axes remain and products are equal (exact corner crossing):
     - Require `passable(cx + sx, cy)` AND `passable(cx, cy + sy)` (both orthogonal side cells ground-passable); if either fails → `false`.
     - Then `cx += sx; cy += sy; ix += 1; iy += 1;` require `passable(cx, cy)`; if false → `false`.
   - Else if `ix < adx` and (`iy >= ady` or x-crossing product < y-crossing product):
     - `cx += sx; ix += 1;` require `passable(cx, cy)` else `false`.
   - Else:
     - `cy += sy; iy += 1;` require `passable(cx, cy)` else `false`.
   - `passable(x, y)` helper: convert `x`/`y` to `i32` via `i32::try_from` (out of range → not passable) then `grid.is_ground_passable(PathCell)`.
6. Return `true`. Loop strictly progresses `ix` or `iy` each iteration (≤ `adx + ady` iterations; bounded by grid bounds ≤ 1022).
- Required facts: on open 4×2 grid, `line_of_sight((0,0),(3,1)) == true`; blocking `(1,1)` (an exact-corner side cell) makes it `false`; on open 2×2 `(0,0)->(1,1)` true, blocking `(1,0)` or `(0,1)` makes it false; on 3×2 open, `(0,0)->(2,1)` true, blocking `(1,0)` or `(1,1)` makes it false while blocking `(2,0)` keeps it `true`; on open 4×4 `(0,0)->(3,3)` true, blocking any of `(1,0),(0,1),(1,1),(2,1),(1,2)` makes it false; same-cell passable true / Water false; out-of-bounds endpoints false; blocked endpoint false; straight row/col line blocked by middle Water/blocker false; symmetric results for reversed endpoints on the above fixtures; grid snapshot unchanged.

### `tighten_path`

```rust
pub fn tighten_path(grid: &PathGrid, path: &[PathCell]) -> Vec<PathCell>
```
Semantics: greedy farthest-visible string-pull with bounded lookahead and strict supercover `line_of_sight`; never panics; deterministic; pure; output is always a subsequence of `path` (by index) preserving first/last cells.

Exact algorithm:
1. If `path.len() <= 2 || path.len() > MAX_TIGHTEN_PATH_LEN` → return `path.to_vec()` (unchanged; this check happens before passability validation, so `len == 2` with blocked cells or `len > 2048` returns clone).
2. If any cell in `path` has `!grid.is_ground_passable(cell)` → return `path.to_vec()` (unchanged; covers out-of-bounds/Water/Cliff/Impassable/blocked cells).
3. Otherwise: `let mut out = Vec::new(); out.push(path[0]); let mut anchor: usize = 0;`
   - While `anchor + 1 < path.len()`:
     - `let limit = (anchor + MAX_TIGHTEN_LOOKAHEAD).min(path.len() - 1);` (integer addition bounded: anchor < 2048, lookahead 32, no overflow).
     - `let mut chosen = anchor + 1;`
     - For `k` scanning downward from `limit` to `anchor + 1` inclusive (first visible wins): if `line_of_sight(grid, path[anchor], path[k])` is true → set `chosen = k; break;`.
     - Push `path[chosen]`; set `anchor = chosen` (strict progress: chosen >= anchor+1 so loop terminates in ≤ path.len()-1 iterations).
4. Return `out`.
- Guarantees for valid inputs: `out.first() == path.first()`, `out.last() == path.last()`, `out.len() <= path.len()`, `out.len() >= 2` for `path.len() >= 2`, each output cell is ground-passable. Whenever a pair was selected by a successful `line_of_sight` test, that consecutive output pair is line-of-sight clear by construction; only a fallback `chosen = anchor + 1` pair may be non-LOS (for `Pathfinder`-derived paths whose adjacent steps satisfy the corner rule, fallback adjacent pairs are also LOS-clear; for arbitrary passable slices with non-adjacent or corner-blocked entries, a fallback pair may be non-LOS).
- Required exact fixtures:
  - Open 12×3 all `Clear`, path `(0,1),(1,1),...,(11,1)` (12 cells) → `[(0,1),(11,1)]`.
  - Open 40×1 all `Clear`, path `(0,0)..(39,0)` (40 cells) → `[(0,0),(32,0),(39,0)]` (proves lookahead cap interaction: first jump capped at index 32, then remaining 7).
  - Wall fixture: 7×5 all `Clear` with blockers stamped `(3,0)-(3,3)` (wall column x=3 rows 0..=3, gap row y=4); input path `[(0,2),(1,2),(2,2),(2,3),(2,4),(3,4),(4,4),(4,3),(4,2),(5,2)]` (all passable and orthogonally adjacent) → `[(0,2),(3,4),(4,4),(5,2)]` (exact output; demonstrates supercover corner-cut rejection near the wall corner forcing the `(4,4)` waypoint).
  - Empty path `[]` → `[]`; single `[a]` → `[a]`; two `[a,b]` → `[a,b]` (even if blocked).
  - Invalid: path of length 3 with a Water cell or blocker or out-of-bounds cell → returned exactly unchanged (`assert_eq!`, and `assert_ne!` vs a shortened counter-path).
  - Length boundary: on 1×1 `Clear` grid, `vec![PathCell{x:0,y:0}; MAX_TIGHTEN_PATH_LEN]` (2048 cells) returns a strictly shorter tightened vector (`out.len() < 2048`, starts/ends `(0,0)`), while `vec![...; MAX_TIGHTEN_PATH_LEN + 1]` (2049 cells) returns the exact clone of length 2049. (Check algorithm output for repeated cells: jumps 32 indices at a time while possible, so shorter than 2048.)
  - Subsequence check helper: map each chosen output cell to its index in input? Duplicate cells make naive lookup ambiguous; use the fixture paths with distinct cells for subsequence checks (starter fixtures).
- Non-tautological counter-tests: on the wall fixture, verify `line_of_sight(grid, (0,2), (5,2)) == false` (no naive straight collapse) and `line_of_sight(grid, (0,2), (3,4)) == true`, `line_of_sight(grid, (3,4), (4,4)) == true`, `line_of_sight(grid, (4,4), (5,2)) == true`; assert `tighten_path` output on wall fixture differs from input and has len 4 (`assert_ne!`).

## 2. `crates/lc-sim/src/lib.rs` edits

Add `mod path_ops;` in alphabetical order between `mod path_grid;` and `mod pathfinder;`.
Re-export exactly:
```rust
pub use path_ops::{
    MAX_ADJUSTMENT_CELL_COUNT, MAX_FORMATION_UNITS, MAX_TIGHTEN_LOOKAHEAD,
    MAX_TIGHTEN_PATH_LEN, PathOpsError, adjust_destination, formation_slots,
    line_of_sight, tighten_path,
};
```
Keep all existing re-exports unchanged. (No `world.rs`/snapshot/hash changes; `SNAPSHOT_FORMAT_VERSION` stays `4`.)

## 3. `SIM_INVARIANTS.tsv`

No edits. This increment introduces only stateless pure functions over `&PathGrid`/slices; no new persistent/mutable `World` or component fields, no snapshot or hash bytes. State this in the implementation summary; do not touch the file.

## 4. Required tests (exact names)

All tests use typed assertions and `Result<(), String>` where convenient (`map_err(|e| e.to_string())?`), no `std::fs`, no floats, no `.unwrap()`/`.expect(` in non-test code (tests may use explicit `match`/`assert`/`?`; avoid Clippy warnings). Every negative test asserts a valid counter-test passes. Test grids are built via `PathGrid::new` + `stamp_blocker_rect`.

### Unit tests in `crates/lc-sim/src/path_ops.rs` (`#[cfg(test)] mod tests`)

1. `path_ops_constants_and_direction_quantization`:
   - Assert `MAX_ADJUSTMENT_CELL_COUNT == 400`, `MAX_TIGHTEN_PATH_LEN == 2_048`, `MAX_TIGHTEN_LOOKAHEAD == 32`, `MAX_FORMATION_UNITS == 256`.
   - Assert exact `Display` strings for `PathOpsError::TooManyUnits` and `ZeroSpacing`, and `std::error::Error` is implemented (e.g., `let _: &dyn std::error::Error = &PathOpsError::ZeroSpacing;`).
   - Assert every `quantize_direction` example from section 1 (including negative values, `(2,1)`, `(3,2)`, `i32::MIN`, `(i32::MIN, i32::MAX)`), and that `(0,0)` and `(0,0)` only fallback to `(1,0)`.
2. `formation_slots_centered_spread_and_validation`:
   - Assert every exact fixture in the `formation_slots` section (`4@(10,10) E spacing2`, `5@(5,5) SW spacing2`, `3@(5,5) E spacing1`, `2@(5,5) E spacing3`, clamp fixture, count 1, count 0 valid empty, cap 256 positive len 256 and 257 error, spacing 0 error, error priority count 257 + spacing 0 → TooManyUnits, count 0 + spacing 0 → ZeroSpacing, repeat determinism).
   - Additional orientation property tests: for all 8 quantized directions with count 4 spacing 2 on target `(0,0)`, assert exact independently hand-computed expected vectors: East `[(1,-1),(1,1),(-1,-1),(-1,1)]`; North `[(1,1),(-1,1),(1,-1),(-1,-1)]`; West `[(-1,1),(-1,-1),(1,1),(1,-1)]`; South `[(-1,-1),(1,-1),(-1,1),(1,1)]`; NorthEast `[(2,0),(0,2),(0,-2),(-2,0)]`; NorthWest `[(0,2),(-2,0),(2,0),(0,-2)]`; SouthWest `[(-2,0),(0,-2),(0,2),(2,0)]`; SouthEast `[(0,-2),(2,0),(-2,0),(0,2)]`; assert all 4 slots distinct for these fixtures and symmetry about target for even spans.
3. `adjust_destination_spiral_order_and_bounds`:
   - Assert every exact fact/boundary fixture in the `adjust_destination` section: passable center returns itself; 11×11 all-Water center-blocked tie tests; 21×21 400th/401st boundary tests; 3×3 out-of-bounds desired `(4,1)` → `(2,2)`; blocker center test; empty grid None; 3×3 extreme `i32` None. Verify exact spiral order with pairwise priority fixtures: for every `i` in `1..=11`, build an 11×11 all-Water grid with `Clear` at exactly offset `i` and offset `i+1` (relative to center `(5,5)`) and assert `adjust_destination` returns `(5,5) + offset_i` (proves offset `i` is examined before `i+1`, not just reachable); also verify the full explicit first-12 coordinate list from section 1 by making only each single offset Clear and asserting the returned coordinate equals the listed one. Assert grid snapshot unchanged before/after for the dirty blocker test and a Water/dirty fixture.
4. `line_of_sight_supercover_and_corner_rules`:
   - Assert every exact fact/fixture in the `line_of_sight` section: same-cell, out-of-bounds, endpoints blocked/Water, straight row/col clear/blocked, exact-corner 2×2 and 4×2/3×2/4×4 fixtures, corner side-cell blocks, non-corner cell block that is off-line stays clear `(2,0)` for `(0,0)->(2,1)`, symmetry checks, dirty-grid (blocker stamp) works without rebuild, blocker counts treated as impassable, grid unchanged.
5. `tighten_path_string_pull_rules`:
   - Assert every exact fixture in the `tighten_path` section: open 12×3 → endpoints; 40×1 → `[(0,0),(32,0),(39,0)]`; wall fixture → `[(0,2),(3,4),(4,4),(5,2)]` plus LOS checks and `assert_ne!`; empty/single/two-cell unchanged; invalid (Water/blocker/out-of-bounds) unchanged; length boundary 2048 accepted/shorter vs 2049 clone; valid path with 3+ cells and blockers where not every straight line is visible; grid snapshot unchanged.

### Integration tests in `crates/lc-sim/tests/p2d_path_ops.rs`

6. `p2d_formation_and_adjust_destination_on_blocked_grid`:
   - Build a 24×24 grid: all `Clear` except Water rect `x=0..=2, y=0..=23` and single-cell blockers stamped at `(10,10)`, `(12,8)`, `(8,8)` (zones dirty). Call `formation_slots((10,10), (1,0), 9, 2)` → `Ok(slots)` with 9 cells; assert slots exact `[(12,8),(12,10),(12,12),(10,8),(10,10),(10,12),(8,8),(8,10),(8,12)]`. For each slot call `adjust_destination(&grid, slot)`: assert every adjusted cell is `Some(cell)` and `grid.is_ground_passable(cell)`; assert exact adjustments for the three blocked slots: slot index 0 `(12,8)` → `(13,8)` (spiral offset 1), slot index 4 `(10,10)` → `(11,10)`, slot index 6 `(8,8)` → `(9,8)`; the other six slots are unblocked and return themselves. Assert grid snapshot unchanged before/after all calls.
   - Also test 256 slots on an all-Clear 64×64 grid with a single blocker at center `(32,32)` as target: `formation_slots((32,32), (0,1), 256, 1)` len 256; every slot adjusts to `Some` passable cell; grid snapshot unchanged.
7. `p2d_tighten_path_from_pathfinder_result`:
   - Build an 8×8 all-`Clear` grid; stamp blocker wall column `x=4, y=0..=3` (rect `(4,0)-(4,3)`; gap at `y>=4`). Enqueue `PathRequest { unit_id: EntityId::new(0,1), start: PathCell{x:0,y:2}, goal: PathCell{x:7,y:2} }` on a fresh `Pathfinder`; call `process_tick(&mut grid, 1_000)` once → assert `Ok(used)` with `used > 0`, idle afterwards, result for unit `(0,1)` is `Some(result)` with `PathOutcome::Found`, `result.path.first() == Some(&start)`, `last == Some(&goal)`, `result.path.len() > 2`. (`process_tick` calls `ensure_zones`, legitimately clearing `zones_dirty`; take the "unchanged grid" baseline snapshot immediately after `process_tick` returns and before calling the pure helpers.) `original = result.path.clone(); let tightened = tighten_path(&grid, &original);` assert first/last preserved, `tightened.len() < original.len()`, every cell ground-passable, every consecutive tightened pair has `line_of_sight(&grid, a, b) == true`, and `line_of_sight(&grid, start, goal) == false` (wall forces at least one retained intermediate waypoint; assert `tightened.len() >= 3`). Also check `tighten_path` on an open staircase path `[(0,0),(1,0),(1,1),(2,1),(2,2),(3,2)]` on a 4×3 all-Clear grid returns `[(0,0),(3,2)]`, and verify `tighten_path` then `line_of_sight` around the corner-cut wall fixture from the unit test where the naive diagonal `(3,4)->(5,2)` is blocked by the wall corner and `(4,4)` must be retained (use 7×5 wall grid as in unit fixture; assert output exact `[(0,2),(3,4),(4,4),(5,2)]`). Assert the grid snapshot equals that post-`process_tick` baseline after all pure helper calls.

## 5. Machine gate expectations

- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (all existing 121 tests plus new tests pass, 0 ignored/0 failed), `scripts/review_guard.py --locked-manifest docs/godot-port/LOCKED_ORACLES.json` OK.
- `crates/lc-sim/src/world.rs` untouched (`SNAPSHOT_FORMAT_VERSION == 4`); p2a/p2b/p2c tests unchanged and pass.
- `lc-soak` debug/release hash-trace unchanged; `lc-gdext` builds; Godot E2E and Phase 1 PCK gate remain green (no world format changes).
- Full `py -3 scripts/ci_phase0.py` green with `cargo_tests_passed` increased by all new tests and 0 ignored/skipped.
