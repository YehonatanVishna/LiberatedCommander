// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for `INC-P2-I` dumb projectiles, 3D AoE splash, and Phase-8 World resolution.

use lc_math::{Angle, Fixed, FixedVec2, LogicRng, xxhash64};
use lc_sim::{
    ActiveProjectile, ArmorId, AttackerModifiers, DamageableState, EntityArena, EntityColumns,
    EntityId, EntityTransform, PROJECTILE_MIN_ARC_PEAK_RAW,
    PROJECTILE_STORE_SNAPSHOT_FORMAT_VERSION, PartitionGrid, ProjectileEntityIdSnapshot,
    ProjectileId, ProjectileKind, ProjectileSpawnParams, ProjectileStore, SNAPSHOT_FORMAT_VERSION,
    SimPoint3, WeaponKind, World, WorldSnapshot,
};

fn pt(x_raw: i32, y_raw: i32, z_raw: i32) -> SimPoint3 {
    SimPoint3::new(
        FixedVec2::new(Fixed::from_raw(x_raw), Fixed::from_raw(y_raw)),
        Fixed::from_raw(z_raw),
    )
}

fn spawn_entity(
    arena: &mut EntityArena,
    components: &mut EntityColumns,
    partition: &mut PartitionGrid,
    pos: SimPoint3,
    meta: (u32, u16),
    health_spec: (i32, ArmorId),
) -> Result<EntityId, String> {
    let (owner, template_index) = meta;
    let (hp, armor) = health_spec;
    let health = DamageableState::new(Fixed::from_int(hp), Fixed::from_int(hp), armor)
        .map_err(|e| e.to_string())?;
    let transform = EntityTransform::new(pos.xy, pos.z, Angle::ZERO);
    let id = components
        .spawn(arena, transform, owner, template_index, health)
        .map_err(|e| e.to_string())?;
    partition.insert(id, pos.xy).map_err(|e| e.to_string())?;
    Ok(id)
}

fn build_combat_world_snapshot(tick: u64) -> Result<(WorldSnapshot, [EntityId; 4]), String> {
    let mut snap = World::new(42, 2, 100).to_snapshot();
    snap.tick = tick;
    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let shooter = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        pt(2_752_512 - 262_144, 0, 0),
        (0, 1),
        (500, ArmorId::ArmorDefault),
    )?;
    let enemy = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        pt(2_752_512, 0, 0),
        (1, 2),
        (500, ArmorId::ArmorVehicleHeavy),
    )?;
    let ally = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        pt(2_752_512 + 262_144, 0, 0),
        (0, 3),
        (500, ArmorId::ArmorInfantry),
    )?;
    let bystander = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        pt(65_536 * 100, 0, 0),
        (1, 4),
        (500, ArmorId::ArmorDefault),
    )?;
    let mut projectiles = ProjectileStore::new();
    let _ = projectiles
        .spawn(&ProjectileSpawnParams {
            weapon: WeaponKind::WepCoalitionCannon,
            source: Some(shooter),
            primary_target: Some(enemy),
            launch: pt(0, 0, 0),
            target: pt(2_752_512, 0, 0),
            attacker_mods: AttackerModifiers::default(),
        })
        .map_err(|e| e.to_string())?;
    snap.entities = arena.to_snapshot();
    snap.components = components.to_snapshot();
    snap.motions = lc_sim::MotionColumns::new().to_snapshot(&arena);
    snap.physics = lc_sim::PhysicsColumns::new().to_snapshot(&arena);
    snap.weapons = lc_sim::WeaponColumns::new().to_snapshot(&arena);
    snap.projectiles = projectiles.to_snapshot();
    snap.turrets = lc_sim::TurretColumns::new().to_snapshot(&arena);
    snap.brains = lc_sim::BrainColumns::new().to_snapshot(&arena);
    snap.lifecycles = lc_sim::LifecycleColumns::new().to_snapshot(&arena);
    snap.vision = lc_sim::VisionColumns::new().to_snapshot(&arena);
    snap.shroud = lc_sim::ShroudGrid::empty().to_snapshot();
    snap.partition = partition.to_snapshot();
    Ok((snap, [shooter, enemy, ally, bystander]))
}

