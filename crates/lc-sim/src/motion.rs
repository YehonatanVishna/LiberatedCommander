// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic per-entity motion state columns with generation-owned slots.

use lc_math::{Angle, CanonicalWriter, Fixed, FixedVec2, atan2, cos, isqrt_u128, sin};
use serde::{Deserialize, Serialize};

use crate::combat::BodyDamageState;
use crate::components::{EntityColumns, EntityTransform};
use crate::entity::{EntityArena, EntityId, MAX_ENTITY_SLOTS};
use crate::locomotor::LocomotorKind;
use crate::partition::{PartitionGrid, partition_cell_of};

pub const MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION: u32 = 1;
pub const MAX_MOTION_WAYPOINTS: usize = 256;
/// Arrival radius for popping reached front waypoints: 1 world unit in Q16.16.
pub const MOTION_ARRIVAL_RADIUS_RAW: i32 = 65_536;
pub const MOTION_ARRIVAL_RADIUS: Fixed = Fixed::from_raw(MOTION_ARRIVAL_RADIUS_RAW);
/// Arrival radius for popping non-final (intermediate) waypoints: 2 world units in Q16.16.
pub const MOTION_INTERMEDIATE_ARRIVAL_RADIUS_RAW: i32 = 2 * MOTION_ARRIVAL_RADIUS_RAW;
pub const MOTION_INTERMEDIATE_ARRIVAL_RADIUS: Fixed =
    Fixed::from_raw(MOTION_INTERMEDIATE_ARRIVAL_RADIUS_RAW);
/// Heading error at and beyond which the steering speed limit is zero: 45 degrees.
pub const MOTION_STEERING_SLOWDOWN_ANGLE_RAW: u16 = 8_192;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MotionError {
    Desynchronized,
    InvalidEntity,
    AlreadyAttached,
    NotAttached,
    TooManyWaypoints,
    InvalidSpeed,
    InvalidSnapshot,
}

impl std::fmt::Display for MotionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Desynchronized => write!(f, "motion columns are out of sync with world state"),
            Self::InvalidEntity => write!(f, "motion entity is not alive"),
            Self::AlreadyAttached => write!(f, "motion component already attached"),
            Self::NotAttached => write!(f, "motion entity has no attached motion state"),
            Self::TooManyWaypoints => write!(f, "motion waypoint count exceeds maximum"),
            Self::InvalidSpeed => write!(f, "motion speed out of range"),
            Self::InvalidSnapshot => write!(f, "invalid motion columns snapshot"),
        }
    }
}

impl std::error::Error for MotionError {}

