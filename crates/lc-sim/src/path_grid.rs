// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic 10-unit path grid with terrain passability, blocker rects, and zones.

use std::collections::VecDeque;

use lc_math::{CanonicalWriter, Fixed, FixedVec2, xxhash64};
use serde::{Deserialize, Serialize};

/// Private domain seeds for deterministic grid binding fingerprints.
const PATH_GRID_TERRAIN_FINGERPRINT_SEED: u64 = 0x4C43_2026_0001_0002;
const PATH_GRID_STATE_FINGERPRINT_SEED: u64 = 0x4C43_2026_0001_0003;

/// 10 world units in fixed-point raw: 10 * 65_536 = 655_360.
pub const PATHFIND_CELL_SIZE_RAW: i32 = 10 * Fixed::SCALE;
pub const PATHFIND_CELL_SIZE: Fixed = Fixed::from_raw(PATHFIND_CELL_SIZE_RAW);
/// Half a pathfinding cell in fixed-point raw: 5 * 65_536 = 327_680.
pub const PATHFIND_HALF_CELL_RAW: i32 = PATHFIND_CELL_SIZE_RAW / 2;
/// Exact representable floor cell bounds for any fixed-point `i32` coordinate:
/// floor(i32::MIN / 655_360) = -3277, floor(i32::MAX / 655_360) = 3276.
pub const MIN_WORLD_PATH_CELL: i32 = -3_277;
pub const MAX_WORLD_PATH_CELL: i32 = 3_276;
/// Grid dimension caps (max map playable extent is 240x240 cells).
pub const MAX_PATH_GRID_DIMENSION: u32 = 512;
pub const MAX_PATH_GRID_CELLS: usize = 512 * 512;
/// Legacy `PathfindZoneManager::ZONE_BLOCK_SIZE = 10` cells per block side.
pub const ZONE_BLOCK_SIZE: u32 = 10;
pub const PATH_GRID_SNAPSHOT_FORMAT_VERSION: u32 = 1;

