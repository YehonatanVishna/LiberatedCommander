// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic per-entity motion state columns with generation-owned slots.

use lc_math::{CanonicalWriter, Fixed, FixedVec2};
use serde::{Deserialize, Serialize};

use crate::entity::{EntityArena, EntityId, MAX_ENTITY_SLOTS};
use crate::locomotor::LocomotorKind;

pub const MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION: u32 = 1;
pub const MAX_MOTION_WAYPOINTS: usize = 256;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MotionError {
    Desynchronized,
    InvalidEntity,
    AlreadyAttached,
    TooManyWaypoints,
    InvalidSpeed,
    InvalidSnapshot,
}

impl std::fmt::Display for MotionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Desynchronized => write!(f, "motion columns are out of sync with world state"),
            Self::InvalidEntity => write!(f, "motion entity is not alive"),
            Self::AlreadyAttached => write!(f, "motion component already attached"),
            Self::TooManyWaypoints => write!(f, "motion waypoint count exceeds maximum"),
            Self::InvalidSpeed => write!(f, "motion speed out of range"),
            Self::InvalidSnapshot => write!(f, "invalid motion columns snapshot"),
        }
    }
}

impl std::error::Error for MotionError {}

fn validate_motion(
    locomotor: LocomotorKind,
    current_speed: Fixed,
    waypoint_count: usize,
) -> Result<(), MotionError> {
    if waypoint_count > MAX_MOTION_WAYPOINTS {
        return Err(MotionError::TooManyWaypoints);
    }
    if current_speed < Fixed::ZERO || current_speed > locomotor.profile().max_speed_bound() {
        return Err(MotionError::InvalidSpeed);
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MotionState {
    locomotor: LocomotorKind,
    current_speed: Fixed,
    waypoints: Vec<FixedVec2>,
}

impl MotionState {
    pub fn new(locomotor: LocomotorKind, waypoints: Vec<FixedVec2>) -> Result<Self, MotionError> {
        Self::with_speed(locomotor, Fixed::ZERO, waypoints)
    }

    pub fn with_speed(
        locomotor: LocomotorKind,
        current_speed: Fixed,
        waypoints: Vec<FixedVec2>,
    ) -> Result<Self, MotionError> {
        validate_motion(locomotor, current_speed, waypoints.len())?;
        Ok(Self {
            locomotor,
            current_speed,
            waypoints,
        })
    }

    pub fn locomotor(&self) -> LocomotorKind {
        self.locomotor
    }

    pub fn current_speed(&self) -> Fixed {
        self.current_speed
    }

    pub fn waypoints(&self) -> &[FixedVec2] {
        &self.waypoints
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MotionSlot {
    owner: EntityId,
    state: MotionState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MotionColumns {
    slots: Vec<Option<MotionSlot>>,
}

impl Default for MotionColumns {
    fn default() -> Self {
        Self::new()
    }
}

impl MotionColumns {
    pub fn new() -> Self {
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
        motion: MotionState,
    ) -> Result<(), MotionError> {
        validate_motion(
            motion.locomotor,
            motion.current_speed,
            motion.waypoints.len(),
        )?;
        if !arena.is_alive(id) {
            return Err(MotionError::InvalidEntity);
        }
        let slot_idx = usize::try_from(id.slot()).map_err(|_| MotionError::InvalidEntity)?;
        if slot_idx >= arena.slot_count() {
            return Err(MotionError::InvalidEntity);
        }
        if self.slots.len() > arena.slot_count() {
            return Err(MotionError::Desynchronized);
        }
        let already_attached = match self.slots.get(slot_idx) {
            Some(Some(existing)) => existing.owner == id,
            _ => false,
        };
        if already_attached {
            return Err(MotionError::AlreadyAttached);
        }
        self.slots.resize(arena.slot_count(), None);
        let Some(slot) = self.slots.get_mut(slot_idx) else {
            return Err(MotionError::InvalidEntity);
        };
        *slot = Some(MotionSlot {
            owner: id,
            state: motion,
        });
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

    pub fn get(&self, arena: &EntityArena, id: EntityId) -> Option<&MotionState> {
        if !arena.is_alive(id) {
            return None;
        }
        let slot_idx = usize::try_from(id.slot()).ok()?;
        match self.slots.get(slot_idx) {
            Some(Some(entry)) if entry.owner == id => Some(&entry.state),
            _ => None,
        }
    }

    pub fn to_snapshot(&self, arena: &EntityArena) -> MotionColumnsSnapshot {
        let mut slots: Vec<Option<MotionSlotSnapshot>> = self
            .slots
            .iter()
            .map(|slot| {
                slot.as_ref().map(|entry| MotionSlotSnapshot {
                    owner_generation: entry.owner.generation(),
                    locomotor_code: entry.state.locomotor.code(),
                    current_speed: entry.state.current_speed.to_raw(),
                    waypoints: entry
                        .state
                        .waypoints
                        .iter()
                        .map(|point| MotionWaypointSnapshot {
                            x: point.x.to_raw(),
                            y: point.y.to_raw(),
                        })
                        .collect(),
                })
            })
            .collect();
        let arena_slots = arena.slot_count();
        if slots.len() < arena_slots {
            slots.resize(arena_slots, None);
        }
        MotionColumnsSnapshot {
            format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots,
        }
    }

    pub fn from_snapshot(
        arena: &EntityArena,
        snap: &MotionColumnsSnapshot,
    ) -> Result<Self, MotionError> {
        if snap.format_version != MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION {
            return Err(MotionError::InvalidSnapshot);
        }
        if snap.slots.len() > MAX_ENTITY_SLOTS || snap.slots.len() != arena.slot_count() {
            return Err(MotionError::InvalidSnapshot);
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
                return Err(MotionError::InvalidSnapshot);
            };
            if slot_snap.owner_generation == 0 || slot_snap.owner_generation > arena_slot.generation
            {
                return Err(MotionError::InvalidSnapshot);
            }
            let is_reusable_dead = in_free.get(idx).copied().unwrap_or(false);
            if slot_snap.owner_generation == arena_slot.generation
                && !arena_slot.alive
                && is_reusable_dead
            {
                return Err(MotionError::InvalidSnapshot);
            }
            if slot_snap.waypoints.len() > MAX_MOTION_WAYPOINTS {
                return Err(MotionError::InvalidSnapshot);
            }
            let Some(locomotor) = LocomotorKind::from_code(slot_snap.locomotor_code) else {
                return Err(MotionError::InvalidSnapshot);
            };
            let waypoints: Vec<FixedVec2> = slot_snap
                .waypoints
                .iter()
                .map(|point| FixedVec2::new(Fixed::from_raw(point.x), Fixed::from_raw(point.y)))
                .collect();
            let state = MotionState::with_speed(
                locomotor,
                Fixed::from_raw(slot_snap.current_speed),
                waypoints,
            )
            .map_err(|_| MotionError::InvalidSnapshot)?;
            let slot_u32 = u32::try_from(idx).map_err(|_| MotionError::InvalidSnapshot)?;
            slots.push(Some(MotionSlot {
                owner: EntityId::new(slot_u32, slot_snap.owner_generation),
                state,
            }));
        }
        Ok(Self { slots })
    }

    pub fn write_canonical(&self, arena: &EntityArena, w: &mut CanonicalWriter) {
        let slot_len = if self.slots.len() > arena.slot_count() {
            self.slots.len()
        } else {
            arena.slot_count()
        };
        w.write_u32(u32::try_from(slot_len).unwrap_or(u32::MAX));
        for idx in 0..slot_len {
            match self.slots.get(idx).and_then(|slot| slot.as_ref()) {
                None => w.write_bool(false),
                Some(entry) => {
                    w.write_bool(true);
                    w.write_u32(entry.owner.generation());
                    w.write_u8(entry.state.locomotor.code());
                    w.write_i32(entry.state.current_speed.to_raw());
                    w.write_u32(u32::try_from(entry.state.waypoints.len()).unwrap_or(u32::MAX));
                    for point in &entry.state.waypoints {
                        w.write_i32(point.x.to_raw());
                        w.write_i32(point.y.to_raw());
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionWaypointSnapshot {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionSlotSnapshot {
    pub owner_generation: u32,
    pub locomotor_code: u8,
    pub current_speed: i32,
    pub waypoints: Vec<MotionWaypointSnapshot>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MotionColumnsSnapshot {
    pub format_version: u32,
    pub slots: Vec<Option<MotionSlotSnapshot>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{
        ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION, EntityArenaSnapshot, EntitySlotSnapshot,
    };

    fn alloc_ok(arena: &mut EntityArena) -> Result<EntityId, String> {
        arena.alloc().map_err(|e| e.to_string())
    }

    fn tank_state() -> Result<MotionState, String> {
        MotionState::new(LocomotorKind::Tank, Vec::new()).map_err(|e| e.to_string())
    }

    fn canonical_bytes(columns: &MotionColumns, arena: &EntityArena) -> Vec<u8> {
        let mut writer = CanonicalWriter::new();
        columns.write_canonical(arena, &mut writer);
        writer.as_slice().to_vec()
    }

    fn live_slot_at(
        snap: &MotionColumnsSnapshot,
        index: usize,
    ) -> Result<&MotionSlotSnapshot, String> {
        match snap.slots.get(index) {
            Some(Some(slot)) => Ok(slot),
            _ => Err(format!("missing live slot {index}")),
        }
    }

    fn live_slot_mut(
        snap: &mut MotionColumnsSnapshot,
        index: usize,
    ) -> Result<&mut MotionSlotSnapshot, String> {
        let Some(entry) = snap.slots.get_mut(index) else {
            return Err(format!("missing slot {index}"));
        };
        match entry {
            Some(slot) => Ok(slot),
            None => Err(format!("slot {index} not present")),
        }
    }

    #[test]
    fn motion_state_validation_and_getters() -> Result<(), String> {
        let empty = MotionState::new(LocomotorKind::Tank, Vec::new()).map_err(|e| e.to_string())?;
        assert_eq!(empty.current_speed().to_raw(), 0);
        assert!(empty.waypoints().is_empty());
        assert_eq!(empty.locomotor(), LocomotorKind::Tank);

        let cap = MotionState::with_speed(
            LocomotorKind::Wheeled,
            Fixed::from_raw(148_548),
            vec![FixedVec2::ZERO; 256],
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(cap.locomotor(), LocomotorKind::Wheeled);
        assert_eq!(cap.current_speed().to_raw(), 148_548);
        assert_eq!(cap.waypoints().len(), 256);

        let tank_at_bound =
            MotionState::with_speed(LocomotorKind::Tank, Fixed::from_raw(96_119), Vec::new())
                .map_err(|e| e.to_string())?;
        assert_eq!(tank_at_bound.current_speed().to_raw(), 96_119);
        assert_eq!(
            MotionState::with_speed(LocomotorKind::Tank, Fixed::from_raw(96_120), Vec::new()),
            Err(MotionError::InvalidSpeed)
        );
        assert_eq!(
            MotionState::with_speed(LocomotorKind::Tank, Fixed::from_raw(-1), Vec::new()),
            Err(MotionError::InvalidSpeed)
        );
        assert_eq!(
            MotionState::with_speed(
                LocomotorKind::Tank,
                Fixed::from_raw(96_120),
                vec![FixedVec2::ZERO; 257],
            ),
            Err(MotionError::TooManyWaypoints)
        );
        assert_eq!(
            MotionState::new(LocomotorKind::Tank, vec![FixedVec2::ZERO; 257]),
            Err(MotionError::TooManyWaypoints)
        );
        let heli_at_bound =
            MotionState::with_speed(LocomotorKind::Heli, Fixed::from_raw(207_531), Vec::new())
                .map_err(|e| e.to_string())?;
        assert_eq!(heli_at_bound.current_speed().to_raw(), 207_531);
        assert_eq!(
            MotionState::with_speed(LocomotorKind::Heli, Fixed::from_raw(207_532), Vec::new()),
            Err(MotionError::InvalidSpeed)
        );

        let waypoint = FixedVec2::new(Fixed::from_raw(123), Fixed::from_raw(-456));
        let jet = MotionState::with_speed(LocomotorKind::Jet, Fixed::from_raw(789), vec![waypoint])
            .map_err(|e| e.to_string())?;
        assert_eq!(jet.locomotor(), LocomotorKind::Jet);
        assert_eq!(jet.current_speed().to_raw(), 789);
        assert_eq!(jet.waypoints().len(), 1);
        let Some(stored) = jet.waypoints().first() else {
            return Err("missing stored waypoint".to_string());
        };
        assert_eq!(stored.x.to_raw(), 123);
        assert_eq!(stored.y.to_raw(), -456);

        assert_eq!(
            MotionError::Desynchronized.to_string(),
            "motion columns are out of sync with world state"
        );
        assert_eq!(
            MotionError::InvalidEntity.to_string(),
            "motion entity is not alive"
        );
        assert_eq!(
            MotionError::AlreadyAttached.to_string(),
            "motion component already attached"
        );
        assert_eq!(
            MotionError::TooManyWaypoints.to_string(),
            "motion waypoint count exceeds maximum"
        );
        assert_eq!(
            MotionError::InvalidSpeed.to_string(),
            "motion speed out of range"
        );
        assert_eq!(
            MotionError::InvalidSnapshot.to_string(),
            "invalid motion columns snapshot"
        );
        let _: &dyn std::error::Error = &MotionError::InvalidSpeed;
        Ok(())
    }

    #[test]
    fn motion_columns_attach_detach_and_stale_ownership() -> Result<(), String> {
        let mut columns = MotionColumns::new();
        assert_eq!(columns.slot_count(), 0);
        assert_eq!(columns.live_count(), 0);
        assert!(columns.is_empty());
        assert_eq!(MotionColumns::default(), MotionColumns::new());

        let empty_arena = EntityArena::new();
        assert_eq!(
            columns.attach(&empty_arena, EntityId::new(0, 1), tank_state()?),
            Err(MotionError::InvalidEntity)
        );

        let mut arena = EntityArena::new();
        let id0 = alloc_ok(&mut arena)?;
        assert_eq!(id0, EntityId::new(0, 1));
        let state0 = tank_state()?;
        columns
            .attach(&arena, id0, state0.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(columns.slot_count(), 1);
        assert_eq!(columns.live_count(), 1);
        assert!(!columns.is_empty());
        assert_eq!(columns.get(&arena, id0), Some(&state0));
        assert_eq!(
            columns.attach(&arena, id0, tank_state()?),
            Err(MotionError::AlreadyAttached)
        );
        assert_eq!(columns.get(&arena, id0), Some(&state0));
        assert!(columns.detach(id0));
        assert_eq!(columns.get(&arena, id0), None);
        assert_eq!(columns.live_count(), 0);
        assert_eq!(columns.slot_count(), 1);
        assert!(!columns.detach(id0));
        columns
            .attach(&arena, id0, tank_state()?)
            .map_err(|e| e.to_string())?;

        let id1 = alloc_ok(&mut arena)?;
        assert_eq!(id1, EntityId::new(1, 1));
        assert_eq!(columns.slot_count(), 1);
        assert_eq!(columns.get(&arena, id1), None);
        let lag = columns.to_snapshot(&arena);
        assert_eq!(lag.slots.len(), 2);
        assert_eq!(live_slot_at(&lag, 0)?.owner_generation, 1);
        assert_eq!(lag.slots.get(1), Some(&None));
        let lag_restored = MotionColumns::from_snapshot(&arena, &lag).map_err(|e| e.to_string())?;
        assert_eq!(lag_restored.to_snapshot(&arena), lag);
        assert_eq!(lag_restored.slot_count(), 2);
        assert_eq!(
            canonical_bytes(&columns, &arena),
            canonical_bytes(&lag_restored, &arena)
        );
        assert_eq!(
            canonical_bytes(&columns, &arena),
            vec![2, 0, 0, 0, 1, 1, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(columns.slot_count(), 1);
        assert_eq!(columns.get(&arena, id1), None);
        let state1 =
            MotionState::new(LocomotorKind::Wheeled, Vec::new()).map_err(|e| e.to_string())?;
        columns
            .attach(&arena, id1, state1.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(columns.slot_count(), 2);
        assert_eq!(columns.live_count(), 2);
        assert!(columns.get(&arena, id0).is_some());
        assert_eq!(columns.get(&arena, id1), Some(&state1));
        assert!(columns.detach(id1));
        assert_eq!(columns.get(&arena, id1), None);
        assert!(columns.detach(id0));
        assert_eq!(columns.live_count(), 0);

        let mut stale_arena = EntityArena::new();
        let mut stale_columns = MotionColumns::new();
        let stale_id = alloc_ok(&mut stale_arena)?;
        assert_eq!(stale_id, EntityId::new(0, 1));
        let stale_state = tank_state()?;
        stale_columns
            .attach(&stale_arena, stale_id, stale_state.clone())
            .map_err(|e| e.to_string())?;
        let before_free = stale_columns.to_snapshot(&stale_arena);
        assert_eq!(
            MotionColumns::from_snapshot(&stale_arena, &before_free).map_err(|e| e.to_string())?,
            stale_columns
        );
        assert_eq!(
            stale_columns.get(&stale_arena, stale_id),
            Some(&stale_state)
        );
        assert!(stale_arena.free(stale_id));
        assert_eq!(stale_columns.get(&stale_arena, stale_id), None);
        assert_eq!(stale_columns.live_count(), 1);
        let before_wrong_generation = stale_columns.to_snapshot(&stale_arena);
        assert!(!stale_columns.detach(EntityId::new(0, 2)));
        assert_eq!(
            stale_columns.to_snapshot(&stale_arena),
            before_wrong_generation
        );
        let stale_snapshot = stale_columns.to_snapshot(&stale_arena);
        assert_eq!(live_slot_at(&stale_snapshot, 0)?.owner_generation, 1);
        assert_eq!(stale_columns.get(&stale_arena, stale_id), None);
        assert!(stale_columns.detach(stale_id));
        assert_eq!(stale_columns.live_count(), 0);
        assert_eq!(stale_columns.to_snapshot(&stale_arena).slots, vec![None]);

        let mut reuse_arena = EntityArena::new();
        let mut reuse_columns = MotionColumns::new();
        let first = alloc_ok(&mut reuse_arena)?;
        assert_eq!(first, EntityId::new(0, 1));
        reuse_columns
            .attach(&reuse_arena, first, tank_state()?)
            .map_err(|e| e.to_string())?;
        assert!(reuse_arena.free(first));
        let new_id = alloc_ok(&mut reuse_arena)?;
        assert_eq!(new_id, EntityId::new(0, 2));
        assert_eq!(reuse_columns.get(&reuse_arena, new_id), None);
        let wheeled =
            MotionState::new(LocomotorKind::Wheeled, Vec::new()).map_err(|e| e.to_string())?;
        reuse_columns
            .attach(&reuse_arena, new_id, wheeled.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(reuse_columns.get(&reuse_arena, new_id), Some(&wheeled));
        assert_eq!(reuse_columns.get(&reuse_arena, first), None);
        assert_eq!(
            live_slot_at(&reuse_columns.to_snapshot(&reuse_arena), 0)?.owner_generation,
            2
        );
        assert_eq!(reuse_columns.live_count(), 1);
        let reuse_snapshot = reuse_columns.to_snapshot(&reuse_arena);
        assert_eq!(
            MotionColumns::from_snapshot(&reuse_arena, &reuse_snapshot)
                .map_err(|e| e.to_string())?,
            reuse_columns
        );
        Ok(())
    }

    #[test]
    fn motion_columns_snapshot_canonical_bytes_and_corruption() -> Result<(), String> {
        assert_eq!(MAX_MOTION_WAYPOINTS, 256);
        let mut arena = EntityArena::new();
        let id = alloc_ok(&mut arena)?;
        assert_eq!(id, EntityId::new(0, 1));
        let mut columns = MotionColumns::new();
        let state = MotionState::with_speed(
            LocomotorKind::Heli,
            Fixed::from_raw(1234),
            vec![
                FixedVec2::new(Fixed::from_raw(1), Fixed::from_raw(2)),
                FixedVec2::new(Fixed::from_raw(-3), Fixed::from_raw(4)),
            ],
        )
        .map_err(|e| e.to_string())?;
        columns
            .attach(&arena, id, state)
            .map_err(|e| e.to_string())?;

        let snap = columns.to_snapshot(&arena);
        let expected_snap = MotionColumnsSnapshot {
            format_version: 1,
            slots: vec![Some(MotionSlotSnapshot {
                owner_generation: 1,
                locomotor_code: 2,
                current_speed: 1234,
                waypoints: vec![
                    MotionWaypointSnapshot { x: 1, y: 2 },
                    MotionWaypointSnapshot { x: -3, y: 4 },
                ],
            })],
        };
        assert_eq!(snap, expected_snap);
        let json = serde_json::to_string(&snap).map_err(|e| e.to_string())?;
        let parsed: MotionColumnsSnapshot =
            serde_json::from_str(&json).map_err(|e| e.to_string())?;
        assert_eq!(parsed, snap);
        assert_eq!(
            MotionColumns::from_snapshot(&arena, &snap).map_err(|e| e.to_string())?,
            columns
        );

        let expected_bytes: Vec<u8> = vec![
            1, 0, 0, 0, // slot count
            1, // present
            1, 0, 0, 0, // owner_generation
            2, // Heli locomotor code
            210, 4, 0, 0, // current_speed 1234
            2, 0, 0, 0, // waypoint count
            1, 0, 0, 0, // waypoint x 1
            2, 0, 0, 0, // waypoint y 2
            253, 255, 255, 255, // waypoint x -3
            4, 0, 0, 0, // waypoint y 4
        ];
        assert_eq!(expected_bytes.len(), 34);
        assert_eq!(canonical_bytes(&columns, &arena), expected_bytes);

        let empty_columns = MotionColumns::new();
        assert_eq!(
            canonical_bytes(&empty_columns, &EntityArena::new()),
            vec![0, 0, 0, 0]
        );
        let empty_arena = EntityArena::new();
        let empty_snap = MotionColumnsSnapshot {
            format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: Vec::new(),
        };
        let restored_empty =
            MotionColumns::from_snapshot(&empty_arena, &empty_snap).map_err(|e| e.to_string())?;
        assert_eq!(restored_empty, MotionColumns::new());
        assert_eq!(
            MotionColumns::from_snapshot(&arena, &empty_snap),
            Err(MotionError::InvalidSnapshot)
        );
        let none_snap = MotionColumnsSnapshot {
            format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![None],
        };
        let restored_none =
            MotionColumns::from_snapshot(&arena, &none_snap).map_err(|e| e.to_string())?;
        assert_eq!(restored_none.live_count(), 0);
        assert_eq!(restored_none.slot_count(), 1);
        assert_eq!(canonical_bytes(&restored_none, &arena), vec![1, 0, 0, 0, 0]);
        assert_eq!(restored_none.to_snapshot(&arena), none_snap);

        let assert_invalid = |mutated: &MotionColumnsSnapshot, label: &str| {
            assert_ne!(mutated, &snap, "{label} mutation had no effect");
            assert_eq!(
                MotionColumns::from_snapshot(&arena, mutated),
                Err(MotionError::InvalidSnapshot),
                "expected InvalidSnapshot for {label}"
            );
        };

        let mut bad_version = snap.clone();
        bad_version.format_version = 2;
        assert_invalid(&bad_version, "format_version");

        let mut too_many_slots = snap.clone();
        too_many_slots.slots.push(None);
        assert_invalid(&too_many_slots, "slots len 2 on 1-slot arena");

        let mut no_slots = snap.clone();
        no_slots.slots.clear();
        assert_invalid(&no_slots, "slots len 0 on 1-slot arena");

        let mut zero_generation = snap.clone();
        let zero_slot = live_slot_mut(&mut zero_generation, 0)?;
        zero_slot.owner_generation = 0;
        assert_invalid(&zero_generation, "owner_generation zero");

        let mut future_generation = snap.clone();
        let future_slot = live_slot_mut(&mut future_generation, 0)?;
        future_slot.owner_generation = 2;
        assert_invalid(&future_generation, "future owner_generation");

        let mut max_generation_alive = snap.clone();
        let max_alive_slot = live_slot_mut(&mut max_generation_alive, 0)?;
        max_alive_slot.owner_generation = u32::MAX;
        assert_invalid(
            &max_generation_alive,
            "u32::MAX owner_generation on gen 1 arena",
        );

        let mut code_7 = snap.clone();
        let code_7_slot = live_slot_mut(&mut code_7, 0)?;
        code_7_slot.locomotor_code = 7;
        assert_invalid(&code_7, "locomotor code 7");

        let mut code_255 = snap.clone();
        let code_255_slot = live_slot_mut(&mut code_255, 0)?;
        code_255_slot.locomotor_code = 255;
        assert_invalid(&code_255, "locomotor code 255");

        let mut negative_speed = snap.clone();
        let negative_slot = live_slot_mut(&mut negative_speed, 0)?;
        negative_slot.current_speed = -1;
        assert_invalid(&negative_speed, "negative speed");

        let mut tank_over_speed = snap.clone();
        {
            let slot = live_slot_mut(&mut tank_over_speed, 0)?;
            slot.locomotor_code = 5;
            slot.current_speed = 96_120;
        }
        assert_invalid(&tank_over_speed, "Tank speed over bound");

        let mut too_many_waypoints = snap.clone();
        let waypoints_slot = live_slot_mut(&mut too_many_waypoints, 0)?;
        waypoints_slot.waypoints = vec![MotionWaypointSnapshot { x: 0, y: 0 }; 257];
        assert_invalid(&too_many_waypoints, "waypoint cap exceeded");

        let tank_at_bound = MotionColumnsSnapshot {
            format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![Some(MotionSlotSnapshot {
                owner_generation: 1,
                locomotor_code: 5,
                current_speed: 96_119,
                waypoints: Vec::new(),
            })],
        };
        let restored_tank =
            MotionColumns::from_snapshot(&arena, &tank_at_bound).map_err(|e| e.to_string())?;
        assert_eq!(restored_tank.to_snapshot(&arena), tank_at_bound);
        assert_eq!(
            restored_tank
                .get(&arena, id)
                .map(|state| state.current_speed().to_raw()),
            Some(96_119)
        );

        let max_waypoints_snap = MotionColumnsSnapshot {
            format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![Some(MotionSlotSnapshot {
                owner_generation: 1,
                locomotor_code: 5,
                current_speed: 0,
                waypoints: vec![MotionWaypointSnapshot { x: 0, y: 0 }; MAX_MOTION_WAYPOINTS],
            })],
        };
        let restored_max =
            MotionColumns::from_snapshot(&arena, &max_waypoints_snap).map_err(|e| e.to_string())?;
        assert_eq!(restored_max.to_snapshot(&arena), max_waypoints_snap);
        assert_eq!(
            restored_max
                .get(&arena, id)
                .map(|state| state.waypoints().len()),
            Some(MAX_MOTION_WAYPOINTS)
        );

        let retired_arena = EntityArena::from_snapshot(&EntityArenaSnapshot {
            format_version: ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION,
            slots: vec![EntitySlotSnapshot {
                generation: u32::MAX,
                alive: false,
            }],
            free_list: Vec::new(),
        })
        .map_err(|e| e.to_string())?;
        let retired_snapshot = MotionColumnsSnapshot {
            format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![Some(MotionSlotSnapshot {
                owner_generation: u32::MAX,
                locomotor_code: 5,
                current_speed: 0,
                waypoints: Vec::new(),
            })],
        };
        let restored_retired = MotionColumns::from_snapshot(&retired_arena, &retired_snapshot)
            .map_err(|e| e.to_string())?;
        assert_eq!(restored_retired.live_count(), 1);
        assert_eq!(
            restored_retired.get(&retired_arena, EntityId::new(0, u32::MAX)),
            None
        );
        assert_eq!(
            restored_retired.to_snapshot(&retired_arena),
            retired_snapshot
        );
        assert_eq!(
            canonical_bytes(&restored_retired, &retired_arena),
            vec![
                1, 0, 0, 0, // slot count
                1, // present
                255, 255, 255, 255, // retired generation u32::MAX
                5,   // Tank
                0, 0, 0, 0, // speed 0
                0, 0, 0, 0, // waypoint count
            ]
        );

        let reusable_max_arena = EntityArena::from_snapshot(&EntityArenaSnapshot {
            format_version: ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION,
            slots: vec![EntitySlotSnapshot {
                generation: u32::MAX,
                alive: false,
            }],
            free_list: vec![0],
        })
        .map_err(|e| e.to_string())?;
        let reusable_max_snapshot = MotionColumnsSnapshot {
            format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![Some(MotionSlotSnapshot {
                owner_generation: u32::MAX,
                locomotor_code: 5,
                current_speed: 0,
                waypoints: Vec::new(),
            })],
        };
        assert_eq!(
            MotionColumns::from_snapshot(&reusable_max_arena, &reusable_max_snapshot),
            Err(MotionError::InvalidSnapshot)
        );

        let mut freed_arena = EntityArena::new();
        let freed_id = alloc_ok(&mut freed_arena)?;
        assert_eq!(freed_id, EntityId::new(0, 1));
        assert!(freed_arena.free(freed_id));
        assert_eq!(freed_arena.slot_count(), 1);
        assert_eq!(
            freed_arena
                .to_snapshot()
                .slots
                .first()
                .map(|slot| slot.generation),
            Some(2)
        );
        let freed_snap = MotionColumnsSnapshot {
            format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![Some(MotionSlotSnapshot {
                owner_generation: 1,
                locomotor_code: 5,
                current_speed: 0,
                waypoints: Vec::new(),
            })],
        };
        let restored_freed =
            MotionColumns::from_snapshot(&freed_arena, &freed_snap).map_err(|e| e.to_string())?;
        assert_eq!(restored_freed.live_count(), 1);
        assert_eq!(restored_freed.get(&freed_arena, freed_id), None);
        assert_eq!(restored_freed.to_snapshot(&freed_arena), freed_snap);
        assert_eq!(
            canonical_bytes(&restored_freed, &freed_arena),
            vec![1, 0, 0, 0, 1, 1, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        let mut resurrect_arena = freed_arena.clone();
        let resurrect_id = alloc_ok(&mut resurrect_arena)?;
        assert_eq!(resurrect_id, EntityId::new(0, 2));
        assert_eq!(restored_freed.get(&resurrect_arena, resurrect_id), None);
        let mut replaced = restored_freed.clone();
        let replacement =
            MotionState::new(LocomotorKind::Wheeled, Vec::new()).map_err(|e| e.to_string())?;
        replaced
            .attach(&resurrect_arena, resurrect_id, replacement.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(
            replaced.get(&resurrect_arena, resurrect_id),
            Some(&replacement)
        );

        let equal_dead_generation = MotionColumnsSnapshot {
            format_version: MOTION_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![Some(MotionSlotSnapshot {
                owner_generation: 2,
                locomotor_code: 5,
                current_speed: 0,
                waypoints: Vec::new(),
            })],
        };
        assert_eq!(
            MotionColumns::from_snapshot(&freed_arena, &equal_dead_generation),
            Err(MotionError::InvalidSnapshot)
        );

        let current_with_extra = "{\"format_version\":1,\"slots\":[{\"owner_generation\":1,\"locomotor_code\":5,\"current_speed\":0,\"waypoints\":[]}],\"unknown_root\":true}";
        let parsed_current: MotionColumnsSnapshot =
            serde_json::from_str(current_with_extra).map_err(|e| e.to_string())?;
        assert_eq!(parsed_current.format_version, 1);
        let restored_current =
            MotionColumns::from_snapshot(&arena, &parsed_current).map_err(|e| e.to_string())?;
        assert_eq!(restored_current.live_count(), 1);

        let future_with_extra = "{\"format_version\":2,\"slots\":[],\"unknown_root\":true}";
        let parsed_future: MotionColumnsSnapshot =
            serde_json::from_str(future_with_extra).map_err(|e| e.to_string())?;
        assert_eq!(parsed_future.format_version, 2);
        assert_eq!(
            MotionColumns::from_snapshot(&empty_arena, &parsed_future),
            Err(MotionError::InvalidSnapshot)
        );

        let slot_unknown = "{\"format_version\":1,\"slots\":[{\"owner_generation\":1,\"locomotor_code\":5,\"current_speed\":0,\"waypoints\":[],\"extra\":1}]}";
        assert!(serde_json::from_str::<MotionColumnsSnapshot>(slot_unknown).is_err());

        let waypoint_unknown = "{\"format_version\":1,\"slots\":[{\"owner_generation\":1,\"locomotor_code\":5,\"current_speed\":0,\"waypoints\":[{\"x\":0,\"y\":0,\"extra\":1}]}]}";
        assert!(serde_json::from_str::<MotionColumnsSnapshot>(waypoint_unknown).is_err());
        Ok(())
    }
}
