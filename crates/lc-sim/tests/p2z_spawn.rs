// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for `INC-P2-Z`: template-based entity spawning.

use lc_data::{
    FxListId, LocomotorId, LocomotorsTable, MapData, ObjectsTable, WeaponId, WeaponsTable,
};
use lc_math::{Angle, Fixed, FixedVec2};
use lc_sim::{
    ArmorId, BrainOrder, DeathFxKind, EntityId, EntityTransform, LocomotorKind,
    SNAPSHOT_FORMAT_VERSION, SimCommand, SpawnError, WeaponKind, WeaponSlotIndex, World,
    WorldSnapshot, partition_cell_of,
};

fn fixture_tables() -> Result<(ObjectsTable, WeaponsTable, LocomotorsTable), String> {
    let objects = serde_json::from_str::<ObjectsTable>(include_str!(
        "../../lc-data/tests/fixtures/data/objects.data"
    ))
    .map_err(|e| e.to_string())?;
    let weapons = serde_json::from_str::<WeaponsTable>(include_str!(
        "../../lc-data/tests/fixtures/data/weapons.data"
    ))
    .map_err(|e| e.to_string())?;
    let locomotors = serde_json::from_str::<LocomotorsTable>(include_str!(
        "../../lc-data/tests/fixtures/data/locomotors.data"
    ))
    .map_err(|e| e.to_string())?;
    Ok((objects, weapons, locomotors))
}

fn load_dustbowl() -> Result<MapData, String> {
    serde_json::from_str::<MapData>(include_str!(
        "../../lc-data/tests/fixtures/data/maps/dustbowl_valley.data"
    ))
    .map_err(|e| e.to_string())
}

fn transform_at(x: i32, y: i32, yaw: u16) -> EntityTransform {
    EntityTransform::new(
        FixedVec2::new(Fixed::from_int(x), Fixed::from_int(y)),
        Fixed::ZERO,
        Angle::from_raw(yaw),
    )
}

fn expect_spawn_error(
    world: &mut World,
    objects: &ObjectsTable,
    weapons: &WeaponsTable,
    locomotors: &LocomotorsTable,
    template_name: &str,
    owner: u32,
    expected: SpawnError,
) -> Result<(), String> {
    let snapshot_before = world.to_snapshot();
    let hash_before = world.hash_state();
    let alive_before = world.alive_entity_count();
    let result = world.spawn_from_template(
        objects,
        weapons,
        locomotors,
        template_name,
        owner,
        transform_at(100, 100, 0),
    );
    assert_eq!(result.err(), Some(expected));
    assert_eq!(world.to_snapshot(), snapshot_before);
    assert_eq!(world.hash_state(), hash_before);
    assert_eq!(world.alive_entity_count(), alive_before);
    Ok(())
}

