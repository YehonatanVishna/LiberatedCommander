// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for `INC-P2-B` (component columns, partition grid, world integration).

use lc_math::{Angle, Fixed, FixedVec2, LogicRng, xxhash64};
use lc_sim::{
    ArmorId, BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION, BrainColumnsSnapshot,
    DEBRIS_STORE_SNAPSHOT_FORMAT_VERSION, DEFAULT_UNLOOK_PERSIST_TICKS, DamageableState,
    DebrisStoreSnapshot, ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION, EntityArena, EntityColumns,
    EntityColumnsSnapshot, EntityId, EntitySlotComponentsSnapshot, EntityTransform,
    LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION, LifecycleColumnsSnapshot, MAX_PARTITION_CELL,
    MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION, MotionColumnsSnapshot, PARTITION_CELL_SIZE_RAW,
    PARTITION_GRID_SNAPSHOT_FORMAT_VERSION, PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, PartitionCell,
    PartitionCellSnapshot, PartitionGrid, PhysicsColumnsSnapshot,
    SHROUD_GRID_SNAPSHOT_FORMAT_VERSION, SNAPSHOT_FORMAT_VERSION, ShroudGridSnapshot, SimCommand,
    TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION, TransformSnapshot, TurretColumnsSnapshot,
    VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION, VisionColumnsSnapshot,
    WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION, WeaponColumnsSnapshot, World, WorldSnapshot,
};

fn make_health(
    max_units: i32,
    initial_units: i32,
    armor: ArmorId,
) -> Result<DamageableState, String> {
    DamageableState::new(
        Fixed::from_int(max_units),
        Fixed::from_int(initial_units),
        armor,
    )
    .map_err(|e| e.to_string())
}

fn spawn_entity(
    arena: &mut EntityArena,
    columns: &mut EntityColumns,
    transform: EntityTransform,
    owner: u32,
    template_index: u16,
    health: DamageableState,
) -> Result<EntityId, String> {
    let result = columns.spawn(arena, transform, owner, template_index, health);
    result.map_err(|e| e.to_string())
}

fn apply_to_world_snapshot(
    snap: &mut WorldSnapshot,
    arena: &EntityArena,
    columns: &EntityColumns,
    grid: &PartitionGrid,
) {
    snap.entities = arena.to_snapshot();
    snap.components = columns.to_snapshot();
    snap.partition = grid.to_snapshot();
    snap.motions = MotionColumnsSnapshot {
        format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None; arena.slot_count()],
    };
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
    snap.debris = DebrisStoreSnapshot {
        format_version: DEBRIS_STORE_SNAPSHOT_FORMAT_VERSION,
        next_id: 1,
        items: Vec::new(),
    };
    snap.last_tick_death_events = Vec::new();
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
}

fn slot_components_mut(
    snap: &mut EntityColumnsSnapshot,
    id: EntityId,
) -> Result<&mut EntitySlotComponentsSnapshot, String> {
    let idx = usize::try_from(id.slot()).map_err(|_| "slot index must fit usize".to_string())?;
    let Some(entry) = snap.slots.get_mut(idx) else {
        return Err("slot index out of range".to_string());
    };
    match entry.as_mut() {
        Some(slot) => Ok(slot),
        None => Err("slot components missing".to_string()),
    }
}

fn default_slot_components() -> Result<EntitySlotComponentsSnapshot, String> {
    let health = make_health(100, 100, ArmorId::ArmorDefault)?;
    Ok(EntitySlotComponentsSnapshot {
        transform: TransformSnapshot {
            position_x: 0,
            position_y: 0,
            altitude: 0,
            yaw: 0,
        },
        owner: 0,
        template_index: 0,
        health: health.to_snapshot(),
    })
}

fn cell_transform(cx: i32, cy: i32, altitude_raw: i32) -> Result<EntityTransform, String> {
    let x = cx
        .checked_mul(PARTITION_CELL_SIZE_RAW)
        .ok_or_else(|| "x cell overflow".to_string())?;
    let y = cy
        .checked_mul(PARTITION_CELL_SIZE_RAW)
        .ok_or_else(|| "y cell overflow".to_string())?;
    Ok(EntityTransform::new(
        FixedVec2::new(Fixed::from_raw(x), Fixed::from_raw(y)),
        Fixed::from_raw(altitude_raw),
        Angle::from_raw(0),
    ))
}

