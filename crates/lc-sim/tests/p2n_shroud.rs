// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for `INC-P2-N`: Phase-11 shroud visibility grid, `VisionColumns`,
//! temporary reveals, pending unlooks, and per-player dirty rects.

use lc_math::{Angle, Fixed, FixedVec2, LogicRng, xxhash64};
use lc_sim::{
    ArmorId, DamageableState, DeathBehavior, DeathFxKind, EntityArena, EntityColumns, EntityId,
    EntityTransform, LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION, LifecycleColumns, LifecycleState,
    LocomotorKind, MotionColumns, MotionState, PartitionGrid, PendingUnlookSnapshot,
    SHROUD_GRID_SNAPSHOT_FORMAT_VERSION, SNAPSHOT_FORMAT_VERSION, ShroudCell,
    ShroudDirtyRectSnapshot, ShroudGrid, ShroudGridSnapshot, ShroudStatus,
    TempShroudRevealSnapshot, VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION, VisionColumns,
    VisionColumnsSnapshot, VisionConfig, VisionConfigSnapshot, VisionSightingSnapshot,
    VisionSlotSnapshot, VisionState, World, WorldSnapshot, shroud_cell_center, shroud_cell_of,
    world_dist_to_shroud_cells,
};

fn vec2(x_raw: i32, y_raw: i32) -> FixedVec2 {
    FixedVec2::new(Fixed::from_raw(x_raw), Fixed::from_raw(y_raw))
}

fn spawn_unit(
    arena: &mut EntityArena,
    components: &mut EntityColumns,
    partition: &mut PartitionGrid,
    transform: EntityTransform,
    owner: u32,
    template_index: u16,
) -> Result<EntityId, String> {
    let health = DamageableState::new(
        Fixed::from_int(100),
        Fixed::from_int(100),
        ArmorId::ArmorDefault,
    )
    .map_err(|e| e.to_string())?;
    let id = components
        .spawn(arena, transform, owner, template_index, health)
        .map_err(|e| e.to_string())?;
    partition
        .insert(id, transform.position())
        .map_err(|e| e.to_string())?;
    Ok(id)
}

