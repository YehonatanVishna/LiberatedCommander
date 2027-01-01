// SPDX-License-Identifier: GPL-3.0-or-later
//! Phase-9 death cleanup, `DestroyDie`/`FXListDie`, `LifetimeUpdate`, and `OCL_GenericDebris`.

use lc_math::{Angle, CanonicalWriter, Fixed, FixedVec2, LogicRng, cos, sin};
use serde::{Deserialize, Serialize};

use crate::brain::BrainColumns;
use crate::components::{EntityColumns, EntityTransform};
use crate::entity::{EntityArena, EntityId, MAX_ENTITY_SLOTS};
use crate::motion::MotionColumns;
use crate::partition::{PartitionGrid, partition_cell_of};
use crate::pathfinder::Pathfinder;
use crate::physics::{
    PHYSICS_MASS_DEBRIS, PhysicsColumns, PhysicsConfig, PhysicsState, integrate_physics,
};
use crate::turret::TurretColumns;
use crate::weapon::WeaponColumns;

pub const LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION: u32 = 1;
pub const DEBRIS_STORE_SNAPSHOT_FORMAT_VERSION: u32 = 1;
pub const MAX_ACTIVE_DEBRIS: usize = 2_048;
pub const OCL_GENERIC_DEBRIS_COUNT: u32 = 3;
/// `ceil(3000ms * 30 / 1000)` ticks (`GenericDebris` `MinLifetime`).
pub const DEBRIS_MIN_LIFETIME_TICKS: u32 = 90;
/// `ceil(6000ms * 30 / 1000)` ticks (`GenericDebris` `MaxLifetime`).
pub const DEBRIS_MAX_LIFETIME_TICKS: u32 = 180;
/// Minimum debris impulse magnitude (`50.0` Q16.16 -> `2.0 u/tick` at mass `25.0`).
pub const DEBRIS_MIN_FORCE_MAG_RAW: i32 = 3_276_800;
/// Maximum debris impulse magnitude (`125.0` Q16.16 -> `5.0 u/tick` at mass `25.0`).
pub const DEBRIS_MAX_FORCE_MAG_RAW: i32 = 8_192_000;
/// Minimum debris launch pitch (`30 deg` in binary angle units).
pub const DEBRIS_MIN_FORCE_PITCH_RAW: u16 = 5_461;
/// Maximum debris launch pitch (`70 deg` in binary angle units).
pub const DEBRIS_MAX_FORCE_PITCH_RAW: u16 = 12_743;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DeathError {
    Desynchronized,
    InvalidEntity,
    AlreadyAttached,
    EmptyLifecycle,
    InvalidLifecycleState,
    ZeroLifetime,
    CapacityExceeded,
    IdExhausted,
    InvalidSnapshot,
}

impl std::fmt::Display for DeathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let msg = match self {
            Self::Desynchronized => "death lifecycle state is out of sync with world",
            Self::InvalidEntity => "lifecycle entity is not alive",
            Self::AlreadyAttached => "lifecycle already attached to entity",
            Self::EmptyLifecycle => "lifecycle must define death behavior or lifetime",
            Self::InvalidLifecycleState => "invalid lifecycle state invariant",
            Self::ZeroLifetime => "lifetime ticks must be at least 1",
            Self::CapacityExceeded => "active debris capacity exceeded",
            Self::IdExhausted => "debris id sequence exhausted",
            Self::InvalidSnapshot => "invalid death or debris snapshot",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for DeathError {}

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DeathFxKind {
    BulletHit = 0,
    ExplosionMed = 1,
    ExplosionLarge = 2,
}

impl DeathFxKind {
    pub const fn code(self) -> u8 {
        self as u8
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::BulletHit),
            1 => Some(Self::ExplosionMed),
            2 => Some(Self::ExplosionLarge),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::BulletHit => "FX_BulletHit",
            Self::ExplosionMed => "FX_ExplosionMed",
            Self::ExplosionLarge => "FX_ExplosionLarge",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "FX_BulletHit" => Some(Self::BulletHit),
            "FX_ExplosionMed" => Some(Self::ExplosionMed),
            "FX_ExplosionLarge" => Some(Self::ExplosionLarge),
            _ => None,
        }
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DeathOclKind {
    GenericDebris = 0,
}

impl DeathOclKind {
    pub const fn code(self) -> u8 {
        self as u8
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::GenericDebris),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::GenericDebris => "OCL_GenericDebris",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "OCL_GenericDebris" => Some(Self::GenericDebris),
            _ => None,
        }
    }
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DebrisModelKind {
    PropDebris = 0,
}

