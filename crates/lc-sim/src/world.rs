// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::VecDeque;

use lc_data::{LocomotorsTable, MapData, ObjectsTable, WeaponsTable};
use lc_math::{CanonicalWriter, Fixed, FixedVec2, LogicRng, xxhash64};
use serde::{Deserialize, Serialize};

use crate::brain::{BrainColumns, BrainColumnsSnapshot, BrainContext, BrainState};
use crate::combat::{DamageableState, UnitKindClass, default_armor_table, default_damage_rules};
use crate::components::{
    EntityColumns, EntityColumnsError, EntityColumnsSnapshot, EntityTransform,
};
use crate::death::{
    DeathCleanupTargets, DeathEvent, DeathEventSnapshot, DebrisStore, DebrisStoreSnapshot,
    LifecycleColumns, LifecycleColumnsSnapshot, LifecycleState, advance_death_cleanup,
    death_events_from_snapshot, death_events_to_snapshot, write_death_events_canonical,
};
use crate::entity::{EntityArena, EntityArenaSnapshot, EntityId};
use crate::execution::{
    AutoFireContext, NavContext, advance_auto_fire, apply_brain_path_results,
    sync_brain_path_requests,
};
use crate::map_load::{MapLoadError, build_path_grid_from_map, build_shroud_grid_from_map};
use crate::motion::{MotionColumns, MotionColumnsSnapshot, MotionState};
use crate::orders::{UnitOrder, dispatch_unit_order};
use crate::partition::{PartitionError, PartitionGrid, PartitionGridSnapshot, partition_cell_of};
use crate::path_grid::{PathGrid, PathGridSnapshot};
use crate::pathfinder::{MAX_EXPANSIONS_PER_TICK, Pathfinder, PathfinderSnapshot};
use crate::physics::{PhysicsColumns, PhysicsColumnsSnapshot, PhysicsState};
use crate::projectile::{
    AttackerModifiers, CombatContext, DamageTargetMeta, ProjectileStore, ProjectileStoreSnapshot,
};
use crate::shroud::{
    MAX_SHROUD_PLAYERS, ShroudGrid, ShroudGridSnapshot, VisionColumns, VisionColumnsSnapshot,
    VisionState, advance_shroud,
};
use crate::spawn::{SpawnError, resolve_template_spawn};
use crate::turret::{TurretColumns, TurretColumnsSnapshot, TurretState};
use crate::weapon::{WeaponColumns, WeaponColumnsSnapshot, WeaponSetState};

/// Integer player treasury. Money never goes negative and deposits saturate at u32::MAX.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerTreasury {
    credits: u32,
}

impl PlayerTreasury {
    pub const fn new(initial: u32) -> Self {
        Self { credits: initial }
    }

    pub const fn credits(&self) -> u32 {
        self.credits
    }

    pub fn deposit(&mut self, amount: u32) {
        self.credits = self.credits.saturating_add(amount);
    }

    pub fn try_spend(&mut self, cost: u32) -> bool {
        if self.credits >= cost {
            self.credits -= cost;
            true
        } else {
            false
        }
    }
}

/// Player commands queued for simulation and drained in canonical order at tick start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SimCommand {
    GrantCredits {
        player: u32,
        amount: u32,
    },
    SpendCredits {
        player: u32,
        cost: u32,
    },
    OrderMove {
        player: u32,
        units: Vec<EntityId>,
        target_x_raw: i32,
        target_y_raw: i32,
    },
    OrderAttackMove {
        player: u32,
        units: Vec<EntityId>,
        target_x_raw: i32,
        target_y_raw: i32,
    },
    OrderAttack {
        player: u32,
        units: Vec<EntityId>,
        target: EntityId,
    },
    OrderStop {
        player: u32,
        units: Vec<EntityId>,
    },
    OrderGuard {
        player: u32,
        units: Vec<EntityId>,
    },
}

impl SimCommand {
    pub fn order_move(player: u32, units: Vec<EntityId>, target: FixedVec2) -> Self {
        Self::OrderMove {
            player,
            units,
            target_x_raw: target.x.to_raw(),
            target_y_raw: target.y.to_raw(),
        }
    }

    pub fn order_attack_move(player: u32, units: Vec<EntityId>, target: FixedVec2) -> Self {
        Self::OrderAttackMove {
            player,
            units,
            target_x_raw: target.x.to_raw(),
            target_y_raw: target.y.to_raw(),
        }
    }

    pub fn order_attack(player: u32, units: Vec<EntityId>, target: EntityId) -> Self {
        Self::OrderAttack {
            player,
            units,
            target,
        }
    }

    pub fn order_stop(player: u32, units: Vec<EntityId>) -> Self {
        Self::OrderStop { player, units }
    }

    pub fn order_guard(player: u32, units: Vec<EntityId>) -> Self {
        Self::OrderGuard { player, units }
    }
}

pub const SNAPSHOT_FORMAT_VERSION: u32 = 12;
pub const MAX_PENDING_COMMANDS: usize = 1_000_000;

/// Serializable snapshot of all mutable `World` state (covers 1:1 what `hash_state` hashes).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldSnapshot {
    pub format_version: u32,
    pub tick: u64,
    pub seed: u64,
    pub rng_state: [u64; 4],
    pub treasuries: Vec<u32>,
    pub pending_commands: Vec<SimCommand>,
    pub applied_commands: u64,
    pub rejected_commands: u64,
    pub entities: EntityArenaSnapshot,
    pub components: EntityColumnsSnapshot,
    pub motions: MotionColumnsSnapshot,
    pub physics: PhysicsColumnsSnapshot,
    pub weapons: WeaponColumnsSnapshot,
    pub projectiles: ProjectileStoreSnapshot,
    pub turrets: TurretColumnsSnapshot,
    pub brains: BrainColumnsSnapshot,
    pub lifecycles: LifecycleColumnsSnapshot,
    pub debris: DebrisStoreSnapshot,
    pub last_tick_death_events: Vec<DeathEventSnapshot>,
    pub vision: VisionColumnsSnapshot,
    pub shroud: ShroudGridSnapshot,
    pub partition: PartitionGridSnapshot,
    pub path_grid: PathGridSnapshot,
    pub pathfinder: PathfinderSnapshot,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotError(&'static str);

impl std::fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "snapshot error: {}", self.0)
    }
}