#[test]
fn world_shroud_snapshot_hash_and_exact_manual_canonical_bytes() -> Result<(), String> {
    assert_eq!(SNAPSHOT_FORMAT_VERSION, 12);
    let empty_world = World::new(42, 2, 100);
    let empty_snap = empty_world.to_snapshot();
    assert_eq!(empty_snap.format_version, 12);
    assert_eq!(
        empty_snap.vision.format_version,
        VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION
    );
    assert_eq!(
        empty_snap.shroud.format_version,
        SHROUD_GRID_SNAPSHOT_FORMAT_VERSION
    );
    assert!(empty_snap.vision.slots.is_empty());
    assert_eq!(empty_snap.shroud.width, 0);
    assert_eq!(empty_snap.shroud.height, 0);
    assert_eq!(empty_snap.shroud.player_count, 0);
    assert_eq!(empty_snap.shroud.unlook_persist_ticks, 30);
    assert_eq!(empty_snap.shroud.next_reveal_id, 1);
    assert!(empty_world.vision().slot_count() == 0);
    assert!(empty_world.shroud().is_empty());
    assert_eq!(empty_world.entity_vision(EntityId::new(0, 1)), None);

    // 1. Empty world manual canonical bytes: 214 bytes (166 + 4 vision + 44 shroud).
    let rng_state = LogicRng::from_seed(42).state();
    let mut expected_empty = Vec::new();
    expected_empty.extend_from_slice(&[0_u8; 8]); // arena
    expected_empty.extend_from_slice(&[0_u8; 4]); // components
    expected_empty.extend_from_slice(&[0_u8; 4]); // motions
    expected_empty.extend_from_slice(&[0_u8; 4]); // physics
    expected_empty.extend_from_slice(&[0_u8; 4]); // weapons
    expected_empty.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]); // projectiles
    expected_empty.extend_from_slice(&[0_u8; 4]); // turrets
    expected_empty.extend_from_slice(&[0_u8; 4]); // brains
    expected_empty.extend_from_slice(&[0_u8; 4]); // lifecycles
    expected_empty.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]); // debris
    expected_empty.extend_from_slice(&[0_u8; 4]); // last_tick_death_events
    expected_empty.extend_from_slice(&[0_u8; 4]); // vision
    expected_empty.extend_from_slice(&[
        0, 0, 0, 0, // width
        0, 0, 0, 0, // height
        0, 0, 0, 0, // player_count
        30, 0, 0, 0, // unlook_persist_ticks
        1, 0, 0, 0, 0, 0, 0, 0, // next_reveal_id
        0, 0, 0, 0, // ally_vision_masks len
        0, 0, 0, 0, // cells len
        0, 0, 0, 0, // temp_reveals len
        0, 0, 0, 0, // pending_unlooks len
        0, 0, 0, 0, // last_tick_dirty len
    ]); // shroud (44B)
    expected_empty.extend_from_slice(&[0_u8; 4]); // partition
    expected_empty.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0]); // path_grid
    expected_empty.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0]); // pathfinder
    expected_empty.extend_from_slice(&[0_u8; 8]); // tick
    expected_empty.extend_from_slice(&42_u64.to_le_bytes()); // seed
    for word in rng_state {
        expected_empty.extend_from_slice(&word.to_le_bytes());
    }
    expected_empty.extend_from_slice(&[2, 0, 0, 0, 100, 0, 0, 0, 100, 0, 0, 0]); // treasuries
    expected_empty.extend_from_slice(&[0, 0, 0, 0]); // pending commands
    expected_empty.extend_from_slice(&[0_u8; 8]); // applied
    expected_empty.extend_from_slice(&[0_u8; 8]); // rejected
    assert_eq!(expected_empty.len(), 214);
    assert_eq!(
        empty_world.hash_state(),
        xxhash64(0x4C43_2026_0001_0001, &expected_empty)
    );

    // 2. Populated world with asymmetric nonzero VisionColumns + 2x3 ShroudGrid.
    // Spawn, despawn, and respawn so slot 0 sits at generation 2 (allowing owner_generation
    // mutation to a valid stale generation 1 without altering arena state).
    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let dummy_id = spawn_unit(
        &mut arena,
        &mut components,
        &mut partition,
        EntityTransform::new(vec2(100, -200), Fixed::from_raw(300), Angle::from_raw(400)),
        0,
        1,
    )?;
    assert!(components.despawn(&mut arena, dummy_id));
    assert!(partition.remove(dummy_id));
    let id0 = spawn_unit(
        &mut arena,
        &mut components,
        &mut partition,
        EntityTransform::new(vec2(100, -200), Fixed::from_raw(300), Angle::from_raw(400)),
        1,
        19,
    )?;
    assert_eq!(id0, EntityId::new(0, 2));
    let mut snap = empty_world.to_snapshot();
    snap.entities = arena.to_snapshot();
    snap.components = components.to_snapshot();
    snap.motions.slots = vec![None];
    snap.physics.slots = vec![None];
    snap.weapons.slots = vec![None];
    snap.turrets.slots = vec![None];
    snap.brains.slots = vec![None];
    snap.lifecycles.slots = vec![None];
    snap.partition = partition.to_snapshot();
    snap.vision = VisionColumnsSnapshot {
        format_version: VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![Some(VisionSlotSnapshot {
            owner_generation: id0.generation(),
            config: VisionConfigSnapshot {
                shroud_clearing_range: 16_384_000,
                construction_clearing_range: 2_621_440,
                reveal_to_all: true,
            },
            under_construction: true,
            hidden_in_container: false,
            last_sighting: Some(VisionSightingSnapshot {
                center_x: 2,
                center_y: -3,
                radius_cells: 7,
                viewer_mask: 0b11,
            }),
        })],
    };
    snap.shroud = ShroudGridSnapshot {
        format_version: SHROUD_GRID_SNAPSHOT_FORMAT_VERSION,
        width: 2,
        height: 3,
        player_count: 2,
        unlook_persist_ticks: 17,
        next_reveal_id: 9,
        ally_vision_masks: vec![0b11, 0b10],
        statuses: vec![2, 1, 0, 2, 0, 2, 1, 2, 0, 2, 0, 1],
        active_shroud_levels: vec![3, 0, 5, 7, 0, 11, 0, 13, 17, 19, 23, 0],
        temp_reveals: vec![TempShroudRevealSnapshot {
            id: 4,
            center_x: -3,
            center_y: 6,
            radius_cells: 2,
            viewer_mask: 0b01,
            remaining_ticks: 11,
        }],
        pending_unlooks: vec![PendingUnlookSnapshot {
            center_x: 8,
            center_y: -5,
            radius_cells: 3,
            viewer_mask: 0b10,
            remaining_ticks: 13,
        }],
        last_tick_dirty: vec![
            Some(ShroudDirtyRectSnapshot {
                min_x: 0,
                min_y: 0,
                max_x: 1,
                max_y: 1,
            }),
            None,
        ],
    };

    // Exact manual canonical bytes for the populated world (468 bytes).
    let mut expected_populated = Vec::new();
    // arena (13B)
    expected_populated.extend_from_slice(&1_u32.to_le_bytes()); // slots len
    expected_populated.extend_from_slice(&2_u32.to_le_bytes()); // slot 0 gen
    expected_populated.push(1); // slot 0 alive
    expected_populated.extend_from_slice(&0_u32.to_le_bytes()); // free_list len
    // components (64B)
    expected_populated.extend_from_slice(&1_u32.to_le_bytes()); // slots len
    expected_populated.push(1); // slot 0 present
    expected_populated.extend_from_slice(&100_i32.to_le_bytes()); // pos.x
    expected_populated.extend_from_slice(&(-200_i32).to_le_bytes()); // pos.y
    expected_populated.extend_from_slice(&300_i32.to_le_bytes()); // altitude
    expected_populated.extend_from_slice(&400_u16.to_le_bytes()); // yaw
    expected_populated.extend_from_slice(&1_u32.to_le_bytes()); // owner
    expected_populated.extend_from_slice(&19_u16.to_le_bytes()); // template_index
    expected_populated.extend_from_slice(&6_553_600_i32.to_le_bytes()); // current_hp
    expected_populated.extend_from_slice(&6_553_600_i32.to_le_bytes()); // prev_hp
    expected_populated.extend_from_slice(&6_553_600_i32.to_le_bytes()); // max_hp
    expected_populated.push(0); // armor_id (ArmorDefault)
    expected_populated.push(0); // damage_state (Pristine)
    expected_populated.push(0); // effectively_dead (false)
    expected_populated.extend_from_slice(&0_u64.to_le_bytes()); // last_damage_tick
    expected_populated.extend_from_slice(&0_u64.to_le_bytes()); // damage_callback_count
    expected_populated.extend_from_slice(&0_u64.to_le_bytes()); // death_event_count
    // motions, physics, weapons (5B each)
    expected_populated.extend_from_slice(&[1, 0, 0, 0, 0]);
    expected_populated.extend_from_slice(&[1, 0, 0, 0, 0]);
    expected_populated.extend_from_slice(&[1, 0, 0, 0, 0]);
    // projectiles (12B)
    expected_populated.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // turrets, brains, lifecycles (5B each)
    expected_populated.extend_from_slice(&[1, 0, 0, 0, 0]);
    expected_populated.extend_from_slice(&[1, 0, 0, 0, 0]);
    expected_populated.extend_from_slice(&[1, 0, 0, 0, 0]);
    // debris (12B)
    expected_populated.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // last_tick_death_events (4B)
    expected_populated.extend_from_slice(&0_u32.to_le_bytes());
    // vision (41B)
    expected_populated.extend_from_slice(&1_u32.to_le_bytes()); // slots len
    expected_populated.push(1); // slot 0 present
    expected_populated.extend_from_slice(&2_u32.to_le_bytes()); // owner_generation
    expected_populated.extend_from_slice(&16_384_000_i32.to_le_bytes()); // shroud_clearing_range
    expected_populated.extend_from_slice(&2_621_440_i32.to_le_bytes()); // construction_clearing_range
    expected_populated.push(1); // reveal_to_all
    expected_populated.push(1); // under_construction
    expected_populated.push(0); // hidden_in_container
    expected_populated.push(1); // has_sighting
    expected_populated.extend_from_slice(&2_i32.to_le_bytes()); // center_x
    expected_populated.extend_from_slice(&(-3_i32).to_le_bytes()); // center_y
    expected_populated.extend_from_slice(&7_u32.to_le_bytes()); // radius_cells
    expected_populated.extend_from_slice(&0b11_u64.to_le_bytes()); // viewer_mask
    // shroud (170B)
    expected_populated.extend_from_slice(&2_u32.to_le_bytes()); // width
    expected_populated.extend_from_slice(&3_u32.to_le_bytes()); // height
    expected_populated.extend_from_slice(&2_u32.to_le_bytes()); // player_count
    expected_populated.extend_from_slice(&17_u32.to_le_bytes()); // unlook_persist_ticks
    expected_populated.extend_from_slice(&9_u64.to_le_bytes()); // next_reveal_id
    expected_populated.extend_from_slice(&2_u32.to_le_bytes()); // ally_vision_masks len
    expected_populated.extend_from_slice(&0b11_u64.to_le_bytes());
    expected_populated.extend_from_slice(&0b10_u64.to_le_bytes());
    expected_populated.extend_from_slice(&12_u32.to_le_bytes()); // cells len
    for (status, level) in [
        (2_u8, 3_u16),
        (1_u8, 0_u16),
        (0_u8, 5_u16),
        (2_u8, 7_u16),
        (0_u8, 0_u16),
        (2_u8, 11_u16),
        (1_u8, 0_u16),
        (2_u8, 13_u16),
        (0_u8, 17_u16),
        (2_u8, 19_u16),
        (0_u8, 23_u16),
        (1_u8, 0_u16),
    ] {
        expected_populated.push(status);
        expected_populated.extend_from_slice(&level.to_le_bytes());
    }
    expected_populated.extend_from_slice(&1_u32.to_le_bytes()); // temp_reveals len
    expected_populated.extend_from_slice(&4_u64.to_le_bytes()); // id
    expected_populated.extend_from_slice(&(-3_i32).to_le_bytes()); // center_x
    expected_populated.extend_from_slice(&6_i32.to_le_bytes()); // center_y
    expected_populated.extend_from_slice(&2_u32.to_le_bytes()); // radius_cells
    expected_populated.extend_from_slice(&0b01_u64.to_le_bytes()); // viewer_mask
    expected_populated.extend_from_slice(&11_u32.to_le_bytes()); // remaining_ticks
    expected_populated.extend_from_slice(&1_u32.to_le_bytes()); // pending_unlooks len
    expected_populated.extend_from_slice(&8_i32.to_le_bytes()); // center_x
    expected_populated.extend_from_slice(&(-5_i32).to_le_bytes()); // center_y
    expected_populated.extend_from_slice(&3_u32.to_le_bytes()); // radius_cells
    expected_populated.extend_from_slice(&0b10_u64.to_le_bytes()); // viewer_mask
    expected_populated.extend_from_slice(&13_u32.to_le_bytes()); // remaining_ticks
    expected_populated.extend_from_slice(&2_u32.to_le_bytes()); // last_tick_dirty len
    expected_populated.push(1); // player 0 Some
    expected_populated.extend_from_slice(&0_u32.to_le_bytes()); // min_x
    expected_populated.extend_from_slice(&0_u32.to_le_bytes()); // min_y
    expected_populated.extend_from_slice(&1_u32.to_le_bytes()); // max_x
    expected_populated.extend_from_slice(&1_u32.to_le_bytes()); // max_y
    expected_populated.push(0); // player 1 None
    // partition (24B): vec2(100, -200) -> cell (0, -1), entity (0, 2)
    expected_populated.extend_from_slice(&1_u32.to_le_bytes()); // cell count
    expected_populated.extend_from_slice(&0_i32.to_le_bytes()); // cell x
    expected_populated.extend_from_slice(&(-1_i32).to_le_bytes()); // cell y
    expected_populated.extend_from_slice(&1_u32.to_le_bytes()); // entities len
    expected_populated.extend_from_slice(&0_u32.to_le_bytes()); // entity slot
    expected_populated.extend_from_slice(&2_u32.to_le_bytes()); // entity gen
    // path_grid (9B), pathfinder (9B)
    expected_populated.extend_from_slice(&[0_u8; 9]);
    expected_populated.extend_from_slice(&[0_u8; 9]);
    // tick, seed, rng_state, treasuries, pending_commands, applied, rejected
    expected_populated.extend_from_slice(&0_u64.to_le_bytes()); // tick
    expected_populated.extend_from_slice(&42_u64.to_le_bytes()); // seed
    for word in rng_state {
        expected_populated.extend_from_slice(&word.to_le_bytes());
    }
    expected_populated.extend_from_slice(&[2, 0, 0, 0, 100, 0, 0, 0, 100, 0, 0, 0]); // treasuries
    expected_populated.extend_from_slice(&0_u32.to_le_bytes()); // pending commands
    expected_populated.extend_from_slice(&0_u64.to_le_bytes()); // applied
    expected_populated.extend_from_slice(&0_u64.to_le_bytes()); // rejected
    assert_eq!(expected_populated.len(), 468);

    let pop = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    let base_hash = pop.hash_state();
    assert_eq!(
        base_hash,
        xxhash64(0x4C43_2026_0001_0001, &expected_populated)
    );
    let json = serde_json::to_vec(&pop.to_snapshot()).map_err(|e| e.to_string())?;
    let rt_snap: WorldSnapshot = serde_json::from_slice(&json).map_err(|e| e.to_string())?;
    let rt = World::from_snapshot(&rt_snap).map_err(|e| e.to_string())?;
    assert_eq!(rt.hash_state(), base_hash);
    assert_eq!(rt.to_snapshot(), pop.to_snapshot());
    assert_eq!(
        rt.shroud().cell_status(0, ShroudCell { x: 0, y: 0 }),
        ShroudStatus::Clear
    );
    assert_eq!(
        rt.shroud().cell_status(0, ShroudCell { x: 1, y: 0 }),
        ShroudStatus::Fogged
    );
    assert_eq!(
        rt.shroud().cell_status(1, ShroudCell { x: 0, y: 0 }),
        ShroudStatus::Fogged
    );
    assert_eq!(
        rt.shroud().cell_status(1, ShroudCell { x: 1, y: 0 }),
        ShroudStatus::Clear
    );
    assert_eq!(
        rt.shroud()
            .active_shroud_level(1, ShroudCell { x: 1, y: 0 }),
        13
    );

    // Exhaustive hash sensitivity checks: every field of VisionColumns and ShroudGrid.
    let assert_mutated_differs =
        |label: &str, mutate: fn(&mut WorldSnapshot)| -> Result<(), String> {
            let mut s = snap.clone();
            mutate(&mut s);
            let h = World::from_snapshot(&s)
                .map_err(|e| format!("{label}: {e}"))?
                .hash_state();
            assert_ne!(h, base_hash, "hash did not change for {label}");
            Ok(())
        };

    // VisionColumns.slots[0] fields
    assert_mutated_differs("vision.owner_generation", |s| {
        if let Some(Some(slot)) = s.vision.slots.get_mut(0) {
            slot.owner_generation = 1;
        }
    })?;
    assert_mutated_differs("vision.config.shroud_clearing_range", |s| {
        if let Some(Some(slot)) = s.vision.slots.get_mut(0) {
            slot.config.shroud_clearing_range += 1;
        }
    })?;
    assert_mutated_differs("vision.config.construction_clearing_range", |s| {
        if let Some(Some(slot)) = s.vision.slots.get_mut(0) {
            slot.config.construction_clearing_range += 1;
        }
    })?;
    assert_mutated_differs("vision.config.reveal_to_all", |s| {
        if let Some(Some(slot)) = s.vision.slots.get_mut(0) {
            slot.config.reveal_to_all = false;
        }
    })?;
    assert_mutated_differs("vision.under_construction", |s| {
        if let Some(Some(slot)) = s.vision.slots.get_mut(0) {
            slot.under_construction = false;
        }
    })?;
    assert_mutated_differs("vision.hidden_in_container", |s| {
        if let Some(Some(slot)) = s.vision.slots.get_mut(0) {
            slot.hidden_in_container = true;
        }
    })?;
    assert_mutated_differs("vision.last_sighting.center_x", |s| {
        if let Some(Some(slot)) = s.vision.slots.get_mut(0)
            && let Some(sg) = slot.last_sighting.as_mut()
        {
            sg.center_x = 3;
        }
    })?;
    assert_mutated_differs("vision.last_sighting.center_y", |s| {
        if let Some(Some(slot)) = s.vision.slots.get_mut(0)
            && let Some(sg) = slot.last_sighting.as_mut()
        {
            sg.center_y = -2;
        }
    })?;
    assert_mutated_differs("vision.last_sighting.radius_cells", |s| {
        if let Some(Some(slot)) = s.vision.slots.get_mut(0)
            && let Some(sg) = slot.last_sighting.as_mut()
        {
            sg.radius_cells = 6;
        }
    })?;
    assert_mutated_differs("vision.last_sighting.viewer_mask", |s| {
        if let Some(Some(slot)) = s.vision.slots.get_mut(0)
            && let Some(sg) = slot.last_sighting.as_mut()
        {
            sg.viewer_mask = 0b01;
        }
    })?;
    assert_mutated_differs("vision.last_sighting Some->None", |s| {
        if let Some(Some(slot)) = s.vision.slots.get_mut(0) {
            slot.last_sighting = None;
        }
    })?;

    // ShroudGrid fields
    assert_mutated_differs("shroud.width_height_swap", |s| {
        s.shroud.width = 3;
        s.shroud.height = 2;
    })?;
    assert_mutated_differs("shroud.unlook_persist_ticks", |s| {
        s.shroud.unlook_persist_ticks = 18;
    })?;
    assert_mutated_differs("shroud.next_reveal_id", |s| {
        s.shroud.next_reveal_id = 10;
    })?;
    assert_mutated_differs("shroud.ally_vision_masks[0]", |s| {
        s.shroud.ally_vision_masks[0] = 0b01;
    })?;
    assert_mutated_differs("shroud.statuses[4]", |s| {
        s.shroud.statuses[4] = 1; // level is 0, so Shrouded -> Fogged is valid
    })?;
    assert_mutated_differs("shroud.active_shroud_levels[3]", |s| {
        s.shroud.active_shroud_levels[3] = 8;
    })?;
    assert_mutated_differs("shroud.temp_reveals[0].id", |s| {
        s.shroud.temp_reveals[0].id = 5;
    })?;
    assert_mutated_differs("shroud.temp_reveals[0].center_x", |s| {
        s.shroud.temp_reveals[0].center_x = -2;
    })?;
    assert_mutated_differs("shroud.temp_reveals[0].center_y", |s| {
        s.shroud.temp_reveals[0].center_y = 7;
    })?;
    assert_mutated_differs("shroud.temp_reveals[0].radius_cells", |s| {
        s.shroud.temp_reveals[0].radius_cells = 3;
    })?;
    assert_mutated_differs("shroud.temp_reveals[0].viewer_mask", |s| {
        s.shroud.temp_reveals[0].viewer_mask = 0b11;
    })?;
    assert_mutated_differs("shroud.temp_reveals[0].remaining_ticks", |s| {
        s.shroud.temp_reveals[0].remaining_ticks = 12;
    })?;
    assert_mutated_differs("shroud.pending_unlooks[0].center_x", |s| {
        s.shroud.pending_unlooks[0].center_x = 9;
    })?;
    assert_mutated_differs("shroud.pending_unlooks[0].center_y", |s| {
        s.shroud.pending_unlooks[0].center_y = -4;
    })?;
    assert_mutated_differs("shroud.pending_unlooks[0].radius_cells", |s| {
        s.shroud.pending_unlooks[0].radius_cells = 4;
    })?;
    assert_mutated_differs("shroud.pending_unlooks[0].viewer_mask", |s| {
        s.shroud.pending_unlooks[0].viewer_mask = 0b11;
    })?;
    assert_mutated_differs("shroud.pending_unlooks[0].remaining_ticks", |s| {
        s.shroud.pending_unlooks[0].remaining_ticks = 14;
    })?;
    assert_mutated_differs("shroud.last_tick_dirty[0].min_x", |s| {
        if let Some(Some(r)) = s.shroud.last_tick_dirty.get_mut(0) {
            r.min_x = 1;
        }
    })?;
    assert_mutated_differs("shroud.last_tick_dirty[0].min_y", |s| {
        if let Some(Some(r)) = s.shroud.last_tick_dirty.get_mut(0) {
            r.min_y = 1;
        }
    })?;
    assert_mutated_differs("shroud.last_tick_dirty[0].max_x", |s| {
        if let Some(Some(r)) = s.shroud.last_tick_dirty.get_mut(0) {
            r.max_x = 0;
        }
    })?;
    assert_mutated_differs("shroud.last_tick_dirty[0].max_y", |s| {
        if let Some(Some(r)) = s.shroud.last_tick_dirty.get_mut(0) {
            r.max_y = 0;
        }
    })?;
    assert_mutated_differs("shroud.last_tick_dirty[1] None->Some", |s| {
        s.shroud.last_tick_dirty[1] = Some(ShroudDirtyRectSnapshot {
            min_x: 1,
            min_y: 0,
            max_x: 1,
            max_y: 0,
        });
    })?;
    Ok(())
}

