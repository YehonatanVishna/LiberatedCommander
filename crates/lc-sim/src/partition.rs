// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic 40-unit spatial partition grid keyed by `PartitionCell`.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use lc_math::{CanonicalWriter, Fixed, FixedVec2};
use serde::{Deserialize, Serialize};

use crate::entity::{EntityId, MAX_ENTITY_SLOTS};

/// 40 world units in Q16.16: 40 * 65_536 = 2_621_440.
pub const PARTITION_CELL_SIZE_RAW: i32 = 40 * Fixed::SCALE;
pub const PARTITION_CELL_SIZE: Fixed = Fixed::from_raw(PARTITION_CELL_SIZE_RAW);
/// Exact representable cell coordinate bounds for any `FixedVec2` input.
pub const MIN_PARTITION_CELL: i32 = -820;
pub const MAX_PARTITION_CELL: i32 = 819;
pub const PARTITION_GRID_SNAPSHOT_FORMAT_VERSION: u32 = 1;

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartitionCell {
    pub x: i32,
    pub y: i32,
}

pub fn partition_cell_of(position: FixedVec2) -> PartitionCell {
    let divisor = i64::from(PARTITION_CELL_SIZE_RAW);
    let qx = i64::from(position.x.to_raw()).div_euclid(divisor);
    let qy = i64::from(position.y.to_raw()).div_euclid(divisor);
    let x = i32::try_from(qx).unwrap_or(if qx < 0 {
        MIN_PARTITION_CELL
    } else {
        MAX_PARTITION_CELL
    });
    let y = i32::try_from(qy).unwrap_or(if qy < 0 {
        MIN_PARTITION_CELL
    } else {
        MAX_PARTITION_CELL
    });
    PartitionCell { x, y }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartitionCellSnapshot {
    pub x: i32,
    pub y: i32,
    pub entities: Vec<EntityId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartitionGridSnapshot {
    pub format_version: u32,
    pub cells: Vec<PartitionCellSnapshot>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PartitionError {
    DuplicateEntity,
    CapacityExceeded,
    InvalidEntityId,
    InvalidSnapshot,
}

impl std::fmt::Display for PartitionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DuplicateEntity => write!(f, "entity already present in partition grid"),
            Self::CapacityExceeded => write!(f, "partition grid capacity exceeded"),
            Self::InvalidEntityId => write!(f, "invalid entity id for partition grid"),
            Self::InvalidSnapshot => write!(f, "invalid partition grid snapshot"),
        }
    }
}

impl std::error::Error for PartitionError {}

/// Spatial membership grid: sorted cells plus a derived inverse entity-to-cell index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartitionGrid {
    cells: BTreeMap<PartitionCell, Vec<EntityId>>,
    locations: BTreeMap<EntityId, PartitionCell>,
}

impl Default for PartitionGrid {
    fn default() -> Self {
        Self::new()
    }
}