const ZONE_NEIGHBORS: [(i64, i64); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathCell {
    pub x: i32,
    pub y: i32,
}

fn clamped_coordinate(q: i64) -> i32 {
    i32::try_from(q).unwrap_or(if q < 0 {
        MIN_WORLD_PATH_CELL
    } else {
        MAX_WORLD_PATH_CELL
    })
}

pub fn path_cell_of(position: FixedVec2) -> PathCell {
    let divisor = i64::from(PATHFIND_CELL_SIZE_RAW);
    let qx = i64::from(position.x.to_raw()).div_euclid(divisor);
    let qy = i64::from(position.y.to_raw()).div_euclid(divisor);
    PathCell {
        x: clamped_coordinate(qx),
        y: clamped_coordinate(qy),
    }
}

pub fn path_cell_center(cell: PathCell) -> FixedVec2 {
    let cell_size = i64::from(PATHFIND_CELL_SIZE_RAW);
    let half = i64::from(PATHFIND_HALF_CELL_RAW);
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

pub fn zone_block_of(cell: PathCell) -> PathCell {
    let divisor = i64::from(ZONE_BLOCK_SIZE);
    let bx = i64::from(cell.x).div_euclid(divisor);
    let by = i64::from(cell.y).div_euclid(divisor);
    PathCell {
        x: clamped_coordinate(bx),
        y: clamped_coordinate(by),
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PathTerrain {
    Clear = 0,
    Water = 1,
    Cliff = 2,
    Impassable = 3,
}

impl PathTerrain {
    pub const fn code(self) -> u8 {
        self as u8
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Clear),
            1 => Some(Self::Water),
            2 => Some(Self::Cliff),
            3 => Some(Self::Impassable),
            _ => None,
        }
    }

    pub const fn is_ground_passable(self) -> bool {
        matches!(self, Self::Clear)
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PathGridError {
    InvalidDimensions,
    InvalidRect,
    CounterOverflow,
    NoBlocker,
    InvalidSnapshot,
}

impl std::fmt::Display for PathGridError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidDimensions => write!(f, "invalid path grid dimensions"),
            Self::InvalidRect => write!(f, "path grid rectangle is invalid or out of bounds"),
            Self::CounterOverflow => write!(f, "path grid blocker counter overflow"),
            Self::NoBlocker => write!(f, "no blocker present in path grid rectangle"),
            Self::InvalidSnapshot => write!(f, "invalid path grid snapshot"),
        }
    }
}

impl std::error::Error for PathGridError {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathGridSnapshot {
    pub format_version: u32,
    pub width: u32,
    pub height: u32,
    pub terrain: Vec<u8>,
    pub blockers: Vec<u32>,
    pub zones_dirty: bool,
}

#[derive(Clone, Debug)]
pub struct PathGrid {
    width: u32,
    height: u32,
    terrain: Vec<PathTerrain>,
    blockers: Vec<u32>,
    zones: Vec<u32>,
    zones_dirty: bool,
}

impl PartialEq for PathGrid {
    fn eq(&self, other: &Self) -> bool {
        self.width == other.width
            && self.height == other.height
            && self.terrain == other.terrain
            && self.blockers == other.blockers
            && self.zones_dirty == other.zones_dirty
    }
}

impl Eq for PathGrid {}

impl Default for PathGrid {
    fn default() -> Self {
        Self::empty()
    }
}

fn checked_cell_count(width: u32, height: u32) -> Option<usize> {
    if width > MAX_PATH_GRID_DIMENSION || height > MAX_PATH_GRID_DIMENSION {
        return None;
    }
    if (width == 0) != (height == 0) {
        return None;
    }
    let cells_u32 = width.checked_mul(height)?;
    let cells = usize::try_from(cells_u32).ok()?;
    if cells > MAX_PATH_GRID_CELLS {
        return None;
    }
    Some(cells)
}

impl PathGrid {
    pub fn empty() -> Self {
        Self {
            width: 0,
            height: 0,
            terrain: Vec::new(),
            blockers: Vec::new(),
            zones: Vec::new(),
            zones_dirty: false,
        }
    }

    pub fn new(width: u32, height: u32, terrain: Vec<PathTerrain>) -> Result<Self, PathGridError> {
        let cells = checked_cell_count(width, height).ok_or(PathGridError::InvalidDimensions)?;
        if terrain.len() != cells {
            return Err(PathGridError::InvalidDimensions);
        }
        let blockers = vec![0_u32; cells];
        let zones = compute_zones(width, height, &terrain, &blockers);
        Ok(Self {
            width,
            height,
            terrain,
            blockers,
            zones,
            zones_dirty: false,
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn cell_count(&self) -> usize {
        self.terrain.len()
    }

    pub fn zones_dirty(&self) -> bool {
        self.zones_dirty
    }

    pub fn in_bounds(&self, cell: PathCell) -> bool {
        u32::try_from(cell.x).ok().is_some_and(|x| x < self.width)
            && u32::try_from(cell.y).ok().is_some_and(|y| y < self.height)
    }

    fn cell_index(&self, cell: PathCell) -> Option<usize> {
        if !self.in_bounds(cell) {
            return None;
        }
        let x = usize::try_from(cell.x).ok()?;
        let y = usize::try_from(cell.y).ok()?;
        let width = usize::try_from(self.width).ok()?;
        y.checked_mul(width)?.checked_add(x)
    }

    pub fn terrain(&self, cell: PathCell) -> Option<PathTerrain> {
        let index = self.cell_index(cell)?;
        self.terrain.get(index).copied()
    }

    pub fn blocker_count(&self, cell: PathCell) -> Option<u32> {
        let index = self.cell_index(cell)?;
        self.blockers.get(index).copied()
    }

    pub fn is_ground_passable(&self, cell: PathCell) -> bool {
        let Some(index) = self.cell_index(cell) else {
            return false;
        };
        let Some(terrain) = self.terrain.get(index) else {
            return false;
        };
        terrain.is_ground_passable() && self.blockers.get(index).copied() == Some(0)
    }

    pub fn zone_of(&self, cell: PathCell) -> Option<u32> {
        if self.zones_dirty {
            return None;
        }
        let index = self.cell_index(cell)?;
        self.zones.get(index).copied()
    }

    pub fn zone_count(&self) -> Option<u32> {
        if self.zones_dirty {
            return None;
        }
        Some(self.zones.iter().copied().max().unwrap_or(0))
    }

    pub fn terrain_fingerprint(&self) -> u64 {
        let mut w = CanonicalWriter::new();
        w.write_u32(self.width);
        w.write_u32(self.height);
        for terrain in &self.terrain {
            w.write_u8(terrain.code());
        }
        xxhash64(PATH_GRID_TERRAIN_FINGERPRINT_SEED, w.as_slice())
    }

    pub fn state_fingerprint(&self) -> u64 {
        let mut w = CanonicalWriter::new();
        w.write_u32(self.width);
        w.write_u32(self.height);
        for terrain in &self.terrain {
            w.write_u8(terrain.code());
        }
        for blocker in &self.blockers {
            w.write_u32(*blocker);
        }
        xxhash64(PATH_GRID_STATE_FINGERPRINT_SEED, w.as_slice())
    }

    fn rect_bounds(
        &self,
        min: PathCell,
        max: PathCell,
    ) -> Result<(u32, u32, u32, u32), PathGridError> {
        if min.x > max.x || min.y > max.y {
            return Err(PathGridError::InvalidRect);
        }
        if !self.in_bounds(min) || !self.in_bounds(max) {
            return Err(PathGridError::InvalidRect);
        }
        let min_x = u32::try_from(min.x).map_err(|_| PathGridError::InvalidRect)?;
        let min_y = u32::try_from(min.y).map_err(|_| PathGridError::InvalidRect)?;
        let max_x = u32::try_from(max.x).map_err(|_| PathGridError::InvalidRect)?;
        let max_y = u32::try_from(max.y).map_err(|_| PathGridError::InvalidRect)?;
        Ok((min_x, min_y, max_x, max_y))
    }

    fn rect_index(&self, x: u32, y: u32) -> Option<usize> {
        let x_usize = usize::try_from(x).ok()?;
        let y_usize = usize::try_from(y).ok()?;
        let width = usize::try_from(self.width).ok()?;
        y_usize.checked_mul(width)?.checked_add(x_usize)
    }

    pub fn stamp_blocker_rect(
        &mut self,
        min: PathCell,
        max: PathCell,
    ) -> Result<(), PathGridError> {
        let (min_x, min_y, max_x, max_y) = self.rect_bounds(min, max)?;
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let Some(index) = self.rect_index(x, y) else {
                    return Err(PathGridError::InvalidRect);
                };
                let Some(&count) = self.blockers.get(index) else {
                    return Err(PathGridError::InvalidRect);
                };
                if count == u32::MAX {
                    return Err(PathGridError::CounterOverflow);
                }
            }
        }
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let Some(index) = self.rect_index(x, y) else {
                    return Err(PathGridError::InvalidRect);
                };
                if let Some(count) = self.blockers.get_mut(index) {
                    *count += 1;
                }
            }
        }
        self.zones_dirty = true;
        Ok(())
    }

    pub fn clear_blocker_rect(
        &mut self,
        min: PathCell,
        max: PathCell,
    ) -> Result<(), PathGridError> {
        let (min_x, min_y, max_x, max_y) = self.rect_bounds(min, max)?;
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let Some(index) = self.rect_index(x, y) else {
                    return Err(PathGridError::InvalidRect);
                };
                let Some(&count) = self.blockers.get(index) else {
                    return Err(PathGridError::InvalidRect);
                };
                if count == 0 {
                    return Err(PathGridError::NoBlocker);
                }
            }
        }
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let Some(index) = self.rect_index(x, y) else {
                    return Err(PathGridError::InvalidRect);
                };
                if let Some(count) = self.blockers.get_mut(index) {
                    *count -= 1;
                }
            }
        }
        self.zones_dirty = true;
        Ok(())
    }

    pub fn rebuild_zones(&mut self) {
        self.zones = compute_zones(self.width, self.height, &self.terrain, &self.blockers);
        self.zones_dirty = false;
    }

    pub fn ensure_zones(&mut self) {
        if self.zones_dirty {
            self.rebuild_zones();
        }
    }

    pub fn to_snapshot(&self) -> PathGridSnapshot {
        PathGridSnapshot {
            format_version: PATH_GRID_SNAPSHOT_FORMAT_VERSION,
            width: self.width,
            height: self.height,
            terrain: self.terrain.iter().map(|t| t.code()).collect(),
            blockers: self.blockers.clone(),
            zones_dirty: self.zones_dirty,
        }
    }

    pub fn from_snapshot(snap: &PathGridSnapshot) -> Result<Self, PathGridError> {
        if snap.format_version != PATH_GRID_SNAPSHOT_FORMAT_VERSION {
            return Err(PathGridError::InvalidSnapshot);
        }
        let cells =
            checked_cell_count(snap.width, snap.height).ok_or(PathGridError::InvalidSnapshot)?;
        if snap.terrain.len() != cells || snap.blockers.len() != cells {
            return Err(PathGridError::InvalidSnapshot);
        }
        let mut terrain = Vec::with_capacity(cells);
        for &code in &snap.terrain {
            let Some(parsed) = PathTerrain::from_code(code) else {
                return Err(PathGridError::InvalidSnapshot);
            };
            terrain.push(parsed);
        }
        let blockers = snap.blockers.clone();
        let zones = compute_zones(snap.width, snap.height, &terrain, &blockers);
        Ok(Self {
            width: snap.width,
            height: snap.height,
            terrain,
            blockers,
            zones,
            zones_dirty: snap.zones_dirty,
        })
    }

    pub fn write_canonical(&self, w: &mut CanonicalWriter) {
        w.write_u32(self.width);
        w.write_u32(self.height);
        for terrain in &self.terrain {
            w.write_u8(terrain.code());
        }
        for blocker in &self.blockers {
            w.write_u32(*blocker);
        }
        w.write_bool(self.zones_dirty);
    }
}