fn continuation_commands_for_tick(tick: u64) -> Vec<SimCommand> {
    let mut out = Vec::new();
    if tick % 7 == 0 {
        out.push(SimCommand::GrantCredits {
            player: u32::try_from(tick % 3).unwrap_or(0),
            amount: 50,
        });
    }
    if tick % 11 == 0 {
        out.push(SimCommand::SpendCredits {
            player: u32::try_from(tick % 4).unwrap_or(0),
            cost: 80,
        });
    }
    if tick % 97 == 0 {
        out.push(SimCommand::SpendCredits {
            player: 99,
            cost: 1,
        });
    }
    out
}

#[test]
fn p2b_world_snapshot_and_hash_cover_components_and_partition() -> Result<(), String> {
    let world = World::new(7, 4, 1_000);
    let base_snapshot = world.to_snapshot();
    assert_eq!(SNAPSHOT_FORMAT_VERSION, 12);
    assert_eq!(base_snapshot.format_version, 12);
    assert_eq!(
        base_snapshot.components.format_version,
        ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION
    );
    assert!(base_snapshot.components.slots.is_empty());
    assert_eq!(
        base_snapshot.partition.format_version,
        PARTITION_GRID_SNAPSHOT_FORMAT_VERSION
    );
    assert!(base_snapshot.partition.cells.is_empty());
    assert!(world.partition().is_empty());
    assert_eq!(world.partition().len(), 0);
    assert_eq!(world.partition().cell_count(), 0);
    let missing = EntityId::new(0, 1);
    assert_eq!(world.entity_transform(missing), None);
    assert_eq!(world.entity_owner(missing), None);
    assert_eq!(world.entity_template_index(missing), None);
    assert_eq!(world.entity_health(missing), None);

    let mut arena = EntityArena::new();
    let mut columns = EntityColumns::new();
    let t0 = EntityTransform::new(
        FixedVec2::new(Fixed::from_raw(-1), Fixed::from_raw(-1)),
        Fixed::from_raw(10),
        Angle::from_raw(0x1000),
    );
    let t1 = EntityTransform::new(
        FixedVec2::new(Fixed::ZERO, Fixed::ZERO),
        Fixed::from_raw(20),
        Angle::from_raw(0x2000),
    );
    let t2 = cell_transform(1, 0, 30)?;
    let t3 = cell_transform(0, 1, 40)?;
    let h0 = make_health(100, 100, ArmorId::ArmorDefault)?;
    let h1 = make_health(200, 150, ArmorId::ArmorVehicleMedium)?;
    let h2 = make_health(300, 300, ArmorId::ArmorInfantry)?;
    let h3 = make_health(400, 400, ArmorId::ArmorStructure)?;
    let id0 = spawn_entity(&mut arena, &mut columns, t0, 0, 1, h0)?;
    let id1 = spawn_entity(&mut arena, &mut columns, t1, 1, 2, h1)?;
    let id2 = spawn_entity(&mut arena, &mut columns, t2, 2, 3, h2)?;
    let id3 = spawn_entity(&mut arena, &mut columns, t3, 3, 4, h3)?;
    assert_eq!(id0, EntityId::new(0, 1));
    assert_eq!(id1, EntityId::new(1, 1));
    assert_eq!(id2, EntityId::new(2, 1));
    assert_eq!(id3, EntityId::new(3, 1));
    assert!(columns.despawn(&mut arena, id2));

    let mut grid = PartitionGrid::new();
    for id in arena.iter_alive() {
        let transform = columns
            .transform(&arena, id)
            .ok_or_else(|| format!("missing transform for {id}"))?;
        grid.insert(id, transform.position())
            .map_err(|e| e.to_string())?;
    }
    assert_eq!(grid.len(), 3);
    assert_eq!(grid.cell_count(), 3);

    let mut populated_snap = World::new(7, 4, 1_000).to_snapshot();
    apply_to_world_snapshot(&mut populated_snap, &arena, &columns, &grid);
    let world =
        World::from_snapshot(&populated_snap).map_err(|e| format!("restore failed: {e}"))?;
    let world_snap = world.to_snapshot();
    assert_eq!(world_snap.entities, arena.to_snapshot());
    assert_eq!(world_snap.components, columns.to_snapshot());
    assert_eq!(world_snap.partition, grid.to_snapshot());
    let json = serde_json::to_string(&populated_snap).map_err(|e| e.to_string())?;
    let parsed: WorldSnapshot = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    assert_eq!(parsed, populated_snap);
    let restored_json_world = World::from_snapshot(&parsed).map_err(|e| e.to_string())?;
    assert_eq!(world.hash_state(), restored_json_world.hash_state());

    for id in arena.iter_alive() {
        assert!(world.entity_is_alive(id));
        assert!(world.entity_transform(id).is_some());
        assert_eq!(world.entity_transform(id), columns.transform(&arena, id));
        assert_eq!(world.entity_owner(id), columns.owner(&arena, id));
        assert_eq!(
            world.entity_template_index(id),
            columns.template_index(&arena, id)
        );
        assert_eq!(world.entity_health(id), columns.health(&arena, id));
    }
    for id in [
        id2,
        EntityId::new(2, 2),
        EntityId::new(0, 2),
        EntityId::new(1, 2),
        EntityId::new(99, 1),
        EntityId::new(u32::MAX, 1),
        EntityId::new(0, 0),
    ] {
        assert_eq!(world.entity_transform(id), None, "transform for {id}");
        assert_eq!(world.entity_owner(id), None, "owner for {id}");
        assert_eq!(world.entity_template_index(id), None, "template for {id}");
        assert_eq!(world.entity_health(id), None, "health for {id}");
    }

    let world_partition = world.partition();
    assert_eq!(world_partition.len(), grid.len());
    assert_eq!(world_partition.cell_count(), grid.cell_count());
    for id in arena.iter_alive() {
        assert_eq!(world_partition.cell_of(id), grid.cell_of(id));
    }
    for cell in [
        PartitionCell { x: -1, y: -1 },
        PartitionCell { x: 0, y: 0 },
        PartitionCell { x: 1, y: 0 },
        PartitionCell { x: 0, y: 1 },
    ] {
        assert_eq!(
            world_partition.entities_in_cell(cell),
            grid.entities_in_cell(cell)
        );
    }
    assert_eq!(
        world_partition.cell_of(id0),
        Some(PartitionCell { x: -1, y: -1 })
    );
    assert_eq!(
        world_partition.cell_of(id1),
        Some(PartitionCell { x: 0, y: 0 })
    );
    assert_eq!(
        world_partition.cell_of(id3),
        Some(PartitionCell { x: 0, y: 1 })
    );
    let min_cell = PartitionCell { x: -1, y: -1 };
    let max_cell = PartitionCell { x: 1, y: 1 };
    let world_query = world_partition.query_cells(min_cell, max_cell);
    assert_eq!(world_query, grid.query_cells(min_cell, max_cell));
    let expected_sorted = [
        EntityId::new(0, 1),
        EntityId::new(1, 1),
        EntityId::new(3, 1),
    ];
    assert_eq!(world_query.as_slice(), expected_sorted.as_slice());
    let mut sorted_query = world_query.clone();
    sorted_query.sort();
    assert_eq!(world_query, sorted_query);
    assert!(world_query.windows(2).all(|pair| pair[0] < pair[1]));

    let base_hash = world.hash_state();
    assert_ne!(World::new(7, 4, 1_000).hash_state(), base_hash);
    let assert_hash_differs = |mutated: &WorldSnapshot, label: &str| -> Result<(), String> {
        assert_ne!(mutated, &populated_snap, "{label} mutation had no effect");
        let restored =
            World::from_snapshot(mutated).map_err(|e| format!("{label} restore failed: {e}"))?;
        assert_ne!(
            restored.hash_state(),
            base_hash,
            "{label} hash did not change"
        );
        assert_eq!(
            restored.to_snapshot(),
            *mutated,
            "{label} snapshot roundtrip mismatch"
        );
        Ok(())
    };

    let mut moved_within = populated_snap.clone();
    let slot = slot_components_mut(&mut moved_within.components, id1)?;
    assert_eq!(slot.transform.position_x, 0);
    slot.transform.position_x = 1;
    assert_hash_differs(&moved_within, "within-cell transform")?;

    let mut moved_across = populated_snap.clone();
    let new_position = FixedVec2::new(Fixed::from_raw(PARTITION_CELL_SIZE_RAW), Fixed::ZERO);
    let slot = slot_components_mut(&mut moved_across.components, id0)?;
    slot.transform.position_x = new_position.x.to_raw();
    slot.transform.position_y = new_position.y.to_raw();
    let mut moved_grid =
        PartitionGrid::from_snapshot(&moved_across.partition).map_err(|e| e.to_string())?;
    assert!(moved_grid.move_entity(id0, new_position));
    moved_across.partition = moved_grid.to_snapshot();
    assert_hash_differs(&moved_across, "cross-cell transform and partition")?;

    let mut owner_changed = populated_snap.clone();
    let slot = slot_components_mut(&mut owner_changed.components, id1)?;
    slot.owner = 2;
    assert_hash_differs(&owner_changed, "owner")?;

    let mut template_changed = populated_snap.clone();
    let slot = slot_components_mut(&mut template_changed.components, id1)?;
    slot.template_index = 9;
    assert_hash_differs(&template_changed, "template")?;

    let mut health_changed = populated_snap.clone();
    let replacement = make_health(100, 100, ArmorId::ArmorDefault)?;
    let slot = slot_components_mut(&mut health_changed.components, id1)?;
    assert_ne!(slot.health, replacement.to_snapshot());
    slot.health = replacement.to_snapshot();
    assert_hash_differs(&health_changed, "health")?;

    let mut extra_live = populated_snap.clone();
    let mut extra_arena =
        EntityArena::from_snapshot(&extra_live.entities).map_err(|e| e.to_string())?;
    let extra_id = extra_arena.alloc().map_err(|e| e.to_string())?;
    assert_eq!(extra_id, EntityId::new(2, 2));
    let Some(entry) = extra_live.components.slots.get_mut(2) else {
        return Err("populated snapshot missing slot 2".to_string());
    };
    assert!(entry.is_none());
    *entry = Some(EntitySlotComponentsSnapshot {
        transform: TransformSnapshot {
            position_x: 2 * PARTITION_CELL_SIZE_RAW,
            position_y: -1,
            altitude: 5,
            yaw: 0x5000,
        },
        owner: 2,
        template_index: 5,
        health: make_health(150, 150, ArmorId::ArmorVehicleLight)?.to_snapshot(),
    });
    extra_live.entities = extra_arena.to_snapshot();
    let mut extra_grid =
        PartitionGrid::from_snapshot(&populated_snap.partition).map_err(|e| e.to_string())?;
    let extra_position = FixedVec2::new(
        Fixed::from_raw(2 * PARTITION_CELL_SIZE_RAW),
        Fixed::from_raw(-1),
    );
    extra_grid
        .insert(extra_id, extra_position)
        .map_err(|e| e.to_string())?;
    extra_live.partition = extra_grid.to_snapshot();
    assert_hash_differs(&extra_live, "extra live entity")?;
    Ok(())
}