#[test]
fn spawn_template_attaches_components_snapshot_and_continuation_parity() -> Result<(), String> {
    assert_eq!(SNAPSHOT_FORMAT_VERSION, 12);
    let (objects, weapons, locomotors) = fixture_tables()?;
    let map = load_dustbowl()?;
    let mut world = World::from_map(42, 2, 10_000, &map).map_err(|e| e.to_string())?;
    let trooper = world
        .spawn_from_template(
            &objects,
            &weapons,
            &locomotors,
            "CoalitionAssaultTrooper",
            0,
            transform_at(700, 700, 0),
        )
        .map_err(|e| e.to_string())?;
    let hq = world
        .spawn_from_template(
            &objects,
            &weapons,
            &locomotors,
            "CoalitionCommandHQ",
            0,
            transform_at(1300, 1300, 0),
        )
        .map_err(|e| e.to_string())?;
    let dock = world
        .spawn_from_template(
            &objects,
            &weapons,
            &locomotors,
            "SupplyDock",
            1,
            transform_at(200, 200, 0),
        )
        .map_err(|e| e.to_string())?;

    assert_eq!(trooper, EntityId::new(0, 1));
    assert_eq!(hq, EntityId::new(1, 1));
    assert_eq!(dock, EntityId::new(2, 1));
    assert_eq!(world.alive_entity_count(), 3);
    assert_eq!(world.entity_template_index(trooper), Some(7));
    assert_eq!(world.entity_template_index(hq), Some(9));
    assert_eq!(world.entity_template_index(dock), Some(61));
    assert_eq!(world.entity_owner(trooper), Some(0));
    assert_eq!(world.entity_owner(hq), Some(0));
    assert_eq!(world.entity_owner(dock), Some(1));
    assert_eq!(
        world.entity_health(trooper).map(|h| h.max_hp().to_raw()),
        Some(7_864_320)
    );
    assert_eq!(
        world.entity_health(trooper).map(|h| h.armor_id()),
        Some(ArmorId::ArmorInfantry)
    );
    assert_eq!(
        world.entity_health(hq).map(|h| h.max_hp().to_raw()),
        Some(209_715_200)
    );
    assert_eq!(
        world.entity_health(hq).map(|h| h.armor_id()),
        Some(ArmorId::ArmorCommandCenter)
    );
    assert_eq!(
        world.entity_health(dock).map(|h| h.max_hp().to_raw()),
        Some(327_680_000)
    );
    assert_eq!(
        world.entity_health(dock).map(|h| h.armor_id()),
        Some(ArmorId::ArmorStructure)
    );

    assert_eq!(
        world.entity_motion(trooper).map(|m| m.locomotor()),
        Some(LocomotorKind::Infantry)
    );
    assert!(world.entity_motion(hq).is_none());
    assert!(world.entity_motion(dock).is_none());
    assert_eq!(
        world
            .entity_physics(trooper)
            .map(|p| p.config().mass.to_raw()),
        Some(655_360)
    );
    assert!(world.entity_physics(hq).is_none());
    assert!(world.entity_physics(dock).is_none());
    assert_eq!(
        world
            .entity_weapons(trooper)
            .and_then(|w| w.slot(WeaponSlotIndex::Primary))
            .map(|s| s.weapon()),
        Some(WeaponKind::WepCoalitionRifle)
    );
    assert!(world.entity_weapons(hq).is_none());
    assert!(world.entity_weapons(dock).is_none());
    assert!(world.entity_turret(trooper).is_none());
    assert!(world.entity_turret(hq).is_none());
    assert!(world.entity_turret(dock).is_none());
    assert!(world.entity_brain(trooper).is_some());
    assert!(world.entity_brain(hq).is_none());
    assert!(world.entity_brain(dock).is_none());
    assert!(world.entity_lifecycle(trooper).is_some());
    assert!(world.entity_lifecycle(hq).is_some());
    assert!(world.entity_lifecycle(dock).is_none());
    assert!(world.entity_vision(trooper).is_some());
    assert!(world.entity_vision(hq).is_some());
    assert!(world.entity_vision(dock).is_none());

    for id in [trooper, hq, dock] {
        let transform = *world
            .entity_transform(id)
            .ok_or_else(|| format!("missing transform for {id}"))?;
        assert_eq!(
            world.partition().cell_of(id),
            Some(partition_cell_of(transform.position()))
        );
    }

    let snapshot = world.to_snapshot();
    assert_eq!(snapshot.entities.slots.len(), 3);
    assert_eq!(snapshot.components.slots.len(), 3);
    assert_eq!(snapshot.motions.slots.len(), 3);
    assert_eq!(snapshot.physics.slots.len(), 3);
    assert_eq!(snapshot.weapons.slots.len(), 3);
    assert_eq!(snapshot.turrets.slots.len(), 3);
    assert_eq!(snapshot.brains.slots.len(), 3);
    assert_eq!(snapshot.lifecycles.slots.len(), 3);
    assert_eq!(snapshot.vision.slots.len(), 3);
    let mut restored = World::from_snapshot(&snapshot).map_err(|e| e.to_string())?;
    assert_eq!(restored.hash_state(), world.hash_state());
    let json = serde_json::to_string(&snapshot).map_err(|e| e.to_string())?;
    let parsed: WorldSnapshot = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    let restored_from_json = World::from_snapshot(&parsed).map_err(|e| e.to_string())?;
    assert_eq!(restored_from_json.hash_state(), world.hash_state());

    let empty = World::from_map(42, 2, 10_000, &map).map_err(|e| e.to_string())?;
    assert_ne!(world.hash_state(), empty.hash_state());
    let mut twin = World::from_map(42, 2, 10_000, &map).map_err(|e| e.to_string())?;
    let _ = twin
        .spawn_from_template(
            &objects,
            &weapons,
            &locomotors,
            "CoalitionAssaultTrooper",
            0,
            transform_at(701, 700, 0),
        )
        .map_err(|e| e.to_string())?;
    let _ = twin
        .spawn_from_template(
            &objects,
            &weapons,
            &locomotors,
            "CoalitionCommandHQ",
            0,
            transform_at(1300, 1300, 0),
        )
        .map_err(|e| e.to_string())?;
    let _ = twin
        .spawn_from_template(
            &objects,
            &weapons,
            &locomotors,
            "SupplyDock",
            1,
            transform_at(200, 200, 0),
        )
        .map_err(|e| e.to_string())?;
    assert_ne!(world.hash_state(), twin.hash_state());

    for tick in 0..20_u32 {
        world.step_tick();
        restored.step_tick();
        assert_eq!(
            world.hash_state(),
            restored.hash_state(),
            "diverged at continuation tick {tick}"
        );
    }
    Ok(())
}

