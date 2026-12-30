// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for `INC-P2-G` (deterministic fixed-point physics and world phase 6).

use lc_math::{Angle, Fixed, FixedVec2, LogicRng, xxhash64};
use lc_sim::{
    ArmorId, BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION, BrainColumnsSnapshot,
    DEFAULT_UNLOOK_PERSIST_TICKS, DamageableState, ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION,
    EntityArena, EntityColumns, EntityColumnsSnapshot, EntityId, EntityTransform,
    LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION, LifecycleColumnsSnapshot, LocomotorKind,
    MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION, MotionColumns, MotionColumnsSnapshot, MotionState,
    PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, PHYSICS_MASS_INFANTRY, PartitionCell, PartitionGrid,
    PhysicsColumns, PhysicsColumnsSnapshot, PhysicsConfig, PhysicsSlotSnapshot, PhysicsState,
    SHROUD_GRID_SNAPSHOT_FORMAT_VERSION, SNAPSHOT_FORMAT_VERSION, ShroudGridSnapshot, SimCommand,
    TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION, TurretColumnsSnapshot,
    VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION, VisionColumnsSnapshot,
    WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION, WeaponColumnsSnapshot, World, WorldSnapshot,
};

fn health_full() -> Result<DamageableState, String> {
    DamageableState::new(
        Fixed::from_int(100),
        Fixed::from_int(100),
        ArmorId::ArmorDefault,
    )
    .map_err(|e| e.to_string())
}

fn vec2(x: i32, y: i32) -> FixedVec2 {
    FixedVec2::new(Fixed::from_raw(x), Fixed::from_raw(y))
}

fn transform_at(x: i32, y: i32, altitude: i32, yaw: u16) -> EntityTransform {
    EntityTransform::new(vec2(x, y), Fixed::from_raw(altitude), Angle::from_raw(yaw))
}

fn spawn_entity(
    arena: &mut EntityArena,
    columns: &mut EntityColumns,
    transform: EntityTransform,
) -> Result<EntityId, String> {
    let health = health_full()?;
    columns
        .spawn(arena, transform, 0, 0, health)
        .map_err(|e| e.to_string())
}