#[test]
fn p2b_world_hash_matches_manual_canonical_bytes() -> Result<(), String> {
    let transform = EntityTransform::new(
        FixedVec2::new(Fixed::from_raw(0x0001_0000), Fixed::from_raw(0x0002_0000)),
        Fixed::from_raw(0x0003_0000),
        Angle::from_raw(0x1234),
    );
    let health = DamageableState::new(
        Fixed::from_raw(100 * 65_536),
        Fixed::from_raw(100 * 65_536),
        ArmorId::ArmorDefault,
    )
    .map_err(|e| e.to_string())?;
    let mut arena = EntityArena::new();
    let mut columns = EntityColumns::new();
    let id = spawn_entity(&mut arena, &mut columns, transform, 1, 7, health)?;
    assert_eq!(id, EntityId::new(0, 1));
    let mut grid = PartitionGrid::new();
    grid.insert(id, transform.position())
        .map_err(|e| e.to_string())?;
    let mut snap = World::new(42, 2, 100).to_snapshot();
    apply_to_world_snapshot(&mut snap, &arena, &columns, &grid);
    let world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    assert_eq!(world.to_snapshot(), snap);

    let rng_state = LogicRng::from_seed(42).state();
    let mut expected = Vec::new();
    // Arena: 1 slot, generation 1 alive, empty free list.
    expected.extend_from_slice(&[1, 0, 0, 0]);
    expected.extend_from_slice(&[1, 0, 0, 0]);
    expected.extend_from_slice(&[1]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    // Components: 1 slot, present, transform, owner, template, 39-byte health.
    expected.extend_from_slice(&[1, 0, 0, 0]);
    expected.extend_from_slice(&[1]);
    expected.extend_from_slice(&[0, 0, 1, 0]);
    expected.extend_from_slice(&[0, 0, 2, 0]);
    expected.extend_from_slice(&[0, 0, 3, 0]);
    expected.extend_from_slice(&[0x34, 0x12]);
    expected.extend_from_slice(&[1, 0, 0, 0]);
    expected.extend_from_slice(&[7, 0]);
    expected.extend_from_slice(&[0, 0, 100, 0]);
    expected.extend_from_slice(&[0, 0, 100, 0]);
    expected.extend_from_slice(&[0, 0, 100, 0]);
    expected.extend_from_slice(&[0, 0, 0]);
    expected.extend_from_slice(&[0_u8; 24]);
    // Motion columns: 1 slot, absent.
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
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
    assert_eq!(expected.len(), 306);
    assert_eq!(
        world.hash_state(),
        xxhash64(0x4C43_2026_0001_0001, &expected)
    );

    let mut expected_empty = Vec::new();
    // Arena: empty slots count and free-list count.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Components: zero slots.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Motion columns: zero slots.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Physics columns: zero slots.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Weapon columns: zero slots.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Projectile store: empty (next_id 1, len 0).
    expected_empty.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // Turret columns: zero slots.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Brain columns: zero slots.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Lifecycle columns: zero slots.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Debris store: empty (next_id 1, len 0).
    expected_empty.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // Death events: empty.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Vision columns: zero slots.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Shroud grid: empty (44B).
    expected_empty.extend_from_slice(&[0_u8; 12]);
    expected_empty.extend_from_slice(&[30, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0_u8; 20]);
    // Partition: zero cells.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Path grid: empty grid (width 0, height 0, zones_dirty false).
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0]);
    // Pathfinder: empty queue, inactive, no results.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0]);
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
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
    let empty = World::new(42, 2, 100);
    assert_ne!(world.hash_state(), empty.hash_state());
    assert_eq!(
        empty.hash_state(),
        xxhash64(0x4C43_2026_0001_0001, &expected_empty)
    );
    Ok(())
}

