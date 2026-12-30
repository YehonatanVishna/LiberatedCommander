// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for `INC-P2-H` (weapon catalog, weapon columns, world phase 8).

use lc_math::{Angle, Fixed, FixedVec2, LogicRng, xxhash64};
use lc_sim::{
    ArmorId, BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION, BrainColumnsSnapshot,
    DEFAULT_UNLOOK_PERSIST_TICKS, DamageableState, ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION,
    EntityArena, EntityColumns, EntityColumnsSnapshot, EntityId, EntityTransform,
    LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION, LifecycleColumnsSnapshot,
    MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION, MotionColumns, MotionColumnsSnapshot,
    PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, PartitionGrid, PhysicsColumns, PhysicsColumnsSnapshot,
    SHROUD_GRID_SNAPSHOT_FORMAT_VERSION, SNAPSHOT_FORMAT_VERSION, ShroudGridSnapshot, SimCommand,
    TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION, TurretColumnsSnapshot,
    VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION, VisionColumnsSnapshot,
    WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION, WeaponColumns, WeaponColumnsSnapshot,
    WeaponEntitySlotSnapshot, WeaponKind, WeaponSetState, WeaponSlotIndex, WeaponSlotState,
    WeaponSlotStateSnapshot, World, WorldSnapshot,
};

fn health_full() -> Result<DamageableState, String> {
    DamageableState::new(
        Fixed::from_int(100),
        Fixed::from_int(100),
        ArmorId::ArmorDefault,
    )
    .map_err(|e| e.to_string())
}

fn spawn_origin(arena: &mut EntityArena, columns: &mut EntityColumns) -> Result<EntityId, String> {
    let health = health_full()?;
    columns
        .spawn(
            arena,
            EntityTransform::new(FixedVec2::ZERO, Fixed::ZERO, Angle::ZERO),
            0,
            0,
            health,
        )
        .map_err(|e| e.to_string())
}