fn apply_physics_entity(
    snap: &mut WorldSnapshot,
    arena: &EntityArena,
    columns: &EntityColumns,
    grid: &PartitionGrid,
    motions: &MotionColumns,
    physics: &PhysicsColumns,
) {
    snap.entities = arena.to_snapshot();
    snap.components = columns.to_snapshot();
    snap.motions = motions.to_snapshot(arena);
    snap.physics = physics.to_snapshot(arena);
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

fn physics_world_fixture() -> Result<(WorldSnapshot, EntityId, PhysicsState), String> {
    let mut arena = EntityArena::new();
    let mut columns = EntityColumns::new();
    let id = spawn_entity(&mut arena, &mut columns, transform_at(0, 0, 0, 0))?;
    if id != EntityId::new(0, 1) {
        return Err(format!("unexpected fixture entity id {id}"));
    }
    let mut grid = PartitionGrid::new();
    grid.insert(id, FixedVec2::ZERO)
        .map_err(|e| e.to_string())?;
    let motions = MotionColumns::new();
    let config = PhysicsConfig {
        mass: PHYSICS_MASS_INFANTRY,
        shock_resistance: Fixed::from_raw(16_384),
        forward_friction: Fixed::from_raw(9_830),
        lateral_friction: Fixed::from_raw(6_554),
        aero_friction: Fixed::from_raw(13_107),
        allow_bouncing: true,
    };
    let state =
        PhysicsState::with_velocity(config, vec2(131_072, -65_536), Fixed::from_raw(196_608))
            .map_err(|e| e.to_string())?;
    let mut physics = PhysicsColumns::new();
    physics
        .attach(&arena, id, state.clone())
        .map_err(|e| e.to_string())?;
    let mut snap = World::new(42, 2, 100).to_snapshot();
    apply_physics_entity(&mut snap, &arena, &columns, &grid, &motions, &physics);
    Ok((snap, id, state))
}

fn physics_slot_mut(snap: &mut PhysicsColumnsSnapshot) -> Result<&mut PhysicsSlotSnapshot, String> {
    let Some(entry) = snap.slots.get_mut(0) else {
        return Err("physics slot 0 missing".to_string());
    };
    match entry {
        Some(slot) => Ok(slot),
        None => Err("physics slot 0 not present".to_string()),
    }
}

fn transform_of(world: &World, id: EntityId) -> Result<EntityTransform, String> {
    world
        .entity_transform(id)
        .copied()
        .ok_or_else(|| format!("missing transform for {id}"))
}

fn physics_of(world: &World, id: EntityId) -> Result<&PhysicsState, String> {
    world
        .entity_physics(id)
        .ok_or_else(|| format!("missing physics for {id}"))
}

fn assert_transform(transform: EntityTransform, x: i32, y: i32, altitude: i32, yaw: u16) {
    assert_eq!(transform.position().x.to_raw(), x);
    assert_eq!(transform.position().y.to_raw(), y);
    assert_eq!(transform.altitude().to_raw(), altitude);
    assert_eq!(transform.yaw().to_raw(), yaw);
}

fn assert_velocity(state: &PhysicsState, vx: i32, vy: i32, vz: i32) {
    assert_eq!(state.velocity_xy().x.to_raw(), vx);
    assert_eq!(state.velocity_xy().y.to_raw(), vy);
    assert_eq!(state.velocity_z().to_raw(), vz);
}

fn rng_after_one_draw() -> [u64; 4] {
    let mut rng = LogicRng::from_seed(42);
    let _ = rng.next_u64();
    rng.state()
}

fn scripted_commands_for_tick(tick: u64) -> Vec<SimCommand> {
    let mut out = Vec::new();
    if tick % 5 == 0 {
        out.push(SimCommand::GrantCredits {
            player: 0,
            amount: 25,
        });
    }
    if tick % 9 == 0 {
        out.push(SimCommand::SpendCredits {
            player: 1,
            cost: 15,
        });
    }
    out
}

#[test]
fn p2g_world_snapshot_and_hash_cover_physics() -> Result<(), String> {
    let empty_world = World::new(42, 2, 100);
    assert_eq!(SNAPSHOT_FORMAT_VERSION, 12);
    let empty_snap = empty_world.to_snapshot();
    assert_eq!(
        empty_snap.physics,
        PhysicsColumns::new().to_snapshot(&EntityArena::new())
    );
    assert_eq!(
        empty_snap.physics.format_version,
        PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION
    );
    assert!(empty_snap.physics.slots.is_empty());
    assert_eq!(empty_world.physics().slot_count(), 0);
    assert_eq!(empty_world.physics().live_count(), 0);
    assert_eq!(empty_world.entity_physics(EntityId::new(0, 1)), None);

    let (snap, id, state) = physics_world_fixture()?;
    let world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    assert_eq!(world.to_snapshot(), snap);
    let snap_json = serde_json::to_vec(&snap).map_err(|e| e.to_string())?;
    let parsed: WorldSnapshot = serde_json::from_slice(&snap_json).map_err(|e| e.to_string())?;
    assert_eq!(parsed, snap);
    assert_eq!(world.entity_physics(id), Some(&state));
    assert_eq!(world.physics().live_count(), 1);
    let base_hash = world.hash_state();
    assert_ne!(base_hash, empty_world.hash_state());

    let assert_mutated = |mutated: &WorldSnapshot, label: &str| -> Result<(), String> {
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
        Ok(())
    };

    let mut mass_changed = snap.clone();
    physics_slot_mut(&mut mass_changed.physics)?.mass = 655_361;
    assert_mutated(&mass_changed, "mass")?;

    let mut vx_changed = snap.clone();
    physics_slot_mut(&mut vx_changed.physics)?.velocity_x = 131_073;
    assert_mutated(&vx_changed, "velocity_x")?;

    let mut vy_changed = snap.clone();
    physics_slot_mut(&mut vy_changed.physics)?.velocity_y = -65_535;
    assert_mutated(&vy_changed, "velocity_y")?;

    let mut vz_changed = snap.clone();
    physics_slot_mut(&mut vz_changed.physics)?.velocity_z = 196_609;
    assert_mutated(&vz_changed, "velocity_z")?;

    let mut shock_changed = snap.clone();
    physics_slot_mut(&mut shock_changed.physics)?.shock_resistance = 16_385;
    assert_mutated(&shock_changed, "shock_resistance")?;

    let mut fwd_changed = snap.clone();
    physics_slot_mut(&mut fwd_changed.physics)?.forward_friction = 9_831;
    assert_mutated(&fwd_changed, "forward_friction")?;

    let mut lat_changed = snap.clone();
    physics_slot_mut(&mut lat_changed.physics)?.lateral_friction = 6_555;
    assert_mutated(&lat_changed, "lateral_friction")?;

    let mut aero_changed = snap.clone();
    physics_slot_mut(&mut aero_changed.physics)?.aero_friction = 13_108;
    assert_mutated(&aero_changed, "aero_friction")?;

    let mut bounce_changed = snap.clone();
    physics_slot_mut(&mut bounce_changed.physics)?.allow_bouncing = false;
    assert_mutated(&bounce_changed, "allow_bouncing")?;

    let mut removed = snap.clone();
    let Some(slot0) = removed.physics.slots.get_mut(0) else {
        return Err("fixture physics slot 0 missing".to_string());
    };
    *slot0 = None;
    assert_mutated(&removed, "physics slot removed")?;
    Ok(())
}

#[test]
fn p2g_world_hash_matches_manual_canonical_bytes_with_physics() -> Result<(), String> {
    let (snap, _id, _state) = physics_world_fixture()?;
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
    // Motion columns: 1 slot, absent.
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    // Physics columns: 1 slot, present (38-byte record).
    expected.extend_from_slice(&[1, 0, 0, 0]);
    expected.extend_from_slice(&[1]);
    expected.extend_from_slice(&[1, 0, 0, 0]); // owner_generation 1
    expected.extend_from_slice(&[0, 0, 10, 0]); // mass 655_360
    expected.extend_from_slice(&[0, 0, 2, 0]); // velocity_x 131_072
    expected.extend_from_slice(&[0, 0, 255, 255]); // velocity_y -65_536
    expected.extend_from_slice(&[0, 0, 3, 0]); // velocity_z 196_608
    expected.extend_from_slice(&[0, 64, 0, 0]); // shock_resistance 16_384
    expected.extend_from_slice(&[102, 38, 0, 0]); // forward_friction 9_830
    expected.extend_from_slice(&[154, 25, 0, 0]); // lateral_friction 6_554
    expected.extend_from_slice(&[51, 51, 0, 0]); // aero_friction 13_107
    expected.extend_from_slice(&[1]); // allow_bouncing true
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
    assert_eq!(expected.len(), 343);
    assert_eq!(
        world.hash_state(),
        xxhash64(0x4C43_2026_0001_0001, &expected)
    );

    let mut expected_empty: Vec<u8> = Vec::new();
    // Arena, components, motions, physics, weapons empty; empty projectile store; empty partition.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Vision columns: zero slots.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Shroud grid: empty (44B).
    expected_empty.extend_from_slice(&[0_u8; 12]);
    expected_empty.extend_from_slice(&[30, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0_u8; 20]);
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Empty path grid.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0]);
    // Empty pathfinder.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0]);
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // World scalar fields.
    expected_empty.extend_from_slice(&[0_u8; 8]);
    expected_empty.extend_from_slice(&42_u64.to_le_bytes());
    for word in rng_state {
        expected_empty.extend_from_slice(&word.to_le_bytes());
    }
    expected_empty.extend_from_slice(&[2, 0, 0, 0]);
    expected_empty.extend_from_slice(&[100, 0, 0, 0]);
    expected_empty.extend_from_slice(&[100, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0_u8; 8]);
    expected_empty.extend_from_slice(&[0_u8; 8]);
    assert_eq!(expected_empty.len(), 214);
    let empty_world = World::new(42, 2, 100);
    assert_eq!(
        empty_world.hash_state(),
        xxhash64(0x4C43_2026_0001_0001, &expected_empty)
    );

    let mut detached = snap.clone();
    let Some(slot0) = detached.physics.slots.get_mut(0) else {
        return Err("fixture physics slot 0 missing".to_string());
    };
    *slot0 = None;
    let detached_world = World::from_snapshot(&detached).map_err(|e| e.to_string())?;
    assert_ne!(detached_world.hash_state(), world.hash_state());
    Ok(())
}

