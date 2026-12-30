// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for `INC-P2-A` (entity arena, tick clock, world entity integration).

use lc_math::{CanonicalWriter, Fixed, FixedVec2};
use lc_sim::{
    ArenaError, ArmorId, BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION, BrainColumnsSnapshot,
    DEBRIS_STORE_SNAPSHOT_FORMAT_VERSION, DEFAULT_UNLOOK_PERSIST_TICKS, DamageableState,
    DebrisStoreSnapshot, ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION,
    ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION, EntityArena, EntityArenaSnapshot,
    EntityColumnsSnapshot, EntityId, EntitySlotComponentsSnapshot, EntitySlotSnapshot,
    LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION, LOGIC_TICKS_PER_SECOND, LifecycleColumnsSnapshot,
    MAX_ENTITY_SLOTS, MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION, MotionColumnsSnapshot,
    PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, PartitionGrid, PhysicsColumnsSnapshot,
    SHROUD_GRID_SNAPSHOT_FORMAT_VERSION, SNAPSHOT_FORMAT_VERSION, ShroudGridSnapshot, SimCommand,
    SimPhase, SnapshotError, TICK_DURATION, TICK_DURATION_RAW,
    TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION, TransformSnapshot, TurretColumnsSnapshot,
    VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION, VisionColumnsSnapshot,
    WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION, WeaponColumnsSnapshot, World, WorldSnapshot,
    ms_to_ticks_ceil,
};

fn alloc_ok(arena: &mut EntityArena) -> Result<EntityId, String> {
    arena.alloc().map_err(|e| format!("alloc failed: {e}"))
}

fn restore(snap: &EntityArenaSnapshot) -> Result<EntityArena, String> {
    EntityArena::from_snapshot(snap).map_err(|e| format!("from_snapshot failed: {e}"))
}

fn slot_snapshot(generation: u32, alive: bool) -> EntitySlotSnapshot {
    EntitySlotSnapshot { generation, alive }
}

fn arena_snapshot(slots: Vec<EntitySlotSnapshot>, free_list: Vec<u32>) -> EntityArenaSnapshot {
    EntityArenaSnapshot {
        format_version: ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION,
        slots,
        free_list,
    }
}

fn assert_invalid(original: &EntityArenaSnapshot, mutated: &EntityArenaSnapshot, label: &str) {
    assert_ne!(mutated, original, "{label} mutation had no effect");
    assert_eq!(
        EntityArena::from_snapshot(mutated),
        Err(ArenaError::InvalidSnapshot),
        "expected InvalidSnapshot for {label}"
    );
}

fn attach_default_components(snap: &mut WorldSnapshot) -> Result<(), String> {
    // Validate arena snapshot first.
    let arena = EntityArena::from_snapshot(&snap.entities).map_err(|e| e.to_string())?;
    let health = DamageableState::new(
        Fixed::from_int(100),
        Fixed::from_int(100),
        ArmorId::ArmorDefault,
    )
    .map_err(|e| e.to_string())?;
    let mut slots: Vec<Option<EntitySlotComponentsSnapshot>> = vec![None; arena.slot_count()];
    let mut grid = PartitionGrid::new();
    for id in arena.iter_alive() {
        let idx = usize::try_from(id.slot()).map_err(|_| "slot index".to_string())?;
        let Some(slot) = slots.get_mut(idx) else {
            return Err("slot out of range".to_string());
        };
        *slot = Some(EntitySlotComponentsSnapshot {
            transform: TransformSnapshot {
                position_x: 0,
                position_y: 0,
                altitude: 0,
                yaw: 0,
            },
            owner: 0,
            template_index: 0,
            health: health.to_snapshot(),
        });
        grid.insert(id, FixedVec2::ZERO)
            .map_err(|e| e.to_string())?;
    }
    snap.components = EntityColumnsSnapshot {
        format_version: ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots,
    };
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
    Ok(())
}