#[test]
fn spawn_invalid_requests_are_atomic() -> Result<(), String> {
    let (objects, weapons, locomotors) = fixture_tables()?;
    let mut world = World::new(42, 2, 100);
    expect_spawn_error(
        &mut world,
        &objects,
        &weapons,
        &locomotors,
        "CoalitionAssaultTrooper",
        2,
        SpawnError::InvalidOwner,
    )?;
    expect_spawn_error(
        &mut world,
        &objects,
        &weapons,
        &locomotors,
        "NoSuchTemplate",
        0,
        SpawnError::TemplateNotFound,
    )?;

    let mut bad = objects.clone();
    bad.objects
        .get_mut("CoalitionAssaultTrooper")
        .ok_or("fixture trooper missing")?
        .armor = None;
    expect_spawn_error(
        &mut world,
        &bad,
        &weapons,
        &locomotors,
        "CoalitionAssaultTrooper",
        0,
        SpawnError::MissingArmor,
    )?;

    let mut bad = objects.clone();
    bad.objects
        .get_mut("CoalitionAssaultTrooper")
        .ok_or("fixture trooper missing")?
        .weapon_slots
        .insert("PRIMARY".to_string(), WeaponId::new("Wep_Unknown"));
    expect_spawn_error(
        &mut world,
        &bad,
        &weapons,
        &locomotors,
        "CoalitionAssaultTrooper",
        0,
        SpawnError::UnknownWeapon,
    )?;

    let mut bad = objects.clone();
    bad.objects
        .get_mut("CoalitionAssaultTrooper")
        .ok_or("fixture trooper missing")?
        .max_health = "0".to_string();
    expect_spawn_error(
        &mut world,
        &bad,
        &weapons,
        &locomotors,
        "CoalitionAssaultTrooper",
        0,
        SpawnError::InvalidHealth,
    )?;

    let mut bad = objects.clone();
    bad.objects
        .get_mut("CoalitionAssaultTrooper")
        .ok_or("fixture trooper missing")?
        .locomotor = Some(LocomotorId::new("LocoUnknown"));
    expect_spawn_error(
        &mut world,
        &bad,
        &weapons,
        &locomotors,
        "CoalitionAssaultTrooper",
        0,
        SpawnError::UnknownLocomotor,
    )?;

    let mut bad = objects.clone();
    bad.objects
        .get_mut("CoalitionAssaultTrooper")
        .ok_or("fixture trooper missing")?
        .physics_mass = Some("0".to_string());
    expect_spawn_error(
        &mut world,
        &bad,
        &weapons,
        &locomotors,
        "CoalitionAssaultTrooper",
        0,
        SpawnError::InvalidPhysicsMass,
    )?;

    let mut bad = objects.clone();
    bad.objects
        .get_mut("CoalitionAssaultTrooper")
        .ok_or("fixture trooper missing")?
        .vision_range = "abc".to_string();
    expect_spawn_error(
        &mut world,
        &bad,
        &weapons,
        &locomotors,
        "CoalitionAssaultTrooper",
        0,
        SpawnError::InvalidVision,
    )?;

    let mut bad = objects.clone();
    bad.objects
        .get_mut("CoalitionAssaultTrooper")
        .ok_or("fixture trooper missing")?
        .death_fx = Some(FxListId::new("FX_Unknown"));
    expect_spawn_error(
        &mut world,
        &bad,
        &weapons,
        &locomotors,
        "CoalitionAssaultTrooper",
        0,
        SpawnError::InvalidLifecycle,
    )?;

    let mut zero_players = World::new(42, 0, 0);
    expect_spawn_error(
        &mut zero_players,
        &objects,
        &weapons,
        &locomotors,
        "CoalitionAssaultTrooper",
        0,
        SpawnError::InvalidOwner,
    )?;

    let hash_before = world.hash_state();
    let id = world
        .spawn_from_template(
            &objects,
            &weapons,
            &locomotors,
            "CoalitionAssaultTrooper",
            0,
            transform_at(100, 100, 0),
        )
        .map_err(|e| e.to_string())?;
    assert_eq!(id, EntityId::new(0, 1));
    assert_eq!(world.alive_entity_count(), 1);
    assert_ne!(world.hash_state(), hash_before);
    assert!(World::from_snapshot(&world.to_snapshot()).is_ok());
    Ok(())
}

