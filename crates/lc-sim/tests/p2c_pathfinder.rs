// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for `INC-P2-C` (path grid, budgeted pathfinder, world integration).

use lc_math::{LogicRng, xxhash64};
use lc_sim::PathTerrain::{self, Clear, Water};
use lc_sim::{
    EntityId, MAX_EXPANSIONS_PER_TICK, MAX_PATH_QUEUE_LEN, PathCell, PathGrid, PathOutcome,
    PathRequest, Pathfinder, SNAPSHOT_FORMAT_VERSION, SimCommand, World, WorldSnapshot,
};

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
    let height_usize = usize::try_from(height).map_err(|_| "height must fit usize".to_string())?;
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

fn enqueue_ok(pf: &mut Pathfinder, grid: &PathGrid, req: PathRequest) -> Result<(), String> {
    pf.enqueue(grid, req).map_err(|e| e.to_string())
}

fn process_ok(pf: &mut Pathfinder, grid: &mut PathGrid, budget: u32) -> Result<u32, String> {
    pf.process_tick(grid, budget).map_err(|e| e.to_string())
}

fn continuation_commands_for_tick(tick: u64) -> Vec<SimCommand> {
    let mut out = Vec::new();
    if tick % 7 == 0 {
        out.push(SimCommand::GrantCredits {
            player: u32::try_from(tick % 3).unwrap_or(0),
            amount: 50,
        });
    }
    if tick % 11 == 0 {
        out.push(SimCommand::SpendCredits {
            player: u32::try_from(tick % 4).unwrap_or(0),
            cost: 80,
        });
    }
    if tick % 97 == 0 {
        out.push(SimCommand::SpendCredits {
            player: 99,
            cost: 1,
        });
    }
    out
}

fn apply_path_state(snap: &mut WorldSnapshot, grid: &PathGrid, pf: &Pathfinder) {
    snap.path_grid = grid.to_snapshot();
    snap.pathfinder = pf.to_snapshot();
}

