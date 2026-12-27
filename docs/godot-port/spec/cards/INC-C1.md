# Spec Card `INC-C1` — `lc-math` Spatial Vectors, Exact `isqrt`, Sine/Cosine LUT & CORDIC `atan2` (Canary 1)

## Scope & allowed files (STRICT — touch no other files)
- `crates/lc-math/src/vector.rs` (new: `FixedVec2`)
- `crates/lc-math/src/isqrt.rs` (new: `isqrt_u128`, `isqrt_u64`)
- `crates/lc-math/src/trig.rs` (new: `sin`, `cos`, `atan2` — imports `crate::trig_table::{SIN_Q16_TABLE, ATAN_CORDIC_ANGLES}`)
- `crates/lc-math/src/lib.rs` (ONLY add `mod isqrt; mod trig; mod trig_table; mod vector;` and `pub use isqrt::{isqrt_u128, isqrt_u64}; pub use trig::{atan2, cos, sin}; pub use vector::FixedVec2;` — preserve every existing line/attribute/re-export untouched)
- `crates/lc-math/tests/c1_golden.rs` (new integration test reading golden vectors via `include_str!("../../../docs/godot-port/oracles/inc_c1_vectors.txt")` — tests crate-root exports directly!)

## NEVER-EDIT (hash-locked in `docs/godot-port/LOCKED_ORACLES.json`, verified by `review_guard` + tests)
- `crates/lc-math/src/trig_table.rs` (already committed in the `spec-oracle` commit; provides `pub(crate) const SIN_Q16_TABLE: [i32; 257]` and `pub(crate) const ATAN_CORDIC_ANGLES: [i64; 16]` — do not edit, do not recreate)
- `docs/godot-port/oracles/inc_c1_vectors.txt`, `docs/godot-port/oracles/inc_c1_meta.json`
- `tools/asset_gen/godot_port/gen_c1_oracles.py`
- Do NOT modify `fixed.rs`, `angle.rs`, `hash.rs`, `rng.rs`, or any crate `Cargo.toml` (no new dependencies!).

## Hard rules (enforced by `review_guard.py` and Clippy)
- Pure Rust std/core only, zero floats (`f32`/`f64`/float literals forbidden in non-test code), zero `HashMap`/`HashSet`, zero `unsafe`, zero `std::fs`/`std::time`/threads, zero `.unwrap()`/`.expect()` — **including tests** (`lc-math/src/lib.rs` denies `clippy::unwrap_used`/`expect_used` unconditionally!). In tests return `Result<(), String>` and use `.map_err(|e| format!(...))?` or `match`.
- Arithmetic shift right `>>` on signed `i64`/`i128` in Rust and Python both floor toward `-∞` — use `>>` as specified. Never use `as u8`/`as u16` truncation where a checked conversion is needed except explicit angle wrap `as u16` stated below.
- Do NOT run `cargo` or `git` (orchestrator runs all builds/tests serially). Write complete compiling code on first pass and double-check borrow/move/operator precedence (`<<`/`>>` bind looser than `+`/`-` in Rust — **always parenthesize shifts**, e.g. `(x >> i)` not `x + y >> i` which parses as `(x + y) >> i` or fails type check!). In Rust `<<`/`>>` precedence: arithmetic `+`/`-` bind TIGHTER than `<<`/`>>` — so `x + (y >> i)` MUST have explicit parentheses around `(y >> i)`.

## Locked exact algorithms (Python reference in `gen_c1_oracles.py` is bit-exact ground truth)

