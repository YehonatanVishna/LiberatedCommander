// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for `INC-P2-F` (deterministic motion integrator and world phase 6).

use lc_math::{Angle, Fixed, FixedVec2, LogicRng};
use lc_sim::{
    ArmorId, BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION, BrainColumnsSnapshot,
    DEFAULT_UNLOOK_PERSIST_TICKS, DamageableState, EntityArena, EntityColumns,
    EntityColumnsSnapshot, EntityId, EntityTransform, LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION,
    LifecycleColumnsSnapshot, LocomotorKind, MotionColumns, MotionColumnsSnapshot,
    MotionSlotSnapshot, MotionState, MotionWaypointSnapshot,
    PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, PartitionCell, PartitionGrid, PathCell, PathGrid,
    PathOutcome, PathRequest, PathTerrain, Pathfinder, PhysicsColumnsSnapshot,
    SHROUD_GRID_SNAPSHOT_FORMAT_VERSION, SNAPSHOT_FORMAT_VERSION, ShroudGridSnapshot, SimCommand,
    TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION, TurretColumnsSnapshot,
    VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION, VisionColumnsSnapshot,
    WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION, WeaponColumnsSnapshot, World, WorldSnapshot,
    partition_cell_of,
};

fn health_full() -> Result<DamageableState, String> {
    DamageableState::new(
        Fixed::from_int(100),
        Fixed::from_int(100),
        ArmorId::ArmorDefault,
    )
    .map_err(|e| e.to_string())
}

fn wp(x: i32, y: i32) -> FixedVec2 {
    FixedVec2::new(Fixed::from_raw(x), Fixed::from_raw(y))
}

fn transform_at(x: i32, y: i32, altitude: i32, yaw: u16) -> EntityTransform {
    EntityTransform::new(wp(x, y), Fixed::from_raw(altitude), Angle::from_raw(yaw))
}

fn spawn_entity(
    arena: &mut EntityArena,
    columns: &mut EntityColumns,
    transform: EntityTransform,
    health: DamageableState,
) -> Result<EntityId, String> {
    columns
        .spawn(arena, transform, 0, 0, health)
        .map_err(|e| e.to_string())
}

fn apply_world_parts(
    snap: &mut WorldSnapshot,
    arena: &EntityArena,
    columns: &EntityColumns,
    grid: &PartitionGrid,
    motions: &MotionColumns,
) {
    snap.entities = arena.to_snapshot();
    snap.components = columns.to_snapshot();
    snap.motions = motions.to_snapshot(arena);
    snap.physics = PhysicsColumnsSnapshot {
        format_version: PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None; arena.slot_count()],
    };
    snap.weapons = WeaponColumnsSnapshot {
        format_version: WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None; arena.slot_count()],
    };
    snap.turrets = TurretColumnsSnapshot {
        format_version: TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None; arena.slot_count()],
    };
    snap.brains = BrainColumnsSnapshot {
        format_version: BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None; arena.slot_count()],
    };
    snap.lifecycles = LifecycleColumnsSnapshot {
        format_version: LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None; arena.slot_count()],
    };
    snap.vision = VisionColumnsSnapshot {
        format_version: VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None; arena.slot_count()],
    };
    snap.shroud = ShroudGridSnapshot {
        format_version: SHROUD_GRID_SNAPSHOT_FORMAT_VERSION,
        width: 0,
        height: 0,
        player_count: 0,
        unlook_persist_ticks: DEFAULT_UNLOOK_PERSIST_TICKS,
        next_reveal_id: 1,
        ally_vision_masks: Vec::new(),
        statuses: Vec::new(),
        active_shroud_levels: Vec::new(),
        temp_reveals: Vec::new(),
        pending_unlooks: Vec::new(),
        last_tick_dirty: Vec::new(),
    };
    snap.partition = grid.to_snapshot();
}

fn transform_of(world: &World, id: EntityId) -> Result<EntityTransform, String> {
    world
        .entity_transform(id)
        .copied()
        .ok_or_else(|| format!("missing transform for {id}"))
}

