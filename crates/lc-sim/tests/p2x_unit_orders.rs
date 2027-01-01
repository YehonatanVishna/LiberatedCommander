// SPDX-License-Identifier: GPL-3.0-or-later

use lc_math::{Angle, Fixed, FixedVec2, LogicRng, xxhash64};
use lc_sim::{
    ArmorId, BrainColumns, BrainConfig, BrainOrder, BrainState, DamageableState, EntityArena,
    EntityColumns, EntityId, EntityTransform, LocomotorKind, MotionColumns, MotionState,
    PartitionGrid, PathCell, PathGrid, PathTerrain, Pathfinder, PhysicsColumns, ProjectileStore,
    ShroudGrid, SimCommand, TurretColumns, VisionColumns, WeaponColumns, World, WorldSnapshot,
};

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

fn build_base_snapshot(
    arena: &EntityArena,
    components: &EntityColumns,
    partition: &PartitionGrid,
    brains: &BrainColumns,
    motions: &MotionColumns,
    grid: &PathGrid,
) -> WorldSnapshot {
    let mut snap = World::new(42, 2, 100).to_snapshot();
    snap.entities = arena.to_snapshot();
    snap.components = components.to_snapshot();
    snap.motions = motions.to_snapshot(arena);
    snap.physics = PhysicsColumns::new().to_snapshot(arena);
    snap.weapons = WeaponColumns::new().to_snapshot(arena);
    snap.projectiles = ProjectileStore::new().to_snapshot();
    snap.turrets = TurretColumns::new().to_snapshot(arena);
    snap.brains = brains.to_snapshot(arena);
    snap.lifecycles = lc_sim::LifecycleColumns::new().to_snapshot(arena);
    snap.vision = VisionColumns::new().to_snapshot(arena);
    snap.shroud = ShroudGrid::empty().to_snapshot();
    snap.partition = partition.to_snapshot();
    snap.path_grid = grid.to_snapshot();
    snap.pathfinder = Pathfinder::new().to_snapshot();
    snap
}

#[test]
fn world_phase1_dispatches_unit_order_commands_and_counters() -> Result<(), String> {
    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();

    let u0 = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        FixedVec2::new(Fixed::from_int(0), Fixed::from_int(0)),
        0,
    )?;
    let u1 = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        FixedVec2::new(Fixed::from_int(10), Fixed::from_int(0)),
        0,
    )?;
    let e = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        FixedVec2::new(Fixed::from_int(500), Fixed::from_int(500)),
        1,
    )?;

    let mut brains = BrainColumns::new();
    for u in [u0, u1, e] {
        let bs = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
        brains.attach(&arena, u, bs).map_err(|e| e.to_string())?;
    }

    let motions = MotionColumns::new();
    let grid = PathGrid::new(1, 1, vec![PathTerrain::Clear]).map_err(|e| e.to_string())?;
    let snap = build_base_snapshot(&arena, &components, &partition, &brains, &motions, &grid);
    let mut world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;

    let dest_a = FixedVec2::new(Fixed::from_int(100), Fixed::from_int(200));
    world.enqueue_command(SimCommand::order_move(0, vec![u0, u1], dest_a));
    world.step_tick();
    for u in [u0, u1] {
        assert_eq!(
            world.entity_brain(u).map(BrainState::order),
            Some(BrainOrder::MoveTo(dest_a))
        );
    }
    assert_eq!(world.pending_commands(), 0);
    let s = world.to_snapshot();
    assert_eq!(s.applied_commands, 1);
    assert_eq!(s.rejected_commands, 0);

    let dest_b = FixedVec2::new(Fixed::from_int(300), Fixed::from_int(400));
    world.enqueue_command(SimCommand::order_attack_move(0, vec![u0, u1], dest_b));
    world.step_tick();
    for u in [u0, u1] {
        assert_eq!(
            world.entity_brain(u).map(BrainState::order),
            Some(BrainOrder::AttackMove(dest_b))
        );
    }
    let s = world.to_snapshot();
    assert_eq!(s.applied_commands, 2);

    world.enqueue_command(SimCommand::order_attack(0, vec![u0, u1], e));
    world.step_tick();
    for u in [u0, u1] {
        assert_eq!(
            world.entity_brain(u).map(BrainState::order),
            Some(BrainOrder::AttackTarget(e))
        );
        assert_eq!(
            world.entity_brain(u).map(BrainState::acquired_target),
            Some(None)
        );
    }
    let s = world.to_snapshot();
    assert_eq!(s.applied_commands, 3);

    world.enqueue_command(SimCommand::order_guard(0, vec![u0, u1]));
    world.step_tick();
    assert_eq!(
        world.entity_brain(u0).map(BrainState::order),
        Some(BrainOrder::Guard(FixedVec2::new(
            Fixed::from_int(0),
            Fixed::from_int(0)
        )))
    );
    assert_eq!(
        world.entity_brain(u1).map(BrainState::order),
        Some(BrainOrder::Guard(FixedVec2::new(
            Fixed::from_int(10),
            Fixed::from_int(0)
        )))
    );
    let s = world.to_snapshot();
    assert_eq!(s.applied_commands, 4);

    world.enqueue_command(SimCommand::order_stop(0, vec![u0, u1]));
    world.step_tick();
    for u in [u0, u1] {
        assert_eq!(
            world.entity_brain(u).map(BrainState::order),
            Some(BrainOrder::Idle)
        );
        assert_eq!(
            world.entity_brain(u).map(BrainState::acquired_target),
            Some(None)
        );
    }
    let s = world.to_snapshot();
    assert_eq!(s.applied_commands, 5);
    assert_eq!(s.rejected_commands, 0);
    Ok(())
}