#[test]
fn p2a_entity_arena_alloc_free_lifo_and_stale_handles() -> Result<(), String> {
    let mut arena = EntityArena::new();
    assert_eq!(arena.slot_count(), 0);
    assert_eq!(arena.live_count(), 0);
    assert!(arena.is_empty());
    assert_eq!(arena.iter_alive().count(), 0);

    let id0 = alloc_ok(&mut arena)?;
    let id1 = alloc_ok(&mut arena)?;
    let id2 = alloc_ok(&mut arena)?;
    assert_eq!(id0, EntityId::new(0, 1));
    assert_eq!(id1, EntityId::new(1, 1));
    assert_eq!(id2, EntityId::new(2, 1));
    assert_eq!(arena.live_count(), 3);
    assert_eq!(arena.slot_count(), 3);
    assert!(!arena.is_empty());
    let expected_alive = [
        EntityId::new(0, 1),
        EntityId::new(1, 1),
        EntityId::new(2, 1),
    ];
    let alive: Vec<EntityId> = arena.iter_alive().collect();
    assert_eq!(alive.as_slice(), expected_alive.as_slice());
    assert!(!arena.is_alive(EntityId::new(0, 2)));
    assert!(!arena.is_alive(EntityId::new(3, 1)));

    assert!(arena.free(id0));
    assert!(!arena.free(id0));
    assert!(!arena.is_alive(id0));
    assert_eq!(arena.live_count(), 2);
    assert_eq!(arena.slot_count(), 3);

    assert!(arena.free(id1));
    let reused1 = alloc_ok(&mut arena)?;
    let reused0 = alloc_ok(&mut arena)?;
    let fresh3 = alloc_ok(&mut arena)?;
    assert_eq!(reused1, EntityId::new(1, 2));
    assert_eq!(reused0, EntityId::new(0, 2));
    assert_eq!(fresh3, EntityId::new(3, 1));
    assert_eq!(arena.slot_count(), 4);
    assert_eq!(arena.live_count(), 4);
    assert!(!arena.is_alive(id1));
    assert!(!arena.is_alive(id0));
    assert!(arena.is_alive(reused1));
    assert!(arena.is_alive(reused0));
    assert!(arena.is_alive(id2));
    assert!(arena.is_alive(fresh3));

    assert!(arena.free(id2));
    let stale_1_2 = reused1;
    assert!(arena.free(stale_1_2));
    let reused1_gen3 = alloc_ok(&mut arena)?;
    let reused2_gen2 = alloc_ok(&mut arena)?;
    assert_eq!(reused1_gen3, EntityId::new(1, 3));
    assert_eq!(reused2_gen2, EntityId::new(2, 2));
    assert!(!arena.is_alive(stale_1_2));
    assert!(!arena.is_alive(id1));
    assert!(arena.is_alive(reused1_gen3));
    assert!(arena.is_alive(reused2_gen2));
    assert_eq!(arena.live_count(), 4);

    let before_rejected_frees = arena.to_snapshot();
    assert!(!arena.free(EntityId::new(9_999, 1)));
    assert!(!arena.free(EntityId::new(0, 0)));
    assert!(!arena.free(id2));
    assert_eq!(arena.to_snapshot(), before_rejected_frees);
    Ok(())
}

