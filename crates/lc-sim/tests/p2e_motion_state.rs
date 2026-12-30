// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for `INC-P2-E` (locomotor profiles, motion columns, world integration).

use lc_math::{Angle, Fixed, FixedVec2, LogicRng, xxhash64};
use lc_sim::{
    ArmorId, BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION, BrainColumnsSnapshot,
    DEFAULT_UNLOOK_PERSIST_TICKS, DamageableState, ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION,
    EntityArena, EntityColumns, EntityColumnsSnapshot, EntityId, EntityTransform,
    LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION, LifecycleColumnsSnapshot, LocomotorKind,
    MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION, MotionColumns, MotionColumnsSnapshot,
    MotionSlotSnapshot, MotionState, MotionWaypointSnapshot,
    PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, PartitionGrid, PhysicsColumnsSnapshot,
    SHROUD_GRID_SNAPSHOT_FORMAT_VERSION, SNAPSHOT_FORMAT_VERSION, ShroudGridSnapshot,
    TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION, TurretColumnsSnapshot,
    VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION, VisionColumnsSnapshot,
    WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION, WeaponColumnsSnapshot, World, WorldSnapshot,
};

fn apply_motion_entity(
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

fn motion_world_fixture() -> Result<(WorldSnapshot, EntityId, MotionState), String> {
    let mut arena = EntityArena::new();
    let mut columns = EntityColumns::new();
    let health = DamageableState::new(
        Fixed::from_int(100),
        Fixed::from_int(100),
        ArmorId::ArmorDefault,
    )
    .map_err(|e| e.to_string())?;
    let id = columns
        .spawn(
            &mut arena,
            EntityTransform::new(FixedVec2::ZERO, Fixed::ZERO, Angle::ZERO),
            0,
            0,
            health,
        )
        .map_err(|e| e.to_string())?;
    if id != EntityId::new(0, 1) {
        return Err(format!("unexpected fixture entity id {id}"));
    }
    let mut grid = PartitionGrid::new();
    grid.insert(id, FixedVec2::ZERO)
        .map_err(|e| e.to_string())?;
    let motion = MotionState::with_speed(
        LocomotorKind::Tank,
        Fixed::ZERO,
        vec![FixedVec2::new(Fixed::from_raw(131_072), Fixed::ZERO)],
    )
    .map_err(|e| e.to_string())?;
    let mut motions = MotionColumns::new();
    motions
        .attach(&arena, id, motion.clone())
        .map_err(|e| e.to_string())?;
    let mut snap = World::new(42, 2, 100).to_snapshot();
    apply_motion_entity(&mut snap, &arena, &columns, &grid, &motions);
    Ok((snap, id, motion))
}

fn motion_slot_mut(snap: &mut MotionColumnsSnapshot) -> Result<&mut MotionSlotSnapshot, String> {
    let Some(entry) = snap.slots.get_mut(0) else {
        return Err("motion slot 0 missing".to_string());
    };
    match entry {
        Some(slot) => Ok(slot),
        None => Err("motion slot 0 not present".to_string()),
    }
}

#[test]
fn p2e_world_snapshot_and_hash_cover_motions() -> Result<(), String> {
    let empty_world = World::new(42, 2, 100);
    assert_eq!(SNAPSHOT_FORMAT_VERSION, 12);
    let empty_snap = empty_world.to_snapshot();
    assert_eq!(
        empty_snap.motions,
        MotionColumns::new().to_snapshot(&EntityArena::new())
    );
    assert_eq!(empty_snap.motions.format_version, 1);
    assert_eq!(
        empty_snap.motions.format_version,
        MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION
    );
    assert!(empty_snap.motions.slots.is_empty());
    assert_eq!(empty_world.motions().slot_count(), 0);
    assert_eq!(empty_world.motions().live_count(), 0);
    assert_eq!(empty_world.entity_motion(EntityId::new(0, 1)), None);

    let (snap, id, motion_state) = motion_world_fixture()?;
    let world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    assert_eq!(world.to_snapshot(), snap);
    let bytes = serde_json::to_vec(&snap).map_err(|e| e.to_string())?;
    let parsed: WorldSnapshot = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    assert_eq!(parsed, snap);
    assert_eq!(world.entity_motion(id), Some(&motion_state));
    assert_eq!(world.motions().live_count(), 1);
    let empty_hash = empty_world.hash_state();
    let base_hash = world.hash_state();
    assert_ne!(base_hash, empty_hash);

    let snap_json = serde_json::to_vec(&snap).map_err(|e| e.to_string())?;
    let assert_mutated = |mutated: &WorldSnapshot, label: &str| -> Result<World, String> {
        assert_ne!(mutated, &snap, "{label} mutation had no effect");
        let mutated_json = serde_json::to_vec(mutated).map_err(|e| e.to_string())?;
        assert_ne!(
            mutated_json, snap_json,
            "{label} JSON encoding did not change"
        );
        let recovered =
            World::from_snapshot(mutated).map_err(|e| format!("{label} restore failed: {e}"))?;
        assert_ne!(
            recovered.hash_state(),
            base_hash,
            "{label} hash did not change"
        );
        assert_eq!(
            recovered.to_snapshot(),
            *mutated,
            "{label} snapshot roundtrip mismatch"
        );
        Ok(recovered)
    };

    let mut waypoint_changed = snap.clone();
    let waypoint_slot = motion_slot_mut(&mut waypoint_changed.motions)?;
    let Some(waypoint) = waypoint_slot.waypoints.first_mut() else {
        return Err("fixture waypoint missing".to_string());
    };
    waypoint.x = 131_073;
    assert_mutated(&waypoint_changed, "waypoint x")?;

    let mut speed_changed = snap.clone();
    let speed_slot = motion_slot_mut(&mut speed_changed.motions)?;
    speed_slot.current_speed = 500;
    assert_mutated(&speed_changed, "current_speed")?;

    let mut heli_changed = snap.clone();
    let heli_slot = motion_slot_mut(&mut heli_changed.motions)?;
    heli_slot.locomotor_code = 2;
    heli_slot.current_speed = 500;
    assert_mutated(&heli_changed, "Heli locomotor")?;

    let mut motion_removed = snap.clone();
    let Some(removed_slot) = motion_removed.motions.slots.get_mut(0) else {
        return Err("fixture motion slot 0 missing".to_string());
    };
    *removed_slot = None;
    assert_mutated(&motion_removed, "motion removed")?;

    let mut waypoint_y_changed = snap.clone();
    let y_slot = motion_slot_mut(&mut waypoint_y_changed.motions)?;
    let Some(y_waypoint) = y_slot.waypoints.first_mut() else {
        return Err("fixture waypoint missing".to_string());
    };
    y_waypoint.y = 7;
    assert_mutated(&waypoint_y_changed, "waypoint y")?;

    let mut waypoints_cleared = snap.clone();
    let cleared_slot = motion_slot_mut(&mut waypoints_cleared.motions)?;
    cleared_slot.waypoints.clear();
    assert_mutated(&waypoints_cleared, "waypoints cleared")?;
    Ok(())
}

#[test]
fn p2e_world_hash_matches_manual_canonical_bytes_with_motion() -> Result<(), String> {
    let (snap, _id, _motion_state) = motion_world_fixture()?;
    let world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    assert_eq!(world.to_snapshot(), snap);

    let rng_state = LogicRng::from_seed(42).state();
    let mut expected: Vec<u8> = Vec::new();
    // Arena: 1 slot, generation 1 alive, empty free list.
    expected.extend_from_slice(&[1, 0, 0, 0]);
    expected.extend_from_slice(&[1, 0, 0, 0]);
    expected.extend_from_slice(&[1]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    // Components: 1 slot, present, origin transform, owner 0, template 0, 39-byte health.
    expected.extend_from_slice(&[1, 0, 0, 0]);
    expected.extend_from_slice(&[1]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0]);
    expected.extend_from_slice(&[0, 0, 100, 0]);
    expected.extend_from_slice(&[0, 0, 100, 0]);
    expected.extend_from_slice(&[0, 0, 100, 0]);
    expected.extend_from_slice(&[0, 0, 0]);
    expected.extend_from_slice(&[0_u8; 24]);
    // Motion: 1 slot, present gen 1, Tank, speed 0, 1 waypoint at (131072, 0).
    expected.extend_from_slice(&[1, 0, 0, 0]);
    expected.extend_from_slice(&[1]);
    expected.extend_from_slice(&[1, 0, 0, 0]);
    expected.extend_from_slice(&[5]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    expected.extend_from_slice(&[1, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0, 2, 0]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    // Physics columns: 1 slot, absent.
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    // Weapon columns: 1 slot, absent.
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    // Projectile store: empty (next_id 1, len 0).
    expected.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // Turret columns: 1 slot, absent.
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    // Brain columns: 1 slot, absent.
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    // Lifecycle columns: 1 slot, absent.
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    // Debris store: empty (next_id 1, len 0).
    expected.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // Death events: empty.
    expected.extend_from_slice(&[0, 0, 0, 0]);
    // Vision columns: 1 slot, absent.
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    // Shroud grid: empty (44B).
    expected.extend_from_slice(&[0_u8; 12]);
    expected.extend_from_slice(&[30, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
    expected.extend_from_slice(&[0_u8; 20]);
    // Partition: 1 cell at (0,0) holding entity 0:1.
    expected.extend_from_slice(&[1, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    expected.extend_from_slice(&[1, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    expected.extend_from_slice(&[1, 0, 0, 0]);
    // Path grid: empty grid (width 0, height 0, zones_dirty false).
    expected.extend_from_slice(&[0, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    expected.extend_from_slice(&[0]);
    // Pathfinder: empty queue, inactive, no results.
    expected.extend_from_slice(&[0, 0, 0, 0]);
    expected.extend_from_slice(&[0]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    // World scalar fields.
    expected.extend_from_slice(&[0_u8; 8]);
    expected.extend_from_slice(&42_u64.to_le_bytes());
    for word in rng_state {
        expected.extend_from_slice(&word.to_le_bytes());
    }
    expected.extend_from_slice(&[2, 0, 0, 0]);
    expected.extend_from_slice(&[100, 0, 0, 0]);
    expected.extend_from_slice(&[100, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    expected.extend_from_slice(&[0_u8; 8]);
    expected.extend_from_slice(&[0_u8; 8]);
    assert_eq!(expected.len(), 327);
    assert_eq!(
        world.hash_state(),
        xxhash64(0x4C43_2026_0001_0001, &expected)
    );

    let mut detached = snap.clone();
    let Some(detached_slot) = detached.motions.slots.get_mut(0) else {
        return Err("fixture motion slot 0 missing".to_string());
    };
    *detached_slot = None;
    assert_ne!(detached, snap);
    let detached_world = World::from_snapshot(&detached).map_err(|e| e.to_string())?;
    assert_eq!(detached_world.to_snapshot(), detached);
    assert_ne!(detached_world.hash_state(), world.hash_state());
    Ok(())
}

#[test]
fn p2e_world_snapshot_validation_rejects_motion_inconsistency() -> Result<(), String> {
    let (base, id, _motion_state) = motion_world_fixture()?;
    assert!(World::from_snapshot(&base).is_ok());
    let base_world = World::from_snapshot(&base).map_err(|e| e.to_string())?;
    let base_hash = base_world.hash_state();
    let assert_invalid = |mutated: &WorldSnapshot, label: &str| {
        assert_ne!(mutated, &base, "{label} mutation had no effect");
        assert!(
            World::from_snapshot(mutated).is_err(),
            "expected error for {label}"
        );
    };

    let mut old_version = base.clone();
    old_version.format_version = 4;
    assert_invalid(&old_version, "old world format_version");

    let mut bad_motion_version = base.clone();
    bad_motion_version.motions.format_version = 2;
    assert_invalid(&bad_motion_version, "motions format_version");

    let mut missing_slots = base.clone();
    missing_slots.motions.slots.clear();
    assert_invalid(&missing_slots, "motions slots cleared");

    let mut extra_slots = base.clone();
    extra_slots.motions.slots.push(None);
    assert_invalid(&extra_slots, "motions slots extended");

    let mut zero_generation = base.clone();
    let zero_slot = motion_slot_mut(&mut zero_generation.motions)?;
    zero_slot.owner_generation = 0;
    assert_invalid(&zero_generation, "owner_generation zero");

    let mut future_generation = base.clone();
    let future_slot = motion_slot_mut(&mut future_generation.motions)?;
    future_slot.owner_generation = 2;
    assert_invalid(&future_generation, "future owner_generation");

    let mut max_generation_alive = base.clone();
    let max_alive_slot = motion_slot_mut(&mut max_generation_alive.motions)?;
    max_alive_slot.owner_generation = u32::MAX;
    assert_invalid(
        &max_generation_alive,
        "u32::MAX owner_generation on live gen 1 slot",
    );

    let mut code_7 = base.clone();
    let code_7_slot = motion_slot_mut(&mut code_7.motions)?;
    code_7_slot.locomotor_code = 7;
    assert_invalid(&code_7, "locomotor code 7");

    let mut code_255 = base.clone();
    let code_255_slot = motion_slot_mut(&mut code_255.motions)?;
    code_255_slot.locomotor_code = 255;
    assert_invalid(&code_255, "locomotor code 255");

    let mut negative_speed = base.clone();
    let negative_slot = motion_slot_mut(&mut negative_speed.motions)?;
    negative_slot.current_speed = -1;
    assert_invalid(&negative_speed, "negative current_speed");

    let mut over_speed = base.clone();
    let over_slot = motion_slot_mut(&mut over_speed.motions)?;
    over_slot.current_speed = 96_120;
    assert_invalid(&over_speed, "Tank speed over max_speed_bound");

    let mut too_many_waypoints = base.clone();
    let waypoints_slot = motion_slot_mut(&mut too_many_waypoints.motions)?;
    waypoints_slot.waypoints = vec![MotionWaypointSnapshot { x: 0, y: 0 }; 257];
    assert_invalid(&too_many_waypoints, "waypoint cap exceeded");

    let mut motion_absent = base.clone();
    let Some(absent_slot) = motion_absent.motions.slots.get_mut(0) else {
        return Err("base snapshot missing motion slot 0".to_string());
    };
    *absent_slot = None;
    assert_ne!(motion_absent, base);
    let restored_absent = World::from_snapshot(&motion_absent).map_err(|e| e.to_string())?;
    assert_eq!(restored_absent.entity_motion(id), None);
    assert_eq!(restored_absent.motions().live_count(), 0);
    assert_ne!(restored_absent.hash_state(), base_hash);

    let mut speed_at_bound = base.clone();
    let bound_slot = motion_slot_mut(&mut speed_at_bound.motions)?;
    bound_slot.current_speed = 96_119;
    assert_ne!(speed_at_bound, base);
    let restored_bound = World::from_snapshot(&speed_at_bound).map_err(|e| e.to_string())?;
    assert_eq!(
        restored_bound
            .entity_motion(id)
            .map(|state| state.current_speed().to_raw()),
        Some(96_119)
    );

    let mut waypoints_at_cap = base.clone();
    let cap_slot = motion_slot_mut(&mut waypoints_at_cap.motions)?;
    cap_slot.waypoints = vec![MotionWaypointSnapshot { x: 0, y: 0 }; 256];
    assert_ne!(waypoints_at_cap, base);
    let restored_waypoints = World::from_snapshot(&waypoints_at_cap).map_err(|e| e.to_string())?;
    assert_eq!(
        restored_waypoints
            .entity_motion(id)
            .map(|state| state.waypoints().len()),
        Some(256)
    );

    let mut dead_arena = EntityArena::new();
    let dead_id = dead_arena.alloc().map_err(|e| e.to_string())?;
    assert_eq!(dead_id, EntityId::new(0, 1));
    assert!(dead_arena.free(dead_id));
    let mut stale_world = World::new(42, 2, 100).to_snapshot();
    stale_world.entities = dead_arena.to_snapshot();
    stale_world.components = EntityColumnsSnapshot {
        format_version: ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    stale_world.partition = PartitionGrid::new().to_snapshot();
    stale_world.motions = MotionColumnsSnapshot {
        format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![Some(MotionSlotSnapshot {
            owner_generation: 1,
            locomotor_code: 5,
            current_speed: 0,
            waypoints: Vec::new(),
        })],
    };
    stale_world.physics = PhysicsColumnsSnapshot {
        format_version: PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    stale_world.weapons = WeaponColumnsSnapshot {
        format_version: WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    stale_world.turrets = TurretColumnsSnapshot {
        format_version: TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    stale_world.brains = BrainColumnsSnapshot {
        format_version: BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    stale_world.lifecycles = LifecycleColumnsSnapshot {
        format_version: LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    stale_world.vision = VisionColumnsSnapshot {
        format_version: VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    stale_world.shroud = ShroudGridSnapshot {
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
    let restored_dead = World::from_snapshot(&stale_world).map_err(|e| e.to_string())?;
    assert_eq!(restored_dead.to_snapshot(), stale_world);
    assert_eq!(restored_dead.entity_motion(dead_id), None);
    assert_eq!(restored_dead.motions().live_count(), 1);
    let mut stale_equal_dead = stale_world.clone();
    let equal_dead_slot = motion_slot_mut(&mut stale_equal_dead.motions)?;
    equal_dead_slot.owner_generation = 2;
    assert_ne!(stale_equal_dead, stale_world);
    assert!(World::from_snapshot(&stale_equal_dead).is_err());
    let mut stale_future_dead = stale_world.clone();
    let future_dead_slot = motion_slot_mut(&mut stale_future_dead.motions)?;
    future_dead_slot.owner_generation = 3;
    assert_ne!(stale_future_dead, stale_world);
    assert!(World::from_snapshot(&stale_future_dead).is_err());

    let mut heli_valid = base.clone();
    let heli_slot = motion_slot_mut(&mut heli_valid.motions)?;
    heli_slot.locomotor_code = 2;
    heli_slot.current_speed = 500;
    assert_ne!(heli_valid, base);
    let restored_heli = World::from_snapshot(&heli_valid).map_err(|e| e.to_string())?;
    let heli_state = restored_heli
        .entity_motion(id)
        .ok_or_else(|| "missing Heli motion".to_string())?;
    assert_eq!(heli_state.locomotor(), LocomotorKind::Heli);
    assert_eq!(heli_state.current_speed().to_raw(), 500);

    let base_json = serde_json::to_value(&base).map_err(|e| e.to_string())?;
    let mut extra_root = base_json.clone();
    let Some(root_obj) = extra_root.as_object_mut() else {
        return Err("world snapshot JSON is not an object".to_string());
    };
    root_obj.insert("unknown_root".to_string(), serde_json::Value::Bool(true));
    let parsed_root: WorldSnapshot =
        serde_json::from_value(extra_root).map_err(|e| e.to_string())?;
    assert_eq!(parsed_root, base);
    assert!(World::from_snapshot(&parsed_root).is_ok());

    let mut nested_slot_extra = base_json.clone();
    let Some(slot_value) = nested_slot_extra.pointer_mut("/motions/slots/0") else {
        return Err("missing /motions/slots/0 in base JSON".to_string());
    };
    let Some(slot_obj) = slot_value.as_object_mut() else {
        return Err("motion slot JSON is not an object".to_string());
    };
    slot_obj.insert("extra".to_string(), serde_json::Value::Bool(true));
    assert!(serde_json::from_value::<WorldSnapshot>(nested_slot_extra).is_err());

    let mut motions_extra = base_json.clone();
    let Some(motions_value) = motions_extra.pointer_mut("/motions") else {
        return Err("missing /motions in base JSON".to_string());
    };
    let Some(motions_obj) = motions_value.as_object_mut() else {
        return Err("motions JSON is not an object".to_string());
    };
    motions_obj.insert("unknown_future".to_string(), serde_json::Value::Bool(true));
    let parsed_motions: WorldSnapshot =
        serde_json::from_value(motions_extra).map_err(|e| e.to_string())?;
    assert_eq!(parsed_motions, base);
    assert!(World::from_snapshot(&parsed_motions).is_ok());

    let mut future_motions_extra = base_json.clone();
    let Some(future_motions) = future_motions_extra.pointer_mut("/motions") else {
        return Err("missing /motions in base JSON".to_string());
    };
    let Some(future_obj) = future_motions.as_object_mut() else {
        return Err("motions JSON is not an object".to_string());
    };
    future_obj.insert("format_version".to_string(), serde_json::Value::from(2_u32));
    future_obj.insert("unknown_future".to_string(), serde_json::Value::Bool(true));
    let parsed_future: WorldSnapshot =
        serde_json::from_value(future_motions_extra).map_err(|e| e.to_string())?;
    assert_eq!(parsed_future.motions.format_version, 2);
    assert!(World::from_snapshot(&parsed_future).is_err());
    Ok(())
}