### 1. `isqrt.rs`
- `pub const fn isqrt_u128(n: u128) -> u128`: exact `floor(sqrt(n))` for ALL `u128` values (`0` through `u128::MAX`) using **fixed 64 iterations** (constant iteration count — no input-dependent loops, no division):
  - `let mut rem = n; let mut root: u128 = 0; let mut bit: u128 = 1u128 << 126;`
  - Loop `i` in `0..64`:
    - `let cand = root + bit;` (note `root` max `< 2^64` so `root + bit` never overflows `u128` — verify bound: root ≤ `2^64` and bit ≤ `2^126` sum `< 2^127` always fits `u128`).
    - If `rem >= cand`: `rem -= cand; root = (root >> 1) + bit;` else `root >>= 1;`
    - `bit >>= 2;`
  - Return `root`. (Verified against Python `math.isqrt` on 200,000 random `u128` values + all power-of-two boundaries — exact.)
- `pub const fn isqrt_u64(n: u64) -> u64`: `isqrt_u128(n as u128) as u64` (`sqrt(u64::MAX) = 2^32 - 1` fits `u64` exactly).

### 2. `trig.rs` — `sin`, `cos`
- `pub fn sin(angle: Angle) -> Fixed` (raw Q16.16 output in `[-65536, 65536]`, never saturates):
  - `let a = angle.to_raw() as u32;` `let q = (a >> 14) & 3;` `let offset = a & 0x3FFF;`
  - `let pos: u32 = if (q & 1) != 0 { 16384 - offset } else { offset };` (range `0..=16384`)
  - `let idx = (pos >> 6) as usize;` `let rem = (pos & 63) as i128;` (range `0..=63`, quadrant interval = 64 Angle units, 256 intervals/quadrant)
  - `let v: i128 = if rem == 0 { i128::from(SIN_Q16_TABLE[idx]) } else { let t0 = i128::from(SIN_Q16_TABLE[idx]); let t1 = i128::from(SIN_Q16_TABLE[idx + 1]); (t0 * (64 - rem) + t1 * rem + 32) / 64 };`
    - Safety note: when `rem != 0`, `pos` is not a multiple of 64 and `pos <= 16383`, so `idx <= 255` and `SIN_Q16_TABLE[idx + 1]` is always in-bounds — no panic possible. `v` is non-negative (`0..=65536`) so `(num + 32) / 64` is exact half-away-from-zero interpolation.
  - `let signed = if (q & 2) != 0 { -v } else { v };` `Fixed::from_raw(signed as i32)`
- `pub fn cos(angle: Angle) -> Fixed`: `sin(angle.wrapping_add(Angle::DEG_90))`.
- Predeclared accuracy (measured by generator over ALL 65,536 angles: **1.177233 LSB**): golden vectors are **bit-exact** vs `sin_model`, and tests also assert `|est_raw - math.sin(theta)*65536| <= 2` LSB via Python oracle test (`test_c1_oracle.py`).