fn compute_zones(width: u32, height: u32, terrain: &[PathTerrain], blockers: &[u32]) -> Vec<u32> {
    let width_usize = usize::try_from(width).unwrap_or(0);
    let height_usize = usize::try_from(height).unwrap_or(0);
    let cells = width_usize.saturating_mul(height_usize);
    let mut zones = vec![0_u32; cells];
    if cells == 0 || width_usize == 0 || height_usize == 0 {
        return zones;
    }
    let mut next_zone: u32 = 1;
    let mut queue: VecDeque<usize> = VecDeque::new();
    for seed in 0..cells {
        if zones.get(seed).copied().unwrap_or(0) != 0 {
            continue;
        }
        let passable = terrain
            .get(seed)
            .copied()
            .is_some_and(PathTerrain::is_ground_passable)
            && blockers.get(seed).copied() == Some(0);
        if !passable {
            continue;
        }
        if let Some(slot) = zones.get_mut(seed) {
            *slot = next_zone;
        }
        queue.clear();
        queue.push_back(seed);
        while let Some(current) = queue.pop_front() {
            let (Ok(cx), Ok(cy)) = (
                i64::try_from(current % width_usize),
                i64::try_from(current / width_usize),
            ) else {
                continue;
            };
            for (dx, dy) in ZONE_NEIGHBORS {
                let nx = cx + dx;
                let ny = cy + dy;
                if nx < 0 || ny < 0 {
                    continue;
                }
                let (Ok(nx_usize), Ok(ny_usize)) = (usize::try_from(nx), usize::try_from(ny))
                else {
                    continue;
                };
                if nx_usize >= width_usize || ny_usize >= height_usize {
                    continue;
                }
                let Some(index) = ny_usize
                    .checked_mul(width_usize)
                    .and_then(|row| row.checked_add(nx_usize))
                else {
                    continue;
                };
                if zones.get(index).copied().unwrap_or(1) != 0 {
                    continue;
                }
                let neighbor_passable = terrain
                    .get(index)
                    .copied()
                    .is_some_and(PathTerrain::is_ground_passable)
                    && blockers.get(index).copied() == Some(0);
                if !neighbor_passable {
                    continue;
                }
                if let Some(slot) = zones.get_mut(index) {
                    *slot = next_zone;
                }
                queue.push_back(index);
            }
        }
        next_zone = next_zone.saturating_add(1);
    }
    zones
}

#[cfg(test)]
mod tests {
    use super::PathTerrain::{Clear, Cliff, Impassable, Water};
    use super::*;

    fn cell(x: i32, y: i32) -> PathCell {
        PathCell { x, y }
    }

