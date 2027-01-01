// SPDX-License-Identifier: GPL-3.0-or-later
//! Phase-11 shroud visibility grid, `VisionColumns`, temporary reveals, and dirty rects.

use lc_math::{CanonicalWriter, Fixed, FixedVec2, isqrt_u64};
use serde::{Deserialize, Serialize};

use crate::components::EntityColumns;
use crate::entity::{EntityArena, EntityId, MAX_ENTITY_SLOTS};
use crate::partition::PARTITION_CELL_SIZE_RAW;

pub const SHROUD_GRID_SNAPSHOT_FORMAT_VERSION: u32 = 1;
pub const VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION: u32 = 1;
/// 40 world units in Q16.16 (`PartitionCellSize = 40.0`).
pub const SHROUD_CELL_SIZE_RAW: i32 = PARTITION_CELL_SIZE_RAW;
pub const SHROUD_CELL_SIZE: Fixed = Fixed::from_raw(SHROUD_CELL_SIZE_RAW);
/// Half a shroud cell in Q16.16 (`20.0`).
pub const SHROUD_HALF_CELL_RAW: i32 = SHROUD_CELL_SIZE_RAW / 2;
/// Exact representable floor cell bounds for any `FixedVec2` input.
pub const MIN_WORLD_SHROUD_CELL: i32 = -820;
pub const MAX_WORLD_SHROUD_CELL: i32 = 819;
pub const MAX_SHROUD_GRID_DIMENSION: u32 = 128;
pub const MAX_SHROUD_GRID_CELLS: usize = 128 * 128;
pub const MAX_SHROUD_PLAYERS: u32 = 64;
pub const MAX_SHROUD_TOTAL_ENTRIES: usize = MAX_SHROUD_GRID_CELLS * 64;
pub const MAX_SHROUD_REVEAL_RADIUS_CELLS: u32 = 128;
pub const MAX_TEMP_SHROUD_REVEALS: usize = 256;
pub const MAX_PENDING_UNLOOKS: usize = 4_096;
/// Legacy `m_unlookPersistDuration = 30` ticks (`GlobalData.cpp:203`).
pub const DEFAULT_UNLOOK_PERSIST_TICKS: u32 = 30;
/// Unit default `ShroudClearingRange = 250.0`.
pub const DEFAULT_UNIT_SHROUD_CLEARING_RANGE_RAW: i32 = 250 * Fixed::SCALE;
/// Building default `ShroudClearingRange = 280.0`.
pub const DEFAULT_BUILDING_SHROUD_CLEARING_RANGE_RAW: i32 = 280 * Fixed::SCALE;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ShroudError {
    Desynchronized,
    InvalidDimensions,
    InvalidPlayer,
    InvalidAlliance,
    OutOfBounds,
    InvalidRadius,
    InvalidRange,
    InvalidViewerMask,
    ZeroDuration,
    CounterOverflow,
    CounterUnderflow,
    CapacityExceeded,
    IdExhausted,
    InvalidEntity,
    AlreadyAttached,
    InvalidCellState,
    InvalidSnapshot,
}