#[test]
fn p2a_entity_generation_retires_at_u32_max_without_reuse() -> Result<(), String> {
    let initial_snap = arena_snapshot(vec![slot_snapshot(u32::MAX - 1, true)], Vec::new());
    let mut arena = restore(&initial_snap)?;
    assert_eq!(arena.live_count(), 1);
    assert!(arena.free(EntityId::new(0, u32::MAX - 1)));
    let after_free = arena_snapshot(vec![slot_snapshot(u32::MAX, false)], vec![0]);
    assert_eq!(arena.to_snapshot(), after_free);

    let max_id = alloc_ok(&mut arena)?;
    assert_eq!(max_id, EntityId::new(0, u32::MAX));
    let after_max_alloc = arena_snapshot(vec![slot_snapshot(u32::MAX, true)], Vec::new());
    assert_eq!(arena.to_snapshot(), after_max_alloc);

    assert!(arena.free(max_id));
    let after_max_free = arena_snapshot(vec![slot_snapshot(u32::MAX, false)], Vec::new());
    assert_eq!(arena.to_snapshot(), after_max_free);
    let fresh = alloc_ok(&mut arena)?;
    assert_eq!(fresh, EntityId::new(1, 1));
    assert_eq!(arena.slot_count(), 2);
    assert!(!arena.is_alive(EntityId::new(0, u32::MAX)));
    assert!(!arena.free(EntityId::new(0, u32::MAX)));

    let reuse_snap = arena_snapshot(vec![slot_snapshot(u32::MAX, false)], vec![0]);
    let mut counter = restore(&reuse_snap)?;
    let reused_max = alloc_ok(&mut counter)?;
    assert_eq!(reused_max, EntityId::new(0, u32::MAX));
    assert!(counter.is_alive(reused_max));
    assert_eq!(counter.live_count(), 1);
    assert_eq!(counter.slot_count(), 1);
    Ok(())
}