#[test]
fn world_projectile_snapshot_roundtrip_and_hash_sensitivity() -> Result<(), String> {
    assert_eq!(SNAPSHOT_FORMAT_VERSION, 12);
    let empty_world = World::new(42, 2, 100);
    assert!(empty_world.projectiles().is_empty());
    assert_eq!(empty_world.projectiles().len(), 0);
    assert_eq!(empty_world.projectiles().next_id(), 1);
    assert_eq!(
        empty_world.to_snapshot().projectiles.format_version,
        PROJECTILE_STORE_SNAPSHOT_FORMAT_VERSION
    );

    let (base_snap, _ids) = build_combat_world_snapshot(0)?;
    let base_world = World::from_snapshot(&base_snap).map_err(|e| e.to_string())?;
    let base_hash = base_world.hash_state();
    let json = serde_json::to_vec(&base_snap).map_err(|e| e.to_string())?;
    let decoded: WorldSnapshot = serde_json::from_slice(&json).map_err(|e| e.to_string())?;
    assert_eq!(decoded, base_snap);
    let restored = World::from_snapshot(&decoded).map_err(|e| e.to_string())?;
    assert_eq!(restored.hash_state(), base_hash);
    assert_eq!(restored.projectiles().len(), 1);
    assert_eq!(restored.projectiles().next_id(), 2);

    let assert_hash_diff = |mutated: WorldSnapshot, label: &str| -> Result<(), String> {
        let w = World::from_snapshot(&mutated).map_err(|e| format!("{label}: {e}"))?;
        assert_ne!(w.hash_state(), base_hash, "expected hash diff for {label}");
        Ok(())
    };

    // next_id
    let mut m = base_snap.clone();
    m.projectiles.next_id = 3;
    assert_hash_diff(m, "next_id")?;
    // id
    let mut m = base_snap.clone();
    m.projectiles.next_id = 5;
    m.projectiles.projectiles[0].id = 4;
    assert_hash_diff(m, "id")?;
    // weapon (WepSyndicateCannon shares TankShell and speed 917_504)
    let mut m = base_snap.clone();
    m.projectiles.projectiles[0].weapon_code = WeaponKind::WepSyndicateCannon.code();
    assert_hash_diff(m, "weapon")?;
    // source
    let mut m = base_snap.clone();
    m.projectiles.projectiles[0].source = None;
    assert_hash_diff(m, "source")?;
    // primary_target
    let mut m = base_snap.clone();
    m.projectiles.projectiles[0].primary_target = Some(ProjectileEntityIdSnapshot {
        slot: 2,
        generation: 1,
    });
    assert_hash_diff(m, "primary_target")?;
    // launch (change z to preserve flight_ticks and arc_peak)
    let mut m = base_snap.clone();
    m.projectiles.projectiles[0].launch.z = 123;
    assert_hash_diff(m, "launch")?;
    // target (change z to preserve flight_ticks and arc_peak)
    let mut m = base_snap.clone();
    m.projectiles.projectiles[0].target.z = 456;
    assert_hash_diff(m, "target")?;
    // elapsed_ticks
    let mut m = base_snap.clone();
    m.projectiles.projectiles[0].elapsed_ticks = 1;
    assert_hash_diff(m, "elapsed_ticks")?;
    // veterancy_level
    let mut m = base_snap.clone();
    m.projectiles.projectiles[0].veterancy_level = 3;
    assert_hash_diff(m, "veterancy_level")?;
    // has_type_bonus
    let mut m = base_snap.clone();
    m.projectiles.projectiles[0].has_type_bonus = true;
    assert_hash_diff(m, "has_type_bonus")?;

    // Corrupt projectile snapshot rejected by World::from_snapshot.
    let mut corrupt = base_snap;
    corrupt.projectiles.projectiles[0].elapsed_ticks = 3;
    assert!(World::from_snapshot(&corrupt).is_err());
    Ok(())
}

