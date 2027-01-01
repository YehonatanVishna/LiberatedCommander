// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic turret tracking, yaw/pitch aiming, hold/recenter state machine, and columns.

use lc_math::{Angle, CanonicalWriter, Fixed, atan2, isqrt_u128};
use serde::{Deserialize, Serialize};

use crate::components::EntityColumns;
use crate::entity::{EntityArena, EntityId, MAX_ENTITY_SLOTS};
use crate::projectile::SimPoint3;

pub const TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION: u32 = 1;
/// 180 deg/s at 30 Hz: `(180 * 65_536 + 5_400) / 10_800 = 1_092` binary angle units/tick.
pub const TURRET_DEFAULT_TURN_RATE_RAW: u16 = 1_092;
/// 90 deg/s at 30 Hz: `(90 * 65_536 + 5_400) / 10_800 = 546` binary angle units/tick.
pub const TURRET_DEFAULT_PITCH_RATE_RAW: u16 = 546;
/// `2 * LOGICFRAMES_PER_SECOND` (`TurretAI.cpp:219`).
pub const TURRET_DEFAULT_RECENTER_TICKS: u32 = 60;
/// `REL_THRESH = 0.035 rad` (~2.005 deg, `TurretAI.cpp:1094`) in binary angle units.
pub const TURRET_ALIGN_TOLERANCE_RAW: u16 = 365;
/// -90 degrees in signed binary angle units.
pub const TURRET_MIN_PITCH_LIMIT_RAW: i16 = -16_384;
/// +90 degrees in signed binary angle units.
pub const TURRET_MAX_PITCH_LIMIT_RAW: i16 = 16_384;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TurretError {
    InvalidConfig,
    InvalidState,
    InvalidEntity,
    AlreadyAttached,
    NotAttached,
    InvalidTarget,
    Desynchronized,
    InvalidSnapshot,
}