    fn grid_of(width: u32, height: u32, terrain: Vec<PathTerrain>) -> Result<PathGrid, String> {
        PathGrid::new(width, height, terrain).map_err(|e| e.to_string())
    }

    #[test]
    fn path_cell_size_coords_and_zone_blocks() {
        assert_eq!(PATHFIND_CELL_SIZE_RAW, 655_360);
        assert_eq!(PATHFIND_CELL_SIZE.to_raw(), 655_360);
        assert_eq!(Fixed::from_int(10).to_raw(), 655_360);
        assert_eq!(MIN_WORLD_PATH_CELL, -3_277);
        assert_eq!(MAX_WORLD_PATH_CELL, 3_276);
        assert_eq!(MAX_PATH_GRID_DIMENSION, 512);
        assert_eq!(MAX_PATH_GRID_CELLS, 262_144);
        assert_eq!(ZONE_BLOCK_SIZE, 10);
        assert_eq!(PATH_GRID_SNAPSHOT_FORMAT_VERSION, 1);

        assert_eq!(Clear.code(), 0);
        assert_eq!(Water.code(), 1);
        assert_eq!(Cliff.code(), 2);
        assert_eq!(Impassable.code(), 3);
        assert_eq!(PathTerrain::from_code(0), Some(Clear));
        assert_eq!(PathTerrain::from_code(1), Some(Water));
        assert_eq!(PathTerrain::from_code(2), Some(Cliff));
        assert_eq!(PathTerrain::from_code(3), Some(Impassable));
        assert_eq!(PathTerrain::from_code(4), None);
        assert_eq!(PathTerrain::from_code(5), None);
        assert_eq!(PathTerrain::from_code(255), None);
        assert!(Clear.is_ground_passable());
        assert!(!Water.is_ground_passable());
        assert!(!Cliff.is_ground_passable());
        assert!(!Impassable.is_ground_passable());

        let raw_cases = [
            (0_i32, 0_i32),
            (655_359, 0),
            (655_360, 1),
            (-1, -1),
            (-655_360, -1),
            (-655_361, -2),
        ];
        for (raw, expected) in raw_cases {
            assert_eq!(
                path_cell_of(FixedVec2::new(Fixed::from_raw(raw), Fixed::from_raw(0))),
                cell(expected, 0),
                "x raw={raw}"
            );
            assert_eq!(
                path_cell_of(FixedVec2::new(Fixed::from_raw(0), Fixed::from_raw(raw))),
                cell(0, expected),
                "y raw={raw}"
            );
        }
        assert_eq!(
            path_cell_of(FixedVec2::new(
                Fixed::from_raw(655_360),
                Fixed::from_raw(-655_361),
            )),
            cell(1, -2)
        );
        assert_eq!(
            path_cell_of(FixedVec2::new(
                Fixed::from_raw(i32::MAX),
                Fixed::from_raw(i32::MAX),
            )),
            cell(3_276, 3_276)
        );
        assert_eq!(
            path_cell_of(FixedVec2::new(
                Fixed::from_raw(i32::MIN),
                Fixed::from_raw(i32::MIN),
            )),
            cell(-3_277, -3_277)
        );
        assert!(cell(-1, 5) < cell(0, -5));

        let block_cases = [
            ((0, 0), (0, 0)),
            ((9, 9), (0, 0)),
            ((10, 10), (1, 1)),
            ((19, 20), (1, 2)),
            ((-1, -1), (-1, -1)),
            ((-10, -10), (-1, -1)),
            ((-11, -11), (-2, -2)),
        ];
        for ((x, y), (bx, by)) in block_cases {
            assert_eq!(zone_block_of(cell(x, y)), cell(bx, by), "cell=({x},{y})");
        }
    }

