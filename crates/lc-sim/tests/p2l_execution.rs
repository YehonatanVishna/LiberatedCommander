// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for INC-P2-L brain-to-motion/pathfinder execution and Phase-8 auto-fire.

use lc_math::{Angle, Fixed, FixedVec2};
use lc_sim::{
    ArmorId, BRAIN_ARRIVAL_RADIUS, BrainColumns, BrainConfig, BrainOrder, BrainState,
    DamageableState, EntityArena, EntityColumns, EntityId, EntityTransform, LifecycleColumns,
    LocomotorKind, MotionColumns, MotionState, PartitionGrid, PathCell, PathGrid, PathOutcome,
    PathRequest, PathTerrain, Pathfinder, PhysicsColumns, ProjectileStore, SNAPSHOT_FORMAT_VERSION,
    ShroudGrid, TurretColumns, TurretConfig, TurretState, VisionColumns, WeaponColumns, WeaponKind,
    WeaponSetState, WeaponSlotIndex, World, WorldSnapshot, is_within_radius_2d, path_cell_center,
    path_cell_of,
};

fn vec2(x: i32, y: i32) -> FixedVec2 {
    FixedVec2::new(Fixed::from_raw(x), Fixed::from_raw(y))
}

fn cell(x: i32, y: i32) -> PathCell {
    PathCell { x, y }
}