impl DebrisModelKind {
    pub const fn code(self) -> u8 {
        self as u8
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::PropDebris),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::PropDebris => "prop_debris",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "prop_debris" => Some(Self::PropDebris),
            _ => None,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DeathBehavior {
    pub destroy_on_death: bool,
    pub death_fx: Option<DeathFxKind>,
    pub death_ocl: Option<DeathOclKind>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleState {
    death: Option<DeathBehavior>,
    death_processed: bool,
    lifetime_ticks: Option<u32>,
}

impl LifecycleState {
    pub fn new(
        death: Option<DeathBehavior>,
        lifetime_ticks: Option<u32>,
    ) -> Result<Self, DeathError> {
        Self::from_parts(death, false, lifetime_ticks)
    }

    pub fn from_parts(
        death: Option<DeathBehavior>,
        death_processed: bool,
        lifetime_ticks: Option<u32>,
    ) -> Result<Self, DeathError> {
        if death.is_none() && lifetime_ticks.is_none() {
            return Err(DeathError::EmptyLifecycle);
        }
        if death.is_none() && death_processed {
            return Err(DeathError::InvalidLifecycleState);
        }
        if death.is_some_and(|d| d.destroy_on_death) && death_processed {
            return Err(DeathError::InvalidLifecycleState);
        }
        if lifetime_ticks == Some(0) {
            return Err(DeathError::ZeroLifetime);
        }
        Ok(Self {
            death,
            death_processed,
            lifetime_ticks,
        })
    }

    pub const fn death(&self) -> Option<DeathBehavior> {
        self.death
    }

    pub const fn death_processed(&self) -> bool {
        self.death_processed
    }

    pub const fn lifetime_ticks(&self) -> Option<u32> {
        self.lifetime_ticks
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DebrisId(u64);

impl DebrisId {
    pub const fn new(raw: u64) -> Option<Self> {
        if raw == 0 { None } else { Some(Self(raw)) }
    }

    pub const fn raw(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveDebris {
    id: DebrisId,
    model: DebrisModelKind,
    transform: EntityTransform,
    physics: PhysicsState,
    remaining_ticks: u32,
}

impl ActiveDebris {
    pub const fn id(&self) -> DebrisId {
        self.id
    }

    pub const fn model(&self) -> DebrisModelKind {
        self.model
    }

    pub const fn transform(&self) -> EntityTransform {
        self.transform
    }

    pub const fn physics(&self) -> &PhysicsState {
        &self.physics
    }

    pub const fn remaining_ticks(&self) -> u32 {
        self.remaining_ticks
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeathEvent {
    pub entity_id: EntityId,
    pub owner: u32,
    pub template_index: u16,
    pub position: FixedVec2,
    pub altitude: Fixed,
    pub death_fx: Option<DeathFxKind>,
    pub death_ocl: Option<DeathOclKind>,
    pub tick: u64,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DeathCleanupReport {
    pub deaths_processed: u32,
    pub entities_despawned: u32,
    pub lifetime_expired: u32,
    pub debris_spawned: u32,
    pub debris_expired: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeathBehaviorSnapshot {
    pub destroy_on_death: bool,
    pub death_fx_code: Option<u8>,
    pub death_ocl_code: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LifecycleSlotSnapshot {
    pub owner_generation: u32,
    pub death: Option<DeathBehaviorSnapshot>,
    pub death_processed: bool,
    pub lifetime_ticks: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifecycleColumnsSnapshot {
    pub format_version: u32,
    pub slots: Vec<Option<LifecycleSlotSnapshot>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActiveDebrisSnapshot {
    pub id: u64,
    pub model_code: u8,
    pub position_x: i32,
    pub position_y: i32,
    pub altitude: i32,
    pub yaw: u16,
    pub mass: i32,
    pub velocity_x: i32,
    pub velocity_y: i32,
    pub velocity_z: i32,
    pub shock_resistance: i32,
    pub forward_friction: i32,
    pub lateral_friction: i32,
    pub aero_friction: i32,
    pub allow_bouncing: bool,
    pub remaining_ticks: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebrisStoreSnapshot {
    pub format_version: u32,
    pub next_id: u64,
    pub items: Vec<ActiveDebrisSnapshot>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeathEventSnapshot {
    pub entity_slot: u32,
    pub entity_generation: u32,
    pub owner: u32,
    pub template_index: u16,
    pub position_x: i32,
    pub position_y: i32,
    pub altitude: i32,
    pub death_fx_code: Option<u8>,
    pub death_ocl_code: Option<u8>,
    pub tick: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LifecycleEntry {
    owner: EntityId,
    state: LifecycleState,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LifecycleColumns {
    slots: Vec<Option<LifecycleEntry>>,
}

impl LifecycleColumns {
    pub const fn new() -> Self {
        Self { slots: Vec::new() }
    }

    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    pub fn live_count(&self, arena: &EntityArena) -> usize {
        self.slots
            .iter()
            .filter(|slot| {
                slot.as_ref()
                    .is_some_and(|entry| arena.is_alive(entry.owner))
            })
            .count()
    }

    pub fn attach(
        &mut self,
        arena: &EntityArena,
        id: EntityId,
        state: LifecycleState,
    ) -> Result<(), DeathError> {
        if self.slots.len() > arena.slot_count() {
            return Err(DeathError::Desynchronized);
        }
        if !arena.is_alive(id) {
            return Err(DeathError::InvalidEntity);
        }
        let slot_idx = usize::try_from(id.slot()).map_err(|_| DeathError::InvalidEntity)?;
        if slot_idx >= arena.slot_count() {
            return Err(DeathError::InvalidEntity);
        }
        let already_attached = matches!(
            self.slots.get(slot_idx),
            Some(Some(existing)) if existing.owner == id
        );
        if already_attached {
            return Err(DeathError::AlreadyAttached);
        }
        if self.slots.len() < arena.slot_count() {
            self.slots.resize(arena.slot_count(), None);
        }
        let Some(slot) = self.slots.get_mut(slot_idx) else {
            return Err(DeathError::InvalidEntity);
        };
        *slot = Some(LifecycleEntry { owner: id, state });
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

    pub fn get(&self, arena: &EntityArena, id: EntityId) -> Option<&LifecycleState> {
        if !arena.is_alive(id) {
            return None;
        }
        let slot_idx = usize::try_from(id.slot()).ok()?;
        match self.slots.get(slot_idx) {
            Some(Some(entry)) if entry.owner == id => Some(&entry.state),
            _ => None,
        }
    }

    pub(crate) fn align_to_arena(&mut self, arena: &EntityArena) -> Result<(), DeathError> {
        if self.slots.len() > arena.slot_count() {
            return Err(DeathError::Desynchronized);
        }
        self.slots.resize(arena.slot_count(), None);
        Ok(())
    }

    pub fn to_snapshot(&self, arena: &EntityArena) -> LifecycleColumnsSnapshot {
        let mut slots: Vec<Option<LifecycleSlotSnapshot>> = self
            .slots
            .iter()
            .map(|entry| entry.as_ref().map(lifecycle_entry_to_snapshot))
            .collect();
        let arena_slots = arena.slot_count();
        if slots.len() < arena_slots {
            slots.resize(arena_slots, None);
        }
        LifecycleColumnsSnapshot {
            format_version: LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots,
        }
    }

    pub fn from_snapshot(
        arena: &EntityArena,
        snap: &LifecycleColumnsSnapshot,
    ) -> Result<Self, DeathError> {
        if snap.format_version != LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION {
            return Err(DeathError::InvalidSnapshot);
        }
        if snap.slots.len() > MAX_ENTITY_SLOTS || snap.slots.len() != arena.slot_count() {
            return Err(DeathError::InvalidSnapshot);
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
                return Err(DeathError::InvalidSnapshot);
            };
            if slot_snap.owner_generation == 0 || slot_snap.owner_generation > arena_slot.generation
            {
                return Err(DeathError::InvalidSnapshot);
            }
            let is_reusable_dead = in_free.get(idx).copied().unwrap_or(false);
            if slot_snap.owner_generation == arena_slot.generation
                && !arena_slot.alive
                && is_reusable_dead
            {
                return Err(DeathError::InvalidSnapshot);
            }
            let death = match &slot_snap.death {
                None => None,
                Some(d) => Some(death_behavior_from_snapshot(d)?),
            };
            let state = LifecycleState::from_parts(
                death,
                slot_snap.death_processed,
                slot_snap.lifetime_ticks,
            )
            .map_err(|_| DeathError::InvalidSnapshot)?;
            let slot_u32 = u32::try_from(idx).map_err(|_| DeathError::InvalidSnapshot)?;
            slots.push(Some(LifecycleEntry {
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
            match self.slots.get(idx).and_then(Option::as_ref) {
                None => w.write_bool(false),
                Some(entry) => {
                    w.write_bool(true);
                    w.write_u32(entry.owner.generation());
                    match entry.state.death {
                        None => w.write_bool(false),
                        Some(behavior) => {
                            w.write_bool(true);
                            w.write_bool(behavior.destroy_on_death);
                            write_opt_u8(w, behavior.death_fx.map(DeathFxKind::code));
                            write_opt_u8(w, behavior.death_ocl.map(DeathOclKind::code));
                        }
                    }
                    w.write_bool(entry.state.death_processed);
                    match entry.state.lifetime_ticks {
                        None => w.write_bool(false),
                        Some(ticks) => {
                            w.write_bool(true);
                            w.write_u32(ticks);
                        }
                    }
                }
            }
        }
    }
}

fn write_opt_u8(w: &mut CanonicalWriter, value: Option<u8>) {
    match value {
        None => w.write_bool(false),
        Some(v) => {
            w.write_bool(true);
            w.write_u8(v);
        }
    }
}

fn lifecycle_entry_to_snapshot(entry: &LifecycleEntry) -> LifecycleSlotSnapshot {
    LifecycleSlotSnapshot {
        owner_generation: entry.owner.generation(),
        death: entry.state.death.map(|d| DeathBehaviorSnapshot {
            destroy_on_death: d.destroy_on_death,
            death_fx_code: d.death_fx.map(DeathFxKind::code),
            death_ocl_code: d.death_ocl.map(DeathOclKind::code),
        }),
        death_processed: entry.state.death_processed,
        lifetime_ticks: entry.state.lifetime_ticks,
    }
}

fn death_behavior_from_snapshot(snap: &DeathBehaviorSnapshot) -> Result<DeathBehavior, DeathError> {
    let death_fx = match snap.death_fx_code {
        None => None,
        Some(code) => Some(DeathFxKind::from_code(code).ok_or(DeathError::InvalidSnapshot)?),
    };
    let death_ocl = match snap.death_ocl_code {
        None => None,
        Some(code) => Some(DeathOclKind::from_code(code).ok_or(DeathError::InvalidSnapshot)?),
    };
    Ok(DeathBehavior {
        destroy_on_death: snap.destroy_on_death,
        death_fx,
        death_ocl,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebrisStore {
    next_id: u64,
    items: Vec<ActiveDebris>,
}

impl Default for DebrisStore {
    fn default() -> Self {
        Self::new()
    }
}

impl DebrisStore {
    pub const fn new() -> Self {
        Self {
            next_id: 1,
            items: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub const fn next_id(&self) -> u64 {
        self.next_id
    }

    pub fn items(&self) -> &[ActiveDebris] {
        &self.items
    }

    pub fn spawn(
        &mut self,
        model: DebrisModelKind,
        transform: EntityTransform,
        physics: PhysicsState,
        remaining_ticks: u32,
    ) -> Result<DebrisId, DeathError> {
        if remaining_ticks == 0 {
            return Err(DeathError::ZeroLifetime);
        }
        if self.items.len() >= MAX_ACTIVE_DEBRIS {
            return Err(DeathError::CapacityExceeded);
        }
        let Some(new_next_id) = self.next_id.checked_add(1) else {
            return Err(DeathError::IdExhausted);
        };
        let Some(id) = DebrisId::new(self.next_id) else {
            return Err(DeathError::IdExhausted);
        };
        self.next_id = new_next_id;
        self.items.push(ActiveDebris {
            id,
            model,
            transform,
            physics,
            remaining_ticks,
        });
        Ok(id)
    }

    pub fn spawn_ocl_generic_debris(&mut self, origin: EntityTransform, rng: &mut LogicRng) -> u32 {
        let mut spawned = 0_u32;
        let lifetime_span = DEBRIS_MAX_LIFETIME_TICKS - DEBRIS_MIN_LIFETIME_TICKS + 1;
        let pitch_span = u32::from(DEBRIS_MAX_FORCE_PITCH_RAW - DEBRIS_MIN_FORCE_PITCH_RAW) + 1;
        let mag_span = u32::try_from(DEBRIS_MAX_FORCE_MAG_RAW - DEBRIS_MIN_FORCE_MAG_RAW)
            .unwrap_or(0)
            .saturating_add(1);
        for _ in 0..OCL_GENERIC_DEBRIS_COUNT {
            if self.items.len() >= MAX_ACTIVE_DEBRIS || self.next_id == u64::MAX {
                break;
            }
            let lifetime = DEBRIS_MIN_LIFETIME_TICKS + rng.next_u32_below(lifetime_span);
            let azimuth = Angle::from_raw(u16::try_from(rng.next_u32_below(65_536)).unwrap_or(0));
            let pitch = Angle::from_raw(
                DEBRIS_MIN_FORCE_PITCH_RAW
                    .saturating_add(u16::try_from(rng.next_u32_below(pitch_span)).unwrap_or(0)),
            );
            let mag = Fixed::from_raw(
                DEBRIS_MIN_FORCE_MAG_RAW
                    .saturating_add(i32::try_from(rng.next_u32_below(mag_span)).unwrap_or(0)),
            );
            let horiz = mag * cos(pitch);
            let fx = horiz * cos(azimuth);
            let fy = horiz * sin(azimuth);
            let fz = mag * sin(pitch);
            let mut cfg = PhysicsConfig::with_mass(PHYSICS_MASS_DEBRIS);
            cfg.allow_bouncing = true;
            if let Ok(mut physics) = PhysicsState::from_config(cfg) {
                physics.apply_force(FixedVec2::new(fx, fy), fz);
                if self
                    .spawn(DebrisModelKind::PropDebris, origin, physics, lifetime)
                    .is_ok()
                {
                    spawned = spawned.saturating_add(1);
                }
            }
        }
        spawned
    }

    pub fn advance_physics(&mut self, ground_z: Fixed) -> u32 {
        let mut moved = 0_u32;
        for item in &mut self.items {
            if integrate_physics(ground_z, &mut item.transform, &mut item.physics) {
                moved = moved.saturating_add(1);
            }
        }
        moved
    }

    pub fn tick_lifetimes(&mut self) -> u32 {
        let mut expired = 0_u32;
        self.items.retain_mut(|item| {
            if item.remaining_ticks <= 1 {
                expired = expired.saturating_add(1);
                false
            } else {
                item.remaining_ticks -= 1;
                true
            }
        });
        expired
    }

    pub fn to_snapshot(&self) -> DebrisStoreSnapshot {
        DebrisStoreSnapshot {
            format_version: DEBRIS_STORE_SNAPSHOT_FORMAT_VERSION,
            next_id: self.next_id,
            items: self
                .items
                .iter()
                .map(|item| ActiveDebrisSnapshot {
                    id: item.id.raw(),
                    model_code: item.model.code(),
                    position_x: item.transform.position().x.to_raw(),
                    position_y: item.transform.position().y.to_raw(),
                    altitude: item.transform.altitude().to_raw(),
                    yaw: item.transform.yaw().to_raw(),
                    mass: item.physics.mass().to_raw(),
                    velocity_x: item.physics.velocity_xy().x.to_raw(),
                    velocity_y: item.physics.velocity_xy().y.to_raw(),
                    velocity_z: item.physics.velocity_z().to_raw(),
                    shock_resistance: item.physics.shock_resistance().to_raw(),
                    forward_friction: item.physics.forward_friction().to_raw(),
                    lateral_friction: item.physics.lateral_friction().to_raw(),
                    aero_friction: item.physics.aero_friction().to_raw(),
                    allow_bouncing: item.physics.allow_bouncing(),
                    remaining_ticks: item.remaining_ticks,
                })
                .collect(),
        }
    }

    pub fn from_snapshot(snap: &DebrisStoreSnapshot) -> Result<Self, DeathError> {
        if snap.format_version != DEBRIS_STORE_SNAPSHOT_FORMAT_VERSION
            || snap.next_id < 1
            || snap.items.len() > MAX_ACTIVE_DEBRIS
        {
            return Err(DeathError::InvalidSnapshot);
        }
        let mut items = Vec::with_capacity(snap.items.len());
        let mut prev_id: Option<u64> = None;
        for ds in &snap.items {
            if ds.id < 1 || ds.id >= snap.next_id || prev_id.is_some_and(|prev| ds.id <= prev) {
                return Err(DeathError::InvalidSnapshot);
            }
            prev_id = Some(ds.id);
            let Some(id) = DebrisId::new(ds.id) else {
                return Err(DeathError::InvalidSnapshot);
            };
            let model =
                DebrisModelKind::from_code(ds.model_code).ok_or(DeathError::InvalidSnapshot)?;
            if ds.remaining_ticks == 0 {
                return Err(DeathError::InvalidSnapshot);
            }
            let cfg = PhysicsConfig {
                mass: Fixed::from_raw(ds.mass),
                shock_resistance: Fixed::from_raw(ds.shock_resistance),
                forward_friction: Fixed::from_raw(ds.forward_friction),
                lateral_friction: Fixed::from_raw(ds.lateral_friction),
                aero_friction: Fixed::from_raw(ds.aero_friction),
                allow_bouncing: ds.allow_bouncing,
            };
            let physics = PhysicsState::with_velocity(
                cfg,
                FixedVec2::new(
                    Fixed::from_raw(ds.velocity_x),
                    Fixed::from_raw(ds.velocity_y),
                ),
                Fixed::from_raw(ds.velocity_z),
            )
            .map_err(|_| DeathError::InvalidSnapshot)?;
            let transform = EntityTransform::new(
                FixedVec2::new(
                    Fixed::from_raw(ds.position_x),
                    Fixed::from_raw(ds.position_y),
                ),
                Fixed::from_raw(ds.altitude),
                Angle::from_raw(ds.yaw),
            );
            items.push(ActiveDebris {
                id,
                model,
                transform,
                physics,
                remaining_ticks: ds.remaining_ticks,
            });
        }
        Ok(Self {
            next_id: snap.next_id,
            items,
        })
    }

    pub fn write_canonical(&self, w: &mut CanonicalWriter) {
        w.write_u64(self.next_id);
        w.write_u32(u32::try_from(self.items.len()).unwrap_or(u32::MAX));
        for item in &self.items {
            w.write_u64(item.id.raw());
            w.write_u8(item.model.code());
            w.write_i32(item.transform.position().x.to_raw());
            w.write_i32(item.transform.position().y.to_raw());
            w.write_i32(item.transform.altitude().to_raw());
            w.write_u16(item.transform.yaw().to_raw());
            w.write_i32(item.physics.mass().to_raw());
            w.write_i32(item.physics.velocity_xy().x.to_raw());
            w.write_i32(item.physics.velocity_xy().y.to_raw());
            w.write_i32(item.physics.velocity_z().to_raw());
            w.write_i32(item.physics.shock_resistance().to_raw());
            w.write_i32(item.physics.forward_friction().to_raw());
            w.write_i32(item.physics.lateral_friction().to_raw());
            w.write_i32(item.physics.aero_friction().to_raw());
            w.write_bool(item.physics.allow_bouncing());
            w.write_u32(item.remaining_ticks);
        }
    }
}

pub fn write_death_events_canonical(events: &[DeathEvent], w: &mut CanonicalWriter) {
    w.write_u32(u32::try_from(events.len()).unwrap_or(u32::MAX));
    for ev in events {
        w.write_u32(ev.entity_id.slot());
        w.write_u32(ev.entity_id.generation());
        w.write_u32(ev.owner);
        w.write_u16(ev.template_index);
        w.write_i32(ev.position.x.to_raw());
        w.write_i32(ev.position.y.to_raw());
        w.write_i32(ev.altitude.to_raw());
        write_opt_u8(w, ev.death_fx.map(DeathFxKind::code));
        write_opt_u8(w, ev.death_ocl.map(DeathOclKind::code));
        w.write_u64(ev.tick);
    }
}

pub fn death_events_to_snapshot(events: &[DeathEvent]) -> Vec<DeathEventSnapshot> {
    events
        .iter()
        .map(|ev| DeathEventSnapshot {
            entity_slot: ev.entity_id.slot(),
            entity_generation: ev.entity_id.generation(),
            owner: ev.owner,
            template_index: ev.template_index,
            position_x: ev.position.x.to_raw(),
            position_y: ev.position.y.to_raw(),
            altitude: ev.altitude.to_raw(),
            death_fx_code: ev.death_fx.map(DeathFxKind::code),
            death_ocl_code: ev.death_ocl.map(DeathOclKind::code),
            tick: ev.tick,
        })
        .collect()
}

pub fn death_events_from_snapshot(
    arena: &EntityArena,
    player_count: usize,
    snaps: &[DeathEventSnapshot],
) -> Result<Vec<DeathEvent>, DeathError> {
    if snaps.len() > MAX_ENTITY_SLOTS {
        return Err(DeathError::InvalidSnapshot);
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
    let mut events = Vec::with_capacity(snaps.len());
    let mut prev_id: Option<EntityId> = None;
    for s in snaps {
        let slot_idx = usize::try_from(s.entity_slot).map_err(|_| DeathError::InvalidSnapshot)?;
        let Some(arena_slot) = arena_snap.slots.get(slot_idx) else {
            return Err(DeathError::InvalidSnapshot);
        };
        if s.entity_generation == 0 || s.entity_generation > arena_slot.generation {
            return Err(DeathError::InvalidSnapshot);
        }
        let is_reusable_dead = in_free.get(slot_idx).copied().unwrap_or(false);
        // Rule 32: `EntityArena::free` keeps `generation == u32::MAX` instead of bumping, so a
        // dying entity at `(slot, u32::MAX)` may still match `arena_slot.generation` on a dead
        // free-list slot; for `< u32::MAX`, `free` bumped `g -> g + 1` so equality was never alive.
        if s.entity_generation == arena_slot.generation
            && !arena_slot.alive
            && arena_slot.generation < u32::MAX
            && is_reusable_dead
        {
            return Err(DeathError::InvalidSnapshot);
        }
        let entity_id = EntityId::new(s.entity_slot, s.entity_generation);
        if prev_id.is_some_and(|prev| entity_id <= prev) {
            return Err(DeathError::InvalidSnapshot);
        }
        prev_id = Some(entity_id);
        let owner_idx = usize::try_from(s.owner).map_err(|_| DeathError::InvalidSnapshot)?;
        if owner_idx >= player_count {
            return Err(DeathError::InvalidSnapshot);
        }
        let death_fx = match s.death_fx_code {
            None => None,
            Some(c) => Some(DeathFxKind::from_code(c).ok_or(DeathError::InvalidSnapshot)?),
        };
        let death_ocl = match s.death_ocl_code {
            None => None,
            Some(c) => Some(DeathOclKind::from_code(c).ok_or(DeathError::InvalidSnapshot)?),
        };
        events.push(DeathEvent {
            entity_id,
            owner: s.owner,
            template_index: s.template_index,
            position: FixedVec2::new(Fixed::from_raw(s.position_x), Fixed::from_raw(s.position_y)),
            altitude: Fixed::from_raw(s.altitude),
            death_fx,
            death_ocl,
            tick: s.tick,
        });
    }
    Ok(events)
}

pub struct DeathCleanupTargets<'a> {
    pub entities: &'a mut EntityArena,
    pub components: &'a mut EntityColumns,
    pub motions: &'a mut MotionColumns,
    pub physics: &'a mut PhysicsColumns,
    pub weapons: &'a mut WeaponColumns,
    pub turrets: &'a mut TurretColumns,
    pub brains: &'a mut BrainColumns,
    pub lifecycles: &'a mut LifecycleColumns,
    pub partition: &'a mut PartitionGrid,
    pub pathfinder: &'a mut Pathfinder,
    pub debris: &'a mut DebrisStore,
    pub death_events: &'a mut Vec<DeathEvent>,
    pub rng: &'a mut LogicRng,
}

fn validate_cleanup_preflight(
    targets: &DeathCleanupTargets<'_>,
) -> Result<Vec<EntityId>, DeathError> {
    if targets.components.slot_count() != targets.entities.slot_count()
        || targets.lifecycles.slot_count() != targets.entities.slot_count()
        || targets.partition.len() != targets.entities.live_count()
    {
        return Err(DeathError::Desynchronized);
    }
    let alive_ids: Vec<EntityId> = targets.entities.iter_alive().collect();
    for &id in &alive_ids {
        let Some(transform) = targets.components.transform(targets.entities, id) else {
            return Err(DeathError::Desynchronized);
        };
        if targets.components.owner(targets.entities, id).is_none()
            || targets
                .components
                .template_index(targets.entities, id)
                .is_none()
            || targets.components.health(targets.entities, id).is_none()
        {
            return Err(DeathError::Desynchronized);
        }
        if targets.partition.cell_of(id) != Some(partition_cell_of(transform.position())) {
            return Err(DeathError::Desynchronized);
        }
    }
    Ok(alive_ids)
}

pub fn advance_death_cleanup(
    tick: u64,
    targets: &mut DeathCleanupTargets<'_>,
) -> Result<DeathCleanupReport, DeathError> {
    let alive_ids = validate_cleanup_preflight(targets)?;
    targets.death_events.clear();
    let debris_expired = targets.debris.tick_lifetimes();

    let mut to_despawn: Vec<EntityId> = Vec::new();
    let mut deaths_processed = 0_u32;
    let mut lifetime_expired = 0_u32;
    let mut debris_spawned = 0_u32;

    for &id in &alive_ids {
        let slot_idx = usize::try_from(id.slot()).map_err(|_| DeathError::Desynchronized)?;
        let (death_behavior, death_processed, lifetime_ticks) =
            match targets.lifecycles.slots.get(slot_idx) {
                Some(Some(entry)) if entry.owner == id => (
                    entry.state.death,
                    entry.state.death_processed,
                    entry.state.lifetime_ticks,
                ),
                _ => continue,
            };
        let health = targets
            .components
            .health(targets.entities, id)
            .ok_or(DeathError::Desynchronized)?;
        let transform = *targets
            .components
            .transform(targets.entities, id)
            .ok_or(DeathError::Desynchronized)?;
        let owner = targets
            .components
            .owner(targets.entities, id)
            .ok_or(DeathError::Desynchronized)?;
        let template_index = targets
            .components
            .template_index(targets.entities, id)
            .ok_or(DeathError::Desynchronized)?;

        let mut scheduled_despawn = false;
        let mut next_death_processed = death_processed;
        let mut next_lifetime = lifetime_ticks;

        if health.is_effectively_dead()
            && let Some(behavior) = death_behavior
            && !death_processed
        {
            targets.death_events.push(DeathEvent {
                entity_id: id,
                owner,
                template_index,
                position: transform.position(),
                altitude: transform.altitude(),
                death_fx: behavior.death_fx,
                death_ocl: behavior.death_ocl,
                tick,
            });
            deaths_processed = deaths_processed.saturating_add(1);
            if behavior.death_ocl == Some(DeathOclKind::GenericDebris) {
                let spawned = targets
                    .debris
                    .spawn_ocl_generic_debris(transform, targets.rng);
                debris_spawned = debris_spawned.saturating_add(spawned);
            }
            if behavior.destroy_on_death {
                scheduled_despawn = true;
            } else {
                next_death_processed = true;
            }
        }

        if !scheduled_despawn && let Some(rem) = lifetime_ticks {
            if rem <= 1 {
                scheduled_despawn = true;
                lifetime_expired = lifetime_expired.saturating_add(1);
            } else {
                next_lifetime = Some(rem - 1);
            }
        }

        if scheduled_despawn {
            to_despawn.push(id);
        } else if next_death_processed != death_processed || next_lifetime != lifetime_ticks {
            let Some(Some(entry)) = targets.lifecycles.slots.get_mut(slot_idx) else {
                return Err(DeathError::Desynchronized);
            };
            entry.state.death_processed = next_death_processed;
            entry.state.lifetime_ticks = next_lifetime;
        }
    }

    let mut entities_despawned = 0_u32;
    for id in to_despawn {
        let _ = targets.partition.remove(id);
        let _ = targets.pathfinder.cancel(id);
        let _ = targets.motions.detach(id);
        let _ = targets.physics.detach(id);
        let _ = targets.weapons.detach(id);
        let _ = targets.turrets.detach(id);
        let _ = targets.brains.detach(id);
        let _ = targets.lifecycles.detach(id);
        if targets.components.despawn(targets.entities, id) {
            entities_despawned = entities_despawned.saturating_add(1);
        }
    }

    Ok(DeathCleanupReport {
        deaths_processed,
        entities_despawned,
        lifetime_expired,
        debris_spawned,
        debris_expired,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::brain::{BrainConfig, BrainState};
    use crate::combat::{
        ArmorId, DamageInput, DamageType, DamageableState, UnitKindClass, default_armor_table,
        default_damage_rules,
    };
    use crate::entity::{EntityArenaSnapshot, EntitySlotSnapshot};
    use crate::locomotor::LocomotorKind;
    use crate::motion::MotionState;
    use crate::path_grid::{PathCell, PathGrid, PathTerrain};
    use crate::pathfinder::PathRequest;
    use crate::turret::{TurretConfig, TurretState};
    use crate::weapon::{WeaponKind, WeaponSetState};

    fn make_health(hp: i32) -> Result<DamageableState, String> {
        DamageableState::new(
            Fixed::from_int(hp),
            Fixed::from_int(100),
            ArmorId::ArmorDefault,
        )
        .map_err(|e| e.to_string())
    }

    fn spawn_unit(
        arena: &mut EntityArena,
        components: &mut EntityColumns,
        partition: &mut PartitionGrid,
        pos: FixedVec2,
        owner: u32,
        template_index: u16,
    ) -> Result<EntityId, String> {
        let hp = make_health(100)?;
        let id = components
            .spawn(
                arena,
                EntityTransform::new(pos, Fixed::ZERO, Angle::ZERO),
                owner,
                template_index,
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
        let input = DamageInput {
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
                &input,
                &default_armor_table(),
                &default_damage_rules(),
                1,
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn death_enums_codes_and_names_roundtrip() {
        assert_eq!(DeathFxKind::BulletHit.code(), 0);
        assert_eq!(DeathFxKind::ExplosionMed.code(), 1);
        assert_eq!(DeathFxKind::ExplosionLarge.code(), 2);
        assert_eq!(DeathFxKind::BulletHit.name(), "FX_BulletHit");
        assert_eq!(DeathFxKind::ExplosionMed.name(), "FX_ExplosionMed");
        assert_eq!(DeathFxKind::ExplosionLarge.name(), "FX_ExplosionLarge");
        for kind in [
            DeathFxKind::BulletHit,
            DeathFxKind::ExplosionMed,
            DeathFxKind::ExplosionLarge,
        ] {
            assert_eq!(DeathFxKind::from_code(kind.code()), Some(kind));
            assert_eq!(DeathFxKind::from_name(kind.name()), Some(kind));
        }
        assert_eq!(DeathFxKind::from_code(3), None);
        assert_eq!(DeathFxKind::from_name("FX_Unknown"), None);

        assert_eq!(DeathOclKind::GenericDebris.code(), 0);
        assert_eq!(DeathOclKind::GenericDebris.name(), "OCL_GenericDebris");
        assert_eq!(
            DeathOclKind::from_code(0),
            Some(DeathOclKind::GenericDebris)
        );
        assert_eq!(
            DeathOclKind::from_name("OCL_GenericDebris"),
            Some(DeathOclKind::GenericDebris)
        );
        assert_eq!(DeathOclKind::from_code(1), None);
        assert_eq!(DeathOclKind::from_name("OCL_Other"), None);

        assert_eq!(DebrisModelKind::PropDebris.code(), 0);
        assert_eq!(DebrisModelKind::PropDebris.name(), "prop_debris");
        assert_eq!(
            DebrisModelKind::from_code(0),
            Some(DebrisModelKind::PropDebris)
        );
        assert_eq!(
            DebrisModelKind::from_name("prop_debris"),
            Some(DebrisModelKind::PropDebris)
        );
        assert_eq!(DebrisModelKind::from_code(1), None);
        assert_eq!(DebrisModelKind::from_name("prop_other"), None);
    }

    #[test]
    fn lifecycle_state_closed_invariants() -> Result<(), String> {
        assert_eq!(
            LifecycleState::new(None, None),
            Err(DeathError::EmptyLifecycle)
        );
        assert_eq!(
            LifecycleState::from_parts(None, true, Some(5)),
            Err(DeathError::InvalidLifecycleState)
        );
        let destroy_behavior = DeathBehavior {
            destroy_on_death: true,
            death_fx: Some(DeathFxKind::ExplosionMed),
            death_ocl: Some(DeathOclKind::GenericDebris),
        };
        assert_eq!(
            LifecycleState::from_parts(Some(destroy_behavior), true, None),
            Err(DeathError::InvalidLifecycleState)
        );
        assert_eq!(
            LifecycleState::new(Some(destroy_behavior), Some(0)),
            Err(DeathError::ZeroLifetime)
        );
        assert_eq!(
            LifecycleState::new(None, Some(0)),
            Err(DeathError::ZeroLifetime)
        );

        let persist_behavior = DeathBehavior {
            destroy_on_death: false,
            death_fx: Some(DeathFxKind::ExplosionLarge),
            death_ocl: None,
        };
        let processed_persist = LifecycleState::from_parts(Some(persist_behavior), true, Some(12))
            .map_err(|e| e.to_string())?;
        assert_eq!(processed_persist.death(), Some(persist_behavior));
        assert!(processed_persist.death_processed());
        assert_eq!(processed_persist.lifetime_ticks(), Some(12));

        let fresh_destroy =
            LifecycleState::new(Some(destroy_behavior), None).map_err(|e| e.to_string())?;
        assert_eq!(fresh_destroy.death(), Some(destroy_behavior));
        assert!(!fresh_destroy.death_processed());
        assert_eq!(fresh_destroy.lifetime_ticks(), None);
        Ok(())
    }

    #[test]
    fn lifecycle_columns_attach_detach_stale_and_snapshot_validation() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut cols = LifecycleColumns::new();
        let mut w_empty = CanonicalWriter::new();
        cols.write_canonical(&arena, &mut w_empty);
        assert_eq!(w_empty.as_slice(), &[0, 0, 0, 0]);

        let id0 = arena.alloc().map_err(|e| e.to_string())?;
        let mut w_one_absent = CanonicalWriter::new();
        cols.write_canonical(&arena, &mut w_one_absent);
        assert_eq!(w_one_absent.as_slice(), &[1, 0, 0, 0, 0]);

        let id1 = arena.alloc().map_err(|e| e.to_string())?;
        let mut w_two_absent = CanonicalWriter::new();
        cols.write_canonical(&arena, &mut w_two_absent);
        assert_eq!(w_two_absent.as_slice(), &[2, 0, 0, 0, 0, 0]);

        let state = LifecycleState::new(
            Some(DeathBehavior {
                destroy_on_death: true,
                death_fx: Some(DeathFxKind::ExplosionMed),
                death_ocl: Some(DeathOclKind::GenericDebris),
            }),
            Some(7),
        )
        .map_err(|e| e.to_string())?;

        // InvalidEntity fails before resizing slots.
        assert_eq!(
            cols.attach(&arena, EntityId::new(9, 1), state.clone()),
            Err(DeathError::InvalidEntity)
        );
        assert_eq!(cols.slot_count(), 0);

        cols.attach(&arena, id0, state.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(cols.slot_count(), 2);
        assert_eq!(cols.live_count(&arena), 1);
        assert_eq!(cols.get(&arena, id0), Some(&state));
        assert_eq!(
            cols.attach(&arena, id0, state.clone()),
            Err(DeathError::AlreadyAttached)
        );

        let mut w_present = CanonicalWriter::new();
        cols.write_canonical(&arena, &mut w_present);
        let expected_present: [u8; 21] = [
            2, 0, 0, 0, // slot_len 2
            1, // slot 0 present
            1, 0, 0, 0, // owner_generation 1
            1, // death Some
            1, // destroy_on_death true
            1, 1, // fx Some(1)
            1, 0, // ocl Some(0)
            0, // death_processed false
            1, // lifetime Some
            7, 0, 0, 0, // lifetime 7
        ];
        let mut expected_vec = expected_present.to_vec();
        expected_vec.push(0); // slot 1 absent
        assert_eq!(w_present.as_slice(), expected_vec.as_slice());

        // Free id0 without detaching: stale entry preserved inert, live_count drops to 0.
        // `detach` takes no arena and clears only exact owner matches.
        assert!(arena.free(id0));
        let id0_reused = arena.alloc().map_err(|e| e.to_string())?;
        assert_eq!(cols.live_count(&arena), 0);
        assert_eq!(cols.get(&arena, id0), None);
        assert_eq!(cols.get(&arena, id0_reused), None);
        assert!(!cols.detach(id0_reused));
        assert!(cols.detach(id0));
        assert!(!cols.detach(id0));

        // Exact-owner detach on id1.
        cols.attach(&arena, id1, state.clone())
            .map_err(|e| e.to_string())?;
        assert!(cols.detach(id1));
        assert_eq!(cols.get(&arena, id1), None);

        // Snapshot validation: owner_generation bounds and u32::MAX free-list vs retired.
        let mut free_arena_snap = EntityArenaSnapshot {
            format_version: 1,
            slots: vec![EntitySlotSnapshot {
                generation: 2,
                alive: false,
            }],
            free_list: vec![0],
        };
        let free_arena = EntityArena::from_snapshot(&free_arena_snap).map_err(|e| e.to_string())?;
        let base_slot = LifecycleSlotSnapshot {
            owner_generation: 1,
            death: Some(DeathBehaviorSnapshot {
                destroy_on_death: false,
                death_fx_code: Some(2),
                death_ocl_code: None,
            }),
            death_processed: true,
            lifetime_ticks: None,
        };
        // Stale gen 1 on dead gen-2 slot accepted inert.
        let stale_snap = LifecycleColumnsSnapshot {
            format_version: LIFECYCLE_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![Some(base_slot.clone())],
        };
        assert!(LifecycleColumns::from_snapshot(&free_arena, &stale_snap).is_ok());

        // gen 0, > current, and equal-gen reusable free-list rejected.
        for bad_gen in [0_u32, 2_u32, 3_u32] {
            let mut bad = stale_snap.clone();
            if let Some(Some(s)) = bad.slots.get_mut(0) {
                s.owner_generation = bad_gen;
            }
            assert_eq!(
                LifecycleColumns::from_snapshot(&free_arena, &bad),
                Err(DeathError::InvalidSnapshot)
            );
        }

        // u32::MAX in free_list rejected; u32::MAX retired (not in free_list) accepted inert.
        free_arena_snap.slots[0].generation = u32::MAX;
        let max_reusable =
            EntityArena::from_snapshot(&free_arena_snap).map_err(|e| e.to_string())?;
        let mut max_slot_snap = stale_snap.clone();
        if let Some(Some(s)) = max_slot_snap.slots.get_mut(0) {
            s.owner_generation = u32::MAX;
        }
        assert_eq!(
            LifecycleColumns::from_snapshot(&max_reusable, &max_slot_snap),
            Err(DeathError::InvalidSnapshot)
        );
        free_arena_snap.free_list.clear();
        let max_retired =
            EntityArena::from_snapshot(&free_arena_snap).map_err(|e| e.to_string())?;
        assert!(LifecycleColumns::from_snapshot(&max_retired, &max_slot_snap).is_ok());

        // Root accepts unknown field; nested DTOs reject unknown fields.
        let root_json = "{\"format_version\":1,\"slots\":[{\"owner_generation\":1,\"death\":{\"destroy_on_death\":false,\"death_fx_code\":2,\"death_ocl_code\":null},\"death_processed\":false,\"lifetime_ticks\":5}],\"future_field\":99}";
        let parsed_root: LifecycleColumnsSnapshot =
            serde_json::from_str(root_json).map_err(|e| e.to_string())?;
        assert!(LifecycleColumns::from_snapshot(&free_arena, &parsed_root).is_ok());

        let bad_slot_json = "{\"format_version\":1,\"slots\":[{\"owner_generation\":1,\"death\":null,\"death_processed\":false,\"lifetime_ticks\":5,\"extra\":1}]}";
        assert!(serde_json::from_str::<LifecycleColumnsSnapshot>(bad_slot_json).is_err());
        let bad_beh_json = "{\"format_version\":1,\"slots\":[{\"owner_generation\":1,\"death\":{\"destroy_on_death\":true,\"death_fx_code\":null,\"death_ocl_code\":null,\"extra\":1},\"death_processed\":false,\"lifetime_ticks\":null}]}";
        assert!(serde_json::from_str::<LifecycleColumnsSnapshot>(bad_beh_json).is_err());
        Ok(())
    }

    #[test]
    fn debris_store_ocl_rng_non_degeneracy_cap_and_physics_lifetime() -> Result<(), String> {
        let mut store = DebrisStore::new();
        let mut w_empty = CanonicalWriter::new();
        store.write_canonical(&mut w_empty);
        assert_eq!(w_empty.as_slice(), &[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);

        let origin = EntityTransform::new(
            FixedVec2::new(Fixed::from_raw(10_000), Fixed::from_raw(-20_000)),
            Fixed::from_raw(5_000),
            Angle::from_raw(1_234),
        );
        let mut rng = LogicRng::from_seed(42);
        let mut replica = LogicRng::from_seed(42);

        let spawned = store.spawn_ocl_generic_debris(origin, &mut rng);
        assert_eq!(spawned, OCL_GENERIC_DEBRIS_COUNT);
        assert_eq!(store.len(), 3);
        assert_eq!(store.next_id(), 4);

        let mut w_three = CanonicalWriter::new();
        store.write_canonical(&mut w_three);
        assert_eq!(w_three.as_slice().len(), 12 + 3 * 60);

        const EXPECTED_SEED_42_PIECES: [(u32, i32, i32, i32); 3] = [
            (97, -122_792, 116_821, 262_990),
            (180, 19_115, -153_414, 254_983),
            (159, -88_061, -50_850, 158_390),
        ];
        for (item, expected) in store.items().iter().zip(EXPECTED_SEED_42_PIECES) {
            assert_eq!(
                (
                    item.remaining_ticks(),
                    item.physics().velocity_xy().x.to_raw(),
                    item.physics().velocity_xy().y.to_raw(),
                    item.physics().velocity_z().to_raw(),
                ),
                expected
            );
            assert_eq!(item.physics().mass(), PHYSICS_MASS_DEBRIS);
            assert!(item.physics().allow_bouncing());
            assert_eq!(item.transform(), origin);
        }
        for _ in 0..12 {
            let _ = replica.next_u64();
        }
        assert_eq!(rng.state(), replica.state());

        // Rule 29 non-degeneracy across 10 OCL spawns (30 pieces).
        for _ in 0..9 {
            let _ = store.spawn_ocl_generic_debris(origin, &mut rng);
        }
        let mut distinct_lifetimes = BTreeSet::new();
        let mut distinct_velocities = BTreeSet::new();
        for item in store.items() {
            assert!(
                (DEBRIS_MIN_LIFETIME_TICKS..=DEBRIS_MAX_LIFETIME_TICKS)
                    .contains(&item.remaining_ticks())
            );
            distinct_lifetimes.insert(item.remaining_ticks());
            distinct_velocities.insert((
                item.physics().velocity_xy().x.to_raw(),
                item.physics().velocity_xy().y.to_raw(),
                item.physics().velocity_z().to_raw(),
            ));
        }
        assert!(distinct_lifetimes.len() >= 4);
        assert!(
            distinct_lifetimes
                .iter()
                .any(|&t| t > DEBRIS_MIN_LIFETIME_TICKS)
        );
        assert!(distinct_velocities.len() >= 4);

        // Physics bounce + lifetime expiry test with deterministic velocity.
        let mut bounce_store = DebrisStore::new();
        let mut cfg = PhysicsConfig::with_mass(PHYSICS_MASS_DEBRIS);
        cfg.allow_bouncing = true;
        let phys = PhysicsState::with_velocity(
            cfg,
            FixedVec2::new(Fixed::from_int(2), Fixed::ZERO),
            Fixed::from_int(2),
        )
        .map_err(|e| e.to_string())?;
        let _ = bounce_store
            .spawn(
                DebrisModelKind::PropDebris,
                EntityTransform::new(FixedVec2::ZERO, Fixed::ZERO, Angle::ZERO),
                phys,
                3,
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(bounce_store.advance_physics(Fixed::ZERO), 1);
        let after1 = bounce_store
            .items()
            .first()
            .ok_or_else(|| "missing debris item".to_string())?;
        assert!(after1.transform().altitude() > Fixed::ZERO);
        assert_eq!(bounce_store.tick_lifetimes(), 0);
        assert_eq!(
            bounce_store
                .items()
                .first()
                .map(ActiveDebris::remaining_ticks),
            Some(2)
        );
        assert_eq!(bounce_store.tick_lifetimes(), 0);
        assert_eq!(bounce_store.tick_lifetimes(), 1);
        assert!(bounce_store.is_empty());

        // Cap enforcement and zero stray RNG draws at MAX_ACTIVE_DEBRIS and u64::MAX.
        let mut cap_store = DebrisStore::new();
        let dummy_phys = PhysicsState::from_config(cfg).map_err(|e| e.to_string())?;
        for _ in 0..MAX_ACTIVE_DEBRIS {
            let _ = cap_store
                .spawn(DebrisModelKind::PropDebris, origin, dummy_phys.clone(), 10)
                .map_err(|e| e.to_string())?;
        }
        assert_eq!(
            cap_store.spawn(DebrisModelKind::PropDebris, origin, dummy_phys, 10),
            Err(DeathError::CapacityExceeded)
        );
        let state_before_cap = rng.state();
        assert_eq!(cap_store.spawn_ocl_generic_debris(origin, &mut rng), 0);
        assert_eq!(rng.state(), state_before_cap);

        let max_id_snap = DebrisStoreSnapshot {
            format_version: DEBRIS_STORE_SNAPSHOT_FORMAT_VERSION,
            next_id: u64::MAX,
            items: Vec::new(),
        };
        let mut max_id_store =
            DebrisStore::from_snapshot(&max_id_snap).map_err(|e| e.to_string())?;
        assert_eq!(max_id_store.spawn_ocl_generic_debris(origin, &mut rng), 0);
        assert_eq!(rng.state(), state_before_cap);

        // Snapshot corruption checks.
        let snap = store.to_snapshot();
        let mut bad_ver = snap.clone();
        bad_ver.format_version = 2;
        assert_eq!(
            DebrisStore::from_snapshot(&bad_ver),
            Err(DeathError::InvalidSnapshot)
        );
        let mut zero_next = snap.clone();
        zero_next.next_id = 0;
        assert_eq!(
            DebrisStore::from_snapshot(&zero_next),
            Err(DeathError::InvalidSnapshot)
        );
        let mut bad_model = snap.clone();
        bad_model.items[0].model_code = 1;
        assert_eq!(
            DebrisStore::from_snapshot(&bad_model),
            Err(DeathError::InvalidSnapshot)
        );
        let mut zero_rem = snap;
        zero_rem.items[0].remaining_ticks = 0;
        assert_eq!(
            DebrisStore::from_snapshot(&zero_rem),
            Err(DeathError::InvalidSnapshot)
        );
        Ok(())
    }

    #[test]
    fn death_events_canonical_and_snapshot_validation() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let id0 = arena.alloc().map_err(|e| e.to_string())?;
        let id1 = arena.alloc().map_err(|e| e.to_string())?;
        let id2 = arena.alloc().map_err(|e| e.to_string())?;
        assert!(arena.free(id2));
        assert!(!arena.free(id2));
        let _ = id1;

        let ev = DeathEvent {
            entity_id: id2,
            owner: 1,
            template_index: 0x1234,
            position: FixedVec2::new(Fixed::from_raw(-123_456), Fixed::from_raw(789_012)),
            altitude: Fixed::from_raw(55_555),
            death_fx: Some(DeathFxKind::ExplosionMed),
            death_ocl: Some(DeathOclKind::GenericDebris),
            tick: 999_999,
        };
        let mut w = CanonicalWriter::new();
        write_death_events_canonical(std::slice::from_ref(&ev), &mut w);
        let mut expected = Vec::new();
        expected.extend_from_slice(&1_u32.to_le_bytes());
        expected.extend_from_slice(&2_u32.to_le_bytes()); // slot
        expected.extend_from_slice(&1_u32.to_le_bytes()); // gen
        expected.extend_from_slice(&1_u32.to_le_bytes()); // owner
        expected.extend_from_slice(&0x1234_u16.to_le_bytes()); // template
        expected.extend_from_slice(&(-123_456_i32).to_le_bytes()); // pos_x
        expected.extend_from_slice(&789_012_i32.to_le_bytes()); // pos_y
        expected.extend_from_slice(&55_555_i32.to_le_bytes()); // alt
        expected.extend_from_slice(&[1, 1]); // fx Some(1)
        expected.extend_from_slice(&[1, 0]); // ocl Some(0)
        expected.extend_from_slice(&999_999_u64.to_le_bytes()); // tick
        assert_eq!(w.as_slice(), expected.as_slice());

        let snaps = death_events_to_snapshot(&[
            ev.clone(),
            DeathEvent {
                entity_id: id0,
                ..ev.clone()
            },
        ]);
        // Unsorted rejected.
        assert_eq!(
            death_events_from_snapshot(&arena, 2, &snaps),
            Err(DeathError::InvalidSnapshot)
        );
        // Sorted accepted.
        let valid_snaps = death_events_to_snapshot(&[
            DeathEvent {
                entity_id: id0,
                ..ev.clone()
            },
            ev,
        ]);
        let restored =
            death_events_from_snapshot(&arena, 2, &valid_snaps).map_err(|e| e.to_string())?;
        assert_eq!(restored.len(), 2);

        // Out-of-range owner, bad gen, bad fx/ocl rejected.
        let mut bad_owner = valid_snaps.clone();
        bad_owner[0].owner = 2;
        assert_eq!(
            death_events_from_snapshot(&arena, 2, &bad_owner),
            Err(DeathError::InvalidSnapshot)
        );
        let mut bad_gen = valid_snaps.clone();
        bad_gen[0].entity_generation = 2;
        assert_eq!(
            death_events_from_snapshot(&arena, 2, &bad_gen),
            Err(DeathError::InvalidSnapshot)
        );
        let mut bad_fx = valid_snaps;
        bad_fx[0].death_fx_code = Some(9);
        assert_eq!(
            death_events_from_snapshot(&arena, 2, &bad_fx),
            Err(DeathError::InvalidSnapshot)
        );

        // Dead reusable slot in free_list: equal generation (< u32::MAX) was never alive -> rejected;
        // prior generation -> accepted; u32::MAX in free_list -> accepted (Rule 32 totality).
        let mut free_arena_snap = EntityArenaSnapshot {
            format_version: 1,
            slots: vec![EntitySlotSnapshot {
                generation: 2,
                alive: false,
            }],
            free_list: vec![0],
        };
        let free_arena = EntityArena::from_snapshot(&free_arena_snap).map_err(|e| e.to_string())?;
        let base_event = DeathEventSnapshot {
            entity_slot: 0,
            entity_generation: 2,
            owner: 0,
            template_index: 1,
            position_x: 0,
            position_y: 0,
            altitude: 0,
            death_fx_code: Some(1),
            death_ocl_code: None,
            tick: 10,
        };
        assert_eq!(
            death_events_from_snapshot(&free_arena, 2, std::slice::from_ref(&base_event)),
            Err(DeathError::InvalidSnapshot)
        );
        let mut valid_prior_gen = base_event.clone();
        valid_prior_gen.entity_generation = 1;
        assert!(
            death_events_from_snapshot(&free_arena, 2, std::slice::from_ref(&valid_prior_gen))
                .is_ok()
        );

        free_arena_snap.slots[0].generation = u32::MAX;
        let max_free_arena =
            EntityArena::from_snapshot(&free_arena_snap).map_err(|e| e.to_string())?;
        let mut max_gen_event = base_event;
        max_gen_event.entity_generation = u32::MAX;
        assert!(
            death_events_from_snapshot(&max_free_arena, 2, std::slice::from_ref(&max_gen_event))
                .is_ok()
        );
        Ok(())
    }

    fn capture_cleanup_canonical(
        arena: &EntityArena,
        components: &EntityColumns,
        lifecycles: &LifecycleColumns,
        debris: &DebrisStore,
        death_events: &[DeathEvent],
    ) -> [Vec<u8>; 5] {
        let mut wa = CanonicalWriter::new();
        arena.write_canonical(&mut wa);
        let mut wc = CanonicalWriter::new();
        components.write_canonical(&mut wc);
        let mut wl = CanonicalWriter::new();
        lifecycles.write_canonical(arena, &mut wl);
        let mut wd = CanonicalWriter::new();
        debris.write_canonical(&mut wd);
        let mut we = CanonicalWriter::new();
        write_death_events_canonical(death_events, &mut we);
        [
            wa.as_slice().to_vec(),
            wc.as_slice().to_vec(),
            wl.as_slice().to_vec(),
            wd.as_slice().to_vec(),
            we.as_slice().to_vec(),
        ]
    }

    #[test]
    fn advance_death_cleanup_preflight_atomicity_and_modes() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let mut motions = MotionColumns::new();
        let mut physics = PhysicsColumns::new();
        let mut weapons = WeaponColumns::new();
        let mut turrets = TurretColumns::new();
        let mut brains = BrainColumns::new();
        let mut lifecycles = LifecycleColumns::new();
        let mut partition = PartitionGrid::new();
        let mut pathfinder = Pathfinder::new();
        let mut debris = DebrisStore::new();
        let mut death_events = vec![DeathEvent {
            entity_id: EntityId::new(0, 1),
            owner: 0,
            template_index: 1,
            position: FixedVec2::ZERO,
            altitude: Fixed::ZERO,
            death_fx: None,
            death_ocl: None,
            tick: 0,
        }];
        let mut rng = LogicRng::from_seed(77);

        // Spawn e_destroy first and attach its lifecycle while arena has 1 slot, then spawn more
        // entities so lifecycles is non-empty yet desynchronized (slot_count 1 != 4).
        let e_destroy = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            FixedVec2::ZERO,
            0,
            1,
        )?;
        lifecycles
            .attach(
                &arena,
                e_destroy,
                LifecycleState::new(
                    Some(DeathBehavior {
                        destroy_on_death: true,
                        death_fx: Some(DeathFxKind::ExplosionMed),
                        death_ocl: None,
                    }),
                    None,
                )
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        let e_persist = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            FixedVec2::new(Fixed::from_int(10), Fixed::ZERO),
            0,
            2,
        )?;
        let e_lifetime = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            FixedVec2::new(Fixed::from_int(20), Fixed::ZERO),
            1,
            3,
        )?;
        let e_nolifecycle = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            FixedVec2::new(Fixed::from_int(30), Fixed::ZERO),
            1,
            4,
        )?;

        let preflight_debris_phys =
            PhysicsState::new(PHYSICS_MASS_DEBRIS).map_err(|e| e.to_string())?;
        let _ = debris
            .spawn(
                DebrisModelKind::PropDebris,
                EntityTransform::new(FixedVec2::ZERO, Fixed::ZERO, Angle::ZERO),
                preflight_debris_phys,
                5,
            )
            .map_err(|e| e.to_string())?;
        kill_unit(&arena, &mut components, e_destroy)?;

        assert_eq!(lifecycles.live_count(&arena), 1);
        assert_eq!(debris.len(), 1);
        assert_eq!(death_events.len(), 1);

        // Preflight failure when lifecycles.slot_count() != entities.slot_count() mutates zero state.
        let entities_before = arena.clone();
        let components_before = components.clone();
        let lifecycles_before = lifecycles.clone();
        let debris_before = debris.clone();
        let events_before = death_events.clone();
        let rng_before = rng.clone();
        let canonical_before =
            capture_cleanup_canonical(&arena, &components, &lifecycles, &debris, &death_events);
        {
            let mut targets = DeathCleanupTargets {
                entities: &mut arena,
                components: &mut components,
                motions: &mut motions,
                physics: &mut physics,
                weapons: &mut weapons,
                turrets: &mut turrets,
                brains: &mut brains,
                lifecycles: &mut lifecycles,
                partition: &mut partition,
                pathfinder: &mut pathfinder,
                debris: &mut debris,
                death_events: &mut death_events,
                rng: &mut rng,
            };
            assert_eq!(
                advance_death_cleanup(5, &mut targets),
                Err(DeathError::Desynchronized)
            );
        }
        assert_eq!(arena, entities_before);
        assert_eq!(components, components_before);
        assert_eq!(lifecycles, lifecycles_before);
        assert_eq!(debris, debris_before);
        assert_eq!(death_events, events_before);
        assert_eq!(rng, rng_before);
        assert_eq!(
            capture_cleanup_canonical(&arena, &components, &lifecycles, &debris, &death_events),
            canonical_before
        );

        // Attach remaining lifecycles + auxiliary columns + pathfinder request on e_destroy.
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
        lifecycles
            .attach(
                &arena,
                e_lifetime,
                LifecycleState::new(None, Some(2)).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        motions
            .attach(
                &arena,
                e_destroy,
                MotionState::new(LocomotorKind::Tank, Vec::new()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        physics
            .attach(
                &arena,
                e_destroy,
                PhysicsState::new(PHYSICS_MASS_DEBRIS).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        weapons
            .attach(
                &arena,
                e_destroy,
                WeaponSetState::primary(WeaponKind::WepCoalitionRifle),
            )
            .map_err(|e| e.to_string())?;
        turrets
            .attach(
                &arena,
                e_destroy,
                TurretState::new(TurretConfig::default()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        brains
            .attach(
                &arena,
                e_destroy,
                BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        let grid = PathGrid::new(4, 4, vec![PathTerrain::Clear; 16]).map_err(|e| e.to_string())?;
        pathfinder
            .enqueue(
                &grid,
                PathRequest {
                    unit_id: e_destroy,
                    start: PathCell { x: 0, y: 0 },
                    goal: PathCell { x: 3, y: 3 },
                },
            )
            .map_err(|e| e.to_string())?;

        kill_unit(&arena, &mut components, e_persist)?;
        kill_unit(&arena, &mut components, e_nolifecycle)?;

        let rng_zero_ocl = rng.state();
        let r1 = {
            let mut targets = DeathCleanupTargets {
                entities: &mut arena,
                components: &mut components,
                motions: &mut motions,
                physics: &mut physics,
                weapons: &mut weapons,
                turrets: &mut turrets,
                brains: &mut brains,
                lifecycles: &mut lifecycles,
                partition: &mut partition,
                pathfinder: &mut pathfinder,
                debris: &mut debris,
                death_events: &mut death_events,
                rng: &mut rng,
            };
            advance_death_cleanup(10, &mut targets).map_err(|e| e.to_string())?
        };
        assert_eq!(rng.state(), rng_zero_ocl);
        assert_eq!(
            r1,
            DeathCleanupReport {
                deaths_processed: 2,
                entities_despawned: 1,
                lifetime_expired: 0,
                debris_spawned: 0,
                debris_expired: 0,
            }
        );
        assert!(!arena.is_alive(e_destroy));
        assert!(arena.is_alive(e_persist));
        assert!(arena.is_alive(e_lifetime));
        assert!(arena.is_alive(e_nolifecycle));
        assert_eq!(partition.cell_of(e_destroy), None);
        assert!(pathfinder.pending_request(e_destroy).is_none());
        assert_eq!(motions.live_count(), 0);
        assert_eq!(physics.live_count(), 0);
        assert_eq!(weapons.live_count(), 0);
        assert_eq!(turrets.live_count(), 0);
        assert_eq!(brains.live_count(), 0);
        assert_eq!(lifecycles.live_count(&arena), 2);
        assert_eq!(
            lifecycles
                .get(&arena, e_persist)
                .map(LifecycleState::death_processed),
            Some(true)
        );
        assert_eq!(
            lifecycles
                .get(&arena, e_lifetime)
                .and_then(LifecycleState::lifetime_ticks),
            Some(1)
        );
        assert_eq!(death_events.len(), 2);

        // Next tick: e_persist does NOT re-emit DeathEvent; e_lifetime expires and despawns.
        let r2 = {
            let mut targets = DeathCleanupTargets {
                entities: &mut arena,
                components: &mut components,
                motions: &mut motions,
                physics: &mut physics,
                weapons: &mut weapons,
                turrets: &mut turrets,
                brains: &mut brains,
                lifecycles: &mut lifecycles,
                partition: &mut partition,
                pathfinder: &mut pathfinder,
                debris: &mut debris,
                death_events: &mut death_events,
                rng: &mut rng,
            };
            advance_death_cleanup(11, &mut targets).map_err(|e| e.to_string())?
        };
        assert_eq!(rng.state(), rng_zero_ocl);
        assert_eq!(
            r2,
            DeathCleanupReport {
                deaths_processed: 0,
                entities_despawned: 1,
                lifetime_expired: 1,
                debris_spawned: 0,
                debris_expired: 0,
            }
        );
        assert!(death_events.is_empty());
        assert!(!arena.is_alive(e_lifetime));
        assert!(arena.is_alive(e_nolifecycle));

        // Reuse freed slots 2 then 0 (LIFO) for multi-entity ascending despawn later, leaving
        // free_list empty so e_stale starts at generation = 1 on a fresh slot.
        let e_high = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            FixedVec2::new(Fixed::from_int(40), Fixed::ZERO),
            0,
            5,
        )?;
        let e_low = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            FixedVec2::new(Fixed::from_int(50), Fixed::ZERO),
            0,
            6,
        )?;
        assert!(e_low < e_high);

        // Stale lifecycle skipping: despawn e_stale without detaching its lifecycle, reuse its
        // slot at generation = 2, kill e_reused, and verify advance_death_cleanup ignores it.
        let e_stale = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            FixedVec2::new(Fixed::from_int(60), Fixed::ZERO),
            1,
            7,
        )?;
        lifecycles
            .attach(
                &arena,
                e_stale,
                LifecycleState::new(
                    Some(DeathBehavior {
                        destroy_on_death: true,
                        death_fx: Some(DeathFxKind::BulletHit),
                        death_ocl: None,
                    }),
                    Some(1),
                )
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        assert!(components.despawn(&mut arena, e_stale));
        assert!(partition.remove(e_stale));

        let e_reused = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            FixedVec2::new(Fixed::from_int(70), Fixed::ZERO),
            1,
            8,
        )?;
        assert_eq!(e_reused.slot(), e_stale.slot());
        assert_eq!(e_reused.generation(), 2);
        kill_unit(&arena, &mut components, e_reused)?;

        let r3 = {
            let mut targets = DeathCleanupTargets {
                entities: &mut arena,
                components: &mut components,
                motions: &mut motions,
                physics: &mut physics,
                weapons: &mut weapons,
                turrets: &mut turrets,
                brains: &mut brains,
                lifecycles: &mut lifecycles,
                partition: &mut partition,
                pathfinder: &mut pathfinder,
                debris: &mut debris,
                death_events: &mut death_events,
                rng: &mut rng,
            };
            advance_death_cleanup(12, &mut targets).map_err(|e| e.to_string())?
        };
        assert_eq!(r3, DeathCleanupReport::default());
        assert!(arena.is_alive(e_reused));
        let reused_health = components.health(&arena, e_reused);
        assert!(reused_health.is_some_and(DamageableState::is_effectively_dead));
        assert!(partition.cell_of(e_reused).is_some());
        assert!(death_events.is_empty());
        assert_eq!(lifecycles.get(&arena, e_reused), None);
        assert_eq!(lifecycles.live_count(&arena), 1);

        // Multi-entity ascending despawn order: kill e_high and e_low in a single tick.
        let destroy_behavior = Some(DeathBehavior {
            destroy_on_death: true,
            death_fx: Some(DeathFxKind::ExplosionMed),
            death_ocl: None,
        });
        lifecycles
            .attach(
                &arena,
                e_high,
                LifecycleState::new(destroy_behavior, None).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        lifecycles
            .attach(
                &arena,
                e_low,
                LifecycleState::new(destroy_behavior, None).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        kill_unit(&arena, &mut components, e_high)?;
        kill_unit(&arena, &mut components, e_low)?;

        let r4 = {
            let mut targets = DeathCleanupTargets {
                entities: &mut arena,
                components: &mut components,
                motions: &mut motions,
                physics: &mut physics,
                weapons: &mut weapons,
                turrets: &mut turrets,
                brains: &mut brains,
                lifecycles: &mut lifecycles,
                partition: &mut partition,
                pathfinder: &mut pathfinder,
                debris: &mut debris,
                death_events: &mut death_events,
                rng: &mut rng,
            };
            advance_death_cleanup(13, &mut targets).map_err(|e| e.to_string())?
        };
        assert_eq!(
            r4,
            DeathCleanupReport {
                deaths_processed: 2,
                entities_despawned: 2,
                lifetime_expired: 0,
                debris_spawned: 0,
                debris_expired: 0,
            }
        );
        let emitted_ids: Vec<EntityId> = death_events.iter().map(|ev| ev.entity_id).collect();
        assert_eq!(emitted_ids, vec![e_low, e_high]);
        assert!(!arena.is_alive(e_low));
        assert!(!arena.is_alive(e_high));
        assert_eq!(partition.cell_of(e_low), None);
        assert_eq!(partition.cell_of(e_high), None);
        assert_eq!(components.transform(&arena, e_low), None);
        assert_eq!(components.transform(&arena, e_high), None);
        assert_eq!(lifecycles.get(&arena, e_low), None);
        assert_eq!(lifecycles.get(&arena, e_high), None);
        assert!(!lifecycles.detach(e_low));
        assert!(!lifecycles.detach(e_high));
        assert_eq!(lifecycles.live_count(&arena), 1);
        Ok(())
    }
}
