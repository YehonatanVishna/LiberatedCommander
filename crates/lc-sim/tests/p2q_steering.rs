// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for INC-P2-Q steering slowdown and intermediate waypoint radius.

use lc_math::{Angle, Fixed, FixedVec2};
use lc_sim::{
    ArmorId, BRAIN_ARRIVAL_RADIUS, BrainColumns, BrainConfig, BrainOrder, BrainState,
    DamageableState, EntityArena, EntityColumns, EntityId, EntityTransform, LifecycleColumns,
    LocomotorKind, MotionColumns, MotionState, PartitionGrid, PathCell, PathGrid, PathTerrain,
    Pathfinder, PhysicsColumns, ProjectileStore, SNAPSHOT_FORMAT_VERSION, ShroudGrid,
    TurretColumns, VisionColumns, WeaponColumns, World, WorldSnapshot, is_within_radius_2d,
    path_cell_center, path_cell_of,
};

fn vec2(x: i32, y: i32) -> FixedVec2 {
    FixedVec2::new(Fixed::from_raw(x), Fixed::from_raw(y))
}

fn cell(x: i32, y: i32) -> PathCell {
    PathCell { x, y }
}

fn spawn_mover(
    arena: &mut EntityArena,
    components: &mut EntityColumns,
    partition: &mut PartitionGrid,
    pos: FixedVec2,
    owner: u32,
) -> Result<EntityId, String> {
    let hp = DamageableState::new(
        Fixed::from_int(100),
        Fixed::from_int(100),
        ArmorId::ArmorDefault,
    )
    .map_err(|e| e.to_string())?;
    let id = components
        .spawn(
            arena,
            EntityTransform::new(pos, Fixed::ZERO, Angle::ZERO),
            owner,
            0,
            hp,
        )
        .map_err(|e| e.to_string())?;
    partition.insert(id, pos).map_err(|e| e.to_string())?;
    Ok(id)
}

fn exact_dest() -> FixedVec2 {
    vec2(3_145_728, 1_179_648)
}

fn wall_grid() -> Result<PathGrid, String> {
    let mut terrain = vec![PathTerrain::Clear; 25];
    terrain[2] = PathTerrain::Water;
    terrain[7] = PathTerrain::Water;
    terrain[12] = PathTerrain::Water;
    PathGrid::new(5, 5, terrain).map_err(|e| e.to_string())
}