impl PartitionGrid {
    pub fn new() -> Self {
        Self {
            cells: BTreeMap::new(),
            locations: BTreeMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.locations.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn cell_count(&self) -> usize {
        self.cells.len()
    }

    pub fn contains(&self, id: EntityId) -> bool {
        self.locations.contains_key(&id)
    }

    pub fn cell_of(&self, id: EntityId) -> Option<PartitionCell> {
        self.locations.get(&id).copied()
    }

    fn is_valid_entity_id(id: EntityId) -> bool {
        let max_slots = u32::try_from(MAX_ENTITY_SLOTS).unwrap_or(u32::MAX);
        id.slot() < max_slots && id.generation() != 0
    }

    pub fn insert(&mut self, id: EntityId, position: FixedVec2) -> Result<(), PartitionError> {
        if !Self::is_valid_entity_id(id) {
            return Err(PartitionError::InvalidEntityId);
        }
        if self.locations.contains_key(&id) {
            return Err(PartitionError::DuplicateEntity);
        }
        if self.locations.len() >= MAX_ENTITY_SLOTS {
            return Err(PartitionError::CapacityExceeded);
        }
        let cell = partition_cell_of(position);
        match self.cells.entry(cell) {
            Entry::Occupied(mut occupied) => {
                let entities = occupied.get_mut();
                match entities.binary_search(&id) {
                    Ok(_) => return Err(PartitionError::DuplicateEntity),
                    Err(pos) => entities.insert(pos, id),
                }
            }
            Entry::Vacant(vacant) => {
                vacant.insert(vec![id]);
            }
        }
        self.locations.insert(id, cell);
        Ok(())
    }

    pub fn remove(&mut self, id: EntityId) -> bool {
        let Some(cell) = self.locations.get(&id).copied() else {
            return false;
        };
        let became_empty = match self.cells.get_mut(&cell) {
            Some(entities) => match entities.binary_search(&id) {
                Ok(pos) => {
                    entities.remove(pos);
                    entities.is_empty()
                }
                Err(_) => return false,
            },
            None => return false,
        };
        if became_empty {
            self.cells.remove(&cell);
        }
        self.locations.remove(&id);
        true
    }

    pub fn move_entity(&mut self, id: EntityId, new_position: FixedVec2) -> bool {
        let Some(old_cell) = self.locations.get(&id).copied() else {
            return false;
        };
        let new_cell = partition_cell_of(new_position);
        if new_cell == old_cell {
            return true;
        }
        let old_contains = self
            .cells
            .get(&old_cell)
            .is_some_and(|entities| entities.binary_search(&id).is_ok());
        if !old_contains {
            return false;
        }
        let new_conflict = self
            .cells
            .get(&new_cell)
            .is_some_and(|entities| entities.binary_search(&id).is_ok());
        if new_conflict {
            return false;
        }
        let old_empty = match self.cells.get_mut(&old_cell) {
            Some(entities) => match entities.binary_search(&id) {
                Ok(pos) => {
                    entities.remove(pos);
                    entities.is_empty()
                }
                Err(_) => return false,
            },
            None => return false,
        };
        if old_empty {
            self.cells.remove(&old_cell);
        }
        match self.cells.entry(new_cell) {
            Entry::Occupied(mut occupied) => {
                let entities = occupied.get_mut();
                match entities.binary_search(&id) {
                    Ok(_) => return false,
                    Err(pos) => entities.insert(pos, id),
                }
            }
            Entry::Vacant(vacant) => {
                vacant.insert(vec![id]);
            }
        }
        self.locations.insert(id, new_cell);
        true
    }

    pub fn entities_in_cell(&self, cell: PartitionCell) -> &[EntityId] {
        match self.cells.get(&cell) {
            Some(entities) => entities.as_slice(),
            None => &[],
        }
    }

    pub fn query_cells(&self, min: PartitionCell, max: PartitionCell) -> Vec<EntityId> {
        if min.x > max.x || min.y > max.y {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (cell, entities) in self.cells.range(min..=max) {
            if (min.y..=max.y).contains(&cell.y) {
                out.extend_from_slice(entities);
            }
        }
        out.sort();
        out
    }

    pub fn to_snapshot(&self) -> PartitionGridSnapshot {
        PartitionGridSnapshot {
            format_version: PARTITION_GRID_SNAPSHOT_FORMAT_VERSION,
            cells: self
                .cells
                .iter()
                .map(|(cell, entities)| PartitionCellSnapshot {
                    x: cell.x,
                    y: cell.y,
                    entities: entities.clone(),
                })
                .collect(),
        }
    }

    pub fn from_snapshot(snap: &PartitionGridSnapshot) -> Result<Self, PartitionError> {
        if snap.format_version != PARTITION_GRID_SNAPSHOT_FORMAT_VERSION {
            return Err(PartitionError::InvalidSnapshot);
        }
        if snap.cells.len() > MAX_ENTITY_SLOTS {
            return Err(PartitionError::InvalidSnapshot);
        }
        let mut cells = BTreeMap::new();
        let mut locations = BTreeMap::new();
        let mut prev_cell: Option<PartitionCell> = None;
        let mut total_entities: usize = 0;
        for cell_snap in &snap.cells {
            if !(MIN_PARTITION_CELL..=MAX_PARTITION_CELL).contains(&cell_snap.x)
                || !(MIN_PARTITION_CELL..=MAX_PARTITION_CELL).contains(&cell_snap.y)
            {
                return Err(PartitionError::InvalidSnapshot);
            }
            let cell = PartitionCell {
                x: cell_snap.x,
                y: cell_snap.y,
            };
            if prev_cell.is_some_and(|prev| cell <= prev) {
                return Err(PartitionError::InvalidSnapshot);
            }
            prev_cell = Some(cell);
            if cell_snap.entities.is_empty() {
                return Err(PartitionError::InvalidSnapshot);
            }
            let mut prev_id: Option<EntityId> = None;
            for &id in &cell_snap.entities {
                if !Self::is_valid_entity_id(id) {
                    return Err(PartitionError::InvalidSnapshot);
                }
                if prev_id.is_some_and(|prev| prev >= id) {
                    return Err(PartitionError::InvalidSnapshot);
                }
                prev_id = Some(id);
            }
            total_entities = total_entities
                .checked_add(cell_snap.entities.len())
                .ok_or(PartitionError::InvalidSnapshot)?;
            if total_entities > MAX_ENTITY_SLOTS {
                return Err(PartitionError::InvalidSnapshot);
            }
            for &id in &cell_snap.entities {
                if locations.insert(id, cell).is_some() {
                    return Err(PartitionError::InvalidSnapshot);
                }
            }
            cells.insert(cell, cell_snap.entities.clone());
        }
        Ok(Self { cells, locations })
    }

    pub fn write_canonical(&self, w: &mut CanonicalWriter) {
        w.write_u32(u32::try_from(self.cells.len()).unwrap_or(u32::MAX));
        for (cell, entities) in &self.cells {
            w.write_i32(cell.x);
            w.write_i32(cell.y);
            w.write_u32(u32::try_from(entities.len()).unwrap_or(u32::MAX));
            for &id in entities {
                w.write_u32(id.slot());
                w.write_u32(id.generation());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell_position(cx: i32, cy: i32) -> Result<FixedVec2, String> {
        let x = cx
            .checked_mul(PARTITION_CELL_SIZE_RAW)
            .ok_or_else(|| "cell x overflow".to_string())?;
        let y = cy
            .checked_mul(PARTITION_CELL_SIZE_RAW)
            .ok_or_else(|| "cell y overflow".to_string())?;
        Ok(FixedVec2::new(Fixed::from_raw(x), Fixed::from_raw(y)))
    }

    fn cell_snapshot(x: i32, y: i32, entities: Vec<EntityId>) -> PartitionCellSnapshot {
        PartitionCellSnapshot { x, y, entities }
    }

    #[test]
    fn partition_cell_floor_boundaries_and_bounds() {
        assert_eq!(PARTITION_CELL_SIZE_RAW, 2_621_440);
        assert_eq!(PARTITION_CELL_SIZE.to_raw(), 2_621_440);
        assert_eq!(Fixed::from_int(40).to_raw(), 2_621_440);
        assert_eq!(MIN_PARTITION_CELL, -820);
        assert_eq!(MAX_PARTITION_CELL, 819);
        let cell = |x: i32, y: i32| {
            partition_cell_of(FixedVec2::new(Fixed::from_raw(x), Fixed::from_raw(y)))
        };
        let cases = [
            (0, 0, 0, 0),
            (2_621_439, 0, 0, 0),
            (2_621_440, 0, 1, 0),
            (-1, 0, -1, 0),
            (-2_621_440, 0, -1, 0),
            (-2_621_441, 0, -2, 0),
            (0, 2_621_439, 0, 0),
            (0, 2_621_440, 0, 1),
            (0, -1, 0, -1),
            (0, -2_621_440, 0, -1),
            (0, -2_621_441, 0, -2),
        ];
        for (x_raw, y_raw, expected_x, expected_y) in cases {
            assert_eq!(
                cell(x_raw, y_raw),
                PartitionCell {
                    x: expected_x,
                    y: expected_y,
                },
                "raw=({x_raw},{y_raw})"
            );
        }
        assert_eq!(
            partition_cell_of(FixedVec2::new(
                Fixed::from_raw(2_621_440),
                Fixed::from_raw(-2_621_441),
            )),
            PartitionCell { x: 1, y: -2 }
        );
        assert_eq!(
            partition_cell_of(FixedVec2::new(
                Fixed::from_raw(-2_621_441),
                Fixed::from_raw(2_621_440),
            )),
            PartitionCell { x: -2, y: 1 }
        );
        assert_eq!(
            partition_cell_of(FixedVec2::new(
                Fixed::from_raw(i32::MAX),
                Fixed::from_raw(i32::MAX)
            )),
            PartitionCell { x: 819, y: 819 }
        );
        assert_eq!(
            partition_cell_of(FixedVec2::new(
                Fixed::from_raw(i32::MIN),
                Fixed::from_raw(i32::MIN)
            )),
            PartitionCell { x: -820, y: -820 }
        );
        assert!(PartitionCell { x: -1, y: 5 } < PartitionCell { x: 0, y: -5 });
    }

    #[test]
    fn partition_grid_insert_remove_move_and_sorted_queries() -> Result<(), String> {
        let mut grid = PartitionGrid::new();
        assert_eq!(grid.len(), 0);
        assert!(grid.is_empty());
        assert_eq!(grid.cell_count(), 0);
        assert!(!grid.contains(EntityId::new(0, 1)));
        assert_eq!(grid.cell_of(EntityId::new(0, 1)), None);
        assert!(
            grid.entities_in_cell(PartitionCell { x: 0, y: 0 })
                .is_empty()
        );

        let cell0 = PartitionCell { x: 0, y: 0 };
        let cell_right = PartitionCell { x: 1, y: 0 };
        let cell_neg = PartitionCell { x: -1, y: -1 };
        let zero_pos = FixedVec2::ZERO;
        let cell0_pos = FixedVec2::new(Fixed::from_raw(1), Fixed::from_raw(1));
        let right_pos = cell_position(1, 0)?;
        let neg_pos = cell_position(-1, -1)?;
        let inserts = [
            (EntityId::new(2, 1), zero_pos),
            (EntityId::new(0, 2), zero_pos),
            (EntityId::new(1, 3), cell0_pos),
            (EntityId::new(0, 1), zero_pos),
            (EntityId::new(5, 1), right_pos),
            (EntityId::new(3, 2), neg_pos),
        ];
        for (id, pos) in inserts {
            grid.insert(id, pos).map_err(|e| e.to_string())?;
        }
        assert_eq!(grid.len(), 6);
        assert_eq!(grid.cell_count(), 3);
        assert!(!grid.is_empty());
        assert!(grid.contains(EntityId::new(0, 1)));
        assert_eq!(grid.cell_of(EntityId::new(0, 1)), Some(cell0));
        assert_eq!(grid.cell_of(EntityId::new(0, 2)), Some(cell0));
        assert_eq!(grid.cell_of(EntityId::new(5, 1)), Some(cell_right));
        assert_eq!(grid.cell_of(EntityId::new(3, 2)), Some(cell_neg));
        assert_eq!(
            grid.entities_in_cell(cell0),
            &[
                EntityId::new(0, 1),
                EntityId::new(0, 2),
                EntityId::new(1, 3),
                EntityId::new(2, 1),
            ][..]
        );
        assert_eq!(
            grid.entities_in_cell(cell_right),
            &[EntityId::new(5, 1)][..]
        );
        assert_eq!(grid.entities_in_cell(cell_neg), &[EntityId::new(3, 2)][..]);

        let before_dup = grid.to_snapshot();
        assert_eq!(
            grid.insert(EntityId::new(0, 1), neg_pos),
            Err(PartitionError::DuplicateEntity)
        );
        assert_eq!(grid.to_snapshot(), before_dup);

        let max_slots_u32 = u32::try_from(MAX_ENTITY_SLOTS)
            .map_err(|_| "MAX_ENTITY_SLOTS must fit u32".to_string())?;
        for invalid in [EntityId::new(max_slots_u32, 1), EntityId::new(0, 0)] {
            let before = grid.to_snapshot();
            assert_eq!(
                grid.insert(invalid, zero_pos),
                Err(PartitionError::InvalidEntityId)
            );
            assert_eq!(grid.to_snapshot(), before);
        }

        let before_move = grid.to_snapshot();
        assert!(!grid.move_entity(EntityId::new(9, 1), zero_pos));
        assert_eq!(grid.to_snapshot(), before_move);
        assert!(grid.move_entity(
            EntityId::new(1, 3),
            FixedVec2::new(Fixed::from_raw(39), Fixed::from_raw(39))
        ));
        assert_eq!(grid.to_snapshot(), before_move);
        assert_eq!(grid.cell_of(EntityId::new(1, 3)), Some(cell0));

        assert!(grid.move_entity(EntityId::new(3, 2), zero_pos));
        assert_eq!(grid.cell_of(EntityId::new(3, 2)), Some(cell0));
        assert_eq!(grid.cell_count(), 2);
        assert!(grid.entities_in_cell(cell_neg).is_empty());
        assert_eq!(
            grid.entities_in_cell(cell0),
            &[
                EntityId::new(0, 1),
                EntityId::new(0, 2),
                EntityId::new(1, 3),
                EntityId::new(2, 1),
                EntityId::new(3, 2),
            ][..]
        );

        let cell_far = PartitionCell { x: 2, y: 0 };
        let far_pos = cell_position(2, 0)?;
        assert_eq!(grid.cell_count(), 2);
        assert!(grid.move_entity(EntityId::new(5, 1), far_pos));
        assert_eq!(grid.cell_count(), 2);
        assert_eq!(grid.cell_of(EntityId::new(5, 1)), Some(cell_far));
        assert!(grid.entities_in_cell(cell_right).is_empty());
        assert_eq!(grid.entities_in_cell(cell_far), &[EntityId::new(5, 1)][..]);
        assert!(grid.move_entity(EntityId::new(5, 1), right_pos));
        assert_eq!(grid.cell_of(EntityId::new(5, 1)), Some(cell_right));
        assert_eq!(grid.cell_count(), 2);
        assert!(grid.entities_in_cell(cell_far).is_empty());

        let before_remove_absent = grid.to_snapshot();
        assert!(!grid.remove(EntityId::new(9, 1)));
        assert_eq!(grid.to_snapshot(), before_remove_absent);
        assert!(grid.remove(EntityId::new(1, 3)));
        assert!(!grid.contains(EntityId::new(1, 3)));
        assert_eq!(grid.cell_of(EntityId::new(1, 3)), None);
        assert_eq!(grid.cell_count(), 2);
        assert_eq!(
            grid.entities_in_cell(cell0),
            &[
                EntityId::new(0, 1),
                EntityId::new(0, 2),
                EntityId::new(2, 1),
                EntityId::new(3, 2),
            ][..]
        );
        assert!(grid.remove(EntityId::new(5, 1)));
        assert_eq!(grid.cell_count(), 1);
        assert!(grid.entities_in_cell(cell_right).is_empty());
        grid.insert(EntityId::new(5, 1), right_pos)
            .map_err(|e| e.to_string())?;
        assert_eq!(grid.cell_count(), 2);
        assert_eq!(
            grid.entities_in_cell(cell_right),
            &[EntityId::new(5, 1)][..]
        );
        grid.insert(EntityId::new(1, 3), cell0_pos)
            .map_err(|e| e.to_string())?;
        assert_eq!(
            grid.entities_in_cell(cell0),
            &[
                EntityId::new(0, 1),
                EntityId::new(0, 2),
                EntityId::new(1, 3),
                EntityId::new(2, 1),
                EntityId::new(3, 2),
            ][..]
        );
        Ok(())
    }

    #[test]
    fn partition_grid_query_cells_sorted_and_bounded() -> Result<(), String> {
        let mut grid = PartitionGrid::new();
        let entries = [
            (EntityId::new(6, 1), (-1, -1)),
            (EntityId::new(9, 1), (2, 2)),
            (EntityId::new(5, 1), (0, 0)),
            (EntityId::new(3, 1), (0, 1)),
            (EntityId::new(8, 1), (0, 5)),
            (EntityId::new(1, 1), (-1, -1)),
            (EntityId::new(7, 1), (1, 1)),
            (EntityId::new(4, 1), (1, 0)),
            (EntityId::new(0, 1), (0, 0)),
            (EntityId::new(2, 1), (0, 1)),
        ];
        for (id, (cx, cy)) in entries {
            let position = cell_position(cx, cy)?;
            grid.insert(id, position).map_err(|e| e.to_string())?;
        }
        let min = PartitionCell { x: 0, y: 0 };
        let max = PartitionCell { x: 1, y: 1 };
        let result = grid.query_cells(min, max);
        let expected = vec![
            EntityId::new(0, 1),
            EntityId::new(2, 1),
            EntityId::new(3, 1),
            EntityId::new(4, 1),
            EntityId::new(5, 1),
            EntityId::new(7, 1),
        ];
        assert_eq!(result, expected);
        let mut sorted = result.clone();
        sorted.sort();
        assert_eq!(result, sorted);
        assert!(result.windows(2).all(|pair| pair[0] < pair[1]));
        let single_cell =
            grid.query_cells(PartitionCell { x: 0, y: 1 }, PartitionCell { x: 0, y: 1 });
        assert_eq!(single_cell, vec![EntityId::new(2, 1), EntityId::new(3, 1)]);
        let inverted_x =
            grid.query_cells(PartitionCell { x: 1, y: 0 }, PartitionCell { x: 0, y: 1 });
        assert!(inverted_x.is_empty());
        let inverted_y =
            grid.query_cells(PartitionCell { x: 0, y: 2 }, PartitionCell { x: 2, y: 0 });
        assert!(inverted_y.is_empty());
        let inverted_both =
            grid.query_cells(PartitionCell { x: 1, y: 1 }, PartitionCell { x: 0, y: 0 });
        assert!(inverted_both.is_empty());
        let empty_grid = PartitionGrid::new();
        let empty_result =
            empty_grid.query_cells(PartitionCell { x: -1, y: -1 }, PartitionCell { x: 1, y: 1 });
        assert!(empty_result.is_empty());
        let no_cells_result = grid.query_cells(
            PartitionCell { x: 10, y: 10 },
            PartitionCell { x: 11, y: 11 },
        );
        assert!(no_cells_result.is_empty());
        let all = grid.query_cells(
            PartitionCell {
                x: MIN_PARTITION_CELL,
                y: MIN_PARTITION_CELL,
            },
            PartitionCell {
                x: MAX_PARTITION_CELL,
                y: MAX_PARTITION_CELL,
            },
        );
        let expected_all: Vec<EntityId> = (0..10_u32).map(|slot| EntityId::new(slot, 1)).collect();
        assert_eq!(all, expected_all);
        assert!(
            grid.entities_in_cell(PartitionCell { x: 3, y: 3 })
                .is_empty()
        );
        assert_eq!(
            grid.entities_in_cell(PartitionCell { x: 0, y: 0 }),
            &[EntityId::new(0, 1), EntityId::new(5, 1)][..]
        );
        Ok(())
    }

    #[test]
    fn partition_grid_canonical_bytes_match_layout() -> Result<(), String> {
        let mut grid = PartitionGrid::new();
        grid.insert(EntityId::new(1, 1), cell_position(-1, -1)?)
            .map_err(|e| e.to_string())?;
        grid.insert(EntityId::new(2, 1), FixedVec2::ZERO)
            .map_err(|e| e.to_string())?;
        grid.insert(EntityId::new(0, 1), FixedVec2::ZERO)
            .map_err(|e| e.to_string())?;
        let expected_bytes: Vec<u8> = vec![
            2, 0, 0, 0, // cell count
            255, 255, 255, 255, // x = -1
            255, 255, 255, 255, // y = -1
            1, 0, 0, 0, // entity count
            1, 0, 0, 0, // slot 1
            1, 0, 0, 0, // generation 1
            0, 0, 0, 0, // x = 0
            0, 0, 0, 0, // y = 0
            2, 0, 0, 0, // entity count
            0, 0, 0, 0, // slot 0
            1, 0, 0, 0, // generation 1
            2, 0, 0, 0, // slot 2
            1, 0, 0, 0, // generation 1
        ];
        assert_eq!(expected_bytes.len(), 52);
        let mut w = CanonicalWriter::new();
        grid.write_canonical(&mut w);
        assert_eq!(w.as_slice(), expected_bytes.as_slice());
        let expected_snapshot = PartitionGridSnapshot {
            format_version: PARTITION_GRID_SNAPSHOT_FORMAT_VERSION,
            cells: vec![
                cell_snapshot(-1, -1, vec![EntityId::new(1, 1)]),
                cell_snapshot(0, 0, vec![EntityId::new(0, 1), EntityId::new(2, 1)]),
            ],
        };
        assert_eq!(grid.to_snapshot(), expected_snapshot);
        let json = serde_json::to_string(&expected_snapshot).map_err(|e| e.to_string())?;
        let parsed: PartitionGridSnapshot =
            serde_json::from_str(&json).map_err(|e| e.to_string())?;
        assert_eq!(parsed, expected_snapshot);
        assert_eq!(PartitionGrid::from_snapshot(&parsed), Ok(grid.clone()));

        let mut moved = grid.clone();
        assert!(moved.move_entity(EntityId::new(1, 1), FixedVec2::ZERO));
        let mut moved_w = CanonicalWriter::new();
        moved.write_canonical(&mut moved_w);
        assert_ne!(moved_w.as_slice(), expected_bytes.as_slice());

        let mut inserted = grid.clone();
        let insert_result = inserted.insert(EntityId::new(3, 1), FixedVec2::ZERO);
        insert_result.map_err(|e| e.to_string())?;
        let mut inserted_w = CanonicalWriter::new();
        inserted.write_canonical(&mut inserted_w);
        assert_ne!(inserted_w.as_slice(), expected_bytes.as_slice());
        Ok(())
    }

    #[test]
    fn partition_grid_snapshot_validation_rejects_corruption() -> Result<(), String> {
        let base = PartitionGridSnapshot {
            format_version: PARTITION_GRID_SNAPSHOT_FORMAT_VERSION,
            cells: vec![
                cell_snapshot(-1, -1, vec![EntityId::new(1, 1)]),
                cell_snapshot(0, 0, vec![EntityId::new(0, 1), EntityId::new(2, 1)]),
            ],
        };
        assert!(PartitionGrid::from_snapshot(&base).is_ok());
        let assert_invalid = |mutated: &PartitionGridSnapshot, label: &str| {
            assert_ne!(mutated, &base, "{label} mutation had no effect");
            assert_eq!(
                PartitionGrid::from_snapshot(mutated),
                Err(PartitionError::InvalidSnapshot),
                "expected InvalidSnapshot for {label}"
            );
        };

        let mut bad_version = base.clone();
        bad_version.format_version += 1;
        assert_invalid(&bad_version, "format_version");

        let mut swapped = base.clone();
        swapped.cells.swap(0, 1);
        assert_invalid(&swapped, "cells unsorted");

        let zero_cell = match base.cells.get(1) {
            Some(cell) => cell.clone(),
            None => return Err("base snapshot missing cell 1".to_string()),
        };
        let mut duplicate_cell = base.clone();
        duplicate_cell.cells = vec![zero_cell.clone(), zero_cell];
        assert_invalid(&duplicate_cell, "duplicate cell coordinates");

        let mut empty_cell = base.clone();
        let Some(cell) = empty_cell.cells.get_mut(0) else {
            return Err("base snapshot missing cell 0".to_string());
        };
        cell.entities.clear();
        assert_invalid(&empty_cell, "empty cell");

        let mut descending = base.clone();
        let Some(cell) = descending.cells.get_mut(1) else {
            return Err("base snapshot missing cell 1".to_string());
        };
        cell.entities.reverse();
        assert_invalid(&descending, "entities descending in cell");

        let mut duplicate_in_cell = base.clone();
        let Some(cell) = duplicate_in_cell.cells.get_mut(1) else {
            return Err("base snapshot missing cell 1".to_string());
        };
        cell.entities = vec![EntityId::new(0, 1), EntityId::new(0, 1)];
        assert_invalid(&duplicate_in_cell, "duplicate entity inside cell");

        let mut duplicate_across = base.clone();
        let Some(cell) = duplicate_across.cells.get_mut(1) else {
            return Err("base snapshot missing cell 1".to_string());
        };
        cell.entities = vec![EntityId::new(0, 1), EntityId::new(1, 1)];
        assert_invalid(&duplicate_across, "duplicate entity across cells");

        let x_over = MAX_PARTITION_CELL + 1;
        let x_under = MIN_PARTITION_CELL - 1;
        for (label, x, y) in [
            ("x over max", x_over, 0),
            ("x under min", x_under, 0),
            ("y over max", 0, x_over),
            ("y under min", 0, x_under),
        ] {
            let mut out_of_range = base.clone();
            let Some(cell) = out_of_range.cells.get_mut(1) else {
                return Err("base snapshot missing cell 1".to_string());
            };
            cell.x = x;
            cell.y = y;
            assert_invalid(&out_of_range, label);
        }

        let invalid_slot = u32::try_from(MAX_ENTITY_SLOTS)
            .map_err(|_| "MAX_ENTITY_SLOTS must fit u32".to_string())?;
        let mut bad_slot = base.clone();
        let Some(cell) = bad_slot.cells.get_mut(1) else {
            return Err("base snapshot missing cell 1".to_string());
        };
        cell.entities = vec![EntityId::new(invalid_slot, 1)];
        assert_invalid(&bad_slot, "entity slot out of range");

        let mut zero_generation = base.clone();
        let Some(cell) = zero_generation.cells.get_mut(0) else {
            return Err("base snapshot missing cell 0".to_string());
        };
        cell.entities = vec![EntityId::new(1, 0)];
        assert_invalid(&zero_generation, "entity generation zero");

        let mut over_total_entities = Vec::with_capacity(MAX_ENTITY_SLOTS + 1);
        for i in 0..=MAX_ENTITY_SLOTS {
            let base_generation =
                u32::try_from(i).map_err(|_| "generation must fit u32".to_string())?;
            let generation = base_generation + 1;
            over_total_entities.push(EntityId::new(0, generation));
        }
        let total_cap = PartitionGridSnapshot {
            format_version: PARTITION_GRID_SNAPSHOT_FORMAT_VERSION,
            cells: vec![cell_snapshot(0, 0, over_total_entities)],
        };
        assert_ne!(total_cap, base);
        assert_eq!(
            PartitionGrid::from_snapshot(&total_cap),
            Err(PartitionError::InvalidSnapshot)
        );

        let mut over_cells = Vec::with_capacity(MAX_ENTITY_SLOTS + 1);
        let mut generation_counter: u32 = 1;
        'outer: for x in MIN_PARTITION_CELL..=MAX_PARTITION_CELL {
            for y in MIN_PARTITION_CELL..=MAX_PARTITION_CELL {
                if over_cells.len() > MAX_ENTITY_SLOTS {
                    break 'outer;
                }
                let entity_id = EntityId::new(0, generation_counter);
                over_cells.push(cell_snapshot(x, y, vec![entity_id]));
                generation_counter = generation_counter
                    .checked_add(1)
                    .ok_or_else(|| "generation counter overflow".to_string())?;
            }
        }
        let cell_cap = PartitionGridSnapshot {
            format_version: PARTITION_GRID_SNAPSHOT_FORMAT_VERSION,
            cells: over_cells,
        };
        assert_eq!(cell_cap.cells.len(), MAX_ENTITY_SLOTS + 1);
        assert_ne!(cell_cap, base);
        assert_eq!(
            PartitionGrid::from_snapshot(&cell_cap),
            Err(PartitionError::InvalidSnapshot)
        );

        let empty = PartitionGridSnapshot {
            format_version: PARTITION_GRID_SNAPSHOT_FORMAT_VERSION,
            cells: Vec::new(),
        };
        let restored_empty = PartitionGrid::from_snapshot(&empty).map_err(|e| e.to_string())?;
        assert_eq!(restored_empty, PartitionGrid::new());
        assert_eq!(restored_empty.to_snapshot(), empty);

        let corners = PartitionGridSnapshot {
            format_version: PARTITION_GRID_SNAPSHOT_FORMAT_VERSION,
            cells: vec![
                cell_snapshot(
                    MIN_PARTITION_CELL,
                    MIN_PARTITION_CELL,
                    vec![EntityId::new(0, 1)],
                ),
                cell_snapshot(
                    MIN_PARTITION_CELL,
                    MAX_PARTITION_CELL,
                    vec![EntityId::new(1, 1)],
                ),
                cell_snapshot(
                    MAX_PARTITION_CELL,
                    MIN_PARTITION_CELL,
                    vec![EntityId::new(2, 1)],
                ),
                cell_snapshot(
                    MAX_PARTITION_CELL,
                    MAX_PARTITION_CELL,
                    vec![EntityId::new(3, 1)],
                ),
            ],
        };
        let restored_corners = PartitionGrid::from_snapshot(&corners).map_err(|e| e.to_string())?;
        assert_eq!(restored_corners.cell_count(), 4);
        assert_eq!(restored_corners.to_snapshot(), corners);

        let max_slot =
            u32::try_from(MAX_ENTITY_SLOTS - 1).map_err(|_| "max slot must fit u32".to_string())?;
        let boundary_entities = vec![EntityId::new(0, u32::MAX), EntityId::new(max_slot, 1)];
        let boundary_ids = PartitionGridSnapshot {
            format_version: PARTITION_GRID_SNAPSHOT_FORMAT_VERSION,
            cells: vec![cell_snapshot(0, 0, boundary_entities)],
        };
        let restored_boundary =
            PartitionGrid::from_snapshot(&boundary_ids).map_err(|e| e.to_string())?;
        assert_eq!(restored_boundary.len(), 2);
        assert_eq!(restored_boundary.to_snapshot(), boundary_ids);
        assert_eq!(
            restored_boundary.cell_of(EntityId::new(max_slot, 1)),
            Some(PartitionCell { x: 0, y: 0 })
        );

        let mut exact_ids = Vec::with_capacity(MAX_ENTITY_SLOTS);
        for i in 1..=MAX_ENTITY_SLOTS {
            let generation = u32::try_from(i).map_err(|_| "generation must fit u32".to_string())?;
            exact_ids.push(EntityId::new(0, generation));
        }
        let exact_snapshot = PartitionGridSnapshot {
            format_version: PARTITION_GRID_SNAPSHOT_FORMAT_VERSION,
            cells: vec![cell_snapshot(0, 0, exact_ids)],
        };
        let mut exact_grid =
            PartitionGrid::from_snapshot(&exact_snapshot).map_err(|e| e.to_string())?;
        assert_eq!(exact_grid.len(), MAX_ENTITY_SLOTS);
        assert_eq!(exact_grid.cell_count(), 1);
        assert_eq!(exact_grid.to_snapshot(), exact_snapshot);
        let exact_before = exact_grid.to_snapshot();
        assert_eq!(
            exact_grid.insert(EntityId::new(1, 1), FixedVec2::ZERO),
            Err(PartitionError::CapacityExceeded)
        );
        assert_eq!(exact_grid.to_snapshot(), exact_before);

        let versioned_json = format!(
            "{{\"format_version\":{},\"cells\":[],\"unknown_future\":1}}",
            PARTITION_GRID_SNAPSHOT_FORMAT_VERSION + 1
        );
        let parsed_versioned: PartitionGridSnapshot = serde_json::from_str(&versioned_json)
            .map_err(|e| format!("versioned DTO must ignore unknown fields: {e}"))?;
        assert_eq!(
            parsed_versioned.format_version,
            PARTITION_GRID_SNAPSHOT_FORMAT_VERSION + 1
        );
        assert_eq!(
            PartitionGrid::from_snapshot(&parsed_versioned),
            Err(PartitionError::InvalidSnapshot)
        );

        let current_json = format!(
            "{{\"format_version\":{},\"cells\":[],\"unknown_current\":true}}",
            PARTITION_GRID_SNAPSHOT_FORMAT_VERSION
        );
        let parsed_current: PartitionGridSnapshot = serde_json::from_str(&current_json)
            .map_err(|e| format!("current DTO must ignore unknown fields: {e}"))?;
        assert_eq!(
            PartitionGrid::from_snapshot(&parsed_current).map_err(|e| e.to_string())?,
            PartitionGrid::new()
        );
        Ok(())
    }
}