impl std::error::Error for SnapshotError {}

/// Phase 0 deterministic simulation world harness:
/// fixed 30 Hz tick counter, seeded logic RNG, player treasuries, and FIFO command queue.
/// Phase 2 expands entity/components around this exact step/hash contract.
pub struct World {
    tick: u64,
    rng: LogicRng,
    seed: u64,
    treasuries: Vec<PlayerTreasury>,
    command_queue: VecDeque<SimCommand>,
    applied_commands: u64,
    rejected_commands: u64,
    entities: EntityArena,
    components: EntityColumns,
    motions: MotionColumns,
    physics: PhysicsColumns,
    weapons: WeaponColumns,
    projectiles: ProjectileStore,
    turrets: TurretColumns,
    brains: BrainColumns,
    lifecycles: LifecycleColumns,
    debris: DebrisStore,
    last_tick_death_events: Vec<DeathEvent>,
    vision: VisionColumns,
    shroud: ShroudGrid,
    partition: PartitionGrid,
    path_grid: PathGrid,
    pathfinder: Pathfinder,
}

impl World {
    pub fn new(seed: u64, player_count: u32, starting_credits: u32) -> Self {
        let count = player_count.min(64) as usize;
        let mut treasuries = Vec::with_capacity(count);
        for _ in 0..count {
            treasuries.push(PlayerTreasury::new(starting_credits));
        }
        Self {
            tick: 0,
            rng: LogicRng::from_seed(seed),
            seed,
            treasuries,
            command_queue: VecDeque::new(),
            applied_commands: 0,
            rejected_commands: 0,
            entities: EntityArena::new(),
            components: EntityColumns::new(),
            motions: MotionColumns::new(),
            physics: PhysicsColumns::new(),
            weapons: WeaponColumns::new(),
            projectiles: ProjectileStore::new(),
            turrets: TurretColumns::new(),
            brains: BrainColumns::new(),
            lifecycles: LifecycleColumns::new(),
            debris: DebrisStore::new(),
            last_tick_death_events: Vec::new(),
            vision: VisionColumns::new(),
            shroud: ShroudGrid::empty(),
            partition: PartitionGrid::new(),
            path_grid: PathGrid::empty(),
            pathfinder: Pathfinder::new(),
        }
    }

    pub fn from_map(
        seed: u64,
        player_count: u32,
        starting_credits: u32,
        map: &MapData,
    ) -> Result<Self, MapLoadError> {
        if player_count == 0 || player_count > MAX_SHROUD_PLAYERS {
            return Err(MapLoadError::InvalidPlayerCount);
        }
        let path_grid = build_path_grid_from_map(map)?;
        let shroud = build_shroud_grid_from_map(map, player_count)?;
        let mut world = Self::new(seed, player_count, starting_credits);
        world.path_grid = path_grid;
        world.shroud = shroud;
        Ok(world)
    }

    pub fn spawn_from_template(
        &mut self,
        objects: &ObjectsTable,
        weapons: &WeaponsTable,
        locomotors: &LocomotorsTable,
        template_name: &str,
        owner: u32,
        transform: EntityTransform,
    ) -> Result<EntityId, SpawnError> {
        let player_count = u32::try_from(self.treasuries.len()).unwrap_or(u32::MAX);
        let resolved = resolve_template_spawn(
            objects,
            weapons,
            locomotors,
            template_name,
            owner,
            player_count,
        )?;
        if !self.shroud.is_empty() && owner >= self.shroud.player_count() {
            return Err(SpawnError::InvalidOwner);
        }
        let slots = self.entities.slot_count();
        if self.components.slot_count() != slots
            || self.partition.len() != self.entities.live_count()
            || self.motions.slot_count() != slots
            || self.physics.slot_count() != slots
            || self.weapons.slot_count() != slots
            || self.turrets.slot_count() != slots
            || self.brains.slot_count() != slots
            || self.lifecycles.slot_count() != slots
            || self.vision.slot_count() != slots
        {
            return Err(SpawnError::Desynchronized);
        }
        let id = self
            .components
            .spawn(
                &mut self.entities,
                transform,
                owner,
                resolved.template_index,
                resolved.health.clone(),
            )
            .map_err(|err| match err {
                EntityColumnsError::CapacityExceeded => SpawnError::CapacityExceeded,
                EntityColumnsError::Desynchronized | EntityColumnsError::InvalidSnapshot => {
                    SpawnError::Desynchronized
                }
            })?;
        if let Err(error) = self.apply_resolved_spawn(id, transform, resolved) {
            self.rollback_spawn(id);
            return Err(error);
        }
        Ok(id)
    }