    #[test]
    fn path_grid_zone_rebuild_and_rect_blockers() -> Result<(), String> {
        let empty = PathGrid::empty();
        assert_eq!(empty.width(), 0);
        assert_eq!(empty.height(), 0);
        assert_eq!(empty.cell_count(), 0);
        assert!(!empty.is_ground_passable(cell(0, 0)));
        assert_eq!(empty.zone_of(cell(0, 0)), None);
        assert_eq!(empty.zone_count(), Some(0));
        assert!(!empty.zones_dirty());
        assert_eq!(PathGrid::default(), PathGrid::empty());
        let new_zero = grid_of(0, 0, Vec::new())?;
        assert_eq!(new_zero, PathGrid::empty());

        let invalid = [
            (0_u32, 1_u32, Vec::new()),
            (1, 0, Vec::new()),
            (0, 0, vec![Clear]),
            (1, 1, Vec::new()),
            (1, 1, vec![Clear, Clear]),
            (513, 1, vec![Clear; 513]),
            (1, 513, vec![Clear; 513]),
        ];
        for (w, h, terrain) in invalid {
            assert_eq!(
                PathGrid::new(w, h, terrain),
                Err(PathGridError::InvalidDimensions),
                "dims=({w},{h})"
            );
        }
        let max_row = grid_of(512, 1, vec![Clear; 512])?;
        assert_eq!(max_row.width(), 512);
        assert_eq!(max_row.height(), 1);

        let diag_only = grid_of(2, 2, vec![Clear, Water, Water, Clear])?;
        assert_eq!(diag_only.zone_of(cell(0, 0)), Some(1));
        assert_eq!(diag_only.zone_of(cell(1, 1)), Some(2));
        assert_eq!(diag_only.zone_of(cell(1, 0)), Some(0));
        assert_eq!(diag_only.zone_of(cell(0, 1)), Some(0));
        assert_eq!(diag_only.zone_count(), Some(2));

        let rows = [
            [Clear, Water, Clear, Clear],
            [Water, Water, Water, Clear],
            [Clear, Water, Clear, Clear],
        ];
        let terrain: Vec<PathTerrain> = rows.into_iter().flatten().collect();
        let mut grid = grid_of(4, 3, terrain)?;
        assert_eq!(grid.zone_of(cell(0, 0)), Some(1));
        for (x, y) in [(2, 0), (3, 0), (3, 1), (3, 2), (2, 2)] {
            assert_eq!(grid.zone_of(cell(x, y)), Some(2), "cell=({x},{y})");
        }
        assert_eq!(grid.zone_of(cell(0, 2)), Some(3));
        for (x, y) in [(1, 0), (0, 1), (1, 1), (2, 1), (1, 2)] {
            assert_eq!(grid.zone_of(cell(x, y)), Some(0), "cell=({x},{y})");
        }
        assert_eq!(grid.zone_count(), Some(3));

        let zone_map = |g: &PathGrid| -> Vec<Option<u32>> {
            let mut out = Vec::new();
            for y in 0..g.height() {
                for x in 0..g.width() {
                    out.push(g.zone_of(cell(
                        i32::try_from(x).unwrap_or(0),
                        i32::try_from(y).unwrap_or(0),
                    )));
                }
            }
            out
        };

        let blocker = cell(3, 1);
        grid.stamp_blocker_rect(blocker, blocker)
            .map_err(|e| e.to_string())?;
        assert_eq!(grid.blocker_count(blocker), Some(1));
        assert!(!grid.is_ground_passable(blocker));
        assert!(grid.zones_dirty());
        assert_eq!(grid.zone_of(cell(0, 0)), None);
        assert_eq!(grid.zone_count(), None);
        grid.rebuild_zones();
        assert!(!grid.zones_dirty());
        assert_eq!(grid.zone_count(), Some(4));
        assert_eq!(grid.zone_of(cell(2, 0)), grid.zone_of(cell(3, 0)));
        assert_eq!(grid.zone_of(cell(2, 2)), grid.zone_of(cell(3, 2)));
        assert_ne!(grid.zone_of(cell(2, 0)), grid.zone_of(cell(2, 2)));
        assert_eq!(grid.zone_of(blocker), Some(0));
        let first_zones = zone_map(&grid);
        grid.rebuild_zones();
        assert_eq!(zone_map(&grid), first_zones);

        grid.stamp_blocker_rect(blocker, blocker)
            .map_err(|e| e.to_string())?;
        assert_eq!(grid.blocker_count(blocker), Some(2));
        grid.clear_blocker_rect(blocker, blocker)
            .map_err(|e| e.to_string())?;
        assert!(grid.zones_dirty());
        assert_eq!(grid.blocker_count(blocker), Some(1));
        grid.rebuild_zones();
        assert!(!grid.is_ground_passable(blocker));
        assert_eq!(grid.zone_count(), Some(4));
        grid.clear_blocker_rect(blocker, blocker)
            .map_err(|e| e.to_string())?;
        assert_eq!(grid.blocker_count(blocker), Some(0));
        assert!(grid.zones_dirty());
        grid.rebuild_zones();
        assert!(grid.is_ground_passable(blocker));
        assert_eq!(grid.zone_of(cell(3, 0)), grid.zone_of(cell(3, 2)));
        assert!(grid.zone_of(cell(3, 0)).is_some());
        assert_eq!(grid.zone_count(), Some(3));

        grid.stamp_blocker_rect(cell(2, 0), cell(3, 1))
            .map_err(|e| e.to_string())?;
        for (x, y) in [(2, 0), (3, 0), (2, 1), (3, 1)] {
            assert_eq!(grid.blocker_count(cell(x, y)), Some(1), "cell=({x},{y})");
        }
        assert_eq!(grid.blocker_count(cell(1, 0)), Some(0));
        assert_eq!(grid.blocker_count(cell(0, 2)), Some(0));
        grid.clear_blocker_rect(cell(2, 0), cell(3, 1))
            .map_err(|e| e.to_string())?;
        for (x, y) in [(2, 0), (3, 0), (2, 1), (3, 1)] {
            assert_eq!(grid.blocker_count(cell(x, y)), Some(0), "cell=({x},{y})");
        }

        let before = grid.to_snapshot();
        let invalid_rects = [
            (cell(2, 1), cell(1, 1), "inverted x"),
            (cell(1, 2), cell(1, 1), "inverted y"),
            (cell(-1, 0), cell(1, 1), "min.x out of bounds"),
            (cell(0, 0), cell(4, 1), "max.x out of bounds"),
            (cell(0, 0), cell(1, 3), "max.y out of bounds"),
        ];
        for (min, max, label) in invalid_rects {
            assert_eq!(
                grid.stamp_blocker_rect(min, max),
                Err(PathGridError::InvalidRect),
                "{label}"
            );
            assert_eq!(grid.to_snapshot(), before, "{label} mutated grid");
            assert_eq!(
                grid.clear_blocker_rect(min, max),
                Err(PathGridError::InvalidRect),
                "{label}"
            );
            assert_eq!(grid.to_snapshot(), before, "{label} mutated grid");
        }
        let mut empty_grid = PathGrid::empty();
        assert_eq!(
            empty_grid.stamp_blocker_rect(cell(0, 0), cell(0, 0)),
            Err(PathGridError::InvalidRect)
        );
        assert_eq!(
            empty_grid.clear_blocker_rect(cell(0, 0), cell(0, 0)),
            Err(PathGridError::InvalidRect)
        );

        let mut two_cell = grid_of(2, 1, vec![Clear, Clear])?;
        two_cell
            .stamp_blocker_rect(cell(0, 0), cell(0, 0))
            .map_err(|e| e.to_string())?;
        let before_no_blocker = two_cell.to_snapshot();
        assert_eq!(
            two_cell.clear_blocker_rect(cell(0, 0), cell(1, 0)),
            Err(PathGridError::NoBlocker)
        );
        assert_eq!(two_cell.to_snapshot(), before_no_blocker);
        assert_eq!(two_cell.blocker_count(cell(0, 0)), Some(1));
        assert_eq!(two_cell.blocker_count(cell(1, 0)), Some(0));

        let overflow_snap = PathGridSnapshot {
            format_version: PATH_GRID_SNAPSHOT_FORMAT_VERSION,
            width: 2,
            height: 2,
            terrain: vec![0, 0, 0, 0],
            blockers: vec![u32::MAX, 0, 0, 0],
            zones_dirty: false,
        };
        let mut overflow_grid =
            PathGrid::from_snapshot(&overflow_snap).map_err(|e| e.to_string())?;
        assert_eq!(overflow_grid.to_snapshot(), overflow_snap);
        assert_eq!(
            overflow_grid.stamp_blocker_rect(cell(0, 0), cell(1, 0)),
            Err(PathGridError::CounterOverflow)
        );
        assert_eq!(overflow_grid.to_snapshot(), overflow_snap);
        assert_eq!(overflow_grid.blocker_count(cell(1, 0)), Some(0));
        overflow_grid
            .stamp_blocker_rect(cell(1, 1), cell(1, 1))
            .map_err(|e| e.to_string())?;
        assert_eq!(overflow_grid.blocker_count(cell(1, 1)), Some(1));

        let grid_a = grid_of(2, 2, vec![Clear, Clear, Clear, Clear])?;
        let grid_b = grid_of(2, 2, vec![Clear, Clear, Clear, Clear])?;
        assert_eq!(grid_a.terrain_fingerprint(), grid_b.terrain_fingerprint());
        assert_eq!(grid_a.state_fingerprint(), grid_b.state_fingerprint());
        assert_ne!(grid_a.terrain_fingerprint(), empty.terrain_fingerprint());
        let different_terrain = grid_of(2, 2, vec![Clear, Water, Clear, Clear])?;
        assert_ne!(
            grid_a.terrain_fingerprint(),
            different_terrain.terrain_fingerprint()
        );
        let different_dims = grid_of(4, 1, vec![Clear, Clear, Clear, Clear])?;
        assert_ne!(
            grid_a.terrain_fingerprint(),
            different_dims.terrain_fingerprint()
        );

        let mut stamped = grid_a.clone();
        let terrain_fp = stamped.terrain_fingerprint();
        let state_fp = stamped.state_fingerprint();
        stamped
            .stamp_blocker_rect(cell(0, 0), cell(0, 0))
            .map_err(|e| e.to_string())?;
        assert_eq!(stamped.terrain_fingerprint(), terrain_fp);
        let stamped_state = stamped.state_fingerprint();
        assert_ne!(stamped_state, state_fp);
        stamped.rebuild_zones();
        assert!(!stamped.zones_dirty());
        assert_eq!(stamped.terrain_fingerprint(), terrain_fp);
        assert_eq!(stamped.state_fingerprint(), stamped_state);
        stamped
            .clear_blocker_rect(cell(0, 0), cell(0, 0))
            .map_err(|e| e.to_string())?;
        assert!(stamped.zones_dirty());
        assert_eq!(stamped.terrain_fingerprint(), terrain_fp);
        assert_eq!(stamped.state_fingerprint(), state_fp);
        Ok(())
    }