fn apply_weapon_world(
    snap: &mut WorldSnapshot,
    arena: &EntityArena,
    columns: &EntityColumns,
    grid: &PartitionGrid,
    motions: &MotionColumns,
    physics: &PhysicsColumns,
    weapons: &WeaponColumns,
) {
    snap.entities = arena.to_snapshot();
    snap.components = columns.to_snapshot();
    snap.motions = motions.to_snapshot(arena);
    snap.physics = physics.to_snapshot(arena);
    snap.weapons = weapons.to_snapshot(arena);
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

fn rifle_world_fixture() -> Result<(WorldSnapshot, EntityId, WeaponSetState), String> {
    let mut arena = EntityArena::new();
    let mut columns = EntityColumns::new();
    let id = spawn_origin(&mut arena, &mut columns)?;
    if id != EntityId::new(0, 1) {
        return Err(format!("unexpected fixture entity id {id}"));
    }
    let mut grid = PartitionGrid::new();
    grid.insert(id, FixedVec2::ZERO)
        .map_err(|e| e.to_string())?;
    let motions = MotionColumns::new();
    let physics = PhysicsColumns::new();
    let slot = WeaponSlotState::from_parts(WeaponKind::WepCoalitionRifle, 5, 7, false)
        .map_err(|e| e.to_string())?;
    let set = WeaponSetState::from_slots([Some(slot), None, None]).map_err(|e| e.to_string())?;
    let mut weapons = WeaponColumns::new();
    weapons
        .attach(&arena, id, set.clone())
        .map_err(|e| e.to_string())?;
    let mut snap = World::new(42, 2, 100).to_snapshot();
    apply_weapon_world(
        &mut snap, &arena, &columns, &grid, &motions, &physics, &weapons,
    );
    Ok((snap, id, set))
}

fn weapon_entry_mut(
    snap: &mut WeaponColumnsSnapshot,
) -> Result<&mut WeaponEntitySlotSnapshot, String> {
    match snap.slots.get_mut(0) {
        Some(Some(entry)) => Ok(entry),
        _ => Err("weapon slot 0 missing".to_string()),
    }
}

fn primary_mut(snap: &mut WeaponColumnsSnapshot) -> Result<&mut WeaponSlotStateSnapshot, String> {
    match weapon_entry_mut(snap)?.primary.as_mut() {
        Some(primary) => Ok(primary),
        None => Err("primary weapon slot missing".to_string()),
    }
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
fn p2h_world_snapshot_and_hash_cover_weapons() -> Result<(), String> {
    let empty_world = World::new(42, 2, 100);
    assert_eq!(SNAPSHOT_FORMAT_VERSION, 12);
    let empty_snap = empty_world.to_snapshot();
    assert_eq!(
        empty_snap.weapons,
        WeaponColumns::new().to_snapshot(&EntityArena::new())
    );
    assert_eq!(
        empty_snap.weapons.format_version,
        WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION
    );
    assert!(empty_snap.weapons.slots.is_empty());
    assert_eq!(empty_world.weapons().slot_count(), 0);
    assert_eq!(empty_world.weapons().live_count(), 0);
    assert_eq!(empty_world.entity_weapons(EntityId::new(0, 1)), None);

    let (snap, id, set) = rifle_world_fixture()?;
    let world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    assert_eq!(world.to_snapshot(), snap);
    let snap_json = serde_json::to_vec(&snap).map_err(|e| e.to_string())?;
    let parsed: WorldSnapshot = serde_json::from_slice(&snap_json).map_err(|e| e.to_string())?;
    assert_eq!(parsed, snap);
    assert_eq!(world.entity_weapons(id), Some(&set));
    assert_eq!(world.weapons().live_count(), 1);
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

    let mut code_changed = snap.clone();
    primary_mut(&mut code_changed.weapons)?.weapon_code = WeaponKind::WepInsurgentRifle.code();
    assert_mutated(&code_changed, "weapon_code")?;

    let mut ammo_changed = snap.clone();
    primary_mut(&mut ammo_changed.weapons)?.ammo_in_clip = 4;
    assert_mutated(&ammo_changed, "ammo_in_clip")?;

    let mut cooldown_changed = snap.clone();
    primary_mut(&mut cooldown_changed.weapons)?.cooldown_ticks = 6;
    assert_mutated(&cooldown_changed, "cooldown_ticks")?;

    let mut reload_changed = snap.clone();
    {
        let primary = primary_mut(&mut reload_changed.weapons)?;
        primary.ammo_in_clip = 0;
        primary.cooldown_ticks = 27;
        primary.reloading = true;
    }
    assert_mutated(&reload_changed, "reloading")?;

    let mut removed = snap.clone();
    let Some(slot0) = removed.weapons.slots.get_mut(0) else {
        return Err("fixture weapon slot 0 missing".to_string());
    };
    *slot0 = None;
    assert_mutated(&removed, "slot presence")?;

    // Multi-slot round-trip and owner_generation sensitivity on a reused generation-2 slot.
    let mut arena = EntityArena::new();
    let mut columns = EntityColumns::new();
    let old_id = spawn_origin(&mut arena, &mut columns)?;
    assert!(columns.despawn(&mut arena, old_id));
    let new_id = spawn_origin(&mut arena, &mut columns)?;
    assert_eq!(new_id, EntityId::new(0, 2));
    let mut grid = PartitionGrid::new();
    grid.insert(new_id, FixedVec2::ZERO)
        .map_err(|e| e.to_string())?;
    let multi_set = WeaponSetState::from_slots([
        Some(WeaponSlotState::new(WeaponKind::WepCoalitionRifle)),
        Some(WeaponSlotState::new(WeaponKind::WepCoalitionAt)),
        Some(WeaponSlotState::new(WeaponKind::WepSyndicateGatling)),
    ])
    .map_err(|e| e.to_string())?;
    let mut multi_weapons = WeaponColumns::new();
    multi_weapons
        .attach(&arena, new_id, multi_set.clone())
        .map_err(|e| e.to_string())?;
    let mut gen2_snap = World::new(42, 2, 100).to_snapshot();
    apply_weapon_world(
        &mut gen2_snap,
        &arena,
        &columns,
        &grid,
        &MotionColumns::new(),
        &PhysicsColumns::new(),
        &multi_weapons,
    );
    let gen2_world = World::from_snapshot(&gen2_snap).map_err(|e| e.to_string())?;
    assert_eq!(gen2_world.entity_weapons(new_id), Some(&multi_set));
    let mut gen1_stale_snap = gen2_snap.clone();
    weapon_entry_mut(&mut gen1_stale_snap.weapons)?.owner_generation = 1;
    let gen1_stale_world = World::from_snapshot(&gen1_stale_snap).map_err(|e| e.to_string())?;
    assert_eq!(gen1_stale_world.entity_weapons(new_id), None);
    assert_ne!(gen2_world.hash_state(), gen1_stale_world.hash_state());

    // Individual secondary and tertiary field mutations must change snapshot JSON and world hash.
    let three_slot_set = WeaponSetState::from_slots([
        Some(
            WeaponSlotState::from_parts(WeaponKind::WepCoalitionRifle, 5, 7, false)
                .map_err(|e| e.to_string())?,
        ),
        Some(
            WeaponSlotState::from_parts(WeaponKind::WepCoalitionMg, 8, 5, false)
                .map_err(|e| e.to_string())?,
        ),
        Some(
            WeaponSlotState::from_parts(WeaponKind::WepSyndicateRifle, 4, 6, false)
                .map_err(|e| e.to_string())?,
        ),
    ])
    .map_err(|e| e.to_string())?;
    let mut three_weapons = WeaponColumns::new();
    three_weapons
        .attach(&arena, new_id, three_slot_set.clone())
        .map_err(|e| e.to_string())?;
    let mut three_snap = World::new(42, 2, 100).to_snapshot();
    apply_weapon_world(
        &mut three_snap,
        &arena,
        &columns,
        &grid,
        &MotionColumns::new(),
        &PhysicsColumns::new(),
        &three_weapons,
    );
    let three_world = World::from_snapshot(&three_snap).map_err(|e| e.to_string())?;
    assert_eq!(three_world.entity_weapons(new_id), Some(&three_slot_set));
    let three_json = serde_json::to_vec(&three_snap).map_err(|e| e.to_string())?;
    let three_base_hash = three_world.hash_state();

    let assert_three_mutated = |mutated: &WorldSnapshot, label: &str| -> Result<(), String> {
        assert_ne!(mutated, &three_snap, "{label} mutation had no effect");
        let mutated_json = serde_json::to_vec(mutated).map_err(|e| e.to_string())?;
        assert_ne!(
            mutated_json, three_json,
            "{label} JSON encoding did not change"
        );
        let recovered =
            World::from_snapshot(mutated).map_err(|e| format!("{label} restore failed: {e}"))?;
        assert_ne!(
            recovered.hash_state(),
            three_base_hash,
            "{label} hash did not change"
        );
        assert_eq!(
            recovered.to_snapshot(),
            *mutated,
            "{label} snapshot roundtrip mismatch"
        );
        Ok(())
    };

    let mut sec_code = three_snap.clone();
    if let Some(sec) = weapon_entry_mut(&mut sec_code.weapons)?.secondary.as_mut() {
        sec.weapon_code = WeaponKind::WepInsurgentMg.code();
    }
    assert_three_mutated(&sec_code, "secondary weapon_code")?;

    let mut sec_ammo = three_snap.clone();
    if let Some(sec) = weapon_entry_mut(&mut sec_ammo.weapons)?.secondary.as_mut() {
        sec.ammo_in_clip = 7;
    }
    assert_three_mutated(&sec_ammo, "secondary ammo_in_clip")?;

    let mut sec_cd = three_snap.clone();
    if let Some(sec) = weapon_entry_mut(&mut sec_cd.weapons)?.secondary.as_mut() {
        sec.cooldown_ticks = 4;
    }
    assert_three_mutated(&sec_cd, "secondary cooldown_ticks")?;

    let mut sec_reload = three_snap.clone();
    if let Some(sec) = weapon_entry_mut(&mut sec_reload.weapons)?
        .secondary
        .as_mut()
    {
        sec.ammo_in_clip = 0;
        sec.cooldown_ticks = 30;
        sec.reloading = true;
    }
    assert_three_mutated(&sec_reload, "secondary reloading")?;

    let mut sec_removed = three_snap.clone();
    weapon_entry_mut(&mut sec_removed.weapons)?.secondary = None;
    assert_three_mutated(&sec_removed, "secondary presence")?;

    let mut ter_code = three_snap.clone();
    if let Some(ter) = weapon_entry_mut(&mut ter_code.weapons)?.tertiary.as_mut() {
        ter.weapon_code = WeaponKind::WepInsurgentRifle.code();
    }
    assert_three_mutated(&ter_code, "tertiary weapon_code")?;

    let mut ter_ammo = three_snap.clone();
    if let Some(ter) = weapon_entry_mut(&mut ter_ammo.weapons)?.tertiary.as_mut() {
        ter.ammo_in_clip = 3;
    }
    assert_three_mutated(&ter_ammo, "tertiary ammo_in_clip")?;

    let mut ter_cd = three_snap.clone();
    if let Some(ter) = weapon_entry_mut(&mut ter_cd.weapons)?.tertiary.as_mut() {
        ter.cooldown_ticks = 5;
    }
    assert_three_mutated(&ter_cd, "tertiary cooldown_ticks")?;

    let mut ter_reload = three_snap.clone();
    if let Some(ter) = weapon_entry_mut(&mut ter_reload.weapons)?.tertiary.as_mut() {
        ter.ammo_in_clip = 0;
        ter.cooldown_ticks = 26;
        ter.reloading = true;
    }
    assert_three_mutated(&ter_reload, "tertiary reloading")?;

    let mut ter_removed = three_snap.clone();
    weapon_entry_mut(&mut ter_removed.weapons)?.tertiary = None;
    assert_three_mutated(&ter_removed, "tertiary presence")?;
    Ok(())
}

#[test]
fn p2h_world_hash_matches_manual_canonical_bytes_with_weapons() -> Result<(), String> {
    let (snap, _id, _set) = rifle_world_fixture()?;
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
    // Physics columns: 1 slot, absent.
    expected.extend_from_slice(&[1, 0, 0, 0, 0]);
    // Weapon columns: 1 slot, present Primary-only (18-byte record).
    expected.extend_from_slice(&[1, 0, 0, 0]);
    expected.extend_from_slice(&[1]); // slot 0 present
    expected.extend_from_slice(&[1, 0, 0, 0]); // owner_generation 1
    expected.extend_from_slice(&[1]); // primary present
    expected.extend_from_slice(&[10]); // WepCoalitionRifle code
    expected.extend_from_slice(&[5, 0, 0, 0]); // ammo_in_clip 5
    expected.extend_from_slice(&[7, 0, 0, 0]); // cooldown_ticks 7
    expected.extend_from_slice(&[0]); // reloading false
    expected.extend_from_slice(&[0]); // secondary absent
    expected.extend_from_slice(&[0]); // tertiary absent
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
    assert_eq!(expected.len(), 323);
    assert_eq!(
        world.hash_state(),
        xxhash64(0x4C43_2026_0001_0001, &expected)
    );
    Ok(())
}

#[test]
fn p2h_world_snapshot_validation_rejects_weapon_inconsistency() -> Result<(), String> {
    let (base, _id, _set) = rifle_world_fixture()?;
    assert!(World::from_snapshot(&base).is_ok());

    let assert_invalid = |mutated: &WorldSnapshot, label: &str| {
        assert_ne!(mutated, &base, "{label} mutation had no effect");
        assert!(
            World::from_snapshot(mutated).is_err(),
            "expected error for {label}"
        );
    };

    let mut old_world_version = base.clone();
    old_world_version.format_version = 6;
    assert_invalid(&old_world_version, "old world format_version 6");

    let mut bad_weapons_version = base.clone();
    bad_weapons_version.weapons.format_version = 2;
    assert_invalid(&bad_weapons_version, "weapons format_version 2");

    let mut short_slots = base.clone();
    short_slots.weapons.slots.clear();
    assert_invalid(&short_slots, "weapons slots cleared");

    let mut extra_slots = base.clone();
    extra_slots.weapons.slots.push(None);
    assert_invalid(&extra_slots, "weapons slots extended");

    let mut bad_code = base.clone();
    primary_mut(&mut bad_code.weapons)?.weapon_code = 35;
    assert_invalid(&bad_code, "invalid weapon code 35");

    let mut empty_set = base.clone();
    weapon_entry_mut(&mut empty_set.weapons)?.primary = None;
    assert_invalid(&empty_set, "empty weapon set");

    let mut zero_gen = base.clone();
    weapon_entry_mut(&mut zero_gen.weapons)?.owner_generation = 0;
    assert_invalid(&zero_gen, "owner_generation 0");

    let mut future_gen = base.clone();
    weapon_entry_mut(&mut future_gen.weapons)?.owner_generation = 2;
    assert_invalid(&future_gen, "future owner_generation");

    let mut bad_clip_state = base.clone();
    {
        let primary = primary_mut(&mut bad_clip_state.weapons)?;
        primary.ammo_in_clip = 0;
        primary.reloading = false;
    }
    assert_invalid(&bad_clip_state, "clip ammo 0 not reloading");

    let mut bad_reload_cd = base.clone();
    {
        let primary = primary_mut(&mut bad_reload_cd.weapons)?;
        primary.ammo_in_clip = 0;
        primary.cooldown_ticks = 0;
        primary.reloading = true;
    }
    assert_invalid(&bad_reload_cd, "reloading cooldown 0");

    let mut sec_bad_code = base.clone();
    weapon_entry_mut(&mut sec_bad_code.weapons)?.secondary = Some(WeaponSlotStateSnapshot {
        weapon_code: 35,
        ammo_in_clip: 0,
        cooldown_ticks: 0,
        reloading: false,
    });
    assert_invalid(&sec_bad_code, "secondary invalid weapon code 35");

    let mut sec_bad_clip = base.clone();
    weapon_entry_mut(&mut sec_bad_clip.weapons)?.secondary = Some(WeaponSlotStateSnapshot {
        weapon_code: WeaponKind::WepCoalitionRifle.code(),
        ammo_in_clip: 0,
        cooldown_ticks: 0,
        reloading: false,
    });
    assert_invalid(&sec_bad_clip, "secondary clip ammo 0 not reloading");

    let mut sec_bad_reload = base.clone();
    weapon_entry_mut(&mut sec_bad_reload.weapons)?.secondary = Some(WeaponSlotStateSnapshot {
        weapon_code: WeaponKind::WepCoalitionRifle.code(),
        ammo_in_clip: 0,
        cooldown_ticks: 0,
        reloading: true,
    });
    assert_invalid(&sec_bad_reload, "secondary reloading cooldown 0");

    let mut ter_bad_code = base.clone();
    weapon_entry_mut(&mut ter_bad_code.weapons)?.tertiary = Some(WeaponSlotStateSnapshot {
        weapon_code: 35,
        ammo_in_clip: 0,
        cooldown_ticks: 0,
        reloading: false,
    });
    assert_invalid(&ter_bad_code, "tertiary invalid weapon code 35");

    let mut ter_bad_clip = base.clone();
    weapon_entry_mut(&mut ter_bad_clip.weapons)?.tertiary = Some(WeaponSlotStateSnapshot {
        weapon_code: WeaponKind::WepCoalitionRifle.code(),
        ammo_in_clip: 0,
        cooldown_ticks: 0,
        reloading: false,
    });
    assert_invalid(&ter_bad_clip, "tertiary clip ammo 0 not reloading");

    let mut ter_bad_reload = base.clone();
    weapon_entry_mut(&mut ter_bad_reload.weapons)?.tertiary = Some(WeaponSlotStateSnapshot {
        weapon_code: WeaponKind::WepCoalitionRifle.code(),
        ammo_in_clip: 0,
        cooldown_ticks: 0,
        reloading: true,
    });
    assert_invalid(&ter_bad_reload, "tertiary reloading cooldown 0");

    // Stale lower-generation entry on dead slot accepted inert; equal-gen reusable dead rejected.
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
    stale_world.physics = PhysicsColumnsSnapshot {
        format_version: PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![None],
    };
    stale_world.partition = PartitionGrid::new().to_snapshot();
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
    stale_world.weapons = WeaponColumnsSnapshot {
        format_version: WEAPON_COLUMNS_SNAPSHOT_FORMAT_VERSION,
        slots: vec![Some(WeaponEntitySlotSnapshot {
            owner_generation: 1,
            primary: Some(WeaponSlotStateSnapshot {
                weapon_code: WeaponKind::WepCoalitionRifle.code(),
                ammo_in_clip: 6,
                cooldown_ticks: 0,
                reloading: false,
            }),
            secondary: None,
            tertiary: None,
        })],
    };
    let restored_stale = World::from_snapshot(&stale_world).map_err(|e| e.to_string())?;
    assert_eq!(restored_stale.entity_weapons(dead_id), None);
    assert_eq!(restored_stale.weapons().live_count(), 1);

    let mut equal_dead = stale_world.clone();
    weapon_entry_mut(&mut equal_dead.weapons)?.owner_generation = 2;
    assert!(World::from_snapshot(&equal_dead).is_err());

    // JSON unknown-field policy: root accepts, both nested DTOs reject.
    let base_json = serde_json::to_value(&base).map_err(|e| e.to_string())?;
    let mut root_extra = base_json.clone();
    let Some(weapons_obj) = root_extra
        .pointer_mut("/weapons")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return Err("missing /weapons in base JSON".to_string());
    };
    weapons_obj.insert("unknown_future".to_string(), serde_json::Value::Bool(true));
    let parsed_root: WorldSnapshot =
        serde_json::from_value(root_extra).map_err(|e| e.to_string())?;
    assert_eq!(parsed_root, base);
    assert!(World::from_snapshot(&parsed_root).is_ok());

    let mut slot_extra = base_json.clone();
    let Some(slot_obj) = slot_extra
        .pointer_mut("/weapons/slots/0")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return Err("missing /weapons/slots/0 in base JSON".to_string());
    };
    slot_obj.insert("extra".to_string(), serde_json::Value::Bool(true));
    assert!(serde_json::from_value::<WorldSnapshot>(slot_extra).is_err());

    let mut primary_extra = base_json;
    let Some(primary_obj) = primary_extra
        .pointer_mut("/weapons/slots/0/primary")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return Err("missing /weapons/slots/0/primary in base JSON".to_string());
    };
    primary_obj.insert("extra".to_string(), serde_json::Value::Bool(true));
    assert!(serde_json::from_value::<WorldSnapshot>(primary_extra).is_err());
    Ok(())
}

