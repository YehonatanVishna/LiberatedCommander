// SPDX-License-Identifier: GPL-3.0-or-later
//! Stateless deterministic formation, destination-adjustment, and path-tightening helpers.

use crate::path_grid::{PathCell, PathGrid};

/// Legacy `PathfindConstants.h` MAX_ADJUSTMENT_CELL_COUNT = 400 spiral candidates after the center.
pub const MAX_ADJUSTMENT_CELL_COUNT: u32 = 400;
/// Maximum number of input path cells accepted for tightening; longer paths are returned unchanged.
pub const MAX_TIGHTEN_PATH_LEN: usize = 2_048;
/// Maximum forward index lookahead when string-pulling each anchor (cells).
pub const MAX_TIGHTEN_LOOKAHEAD: usize = 32;
/// Maximum number of formation slots that may be requested.
pub const MAX_FORMATION_UNITS: usize = 256;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PathOpsError {
    TooManyUnits,
    ZeroSpacing,
}

impl std::fmt::Display for PathOpsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooManyUnits => write!(f, "formation unit count exceeds maximum"),
            Self::ZeroSpacing => write!(f, "formation spacing must be positive"),
        }
    }
}

impl std::error::Error for PathOpsError {}

/// Quantizes an approach delta to one of the 8 unit cell directions.
/// `(0,0)` falls back to `(1,0)` (East).
fn quantize_direction(approach: PathCell) -> (i64, i64) {
    let ax = i64::from(approach.x).abs();
    let ay = i64::from(approach.y).abs();
    let sx = i64::from(approach.x.signum());
    let sy = i64::from(approach.y.signum());
    if ax == 0 && ay == 0 {
        (1, 0)
    } else if ax == 0 || ay >= ax.saturating_mul(2) {
        (0, sy)
    } else if ay == 0 || ax >= ay.saturating_mul(2) {
        (sx, 0)
    } else {
        (sx, sy)
    }
}

/// Builds a deterministic grid formation of `count` slots around `target`, oriented by `approach`.
pub fn formation_slots(
    target: PathCell,
    approach: PathCell,
    count: u32,
    spacing: u32,
) -> Result<Vec<PathCell>, PathOpsError> {
    if usize::try_from(count).unwrap_or(usize::MAX) > MAX_FORMATION_UNITS {
        return Err(PathOpsError::TooManyUnits);
    }
    if spacing == 0 {
        return Err(PathOpsError::ZeroSpacing);
    }
    if count == 0 {
        return Ok(Vec::new());
    }
    let (fx, fy) = quantize_direction(approach);
    let px = -fy;
    let py = fx;
    let mut cols: u32 = 1;
    loop {
        match cols.checked_mul(cols) {
            Some(square) if square >= count => break,
            _ => cols = cols.saturating_add(1),
        }
    }
    let rows = count.div_ceil(cols);
    let lateral_span = i64::from(cols - 1) * i64::from(spacing);
    let depth_span = i64::from(rows - 1) * i64::from(spacing);
    let mut slots = Vec::with_capacity(usize::try_from(count).unwrap_or(0));
    for i in 0..count {
        let row = i / cols;
        let col = i % cols;
        let lateral = i64::from(col) * i64::from(spacing) - lateral_span / 2;
        let depth = depth_span / 2 - i64::from(row) * i64::from(spacing);
        let x64 = i64::from(target.x) + fx * depth + px * lateral;
        let y64 = i64::from(target.y) + fy * depth + py * lateral;
        let x = i32::try_from(x64).unwrap_or(if x64 < 0 { i32::MIN } else { i32::MAX });
        let y = i32::try_from(y64).unwrap_or(if y64 < 0 { i32::MIN } else { i32::MAX });
        slots.push(PathCell { x, y });
    }
    Ok(slots)
}