    fn apply_resolved_spawn(
        &mut self,
        id: EntityId,
        transform: EntityTransform,
        resolved: crate::spawn::ResolvedTemplateSpawn,
    ) -> Result<(), SpawnError> {
        self.motions
            .align_to_arena(&self.entities)
            .map_err(|_| SpawnError::Desynchronized)?;
        self.physics
            .align_to_arena(&self.entities)
            .map_err(|_| SpawnError::Desynchronized)?;
        self.weapons
            .align_to_arena(&self.entities)
            .map_err(|_| SpawnError::Desynchronized)?;
        self.turrets
            .align_to_arena(&self.entities)
            .map_err(|_| SpawnError::Desynchronized)?;
        self.brains
            .align_to_arena(&self.entities)
            .map_err(|_| SpawnError::Desynchronized)?;
        self.lifecycles
            .align_to_arena(&self.entities)
            .map_err(|_| SpawnError::Desynchronized)?;
        self.vision
            .align_to_arena(&self.entities)
            .map_err(|_| SpawnError::Desynchronized)?;
        if let Some(motion) = resolved.motion {
            self.motions
                .attach(&self.entities, id, motion)
                .map_err(|_| SpawnError::Desynchronized)?;
        }
        if let Some(physics) = resolved.physics {
            self.physics
                .attach(&self.entities, id, physics)
                .map_err(|_| SpawnError::Desynchronized)?;
        }
        if let Some(weapons) = resolved.weapons {
            self.weapons
                .attach(&self.entities, id, weapons)
                .map_err(|_| SpawnError::Desynchronized)?;
        }
        if let Some(turret) = resolved.turret {
            self.turrets
                .attach(&self.entities, id, turret)
                .map_err(|_| SpawnError::Desynchronized)?;
        }
        if let Some(brain) = resolved.brain {
            self.brains
                .attach(&self.entities, id, brain)
                .map_err(|_| SpawnError::Desynchronized)?;
        }
        if let Some(lifecycle) = resolved.lifecycle {
            self.lifecycles
                .attach(&self.entities, id, lifecycle)
                .map_err(|_| SpawnError::Desynchronized)?;
        }
        if let Some(vision) = resolved.vision {
            self.vision
                .attach(&self.entities, id, vision)
                .map_err(|_| SpawnError::Desynchronized)?;
        }
        self.partition
            .insert(id, transform.position())
            .map_err(|err| match err {
                PartitionError::CapacityExceeded => SpawnError::CapacityExceeded,
                PartitionError::DuplicateEntity
                | PartitionError::InvalidEntityId
                | PartitionError::InvalidSnapshot => SpawnError::Desynchronized,
            })?;
        Ok(())
    }

    fn rollback_spawn(&mut self, id: EntityId) {
        let _ = self.motions.detach(id);
        let _ = self.physics.detach(id);
        let _ = self.weapons.detach(id);
        let _ = self.turrets.detach(id);
        let _ = self.brains.detach(id);
        let _ = self.lifecycles.detach(id);
        let _ = self.vision.detach(id);
        let _ = self.partition.remove(id);
        let _ = self.components.despawn(&mut self.entities, id);
    }

    pub const fn tick(&self) -> u64 {
        self.tick
    }

    pub const fn seed(&self) -> u64 {
        self.seed
    }

    pub fn treasury_credits(&self, player: u32) -> Option<u32> {
        self.treasuries
            .get(player as usize)
            .map(PlayerTreasury::credits)
    }

    pub fn pending_commands(&self) -> usize {
        self.command_queue.len()
    }

    pub const fn applied_commands(&self) -> u64 {
        self.applied_commands
    }

    pub const fn rejected_commands(&self) -> u64 {
        self.rejected_commands
    }

    pub fn entity_is_alive(&self, id: EntityId) -> bool {
        self.entities.is_alive(id)
    }

    pub fn alive_entity_count(&self) -> usize {
        self.entities.live_count()
    }

    pub fn live_entities(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.entities.iter_alive()
    }

    pub fn entity_transform(&self, id: EntityId) -> Option<&EntityTransform> {
        self.components.transform(&self.entities, id)
    }

    pub fn entity_owner(&self, id: EntityId) -> Option<u32> {
        self.components.owner(&self.entities, id)
    }

    pub fn entity_template_index(&self, id: EntityId) -> Option<u16> {
        self.components.template_index(&self.entities, id)
    }

    pub fn entity_health(&self, id: EntityId) -> Option<&DamageableState> {
        self.components.health(&self.entities, id)
    }

    pub fn entity_motion(&self, id: EntityId) -> Option<&MotionState> {
        self.motions.get(&self.entities, id)
    }

    pub fn motions(&self) -> &MotionColumns {
        &self.motions
    }

    pub fn entity_physics(&self, id: EntityId) -> Option<&PhysicsState> {
        self.physics.get(&self.entities, id)
    }

    pub fn physics(&self) -> &PhysicsColumns {
        &self.physics
    }

    pub fn entity_weapons(&self, id: EntityId) -> Option<&WeaponSetState> {
        self.weapons.get(&self.entities, id)
    }

    pub fn weapons(&self) -> &WeaponColumns {
        &self.weapons
    }

    pub fn projectiles(&self) -> &ProjectileStore {
        &self.projectiles
    }

    pub fn entity_turret(&self, id: EntityId) -> Option<&TurretState> {
        self.turrets.get(&self.entities, id)
    }

    pub fn turrets(&self) -> &TurretColumns {
        &self.turrets
    }

    pub fn entity_brain(&self, id: EntityId) -> Option<&BrainState> {
        self.brains.get(&self.entities, id)
    }

    pub fn brains(&self) -> &BrainColumns {
        &self.brains
    }

    pub fn entity_lifecycle(&self, id: EntityId) -> Option<&LifecycleState> {
        self.lifecycles.get(&self.entities, id)
    }

    pub fn lifecycles(&self) -> &LifecycleColumns {
        &self.lifecycles
    }

    pub fn debris(&self) -> &DebrisStore {
        &self.debris
    }

    pub fn last_tick_death_events(&self) -> &[DeathEvent] {
        &self.last_tick_death_events
    }

    pub fn entity_vision(&self, id: EntityId) -> Option<&VisionState> {
        self.vision.get(&self.entities, id)
    }

    pub fn vision(&self) -> &VisionColumns {
        &self.vision
    }

    pub fn shroud(&self) -> &ShroudGrid {
        &self.shroud
    }

    pub fn partition(&self) -> &PartitionGrid {
        &self.partition
    }

    pub fn path_grid(&self) -> &PathGrid {
        &self.path_grid
    }

    pub fn pathfinder(&self) -> &Pathfinder {
        &self.pathfinder
    }