#[test]
fn spawned_unit_moves_on_map_and_snapshot_continuation_parity() -> Result<(), String> {
    let (objects, weapons, locomotors) = fixture_tables()?;
    let map = load_dustbowl()?;
    let mut world = World::from_map(42, 2, 10_000, &map).map_err(|e| e.to_string())?;
    let id = world
        .spawn_from_template(
            &objects,
            &weapons,
            &locomotors,
            "CoalitionAssaultTrooper",
            0,
            transform_at(700, 700, 0),
        )
        .map_err(|e| e.to_string())?;
    let target = FixedVec2::new(Fixed::from_int(760), Fixed::from_int(700));
    assert!(world.enqueue_command(SimCommand::order_move(0, vec![id], target)));
    for _ in 0..8 {
        world.step_tick();
    }
    let transform = *world
        .entity_transform(id)
        .ok_or("spawned trooper transform missing")?;
    assert!(transform.position().x > Fixed::from_int(700));
    assert_eq!(
        world.partition().cell_of(id),
        Some(partition_cell_of(transform.position()))
    );
    assert!(
        world
            .entity_motion(id)
            .ok_or("spawned trooper motion missing")?
            .current_speed()
            > Fixed::ZERO
    );
    assert_eq!(
        world.entity_brain(id).map(|b| b.order()),
        Some(BrainOrder::MoveTo(target))
    );

    let snapshot = world.to_snapshot();
    let mut restored = World::from_snapshot(&snapshot).map_err(|e| e.to_string())?;
    for tick in 0..20_u32 {
        world.step_tick();
        restored.step_tick();
        assert_eq!(
            world.hash_state(),
            restored.hash_state(),
            "diverged at tick {tick}"
        );
    }
    Ok(())
}

