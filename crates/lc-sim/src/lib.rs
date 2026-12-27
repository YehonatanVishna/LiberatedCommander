// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic simulation crate (no Godot dependency, no floats, no wall-clock time).

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

mod world;

pub use world::{
    LOGIC_TICKS_PER_SECOND, MAX_PENDING_COMMANDS, PlayerTreasury, SNAPSHOT_FORMAT_VERSION,
    SimCommand, SnapshotError, World, WorldSnapshot,
};