#[test]
fn world_canonical_hash_exact_bytes_with_projectile() -> Result<(), String> {
    let rng_state = LogicRng::from_seed(42).state();

    // 1. Empty world: 138 bytes.
    let mut expected_empty = Vec::new();
    expected_empty.extend_from_slice(&[0, 0, 0, 0]); // arena slots
    expected_empty.extend_from_slice(&[0, 0, 0, 0]); // arena free_list
    expected_empty.extend_from_slice(&[0, 0, 0, 0]); // components
    expected_empty.extend_from_slice(&[0, 0, 0, 0]); // motions
    expected_empty.extend_from_slice(&[0, 0, 0, 0]); // physics
    expected_empty.extend_from_slice(&[0, 0, 0, 0]); // weapons
    expected_empty.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]); // projectiles
    expected_empty.extend_from_slice(&[0, 0, 0, 0]); // turrets
    expected_empty.extend_from_slice(&[0, 0, 0, 0]); // brains
    expected_empty.extend_from_slice(&[0, 0, 0, 0]); // lifecycles
    expected_empty.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]); // debris
    expected_empty.extend_from_slice(&[0, 0, 0, 0]); // death_events
    expected_empty.extend_from_slice(&[0, 0, 0, 0]); // vision
    expected_empty.extend_from_slice(&[0_u8; 12]); // shroud dims
    expected_empty.extend_from_slice(&[30, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]); // shroud persist + next_id
    expected_empty.extend_from_slice(&[0_u8; 20]); // shroud vecs
    expected_empty.extend_from_slice(&[0, 0, 0, 0]); // partition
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
        World::new(42, 2, 100).hash_state(),
        xxhash64(0x4C43_2026_0001_0001, &expected_empty)
    );

    // 2. One entity + one active projectile (source=Some(id0), primary_target=None): 284 bytes.
    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let id0 = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        pt(0, 0, 0),
        (0, 7),
        (100, ArmorId::ArmorDefault),
    )?;
    let mut projectiles = ProjectileStore::new();
    let _ = projectiles
        .spawn(&ProjectileSpawnParams {
            weapon: WeaponKind::WepCoalitionCannon,
            source: Some(id0),
            primary_target: None,
            launch: pt(0, 0, 0),
            target: pt(2_752_512, 0, 0),
            attacker_mods: AttackerModifiers {
                veterancy_level: 2,
                has_type_bonus: true,
            },
        })
        .map_err(|e| e.to_string())?;
    let mut snap = World::new(42, 2, 100).to_snapshot();
    snap.entities = arena.to_snapshot();
    snap.components = components.to_snapshot();
    snap.motions = lc_sim::MotionColumns::new().to_snapshot(&arena);
    snap.physics = lc_sim::PhysicsColumns::new().to_snapshot(&arena);
    snap.weapons = lc_sim::WeaponColumns::new().to_snapshot(&arena);
    snap.projectiles = projectiles.to_snapshot();
    snap.turrets = lc_sim::TurretColumns::new().to_snapshot(&arena);
    snap.brains = lc_sim::BrainColumns::new().to_snapshot(&arena);
    snap.lifecycles = lc_sim::LifecycleColumns::new().to_snapshot(&arena);
    snap.vision = lc_sim::VisionColumns::new().to_snapshot(&arena);
    snap.shroud = lc_sim::ShroudGrid::empty().to_snapshot();
    snap.partition = partition.to_snapshot();
    let world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;

    let mut expected = Vec::new();
    // Arena: 1 alive slot (gen 1, alive 1), empty free list.
    expected.extend_from_slice(&[1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0]);
    // Components: 1 present slot (pos 0,0,0, yaw 0, owner 0, template 7, HP 100/100 ArmorDefault).
    expected.extend_from_slice(&[1, 0, 0, 0, 1]);
    expected.extend_from_slice(&[0_u8; 14]); // x, y, z, yaw
    expected.extend_from_slice(&[0, 0, 0, 0]); // owner 0
    expected.extend_from_slice(&[7, 0]); // template 7
    expected.extend_from_slice(&[0, 0, 100, 0]); // current_hp
    expected.extend_from_slice(&[0, 0, 100, 0]); // prev_hp
    expected.extend_from_slice(&[0, 0, 100, 0]); // max_hp
    expected.extend_from_slice(&[0, 0, 0]); // armor, state, eff_dead
    expected.extend_from_slice(&[0_u8; 24]); // tick, cb, death
    // Motions, physics, weapons: 1 slot absent each.
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    // Projectile store: 12B header + 58B record.
    expected.extend_from_slice(&[2, 0, 0, 0, 0, 0, 0, 0]); // next_id 2
    expected.extend_from_slice(&[1, 0, 0, 0]); // len 1
    expected.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0]); // id 1
    expected.push(WeaponKind::WepCoalitionCannon.code());
    expected.push(ProjectileKind::TankShell.code());
    expected.extend_from_slice(&[1, 0, 0, 0, 0, 1, 0, 0, 0]); // source Some(0:1)
    expected.push(0); // primary_target None
    expected.extend_from_slice(&[0_u8; 12]); // launch (0,0,0)
    expected.extend_from_slice(&2_752_512_i32.to_le_bytes()); // target x
    expected.extend_from_slice(&[0_u8; 8]); // target y, z
    expected.extend_from_slice(&PROJECTILE_MIN_ARC_PEAK_RAW.to_le_bytes()); // arc_peak 786_432
    expected.extend_from_slice(&0_u32.to_le_bytes()); // elapsed_ticks 0
    expected.extend_from_slice(&3_u32.to_le_bytes()); // flight_ticks 3
    expected.push(2); // veterancy_level
    expected.push(1); // has_type_bonus
    // Turrets: 1 slot absent.
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    // Brains: 1 slot absent.
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    // Lifecycles: 1 slot absent.
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    // Debris: empty (next_id 1, len 0).
    expected.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // Death events: empty.
    expected.extend_from_slice(&[0, 0, 0, 0]);
    // Vision: 1 slot absent.
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    // Shroud: empty (44B).
    expected.extend_from_slice(&[0_u8; 12]);
    expected.extend_from_slice(&[30, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
    expected.extend_from_slice(&[0_u8; 20]);
    // Partition: 1 cell (0,0) with entity 0:1.
    expected.extend_from_slice(&[1, 0, 0, 0]);
    expected.extend_from_slice(&[0_u8; 8]);
    expected.extend_from_slice(&[1, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0, 0, 0, 1, 0, 0, 0]);
    // Empty path_grid and pathfinder.
    expected.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // Scalar fields.
    expected.extend_from_slice(&[0_u8; 8]);
    expected.extend_from_slice(&42_u64.to_le_bytes());
    for word in rng_state {
        expected.extend_from_slice(&word.to_le_bytes());
    }
    expected.extend_from_slice(&[2, 0, 0, 0, 100, 0, 0, 0, 100, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    expected.extend_from_slice(&[0_u8; 8]);
    expected.extend_from_slice(&[0_u8; 8]);
    assert_eq!(expected.len(), 364);
    assert_eq!(
        world.hash_state(),
        xxhash64(0x4C43_2026_0001_0001, &expected)
    );
    Ok(())
}

#[test]
fn world_step_tick_phase8_projectile_flight_detonation_and_self_exclusion() -> Result<(), String> {
    let (snap, [shooter, enemy, ally, bystander]) = build_combat_world_snapshot(0)?;
    let mut world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    let pid = ProjectileId::from_raw(1).ok_or_else(|| "invalid projectile id".to_string())?;

    // Tick 0 -> 1: in flight at exact parabolic position, no damage yet.
    world.step_tick();
    assert_eq!(world.tick(), 1);
    assert_eq!(
        world
            .projectiles()
            .get(pid)
            .map(ActiveProjectile::elapsed_ticks),
        Some(1)
    );
    assert_eq!(
        world.projectiles().get(pid).map(ActiveProjectile::position),
        Some(pt(917_504, 0, 699_051))
    );
    for id in [shooter, enemy, ally, bystander] {
        assert_eq!(
            world.entity_health(id).map(|h| h.current_hp().to_raw()),
            Some(32_768_000)
        );
    }

    // Tick 1 -> 2: still in flight, symmetric z peak height.
    world.step_tick();
    assert_eq!(world.tick(), 2);
    assert_eq!(
        world
            .projectiles()
            .get(pid)
            .map(ActiveProjectile::elapsed_ticks),
        Some(2)
    );
    assert_eq!(
        world.projectiles().get(pid).map(ActiveProjectile::position),
        Some(pt(1_835_008, 0, 699_051))
    );
    for id in [shooter, enemy, ally, bystander] {
        assert_eq!(
            world.entity_health(id).map(|h| h.current_hp().to_raw()),
            Some(32_768_000)
        );
    }

    // Tick 2 -> 3: detonation at self.tick == 2; hard-step AoE splash with self-exclusion.
    // WepCoalitionCannon: 68 AP damage, radius 8u.
    // enemy (ArmorVehicleHeavy, AP mult 55_706): 68 * 55_706 = 3_788_008 -> 28_979_992 HP.
    // ally (ArmorInfantry, AP mult 22_938): 68 * 22_938 = 1_559_784 -> 31_208_216 HP.
    world.step_tick();
    assert_eq!(world.tick(), 3);
    assert!(world.projectiles().is_empty());
    assert_eq!(
        world
            .entity_health(enemy)
            .map(|h| (h.current_hp().to_raw(), h.last_damage_tick())),
        Some((28_979_992, 2))
    );
    assert_eq!(
        world
            .entity_health(ally)
            .map(|h| (h.current_hp().to_raw(), h.last_damage_tick())),
        Some((31_208_216, 2))
    );
    assert_eq!(
        world
            .entity_health(shooter)
            .map(|h| (h.current_hp().to_raw(), h.last_damage_tick())),
        Some((32_768_000, 0))
    );
    assert_eq!(
        world
            .entity_health(bystander)
            .map(|h| (h.current_hp().to_raw(), h.last_damage_tick())),
        Some((32_768_000, 0))
    );
    Ok(())
}

#[test]
fn world_mid_flight_snapshot_continuation_parity_and_u64_max_tick() -> Result<(), String> {
    let (snap, _ids) = build_combat_world_snapshot(0)?;
    let mut continuous = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    continuous.step_tick();

    let mid_json = serde_json::to_vec(&continuous.to_snapshot()).map_err(|e| e.to_string())?;
    let mid_snap: WorldSnapshot = serde_json::from_slice(&mid_json).map_err(|e| e.to_string())?;
    let mut resumed = World::from_snapshot(&mid_snap).map_err(|e| e.to_string())?;
    assert_eq!(continuous.hash_state(), resumed.hash_state());

    // Step through remaining flight, detonation, and 20 post-detonation ticks.
    for t in 0..22_u32 {
        continuous.step_tick();
        resumed.step_tick();
        assert_eq!(
            continuous.hash_state(),
            resumed.hash_state(),
            "post-snapshot divergence at step {t}"
        );
    }

    // Wrap across u64::MAX - 1 -> u64::MAX -> 0 -> 1; detonation runs at self.tick == 0.
    let (wrap_snap, [_shooter, enemy, ally, _bystander]) =
        build_combat_world_snapshot(u64::MAX - 1)?;
    let mut wrap_world = World::from_snapshot(&wrap_snap).map_err(|e| e.to_string())?;
    wrap_world.step_tick();
    assert_eq!(wrap_world.tick(), u64::MAX);
    assert_eq!(wrap_world.projectiles().len(), 1);
    wrap_world.step_tick();
    assert_eq!(wrap_world.tick(), 0);
    assert_eq!(wrap_world.projectiles().len(), 1);
    wrap_world.step_tick();
    assert_eq!(wrap_world.tick(), 1);
    assert!(wrap_world.projectiles().is_empty());
    assert_eq!(
        wrap_world
            .entity_health(enemy)
            .map(|h| (h.current_hp().to_raw(), h.last_damage_tick())),
        Some((28_979_992, 0))
    );
    assert_eq!(
        wrap_world
            .entity_health(ally)
            .map(|h| (h.current_hp().to_raw(), h.last_damage_tick())),
        Some((31_208_216, 0))
    );
    Ok(())
}
