// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic combat damage delivery, dumb projectiles, and 3D AoE splash resolution.

use lc_math::{CanonicalWriter, Fixed, FixedVec2, isqrt_u128};
use serde::{Deserialize, Serialize};

use crate::combat::{ArmorTable, DamageInput, DamageOutcome, DamageRules, UnitKindClass};
use crate::components::EntityColumns;
use crate::entity::{EntityArena, EntityId, MAX_ENTITY_SLOTS};
use crate::partition::{
    MAX_PARTITION_CELL, MIN_PARTITION_CELL, PARTITION_CELL_SIZE_RAW, PartitionCell, PartitionGrid,
    partition_cell_of,
};
use crate::weapon::{ProjectileKind, WeaponKind};

pub const PROJECTILE_STORE_SNAPSHOT_FORMAT_VERSION: u32 = 1;
pub const MAX_ACTIVE_PROJECTILES: usize = 4_096;
/// Minimum parabolic arc peak height in raw Q16.16 units (12 * 65_536).
pub const PROJECTILE_MIN_ARC_PEAK_RAW: i32 = 786_432;
pub const PROJECTILE_MIN_ARC_PEAK: Fixed = Fixed::from_raw(PROJECTILE_MIN_ARC_PEAK_RAW);
/// Arc peak height ratio in raw Q16.16 units (15% of horizontal distance, half-away-from-zero).
pub const PROJECTILE_ARC_RATIO_RAW: i32 = 9_830;
pub const PROJECTILE_ARC_RATIO: Fixed = Fixed::from_raw(PROJECTILE_ARC_RATIO_RAW);

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SimPoint3 {
    pub xy: FixedVec2,
    pub z: Fixed,
}