#[test]
fn world_shroud_snapshot_validation_matrix() -> Result<(), String> {
    let base_world = World::new(7, 2, 100);
    let mut base = base_world.to_snapshot();
    base.shroud = ShroudGrid::new(4, 4, 2)
        .map_err(|e| e.to_string())?
        .to_snapshot();
    // Positive counter-case succeeds.
    assert!(World::from_snapshot(&base).is_ok());

    // 1. Player count mismatch between non-empty shroud and treasuries.
    let mut mismatch = base.clone();
    mismatch.treasuries.push(100);
    assert!(World::from_snapshot(&mismatch).is_err());

    // 2. Invalid vision version / owner / viewer_mask.
    let mut bad_vision_ver = base.clone();
    bad_vision_ver.vision.format_version = 99;
    assert!(World::from_snapshot(&bad_vision_ver).is_err());

    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let id0 = spawn_unit(
        &mut arena,
        &mut components,
        &mut partition,
        EntityTransform::new(FixedVec2::ZERO, Fixed::ZERO, Angle::ZERO),
        0,
        1,
    )?;
    let mut with_unit = base.clone();
    with_unit.entities = arena.to_snapshot();
    with_unit.components = components.to_snapshot();
    with_unit.motions.slots = vec![None];
    with_unit.physics.slots = vec![None];
    with_unit.weapons.slots = vec![None];
    with_unit.turrets.slots = vec![None];
    with_unit.brains.slots = vec![None];
    with_unit.lifecycles.slots = vec![None];
    with_unit.partition = partition.to_snapshot();
    with_unit.vision.slots = vec![Some(VisionSlotSnapshot {
        owner_generation: id0.generation(),
        config: VisionConfigSnapshot {
            shroud_clearing_range: 16_384_000,
            construction_clearing_range: 0,
            reveal_to_all: false,
        },
        under_construction: false,
        hidden_in_container: false,
        last_sighting: Some(VisionSightingSnapshot {
            center_x: 0,
            center_y: 0,
            radius_cells: 2,
            viewer_mask: 0b01,
        }),
    })];
    assert!(World::from_snapshot(&with_unit).is_ok());

    let mut bad_owner = with_unit.clone();
    if let Some(Some(slot)) = bad_owner.vision.slots.get_mut(0) {
        slot.owner_generation = id0.generation() + 1;
    }
    assert!(World::from_snapshot(&bad_owner).is_err());

    let mut bad_mask = with_unit;
    if let Some(Some(slot)) = bad_mask.vision.slots.get_mut(0)
        && let Some(sg) = slot.last_sighting.as_mut()
    {
        sg.viewer_mask = 0b100; // bit 2 invalid for 2 players
    }
    assert!(World::from_snapshot(&bad_mask).is_err());

    // 3. Invalid shroud cell state, dimensions, and dirty rect.
    let mut bad_cell = base.clone();
    bad_cell.shroud.statuses[0] = ShroudStatus::Fogged.code();
    bad_cell.shroud.active_shroud_levels[0] = 1;
    assert!(World::from_snapshot(&bad_cell).is_err());

    let mut bad_dim = base.clone();
    bad_dim.shroud.width = 0;
    assert!(World::from_snapshot(&bad_dim).is_err());

    let mut bad_dirty = base.clone();
    bad_dirty.shroud.last_tick_dirty[0] = Some(ShroudDirtyRectSnapshot {
        min_x: 2,
        min_y: 0,
        max_x: 1,
        max_y: 0,
    });
    assert!(World::from_snapshot(&bad_dirty).is_err());

    // 4. Unknown root fields allowed on both root DTOs; unknown nested fields rejected on all 6 nested DTOs.
    let mut shroud_root_extra = serde_json::to_value(&base.shroud).map_err(|e| e.to_string())?;
    if let Some(obj) = shroud_root_extra.as_object_mut() {
        obj.insert("unknown_future_root".to_string(), serde_json::json!(true));
    }
    assert!(serde_json::from_value::<ShroudGridSnapshot>(shroud_root_extra).is_ok());

    let mut vision_root_extra = serde_json::to_value(&base.vision).map_err(|e| e.to_string())?;
    if let Some(obj) = vision_root_extra.as_object_mut() {
        obj.insert("unknown_future_root".to_string(), serde_json::json!(true));
    }
    assert!(serde_json::from_value::<VisionColumnsSnapshot>(vision_root_extra).is_ok());

    let bad_nested_slot = r#"{"owner_generation":1,"config":{"shroud_clearing_range":0,"construction_clearing_range":0,"reveal_to_all":false},"under_construction":false,"hidden_in_container":false,"last_sighting":null,"extra":1}"#;
    assert!(serde_json::from_str::<VisionSlotSnapshot>(bad_nested_slot).is_err());

    let bad_nested_config = r#"{"shroud_clearing_range":0,"construction_clearing_range":0,"reveal_to_all":false,"extra":1}"#;
    assert!(serde_json::from_str::<VisionConfigSnapshot>(bad_nested_config).is_err());

    let bad_nested_sighting =
        r#"{"center_x":0,"center_y":0,"radius_cells":1,"viewer_mask":1,"extra":1}"#;
    assert!(serde_json::from_str::<VisionSightingSnapshot>(bad_nested_sighting).is_err());

    let bad_nested_temp = r#"{"id":1,"center_x":0,"center_y":0,"radius_cells":1,"viewer_mask":1,"remaining_ticks":1,"extra":1}"#;
    assert!(serde_json::from_str::<TempShroudRevealSnapshot>(bad_nested_temp).is_err());

    let bad_nested_pending = r#"{"center_x":0,"center_y":0,"radius_cells":1,"viewer_mask":1,"remaining_ticks":1,"extra":1}"#;
    assert!(serde_json::from_str::<PendingUnlookSnapshot>(bad_nested_pending).is_err());

    let bad_nested_dirty = r#"{"min_x":0,"min_y":0,"max_x":0,"max_y":0,"extra":1}"#;
    assert!(serde_json::from_str::<ShroudDirtyRectSnapshot>(bad_nested_dirty).is_err());
    Ok(())
}