#[test]
fn world_rejects_malformed_orders_atomically_and_counts_rejections() -> Result<(), String> {
    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();

    let u0 = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        FixedVec2::new(Fixed::from_int(0), Fixed::from_int(0)),
        0,
    )?;
    let brainless = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        FixedVec2::new(Fixed::from_int(10), Fixed::from_int(0)),
        0,
    )?;
    let e = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        FixedVec2::new(Fixed::from_int(500), Fixed::from_int(500)),
        1,
    )?;

    let mut brains = BrainColumns::new();
    let bs = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
    brains.attach(&arena, u0, bs).map_err(|e| e.to_string())?;
    let bs = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
    brains.attach(&arena, e, bs).map_err(|e| e.to_string())?;
    // brainless no brain

    let motions = MotionColumns::new();
    let grid = PathGrid::new(1, 1, vec![PathTerrain::Clear]).map_err(|e| e.to_string())?;
    let snap = build_base_snapshot(&arena, &components, &partition, &brains, &motions, &grid);
    let mut world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;

    let far_dest = FixedVec2::new(Fixed::from_int(999), Fixed::from_int(999));
    world.enqueue_command(SimCommand::order_move(0, vec![u0], far_dest));
    world.step_tick();
    assert_eq!(
        world.entity_brain(u0).map(BrainState::order),
        Some(BrainOrder::MoveTo(far_dest))
    );
    let s = world.to_snapshot();
    assert_eq!(s.applied_commands, 1);
    assert_eq!(s.rejected_commands, 0);

    // enqueue 6 rejected in one tick
    world.enqueue_command(SimCommand::order_stop(2, vec![u0]));
    world.enqueue_command(SimCommand::order_move(0, vec![], far_dest));
    world.enqueue_command(SimCommand::order_move(0, vec![e], far_dest));
    world.enqueue_command(SimCommand::order_move(0, vec![brainless], far_dest));
    world.enqueue_command(SimCommand::order_attack(0, vec![u0], u0));
    world.enqueue_command(SimCommand::order_attack(0, vec![u0, brainless], e));

    world.step_tick();
    let s = world.to_snapshot();
    assert_eq!(s.applied_commands, 1);
    assert_eq!(s.rejected_commands, 6);
    assert_eq!(world.pending_commands(), 0);
    assert_eq!(
        world.entity_brain(u0).map(BrainState::order),
        Some(BrainOrder::MoveTo(far_dest))
    );

    world.enqueue_command(SimCommand::order_stop(0, vec![u0]));
    world.step_tick();
    let s = world.to_snapshot();
    assert_eq!(s.applied_commands, 2);
    assert_eq!(s.rejected_commands, 6);
    assert_eq!(
        world.entity_brain(u0).map(BrainState::order),
        Some(BrainOrder::Idle)
    );
    Ok(())
}