#[test]
fn spawned_tank_fires_kills_enemy_records_death_and_reuses_slot() -> Result<(), String> {
    assert_eq!(SNAPSHOT_FORMAT_VERSION, 12);
    let (objects, weapons, locomotors) = fixture_tables()?;
    let map = load_dustbowl()?;
    let mut world = World::from_map(42, 2, 10_000, &map).map_err(|e| e.to_string())?;
    let attacker = world
        .spawn_from_template(
            &objects,
            &weapons,
            &locomotors,
            "CoalitionMBT",
            0,
            transform_at(800, 800, 0),
        )
        .map_err(|e| e.to_string())?;
    let target = world
        .spawn_from_template(
            &objects,
            &weapons,
            &locomotors,
            "InsurgentMilitia",
            1,
            transform_at(880, 800, 0),
        )
        .map_err(|e| e.to_string())?;
    assert_eq!(attacker, EntityId::new(0, 1));
    assert_eq!(target, EntityId::new(1, 1));

    let mut died = false;
    for _ in 0..600 {
        world.step_tick();
        if !world.entity_is_alive(target) {
            died = true;
            break;
        }
    }
    assert!(
        died,
        "spawned tank did not kill spawn target within 600 ticks"
    );
    assert!(world.entity_is_alive(attacker));
    assert_eq!(world.alive_entity_count(), 1);
    assert_eq!(world.partition().len(), 1);
    let events = world.last_tick_death_events();
    assert_eq!(events.len(), 1);
    let event = &events[0];
    assert_eq!(event.entity_id, target);
    assert_eq!(event.owner, 1);
    assert_eq!(event.template_index, 41);
    assert_eq!(
        event.position,
        FixedVec2::new(Fixed::from_int(880), Fixed::from_int(800))
    );
    assert_eq!(event.altitude, Fixed::ZERO);
    assert_eq!(event.death_fx, Some(DeathFxKind::BulletHit));
    assert_eq!(event.death_ocl, None);
    assert_eq!(event.tick.wrapping_add(1), world.tick());

    let reused = world
        .spawn_from_template(
            &objects,
            &weapons,
            &locomotors,
            "CoalitionAssaultTrooper",
            0,
            transform_at(700, 700, 0),
        )
        .map_err(|e| e.to_string())?;
    assert_eq!(reused, EntityId::new(1, 2));
    assert!(!world.entity_is_alive(target));
    assert!(world.entity_is_alive(reused));
    assert_eq!(world.alive_entity_count(), 2);
    assert_eq!(world.partition().len(), 2);
    assert_eq!(world.entity_template_index(reused), Some(7));
    assert_eq!(
        world.entity_health(reused).map(|h| h.max_hp().to_raw()),
        Some(7_864_320)
    );
    assert_eq!(
        world.entity_motion(reused).map(|m| m.locomotor()),
        Some(LocomotorKind::Infantry)
    );
    assert!(world.entity_brain(reused).is_some());
    assert!(world.entity_lifecycle(reused).is_some());
    assert!(world.entity_vision(reused).is_some());
    let restored = World::from_snapshot(&world.to_snapshot()).map_err(|e| e.to_string())?;
    assert_eq!(restored.hash_state(), world.hash_state());
    Ok(())
}