#[test]
fn p2g_world_snapshot_validation_rejects_physics_inconsistency() -> Result<(), String> {
    let (base, id, _state) = physics_world_fixture()?;
    assert!(World::from_snapshot(&base).is_ok());

    let assert_invalid = |mutated: &WorldSnapshot, label: &str| {
        assert_ne!(mutated, &base, "{label} mutation had no effect");
        assert!(
            World::from_snapshot(mutated).is_err(),
            "expected error for {label}"
        );
    };

    let mut old_version = base.clone();
    old_version.format_version = 5;
    assert_invalid(&old_version, "old world format_version 5");

    let mut bad_physics_version = base.clone();
    bad_physics_version.physics.format_version = 2;
    assert_invalid(&bad_physics_version, "physics format_version 2");

    let mut short_slots = base.clone();
    short_slots.physics.slots.clear();
    assert_invalid(&short_slots, "physics slots cleared");

    let mut extra_slots = base.clone();
    extra_slots.physics.slots.push(None);
    assert_invalid(&extra_slots, "physics slots extended");

    let mut zero_mass = base.clone();
    physics_slot_mut(&mut zero_mass.physics)?.mass = 0;
    assert_invalid(&zero_mass, "mass 0");

    let mut neg_mass = base.clone();
    physics_slot_mut(&mut neg_mass.physics)?.mass = -1;
    assert_invalid(&neg_mass, "negative mass");

    let mut bad_shock = base.clone();
    physics_slot_mut(&mut bad_shock.physics)?.shock_resistance = 65_537;
    assert_invalid(&bad_shock, "shock_resistance > ONE");

    let mut bad_fwd = base.clone();
    physics_slot_mut(&mut bad_fwd.physics)?.forward_friction = -1;
    assert_invalid(&bad_fwd, "forward_friction < 0");

    let mut bad_lat = base.clone();
    physics_slot_mut(&mut bad_lat.physics)?.lateral_friction = 65_537;
    assert_invalid(&bad_lat, "lateral_friction > ONE");

    let mut bad_aero = base.clone();
    physics_slot_mut(&mut bad_aero.physics)?.aero_friction = -1;
    assert_invalid(&bad_aero, "aero_friction < 0");

    let mut zero_gen = base.clone();
    physics_slot_mut(&mut zero_gen.physics)?.owner_generation = 0;
    assert_invalid(&zero_gen, "owner_generation 0");

    let mut future_gen = base.clone();
    physics_slot_mut(&mut future_gen.physics)?.owner_generation = 2;
    assert_invalid(&future_gen, "future owner_generation");

    // Valid stale dead slot vs rejected equal-gen dead free-list owner.
    let mut dead_arena = EntityArena::new();
    let dead_id = dead_arena.alloc().map_err(|e| e.to_string())?;
    assert!(dead_arena.free(dead_id));
    let mut stale_world = World::new(42, 2, 100).to_snapshot();
    stale_world.entities = dead_arena.to_snapshot();
    stale_world.components = EntityColumnsSnapshot {
        format_version: ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    stale_world.motions = MotionColumnsSnapshot {
        format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    stale_world.partition = PartitionGrid::new().to_snapshot();
    stale_world.physics = PhysicsColumnsSnapshot {
        format_version: PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![Some(PhysicsSlotSnapshot {
            owner_generation: 1,
            mass: 655_360,
            velocity_x: 0,
            velocity_y: 0,
            velocity_z: 0,
            shock_resistance: 0,
            forward_friction: 9_830,
            lateral_friction: 9_830,
            aero_friction: 0,
            allow_bouncing: false,
        })],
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
    let restored_stale = World::from_snapshot(&stale_world).map_err(|e| e.to_string())?;
    assert_eq!(restored_stale.entity_physics(dead_id), None);
    assert_eq!(restored_stale.physics().live_count(), 1);

    let mut equal_dead = stale_world.clone();
    physics_slot_mut(&mut equal_dead.physics)?.owner_generation = 2;
    assert!(World::from_snapshot(&equal_dead).is_err());

    // Valid boundary configuration accepted.
    let mut boundary = base.clone();
    {
        let slot = physics_slot_mut(&mut boundary.physics)?;
        slot.mass = 1;
        slot.shock_resistance = 65_536;
        slot.forward_friction = 65_536;
        slot.lateral_friction = 65_536;
        slot.aero_friction = 65_536;
    }
    let restored_boundary = World::from_snapshot(&boundary).map_err(|e| e.to_string())?;
    assert_eq!(
        restored_boundary
            .entity_physics(id)
            .map(|p| p.mass().to_raw()),
        Some(1)
    );

    // JSON unknown-field policy: root accepts, nested slot rejects.
    let base_json = serde_json::to_value(&base).map_err(|e| e.to_string())?;
    let mut physics_extra = base_json.clone();
    let Some(physics_val) = physics_extra.pointer_mut("/physics") else {
        return Err("missing /physics in base JSON".to_string());
    };
    let Some(physics_obj) = physics_val.as_object_mut() else {
        return Err("physics JSON is not an object".to_string());
    };
    physics_obj.insert("unknown_future".to_string(), serde_json::Value::Bool(true));
    let parsed_physics: WorldSnapshot =
        serde_json::from_value(physics_extra).map_err(|e| e.to_string())?;
    assert_eq!(parsed_physics, base);
    assert!(World::from_snapshot(&parsed_physics).is_ok());

    let mut nested_extra = base_json;
    let Some(slot_val) = nested_extra.pointer_mut("/physics/slots/0") else {
        return Err("missing /physics/slots/0 in base JSON".to_string());
    };
    let Some(slot_obj) = slot_val.as_object_mut() else {
        return Err("physics slot JSON is not an object".to_string());
    };
    slot_obj.insert("extra".to_string(), serde_json::Value::Bool(true));
    assert!(serde_json::from_value::<WorldSnapshot>(nested_extra).is_err());
    Ok(())
}

#[test]
fn p2g_world_step_tick_phase_six_physics_motion_bounce_and_continuation() -> Result<(), String> {
    let mut arena = EntityArena::new();
    let mut columns = EntityColumns::new();
    // id0: ballistic infantry (Fixture 1), crosses cell (0,0) -> (1,0) at tick 5.
    let id0 = spawn_entity(&mut arena, &mut columns, transform_at(0, 0, 0, 0))?;
    // id1: pure bounce entity (Fixture 5).
    let id1 = spawn_entity(&mut arena, &mut columns, transform_at(0, 0, 655_360, 0))?;
    // id2: combined motion + physics entity (phase 6 applies motion before physics).
    let id2 = spawn_entity(&mut arena, &mut columns, transform_at(0, 0, 0, 0))?;
    // slot 3: despawned last so LIFO reuse returns EntityId::new(3, 2) with mismatched-owner stale physics.
    let id3_old = spawn_entity(&mut arena, &mut columns, transform_at(0, 0, 0, 0))?;
    // slot 4: dead slot with stale physics entry.
    let id_dead = spawn_entity(&mut arena, &mut columns, transform_at(0, 0, 0, 0))?;
    assert_eq!(id0, EntityId::new(0, 1));
    assert_eq!(id1, EntityId::new(1, 1));
    assert_eq!(id2, EntityId::new(2, 1));
    assert_eq!(id3_old, EntityId::new(3, 1));
    assert_eq!(id_dead, EntityId::new(4, 1));

    let mut physics = PhysicsColumns::new();
    let mut inf_arc = PhysicsState::new(PHYSICS_MASS_INFANTRY).map_err(|e| e.to_string())?;
    inf_arc.apply_shock(vec2(100 * 65_536, 0), Fixed::from_int(30));
    physics
        .attach(&arena, id0, inf_arc)
        .map_err(|e| e.to_string())?;

    let bounce_cfg = PhysicsConfig {
        aero_friction: Fixed::ZERO,
        allow_bouncing: true,
        ..PhysicsConfig::with_mass(PHYSICS_MASS_INFANTRY)
    };
    let bounce_state = PhysicsState::from_config(bounce_cfg).map_err(|e| e.to_string())?;
    physics
        .attach(&arena, id1, bounce_state)
        .map_err(|e| e.to_string())?;

    let mut combined_phys = PhysicsState::new(PHYSICS_MASS_INFANTRY).map_err(|e| e.to_string())?;
    combined_phys.apply_shock(vec2(100 * 65_536, 0), Fixed::from_int(30));
    physics
        .attach(&arena, id2, combined_phys)
        .map_err(|e| e.to_string())?;

    let stale_phys = PhysicsState::with_velocity(
        PhysicsConfig::with_mass(PHYSICS_MASS_INFANTRY),
        vec2(655_360, 0),
        Fixed::from_raw(196_608),
    )
    .map_err(|e| e.to_string())?;
    physics
        .attach(&arena, id3_old, stale_phys.clone())
        .map_err(|e| e.to_string())?;
    physics
        .attach(&arena, id_dead, stale_phys)
        .map_err(|e| e.to_string())?;

    // Despawn slot 4 before slot 3 so LIFO free list reuses slot 3 as id3_reused (gen 2) and leaves slot 4 dead.
    assert!(columns.despawn(&mut arena, id_dead));
    assert!(columns.despawn(&mut arena, id3_old));
    let id3_reused = spawn_entity(&mut arena, &mut columns, transform_at(50, 0, 0, 0))?;
    assert_eq!(id3_reused, EntityId::new(3, 2));
    assert!(!arena.is_alive(id_dead));
    assert!(!arena.is_alive(id3_old));
    assert!(arena.is_alive(id3_reused));

    let mut motions = MotionColumns::new();
    let tank_motion =
        MotionState::with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![vec2(131_072, 0)])
            .map_err(|e| e.to_string())?;
    motions
        .attach(&arena, id2, tank_motion)
        .map_err(|e| e.to_string())?;

    let mut grid = PartitionGrid::new();
    grid.insert(id0, FixedVec2::ZERO)
        .map_err(|e| e.to_string())?;
    grid.insert(id1, FixedVec2::ZERO)
        .map_err(|e| e.to_string())?;
    grid.insert(id2, FixedVec2::ZERO)
        .map_err(|e| e.to_string())?;
    grid.insert(id3_reused, vec2(50, 0))
        .map_err(|e| e.to_string())?;

    let mut snap = World::new(42, 2, 100).to_snapshot();
    apply_physics_entity(&mut snap, &arena, &columns, &grid, &motions, &physics);
    let mut original = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    let initial_stale_slot3 = snap.physics.slots.get(3).cloned();
    let initial_stale_slot4 = snap.physics.slots.get(4).cloned();

    // Tick 1: verify RNG parity, motion-before-physics order on id2, and stale entries untouched.
    original.step_tick();
    assert_eq!(original.tick(), 1);
    assert_eq!(original.to_snapshot().rng_state, rng_after_one_draw());
    assert_transform(transform_of(&original, id0)?, 557_060, 0, 131_072, 0);
    assert_velocity(physics_of(&original, id0)?, 557_060, 0, 131_072);
    assert_transform(transform_of(&original, id1)?, 0, 0, 589_824, 0);
    assert_velocity(physics_of(&original, id1)?, 0, 0, -65_536);
    assert_transform(transform_of(&original, id2)?, 562_157, 0, 131_072, 0);
    assert_velocity(physics_of(&original, id2)?, 557_060, 0, 131_072);
    assert_eq!(
        original
            .entity_motion(id2)
            .map(|m| m.current_speed().to_raw()),
        Some(5_097)
    );
    assert_transform(transform_of(&original, id3_reused)?, 50, 0, 0, 0);
    assert_eq!(original.entity_physics(id3_reused), None);
    assert_eq!(original.entity_physics(id3_old), None);
    assert_eq!(original.entity_physics(id_dead), None);
    assert_eq!(
        original.to_snapshot().physics.slots.get(3).cloned(),
        initial_stale_slot3
    );
    assert_eq!(
        original.to_snapshot().physics.slots.get(4).cloned(),
        initial_stale_slot4
    );

    // Ticks 2..=3.
    let early_arc = [
        (1_114_120, 196_608, 557_060, 65_536, 458_752, -131_072),
        (1_671_180, 196_608, 557_060, 0, 262_144, -196_608),
    ];
    for (px, alt, vx, vz, b_alt, b_vz) in early_arc {
        original.step_tick();
        assert_transform(transform_of(&original, id0)?, px, 0, alt, 0);
        assert_velocity(physics_of(&original, id0)?, vx, 0, vz);
        assert_transform(transform_of(&original, id1)?, 0, 0, b_alt, 0);
        assert_velocity(physics_of(&original, id1)?, 0, 0, b_vz);
    }

    // Mid-arc JSON snapshot continuation.
    let mid_snap = original.to_snapshot();
    let json = serde_json::to_vec(&mid_snap).map_err(|e| e.to_string())?;
    let parsed: WorldSnapshot = serde_json::from_slice(&json).map_err(|e| e.to_string())?;
    let mut restored = World::from_snapshot(&parsed).map_err(|e| e.to_string())?;
    assert_eq!(restored.hash_state(), original.hash_state());

    let late_arc = [
        (2_228_240, 131_072, 557_060, -65_536, 0, 131_072),
        (2_785_300, 0, 557_060, 0, 65_536, 65_536),
        (3_258_804, 0, 473_504, 0, 65_536, 0),
        (3_661_285, 0, 402_481, 0, 0, 32_768),
    ];
    for step in 0..40_u64 {
        for cmd in scripted_commands_for_tick(step) {
            assert!(original.enqueue_command(cmd.clone()));
            assert!(restored.enqueue_command(cmd));
        }
        original.step_tick();
        restored.step_tick();
        assert_eq!(
            original.hash_state(),
            restored.hash_state(),
            "diverged at continuation step {step}"
        );
        if let Ok(idx) = usize::try_from(step)
            && let Some(&(px, alt, vx, vz, b_alt, b_vz)) = late_arc.get(idx)
        {
            assert_transform(transform_of(&original, id0)?, px, 0, alt, 0);
            assert_velocity(physics_of(&original, id0)?, vx, 0, vz);
            assert_transform(transform_of(&original, id1)?, 0, 0, b_alt, 0);
            assert_velocity(physics_of(&original, id1)?, 0, 0, b_vz);
            if step == 1 {
                assert_eq!(
                    original.partition().cell_of(id0),
                    Some(PartitionCell { x: 1, y: 0 })
                );
            }
        }
        if step == 4 || step == 5 {
            assert_transform(transform_of(&original, id1)?, 0, 0, 0, 0);
            assert_velocity(physics_of(&original, id1)?, 0, 0, 0);
        }
    }

    assert_eq!(original.tick(), 43);
    assert_eq!(original.to_snapshot(), restored.to_snapshot());
    assert_transform(transform_of(&original, id3_reused)?, 50, 0, 0, 0);
    assert_eq!(
        original.to_snapshot().physics.slots.get(3).cloned(),
        initial_stale_slot3
    );
    assert_eq!(
        original.to_snapshot().physics.slots.get(4).cloned(),
        initial_stale_slot4
    );
    Ok(())
}