fn validate_motion(
    locomotor: LocomotorKind,
    current_speed: Fixed,
    waypoint_count: usize,
) -> Result<(), MotionError> {
    if waypoint_count > MAX_MOTION_WAYPOINTS {
        return Err(MotionError::TooManyWaypoints);
    }
    if current_speed < Fixed::ZERO || current_speed > locomotor.profile().max_speed_bound() {
        return Err(MotionError::InvalidSpeed);
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MotionState {
    locomotor: LocomotorKind,
    current_speed: Fixed,
    waypoints: Vec<FixedVec2>,
}

impl MotionState {
    pub fn new(locomotor: LocomotorKind, waypoints: Vec<FixedVec2>) -> Result<Self, MotionError> {
        Self::with_speed(locomotor, Fixed::ZERO, waypoints)
    }

    pub fn with_speed(
        locomotor: LocomotorKind,
        current_speed: Fixed,
        waypoints: Vec<FixedVec2>,
    ) -> Result<Self, MotionError> {
        validate_motion(locomotor, current_speed, waypoints.len())?;
        Ok(Self {
            locomotor,
            current_speed,
            waypoints,
        })
    }

    pub fn locomotor(&self) -> LocomotorKind {
        self.locomotor
    }

    pub fn current_speed(&self) -> Fixed {
        self.current_speed
    }

    pub fn waypoints(&self) -> &[FixedVec2] {
        &self.waypoints
    }

    pub fn set_waypoints(&mut self, waypoints: Vec<FixedVec2>) -> Result<(), MotionError> {
        if waypoints.len() > MAX_MOTION_WAYPOINTS {
            return Err(MotionError::TooManyWaypoints);
        }
        self.waypoints = waypoints;
        Ok(())
    }

    pub fn clear_waypoints(&mut self) {
        self.waypoints.clear();
    }
}

/// Maximum speed from which the profile can brake to rest within `distance`:
/// floor(sqrt(2 * braking * distance)) in Q16.16 raw units; zero/negative braking is unlimited.
fn braking_speed_limit(braking: Fixed, distance: Fixed) -> Fixed {
    let braking_raw = braking.to_raw().max(0);
    if braking_raw == 0 {
        return Fixed::MAX;
    }
    let distance_raw = distance.to_raw().max(0);
    let braking_w = u128::from(u32::try_from(braking_raw).unwrap_or(0));
    let distance_w = u128::from(u32::try_from(distance_raw).unwrap_or(0));
    let radicand = 2_u128.saturating_mul(braking_w).saturating_mul(distance_w);
    let root = isqrt_u128(radicand);
    let raw = i32::try_from(root).unwrap_or(i32::MAX);
    Fixed::from_raw(raw)
}

/// Linear heading-alignment speed limit: `max_speed` at 0 error, tapering to `0` at
/// `MOTION_STEERING_SLOWDOWN_ANGLE_RAW` (45 degrees) and beyond.
fn steering_speed_limit(max_speed: Fixed, heading_error_raw: u16) -> Fixed {
    let remaining = i32::from(MOTION_STEERING_SLOWDOWN_ANGLE_RAW)
        .saturating_sub(i32::from(heading_error_raw))
        .max(0);
    let alignment = Fixed::from_raw(remaining.saturating_mul(8));
    max_speed * alignment
}

/// Integrates one tick of deterministic waypoint-following motion into `transform`/`motion`.
/// Returns `true` iff the entity's horizontal position changed.
pub fn integrate_motion(
    damaged: bool,
    transform: &mut EntityTransform,
    motion: &mut MotionState,
) -> bool {
    let profile = motion.locomotor.profile();
    let max_speed = profile.effective_speed(damaged);
    let min_speed = profile.min_speed.min(max_speed);
    let position = transform.position();
    let mut yaw: Angle = transform.yaw();

    while let Some(&front) = motion.waypoints.first() {
        let arrival = if motion.waypoints.len() >= 2 {
            MOTION_INTERMEDIATE_ARRIVAL_RADIUS
        } else {
            MOTION_ARRIVAL_RADIUS
        };
        if position.dist(front) <= arrival {
            let _ = motion.waypoints.remove(0);
        } else {
            break;
        }
    }

    let desired_speed = match motion.waypoints.first().copied() {
        None => min_speed,
        Some(target) => {
            let delta = target - position;
            let desired_yaw = atan2(delta.y, delta.x);
            let can_turn = motion.current_speed >= profile.min_turn_speed;
            if can_turn {
                yaw =
                    yaw.advance_toward(desired_yaw, profile.effective_turn_rate(damaged).to_raw());
            }
            let limit = braking_speed_limit(profile.braking, position.dist(target));
            let base_desired = limit.max(min_speed).min(max_speed);
            if profile.min_speed == Fixed::ZERO && can_turn {
                let heading_error = yaw.shortest_delta_to(desired_yaw).unsigned_abs();
                let steering_limit = steering_speed_limit(max_speed, heading_error);
                let floor = if profile.min_turn_speed > min_speed {
                    profile.min_turn_speed.min(max_speed)
                } else {
                    min_speed
                };
                let steering_desired = steering_limit.max(floor).min(max_speed);
                base_desired.min(steering_desired)
            } else {
                base_desired
            }
        }
    };

    if motion.current_speed < desired_speed {
        motion.current_speed = (motion.current_speed + profile.acceleration).min(desired_speed);
    } else if motion.current_speed > desired_speed {
        motion.current_speed = (motion.current_speed - profile.braking).max(desired_speed);
    }

    let direction = FixedVec2::new(cos(yaw), sin(yaw));
    let next_position = position + direction.scale(motion.current_speed);
    *transform = EntityTransform::new(next_position, transform.altitude(), yaw);
    next_position != position
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MotionSlot {
    owner: EntityId,
    state: MotionState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MotionColumns {
    slots: Vec<Option<MotionSlot>>,
}

impl Default for MotionColumns {
    fn default() -> Self {
        Self::new()
    }
}

impl MotionColumns {
    pub fn new() -> Self {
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
        motion: MotionState,
    ) -> Result<(), MotionError> {
        validate_motion(
            motion.locomotor,
            motion.current_speed,
            motion.waypoints.len(),
        )?;
        if !arena.is_alive(id) {
            return Err(MotionError::InvalidEntity);
        }
        let slot_idx = usize::try_from(id.slot()).map_err(|_| MotionError::InvalidEntity)?;
        if slot_idx >= arena.slot_count() {
            return Err(MotionError::InvalidEntity);
        }
        if self.slots.len() > arena.slot_count() {
            return Err(MotionError::Desynchronized);
        }
        let already_attached = match self.slots.get(slot_idx) {
            Some(Some(existing)) => existing.owner == id,
            _ => false,
        };
        if already_attached {
            return Err(MotionError::AlreadyAttached);
        }
        self.slots.resize(arena.slot_count(), None);
        let Some(slot) = self.slots.get_mut(slot_idx) else {
            return Err(MotionError::InvalidEntity);
        };
        *slot = Some(MotionSlot {
            owner: id,
            state: motion,
        });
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

    pub fn get(&self, arena: &EntityArena, id: EntityId) -> Option<&MotionState> {
        if !arena.is_alive(id) {
            return None;
        }
        let slot_idx = usize::try_from(id.slot()).ok()?;
        match self.slots.get(slot_idx) {
            Some(Some(entry)) if entry.owner == id => Some(&entry.state),
            _ => None,
        }
    }

    pub fn set_waypoints(
        &mut self,
        arena: &EntityArena,
        id: EntityId,
        waypoints: Vec<FixedVec2>,
    ) -> Result<(), MotionError> {
        if waypoints.len() > MAX_MOTION_WAYPOINTS {
            return Err(MotionError::TooManyWaypoints);
        }
        if self.slots.len() > arena.slot_count() {
            return Err(MotionError::Desynchronized);
        }
        if !arena.is_alive(id) {
            return Err(MotionError::InvalidEntity);
        }
        let slot_idx = usize::try_from(id.slot()).map_err(|_| MotionError::InvalidEntity)?;
        match self.slots.get_mut(slot_idx) {
            Some(Some(entry)) if entry.owner == id => entry.state.set_waypoints(waypoints),
            _ => Err(MotionError::NotAttached),
        }
    }

    pub fn clear_waypoints(
        &mut self,
        arena: &EntityArena,
        id: EntityId,
    ) -> Result<(), MotionError> {
        if self.slots.len() > arena.slot_count() {
            return Err(MotionError::Desynchronized);
        }
        if !arena.is_alive(id) {
            return Err(MotionError::InvalidEntity);
        }
        let slot_idx = usize::try_from(id.slot()).map_err(|_| MotionError::InvalidEntity)?;
        match self.slots.get_mut(slot_idx) {
            Some(Some(entry)) if entry.owner == id => {
                entry.state.clear_waypoints();
                Ok(())
            }
            _ => Err(MotionError::NotAttached),
        }
    }

    pub fn advance_all(
        &mut self,
        arena: &EntityArena,
        components: &mut EntityColumns,
        partition: &mut PartitionGrid,
    ) -> Result<u32, MotionError> {
        if self.slots.len() != arena.slot_count() {
            return Err(MotionError::Desynchronized);
        }
        if components.slot_count() != arena.slot_count() {
            return Err(MotionError::Desynchronized);
        }
        if partition.len() != arena.live_count() {
            return Err(MotionError::Desynchronized);
        }
        for id in arena.iter_alive() {
            let Some(transform) = components.transform(arena, id) else {
                return Err(MotionError::Desynchronized);
            };
            if components.health(arena, id).is_none() {
                return Err(MotionError::Desynchronized);
            }
            if partition.cell_of(id) != Some(partition_cell_of(transform.position())) {
                return Err(MotionError::Desynchronized);
            }
        }

        let mut processed = 0_u32;
        for id in arena.iter_alive() {
            let slot_idx = usize::try_from(id.slot()).map_err(|_| MotionError::Desynchronized)?;
            let Some(Some(entry)) = self.slots.get_mut(slot_idx) else {
                continue;
            };
            if entry.owner != id {
                continue;
            }
            let Some(health) = components.health(arena, id) else {
                return Err(MotionError::Desynchronized);
            };
            let damaged = health.damage_state() != BodyDamageState::Pristine;
            let Some(mut transform) = components.transform(arena, id).copied() else {
                return Err(MotionError::Desynchronized);
            };
            let _ = integrate_motion(damaged, &mut transform, &mut entry.state);
            components
                .set_transform(arena, id, transform)
                .map_err(|_| MotionError::Desynchronized)?;
            if !partition.move_entity(id, transform.position()) {
                return Err(MotionError::Desynchronized);
            }
            processed += 1;
        }
        Ok(processed)
    }

    pub(crate) fn align_to_arena(&mut self, arena: &EntityArena) -> Result<(), MotionError> {
        if self.slots.len() > arena.slot_count() {
            return Err(MotionError::Desynchronized);
        }
        self.slots.resize(arena.slot_count(), None);
        Ok(())
    }

    pub fn to_snapshot(&self, arena: &EntityArena) -> MotionColumnsSnapshot {
        let mut slots: Vec<Option<MotionSlotSnapshot>> = self
            .slots
            .iter()
            .map(|slot| {
                slot.as_ref().map(|entry| MotionSlotSnapshot {
                    owner_generation: entry.owner.generation(),
                    locomotor_code: entry.state.locomotor.code(),
                    current_speed: entry.state.current_speed.to_raw(),
                    waypoints: entry
                        .state
                        .waypoints
                        .iter()
                        .map(|point| MotionWaypointSnapshot {
                            x: point.x.to_raw(),
                            y: point.y.to_raw(),
                        })
                        .collect(),
                })
            })
            .collect();
        let arena_slots = arena.slot_count();
        if slots.len() < arena_slots {
            slots.resize(arena_slots, None);
        }
        MotionColumnsSnapshot {
            format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots,
        }
    }

    pub fn from_snapshot(
        arena: &EntityArena,
        snap: &MotionColumnsSnapshot,
    ) -> Result<Self, MotionError> {
        if snap.format_version != MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION {
            return Err(MotionError::InvalidSnapshot);
        }
        if snap.slots.len() > MAX_ENTITY_SLOTS || snap.slots.len() != arena.slot_count() {
            return Err(MotionError::InvalidSnapshot);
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
                return Err(MotionError::InvalidSnapshot);
            };
            if slot_snap.owner_generation == 0 || slot_snap.owner_generation > arena_slot.generation
            {
                return Err(MotionError::InvalidSnapshot);
            }
            let is_reusable_dead = in_free.get(idx).copied().unwrap_or(false);
            if slot_snap.owner_generation == arena_slot.generation
                && !arena_slot.alive
                && is_reusable_dead
            {
                return Err(MotionError::InvalidSnapshot);
            }
            if slot_snap.waypoints.len() > MAX_MOTION_WAYPOINTS {
                return Err(MotionError::InvalidSnapshot);
            }
            let Some(locomotor) = LocomotorKind::from_code(slot_snap.locomotor_code) else {
                return Err(MotionError::InvalidSnapshot);
            };
            let waypoints: Vec<FixedVec2> = slot_snap
                .waypoints
                .iter()
                .map(|point| FixedVec2::new(Fixed::from_raw(point.x), Fixed::from_raw(point.y)))
                .collect();
            let state = MotionState::with_speed(
                locomotor,
                Fixed::from_raw(slot_snap.current_speed),
                waypoints,
            )
            .map_err(|_| MotionError::InvalidSnapshot)?;
            let slot_u32 = u32::try_from(idx).map_err(|_| MotionError::InvalidSnapshot)?;
            slots.push(Some(MotionSlot {
                owner: EntityId::new(slot_u32, slot_snap.owner_generation),
                state,
            }));
        }
        Ok(Self { slots })
    }

    pub fn write_canonical(&self, arena: &EntityArena, w: &mut CanonicalWriter) {
        let slot_len = if self.slots.len() > arena.slot_count() {
            self.slots.len()
        } else {
            arena.slot_count()
        };
        w.write_u32(u32::try_from(slot_len).unwrap_or(u32::MAX));
        for idx in 0..slot_len {
            match self.slots.get(idx).and_then(|slot| slot.as_ref()) {
                None => w.write_bool(false),
                Some(entry) => {
                    w.write_bool(true);
                    w.write_u32(entry.owner.generation());
                    w.write_u8(entry.state.locomotor.code());
                    w.write_i32(entry.state.current_speed.to_raw());
                    w.write_u32(u32::try_from(entry.state.waypoints.len()).unwrap_or(u32::MAX));
                    for point in &entry.state.waypoints {
                        w.write_i32(point.x.to_raw());
                        w.write_i32(point.y.to_raw());
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionWaypointSnapshot {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionSlotSnapshot {
    pub owner_generation: u32,
    pub locomotor_code: u8,
    pub current_speed: i32,
    pub waypoints: Vec<MotionWaypointSnapshot>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MotionColumnsSnapshot {
    pub format_version: u32,
    pub slots: Vec<Option<MotionSlotSnapshot>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::{ArmorId, DamageableState};
    use crate::entity::{
        ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION, EntityArenaSnapshot, EntitySlotSnapshot,
    };
    use crate::partition::PartitionCell;

    type AdvanceFixture = (EntityArena, EntityColumns, MotionColumns, PartitionGrid);

    fn alloc_ok(arena: &mut EntityArena) -> Result<EntityId, String> {
        arena.alloc().map_err(|e| e.to_string())
    }

    fn tank_state() -> Result<MotionState, String> {
        MotionState::new(LocomotorKind::Tank, Vec::new()).map_err(|e| e.to_string())
    }

    fn canonical_bytes(columns: &MotionColumns, arena: &EntityArena) -> Vec<u8> {
        let mut writer = CanonicalWriter::new();
        columns.write_canonical(arena, &mut writer);
        writer.as_slice().to_vec()
    }

    fn live_slot_at(
        snap: &MotionColumnsSnapshot,
        index: usize,
    ) -> Result<&MotionSlotSnapshot, String> {
        match snap.slots.get(index) {
            Some(Some(slot)) => Ok(slot),
            _ => Err(format!("missing live slot {index}")),
        }
    }

    fn live_slot_mut(
        snap: &mut MotionColumnsSnapshot,
        index: usize,
    ) -> Result<&mut MotionSlotSnapshot, String> {
        let Some(entry) = snap.slots.get_mut(index) else {
            return Err(format!("missing slot {index}"));
        };
        match entry {
            Some(slot) => Ok(slot),
            None => Err(format!("slot {index} not present")),
        }
    }

    fn health_with(max_units: i32, initial_units: i32) -> Result<DamageableState, String> {
        DamageableState::new(
            Fixed::from_int(max_units),
            Fixed::from_int(initial_units),
            ArmorId::ArmorDefault,
        )
        .map_err(|e| e.to_string())
    }

    fn spawn_entity(
        arena: &mut EntityArena,
        columns: &mut EntityColumns,
        transform: EntityTransform,
        health: DamageableState,
    ) -> Result<EntityId, String> {
        columns
            .spawn(arena, transform, 0, 0, health)
            .map_err(|e| e.to_string())
    }

    fn motion_with_speed(
        locomotor: LocomotorKind,
        speed: Fixed,
        waypoints: Vec<FixedVec2>,
    ) -> Result<MotionState, String> {
        MotionState::with_speed(locomotor, speed, waypoints).map_err(|e| e.to_string())
    }

    fn wp(x: i32, y: i32) -> FixedVec2 {
        FixedVec2::new(Fixed::from_raw(x), Fixed::from_raw(y))
    }

    fn transform_at(x: i32, y: i32, altitude: i32, yaw: u16) -> EntityTransform {
        EntityTransform::new(wp(x, y), Fixed::from_raw(altitude), Angle::from_raw(yaw))
    }

    fn assert_transform(transform: EntityTransform, x: i32, y: i32, altitude: i32, yaw: u16) {
        assert_eq!(transform.position().x.to_raw(), x);
        assert_eq!(transform.position().y.to_raw(), y);
        assert_eq!(transform.altitude().to_raw(), altitude);
        assert_eq!(transform.yaw().to_raw(), yaw);
    }

    fn transform_of(
        columns: &EntityColumns,
        arena: &EntityArena,
        id: EntityId,
    ) -> Result<EntityTransform, String> {
        columns
            .transform(arena, id)
            .copied()
            .ok_or_else(|| format!("missing transform for {id}"))
    }

    fn motion_of<'a>(
        motions: &'a MotionColumns,
        arena: &EntityArena,
        id: EntityId,
    ) -> Result<&'a MotionState, String> {
        motions
            .get(arena, id)
            .ok_or_else(|| format!("missing motion for {id}"))
    }

    fn assert_preflight_rejected(
        arena: &EntityArena,
        components: &mut EntityColumns,
        motions: &mut MotionColumns,
        partition: &mut PartitionGrid,
    ) -> Result<(), String> {
        let arena_before = arena.to_snapshot();
        let components_before = components.to_snapshot();
        let motions_before = motions.to_snapshot(arena);
        let partition_before = partition.to_snapshot();
        let components_bytes_before = {
            let mut writer = CanonicalWriter::new();
            components.write_canonical(&mut writer);
            writer.as_slice().to_vec()
        };
        let motions_bytes_before = {
            let mut writer = CanonicalWriter::new();
            motions.write_canonical(arena, &mut writer);
            writer.as_slice().to_vec()
        };
        let partition_bytes_before = {
            let mut writer = CanonicalWriter::new();
            partition.write_canonical(&mut writer);
            writer.as_slice().to_vec()
        };
        let id0 = EntityId::new(0, 1);
        let id0_transform_before = components.transform(arena, id0).copied();
        let id0_motion_before = motions.get(arena, id0).cloned();

        assert_eq!(
            motions.advance_all(arena, components, partition),
            Err(MotionError::Desynchronized)
        );
        assert_eq!(arena.to_snapshot(), arena_before);
        assert_eq!(components.to_snapshot(), components_before);
        assert_eq!(motions.to_snapshot(arena), motions_before);
        assert_eq!(partition.to_snapshot(), partition_before);
        let components_bytes_after = {
            let mut writer = CanonicalWriter::new();
            components.write_canonical(&mut writer);
            writer.as_slice().to_vec()
        };
        let motions_bytes_after = {
            let mut writer = CanonicalWriter::new();
            motions.write_canonical(arena, &mut writer);
            writer.as_slice().to_vec()
        };
        let partition_bytes_after = {
            let mut writer = CanonicalWriter::new();
            partition.write_canonical(&mut writer);
            writer.as_slice().to_vec()
        };
        assert_eq!(components_bytes_after, components_bytes_before);
        assert_eq!(motions_bytes_after, motions_bytes_before);
        assert_eq!(partition_bytes_after, partition_bytes_before);
        assert_eq!(
            components.transform(arena, id0).copied(),
            id0_transform_before
        );
        assert_eq!(motions.get(arena, id0).cloned(), id0_motion_before);
        Ok(())
    }

    fn base_advance_fixture() -> Result<AdvanceFixture, String> {
        let mut arena = EntityArena::new();
        let mut columns = EntityColumns::new();
        let health = health_with(100, 100)?;
        let id0 = spawn_entity(
            &mut arena,
            &mut columns,
            transform_at(0, 0, 0, 0),
            health.clone(),
        )?;
        assert_eq!(id0, EntityId::new(0, 1));
        let p1 = wp(1_000_000, 0);
        let id1 = spawn_entity(
            &mut arena,
            &mut columns,
            EntityTransform::new(p1, Fixed::ZERO, Angle::ZERO),
            health,
        )?;
        assert_eq!(id1, EntityId::new(1, 1));
        let mut partition = PartitionGrid::new();
        partition
            .insert(id0, FixedVec2::ZERO)
            .map_err(|e| e.to_string())?;
        partition.insert(id1, p1).map_err(|e| e.to_string())?;
        let mut motions = MotionColumns::new();
        let m0 = motion_with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![wp(131_072, 0)])?;
        let m1 = motion_with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![wp(1_100_000, 0)])?;
        motions.attach(&arena, id0, m0).map_err(|e| e.to_string())?;
        motions.attach(&arena, id1, m1).map_err(|e| e.to_string())?;
        Ok((arena, columns, motions, partition))
    }

    #[test]
    fn motion_state_validation_and_getters() -> Result<(), String> {
        let empty = MotionState::new(LocomotorKind::Tank, Vec::new()).map_err(|e| e.to_string())?;
        assert_eq!(empty.current_speed().to_raw(), 0);
        assert!(empty.waypoints().is_empty());
        assert_eq!(empty.locomotor(), LocomotorKind::Tank);

        let cap = MotionState::with_speed(
            LocomotorKind::Wheeled,
            Fixed::from_raw(148_548),
            vec![FixedVec2::ZERO; 256],
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(cap.locomotor(), LocomotorKind::Wheeled);
        assert_eq!(cap.current_speed().to_raw(), 148_548);
        assert_eq!(cap.waypoints().len(), 256);

        let tank_at_bound =
            MotionState::with_speed(LocomotorKind::Tank, Fixed::from_raw(96_119), Vec::new())
                .map_err(|e| e.to_string())?;
        assert_eq!(tank_at_bound.current_speed().to_raw(), 96_119);
        assert_eq!(
            MotionState::with_speed(LocomotorKind::Tank, Fixed::from_raw(96_120), Vec::new()),
            Err(MotionError::InvalidSpeed)
        );
        assert_eq!(
            MotionState::with_speed(LocomotorKind::Tank, Fixed::from_raw(-1), Vec::new()),
            Err(MotionError::InvalidSpeed)
        );
        assert_eq!(
            MotionState::with_speed(
                LocomotorKind::Tank,
                Fixed::from_raw(96_120),
                vec![FixedVec2::ZERO; 257],
            ),
            Err(MotionError::TooManyWaypoints)
        );
        assert_eq!(
            MotionState::new(LocomotorKind::Tank, vec![FixedVec2::ZERO; 257]),
            Err(MotionError::TooManyWaypoints)
        );
        let heli_at_bound =
            MotionState::with_speed(LocomotorKind::Heli, Fixed::from_raw(207_531), Vec::new())
                .map_err(|e| e.to_string())?;
        assert_eq!(heli_at_bound.current_speed().to_raw(), 207_531);
        assert_eq!(
            MotionState::with_speed(LocomotorKind::Heli, Fixed::from_raw(207_532), Vec::new()),
            Err(MotionError::InvalidSpeed)
        );

        let waypoint = FixedVec2::new(Fixed::from_raw(123), Fixed::from_raw(-456));
        let jet = MotionState::with_speed(LocomotorKind::Jet, Fixed::from_raw(789), vec![waypoint])
            .map_err(|e| e.to_string())?;
        assert_eq!(jet.locomotor(), LocomotorKind::Jet);
        assert_eq!(jet.current_speed().to_raw(), 789);
        assert_eq!(jet.waypoints().len(), 1);
        let Some(stored) = jet.waypoints().first() else {
            return Err("missing stored waypoint".to_string());
        };
        assert_eq!(stored.x.to_raw(), 123);
        assert_eq!(stored.y.to_raw(), -456);

        assert_eq!(
            MotionError::Desynchronized.to_string(),
            "motion columns are out of sync with world state"
        );
        assert_eq!(
            MotionError::InvalidEntity.to_string(),
            "motion entity is not alive"
        );
        assert_eq!(
            MotionError::AlreadyAttached.to_string(),
            "motion component already attached"
        );
        assert_eq!(
            MotionError::TooManyWaypoints.to_string(),
            "motion waypoint count exceeds maximum"
        );
        assert_eq!(
            MotionError::InvalidSpeed.to_string(),
            "motion speed out of range"
        );
        assert_eq!(
            MotionError::InvalidSnapshot.to_string(),
            "invalid motion columns snapshot"
        );
        let _: &dyn std::error::Error = &MotionError::InvalidSpeed;
        Ok(())
    }

    #[test]
    fn motion_columns_attach_detach_and_stale_ownership() -> Result<(), String> {
        let mut columns = MotionColumns::new();
        assert_eq!(columns.slot_count(), 0);
        assert_eq!(columns.live_count(), 0);
        assert!(columns.is_empty());
        assert_eq!(MotionColumns::default(), MotionColumns::new());

        let empty_arena = EntityArena::new();
        assert_eq!(
            columns.attach(&empty_arena, EntityId::new(0, 1), tank_state()?),
            Err(MotionError::InvalidEntity)
        );

        let mut arena = EntityArena::new();
        let id0 = alloc_ok(&mut arena)?;
        assert_eq!(id0, EntityId::new(0, 1));
        let state0 = tank_state()?;
        columns
            .attach(&arena, id0, state0.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(columns.slot_count(), 1);
        assert_eq!(columns.live_count(), 1);
        assert!(!columns.is_empty());
        assert_eq!(columns.get(&arena, id0), Some(&state0));
        assert_eq!(
            columns.attach(&arena, id0, tank_state()?),
            Err(MotionError::AlreadyAttached)
        );
        assert_eq!(columns.get(&arena, id0), Some(&state0));
        assert!(columns.detach(id0));
        assert_eq!(columns.get(&arena, id0), None);
        assert_eq!(columns.live_count(), 0);
        assert_eq!(columns.slot_count(), 1);
        assert!(!columns.detach(id0));
        columns
            .attach(&arena, id0, tank_state()?)
            .map_err(|e| e.to_string())?;

        let id1 = alloc_ok(&mut arena)?;
        assert_eq!(id1, EntityId::new(1, 1));
        assert_eq!(columns.slot_count(), 1);
        assert_eq!(columns.get(&arena, id1), None);
        let lag = columns.to_snapshot(&arena);
        assert_eq!(lag.slots.len(), 2);
        assert_eq!(live_slot_at(&lag, 0)?.owner_generation, 1);
        assert_eq!(lag.slots.get(1), Some(&None));
        let lag_restored = MotionColumns::from_snapshot(&arena, &lag).map_err(|e| e.to_string())?;
        assert_eq!(lag_restored.to_snapshot(&arena), lag);
        assert_eq!(lag_restored.slot_count(), 2);
        assert_eq!(
            canonical_bytes(&columns, &arena),
            canonical_bytes(&lag_restored, &arena)
        );
        assert_eq!(
            canonical_bytes(&columns, &arena),
            vec![2, 0, 0, 0, 1, 1, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(columns.slot_count(), 1);
        assert_eq!(columns.get(&arena, id1), None);
        let state1 =
            MotionState::new(LocomotorKind::Wheeled, Vec::new()).map_err(|e| e.to_string())?;
        columns
            .attach(&arena, id1, state1.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(columns.slot_count(), 2);
        assert_eq!(columns.live_count(), 2);
        assert!(columns.get(&arena, id0).is_some());
        assert_eq!(columns.get(&arena, id1), Some(&state1));
        assert!(columns.detach(id1));
        assert_eq!(columns.get(&arena, id1), None);
        assert!(columns.detach(id0));
        assert_eq!(columns.live_count(), 0);

        let mut stale_arena = EntityArena::new();
        let mut stale_columns = MotionColumns::new();
        let stale_id = alloc_ok(&mut stale_arena)?;
        assert_eq!(stale_id, EntityId::new(0, 1));
        let stale_state = tank_state()?;
        stale_columns
            .attach(&stale_arena, stale_id, stale_state.clone())
            .map_err(|e| e.to_string())?;
        let before_free = stale_columns.to_snapshot(&stale_arena);
        assert_eq!(
            MotionColumns::from_snapshot(&stale_arena, &before_free).map_err(|e| e.to_string())?,
            stale_columns
        );
        assert_eq!(
            stale_columns.get(&stale_arena, stale_id),
            Some(&stale_state)
        );
        assert!(stale_arena.free(stale_id));
        assert_eq!(stale_columns.get(&stale_arena, stale_id), None);
        assert_eq!(stale_columns.live_count(), 1);
        let before_wrong_generation = stale_columns.to_snapshot(&stale_arena);
        assert!(!stale_columns.detach(EntityId::new(0, 2)));
        assert_eq!(
            stale_columns.to_snapshot(&stale_arena),
            before_wrong_generation
        );
        let stale_snapshot = stale_columns.to_snapshot(&stale_arena);
        assert_eq!(live_slot_at(&stale_snapshot, 0)?.owner_generation, 1);
        assert_eq!(stale_columns.get(&stale_arena, stale_id), None);
        assert!(stale_columns.detach(stale_id));
        assert_eq!(stale_columns.live_count(), 0);
        assert_eq!(stale_columns.to_snapshot(&stale_arena).slots, vec![None]);

        let mut reuse_arena = EntityArena::new();
        let mut reuse_columns = MotionColumns::new();
        let first = alloc_ok(&mut reuse_arena)?;
        assert_eq!(first, EntityId::new(0, 1));
        reuse_columns
            .attach(&reuse_arena, first, tank_state()?)
            .map_err(|e| e.to_string())?;
        assert!(reuse_arena.free(first));
        let new_id = alloc_ok(&mut reuse_arena)?;
        assert_eq!(new_id, EntityId::new(0, 2));
        assert_eq!(reuse_columns.get(&reuse_arena, new_id), None);
        let wheeled =
            MotionState::new(LocomotorKind::Wheeled, Vec::new()).map_err(|e| e.to_string())?;
        reuse_columns
            .attach(&reuse_arena, new_id, wheeled.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(reuse_columns.get(&reuse_arena, new_id), Some(&wheeled));
        assert_eq!(reuse_columns.get(&reuse_arena, first), None);
        assert_eq!(
            live_slot_at(&reuse_columns.to_snapshot(&reuse_arena), 0)?.owner_generation,
            2
        );
        assert_eq!(reuse_columns.live_count(), 1);
        let reuse_snapshot = reuse_columns.to_snapshot(&reuse_arena);
        assert_eq!(
            MotionColumns::from_snapshot(&reuse_arena, &reuse_snapshot)
                .map_err(|e| e.to_string())?,
            reuse_columns
        );
        Ok(())
    }

    #[test]
    fn motion_columns_snapshot_canonical_bytes_and_corruption() -> Result<(), String> {
        assert_eq!(MAX_MOTION_WAYPOINTS, 256);
        let mut arena = EntityArena::new();
        let id = alloc_ok(&mut arena)?;
        assert_eq!(id, EntityId::new(0, 1));
        let mut columns = MotionColumns::new();
        let state = MotionState::with_speed(
            LocomotorKind::Heli,
            Fixed::from_raw(1234),
            vec![
                FixedVec2::new(Fixed::from_raw(1), Fixed::from_raw(2)),
                FixedVec2::new(Fixed::from_raw(-3), Fixed::from_raw(4)),
            ],
        )
        .map_err(|e| e.to_string())?;
        columns
            .attach(&arena, id, state)
            .map_err(|e| e.to_string())?;

        let snap = columns.to_snapshot(&arena);
        let expected_snap = MotionColumnsSnapshot {
            format_version: 1,
            slots: vec![Some(MotionSlotSnapshot {
                owner_generation: 1,
                locomotor_code: 2,
                current_speed: 1234,
                waypoints: vec![
                    MotionWaypointSnapshot { x: 1, y: 2 },
                    MotionWaypointSnapshot { x: -3, y: 4 },
                ],
            })],
        };
        assert_eq!(snap, expected_snap);
        let json = serde_json::to_string(&snap).map_err(|e| e.to_string())?;
        let parsed: MotionColumnsSnapshot =
            serde_json::from_str(&json).map_err(|e| e.to_string())?;
        assert_eq!(parsed, snap);
        assert_eq!(
            MotionColumns::from_snapshot(&arena, &snap).map_err(|e| e.to_string())?,
            columns
        );

        let expected_bytes: Vec<u8> = vec![
            1, 0, 0, 0, // slot count
            1, // present
            1, 0, 0, 0, // owner_generation
            2, // Heli locomotor code
            210, 4, 0, 0, // current_speed 1234
            2, 0, 0, 0, // waypoint count
            1, 0, 0, 0, // waypoint x 1
            2, 0, 0, 0, // waypoint y 2
            253, 255, 255, 255, // waypoint x -3
            4, 0, 0, 0, // waypoint y 4
        ];
        assert_eq!(expected_bytes.len(), 34);
        assert_eq!(canonical_bytes(&columns, &arena), expected_bytes);

        let empty_columns = MotionColumns::new();
        assert_eq!(
            canonical_bytes(&empty_columns, &EntityArena::new()),
            vec![0, 0, 0, 0]
        );
        let empty_arena = EntityArena::new();
        let empty_snap = MotionColumnsSnapshot {
            format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: Vec::new(),
        };
        let restored_empty =
            MotionColumns::from_snapshot(&empty_arena, &empty_snap).map_err(|e| e.to_string())?;
        assert_eq!(restored_empty, MotionColumns::new());
        assert_eq!(
            MotionColumns::from_snapshot(&arena, &empty_snap),
            Err(MotionError::InvalidSnapshot)
        );
        let none_snap = MotionColumnsSnapshot {
            format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![None],
        };
        let restored_none =
            MotionColumns::from_snapshot(&arena, &none_snap).map_err(|e| e.to_string())?;
        assert_eq!(restored_none.live_count(), 0);
        assert_eq!(restored_none.slot_count(), 1);
        assert_eq!(canonical_bytes(&restored_none, &arena), vec![1, 0, 0, 0, 0]);
        assert_eq!(restored_none.to_snapshot(&arena), none_snap);

        let assert_invalid = |mutated: &MotionColumnsSnapshot, label: &str| {
            assert_ne!(mutated, &snap, "{label} mutation had no effect");
            assert_eq!(
                MotionColumns::from_snapshot(&arena, mutated),
                Err(MotionError::InvalidSnapshot),
                "expected InvalidSnapshot for {label}"
            );
        };

        let mut bad_version = snap.clone();
        bad_version.format_version = 2;
        assert_invalid(&bad_version, "format_version");

        let mut too_many_slots = snap.clone();
        too_many_slots.slots.push(None);
        assert_invalid(&too_many_slots, "slots len 2 on 1-slot arena");

        let mut no_slots = snap.clone();
        no_slots.slots.clear();
        assert_invalid(&no_slots, "slots len 0 on 1-slot arena");

        let mut zero_generation = snap.clone();
        let zero_slot = live_slot_mut(&mut zero_generation, 0)?;
        zero_slot.owner_generation = 0;
        assert_invalid(&zero_generation, "owner_generation zero");

        let mut future_generation = snap.clone();
        let future_slot = live_slot_mut(&mut future_generation, 0)?;
        future_slot.owner_generation = 2;
        assert_invalid(&future_generation, "future owner_generation");

        let mut max_generation_alive = snap.clone();
        let max_alive_slot = live_slot_mut(&mut max_generation_alive, 0)?;
        max_alive_slot.owner_generation = u32::MAX;
        assert_invalid(
            &max_generation_alive,
            "u32::MAX owner_generation on gen 1 arena",
        );

        let mut code_7 = snap.clone();
        let code_7_slot = live_slot_mut(&mut code_7, 0)?;
        code_7_slot.locomotor_code = 7;
        assert_invalid(&code_7, "locomotor code 7");

        let mut code_255 = snap.clone();
        let code_255_slot = live_slot_mut(&mut code_255, 0)?;
        code_255_slot.locomotor_code = 255;
        assert_invalid(&code_255, "locomotor code 255");

        let mut negative_speed = snap.clone();
        let negative_slot = live_slot_mut(&mut negative_speed, 0)?;
        negative_slot.current_speed = -1;
        assert_invalid(&negative_speed, "negative speed");

        let mut tank_over_speed = snap.clone();
        {
            let slot = live_slot_mut(&mut tank_over_speed, 0)?;
            slot.locomotor_code = 5;
            slot.current_speed = 96_120;
        }
        assert_invalid(&tank_over_speed, "Tank speed over bound");

        let mut too_many_waypoints = snap.clone();
        let waypoints_slot = live_slot_mut(&mut too_many_waypoints, 0)?;
        waypoints_slot.waypoints = vec![MotionWaypointSnapshot { x: 0, y: 0 }; 257];
        assert_invalid(&too_many_waypoints, "waypoint cap exceeded");

        let tank_at_bound = MotionColumnsSnapshot {
            format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![Some(MotionSlotSnapshot {
                owner_generation: 1,
                locomotor_code: 5,
                current_speed: 96_119,
                waypoints: Vec::new(),
            })],
        };
        let restored_tank =
            MotionColumns::from_snapshot(&arena, &tank_at_bound).map_err(|e| e.to_string())?;
        assert_eq!(restored_tank.to_snapshot(&arena), tank_at_bound);
        assert_eq!(
            restored_tank
                .get(&arena, id)
                .map(|state| state.current_speed().to_raw()),
            Some(96_119)
        );

        let max_waypoints_snap = MotionColumnsSnapshot {
            format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![Some(MotionSlotSnapshot {
                owner_generation: 1,
                locomotor_code: 5,
                current_speed: 0,
                waypoints: vec![MotionWaypointSnapshot { x: 0, y: 0 }; MAX_MOTION_WAYPOINTS],
            })],
        };
        let restored_max =
            MotionColumns::from_snapshot(&arena, &max_waypoints_snap).map_err(|e| e.to_string())?;
        assert_eq!(restored_max.to_snapshot(&arena), max_waypoints_snap);
        assert_eq!(
            restored_max
                .get(&arena, id)
                .map(|state| state.waypoints().len()),
            Some(MAX_MOTION_WAYPOINTS)
        );

        let retired_arena = EntityArena::from_snapshot(&EntityArenaSnapshot {
            format_version: ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION,
            slots: vec![EntitySlotSnapshot {
                generation: u32::MAX,
                alive: false,
            }],
            free_list: Vec::new(),
        })
        .map_err(|e| e.to_string())?;
        let retired_snapshot = MotionColumnsSnapshot {
            format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![Some(MotionSlotSnapshot {
                owner_generation: u32::MAX,
                locomotor_code: 5,
                current_speed: 0,
                waypoints: Vec::new(),
            })],
        };
        let restored_retired = MotionColumns::from_snapshot(&retired_arena, &retired_snapshot)
            .map_err(|e| e.to_string())?;
        assert_eq!(restored_retired.live_count(), 1);
        assert_eq!(
            restored_retired.get(&retired_arena, EntityId::new(0, u32::MAX)),
            None
        );
        assert_eq!(
            restored_retired.to_snapshot(&retired_arena),
            retired_snapshot
        );
        assert_eq!(
            canonical_bytes(&restored_retired, &retired_arena),
            vec![
                1, 0, 0, 0, // slot count
                1, // present
                255, 255, 255, 255, // retired generation u32::MAX
                5,   // Tank
                0, 0, 0, 0, // speed 0
                0, 0, 0, 0, // waypoint count
            ]
        );

        let reusable_max_arena = EntityArena::from_snapshot(&EntityArenaSnapshot {
            format_version: ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION,
            slots: vec![EntitySlotSnapshot {
                generation: u32::MAX,
                alive: false,
            }],
            free_list: vec![0],
        })
        .map_err(|e| e.to_string())?;
        let reusable_max_snapshot = MotionColumnsSnapshot {
            format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![Some(MotionSlotSnapshot {
                owner_generation: u32::MAX,
                locomotor_code: 5,
                current_speed: 0,
                waypoints: Vec::new(),
            })],
        };
        assert_eq!(
            MotionColumns::from_snapshot(&reusable_max_arena, &reusable_max_snapshot),
            Err(MotionError::InvalidSnapshot)
        );

        let mut freed_arena = EntityArena::new();
        let freed_id = alloc_ok(&mut freed_arena)?;
        assert_eq!(freed_id, EntityId::new(0, 1));
        assert!(freed_arena.free(freed_id));
        assert_eq!(freed_arena.slot_count(), 1);
        assert_eq!(
            freed_arena
                .to_snapshot()
                .slots
                .first()
                .map(|slot| slot.generation),
            Some(2)
        );
        let freed_snap = MotionColumnsSnapshot {
            format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![Some(MotionSlotSnapshot {
                owner_generation: 1,
                locomotor_code: 5,
                current_speed: 0,
                waypoints: Vec::new(),
            })],
        };
        let restored_freed =
            MotionColumns::from_snapshot(&freed_arena, &freed_snap).map_err(|e| e.to_string())?;
        assert_eq!(restored_freed.live_count(), 1);
        assert_eq!(restored_freed.get(&freed_arena, freed_id), None);
        assert_eq!(restored_freed.to_snapshot(&freed_arena), freed_snap);
        assert_eq!(
            canonical_bytes(&restored_freed, &freed_arena),
            vec![1, 0, 0, 0, 1, 1, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        let mut resurrect_arena = freed_arena.clone();
        let resurrect_id = alloc_ok(&mut resurrect_arena)?;
        assert_eq!(resurrect_id, EntityId::new(0, 2));
        assert_eq!(restored_freed.get(&resurrect_arena, resurrect_id), None);
        let mut replaced = restored_freed.clone();
        let replacement =
            MotionState::new(LocomotorKind::Wheeled, Vec::new()).map_err(|e| e.to_string())?;
        replaced
            .attach(&resurrect_arena, resurrect_id, replacement.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(
            replaced.get(&resurrect_arena, resurrect_id),
            Some(&replacement)
        );

        let equal_dead_generation = MotionColumnsSnapshot {
            format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![Some(MotionSlotSnapshot {
                owner_generation: 2,
                locomotor_code: 5,
                current_speed: 0,
                waypoints: Vec::new(),
            })],
        };
        assert_eq!(
            MotionColumns::from_snapshot(&freed_arena, &equal_dead_generation),
            Err(MotionError::InvalidSnapshot)
        );

        let current_with_extra = "{\"format_version\":1,\"slots\":[{\"owner_generation\":1,\"locomotor_code\":5,\"current_speed\":0,\"waypoints\":[]}],\"unknown_root\":true}";
        let parsed_current: MotionColumnsSnapshot =
            serde_json::from_str(current_with_extra).map_err(|e| e.to_string())?;
        assert_eq!(parsed_current.format_version, 1);
        let restored_current =
            MotionColumns::from_snapshot(&arena, &parsed_current).map_err(|e| e.to_string())?;
        assert_eq!(restored_current.live_count(), 1);

        let future_with_extra = "{\"format_version\":2,\"slots\":[],\"unknown_root\":true}";
        let parsed_future: MotionColumnsSnapshot =
            serde_json::from_str(future_with_extra).map_err(|e| e.to_string())?;
        assert_eq!(parsed_future.format_version, 2);
        assert_eq!(
            MotionColumns::from_snapshot(&empty_arena, &parsed_future),
            Err(MotionError::InvalidSnapshot)
        );

        let slot_unknown = "{\"format_version\":1,\"slots\":[{\"owner_generation\":1,\"locomotor_code\":5,\"current_speed\":0,\"waypoints\":[],\"extra\":1}]}";
        assert!(serde_json::from_str::<MotionColumnsSnapshot>(slot_unknown).is_err());

        let waypoint_unknown = "{\"format_version\":1,\"slots\":[{\"owner_generation\":1,\"locomotor_code\":5,\"current_speed\":0,\"waypoints\":[{\"x\":0,\"y\":0,\"extra\":1}]}]}";
        assert!(serde_json::from_str::<MotionColumnsSnapshot>(waypoint_unknown).is_err());
        Ok(())
    }

    #[test]
    fn motion_integration_pop_arrival_and_empty_waypoints() -> Result<(), String> {
        assert_eq!(MOTION_ARRIVAL_RADIUS_RAW, 65_536);
        assert_eq!(MOTION_ARRIVAL_RADIUS.to_raw(), 65_536);
        assert_eq!(MOTION_ARRIVAL_RADIUS, Fixed::from_raw(65_536));

        let mut transform = transform_at(0, 0, 327_680, 0);
        let mut motion = motion_with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![wp(65_536, 0)])?;
        assert!(!integrate_motion(false, &mut transform, &mut motion));
        assert_transform(transform, 0, 0, 327_680, 0);
        assert!(motion.waypoints().is_empty());
        assert_eq!(motion.current_speed().to_raw(), 0);

        let mut transform = transform_at(0, 0, 0, 0);
        let mut motion = motion_with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![wp(65_537, 0)])?;
        assert!(integrate_motion(false, &mut transform, &mut motion));
        let Some(front) = motion.waypoints().first() else {
            return Err("missing waypoint after non-arrival".to_string());
        };
        assert_eq!(motion.waypoints().len(), 1);
        assert_eq!(front.x.to_raw(), 65_537);
        assert_eq!(front.y.to_raw(), 0);
        assert_transform(transform, 5_097, 0, 0, 0);
        assert_eq!(motion.current_speed().to_raw(), 5_097);

        let mut transform = transform_at(0, 0, 0, 0);
        let waypoints = vec![wp(65_536, 0), wp(0, 65_536), wp(65_537, 0)];
        let mut motion = motion_with_speed(LocomotorKind::Tank, Fixed::ZERO, waypoints)?;
        assert!(integrate_motion(false, &mut transform, &mut motion));
        let Some(front) = motion.waypoints().first() else {
            return Err("missing remaining waypoint after pops".to_string());
        };
        assert_eq!(motion.waypoints().len(), 1);
        assert_eq!(front.x.to_raw(), 65_537);
        assert_eq!(front.y.to_raw(), 0);
        assert_transform(transform, 5_097, 0, 0, 0);
        assert_eq!(motion.current_speed().to_raw(), 5_097);

        let mut transform = transform_at(0, 0, 0, 12_345);
        let mut motion = motion_with_speed(LocomotorKind::Tank, Fixed::ZERO, Vec::new())?;
        assert!(!integrate_motion(false, &mut transform, &mut motion));
        assert_transform(transform, 0, 0, 0, 12_345);
        assert_eq!(motion.current_speed().to_raw(), 0);
        assert!(motion.waypoints().is_empty());

        let mut transform = transform_at(0, 0, 0, 0);
        let speed = Fixed::from_raw(10_000);
        let mut motion = motion_with_speed(LocomotorKind::Tank, speed, Vec::new())?;
        assert!(integrate_motion(false, &mut transform, &mut motion));
        assert_transform(transform, 2_718, 0, 0, 0);
        assert_eq!(motion.current_speed().to_raw(), 2_718);

        let mut transform = transform_at(0, 0, 0, 0);
        let speed = Fixed::from_raw(7_282);
        let mut motion = motion_with_speed(LocomotorKind::Tank, speed, Vec::new())?;
        assert!(!integrate_motion(false, &mut transform, &mut motion));
        assert_transform(transform, 0, 0, 0, 0);
        assert_eq!(motion.current_speed().to_raw(), 0);

        let mut transform = transform_at(0, 0, 0, 16_384);
        let mut motion = motion_with_speed(LocomotorKind::Jet, Fixed::ZERO, Vec::new())?;
        assert!(integrate_motion(false, &mut transform, &mut motion));
        assert_transform(transform, 0, 9_466, 0, 16_384);
        assert_eq!(motion.current_speed().to_raw(), 9_466);

        let mut transform = transform_at(0, 0, 0, 0);
        let speed = Fixed::from_raw(229_376);
        let mut motion = motion_with_speed(LocomotorKind::Jet, speed, Vec::new())?;
        assert!(integrate_motion(false, &mut transform, &mut motion));
        assert_transform(transform, 221_366, 0, 0, 0);
        assert_eq!(motion.current_speed().to_raw(), 221_366);

        let mut transform = transform_at(0, 0, 0, 0);
        let speed = Fixed::from_raw(98_304);
        let mut motion = motion_with_speed(LocomotorKind::Jet, speed, Vec::new())?;
        assert!(integrate_motion(false, &mut transform, &mut motion));
        assert_transform(transform, 98_304, 0, 0, 0);
        assert_eq!(motion.current_speed().to_raw(), 98_304);

        let mut transform = transform_at(0, 0, 0, 0);
        let speed = Fixed::from_raw(98_304);
        let waypoint = wp(65_537, 0);
        let mut motion = motion_with_speed(LocomotorKind::Jet, speed, vec![waypoint])?;
        assert!(integrate_motion(false, &mut transform, &mut motion));
        assert_transform(transform, 98_304, 0, 0, 0);
        assert_eq!(motion.current_speed().to_raw(), 98_304);
        assert_eq!(motion.waypoints().len(), 1);
        Ok(())
    }

    #[test]
    fn motion_integration_turn_gate_acceleration_and_braking_limit() -> Result<(), String> {
        for damaged in [false, true] {
            let mut transform = transform_at(0, 0, 0, 15_984);
            let waypoint = wp(0, 200_000);
            let mut motion = motion_with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![waypoint])?;
            assert!(integrate_motion(damaged, &mut transform, &mut motion));
            assert_transform(transform, 0, 5_097, 0, 16_384);
            assert_eq!(motion.current_speed().to_raw(), 5_097);
            assert_eq!(motion.waypoints().len(), 1);
        }

        let mut transform = transform_at(0, 0, 0, 0);
        let waypoint = wp(200_000, 200_000);
        let mut motion = motion_with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![waypoint])?;
        assert!(integrate_motion(false, &mut transform, &mut motion));
        assert_transform(transform, 5_080, 415, 0, 850);
        assert_eq!(motion.current_speed().to_raw(), 5_097);
        assert_eq!(motion.waypoints().len(), 1);

        let mut transform = transform_at(0, 0, 0, 0);
        let speed = Fixed::from_raw(21_844);
        let waypoint = wp(0, 200_000);
        let mut motion = motion_with_speed(LocomotorKind::Wheeled, speed, vec![waypoint])?;
        assert!(integrate_motion(false, &mut transform, &mut motion));
        assert_transform(transform, 29_854, 0, 0, 0);
        assert_eq!(motion.current_speed().to_raw(), 29_854);
        assert_eq!(motion.waypoints().len(), 1);

        let mut transform = transform_at(0, 0, 0, 15_049);
        let speed = Fixed::from_raw(29_854);
        let waypoint = wp(0, 200_000);
        let mut motion = motion_with_speed(LocomotorKind::Wheeled, speed, vec![waypoint])?;
        assert!(integrate_motion(false, &mut transform, &mut motion));
        assert_transform(transform, 0, 37_864, 0, 16_384);
        assert_eq!(motion.current_speed().to_raw(), 37_864);
        assert_eq!(motion.waypoints().len(), 1);

        let mut transform = transform_at(0, 0, 0, 0);
        let speed = Fixed::from_raw(50_000);
        let waypoint = wp(100_000, 0);
        let mut motion = motion_with_speed(LocomotorKind::Tank, speed, vec![waypoint])?;
        assert!(integrate_motion(false, &mut transform, &mut motion));
        assert_transform(transform, 42_718, 0, 0, 0);
        assert_eq!(motion.current_speed().to_raw(), 42_718);
        assert_eq!(motion.waypoints().len(), 1);

        let mut transform = transform_at(0, 0, 0, 0);
        let speed = Fixed::from_raw(40_000);
        let waypoint = wp(100_000, 0);
        let mut motion = motion_with_speed(LocomotorKind::Tank, speed, vec![waypoint])?;
        assert!(integrate_motion(false, &mut transform, &mut motion));
        assert_transform(transform, 38_162, 0, 0, 0);
        assert_eq!(motion.current_speed().to_raw(), 38_162);
        assert_eq!(motion.waypoints().len(), 1);

        let mut transform = transform_at(0, 0, 0, 0);
        let speed = Fixed::from_raw(65_536);
        let waypoint = wp(1_000_000, 0);
        let mut motion = motion_with_speed(LocomotorKind::Tank, speed, vec![waypoint])?;
        assert!(integrate_motion(false, &mut transform, &mut motion));
        assert_transform(transform, 70_633, 0, 0, 0);
        assert_eq!(motion.current_speed().to_raw(), 70_633);
        assert_eq!(motion.waypoints().len(), 1);

        let mut transform = transform_at(0, 0, 0, 0);
        let speed = Fixed::from_raw(65_536);
        let waypoint = wp(1_000_000, 0);
        let mut motion = motion_with_speed(LocomotorKind::Tank, speed, vec![waypoint])?;
        assert!(integrate_motion(true, &mut transform, &mut motion));
        assert_transform(transform, 65_536, 0, 0, 0);
        assert_eq!(motion.current_speed().to_raw(), 65_536);
        assert_eq!(motion.waypoints().len(), 1);

        let mut transform = transform_at(0, 0, 0, 0);
        let speed = Fixed::from_raw(96_119);
        let waypoint = wp(1_000_000, 0);
        let mut motion = motion_with_speed(LocomotorKind::Tank, speed, vec![waypoint])?;
        assert!(integrate_motion(true, &mut transform, &mut motion));
        assert_transform(transform, 88_837, 0, 0, 0);
        assert_eq!(motion.current_speed().to_raw(), 88_837);
        assert_eq!(motion.waypoints().len(), 1);
        Ok(())
    }

    #[test]
    fn motion_integration_damaged_stats_saturation_and_altitude() -> Result<(), String> {
        let mut transform = transform_at(0, 0, 0, 15_684);
        let waypoint = wp(0, 1_000_000);
        let mut motion = motion_with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![waypoint])?;
        assert!(integrate_motion(true, &mut transform, &mut motion));
        assert_transform(transform, 61, 5_097, 0, 16_260);
        assert_eq!(motion.current_speed().to_raw(), 5_097);
        assert_eq!(motion.waypoints().len(), 1);

        let mut transform = transform_at(0, 0, 0, 15_684);
        let waypoint = wp(0, 1_000_000);
        let mut motion = motion_with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![waypoint])?;
        assert!(integrate_motion(false, &mut transform, &mut motion));
        assert_transform(transform, 0, 5_097, 0, 16_384);
        assert_eq!(motion.current_speed().to_raw(), 5_097);
        assert_eq!(motion.waypoints().len(), 1);

        let mut transform = transform_at(0, 0, 123_456, 8_192);
        let waypoint = wp(1_000_000, 1_000_000);
        let mut motion = motion_with_speed(LocomotorKind::Wheeled, Fixed::ZERO, vec![waypoint])?;
        assert!(integrate_motion(false, &mut transform, &mut motion));
        assert_transform(transform, 5_664, 5_664, 123_456, 8_192);
        assert_eq!(motion.current_speed().to_raw(), 8_010);
        assert_eq!(motion.waypoints().len(), 1);

        let east = FixedVec2::new(Fixed::MAX, Fixed::ZERO);
        let mut transform = transform_at(i32::MAX, 0, 123_456, 0);
        let waypoint = wp(i32::MAX, 0);
        let speed = Fixed::from_raw(96_119);
        let mut motion = motion_with_speed(LocomotorKind::Tank, speed, vec![waypoint])?;
        assert!(!integrate_motion(false, &mut transform, &mut motion));
        assert_eq!(transform.position(), east);
        assert_transform(transform, i32::MAX, 0, 123_456, 0);
        assert_eq!(motion.current_speed().to_raw(), 88_837);
        assert!(motion.waypoints().is_empty());

        let west = FixedVec2::new(Fixed::MIN, Fixed::ZERO);
        let mut transform = transform_at(i32::MIN, 0, 123_456, 32_768);
        let waypoint = wp(i32::MIN, 0);
        let speed = Fixed::from_raw(96_119);
        let mut motion = motion_with_speed(LocomotorKind::Tank, speed, vec![waypoint])?;
        assert!(!integrate_motion(false, &mut transform, &mut motion));
        assert_eq!(transform.position(), west);
        assert_transform(transform, i32::MIN, 0, 123_456, 32_768);
        assert_eq!(motion.current_speed().to_raw(), 88_837);
        assert!(motion.waypoints().is_empty());
        Ok(())
    }

    #[test]
    fn braking_speed_limit_zero_negative_and_saturation() {
        let cases = [
            (7_282, 0, 0),
            (7_282, 65_537, 30_894),
            (7_282, 100_000, 38_162),
            (7_282, 131_072, 43_691),
            (7_282, 200_000, 53_970),
            (7_282, 1_000_000, 120_681),
            (10_194, 131_200, 51_719),
            (10_194, 200_000, 63_856),
            (10_194, 1_000_000, 142_786),
            (1, i32::MAX, 65_535),
            (i32::MAX, i32::MAX, i32::MAX),
        ];
        for (braking_raw, distance_raw, expected_raw) in cases {
            let limit =
                braking_speed_limit(Fixed::from_raw(braking_raw), Fixed::from_raw(distance_raw));
            assert_eq!(
                limit.to_raw(),
                expected_raw,
                "braking {braking_raw}, distance {distance_raw}"
            );
        }

        assert_eq!(
            braking_speed_limit(Fixed::ZERO, Fixed::from_int(100)),
            Fixed::MAX
        );
        assert_eq!(
            braking_speed_limit(Fixed::from_raw(-1), Fixed::from_int(100)),
            Fixed::MAX
        );
        assert_eq!(
            braking_speed_limit(Fixed::from_raw(7_282), Fixed::ZERO),
            Fixed::ZERO
        );
        assert_eq!(
            braking_speed_limit(Fixed::from_raw(7_282), Fixed::from_raw(-5)),
            Fixed::ZERO
        );

        let distances = [0, 65_537, 100_000, 200_000, 1_000_000];
        let expected = [0, 30_894, 38_162, 53_970, 120_681];
        let mut actual = Vec::new();
        for distance in distances {
            actual.push(
                braking_speed_limit(Fixed::from_raw(7_282), Fixed::from_raw(distance)).to_raw(),
            );
        }
        assert_eq!(actual, expected);
        for pair in expected.windows(2) {
            assert!(pair[0] < pair[1], "limits must strictly increase");
        }
        let mut distinct: Vec<i32> = Vec::new();
        for value in expected {
            if !distinct.contains(&value) {
                distinct.push(value);
            }
        }
        assert!(distinct.len() >= 4);
    }

    #[test]
    fn motion_columns_advance_all_integrates_active_and_moves_partition() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut columns = EntityColumns::new();
        let pristine = health_with(100, 100)?;
        let damaged_health = health_with(100, 40)?;
        let origin = FixedVec2::ZERO;
        let id0 = spawn_entity(
            &mut arena,
            &mut columns,
            transform_at(0, 0, 0, 0),
            pristine.clone(),
        )?;
        assert_eq!(id0, EntityId::new(0, 1));
        let id1_pos = wp(100, 200);
        let id1 = spawn_entity(
            &mut arena,
            &mut columns,
            EntityTransform::new(id1_pos, Fixed::ZERO, Angle::ZERO),
            pristine.clone(),
        )?;
        assert_eq!(id1, EntityId::new(1, 1));
        let id2_pos = wp(2_555_904, 0);
        let id2 = spawn_entity(
            &mut arena,
            &mut columns,
            EntityTransform::new(id2_pos, Fixed::ZERO, Angle::ZERO),
            damaged_health.clone(),
        )?;
        assert_eq!(id2, EntityId::new(2, 1));
        let id3 = spawn_entity(
            &mut arena,
            &mut columns,
            transform_at(0, 0, 0, 0),
            pristine.clone(),
        )?;
        assert_eq!(id3, EntityId::new(3, 1));

        let mut partition = PartitionGrid::new();
        partition.insert(id0, origin).map_err(|e| e.to_string())?;
        partition.insert(id1, id1_pos).map_err(|e| e.to_string())?;
        partition.insert(id2, id2_pos).map_err(|e| e.to_string())?;
        partition.insert(id3, origin).map_err(|e| e.to_string())?;

        let mut motions = MotionColumns::new();
        let id2_waypoint = wp(3_555_904, 0);
        let m2 = motion_with_speed(
            LocomotorKind::Wheeled,
            Fixed::from_raw(148_548),
            vec![id2_waypoint],
        )?;
        motions.attach(&arena, id2, m2).map_err(|e| e.to_string())?;
        let m3 = motion_with_speed(LocomotorKind::Tank, Fixed::ZERO, Vec::new())?;
        motions.attach(&arena, id3, m3).map_err(|e| e.to_string())?;
        assert!(columns.despawn(&mut arena, id3));
        assert!(partition.remove(id3));
        let m0 = motion_with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![wp(131_072, 0)])?;
        motions.attach(&arena, id0, m0).map_err(|e| e.to_string())?;

        let before_motions = motions.to_snapshot(&arena);
        assert_eq!(motions.live_count(), 3);
        let processed = motions
            .advance_all(&arena, &mut columns, &mut partition)
            .map_err(|e| e.to_string())?;
        assert_eq!(processed, 2);

        let cell0 = PartitionCell { x: 0, y: 0 };
        let cell1 = PartitionCell { x: 1, y: 0 };

        let t0 = transform_of(&columns, &arena, id0)?;
        assert_transform(t0, 5_097, 0, 0, 0);
        let m0_state = motion_of(&motions, &arena, id0)?;
        assert_eq!(m0_state.current_speed().to_raw(), 5_097);
        assert_eq!(m0_state.waypoints().len(), 1);
        let Some(front) = m0_state.waypoints().first() else {
            return Err("missing id0 waypoint".to_string());
        };
        assert_eq!(front.x.to_raw(), 131_072);
        assert_eq!(front.y.to_raw(), 0);
        assert_eq!(partition.cell_of(id0), Some(cell0));

        let t1 = transform_of(&columns, &arena, id1)?;
        assert_transform(t1, 100, 200, 0, 0);
        assert_eq!(partition.cell_of(id1), Some(cell0));

        let t2 = transform_of(&columns, &arena, id2)?;
        assert_transform(t2, 2_694_258, 0, 0, 0);
        let m2_state = motion_of(&motions, &arena, id2)?;
        assert_eq!(m2_state.current_speed().to_raw(), 138_354);
        assert_eq!(m2_state.waypoints().len(), 1);
        let Some(front) = m2_state.waypoints().first() else {
            return Err("missing id2 waypoint".to_string());
        };
        assert_eq!(front.x.to_raw(), 3_555_904);
        assert_eq!(front.y.to_raw(), 0);
        assert_eq!(partition.cell_of(id2), Some(cell1));
        assert_eq!(partition.entities_in_cell(cell0), &[id0, id1][..]);
        assert_eq!(partition.entities_in_cell(cell1), &[id2][..]);
        assert_eq!(partition.len(), 3);
        assert_eq!(partition.cell_count(), 2);

        assert_eq!(columns.owner(&arena, id0), Some(0));
        assert_eq!(columns.template_index(&arena, id0), Some(0));
        assert_eq!(columns.health(&arena, id0), Some(&pristine));
        assert_eq!(columns.owner(&arena, id1), Some(0));
        assert_eq!(columns.template_index(&arena, id1), Some(0));
        assert_eq!(columns.health(&arena, id1), Some(&pristine));
        assert_eq!(columns.owner(&arena, id2), Some(0));
        assert_eq!(columns.template_index(&arena, id2), Some(0));
        assert_eq!(columns.health(&arena, id2), Some(&damaged_health));

        assert_eq!(motions.get(&arena, id3), None);
        let stale_owner = motions
            .slots
            .get(3)
            .and_then(|slot| slot.as_ref())
            .map(|entry| entry.owner);
        assert_eq!(stale_owner, Some(EntityId::new(3, 1)));
        let after_motions = motions.to_snapshot(&arena);
        assert_eq!(after_motions.slots.get(3), before_motions.slots.get(3));
        assert_eq!(after_motions.slots.get(1), Some(&None));
        assert_eq!(motions.live_count(), 3);
        Ok(())
    }

    #[test]
    fn motion_columns_advance_all_preflight_failures_are_atomic() -> Result<(), String> {
        {
            let (arena, mut columns, mut motions, mut partition) = base_advance_fixture()?;
            let processed = motions
                .advance_all(&arena, &mut columns, &mut partition)
                .map_err(|e| e.to_string())?;
            assert_eq!(processed, 2);
            let id0 = EntityId::new(0, 1);
            let t0 = transform_of(&columns, &arena, id0)?;
            assert_transform(t0, 5_097, 0, 0, 0);
            let m0 = motion_of(&motions, &arena, id0)?;
            assert_eq!(m0.current_speed().to_raw(), 5_097);
            assert_eq!(m0.waypoints().len(), 1);
        }

        {
            let (arena, mut columns, mut motions, mut partition) = base_advance_fixture()?;
            motions.slots.truncate(1);
            assert_preflight_rejected(&arena, &mut columns, &mut motions, &mut partition)?;
        }

        {
            let (arena, mut columns, mut motions, mut partition) = base_advance_fixture()?;
            motions.slots.push(None);
            assert_preflight_rejected(&arena, &mut columns, &mut motions, &mut partition)?;
        }

        {
            let (arena, mut columns, _, mut partition) = base_advance_fixture()?;
            let mut motions = MotionColumns::new();
            assert_preflight_rejected(&arena, &mut columns, &mut motions, &mut partition)?;
        }

        {
            let (mut arena, mut columns, mut motions, mut partition) = base_advance_fixture()?;
            let new_id = arena.alloc().map_err(|e| e.to_string())?;
            assert_eq!(new_id, EntityId::new(2, 1));
            let zero = FixedVec2::ZERO;
            let new_motion = motion_with_speed(LocomotorKind::Tank, Fixed::ZERO, Vec::new())?;
            motions
                .attach(&arena, new_id, new_motion)
                .map_err(|e| e.to_string())?;
            partition.insert(new_id, zero).map_err(|e| e.to_string())?;
            assert_eq!(arena.slot_count(), 3);
            assert_eq!(columns.slot_count(), 2);
            assert_preflight_rejected(&arena, &mut columns, &mut motions, &mut partition)?;
        }

        {
            let (arena, mut columns, mut motions, mut partition) = base_advance_fixture()?;
            let id1 = EntityId::new(1, 1);
            assert!(partition.remove(id1));
            assert_preflight_rejected(&arena, &mut columns, &mut motions, &mut partition)?;
        }

        {
            let (arena, mut columns, mut motions, mut partition) = base_advance_fixture()?;
            let origin = FixedVec2::ZERO;
            let fake = EntityId::new(10, 1);
            partition.insert(fake, origin).map_err(|e| e.to_string())?;
            assert_preflight_rejected(&arena, &mut columns, &mut motions, &mut partition)?;
        }

        {
            let (arena, mut columns, mut motions, mut partition) = base_advance_fixture()?;
            let id1 = EntityId::new(1, 1);
            let origin = FixedVec2::ZERO;
            assert!(partition.remove(id1));
            let fake = EntityId::new(10, 1);
            partition.insert(fake, origin).map_err(|e| e.to_string())?;
            assert_eq!(partition.len(), 2);
            assert_preflight_rejected(&arena, &mut columns, &mut motions, &mut partition)?;
        }

        {
            let (arena, mut columns, mut motions, mut partition) = base_advance_fixture()?;
            let id1 = EntityId::new(1, 1);
            let moved = EntityTransform::new(wp(3_000_000, 0), Fixed::ZERO, Angle::ZERO);
            columns
                .set_transform(&arena, id1, moved)
                .map_err(|e| e.to_string())?;
            assert_preflight_rejected(&arena, &mut columns, &mut motions, &mut partition)?;
        }

        {
            let mut arena = EntityArena::new();
            let mut columns = EntityColumns::new();
            let health = health_with(100, 100)?;
            let zero = FixedVec2::ZERO;
            let id0 = spawn_entity(
                &mut arena,
                &mut columns,
                transform_at(0, 0, 0, 0),
                health.clone(),
            )?;
            assert_eq!(id0, EntityId::new(0, 1));
            let id1 = spawn_entity(&mut arena, &mut columns, transform_at(0, 0, 0, 0), health)?;
            assert_eq!(id1, EntityId::new(1, 1));
            assert!(columns.despawn(&mut arena, id1));
            let reused = arena.alloc().map_err(|e| e.to_string())?;
            assert_eq!(reused, EntityId::new(1, 2));
            let mut motions = MotionColumns::new();
            let m0 = motion_with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![wp(131_072, 0)])?;
            motions.attach(&arena, id0, m0).map_err(|e| e.to_string())?;
            let mut partition = PartitionGrid::new();
            partition.insert(id0, zero).map_err(|e| e.to_string())?;
            partition.insert(reused, zero).map_err(|e| e.to_string())?;
            assert_preflight_rejected(&arena, &mut columns, &mut motions, &mut partition)?;
        }
        Ok(())
    }

    #[test]
    fn motion_state_set_and_clear_waypoints_enforces_cap() -> Result<(), String> {
        let mut state = motion_with_speed(
            LocomotorKind::Tank,
            Fixed::from_raw(12_345),
            vec![wp(10, 20)],
        )?;
        let replacement = vec![wp(100, 200), wp(300, 400)];
        state
            .set_waypoints(replacement.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(state.locomotor(), LocomotorKind::Tank);
        assert_eq!(state.current_speed().to_raw(), 12_345);
        assert_eq!(state.waypoints(), replacement.as_slice());

        let before = state.clone();
        assert_eq!(
            state.set_waypoints(vec![wp(1, 2); MAX_MOTION_WAYPOINTS + 1]),
            Err(MotionError::TooManyWaypoints)
        );
        assert_eq!(state, before);

        let at_cap = vec![wp(7, 8); MAX_MOTION_WAYPOINTS];
        state
            .set_waypoints(at_cap.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(state.waypoints().len(), MAX_MOTION_WAYPOINTS);
        assert_eq!(state.locomotor(), LocomotorKind::Tank);
        assert_eq!(state.current_speed().to_raw(), 12_345);

        state.clear_waypoints();
        assert!(state.waypoints().is_empty());
        assert_eq!(state.locomotor(), LocomotorKind::Tank);
        assert_eq!(state.current_speed().to_raw(), 12_345);
        Ok(())
    }

    #[test]
    fn motion_columns_set_and_clear_waypoints_guards() -> Result<(), String> {
        assert_eq!(
            MotionError::NotAttached.to_string(),
            "motion entity has no attached motion state"
        );

        let mut arena = EntityArena::new();
        let id0 = alloc_ok(&mut arena)?;
        let id1 = alloc_ok(&mut arena)?;
        let id2 = alloc_ok(&mut arena)?;
        assert!(arena.free(id2));
        let id2_new = alloc_ok(&mut arena)?;
        assert_eq!(id2_new, EntityId::new(2, 2));

        let mut columns = MotionColumns::new();
        let s0 = motion_with_speed(LocomotorKind::Tank, Fixed::from_raw(5_000), vec![wp(1, 2)])?;
        columns.attach(&arena, id0, s0).map_err(|e| e.to_string())?;
        // Insert a stale generation-1 entry at slot 2 while id2_new (gen 2) owns the slot.
        columns.slots[2] = Some(MotionSlot {
            owner: id2,
            state: motion_with_speed(LocomotorKind::Wheeled, Fixed::ZERO, vec![wp(9, 9)])?,
        });

        let snap_before = columns.to_snapshot(&arena);
        let bytes_before = canonical_bytes(&columns, &arena);

        // Over-cap rejection is mutation-free.
        assert_eq!(
            columns.set_waypoints(&arena, id0, vec![wp(0, 0); MAX_MOTION_WAYPOINTS + 1]),
            Err(MotionError::TooManyWaypoints)
        );
        assert_eq!(columns.to_snapshot(&arena), snap_before);
        assert_eq!(canonical_bytes(&columns, &arena), bytes_before);

        // Dead/unknown entity rejected.
        assert_eq!(
            columns.set_waypoints(&arena, id2, vec![wp(3, 4)]),
            Err(MotionError::InvalidEntity)
        );
        assert_eq!(
            columns.clear_waypoints(&arena, id2),
            Err(MotionError::InvalidEntity)
        );
        assert_eq!(
            columns.set_waypoints(&arena, EntityId::new(99, 1), vec![wp(3, 4)]),
            Err(MotionError::InvalidEntity)
        );

        // Alive entity with no attached state rejected.
        assert_eq!(
            columns.set_waypoints(&arena, id1, vec![wp(3, 4)]),
            Err(MotionError::NotAttached)
        );
        assert_eq!(
            columns.clear_waypoints(&arena, id1),
            Err(MotionError::NotAttached)
        );

        // Alive entity whose slot holds a stale different-generation entry rejected.
        assert_eq!(
            columns.set_waypoints(&arena, id2_new, vec![wp(3, 4)]),
            Err(MotionError::NotAttached)
        );
        assert_eq!(
            columns.clear_waypoints(&arena, id2_new),
            Err(MotionError::NotAttached)
        );
        assert_eq!(columns.to_snapshot(&arena), snap_before);
        assert_eq!(canonical_bytes(&columns, &arena), bytes_before);

        // Desynchronized columns (slots.len() > arena.slot_count()) rejected mutation-free.
        columns.slots.push(None);
        let desync_snap = columns.to_snapshot(&arena);
        let desync_bytes = canonical_bytes(&columns, &arena);
        assert_eq!(
            columns.set_waypoints(&arena, id0, vec![wp(3, 4)]),
            Err(MotionError::Desynchronized)
        );
        assert_eq!(
            columns.clear_waypoints(&arena, id0),
            Err(MotionError::Desynchronized)
        );
        assert_eq!(columns.to_snapshot(&arena), desync_snap);
        assert_eq!(canonical_bytes(&columns, &arena), desync_bytes);
        columns.slots.pop();

        // Valid set and clear preserve locomotor, speed, and slot_count.
        let slot_count_before = columns.slot_count();
        columns
            .set_waypoints(&arena, id0, vec![wp(55, 66), wp(77, 88)])
            .map_err(|e| e.to_string())?;
        assert_eq!(columns.slot_count(), slot_count_before);
        let updated = motion_of(&columns, &arena, id0)?;
        assert_eq!(updated.locomotor(), LocomotorKind::Tank);
        assert_eq!(updated.current_speed().to_raw(), 5_000);
        assert_eq!(updated.waypoints(), [wp(55, 66), wp(77, 88)].as_slice());

        columns
            .clear_waypoints(&arena, id0)
            .map_err(|e| e.to_string())?;
        assert_eq!(columns.slot_count(), slot_count_before);
        let cleared = motion_of(&columns, &arena, id0)?;
        assert_eq!(cleared.locomotor(), LocomotorKind::Tank);
        assert_eq!(cleared.current_speed().to_raw(), 5_000);
        assert!(cleared.waypoints().is_empty());
        Ok(())
    }

    #[test]
    fn steering_speed_limit_constants_and_taper() {
        assert_eq!(MOTION_ARRIVAL_RADIUS_RAW, 65_536);
        assert_eq!(MOTION_INTERMEDIATE_ARRIVAL_RADIUS_RAW, 131_072);
        assert_eq!(MOTION_INTERMEDIATE_ARRIVAL_RADIUS, Fixed::from_raw(131_072));
        assert_eq!(MOTION_STEERING_SLOWDOWN_ANGLE_RAW, 8_192);

        let cases: [(i32, &[(u16, i32)]); 3] = [
            (
                96_119,
                &[
                    (0, 96_119),
                    (1, 96_107),
                    (2_048, 72_089),
                    (4_096, 48_060),
                    (6_144, 24_030),
                    (8_192, 0),
                    (8_193, 0),
                    (16_384, 0),
                    (32_768, 0),
                ],
            ),
            (
                65_536,
                &[
                    (0, 65_536),
                    (1, 65_528),
                    (2_048, 49_152),
                    (4_096, 32_768),
                    (6_144, 16_384),
                    (8_192, 0),
                ],
            ),
            (
                148_548,
                &[
                    (0, 148_548),
                    (1, 148_530),
                    (2_048, 111_411),
                    (4_096, 74_274),
                    (6_144, 37_137),
                    (8_192, 0),
                ],
            ),
        ];
        for (max_raw, expected) in cases {
            for &(error, expected_raw) in expected {
                assert_eq!(
                    steering_speed_limit(Fixed::from_raw(max_raw), error).to_raw(),
                    expected_raw,
                    "max {max_raw}, error {error}"
                );
            }
        }
        assert_eq!(steering_speed_limit(Fixed::ZERO, 0), Fixed::ZERO);

        let errors = [
            0_u16, 1, 2, 1_024, 2_048, 4_096, 6_144, 8_191, 8_192, 9_000, 32_768,
        ];
        let mut previous = i32::MAX;
        let mut distinct: Vec<i32> = Vec::new();
        for error in errors {
            let value = steering_speed_limit(Fixed::from_raw(96_119), error).to_raw();
            assert!(value <= previous, "steering limit must be non-increasing");
            previous = value;
            if !distinct.contains(&value) {
                distinct.push(value);
            }
        }
        assert!(distinct.len() >= 4);
    }

    #[test]
    fn integrate_motion_tank_steering_pivots_in_place_and_converges() -> Result<(), String> {
        let mut transform = transform_at(0, 0, 0, 0);
        let mut motion = motion_with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![wp(0, 655_360)])?;
        for tick in 1..=9_u16 {
            let moved = integrate_motion(false, &mut transform, &mut motion);
            assert!(!moved, "zero speed pivot must not move on tick {tick}");
            assert_transform(transform, 0, 0, 0, 850_u16 * tick);
            assert_eq!(motion.current_speed().to_raw(), 0);
            assert_eq!(motion.waypoints().len(), 1);
        }
        let moved = integrate_motion(false, &mut transform, &mut motion);
        assert!(moved);
        assert_transform(transform, 2_479, 2_630, 0, 8_500);
        assert_eq!(motion.current_speed().to_raw(), 3_614);
        assert_eq!(motion.waypoints().len(), 1);
        for _ in 11..=26_u32 {
            let _ = integrate_motion(false, &mut transform, &mut motion);
        }
        assert_transform(transform, 7_930, 613_701, 0, 18_346);
        assert_eq!(motion.current_speed().to_raw(), 36_086);
        assert_eq!(motion.waypoints().len(), 1);
        let moved = integrate_motion(false, &mut transform, &mut motion);
        assert!(moved);
        assert_transform(transform, 2_544, 641_997, 0, 18_346);
        assert_eq!(motion.current_speed().to_raw(), 28_804);
        assert!(motion.waypoints().is_empty());

        let mut damaged_transform = transform_at(0, 0, 0, 0);
        let mut damaged_motion = motion_with_speed(
            LocomotorKind::Tank,
            Fixed::from_raw(80_000),
            vec![wp(0, 655_360)],
        )?;
        assert!(integrate_motion(
            true,
            &mut damaged_transform,
            &mut damaged_motion
        ));
        assert_transform(damaged_transform, 72_607, 4_013, 0, 576);
        assert_eq!(damaged_motion.current_speed().to_raw(), 72_718);
        assert_eq!(damaged_motion.waypoints().len(), 1);

        let mut fresh_transform = transform_at(0, 0, 0, 0);
        let mut fresh_motion = motion_with_speed(
            LocomotorKind::Tank,
            Fixed::from_raw(80_000),
            vec![wp(0, 655_360)],
        )?;
        assert!(integrate_motion(
            false,
            &mut fresh_transform,
            &mut fresh_motion
        ));
        assert_transform(fresh_transform, 72_476, 5_920, 0, 850);
        assert_eq!(fresh_motion.current_speed().to_raw(), 72_718);
        assert_eq!(fresh_motion.waypoints().len(), 1);
        Ok(())
    }

    #[test]
    fn integrate_motion_wheeled_min_turn_floor_and_low_speed_gate() -> Result<(), String> {
        assert_eq!(
            LocomotorKind::Wheeled.profile().min_turn_speed.to_raw(),
            21_845
        );
        assert_eq!(LocomotorKind::Wheeled.profile().min_speed.to_raw(), 0);
        assert_eq!(LocomotorKind::Jet.profile().min_speed.to_raw(), 98_304);
        for kind in [
            LocomotorKind::BasicHuman,
            LocomotorKind::Dozer,
            LocomotorKind::Heli,
            LocomotorKind::Infantry,
            LocomotorKind::Tank,
        ] {
            assert_eq!(kind.profile().min_speed.to_raw(), 0);
            assert_eq!(kind.profile().min_turn_speed.to_raw(), 0);
        }

        let mut low_transform = transform_at(0, 0, 0, 0);
        let mut low_motion = motion_with_speed(
            LocomotorKind::Wheeled,
            Fixed::from_raw(21_844),
            vec![wp(0, 655_360)],
        )?;
        assert!(integrate_motion(false, &mut low_transform, &mut low_motion));
        assert_transform(low_transform, 29_854, 0, 0, 0);
        assert_eq!(low_motion.current_speed().to_raw(), 29_854);
        assert_eq!(low_motion.waypoints().len(), 1);

        let mut floor_transform = transform_at(0, 0, 0, 0);
        let mut floor_motion = motion_with_speed(
            LocomotorKind::Wheeled,
            Fixed::from_raw(30_000),
            vec![wp(0, 655_360)],
        )?;
        assert!(integrate_motion(
            false,
            &mut floor_transform,
            &mut floor_motion
        ));
        assert_transform(floor_transform, 21_666, 2_788, 0, 1_335);
        assert_eq!(floor_motion.current_speed().to_raw(), 21_845);
        assert_eq!(floor_motion.waypoints().len(), 1);
        Ok(())
    }

    #[test]
    fn integrate_motion_intermediate_pop_radius_and_final_precision() -> Result<(), String> {
        let mut transform = transform_at(0, 0, 0, 0);
        let mut motion = motion_with_speed(
            LocomotorKind::Tank,
            Fixed::ZERO,
            vec![wp(131_072, 0), wp(131_073, 0)],
        )?;
        assert!(integrate_motion(false, &mut transform, &mut motion));
        assert_eq!(motion.waypoints(), &[wp(131_073, 0)]);
        assert_transform(transform, 5_097, 0, 0, 0);
        assert_eq!(motion.current_speed().to_raw(), 5_097);

        let mut transform = transform_at(0, 0, 0, 0);
        let mut motion = motion_with_speed(
            LocomotorKind::Tank,
            Fixed::ZERO,
            vec![wp(131_073, 0), wp(0, 655_360)],
        )?;
        assert!(integrate_motion(false, &mut transform, &mut motion));
        assert_eq!(motion.waypoints().len(), 2);
        assert_eq!(motion.waypoints().first().copied(), Some(wp(131_073, 0)));
        assert_transform(transform, 5_097, 0, 0, 0);
        assert_eq!(motion.current_speed().to_raw(), 5_097);

        let mut transform = transform_at(0, 0, 0, 0);
        let mut motion = motion_with_speed(
            LocomotorKind::Tank,
            Fixed::ZERO,
            vec![wp(131_072, 0), wp(100_000, 0), wp(200_000, 0)],
        )?;
        assert!(integrate_motion(false, &mut transform, &mut motion));
        assert_eq!(motion.waypoints(), &[wp(200_000, 0)]);
        assert_transform(transform, 5_097, 0, 0, 0);
        assert_eq!(motion.current_speed().to_raw(), 5_097);

        let mut transform = transform_at(0, 0, 0, 0);
        let mut motion = motion_with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![wp(65_536, 0)])?;
        assert!(!integrate_motion(false, &mut transform, &mut motion));
        assert!(motion.waypoints().is_empty());
        assert_transform(transform, 0, 0, 0, 0);
        assert_eq!(motion.current_speed().to_raw(), 0);

        let mut transform = transform_at(0, 0, 0, 0);
        let mut motion = motion_with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![wp(65_537, 0)])?;
        assert!(integrate_motion(false, &mut transform, &mut motion));
        assert_eq!(motion.waypoints(), &[wp(65_537, 0)]);
        assert_transform(transform, 5_097, 0, 0, 0);
        assert_eq!(motion.current_speed().to_raw(), 5_097);

        let mut transform = transform_at(0, 0, 0, 0);
        let mut motion = motion_with_speed(LocomotorKind::Tank, Fixed::ZERO, vec![wp(100_000, 0)])?;
        assert!(integrate_motion(false, &mut transform, &mut motion));
        assert_eq!(motion.waypoints().len(), 1);
        assert_eq!(
            motion.waypoints().first().map(|p| p.x.to_raw()),
            Some(100_000)
        );
        assert_transform(transform, 5_097, 0, 0, 0);
        assert_eq!(motion.current_speed().to_raw(), 5_097);
        Ok(())
    }

    #[test]
    fn integrate_motion_jet_nonzero_min_speed_skips_steering() -> Result<(), String> {
        let mut jet_transform = transform_at(0, 0, 0, 0);
        let mut jet_motion = motion_with_speed(
            LocomotorKind::Jet,
            Fixed::from_raw(200_000),
            vec![wp(0, 65_536_000)],
        )?;
        assert!(integrate_motion(false, &mut jet_transform, &mut jet_motion));
        assert_transform(jet_transform, 208_769, 17_052, 0, 850);
        assert_eq!(jet_motion.current_speed().to_raw(), 209_466);
        assert_eq!(jet_motion.waypoints().len(), 1);

        let mut tank_transform = transform_at(0, 0, 0, 0);
        let mut tank_motion = motion_with_speed(
            LocomotorKind::Tank,
            Fixed::from_raw(80_000),
            vec![wp(0, 65_536_000)],
        )?;
        assert!(integrate_motion(
            false,
            &mut tank_transform,
            &mut tank_motion
        ));
        assert_transform(tank_transform, 72_476, 5_920, 0, 850);
        assert_eq!(tank_motion.current_speed().to_raw(), 72_718);
        assert_eq!(tank_motion.waypoints().len(), 1);
        Ok(())
    }
}