#[test]
fn spawned_lifetime_expires_and_static_vision_and_brain_attach() -> Result<(), String> {
    let (mut objects, weapons, locomotors) = fixture_tables()?;
    objects
        .objects
        .get_mut("CoalitionAssaultTrooper")
        .ok_or("fixture trooper missing")?
        .lifetime_ticks = Some(3);
    let mut world = World::new(42, 2, 100);
    let temp = world
        .spawn_from_template(
            &objects,
            &weapons,
            &locomotors,
            "CoalitionAssaultTrooper",
            0,
            transform_at(100, 100, 0),
        )
        .map_err(|e| e.to_string())?;
    let lifecycle_ticks = |world: &World| -> Option<u32> {
        world
            .entity_lifecycle(temp)
            .and_then(|lifecycle| lifecycle.lifetime_ticks())
    };
    assert_eq!(lifecycle_ticks(&world), Some(3));
    world.step_tick();
    assert!(world.entity_is_alive(temp));
    assert_eq!(lifecycle_ticks(&world), Some(2));
    world.step_tick();
    assert!(world.entity_is_alive(temp));
    assert_eq!(lifecycle_ticks(&world), Some(1));
    world.step_tick();
    assert!(!world.entity_is_alive(temp));
    assert_eq!(world.alive_entity_count(), 0);
    assert_eq!(world.partition().len(), 0);

    let (objects, weapons, locomotors) = fixture_tables()?;
    let map = load_dustbowl()?;
    let mut world = World::from_map(42, 2, 10_000, &map).map_err(|e| e.to_string())?;
    let hq_pos = FixedVec2::new(Fixed::from_int(800), Fixed::from_int(800));
    let dock_pos = FixedVec2::new(Fixed::from_int(1400), Fixed::from_int(1400));
    let hq = world
        .spawn_from_template(
            &objects,
            &weapons,
            &locomotors,
            "CoalitionCommandHQ",
            0,
            transform_at(800, 800, 0),
        )
        .map_err(|e| e.to_string())?;
    let dock = world
        .spawn_from_template(
            &objects,
            &weapons,
            &locomotors,
            "SupplyDock",
            0,
            transform_at(1400, 1400, 0),
        )
        .map_err(|e| e.to_string())?;
    let firebase = world
        .spawn_from_template(
            &objects,
            &weapons,
            &locomotors,
            "CoalitionFireBase",
            0,
            transform_at(400, 800, 0),
        )
        .map_err(|e| e.to_string())?;

    assert!(!world.shroud().is_position_clear(0, hq_pos));
    assert!(world.entity_lifecycle(hq).is_some());
    assert!(world.entity_brain(hq).is_none());
    assert!(world.entity_motion(hq).is_none());
    assert_eq!(
        world
            .entity_vision(hq)
            .map(|v| v.config().shroud_clearing_range.to_raw()),
        Some(27_525_120)
    );
    assert!(world.entity_lifecycle(dock).is_none());
    assert!(world.entity_vision(dock).is_none());
    assert!(world.entity_brain(dock).is_none());
    assert_eq!(
        world
            .entity_vision(firebase)
            .map(|v| v.config().shroud_clearing_range.to_raw()),
        Some(20_971_520)
    );
    let brain = world
        .entity_brain(firebase)
        .ok_or("firebase brain missing")?;
    assert_eq!(brain.config().vision_range.to_raw(), 19_660_800);
    assert_eq!(brain.config().guard_range.to_raw(), 14_417_920);
    assert!(!brain.config().can_move);
    assert!(brain.config().auto_acquire);
    assert_eq!(brain.config().weapon_slot, WeaponSlotIndex::Primary);
    assert_eq!(brain.order(), BrainOrder::Idle);
    assert!(world.entity_turret(firebase).is_some());
    assert!(world.entity_motion(firebase).is_none());
    assert!(world.entity_physics(firebase).is_none());
    assert_eq!(
        world
            .entity_weapons(firebase)
            .and_then(|w| w.slot(WeaponSlotIndex::Primary))
            .map(|s| s.weapon()),
        Some(WeaponKind::WepCoalitionFb)
    );

    world.step_tick();
    assert!(world.shroud().is_position_clear(0, hq_pos));
    assert!(!world.shroud().is_position_clear(0, dock_pos));
    let restored = World::from_snapshot(&world.to_snapshot()).map_err(|e| e.to_string())?;
    assert_eq!(restored.hash_state(), world.hash_state());
    Ok(())
}