    #[test]
    fn path_grid_canonical_bytes_and_snapshot_roundtrip() -> Result<(), String> {
        let mut grid = grid_of(2, 2, vec![Clear, Water, Cliff, Clear])?;
        grid.stamp_blocker_rect(cell(0, 0), cell(0, 0))
            .map_err(|e| e.to_string())?;
        let expected_snapshot = PathGridSnapshot {
            format_version: 1,
            width: 2,
            height: 2,
            terrain: vec![0, 1, 2, 0],
            blockers: vec![1, 0, 0, 0],
            zones_dirty: true,
        };
        assert_eq!(PATH_GRID_SNAPSHOT_FORMAT_VERSION, 1);
        assert_eq!(grid.to_snapshot(), expected_snapshot);
        let json = serde_json::to_string(&expected_snapshot).map_err(|e| e.to_string())?;
        let parsed: PathGridSnapshot = serde_json::from_str(&json).map_err(|e| e.to_string())?;
        assert_eq!(parsed, expected_snapshot);
        let mut restored = PathGrid::from_snapshot(&parsed).map_err(|e| e.to_string())?;
        assert_eq!(restored, grid);
        assert_eq!(restored.to_snapshot(), expected_snapshot);
        assert_eq!(restored.zone_of(cell(0, 0)), None);
        restored.rebuild_zones();
        assert!(!restored.zones_dirty());
        assert_eq!(restored.zone_of(cell(1, 1)), Some(1));
        assert_eq!(restored.zone_of(cell(0, 0)), Some(0));
        assert_eq!(restored.zone_of(cell(1, 0)), Some(0));
        assert_eq!(restored.zone_of(cell(0, 1)), Some(0));
        assert_eq!(restored.zone_count(), Some(1));

        let expected_bytes: Vec<u8> = vec![
            2, 0, 0, 0, // width
            2, 0, 0, 0, // height
            0, 1, 2, 0, // terrain
            1, 0, 0, 0, // blocker cell 0
            0, 0, 0, 0, // blocker cell 1
            0, 0, 0, 0, // blocker cell 2
            0, 0, 0, 0, // blocker cell 3
            1, // zones_dirty
        ];
        assert_eq!(expected_bytes.len(), 29);
        let mut w = CanonicalWriter::new();
        grid.write_canonical(&mut w);
        assert_eq!(w.as_slice(), expected_bytes.as_slice());

        let mut clean_writer = CanonicalWriter::new();
        restored.write_canonical(&mut clean_writer);
        assert_ne!(clean_writer.as_slice(), expected_bytes.as_slice());
        assert_eq!(clean_writer.as_slice().last(), Some(&0_u8));

        let different_grid = grid_of(2, 2, vec![Clear, Clear, Clear, Clear])?;
        let mut different_writer = CanonicalWriter::new();
        different_grid.write_canonical(&mut different_writer);
        assert_ne!(different_writer.as_slice(), expected_bytes.as_slice());

        let no_blocker = grid_of(2, 2, vec![Clear, Water, Cliff, Clear])?;
        let mut no_blocker_writer = CanonicalWriter::new();
        no_blocker.write_canonical(&mut no_blocker_writer);
        assert_ne!(no_blocker_writer.as_slice(), expected_bytes.as_slice());

        let other_dims = grid_of(4, 1, vec![Clear, Water, Cliff, Clear])?;
        let mut other_dims_writer = CanonicalWriter::new();
        other_dims.write_canonical(&mut other_dims_writer);
        assert_ne!(other_dims_writer.as_slice(), expected_bytes.as_slice());

        let current_json = format!(
            "{{\"format_version\":{},\"width\":0,\"height\":0,\"terrain\":[],\"blockers\":[],\"zones_dirty\":false,\"unknown_current\":true}}",
            PATH_GRID_SNAPSHOT_FORMAT_VERSION
        );
        let parsed_current: PathGridSnapshot =
            serde_json::from_str(&current_json).map_err(|e| e.to_string())?;
        assert_eq!(
            parsed_current.format_version,
            PATH_GRID_SNAPSHOT_FORMAT_VERSION
        );
        assert_eq!(
            PathGrid::from_snapshot(&parsed_current).map_err(|e| e.to_string())?,
            PathGrid::empty()
        );

        let next_json = format!(
            "{{\"format_version\":{},\"width\":0,\"height\":0,\"terrain\":[],\"blockers\":[],\"zones_dirty\":false,\"unknown_future\":true}}",
            PATH_GRID_SNAPSHOT_FORMAT_VERSION + 1
        );
        let parsed_next: PathGridSnapshot =
            serde_json::from_str(&next_json).map_err(|e| e.to_string())?;
        assert_eq!(
            parsed_next.format_version,
            PATH_GRID_SNAPSHOT_FORMAT_VERSION + 1
        );
        assert_eq!(
            PathGrid::from_snapshot(&parsed_next),
            Err(PathGridError::InvalidSnapshot)
        );
        Ok(())
    }

