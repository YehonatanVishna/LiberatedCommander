// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for INC-P2-K unit AI brains, World snapshots, and phase-5 wiring.

use lc_math::{Angle, CanonicalWriter, Fixed, FixedVec2, LogicRng, xxhash64};
use lc_sim::{
    ArmorId, BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION, BrainColumns, BrainColumnsSnapshot,
    BrainConfig, BrainConfigSnapshot, BrainEntityIdSnapshot, BrainOrder, BrainOrderSnapshot,
    BrainSlotSnapshot, BrainState, DamageInput, DamageType, DamageableState,
    ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION, ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION, EntityArena,
    EntityArenaSnapshot, EntityColumns, EntityColumnsSnapshot, EntityId, EntitySlotSnapshot,
    EntityTransform, LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION, LifecycleColumns,
    LifecycleColumnsSnapshot, MAX_ENTITY_SLOTS, MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
    MotionColumns, MotionColumnsSnapshot, PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, PartitionGrid,
    PhysicsColumns, PhysicsColumnsSnapshot, ProjectileStore, SNAPSHOT_FORMAT_VERSION, ShroudGrid,
    SimPoint3, TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION, TurretColumns, TurretColumnsSnapshot,
    TurretConfig, TurretMode, TurretState, TurretTarget, UnitKindClass,
    VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION, VisionColumns, VisionColumnsSnapshot,
    WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION, WeaponColumns, WeaponColumnsSnapshot, WeaponKind,
    WeaponSetState, WeaponSlotIndex, World, WorldSnapshot, default_armor_table,
    default_damage_rules,
};

fn pt(x: i32, y: i32, z: i32) -> SimPoint3 {
    SimPoint3::new(
        FixedVec2::new(Fixed::from_raw(x), Fixed::from_raw(y)),
        Fixed::from_raw(z),
    )
}

fn spawn_entity(
    arena: &mut EntityArena,
    components: &mut EntityColumns,
    partition: &mut PartitionGrid,
    pos: SimPoint3,
    yaw: u16,
    meta: (u32, u16),
) -> Result<EntityId, String> {
    let (owner, template) = meta;
    let hp = DamageableState::new(
        Fixed::from_int(100),
        Fixed::from_int(100),
        ArmorId::ArmorDefault,
    )
    .map_err(|e| e.to_string())?;
    let id = components
        .spawn(
            arena,
            EntityTransform::new(pos.xy, pos.z, Angle::from_raw(yaw)),
            owner,
            template,
            hp,
        )
        .map_err(|e| e.to_string())?;
    partition.insert(id, pos.xy).map_err(|e| e.to_string())?;
    Ok(id)
}

