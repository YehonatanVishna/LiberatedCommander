// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic fixed-point math, angles, logic RNG, and canonical hashing.
//!
//! Zero floating point. Every operation has identical behavior in debug and release
//! builds (explicit saturation or `wrapping_*` semantics, never overflow UB/panics).

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used)]

mod angle;
mod fixed;
mod hash;
mod rng;

pub use angle::Angle;
pub use fixed::Fixed;
pub use hash::{CanonicalWriteError, CanonicalWriter, xxhash64};
pub use rng::LogicRng;
