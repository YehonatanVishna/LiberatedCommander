// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for INC-P2-J turret tracking, World snapshots, and phase-5 wiring.

use lc_math::{Angle, Fixed, FixedVec2, LogicRng, xxhash64};
use lc_sim::{
    ArmorId, BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION, BrainColumns, BrainColumnsSnapshot,
    DamageInput, DamageType, DamageableState, ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION,
    ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION, EntityArena, EntityArenaSnapshot, EntityColumns,
    EntityColumnsSnapshot, EntityId, EntitySlotSnapshot, EntityTransform,
    LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION, LifecycleColumns, LifecycleColumnsSnapshot,
    MAX_ENTITY_SLOTS, MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION, MotionColumns, MotionColumnsSnapshot,
    PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, PartitionGrid, PhysicsColumns, PhysicsColumnsSnapshot,
    ProjectileStore, SNAPSHOT_FORMAT_VERSION, ShroudGrid, SimPoint3,
    TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION, TURRET_DEFAULT_PITCH_RATE_RAW,
    TURRET_DEFAULT_RECENTER_TICKS, TURRET_DEFAULT_TURN_RATE_RAW, TURRET_MAX_PITCH_LIMIT_RAW,
    TurretColumns, TurretColumnsSnapshot, TurretConfig, TurretConfigSnapshot, TurretMode,
    TurretSlotSnapshot, TurretState, TurretTarget, TurretTargetSnapshot, UnitKindClass,
    VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION, VisionColumns, VisionColumnsSnapshot,
    WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION, WeaponColumns, WeaponColumnsSnapshot, World,
    WorldSnapshot, default_armor_table, default_damage_rules,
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
    owner: u32,
    template: u16,
    hp_int: i32,
) -> Result<EntityId, String> {
    let hp = DamageableState::new(
        Fixed::from_int(hp_int),
        Fixed::from_int(hp_int),
        ArmorId::ArmorDefault,
    )
    .map_err(|e| e.to_string())?;
    let id = components
        .spawn(
            arena,
            EntityTransform::new(pos.xy, pos.z, Angle::ZERO),
            owner,
            template,
            hp,
        )
        .map_err(|e| e.to_string())?;
    partition.insert(id, pos.xy).map_err(|e| e.to_string())?;
    Ok(id)
}

fn build_aiming_world_snapshot(tick: u64) -> Result<(WorldSnapshot, [EntityId; 3]), String> {
    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let shooter = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        pt(0, 0, 0),
        0,
        1,
        100,
    )?;
    let target = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        pt(1_000, 1_000, 1_000),
        1,
        2,
        100,
    )?;
    let dead_owner = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        pt(0, 500, 0),
        0,
        3,
        100,
    )?;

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
            &arena,
            dead_owner,
            &lethal,
            &default_armor_table(),
            &default_damage_rules(),
            tick,
        )
        .map_err(|e| e.to_string())?;

    let mut turrets = TurretColumns::new();
    let cfg = TurretConfig {
        recenter_delay_ticks: 2,
        ..TurretConfig::default()
    };
    let mut t_shooter = TurretState::new(cfg).map_err(|e| e.to_string())?;
    t_shooter
        .set_target(TurretTarget::Entity(target))
        .map_err(|e| e.to_string())?;
    let mut t_dead = TurretState::new(cfg).map_err(|e| e.to_string())?;
    t_dead
        .set_target(TurretTarget::Position(pt(5_000, 0, 0)))
        .map_err(|e| e.to_string())?;
    turrets
        .attach(&arena, shooter, t_shooter)
        .map_err(|e| e.to_string())?;
    turrets
        .attach(&arena, dead_owner, t_dead)
        .map_err(|e| e.to_string())?;

    let mut snap = World::new(42, 2, 100).to_snapshot();
    snap.tick = tick;
    snap.entities = arena.to_snapshot();
    snap.components = components.to_snapshot();
    snap.motions = MotionColumns::new().to_snapshot(&arena);
    snap.physics = PhysicsColumns::new().to_snapshot(&arena);
    snap.weapons = WeaponColumns::new().to_snapshot(&arena);
    snap.projectiles = ProjectileStore::new().to_snapshot();
    snap.turrets = turrets.to_snapshot(&arena);
    snap.brains = BrainColumns::new().to_snapshot(&arena);
    snap.lifecycles = LifecycleColumns::new().to_snapshot(&arena);
    snap.vision = VisionColumns::new().to_snapshot(&arena);
    snap.shroud = ShroudGrid::empty().to_snapshot();
    snap.partition = partition.to_snapshot();
    Ok((snap, [shooter, target, dead_owner]))
}

