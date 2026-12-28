// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic simulation crate (no Godot dependency, no floats, no wall-clock time).

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

mod clock;
mod combat;
mod components;
mod entity;
mod partition;
mod world;

pub use clock::{
    LOGIC_TICKS_PER_SECOND, SimPhase, TICK_DURATION, TICK_DURATION_RAW, ms_to_ticks_ceil,
};
pub use combat::{
    ArmorId, ArmorProfile, ArmorTable, BodyDamageState, COMBAT_SNAPSHOT_FORMAT_VERSION,
    COMBAT_STATE_HASH_SEED, CombatError, DamageInput, DamageOutcome, DamageRules, DamageType,
    DamageableSnapshot, DamageableState, UnitKindClass, calc_damage_state, resolve_damage,
};
pub use components::{
    ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION, EntityColumns, EntityColumnsError,
    EntityColumnsSnapshot, EntitySlotComponentsSnapshot, EntityTransform, TransformSnapshot,
};
pub use entity::{
    ArenaError, ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION, EntityArena, EntityArenaSnapshot, EntityId,
    EntitySlotSnapshot, MAX_ENTITY_SLOTS,
};
pub use partition::{
    MAX_PARTITION_CELL, MIN_PARTITION_CELL, PARTITION_CELL_SIZE, PARTITION_CELL_SIZE_RAW,
    PARTITION_GRID_SNAPSHOT_FORMAT_VERSION, PartitionCell, PartitionCellSnapshot, PartitionError,
    PartitionGrid, PartitionGridSnapshot, partition_cell_of,
};
pub use world::{
    MAX_PENDING_COMMANDS, PlayerTreasury, SNAPSHOT_FORMAT_VERSION, SimCommand, SnapshotError,
    World, WorldSnapshot,
};