fn kill_in_columns(
    arena: &EntityArena,
    components: &mut EntityColumns,
    id: EntityId,
    tick: u64,
) -> Result<(), String> {
    let lethal = DamageInput {
        damage_type: DamageType::ArmorPiercing,
        base_damage: Fixed::from_int(500),
        target_kind: UnitKindClass::Other,
        target_under_construction: false,
        veterancy_level: 0,
        target_has_hazmat: false,
        target_has_composite: false,
        attacker_has_type_bonus: false,
        cohesion_squad_active: false,
        cohesion_iron_active: false,
    };
    let _ = components
        .apply_damage(
            arena,
            id,
            &lethal,
            &default_armor_table(),
            &default_damage_rules(),
            tick,
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn build_engagement_world_snapshot(tick: u64) -> Result<(WorldSnapshot, [EntityId; 3]), String> {
    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let shooter = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        pt(0, 0, 0),
        0,
        (0, 1),
    )?;
    let enemy = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        pt(0, 6_553_600, 0), // 100 world units along +Y (within 220 vision range)
        0,
        (1, 2),
    )?;
    let dead_owner = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        pt(0, 500, 0),
        0,
        (0, 3),
    )?;
    kill_in_columns(&arena, &mut components, dead_owner, tick)?;

    let mut weapons = WeaponColumns::new();
    weapons
        .attach(
            &arena,
            shooter,
            WeaponSetState::primary(WeaponKind::WepCoalitionRifle),
        )
        .map_err(|e| e.to_string())?;

    let mut turrets = TurretColumns::new();
    let t_cfg = TurretConfig {
        recenter_delay_ticks: 2,
        ..TurretConfig::default()
    };
    turrets
        .attach(
            &arena,
            shooter,
            TurretState::new(t_cfg).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    let mut t_dead = TurretState::new(t_cfg).map_err(|e| e.to_string())?;
    t_dead
        .set_target(TurretTarget::Position(pt(5_000, 0, 0)))
        .map_err(|e| e.to_string())?;
    turrets
        .attach(&arena, dead_owner, t_dead)
        .map_err(|e| e.to_string())?;

    let mut brains = BrainColumns::new();
    brains
        .attach(
            &arena,
            shooter,
            BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    brains
        .attach(
            &arena,
            dead_owner,
            BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let mut snap = World::new(42, 2, 100).to_snapshot();
    snap.tick = tick;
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
    Ok((snap, [shooter, enemy, dead_owner]))
}

#[test]
fn world_brains_snapshot_hash_and_exact_manual_canonical_bytes() -> Result<(), String> {
    let base = World::new(42, 2, 100);
    let base_snap = base.to_snapshot();
    assert_eq!(SNAPSHOT_FORMAT_VERSION, 12);
    assert_eq!(base_snap.format_version, 12);
    assert_eq!(
        base_snap.brains.format_version,
        BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION
    );
    assert!(base.brains().is_empty());
    assert_eq!(base.entity_brain(EntityId::new(0, 1)), None);

    // 1. Empty world canonical bytes: 146 bytes.
    let rng_state = LogicRng::from_seed(42).state();
    let mut expected_empty = Vec::new();
    expected_empty.extend_from_slice(&[0_u8; 8]); // empty arena
    expected_empty.extend_from_slice(&[0_u8; 4]); // empty components
    expected_empty.extend_from_slice(&[0_u8; 4]); // empty motions
    expected_empty.extend_from_slice(&[0_u8; 4]); // empty physics
    expected_empty.extend_from_slice(&[0_u8; 4]); // empty weapons
    expected_empty.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]); // empty projectiles
    expected_empty.extend_from_slice(&[0_u8; 4]); // empty turrets
    expected_empty.extend_from_slice(&[0_u8; 4]); // empty brains
    expected_empty.extend_from_slice(&[0_u8; 4]); // empty lifecycles
    expected_empty.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]); // empty debris
    expected_empty.extend_from_slice(&[0_u8; 4]); // empty death_events
    expected_empty.extend_from_slice(&[0_u8; 4]); // empty vision
    expected_empty.extend_from_slice(&[0_u8; 12]); // empty shroud dims
    expected_empty.extend_from_slice(&[30, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]); // shroud persist + next_id
    expected_empty.extend_from_slice(&[0_u8; 20]); // empty shroud vecs
    expected_empty.extend_from_slice(&[0_u8; 4]); // empty partition
    expected_empty.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0]); // empty path_grid
    expected_empty.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0]); // empty pathfinder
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
        base.hash_state(),
        xxhash64(0x4C43_2026_0001_0001, &expected_empty)
    );

    // 2. Two-entity world (player_count = 2) with distinct cells (0,0) and (1,0),
    //    slot 0 Guard + Some(id1) (34B), slot 1 absent (1B): 359 bytes.
    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let id0 = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        pt(100, 200, 300),
        1_234,
        (0, 7),
    )?;
    let id1_old = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        pt(0, 0, 0),
        0,
        (1, 9),
    )?;
    assert!(components.despawn(&mut arena, id1_old));
    assert!(partition.remove(id1_old));
    let id1 = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        pt(2_621_440, 500, 600),
        5_678,
        (1, 9),
    )?;
    assert_eq!(id1, EntityId::new(1, 2));
    let cfg = BrainConfig {
        vision_range: Fixed::from_raw(14_417_921),
        guard_range: Fixed::from_raw(12_000_000),
        auto_acquire: true,
        can_move: false,
        weapon_slot: WeaponSlotIndex::Secondary,
    };
    let b0 = BrainState::from_parts(
        cfg,
        BrainOrder::Guard(FixedVec2::new(
            Fixed::from_raw(50_000),
            Fixed::from_raw(-60_000),
        )),
        Some(id1),
    )
    .map_err(|e| e.to_string())?;
    let mut brains = BrainColumns::new();
    brains.attach(&arena, id0, b0).map_err(|e| e.to_string())?;

    let mut snap = World::new(42, 2, 100).to_snapshot();
    snap.entities = arena.to_snapshot();
    snap.components = components.to_snapshot();
    snap.motions = MotionColumns::new().to_snapshot(&arena);
    snap.physics = PhysicsColumns::new().to_snapshot(&arena);
    snap.weapons = WeaponColumns::new().to_snapshot(&arena);
    snap.projectiles = ProjectileStore::new().to_snapshot();
    snap.turrets = TurretColumns::new().to_snapshot(&arena);
    snap.brains = brains.to_snapshot(&arena);
    snap.lifecycles = LifecycleColumns::new().to_snapshot(&arena);
    snap.vision = VisionColumns::new().to_snapshot(&arena);
    snap.shroud = ShroudGrid::empty().to_snapshot();
    snap.partition = partition.to_snapshot();
    let world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;

    let mut expected = Vec::new();
    // Arena (18B): slot 0 alive gen 1, slot 1 alive gen 2, empty free list.
    expected.extend_from_slice(&2_u32.to_le_bytes());
    expected.extend_from_slice(&1_u32.to_le_bytes());
    expected.push(1);
    expected.extend_from_slice(&2_u32.to_le_bytes());
    expected.push(1);
    expected.extend_from_slice(&0_u32.to_le_bytes());
    // Components (124B).
    expected.extend_from_slice(&2_u32.to_le_bytes());
    expected.push(1);
    expected.extend_from_slice(&100_i32.to_le_bytes());
    expected.extend_from_slice(&200_i32.to_le_bytes());
    expected.extend_from_slice(&300_i32.to_le_bytes());
    expected.extend_from_slice(&1_234_u16.to_le_bytes());
    expected.extend_from_slice(&0_u32.to_le_bytes());
    expected.extend_from_slice(&7_u16.to_le_bytes());
    expected.extend_from_slice(&[0, 0, 100, 0, 0, 0, 100, 0, 0, 0, 100, 0, 0, 0, 0]);
    expected.extend_from_slice(&[0_u8; 24]);
    expected.push(1);
    expected.extend_from_slice(&2_621_440_i32.to_le_bytes());
    expected.extend_from_slice(&500_i32.to_le_bytes());
    expected.extend_from_slice(&600_i32.to_le_bytes());
    expected.extend_from_slice(&5_678_u16.to_le_bytes());
    expected.extend_from_slice(&1_u32.to_le_bytes());
    expected.extend_from_slice(&9_u16.to_le_bytes());
    expected.extend_from_slice(&[0, 0, 100, 0, 0, 0, 100, 0, 0, 0, 100, 0, 0, 0, 0]);
    expected.extend_from_slice(&[0_u8; 24]);
    // Motions, physics, weapons (6B each).
    expected.extend_from_slice(&[2, 0, 0, 0, 0, 0]);
    expected.extend_from_slice(&[2, 0, 0, 0, 0, 0]);
    expected.extend_from_slice(&[2, 0, 0, 0, 0, 0]);
    // Projectiles (12B).
    expected.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // Turrets (6B).
    expected.extend_from_slice(&[2, 0, 0, 0, 0, 0]);
    // Brains (39B): len 2 + 34B slot 0 + 1B slot 1.
    expected.extend_from_slice(&2_u32.to_le_bytes());
    expected.push(1); // present
    expected.extend_from_slice(&1_u32.to_le_bytes()); // owner_generation
    expected.extend_from_slice(&14_417_921_i32.to_le_bytes()); // vision_range
    expected.extend_from_slice(&12_000_000_i32.to_le_bytes()); // guard_range
    expected.push(1); // auto_acquire
    expected.push(0); // can_move
    expected.push(1_u8); // weapon_slot 1
    expected.push(4_u8); // order tag 4
    expected.extend_from_slice(&50_000_i32.to_le_bytes());
    expected.extend_from_slice(&(-60_000_i32).to_le_bytes());
    expected.push(1); // acquired_target Some
    expected.extend_from_slice(&1_u32.to_le_bytes()); // slot 1
    expected.extend_from_slice(&2_u32.to_le_bytes()); // gen 2
    expected.push(0); // slot 1 absent
    // Lifecycles (6B): len 2 + 2 absent.
    expected.extend_from_slice(&[2, 0, 0, 0, 0, 0]);
    // Debris (12B): next_id 1, len 0.
    expected.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // Death events (4B): len 0.
    expected.extend_from_slice(&[0_u8; 4]);
    // Vision (6B): len 2 + 2 absent.
    expected.extend_from_slice(&[2, 0, 0, 0, 0, 0]);
    // Shroud (44B): empty.
    expected.extend_from_slice(&[0_u8; 12]);
    expected.extend_from_slice(&[30, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
    expected.extend_from_slice(&[0_u8; 20]);
    // Partition (44B): (0,0) -> [0:1], (1,0) -> [1:2].
    expected.extend_from_slice(&2_u32.to_le_bytes());
    expected.extend_from_slice(&0_i32.to_le_bytes());
    expected.extend_from_slice(&0_i32.to_le_bytes());
    expected.extend_from_slice(&1_u32.to_le_bytes());
    expected.extend_from_slice(&0_u32.to_le_bytes());
    expected.extend_from_slice(&1_u32.to_le_bytes());
    expected.extend_from_slice(&1_i32.to_le_bytes());
    expected.extend_from_slice(&0_i32.to_le_bytes());
    expected.extend_from_slice(&1_u32.to_le_bytes());
    expected.extend_from_slice(&1_u32.to_le_bytes());
    expected.extend_from_slice(&2_u32.to_le_bytes());
    // Empty path_grid (9B), pathfinder (9B), scalars (80B).
    expected.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0]);
    expected.extend_from_slice(&[0_u8; 8]);
    expected.extend_from_slice(&42_u64.to_le_bytes());
    for word in rng_state {
        expected.extend_from_slice(&word.to_le_bytes());
    }
    expected.extend_from_slice(&[2, 0, 0, 0, 100, 0, 0, 0, 100, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    expected.extend_from_slice(&[0_u8; 8]);
    expected.extend_from_slice(&[0_u8; 8]);
    assert_eq!(expected.len(), 431);
    assert_eq!(
        world.hash_state(),
        xxhash64(0x4C43_2026_0001_0001, &expected)
    );

    // Hash sensitivity across every BrainState / BrainConfig / BrainOrder field.
    let base_hash = world.hash_state();
    let mutations: [fn(&mut BrainSlotSnapshot); 11] = [
        |s| s.config.vision_range_raw = 14_417_922,
        |s| s.config.guard_range_raw = 12_000_001,
        |s| {
            s.config.auto_acquire = false;
            s.acquired_target = None;
        },
        |s| s.config.can_move = true,
        |s| s.config.weapon_slot = WeaponSlotIndex::Tertiary.code(),
        |s| s.order = BrainOrderSnapshot::Idle,
        |s| {
            s.order = BrainOrderSnapshot::Guard {
                x: 50_001,
                y: -60_000,
            }
        },
        |s| {
            s.order = BrainOrderSnapshot::Guard {
                x: 50_000,
                y: -60_001,
            }
        },
        |s| {
            s.config.can_move = true;
            s.order = BrainOrderSnapshot::AttackMove {
                x: 50_000,
                y: -60_000,
            }
        },
        |s| {
            s.order = BrainOrderSnapshot::AttackTarget {
                slot: 1,
                generation: 2,
            };
            s.acquired_target = None;
        },
        |s| {
            s.acquired_target = Some(BrainEntityIdSnapshot {
                slot: 1,
                generation: 3,
            })
        },
    ];
    for mutate in mutations {
        let mut s_mut = snap.clone();
        if let Some(Some(slot)) = s_mut.brains.slots.get_mut(0) {
            mutate(slot);
        }
        assert_ne!(
            World::from_snapshot(&s_mut)
                .map_err(|e| e.to_string())?
                .hash_state(),
            base_hash
        );
    }

    // Isolated Idle + None hash sensitivity: auto_acquire vs can_move are not transposed.
    let mut idle_arena = EntityArena::new();
    let idle_id = idle_arena.alloc().map_err(|e| e.to_string())?;
    let mut brains_auto_only = BrainColumns::new();
    brains_auto_only
        .attach(
            &idle_arena,
            idle_id,
            BrainState::new(BrainConfig {
                auto_acquire: true,
                can_move: false,
                ..BrainConfig::default()
            })
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    let mut brains_move_only = BrainColumns::new();
    brains_move_only
        .attach(
            &idle_arena,
            idle_id,
            BrainState::new(BrainConfig {
                auto_acquire: false,
                can_move: true,
                ..BrainConfig::default()
            })
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    let mut w_auto = CanonicalWriter::new();
    brains_auto_only.write_canonical(&idle_arena, &mut w_auto);
    let mut w_move = CanonicalWriter::new();
    brains_move_only.write_canonical(&idle_arena, &mut w_move);
    assert_ne!(w_auto.as_slice(), w_move.as_slice());

    // Standalone exact canonical-bytes check for BrainOrder::AttackTarget(EntityId::new(1, 2)):
    // slot=1 LE precedes generation=2 LE.
    let mut atk_cols = BrainColumns::new();
    atk_cols
        .attach(
            &idle_arena,
            idle_id,
            BrainState::from_parts(
                BrainConfig::default(),
                BrainOrder::AttackTarget(EntityId::new(1, 2)),
                None,
            )
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    let mut w_atk = CanonicalWriter::new();
    atk_cols.write_canonical(&idle_arena, &mut w_atk);
    let atk_bytes = w_atk.as_slice();
    assert_eq!(atk_bytes.len(), 4 + 26);
    assert_eq!(
        atk_bytes.get(20..29),
        Some([3_u8, 1, 0, 0, 0, 2, 0, 0, 0].as_slice())
    );
    Ok(())
}

#[test]
fn world_brains_snapshot_validation_matrix() -> Result<(), String> {
    let (valid, _ids) = build_engagement_world_snapshot(0)?;
    assert!(World::from_snapshot(&valid).is_ok());

    let mut bad_world_ver = valid.clone();
    bad_world_ver.format_version = 9;
    let err = World::from_snapshot(&bad_world_ver)
        .err()
        .ok_or_else(|| "expected version error".to_string())?;
    assert!(err.to_string().contains("format_version"));

    let assert_brain_err = |snap: &WorldSnapshot, label: &str| -> Result<(), String> {
        let err = World::from_snapshot(snap)
            .err()
            .ok_or_else(|| format!("expected brain error for {label}"))?;
        assert!(
            err.to_string().contains("brain columns"),
            "{label}: unexpected error {err}"
        );
        Ok(())
    };

    let mut bad_ver = valid.clone();
    bad_ver.brains.format_version = 2;
    assert_brain_err(&bad_ver, "brain format_version")?;

    let mut bad_len = valid.clone();
    bad_len.brains.slots.pop();
    assert_brain_err(&bad_len, "brain len")?;

    let mut bad_wep = valid.clone();
    if let Some(Some(s)) = bad_wep.brains.slots.get_mut(0) {
        s.config.weapon_slot = 3;
    }
    assert_brain_err(&bad_wep, "weapon_slot")?;

    let mut bad_cfg = valid.clone();
    if let Some(Some(s)) = bad_cfg.brains.slots.get_mut(0) {
        s.config.vision_range_raw = -1;
    }
    assert_brain_err(&bad_cfg, "vision_range")?;

    let mut bad_order = valid.clone();
    if let Some(Some(s)) = bad_order.brains.slots.get_mut(0) {
        s.config.can_move = false;
        s.order = BrainOrderSnapshot::MoveTo { x: 1, y: 2 };
    }
    assert_brain_err(&bad_order, "immobile MoveTo")?;

    let mut bad_self = valid.clone();
    if let Some(Some(s)) = bad_self.brains.slots.get_mut(0) {
        s.acquired_target = Some(BrainEntityIdSnapshot {
            slot: 0,
            generation: 1,
        });
    }
    assert_brain_err(&bad_self, "self-target")?;

    let oob_slot = u32::try_from(MAX_ENTITY_SLOTS).unwrap_or(u32::MAX);
    let mut bad_oob = valid.clone();
    if let Some(Some(s)) = bad_oob.brains.slots.get_mut(0) {
        s.order = BrainOrderSnapshot::AttackTarget {
            slot: oob_slot,
            generation: 1,
        };
    }
    assert_brain_err(&bad_oob, "oob target")?;

    // Isolated reusable dead free-list owner (gen 2, alive false, free_list [0]).
    let mut free_snap = World::new(42, 2, 100).to_snapshot();
    free_snap.entities = EntityArenaSnapshot {
        format_version: ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION,
        slots: vec![EntitySlotSnapshot {
            generation: 2,
            alive: false,
        }],
        free_list: vec![0],
    };
    free_snap.components = EntityColumnsSnapshot {
        format_version: ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    free_snap.motions = MotionColumnsSnapshot {
        format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    free_snap.physics = PhysicsColumnsSnapshot {
        format_version: PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    free_snap.weapons = WeaponColumnsSnapshot {
        format_version: WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    free_snap.projectiles = ProjectileStore::new().to_snapshot();
    free_snap.turrets = TurretColumnsSnapshot {
        format_version: TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    free_snap.partition = PartitionGrid::new().to_snapshot();
    free_snap.lifecycles = LifecycleColumnsSnapshot {
        format_version: LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    free_snap.vision = VisionColumnsSnapshot {
        format_version: VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    free_snap.shroud = ShroudGrid::empty().to_snapshot();
    free_snap.brains = BrainColumnsSnapshot {
        format_version: BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![Some(BrainSlotSnapshot {
            owner_generation: 1,
            config: BrainConfigSnapshot {
                vision_range_raw: 14_417_920,
                guard_range_raw: 14_417_920,
                auto_acquire: true,
                can_move: true,
                weapon_slot: 0,
            },
            order: BrainOrderSnapshot::Idle,
            acquired_target: None,
        })],
    };
    assert!(World::from_snapshot(&free_snap).is_ok());
    if let Some(Some(s)) = free_snap.brains.slots.get_mut(0) {
        s.owner_generation = 2;
    }
    assert_brain_err(&free_snap, "reusable free-list owner")?;

    // Root accepts unknown JSON field; nested brain DTO rejects unknown field.
    let mut root_json: serde_json::Value =
        serde_json::to_value(&valid).map_err(|e| e.to_string())?;
    if let Some(obj) = root_json.as_object_mut() {
        obj.insert("future_field".to_string(), serde_json::Value::Bool(true));
    }
    let parsed_root: WorldSnapshot =
        serde_json::from_value(root_json).map_err(|e| e.to_string())?;
    assert!(World::from_snapshot(&parsed_root).is_ok());

    let mut nested_json: serde_json::Value =
        serde_json::to_value(&valid).map_err(|e| e.to_string())?;
    if let Some(obj) = nested_json
        .get_mut("brains")
        .and_then(|b| b.get_mut("slots"))
        .and_then(|s| s.get_mut(0))
        .and_then(serde_json::Value::as_object_mut)
    {
        obj.insert("unknown_field".to_string(), serde_json::Value::Null);
    }
    assert!(serde_json::from_value::<WorldSnapshot>(nested_json).is_err());
    Ok(())
}

#[test]
fn world_step_tick_phase5_brain_acquires_syncs_turret_and_clears_on_death() -> Result<(), String> {
    let (snap, [shooter, enemy, dead_owner]) = build_engagement_world_snapshot(0)?;
    let mut world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    let dead_brain_before = world.entity_brain(dead_owner).cloned();
    let dead_turret_before = world.entity_turret(dead_owner).cloned();

    // Tick 1: brain acquires enemy, syncs turret target, and turret advances toward yaw 16384 same tick.
    world.step_tick();
    assert_eq!(
        world
            .entity_brain(shooter)
            .and_then(BrainState::acquired_target),
        Some(enemy)
    );
    let t1 = world
        .entity_turret(shooter)
        .ok_or_else(|| "missing shooter turret".to_string())?;
    assert_eq!(t1.target(), Some(TurretTarget::Entity(enemy)));
    assert_eq!((t1.yaw().to_raw(), t1.is_aligned()), (1_092, false));

    // Tick 15: aligned at 16380 (within tolerance 365 of 16384).
    world.step_ticks(14);
    let t15 = world
        .entity_turret(shooter)
        .ok_or_else(|| "missing shooter turret".to_string())?;
    assert_eq!((t15.yaw().to_raw(), t15.is_aligned()), (16_380, true));

    // Steady target on ticks 16 and 17 preserves aligned == true.
    world.step_ticks(2);
    let t17 = world
        .entity_turret(shooter)
        .ok_or_else(|| "missing shooter turret".to_string())?;
    assert_eq!((t17.yaw().to_raw(), t17.is_aligned()), (16_384, true));
    assert_eq!(world.entity_brain(dead_owner).cloned(), dead_brain_before);
    assert_eq!(world.entity_turret(dead_owner).cloned(), dead_turret_before);

    // Kill enemy; next tick clears brain target, clears turret to Holding(2), then turret ticks Holding(1).
    let mut killed_snap = world.to_snapshot();
    let arena = EntityArena::from_snapshot(&killed_snap.entities).map_err(|e| e.to_string())?;
    let mut comps =
        EntityColumns::from_snapshot(&arena, &killed_snap.components).map_err(|e| e.to_string())?;
    kill_in_columns(&arena, &mut comps, enemy, killed_snap.tick)?;
    killed_snap.entities = arena.to_snapshot();
    killed_snap.components = comps.to_snapshot();
    let mut world = World::from_snapshot(&killed_snap).map_err(|e| e.to_string())?;

    world.step_tick();
    assert_eq!(
        world
            .entity_brain(shooter)
            .and_then(BrainState::acquired_target),
        None
    );
    let th1 = world
        .entity_turret(shooter)
        .ok_or_else(|| "missing turret".to_string())?;
    assert_eq!(
        (th1.mode(), th1.hold_ticks(), th1.target(), th1.is_aligned()),
        (TurretMode::Holding, 1, None, false)
    );

    world.step_tick();
    let tr = world
        .entity_turret(shooter)
        .ok_or_else(|| "missing turret".to_string())?;
    assert_eq!((tr.mode(), tr.hold_ticks()), (TurretMode::Recentering, 0));

    // Recentering at 546/tick from 16384: 31 ticks reaches 0 / Idle.
    world.step_ticks(30);
    let tr30 = world
        .entity_turret(shooter)
        .ok_or_else(|| "missing turret".to_string())?;
    assert_eq!(
        (tr30.mode(), tr30.yaw().to_raw()),
        (TurretMode::Recentering, 4)
    );
    world.step_tick();
    let ti = world
        .entity_turret(shooter)
        .ok_or_else(|| "missing turret".to_string())?;
    assert_eq!((ti.mode(), ti.yaw().to_raw()), (TurretMode::Idle, 0));
    assert_eq!(world.entity_brain(dead_owner).cloned(), dead_brain_before);
    assert_eq!(world.entity_turret(dead_owner).cloned(), dead_turret_before);
    Ok(())
}

#[test]
fn world_mid_brain_snapshot_continuation_parity_and_u64_max_tick() -> Result<(), String> {
    let (snap, [shooter, enemy, _dead]) = build_engagement_world_snapshot(0)?;
    let mut continuous = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    continuous.step_ticks(5);

    let json = serde_json::to_vec(&continuous.to_snapshot()).map_err(|e| e.to_string())?;
    let loaded_snap: WorldSnapshot = serde_json::from_slice(&json).map_err(|e| e.to_string())?;
    let mut resumed = World::from_snapshot(&loaded_snap).map_err(|e| e.to_string())?;
    assert_eq!(continuous.hash_state(), resumed.hash_state());
    for step in 0..25_u32 {
        continuous.step_tick();
        resumed.step_tick();
        assert_eq!(
            continuous.hash_state(),
            resumed.hash_state(),
            "divergence at step {step}"
        );
    }
    assert_eq!(
        continuous
            .entity_brain(shooter)
            .and_then(BrainState::acquired_target),
        Some(enemy)
    );
    assert_eq!(
        continuous
            .entity_turret(shooter)
            .map(TurretState::is_aligned),
        Some(true)
    );

    let (wrap_snap, [wrap_shooter, wrap_enemy, _d]) =
        build_engagement_world_snapshot(u64::MAX - 1)?;
    let mut wrap_world = World::from_snapshot(&wrap_snap).map_err(|e| e.to_string())?;
    wrap_world.step_tick();
    assert_eq!(wrap_world.tick(), u64::MAX);
    wrap_world.step_tick();
    assert_eq!(wrap_world.tick(), 0);
    wrap_world.step_tick();
    assert_eq!(wrap_world.tick(), 1);
    assert_eq!(
        wrap_world
            .entity_brain(wrap_shooter)
            .and_then(BrainState::acquired_target),
        Some(wrap_enemy)
    );
    assert_eq!(
        wrap_world
            .entity_turret(wrap_shooter)
            .map(|t| (t.yaw().to_raw(), t.is_aligned())),
        Some((3_276, false))
    );
    Ok(())
}
