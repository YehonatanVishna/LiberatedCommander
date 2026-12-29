// SPDX-License-Identifier: GPL-3.0-or-later
//! Resumable budgeted A* pathfinder over a `PathGrid`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use lc_math::CanonicalWriter;
use serde::{Deserialize, Deserializer, Serialize};

use crate::entity::EntityId;
use crate::path_grid::{PathCell, PathGrid, PathTerrain};

pub const PATHFIND_COST_STRAIGHT: u32 = 1_000;
pub const PATHFIND_COST_DIAGONAL: u32 = 1_414;
/// Maximum A* node expansions serviced per `process_tick` call / per World tick.
pub const MAX_EXPANSIONS_PER_TICK: u32 = 30_000;
/// Legacy `PATHFIND_QUEUE_LEN = 512`.
pub const MAX_PATH_QUEUE_LEN: usize = 512;
/// Max stored completed results (and max total pending+active+stored requests).
pub const MAX_PATH_RESULTS: usize = 1_024;
pub const PATHFINDER_SNAPSHOT_FORMAT_VERSION: u32 = 1;

const NO_PARENT: u32 = u32::MAX;
const NO_HEAP_INDEX: u32 = u32::MAX;
const PATH_NEIGHBORS: [(i32, i32); 8] = [
    (1, 0),
    (0, 1),
    (-1, 0),
    (0, -1),
    (1, 1),
    (-1, 1),
    (-1, -1),
    (1, -1),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictEntityId {
    slot: u32,
    generation: u32,
}

fn deserialize_entity_id<'de, D>(deserializer: D) -> Result<EntityId, D::Error>
where
    D: Deserializer<'de>,
{
    let strict = StrictEntityId::deserialize(deserializer)?;
    Ok(EntityId::new(strict.slot, strict.generation))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathRequest {
    #[serde(deserialize_with = "deserialize_entity_id")]
    pub unit_id: EntityId,
    pub start: PathCell,
    pub goal: PathCell,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PathOutcome {
    Found,
    Unreachable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathResult {
    #[serde(deserialize_with = "deserialize_entity_id")]
    pub unit_id: EntityId,
    pub start: PathCell,
    pub goal: PathCell,
    pub outcome: PathOutcome,
    pub path: Vec<PathCell>,
    pub expansions: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathSearchCellSnapshot {
    pub cell_index: u32,
    pub g_score: u32,
    pub parent: u32,
    pub closed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivePathSearchSnapshot {
    pub request: PathRequest,
    pub grid_terrain_fingerprint: u64,
    pub grid_state_fingerprint: u64,
    pub expansions: u32,
    pub touched: Vec<PathSearchCellSnapshot>,
    pub open_heap: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathfinderSnapshot {
    pub format_version: u32,
    pub queue: Vec<PathRequest>,
    pub active: Option<ActivePathSearchSnapshot>,
    pub results: Vec<PathResult>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PathfinderError {
    OutOfBounds,
    DuplicateRequest,
    QueueFull,
    CapacityExceeded,
    GridMismatch,
    InvalidSnapshot,
}

impl std::fmt::Display for PathfinderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OutOfBounds => write!(f, "path request cell is out of grid bounds"),
            Self::DuplicateRequest => write!(f, "duplicate path request for entity"),
            Self::QueueFull => write!(f, "path request queue is full"),
            Self::CapacityExceeded => write!(f, "pathfinder capacity exceeded"),
            Self::GridMismatch => {
                write!(
                    f,
                    "pathfinder state or active search grid does not match supplied grid"
                )
            }
            Self::InvalidSnapshot => write!(f, "invalid pathfinder snapshot"),
        }
    }
}

impl std::error::Error for PathfinderError {}

#[derive(Clone, Debug)]
struct ActiveSearch {
    request: PathRequest,
    grid_width: u32,
    grid_height: u32,
    grid_terrain_fingerprint: u64,
    grid_state_fingerprint: u64,
    expansions: u32,
    g_score: Vec<u32>,
    parent: Vec<u32>,
    closed: Vec<bool>,
    heap: Vec<u32>,
    heap_pos: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct Pathfinder {
    queue: VecDeque<PathRequest>,
    active: Option<ActiveSearch>,
    results: BTreeMap<EntityId, PathResult>,
}

impl Default for Pathfinder {
    fn default() -> Self {
        Self::new()
    }
}

fn usize_of(index: u32) -> usize {
    usize::try_from(index).unwrap_or(usize::MAX)
}

fn cell_index(width: u32, height: u32, cell: PathCell) -> Option<u32> {
    let x = u32::try_from(cell.x).ok()?;
    let y = u32::try_from(cell.y).ok()?;
    if x >= width || y >= height {
        return None;
    }
    y.checked_mul(width)?.checked_add(x)
}

fn index_to_cell(width: u32, index: u32) -> Option<PathCell> {
    if width == 0 {
        return None;
    }
    let x = i32::try_from(index % width).ok()?;
    let y = i32::try_from(index / width).ok()?;
    Some(PathCell { x, y })
}

fn octile_heuristic(a: PathCell, b: PathCell) -> u32 {
    let dx = u64::from(a.x.abs_diff(b.x));
    let dy = u64::from(a.y.abs_diff(b.y));
    let max = dx.max(dy);
    let min = dx.min(dy);
    let diagonal_delta = u64::from(PATHFIND_COST_DIAGONAL - PATHFIND_COST_STRAIGHT);
    let h = max
        .saturating_mul(u64::from(PATHFIND_COST_STRAIGHT))
        .saturating_add(min.saturating_mul(diagonal_delta));
    u32::try_from(h).unwrap_or(u32::MAX)
}

fn priority(g_score: &[u32], width: u32, goal: PathCell, cell: u32) -> (u32, u32, u32) {
    let g = g_score.get(usize_of(cell)).copied().unwrap_or(u32::MAX);
    let cell_position = index_to_cell(width, cell).unwrap_or(PathCell { x: 0, y: 0 });
    let h = octile_heuristic(cell_position, goal);
    let f = g.saturating_add(h);
    (f, h, cell)
}

fn heap_sift_up(
    heap: &mut [u32],
    heap_pos: &mut [u32],
    g_score: &[u32],
    width: u32,
    goal: PathCell,
    mut pos: usize,
) {
    while pos > 0 {
        let parent = (pos - 1) / 2;
        let Some(&cell) = heap.get(pos) else {
            break;
        };
        let Some(&parent_cell) = heap.get(parent) else {
            break;
        };
        if priority(g_score, width, goal, parent_cell) <= priority(g_score, width, goal, cell) {
            break;
        }
        heap.swap(pos, parent);
        if let Some(slot) = heap_pos.get_mut(usize_of(cell)) {
            *slot = u32::try_from(parent).unwrap_or(NO_HEAP_INDEX);
        }
        if let Some(slot) = heap_pos.get_mut(usize_of(parent_cell)) {
            *slot = u32::try_from(pos).unwrap_or(NO_HEAP_INDEX);
        }
        pos = parent;
    }
}

fn heap_sift_down(
    heap: &mut [u32],
    heap_pos: &mut [u32],
    g_score: &[u32],
    width: u32,
    goal: PathCell,
    mut pos: usize,
) {
    let len = heap.len();
    while let Some(left) = pos.checked_mul(2).and_then(|value| value.checked_add(1)) {
        if left >= len {
            break;
        }
        let right = left + 1;
        let Some(&left_cell) = heap.get(left) else {
            break;
        };
        let mut best_pos = left;
        let mut best_cell = left_cell;
        let right_cell = if right < len {
            heap.get(right).copied()
        } else {
            None
        };
        if let Some(candidate) = right_cell
            && priority(g_score, width, goal, candidate) < priority(g_score, width, goal, best_cell)
        {
            best_pos = right;
            best_cell = candidate;
        }
        let Some(&current_cell) = heap.get(pos) else {
            break;
        };
        if priority(g_score, width, goal, current_cell) <= priority(g_score, width, goal, best_cell)
        {
            break;
        }
        heap.swap(pos, best_pos);
        if let Some(slot) = heap_pos.get_mut(usize_of(current_cell)) {
            *slot = u32::try_from(best_pos).unwrap_or(NO_HEAP_INDEX);
        }
        if let Some(slot) = heap_pos.get_mut(usize_of(best_cell)) {
            *slot = u32::try_from(pos).unwrap_or(NO_HEAP_INDEX);
        }
        pos = best_pos;
    }
}

fn heap_push(
    heap: &mut Vec<u32>,
    heap_pos: &mut [u32],
    g_score: &[u32],
    width: u32,
    goal: PathCell,
    cell: u32,
) {
    let pos = heap.len();
    heap.push(cell);
    if let Some(slot) = heap_pos.get_mut(usize_of(cell)) {
        *slot = u32::try_from(pos).unwrap_or(NO_HEAP_INDEX);
    }
    heap_sift_up(heap, heap_pos, g_score, width, goal, pos);
}

fn heap_pop_min(active: &mut ActiveSearch) -> Option<u32> {
    let min_cell = active.heap.first().copied()?;
    let last_cell = active.heap.pop()?;
    if let Some(slot) = active.heap_pos.get_mut(usize_of(min_cell)) {
        *slot = NO_HEAP_INDEX;
    }
    if !active.heap.is_empty() {
        if let Some(root) = active.heap.get_mut(0) {
            *root = last_cell;
        }
        if let Some(slot) = active.heap_pos.get_mut(usize_of(last_cell)) {
            *slot = 0;
        }
        heap_sift_down(
            &mut active.heap,
            &mut active.heap_pos,
            &active.g_score,
            active.grid_width,
            active.request.goal,
            0,
        );
    }
    Some(min_cell)
}

fn make_active(grid: &PathGrid, request: &PathRequest) -> Option<ActiveSearch> {
    let cells = grid.cell_count();
    if cells == 0 {
        return None;
    }
    let start_index = cell_index(grid.width(), grid.height(), request.start)?;
    let start_usize = usize_of(start_index);
    let mut g_score = vec![u32::MAX; cells];
    let parent = vec![NO_PARENT; cells];
    let closed = vec![false; cells];
    let heap = vec![start_index];
    let mut heap_pos = vec![NO_HEAP_INDEX; cells];
    *g_score.get_mut(start_usize)? = 0;
    *heap_pos.get_mut(start_usize)? = 0;
    Some(ActiveSearch {
        request: request.clone(),
        grid_width: grid.width(),
        grid_height: grid.height(),
        grid_terrain_fingerprint: grid.terrain_fingerprint(),
        grid_state_fingerprint: grid.state_fingerprint(),
        expansions: 0,
        g_score,
        parent,
        closed,
        heap,
        heap_pos,
    })
}

fn reconstruct_path(active: &ActiveSearch, goal_index: u32) -> Option<Vec<PathCell>> {
    let cells = active.g_score.len();
    let mut chain: Vec<PathCell> = Vec::new();
    let mut current = goal_index;
    loop {
        let cell = index_to_cell(active.grid_width, current)?;
        chain.push(cell);
        if chain.len() > cells {
            return None;
        }
        let parent = active.parent.get(usize_of(current)).copied()?;
        if parent == NO_PARENT {
            break;
        }
        if parent == current {
            return None;
        }
        current = parent;
    }
    chain.reverse();
    if chain.first().copied() != Some(active.request.start) {
        return None;
    }
    if chain.last().copied() != Some(active.request.goal) {
        return None;
    }
    Some(chain)
}

fn expand_node(active: &mut ActiveSearch, grid: &PathGrid) -> Option<PathResult> {
    let popped = heap_pop_min(active)?;
    active.expansions = active.expansions.saturating_add(1);
    let popped_usize = usize_of(popped);
    if let Some(closed) = active.closed.get_mut(popped_usize) {
        *closed = true;
    }
    let parent_cell = index_to_cell(active.grid_width, popped)?;
    let goal_index = cell_index(grid.width(), grid.height(), active.request.goal)?;
    if popped == goal_index {
        let Some(path) = reconstruct_path(active, popped) else {
            return Some(unreachable_result(&active.request, 0));
        };
        return Some(PathResult {
            unit_id: active.request.unit_id,
            start: active.request.start,
            goal: active.request.goal,
            outcome: PathOutcome::Found,
            path,
            expansions: active.expansions,
        });
    }
    let popped_g = active.g_score.get(popped_usize).copied()?;
    for (dx, dy) in PATH_NEIGHBORS {
        let nx = i64::from(parent_cell.x) + i64::from(dx);
        let ny = i64::from(parent_cell.y) + i64::from(dy);
        let (Ok(nx_i32), Ok(ny_i32)) = (i32::try_from(nx), i32::try_from(ny)) else {
            continue;
        };
        let neighbor = PathCell {
            x: nx_i32,
            y: ny_i32,
        };
        if !grid.in_bounds(neighbor) {
            continue;
        }
        let is_diagonal = dx != 0 && dy != 0;
        if is_diagonal {
            let ortho_x = PathCell {
                x: nx_i32,
                y: parent_cell.y,
            };
            let ortho_y = PathCell {
                x: parent_cell.x,
                y: ny_i32,
            };
            if !grid.is_ground_passable(ortho_x) || !grid.is_ground_passable(ortho_y) {
                continue;
            }
        }
        if !grid.is_ground_passable(neighbor) {
            continue;
        }
        let Some(neighbor_index) = cell_index(grid.width(), grid.height(), neighbor) else {
            continue;
        };
        let neighbor_usize = usize_of(neighbor_index);
        if active.closed.get(neighbor_usize).copied().unwrap_or(true) {
            continue;
        }
        let step_cost = if is_diagonal {
            PATHFIND_COST_DIAGONAL
        } else {
            PATHFIND_COST_STRAIGHT
        };
        let Some(new_g) = popped_g.checked_add(step_cost) else {
            continue;
        };
        let Some(current_g) = active.g_score.get(neighbor_usize).copied() else {
            continue;
        };
        if new_g >= current_g {
            continue;
        }
        let h = octile_heuristic(neighbor, active.request.goal);
        if new_g.checked_add(h).is_none() {
            continue;
        }
        if let Some(slot) = active.g_score.get_mut(neighbor_usize) {
            *slot = new_g;
        }
        if let Some(slot) = active.parent.get_mut(neighbor_usize) {
            *slot = popped;
        }
        let heap_position = active
            .heap_pos
            .get(neighbor_usize)
            .copied()
            .unwrap_or(NO_HEAP_INDEX);
        if heap_position == NO_HEAP_INDEX {
            heap_push(
                &mut active.heap,
                &mut active.heap_pos,
                &active.g_score,
                active.grid_width,
                active.request.goal,
                neighbor_index,
            );
        } else {
            heap_sift_up(
                &mut active.heap,
                &mut active.heap_pos,
                &active.g_score,
                active.grid_width,
                active.request.goal,
                usize_of(heap_position),
            );
        }
    }
    None
}

fn unreachable_result(request: &PathRequest, expansions: u32) -> PathResult {
    PathResult {
        unit_id: request.unit_id,
        start: request.start,
        goal: request.goal,
        outcome: PathOutcome::Unreachable,
        path: Vec::new(),
        expansions,
    }
}

fn immediate_outcome(grid: &PathGrid, request: &PathRequest) -> Option<PathResult> {
    let start_passable = grid.is_ground_passable(request.start);
    let goal_passable = grid.is_ground_passable(request.goal);
    let zone_start = grid.zone_of(request.start);
    let zone_goal = grid.zone_of(request.goal);
    if !start_passable || !goal_passable || zone_start != zone_goal {
        return Some(unreachable_result(request, 0));
    }
    if request.start == request.goal {
        return Some(PathResult {
            unit_id: request.unit_id,
            start: request.start,
            goal: request.goal,
            outcome: PathOutcome::Found,
            path: vec![request.start],
            expansions: 0,
        });
    }
    None
}

fn path_terrain_legal(grid: &PathGrid, path: &[PathCell]) -> bool {
    for &cell in path {
        if grid.terrain(cell) != Some(PathTerrain::Clear) {
            return false;
        }
    }
    for pair in path.windows(2) {
        let [a, b] = pair else {
            continue;
        };
        let dx = i64::from(b.x) - i64::from(a.x);
        let dy = i64::from(b.y) - i64::from(a.y);
        if dx != 0 && dy != 0 {
            let ortho_x = PathCell { x: b.x, y: a.y };
            let ortho_y = PathCell { x: a.x, y: b.y };
            if grid.terrain(ortho_x) != Some(PathTerrain::Clear)
                || grid.terrain(ortho_y) != Some(PathTerrain::Clear)
            {
                return false;
            }
        }
    }
    true
}

fn grid_ground_connected(grid: &PathGrid, start: PathCell, goal: PathCell, cells: usize) -> bool {
    if !grid.is_ground_passable(start) || !grid.is_ground_passable(goal) {
        return false;
    }
    if start == goal {
        return true;
    }
    let Some(start_index) = cell_index(grid.width(), grid.height(), start) else {
        return false;
    };
    let Some(goal_index) = cell_index(grid.width(), grid.height(), goal) else {
        return false;
    };
    let mut visited = vec![false; cells];
    let Some(start_flag) = visited.get_mut(usize_of(start_index)) else {
        return false;
    };
    *start_flag = true;
    let mut queue = VecDeque::new();
    queue.push_back(start);
    while let Some(cell) = queue.pop_front() {
        for (dx, dy) in [(1, 0), (0, 1), (-1, 0), (0, -1)] {
            let (Some(nx), Some(ny)) = (cell.x.checked_add(dx), cell.y.checked_add(dy)) else {
                continue;
            };
            let neighbor = PathCell { x: nx, y: ny };
            if !grid.is_ground_passable(neighbor) {
                continue;
            }
            let Some(neighbor_index) = cell_index(grid.width(), grid.height(), neighbor) else {
                continue;
            };
            if neighbor_index == goal_index {
                return true;
            }
            let Some(flag) = visited.get_mut(usize_of(neighbor_index)) else {
                continue;
            };
            if *flag {
                continue;
            }
            *flag = true;
            queue.push_back(neighbor);
        }
    }
    false
}

fn result_outcome_consistent(result: &PathResult, cells_u32: u32) -> bool {
    if result.expansions > cells_u32 {
        return false;
    }
    match result.outcome {
        PathOutcome::Unreachable => result.path.is_empty() && result.expansions == 0,
        PathOutcome::Found if result.start == result.goal => {
            result.path.len() == 1 && result.expansions == 0
        }
        PathOutcome::Found => {
            result.expansions >= u32::try_from(result.path.len()).unwrap_or(u32::MAX)
        }
    }
}

fn result_terrain_compatible(grid: &PathGrid, result: &PathResult) -> bool {
    if !grid.in_bounds(result.start) || !grid.in_bounds(result.goal) {
        return false;
    }
    let cells_u32 = u32::try_from(grid.cell_count()).unwrap_or(u32::MAX);
    if !result_outcome_consistent(result, cells_u32) {
        return false;
    }
    match result.outcome {
        PathOutcome::Unreachable => true,
        PathOutcome::Found => path_terrain_legal(grid, &result.path),
    }
}

fn validate_found_path(grid: &PathGrid, result: &PathResult, cells: usize) -> bool {
    if result.path.is_empty() || result.path.len() > cells {
        return false;
    }
    if result.path.first().copied() != Some(result.start) {
        return false;
    }
    if result.path.last().copied() != Some(result.goal) {
        return false;
    }
    let mut visited = vec![false; cells];
    let mut previous: Option<PathCell> = None;
    for &cell in &result.path {
        if !grid.in_bounds(cell) {
            return false;
        }
        let Some(index) = cell_index(grid.width(), grid.height(), cell) else {
            return false;
        };
        let Some(seen) = visited.get_mut(usize_of(index)) else {
            return false;
        };
        if *seen {
            return false;
        }
        *seen = true;
        if let Some(prev) = previous {
            let dx = i64::from(cell.x) - i64::from(prev.x);
            let dy = i64::from(cell.y) - i64::from(prev.y);
            if dx.abs() > 1 || dy.abs() > 1 || (dx == 0 && dy == 0) {
                return false;
            }
        }
        previous = Some(cell);
    }
    path_terrain_legal(grid, &result.path)
}

fn validate_result(grid: &PathGrid, result: &PathResult, cells: usize, cells_u32: u32) -> bool {
    if !result_outcome_consistent(result, cells_u32) {
        return false;
    }
    match result.outcome {
        PathOutcome::Unreachable => true,
        PathOutcome::Found => validate_found_path(grid, result, cells),
    }
}

fn validate_active(
    grid: &PathGrid,
    snap: &ActivePathSearchSnapshot,
    cells: usize,
    cells_u32: u32,
) -> Result<ActiveSearch, PathfinderError> {
    if cells == 0 || cells_u32 == 0 {
        return Err(PathfinderError::InvalidSnapshot);
    }
    if snap.grid_terrain_fingerprint != grid.terrain_fingerprint() {
        return Err(PathfinderError::InvalidSnapshot);
    }
    let state_matches = snap.grid_state_fingerprint == grid.state_fingerprint();
    if grid.terrain(snap.request.start) != Some(PathTerrain::Clear)
        || grid.terrain(snap.request.goal) != Some(PathTerrain::Clear)
    {
        return Err(PathfinderError::InvalidSnapshot);
    }
    if state_matches
        && (!grid.is_ground_passable(snap.request.start)
            || !grid.is_ground_passable(snap.request.goal)
            || !grid_ground_connected(grid, snap.request.start, snap.request.goal, cells))
    {
        return Err(PathfinderError::InvalidSnapshot);
    }
    if snap.touched.len() > cells || snap.open_heap.len() > cells || snap.expansions > cells_u32 {
        return Err(PathfinderError::InvalidSnapshot);
    }
    if snap.open_heap.is_empty() {
        return Err(PathfinderError::InvalidSnapshot);
    }
    if snap.request.start == snap.request.goal {
        return Err(PathfinderError::InvalidSnapshot);
    }

    let mut g_dense = vec![u32::MAX; cells];
    let mut parent_dense = vec![NO_PARENT; cells];
    let mut closed_dense = vec![false; cells];
    let mut in_heap = vec![false; cells];

    for &heap_index_value in &snap.open_heap {
        if heap_index_value >= cells_u32 {
            return Err(PathfinderError::InvalidSnapshot);
        }
        let Some(flag) = in_heap.get_mut(usize_of(heap_index_value)) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        if *flag {
            return Err(PathfinderError::InvalidSnapshot);
        }
        *flag = true;
    }

    let mut previous_index: Option<u32> = None;
    for record in &snap.touched {
        let index_value = record.cell_index;
        if previous_index.is_some_and(|prev| index_value <= prev) {
            return Err(PathfinderError::InvalidSnapshot);
        }
        previous_index = Some(index_value);
        if index_value >= cells_u32 {
            return Err(PathfinderError::InvalidSnapshot);
        }
        if record.g_score == u32::MAX {
            return Err(PathfinderError::InvalidSnapshot);
        }
        if record.parent != NO_PARENT && record.parent >= cells_u32 {
            return Err(PathfinderError::InvalidSnapshot);
        }
        let index_usize = usize_of(index_value);
        let Some(g_slot) = g_dense.get_mut(index_usize) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        *g_slot = record.g_score;
        let Some(parent_slot) = parent_dense.get_mut(index_usize) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        *parent_slot = record.parent;
        let Some(closed_slot) = closed_dense.get_mut(index_usize) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        *closed_slot = record.closed;
    }

    let mut closed_count: usize = 0;
    for record in &snap.touched {
        let index_usize = usize_of(record.cell_index);
        let Some(&g_value) = g_dense.get(index_usize) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        if g_value == u32::MAX {
            return Err(PathfinderError::InvalidSnapshot);
        }
        let Some(cell_position) = index_to_cell(grid.width(), record.cell_index) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        if grid.terrain(cell_position) != Some(PathTerrain::Clear) {
            return Err(PathfinderError::InvalidSnapshot);
        }
        if state_matches && !grid.is_ground_passable(cell_position) {
            return Err(PathfinderError::InvalidSnapshot);
        }
        let Some(&is_in_heap) = in_heap.get(index_usize) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        let Some(&is_closed) = closed_dense.get(index_usize) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        if is_closed == is_in_heap {
            return Err(PathfinderError::InvalidSnapshot);
        }
        if is_closed {
            closed_count = closed_count.saturating_add(1);
        }
    }
    for &heap_index_value in &snap.open_heap {
        let Some(&g_value) = g_dense.get(usize_of(heap_index_value)) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        if g_value == u32::MAX {
            return Err(PathfinderError::InvalidSnapshot);
        }
    }

    let Some(start_index) = cell_index(grid.width(), grid.height(), snap.request.start) else {
        return Err(PathfinderError::InvalidSnapshot);
    };
    let Some(goal_index) = cell_index(grid.width(), grid.height(), snap.request.goal) else {
        return Err(PathfinderError::InvalidSnapshot);
    };
    let start_usize = usize_of(start_index);
    let Some(&start_g) = g_dense.get(start_usize) else {
        return Err(PathfinderError::InvalidSnapshot);
    };
    let Some(&start_parent) = parent_dense.get(start_usize) else {
        return Err(PathfinderError::InvalidSnapshot);
    };
    if start_g != 0 || start_parent != NO_PARENT {
        return Err(PathfinderError::InvalidSnapshot);
    }

    for record in &snap.touched {
        if record.cell_index == start_index {
            continue;
        }
        let index_usize = usize_of(record.cell_index);
        let Some(&parent_value) = parent_dense.get(index_usize) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        if parent_value == NO_PARENT
            || parent_value >= cells_u32
            || parent_value == record.cell_index
        {
            return Err(PathfinderError::InvalidSnapshot);
        }
        let Some(&parent_g) = g_dense.get(usize_of(parent_value)) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        if parent_g == u32::MAX {
            return Err(PathfinderError::InvalidSnapshot);
        }
        let Some(&parent_closed) = closed_dense.get(usize_of(parent_value)) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        if !parent_closed {
            return Err(PathfinderError::InvalidSnapshot);
        }
        let Some(cell_position) = index_to_cell(grid.width(), record.cell_index) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        let Some(parent_position) = index_to_cell(grid.width(), parent_value) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        let dx = i64::from(cell_position.x) - i64::from(parent_position.x);
        let dy = i64::from(cell_position.y) - i64::from(parent_position.y);
        if dx.abs() > 1 || dy.abs() > 1 || (dx == 0 && dy == 0) {
            return Err(PathfinderError::InvalidSnapshot);
        }
        let diagonal = dx != 0 && dy != 0;
        if diagonal {
            let ortho_x = PathCell {
                x: cell_position.x,
                y: parent_position.y,
            };
            let ortho_y = PathCell {
                x: parent_position.x,
                y: cell_position.y,
            };
            if grid.terrain(ortho_x) != Some(PathTerrain::Clear)
                || grid.terrain(ortho_y) != Some(PathTerrain::Clear)
            {
                return Err(PathfinderError::InvalidSnapshot);
            }
            if state_matches
                && (!grid.is_ground_passable(ortho_x) || !grid.is_ground_passable(ortho_y))
            {
                return Err(PathfinderError::InvalidSnapshot);
            }
        }
        let cost = if diagonal {
            PATHFIND_COST_DIAGONAL
        } else {
            PATHFIND_COST_STRAIGHT
        };
        if parent_g.checked_add(cost) != Some(record.g_score) {
            return Err(PathfinderError::InvalidSnapshot);
        }
    }

    if state_matches {
        for record in &snap.touched {
            if !record.closed {
                continue;
            }
            let Some(cell_position) = index_to_cell(grid.width(), record.cell_index) else {
                return Err(PathfinderError::InvalidSnapshot);
            };
            for (dx, dy) in PATH_NEIGHBORS {
                let nx = i64::from(cell_position.x) + i64::from(dx);
                let ny = i64::from(cell_position.y) + i64::from(dy);
                let (Ok(nx_i32), Ok(ny_i32)) = (i32::try_from(nx), i32::try_from(ny)) else {
                    continue;
                };
                let neighbor = PathCell {
                    x: nx_i32,
                    y: ny_i32,
                };
                if !grid.in_bounds(neighbor) {
                    continue;
                }
                if dx != 0 && dy != 0 {
                    let ortho_x = PathCell {
                        x: nx_i32,
                        y: cell_position.y,
                    };
                    let ortho_y = PathCell {
                        x: cell_position.x,
                        y: ny_i32,
                    };
                    if !grid.is_ground_passable(ortho_x) || !grid.is_ground_passable(ortho_y) {
                        continue;
                    }
                }
                if !grid.is_ground_passable(neighbor) {
                    continue;
                }
                let Some(neighbor_index) = cell_index(grid.width(), grid.height(), neighbor) else {
                    return Err(PathfinderError::InvalidSnapshot);
                };
                let Some(&neighbor_g) = g_dense.get(usize_of(neighbor_index)) else {
                    return Err(PathfinderError::InvalidSnapshot);
                };
                if neighbor_g == u32::MAX {
                    return Err(PathfinderError::InvalidSnapshot);
                }
                let cost = if dx != 0 && dy != 0 {
                    PATHFIND_COST_DIAGONAL
                } else {
                    PATHFIND_COST_STRAIGHT
                };
                let Some(relaxed_g) = record.g_score.checked_add(cost) else {
                    return Err(PathfinderError::InvalidSnapshot);
                };
                if neighbor_g > relaxed_g {
                    return Err(PathfinderError::InvalidSnapshot);
                }
            }
        }
    }

    let Ok(closed_count_u32) = u32::try_from(closed_count) else {
        return Err(PathfinderError::InvalidSnapshot);
    };
    if closed_count_u32 != snap.expansions {
        return Err(PathfinderError::InvalidSnapshot);
    }
    let Some(&start_closed) = closed_dense.get(start_usize) else {
        return Err(PathfinderError::InvalidSnapshot);
    };
    if start_closed != (snap.expansions > 0) {
        return Err(PathfinderError::InvalidSnapshot);
    }
    if snap.expansions == 0 {
        if snap.touched.len() != 1 || snap.open_heap.len() != 1 {
            return Err(PathfinderError::InvalidSnapshot);
        }
        let Some(&only_heap_cell) = snap.open_heap.first() else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        if only_heap_cell != start_index || start_closed {
            return Err(PathfinderError::InvalidSnapshot);
        }
        let Some(only_touched) = snap.touched.first() else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        if only_touched.cell_index != start_index {
            return Err(PathfinderError::InvalidSnapshot);
        }
    }
    let Some(&goal_closed) = closed_dense.get(usize_of(goal_index)) else {
        return Err(PathfinderError::InvalidSnapshot);
    };
    if goal_closed {
        return Err(PathfinderError::InvalidSnapshot);
    }

    for (position, &heap_cell) in snap.open_heap.iter().enumerate().skip(1) {
        let parent_position = (position - 1) / 2;
        let Some(&parent_heap_cell) = snap.open_heap.get(parent_position) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        let Some(cell_position) = index_to_cell(grid.width(), heap_cell) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        let Some(parent_cell_position) = index_to_cell(grid.width(), parent_heap_cell) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        let Some(&heap_g) = g_dense.get(usize_of(heap_cell)) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        let Some(&parent_heap_g) = g_dense.get(usize_of(parent_heap_cell)) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        if heap_g == u32::MAX || parent_heap_g == u32::MAX {
            return Err(PathfinderError::InvalidSnapshot);
        }
        let heap_h = octile_heuristic(cell_position, snap.request.goal);
        let parent_h = octile_heuristic(parent_cell_position, snap.request.goal);
        let heap_f = heap_g
            .checked_add(heap_h)
            .ok_or(PathfinderError::InvalidSnapshot)?;
        let parent_f = parent_heap_g
            .checked_add(parent_h)
            .ok_or(PathfinderError::InvalidSnapshot)?;
        let heap_priority = (heap_f, heap_h, heap_cell);
        let parent_priority = (parent_f, parent_h, parent_heap_cell);
        if parent_priority > heap_priority {
            return Err(PathfinderError::InvalidSnapshot);
        }
    }

    let mut max_closed_f: Option<u32> = None;
    for record in &snap.touched {
        let Some(cell_position) = index_to_cell(grid.width(), record.cell_index) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        let heuristic = octile_heuristic(cell_position, snap.request.goal);
        let Some(total) = record.g_score.checked_add(heuristic) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        if record.closed {
            max_closed_f = Some(max_closed_f.map_or(total, |current| current.max(total)));
        }
    }
    let mut min_open_f: Option<u32> = None;
    for &heap_cell in &snap.open_heap {
        let Some(cell_position) = index_to_cell(grid.width(), heap_cell) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        let Some(&cell_g) = g_dense.get(usize_of(heap_cell)) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        if cell_g == u32::MAX {
            return Err(PathfinderError::InvalidSnapshot);
        }
        let heuristic = octile_heuristic(cell_position, snap.request.goal);
        let Some(total) = cell_g.checked_add(heuristic) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        min_open_f = Some(min_open_f.map_or(total, |current| current.min(total)));
    }
    if let (Some(max_closed), Some(min_open)) = (max_closed_f, min_open_f)
        && max_closed > min_open
    {
        return Err(PathfinderError::InvalidSnapshot);
    }

    let heap = snap.open_heap.clone();
    let mut heap_pos = vec![NO_HEAP_INDEX; cells];
    for (position, &heap_cell) in heap.iter().enumerate() {
        let Some(slot) = heap_pos.get_mut(usize_of(heap_cell)) else {
            return Err(PathfinderError::InvalidSnapshot);
        };
        *slot = u32::try_from(position).unwrap_or(NO_HEAP_INDEX);
    }
    Ok(ActiveSearch {
        request: snap.request.clone(),
        grid_width: grid.width(),
        grid_height: grid.height(),
        grid_terrain_fingerprint: snap.grid_terrain_fingerprint,
        grid_state_fingerprint: snap.grid_state_fingerprint,
        expansions: snap.expansions,
        g_score: g_dense,
        parent: parent_dense,
        closed: closed_dense,
        heap,
        heap_pos,
    })
}

fn outcome_tag(outcome: PathOutcome) -> u8 {
    match outcome {
        PathOutcome::Found => 1,
        PathOutcome::Unreachable => 2,
    }
}

fn write_request_fields(
    w: &mut CanonicalWriter,
    unit_id: EntityId,
    start: PathCell,
    goal: PathCell,
) {
    w.write_u32(unit_id.slot());
    w.write_u32(unit_id.generation());
    w.write_i32(start.x);
    w.write_i32(start.y);
    w.write_i32(goal.x);
    w.write_i32(goal.y);
}

fn write_request(w: &mut CanonicalWriter, request: &PathRequest) {
    write_request_fields(w, request.unit_id, request.start, request.goal);
}

fn touched_records(active: &ActiveSearch) -> Vec<PathSearchCellSnapshot> {
    let mut touched = Vec::new();
    for (index, &g_value) in active.g_score.iter().enumerate() {
        if g_value == u32::MAX {
            continue;
        }
        let Ok(cell_index_value) = u32::try_from(index) else {
            continue;
        };
        touched.push(PathSearchCellSnapshot {
            cell_index: cell_index_value,
            g_score: g_value,
            parent: active.parent.get(index).copied().unwrap_or(NO_PARENT),
            closed: active.closed.get(index).copied().unwrap_or(false),
        });
    }
    touched
}

impl Pathfinder {
    pub fn new() -> Self {
        Self {
            queue: VecDeque::new(),
            active: None,
            results: BTreeMap::new(),
        }
    }

    pub fn pending_len(&self) -> usize {
        self.queue.len()
    }

    pub fn active_request(&self) -> Option<&PathRequest> {
        self.active.as_ref().map(|active| &active.request)
    }

    pub fn result(&self, unit_id: EntityId) -> Option<&PathResult> {
        self.results.get(&unit_id)
    }

    pub fn result_count(&self) -> usize {
        self.results.len()
    }

    pub fn take_result(&mut self, unit_id: EntityId) -> Option<PathResult> {
        self.results.remove(&unit_id)
    }

    pub fn is_grid_compatible(&self, grid: &PathGrid) -> bool {
        self.preflight_grid(grid).is_ok()
    }

    pub fn pending_request(&self, unit_id: EntityId) -> Option<&PathRequest> {
        self.active
            .as_ref()
            .map(|active| &active.request)
            .filter(|request| request.unit_id == unit_id)
            .or_else(|| self.queue.iter().find(|request| request.unit_id == unit_id))
    }

    pub fn cancel(&mut self, unit_id: EntityId) -> bool {
        let mut removed = false;
        if self
            .active
            .as_ref()
            .is_some_and(|active| active.request.unit_id == unit_id)
        {
            self.active = None;
            removed = true;
        }
        let prev_len = self.queue.len();
        self.queue.retain(|request| request.unit_id != unit_id);
        if self.queue.len() != prev_len {
            removed = true;
        }
        if self.results.remove(&unit_id).is_some() {
            removed = true;
        }
        removed
    }

    fn preflight_grid(&self, grid: &PathGrid) -> Result<(), PathfinderError> {
        if self.active.as_ref().is_some_and(|active| {
            active.grid_width != grid.width()
                || active.grid_height != grid.height()
                || active.grid_terrain_fingerprint != grid.terrain_fingerprint()
        }) {
            return Err(PathfinderError::GridMismatch);
        }
        if self
            .queue
            .iter()
            .any(|request| !grid.in_bounds(request.start) || !grid.in_bounds(request.goal))
        {
            return Err(PathfinderError::GridMismatch);
        }
        if self
            .results
            .values()
            .any(|result| !result_terrain_compatible(grid, result))
        {
            return Err(PathfinderError::GridMismatch);
        }
        Ok(())
    }

    pub fn enqueue(
        &mut self,
        grid: &PathGrid,
        request: PathRequest,
    ) -> Result<(), PathfinderError> {
        self.preflight_grid(grid)?;
        if !grid.in_bounds(request.start) || !grid.in_bounds(request.goal) {
            return Err(PathfinderError::OutOfBounds);
        }
        let active_duplicate = self
            .active
            .as_ref()
            .is_some_and(|active| active.request.unit_id == request.unit_id);
        if self
            .queue
            .iter()
            .any(|queued| queued.unit_id == request.unit_id)
            || active_duplicate
            || self.results.contains_key(&request.unit_id)
        {
            return Err(PathfinderError::DuplicateRequest);
        }
        if self.queue.len() >= MAX_PATH_QUEUE_LEN {
            return Err(PathfinderError::QueueFull);
        }
        let active_count = if self.active.is_some() {
            1_usize
        } else {
            0_usize
        };
        let total = self
            .results
            .len()
            .checked_add(self.queue.len())
            .and_then(|count| count.checked_add(active_count))
            .ok_or(PathfinderError::CapacityExceeded)?;
        if total >= MAX_PATH_RESULTS {
            return Err(PathfinderError::CapacityExceeded);
        }
        self.queue.push_back(request);
        Ok(())
    }

    pub fn process_tick(
        &mut self,
        grid: &mut PathGrid,
        budget: u32,
    ) -> Result<u32, PathfinderError> {
        self.preflight_grid(grid)?;
        grid.ensure_zones();

        let current_state_fingerprint = grid.state_fingerprint();
        match self.active.take() {
            Some(active) if active.grid_state_fingerprint == current_state_fingerprint => {
                self.active = Some(active);
            }
            Some(active) => {
                let request = active.request;
                if let Some(result) = immediate_outcome(grid, &request) {
                    self.results.insert(result.unit_id, result);
                } else if let Some(restarted) = make_active(grid, &request) {
                    self.active = Some(restarted);
                } else {
                    let result = unreachable_result(&request, 0);
                    self.results.insert(result.unit_id, result);
                }
            }
            None => {}
        }

        let mut remaining = budget;
        let mut used = 0_u32;
        while remaining > 0 {
            if self.active.is_none() {
                let Some(request) = self.queue.pop_front() else {
                    break;
                };
                if let Some(result) = immediate_outcome(grid, &request) {
                    self.results.insert(result.unit_id, result);
                    continue;
                }
                match make_active(grid, &request) {
                    Some(active) => self.active = Some(active),
                    None => {
                        let result = unreachable_result(&request, 0);
                        self.results.insert(result.unit_id, result);
                        continue;
                    }
                }
            }
            let Some(mut active) = self.active.take() else {
                break;
            };
            if active.heap.is_empty() {
                let result = unreachable_result(&active.request, 0);
                self.results.insert(result.unit_id, result);
                continue;
            }
            remaining = remaining.saturating_sub(1);
            used = used.saturating_add(1);
            match expand_node(&mut active, grid) {
                Some(result) => {
                    self.results.insert(result.unit_id, result);
                }
                None => {
                    if active.heap.is_empty() {
                        let result = unreachable_result(&active.request, 0);
                        self.results.insert(result.unit_id, result);
                    } else {
                        self.active = Some(active);
                    }
                }
            }
        }
        Ok(used)
    }

    pub fn to_snapshot(&self) -> PathfinderSnapshot {
        let active = self.active.as_ref().map(|active| ActivePathSearchSnapshot {
            request: active.request.clone(),
            grid_terrain_fingerprint: active.grid_terrain_fingerprint,
            grid_state_fingerprint: active.grid_state_fingerprint,
            expansions: active.expansions,
            touched: touched_records(active),
            open_heap: active.heap.clone(),
        });
        PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: self.queue.iter().cloned().collect(),
            active,
            results: self.results.values().cloned().collect(),
        }
    }

    pub fn from_snapshot(
        grid: &PathGrid,
        snap: &PathfinderSnapshot,
    ) -> Result<Self, PathfinderError> {
        if snap.format_version != PATHFINDER_SNAPSHOT_FORMAT_VERSION {
            return Err(PathfinderError::InvalidSnapshot);
        }
        if snap.queue.len() > MAX_PATH_QUEUE_LEN || snap.results.len() > MAX_PATH_RESULTS {
            return Err(PathfinderError::InvalidSnapshot);
        }
        let active_count = if snap.active.is_some() {
            1_usize
        } else {
            0_usize
        };
        let total = snap
            .queue
            .len()
            .checked_add(snap.results.len())
            .and_then(|count| count.checked_add(active_count))
            .ok_or(PathfinderError::InvalidSnapshot)?;
        if total > MAX_PATH_RESULTS {
            return Err(PathfinderError::InvalidSnapshot);
        }
        for request in &snap.queue {
            if !grid.in_bounds(request.start) || !grid.in_bounds(request.goal) {
                return Err(PathfinderError::InvalidSnapshot);
            }
        }
        let active_out_of_bounds = snap.active.as_ref().is_some_and(|active| {
            !grid.in_bounds(active.request.start) || !grid.in_bounds(active.request.goal)
        });
        if active_out_of_bounds {
            return Err(PathfinderError::InvalidSnapshot);
        }
        for result in &snap.results {
            if !grid.in_bounds(result.start) || !grid.in_bounds(result.goal) {
                return Err(PathfinderError::InvalidSnapshot);
            }
        }
        let cells = grid.cell_count();
        let cells_u32 = u32::try_from(cells).unwrap_or(u32::MAX);

        let mut seen: BTreeSet<EntityId> = BTreeSet::new();
        for request in &snap.queue {
            if !seen.insert(request.unit_id) {
                return Err(PathfinderError::InvalidSnapshot);
            }
        }
        if snap
            .active
            .as_ref()
            .is_some_and(|active| !seen.insert(active.request.unit_id))
        {
            return Err(PathfinderError::InvalidSnapshot);
        }
        let mut previous_result_id: Option<EntityId> = None;
        for result in &snap.results {
            if previous_result_id.is_some_and(|previous| result.unit_id <= previous) {
                return Err(PathfinderError::InvalidSnapshot);
            }
            previous_result_id = Some(result.unit_id);
            if !seen.insert(result.unit_id) {
                return Err(PathfinderError::InvalidSnapshot);
            }
        }

        for result in &snap.results {
            if !validate_result(grid, result, cells, cells_u32) {
                return Err(PathfinderError::InvalidSnapshot);
            }
        }

        let active = snap
            .active
            .as_ref()
            .map(|active_snap| validate_active(grid, active_snap, cells, cells_u32))
            .transpose()?;

        let queue: VecDeque<PathRequest> = snap.queue.iter().cloned().collect();
        let mut results: BTreeMap<EntityId, PathResult> = BTreeMap::new();
        for result in &snap.results {
            results.insert(result.unit_id, result.clone());
        }
        Ok(Self {
            queue,
            active,
            results,
        })
    }

    pub fn write_canonical(&self, w: &mut CanonicalWriter) {
        w.write_u32(u32::try_from(self.queue.len()).unwrap_or(u32::MAX));
        for request in &self.queue {
            write_request(w, request);
        }
        w.write_bool(self.active.is_some());
        if let Some(active) = &self.active {
            write_request(w, &active.request);
            w.write_u64(active.grid_terrain_fingerprint);
            w.write_u64(active.grid_state_fingerprint);
            w.write_u32(active.expansions);
            let touched_count = active
                .g_score
                .iter()
                .filter(|g_value| **g_value != u32::MAX)
                .count();
            w.write_u32(u32::try_from(touched_count).unwrap_or(u32::MAX));
            for (index, &g_value) in active.g_score.iter().enumerate() {
                if g_value == u32::MAX {
                    continue;
                }
                let Ok(cell_index_value) = u32::try_from(index) else {
                    continue;
                };
                w.write_u32(cell_index_value);
                w.write_u32(g_value);
                w.write_u32(active.parent.get(index).copied().unwrap_or(NO_PARENT));
                w.write_bool(active.closed.get(index).copied().unwrap_or(false));
            }
            w.write_u32(u32::try_from(active.heap.len()).unwrap_or(u32::MAX));
            for &heap_cell in &active.heap {
                w.write_u32(heap_cell);
            }
        }
        w.write_u32(u32::try_from(self.results.len()).unwrap_or(u32::MAX));
        for result in self.results.values() {
            write_request_fields(w, result.unit_id, result.start, result.goal);
            w.write_u8(outcome_tag(result.outcome));
            w.write_u32(result.expansions);
            w.write_u32(u32::try_from(result.path.len()).unwrap_or(u32::MAX));
            for &path_cell in &result.path {
                w.write_i32(path_cell.x);
                w.write_i32(path_cell.y);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::path_grid::PathTerrain::{Clear, Water};

    fn cell(x: i32, y: i32) -> PathCell {
        PathCell { x, y }
    }

    fn request(slot: u32, generation: u32, sx: i32, sy: i32, gx: i32, gy: i32) -> PathRequest {
        PathRequest {
            unit_id: EntityId::new(slot, generation),
            start: cell(sx, sy),
            goal: cell(gx, gy),
        }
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

    fn walled_six_by_six() -> Result<PathGrid, String> {
        let mut terrain = vec![Clear; 36];
        for y in 0..5_usize {
            let index = y * 6 + 3;
            if let Some(slot) = terrain.get_mut(index) {
                *slot = Water;
            }
        }
        grid_of(6, 6, terrain)
    }

    fn canonical_bytes(pf: &Pathfinder) -> Vec<u8> {
        let mut w = CanonicalWriter::new();
        pf.write_canonical(&mut w);
        w.as_slice().to_vec()
    }

    fn enqueue_ok(pf: &mut Pathfinder, grid: &PathGrid, req: PathRequest) -> Result<(), String> {
        pf.enqueue(grid, req).map_err(|e| e.to_string())
    }

    fn process_ok(pf: &mut Pathfinder, grid: &mut PathGrid, budget: u32) -> Result<u32, String> {
        pf.process_tick(grid, budget).map_err(|e| e.to_string())
    }

    fn cell_index_of(grid: &PathGrid, position: PathCell) -> Result<u32, String> {
        let x = u32::try_from(position.x).map_err(|_| "cell x must fit u32".to_string())?;
        let y = u32::try_from(position.y).map_err(|_| "cell y must fit u32".to_string())?;
        y.checked_mul(grid.width())
            .and_then(|row| row.checked_add(x))
            .ok_or_else(|| "cell index overflow".to_string())
    }

    #[test]
    fn pathfinder_costs_heuristic_and_constants() {
        assert_eq!(PATHFIND_COST_STRAIGHT, 1_000);
        assert_eq!(PATHFIND_COST_DIAGONAL, 1_414);
        assert_eq!(MAX_EXPANSIONS_PER_TICK, 30_000);
        assert_eq!(MAX_PATH_QUEUE_LEN, 512);
        assert_eq!(MAX_PATH_RESULTS, 1_024);
        assert_eq!(PATHFINDER_SNAPSHOT_FORMAT_VERSION, 1);

        let cases = [
            ((0, 0), (0, 0), 0_u32),
            ((0, 0), (3, 0), 3_000),
            ((0, 0), (0, 4), 4_000),
            ((0, 0), (3, 2), 3_828),
            ((0, 0), (2, 3), 3_828),
            ((2, 1), (0, 0), 2_414),
        ];
        for ((ax, ay), (bx, by), expected) in cases {
            let a = cell(ax, ay);
            let b = cell(bx, by);
            assert_eq!(octile_heuristic(a, b), expected, "({ax},{ay})->({bx},{by})");
            assert_eq!(
                octile_heuristic(b, a),
                expected,
                "symmetry ({bx},{by})->({ax},{ay})"
            );
        }
        let origin = cell(0, 0);
        let mut previous = 0_u32;
        for dx in 0..=8_i32 {
            let h = octile_heuristic(origin, cell(dx, 3));
            assert!(h >= previous, "not monotonic at dx={dx}");
            previous = h;
        }
    }

    #[test]
    fn pathfinder_tie_break_and_optimal_path() -> Result<(), String> {
        let mut grid = all_clear(4, 3)?;
        let mut pf = Pathfinder::new();
        let id = EntityId::new(0, 1);
        enqueue_ok(&mut pf, &grid, request(0, 1, 0, 0, 2, 1))?;
        let used = process_ok(&mut pf, &mut grid, 100)?;
        assert_eq!(used, 3);
        let expected = PathResult {
            unit_id: id,
            start: cell(0, 0),
            goal: cell(2, 1),
            outcome: PathOutcome::Found,
            path: vec![cell(0, 0), cell(1, 1), cell(2, 1)],
            expansions: 3,
        };
        assert_eq!(pf.active_request(), None);
        assert_eq!(pf.pending_len(), 0);
        assert_eq!(pf.result_count(), 1);
        assert_eq!(pf.result(id), Some(&expected));
        assert_eq!(pf.take_result(id), Some(expected));
        assert_eq!(pf.take_result(id), None);
        assert_eq!(pf.result_count(), 0);

        let mut grid2 = all_clear(2, 2)?;
        let mut pf2 = Pathfinder::new();
        enqueue_ok(&mut pf2, &grid2, request(0, 1, 0, 0, 1, 1))?;
        assert_eq!(process_ok(&mut pf2, &mut grid2, 100)?, 2);
        let result2 = pf2
            .result(EntityId::new(0, 1))
            .ok_or_else(|| "missing 2x2 result".to_string())?;
        assert_eq!(result2.outcome, PathOutcome::Found);
        assert_eq!(result2.path, vec![cell(0, 0), cell(1, 1)]);
        assert_eq!(result2.expansions, 2);

        let mut cut_grid = grid_of(2, 2, vec![Clear, Water, Clear, Clear])?;
        let mut pf_cut = Pathfinder::new();
        enqueue_ok(&mut pf_cut, &cut_grid, request(0, 1, 0, 0, 1, 1))?;
        assert_eq!(process_ok(&mut pf_cut, &mut cut_grid, 100)?, 3);
        let cut_result = pf_cut
            .result(EntityId::new(0, 1))
            .ok_or_else(|| "missing no-corner-cut result".to_string())?;
        assert_eq!(cut_result.outcome, PathOutcome::Found);
        assert_eq!(cut_result.path, vec![cell(0, 0), cell(0, 1), cell(1, 1)]);
        assert_eq!(cut_result.expansions, 3);

        let mut split_grid = grid_of(2, 2, vec![Clear, Water, Water, Clear])?;
        let mut pf_split = Pathfinder::new();
        enqueue_ok(&mut pf_split, &split_grid, request(0, 1, 0, 0, 1, 1))?;
        assert_eq!(process_ok(&mut pf_split, &mut split_grid, 100)?, 0);
        let split_result = pf_split
            .result(EntityId::new(0, 1))
            .ok_or_else(|| "missing split result".to_string())?;
        assert_eq!(split_result.outcome, PathOutcome::Unreachable);
        assert!(split_result.path.is_empty());
        assert_eq!(split_result.expansions, 0);

        let mut partial_grid = all_clear(4, 3)?;
        let mut pf_partial = Pathfinder::new();
        let partial_req = request(0, 1, 0, 0, 2, 1);
        enqueue_ok(&mut pf_partial, &partial_grid, partial_req.clone())?;
        assert_eq!(process_ok(&mut pf_partial, &mut partial_grid, 1)?, 1);
        assert_eq!(pf_partial.active_request(), Some(&partial_req));
        let partial_snap = pf_partial.to_snapshot();
        let active_snap = partial_snap
            .active
            .as_ref()
            .ok_or_else(|| "expected active snapshot".to_string())?;
        assert_eq!(
            active_snap.grid_terrain_fingerprint,
            partial_grid.terrain_fingerprint()
        );
        assert_eq!(
            active_snap.grid_state_fingerprint,
            partial_grid.state_fingerprint()
        );
        Ok(())
    }

    #[test]
    fn pathfinder_fifo_budget_and_resume_snapshot_parity() -> Result<(), String> {
        let mut grid = walled_six_by_six()?;
        let base_grid = grid.clone();
        let mut pf = Pathfinder::new();
        let req_a = request(0, 1, 0, 2, 5, 2);
        let req_b = request(1, 1, 0, 0, 5, 0);
        let id_a = req_a.unit_id;
        let id_b = req_b.unit_id;
        enqueue_ok(&mut pf, &grid, req_a.clone())?;
        enqueue_ok(&mut pf, &grid, req_b.clone())?;

        assert_eq!(process_ok(&mut pf, &mut grid, 1)?, 1);
        assert_eq!(pf.active_request(), Some(&req_a));
        assert_eq!(pf.pending_len(), 1);
        let snap_after_1 = pf.to_snapshot();
        let active_after_1 = snap_after_1
            .active
            .as_ref()
            .ok_or_else(|| "expected active search after one expansion".to_string())?;
        assert_eq!(
            active_after_1.grid_terrain_fingerprint,
            grid.terrain_fingerprint()
        );
        assert_eq!(
            active_after_1.grid_state_fingerprint,
            grid.state_fingerprint()
        );
        assert_eq!(process_ok(&mut pf, &mut grid, 2)?, 2);
        assert_eq!(pf.active_request(), Some(&req_a));
        assert_eq!(pf.pending_len(), 1);

        let before_zero = pf.to_snapshot();
        let blocker_cell = cell(0, 5);
        grid.stamp_blocker_rect(blocker_cell, blocker_cell)
            .map_err(|e| e.to_string())?;
        grid.clear_blocker_rect(blocker_cell, blocker_cell)
            .map_err(|e| e.to_string())?;
        assert!(grid.zones_dirty());
        assert_eq!(process_ok(&mut pf, &mut grid, 0)?, 0);
        assert!(!grid.zones_dirty());
        assert_eq!(pf.to_snapshot(), before_zero);

        let mut dirty_grid = all_clear(4, 3)?;
        dirty_grid
            .stamp_blocker_rect(cell(1, 1), cell(1, 1))
            .map_err(|e| e.to_string())?;
        assert!(dirty_grid.zones_dirty());
        let mut idle_pf = Pathfinder::new();
        enqueue_ok(&mut idle_pf, &dirty_grid, request(0, 1, 0, 0, 2, 2))?;
        let idle_before = idle_pf.to_snapshot();
        assert_eq!(process_ok(&mut idle_pf, &mut dirty_grid, 0)?, 0);
        assert!(!dirty_grid.zones_dirty());
        assert_eq!(idle_pf.pending_len(), 1);
        assert_eq!(idle_pf.to_snapshot(), idle_before);

        let snap = pf.to_snapshot();
        let active_snap = snap
            .active
            .as_ref()
            .ok_or_else(|| "expected active snapshot before continuation".to_string())?;
        assert!(active_snap.expansions > 0);
        assert!(active_snap.touched.len() > 1);
        assert!(active_snap.open_heap.len() >= 2);
        assert_eq!(
            active_snap.grid_terrain_fingerprint,
            grid.terrain_fingerprint()
        );
        assert_eq!(active_snap.grid_state_fingerprint, grid.state_fingerprint());
        let json = serde_json::to_string(&snap).map_err(|e| e.to_string())?;
        let parsed: PathfinderSnapshot = serde_json::from_str(&json).map_err(|e| e.to_string())?;
        assert_eq!(parsed, snap);
        let mut pf_b = Pathfinder::from_snapshot(&grid, &parsed).map_err(|e| e.to_string())?;
        assert_eq!(pf_b.to_snapshot(), snap);
        assert_eq!(canonical_bytes(&pf_b), canonical_bytes(&pf));

        let budgets = [1_u32, 2, 3, 5, 7];
        let mut observed_used: Vec<u32> = Vec::new();
        let mut observed_active = pf.active_request().is_some();
        let mut iterations = 0_usize;
        while pf.pending_len() > 0 || pf.active_request().is_some() {
            if iterations >= 10_000 {
                return Err("pathfinder did not become idle".to_string());
            }
            let budget = budgets
                .get(iterations % budgets.len())
                .copied()
                .ok_or_else(|| "budget index".to_string())?;
            let used_a = process_ok(&mut pf, &mut grid, budget)?;
            let used_b = process_ok(&mut pf_b, &mut grid, budget)?;
            assert_eq!(used_a, used_b, "used mismatch at iteration {iterations}");
            if !observed_used.contains(&used_a) {
                observed_used.push(used_a);
            }
            if pf.active_request().is_some() || pf_b.active_request().is_some() {
                observed_active = true;
            }
            assert_eq!(
                pf.to_snapshot(),
                pf_b.to_snapshot(),
                "snapshot mismatch at iteration {iterations}"
            );
            assert_eq!(
                canonical_bytes(&pf),
                canonical_bytes(&pf_b),
                "canonical mismatch at iteration {iterations}"
            );
            iterations += 1;
        }
        assert!(iterations > 0);
        assert!(observed_active);
        assert!(
            observed_used.len() >= 2,
            "expected distinct used values, got {observed_used:?}"
        );
        assert_eq!(pf.pending_len(), 0);
        assert_eq!(pf.active_request(), None);
        assert_eq!(pf_b.pending_len(), 0);
        assert_eq!(pf_b.active_request(), None);
        assert_eq!(pf.to_snapshot(), pf_b.to_snapshot());
        assert_eq!(canonical_bytes(&pf), canonical_bytes(&pf_b));
        assert_eq!(pf.result_count(), 2);
        let result_a = pf
            .result(id_a)
            .ok_or_else(|| "missing result A".to_string())?;
        let result_a_b = pf_b
            .result(id_a)
            .ok_or_else(|| "missing result A in B".to_string())?;
        assert_eq!(result_a, result_a_b);
        assert_eq!(result_a.outcome, PathOutcome::Found);
        assert!(!result_a.path.is_empty());
        assert_eq!(result_a.expansions, 22);
        assert_eq!(result_a.path.first().copied(), Some(req_a.start));
        assert_eq!(result_a.path.last().copied(), Some(req_a.goal));
        let result_b = pf
            .result(id_b)
            .ok_or_else(|| "missing result B".to_string())?;
        assert_eq!(result_b.outcome, PathOutcome::Found);
        assert!(!result_b.path.is_empty());
        assert_eq!(result_b.expansions, 25);
        assert_eq!(result_b.path.first().copied(), Some(req_b.start));
        assert_eq!(result_b.path.last().copied(), Some(req_b.goal));
        assert_eq!(pf.to_snapshot().results, pf_b.to_snapshot().results);

        let budgeted_snapshot = pf.to_snapshot();
        let budgeted_bytes = canonical_bytes(&pf);
        assert_eq!(pf.take_result(id_a), pf_b.take_result(id_a));
        assert_eq!(pf.take_result(id_b), pf_b.take_result(id_b));
        assert_eq!(pf.to_snapshot(), pf_b.to_snapshot());

        let mut control_grid = base_grid.clone();
        let mut control = Pathfinder::new();
        enqueue_ok(&mut control, &control_grid, req_a)?;
        enqueue_ok(&mut control, &control_grid, req_b)?;
        let control_used = process_ok(&mut control, &mut control_grid, 100_000)?;
        assert_eq!(control_used, 47);
        assert_eq!(control.pending_len(), 0);
        assert_eq!(control.active_request(), None);
        assert_eq!(control.to_snapshot(), budgeted_snapshot);
        assert_eq!(control.to_snapshot().results, budgeted_snapshot.results);
        assert_eq!(canonical_bytes(&control), budgeted_bytes);
        Ok(())
    }

    #[test]
    fn pathfinder_grid_mutation_restarts_active_search() -> Result<(), String> {
        let mut g2 = all_clear(2, 2)?;
        let mut pf = Pathfinder::new();
        enqueue_ok(&mut pf, &g2, request(0, 1, 0, 0, 1, 1))?;
        assert_eq!(process_ok(&mut pf, &mut g2, 1)?, 1);
        let active_req = pf
            .active_request()
            .ok_or_else(|| "expected active request".to_string())?;
        assert_eq!(active_req.unit_id, EntityId::new(0, 1));
        let pf_before = pf.to_snapshot();
        let g2_before = g2.to_snapshot();

        let mut g_other = all_clear(5, 4)?;
        g_other
            .stamp_blocker_rect(cell(0, 0), cell(0, 0))
            .map_err(|e| e.to_string())?;
        assert!(g_other.zones_dirty());
        let other_before = g_other.to_snapshot();
        assert_eq!(
            pf.process_tick(&mut g_other, 10),
            Err(PathfinderError::GridMismatch)
        );
        assert_eq!(pf.to_snapshot(), pf_before);
        assert_eq!(g2.to_snapshot(), g2_before);
        assert_eq!(g_other.to_snapshot(), other_before);

        let mut g_alt = grid_of(2, 2, vec![Clear, Water, Clear, Clear])?;
        let alt_before = g_alt.to_snapshot();
        assert_eq!(
            pf.process_tick(&mut g_alt, 10),
            Err(PathfinderError::GridMismatch)
        );
        assert_eq!(pf.to_snapshot(), pf_before);
        assert_eq!(g2.to_snapshot(), g2_before);
        assert_eq!(g_alt.to_snapshot(), alt_before);

        let mut ga_active = all_clear(2, 1)?;
        let mut pf_enqueue_active = Pathfinder::new();
        enqueue_ok(
            &mut pf_enqueue_active,
            &ga_active,
            request(0, 1, 0, 0, 1, 0),
        )?;
        assert_eq!(process_ok(&mut pf_enqueue_active, &mut ga_active, 1)?, 1);
        assert!(pf_enqueue_active.active_request().is_some());
        let active_before = pf_enqueue_active.to_snapshot();
        let ga_active_before = ga_active.to_snapshot();
        let gb_cross = all_clear(5, 1)?;
        let gb_cross_before = gb_cross.to_snapshot();
        let cross_request = PathRequest {
            unit_id: EntityId::new(1, 1),
            start: cell(4, 0),
            goal: cell(4, 0),
        };
        assert_eq!(
            pf_enqueue_active.enqueue(&gb_cross, cross_request),
            Err(PathfinderError::GridMismatch)
        );
        assert_eq!(pf_enqueue_active.to_snapshot(), active_before);
        assert_eq!(ga_active.to_snapshot(), ga_active_before);
        assert_eq!(gb_cross.to_snapshot(), gb_cross_before);
        let restored_on_a =
            Pathfinder::from_snapshot(&ga_active, &active_before).map_err(|e| e.to_string())?;
        assert_eq!(restored_on_a.to_snapshot(), active_before);
        assert_eq!(process_ok(&mut pf_enqueue_active, &mut ga_active, 100)?, 1);
        let active_result = pf_enqueue_active
            .result(EntityId::new(0, 1))
            .ok_or_else(|| "missing continued active result".to_string())?;
        assert_eq!(active_result.outcome, PathOutcome::Found);
        assert_eq!(active_result.path, vec![cell(0, 0), cell(1, 0)]);
        enqueue_ok(
            &mut pf_enqueue_active,
            &ga_active,
            request(1, 1, 0, 0, 1, 0),
        )?;
        assert_eq!(pf_enqueue_active.pending_len(), 1);

        let ga_queue = all_clear(5, 1)?;
        let mut pf_queue_cross = Pathfinder::new();
        enqueue_ok(&mut pf_queue_cross, &ga_queue, request(0, 1, 4, 0, 4, 0))?;
        let queue_cross_before = pf_queue_cross.to_snapshot();
        let gb_small = all_clear(2, 1)?;
        let gb_small_before = gb_small.to_snapshot();
        assert_eq!(
            pf_queue_cross.enqueue(&gb_small, request(1, 1, 0, 0, 1, 0)),
            Err(PathfinderError::GridMismatch)
        );
        assert_eq!(pf_queue_cross.to_snapshot(), queue_cross_before);
        assert_eq!(gb_small.to_snapshot(), gb_small_before);
        enqueue_ok(&mut pf_queue_cross, &ga_queue, request(1, 1, 0, 0, 1, 0))?;
        assert_eq!(pf_queue_cross.pending_len(), 2);

        let mut ga_result = all_clear(3, 1)?;
        let mut pf_result_cross = Pathfinder::new();
        enqueue_ok(&mut pf_result_cross, &ga_result, request(0, 1, 0, 0, 2, 0))?;
        assert_eq!(process_ok(&mut pf_result_cross, &mut ga_result, 100)?, 3);
        let result_cross_before = pf_result_cross.to_snapshot();
        let gc_bad_terrain = grid_of(3, 1, vec![Clear, Water, Clear])?;
        let gc_bad_terrain_before = gc_bad_terrain.to_snapshot();
        assert_eq!(
            pf_result_cross.enqueue(&gc_bad_terrain, request(1, 1, 0, 0, 0, 0)),
            Err(PathfinderError::GridMismatch)
        );
        assert_eq!(pf_result_cross.to_snapshot(), result_cross_before);
        assert_eq!(gc_bad_terrain.to_snapshot(), gc_bad_terrain_before);
        enqueue_ok(&mut pf_result_cross, &ga_result, request(1, 1, 0, 0, 0, 0))?;
        assert_eq!(pf_result_cross.pending_len(), 1);

        let mut g_a = all_clear(5, 1)?;
        let mut pf_res = Pathfinder::new();
        enqueue_ok(&mut pf_res, &g_a, request(0, 1, 4, 0, 4, 0))?;
        assert_eq!(process_ok(&mut pf_res, &mut g_a, 1)?, 0);
        let res_before = pf_res.to_snapshot();
        let mut g_b = all_clear(2, 1)?;
        let g_b_before = g_b.to_snapshot();
        assert_eq!(
            pf_res.process_tick(&mut g_b, 10),
            Err(PathfinderError::GridMismatch)
        );
        assert_eq!(pf_res.to_snapshot(), res_before);
        assert_eq!(g_b.to_snapshot(), g_b_before);
        let restored_res =
            Pathfinder::from_snapshot(&g_a, &res_before).map_err(|e| e.to_string())?;
        assert_eq!(restored_res.to_snapshot(), res_before);

        let mut g_a2 = all_clear(5, 1)?;
        let mut pf_mixed = Pathfinder::new();
        enqueue_ok(&mut pf_mixed, &g_a2, request(0, 1, 0, 0, 1, 0))?;
        assert_eq!(process_ok(&mut pf_mixed, &mut g_a2, 1)?, 1);
        enqueue_ok(&mut pf_mixed, &g_a2, request(1, 1, 4, 0, 4, 0))?;
        let mixed_before = pf_mixed.to_snapshot();
        let g_a2_before = g_a2.to_snapshot();
        let mut g_b2 = all_clear(2, 1)?;
        let g_b2_before = g_b2.to_snapshot();
        assert_eq!(
            pf_mixed.process_tick(&mut g_b2, 10),
            Err(PathfinderError::GridMismatch)
        );
        assert_eq!(pf_mixed.to_snapshot(), mixed_before);
        assert_eq!(g_a2.to_snapshot(), g_a2_before);
        assert_eq!(g_b2.to_snapshot(), g_b2_before);

        let mut g_a3 = all_clear(5, 1)?;
        let mut pf_queue_only = Pathfinder::new();
        enqueue_ok(&mut pf_queue_only, &g_a3, request(0, 1, 4, 0, 4, 0))?;
        let queue_only_before = pf_queue_only.to_snapshot();
        let mut g_b3 = all_clear(2, 1)?;
        let g_b3_before = g_b3.to_snapshot();
        assert_eq!(
            pf_queue_only.process_tick(&mut g_b3, 10),
            Err(PathfinderError::GridMismatch)
        );
        assert_eq!(pf_queue_only.to_snapshot(), queue_only_before);
        assert_eq!(g_b3.to_snapshot(), g_b3_before);
        assert_eq!(process_ok(&mut pf_queue_only, &mut g_a3, 10)?, 0);
        assert_eq!(pf_queue_only.pending_len(), 0);
        assert_eq!(pf_queue_only.result_count(), 1);
        let restored_queue_only =
            Pathfinder::from_snapshot(&g_a3, &queue_only_before).map_err(|e| e.to_string())?;
        assert_eq!(restored_queue_only.to_snapshot(), queue_only_before);

        let cap_rows = [
            [Clear, Clear, Clear, Water],
            [Water, Clear, Clear, Clear],
            [Water, Clear, Clear, Clear],
            [Clear, Clear, Water, Clear],
            [Clear, Water, Clear, Clear],
            [Clear, Clear, Water, Clear],
        ];
        let cap_terrain: Vec<PathTerrain> = cap_rows.into_iter().flatten().collect();
        let mut grid_a = grid_of(4, 6, cap_terrain)?;
        let mut pf_cap = Pathfinder::new();
        enqueue_ok(&mut pf_cap, &grid_a, request(0, 1, 0, 0, 1, 5))?;
        let cap_used = process_ok(&mut pf_cap, &mut grid_a, 1_000)?;
        assert_eq!(cap_used, 14);
        let cap_result = pf_cap
            .result(EntityId::new(0, 1))
            .ok_or_else(|| "missing expansion-cap result".to_string())?;
        assert_eq!(cap_result.outcome, PathOutcome::Found);
        assert_eq!(cap_result.path.len(), 9);
        assert_eq!(cap_result.expansions, 14);
        let cap_snapshot = pf_cap.to_snapshot();
        let grid_b = all_clear(2, 6)?;
        assert_eq!(
            Pathfinder::from_snapshot(&grid_b, &cap_snapshot).err(),
            Some(PathfinderError::InvalidSnapshot)
        );
        let mut pf_cap_enqueue = pf_cap.clone();
        assert_eq!(
            pf_cap_enqueue.enqueue(&grid_b, request(1, 1, 0, 0, 1, 5)),
            Err(PathfinderError::GridMismatch)
        );
        assert_eq!(pf_cap_enqueue.to_snapshot(), cap_snapshot);
        let mut pf_cap_tick = pf_cap.clone();
        let mut grid_b_clone = grid_b.clone();
        let grid_b_before = grid_b_clone.to_snapshot();
        assert_eq!(
            pf_cap_tick.process_tick(&mut grid_b_clone, 0),
            Err(PathfinderError::GridMismatch)
        );
        assert_eq!(pf_cap_tick.to_snapshot(), cap_snapshot);
        assert_eq!(grid_b_clone.to_snapshot(), grid_b_before);
        let restored_cap =
            Pathfinder::from_snapshot(&grid_a, &cap_snapshot).map_err(|e| e.to_string())?;
        assert_eq!(restored_cap.to_snapshot(), cap_snapshot);
        let mut pf_cap_same = pf_cap.clone();
        enqueue_ok(&mut pf_cap_same, &grid_a, request(1, 1, 0, 0, 0, 0))?;
        assert_eq!(process_ok(&mut pf_cap_same, &mut grid_a, 1)?, 0);
        assert_eq!(pf_cap_same.result_count(), 2);

        let mut g3 = all_clear(3, 1)?;
        let mut pf_stale = Pathfinder::new();
        enqueue_ok(&mut pf_stale, &g3, request(0, 1, 0, 0, 2, 0))?;
        assert_eq!(process_ok(&mut pf_stale, &mut g3, 1)?, 1);
        assert!(pf_stale.active_request().is_some());
        let stale = pf_stale.to_snapshot();
        assert!(stale.active.is_some());
        g3.stamp_blocker_rect(cell(1, 0), cell(1, 0))
            .map_err(|e| e.to_string())?;
        assert!(g3.zones_dirty());
        let mut restored_stale =
            Pathfinder::from_snapshot(&g3, &stale).map_err(|e| e.to_string())?;
        assert_eq!(restored_stale.to_snapshot(), stale);
        assert_eq!(process_ok(&mut pf_stale, &mut g3, 0)?, 0);
        assert!(!g3.zones_dirty());
        assert_eq!(pf_stale.active_request(), None);
        assert_eq!(pf_stale.pending_len(), 0);
        let stale_result = pf_stale
            .result(EntityId::new(0, 1))
            .ok_or_else(|| "missing stale result".to_string())?;
        assert_eq!(stale_result.outcome, PathOutcome::Unreachable);
        assert!(stale_result.path.is_empty());
        assert_eq!(stale_result.expansions, 0);
        assert!(!stale_result.path.contains(&cell(1, 0)));
        assert_eq!(process_ok(&mut restored_stale, &mut g3, 0)?, 0);
        assert_eq!(restored_stale.to_snapshot(), pf_stale.to_snapshot());
        assert_eq!(canonical_bytes(&restored_stale), canonical_bytes(&pf_stale));

        let mut g32 = all_clear(3, 2)?;
        let mut pf_alt = Pathfinder::new();
        let alt_req = request(0, 1, 0, 0, 2, 0);
        enqueue_ok(&mut pf_alt, &g32, alt_req.clone())?;
        assert_eq!(process_ok(&mut pf_alt, &mut g32, 1)?, 1);
        assert!(pf_alt.active_request().is_some());
        g32.stamp_blocker_rect(cell(1, 0), cell(1, 0))
            .map_err(|e| e.to_string())?;
        let used_after_restart = process_ok(&mut pf_alt, &mut g32, 100)?;
        assert!(used_after_restart > 0);
        let alt_result = pf_alt
            .result(EntityId::new(0, 1))
            .ok_or_else(|| "missing alternate result".to_string())?;
        assert_eq!(alt_result.outcome, PathOutcome::Found);
        assert_eq!(alt_result.path.first().copied(), Some(alt_req.start));
        assert_eq!(alt_result.path.last().copied(), Some(alt_req.goal));
        assert!(!alt_result.path.contains(&cell(1, 0)));
        for pair in alt_result.path.windows(2) {
            let [a, b] = pair else {
                continue;
            };
            let dx = i64::from(b.x) - i64::from(a.x);
            let dy = i64::from(b.y) - i64::from(a.y);
            assert!(
                dx.abs() <= 1 && dy.abs() <= 1 && !(dx == 0 && dy == 0),
                "non-adjacent step"
            );
            if dx != 0 && dy != 0 {
                assert_ne!(cell(b.x, a.y), cell(1, 0));
                assert_ne!(cell(a.x, b.y), cell(1, 0));
            }
        }
        let mut control_grid = all_clear(3, 2)?;
        control_grid
            .stamp_blocker_rect(cell(1, 0), cell(1, 0))
            .map_err(|e| e.to_string())?;
        let mut control_pf = Pathfinder::new();
        enqueue_ok(&mut control_pf, &control_grid, alt_req)?;
        assert_eq!(
            process_ok(&mut control_pf, &mut control_grid, 100)?,
            used_after_restart
        );
        let control_result = control_pf
            .result(EntityId::new(0, 1))
            .ok_or_else(|| "missing control result".to_string())?;
        assert_eq!(alt_result, control_result);

        let mut stamp_grid = all_clear(3, 2)?;
        let mut pf_stamp = Pathfinder::new();
        enqueue_ok(&mut pf_stamp, &stamp_grid, request(0, 1, 0, 0, 2, 1))?;
        assert_eq!(process_ok(&mut pf_stamp, &mut stamp_grid, 1)?, 1);
        let snapshot_before_mutation = pf_stamp.to_snapshot();
        let mut twin_pf = Pathfinder::from_snapshot(&stamp_grid, &snapshot_before_mutation)
            .map_err(|e| e.to_string())?;
        let mut twin_grid = stamp_grid.clone();
        let blocked_cell = cell(1, 0);
        stamp_grid
            .stamp_blocker_rect(blocked_cell, blocked_cell)
            .map_err(|e| e.to_string())?;
        stamp_grid
            .clear_blocker_rect(blocked_cell, blocked_cell)
            .map_err(|e| e.to_string())?;
        assert!(stamp_grid.zones_dirty());
        let active_state_fp = snapshot_before_mutation
            .active
            .as_ref()
            .ok_or_else(|| "expected active snapshot".to_string())?
            .grid_state_fingerprint;
        assert_eq!(stamp_grid.state_fingerprint(), active_state_fp);
        let before_zero_budget = pf_stamp.to_snapshot();
        assert_eq!(process_ok(&mut pf_stamp, &mut stamp_grid, 0)?, 0);
        assert!(!stamp_grid.zones_dirty());
        assert_eq!(pf_stamp.to_snapshot(), before_zero_budget);
        let budgets = [1_u32, 2, 3, 5, 7];
        let mut step = 0_usize;
        while pf_stamp.pending_len() > 0 || pf_stamp.active_request().is_some() {
            if step >= 10_000 {
                return Err("stamp twin did not finish".to_string());
            }
            let budget = budgets
                .get(step % budgets.len())
                .copied()
                .ok_or_else(|| "budget index".to_string())?;
            let used_a = process_ok(&mut pf_stamp, &mut stamp_grid, budget)?;
            let used_b = process_ok(&mut twin_pf, &mut twin_grid, budget)?;
            assert_eq!(used_a, used_b);
            assert_eq!(pf_stamp.to_snapshot(), twin_pf.to_snapshot());
            assert_eq!(canonical_bytes(&pf_stamp), canonical_bytes(&twin_pf));
            step += 1;
        }
        assert!(step > 0);
        assert!(pf_stamp.result(EntityId::new(0, 1)).is_some());
        assert_eq!(pf_stamp.to_snapshot(), twin_pf.to_snapshot());
        assert_eq!(canonical_bytes(&pf_stamp), canonical_bytes(&twin_pf));
        assert_eq!(
            pf_stamp.result(EntityId::new(0, 1)),
            twin_pf.result(EntityId::new(0, 1))
        );
        assert_eq!(stamp_grid.to_snapshot(), twin_grid.to_snapshot());
        Ok(())
    }

    #[test]
    fn pathfinder_enqueue_capacity_and_immediate_outcomes() -> Result<(), String> {
        let rows = [
            [Clear, Clear, Water, Clear],
            [Clear, Clear, Water, Clear],
            [Clear, Clear, Water, Clear],
        ];
        let terrain: Vec<PathTerrain> = rows.into_iter().flatten().collect();
        let mut grid = grid_of(4, 3, terrain)?;
        let mut pf = Pathfinder::new();
        assert_eq!(pf.pending_len(), 0);
        assert_eq!(pf.result_count(), 0);
        assert_eq!(pf.active_request(), None);
        let empty_pf_before = pf.to_snapshot();

        assert_eq!(
            pf.enqueue(&grid, request(0, 1, 4, 0, 0, 0)),
            Err(PathfinderError::OutOfBounds)
        );
        assert_eq!(
            pf.enqueue(&grid, request(0, 1, 0, 0, -1, 0)),
            Err(PathfinderError::OutOfBounds)
        );
        let empty_grid = PathGrid::empty();
        assert_eq!(
            pf.enqueue(&empty_grid, request(0, 1, 0, 0, 0, 0)),
            Err(PathfinderError::OutOfBounds)
        );
        assert_eq!(pf.to_snapshot(), empty_pf_before);

        enqueue_ok(&mut pf, &grid, request(0, 1, 0, 0, 1, 0))?;
        let before_dup = pf.to_snapshot();
        assert_ne!(pf.to_snapshot(), empty_pf_before);
        assert_eq!(
            pf.enqueue(&grid, request(0, 1, 0, 0, 1, 1)),
            Err(PathfinderError::DuplicateRequest)
        );
        assert_eq!(pf.to_snapshot(), before_dup);
        assert!(process_ok(&mut pf, &mut grid, 10)? > 0);
        assert_eq!(pf.result_count(), 1);
        let after_result = pf.to_snapshot();
        assert_eq!(
            pf.enqueue(&grid, request(0, 1, 0, 0, 0, 0)),
            Err(PathfinderError::DuplicateRequest)
        );
        assert_eq!(pf.to_snapshot(), after_result);
        assert!(pf.take_result(EntityId::new(0, 1)).is_some());
        assert_eq!(pf.result_count(), 0);
        enqueue_ok(&mut pf, &grid, request(0, 1, 0, 0, 0, 0))?;
        assert_eq!(pf.pending_len(), 1);

        let mut pf_full = Pathfinder::new();
        let mut grid_full = grid.clone();
        for i in 0..MAX_PATH_QUEUE_LEN {
            let slot = u32::try_from(i).map_err(|_| "slot must fit u32".to_string())?;
            enqueue_ok(&mut pf_full, &grid_full, request(slot, 1, 0, 0, 0, 0))?;
        }
        assert_eq!(pf_full.pending_len(), MAX_PATH_QUEUE_LEN);
        let full_before = pf_full.to_snapshot();
        let overflow_slot =
            u32::try_from(MAX_PATH_QUEUE_LEN).map_err(|_| "slot must fit u32".to_string())?;
        assert_eq!(
            pf_full.enqueue(&grid_full, request(overflow_slot, 1, 0, 0, 0, 0)),
            Err(PathfinderError::QueueFull)
        );
        assert_eq!(pf_full.to_snapshot(), full_before);
        assert_eq!(process_ok(&mut pf_full, &mut grid_full, 1)?, 0);
        assert_eq!(pf_full.pending_len(), 0);
        assert_eq!(pf_full.result_count(), MAX_PATH_QUEUE_LEN);
        for result in pf_full.to_snapshot().results {
            assert_eq!(result.outcome, PathOutcome::Found);
            assert_eq!(result.path, vec![cell(0, 0)]);
            assert_eq!(result.expansions, 0);
        }
        assert!(pf_full.take_result(EntityId::new(0, 1)).is_some());
        assert_eq!(pf_full.result_count(), MAX_PATH_QUEUE_LEN - 1);
        enqueue_ok(&mut pf_full, &grid_full, request(0, 1, 0, 0, 0, 0))?;
        assert_eq!(process_ok(&mut pf_full, &mut grid_full, 1)?, 0);
        assert_eq!(pf_full.result_count(), MAX_PATH_QUEUE_LEN);

        let second_offset =
            u32::try_from(MAX_PATH_QUEUE_LEN).map_err(|_| "slot must fit u32".to_string())?;
        for i in 0..MAX_PATH_QUEUE_LEN {
            let offset = u32::try_from(i).map_err(|_| "slot must fit u32".to_string())?;
            let slot = second_offset
                .checked_add(offset)
                .ok_or_else(|| "slot overflow".to_string())?;
            enqueue_ok(&mut pf_full, &grid_full, request(slot, 1, 0, 0, 0, 0))?;
        }
        assert_eq!(pf_full.pending_len(), MAX_PATH_QUEUE_LEN);
        assert_eq!(pf_full.result_count(), MAX_PATH_QUEUE_LEN);
        assert_eq!(process_ok(&mut pf_full, &mut grid_full, 1)?, 0);
        assert_eq!(pf_full.pending_len(), 0);
        assert_eq!(pf_full.result_count(), MAX_PATH_RESULTS);
        let cap_before = pf_full.to_snapshot();
        assert_eq!(
            pf_full.enqueue(&grid_full, request(1_024, 1, 0, 0, 0, 0)),
            Err(PathfinderError::CapacityExceeded)
        );
        assert_eq!(pf_full.to_snapshot(), cap_before);
        assert!(pf_full.take_result(EntityId::new(512, 1)).is_some());
        enqueue_ok(&mut pf_full, &grid_full, request(1_024, 1, 0, 0, 0, 0))?;
        assert_eq!(pf_full.pending_len(), 1);

        let mut immediate_grid = grid.clone();
        let mut immediate_pf = Pathfinder::new();
        let id_self = EntityId::new(10, 1);
        let id_blocked_start = EntityId::new(11, 1);
        let id_blocked_goal = EntityId::new(12, 1);
        let id_split = EntityId::new(13, 1);
        enqueue_ok(
            &mut immediate_pf,
            &immediate_grid,
            request(10, 1, 0, 0, 0, 0),
        )?;
        enqueue_ok(
            &mut immediate_pf,
            &immediate_grid,
            request(11, 1, 2, 1, 0, 0),
        )?;
        enqueue_ok(
            &mut immediate_pf,
            &immediate_grid,
            request(12, 1, 0, 0, 2, 1),
        )?;
        enqueue_ok(
            &mut immediate_pf,
            &immediate_grid,
            request(13, 1, 0, 0, 3, 2),
        )?;
        assert_eq!(process_ok(&mut immediate_pf, &mut immediate_grid, 1)?, 0);
        assert_eq!(immediate_pf.pending_len(), 0);
        assert_eq!(immediate_pf.active_request(), None);
        assert_eq!(immediate_pf.result_count(), 4);
        assert_eq!(
            immediate_pf.take_result(id_self),
            Some(PathResult {
                unit_id: id_self,
                start: cell(0, 0),
                goal: cell(0, 0),
                outcome: PathOutcome::Found,
                path: vec![cell(0, 0)],
                expansions: 0,
            })
        );
        assert_eq!(
            immediate_pf.take_result(id_blocked_start),
            Some(PathResult {
                unit_id: id_blocked_start,
                start: cell(2, 1),
                goal: cell(0, 0),
                outcome: PathOutcome::Unreachable,
                path: Vec::new(),
                expansions: 0,
            })
        );
        assert_eq!(
            immediate_pf.take_result(id_blocked_goal),
            Some(PathResult {
                unit_id: id_blocked_goal,
                start: cell(0, 0),
                goal: cell(2, 1),
                outcome: PathOutcome::Unreachable,
                path: Vec::new(),
                expansions: 0,
            })
        );
        assert_eq!(
            immediate_pf.take_result(id_split),
            Some(PathResult {
                unit_id: id_split,
                start: cell(0, 0),
                goal: cell(3, 2),
                outcome: PathOutcome::Unreachable,
                path: Vec::new(),
                expansions: 0,
            })
        );

        let mut active_grid = all_clear(5, 5)?;
        let mut active_pf = Pathfinder::new();
        enqueue_ok(&mut active_pf, &active_grid, request(0, 1, 0, 0, 4, 4))?;
        assert_eq!(process_ok(&mut active_pf, &mut active_grid, 1)?, 1);
        let active_unit = active_pf
            .active_request()
            .ok_or_else(|| "expected active request".to_string())?;
        assert_eq!(active_unit.unit_id, EntityId::new(0, 1));
        let before_active_dup = active_pf.to_snapshot();
        assert_eq!(
            active_pf.enqueue(&active_grid, request(0, 1, 0, 0, 4, 4)),
            Err(PathfinderError::DuplicateRequest)
        );
        assert_eq!(active_pf.to_snapshot(), before_active_dup);
        enqueue_ok(&mut active_pf, &active_grid, request(1, 1, 0, 0, 0, 0))?;
        assert_eq!(active_pf.pending_len(), 1);
        Ok(())
    }

    #[test]
    fn pathfinder_canonical_bytes_match_layout() -> Result<(), String> {
        let empty_pf = Pathfinder::new();
        let mut empty_w = CanonicalWriter::new();
        empty_pf.write_canonical(&mut empty_w);
        assert_eq!(empty_w.as_slice(), &[0_u8, 0, 0, 0, 0, 0, 0, 0, 0][..]);
        assert_eq!(
            empty_pf.to_snapshot(),
            PathfinderSnapshot {
                format_version: 1,
                queue: Vec::new(),
                active: None,
                results: Vec::new(),
            }
        );

        let queue_grid = all_clear(5, 5)?;
        let mut queue_pf = Pathfinder::new();
        let queue_req = PathRequest {
            unit_id: EntityId::new(5, 2),
            start: PathCell { x: 1, y: 2 },
            goal: PathCell { x: 3, y: 4 },
        };
        enqueue_ok(&mut queue_pf, &queue_grid, queue_req.clone())?;
        let expected_queue_bytes: Vec<u8> = vec![
            1, 0, 0, 0, // queue len
            5, 0, 0, 0, // slot
            2, 0, 0, 0, // generation
            1, 0, 0, 0, // start x
            2, 0, 0, 0, // start y
            3, 0, 0, 0, // goal x
            4, 0, 0, 0, // goal y
            0, // active present
            0, 0, 0, 0, // results len
        ];
        assert_eq!(expected_queue_bytes.len(), 33);
        let mut queue_w = CanonicalWriter::new();
        queue_pf.write_canonical(&mut queue_w);
        assert_eq!(queue_w.as_slice(), expected_queue_bytes.as_slice());
        let queue_snap = queue_pf.to_snapshot();
        assert_eq!(queue_snap.queue, vec![queue_req]);
        assert_eq!(queue_snap.active, None);
        assert!(queue_snap.results.is_empty());

        let mut found_grid = all_clear(3, 3)?;
        let mut found_pf = Pathfinder::new();
        enqueue_ok(&mut found_pf, &found_grid, request(1, 1, 2, 2, 2, 2))?;
        assert_eq!(process_ok(&mut found_pf, &mut found_grid, 1)?, 0);
        let expected_found_bytes: Vec<u8> = vec![
            0, 0, 0, 0, // queue len
            0, // active present
            1, 0, 0, 0, // results len
            1, 0, 0, 0, // unit slot
            1, 0, 0, 0, // generation
            2, 0, 0, 0, // start x
            2, 0, 0, 0, // start y
            2, 0, 0, 0, // goal x
            2, 0, 0, 0, // goal y
            1, // outcome Found
            0, 0, 0, 0, // expansions
            1, 0, 0, 0, // path len
            2, 0, 0, 0, // path x
            2, 0, 0, 0, // path y
        ];
        assert_eq!(expected_found_bytes.len(), 50);
        let mut found_w = CanonicalWriter::new();
        found_pf.write_canonical(&mut found_w);
        assert_eq!(found_w.as_slice(), expected_found_bytes.as_slice());
        let found_snap = found_pf.to_snapshot();
        assert_eq!(
            found_snap.results,
            vec![PathResult {
                unit_id: EntityId::new(1, 1),
                start: cell(2, 2),
                goal: cell(2, 2),
                outcome: PathOutcome::Found,
                path: vec![cell(2, 2)],
                expansions: 0,
            }]
        );
        let found_json = serde_json::to_string(&found_snap).map_err(|e| e.to_string())?;
        let found_parsed: PathfinderSnapshot =
            serde_json::from_str(&found_json).map_err(|e| e.to_string())?;
        assert_eq!(found_parsed, found_snap);
        let restored_found =
            Pathfinder::from_snapshot(&found_grid, &found_parsed).map_err(|e| e.to_string())?;
        assert_eq!(restored_found.to_snapshot(), found_snap);

        let mut unreachable_grid = grid_of(2, 2, vec![Clear, Clear, Clear, Water])?;
        let mut unreachable_pf = Pathfinder::new();
        enqueue_ok(
            &mut unreachable_pf,
            &unreachable_grid,
            request(2, 1, 0, 0, 1, 1),
        )?;
        assert_eq!(
            process_ok(&mut unreachable_pf, &mut unreachable_grid, 1)?,
            0
        );
        let expected_unreachable_bytes: Vec<u8> = vec![
            0, 0, 0, 0, // queue len
            0, // active present
            1, 0, 0, 0, // results len
            2, 0, 0, 0, // unit slot
            1, 0, 0, 0, // generation
            0, 0, 0, 0, // start x
            0, 0, 0, 0, // start y
            1, 0, 0, 0, // goal x
            1, 0, 0, 0, // goal y
            2, // outcome Unreachable
            0, 0, 0, 0, // expansions
            0, 0, 0, 0, // path len
        ];
        assert_eq!(expected_unreachable_bytes.len(), 42);
        let mut unreachable_w = CanonicalWriter::new();
        unreachable_pf.write_canonical(&mut unreachable_w);
        assert_eq!(
            unreachable_w.as_slice(),
            expected_unreachable_bytes.as_slice()
        );
        assert_ne!(
            expected_found_bytes.as_slice(),
            expected_unreachable_bytes.as_slice()
        );

        let mut other_found_pf = Pathfinder::new();
        enqueue_ok(&mut other_found_pf, &found_grid, request(1, 1, 0, 0, 1, 1))?;
        assert_eq!(process_ok(&mut other_found_pf, &mut found_grid, 10)?, 2);
        assert_ne!(
            canonical_bytes(&other_found_pf).as_slice(),
            expected_found_bytes.as_slice()
        );

        let mut active_grid = all_clear(4, 3)?;
        let mut active_pf = Pathfinder::new();
        let req_x = request(0, 1, 0, 0, 2, 1);
        let req_y = request(1, 1, 1, 0, 3, 1);
        enqueue_ok(&mut active_pf, &active_grid, req_x.clone())?;
        assert_eq!(process_ok(&mut active_pf, &mut active_grid, 1)?, 1);
        let active_bytes = canonical_bytes(&active_pf);
        assert_ne!(active_bytes.as_slice(), empty_w.as_slice());
        assert_ne!(active_bytes.as_slice(), expected_queue_bytes.as_slice());
        let terrain_fp = active_grid.terrain_fingerprint().to_le_bytes().to_vec();
        let state_fp = active_grid.state_fingerprint().to_le_bytes().to_vec();
        assert!(
            active_bytes
                .windows(8)
                .any(|window| window == terrain_fp.as_slice())
        );
        assert!(
            active_bytes
                .windows(8)
                .any(|window| window == state_fp.as_slice())
        );

        let mut order_pf_a = Pathfinder::new();
        enqueue_ok(&mut order_pf_a, &active_grid, req_x.clone())?;
        enqueue_ok(&mut order_pf_a, &active_grid, req_y.clone())?;
        let mut order_pf_b = Pathfinder::new();
        enqueue_ok(&mut order_pf_b, &active_grid, req_y)?;
        enqueue_ok(&mut order_pf_b, &active_grid, req_x)?;
        assert_ne!(canonical_bytes(&order_pf_a), canonical_bytes(&order_pf_b));

        let active_snap = active_pf.to_snapshot();
        let active_rec = active_snap
            .active
            .as_ref()
            .ok_or_else(|| "expected active snapshot".to_string())?;
        assert_eq!(active_rec.expansions, 1);
        assert_eq!(
            active_rec.grid_terrain_fingerprint,
            active_grid.terrain_fingerprint()
        );
        assert_eq!(
            active_rec.grid_state_fingerprint,
            active_grid.state_fingerprint()
        );
        assert_eq!(active_rec.touched.len(), 4);
        let start_touched = active_rec
            .touched
            .first()
            .ok_or_else(|| "missing start touched record".to_string())?;
        assert_eq!(start_touched.cell_index, 0);
        assert_eq!(start_touched.g_score, 0);
        assert_eq!(start_touched.parent, u32::MAX);
        assert!(start_touched.closed);
        assert_eq!(active_rec.open_heap.len(), 3);
        assert!(active_rec.open_heap.contains(&1));
        assert!(active_rec.open_heap.contains(&4));
        assert!(active_rec.open_heap.contains(&5));
        assert!(!active_rec.open_heap.contains(&0));
        let restored_active =
            Pathfinder::from_snapshot(&active_grid, &active_snap).map_err(|e| e.to_string())?;
        assert_eq!(restored_active.to_snapshot(), active_snap);
        assert_eq!(canonical_bytes(&restored_active), active_bytes);

        let mut layout_grid = all_clear(2, 2)?;
        let mut layout_pf = Pathfinder::new();
        enqueue_ok(&mut layout_pf, &layout_grid, request(5, 2, 0, 0, 1, 1))?;
        assert_eq!(process_ok(&mut layout_pf, &mut layout_grid, 1)?, 1);
        let terrain_fp = layout_grid.terrain_fingerprint().to_le_bytes();
        let state_fp = layout_grid.state_fingerprint().to_le_bytes();
        let mut expected_layout_bytes: Vec<u8> = vec![
            0, 0, 0, 0, // queue len 0
            1, // active present
            5, 0, 0, 0, // request unit slot 5
            2, 0, 0, 0, // request unit generation 2
            0, 0, 0, 0, // request start x
            0, 0, 0, 0, // request start y
            1, 0, 0, 0, // request goal x
            1, 0, 0, 0, // request goal y
        ];
        assert_eq!(expected_layout_bytes.len(), 29);
        expected_layout_bytes.extend_from_slice(&terrain_fp);
        expected_layout_bytes.extend_from_slice(&state_fp);
        expected_layout_bytes.extend_from_slice(&[
            1, 0, 0, 0, // expansions 1
            4, 0, 0, 0, // touched count 4
            0, 0, 0, 0, // touched[0] cell index 0
            0, 0, 0, 0, // touched[0] g_score 0
            255, 255, 255, 255, // touched[0] parent NO_PARENT
            1,   // touched[0] closed true
            1, 0, 0, 0, // touched[1] cell index 1
            232, 3, 0, 0, // touched[1] g_score 1000
            0, 0, 0, 0, // touched[1] parent 0
            0, // touched[1] closed false
            2, 0, 0, 0, // touched[2] cell index 2
            232, 3, 0, 0, // touched[2] g_score 1000
            0, 0, 0, 0, // touched[2] parent 0
            0, // touched[2] closed false
            3, 0, 0, 0, // touched[3] cell index 3
            134, 5, 0, 0, // touched[3] g_score 1414
            0, 0, 0, 0, // touched[3] parent 0
            0, // touched[3] closed false
            3, 0, 0, 0, // heap count 3
            3, 0, 0, 0, // heap[0] cell index 3
            2, 0, 0, 0, // heap[1] cell index 2
            1, 0, 0, 0, // heap[2] cell index 1
            0, 0, 0, 0, // results len 0
        ]);
        assert_eq!(expected_layout_bytes.len(), 125);
        let mut layout_w = CanonicalWriter::new();
        layout_pf.write_canonical(&mut layout_w);
        let layout_bytes = layout_w.as_slice();
        assert_eq!(layout_bytes.len(), 125);
        assert_eq!(layout_bytes, expected_layout_bytes.as_slice());
        assert_eq!(layout_bytes[4], 1);
        assert_eq!(&layout_bytes[5..9], &[5_u8, 0, 0, 0][..]);
        assert_eq!(&layout_bytes[9..13], &[2_u8, 0, 0, 0][..]);
        assert_eq!(&layout_bytes[13..17], &[0_u8, 0, 0, 0][..]);
        assert_eq!(&layout_bytes[17..21], &[0_u8, 0, 0, 0][..]);
        assert_eq!(&layout_bytes[21..25], &[1_u8, 0, 0, 0][..]);
        assert_eq!(&layout_bytes[25..29], &[1_u8, 0, 0, 0][..]);
        assert_eq!(&layout_bytes[29..37], terrain_fp.as_slice());
        assert_eq!(&layout_bytes[37..45], state_fp.as_slice());
        assert_eq!(&layout_bytes[45..49], &[1_u8, 0, 0, 0][..]);
        assert_eq!(&layout_bytes[49..53], &[4_u8, 0, 0, 0][..]);
        let mut previous_cell_index: Option<u32> = None;
        for (record_index, record_offset) in [53_usize, 66, 79, 92].into_iter().enumerate() {
            let cell_bytes = [
                layout_bytes[record_offset],
                layout_bytes[record_offset + 1],
                layout_bytes[record_offset + 2],
                layout_bytes[record_offset + 3],
            ];
            let record_cell_index = u32::from_le_bytes(cell_bytes);
            let expected_cell_index =
                u32::try_from(record_index).map_err(|_| "record index must fit u32".to_string())?;
            assert_eq!(record_cell_index, expected_cell_index);
            if let Some(previous) = previous_cell_index {
                assert!(previous < record_cell_index);
            }
            previous_cell_index = Some(record_cell_index);
        }
        assert_eq!(&layout_bytes[105..109], &[3_u8, 0, 0, 0][..]);
        assert_eq!(&layout_bytes[109..113], &[3_u8, 0, 0, 0][..]);
        assert_eq!(&layout_bytes[113..117], &[2_u8, 0, 0, 0][..]);
        assert_eq!(&layout_bytes[117..121], &[1_u8, 0, 0, 0][..]);
        assert_eq!(&layout_bytes[121..125], &[0_u8, 0, 0, 0][..]);
        let layout_snap = layout_pf.to_snapshot();
        let layout_active = layout_snap
            .active
            .as_ref()
            .ok_or_else(|| "expected active layout snapshot".to_string())?;
        assert_eq!(layout_active.request.unit_id, EntityId::new(5, 2));
        assert_eq!(layout_active.request.start, cell(0, 0));
        assert_eq!(layout_active.request.goal, cell(1, 1));
        assert_eq!(
            layout_active.grid_terrain_fingerprint,
            layout_grid.terrain_fingerprint()
        );
        assert_eq!(
            layout_active.grid_state_fingerprint,
            layout_grid.state_fingerprint()
        );
        assert_eq!(layout_active.expansions, 1);
        assert_eq!(
            layout_active.touched,
            vec![
                PathSearchCellSnapshot {
                    cell_index: 0,
                    g_score: 0,
                    parent: u32::MAX,
                    closed: true,
                },
                PathSearchCellSnapshot {
                    cell_index: 1,
                    g_score: 1_000,
                    parent: 0,
                    closed: false,
                },
                PathSearchCellSnapshot {
                    cell_index: 2,
                    g_score: 1_000,
                    parent: 0,
                    closed: false,
                },
                PathSearchCellSnapshot {
                    cell_index: 3,
                    g_score: 1_414,
                    parent: 0,
                    closed: false,
                },
            ]
        );
        assert_eq!(layout_active.open_heap, vec![3, 2, 1]);
        assert!(layout_snap.queue.is_empty());
        assert!(layout_snap.results.is_empty());
        let restored_layout =
            Pathfinder::from_snapshot(&layout_grid, &layout_snap).map_err(|e| e.to_string())?;
        assert_eq!(restored_layout.to_snapshot(), layout_snap);
        let mut restored_layout_w = CanonicalWriter::new();
        restored_layout.write_canonical(&mut restored_layout_w);
        assert_eq!(restored_layout_w.as_slice(), layout_bytes);
        assert_ne!(layout_bytes, empty_w.as_slice());
        assert_ne!(layout_bytes, expected_queue_bytes.as_slice());
        let mut layout_alt_grid = all_clear(2, 2)?;
        let mut layout_alt_pf = Pathfinder::new();
        enqueue_ok(
            &mut layout_alt_pf,
            &layout_alt_grid,
            request(5, 2, 0, 0, 1, 0),
        )?;
        assert_eq!(process_ok(&mut layout_alt_pf, &mut layout_alt_grid, 1)?, 1);
        let layout_alt_bytes = canonical_bytes(&layout_alt_pf);
        assert_ne!(layout_alt_bytes.as_slice(), layout_bytes);
        let mut layout_advanced = restored_layout;
        let mut layout_advanced_grid = layout_grid.clone();
        assert_eq!(
            process_ok(&mut layout_advanced, &mut layout_advanced_grid, 1)?,
            1
        );
        let layout_advanced_bytes = canonical_bytes(&layout_advanced);
        assert_ne!(layout_advanced_bytes.as_slice(), layout_bytes);
        Ok(())
    }

    #[test]
    fn pathfinder_snapshot_validation_rejects_corruption() -> Result<(), String> {
        let mut grid = all_clear(5, 4)?;
        let mut pf = Pathfinder::new();
        enqueue_ok(&mut pf, &grid, request(0, 1, 0, 0, 0, 0))?;
        enqueue_ok(&mut pf, &grid, request(3, 1, 0, 0, 1, 1))?;
        enqueue_ok(&mut pf, &grid, request(1, 1, 0, 0, 4, 3))?;
        enqueue_ok(&mut pf, &grid, request(2, 1, 0, 0, 4, 0))?;
        assert_eq!(process_ok(&mut pf, &mut grid, 4)?, 4);
        let base_snap = pf.to_snapshot();
        assert_eq!(base_snap.results.len(), 2);
        assert_eq!(base_snap.queue.len(), 1);
        let base_active = base_snap
            .active
            .as_ref()
            .ok_or_else(|| "expected base active search".to_string())?;
        assert_eq!(base_active.request.unit_id, EntityId::new(1, 1));
        assert_eq!(base_active.expansions, 2);
        assert!(base_active.open_heap.len() >= 2);
        assert_eq!(
            base_active.grid_terrain_fingerprint,
            grid.terrain_fingerprint()
        );
        assert_eq!(base_active.grid_state_fingerprint, grid.state_fingerprint());
        assert_eq!(base_snap.queue[0].unit_id, EntityId::new(2, 1));
        assert_eq!(base_snap.results[0].unit_id, EntityId::new(0, 1));
        assert_eq!(base_snap.results[1].unit_id, EntityId::new(3, 1));
        assert_eq!(base_snap.results[1].path, vec![cell(0, 0), cell(1, 1)]);
        let restored = Pathfinder::from_snapshot(&grid, &base_snap).map_err(|e| e.to_string())?;
        assert_eq!(restored.to_snapshot(), base_snap);
        let base_json = serde_json::to_string(&base_snap).map_err(|e| e.to_string())?;
        let base_parsed: PathfinderSnapshot =
            serde_json::from_str(&base_json).map_err(|e| e.to_string())?;
        assert_eq!(base_parsed, base_snap);
        let restored_json =
            Pathfinder::from_snapshot(&grid, &base_parsed).map_err(|e| e.to_string())?;
        assert_eq!(canonical_bytes(&restored_json), canonical_bytes(&pf));

        let assert_invalid = |mutated: &PathfinderSnapshot, label: &str| {
            assert_ne!(mutated, &base_snap, "{label} mutation had no effect");
            assert_eq!(
                Pathfinder::from_snapshot(&grid, mutated).err(),
                Some(PathfinderError::InvalidSnapshot),
                "expected InvalidSnapshot for {label}"
            );
        };

        let mut direct_version = base_snap.clone();
        direct_version.format_version += 1;
        assert_ne!(direct_version, base_snap);
        assert_eq!(
            Pathfinder::from_snapshot(&grid, &direct_version).err(),
            Some(PathfinderError::InvalidSnapshot)
        );

        let mut queue_cap = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: None,
            results: Vec::new(),
        };
        for i in 0..=MAX_PATH_QUEUE_LEN {
            let slot = u32::try_from(i).map_err(|_| "slot must fit u32".to_string())?;
            queue_cap.queue.push(request(slot, 1, 0, 0, 0, 0));
        }
        assert_eq!(queue_cap.queue.len(), MAX_PATH_QUEUE_LEN + 1);
        assert_invalid(&queue_cap, "queue cap exceeded");

        let mut results_cap = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: None,
            results: Vec::new(),
        };
        for i in 0..=MAX_PATH_RESULTS {
            let slot = u32::try_from(i).map_err(|_| "slot must fit u32".to_string())?;
            results_cap.results.push(PathResult {
                unit_id: EntityId::new(slot, 1),
                start: cell(0, 0),
                goal: cell(0, 0),
                outcome: PathOutcome::Found,
                path: vec![cell(0, 0)],
                expansions: 0,
            });
        }
        assert_eq!(results_cap.results.len(), MAX_PATH_RESULTS + 1);
        assert_invalid(&results_cap, "results cap exceeded");

        let mut total_cap = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: None,
            results: Vec::new(),
        };
        for i in 0..MAX_PATH_QUEUE_LEN {
            let slot = u32::try_from(i).map_err(|_| "slot must fit u32".to_string())?;
            total_cap.queue.push(request(slot, 1, 0, 0, 0, 0));
        }
        for i in 0..=MAX_PATH_QUEUE_LEN {
            let slot = u32::try_from(i).map_err(|_| "slot must fit u32".to_string())?;
            total_cap.results.push(PathResult {
                unit_id: EntityId::new(slot, 2),
                start: cell(0, 0),
                goal: cell(0, 0),
                outcome: PathOutcome::Found,
                path: vec![cell(0, 0)],
                expansions: 0,
            });
        }
        assert_eq!(total_cap.queue.len(), MAX_PATH_QUEUE_LEN);
        assert_eq!(total_cap.results.len(), MAX_PATH_QUEUE_LEN + 1);
        assert_invalid(&total_cap, "total cap exceeded");

        let width_i32 = i32::try_from(grid.width()).map_err(|_| "width".to_string())?;
        let height_i32 = i32::try_from(grid.height()).map_err(|_| "height".to_string())?;
        let cells = grid.cell_count();
        let cells_u32 = u32::try_from(cells).map_err(|_| "cells must fit u32".to_string())?;
        assert_eq!(cells_u32, 20);
        let start_index = cell_index_of(&grid, base_active.request.start)?;
        assert_eq!(start_index, 0);

        let mut queue_oob = base_snap.clone();
        let Some(first_queue) = queue_oob.queue.first_mut() else {
            return Err("base queue missing first request".to_string());
        };
        assert_eq!(first_queue.start.x, 0);
        first_queue.start.x = width_i32;
        assert_invalid(&queue_oob, "queue start out of bounds");

        let mut active_oob = base_snap.clone();
        let Some(active) = active_oob.active.as_mut() else {
            return Err("base snapshot missing active".to_string());
        };
        active.request.goal.y = height_i32;
        assert_invalid(&active_oob, "active request out of bounds");

        let mut queue_duplicate_active = base_snap.clone();
        let Some(first_queue) = queue_duplicate_active.queue.first_mut() else {
            return Err("base queue missing first request".to_string());
        };
        first_queue.unit_id = base_active.request.unit_id;
        assert_invalid(&queue_duplicate_active, "queue duplicate of active unit id");

        let mut result_duplicate = base_snap.clone();
        let Some(second_result) = result_duplicate.results.get_mut(1) else {
            return Err("base snapshot missing result 1".to_string());
        };
        second_result.unit_id = EntityId::new(0, 1);
        assert_invalid(&result_duplicate, "duplicate result unit id");

        let mut swapped_results = base_snap.clone();
        swapped_results.results.swap(0, 1);
        assert_invalid(&swapped_results, "results unsorted");

        let mut result_empty_path = base_snap.clone();
        let Some(result) = result_empty_path.results.first_mut() else {
            return Err("base snapshot missing result 0".to_string());
        };
        result.path.clear();
        assert_invalid(&result_empty_path, "found result empty path");

        let mut result_unreachable_with_path = base_snap.clone();
        let Some(result) = result_unreachable_with_path.results.first_mut() else {
            return Err("base snapshot missing result 0".to_string());
        };
        result.outcome = PathOutcome::Unreachable;
        assert_invalid(
            &result_unreachable_with_path,
            "unreachable result with path",
        );

        let mut result_start_oob = base_snap.clone();
        let Some(result) = result_start_oob.results.first_mut() else {
            return Err("base snapshot missing result 0".to_string());
        };
        result.start.x = -1;
        assert_invalid(&result_start_oob, "result start out of bounds");

        let mut result_expansions = base_snap.clone();
        let Some(result) = result_expansions.results.first_mut() else {
            return Err("base snapshot missing result 0".to_string());
        };
        result.expansions = cells_u32 + 1;
        assert_invalid(&result_expansions, "result expansions out of range");

        let mut result_wrong_end = base_snap.clone();
        let Some(result) = result_wrong_end.results.get_mut(1) else {
            return Err("base snapshot missing result 1".to_string());
        };
        result.path = vec![cell(0, 0), cell(0, 1)];
        assert_invalid(&result_wrong_end, "result path end mismatch");

        let mut result_gap = base_snap.clone();
        let Some(result) = result_gap.results.get_mut(1) else {
            return Err("base snapshot missing result 1".to_string());
        };
        result.goal = cell(2, 2);
        result.path = vec![cell(0, 0), cell(2, 2)];
        assert_invalid(&result_gap, "result path gap");

        let mut result_zero_step = base_snap.clone();
        let Some(result) = result_zero_step.results.get_mut(1) else {
            return Err("base snapshot missing result 1".to_string());
        };
        result.path = vec![cell(0, 0), cell(0, 0), cell(1, 1)];
        result.expansions = 3;
        assert_invalid(&result_zero_step, "result zero step");

        let mut result_too_long = base_snap.clone();
        let Some(result) = result_too_long.results.first_mut() else {
            return Err("base snapshot missing result 0".to_string());
        };
        result.path = vec![cell(0, 0); cells + 1];
        assert_invalid(&result_too_long, "result path too long");

        let mut result_duplicate_cell = base_snap.clone();
        let Some(result) = result_duplicate_cell.results.get_mut(1) else {
            return Err("base snapshot missing result 1".to_string());
        };
        result.path = vec![cell(0, 0), cell(0, 0), cell(1, 1)];
        result.expansions = 3;
        assert_invalid(&result_duplicate_cell, "result duplicate path cell");

        let mut active_touched_cleared = base_snap.clone();
        let Some(active) = active_touched_cleared.active.as_mut() else {
            return Err("base snapshot missing active".to_string());
        };
        active.touched.clear();
        assert_invalid(&active_touched_cleared, "active touched cleared");

        let mut active_touched_swapped = base_snap.clone();
        let Some(active) = active_touched_swapped.active.as_mut() else {
            return Err("base snapshot missing active".to_string());
        };
        assert!(active.touched.len() >= 2);
        active.touched.swap(0, 1);
        assert_invalid(&active_touched_swapped, "active touched unsorted");

        let mut active_touched_dup = base_snap.clone();
        let Some(active) = active_touched_dup.active.as_mut() else {
            return Err("base snapshot missing active".to_string());
        };
        let first_touched_index = active
            .touched
            .first()
            .map(|entry| entry.cell_index)
            .ok_or_else(|| "missing touched record".to_string())?;
        let Some(second_touched) = active.touched.get_mut(1) else {
            return Err("missing second touched record".to_string());
        };
        assert_ne!(second_touched.cell_index, first_touched_index);
        second_touched.cell_index = first_touched_index;
        assert_invalid(&active_touched_dup, "active touched duplicate index");

        let mut active_touched_oob = base_snap.clone();
        let Some(active) = active_touched_oob.active.as_mut() else {
            return Err("base snapshot missing active".to_string());
        };
        let Some(last_touched) = active.touched.last_mut() else {
            return Err("missing touched record".to_string());
        };
        last_touched.cell_index = cells_u32;
        assert_invalid(&active_touched_oob, "active touched cell out of range");

        let mut active_touched_sentinel = base_snap.clone();
        let Some(active) = active_touched_sentinel.active.as_mut() else {
            return Err("base snapshot missing active".to_string());
        };
        let Some(first_touched) = active.touched.first_mut() else {
            return Err("missing touched record".to_string());
        };
        first_touched.g_score = u32::MAX;
        assert_invalid(&active_touched_sentinel, "active touched g sentinel");

        let mut active_parent_cost = base_snap.clone();
        let Some(active) = active_parent_cost.active.as_mut() else {
            return Err("base snapshot missing active".to_string());
        };
        let record = active
            .touched
            .iter_mut()
            .find(|entry| entry.parent != u32::MAX && entry.cell_index != start_index)
            .ok_or_else(|| "no non-start touched record".to_string())?;
        record.g_score = record
            .g_score
            .checked_add(1)
            .ok_or_else(|| "g score overflow".to_string())?;
        assert_invalid(&active_parent_cost, "active parent cost mismatch");

        let mut active_expansions = base_snap.clone();
        let Some(active) = active_expansions.active.as_mut() else {
            return Err("base snapshot missing active".to_string());
        };
        assert_eq!(active.expansions, 2);
        active.expansions += 1;
        assert_invalid(&active_expansions, "active expansions mismatch");

        let mut xor_grid = all_clear(3, 1)?;
        let mut xor_pf = Pathfinder::new();
        enqueue_ok(&mut xor_pf, &xor_grid, request(7, 1, 0, 0, 2, 0))?;
        assert_eq!(process_ok(&mut xor_pf, &mut xor_grid, 2)?, 2);
        let xor_valid = xor_pf.to_snapshot();
        let restored_xor_valid =
            Pathfinder::from_snapshot(&xor_grid, &xor_valid).map_err(|e| e.to_string())?;
        assert_eq!(restored_xor_valid.to_snapshot(), xor_valid);

        let mut active_open_closed = xor_valid.clone();
        let Some(active) = active_open_closed.active.as_mut() else {
            return Err("xor fixture missing active".to_string());
        };
        assert!(!active.open_heap.contains(&1));
        active.open_heap.push(1);
        assert_ne!(active_open_closed, xor_valid);
        assert_eq!(
            Pathfinder::from_snapshot(&xor_grid, &active_open_closed).err(),
            Some(PathfinderError::InvalidSnapshot)
        );

        let mut active_closed_open = xor_valid.clone();
        let Some(active) = active_closed_open.active.as_mut() else {
            return Err("xor fixture missing active".to_string());
        };
        let closed_record = active
            .touched
            .iter_mut()
            .find(|entry| entry.closed && entry.cell_index != 0)
            .ok_or_else(|| "missing non-start closed touched record".to_string())?;
        closed_record.closed = false;
        active.expansions = 1;
        assert_ne!(active_closed_open, xor_valid);
        assert_eq!(
            Pathfinder::from_snapshot(&xor_grid, &active_closed_open).err(),
            Some(PathfinderError::InvalidSnapshot)
        );

        let mut active_heap_cleared = base_snap.clone();
        let Some(active) = active_heap_cleared.active.as_mut() else {
            return Err("base snapshot missing active".to_string());
        };
        active.open_heap.clear();
        assert_invalid(&active_heap_cleared, "active heap cleared");

        let mut active_heap_oob = base_snap.clone();
        let Some(active) = active_heap_oob.active.as_mut() else {
            return Err("base snapshot missing active".to_string());
        };
        let Some(first_heap) = active.open_heap.first_mut() else {
            return Err("base heap empty".to_string());
        };
        *first_heap = cells_u32;
        assert_invalid(&active_heap_oob, "active heap cell out of range");

        let mut active_heap_dup = base_snap.clone();
        let Some(active) = active_heap_dup.active.as_mut() else {
            return Err("base snapshot missing active".to_string());
        };
        let first_heap = active
            .open_heap
            .first()
            .copied()
            .ok_or_else(|| "base heap empty".to_string())?;
        active.open_heap.push(first_heap);
        assert_invalid(&active_heap_dup, "active heap duplicate cell");

        let mut active_heap_swapped = base_snap.clone();
        let Some(active) = active_heap_swapped.active.as_mut() else {
            return Err("base snapshot missing active".to_string());
        };
        assert!(active.open_heap.len() >= 2);
        active.open_heap.swap(0, 1);
        assert_invalid(&active_heap_swapped, "active heap property violated");

        let mut active_heap_popped = base_snap.clone();
        let Some(active) = active_heap_popped.active.as_mut() else {
            return Err("base snapshot missing active".to_string());
        };
        assert!(active.open_heap.len() >= 2);
        let removed = active.open_heap.pop();
        assert!(removed.is_some());
        assert_invalid(&active_heap_popped, "active heap missing open node");

        let mut active_heap_untouched = base_snap.clone();
        let Some(active) = active_heap_untouched.active.as_mut() else {
            return Err("base snapshot missing active".to_string());
        };
        let mut present = vec![false; cells];
        for entry in &active.touched {
            let entry_index = usize::try_from(entry.cell_index)
                .map_err(|_| "touched index must fit usize".to_string())?;
            if let Some(slot) = present.get_mut(entry_index) {
                *slot = true;
            }
        }
        let mut absent_index: Option<u32> = None;
        for (index, is_present) in present.iter().enumerate() {
            if !is_present {
                absent_index =
                    Some(u32::try_from(index).map_err(|_| "index must fit u32".to_string())?);
                break;
            }
        }
        let absent = absent_index.ok_or_else(|| "no absent cell index".to_string())?;
        assert!(!active.open_heap.contains(&absent));
        active.open_heap.push(absent);
        assert_invalid(&active_heap_untouched, "active heap cell untouched");

        let mut active_goal_equal_start = base_snap.clone();
        let Some(active) = active_goal_equal_start.active.as_mut() else {
            return Err("base snapshot missing active".to_string());
        };
        active.request.goal = active.request.start;
        assert_invalid(&active_goal_equal_start, "active start equals goal");

        let mut active_bad_binding = base_snap.clone();
        let Some(active) = active_bad_binding.active.as_mut() else {
            return Err("base snapshot missing active".to_string());
        };
        active.grid_terrain_fingerprint ^= 1;
        assert_invalid(&active_bad_binding, "active terrain fingerprint mismatch");

        let mut active_bad_parent_range = base_snap.clone();
        let Some(active) = active_bad_parent_range.active.as_mut() else {
            return Err("base snapshot missing active".to_string());
        };
        let start_record = active
            .touched
            .iter_mut()
            .find(|entry| entry.cell_index == start_index)
            .ok_or_else(|| "missing start touched record".to_string())?;
        start_record.parent = u32::MAX - 1;
        assert_invalid(&active_bad_parent_range, "active parent out of range");

        let mut active_start_g = base_snap.clone();
        let Some(active) = active_start_g.active.as_mut() else {
            return Err("base snapshot missing active".to_string());
        };
        let start_record = active
            .touched
            .iter_mut()
            .find(|entry| entry.cell_index == start_index)
            .ok_or_else(|| "missing start touched record".to_string())?;
        start_record.g_score = 1;
        assert_invalid(&active_start_g, "active start g nonzero");

        let mut active_start_self_parent = base_snap.clone();
        let Some(active) = active_start_self_parent.active.as_mut() else {
            return Err("base snapshot missing active".to_string());
        };
        let start_record = active
            .touched
            .iter_mut()
            .find(|entry| entry.cell_index == start_index)
            .ok_or_else(|| "missing start touched record".to_string())?;
        start_record.parent = start_index;
        assert_invalid(&active_start_self_parent, "active start self parent");

        let grid4x2 = all_clear(4, 2)?;
        let goal_closed = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: Some(ActivePathSearchSnapshot {
                request: PathRequest {
                    unit_id: EntityId::new(0, 1),
                    start: cell(0, 0),
                    goal: cell(1, 0),
                },
                grid_terrain_fingerprint: grid4x2.terrain_fingerprint(),
                grid_state_fingerprint: grid4x2.state_fingerprint(),
                expansions: 2,
                touched: vec![
                    PathSearchCellSnapshot {
                        cell_index: 0,
                        g_score: 0,
                        parent: u32::MAX,
                        closed: true,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 1,
                        g_score: 1_000,
                        parent: 0,
                        closed: true,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 2,
                        g_score: 2_000,
                        parent: 1,
                        closed: false,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 4,
                        g_score: 1_000,
                        parent: 0,
                        closed: false,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 5,
                        g_score: 1_414,
                        parent: 0,
                        closed: false,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 6,
                        g_score: 2_414,
                        parent: 1,
                        closed: false,
                    },
                ],
                open_heap: vec![5, 4, 2, 6],
            }),
            results: Vec::new(),
        };
        assert_ne!(goal_closed, base_snap);
        assert_eq!(
            Pathfinder::from_snapshot(&grid4x2, &goal_closed).err(),
            Some(PathfinderError::InvalidSnapshot)
        );

        let grid_water = grid_of(2, 2, vec![Clear, Water, Clear, Clear])?;
        let water_path_snap = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: None,
            results: vec![PathResult {
                unit_id: EntityId::new(0, 1),
                start: cell(0, 0),
                goal: cell(1, 0),
                outcome: PathOutcome::Found,
                path: vec![cell(0, 0), cell(1, 0)],
                expansions: 2,
            }],
        };
        assert_ne!(water_path_snap, base_snap);
        assert_eq!(
            Pathfinder::from_snapshot(&grid_water, &water_path_snap).err(),
            Some(PathfinderError::InvalidSnapshot)
        );

        let water_diag_snap = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: None,
            results: vec![PathResult {
                unit_id: EntityId::new(0, 1),
                start: cell(0, 0),
                goal: cell(1, 1),
                outcome: PathOutcome::Found,
                path: vec![cell(0, 0), cell(1, 1)],
                expansions: 2,
            }],
        };
        assert_ne!(water_diag_snap, base_snap);
        assert_eq!(
            Pathfinder::from_snapshot(&grid_water, &water_diag_snap).err(),
            Some(PathfinderError::InvalidSnapshot)
        );

        let grid_water_active = grid_of(2, 2, vec![Clear, Clear, Water, Clear])?;
        let water_active_snap = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: Some(ActivePathSearchSnapshot {
                request: PathRequest {
                    unit_id: EntityId::new(0, 1),
                    start: cell(0, 1),
                    goal: cell(1, 0),
                },
                grid_terrain_fingerprint: grid_water_active.terrain_fingerprint(),
                grid_state_fingerprint: grid_water_active.state_fingerprint(),
                expansions: 0,
                touched: vec![PathSearchCellSnapshot {
                    cell_index: 2,
                    g_score: 0,
                    parent: u32::MAX,
                    closed: false,
                }],
                open_heap: vec![2],
            }),
            results: Vec::new(),
        };
        assert_ne!(water_active_snap, base_snap);
        assert_eq!(
            Pathfinder::from_snapshot(&grid_water_active, &water_active_snap).err(),
            Some(PathfinderError::InvalidSnapshot)
        );

        let mut g3 = all_clear(3, 1)?;
        g3.stamp_blocker_rect(cell(1, 0), cell(1, 0))
            .map_err(|e| e.to_string())?;
        let mut blocked_active_snap = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: Some(ActivePathSearchSnapshot {
                request: PathRequest {
                    unit_id: EntityId::new(0, 1),
                    start: cell(0, 0),
                    goal: cell(2, 0),
                },
                grid_terrain_fingerprint: g3.terrain_fingerprint(),
                grid_state_fingerprint: g3.state_fingerprint(),
                expansions: 1,
                touched: vec![
                    PathSearchCellSnapshot {
                        cell_index: 0,
                        g_score: 0,
                        parent: u32::MAX,
                        closed: true,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 1,
                        g_score: 1_000,
                        parent: 0,
                        closed: false,
                    },
                ],
                open_heap: vec![1],
            }),
            results: Vec::new(),
        };
        assert_ne!(blocked_active_snap, base_snap);
        assert_eq!(
            Pathfinder::from_snapshot(&g3, &blocked_active_snap).err(),
            Some(PathfinderError::InvalidSnapshot)
        );
        let Some(active) = blocked_active_snap.active.as_mut() else {
            return Err("blocked fixture missing active".to_string());
        };
        active.grid_state_fingerprint = g3.state_fingerprint() ^ 1;
        assert_ne!(blocked_active_snap, base_snap);
        let restored_stale = Pathfinder::from_snapshot(&g3, &blocked_active_snap)
            .map_err(|e| format!("stale blocked fixture must restore: {e}"))?;
        assert_eq!(restored_stale.to_snapshot(), blocked_active_snap);

        let mut grid_reachable_blocked = all_clear(3, 2)?;
        grid_reachable_blocked
            .stamp_blocker_rect(cell(1, 0), cell(1, 0))
            .map_err(|e| e.to_string())?;
        let isolated_blocked_touched = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: Some(ActivePathSearchSnapshot {
                request: PathRequest {
                    unit_id: EntityId::new(1, 1),
                    start: cell(0, 0),
                    goal: cell(2, 0),
                },
                grid_terrain_fingerprint: grid_reachable_blocked.terrain_fingerprint(),
                grid_state_fingerprint: grid_reachable_blocked.state_fingerprint(),
                expansions: 1,
                touched: vec![
                    PathSearchCellSnapshot {
                        cell_index: 0,
                        g_score: 0,
                        parent: u32::MAX,
                        closed: true,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 1,
                        g_score: 1_000,
                        parent: 0,
                        closed: false,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 3,
                        g_score: 1_000,
                        parent: 0,
                        closed: false,
                    },
                ],
                open_heap: vec![1, 3],
            }),
            results: Vec::new(),
        };
        assert_eq!(
            Pathfinder::from_snapshot(&grid_reachable_blocked, &isolated_blocked_touched).err(),
            Some(PathfinderError::InvalidSnapshot)
        );

        let grid_frontier = grid_of(
            4,
            2,
            vec![Clear, Clear, Clear, Clear, Clear, Water, Water, Water],
        )?;
        let missing_frontier = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: Some(ActivePathSearchSnapshot {
                request: PathRequest {
                    unit_id: EntityId::new(1, 1),
                    start: cell(0, 0),
                    goal: cell(3, 0),
                },
                grid_terrain_fingerprint: grid_frontier.terrain_fingerprint(),
                grid_state_fingerprint: grid_frontier.state_fingerprint(),
                expansions: 1,
                touched: vec![
                    PathSearchCellSnapshot {
                        cell_index: 0,
                        g_score: 0,
                        parent: u32::MAX,
                        closed: true,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 4,
                        g_score: 1_000,
                        parent: 0,
                        closed: false,
                    },
                ],
                open_heap: vec![4],
            }),
            results: Vec::new(),
        };
        assert_eq!(
            Pathfinder::from_snapshot(&grid_frontier, &missing_frontier).err(),
            Some(PathfinderError::InvalidSnapshot)
        );
        let mut complete_frontier = missing_frontier.clone();
        let Some(frontier_active) = complete_frontier.active.as_mut() else {
            return Err("frontier fixture missing active".to_string());
        };
        frontier_active.touched.insert(
            1,
            PathSearchCellSnapshot {
                cell_index: 1,
                g_score: 1_000,
                parent: 0,
                closed: false,
            },
        );
        frontier_active.open_heap = vec![1, 4];
        assert_ne!(complete_frontier, missing_frontier);
        let restored_frontier = Pathfinder::from_snapshot(&grid_frontier, &complete_frontier)
            .map_err(|e| e.to_string())?;
        assert_eq!(restored_frontier.to_snapshot(), complete_frontier);

        let grid4x1 = all_clear(4, 1)?;
        let closed_child_open_parent = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: Some(ActivePathSearchSnapshot {
                request: PathRequest {
                    unit_id: EntityId::new(0, 1),
                    start: cell(0, 0),
                    goal: cell(3, 0),
                },
                grid_terrain_fingerprint: grid4x1.terrain_fingerprint(),
                grid_state_fingerprint: grid4x1.state_fingerprint(),
                expansions: 2,
                touched: vec![
                    PathSearchCellSnapshot {
                        cell_index: 0,
                        g_score: 0,
                        parent: u32::MAX,
                        closed: true,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 1,
                        g_score: 1_000,
                        parent: 0,
                        closed: false,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 2,
                        g_score: 2_000,
                        parent: 1,
                        closed: true,
                    },
                ],
                open_heap: vec![1],
            }),
            results: Vec::new(),
        };
        assert_ne!(closed_child_open_parent, base_snap);
        assert_eq!(
            Pathfinder::from_snapshot(&grid4x1, &closed_child_open_parent).err(),
            Some(PathfinderError::InvalidSnapshot)
        );

        let valid_open_parent_active = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: Some(ActivePathSearchSnapshot {
                request: PathRequest {
                    unit_id: EntityId::new(0, 1),
                    start: cell(0, 0),
                    goal: cell(3, 0),
                },
                grid_terrain_fingerprint: grid4x1.terrain_fingerprint(),
                grid_state_fingerprint: grid4x1.state_fingerprint(),
                expansions: 1,
                touched: vec![
                    PathSearchCellSnapshot {
                        cell_index: 0,
                        g_score: 0,
                        parent: u32::MAX,
                        closed: true,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 1,
                        g_score: 1_000,
                        parent: 0,
                        closed: false,
                    },
                ],
                open_heap: vec![1],
            }),
            results: Vec::new(),
        };
        assert_ne!(valid_open_parent_active, base_snap);
        assert_ne!(valid_open_parent_active, closed_child_open_parent);
        let restored_valid_active = Pathfinder::from_snapshot(&grid4x1, &valid_open_parent_active)
            .map_err(|e| e.to_string())?;
        assert_eq!(
            restored_valid_active.to_snapshot(),
            valid_open_parent_active
        );

        let short_expansions_found = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: None,
            results: vec![PathResult {
                unit_id: EntityId::new(0, 1),
                start: cell(0, 0),
                goal: cell(3, 0),
                outcome: PathOutcome::Found,
                path: vec![cell(0, 0), cell(1, 0), cell(2, 0), cell(3, 0)],
                expansions: 0,
            }],
        };
        assert_ne!(short_expansions_found, base_snap);
        assert_eq!(
            Pathfinder::from_snapshot(&grid4x1, &short_expansions_found).err(),
            Some(PathfinderError::InvalidSnapshot)
        );

        let nonzero_immediate_found = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: None,
            results: vec![PathResult {
                unit_id: EntityId::new(0, 1),
                start: cell(0, 0),
                goal: cell(0, 0),
                outcome: PathOutcome::Found,
                path: vec![cell(0, 0)],
                expansions: 1,
            }],
        };
        assert_ne!(nonzero_immediate_found, base_snap);
        assert_eq!(
            Pathfinder::from_snapshot(&grid4x1, &nonzero_immediate_found).err(),
            Some(PathfinderError::InvalidSnapshot)
        );

        let nonzero_unreachable = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: None,
            results: vec![PathResult {
                unit_id: EntityId::new(0, 1),
                start: cell(0, 0),
                goal: cell(3, 0),
                outcome: PathOutcome::Unreachable,
                path: Vec::new(),
                expansions: 1,
            }],
        };
        assert_ne!(nonzero_unreachable, base_snap);
        assert_eq!(
            Pathfinder::from_snapshot(&grid4x1, &nonzero_unreachable).err(),
            Some(PathfinderError::InvalidSnapshot)
        );

        let valid_found_path = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: None,
            results: vec![PathResult {
                unit_id: EntityId::new(0, 1),
                start: cell(0, 0),
                goal: cell(3, 0),
                outcome: PathOutcome::Found,
                path: vec![cell(0, 0), cell(1, 0), cell(2, 0), cell(3, 0)],
                expansions: 4,
            }],
        };
        assert_ne!(valid_found_path, base_snap);
        assert_ne!(valid_found_path, short_expansions_found);
        let restored_valid_found =
            Pathfinder::from_snapshot(&grid4x1, &valid_found_path).map_err(|e| e.to_string())?;
        assert_eq!(restored_valid_found.to_snapshot(), valid_found_path);

        let valid_immediate_found = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: None,
            results: vec![PathResult {
                unit_id: EntityId::new(0, 1),
                start: cell(2, 0),
                goal: cell(2, 0),
                outcome: PathOutcome::Found,
                path: vec![cell(2, 0)],
                expansions: 0,
            }],
        };
        assert_ne!(valid_immediate_found, base_snap);
        assert_ne!(valid_immediate_found, nonzero_immediate_found);
        let restored_valid_immediate = Pathfinder::from_snapshot(&grid4x1, &valid_immediate_found)
            .map_err(|e| e.to_string())?;
        assert_eq!(
            restored_valid_immediate.to_snapshot(),
            valid_immediate_found
        );

        let valid_unreachable = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: None,
            results: vec![PathResult {
                unit_id: EntityId::new(0, 1),
                start: cell(0, 0),
                goal: cell(3, 0),
                outcome: PathOutcome::Unreachable,
                path: Vec::new(),
                expansions: 0,
            }],
        };
        assert_ne!(valid_unreachable, base_snap);
        assert_ne!(valid_unreachable, nonzero_unreachable);
        let restored_valid_unreachable =
            Pathfinder::from_snapshot(&grid4x1, &valid_unreachable).map_err(|e| e.to_string())?;
        assert_eq!(restored_valid_unreachable.to_snapshot(), valid_unreachable);

        let disconnected_grid = grid_of(3, 1, vec![Clear, Water, Clear])?;
        let disconnected_active = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: Some(ActivePathSearchSnapshot {
                request: request(0, 1, 0, 0, 2, 0),
                grid_terrain_fingerprint: disconnected_grid.terrain_fingerprint(),
                grid_state_fingerprint: disconnected_grid.state_fingerprint(),
                expansions: 0,
                touched: vec![PathSearchCellSnapshot {
                    cell_index: 0,
                    g_score: 0,
                    parent: u32::MAX,
                    closed: false,
                }],
                open_heap: vec![0],
            }),
            results: Vec::new(),
        };
        assert_eq!(
            Pathfinder::from_snapshot(&disconnected_grid, &disconnected_active).err(),
            Some(PathfinderError::InvalidSnapshot)
        );
        let mut stale_disconnected = disconnected_active.clone();
        let Some(stale_active) = stale_disconnected.active.as_mut() else {
            return Err("disconnected fixture missing active".to_string());
        };
        stale_active.grid_state_fingerprint ^= 1;
        assert_ne!(stale_disconnected, disconnected_active);
        let mut restored_stale = Pathfinder::from_snapshot(&disconnected_grid, &stale_disconnected)
            .map_err(|e| e.to_string())?;
        assert_eq!(restored_stale.to_snapshot(), stale_disconnected);
        let mut disconnected_mut = disconnected_grid.clone();
        assert_eq!(
            restored_stale
                .process_tick(&mut disconnected_mut, 10)
                .map_err(|e| e.to_string())?,
            0
        );
        let disconnected_result = restored_stale
            .result(EntityId::new(0, 1))
            .ok_or_else(|| "missing disconnected result".to_string())?;
        assert_eq!(disconnected_result.outcome, PathOutcome::Unreachable);
        assert!(disconnected_result.path.is_empty());
        assert_eq!(disconnected_result.expansions, 0);
        let restored_after_restart =
            Pathfinder::from_snapshot(&disconnected_grid, &restored_stale.to_snapshot())
                .map_err(|e| e.to_string())?;
        assert_eq!(
            restored_after_restart.to_snapshot(),
            restored_stale.to_snapshot()
        );

        let empty_grid = PathGrid::empty();
        let active_only = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: base_snap.active.clone(),
            results: Vec::new(),
        };
        assert_ne!(active_only, base_snap);
        assert_eq!(
            Pathfinder::from_snapshot(&empty_grid, &active_only).err(),
            Some(PathfinderError::InvalidSnapshot)
        );

        let empty_snap = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: None,
            results: Vec::new(),
        };
        let restored_empty =
            Pathfinder::from_snapshot(&grid, &empty_snap).map_err(|e| e.to_string())?;
        assert_eq!(restored_empty.to_snapshot(), empty_snap);
        let restored_empty_grid =
            Pathfinder::from_snapshot(&empty_grid, &empty_snap).map_err(|e| e.to_string())?;
        assert_eq!(restored_empty_grid.to_snapshot(), empty_snap);

        let queue_only = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: vec![request(5, 1, 0, 0, 1, 0)],
            active: None,
            results: Vec::new(),
        };
        let restored_queue_only =
            Pathfinder::from_snapshot(&grid, &queue_only).map_err(|e| e.to_string())?;
        assert_eq!(restored_queue_only.to_snapshot(), queue_only);

        let results_only = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: None,
            results: vec![PathResult {
                unit_id: EntityId::new(0, 1),
                start: cell(0, 0),
                goal: cell(0, 0),
                outcome: PathOutcome::Found,
                path: vec![cell(0, 0)],
                expansions: 0,
            }],
        };
        let restored_results_only =
            Pathfinder::from_snapshot(&grid, &results_only).map_err(|e| e.to_string())?;
        assert_eq!(restored_results_only.to_snapshot(), results_only);

        let two_cell = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: None,
            results: vec![PathResult {
                unit_id: EntityId::new(0, 1),
                start: cell(0, 0),
                goal: cell(0, 1),
                outcome: PathOutcome::Found,
                path: vec![cell(0, 0), cell(0, 1)],
                expansions: 2,
            }],
        };
        assert_ne!(two_cell, base_snap);
        let restored_two_cell =
            Pathfinder::from_snapshot(&grid, &two_cell).map_err(|e| e.to_string())?;
        assert_eq!(restored_two_cell.to_snapshot(), two_cell);

        let mut stale_base = base_snap.clone();
        let Some(active) = stale_base.active.as_mut() else {
            return Err("base snapshot missing active".to_string());
        };
        active.grid_state_fingerprint ^= 1;
        assert_ne!(stale_base, base_snap);
        let restored_stale_base =
            Pathfinder::from_snapshot(&grid, &stale_base).map_err(|e| e.to_string())?;
        assert_eq!(restored_stale_base.to_snapshot(), stale_base);

        let mut valid_two_step_result = base_snap.clone();
        let Some(result) = valid_two_step_result.results.first_mut() else {
            return Err("base snapshot missing result 0".to_string());
        };
        result.goal = cell(0, 1);
        result.path = vec![cell(0, 0), cell(0, 1)];
        result.expansions = 2;
        assert_ne!(valid_two_step_result, base_snap);
        let restored_valid_two_step =
            Pathfinder::from_snapshot(&grid, &valid_two_step_result).map_err(|e| e.to_string())?;
        assert_eq!(restored_valid_two_step.to_snapshot(), valid_two_step_result);

        let unknown_current_json = format!(
            "{{\"format_version\":{},\"queue\":[],\"active\":null,\"results\":[],\"unknown_current\":true}}",
            PATHFINDER_SNAPSHOT_FORMAT_VERSION
        );
        let parsed_unknown: PathfinderSnapshot =
            serde_json::from_str(&unknown_current_json).map_err(|e| e.to_string())?;
        assert_eq!(
            parsed_unknown.format_version,
            PATHFINDER_SNAPSHOT_FORMAT_VERSION
        );
        let restored_unknown =
            Pathfinder::from_snapshot(&grid, &parsed_unknown).map_err(|e| e.to_string())?;
        assert_eq!(restored_unknown.to_snapshot(), empty_snap);

        let next_json = format!(
            "{{\"format_version\":{},\"queue\":[],\"active\":null,\"results\":[],\"unknown_future\":true}}",
            PATHFINDER_SNAPSHOT_FORMAT_VERSION + 1
        );
        let parsed_next: PathfinderSnapshot =
            serde_json::from_str(&next_json).map_err(|e| e.to_string())?;
        assert_eq!(
            parsed_next.format_version,
            PATHFINDER_SNAPSHOT_FORMAT_VERSION + 1
        );
        assert_eq!(
            Pathfinder::from_snapshot(&grid, &parsed_next).err(),
            Some(PathfinderError::InvalidSnapshot)
        );

        let nested_unknown_json = "{\"unit_id\":{\"slot\":0,\"generation\":1},\"start\":{\"x\":0,\"y\":0},\"goal\":{\"x\":0,\"y\":0},\"unknown_nested\":1}";
        let nested_result: Result<PathRequest, serde_json::Error> =
            serde_json::from_str(nested_unknown_json);
        assert!(nested_result.is_err());
        let strict_request_unknown = "{\"unit_id\":{\"slot\":0,\"generation\":1,\"extra\":true},\"start\":{\"x\":0,\"y\":0},\"goal\":{\"x\":0,\"y\":0}}";
        let strict_request_parsed: Result<PathRequest, serde_json::Error> =
            serde_json::from_str(strict_request_unknown);
        assert!(strict_request_parsed.is_err());
        let valid_request_json = "{\"unit_id\":{\"slot\":0,\"generation\":1},\"start\":{\"x\":0,\"y\":0},\"goal\":{\"x\":0,\"y\":0}}";
        let valid_request: PathRequest =
            serde_json::from_str(valid_request_json).map_err(|e| e.to_string())?;
        assert_eq!(valid_request.unit_id, EntityId::new(0, 1));
        let strict_result_unknown = "{\"unit_id\":{\"slot\":0,\"generation\":1,\"extra\":true},\"start\":{\"x\":0,\"y\":0},\"goal\":{\"x\":0,\"y\":0},\"outcome\":\"Unreachable\",\"path\":[],\"expansions\":0}";
        let strict_result_parsed: Result<PathResult, serde_json::Error> =
            serde_json::from_str(strict_result_unknown);
        assert!(strict_result_parsed.is_err());
        let valid_result_json = "{\"unit_id\":{\"slot\":0,\"generation\":1},\"start\":{\"x\":0,\"y\":0},\"goal\":{\"x\":0,\"y\":0},\"outcome\":\"Unreachable\",\"path\":[],\"expansions\":0}";
        let valid_result: PathResult =
            serde_json::from_str(valid_result_json).map_err(|e| e.to_string())?;
        assert_eq!(valid_result.unit_id, EntityId::new(0, 1));
        assert_eq!(valid_result.outcome, PathOutcome::Unreachable);

        let edge_grid = all_clear(3, 3)?;
        let edge_violation = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: Some(ActivePathSearchSnapshot {
                request: request(6, 1, 0, 0, 1, 0),
                grid_terrain_fingerprint: edge_grid.terrain_fingerprint(),
                grid_state_fingerprint: edge_grid.state_fingerprint(),
                expansions: 3,
                touched: vec![
                    PathSearchCellSnapshot {
                        cell_index: 0,
                        g_score: 0,
                        parent: u32::MAX,
                        closed: true,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 1,
                        g_score: 3000,
                        parent: 4,
                        closed: false,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 2,
                        g_score: 3414,
                        parent: 4,
                        closed: false,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 3,
                        g_score: 1000,
                        parent: 0,
                        closed: true,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 4,
                        g_score: 2000,
                        parent: 3,
                        closed: true,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 5,
                        g_score: 3000,
                        parent: 4,
                        closed: false,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 6,
                        g_score: 2000,
                        parent: 3,
                        closed: false,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 7,
                        g_score: 3000,
                        parent: 4,
                        closed: false,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 8,
                        g_score: 3414,
                        parent: 4,
                        closed: false,
                    },
                ],
                open_heap: vec![1, 2, 5, 6, 7, 8],
            }),
            results: Vec::new(),
        };
        assert_eq!(
            Pathfinder::from_snapshot(&edge_grid, &edge_violation).err(),
            Some(PathfinderError::InvalidSnapshot)
        );

        let closed_f_grid = all_clear(3, 3)?;
        let closed_f_snap = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: Some(ActivePathSearchSnapshot {
                request: request(6, 1, 0, 0, 2, 2),
                grid_terrain_fingerprint: closed_f_grid.terrain_fingerprint(),
                grid_state_fingerprint: closed_f_grid.state_fingerprint(),
                expansions: 2,
                touched: vec![
                    PathSearchCellSnapshot {
                        cell_index: 0,
                        g_score: 0,
                        parent: u32::MAX,
                        closed: true,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 1,
                        g_score: 1000,
                        parent: 0,
                        closed: false,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 3,
                        g_score: 1000,
                        parent: 0,
                        closed: true,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 4,
                        g_score: 1414,
                        parent: 0,
                        closed: false,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 6,
                        g_score: 2000,
                        parent: 3,
                        closed: false,
                    },
                    PathSearchCellSnapshot {
                        cell_index: 7,
                        g_score: 2414,
                        parent: 3,
                        closed: false,
                    },
                ],
                open_heap: vec![4, 1, 7, 6],
            }),
            results: Vec::new(),
        };
        assert_eq!(
            Pathfinder::from_snapshot(&closed_f_grid, &closed_f_snap).err(),
            Some(PathfinderError::InvalidSnapshot)
        );

        let expand_grid = all_clear(2, 1)?;
        let mut broken_active = ActiveSearch {
            request: request(9, 1, 0, 0, 1, 0),
            grid_width: expand_grid.width(),
            grid_height: expand_grid.height(),
            grid_terrain_fingerprint: expand_grid.terrain_fingerprint(),
            grid_state_fingerprint: expand_grid.state_fingerprint(),
            expansions: 0,
            g_score: vec![0, 1000],
            parent: vec![NO_PARENT, NO_PARENT],
            closed: vec![false, false],
            heap: vec![1],
            heap_pos: vec![NO_HEAP_INDEX, 0],
        };
        let broken_result = expand_node(&mut broken_active, &expand_grid)
            .ok_or_else(|| "expected defensive result".to_string())?;
        assert_eq!(broken_result.outcome, PathOutcome::Unreachable);
        assert!(broken_result.path.is_empty());
        assert_eq!(broken_result.expansions, 0);
        assert!(result_outcome_consistent(&broken_result, 2));
        Ok(())
    }

    #[test]
    fn pathfinder_pending_request_and_grid_compatibility() -> Result<(), String> {
        let mut grid = walled_six_by_six()?;
        let mut pf = Pathfinder::new();
        assert!(pf.is_grid_compatible(&grid));

        let r0 = request(0, 1, 0, 0, 5, 0);
        let r1 = request(1, 1, 0, 1, 5, 1);
        let r2 = request(2, 1, 0, 2, 0, 2);
        enqueue_ok(&mut pf, &grid, r0.clone())?;
        enqueue_ok(&mut pf, &grid, r1.clone())?;
        enqueue_ok(&mut pf, &grid, r2.clone())?;
        assert_eq!(pf.pending_request(EntityId::new(0, 1)), Some(&r0));
        assert_eq!(pf.pending_request(EntityId::new(1, 1)), Some(&r1));
        assert_eq!(pf.pending_request(EntityId::new(9, 1)), None);

        // Process 1 expansion so r0 becomes active while r1 remains queued.
        let used = process_ok(&mut pf, &mut grid, 1)?;
        assert_eq!(used, 1);
        assert_eq!(pf.active_request(), Some(&r0));
        assert_eq!(pf.pending_request(EntityId::new(0, 1)), Some(&r0));
        assert_eq!(pf.pending_request(EntityId::new(1, 1)), Some(&r1));

        // Same dimensions and terrain remain compatible; mismatched dims or terrain do not.
        assert!(pf.is_grid_compatible(&grid));
        let smaller = all_clear(4, 4)?;
        assert!(!pf.is_grid_compatible(&smaller));
        let diff_terrain = all_clear(6, 6)?;
        assert!(!pf.is_grid_compatible(&diff_terrain));

        // Drain r0, r1, r2 so r2 is results-only: pending_request must return None.
        let _ = process_ok(&mut pf, &mut grid, MAX_EXPANSIONS_PER_TICK)?;
        assert!(pf.result(EntityId::new(2, 1)).is_some());
        assert_eq!(pf.pending_request(EntityId::new(2, 1)), None);
        assert_eq!(pf.pending_request(EntityId::new(0, 1)), None);
        assert_eq!(pf.pending_request(EntityId::new(1, 1)), None);
        Ok(())
    }

    #[test]
    fn pathfinder_cancel_removes_active_queued_and_result() -> Result<(), String> {
        let mut grid = walled_six_by_six()?;
        let mut pf = Pathfinder::new();
        let id_res = EntityId::new(0, 1);
        let id_act = EntityId::new(1, 1);
        let id_que = EntityId::new(2, 1);
        let id_keep = EntityId::new(3, 1);

        let r_res = request(0, 1, 0, 0, 0, 0);
        let r_act = request(1, 1, 0, 0, 5, 0);
        let r_que = request(2, 1, 0, 1, 5, 1);
        let r_keep = request(3, 1, 0, 2, 5, 2);
        enqueue_ok(&mut pf, &grid, r_res)?;
        enqueue_ok(&mut pf, &grid, r_act.clone())?;
        enqueue_ok(&mut pf, &grid, r_que)?;
        enqueue_ok(&mut pf, &grid, r_keep.clone())?;

        // 1 expansion resolves r_res immediately into results and leaves r_act active.
        assert_eq!(process_ok(&mut pf, &mut grid, 1)?, 1);
        assert!(pf.result(id_res).is_some());
        assert_eq!(pf.active_request(), Some(&r_act));
        assert_eq!(pf.pending_len(), 2);

        assert!(!pf.cancel(EntityId::new(99, 1)));
        assert!(pf.cancel(id_act));
        assert!(!pf.cancel(id_act));
        assert_eq!(pf.active_request(), None);

        assert!(pf.cancel(id_que));
        assert!(!pf.cancel(id_que));
        assert_eq!(pf.pending_len(), 1);
        assert_eq!(pf.pending_request(id_keep), Some(&r_keep));

        assert!(pf.cancel(id_res));
        assert!(!pf.cancel(id_res));
        assert_eq!(pf.result_count(), 0);

        let snap = pf.to_snapshot();
        let restored = Pathfinder::from_snapshot(&grid, &snap).map_err(|e| e.to_string())?;
        assert_eq!(canonical_bytes(&restored), canonical_bytes(&pf));
        assert_eq!(restored.pending_request(id_keep), Some(&r_keep));
        Ok(())
    }
}