#[test]
fn p2c_world_snapshot_and_hash_cover_path_grid_and_pathfinder() -> Result<(), String> {
    let world = World::new(7, 4, 1_000);
    assert_eq!(SNAPSHOT_FORMAT_VERSION, 12);
    let empty = world.to_snapshot();
    assert_eq!(empty.path_grid, PathGrid::empty().to_snapshot());
    assert_eq!(empty.pathfinder, Pathfinder::new().to_snapshot());
    assert_eq!(empty.path_grid.format_version, 1);
    assert_eq!(empty.path_grid.width, 0);
    assert_eq!(empty.path_grid.height, 0);
    assert!(empty.path_grid.terrain.is_empty());
    assert!(empty.path_grid.blockers.is_empty());
    assert!(!empty.path_grid.zones_dirty);
    assert_eq!(empty.pathfinder.format_version, 1);
    assert!(empty.pathfinder.queue.is_empty());
    assert!(empty.pathfinder.active.is_none());
    assert!(empty.pathfinder.results.is_empty());
    assert_eq!(world.path_grid().cell_count(), 0);
    assert_eq!(world.pathfinder().pending_len(), 0);
    assert_eq!(world.pathfinder().result_count(), 0);
    assert_eq!(world.pathfinder().active_request(), None);

    let rows = [
        [Clear, Clear, Water, Clear, Clear],
        [Clear, Clear, Water, Clear, Clear],
        [Clear, Clear, Water, Clear, Clear],
        [Clear, Clear, Clear, Clear, Clear],
    ];
    let terrain: Vec<PathTerrain> = rows.into_iter().flatten().collect();
    let mut grid = grid_of(5, 4, terrain)?;
    let mut pf = Pathfinder::new();
    let id0 = EntityId::new(0, 1);
    let long_request = request(1, 1, 0, 0, 4, 0);
    enqueue_ok(&mut pf, &grid, request(0, 1, 0, 0, 0, 0))?;
    enqueue_ok(&mut pf, &grid, long_request.clone())?;
    assert_eq!(process_ok(&mut pf, &mut grid, 2)?, 2);
    let active_req = pf
        .active_request()
        .ok_or_else(|| "expected active request".to_string())?;
    assert_eq!(active_req.unit_id, long_request.unit_id);
    assert!(pf.result(id0).is_some());
    enqueue_ok(&mut pf, &grid, request(2, 1, 0, 0, 4, 3))?;
    assert_eq!(pf.pending_len(), 1);

    let mut snap = empty.clone();
    apply_path_state(&mut snap, &grid, &pf);
    assert_ne!(snap, empty);
    let base_world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    assert_eq!(base_world.to_snapshot(), snap);
    let base_hash = base_world.hash_state();
    let empty_hash = World::new(7, 4, 1_000).hash_state();
    assert_ne!(base_hash, empty_hash);
    let json = serde_json::to_string(&snap).map_err(|e| e.to_string())?;
    let parsed: WorldSnapshot = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    assert_eq!(parsed, snap);
    let parsed_world = World::from_snapshot(&parsed).map_err(|e| e.to_string())?;
    assert_eq!(parsed_world.hash_state(), base_hash);
    assert_eq!(parsed_world.to_snapshot(), snap);
    assert_eq!(base_world.path_grid().cell_count(), grid.cell_count());
    assert_eq!(base_world.pathfinder().pending_len(), 1);
    assert_eq!(base_world.pathfinder().result_count(), 1);
    assert_eq!(
        base_world.pathfinder().active_request(),
        Some(&long_request)
    );
    assert_eq!(base_world.pathfinder().result(id0), pf.result(id0));
    let active_snapshot = snap
        .pathfinder
        .active
        .as_ref()
        .ok_or_else(|| "snapshot missing active search".to_string())?;
    assert_eq!(
        active_snapshot.grid_terrain_fingerprint,
        grid.terrain_fingerprint()
    );
    assert_eq!(
        active_snapshot.grid_state_fingerprint,
        grid.state_fingerprint()
    );
    assert!(active_snapshot.expansions >= 1);

    let mut dirty = snap.clone();
    dirty.path_grid.zones_dirty = true;
    assert_ne!(dirty, snap);
    let dirty_world = World::from_snapshot(&dirty).map_err(|e| e.to_string())?;
    assert!(dirty_world.path_grid().zones_dirty());
    assert_eq!(dirty_world.to_snapshot(), dirty);
    assert_ne!(dirty_world.hash_state(), base_hash);

    let assert_hash_differs = |mutated: &WorldSnapshot, label: &str| -> Result<(), String> {
        assert_ne!(mutated, &snap, "{label} mutation had no effect");
        let restored =
            World::from_snapshot(mutated).map_err(|e| format!("{label} restore failed: {e}"))?;
        assert_ne!(
            restored.hash_state(),
            base_hash,
            "{label} hash did not change"
        );
        assert_eq!(
            restored.to_snapshot(),
            *mutated,
            "{label} snapshot roundtrip mismatch"
        );
        Ok(())
    };

    let mut changed_terrain = snap.clone();
    let Some(water_cell) = changed_terrain.path_grid.terrain.get_mut(2) else {
        return Err("missing water terrain cell".to_string());
    };
    assert_eq!(*water_cell, 1);
    *water_cell = 2;
    let changed_grid =
        PathGrid::from_snapshot(&changed_terrain.path_grid).map_err(|e| e.to_string())?;
    let changed_terrain_fp = changed_grid.terrain_fingerprint();
    let Some(active) = changed_terrain.pathfinder.active.as_mut() else {
        return Err("missing active search for terrain mutation".to_string());
    };
    active.grid_terrain_fingerprint = changed_terrain_fp;
    assert_hash_differs(&changed_terrain, "terrain cell water to cliff")?;

    let mut changed_blocker = snap.clone();
    let Some(blocker_cell) = changed_blocker.path_grid.blockers.first_mut() else {
        return Err("missing blocker cell".to_string());
    };
    assert_eq!(*blocker_cell, 0);
    *blocker_cell = 1;
    assert_hash_differs(&changed_blocker, "blocker count")?;

    let mut toggled_dirty = snap.clone();
    toggled_dirty.path_grid.zones_dirty = !toggled_dirty.path_grid.zones_dirty;
    assert_hash_differs(&toggled_dirty, "zones_dirty toggle")?;

    let mut appended_request = snap.clone();
    appended_request
        .pathfinder
        .queue
        .push(request(3, 1, 0, 0, 1, 0));
    assert_hash_differs(&appended_request, "pending request appended")?;

    let mut advanced = snap.clone();
    let mut pf2 = Pathfinder::from_snapshot(&grid, &snap.pathfinder).map_err(|e| e.to_string())?;
    let mut grid2 = grid.clone();
    assert_eq!(process_ok(&mut pf2, &mut grid2, 1)?, 1);
    advanced.pathfinder = pf2.to_snapshot();
    assert_hash_differs(&advanced, "advanced expansion")?;

    let mut removed_result = snap.clone();
    assert!(!removed_result.pathfinder.results.is_empty());
    removed_result.pathfinder.results.remove(0);
    assert_hash_differs(&removed_result, "result removed")?;
    Ok(())
}

