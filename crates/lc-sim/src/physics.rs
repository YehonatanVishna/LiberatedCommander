// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic fixed-point physics columns with generation-owned slots.

use lc_math::{Angle, CanonicalWriter, Fixed, FixedVec2, cos, sin};
use serde::{Deserialize, Serialize};

use crate::components::{EntityColumns, EntityTransform};
use crate::entity::{EntityArena, EntityId, MAX_ENTITY_SLOTS};
use crate::partition::{PartitionGrid, partition_cell_of};

pub const PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION: u32 = 1;
pub const PHYSICS_GRAVITY_RAW: i32 = -65_536;
pub const PHYSICS_GRAVITY: Fixed = Fixed::from_raw(PHYSICS_GRAVITY_RAW);
pub const PHYSICS_DEFAULT_FORWARD_FRICTION_RAW: i32 = 9_830;
pub const PHYSICS_DEFAULT_FORWARD_FRICTION: Fixed =
    Fixed::from_raw(PHYSICS_DEFAULT_FORWARD_FRICTION_RAW);
pub const PHYSICS_DEFAULT_LATERAL_FRICTION_RAW: i32 = 9_830;
pub const PHYSICS_DEFAULT_LATERAL_FRICTION: Fixed =
    Fixed::from_raw(PHYSICS_DEFAULT_LATERAL_FRICTION_RAW);
pub const PHYSICS_DEFAULT_AERO_FRICTION_RAW: i32 = 0;
pub const PHYSICS_DEFAULT_AERO_FRICTION: Fixed = Fixed::from_raw(PHYSICS_DEFAULT_AERO_FRICTION_RAW);
pub const PHYSICS_DEFAULT_SHOCK_RESISTANCE_RAW: i32 = 0;
pub const PHYSICS_DEFAULT_SHOCK_RESISTANCE: Fixed =
    Fixed::from_raw(PHYSICS_DEFAULT_SHOCK_RESISTANCE_RAW);
pub const PHYSICS_GROUND_STIFFNESS_RAW: i32 = 32_768;
pub const PHYSICS_GROUND_STIFFNESS: Fixed = Fixed::from_raw(PHYSICS_GROUND_STIFFNESS_RAW);
pub const PHYSICS_VELOCITY_STOP_THRESHOLD_RAW: i32 = 66;
pub const PHYSICS_VELOCITY_STOP_THRESHOLD: Fixed =
    Fixed::from_raw(PHYSICS_VELOCITY_STOP_THRESHOLD_RAW);
pub const PHYSICS_MASS_INFANTRY_RAW: i32 = 655_360;
pub const PHYSICS_MASS_INFANTRY: Fixed = Fixed::from_raw(PHYSICS_MASS_INFANTRY_RAW);
pub const PHYSICS_MASS_DEBRIS_RAW: i32 = 1_638_400;
pub const PHYSICS_MASS_DEBRIS: Fixed = Fixed::from_raw(PHYSICS_MASS_DEBRIS_RAW);
pub const PHYSICS_MASS_VEHICLE_RAW: i32 = 3_276_800;
pub const PHYSICS_MASS_VEHICLE: Fixed = Fixed::from_raw(PHYSICS_MASS_VEHICLE_RAW);
pub const PHYSICS_MASS_AIRCRAFT_RAW: i32 = 5_242_880;
pub const PHYSICS_MASS_AIRCRAFT: Fixed = Fixed::from_raw(PHYSICS_MASS_AIRCRAFT_RAW);

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PhysicsError {
    Desynchronized,
    InvalidEntity,
    AlreadyAttached,
    InvalidMass,
    InvalidFriction,
    InvalidShockResistance,
    InvalidSnapshot,
}

impl std::fmt::Display for PhysicsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Desynchronized => write!(f, "physics columns are out of sync with world state"),
            Self::InvalidEntity => write!(f, "physics entity is not alive"),
            Self::AlreadyAttached => write!(f, "physics component already attached"),
            Self::InvalidMass => write!(f, "physics mass must be positive"),
            Self::InvalidFriction => write!(f, "physics friction out of range"),
            Self::InvalidShockResistance => write!(f, "physics shock resistance out of range"),
            Self::InvalidSnapshot => write!(f, "invalid physics columns snapshot"),
        }
    }
}

impl std::error::Error for PhysicsError {}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PhysicsConfig {
    pub mass: Fixed,
    pub shock_resistance: Fixed,
    pub forward_friction: Fixed,
    pub lateral_friction: Fixed,
    pub aero_friction: Fixed,
    pub allow_bouncing: bool,
}

impl PhysicsConfig {
    pub const fn with_mass(mass: Fixed) -> Self {
        Self {
            mass,
            shock_resistance: PHYSICS_DEFAULT_SHOCK_RESISTANCE,
            forward_friction: PHYSICS_DEFAULT_FORWARD_FRICTION,
            lateral_friction: PHYSICS_DEFAULT_LATERAL_FRICTION,
            aero_friction: PHYSICS_DEFAULT_AERO_FRICTION,
            allow_bouncing: false,
        }
    }
}