    pub fn enqueue_command(&mut self, cmd: SimCommand) -> bool {
        if self.command_queue.len() >= MAX_PENDING_COMMANDS {
            return false;
        }
        self.command_queue.push_back(cmd);
        true
    }

    pub fn step_tick(&mut self) {
        // Phase 1 of tick: drain commands in FIFO order.
        let player_count = u32::try_from(self.treasuries.len()).unwrap_or(u32::MAX);
        while let Some(cmd) = self.command_queue.pop_front() {
            let applied = match cmd {
                SimCommand::GrantCredits { player, amount } => {
                    match self.treasuries.get_mut(player as usize) {
                        Some(t) => {
                            t.deposit(amount);
                            true
                        }
                        None => false,
                    }
                }
                SimCommand::SpendCredits { player, cost } => {
                    match self.treasuries.get_mut(player as usize) {
                        Some(t) => t.try_spend(cost),
                        None => false,
                    }
                }
                SimCommand::OrderMove {
                    player,
                    units,
                    target_x_raw,
                    target_y_raw,
                } => {
                    let order = UnitOrder::Move(FixedVec2::new(
                        Fixed::from_raw(target_x_raw),
                        Fixed::from_raw(target_y_raw),
                    ));
                    dispatch_unit_order(
                        player,
                        player_count,
                        &units,
                        order,
                        &self.entities,
                        &self.components,
                        &mut self.brains,
                    )
                    .is_ok()
                }
                SimCommand::OrderAttackMove {
                    player,
                    units,
                    target_x_raw,
                    target_y_raw,
                } => {
                    let order = UnitOrder::AttackMove(FixedVec2::new(
                        Fixed::from_raw(target_x_raw),
                        Fixed::from_raw(target_y_raw),
                    ));
                    dispatch_unit_order(
                        player,
                        player_count,
                        &units,
                        order,
                        &self.entities,
                        &self.components,
                        &mut self.brains,
                    )
                    .is_ok()
                }
                SimCommand::OrderAttack {
                    player,
                    units,
                    target,
                } => {
                    let order = UnitOrder::Attack(target);
                    dispatch_unit_order(
                        player,
                        player_count,
                        &units,
                        order,
                        &self.entities,
                        &self.components,
                        &mut self.brains,
                    )
                    .is_ok()
                }
                SimCommand::OrderStop { player, units } => {
                    let order = UnitOrder::Stop;
                    dispatch_unit_order(
                        player,
                        player_count,
                        &units,
                        order,
                        &self.entities,
                        &self.components,
                        &mut self.brains,
                    )
                    .is_ok()
                }
                SimCommand::OrderGuard { player, units } => {
                    let order = UnitOrder::Guard;
                    dispatch_unit_order(
                        player,
                        player_count,
                        &units,
                        order,
                        &self.entities,
                        &self.components,
                        &mut self.brains,
                    )
                    .is_ok()
                }
            };
            if applied {
                self.applied_commands = self.applied_commands.wrapping_add(1);
            } else {
                self.rejected_commands = self.rejected_commands.wrapping_add(1);
            }
        }

        // Phase 5 (UnitAi): advance brains, sync/service/apply pathfinding, and advance turrets.
        {
            let brain_ctx = BrainContext {
                arena: &self.entities,
                components: &self.components,
                partition: &self.partition,
                weapons: &self.weapons,
                shroud: &self.shroud,
            };
            let _ = self
                .brains
                .advance_all(&brain_ctx, &mut self.turrets, |_| UnitKindClass::Other);
        }
        {
            let nav_ctx = NavContext {
                arena: &self.entities,
                components: &self.components,
                weapons: &self.weapons,
                path_grid: &self.path_grid,
                shroud: &self.shroud,
            };
            let _ = sync_brain_path_requests(
                &nav_ctx,
                &mut self.brains,
                &mut self.motions,
                &mut self.pathfinder,
                |_| Fixed::ZERO,
                |_| UnitKindClass::Other,
            );
        }
        let _ = self
            .pathfinder
            .process_tick(&mut self.path_grid, MAX_EXPANSIONS_PER_TICK);
        {
            let nav_ctx = NavContext {
                arena: &self.entities,
                components: &self.components,
                weapons: &self.weapons,
                path_grid: &self.path_grid,
                shroud: &self.shroud,
            };
            let _ = apply_brain_path_results(
                &nav_ctx,
                &mut self.brains,
                &mut self.motions,
                &mut self.pathfinder,
                |_| Fixed::ZERO,
                |_| UnitKindClass::Other,
            );
        }
        let _ = self.turrets.advance_all(&self.entities, &self.components);

        // Phase 6 (Movement): integrate active motion state and update transforms/partition cells.
        let _ = self
            .motions
            .advance_all(&self.entities, &mut self.components, &mut self.partition);
        let _ = self.physics.advance_all(
            Fixed::ZERO,
            &self.entities,
            &mut self.components,
            &mut self.partition,
        );
        let _ = self.debris.advance_physics(Fixed::ZERO);

        // Phase 8 (Weapons): tick cooldowns, advance projectiles, and run automatic weapon firing.
        let _ = self.weapons.tick_all_cooldowns(&self.entities);
        let armor_table = default_armor_table();
        let damage_rules = default_damage_rules();
        let combat_ctx = CombatContext {
            armor_table: &armor_table,
            rules: &damage_rules,
            tick: self.tick,
        };
        let _ = self.projectiles.advance_all(
            &self.entities,
            &mut self.components,
            &self.partition,
            &combat_ctx,
            Fixed::ZERO,
            |_| DamageTargetMeta::default(),
        );
        let auto_fire_ctx = AutoFireContext {
            arena: &self.entities,
            brains: &self.brains,
            turrets: &self.turrets,
            partition: &self.partition,
            combat: &combat_ctx,
            shroud: &self.shroud,
            max_target_bounding_radius: Fixed::ZERO,
        };
        let _ = advance_auto_fire(
            &auto_fire_ctx,
            &mut self.components,
            &mut self.weapons,
            &mut self.projectiles,
            |_| Fixed::ZERO,
            |_| DamageTargetMeta::default(),
            |_| AttackerModifiers::default(),
        );

        // Phase 9 (DeathCleanup): process deaths, OCL debris, lifetime expiry, and despawn cleanup.
        {
            let mut death_targets = DeathCleanupTargets {
                entities: &mut self.entities,
                components: &mut self.components,
                motions: &mut self.motions,
                physics: &mut self.physics,
                weapons: &mut self.weapons,
                turrets: &mut self.turrets,
                brains: &mut self.brains,
                lifecycles: &mut self.lifecycles,
                partition: &mut self.partition,
                pathfinder: &mut self.pathfinder,
                debris: &mut self.debris,
                death_events: &mut self.last_tick_death_events,
                rng: &mut self.rng,
            };
            let _ = advance_death_cleanup(self.tick, &mut death_targets);
        }

        // Phase 11 (Shroud): update per-player visibility grid, temporary reveals, and dirty rects.
        let _ = advance_shroud(
            &self.entities,
            &self.components,
            &mut self.vision,
            &mut self.shroud,
        );

        // Advance logic RNG once per tick so idle ticks also advance deterministic stream state.
        let _ = self.rng.next_u64();
        self.tick = self.tick.wrapping_add(1);
    }

