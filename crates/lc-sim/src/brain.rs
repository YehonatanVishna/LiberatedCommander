// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic unit AI brain state machine, spatial target acquisition, and columns.

use lc_math::{CanonicalWriter, Fixed, FixedVec2};
use serde::{Deserialize, Serialize};

use crate::combat::UnitKindClass;
use crate::components::EntityColumns;
use crate::entity::{EntityArena, EntityId, MAX_ENTITY_SLOTS};
use crate::motion::MOTION_ARRIVAL_RADIUS_RAW;
use crate::partition::{
    MAX_PARTITION_CELL, MIN_PARTITION_CELL, PARTITION_CELL_SIZE_RAW, PartitionCell, PartitionGrid,
    partition_cell_of,
};
use crate::shroud::ShroudGrid;
use crate::turret::{TurretColumns, TurretState, TurretTarget};
use crate::weapon::{WeaponColumns, WeaponKind, WeaponSlotIndex, WeaponSlotState};

pub const BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION: u32 = 1;
/// Default unit vision range matching `objects.data` (`220.0` world units in Q16.16).
pub const BRAIN_DEFAULT_VISION_RANGE_RAW: i32 = 14_417_920;
pub const BRAIN_DEFAULT_VISION_RANGE: Fixed = Fixed::from_raw(BRAIN_DEFAULT_VISION_RANGE_RAW);
/// Default unit guard range (`220.0` world units in Q16.16).
pub const BRAIN_DEFAULT_GUARD_RANGE_RAW: i32 = 14_417_920;
pub const BRAIN_DEFAULT_GUARD_RANGE: Fixed = Fixed::from_raw(BRAIN_DEFAULT_GUARD_RANGE_RAW);
/// Arrival radius shared with motion waypoint popping (`1.0` world unit in Q16.16).
pub const BRAIN_ARRIVAL_RADIUS_RAW: i32 = MOTION_ARRIVAL_RADIUS_RAW;
pub const BRAIN_ARRIVAL_RADIUS: Fixed = Fixed::from_raw(BRAIN_ARRIVAL_RADIUS_RAW);

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BrainError {
    InvalidConfig,
    InvalidState,
    InvalidEntity,
    AlreadyAttached,
    NotAttached,
    InvalidTarget,
    Desynchronized,
    InvalidSnapshot,
}