### 3. `trig.rs` — `atan2(y: Fixed, x: Fixed) -> Angle` (parameter order **`y` first, `x` second**!)
16-step CORDIC vectoring with shared power-of-two pre-normalization (`ATAN_CORDIC_ANGLES[i]` from `crate::trig_table`):
- `if x.to_raw() == 0 && y.to_raw() == 0 { return Angle::ZERO; }`
- `if x.to_raw() == 0 { return if y.to_raw() > 0 { Angle::DEG_90 } else { Angle::DEG_270 }; }` (`x == 0, y != 0` exact `±90°`)
- Let `x0 = i64::from(x.to_raw())`, `y0 = i64::from(y.to_raw())`.
- Compute `max_mag = x0.abs().max(y0.abs())` (`u64` or `i64` — `x0.abs()` max is `2^31` which fits `i64` cleanly — never overflows `i64`). `msb` = position of highest set bit (`63 - max_mag.leading_zeros() as i32`? Careful types: `(63 - max_mag.leading_zeros())` is bit index in `u64` (`0..=31`); `shift = 48 - (63 - i64::from(max_mag.leading_zeros()))` = `msb` bit index → `shift: u32 = (48 - msb) as u32` where `msb` in `0..=31` → `shift` in `17..=48`, always a positive left shift — or use `u64` math carefully; cleanest Rust: `let max_mag: u64 = x0.unsigned_abs().max(y0.unsigned_abs()); let msb = 63u32 - max_mag.leading_zeros(); let shift: u32 = 48 - msb;`).
- `x = (x0.unsigned_abs() << shift) as i64` — or in `i64`: `let mut x: i64 = (x0.abs()) << shift;` (`x0.abs() <= 2^31`, `<< 48` max is `2^79`? NO — max shift 48 occurs when `max_mag` msb = 0 (`max_mag = 1`), then `|x0| <= 1` so shifted `|x0| << 48 <= 2^48`! Maximum shifted value across all cases is always `< 2^49` because max bit position after shift is exactly bit 48 → value `< 2^49` fits `i64` with 14 bits of headroom! Document this invariant: after shift, `max(|x|, |y|) < 2^49`).
- `let mut y: i64 = (if x0 < 0 { -y0 } else { y0 }) << shift;` (same `shift` on both — ratio preserved exactly)
- `let mut z: i64 = if x0 < 0 && y0 >= 0 { 32768 } else if x0 < 0 && y0 < 0 { -32768 } else { 0 };`
- For `i` in `0u32..16` (`0..16` with `i: u32` for shifts):
  - `let xi = x >> i; let yi = y >> i;` (compute BOTH from old `x`/`y` BEFORE mutating either!)
  - If `y > 0`: `let nx = x + yi; let ny = y - xi; x = nx; y = ny; z += ATAN_CORDIC_ANGLES[i as usize];`
  - Else (`y <= 0`): `let nx = x - yi; let ny = y + xi; x = nx; y = ny; z -= ATAN_CORDIC_ANGLES[i as usize];`
  - Overflow bound: max `|x|, |y|` grow by at most CORDIC gain `K ≈ 1.647` over starting `< 2^49` → `< 2^50` (`~1.1e15`), vs `i64::MAX ≈ 9.22e18` — never overflows in debug or release. `z` stays within `[-65536, 65536]`.
- Return `Angle::from_raw((z & 0xFFFF) as u16)` (wrap modulo 65536 — `as u16` truncation also wraps mod 65536).
- Golden vectors assert **bit-exact** equality with `atan2_model`; independent `math.atan2` angular check (`<= 8` Angle units, measured max 4 on stress corpus) is enforced in Python oracle test.

### 4. `vector.rs` — `FixedVec2`
- `#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)] pub struct FixedVec2 { pub x: Fixed, pub y: Fixed }` and `pub const ZERO: Self = Self { x: Fixed::ZERO, y: Fixed::ZERO };`, `pub const fn new(x: Fixed, y: Fixed) -> Self`.
- `pub fn dot(self, other: Self) -> Fixed`: `self.x * other.x + self.y * other.y` (uses `Fixed` `Mul` half-away-from-zero and saturating `Add` — Python `i32_saturating(fixed_mul(x1,x2) + fixed_mul(y1,y2))`).
- `pub fn len_sq_q32(self) -> i128`: exact unrounded sum of squared raw components `i128::from(self.x.to_raw()) * i128::from(self.x.to_raw()) + i128::from(self.y.to_raw()) * i128::from(self.y.to_raw())` (units: `(Q16.16 raw)^2` = Q32.32; fits `i128` for ALL `i32` raw values — never saturates). Also test `len_sq_q32` explicitly in unit tests even though `VEC2` lines test `len`/`dist_sq_q32`.
- `pub fn dist_sq_q32(self, other: Self) -> i128`: `dx = i128::from(self.x.to_raw()) - i128::from(other.x.to_raw())` (computed directly in `i128` from raw `i32` BEFORE subtracting so difference NEVER saturates even for `i32::MIN` vs `i32::MAX`!), `dy` likewise, returns `dx * dx + dy * dy` (`i128`).
- `pub fn len(self) -> Fixed`: `let r = isqrt_u128(self.len_sq_q32() as u128);` clamp `r` to `i128::from(i32::MAX)` max (`min`), return `Fixed::from_raw(r.min(i128::from(i32::MAX)) as i32)` — **floor-rounded** Q16.16 length, saturating at `Fixed::MAX` only above `~32767.999` world units.
- `pub fn dist(self, other: Self) -> Fixed`: `r = isqrt_u128(self.dist_sq_q32(other) as u128)` → `Fixed::from_raw(r.min(i128::from(i32::MAX)) as i32)`.
- `pub fn scale(self, s: Fixed) -> Self`: `Self::new(self.x * s, self.y * s)`.
- `impl Add`, `Sub`, `Neg` for `FixedVec2` (`type Output = Self`) using componentwise `Fixed` saturating ops.