    pub fn step_ticks(&mut self, count: u32) {
        for _ in 0..count {
            self.step_tick();
        }
    }

    /// Creates a complete serializable snapshot covering every mutable field.
    pub fn to_snapshot(&self) -> WorldSnapshot {
        WorldSnapshot {
            format_version: SNAPSHOT_FORMAT_VERSION,
            tick: self.tick,
            seed: self.seed,
            rng_state: self.rng.state(),
            treasuries: self
                .treasuries
                .iter()
                .map(PlayerTreasury::credits)
                .collect(),
            pending_commands: self.command_queue.iter().cloned().collect(),
            applied_commands: self.applied_commands,
            rejected_commands: self.rejected_commands,
            entities: self.entities.to_snapshot(),
            components: self.components.to_snapshot(),
            motions: self.motions.to_snapshot(&self.entities),
            physics: self.physics.to_snapshot(&self.entities),
            weapons: self.weapons.to_snapshot(&self.entities),
            projectiles: self.projectiles.to_snapshot(),
            turrets: self.turrets.to_snapshot(&self.entities),
            brains: self.brains.to_snapshot(&self.entities),
            lifecycles: self.lifecycles.to_snapshot(&self.entities),
            debris: self.debris.to_snapshot(),
            last_tick_death_events: death_events_to_snapshot(&self.last_tick_death_events),
            vision: self.vision.to_snapshot(&self.entities),
            shroud: self.shroud.to_snapshot(),
            partition: self.partition.to_snapshot(),
            path_grid: self.path_grid.to_snapshot(),
            pathfinder: self.pathfinder.to_snapshot(),
        }
    }

    /// Restores a `World` from a snapshot, rejecting incompatible versions and oversized tables.
    pub fn from_snapshot(snap: &WorldSnapshot) -> Result<Self, SnapshotError> {
        if snap.format_version != SNAPSHOT_FORMAT_VERSION {
            return Err(SnapshotError("unsupported snapshot format_version"));
        }
        if snap.rng_state == [0_u64; 4] {
            return Err(SnapshotError(
                "rng_state cannot be all zero (absorbing xoshiro state)",
            ));
        }
        if snap.treasuries.len() > 64 || snap.pending_commands.len() > MAX_PENDING_COMMANDS {
            return Err(SnapshotError("snapshot table exceeds maximum size"));
        }
        let entities = EntityArena::from_snapshot(&snap.entities)
            .map_err(|_| SnapshotError("invalid entity arena snapshot"))?;
        let components = EntityColumns::from_snapshot(&entities, &snap.components)
            .map_err(|_| SnapshotError("invalid entity columns snapshot"))?;
        let motions = MotionColumns::from_snapshot(&entities, &snap.motions)
            .map_err(|_| SnapshotError("invalid motion columns snapshot"))?;
        let physics = PhysicsColumns::from_snapshot(&entities, &snap.physics)
            .map_err(|_| SnapshotError("invalid physics columns snapshot"))?;
        let weapons = WeaponColumns::from_snapshot(&entities, &snap.weapons)
            .map_err(|_| SnapshotError("invalid weapon columns snapshot"))?;
        let projectiles = ProjectileStore::from_snapshot(&snap.projectiles)
            .map_err(|_| SnapshotError("invalid projectile store snapshot"))?;
        let turrets = TurretColumns::from_snapshot(&entities, &snap.turrets)
            .map_err(|_| SnapshotError("invalid turret columns snapshot"))?;
        let brains = BrainColumns::from_snapshot(&entities, &snap.brains)
            .map_err(|_| SnapshotError("invalid brain columns snapshot"))?;
        let lifecycles = LifecycleColumns::from_snapshot(&entities, &snap.lifecycles)
            .map_err(|_| SnapshotError("invalid lifecycle columns snapshot"))?;
        let debris = DebrisStore::from_snapshot(&snap.debris)
            .map_err(|_| SnapshotError("invalid debris store snapshot"))?;
        let last_tick_death_events = death_events_from_snapshot(
            &entities,
            snap.treasuries.len(),
            &snap.last_tick_death_events,
        )
        .map_err(|_| SnapshotError("invalid death events snapshot"))?;
        let vision = VisionColumns::from_snapshot(&entities, snap.treasuries.len(), &snap.vision)
            .map_err(|_| SnapshotError("invalid vision columns snapshot"))?;
        let shroud = ShroudGrid::from_snapshot(&snap.shroud)
            .map_err(|_| SnapshotError("invalid shroud grid snapshot"))?;
        if !shroud.is_empty()
            && usize::try_from(shroud.player_count()).ok() != Some(snap.treasuries.len())
        {
            return Err(SnapshotError(
                "shroud player count does not match treasuries",
            ));
        }
        let partition = PartitionGrid::from_snapshot(&snap.partition)
            .map_err(|_| SnapshotError("invalid partition grid snapshot"))?;
        let path_grid = PathGrid::from_snapshot(&snap.path_grid)
            .map_err(|_| SnapshotError("invalid path grid snapshot"))?;
        let pathfinder = Pathfinder::from_snapshot(&path_grid, &snap.pathfinder)
            .map_err(|_| SnapshotError("invalid pathfinder snapshot"))?;
        if partition.len() != entities.live_count() {
            return Err(SnapshotError("partition grid does not match entities"));
        }
        let player_count = u32::try_from(snap.treasuries.len()).unwrap_or(u32::MAX);
        for id in entities.iter_alive() {
            let Some(transform) = components.transform(&entities, id) else {
                return Err(SnapshotError("invalid entity columns snapshot"));
            };
            if partition.cell_of(id) != Some(partition_cell_of(transform.position())) {
                return Err(SnapshotError("partition grid does not match entities"));
            }
            let Some(owner) = components.owner(&entities, id) else {
                return Err(SnapshotError("invalid entity columns snapshot"));
            };
            if owner >= player_count {
                return Err(SnapshotError("entity owner out of range"));
            }
        }
        Ok(Self {
            tick: snap.tick,
            rng: LogicRng::from_state(snap.rng_state),
            seed: snap.seed,
            treasuries: snap
                .treasuries
                .iter()
                .map(|&c| PlayerTreasury::new(c))
                .collect(),
            command_queue: snap.pending_commands.iter().cloned().collect(),
            applied_commands: snap.applied_commands,
            rejected_commands: snap.rejected_commands,
            entities,
            components,
            motions,
            physics,
            weapons,
            projectiles,
            turrets,
            brains,
            lifecycles,
            debris,
            last_tick_death_events,
            vision,
            shroud,
            partition,
            path_grid,
            pathfinder,
        })
    }