fn spawn_entity(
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

#[test]
fn world_step_tick_phase5_moveto_routes_around_wall_and_reaches_exact_dest() -> Result<(), String> {
    let mut terrain = vec![PathTerrain::Clear; 25]; // 5x5
    terrain[2] = PathTerrain::Water; // (2, 0)
    terrain[7] = PathTerrain::Water; // (2, 1)
    terrain[12] = PathTerrain::Water; // (2, 2)
    let grid = PathGrid::new(5, 5, terrain).map_err(|e| e.to_string())?;

    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let start_pos = path_cell_center(cell(0, 1));
    let unit = spawn_entity(&mut arena, &mut components, &mut partition, start_pos, 0)?;
    let blocked_mover = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        path_cell_center(cell(4, 2)),
        0,
    )?;

    // Exact non-cell-center destination in cell (4, 1): (48.0, 18.0) vs center (45.0, 15.0).
    let exact_dest = vec2(3_145_728, 1_179_648);
    assert_eq!(path_cell_of(exact_dest), cell(4, 1));
    assert!(!is_within_radius_2d(
        exact_dest,
        path_cell_center(cell(4, 1)),
        BRAIN_ARRIVAL_RADIUS,
    ));
    // Blocked Water cell (2, 1) adjusts via spiral (+1, 0) to (3, 1) center (35.0, 15.0).
    let blocked_goal = path_cell_center(cell(2, 1));
    let adjusted_center = vec2(2_293_760, 983_040);
    assert_eq!(path_cell_center(cell(3, 1)), adjusted_center);

    let mut brains = BrainColumns::new();
    let mut brain = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
    brain
        .set_order(BrainOrder::MoveTo(exact_dest))
        .map_err(|e| e.to_string())?;
    brains
        .attach(&arena, unit, brain)
        .map_err(|e| e.to_string())?;
    let mut blocked_brain = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
    blocked_brain
        .set_order(BrainOrder::MoveTo(blocked_goal))
        .map_err(|e| e.to_string())?;
    brains
        .attach(&arena, blocked_mover, blocked_brain)
        .map_err(|e| e.to_string())?;

    let mut motions = MotionColumns::new();
    motions
        .attach(
            &arena,
            unit,
            MotionState::new(LocomotorKind::BasicHuman, Vec::new()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    motions
        .attach(
            &arena,
            blocked_mover,
            MotionState::new(LocomotorKind::BasicHuman, Vec::new()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let mut snap = World::new(7, 2, 100).to_snapshot();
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
    // Tick 0: Phase 5 enqueues, solves, and applies tightened paths.
    world.step_tick();
    let first_wps = world
        .entity_motion(unit)
        .map(MotionState::waypoints)
        .ok_or_else(|| "missing motion after tick 1".to_string())?;
    assert!(!first_wps.is_empty());
    assert_eq!(first_wps.last().copied(), Some(exact_dest));
    let blocked_first_wps = world
        .entity_motion(blocked_mover)
        .map(MotionState::waypoints)
        .ok_or_else(|| "missing blocked_mover motion after tick 1".to_string())?;
    assert!(!blocked_first_wps.is_empty());
    assert_eq!(blocked_first_wps.last().copied(), Some(adjusted_center));

    let mut saw_in_arrival_while_moveto = false;
    let mut reached_idle = false;
    let mut blocked_reached_idle = false;
    let mut idle_tick = 0_u64;
    for _ in 0..300_u32 {
        if !reached_idle {
            let pos = world
                .entity_transform(unit)
                .map(EntityTransform::position)
                .ok_or_else(|| "missing unit transform".to_string())?;
            let current_cell = path_cell_of(pos);
            assert_ne!(current_cell, cell(2, 0));
            assert_ne!(current_cell, cell(2, 1));
            assert_ne!(current_cell, cell(2, 2));

            let order = world
                .entity_brain(unit)
                .map(BrainState::order)
                .ok_or_else(|| "missing unit brain".to_string())?;
            if order == BrainOrder::Idle {
                reached_idle = true;
                idle_tick = world.tick();
            } else if order == BrainOrder::MoveTo(exact_dest)
                && is_within_radius_2d(pos, exact_dest, BRAIN_ARRIVAL_RADIUS)
            {
                saw_in_arrival_while_moveto = true;
            }
        }
        if !blocked_reached_idle {
            let pos = world
                .entity_transform(blocked_mover)
                .map(EntityTransform::position)
                .ok_or_else(|| "missing blocked_mover transform".to_string())?;
            let current_cell = path_cell_of(pos);
            assert_ne!(current_cell, cell(2, 0));
            assert_ne!(current_cell, cell(2, 1));
            assert_ne!(current_cell, cell(2, 2));

            let order = world
                .entity_brain(blocked_mover)
                .map(BrainState::order)
                .ok_or_else(|| "missing blocked_mover brain".to_string())?;
            if order == BrainOrder::Idle {
                blocked_reached_idle = true;
            }
        }
        if reached_idle && blocked_reached_idle {
            break;
        }
        world.step_tick();
    }
    assert!(
        reached_idle,
        "unit did not transition to Idle within 300 ticks"
    );
    assert!(
        blocked_reached_idle,
        "blocked_mover did not transition to Idle within 300 ticks"
    );
    assert!(saw_in_arrival_while_moveto);
    assert!(idle_tick > 1);
    assert_eq!(
        world.entity_brain(unit).map(BrainState::order),
        Some(BrainOrder::Idle)
    );
    assert_eq!(
        world.entity_motion(unit).map(MotionState::waypoints),
        Some([].as_slice())
    );
    let final_pos = world
        .entity_transform(unit)
        .map(EntityTransform::position)
        .ok_or_else(|| "missing final position".to_string())?;
    assert!(is_within_radius_2d(
        final_pos,
        exact_dest,
        BRAIN_ARRIVAL_RADIUS,
    ));
    assert!(!is_within_radius_2d(
        final_pos,
        path_cell_center(cell(4, 1)),
        BRAIN_ARRIVAL_RADIUS,
    ));
    assert_eq!(
        world.entity_brain(blocked_mover).map(BrainState::order),
        Some(BrainOrder::Idle)
    );
    assert_eq!(
        world
            .entity_motion(blocked_mover)
            .map(MotionState::waypoints),
        Some([].as_slice())
    );
    let blocked_final_pos = world
        .entity_transform(blocked_mover)
        .map(EntityTransform::position)
        .ok_or_else(|| "missing blocked_mover final position".to_string())?;
    assert!(is_within_radius_2d(
        blocked_final_pos,
        adjusted_center,
        BRAIN_ARRIVAL_RADIUS,
    ));
    assert!(!is_within_radius_2d(
        blocked_final_pos,
        blocked_goal,
        BRAIN_ARRIVAL_RADIUS,
    ));
    Ok(())
}

#[test]
fn world_step_tick_phase5_unreachable_stops_moveto_and_preserves_brainless_result()
-> Result<(), String> {
    // Part A: Clean zones (O(1) disconnected-zone pre-check stops MoveTo and leaves
    // AttackTarget active with zero queue churn across ticks).
    let mut terrain = vec![PathTerrain::Clear; 80]; // 20x4
    terrain[2 * 20 + 18] = PathTerrain::Water; // (18, 2)
    terrain[2 * 20 + 19] = PathTerrain::Water; // (19, 2)
    terrain[3 * 20 + 18] = PathTerrain::Water; // (18, 3)
    let grid = PathGrid::new(20, 4, terrain).map_err(|e| e.to_string())?;
    assert!(!grid.zones_dirty());

    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let u_move = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        path_cell_center(cell(0, 0)),
        0,
    )?;
    let u_attack = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        path_cell_center(cell(0, 1)),
        0,
    )?;
    let u_brainless = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        path_cell_center(cell(1, 0)),
        0,
    )?;
    let enemy_iso = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        path_cell_center(cell(19, 3)),
        1,
    )?;

    let mut brains = BrainColumns::new();
    let mut brain = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
    brain
        .set_order(BrainOrder::MoveTo(path_cell_center(cell(19, 3))))
        .map_err(|e| e.to_string())?;
    brains
        .attach(&arena, u_move, brain)
        .map_err(|e| e.to_string())?;
    let mut attack_brain = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
    attack_brain
        .set_order(BrainOrder::AttackTarget(enemy_iso))
        .map_err(|e| e.to_string())?;
    brains
        .attach(&arena, u_attack, attack_brain)
        .map_err(|e| e.to_string())?;

    let mut weapons = WeaponColumns::new();
    weapons
        .attach(
            &arena,
            u_attack,
            WeaponSetState::primary(WeaponKind::WepCoalitionRifle),
        )
        .map_err(|e| e.to_string())?;

    let mut motions = MotionColumns::new();
    motions
        .attach(
            &arena,
            u_move,
            MotionState::new(LocomotorKind::Tank, vec![path_cell_center(cell(2, 0))])
                .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    motions
        .attach(
            &arena,
            u_attack,
            MotionState::new(LocomotorKind::Tank, vec![path_cell_center(cell(2, 0))])
                .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let mut pf = Pathfinder::new();
    pf.enqueue(
        &grid,
        PathRequest {
            unit_id: u_brainless,
            start: cell(1, 0),
            goal: cell(2, 0),
        },
    )
    .map_err(|e| e.to_string())?;

    let mut snap = World::new(11, 2, 100).to_snapshot();
    snap.entities = arena.to_snapshot();
    snap.components = components.to_snapshot();
    snap.motions = motions.to_snapshot(&arena);
    snap.physics = PhysicsColumns::new().to_snapshot(&arena);
    snap.weapons = weapons.to_snapshot(&arena);
    snap.projectiles = ProjectileStore::new().to_snapshot();
    snap.turrets = TurretColumns::new().to_snapshot(&arena);
    snap.brains = brains.to_snapshot(&arena);
    snap.lifecycles = LifecycleColumns::new().to_snapshot(&arena);
    snap.vision = VisionColumns::new().to_snapshot(&arena);
    snap.shroud = ShroudGrid::empty().to_snapshot();
    snap.partition = partition.to_snapshot();
    snap.path_grid = grid.to_snapshot();
    snap.pathfinder = pf.to_snapshot();

    let mut world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    assert!(!world.path_grid().zones_dirty());
    world.step_tick();

    assert_eq!(
        world.entity_brain(u_move).map(BrainState::order),
        Some(BrainOrder::Idle)
    );
    assert_eq!(
        world.entity_motion(u_move).map(MotionState::waypoints),
        Some([].as_slice())
    );
    assert!(world.pathfinder().result(u_move).is_none());
    assert_eq!(
        world.entity_brain(u_attack).map(BrainState::order),
        Some(BrainOrder::AttackTarget(enemy_iso))
    );
    assert_eq!(
        world.entity_motion(u_attack).map(MotionState::waypoints),
        Some([].as_slice())
    );
    assert!(world.pathfinder().pending_request(u_attack).is_none());
    assert!(world.pathfinder().result(u_attack).is_none());
    assert_eq!(world.pathfinder().pending_len(), 0);
    let preserved = world
        .pathfinder()
        .result(u_brainless)
        .ok_or_else(|| "brainless path result was unexpectedly consumed".to_string())?;
    assert_eq!(preserved.outcome, PathOutcome::Found);
    assert_eq!(preserved.goal, cell(2, 0));

    // Additional ticks confirm zero queue churn for disconnected AttackTarget.
    world.step_ticks(2);
    assert_eq!(
        world.entity_brain(u_attack).map(BrainState::order),
        Some(BrainOrder::AttackTarget(enemy_iso))
    );
    assert!(world.pathfinder().pending_request(u_attack).is_none());
    assert!(world.pathfinder().result(u_attack).is_none());
    assert_eq!(world.pathfinder().pending_len(), 0);
    assert!(world.pathfinder().result(u_brainless).is_some());

    // Part B: Dirty zones (stamp_blocker_rect -> A* Unreachable stops MoveTo and preserves brainless result).
    let mut dirty_grid =
        PathGrid::new(6, 4, vec![PathTerrain::Clear; 24]).map_err(|e| e.to_string())?;
    dirty_grid
        .stamp_blocker_rect(cell(4, 2), cell(5, 2))
        .map_err(|e| e.to_string())?;
    dirty_grid
        .stamp_blocker_rect(cell(4, 3), cell(4, 3))
        .map_err(|e| e.to_string())?;
    assert!(dirty_grid.zones_dirty());

    let mut d_arena = EntityArena::new();
    let mut d_components = EntityColumns::new();
    let mut d_partition = PartitionGrid::new();
    let d_move = spawn_entity(
        &mut d_arena,
        &mut d_components,
        &mut d_partition,
        path_cell_center(cell(0, 0)),
        0,
    )?;
    let d_brainless = spawn_entity(
        &mut d_arena,
        &mut d_components,
        &mut d_partition,
        path_cell_center(cell(1, 0)),
        0,
    )?;
    let mut d_brains = BrainColumns::new();
    let mut d_brain = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
    d_brain
        .set_order(BrainOrder::MoveTo(path_cell_center(cell(5, 3))))
        .map_err(|e| e.to_string())?;
    d_brains
        .attach(&d_arena, d_move, d_brain)
        .map_err(|e| e.to_string())?;
    let mut d_motions = MotionColumns::new();
    d_motions
        .attach(
            &d_arena,
            d_move,
            MotionState::new(LocomotorKind::Tank, vec![path_cell_center(cell(2, 0))])
                .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    let mut d_pf = Pathfinder::new();
    d_pf.enqueue(
        &dirty_grid,
        PathRequest {
            unit_id: d_brainless,
            start: cell(1, 0),
            goal: cell(2, 0),
        },
    )
    .map_err(|e| e.to_string())?;

    let mut d_snap = World::new(13, 2, 100).to_snapshot();
    d_snap.entities = d_arena.to_snapshot();
    d_snap.components = d_components.to_snapshot();
    d_snap.motions = d_motions.to_snapshot(&d_arena);
    d_snap.physics = PhysicsColumns::new().to_snapshot(&d_arena);
    d_snap.weapons = WeaponColumns::new().to_snapshot(&d_arena);
    d_snap.projectiles = ProjectileStore::new().to_snapshot();
    d_snap.turrets = TurretColumns::new().to_snapshot(&d_arena);
    d_snap.brains = d_brains.to_snapshot(&d_arena);
    d_snap.lifecycles = LifecycleColumns::new().to_snapshot(&d_arena);
    d_snap.vision = VisionColumns::new().to_snapshot(&d_arena);
    d_snap.shroud = ShroudGrid::empty().to_snapshot();
    d_snap.partition = d_partition.to_snapshot();
    d_snap.path_grid = dirty_grid.to_snapshot();
    d_snap.pathfinder = d_pf.to_snapshot();

    let mut d_world = World::from_snapshot(&d_snap).map_err(|e| e.to_string())?;
    assert!(d_world.path_grid().zones_dirty());
    d_world.step_tick();

    assert_eq!(
        d_world.entity_brain(d_move).map(BrainState::order),
        Some(BrainOrder::Idle)
    );
    assert_eq!(
        d_world.entity_motion(d_move).map(MotionState::waypoints),
        Some([].as_slice())
    );
    assert!(d_world.pathfinder().result(d_move).is_none());
    let d_preserved = d_world
        .pathfinder()
        .result(d_brainless)
        .ok_or_else(|| "dirty brainless path result was unexpectedly consumed".to_string())?;
    assert_eq!(d_preserved.outcome, PathOutcome::Found);
    assert_eq!(d_preserved.goal, cell(2, 0));
    Ok(())
}

#[test]
fn world_step_tick_phase8_hitscan_and_ballistic_auto_fire_respect_turret_and_order()
-> Result<(), String> {
    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let rifle_shooter = spawn_entity(&mut arena, &mut components, &mut partition, vec2(0, 0), 0)?;
    let rifle_target = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        vec2(0, 6_553_600), // 100 units north (+90 deg yaw = 16_384)
        1,
    )?;
    let cannon_shooter = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        vec2(65_536_000, 0), // 1000 units east (isolated from rifle engagement)
        0,
    )?;
    let cannon_target = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        vec2(66_846_720, 0), // 20 units east of cannon_shooter (flight_ticks = 2)
        1,
    )?;

    let mut weapons = WeaponColumns::new();
    weapons
        .attach(
            &arena,
            rifle_shooter,
            WeaponSetState::primary(WeaponKind::WepCoalitionRifle),
        )
        .map_err(|e| e.to_string())?;
    weapons
        .attach(
            &arena,
            cannon_shooter,
            WeaponSetState::primary(WeaponKind::WepCoalitionCannon),
        )
        .map_err(|e| e.to_string())?;

    let mut turrets = TurretColumns::new();
    turrets
        .attach(
            &arena,
            rifle_shooter,
            TurretState::new(TurretConfig::default()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let mut brains = BrainColumns::new();
    brains
        .attach(
            &arena,
            rifle_shooter,
            BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    brains
        .attach(
            &arena,
            cannon_shooter,
            BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let mut snap = World::new(42, 2, 100).to_snapshot();
    snap.entities = arena.to_snapshot();
    snap.components = components.to_snapshot();
    snap.motions = MotionColumns::new().to_snapshot(&arena);
    snap.physics = PhysicsColumns::new().to_snapshot(&arena);
    snap.weapons = weapons.to_snapshot(&arena);
    snap.projectiles = ProjectileStore::new().to_snapshot();
    snap.turrets = turrets.to_snapshot(&arena);
    snap.brains = brains.to_snapshot(&arena);
    snap.lifecycles = LifecycleColumns::new().to_snapshot(&arena);
    snap.vision = VisionColumns::new().to_snapshot(&arena);
    snap.shroud = ShroudGrid::empty().to_snapshot();
    snap.partition = partition.to_snapshot();

    let mut world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;

    // Tick 0: cannon fires projectile (elapsed_ticks == 0, cooldown not decremented same tick).
    // Rifle turret rotates 0 -> 1_092 and holds fire because it is not aligned.
    world.step_tick();
    assert_eq!(world.projectiles().len(), 1);
    let proj = world
        .projectiles()
        .projectiles()
        .first()
        .ok_or_else(|| "missing spawned projectile".to_string())?;
    assert_eq!(proj.weapon(), WeaponKind::WepCoalitionCannon);
    assert_eq!(proj.elapsed_ticks(), 0);
    assert_eq!(proj.flight_ticks(), 2);
    assert_eq!(
        world
            .entity_health(cannon_target)
            .map(DamageableState::current_hp)
            .map(Fixed::to_raw),
        Some(6_553_600)
    );
    assert_eq!(
        world
            .entity_weapons(cannon_shooter)
            .and_then(|ws| ws.slot(WeaponSlotIndex::Primary))
            .map(|s| s.cooldown_ticks()),
        Some(48)
    );
    assert_eq!(
        world
            .entity_turret(rifle_shooter)
            .map(|t| (t.yaw().to_raw(), t.is_aligned())),
        Some((1_092, false))
    );
    assert_eq!(
        world
            .entity_health(rifle_target)
            .map(DamageableState::current_hp)
            .map(Fixed::to_raw),
        Some(6_553_600)
    );

    // Tick 1: projectile advances to elapsed_ticks == 1; cannon cooldown decrements 48 -> 47.
    world.step_tick();
    assert_eq!(
        world
            .projectiles()
            .projectiles()
            .first()
            .map(|p| p.elapsed_ticks()),
        Some(1)
    );
    assert_eq!(
        world
            .entity_health(cannon_target)
            .map(DamageableState::current_hp)
            .map(Fixed::to_raw),
        Some(6_553_600)
    );
    assert_eq!(
        world
            .entity_weapons(cannon_shooter)
            .and_then(|ws| ws.slot(WeaponSlotIndex::Primary))
            .map(|s| s.cooldown_ticks()),
        Some(47)
    );

    // Tick 2: projectile detonates, dealing 68 dmg (4_456_448 raw) leaving 32 HP (2_097_152 raw).
    world.step_tick();
    assert!(world.projectiles().is_empty());
    assert_eq!(
        world
            .entity_health(cannon_target)
            .map(DamageableState::current_hp)
            .map(Fixed::to_raw),
        Some(2_097_152)
    );
    assert_eq!(
        world
            .entity_weapons(cannon_shooter)
            .and_then(|ws| ws.slot(WeaponSlotIndex::Primary))
            .map(|s| s.cooldown_ticks()),
        Some(46)
    );

    // Advance 11 more ticks (total 14): turret yaw = 14 * 1_092 = 15_288 (delta 1_096 > 365).
    world.step_ticks(11);
    assert_eq!(world.tick(), 14);
    assert_eq!(
        world
            .entity_turret(rifle_shooter)
            .map(|t| (t.yaw().to_raw(), t.is_aligned())),
        Some((15_288, false))
    );
    assert_eq!(
        world
            .entity_health(rifle_target)
            .map(DamageableState::current_hp)
            .map(Fixed::to_raw),
        Some(6_553_600)
    );

    // Tick 14 (15th step): turret yaw = 16_380 (delta 4 <= 365), aligned, rifle fires!
    world.step_tick();
    assert_eq!(world.tick(), 15);
    assert_eq!(
        world
            .entity_turret(rifle_shooter)
            .map(|t| (t.yaw().to_raw(), t.is_aligned())),
        Some((16_380, true))
    );
    assert_eq!(
        world
            .entity_health(rifle_target)
            .map(DamageableState::current_hp)
            .map(Fixed::to_raw),
        Some(5_636_096)
    );
    assert_eq!(
        world
            .entity_weapons(rifle_shooter)
            .and_then(|ws| ws.slot(WeaponSlotIndex::Primary))
            .map(|s| (s.ammo_in_clip(), s.cooldown_ticks())),
        Some((5, 10))
    );

    // Tick 15: rifle cooldown decrements 10 -> 9 without firing again.
    world.step_tick();
    assert_eq!(
        world
            .entity_weapons(rifle_shooter)
            .and_then(|ws| ws.slot(WeaponSlotIndex::Primary))
            .map(|s| (s.ammo_in_clip(), s.cooldown_ticks())),
        Some((5, 9))
    );
    Ok(())
}

#[test]
fn world_mid_execution_snapshot_continuation_parity_and_u64_max_tick() -> Result<(), String> {
    let mut terrain = vec![PathTerrain::Clear; 25]; // 5x5
    terrain[2] = PathTerrain::Water; // (2, 0)
    terrain[7] = PathTerrain::Water; // (2, 1)
    let mut grid = PathGrid::new(5, 5, terrain).map_err(|e| e.to_string())?;

    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let mover = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        path_cell_center(cell(0, 1)),
        0,
    )?;
    let brainless = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        path_cell_center(cell(0, 1)),
        0,
    )?;
    let shooter = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        vec2(65_536_000, 0),
        0,
    )?;
    let target = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        vec2(66_846_720, 0),
        1,
    )?;
    let _ = target;

    let mut motions = MotionColumns::new();
    motions
        .attach(
            &arena,
            mover,
            MotionState::new(LocomotorKind::Tank, Vec::new()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let mut weapons = WeaponColumns::new();
    weapons
        .attach(
            &arena,
            shooter,
            WeaponSetState::primary(WeaponKind::WepCoalitionCannon),
        )
        .map_err(|e| e.to_string())?;

    let mut turrets = TurretColumns::new();
    turrets
        .attach(
            &arena,
            shooter,
            TurretState::new(TurretConfig::default()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let mut brains = BrainColumns::new();
    let mut mover_brain = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
    mover_brain
        .set_order(BrainOrder::MoveTo(vec2(3_145_728, 1_179_648)))
        .map_err(|e| e.to_string())?;
    brains
        .attach(&arena, mover, mover_brain)
        .map_err(|e| e.to_string())?;
    brains
        .attach(
            &arena,
            shooter,
            BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let mut base_snap = World::new(99, 2, 500).to_snapshot();
    assert_eq!(SNAPSHOT_FORMAT_VERSION, 12);
    assert_eq!(base_snap.format_version, 12);
    base_snap.entities = arena.to_snapshot();
    base_snap.components = components.to_snapshot();
    base_snap.motions = motions.to_snapshot(&arena);
    base_snap.physics = PhysicsColumns::new().to_snapshot(&arena);
    base_snap.weapons = weapons.to_snapshot(&arena);
    base_snap.projectiles = ProjectileStore::new().to_snapshot();
    base_snap.turrets = turrets.to_snapshot(&arena);
    base_snap.brains = brains.to_snapshot(&arena);
    base_snap.lifecycles = LifecycleColumns::new().to_snapshot(&arena);
    base_snap.vision = VisionColumns::new().to_snapshot(&arena);
    base_snap.shroud = ShroudGrid::empty().to_snapshot();
    base_snap.partition = partition.to_snapshot();
    let mut mid_pf = Pathfinder::new();
    mid_pf
        .enqueue(
            &grid,
            PathRequest {
                unit_id: brainless,
                start: cell(0, 1),
                goal: cell(4, 1),
            },
        )
        .map_err(|e| e.to_string())?;
    let used = mid_pf
        .process_tick(&mut grid, 1)
        .map_err(|e| e.to_string())?;
    assert_eq!(used, 1);
    assert_eq!(mid_pf.active_request().map(|r| r.unit_id), Some(brainless));

    base_snap.path_grid = grid.to_snapshot();
    base_snap.pathfinder = mid_pf.to_snapshot();

    // Mid-pathfinding JSON snapshot/restore continuation parity across 30 ticks.
    let mut pf_cont = World::from_snapshot(&base_snap).map_err(|e| e.to_string())?;
    assert_eq!(
        pf_cont.pathfinder().active_request().map(|r| r.unit_id),
        Some(brainless)
    );
    let pf_json = serde_json::to_string(&pf_cont.to_snapshot()).map_err(|e| e.to_string())?;
    let pf_parsed: WorldSnapshot = serde_json::from_str(&pf_json).map_err(|e| e.to_string())?;
    let mut pf_restored = World::from_snapshot(&pf_parsed).map_err(|e| e.to_string())?;
    assert_eq!(
        pf_restored.pathfinder().active_request().map(|r| r.unit_id),
        Some(brainless)
    );
    assert_eq!(pf_cont.hash_state(), pf_restored.hash_state());
    for t in 0..30_u32 {
        pf_cont.step_tick();
        pf_restored.step_tick();
        assert_eq!(
            pf_cont.hash_state(),
            pf_restored.hash_state(),
            "post-restore mid-pathfinding divergence at step {t}"
        );
    }

    let mut uninterrupted = World::from_snapshot(&base_snap).map_err(|e| e.to_string())?;
    uninterrupted.step_ticks(2);

    let json = serde_json::to_string(&uninterrupted.to_snapshot()).map_err(|e| e.to_string())?;
    let parsed: WorldSnapshot = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    let mut restored = World::from_snapshot(&parsed).map_err(|e| e.to_string())?;
    assert_eq!(uninterrupted.hash_state(), restored.hash_state());

    for t in 0..30_u32 {
        uninterrupted.step_tick();
        restored.step_tick();
        assert_eq!(
            uninterrupted.hash_state(),
            restored.hash_state(),
            "post-restore divergence at step {t}"
        );
    }

    // Verify u64::MAX tick wraparound with live execution state.
    let mut wrap_snap = base_snap;
    wrap_snap.tick = u64::MAX - 1;
    let mut w_a = World::from_snapshot(&wrap_snap).map_err(|e| e.to_string())?;
    let mut w_b = World::from_snapshot(&wrap_snap).map_err(|e| e.to_string())?;
    w_a.step_tick();
    w_b.step_tick();
    assert_eq!(w_a.tick(), u64::MAX);
    assert_eq!(w_a.hash_state(), w_b.hash_state());

    w_a.step_tick();
    w_b.step_tick();
    assert_eq!(w_a.tick(), 0);
    assert_eq!(w_a.hash_state(), w_b.hash_state());

    w_a.step_tick();
    w_b.step_tick();
    assert_eq!(w_a.tick(), 1);
    assert_eq!(w_a.hash_state(), w_b.hash_state());
    Ok(())
}