## Tests required (`crates/lc-math/tests/c1_golden.rs` + focused unit tests in modules)
1. Integration test parses **every non-comment, non-blank line** of `inc_c1_vectors.txt` (skip lines starting with `#`) and asserts:
   - Tag match on exact expected field counts per tag (`len(line.split())` including leading tag: `SQRT` 3 tokens (`SQRT n root`); `SIN`/`COS` 3 (`SIN a val`); `ATAN` 4 (`ATAN y x angle_u16`); `VEC2` **14** (`VEC2 x1 y1 x2 y2 dot len1 len2 dist dist_sq ax ay sx sy` — 13 numbers after tag); `SCALE` 6 (`SCALE x y s sx sy`)).
   - All numbers parse cleanly via `.map_err(...)?` (test functions return `Result<(), String>` — NO `.unwrap()` or `.expect()` anywhere!).
   - **Counts per tag** equal `{"SQRT": 1399, "SIN": 65536, "COS": 8203, "ATAN": 6338, "VEC2": 707, "SCALE": 400}` (82,583 vectors total — verified against `inc_c1_meta.json` which also records `measured_atan2_max_error_angle_units_vectors = 3` and `measured_sin_max_abs_error_lsb_all_65536 = 1.177233`; independent `<= 2` LSB and `<= 8` Angle unit bounds checked in `test_c1_oracle.py`). Hardcode those exact integers in test so a truncated oracle file fails loudly (do not just assert `count > 0`!).
   - Each vector's expected integer column matches the corresponding function/method result **exactly (`assert_eq!` / `if actual != expected { return Err(...) }`)**.
   - `len_sq_q32` separately checked on 10 vectors (`len_sq_q32 == x_raw*x_raw + y_raw*y_raw` computed in `i128` in test).
2. Unit tests in modules for extra boundary edges not in file: `isqrt_u128(0..100)` exhaustive vs `u128` integer check `r*r <= n < (r+1)*(r+1)`; `isqrt_u128(u128::MAX)` property check `r*r <= n` and `(r+1)*(r+1) > n` computed in `u128`? Careful `(r+1)*(r+1)` for `n = u128::MAX` is `2^128` which **overflows `u128`**! For `u128::MAX` check `r == (1u128 << 64) - 1` directly (exact known value `2^64 - 1`), never compute `(r+1)*(r+1)` at `u128` max without `checked_mul`! Cardinal `sin`/`cos` exact (`0 → 0`, `90° → 65536`, `180° → 0`, `270° → -65536`; `cos` `[65536, 0, -65536, 0]`); `sin`/`cos` `|v| <= 65536` exhaustive all 65536 angles in Rust unit test (fast, <5ms); `atan2` cardinal exact (`(0,0)→0`, `(1,0)→0`, `(0,1)→16384`, `(-1,0)→32768`, `(0,-1)→49152`); `FixedVec2` `ZERO`, `Add`/`Sub`/`Neg` saturation (`Fixed::MIN.neg` saturates to `Fixed::MAX` per `Fixed` saturating neg!).
3. All tests must pass under debug AND release (`cargo test -p lc-math` and `--release`), zero warnings under `cargo clippy -p lc-math --all-targets -- -D warnings`, zero violations from `py -3 scripts/review_guard.py`.