fn motion_of(world: &World, id: EntityId) -> Result<&MotionState, String> {
    world
        .entity_motion(id)
        .ok_or_else(|| format!("missing motion for {id}"))
}

fn assert_transform(transform: EntityTransform, x: i32, y: i32, altitude: i32, yaw: u16) {
    assert_eq!(transform.position().x.to_raw(), x);
    assert_eq!(transform.position().y.to_raw(), y);
    assert_eq!(transform.altitude().to_raw(), altitude);
    assert_eq!(transform.yaw().to_raw(), yaw);
}

fn assert_motion(motion: &MotionState, speed: i32, waypoint_count: usize) {
    assert_eq!(motion.current_speed().to_raw(), speed);
    assert_eq!(motion.waypoints().len(), waypoint_count);
}

fn rng_after_one_draw() -> [u64; 4] {
    let mut rng = LogicRng::from_seed(42);
    let _ = rng.next_u64();
    rng.state()
}

#[test]
fn p2f_world_step_tick_phase_six_integrates_active_motions() -> Result<(), String> {
    let mut arena = EntityArena::new();
    let mut columns = EntityColumns::new();
    let health = health_full()?;
    let id0 = spawn_entity(
        &mut arena,
        &mut columns,
        transform_at(0, 0, 0, 0),
        health.clone(),
    )?;
    assert_eq!(id0, EntityId::new(0, 1));
    let id1_pos = wp(1_000, 0);
    let id1 = spawn_entity(
        &mut arena,
        &mut columns,
        EntityTransform::new(id1_pos, Fixed::ZERO, Angle::ZERO),
        health,
    )?;
    assert_eq!(id1, EntityId::new(1, 1));
    let origin = FixedVec2::ZERO;
    let mut partition = PartitionGrid::new();
    partition.insert(id0, origin).map_err(|e| e.to_string())?;
    partition.insert(id1, id1_pos).map_err(|e| e.to_string())?;
    let mut motions = MotionColumns::new();
    let waypoint = wp(131_072, 0);
    let motion = MotionState::with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![waypoint])
        .map_err(|e| e.to_string())?;
    motions
        .attach(&arena, id0, motion)
        .map_err(|e| e.to_string())?;
    let mut snap = World::new(42, 2, 100).to_snapshot();
    apply_world_parts(&mut snap, &arena, &columns, &partition, &motions);
    let path_grid = PathGrid::new(8, 8, vec![PathTerrain::Clear; 64]).map_err(|e| e.to_string())?;
    let mut pathfinder = Pathfinder::new();
    let request = PathRequest {
        unit_id: id0,
        start: PathCell { x: 0, y: 0 },
        goal: PathCell { x: 3, y: 0 },
    };
    pathfinder
        .enqueue(&path_grid, request)
        .map_err(|e| e.to_string())?;
    snap.path_grid = path_grid.to_snapshot();
    snap.pathfinder = pathfinder.to_snapshot();
    let mut world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    assert_eq!(SNAPSHOT_FORMAT_VERSION, 12);
    assert_eq!(world.to_snapshot(), snap);

    world.step_tick();
    assert_eq!(world.tick(), 1);
    assert_eq!(world.pathfinder().pending_len(), 0);
    let result = world
        .pathfinder()
        .result(id0)
        .ok_or_else(|| "missing path result".to_string())?;
    assert_eq!(result.outcome, PathOutcome::Found);
    assert_eq!(result.path.len(), 4);
    assert_eq!(result.path.first(), Some(&PathCell { x: 0, y: 0 }));
    assert_eq!(result.path.last(), Some(&PathCell { x: 3, y: 0 }));

    let t0 = transform_of(&world, id0)?;
    assert_transform(t0, 5_097, 0, 0, 0);
    let m0 = motion_of(&world, id0)?;
    assert_motion(m0, 5_097, 1);
    let Some(front) = m0.waypoints().first() else {
        return Err("missing id0 waypoint".to_string());
    };
    assert_eq!(front.x.to_raw(), 131_072);
    assert_eq!(front.y.to_raw(), 0);
    let cell0 = PartitionCell { x: 0, y: 0 };
    assert_eq!(world.partition().cell_of(id0), Some(cell0));

    let t1 = transform_of(&world, id1)?;
    assert_transform(t1, 1_000, 0, 0, 0);
    assert_eq!(world.entity_motion(id1), None);
    assert_eq!(world.to_snapshot().rng_state, rng_after_one_draw());

    let snap_after = world.to_snapshot();
    let bytes = serde_json::to_vec(&snap_after).map_err(|e| e.to_string())?;
    let parsed: WorldSnapshot = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    assert_eq!(parsed, snap_after);

    world.step_tick();
    assert_eq!(world.tick(), 2);
    let t0 = transform_of(&world, id0)?;
    assert_transform(t0, 15_291, 0, 0, 0);
    let m0 = motion_of(&world, id0)?;
    assert_motion(m0, 10_194, 1);
    let t1 = transform_of(&world, id1)?;
    assert_transform(t1, 1_000, 0, 0, 0);
    assert_eq!(
        world.pathfinder().result(id0).map(|result| result.outcome),
        Some(PathOutcome::Found)
    );
    assert_eq!(world.partition().cell_of(id0), Some(cell0));
    Ok(())
}

