// SPDX-License-Identifier: GPL-3.0-or-later
//! Brain-to-motion/pathfinder order execution and Phase-8 automatic weapon firing.

use lc_math::{Fixed, FixedVec2};

use crate::brain::{
    BRAIN_ARRIVAL_RADIUS, BrainColumns, BrainOrder, BrainState, is_within_radius_2d,
};
use crate::combat::UnitKindClass;
use crate::components::EntityColumns;
use crate::entity::{EntityArena, EntityId};
use crate::locomotor::LocomotorSurface;
use crate::motion::{MAX_MOTION_WAYPOINTS, MotionColumns, MotionState};
use crate::partition::{PartitionGrid, partition_cell_of};
use crate::path_grid::{PathCell, PathGrid, path_cell_center, path_cell_of};
use crate::path_ops::{adjust_destination, tighten_path};
use crate::pathfinder::{PathOutcome, PathRequest, Pathfinder, PathfinderError};
use crate::projectile::{
    AttackerModifiers, CombatContext, DamageTargetMeta, FireShotOutcome, FireShotParams,
    ProjectileError, ProjectileStore, SimPoint3, fire_weapon_shot,
};
use crate::shroud::ShroudGrid;
use crate::turret::{TurretColumns, TurretTarget};
use crate::weapon::{WeaponColumns, WeaponKind, WeaponProfile};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ExecutionError {
    Desynchronized,
    InvalidParameter,
}

impl std::fmt::Display for ExecutionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Desynchronized => {
                write!(f, "execution columns are out of sync with world state")
            }
            Self::InvalidParameter => write!(f, "invalid execution parameter"),
        }
    }
}

impl std::error::Error for ExecutionError {}

#[derive(Copy, Clone, Debug)]
pub struct NavContext<'a> {
    pub arena: &'a EntityArena,
    pub components: &'a EntityColumns,
    pub weapons: &'a WeaponColumns,
    pub path_grid: &'a PathGrid,
    pub shroud: &'a ShroudGrid,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct NavigationSyncReport {
    pub processed: u32,
    pub requests_enqueued: u32,
    pub requests_deferred: u32,
    pub direct_routes_set: u32,
    pub paths_cleared: u32,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct NavigationApplyReport {
    pub applied_found: u32,
    pub applied_unreachable: u32,
}

#[derive(Copy, Clone)]
pub struct AutoFireContext<'a> {
    pub arena: &'a EntityArena,
    pub brains: &'a BrainColumns,
    pub turrets: &'a TurretColumns,
    pub partition: &'a PartitionGrid,
    pub combat: &'a CombatContext<'a>,
    pub shroud: &'a ShroudGrid,
    pub max_target_bounding_radius: Fixed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoFireShotRecord {
    pub attacker: EntityId,
    pub target: EntityId,
    pub weapon: WeaponKind,
    pub outcome: FireShotOutcome,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AutoFireTickReport {
    pub processed: u32,
    pub shots: Vec<AutoFireShotRecord>,
    pub shots_deferred_capacity: u32,
}

/// Checks 2D edge-to-edge distance against `effective_max_range` only.
/// Intentionally ignores `min_range` so artillery inside `min_range` stops chasing.
fn is_within_weapon_max_range_2d(
    profile: &WeaponProfile,
    shooter_pos: FixedVec2,
    shooter_radius: Fixed,
    target_pos: FixedVec2,
    target_radius: Fixed,
) -> bool {
    let sr = u128::try_from(shooter_radius.max(Fixed::ZERO).to_raw()).unwrap_or(0);
    let tr = u128::try_from(target_radius.max(Fixed::ZERO).to_raw()).unwrap_or(0);
    let max_r = u128::try_from(profile.effective_max_range().to_raw().max(0)).unwrap_or(0);
    let max_total = max_r.saturating_add(sr).saturating_add(tr);
    let dx =
        (i128::from(target_pos.x.to_raw()) - i128::from(shooter_pos.x.to_raw())).unsigned_abs();
    let dy =
        (i128::from(target_pos.y.to_raw()) - i128::from(shooter_pos.y.to_raw())).unsigned_abs();
    let dist_sq = dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy));
    dist_sq <= max_total.saturating_mul(max_total)
}

fn desired_brain_destination<Fr, Fk>(
    ctx: &NavContext<'_>,
    id: EntityId,
    brain: &BrainState,
    self_pos: FixedVec2,
    self_owner: u32,
    entity_radius: &mut Fr,
    target_kind: &mut Fk,
) -> Option<FixedVec2>
where
    Fr: FnMut(EntityId) -> Fixed,
    Fk: FnMut(EntityId) -> UnitKindClass,
{
    if !brain.config().can_move {
        return None;
    }
    let mut chase_target = |tid: EntityId| -> Option<FixedVec2> {
        if tid == id || !ctx.arena.is_alive(tid) {
            return None;
        }
        if !ctx
            .components
            .owner(ctx.arena, tid)
            .is_some_and(|o| o != self_owner)
        {
            return None;
        }
        if !ctx
            .components
            .health(ctx.arena, tid)
            .is_some_and(|h| !h.is_effectively_dead())
        {
            return None;
        }
        let target_t = ctx.components.transform(ctx.arena, tid)?;
        if !ctx
            .shroud
            .is_position_visible_for_targeting(self_owner, target_t.position())
        {
            return None;
        }
        let profile = ctx
            .weapons
            .get(ctx.arena, id)
            .and_then(|ws| ws.slot(brain.config().weapon_slot))
            .map(|s| s.weapon().profile())?;
        if !profile.can_target_domain(target_t.altitude() > Fixed::ZERO, target_kind(tid)) {
            return None;
        }
        if is_within_weapon_max_range_2d(
            profile,
            self_pos,
            entity_radius(id),
            target_t.position(),
            entity_radius(tid),
        ) {
            None
        } else {
            Some(target_t.position())
        }
    };

    match brain.order() {
        BrainOrder::Idle => None,
        BrainOrder::MoveTo(dest) => {
            if is_within_radius_2d(self_pos, dest, BRAIN_ARRIVAL_RADIUS) {
                None
            } else {
                Some(dest)
            }
        }
        BrainOrder::AttackMove(dest) => {
            if let Some(tid) = brain.acquired_target() {
                chase_target(tid)
            } else if is_within_radius_2d(self_pos, dest, BRAIN_ARRIVAL_RADIUS) {
                None
            } else {
                Some(dest)
            }
        }
        BrainOrder::AttackTarget(tid) => chase_target(tid),
        BrainOrder::Guard(anchor) => {
            if let Some(tid) = brain.acquired_target() {
                chase_target(tid)
            } else if is_within_radius_2d(self_pos, anchor, BRAIN_ARRIVAL_RADIUS) {
                None
            } else {
                Some(anchor)
            }
        }
    }
}

fn preflight_nav(
    ctx: &NavContext<'_>,
    brains: &BrainColumns,
    motions: &MotionColumns,
    pathfinder: &Pathfinder,
) -> Result<(), ExecutionError> {
    let slots = ctx.arena.slot_count();
    if ctx.components.slot_count() != slots
        || brains.slot_count() > slots
        || motions.slot_count() > slots
        || ctx.weapons.slot_count() > slots
    {
        return Err(ExecutionError::Desynchronized);
    }
    for id in ctx.arena.iter_alive() {
        if ctx.components.transform(ctx.arena, id).is_none()
            || ctx.components.health(ctx.arena, id).is_none()
        {
            return Err(ExecutionError::Desynchronized);
        }
        let Some(owner) = ctx.components.owner(ctx.arena, id) else {
            return Err(ExecutionError::Desynchronized);
        };
        if !ctx.shroud.is_empty() && owner >= ctx.shroud.player_count() {
            return Err(ExecutionError::Desynchronized);
        }
    }
    if !pathfinder.is_grid_compatible(ctx.path_grid) {
        return Err(ExecutionError::Desynchronized);
    }
    Ok(())
}

fn clear_nav_if_any(
    arena: &EntityArena,
    id: EntityId,
    motions: &mut MotionColumns,
    pathfinder: &mut Pathfinder,
) -> Result<bool, ExecutionError> {
    let has_waypoints = motions
        .get(arena, id)
        .is_some_and(|m| !m.waypoints().is_empty());
    let has_nav = has_waypoints
        || pathfinder.pending_request(id).is_some()
        || pathfinder.result(id).is_some();
    if !has_nav {
        return Ok(false);
    }
    motions
        .clear_waypoints(arena, id)
        .map_err(|_| ExecutionError::Desynchronized)?;
    let _ = pathfinder.cancel(id);
    Ok(true)
}

fn stop_if_unengaged_move(
    arena: &EntityArena,
    id: EntityId,
    brains: &mut BrainColumns,
) -> Result<(), ExecutionError> {
    let should_stop = brains.get(arena, id).is_some_and(|brain| {
        matches!(brain.order(), BrainOrder::MoveTo(_))
            || (matches!(brain.order(), BrainOrder::AttackMove(_))
                && brain.acquired_target().is_none())
    });
    if should_stop {
        brains
            .stop(arena, id)
            .map_err(|_| ExecutionError::Desynchronized)?;
    }
    Ok(())
}

fn is_following_cached_chunk(
    current_waypoints: &[FixedVec2],
    tightened: &[PathCell],
    anchor_idx: Option<usize>,
) -> bool {
    if current_waypoints.is_empty()
        || current_waypoints.len() > MAX_MOTION_WAYPOINTS
        || tightened.len() <= MAX_MOTION_WAYPOINTS.saturating_add(1)
        || tightened.len() < 2
    {
        return false;
    }
    let last_chunk_end = tightened.len().saturating_sub(2);
    let (min_start, max_start, max_end) = match anchor_idx {
        Some(anchor) => (
            anchor.max(1),
            anchor.saturating_add(2).min(last_chunk_end),
            anchor
                .saturating_add(MAX_MOTION_WAYPOINTS)
                .min(last_chunk_end),
        ),
        None => (1, last_chunk_end, last_chunk_end),
    };
    let wp_len = current_waypoints.len();
    for slice_start in min_start..=max_start {
        let Some(slice_end) = slice_start.checked_add(wp_len - 1) else {
            break;
        };
        if slice_end > max_end {
            break;
        }
        if slice_end < MAX_MOTION_WAYPOINTS {
            continue;
        }
        let Some(slice) = tightened.get(slice_start..=slice_end) else {
            continue;
        };
        if slice
            .iter()
            .zip(current_waypoints.iter())
            .all(|(&c, &w)| path_cell_center(c) == w)
        {
            return true;
        }
    }
    false
}

/// Synchronizes attached unit brains' desired destinations into `motions` and `pathfinder`.
pub fn sync_brain_path_requests<Fr, Fk>(
    ctx: &NavContext<'_>,
    brains: &mut BrainColumns,
    motions: &mut MotionColumns,
    pathfinder: &mut Pathfinder,
    mut entity_radius: Fr,
    mut target_kind: Fk,
) -> Result<NavigationSyncReport, ExecutionError>
where
    Fr: FnMut(EntityId) -> Fixed,
    Fk: FnMut(EntityId) -> UnitKindClass,
{
    preflight_nav(ctx, brains, motions, pathfinder)?;
    let mut report = NavigationSyncReport::default();

    for id in ctx.arena.iter_alive() {
        let Some(brain) = brains.get(ctx.arena, id) else {
            continue;
        };
        let Some(health) = ctx.components.health(ctx.arena, id) else {
            return Err(ExecutionError::Desynchronized);
        };
        if health.is_effectively_dead() {
            continue;
        }
        let Some(motion) = motions.get(ctx.arena, id) else {
            continue;
        };
        report.processed = report.processed.saturating_add(1);

        let Some(self_transform) = ctx.components.transform(ctx.arena, id) else {
            return Err(ExecutionError::Desynchronized);
        };
        let Some(self_owner) = ctx.components.owner(ctx.arena, id) else {
            return Err(ExecutionError::Desynchronized);
        };
        let self_pos = self_transform.position();
        let surface = motion.locomotor().profile().surface;
        let wp_len = motion.waypoints().len();
        let last_wp = motion.waypoints().last().copied();

        let desired = desired_brain_destination(
            ctx,
            id,
            brain,
            self_pos,
            self_owner,
            &mut entity_radius,
            &mut target_kind,
        );
        let Some(dest) = desired else {
            if clear_nav_if_any(ctx.arena, id, motions, pathfinder)? {
                report.paths_cleared = report.paths_cleared.saturating_add(1);
            }
            continue;
        };

        if surface == LocomotorSurface::Air || ctx.path_grid.cell_count() == 0 {
            let _ = pathfinder.cancel(id);
            if !(wp_len == 1 && last_wp == Some(dest)) {
                motions
                    .set_waypoints(ctx.arena, id, vec![dest])
                    .map_err(|_| ExecutionError::Desynchronized)?;
                report.direct_routes_set = report.direct_routes_set.saturating_add(1);
            }
            continue;
        }

        let start_cell = path_cell_of(self_pos);
        let raw_goal_cell = path_cell_of(dest);
        if !ctx.path_grid.in_bounds(start_cell) {
            if clear_nav_if_any(ctx.arena, id, motions, pathfinder)? {
                report.paths_cleared = report.paths_cleared.saturating_add(1);
            }
            stop_if_unengaged_move(ctx.arena, id, brains)?;
            continue;
        }
        let Some(goal_cell) = adjust_destination(ctx.path_grid, raw_goal_cell) else {
            if clear_nav_if_any(ctx.arena, id, motions, pathfinder)? {
                report.paths_cleared = report.paths_cleared.saturating_add(1);
            }
            stop_if_unengaged_move(ctx.arena, id, brains)?;
            continue;
        };
        let final_world_pos = if goal_cell == raw_goal_cell {
            dest
        } else {
            path_cell_center(goal_cell)
        };

        if start_cell == goal_cell && ctx.path_grid.is_ground_passable(start_cell) {
            if is_within_radius_2d(self_pos, final_world_pos, BRAIN_ARRIVAL_RADIUS) {
                if clear_nav_if_any(ctx.arena, id, motions, pathfinder)? {
                    report.paths_cleared = report.paths_cleared.saturating_add(1);
                }
                stop_if_unengaged_move(ctx.arena, id, brains)?;
            } else {
                let _ = pathfinder.cancel(id);
                if !(wp_len == 1 && last_wp == Some(final_world_pos)) {
                    motions
                        .set_waypoints(ctx.arena, id, vec![final_world_pos])
                        .map_err(|_| ExecutionError::Desynchronized)?;
                    report.direct_routes_set = report.direct_routes_set.saturating_add(1);
                }
            }
            continue;
        }

        if !ctx.path_grid.zones_dirty()
            && ctx.path_grid.zone_of(start_cell) != ctx.path_grid.zone_of(goal_cell)
        {
            if clear_nav_if_any(ctx.arena, id, motions, pathfinder)? {
                report.paths_cleared = report.paths_cleared.saturating_add(1);
            }
            stop_if_unengaged_move(ctx.arena, id, brains)?;
            continue;
        }

        if last_wp.is_some_and(|last| path_cell_of(last) == goal_cell) {
            let _ = pathfinder.cancel(id);
            if last_wp != Some(final_world_pos) {
                let mut updated = motions
                    .get(ctx.arena, id)
                    .map(|m| m.waypoints().to_vec())
                    .ok_or(ExecutionError::Desynchronized)?;
                if let Some(last) = updated.last_mut() {
                    *last = final_world_pos;
                }
                motions
                    .set_waypoints(ctx.arena, id, updated)
                    .map_err(|_| ExecutionError::Desynchronized)?;
                report.direct_routes_set = report.direct_routes_set.saturating_add(1);
            }
            continue;
        }

        let has_matching = pathfinder.result(id).is_some_and(|r| r.goal == goal_cell)
            || pathfinder
                .pending_request(id)
                .is_some_and(|r| r.goal == goal_cell);
        if has_matching {
            continue;
        }

        let _ = pathfinder.cancel(id);
        match pathfinder.enqueue(
            ctx.path_grid,
            PathRequest {
                unit_id: id,
                start: start_cell,
                goal: goal_cell,
            },
        ) {
            Ok(()) => {
                report.requests_enqueued = report.requests_enqueued.saturating_add(1);
            }
            Err(PathfinderError::QueueFull | PathfinderError::CapacityExceeded) => {
                report.requests_deferred = report.requests_deferred.saturating_add(1);
            }
            Err(_) => return Err(ExecutionError::Desynchronized),
        }
    }

    Ok(report)
}