#[test]
fn world_step_tick_phase11_movement_death_unlook_persist_and_temp_reveal() -> Result<(), String> {
    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let mut motions = MotionColumns::new();
    let mut lifecycles = LifecycleColumns::new();
    let mut vision = VisionColumns::new();

    // Start near right edge of cell (3, 5) moving east so tick 0 crosses into cell (4, 5).
    let start_pos = FixedVec2::new(Fixed::from_int(158), Fixed::from_int(220));
    let dest_pos = FixedVec2::new(Fixed::from_int(600), Fixed::from_int(220));
    assert_eq!(shroud_cell_of(start_pos), ShroudCell { x: 3, y: 5 });
    let id0 = spawn_unit(
        &mut arena,
        &mut components,
        &mut partition,
        EntityTransform::new(start_pos, Fixed::ZERO, Angle::ZERO),
        0,
        5,
    )?;
    let jet_speed = LocomotorKind::Jet.profile().speed;
    motions
        .attach(
            &arena,
            id0,
            MotionState::with_speed(LocomotorKind::Jet, jet_speed, vec![dest_pos])
                .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    lifecycles
        .attach(
            &arena,
            id0,
            LifecycleState::new(
                Some(DeathBehavior {
                    destroy_on_death: true,
                    death_fx: Some(DeathFxKind::ExplosionMed),
                    death_ocl: None,
                }),
                Some(3),
            )
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    vision
        .attach(
            &arena,
            id0,
            VisionState::new(VisionConfig {
                shroud_clearing_range: Fixed::from_int(40), // 1 cell
                construction_clearing_range: Fixed::ZERO,
                reveal_to_all: false,
            })
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let mut shroud = ShroudGrid::new(16, 16, 2).map_err(|e| e.to_string())?;
    shroud.set_unlook_persist_ticks(2);
    shroud
        .set_shared_vision(0, 1, true)
        .map_err(|e| e.to_string())?;
    let recon_radius = world_dist_to_shroud_cells(Fixed::from_int(200));
    assert_eq!(recon_radius, 5);
    let _ = shroud
        .add_temp_reveal(ShroudCell { x: 10, y: 10 }, recon_radius, 0b01, 2)
        .map_err(|e| e.to_string())?;

    let base_snap = World::new(123, 2, 500).to_snapshot();
    let mut shrouded_snap = base_snap.clone();
    shrouded_snap.entities = arena.to_snapshot();
    shrouded_snap.components = components.to_snapshot();
    shrouded_snap.motions = motions.to_snapshot(&arena);
    shrouded_snap.physics.slots = vec![None];
    shrouded_snap.weapons.slots = vec![None];
    shrouded_snap.turrets.slots = vec![None];
    shrouded_snap.brains.slots = vec![None];
    shrouded_snap.lifecycles = lifecycles.to_snapshot(&arena);
    shrouded_snap.vision = vision.to_snapshot(&arena);
    shrouded_snap.shroud = shroud.to_snapshot();
    shrouded_snap.partition = partition.to_snapshot();

    let mut unshrouded_snap = shrouded_snap.clone();
    unshrouded_snap.shroud = ShroudGrid::empty().to_snapshot();

    let mut world = World::from_snapshot(&shrouded_snap).map_err(|e| e.to_string())?;
    let mut control = World::from_snapshot(&unshrouded_snap).map_err(|e| e.to_string())?;

    // Tick 0: unit crosses into (4, 5), reveals for p0 and ally p1; temp reveal illuminates (10, 10) for p0 only.
    world.step_tick();
    control.step_tick();
    assert_eq!(
        world.to_snapshot().rng_state,
        control.to_snapshot().rng_state
    );
    assert!(world.entity_is_alive(id0));
    assert_eq!(
        world.shroud().cell_status(0, ShroudCell { x: 4, y: 5 }),
        ShroudStatus::Clear
    );
    assert_eq!(
        world.shroud().cell_status(1, ShroudCell { x: 4, y: 5 }),
        ShroudStatus::Clear
    );
    assert_eq!(
        world.shroud().cell_status(0, ShroudCell { x: 10, y: 10 }),
        ShroudStatus::Clear
    );
    assert_eq!(
        world.shroud().cell_status(1, ShroudCell { x: 10, y: 10 }),
        ShroudStatus::Shrouded
    );
    assert_eq!(world.shroud().temp_reveals().len(), 1);
    assert_eq!(world.shroud().temp_reveals()[0].remaining_ticks(), 1);
    assert!(world.shroud().last_tick_dirty_rect(0).is_some());
    assert!(world.shroud().last_tick_dirty_rect(1).is_some());

    // Tick 1: temp reveal expires (still Clear this tick); unit stays alive.
    world.step_tick();
    control.step_tick();
    assert_eq!(
        world.to_snapshot().rng_state,
        control.to_snapshot().rng_state
    );
    assert!(world.shroud().temp_reveals().is_empty());
    assert_eq!(
        world.shroud().cell_status(0, ShroudCell { x: 10, y: 10 }),
        ShroudStatus::Clear
    );

    // Tick 2: recon area falls to Fogged; Phase 9 despawns id0; Phase 11 leaves stale VisionEntry with last_sighting == None and queues PendingUnlook.
    world.step_tick();
    control.step_tick();
    assert_eq!(
        world.to_snapshot().rng_state,
        control.to_snapshot().rng_state
    );
    assert_eq!(
        world.shroud().cell_status(0, ShroudCell { x: 10, y: 10 }),
        ShroudStatus::Fogged
    );
    assert!(!world.entity_is_alive(id0));
    assert_eq!(world.entity_vision(id0), None);
    assert_eq!(world.vision().slot_count(), 1);
    let post_death_snap = world.to_snapshot();
    assert_eq!(
        post_death_snap.lifecycles.format_version,
        LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION
    );
    assert!(
        post_death_snap.vision.slots[0]
            .as_ref()
            .is_some_and(|s| s.last_sighting.is_none())
    );
    let post_arena =
        EntityArena::from_snapshot(&post_death_snap.entities).map_err(|e| e.to_string())?;
    assert_eq!(world.vision().live_count(&post_arena), 0);
    // Roundtrip succeeds with inert stale VisionEntry.
    let reloaded = World::from_snapshot(&post_death_snap).map_err(|e| e.to_string())?;
    assert_eq!(reloaded.hash_state(), world.hash_state());
    assert!(!world.shroud().pending_unlooks().is_empty());

    // Step until all pending unlooks expire + 1 tick: revealed cells fall to Fogged for both players.
    world.step_ticks(3);
    control.step_ticks(3);
    assert_eq!(
        world.to_snapshot().rng_state,
        control.to_snapshot().rng_state
    );
    assert!(world.shroud().pending_unlooks().is_empty());
    assert_eq!(
        world.shroud().cell_status(0, ShroudCell { x: 4, y: 5 }),
        ShroudStatus::Fogged
    );
    assert_eq!(
        world.shroud().cell_status(1, ShroudCell { x: 4, y: 5 }),
        ShroudStatus::Fogged
    );
    Ok(())
}

#[test]
fn world_mid_shroud_snapshot_continuation_parity_and_u64_max_tick() -> Result<(), String> {
    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let mut vision = VisionColumns::new();
    let id0 = spawn_unit(
        &mut arena,
        &mut components,
        &mut partition,
        EntityTransform::new(
            shroud_cell_center(ShroudCell { x: 2, y: 2 }),
            Fixed::ZERO,
            Angle::ZERO,
        ),
        0,
        1,
    )?;
    vision
        .attach(
            &arena,
            id0,
            VisionState::new(VisionConfig {
                shroud_clearing_range: Fixed::from_int(80),
                construction_clearing_range: Fixed::ZERO,
                reveal_to_all: false,
            })
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let mut shroud = ShroudGrid::new(10, 10, 2).map_err(|e| e.to_string())?;
    shroud.set_unlook_persist_ticks(4);
    let _ = shroud
        .add_temp_reveal(ShroudCell { x: 7, y: 7 }, 2, 0b10, 5)
        .map_err(|e| e.to_string())?;
    let mut snap = World::new(9001, 2, 250).to_snapshot();
    snap.tick = u64::MAX - 1;
    snap.entities = arena.to_snapshot();
    snap.components = components.to_snapshot();
    snap.motions.slots = vec![None];
    snap.physics.slots = vec![None];
    snap.weapons.slots = vec![None];
    snap.turrets.slots = vec![None];
    snap.brains.slots = vec![None];
    snap.lifecycles.slots = vec![None];
    snap.vision = vision.to_snapshot(&arena);
    snap.shroud = shroud.to_snapshot();
    snap.partition = partition.to_snapshot();
    // Inject a pending unlook mid-flight so save/load crosses both unlook & temp reveal countdowns and u64::MAX wrap.
    snap.shroud.pending_unlooks.push(PendingUnlookSnapshot {
        center_x: 5,
        center_y: 2,
        radius_cells: 1,
        viewer_mask: 0b01,
        remaining_ticks: 3,
    });

    let mut uninterrupted = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    uninterrupted.step_ticks(2); // wraps u64::MAX -> 0
    assert_eq!(uninterrupted.tick(), 0);

    let mid_bytes = serde_json::to_vec(&uninterrupted.to_snapshot()).map_err(|e| e.to_string())?;
    let mid_snap: WorldSnapshot = serde_json::from_slice(&mid_bytes).map_err(|e| e.to_string())?;
    let mut resumed = World::from_snapshot(&mid_snap).map_err(|e| e.to_string())?;
    assert_eq!(resumed.hash_state(), uninterrupted.hash_state());

    for _ in 0..8 {
        uninterrupted.step_tick();
        resumed.step_tick();
        assert_eq!(resumed.hash_state(), uninterrupted.hash_state());
        assert_eq!(
            resumed.shroud().player_status_bytes(0),
            uninterrupted.shroud().player_status_bytes(0)
        );
        assert_eq!(
            resumed.shroud().player_status_bytes(1),
            uninterrupted.shroud().player_status_bytes(1)
        );
    }
    assert_eq!(resumed.tick(), 8);
    assert!(resumed.shroud().pending_unlooks().is_empty());
    assert!(resumed.shroud().temp_reveals().is_empty());
    Ok(())
}