#[test]
fn p2f_world_step_tick_arrival_pop_jet_min_speed_and_rng_draw() -> Result<(), String> {
    let mut arena = EntityArena::new();
    let mut columns = EntityColumns::new();
    let health = health_full()?;
    let id0 = spawn_entity(
        &mut arena,
        &mut columns,
        transform_at(0, 0, 0, 0),
        health.clone(),
    )?;
    let id1 = spawn_entity(
        &mut arena,
        &mut columns,
        transform_at(0, 0, 0, 0),
        health.clone(),
    )?;
    let id2 = spawn_entity(
        &mut arena,
        &mut columns,
        transform_at(0, 0, 0, 16_384),
        health.clone(),
    )?;
    let id3_pos = wp(100, 200);
    let id3 = spawn_entity(
        &mut arena,
        &mut columns,
        EntityTransform::new(id3_pos, Fixed::ZERO, Angle::ZERO),
        health,
    )?;
    assert_eq!(id0, EntityId::new(0, 1));
    assert_eq!(id1, EntityId::new(1, 1));
    assert_eq!(id2, EntityId::new(2, 1));
    assert_eq!(id3, EntityId::new(3, 1));

    let origin = FixedVec2::ZERO;
    let mut partition = PartitionGrid::new();
    partition.insert(id0, origin).map_err(|e| e.to_string())?;
    partition.insert(id1, origin).map_err(|e| e.to_string())?;
    partition.insert(id2, origin).map_err(|e| e.to_string())?;
    partition.insert(id3, id3_pos).map_err(|e| e.to_string())?;

    let mut motions = MotionColumns::new();
    let waypoint0 = wp(65_536, 0);
    let motion0 = MotionState::with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![waypoint0])
        .map_err(|e| e.to_string())?;
    motions
        .attach(&arena, id0, motion0)
        .map_err(|e| e.to_string())?;
    let waypoint1 = wp(65_537, 0);
    let motion1 = MotionState::with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![waypoint1])
        .map_err(|e| e.to_string())?;
    motions
        .attach(&arena, id1, motion1)
        .map_err(|e| e.to_string())?;
    let motion2 = MotionState::with_speed(LocomotorKind::Jet, Fixed::ZERO, Vec::new())
        .map_err(|e| e.to_string())?;
    motions
        .attach(&arena, id2, motion2)
        .map_err(|e| e.to_string())?;

    let mut snap = World::new(42, 2, 100).to_snapshot();
    apply_world_parts(&mut snap, &arena, &columns, &partition, &motions);
    let mut world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    assert_eq!(world.to_snapshot(), snap);
    let pre_hash = world.hash_state();

    world.step_tick();
    assert_eq!(world.tick(), 1);
    assert_eq!(world.to_snapshot().rng_state, rng_after_one_draw());

    let t0 = transform_of(&world, id0)?;
    assert_transform(t0, 0, 0, 0, 0);
    let m0 = motion_of(&world, id0)?;
    assert_motion(m0, 0, 0);
    assert!(m0.waypoints().is_empty());

    let t1 = transform_of(&world, id1)?;
    assert_transform(t1, 5_097, 0, 0, 0);
    let m1 = motion_of(&world, id1)?;
    assert_motion(m1, 5_097, 1);
    let Some(front) = m1.waypoints().first() else {
        return Err("missing id1 waypoint".to_string());
    };
    assert_eq!(front.x.to_raw(), 65_537);
    assert_eq!(front.y.to_raw(), 0);

    let t2 = transform_of(&world, id2)?;
    assert_transform(t2, 0, 9_466, 0, 16_384);
    let m2 = motion_of(&world, id2)?;
    assert_motion(m2, 9_466, 0);
    assert!(m2.waypoints().is_empty());

    let t3 = transform_of(&world, id3)?;
    assert_transform(t3, 100, 200, 0, 0);
    assert_eq!(world.entity_motion(id3), None);

    let cell0 = PartitionCell { x: 0, y: 0 };
    assert_eq!(world.partition().len(), 4);
    assert_eq!(world.partition().cell_count(), 1);
    assert_eq!(
        world.partition().entities_in_cell(cell0),
        &[id0, id1, id2, id3][..]
    );
    for id in [id0, id1, id2, id3] {
        assert_eq!(world.partition().cell_of(id), Some(cell0));
    }

    let after = world.to_snapshot();
    let bytes = serde_json::to_vec(&after).map_err(|e| e.to_string())?;
    let parsed: WorldSnapshot = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    assert_eq!(parsed, after);
    assert_ne!(world.hash_state(), pre_hash);
    Ok(())
}