#[test]
fn world_order_command_snapshot_json_hash_and_canonical_bytes() -> Result<(), String> {
    let rng_state = LogicRng::from_seed(42).state();
    let mut empty_bytes = Vec::new();
    empty_bytes.extend_from_slice(&[0_u8; 8]); // empty arena
    empty_bytes.extend_from_slice(&[0_u8; 4]); // empty components
    empty_bytes.extend_from_slice(&[0_u8; 4]); // empty motions
    empty_bytes.extend_from_slice(&[0_u8; 4]); // empty physics
    empty_bytes.extend_from_slice(&[0_u8; 4]); // empty weapons
    empty_bytes.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]); // empty projectiles
    empty_bytes.extend_from_slice(&[0_u8; 4]); // empty turrets
    empty_bytes.extend_from_slice(&[0_u8; 4]); // empty brains
    empty_bytes.extend_from_slice(&[0_u8; 4]); // empty lifecycles
    empty_bytes.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]); // empty debris
    empty_bytes.extend_from_slice(&[0_u8; 4]); // empty death events
    empty_bytes.extend_from_slice(&[0_u8; 4]); // empty vision
    empty_bytes.extend_from_slice(&[0_u8; 12]); // empty shroud dims
    empty_bytes.extend_from_slice(&[30, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]); // shroud persist + next_id
    empty_bytes.extend_from_slice(&[0_u8; 20]); // empty shroud vecs
    empty_bytes.extend_from_slice(&[0_u8; 4]); // empty partition
    empty_bytes.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0]); // empty path_grid
    empty_bytes.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0]); // empty pathfinder
    empty_bytes.extend_from_slice(&[0_u8; 8]); // tick
    empty_bytes.extend_from_slice(&42_u64.to_le_bytes()); // seed
    for word in rng_state {
        empty_bytes.extend_from_slice(&word.to_le_bytes());
    }
    empty_bytes.extend_from_slice(&[2, 0, 0, 0, 100, 0, 0, 0, 100, 0, 0, 0]); // treasuries
    empty_bytes.extend_from_slice(&[0, 0, 0, 0]); // pending commands
    empty_bytes.extend_from_slice(&[0_u8; 8]); // applied
    empty_bytes.extend_from_slice(&[0_u8; 8]); // rejected
    assert_eq!(empty_bytes.len(), 214);
    let empty_world = World::new(42, 2, 100);
    assert_eq!(
        empty_world.hash_state(),
        xxhash64(0x4C43_2026_0001_0001, &empty_bytes)
    );

    let mut world = World::new(42, 2, 100);
    let units = vec![EntityId::new(5, 6), EntityId::new(1, 2)];
    assert!(world.enqueue_command(SimCommand::order_move(
        0,
        units,
        FixedVec2::new(Fixed::from_raw(-7), Fixed::from_raw(98_304)),
    )));
    let mut expected = empty_bytes[..empty_bytes.len() - 20].to_vec();
    expected.extend_from_slice(&1_u32.to_le_bytes());
    expected.extend_from_slice(&[3_u8]);
    expected.extend_from_slice(&0_u32.to_le_bytes());
    expected.extend_from_slice(&2_u32.to_le_bytes());
    expected.extend_from_slice(&5_u32.to_le_bytes());
    expected.extend_from_slice(&6_u32.to_le_bytes());
    expected.extend_from_slice(&1_u32.to_le_bytes());
    expected.extend_from_slice(&2_u32.to_le_bytes());
    expected.extend_from_slice(&(-7_i32).to_le_bytes());
    expected.extend_from_slice(&98_304_i32.to_le_bytes());
    expected.extend_from_slice(&0_u64.to_le_bytes());
    expected.extend_from_slice(&0_u64.to_le_bytes());
    assert_eq!(expected.len(), 247);
    assert_eq!(
        world.hash_state(),
        xxhash64(0x4C43_2026_0001_0001, &expected)
    );

    let mk = |cmd: SimCommand| -> u64 {
        let mut wld = World::new(42, 2, 100);
        assert!(wld.enqueue_command(cmd));
        wld.hash_state()
    };
    let dest = FixedVec2::new(Fixed::from_raw(1), Fixed::from_raw(2));
    let hashes = [
        mk(SimCommand::order_move(0, vec![EntityId::new(1, 1)], dest)),
        mk(SimCommand::order_attack_move(
            0,
            vec![EntityId::new(1, 1)],
            dest,
        )),
        mk(SimCommand::order_move(
            0,
            vec![EntityId::new(1, 1)],
            FixedVec2::new(Fixed::from_raw(2), Fixed::from_raw(2)),
        )),
        mk(SimCommand::order_move(
            0,
            vec![EntityId::new(1, 1)],
            FixedVec2::new(Fixed::from_raw(1), Fixed::from_raw(3)),
        )),
        mk(SimCommand::order_move(1, vec![EntityId::new(1, 1)], dest)),
        mk(SimCommand::order_move(0, vec![EntityId::new(2, 1)], dest)),
        mk(SimCommand::order_move(0, vec![EntityId::new(1, 2)], dest)),
        mk(SimCommand::order_move(
            0,
            vec![EntityId::new(1, 1), EntityId::new(3, 1)],
            dest,
        )),
        mk(SimCommand::order_move(
            0,
            vec![EntityId::new(3, 1), EntityId::new(1, 1)],
            dest,
        )),
        mk(SimCommand::order_attack(
            0,
            vec![EntityId::new(1, 1)],
            EntityId::new(2, 3),
        )),
        mk(SimCommand::order_attack(
            0,
            vec![EntityId::new(1, 1)],
            EntityId::new(3, 3),
        )),
        mk(SimCommand::order_attack(
            0,
            vec![EntityId::new(1, 1)],
            EntityId::new(2, 4),
        )),
        mk(SimCommand::order_stop(0, vec![EntityId::new(1, 1)])),
        mk(SimCommand::order_guard(0, vec![EntityId::new(1, 1)])),
        mk(SimCommand::GrantCredits {
            player: 0,
            amount: 1,
        }),
        mk(SimCommand::SpendCredits { player: 0, cost: 1 }),
    ];
    for i in 0..hashes.len() {
        for j in (i + 1)..hashes.len() {
            assert_ne!(hashes[i], hashes[j], "hash collision at {} {}", i, j);
        }
    }

    // JSON roundtrip all 7 variants pending in one world
    let mut world2 = World::new(42, 2, 100);
    world2.enqueue_command(SimCommand::GrantCredits {
        player: 0,
        amount: 1,
    });
    world2.enqueue_command(SimCommand::SpendCredits { player: 0, cost: 1 });
    world2.enqueue_command(SimCommand::order_move(
        0,
        vec![EntityId::new(1, 2)],
        FixedVec2::ZERO,
    ));
    world2.enqueue_command(SimCommand::order_attack_move(
        0,
        vec![EntityId::new(1, 2)],
        FixedVec2::ZERO,
    ));
    world2.enqueue_command(SimCommand::order_attack(
        0,
        vec![EntityId::new(1, 2)],
        EntityId::new(3, 4),
    ));
    world2.enqueue_command(SimCommand::order_stop(0, vec![EntityId::new(1, 2)]));
    world2.enqueue_command(SimCommand::order_guard(0, vec![EntityId::new(1, 2)]));
    assert_eq!(world2.pending_commands(), 7);
    let snap = world2.to_snapshot();
    let bytes = serde_json::to_vec(&snap).map_err(|e| e.to_string())?;
    let snap2: WorldSnapshot = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let restored = World::from_snapshot(&snap2).map_err(|e| e.to_string())?;
    assert_eq!(restored.hash_state(), world2.hash_state());
    assert_eq!(restored.to_snapshot(), snap);
    assert_eq!(
        serde_json::to_vec(&restored.to_snapshot()).map_err(|e| e.to_string())?,
        bytes
    );
    assert_eq!(restored.pending_commands(), 7);

    // compatibility: existing GrantCredits/SpendCredits only snapshot restores at format_version 12
    let mut world3 = World::new(42, 2, 100);
    world3.enqueue_command(SimCommand::GrantCredits {
        player: 0,
        amount: 5,
    });
    world3.enqueue_command(SimCommand::SpendCredits { player: 0, cost: 3 });
    let snap3 = world3.to_snapshot();
    assert_eq!(snap3.format_version, 12);
    let bytes3 = serde_json::to_vec(&snap3).map_err(|e| e.to_string())?;
    let snap3b: WorldSnapshot = serde_json::from_slice(&bytes3).map_err(|e| e.to_string())?;
    let restored3 = World::from_snapshot(&snap3b).map_err(|e| e.to_string())?;
    assert_eq!(restored3.hash_state(), world3.hash_state());
    Ok(())
}

