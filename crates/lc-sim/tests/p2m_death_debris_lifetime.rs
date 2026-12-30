// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for `INC-P2-M`: Phase-9 death cleanup, `DestroyDie`/`FXListDie`,
//! `LifetimeUpdate`, and `OCL_GenericDebris`.

use lc_math::{Angle, Fixed, FixedVec2, LogicRng, xxhash64};
use lc_sim::{
    ActiveDebrisSnapshot, ArmorId, BrainColumns, BrainConfig, BrainState,
    DEBRIS_MAX_LIFETIME_TICKS, DEBRIS_MIN_LIFETIME_TICKS, DEBRIS_STORE_SNAPSHOT_FORMAT_VERSION,
    DamageInput, DamageType, DamageableState, DeathBehavior, DeathEvent, DeathEventSnapshot,
    DeathFxKind, DeathOclKind, DebrisModelKind, DebrisStore, EntityArena, EntityColumns, EntityId,
    EntityTransform, LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION, LifecycleColumns, LifecycleState,
    LocomotorKind, MAX_ACTIVE_DEBRIS, MotionColumns, MotionState, OCL_GENERIC_DEBRIS_COUNT,
    PHYSICS_MASS_DEBRIS, PHYSICS_MASS_DEBRIS_RAW, PartitionGrid, PathCell, PathGrid, PathRequest,
    PathTerrain, Pathfinder, PhysicsColumns, PhysicsConfig, PhysicsState, ProjectileStore,
    SNAPSHOT_FORMAT_VERSION, ShroudGrid, TurretColumns, TurretConfig, TurretState, UnitKindClass,
    VisionColumns, WeaponColumns, WeaponKind, WeaponSetState, World, WorldSnapshot,
    default_armor_table, default_damage_rules,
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
    hp: i32,
) -> Result<EntityId, String> {
    let health = DamageableState::new(
        Fixed::from_int(hp),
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

fn deal_lethal(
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

#[test]
fn world_death_debris_events_snapshot_hash_and_manual_canonical_bytes() -> Result<(), String> {
    assert_eq!(SNAPSHOT_FORMAT_VERSION, 12);
    let empty_world = World::new(42, 2, 100);
    let empty_snap = empty_world.to_snapshot();
    assert_eq!(empty_snap.format_version, 12);
    assert_eq!(
        empty_snap.lifecycles.format_version,
        LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION
    );
    assert_eq!(
        empty_snap.debris.format_version,
        DEBRIS_STORE_SNAPSHOT_FORMAT_VERSION
    );
    assert!(empty_snap.lifecycles.slots.is_empty());
    assert_eq!(empty_snap.debris.next_id, 1);
    assert!(empty_snap.debris.items.is_empty());
    assert!(empty_snap.last_tick_death_events.is_empty());
    assert!(empty_world.lifecycles().slot_count() == 0);
    assert!(empty_world.debris().is_empty());
    assert!(empty_world.last_tick_death_events().is_empty());
    assert_eq!(empty_world.entity_lifecycle(EntityId::new(0, 1)), None);

    // 1. Empty world manual canonical bytes: 166 bytes.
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
    expected_empty.extend_from_slice(&[0_u8; 12]); // shroud dims
    expected_empty.extend_from_slice(&[30, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]); // shroud persist + next_id
    expected_empty.extend_from_slice(&[0_u8; 20]); // shroud vecs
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

    // 2. Populated world with asymmetric nonzero LifecycleState, ActiveDebris, and DeathEvent.
    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let id0 = spawn_unit(
        &mut arena,
        &mut components,
        &mut partition,
        EntityTransform::new(vec2(100, -200), Fixed::from_raw(300), Angle::from_raw(400)),
        1,
        19,
        100,
    )?;
    let mut lifecycles = LifecycleColumns::new();
    let lc_state = LifecycleState::from_parts(
        Some(DeathBehavior {
            destroy_on_death: false,
            death_fx: Some(DeathFxKind::ExplosionLarge),
            death_ocl: Some(DeathOclKind::GenericDebris),
        }),
        true,
        Some(45),
    )
    .map_err(|e| e.to_string())?;
    lifecycles
        .attach(&arena, id0, lc_state.clone())
        .map_err(|e| e.to_string())?;

    let mut debris = DebrisStore::new();
    let deb_cfg = PhysicsConfig {
        mass: PHYSICS_MASS_DEBRIS,
        shock_resistance: Fixed::from_raw(1_000),
        forward_friction: Fixed::from_raw(2_000),
        lateral_friction: Fixed::from_raw(3_000),
        aero_friction: Fixed::from_raw(4_000),
        allow_bouncing: true,
    };
    let deb_phys =
        PhysicsState::with_velocity(deb_cfg, vec2(5_000, -6_000), Fixed::from_raw(7_000))
            .map_err(|e| e.to_string())?;
    let _ = debris
        .spawn(
            DebrisModelKind::PropDebris,
            EntityTransform::new(
                vec2(11_000, -22_000),
                Fixed::from_raw(33_000),
                Angle::from_raw(4_444),
            ),
            deb_phys,
            120,
        )
        .map_err(|e| e.to_string())?;

    let mut snap = empty_snap;
    snap.entities = arena.to_snapshot();
    snap.components = components.to_snapshot();
    snap.motions = MotionColumns::new().to_snapshot(&arena);
    snap.physics = PhysicsColumns::new().to_snapshot(&arena);
    snap.weapons = WeaponColumns::new().to_snapshot(&arena);
    snap.projectiles = ProjectileStore::new().to_snapshot();
    snap.turrets = TurretColumns::new().to_snapshot(&arena);
    snap.brains = BrainColumns::new().to_snapshot(&arena);
    snap.lifecycles = lifecycles.to_snapshot(&arena);
    snap.debris = debris.to_snapshot();
    snap.last_tick_death_events = vec![DeathEventSnapshot {
        entity_slot: 0,
        entity_generation: 1,
        owner: 1,
        template_index: 19,
        position_x: -77_000,
        position_y: 88_000,
        altitude: 9_900,
        death_fx_code: Some(1),
        death_ocl_code: Some(0),
        tick: 12_345,
    }];
    snap.vision = VisionColumns::new().to_snapshot(&arena);
    snap.shroud = ShroudGrid::empty().to_snapshot();
    snap.partition = partition.to_snapshot();

    let world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    assert_eq!(world.entity_lifecycle(id0), Some(&lc_state));
    assert_eq!(world.debris().len(), 1);
    assert_eq!(world.last_tick_death_events().len(), 1);

    let mut expected = Vec::new();
    // Arena (13B): 1 alive slot (gen 1, alive 1), empty free list.
    expected.extend_from_slice(&[1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0]);
    // Components (64B).
    expected.extend_from_slice(&[1, 0, 0, 0, 1]);
    expected.extend_from_slice(&100_i32.to_le_bytes());
    expected.extend_from_slice(&(-200_i32).to_le_bytes());
    expected.extend_from_slice(&300_i32.to_le_bytes());
    expected.extend_from_slice(&400_u16.to_le_bytes());
    expected.extend_from_slice(&1_u32.to_le_bytes());
    expected.extend_from_slice(&19_u16.to_le_bytes());
    expected.extend_from_slice(&[0, 0, 100, 0, 0, 0, 100, 0, 0, 0, 100, 0, 0, 0, 0]);
    expected.extend_from_slice(&[0_u8; 24]);
    // Motions, physics, weapons (5B each).
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    // Projectiles (12B).
    expected.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // Turrets, brains (5B each).
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    // Lifecycles (21B): len 1 + slot 0 present (17B).
    expected.extend_from_slice(&1_u32.to_le_bytes());
    expected.push(1); // present
    expected.extend_from_slice(&1_u32.to_le_bytes()); // owner_generation
    expected.push(1); // death Some
    expected.push(0); // destroy_on_death false
    expected.extend_from_slice(&[1, 2]); // death_fx Some(2)
    expected.extend_from_slice(&[1, 0]); // death_ocl Some(0)
    expected.push(1); // death_processed true
    expected.push(1); // lifetime Some
    expected.extend_from_slice(&45_u32.to_le_bytes());
    // Debris (12B header + 60B item = 72B).
    expected.extend_from_slice(&2_u64.to_le_bytes()); // next_id
    expected.extend_from_slice(&1_u32.to_le_bytes()); // len
    expected.extend_from_slice(&1_u64.to_le_bytes()); // id
    expected.push(0); // model_code PropDebris
    expected.extend_from_slice(&11_000_i32.to_le_bytes());
    expected.extend_from_slice(&(-22_000_i32).to_le_bytes());
    expected.extend_from_slice(&33_000_i32.to_le_bytes());
    expected.extend_from_slice(&4_444_u16.to_le_bytes());
    expected.extend_from_slice(&PHYSICS_MASS_DEBRIS_RAW.to_le_bytes());
    expected.extend_from_slice(&5_000_i32.to_le_bytes());
    expected.extend_from_slice(&(-6_000_i32).to_le_bytes());
    expected.extend_from_slice(&7_000_i32.to_le_bytes());
    expected.extend_from_slice(&1_000_i32.to_le_bytes());
    expected.extend_from_slice(&2_000_i32.to_le_bytes());
    expected.extend_from_slice(&3_000_i32.to_le_bytes());
    expected.extend_from_slice(&4_000_i32.to_le_bytes());
    expected.push(1); // allow_bouncing
    expected.extend_from_slice(&120_u32.to_le_bytes());
    // Death events (4B len + 38B item = 42B).
    expected.extend_from_slice(&1_u32.to_le_bytes());
    expected.extend_from_slice(&0_u32.to_le_bytes()); // entity_slot
    expected.extend_from_slice(&1_u32.to_le_bytes()); // entity_generation
    expected.extend_from_slice(&1_u32.to_le_bytes()); // owner
    expected.extend_from_slice(&19_u16.to_le_bytes()); // template_index
    expected.extend_from_slice(&(-77_000_i32).to_le_bytes());
    expected.extend_from_slice(&88_000_i32.to_le_bytes());
    expected.extend_from_slice(&9_900_i32.to_le_bytes());
    expected.extend_from_slice(&[1, 1]); // fx Some(1)
    expected.extend_from_slice(&[1, 0]); // ocl Some(0)
    expected.extend_from_slice(&12_345_u64.to_le_bytes());
    // Vision (5B): len 1 + absent.
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    // Shroud (44B): empty.
    expected.extend_from_slice(&[0_u8; 12]);
    expected.extend_from_slice(&[30, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
    expected.extend_from_slice(&[0_u8; 20]);
    // Partition (24B): (0,-1) -> [0:1] (y = -200 floors to cell -1).
    expected.extend_from_slice(&1_u32.to_le_bytes());
    expected.extend_from_slice(&0_i32.to_le_bytes());
    expected.extend_from_slice(&(-1_i32).to_le_bytes());
    expected.extend_from_slice(&1_u32.to_le_bytes());
    expected.extend_from_slice(&0_u32.to_le_bytes());
    expected.extend_from_slice(&1_u32.to_le_bytes());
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
    assert_eq!(expected.len(), 420);
    assert_eq!(
        world.hash_state(),
        xxhash64(0x4C43_2026_0001_0001, &expected)
    );

    // 3. Hash sensitivity across every new lifecycle, debris, and death event field.
    let base_hash = world.hash_state();
    let assert_diff = |mutated: WorldSnapshot, label: &str| -> Result<(), String> {
        let w = World::from_snapshot(&mutated).map_err(|e| format!("{label}: {e}"))?;
        assert_ne!(w.hash_state(), base_hash, "expected hash diff for {label}");
        Ok(())
    };

    let mut m = snap.clone();
    if let Some(Some(s)) = m.lifecycles.slots.get_mut(0) {
        s.death_processed = false;
    }
    assert_diff(m, "lifecycle death_processed")?;

    let mut m = snap.clone();
    if let Some(Some(s)) = m.lifecycles.slots.get_mut(0) {
        s.lifetime_ticks = Some(46);
    }
    assert_diff(m, "lifecycle lifetime_ticks")?;

    let mut m = snap.clone();
    if let Some(Some(s)) = m.lifecycles.slots.get_mut(0)
        && let Some(d) = s.death.as_mut()
    {
        d.death_fx_code = Some(0);
    }
    assert_diff(m, "lifecycle death_fx_code")?;

    let mut m = snap.clone();
    if let Some(Some(s)) = m.lifecycles.slots.get_mut(0)
        && let Some(d) = s.death.as_mut()
    {
        d.death_ocl_code = None;
    }
    assert_diff(m, "lifecycle death_ocl_code")?;

    let mut m = snap.clone();
    m.debris.next_id = 3;
    assert_diff(m, "debris next_id")?;

    let debris_mutations: [fn(&mut ActiveDebrisSnapshot); 14] = [
        |d| d.position_x = 11_001,
        |d| d.position_y = -22_001,
        |d| d.altitude = 33_001,
        |d| d.yaw = 4_445,
        |d| d.mass = PHYSICS_MASS_DEBRIS_RAW + 1,
        |d| d.velocity_x = 5_001,
        |d| d.velocity_y = -6_001,
        |d| d.velocity_z = 7_001,
        |d| d.shock_resistance = 1_001,
        |d| d.forward_friction = 2_001,
        |d| d.lateral_friction = 3_001,
        |d| d.aero_friction = 4_001,
        |d| d.allow_bouncing = false,
        |d| d.remaining_ticks = 121,
    ];
    for (idx, mutate) in debris_mutations.into_iter().enumerate() {
        let mut m = snap.clone();
        mutate(&mut m.debris.items[0]);
        assert_diff(m, &format!("debris field {idx}"))?;
    }

    let event_mutations: [fn(&mut DeathEventSnapshot); 8] = [
        |e| e.owner = 0,
        |e| e.template_index = 20,
        |e| e.position_x = -77_001,
        |e| e.position_y = 88_001,
        |e| e.altitude = 9_901,
        |e| e.death_fx_code = None,
        |e| e.death_ocl_code = None,
        |e| e.tick = 12_346,
    ];
    for (idx, mutate) in event_mutations.into_iter().enumerate() {
        let mut m = snap.clone();
        mutate(&mut m.last_tick_death_events[0]);
        assert_diff(m, &format!("death_event field {idx}"))?;
    }

    // 4. Root tolerance vs nested deny_unknown_fields on every new DTO.
    let mut root_extra: serde_json::Value =
        serde_json::to_value(&snap).map_err(|e| e.to_string())?;
    if let Some(obj) = root_extra.as_object_mut() {
        obj.insert(
            "future_world_field".to_string(),
            serde_json::Value::Bool(true),
        );
    }
    if let Some(obj) = root_extra
        .get_mut("lifecycles")
        .and_then(serde_json::Value::as_object_mut)
    {
        obj.insert("future_lc_field".to_string(), serde_json::Value::Bool(true));
    }
    if let Some(obj) = root_extra
        .get_mut("debris")
        .and_then(serde_json::Value::as_object_mut)
    {
        obj.insert(
            "future_deb_field".to_string(),
            serde_json::Value::Bool(true),
        );
    }
    let parsed_root: WorldSnapshot =
        serde_json::from_value(root_extra).map_err(|e| e.to_string())?;
    assert!(World::from_snapshot(&parsed_root).is_ok());

    let reject_nested = |path: &[&str]| -> Result<(), String> {
        let mut val: serde_json::Value = serde_json::to_value(&snap).map_err(|e| e.to_string())?;
        let mut cur = &mut val;
        for key in path {
            if let Ok(idx) = key.parse::<usize>() {
                cur = cur
                    .get_mut(idx)
                    .ok_or_else(|| format!("missing index {key}"))?;
            } else {
                cur = cur
                    .get_mut(*key)
                    .ok_or_else(|| format!("missing key {key}"))?;
            }
        }
        let obj = cur
            .as_object_mut()
            .ok_or_else(|| "target is not JSON object".to_string())?;
        obj.insert("unexpected_field".to_string(), serde_json::Value::Null);
        assert!(
            serde_json::from_value::<WorldSnapshot>(val).is_err(),
            "nested DTO at {path:?} must reject unknown fields"
        );
        Ok(())
    };
    reject_nested(&["lifecycles", "slots", "0"])?;
    reject_nested(&["lifecycles", "slots", "0", "death"])?;
    reject_nested(&["debris", "items", "0"])?;
    reject_nested(&["last_tick_death_events", "0"])?;
    Ok(())
}

#[test]
fn world_phase8_lethal_hit_phase9_destroy_ocl_debris_arc_expiry_and_refs() -> Result<(), String> {
    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    // Shooter at (0, 0), Enemy at (10.0, 0, 0) with 10 HP (ground unit targetable by Rifle).
    let shooter = spawn_unit(
        &mut arena,
        &mut components,
        &mut partition,
        EntityTransform::new(FixedVec2::ZERO, Fixed::ZERO, Angle::ZERO),
        0,
        1,
        100,
    )?;
    let enemy = spawn_unit(
        &mut arena,
        &mut components,
        &mut partition,
        EntityTransform::new(vec2(655_360, 0), Fixed::ZERO, Angle::from_raw(0x2000)),
        1,
        2,
        10,
    )?;

    let mut weapons = WeaponColumns::new();
    weapons
        .attach(
            &arena,
            shooter,
            WeaponSetState::primary(WeaponKind::WepCoalitionRifle),
        )
        .map_err(|e| e.to_string())?;
    weapons
        .attach(
            &arena,
            enemy,
            WeaponSetState::primary(WeaponKind::WepCoalitionRifle),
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
    turrets
        .attach(
            &arena,
            enemy,
            TurretState::new(TurretConfig::default()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let mut motions = MotionColumns::new();
    motions
        .attach(
            &arena,
            enemy,
            MotionState::new(LocomotorKind::Tank, Vec::new()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let mut physics = PhysicsColumns::new();
    physics
        .attach(
            &arena,
            enemy,
            PhysicsState::new(PHYSICS_MASS_DEBRIS).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let mut brains = BrainColumns::new();
    brains
        .attach(
            &arena,
            shooter,
            BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let mut lifecycles = LifecycleColumns::new();
    lifecycles
        .attach(
            &arena,
            enemy,
            LifecycleState::new(
                Some(DeathBehavior {
                    destroy_on_death: true,
                    death_fx: Some(DeathFxKind::ExplosionMed),
                    death_ocl: Some(DeathOclKind::GenericDebris),
                }),
                None,
            )
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let grid = PathGrid::new(8, 8, vec![PathTerrain::Clear; 64]).map_err(|e| e.to_string())?;
    let mut pathfinder = Pathfinder::new();
    pathfinder
        .enqueue(
            &grid,
            PathRequest {
                unit_id: enemy,
                start: PathCell { x: 1, y: 0 },
                goal: PathCell { x: 5, y: 5 },
            },
        )
        .map_err(|e| e.to_string())?;

    let mut snap = World::new(42, 2, 100).to_snapshot();
    snap.entities = arena.to_snapshot();
    snap.components = components.to_snapshot();
    snap.motions = motions.to_snapshot(&arena);
    snap.physics = physics.to_snapshot(&arena);
    snap.weapons = weapons.to_snapshot(&arena);
    snap.turrets = turrets.to_snapshot(&arena);
    snap.brains = brains.to_snapshot(&arena);
    snap.lifecycles = lifecycles.to_snapshot(&arena);
    snap.vision = VisionColumns::new().to_snapshot(&arena);
    snap.shroud = ShroudGrid::empty().to_snapshot();
    snap.partition = partition.to_snapshot();
    snap.path_grid = grid.to_snapshot();
    snap.pathfinder = pathfinder.to_snapshot();

    let mut world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;

    // Tick 0: Phase 5 shooter acquires enemy & aims (already yaw 0), enemy enqueues path request;
    // Phase 8 shooter rifle fires lethal hitscan; Phase 9 processes enemy death, emits DeathEvent,
    // spawns 3 PropDebris, cancels enemy pathfinder entry, and detaches/frees enemy.
    world.step_tick();
    assert_eq!(world.tick(), 1);
    assert!(world.entity_is_alive(shooter));
    assert!(!world.entity_is_alive(enemy));
    assert_eq!(world.alive_entity_count(), 1);
    assert_eq!(world.partition().len(), 1);
    assert_eq!(world.partition().cell_of(enemy), None);
    assert!(world.pathfinder().pending_request(enemy).is_none());
    assert!(world.pathfinder().result(enemy).is_none());
    assert_eq!(world.motions().live_count(), 0);
    assert_eq!(world.physics().live_count(), 0);
    assert_eq!(world.weapons().live_count(), 1);
    assert_eq!(world.turrets().live_count(), 1);
    assert_eq!(world.brains().live_count(), 1);
    assert_eq!(
        world.lifecycles().live_count(
            &EntityArena::from_snapshot(&world.to_snapshot().entities).map_err(|e| e.to_string())?
        ),
        0
    );

    assert_eq!(
        world.last_tick_death_events(),
        &[DeathEvent {
            entity_id: enemy,
            owner: 1,
            template_index: 2,
            position: vec2(655_360, 0),
            altitude: Fixed::ZERO,
            death_fx: Some(DeathFxKind::ExplosionMed),
            death_ocl: Some(DeathOclKind::GenericDebris),
            tick: 0,
        }]
    );
    assert_eq!(world.debris().len(), 3);
    assert_eq!(world.debris().next_id(), 4);

    let mut min_rem = u32::MAX;
    let mut max_rem = 0_u32;
    let mut initial_positions = Vec::new();
    for item in world.debris().items() {
        assert_eq!(item.model(), DebrisModelKind::PropDebris);
        assert!(
            (DEBRIS_MIN_LIFETIME_TICKS..=DEBRIS_MAX_LIFETIME_TICKS)
                .contains(&item.remaining_ticks())
        );
        min_rem = min_rem.min(item.remaining_ticks());
        max_rem = max_rem.max(item.remaining_ticks());
        initial_positions.push(item.transform());
    }

    // Tick 1: Phase 5 clears shooter's dead target; Phase 6 advances debris ballistic arcs;
    // Phase 9 clears last_tick_death_events and decrements debris lifetimes by 1.
    world.step_tick();
    assert!(world.last_tick_death_events().is_empty());
    assert_eq!(
        world
            .entity_brain(shooter)
            .and_then(BrainState::acquired_target),
        None
    );
    assert_eq!(
        world.entity_turret(shooter).and_then(TurretState::target),
        None
    );
    for (idx, item) in world.debris().items().iter().enumerate() {
        assert_ne!(item.transform(), initial_positions[idx]);
    }
    assert!(
        world
            .debris()
            .items()
            .iter()
            .any(|item| item.transform().altitude() > Fixed::ZERO)
    );

    // Step until right before shortest debris expires (min_rem - 2 more ticks).
    world.step_ticks(min_rem - 2);
    assert_eq!(world.debris().len(), 3);
    // Step 1 more tick -> shortest-lived debris expires on exact tick.
    world.step_tick();
    assert!(world.debris().len() < 3);

    // Step remaining ticks until all debris expire.
    let remaining_to_max = max_rem.saturating_sub(min_rem);
    world.step_ticks(remaining_to_max);
    assert!(world.debris().is_empty());
    assert_eq!(world.debris().next_id(), 4);
    Ok(())
}

#[test]
fn world_lifetime_expiry_single_fire_fx_lifo_reuse_and_debris_cap() -> Result<(), String> {
    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let e_life = spawn_unit(
        &mut arena,
        &mut components,
        &mut partition,
        EntityTransform::new(FixedVec2::ZERO, Fixed::ZERO, Angle::ZERO),
        0,
        5,
        100,
    )?;
    let e_persist = spawn_unit(
        &mut arena,
        &mut components,
        &mut partition,
        EntityTransform::new(vec2(100_000, 0), Fixed::ZERO, Angle::ZERO),
        1,
        6,
        100,
    )?;
    deal_lethal(&arena, &mut components, e_persist, 0)?;

    let mut lifecycles = LifecycleColumns::new();
    lifecycles
        .attach(
            &arena,
            e_life,
            LifecycleState::new(None, Some(3)).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    lifecycles
        .attach(
            &arena,
            e_persist,
            LifecycleState::new(
                Some(DeathBehavior {
                    destroy_on_death: false,
                    death_fx: Some(DeathFxKind::ExplosionLarge),
                    death_ocl: None,
                }),
                None,
            )
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let mut snap = World::new(77, 2, 100).to_snapshot();
    snap.entities = arena.to_snapshot();
    snap.components = components.to_snapshot();
    snap.motions = MotionColumns::new().to_snapshot(&arena);
    snap.physics = PhysicsColumns::new().to_snapshot(&arena);
    snap.weapons = WeaponColumns::new().to_snapshot(&arena);
    snap.turrets = TurretColumns::new().to_snapshot(&arena);
    snap.brains = BrainColumns::new().to_snapshot(&arena);
    snap.lifecycles = lifecycles.to_snapshot(&arena);
    snap.vision = VisionColumns::new().to_snapshot(&arena);
    snap.shroud = ShroudGrid::empty().to_snapshot();
    snap.partition = partition.to_snapshot();

    let mut world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;

    // Tick 0: e_persist fires FX_ExplosionLarge once and stays alive; e_life decrements 3 -> 2.
    world.step_tick();
    assert_eq!(world.last_tick_death_events().len(), 1);
    assert_eq!(
        world.last_tick_death_events()[0].death_fx,
        Some(DeathFxKind::ExplosionLarge)
    );
    assert!(world.entity_is_alive(e_persist));
    assert_eq!(
        world
            .entity_lifecycle(e_persist)
            .map(LifecycleState::death_processed),
        Some(true)
    );
    assert_eq!(
        world
            .entity_lifecycle(e_life)
            .and_then(LifecycleState::lifetime_ticks),
        Some(2)
    );

    // Tick 1: e_persist does NOT re-emit FX; e_life decrements 2 -> 1.
    world.step_tick();
    assert!(world.last_tick_death_events().is_empty());
    assert!(world.entity_is_alive(e_persist));
    assert_eq!(
        world
            .entity_lifecycle(e_life)
            .and_then(LifecycleState::lifetime_ticks),
        Some(1)
    );

    // Tick 2: e_life expires and despawns; slot 0 becomes LIFO-reusable at gen 2.
    world.step_tick();
    assert!(world.last_tick_death_events().is_empty());
    assert!(!world.entity_is_alive(e_life));
    assert_eq!(world.partition().cell_of(e_life), None);
    let mut post_arena =
        EntityArena::from_snapshot(&world.to_snapshot().entities).map_err(|e| e.to_string())?;
    let reused = post_arena.alloc().map_err(|e| e.to_string())?;
    assert_eq!(reused, EntityId::new(0, 2));

    // MAX_ACTIVE_DEBRIS cap: 2047 existing -> spawns 1 of 3, draws 4 OCL RNG + 1 tick RNG;
    // then at 2048 existing -> spawns 0 of 3, draws 0 OCL RNG + 1 tick RNG.
    let mut cap_arena = EntityArena::new();
    let mut cap_comps = EntityColumns::new();
    let mut cap_part = PartitionGrid::new();
    let d1 = spawn_unit(
        &mut cap_arena,
        &mut cap_comps,
        &mut cap_part,
        EntityTransform::new(FixedVec2::ZERO, Fixed::ZERO, Angle::ZERO),
        0,
        1,
        100,
    )?;
    let d2 = spawn_unit(
        &mut cap_arena,
        &mut cap_comps,
        &mut cap_part,
        EntityTransform::new(FixedVec2::ZERO, Fixed::ZERO, Angle::ZERO),
        1,
        2,
        100,
    )?;
    deal_lethal(&cap_arena, &mut cap_comps, d1, 0)?;
    let mut cap_lc = LifecycleColumns::new();
    let ocl_lc = LifecycleState::new(
        Some(DeathBehavior {
            destroy_on_death: true,
            death_fx: Some(DeathFxKind::ExplosionMed),
            death_ocl: Some(DeathOclKind::GenericDebris),
        }),
        None,
    )
    .map_err(|e| e.to_string())?;
    cap_lc
        .attach(&cap_arena, d1, ocl_lc.clone())
        .map_err(|e| e.to_string())?;
    cap_lc
        .attach(&cap_arena, d2, ocl_lc)
        .map_err(|e| e.to_string())?;

    let mut prefilled_debris = DebrisStore::new();
    let base_phys = PhysicsState::new(PHYSICS_MASS_DEBRIS).map_err(|e| e.to_string())?;
    for _ in 0..(MAX_ACTIVE_DEBRIS - 1) {
        let _ = prefilled_debris
            .spawn(
                DebrisModelKind::PropDebris,
                EntityTransform::new(FixedVec2::ZERO, Fixed::ZERO, Angle::ZERO),
                base_phys.clone(),
                10,
            )
            .map_err(|e| e.to_string())?;
    }

    let mut cap_snap = World::new(55, 2, 100).to_snapshot();
    cap_snap.entities = cap_arena.to_snapshot();
    cap_snap.components = cap_comps.to_snapshot();
    cap_snap.motions = MotionColumns::new().to_snapshot(&cap_arena);
    cap_snap.physics = PhysicsColumns::new().to_snapshot(&cap_arena);
    cap_snap.weapons = WeaponColumns::new().to_snapshot(&cap_arena);
    cap_snap.turrets = TurretColumns::new().to_snapshot(&cap_arena);
    cap_snap.brains = BrainColumns::new().to_snapshot(&cap_arena);
    cap_snap.lifecycles = cap_lc.to_snapshot(&cap_arena);
    cap_snap.debris = prefilled_debris.to_snapshot();
    cap_snap.vision = VisionColumns::new().to_snapshot(&cap_arena);
    cap_snap.shroud = ShroudGrid::empty().to_snapshot();
    cap_snap.partition = cap_part.to_snapshot();

    let mut cap_world = World::from_snapshot(&cap_snap).map_err(|e| e.to_string())?;
    let mut expected_rng = LogicRng::from_seed(55);

    // Tick 0: 1 debris piece spawns (4 draws) + 1 end-of-tick draw.
    cap_world.step_tick();
    assert_eq!(cap_world.debris().len(), MAX_ACTIVE_DEBRIS);
    let cap_next_id = u64::try_from(MAX_ACTIVE_DEBRIS)
        .map_err(|e| e.to_string())?
        .saturating_add(1);
    assert_eq!(cap_world.debris().next_id(), cap_next_id);
    for _ in 0..5 {
        let _ = expected_rng.next_u64();
    }
    assert_eq!(cap_world.to_snapshot().rng_state, expected_rng.state());

    // Kill d2 while debris store is at MAX_ACTIVE_DEBRIS: 0 pieces spawn, 0 OCL RNG draws.
    let mut full_snap = cap_world.to_snapshot();
    let full_arena = EntityArena::from_snapshot(&full_snap.entities).map_err(|e| e.to_string())?;
    let mut full_comps = EntityColumns::from_snapshot(&full_arena, &full_snap.components)
        .map_err(|e| e.to_string())?;
    deal_lethal(&full_arena, &mut full_comps, d2, 1)?;
    full_snap.components = full_comps.to_snapshot();
    let mut full_world = World::from_snapshot(&full_snap).map_err(|e| e.to_string())?;

    full_world.step_tick();
    assert_eq!(full_world.debris().len(), MAX_ACTIVE_DEBRIS);
    assert_eq!(full_world.debris().next_id(), cap_next_id);
    assert!(!full_world.entity_is_alive(d2));
    assert_eq!(full_world.last_tick_death_events().len(), 1);
    let _ = expected_rng.next_u64();
    assert_eq!(full_world.to_snapshot().rng_state, expected_rng.state());
    Ok(())
}

#[test]
fn world_mid_debris_snapshot_continuation_parity_and_u64_max_tick() -> Result<(), String> {
    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let e_ocl = spawn_unit(
        &mut arena,
        &mut components,
        &mut partition,
        EntityTransform::new(vec2(131_072, -65_536), Fixed::from_int(3), Angle::ZERO),
        0,
        1,
        100,
    )?;
    let e_life = spawn_unit(
        &mut arena,
        &mut components,
        &mut partition,
        EntityTransform::new(vec2(500_000, 0), Fixed::ZERO, Angle::ZERO),
        1,
        2,
        100,
    )?;
    let e_persist = spawn_unit(
        &mut arena,
        &mut components,
        &mut partition,
        EntityTransform::new(vec2(900_000, 0), Fixed::ZERO, Angle::ZERO),
        1,
        3,
        100,
    )?;
    deal_lethal(&arena, &mut components, e_ocl, 0)?;

    let mut lifecycles = LifecycleColumns::new();
    lifecycles
        .attach(
            &arena,
            e_ocl,
            LifecycleState::new(
                Some(DeathBehavior {
                    destroy_on_death: true,
                    death_fx: Some(DeathFxKind::ExplosionMed),
                    death_ocl: Some(DeathOclKind::GenericDebris),
                }),
                None,
            )
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    lifecycles
        .attach(
            &arena,
            e_life,
            LifecycleState::new(None, Some(10)).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    lifecycles
        .attach(
            &arena,
            e_persist,
            LifecycleState::new(
                Some(DeathBehavior {
                    destroy_on_death: false,
                    death_fx: Some(DeathFxKind::ExplosionLarge),
                    death_ocl: None,
                }),
                None,
            )
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let mut base_snap = World::new(123, 2, 500).to_snapshot();
    base_snap.entities = arena.to_snapshot();
    base_snap.components = components.to_snapshot();
    base_snap.motions = MotionColumns::new().to_snapshot(&arena);
    base_snap.physics = PhysicsColumns::new().to_snapshot(&arena);
    base_snap.weapons = WeaponColumns::new().to_snapshot(&arena);
    base_snap.turrets = TurretColumns::new().to_snapshot(&arena);
    base_snap.brains = BrainColumns::new().to_snapshot(&arena);
    base_snap.lifecycles = lifecycles.to_snapshot(&arena);
    base_snap.vision = VisionColumns::new().to_snapshot(&arena);
    base_snap.shroud = ShroudGrid::empty().to_snapshot();
    base_snap.partition = partition.to_snapshot();

    let mut uninterrupted = World::from_snapshot(&base_snap).map_err(|e| e.to_string())?;
    uninterrupted.step_ticks(3);
    assert_eq!(
        uninterrupted.debris().len(),
        usize::try_from(OCL_GENERIC_DEBRIS_COUNT).map_err(|e| e.to_string())?
    );

    // Mid-debris/mid-lifetime JSON snapshot/restore parity across 25 ticks.
    let json = serde_json::to_string(&uninterrupted.to_snapshot()).map_err(|e| e.to_string())?;
    let parsed: WorldSnapshot = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    let mut restored = World::from_snapshot(&parsed).map_err(|e| e.to_string())?;
    assert_eq!(uninterrupted.hash_state(), restored.hash_state());
    for t in 0..25_u32 {
        uninterrupted.step_tick();
        restored.step_tick();
        assert_eq!(
            uninterrupted.hash_state(),
            restored.hash_state(),
            "post-load divergence at relative tick {t}"
        );
    }

    // Wrap across u64::MAX - 1 -> u64::MAX -> 0 -> 1 cleanly.
    let mut max_snap = base_snap;
    max_snap.tick = u64::MAX - 1;
    let mut wrap_a = World::from_snapshot(&max_snap).map_err(|e| e.to_string())?;
    wrap_a.step_tick();
    assert_eq!(wrap_a.tick(), u64::MAX);
    assert_eq!(wrap_a.last_tick_death_events().len(), 1);
    assert_eq!(wrap_a.last_tick_death_events()[0].tick, u64::MAX - 1);

    let wrap_json = serde_json::to_string(&wrap_a.to_snapshot()).map_err(|e| e.to_string())?;
    let wrap_parsed: WorldSnapshot = serde_json::from_str(&wrap_json).map_err(|e| e.to_string())?;
    let mut wrap_b = World::from_snapshot(&wrap_parsed).map_err(|e| e.to_string())?;
    assert_eq!(wrap_a.hash_state(), wrap_b.hash_state());

    for expected_tick in [0_u64, 1_u64] {
        wrap_a.step_tick();
        wrap_b.step_tick();
        assert_eq!(wrap_a.tick(), expected_tick);
        assert_eq!(wrap_a.hash_state(), wrap_b.hash_state());
    }
    assert_eq!(
        wrap_a
            .entity_lifecycle(e_life)
            .and_then(LifecycleState::lifetime_ticks),
        Some(7)
    );
    Ok(())
}