#[test]
fn p2f_world_step_tick_snapshot_continuation_and_stale_motion() -> Result<(), String> {
    let mut arena = EntityArena::new();
    let mut columns = EntityColumns::new();
    let health = health_full()?;
    let id0 = spawn_entity(
        &mut arena,
        &mut columns,
        transform_at(0, 0, 0, 0),
        health.clone(),
    )?;
    let id1 = spawn_entity(
        &mut arena,
        &mut columns,
        transform_at(0, 0, 0, 16_384),
        health,
    )?;
    assert_eq!(id0, EntityId::new(0, 1));
    assert_eq!(id1, EntityId::new(1, 1));
    let origin = FixedVec2::ZERO;
    let mut partition = PartitionGrid::new();
    partition.insert(id0, origin).map_err(|e| e.to_string())?;
    partition.insert(id1, origin).map_err(|e| e.to_string())?;
    let mut motions = MotionColumns::new();
    let waypoint0 = wp(10_000_000, 0);
    let motion0 = MotionState::with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![waypoint0])
        .map_err(|e| e.to_string())?;
    motions
        .attach(&arena, id0, motion0)
        .map_err(|e| e.to_string())?;
    let waypoint1 = wp(0, 100_000_000);
    let motion1 = MotionState::with_speed(LocomotorKind::Jet, Fixed::ZERO, vec![waypoint1])
        .map_err(|e| e.to_string())?;
    motions
        .attach(&arena, id1, motion1)
        .map_err(|e| e.to_string())?;

    let mut snap = World::new(42, 2, 100).to_snapshot();
    apply_world_parts(&mut snap, &arena, &columns, &partition, &motions);
    let mut original = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    original.step_ticks(7);
    assert_eq!(original.tick(), 7);
    let t0 = transform_of(&original, id0)?;
    assert_transform(t0, 142_716, 0, 0, 0);
    let m0 = motion_of(&original, id0)?;
    assert_motion(m0, 35_679, 1);
    let t1 = transform_of(&original, id1)?;
    assert_transform(t1, 0, 265_048, 0, 16_384);
    let m1 = motion_of(&original, id1)?;
    assert_motion(m1, 66_262, 1);

    let mid_snap = original.to_snapshot();
    let bytes = serde_json::to_vec(&mid_snap).map_err(|e| e.to_string())?;
    let parsed: WorldSnapshot = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let mut restored = World::from_snapshot(&parsed).map_err(|e| e.to_string())?;
    assert_eq!(restored.to_snapshot(), mid_snap);
    assert_eq!(restored.hash_state(), original.hash_state());

    for t in 0..40_u64 {
        if t % 7 == 0 {
            let command = SimCommand::GrantCredits {
                player: 0,
                amount: 50,
            };
            assert!(original.enqueue_command(command.clone()));
            assert!(restored.enqueue_command(command));
        }
        original.step_tick();
        restored.step_tick();
        assert_eq!(
            original.hash_state(),
            restored.hash_state(),
            "diverged at t {t}"
        );
    }
    assert_eq!(original.to_snapshot(), restored.to_snapshot());
    assert_eq!(original.tick(), 47);
    assert_eq!(original.partition().len(), 2);

    let t0 = transform_of(&original, id0)?;
    assert_transform(t0, 3_659_038, 0, 0, 0);
    let m0 = motion_of(&original, id0)?;
    assert_motion(m0, 96_119, 1);
    let cell0 = partition_cell_of(t0.position());
    assert_eq!(cell0, PartitionCell { x: 1, y: 0 });
    assert_eq!(original.partition().cell_of(id0), Some(cell0));

    let t1 = transform_of(&original, id1)?;
    assert_transform(t1, 0, 9_745_024, 0, 16_384);
    let m1 = motion_of(&original, id1)?;
    assert_motion(m1, 316_757, 1);
    let cell1 = partition_cell_of(t1.position());
    assert_eq!(cell1, PartitionCell { x: 0, y: 3 });
    assert_eq!(original.partition().cell_of(id1), Some(cell1));

    let final_snap = original.to_snapshot();
    let bytes = serde_json::to_vec(&final_snap).map_err(|e| e.to_string())?;
    let parsed: WorldSnapshot = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    assert_eq!(parsed, final_snap);

    // Part B1: dead slot with stale motion entries remains untouched.
    let mut snap = World::new(42, 2, 100).to_snapshot();
    let mut dead_arena = EntityArena::new();
    let dead_id = dead_arena.alloc().map_err(|e| e.to_string())?;
    assert_eq!(dead_id, EntityId::new(0, 1));
    assert!(dead_arena.free(dead_id));
    snap.entities = dead_arena.to_snapshot();
    snap.components = EntityColumnsSnapshot {
        format_version: 1,
        slots: vec![None],
    };
    snap.partition = PartitionGrid::new().to_snapshot();
    snap.motions = MotionColumnsSnapshot {
        format_version: 1,
        slots: vec![Some(MotionSlotSnapshot {
            owner_generation: 1,
            locomotor_code: 5,
            current_speed: 0,
            waypoints: Vec::new(),
        })],
    };
    snap.physics = PhysicsColumnsSnapshot {
        format_version: PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    snap.weapons = WeaponColumnsSnapshot {
        format_version: WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    snap.turrets = TurretColumnsSnapshot {
        format_version: TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    snap.brains = BrainColumnsSnapshot {
        format_version: BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    snap.lifecycles = LifecycleColumnsSnapshot {
        format_version: LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    snap.vision = VisionColumnsSnapshot {
        format_version: VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    snap.shroud = ShroudGridSnapshot {
        format_version: SHROUD_GRID_SNAPSHOT_FORMAT_VERSION,
        width: 0,
        height: 0,
        player_count: 0,
        unlook_persist_ticks: DEFAULT_UNLOOK_PERSIST_TICKS,
        next_reveal_id: 1,
        ally_vision_masks: Vec::new(),
        statuses: Vec::new(),
        active_shroud_levels: Vec::new(),
        temp_reveals: Vec::new(),
        pending_unlooks: Vec::new(),
        last_tick_dirty: Vec::new(),
    };
    let mut world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    assert_eq!(world.to_snapshot(), snap);
    let before = world.hash_state();
    world.step_tick();
    assert_eq!(world.tick(), 1);
    assert_ne!(world.hash_state(), before);
    assert_eq!(world.entity_motion(EntityId::new(0, 1)), None);
    assert_eq!(world.motions().live_count(), 1);
    let after = world.to_snapshot();
    assert_eq!(after.motions, snap.motions);
    assert_eq!(after.entities, snap.entities);
    assert_eq!(after.components, snap.components);
    assert_eq!(after.partition, snap.partition);

    // Part B2: live reused slot with mismatched-owner stale motion.
    let mut stale_arena = EntityArena::new();
    let mut stale_columns = EntityColumns::new();
    let stale_health = health_full()?;
    let first = spawn_entity(
        &mut stale_arena,
        &mut stale_columns,
        transform_at(0, 0, 0, 0),
        stale_health.clone(),
    )?;
    assert_eq!(first, EntityId::new(0, 1));
    assert!(stale_columns.despawn(&mut stale_arena, first));
    let reused_pos = wp(5, 0);
    let second = spawn_entity(
        &mut stale_arena,
        &mut stale_columns,
        EntityTransform::new(reused_pos, Fixed::ZERO, Angle::ZERO),
        stale_health,
    )?;
    assert_eq!(second, EntityId::new(0, 2));
    let mut stale_partition = PartitionGrid::new();
    stale_partition
        .insert(second, reused_pos)
        .map_err(|e| e.to_string())?;
    let mut stale_snap = World::new(42, 2, 100).to_snapshot();
    stale_snap.entities = stale_arena.to_snapshot();
    stale_snap.components = stale_columns.to_snapshot();
    stale_snap.partition = stale_partition.to_snapshot();
    stale_snap.motions = MotionColumnsSnapshot {
        format_version: 1,
        slots: vec![Some(MotionSlotSnapshot {
            owner_generation: 1,
            locomotor_code: 5,
            current_speed: 0,
            waypoints: vec![MotionWaypointSnapshot { x: 131_072, y: 0 }],
        })],
    };
    stale_snap.physics = PhysicsColumnsSnapshot {
        format_version: PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    stale_snap.weapons = WeaponColumnsSnapshot {
        format_version: WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    stale_snap.turrets = TurretColumnsSnapshot {
        format_version: TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    stale_snap.brains = BrainColumnsSnapshot {
        format_version: BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    stale_snap.lifecycles = LifecycleColumnsSnapshot {
        format_version: LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    stale_snap.vision = VisionColumnsSnapshot {
        format_version: VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    stale_snap.shroud = ShroudGridSnapshot {
        format_version: SHROUD_GRID_SNAPSHOT_FORMAT_VERSION,
        width: 0,
        height: 0,
        player_count: 0,
        unlook_persist_ticks: DEFAULT_UNLOOK_PERSIST_TICKS,
        next_reveal_id: 1,
        ally_vision_masks: Vec::new(),
        statuses: Vec::new(),
        active_shroud_levels: Vec::new(),
        temp_reveals: Vec::new(),
        pending_unlooks: Vec::new(),
        last_tick_dirty: Vec::new(),
    };
    let mut stale_world = World::from_snapshot(&stale_snap).map_err(|e| e.to_string())?;
    assert_eq!(stale_world.to_snapshot(), stale_snap);
    stale_world.step_tick();
    assert_eq!(stale_world.tick(), 1);
    assert_eq!(stale_world.entity_motion(EntityId::new(0, 2)), None);
    assert_eq!(stale_world.entity_motion(EntityId::new(0, 1)), None);
    assert_eq!(stale_world.motions().live_count(), 1);
    let stale_after = stale_world.to_snapshot();
    assert_eq!(stale_after.motions, stale_snap.motions);
    let Some(Some(stale_slot)) = stale_after.motions.slots.first() else {
        return Err("missing stale motion slot".to_string());
    };
    assert_eq!(stale_slot.owner_generation, 1);
    assert_eq!(stale_slot.waypoints.len(), 1);
    assert_eq!(
        stale_slot.waypoints.first().map(|point| (point.x, point.y)),
        Some((131_072, 0))
    );
    let stale_transform = transform_of(&stale_world, EntityId::new(0, 2))?;
    assert_transform(stale_transform, 5, 0, 0, 0);
    let cell0 = PartitionCell { x: 0, y: 0 };
    assert_eq!(
        stale_world.partition().cell_of(EntityId::new(0, 2)),
        Some(cell0)
    );

    // Positive counter: matching live generation owner integrates normally.
    let mut positive_arena = EntityArena::new();
    let mut positive_columns = EntityColumns::new();
    let positive_health = health_full()?;
    let positive_first = spawn_entity(
        &mut positive_arena,
        &mut positive_columns,
        transform_at(0, 0, 0, 0),
        positive_health.clone(),
    )?;
    assert_eq!(positive_first, EntityId::new(0, 1));
    assert!(positive_columns.despawn(&mut positive_arena, positive_first));
    let positive_second = spawn_entity(
        &mut positive_arena,
        &mut positive_columns,
        transform_at(0, 0, 0, 0),
        positive_health,
    )?;
    assert_eq!(positive_second, EntityId::new(0, 2));
    let positive_origin = FixedVec2::ZERO;
    let mut positive_grid = PartitionGrid::new();
    positive_grid
        .insert(positive_second, positive_origin)
        .map_err(|e| e.to_string())?;
    let mut positive_snap = World::new(42, 2, 100).to_snapshot();
    positive_snap.entities = positive_arena.to_snapshot();
    positive_snap.components = positive_columns.to_snapshot();
    positive_snap.partition = positive_grid.to_snapshot();
    positive_snap.motions = MotionColumnsSnapshot {
        format_version: 1,
        slots: vec![Some(MotionSlotSnapshot {
            owner_generation: 2,
            locomotor_code: 5,
            current_speed: 0,
            waypoints: vec![MotionWaypointSnapshot { x: 131_072, y: 0 }],
        })],
    };
    positive_snap.physics = PhysicsColumnsSnapshot {
        format_version: PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    positive_snap.weapons = WeaponColumnsSnapshot {
        format_version: WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    positive_snap.turrets = TurretColumnsSnapshot {
        format_version: TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    positive_snap.brains = BrainColumnsSnapshot {
        format_version: BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    positive_snap.lifecycles = LifecycleColumnsSnapshot {
        format_version: LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    positive_snap.vision = VisionColumnsSnapshot {
        format_version: VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    positive_snap.shroud = ShroudGridSnapshot {
        format_version: SHROUD_GRID_SNAPSHOT_FORMAT_VERSION,
        width: 0,
        height: 0,
        player_count: 0,
        unlook_persist_ticks: DEFAULT_UNLOOK_PERSIST_TICKS,
        next_reveal_id: 1,
        ally_vision_masks: Vec::new(),
        statuses: Vec::new(),
        active_shroud_levels: Vec::new(),
        temp_reveals: Vec::new(),
        pending_unlooks: Vec::new(),
        last_tick_dirty: Vec::new(),
    };
    let mut positive_world = World::from_snapshot(&positive_snap).map_err(|e| e.to_string())?;
    positive_world.step_tick();
    assert_eq!(positive_world.tick(), 1);
    let live_id = EntityId::new(0, 2);
    let positive_transform = transform_of(&positive_world, live_id)?;
    assert_transform(positive_transform, 5_097, 0, 0, 0);
    let positive_motion = motion_of(&positive_world, live_id)?;
    assert_motion(positive_motion, 5_097, 1);
    let Some(front) = positive_motion.waypoints().first() else {
        return Err("missing positive counter waypoint".to_string());
    };
    assert_eq!(front.x.to_raw(), 131_072);
    assert_eq!(front.y.to_raw(), 0);
    assert_eq!(positive_world.partition().cell_of(live_id), Some(cell0));
    Ok(())
}