#[test]
fn p2a_arena_snapshot_roundtrip_preserves_future_allocations() -> Result<(), String> {
    let mut arena_a = EntityArena::new();
    let a0 = alloc_ok(&mut arena_a)?;
    let a1 = alloc_ok(&mut arena_a)?;
    let a2 = alloc_ok(&mut arena_a)?;
    let a3 = alloc_ok(&mut arena_a)?;
    assert_eq!(a0, EntityId::new(0, 1));
    assert_eq!(a1, EntityId::new(1, 1));
    assert_eq!(a2, EntityId::new(2, 1));
    assert_eq!(a3, EntityId::new(3, 1));
    assert!(arena_a.free(a0));
    assert!(arena_a.free(a1));
    let b1 = alloc_ok(&mut arena_a)?;
    let b0 = alloc_ok(&mut arena_a)?;
    assert_eq!(b1, EntityId::new(1, 2));
    assert_eq!(b0, EntityId::new(0, 2));
    assert!(arena_a.free(a2));
    let c2 = alloc_ok(&mut arena_a)?;
    assert_eq!(c2, EntityId::new(2, 2));
    assert!(arena_a.free(c2));
    assert_eq!(arena_a.live_count(), 3);
    assert_eq!(arena_a.slot_count(), 4);

    let snap = arena_a.to_snapshot();
    assert_eq!(snap.slots.len(), arena_a.slot_count());
    let Some(slot2) = snap.slots.get(2) else {
        return Err("missing slot 2 in initial snapshot".to_string());
    };
    assert_eq!(slot2.generation, 3);
    assert!(!slot2.alive);
    assert_eq!(snap.free_list, vec![2]);
    let roundtrip = restore(&snap)?;
    assert_eq!(roundtrip, arena_a);
    let json = serde_json::to_string(&snap).map_err(|e| format!("serialize: {e}"))?;
    let from_json: EntityArenaSnapshot =
        serde_json::from_str(&json).map_err(|e| format!("deserialize: {e}"))?;
    assert_eq!(from_json, snap);
    let mut arena_b = restore(&from_json)?;
    assert_eq!(arena_a, arena_b);

    let mut tracked_live: Vec<EntityId> = arena_a.iter_alive().collect();
    assert_eq!(tracked_live, arena_b.iter_alive().collect::<Vec<_>>());
    let mut stale_ids = vec![a0, a1, a2, c2];
    let mut alloc_attempts = 0_usize;
    let mut stale_free_attempts = 0_usize;
    for step in 0..64_usize {
        match step % 6 {
            0 | 1 => {
                alloc_attempts += 1;
                let ra = arena_a.alloc();
                let rb = arena_b.alloc();
                assert_eq!(ra, rb, "alloc mismatch at step {step}");
                if let Ok(id) = ra {
                    tracked_live.push(id);
                }
            }
            2 | 3 => {
                if !tracked_live.is_empty() {
                    let pick = step % tracked_live.len();
                    let Some(id) = tracked_live.get(pick).copied() else {
                        return Err(format!("tracked live id missing at step {step}"));
                    };
                    let fa = arena_a.free(id);
                    let fb = arena_b.free(id);
                    assert_eq!(fa, fb, "free mismatch at step {step}");
                    if fa {
                        tracked_live.remove(pick);
                        stale_ids.push(id);
                    }
                }
            }
            4 => {
                if !stale_ids.is_empty() {
                    let pick = step % stale_ids.len();
                    if let Some(id) = stale_ids.get(pick).copied() {
                        stale_free_attempts += 1;
                        let fa = arena_a.free(id);
                        let fb = arena_b.free(id);
                        assert_eq!(fa, fb, "stale free mismatch at step {step}");
                        assert!(!fa);
                    }
                }
            }
            _ => {
                stale_free_attempts += 1;
                let missing = EntityId::new(999_999, 1);
                let fa = arena_a.free(missing);
                let fb = arena_b.free(missing);
                assert_eq!(fa, fb, "missing free mismatch at step {step}");
                assert!(!fa);
            }
        }
        assert_eq!(
            arena_a.to_snapshot(),
            arena_b.to_snapshot(),
            "snapshot mismatch at step {step}"
        );
        let mut wa = CanonicalWriter::new();
        arena_a.write_canonical(&mut wa);
        let mut wb = CanonicalWriter::new();
        arena_b.write_canonical(&mut wb);
        assert_eq!(
            wa.as_slice(),
            wb.as_slice(),
            "canonical bytes mismatch at step {step}"
        );
        assert_eq!(
            arena_a.live_count(),
            arena_b.live_count(),
            "live_count mismatch at step {step}"
        );
        assert_eq!(
            arena_a.slot_count(),
            arena_b.slot_count(),
            "slot_count mismatch at step {step}"
        );
        let live_a: Vec<EntityId> = arena_a.iter_alive().collect();
        let live_b: Vec<EntityId> = arena_b.iter_alive().collect();
        assert_eq!(live_a, live_b, "iter_alive mismatch at step {step}");
    }
    assert!(alloc_attempts >= 15);
    assert!(stale_free_attempts >= 15);
    Ok(())
}