fn build_wall_world(loco: LocomotorKind) -> Result<(World, EntityId), String> {
    let grid = wall_grid()?;
    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let unit = spawn_mover(
        &mut arena,
        &mut components,
        &mut partition,
        path_cell_center(cell(0, 1)),
        0,
    )?;

    let mut brains = BrainColumns::new();
    let mut brain = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
    brain
        .set_order(BrainOrder::MoveTo(exact_dest()))
        .map_err(|e| e.to_string())?;
    brains
        .attach(&arena, unit, brain)
        .map_err(|e| e.to_string())?;

    let mut motions = MotionColumns::new();
    motions
        .attach(
            &arena,
            unit,
            MotionState::new(loco, Vec::new()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let mut snap = World::new(7, 2, 100).to_snapshot();
    assert_eq!(SNAPSHOT_FORMAT_VERSION, 12);
    assert_eq!(snap.format_version, 12);
    snap.entities = arena.to_snapshot();
    snap.components = components.to_snapshot();
    snap.motions = motions.to_snapshot(&arena);
    snap.physics = PhysicsColumns::new().to_snapshot(&arena);
    snap.weapons = WeaponColumns::new().to_snapshot(&arena);
    snap.projectiles = ProjectileStore::new().to_snapshot();
    snap.turrets = TurretColumns::new().to_snapshot(&arena);
    snap.brains = brains.to_snapshot(&arena);
    snap.lifecycles = LifecycleColumns::new().to_snapshot(&arena);
    snap.vision = VisionColumns::new().to_snapshot(&arena);
    snap.shroud = ShroudGrid::empty().to_snapshot();
    snap.partition = partition.to_snapshot();
    snap.path_grid = grid.to_snapshot();
    snap.pathfinder = Pathfinder::new().to_snapshot();

    let world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    Ok((world, unit))
}

fn transform_raw(transform: EntityTransform) -> (i32, i32, i32, u16) {
    (
        transform.position().x.to_raw(),
        transform.position().y.to_raw(),
        transform.altitude().to_raw(),
        transform.yaw().to_raw(),
    )
}

fn unit_transform(world: &World, unit: EntityId) -> Result<EntityTransform, String> {
    world
        .entity_transform(unit)
        .copied()
        .ok_or_else(|| format!("missing transform for {unit}"))
}

fn assert_not_water(pos: FixedVec2) -> Result<(), String> {
    let current = path_cell_of(pos);
    assert_ne!(current, cell(2, 0));
    assert_ne!(current, cell(2, 1));
    assert_ne!(current, cell(2, 2));
    Ok(())
}

#[test]
fn world_step_tick_tank_steering_routes_around_wall_and_reaches_exact_dest() -> Result<(), String> {
    let (mut world, unit) = build_wall_world(LocomotorKind::Tank)?;

    world.step_tick();
    assert_eq!(world.tick(), 1);
    let transform = unit_transform(&world, unit)?;
    assert_eq!(transform_raw(transform), (327_680, 983_040, 0, 850));
    let motion = world
        .entity_motion(unit)
        .ok_or_else(|| "missing tank motion".to_string())?;
    assert_eq!(motion.current_speed().to_raw(), 0);
    assert_eq!(
        motion.waypoints(),
        &[
            vec2(983_040, 2_293_760),
            vec2(2_293_760, 2_293_760),
            vec2(3_145_728, 1_179_648)
        ]
    );

    world.step_ticks(3);
    assert_eq!(world.tick(), 4);
    let transform = unit_transform(&world, unit)?;
    assert_eq!(transform_raw(transform), (328_147, 983_198, 0, 3_400));
    let motion = world
        .entity_motion(unit)
        .ok_or_else(|| "missing tank motion".to_string())?;
    assert_eq!(motion.current_speed().to_raw(), 493);
    assert_eq!(motion.waypoints().len(), 3);

    let dest = exact_dest();
    let mut saw_in_arrival_while_moveto = false;
    let mut reached_idle = false;
    for _ in 0..300_u32 {
        let pos = unit_transform(&world, unit)?.position();
        assert_not_water(pos)?;
        let order = world
            .entity_brain(unit)
            .map(BrainState::order)
            .ok_or_else(|| "missing tank brain".to_string())?;
        if order == BrainOrder::Idle {
            reached_idle = true;
            break;
        }
        if order == BrainOrder::MoveTo(dest) && is_within_radius_2d(pos, dest, BRAIN_ARRIVAL_RADIUS)
        {
            saw_in_arrival_while_moveto = true;
        }
        world.step_tick();
    }
    assert!(
        reached_idle,
        "tank did not transition to Idle within 300 ticks"
    );
    assert!(saw_in_arrival_while_moveto);
    assert_eq!(
        world.entity_brain(unit).map(BrainState::order),
        Some(BrainOrder::Idle)
    );
    assert_eq!(
        world.entity_motion(unit).map(MotionState::waypoints),
        Some([].as_slice())
    );
    let final_pos = unit_transform(&world, unit)?.position();
    assert!(is_within_radius_2d(final_pos, dest, BRAIN_ARRIVAL_RADIUS));
    assert!(!is_within_radius_2d(
        final_pos,
        path_cell_center(cell(4, 1)),
        BRAIN_ARRIVAL_RADIUS
    ));
    Ok(())
}

#[test]
fn world_step_tick_wheeled_min_turn_floor_routes_around_wall() -> Result<(), String> {
    let (mut world, unit) = build_wall_world(LocomotorKind::Wheeled)?;

    world.step_tick();
    assert_eq!(world.tick(), 1);
    assert_eq!(
        transform_raw(unit_transform(&world, unit)?),
        (335_690, 983_040, 0, 0)
    );
    let motion = world
        .entity_motion(unit)
        .ok_or_else(|| "missing wheeled motion".to_string())?;
    assert_eq!(motion.current_speed().to_raw(), 8_010);
    assert_eq!(motion.waypoints().len(), 3);

    world.step_tick();
    assert_eq!(world.tick(), 2);
    assert_eq!(
        transform_raw(unit_transform(&world, unit)?),
        (351_710, 983_040, 0, 0)
    );
    assert_eq!(
        world
            .entity_motion(unit)
            .map(|m| m.current_speed().to_raw()),
        Some(16_020)
    );

    world.step_tick();
    assert_eq!(world.tick(), 3);
    assert_eq!(
        transform_raw(unit_transform(&world, unit)?),
        (375_740, 983_040, 0, 0)
    );
    assert_eq!(
        world
            .entity_motion(unit)
            .map(|m| m.current_speed().to_raw()),
        Some(24_030)
    );

    world.step_tick();
    assert_eq!(world.tick(), 4);
    assert_eq!(
        transform_raw(unit_transform(&world, unit)?),
        (397_406, 985_828, 0, 1_335)
    );
    assert_eq!(
        world
            .entity_motion(unit)
            .map(|m| m.current_speed().to_raw()),
        Some(21_845)
    );

    let dest = exact_dest();
    let mut reached_idle = false;
    for _ in 0..300_u32 {
        let pos = unit_transform(&world, unit)?.position();
        assert_not_water(pos)?;
        let order = world
            .entity_brain(unit)
            .map(BrainState::order)
            .ok_or_else(|| "missing wheeled brain".to_string())?;
        if order == BrainOrder::Idle {
            reached_idle = true;
            break;
        }
        world.step_tick();
    }
    assert!(
        reached_idle,
        "wheeled unit did not transition to Idle within 304 ticks"
    );
    assert_eq!(
        world.entity_brain(unit).map(BrainState::order),
        Some(BrainOrder::Idle)
    );
    assert_eq!(
        world.entity_motion(unit).map(MotionState::waypoints),
        Some([].as_slice())
    );
    let final_pos = unit_transform(&world, unit)?.position();
    assert!(is_within_radius_2d(final_pos, dest, BRAIN_ARRIVAL_RADIUS));
    assert!(!is_within_radius_2d(
        final_pos,
        path_cell_center(cell(4, 1)),
        BRAIN_ARRIVAL_RADIUS
    ));
    Ok(())
}

#[test]
fn world_step_tick_tank_mid_turn_snapshot_continuation_parity() -> Result<(), String> {
    let (mut world, unit) = build_wall_world(LocomotorKind::Tank)?;
    world.step_ticks(4);
    assert_eq!(world.tick(), 4);
    assert_eq!(
        transform_raw(unit_transform(&world, unit)?),
        (328_147, 983_198, 0, 3_400)
    );
    assert_eq!(
        world
            .entity_motion(unit)
            .map(|m| m.current_speed().to_raw()),
        Some(493)
    );
    assert_eq!(
        world
            .entity_motion(unit)
            .map(MotionState::waypoints)
            .map(<[FixedVec2]>::len),
        Some(3)
    );

    let before_snap = world.to_snapshot();
    assert_eq!(before_snap.format_version, 12);
    let json = serde_json::to_string(&before_snap).map_err(|e| e.to_string())?;
    let parsed: WorldSnapshot = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    assert_eq!(parsed, before_snap);
    let mut restored = World::from_snapshot(&parsed).map_err(|e| e.to_string())?;
    assert_eq!(restored.to_snapshot(), before_snap);
    assert_eq!(restored.hash_state(), world.hash_state());

    for tick in 0..120_u32 {
        world.step_tick();
        restored.step_tick();
        assert_eq!(
            restored.hash_state(),
            world.hash_state(),
            "post-restore divergence at step {tick}"
        );
        assert_eq!(restored.to_snapshot(), world.to_snapshot());
    }

    assert_eq!(world.tick(), 124);
    assert_eq!(restored.tick(), 124);
    let dest = exact_dest();
    for candidate in [&world, &restored] {
        assert_eq!(
            candidate.entity_brain(unit).map(BrainState::order),
            Some(BrainOrder::Idle)
        );
        assert_eq!(
            candidate.entity_motion(unit).map(MotionState::waypoints),
            Some([].as_slice())
        );
        let final_pos = unit_transform(candidate, unit)?.position();
        assert!(is_within_radius_2d(final_pos, dest, BRAIN_ARRIVAL_RADIUS));
    }
    assert_eq!(
        unit_transform(&world, unit)?,
        unit_transform(&restored, unit)?
    );

    let final_json = serde_json::to_string(&world.to_snapshot()).map_err(|e| e.to_string())?;
    let final_parsed: WorldSnapshot =
        serde_json::from_str(&final_json).map_err(|e| e.to_string())?;
    assert_eq!(final_parsed, world.to_snapshot());
    Ok(())
}

#[test]
fn world_step_tick_tank_180_degree_reversal_reaches_dest() -> Result<(), String> {
    let dest = vec2(-6_553_600, 0);
    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let unit = spawn_mover(
        &mut arena,
        &mut components,
        &mut partition,
        FixedVec2::ZERO,
        0,
    )?;

    let mut brains = BrainColumns::new();
    let mut brain = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
    brain
        .set_order(BrainOrder::MoveTo(dest))
        .map_err(|e| e.to_string())?;
    brains
        .attach(&arena, unit, brain)
        .map_err(|e| e.to_string())?;

    let mut motions = MotionColumns::new();
    motions
        .attach(
            &arena,
            unit,
            MotionState::new(LocomotorKind::Tank, Vec::new()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let grid = PathGrid::empty();
    let mut snap = World::new(11, 2, 100).to_snapshot();
    assert_eq!(SNAPSHOT_FORMAT_VERSION, 12);
    assert_eq!(snap.format_version, 12);
    snap.entities = arena.to_snapshot();
    snap.components = components.to_snapshot();
    snap.motions = motions.to_snapshot(&arena);
    snap.physics = PhysicsColumns::new().to_snapshot(&arena);
    snap.weapons = WeaponColumns::new().to_snapshot(&arena);
    snap.projectiles = ProjectileStore::new().to_snapshot();
    snap.turrets = TurretColumns::new().to_snapshot(&arena);
    snap.brains = brains.to_snapshot(&arena);
    snap.lifecycles = LifecycleColumns::new().to_snapshot(&arena);
    snap.vision = VisionColumns::new().to_snapshot(&arena);
    snap.shroud = ShroudGrid::empty().to_snapshot();
    snap.partition = partition.to_snapshot();
    snap.path_grid = grid.to_snapshot();
    snap.pathfinder = Pathfinder::new().to_snapshot();

    let mut world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    let expected_yaws = [64_686_u16, 63_836, 62_986, 62_136, 61_286];
    for (index, expected_yaw) in expected_yaws.iter().copied().enumerate() {
        world.step_tick();
        let tick = u64::try_from(index + 1).map_err(|_| "tick overflow".to_string())?;
        assert_eq!(world.tick(), tick);
        assert_eq!(
            transform_raw(unit_transform(&world, unit)?),
            (0, 0, 0, expected_yaw)
        );
        let motion = world
            .entity_motion(unit)
            .ok_or_else(|| "missing reversal motion".to_string())?;
        assert_eq!(motion.current_speed().to_raw(), 0);
        assert_eq!(motion.waypoints(), &[dest]);
        assert_eq!(
            world.entity_brain(unit).map(BrainState::order),
            Some(BrainOrder::MoveTo(dest))
        );
    }

    let mut reached_idle = false;
    for _ in 0..200_u32 {
        let order = world
            .entity_brain(unit)
            .map(BrainState::order)
            .ok_or_else(|| "missing reversal brain".to_string())?;
        if order == BrainOrder::Idle {
            reached_idle = true;
            break;
        }
        world.step_tick();
    }
    assert!(
        reached_idle,
        "tank did not reach destination within 205 ticks"
    );
    assert_eq!(
        world.entity_brain(unit).map(BrainState::order),
        Some(BrainOrder::Idle)
    );
    assert_eq!(
        world.entity_motion(unit).map(MotionState::waypoints),
        Some([].as_slice())
    );
    assert!(world.entity_motion(unit).is_some());
    let final_transform = unit_transform(&world, unit)?;
    let final_pos = final_transform.position();
    assert!(is_within_radius_2d(final_pos, dest, BRAIN_ARRIVAL_RADIUS));
    assert!(final_pos.x.to_raw() < -5_897_728);
    assert_eq!(final_transform.altitude(), Fixed::ZERO);
    Ok(())
}

#[test]
fn world_step_tick_straight_tank_and_unaligned_jet_preserve_motion() -> Result<(), String> {
    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let tank = spawn_mover(
        &mut arena,
        &mut components,
        &mut partition,
        FixedVec2::ZERO,
        0,
    )?;
    let jet_pos = vec2(20_000_000, 0);
    let jet = spawn_mover(&mut arena, &mut components, &mut partition, jet_pos, 0)?;

    let tank_waypoint = vec2(131_072, 0);
    let jet_waypoint = vec2(20_000_000, 65_536_000);
    let mut motions = MotionColumns::new();
    motions
        .attach(
            &arena,
            tank,
            MotionState::with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![tank_waypoint])
                .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    motions
        .attach(
            &arena,
            jet,
            MotionState::with_speed(
                LocomotorKind::Jet,
                Fixed::from_raw(200_000),
                vec![jet_waypoint],
            )
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let mut snap = World::new(42, 2, 100).to_snapshot();
    assert_eq!(SNAPSHOT_FORMAT_VERSION, 12);
    assert_eq!(snap.format_version, 12);
    snap.entities = arena.to_snapshot();
    snap.components = components.to_snapshot();
    snap.motions = motions.to_snapshot(&arena);
    snap.physics = PhysicsColumns::new().to_snapshot(&arena);
    snap.weapons = WeaponColumns::new().to_snapshot(&arena);
    snap.projectiles = ProjectileStore::new().to_snapshot();
    snap.turrets = TurretColumns::new().to_snapshot(&arena);
    snap.brains = BrainColumns::new().to_snapshot(&arena);
    snap.lifecycles = LifecycleColumns::new().to_snapshot(&arena);
    snap.vision = VisionColumns::new().to_snapshot(&arena);
    snap.shroud = ShroudGrid::empty().to_snapshot();
    snap.partition = partition.to_snapshot();
    snap.path_grid = PathGrid::empty().to_snapshot();
    snap.pathfinder = Pathfinder::new().to_snapshot();

    let mut world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    world.step_tick();
    assert_eq!(world.tick(), 1);
    assert_eq!(
        transform_raw(unit_transform(&world, tank)?),
        (5_097, 0, 0, 0)
    );
    let tank_motion = world
        .entity_motion(tank)
        .ok_or_else(|| "missing tank motion".to_string())?;
    assert_eq!(tank_motion.current_speed().to_raw(), 5_097);
    assert_eq!(tank_motion.waypoints(), &[tank_waypoint]);
    assert_eq!(
        transform_raw(unit_transform(&world, jet)?),
        (20_208_769, 17_052, 0, 850)
    );
    let jet_motion = world
        .entity_motion(jet)
        .ok_or_else(|| "missing jet motion".to_string())?;
    assert_eq!(jet_motion.current_speed().to_raw(), 209_466);
    assert_eq!(jet_motion.waypoints(), &[jet_waypoint]);

    world.step_tick();
    assert_eq!(world.tick(), 2);
    assert_eq!(
        transform_raw(unit_transform(&world, tank)?),
        (15_291, 0, 0, 0)
    );
    assert_eq!(
        world
            .entity_motion(tank)
            .map(|m| m.current_speed().to_raw()),
        Some(10_194)
    );
    assert_eq!(
        world.entity_motion(tank).map(MotionState::waypoints),
        Some([tank_waypoint].as_slice())
    );
    Ok(())
}