#[test]
fn p2b_world_snapshot_validation_rejects_inconsistency() -> Result<(), String> {
    let mut arena = EntityArena::new();
    let mut columns = EntityColumns::new();
    let t0 = cell_transform(-1, -1, 10)?;
    let t1 = cell_transform(0, 0, 20)?;
    let t2 = cell_transform(1, 0, 30)?;
    let t3 = cell_transform(0, 1, 40)?;
    let id0 = spawn_entity(
        &mut arena,
        &mut columns,
        t0,
        0,
        10,
        make_health(100, 100, ArmorId::ArmorDefault)?,
    )?;
    let id1 = spawn_entity(
        &mut arena,
        &mut columns,
        t1,
        1,
        20,
        make_health(200, 120, ArmorId::ArmorVehicleLight)?,
    )?;
    let id2 = spawn_entity(
        &mut arena,
        &mut columns,
        t2,
        2,
        30,
        make_health(300, 300, ArmorId::ArmorInfantry)?,
    )?;
    let id3 = spawn_entity(
        &mut arena,
        &mut columns,
        t3,
        3,
        40,
        make_health(400, 400, ArmorId::ArmorStructure)?,
    )?;
    assert_eq!(id0, EntityId::new(0, 1));
    assert_eq!(id1, EntityId::new(1, 1));
    assert_eq!(id2, EntityId::new(2, 1));
    assert_eq!(id3, EntityId::new(3, 1));
    assert!(columns.despawn(&mut arena, id2));
    let mut grid = PartitionGrid::new();
    for id in arena.iter_alive() {
        let transform = columns
            .transform(&arena, id)
            .ok_or_else(|| format!("missing transform for {id}"))?;
        grid.insert(id, transform.position())
            .map_err(|e| e.to_string())?;
    }
    let mut base = World::new(9, 4, 500).to_snapshot();
    apply_to_world_snapshot(&mut base, &arena, &columns, &grid);
    assert!(World::from_snapshot(&base).is_ok());
    let assert_invalid = |mutated: &WorldSnapshot, label: &str| {
        assert_ne!(mutated, &base, "{label} mutation had no effect");
        assert!(
            World::from_snapshot(mutated).is_err(),
            "expected error for {label}"
        );
    };

    let mut old_version = base.clone();
    old_version.format_version = 2;
    assert_invalid(&old_version, "old format_version");

    let mut bad_components_version = base.clone();
    bad_components_version.components.format_version += 1;
    assert_invalid(&bad_components_version, "components format_version");

    let mut bad_partition_version = base.clone();
    bad_partition_version.partition.format_version += 1;
    assert_invalid(&bad_partition_version, "partition format_version");

    let mut bad_arena = base.clone();
    assert_eq!(bad_arena.entities.free_list, vec![2]);
    bad_arena.entities.free_list = vec![2, 2];
    assert_invalid(&bad_arena, "arena duplicate free list");

    let mut missing_live_components = base.clone();
    let Some(slot) = missing_live_components.components.slots.get_mut(0) else {
        return Err("base snapshot missing slot 0".to_string());
    };
    *slot = None;
    assert_invalid(&missing_live_components, "live entity missing components");

    let mut dead_slot_components = base.clone();
    let Some(slot) = dead_slot_components.components.slots.get_mut(2) else {
        return Err("base snapshot missing slot 2".to_string());
    };
    assert!(slot.is_none());
    *slot = Some(default_slot_components()?);
    assert_invalid(&dead_slot_components, "dead slot has components");

    let mut bad_health = base.clone();
    let slot = slot_components_mut(&mut bad_health.components, id0)?;
    slot.health.max_hp = 0;
    assert_invalid(&bad_health, "invalid health snapshot");

    let mut bad_components_len = base.clone();
    bad_components_len.components.slots.push(None);
    assert_invalid(&bad_components_len, "components length mismatch");

    let mut partition_missing = base.clone();
    let missing_cells = &mut partition_missing.partition.cells;
    missing_cells.retain(|cell| !(cell.x == -1 && cell.y == -1));
    assert_invalid(&partition_missing, "partition missing live entity");

    let mut extra_entity = base.clone();
    let Some(cell) = extra_entity.partition.cells.get_mut(1) else {
        return Err("base snapshot missing partition cell 1".to_string());
    };
    assert_eq!((cell.x, cell.y), (0, 0));
    cell.entities.push(EntityId::new(2, 3));
    assert_invalid(&extra_entity, "partition extra entity");

    let mut cell_mismatch = base.clone();
    cell_mismatch.partition.cells = vec![
        PartitionCellSnapshot {
            x: -1,
            y: -1,
            entities: vec![id0, id1],
        },
        PartitionCellSnapshot {
            x: 0,
            y: 1,
            entities: vec![id3],
        },
    ];
    assert_invalid(&cell_mismatch, "partition cell mismatch");

    let mut unsorted_cells = base.clone();
    unsorted_cells.partition.cells.swap(0, 1);
    assert_invalid(&unsorted_cells, "partition unsorted cells");

    let mut duplicate_cell = base.clone();
    let Some(cell) = duplicate_cell.partition.cells.get_mut(1) else {
        return Err("base snapshot missing partition cell 1".to_string());
    };
    cell.x = -1;
    cell.y = -1;
    assert_invalid(&duplicate_cell, "partition duplicate cell coordinates");

    let mut duplicate_entity_across = base.clone();
    let Some(cell) = duplicate_entity_across.partition.cells.get_mut(1) else {
        return Err("base snapshot missing partition cell 1".to_string());
    };
    cell.entities.insert(0, id0);
    assert_invalid(
        &duplicate_entity_across,
        "partition duplicate entity across cells",
    );

    let mut out_of_range_cell = base.clone();
    let Some(cell) = out_of_range_cell.partition.cells.get_mut(2) else {
        return Err("base snapshot missing partition cell 2".to_string());
    };
    cell.x = MAX_PARTITION_CELL + 1;
    assert_invalid(&out_of_range_cell, "partition out-of-range cell");

    let player_count = u32::try_from(base.treasuries.len())
        .map_err(|_| "treasuries len must fit u32".to_string())?;
    let mut owner_at_limit = base.clone();
    let slot = slot_components_mut(&mut owner_at_limit.components, id0)?;
    slot.owner = player_count;
    assert_invalid(&owner_at_limit, "owner equals player count");

    let mut owner_max = base.clone();
    let slot = slot_components_mut(&mut owner_max.components, id0)?;
    slot.owner = u32::MAX;
    assert_invalid(&owner_max, "owner u32 max");

    let mut zero_players_live = base.clone();
    zero_players_live.treasuries = Vec::new();
    assert_invalid(&zero_players_live, "zero players with live entity");
    let empty_zero_players = World::new(42, 0, 0);
    let empty_snap = empty_zero_players.to_snapshot();
    assert!(empty_snap.treasuries.is_empty());
    assert!(World::from_snapshot(&empty_snap).is_ok());

    let last_player = player_count
        .checked_sub(1)
        .ok_or_else(|| "player count must be positive".to_string())?;
    let mut owner_last_valid = base.clone();
    let slot = slot_components_mut(&mut owner_last_valid.components, id0)?;
    slot.owner = last_player;
    assert_ne!(owner_last_valid, base);
    let restored_owner =
        World::from_snapshot(&owner_last_valid).map_err(|e| format!("last owner: {e}"))?;
    assert_eq!(restored_owner.entity_owner(id0), Some(last_player));

    let mut coupled_move = base.clone();
    let new_transform = cell_transform(2, 2, 55)?;
    let new_position = new_transform.position();
    let slot = slot_components_mut(&mut coupled_move.components, id0)?;
    slot.transform.position_x = new_position.x.to_raw();
    slot.transform.position_y = new_position.y.to_raw();
    slot.transform.altitude = new_transform.altitude().to_raw();
    let mut coupled_grid =
        PartitionGrid::from_snapshot(&coupled_move.partition).map_err(|e| e.to_string())?;
    assert!(coupled_grid.move_entity(id0, new_position));
    coupled_move.partition = coupled_grid.to_snapshot();
    assert_ne!(coupled_move, base);
    let restored_coupled =
        World::from_snapshot(&coupled_move).map_err(|e| format!("coupled move: {e}"))?;
    let moved_transform = restored_coupled
        .entity_transform(id0)
        .ok_or_else(|| "missing moved transform".to_string())?;
    assert_eq!(moved_transform.position(), new_position);
    assert_eq!(
        restored_coupled.partition().cell_of(id0),
        Some(PartitionCell { x: 2, y: 2 })
    );
    Ok(())
}