/// Returns `desired` when passable, otherwise the first passable cell on the legacy
/// counter-clockwise spiral within `MAX_ADJUSTMENT_CELL_COUNT` candidates.
pub fn adjust_destination(grid: &PathGrid, desired: PathCell) -> Option<PathCell> {
    if grid.is_ground_passable(desired) {
        return Some(desired);
    }
    let directions: [(i64, i64); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
    let mut cx = i64::from(desired.x);
    let mut cy = i64::from(desired.y);
    let mut segment_length: i64 = 1;
    let mut checked: u32 = 0;
    loop {
        for (dir_index, &(dx, dy)) in directions.iter().enumerate() {
            for _ in 0..segment_length {
                if checked >= MAX_ADJUSTMENT_CELL_COUNT {
                    return None;
                }
                cx += dx;
                cy += dy;
                checked += 1;
                if let (Ok(x), Ok(y)) = (i32::try_from(cx), i32::try_from(cy)) {
                    let candidate = PathCell { x, y };
                    if grid.is_ground_passable(candidate) {
                        return Some(candidate);
                    }
                }
            }
            if dir_index == 1 || dir_index == 3 {
                segment_length += 1;
            }
        }
    }
}

/// Exact supercover grid line-of-sight between two cell centers with strict no-corner-cut rules.
pub fn line_of_sight(grid: &PathGrid, from: PathCell, to: PathCell) -> bool {
    if from == to {
        return grid.is_ground_passable(from);
    }
    if !grid.is_ground_passable(from) || !grid.is_ground_passable(to) {
        return false;
    }
    let dx = i64::from(to.x) - i64::from(from.x);
    let dy = i64::from(to.y) - i64::from(from.y);
    let adx = dx.abs();
    let ady = dy.abs();
    let sx = dx.signum();
    let sy = dy.signum();
    let mut cx = i64::from(from.x);
    let mut cy = i64::from(from.y);
    let mut ix: i64 = 0;
    let mut iy: i64 = 0;
    let passable = |x: i64, y: i64| -> bool {
        match (i32::try_from(x), i32::try_from(y)) {
            (Ok(px), Ok(py)) => grid.is_ground_passable(PathCell { x: px, y: py }),
            _ => false,
        }
    };
    while ix < adx || iy < ady {
        let x_remains = ix < adx;
        let y_remains = iy < ady;
        if x_remains && y_remains {
            let tx_num = 2 * ix + 1;
            let ty_num = 2 * iy + 1;
            let x_product = i128::from(tx_num) * i128::from(ady);
            let y_product = i128::from(ty_num) * i128::from(adx);
            if x_product == y_product {
                if !passable(cx + sx, cy) || !passable(cx, cy + sy) {
                    return false;
                }
                cx += sx;
                cy += sy;
                ix += 1;
                iy += 1;
                if !passable(cx, cy) {
                    return false;
                }
            } else if x_product < y_product {
                cx += sx;
                ix += 1;
                if !passable(cx, cy) {
                    return false;
                }
            } else {
                cy += sy;
                iy += 1;
                if !passable(cx, cy) {
                    return false;
                }
            }
        } else if x_remains {
            cx += sx;
            ix += 1;
            if !passable(cx, cy) {
                return false;
            }
        } else {
            cy += sy;
            iy += 1;
            if !passable(cx, cy) {
                return false;
            }
        }
    }
    true
}

/// Greedy farthest-visible string-pull with bounded lookahead and supercover line-of-sight.
pub fn tighten_path(grid: &PathGrid, path: &[PathCell]) -> Vec<PathCell> {
    if path.len() <= 2 || path.len() > MAX_TIGHTEN_PATH_LEN {
        return path.to_vec();
    }
    if !path.iter().all(|cell| grid.is_ground_passable(*cell)) {
        return path.to_vec();
    }
    let Some(&first) = path.first() else {
        return Vec::new();
    };
    let mut out = vec![first];
    let mut anchor: usize = 0;
    while anchor + 1 < path.len() {
        let limit = (anchor + MAX_TIGHTEN_LOOKAHEAD).min(path.len() - 1);
        let Some(&anchor_cell) = path.get(anchor) else {
            break;
        };
        let mut chosen = anchor + 1;
        for k in (anchor + 1..=limit).rev() {
            let Some(&candidate) = path.get(k) else {
                continue;
            };
            if line_of_sight(grid, anchor_cell, candidate) {
                chosen = k;
                break;
            }
        }
        let Some(&cell) = path.get(chosen) else {
            break;
        };
        out.push(cell);
        anchor = chosen;
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::path_grid::PathTerrain::{self, Clear, Water};

    fn cell(x: i32, y: i32) -> PathCell {
        PathCell { x, y }
    }

    fn grid_of(width: u32, height: u32, terrain: Vec<PathTerrain>) -> Result<PathGrid, String> {
        PathGrid::new(width, height, terrain).map_err(|e| e.to_string())
    }

    fn all_clear(width: u32, height: u32) -> Result<PathGrid, String> {
        let width_usize = usize::try_from(width).map_err(|_| "width must fit usize".to_string())?;
        let height_usize =
            usize::try_from(height).map_err(|_| "height must fit usize".to_string())?;
        let cells = width_usize
            .checked_mul(height_usize)
            .ok_or_else(|| "grid cell count overflow".to_string())?;
        grid_of(width, height, vec![Clear; cells])
    }

    fn cell_index(width: u32, height: u32, c: PathCell) -> Result<usize, String> {
        let x = u32::try_from(c.x).map_err(|_| "cell x out of range".to_string())?;
        let y = u32::try_from(c.y).map_err(|_| "cell y out of range".to_string())?;
        if x >= width || y >= height {
            return Err(format!("cell ({},{}) out of bounds", c.x, c.y));
        }
        let width_usize = usize::try_from(width).map_err(|_| "width".to_string())?;
        let x_usize = usize::try_from(x).map_err(|_| "x".to_string())?;
        let y_usize = usize::try_from(y).map_err(|_| "y".to_string())?;
        y_usize
            .checked_mul(width_usize)
            .and_then(|row| row.checked_add(x_usize))
            .ok_or_else(|| "grid cell index overflow".to_string())
    }

    fn grid_with_clear_cells(
        width: u32,
        height: u32,
        clear: &[PathCell],
    ) -> Result<PathGrid, String> {
        let width_usize = usize::try_from(width).map_err(|_| "width".to_string())?;
        let height_usize = usize::try_from(height).map_err(|_| "height".to_string())?;
        let cells = width_usize
            .checked_mul(height_usize)
            .ok_or_else(|| "grid cell count overflow".to_string())?;
        let mut terrain = vec![Water; cells];
        for &c in clear {
            let index = cell_index(width, height, c)?;
            let Some(slot) = terrain.get_mut(index) else {
                return Err("missing terrain slot".to_string());
            };
            *slot = Clear;
        }
        grid_of(width, height, terrain)
    }

    fn grid_with_water_cells(
        width: u32,
        height: u32,
        water: &[PathCell],
    ) -> Result<PathGrid, String> {
        let width_usize = usize::try_from(width).map_err(|_| "width".to_string())?;
        let height_usize = usize::try_from(height).map_err(|_| "height".to_string())?;
        let cells = width_usize
            .checked_mul(height_usize)
            .ok_or_else(|| "grid cell count overflow".to_string())?;
        let mut terrain = vec![Clear; cells];
        for &c in water {
            let index = cell_index(width, height, c)?;
            let Some(slot) = terrain.get_mut(index) else {
                return Err("missing terrain slot".to_string());
            };
            *slot = Water;
        }
        grid_of(width, height, terrain)
    }

    #[test]
    fn path_ops_constants_and_direction_quantization() {
        assert_eq!(MAX_ADJUSTMENT_CELL_COUNT, 400);
        assert_eq!(MAX_TIGHTEN_PATH_LEN, 2_048);
        assert_eq!(MAX_TIGHTEN_LOOKAHEAD, 32);
        assert_eq!(MAX_FORMATION_UNITS, 256);

        assert_eq!(
            PathOpsError::TooManyUnits.to_string(),
            "formation unit count exceeds maximum"
        );
        assert_eq!(
            PathOpsError::ZeroSpacing.to_string(),
            "formation spacing must be positive"
        );
        let _: &dyn std::error::Error = &PathOpsError::TooManyUnits;
        let _: &dyn std::error::Error = &PathOpsError::ZeroSpacing;

        let cases: [((i32, i32), (i64, i64)); 15] = [
            ((0, 0), (1, 0)),
            ((5, 0), (1, 0)),
            ((-5, 0), (-1, 0)),
            ((0, -7), (0, -1)),
            ((2, 1), (1, 0)),
            ((1, 2), (0, 1)),
            ((3, 2), (1, 1)),
            ((2, 2), (1, 1)),
            ((-3, 2), (-1, 1)),
            ((-3, -2), (-1, -1)),
            ((3, -2), (1, -1)),
            ((i32::MIN, 0), (-1, 0)),
            ((i32::MIN, i32::MAX), (-1, 1)),
            ((0, i32::MIN), (0, -1)),
            ((i32::MAX, i32::MIN), (1, -1)),
        ];
        for ((ax, ay), expected) in cases {
            assert_eq!(
                quantize_direction(cell(ax, ay)),
                expected,
                "approach=({ax},{ay})"
            );
        }
        assert_eq!(quantize_direction(cell(0, 0)), (1, 0));
        assert_ne!(quantize_direction(cell(-1, 0)), (1, 0));
        assert_ne!(quantize_direction(cell(0, 1)), (1, 0));
    }

    #[test]
    fn formation_slots_centered_spread_and_validation() -> Result<(), String> {
        assert_eq!(
            formation_slots(cell(10, 10), cell(1, 0), 4, 2),
            Ok(vec![cell(11, 9), cell(11, 11), cell(9, 9), cell(9, 11)])
        );
        assert_eq!(
            formation_slots(cell(5, 5), cell(-1, -1), 5, 2),
            Ok(vec![
                cell(2, 6),
                cell(4, 4),
                cell(6, 2),
                cell(4, 8),
                cell(6, 6),
            ])
        );
        assert_eq!(
            formation_slots(cell(5, 5), cell(1, 0), 3, 1),
            Ok(vec![cell(5, 5), cell(5, 6), cell(4, 5)])
        );
        assert_eq!(
            formation_slots(cell(5, 5), cell(1, 0), 2, 3),
            Ok(vec![cell(5, 4), cell(5, 7)])
        );
        assert_eq!(
            formation_slots(cell(i32::MAX, i32::MIN), cell(1, 0), 2, 2),
            Ok(vec![cell(i32::MAX, i32::MIN), cell(i32::MAX, i32::MIN + 1)])
        );

        let target = cell(7, -3);
        let directions = [
            cell(0, 0),
            cell(1, 0),
            cell(-1, 0),
            cell(0, 1),
            cell(0, -1),
            cell(1, 1),
            cell(-1, 1),
            cell(-1, -1),
            cell(1, -1),
            cell(5, 2),
        ];
        for dir in directions {
            for spacing in [1_u32, 4, 17, u32::MAX] {
                assert_eq!(
                    formation_slots(target, dir, 1, spacing),
                    Ok(vec![target]),
                    "dir=({},{}) spacing={spacing}",
                    dir.x,
                    dir.y
                );
            }
        }

        assert_eq!(
            formation_slots(cell(0, 0), cell(1, 0), 0, 1),
            Ok(Vec::new())
        );
        assert_eq!(
            formation_slots(cell(0, 0), cell(1, 0), 257, 1),
            Err(PathOpsError::TooManyUnits)
        );
        assert_eq!(
            formation_slots(cell(0, 0), cell(1, 0), 257, 0),
            Err(PathOpsError::TooManyUnits)
        );
        assert_eq!(
            formation_slots(cell(0, 0), cell(1, 0), 1, 0),
            Err(PathOpsError::ZeroSpacing)
        );
        assert_eq!(
            formation_slots(cell(0, 0), cell(1, 0), 0, 0),
            Err(PathOpsError::ZeroSpacing)
        );
        assert_eq!(
            formation_slots(cell(0, 0), cell(1, 0), u32::MAX, 0),
            Err(PathOpsError::TooManyUnits)
        );

        let capped = formation_slots(cell(0, 0), cell(1, 0), 256, 1).map_err(|e| e.to_string())?;
        assert_eq!(capped.len(), 256);
        assert_eq!(capped.first().copied(), Some(cell(7, -7)));
        assert_eq!(capped.last().copied(), Some(cell(-8, 8)));

        let first = formation_slots(cell(3, 4), cell(2, -1), 9, 2).map_err(|e| e.to_string())?;
        let second = formation_slots(cell(3, 4), cell(2, -1), 9, 2).map_err(|e| e.to_string())?;
        assert_eq!(first, second);
        assert_eq!(first.len(), 9);

        let directions = [
            (1, 0),
            (0, 1),
            (-1, 0),
            (0, -1),
            (1, 1),
            (-1, 1),
            (-1, -1),
            (1, -1),
        ];
        let expected_offsets = [
            [(1, -1), (1, 1), (-1, -1), (-1, 1)],
            [(1, 1), (-1, 1), (1, -1), (-1, -1)],
            [(-1, 1), (-1, -1), (1, 1), (1, -1)],
            [(-1, -1), (1, -1), (-1, 1), (1, 1)],
            [(2, 0), (0, 2), (0, -2), (-2, 0)],
            [(0, 2), (-2, 0), (2, 0), (0, -2)],
            [(-2, 0), (0, -2), (0, 2), (2, 0)],
            [(0, -2), (2, 0), (-2, 0), (0, 2)],
        ];
        for ((ax, ay), expected) in directions.iter().zip(expected_offsets.iter()) {
            let set =
                formation_slots(cell(0, 0), cell(*ax, *ay), 4, 2).map_err(|e| e.to_string())?;
            let expected_cells: Vec<PathCell> = expected.iter().map(|&(x, y)| cell(x, y)).collect();
            assert_eq!(set, expected_cells, "direction=({ax},{ay})");
            let distinct: BTreeSet<(i32, i32)> = set.iter().map(|slot| (slot.x, slot.y)).collect();
            assert_eq!(
                distinct.len(),
                4,
                "direction=({ax},{ay}) slots not distinct"
            );
            for slot in &set {
                assert!(
                    set.contains(&cell(-slot.x, -slot.y)),
                    "direction=({ax},{ay}) slot ({},{}) lacks symmetric partner",
                    slot.x,
                    slot.y
                );
            }
        }
        Ok(())
    }

    #[test]
    fn adjust_destination_spiral_order_and_bounds() -> Result<(), String> {
        let clear = all_clear(5, 5)?;
        let clear_before = clear.to_snapshot();
        assert_eq!(adjust_destination(&clear, cell(2, 2)), Some(cell(2, 2)));
        assert_eq!(clear.to_snapshot(), clear_before);

        let first_twelve = [
            cell(6, 5),
            cell(6, 6),
            cell(5, 6),
            cell(4, 6),
            cell(4, 5),
            cell(4, 4),
            cell(5, 4),
            cell(6, 4),
            cell(7, 4),
            cell(7, 5),
            cell(7, 6),
            cell(7, 7),
        ];
        for expected in first_twelve {
            let grid = grid_with_clear_cells(11, 11, &[expected])?;
            assert_eq!(
                adjust_destination(&grid, cell(5, 5)),
                Some(expected),
                "single spiral offset at ({},{})",
                expected.x,
                expected.y
            );
        }
        for (index, pair) in first_twelve.windows(2).enumerate() {
            let [earlier, later] = pair else {
                continue;
            };
            let grid = grid_with_clear_cells(11, 11, &[*earlier, *later])?;
            assert_eq!(
                adjust_destination(&grid, cell(5, 5)),
                Some(*earlier),
                "spiral priority pair index {index}"
            );
        }

        let tie = grid_with_clear_cells(11, 11, &[cell(4, 6), cell(4, 5)])?;
        assert_eq!(adjust_destination(&tie, cell(5, 5)), Some(cell(4, 6)));
        let only_fifth = grid_with_clear_cells(11, 11, &[cell(4, 5)])?;
        assert_eq!(
            adjust_destination(&only_fifth, cell(5, 5)),
            Some(cell(4, 5))
        );

        let offset_400 = grid_with_clear_cells(21, 21, &[cell(0, 20)])?;
        assert_eq!(
            adjust_destination(&offset_400, cell(10, 10)),
            Some(cell(0, 20))
        );
        let offset_401 = grid_with_clear_cells(21, 21, &[cell(0, 19)])?;
        assert_eq!(adjust_destination(&offset_401, cell(10, 10)), None);
        let both_bounds = grid_with_clear_cells(21, 21, &[cell(0, 20), cell(0, 19)])?;
        assert_eq!(
            adjust_destination(&both_bounds, cell(10, 10)),
            Some(cell(0, 20))
        );

        let small = all_clear(3, 3)?;
        let small_before = small.to_snapshot();
        assert_eq!(adjust_destination(&small, cell(4, 1)), Some(cell(2, 2)));
        assert_eq!(adjust_destination(&small, cell(i32::MAX, i32::MIN)), None);
        assert_eq!(adjust_destination(&small, cell(i32::MIN, i32::MAX)), None);
        assert_eq!(small.to_snapshot(), small_before);

        let mut blocked = all_clear(3, 3)?;
        blocked
            .stamp_blocker_rect(cell(1, 1), cell(1, 1))
            .map_err(|e| e.to_string())?;
        assert!(blocked.zones_dirty());
        let blocked_before = blocked.to_snapshot();
        assert!(!blocked.is_ground_passable(cell(1, 1)));
        assert_eq!(adjust_destination(&blocked, cell(1, 1)), Some(cell(2, 1)));
        assert_eq!(blocked.to_snapshot(), blocked_before);

        let mut dirty_water = grid_with_clear_cells(5, 5, &[cell(4, 4)])?;
        dirty_water
            .stamp_blocker_rect(cell(0, 0), cell(0, 0))
            .map_err(|e| e.to_string())?;
        assert!(dirty_water.zones_dirty());
        let dirty_before = dirty_water.to_snapshot();
        assert_eq!(
            adjust_destination(&dirty_water, cell(2, 2)),
            Some(cell(4, 4))
        );
        assert_eq!(dirty_water.to_snapshot(), dirty_before);

        assert_eq!(adjust_destination(&PathGrid::empty(), cell(0, 0)), None);
        Ok(())
    }

    #[test]
    fn line_of_sight_supercover_and_corner_rules() -> Result<(), String> {
        let open_4x2 = all_clear(4, 2)?;
        assert!(line_of_sight(&open_4x2, cell(0, 0), cell(3, 1)));
        assert!(line_of_sight(&open_4x2, cell(3, 1), cell(0, 0)));

        let blocked_side = grid_with_water_cells(4, 2, &[cell(1, 1)])?;
        assert!(!line_of_sight(&blocked_side, cell(0, 0), cell(3, 1)));
        assert!(!line_of_sight(&blocked_side, cell(3, 1), cell(0, 0)));

        let open_2x2 = all_clear(2, 2)?;
        assert!(line_of_sight(&open_2x2, cell(0, 0), cell(1, 1)));
        assert!(line_of_sight(&open_2x2, cell(1, 1), cell(0, 0)));
        let block_1_0 = grid_with_water_cells(2, 2, &[cell(1, 0)])?;
        assert!(!line_of_sight(&block_1_0, cell(0, 0), cell(1, 1)));
        assert!(!line_of_sight(&block_1_0, cell(1, 1), cell(0, 0)));
        let block_0_1 = grid_with_water_cells(2, 2, &[cell(0, 1)])?;
        assert!(!line_of_sight(&block_0_1, cell(0, 0), cell(1, 1)));
        assert!(!line_of_sight(&block_0_1, cell(1, 1), cell(0, 0)));

        let open_3x2 = all_clear(3, 2)?;
        assert!(line_of_sight(&open_3x2, cell(0, 0), cell(2, 1)));
        assert!(line_of_sight(&open_3x2, cell(2, 1), cell(0, 0)));
        for blocked_cell in [cell(1, 0), cell(1, 1)] {
            let grid = grid_with_water_cells(3, 2, &[blocked_cell])?;
            assert!(
                !line_of_sight(&grid, cell(0, 0), cell(2, 1)),
                "blocked ({},{})",
                blocked_cell.x,
                blocked_cell.y
            );
            assert!(
                !line_of_sight(&grid, cell(2, 1), cell(0, 0)),
                "reverse blocked ({},{})",
                blocked_cell.x,
                blocked_cell.y
            );
        }
        let off_line_block = grid_with_water_cells(3, 2, &[cell(2, 0)])?;
        assert!(line_of_sight(&off_line_block, cell(0, 0), cell(2, 1)));
        assert!(line_of_sight(&off_line_block, cell(2, 1), cell(0, 0)));

        let open_4x4 = all_clear(4, 4)?;
        assert!(line_of_sight(&open_4x4, cell(0, 0), cell(3, 3)));
        assert!(line_of_sight(&open_4x4, cell(3, 3), cell(0, 0)));
        for blocked_cell in [
            cell(1, 0),
            cell(0, 1),
            cell(1, 1),
            cell(2, 1),
            cell(2, 2),
            cell(1, 2),
        ] {
            let grid = grid_with_water_cells(4, 4, &[blocked_cell])?;
            assert!(
                !line_of_sight(&grid, cell(0, 0), cell(3, 3)),
                "blocked ({},{})",
                blocked_cell.x,
                blocked_cell.y
            );
            assert!(
                !line_of_sight(&grid, cell(3, 3), cell(0, 0)),
                "reverse blocked ({},{})",
                blocked_cell.x,
                blocked_cell.y
            );
        }
        let off_diag = grid_with_water_cells(4, 4, &[cell(2, 0)])?;
        assert!(line_of_sight(&off_diag, cell(0, 0), cell(3, 3)));
        assert!(line_of_sight(&off_diag, cell(3, 3), cell(0, 0)));

        assert!(line_of_sight(&open_4x4, cell(2, 2), cell(2, 2)));
        assert!(!line_of_sight(&off_diag, cell(2, 0), cell(2, 0)));
        assert!(!line_of_sight(&open_4x4, cell(9, 9), cell(9, 9)));

        assert!(!line_of_sight(&open_4x4, cell(0, 0), cell(4, 0)));
        assert!(!line_of_sight(&open_4x4, cell(4, 0), cell(0, 0)));
        assert!(!line_of_sight(&open_4x4, cell(-1, 0), cell(0, 0)));
        assert!(!line_of_sight(&open_4x4, cell(0, 0), cell(0, -1)));
        assert!(!line_of_sight(&blocked_side, cell(0, 0), cell(1, 1)));
        assert!(!line_of_sight(&blocked_side, cell(1, 1), cell(0, 0)));

        let row_clear = all_clear(5, 1)?;
        assert!(line_of_sight(&row_clear, cell(0, 0), cell(4, 0)));
        assert!(line_of_sight(&row_clear, cell(4, 0), cell(0, 0)));
        let row_blocked = grid_with_water_cells(5, 1, &[cell(2, 0)])?;
        assert!(!line_of_sight(&row_blocked, cell(0, 0), cell(4, 0)));
        assert!(!line_of_sight(&row_blocked, cell(4, 0), cell(0, 0)));
        let col_clear = all_clear(1, 5)?;
        assert!(line_of_sight(&col_clear, cell(0, 0), cell(0, 4)));
        assert!(line_of_sight(&col_clear, cell(0, 4), cell(0, 0)));
        let col_blocked = grid_with_water_cells(1, 5, &[cell(0, 2)])?;
        assert!(!line_of_sight(&col_blocked, cell(0, 0), cell(0, 4)));
        assert!(!line_of_sight(&col_blocked, cell(0, 4), cell(0, 0)));

        let mut dirty = all_clear(5, 5)?;
        dirty
            .stamp_blocker_rect(cell(2, 1), cell(2, 1))
            .map_err(|e| e.to_string())?;
        dirty
            .stamp_blocker_rect(cell(2, 1), cell(2, 1))
            .map_err(|e| e.to_string())?;
        assert_eq!(dirty.blocker_count(cell(2, 1)), Some(2));
        assert!(dirty.zones_dirty());
        let dirty_before = dirty.to_snapshot();
        assert!(!line_of_sight(&dirty, cell(0, 1), cell(4, 1)));
        assert!(!line_of_sight(&dirty, cell(4, 1), cell(0, 1)));
        assert!(!line_of_sight(&dirty, cell(0, 1), cell(2, 1)));
        assert!(!line_of_sight(&dirty, cell(2, 1), cell(0, 1)));
        assert!(line_of_sight(&dirty, cell(0, 0), cell(4, 0)));
        assert!(line_of_sight(&dirty, cell(4, 0), cell(0, 0)));
        assert_eq!(dirty.to_snapshot(), dirty_before);

        let open_before = open_4x4.to_snapshot();
        let _ = line_of_sight(&open_4x4, cell(0, 0), cell(3, 3));
        assert_eq!(open_4x4.to_snapshot(), open_before);
        Ok(())
    }

    #[test]
    fn tighten_path_string_pull_rules() -> Result<(), String> {
        let open_12x3 = all_clear(12, 3)?;
        let open_12x3_before = open_12x3.to_snapshot();
        let row_path: Vec<PathCell> = (0..12).map(|x| cell(x, 1)).collect();
        assert_eq!(
            tighten_path(&open_12x3, &row_path),
            vec![cell(0, 1), cell(11, 1)]
        );
        assert_eq!(open_12x3.to_snapshot(), open_12x3_before);

        let open_40x1 = all_clear(40, 1)?;
        let long_row: Vec<PathCell> = (0..40).map(|x| cell(x, 0)).collect();
        assert_eq!(
            tighten_path(&open_40x1, &long_row),
            vec![cell(0, 0), cell(32, 0), cell(39, 0)]
        );

        let mut wall = all_clear(7, 5)?;
        wall.stamp_blocker_rect(cell(3, 0), cell(3, 3))
            .map_err(|e| e.to_string())?;
        let wall_before = wall.to_snapshot();
        let wall_path = vec![
            cell(0, 2),
            cell(1, 2),
            cell(2, 2),
            cell(2, 3),
            cell(2, 4),
            cell(3, 4),
            cell(4, 4),
            cell(4, 3),
            cell(4, 2),
            cell(5, 2),
        ];
        let wall_expected = vec![cell(0, 2), cell(3, 4), cell(4, 4), cell(5, 2)];
        let wall_tightened = tighten_path(&wall, &wall_path);
        assert_eq!(wall_tightened, wall_expected);
        assert_eq!(wall_tightened.len(), 4);
        assert_ne!(wall_tightened, wall_path);
        assert!(!line_of_sight(&wall, cell(0, 2), cell(5, 2)));
        assert!(line_of_sight(&wall, cell(0, 2), cell(3, 4)));
        assert!(line_of_sight(&wall, cell(3, 4), cell(4, 4)));
        assert!(line_of_sight(&wall, cell(4, 4), cell(5, 2)));
        assert!(!line_of_sight(&wall, cell(3, 4), cell(5, 2)));
        assert_eq!(wall.to_snapshot(), wall_before);

        let small = all_clear(3, 3)?;
        assert_eq!(tighten_path(&small, &[]), Vec::<PathCell>::new());
        assert_eq!(tighten_path(&small, &[cell(1, 1)]), vec![cell(1, 1)]);
        let pair_blocked = vec![cell(1, 1), cell(9, 9)];
        assert_eq!(tighten_path(&small, &pair_blocked), pair_blocked);
        let wet_small = grid_with_water_cells(3, 3, &[cell(1, 1)])?;
        let pair_water = vec![cell(1, 1), cell(2, 1)];
        assert_eq!(tighten_path(&wet_small, &pair_water), pair_water);

        let row_grid = all_clear(3, 1)?;
        let row_invalid = vec![cell(0, 0), cell(1, 0), cell(2, 0)];
        let counter = vec![cell(0, 0), cell(2, 0)];
        let valid_tightened = tighten_path(&row_grid, &row_invalid);
        assert_eq!(valid_tightened, counter);
        assert_ne!(valid_tightened, row_invalid);

        let water_row = grid_with_water_cells(3, 1, &[cell(1, 0)])?;
        let water_tightened = tighten_path(&water_row, &row_invalid);
        assert_eq!(water_tightened, row_invalid);
        assert_ne!(water_tightened, counter);

        let mut blocked_row = all_clear(3, 1)?;
        blocked_row
            .stamp_blocker_rect(cell(1, 0), cell(1, 0))
            .map_err(|e| e.to_string())?;
        assert!(blocked_row.zones_dirty());
        let blocked_before = blocked_row.to_snapshot();
        let blocked_tightened = tighten_path(&blocked_row, &row_invalid);
        assert_eq!(blocked_tightened, row_invalid);
        assert_ne!(blocked_tightened, counter);
        assert_eq!(blocked_row.to_snapshot(), blocked_before);

        let oob_path = vec![cell(0, 0), cell(1, 0), cell(3, 0)];
        let oob_tightened = tighten_path(&row_grid, &oob_path);
        assert_eq!(oob_tightened, oob_path);
        assert_ne!(oob_tightened, vec![cell(0, 0), cell(3, 0)]);

        let one_by_one = all_clear(1, 1)?;
        let boundary_path = vec![cell(0, 0); MAX_TIGHTEN_PATH_LEN];
        let boundary_tightened = tighten_path(&one_by_one, &boundary_path);
        assert!(boundary_tightened.len() < MAX_TIGHTEN_PATH_LEN);
        assert_eq!(boundary_tightened.len(), 65);
        assert_eq!(boundary_tightened.first().copied(), Some(cell(0, 0)));
        assert_eq!(boundary_tightened.last().copied(), Some(cell(0, 0)));

        let too_long = vec![cell(0, 0); MAX_TIGHTEN_PATH_LEN + 1];
        let unchanged = tighten_path(&one_by_one, &too_long);
        assert_eq!(unchanged, too_long);
        assert_eq!(unchanged.len(), MAX_TIGHTEN_PATH_LEN + 1);
        Ok(())
    }
}