#[test]
fn p2h_world_step_tick_phase_eight_cooldowns_reload_and_continuation() -> Result<(), String> {
    let mut arena = EntityArena::new();
    let mut columns = EntityColumns::new();
    let id0 = spawn_origin(&mut arena, &mut columns)?;
    let id1 = spawn_origin(&mut arena, &mut columns)?;
    let id2_old = spawn_origin(&mut arena, &mut columns)?;
    let id_dead = spawn_origin(&mut arena, &mut columns)?;
    assert_eq!(id0, EntityId::new(0, 1));
    assert_eq!(id1, EntityId::new(1, 1));
    assert_eq!(id2_old, EntityId::new(2, 1));
    assert_eq!(id_dead, EntityId::new(3, 1));

    let mut weapons = WeaponColumns::new();
    // id0: multi-slot set with Primary mid-reload (2 ticks), Secondary non-clip cooling down
    // (3 ticks), and Tertiary clip weapon cooling down without reloading (5 ticks).
    let reloading_rifle = WeaponSlotState::from_parts(WeaponKind::WepCoalitionRifle, 0, 2, true)
        .map_err(|e| e.to_string())?;
    let secondary_cannon = WeaponSlotState::from_parts(WeaponKind::WepCoalitionCannon, 0, 3, false)
        .map_err(|e| e.to_string())?;
    let tertiary_mg = WeaponSlotState::from_parts(WeaponKind::WepCoalitionMg, 7, 5, false)
        .map_err(|e| e.to_string())?;
    weapons
        .attach(
            &arena,
            id0,
            WeaponSetState::from_slots([
                Some(reloading_rifle),
                Some(secondary_cannon),
                Some(tertiary_mg),
            ])
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    // id1: non-clip weapon cooling down (3 ticks remaining).
    let cooling_cannon = WeaponSlotState::from_parts(WeaponKind::WepCoalitionCannon, 0, 3, false)
        .map_err(|e| e.to_string())?;
    weapons
        .attach(
            &arena,
            id1,
            WeaponSetState::from_slots([Some(cooling_cannon), None, None])
                .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    // Stale weapon entries for id2_old (LIFO-reused slot) and id_dead (dead slot).
    let stale_slot = WeaponSlotState::from_parts(WeaponKind::WepCoalitionCannon, 0, 40, false)
        .map_err(|e| e.to_string())?;
    let stale_set =
        WeaponSetState::from_slots([Some(stale_slot), None, None]).map_err(|e| e.to_string())?;
    weapons
        .attach(&arena, id2_old, stale_set.clone())
        .map_err(|e| e.to_string())?;
    weapons
        .attach(&arena, id_dead, stale_set)
        .map_err(|e| e.to_string())?;

    // Despawn id_dead first so LIFO reuse returns EntityId::new(2, 2) and leaves slot 3 dead.
    assert!(columns.despawn(&mut arena, id_dead));
    assert!(columns.despawn(&mut arena, id2_old));
    let id2_reused = spawn_origin(&mut arena, &mut columns)?;
    assert_eq!(id2_reused, EntityId::new(2, 2));

    let mut grid = PartitionGrid::new();
    grid.insert(id0, FixedVec2::ZERO)
        .map_err(|e| e.to_string())?;
    grid.insert(id1, FixedVec2::ZERO)
        .map_err(|e| e.to_string())?;
    grid.insert(id2_reused, FixedVec2::ZERO)
        .map_err(|e| e.to_string())?;

    let mut snap = World::new(42, 2, 100).to_snapshot();
    apply_weapon_world(
        &mut snap,
        &arena,
        &columns,
        &grid,
        &MotionColumns::new(),
        &PhysicsColumns::new(),
        &weapons,
    );
    let initial_stale_slot2 = snap.weapons.slots.get(2).cloned();
    let initial_stale_slot3 = snap.weapons.slots.get(3).cloned();
    let mut original = World::from_snapshot(&snap).map_err(|e| e.to_string())?;

    // Tick 1: RNG parity, active cooldowns decrement, stale entries untouched.
    original.step_tick();
    assert_eq!(original.tick(), 1);
    assert_eq!(original.to_snapshot().rng_state, rng_after_one_draw());
    let s0 = original
        .entity_weapons(id0)
        .and_then(|s| s.slot(WeaponSlotIndex::Primary))
        .ok_or_else(|| "missing id0 primary".to_string())?;
    assert_eq!(s0.ammo_in_clip(), 0);
    assert_eq!(s0.cooldown_ticks(), 1);
    assert!(s0.is_reloading());
    let s0_sec = original
        .entity_weapons(id0)
        .and_then(|s| s.slot(WeaponSlotIndex::Secondary))
        .ok_or_else(|| "missing id0 secondary".to_string())?;
    assert_eq!(s0_sec.ammo_in_clip(), 0);
    assert_eq!(s0_sec.cooldown_ticks(), 2);
    assert!(!s0_sec.is_reloading());
    let s0_ter = original
        .entity_weapons(id0)
        .and_then(|s| s.slot(WeaponSlotIndex::Tertiary))
        .ok_or_else(|| "missing id0 tertiary".to_string())?;
    assert_eq!(s0_ter.ammo_in_clip(), 7);
    assert_eq!(s0_ter.cooldown_ticks(), 4);
    assert!(!s0_ter.is_reloading());
    let s1 = original
        .entity_weapons(id1)
        .and_then(|s| s.slot(WeaponSlotIndex::Primary))
        .ok_or_else(|| "missing id1 primary".to_string())?;
    assert_eq!(s1.ammo_in_clip(), 0);
    assert_eq!(s1.cooldown_ticks(), 2);
    assert!(!s1.is_reloading());
    assert_eq!(original.entity_weapons(id2_reused), None);
    assert_eq!(original.entity_weapons(id2_old), None);
    assert_eq!(original.entity_weapons(id_dead), None);
    assert_eq!(
        original.to_snapshot().weapons.slots.get(2).cloned(),
        initial_stale_slot2
    );
    assert_eq!(
        original.to_snapshot().weapons.slots.get(3).cloned(),
        initial_stale_slot3
    );

    // Mid-run JSON snapshot/restore continuation.
    let mid_snap = original.to_snapshot();
    let json = serde_json::to_vec(&mid_snap).map_err(|e| e.to_string())?;
    let parsed: WorldSnapshot = serde_json::from_slice(&json).map_err(|e| e.to_string())?;
    let mut restored = World::from_snapshot(&parsed).map_err(|e| e.to_string())?;
    assert_eq!(restored.hash_state(), original.hash_state());

    // Tick 2: id0 completes reload (ammo refills to 6), id0 secondary 2 -> 1, tertiary 4 -> 3,
    // id1 cooldown 2 -> 1.
    original.step_tick();
    restored.step_tick();
    assert_eq!(original.hash_state(), restored.hash_state());
    let s0 = original
        .entity_weapons(id0)
        .and_then(|s| s.slot(WeaponSlotIndex::Primary))
        .ok_or_else(|| "missing id0 primary".to_string())?;
    assert_eq!(s0.ammo_in_clip(), 6);
    assert_eq!(s0.cooldown_ticks(), 0);
    assert!(!s0.is_reloading());
    assert!(s0.is_ready());
    let s0_sec = original
        .entity_weapons(id0)
        .and_then(|s| s.slot(WeaponSlotIndex::Secondary))
        .ok_or_else(|| "missing id0 secondary".to_string())?;
    assert_eq!(s0_sec.cooldown_ticks(), 1);
    assert!(!s0_sec.is_ready());
    let s0_ter = original
        .entity_weapons(id0)
        .and_then(|s| s.slot(WeaponSlotIndex::Tertiary))
        .ok_or_else(|| "missing id0 tertiary".to_string())?;
    assert_eq!(s0_ter.ammo_in_clip(), 7);
    assert_eq!(s0_ter.cooldown_ticks(), 3);
    assert!(!s0_ter.is_ready());
    let s1 = original
        .entity_weapons(id1)
        .and_then(|s| s.slot(WeaponSlotIndex::Primary))
        .ok_or_else(|| "missing id1 primary".to_string())?;
    assert_eq!(s1.cooldown_ticks(), 1);
    assert!(!s1.is_ready());

    // Tick 3: id0 secondary and id1 become ready, id0 tertiary 3 -> 2.
    original.step_tick();
    restored.step_tick();
    assert_eq!(original.hash_state(), restored.hash_state());
    let s0_sec = original
        .entity_weapons(id0)
        .and_then(|s| s.slot(WeaponSlotIndex::Secondary))
        .ok_or_else(|| "missing id0 secondary".to_string())?;
    assert_eq!(s0_sec.cooldown_ticks(), 0);
    assert!(s0_sec.is_ready());
    let s0_ter = original
        .entity_weapons(id0)
        .and_then(|s| s.slot(WeaponSlotIndex::Tertiary))
        .ok_or_else(|| "missing id0 tertiary".to_string())?;
    assert_eq!(s0_ter.ammo_in_clip(), 7);
    assert_eq!(s0_ter.cooldown_ticks(), 2);
    assert!(!s0_ter.is_ready());
    let s1 = original
        .entity_weapons(id1)
        .and_then(|s| s.slot(WeaponSlotIndex::Primary))
        .ok_or_else(|| "missing id1 primary".to_string())?;
    assert_eq!(s1.cooldown_ticks(), 0);
    assert!(s1.is_ready());

    // Further continuation with commands preserves exact parity and stale slots untouched.
    for step in 0..30_u64 {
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
    }
    assert_eq!(original.tick(), 33);
    let s0_ter = original
        .entity_weapons(id0)
        .and_then(|s| s.slot(WeaponSlotIndex::Tertiary))
        .ok_or_else(|| "missing id0 tertiary".to_string())?;
    assert_eq!(s0_ter.ammo_in_clip(), 7);
    assert_eq!(s0_ter.cooldown_ticks(), 0);
    assert!(!s0_ter.is_reloading());
    assert!(s0_ter.is_ready());
    assert_eq!(original.to_snapshot(), restored.to_snapshot());
    assert_eq!(
        original.to_snapshot().weapons.slots.get(2).cloned(),
        initial_stale_slot2
    );
    assert_eq!(
        original.to_snapshot().weapons.slots.get(3).cloned(),
        initial_stale_slot3
    );
    Ok(())
}