    /// Canonical state hash over every mutable field of `World`.
    /// Keep in sync with `docs/godot-port/SIM_INVARIANTS.tsv` (INC-P0-004).
    pub fn hash_state(&self) -> u64 {
        let mut w = CanonicalWriter::new();
        self.entities.write_canonical(&mut w);
        self.components.write_canonical(&mut w);
        self.motions.write_canonical(&self.entities, &mut w);
        self.physics.write_canonical(&self.entities, &mut w);
        self.weapons.write_canonical(&self.entities, &mut w);
        self.projectiles.write_canonical(&mut w);
        self.turrets.write_canonical(&self.entities, &mut w);
        self.brains.write_canonical(&self.entities, &mut w);
        self.lifecycles.write_canonical(&self.entities, &mut w);
        self.debris.write_canonical(&mut w);
        write_death_events_canonical(&self.last_tick_death_events, &mut w);
        self.vision.write_canonical(&self.entities, &mut w);
        self.shroud.write_canonical(&mut w);
        self.partition.write_canonical(&mut w);
        self.path_grid.write_canonical(&mut w);
        self.pathfinder.write_canonical(&mut w);
        w.write_u64(self.tick);
        w.write_u64(self.seed);
        for s in self.rng.state() {
            w.write_u64(s);
        }
        w.write_u32(u32::try_from(self.treasuries.len()).unwrap_or(u32::MAX));
        for t in &self.treasuries {
            w.write_u32(t.credits());
        }
        w.write_u32(u32::try_from(self.command_queue.len()).unwrap_or(u32::MAX));
        for cmd in &self.command_queue {
            match cmd {
                SimCommand::GrantCredits { player, amount } => {
                    w.write_u8(1);
                    w.write_u32(*player);
                    w.write_u32(*amount);
                }
                SimCommand::SpendCredits { player, cost } => {
                    w.write_u8(2);
                    w.write_u32(*player);
                    w.write_u32(*cost);
                }
                SimCommand::OrderMove {
                    player,
                    units,
                    target_x_raw,
                    target_y_raw,
                } => {
                    w.write_u8(3);
                    w.write_u32(*player);
                    let count = u32::try_from(units.len()).unwrap_or(u32::MAX);
                    w.write_u32(count);
                    for u in units {
                        w.write_u32(u.slot());
                        w.write_u32(u.generation());
                    }
                    w.write_i32(*target_x_raw);
                    w.write_i32(*target_y_raw);
                }
                SimCommand::OrderAttackMove {
                    player,
                    units,
                    target_x_raw,
                    target_y_raw,
                } => {
                    w.write_u8(4);
                    w.write_u32(*player);
                    let count = u32::try_from(units.len()).unwrap_or(u32::MAX);
                    w.write_u32(count);
                    for u in units {
                        w.write_u32(u.slot());
                        w.write_u32(u.generation());
                    }
                    w.write_i32(*target_x_raw);
                    w.write_i32(*target_y_raw);
                }
                SimCommand::OrderAttack {
                    player,
                    units,
                    target,
                } => {
                    w.write_u8(5);
                    w.write_u32(*player);
                    let count = u32::try_from(units.len()).unwrap_or(u32::MAX);
                    w.write_u32(count);
                    for u in units {
                        w.write_u32(u.slot());
                        w.write_u32(u.generation());
                    }
                    w.write_u32(target.slot());
                    w.write_u32(target.generation());
                }
                SimCommand::OrderStop { player, units } => {
                    w.write_u8(6);
                    w.write_u32(*player);
                    let count = u32::try_from(units.len()).unwrap_or(u32::MAX);
                    w.write_u32(count);
                    for u in units {
                        w.write_u32(u.slot());
                        w.write_u32(u.generation());
                    }
                }
                SimCommand::OrderGuard { player, units } => {
                    w.write_u8(7);
                    w.write_u32(*player);
                    let count = u32::try_from(units.len()).unwrap_or(u32::MAX);
                    w.write_u32(count);
                    for u in units {
                        w.write_u32(u.slot());
                        w.write_u32(u.generation());
                    }
                }
            }
        }
        w.write_u64(self.applied_commands);
        w.write_u64(self.rejected_commands);
        xxhash64(0x4C43_2026_0001_0001, w.as_slice())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scripted_commands_for_tick(tick: u64) -> Vec<SimCommand> {
        let mut out = Vec::new();
        if tick % 7 == 0 {
            out.push(SimCommand::GrantCredits {
                player: (tick % 3) as u32,
                amount: 50,
            });
        }
        if tick % 13 == 0 {
            out.push(SimCommand::SpendCredits {
                player: (tick % 4) as u32,
                cost: 80,
            });
        }
        if tick % 97 == 0 {
            // Intentionally out-of-range player slot to exercise rejection path deterministically.
            out.push(SimCommand::SpendCredits {
                player: 99,
                cost: 1,
            });
        }
        out
    }

    #[test]
    fn treasury_never_goes_negative_and_saturates() {
        let mut t = PlayerTreasury::new(100);
        assert!(t.try_spend(100));
        assert_eq!(t.credits(), 0);
        assert!(!t.try_spend(1));
        assert_eq!(t.credits(), 0);
        t.deposit(u32::MAX);
        t.deposit(10);
        assert_eq!(t.credits(), u32::MAX);
    }

    #[test]
    fn twin_worlds_match_across_2000_ticks_and_diverge_when_tampered() {
        let mut a = World::new(42, 4, 1000);
        let mut b = World::new(42, 4, 1000);
        for t in 0..2_000_u64 {
            for cmd in scripted_commands_for_tick(t) {
                assert!(a.enqueue_command(cmd.clone()));
                assert!(b.enqueue_command(cmd));
            }
            a.step_tick();
            b.step_tick();
            assert_eq!(a.hash_state(), b.hash_state(), "diverged at tick {t}");
        }
        assert!(a.applied_commands > 100);
        assert!(a.rejected_commands > 10);
        let expected_total: u64 = (0..2_000_u64)
            .map(|t| scripted_commands_for_tick(t).len() as u64)
            .sum();
        assert_eq!(a.applied_commands + a.rejected_commands, expected_total);

        // Enqueue without stepping must already affect hash (pending queue is hashed).
        let before = b.hash_state();
        assert!(b.enqueue_command(SimCommand::GrantCredits {
            player: 0,
            amount: 1,
        }));
        assert_ne!(before, b.hash_state());

        // Identical command executed at different ticks diverges in tick/RNG state and hash.
        let mut c = World::new(42, 4, 1000);
        let mut d = World::new(42, 4, 1000);
        assert!(c.enqueue_command(SimCommand::GrantCredits {
            player: 0,
            amount: 5,
        }));
        c.step_tick(); // credits applied at tick 0 -> 1005, now tick 1
        assert_eq!(c.treasury_credits(0), Some(1005));
        assert_eq!(d.treasury_credits(0), Some(1000));
        assert_ne!(c.hash_state(), d.hash_state());
        d.step_tick(); // idle tick advances tick & RNG without applying grant
        assert!(d.enqueue_command(SimCommand::GrantCredits {
            player: 0,
            amount: 5,
        }));
        d.step_tick(); // grant applied at tick 1 -> same balance 1005, but now tick 2
        assert_eq!(c.treasury_credits(0), d.treasury_credits(0));
        assert_ne!(c.hash_state(), d.hash_state());
    }

    #[test]
    fn snapshot_roundtrip_preserves_future_hashes_with_pending_commands()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut original = World::new(99, 4, 500);
        original.step_ticks(250);
        // Non-empty pending queue before snapshot to verify queue order + contents survive save/load.
        assert!(original.enqueue_command(SimCommand::GrantCredits {
            player: 1,
            amount: 33,
        }));
        assert!(original.enqueue_command(SimCommand::SpendCredits {
            player: 2,
            cost: 40,
        }));

        let snap = original.to_snapshot();
        let bytes = serde_json::to_vec(&snap)?;
        let restored_snap: WorldSnapshot = serde_json::from_slice(&bytes)?;
        let mut restored = World::from_snapshot(&restored_snap)?;
        assert_eq!(original.hash_state(), restored.hash_state());

        for t in 250..1_500_u64 {
            for cmd in scripted_commands_for_tick(t) {
                assert!(original.enqueue_command(cmd.clone()));
                assert!(restored.enqueue_command(cmd));
            }
            original.step_tick();
            restored.step_tick();
            assert_eq!(
                original.hash_state(),
                restored.hash_state(),
                "post-load divergence at tick {t}"
            );
        }

        let mut bad_version = original.to_snapshot();
        bad_version.format_version = 999;
        assert!(World::from_snapshot(&bad_version).is_err());
        let mut oversized = original.to_snapshot();
        oversized.treasuries = vec![0_u32; 65];
        assert!(World::from_snapshot(&oversized).is_err());
        let mut zero_rng = original.to_snapshot();
        zero_rng.rng_state = [0_u64; 4];
        assert!(World::from_snapshot(&zero_rng).is_err());
        Ok(())
    }