#[test]
fn world_turrets_snapshot_hash_and_exact_manual_canonical_bytes() -> Result<(), String> {
    let base = World::new(42, 2, 100);
    let base_snap = base.to_snapshot();
    assert_eq!(SNAPSHOT_FORMAT_VERSION, 12);
    assert_eq!(base_snap.format_version, 12);
    assert_eq!(
        base_snap.turrets.format_version,
        TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION
    );
    assert!(base.turrets().is_empty());
    assert_eq!(base.entity_turret(EntityId::new(0, 1)), None);

    // 1. Empty world canonical bytes: 142 bytes.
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

    // 2. One entity + turret aiming at Position(1000, 1000, 0): 277 bytes.
    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let id0 = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        pt(0, 0, 0),
        0,
        7,
        100,
    )?;
    let mut turrets = TurretColumns::new();
    let mut t0 = TurretState::new(TurretConfig::default()).map_err(|e| e.to_string())?;
    t0.set_target(TurretTarget::Position(pt(1_000, 1_000, 0)))
        .map_err(|e| e.to_string())?;
    turrets.attach(&arena, id0, t0).map_err(|e| e.to_string())?;

    let mut snap = World::new(42, 2, 100).to_snapshot();
    snap.entities = arena.to_snapshot();
    snap.components = components.to_snapshot();
    snap.motions = MotionColumns::new().to_snapshot(&arena);
    snap.physics = PhysicsColumns::new().to_snapshot(&arena);
    snap.weapons = WeaponColumns::new().to_snapshot(&arena);
    snap.projectiles = ProjectileStore::new().to_snapshot();
    snap.turrets = turrets.to_snapshot(&arena);
    snap.brains = BrainColumns::new().to_snapshot(&arena);
    snap.lifecycles = LifecycleColumns::new().to_snapshot(&arena);
    snap.vision = VisionColumns::new().to_snapshot(&arena);
    snap.shroud = ShroudGrid::empty().to_snapshot();
    snap.partition = partition.to_snapshot();
    let world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;

    let mut expected = Vec::new();
    expected.extend_from_slice(&[1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0]); // arena
    expected.extend_from_slice(&[1, 0, 0, 0, 1]); // components present
    expected.extend_from_slice(&[0_u8; 14]); // x, y, z, yaw
    expected.extend_from_slice(&[0, 0, 0, 0]); // owner 0
    expected.extend_from_slice(&[7, 0]); // template 7
    expected.extend_from_slice(&[0, 0, 100, 0]); // current_hp
    expected.extend_from_slice(&[0, 0, 100, 0]); // prev_hp
    expected.extend_from_slice(&[0, 0, 100, 0]); // max_hp
    expected.extend_from_slice(&[0, 0, 0]); // armor, state, eff_dead
    expected.extend_from_slice(&[0_u8; 24]); // tick, cb, death
    expected.extend_from_slice(&[1, 0, 0, 0, 0]); // motions absent
    expected.extend_from_slice(&[1, 0, 0, 0, 0]); // physics absent
    expected.extend_from_slice(&[1, 0, 0, 0, 0]); // weapons absent
    expected.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]); // empty projectiles
    // Turrets: len 1 + present (47B Position record).
    expected.extend_from_slice(&1_u32.to_le_bytes());
    expected.push(1); // presence
    expected.extend_from_slice(&1_u32.to_le_bytes()); // owner_generation
    expected.extend_from_slice(&TURRET_DEFAULT_TURN_RATE_RAW.to_le_bytes());
    expected.extend_from_slice(&TURRET_DEFAULT_PITCH_RATE_RAW.to_le_bytes());
    expected.push(1); // allows_pitch
    expected.extend_from_slice(&0_u16.to_le_bytes()); // natural_yaw
    expected.extend_from_slice(&0_i16.to_le_bytes()); // natural_pitch_raw
    expected.extend_from_slice(&0_i16.to_le_bytes()); // min_pitch_raw
    expected.extend_from_slice(&TURRET_MAX_PITCH_LIMIT_RAW.to_le_bytes()); // max_pitch_raw
    expected.extend_from_slice(&TURRET_DEFAULT_RECENTER_TICKS.to_le_bytes());
    expected.extend_from_slice(&365_u16.to_le_bytes()); // align_tolerance_raw
    expected.extend_from_slice(&0_u16.to_le_bytes()); // yaw
    expected.extend_from_slice(&0_i16.to_le_bytes()); // pitch_raw
    expected.push(TurretMode::Aiming.code()); // mode
    expected.extend_from_slice(&0_u32.to_le_bytes()); // hold_ticks
    expected.push(0); // aligned
    expected.push(2); // target tag Position
    expected.extend_from_slice(&1_000_i32.to_le_bytes());
    expected.extend_from_slice(&1_000_i32.to_le_bytes());
    expected.extend_from_slice(&0_i32.to_le_bytes());
    // Brains: len 1 + absent.
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    // Lifecycles: len 1 + absent.
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    // Debris: empty (next_id 1, len 0).
    expected.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // Death events: empty.
    expected.extend_from_slice(&[0_u8; 4]);
    // Vision: 1 slot absent.
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    // Shroud: empty (44B).
    expected.extend_from_slice(&[0_u8; 12]);
    expected.extend_from_slice(&[30, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
    expected.extend_from_slice(&[0_u8; 20]);
    // Partition + empty path_grid/pathfinder + scalars.
    expected.extend_from_slice(&[
        1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0,
    ]);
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
    assert_eq!(expected.len(), 352);
    assert_eq!(
        world.hash_state(),
        xxhash64(0x4C43_2026_0001_0001, &expected)
    );

    // Hash sensitivity across yaw, pitch, aligned, target, config, mode, hold_ticks.
    let base_hash = world.hash_state();
    let mut s_yaw = snap.clone();
    if let Some(Some(s)) = s_yaw.turrets.slots.get_mut(0) {
        s.yaw = 1;
    }
    assert_ne!(
        World::from_snapshot(&s_yaw)
            .map_err(|e| e.to_string())?
            .hash_state(),
        base_hash
    );

    let mut s_pitch = snap.clone();
    if let Some(Some(s)) = s_pitch.turrets.slots.get_mut(0) {
        s.pitch_raw = 5;
    }
    assert_ne!(
        World::from_snapshot(&s_pitch)
            .map_err(|e| e.to_string())?
            .hash_state(),
        base_hash
    );

    let mut s_aligned = snap.clone();
    if let Some(Some(s)) = s_aligned.turrets.slots.get_mut(0) {
        s.aligned = true;
    }
    assert_ne!(
        World::from_snapshot(&s_aligned)
            .map_err(|e| e.to_string())?
            .hash_state(),
        base_hash
    );

    let mut s_target = snap.clone();
    if let Some(Some(s)) = s_target.turrets.slots.get_mut(0) {
        s.target = Some(TurretTargetSnapshot::Position {
            x: 1_001,
            y: 1_000,
            z: 0,
        });
    }
    assert_ne!(
        World::from_snapshot(&s_target)
            .map_err(|e| e.to_string())?
            .hash_state(),
        base_hash
    );

    let mut s_cfg = snap.clone();
    if let Some(Some(s)) = s_cfg.turrets.slots.get_mut(0) {
        s.config.turn_rate_raw = 1_093;
    }
    assert_ne!(
        World::from_snapshot(&s_cfg)
            .map_err(|e| e.to_string())?
            .hash_state(),
        base_hash
    );

    let mut s_hold = snap.clone();
    if let Some(Some(s)) = s_hold.turrets.slots.get_mut(0) {
        s.yaw = 100;
        s.mode = TurretMode::Holding.code();
        s.target = None;
        s.hold_ticks = 10;
    }
    let hold_hash = World::from_snapshot(&s_hold)
        .map_err(|e| e.to_string())?
        .hash_state();
    assert_ne!(hold_hash, base_hash);

    let mut s_hold2 = s_hold.clone();
    if let Some(Some(s)) = s_hold2.turrets.slots.get_mut(0) {
        s.hold_ticks = 9;
    }
    assert_ne!(
        World::from_snapshot(&s_hold2)
            .map_err(|e| e.to_string())?
            .hash_state(),
        hold_hash
    );

    let mut s_rec = s_hold.clone();
    if let Some(Some(s)) = s_rec.turrets.slots.get_mut(0) {
        s.mode = TurretMode::Recentering.code();
        s.hold_ticks = 0;
    }
    assert_ne!(
        World::from_snapshot(&s_rec)
            .map_err(|e| e.to_string())?
            .hash_state(),
        hold_hash
    );

    // Remaining TurretTarget::Position fields (y, z) and Entity target (slot, generation).
    let mut s_ty = snap.clone();
    if let Some(Some(s)) = s_ty.turrets.slots.get_mut(0) {
        s.target = Some(TurretTargetSnapshot::Position {
            x: 1_000,
            y: 1_001,
            z: 0,
        });
    }
    assert_ne!(
        World::from_snapshot(&s_ty)
            .map_err(|e| e.to_string())?
            .hash_state(),
        base_hash
    );
    let mut s_tz = snap.clone();
    if let Some(Some(s)) = s_tz.turrets.slots.get_mut(0) {
        s.target = Some(TurretTargetSnapshot::Position {
            x: 1_000,
            y: 1_000,
            z: 1,
        });
    }
    assert_ne!(
        World::from_snapshot(&s_tz)
            .map_err(|e| e.to_string())?
            .hash_state(),
        base_hash
    );
    let mut s_ent1 = snap.clone();
    if let Some(Some(s)) = s_ent1.turrets.slots.get_mut(0) {
        s.target = Some(TurretTargetSnapshot::Entity {
            slot: 1,
            generation: 1,
        });
    }
    let ent1_hash = World::from_snapshot(&s_ent1)
        .map_err(|e| e.to_string())?
        .hash_state();
    assert_ne!(ent1_hash, base_hash);
    let mut s_ent_slot = s_ent1.clone();
    if let Some(Some(s)) = s_ent_slot.turrets.slots.get_mut(0) {
        s.target = Some(TurretTargetSnapshot::Entity {
            slot: 2,
            generation: 1,
        });
    }
    assert_ne!(
        World::from_snapshot(&s_ent_slot)
            .map_err(|e| e.to_string())?
            .hash_state(),
        ent1_hash
    );
    let mut s_ent_gen = s_ent1.clone();
    if let Some(Some(s)) = s_ent_gen.turrets.slots.get_mut(0) {
        s.target = Some(TurretTargetSnapshot::Entity {
            slot: 1,
            generation: 2,
        });
    }
    assert_ne!(
        World::from_snapshot(&s_ent_gen)
            .map_err(|e| e.to_string())?
            .hash_state(),
        ent1_hash
    );

    // Remaining 8 TurretConfig fields.
    let cfg_mutations: [fn(&mut TurretConfigSnapshot); 8] = [
        |c| c.pitch_rate_raw = 547,
        |c| c.allows_pitch = false,
        |c| c.natural_yaw = 1,
        |c| c.natural_pitch_raw = 1,
        |c| c.min_pitch_raw = -1,
        |c| c.max_pitch_raw = 16_383,
        |c| c.recenter_delay_ticks = 61,
        |c| c.align_tolerance_raw = 366,
    ];
    for mutate in cfg_mutations {
        let mut s_mut = snap.clone();
        if let Some(Some(s)) = s_mut.turrets.slots.get_mut(0) {
            mutate(&mut s.config);
        }
        assert_ne!(
            World::from_snapshot(&s_mut)
                .map_err(|e| e.to_string())?
                .hash_state(),
            base_hash
        );
    }

    // owner_generation sensitivity on a reused gen-2 slot.
    let mut gen_arena = EntityArena::new();
    let old_id = gen_arena.alloc().map_err(|e| e.to_string())?;
    assert!(gen_arena.free(old_id));
    let mut gen_snap = World::new(42, 2, 100).to_snapshot();
    gen_snap.entities = gen_arena.to_snapshot();
    gen_snap.components = EntityColumnsSnapshot {
        format_version: ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    gen_snap.motions = MotionColumnsSnapshot {
        format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    gen_snap.physics = PhysicsColumnsSnapshot {
        format_version: PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    gen_snap.weapons = WeaponColumnsSnapshot {
        format_version: WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    gen_snap.projectiles = ProjectileStore::new().to_snapshot();
    gen_snap.partition = PartitionGrid::new().to_snapshot();
    gen_snap.brains = BrainColumnsSnapshot {
        format_version: BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    gen_snap.lifecycles = LifecycleColumnsSnapshot {
        format_version: LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    gen_snap.vision = VisionColumnsSnapshot {
        format_version: VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    gen_snap.shroud = ShroudGrid::empty().to_snapshot();
    gen_snap.turrets = TurretColumnsSnapshot {
        format_version: TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![Some(TurretSlotSnapshot {
            owner_generation: 1,
            config: TurretConfigSnapshot {
                turn_rate_raw: TURRET_DEFAULT_TURN_RATE_RAW,
                pitch_rate_raw: TURRET_DEFAULT_PITCH_RATE_RAW,
                allows_pitch: true,
                natural_yaw: 0,
                natural_pitch_raw: 0,
                min_pitch_raw: 0,
                max_pitch_raw: TURRET_MAX_PITCH_LIMIT_RAW,
                recenter_delay_ticks: TURRET_DEFAULT_RECENTER_TICKS,
                align_tolerance_raw: 365,
            },
            yaw: 0,
            pitch_raw: 0,
            mode: TurretMode::Idle.code(),
            target: None,
            hold_ticks: 0,
            aligned: false,
        })],
    };
    let stale_hash = World::from_snapshot(&gen_snap)
        .map_err(|e| e.to_string())?
        .hash_state();
    // Make slot 0 alive at gen 2 so owner_generation 1 (stale) vs 2 (live) both validate.
    let live_id = gen_arena.alloc().map_err(|e| e.to_string())?;
    let mut gen_comps = EntityColumns::new();
    let hp = DamageableState::new(
        Fixed::from_int(100),
        Fixed::from_int(100),
        ArmorId::ArmorDefault,
    )
    .map_err(|e| e.to_string())?;
    let mut gen_arena2 = EntityArena::new();
    let first = gen_comps
        .spawn(
            &mut gen_arena2,
            EntityTransform::new(FixedVec2::ZERO, Fixed::ZERO, Angle::ZERO),
            0,
            1,
            hp.clone(),
        )
        .map_err(|e| e.to_string())?;
    assert!(gen_comps.despawn(&mut gen_arena2, first));
    let second = gen_comps
        .spawn(
            &mut gen_arena2,
            EntityTransform::new(FixedVec2::ZERO, Fixed::ZERO, Angle::ZERO),
            0,
            1,
            hp,
        )
        .map_err(|e| e.to_string())?;
    assert_eq!(second, live_id);
    let mut gen_grid = PartitionGrid::new();
    gen_grid
        .insert(second, FixedVec2::ZERO)
        .map_err(|e| e.to_string())?;
    gen_snap.entities = gen_arena2.to_snapshot();
    gen_snap.components = gen_comps.to_snapshot();
    gen_snap.partition = gen_grid.to_snapshot();
    let h_gen1 = World::from_snapshot(&gen_snap)
        .map_err(|e| e.to_string())?
        .hash_state();
    assert_ne!(h_gen1, stale_hash);
    if let Some(Some(s)) = gen_snap.turrets.slots.get_mut(0) {
        s.owner_generation = 2;
    }
    let h_gen2 = World::from_snapshot(&gen_snap)
        .map_err(|e| e.to_string())?
        .hash_state();
    assert_ne!(h_gen2, h_gen1);
    Ok(())
}

#[test]
fn world_turrets_snapshot_validation_matrix() -> Result<(), String> {
    let (valid, _ids) = build_aiming_world_snapshot(0)?;
    assert!(World::from_snapshot(&valid).is_ok());

    let mut bad_world_ver = valid.clone();
    bad_world_ver.format_version = 8;
    let err = World::from_snapshot(&bad_world_ver)
        .err()
        .ok_or_else(|| "expected version error".to_string())?;
    assert!(err.to_string().contains("format_version"));

    let assert_turret_err = |snap: &WorldSnapshot, label: &str| -> Result<(), String> {
        let err = World::from_snapshot(snap)
            .err()
            .ok_or_else(|| format!("expected turret error for {label}"))?;
        assert!(
            err.to_string().contains("turret columns"),
            "{label}: unexpected error {err}"
        );
        Ok(())
    };

    let mut bad_turret_ver = valid.clone();
    bad_turret_ver.turrets.format_version = 2;
    assert_turret_err(&bad_turret_ver, "turret format_version")?;

    let mut bad_len = valid.clone();
    bad_len.turrets.slots.pop();
    assert_turret_err(&bad_len, "turret len")?;

    let mut bad_cfg = valid.clone();
    if let Some(Some(s)) = bad_cfg.turrets.slots.get_mut(0) {
        s.config.turn_rate_raw = 0;
    }
    assert_turret_err(&bad_cfg, "turret config")?;

    let mut bad_mode = valid.clone();
    if let Some(Some(s)) = bad_mode.turrets.slots.get_mut(0) {
        s.mode = 4;
    }
    assert_turret_err(&bad_mode, "turret mode")?;

    let mut bad_pitch = valid.clone();
    if let Some(Some(s)) = bad_pitch.turrets.slots.get_mut(0) {
        s.pitch_raw = -10;
    }
    assert_turret_err(&bad_pitch, "turret pitch")?;

    let mut bad_self = valid.clone();
    if let Some(Some(s)) = bad_self.turrets.slots.get_mut(0) {
        s.target = Some(TurretTargetSnapshot::Entity {
            slot: 0,
            generation: 1,
        });
    }
    assert_turret_err(&bad_self, "turret self-target")?;

    let oob_slot = u32::try_from(MAX_ENTITY_SLOTS).unwrap_or(u32::MAX);
    let mut bad_oob = valid.clone();
    if let Some(Some(s)) = bad_oob.turrets.slots.get_mut(0) {
        s.target = Some(TurretTargetSnapshot::Entity {
            slot: oob_slot,
            generation: 1,
        });
    }
    assert_turret_err(&bad_oob, "turret oob target")?;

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
    free_snap.partition = PartitionGrid::new().to_snapshot();
    free_snap.brains = BrainColumnsSnapshot {
        format_version: BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    free_snap.lifecycles = LifecycleColumnsSnapshot {
        format_version: LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    free_snap.vision = VisionColumnsSnapshot {
        format_version: VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    free_snap.shroud = ShroudGrid::empty().to_snapshot();
    free_snap.turrets = TurretColumnsSnapshot {
        format_version: TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![Some(TurretSlotSnapshot {
            owner_generation: 1,
            config: TurretConfigSnapshot {
                turn_rate_raw: TURRET_DEFAULT_TURN_RATE_RAW,
                pitch_rate_raw: TURRET_DEFAULT_PITCH_RATE_RAW,
                allows_pitch: true,
                natural_yaw: 0,
                natural_pitch_raw: 0,
                min_pitch_raw: 0,
                max_pitch_raw: TURRET_MAX_PITCH_LIMIT_RAW,
                recenter_delay_ticks: TURRET_DEFAULT_RECENTER_TICKS,
                align_tolerance_raw: 365,
            },
            yaw: 0,
            pitch_raw: 0,
            mode: TurretMode::Idle.code(),
            target: None,
            hold_ticks: 0,
            aligned: false,
        })],
    };
    // Counter-case: strictly stale gen 1 on dead gen-2 slot succeeds.
    assert!(World::from_snapshot(&free_snap).is_ok());
    // Equal-generation gen 2 on reusable free-list dead slot fails in turret columns.
    if let Some(Some(s)) = free_snap.turrets.slots.get_mut(0) {
        s.owner_generation = 2;
    }
    assert_turret_err(&free_snap, "reusable free-list owner")?;

    // Root WorldSnapshot accepts unknown JSON fields; nested turret DTO rejects them.
    let mut root_json: serde_json::Value =
        serde_json::to_value(&valid).map_err(|e| e.to_string())?;
    if let Some(obj) = root_json.as_object_mut() {
        obj.insert("future_field".to_string(), serde_json::Value::Bool(true));
    }
    let parsed_root: WorldSnapshot =
        serde_json::from_value(root_json).map_err(|e| e.to_string())?;
    assert!(World::from_snapshot(&parsed_root).is_ok());

    let mut json: serde_json::Value = serde_json::to_value(&valid).map_err(|e| e.to_string())?;
    if let Some(obj) = json
        .get_mut("turrets")
        .and_then(|t| t.get_mut("slots"))
        .and_then(|s| s.get_mut(0))
        .and_then(serde_json::Value::as_object_mut)
    {
        obj.insert("unknown_field".to_string(), serde_json::Value::Null);
    }
    assert!(serde_json::from_value::<WorldSnapshot>(json).is_err());
    Ok(())
}

#[test]
fn world_step_tick_phase5_turret_aiming_alignment_dead_target_hold_recenter_and_dead_owner_freeze()
-> Result<(), String> {
    let (snap, [shooter, target, dead_owner]) = build_aiming_world_snapshot(0)?;
    let mut world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    let dead_snapshot_before = world.entity_turret(dead_owner).cloned();

    world.step_tick();
    let t1 = world
        .entity_turret(shooter)
        .ok_or_else(|| "missing shooter turret".to_string())?;
    assert_eq!(
        (t1.yaw().to_raw(), t1.pitch_raw(), t1.is_aligned()),
        (1_092, 546, false)
    );

    world.step_ticks(7);
    let t8 = world
        .entity_turret(shooter)
        .ok_or_else(|| "missing shooter turret".to_string())?;
    assert_eq!(
        (t8.yaw().to_raw(), t8.pitch_raw(), t8.is_aligned()),
        (8_194, 4_368, false)
    );

    world.step_ticks(4);
    let t12 = world
        .entity_turret(shooter)
        .ok_or_else(|| "missing shooter turret".to_string())?;
    assert_eq!(
        (t12.yaw().to_raw(), t12.pitch_raw(), t12.is_aligned()),
        (8_194, 6_420, true)
    );
    assert_eq!(
        world.entity_turret(dead_owner).cloned(),
        dead_snapshot_before
    );

    // Kill target via snapshot edit simulating phase-8 lethal damage, then continue.
    let mut killed_snap = world.to_snapshot();
    let arena = EntityArena::from_snapshot(&killed_snap.entities).map_err(|e| e.to_string())?;
    let mut comps =
        EntityColumns::from_snapshot(&arena, &killed_snap.components).map_err(|e| e.to_string())?;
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
    let _ = comps
        .apply_damage(
            &arena,
            target,
            &lethal,
            &default_armor_table(),
            &default_damage_rules(),
            killed_snap.tick,
        )
        .map_err(|e| e.to_string())?;
    killed_snap.entities = arena.to_snapshot();
    killed_snap.components = comps.to_snapshot();
    let mut world = World::from_snapshot(&killed_snap).map_err(|e| e.to_string())?;

    // Tick 1 post-kill: Aiming sees dead target -> Holding(2).
    world.step_tick();
    let th = world
        .entity_turret(shooter)
        .ok_or_else(|| "missing turret".to_string())?;
    assert_eq!(
        (th.mode(), th.hold_ticks(), th.target(), th.is_aligned()),
        (TurretMode::Holding, 2, None, false)
    );

    world.step_tick();
    let th1 = world
        .entity_turret(shooter)
        .ok_or_else(|| "missing turret".to_string())?;
    assert_eq!((th1.mode(), th1.hold_ticks()), (TurretMode::Holding, 1));

    world.step_tick();
    let tr = world
        .entity_turret(shooter)
        .ok_or_else(|| "missing turret".to_string())?;
    assert_eq!((tr.mode(), tr.hold_ticks()), (TurretMode::Recentering, 0));

    // Recentering at half rates (546 yaw/tick, 273 pitch/tick): ceil(6420/273) = 24 ticks.
    world.step_ticks(24);
    let ti = world
        .entity_turret(shooter)
        .ok_or_else(|| "missing turret".to_string())?;
    assert_eq!(
        (ti.mode(), ti.yaw().to_raw(), ti.pitch_raw()),
        (TurretMode::Idle, 0, 0)
    );
    assert_eq!(
        world.entity_turret(dead_owner).cloned(),
        dead_snapshot_before
    );

    // Zero-delay off-natural turret enters Recentering directly; already-natural turret enters Idle.
    let (mut z_snap, [z_shooter, _z_target, _z_dead]) = build_aiming_world_snapshot(0)?;
    if let Some(Some(s)) = z_snap.turrets.slots.get_mut(0) {
        s.config.recenter_delay_ticks = 0;
        s.yaw = 500;
        s.target = Some(TurretTargetSnapshot::Entity {
            slot: 1,
            generation: 99, // stale/non-existent target
        });
    }
    let mut z_world = World::from_snapshot(&z_snap).map_err(|e| e.to_string())?;
    z_world.step_tick();
    let zt = z_world
        .entity_turret(z_shooter)
        .ok_or_else(|| "missing zero-delay turret".to_string())?;
    assert_eq!(
        (zt.mode(), zt.hold_ticks(), zt.target()),
        (TurretMode::Recentering, 0, None)
    );

    let (mut n_snap, [n_shooter, _n_target, _n_dead]) = build_aiming_world_snapshot(0)?;
    if let Some(Some(s)) = n_snap.turrets.slots.get_mut(0) {
        s.yaw = 0;
        s.pitch_raw = 0;
        s.target = Some(TurretTargetSnapshot::Entity {
            slot: 1,
            generation: 99, // stale/non-existent target
        });
    }
    let mut n_world = World::from_snapshot(&n_snap).map_err(|e| e.to_string())?;
    n_world.step_tick();
    let nt = n_world
        .entity_turret(n_shooter)
        .ok_or_else(|| "missing natural turret".to_string())?;
    assert_eq!(
        (nt.mode(), nt.hold_ticks(), nt.target()),
        (TurretMode::Idle, 0, None)
    );
    Ok(())
}

#[test]
fn world_mid_turret_cycle_snapshot_continuation_parity_and_u64_max_tick() -> Result<(), String> {
    let (snap, [shooter, target, _dead_owner]) = build_aiming_world_snapshot(0)?;
    let mut continuous = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    continuous.step_ticks(5);

    // Snapshot mid-Aiming and step through alignment (tick 12).
    let aim_json = serde_json::to_vec(&continuous.to_snapshot()).map_err(|e| e.to_string())?;
    let aim_snap: WorldSnapshot = serde_json::from_slice(&aim_json).map_err(|e| e.to_string())?;
    let mut resumed = World::from_snapshot(&aim_snap).map_err(|e| e.to_string())?;
    assert_eq!(continuous.hash_state(), resumed.hash_state());
    for t in 0..8_u32 {
        continuous.step_tick();
        resumed.step_tick();
        assert_eq!(
            continuous.hash_state(),
            resumed.hash_state(),
            "mid-Aiming divergence at step {t}"
        );
    }
    assert_eq!(
        continuous
            .entity_turret(shooter)
            .map(TurretState::is_aligned),
        Some(true)
    );

    // Kill target on both worlds, step into Holding(2), snapshot mid-Holding.
    let kill_target = |w: &World| -> Result<World, String> {
        let mut s = w.to_snapshot();
        let arena = EntityArena::from_snapshot(&s.entities).map_err(|e| e.to_string())?;
        let mut comps =
            EntityColumns::from_snapshot(&arena, &s.components).map_err(|e| e.to_string())?;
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
        let _ = comps
            .apply_damage(
                &arena,
                target,
                &lethal,
                &default_armor_table(),
                &default_damage_rules(),
                s.tick,
            )
            .map_err(|e| e.to_string())?;
        s.entities = arena.to_snapshot();
        s.components = comps.to_snapshot();
        World::from_snapshot(&s).map_err(|e| e.to_string())
    };
    continuous = kill_target(&continuous)?;
    resumed = kill_target(&resumed)?;
    continuous.step_tick();
    resumed.step_tick();
    assert_eq!(continuous.hash_state(), resumed.hash_state());
    assert_eq!(
        continuous.entity_turret(shooter).map(TurretState::mode),
        Some(TurretMode::Holding)
    );

    let hold_json = serde_json::to_vec(&continuous.to_snapshot()).map_err(|e| e.to_string())?;
    let hold_snap: WorldSnapshot = serde_json::from_slice(&hold_json).map_err(|e| e.to_string())?;
    resumed = World::from_snapshot(&hold_snap).map_err(|e| e.to_string())?;
    assert_eq!(continuous.hash_state(), resumed.hash_state());

    // Step Holding -> Recentering (4 ticks).
    for t in 0..4_u32 {
        continuous.step_tick();
        resumed.step_tick();
        assert_eq!(
            continuous.hash_state(),
            resumed.hash_state(),
            "mid-Holding divergence at step {t}"
        );
    }
    assert_eq!(
        continuous.entity_turret(shooter).map(TurretState::mode),
        Some(TurretMode::Recentering)
    );

    // Snapshot mid-Recentering and step through return to Idle (25 ticks).
    let rec_json = serde_json::to_vec(&continuous.to_snapshot()).map_err(|e| e.to_string())?;
    let rec_snap: WorldSnapshot = serde_json::from_slice(&rec_json).map_err(|e| e.to_string())?;
    resumed = World::from_snapshot(&rec_snap).map_err(|e| e.to_string())?;
    assert_eq!(continuous.hash_state(), resumed.hash_state());
    for t in 0..25_u32 {
        continuous.step_tick();
        resumed.step_tick();
        assert_eq!(
            continuous.hash_state(),
            resumed.hash_state(),
            "mid-Recentering divergence at step {t}"
        );
    }
    assert_eq!(
        continuous.entity_turret(shooter).map(TurretState::mode),
        Some(TurretMode::Idle)
    );

    let (wrap_snap, [wrap_shooter, _t, _d]) = build_aiming_world_snapshot(u64::MAX - 1)?;
    let mut wrap_world = World::from_snapshot(&wrap_snap).map_err(|e| e.to_string())?;
    wrap_world.step_tick();
    assert_eq!(wrap_world.tick(), u64::MAX);
    wrap_world.step_tick();
    assert_eq!(wrap_world.tick(), 0);
    wrap_world.step_tick();
    assert_eq!(wrap_world.tick(), 1);
    let tw = wrap_world
        .entity_turret(wrap_shooter)
        .ok_or_else(|| "missing wrapped turret".to_string())?;
    assert_eq!(
        (tw.yaw().to_raw(), tw.pitch_raw(), tw.is_aligned()),
        (3_276, 1_638, false)
    );
    Ok(())
}