#[test]
fn p2a_arena_snapshot_validation_rejects_corruption() -> Result<(), String> {
    let base = arena_snapshot(
        vec![slot_snapshot(1, true), slot_snapshot(2, false)],
        vec![1],
    );
    assert!(restore(&base).is_ok());

    let mut bad_version = base.clone();
    bad_version.format_version += 1;
    assert_invalid(&base, &bad_version, "format_version");

    let mut bad_alive_gen0 = base.clone();
    let Some(slot) = bad_alive_gen0.slots.get_mut(0) else {
        return Err("base snapshot missing slot 0".to_string());
    };
    slot.generation = 0;
    assert_invalid(&base, &bad_alive_gen0, "alive generation 0");

    let mut bad_dead_gen0 = base.clone();
    let Some(slot) = bad_dead_gen0.slots.get_mut(1) else {
        return Err("base snapshot missing slot 1".to_string());
    };
    slot.generation = 0;
    bad_dead_gen0.free_list = Vec::new();
    assert_invalid(&base, &bad_dead_gen0, "dead generation 0");

    let mut out_of_range = base.clone();
    out_of_range.free_list = vec![2];
    assert_invalid(&base, &out_of_range, "free index out of range");

    let mut duplicate = base.clone();
    duplicate.free_list = vec![1, 1];
    assert_invalid(&base, &duplicate, "duplicate free entry");

    let mut free_alive = base.clone();
    free_alive.free_list = vec![0];
    assert_invalid(&base, &free_alive, "free entry alive");

    let mut free_gen1 = base.clone();
    let Some(slot) = free_gen1.slots.get_mut(1) else {
        return Err("base snapshot missing slot 1".to_string());
    };
    slot.generation = 1;
    assert_invalid(&base, &free_gen1, "free entry generation one");

    let mut missing_from_free = base.clone();
    missing_from_free.free_list = Vec::new();
    assert_invalid(&base, &missing_from_free, "dead slot not in free list");

    let over_cap = arena_snapshot(
        vec![slot_snapshot(1, true); MAX_ENTITY_SLOTS + 1],
        Vec::new(),
    );
    assert_invalid(&base, &over_cap, "slots above cap");

    let mut free_empty = base.clone();
    free_empty.slots = Vec::new();
    free_empty.free_list = vec![0];
    assert_invalid(&base, &free_empty, "free entry without slots");

    assert!(restore(&base).is_ok());
    let retired_gen_max = arena_snapshot(vec![slot_snapshot(u32::MAX, false)], Vec::new());
    assert!(restore(&retired_gen_max).is_ok());
    let reusable_gen_max = arena_snapshot(vec![slot_snapshot(u32::MAX, false)], vec![0]);
    assert!(restore(&reusable_gen_max).is_ok());
    let alive_gen_max = arena_snapshot(vec![slot_snapshot(u32::MAX, true)], Vec::new());
    assert!(restore(&alive_gen_max).is_ok());
    let empty = arena_snapshot(Vec::new(), Vec::new());
    assert_eq!(restore(&empty), Ok(EntityArena::new()));

    let mut full_arena = EntityArena::new();
    for _ in 0..MAX_ENTITY_SLOTS {
        let _id = alloc_ok(&mut full_arena)?;
    }
    assert_eq!(full_arena.slot_count(), MAX_ENTITY_SLOTS);
    assert_eq!(full_arena.live_count(), MAX_ENTITY_SLOTS);
    let full_snap = full_arena.to_snapshot();
    let restored_full = restore(&full_snap)?;
    assert_eq!(restored_full, full_arena);

    let retired_slots = vec![slot_snapshot(u32::MAX, false); MAX_ENTITY_SLOTS];
    let all_retired = arena_snapshot(retired_slots, Vec::new());
    let restored_retired = restore(&all_retired)?;
    assert_eq!(restored_retired.slot_count(), MAX_ENTITY_SLOTS);
    assert_eq!(restored_retired.live_count(), 0);
    assert!(restored_retired.is_empty());

    let versioned_json = format!(
        "{{\"format_version\":{},\"slots\":[],\"free_list\":[],\"unknown_future\":1}}",
        ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION + 1
    );
    let parsed: EntityArenaSnapshot = serde_json::from_str(&versioned_json)
        .map_err(|e| format!("versioned DTO must ignore unknown fields: {e}"))?;
    let expected_version = ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION + 1;
    assert_eq!(parsed.format_version, expected_version);
    assert_eq!(
        EntityArena::from_snapshot(&parsed),
        Err(ArenaError::InvalidSnapshot)
    );
    Ok(())
}