impl std::fmt::Display for BrainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let msg = match self {
            Self::InvalidConfig => "invalid brain config",
            Self::InvalidState => "invalid brain state",
            Self::InvalidEntity => "invalid brain entity",
            Self::AlreadyAttached => "brain already attached to entity",
            Self::NotAttached => "brain not attached to entity",
            Self::InvalidTarget => "invalid brain target",
            Self::Desynchronized => "brain columns desynchronized from world state",
            Self::InvalidSnapshot => "invalid brain columns snapshot",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for BrainError {}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BrainOrder {
    Idle,
    MoveTo(FixedVec2),
    AttackMove(FixedVec2),
    AttackTarget(EntityId),
    Guard(FixedVec2),
}

impl BrainOrder {
    pub const fn kind_code(self) -> u8 {
        match self {
            Self::Idle => 0,
            Self::MoveTo(_) => 1,
            Self::AttackMove(_) => 2,
            Self::AttackTarget(_) => 3,
            Self::Guard(_) => 4,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::MoveTo(_) => "move_to",
            Self::AttackMove(_) => "attack_move",
            Self::AttackTarget(_) => "attack_target",
            Self::Guard(_) => "guard",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BrainConfig {
    pub vision_range: Fixed,
    pub guard_range: Fixed,
    pub auto_acquire: bool,
    pub can_move: bool,
    pub weapon_slot: WeaponSlotIndex,
}

impl Default for BrainConfig {
    fn default() -> Self {
        Self {
            vision_range: BRAIN_DEFAULT_VISION_RANGE,
            guard_range: BRAIN_DEFAULT_GUARD_RANGE,
            auto_acquire: true,
            can_move: true,
            weapon_slot: WeaponSlotIndex::Primary,
        }
    }
}

impl BrainConfig {
    pub fn validate(&self) -> Result<(), BrainError> {
        if self.vision_range < Fixed::ZERO || self.guard_range < Fixed::ZERO {
            return Err(BrainError::InvalidConfig);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrainState {
    config: BrainConfig,
    order: BrainOrder,
    acquired_target: Option<EntityId>,
}

impl BrainState {
    pub fn new(config: BrainConfig) -> Result<Self, BrainError> {
        config.validate()?;
        Ok(Self {
            config,
            order: BrainOrder::Idle,
            acquired_target: None,
        })
    }

    pub fn from_parts(
        config: BrainConfig,
        order: BrainOrder,
        acquired_target: Option<EntityId>,
    ) -> Result<Self, BrainError> {
        config.validate()?;
        if !config.can_move && matches!(order, BrainOrder::MoveTo(_) | BrainOrder::AttackMove(_)) {
            return Err(BrainError::InvalidState);
        }
        match order {
            BrainOrder::AttackTarget(tid) => {
                if !valid_entity_id_bounds(tid) {
                    return Err(BrainError::InvalidTarget);
                }
                if acquired_target.is_some() {
                    return Err(BrainError::InvalidState);
                }
            }
            BrainOrder::MoveTo(_) => {
                if acquired_target.is_some() {
                    return Err(BrainError::InvalidState);
                }
            }
            BrainOrder::Idle | BrainOrder::AttackMove(_) | BrainOrder::Guard(_) => {
                if let Some(tid) = acquired_target {
                    if !config.auto_acquire {
                        return Err(BrainError::InvalidState);
                    }
                    if !valid_entity_id_bounds(tid) {
                        return Err(BrainError::InvalidTarget);
                    }
                }
            }
        }
        Ok(Self {
            config,
            order,
            acquired_target,
        })
    }

    pub fn set_order(&mut self, order: BrainOrder) -> Result<(), BrainError> {
        if !self.config.can_move
            && matches!(order, BrainOrder::MoveTo(_) | BrainOrder::AttackMove(_))
        {
            return Err(BrainError::InvalidState);
        }
        if let BrainOrder::AttackTarget(tid) = order
            && !valid_entity_id_bounds(tid)
        {
            return Err(BrainError::InvalidTarget);
        }
        self.order = order;
        self.acquired_target = None;
        Ok(())
    }

    pub fn stop(&mut self) {
        self.order = BrainOrder::Idle;
        self.acquired_target = None;
    }

    pub const fn config(&self) -> &BrainConfig {
        &self.config
    }

    pub const fn order(&self) -> BrainOrder {
        self.order
    }

    pub const fn acquired_target(&self) -> Option<EntityId> {
        self.acquired_target
    }

    pub const fn effective_target(&self) -> Option<EntityId> {
        match self.order {
            BrainOrder::AttackTarget(tid) => Some(tid),
            _ => self.acquired_target,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TargetQuery {
    pub attacker: EntityId,
    pub search_origin: FixedVec2,
    pub search_radius: Fixed,
    pub weapon: WeaponKind,
}

#[derive(Copy, Clone, Debug)]
pub struct BrainContext<'a> {
    pub arena: &'a EntityArena,
    pub components: &'a EntityColumns,
    pub partition: &'a PartitionGrid,
    pub weapons: &'a WeaponColumns,
    pub shroud: &'a ShroudGrid,
}

fn valid_entity_id_bounds(id: EntityId) -> bool {
    usize::try_from(id.slot()).is_ok_and(|s| s < MAX_ENTITY_SLOTS) && id.generation() >= 1
}

fn dist_sq_u128(a: FixedVec2, b: FixedVec2) -> u128 {
    let dx = (i128::from(b.x.to_raw()) - i128::from(a.x.to_raw())).unsigned_abs();
    let dy = (i128::from(b.y.to_raw()) - i128::from(a.y.to_raw())).unsigned_abs();
    dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))
}

fn radius_sq_u128(radius: Fixed) -> u128 {
    let r = u128::try_from(radius.max(Fixed::ZERO).to_raw()).unwrap_or(0);
    r.saturating_mul(r)
}

fn clamp_cell_axis(value: i64, cell_size: i64) -> i32 {
    let min_c = i64::from(MIN_PARTITION_CELL);
    let max_c = i64::from(MAX_PARTITION_CELL);
    let clamped = value.div_euclid(cell_size).clamp(min_c, max_c);
    i32::try_from(clamped).unwrap_or(if clamped < 0 {
        MIN_PARTITION_CELL
    } else {
        MAX_PARTITION_CELL
    })
}

fn clamped_search_cells(origin: FixedVec2, radius: Fixed) -> (PartitionCell, PartitionCell) {
    let ox = i64::from(origin.x.to_raw());
    let oy = i64::from(origin.y.to_raw());
    let r = i64::from(radius.max(Fixed::ZERO).to_raw());
    let cell_size = i64::from(PARTITION_CELL_SIZE_RAW);
    let min_cell = PartitionCell {
        x: clamp_cell_axis(ox - r, cell_size),
        y: clamp_cell_axis(oy - r, cell_size),
    };
    let max_cell = PartitionCell {
        x: clamp_cell_axis(ox + r, cell_size),
        y: clamp_cell_axis(oy + r, cell_size),
    };
    (min_cell, max_cell)
}

pub fn is_within_radius_2d(origin: FixedVec2, point: FixedVec2, radius: Fixed) -> bool {
    if radius < Fixed::ZERO {
        return false;
    }
    dist_sq_u128(origin, point) <= radius_sq_u128(radius)
}

pub fn acquire_nearest_enemy<F>(
    query: &TargetQuery,
    arena: &EntityArena,
    components: &EntityColumns,
    partition: &PartitionGrid,
    shroud: &ShroudGrid,
    mut target_kind: F,
) -> Result<Option<EntityId>, BrainError>
where
    F: FnMut(EntityId) -> UnitKindClass,
{
    if components.slot_count() != arena.slot_count() || partition.len() != arena.live_count() {
        return Err(BrainError::Desynchronized);
    }
    if query.search_radius < Fixed::ZERO {
        return Err(BrainError::InvalidConfig);
    }
    if !arena.is_alive(query.attacker) {
        return Err(BrainError::InvalidEntity);
    }
    let attacker_owner = components
        .owner(arena, query.attacker)
        .ok_or(BrainError::Desynchronized)?;
    if !shroud.is_empty() && attacker_owner >= shroud.player_count() {
        return Err(BrainError::Desynchronized);
    }
    let (min_cell, max_cell) = clamped_search_cells(query.search_origin, query.search_radius);
    let candidates = partition.query_cells(min_cell, max_cell);
    let radius_sq = radius_sq_u128(query.search_radius);
    let profile = query.weapon.profile();

    let mut best: Option<(u128, EntityId)> = None;
    for cand in candidates {
        if cand == query.attacker {
            continue;
        }
        if !arena.is_alive(cand) {
            return Err(BrainError::Desynchronized);
        }
        let cand_owner = components
            .owner(arena, cand)
            .ok_or(BrainError::Desynchronized)?;
        if !shroud.is_empty() && cand_owner >= shroud.player_count() {
            return Err(BrainError::Desynchronized);
        }
        let cand_transform = components
            .transform(arena, cand)
            .ok_or(BrainError::Desynchronized)?;
        let cand_health = components
            .health(arena, cand)
            .ok_or(BrainError::Desynchronized)?;
        if cand_owner == attacker_owner || cand_health.is_effectively_dead() {
            continue;
        }
        if !shroud.is_position_visible_for_targeting(attacker_owner, cand_transform.position()) {
            continue;
        }
        if !profile.can_target_domain(cand_transform.altitude() > Fixed::ZERO, target_kind(cand)) {
            continue;
        }
        let d_sq = dist_sq_u128(query.search_origin, cand_transform.position());
        if d_sq > radius_sq {
            continue;
        }
        if best.is_none_or(|(best_d, best_id)| (d_sq, cand) < (best_d, best_id)) {
            best = Some((d_sq, cand));
        }
    }
    Ok(best.map(|(_, id)| id))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrainConfigSnapshot {
    pub vision_range_raw: i32,
    pub guard_range_raw: i32,
    pub auto_acquire: bool,
    pub can_move: bool,
    pub weapon_slot: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrainEntityIdSnapshot {
    pub slot: u32,
    pub generation: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum BrainOrderSnapshot {
    Idle,
    MoveTo { x: i32, y: i32 },
    AttackMove { x: i32, y: i32 },
    AttackTarget { slot: u32, generation: u32 },
    Guard { x: i32, y: i32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrainSlotSnapshot {
    pub owner_generation: u32,
    pub config: BrainConfigSnapshot,
    pub order: BrainOrderSnapshot,
    pub acquired_target: Option<BrainEntityIdSnapshot>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrainColumnsSnapshot {
    pub format_version: u32,
    pub slots: Vec<Option<BrainSlotSnapshot>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BrainEntry {
    owner: EntityId,
    state: BrainState,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrainColumns {
    slots: Vec<Option<BrainEntry>>,
}

impl BrainColumns {
    pub const fn new() -> Self {
        Self { slots: Vec::new() }
    }

    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    pub fn live_count(&self) -> usize {
        self.slots.iter().filter(|slot| slot.is_some()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.live_count() == 0
    }

    pub fn attach(
        &mut self,
        arena: &EntityArena,
        id: EntityId,
        state: BrainState,
    ) -> Result<(), BrainError> {
        if self.slots.len() > arena.slot_count() {
            return Err(BrainError::Desynchronized);
        }
        if !arena.is_alive(id) {
            return Err(BrainError::InvalidEntity);
        }
        let slot_idx = usize::try_from(id.slot()).map_err(|_| BrainError::InvalidEntity)?;
        if slot_idx >= arena.slot_count() {
            return Err(BrainError::InvalidEntity);
        }
        let already_attached = matches!(
            self.slots.get(slot_idx),
            Some(Some(existing)) if existing.owner == id
        );
        if already_attached {
            return Err(BrainError::AlreadyAttached);
        }
        if state.effective_target() == Some(id) {
            return Err(BrainError::InvalidTarget);
        }
        if self.slots.len() < arena.slot_count() {
            self.slots.resize(arena.slot_count(), None);
        }
        let Some(slot) = self.slots.get_mut(slot_idx) else {
            return Err(BrainError::InvalidEntity);
        };
        *slot = Some(BrainEntry { owner: id, state });
        Ok(())
    }

    pub fn detach(&mut self, id: EntityId) -> bool {
        let Ok(slot_idx) = usize::try_from(id.slot()) else {
            return false;
        };
        let Some(entry) = self.slots.get_mut(slot_idx) else {
            return false;
        };
        let matches_owner = matches!(entry.as_ref(), Some(existing) if existing.owner == id);
        if matches_owner {
            *entry = None;
            true
        } else {
            false
        }
    }

    pub fn get(&self, arena: &EntityArena, id: EntityId) -> Option<&BrainState> {
        if !arena.is_alive(id) {
            return None;
        }
        let slot_idx = usize::try_from(id.slot()).ok()?;
        match self.slots.get(slot_idx) {
            Some(Some(entry)) if entry.owner == id => Some(&entry.state),
            _ => None,
        }
    }

    pub fn set_order(
        &mut self,
        arena: &EntityArena,
        id: EntityId,
        order: BrainOrder,
    ) -> Result<(), BrainError> {
        if self.slots.len() > arena.slot_count() {
            return Err(BrainError::Desynchronized);
        }
        if !arena.is_alive(id) {
            return Err(BrainError::InvalidEntity);
        }
        if let BrainOrder::AttackTarget(tid) = order
            && (!valid_entity_id_bounds(tid) || tid == id)
        {
            return Err(BrainError::InvalidTarget);
        }
        let slot_idx = usize::try_from(id.slot()).map_err(|_| BrainError::InvalidEntity)?;
        match self.slots.get_mut(slot_idx) {
            Some(Some(entry)) if entry.owner == id => entry.state.set_order(order),
            _ => Err(BrainError::NotAttached),
        }
    }

    pub fn stop(&mut self, arena: &EntityArena, id: EntityId) -> Result<(), BrainError> {
        if self.slots.len() > arena.slot_count() {
            return Err(BrainError::Desynchronized);
        }
        if !arena.is_alive(id) {
            return Err(BrainError::InvalidEntity);
        }
        let slot_idx = usize::try_from(id.slot()).map_err(|_| BrainError::InvalidEntity)?;
        match self.slots.get_mut(slot_idx) {
            Some(Some(entry)) if entry.owner == id => {
                entry.state.stop();
                Ok(())
            }
            _ => Err(BrainError::NotAttached),
        }
    }

    pub fn advance_all<F>(
        &mut self,
        ctx: &BrainContext<'_>,
        turrets: &mut TurretColumns,
        mut target_kind: F,
    ) -> Result<u32, BrainError>
    where
        F: FnMut(EntityId) -> UnitKindClass,
    {
        let arena = ctx.arena;
        let components = ctx.components;
        let partition = ctx.partition;
        let weapons = ctx.weapons;
        if self.slots.len() != arena.slot_count()
            || components.slot_count() != arena.slot_count()
            || partition.len() != arena.live_count()
            || weapons.slot_count() > arena.slot_count()
            || turrets.slot_count() > arena.slot_count()
        {
            return Err(BrainError::Desynchronized);
        }
        let alive_ids: Vec<EntityId> = arena.iter_alive().collect();
        for &id in &alive_ids {
            let Some(transform) = components.transform(arena, id) else {
                return Err(BrainError::Desynchronized);
            };
            let Some(owner) = components.owner(arena, id) else {
                return Err(BrainError::Desynchronized);
            };
            if components.health(arena, id).is_none() {
                return Err(BrainError::Desynchronized);
            }
            if !ctx.shroud.is_empty() && owner >= ctx.shroud.player_count() {
                return Err(BrainError::Desynchronized);
            }
            if partition.cell_of(id) != Some(partition_cell_of(transform.position())) {
                return Err(BrainError::Desynchronized);
            }
        }

        let mut processed = 0_u32;
        for id in alive_ids {
            let slot_idx = usize::try_from(id.slot()).map_err(|_| BrainError::Desynchronized)?;
            let (config, mut order, mut acquired) = match self.slots.get(slot_idx) {
                Some(Some(entry)) if entry.owner == id => (
                    entry.state.config,
                    entry.state.order,
                    entry.state.acquired_target,
                ),
                _ => continue,
            };
            let Some(self_health) = components.health(arena, id) else {
                return Err(BrainError::Desynchronized);
            };
            if self_health.is_effectively_dead() {
                continue;
            }
            processed = processed.saturating_add(1);

            let Some(self_owner) = components.owner(arena, id) else {
                return Err(BrainError::Desynchronized);
            };
            let Some(self_transform) = components.transform(arena, id) else {
                return Err(BrainError::Desynchronized);
            };
            let self_pos = self_transform.position();
            let active_weapon = weapons
                .get(arena, id)
                .and_then(|ws| ws.slot(config.weapon_slot))
                .map(WeaponSlotState::weapon);

            let valid_hostile = |tid: EntityId, tk: &mut F| -> Option<FixedVec2> {
                if tid == id || !arena.is_alive(tid) {
                    return None;
                }
                if components.owner(arena, tid)? == self_owner {
                    return None;
                }
                if components.health(arena, tid)?.is_effectively_dead() {
                    return None;
                }
                let t_transform = components.transform(arena, tid)?;
                if !ctx
                    .shroud
                    .is_position_visible_for_targeting(self_owner, t_transform.position())
                {
                    return None;
                }
                if let Some(wep) = active_weapon
                    && !wep
                        .profile()
                        .can_target_domain(t_transform.altitude() > Fixed::ZERO, tk(tid))
                {
                    return None;
                }
                Some(t_transform.position())
            };

            match order {
                BrainOrder::MoveTo(dest) => {
                    if is_within_radius_2d(self_pos, dest, BRAIN_ARRIVAL_RADIUS) {
                        order = BrainOrder::Idle;
                    }
                }
                BrainOrder::AttackTarget(tid) => {
                    if valid_hostile(tid, &mut target_kind).is_none() {
                        order = BrainOrder::Idle;
                    }
                }
                BrainOrder::Idle => {
                    if let Some(tid) = acquired
                        && (active_weapon.is_none()
                            || valid_hostile(tid, &mut target_kind).is_none_or(|p| {
                                !is_within_radius_2d(self_pos, p, config.vision_range)
                            }))
                    {
                        acquired = None;
                    }
                    if acquired.is_none()
                        && config.auto_acquire
                        && let Some(wep) = active_weapon
                    {
                        let query = TargetQuery {
                            attacker: id,
                            search_origin: self_pos,
                            search_radius: config.vision_range,
                            weapon: wep,
                        };
                        acquired = acquire_nearest_enemy(
                            &query,
                            arena,
                            components,
                            partition,
                            ctx.shroud,
                            &mut target_kind,
                        )?;
                    }
                }
                BrainOrder::AttackMove(dest) => {
                    if let Some(tid) = acquired
                        && (active_weapon.is_none()
                            || valid_hostile(tid, &mut target_kind).is_none_or(|p| {
                                !is_within_radius_2d(self_pos, p, config.vision_range)
                            }))
                    {
                        acquired = None;
                    }
                    if acquired.is_none()
                        && config.auto_acquire
                        && let Some(wep) = active_weapon
                    {
                        let query = TargetQuery {
                            attacker: id,
                            search_origin: self_pos,
                            search_radius: config.vision_range,
                            weapon: wep,
                        };
                        acquired = acquire_nearest_enemy(
                            &query,
                            arena,
                            components,
                            partition,
                            ctx.shroud,
                            &mut target_kind,
                        )?;
                    }
                    if acquired.is_none()
                        && is_within_radius_2d(self_pos, dest, BRAIN_ARRIVAL_RADIUS)
                    {
                        order = BrainOrder::Idle;
                    }
                }
                BrainOrder::Guard(anchor) => {
                    if let Some(tid) = acquired
                        && (active_weapon.is_none()
                            || valid_hostile(tid, &mut target_kind).is_none_or(|p| {
                                !is_within_radius_2d(anchor, p, config.guard_range)
                            }))
                    {
                        acquired = None;
                    }
                    if acquired.is_none()
                        && config.auto_acquire
                        && let Some(wep) = active_weapon
                    {
                        let query = TargetQuery {
                            attacker: id,
                            search_origin: anchor,
                            search_radius: config.guard_range,
                            weapon: wep,
                        };
                        acquired = acquire_nearest_enemy(
                            &query,
                            arena,
                            components,
                            partition,
                            ctx.shroud,
                            &mut target_kind,
                        )?;
                    }
                }
            }

            let Some(Some(entry)) = self.slots.get_mut(slot_idx) else {
                return Err(BrainError::Desynchronized);
            };
            entry.state.order = order;
            entry.state.acquired_target = acquired;
            let effective = entry.state.effective_target();

            let current_target = turrets.get(arena, id).map(TurretState::target);
            if let Some(current_target) = current_target {
                match effective {
                    Some(tid) => {
                        if current_target != Some(TurretTarget::Entity(tid)) {
                            let _ = turrets.set_target(arena, id, TurretTarget::Entity(tid));
                        }
                    }
                    None => {
                        // Brain owns turret target selection when attached.
                        if current_target.is_some() {
                            let _ = turrets.clear_target(arena, id);
                        }
                    }
                }
            }
        }
        Ok(processed)
    }

    pub(crate) fn align_to_arena(&mut self, arena: &EntityArena) -> Result<(), BrainError> {
        if self.slots.len() > arena.slot_count() {
            return Err(BrainError::Desynchronized);
        }
        self.slots.resize(arena.slot_count(), None);
        Ok(())
    }

    pub fn to_snapshot(&self, arena: &EntityArena) -> BrainColumnsSnapshot {
        let mut slots: Vec<Option<BrainSlotSnapshot>> = self
            .slots
            .iter()
            .map(|entry| entry.as_ref().map(entry_to_snapshot))
            .collect();
        let arena_slots = arena.slot_count();
        if slots.len() < arena_slots {
            slots.resize(arena_slots, None);
        }
        BrainColumnsSnapshot {
            format_version: BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots,
        }
    }

    pub fn from_snapshot(
        arena: &EntityArena,
        snap: &BrainColumnsSnapshot,
    ) -> Result<Self, BrainError> {
        if snap.format_version != BRAIN_COLUMNS_SNAPSHOT_FORMAT_VERSION {
            return Err(BrainError::InvalidSnapshot);
        }
        if snap.slots.len() > MAX_ENTITY_SLOTS || snap.slots.len() != arena.slot_count() {
            return Err(BrainError::InvalidSnapshot);
        }
        let arena_snap = arena.to_snapshot();
        let mut in_free = vec![false; arena_snap.slots.len()];
        for index in &arena_snap.free_list {
            if let Ok(slot_index) = usize::try_from(*index)
                && let Some(flag) = in_free.get_mut(slot_index)
            {
                *flag = true;
            }
        }
        let mut slots = Vec::with_capacity(snap.slots.len());
        for (idx, slot_snap) in snap.slots.iter().enumerate() {
            let Some(slot_snap) = slot_snap else {
                slots.push(None);
                continue;
            };
            let Some(arena_slot) = arena_snap.slots.get(idx) else {
                return Err(BrainError::InvalidSnapshot);
            };
            if slot_snap.owner_generation == 0 || slot_snap.owner_generation > arena_slot.generation
            {
                return Err(BrainError::InvalidSnapshot);
            }
            let is_reusable_dead = in_free.get(idx).copied().unwrap_or(false);
            if slot_snap.owner_generation == arena_slot.generation
                && !arena_slot.alive
                && is_reusable_dead
            {
                return Err(BrainError::InvalidSnapshot);
            }
            let config = config_from_snapshot(&slot_snap.config)?;
            let order = order_from_snapshot(&slot_snap.order)?;
            let acquired_target = entity_id_from_snapshot(slot_snap.acquired_target.as_ref())?;
            let state = BrainState::from_parts(config, order, acquired_target)
                .map_err(|_| BrainError::InvalidSnapshot)?;
            let slot_u32 = u32::try_from(idx).map_err(|_| BrainError::InvalidSnapshot)?;
            let owner = EntityId::new(slot_u32, slot_snap.owner_generation);
            if state.effective_target() == Some(owner) {
                return Err(BrainError::InvalidSnapshot);
            }
            slots.push(Some(BrainEntry { owner, state }));
        }
        Ok(Self { slots })
    }

    pub fn write_canonical(&self, arena: &EntityArena, w: &mut CanonicalWriter) {
        let slot_len = self.slots.len().max(arena.slot_count());
        w.write_u32(u32::try_from(slot_len).unwrap_or(u32::MAX));
        for idx in 0..slot_len {
            match self.slots.get(idx).and_then(Option::as_ref) {
                None => w.write_bool(false),
                Some(entry) => {
                    w.write_bool(true);
                    w.write_u32(entry.owner.generation());
                    let cfg = &entry.state.config;
                    w.write_i32(cfg.vision_range.to_raw());
                    w.write_i32(cfg.guard_range.to_raw());
                    w.write_bool(cfg.auto_acquire);
                    w.write_bool(cfg.can_move);
                    w.write_u8(cfg.weapon_slot.code());
                    w.write_u8(entry.state.order.kind_code());
                    match entry.state.order {
                        BrainOrder::Idle => {}
                        BrainOrder::MoveTo(p)
                        | BrainOrder::AttackMove(p)
                        | BrainOrder::Guard(p) => {
                            w.write_i32(p.x.to_raw());
                            w.write_i32(p.y.to_raw());
                        }
                        BrainOrder::AttackTarget(tid) => {
                            w.write_u32(tid.slot());
                            w.write_u32(tid.generation());
                        }
                    }
                    match entry.state.acquired_target {
                        None => w.write_bool(false),
                        Some(tid) => {
                            w.write_bool(true);
                            w.write_u32(tid.slot());
                            w.write_u32(tid.generation());
                        }
                    }
                }
            }
        }
    }
}

fn entry_to_snapshot(entry: &BrainEntry) -> BrainSlotSnapshot {
    let cfg = &entry.state.config;
    BrainSlotSnapshot {
        owner_generation: entry.owner.generation(),
        config: BrainConfigSnapshot {
            vision_range_raw: cfg.vision_range.to_raw(),
            guard_range_raw: cfg.guard_range.to_raw(),
            auto_acquire: cfg.auto_acquire,
            can_move: cfg.can_move,
            weapon_slot: cfg.weapon_slot.code(),
        },
        order: match entry.state.order {
            BrainOrder::Idle => BrainOrderSnapshot::Idle,
            BrainOrder::MoveTo(p) => BrainOrderSnapshot::MoveTo {
                x: p.x.to_raw(),
                y: p.y.to_raw(),
            },
            BrainOrder::AttackMove(p) => BrainOrderSnapshot::AttackMove {
                x: p.x.to_raw(),
                y: p.y.to_raw(),
            },
            BrainOrder::AttackTarget(tid) => BrainOrderSnapshot::AttackTarget {
                slot: tid.slot(),
                generation: tid.generation(),
            },
            BrainOrder::Guard(p) => BrainOrderSnapshot::Guard {
                x: p.x.to_raw(),
                y: p.y.to_raw(),
            },
        },
        acquired_target: entry
            .state
            .acquired_target
            .map(|tid| BrainEntityIdSnapshot {
                slot: tid.slot(),
                generation: tid.generation(),
            }),
    }
}

fn config_from_snapshot(snap: &BrainConfigSnapshot) -> Result<BrainConfig, BrainError> {
    let weapon_slot =
        WeaponSlotIndex::from_code(snap.weapon_slot).ok_or(BrainError::InvalidSnapshot)?;
    Ok(BrainConfig {
        vision_range: Fixed::from_raw(snap.vision_range_raw),
        guard_range: Fixed::from_raw(snap.guard_range_raw),
        auto_acquire: snap.auto_acquire,
        can_move: snap.can_move,
        weapon_slot,
    })
}

fn order_from_snapshot(snap: &BrainOrderSnapshot) -> Result<BrainOrder, BrainError> {
    match snap {
        BrainOrderSnapshot::Idle => Ok(BrainOrder::Idle),
        BrainOrderSnapshot::MoveTo { x, y } => Ok(BrainOrder::MoveTo(FixedVec2::new(
            Fixed::from_raw(*x),
            Fixed::from_raw(*y),
        ))),
        BrainOrderSnapshot::AttackMove { x, y } => Ok(BrainOrder::AttackMove(FixedVec2::new(
            Fixed::from_raw(*x),
            Fixed::from_raw(*y),
        ))),
        BrainOrderSnapshot::AttackTarget { slot, generation } => {
            let id = EntityId::new(*slot, *generation);
            if !valid_entity_id_bounds(id) {
                return Err(BrainError::InvalidSnapshot);
            }
            Ok(BrainOrder::AttackTarget(id))
        }
        BrainOrderSnapshot::Guard { x, y } => Ok(BrainOrder::Guard(FixedVec2::new(
            Fixed::from_raw(*x),
            Fixed::from_raw(*y),
        ))),
    }
}

fn entity_id_from_snapshot(
    snap: Option<&BrainEntityIdSnapshot>,
) -> Result<Option<EntityId>, BrainError> {
    let Some(s) = snap else {
        return Ok(None);
    };
    let id = EntityId::new(s.slot, s.generation);
    if !valid_entity_id_bounds(id) {
        return Err(BrainError::InvalidSnapshot);
    }
    Ok(Some(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::{
        ArmorId, DamageInput, DamageType, DamageableState, default_armor_table,
        default_damage_rules,
    };
    use crate::components::EntityTransform;
    use crate::entity::{EntityArenaSnapshot, EntitySlotSnapshot};
    use crate::shroud::{SHROUD_GRID_SNAPSHOT_FORMAT_VERSION, ShroudGridSnapshot};
    use crate::turret::TurretConfig;
    use crate::weapon::WeaponSetState;
    use lc_math::{Angle, CanonicalWriter};

    static EMPTY_SHROUD: ShroudGrid = ShroudGrid::empty();

    fn shroud_grid_from_statuses(
        width: u32,
        height: u32,
        players: u32,
        statuses: Vec<u8>,
    ) -> Result<ShroudGrid, String> {
        let cells = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .ok_or_else(|| "invalid grid dimensions".to_string())?;
        let player_count =
            usize::try_from(players).map_err(|_| "invalid player count".to_string())?;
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

    fn plane_index(width: u32, height: u32, player: u32, x: u32, y: u32) -> usize {
        usize::try_from(player * height * width + y * width + x).unwrap_or(0)
    }

    fn vec2_raw(x: i32, y: i32) -> FixedVec2 {
        FixedVec2::new(Fixed::from_raw(x), Fixed::from_raw(y))
    }

    fn test_ctx<'a>(
        arena: &'a EntityArena,
        components: &'a EntityColumns,
        partition: &'a PartitionGrid,
        weapons: &'a WeaponColumns,
    ) -> BrainContext<'a> {
        BrainContext {
            arena,
            components,
            partition,
            weapons,
            shroud: &EMPTY_SHROUD,
        }
    }

    fn spawn_unit(
        arena: &mut EntityArena,
        components: &mut EntityColumns,
        partition: &mut PartitionGrid,
        pos: FixedVec2,
        alt_raw: i32,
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
                EntityTransform::new(pos, Fixed::from_raw(alt_raw), Angle::ZERO),
                owner,
                1,
                hp,
            )
            .map_err(|e| e.to_string())?;
        partition.insert(id, pos).map_err(|e| e.to_string())?;
        Ok(id)
    }

    fn kill_unit(
        arena: &EntityArena,
        components: &mut EntityColumns,
        id: EntityId,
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
                1,
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn canonical_bytes(cols: &BrainColumns, arena: &EntityArena) -> Vec<u8> {
        let mut w = CanonicalWriter::new();
        cols.write_canonical(arena, &mut w);
        w.as_slice().to_vec()
    }

    #[test]
    fn brain_config_defaults_and_state_invariants() -> Result<(), String> {
        assert_eq!(BRAIN_DEFAULT_VISION_RANGE_RAW, 14_417_920);
        assert_eq!(BRAIN_DEFAULT_GUARD_RANGE_RAW, 14_417_920);
        assert_eq!(BRAIN_ARRIVAL_RADIUS_RAW, 65_536);

        let cfg = BrainConfig::default();
        assert_eq!(cfg.vision_range, Fixed::from_raw(14_417_920));
        assert_eq!(cfg.guard_range, Fixed::from_raw(14_417_920));
        assert!(cfg.auto_acquire);
        assert!(cfg.can_move);
        assert_eq!(cfg.weapon_slot, WeaponSlotIndex::Primary);
        cfg.validate().map_err(|e| e.to_string())?;

        assert_eq!(
            BrainState::new(BrainConfig {
                vision_range: Fixed::from_raw(-1),
                ..cfg
            }),
            Err(BrainError::InvalidConfig)
        );
        assert_eq!(
            BrainState::new(BrainConfig {
                guard_range: Fixed::from_raw(-1),
                ..cfg
            }),
            Err(BrainError::InvalidConfig)
        );

        let immob = BrainConfig {
            can_move: false,
            ..cfg
        };
        let no_acq = BrainConfig {
            auto_acquire: false,
            ..cfg
        };
        let valid_tid = EntityId::new(1, 1);
        let oob_slot = u32::try_from(MAX_ENTITY_SLOTS).unwrap_or(u32::MAX);

        assert_eq!(
            BrainState::from_parts(immob, BrainOrder::MoveTo(FixedVec2::ZERO), None),
            Err(BrainError::InvalidState)
        );
        assert_eq!(
            BrainState::from_parts(immob, BrainOrder::AttackMove(FixedVec2::ZERO), None),
            Err(BrainError::InvalidState)
        );
        assert_eq!(
            BrainState::from_parts(cfg, BrainOrder::MoveTo(FixedVec2::ZERO), Some(valid_tid)),
            Err(BrainError::InvalidState)
        );
        assert_eq!(
            BrainState::from_parts(cfg, BrainOrder::AttackTarget(valid_tid), Some(valid_tid)),
            Err(BrainError::InvalidState)
        );
        assert_eq!(
            BrainState::from_parts(no_acq, BrainOrder::Idle, Some(valid_tid)),
            Err(BrainError::InvalidState)
        );
        assert_eq!(
            BrainState::from_parts(cfg, BrainOrder::AttackTarget(EntityId::new(0, 0)), None),
            Err(BrainError::InvalidTarget)
        );
        assert_eq!(
            BrainState::from_parts(
                cfg,
                BrainOrder::AttackTarget(EntityId::new(oob_slot, 1)),
                None
            ),
            Err(BrainError::InvalidTarget)
        );
        assert_eq!(
            BrainState::from_parts(cfg, BrainOrder::Idle, Some(EntityId::new(oob_slot, 1))),
            Err(BrainError::InvalidTarget)
        );

        let mut state =
            BrainState::from_parts(immob, BrainOrder::Guard(FixedVec2::ZERO), Some(valid_tid))
                .map_err(|e| e.to_string())?;
        assert_eq!(state.effective_target(), Some(valid_tid));
        assert_eq!(
            state.set_order(BrainOrder::MoveTo(vec2_raw(10, 20))),
            Err(BrainError::InvalidState)
        );
        assert_eq!(state.order(), BrainOrder::Guard(FixedVec2::ZERO));
        assert_eq!(state.acquired_target(), Some(valid_tid));

        state
            .set_order(BrainOrder::AttackTarget(EntityId::new(2, 3)))
            .map_err(|e| e.to_string())?;
        assert_eq!(state.order(), BrainOrder::AttackTarget(EntityId::new(2, 3)));
        assert_eq!(state.acquired_target(), None);
        assert_eq!(state.effective_target(), Some(EntityId::new(2, 3)));
        assert_eq!(state.order().kind_code(), 3);
        assert_eq!(state.order().as_str(), "attack_target");

        // Also test MoveTo/AttackMove/Guard/Idle/AttackTarget kind codes & names.
        assert_eq!(BrainOrder::Idle.kind_code(), 0);
        assert_eq!(BrainOrder::Idle.as_str(), "idle");
        assert_eq!(BrainOrder::MoveTo(FixedVec2::ZERO).kind_code(), 1);
        assert_eq!(BrainOrder::MoveTo(FixedVec2::ZERO).as_str(), "move_to");
        assert_eq!(BrainOrder::AttackMove(FixedVec2::ZERO).kind_code(), 2);
        assert_eq!(
            BrainOrder::AttackMove(FixedVec2::ZERO).as_str(),
            "attack_move"
        );
        assert_eq!(BrainOrder::Guard(FixedVec2::ZERO).kind_code(), 4);
        assert_eq!(BrainOrder::Guard(FixedVec2::ZERO).as_str(), "guard");

        state.stop();
        assert_eq!(state.order(), BrainOrder::Idle);
        assert_eq!(state.acquired_target(), None);
        assert_eq!(state.effective_target(), None);
        Ok(())
    }

    #[test]
    fn is_within_radius_2d_exact_boundary_and_extreme_coords() {
        assert!(!is_within_radius_2d(
            FixedVec2::ZERO,
            FixedVec2::ZERO,
            Fixed::from_raw(-1)
        ));
        let p34 = vec2_raw(3 * 65_536, 4 * 65_536);
        assert!(is_within_radius_2d(
            FixedVec2::ZERO,
            p34,
            Fixed::from_int(5)
        ));
        assert!(!is_within_radius_2d(
            FixedVec2::ZERO,
            p34,
            Fixed::from_raw(5 * 65_536 - 1)
        ));
        let min_pt = vec2_raw(i32::MIN, i32::MIN);
        let max_pt = vec2_raw(i32::MAX, i32::MAX);
        assert!(!is_within_radius_2d(min_pt, max_pt, Fixed::MAX));
        assert!(is_within_radius_2d(min_pt, min_pt, Fixed::ZERO));
    }

    #[test]
    fn acquire_nearest_enemy_tiebreak_domain_dead_and_friendly_filters() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut comps = EntityColumns::new();
        let mut grid = PartitionGrid::new();
        let attacker = spawn_unit(&mut arena, &mut comps, &mut grid, vec2_raw(-100, 100), 0, 0)?;
        let _friendly = spawn_unit(&mut arena, &mut comps, &mut grid, vec2_raw(-50, 100), 0, 0)?;
        let dead_enemy = spawn_unit(&mut arena, &mut comps, &mut grid, vec2_raw(-80, 100), 0, 1)?;
        kill_unit(&arena, &mut comps, dead_enemy)?;
        let airborne_inf = spawn_unit(
            &mut arena,
            &mut comps,
            &mut grid,
            vec2_raw(-90, 100),
            500,
            1,
        )?;
        // Cross-cell boundary equidistant enemies (slot order tie-break: tie_a < tie_b).
        let tie_a = spawn_unit(
            &mut arena,
            &mut comps,
            &mut grid,
            vec2_raw(-100 - 3_000_000, 100),
            0,
            1,
        )?;
        let _tie_b = spawn_unit(
            &mut arena,
            &mut comps,
            &mut grid,
            vec2_raw(-100 + 3_000_000, 100),
            0,
            1,
        )?;
        let closer = spawn_unit(
            &mut arena,
            &mut comps,
            &mut grid,
            vec2_raw(-100, 100 - 2_000_000),
            0,
            1,
        )?;

        let q_rifle = TargetQuery {
            attacker,
            search_origin: vec2_raw(-100, 100),
            search_radius: Fixed::from_raw(3_500_000),
            weapon: WeaponKind::WepCoalitionRifle,
        };
        let got = acquire_nearest_enemy(&q_rifle, &arena, &comps, &grid, &EMPTY_SHROUD, |id| {
            if id == airborne_inf {
                UnitKindClass::Infantry
            } else {
                UnitKindClass::Other
            }
        })
        .map_err(|e| e.to_string())?;
        assert_eq!(got, Some(closer));

        // Shifted origin excludes closer and keeps airborne_inf nearest, proving rifle
        // filters airborne infantry while tie-breaking tie_a < tie_b.
        let q_tie = TargetQuery {
            attacker,
            search_origin: vec2_raw(-100, 100 + 1_500_000),
            search_radius: Fixed::from_raw(3_400_000),
            weapon: WeaponKind::WepCoalitionRifle,
        };
        let tied = acquire_nearest_enemy(&q_tie, &arena, &comps, &grid, &EMPTY_SHROUD, |id| {
            if id == airborne_inf {
                UnitKindClass::Infantry
            } else {
                UnitKindClass::Other
            }
        })
        .map_err(|e| e.to_string())?;
        assert_eq!(tied, Some(tie_a));

        // Anti-air weapon accepts airborne_inf (UnitKindClass::Infantry).
        let q_sam = TargetQuery {
            weapon: WeaponKind::WepCoalitionSam,
            ..q_rifle
        };
        let got_sam = acquire_nearest_enemy(&q_sam, &arena, &comps, &grid, &EMPTY_SHROUD, |id| {
            if id == airborne_inf {
                UnitKindClass::Infantry
            } else {
                UnitKindClass::Other
            }
        })
        .map_err(|e| e.to_string())?;
        assert_eq!(got_sam, Some(airborne_inf));

        // Exact altitude boundary: 1 raw is airborne (rifle skips, SAM hits), 0 raw is ground.
        let mut alt_arena = EntityArena::new();
        let mut alt_comps = EntityColumns::new();
        let mut alt_grid = PartitionGrid::new();
        let alt_attacker = spawn_unit(
            &mut alt_arena,
            &mut alt_comps,
            &mut alt_grid,
            FixedVec2::ZERO,
            0,
            0,
        )?;
        let alt_one = spawn_unit(
            &mut alt_arena,
            &mut alt_comps,
            &mut alt_grid,
            vec2_raw(10, 0),
            1,
            1,
        )?;
        let q_alt_rifle = TargetQuery {
            attacker: alt_attacker,
            search_origin: FixedVec2::ZERO,
            search_radius: Fixed::from_raw(1_000),
            weapon: WeaponKind::WepCoalitionRifle,
        };
        let q_alt_sam = TargetQuery {
            weapon: WeaponKind::WepCoalitionSam,
            ..q_alt_rifle
        };
        assert_eq!(
            acquire_nearest_enemy(
                &q_alt_rifle,
                &alt_arena,
                &alt_comps,
                &alt_grid,
                &EMPTY_SHROUD,
                |_| { UnitKindClass::Infantry }
            )
            .map_err(|e| e.to_string())?,
            None
        );
        assert_eq!(
            acquire_nearest_enemy(
                &q_alt_sam,
                &alt_arena,
                &alt_comps,
                &alt_grid,
                &EMPTY_SHROUD,
                |_| { UnitKindClass::Infantry }
            )
            .map_err(|e| e.to_string())?,
            Some(alt_one)
        );
        let alt_zero = spawn_unit(
            &mut alt_arena,
            &mut alt_comps,
            &mut alt_grid,
            vec2_raw(10, 0),
            0,
            1,
        )?;
        assert_eq!(
            acquire_nearest_enemy(
                &q_alt_rifle,
                &alt_arena,
                &alt_comps,
                &alt_grid,
                &EMPTY_SHROUD,
                |_| { UnitKindClass::Infantry }
            )
            .map_err(|e| e.to_string())?,
            Some(alt_zero)
        );

        // Error checks.
        let q_neg = TargetQuery {
            search_radius: Fixed::from_raw(-1),
            ..q_rifle
        };
        assert_eq!(
            acquire_nearest_enemy(&q_neg, &arena, &comps, &grid, &EMPTY_SHROUD, |_| {
                UnitKindClass::Other
            }),
            Err(BrainError::InvalidConfig)
        );
        let q_dead = TargetQuery {
            attacker: EntityId::new(99, 1),
            ..q_rifle
        };
        assert_eq!(
            acquire_nearest_enemy(&q_dead, &arena, &comps, &grid, &EMPTY_SHROUD, |_| {
                UnitKindClass::Other
            }),
            Err(BrainError::InvalidEntity)
        );
        let empty_grid = PartitionGrid::new();
        assert_eq!(
            acquire_nearest_enemy(&q_rifle, &arena, &comps, &empty_grid, &EMPTY_SHROUD, |_| {
                UnitKindClass::Other
            }),
            Err(BrainError::Desynchronized)
        );
        let empty_comps = EntityColumns::new();
        assert_eq!(
            acquire_nearest_enemy(&q_rifle, &arena, &empty_comps, &grid, &EMPTY_SHROUD, |_| {
                UnitKindClass::Other
            }),
            Err(BrainError::Desynchronized)
        );
        Ok(())
    }

    #[test]
    fn brain_columns_lifecycle_self_target_and_stale_owner() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut comps = EntityColumns::new();
        let mut grid = PartitionGrid::new();
        let id0 = spawn_unit(&mut arena, &mut comps, &mut grid, FixedVec2::ZERO, 0, 0)?;
        let id1 = spawn_unit(&mut arena, &mut comps, &mut grid, vec2_raw(10, 0), 0, 1)?;
        let mut cols = BrainColumns::new();
        assert!(cols.is_empty());

        // Pre-resize immutability on self-target error.
        let self_state =
            BrainState::from_parts(BrainConfig::default(), BrainOrder::AttackTarget(id0), None)
                .map_err(|e| e.to_string())?;
        assert_eq!(
            cols.attach(&arena, id0, self_state),
            Err(BrainError::InvalidTarget)
        );
        assert_eq!(cols.slot_count(), 0);

        let st = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
        cols.attach(&arena, id0, st.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(cols.live_count(), 1);
        assert_eq!(
            cols.attach(&arena, id0, st.clone()),
            Err(BrainError::AlreadyAttached)
        );
        let mut small_arena = EntityArena::new();
        let _ = small_arena.alloc().map_err(|e| e.to_string())?;
        assert_eq!(small_arena.slot_count(), 1);
        assert_eq!(
            cols.set_order(&small_arena, id0, BrainOrder::Idle),
            Err(BrainError::Desynchronized)
        );
        assert_eq!(
            cols.stop(&small_arena, id0),
            Err(BrainError::Desynchronized)
        );
        let _id2 = spawn_unit(&mut arena, &mut comps, &mut grid, vec2_raw(20, 0), 0, 1)?;
        assert_eq!(cols.slot_count(), 2);
        assert_eq!(arena.slot_count(), 3);
        assert_eq!(
            cols.attach(&arena, id0, st.clone()),
            Err(BrainError::AlreadyAttached)
        );
        assert_eq!(cols.slot_count(), 2);
        assert_eq!(
            cols.set_order(&arena, id1, BrainOrder::Idle),
            Err(BrainError::NotAttached)
        );
        assert_eq!(cols.stop(&arena, id1), Err(BrainError::NotAttached));
        assert_eq!(
            cols.set_order(&arena, id0, BrainOrder::AttackTarget(id0)),
            Err(BrainError::InvalidTarget)
        );
        assert_eq!(
            cols.set_order(&arena, id0, BrainOrder::AttackTarget(EntityId::new(0, 0))),
            Err(BrainError::InvalidTarget)
        );

        cols.set_order(&arena, id0, BrainOrder::AttackTarget(id1))
            .map_err(|e| e.to_string())?;
        assert_eq!(
            cols.get(&arena, id0).map(BrainState::effective_target),
            Some(Some(id1))
        );
        cols.stop(&arena, id0).map_err(|e| e.to_string())?;
        assert_eq!(
            cols.get(&arena, id0).map(BrainState::order),
            Some(BrainOrder::Idle)
        );

        // Stale owner survives free/reuse inert until replaced.
        assert!(!cols.detach(EntityId::new(id0.slot(), id0.generation() + 1)));
        assert!(comps.despawn(&mut arena, id0));
        let id0_new = spawn_unit(&mut arena, &mut comps, &mut grid, FixedVec2::ZERO, 0, 0)?;
        assert_eq!(id0_new.slot(), id0.slot());
        assert_eq!(id0_new.generation(), 2);
        assert_eq!(cols.get(&arena, id0_new), None);
        assert_eq!(cols.live_count(), 1);
        assert!(!cols.detach(id0_new));
        assert!(cols.detach(id0));
        assert_eq!(cols.live_count(), 0);
        Ok(())
    }

    #[test]
    fn brain_columns_advance_all_preflight_orders_and_turret_sync() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut comps = EntityColumns::new();
        let mut grid = PartitionGrid::new();
        let u0 = spawn_unit(&mut arena, &mut comps, &mut grid, FixedVec2::ZERO, 0, 0)?;
        let e1 = spawn_unit(
            &mut arena,
            &mut comps,
            &mut grid,
            vec2_raw(0, 500_000),
            0,
            1,
        )?;
        let dead_u = spawn_unit(&mut arena, &mut comps, &mut grid, vec2_raw(1_000, 0), 0, 0)?;
        kill_unit(&arena, &mut comps, dead_u)?;

        let mut weapons = WeaponColumns::new();
        weapons
            .attach(
                &arena,
                u0,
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
                u0,
                TurretState::new(t_cfg).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        turrets
            .attach(
                &arena,
                dead_u,
                TurretState::new(t_cfg).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        let mut brains = BrainColumns::new();
        brains
            .attach(
                &arena,
                u0,
                BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        brains
            .attach(
                &arena,
                dead_u,
                BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        // Atomic preflight: empty weapons/turrets ok when <= slot_count, but mismatches fail mutation-free.
        let before_brains = brains.clone();
        let before_turrets = turrets.clone();
        let bad_grid = PartitionGrid::new();
        assert_eq!(
            brains.advance_all(
                &test_ctx(&arena, &comps, &bad_grid, &weapons),
                &mut turrets,
                |_| { UnitKindClass::Other }
            ),
            Err(BrainError::Desynchronized)
        );
        let mut wrong_cell_grid = PartitionGrid::new();
        wrong_cell_grid
            .insert(u0, vec2_raw(3_000_000, 0))
            .map_err(|e| e.to_string())?;
        wrong_cell_grid
            .insert(e1, vec2_raw(0, 500_000))
            .map_err(|e| e.to_string())?;
        wrong_cell_grid
            .insert(dead_u, vec2_raw(1_000, 0))
            .map_err(|e| e.to_string())?;
        assert_eq!(
            brains.advance_all(
                &test_ctx(&arena, &comps, &wrong_cell_grid, &weapons),
                &mut turrets,
                |_| UnitKindClass::Other
            ),
            Err(BrainError::Desynchronized)
        );
        let empty_arena = EntityArena::new();
        let empty_comps = EntityColumns::new();
        assert_eq!(
            brains.advance_all(
                &test_ctx(&empty_arena, &comps, &grid, &weapons),
                &mut turrets,
                |_| { UnitKindClass::Other }
            ),
            Err(BrainError::Desynchronized)
        );
        assert_eq!(
            brains.advance_all(
                &test_ctx(&arena, &empty_comps, &grid, &weapons),
                &mut turrets,
                |_| { UnitKindClass::Other }
            ),
            Err(BrainError::Desynchronized)
        );
        let mut big_arena = EntityArena::new();
        let mut big_comps = EntityColumns::new();
        let mut big_grid = PartitionGrid::new();
        let mut last_id = u0;
        for _ in 0..4 {
            last_id = spawn_unit(
                &mut big_arena,
                &mut big_comps,
                &mut big_grid,
                FixedVec2::ZERO,
                0,
                0,
            )?;
        }
        let mut big_weapons = WeaponColumns::new();
        big_weapons
            .attach(
                &big_arena,
                last_id,
                WeaponSetState::primary(WeaponKind::WepCoalitionRifle),
            )
            .map_err(|e| e.to_string())?;
        assert!(big_weapons.slot_count() > arena.slot_count());
        assert_eq!(
            brains.advance_all(
                &test_ctx(&arena, &comps, &grid, &big_weapons),
                &mut turrets,
                |_| { UnitKindClass::Other }
            ),
            Err(BrainError::Desynchronized)
        );
        let mut big_turrets = TurretColumns::new();
        big_turrets
            .attach(
                &big_arena,
                last_id,
                TurretState::new(t_cfg).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        assert!(big_turrets.slot_count() > arena.slot_count());
        let before_big_turrets = big_turrets.clone();
        assert_eq!(
            brains.advance_all(
                &test_ctx(&arena, &comps, &grid, &weapons),
                &mut big_turrets,
                |_| { UnitKindClass::Other }
            ),
            Err(BrainError::Desynchronized)
        );
        assert_eq!(big_turrets, before_big_turrets);
        let mut missing_arena = arena.clone();
        let mut missing_comps = comps.clone();
        let mut missing_grid = grid.clone();
        assert!(missing_comps.despawn(&mut missing_arena, dead_u));
        assert!(missing_grid.remove(dead_u));
        let orphan_id = missing_arena.alloc().map_err(|e| e.to_string())?;
        assert_eq!(orphan_id.slot(), dead_u.slot());
        assert_eq!(missing_comps.slot_count(), missing_arena.slot_count());
        missing_grid
            .insert(orphan_id, vec2_raw(1_000, 0))
            .map_err(|e| e.to_string())?;
        assert_eq!(missing_grid.len(), missing_arena.live_count());
        assert_eq!(
            brains.advance_all(
                &test_ctx(&missing_arena, &missing_comps, &missing_grid, &weapons),
                &mut turrets,
                |_| UnitKindClass::Other
            ),
            Err(BrainError::Desynchronized)
        );
        let mut wrong_cell_grid_later = PartitionGrid::new();
        wrong_cell_grid_later
            .insert(u0, FixedVec2::ZERO)
            .map_err(|e| e.to_string())?;
        wrong_cell_grid_later
            .insert(e1, vec2_raw(3_000_000, 0))
            .map_err(|e| e.to_string())?;
        wrong_cell_grid_later
            .insert(dead_u, vec2_raw(1_000, 0))
            .map_err(|e| e.to_string())?;
        assert_eq!(
            brains.advance_all(
                &test_ctx(&arena, &comps, &wrong_cell_grid_later, &weapons),
                &mut turrets,
                |_| UnitKindClass::Other
            ),
            Err(BrainError::Desynchronized)
        );
        assert_eq!(brains, before_brains);
        assert_eq!(turrets, before_turrets);

        // Idle auto-acquires e1, sets turret target, counts only alive u0.
        let processed = brains
            .advance_all(
                &test_ctx(&arena, &comps, &grid, &weapons),
                &mut turrets,
                |_| UnitKindClass::Other,
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(processed, 1);
        assert_eq!(
            brains.get(&arena, u0).map(BrainState::acquired_target),
            Some(Some(e1))
        );
        assert_eq!(
            turrets.get(&arena, u0).map(TurretState::target),
            Some(Some(TurretTarget::Entity(e1)))
        );
        assert_eq!(
            brains.get(&arena, dead_u).map(BrainState::acquired_target),
            Some(None)
        );

        // Steady target preserves TurretState::aligned across advance_all.
        let aligned_turret = TurretState::from_parts(
            t_cfg,
            Angle::from_raw(16_384),
            0,
            crate::turret::TurretMode::Aiming,
            Some(TurretTarget::Entity(e1)),
            0,
            true,
        )
        .map_err(|e| e.to_string())?;
        assert!(turrets.detach(u0));
        turrets
            .attach(&arena, u0, aligned_turret)
            .map_err(|e| e.to_string())?;
        let _ = brains
            .advance_all(
                &test_ctx(&arena, &comps, &grid, &weapons),
                &mut turrets,
                |_| UnitKindClass::Other,
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(
            turrets.get(&arena, u0).map(TurretState::is_aligned),
            Some(true)
        );

        // MoveTo arrival -> Idle without same-tick auto-acquire.
        brains
            .set_order(&arena, u0, BrainOrder::MoveTo(vec2_raw(10_000, 0)))
            .map_err(|e| e.to_string())?;
        let _ = brains
            .advance_all(
                &test_ctx(&arena, &comps, &grid, &weapons),
                &mut turrets,
                |_| UnitKindClass::Other,
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(
            brains.get(&arena, u0).map(BrainState::order),
            Some(BrainOrder::Idle)
        );
        assert_eq!(
            brains.get(&arena, u0).map(BrainState::acquired_target),
            Some(None)
        );

        // AttackMove holds order while target is acquired, clears to Idle once dead & arrived.
        brains
            .set_order(&arena, u0, BrainOrder::AttackMove(vec2_raw(10_000, 0)))
            .map_err(|e| e.to_string())?;
        let _ = brains
            .advance_all(
                &test_ctx(&arena, &comps, &grid, &weapons),
                &mut turrets,
                |_| UnitKindClass::Other,
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(
            brains.get(&arena, u0).map(BrainState::order),
            Some(BrainOrder::AttackMove(vec2_raw(10_000, 0)))
        );
        assert_eq!(
            brains.get(&arena, u0).map(BrainState::acquired_target),
            Some(Some(e1))
        );

        // Guard clears pre-existing target inside vision_range of self_pos but outside guard_range of anchor.
        let anchor = vec2_raw(50_000_000, 0);
        let guard_state =
            BrainState::from_parts(BrainConfig::default(), BrainOrder::Guard(anchor), Some(e1))
                .map_err(|e| e.to_string())?;
        assert!(brains.detach(u0));
        brains
            .attach(&arena, u0, guard_state)
            .map_err(|e| e.to_string())?;
        let _ = brains
            .advance_all(
                &test_ctx(&arena, &comps, &grid, &weapons),
                &mut turrets,
                |_| UnitKindClass::Other,
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(
            brains.get(&arena, u0).map(BrainState::acquired_target),
            Some(None)
        );
        assert_eq!(turrets.get(&arena, u0).map(TurretState::target), Some(None));

        // Guard acquires an enemy near anchor that is outside vision_range of self_pos.
        let guard_enemy = spawn_unit(
            &mut arena,
            &mut comps,
            &mut grid,
            vec2_raw(50_500_000, 0),
            0,
            1,
        )?;
        let guard_snap = brains.to_snapshot(&arena);
        let mut brains =
            BrainColumns::from_snapshot(&arena, &guard_snap).map_err(|e| e.to_string())?;
        let _ = brains
            .advance_all(
                &test_ctx(&arena, &comps, &grid, &weapons),
                &mut turrets,
                |_| UnitKindClass::Other,
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(
            brains.get(&arena, u0).map(BrainState::acquired_target),
            Some(Some(guard_enemy))
        );
        assert_eq!(
            turrets.get(&arena, u0).map(TurretState::target),
            Some(Some(TurretTarget::Entity(guard_enemy)))
        );

        // AttackTarget clears on dead target, friendly target, and domain mismatch.
        brains
            .set_order(&arena, u0, BrainOrder::AttackTarget(dead_u))
            .map_err(|e| e.to_string())?;
        let _ = brains
            .advance_all(
                &test_ctx(&arena, &comps, &grid, &weapons),
                &mut turrets,
                |_| UnitKindClass::Other,
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(
            brains.get(&arena, u0).map(BrainState::order),
            Some(BrainOrder::Idle)
        );

        let ally = spawn_unit(
            &mut arena,
            &mut comps,
            &mut grid,
            vec2_raw(0, 100_000),
            0,
            0,
        )?;
        let air_enemy = spawn_unit(
            &mut arena,
            &mut comps,
            &mut grid,
            vec2_raw(0, 200_000),
            500,
            1,
        )?;
        let _ = comps.despawn(&mut arena, e1);
        assert!(grid.remove(e1));
        brains
            .set_order(&arena, u0, BrainOrder::AttackTarget(ally))
            .map_err(|e| e.to_string())?;
        let mut expanded_snap = brains.to_snapshot(&arena);
        let mut synced_brains =
            BrainColumns::from_snapshot(&arena, &expanded_snap).map_err(|e| e.to_string())?;
        let _ = synced_brains
            .advance_all(
                &test_ctx(&arena, &comps, &grid, &weapons),
                &mut turrets,
                |_| UnitKindClass::Other,
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(
            synced_brains.get(&arena, u0).map(BrainState::order),
            Some(BrainOrder::Idle)
        );

        synced_brains
            .set_order(&arena, u0, BrainOrder::AttackTarget(air_enemy))
            .map_err(|e| e.to_string())?;
        let _ = synced_brains
            .advance_all(
                &test_ctx(&arena, &comps, &grid, &weapons),
                &mut turrets,
                |_| UnitKindClass::Infantry,
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(
            synced_brains.get(&arena, u0).map(BrainState::order),
            Some(BrainOrder::Idle)
        );

        // AttackMove clears to Idle once arrived with no targetable enemy.
        expanded_snap = synced_brains.to_snapshot(&arena);
        let mut arrived_brains =
            BrainColumns::from_snapshot(&arena, &expanded_snap).map_err(|e| e.to_string())?;
        arrived_brains
            .set_order(&arena, u0, BrainOrder::AttackMove(vec2_raw(10_000, 0)))
            .map_err(|e| e.to_string())?;
        let _ = arrived_brains
            .advance_all(
                &test_ctx(&arena, &comps, &grid, &weapons),
                &mut turrets,
                |_| UnitKindClass::Infantry,
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(
            arrived_brains.get(&arena, u0).map(BrainState::order),
            Some(BrainOrder::Idle)
        );

        // active_weapon == None: AttackMove/Idle/Guard clear an in-range alive hostile ground
        // acquired_target and its turret target (verified retained with a compatible rifle);
        // explicit AttackTarget stays tracked while alive and hostile.
        let no_wep = WeaponColumns::new();
        let mut unarmed_arena = EntityArena::new();
        let mut unarmed_comps = EntityColumns::new();
        let mut unarmed_grid = PartitionGrid::new();
        let unarmed_u = spawn_unit(
            &mut unarmed_arena,
            &mut unarmed_comps,
            &mut unarmed_grid,
            FixedVec2::ZERO,
            0,
            0,
        )?;
        let near_enemy = spawn_unit(
            &mut unarmed_arena,
            &mut unarmed_comps,
            &mut unarmed_grid,
            FixedVec2::new(Fixed::from_int(50), Fixed::ZERO),
            0,
            1,
        )?;
        let mut armed_wep = WeaponColumns::new();
        armed_wep
            .attach(
                &unarmed_arena,
                unarmed_u,
                WeaponSetState::from_slots([
                    Some(WeaponSlotState::new(WeaponKind::WepCoalitionRifle)),
                    None,
                    None,
                ])
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        let mut unarmed_turrets = TurretColumns::new();
        unarmed_turrets
            .attach(
                &unarmed_arena,
                unarmed_u,
                TurretState::new(TurretConfig::default()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        let near_anchor = FixedVec2::new(Fixed::from_int(20), Fixed::ZERO);
        let far_dest = FixedVec2::new(Fixed::from_int(500), Fixed::ZERO);
        for (order, expect_order_after) in [
            (BrainOrder::Idle, BrainOrder::Idle),
            (
                BrainOrder::AttackMove(far_dest),
                BrainOrder::AttackMove(far_dest),
            ),
            (BrainOrder::AttackMove(FixedVec2::ZERO), BrainOrder::Idle),
            (
                BrainOrder::Guard(near_anchor),
                BrainOrder::Guard(near_anchor),
            ),
        ] {
            // Positive control: with a compatible rifle, near_enemy stays acquired.
            let mut ctl_brains = BrainColumns::new();
            ctl_brains
                .attach(
                    &unarmed_arena,
                    unarmed_u,
                    BrainState::from_parts(BrainConfig::default(), order, Some(near_enemy))
                        .map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
            unarmed_turrets
                .set_target(&unarmed_arena, unarmed_u, TurretTarget::Entity(near_enemy))
                .map_err(|e| e.to_string())?;
            let _ = ctl_brains
                .advance_all(
                    &test_ctx(&unarmed_arena, &unarmed_comps, &unarmed_grid, &armed_wep),
                    &mut unarmed_turrets,
                    |_| UnitKindClass::Other,
                )
                .map_err(|e| e.to_string())?;
            assert_eq!(
                ctl_brains
                    .get(&unarmed_arena, unarmed_u)
                    .map(BrainState::acquired_target),
                Some(Some(near_enemy))
            );
            // Discriminating check: removing active_weapon clears acquired_target and turret.
            let mut test_brains = BrainColumns::new();
            test_brains
                .attach(
                    &unarmed_arena,
                    unarmed_u,
                    BrainState::from_parts(BrainConfig::default(), order, Some(near_enemy))
                        .map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
            unarmed_turrets
                .set_target(&unarmed_arena, unarmed_u, TurretTarget::Entity(near_enemy))
                .map_err(|e| e.to_string())?;
            let _ = test_brains
                .advance_all(
                    &test_ctx(&unarmed_arena, &unarmed_comps, &unarmed_grid, &no_wep),
                    &mut unarmed_turrets,
                    |_| UnitKindClass::Other,
                )
                .map_err(|e| e.to_string())?;
            assert_eq!(
                test_brains
                    .get(&unarmed_arena, unarmed_u)
                    .map(BrainState::acquired_target),
                Some(None)
            );
            assert_eq!(
                test_brains
                    .get(&unarmed_arena, unarmed_u)
                    .map(BrainState::order),
                Some(expect_order_after)
            );
            assert_eq!(
                unarmed_turrets
                    .get(&unarmed_arena, unarmed_u)
                    .map(TurretState::target),
                Some(None)
            );
        }

        // Explicit AttackTarget stays tracked even when active_weapon == None.
        let mut atk_brains = BrainColumns::new();
        atk_brains
            .attach(
                &unarmed_arena,
                unarmed_u,
                BrainState::from_parts(
                    BrainConfig::default(),
                    BrainOrder::AttackTarget(near_enemy),
                    None,
                )
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        unarmed_turrets
            .set_target(&unarmed_arena, unarmed_u, TurretTarget::Entity(near_enemy))
            .map_err(|e| e.to_string())?;
        let _ = atk_brains
            .advance_all(
                &test_ctx(&unarmed_arena, &unarmed_comps, &unarmed_grid, &no_wep),
                &mut unarmed_turrets,
                |_| UnitKindClass::Other,
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(
            atk_brains
                .get(&unarmed_arena, unarmed_u)
                .map(BrainState::order),
            Some(BrainOrder::AttackTarget(near_enemy))
        );
        assert_eq!(
            unarmed_turrets
                .get(&unarmed_arena, unarmed_u)
                .map(TurretState::target),
            Some(Some(TurretTarget::Entity(near_enemy)))
        );

        // A2-R2: BrainConfig::weapon_slot selects Secondary (anti-air) over ground-only Primary.
        let mut slot_arena = EntityArena::new();
        let mut slot_comps = EntityColumns::new();
        let mut slot_grid = PartitionGrid::new();
        let slot_u = spawn_unit(
            &mut slot_arena,
            &mut slot_comps,
            &mut slot_grid,
            FixedVec2::ZERO,
            0,
            0,
        )?;
        let slot_air_enemy = spawn_unit(
            &mut slot_arena,
            &mut slot_comps,
            &mut slot_grid,
            FixedVec2::new(Fixed::from_int(50), Fixed::ZERO),
            Fixed::from_int(10).to_raw(),
            1,
        )?;
        let mut slot_weapons = WeaponColumns::new();
        slot_weapons
            .attach(
                &slot_arena,
                slot_u,
                WeaponSetState::from_slots([
                    Some(WeaponSlotState::new(WeaponKind::WepCoalitionRifle)),
                    Some(WeaponSlotState::new(WeaponKind::WepCoalitionSam)),
                    None,
                ])
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        let mut slot_turrets = TurretColumns::new();
        slot_turrets
            .attach(
                &slot_arena,
                slot_u,
                TurretState::new(t_cfg).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        let mut slot_brains = BrainColumns::new();
        slot_brains
            .attach(
                &slot_arena,
                slot_u,
                BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        let _ = slot_brains
            .advance_all(
                &test_ctx(&slot_arena, &slot_comps, &slot_grid, &slot_weapons),
                &mut slot_turrets,
                |_| UnitKindClass::Infantry,
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(
            slot_brains
                .get(&slot_arena, slot_u)
                .map(BrainState::acquired_target),
            Some(None)
        );
        assert!(slot_brains.detach(slot_u));
        slot_brains
            .attach(
                &slot_arena,
                slot_u,
                BrainState::new(BrainConfig {
                    weapon_slot: WeaponSlotIndex::Secondary,
                    ..BrainConfig::default()
                })
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        let _ = slot_brains
            .advance_all(
                &test_ctx(&slot_arena, &slot_comps, &slot_grid, &slot_weapons),
                &mut slot_turrets,
                |_| UnitKindClass::Infantry,
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(
            slot_brains
                .get(&slot_arena, slot_u)
                .map(BrainState::acquired_target),
            Some(Some(slot_air_enemy))
        );
        assert_eq!(
            slot_turrets
                .get(&slot_arena, slot_u)
                .map(TurretState::target),
            Some(Some(TurretTarget::Entity(slot_air_enemy)))
        );

        // A3-R2: Idle and AttackMove clear targets outside vision_range even inside guard_range.
        let mut vr_arena = EntityArena::new();
        let mut vr_comps = EntityColumns::new();
        let mut vr_grid = PartitionGrid::new();
        let vr_u = spawn_unit(
            &mut vr_arena,
            &mut vr_comps,
            &mut vr_grid,
            FixedVec2::ZERO,
            0,
            0,
        )?;
        let vr_enemy = spawn_unit(
            &mut vr_arena,
            &mut vr_comps,
            &mut vr_grid,
            FixedVec2::new(Fixed::from_int(50), Fixed::ZERO),
            0,
            1,
        )?;
        let mut vr_weapons = WeaponColumns::new();
        vr_weapons
            .attach(
                &vr_arena,
                vr_u,
                WeaponSetState::primary(WeaponKind::WepCoalitionRifle),
            )
            .map_err(|e| e.to_string())?;
        let mut vr_turrets = TurretColumns::new();
        vr_turrets
            .attach(
                &vr_arena,
                vr_u,
                TurretState::new(t_cfg).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        let mut vr_brains = BrainColumns::new();
        let vr_cfg = BrainConfig {
            vision_range: Fixed::from_int(10),
            guard_range: Fixed::from_int(200),
            ..BrainConfig::default()
        };
        let am_dest = FixedVec2::new(Fixed::from_int(500), Fixed::ZERO);
        for order in [BrainOrder::Idle, BrainOrder::AttackMove(am_dest)] {
            let _ = vr_brains.detach(vr_u);
            vr_brains
                .attach(
                    &vr_arena,
                    vr_u,
                    BrainState::from_parts(vr_cfg, order, Some(vr_enemy))
                        .map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
            vr_turrets
                .set_target(&vr_arena, vr_u, TurretTarget::Entity(vr_enemy))
                .map_err(|e| e.to_string())?;
            let _ = vr_brains
                .advance_all(
                    &test_ctx(&vr_arena, &vr_comps, &vr_grid, &vr_weapons),
                    &mut vr_turrets,
                    |_| UnitKindClass::Other,
                )
                .map_err(|e| e.to_string())?;
            assert_eq!(
                vr_brains
                    .get(&vr_arena, vr_u)
                    .map(BrainState::acquired_target),
                Some(None)
            );
            assert_eq!(
                vr_turrets.get(&vr_arena, vr_u).map(TurretState::target),
                Some(None)
            );
        }
        Ok(())
    }

    #[test]
    fn brain_columns_snapshot_validation_u32_max_and_deny_unknown_fields() -> Result<(), String> {
        let empty_arena = EntityArena::new();
        let empty_cols = BrainColumns::new();
        assert_eq!(canonical_bytes(&empty_cols, &empty_arena).len(), 4);

        let mut arena = EntityArena::new();
        let id0 = arena.alloc().map_err(|e| e.to_string())?;
        assert_eq!(canonical_bytes(&empty_cols, &arena).len(), 5);

        let mut cols = BrainColumns::new();
        cols.attach(
            &arena,
            id0,
            BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(canonical_bytes(&cols, &arena).len(), 4 + 18);

        let tid = EntityId::new(1, 1);
        assert!(cols.detach(id0));
        cols.attach(
            &arena,
            id0,
            BrainState::from_parts(BrainConfig::default(), BrainOrder::Idle, Some(tid))
                .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(canonical_bytes(&cols, &arena).len(), 4 + 26);

        assert!(cols.detach(id0));
        cols.attach(
            &arena,
            id0,
            BrainState::from_parts(
                BrainConfig::default(),
                BrainOrder::Guard(vec2_raw(10, 20)),
                Some(tid),
            )
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(canonical_bytes(&cols, &arena).len(), 4 + 34);

        let snap = cols.to_snapshot(&arena);
        let restored = BrainColumns::from_snapshot(&arena, &snap).map_err(|e| e.to_string())?;
        assert_eq!(restored, cols);

        // Root snapshot accepts unknown field; nested DTOs reject unknown fields.
        let mut root_json: serde_json::Value =
            serde_json::to_value(&snap).map_err(|e| e.to_string())?;
        if let Some(obj) = root_json.as_object_mut() {
            obj.insert("future_field".to_string(), serde_json::Value::Bool(true));
        }
        let parsed_root: BrainColumnsSnapshot =
            serde_json::from_value(root_json).map_err(|e| e.to_string())?;
        assert!(BrainColumns::from_snapshot(&arena, &parsed_root).is_ok());

        let snap_json: serde_json::Value =
            serde_json::to_value(&snap).map_err(|e| e.to_string())?;
        let mut slot_json = snap_json.clone();
        if let Some(order_val) = slot_json
            .get_mut("slots")
            .and_then(|s| s.get_mut(0))
            .and_then(|e| e.get("order"))
        {
            assert!(order_val.get("Guard").is_some());
        } else {
            return Err("expected externally tagged Guard order".to_string());
        }
        if let Some(obj) = slot_json
            .get_mut("slots")
            .and_then(|s| s.get_mut(0))
            .and_then(serde_json::Value::as_object_mut)
        {
            obj.insert("bad".to_string(), serde_json::Value::Null);
        }
        assert!(serde_json::from_value::<BrainColumnsSnapshot>(slot_json).is_err());

        let mut cfg_json = snap_json.clone();
        if let Some(obj) = cfg_json
            .get_mut("slots")
            .and_then(|s| s.get_mut(0))
            .and_then(|e| e.get_mut("config"))
            .and_then(serde_json::Value::as_object_mut)
        {
            obj.insert("bad".to_string(), serde_json::Value::Null);
        }
        assert!(serde_json::from_value::<BrainColumnsSnapshot>(cfg_json).is_err());

        let mut target_json = snap_json.clone();
        if let Some(obj) = target_json
            .get_mut("slots")
            .and_then(|s| s.get_mut(0))
            .and_then(|e| e.get_mut("acquired_target"))
            .and_then(serde_json::Value::as_object_mut)
        {
            obj.insert("bad".to_string(), serde_json::Value::Null);
        }
        assert!(serde_json::from_value::<BrainColumnsSnapshot>(target_json).is_err());

        let mut order_json = snap_json;
        if let Some(obj) = order_json
            .get_mut("slots")
            .and_then(|s| s.get_mut(0))
            .and_then(|e| e.get_mut("order"))
            .and_then(|o| o.get_mut("Guard"))
            .and_then(serde_json::Value::as_object_mut)
        {
            obj.insert("bad".to_string(), serde_json::Value::Null);
        }
        assert!(serde_json::from_value::<BrainColumnsSnapshot>(order_json).is_err());

        // Validation rejections: version, len, weapon_slot, self-target, owner_generation.
        let mut bad_ver = snap.clone();
        bad_ver.format_version = 2;
        assert_eq!(
            BrainColumns::from_snapshot(&arena, &bad_ver),
            Err(BrainError::InvalidSnapshot)
        );
        let mut bad_len = snap.clone();
        bad_len.slots.clear();
        assert_eq!(
            BrainColumns::from_snapshot(&arena, &bad_len),
            Err(BrainError::InvalidSnapshot)
        );
        let mut bad_slot = snap.clone();
        if let Some(Some(s)) = bad_slot.slots.get_mut(0) {
            s.config.weapon_slot = 3;
        }
        assert_eq!(
            BrainColumns::from_snapshot(&arena, &bad_slot),
            Err(BrainError::InvalidSnapshot)
        );
        let mut bad_self = snap.clone();
        if let Some(Some(s)) = bad_self.slots.get_mut(0) {
            s.acquired_target = Some(BrainEntityIdSnapshot {
                slot: 0,
                generation: 1,
            });
        }
        assert_eq!(
            BrainColumns::from_snapshot(&arena, &bad_self),
            Err(BrainError::InvalidSnapshot)
        );
        let mut bad_gen_zero = snap.clone();
        if let Some(Some(s)) = bad_gen_zero.slots.get_mut(0) {
            s.owner_generation = 0;
        }
        assert_eq!(
            BrainColumns::from_snapshot(&arena, &bad_gen_zero),
            Err(BrainError::InvalidSnapshot)
        );
        let mut bad_gen_high = snap.clone();
        if let Some(Some(s)) = bad_gen_high.slots.get_mut(0) {
            s.owner_generation = 2;
        }
        assert_eq!(
            BrainColumns::from_snapshot(&arena, &bad_gen_high),
            Err(BrainError::InvalidSnapshot)
        );

        // u32::MAX dead free-list owner rejected; retired non-free-list u32::MAX dead owner accepted inert.
        let reusable_arena = EntityArena::from_snapshot(&EntityArenaSnapshot {
            format_version: 1,
            slots: vec![EntitySlotSnapshot {
                generation: u32::MAX,
                alive: false,
            }],
            free_list: vec![0],
        })
        .map_err(|e| e.to_string())?;
        let retired_arena = EntityArena::from_snapshot(&EntityArenaSnapshot {
            format_version: 1,
            slots: vec![EntitySlotSnapshot {
                generation: u32::MAX,
                alive: false,
            }],
            free_list: Vec::new(),
        })
        .map_err(|e| e.to_string())?;
        let mut max_gen_snap = snap;
        if let Some(Some(s)) = max_gen_snap.slots.get_mut(0) {
            s.owner_generation = u32::MAX;
        }
        assert_eq!(
            BrainColumns::from_snapshot(&reusable_arena, &max_gen_snap),
            Err(BrainError::InvalidSnapshot)
        );
        assert!(BrainColumns::from_snapshot(&retired_arena, &max_gen_snap).is_ok());
        Ok(())
    }

    #[test]
    fn acquire_nearest_enemy_filters_by_shroud_visibility() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut comps = EntityColumns::new();
        let mut partition = PartitionGrid::new();
        let attacker = spawn_unit(
            &mut arena,
            &mut comps,
            &mut partition,
            FixedVec2::ZERO,
            0,
            0,
        )?;
        let near_enemy = spawn_unit(
            &mut arena,
            &mut comps,
            &mut partition,
            vec2_raw(0, 50 * 65_536),
            0,
            1,
        )?;
        let far_enemy = spawn_unit(
            &mut arena,
            &mut comps,
            &mut partition,
            vec2_raw(100 * 65_536, 0),
            0,
            1,
        )?;

        let mut statuses = vec![0_u8; 4 * 4 * 2];
        statuses[plane_index(4, 4, 0, 0, 1)] = 1;
        statuses[plane_index(4, 4, 0, 2, 0)] = 2;
        statuses[plane_index(4, 4, 1, 0, 1)] = 2;
        let mixed = shroud_grid_from_statuses(4, 4, 2, statuses.clone())?;
        let query = TargetQuery {
            attacker,
            search_origin: FixedVec2::ZERO,
            search_radius: Fixed::from_raw(14_417_920),
            weapon: WeaponKind::WepCoalitionRifle,
        };
        assert_eq!(
            acquire_nearest_enemy(&query, &arena, &comps, &partition, &mixed, |_| {
                UnitKindClass::Other
            })
            .map_err(|e| e.to_string())?,
            Some(far_enemy)
        );

        let mut shrouded_statuses = statuses.clone();
        shrouded_statuses[plane_index(4, 4, 0, 0, 1)] = 0;
        let shrouded = shroud_grid_from_statuses(4, 4, 2, shrouded_statuses)?;
        assert_eq!(
            acquire_nearest_enemy(&query, &arena, &comps, &partition, &shrouded, |_| {
                UnitKindClass::Other
            })
            .map_err(|e| e.to_string())?,
            Some(far_enemy)
        );

        assert_eq!(
            acquire_nearest_enemy(&query, &arena, &comps, &partition, &EMPTY_SHROUD, |_| {
                UnitKindClass::Other
            })
            .map_err(|e| e.to_string())?,
            Some(near_enemy)
        );

        // Owner out of shroud range fails closed; existing error precedence is unchanged.
        let mut bad_arena = EntityArena::new();
        let mut bad_comps = EntityColumns::new();
        let mut bad_partition = PartitionGrid::new();
        let bad_attacker = spawn_unit(
            &mut bad_arena,
            &mut bad_comps,
            &mut bad_partition,
            FixedVec2::ZERO,
            0,
            1,
        )?;
        let _bad_target = spawn_unit(
            &mut bad_arena,
            &mut bad_comps,
            &mut bad_partition,
            vec2_raw(10, 0),
            0,
            0,
        )?;
        let one_player = shroud_grid_from_statuses(4, 4, 1, vec![2_u8; 4 * 4])?;
        let bad_query = TargetQuery {
            attacker: bad_attacker,
            search_origin: FixedVec2::ZERO,
            search_radius: Fixed::from_raw(1_000_000),
            weapon: WeaponKind::WepCoalitionRifle,
        };
        assert_eq!(
            acquire_nearest_enemy(
                &bad_query,
                &bad_arena,
                &bad_comps,
                &bad_partition,
                &one_player,
                |_| UnitKindClass::Other
            ),
            Err(BrainError::Desynchronized)
        );

        // Candidate owner out of shroud range also fails closed.
        let mut cand_arena = EntityArena::new();
        let mut cand_comps = EntityColumns::new();
        let mut cand_partition = PartitionGrid::new();
        let cand_attacker = spawn_unit(
            &mut cand_arena,
            &mut cand_comps,
            &mut cand_partition,
            FixedVec2::ZERO,
            0,
            0,
        )?;
        let _cand_enemy = spawn_unit(
            &mut cand_arena,
            &mut cand_comps,
            &mut cand_partition,
            vec2_raw(10, 0),
            0,
            1,
        )?;
        let cand_query = TargetQuery {
            attacker: cand_attacker,
            search_origin: FixedVec2::ZERO,
            search_radius: Fixed::from_raw(1_000_000),
            weapon: WeaponKind::WepCoalitionRifle,
        };
        assert_eq!(
            acquire_nearest_enemy(
                &cand_query,
                &cand_arena,
                &cand_comps,
                &cand_partition,
                &one_player,
                |_| UnitKindClass::Other
            ),
            Err(BrainError::Desynchronized)
        );
        let neg_query = TargetQuery {
            search_radius: Fixed::from_raw(-1),
            ..query
        };
        assert_eq!(
            acquire_nearest_enemy(&neg_query, &arena, &comps, &partition, &mixed, |_| {
                UnitKindClass::Other
            }),
            Err(BrainError::InvalidConfig)
        );
        let dead_query = TargetQuery {
            attacker: EntityId::new(99, 1),
            ..query
        };
        assert_eq!(
            acquire_nearest_enemy(&dead_query, &arena, &comps, &partition, &mixed, |_| {
                UnitKindClass::Other
            }),
            Err(BrainError::InvalidEntity)
        );
        Ok(())
    }

    #[test]
    fn brain_advance_all_shroud_gates_acquisition_retention_and_explicit_attack()
    -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut comps = EntityColumns::new();
        let mut partition = PartitionGrid::new();
        let shooter = spawn_unit(
            &mut arena,
            &mut comps,
            &mut partition,
            FixedVec2::ZERO,
            0,
            0,
        )?;
        let enemy = spawn_unit(
            &mut arena,
            &mut comps,
            &mut partition,
            vec2_raw(0, 100 * 65_536),
            0,
            1,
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
        brains
            .attach(
                &arena,
                shooter,
                BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        let shrouded = shroud_grid_from_statuses(8, 8, 2, vec![0_u8; 8 * 8 * 2])?;
        let mut fogged_statuses = vec![0_u8; 8 * 8 * 2];
        fogged_statuses[plane_index(8, 8, 0, 0, 2)] = 1;
        let fogged = shroud_grid_from_statuses(8, 8, 2, fogged_statuses)?;
        let mut clear_statuses = vec![0_u8; 8 * 8 * 2];
        clear_statuses[plane_index(8, 8, 0, 0, 2)] = 2;
        let clear = shroud_grid_from_statuses(8, 8, 2, clear_statuses)?;

        let shrouded_ctx = BrainContext {
            arena: &arena,
            components: &comps,
            partition: &partition,
            weapons: &weapons,
            shroud: &shrouded,
        };
        assert_eq!(
            brains
                .advance_all(&shrouded_ctx, &mut turrets, |_| UnitKindClass::Other)
                .map_err(|e| e.to_string())?,
            1
        );
        assert_eq!(
            brains.get(&arena, shooter).map(BrainState::acquired_target),
            Some(None)
        );
        assert_eq!(
            brains.get(&arena, shooter).map(BrainState::order),
            Some(BrainOrder::Idle)
        );
        assert_eq!(
            turrets.get(&arena, shooter).map(TurretState::target),
            Some(None)
        );
        assert!(arena.is_alive(enemy));

        let fogged_ctx = BrainContext {
            arena: &arena,
            components: &comps,
            partition: &partition,
            weapons: &weapons,
            shroud: &fogged,
        };
        assert_eq!(
            brains
                .advance_all(&fogged_ctx, &mut turrets, |_| UnitKindClass::Other)
                .map_err(|e| e.to_string())?,
            1
        );
        assert_eq!(
            brains.get(&arena, shooter).map(BrainState::acquired_target),
            Some(None)
        );
        assert_eq!(
            brains.get(&arena, shooter).map(BrainState::order),
            Some(BrainOrder::Idle)
        );
        assert_eq!(
            turrets.get(&arena, shooter).map(TurretState::target),
            Some(None)
        );
        assert!(arena.is_alive(enemy));

        let clear_ctx = BrainContext {
            arena: &arena,
            components: &comps,
            partition: &partition,
            weapons: &weapons,
            shroud: &clear,
        };
        assert_eq!(
            brains
                .advance_all(&clear_ctx, &mut turrets, |_| UnitKindClass::Other)
                .map_err(|e| e.to_string())?,
            1
        );
        assert_eq!(
            brains.get(&arena, shooter).map(BrainState::acquired_target),
            Some(Some(enemy))
        );
        assert_eq!(
            turrets.get(&arena, shooter).map(TurretState::target),
            Some(Some(TurretTarget::Entity(enemy)))
        );

        // Losing visibility clears the acquired target and the turret target.
        assert_eq!(
            brains
                .advance_all(&fogged_ctx, &mut turrets, |_| UnitKindClass::Other)
                .map_err(|e| e.to_string())?,
            1
        );
        assert_eq!(
            brains.get(&arena, shooter).map(BrainState::acquired_target),
            Some(None)
        );
        assert_eq!(
            turrets.get(&arena, shooter).map(TurretState::target),
            Some(None)
        );

        // Explicit AttackTarget clears to Idle when target is not visible, and stays when visible.
        brains
            .set_order(&arena, shooter, BrainOrder::AttackTarget(enemy))
            .map_err(|e| e.to_string())?;
        assert_eq!(
            brains
                .advance_all(&fogged_ctx, &mut turrets, |_| UnitKindClass::Other)
                .map_err(|e| e.to_string())?,
            1
        );
        assert_eq!(
            brains.get(&arena, shooter).map(BrainState::order),
            Some(BrainOrder::Idle)
        );
        assert_eq!(
            brains
                .get(&arena, shooter)
                .map(BrainState::effective_target),
            Some(None)
        );
        assert_eq!(
            turrets.get(&arena, shooter).map(TurretState::target),
            Some(None)
        );

        brains
            .set_order(&arena, shooter, BrainOrder::AttackTarget(enemy))
            .map_err(|e| e.to_string())?;
        assert_eq!(
            brains
                .advance_all(&clear_ctx, &mut turrets, |_| UnitKindClass::Other)
                .map_err(|e| e.to_string())?,
            1
        );
        assert_eq!(
            brains.get(&arena, shooter).map(BrainState::order),
            Some(BrainOrder::AttackTarget(enemy))
        );
        assert_eq!(
            brains.get(&arena, shooter).map(BrainState::acquired_target),
            Some(None)
        );
        assert_eq!(
            brains
                .get(&arena, shooter)
                .map(BrainState::effective_target),
            Some(Some(enemy))
        );
        Ok(())
    }

    #[test]
    fn brain_advance_all_shroud_guard_search_and_owner_desync_preflight() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut comps = EntityColumns::new();
        let mut partition = PartitionGrid::new();
        let shooter = spawn_unit(
            &mut arena,
            &mut comps,
            &mut partition,
            FixedVec2::ZERO,
            0,
            0,
        )?;
        let enemy = spawn_unit(
            &mut arena,
            &mut comps,
            &mut partition,
            vec2_raw(0, 100 * 65_536),
            0,
            1,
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
        let guard_anchor = vec2_raw(0, 50 * 65_536);
        let guard_cfg = BrainConfig {
            vision_range: Fixed::from_int(10),
            guard_range: Fixed::from_int(220),
            ..BrainConfig::default()
        };
        let mut brains = BrainColumns::new();
        brains
            .attach(
                &arena,
                shooter,
                BrainState::from_parts(guard_cfg, BrainOrder::Guard(guard_anchor), None)
                    .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        let mut fogged_statuses = vec![0_u8; 8 * 8 * 2];
        fogged_statuses[plane_index(8, 8, 0, 0, 2)] = 1;
        let fogged = shroud_grid_from_statuses(8, 8, 2, fogged_statuses)?;
        let mut clear_statuses = vec![0_u8; 8 * 8 * 2];
        clear_statuses[plane_index(8, 8, 0, 0, 2)] = 2;
        let clear = shroud_grid_from_statuses(8, 8, 2, clear_statuses)?;

        let fogged_ctx = BrainContext {
            arena: &arena,
            components: &comps,
            partition: &partition,
            weapons: &weapons,
            shroud: &fogged,
        };
        assert_eq!(
            brains
                .advance_all(&fogged_ctx, &mut turrets, |_| UnitKindClass::Other)
                .map_err(|e| e.to_string())?,
            1
        );
        assert_eq!(
            brains.get(&arena, shooter).map(BrainState::acquired_target),
            Some(None)
        );

        let clear_ctx = BrainContext {
            arena: &arena,
            components: &comps,
            partition: &partition,
            weapons: &weapons,
            shroud: &clear,
        };
        assert_eq!(
            brains
                .advance_all(&clear_ctx, &mut turrets, |_| UnitKindClass::Other)
                .map_err(|e| e.to_string())?,
            1
        );
        assert_eq!(
            brains.get(&arena, shooter).map(BrainState::acquired_target),
            Some(Some(enemy))
        );

        let one_player = shroud_grid_from_statuses(8, 8, 1, vec![2_u8; 8 * 8])?;
        let brains_snap = brains.to_snapshot(&arena);
        let mut brains_writer = CanonicalWriter::new();
        brains.write_canonical(&arena, &mut brains_writer);
        let brains_bytes = brains_writer.as_slice().to_vec();
        let turrets_snap = turrets.to_snapshot(&arena);
        let mut turrets_writer = CanonicalWriter::new();
        turrets.write_canonical(&arena, &mut turrets_writer);
        let turrets_bytes = turrets_writer.as_slice().to_vec();

        let bad_ctx = BrainContext {
            arena: &arena,
            components: &comps,
            partition: &partition,
            weapons: &weapons,
            shroud: &one_player,
        };
        assert_eq!(
            brains.advance_all(&bad_ctx, &mut turrets, |_| UnitKindClass::Other),
            Err(BrainError::Desynchronized)
        );
        assert_eq!(brains.to_snapshot(&arena), brains_snap);
        let mut brains_writer_after = CanonicalWriter::new();
        brains.write_canonical(&arena, &mut brains_writer_after);
        assert_eq!(brains_writer_after.as_slice(), brains_bytes.as_slice());
        assert_eq!(turrets.to_snapshot(&arena), turrets_snap);
        let mut turrets_writer_after = CanonicalWriter::new();
        turrets.write_canonical(&arena, &mut turrets_writer_after);
        assert_eq!(turrets_writer_after.as_slice(), turrets_bytes.as_slice());

        assert_eq!(
            brains
                .advance_all(&clear_ctx, &mut turrets, |_| UnitKindClass::Other)
                .map_err(|e| e.to_string())?,
            1
        );
        assert_eq!(
            brains.get(&arena, shooter).map(BrainState::acquired_target),
            Some(Some(enemy))
        );
        Ok(())
    }
}