/// Applies completed pathfinder results belonging to live, attached, non-dead brained units.
pub fn apply_brain_path_results<Fr, Fk>(
    ctx: &NavContext<'_>,
    brains: &mut BrainColumns,
    motions: &mut MotionColumns,
    pathfinder: &mut Pathfinder,
    mut entity_radius: Fr,
    mut target_kind: Fk,
) -> Result<NavigationApplyReport, ExecutionError>
where
    Fr: FnMut(EntityId) -> Fixed,
    Fk: FnMut(EntityId) -> UnitKindClass,
{
    preflight_nav(ctx, brains, motions, pathfinder)?;
    let mut report = NavigationApplyReport::default();

    for id in ctx.arena.iter_alive() {
        let Some(brain) = brains.get(ctx.arena, id) else {
            continue;
        };
        let Some(health) = ctx.components.health(ctx.arena, id) else {
            return Err(ExecutionError::Desynchronized);
        };
        if health.is_effectively_dead() {
            continue;
        }
        let Some(motion) = motions.get(ctx.arena, id) else {
            continue;
        };
        let surface = motion.locomotor().profile().surface;
        if pathfinder.result(id).is_none() {
            continue;
        }
        if surface == LocomotorSurface::Air {
            let _ = pathfinder.take_result(id);
            continue;
        }
        let Some(result_ref) = pathfinder.result(id) else {
            continue;
        };
        let result_goal = result_ref.goal;
        let result_outcome = result_ref.outcome;

        let Some(self_transform) = ctx.components.transform(ctx.arena, id) else {
            return Err(ExecutionError::Desynchronized);
        };
        let Some(self_owner) = ctx.components.owner(ctx.arena, id) else {
            return Err(ExecutionError::Desynchronized);
        };
        let self_pos = self_transform.position();
        let desired = desired_brain_destination(
            ctx,
            id,
            brain,
            self_pos,
            self_owner,
            &mut entity_radius,
            &mut target_kind,
        );
        let expected_goal =
            desired.and_then(|d| adjust_destination(ctx.path_grid, path_cell_of(d)));

        if desired.is_none() || expected_goal != Some(result_goal) {
            let _ = pathfinder.take_result(id);
            if desired.is_none() {
                motions
                    .clear_waypoints(ctx.arena, id)
                    .map_err(|_| ExecutionError::Desynchronized)?;
            }
            continue;
        }

        match result_outcome {
            PathOutcome::Unreachable => {
                let _ = pathfinder.take_result(id);
                motions
                    .clear_waypoints(ctx.arena, id)
                    .map_err(|_| ExecutionError::Desynchronized)?;
                stop_if_unengaged_move(ctx.arena, id, brains)?;
                report.applied_unreachable = report.applied_unreachable.saturating_add(1);
            }
            PathOutcome::Found => {
                let Some(dest) = desired else {
                    continue;
                };
                let tightened = tighten_path(ctx.path_grid, &result_ref.path);
                if tightened.is_empty() {
                    let _ = pathfinder.take_result(id);
                    motions
                        .clear_waypoints(ctx.arena, id)
                        .map_err(|_| ExecutionError::Desynchronized)?;
                    report.applied_found = report.applied_found.saturating_add(1);
                    continue;
                }
                let start_cell = path_cell_of(self_pos);
                let anchor_idx = tightened.iter().rposition(|&c| c == start_cell);
                let current_waypoints = motions
                    .get(ctx.arena, id)
                    .map_or(&[][..], MotionState::waypoints);
                if is_following_cached_chunk(current_waypoints, &tightened, anchor_idx) {
                    continue;
                }
                if tightened.len() > MAX_MOTION_WAYPOINTS.saturating_add(1) && anchor_idx.is_none()
                {
                    let _ = pathfinder.take_result(id);
                    continue;
                }
                let remaining = match anchor_idx {
                    Some(idx) => tightened.get(idx.saturating_add(1)..).unwrap_or(&[]),
                    None => tightened
                        .get(1..)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(tightened.as_slice()),
                };
                if remaining.is_empty() {
                    let _ = pathfinder.take_result(id);
                    let final_pos = if path_cell_of(dest) == result_goal {
                        dest
                    } else {
                        path_cell_center(result_goal)
                    };
                    if is_within_radius_2d(self_pos, final_pos, BRAIN_ARRIVAL_RADIUS) {
                        motions
                            .clear_waypoints(ctx.arena, id)
                            .map_err(|_| ExecutionError::Desynchronized)?;
                        stop_if_unengaged_move(ctx.arena, id, brains)?;
                    } else {
                        motions
                            .set_waypoints(ctx.arena, id, vec![final_pos])
                            .map_err(|_| ExecutionError::Desynchronized)?;
                    }
                    report.applied_found = report.applied_found.saturating_add(1);
                    continue;
                }
                if remaining.len() > MAX_MOTION_WAYPOINTS {
                    let chunk_wps: Vec<FixedVec2> = remaining
                        .iter()
                        .take(MAX_MOTION_WAYPOINTS)
                        .copied()
                        .map(path_cell_center)
                        .collect();
                    motions
                        .set_waypoints(ctx.arena, id, chunk_wps)
                        .map_err(|_| ExecutionError::Desynchronized)?;
                    report.applied_found = report.applied_found.saturating_add(1);
                    continue;
                }
                let _ = pathfinder.take_result(id);
                let mut waypoints: Vec<FixedVec2> =
                    remaining.iter().copied().map(path_cell_center).collect();
                if path_cell_of(dest) == result_goal
                    && let Some(last) = waypoints.last_mut()
                {
                    *last = dest;
                }
                motions
                    .set_waypoints(ctx.arena, id, waypoints)
                    .map_err(|_| ExecutionError::Desynchronized)?;
                report.applied_found = report.applied_found.saturating_add(1);
            }
        }
    }

    Ok(report)
}