impl std::fmt::Display for TurretError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let msg = match self {
            Self::InvalidConfig => "invalid turret config",
            Self::InvalidState => "invalid turret state",
            Self::InvalidEntity => "invalid turret entity",
            Self::AlreadyAttached => "turret already attached to entity",
            Self::NotAttached => "turret not attached to entity",
            Self::InvalidTarget => "invalid turret target",
            Self::Desynchronized => "turret columns desynchronized from arena or components",
            Self::InvalidSnapshot => "invalid turret columns snapshot",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for TurretError {}

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TurretMode {
    Idle = 0,
    Aiming = 1,
    Holding = 2,
    Recentering = 3,
}

impl TurretMode {
    pub const fn code(self) -> u8 {
        self as u8
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Idle),
            1 => Some(Self::Aiming),
            2 => Some(Self::Holding),
            3 => Some(Self::Recentering),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Aiming => "aiming",
            Self::Holding => "holding",
            Self::Recentering => "recentering",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TurretTarget {
    Entity(EntityId),
    Position(SimPoint3),
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TurretConfig {
    pub turn_rate_raw: u16,
    pub pitch_rate_raw: u16,
    pub allows_pitch: bool,
    pub natural_yaw: Angle,
    pub natural_pitch_raw: i16,
    pub min_pitch_raw: i16,
    pub max_pitch_raw: i16,
    pub recenter_delay_ticks: u32,
    pub align_tolerance_raw: u16,
}

impl Default for TurretConfig {
    fn default() -> Self {
        Self {
            turn_rate_raw: TURRET_DEFAULT_TURN_RATE_RAW,
            pitch_rate_raw: TURRET_DEFAULT_PITCH_RATE_RAW,
            allows_pitch: true,
            natural_yaw: Angle::ZERO,
            natural_pitch_raw: 0,
            min_pitch_raw: 0,
            max_pitch_raw: TURRET_MAX_PITCH_LIMIT_RAW,
            recenter_delay_ticks: TURRET_DEFAULT_RECENTER_TICKS,
            align_tolerance_raw: TURRET_ALIGN_TOLERANCE_RAW,
        }
    }
}

impl TurretConfig {
    pub fn validate(&self) -> Result<(), TurretError> {
        if self.turn_rate_raw < 1
            || self.align_tolerance_raw > 16_384
            || self.min_pitch_raw < TURRET_MIN_PITCH_LIMIT_RAW
            || self.max_pitch_raw > TURRET_MAX_PITCH_LIMIT_RAW
            || self.min_pitch_raw > self.max_pitch_raw
            || self.natural_pitch_raw < self.min_pitch_raw
            || self.natural_pitch_raw > self.max_pitch_raw
        {
            return Err(TurretError::InvalidConfig);
        }
        if self.allows_pitch {
            if self.pitch_rate_raw < 1 {
                return Err(TurretError::InvalidConfig);
            }
        } else if self.natural_pitch_raw != 0 {
            return Err(TurretError::InvalidConfig);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurretState {
    config: TurretConfig,
    yaw: Angle,
    pitch_raw: i16,
    mode: TurretMode,
    target: Option<TurretTarget>,
    hold_ticks: u32,
    aligned: bool,
}

impl TurretState {
    pub fn new(config: TurretConfig) -> Result<Self, TurretError> {
        config.validate()?;
        Ok(Self {
            config,
            yaw: config.natural_yaw,
            pitch_raw: config.natural_pitch_raw,
            mode: TurretMode::Idle,
            target: None,
            hold_ticks: 0,
            aligned: false,
        })
    }

    pub fn from_parts(
        config: TurretConfig,
        yaw: Angle,
        pitch_raw: i16,
        mode: TurretMode,
        target: Option<TurretTarget>,
        hold_ticks: u32,
        aligned: bool,
    ) -> Result<Self, TurretError> {
        config.validate()?;
        if config.allows_pitch {
            if pitch_raw < config.min_pitch_raw || pitch_raw > config.max_pitch_raw {
                return Err(TurretError::InvalidState);
            }
        } else if pitch_raw != 0 {
            return Err(TurretError::InvalidState);
        }
        if let Some(TurretTarget::Entity(tid)) = target
            && !valid_entity_id_bounds(tid)
        {
            return Err(TurretError::InvalidTarget);
        }
        let at_natural = yaw == config.natural_yaw && pitch_raw == config.natural_pitch_raw;
        let mode_ok = match mode {
            TurretMode::Idle => target.is_none() && hold_ticks == 0 && !aligned && at_natural,
            TurretMode::Aiming => target.is_some() && hold_ticks == 0,
            TurretMode::Holding => {
                target.is_none()
                    && hold_ticks > 0
                    && hold_ticks <= config.recenter_delay_ticks
                    && !aligned
                    && !at_natural
            }
            TurretMode::Recentering => {
                target.is_none() && hold_ticks == 0 && !aligned && !at_natural
            }
        };
        if !mode_ok {
            return Err(TurretError::InvalidState);
        }
        Ok(Self {
            config,
            yaw,
            pitch_raw,
            mode,
            target,
            hold_ticks,
            aligned,
        })
    }

    pub fn set_target(&mut self, target: TurretTarget) -> Result<(), TurretError> {
        if let TurretTarget::Entity(tid) = target
            && !valid_entity_id_bounds(tid)
        {
            return Err(TurretError::InvalidTarget);
        }
        self.mode = TurretMode::Aiming;
        self.target = Some(target);
        self.hold_ticks = 0;
        self.aligned = false;
        Ok(())
    }

    pub fn clear_target(&mut self) {
        self.target = None;
        self.aligned = false;
        if self.yaw == self.config.natural_yaw && self.pitch_raw == self.config.natural_pitch_raw {
            self.mode = TurretMode::Idle;
            self.hold_ticks = 0;
        } else if self.config.recenter_delay_ticks > 0 {
            self.mode = TurretMode::Holding;
            self.hold_ticks = self.config.recenter_delay_ticks;
        } else {
            self.mode = TurretMode::Recentering;
            self.hold_ticks = 0;
        }
    }

    pub const fn config(&self) -> &TurretConfig {
        &self.config
    }

    pub const fn yaw(&self) -> Angle {
        self.yaw
    }

    pub const fn world_yaw(&self, hull_yaw: Angle) -> Angle {
        hull_yaw.wrapping_add(self.yaw)
    }

    pub const fn pitch_raw(&self) -> i16 {
        self.pitch_raw
    }

    pub const fn mode(&self) -> TurretMode {
        self.mode
    }

    pub const fn target(&self) -> Option<TurretTarget> {
        self.target
    }

    pub const fn hold_ticks(&self) -> u32 {
        self.hold_ticks
    }

    pub const fn is_aligned(&self) -> bool {
        self.aligned
    }
}

fn valid_entity_id_bounds(id: EntityId) -> bool {
    usize::try_from(id.slot()).is_ok_and(|s| s < MAX_ENTITY_SLOTS) && id.generation() >= 1
}

/// Symmetric toward-zero right shift so negative odd deltas never bias toward `-infinity`.
fn shift_i64_sym_to_i32(v: i64, shift: u32) -> i32 {
    let mag = v.unsigned_abs() >> shift;
    let m = i32::try_from(mag).unwrap_or(i32::MAX);
    if v < 0 { -m } else { m }
}

const MAX_I32_U64: u64 = 2_147_483_647;
const MAX_I32_U128: u128 = 2_147_483_647;

pub fn compute_desired_turret_angles(
    origin: SimPoint3,
    hull_yaw: Angle,
    target: SimPoint3,
    current_rel_yaw: Angle,
    config: &TurretConfig,
) -> (Angle, i16) {
    let dx = i64::from(target.xy.x.to_raw()) - i64::from(origin.xy.x.to_raw());
    let dy = i64::from(target.xy.y.to_raw()) - i64::from(origin.xy.y.to_raw());
    let dz = i64::from(target.z.to_raw()) - i64::from(origin.z.to_raw());

    let desired_yaw = if dx == 0 && dy == 0 {
        current_rel_yaw
    } else {
        let max_xy = dx.unsigned_abs().max(dy.unsigned_abs());
        let shift = u32::from(max_xy > MAX_I32_U64);
        let dx_s = shift_i64_sym_to_i32(dx, shift);
        let dy_s = shift_i64_sym_to_i32(dy, shift);
        atan2(Fixed::from_raw(dy_s), Fixed::from_raw(dx_s)).wrapping_sub(hull_yaw)
    };

    let desired_pitch = if !config.allows_pitch {
        0
    } else {
        let dx_abs = i128::from(dx).unsigned_abs();
        let dy_abs = i128::from(dy).unsigned_abs();
        let horiz_sq = dx_abs
            .saturating_mul(dx_abs)
            .saturating_add(dy_abs.saturating_mul(dy_abs));
        let horiz = isqrt_u128(horiz_sq);
        if horiz == 0 && dz == 0 {
            config.natural_pitch_raw
        } else {
            let max_p = u128::from(dz.unsigned_abs()).max(horiz);
            let shift: u32 = if max_p <= MAX_I32_U128 {
                0
            } else if (max_p >> 1) <= MAX_I32_U128 {
                1
            } else {
                2
            };
            let horiz_s = i32::try_from(horiz >> shift).unwrap_or(i32::MAX);
            let dz_s = shift_i64_sym_to_i32(dz, shift);
            let pitch_angle = atan2(Fixed::from_raw(dz_s), Fixed::from_raw(horiz_s));
            Angle::ZERO
                .shortest_delta_to(pitch_angle)
                .clamp(config.min_pitch_raw, config.max_pitch_raw)
        }
    };

    (desired_yaw, desired_pitch)
}

pub fn advance_pitch_toward(current: i16, target: i16, max_step: u16) -> i16 {
    let delta = i32::from(target) - i32::from(current);
    let step = i32::from(max_step);
    let next = if delta >= 0 {
        i32::from(current) + delta.min(step)
    } else {
        i32::from(current) - (-delta).min(step)
    };
    i16::try_from(next).unwrap_or(target)
}

pub fn step_turret(
    origin: SimPoint3,
    hull_yaw: Angle,
    resolved_target: Option<SimPoint3>,
    turret: &mut TurretState,
) -> bool {
    match turret.mode {
        TurretMode::Idle => {
            turret.aligned = false;
            false
        }
        TurretMode::Aiming => {
            let Some(target_pt) = resolved_target else {
                turret.clear_target();
                return false;
            };
            let (desired_yaw, desired_pitch) = compute_desired_turret_angles(
                origin,
                hull_yaw,
                target_pt,
                turret.yaw,
                &turret.config,
            );
            turret.yaw = turret
                .yaw
                .advance_toward(desired_yaw, turret.config.turn_rate_raw);
            if turret.config.allows_pitch {
                turret.pitch_raw = advance_pitch_toward(
                    turret.pitch_raw,
                    desired_pitch,
                    turret.config.pitch_rate_raw,
                );
            }
            let yaw_ok = turret.yaw.shortest_delta_to(desired_yaw).unsigned_abs()
                <= turret.config.align_tolerance_raw;
            let pitch_ok = !turret.config.allows_pitch || turret.pitch_raw == desired_pitch;
            turret.aligned = yaw_ok && pitch_ok;
            turret.aligned
        }
        TurretMode::Holding => {
            turret.aligned = false;
            turret.hold_ticks = turret.hold_ticks.saturating_sub(1);
            if turret.hold_ticks == 0 {
                if turret.yaw == turret.config.natural_yaw
                    && turret.pitch_raw == turret.config.natural_pitch_raw
                {
                    turret.mode = TurretMode::Idle;
                } else {
                    turret.mode = TurretMode::Recentering;
                }
            }
            false
        }
        TurretMode::Recentering => {
            turret.aligned = false;
            let yaw_rate = (turret.config.turn_rate_raw / 2).max(1);
            turret.yaw = turret
                .yaw
                .advance_toward(turret.config.natural_yaw, yaw_rate);
            if turret.config.allows_pitch {
                let pitch_rate = (turret.config.pitch_rate_raw / 2).max(1);
                turret.pitch_raw = advance_pitch_toward(
                    turret.pitch_raw,
                    turret.config.natural_pitch_raw,
                    pitch_rate,
                );
            }
            if turret.yaw == turret.config.natural_yaw
                && turret.pitch_raw == turret.config.natural_pitch_raw
            {
                turret.mode = TurretMode::Idle;
            }
            false
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurretConfigSnapshot {
    pub turn_rate_raw: u16,
    pub pitch_rate_raw: u16,
    pub allows_pitch: bool,
    pub natural_yaw: u16,
    pub natural_pitch_raw: i16,
    pub min_pitch_raw: i16,
    pub max_pitch_raw: i16,
    pub recenter_delay_ticks: u32,
    pub align_tolerance_raw: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum TurretTargetSnapshot {
    Entity { slot: u32, generation: u32 },
    Position { x: i32, y: i32, z: i32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurretSlotSnapshot {
    pub owner_generation: u32,
    pub config: TurretConfigSnapshot,
    pub yaw: u16,
    pub pitch_raw: i16,
    pub mode: u8,
    pub target: Option<TurretTargetSnapshot>,
    pub hold_ticks: u32,
    pub aligned: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurretColumnsSnapshot {
    pub format_version: u32,
    pub slots: Vec<Option<TurretSlotSnapshot>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TurretEntry {
    owner: EntityId,
    state: TurretState,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TurretColumns {
    slots: Vec<Option<TurretEntry>>,
}

impl TurretColumns {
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
        state: TurretState,
    ) -> Result<(), TurretError> {
        if self.slots.len() > arena.slot_count() {
            return Err(TurretError::Desynchronized);
        }
        if !arena.is_alive(id) {
            return Err(TurretError::InvalidEntity);
        }
        let slot_idx = usize::try_from(id.slot()).map_err(|_| TurretError::InvalidEntity)?;
        if slot_idx >= arena.slot_count() {
            return Err(TurretError::InvalidEntity);
        }
        let already_attached = matches!(
            self.slots.get(slot_idx),
            Some(Some(existing)) if existing.owner == id
        );
        if already_attached {
            return Err(TurretError::AlreadyAttached);
        }
        if state.target() == Some(TurretTarget::Entity(id)) {
            return Err(TurretError::InvalidTarget);
        }
        if self.slots.len() < arena.slot_count() {
            self.slots.resize(arena.slot_count(), None);
        }
        let Some(slot) = self.slots.get_mut(slot_idx) else {
            return Err(TurretError::InvalidEntity);
        };
        *slot = Some(TurretEntry { owner: id, state });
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

    pub fn get(&self, arena: &EntityArena, id: EntityId) -> Option<&TurretState> {
        if !arena.is_alive(id) {
            return None;
        }
        let slot_idx = usize::try_from(id.slot()).ok()?;
        match self.slots.get(slot_idx) {
            Some(Some(entry)) if entry.owner == id => Some(&entry.state),
            _ => None,
        }
    }

    pub fn set_target(
        &mut self,
        arena: &EntityArena,
        id: EntityId,
        target: TurretTarget,
    ) -> Result<(), TurretError> {
        if self.slots.len() > arena.slot_count() {
            return Err(TurretError::Desynchronized);
        }
        if !arena.is_alive(id) {
            return Err(TurretError::InvalidEntity);
        }
        if let TurretTarget::Entity(tid) = target
            && (!valid_entity_id_bounds(tid) || tid == id)
        {
            return Err(TurretError::InvalidTarget);
        }
        let slot_idx = usize::try_from(id.slot()).map_err(|_| TurretError::InvalidEntity)?;
        match self.slots.get_mut(slot_idx) {
            Some(Some(entry)) if entry.owner == id => entry.state.set_target(target),
            _ => Err(TurretError::NotAttached),
        }
    }

    pub fn clear_target(&mut self, arena: &EntityArena, id: EntityId) -> Result<(), TurretError> {
        if self.slots.len() > arena.slot_count() {
            return Err(TurretError::Desynchronized);
        }
        if !arena.is_alive(id) {
            return Err(TurretError::InvalidEntity);
        }
        let slot_idx = usize::try_from(id.slot()).map_err(|_| TurretError::InvalidEntity)?;
        match self.slots.get_mut(slot_idx) {
            Some(Some(entry)) if entry.owner == id => {
                entry.state.clear_target();
                Ok(())
            }
            _ => Err(TurretError::NotAttached),
        }
    }

    pub fn advance_all(
        &mut self,
        arena: &EntityArena,
        components: &EntityColumns,
    ) -> Result<u32, TurretError> {
        if self.slots.len() != arena.slot_count() || components.slot_count() != arena.slot_count() {
            return Err(TurretError::Desynchronized);
        }
        for id in arena.iter_alive() {
            if components.transform(arena, id).is_none() || components.health(arena, id).is_none() {
                return Err(TurretError::Desynchronized);
            }
        }

        let mut processed = 0_u32;
        for id in arena.iter_alive() {
            let slot_idx = usize::try_from(id.slot()).map_err(|_| TurretError::Desynchronized)?;
            let is_active = matches!(
                self.slots.get(slot_idx),
                Some(Some(entry)) if entry.owner == id
            );
            if !is_active {
                continue;
            }
            let Some(health) = components.health(arena, id) else {
                return Err(TurretError::Desynchronized);
            };
            if health.is_effectively_dead() {
                continue;
            }
            let Some(transform) = components.transform(arena, id) else {
                return Err(TurretError::Desynchronized);
            };
            let origin = SimPoint3::new(transform.position(), transform.altitude());
            let hull_yaw = transform.yaw();

            let current_target = match self.slots.get(slot_idx) {
                Some(Some(entry)) => entry.state.target(),
                _ => return Err(TurretError::Desynchronized),
            };
            let resolved = match current_target {
                None => None,
                Some(TurretTarget::Position(pt)) => Some(pt),
                Some(TurretTarget::Entity(tid)) => {
                    if tid != id
                        && arena.is_alive(tid)
                        && components
                            .health(arena, tid)
                            .is_some_and(|h| !h.is_effectively_dead())
                    {
                        components
                            .transform(arena, tid)
                            .map(|t| SimPoint3::new(t.position(), t.altitude()))
                    } else {
                        None
                    }
                }
            };

            let Some(Some(entry)) = self.slots.get_mut(slot_idx) else {
                return Err(TurretError::Desynchronized);
            };
            let _ = step_turret(origin, hull_yaw, resolved, &mut entry.state);
            processed = processed.saturating_add(1);
        }
        Ok(processed)
    }

    pub(crate) fn align_to_arena(&mut self, arena: &EntityArena) -> Result<(), TurretError> {
        if self.slots.len() > arena.slot_count() {
            return Err(TurretError::Desynchronized);
        }
        self.slots.resize(arena.slot_count(), None);
        Ok(())
    }

    pub fn to_snapshot(&self, arena: &EntityArena) -> TurretColumnsSnapshot {
        let mut slots: Vec<Option<TurretSlotSnapshot>> = self
            .slots
            .iter()
            .map(|entry| entry.as_ref().map(entry_to_snapshot))
            .collect();
        let arena_slots = arena.slot_count();
        if slots.len() < arena_slots {
            slots.resize(arena_slots, None);
        }
        TurretColumnsSnapshot {
            format_version: TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots,
        }
    }

    pub fn from_snapshot(
        arena: &EntityArena,
        snap: &TurretColumnsSnapshot,
    ) -> Result<Self, TurretError> {
        if snap.format_version != TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION {
            return Err(TurretError::InvalidSnapshot);
        }
        if snap.slots.len() > MAX_ENTITY_SLOTS || snap.slots.len() != arena.slot_count() {
            return Err(TurretError::InvalidSnapshot);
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
                return Err(TurretError::InvalidSnapshot);
            };
            if slot_snap.owner_generation == 0 || slot_snap.owner_generation > arena_slot.generation
            {
                return Err(TurretError::InvalidSnapshot);
            }
            let is_reusable_dead = in_free.get(idx).copied().unwrap_or(false);
            if slot_snap.owner_generation == arena_slot.generation
                && !arena_slot.alive
                && is_reusable_dead
            {
                return Err(TurretError::InvalidSnapshot);
            }
            let mode = TurretMode::from_code(slot_snap.mode).ok_or(TurretError::InvalidSnapshot)?;
            let config = config_from_snapshot(&slot_snap.config);
            let target = target_from_snapshot(slot_snap.target.as_ref())?;
            let slot_u32 = u32::try_from(idx).map_err(|_| TurretError::InvalidSnapshot)?;
            if target
                == Some(TurretTarget::Entity(EntityId::new(
                    slot_u32,
                    slot_snap.owner_generation,
                )))
            {
                return Err(TurretError::InvalidSnapshot);
            }
            let state = TurretState::from_parts(
                config,
                Angle::from_raw(slot_snap.yaw),
                slot_snap.pitch_raw,
                mode,
                target,
                slot_snap.hold_ticks,
                slot_snap.aligned,
            )
            .map_err(|_| TurretError::InvalidSnapshot)?;
            slots.push(Some(TurretEntry {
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
                    let cfg = &entry.state.config;
                    w.write_u16(cfg.turn_rate_raw);
                    w.write_u16(cfg.pitch_rate_raw);
                    w.write_bool(cfg.allows_pitch);
                    w.write_u16(cfg.natural_yaw.to_raw());
                    w.write_u16(u16::from_le_bytes(cfg.natural_pitch_raw.to_le_bytes()));
                    w.write_u16(u16::from_le_bytes(cfg.min_pitch_raw.to_le_bytes()));
                    w.write_u16(u16::from_le_bytes(cfg.max_pitch_raw.to_le_bytes()));
                    w.write_u32(cfg.recenter_delay_ticks);
                    w.write_u16(cfg.align_tolerance_raw);
                    w.write_u16(entry.state.yaw.to_raw());
                    w.write_u16(u16::from_le_bytes(entry.state.pitch_raw.to_le_bytes()));
                    w.write_u8(entry.state.mode.code());
                    w.write_u32(entry.state.hold_ticks);
                    w.write_bool(entry.state.aligned);
                    match entry.state.target {
                        None => w.write_u8(0),
                        Some(TurretTarget::Entity(id)) => {
                            w.write_u8(1);
                            w.write_u32(id.slot());
                            w.write_u32(id.generation());
                        }
                        Some(TurretTarget::Position(pt)) => {
                            w.write_u8(2);
                            w.write_i32(pt.xy.x.to_raw());
                            w.write_i32(pt.xy.y.to_raw());
                            w.write_i32(pt.z.to_raw());
                        }
                    }
                }
            }
        }
    }
}

fn entry_to_snapshot(entry: &TurretEntry) -> TurretSlotSnapshot {
    let cfg = &entry.state.config;
    TurretSlotSnapshot {
        owner_generation: entry.owner.generation(),
        config: TurretConfigSnapshot {
            turn_rate_raw: cfg.turn_rate_raw,
            pitch_rate_raw: cfg.pitch_rate_raw,
            allows_pitch: cfg.allows_pitch,
            natural_yaw: cfg.natural_yaw.to_raw(),
            natural_pitch_raw: cfg.natural_pitch_raw,
            min_pitch_raw: cfg.min_pitch_raw,
            max_pitch_raw: cfg.max_pitch_raw,
            recenter_delay_ticks: cfg.recenter_delay_ticks,
            align_tolerance_raw: cfg.align_tolerance_raw,
        },
        yaw: entry.state.yaw.to_raw(),
        pitch_raw: entry.state.pitch_raw,
        mode: entry.state.mode.code(),
        target: entry.state.target.map(|t| match t {
            TurretTarget::Entity(id) => TurretTargetSnapshot::Entity {
                slot: id.slot(),
                generation: id.generation(),
            },
            TurretTarget::Position(pt) => TurretTargetSnapshot::Position {
                x: pt.xy.x.to_raw(),
                y: pt.xy.y.to_raw(),
                z: pt.z.to_raw(),
            },
        }),
        hold_ticks: entry.state.hold_ticks,
        aligned: entry.state.aligned,
    }
}

fn config_from_snapshot(snap: &TurretConfigSnapshot) -> TurretConfig {
    TurretConfig {
        turn_rate_raw: snap.turn_rate_raw,
        pitch_rate_raw: snap.pitch_rate_raw,
        allows_pitch: snap.allows_pitch,
        natural_yaw: Angle::from_raw(snap.natural_yaw),
        natural_pitch_raw: snap.natural_pitch_raw,
        min_pitch_raw: snap.min_pitch_raw,
        max_pitch_raw: snap.max_pitch_raw,
        recenter_delay_ticks: snap.recenter_delay_ticks,
        align_tolerance_raw: snap.align_tolerance_raw,
    }
}

fn target_from_snapshot(
    snap: Option<&TurretTargetSnapshot>,
) -> Result<Option<TurretTarget>, TurretError> {
    let Some(t) = snap else {
        return Ok(None);
    };
    match t {
        TurretTargetSnapshot::Entity { slot, generation } => {
            let id = EntityId::new(*slot, *generation);
            if !valid_entity_id_bounds(id) {
                return Err(TurretError::InvalidSnapshot);
            }
            Ok(Some(TurretTarget::Entity(id)))
        }
        TurretTargetSnapshot::Position { x, y, z } => {
            Ok(Some(TurretTarget::Position(SimPoint3::new(
                lc_math::FixedVec2::new(Fixed::from_raw(*x), Fixed::from_raw(*y)),
                Fixed::from_raw(*z),
            ))))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::{
        ArmorId, DamageInput, DamageableState, UnitKindClass, default_armor_table,
        default_damage_rules,
    };
    use crate::components::EntityTransform;
    use crate::entity::{EntityArenaSnapshot, EntitySlotSnapshot};
    use lc_math::FixedVec2;

    fn pt(x: i32, y: i32, z: i32) -> SimPoint3 {
        SimPoint3::new(
            FixedVec2::new(Fixed::from_raw(x), Fixed::from_raw(y)),
            Fixed::from_raw(z),
        )
    }

    fn spawn_entity(
        arena: &mut EntityArena,
        components: &mut EntityColumns,
        pos: SimPoint3,
        yaw: u16,
    ) -> Result<EntityId, String> {
        let hp = DamageableState::new(
            Fixed::from_int(100),
            Fixed::from_int(100),
            ArmorId::ArmorDefault,
        )
        .map_err(|e| e.to_string())?;
        components
            .spawn(
                arena,
                EntityTransform::new(pos.xy, pos.z, Angle::from_raw(yaw)),
                0,
                1,
                hp,
            )
            .map_err(|e| e.to_string())
    }

    #[test]
    fn turret_config_defaults_and_validation_errors() -> Result<(), String> {
        let cfg = TurretConfig::default();
        assert_eq!(cfg.turn_rate_raw, 1_092);
        assert_eq!(cfg.pitch_rate_raw, 546);
        assert!(cfg.allows_pitch);
        assert_eq!(cfg.natural_yaw, Angle::ZERO);
        assert_eq!(cfg.natural_pitch_raw, 0);
        assert_eq!(cfg.min_pitch_raw, 0);
        assert_eq!(cfg.max_pitch_raw, 16_384);
        assert_eq!(cfg.recenter_delay_ticks, 60);
        assert_eq!(cfg.align_tolerance_raw, 365);
        cfg.validate().map_err(|e| e.to_string())?;

        let invalid_cases = [
            TurretConfig {
                turn_rate_raw: 0,
                ..cfg
            },
            TurretConfig {
                align_tolerance_raw: 16_385,
                ..cfg
            },
            TurretConfig {
                min_pitch_raw: -16_385,
                ..cfg
            },
            TurretConfig {
                max_pitch_raw: 16_385,
                ..cfg
            },
            TurretConfig {
                min_pitch_raw: 500,
                max_pitch_raw: 400,
                natural_pitch_raw: 450,
                ..cfg
            },
            TurretConfig {
                natural_pitch_raw: -1,
                ..cfg
            },
            TurretConfig {
                max_pitch_raw: 1_000,
                natural_pitch_raw: 1_001,
                ..cfg
            },
            TurretConfig {
                pitch_rate_raw: 0,
                allows_pitch: true,
                ..cfg
            },
            TurretConfig {
                allows_pitch: false,
                pitch_rate_raw: 0,
                min_pitch_raw: -100,
                max_pitch_raw: 100,
                natural_pitch_raw: 10,
                ..cfg
            },
        ];
        for bad in invalid_cases {
            assert_eq!(bad.validate(), Err(TurretError::InvalidConfig));
            assert_eq!(TurretState::new(bad), Err(TurretError::InvalidConfig));
        }

        let no_pitch = TurretConfig {
            allows_pitch: false,
            pitch_rate_raw: 0,
            ..cfg
        };
        assert!(TurretState::new(no_pitch).is_ok());
        Ok(())
    }

    #[test]
    fn compute_desired_turret_angles_and_advance_pitch_fixtures() {
        let cfg = TurretConfig::default();
        assert_eq!(
            compute_desired_turret_angles(
                pt(0, 0, 0),
                Angle::ZERO,
                pt(1_000, 1_000, 0),
                Angle::ZERO,
                &cfg
            ),
            (Angle::from_raw(8_194), 0)
        );
        assert_eq!(
            compute_desired_turret_angles(
                pt(0, 0, 0),
                Angle::from_raw(1_000),
                pt(1_000, 1_000, 0),
                Angle::ZERO,
                &cfg,
            ),
            (Angle::from_raw(7_194), 0)
        );
        assert_eq!(
            compute_desired_turret_angles(
                pt(0, 0, 0),
                Angle::ZERO,
                pt(1_000, 0, 1_000),
                Angle::ZERO,
                &cfg
            ),
            (Angle::ZERO, 8_194)
        );
        assert_eq!(
            compute_desired_turret_angles(
                pt(0, 0, 1_000),
                Angle::ZERO,
                pt(1_000, 0, 0),
                Angle::ZERO,
                &cfg
            ),
            (Angle::ZERO, 0)
        );
        let neg_pitch_cfg = TurretConfig {
            min_pitch_raw: TURRET_MIN_PITCH_LIMIT_RAW,
            ..cfg
        };
        assert_eq!(
            compute_desired_turret_angles(
                pt(0, 0, 1_000),
                Angle::ZERO,
                pt(1_000, 0, 0),
                Angle::ZERO,
                &neg_pitch_cfg,
            ),
            (Angle::ZERO, -8_190)
        );
        assert_eq!(
            compute_desired_turret_angles(
                pt(0, 0, 0),
                Angle::ZERO,
                pt(0, 0, 1_000),
                Angle::from_raw(1_234),
                &cfg,
            ),
            (Angle::from_raw(1_234), 16_384)
        );
        let nat_cfg = TurretConfig {
            natural_pitch_raw: 200,
            ..cfg
        };
        assert_eq!(
            compute_desired_turret_angles(
                pt(0, 0, 0),
                Angle::ZERO,
                pt(0, 0, 0),
                Angle::from_raw(1_234),
                &nat_cfg,
            ),
            (Angle::from_raw(1_234), 200)
        );
        assert_eq!(
            compute_desired_turret_angles(
                pt(i32::MIN, i32::MIN, i32::MIN),
                Angle::ZERO,
                pt(i32::MAX, i32::MAX, i32::MAX),
                Angle::ZERO,
                &cfg,
            ),
            (Angle::from_raw(8_194), 6_418)
        );
        assert_eq!(
            compute_desired_turret_angles(
                pt(i32::MAX, i32::MAX, i32::MAX),
                Angle::ZERO,
                pt(i32::MIN, i32::MIN, i32::MIN),
                Angle::ZERO,
                &neg_pitch_cfg,
            ),
            (Angle::from_raw(40_962), -6_418)
        );
        // Yaw shift = 1 boundary (dx = i32::MAX as i64 + 1).
        assert_eq!(
            compute_desired_turret_angles(
                pt(-1, 0, 0),
                Angle::ZERO,
                pt(i32::MAX, 0, 0),
                Angle::ZERO,
                &cfg,
            ),
            (Angle::ZERO, 0)
        );
        assert_eq!(
            compute_desired_turret_angles(
                pt(-1, -1, 0),
                Angle::ZERO,
                pt(i32::MAX, i32::MAX, 0),
                Angle::ZERO,
                &cfg,
            ),
            (Angle::from_raw(8_194), 0)
        );
        // Upper pitch clamp below TURRET_MAX_PITCH_LIMIT_RAW.
        let clamped_high_cfg = TurretConfig {
            max_pitch_raw: 4_000,
            ..cfg
        };
        assert_eq!(
            compute_desired_turret_angles(
                pt(0, 0, 0),
                Angle::ZERO,
                pt(0, 0, 1_000),
                Angle::from_raw(1_234),
                &clamped_high_cfg,
            ),
            (Angle::from_raw(1_234), 4_000)
        );
        // Pitch shift == 1 branch (horiz = 2_828_427_124 > i32::MAX, horiz >> 1 <= i32::MAX).
        assert_eq!(
            compute_desired_turret_angles(
                pt(0, 0, 0),
                Angle::ZERO,
                pt(2_000_000_000, 2_000_000_000, 2_000_000_000),
                Angle::ZERO,
                &cfg,
            ),
            (Angle::from_raw(8_194), 6_418)
        );
        // Negative odd-delta symmetry under shift == 1 (dx = 2_147_483_648 > i32::MAX).
        let (yaw_p1, _) = compute_desired_turret_angles(
            pt(-1, 0, 0),
            Angle::ZERO,
            pt(i32::MAX, 1, 0),
            Angle::ZERO,
            &cfg,
        );
        let (yaw_n1, _) = compute_desired_turret_angles(
            pt(-1, 0, 0),
            Angle::ZERO,
            pt(i32::MAX, -1, 0),
            Angle::ZERO,
            &cfg,
        );
        assert_eq!((yaw_p1, yaw_n1), (Angle::ZERO, Angle::ZERO));
        let (yaw_p3, _) = compute_desired_turret_angles(
            pt(-1, 0, 0),
            Angle::ZERO,
            pt(i32::MAX, 3, 0),
            Angle::ZERO,
            &cfg,
        );
        let (yaw_n3, _) = compute_desired_turret_angles(
            pt(-1, 0, 0),
            Angle::ZERO,
            pt(i32::MAX, -3, 0),
            Angle::ZERO,
            &cfg,
        );
        assert_eq!(
            Angle::ZERO.shortest_delta_to(yaw_p3),
            -Angle::ZERO.shortest_delta_to(yaw_n3)
        );
        // Pitch sign symmetry under shift == 1 (horiz = 2_147_483_648) and shift == 2 (horiz = 6_074_000_998).
        for dz in [1_i32, 3, 5] {
            let (_, p_pos_s1) = compute_desired_turret_angles(
                pt(-1, 0, 0),
                Angle::ZERO,
                pt(i32::MAX, 0, dz),
                Angle::ZERO,
                &neg_pitch_cfg,
            );
            let (_, p_neg_s1) = compute_desired_turret_angles(
                pt(-1, 0, 0),
                Angle::ZERO,
                pt(i32::MAX, 0, -dz),
                Angle::ZERO,
                &neg_pitch_cfg,
            );
            assert_eq!(p_pos_s1, -p_neg_s1);

            let (_, p_pos_s2) = compute_desired_turret_angles(
                pt(i32::MIN, i32::MIN, 0),
                Angle::ZERO,
                pt(i32::MAX, i32::MAX, dz),
                Angle::ZERO,
                &neg_pitch_cfg,
            );
            let (_, p_neg_s2) = compute_desired_turret_angles(
                pt(i32::MIN, i32::MIN, 0),
                Angle::ZERO,
                pt(i32::MAX, i32::MAX, -dz),
                Angle::ZERO,
                &neg_pitch_cfg,
            );
            assert_eq!(p_pos_s2, -p_neg_s2);
        }
        let no_pitch_cfg = TurretConfig {
            allows_pitch: false,
            pitch_rate_raw: 0,
            ..cfg
        };
        assert_eq!(
            compute_desired_turret_angles(
                pt(0, 0, 0),
                Angle::ZERO,
                pt(1_000, 0, 1_000),
                Angle::ZERO,
                &no_pitch_cfg,
            ),
            (Angle::ZERO, 0)
        );

        assert_eq!(advance_pitch_toward(0, 1_000, 400), 400);
        assert_eq!(advance_pitch_toward(800, 1_000, 400), 1_000);
        assert_eq!(advance_pitch_toward(1_000, -1_000, 750), 250);
        assert_eq!(advance_pitch_toward(-900, -1_000, 750), -1_000);
        assert_eq!(advance_pitch_toward(i16::MIN, i16::MAX, u16::MAX), i16::MAX);
        assert_eq!(advance_pitch_toward(i16::MAX, i16::MIN, u16::MAX), i16::MIN);
        assert_eq!(advance_pitch_toward(123, 500, 0), 123);
    }

    #[test]
    fn step_turret_aiming_hold_recenter_and_zero_delay_cycles() -> Result<(), String> {
        let cfg = TurretConfig {
            turn_rate_raw: 2_500,
            pitch_rate_raw: 2_500,
            recenter_delay_ticks: 2,
            ..TurretConfig::default()
        };
        let mut turret = TurretState::new(cfg).map_err(|e| e.to_string())?;
        assert_eq!(turret.mode(), TurretMode::Idle);
        turret.clear_target();
        assert_eq!(turret.mode(), TurretMode::Idle);

        let target = pt(1_000, 1_000, 1_000);
        turret
            .set_target(TurretTarget::Position(target))
            .map_err(|e| e.to_string())?;
        assert_eq!(turret.mode(), TurretMode::Aiming);

        let expected = [
            (2_500_u16, 2_500_i16, false),
            (5_000, 5_000, false),
            (7_500, 6_420, false),
            (8_194, 6_420, true),
        ];
        for (yaw, pitch, aligned) in expected {
            let got = step_turret(pt(0, 0, 0), Angle::ZERO, Some(target), &mut turret);
            assert_eq!(got, aligned);
            assert_eq!(turret.yaw().to_raw(), yaw);
            assert_eq!(turret.pitch_raw(), pitch);
            assert_eq!(turret.is_aligned(), aligned);
        }

        turret.clear_target();
        assert_eq!(turret.mode(), TurretMode::Holding);
        assert_eq!(turret.hold_ticks(), 2);
        assert!(!turret.is_aligned());

        assert!(!step_turret(pt(0, 0, 0), Angle::ZERO, None, &mut turret));
        assert_eq!(turret.mode(), TurretMode::Holding);
        assert_eq!(turret.hold_ticks(), 1);
        assert!(!step_turret(pt(0, 0, 0), Angle::ZERO, None, &mut turret));
        assert_eq!(turret.mode(), TurretMode::Recentering);
        assert_eq!(turret.hold_ticks(), 0);

        let recenter = [
            (6_944_u16, 5_170_i16, TurretMode::Recentering),
            (5_694, 3_920, TurretMode::Recentering),
            (4_444, 2_670, TurretMode::Recentering),
            (3_194, 1_420, TurretMode::Recentering),
            (1_944, 170, TurretMode::Recentering),
            (694, 0, TurretMode::Recentering),
            (0, 0, TurretMode::Idle),
        ];
        for (yaw, pitch, mode) in recenter {
            assert!(!step_turret(pt(0, 0, 0), Angle::ZERO, None, &mut turret));
            assert_eq!(turret.yaw().to_raw(), yaw);
            assert_eq!(turret.pitch_raw(), pitch);
            assert_eq!(turret.mode(), mode);
        }

        // Zero-delay config enters Recentering directly when off-natural.
        let zero_cfg = TurretConfig {
            recenter_delay_ticks: 0,
            ..cfg
        };
        let mut z = TurretState::new(zero_cfg).map_err(|e| e.to_string())?;
        z.set_target(TurretTarget::Position(target))
            .map_err(|e| e.to_string())?;
        let _ = step_turret(pt(0, 0, 0), Angle::ZERO, Some(target), &mut z);
        z.clear_target();
        assert_eq!(z.mode(), TurretMode::Recentering);
        assert_eq!(z.hold_ticks(), 0);

        // Rate-1 half-rate floor (.max(1)) prevents recentering livelock.
        let rate1_cfg = TurretConfig {
            turn_rate_raw: 1,
            pitch_rate_raw: 1,
            recenter_delay_ticks: 0,
            ..cfg
        };
        let mut r1 = TurretState::from_parts(
            rate1_cfg,
            Angle::from_raw(2),
            2,
            TurretMode::Recentering,
            None,
            0,
            false,
        )
        .map_err(|e| e.to_string())?;
        assert!(!step_turret(pt(0, 0, 0), Angle::ZERO, None, &mut r1));
        assert_eq!(
            (r1.mode(), r1.yaw().to_raw(), r1.pitch_raw()),
            (TurretMode::Recentering, 1, 1)
        );
        assert!(!step_turret(pt(0, 0, 0), Angle::ZERO, None, &mut r1));
        assert_eq!(
            (r1.mode(), r1.yaw().to_raw(), r1.pitch_raw()),
            (TurretMode::Idle, 0, 0)
        );

        // Exact align_tolerance_raw boundary: 366 is not aligned, 365 is aligned.
        let mut tol = TurretState::from_parts(
            TurretConfig {
                turn_rate_raw: 1,
                align_tolerance_raw: TURRET_ALIGN_TOLERANCE_RAW,
                ..cfg
            },
            Angle::from_raw(367),
            0,
            TurretMode::Aiming,
            Some(TurretTarget::Position(pt(1_000, 0, 0))),
            0,
            false,
        )
        .map_err(|e| e.to_string())?;
        assert!(!step_turret(
            pt(0, 0, 0),
            Angle::ZERO,
            Some(pt(1_000, 0, 0)),
            &mut tol,
        ));
        assert_eq!((tol.yaw().to_raw(), tol.is_aligned()), (366, false));
        assert!(step_turret(
            pt(0, 0, 0),
            Angle::ZERO,
            Some(pt(1_000, 0, 0)),
            &mut tol,
        ));
        assert_eq!((tol.yaw().to_raw(), tol.is_aligned()), (365, true));

        // Yaw wrap across 0 / 65535.
        let mut wrap_pos = TurretState::from_parts(
            TurretConfig {
                turn_rate_raw: 1_000,
                pitch_rate_raw: 500,
                allows_pitch: false,
                ..cfg
            },
            Angle::from_raw(65_000),
            0,
            TurretMode::Aiming,
            Some(TurretTarget::Position(pt(1_000, 0, 0))),
            0,
            false,
        )
        .map_err(|e| e.to_string())?;
        assert!(step_turret(
            pt(0, 0, 0),
            Angle::from_raw(500),
            Some(pt(1_000, 0, 0)),
            &mut wrap_pos,
        ));
        assert_eq!(wrap_pos.yaw().to_raw(), 65_036); // wraps from 65_000 toward 65_036 (hull 500)

        let mut wrap_neg = TurretState::from_parts(
            TurretConfig {
                turn_rate_raw: 1_000,
                pitch_rate_raw: 500,
                allows_pitch: false,
                ..cfg
            },
            Angle::from_raw(200),
            0,
            TurretMode::Aiming,
            Some(TurretTarget::Position(pt(1_000, 0, 0))),
            0,
            false,
        )
        .map_err(|e| e.to_string())?;
        assert!(step_turret(
            pt(0, 0, 0),
            Angle::from_raw(500),
            Some(pt(1_000, 0, 0)),
            &mut wrap_neg,
        ));
        assert_eq!(wrap_neg.yaw().to_raw(), 65_036);

        // allows_pitch == false aligns cleanly even with nonzero dz.
        let mut flat_dz = TurretState::from_parts(
            TurretConfig {
                turn_rate_raw: 1_000,
                pitch_rate_raw: 0,
                allows_pitch: false,
                ..cfg
            },
            Angle::ZERO,
            0,
            TurretMode::Aiming,
            Some(TurretTarget::Position(pt(1_000, 0, 5_000))),
            0,
            false,
        )
        .map_err(|e| e.to_string())?;
        assert!(step_turret(
            pt(0, 0, 0),
            Angle::ZERO,
            Some(pt(1_000, 0, 5_000)),
            &mut flat_dz,
        ));
        assert_eq!(
            (
                flat_dz.yaw().to_raw(),
                flat_dz.pitch_raw(),
                flat_dz.is_aligned()
            ),
            (0, 0, true)
        );

        // Negative pitch, nonzero natural_yaw/natural_pitch, and re-target mid-Holding/Recentering.
        let neg_nat_cfg = TurretConfig {
            natural_yaw: Angle::from_raw(500),
            natural_pitch_raw: -100,
            min_pitch_raw: TURRET_MIN_PITCH_LIMIT_RAW,
            max_pitch_raw: TURRET_MAX_PITCH_LIMIT_RAW,
            recenter_delay_ticks: 2,
            turn_rate_raw: 2_000,
            pitch_rate_raw: 2_000,
            ..cfg
        };
        let mut nn = TurretState::new(neg_nat_cfg).map_err(|e| e.to_string())?;
        nn.set_target(TurretTarget::Position(pt(1_000, 0, -1_000)))
            .map_err(|e| e.to_string())?;
        let _ = step_turret(
            pt(0, 0, 0),
            Angle::ZERO,
            Some(pt(1_000, 0, -1_000)),
            &mut nn,
        );
        assert!(nn.pitch_raw() < -100);
        nn.clear_target();
        assert_eq!(nn.mode(), TurretMode::Holding);
        nn.set_target(TurretTarget::Position(target))
            .map_err(|e| e.to_string())?;
        assert_eq!(
            (nn.mode(), nn.hold_ticks(), nn.is_aligned()),
            (TurretMode::Aiming, 0, false)
        );
        nn.clear_target();
        let _ = step_turret(pt(0, 0, 0), Angle::ZERO, None, &mut nn);
        let _ = step_turret(pt(0, 0, 0), Angle::ZERO, None, &mut nn);
        assert_eq!(nn.mode(), TurretMode::Recentering);
        nn.set_target(TurretTarget::Position(target))
            .map_err(|e| e.to_string())?;
        assert_eq!(
            (nn.mode(), nn.hold_ticks(), nn.is_aligned()),
            (TurretMode::Aiming, 0, false)
        );

        // Exhaustive TurretState::from_parts invariant rejections.
        let pos_t = Some(TurretTarget::Position(pt(1, 2, 3)));
        type BadPart = (
            TurretConfig,
            Angle,
            i16,
            TurretMode,
            Option<TurretTarget>,
            u32,
            bool,
            TurretError,
        );
        let bad_parts: [BadPart; 17] = [
            // Pitch bounds & allows_pitch == false.
            (
                cfg,
                Angle::ZERO,
                -1,
                TurretMode::Idle,
                None,
                0,
                false,
                TurretError::InvalidState,
            ),
            (
                cfg,
                Angle::ZERO,
                16_385,
                TurretMode::Idle,
                None,
                0,
                false,
                TurretError::InvalidState,
            ),
            (
                TurretConfig {
                    allows_pitch: false,
                    pitch_rate_raw: 0,
                    ..cfg
                },
                Angle::ZERO,
                1,
                TurretMode::Idle,
                None,
                0,
                false,
                TurretError::InvalidState,
            ),
            // Invalid entity target.
            (
                cfg,
                Angle::ZERO,
                0,
                TurretMode::Aiming,
                Some(TurretTarget::Entity(EntityId::new(0, 0))),
                0,
                false,
                TurretError::InvalidTarget,
            ),
            // Idle invariants.
            (
                cfg,
                Angle::ZERO,
                0,
                TurretMode::Idle,
                pos_t,
                0,
                false,
                TurretError::InvalidState,
            ),
            (
                cfg,
                Angle::ZERO,
                0,
                TurretMode::Idle,
                None,
                1,
                false,
                TurretError::InvalidState,
            ),
            (
                cfg,
                Angle::ZERO,
                0,
                TurretMode::Idle,
                None,
                0,
                true,
                TurretError::InvalidState,
            ),
            (
                cfg,
                Angle::from_raw(1),
                0,
                TurretMode::Idle,
                None,
                0,
                false,
                TurretError::InvalidState,
            ),
            // Aiming invariants.
            (
                cfg,
                Angle::ZERO,
                0,
                TurretMode::Aiming,
                None,
                0,
                false,
                TurretError::InvalidState,
            ),
            (
                cfg,
                Angle::ZERO,
                0,
                TurretMode::Aiming,
                pos_t,
                1,
                false,
                TurretError::InvalidState,
            ),
            // Holding invariants.
            (
                cfg,
                Angle::from_raw(1),
                0,
                TurretMode::Holding,
                pos_t,
                1,
                false,
                TurretError::InvalidState,
            ),
            (
                cfg,
                Angle::from_raw(1),
                0,
                TurretMode::Holding,
                None,
                0,
                false,
                TurretError::InvalidState,
            ),
            (
                cfg,
                Angle::from_raw(1),
                0,
                TurretMode::Holding,
                None,
                3,
                false,
                TurretError::InvalidState,
            ),
            (
                cfg,
                Angle::from_raw(1),
                0,
                TurretMode::Holding,
                None,
                1,
                true,
                TurretError::InvalidState,
            ),
            (
                cfg,
                Angle::ZERO,
                0,
                TurretMode::Holding,
                None,
                1,
                false,
                TurretError::InvalidState,
            ),
            // Recentering invariants.
            (
                cfg,
                Angle::from_raw(1),
                0,
                TurretMode::Recentering,
                pos_t,
                0,
                false,
                TurretError::InvalidState,
            ),
            (
                cfg,
                Angle::ZERO,
                0,
                TurretMode::Recentering,
                None,
                0,
                false,
                TurretError::InvalidState,
            ),
        ];
        for (c, y, p, m, t, h, a, expected_err) in bad_parts {
            assert_eq!(
                TurretState::from_parts(c, y, p, m, t, h, a),
                Err(expected_err)
            );
        }
        assert_eq!(
            TurretState::from_parts(
                cfg,
                Angle::from_raw(1),
                0,
                TurretMode::Recentering,
                None,
                1,
                false
            ),
            Err(TurretError::InvalidState)
        );
        assert_eq!(
            TurretState::from_parts(
                cfg,
                Angle::from_raw(1),
                0,
                TurretMode::Recentering,
                None,
                0,
                true
            ),
            Err(TurretError::InvalidState)
        );
        Ok(())
    }

    #[test]
    fn turret_columns_lifecycle_self_target_and_stale_owner() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut cols = TurretColumns::new();
        let id0 = arena.alloc().map_err(|e| e.to_string())?;
        let state = TurretState::new(TurretConfig::default()).map_err(|e| e.to_string())?;

        // Self-target attach fails before resizing.
        let mut self_state = state.clone();
        self_state
            .set_target(TurretTarget::Entity(id0))
            .map_err(|e| e.to_string())?;
        assert_eq!(
            cols.attach(&arena, id0, self_state),
            Err(TurretError::InvalidTarget)
        );
        assert_eq!(cols.slot_count(), 0);

        cols.attach(&arena, id0, state.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(cols.live_count(), 1);
        assert_eq!(cols.get(&arena, id0), Some(&state));

        // AlreadyAttached fails before resizing when arena grew.
        let id1 = arena.alloc().map_err(|e| e.to_string())?;
        assert_eq!(
            cols.attach(&arena, id0, state.clone()),
            Err(TurretError::AlreadyAttached)
        );
        assert_eq!(cols.slot_count(), 1);

        assert_eq!(
            cols.set_target(&arena, id1, TurretTarget::Position(pt(1, 2, 3))),
            Err(TurretError::NotAttached)
        );
        assert_eq!(
            cols.clear_target(&arena, id1),
            Err(TurretError::NotAttached)
        );
        assert_eq!(
            cols.set_target(&arena, id0, TurretTarget::Entity(id0)),
            Err(TurretError::InvalidTarget)
        );
        assert_eq!(
            cols.set_target(&arena, id0, TurretTarget::Entity(EntityId::new(0, 0))),
            Err(TurretError::InvalidTarget)
        );
        let oob_slot = u32::try_from(MAX_ENTITY_SLOTS).unwrap_or(u32::MAX);
        let max_valid_slot = u32::try_from(MAX_ENTITY_SLOTS - 1).unwrap_or(0);
        assert_eq!(
            cols.set_target(
                &arena,
                id0,
                TurretTarget::Entity(EntityId::new(oob_slot, 1))
            ),
            Err(TurretError::InvalidTarget)
        );
        cols.set_target(
            &arena,
            id0,
            TurretTarget::Entity(EntityId::new(max_valid_slot, 1)),
        )
        .map_err(|e| e.to_string())?;
        cols.set_target(&arena, id0, TurretTarget::Entity(id1))
            .map_err(|e| e.to_string())?;

        // Desynchronized (cols.slots.len() > smaller_arena.slot_count()) fails mutation-free.
        let smaller = EntityArena::new();
        let before_desync = cols.to_snapshot(&arena);
        assert_eq!(
            cols.attach(&smaller, id0, state.clone()),
            Err(TurretError::Desynchronized)
        );
        assert_eq!(
            cols.set_target(&smaller, id0, TurretTarget::Position(pt(9, 9, 9))),
            Err(TurretError::Desynchronized)
        );
        assert_eq!(
            cols.clear_target(&smaller, id0),
            Err(TurretError::Desynchronized)
        );
        assert_eq!(cols.to_snapshot(&arena), before_desync);

        // Free and reuse id0's slot: dead InvalidEntity errors, stale entry inert, detach exact-owner only.
        assert!(arena.free(id0));
        assert_eq!(
            cols.attach(&arena, id0, state.clone()),
            Err(TurretError::InvalidEntity)
        );
        assert_eq!(
            cols.set_target(&arena, id0, TurretTarget::Position(pt(1, 2, 3))),
            Err(TurretError::InvalidEntity)
        );
        assert_eq!(
            cols.clear_target(&arena, id0),
            Err(TurretError::InvalidEntity)
        );
        let id0_new = arena.alloc().map_err(|e| e.to_string())?;
        assert_eq!(id0_new.slot(), id0.slot());
        assert!(id0_new.generation() > id0.generation());
        assert_eq!(cols.get(&arena, id0), None);
        assert_eq!(cols.get(&arena, id0_new), None);
        // Overwriting a stale entry on a reused alive slot succeeds via attach.
        cols.attach(&arena, id0_new, state.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(cols.get(&arena, id0_new), Some(&state));
        assert!(!cols.detach(id0));
        assert!(cols.detach(id0_new));
        assert_eq!(cols.live_count(), 0);
        // Dead-entity attach when slots.len() < arena.slot_count() does not resize.
        let id2_tmp = arena.alloc().map_err(|e| e.to_string())?;
        assert!(arena.free(id2_tmp));
        assert_eq!(cols.slot_count(), 2);
        assert_eq!(
            cols.attach(&arena, id2_tmp, state),
            Err(TurretError::InvalidEntity)
        );
        assert_eq!(cols.slot_count(), 2);
        Ok(())
    }

    #[test]
    fn turret_columns_advance_all_preflight_dead_owner_and_dead_target() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let id0 = spawn_entity(&mut arena, &mut components, pt(0, 0, 0), 0)?;
        let id1 = spawn_entity(&mut arena, &mut components, pt(1_000, 1_000, 1_000), 0)?;
        let mut cols = TurretColumns::new();
        let cfg = TurretConfig {
            recenter_delay_ticks: 2,
            ..TurretConfig::default()
        };
        let mut t0 = TurretState::new(cfg).map_err(|e| e.to_string())?;
        t0.set_target(TurretTarget::Entity(id1))
            .map_err(|e| e.to_string())?;
        let t1 = TurretState::new(cfg).map_err(|e| e.to_string())?;
        cols.attach(&arena, id0, t0).map_err(|e| e.to_string())?;
        cols.attach(&arena, id1, t1).map_err(|e| e.to_string())?;

        let canonical_of = |c: &TurretColumns, a: &EntityArena| -> Vec<u8> {
            let mut w = CanonicalWriter::new();
            c.write_canonical(a, &mut w);
            w.as_slice().to_vec()
        };

        // Preflight: lagging slots vec fails mutation-free.
        let id2 = spawn_entity(&mut arena, &mut components, pt(2_000, 0, 0), 0)?;
        let before = cols.to_snapshot(&arena);
        let before_bytes = canonical_of(&cols, &arena);
        assert_eq!(
            cols.advance_all(&arena, &components),
            Err(TurretError::Desynchronized)
        );
        assert_eq!(cols.to_snapshot(&arena), before);
        assert_eq!(canonical_of(&cols, &arena), before_bytes);

        // Preflight: missing components on alive reused slot leaves id0 untouched.
        assert!(components.despawn(&mut arena, id2));
        let _id2_reused = arena.alloc().map_err(|e| e.to_string())?;
        let mut aligned_cols = TurretColumns::from_snapshot(&arena, &cols.to_snapshot(&arena))
            .map_err(|e| e.to_string())?;
        let before_aligned = aligned_cols.to_snapshot(&arena);
        let before_aligned_bytes = canonical_of(&aligned_cols, &arena);
        assert_eq!(
            aligned_cols.advance_all(&arena, &components),
            Err(TurretError::Desynchronized)
        );
        assert_eq!(aligned_cols.to_snapshot(&arena), before_aligned);
        assert_eq!(canonical_of(&aligned_cols, &arena), before_aligned_bytes);

        // Preflight: components.slot_count() != arena.slot_count() leaves id0 untouched.
        let _id3_unspawned = arena.alloc().map_err(|e| e.to_string())?;
        let mut comp_mismatch_cols =
            TurretColumns::from_snapshot(&arena, &aligned_cols.to_snapshot(&arena))
                .map_err(|e| e.to_string())?;
        let before_comp_mismatch = comp_mismatch_cols.to_snapshot(&arena);
        let before_comp_mismatch_bytes = canonical_of(&comp_mismatch_cols, &arena);
        assert_eq!(
            comp_mismatch_cols.advance_all(&arena, &components),
            Err(TurretError::Desynchronized)
        );
        assert_eq!(comp_mismatch_cols.to_snapshot(&arena), before_comp_mismatch);
        assert_eq!(
            canonical_of(&comp_mismatch_cols, &arena),
            before_comp_mismatch_bytes
        );

        // Restore a valid 2-entity world and step once.
        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let id0 = spawn_entity(&mut arena, &mut components, pt(0, 0, 0), 0)?;
        let id1 = spawn_entity(&mut arena, &mut components, pt(1_000, 1_000, 1_000), 0)?;
        let mut cols = TurretColumns::new();
        let mut t0 = TurretState::new(cfg).map_err(|e| e.to_string())?;
        t0.set_target(TurretTarget::Entity(id1))
            .map_err(|e| e.to_string())?;
        let mut t1 = TurretState::new(cfg).map_err(|e| e.to_string())?;
        t1.set_target(TurretTarget::Position(pt(0, 1_000, 0)))
            .map_err(|e| e.to_string())?;
        cols.attach(&arena, id0, t0).map_err(|e| e.to_string())?;
        cols.attach(&arena, id1, t1).map_err(|e| e.to_string())?;
        assert_eq!(cols.advance_all(&arena, &components), Ok(2));

        // Kill id1: id1 stays frozen on subsequent ticks and id0 clears target cleanly.
        let lethal = DamageInput {
            damage_type: crate::combat::DamageType::ArmorPiercing,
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
                &arena,
                id1,
                &lethal,
                &default_armor_table(),
                &default_damage_rules(),
                1,
            )
            .map_err(|e| e.to_string())?;
        let dead_before = cols.get(&arena, id1).cloned();
        assert_eq!(cols.advance_all(&arena, &components), Ok(1));
        assert_eq!(cols.get(&arena, id1).cloned(), dead_before);
        let t0_after = cols
            .get(&arena, id0)
            .ok_or_else(|| "missing id0 turret".to_string())?;
        assert_eq!(t0_after.mode(), TurretMode::Holding);
        assert_eq!(t0_after.hold_ticks(), 2);
        assert_eq!(t0_after.target(), None);

        // Stale owner (gen 1 turret on reused gen 2 alive slot) is excluded and untouched.
        let mut stale_arena = EntityArena::new();
        let mut stale_comps = EntityColumns::new();
        let old_id0 = spawn_entity(&mut stale_arena, &mut stale_comps, pt(0, 0, 0), 0)?;
        let mut stale_cols = TurretColumns::new();
        let mut old_turret = TurretState::new(cfg).map_err(|e| e.to_string())?;
        old_turret
            .set_target(TurretTarget::Position(pt(1_000, 1_000, 1_000)))
            .map_err(|e| e.to_string())?;
        stale_cols
            .attach(&stale_arena, old_id0, old_turret)
            .map_err(|e| e.to_string())?;
        assert!(stale_comps.despawn(&mut stale_arena, old_id0));
        let reused_id0 = spawn_entity(&mut stale_arena, &mut stale_comps, pt(0, 0, 0), 0)?;
        assert_eq!(reused_id0.slot(), old_id0.slot());
        assert!(reused_id0.generation() > old_id0.generation());
        let stale_before_snap = stale_cols.to_snapshot(&stale_arena);
        let stale_before_bytes = canonical_of(&stale_cols, &stale_arena);
        assert_eq!(stale_cols.advance_all(&stale_arena, &stale_comps), Ok(0));
        assert_eq!(stale_cols.to_snapshot(&stale_arena), stale_before_snap);
        assert_eq!(canonical_of(&stale_cols, &stale_arena), stale_before_bytes);
        Ok(())
    }

    #[test]
    fn turret_columns_snapshot_validation_u32_max_and_deny_unknown_fields() -> Result<(), String> {
        let mut w_empty = CanonicalWriter::new();
        TurretColumns::new().write_canonical(&EntityArena::new(), &mut w_empty);
        assert_eq!(w_empty.as_slice().len(), 4);

        let mut arena = EntityArena::new();
        let id0 = arena.alloc().map_err(|e| e.to_string())?;
        let mut w_absent = CanonicalWriter::new();
        TurretColumns::new().write_canonical(&arena, &mut w_absent);
        assert_eq!(w_absent.as_slice().len(), 5);

        // Present canonical exact bytes: 35B (None), 43B (Entity), 47B (Position) + 4B header.
        let mut cols_none = TurretColumns::new();
        cols_none
            .attach(
                &arena,
                id0,
                TurretState::new(TurretConfig::default()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        let mut w = CanonicalWriter::new();
        cols_none.write_canonical(&arena, &mut w);
        let mut expected_none = Vec::new();
        expected_none.extend_from_slice(&1_u32.to_le_bytes()); // slot_len
        expected_none.push(1); // presence
        expected_none.extend_from_slice(&1_u32.to_le_bytes()); // owner_generation
        expected_none.extend_from_slice(&TURRET_DEFAULT_TURN_RATE_RAW.to_le_bytes());
        expected_none.extend_from_slice(&TURRET_DEFAULT_PITCH_RATE_RAW.to_le_bytes());
        expected_none.push(1); // allows_pitch
        expected_none.extend_from_slice(&0_u16.to_le_bytes()); // natural_yaw
        expected_none.extend_from_slice(&0_i16.to_le_bytes()); // natural_pitch_raw
        expected_none.extend_from_slice(&0_i16.to_le_bytes()); // min_pitch_raw
        expected_none.extend_from_slice(&TURRET_MAX_PITCH_LIMIT_RAW.to_le_bytes());
        expected_none.extend_from_slice(&TURRET_DEFAULT_RECENTER_TICKS.to_le_bytes());
        expected_none.extend_from_slice(&TURRET_ALIGN_TOLERANCE_RAW.to_le_bytes());
        expected_none.extend_from_slice(&0_u16.to_le_bytes()); // yaw
        expected_none.extend_from_slice(&0_i16.to_le_bytes()); // pitch_raw
        expected_none.push(TurretMode::Idle.code());
        expected_none.extend_from_slice(&0_u32.to_le_bytes()); // hold_ticks
        expected_none.push(0); // aligned
        expected_none.push(0); // target tag None
        assert_eq!(expected_none.len(), 39);
        assert_eq!(w.as_slice(), expected_none.as_slice());

        let mut cols_ent = TurretColumns::new();
        let mut te = TurretState::new(TurretConfig::default()).map_err(|e| e.to_string())?;
        te.set_target(TurretTarget::Entity(EntityId::new(1, 2)))
            .map_err(|e| e.to_string())?;
        cols_ent
            .attach(&arena, id0, te)
            .map_err(|e| e.to_string())?;
        let mut w = CanonicalWriter::new();
        cols_ent.write_canonical(&arena, &mut w);
        let mut expected_ent = expected_none[..32].to_vec();
        expected_ent.push(TurretMode::Aiming.code());
        expected_ent.extend_from_slice(&0_u32.to_le_bytes()); // hold_ticks
        expected_ent.push(0); // aligned
        expected_ent.push(1); // target tag Entity
        expected_ent.extend_from_slice(&1_u32.to_le_bytes()); // target slot
        expected_ent.extend_from_slice(&2_u32.to_le_bytes()); // target generation
        assert_eq!(expected_ent.len(), 47);
        assert_eq!(w.as_slice(), expected_ent.as_slice());

        let mut cols_pos = TurretColumns::new();
        let mut tp = TurretState::new(TurretConfig::default()).map_err(|e| e.to_string())?;
        tp.set_target(TurretTarget::Position(pt(10, 20, 30)))
            .map_err(|e| e.to_string())?;
        cols_pos
            .attach(&arena, id0, tp)
            .map_err(|e| e.to_string())?;
        let mut w = CanonicalWriter::new();
        cols_pos.write_canonical(&arena, &mut w);
        let mut expected_pos = expected_none[..32].to_vec();
        expected_pos.push(TurretMode::Aiming.code());
        expected_pos.extend_from_slice(&0_u32.to_le_bytes()); // hold_ticks
        expected_pos.push(0); // aligned
        expected_pos.push(2); // target tag Position
        expected_pos.extend_from_slice(&10_i32.to_le_bytes()); // x
        expected_pos.extend_from_slice(&20_i32.to_le_bytes()); // y
        expected_pos.extend_from_slice(&30_i32.to_le_bytes()); // z
        assert_eq!(expected_pos.len(), 51);
        assert_eq!(w.as_slice(), expected_pos.as_slice());

        // Exact canonical bytes for a distinct nonzero Holding record (prevents transposition bugs).
        let distinct_cfg = TurretConfig {
            turn_rate_raw: 1_093,
            pitch_rate_raw: 547,
            allows_pitch: true,
            natural_yaw: Angle::from_raw(11),
            natural_pitch_raw: -12,
            min_pitch_raw: -100,
            max_pitch_raw: 200,
            recenter_delay_ticks: 77,
            align_tolerance_raw: 333,
        };
        let distinct_state = TurretState::from_parts(
            distinct_cfg,
            Angle::from_raw(44),
            55,
            TurretMode::Holding,
            None,
            66,
            false,
        )
        .map_err(|e| e.to_string())?;
        let mut cols_distinct = TurretColumns::new();
        cols_distinct
            .attach(&arena, id0, distinct_state)
            .map_err(|e| e.to_string())?;
        let mut w_dist = CanonicalWriter::new();
        cols_distinct.write_canonical(&arena, &mut w_dist);
        let mut expected_dist = Vec::new();
        expected_dist.extend_from_slice(&1_u32.to_le_bytes());
        expected_dist.push(1);
        expected_dist.extend_from_slice(&1_u32.to_le_bytes());
        expected_dist.extend_from_slice(&1_093_u16.to_le_bytes());
        expected_dist.extend_from_slice(&547_u16.to_le_bytes());
        expected_dist.push(1);
        expected_dist.extend_from_slice(&11_u16.to_le_bytes());
        expected_dist.extend_from_slice(&(-12_i16).to_le_bytes());
        expected_dist.extend_from_slice(&(-100_i16).to_le_bytes());
        expected_dist.extend_from_slice(&200_i16.to_le_bytes());
        expected_dist.extend_from_slice(&77_u32.to_le_bytes());
        expected_dist.extend_from_slice(&333_u16.to_le_bytes());
        expected_dist.extend_from_slice(&44_u16.to_le_bytes());
        expected_dist.extend_from_slice(&55_i16.to_le_bytes());
        expected_dist.push(TurretMode::Holding.code());
        expected_dist.extend_from_slice(&66_u32.to_le_bytes());
        expected_dist.push(0);
        expected_dist.push(0);
        assert_eq!(expected_dist.len(), 39);
        assert_eq!(w_dist.as_slice(), expected_dist.as_slice());

        let valid = cols_pos.to_snapshot(&arena);
        assert!(TurretColumns::from_snapshot(&arena, &valid).is_ok());

        let mut bad_ver = valid.clone();
        bad_ver.format_version = 99;
        assert_eq!(
            TurretColumns::from_snapshot(&arena, &bad_ver),
            Err(TurretError::InvalidSnapshot)
        );

        let mut bad_len = valid.clone();
        bad_len.slots.push(None);
        assert_eq!(
            TurretColumns::from_snapshot(&arena, &bad_len),
            Err(TurretError::InvalidSnapshot)
        );

        let mut bad_mode = valid.clone();
        if let Some(Some(s)) = bad_mode.slots.get_mut(0) {
            s.mode = 99;
        }
        assert_eq!(
            TurretColumns::from_snapshot(&arena, &bad_mode),
            Err(TurretError::InvalidSnapshot)
        );

        let mut bad_self = valid.clone();
        if let Some(Some(s)) = bad_self.slots.get_mut(0) {
            s.target = Some(TurretTargetSnapshot::Entity {
                slot: 0,
                generation: 1,
            });
        }
        assert_eq!(
            TurretColumns::from_snapshot(&arena, &bad_self),
            Err(TurretError::InvalidSnapshot)
        );

        let mut bad_gen0 = valid.clone();
        if let Some(Some(s)) = bad_gen0.slots.get_mut(0) {
            s.owner_generation = 0;
        }
        assert_eq!(
            TurretColumns::from_snapshot(&arena, &bad_gen0),
            Err(TurretError::InvalidSnapshot)
        );

        let mut bad_gen_future = valid.clone();
        if let Some(Some(s)) = bad_gen_future.slots.get_mut(0) {
            s.owner_generation = 2;
        }
        assert_eq!(
            TurretColumns::from_snapshot(&arena, &bad_gen_future),
            Err(TurretError::InvalidSnapshot)
        );

        let mut bad_cfg_snap = valid.clone();
        if let Some(Some(s)) = bad_cfg_snap.slots.get_mut(0) {
            s.config.turn_rate_raw = 0;
        }
        assert_eq!(
            TurretColumns::from_snapshot(&arena, &bad_cfg_snap),
            Err(TurretError::InvalidSnapshot)
        );

        let mut bad_pitch_snap = valid.clone();
        if let Some(Some(s)) = bad_pitch_snap.slots.get_mut(0) {
            s.pitch_raw = -1;
        }
        assert_eq!(
            TurretColumns::from_snapshot(&arena, &bad_pitch_snap),
            Err(TurretError::InvalidSnapshot)
        );

        let oob_slot = u32::try_from(MAX_ENTITY_SLOTS).unwrap_or(u32::MAX);
        let mut bad_target_oob = valid.clone();
        if let Some(Some(s)) = bad_target_oob.slots.get_mut(0) {
            s.target = Some(TurretTargetSnapshot::Entity {
                slot: oob_slot,
                generation: 1,
            });
        }
        assert_eq!(
            TurretColumns::from_snapshot(&arena, &bad_target_oob),
            Err(TurretError::InvalidSnapshot)
        );

        let mut bad_target_gen0 = valid.clone();
        if let Some(Some(s)) = bad_target_gen0.slots.get_mut(0) {
            s.target = Some(TurretTargetSnapshot::Entity {
                slot: 0,
                generation: 0,
            });
        }
        assert_eq!(
            TurretColumns::from_snapshot(&arena, &bad_target_gen0),
            Err(TurretError::InvalidSnapshot)
        );

        let bad_cap = TurretColumnsSnapshot {
            format_version: TURRET_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![None; MAX_ENTITY_SLOTS + 1],
        };
        assert_eq!(
            TurretColumns::from_snapshot(&arena, &bad_cap),
            Err(TurretError::InvalidSnapshot)
        );

        // Reusable u32::MAX free-list dead slot rejected; retired non-free-list u32::MAX accepted inert.
        let arena_reusable = EntityArena::from_snapshot(&EntityArenaSnapshot {
            format_version: crate::entity::ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION,
            slots: vec![EntitySlotSnapshot {
                generation: u32::MAX,
                alive: false,
            }],
            free_list: vec![0],
        })
        .map_err(|e| e.to_string())?;
        let mut u32max_snap = valid.clone();
        if let Some(Some(s)) = u32max_snap.slots.get_mut(0) {
            s.owner_generation = u32::MAX;
        }
        assert_eq!(
            TurretColumns::from_snapshot(&arena_reusable, &u32max_snap),
            Err(TurretError::InvalidSnapshot)
        );
        let arena_retired = EntityArena::from_snapshot(&EntityArenaSnapshot {
            format_version: crate::entity::ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION,
            slots: vec![EntitySlotSnapshot {
                generation: u32::MAX,
                alive: false,
            }],
            free_list: Vec::new(),
        })
        .map_err(|e| e.to_string())?;
        assert!(TurretColumns::from_snapshot(&arena_retired, &u32max_snap).is_ok());

        // Root accepts unknown field; nested DTOs reject unknown fields.
        let mut val: serde_json::Value = serde_json::to_value(&valid).map_err(|e| e.to_string())?;
        if let Some(obj) = val.as_object_mut() {
            obj.insert("extra".to_string(), serde_json::Value::Bool(true));
        }
        let parsed: TurretColumnsSnapshot =
            serde_json::from_value(val).map_err(|e| e.to_string())?;
        assert!(TurretColumns::from_snapshot(&arena, &parsed).is_ok());

        let mut bad_nested: serde_json::Value =
            serde_json::to_value(&valid).map_err(|e| e.to_string())?;
        if let Some(obj) = bad_nested
            .get_mut("slots")
            .and_then(|s| s.get_mut(0))
            .and_then(serde_json::Value::as_object_mut)
        {
            obj.insert("extra".to_string(), serde_json::Value::Bool(true));
        }
        assert!(serde_json::from_value::<TurretColumnsSnapshot>(bad_nested).is_err());

        let mut bad_cfg: serde_json::Value =
            serde_json::to_value(&valid).map_err(|e| e.to_string())?;
        if let Some(obj) = bad_cfg
            .get_mut("slots")
            .and_then(|s| s.get_mut(0))
            .and_then(|s| s.get_mut("config"))
            .and_then(serde_json::Value::as_object_mut)
        {
            obj.insert("extra".to_string(), serde_json::Value::Bool(true));
        }
        assert!(serde_json::from_value::<TurretColumnsSnapshot>(bad_cfg).is_err());

        let mut valid_max_target = valid.clone();
        if let Some(Some(s)) = valid_max_target.slots.get_mut(0) {
            s.target = Some(TurretTargetSnapshot::Entity {
                slot: u32::try_from(MAX_ENTITY_SLOTS - 1).unwrap_or(0),
                generation: 1,
            });
        }
        assert!(TurretColumns::from_snapshot(&arena, &valid_max_target).is_ok());

        let mut bad_target: serde_json::Value =
            serde_json::to_value(&valid).map_err(|e| e.to_string())?;
        if let Some(obj) = bad_target
            .get_mut("slots")
            .and_then(|s| s.get_mut(0))
            .and_then(|s| s.get_mut("target"))
            .and_then(|s| s.get_mut("Position"))
            .and_then(serde_json::Value::as_object_mut)
        {
            obj.insert("extra".to_string(), serde_json::Value::Bool(true));
        }
        assert!(serde_json::from_value::<TurretColumnsSnapshot>(bad_target).is_err());

        let mut bad_entity_target: serde_json::Value =
            serde_json::to_value(&valid_max_target).map_err(|e| e.to_string())?;
        if let Some(obj) = bad_entity_target
            .get_mut("slots")
            .and_then(|s| s.get_mut(0))
            .and_then(|s| s.get_mut("target"))
            .and_then(|s| s.get_mut("Entity"))
            .and_then(serde_json::Value::as_object_mut)
        {
            obj.insert("extra".to_string(), serde_json::Value::Bool(true));
        }
        assert!(serde_json::from_value::<TurretColumnsSnapshot>(bad_entity_target).is_err());

        let mut bad_target_variant: serde_json::Value =
            serde_json::to_value(&valid).map_err(|e| e.to_string())?;
        if let Some(slot) = bad_target_variant
            .get_mut("slots")
            .and_then(|s| s.get_mut(0))
            .and_then(serde_json::Value::as_object_mut)
        {
            slot.insert("target".to_string(), serde_json::json!({ "Unknown": {} }));
        }
        assert!(serde_json::from_value::<TurretColumnsSnapshot>(bad_target_variant).is_err());
        Ok(())
    }
}
