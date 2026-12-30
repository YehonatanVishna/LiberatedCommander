// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for INC-P2-P shroud-filtered AI targeting and auto fire.

use lc_math::{Angle, Fixed, FixedVec2};
use lc_sim::{
    ArmorId, BrainColumns, BrainConfig, BrainOrder, BrainState, DamageableState, EntityArena,
    EntityColumns, EntityId, EntityTransform, LifecycleColumns, MotionColumns, PartitionGrid,
    PhysicsColumns, ProjectileStore, SHROUD_GRID_SNAPSHOT_FORMAT_VERSION, SNAPSHOT_FORMAT_VERSION,
    ShroudCell, ShroudGrid, ShroudGridSnapshot, ShroudStatus, TurretColumns, TurretConfig,
    TurretState, TurretTarget, VisionColumns, VisionConfig, VisionState, WeaponColumns, WeaponKind,
    WeaponSetState, WeaponSlotIndex, World, WorldSnapshot,
};

fn spawn_entity(
    arena: &mut EntityArena,
    components: &mut EntityColumns,
    partition: &mut PartitionGrid,
    pos: FixedVec2,
    owner: u32,
) -> Result<EntityId, String> {
    let hp = DamageableState::new(
        Fixed::from_int(100),
        Fixed::from_int(100),
        ArmorId::ArmorDefault,
    )
    .map_err(|e| e.to_string())?;
    let id = components
        .spawn(
            arena,
            EntityTransform::new(pos, Fixed::ZERO, Angle::ZERO),
            owner,
            1,
            hp,
        )
        .map_err(|e| e.to_string())?;
    partition.insert(id, pos).map_err(|e| e.to_string())?;
    Ok(id)
}

fn total_cells(width: u32, height: u32, players: u32) -> Result<usize, String> {
    usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .and_then(|cells| {
            usize::try_from(players)
                .ok()
                .and_then(|p| cells.checked_mul(p))
        })
        .ok_or_else(|| "grid dimensions overflow".to_string())
}

fn plane_index(width: u32, height: u32, player: u32, x: u32, y: u32) -> usize {
    usize::try_from(player * height * width + y * width + x).unwrap_or(0)
}

fn grid_with_statuses(
    width: u32,
    height: u32,
    players: u32,
    statuses: Vec<u8>,
) -> Result<ShroudGrid, String> {
    let cells = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .ok_or_else(|| "invalid grid dimensions".to_string())?;
    let player_count = usize::try_from(players).map_err(|_| "invalid player count".to_string())?;
    let total = cells
        .checked_mul(player_count)
        .ok_or_else(|| "grid too large".to_string())?;
    assert_eq!(statuses.len(), total);
    let mut ally_vision_masks = Vec::with_capacity(player_count);
    for player in 0..players {
        ally_vision_masks.push(1_u64 << player);
    }
    let snap = ShroudGridSnapshot {
        format_version: SHROUD_GRID_SNAPSHOT_FORMAT_VERSION,
        width,
        height,
        player_count: players,
        unlook_persist_ticks: 0,
        next_reveal_id: 1,
        ally_vision_masks,
        statuses,
        active_shroud_levels: vec![0; total],
        temp_reveals: Vec::new(),
        pending_unlooks: Vec::new(),
        last_tick_dirty: vec![None; player_count],
    };
    ShroudGrid::from_snapshot(&snap).map_err(|e| e.to_string())
}

fn grid_all_shrouded(width: u32, height: u32, players: u32) -> Result<ShroudGrid, String> {
    let total = total_cells(width, height, players)?;
    grid_with_statuses(width, height, players, vec![0_u8; total])
}