/// Executes Phase-8 automatic weapon firing for ready, in-range, aligned units.
pub fn advance_auto_fire<Fr, Fm, Fa>(
    ctx: &AutoFireContext<'_>,
    components: &mut EntityColumns,
    weapons: &mut WeaponColumns,
    projectiles: &mut ProjectileStore,
    mut entity_radius: Fr,
    mut target_meta: Fm,
    mut attacker_mods: Fa,
) -> Result<AutoFireTickReport, ExecutionError>
where
    Fr: FnMut(EntityId) -> Fixed,
    Fm: FnMut(EntityId) -> DamageTargetMeta,
    Fa: FnMut(EntityId) -> AttackerModifiers,
{
    let slots = ctx.arena.slot_count();
    if components.slot_count() != slots
        || ctx.partition.len() != ctx.arena.live_count()
        || ctx.brains.slot_count() > slots
        || ctx.turrets.slot_count() > slots
        || weapons.slot_count() > slots
    {
        return Err(ExecutionError::Desynchronized);
    }
    if ctx.max_target_bounding_radius < Fixed::ZERO {
        return Err(ExecutionError::InvalidParameter);
    }
    let alive_ids: Vec<EntityId> = ctx.arena.iter_alive().collect();
    for &id in &alive_ids {
        let Some(transform) = components.transform(ctx.arena, id) else {
            return Err(ExecutionError::Desynchronized);
        };
        let Some(owner) = components.owner(ctx.arena, id) else {
            return Err(ExecutionError::Desynchronized);
        };
        if components.health(ctx.arena, id).is_none() {
            return Err(ExecutionError::Desynchronized);
        }
        if ctx.partition.cell_of(id) != Some(partition_cell_of(transform.position())) {
            return Err(ExecutionError::Desynchronized);
        }
        if !ctx.shroud.is_empty() && owner >= ctx.shroud.player_count() {
            return Err(ExecutionError::Desynchronized);
        }
        let meta = target_meta(id);
        if meta.bounding_sphere_radius < Fixed::ZERO
            || meta.bounding_sphere_radius > ctx.max_target_bounding_radius
        {
            return Err(ExecutionError::InvalidParameter);
        }
        if ctx.brains.get(ctx.arena, id).is_some()
            && weapons.get(ctx.arena, id).is_some()
            && attacker_mods(id).veterancy_level > 3
        {
            return Err(ExecutionError::InvalidParameter);
        }
    }

    let mut report = AutoFireTickReport::default();
    for id in alive_ids {
        let Some(brain) = ctx.brains.get(ctx.arena, id) else {
            continue;
        };
        let Some(attacker_health) = components.health(ctx.arena, id) else {
            return Err(ExecutionError::Desynchronized);
        };
        if attacker_health.is_effectively_dead() {
            continue;
        }
        let Some(weapon_set) = weapons.get(ctx.arena, id) else {
            continue;
        };
        report.processed = report.processed.saturating_add(1);

        let Some(target_id) = brain.effective_target() else {
            continue;
        };
        let slot_idx = brain.config().weapon_slot;
        let Some(slot) = weapon_set.slot(slot_idx) else {
            continue;
        };
        if !slot.is_ready() {
            continue;
        }
        let weapon = slot.weapon();
        let profile = weapon.profile();

        if target_id == id || !ctx.arena.is_alive(target_id) {
            continue;
        }
        let Some(attacker_owner) = components.owner(ctx.arena, id) else {
            return Err(ExecutionError::Desynchronized);
        };
        let Some(target_owner) = components.owner(ctx.arena, target_id) else {
            return Err(ExecutionError::Desynchronized);
        };
        if target_owner == attacker_owner {
            continue;
        }
        let Some(target_health) = components.health(ctx.arena, target_id) else {
            return Err(ExecutionError::Desynchronized);
        };
        if target_health.is_effectively_dead() {
            continue;
        }
        let Some(attacker_t) = components.transform(ctx.arena, id).copied() else {
            return Err(ExecutionError::Desynchronized);
        };
        let Some(target_t) = components.transform(ctx.arena, target_id).copied() else {
            return Err(ExecutionError::Desynchronized);
        };
        let t_meta = target_meta(target_id);
        if !profile.can_target_domain(target_t.altitude() > Fixed::ZERO, t_meta.kind) {
            continue;
        }
        if !ctx
            .shroud
            .is_position_visible_for_targeting(attacker_owner, target_t.position())
        {
            continue;
        }
        if !profile.is_position_in_range(
            attacker_t.position(),
            entity_radius(id),
            target_t.position(),
            entity_radius(target_id),
        ) {
            continue;
        }
        if let Some(turret) = ctx.turrets.get(ctx.arena, id)
            && (!turret.is_aligned() || turret.target() != Some(TurretTarget::Entity(target_id)))
        {
            continue;
        }

        let params = FireShotParams {
            weapon,
            source: Some(id),
            primary_target: Some(target_id),
            launch: SimPoint3::new(attacker_t.position(), attacker_t.altitude()),
            target: SimPoint3::new(target_t.position(), target_t.altitude()),
            attacker_mods: attacker_mods(id),
            max_target_bounding_radius: ctx.max_target_bounding_radius,
        };
        match fire_weapon_shot(
            &params,
            ctx.arena,
            components,
            ctx.partition,
            projectiles,
            ctx.combat,
            &mut target_meta,
        ) {
            Ok(outcome) => {
                match weapons.try_fire(ctx.arena, id, slot_idx) {
                    Ok(true) => {}
                    _ => return Err(ExecutionError::Desynchronized),
                }
                report.shots.push(AutoFireShotRecord {
                    attacker: id,
                    target: target_id,
                    weapon,
                    outcome,
                });
            }
            Err(ProjectileError::CapacityExceeded | ProjectileError::IdExhausted) => {
                report.shots_deferred_capacity = report.shots_deferred_capacity.saturating_add(1);
            }
            Err(ProjectileError::InvalidParameter) => {
                return Err(ExecutionError::InvalidParameter);
            }
            Err(
                ProjectileError::Desynchronized
                | ProjectileError::NotAProjectileWeapon
                | ProjectileError::InvalidSnapshot,
            ) => {
                return Err(ExecutionError::Desynchronized);
            }
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use lc_math::{Angle, CanonicalWriter};

    use super::*;
    use crate::brain::BrainConfig;
    use crate::combat::{
        ArmorId, DamageInput, DamageType, DamageableState, default_armor_table,
        default_damage_rules,
    };
    use crate::components::EntityTransform;
    use crate::locomotor::LocomotorKind;
    use crate::path_grid::PathTerrain;
    use crate::pathfinder::{
        MAX_EXPANSIONS_PER_TICK, MAX_PATH_QUEUE_LEN, PATHFINDER_SNAPSHOT_FORMAT_VERSION,
        PathResult, PathfinderSnapshot,
    };
    use crate::projectile::{MAX_ACTIVE_PROJECTILES, ProjectileSpawnParams};
    use crate::shroud::{SHROUD_GRID_SNAPSHOT_FORMAT_VERSION, ShroudGridSnapshot};
    use crate::turret::{TurretConfig, TurretMode, TurretState};
    use crate::weapon::{WeaponSetState, WeaponSlotIndex};

    fn vec2(x: i32, y: i32) -> FixedVec2 {
        FixedVec2::new(Fixed::from_raw(x), Fixed::from_raw(y))
    }

    fn cell(x: i32, y: i32) -> PathCell {
        PathCell { x, y }
    }

    fn shroud_grid_from_statuses(
        width: u32,
        height: u32,
        players: u32,
        statuses: Vec<u8>,
    ) -> Result<ShroudGrid, String> {
        let cells = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .ok_or_else(|| "invalid grid dimensions".to_string())?;
        let player_count =
            usize::try_from(players).map_err(|_| "invalid player count".to_string())?;
        let total = cells
            .checked_mul(player_count)
            .ok_or_else(|| "grid too large".to_string())?;
        assert_eq!(statuses.len(), total);
        let mut ally_vision_masks = Vec::with_capacity(player_count);
        for player in 0..players {
            ally_vision_masks.push(1_u64 << player);
        }
        let snap = ShroudGridSnapshot {
            format_version: SHROUD_GRID_SNAPSHOT_FORMAT_VERSION,
            width,
            height,
            player_count: players,
            unlook_persist_ticks: 0,
            next_reveal_id: 1,
            ally_vision_masks,
            statuses,
            active_shroud_levels: vec![0; total],
            temp_reveals: Vec::new(),
            pending_unlooks: Vec::new(),
            last_tick_dirty: vec![None; player_count],
        };
        ShroudGrid::from_snapshot(&snap).map_err(|e| e.to_string())
    }

    fn plane_index(width: u32, height: u32, player: u32, x: u32, y: u32) -> usize {
        usize::try_from(player * height * width + y * width + x).unwrap_or(0)
    }

    fn all_clear(width: u32, height: u32) -> Result<PathGrid, String> {
        let cells = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .ok_or_else(|| "grid size overflow".to_string())?;
        PathGrid::new(width, height, vec![PathTerrain::Clear; cells]).map_err(|e| e.to_string())
    }

    fn spawn_unit(
        arena: &mut EntityArena,
        components: &mut EntityColumns,
        partition: &mut PartitionGrid,
        pos: FixedVec2,
        altitude: i32,
        owner: u32,
    ) -> Result<EntityId, String> {
        let hp = DamageableState::new(
            Fixed::from_int(100),
            Fixed::from_int(100),
            ArmorId::ArmorDefault,
        )
        .map_err(|e| e.to_string())?;
        let id = components
            .spawn(
                arena,
                EntityTransform::new(pos, Fixed::from_raw(altitude), Angle::ZERO),
                owner,
                0,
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
        let lethal = DamageInput {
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
                &lethal,
                &default_armor_table(),
                &default_damage_rules(),
                0,
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn motion_bytes(motions: &MotionColumns, arena: &EntityArena) -> Vec<u8> {
        let mut w = CanonicalWriter::new();
        motions.write_canonical(arena, &mut w);
        w.as_slice().to_vec()
    }

    fn pathfinder_bytes(pf: &Pathfinder) -> Vec<u8> {
        let mut w = CanonicalWriter::new();
        pf.write_canonical(&mut w);
        w.as_slice().to_vec()
    }

    fn components_bytes(components: &EntityColumns) -> Vec<u8> {
        let mut w = CanonicalWriter::new();
        components.write_canonical(&mut w);
        w.as_slice().to_vec()
    }

    fn weapons_bytes(weapons: &WeaponColumns, arena: &EntityArena) -> Vec<u8> {
        let mut w = CanonicalWriter::new();
        weapons.write_canonical(arena, &mut w);
        w.as_slice().to_vec()
    }

    fn projectiles_bytes(projectiles: &ProjectileStore) -> Vec<u8> {
        let mut w = CanonicalWriter::new();
        projectiles.write_canonical(&mut w);
        w.as_slice().to_vec()
    }

    #[test]
    fn sync_brain_path_requests_preflight_and_brainless_isolation() -> Result<(), String> {
        let empty_shroud = ShroudGrid::empty();
        assert_eq!(
            ExecutionError::Desynchronized.to_string(),
            "execution columns are out of sync with world state"
        );
        assert_eq!(
            ExecutionError::InvalidParameter.to_string(),
            "invalid execution parameter"
        );
        let _: &dyn std::error::Error = &ExecutionError::Desynchronized;

        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let mut partition = PartitionGrid::new();
        let brained = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            path_cell_center(cell(0, 0)),
            0,
            0,
        )?;
        let brainless = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            path_cell_center(cell(1, 0)),
            0,
            0,
        )?;
        let brainless_done = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            path_cell_center(cell(3, 0)),
            0,
            0,
        )?;
        let dead_owner = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            path_cell_center(cell(2, 0)),
            0,
            0,
        )?;
        kill_unit(&arena, &mut components, dead_owner)?;

        let mut brains = BrainColumns::new();
        let mut b_live = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
        b_live
            .set_order(BrainOrder::MoveTo(path_cell_center(cell(5, 0))))
            .map_err(|e| e.to_string())?;
        brains
            .attach(&arena, brained, b_live)
            .map_err(|e| e.to_string())?;
        let mut b_dead = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
        b_dead
            .set_order(BrainOrder::MoveTo(path_cell_center(cell(5, 1))))
            .map_err(|e| e.to_string())?;
        brains
            .attach(&arena, dead_owner, b_dead)
            .map_err(|e| e.to_string())?;

        let dead_wp = path_cell_center(cell(7, 0));
        let mut motions = MotionColumns::new();
        motions
            .attach(
                &arena,
                brained,
                MotionState::new(LocomotorKind::Tank, Vec::new()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        motions
            .attach(
                &arena,
                dead_owner,
                MotionState::new(LocomotorKind::Tank, vec![dead_wp]).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        let weapons = WeaponColumns::new();
        let mut grid = all_clear(8, 4)?;
        let mut pathfinder = Pathfinder::new();
        // Completed result for a brainless entity must never be touched.
        pathfinder
            .enqueue(
                &grid,
                PathRequest {
                    unit_id: brainless_done,
                    start: cell(3, 0),
                    goal: cell(4, 0),
                },
            )
            .map_err(|e| e.to_string())?;
        let _ = pathfinder
            .process_tick(&mut grid, MAX_EXPANSIONS_PER_TICK)
            .map_err(|e| e.to_string())?;
        assert!(pathfinder.result(brainless_done).is_some());
        // Pending requests for brainless and dead_owner must both remain untouched.
        pathfinder
            .enqueue(
                &grid,
                PathRequest {
                    unit_id: brainless,
                    start: cell(1, 0),
                    goal: cell(6, 0),
                },
            )
            .map_err(|e| e.to_string())?;
        pathfinder
            .enqueue(
                &grid,
                PathRequest {
                    unit_id: dead_owner,
                    start: cell(2, 0),
                    goal: cell(6, 1),
                },
            )
            .map_err(|e| e.to_string())?;

        // Preflight rejection on incompatible grid must be mutation-free.
        let wrong_grid = all_clear(2, 2)?;
        let m_snap_before = motions.to_snapshot(&arena);
        let m_bytes_before = motion_bytes(&motions, &arena);
        let pf_snap_before = pathfinder.to_snapshot();
        let pf_bytes_before = pathfinder_bytes(&pathfinder);
        let bad_ctx = NavContext {
            arena: &arena,
            components: &components,
            weapons: &weapons,
            path_grid: &wrong_grid,
            shroud: &empty_shroud,
        };
        assert_eq!(
            sync_brain_path_requests(
                &bad_ctx,
                &mut brains,
                &mut motions,
                &mut pathfinder,
                |_| Fixed::ZERO,
                |_| UnitKindClass::Other,
            ),
            Err(ExecutionError::Desynchronized)
        );
        assert_eq!(motions.to_snapshot(&arena), m_snap_before);
        assert_eq!(motion_bytes(&motions, &arena), m_bytes_before);
        assert_eq!(pathfinder.to_snapshot(), pf_snap_before);
        assert_eq!(pathfinder_bytes(&pathfinder), pf_bytes_before);

        // Preflight rejection on slot count mismatch must also be mutation-free.
        let mut bad_arena = arena.clone();
        let _ = bad_arena.alloc().map_err(|e| e.to_string())?;
        let bad_slot_ctx = NavContext {
            arena: &bad_arena,
            components: &components,
            weapons: &weapons,
            path_grid: &grid,
            shroud: &empty_shroud,
        };
        assert_eq!(
            sync_brain_path_requests(
                &bad_slot_ctx,
                &mut brains,
                &mut motions,
                &mut pathfinder,
                |_| Fixed::ZERO,
                |_| UnitKindClass::Other,
            ),
            Err(ExecutionError::Desynchronized)
        );
        assert_eq!(motions.to_snapshot(&arena), m_snap_before);
        assert_eq!(motion_bytes(&motions, &arena), m_bytes_before);
        assert_eq!(pathfinder.to_snapshot(), pf_snap_before);
        assert_eq!(pathfinder_bytes(&pathfinder), pf_bytes_before);

        // Valid call processes only brained live entity; dead owner frozen; brainless entries kept.
        let ctx = NavContext {
            arena: &arena,
            components: &components,
            weapons: &weapons,
            path_grid: &grid,
            shroud: &empty_shroud,
        };
        let report = sync_brain_path_requests(
            &ctx,
            &mut brains,
            &mut motions,
            &mut pathfinder,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            report,
            NavigationSyncReport {
                processed: 1,
                requests_enqueued: 1,
                requests_deferred: 0,
                direct_routes_set: 0,
                paths_cleared: 0,
            }
        );
        assert_eq!(
            pathfinder.pending_request(brainless).map(|r| r.goal),
            Some(cell(6, 0))
        );
        assert_eq!(
            pathfinder
                .result(brainless_done)
                .map(|r| (r.outcome, r.goal)),
            Some((PathOutcome::Found, cell(4, 0)))
        );
        assert_eq!(
            pathfinder.pending_request(brained).map(|r| r.goal),
            Some(cell(5, 0))
        );
        assert_eq!(
            pathfinder.pending_request(dead_owner).map(|r| r.goal),
            Some(cell(6, 1))
        );
        assert_eq!(
            motions.get(&arena, dead_owner).map(MotionState::waypoints),
            Some([dead_wp].as_slice())
        );
        Ok(())
    }

    #[test]
    fn sync_brain_path_requests_air_empty_grid_same_cell_and_chase_max_range() -> Result<(), String>
    {
        let empty_shroud = ShroudGrid::empty();
        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let mut partition = PartitionGrid::new();
        let air_pos = path_cell_center(cell(0, 0));
        let air_unit = spawn_unit(&mut arena, &mut components, &mut partition, air_pos, 0, 0)?;
        let g_pos = path_cell_center(cell(1, 0));
        let ground_unit = spawn_unit(&mut arena, &mut components, &mut partition, g_pos, 0, 0)?;
        // Enemy sits at distance 20 (inside artillery effective_min_range 82.5 and max 377.5).
        let enemy_pos = vec2(g_pos.x.to_raw() + 1_310_720, g_pos.y.to_raw());
        let enemy = spawn_unit(&mut arena, &mut components, &mut partition, enemy_pos, 0, 1)?;
        let arty_unit = spawn_unit(&mut arena, &mut components, &mut partition, g_pos, 0, 0)?;

        let mut terrain = vec![PathTerrain::Clear; 32];
        terrain[4] = PathTerrain::Water; // cell (4, 0) blocked; spiral picks (5, 0)
        let mut grid = PathGrid::new(8, 4, terrain).map_err(|e| e.to_string())?;
        let adjusted_center = vec2(3_604_480, 327_680); // cell (5, 0) center

        let mut brains = BrainColumns::new();
        let air_dest = path_cell_center(cell(6, 2));
        let mut b_air = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
        b_air
            .set_order(BrainOrder::MoveTo(air_dest))
            .map_err(|e| e.to_string())?;
        brains
            .attach(&arena, air_unit, b_air)
            .map_err(|e| e.to_string())?;

        // Ground unit moving to blocked cell (4, 0) adjusts destination to (5, 0).
        let mut b_ground = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
        b_ground
            .set_order(BrainOrder::MoveTo(path_cell_center(cell(4, 0))))
            .map_err(|e| e.to_string())?;
        brains
            .attach(&arena, ground_unit, b_ground)
            .map_err(|e| e.to_string())?;

        let mut b_arty = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
        b_arty
            .set_order(BrainOrder::AttackTarget(enemy))
            .map_err(|e| e.to_string())?;
        brains
            .attach(&arena, arty_unit, b_arty)
            .map_err(|e| e.to_string())?;

        let mut motions = MotionColumns::new();
        motions
            .attach(
                &arena,
                air_unit,
                MotionState::new(LocomotorKind::Heli, Vec::new()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        motions
            .attach(
                &arena,
                ground_unit,
                MotionState::new(LocomotorKind::Tank, Vec::new()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        // Give arty a stale waypoint to confirm chase-inside-min-range clears it.
        motions
            .attach(
                &arena,
                arty_unit,
                MotionState::new(LocomotorKind::Tank, vec![path_cell_center(cell(7, 0))])
                    .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        let mut weapons = WeaponColumns::new();
        weapons
            .attach(
                &arena,
                arty_unit,
                WeaponSetState::primary(WeaponKind::WepSyndicateArtillery),
            )
            .map_err(|e| e.to_string())?;

        let mut pathfinder = Pathfinder::new();
        let ctx = NavContext {
            arena: &arena,
            components: &components,
            weapons: &weapons,
            path_grid: &grid,
            shroud: &empty_shroud,
        };
        let r1 = sync_brain_path_requests(
            &ctx,
            &mut brains,
            &mut motions,
            &mut pathfinder,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            r1,
            NavigationSyncReport {
                processed: 3,
                requests_enqueued: 1,
                requests_deferred: 0,
                direct_routes_set: 1,
                paths_cleared: 1,
            }
        );
        assert_eq!(
            motions.get(&arena, air_unit).map(MotionState::waypoints),
            Some([air_dest].as_slice())
        );
        assert_eq!(
            motions.get(&arena, arty_unit).map(MotionState::waypoints),
            Some([].as_slice())
        );
        let adjusted_goal = pathfinder
            .pending_request(ground_unit)
            .map(|r| r.goal)
            .ok_or_else(|| "missing ground request".to_string())?;
        assert_eq!(adjusted_goal, cell(5, 0));
        assert_eq!(path_cell_center(adjusted_goal), adjusted_center);
        assert!(grid.is_ground_passable(adjusted_goal));

        // Second sync deduplicates matching pending request and direct air route.
        let r2 = sync_brain_path_requests(
            &ctx,
            &mut brains,
            &mut motions,
            &mut pathfinder,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            r2,
            NavigationSyncReport {
                processed: 3,
                requests_enqueued: 0,
                requests_deferred: 0,
                direct_routes_set: 0,
                paths_cleared: 0,
            }
        );

        // Process pathfinder so result exists; sync deduplicates matching completed result too.
        let _ = pathfinder
            .process_tick(&mut grid, MAX_EXPANSIONS_PER_TICK)
            .map_err(|e| e.to_string())?;
        let ctx_after = NavContext {
            arena: &arena,
            components: &components,
            weapons: &weapons,
            path_grid: &grid,
            shroud: &empty_shroud,
        };
        let r3 = sync_brain_path_requests(
            &ctx_after,
            &mut brains,
            &mut motions,
            &mut pathfinder,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            r3,
            NavigationSyncReport {
                processed: 3,
                requests_enqueued: 0,
                requests_deferred: 0,
                direct_routes_set: 0,
                paths_cleared: 0,
            }
        );
        assert_eq!(
            pathfinder.result(ground_unit).map(|r| r.goal),
            Some(cell(5, 0))
        );

        // Applying the adjusted fallback result ends at exact path_cell_center(cell(5, 0)).
        let app = apply_brain_path_results(
            &ctx_after,
            &mut brains,
            &mut motions,
            &mut pathfinder,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            app,
            NavigationApplyReport {
                applied_found: 1,
                applied_unreachable: 0,
            }
        );
        assert_eq!(
            motions
                .get(&arena, ground_unit)
                .and_then(|m| m.waypoints().last().copied()),
            Some(adjusted_center)
        );

        // Already-routed waypoint dedup: no re-enqueue, direct_routes_set == 0.
        let r_dedup = sync_brain_path_requests(
            &ctx_after,
            &mut brains,
            &mut motions,
            &mut pathfinder,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            r_dedup,
            NavigationSyncReport {
                processed: 3,
                requests_enqueued: 0,
                requests_deferred: 0,
                direct_routes_set: 0,
                paths_cleared: 0,
            }
        );

        // Moving destination within the same goal_cell updates only the last waypoint in place.
        let shifted_dest = vec2(
            adjusted_center.x.to_raw() + 65_536,
            adjusted_center.y.to_raw(),
        );
        assert_eq!(path_cell_of(shifted_dest), cell(5, 0));
        brains
            .set_order(&arena, ground_unit, BrainOrder::MoveTo(shifted_dest))
            .map_err(|e| e.to_string())?;
        let r_shift = sync_brain_path_requests(
            &ctx_after,
            &mut brains,
            &mut motions,
            &mut pathfinder,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            r_shift,
            NavigationSyncReport {
                processed: 3,
                requests_enqueued: 0,
                requests_deferred: 0,
                direct_routes_set: 1,
                paths_cleared: 0,
            }
        );
        assert_eq!(
            motions
                .get(&arena, ground_unit)
                .and_then(|m| m.waypoints().last().copied()),
            Some(shifted_dest)
        );
        assert_eq!(pathfinder.pending_request(ground_unit), None);

        // Restore a stale completed result, then switch to same-passable-cell fast path:
        // confirms direct route is set AND stale completed result is cleared.
        pathfinder
            .enqueue(
                &grid,
                PathRequest {
                    unit_id: ground_unit,
                    start: cell(1, 0),
                    goal: cell(5, 0),
                },
            )
            .map_err(|e| e.to_string())?;
        let _ = pathfinder
            .process_tick(&mut grid, MAX_EXPANSIONS_PER_TICK)
            .map_err(|e| e.to_string())?;
        assert!(pathfinder.result(ground_unit).is_some());
        let same_cell_dest = vec2(g_pos.x.to_raw() + 196_608, g_pos.y.to_raw());
        brains
            .set_order(&arena, ground_unit, BrainOrder::MoveTo(same_cell_dest))
            .map_err(|e| e.to_string())?;
        let ctx_r4 = NavContext {
            arena: &arena,
            components: &components,
            weapons: &weapons,
            path_grid: &grid,
            shroud: &empty_shroud,
        };
        let r4 = sync_brain_path_requests(
            &ctx_r4,
            &mut brains,
            &mut motions,
            &mut pathfinder,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            r4,
            NavigationSyncReport {
                processed: 3,
                requests_enqueued: 0,
                requests_deferred: 0,
                direct_routes_set: 1,
                paths_cleared: 0,
            }
        );
        assert!(pathfinder.result(ground_unit).is_none());
        assert_eq!(
            motions.get(&arena, ground_unit).map(MotionState::waypoints),
            Some([same_cell_dest].as_slice())
        );

        // Same-passable-cell arrival at blocked cell's adjusted center clears waypoints & stops MoveTo -> Idle.
        components
            .set_transform(
                &arena,
                ground_unit,
                EntityTransform::new(adjusted_center, Fixed::ZERO, Angle::ZERO),
            )
            .map_err(|e| e.to_string())?;
        brains
            .set_order(
                &arena,
                ground_unit,
                BrainOrder::MoveTo(path_cell_center(cell(4, 0))),
            )
            .map_err(|e| e.to_string())?;
        let ctx_arrive = NavContext {
            arena: &arena,
            components: &components,
            weapons: &weapons,
            path_grid: &grid,
            shroud: &empty_shroud,
        };
        let r_arrive = sync_brain_path_requests(
            &ctx_arrive,
            &mut brains,
            &mut motions,
            &mut pathfinder,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            r_arrive,
            NavigationSyncReport {
                processed: 3,
                requests_enqueued: 0,
                requests_deferred: 0,
                direct_routes_set: 0,
                paths_cleared: 1,
            }
        );
        assert_eq!(
            motions.get(&arena, ground_unit).map(MotionState::waypoints),
            Some([].as_slice())
        );
        assert_eq!(
            brains.get(&arena, ground_unit).map(BrainState::order),
            Some(BrainOrder::Idle)
        );

        // Empty grid routes ground unit directly without enqueueing.
        let empty_grid = PathGrid::empty();
        let mut empty_pf = Pathfinder::new();
        let far_dest = path_cell_center(cell(7, 3));
        brains
            .set_order(&arena, ground_unit, BrainOrder::MoveTo(far_dest))
            .map_err(|e| e.to_string())?;
        let empty_ctx = NavContext {
            arena: &arena,
            components: &components,
            weapons: &weapons,
            path_grid: &empty_grid,
            shroud: &empty_shroud,
        };
        let r5 = sync_brain_path_requests(
            &empty_ctx,
            &mut brains,
            &mut motions,
            &mut empty_pf,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(r5.direct_routes_set, 1);
        assert_eq!(r5.requests_enqueued, 0);
        assert_eq!(
            motions.get(&arena, ground_unit).map(MotionState::waypoints),
            Some([far_dest].as_slice())
        );

        // Already-routed unit whose goal becomes sealed off with clean zones must clear and stop (B1-R3-3).
        let mut sealed_grid = all_clear(8, 4)?;
        sealed_grid
            .stamp_blocker_rect(cell(4, 0), cell(4, 3))
            .map_err(|e| e.to_string())?;
        sealed_grid.rebuild_zones();
        assert!(!sealed_grid.zones_dirty());
        let sealed_dest = path_cell_center(cell(6, 0));
        components
            .set_transform(
                &arena,
                ground_unit,
                EntityTransform::new(path_cell_center(cell(1, 0)), Fixed::ZERO, Angle::ZERO),
            )
            .map_err(|e| e.to_string())?;
        brains
            .set_order(&arena, ground_unit, BrainOrder::MoveTo(sealed_dest))
            .map_err(|e| e.to_string())?;
        motions
            .set_waypoints(
                &arena,
                ground_unit,
                vec![path_cell_center(cell(3, 0)), sealed_dest],
            )
            .map_err(|e| e.to_string())?;
        let mut sealed_pf = Pathfinder::new();
        let sealed_ctx = NavContext {
            arena: &arena,
            components: &components,
            weapons: &weapons,
            path_grid: &sealed_grid,
            shroud: &empty_shroud,
        };
        let r_sealed = sync_brain_path_requests(
            &sealed_ctx,
            &mut brains,
            &mut motions,
            &mut sealed_pf,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(r_sealed.paths_cleared, 1);
        assert_eq!(r_sealed.requests_enqueued, 0);
        assert_eq!(
            motions.get(&arena, ground_unit).map(MotionState::waypoints),
            Some([].as_slice())
        );
        assert_eq!(
            brains.get(&arena, ground_unit).map(BrainState::order),
            Some(BrainOrder::Idle)
        );
        Ok(())
    }

    #[test]
    fn sync_brain_path_requests_queue_full_defers_cleanly() -> Result<(), String> {
        let empty_shroud = ShroudGrid::empty();
        let grid = all_clear(8, 4)?;
        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let mut partition = PartitionGrid::new();
        let mut pathfinder = Pathfinder::new();
        for idx in 0..MAX_PATH_QUEUE_LEN {
            let slot = u32::try_from(idx).map_err(|_| "slot overflow".to_string())?;
            pathfinder
                .enqueue(
                    &grid,
                    PathRequest {
                        unit_id: EntityId::new(slot + 10, 1),
                        start: cell(0, 0),
                        goal: cell(7, 0),
                    },
                )
                .map_err(|e| e.to_string())?;
        }
        assert_eq!(pathfinder.pending_len(), MAX_PATH_QUEUE_LEN);

        let unit = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            path_cell_center(cell(0, 0)),
            0,
            0,
        )?;
        let mut brains = BrainColumns::new();
        let mut b = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
        b.set_order(BrainOrder::MoveTo(path_cell_center(cell(5, 2))))
            .map_err(|e| e.to_string())?;
        brains.attach(&arena, unit, b).map_err(|e| e.to_string())?;
        let mut motions = MotionColumns::new();
        motions
            .attach(
                &arena,
                unit,
                MotionState::new(LocomotorKind::Tank, Vec::new()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        let weapons = WeaponColumns::new();
        let ctx = NavContext {
            arena: &arena,
            components: &components,
            weapons: &weapons,
            path_grid: &grid,
            shroud: &empty_shroud,
        };
        let report = sync_brain_path_requests(
            &ctx,
            &mut brains,
            &mut motions,
            &mut pathfinder,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            report,
            NavigationSyncReport {
                processed: 1,
                requests_enqueued: 0,
                requests_deferred: 1,
                direct_routes_set: 0,
                paths_cleared: 0,
            }
        );
        assert_eq!(pathfinder.pending_len(), MAX_PATH_QUEUE_LEN);
        Ok(())
    }

    #[test]
    fn apply_brain_path_results_exact_dest_cap_and_unreachable_stop() -> Result<(), String> {
        let empty_shroud = ShroudGrid::empty();
        // Part A: Short Found path replaces final cell center with exact dest;
        // Unreachable stops MoveTo and targetless AttackMove, preserves Guard,
        // AttackTarget, and target-engaged AttackMove, leaves brainless result intact,
        // and subsequent clean-zone sync does not re-enqueue disconnected orders.
        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let mut partition = PartitionGrid::new();
        let u_found = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            path_cell_center(cell(0, 0)),
            0,
            0,
        )?;
        let u_move = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            path_cell_center(cell(0, 1)),
            0,
            0,
        )?;
        let u_amove = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            path_cell_center(cell(0, 2)),
            0,
            0,
        )?;
        let u_guard = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            path_cell_center(cell(0, 3)),
            0,
            0,
        )?;
        let u_attack = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            path_cell_center(cell(0, 1)),
            0,
            0,
        )?;
        let u_amove_engaged = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            path_cell_center(cell(0, 2)),
            0,
            0,
        )?;
        let u_brainless = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            path_cell_center(cell(1, 0)),
            0,
            0,
        )?;
        // Isolated enemy at (19, 3) is > 147.5 effective max range of WepCoalitionRifle.
        let enemy_iso = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            path_cell_center(cell(19, 3)),
            0,
            1,
        )?;

        let mut wall_terrain = vec![PathTerrain::Clear; 80]; // 20x4
        wall_terrain[2 * 20 + 18] = PathTerrain::Water; // (18, 2)
        wall_terrain[2 * 20 + 19] = PathTerrain::Water; // (19, 2)
        wall_terrain[3 * 20 + 18] = PathTerrain::Water; // (18, 3)
        let mut grid = PathGrid::new(20, 4, wall_terrain).map_err(|e| e.to_string())?;
        assert!(!grid.zones_dirty());

        let exact_dest = vec2(
            path_cell_center(cell(3, 0)).x.to_raw() + 131_072,
            path_cell_center(cell(3, 0)).y.to_raw() + 65_536,
        );
        let iso_dest = path_cell_center(cell(19, 3));
        let mut brains = BrainColumns::new();
        for (id, order) in [
            (u_found, BrainOrder::MoveTo(exact_dest)),
            (u_move, BrainOrder::MoveTo(iso_dest)),
            (u_amove, BrainOrder::AttackMove(iso_dest)),
            (u_guard, BrainOrder::Guard(iso_dest)),
            (u_attack, BrainOrder::AttackTarget(enemy_iso)),
        ] {
            let mut b = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
            b.set_order(order).map_err(|e| e.to_string())?;
            brains.attach(&arena, id, b).map_err(|e| e.to_string())?;
        }
        let b_engaged = BrainState::from_parts(
            BrainConfig::default(),
            BrainOrder::AttackMove(path_cell_center(cell(0, 2))),
            Some(enemy_iso),
        )
        .map_err(|e| e.to_string())?;
        brains
            .attach(&arena, u_amove_engaged, b_engaged)
            .map_err(|e| e.to_string())?;

        let mut weapons = WeaponColumns::new();
        for id in [u_attack, u_amove_engaged] {
            weapons
                .attach(
                    &arena,
                    id,
                    WeaponSetState::primary(WeaponKind::WepCoalitionRifle),
                )
                .map_err(|e| e.to_string())?;
        }

        let mut motions = MotionColumns::new();
        for id in [u_found, u_move, u_amove, u_guard, u_attack, u_amove_engaged] {
            motions
                .attach(
                    &arena,
                    id,
                    MotionState::new(LocomotorKind::Tank, vec![path_cell_center(cell(2, 0))])
                        .map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
        }
        let mut pf = Pathfinder::new();
        for (id, s, g) in [
            (u_found, cell(0, 0), cell(3, 0)),
            (u_move, cell(0, 1), cell(19, 3)),
            (u_amove, cell(0, 2), cell(19, 3)),
            (u_guard, cell(0, 3), cell(19, 3)),
            (u_attack, cell(0, 1), cell(19, 3)),
            (u_amove_engaged, cell(0, 2), cell(19, 3)),
            (u_brainless, cell(1, 0), cell(2, 0)),
        ] {
            pf.enqueue(
                &grid,
                PathRequest {
                    unit_id: id,
                    start: s,
                    goal: g,
                },
            )
            .map_err(|e| e.to_string())?;
        }
        let _ = pf
            .process_tick(&mut grid, MAX_EXPANSIONS_PER_TICK)
            .map_err(|e| e.to_string())?;

        let ctx = NavContext {
            arena: &arena,
            components: &components,
            weapons: &weapons,
            path_grid: &grid,
            shroud: &empty_shroud,
        };
        let report = apply_brain_path_results(
            &ctx,
            &mut brains,
            &mut motions,
            &mut pf,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            report,
            NavigationApplyReport {
                applied_found: 1,
                applied_unreachable: 5,
            }
        );
        assert_eq!(
            motions.get(&arena, u_found).map(MotionState::waypoints),
            Some([exact_dest].as_slice())
        );
        assert_eq!(
            brains.get(&arena, u_move).map(BrainState::order),
            Some(BrainOrder::Idle)
        );
        assert_eq!(
            motions.get(&arena, u_move).map(MotionState::waypoints),
            Some([].as_slice())
        );
        assert_eq!(
            brains.get(&arena, u_amove).map(BrainState::order),
            Some(BrainOrder::Idle)
        );
        assert_eq!(
            brains.get(&arena, u_guard).map(BrainState::order),
            Some(BrainOrder::Guard(iso_dest))
        );
        assert_eq!(
            motions.get(&arena, u_guard).map(MotionState::waypoints),
            Some([].as_slice())
        );
        assert_eq!(
            brains.get(&arena, u_attack).map(BrainState::order),
            Some(BrainOrder::AttackTarget(enemy_iso))
        );
        assert_eq!(
            motions.get(&arena, u_attack).map(MotionState::waypoints),
            Some([].as_slice())
        );
        assert_eq!(
            brains
                .get(&arena, u_amove_engaged)
                .map(|b| (b.order(), b.acquired_target())),
            Some((
                BrainOrder::AttackMove(path_cell_center(cell(0, 2))),
                Some(enemy_iso)
            ))
        );
        assert_eq!(
            motions
                .get(&arena, u_amove_engaged)
                .map(MotionState::waypoints),
            Some([].as_slice())
        );
        assert!(pf.result(u_brainless).is_some());

        // B3: subsequent clean-zone sync must not re-enqueue disconnected orders.
        let sync_after = sync_brain_path_requests(
            &ctx,
            &mut brains,
            &mut motions,
            &mut pf,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(sync_after.requests_enqueued, 0);
        assert_eq!(pf.pending_request(u_guard), None);
        assert_eq!(pf.pending_request(u_attack), None);
        assert_eq!(pf.pending_request(u_amove_engaged), None);
        assert_eq!(
            brains.get(&arena, u_attack).map(BrainState::order),
            Some(BrainOrder::AttackTarget(enemy_iso))
        );
        assert_eq!(
            brains
                .get(&arena, u_amove_engaged)
                .map(BrainState::acquired_target),
            Some(Some(enemy_iso))
        );

        // Part B: B1 multi-tick >256-waypoint path (with 4-cell straight lead-in + zigzag)
        // keeps result cached on first apply, rejects stale routes by provenance, deduplicates
        // while in an intermediate string-pulled cell, and delivers tail with exact dest.
        let lead_in: usize = 4;
        let width: u32 = 269;
        let height: u32 = 3;
        let stride: usize = 269;
        let mut zig_terrain = vec![PathTerrain::Clear; stride * 3];
        for x in 0..lead_in {
            zig_terrain[stride + x] = PathTerrain::Water; // (x, 1)
            zig_terrain[2 * stride + x] = PathTerrain::Water; // (x, 2)
        }
        for rx in (1_usize..265).step_by(2) {
            let x = lead_in + rx;
            if (rx / 2) % 2 == 0 {
                zig_terrain[x] = PathTerrain::Water; // (x, 0)
                zig_terrain[stride + x] = PathTerrain::Water; // (x, 1)
            } else {
                zig_terrain[stride + x] = PathTerrain::Water; // (x, 1)
                zig_terrain[2 * stride + x] = PathTerrain::Water; // (x, 2)
            }
        }
        let zig_grid = PathGrid::new(width, height, zig_terrain).map_err(|e| e.to_string())?;
        let mut raw_path = vec![cell(0, 0), cell(1, 0), cell(2, 0), cell(3, 0), cell(4, 0)];
        for k in 0_i32..132 {
            let ex = 4 + k * 2;
            let gx = ex + 1;
            let nx = ex + 2;
            if k % 2 == 0 {
                raw_path.push(cell(ex, 1));
                raw_path.push(cell(ex, 2));
                raw_path.push(cell(gx, 2));
                raw_path.push(cell(nx, 2));
            } else {
                raw_path.push(cell(ex, 1));
                raw_path.push(cell(ex, 0));
                raw_path.push(cell(gx, 0));
                raw_path.push(cell(nx, 0));
            }
        }
        assert_eq!(raw_path.len(), 533);
        let mut zig_arena = EntityArena::new();
        let mut zig_components = EntityColumns::new();
        let mut zig_partition = PartitionGrid::new();
        let u_zig = spawn_unit(
            &mut zig_arena,
            &mut zig_components,
            &mut zig_partition,
            path_cell_center(cell(0, 0)),
            0,
            0,
        )?;
        let zig_dest = vec2(
            path_cell_center(cell(268, 0)).x.to_raw() + 65_536,
            path_cell_center(cell(268, 0)).y.to_raw() + 65_536,
        );
        let mut zig_brains = BrainColumns::new();
        let mut b_zig = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
        b_zig
            .set_order(BrainOrder::MoveTo(zig_dest))
            .map_err(|e| e.to_string())?;
        zig_brains
            .attach(&zig_arena, u_zig, b_zig)
            .map_err(|e| e.to_string())?;
        let mut zig_motions = MotionColumns::new();
        zig_motions
            .attach(
                &zig_arena,
                u_zig,
                MotionState::new(LocomotorKind::Tank, Vec::new()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        let zig_pf_snap = PathfinderSnapshot {
            format_version: PATHFINDER_SNAPSHOT_FORMAT_VERSION,
            queue: Vec::new(),
            active: None,
            results: vec![PathResult {
                unit_id: u_zig,
                start: cell(0, 0),
                goal: cell(268, 0),
                outcome: PathOutcome::Found,
                path: raw_path,
                expansions: 533,
            }],
        };
        let mut zig_pf =
            Pathfinder::from_snapshot(&zig_grid, &zig_pf_snap).map_err(|e| e.to_string())?;
        let zig_weapons = WeaponColumns::new();
        let zig_ctx = NavContext {
            arena: &zig_arena,
            components: &zig_components,
            weapons: &zig_weapons,
            path_grid: &zig_grid,
            shroud: &empty_shroud,
        };
        let zig_report = apply_brain_path_results(
            &zig_ctx,
            &mut zig_brains,
            &mut zig_motions,
            &mut zig_pf,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            zig_report,
            NavigationApplyReport {
                applied_found: 1,
                applied_unreachable: 0,
            }
        );
        assert!(zig_pf.result(u_zig).is_some());
        let zig_wps = zig_motions
            .get(&zig_arena, u_zig)
            .map(MotionState::waypoints)
            .ok_or_else(|| "missing zig waypoints".to_string())?;
        assert_eq!(zig_wps.len(), MAX_MOTION_WAYPOINTS);
        assert_eq!(zig_wps.first().copied(), Some(path_cell_center(cell(4, 0))));
        assert_eq!(
            zig_wps.last().copied(),
            Some(path_cell_center(cell(258, 0)))
        );

        // Stale 1-element and non-contiguous routes must fail provenance and be overwritten.
        zig_motions
            .set_waypoints(&zig_arena, u_zig, vec![path_cell_center(cell(100, 0))])
            .map_err(|e| e.to_string())?;
        let stale_one_report = apply_brain_path_results(
            &zig_ctx,
            &mut zig_brains,
            &mut zig_motions,
            &mut zig_pf,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            stale_one_report,
            NavigationApplyReport {
                applied_found: 1,
                applied_unreachable: 0,
            }
        );
        assert!(zig_pf.result(u_zig).is_some());
        assert_eq!(
            zig_motions
                .get(&zig_arena, u_zig)
                .map(|m| m.waypoints().len()),
            Some(MAX_MOTION_WAYPOINTS)
        );
        zig_motions
            .set_waypoints(
                &zig_arena,
                u_zig,
                vec![
                    path_cell_center(cell(50, 0)),
                    path_cell_center(cell(260, 0)),
                ],
            )
            .map_err(|e| e.to_string())?;
        let stale_gap_report = apply_brain_path_results(
            &zig_ctx,
            &mut zig_brains,
            &mut zig_motions,
            &mut zig_pf,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            stale_gap_report,
            NavigationApplyReport {
                applied_found: 1,
                applied_unreachable: 0,
            }
        );
        assert!(zig_pf.result(u_zig).is_some());
        assert_eq!(
            zig_motions
                .get(&zig_arena, u_zig)
                .map(|m| m.waypoints().len()),
            Some(MAX_MOTION_WAYPOINTS)
        );

        // Stale contiguous 2-element subslice [tightened[2], tightened[3]] and [tightened[256]]
        // at anchor_idx == Some(0) must fail provenance and be overwritten with chunk 1 (B1-R3-2).
        for bad_wps in [
            vec![path_cell_center(cell(4, 2)), path_cell_center(cell(6, 2))],
            vec![path_cell_center(cell(258, 0))],
        ] {
            zig_motions
                .set_waypoints(&zig_arena, u_zig, bad_wps)
                .map_err(|e| e.to_string())?;
            let stale_sub_report = apply_brain_path_results(
                &zig_ctx,
                &mut zig_brains,
                &mut zig_motions,
                &mut zig_pf,
                |_| Fixed::ZERO,
                |_| UnitKindClass::Other,
            )
            .map_err(|e| e.to_string())?;
            assert_eq!(
                stale_sub_report,
                NavigationApplyReport {
                    applied_found: 1,
                    applied_unreachable: 0,
                }
            );
            assert_eq!(
                zig_motions
                    .get(&zig_arena, u_zig)
                    .map(|m| m.waypoints().len()),
                Some(MAX_MOTION_WAYPOINTS)
            );
            assert_eq!(
                zig_motions
                    .get(&zig_arena, u_zig)
                    .and_then(|m| m.waypoints().first().copied()),
                Some(path_cell_center(cell(4, 0)))
            );
        }

        // At intermediate straight-segment cell (1, 0) (not in tightened!), chunk provenance
        // keeps the cached result intact without re-enqueueing or overwriting waypoints.
        zig_components
            .set_transform(
                &zig_arena,
                u_zig,
                EntityTransform::new(path_cell_center(cell(1, 0)), Fixed::ZERO, Angle::ZERO),
            )
            .map_err(|e| e.to_string())?;
        let zig_ctx_mid = NavContext {
            arena: &zig_arena,
            components: &zig_components,
            weapons: &zig_weapons,
            path_grid: &zig_grid,
            shroud: &empty_shroud,
        };
        let zig_sync = sync_brain_path_requests(
            &zig_ctx_mid,
            &mut zig_brains,
            &mut zig_motions,
            &mut zig_pf,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            zig_sync,
            NavigationSyncReport {
                processed: 1,
                requests_enqueued: 0,
                requests_deferred: 0,
                direct_routes_set: 0,
                paths_cleared: 0,
            }
        );
        let zig_apply_mid = apply_brain_path_results(
            &zig_ctx_mid,
            &mut zig_brains,
            &mut zig_motions,
            &mut zig_pf,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            zig_apply_mid,
            NavigationApplyReport {
                applied_found: 0,
                applied_unreachable: 0,
            }
        );
        assert!(zig_pf.result(u_zig).is_some());

        // Entering tightened[1] = cell(4, 0) before reaching its center (> MOTION_ARRIVAL_RADIUS)
        // must keep chunk 1 intact without dropping center(4, 0) or consuming the cached result (B1-R4-1).
        zig_components
            .set_transform(
                &zig_arena,
                u_zig,
                EntityTransform::new(vec2(2_621_440, 327_680), Fixed::ZERO, Angle::ZERO),
            )
            .map_err(|e| e.to_string())?;
        let zig_ctx_enter = NavContext {
            arena: &zig_arena,
            components: &zig_components,
            weapons: &zig_weapons,
            path_grid: &zig_grid,
            shroud: &empty_shroud,
        };
        let zig_apply_enter = apply_brain_path_results(
            &zig_ctx_enter,
            &mut zig_brains,
            &mut zig_motions,
            &mut zig_pf,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            zig_apply_enter,
            NavigationApplyReport {
                applied_found: 0,
                applied_unreachable: 0,
            }
        );
        assert!(zig_pf.result(u_zig).is_some());
        assert_eq!(
            zig_motions
                .get(&zig_arena, u_zig)
                .and_then(|m| m.waypoints().first().copied()),
            Some(path_cell_center(cell(4, 0)))
        );

        // Advance to cell (12, 0) (tightened index 9): remaining tail has exactly 256 waypoints.
        zig_components
            .set_transform(
                &zig_arena,
                u_zig,
                EntityTransform::new(path_cell_center(cell(12, 0)), Fixed::ZERO, Angle::ZERO),
            )
            .map_err(|e| e.to_string())?;
        let zig_ctx_tail = NavContext {
            arena: &zig_arena,
            components: &zig_components,
            weapons: &zig_weapons,
            path_grid: &zig_grid,
            shroud: &empty_shroud,
        };
        let zig_apply_tail = apply_brain_path_results(
            &zig_ctx_tail,
            &mut zig_brains,
            &mut zig_motions,
            &mut zig_pf,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            zig_apply_tail,
            NavigationApplyReport {
                applied_found: 1,
                applied_unreachable: 0,
            }
        );
        assert!(zig_pf.result(u_zig).is_none());
        let tail_wps = zig_motions
            .get(&zig_arena, u_zig)
            .map(MotionState::waypoints)
            .ok_or_else(|| "missing zig tail waypoints".to_string())?;
        assert_eq!(tail_wps.len(), MAX_MOTION_WAYPOINTS);
        assert_eq!(
            tail_wps.first().copied(),
            Some(path_cell_center(cell(12, 2)))
        );
        assert_eq!(tail_wps.last().copied(), Some(zig_dest));

        // Chunk 2+ provenance check when anchor_idx is None (intermediate string-pulled cell, B1-R3-1).
        let long_tightened: Vec<PathCell> = (0_i32..600).map(|x| cell(x, 0)).collect();
        let chunk2_wps: Vec<FixedVec2> = long_tightened[256..512]
            .iter()
            .copied()
            .map(path_cell_center)
            .collect();
        assert!(is_following_cached_chunk(
            &chunk2_wps,
            &long_tightened,
            None
        ));
        assert!(is_following_cached_chunk(
            &chunk2_wps,
            &long_tightened,
            Some(255)
        ));
        assert!(!is_following_cached_chunk(
            &[path_cell_center(cell(2, 0)), path_cell_center(cell(3, 0))],
            &long_tightened,
            Some(0)
        ));
        assert!(!is_following_cached_chunk(
            &[path_cell_center(cell(256, 0))],
            &long_tightened,
            Some(0)
        ));

        // Part C: B2 stale Found and Unreachable results on Idle, !can_move, and retargeted brains
        // are discarded without overwriting waypoints, stopping new orders, or counting.
        let mut stale_arena = EntityArena::new();
        let mut stale_components = EntityColumns::new();
        let mut stale_partition = PartitionGrid::new();
        let u_idle_f = spawn_unit(
            &mut stale_arena,
            &mut stale_components,
            &mut stale_partition,
            path_cell_center(cell(0, 0)),
            0,
            0,
        )?;
        let u_idle_u = spawn_unit(
            &mut stale_arena,
            &mut stale_components,
            &mut stale_partition,
            path_cell_center(cell(0, 0)),
            0,
            0,
        )?;
        let u_nomove_f = spawn_unit(
            &mut stale_arena,
            &mut stale_components,
            &mut stale_partition,
            path_cell_center(cell(0, 0)),
            0,
            0,
        )?;
        let u_nomove_u = spawn_unit(
            &mut stale_arena,
            &mut stale_components,
            &mut stale_partition,
            path_cell_center(cell(0, 0)),
            0,
            0,
        )?;
        let u_retarget_f = spawn_unit(
            &mut stale_arena,
            &mut stale_components,
            &mut stale_partition,
            path_cell_center(cell(0, 0)),
            0,
            0,
        )?;
        let u_retarget_u = spawn_unit(
            &mut stale_arena,
            &mut stale_components,
            &mut stale_partition,
            path_cell_center(cell(0, 0)),
            0,
            0,
        )?;
        let u_air = spawn_unit(
            &mut stale_arena,
            &mut stale_components,
            &mut stale_partition,
            path_cell_center(cell(0, 0)),
            0,
            0,
        )?;

        let active_wp = path_cell_center(cell(6, 0));
        let mut stale_brains = BrainColumns::new();
        for id in [u_idle_f, u_idle_u] {
            stale_brains
                .attach(
                    &stale_arena,
                    id,
                    BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
        }
        let nomove_cfg = BrainConfig {
            can_move: false,
            ..BrainConfig::default()
        };
        for id in [u_nomove_f, u_nomove_u] {
            let mut b = BrainState::new(nomove_cfg).map_err(|e| e.to_string())?;
            b.set_order(BrainOrder::Guard(iso_dest))
                .map_err(|e| e.to_string())?;
            stale_brains
                .attach(&stale_arena, id, b)
                .map_err(|e| e.to_string())?;
        }
        for id in [u_retarget_f, u_retarget_u] {
            let mut b = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
            b.set_order(BrainOrder::MoveTo(active_wp))
                .map_err(|e| e.to_string())?;
            stale_brains
                .attach(&stale_arena, id, b)
                .map_err(|e| e.to_string())?;
        }
        let mut b_air = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
        b_air
            .set_order(BrainOrder::MoveTo(iso_dest))
            .map_err(|e| e.to_string())?;
        stale_brains
            .attach(&stale_arena, u_air, b_air)
            .map_err(|e| e.to_string())?;
        let mut stale_motions = MotionColumns::new();
        for id in [
            u_idle_f,
            u_idle_u,
            u_nomove_f,
            u_nomove_u,
            u_retarget_f,
            u_retarget_u,
        ] {
            stale_motions
                .attach(
                    &stale_arena,
                    id,
                    MotionState::new(LocomotorKind::Tank, vec![active_wp])
                        .map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
        }
        stale_motions
            .attach(
                &stale_arena,
                u_air,
                MotionState::new(LocomotorKind::Heli, vec![active_wp])
                    .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        let mut stale_pf = Pathfinder::new();
        for (id, g) in [
            (u_idle_f, cell(3, 0)),
            (u_idle_u, cell(19, 3)),
            (u_nomove_f, cell(3, 0)),
            (u_nomove_u, cell(19, 3)),
            (u_retarget_f, cell(3, 0)),
            (u_retarget_u, cell(19, 3)),
            (u_air, cell(19, 3)),
        ] {
            stale_pf
                .enqueue(
                    &grid,
                    PathRequest {
                        unit_id: id,
                        start: cell(0, 0),
                        goal: g,
                    },
                )
                .map_err(|e| e.to_string())?;
        }
        let _ = stale_pf
            .process_tick(&mut grid, MAX_EXPANSIONS_PER_TICK)
            .map_err(|e| e.to_string())?;
        let stale_weapons = WeaponColumns::new();
        let stale_ctx = NavContext {
            arena: &stale_arena,
            components: &stale_components,
            weapons: &stale_weapons,
            path_grid: &grid,
            shroud: &empty_shroud,
        };
        let stale_report = apply_brain_path_results(
            &stale_ctx,
            &mut stale_brains,
            &mut stale_motions,
            &mut stale_pf,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            stale_report,
            NavigationApplyReport {
                applied_found: 0,
                applied_unreachable: 0,
            }
        );
        for id in [
            u_idle_f,
            u_idle_u,
            u_nomove_f,
            u_nomove_u,
            u_retarget_f,
            u_retarget_u,
            u_air,
        ] {
            assert!(stale_pf.result(id).is_none());
        }
        assert_eq!(
            stale_brains.get(&stale_arena, u_air).map(BrainState::order),
            Some(BrainOrder::MoveTo(iso_dest))
        );
        assert_eq!(
            stale_motions
                .get(&stale_arena, u_air)
                .map(MotionState::waypoints),
            Some([active_wp].as_slice())
        );
        for id in [u_idle_f, u_idle_u, u_nomove_f, u_nomove_u] {
            assert_eq!(
                stale_motions
                    .get(&stale_arena, id)
                    .map(MotionState::waypoints),
                Some([].as_slice())
            );
        }
        for id in [u_nomove_f, u_nomove_u] {
            assert_eq!(
                stale_brains.get(&stale_arena, id).map(BrainState::order),
                Some(BrainOrder::Guard(iso_dest))
            );
        }
        for id in [u_retarget_f, u_retarget_u] {
            assert_eq!(
                stale_brains.get(&stale_arena, id).map(BrainState::order),
                Some(BrainOrder::MoveTo(active_wp))
            );
            assert_eq!(
                stale_motions
                    .get(&stale_arena, id)
                    .map(MotionState::waypoints),
                Some([active_wp].as_slice())
            );
        }
        Ok(())
    }

    #[test]
    fn advance_auto_fire_preflight_gates_and_anti_overkill() -> Result<(), String> {
        let empty_shroud = ShroudGrid::empty();
        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let mut partition = PartitionGrid::new();
        let shooter_turret_unaligned = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            vec2(0, 0),
            0,
            0,
        )?;
        let shooter_turret_other = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            vec2(0, 0),
            0,
            0,
        )?;
        let shooter_turret_pos = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            vec2(0, 0),
            0,
            0,
        )?;
        let shooter_a = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            vec2(0, 0),
            0,
            0,
        )?;
        let shooter_b = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            vec2(0, 0),
            0,
            0,
        )?;
        let shooter_arty = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            vec2(0, 0),
            0,
            0,
        )?;
        let shooter_dead = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            vec2(0, 0),
            0,
            0,
        )?;
        kill_unit(&arena, &mut components, shooter_dead)?;

        // Ground enemy at 50 units (inside rifle range 147.5, inside artillery min_range 82.5).
        let enemy_ground = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            vec2(3_276_800, 0),
            0,
            1,
        )?;
        let enemy_other = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            vec2(3_276_800, 655_360),
            0,
            1,
        )?;
        // Set enemy HP to 10 (less than rifle damage 14) so shooter_a kills it and shooter_b holds.
        let pre_hit = DamageInput {
            damage_type: DamageType::SmallArms,
            base_damage: Fixed::from_int(90),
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
                enemy_ground,
                &pre_hit,
                &default_armor_table(),
                &default_damage_rules(),
                0,
            )
            .map_err(|e| e.to_string())?;
        let enemy_air = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            vec2(3_276_800, 0),
            655_360,
            1,
        )?;
        let shooter_anti_air_fail = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            vec2(0, 0),
            0,
            0,
        )?;

        let mut brains = BrainColumns::new();
        for (id, tid) in [
            (shooter_turret_unaligned, enemy_ground),
            (shooter_turret_other, enemy_ground),
            (shooter_turret_pos, enemy_ground),
            (shooter_a, enemy_ground),
            (shooter_b, enemy_ground),
            (shooter_arty, enemy_ground),
            (shooter_dead, enemy_ground),
            (shooter_anti_air_fail, enemy_air),
        ] {
            let mut b = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
            b.set_order(BrainOrder::AttackTarget(tid))
                .map_err(|e| e.to_string())?;
            brains.attach(&arena, id, b).map_err(|e| e.to_string())?;
        }

        let mut weapons = WeaponColumns::new();
        for (id, wep) in [
            (shooter_turret_unaligned, WeaponKind::WepCoalitionRifle),
            (shooter_turret_other, WeaponKind::WepCoalitionRifle),
            (shooter_turret_pos, WeaponKind::WepCoalitionRifle),
            (shooter_a, WeaponKind::WepCoalitionRifle),
            (shooter_b, WeaponKind::WepCoalitionRifle),
            (shooter_arty, WeaponKind::WepSyndicateArtillery),
            (shooter_dead, WeaponKind::WepCoalitionRifle),
            (shooter_anti_air_fail, WeaponKind::WepCoalitionRifle),
        ] {
            weapons
                .attach(&arena, id, WeaponSetState::primary(wep))
                .map_err(|e| e.to_string())?;
        }

        let mut turrets = TurretColumns::new();
        let unaligned_turret = TurretState::from_parts(
            TurretConfig::default(),
            Angle::ZERO,
            0,
            TurretMode::Aiming,
            Some(TurretTarget::Entity(enemy_ground)),
            0,
            false,
        )
        .map_err(|e| e.to_string())?;
        let aligned_other_turret = TurretState::from_parts(
            TurretConfig::default(),
            Angle::ZERO,
            0,
            TurretMode::Aiming,
            Some(TurretTarget::Entity(enemy_other)),
            0,
            true,
        )
        .map_err(|e| e.to_string())?;
        let aligned_pos_turret = TurretState::from_parts(
            TurretConfig::default(),
            Angle::ZERO,
            0,
            TurretMode::Aiming,
            Some(TurretTarget::Position(SimPoint3::new(
                vec2(3_276_800, 0),
                Fixed::ZERO,
            ))),
            0,
            true,
        )
        .map_err(|e| e.to_string())?;
        turrets
            .attach(&arena, shooter_turret_unaligned, unaligned_turret)
            .map_err(|e| e.to_string())?;
        turrets
            .attach(&arena, shooter_turret_other, aligned_other_turret)
            .map_err(|e| e.to_string())?;
        turrets
            .attach(&arena, shooter_turret_pos, aligned_pos_turret)
            .map_err(|e| e.to_string())?;

        let armor_table = default_armor_table();
        let damage_rules = default_damage_rules();
        let combat = CombatContext {
            armor_table: &armor_table,
            rules: &damage_rules,
            tick: 0,
        };
        let mut projectiles = ProjectileStore::new();

        // Snapshot + canonical bytes before all rejected preflight calls.
        let comp_before = components.to_snapshot();
        let comp_bytes_before = components_bytes(&components);
        let wep_before = weapons.to_snapshot(&arena);
        let wep_bytes_before = weapons_bytes(&weapons, &arena);
        let proj_before = projectiles.to_snapshot();
        let proj_bytes_before = projectiles_bytes(&projectiles);

        // Desynchronized preflight: mismatched slot count.
        let mut bad_arena = arena.clone();
        let _ = bad_arena.alloc().map_err(|e| e.to_string())?;
        let bad_slot_ctx = AutoFireContext {
            arena: &bad_arena,
            brains: &brains,
            turrets: &turrets,
            partition: &partition,
            combat: &combat,
            shroud: &empty_shroud,
            max_target_bounding_radius: Fixed::ZERO,
        };
        assert_eq!(
            advance_auto_fire(
                &bad_slot_ctx,
                &mut components,
                &mut weapons,
                &mut projectiles,
                |_| Fixed::ZERO,
                |_| DamageTargetMeta::default(),
                |_| AttackerModifiers::default(),
            ),
            Err(ExecutionError::Desynchronized)
        );
        assert_eq!(components.to_snapshot(), comp_before);
        assert_eq!(components_bytes(&components), comp_bytes_before);
        assert_eq!(weapons.to_snapshot(&arena), wep_before);
        assert_eq!(weapons_bytes(&weapons, &arena), wep_bytes_before);
        assert_eq!(projectiles.to_snapshot(), proj_before);
        assert_eq!(projectiles_bytes(&projectiles), proj_bytes_before);

        // Desynchronized preflight: mismatched partition cell.
        let mut bad_partition = partition.clone();
        assert!(bad_partition.move_entity(enemy_ground, vec2(65_536_000, 65_536_000)));
        let bad_part_ctx = AutoFireContext {
            arena: &arena,
            brains: &brains,
            turrets: &turrets,
            partition: &bad_partition,
            combat: &combat,
            shroud: &empty_shroud,
            max_target_bounding_radius: Fixed::ZERO,
        };
        assert_eq!(
            advance_auto_fire(
                &bad_part_ctx,
                &mut components,
                &mut weapons,
                &mut projectiles,
                |_| Fixed::ZERO,
                |_| DamageTargetMeta::default(),
                |_| AttackerModifiers::default(),
            ),
            Err(ExecutionError::Desynchronized)
        );
        assert_eq!(components.to_snapshot(), comp_before);
        assert_eq!(components_bytes(&components), comp_bytes_before);
        assert_eq!(weapons.to_snapshot(&arena), wep_before);
        assert_eq!(weapons_bytes(&weapons, &arena), wep_bytes_before);
        assert_eq!(projectiles.to_snapshot(), proj_before);
        assert_eq!(projectiles_bytes(&projectiles), proj_bytes_before);

        // InvalidParameter preflights: negative max_target_bounding_radius, excess radius, vet > 3.
        let bad_neg_ctx = AutoFireContext {
            arena: &arena,
            brains: &brains,
            turrets: &turrets,
            partition: &partition,
            combat: &combat,
            shroud: &empty_shroud,
            max_target_bounding_radius: Fixed::from_raw(-1),
        };
        assert_eq!(
            advance_auto_fire(
                &bad_neg_ctx,
                &mut components,
                &mut weapons,
                &mut projectiles,
                |_| Fixed::ZERO,
                |_| DamageTargetMeta::default(),
                |_| AttackerModifiers::default(),
            ),
            Err(ExecutionError::InvalidParameter)
        );
        assert_eq!(components.to_snapshot(), comp_before);
        assert_eq!(components_bytes(&components), comp_bytes_before);
        assert_eq!(weapons.to_snapshot(&arena), wep_before);
        assert_eq!(weapons_bytes(&weapons, &arena), wep_bytes_before);
        assert_eq!(projectiles.to_snapshot(), proj_before);
        assert_eq!(projectiles_bytes(&projectiles), proj_bytes_before);

        let ctx = AutoFireContext {
            arena: &arena,
            brains: &brains,
            turrets: &turrets,
            partition: &partition,
            combat: &combat,
            shroud: &empty_shroud,
            max_target_bounding_radius: Fixed::ZERO,
        };
        assert_eq!(
            advance_auto_fire(
                &ctx,
                &mut components,
                &mut weapons,
                &mut projectiles,
                |_| Fixed::ZERO,
                |_| DamageTargetMeta {
                    bounding_sphere_radius: Fixed::from_raw(1),
                    ..DamageTargetMeta::default()
                },
                |_| AttackerModifiers::default(),
            ),
            Err(ExecutionError::InvalidParameter)
        );
        assert_eq!(components.to_snapshot(), comp_before);
        assert_eq!(components_bytes(&components), comp_bytes_before);
        assert_eq!(weapons.to_snapshot(&arena), wep_before);
        assert_eq!(weapons_bytes(&weapons, &arena), wep_bytes_before);
        assert_eq!(projectiles.to_snapshot(), proj_before);
        assert_eq!(projectiles_bytes(&projectiles), proj_bytes_before);

        assert_eq!(
            advance_auto_fire(
                &ctx,
                &mut components,
                &mut weapons,
                &mut projectiles,
                |_| Fixed::ZERO,
                |_| DamageTargetMeta::default(),
                |_| AttackerModifiers {
                    veterancy_level: 4,
                    has_type_bonus: false,
                },
            ),
            Err(ExecutionError::InvalidParameter)
        );
        assert_eq!(components.to_snapshot(), comp_before);
        assert_eq!(components_bytes(&components), comp_bytes_before);
        assert_eq!(weapons.to_snapshot(&arena), wep_before);
        assert_eq!(weapons_bytes(&weapons, &arena), wep_bytes_before);
        assert_eq!(projectiles.to_snapshot(), proj_before);
        assert_eq!(projectiles_bytes(&projectiles), proj_bytes_before);

        // Valid execution: only shooter_a fires and kills enemy_ground.
        // shooter_turret_unaligned blocked (unaligned), shooter_turret_other blocked (wrong entity),
        // shooter_turret_pos blocked (position target), shooter_b blocked (same-tick anti-overkill),
        // shooter_arty blocked (inside min_range), shooter_anti_air_fail blocked (domain),
        // shooter_dead frozen & uncounted.
        let report = advance_auto_fire(
            &ctx,
            &mut components,
            &mut weapons,
            &mut projectiles,
            |_| Fixed::ZERO,
            |_| DamageTargetMeta::default(),
            |_| AttackerModifiers::default(),
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(report.processed, 7);
        assert_eq!(report.shots_deferred_capacity, 0);
        assert_eq!(report.shots.len(), 1);
        assert_eq!(report.shots[0].attacker, shooter_a);
        assert_eq!(report.shots[0].target, enemy_ground);
        assert_eq!(report.shots[0].weapon, WeaponKind::WepCoalitionRifle);
        assert!(matches!(
            report.shots[0].outcome,
            FireShotOutcome::Hitscan(_)
        ));
        assert!(
            components
                .health(&arena, enemy_ground)
                .is_some_and(DamageableState::is_effectively_dead)
        );
        assert_eq!(
            weapons
                .get(&arena, shooter_a)
                .and_then(|ws| ws.slot(WeaponSlotIndex::Primary))
                .map(|s| (s.ammo_in_clip(), s.cooldown_ticks())),
            Some((5, 10))
        );
        for blocked in [
            shooter_turret_unaligned,
            shooter_turret_other,
            shooter_turret_pos,
            shooter_b,
        ] {
            assert_eq!(
                weapons
                    .get(&arena, blocked)
                    .and_then(|ws| ws.slot(WeaponSlotIndex::Primary))
                    .map(|s| (s.ammo_in_clip(), s.cooldown_ticks())),
                Some((6, 0))
            );
        }
        Ok(())
    }

    #[test]
    fn advance_auto_fire_capacity_deferral_preserves_ammo_and_cooldown() -> Result<(), String> {
        let empty_shroud = ShroudGrid::empty();
        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let mut partition = PartitionGrid::new();
        let shooter = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            vec2(0, 0),
            0,
            0,
        )?;
        let target = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            vec2(1_310_720, 0),
            0,
            1,
        )?;

        let mut brains = BrainColumns::new();
        let mut b = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
        b.set_order(BrainOrder::AttackTarget(target))
            .map_err(|e| e.to_string())?;
        brains
            .attach(&arena, shooter, b)
            .map_err(|e| e.to_string())?;

        let mut weapons = WeaponColumns::new();
        weapons
            .attach(
                &arena,
                shooter,
                WeaponSetState::primary(WeaponKind::WepCoalitionHeliMissile),
            )
            .map_err(|e| e.to_string())?;
        let turrets = TurretColumns::new();
        let armor_table = default_armor_table();
        let damage_rules = default_damage_rules();
        let combat = CombatContext {
            armor_table: &armor_table,
            rules: &damage_rules,
            tick: 0,
        };
        let ctx = AutoFireContext {
            arena: &arena,
            brains: &brains,
            turrets: &turrets,
            partition: &partition,
            combat: &combat,
            shroud: &empty_shroud,
            max_target_bounding_radius: Fixed::ZERO,
        };

        let mut full_projectiles = ProjectileStore::new();
        let filler = ProjectileSpawnParams {
            weapon: WeaponKind::WepCoalitionCannon,
            source: Some(shooter),
            primary_target: Some(target),
            launch: SimPoint3::new(vec2(0, 0), Fixed::ZERO),
            target: SimPoint3::new(vec2(1_310_720, 0), Fixed::ZERO),
            attacker_mods: AttackerModifiers::default(),
        };
        for _ in 0..MAX_ACTIVE_PROJECTILES {
            let _ = full_projectiles.spawn(&filler).map_err(|e| e.to_string())?;
        }
        assert_eq!(full_projectiles.len(), MAX_ACTIVE_PROJECTILES);

        let deferred = advance_auto_fire(
            &ctx,
            &mut components,
            &mut weapons,
            &mut full_projectiles,
            |_| Fixed::ZERO,
            |_| DamageTargetMeta::default(),
            |_| AttackerModifiers::default(),
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(deferred.processed, 1);
        assert_eq!(deferred.shots_deferred_capacity, 1);
        assert!(deferred.shots.is_empty());
        assert_eq!(
            weapons
                .get(&arena, shooter)
                .and_then(|ws| ws.slot(WeaponSlotIndex::Primary))
                .map(|s| (s.ammo_in_clip(), s.cooldown_ticks(), s.is_reloading())),
            Some((4, 0, false))
        );

        // Positive control: succeeds when capacity is available.
        let mut open_projectiles = ProjectileStore::new();
        let fired = advance_auto_fire(
            &ctx,
            &mut components,
            &mut weapons,
            &mut open_projectiles,
            |_| Fixed::ZERO,
            |_| DamageTargetMeta::default(),
            |_| AttackerModifiers::default(),
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(fired.processed, 1);
        assert_eq!(fired.shots_deferred_capacity, 0);
        assert_eq!(fired.shots.len(), 1);
        assert!(matches!(
            fired.shots[0].outcome,
            FireShotOutcome::Projectile(_)
        ));
        assert_eq!(open_projectiles.len(), 1);
        assert_eq!(
            weapons
                .get(&arena, shooter)
                .and_then(|ws| ws.slot(WeaponSlotIndex::Primary))
                .map(|s| (s.ammo_in_clip(), s.cooldown_ticks(), s.is_reloading())),
            Some((3, 36, false))
        );
        Ok(())
    }

    #[test]
    fn advance_auto_fire_shroud_gating_blocks_invisible_target_without_side_effects()
    -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let mut partition = PartitionGrid::new();
        let shooter = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            vec2(0, 0),
            0,
            0,
        )?;
        let enemy = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            vec2(100 * 65_536, 0),
            0,
            1,
        )?;

        let mut brains = BrainColumns::new();
        let mut brain = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
        brain
            .set_order(BrainOrder::AttackTarget(enemy))
            .map_err(|e| e.to_string())?;
        brains
            .attach(&arena, shooter, brain)
            .map_err(|e| e.to_string())?;
        let mut weapons = WeaponColumns::new();
        weapons
            .attach(
                &arena,
                shooter,
                WeaponSetState::primary(WeaponKind::WepCoalitionRifle),
            )
            .map_err(|e| e.to_string())?;
        let turrets = TurretColumns::new();
        let armor_table = default_armor_table();
        let damage_rules = default_damage_rules();
        let combat = CombatContext {
            armor_table: &armor_table,
            rules: &damage_rules,
            tick: 0,
        };

        let mut fogged_statuses = vec![0_u8; 4 * 4 * 2];
        fogged_statuses[plane_index(4, 4, 0, 2, 0)] = 1;
        fogged_statuses[plane_index(4, 4, 1, 2, 0)] = 2;
        let fogged = shroud_grid_from_statuses(4, 4, 2, fogged_statuses)?;
        let shrouded = shroud_grid_from_statuses(4, 4, 2, vec![0_u8; 4 * 4 * 2])?;
        let mut clear_statuses = vec![0_u8; 4 * 4 * 2];
        clear_statuses[plane_index(4, 4, 0, 2, 0)] = 2;
        let clear = shroud_grid_from_statuses(4, 4, 2, clear_statuses)?;
        let mut projectiles = ProjectileStore::new();

        let fogged_ctx = AutoFireContext {
            arena: &arena,
            brains: &brains,
            turrets: &turrets,
            partition: &partition,
            combat: &combat,
            shroud: &fogged,
            max_target_bounding_radius: Fixed::ZERO,
        };
        let blocked = advance_auto_fire(
            &fogged_ctx,
            &mut components,
            &mut weapons,
            &mut projectiles,
            |_| Fixed::ZERO,
            |_| DamageTargetMeta::default(),
            |_| AttackerModifiers::default(),
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(blocked.processed, 1);
        assert!(blocked.shots.is_empty());
        assert_eq!(blocked.shots_deferred_capacity, 0);
        assert_eq!(
            components
                .health(&arena, enemy)
                .map(DamageableState::current_hp)
                .map(Fixed::to_raw),
            Some(6_553_600)
        );
        assert_eq!(
            weapons
                .get(&arena, shooter)
                .and_then(|ws| ws.slot(WeaponSlotIndex::Primary))
                .map(|s| (s.ammo_in_clip(), s.cooldown_ticks())),
            Some((6, 0))
        );
        assert!(projectiles.is_empty());

        let shrouded_ctx = AutoFireContext {
            arena: &arena,
            brains: &brains,
            turrets: &turrets,
            partition: &partition,
            combat: &combat,
            shroud: &shrouded,
            max_target_bounding_radius: Fixed::ZERO,
        };
        let blocked_shrouded = advance_auto_fire(
            &shrouded_ctx,
            &mut components,
            &mut weapons,
            &mut projectiles,
            |_| Fixed::ZERO,
            |_| DamageTargetMeta::default(),
            |_| AttackerModifiers::default(),
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(blocked_shrouded.processed, 1);
        assert!(blocked_shrouded.shots.is_empty());
        assert_eq!(blocked_shrouded.shots_deferred_capacity, 0);
        assert_eq!(
            components
                .health(&arena, enemy)
                .map(DamageableState::current_hp)
                .map(Fixed::to_raw),
            Some(6_553_600)
        );
        assert_eq!(
            weapons
                .get(&arena, shooter)
                .and_then(|ws| ws.slot(WeaponSlotIndex::Primary))
                .map(|s| (s.ammo_in_clip(), s.cooldown_ticks())),
            Some((6, 0))
        );
        assert!(projectiles.is_empty());

        let clear_ctx = AutoFireContext {
            arena: &arena,
            brains: &brains,
            turrets: &turrets,
            partition: &partition,
            combat: &combat,
            shroud: &clear,
            max_target_bounding_radius: Fixed::ZERO,
        };
        let fired = advance_auto_fire(
            &clear_ctx,
            &mut components,
            &mut weapons,
            &mut projectiles,
            |_| Fixed::ZERO,
            |_| DamageTargetMeta::default(),
            |_| AttackerModifiers::default(),
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(fired.processed, 1);
        assert_eq!(fired.shots.len(), 1);
        assert_eq!(fired.shots[0].attacker, shooter);
        assert_eq!(fired.shots[0].target, enemy);
        assert_eq!(fired.shots[0].weapon, WeaponKind::WepCoalitionRifle);
        assert!(matches!(
            fired.shots[0].outcome,
            FireShotOutcome::Hitscan(_)
        ));
        assert_eq!(
            components
                .health(&arena, enemy)
                .map(DamageableState::current_hp)
                .map(Fixed::to_raw),
            Some(5_636_096)
        );
        assert_eq!(
            weapons
                .get(&arena, shooter)
                .and_then(|ws| ws.slot(WeaponSlotIndex::Primary))
                .map(|s| (s.ammo_in_clip(), s.cooldown_ticks())),
            Some((5, 10))
        );

        // Projectile weapon: invisible target spawns no projectile; clear target spawns one.
        let mut p_arena = EntityArena::new();
        let mut p_components = EntityColumns::new();
        let mut p_partition = PartitionGrid::new();
        let p_shooter = spawn_unit(
            &mut p_arena,
            &mut p_components,
            &mut p_partition,
            vec2(0, 0),
            0,
            0,
        )?;
        let p_enemy = spawn_unit(
            &mut p_arena,
            &mut p_components,
            &mut p_partition,
            vec2(100 * 65_536, 0),
            0,
            1,
        )?;
        let mut p_brains = BrainColumns::new();
        let mut p_brain = BrainState::new(BrainConfig::default()).map_err(|e| e.to_string())?;
        p_brain
            .set_order(BrainOrder::AttackTarget(p_enemy))
            .map_err(|e| e.to_string())?;
        p_brains
            .attach(&p_arena, p_shooter, p_brain)
            .map_err(|e| e.to_string())?;
        let mut p_weapons = WeaponColumns::new();
        p_weapons
            .attach(
                &p_arena,
                p_shooter,
                WeaponSetState::primary(WeaponKind::WepCoalitionHeliMissile),
            )
            .map_err(|e| e.to_string())?;
        let p_turrets = TurretColumns::new();
        let mut p_projectiles = ProjectileStore::new();
        let p_fogged_ctx = AutoFireContext {
            arena: &p_arena,
            brains: &p_brains,
            turrets: &p_turrets,
            partition: &p_partition,
            combat: &combat,
            shroud: &fogged,
            max_target_bounding_radius: Fixed::ZERO,
        };
        let p_blocked = advance_auto_fire(
            &p_fogged_ctx,
            &mut p_components,
            &mut p_weapons,
            &mut p_projectiles,
            |_| Fixed::ZERO,
            |_| DamageTargetMeta::default(),
            |_| AttackerModifiers::default(),
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(p_blocked.processed, 1);
        assert!(p_blocked.shots.is_empty());
        assert!(p_projectiles.is_empty());
        assert_eq!(
            p_weapons
                .get(&p_arena, p_shooter)
                .and_then(|ws| ws.slot(WeaponSlotIndex::Primary))
                .map(|s| (s.ammo_in_clip(), s.cooldown_ticks())),
            Some((4, 0))
        );
        assert_eq!(
            p_components
                .health(&p_arena, p_enemy)
                .map(DamageableState::current_hp)
                .map(Fixed::to_raw),
            Some(6_553_600)
        );

        let p_clear_ctx = AutoFireContext {
            arena: &p_arena,
            brains: &p_brains,
            turrets: &p_turrets,
            partition: &p_partition,
            combat: &combat,
            shroud: &clear,
            max_target_bounding_radius: Fixed::ZERO,
        };
        let p_fired = advance_auto_fire(
            &p_clear_ctx,
            &mut p_components,
            &mut p_weapons,
            &mut p_projectiles,
            |_| Fixed::ZERO,
            |_| DamageTargetMeta::default(),
            |_| AttackerModifiers::default(),
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(p_fired.processed, 1);
        assert_eq!(p_fired.shots.len(), 1);
        assert_eq!(p_fired.shots[0].weapon, WeaponKind::WepCoalitionHeliMissile);
        assert!(matches!(
            p_fired.shots[0].outcome,
            FireShotOutcome::Projectile(_)
        ));
        assert_eq!(p_projectiles.len(), 1);
        assert_eq!(
            p_weapons
                .get(&p_arena, p_shooter)
                .and_then(|ws| ws.slot(WeaponSlotIndex::Primary))
                .map(|s| (s.ammo_in_clip(), s.cooldown_ticks())),
            Some((3, 36))
        );
        assert_eq!(
            p_components
                .health(&p_arena, p_enemy)
                .map(DamageableState::current_hp)
                .map(Fixed::to_raw),
            Some(6_553_600)
        );

        let components_snapshot = components.to_snapshot();
        let components_bytes_before = components_bytes(&components);
        let weapons_snapshot = weapons.to_snapshot(&arena);
        let weapons_bytes_before = weapons_bytes(&weapons, &arena);
        let projectiles_snapshot = projectiles.to_snapshot();
        let projectiles_bytes_before = projectiles_bytes(&projectiles);

        let one_player = shroud_grid_from_statuses(4, 4, 1, vec![2_u8; 4 * 4])?;
        let bad_ctx = AutoFireContext {
            arena: &arena,
            brains: &brains,
            turrets: &turrets,
            partition: &partition,
            combat: &combat,
            shroud: &one_player,
            max_target_bounding_radius: Fixed::ZERO,
        };
        assert_eq!(
            advance_auto_fire(
                &bad_ctx,
                &mut components,
                &mut weapons,
                &mut projectiles,
                |_| Fixed::ZERO,
                |_| DamageTargetMeta::default(),
                |_| AttackerModifiers::default(),
            ),
            Err(ExecutionError::Desynchronized)
        );
        assert_eq!(components.to_snapshot(), components_snapshot);
        assert_eq!(components_bytes(&components), components_bytes_before);
        assert_eq!(weapons.to_snapshot(&arena), weapons_snapshot);
        assert_eq!(weapons_bytes(&weapons, &arena), weapons_bytes_before);
        assert_eq!(projectiles.to_snapshot(), projectiles_snapshot);
        assert_eq!(projectiles_bytes(&projectiles), projectiles_bytes_before);
        Ok(())
    }

    #[test]
    fn sync_and_apply_brain_path_requests_shroud_gate_chase_targets_and_preflight()
    -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let mut partition = PartitionGrid::new();
        let shooter = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            path_cell_center(cell(0, 0)),
            0,
            0,
        )?;
        let enemy_pos = FixedVec2::new(Fixed::from_int(500), Fixed::ZERO);
        let enemy = spawn_unit(&mut arena, &mut components, &mut partition, enemy_pos, 0, 1)?;

        let mut weapons = WeaponColumns::new();
        weapons
            .attach(
                &arena,
                shooter,
                WeaponSetState::primary(WeaponKind::WepCoalitionRifle),
            )
            .map_err(|e| e.to_string())?;
        let mut motions = MotionColumns::new();
        motions
            .attach(
                &arena,
                shooter,
                MotionState::new(LocomotorKind::Tank, Vec::new()).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        let mut brains = BrainColumns::new();
        brains
            .attach(
                &arena,
                shooter,
                BrainState::from_parts(
                    BrainConfig::default(),
                    BrainOrder::AttackTarget(enemy),
                    None,
                )
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        let mut fogged_statuses = vec![0_u8; 16 * 2 * 2];
        fogged_statuses[plane_index(16, 2, 0, 12, 0)] = 1;
        let fogged = shroud_grid_from_statuses(16, 2, 2, fogged_statuses)?;
        let mut clear_statuses = vec![0_u8; 16 * 2 * 2];
        clear_statuses[plane_index(16, 2, 0, 12, 0)] = 2;
        let clear = shroud_grid_from_statuses(16, 2, 2, clear_statuses)?;
        let path_grid = PathGrid::empty();
        let mut pathfinder = Pathfinder::new();

        let fogged_ctx = NavContext {
            arena: &arena,
            components: &components,
            weapons: &weapons,
            path_grid: &path_grid,
            shroud: &fogged,
        };
        let blocked = sync_brain_path_requests(
            &fogged_ctx,
            &mut brains,
            &mut motions,
            &mut pathfinder,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(blocked.processed, 1);
        assert_eq!(blocked.requests_enqueued, 0);
        assert_eq!(blocked.direct_routes_set, 0);
        assert_eq!(blocked.paths_cleared, 0);
        assert_eq!(
            motions.get(&arena, shooter).map(MotionState::waypoints),
            Some([].as_slice())
        );

        let clear_ctx = NavContext {
            arena: &arena,
            components: &components,
            weapons: &weapons,
            path_grid: &path_grid,
            shroud: &clear,
        };
        let routed = sync_brain_path_requests(
            &clear_ctx,
            &mut brains,
            &mut motions,
            &mut pathfinder,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(routed.processed, 1);
        assert_eq!(routed.requests_enqueued, 0);
        assert_eq!(routed.direct_routes_set, 1);
        let waypoints = motions
            .get(&arena, shooter)
            .map(MotionState::waypoints)
            .unwrap_or(&[]);
        assert_eq!(waypoints.len(), 1);
        assert_eq!(waypoints.first(), Some(&enemy_pos));

        // Apply path results: fogged target discards the result and clears waypoints;
        // clear target applies the tightened path with the exact enemy destination.
        let mut apply_grid = all_clear(64, 4)?;
        let mut apply_pathfinder = Pathfinder::new();
        apply_pathfinder
            .enqueue(
                &apply_grid,
                PathRequest {
                    unit_id: shooter,
                    start: cell(0, 0),
                    goal: cell(50, 0),
                },
            )
            .map_err(|e| e.to_string())?;
        let _ = apply_pathfinder
            .process_tick(&mut apply_grid, MAX_EXPANSIONS_PER_TICK)
            .map_err(|e| e.to_string())?;
        assert!(apply_pathfinder.result(shooter).is_some());
        motions
            .set_waypoints(&arena, shooter, vec![path_cell_center(cell(1, 0))])
            .map_err(|e| e.to_string())?;
        let apply_fogged_ctx = NavContext {
            arena: &arena,
            components: &components,
            weapons: &weapons,
            path_grid: &apply_grid,
            shroud: &fogged,
        };
        let fogged_apply = apply_brain_path_results(
            &apply_fogged_ctx,
            &mut brains,
            &mut motions,
            &mut apply_pathfinder,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(fogged_apply.applied_found, 0);
        assert_eq!(fogged_apply.applied_unreachable, 0);
        assert!(apply_pathfinder.result(shooter).is_none());
        assert_eq!(
            motions.get(&arena, shooter).map(MotionState::waypoints),
            Some([].as_slice())
        );

        apply_pathfinder
            .enqueue(
                &apply_grid,
                PathRequest {
                    unit_id: shooter,
                    start: cell(0, 0),
                    goal: cell(50, 0),
                },
            )
            .map_err(|e| e.to_string())?;
        let _ = apply_pathfinder
            .process_tick(&mut apply_grid, MAX_EXPANSIONS_PER_TICK)
            .map_err(|e| e.to_string())?;
        assert!(apply_pathfinder.result(shooter).is_some());
        let apply_clear_ctx = NavContext {
            arena: &arena,
            components: &components,
            weapons: &weapons,
            path_grid: &apply_grid,
            shroud: &clear,
        };
        let clear_apply = apply_brain_path_results(
            &apply_clear_ctx,
            &mut brains,
            &mut motions,
            &mut apply_pathfinder,
            |_| Fixed::ZERO,
            |_| UnitKindClass::Other,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(clear_apply.applied_found, 1);
        assert_eq!(clear_apply.applied_unreachable, 0);
        assert!(apply_pathfinder.result(shooter).is_none());
        let apply_waypoints = motions
            .get(&arena, shooter)
            .map(MotionState::waypoints)
            .unwrap_or(&[]);
        assert!(!apply_waypoints.is_empty());
        assert_eq!(apply_waypoints.last(), Some(&enemy_pos));

        let one_player = shroud_grid_from_statuses(16, 2, 1, vec![2_u8; 16 * 2])?;
        let motions_snapshot = motions.to_snapshot(&arena);
        let motions_bytes_before = motion_bytes(&motions, &arena);
        let pathfinder_snapshot = pathfinder.to_snapshot();
        let pathfinder_bytes_before = pathfinder_bytes(&pathfinder);
        let brains_snapshot = brains.to_snapshot(&arena);
        let bad_ctx = NavContext {
            arena: &arena,
            components: &components,
            weapons: &weapons,
            path_grid: &path_grid,
            shroud: &one_player,
        };
        assert_eq!(
            sync_brain_path_requests(
                &bad_ctx,
                &mut brains,
                &mut motions,
                &mut pathfinder,
                |_| Fixed::ZERO,
                |_| UnitKindClass::Other,
            ),
            Err(ExecutionError::Desynchronized)
        );
        assert_eq!(motions.to_snapshot(&arena), motions_snapshot);
        assert_eq!(motion_bytes(&motions, &arena), motions_bytes_before);
        assert_eq!(pathfinder.to_snapshot(), pathfinder_snapshot);
        assert_eq!(pathfinder_bytes(&pathfinder), pathfinder_bytes_before);
        assert_eq!(brains.to_snapshot(&arena), brains_snapshot);

        assert_eq!(
            apply_brain_path_results(
                &bad_ctx,
                &mut brains,
                &mut motions,
                &mut pathfinder,
                |_| Fixed::ZERO,
                |_| UnitKindClass::Other,
            ),
            Err(ExecutionError::Desynchronized)
        );
        assert_eq!(motions.to_snapshot(&arena), motions_snapshot);
        assert_eq!(motion_bytes(&motions, &arena), motions_bytes_before);
        assert_eq!(pathfinder.to_snapshot(), pathfinder_snapshot);
        assert_eq!(pathfinder_bytes(&pathfinder), pathfinder_bytes_before);
        assert_eq!(brains.to_snapshot(&arena), brains_snapshot);
        Ok(())
    }
}