fn validate_config(config: PhysicsConfig) -> Result<(), PhysicsError> {
    if config.mass <= Fixed::ZERO {
        return Err(PhysicsError::InvalidMass);
    }
    if !(Fixed::ZERO..=Fixed::ONE).contains(&config.shock_resistance) {
        return Err(PhysicsError::InvalidShockResistance);
    }
    let unit = Fixed::ZERO..=Fixed::ONE;
    if !unit.contains(&config.forward_friction)
        || !unit.contains(&config.lateral_friction)
        || !unit.contains(&config.aero_friction)
    {
        return Err(PhysicsError::InvalidFriction);
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhysicsState {
    mass: Fixed,
    velocity_xy: FixedVec2,
    velocity_z: Fixed,
    shock_resistance: Fixed,
    forward_friction: Fixed,
    lateral_friction: Fixed,
    aero_friction: Fixed,
    allow_bouncing: bool,
}

impl PhysicsState {
    pub fn new(mass: Fixed) -> Result<Self, PhysicsError> {
        Self::from_config(PhysicsConfig::with_mass(mass))
    }

    pub fn from_config(config: PhysicsConfig) -> Result<Self, PhysicsError> {
        Self::with_velocity(config, FixedVec2::ZERO, Fixed::ZERO)
    }

    pub fn with_velocity(
        config: PhysicsConfig,
        velocity_xy: FixedVec2,
        velocity_z: Fixed,
    ) -> Result<Self, PhysicsError> {
        validate_config(config)?;
        Ok(Self {
            mass: config.mass,
            velocity_xy,
            velocity_z,
            shock_resistance: config.shock_resistance,
            forward_friction: config.forward_friction,
            lateral_friction: config.lateral_friction,
            aero_friction: config.aero_friction,
            allow_bouncing: config.allow_bouncing,
        })
    }

    pub const fn mass(&self) -> Fixed {
        self.mass
    }

    pub const fn velocity_xy(&self) -> FixedVec2 {
        self.velocity_xy
    }

    pub const fn velocity_z(&self) -> Fixed {
        self.velocity_z
    }

    pub const fn shock_resistance(&self) -> Fixed {
        self.shock_resistance
    }

    pub const fn forward_friction(&self) -> Fixed {
        self.forward_friction
    }

    pub const fn lateral_friction(&self) -> Fixed {
        self.lateral_friction
    }

    pub const fn aero_friction(&self) -> Fixed {
        self.aero_friction
    }

    pub const fn allow_bouncing(&self) -> bool {
        self.allow_bouncing
    }

    pub const fn config(&self) -> PhysicsConfig {
        PhysicsConfig {
            mass: self.mass,
            shock_resistance: self.shock_resistance,
            forward_friction: self.forward_friction,
            lateral_friction: self.lateral_friction,
            aero_friction: self.aero_friction,
            allow_bouncing: self.allow_bouncing,
        }
    }

    pub fn apply_force(&mut self, force_xy: FixedVec2, force_z: Fixed) {
        let dv_x = force_xy.x.checked_div(self.mass).unwrap_or(Fixed::ZERO);
        let dv_y = force_xy.y.checked_div(self.mass).unwrap_or(Fixed::ZERO);
        let dv_z = force_z.checked_div(self.mass).unwrap_or(Fixed::ZERO);
        self.velocity_xy = self.velocity_xy + FixedVec2::new(dv_x, dv_y);
        self.velocity_z = self.velocity_z + dv_z;
    }

    pub fn apply_shock(&mut self, force_xy: FixedVec2, force_z: Fixed) {
        let mass_raw = i128::from(self.mass.to_raw());
        if mass_raw <= 0 {
            return;
        }
        let scale_raw = i128::from((Fixed::ONE - self.shock_resistance).to_raw());
        let dv_x = clamp_i128_to_fixed(round_div_half_away(
            i128::from(force_xy.x.to_raw()) * scale_raw,
            mass_raw,
        ));
        let dv_y = clamp_i128_to_fixed(round_div_half_away(
            i128::from(force_xy.y.to_raw()) * scale_raw,
            mass_raw,
        ));
        let dv_z = clamp_i128_to_fixed(round_div_half_away(
            i128::from(force_z.to_raw()) * scale_raw,
            mass_raw,
        ));
        self.velocity_xy = self.velocity_xy + FixedVec2::new(dv_x, dv_y);
        self.velocity_z = self.velocity_z + dv_z;
    }
}

fn round_div_half_away(num: i128, den: i128) -> i128 {
    if den <= 0 {
        return 0;
    }
    let half = den / 2;
    if num >= 0 {
        (num + half) / den
    } else {
        -((-num + half) / den)
    }
}

fn clamp_i128_to_fixed(value: i128) -> Fixed {
    let lo = i128::from(i32::MIN);
    let hi = i128::from(i32::MAX);
    match i32::try_from(value.clamp(lo, hi)) {
        Ok(raw) => Fixed::from_raw(raw),
        Err(_) => {
            if value < 0 {
                Fixed::MIN
            } else {
                Fixed::MAX
            }
        }
    }
}

fn damp_anisotropic_xy(
    vel_xy: FixedVec2,
    yaw: Angle,
    forward_friction: Fixed,
    lateral_friction: Fixed,
) -> FixedVec2 {
    let cx = i128::from(cos(yaw).to_raw());
    let sy = i128::from(sin(yaw).to_raw());
    let dir_sq = cx * cx + sy * sy;
    if dir_sq == 0 {
        return vel_xy;
    }
    let vx = i128::from(vel_xy.x.to_raw());
    let vy = i128::from(vel_xy.y.to_raw());
    let keep_f = i128::from((Fixed::ONE - forward_friction).to_raw());
    let keep_l = i128::from((Fixed::ONE - lateral_friction).to_raw());
    let fwd_num = vx * cx + vy * sy;
    let lat_num = -vx * sy + vy * cx;
    let den = dir_sq * i128::from(Fixed::SCALE);
    let next_vx = clamp_i128_to_fixed(round_div_half_away(
        fwd_num * keep_f * cx - lat_num * keep_l * sy,
        den,
    ));
    let next_vy = clamp_i128_to_fixed(round_div_half_away(
        fwd_num * keep_f * sy + lat_num * keep_l * cx,
        den,
    ));
    FixedVec2::new(next_vx, next_vy)
}

fn clamp_tiny_velocity(value: Fixed) -> Fixed {
    if value.abs() < PHYSICS_VELOCITY_STOP_THRESHOLD {
        Fixed::ZERO
    } else {
        value
    }
}

/// Integrates one tick of deterministic gravity, friction, knockback, and ground bounce.
/// Returns `true` iff horizontal position or altitude changed.
pub fn integrate_physics(
    ground_z: Fixed,
    transform: &mut EntityTransform,
    physics: &mut PhysicsState,
) -> bool {
    let position = transform.position();
    let altitude = transform.altitude();
    let yaw = transform.yaw();
    let was_airborne = altitude > ground_z;
    let mut vel_xy = physics.velocity_xy;
    let mut vel_z = physics.velocity_z;

    if was_airborne {
        let aero_keep = Fixed::ONE - physics.aero_friction;
        vel_xy = vel_xy.scale(aero_keep);
        vel_z = (vel_z * aero_keep) + PHYSICS_GRAVITY;
    } else {
        if physics.forward_friction == physics.lateral_friction {
            vel_xy = vel_xy.scale(Fixed::ONE - physics.lateral_friction);
        } else {
            vel_xy = damp_anisotropic_xy(
                vel_xy,
                yaw,
                physics.forward_friction,
                physics.lateral_friction,
            );
        }
        vel_z = vel_z + PHYSICS_GRAVITY;
    }

    vel_xy = FixedVec2::new(clamp_tiny_velocity(vel_xy.x), clamp_tiny_velocity(vel_xy.y));
    vel_z = clamp_tiny_velocity(vel_z);

    let next_position = position + vel_xy;
    let mut next_altitude = altitude + vel_z;

    if next_altitude <= ground_z {
        next_altitude = ground_z;
        if physics.allow_bouncing && was_airborne && vel_z < Fixed::ZERO {
            let rebound = (-vel_z) * PHYSICS_GROUND_STIFFNESS;
            vel_z = clamp_tiny_velocity(rebound);
        } else {
            vel_z = Fixed::ZERO;
        }
    }

    physics.velocity_xy = vel_xy;
    physics.velocity_z = vel_z;
    *transform = EntityTransform::new(next_position, next_altitude, yaw);
    next_position != position || next_altitude != altitude
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PhysicsSlot {
    owner: EntityId,
    state: PhysicsState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhysicsColumns {
    slots: Vec<Option<PhysicsSlot>>,
}

impl Default for PhysicsColumns {
    fn default() -> Self {
        Self::new()
    }
}

impl PhysicsColumns {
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
        physics: PhysicsState,
    ) -> Result<(), PhysicsError> {
        validate_config(physics.config())?;
        if !arena.is_alive(id) {
            return Err(PhysicsError::InvalidEntity);
        }
        let slot_idx = usize::try_from(id.slot()).map_err(|_| PhysicsError::InvalidEntity)?;
        if slot_idx >= arena.slot_count() {
            return Err(PhysicsError::InvalidEntity);
        }
        if self.slots.len() > arena.slot_count() {
            return Err(PhysicsError::Desynchronized);
        }
        let already_attached = matches!(
            self.slots.get(slot_idx),
            Some(Some(existing)) if existing.owner == id
        );
        if already_attached {
            return Err(PhysicsError::AlreadyAttached);
        }
        self.slots.resize(arena.slot_count(), None);
        let Some(slot) = self.slots.get_mut(slot_idx) else {
            return Err(PhysicsError::InvalidEntity);
        };
        *slot = Some(PhysicsSlot {
            owner: id,
            state: physics,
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

    pub fn get(&self, arena: &EntityArena, id: EntityId) -> Option<&PhysicsState> {
        if !arena.is_alive(id) {
            return None;
        }
        let slot_idx = usize::try_from(id.slot()).ok()?;
        match self.slots.get(slot_idx) {
            Some(Some(entry)) if entry.owner == id => Some(&entry.state),
            _ => None,
        }
    }

    pub fn apply_force(
        &mut self,
        arena: &EntityArena,
        id: EntityId,
        force_xy: FixedVec2,
        force_z: Fixed,
    ) -> Result<(), PhysicsError> {
        let entry = self.live_entry_mut(arena, id)?;
        entry.state.apply_force(force_xy, force_z);
        Ok(())
    }

    pub fn apply_shock(
        &mut self,
        arena: &EntityArena,
        id: EntityId,
        force_xy: FixedVec2,
        force_z: Fixed,
    ) -> Result<(), PhysicsError> {
        let entry = self.live_entry_mut(arena, id)?;
        entry.state.apply_shock(force_xy, force_z);
        Ok(())
    }

    fn live_entry_mut(
        &mut self,
        arena: &EntityArena,
        id: EntityId,
    ) -> Result<&mut PhysicsSlot, PhysicsError> {
        if self.slots.len() > arena.slot_count() {
            return Err(PhysicsError::Desynchronized);
        }
        if !arena.is_alive(id) {
            return Err(PhysicsError::InvalidEntity);
        }
        let slot_idx = usize::try_from(id.slot()).map_err(|_| PhysicsError::InvalidEntity)?;
        match self.slots.get_mut(slot_idx) {
            Some(Some(entry)) if entry.owner == id => Ok(entry),
            _ => Err(PhysicsError::InvalidEntity),
        }
    }

    pub fn advance_all(
        &mut self,
        ground_z: Fixed,
        arena: &EntityArena,
        components: &mut EntityColumns,
        partition: &mut PartitionGrid,
    ) -> Result<u32, PhysicsError> {
        if self.slots.len() != arena.slot_count() {
            return Err(PhysicsError::Desynchronized);
        }
        if components.slot_count() != arena.slot_count() {
            return Err(PhysicsError::Desynchronized);
        }
        if partition.len() != arena.live_count() {
            return Err(PhysicsError::Desynchronized);
        }
        for id in arena.iter_alive() {
            let Some(transform) = components.transform(arena, id) else {
                return Err(PhysicsError::Desynchronized);
            };
            if partition.cell_of(id) != Some(partition_cell_of(transform.position())) {
                return Err(PhysicsError::Desynchronized);
            }
        }

        let mut processed = 0_u32;
        for id in arena.iter_alive() {
            let slot_idx = usize::try_from(id.slot()).map_err(|_| PhysicsError::Desynchronized)?;
            let Some(Some(entry)) = self.slots.get_mut(slot_idx) else {
                continue;
            };
            if entry.owner != id {
                continue;
            }
            let Some(mut transform) = components.transform(arena, id).copied() else {
                return Err(PhysicsError::Desynchronized);
            };
            let _ = integrate_physics(ground_z, &mut transform, &mut entry.state);
            components
                .set_transform(arena, id, transform)
                .map_err(|_| PhysicsError::Desynchronized)?;
            if !partition.move_entity(id, transform.position()) {
                return Err(PhysicsError::Desynchronized);
            }
            processed += 1;
        }
        Ok(processed)
    }

    pub(crate) fn align_to_arena(&mut self, arena: &EntityArena) -> Result<(), PhysicsError> {
        if self.slots.len() > arena.slot_count() {
            return Err(PhysicsError::Desynchronized);
        }
        self.slots.resize(arena.slot_count(), None);
        Ok(())
    }

    pub fn to_snapshot(&self, arena: &EntityArena) -> PhysicsColumnsSnapshot {
        let mut slots: Vec<Option<PhysicsSlotSnapshot>> = self
            .slots
            .iter()
            .map(|slot| {
                slot.as_ref().map(|entry| PhysicsSlotSnapshot {
                    owner_generation: entry.owner.generation(),
                    mass: entry.state.mass.to_raw(),
                    velocity_x: entry.state.velocity_xy.x.to_raw(),
                    velocity_y: entry.state.velocity_xy.y.to_raw(),
                    velocity_z: entry.state.velocity_z.to_raw(),
                    shock_resistance: entry.state.shock_resistance.to_raw(),
                    forward_friction: entry.state.forward_friction.to_raw(),
                    lateral_friction: entry.state.lateral_friction.to_raw(),
                    aero_friction: entry.state.aero_friction.to_raw(),
                    allow_bouncing: entry.state.allow_bouncing,
                })
            })
            .collect();
        let arena_slots = arena.slot_count();
        if slots.len() < arena_slots {
            slots.resize(arena_slots, None);
        }
        PhysicsColumnsSnapshot {
            format_version: PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots,
        }
    }

    pub fn from_snapshot(
        arena: &EntityArena,
        snap: &PhysicsColumnsSnapshot,
    ) -> Result<Self, PhysicsError> {
        if snap.format_version != PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION {
            return Err(PhysicsError::InvalidSnapshot);
        }
        if snap.slots.len() > MAX_ENTITY_SLOTS || snap.slots.len() != arena.slot_count() {
            return Err(PhysicsError::InvalidSnapshot);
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
                return Err(PhysicsError::InvalidSnapshot);
            };
            if slot_snap.owner_generation == 0 || slot_snap.owner_generation > arena_slot.generation
            {
                return Err(PhysicsError::InvalidSnapshot);
            }
            let is_reusable_dead = in_free.get(idx).copied().unwrap_or(false);
            if slot_snap.owner_generation == arena_slot.generation
                && !arena_slot.alive
                && is_reusable_dead
            {
                return Err(PhysicsError::InvalidSnapshot);
            }
            let config = PhysicsConfig {
                mass: Fixed::from_raw(slot_snap.mass),
                shock_resistance: Fixed::from_raw(slot_snap.shock_resistance),
                forward_friction: Fixed::from_raw(slot_snap.forward_friction),
                lateral_friction: Fixed::from_raw(slot_snap.lateral_friction),
                aero_friction: Fixed::from_raw(slot_snap.aero_friction),
                allow_bouncing: slot_snap.allow_bouncing,
            };
            let state = PhysicsState::with_velocity(
                config,
                FixedVec2::new(
                    Fixed::from_raw(slot_snap.velocity_x),
                    Fixed::from_raw(slot_snap.velocity_y),
                ),
                Fixed::from_raw(slot_snap.velocity_z),
            )
            .map_err(|_| PhysicsError::InvalidSnapshot)?;
            let slot_u32 = u32::try_from(idx).map_err(|_| PhysicsError::InvalidSnapshot)?;
            slots.push(Some(PhysicsSlot {
                owner: EntityId::new(slot_u32, slot_snap.owner_generation),
                state,
            }));
        }
        Ok(Self { slots })
    }

    pub fn write_canonical(&self, arena: &EntityArena, w: &mut CanonicalWriter) {
        let slot_len = self.slots.len().max(arena.slot_count());
        w.write_u32(u32::try_from(slot_len).unwrap_or(u32::MAX));
        for idx in 0..slot_len {
            match self.slots.get(idx).and_then(|slot| slot.as_ref()) {
                None => w.write_bool(false),
                Some(entry) => {
                    w.write_bool(true);
                    w.write_u32(entry.owner.generation());
                    w.write_i32(entry.state.mass.to_raw());
                    w.write_i32(entry.state.velocity_xy.x.to_raw());
                    w.write_i32(entry.state.velocity_xy.y.to_raw());
                    w.write_i32(entry.state.velocity_z.to_raw());
                    w.write_i32(entry.state.shock_resistance.to_raw());
                    w.write_i32(entry.state.forward_friction.to_raw());
                    w.write_i32(entry.state.lateral_friction.to_raw());
                    w.write_i32(entry.state.aero_friction.to_raw());
                    w.write_bool(entry.state.allow_bouncing);
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhysicsSlotSnapshot {
    pub owner_generation: u32,
    pub mass: i32,
    pub velocity_x: i32,
    pub velocity_y: i32,
    pub velocity_z: i32,
    pub shock_resistance: i32,
    pub forward_friction: i32,
    pub lateral_friction: i32,
    pub aero_friction: i32,
    pub allow_bouncing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhysicsColumnsSnapshot {
    pub format_version: u32,
    pub slots: Vec<Option<PhysicsSlotSnapshot>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::{ArmorId, DamageableState};
    use crate::entity::{
        ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION, EntityArenaSnapshot, EntitySlotSnapshot,
    };
    use crate::partition::PartitionCell;

    type AdvanceFixture = (EntityArena, EntityColumns, PhysicsColumns, PartitionGrid);

    fn alloc_ok(arena: &mut EntityArena) -> Result<EntityId, String> {
        arena.alloc().map_err(|e| e.to_string())
    }

    fn health_full() -> Result<DamageableState, String> {
        DamageableState::new(
            Fixed::from_int(100),
            Fixed::from_int(100),
            ArmorId::ArmorDefault,
        )
        .map_err(|e| e.to_string())
    }

    fn spawn_entity(
        arena: &mut EntityArena,
        columns: &mut EntityColumns,
        transform: EntityTransform,
    ) -> Result<EntityId, String> {
        let health = health_full()?;
        columns
            .spawn(arena, transform, 0, 0, health)
            .map_err(|e| e.to_string())
    }

    fn vec2(x: i32, y: i32) -> FixedVec2 {
        FixedVec2::new(Fixed::from_raw(x), Fixed::from_raw(y))
    }

    fn transform_at(x: i32, y: i32, altitude: i32, yaw: u16) -> EntityTransform {
        EntityTransform::new(vec2(x, y), Fixed::from_raw(altitude), Angle::from_raw(yaw))
    }

    fn assert_transform(transform: EntityTransform, x: i32, y: i32, altitude: i32, yaw: u16) {
        assert_eq!(transform.position().x.to_raw(), x);
        assert_eq!(transform.position().y.to_raw(), y);
        assert_eq!(transform.altitude().to_raw(), altitude);
        assert_eq!(transform.yaw().to_raw(), yaw);
    }

    fn assert_velocity(state: &PhysicsState, vx: i32, vy: i32, vz: i32) {
        assert_eq!(state.velocity_xy().x.to_raw(), vx);
        assert_eq!(state.velocity_xy().y.to_raw(), vy);
        assert_eq!(state.velocity_z().to_raw(), vz);
    }

    fn canonical_bytes(columns: &PhysicsColumns, arena: &EntityArena) -> Vec<u8> {
        let mut writer = CanonicalWriter::new();
        columns.write_canonical(arena, &mut writer);
        writer.as_slice().to_vec()
    }

    fn live_slot_at(
        snap: &PhysicsColumnsSnapshot,
        index: usize,
    ) -> Result<&PhysicsSlotSnapshot, String> {
        match snap.slots.get(index) {
            Some(Some(slot)) => Ok(slot),
            _ => Err(format!("missing live slot {index}")),
        }
    }

    fn live_slot_mut(
        snap: &mut PhysicsColumnsSnapshot,
        index: usize,
    ) -> Result<&mut PhysicsSlotSnapshot, String> {
        let Some(entry) = snap.slots.get_mut(index) else {
            return Err(format!("missing slot {index}"));
        };
        match entry {
            Some(slot) => Ok(slot),
            None => Err(format!("slot {index} not present")),
        }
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

    fn physics_of<'a>(
        columns: &'a PhysicsColumns,
        arena: &EntityArena,
        id: EntityId,
    ) -> Result<&'a PhysicsState, String> {
        columns
            .get(arena, id)
            .ok_or_else(|| format!("missing physics for {id}"))
    }

    fn assert_preflight_rejected(
        arena: &EntityArena,
        components: &mut EntityColumns,
        physics: &mut PhysicsColumns,
        partition: &mut PartitionGrid,
    ) -> Result<(), String> {
        let arena_before = arena.to_snapshot();
        let components_before = components.to_snapshot();
        let physics_before = physics.to_snapshot(arena);
        let partition_before = partition.to_snapshot();
        let components_bytes_before = {
            let mut writer = CanonicalWriter::new();
            components.write_canonical(&mut writer);
            writer.as_slice().to_vec()
        };
        let physics_bytes_before = canonical_bytes(physics, arena);
        let partition_bytes_before = {
            let mut writer = CanonicalWriter::new();
            partition.write_canonical(&mut writer);
            writer.as_slice().to_vec()
        };
        let id0 = EntityId::new(0, 1);
        let id0_transform_before = components.transform(arena, id0).copied();
        let id0_physics_before = physics.get(arena, id0).cloned();

        assert_eq!(
            physics.advance_all(Fixed::ZERO, arena, components, partition),
            Err(PhysicsError::Desynchronized)
        );
        assert_eq!(arena.to_snapshot(), arena_before);
        assert_eq!(components.to_snapshot(), components_before);
        assert_eq!(physics.to_snapshot(arena), physics_before);
        assert_eq!(partition.to_snapshot(), partition_before);
        let components_bytes_after = {
            let mut writer = CanonicalWriter::new();
            components.write_canonical(&mut writer);
            writer.as_slice().to_vec()
        };
        let physics_bytes_after = canonical_bytes(physics, arena);
        let partition_bytes_after = {
            let mut writer = CanonicalWriter::new();
            partition.write_canonical(&mut writer);
            writer.as_slice().to_vec()
        };
        assert_eq!(components_bytes_after, components_bytes_before);
        assert_eq!(physics_bytes_after, physics_bytes_before);
        assert_eq!(partition_bytes_after, partition_bytes_before);
        assert_eq!(
            components.transform(arena, id0).copied(),
            id0_transform_before
        );
        assert_eq!(physics.get(arena, id0).cloned(), id0_physics_before);
        Ok(())
    }

    fn base_advance_fixture() -> Result<AdvanceFixture, String> {
        let mut arena = EntityArena::new();
        let mut columns = EntityColumns::new();
        let id0 = spawn_entity(&mut arena, &mut columns, transform_at(0, 0, 0, 0))?;
        let p1 = vec2(2_555_904, 0);
        let id1 = spawn_entity(
            &mut arena,
            &mut columns,
            EntityTransform::new(p1, Fixed::ZERO, Angle::ZERO),
        )?;
        assert_eq!(id0, EntityId::new(0, 1));
        assert_eq!(id1, EntityId::new(1, 1));
        let mut partition = PartitionGrid::new();
        partition
            .insert(id0, FixedVec2::ZERO)
            .map_err(|e| e.to_string())?;
        partition.insert(id1, p1).map_err(|e| e.to_string())?;
        let mut physics = PhysicsColumns::new();
        let p0_state = PhysicsState::with_velocity(
            PhysicsConfig::with_mass(PHYSICS_MASS_INFANTRY),
            vec2(655_360, 0),
            Fixed::from_raw(196_608),
        )
        .map_err(|e| e.to_string())?;
        let p1_state = PhysicsState::with_velocity(
            PhysicsConfig::with_mass(PHYSICS_MASS_VEHICLE),
            vec2(131_072, 0),
            Fixed::ZERO,
        )
        .map_err(|e| e.to_string())?;
        physics
            .attach(&arena, id0, p0_state)
            .map_err(|e| e.to_string())?;
        physics
            .attach(&arena, id1, p1_state)
            .map_err(|e| e.to_string())?;
        Ok((arena, columns, physics, partition))
    }

    #[test]
    fn physics_state_validation_defaults_and_impulses() -> Result<(), String> {
        assert_eq!(PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION, 1);
        assert_eq!(PHYSICS_GRAVITY_RAW, -65_536);
        assert_eq!(PHYSICS_GRAVITY, Fixed::from_raw(-65_536));
        assert_eq!(PHYSICS_DEFAULT_FORWARD_FRICTION_RAW, 9_830);
        assert_eq!(PHYSICS_DEFAULT_FORWARD_FRICTION, Fixed::from_raw(9_830));
        assert_eq!(PHYSICS_DEFAULT_LATERAL_FRICTION_RAW, 9_830);
        assert_eq!(PHYSICS_DEFAULT_LATERAL_FRICTION, Fixed::from_raw(9_830));
        assert_eq!(PHYSICS_DEFAULT_AERO_FRICTION_RAW, 0);
        assert_eq!(PHYSICS_DEFAULT_AERO_FRICTION, Fixed::ZERO);
        assert_eq!(PHYSICS_DEFAULT_SHOCK_RESISTANCE_RAW, 0);
        assert_eq!(PHYSICS_DEFAULT_SHOCK_RESISTANCE, Fixed::ZERO);
        assert_eq!(PHYSICS_GROUND_STIFFNESS_RAW, 32_768);
        assert_eq!(PHYSICS_GROUND_STIFFNESS, Fixed::from_raw(32_768));
        assert_eq!(PHYSICS_VELOCITY_STOP_THRESHOLD_RAW, 66);
        assert_eq!(PHYSICS_VELOCITY_STOP_THRESHOLD, Fixed::from_raw(66));
        assert_eq!(PHYSICS_MASS_INFANTRY_RAW, 655_360);
        assert_eq!(PHYSICS_MASS_INFANTRY, Fixed::from_raw(655_360));
        assert_eq!(PHYSICS_MASS_DEBRIS_RAW, 1_638_400);
        assert_eq!(PHYSICS_MASS_DEBRIS, Fixed::from_raw(1_638_400));
        assert_eq!(PHYSICS_MASS_VEHICLE_RAW, 3_276_800);
        assert_eq!(PHYSICS_MASS_VEHICLE, Fixed::from_raw(3_276_800));
        assert_eq!(PHYSICS_MASS_AIRCRAFT_RAW, 5_242_880);
        assert_eq!(PHYSICS_MASS_AIRCRAFT, Fixed::from_raw(5_242_880));

        let infantry = PhysicsState::new(PHYSICS_MASS_INFANTRY).map_err(|e| e.to_string())?;
        assert_eq!(infantry.mass().to_raw(), 655_360);
        assert_velocity(&infantry, 0, 0, 0);
        assert_eq!(infantry.shock_resistance().to_raw(), 0);
        assert_eq!(infantry.forward_friction().to_raw(), 9_830);
        assert_eq!(infantry.lateral_friction().to_raw(), 9_830);
        assert_eq!(infantry.aero_friction().to_raw(), 0);
        assert!(!infantry.allow_bouncing());
        assert_eq!(
            infantry.config(),
            PhysicsConfig::with_mass(PHYSICS_MASS_INFANTRY)
        );

        assert_eq!(
            PhysicsState::new(Fixed::ZERO),
            Err(PhysicsError::InvalidMass)
        );
        assert_eq!(
            PhysicsState::new(Fixed::from_raw(-1)),
            Err(PhysicsError::InvalidMass)
        );

        let min_mass = PhysicsState::new(Fixed::from_raw(1)).map_err(|e| e.to_string())?;
        assert_eq!(min_mass.mass().to_raw(), 1);

        let base_cfg = PhysicsConfig::with_mass(PHYSICS_MASS_INFANTRY);
        assert_eq!(
            PhysicsState::from_config(PhysicsConfig {
                shock_resistance: Fixed::from_raw(-1),
                ..base_cfg
            }),
            Err(PhysicsError::InvalidShockResistance)
        );
        assert_eq!(
            PhysicsState::from_config(PhysicsConfig {
                shock_resistance: Fixed::from_raw(65_537),
                ..base_cfg
            }),
            Err(PhysicsError::InvalidShockResistance)
        );
        assert!(
            PhysicsState::from_config(PhysicsConfig {
                shock_resistance: Fixed::ZERO,
                ..base_cfg
            })
            .is_ok()
        );
        assert!(
            PhysicsState::from_config(PhysicsConfig {
                shock_resistance: Fixed::ONE,
                ..base_cfg
            })
            .is_ok()
        );

        for bad in [Fixed::from_raw(-1), Fixed::from_raw(65_537)] {
            assert_eq!(
                PhysicsState::from_config(PhysicsConfig {
                    forward_friction: bad,
                    ..base_cfg
                }),
                Err(PhysicsError::InvalidFriction)
            );
            assert_eq!(
                PhysicsState::from_config(PhysicsConfig {
                    lateral_friction: bad,
                    ..base_cfg
                }),
                Err(PhysicsError::InvalidFriction)
            );
            assert_eq!(
                PhysicsState::from_config(PhysicsConfig {
                    aero_friction: bad,
                    ..base_cfg
                }),
                Err(PhysicsError::InvalidFriction)
            );
        }
        for valid in [Fixed::ZERO, Fixed::ONE] {
            assert!(
                PhysicsState::from_config(PhysicsConfig {
                    forward_friction: valid,
                    lateral_friction: valid,
                    aero_friction: valid,
                    ..base_cfg
                })
                .is_ok()
            );
        }

        let mut forced = PhysicsState::new(PHYSICS_MASS_VEHICLE).map_err(|e| e.to_string())?;
        forced.apply_force(vec2(100 * 65_536, 0), Fixed::ZERO);
        assert_velocity(&forced, 131_072, 0, 0);

        let mut shock_zero = PhysicsState::new(PHYSICS_MASS_INFANTRY).map_err(|e| e.to_string())?;
        shock_zero.apply_shock(vec2(100 * 65_536, 0), Fixed::from_int(30));
        assert_velocity(&shock_zero, 655_360, 0, 196_608);

        let mut shock_quarter = PhysicsState::from_config(PhysicsConfig {
            shock_resistance: Fixed::from_raw(16_384),
            ..base_cfg
        })
        .map_err(|e| e.to_string())?;
        shock_quarter.apply_shock(vec2(100 * 65_536, 0), Fixed::from_int(40));
        assert_velocity(&shock_quarter, 491_520, 0, 196_608);

        let mut shock_full = PhysicsState::from_config(PhysicsConfig {
            shock_resistance: Fixed::ONE,
            ..base_cfg
        })
        .map_err(|e| e.to_string())?;
        shock_full.apply_shock(vec2(100 * 65_536, 0), Fixed::from_int(40));
        assert_velocity(&shock_full, 0, 0, 0);

        let mut shock_single_round = PhysicsState::from_config(PhysicsConfig {
            mass: Fixed::from_int(2),
            shock_resistance: Fixed::from_raw(32_768),
            ..base_cfg
        })
        .map_err(|e| e.to_string())?;
        shock_single_round.apply_shock(vec2(1, 0), Fixed::ZERO);
        assert_velocity(&shock_single_round, 0, 0, 0);

        let mut shock_sat = PhysicsState::from_config(PhysicsConfig {
            mass: Fixed::from_raw(1),
            shock_resistance: Fixed::ZERO,
            ..base_cfg
        })
        .map_err(|e| e.to_string())?;
        shock_sat.apply_shock(vec2(Fixed::MAX.to_raw(), Fixed::MIN.to_raw()), Fixed::ZERO);
        assert_velocity(&shock_sat, Fixed::MAX.to_raw(), Fixed::MIN.to_raw(), 0);

        let mut saturated = PhysicsState::with_velocity(
            PhysicsConfig::with_mass(Fixed::from_raw(1)),
            vec2(Fixed::MAX.to_raw(), Fixed::MIN.to_raw()),
            Fixed::MAX,
        )
        .map_err(|e| e.to_string())?;
        saturated.apply_force(vec2(Fixed::MAX.to_raw(), Fixed::MIN.to_raw()), Fixed::MAX);
        assert_velocity(&saturated, i32::MAX, i32::MIN, i32::MAX);

        assert_eq!(
            PhysicsError::Desynchronized.to_string(),
            "physics columns are out of sync with world state"
        );
        assert_eq!(
            PhysicsError::InvalidEntity.to_string(),
            "physics entity is not alive"
        );
        assert_eq!(
            PhysicsError::AlreadyAttached.to_string(),
            "physics component already attached"
        );
        assert_eq!(
            PhysicsError::InvalidMass.to_string(),
            "physics mass must be positive"
        );
        assert_eq!(
            PhysicsError::InvalidFriction.to_string(),
            "physics friction out of range"
        );
        assert_eq!(
            PhysicsError::InvalidShockResistance.to_string(),
            "physics shock resistance out of range"
        );
        assert_eq!(
            PhysicsError::InvalidSnapshot.to_string(),
            "invalid physics columns snapshot"
        );
        let _: &dyn std::error::Error = &PhysicsError::InvalidMass;
        Ok(())
    }

    #[test]
    fn physics_integration_ballistic_arc_friction_and_stop_threshold() -> Result<(), String> {
        let mut transform = transform_at(0, 0, 0, 0);
        let mut physics = PhysicsState::new(PHYSICS_MASS_INFANTRY).map_err(|e| e.to_string())?;
        physics.apply_shock(vec2(100 * 65_536, 0), Fixed::from_int(30));
        assert_velocity(&physics, 655_360, 0, 196_608);

        let expected = [
            (557_060, 131_072, 557_060, 131_072),
            (1_114_120, 196_608, 557_060, 65_536),
            (1_671_180, 196_608, 557_060, 0),
            (2_228_240, 131_072, 557_060, -65_536),
            (2_785_300, 0, 557_060, 0),
            (3_258_804, 0, 473_504, 0),
            (3_661_285, 0, 402_481, 0),
        ];
        for (px, alt, vx, vz) in expected {
            assert!(integrate_physics(Fixed::ZERO, &mut transform, &mut physics));
            assert_transform(transform, px, 0, alt, 0);
            assert_velocity(&physics, vx, 0, vz);
        }
        assert_eq!(
            partition_cell_of(transform.position()),
            PartitionCell { x: 1, y: 0 }
        );

        let zero_fric_cfg = PhysicsConfig {
            forward_friction: Fixed::ZERO,
            lateral_friction: Fixed::ZERO,
            aero_friction: Fixed::ZERO,
            ..PhysicsConfig::with_mass(PHYSICS_MASS_INFANTRY)
        };
        let mut t_pos_below = transform_at(0, 0, 0, 0);
        let mut p_pos_below = PhysicsState::with_velocity(zero_fric_cfg, vec2(65, 0), Fixed::ZERO)
            .map_err(|e| e.to_string())?;
        assert!(!integrate_physics(
            Fixed::ZERO,
            &mut t_pos_below,
            &mut p_pos_below
        ));
        assert_velocity(&p_pos_below, 0, 0, 0);

        let mut t_pos_at = transform_at(0, 0, 0, 0);
        let mut p_pos_at = PhysicsState::with_velocity(zero_fric_cfg, vec2(66, 0), Fixed::ZERO)
            .map_err(|e| e.to_string())?;
        assert!(integrate_physics(Fixed::ZERO, &mut t_pos_at, &mut p_pos_at));
        assert_transform(t_pos_at, 66, 0, 0, 0);
        assert_velocity(&p_pos_at, 66, 0, 0);

        let mut t_neg_below = transform_at(0, 0, 0, 0);
        let mut p_neg_below = PhysicsState::with_velocity(zero_fric_cfg, vec2(-65, 0), Fixed::ZERO)
            .map_err(|e| e.to_string())?;
        assert!(!integrate_physics(
            Fixed::ZERO,
            &mut t_neg_below,
            &mut p_neg_below
        ));
        assert_velocity(&p_neg_below, 0, 0, 0);

        let mut t_neg_at = transform_at(0, 0, 0, 0);
        let mut p_neg_at = PhysicsState::with_velocity(zero_fric_cfg, vec2(-66, 0), Fixed::ZERO)
            .map_err(|e| e.to_string())?;
        assert!(integrate_physics(Fixed::ZERO, &mut t_neg_at, &mut p_neg_at));
        assert_transform(t_neg_at, -66, 0, 0, 0);
        assert_velocity(&p_neg_at, -66, 0, 0);

        let mut resting_transform = transform_at(10, 20, 0, 12_345);
        let mut resting_physics =
            PhysicsState::new(PHYSICS_MASS_INFANTRY).map_err(|e| e.to_string())?;
        assert!(!integrate_physics(
            Fixed::ZERO,
            &mut resting_transform,
            &mut resting_physics
        ));
        assert_transform(resting_transform, 10, 20, 0, 12_345);
        assert_velocity(&resting_physics, 0, 0, 0);

        let mut sat_min = transform_at(i32::MIN, i32::MIN, i32::MIN, 0);
        let mut p_min = PhysicsState::with_velocity(
            zero_fric_cfg,
            vec2(i32::MIN, i32::MIN),
            Fixed::from_raw(i32::MIN),
        )
        .map_err(|e| e.to_string())?;
        assert!(!integrate_physics(
            Fixed::from_raw(i32::MIN),
            &mut sat_min,
            &mut p_min
        ));
        assert_transform(sat_min, i32::MIN, i32::MIN, i32::MIN, 0);
        assert_velocity(&p_min, i32::MIN, i32::MIN, 0);

        let mut sat_max = transform_at(i32::MAX, i32::MAX, i32::MAX, 0);
        let mut p_max = PhysicsState::with_velocity(
            zero_fric_cfg,
            vec2(i32::MAX, i32::MAX),
            Fixed::from_raw(i32::MAX),
        )
        .map_err(|e| e.to_string())?;
        assert!(!integrate_physics(Fixed::ZERO, &mut sat_max, &mut p_max));
        assert_transform(sat_max, i32::MAX, i32::MAX, i32::MAX, 0);
        assert_velocity(&p_max, i32::MAX, i32::MAX, i32::MAX - 65_536);
        Ok(())
    }

    #[test]
    fn physics_integration_anisotropic_friction_aero_drag_and_bounce() -> Result<(), String> {
        let aniso_cfg = PhysicsConfig {
            forward_friction: Fixed::from_raw(32_768),
            lateral_friction: Fixed::from_raw(6_554),
            ..PhysicsConfig::with_mass(PHYSICS_MASS_INFANTRY)
        };
        let mut t0 = transform_at(0, 0, 0, 0);
        let mut p0 = PhysicsState::with_velocity(aniso_cfg, vec2(655_360, 655_360), Fixed::ZERO)
            .map_err(|e| e.to_string())?;
        assert!(integrate_physics(Fixed::ZERO, &mut t0, &mut p0));
        assert_transform(t0, 327_680, 589_820, 0, 0);
        assert_velocity(&p0, 327_680, 589_820, 0);

        let mut t90 = transform_at(0, 0, 0, 16_384);
        let mut p90 = PhysicsState::with_velocity(aniso_cfg, vec2(655_360, 655_360), Fixed::ZERO)
            .map_err(|e| e.to_string())?;
        assert!(integrate_physics(Fixed::ZERO, &mut t90, &mut p90));
        assert_transform(t90, 589_820, 327_680, 0, 16_384);
        assert_velocity(&p90, 589_820, 327_680, 0);

        let keep_fwd_only = PhysicsConfig {
            forward_friction: Fixed::ZERO,
            lateral_friction: Fixed::ONE,
            ..PhysicsConfig::with_mass(PHYSICS_MASS_INFANTRY)
        };
        let keep_lat_only = PhysicsConfig {
            forward_friction: Fixed::ONE,
            lateral_friction: Fixed::ZERO,
            ..PhysicsConfig::with_mass(PHYSICS_MASS_INFANTRY)
        };
        let zero_both = PhysicsConfig {
            forward_friction: Fixed::ZERO,
            lateral_friction: Fixed::ZERO,
            ..PhysicsConfig::with_mass(PHYSICS_MASS_INFANTRY)
        };
        let one_both = PhysicsConfig {
            forward_friction: Fixed::ONE,
            lateral_friction: Fixed::ONE,
            ..PhysicsConfig::with_mass(PHYSICS_MASS_INFANTRY)
        };

        // B1: large diagonal velocity must not saturate dot product.
        let mut tb1_fwd = transform_at(0, 0, 0, 8_192);
        let mut pb1_fwd = PhysicsState::with_velocity(
            keep_fwd_only,
            vec2(25_000 * 65_536, 25_000 * 65_536),
            Fixed::ZERO,
        )
        .map_err(|e| e.to_string())?;
        assert!(integrate_physics(Fixed::ZERO, &mut tb1_fwd, &mut pb1_fwd));
        assert_velocity(&pb1_fwd, 1_638_400_000, 1_638_400_000, 0);

        let mut tb1_lat = transform_at(0, 0, 0, 8_192);
        let mut pb1_lat = PhysicsState::with_velocity(
            keep_lat_only,
            vec2(25_000 * 65_536, 25_000 * 65_536),
            Fixed::ZERO,
        )
        .map_err(|e| e.to_string())?;
        assert!(!integrate_physics(Fixed::ZERO, &mut tb1_lat, &mut pb1_lat));
        assert_velocity(&pb1_lat, 0, 0, 0);

        // B2: moderate diagonal velocity must not amplify or flip sign.
        let mut tb2_fwd = transform_at(0, 0, 0, 8_192);
        let mut pb2_fwd = PhysicsState::with_velocity(
            keep_fwd_only,
            vec2(500 * 65_536, 500 * 65_536),
            Fixed::ZERO,
        )
        .map_err(|e| e.to_string())?;
        assert!(integrate_physics(Fixed::ZERO, &mut tb2_fwd, &mut pb2_fwd));
        assert_velocity(&pb2_fwd, 32_768_000, 32_768_000, 0);

        let mut tb2_lat = transform_at(0, 0, 0, 8_192);
        let mut pb2_lat = PhysicsState::with_velocity(
            keep_lat_only,
            vec2(500 * 65_536, 500 * 65_536),
            Fixed::ZERO,
        )
        .map_err(|e| e.to_string())?;
        assert!(!integrate_physics(Fixed::ZERO, &mut tb2_lat, &mut pb2_lat));
        assert_velocity(&pb2_lat, 0, 0, 0);

        // Fixed::MIN diagonal extremes across isotropic and anisotropic cases.
        let min_vel = vec2(Fixed::MIN.to_raw(), Fixed::MIN.to_raw());
        let mut tmin_00 = transform_at(0, 0, 0, 8_192);
        let mut pmin_00 = PhysicsState::with_velocity(zero_both, min_vel, Fixed::ZERO)
            .map_err(|e| e.to_string())?;
        assert!(integrate_physics(Fixed::ZERO, &mut tmin_00, &mut pmin_00));
        assert_velocity(&pmin_00, Fixed::MIN.to_raw(), Fixed::MIN.to_raw(), 0);

        let mut tmin_11 = transform_at(0, 0, 0, 8_192);
        let mut pmin_11 = PhysicsState::with_velocity(one_both, min_vel, Fixed::ZERO)
            .map_err(|e| e.to_string())?;
        assert!(!integrate_physics(Fixed::ZERO, &mut tmin_11, &mut pmin_11));
        assert_velocity(&pmin_11, 0, 0, 0);

        let mut tmin_01 = transform_at(0, 0, 0, 8_192);
        let mut pmin_01 = PhysicsState::with_velocity(keep_fwd_only, min_vel, Fixed::ZERO)
            .map_err(|e| e.to_string())?;
        assert!(integrate_physics(Fixed::ZERO, &mut tmin_01, &mut pmin_01));
        assert_velocity(&pmin_01, Fixed::MIN.to_raw(), Fixed::MIN.to_raw(), 0);

        let mut tmin_10 = transform_at(0, 0, 0, 8_192);
        let mut pmin_10 = PhysicsState::with_velocity(keep_lat_only, min_vel, Fixed::ZERO)
            .map_err(|e| e.to_string())?;
        assert!(!integrate_physics(Fixed::ZERO, &mut tmin_10, &mut pmin_10));
        assert_velocity(&pmin_10, 0, 0, 0);

        let aero_bounce_cfg = PhysicsConfig {
            aero_friction: Fixed::from_raw(13_107),
            allow_bouncing: true,
            ..PhysicsConfig::with_mass(PHYSICS_MASS_INFANTRY)
        };
        let mut ta = transform_at(0, 0, 655_360, 0);
        let mut pa = PhysicsState::with_velocity(aero_bounce_cfg, vec2(655_360, 0), Fixed::ZERO)
            .map_err(|e| e.to_string())?;
        assert!(integrate_physics(Fixed::ZERO, &mut ta, &mut pa));
        assert_transform(ta, 524_290, 0, 589_824, 0);
        assert_velocity(&pa, 524_290, 0, -65_536);
        for _ in 0..3 {
            assert!(integrate_physics(Fixed::ZERO, &mut ta, &mut pa));
        }
        assert!(integrate_physics(Fixed::ZERO, &mut ta, &mut pa));
        assert_transform(ta, 1_762_463, 0, 0, 0);
        assert_velocity(&pa, 214_752, 0, 110_154);
        assert!(integrate_physics(Fixed::ZERO, &mut ta, &mut pa));
        assert_transform(ta, 1_945_004, 0, 44_618, 0);
        assert_velocity(&pa, 182_541, 0, 44_618);
        assert!(integrate_physics(Fixed::ZERO, &mut ta, &mut pa));
        assert!(integrate_physics(Fixed::ZERO, &mut ta, &mut pa));
        assert_transform(ta, 2_207_864, 0, 0, 0);
        assert_velocity(&pa, 116_827, 0, 44_705);
        assert!(integrate_physics(Fixed::ZERO, &mut ta, &mut pa));
        assert_transform(ta, 2_307_168, 0, 0, 0);
        assert_velocity(&pa, 99_304, 0, 0);

        let pure_bounce_cfg = PhysicsConfig {
            aero_friction: Fixed::ZERO,
            allow_bouncing: true,
            ..PhysicsConfig::with_mass(PHYSICS_MASS_INFANTRY)
        };
        let mut tb = transform_at(0, 0, 655_360, 0);
        let mut pb = PhysicsState::with_velocity(pure_bounce_cfg, FixedVec2::ZERO, Fixed::ZERO)
            .map_err(|e| e.to_string())?;
        let bounce_expected = [
            (true, 589_824, -65_536),
            (true, 458_752, -131_072),
            (true, 262_144, -196_608),
            (true, 0, 131_072),
            (true, 65_536, 65_536),
            (false, 65_536, 0),
            (true, 0, 32_768),
            (false, 0, 0),
            (false, 0, 0),
        ];
        for (changed, alt, vz) in bounce_expected {
            assert_eq!(integrate_physics(Fixed::ZERO, &mut tb, &mut pb), changed);
            assert_transform(tb, 0, 0, alt, 0);
            assert_velocity(&pb, 0, 0, vz);
        }

        let mut below = transform_at(0, 0, -50_000, 0);
        let mut below_phys = PhysicsState::with_velocity(
            pure_bounce_cfg,
            FixedVec2::ZERO,
            Fixed::from_raw(-100_000),
        )
        .map_err(|e| e.to_string())?;
        assert!(integrate_physics(Fixed::ZERO, &mut below, &mut below_phys));
        assert_transform(below, 0, 0, 0, 0);
        assert_velocity(&below_phys, 0, 0, 0);

        // Regression B1-R2: isotropic and anisotropic branches agree on exact half-LSB ties.
        for initial_vx in [201_i32, -201_i32] {
            let expected_vx = if initial_vx > 0 { 101 } else { -101 };
            let iso_cfg = PhysicsConfig {
                forward_friction: Fixed::from_raw(32_768),
                lateral_friction: Fixed::from_raw(32_768),
                ..PhysicsConfig::with_mass(PHYSICS_MASS_INFANTRY)
            };
            let aniso_cfg = PhysicsConfig {
                forward_friction: Fixed::from_raw(32_768),
                lateral_friction: Fixed::from_raw(32_769),
                ..PhysicsConfig::with_mass(PHYSICS_MASS_INFANTRY)
            };
            let mut t_iso = transform_at(0, 0, 0, 0);
            let mut p_iso = PhysicsState::with_velocity(iso_cfg, vec2(initial_vx, 0), Fixed::ZERO)
                .map_err(|e| e.to_string())?;
            let _ = integrate_physics(Fixed::ZERO, &mut t_iso, &mut p_iso);
            let mut t_aniso = transform_at(0, 0, 0, 0);
            let mut p_aniso =
                PhysicsState::with_velocity(aniso_cfg, vec2(initial_vx, 0), Fixed::ZERO)
                    .map_err(|e| e.to_string())?;
            let _ = integrate_physics(Fixed::ZERO, &mut t_aniso, &mut p_aniso);
            assert_eq!(p_iso.velocity_xy().x.to_raw(), expected_vx);
            assert_eq!(p_aniso.velocity_xy().x.to_raw(), expected_vx);
        }
        Ok(())
    }

    #[test]
    fn physics_columns_attach_detach_impulses_and_stale_ownership() -> Result<(), String> {
        let mut columns = PhysicsColumns::new();
        assert_eq!(columns.slot_count(), 0);
        assert_eq!(columns.live_count(), 0);
        assert!(columns.is_empty());
        assert_eq!(PhysicsColumns::default(), PhysicsColumns::new());

        let empty_arena = EntityArena::new();
        let inf = PhysicsState::new(PHYSICS_MASS_INFANTRY).map_err(|e| e.to_string())?;
        assert_eq!(
            columns.attach(&empty_arena, EntityId::new(0, 1), inf.clone()),
            Err(PhysicsError::InvalidEntity)
        );
        assert_eq!(
            columns.apply_force(
                &empty_arena,
                EntityId::new(0, 1),
                FixedVec2::ZERO,
                Fixed::ZERO
            ),
            Err(PhysicsError::InvalidEntity)
        );
        assert_eq!(
            columns.apply_shock(
                &empty_arena,
                EntityId::new(0, 1),
                FixedVec2::ZERO,
                Fixed::ZERO
            ),
            Err(PhysicsError::InvalidEntity)
        );

        let mut arena = EntityArena::new();
        let id0 = alloc_ok(&mut arena)?;
        assert_eq!(id0, EntityId::new(0, 1));
        columns
            .attach(&arena, id0, inf.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(columns.slot_count(), 1);
        assert_eq!(columns.live_count(), 1);
        assert!(!columns.is_empty());
        assert_eq!(columns.get(&arena, id0), Some(&inf));
        assert_eq!(
            columns.attach(&arena, id0, inf.clone()),
            Err(PhysicsError::AlreadyAttached)
        );
        columns
            .apply_force(&arena, id0, vec2(100 * 65_536, 0), Fixed::ZERO)
            .map_err(|e| e.to_string())?;
        columns
            .apply_shock(&arena, id0, FixedVec2::ZERO, Fixed::from_int(30))
            .map_err(|e| e.to_string())?;
        assert_velocity(physics_of(&columns, &arena, id0)?, 655_360, 0, 196_608);

        assert!(columns.detach(id0));
        assert_eq!(columns.get(&arena, id0), None);
        assert_eq!(columns.live_count(), 0);
        assert_eq!(columns.slot_count(), 1);
        assert!(columns.is_empty());
        assert!(!columns.detach(id0));
        assert_eq!(
            columns.apply_force(&arena, id0, FixedVec2::ZERO, Fixed::ZERO),
            Err(PhysicsError::InvalidEntity)
        );

        columns
            .attach(&arena, id0, inf.clone())
            .map_err(|e| e.to_string())?;
        let id1 = alloc_ok(&mut arena)?;
        assert_eq!(id1, EntityId::new(1, 1));
        assert_eq!(columns.slot_count(), 1);
        assert_eq!(columns.get(&arena, id1), None);
        let lag = columns.to_snapshot(&arena);
        assert_eq!(lag.slots.len(), 2);
        assert_eq!(live_slot_at(&lag, 0)?.owner_generation, 1);
        assert_eq!(lag.slots.get(1), Some(&None));
        assert_eq!(
            columns.apply_force(&arena, id1, FixedVec2::ZERO, Fixed::ZERO),
            Err(PhysicsError::InvalidEntity)
        );

        let mut desync_columns = columns.clone();
        let desync_arena = EntityArena::new();
        assert_eq!(
            desync_columns.attach(&desync_arena, id0, inf.clone()),
            Err(PhysicsError::InvalidEntity)
        );
        let mut short_arena = EntityArena::new();
        let sid0 = alloc_ok(&mut short_arena)?;
        let sid1 = alloc_ok(&mut short_arena)?;
        let mut long_columns = PhysicsColumns::new();
        long_columns
            .attach(&short_arena, sid1, inf.clone())
            .map_err(|e| e.to_string())?;
        let smaller_arena = EntityArena::from_snapshot(&EntityArenaSnapshot {
            format_version: ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION,
            slots: vec![EntitySlotSnapshot {
                generation: 1,
                alive: true,
            }],
            free_list: Vec::new(),
        })
        .map_err(|e| e.to_string())?;
        assert_eq!(
            long_columns.attach(&smaller_arena, sid0, inf.clone()),
            Err(PhysicsError::Desynchronized)
        );
        assert_eq!(
            long_columns.apply_force(&smaller_arena, sid0, FixedVec2::ZERO, Fixed::ZERO),
            Err(PhysicsError::Desynchronized)
        );
        assert_eq!(
            long_columns.apply_shock(&smaller_arena, sid0, FixedVec2::ZERO, Fixed::ZERO),
            Err(PhysicsError::Desynchronized)
        );

        assert!(arena.free(id0));
        assert_eq!(columns.get(&arena, id0), None);
        assert_eq!(columns.live_count(), 1);
        assert!(!columns.detach(EntityId::new(0, 2)));
        assert_eq!(
            columns.apply_force(&arena, id0, FixedVec2::ZERO, Fixed::ZERO),
            Err(PhysicsError::InvalidEntity)
        );

        let reused = alloc_ok(&mut arena)?;
        assert_eq!(reused, EntityId::new(0, 2));
        assert_eq!(columns.get(&arena, reused), None);
        assert_eq!(
            columns.apply_force(&arena, reused, FixedVec2::ZERO, Fixed::ZERO),
            Err(PhysicsError::InvalidEntity)
        );
        let vehicle = PhysicsState::new(PHYSICS_MASS_VEHICLE).map_err(|e| e.to_string())?;
        columns
            .attach(&arena, reused, vehicle.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(columns.get(&arena, reused), Some(&vehicle));
        assert_eq!(columns.get(&arena, id0), None);
        assert_eq!(columns.live_count(), 1);
        assert_eq!(
            live_slot_at(&columns.to_snapshot(&arena), 0)?.owner_generation,
            2
        );

        let _ = desync_columns.detach(id0);
        Ok(())
    }

    #[test]
    fn physics_columns_snapshot_canonical_bytes_and_corruption() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let id0 = alloc_ok(&mut arena)?;
        assert_eq!(id0, EntityId::new(0, 1));
        let mut columns = PhysicsColumns::new();
        let config = PhysicsConfig {
            mass: PHYSICS_MASS_INFANTRY,
            shock_resistance: Fixed::from_raw(16_384),
            forward_friction: Fixed::from_raw(9_830),
            lateral_friction: Fixed::from_raw(6_554),
            aero_friction: Fixed::from_raw(13_107),
            allow_bouncing: true,
        };
        let state =
            PhysicsState::with_velocity(config, vec2(131_072, -65_536), Fixed::from_raw(196_608))
                .map_err(|e| e.to_string())?;
        columns
            .attach(&arena, id0, state)
            .map_err(|e| e.to_string())?;

        let snap = columns.to_snapshot(&arena);
        let expected_snap = PhysicsColumnsSnapshot {
            format_version: 1,
            slots: vec![Some(PhysicsSlotSnapshot {
                owner_generation: 1,
                mass: 655_360,
                velocity_x: 131_072,
                velocity_y: -65_536,
                velocity_z: 196_608,
                shock_resistance: 16_384,
                forward_friction: 9_830,
                lateral_friction: 6_554,
                aero_friction: 13_107,
                allow_bouncing: true,
            })],
        };
        assert_eq!(snap, expected_snap);
        let json = serde_json::to_string(&snap).map_err(|e| e.to_string())?;
        let parsed: PhysicsColumnsSnapshot =
            serde_json::from_str(&json).map_err(|e| e.to_string())?;
        assert_eq!(parsed, snap);
        assert_eq!(
            PhysicsColumns::from_snapshot(&arena, &snap).map_err(|e| e.to_string())?,
            columns
        );

        let expected_bytes: Vec<u8> = vec![
            1, 0, 0, 0, // slot count
            1, // present
            1, 0, 0, 0, // owner_generation 1
            0, 0, 10, 0, // mass 655_360
            0, 0, 2, 0, // velocity_x 131_072
            0, 0, 255, 255, // velocity_y -65_536
            0, 0, 3, 0, // velocity_z 196_608
            0, 64, 0, 0, // shock_resistance 16_384
            102, 38, 0, 0, // forward_friction 9_830
            154, 25, 0, 0, // lateral_friction 6_554
            51, 51, 0, 0, // aero_friction 13_107
            1, // allow_bouncing true
        ];
        assert_eq!(expected_bytes.len(), 42);
        assert_eq!(canonical_bytes(&columns, &arena), expected_bytes);

        let id1 = alloc_ok(&mut arena)?;
        assert_eq!(id1, EntityId::new(1, 1));
        let mut padded_bytes = expected_bytes.clone();
        padded_bytes[0] = 2;
        padded_bytes.push(0);
        assert_eq!(padded_bytes.len(), 43);
        assert_eq!(canonical_bytes(&columns, &arena), padded_bytes);
        let padded_snap = columns.to_snapshot(&arena);
        assert_eq!(padded_snap.slots.len(), 2);
        assert_eq!(padded_snap.slots.get(1), Some(&None));

        let empty_arena = EntityArena::new();
        assert_eq!(
            canonical_bytes(&PhysicsColumns::new(), &empty_arena),
            vec![0, 0, 0, 0]
        );
        let single_arena = EntityArena::from_snapshot(&EntityArenaSnapshot {
            format_version: ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION,
            slots: vec![EntitySlotSnapshot {
                generation: 1,
                alive: true,
            }],
            free_list: Vec::new(),
        })
        .map_err(|e| e.to_string())?;

        let assert_invalid = |mutated: &PhysicsColumnsSnapshot, label: &str| {
            assert_ne!(mutated, &snap, "{label} mutation had no effect");
            assert_eq!(
                PhysicsColumns::from_snapshot(&single_arena, mutated),
                Err(PhysicsError::InvalidSnapshot),
                "expected InvalidSnapshot for {label}"
            );
        };

        let mut bad_version = snap.clone();
        bad_version.format_version = 2;
        assert_invalid(&bad_version, "format_version");

        let mut extra_slot = snap.clone();
        extra_slot.slots.push(None);
        assert_invalid(&extra_slot, "slot count extra");

        let mut no_slot = snap.clone();
        no_slot.slots.clear();
        assert_invalid(&no_slot, "slot count short");

        let mut zero_gen = snap.clone();
        live_slot_mut(&mut zero_gen, 0)?.owner_generation = 0;
        assert_invalid(&zero_gen, "owner_generation 0");

        let mut future_gen = snap.clone();
        live_slot_mut(&mut future_gen, 0)?.owner_generation = 2;
        assert_invalid(&future_gen, "future owner_generation");

        let mut zero_mass = snap.clone();
        live_slot_mut(&mut zero_mass, 0)?.mass = 0;
        assert_invalid(&zero_mass, "mass 0");

        let mut neg_mass = snap.clone();
        live_slot_mut(&mut neg_mass, 0)?.mass = -1;
        assert_invalid(&neg_mass, "negative mass");

        let mut bad_shock = snap.clone();
        live_slot_mut(&mut bad_shock, 0)?.shock_resistance = 65_537;
        assert_invalid(&bad_shock, "shock_resistance > 1");

        let mut bad_fwd = snap.clone();
        live_slot_mut(&mut bad_fwd, 0)?.forward_friction = -1;
        assert_invalid(&bad_fwd, "forward_friction < 0");

        let mut bad_lat = snap.clone();
        live_slot_mut(&mut bad_lat, 0)?.lateral_friction = 65_537;
        assert_invalid(&bad_lat, "lateral_friction > 1");

        let mut bad_aero = snap.clone();
        live_slot_mut(&mut bad_aero, 0)?.aero_friction = -1;
        assert_invalid(&bad_aero, "aero_friction < 0");

        let over_cap = PhysicsColumnsSnapshot {
            format_version: PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![None; MAX_ENTITY_SLOTS + 1],
        };
        assert_eq!(
            PhysicsColumns::from_snapshot(&single_arena, &over_cap),
            Err(PhysicsError::InvalidSnapshot)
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
        let retired_snap = PhysicsColumnsSnapshot {
            format_version: PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![Some(PhysicsSlotSnapshot {
                owner_generation: u32::MAX,
                mass: 655_360,
                velocity_x: 0,
                velocity_y: 0,
                velocity_z: 0,
                shock_resistance: 0,
                forward_friction: 9_830,
                lateral_friction: 9_830,
                aero_friction: 0,
                allow_bouncing: false,
            })],
        };
        let restored_retired = PhysicsColumns::from_snapshot(&retired_arena, &retired_snap)
            .map_err(|e| e.to_string())?;
        assert_eq!(restored_retired.live_count(), 1);
        assert_eq!(
            restored_retired.get(&retired_arena, EntityId::new(0, u32::MAX)),
            None
        );
        assert_eq!(
            canonical_bytes(&restored_retired, &retired_arena),
            vec![
                1, 0, 0, 0, // slot count
                1, // present
                255, 255, 255, 255, // owner_generation u32::MAX
                0, 0, 10, 0, // mass 655_360
                0, 0, 0, 0, // vx
                0, 0, 0, 0, // vy
                0, 0, 0, 0, // vz
                0, 0, 0, 0, // shock_resistance
                102, 38, 0, 0, // forward_friction
                102, 38, 0, 0, // lateral_friction
                0, 0, 0, 0, // aero_friction
                0, // allow_bouncing false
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
        assert_eq!(
            PhysicsColumns::from_snapshot(&reusable_max_arena, &retired_snap),
            Err(PhysicsError::InvalidSnapshot)
        );

        let mut freed_arena = EntityArena::new();
        let freed_id = alloc_ok(&mut freed_arena)?;
        assert!(freed_arena.free(freed_id));
        let stale_snap = PhysicsColumnsSnapshot {
            format_version: PHYSICS_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![Some(PhysicsSlotSnapshot {
                owner_generation: 1,
                mass: 655_360,
                velocity_x: 0,
                velocity_y: 0,
                velocity_z: 0,
                shock_resistance: 0,
                forward_friction: 9_830,
                lateral_friction: 9_830,
                aero_friction: 0,
                allow_bouncing: false,
            })],
        };
        let restored_stale =
            PhysicsColumns::from_snapshot(&freed_arena, &stale_snap).map_err(|e| e.to_string())?;
        assert_eq!(restored_stale.live_count(), 1);
        assert_eq!(restored_stale.get(&freed_arena, freed_id), None);
        let mut equal_dead_snap = stale_snap.clone();
        live_slot_mut(&mut equal_dead_snap, 0)?.owner_generation = 2;
        assert_eq!(
            PhysicsColumns::from_snapshot(&freed_arena, &equal_dead_snap),
            Err(PhysicsError::InvalidSnapshot)
        );

        let root_unknown = "{\"format_version\":1,\"slots\":[{\"owner_generation\":1,\"mass\":655360,\"velocity_x\":0,\"velocity_y\":0,\"velocity_z\":0,\"shock_resistance\":0,\"forward_friction\":9830,\"lateral_friction\":9830,\"aero_friction\":0,\"allow_bouncing\":false}],\"unknown_root\":true}";
        let parsed_root: PhysicsColumnsSnapshot =
            serde_json::from_str(root_unknown).map_err(|e| e.to_string())?;
        assert_eq!(parsed_root.format_version, 1);
        assert!(PhysicsColumns::from_snapshot(&single_arena, &parsed_root).is_ok());

        let slot_unknown = "{\"format_version\":1,\"slots\":[{\"owner_generation\":1,\"mass\":655360,\"velocity_x\":0,\"velocity_y\":0,\"velocity_z\":0,\"shock_resistance\":0,\"forward_friction\":9830,\"lateral_friction\":9830,\"aero_friction\":0,\"allow_bouncing\":false,\"extra\":1}]}";
        assert!(serde_json::from_str::<PhysicsColumnsSnapshot>(slot_unknown).is_err());
        Ok(())
    }

    #[test]
    fn physics_columns_advance_all_integrates_active_and_preflight_is_atomic() -> Result<(), String>
    {
        {
            let mut arena = EntityArena::new();
            let mut columns = EntityColumns::new();
            let id0 = spawn_entity(&mut arena, &mut columns, transform_at(0, 0, 0, 0))?;
            let id1 = spawn_entity(&mut arena, &mut columns, transform_at(100, 200, 0, 0))?;
            let p2 = vec2(2_555_904, 0);
            let id2 = spawn_entity(
                &mut arena,
                &mut columns,
                EntityTransform::new(p2, Fixed::ZERO, Angle::ZERO),
            )?;
            let id3 = spawn_entity(&mut arena, &mut columns, transform_at(0, 0, 0, 0))?;
            let id4_old = spawn_entity(&mut arena, &mut columns, transform_at(0, 0, 0, 0))?;
            assert_eq!(id3, EntityId::new(3, 1));
            assert_eq!(id4_old, EntityId::new(4, 1));

            let mut partition = PartitionGrid::new();
            partition
                .insert(id0, FixedVec2::ZERO)
                .map_err(|e| e.to_string())?;
            partition
                .insert(id1, vec2(100, 200))
                .map_err(|e| e.to_string())?;
            partition.insert(id2, p2).map_err(|e| e.to_string())?;
            partition
                .insert(id3, FixedVec2::ZERO)
                .map_err(|e| e.to_string())?;

            let mut physics = PhysicsColumns::new();
            let p0 = PhysicsState::with_velocity(
                PhysicsConfig::with_mass(PHYSICS_MASS_INFANTRY),
                vec2(655_360, 0),
                Fixed::from_raw(196_608),
            )
            .map_err(|e| e.to_string())?;
            let p2_state = PhysicsState::new(PHYSICS_MASS_VEHICLE).map_err(|e| e.to_string())?;
            let p3 = PhysicsState::with_velocity(
                PhysicsConfig::with_mass(PHYSICS_MASS_INFANTRY),
                vec2(655_360, 0),
                Fixed::ZERO,
            )
            .map_err(|e| e.to_string())?;
            let p4 = PhysicsState::with_velocity(
                PhysicsConfig::with_mass(PHYSICS_MASS_INFANTRY),
                vec2(655_360, 0),
                Fixed::ZERO,
            )
            .map_err(|e| e.to_string())?;
            physics.attach(&arena, id0, p0).map_err(|e| e.to_string())?;
            physics
                .attach(&arena, id2, p2_state)
                .map_err(|e| e.to_string())?;
            physics
                .apply_force(&arena, id2, vec2(100 * 65_536, 0), Fixed::ZERO)
                .map_err(|e| e.to_string())?;
            physics.attach(&arena, id3, p3).map_err(|e| e.to_string())?;
            physics
                .attach(&arena, id4_old, p4)
                .map_err(|e| e.to_string())?;
            assert!(columns.despawn(&mut arena, id3));
            assert!(partition.remove(id3));
            assert!(columns.despawn(&mut arena, id4_old));
            let id4_reused = spawn_entity(&mut arena, &mut columns, transform_at(50, 0, 0, 0))?;
            assert_eq!(id4_reused, EntityId::new(4, 2));
            assert!(!arena.is_alive(id3));
            assert!(!arena.is_alive(id4_old));
            assert!(arena.is_alive(id4_reused));
            partition
                .insert(id4_reused, vec2(50, 0))
                .map_err(|e| e.to_string())?;

            let before_physics = physics.to_snapshot(&arena);
            let processed = physics
                .advance_all(Fixed::ZERO, &arena, &mut columns, &mut partition)
                .map_err(|e| e.to_string())?;
            assert_eq!(processed, 2);

            assert_transform(transform_of(&columns, &arena, id0)?, 557_060, 0, 131_072, 0);
            assert_velocity(physics_of(&physics, &arena, id0)?, 557_060, 0, 131_072);
            assert_eq!(partition.cell_of(id0), Some(PartitionCell { x: 0, y: 0 }));

            assert_transform(transform_of(&columns, &arena, id1)?, 100, 200, 0, 0);
            assert_eq!(physics.get(&arena, id1), None);

            assert_transform(transform_of(&columns, &arena, id2)?, 2_667_316, 0, 0, 0);
            assert_velocity(physics_of(&physics, &arena, id2)?, 111_412, 0, 0);
            assert_eq!(partition.cell_of(id2), Some(PartitionCell { x: 1, y: 0 }));

            assert_eq!(physics.get(&arena, id3), None);
            assert_transform(transform_of(&columns, &arena, id4_reused)?, 50, 0, 0, 0);
            assert_eq!(physics.get(&arena, id4_reused), None);
            assert_eq!(physics.get(&arena, id4_old), None);
            let after_physics = physics.to_snapshot(&arena);
            assert_eq!(after_physics.slots.get(3), before_physics.slots.get(3));
            assert_eq!(after_physics.slots.get(4), before_physics.slots.get(4));
            let stale_slot4 = live_slot_at(&after_physics, 4)?;
            assert_eq!(stale_slot4.owner_generation, 1);
            assert_eq!(stale_slot4.velocity_x, 655_360);
            assert_eq!(stale_slot4.velocity_y, 0);
            assert_eq!(stale_slot4.velocity_z, 0);
            assert_eq!(after_physics.slots.get(1), Some(&None));
            assert_eq!(physics.live_count(), 4);
        }

        // Positive counter-case on base fixture.
        {
            let (arena, mut columns, mut physics, mut partition) = base_advance_fixture()?;
            let processed = physics
                .advance_all(Fixed::ZERO, &arena, &mut columns, &mut partition)
                .map_err(|e| e.to_string())?;
            assert_eq!(processed, 2);
            assert_transform(
                transform_of(&columns, &arena, EntityId::new(0, 1))?,
                557_060,
                0,
                131_072,
                0,
            );
            assert_transform(
                transform_of(&columns, &arena, EntityId::new(1, 1))?,
                2_667_316,
                0,
                0,
                0,
            );
        }

        // Guard 1: physics slot length mismatch (short, long, empty).
        {
            let (arena, mut columns, mut physics, mut partition) = base_advance_fixture()?;
            physics.slots.truncate(1);
            assert_preflight_rejected(&arena, &mut columns, &mut physics, &mut partition)?;
        }
        {
            let (arena, mut columns, mut physics, mut partition) = base_advance_fixture()?;
            physics.slots.push(None);
            assert_preflight_rejected(&arena, &mut columns, &mut physics, &mut partition)?;
        }
        {
            let (arena, mut columns, _, mut partition) = base_advance_fixture()?;
            let mut physics = PhysicsColumns::new();
            assert_preflight_rejected(&arena, &mut columns, &mut physics, &mut partition)?;
        }

        // Guard 2: components slot length mismatch.
        {
            let (mut arena, mut columns, mut physics, mut partition) = base_advance_fixture()?;
            let new_id = alloc_ok(&mut arena)?;
            assert_eq!(new_id, EntityId::new(2, 1));
            let inf = PhysicsState::new(PHYSICS_MASS_INFANTRY).map_err(|e| e.to_string())?;
            physics
                .attach(&arena, new_id, inf)
                .map_err(|e| e.to_string())?;
            partition
                .insert(new_id, FixedVec2::ZERO)
                .map_err(|e| e.to_string())?;
            assert_preflight_rejected(&arena, &mut columns, &mut physics, &mut partition)?;
        }

        // Guard 3: partition length mismatch (short, extra).
        {
            let (arena, mut columns, mut physics, mut partition) = base_advance_fixture()?;
            assert!(partition.remove(EntityId::new(1, 1)));
            assert_preflight_rejected(&arena, &mut columns, &mut physics, &mut partition)?;
        }
        {
            let (arena, mut columns, mut physics, mut partition) = base_advance_fixture()?;
            partition
                .insert(EntityId::new(10, 1), FixedVec2::ZERO)
                .map_err(|e| e.to_string())?;
            assert_preflight_rejected(&arena, &mut columns, &mut physics, &mut partition)?;
        }

        // Guard 4: partition cell mismatch (wrong id, moved transform).
        {
            let (arena, mut columns, mut physics, mut partition) = base_advance_fixture()?;
            assert!(partition.remove(EntityId::new(1, 1)));
            partition
                .insert(EntityId::new(10, 1), FixedVec2::ZERO)
                .map_err(|e| e.to_string())?;
            assert_eq!(partition.len(), 2);
            assert_preflight_rejected(&arena, &mut columns, &mut physics, &mut partition)?;
        }
        {
            let (arena, mut columns, mut physics, mut partition) = base_advance_fixture()?;
            columns
                .set_transform(
                    &arena,
                    EntityId::new(1, 1),
                    transform_at(6_000_000, 0, 0, 0),
                )
                .map_err(|e| e.to_string())?;
            assert_preflight_rejected(&arena, &mut columns, &mut physics, &mut partition)?;
        }

        // Guard 5: missing transform on reused alive slot.
        {
            let mut arena = EntityArena::new();
            let mut columns = EntityColumns::new();
            let id0 = spawn_entity(&mut arena, &mut columns, transform_at(0, 0, 0, 0))?;
            let id1 = spawn_entity(&mut arena, &mut columns, transform_at(0, 0, 0, 0))?;
            assert!(columns.despawn(&mut arena, id1));
            let reused = alloc_ok(&mut arena)?;
            assert_eq!(reused, EntityId::new(1, 2));
            let mut physics = PhysicsColumns::new();
            let p0 = PhysicsState::with_velocity(
                PhysicsConfig::with_mass(PHYSICS_MASS_INFANTRY),
                vec2(655_360, 0),
                Fixed::from_raw(196_608),
            )
            .map_err(|e| e.to_string())?;
            physics.attach(&arena, id0, p0).map_err(|e| e.to_string())?;
            let mut partition = PartitionGrid::new();
            partition
                .insert(id0, FixedVec2::ZERO)
                .map_err(|e| e.to_string())?;
            partition
                .insert(reused, FixedVec2::ZERO)
                .map_err(|e| e.to_string())?;
            assert_preflight_rejected(&arena, &mut columns, &mut physics, &mut partition)?;
        }
        Ok(())
    }
}