    #[test]
    fn path_grid_snapshot_validation_rejects_corruption() -> Result<(), String> {
        let base = PathGridSnapshot {
            format_version: 1,
            width: 2,
            height: 2,
            terrain: vec![0, 1, 2, 0],
            blockers: vec![1, 0, 0, 0],
            zones_dirty: false,
        };
        assert!(PathGrid::from_snapshot(&base).is_ok());
        let assert_invalid = |mutated: &PathGridSnapshot, label: &str| {
            assert_ne!(mutated, &base, "{label} mutation had no effect");
            assert_eq!(
                PathGrid::from_snapshot(mutated),
                Err(PathGridError::InvalidSnapshot),
                "expected InvalidSnapshot for {label}"
            );
        };

        let mut bad_version = base.clone();
        bad_version.format_version += 1;
        assert_invalid(&bad_version, "format_version");

        let wrong_zero_height = PathGridSnapshot {
            format_version: 1,
            width: 0,
            height: 1,
            terrain: Vec::new(),
            blockers: Vec::new(),
            zones_dirty: false,
        };
        assert_invalid(&wrong_zero_height, "width zero height one");

        let wrong_zero_width = PathGridSnapshot {
            format_version: 1,
            width: 1,
            height: 0,
            terrain: Vec::new(),
            blockers: Vec::new(),
            zones_dirty: false,
        };
        assert_invalid(&wrong_zero_width, "width one height zero");

        let width_over = PathGridSnapshot {
            format_version: 1,
            width: MAX_PATH_GRID_DIMENSION + 1,
            height: 0,
            terrain: Vec::new(),
            blockers: Vec::new(),
            zones_dirty: false,
        };
        assert_invalid(&width_over, "width above cap");

        let height_over = PathGridSnapshot {
            format_version: 1,
            width: 0,
            height: MAX_PATH_GRID_DIMENSION + 1,
            terrain: Vec::new(),
            blockers: Vec::new(),
            zones_dirty: false,
        };
        assert_invalid(&height_over, "height above cap");

        let mut terrain_short = base.clone();
        terrain_short.terrain.pop();
        assert_invalid(&terrain_short, "terrain too short");

        let mut terrain_long = base.clone();
        terrain_long.terrain.push(0);
        assert_invalid(&terrain_long, "terrain too long");

        let mut blockers_short = base.clone();
        blockers_short.blockers.pop();
        assert_invalid(&blockers_short, "blockers too short");

        let mut blockers_long = base.clone();
        blockers_long.blockers.push(0);
        assert_invalid(&blockers_long, "blockers too long");

        let mut bad_code_4 = base.clone();
        bad_code_4.terrain[0] = 4;
        assert_invalid(&bad_code_4, "terrain code four");

        let mut bad_code_255 = base.clone();
        bad_code_255.terrain[0] = 255;
        assert_invalid(&bad_code_255, "terrain code 255");

        let too_tall_for_cap = PathGridSnapshot {
            format_version: 1,
            width: MAX_PATH_GRID_DIMENSION,
            height: MAX_PATH_GRID_DIMENSION + 1,
            terrain: Vec::new(),
            blockers: Vec::new(),
            zones_dirty: false,
        };
        assert_invalid(&too_tall_for_cap, "dimension product above cap");

        let zero_with_terrain = PathGridSnapshot {
            format_version: 1,
            width: 0,
            height: 0,
            terrain: vec![0],
            blockers: Vec::new(),
            zones_dirty: false,
        };
        assert_invalid(&zero_with_terrain, "zero grid with terrain");

        let zero_with_blockers = PathGridSnapshot {
            format_version: 1,
            width: 0,
            height: 0,
            terrain: Vec::new(),
            blockers: vec![0],
            zones_dirty: false,
        };
        assert_invalid(&zero_with_blockers, "zero grid with blockers");

        let empty_snap = PathGridSnapshot {
            format_version: PATH_GRID_SNAPSHOT_FORMAT_VERSION,
            width: 0,
            height: 0,
            terrain: Vec::new(),
            blockers: Vec::new(),
            zones_dirty: false,
        };
        let restored_empty = PathGrid::from_snapshot(&empty_snap).map_err(|e| e.to_string())?;
        assert_eq!(restored_empty, PathGrid::empty());
        assert_eq!(restored_empty.to_snapshot(), empty_snap);

        let mut dirty_snap = base.clone();
        dirty_snap.zones_dirty = true;
        assert_ne!(dirty_snap, base);
        let mut restored_dirty = PathGrid::from_snapshot(&dirty_snap).map_err(|e| e.to_string())?;
        assert!(restored_dirty.zones_dirty());
        assert_eq!(restored_dirty.zone_of(cell(1, 1)), None);
        restored_dirty.rebuild_zones();
        assert!(!restored_dirty.zones_dirty());
        assert_eq!(restored_dirty.zone_of(cell(1, 1)), Some(1));

        let max_snap = PathGridSnapshot {
            format_version: 1,
            width: MAX_PATH_GRID_DIMENSION,
            height: MAX_PATH_GRID_DIMENSION,
            terrain: vec![0_u8; MAX_PATH_GRID_CELLS],
            blockers: vec![0_u32; MAX_PATH_GRID_CELLS],
            zones_dirty: false,
        };
        let restored_max = PathGrid::from_snapshot(&max_snap).map_err(|e| e.to_string())?;
        assert_eq!(restored_max.cell_count(), MAX_PATH_GRID_CELLS);
        assert_eq!(restored_max.zone_of(cell(0, 0)), Some(1));
        assert_eq!(restored_max.zone_of(cell(511, 511)), Some(1));
        assert_eq!(restored_max.to_snapshot(), max_snap);

        let restored_base = PathGrid::from_snapshot(&base).map_err(|e| e.to_string())?;
        assert_eq!(restored_base.to_snapshot(), base);
        Ok(())
    }

