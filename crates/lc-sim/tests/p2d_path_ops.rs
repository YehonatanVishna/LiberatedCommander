// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for `INC-P2-D` (formation spread, destination adjustment, path ops).

use lc_sim::PathTerrain::{self, Clear, Water};
use lc_sim::{
    EntityId, PathCell, PathGrid, PathOutcome, PathRequest, Pathfinder, adjust_destination,
    formation_slots, line_of_sight, tighten_path,
};

fn cell(x: i32, y: i32) -> PathCell {
    PathCell { x, y }
}

fn grid_of(width: u32, height: u32, terrain: Vec<PathTerrain>) -> Result<PathGrid, String> {
    PathGrid::new(width, height, terrain).map_err(|e| e.to_string())
}

fn all_clear(width: u32, height: u32) -> Result<PathGrid, String> {
    let width_usize = usize::try_from(width).map_err(|_| "width must fit usize".to_string())?;
    let height_usize = usize::try_from(height).map_err(|_| "height must fit usize".to_string())?;
    let cells = width_usize
        .checked_mul(height_usize)
        .ok_or_else(|| "grid cell count overflow".to_string())?;
    grid_of(width, height, vec![Clear; cells])
}

#[test]
fn p2d_formation_and_adjust_destination_on_blocked_grid() -> Result<(), String> {
    let terrain: Vec<PathTerrain> = (0..24_u32)
        .flat_map(|_| (0..24_u32).map(|x| if x <= 2 { Water } else { Clear }))
        .collect();
    let mut grid = grid_of(24, 24, terrain)?;
    for blocked in [cell(10, 10), cell(12, 8), cell(8, 8)] {
        grid.stamp_blocker_rect(blocked, blocked)
            .map_err(|e| e.to_string())?;
    }
    assert!(grid.zones_dirty());
    let before = grid.to_snapshot();
    let slots = formation_slots(cell(10, 10), cell(1, 0), 9, 2).map_err(|e| e.to_string())?;
    let expected_slots = vec![
        cell(12, 8),
        cell(12, 10),
        cell(12, 12),
        cell(10, 8),
        cell(10, 10),
        cell(10, 12),
        cell(8, 8),
        cell(8, 10),
        cell(8, 12),
    ];
    assert_eq!(slots, expected_slots);
    assert_eq!(slots.len(), 9);
    let expected_adjustments = [
        cell(13, 8),
        cell(12, 10),
        cell(12, 12),
        cell(10, 8),
        cell(11, 10),
        cell(10, 12),
        cell(9, 8),
        cell(8, 10),
        cell(8, 12),
    ];
    for (index, (slot, expected)) in slots.iter().zip(expected_adjustments.iter()).enumerate() {
        let Some(adjusted) = adjust_destination(&grid, *slot) else {
            return Err(format!("slot {index} had no adjustment"));
        };
        assert_eq!(adjusted, *expected, "slot {index}");
        assert!(grid.is_ground_passable(adjusted), "slot {index}");
    }
    assert_eq!(grid.to_snapshot(), before);

    let mut big_grid = all_clear(64, 64)?;
    let center = cell(32, 32);
    big_grid
        .stamp_blocker_rect(center, center)
        .map_err(|e| e.to_string())?;
    let big_before = big_grid.to_snapshot();
    let slots_256 = formation_slots(center, cell(0, 1), 256, 1).map_err(|e| e.to_string())?;
    assert_eq!(slots_256.len(), 256);
    for (index, slot) in slots_256.iter().enumerate() {
        let Some(adjusted) = adjust_destination(&big_grid, *slot) else {
            return Err(format!("big slot {index} had no adjustment"));
        };
        assert!(big_grid.is_ground_passable(adjusted), "big slot {index}");
    }
    assert_eq!(big_grid.to_snapshot(), big_before);
    Ok(())
}

#[test]
fn p2d_tighten_path_from_pathfinder_result() -> Result<(), String> {
    let mut grid = all_clear(8, 8)?;
    grid.stamp_blocker_rect(cell(4, 0), cell(4, 3))
        .map_err(|e| e.to_string())?;
    let unit_id = EntityId::new(0, 1);
    let start = cell(0, 2);
    let goal = cell(7, 2);
    let request = PathRequest {
        unit_id,
        start,
        goal,
    };
    let mut pathfinder = Pathfinder::new();
    pathfinder
        .enqueue(&grid, request)
        .map_err(|e| e.to_string())?;
    let used = pathfinder
        .process_tick(&mut grid, 1_000)
        .map_err(|e| e.to_string())?;
    let baseline = grid.to_snapshot();
    assert!(!baseline.zones_dirty);
    assert!(used > 0);
    assert_eq!(pathfinder.active_request(), None);
    assert_eq!(pathfinder.pending_len(), 0);
    let result = pathfinder
        .result(unit_id)
        .ok_or_else(|| "missing pathfinder result".to_string())?;
    assert_eq!(result.outcome, PathOutcome::Found);
    assert_eq!(result.path.first().copied(), Some(start));
    assert_eq!(result.path.last().copied(), Some(goal));
    assert!(result.path.len() > 2);
    let original = result.path.clone();

    let tightened = tighten_path(&grid, &original);
    assert_eq!(tightened.first().copied(), Some(start));
    assert_eq!(tightened.last().copied(), Some(goal));
    assert!(tightened.len() < original.len());
    assert!(tightened.len() >= 3);
    for cell in &tightened {
        assert!(grid.is_ground_passable(*cell));
    }
    for pair in tightened.windows(2) {
        let [a, b] = pair else {
            continue;
        };
        assert!(
            line_of_sight(&grid, *a, *b),
            "pair ({},{})->({},{}) not visible",
            a.x,
            a.y,
            b.x,
            b.y
        );
    }
    assert!(!line_of_sight(&grid, start, goal));

    let stair_grid = all_clear(4, 3)?;
    let staircase = vec![
        cell(0, 0),
        cell(1, 0),
        cell(1, 1),
        cell(2, 1),
        cell(2, 2),
        cell(3, 2),
    ];
    assert_eq!(
        tighten_path(&stair_grid, &staircase),
        vec![cell(0, 0), cell(3, 2)]
    );

    let mut corner_grid = all_clear(7, 5)?;
    corner_grid
        .stamp_blocker_rect(cell(3, 0), cell(3, 3))
        .map_err(|e| e.to_string())?;
    let corner_path = vec![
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
    let corner_expected = vec![cell(0, 2), cell(3, 4), cell(4, 4), cell(5, 2)];
    assert_eq!(tighten_path(&corner_grid, &corner_path), corner_expected);
    assert!(!line_of_sight(&corner_grid, cell(3, 4), cell(5, 2)));
    assert!(line_of_sight(&corner_grid, cell(4, 4), cell(5, 2)));

    assert_eq!(grid.to_snapshot(), baseline);
    Ok(())
}