#[test]
fn p2c_world_hash_matches_manual_canonical_bytes() -> Result<(), String> {
    let grid = grid_of(2, 1, vec![Clear, Water])?;
    let mut pf = Pathfinder::new();
    enqueue_ok(&mut pf, &grid, request(0, 1, 0, 0, 1, 0))?;
    let mut snap = World::new(42, 2, 100).to_snapshot();
    apply_path_state(&mut snap, &grid, &pf);
    let world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    assert_eq!(world.to_snapshot(), snap);

    let rng_state = LogicRng::from_seed(42).state();
    let mut expected = Vec::new();
    // Arena: empty slots count and free-list count.
    expected.extend_from_slice(&[0, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    // Components: zero slots.
    expected.extend_from_slice(&[0, 0, 0, 0]);
    // Motion columns: zero slots.
    expected.extend_from_slice(&[0, 0, 0, 0]);
    // Physics columns: zero slots.
    expected.extend_from_slice(&[0, 0, 0, 0]);
    // Weapon columns: zero slots.
    expected.extend_from_slice(&[0, 0, 0, 0]);
    // Projectile store: empty (next_id 1, len 0).
    expected.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // Turret columns: zero slots.
    expected.extend_from_slice(&[0, 0, 0, 0]);
    // Brain columns: zero slots.
    expected.extend_from_slice(&[0, 0, 0, 0]);
    // Lifecycle columns: zero slots.
    expected.extend_from_slice(&[0, 0, 0, 0]);
    // Debris store: empty (next_id 1, len 0).
    expected.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // Death events: empty.
    expected.extend_from_slice(&[0, 0, 0, 0]);
    // Vision columns: zero slots.
    expected.extend_from_slice(&[0, 0, 0, 0]);
    // Shroud grid: empty (44B).
    expected.extend_from_slice(&[0_u8; 12]);
    expected.extend_from_slice(&[30, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
    expected.extend_from_slice(&[0_u8; 20]);
    // Partition: zero cells.
    expected.extend_from_slice(&[0, 0, 0, 0]);
    // Path grid: width 2, height 1, terrain Clear/Water, two zero blockers, clean.
    expected.extend_from_slice(&[2, 0, 0, 0]);
    expected.extend_from_slice(&[1, 0, 0, 0]);
    expected.extend_from_slice(&[0, 1]);
    expected.extend_from_slice(&[0_u8; 8]);
    expected.extend_from_slice(&[0]);
    // Pathfinder: one queued request, inactive, no results.
    expected.extend_from_slice(&[1, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    expected.extend_from_slice(&[1, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    expected.extend_from_slice(&[1, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    expected.extend_from_slice(&[0]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    // World scalar fields.
    expected.extend_from_slice(&[0_u8; 8]);
    expected.extend_from_slice(&42_u64.to_le_bytes());
    for word in rng_state {
        expected.extend_from_slice(&word.to_le_bytes());
    }
    expected.extend_from_slice(&[2, 0, 0, 0]);
    expected.extend_from_slice(&[100, 0, 0, 0]);
    expected.extend_from_slice(&[100, 0, 0, 0]);
    expected.extend_from_slice(&[0, 0, 0, 0]);
    expected.extend_from_slice(&[0_u8; 8]);
    expected.extend_from_slice(&[0_u8; 8]);
    assert_eq!(expected.len(), 248);
    assert_eq!(
        world.hash_state(),
        xxhash64(0x4C43_2026_0001_0001, &expected)
    );

    let mut expected_empty = Vec::new();
    // Arena: empty slots count and free-list count.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Components: zero slots.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Motion columns: zero slots.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Physics columns: zero slots.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Weapon columns: zero slots.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Projectile store: empty (next_id 1, len 0).
    expected_empty.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // Turret columns: zero slots.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Brain columns: zero slots.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Lifecycle columns: zero slots.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Debris store: empty (next_id 1, len 0).
    expected_empty.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // Death events: empty.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Vision columns: zero slots.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Shroud grid: empty (44B).
    expected_empty.extend_from_slice(&[0_u8; 12]);
    expected_empty.extend_from_slice(&[30, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0_u8; 20]);
    // Partition: zero cells.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // Empty path grid.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0]);
    // Empty pathfinder.
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0]);
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    // World scalar fields.
    expected_empty.extend_from_slice(&[0_u8; 8]);
    expected_empty.extend_from_slice(&42_u64.to_le_bytes());
    for word in rng_state {
        expected_empty.extend_from_slice(&word.to_le_bytes());
    }
    expected_empty.extend_from_slice(&[2, 0, 0, 0]);
    expected_empty.extend_from_slice(&[100, 0, 0, 0]);
    expected_empty.extend_from_slice(&[100, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0, 0, 0, 0]);
    expected_empty.extend_from_slice(&[0_u8; 8]);
    expected_empty.extend_from_slice(&[0_u8; 8]);
    assert_eq!(expected_empty.len(), 214);
    let empty_world = World::new(42, 2, 100);
    assert_eq!(
        empty_world.hash_state(),
        xxhash64(0x4C43_2026_0001_0001, &expected_empty)
    );
    assert_ne!(world.hash_state(), empty_world.hash_state());
    Ok(())
}

#[test]
fn p2c_world_snapshot_validation_rejects_pathfinder_inconsistency() -> Result<(), String> {
    let rows = [
        [Clear, Clear, Clear, Clear],
        [Clear, Clear, Clear, Clear],
        [Clear, Clear, Clear, Water],
    ];
    let terrain: Vec<PathTerrain> = rows.into_iter().flatten().collect();
    let mut grid = grid_of(4, 3, terrain)?;
    let mut pf = Pathfinder::new();
    enqueue_ok(&mut pf, &grid, request(0, 1, 0, 0, 0, 0))?;
    enqueue_ok(&mut pf, &grid, request(1, 1, 0, 0, 3, 0))?;
    enqueue_ok(&mut pf, &grid, request(2, 1, 0, 0, 2, 2))?;
    assert_eq!(process_ok(&mut pf, &mut grid, 2)?, 2);
    let mut base = World::new(9, 4, 500).to_snapshot();
    apply_path_state(&mut base, &grid, &pf);
    assert!(World::from_snapshot(&base).is_ok());
    assert_eq!(base.pathfinder.results.len(), 1);
    assert_eq!(base.pathfinder.queue.len(), 1);
    assert!(base.pathfinder.active.is_some());
    let width_i32 = i32::try_from(grid.width()).map_err(|_| "width".to_string())?;
    let height_i32 = i32::try_from(grid.height()).map_err(|_| "height".to_string())?;
    let cells_u32 = u32::try_from(grid.cell_count()).map_err(|_| "cells".to_string())?;

    let assert_invalid = |mutated: &WorldSnapshot, label: &str| {
        assert_ne!(mutated, &base, "{label} mutation had no effect");
        assert!(
            World::from_snapshot(mutated).is_err(),
            "expected error for {label}"
        );
    };

    let mut old_world_version = base.clone();
    old_world_version.format_version = 3;
    assert_invalid(&old_world_version, "old world format_version");

    let mut bad_grid_version = base.clone();
    bad_grid_version.path_grid.format_version += 1;
    assert_invalid(&bad_grid_version, "path grid format_version");

    let mut bad_pathfinder_version = base.clone();
    bad_pathfinder_version.pathfinder.format_version += 1;
    assert_invalid(&bad_pathfinder_version, "pathfinder format_version");

    let mut bad_grid_dims = base.clone();
    bad_grid_dims.path_grid.width = 0;
    bad_grid_dims.path_grid.height = 1;
    bad_grid_dims.path_grid.terrain.clear();
    bad_grid_dims.path_grid.blockers.clear();
    assert_invalid(&bad_grid_dims, "path grid zero/one dims");

    let mut short_terrain = base.clone();
    short_terrain.path_grid.terrain.pop();
    assert_invalid(&short_terrain, "path grid terrain length");

    let mut invalid_terrain_code = base.clone();
    invalid_terrain_code.path_grid.terrain[0] = 4;
    assert_invalid(&invalid_terrain_code, "path grid terrain code");

    let mut mismatched_dims = base.clone();
    mismatched_dims.path_grid.width += 1;
    assert_invalid(&mismatched_dims, "path grid dimension mismatch");

    let mut queue_out_of_bounds = base.clone();
    let Some(first_queue) = queue_out_of_bounds.pathfinder.queue.first_mut() else {
        return Err("base queue missing first request".to_string());
    };
    assert_eq!(first_queue.start.x, 0);
    first_queue.start.x = width_i32;
    assert_invalid(&queue_out_of_bounds, "queue request out of bounds");

    let mut active_oob = base.clone();
    let Some(active) = active_oob.pathfinder.active.as_mut() else {
        return Err("base snapshot missing active".to_string());
    };
    active.request.goal.y = height_i32;
    assert_invalid(&active_oob, "active request out of bounds");

    let mut active_touched_oob = base.clone();
    let Some(active) = active_touched_oob.pathfinder.active.as_mut() else {
        return Err("base snapshot missing active".to_string());
    };
    let Some(first_touched) = active.touched.first_mut() else {
        return Err("base active missing touched record".to_string());
    };
    first_touched.cell_index = cells_u32;
    assert_invalid(&active_touched_oob, "active touched cell out of range");

    let mut active_bad_binding = base.clone();
    let Some(active) = active_bad_binding.pathfinder.active.as_mut() else {
        return Err("base snapshot missing active".to_string());
    };
    active.grid_terrain_fingerprint ^= 1;
    assert_invalid(&active_bad_binding, "active terrain fingerprint");

    let mut invalid_result = base.clone();
    let Some(result) = invalid_result.pathfinder.results.first_mut() else {
        return Err("base snapshot missing result".to_string());
    };
    result.path.clear();
    assert_invalid(&invalid_result, "found result empty path");

    let mut queue_cap_exceeded = base.clone();
    let mut cap_queue = Vec::new();
    for i in 0..=MAX_PATH_QUEUE_LEN {
        let slot = u32::try_from(i).map_err(|_| "slot must fit u32".to_string())?;
        cap_queue.push(request(slot, 1, 0, 0, 0, 0));
    }
    queue_cap_exceeded.pathfinder.queue = cap_queue;
    queue_cap_exceeded.pathfinder.active = None;
    queue_cap_exceeded.pathfinder.results.clear();
    assert_eq!(
        queue_cap_exceeded.pathfinder.queue.len(),
        MAX_PATH_QUEUE_LEN + 1
    );
    assert_invalid(&queue_cap_exceeded, "queue cap exceeded");

    let mut dirty = base.clone();
    dirty.path_grid.zones_dirty = true;
    assert_ne!(dirty, base);
    let dirty_world = World::from_snapshot(&dirty).map_err(|e| e.to_string())?;
    assert!(dirty_world.path_grid().zones_dirty());

    let mut empty_path_state = base.clone();
    empty_path_state.path_grid = PathGrid::empty().to_snapshot();
    empty_path_state.pathfinder = Pathfinder::new().to_snapshot();
    assert_ne!(empty_path_state, base);
    assert!(World::from_snapshot(&empty_path_state).is_ok());

    let json = serde_json::to_string(&base).map_err(|e| e.to_string())?;
    let parsed: WorldSnapshot = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    assert_eq!(parsed, base);
    let restored = World::from_snapshot(&parsed).map_err(|e| e.to_string())?;
    assert_eq!(restored.to_snapshot(), base);
    Ok(())
}

#[test]
fn p2c_world_mid_pathfinding_snapshot_continuation_matches_uninterrupted_ticks()
-> Result<(), String> {
    let mut grid = walled_six_by_six()?;
    let mut pf = Pathfinder::new();
    let id_c = EntityId::new(2, 1);
    let id_a = EntityId::new(0, 1);
    let id_b = EntityId::new(1, 1);
    enqueue_ok(&mut pf, &grid, request(2, 1, 0, 0, 0, 0))?;
    enqueue_ok(&mut pf, &grid, request(0, 1, 0, 2, 5, 2))?;
    enqueue_ok(&mut pf, &grid, request(1, 1, 0, 0, 5, 0))?;
    assert_eq!(process_ok(&mut pf, &mut grid, 3)?, 3);
    let active_req = pf
        .active_request()
        .ok_or_else(|| "expected active request".to_string())?;
    assert_eq!(active_req.unit_id, id_a);
    assert_eq!(pf.result_count(), 1);
    assert_eq!(pf.result(id_c).map(|r| r.outcome), Some(PathOutcome::Found));
    assert_eq!(pf.pending_len(), 1);
    let active_snap = pf
        .to_snapshot()
        .active
        .ok_or_else(|| "expected active snapshot".to_string())?;
    assert_eq!(active_snap.expansions, 3);
    assert_eq!(
        active_snap.grid_terrain_fingerprint,
        grid.terrain_fingerprint()
    );
    assert_eq!(active_snap.grid_state_fingerprint, grid.state_fingerprint());
    assert!(!active_snap.open_heap.is_empty());

    let mut base = World::new(321, 4, 500).to_snapshot();
    apply_path_state(&mut base, &grid, &pf);
    let mut world_a = World::from_snapshot(&base).map_err(|e| e.to_string())?;
    let json = serde_json::to_string(&base).map_err(|e| e.to_string())?;
    let parsed: WorldSnapshot = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    let mut world_b = World::from_snapshot(&parsed).map_err(|e| e.to_string())?;
    assert_eq!(world_a.hash_state(), world_b.hash_state());
    assert_eq!(world_a.to_snapshot(), world_b.to_snapshot());
    let initial_snapshot = world_a.to_snapshot();
    let active_before = initial_snapshot.pathfinder.active.clone();
    assert!(active_before.is_some());
    let results_before = initial_snapshot.pathfinder.results.clone();
    assert_eq!(results_before.len(), 1);
    let grid_before = initial_snapshot.path_grid.clone();

    let initial_hash = world_a.hash_state();
    let mut distinct_hashes: Vec<u64> = Vec::new();
    let mut post_step_hashes: Vec<u64> = Vec::new();
    for step in 0..40_u64 {
        for cmd in continuation_commands_for_tick(step) {
            assert!(world_a.enqueue_command(cmd.clone()));
            assert!(world_b.enqueue_command(cmd));
        }
        world_a.step_tick();
        world_b.step_tick();
        let hash_a = world_a.hash_state();
        let hash_b = world_b.hash_state();
        assert_eq!(hash_a, hash_b, "post-load divergence at step {step}");
        assert_eq!(world_a.to_snapshot(), world_b.to_snapshot());
        if !distinct_hashes.contains(&hash_a) {
            distinct_hashes.push(hash_a);
        }
        if !post_step_hashes.contains(&hash_a) {
            post_step_hashes.push(hash_a);
        }
    }
    assert_eq!(world_a.tick(), 40);
    assert_eq!(world_b.tick(), 40);
    assert!(post_step_hashes.iter().any(|hash| *hash != initial_hash));
    assert!(distinct_hashes.len() >= 2);

    let final_snapshot = world_a.to_snapshot();
    assert_eq!(final_snapshot.pathfinder.active, None);
    assert_eq!(world_a.pathfinder().active_request(), None);
    assert_eq!(world_a.pathfinder().pending_len(), 0);
    assert_eq!(world_a.pathfinder().result_count(), 3);
    let final_results = &final_snapshot.pathfinder.results;
    assert_eq!(final_results.len(), 3);
    let expected_units = [
        (id_a, cell(0, 2), cell(5, 2)),
        (id_b, cell(0, 0), cell(5, 0)),
        (id_c, cell(0, 0), cell(0, 0)),
    ];
    for (index, (unit, start, goal)) in expected_units.into_iter().enumerate() {
        let result = final_results
            .get(index)
            .ok_or_else(|| "missing final result".to_string())?;
        assert_eq!(result.unit_id, unit);
        assert_eq!(result.start, start);
        assert_eq!(result.goal, goal);
        assert_eq!(result.outcome, PathOutcome::Found);
        assert!(!result.path.is_empty());
        assert_eq!(result.path.first().copied(), Some(start));
        assert_eq!(result.path.last().copied(), Some(goal));
    }
    assert_eq!(
        final_snapshot.pathfinder.results,
        world_b.to_snapshot().pathfinder.results
    );
    assert_eq!(final_snapshot.path_grid, grid_before);
    assert!(!final_snapshot.path_grid.zones_dirty);
    assert_ne!(final_snapshot.pathfinder, base.pathfinder);

    let mut bad_pf_version = parsed.clone();
    bad_pf_version.pathfinder.format_version += 1;
    assert_ne!(bad_pf_version, parsed);
    assert!(World::from_snapshot(&bad_pf_version).is_err());
    let mut bad_grid_version = parsed.clone();
    bad_grid_version.path_grid.format_version += 1;
    assert_ne!(bad_grid_version, parsed);
    assert!(World::from_snapshot(&bad_grid_version).is_err());
    Ok(())
}

#[test]
fn p2c_world_step_tick_rebuilds_dirty_zones_and_processes_requests() -> Result<(), String> {
    assert_eq!(MAX_EXPANSIONS_PER_TICK, 30_000);
    let mut grid = all_clear(5, 4)?;
    let mut pf = Pathfinder::new();
    enqueue_ok(&mut pf, &grid, request(0, 1, 0, 0, 4, 3))?;
    grid.stamp_blocker_rect(cell(1, 1), cell(1, 1))
        .map_err(|e| e.to_string())?;
    assert!(grid.zones_dirty());
    let mut snap = World::new(11, 2, 100).to_snapshot();
    apply_path_state(&mut snap, &grid, &pf);
    let mut world = World::from_snapshot(&snap).map_err(|e| e.to_string())?;
    assert!(world.path_grid().zones_dirty());
    let before_hash = world.hash_state();
    world.step_tick();
    assert_eq!(world.tick(), 1);
    assert!(!world.path_grid().zones_dirty());
    assert_eq!(world.pathfinder().active_request(), None);
    assert_eq!(world.pathfinder().pending_len(), 0);
    let result = world
        .pathfinder()
        .result(EntityId::new(0, 1))
        .ok_or_else(|| "missing step result".to_string())?;
    assert_eq!(result.outcome, PathOutcome::Found);
    assert_eq!(result.path.first().copied(), Some(cell(0, 0)));
    assert_eq!(result.path.last().copied(), Some(cell(4, 3)));
    assert!(!result.path.contains(&cell(1, 1)));
    for pair in result.path.windows(2) {
        let [a, b] = pair else {
            continue;
        };
        let dx = i64::from(b.x) - i64::from(a.x);
        let dy = i64::from(b.y) - i64::from(a.y);
        assert!(dx.abs() <= 1 && dy.abs() <= 1 && !(dx == 0 && dy == 0));
    }
    assert_ne!(world.hash_state(), before_hash);

    let mut blocked_grid = all_clear(5, 4)?;
    let mut blocked_pf = Pathfinder::new();
    enqueue_ok(&mut blocked_pf, &blocked_grid, request(0, 1, 0, 0, 1, 1))?;
    blocked_grid
        .stamp_blocker_rect(cell(1, 1), cell(1, 1))
        .map_err(|e| e.to_string())?;
    assert!(blocked_grid.zones_dirty());
    let mut blocked_snap = World::new(11, 2, 100).to_snapshot();
    apply_path_state(&mut blocked_snap, &blocked_grid, &blocked_pf);
    let mut blocked_world = World::from_snapshot(&blocked_snap).map_err(|e| e.to_string())?;
    blocked_world.step_tick();
    assert!(!blocked_world.path_grid().zones_dirty());
    assert_eq!(blocked_world.pathfinder().active_request(), None);
    assert_eq!(blocked_world.pathfinder().pending_len(), 0);
    let blocked_result = blocked_world
        .pathfinder()
        .result(EntityId::new(0, 1))
        .ok_or_else(|| "missing blocked result".to_string())?;
    assert_eq!(blocked_result.outcome, PathOutcome::Unreachable);
    assert!(blocked_result.path.is_empty());
    assert_eq!(blocked_result.expansions, 0);

    let mut clean_grid = all_clear(3, 2)?;
    let mut clean_pf = Pathfinder::new();
    enqueue_ok(&mut clean_pf, &clean_grid, request(0, 1, 0, 0, 2, 0))?;
    assert_eq!(process_ok(&mut clean_pf, &mut clean_grid, 1)?, 1);
    assert!(clean_pf.active_request().is_some());
    let mut blocked_terrain = all_clear(3, 2)?;
    blocked_terrain
        .stamp_blocker_rect(cell(1, 0), cell(1, 0))
        .map_err(|e| e.to_string())?;
    assert!(blocked_terrain.zones_dirty());
    assert_eq!(
        blocked_terrain.terrain_fingerprint(),
        clean_grid.terrain_fingerprint()
    );
    assert_ne!(
        blocked_terrain.state_fingerprint(),
        clean_grid.state_fingerprint()
    );
    let mut restart_snap = World::new(12, 2, 100).to_snapshot();
    restart_snap.path_grid = blocked_terrain.to_snapshot();
    restart_snap.pathfinder = clean_pf.to_snapshot();
    let mut restart_world = World::from_snapshot(&restart_snap).map_err(|e| e.to_string())?;
    let pre_hash = restart_world.hash_state();
    restart_world.step_tick();
    assert!(!restart_world.path_grid().zones_dirty());
    assert_eq!(restart_world.pathfinder().active_request(), None);
    assert_eq!(restart_world.pathfinder().pending_len(), 0);
    let restart_result = restart_world
        .pathfinder()
        .result(EntityId::new(0, 1))
        .ok_or_else(|| "missing restart result".to_string())?;
    assert_eq!(restart_result.outcome, PathOutcome::Found);
    assert_eq!(restart_result.path.first().copied(), Some(cell(0, 0)));
    assert_eq!(restart_result.path.last().copied(), Some(cell(2, 0)));
    assert!(!restart_result.path.contains(&cell(1, 0)));
    assert_ne!(restart_world.hash_state(), pre_hash);
    Ok(())
}