    #[test]
    fn snapshot_pending_command_limit_is_enforced_and_roundtrips_at_cap() {
        let world = World::new(7, 2, 100);
        let base = world.to_snapshot();
        let cmd = SimCommand::GrantCredits {
            player: 0,
            amount: 1,
        };

        let too_many = WorldSnapshot {
            pending_commands: vec![cmd.clone(); MAX_PENDING_COMMANDS + 1],
            ..base.clone()
        };
        assert!(World::from_snapshot(&too_many).is_err());

        let at_cap = WorldSnapshot {
            pending_commands: vec![cmd; MAX_PENDING_COMMANDS],
            ..base
        };
        let restored = World::from_snapshot(&at_cap);
        assert!(restored.is_ok());
        if let Ok(w) = restored {
            assert_eq!(w.pending_commands(), MAX_PENDING_COMMANDS);
        }
    }

    #[test]
    fn enqueue_command_rejects_when_queue_is_full() {
        let mut world = World::new(7, 2, 100);
        let cmd = SimCommand::GrantCredits {
            player: 0,
            amount: 1,
        };
        for _ in 0..MAX_PENDING_COMMANDS {
            assert!(world.enqueue_command(cmd.clone()));
        }
        assert!(!world.enqueue_command(cmd));
        assert_eq!(world.pending_commands(), MAX_PENDING_COMMANDS);
    }