    #[test]
    fn path_cell_center_roundtrips_world_bounds_and_clamps() {
        assert_eq!(PATHFIND_HALF_CELL_RAW, 327_680);

        let origin = path_cell_center(cell(0, 0));
        assert_eq!(origin.x.to_raw(), 327_680);
        assert_eq!(origin.y.to_raw(), 327_680);
        assert_eq!(path_cell_of(origin), cell(0, 0));

        let neg = path_cell_center(cell(-1, -1));
        assert_eq!(neg.x.to_raw(), -327_680);
        assert_eq!(neg.y.to_raw(), -327_680);
        assert_eq!(path_cell_of(neg), cell(-1, -1));

        let min_cell = cell(MIN_WORLD_PATH_CELL, MIN_WORLD_PATH_CELL);
        let min_center = path_cell_center(min_cell);
        assert_eq!(min_center.x.to_raw(), -2_147_287_040);
        assert_eq!(min_center.y.to_raw(), -2_147_287_040);
        assert_eq!(path_cell_of(min_center), min_cell);

        let max_cell = cell(MAX_WORLD_PATH_CELL, MAX_WORLD_PATH_CELL);
        let max_center = path_cell_center(max_cell);
        assert_eq!(max_center.x.to_raw(), 2_147_287_040);
        assert_eq!(max_center.y.to_raw(), 2_147_287_040);
        assert_eq!(path_cell_of(max_center), max_cell);

        for coord in MIN_WORLD_PATH_CELL..=MAX_WORLD_PATH_CELL {
            let c = cell(coord, coord);
            assert_eq!(path_cell_of(path_cell_center(c)), c, "coord={coord}");
        }

        let clamped_near = path_cell_center(cell(MIN_WORLD_PATH_CELL - 1, MAX_WORLD_PATH_CELL + 1));
        assert_eq!(clamped_near.x.to_raw(), i32::MIN);
        assert_eq!(clamped_near.y.to_raw(), i32::MAX);

        let clamped_extreme = path_cell_center(cell(i32::MIN, i32::MAX));
        assert_eq!(clamped_extreme.x.to_raw(), i32::MIN);
        assert_eq!(clamped_extreme.y.to_raw(), i32::MAX);
    }
}