impl std::fmt::Display for ShroudError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let msg = match self {
            Self::Desynchronized => "shroud or vision state is out of sync with world",
            Self::InvalidDimensions => "invalid shroud grid dimensions or player count",
            Self::InvalidPlayer => "shroud player index out of range",
            Self::InvalidAlliance => "cannot disable self-vision",
            Self::OutOfBounds => "shroud cell out of bounds",
            Self::InvalidRadius => "shroud reveal radius out of range",
            Self::InvalidRange => "vision clearing range cannot be negative",
            Self::InvalidViewerMask => "invalid shroud viewer mask",
            Self::ZeroDuration => "shroud reveal duration must be at least 1 tick",
            Self::CounterOverflow => "shroud counter overflow",
            Self::CounterUnderflow => "shroud counter underflow",
            Self::CapacityExceeded => "shroud reveal capacity exceeded",
            Self::IdExhausted => "shroud reveal id sequence exhausted",
            Self::InvalidEntity => "vision entity is not alive or unattached",
            Self::AlreadyAttached => "vision state already attached to entity",
            Self::InvalidCellState => "fogged cell cannot have positive active shroud level",
            Self::InvalidSnapshot => "invalid shroud or vision snapshot",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for ShroudError {}

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ShroudStatus {
    Shrouded = 0,
    Fogged = 1,
    Clear = 2,
}

impl ShroudStatus {
    pub const fn code(self) -> u8 {
        self as u8
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Shrouded),
            1 => Some(Self::Fogged),
            2 => Some(Self::Clear),
            _ => None,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ShroudCell {
    pub x: i32,
    pub y: i32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ShroudCellState {
    status: ShroudStatus,
    active_shroud_level: u16,
}

impl ShroudCellState {
    pub fn from_parts(status: ShroudStatus, active_shroud_level: u16) -> Result<Self, ShroudError> {
        if active_shroud_level > 0 && status == ShroudStatus::Fogged {
            return Err(ShroudError::InvalidCellState);
        }
        Ok(Self {
            status,
            active_shroud_level,
        })
    }

    pub const fn status(self) -> ShroudStatus {
        self.status
    }

    pub const fn active_shroud_level(self) -> u16 {
        self.active_shroud_level
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ShroudDirtyRect {
    pub min_x: u32,
    pub min_y: u32,
    pub max_x: u32,
    pub max_y: u32,
}

impl ShroudDirtyRect {
    pub const fn single(x: u32, y: u32) -> Self {
        Self {
            min_x: x,
            min_y: y,
            max_x: x,
            max_y: y,
        }
    }

    pub fn expand(&mut self, x: u32, y: u32) {
        if x < self.min_x {
            self.min_x = x;
        }
        if y < self.min_y {
            self.min_y = y;
        }
        if x > self.max_x {
            self.max_x = x;
        }
        if y > self.max_y {
            self.max_y = y;
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ShroudRevealId(u64);

impl ShroudRevealId {
    pub const fn new(raw: u64) -> Option<Self> {
        if raw == 0 { None } else { Some(Self(raw)) }
    }

    pub const fn raw(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TempShroudReveal {
    id: ShroudRevealId,
    center: ShroudCell,
    radius_cells: u32,
    viewer_mask: u64,
    remaining_ticks: u32,
}

impl TempShroudReveal {
    pub const fn id(&self) -> ShroudRevealId {
        self.id
    }

    pub const fn center(&self) -> ShroudCell {
        self.center
    }

    pub const fn radius_cells(&self) -> u32 {
        self.radius_cells
    }

    pub const fn viewer_mask(&self) -> u64 {
        self.viewer_mask
    }

    pub const fn remaining_ticks(&self) -> u32 {
        self.remaining_ticks
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingUnlook {
    pub center: ShroudCell,
    pub radius_cells: u32,
    pub viewer_mask: u64,
    pub remaining_ticks: u32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct VisionConfig {
    pub shroud_clearing_range: Fixed,
    pub construction_clearing_range: Fixed,
    pub reveal_to_all: bool,
}

impl VisionConfig {
    pub const fn default_unit() -> Self {
        Self {
            shroud_clearing_range: Fixed::from_raw(DEFAULT_UNIT_SHROUD_CLEARING_RANGE_RAW),
            construction_clearing_range: Fixed::ZERO,
            reveal_to_all: false,
        }
    }

    pub const fn default_building() -> Self {
        Self {
            shroud_clearing_range: Fixed::from_raw(DEFAULT_BUILDING_SHROUD_CLEARING_RANGE_RAW),
            construction_clearing_range: Fixed::ZERO,
            reveal_to_all: false,
        }
    }

    pub fn validate(&self) -> Result<(), ShroudError> {
        if self.shroud_clearing_range < Fixed::ZERO
            || self.construction_clearing_range < Fixed::ZERO
        {
            return Err(ShroudError::InvalidRange);
        }
        Ok(())
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct VisionSighting {
    pub center: ShroudCell,
    pub radius_cells: u32,
    pub viewer_mask: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisionState {
    config: VisionConfig,
    under_construction: bool,
    hidden_in_container: bool,
    last_sighting: Option<VisionSighting>,
}

impl VisionState {
    pub fn new(config: VisionConfig) -> Result<Self, ShroudError> {
        Self::from_parts(config, false, false, None)
    }

    pub fn from_parts(
        config: VisionConfig,
        under_construction: bool,
        hidden_in_container: bool,
        last_sighting: Option<VisionSighting>,
    ) -> Result<Self, ShroudError> {
        config.validate()?;
        if let Some(sighting) = last_sighting {
            validate_sighting(sighting)?;
        }
        Ok(Self {
            config,
            under_construction,
            hidden_in_container,
            last_sighting,
        })
    }

    pub const fn config(&self) -> VisionConfig {
        self.config
    }

    pub const fn under_construction(&self) -> bool {
        self.under_construction
    }

    pub const fn hidden_in_container(&self) -> bool {
        self.hidden_in_container
    }

    pub const fn last_sighting(&self) -> Option<VisionSighting> {
        self.last_sighting
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ShroudTickReport {
    pub active_lookers: u32,
    pub active_temp_reveals: u32,
    pub unlooks_queued: u32,
    pub unlooks_expired: u32,
    pub temp_reveals_expired: u32,
    pub cells_changed: u32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ShroudScanline {
    pub y: i32,
    pub x_start: i32,
    pub x_end: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisionConfigSnapshot {
    pub shroud_clearing_range: i32,
    pub construction_clearing_range: i32,
    pub reveal_to_all: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisionSightingSnapshot {
    pub center_x: i32,
    pub center_y: i32,
    pub radius_cells: u32,
    pub viewer_mask: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisionSlotSnapshot {
    pub owner_generation: u32,
    pub config: VisionConfigSnapshot,
    pub under_construction: bool,
    pub hidden_in_container: bool,
    pub last_sighting: Option<VisionSightingSnapshot>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisionColumnsSnapshot {
    pub format_version: u32,
    pub slots: Vec<Option<VisionSlotSnapshot>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TempShroudRevealSnapshot {
    pub id: u64,
    pub center_x: i32,
    pub center_y: i32,
    pub radius_cells: u32,
    pub viewer_mask: u64,
    pub remaining_ticks: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingUnlookSnapshot {
    pub center_x: i32,
    pub center_y: i32,
    pub radius_cells: u32,
    pub viewer_mask: u64,
    pub remaining_ticks: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShroudDirtyRectSnapshot {
    pub min_x: u32,
    pub min_y: u32,
    pub max_x: u32,
    pub max_y: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShroudGridSnapshot {
    pub format_version: u32,
    pub width: u32,
    pub height: u32,
    pub player_count: u32,
    pub unlook_persist_ticks: u32,
    pub next_reveal_id: u64,
    pub ally_vision_masks: Vec<u64>,
    pub statuses: Vec<u8>,
    pub active_shroud_levels: Vec<u16>,
    pub temp_reveals: Vec<TempShroudRevealSnapshot>,
    pub pending_unlooks: Vec<PendingUnlookSnapshot>,
    pub last_tick_dirty: Vec<Option<ShroudDirtyRectSnapshot>>,
}

pub fn valid_player_mask(player_count: u32) -> u64 {
    match player_count {
        0 => 0,
        1..=63 => (1_u64 << player_count) - 1,
        _ => u64::MAX,
    }
}

pub fn shroud_cell_of(position: FixedVec2) -> ShroudCell {
    let divisor = i64::from(SHROUD_CELL_SIZE_RAW);
    let qx = i64::from(position.x.to_raw()).div_euclid(divisor);
    let qy = i64::from(position.y.to_raw()).div_euclid(divisor);
    let x = i32::try_from(qx)
        .unwrap_or(if qx < 0 {
            MIN_WORLD_SHROUD_CELL
        } else {
            MAX_WORLD_SHROUD_CELL
        })
        .clamp(MIN_WORLD_SHROUD_CELL, MAX_WORLD_SHROUD_CELL);
    let y = i32::try_from(qy)
        .unwrap_or(if qy < 0 {
            MIN_WORLD_SHROUD_CELL
        } else {
            MAX_WORLD_SHROUD_CELL
        })
        .clamp(MIN_WORLD_SHROUD_CELL, MAX_WORLD_SHROUD_CELL);
    ShroudCell { x, y }
}

pub fn shroud_cell_center(cell: ShroudCell) -> FixedVec2 {
    let cell_size = i64::from(SHROUD_CELL_SIZE_RAW);
    let half = i64::from(SHROUD_HALF_CELL_RAW);
    let min_raw = i64::from(i32::MIN);
    let max_raw = i64::from(i32::MAX);
    let x_raw = i64::from(cell.x)
        .saturating_mul(cell_size)
        .saturating_add(half)
        .clamp(min_raw, max_raw);
    let y_raw = i64::from(cell.y)
        .saturating_mul(cell_size)
        .saturating_add(half)
        .clamp(min_raw, max_raw);
    FixedVec2::new(
        Fixed::from_raw(i32::try_from(x_raw).unwrap_or(0)),
        Fixed::from_raw(i32::try_from(y_raw).unwrap_or(0)),
    )
}

pub fn world_dist_to_shroud_cells(world_distance: Fixed) -> u32 {
    let raw = world_distance.to_raw();
    if raw <= 0 {
        return 0;
    }
    let numerator = u64::try_from(raw).unwrap_or(0);
    let denom = u64::try_from(SHROUD_CELL_SIZE_RAW).unwrap_or(1);
    let cells = numerator.div_ceil(denom);
    u32::try_from(cells)
        .unwrap_or(MAX_SHROUD_REVEAL_RADIUS_CELLS)
        .clamp(1, MAX_SHROUD_REVEAL_RADIUS_CELLS)
}

pub fn circle_scanlines(center: ShroudCell, radius_cells: u32) -> Vec<ShroudScanline> {
    let r = radius_cells.min(MAX_SHROUD_REVEAL_RADIUS_CELLS);
    let r_i64 = i64::from(r);
    let r2 = u64::from(r) * u64::from(r);
    let cx = i64::from(center.x);
    let cy = i64::from(center.y);
    let min_i32 = i64::from(i32::MIN);
    let max_i32 = i64::from(i32::MAX);
    let mut lines = Vec::new();
    for dy in -r_i64..=r_i64 {
        let y_i64 = cy + dy;
        if y_i64 < min_i32 || y_i64 > max_i32 {
            continue;
        }
        let dy_abs = dy.unsigned_abs();
        let dx_max = i64::try_from(isqrt_u64(r2 - dy_abs * dy_abs)).unwrap_or(0);
        let x_start_i64 = cx - dx_max;
        let x_end_i64 = cx + dx_max;
        if x_end_i64 < min_i32 || x_start_i64 > max_i32 {
            continue;
        }
        let y = i32::try_from(y_i64).unwrap_or(0);
        let x_start = i32::try_from(x_start_i64.clamp(min_i32, max_i32)).unwrap_or(i32::MIN);
        let x_end = i32::try_from(x_end_i64.clamp(min_i32, max_i32)).unwrap_or(i32::MAX);
        lines.push(ShroudScanline { y, x_start, x_end });
    }
    lines
}

fn rasterize_circle_mask(
    looked_masks: &mut [u64],
    width: u32,
    height: u32,
    center: ShroudCell,
    radius_cells: u32,
    viewer_mask: u64,
) {
    let r = radius_cells.min(MAX_SHROUD_REVEAL_RADIUS_CELLS);
    if r == 0 || viewer_mask == 0 || width == 0 || height == 0 {
        return;
    }
    let Ok(w_usize) = usize::try_from(width) else {
        return;
    };
    let r_i64 = i64::from(r);
    let r2 = u64::from(r) * u64::from(r);
    let cx = i64::from(center.x);
    let cy = i64::from(center.y);
    let w_i64 = i64::from(width);
    let h_i64 = i64::from(height);
    for dy in -r_i64..=r_i64 {
        let y_i64 = cy + dy;
        if y_i64 < 0 || y_i64 >= h_i64 {
            continue;
        }
        let dy_abs = dy.unsigned_abs();
        let dx_max = i64::try_from(isqrt_u64(r2 - dy_abs * dy_abs)).unwrap_or(0);
        let x_start_i64 = cx - dx_max;
        let x_end_i64 = cx + dx_max;
        if x_end_i64 < 0 || x_start_i64 >= w_i64 {
            continue;
        }
        let x0 = x_start_i64.max(0);
        let x1 = x_end_i64.min(w_i64 - 1);
        let Ok(y_usize) = usize::try_from(y_i64) else {
            continue;
        };
        let Ok(x0_usize) = usize::try_from(x0) else {
            continue;
        };
        let Ok(x1_usize) = usize::try_from(x1) else {
            continue;
        };
        let row_start = y_usize.saturating_mul(w_usize);
        let row_end = row_start.saturating_add(w_usize);
        if let Some(row) = looked_masks.get_mut(row_start..row_end)
            && let Some(slice) = row.get_mut(x0_usize..=x1_usize)
        {
            for mask in slice {
                *mask |= viewer_mask;
            }
        }
    }
}

fn is_valid_world_cell(cell: ShroudCell) -> bool {
    (MIN_WORLD_SHROUD_CELL..=MAX_WORLD_SHROUD_CELL).contains(&cell.x)
        && (MIN_WORLD_SHROUD_CELL..=MAX_WORLD_SHROUD_CELL).contains(&cell.y)
}

fn validate_sighting(sighting: VisionSighting) -> Result<(), ShroudError> {
    if !is_valid_world_cell(sighting.center) {
        return Err(ShroudError::OutOfBounds);
    }
    if sighting.radius_cells == 0 || sighting.radius_cells > MAX_SHROUD_REVEAL_RADIUS_CELLS {
        return Err(ShroudError::InvalidRadius);
    }
    if sighting.viewer_mask == 0 {
        return Err(ShroudError::InvalidViewerMask);
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct VisionEntry {
    owner: EntityId,
    state: VisionState,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VisionColumns {
    slots: Vec<Option<VisionEntry>>,
}

impl VisionColumns {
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
        state: VisionState,
    ) -> Result<(), ShroudError> {
        if self.slots.len() > arena.slot_count() {
            return Err(ShroudError::Desynchronized);
        }
        if !arena.is_alive(id) {
            return Err(ShroudError::InvalidEntity);
        }
        let slot_idx = usize::try_from(id.slot()).map_err(|_| ShroudError::InvalidEntity)?;
        if slot_idx >= arena.slot_count() {
            return Err(ShroudError::InvalidEntity);
        }
        let already_attached = matches!(
            self.slots.get(slot_idx),
            Some(Some(existing)) if existing.owner == id
        );
        if already_attached {
            return Err(ShroudError::AlreadyAttached);
        }
        if self.slots.len() < arena.slot_count() {
            self.slots.resize(arena.slot_count(), None);
        }
        let Some(slot) = self.slots.get_mut(slot_idx) else {
            return Err(ShroudError::InvalidEntity);
        };
        *slot = Some(VisionEntry { owner: id, state });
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

    pub fn get(&self, arena: &EntityArena, id: EntityId) -> Option<&VisionState> {
        if !arena.is_alive(id) {
            return None;
        }
        let slot_idx = usize::try_from(id.slot()).ok()?;
        match self.slots.get(slot_idx) {
            Some(Some(entry)) if entry.owner == id => Some(&entry.state),
            _ => None,
        }
    }

    fn entry_mut(
        &mut self,
        arena: &EntityArena,
        id: EntityId,
    ) -> Result<&mut VisionEntry, ShroudError> {
        if self.slots.len() > arena.slot_count() {
            return Err(ShroudError::Desynchronized);
        }
        if !arena.is_alive(id) {
            return Err(ShroudError::InvalidEntity);
        }
        let slot_idx = usize::try_from(id.slot()).map_err(|_| ShroudError::InvalidEntity)?;
        match self.slots.get_mut(slot_idx) {
            Some(Some(entry)) if entry.owner == id => Ok(entry),
            _ => Err(ShroudError::InvalidEntity),
        }
    }

    pub fn set_config(
        &mut self,
        arena: &EntityArena,
        id: EntityId,
        config: VisionConfig,
    ) -> Result<(), ShroudError> {
        config.validate()?;
        let entry = self.entry_mut(arena, id)?;
        entry.state.config = config;
        Ok(())
    }

    pub fn set_under_construction(
        &mut self,
        arena: &EntityArena,
        id: EntityId,
        under_construction: bool,
    ) -> Result<(), ShroudError> {
        let entry = self.entry_mut(arena, id)?;
        entry.state.under_construction = under_construction;
        Ok(())
    }

    pub fn set_hidden_in_container(
        &mut self,
        arena: &EntityArena,
        id: EntityId,
        hidden_in_container: bool,
    ) -> Result<(), ShroudError> {
        let entry = self.entry_mut(arena, id)?;
        entry.state.hidden_in_container = hidden_in_container;
        Ok(())
    }

    pub(crate) fn align_to_arena(&mut self, arena: &EntityArena) -> Result<(), ShroudError> {
        if self.slots.len() > arena.slot_count() {
            return Err(ShroudError::Desynchronized);
        }
        self.slots.resize(arena.slot_count(), None);
        Ok(())
    }

    pub fn to_snapshot(&self, arena: &EntityArena) -> VisionColumnsSnapshot {
        let mut slots: Vec<Option<VisionSlotSnapshot>> = self
            .slots
            .iter()
            .map(|entry| entry.as_ref().map(vision_entry_to_snapshot))
            .collect();
        let arena_slots = arena.slot_count();
        if slots.len() < arena_slots {
            slots.resize(arena_slots, None);
        }
        VisionColumnsSnapshot {
            format_version: VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots,
        }
    }

    pub fn from_snapshot(
        arena: &EntityArena,
        player_count: usize,
        snap: &VisionColumnsSnapshot,
    ) -> Result<Self, ShroudError> {
        if snap.format_version != VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION {
            return Err(ShroudError::InvalidSnapshot);
        }
        let max_players = usize::try_from(MAX_SHROUD_PLAYERS).unwrap_or(64);
        if snap.slots.len() > MAX_ENTITY_SLOTS
            || snap.slots.len() != arena.slot_count()
            || player_count > max_players
        {
            return Err(ShroudError::InvalidSnapshot);
        }
        let player_mask_all = valid_player_mask(u32::try_from(player_count).unwrap_or(u32::MAX));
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
                return Err(ShroudError::InvalidSnapshot);
            };
            if slot_snap.owner_generation == 0 || slot_snap.owner_generation > arena_slot.generation
            {
                return Err(ShroudError::InvalidSnapshot);
            }
            let is_reusable_dead = in_free.get(idx).copied().unwrap_or(false);
            if slot_snap.owner_generation == arena_slot.generation
                && !arena_slot.alive
                && is_reusable_dead
            {
                return Err(ShroudError::InvalidSnapshot);
            }
            let config = VisionConfig {
                shroud_clearing_range: Fixed::from_raw(slot_snap.config.shroud_clearing_range),
                construction_clearing_range: Fixed::from_raw(
                    slot_snap.config.construction_clearing_range,
                ),
                reveal_to_all: slot_snap.config.reveal_to_all,
            };
            let last_sighting = slot_snap.last_sighting.as_ref().map(|s| VisionSighting {
                center: ShroudCell {
                    x: s.center_x,
                    y: s.center_y,
                },
                radius_cells: s.radius_cells,
                viewer_mask: s.viewer_mask,
            });
            let state = VisionState::from_parts(
                config,
                slot_snap.under_construction,
                slot_snap.hidden_in_container,
                last_sighting,
            )
            .map_err(|_| ShroudError::InvalidSnapshot)?;
            if let Some(sighting) = state.last_sighting
                && (sighting.viewer_mask & !player_mask_all) != 0
            {
                return Err(ShroudError::InvalidSnapshot);
            }
            let slot_u32 = u32::try_from(idx).map_err(|_| ShroudError::InvalidSnapshot)?;
            slots.push(Some(VisionEntry {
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
                    w.write_i32(entry.state.config.shroud_clearing_range.to_raw());
                    w.write_i32(entry.state.config.construction_clearing_range.to_raw());
                    w.write_bool(entry.state.config.reveal_to_all);
                    w.write_bool(entry.state.under_construction);
                    w.write_bool(entry.state.hidden_in_container);
                    match entry.state.last_sighting {
                        None => w.write_bool(false),
                        Some(sighting) => {
                            w.write_bool(true);
                            w.write_i32(sighting.center.x);
                            w.write_i32(sighting.center.y);
                            w.write_u32(sighting.radius_cells);
                            w.write_u64(sighting.viewer_mask);
                        }
                    }
                }
            }
        }
    }
}

fn vision_entry_to_snapshot(entry: &VisionEntry) -> VisionSlotSnapshot {
    VisionSlotSnapshot {
        owner_generation: entry.owner.generation(),
        config: VisionConfigSnapshot {
            shroud_clearing_range: entry.state.config.shroud_clearing_range.to_raw(),
            construction_clearing_range: entry.state.config.construction_clearing_range.to_raw(),
            reveal_to_all: entry.state.config.reveal_to_all,
        },
        under_construction: entry.state.under_construction,
        hidden_in_container: entry.state.hidden_in_container,
        last_sighting: entry.state.last_sighting.map(|s| VisionSightingSnapshot {
            center_x: s.center.x,
            center_y: s.center.y,
            radius_cells: s.radius_cells,
            viewer_mask: s.viewer_mask,
        }),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShroudGrid {
    width: u32,
    height: u32,
    player_count: u32,
    unlook_persist_ticks: u32,
    next_reveal_id: u64,
    ally_vision_masks: Vec<u64>,
    cells: Vec<ShroudCellState>,
    temp_reveals: Vec<TempShroudReveal>,
    pending_unlooks: Vec<PendingUnlook>,
    last_tick_dirty: Vec<Option<ShroudDirtyRect>>,
}

impl Default for ShroudGrid {
    fn default() -> Self {
        Self::empty()
    }
}

impl ShroudGrid {
    pub const fn empty() -> Self {
        Self {
            width: 0,
            height: 0,
            player_count: 0,
            unlook_persist_ticks: DEFAULT_UNLOOK_PERSIST_TICKS,
            next_reveal_id: 1,
            ally_vision_masks: Vec::new(),
            cells: Vec::new(),
            temp_reveals: Vec::new(),
            pending_unlooks: Vec::new(),
            last_tick_dirty: Vec::new(),
        }
    }

    pub fn new(width: u32, height: u32, player_count: u32) -> Result<Self, ShroudError> {
        if width == 0
            || width > MAX_SHROUD_GRID_DIMENSION
            || height == 0
            || height > MAX_SHROUD_GRID_DIMENSION
            || player_count == 0
            || player_count > MAX_SHROUD_PLAYERS
        {
            return Err(ShroudError::InvalidDimensions);
        }
        let w = usize::try_from(width).map_err(|_| ShroudError::InvalidDimensions)?;
        let h = usize::try_from(height).map_err(|_| ShroudError::InvalidDimensions)?;
        let p = usize::try_from(player_count).map_err(|_| ShroudError::InvalidDimensions)?;
        let cell_count = w.checked_mul(h).ok_or(ShroudError::InvalidDimensions)?;
        if cell_count > MAX_SHROUD_GRID_CELLS {
            return Err(ShroudError::InvalidDimensions);
        }
        let total = cell_count
            .checked_mul(p)
            .ok_or(ShroudError::InvalidDimensions)?;
        if total > MAX_SHROUD_TOTAL_ENTRIES {
            return Err(ShroudError::InvalidDimensions);
        }
        let mut ally_vision_masks = Vec::with_capacity(p);
        for player in 0..player_count {
            ally_vision_masks.push(1_u64 << player);
        }
        let default_cell = ShroudCellState {
            status: ShroudStatus::Shrouded,
            active_shroud_level: 0,
        };
        Ok(Self {
            width,
            height,
            player_count,
            unlook_persist_ticks: DEFAULT_UNLOOK_PERSIST_TICKS,
            next_reveal_id: 1,
            ally_vision_masks,
            cells: vec![default_cell; total],
            temp_reveals: Vec::new(),
            pending_unlooks: Vec::new(),
            last_tick_dirty: vec![None; p],
        })
    }

    pub const fn is_empty(&self) -> bool {
        self.width == 0 && self.height == 0 && self.player_count == 0
    }

    pub const fn width(&self) -> u32 {
        self.width
    }

    pub const fn height(&self) -> u32 {
        self.height
    }

    pub const fn player_count(&self) -> u32 {
        self.player_count
    }

    pub fn cell_count(&self) -> usize {
        let w = usize::try_from(self.width).unwrap_or(0);
        let h = usize::try_from(self.height).unwrap_or(0);
        w.saturating_mul(h)
    }

    pub const fn unlook_persist_ticks(&self) -> u32 {
        self.unlook_persist_ticks
    }

    pub const fn next_reveal_id(&self) -> u64 {
        self.next_reveal_id
    }

    pub fn ally_vision_mask(&self, player: u32) -> u64 {
        let Ok(idx) = usize::try_from(player) else {
            return 0;
        };
        self.ally_vision_masks.get(idx).copied().unwrap_or(0)
    }

    pub fn temp_reveals(&self) -> &[TempShroudReveal] {
        &self.temp_reveals
    }

    pub fn pending_unlooks(&self) -> &[PendingUnlook] {
        &self.pending_unlooks
    }

    pub fn last_tick_dirty_rect(&self, player: u32) -> Option<ShroudDirtyRect> {
        let idx = usize::try_from(player).ok()?;
        self.last_tick_dirty.get(idx).copied().flatten()
    }

    pub fn in_bounds(&self, cell: ShroudCell) -> bool {
        if self.is_empty() {
            return false;
        }
        let Ok(w) = i32::try_from(self.width) else {
            return false;
        };
        let Ok(h) = i32::try_from(self.height) else {
            return false;
        };
        cell.x >= 0 && cell.x < w && cell.y >= 0 && cell.y < h
    }

    fn cell_index(&self, player: u32, cell: ShroudCell) -> Option<usize> {
        if player >= self.player_count || !self.in_bounds(cell) {
            return None;
        }
        let p = usize::try_from(player).ok()?;
        let x = usize::try_from(cell.x).ok()?;
        let y = usize::try_from(cell.y).ok()?;
        let w = usize::try_from(self.width).ok()?;
        let h = usize::try_from(self.height).ok()?;
        p.checked_mul(h)?
            .checked_add(y)?
            .checked_mul(w)?
            .checked_add(x)
    }

    fn expand_dirty(&mut self, player: u32, x: u32, y: u32) {
        let Ok(idx) = usize::try_from(player) else {
            return;
        };
        if let Some(slot) = self.last_tick_dirty.get_mut(idx) {
            match slot {
                None => *slot = Some(ShroudDirtyRect::single(x, y)),
                Some(rect) => rect.expand(x, y),
            }
        }
    }

    pub fn cell_status(&self, player: u32, cell: ShroudCell) -> ShroudStatus {
        let Some(idx) = self.cell_index(player, cell) else {
            return ShroudStatus::Shrouded;
        };
        self.cells
            .get(idx)
            .map_or(ShroudStatus::Shrouded, |c| c.status)
    }

    pub fn active_shroud_level(&self, player: u32, cell: ShroudCell) -> u16 {
        let Some(idx) = self.cell_index(player, cell) else {
            return 0;
        };
        self.cells.get(idx).map_or(0, |c| c.active_shroud_level)
    }

    pub fn status_at_world(&self, player: u32, position: FixedVec2) -> ShroudStatus {
        self.cell_status(player, shroud_cell_of(position))
    }

    pub fn is_position_clear(&self, player: u32, position: FixedVec2) -> bool {
        self.status_at_world(player, position) == ShroudStatus::Clear
    }

    pub fn is_position_revealed(&self, player: u32, position: FixedVec2) -> bool {
        self.status_at_world(player, position) != ShroudStatus::Shrouded
    }

    /// Returns true when `position` is visible for targeting by `player` (a `Clear`
    /// shroud cell), or when this grid is empty (no shroud configured).
    pub fn is_position_visible_for_targeting(&self, player: u32, position: FixedVec2) -> bool {
        self.is_empty() || self.is_position_clear(player, position)
    }

    pub fn is_rect_clear(&self, player: u32, min_cell: ShroudCell, max_cell: ShroudCell) -> bool {
        if self.is_empty()
            || player >= self.player_count
            || min_cell.x > max_cell.x
            || min_cell.y > max_cell.y
            || !self.in_bounds(min_cell)
            || !self.in_bounds(max_cell)
        {
            return false;
        }
        for y in min_cell.y..=max_cell.y {
            for x in min_cell.x..=max_cell.x {
                if self.cell_status(player, ShroudCell { x, y }) != ShroudStatus::Clear {
                    return false;
                }
            }
        }
        true
    }

    pub fn player_status_bytes(&self, player: u32) -> Option<Vec<u8>> {
        if self.is_empty() || player >= self.player_count {
            return None;
        }
        let p = usize::try_from(player).ok()?;
        let count = self.cell_count();
        let start = p.checked_mul(count)?;
        let end = start.checked_add(count)?;
        let plane = self.cells.get(start..end)?;
        Some(plane.iter().map(|c| c.status.code()).collect())
    }

    pub fn set_unlook_persist_ticks(&mut self, ticks: u32) {
        self.unlook_persist_ticks = ticks;
    }

    pub fn set_shared_vision(
        &mut self,
        from_player: u32,
        to_player: u32,
        shared: bool,
    ) -> Result<(), ShroudError> {
        if from_player >= self.player_count || to_player >= self.player_count {
            return Err(ShroudError::InvalidPlayer);
        }
        if from_player == to_player && !shared {
            return Err(ShroudError::InvalidAlliance);
        }
        let idx = usize::try_from(from_player).map_err(|_| ShroudError::InvalidPlayer)?;
        let mask = self
            .ally_vision_masks
            .get_mut(idx)
            .ok_or(ShroudError::InvalidPlayer)?;
        let bit = 1_u64 << to_player;
        if shared {
            *mask |= bit;
        } else {
            *mask &= !bit;
        }
        Ok(())
    }

    pub fn add_shrouder(&mut self, player: u32, cell: ShroudCell) -> Result<(), ShroudError> {
        if player >= self.player_count {
            return Err(ShroudError::InvalidPlayer);
        }
        if !self.in_bounds(cell) {
            return Err(ShroudError::OutOfBounds);
        }
        let idx = self
            .cell_index(player, cell)
            .ok_or(ShroudError::OutOfBounds)?;
        let entry = self.cells.get_mut(idx).ok_or(ShroudError::OutOfBounds)?;
        let next_level = entry
            .active_shroud_level
            .checked_add(1)
            .ok_or(ShroudError::CounterOverflow)?;
        entry.active_shroud_level = next_level;
        if entry.status == ShroudStatus::Fogged {
            entry.status = ShroudStatus::Shrouded;
            let x_u32 = u32::try_from(cell.x).map_err(|_| ShroudError::OutOfBounds)?;
            let y_u32 = u32::try_from(cell.y).map_err(|_| ShroudError::OutOfBounds)?;
            self.expand_dirty(player, x_u32, y_u32);
        }
        Ok(())
    }

    pub fn remove_shrouder(&mut self, player: u32, cell: ShroudCell) -> Result<(), ShroudError> {
        if player >= self.player_count {
            return Err(ShroudError::InvalidPlayer);
        }
        if !self.in_bounds(cell) {
            return Err(ShroudError::OutOfBounds);
        }
        let idx = self
            .cell_index(player, cell)
            .ok_or(ShroudError::OutOfBounds)?;
        let entry = self.cells.get_mut(idx).ok_or(ShroudError::OutOfBounds)?;
        let next_level = entry
            .active_shroud_level
            .checked_sub(1)
            .ok_or(ShroudError::CounterUnderflow)?;
        entry.active_shroud_level = next_level;
        Ok(())
    }

    pub fn add_temp_reveal(
        &mut self,
        center: ShroudCell,
        radius_cells: u32,
        viewer_mask: u64,
        duration_ticks: u32,
    ) -> Result<ShroudRevealId, ShroudError> {
        if self.is_empty() {
            return Err(ShroudError::InvalidDimensions);
        }
        if !is_valid_world_cell(center) {
            return Err(ShroudError::OutOfBounds);
        }
        if radius_cells == 0 || radius_cells > MAX_SHROUD_REVEAL_RADIUS_CELLS {
            return Err(ShroudError::InvalidRadius);
        }
        if viewer_mask == 0 || (viewer_mask & !valid_player_mask(self.player_count)) != 0 {
            return Err(ShroudError::InvalidViewerMask);
        }
        if duration_ticks == 0 {
            return Err(ShroudError::ZeroDuration);
        }
        if self.temp_reveals.len() >= MAX_TEMP_SHROUD_REVEALS {
            return Err(ShroudError::CapacityExceeded);
        }
        let Some(new_next_id) = self.next_reveal_id.checked_add(1) else {
            return Err(ShroudError::IdExhausted);
        };
        let Some(id) = ShroudRevealId::new(self.next_reveal_id) else {
            return Err(ShroudError::IdExhausted);
        };
        self.next_reveal_id = new_next_id;
        self.temp_reveals.push(TempShroudReveal {
            id,
            center,
            radius_cells,
            viewer_mask,
            remaining_ticks: duration_ticks,
        });
        Ok(id)
    }

    pub fn to_snapshot(&self) -> ShroudGridSnapshot {
        ShroudGridSnapshot {
            format_version: SHROUD_GRID_SNAPSHOT_FORMAT_VERSION,
            width: self.width,
            height: self.height,
            player_count: self.player_count,
            unlook_persist_ticks: self.unlook_persist_ticks,
            next_reveal_id: self.next_reveal_id,
            ally_vision_masks: self.ally_vision_masks.clone(),
            statuses: self.cells.iter().map(|c| c.status.code()).collect(),
            active_shroud_levels: self.cells.iter().map(|c| c.active_shroud_level).collect(),
            temp_reveals: self
                .temp_reveals
                .iter()
                .map(|r| TempShroudRevealSnapshot {
                    id: r.id.raw(),
                    center_x: r.center.x,
                    center_y: r.center.y,
                    radius_cells: r.radius_cells,
                    viewer_mask: r.viewer_mask,
                    remaining_ticks: r.remaining_ticks,
                })
                .collect(),
            pending_unlooks: self
                .pending_unlooks
                .iter()
                .map(|u| PendingUnlookSnapshot {
                    center_x: u.center.x,
                    center_y: u.center.y,
                    radius_cells: u.radius_cells,
                    viewer_mask: u.viewer_mask,
                    remaining_ticks: u.remaining_ticks,
                })
                .collect(),
            last_tick_dirty: self
                .last_tick_dirty
                .iter()
                .map(|opt| {
                    opt.map(|r| ShroudDirtyRectSnapshot {
                        min_x: r.min_x,
                        min_y: r.min_y,
                        max_x: r.max_x,
                        max_y: r.max_y,
                    })
                })
                .collect(),
        }
    }

    pub fn from_snapshot(snap: &ShroudGridSnapshot) -> Result<Self, ShroudError> {
        if snap.format_version != SHROUD_GRID_SNAPSHOT_FORMAT_VERSION || snap.next_reveal_id < 1 {
            return Err(ShroudError::InvalidSnapshot);
        }
        if snap.width == 0 && snap.height == 0 && snap.player_count == 0 {
            if !snap.ally_vision_masks.is_empty()
                || !snap.statuses.is_empty()
                || !snap.active_shroud_levels.is_empty()
                || !snap.temp_reveals.is_empty()
                || !snap.pending_unlooks.is_empty()
                || !snap.last_tick_dirty.is_empty()
            {
                return Err(ShroudError::InvalidSnapshot);
            }
            return Ok(Self {
                width: 0,
                height: 0,
                player_count: 0,
                unlook_persist_ticks: snap.unlook_persist_ticks,
                next_reveal_id: snap.next_reveal_id,
                ally_vision_masks: Vec::new(),
                cells: Vec::new(),
                temp_reveals: Vec::new(),
                pending_unlooks: Vec::new(),
                last_tick_dirty: Vec::new(),
            });
        }
        if snap.width == 0
            || snap.width > MAX_SHROUD_GRID_DIMENSION
            || snap.height == 0
            || snap.height > MAX_SHROUD_GRID_DIMENSION
            || snap.player_count == 0
            || snap.player_count > MAX_SHROUD_PLAYERS
        {
            return Err(ShroudError::InvalidSnapshot);
        }
        let w = usize::try_from(snap.width).map_err(|_| ShroudError::InvalidSnapshot)?;
        let h = usize::try_from(snap.height).map_err(|_| ShroudError::InvalidSnapshot)?;
        let p = usize::try_from(snap.player_count).map_err(|_| ShroudError::InvalidSnapshot)?;
        let cell_count = w.checked_mul(h).ok_or(ShroudError::InvalidSnapshot)?;
        let total = cell_count
            .checked_mul(p)
            .ok_or(ShroudError::InvalidSnapshot)?;
        if cell_count > MAX_SHROUD_GRID_CELLS || total > MAX_SHROUD_TOTAL_ENTRIES {
            return Err(ShroudError::InvalidSnapshot);
        }
        let mask_all = valid_player_mask(snap.player_count);
        if snap.ally_vision_masks.len() != p {
            return Err(ShroudError::InvalidSnapshot);
        }
        for (player_idx, &mask) in snap.ally_vision_masks.iter().enumerate() {
            let player_u32 = u32::try_from(player_idx).map_err(|_| ShroudError::InvalidSnapshot)?;
            let self_bit = 1_u64 << player_u32;
            if (mask & self_bit) == 0 || (mask & !mask_all) != 0 {
                return Err(ShroudError::InvalidSnapshot);
            }
        }
        if snap.statuses.len() != total || snap.active_shroud_levels.len() != total {
            return Err(ShroudError::InvalidSnapshot);
        }
        let mut cells = Vec::with_capacity(total);
        for (&status_code, &level) in snap.statuses.iter().zip(snap.active_shroud_levels.iter()) {
            let status =
                ShroudStatus::from_code(status_code).ok_or(ShroudError::InvalidSnapshot)?;
            let cell = ShroudCellState::from_parts(status, level)
                .map_err(|_| ShroudError::InvalidSnapshot)?;
            cells.push(cell);
        }
        if snap.temp_reveals.len() > MAX_TEMP_SHROUD_REVEALS {
            return Err(ShroudError::InvalidSnapshot);
        }
        let mut temp_reveals = Vec::with_capacity(snap.temp_reveals.len());
        let mut prev_id: Option<u64> = None;
        for tr in &snap.temp_reveals {
            if tr.id < 1
                || tr.id >= snap.next_reveal_id
                || prev_id.is_some_and(|prev| tr.id <= prev)
            {
                return Err(ShroudError::InvalidSnapshot);
            }
            prev_id = Some(tr.id);
            let id = ShroudRevealId::new(tr.id).ok_or(ShroudError::InvalidSnapshot)?;
            let center = ShroudCell {
                x: tr.center_x,
                y: tr.center_y,
            };
            validate_reveal_params(
                center,
                tr.radius_cells,
                tr.viewer_mask,
                tr.remaining_ticks,
                mask_all,
            )?;
            temp_reveals.push(TempShroudReveal {
                id,
                center,
                radius_cells: tr.radius_cells,
                viewer_mask: tr.viewer_mask,
                remaining_ticks: tr.remaining_ticks,
            });
        }
        if snap.pending_unlooks.len() > MAX_PENDING_UNLOOKS {
            return Err(ShroudError::InvalidSnapshot);
        }
        let mut pending_unlooks = Vec::with_capacity(snap.pending_unlooks.len());
        for pu in &snap.pending_unlooks {
            let center = ShroudCell {
                x: pu.center_x,
                y: pu.center_y,
            };
            validate_reveal_params(
                center,
                pu.radius_cells,
                pu.viewer_mask,
                pu.remaining_ticks,
                mask_all,
            )?;
            pending_unlooks.push(PendingUnlook {
                center,
                radius_cells: pu.radius_cells,
                viewer_mask: pu.viewer_mask,
                remaining_ticks: pu.remaining_ticks,
            });
        }
        if snap.last_tick_dirty.len() != p {
            return Err(ShroudError::InvalidSnapshot);
        }
        let mut last_tick_dirty = Vec::with_capacity(p);
        for opt in &snap.last_tick_dirty {
            match opt {
                None => last_tick_dirty.push(None),
                Some(r) => {
                    if r.min_x > r.max_x
                        || r.max_x >= snap.width
                        || r.min_y > r.max_y
                        || r.max_y >= snap.height
                    {
                        return Err(ShroudError::InvalidSnapshot);
                    }
                    last_tick_dirty.push(Some(ShroudDirtyRect {
                        min_x: r.min_x,
                        min_y: r.min_y,
                        max_x: r.max_x,
                        max_y: r.max_y,
                    }));
                }
            }
        }
        Ok(Self {
            width: snap.width,
            height: snap.height,
            player_count: snap.player_count,
            unlook_persist_ticks: snap.unlook_persist_ticks,
            next_reveal_id: snap.next_reveal_id,
            ally_vision_masks: snap.ally_vision_masks.clone(),
            cells,
            temp_reveals,
            pending_unlooks,
            last_tick_dirty,
        })
    }

    pub fn write_canonical(&self, w: &mut CanonicalWriter) {
        w.write_u32(self.width);
        w.write_u32(self.height);
        w.write_u32(self.player_count);
        w.write_u32(self.unlook_persist_ticks);
        w.write_u64(self.next_reveal_id);
        w.write_u32(u32::try_from(self.ally_vision_masks.len()).unwrap_or(u32::MAX));
        for &mask in &self.ally_vision_masks {
            w.write_u64(mask);
        }
        w.write_u32(u32::try_from(self.cells.len()).unwrap_or(u32::MAX));
        for cell in &self.cells {
            w.write_u8(cell.status.code());
            w.write_u16(cell.active_shroud_level);
        }
        w.write_u32(u32::try_from(self.temp_reveals.len()).unwrap_or(u32::MAX));
        for tr in &self.temp_reveals {
            w.write_u64(tr.id.raw());
            w.write_i32(tr.center.x);
            w.write_i32(tr.center.y);
            w.write_u32(tr.radius_cells);
            w.write_u64(tr.viewer_mask);
            w.write_u32(tr.remaining_ticks);
        }
        w.write_u32(u32::try_from(self.pending_unlooks.len()).unwrap_or(u32::MAX));
        for pu in &self.pending_unlooks {
            w.write_i32(pu.center.x);
            w.write_i32(pu.center.y);
            w.write_u32(pu.radius_cells);
            w.write_u64(pu.viewer_mask);
            w.write_u32(pu.remaining_ticks);
        }
        w.write_u32(u32::try_from(self.last_tick_dirty.len()).unwrap_or(u32::MAX));
        for dirty in &self.last_tick_dirty {
            match dirty {
                None => w.write_bool(false),
                Some(r) => {
                    w.write_bool(true);
                    w.write_u32(r.min_x);
                    w.write_u32(r.min_y);
                    w.write_u32(r.max_x);
                    w.write_u32(r.max_y);
                }
            }
        }
    }
}

fn validate_reveal_params(
    center: ShroudCell,
    radius_cells: u32,
    viewer_mask: u64,
    remaining_ticks: u32,
    mask_all: u64,
) -> Result<(), ShroudError> {
    if !is_valid_world_cell(center)
        || radius_cells == 0
        || radius_cells > MAX_SHROUD_REVEAL_RADIUS_CELLS
        || viewer_mask == 0
        || (viewer_mask & !mask_all) != 0
        || remaining_ticks == 0
    {
        return Err(ShroudError::InvalidSnapshot);
    }
    Ok(())
}

pub fn advance_shroud(
    arena: &EntityArena,
    components: &EntityColumns,
    vision: &mut VisionColumns,
    shroud: &mut ShroudGrid,
) -> Result<ShroudTickReport, ShroudError> {
    if components.slot_count() != arena.slot_count() || vision.slot_count() != arena.slot_count() {
        return Err(ShroudError::Desynchronized);
    }
    if shroud.is_empty() {
        return Ok(ShroudTickReport::default());
    }
    for id in arena.iter_alive() {
        if components.transform(arena, id).is_none()
            || components.health(arena, id).is_none()
            || !components
                .owner(arena, id)
                .is_some_and(|owner| owner < shroud.player_count)
        {
            return Err(ShroudError::Desynchronized);
        }
    }

    let all_players_mask = valid_player_mask(shroud.player_count);
    for entry in vision.slots.iter().flatten() {
        if let Some(prev) = entry.state.last_sighting
            && (validate_sighting(prev).is_err() || (prev.viewer_mask & !all_players_mask) != 0)
        {
            return Err(ShroudError::Desynchronized);
        }
    }

    let cell_count = shroud.cell_count();
    let mut looked_masks = vec![0_u64; cell_count];
    let mut active_lookers = 0_u32;
    let mut unlooks_queued = 0_u32;

    for slot in &mut vision.slots {
        let Some(entry) = slot.as_mut() else {
            continue;
        };
        let current_sighting = if !arena.is_alive(entry.owner) {
            None
        } else {
            let health = components
                .health(arena, entry.owner)
                .ok_or(ShroudError::Desynchronized)?;
            let transform = components
                .transform(arena, entry.owner)
                .ok_or(ShroudError::Desynchronized)?;
            let owner = components
                .owner(arena, entry.owner)
                .ok_or(ShroudError::Desynchronized)?;
            if health.is_effectively_dead() || entry.state.hidden_in_container {
                None
            } else {
                let range = if entry.state.under_construction {
                    entry.state.config.construction_clearing_range
                } else {
                    entry.state.config.shroud_clearing_range
                };
                let radius_cells = world_dist_to_shroud_cells(range);
                if radius_cells == 0 {
                    None
                } else {
                    let viewer_mask = if entry.state.config.reveal_to_all {
                        all_players_mask
                    } else {
                        shroud.ally_vision_mask(owner)
                    };
                    Some(VisionSighting {
                        center: shroud_cell_of(transform.position()),
                        radius_cells,
                        viewer_mask,
                    })
                }
            }
        };

        if let Some(prev) = entry.state.last_sighting
            && Some(prev) != current_sighting
            && shroud.unlook_persist_ticks > 0
            && shroud.pending_unlooks.len() < MAX_PENDING_UNLOOKS
        {
            shroud.pending_unlooks.push(PendingUnlook {
                center: prev.center,
                radius_cells: prev.radius_cells,
                viewer_mask: prev.viewer_mask,
                remaining_ticks: shroud.unlook_persist_ticks,
            });
            unlooks_queued = unlooks_queued.saturating_add(1);
        }
        if entry.state.last_sighting != current_sighting {
            entry.state.last_sighting = current_sighting;
        }
        if let Some(curr) = current_sighting {
            rasterize_circle_mask(
                &mut looked_masks,
                shroud.width,
                shroud.height,
                curr.center,
                curr.radius_cells,
                curr.viewer_mask,
            );
            active_lookers = active_lookers.saturating_add(1);
        }
    }

    let mut unlooks_expired = 0_u32;
    for pu in &shroud.pending_unlooks {
        rasterize_circle_mask(
            &mut looked_masks,
            shroud.width,
            shroud.height,
            pu.center,
            pu.radius_cells,
            pu.viewer_mask,
        );
    }
    shroud.pending_unlooks.retain_mut(|pu| {
        if pu.remaining_ticks <= 1 {
            unlooks_expired = unlooks_expired.saturating_add(1);
            false
        } else {
            pu.remaining_ticks -= 1;
            true
        }
    });

    let active_temp_reveals = u32::try_from(shroud.temp_reveals.len()).unwrap_or(u32::MAX);
    let mut temp_reveals_expired = 0_u32;
    for tr in &shroud.temp_reveals {
        rasterize_circle_mask(
            &mut looked_masks,
            shroud.width,
            shroud.height,
            tr.center,
            tr.radius_cells,
            tr.viewer_mask,
        );
    }
    shroud.temp_reveals.retain_mut(|tr| {
        if tr.remaining_ticks <= 1 {
            temp_reveals_expired = temp_reveals_expired.saturating_add(1);
            false
        } else {
            tr.remaining_ticks -= 1;
            true
        }
    });

    shroud.last_tick_dirty.fill(None);
    let mut cells_changed = 0_u32;
    let w_usize = usize::try_from(shroud.width).unwrap_or(0);
    let h_usize = usize::try_from(shroud.height).unwrap_or(0);
    for player in 0..shroud.player_count {
        let player_bit = 1_u64 << player;
        let Ok(p_usize) = usize::try_from(player) else {
            continue;
        };
        let plane_start = p_usize.saturating_mul(cell_count);
        for y in 0..h_usize {
            let row_start = y.saturating_mul(w_usize);
            for x in 0..w_usize {
                let mask_idx = row_start.saturating_add(x);
                let is_looked = looked_masks
                    .get(mask_idx)
                    .is_some_and(|&mask| (mask & player_bit) != 0);
                let cell_idx = plane_start.saturating_add(mask_idx);
                let Some(cell) = shroud.cells.get_mut(cell_idx) else {
                    continue;
                };
                let next_status = if is_looked {
                    ShroudStatus::Clear
                } else if cell.active_shroud_level > 0 || cell.status == ShroudStatus::Shrouded {
                    ShroudStatus::Shrouded
                } else {
                    ShroudStatus::Fogged
                };
                if next_status != cell.status {
                    cell.status = next_status;
                    cells_changed = cells_changed.saturating_add(1);
                    if let (Ok(x_u32), Ok(y_u32)) = (u32::try_from(x), u32::try_from(y)) {
                        shroud.expand_dirty(player, x_u32, y_u32);
                    }
                }
            }
        }
    }

    Ok(ShroudTickReport {
        active_lookers,
        active_temp_reveals,
        unlooks_queued,
        unlooks_expired,
        temp_reveals_expired,
        cells_changed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::{ArmorId, DamageableState};
    use crate::components::EntityTransform;
    use crate::entity::EntityArenaSnapshot;
    use lc_math::Angle;

    fn spawn_test_entity(
        arena: &mut EntityArena,
        components: &mut EntityColumns,
        pos: FixedVec2,
        owner: u32,
        hp: i32,
    ) -> Result<EntityId, String> {
        let health = DamageableState::new(
            Fixed::from_int(hp),
            Fixed::from_int(100),
            ArmorId::ArmorDefault,
        )
        .map_err(|e| e.to_string())?;
        components
            .spawn(
                arena,
                EntityTransform::new(pos, Fixed::ZERO, Angle::ZERO),
                owner,
                1,
                health,
            )
            .map_err(|e| e.to_string())
    }

    fn count_disk_cells(lines: &[ShroudScanline]) -> usize {
        lines
            .iter()
            .map(|l| usize::try_from(i64::from(l.x_end) - i64::from(l.x_start) + 1).unwrap_or(0))
            .sum()
    }

    #[test]
    fn shroud_coords_roundtrip_world_dist_and_circle_symmetry() {
        for (cx, cy) in [(-820, -820), (-1, 0), (0, 0), (7, 13), (818, 818)] {
            let cell = ShroudCell { x: cx, y: cy };
            let center = shroud_cell_center(cell);
            assert_eq!(shroud_cell_of(center), cell);
        }
        assert_eq!(
            shroud_cell_of(FixedVec2::new(
                Fixed::from_raw(i32::MIN),
                Fixed::from_raw(i32::MAX)
            )),
            ShroudCell {
                x: MIN_WORLD_SHROUD_CELL,
                y: MAX_WORLD_SHROUD_CELL
            }
        );

        assert_eq!(world_dist_to_shroud_cells(Fixed::ZERO), 0);
        assert_eq!(world_dist_to_shroud_cells(Fixed::from_int(-1)), 0);
        assert_eq!(world_dist_to_shroud_cells(Fixed::from_raw(655)), 1);
        assert_eq!(world_dist_to_shroud_cells(Fixed::from_int(200)), 5);
        assert_eq!(world_dist_to_shroud_cells(Fixed::from_int(250)), 7);
        assert_eq!(world_dist_to_shroud_cells(Fixed::from_int(280)), 7);
        assert_eq!(world_dist_to_shroud_cells(Fixed::from_int(420)), 11);
        assert_eq!(world_dist_to_shroud_cells(Fixed::from_raw(i32::MAX)), 128);

        assert_eq!(valid_player_mask(0), 0);
        assert_eq!(valid_player_mask(1), 1);
        assert_eq!(valid_player_mask(4), 0b1111);
        assert_eq!(valid_player_mask(63), (1_u64 << 63) - 1);
        assert_eq!(valid_player_mask(64), u64::MAX);
        assert_eq!(valid_player_mask(99), u64::MAX);

        let r0 = circle_scanlines(ShroudCell { x: 10, y: 20 }, 0);
        assert_eq!(
            r0,
            vec![ShroudScanline {
                y: 20,
                x_start: 10,
                x_end: 10
            }]
        );
        assert_eq!(
            count_disk_cells(&circle_scanlines(ShroudCell { x: 0, y: 0 }, 1)),
            5
        );
        assert_eq!(
            count_disk_cells(&circle_scanlines(ShroudCell { x: 0, y: 0 }, 2)),
            13
        );
        let r5 = circle_scanlines(ShroudCell { x: 3, y: -4 }, 5);
        assert_eq!(r5.len(), 11);
        assert_eq!(count_disk_cells(&r5), 81);
        // Verify strict ascending y and 8-fold symmetry relative to (0, 0).
        let r5_origin = circle_scanlines(ShroudCell { x: 0, y: 0 }, 5);
        let mut pts = Vec::new();
        for (idx, line) in r5_origin.iter().enumerate() {
            if idx > 0 {
                assert!(line.y > r5_origin[idx - 1].y);
            }
            assert_eq!(line.x_start, -line.x_end);
            for x in line.x_start..=line.x_end {
                pts.push((x, line.y));
            }
        }
        for &(x, y) in &pts {
            for sym in [
                (-x, y),
                (x, -y),
                (-x, -y),
                (y, x),
                (-y, x),
                (y, -x),
                (-y, -x),
            ] {
                assert!(pts.contains(&sym));
            }
        }
        // Extreme i32 bounds skip out-of-range rows without collapsing.
        let extreme = circle_scanlines(
            ShroudCell {
                x: i32::MAX,
                y: i32::MIN,
            },
            3,
        );
        assert_eq!(extreme.len(), 4);
        assert_eq!(extreme[0].y, i32::MIN);
        assert_eq!(extreme[3].y, i32::MIN + 3);
        for line in &extreme {
            assert_eq!(line.x_end, i32::MAX);
        }
    }

    #[test]
    fn shroud_grid_shrouder_state_machine_and_queries() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let mut vision = VisionColumns::new();
        let mut grid = ShroudGrid::new(6, 5, 2).map_err(|e| e.to_string())?;
        grid.set_unlook_persist_ticks(0);
        assert_eq!(
            grid.cell_status(0, ShroudCell { x: 2, y: 2 }),
            ShroudStatus::Shrouded
        );
        assert_eq!(
            grid.cell_status(0, ShroudCell { x: 99, y: 0 }),
            ShroudStatus::Shrouded
        );
        assert_eq!(grid.active_shroud_level(99, ShroudCell { x: 0, y: 0 }), 0);

        let id = spawn_test_entity(
            &mut arena,
            &mut components,
            shroud_cell_center(ShroudCell { x: 2, y: 2 }),
            0,
            100,
        )?;
        let cfg = VisionConfig {
            shroud_clearing_range: Fixed::from_int(40),
            construction_clearing_range: Fixed::ZERO,
            reveal_to_all: false,
        };
        vision
            .attach(
                &arena,
                id,
                VisionState::new(cfg).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        // Shrouded -> Clear.
        let r1 = advance_shroud(&arena, &components, &mut vision, &mut grid)
            .map_err(|e| e.to_string())?;
        assert_eq!(r1.active_lookers, 1);
        assert_eq!(r1.cells_changed, 5);
        assert_eq!(
            grid.cell_status(0, ShroudCell { x: 2, y: 2 }),
            ShroudStatus::Clear
        );
        assert!(grid.is_position_clear(0, shroud_cell_center(ShroudCell { x: 2, y: 2 })));
        assert!(grid.is_position_revealed(0, shroud_cell_center(ShroudCell { x: 2, y: 2 })));
        assert!(grid.is_rect_clear(0, ShroudCell { x: 2, y: 2 }, ShroudCell { x: 2, y: 2 }));
        assert!(!grid.is_rect_clear(0, ShroudCell { x: 1, y: 1 }, ShroudCell { x: 3, y: 3 }));
        assert!(!grid.is_rect_clear(0, ShroudCell { x: 3, y: 2 }, ShroudCell { x: 1, y: 2 }));
        assert!(!grid.is_rect_clear(0, ShroudCell { x: -1, y: 0 }, ShroudCell { x: 0, y: 0 }));
        assert_eq!(
            grid.last_tick_dirty_rect(0),
            Some(ShroudDirtyRect {
                min_x: 1,
                min_y: 1,
                max_x: 3,
                max_y: 3
            })
        );
        assert_eq!(grid.last_tick_dirty_rect(1), None);

        // Clear + add_shrouder -> remains Clear while actively looked.
        grid.add_shrouder(0, ShroudCell { x: 2, y: 2 })
            .map_err(|e| e.to_string())?;
        assert_eq!(
            grid.cell_status(0, ShroudCell { x: 2, y: 2 }),
            ShroudStatus::Clear
        );
        assert_eq!(grid.active_shroud_level(0, ShroudCell { x: 2, y: 2 }), 1);

        // Hide unit -> unlooked: shrouded cell goes Clear -> Shrouded, unshrouded neighbors go Clear -> Fogged.
        vision
            .set_hidden_in_container(&arena, id, true)
            .map_err(|e| e.to_string())?;
        let _ = advance_shroud(&arena, &components, &mut vision, &mut grid)
            .map_err(|e| e.to_string())?;
        assert_eq!(
            grid.cell_status(0, ShroudCell { x: 2, y: 2 }),
            ShroudStatus::Shrouded
        );
        assert_eq!(
            grid.cell_status(0, ShroudCell { x: 1, y: 2 }),
            ShroudStatus::Fogged
        );

        // Fogged + add_shrouder -> Shrouded (and expands dirty rect).
        grid.add_shrouder(0, ShroudCell { x: 1, y: 2 })
            .map_err(|e| e.to_string())?;
        assert_eq!(
            grid.cell_status(0, ShroudCell { x: 1, y: 2 }),
            ShroudStatus::Shrouded
        );
        // remove_shrouder leaves status Shrouded.
        grid.remove_shrouder(0, ShroudCell { x: 1, y: 2 })
            .map_err(|e| e.to_string())?;
        assert_eq!(
            grid.cell_status(0, ShroudCell { x: 1, y: 2 }),
            ShroudStatus::Shrouded
        );
        assert_eq!(
            grid.remove_shrouder(0, ShroudCell { x: 1, y: 2 }),
            Err(ShroudError::CounterUnderflow)
        );

        // CounterOverflow leaves cell state untouched.
        let mut snap = grid.to_snapshot();
        snap.active_shroud_levels[0] = u16::MAX;
        let mut maxed = ShroudGrid::from_snapshot(&snap).map_err(|e| e.to_string())?;
        assert_eq!(
            maxed.add_shrouder(0, ShroudCell { x: 0, y: 0 }),
            Err(ShroudError::CounterOverflow)
        );
        assert_eq!(
            maxed.active_shroud_level(0, ShroudCell { x: 0, y: 0 }),
            u16::MAX
        );

        let p0_bytes = grid.player_status_bytes(0).ok_or("missing p0 bytes")?;
        assert_eq!(p0_bytes.len(), 30);
        assert_eq!(p0_bytes[2 * 6 + 3], ShroudStatus::Fogged.code());
        assert_eq!(grid.player_status_bytes(2), None);

        // Nested DTOs deny unknown fields; root DTOs allow them.
        let bad_nested = r#"{"center_x":1,"center_y":2,"radius_cells":3,"viewer_mask":1,"remaining_ticks":4,"extra":true}"#;
        assert!(serde_json::from_str::<PendingUnlookSnapshot>(bad_nested).is_err());
        let mut root_val = serde_json::to_value(grid.to_snapshot()).map_err(|e| e.to_string())?;
        if let Some(obj) = root_val.as_object_mut() {
            obj.insert("future_field".to_string(), serde_json::json!(123));
        }
        assert!(serde_json::from_value::<ShroudGridSnapshot>(root_val).is_ok());
        Ok(())
    }

    #[test]
    fn shroud_grid_alliances_temp_reveals_and_snapshot_validation() -> Result<(), String> {
        let mut empty = ShroudGrid::empty();
        assert_eq!(
            empty.add_temp_reveal(ShroudCell { x: 0, y: 0 }, 1, 1, 1),
            Err(ShroudError::InvalidDimensions)
        );
        let mut bad_empty = empty.to_snapshot();
        bad_empty.ally_vision_masks.push(1);
        assert_eq!(
            ShroudGrid::from_snapshot(&bad_empty),
            Err(ShroudError::InvalidSnapshot)
        );

        let mut grid = ShroudGrid::new(4, 4, 2).map_err(|e| e.to_string())?;
        assert_eq!(
            grid.set_shared_vision(0, 0, false),
            Err(ShroudError::InvalidAlliance)
        );
        assert_eq!(
            grid.set_shared_vision(0, 2, true),
            Err(ShroudError::InvalidPlayer)
        );
        grid.set_shared_vision(0, 1, true)
            .map_err(|e| e.to_string())?;
        assert_eq!(grid.ally_vision_mask(0), 0b11);
        grid.set_shared_vision(0, 1, false)
            .map_err(|e| e.to_string())?;
        assert_eq!(grid.ally_vision_mask(0), 0b01);

        // Off-grid world cell center within [-820, 819] is valid.
        let r1 = grid
            .add_temp_reveal(ShroudCell { x: -2, y: 1 }, 3, 0b10, 5)
            .map_err(|e| e.to_string())?;
        assert_eq!(r1.raw(), 1);
        assert_eq!(
            grid.add_temp_reveal(ShroudCell { x: 900, y: 0 }, 1, 1, 1),
            Err(ShroudError::OutOfBounds)
        );
        assert_eq!(
            grid.add_temp_reveal(ShroudCell { x: 0, y: 0 }, 0, 1, 1),
            Err(ShroudError::InvalidRadius)
        );
        assert_eq!(
            grid.add_temp_reveal(ShroudCell { x: 0, y: 0 }, 1, 0b100, 1),
            Err(ShroudError::InvalidViewerMask)
        );
        assert_eq!(
            grid.add_temp_reveal(ShroudCell { x: 0, y: 0 }, 1, 1, 0),
            Err(ShroudError::ZeroDuration)
        );

        let restored = ShroudGrid::from_snapshot(&grid.to_snapshot()).map_err(|e| e.to_string())?;
        assert_eq!(restored, grid);

        // Forbidden (Fogged, active_shroud_level > 0).
        let mut bad_cell = grid.to_snapshot();
        bad_cell.statuses[0] = ShroudStatus::Fogged.code();
        bad_cell.active_shroud_levels[0] = 1;
        assert_eq!(
            ShroudGrid::from_snapshot(&bad_cell),
            Err(ShroudError::InvalidSnapshot)
        );

        // Out-of-bounds dirty rect.
        let mut bad_dirty = grid.to_snapshot();
        bad_dirty.last_tick_dirty[0] = Some(ShroudDirtyRectSnapshot {
            min_x: 0,
            min_y: 0,
            max_x: 4,
            max_y: 1,
        });
        assert_eq!(
            ShroudGrid::from_snapshot(&bad_dirty),
            Err(ShroudError::InvalidSnapshot)
        );

        // IdExhausted at u64::MAX.
        let mut exhausted_snap = grid.to_snapshot();
        exhausted_snap.next_reveal_id = u64::MAX;
        let mut exhausted =
            ShroudGrid::from_snapshot(&exhausted_snap).map_err(|e| e.to_string())?;
        assert_eq!(
            exhausted.add_temp_reveal(ShroudCell { x: 0, y: 0 }, 1, 1, 1),
            Err(ShroudError::IdExhausted)
        );

        // CapacityExceeded at MAX_TEMP_SHROUD_REVEALS.
        let mut full = ShroudGrid::new(4, 4, 1).map_err(|e| e.to_string())?;
        for _ in 0..MAX_TEMP_SHROUD_REVEALS {
            full.add_temp_reveal(ShroudCell { x: 0, y: 0 }, 1, 1, 10)
                .map_err(|e| e.to_string())?;
        }
        assert_eq!(
            full.add_temp_reveal(ShroudCell { x: 0, y: 0 }, 1, 1, 10),
            Err(ShroudError::CapacityExceeded)
        );
        Ok(())
    }

    #[test]
    fn vision_columns_lifecycle_stale_u32_max_and_snapshot_validation() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let id0 = spawn_test_entity(&mut arena, &mut components, FixedVec2::ZERO, 0, 100)?;
        let mut vision = VisionColumns::new();

        let state = VisionState::new(VisionConfig::default_unit()).map_err(|e| e.to_string())?;
        vision
            .attach(&arena, id0, state.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(vision.slot_count(), 1);
        assert_eq!(vision.live_count(&arena), 1);

        // Spawn id1 after attaching id0 so arena.slot_count() == 2 while vision.slot_count() == 1;
        // a duplicate attach for id0 must fail before resizing vision.slots.
        let id1 = spawn_test_entity(&mut arena, &mut components, FixedVec2::ZERO, 1, 100)?;
        assert_eq!(arena.slot_count(), 2);
        assert_eq!(vision.slot_count(), 1);
        assert_eq!(
            vision.attach(&arena, id0, state),
            Err(ShroudError::AlreadyAttached)
        );
        assert_eq!(vision.slot_count(), 1);
        assert_eq!(
            vision.set_config(
                &arena,
                id0,
                VisionConfig {
                    shroud_clearing_range: Fixed::from_raw(-1),
                    construction_clearing_range: Fixed::ZERO,
                    reveal_to_all: false,
                }
            ),
            Err(ShroudError::InvalidRange)
        );
        vision
            .set_under_construction(&arena, id0, true)
            .map_err(|e| e.to_string())?;
        vision
            .set_hidden_in_container(&arena, id0, true)
            .map_err(|e| e.to_string())?;
        let got = vision.get(&arena, id0).ok_or("missing vision")?;
        assert!(got.under_construction());
        assert!(got.hidden_in_container());
        assert_eq!(
            vision.set_under_construction(&arena, id1, true),
            Err(ShroudError::InvalidEntity)
        );

        let snap = vision.to_snapshot(&arena);
        assert_eq!(snap.slots.len(), 2);
        assert!(snap.slots[1].is_none());
        let restored = VisionColumns::from_snapshot(&arena, 2, &snap).map_err(|e| e.to_string())?;
        assert_eq!(restored.slot_count(), 2);
        assert_eq!(restored.get(&arena, id0), vision.get(&arena, id0));

        // Viewer mask bit outside player_count is rejected.
        let mut bad_mask_snap = snap.clone();
        if let Some(Some(slot)) = bad_mask_snap.slots.get_mut(0) {
            slot.last_sighting = Some(VisionSightingSnapshot {
                center_x: 0,
                center_y: 0,
                radius_cells: 1,
                viewer_mask: 0b100,
            });
        }
        assert_eq!(
            VisionColumns::from_snapshot(&arena, 2, &bad_mask_snap),
            Err(ShroudError::InvalidSnapshot)
        );

        // Desynchronized pre-resize check on attach/set_*.
        let small_arena = EntityArena::new();
        assert_eq!(
            vision.set_hidden_in_container(&small_arena, id0, false),
            Err(ShroudError::Desynchronized)
        );
        assert!(vision.detach(id0));
        assert!(!vision.detach(id0));

        // Reusable u32::MAX free-list slot is rejected; retired non-free-list u32::MAX is accepted inert.
        let mut reusable_arena_snap = EntityArenaSnapshot {
            format_version: crate::ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION,
            slots: vec![crate::EntitySlotSnapshot {
                generation: u32::MAX,
                alive: false,
            }],
            free_list: vec![0],
        };
        let reusable_arena =
            EntityArena::from_snapshot(&reusable_arena_snap).map_err(|e| e.to_string())?;
        let max_gen_snap = VisionColumnsSnapshot {
            format_version: VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![Some(VisionSlotSnapshot {
                owner_generation: u32::MAX,
                config: VisionConfigSnapshot {
                    shroud_clearing_range: 100,
                    construction_clearing_range: 0,
                    reveal_to_all: false,
                },
                under_construction: false,
                hidden_in_container: false,
                last_sighting: None,
            })],
        };
        assert_eq!(
            VisionColumns::from_snapshot(&reusable_arena, 2, &max_gen_snap),
            Err(ShroudError::InvalidSnapshot)
        );

        reusable_arena_snap.free_list.clear();
        let retired_arena =
            EntityArena::from_snapshot(&reusable_arena_snap).map_err(|e| e.to_string())?;
        let retired_vision = VisionColumns::from_snapshot(&retired_arena, 2, &max_gen_snap)
            .map_err(|e| e.to_string())?;
        assert_eq!(retired_vision.slot_count(), 1);
        assert_eq!(retired_vision.live_count(&retired_arena), 0);
        Ok(())
    }

    #[test]
    fn advance_shroud_preflight_atomicity_unlook_persist_and_dirty_rects() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let mut vision = VisionColumns::new();
        let mut grid = ShroudGrid::new(8, 8, 2).map_err(|e| e.to_string())?;
        grid.set_unlook_persist_ticks(2);

        let id = spawn_test_entity(
            &mut arena,
            &mut components,
            shroud_cell_center(ShroudCell { x: 1, y: 1 }),
            0,
            100,
        )?;
        let cfg = VisionConfig {
            shroud_clearing_range: Fixed::from_int(40),
            construction_clearing_range: Fixed::ZERO,
            reveal_to_all: false,
        };
        vision
            .attach(
                &arena,
                id,
                VisionState::new(cfg).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        // Preflight failure when owner >= player_count mutates zero bytes (with aligned slot_count).
        let bad_owner_id = spawn_test_entity(
            &mut arena,
            &mut components,
            shroud_cell_center(ShroudCell { x: 5, y: 5 }),
            2,
            100,
        )?;
        vision
            .attach(
                &arena,
                bad_owner_id,
                VisionState::new(cfg).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        let before_vision = vision.to_snapshot(&arena);
        let before_grid = grid.to_snapshot();
        let mut before_bytes = CanonicalWriter::new();
        vision.write_canonical(&arena, &mut before_bytes);
        grid.write_canonical(&mut before_bytes);
        assert_eq!(
            advance_shroud(&arena, &components, &mut vision, &mut grid),
            Err(ShroudError::Desynchronized)
        );
        let mut after_bytes = CanonicalWriter::new();
        vision.write_canonical(&arena, &mut after_bytes);
        grid.write_canonical(&mut after_bytes);
        assert_eq!(vision.to_snapshot(&arena), before_vision);
        assert_eq!(grid.to_snapshot(), before_grid);
        assert_eq!(before_bytes.as_slice(), after_bytes.as_slice());
        assert!(vision.detach(bad_owner_id));
        assert!(components.despawn(&mut arena, bad_owner_id));

        // Preflight failure when a vision slot's last_sighting carries viewer bits outside
        // shroud.player_count (4-player vision against a 2-player grid) mutates zero bytes.
        let mut arena_m = EntityArena::new();
        let mut components_m = EntityColumns::new();
        let id_m = spawn_test_entity(
            &mut arena_m,
            &mut components_m,
            shroud_cell_center(ShroudCell { x: 2, y: 2 }),
            0,
            100,
        )?;
        let vision_m_snap = VisionColumnsSnapshot {
            format_version: VISION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![Some(VisionSlotSnapshot {
                owner_generation: id_m.generation(),
                config: VisionConfigSnapshot {
                    shroud_clearing_range: cfg.shroud_clearing_range.to_raw(),
                    construction_clearing_range: 0,
                    reveal_to_all: false,
                },
                under_construction: false,
                hidden_in_container: false,
                last_sighting: Some(VisionSightingSnapshot {
                    center_x: 2,
                    center_y: 2,
                    radius_cells: 1,
                    viewer_mask: 0b1000, // valid for 4 players, out of range for 2 players
                }),
            })],
        };
        let mut vision_m =
            VisionColumns::from_snapshot(&arena_m, 4, &vision_m_snap).map_err(|e| e.to_string())?;
        let mut grid2 = ShroudGrid::new(8, 8, 2).map_err(|e| e.to_string())?;
        let before_vm = vision_m.to_snapshot(&arena_m);
        let before_g2 = grid2.to_snapshot();
        let mut before_mb = CanonicalWriter::new();
        vision_m.write_canonical(&arena_m, &mut before_mb);
        grid2.write_canonical(&mut before_mb);
        assert_eq!(
            advance_shroud(&arena_m, &components_m, &mut vision_m, &mut grid2),
            Err(ShroudError::Desynchronized)
        );
        let mut after_mb = CanonicalWriter::new();
        vision_m.write_canonical(&arena_m, &mut after_mb);
        grid2.write_canonical(&mut after_mb);
        assert_eq!(vision_m.to_snapshot(&arena_m), before_vm);
        assert_eq!(grid2.to_snapshot(), before_g2);
        assert_eq!(before_mb.as_slice(), after_mb.as_slice());

        // Initial reveal.
        let r0 = advance_shroud(&arena, &components, &mut vision, &mut grid)
            .map_err(|e| e.to_string())?;
        assert_eq!(r0.active_lookers, 1);
        assert_eq!(
            grid.cell_status(0, ShroudCell { x: 1, y: 1 }),
            ShroudStatus::Clear
        );

        // Under construction with 0 construction range queues PendingUnlook (persist = 2).
        vision
            .set_under_construction(&arena, id, true)
            .map_err(|e| e.to_string())?;
        let r1 = advance_shroud(&arena, &components, &mut vision, &mut grid)
            .map_err(|e| e.to_string())?;
        assert_eq!(r1.active_lookers, 0);
        assert_eq!(r1.unlooks_queued, 1);
        assert_eq!(r1.unlooks_expired, 0);
        assert_eq!(grid.pending_unlooks().len(), 1);
        assert_eq!(grid.pending_unlooks()[0].remaining_ticks, 1);
        assert_eq!(
            grid.cell_status(0, ShroudCell { x: 1, y: 1 }),
            ShroudStatus::Clear
        );

        // Second tick expires pending unlook while still Clear.
        let r2 = advance_shroud(&arena, &components, &mut vision, &mut grid)
            .map_err(|e| e.to_string())?;
        assert_eq!(r2.unlooks_expired, 1);
        assert!(grid.pending_unlooks().is_empty());
        assert_eq!(
            grid.cell_status(0, ShroudCell { x: 1, y: 1 }),
            ShroudStatus::Clear
        );

        // Third tick falls to Fogged and updates dirty rect.
        let r3 = advance_shroud(&arena, &components, &mut vision, &mut grid)
            .map_err(|e| e.to_string())?;
        assert_eq!(r3.cells_changed, 5);
        assert_eq!(
            grid.cell_status(0, ShroudCell { x: 1, y: 1 }),
            ShroudStatus::Fogged
        );
        assert_eq!(
            grid.last_tick_dirty_rect(0),
            Some(ShroudDirtyRect {
                min_x: 0,
                min_y: 0,
                max_x: 2,
                max_y: 2
            })
        );

        // reveal_to_all illuminates player 1 as well.
        vision
            .set_under_construction(&arena, id, false)
            .map_err(|e| e.to_string())?;
        vision
            .set_config(
                &arena,
                id,
                VisionConfig {
                    shroud_clearing_range: Fixed::from_int(40),
                    construction_clearing_range: Fixed::ZERO,
                    reveal_to_all: true,
                },
            )
            .map_err(|e| e.to_string())?;
        let _ = advance_shroud(&arena, &components, &mut vision, &mut grid)
            .map_err(|e| e.to_string())?;
        assert_eq!(
            grid.cell_status(1, ShroudCell { x: 1, y: 1 }),
            ShroudStatus::Clear
        );

        // Despawn leaves stale VisionEntry; advance_shroud short-circuits and clears last_sighting.
        assert!(components.despawn(&mut arena, id));
        let r_dead = advance_shroud(&arena, &components, &mut vision, &mut grid)
            .map_err(|e| e.to_string())?;
        assert_eq!(r_dead.active_lookers, 0);
        assert_eq!(r_dead.unlooks_queued, 1);
        assert_eq!(vision.slot_count(), 2);
        assert_eq!(vision.live_count(&arena), 0);
        assert_eq!(vision.get(&arena, id), None);

        // Second advance_shroud on the non-empty grid leaves vision unchanged.
        let before_dead2_vision = vision.to_snapshot(&arena);
        let mut before_dead2_bytes = CanonicalWriter::new();
        vision.write_canonical(&arena, &mut before_dead2_bytes);
        let r_dead2 = advance_shroud(&arena, &components, &mut vision, &mut grid)
            .map_err(|e| e.to_string())?;
        assert_eq!(r_dead2.active_lookers, 0);
        assert_eq!(r_dead2.unlooks_queued, 0);
        let mut after_dead2_bytes = CanonicalWriter::new();
        vision.write_canonical(&arena, &mut after_dead2_bytes);
        assert_eq!(vision.to_snapshot(&arena), before_dead2_vision);
        assert_eq!(before_dead2_bytes.as_slice(), after_dead2_bytes.as_slice());

        // Empty grid returns default report and leaves vision untouched.
        let before_empty_vision = vision.to_snapshot(&arena);
        let mut before_empty_bytes = CanonicalWriter::new();
        vision.write_canonical(&arena, &mut before_empty_bytes);
        let mut empty_grid = ShroudGrid::empty();
        let report = advance_shroud(&arena, &components, &mut vision, &mut empty_grid)
            .map_err(|e| e.to_string())?;
        assert_eq!(report, ShroudTickReport::default());
        let mut after_empty_bytes = CanonicalWriter::new();
        vision.write_canonical(&arena, &mut after_empty_bytes);
        assert_eq!(vision.to_snapshot(&arena), before_empty_vision);
        assert_eq!(before_empty_bytes.as_slice(), after_empty_bytes.as_slice());
        Ok(())
    }

    #[test]
    fn shroud_and_vision_canonical_bytes_exact_asymmetric_fixtures() -> Result<(), String> {
        let empty_arena = EntityArena::new();
        let empty_vision = VisionColumns::new();
        let mut w = CanonicalWriter::new();
        empty_vision.write_canonical(&empty_arena, &mut w);
        assert_eq!(w.as_slice(), &[0, 0, 0, 0]);

        let empty_grid = ShroudGrid::empty();
        let mut gw = CanonicalWriter::new();
        empty_grid.write_canonical(&mut gw);
        let expected_empty_grid = [
            0, 0, 0, 0, // width
            0, 0, 0, 0, // height
            0, 0, 0, 0, // player_count
            30, 0, 0, 0, // unlook_persist_ticks
            1, 0, 0, 0, 0, 0, 0, 0, // next_reveal_id
            0, 0, 0, 0, // ally_vision_masks len
            0, 0, 0, 0, // cells len
            0, 0, 0, 0, // temp_reveals len
            0, 0, 0, 0, // pending_unlooks len
            0, 0, 0, 0, // last_tick_dirty len
        ];
        assert_eq!(expected_empty_grid.len(), 44);
        assert_eq!(gw.as_slice(), &expected_empty_grid);

        // 1-slot present without sighting = 4 + 17 = 21 bytes; with sighting = 4 + 37 = 41 bytes.
        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let id0 = spawn_test_entity(&mut arena, &mut components, FixedVec2::ZERO, 0, 100)?;
        let mut vision = VisionColumns::new();
        let cfg = VisionConfig {
            shroud_clearing_range: Fixed::from_raw(0x0102_0304),
            construction_clearing_range: Fixed::from_raw(0x0506_0708),
            reveal_to_all: true,
        };
        vision
            .attach(
                &arena,
                id0,
                VisionState::from_parts(cfg, false, true, None).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        let mut vw_no_sight = CanonicalWriter::new();
        vision.write_canonical(&arena, &mut vw_no_sight);
        let mut expected_no_sight = Vec::new();
        expected_no_sight.extend_from_slice(&1_u32.to_le_bytes());
        expected_no_sight.push(1); // present
        expected_no_sight.extend_from_slice(&1_u32.to_le_bytes()); // gen
        expected_no_sight.extend_from_slice(&0x0102_0304_i32.to_le_bytes());
        expected_no_sight.extend_from_slice(&0x0506_0708_i32.to_le_bytes());
        expected_no_sight.push(1); // reveal_to_all
        expected_no_sight.push(0); // under_construction
        expected_no_sight.push(1); // hidden_in_container
        expected_no_sight.push(0); // no sighting
        assert_eq!(expected_no_sight.len(), 21);
        assert_eq!(vw_no_sight.as_slice(), expected_no_sight.as_slice());

        let mut v_snap = vision.to_snapshot(&arena);
        if let Some(Some(slot)) = v_snap.slots.get_mut(0) {
            slot.last_sighting = Some(VisionSightingSnapshot {
                center_x: -7,
                center_y: 13,
                radius_cells: 5,
                viewer_mask: 0x0102_0304_0506_0708,
            });
        }
        let vision_with_sight =
            VisionColumns::from_snapshot(&arena, 64, &v_snap).map_err(|e| e.to_string())?;
        let mut vw_sight = CanonicalWriter::new();
        vision_with_sight.write_canonical(&arena, &mut vw_sight);
        let mut expected_sight = expected_no_sight;
        if let Some(last) = expected_sight.last_mut() {
            *last = 1; // has_sighting
        }
        expected_sight.extend_from_slice(&(-7_i32).to_le_bytes());
        expected_sight.extend_from_slice(&13_i32.to_le_bytes());
        expected_sight.extend_from_slice(&5_u32.to_le_bytes());
        expected_sight.extend_from_slice(&0x0102_0304_0506_0708_u64.to_le_bytes());
        assert_eq!(expected_sight.len(), 41);
        assert_eq!(vw_sight.as_slice(), expected_sight.as_slice());

        // 1-slot absent (5B) and 2-slot absent (6B).
        let mut absent_arena = EntityArena::new();
        let _ = absent_arena.alloc().map_err(|e| e.to_string())?;
        let mut vw1 = CanonicalWriter::new();
        empty_vision.write_canonical(&absent_arena, &mut vw1);
        assert_eq!(vw1.as_slice(), &[1, 0, 0, 0, 0]);
        let _ = absent_arena.alloc().map_err(|e| e.to_string())?;
        let mut vw2 = CanonicalWriter::new();
        empty_vision.write_canonical(&absent_arena, &mut vw2);
        assert_eq!(vw2.as_slice(), &[2, 0, 0, 0, 0, 0]);

        // Populated asymmetric ShroudGrid (2x1x2 = 4 cells, plane-major).
        let grid_snap = ShroudGridSnapshot {
            format_version: SHROUD_GRID_SNAPSHOT_FORMAT_VERSION,
            width: 2,
            height: 1,
            player_count: 2,
            unlook_persist_ticks: 17,
            next_reveal_id: 9,
            ally_vision_masks: vec![0b11, 0b10],
            statuses: vec![2, 1, 0, 2],
            active_shroud_levels: vec![3, 0, 5, 7],
            temp_reveals: vec![TempShroudRevealSnapshot {
                id: 4,
                center_x: -3,
                center_y: 6,
                radius_cells: 2,
                viewer_mask: 0b01,
                remaining_ticks: 11,
            }],
            pending_unlooks: vec![PendingUnlookSnapshot {
                center_x: 8,
                center_y: -5,
                radius_cells: 3,
                viewer_mask: 0b10,
                remaining_ticks: 13,
            }],
            last_tick_dirty: vec![
                Some(ShroudDirtyRectSnapshot {
                    min_x: 0,
                    min_y: 0,
                    max_x: 1,
                    max_y: 0,
                }),
                None,
            ],
        };
        let pop_grid = ShroudGrid::from_snapshot(&grid_snap).map_err(|e| e.to_string())?;
        let mut pop_w = CanonicalWriter::new();
        pop_grid.write_canonical(&mut pop_w);
        let mut exp = Vec::new();
        exp.extend_from_slice(&2_u32.to_le_bytes()); // width
        exp.extend_from_slice(&1_u32.to_le_bytes()); // height
        exp.extend_from_slice(&2_u32.to_le_bytes()); // player_count
        exp.extend_from_slice(&17_u32.to_le_bytes()); // unlook_persist_ticks
        exp.extend_from_slice(&9_u64.to_le_bytes()); // next_reveal_id
        exp.extend_from_slice(&2_u32.to_le_bytes()); // masks len
        exp.extend_from_slice(&3_u64.to_le_bytes());
        exp.extend_from_slice(&2_u64.to_le_bytes());
        exp.extend_from_slice(&4_u32.to_le_bytes()); // cells len
        for (st, lvl) in [(2_u8, 3_u16), (1, 0), (0, 5), (2, 7)] {
            exp.push(st);
            exp.extend_from_slice(&lvl.to_le_bytes());
        }
        exp.extend_from_slice(&1_u32.to_le_bytes()); // temp_reveals len
        exp.extend_from_slice(&4_u64.to_le_bytes());
        exp.extend_from_slice(&(-3_i32).to_le_bytes());
        exp.extend_from_slice(&6_i32.to_le_bytes());
        exp.extend_from_slice(&2_u32.to_le_bytes());
        exp.extend_from_slice(&1_u64.to_le_bytes());
        exp.extend_from_slice(&11_u32.to_le_bytes());
        exp.extend_from_slice(&1_u32.to_le_bytes()); // pending_unlooks len
        exp.extend_from_slice(&8_i32.to_le_bytes());
        exp.extend_from_slice(&(-5_i32).to_le_bytes());
        exp.extend_from_slice(&3_u32.to_le_bytes());
        exp.extend_from_slice(&2_u64.to_le_bytes());
        exp.extend_from_slice(&13_u32.to_le_bytes());
        exp.extend_from_slice(&2_u32.to_le_bytes()); // dirty len
        exp.push(1);
        exp.extend_from_slice(&0_u32.to_le_bytes());
        exp.extend_from_slice(&0_u32.to_le_bytes());
        exp.extend_from_slice(&1_u32.to_le_bytes());
        exp.extend_from_slice(&0_u32.to_le_bytes());
        exp.push(0);
        assert_eq!(pop_w.as_slice(), exp.as_slice());
        Ok(())
    }

    #[test]
    fn target_visibility_helper_empty_clear_fogged_and_bounds() -> Result<(), String> {
        let empty = ShroudGrid::empty();
        assert!(empty.is_position_visible_for_targeting(0, FixedVec2::ZERO));
        assert!(empty.is_position_visible_for_targeting(
            99,
            FixedVec2::new(Fixed::from_raw(i32::MIN), Fixed::from_raw(i32::MAX))
        ));

        let arena = EntityArena::new();
        let components = EntityColumns::new();
        let mut vision = VisionColumns::new();
        let mut grid = ShroudGrid::new(4, 4, 2).map_err(|e| e.to_string())?;
        grid.add_temp_reveal(ShroudCell { x: 1, y: 1 }, 1, 0b01, 1)
            .map_err(|e| e.to_string())?;
        grid.add_temp_reveal(ShroudCell { x: 3, y: 3 }, 1, 0b10, 1)
            .map_err(|e| e.to_string())?;
        advance_shroud(&arena, &components, &mut vision, &mut grid).map_err(|e| e.to_string())?;
        let center = shroud_cell_center(ShroudCell { x: 1, y: 1 });
        let p1_center = shroud_cell_center(ShroudCell { x: 3, y: 3 });
        assert_eq!(
            grid.cell_status(0, ShroudCell { x: 1, y: 1 }),
            ShroudStatus::Clear
        );
        assert_eq!(
            grid.cell_status(1, ShroudCell { x: 1, y: 1 }),
            ShroudStatus::Shrouded
        );
        assert!(grid.is_position_visible_for_targeting(0, center));
        assert!(!grid.is_position_visible_for_targeting(1, center));
        assert!(grid.is_position_visible_for_targeting(1, p1_center));
        assert!(!grid.is_position_visible_for_targeting(0, p1_center));
        assert!(!grid.is_position_visible_for_targeting(
            0,
            FixedVec2::new(Fixed::from_int(10_000), Fixed::ZERO)
        ));
        assert!(!grid.is_position_visible_for_targeting(99, center));

        advance_shroud(&arena, &components, &mut vision, &mut grid).map_err(|e| e.to_string())?;
        assert_eq!(
            grid.cell_status(0, ShroudCell { x: 1, y: 1 }),
            ShroudStatus::Fogged
        );
        assert_eq!(
            grid.cell_status(1, ShroudCell { x: 3, y: 3 }),
            ShroudStatus::Fogged
        );
        assert!(!grid.is_position_visible_for_targeting(0, center));
        assert!(!grid.is_position_visible_for_targeting(1, p1_center));
        assert!(!grid.is_position_visible_for_targeting(99, center));
        Ok(())
    }
}