#[test]
fn p2a_world_hash_and_snapshot_cover_entity_arena() -> Result<(), String> {
    let world = World::new(7, 4, 1_000);
    assert_eq!(world.alive_entity_count(), 0);
    assert_eq!(world.live_entities().count(), 0);
    assert_eq!(SNAPSHOT_FORMAT_VERSION, 12);
    let base = world.to_snapshot();
    assert_eq!(base.format_version, SNAPSHOT_FORMAT_VERSION);
    assert_eq!(base.entities, EntityArena::new().to_snapshot());
    assert_eq!(
        base.entities.format_version,
        ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION
    );
    assert!(base.entities.slots.is_empty());
    assert!(base.entities.free_list.is_empty());

    let mut arena = EntityArena::new();
    let id0 = alloc_ok(&mut arena)?;
    let id1 = alloc_ok(&mut arena)?;
    let id2 = alloc_ok(&mut arena)?;
    let id3 = alloc_ok(&mut arena)?;
    let id4 = alloc_ok(&mut arena)?;
    assert_eq!(id0, EntityId::new(0, 1));
    assert_eq!(id3, EntityId::new(3, 1));
    assert_eq!(id4, EntityId::new(4, 1));
    assert!(arena.free(id0));
    assert!(arena.free(id1));
    assert!(arena.free(id2));
    assert_eq!(arena.live_count(), 2);
    assert_eq!(arena.slot_count(), 5);

    let mut populated_snap = base.clone();
    populated_snap.entities = arena.to_snapshot();
    attach_default_components(&mut populated_snap)?;
    let empty_hash = world.hash_state();
    let populated = World::from_snapshot(&populated_snap)
        .map_err(|e| format!("populated snapshot rejected: {e}"))?;
    assert_eq!(populated.alive_entity_count(), arena.live_count());
    let populated_live: Vec<EntityId> = populated.live_entities().collect();
    let arena_live: Vec<EntityId> = arena.iter_alive().collect();
    assert_eq!(populated_live, arena_live);
    let checks = [
        (EntityId::new(0, 1), false),
        (EntityId::new(0, 2), false),
        (EntityId::new(2, 1), false),
        (EntityId::new(3, 1), true),
        (EntityId::new(4, 1), true),
        (EntityId::new(5, 1), false),
    ];
    for (id, expected) in checks {
        assert_eq!(populated.entity_is_alive(id), expected);
        assert_eq!(populated.entity_is_alive(id), arena.is_alive(id));
    }
    assert_eq!(populated.to_snapshot().entities, arena.to_snapshot());
    let populated_hash = populated.hash_state();
    assert_ne!(populated_hash, empty_hash);

    let mut toggle_alive = populated_snap.clone();
    let Some(slot) = toggle_alive.entities.slots.get_mut(2) else {
        return Err("populated snapshot missing slot 2".to_string());
    };
    slot.alive = true;
    toggle_alive.entities.free_list = vec![0, 1];
    assert_ne!(toggle_alive, populated_snap);
    attach_default_components(&mut toggle_alive)?;
    let world_toggle = World::from_snapshot(&toggle_alive)
        .map_err(|e| format!("toggle alive snapshot rejected: {e}"))?;
    assert_ne!(world_toggle.hash_state(), populated_hash);

    let mut different_generation = populated_snap.clone();
    let Some(slot) = different_generation.entities.slots.get_mut(3) else {
        return Err("populated snapshot missing slot 3".to_string());
    };
    slot.generation = 2;
    assert_ne!(different_generation, populated_snap);
    attach_default_components(&mut different_generation)?;
    let world_gen = World::from_snapshot(&different_generation)
        .map_err(|e| format!("generation snapshot rejected: {e}"))?;
    assert_ne!(world_gen.hash_state(), populated_hash);

    let mut extra_slot = populated_snap.clone();
    extra_slot.entities.slots.push(slot_snapshot(1, true));
    assert_ne!(extra_slot, populated_snap);
    attach_default_components(&mut extra_slot)?;
    let world_extra = World::from_snapshot(&extra_slot)
        .map_err(|e| format!("extra slot snapshot rejected: {e}"))?;
    assert_ne!(world_extra.hash_state(), populated_hash);

    let mut order_a = populated_snap.clone();
    order_a.entities.slots = vec![slot_snapshot(2, false), slot_snapshot(2, false)];
    order_a.entities.free_list = vec![0, 1];
    let mut order_b = order_a.clone();
    order_b.entities.free_list = vec![1, 0];
    assert_ne!(order_a, order_b);
    attach_default_components(&mut order_a)?;
    attach_default_components(&mut order_b)?;
    let world_order_a =
        World::from_snapshot(&order_a).map_err(|e| format!("free-list order A rejected: {e}"))?;
    let world_order_b =
        World::from_snapshot(&order_b).map_err(|e| format!("free-list order B rejected: {e}"))?;
    assert_ne!(world_order_a.hash_state(), world_order_b.hash_state());

    let mut old_version = populated_snap.clone();
    old_version.format_version = 1;
    assert_ne!(old_version, populated_snap);
    let old_rejected: Result<World, SnapshotError> = World::from_snapshot(&old_version);
    assert!(old_rejected.is_err());

    let mut bad_entities = populated_snap.clone();
    bad_entities.entities.free_list = vec![0, 0];
    assert_ne!(bad_entities, populated_snap);
    let bad_rejected: Result<World, SnapshotError> = World::from_snapshot(&bad_entities);
    assert!(bad_rejected.is_err());
    Ok(())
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
fn p2a_world_snapshot_continuation_matches_uninterrupted_ticks() -> Result<(), String> {
    let mut base = World::new(123, 4, 500).to_snapshot();
    let mut arena = EntityArena::new();
    let id0 = alloc_ok(&mut arena)?;
    let id1 = alloc_ok(&mut arena)?;
    let id2 = alloc_ok(&mut arena)?;
    let id3 = alloc_ok(&mut arena)?;
    assert_eq!(id0, EntityId::new(0, 1));
    assert_eq!(id1, EntityId::new(1, 1));
    assert_eq!(id2, EntityId::new(2, 1));
    assert_eq!(id3, EntityId::new(3, 1));
    assert!(arena.free(id0));
    assert!(arena.free(id2));
    assert_eq!(arena.live_count(), 2);
    assert_eq!(arena.slot_count(), 4);
    base.entities = arena.to_snapshot();
    attach_default_components(&mut base)?;

    let json = serde_json::to_string(&base).map_err(|e| format!("serialize: {e}"))?;
    let parsed: WorldSnapshot =
        serde_json::from_str(&json).map_err(|e| format!("deserialize: {e}"))?;
    assert_eq!(parsed, base);
    let mut world_a = World::from_snapshot(&base).map_err(|e| format!("world A: {e}"))?;
    let mut world_b = World::from_snapshot(&parsed).map_err(|e| format!("world B: {e}"))?;
    assert_eq!(world_a.hash_state(), world_b.hash_state());
    assert_eq!(world_a.to_snapshot(), world_b.to_snapshot());
    let arena_before = world_a.to_snapshot().entities;

    for step in 0..300_u64 {
        for cmd in continuation_commands_for_tick(step) {
            assert!(world_a.enqueue_command(cmd.clone()));
            assert!(world_b.enqueue_command(cmd));
        }
        world_a.step_tick();
        world_b.step_tick();
        assert_eq!(
            world_a.hash_state(),
            world_b.hash_state(),
            "post-load divergence at step {step}"
        );
        assert_eq!(
            world_a.to_snapshot().entities,
            arena_before,
            "arena mutated at step {step}"
        );
        assert_eq!(world_b.to_snapshot().entities, arena_before);
    }
    assert_eq!(world_a.tick(), 300);
    assert_eq!(world_b.tick(), 300);

    let mut wrap_snap = base.clone();
    wrap_snap.tick = u64::MAX;
    assert_ne!(wrap_snap, base);
    let mut wrap_a = World::from_snapshot(&wrap_snap).map_err(|e| format!("wrap A: {e}"))?;
    let mut wrap_b = World::from_snapshot(&wrap_snap).map_err(|e| format!("wrap B: {e}"))?;
    assert_eq!(wrap_a.tick(), u64::MAX);
    assert_eq!(wrap_b.tick(), u64::MAX);
    assert_eq!(wrap_a.hash_state(), wrap_b.hash_state());
    wrap_a.step_tick();
    wrap_b.step_tick();
    assert_eq!(wrap_a.tick(), 0);
    assert_eq!(wrap_b.tick(), 0);
    assert_eq!(wrap_a.hash_state(), wrap_b.hash_state());
    assert_eq!(wrap_a.to_snapshot(), wrap_b.to_snapshot());

    let mut bad_arena_version = base.clone();
    bad_arena_version.entities.format_version += 1;
    assert_ne!(bad_arena_version, base);
    let rejected: Result<World, SnapshotError> = World::from_snapshot(&bad_arena_version);
    assert!(rejected.is_err());
    Ok(())
}

#[test]
fn p2a_clock_constants_phases_and_ms_conversion() -> Result<(), String> {
    assert_eq!(LOGIC_TICKS_PER_SECOND, 30);
    assert_eq!(TICK_DURATION_RAW, 2_185);
    assert_eq!(TICK_DURATION.to_raw(), 2_185);
    assert_eq!(Fixed::from_ratio(1, 30).map(Fixed::to_raw), Some(2_185));

    let expected_names = [
        "command_drain",
        "strategic_ai",
        "player_timers",
        "production",
        "unit_ai",
        "movement",
        "partition_contacts",
        "combat",
        "death_cleanup",
        "xp_ranks",
        "shroud",
        "victory_bookkeeping",
    ];
    assert_eq!(SimPhase::ALL.len(), 12);
    assert_eq!(expected_names.len(), SimPhase::ALL.len());
    assert_eq!(SimPhase::CommandDrain.number(), 1);
    assert_eq!(SimPhase::VictoryBookkeeping.number(), 12);
    for (idx, phase) in SimPhase::ALL.iter().enumerate() {
        assert_eq!(usize::from(phase.number()), idx + 1);
        assert_eq!(phase.as_str(), expected_names[idx]);
        assert!(!phase.as_str().is_empty());
        if idx > 0 {
            let prev = SimPhase::ALL[idx - 1];
            assert!(prev < *phase);
            assert!(prev.number() < phase.number());
        }
    }
    let mut sorted_phases = SimPhase::ALL;
    sorted_phases.sort();
    assert_eq!(sorted_phases, SimPhase::ALL);
    let mut sorted_names = expected_names;
    sorted_names.sort();
    let mut unique_names = sorted_names.to_vec();
    unique_names.dedup();
    assert_eq!(unique_names.len(), expected_names.len());

    let cases = [
        (0_u64, 0_u64),
        (1, 1),
        (33, 1),
        (34, 2),
        (1_000, 30),
        (1_500, 45),
        (2_001, 61),
        (2_999, 90),
        (3_000, 90),
        (3_001, 91),
        (1_000_000, 30_000),
    ];
    for (ms, expected) in cases {
        assert_eq!(ms_to_ticks_ceil(ms), expected, "ms={ms}");
    }
    const EXPECTED_MAX_TICKS: u64 = 553_402_322_211_286_549;
    assert_eq!(ms_to_ticks_ceil(u64::MAX), EXPECTED_MAX_TICKS);
    let samples = [
        0_u64,
        1,
        33,
        34,
        100,
        1_000,
        2_000,
        3_000,
        1_000_000,
        2_000_000,
        5_000_000,
        u64::MAX,
    ];
    let mut prev = 0_u64;
    let mut distinct: Vec<u64> = Vec::new();
    for ms in samples {
        let ticks = ms_to_ticks_ceil(ms);
        assert!(ticks >= prev, "not monotonic at ms={ms}");
        if !distinct.contains(&ticks) {
            distinct.push(ticks);
        }
        prev = ticks;
    }
    assert!(distinct.len() >= 5);
    Ok(())
}