#[test]
fn world_order_command_execution_and_snapshot_continuation_parity() -> Result<(), String> {
    use lc_sim::path_cell_center as pcc;
    // 5x5 all Clear
    let terrain = vec![PathTerrain::Clear; 25];
    let grid = PathGrid::new(5, 5, terrain).map_err(|e| e.to_string())?;

    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();

    let start_pos = pcc(PathCell { x: 0, y: 0 });
    // start_pos = (5,5) if path_cell_center? Actually path_cell_center returns center. Use Fixed::from_int(5)?
    // We'll use path_cell_center to match.
    let unit = spawn_entity(&mut arena, &mut components, &mut partition, start_pos, 0)?;

    let mut brains = BrainColumns::new();
    let bs = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
    brains.attach(&arena, unit, bs).map_err(|e| e.to_string())?;

    let mut motions = MotionColumns::new();
    motions
        .attach(
            &arena,
            unit,
            MotionState::new(LocomotorKind::BasicHuman, Vec::new()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let snap = build_base_snapshot(&arena, &components, &partition, &brains, &motions, &grid);
    let mut world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;

    let dest = FixedVec2::new(Fixed::from_int(25), Fixed::from_int(5));
    assert!(world.enqueue_command(SimCommand::order_move(0, vec![unit], dest)));
    for _ in 0..4 {
        world.step_tick();
    }
    assert_eq!(
        world.entity_brain(unit).map(BrainState::order),
        Some(BrainOrder::MoveTo(dest))
    );
    let pos = world
        .entity_transform(unit)
        .map(EntityTransform::position)
        .ok_or("missing transform")?;
    assert!(pos.x.to_raw() > (5 << 16));
    assert_eq!(pos.y.to_raw(), 5 << 16);
    let wps = world
        .entity_motion(unit)
        .map(MotionState::waypoints)
        .ok_or("missing motion")?;
    assert!(!wps.is_empty());
    assert_eq!(wps.last().copied(), Some(dest));

    let snap4 = world.to_snapshot();
    let bytes4 = serde_json::to_vec(&snap4).map_err(|e| e.to_string())?;
    let snap4b: WorldSnapshot = serde_json::from_slice(&bytes4).map_err(|e| e.to_string())?;
    let mut restored = World::from_snapshot(&snap4b).map_err(|e| e.to_string())?;
    assert_eq!(restored.hash_state(), world.hash_state());

    let mut saw_in_arrival_while_moveto = false;
    for _ in 0..80 {
        world.step_tick();
        restored.step_tick();
        assert_eq!(restored.hash_state(), world.hash_state());
        let p = world
            .entity_transform(unit)
            .map(EntityTransform::position)
            .ok_or("missing transform")?;
        if world.entity_brain(unit).map(BrainState::order) == Some(BrainOrder::MoveTo(dest))
            && lc_sim::is_within_radius_2d(p, dest, lc_sim::BRAIN_ARRIVAL_RADIUS)
        {
            saw_in_arrival_while_moveto = true;
        }
    }
    let final_pos = world
        .entity_transform(unit)
        .map(EntityTransform::position)
        .ok_or("missing transform")?;
    assert!(saw_in_arrival_while_moveto);
    assert_eq!(
        world.entity_brain(unit).map(BrainState::order),
        Some(BrainOrder::Idle)
    );
    assert!(final_pos.x.to_raw() > (20 << 16));

    let mut w = world;
    let dest2 = FixedVec2::new(Fixed::from_int(45), Fixed::from_int(45));
    assert!(w.enqueue_command(SimCommand::order_move(0, vec![unit], dest2)));
    for _ in 0..5 {
        w.step_tick();
    }
    let mid_wps = w
        .entity_motion(unit)
        .map(MotionState::waypoints)
        .ok_or("missing motion")?;
    assert!(!mid_wps.is_empty());
    assert!(w.enqueue_command(SimCommand::order_stop(0, vec![unit])));
    w.step_tick();
    assert_eq!(
        w.entity_brain(unit).map(BrainState::order),
        Some(BrainOrder::Idle)
    );
    assert_eq!(
        w.entity_motion(unit).map(MotionState::waypoints),
        Some([].as_slice())
    );

    let mut positions: Vec<i32> = Vec::new();
    for _ in 0..30 {
        let p = w
            .entity_transform(unit)
            .map(EntityTransform::position)
            .ok_or("missing transform")?
            .x
            .to_raw();
        positions.push(p);
        w.step_tick();
    }
    let last = positions.last().copied().ok_or("missing last position")?;
    let prev = positions
        .len()
        .checked_sub(2)
        .and_then(|i| positions.get(i))
        .copied()
        .ok_or("missing previous position")?;
    let first = positions.first().copied().ok_or("missing first position")?;
    assert_eq!(last, prev);
    assert!(positions.iter().any(|&p| p != first));
    assert_eq!(
        w.entity_motion(unit).map(|m| m.current_speed().to_raw()),
        Some(0)
    );
    let finalp = w
        .entity_transform(unit)
        .map(EntityTransform::position)
        .ok_or("missing transform")?;
    assert!(!lc_sim::is_within_radius_2d(
        finalp,
        dest2,
        lc_sim::BRAIN_ARRIVAL_RADIUS
    ));
    Ok(())
}