    #[test]
    fn world_command_count_getters_match_snapshot() -> Result<(), String> {
        let mut world = World::new(42, 2, 100);
        assert_eq!(world.applied_commands(), 0);
        assert_eq!(world.rejected_commands(), 0);
        assert_eq!(world.pending_commands(), 0);
        assert!(world.enqueue_command(SimCommand::GrantCredits {
            player: 0,
            amount: 5,
        }));
        assert!(world.enqueue_command(SimCommand::SpendCredits { player: 9, cost: 1 }));
        world.step_tick();
        assert_eq!(world.applied_commands(), 1);
        assert_eq!(world.rejected_commands(), 1);
        assert_eq!(world.pending_commands(), 0);
        let snapshot = world.to_snapshot();
        assert_eq!(world.applied_commands(), snapshot.applied_commands);
        assert_eq!(world.rejected_commands(), snapshot.rejected_commands);
        Ok(())
    }

    #[test]
    fn spawn_column_alignment_helpers_pad_and_reject_oversized() -> Result<(), String> {
        use crate::brain::BrainError;
        use crate::death::DeathError;
        use crate::motion::MotionError;
        use crate::physics::PhysicsError;
        use crate::shroud::ShroudError;
        use crate::turret::TurretError;
        use crate::weapon::WeaponError;

        let mut arena = EntityArena::new();
        arena.alloc().map_err(|e| e.to_string())?;
        arena.alloc().map_err(|e| e.to_string())?;
        let mut motions = MotionColumns::new();
        let mut physics = PhysicsColumns::new();
        let mut weapons = WeaponColumns::new();
        let mut turrets = TurretColumns::new();
        let mut brains = BrainColumns::new();
        let mut lifecycles = LifecycleColumns::new();
        let mut vision = VisionColumns::new();
        motions.align_to_arena(&arena).map_err(|e| e.to_string())?;
        physics.align_to_arena(&arena).map_err(|e| e.to_string())?;
        weapons.align_to_arena(&arena).map_err(|e| e.to_string())?;
        turrets.align_to_arena(&arena).map_err(|e| e.to_string())?;
        brains.align_to_arena(&arena).map_err(|e| e.to_string())?;
        lifecycles
            .align_to_arena(&arena)
            .map_err(|e| e.to_string())?;
        vision.align_to_arena(&arena).map_err(|e| e.to_string())?;
        assert_eq!(motions.slot_count(), 2);
        assert_eq!(physics.slot_count(), 2);
        assert_eq!(weapons.slot_count(), 2);
        assert_eq!(turrets.slot_count(), 2);
        assert_eq!(brains.slot_count(), 2);
        assert_eq!(lifecycles.slot_count(), 2);
        assert_eq!(vision.slot_count(), 2);

        let empty_arena = EntityArena::new();
        assert_eq!(
            motions.align_to_arena(&empty_arena).err(),
            Some(MotionError::Desynchronized)
        );
        assert_eq!(
            physics.align_to_arena(&empty_arena).err(),
            Some(PhysicsError::Desynchronized)
        );
        assert_eq!(
            weapons.align_to_arena(&empty_arena).err(),
            Some(WeaponError::Desynchronized)
        );
        assert_eq!(
            turrets.align_to_arena(&empty_arena).err(),
            Some(TurretError::Desynchronized)
        );
        assert_eq!(
            brains.align_to_arena(&empty_arena).err(),
            Some(BrainError::Desynchronized)
        );
        assert_eq!(
            lifecycles.align_to_arena(&empty_arena).err(),
            Some(DeathError::Desynchronized)
        );
        assert_eq!(
            vision.align_to_arena(&empty_arena).err(),
            Some(ShroudError::Desynchronized)
        );
        assert_eq!(motions.slot_count(), 2);
        assert_eq!(physics.slot_count(), 2);
        assert_eq!(weapons.slot_count(), 2);
        assert_eq!(turrets.slot_count(), 2);
        assert_eq!(brains.slot_count(), 2);
        assert_eq!(lifecycles.slot_count(), 2);
        assert_eq!(vision.slot_count(), 2);
        Ok(())
    }

    #[test]
    fn spawn_from_template_rejects_desync_without_mutation() -> Result<(), String> {
        use lc_data::{LocomotorsTable, ObjectsTable, WeaponsTable};
        use lc_math::Angle;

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

        let mut world = World::new(42, 2, 100);
        world.entities.alloc().map_err(|e| e.to_string())?;
        let snapshot_before = world.to_snapshot();
        let hash_before = world.hash_state();
        let transform = EntityTransform::new(
            FixedVec2::new(Fixed::from_int(10), Fixed::from_int(20)),
            Fixed::ZERO,
            Angle::ZERO,
        );
        let result = world.spawn_from_template(
            &objects,
            &weapons,
            &locomotors,
            "CoalitionAssaultTrooper",
            0,
            transform,
        );
        assert_eq!(result.err(), Some(SpawnError::Desynchronized));
        assert_eq!(world.to_snapshot(), snapshot_before);
        assert_eq!(world.hash_state(), hash_before);
        Ok(())
    }
}