impl SimPoint3 {
    pub const fn new(xy: FixedVec2, z: Fixed) -> Self {
        Self { xy, z }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProjectileId(u64);

impl ProjectileId {
    pub const fn raw(self) -> u64 {
        self.0
    }

    pub const fn from_raw(raw: u64) -> Option<Self> {
        if raw == 0 { None } else { Some(Self(raw)) }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct AttackerModifiers {
    pub veterancy_level: u8,
    pub has_type_bonus: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DamageTargetMeta {
    pub kind: UnitKindClass,
    pub z_delta_to_center: Fixed,
    pub bounding_sphere_radius: Fixed,
    pub under_construction: bool,
    pub has_hazmat: bool,
    pub has_composite: bool,
    pub cohesion_squad_active: bool,
    pub cohesion_iron_active: bool,
}

impl Default for DamageTargetMeta {
    fn default() -> Self {
        Self {
            kind: UnitKindClass::Other,
            z_delta_to_center: Fixed::ZERO,
            bounding_sphere_radius: Fixed::ZERO,
            under_construction: false,
            has_hazmat: false,
            has_composite: false,
            cohesion_squad_active: false,
            cohesion_iron_active: false,
        }
    }
}

pub struct CombatContext<'a> {
    pub armor_table: &'a ArmorTable,
    pub rules: &'a DamageRules,
    pub tick: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponDeliveryParams {
    pub weapon: WeaponKind,
    pub source: Option<EntityId>,
    pub primary_target: Option<EntityId>,
    pub detonation: SimPoint3,
    pub attacker_mods: AttackerModifiers,
    pub max_target_bounding_radius: Fixed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectileSpawnParams {
    pub weapon: WeaponKind,
    pub source: Option<EntityId>,
    pub primary_target: Option<EntityId>,
    pub launch: SimPoint3,
    pub target: SimPoint3,
    pub attacker_mods: AttackerModifiers,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FireShotParams {
    pub weapon: WeaponKind,
    pub source: Option<EntityId>,
    pub primary_target: Option<EntityId>,
    pub launch: SimPoint3,
    pub target: SimPoint3,
    pub attacker_mods: AttackerModifiers,
    pub max_target_bounding_radius: Fixed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DamageHitRecord {
    pub target: EntityId,
    pub outcome: DamageOutcome,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryReport {
    pub hits: Vec<DamageHitRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FireShotOutcome {
    Hitscan(DeliveryReport),
    Projectile(ProjectileId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectileDetonation {
    pub projectile_id: ProjectileId,
    pub weapon: WeaponKind,
    pub kind: ProjectileKind,
    pub impact: SimPoint3,
    pub hits: Vec<DamageHitRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectileTickReport {
    pub advanced_in_flight: u32,
    pub detonations: Vec<ProjectileDetonation>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ProjectileError {
    Desynchronized,
    CapacityExceeded,
    IdExhausted,
    NotAProjectileWeapon,
    InvalidParameter,
    InvalidSnapshot,
}

impl std::fmt::Display for ProjectileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Desynchronized => write!(f, "combat state is out of sync with entity arena"),
            Self::CapacityExceeded => write!(f, "active projectile capacity exceeded"),
            Self::IdExhausted => write!(f, "projectile id sequence exhausted"),
            Self::NotAProjectileWeapon => write!(f, "weapon does not spawn a dumb projectile"),
            Self::InvalidParameter => write!(f, "invalid combat or projectile parameter"),
            Self::InvalidSnapshot => write!(f, "invalid projectile store snapshot"),
        }
    }
}

impl std::error::Error for ProjectileError {}

fn horiz_dist_sq_u128(a: FixedVec2, b: FixedVec2) -> u128 {
    let dx = (i128::from(b.x.to_raw()) - i128::from(a.x.to_raw())).unsigned_abs();
    let dy = (i128::from(b.y.to_raw()) - i128::from(a.y.to_raw())).unsigned_abs();
    dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))
}

fn round_div_half_away_i128(num: i128, den: u128) -> i128 {
    if den == 0 || num == 0 {
        return 0;
    }
    let a = num.unsigned_abs();
    let mut q = a / den;
    let r = a % den;
    if r.saturating_mul(2) >= den {
        q = q.saturating_add(1);
    }
    let mag = i128::try_from(q).unwrap_or(i128::MAX);
    if num < 0 { -mag } else { mag }
}

fn clamp_i128_to_fixed(v: i128) -> Fixed {
    let clamped = v.clamp(i128::from(i32::MIN), i128::from(i32::MAX));
    Fixed::from_raw(i32::try_from(clamped).unwrap_or(0))
}

fn valid_entity_id_bounds(id: EntityId) -> bool {
    usize::try_from(id.slot()).is_ok_and(|s| s < MAX_ENTITY_SLOTS) && id.generation() >= 1
}

/// Computes exact minimum flight duration in ticks (`max(1, ceil(horiz_dist / speed_per_tick))`).
pub fn compute_projectile_flight_ticks(
    launch_xy: FixedVec2,
    target_xy: FixedVec2,
    weapon_speed_per_tick: Fixed,
) -> u32 {
    if weapon_speed_per_tick <= Fixed::ZERO {
        return 1;
    }
    let dist_sq = horiz_dist_sq_u128(launch_xy, target_xy);
    let r = isqrt_u128(dist_sq);
    let ceil_dist = if r.saturating_mul(r) < dist_sq {
        r.saturating_add(1)
    } else {
        r
    };
    let speed_raw = u128::try_from(weapon_speed_per_tick.to_raw())
        .unwrap_or(1)
        .max(1);
    let ticks = ceil_dist.div_ceil(speed_raw).max(1);
    u32::try_from(ticks).unwrap_or(u32::MAX)
}

/// Computes parabolic arc apex height (`max(PROJECTILE_MIN_ARC_PEAK, horiz_dist * 0.15)`).
pub fn compute_projectile_arc_peak(launch_xy: FixedVec2, target_xy: FixedVec2) -> Fixed {
    let r = isqrt_u128(horiz_dist_sq_u128(launch_xy, target_xy));
    let ratio = u128::try_from(PROJECTILE_ARC_RATIO_RAW).unwrap_or(0);
    let scaled = r.saturating_mul(ratio).saturating_add(32_768) / 65_536;
    let peak_raw = i32::try_from(scaled)
        .unwrap_or(i32::MAX)
        .max(PROJECTILE_MIN_ARC_PEAK_RAW);
    Fixed::from_raw(peak_raw)
}

/// Samples a dumb projectile's deterministic 3D parabolic position at `elapsed_ticks`.
pub fn sample_projectile_position(
    launch: SimPoint3,
    target: SimPoint3,
    arc_peak: Fixed,
    elapsed_ticks: u32,
    flight_ticks: u32,
) -> SimPoint3 {
    if flight_ticks == 0 || elapsed_ticks >= flight_ticks {
        return target;
    }
    if elapsed_ticks == 0 {
        return launch;
    }
    let k = i128::from(elapsed_ticks);
    let n = i128::from(flight_ticks);
    let n_u = u128::from(flight_ticks);
    let lerp_i32 = |a: i32, b: i32| -> Fixed {
        let delta = i128::from(b) - i128::from(a);
        clamp_i128_to_fixed(i128::from(a) + round_div_half_away_i128(delta * k, n_u))
    };
    let n_sq = n_u.saturating_mul(n_u);
    let z_bump =
        round_div_half_away_i128(4_i128 * k * (n - k) * i128::from(arc_peak.to_raw()), n_sq);
    let x = lerp_i32(launch.xy.x.to_raw(), target.xy.x.to_raw());
    let y = lerp_i32(launch.xy.y.to_raw(), target.xy.y.to_raw());
    let z_base = lerp_i32(launch.z.to_raw(), target.z.to_raw());
    let z = clamp_i128_to_fixed(i128::from(z_base.to_raw()) + z_bump);
    SimPoint3::new(FixedVec2::new(x, y), z)
}

/// Exact widened `u128` 3D bounding-sphere inclusion check (`FROM_BOUNDINGSPHERE_3D`).
pub fn is_within_splash_sphere_3d(
    detonation: SimPoint3,
    splash_radius: Fixed,
    target_pos: SimPoint3,
    target_z_delta_to_center: Fixed,
    target_bounding_sphere_radius: Fixed,
) -> bool {
    if splash_radius <= Fixed::ZERO {
        return false;
    }
    let dx = (i128::from(target_pos.xy.x.to_raw()) - i128::from(detonation.xy.x.to_raw()))
        .unsigned_abs();
    let dy = (i128::from(target_pos.xy.y.to_raw()) - i128::from(detonation.xy.y.to_raw()))
        .unsigned_abs();
    let center_z =
        i128::from(target_pos.z.to_raw()) + i128::from(target_z_delta_to_center.to_raw());
    let dz = (center_z - i128::from(detonation.z.to_raw())).unsigned_abs();
    let dist_sq = dx
        .saturating_mul(dx)
        .saturating_add(dy.saturating_mul(dy))
        .saturating_add(dz.saturating_mul(dz));
    let sr = u128::try_from(splash_radius.to_raw()).unwrap_or(0);
    let tr = u128::try_from(target_bounding_sphere_radius.max(Fixed::ZERO).to_raw()).unwrap_or(0);
    let sum = sr.saturating_add(tr);
    dist_sq <= sum.saturating_mul(sum)
}

fn validate_world_combat_sync(
    arena: &EntityArena,
    components: &EntityColumns,
    partition: &PartitionGrid,
) -> Result<(), ProjectileError> {
    if components.slot_count() != arena.slot_count() || partition.len() != arena.live_count() {
        return Err(ProjectileError::Desynchronized);
    }
    for id in arena.iter_alive() {
        let transform = components
            .transform(arena, id)
            .ok_or(ProjectileError::Desynchronized)?;
        if components.health(arena, id).is_none() {
            return Err(ProjectileError::Desynchronized);
        }
        if partition.cell_of(id) != Some(partition_cell_of(transform.position())) {
            return Err(ProjectileError::Desynchronized);
        }
    }
    Ok(())
}

fn collect_delivery_hits<F>(
    params: &WeaponDeliveryParams,
    arena: &EntityArena,
    components: &EntityColumns,
    partition: &PartitionGrid,
    target_meta: &mut F,
) -> Result<Vec<(EntityId, DamageInput)>, ProjectileError>
where
    F: FnMut(EntityId) -> DamageTargetMeta,
{
    if params.attacker_mods.veterancy_level > 3
        || params.max_target_bounding_radius < Fixed::ZERO
        || params.source.is_some_and(|id| !valid_entity_id_bounds(id))
        || params
            .primary_target
            .is_some_and(|id| !valid_entity_id_bounds(id))
    {
        return Err(ProjectileError::InvalidParameter);
    }

    let profile = params.weapon.profile();
    let make_input = |meta: DamageTargetMeta| DamageInput {
        damage_type: profile.damage_type,
        base_damage: profile.damage,
        target_kind: meta.kind,
        target_under_construction: meta.under_construction,
        veterancy_level: params.attacker_mods.veterancy_level,
        target_has_hazmat: meta.has_hazmat,
        target_has_composite: meta.has_composite,
        attacker_has_type_bonus: params.attacker_mods.has_type_bonus,
        cohesion_squad_active: meta.cohesion_squad_active,
        cohesion_iron_active: meta.cohesion_iron_active,
    };

    if profile.damage_radius <= Fixed::ZERO {
        if let Some(tid) = params.primary_target
            && arena.is_alive(tid)
        {
            let meta = target_meta(tid);
            if meta.bounding_sphere_radius < Fixed::ZERO
                || meta.bounding_sphere_radius > params.max_target_bounding_radius
            {
                return Err(ProjectileError::InvalidParameter);
            }
            return Ok(vec![(tid, make_input(meta))]);
        }
        return Ok(Vec::new());
    }

    let reach_raw = i64::from(profile.damage_radius.to_raw())
        .saturating_add(i64::from(params.max_target_bounding_radius.to_raw()));
    let cell_size = i64::from(PARTITION_CELL_SIZE_RAW);
    let min_cell_i = i64::from(MIN_PARTITION_CELL);
    let max_cell_i = i64::from(MAX_PARTITION_CELL);
    let det_x = i64::from(params.detonation.xy.x.to_raw());
    let det_y = i64::from(params.detonation.xy.y.to_raw());
    let min_x = i32::try_from(
        (det_x - reach_raw)
            .div_euclid(cell_size)
            .clamp(min_cell_i, max_cell_i),
    )
    .unwrap_or(MIN_PARTITION_CELL);
    let max_x = i32::try_from(
        (det_x + reach_raw)
            .div_euclid(cell_size)
            .clamp(min_cell_i, max_cell_i),
    )
    .unwrap_or(MAX_PARTITION_CELL);
    let min_y = i32::try_from(
        (det_y - reach_raw)
            .div_euclid(cell_size)
            .clamp(min_cell_i, max_cell_i),
    )
    .unwrap_or(MIN_PARTITION_CELL);
    let max_y = i32::try_from(
        (det_y + reach_raw)
            .div_euclid(cell_size)
            .clamp(min_cell_i, max_cell_i),
    )
    .unwrap_or(MAX_PARTITION_CELL);

    let candidates = partition.query_cells(
        PartitionCell { x: min_x, y: min_y },
        PartitionCell { x: max_x, y: max_y },
    );
    let mut planned = Vec::new();
    for cand_id in candidates {
        if params.source == Some(cand_id) && params.primary_target != Some(cand_id) {
            continue;
        }
        let transform = components
            .transform(arena, cand_id)
            .ok_or(ProjectileError::Desynchronized)?;
        let meta = target_meta(cand_id);
        if meta.bounding_sphere_radius < Fixed::ZERO
            || meta.bounding_sphere_radius > params.max_target_bounding_radius
        {
            return Err(ProjectileError::InvalidParameter);
        }
        let target_pos = SimPoint3::new(transform.position(), transform.altitude());
        if is_within_splash_sphere_3d(
            params.detonation,
            profile.damage_radius,
            target_pos,
            meta.z_delta_to_center,
            meta.bounding_sphere_radius,
        ) {
            planned.push((cand_id, make_input(meta)));
        }
    }
    Ok(planned)
}

/// Resolves and applies weapon damage with atomic mutation-free preflight.
pub fn deliver_weapon_damage<F>(
    params: &WeaponDeliveryParams,
    arena: &EntityArena,
    components: &mut EntityColumns,
    partition: &PartitionGrid,
    ctx: &CombatContext<'_>,
    mut target_meta: F,
) -> Result<DeliveryReport, ProjectileError>
where
    F: FnMut(EntityId) -> DamageTargetMeta,
{
    validate_world_combat_sync(arena, components, partition)?;
    let planned = collect_delivery_hits(params, arena, components, partition, &mut target_meta)?;
    let mut hits = Vec::with_capacity(planned.len());
    for (tid, input) in planned {
        let outcome = components
            .apply_damage(arena, tid, &input, ctx.armor_table, ctx.rules, ctx.tick)
            .map_err(|_| ProjectileError::Desynchronized)?;
        hits.push(DamageHitRecord {
            target: tid,
            outcome,
        });
    }
    Ok(DeliveryReport { hits })
}

/// Dispatches a weapon shot as immediate hitscan delivery or a spawned dumb projectile.
pub fn fire_weapon_shot<F>(
    params: &FireShotParams,
    arena: &EntityArena,
    components: &mut EntityColumns,
    partition: &PartitionGrid,
    projectiles: &mut ProjectileStore,
    ctx: &CombatContext<'_>,
    target_meta: F,
) -> Result<FireShotOutcome, ProjectileError>
where
    F: FnMut(EntityId) -> DamageTargetMeta,
{
    if params.weapon.profile().projectile.is_none() {
        let delivery = WeaponDeliveryParams {
            weapon: params.weapon,
            source: params.source,
            primary_target: params.primary_target,
            detonation: params.target,
            attacker_mods: params.attacker_mods,
            max_target_bounding_radius: params.max_target_bounding_radius,
        };
        let report =
            deliver_weapon_damage(&delivery, arena, components, partition, ctx, target_meta)?;
        Ok(FireShotOutcome::Hitscan(report))
    } else {
        let spawn = ProjectileSpawnParams {
            weapon: params.weapon,
            source: params.source,
            primary_target: params.primary_target,
            launch: params.launch,
            target: params.target,
            attacker_mods: params.attacker_mods,
        };
        let id = projectiles.spawn(&spawn)?;
        Ok(FireShotOutcome::Projectile(id))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveProjectile {
    id: ProjectileId,
    weapon: WeaponKind,
    kind: ProjectileKind,
    source: Option<EntityId>,
    primary_target: Option<EntityId>,
    launch: SimPoint3,
    target: SimPoint3,
    arc_peak: Fixed,
    elapsed_ticks: u32,
    flight_ticks: u32,
    attacker_mods: AttackerModifiers,
}

impl ActiveProjectile {
    pub const fn id(&self) -> ProjectileId {
        self.id
    }

    pub const fn weapon(&self) -> WeaponKind {
        self.weapon
    }

    pub const fn kind(&self) -> ProjectileKind {
        self.kind
    }

    pub const fn source(&self) -> Option<EntityId> {
        self.source
    }

    pub const fn primary_target(&self) -> Option<EntityId> {
        self.primary_target
    }

    pub const fn launch(&self) -> SimPoint3 {
        self.launch
    }

    pub const fn target(&self) -> SimPoint3 {
        self.target
    }

    pub const fn arc_peak(&self) -> Fixed {
        self.arc_peak
    }

    pub const fn elapsed_ticks(&self) -> u32 {
        self.elapsed_ticks
    }

    pub const fn flight_ticks(&self) -> u32 {
        self.flight_ticks
    }

    pub const fn attacker_mods(&self) -> AttackerModifiers {
        self.attacker_mods
    }

    pub fn position(&self) -> SimPoint3 {
        sample_projectile_position(
            self.launch,
            self.target,
            self.arc_peak,
            self.elapsed_ticks,
            self.flight_ticks,
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectilePoint3Snapshot {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectileEntityIdSnapshot {
    pub slot: u32,
    pub generation: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActiveProjectileSnapshot {
    pub id: u64,
    pub weapon_code: u8,
    pub kind_code: u8,
    pub source: Option<ProjectileEntityIdSnapshot>,
    pub primary_target: Option<ProjectileEntityIdSnapshot>,
    pub launch: ProjectilePoint3Snapshot,
    pub target: ProjectilePoint3Snapshot,
    pub arc_peak: i32,
    pub elapsed_ticks: u32,
    pub flight_ticks: u32,
    pub veterancy_level: u8,
    pub has_type_bonus: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectileStoreSnapshot {
    pub format_version: u32,
    pub next_id: u64,
    pub projectiles: Vec<ActiveProjectileSnapshot>,
}

/// Sorted store of active in-flight dumb projectiles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectileStore {
    next_id: u64,
    projectiles: Vec<ActiveProjectile>,
}

impl Default for ProjectileStore {
    fn default() -> Self {
        Self::new()
    }
}

impl ProjectileStore {
    pub const fn new() -> Self {
        Self {
            next_id: 1,
            projectiles: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.projectiles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.projectiles.is_empty()
    }

    pub const fn next_id(&self) -> u64 {
        self.next_id
    }

    pub fn projectiles(&self) -> &[ActiveProjectile] {
        &self.projectiles
    }

    pub fn get(&self, id: ProjectileId) -> Option<&ActiveProjectile> {
        self.projectiles
            .binary_search_by_key(&id, |p| p.id)
            .ok()
            .and_then(|i| self.projectiles.get(i))
    }

    pub fn spawn(
        &mut self,
        params: &ProjectileSpawnParams,
    ) -> Result<ProjectileId, ProjectileError> {
        let Some(kind) = params.weapon.profile().projectile else {
            return Err(ProjectileError::NotAProjectileWeapon);
        };
        if self.projectiles.len() >= MAX_ACTIVE_PROJECTILES {
            return Err(ProjectileError::CapacityExceeded);
        }
        let Some(new_next_id) = self.next_id.checked_add(1) else {
            return Err(ProjectileError::IdExhausted);
        };
        if params.attacker_mods.veterancy_level > 3
            || params.source.is_some_and(|id| !valid_entity_id_bounds(id))
            || params
                .primary_target
                .is_some_and(|id| !valid_entity_id_bounds(id))
        {
            return Err(ProjectileError::InvalidParameter);
        }
        let flight_ticks = compute_projectile_flight_ticks(
            params.launch.xy,
            params.target.xy,
            params.weapon.profile().weapon_speed_per_tick,
        );
        let arc_peak = compute_projectile_arc_peak(params.launch.xy, params.target.xy);
        let id = ProjectileId(self.next_id);
        self.next_id = new_next_id;
        self.projectiles.push(ActiveProjectile {
            id,
            weapon: params.weapon,
            kind,
            source: params.source,
            primary_target: params.primary_target,
            launch: params.launch,
            target: params.target,
            arc_peak,
            elapsed_ticks: 0,
            flight_ticks,
            attacker_mods: params.attacker_mods,
        });
        Ok(id)
    }

    /// Advances all projectiles by one tick and detonates impacts with atomic preflight.
    pub fn advance_all<F>(
        &mut self,
        arena: &EntityArena,
        components: &mut EntityColumns,
        partition: &PartitionGrid,
        ctx: &CombatContext<'_>,
        max_target_bounding_radius: Fixed,
        mut target_meta: F,
    ) -> Result<ProjectileTickReport, ProjectileError>
    where
        F: FnMut(EntityId) -> DamageTargetMeta,
    {
        if max_target_bounding_radius < Fixed::ZERO {
            return Err(ProjectileError::InvalidParameter);
        }
        if self.projectiles.is_empty() {
            return Ok(ProjectileTickReport {
                advanced_in_flight: 0,
                detonations: Vec::new(),
            });
        }
        validate_world_combat_sync(arena, components, partition)?;

        let mut plans = Vec::new();
        for (idx, p) in self.projectiles.iter().enumerate() {
            let next_elapsed = p.elapsed_ticks.saturating_add(1);
            if next_elapsed >= p.flight_ticks {
                let params = WeaponDeliveryParams {
                    weapon: p.weapon,
                    source: p.source,
                    primary_target: p.primary_target,
                    detonation: p.target,
                    attacker_mods: p.attacker_mods,
                    max_target_bounding_radius,
                };
                let planned_hits =
                    collect_delivery_hits(&params, arena, components, partition, &mut target_meta)?;
                plans.push((idx, planned_hits));
            }
        }

        let mut detonations = Vec::with_capacity(plans.len());
        for (idx, planned) in plans {
            let p = self
                .projectiles
                .get(idx)
                .ok_or(ProjectileError::Desynchronized)?;
            let mut hits = Vec::with_capacity(planned.len());
            for (tid, input) in planned {
                let outcome = components
                    .apply_damage(arena, tid, &input, ctx.armor_table, ctx.rules, ctx.tick)
                    .map_err(|_| ProjectileError::Desynchronized)?;
                hits.push(DamageHitRecord {
                    target: tid,
                    outcome,
                });
            }
            detonations.push(ProjectileDetonation {
                projectile_id: p.id,
                weapon: p.weapon,
                kind: p.kind,
                impact: p.target,
                hits,
            });
        }

        let mut advanced_in_flight = 0_u32;
        self.projectiles.retain_mut(|p| {
            let next_elapsed = p.elapsed_ticks.saturating_add(1);
            if next_elapsed >= p.flight_ticks {
                false
            } else {
                p.elapsed_ticks = next_elapsed;
                advanced_in_flight = advanced_in_flight.saturating_add(1);
                true
            }
        });

        Ok(ProjectileTickReport {
            advanced_in_flight,
            detonations,
        })
    }

    pub fn to_snapshot(&self) -> ProjectileStoreSnapshot {
        ProjectileStoreSnapshot {
            format_version: PROJECTILE_STORE_SNAPSHOT_FORMAT_VERSION,
            next_id: self.next_id,
            projectiles: self
                .projectiles
                .iter()
                .map(|p| ActiveProjectileSnapshot {
                    id: p.id.raw(),
                    weapon_code: p.weapon.code(),
                    kind_code: p.kind.code(),
                    source: p.source.map(entity_id_to_snap),
                    primary_target: p.primary_target.map(entity_id_to_snap),
                    launch: point3_to_snap(p.launch),
                    target: point3_to_snap(p.target),
                    arc_peak: p.arc_peak.to_raw(),
                    elapsed_ticks: p.elapsed_ticks,
                    flight_ticks: p.flight_ticks,
                    veterancy_level: p.attacker_mods.veterancy_level,
                    has_type_bonus: p.attacker_mods.has_type_bonus,
                })
                .collect(),
        }
    }

    pub fn from_snapshot(snap: &ProjectileStoreSnapshot) -> Result<Self, ProjectileError> {
        if snap.format_version != PROJECTILE_STORE_SNAPSHOT_FORMAT_VERSION
            || snap.next_id < 1
            || snap.projectiles.len() > MAX_ACTIVE_PROJECTILES
        {
            return Err(ProjectileError::InvalidSnapshot);
        }
        let mut projectiles = Vec::with_capacity(snap.projectiles.len());
        let mut prev_id: Option<u64> = None;
        for ps in &snap.projectiles {
            if ps.id < 1 || ps.id >= snap.next_id || prev_id.is_some_and(|prev| ps.id <= prev) {
                return Err(ProjectileError::InvalidSnapshot);
            }
            prev_id = Some(ps.id);
            let weapon =
                WeaponKind::from_code(ps.weapon_code).ok_or(ProjectileError::InvalidSnapshot)?;
            let kind =
                ProjectileKind::from_code(ps.kind_code).ok_or(ProjectileError::InvalidSnapshot)?;
            if weapon.profile().projectile != Some(kind) || ps.veterancy_level > 3 {
                return Err(ProjectileError::InvalidSnapshot);
            }
            let source = parse_optional_entity_id(ps.source.as_ref())?;
            let primary_target = parse_optional_entity_id(ps.primary_target.as_ref())?;
            let launch = snap_to_point3(&ps.launch);
            let target = snap_to_point3(&ps.target);
            let expected_flight = compute_projectile_flight_ticks(
                launch.xy,
                target.xy,
                weapon.profile().weapon_speed_per_tick,
            );
            let expected_arc = compute_projectile_arc_peak(launch.xy, target.xy).to_raw();
            if ps.flight_ticks != expected_flight
                || ps.elapsed_ticks >= ps.flight_ticks
                || ps.arc_peak != expected_arc
            {
                return Err(ProjectileError::InvalidSnapshot);
            }
            projectiles.push(ActiveProjectile {
                id: ProjectileId(ps.id),
                weapon,
                kind,
                source,
                primary_target,
                launch,
                target,
                arc_peak: Fixed::from_raw(ps.arc_peak),
                elapsed_ticks: ps.elapsed_ticks,
                flight_ticks: ps.flight_ticks,
                attacker_mods: AttackerModifiers {
                    veterancy_level: ps.veterancy_level,
                    has_type_bonus: ps.has_type_bonus,
                },
            });
        }
        Ok(Self {
            next_id: snap.next_id,
            projectiles,
        })
    }

    pub fn write_canonical(&self, w: &mut CanonicalWriter) {
        w.write_u64(self.next_id);
        w.write_u32(u32::try_from(self.projectiles.len()).unwrap_or(u32::MAX));
        for p in &self.projectiles {
            w.write_u64(p.id.raw());
            w.write_u8(p.weapon.code());
            w.write_u8(p.kind.code());
            for opt_id in [p.source, p.primary_target] {
                match opt_id {
                    None => w.write_bool(false),
                    Some(id) => {
                        w.write_bool(true);
                        w.write_u32(id.slot());
                        w.write_u32(id.generation());
                    }
                }
            }
            w.write_i32(p.launch.xy.x.to_raw());
            w.write_i32(p.launch.xy.y.to_raw());
            w.write_i32(p.launch.z.to_raw());
            w.write_i32(p.target.xy.x.to_raw());
            w.write_i32(p.target.xy.y.to_raw());
            w.write_i32(p.target.z.to_raw());
            w.write_i32(p.arc_peak.to_raw());
            w.write_u32(p.elapsed_ticks);
            w.write_u32(p.flight_ticks);
            w.write_u8(p.attacker_mods.veterancy_level);
            w.write_bool(p.attacker_mods.has_type_bonus);
        }
    }
}

fn entity_id_to_snap(id: EntityId) -> ProjectileEntityIdSnapshot {
    ProjectileEntityIdSnapshot {
        slot: id.slot(),
        generation: id.generation(),
    }
}

fn parse_optional_entity_id(
    opt: Option<&ProjectileEntityIdSnapshot>,
) -> Result<Option<EntityId>, ProjectileError> {
    let Some(e) = opt else {
        return Ok(None);
    };
    let id = EntityId::new(e.slot, e.generation);
    if !valid_entity_id_bounds(id) {
        return Err(ProjectileError::InvalidSnapshot);
    }
    Ok(Some(id))
}

fn point3_to_snap(p: SimPoint3) -> ProjectilePoint3Snapshot {
    ProjectilePoint3Snapshot {
        x: p.xy.x.to_raw(),
        y: p.xy.y.to_raw(),
        z: p.z.to_raw(),
    }
}

fn snap_to_point3(p: &ProjectilePoint3Snapshot) -> SimPoint3 {
    SimPoint3::new(
        FixedVec2::new(Fixed::from_raw(p.x), Fixed::from_raw(p.y)),
        Fixed::from_raw(p.z),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::{ArmorId, DamageableState, default_armor_table, default_damage_rules};
    use crate::components::EntityTransform;
    use lc_math::Angle;

    fn pt(x_raw: i32, y_raw: i32, z_raw: i32) -> SimPoint3 {
        SimPoint3::new(
            FixedVec2::new(Fixed::from_raw(x_raw), Fixed::from_raw(y_raw)),
            Fixed::from_raw(z_raw),
        )
    }

    fn spawn_unit(
        arena: &mut EntityArena,
        components: &mut EntityColumns,
        partition: &mut PartitionGrid,
        pos: SimPoint3,
        owner: u32,
        hp: i32,
        armor: ArmorId,
    ) -> Result<EntityId, String> {
        let health = DamageableState::new(Fixed::from_int(hp), Fixed::from_int(hp), armor)
            .map_err(|e| e.to_string())?;
        let transform = EntityTransform::new(pos.xy, pos.z, Angle::ZERO);
        let id = components
            .spawn(arena, transform, owner, 1, health)
            .map_err(|e| e.to_string())?;
        partition.insert(id, pos.xy).map_err(|e| e.to_string())?;
        Ok(id)
    }

    #[test]
    fn flight_ticks_and_arc_peak_exact_fixtures() {
        let origin = FixedVec2::ZERO;
        // Zero distance always returns at least 1 tick and minimum arc peak.
        assert_eq!(
            compute_projectile_flight_ticks(
                origin,
                origin,
                WeaponKind::WepCoalitionCannon
                    .profile()
                    .weapon_speed_per_tick
            ),
            1
        );
        assert_eq!(
            compute_projectile_arc_peak(origin, origin).to_raw(),
            786_432
        );
        // Zero and negative speed return 1.
        assert_eq!(
            compute_projectile_flight_ticks(
                origin,
                FixedVec2::new(Fixed::from_int(100), Fixed::ZERO),
                Fixed::ZERO
            ),
            1
        );
        assert_eq!(
            compute_projectile_flight_ticks(
                origin,
                FixedVec2::new(Fixed::from_int(100), Fixed::ZERO),
                Fixed::from_raw(-10)
            ),
            1
        );
        // WepCoalitionCannon (TankShell): speed 917_504 (14u/tick), 42u -> exact 3 ticks.
        let tank_speed = WeaponKind::WepCoalitionCannon
            .profile()
            .weapon_speed_per_tick;
        let forty_two = FixedVec2::new(Fixed::from_raw(2_752_512), Fixed::ZERO);
        assert_eq!(
            compute_projectile_flight_ticks(origin, forty_two, tank_speed),
            3
        );
        assert_eq!(
            compute_projectile_arc_peak(origin, forty_two).to_raw(),
            786_432
        );
        // isqrt ceiling boundary: dx = 917_504, dy = 0 -> 1 tick; dy = 1 -> 2 ticks.
        assert_eq!(
            compute_projectile_flight_ticks(
                origin,
                FixedVec2::new(Fixed::from_raw(917_504), Fixed::ZERO),
                tank_speed
            ),
            1
        );
        assert_eq!(
            compute_projectile_flight_ticks(
                origin,
                FixedVec2::new(Fixed::from_raw(917_504), Fixed::from_raw(1)),
                tank_speed
            ),
            2
        );
        // Large distance 100u: arc_peak = 100 * 9_830 = 983_000.
        let hundred = FixedVec2::new(Fixed::from_raw(6_553_600), Fixed::ZERO);
        assert_eq!(
            compute_projectile_arc_peak(origin, hundred).to_raw(),
            983_000
        );
        // All remaining projectile kinds.
        let missile_small_speed = WeaponKind::WepCoalitionAt.profile().weapon_speed_per_tick;
        assert_eq!(
            compute_projectile_flight_ticks(
                origin,
                FixedVec2::new(Fixed::from_raw(1_310_720), Fixed::ZERO),
                missile_small_speed
            ),
            2
        );
        assert_eq!(
            compute_projectile_flight_ticks(
                origin,
                FixedVec2::new(Fixed::from_raw(1_310_721), Fixed::ZERO),
                missile_small_speed
            ),
            3
        );
        let missile_heavy_speed = WeaponKind::WepCoalitionTomahawk
            .profile()
            .weapon_speed_per_tick;
        assert_eq!(
            compute_projectile_flight_ticks(origin, hundred, missile_heavy_speed),
            12
        );
        let bomb_speed = WeaponKind::WepCoalitionBomb.profile().weapon_speed_per_tick;
        assert_eq!(
            compute_projectile_flight_ticks(origin, hundred, bomb_speed),
            11
        );
    }

    #[test]
    fn parabolic_arc_symmetry_endpoints_and_overflow_safety() {
        let launch = pt(0, 0, 0);
        let target = pt(2_752_512, 0, 0);
        let peak = Fixed::from_raw(786_432);
        assert_eq!(
            sample_projectile_position(launch, target, peak, 0, 3),
            launch
        );
        assert_eq!(
            sample_projectile_position(launch, target, peak, 1, 3),
            pt(917_504, 0, 699_051)
        );
        assert_eq!(
            sample_projectile_position(launch, target, peak, 2, 3),
            pt(1_835_008, 0, 699_051)
        );
        assert_eq!(
            sample_projectile_position(launch, target, peak, 3, 3),
            target
        );
        assert_eq!(
            sample_projectile_position(launch, target, peak, 9, 3),
            target
        );
        assert_eq!(
            sample_projectile_position(launch, target, peak, 0, 0),
            target
        );

        // Even flight_ticks hits exact mid_z + arc_peak at midpoint and stays symmetric.
        let a = pt(-65_536, 131_072, 65_536);
        let b = pt(65_536, -131_072, 196_608);
        let mid = sample_projectile_position(a, b, peak, 2, 4);
        assert_eq!(mid, pt(0, 0, 131_072 + 786_432));
        let p1 = sample_projectile_position(a, b, peak, 1, 4);
        let p3 = sample_projectile_position(a, b, peak, 3, 4);
        // Parabolic bump (3/4 * 12 = 9.0 = 589_824) is symmetric around midpoint;
        // base z lerps linearly from 1.0 (65_536) to 3.0 (196_608).
        assert_eq!(p1.z.to_raw(), 98_304 + 589_824);
        assert_eq!(p3.z.to_raw(), 163_840 + 589_824);
        assert_eq!(p1.z.to_raw() - 98_304, p3.z.to_raw() - 163_840);
        let flat_a = pt(-65_536, 131_072, 131_072);
        let flat_b = pt(65_536, -131_072, 131_072);
        assert_eq!(
            sample_projectile_position(flat_a, flat_b, peak, 1, 4).z,
            sample_projectile_position(flat_a, flat_b, peak, 3, 4).z
        );

        // Extreme coordinate bounds and u32::MAX flight_ticks remain panic-free.
        // At k = u32::MAX / 2 = 2^31 - 1, z_base = -2^31 + (2^31 - 1) = -1,
        // and parabolic bump rounds to 2^31 - 1 = i32::MAX, so z = i32::MAX - 1.
        let lo = pt(i32::MIN, i32::MIN, i32::MIN);
        let hi = pt(i32::MAX, i32::MAX, i32::MAX);
        let extreme_mid =
            sample_projectile_position(lo, hi, Fixed::from_raw(i32::MAX), u32::MAX / 2, u32::MAX);
        assert_eq!(extreme_mid.z.to_raw(), 2_147_483_646);
    }

    #[test]
    fn splash_sphere_3d_exact_boundary_and_z_center_offset() {
        let det = pt(0, 0, 0);
        // Exact boundary: distance 10, splash 6, target radius 4 => sum 10.
        assert!(is_within_splash_sphere_3d(
            det,
            Fixed::from_raw(6),
            pt(10, 0, 0),
            Fixed::ZERO,
            Fixed::from_raw(4)
        ));
        assert!(!is_within_splash_sphere_3d(
            det,
            Fixed::from_raw(6),
            pt(11, 0, 0),
            Fixed::ZERO,
            Fixed::from_raw(4)
        ));
        // z_delta_to_center shifts effective target center vertically into/out of sphere.
        assert!(is_within_splash_sphere_3d(
            det,
            Fixed::from_raw(10),
            pt(0, 0, 20),
            Fixed::from_raw(-10),
            Fixed::ZERO
        ));
        assert!(!is_within_splash_sphere_3d(
            det,
            Fixed::from_raw(10),
            pt(0, 0, 20),
            Fixed::from_raw(1),
            Fixed::ZERO
        ));
        // Negative bounding sphere radius clamps to 0; non-positive splash always false.
        assert!(!is_within_splash_sphere_3d(
            det,
            Fixed::from_raw(5),
            pt(6, 0, 0),
            Fixed::ZERO,
            Fixed::from_raw(-100)
        ));
        assert!(!is_within_splash_sphere_3d(
            det,
            Fixed::ZERO,
            det,
            Fixed::ZERO,
            Fixed::from_raw(100)
        ));
        assert!(!is_within_splash_sphere_3d(
            det,
            Fixed::from_raw(-5),
            det,
            Fixed::ZERO,
            Fixed::from_raw(100)
        ));
        // Extreme coordinates do not overflow u128.
        assert!(!is_within_splash_sphere_3d(
            pt(i32::MIN, i32::MIN, i32::MIN),
            Fixed::from_raw(i32::MAX),
            pt(i32::MAX, i32::MAX, i32::MAX),
            Fixed::from_raw(i32::MAX),
            Fixed::from_raw(i32::MAX)
        ));
    }

    #[test]
    fn deliver_weapon_damage_hitscan_single_target_and_aoe_self_exclusion() -> Result<(), String> {
        let armor_table = default_armor_table();
        let rules = default_damage_rules();
        let ctx = CombatContext {
            armor_table: &armor_table,
            rules: &rules,
            tick: 12,
        };
        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let mut partition = PartitionGrid::new();
        let shooter = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            pt(0, 0, 0),
            0,
            500,
            ArmorId::ArmorDefault,
        )?;
        let enemy = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            pt(65_536 * 10, 0, 0),
            1,
            500,
            ArmorId::ArmorInfantry,
        )?;
        let ally = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            pt(65_536 * 12, 0, 0),
            0,
            500,
            ArmorId::ArmorVehicleHeavy,
        )?;
        let outside = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            pt(65_536 * 100, 0, 0),
            2,
            500,
            ArmorId::ArmorDefault,
        )?;

        // Single-target sniper hits only primary_target (and respects under_construction guard).
        let sniper_uc = WeaponDeliveryParams {
            weapon: WeaponKind::WepCoalitionSniper,
            source: Some(shooter),
            primary_target: Some(enemy),
            detonation: pt(65_536 * 10, 0, 0),
            attacker_mods: AttackerModifiers::default(),
            max_target_bounding_radius: Fixed::ZERO,
        };
        let uc_report = deliver_weapon_damage(
            &sniper_uc,
            &arena,
            &mut components,
            &partition,
            &ctx,
            |_| DamageTargetMeta {
                kind: UnitKindClass::Structure,
                under_construction: true,
                ..DamageTargetMeta::default()
            },
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(uc_report.hits.len(), 1);
        assert_eq!(uc_report.hits[0].outcome.final_amount, Fixed::ZERO);
        assert_eq!(
            components
                .health(&arena, enemy)
                .map(DamageableState::current_hp),
            Some(Fixed::from_int(500))
        );

        let sniper_report = deliver_weapon_damage(
            &sniper_uc,
            &arena,
            &mut components,
            &partition,
            &ctx,
            |_| DamageTargetMeta {
                kind: UnitKindClass::Infantry,
                ..DamageTargetMeta::default()
            },
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(sniper_report.hits.len(), 1);
        assert_eq!(sniper_report.hits[0].target, enemy);
        // 160 * 131_072 = 20_971_520 (320 HP)
        assert_eq!(
            sniper_report.hits[0].outcome.final_amount.to_raw(),
            20_971_520
        );
        assert_eq!(
            components
                .health(&arena, enemy)
                .map(|h| h.current_hp().to_raw()),
            Some(11_796_480)
        );
        // AoE hitscan (WepInsurgentTrap, radius 56u, damage 240 Explosion) skips shooter self.
        let trap = WeaponDeliveryParams {
            weapon: WeaponKind::WepInsurgentTrap,
            source: Some(shooter),
            primary_target: None,
            detonation: pt(0, 0, 0),
            attacker_mods: AttackerModifiers::default(),
            max_target_bounding_radius: Fixed::ZERO,
        };
        let trap_report =
            deliver_weapon_damage(&trap, &arena, &mut components, &partition, &ctx, |_| {
                DamageTargetMeta::default()
            })
            .map_err(|e| e.to_string())?;
        let hit_ids: Vec<EntityId> = trap_report.hits.iter().map(|h| h.target).collect();
        assert_eq!(hit_ids, vec![enemy, ally]);
        assert_eq!(
            components
                .health(&arena, shooter)
                .map(DamageableState::current_hp),
            Some(Fixed::from_int(500))
        );
        assert_eq!(
            components
                .health(&arena, ally)
                .map(|h| h.current_hp().to_raw()),
            Some(500 * 65_536 - 11_796_480)
        );
        assert_eq!(
            components
                .health(&arena, outside)
                .map(DamageableState::current_hp),
            Some(Fixed::from_int(500))
        );

        // Explicit primary_target ignores self-exclusion.
        let self_primary = WeaponDeliveryParams {
            primary_target: Some(shooter),
            ..trap.clone()
        };
        let self_report = deliver_weapon_damage(
            &self_primary,
            &arena,
            &mut components,
            &partition,
            &ctx,
            |_| DamageTargetMeta::default(),
        )
        .map_err(|e| e.to_string())?;
        assert!(self_report.hits.iter().any(|h| h.target == shooter));
        assert_eq!(
            components
                .health(&arena, shooter)
                .map(|h| h.current_hp().to_raw()),
            Some(500 * 65_536 - 15_728_640)
        );

        // Atomic preflight: bad target_meta radius on second victim mutates nothing.
        let before = components.to_snapshot();
        let bad_meta =
            deliver_weapon_damage(&trap, &arena, &mut components, &partition, &ctx, |id| {
                DamageTargetMeta {
                    bounding_sphere_radius: if id == ally {
                        Fixed::from_int(1)
                    } else {
                        Fixed::ZERO
                    },
                    ..DamageTargetMeta::default()
                }
            });
        assert_eq!(bad_meta, Err(ProjectileError::InvalidParameter));
        assert_eq!(components.to_snapshot(), before);

        let neg_meta =
            deliver_weapon_damage(&trap, &arena, &mut components, &partition, &ctx, |_| {
                DamageTargetMeta {
                    bounding_sphere_radius: Fixed::from_raw(-1),
                    ..DamageTargetMeta::default()
                }
            });
        assert_eq!(neg_meta, Err(ProjectileError::InvalidParameter));
        assert_eq!(components.to_snapshot(), before);

        // Desynchronized partition fails closed with zero mutation.
        let mut bad_partition = partition.clone();
        bad_partition.remove(outside);
        assert_eq!(
            deliver_weapon_damage(&trap, &arena, &mut components, &bad_partition, &ctx, |_| {
                DamageTargetMeta::default()
            }),
            Err(ProjectileError::Desynchronized)
        );
        assert_eq!(components.to_snapshot(), before);
        Ok(())
    }

    #[test]
    fn projectile_store_spawn_flight_detonation_and_fire_shot_dispatch() -> Result<(), String> {
        let armor_table = default_armor_table();
        let rules = default_damage_rules();
        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let mut partition = PartitionGrid::new();
        let mut store = ProjectileStore::new();
        let shooter = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            pt(0, 0, 0),
            0,
            500,
            ArmorId::ArmorDefault,
        )?;
        let target = spawn_unit(
            &mut arena,
            &mut components,
            &mut partition,
            pt(2_752_512, 0, 0),
            1,
            500,
            ArmorId::ArmorVehicleHeavy,
        )?;
        let ctx = CombatContext {
            armor_table: &armor_table,
            rules: &rules,
            tick: 5,
        };

        // fire_weapon_shot dispatches hitscan immediately.
        let hitscan_out = fire_weapon_shot(
            &FireShotParams {
                weapon: WeaponKind::WepCoalitionRifle,
                source: Some(shooter),
                primary_target: Some(target),
                launch: pt(0, 0, 0),
                target: pt(2_752_512, 0, 0),
                attacker_mods: AttackerModifiers::default(),
                max_target_bounding_radius: Fixed::ZERO,
            },
            &arena,
            &mut components,
            &partition,
            &mut store,
            &ctx,
            |_| DamageTargetMeta::default(),
        )
        .map_err(|e| e.to_string())?;
        assert!(matches!(hitscan_out, FireShotOutcome::Hitscan(_)));
        assert!(store.is_empty());

        // fire_weapon_shot spawns all 4 dumb projectile kinds.
        let proj_weapons = [
            (WeaponKind::WepCoalitionCannon, ProjectileKind::TankShell),
            (WeaponKind::WepCoalitionAt, ProjectileKind::MissileSmall),
            (
                WeaponKind::WepCoalitionTomahawk,
                ProjectileKind::MissileHeavy,
            ),
            (WeaponKind::WepCoalitionBomb, ProjectileKind::Bomb),
        ];
        let mut spawned_ids = Vec::new();
        for (weapon, kind) in proj_weapons {
            let out = fire_weapon_shot(
                &FireShotParams {
                    weapon,
                    source: Some(shooter),
                    primary_target: Some(target),
                    launch: pt(0, 0, 0),
                    target: pt(2_752_512, 0, 0),
                    attacker_mods: AttackerModifiers::default(),
                    max_target_bounding_radius: Fixed::ZERO,
                },
                &arena,
                &mut components,
                &partition,
                &mut store,
                &ctx,
                |_| DamageTargetMeta::default(),
            )
            .map_err(|e| e.to_string())?;
            let FireShotOutcome::Projectile(pid) = out else {
                return Err("expected spawned projectile".to_string());
            };
            assert_eq!(store.get(pid).map(ActiveProjectile::kind), Some(kind));
            spawned_ids.push(pid);
        }
        assert_eq!(store.len(), 4);
        assert_eq!(store.next_id(), 5);
        assert_eq!(
            store
                .get(spawned_ids[0])
                .map(ActiveProjectile::flight_ticks),
            Some(3)
        );
        assert_eq!(
            store.get(spawned_ids[0]).map(ActiveProjectile::position),
            Some(pt(0, 0, 0))
        );

        // Despawn shooter mid-flight; cannon projectile still advances and detonates on tick 3.
        assert!(components.despawn(&mut arena, shooter));
        partition.remove(shooter);
        let r1 = store
            .advance_all(
                &arena,
                &mut components,
                &partition,
                &ctx,
                Fixed::ZERO,
                |_| DamageTargetMeta::default(),
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(r1.advanced_in_flight, 4);
        assert!(r1.detonations.is_empty());
        assert_eq!(
            store.get(spawned_ids[0]).map(ActiveProjectile::position),
            Some(pt(917_504, 0, 699_051))
        );
        let r2 = store
            .advance_all(
                &arena,
                &mut components,
                &partition,
                &ctx,
                Fixed::ZERO,
                |_| DamageTargetMeta::default(),
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(r2.advanced_in_flight, 4);
        assert!(r2.detonations.is_empty());
        let r3 = store
            .advance_all(
                &arena,
                &mut components,
                &partition,
                &ctx,
                Fixed::ZERO,
                |_| DamageTargetMeta::default(),
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(r3.detonations.len(), 1);
        assert_eq!(r3.detonations[0].projectile_id, spawned_ids[0]);
        assert_eq!(r3.detonations[0].hits.len(), 1);
        assert_eq!(r3.detonations[0].hits[0].target, target);
        assert_eq!(r3.advanced_in_flight, 3);
        assert!(store.get(spawned_ids[0]).is_none());

        // Error paths remain mutation-free.
        let before = store.to_snapshot();
        assert_eq!(
            store.spawn(&ProjectileSpawnParams {
                weapon: WeaponKind::WepCoalitionSniper,
                source: None,
                primary_target: None,
                launch: pt(0, 0, 0),
                target: pt(10, 0, 0),
                attacker_mods: AttackerModifiers::default(),
            }),
            Err(ProjectileError::NotAProjectileWeapon)
        );
        assert_eq!(
            store.spawn(&ProjectileSpawnParams {
                weapon: WeaponKind::WepCoalitionCannon,
                source: None,
                primary_target: None,
                launch: pt(0, 0, 0),
                target: pt(10, 0, 0),
                attacker_mods: AttackerModifiers {
                    veterancy_level: 4,
                    has_type_bonus: false,
                },
            }),
            Err(ProjectileError::InvalidParameter)
        );
        assert_eq!(
            store.spawn(&ProjectileSpawnParams {
                weapon: WeaponKind::WepCoalitionCannon,
                source: Some(EntityId::new(0, 0)),
                primary_target: None,
                launch: pt(0, 0, 0),
                target: pt(10, 0, 0),
                attacker_mods: AttackerModifiers::default(),
            }),
            Err(ProjectileError::InvalidParameter)
        );
        assert_eq!(store.to_snapshot(), before);

        // IdExhausted check at u64::MAX.
        let mut exhausted = ProjectileStore::from_snapshot(&ProjectileStoreSnapshot {
            format_version: PROJECTILE_STORE_SNAPSHOT_FORMAT_VERSION,
            next_id: u64::MAX,
            projectiles: Vec::new(),
        })
        .map_err(|e| e.to_string())?;
        assert_eq!(
            exhausted.spawn(&ProjectileSpawnParams {
                weapon: WeaponKind::WepCoalitionCannon,
                source: None,
                primary_target: None,
                launch: pt(0, 0, 0),
                target: pt(10, 0, 0),
                attacker_mods: AttackerModifiers::default(),
            }),
            Err(ProjectileError::IdExhausted)
        );
        assert_eq!(exhausted.next_id(), u64::MAX);
        assert!(exhausted.is_empty());

        // CapacityExceeded at MAX_ACTIVE_PROJECTILES.
        let mut full = ProjectileStore::new();
        for _ in 0..MAX_ACTIVE_PROJECTILES {
            let _ = full
                .spawn(&ProjectileSpawnParams {
                    weapon: WeaponKind::WepCoalitionCannon,
                    source: None,
                    primary_target: None,
                    launch: pt(0, 0, 0),
                    target: pt(2_752_512, 0, 0),
                    attacker_mods: AttackerModifiers::default(),
                })
                .map_err(|e| e.to_string())?;
        }
        let full_before = full.to_snapshot();
        assert_eq!(
            full.spawn(&ProjectileSpawnParams {
                weapon: WeaponKind::WepCoalitionCannon,
                source: None,
                primary_target: None,
                launch: pt(0, 0, 0),
                target: pt(2_752_512, 0, 0),
                attacker_mods: AttackerModifiers::default(),
            }),
            Err(ProjectileError::CapacityExceeded)
        );
        assert_eq!(full.to_snapshot(), full_before);
        Ok(())
    }

    #[test]
    fn projectile_store_snapshot_validation_and_canonical_bytes() -> Result<(), String> {
        let empty = ProjectileStore::new();
        let mut w_empty = CanonicalWriter::new();
        empty.write_canonical(&mut w_empty);
        assert_eq!(w_empty.as_slice(), &[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(ProjectileId::from_raw(0), None);
        assert_eq!(ProjectileId::from_raw(7).map(ProjectileId::raw), Some(7));

        let mut single = ProjectileStore::new();
        let id = single
            .spawn(&ProjectileSpawnParams {
                weapon: WeaponKind::WepCoalitionCannon,
                source: Some(EntityId::new(0, 1)),
                primary_target: None,
                launch: pt(0, 0, 0),
                target: pt(2_752_512, 0, 0),
                attacker_mods: AttackerModifiers {
                    veterancy_level: 2,
                    has_type_bonus: true,
                },
            })
            .map_err(|e| e.to_string())?;
        assert_eq!(id.raw(), 1);
        let mut w_single = CanonicalWriter::new();
        single.write_canonical(&mut w_single);
        let mut expected_single = vec![
            2, 0, 0, 0, 0, 0, 0, 0, // next_id 2
            1, 0, 0, 0, // len 1
            1, 0, 0, 0, 0, 0, 0, 0, // id 1
            5, // WepCoalitionCannon
            0, // TankShell
            1, 0, 0, 0, 0, 1, 0, 0, 0, // source Some(0:1)
            0, // primary_target None
        ];
        expected_single.extend_from_slice(&[0_u8; 12]); // launch (0,0,0)
        expected_single.extend_from_slice(&2_752_512_i32.to_le_bytes());
        expected_single.extend_from_slice(&[0_u8; 8]); // target y,z
        expected_single.extend_from_slice(&786_432_i32.to_le_bytes()); // arc_peak
        expected_single.extend_from_slice(&0_u32.to_le_bytes()); // elapsed
        expected_single.extend_from_slice(&3_u32.to_le_bytes()); // flight_ticks
        expected_single.push(2); // veterancy
        expected_single.push(1); // has_type_bonus
        assert_eq!(expected_single.len(), 70); // 12 + 58
        assert_eq!(w_single.as_slice(), expected_single.as_slice());

        let mut both = ProjectileStore::new();
        let _ = both
            .spawn(&ProjectileSpawnParams {
                weapon: WeaponKind::WepCoalitionCannon,
                source: Some(EntityId::new(0, 1)),
                primary_target: Some(EntityId::new(1, 2)),
                launch: pt(0, 0, 0),
                target: pt(2_752_512, 0, 0),
                attacker_mods: AttackerModifiers::default(),
            })
            .map_err(|e| e.to_string())?;
        let mut w_both = CanonicalWriter::new();
        both.write_canonical(&mut w_both);
        assert_eq!(w_both.as_slice().len(), 78); // 12 + 66

        // Roundtrip at MAX_ACTIVE_PROJECTILES cap.
        let mut capped = ProjectileStore::new();
        for _ in 0..MAX_ACTIVE_PROJECTILES {
            let _ = capped
                .spawn(&ProjectileSpawnParams {
                    weapon: WeaponKind::WepCoalitionCannon,
                    source: None,
                    primary_target: None,
                    launch: pt(0, 0, 0),
                    target: pt(2_752_512, 0, 0),
                    attacker_mods: AttackerModifiers::default(),
                })
                .map_err(|e| e.to_string())?;
        }
        let capped_snap = capped.to_snapshot();
        assert_eq!(
            ProjectileStore::from_snapshot(&capped_snap).map_err(|e| e.to_string())?,
            capped
        );

        // Root DTO ignores unknown fields; all 3 nested DTOs deny unknown fields.
        let root_json = format!(
            "{{\"format_version\":{},\"next_id\":1,\"projectiles\":[],\"future_field\":42}}",
            PROJECTILE_STORE_SNAPSHOT_FORMAT_VERSION
        );
        let parsed_root: ProjectileStoreSnapshot =
            serde_json::from_str(&root_json).map_err(|e| e.to_string())?;
        assert_eq!(
            ProjectileStore::from_snapshot(&parsed_root).map_err(|e| e.to_string())?,
            empty
        );
        assert!(
            serde_json::from_str::<ProjectilePoint3Snapshot>("{\"x\":0,\"y\":0,\"z\":0,\"e\":1}")
                .is_err()
        );
        assert!(
            serde_json::from_str::<ProjectileEntityIdSnapshot>(
                "{\"slot\":0,\"generation\":1,\"e\":1}"
            )
            .is_err()
        );
        let bad_nested = r#"{"id":1,"weapon_code":5,"kind_code":0,"source":null,"primary_target":null,"launch":{"x":0,"y":0,"z":0},"target":{"x":0,"y":0,"z":0},"arc_peak":786432,"elapsed_ticks":0,"flight_ticks":1,"veterancy_level":0,"has_type_bonus":false,"extra":1}"#;
        assert!(serde_json::from_str::<ActiveProjectileSnapshot>(bad_nested).is_err());

        // Negative validation matrix on single valid base snapshot.
        let base = single.to_snapshot();
        let assert_invalid = |mutated: &ProjectileStoreSnapshot, label: &str| {
            assert_eq!(
                ProjectileStore::from_snapshot(mutated),
                Err(ProjectileError::InvalidSnapshot),
                "expected InvalidSnapshot for {label}"
            );
        };
        let mut m = base.clone();
        m.format_version += 1;
        assert_invalid(&m, "format_version");
        let mut m = base.clone();
        m.next_id = 0;
        assert_invalid(&m, "next_id 0");
        let mut m = capped_snap;
        m.projectiles.push(base.projectiles[0].clone());
        m.next_id += 1;
        assert_invalid(&m, "over cap");
        let mut m = base.clone();
        m.projectiles[0].id = 0;
        assert_invalid(&m, "id 0");
        let mut m = base.clone();
        m.projectiles[0].id = m.next_id;
        assert_invalid(&m, "id >= next_id");
        let mut m = base.clone();
        m.next_id = 3;
        m.projectiles.push(base.projectiles[0].clone());
        assert_invalid(&m, "duplicate id");
        let mut m = base.clone();
        m.next_id = 4;
        let mut p0 = base.projectiles[0].clone();
        p0.id = 2;
        m.projectiles = vec![p0, base.projectiles[0].clone()];
        assert_invalid(&m, "non-ascending id");
        let mut m = base.clone();
        m.projectiles[0].weapon_code = 255;
        assert_invalid(&m, "invalid weapon_code");
        let mut m = base.clone();
        m.projectiles[0].kind_code = 255;
        assert_invalid(&m, "invalid kind_code");
        let mut m = base.clone();
        m.projectiles[0].weapon_code = WeaponKind::WepCoalitionSniper.code();
        assert_invalid(&m, "hitscan weapon");
        let mut m = base.clone();
        m.projectiles[0].kind_code = ProjectileKind::Bomb.code();
        assert_invalid(&m, "mismatched kind_code");
        let mut m = base.clone();
        m.projectiles[0].flight_ticks = 4;
        assert_invalid(&m, "wrong flight_ticks");
        let mut m = base.clone();
        m.projectiles[0].elapsed_ticks = 3;
        assert_invalid(&m, "elapsed >= flight_ticks");
        let mut m = base.clone();
        m.projectiles[0].arc_peak = 786_433;
        assert_invalid(&m, "wrong arc_peak");
        let mut m = base.clone();
        m.projectiles[0].veterancy_level = 4;
        assert_invalid(&m, "veterancy > 3");
        let mut m = base.clone();
        m.projectiles[0].source = Some(ProjectileEntityIdSnapshot {
            slot: u32::try_from(MAX_ENTITY_SLOTS).unwrap_or(u32::MAX),
            generation: 1,
        });
        assert_invalid(&m, "source slot out of bounds");
        let mut m = base.clone();
        m.projectiles[0].primary_target = Some(ProjectileEntityIdSnapshot {
            slot: 0,
            generation: 0,
        });
        assert_invalid(&m, "primary_target gen 0");
        Ok(())
    }
}