fn build_world_snapshot(
    seed: u64,
    explicit_attack: bool,
    shooter_owner: u32,
    shroud: &ShroudGrid,
    vision_config: Option<VisionConfig>,
) -> Result<(WorldSnapshot, [EntityId; 2]), String> {
    let mut arena = EntityArena::new();
    let mut components = EntityColumns::new();
    let mut partition = PartitionGrid::new();
    let shooter = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        FixedVec2::ZERO,
        shooter_owner,
    )?;
    let enemy = spawn_entity(
        &mut arena,
        &mut components,
        &mut partition,
        FixedVec2::new(Fixed::ZERO, Fixed::from_int(100)),
        1 - shooter_owner,
    )?;

    let mut weapons = WeaponColumns::new();
    weapons
        .attach(
            &arena,
            shooter,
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
    let mut brains = BrainColumns::new();
    let brain_state = if explicit_attack {
        BrainState::from_parts(
            BrainConfig::default(),
            BrainOrder::AttackTarget(enemy),
            None,
        )
        .map_err(|e| e.to_string())?
    } else {
        BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?
    };
    brains
        .attach(&arena, shooter, brain_state)
        .map_err(|e| e.to_string())?;
    let mut vision = VisionColumns::new();
    if let Some(config) = vision_config {
        vision
            .attach(
                &arena,
                shooter,
                VisionState::new(config).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
    }

    let mut snap = World::new(seed, 2, 100).to_snapshot();
    snap.entities = arena.to_snapshot();
    snap.components = components.to_snapshot();
    snap.motions = MotionColumns::new().to_snapshot(&arena);
    snap.physics = PhysicsColumns::new().to_snapshot(&arena);
    snap.weapons = weapons.to_snapshot(&arena);
    snap.projectiles = ProjectileStore::new().to_snapshot();
    snap.turrets = turrets.to_snapshot(&arena);
    snap.brains = brains.to_snapshot(&arena);
    snap.lifecycles = LifecycleColumns::new().to_snapshot(&arena);
    snap.vision = vision.to_snapshot(&arena);
    snap.shroud = shroud.to_snapshot();
    snap.partition = partition.to_snapshot();
    Ok((snap, [shooter, enemy]))
}

fn brain_acquired(world: &World, id: EntityId) -> Option<Option<EntityId>> {
    world.entity_brain(id).map(BrainState::acquired_target)
}

fn brain_order(world: &World, id: EntityId) -> Option<BrainOrder> {
    world.entity_brain(id).map(BrainState::order)
}

fn brain_effective(world: &World, id: EntityId) -> Option<Option<EntityId>> {
    world.entity_brain(id).map(BrainState::effective_target)
}

fn turret_yaw_target(world: &World, id: EntityId) -> Option<(u16, Option<TurretTarget>)> {
    world
        .entity_turret(id)
        .map(|t| (t.yaw().to_raw(), t.target()))
}

fn hp_raw(world: &World, id: EntityId) -> Option<i32> {
    world
        .entity_health(id)
        .map(DamageableState::current_hp)
        .map(Fixed::to_raw)
}

fn weapon_ammo_cooldown(world: &World, id: EntityId) -> Option<(u32, u32)> {
    world
        .entity_weapons(id)
        .and_then(|ws| ws.slot(WeaponSlotIndex::Primary))
        .map(|s| (s.ammo_in_clip(), s.cooldown_ticks()))
}

#[test]
fn world_step_tick_shroud_blocks_until_temp_reveal_clears_then_forgets_on_fog() -> Result<(), String>
{
    let mut grid = ShroudGrid::new(8, 8, 2).map_err(|e| e.to_string())?;
    grid.set_unlook_persist_ticks(0);
    grid.add_temp_reveal(ShroudCell { x: 0, y: 2 }, 1, 0b01, 2)
        .map_err(|e| e.to_string())?;
    let (snap, [shooter, enemy]) = build_world_snapshot(42, false, 0, &grid, None)?;
    assert_eq!(snap.format_version, SNAPSHOT_FORMAT_VERSION);
    let mut world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;

    world.step_tick();
    assert_eq!(world.tick(), 1);
    assert_eq!(brain_acquired(&world, shooter), Some(None));
    assert_eq!(turret_yaw_target(&world, shooter), Some((0, None)));
    assert_eq!(hp_raw(&world, enemy), Some(6_553_600));
    assert_eq!(weapon_ammo_cooldown(&world, shooter), Some((6, 0)));
    assert_eq!(
        world.shroud().cell_status(0, ShroudCell { x: 0, y: 2 }),
        ShroudStatus::Clear
    );
    assert_eq!(
        world.shroud().cell_status(1, ShroudCell { x: 0, y: 2 }),
        ShroudStatus::Shrouded
    );
    assert_eq!(world.shroud().temp_reveals().len(), 1);
    assert_eq!(
        world
            .shroud()
            .temp_reveals()
            .first()
            .map(|r| r.remaining_ticks()),
        Some(1)
    );

    world.step_tick();
    assert_eq!(world.tick(), 2);
    assert_eq!(brain_acquired(&world, shooter), Some(Some(enemy)));
    assert_eq!(
        turret_yaw_target(&world, shooter),
        Some((1_092, Some(TurretTarget::Entity(enemy))))
    );
    assert_eq!(hp_raw(&world, enemy), Some(6_553_600));
    assert!(world.shroud().temp_reveals().is_empty());
    assert_eq!(
        world.shroud().cell_status(0, ShroudCell { x: 0, y: 2 }),
        ShroudStatus::Clear
    );

    world.step_tick();
    assert_eq!(world.tick(), 3);
    assert_eq!(brain_acquired(&world, shooter), Some(Some(enemy)));
    assert_eq!(
        turret_yaw_target(&world, shooter),
        Some((2_184, Some(TurretTarget::Entity(enemy))))
    );
    assert_eq!(hp_raw(&world, enemy), Some(6_553_600));
    assert_eq!(
        world.shroud().cell_status(0, ShroudCell { x: 0, y: 2 }),
        ShroudStatus::Fogged
    );

    world.step_tick();
    assert_eq!(world.tick(), 4);
    assert_eq!(brain_acquired(&world, shooter), Some(None));
    assert_eq!(brain_order(&world, shooter), Some(BrainOrder::Idle));
    assert_eq!(turret_yaw_target(&world, shooter), Some((2_184, None)));
    assert_eq!(hp_raw(&world, enemy), Some(6_553_600));
    assert_eq!(weapon_ammo_cooldown(&world, shooter), Some((6, 0)));
    Ok(())
}

#[test]
fn world_shroud_targeting_owner_plane_empty_shroud_counter_case_and_fire() -> Result<(), String> {
    // (a) Clear-via-player-0 temp reveal (delayed by one tick because Phase 11 runs after Phase 5).
    let mut clear_grid = grid_all_shrouded(8, 8, 2)?;
    clear_grid
        .add_temp_reveal(ShroudCell { x: 0, y: 2 }, 1, 0b01, 30)
        .map_err(|e| e.to_string())?;
    let (clear_snap, [clear_shooter, clear_enemy]) =
        build_world_snapshot(42, false, 0, &clear_grid, None)?;
    let mut clear_world = World::from_snapshot(&clear_snap).map_err(|e| e.to_string())?;
    clear_world.step_ticks(16);
    assert_eq!(clear_world.tick(), 16);
    assert_eq!(
        brain_acquired(&clear_world, clear_shooter),
        Some(Some(clear_enemy))
    );
    assert_eq!(
        brain_order(&clear_world, clear_shooter),
        Some(BrainOrder::Idle)
    );
    assert_eq!(
        turret_yaw_target(&clear_world, clear_shooter),
        Some((16_380, Some(TurretTarget::Entity(clear_enemy))))
    );
    assert_eq!(hp_raw(&clear_world, clear_enemy), Some(5_636_096));
    assert_eq!(
        weapon_ammo_cooldown(&clear_world, clear_shooter),
        Some((5, 10))
    );

    // (b) Player-1-only temp reveal with player-0 Fogged target cell stays blocked by owner plane.
    let mut blocked_statuses = vec![0_u8; total_cells(8, 8, 2)?];
    blocked_statuses[plane_index(8, 8, 0, 0, 2)] = 1;
    let mut blocked_grid = grid_with_statuses(8, 8, 2, blocked_statuses)?;
    blocked_grid
        .add_temp_reveal(ShroudCell { x: 0, y: 2 }, 1, 0b10, 30)
        .map_err(|e| e.to_string())?;
    let (blocked_snap, [blocked_shooter, blocked_enemy]) =
        build_world_snapshot(42, false, 0, &blocked_grid, None)?;
    let mut blocked_world = World::from_snapshot(&blocked_snap).map_err(|e| e.to_string())?;
    blocked_world.step_ticks(16);
    assert_eq!(blocked_world.tick(), 16);
    assert_eq!(brain_acquired(&blocked_world, blocked_shooter), Some(None));
    assert_eq!(
        brain_order(&blocked_world, blocked_shooter),
        Some(BrainOrder::Idle)
    );
    assert_eq!(
        turret_yaw_target(&blocked_world, blocked_shooter),
        Some((0, None))
    );
    assert_eq!(hp_raw(&blocked_world, blocked_enemy), Some(6_553_600));
    assert_eq!(
        weapon_ammo_cooldown(&blocked_world, blocked_shooter),
        Some((6, 0))
    );
    assert!(blocked_world.projectiles().is_empty());
    assert_eq!(
        blocked_world
            .shroud()
            .cell_status(0, ShroudCell { x: 0, y: 2 }),
        ShroudStatus::Fogged
    );
    assert_eq!(
        blocked_world
            .shroud()
            .cell_status(1, ShroudCell { x: 0, y: 2 }),
        ShroudStatus::Clear
    );

    // (c) Empty shroud means gating inactive (headless compatibility); fires on the 15th step.
    let empty_grid = ShroudGrid::empty();
    let (empty_snap, [empty_shooter, empty_enemy]) =
        build_world_snapshot(42, false, 0, &empty_grid, None)?;
    let mut empty_world = World::from_snapshot(&empty_snap).map_err(|e| e.to_string())?;
    empty_world.step_ticks(15);
    assert_eq!(empty_world.tick(), 15);
    assert_eq!(
        brain_acquired(&empty_world, empty_shooter),
        Some(Some(empty_enemy))
    );
    assert_eq!(hp_raw(&empty_world, empty_enemy), Some(5_636_096));
    assert_eq!(
        weapon_ammo_cooldown(&empty_world, empty_shooter),
        Some((5, 10))
    );

    // (d) Owner-1 shooter with a player-1-only reveal acquires and fires (positive non-zero plane).
    let mut owner1_grid = grid_all_shrouded(8, 8, 2)?;
    owner1_grid
        .add_temp_reveal(ShroudCell { x: 0, y: 2 }, 1, 0b10, 30)
        .map_err(|e| e.to_string())?;
    let (owner1_snap, [owner1_shooter, owner1_enemy]) =
        build_world_snapshot(42, false, 1, &owner1_grid, None)?;
    let mut owner1_world = World::from_snapshot(&owner1_snap).map_err(|e| e.to_string())?;
    owner1_world.step_ticks(16);
    assert_eq!(owner1_world.tick(), 16);
    assert_eq!(
        owner1_world
            .shroud()
            .cell_status(0, ShroudCell { x: 0, y: 2 }),
        ShroudStatus::Shrouded
    );
    assert_eq!(
        owner1_world
            .shroud()
            .cell_status(1, ShroudCell { x: 0, y: 2 }),
        ShroudStatus::Clear
    );
    assert_eq!(
        brain_acquired(&owner1_world, owner1_shooter),
        Some(Some(owner1_enemy))
    );
    assert_eq!(
        brain_order(&owner1_world, owner1_shooter),
        Some(BrainOrder::Idle)
    );
    assert_eq!(
        turret_yaw_target(&owner1_world, owner1_shooter),
        Some((16_380, Some(TurretTarget::Entity(owner1_enemy))))
    );
    assert_eq!(hp_raw(&owner1_world, owner1_enemy), Some(5_636_096));
    assert_eq!(
        weapon_ammo_cooldown(&owner1_world, owner1_shooter),
        Some((5, 10))
    );
    Ok(())
}

#[test]
fn world_shroud_gating_snapshot_continuation_parity_and_divergence() -> Result<(), String> {
    let mut clear_grid = grid_all_shrouded(8, 8, 2)?;
    clear_grid
        .add_temp_reveal(ShroudCell { x: 0, y: 2 }, 1, 0b01, 30)
        .map_err(|e| e.to_string())?;
    let (clear_snap, [shooter, enemy]) = build_world_snapshot(42, false, 0, &clear_grid, None)?;
    let mut world = World::from_snapshot(&clear_snap).map_err(|e| e.to_string())?;
    world.step_ticks(3);
    assert_eq!(world.tick(), 3);
    assert_eq!(brain_acquired(&world, shooter), Some(Some(enemy)));
    assert_eq!(
        turret_yaw_target(&world, shooter),
        Some((2_184, Some(TurretTarget::Entity(enemy))))
    );
    assert_eq!(
        world
            .shroud()
            .temp_reveals()
            .first()
            .map(|r| r.remaining_ticks()),
        Some(27)
    );

    let json = serde_json::to_vec(&world.to_snapshot()).map_err(|e| e.to_string())?;
    let decoded: WorldSnapshot = serde_json::from_slice(&json).map_err(|e| e.to_string())?;
    let mut resumed = World::from_snapshot(&decoded).map_err(|e| e.to_string())?;
    assert_eq!(world.to_snapshot(), resumed.to_snapshot());
    assert_eq!(
        serde_json::to_vec(&resumed.to_snapshot()).map_err(|e| e.to_string())?,
        json
    );
    assert_eq!(world.hash_state(), resumed.hash_state());
    for step in 0..20_u32 {
        world.step_tick();
        resumed.step_tick();
        assert_eq!(
            world.hash_state(),
            resumed.hash_state(),
            "divergence at step {step}"
        );
    }
    assert_eq!(world.tick(), 23);
    assert_eq!(
        world.shroud().cell_status(0, ShroudCell { x: 0, y: 2 }),
        ShroudStatus::Clear
    );
    assert_eq!(
        world
            .shroud()
            .temp_reveals()
            .first()
            .map(|r| r.remaining_ticks()),
        Some(7)
    );

    let mut blocked_statuses = vec![0_u8; total_cells(8, 8, 2)?];
    blocked_statuses[plane_index(8, 8, 0, 0, 2)] = 1;
    let mut blocked_grid = grid_with_statuses(8, 8, 2, blocked_statuses)?;
    blocked_grid
        .add_temp_reveal(ShroudCell { x: 0, y: 2 }, 1, 0b10, 30)
        .map_err(|e| e.to_string())?;
    let (blocked_snap, [blocked_shooter, blocked_enemy]) =
        build_world_snapshot(42, false, 0, &blocked_grid, None)?;
    let mut blocked_world = World::from_snapshot(&blocked_snap).map_err(|e| e.to_string())?;
    blocked_world.step_ticks(23);
    assert_ne!(world.hash_state(), blocked_world.hash_state());
    assert_eq!(world.tick(), 23);
    assert_eq!(brain_acquired(&world, shooter), Some(Some(enemy)));
    assert_eq!(brain_order(&world, shooter), Some(BrainOrder::Idle));
    assert_eq!(hp_raw(&world, enemy), Some(5_636_096));
    assert_eq!(weapon_ammo_cooldown(&world, shooter), Some((5, 3)));
    assert_eq!(blocked_world.tick(), 23);
    assert_eq!(brain_acquired(&blocked_world, blocked_shooter), Some(None));
    assert_eq!(
        brain_order(&blocked_world, blocked_shooter),
        Some(BrainOrder::Idle)
    );
    assert_eq!(hp_raw(&blocked_world, blocked_enemy), Some(6_553_600));
    assert_eq!(
        weapon_ammo_cooldown(&blocked_world, blocked_shooter),
        Some((6, 0))
    );
    Ok(())
}

#[test]
fn world_shroud_gating_blocks_explicit_attack_target_until_visible() -> Result<(), String> {
    // Visible case: player-0 target cell starts Clear and a default-unit vision looker keeps it Clear.
    let mut visible_statuses = vec![0_u8; total_cells(8, 8, 2)?];
    visible_statuses[plane_index(8, 8, 0, 0, 2)] = 2;
    let visible_grid = grid_with_statuses(8, 8, 2, visible_statuses)?;
    let (visible_snap, [visible_shooter, visible_enemy]) = build_world_snapshot(
        42,
        true,
        0,
        &visible_grid,
        Some(VisionConfig::default_unit()),
    )?;
    let mut visible_world = World::from_snapshot(&visible_snap).map_err(|e| e.to_string())?;
    visible_world.step_ticks(15);
    assert_eq!(visible_world.tick(), 15);
    assert_eq!(
        brain_order(&visible_world, visible_shooter),
        Some(BrainOrder::AttackTarget(visible_enemy))
    );
    assert_eq!(brain_acquired(&visible_world, visible_shooter), Some(None));
    assert_eq!(
        brain_effective(&visible_world, visible_shooter),
        Some(Some(visible_enemy))
    );
    assert_eq!(
        turret_yaw_target(&visible_world, visible_shooter),
        Some((16_380, Some(TurretTarget::Entity(visible_enemy))))
    );
    assert_eq!(hp_raw(&visible_world, visible_enemy), Some(5_636_096));
    assert_eq!(
        weapon_ammo_cooldown(&visible_world, visible_shooter),
        Some((5, 10))
    );
    assert!(
        visible_world
            .entity_vision(visible_shooter)
            .and_then(|v| v.last_sighting())
            .is_some()
    );

    // Blocked case: no vision and target cell Shrouded => explicit order clears on tick 0.
    let blocked_grid = grid_all_shrouded(8, 8, 2)?;
    let (blocked_snap, [blocked_shooter, blocked_enemy]) =
        build_world_snapshot(42, true, 0, &blocked_grid, None)?;
    let blocked_initial = blocked_snap.clone();
    let mut blocked_world = World::from_snapshot(&blocked_snap).map_err(|e| e.to_string())?;
    blocked_world.step_ticks(15);
    assert_eq!(blocked_world.tick(), 15);
    assert_eq!(
        brain_order(&blocked_world, blocked_shooter),
        Some(BrainOrder::Idle)
    );
    assert_eq!(brain_acquired(&blocked_world, blocked_shooter), Some(None));
    assert_eq!(brain_effective(&blocked_world, blocked_shooter), Some(None));
    assert_eq!(
        turret_yaw_target(&blocked_world, blocked_shooter),
        Some((0, None))
    );
    assert_eq!(hp_raw(&blocked_world, blocked_enemy), Some(6_553_600));
    assert_eq!(
        weapon_ammo_cooldown(&blocked_world, blocked_shooter),
        Some((6, 0))
    );

    // Positive counter-case: the same pre-step blocked snapshot with an empty shroud fires.
    let mut empty_snap = blocked_initial;
    empty_snap.shroud = ShroudGrid::empty().to_snapshot();
    let mut counter_world = World::from_snapshot(&empty_snap).map_err(|e| e.to_string())?;
    counter_world.step_ticks(15);
    assert_eq!(counter_world.tick(), 15);
    assert_eq!(
        brain_order(&counter_world, blocked_shooter),
        Some(BrainOrder::AttackTarget(blocked_enemy))
    );
    assert_eq!(hp_raw(&counter_world, blocked_enemy), Some(5_636_096));
    assert_eq!(
        weapon_ammo_cooldown(&counter_world, blocked_shooter),
        Some((5, 10))
    );
    Ok(())
}