#[test]
fn p2b_world_snapshot_continuation_matches_uninterrupted_ticks() -> Result<(), String> {
    let mut arena = EntityArena::new();
    let mut columns = EntityColumns::new();
    let t0 = cell_transform(-1, -1, 10)?;
    let t1 = cell_transform(0, 0, 20)?;
    let t2 = cell_transform(1, 0, 30)?;
    let t3 = cell_transform(0, 1, 40)?;
    let id0 = spawn_entity(
        &mut arena,
        &mut columns,
        t0,
        0,
        11,
        make_health(100, 100, ArmorId::ArmorDefault)?,
    )?;
    let id1 = spawn_entity(
        &mut arena,
        &mut columns,
        t1,
        2,
        22,
        make_health(200, 120, ArmorId::ArmorVehicleLight)?,
    )?;
    let id2 = spawn_entity(
        &mut arena,
        &mut columns,
        t2,
        1,
        33,
        make_health(300, 300, ArmorId::ArmorInfantry)?,
    )?;
    let id3 = spawn_entity(
        &mut arena,
        &mut columns,
        t3,
        3,
        44,
        make_health(400, 400, ArmorId::ArmorStructure)?,
    )?;
    assert_eq!(id0, EntityId::new(0, 1));
    assert_eq!(id1, EntityId::new(1, 1));
    assert_eq!(id2, EntityId::new(2, 1));
    assert_eq!(id3, EntityId::new(3, 1));
    assert!(columns.despawn(&mut arena, id2));
    let mut grid = PartitionGrid::new();
    for id in arena.iter_alive() {
        let transform = columns
            .transform(&arena, id)
            .ok_or_else(|| format!("missing transform for {id}"))?;
        grid.insert(id, transform.position())
            .map_err(|e| e.to_string())?;
    }
    let mut base = World::new(123, 4, 500).to_snapshot();
    apply_to_world_snapshot(&mut base, &arena, &columns, &grid);
    let json = serde_json::to_string(&base).map_err(|e| e.to_string())?;
    let parsed: WorldSnapshot = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    assert_eq!(parsed, base);
    let mut world_a = World::from_snapshot(&base).map_err(|e| format!("world A: {e}"))?;
    let mut world_b = World::from_snapshot(&parsed).map_err(|e| format!("world B: {e}"))?;
    assert_eq!(world_a.hash_state(), world_b.hash_state());
    assert_eq!(world_a.to_snapshot(), world_b.to_snapshot());
    let initial_snapshot = world_a.to_snapshot();
    let components_before = initial_snapshot.components.clone();
    let partition_before = initial_snapshot.partition.clone();
    let entities_before = initial_snapshot.entities.clone();

    let mut distinct_hashes: Vec<u64> = Vec::new();
    for step in 0..300_u64 {
        for cmd in continuation_commands_for_tick(step) {
            assert!(world_a.enqueue_command(cmd.clone()));
            assert!(world_b.enqueue_command(cmd));
        }
        world_a.step_tick();
        world_b.step_tick();
        let hash_a = world_a.hash_state();
        let hash_b = world_b.hash_state();
        assert_eq!(hash_a, hash_b, "post-load divergence at step {step}");
        let snap_a = world_a.to_snapshot();
        let snap_b = world_b.to_snapshot();
        assert_eq!(snap_a, snap_b, "snapshot divergence at step {step}");
        assert_eq!(
            snap_a.components, components_before,
            "components mutated at step {step}"
        );
        assert_eq!(
            snap_a.partition, partition_before,
            "partition mutated at step {step}"
        );
        assert_eq!(
            snap_a.entities, entities_before,
            "entities mutated at step {step}"
        );
        assert_eq!(snap_b.components, components_before);
        assert_eq!(snap_b.partition, partition_before);
        assert_eq!(snap_b.entities, entities_before);
        if !distinct_hashes.contains(&hash_a) {
            distinct_hashes.push(hash_a);
        }
    }
    assert_eq!(world_a.tick(), 300);
    assert_eq!(world_b.tick(), 300);
    assert!(
        distinct_hashes.len() >= 2,
        "hashes did not vary across ticks"
    );

    let mut bad_components_version = parsed.clone();
    bad_components_version.components.format_version += 1;
    assert_ne!(bad_components_version, parsed);
    assert!(World::from_snapshot(&bad_components_version).is_err());
    let mut bad_partition_version = parsed.clone();
    bad_partition_version.partition.format_version += 1;
    assert_ne!(bad_partition_version, parsed);
    assert!(World::from_snapshot(&bad_partition_version).is_err());
    Ok(())
}
