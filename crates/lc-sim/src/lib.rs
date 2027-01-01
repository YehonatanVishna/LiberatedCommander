// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic simulation crate (no Godot dependency, no floats, no wall-clock time).

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

mod brain;
mod clock;
mod combat;
mod components;
mod death;
mod entity;
mod execution;
mod locomotor;
mod map_load;
mod motion;
mod orders;
mod partition;
mod path_grid;
mod path_ops;
mod pathfinder;
mod physics;
mod projectile;
mod shroud;
mod spawn;
mod turret;
mod weapon;
mod world;

pub use brain::{
    BRAIN_ARRIVAL_RADIUS, BRAIN_ARRIVAL_RADIUS_RAW, BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION,
    BRAIN_DEFAULT_GUARD_RANGE, BRAIN_DEFAULT_GUARD_RANGE_RAW, BRAIN_DEFAULT_VISION_RANGE,
    BRAIN_DEFAULT_VISION_RANGE_RAW, BrainColumns, BrainColumnsSnapshot, BrainConfig,
    BrainConfigSnapshot, BrainContext, BrainEntityIdSnapshot, BrainError, BrainOrder,
    BrainOrderSnapshot, BrainSlotSnapshot, BrainState, TargetQuery, acquire_nearest_enemy,
    is_within_radius_2d,
};
pub use clock::{
    LOGIC_TICKS_PER_SECOND, SimPhase, TICK_DURATION, TICK_DURATION_RAW, ms_to_ticks_ceil,
};
pub use combat::{
    ArmorId, ArmorProfile, ArmorTable, BodyDamageState, COMBAT_SNAPSHOT_FORMAT_VERSION,
    COMBAT_STATE_HASH_SEED, CombatError, DamageInput, DamageOutcome, DamageRules, DamageType,
    DamageableSnapshot, DamageableState, UnitKindClass, calc_damage_state, default_armor_table,
    default_damage_rules, resolve_damage,
};
pub use components::{
    ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION, EntityColumns, EntityColumnsError,
    EntityColumnsSnapshot, EntitySlotComponentsSnapshot, EntityTransform, TransformSnapshot,
};
pub use death::{
    ActiveDebris, ActiveDebrisSnapshot, DEBRIS_MAX_FORCE_MAG_RAW, DEBRIS_MAX_FORCE_PITCH_RAW,
    DEBRIS_MAX_LIFETIME_TICKS, DEBRIS_MIN_FORCE_MAG_RAW, DEBRIS_MIN_FORCE_PITCH_RAW,
    DEBRIS_MIN_LIFETIME_TICKS, DEBRIS_STORE_SNAPSHOT_FORMAT_VERSION, DeathBehavior,
    DeathBehaviorSnapshot, DeathCleanupReport, DeathCleanupTargets, DeathError, DeathEvent,
    DeathEventSnapshot, DeathFxKind, DeathOclKind, DebrisId, DebrisModelKind, DebrisStore,
    DebrisStoreSnapshot, LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION, LifecycleColumns,
    LifecycleColumnsSnapshot, LifecycleSlotSnapshot, LifecycleState, MAX_ACTIVE_DEBRIS,
    OCL_GENERIC_DEBRIS_COUNT, advance_death_cleanup, death_events_from_snapshot,
    death_events_to_snapshot, write_death_events_canonical,
};
pub use entity::{
    ArenaError, ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION, EntityArena, EntityArenaSnapshot, EntityId,
    EntitySlotSnapshot, MAX_ENTITY_SLOTS,
};
pub use execution::{
    AutoFireContext, AutoFireShotRecord, AutoFireTickReport, ExecutionError, NavContext,
    NavigationApplyReport, NavigationSyncReport, advance_auto_fire, apply_brain_path_results,
    sync_brain_path_requests,
};
pub use locomotor::{
    GroupMovementPriority, LOCOMOTOR_PROFILE_COUNT, LOCOMOTOR_PROFILES, LocomotorAppearance,
    LocomotorKind, LocomotorProfile, LocomotorSurface, ZAxisBehavior,
};
pub use map_load::{
    MAP_CLIFF_DELTA_HEIGHT_THRESHOLD, MAP_HEIGHT_SCALE_DEN, MAP_HEIGHT_SCALE_NUM,
    MAP_HEIGHT_SCALE_STR, MAP_PATH_CELLS_PER_SHROUD_CELL, MAP_XY_FACTOR_STR,
    MAX_MAP_WATER_COORD_ABS, MAX_MAP_WATER_POLYGON_POINTS, MAX_MAP_WATER_POLYGONS, MapLoadError,
    build_path_grid_from_map, build_shroud_grid_from_map, is_cliff_cell_heights,
    point_in_water_polygon, shroud_dimensions_for_playable,
};
pub use motion::{
    MAX_MOTION_WAYPOINTS, MOTION_ARRIVAL_RADIUS, MOTION_ARRIVAL_RADIUS_RAW,
    MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION, MOTION_INTERMEDIATE_ARRIVAL_RADIUS,
    MOTION_INTERMEDIATE_ARRIVAL_RADIUS_RAW, MOTION_STEERING_SLOWDOWN_ANGLE_RAW, MotionColumns,
    MotionColumnsSnapshot, MotionError, MotionSlotSnapshot, MotionState, MotionWaypointSnapshot,
    integrate_motion,
};
pub use orders::{OrderError, UnitOrder, dispatch_unit_order};
pub use partition::{
    MAX_PARTITION_CELL, MIN_PARTITION_CELL, PARTITION_CELL_SIZE, PARTITION_CELL_SIZE_RAW,
    PARTITION_GRID_SNAPSHOT_FORMAT_VERSION, PartitionCell, PartitionCellSnapshot, PartitionError,
    PartitionGrid, PartitionGridSnapshot, partition_cell_of,
};
pub use path_grid::{
    MAX_PATH_GRID_CELLS, MAX_PATH_GRID_DIMENSION, MAX_WORLD_PATH_CELL, MIN_WORLD_PATH_CELL,
    PATH_GRID_SNAPSHOT_FORMAT_VERSION, PATHFIND_CELL_SIZE, PATHFIND_CELL_SIZE_RAW,
    PATHFIND_HALF_CELL_RAW, PathCell, PathGrid, PathGridError, PathGridSnapshot, PathTerrain,
    ZONE_BLOCK_SIZE, path_cell_center, path_cell_of, zone_block_of,
};
pub use path_ops::{
    MAX_ADJUSTMENT_CELL_COUNT, MAX_FORMATION_UNITS, MAX_TIGHTEN_LOOKAHEAD, MAX_TIGHTEN_PATH_LEN,
    PathOpsError, adjust_destination, formation_slots, line_of_sight, tighten_path,
};
pub use pathfinder::{
    ActivePathSearchSnapshot, MAX_EXPANSIONS_PER_TICK, MAX_PATH_QUEUE_LEN, MAX_PATH_RESULTS,
    PATHFIND_COST_DIAGONAL, PATHFIND_COST_STRAIGHT, PATHFINDER_SNAPSHOT_FORMAT_VERSION,
    PathOutcome, PathRequest, PathResult, PathSearchCellSnapshot, Pathfinder, PathfinderError,
    PathfinderSnapshot,
};
pub use physics::{
    PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, PHYSICS_DEFAULT_AERO_FRICTION,
    PHYSICS_DEFAULT_AERO_FRICTION_RAW, PHYSICS_DEFAULT_FORWARD_FRICTION,
    PHYSICS_DEFAULT_FORWARD_FRICTION_RAW, PHYSICS_DEFAULT_LATERAL_FRICTION,
    PHYSICS_DEFAULT_LATERAL_FRICTION_RAW, PHYSICS_DEFAULT_SHOCK_RESISTANCE,
    PHYSICS_DEFAULT_SHOCK_RESISTANCE_RAW, PHYSICS_GRAVITY, PHYSICS_GRAVITY_RAW,
    PHYSICS_GROUND_STIFFNESS, PHYSICS_GROUND_STIFFNESS_RAW, PHYSICS_MASS_AIRCRAFT,
    PHYSICS_MASS_AIRCRAFT_RAW, PHYSICS_MASS_DEBRIS, PHYSICS_MASS_DEBRIS_RAW, PHYSICS_MASS_INFANTRY,
    PHYSICS_MASS_INFANTRY_RAW, PHYSICS_MASS_VEHICLE, PHYSICS_MASS_VEHICLE_RAW,
    PHYSICS_VELOCITY_STOP_THRESHOLD, PHYSICS_VELOCITY_STOP_THRESHOLD_RAW, PhysicsColumns,
    PhysicsColumnsSnapshot, PhysicsConfig, PhysicsError, PhysicsSlotSnapshot, PhysicsState,
    integrate_physics,
};
pub use projectile::{
    ActiveProjectile, ActiveProjectileSnapshot, AttackerModifiers, CombatContext, DamageHitRecord,
    DamageTargetMeta, DeliveryReport, FireShotOutcome, FireShotParams, MAX_ACTIVE_PROJECTILES,
    PROJECTILE_ARC_RATIO, PROJECTILE_ARC_RATIO_RAW, PROJECTILE_MIN_ARC_PEAK,
    PROJECTILE_MIN_ARC_PEAK_RAW, PROJECTILE_STORE_SNAPSHOT_FORMAT_VERSION, ProjectileDetonation,
    ProjectileEntityIdSnapshot, ProjectileError, ProjectileId, ProjectilePoint3Snapshot,
    ProjectileSpawnParams, ProjectileStore, ProjectileStoreSnapshot, ProjectileTickReport,
    SimPoint3, WeaponDeliveryParams, compute_projectile_arc_peak, compute_projectile_flight_ticks,
    deliver_weapon_damage, fire_weapon_shot, is_within_splash_sphere_3d,
    sample_projectile_position,
};
pub use shroud::{
    DEFAULT_BUILDING_SHROUD_CLEARING_RANGE_RAW, DEFAULT_UNIT_SHROUD_CLEARING_RANGE_RAW,
    DEFAULT_UNLOOK_PERSIST_TICKS, MAX_PENDING_UNLOOKS, MAX_SHROUD_GRID_CELLS,
    MAX_SHROUD_GRID_DIMENSION, MAX_SHROUD_PLAYERS, MAX_SHROUD_REVEAL_RADIUS_CELLS,
    MAX_SHROUD_TOTAL_ENTRIES, MAX_TEMP_SHROUD_REVEALS, MAX_WORLD_SHROUD_CELL,
    MIN_WORLD_SHROUD_CELL, PendingUnlook, PendingUnlookSnapshot, SHROUD_CELL_SIZE,
    SHROUD_CELL_SIZE_RAW, SHROUD_GRID_SNAPSHOT_FORMAT_VERSION, SHROUD_HALF_CELL_RAW, ShroudCell,
    ShroudCellState, ShroudDirtyRect, ShroudDirtyRectSnapshot, ShroudError, ShroudGrid,
    ShroudGridSnapshot, ShroudRevealId, ShroudScanline, ShroudStatus, ShroudTickReport,
    TempShroudReveal, TempShroudRevealSnapshot, VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
    VisionColumns, VisionColumnsSnapshot, VisionConfig, VisionConfigSnapshot, VisionSighting,
    VisionSightingSnapshot, VisionSlotSnapshot, VisionState, advance_shroud, circle_scanlines,
    shroud_cell_center, shroud_cell_of, valid_player_mask, world_dist_to_shroud_cells,
};
pub use spawn::SpawnError;
pub use turret::{
    TURRET_ALIGN_TOLERANCE_RAW, TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION,
    TURRET_DEFAULT_PITCH_RATE_RAW, TURRET_DEFAULT_RECENTER_TICKS, TURRET_DEFAULT_TURN_RATE_RAW,
    TURRET_MAX_PITCH_LIMIT_RAW, TURRET_MIN_PITCH_LIMIT_RAW, TurretColumns, TurretColumnsSnapshot,
    TurretConfig, TurretConfigSnapshot, TurretError, TurretMode, TurretSlotSnapshot, TurretState,
    TurretTarget, TurretTargetSnapshot, advance_pitch_toward, compute_desired_turret_angles,
    step_turret,
};
pub use weapon::{
    ProjectileKind, WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION, WEAPON_PROFILE_COUNT, WEAPON_PROFILES,
    WEAPON_RANGE_ADJUSTMENT, WEAPON_RANGE_ADJUSTMENT_RAW, WEAPON_SLOT_COUNT, WeaponColumns,
    WeaponColumnsSnapshot, WeaponEntitySlotSnapshot, WeaponError, WeaponKind, WeaponProfile,
    WeaponSetState, WeaponSlotIndex, WeaponSlotState, WeaponSlotStateSnapshot,
};
pub use world::{
    MAX_PENDING_COMMANDS, PlayerTreasury, SNAPSHOT_FORMAT_VERSION, SimCommand, SnapshotError,
    World, WorldSnapshot,
};
