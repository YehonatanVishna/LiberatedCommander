// SPDX-License-Identifier: GPL-3.0-or-later
//! Per-entity component columns indexed by entity arena slot.

use lc_math::{Angle, CanonicalWriter, Fixed, FixedVec2};
use serde::{Deserialize, Serialize};

use crate::combat::{
    ArmorTable, DamageInput, DamageOutcome, DamageRules, DamageableSnapshot, DamageableState,
};
use crate::entity::{ArenaError, EntityArena, EntityId, MAX_ENTITY_SLOTS};

pub const ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION: u32 = 1;

/// Runtime entity transform: horizontal `(x, y)` position, SAGE altitude, and binary yaw.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct EntityTransform {
    position: FixedVec2,
    altitude: Fixed,
    yaw: Angle,
}

impl EntityTransform {
    pub fn new(position: FixedVec2, altitude: Fixed, yaw: Angle) -> Self {
        Self {
            position,
            altitude,
            yaw,
        }
    }

    pub fn position(&self) -> FixedVec2 {
        self.position
    }

    pub fn altitude(&self) -> Fixed {
        self.altitude
    }

    pub fn yaw(&self) -> Angle {
        self.yaw
    }

    pub fn to_snapshot(&self) -> TransformSnapshot {
        TransformSnapshot {
            position_x: self.position.x.to_raw(),
            position_y: self.position.y.to_raw(),
            altitude: self.altitude.to_raw(),
            yaw: self.yaw.to_raw(),
        }
    }

    pub fn from_snapshot(snap: &TransformSnapshot) -> Self {
        Self {
            position: FixedVec2::new(
                Fixed::from_raw(snap.position_x),
                Fixed::from_raw(snap.position_y),
            ),
            altitude: Fixed::from_raw(snap.altitude),
            yaw: Angle::from_raw(snap.yaw),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransformSnapshot {
    pub position_x: i32,
    pub position_y: i32,
    pub altitude: i32,
    pub yaw: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntitySlotComponentsSnapshot {
    pub transform: TransformSnapshot,
    pub owner: u32,
    pub template_index: u16,
    pub health: DamageableSnapshot,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityColumnsSnapshot {
    pub format_version: u32,
    pub slots: Vec<Option<EntitySlotComponentsSnapshot>>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum EntityColumnsError {
    CapacityExceeded,
    Desynchronized,
    InvalidSnapshot,
}

impl std::fmt::Display for EntityColumnsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CapacityExceeded => write!(f, "entity columns capacity exceeded"),
            Self::Desynchronized => write!(f, "entity columns are out of sync with entity arena"),
            Self::InvalidSnapshot => write!(f, "invalid entity columns snapshot"),
        }
    }
}

impl std::error::Error for EntityColumnsError {}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EntitySlotComponents {
    transform: EntityTransform,
    owner: u32,
    template_index: u16,
    health: DamageableState,
}

/// Dense slot-indexed component columns synchronized with an `EntityArena`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityColumns {
    slots: Vec<Option<EntitySlotComponents>>,
}

impl Default for EntityColumns {
    fn default() -> Self {
        Self::new()
    }
}

impl EntityColumns {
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

    pub fn spawn(
        &mut self,
        arena: &mut EntityArena,
        transform: EntityTransform,
        owner: u32,
        template_index: u16,
        health: DamageableState,
    ) -> Result<EntityId, EntityColumnsError> {
        if self.slots.len() != arena.slot_count() {
            return Err(EntityColumnsError::Desynchronized);
        }
        let id = arena.alloc().map_err(|err| match err {
            ArenaError::CapacityExceeded => EntityColumnsError::CapacityExceeded,
            ArenaError::InvalidSnapshot => EntityColumnsError::InvalidSnapshot,
        })?;
        let slot_idx =
            usize::try_from(id.slot()).map_err(|_| EntityColumnsError::InvalidSnapshot)?;
        if slot_idx == self.slots.len() {
            self.slots.push(None);
        } else if slot_idx > self.slots.len() {
            return Err(EntityColumnsError::InvalidSnapshot);
        }
        let Some(slot) = self.slots.get_mut(slot_idx) else {
            return Err(EntityColumnsError::InvalidSnapshot);
        };
        *slot = Some(EntitySlotComponents {
            transform,
            owner,
            template_index,
            health,
        });
        Ok(id)
    }

    pub fn despawn(&mut self, arena: &mut EntityArena, id: EntityId) -> bool {
        if self.slots.len() != arena.slot_count() {
            return false;
        }
        if !arena.is_alive(id) {
            return false;
        }
        let Ok(slot_idx) = usize::try_from(id.slot()) else {
            return false;
        };
        let Some(slot) = self.slots.get_mut(slot_idx) else {
            return false;
        };
        if slot.is_none() {
            return false;
        }
        if !arena.free(id) {
            return false;
        }
        *slot = None;
        true
    }

    pub fn set_transform(
        &mut self,
        arena: &EntityArena,
        id: EntityId,
        transform: EntityTransform,
    ) -> Result<(), EntityColumnsError> {
        if self.slots.len() != arena.slot_count() {
            return Err(EntityColumnsError::Desynchronized);
        }
        if !arena.is_alive(id) {
            return Err(EntityColumnsError::Desynchronized);
        }
        let slot_idx =
            usize::try_from(id.slot()).map_err(|_| EntityColumnsError::Desynchronized)?;
        let Some(slot) = self.slots.get_mut(slot_idx) else {
            return Err(EntityColumnsError::Desynchronized);
        };
        let Some(slot) = slot.as_mut() else {
            return Err(EntityColumnsError::Desynchronized);
        };
        slot.transform = transform;
        Ok(())
    }

    /// Applies resolved weapon damage to an alive entity's health column only.
    pub fn apply_damage(
        &mut self,
        arena: &EntityArena,
        id: EntityId,
        input: &DamageInput,
        armor_table: &ArmorTable,
        rules: &DamageRules,
        tick: u64,
    ) -> Result<DamageOutcome, EntityColumnsError> {
        if self.slots.len() != arena.slot_count() {
            return Err(EntityColumnsError::Desynchronized);
        }
        if !arena.is_alive(id) {
            return Err(EntityColumnsError::Desynchronized);
        }
        let slot_idx =
            usize::try_from(id.slot()).map_err(|_| EntityColumnsError::Desynchronized)?;
        let Some(Some(entry)) = self.slots.get_mut(slot_idx) else {
            return Err(EntityColumnsError::Desynchronized);
        };
        Ok(entry.health.apply_damage(input, armor_table, rules, tick))
    }

    fn slot_for(&self, arena: &EntityArena, id: EntityId) -> Option<&EntitySlotComponents> {
        if !arena.is_alive(id) {
            return None;
        }
        let idx = usize::try_from(id.slot()).ok()?;
        self.slots.get(idx)?.as_ref()
    }

    pub fn transform(&self, arena: &EntityArena, id: EntityId) -> Option<&EntityTransform> {
        self.slot_for(arena, id).map(|slot| &slot.transform)
    }

    pub fn owner(&self, arena: &EntityArena, id: EntityId) -> Option<u32> {
        self.slot_for(arena, id).map(|slot| slot.owner)
    }

    pub fn template_index(&self, arena: &EntityArena, id: EntityId) -> Option<u16> {
        self.slot_for(arena, id).map(|slot| slot.template_index)
    }

    pub fn health(&self, arena: &EntityArena, id: EntityId) -> Option<&DamageableState> {
        self.slot_for(arena, id).map(|slot| &slot.health)
    }

    pub fn to_snapshot(&self) -> EntityColumnsSnapshot {
        EntityColumnsSnapshot {
            format_version: ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: self
                .slots
                .iter()
                .map(|slot| {
                    slot.as_ref()
                        .map(|components| EntitySlotComponentsSnapshot {
                            transform: components.transform.to_snapshot(),
                            owner: components.owner,
                            template_index: components.template_index,
                            health: components.health.to_snapshot(),
                        })
                })
                .collect(),
        }
    }

    pub fn from_snapshot(
        arena: &EntityArena,
        snap: &EntityColumnsSnapshot,
    ) -> Result<Self, EntityColumnsError> {
        if snap.format_version != ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION {
            return Err(EntityColumnsError::InvalidSnapshot);
        }
        if snap.slots.len() > MAX_ENTITY_SLOTS {
            return Err(EntityColumnsError::InvalidSnapshot);
        }
        if snap.slots.len() != arena.slot_count() {
            return Err(EntityColumnsError::InvalidSnapshot);
        }
        let mut alive_mask = vec![false; snap.slots.len()];
        for id in arena.iter_alive() {
            let idx =
                usize::try_from(id.slot()).map_err(|_| EntityColumnsError::InvalidSnapshot)?;
            let Some(flag) = alive_mask.get_mut(idx) else {
                return Err(EntityColumnsError::InvalidSnapshot);
            };
            *flag = true;
        }
        let mut slots = Vec::with_capacity(snap.slots.len());
        for (i, slot_snap) in snap.slots.iter().enumerate() {
            let alive = *alive_mask
                .get(i)
                .ok_or(EntityColumnsError::InvalidSnapshot)?;
            match slot_snap {
                Some(slot_snap) => {
                    if !alive {
                        return Err(EntityColumnsError::InvalidSnapshot);
                    }
                    let health = DamageableState::from_snapshot(&slot_snap.health)
                        .map_err(|_| EntityColumnsError::InvalidSnapshot)?;
                    slots.push(Some(EntitySlotComponents {
                        transform: EntityTransform::from_snapshot(&slot_snap.transform),
                        owner: slot_snap.owner,
                        template_index: slot_snap.template_index,
                        health,
                    }));
                }
                None => {
                    if alive {
                        return Err(EntityColumnsError::InvalidSnapshot);
                    }
                    slots.push(None);
                }
            }
        }
        Ok(Self { slots })
    }

    pub fn write_canonical(&self, w: &mut CanonicalWriter) {
        w.write_u32(u32::try_from(self.slots.len()).unwrap_or(u32::MAX));
        for slot in &self.slots {
            match slot {
                None => w.write_bool(false),
                Some(components) => {
                    w.write_bool(true);
                    w.write_fixed(components.transform.position.x);
                    w.write_fixed(components.transform.position.y);
                    w.write_fixed(components.transform.altitude);
                    w.write_angle(components.transform.yaw);
                    w.write_u32(components.owner);
                    w.write_u16(components.template_index);
                    w.write_bytes(&components.health.state_bytes());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::ArmorId;
    use crate::entity::{
        ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION, EntityArenaSnapshot, EntitySlotSnapshot,
    };

    fn health_state(
        max_units: i32,
        initial_units: i32,
        armor: ArmorId,
    ) -> Result<DamageableState, String> {
        DamageableState::new(
            Fixed::from_int(max_units),
            Fixed::from_int(initial_units),
            armor,
        )
        .map_err(|e| e.to_string())
    }

    fn assert_all_none(columns: &EntityColumns, arena: &EntityArena, id: EntityId) {
        assert_eq!(columns.transform(arena, id), None, "transform for {id}");
        assert_eq!(columns.owner(arena, id), None, "owner for {id}");
        assert_eq!(columns.template_index(arena, id), None, "template for {id}");
        assert_eq!(columns.health(arena, id), None, "health for {id}");
    }

    fn live_slot_mut(
        snap: &mut EntityColumnsSnapshot,
        index: usize,
    ) -> Result<&mut EntitySlotComponentsSnapshot, String> {
        let Some(entry) = snap.slots.get_mut(index) else {
            return Err("slot index out of range".to_string());
        };
        match entry.as_mut() {
            Some(slot) => Ok(slot),
            None => Err("slot components missing".to_string()),
        }
    }

    #[test]
    fn transform_snapshot_roundtrip_and_accessors() -> Result<(), String> {
        let transform = EntityTransform::new(
            FixedVec2::new(Fixed::from_raw(0x0001_0000), Fixed::from_raw(-0x0001_0000)),
            Fixed::from_raw(0x0002_0000),
            Angle::from_raw(0x4000),
        );
        assert_eq!(transform.position().x.to_raw(), 0x0001_0000);
        assert_eq!(transform.position().y.to_raw(), -0x0001_0000);
        assert_eq!(transform.altitude().to_raw(), 0x0002_0000);
        assert_eq!(transform.yaw().to_raw(), 0x4000);
        let default = EntityTransform::default();
        assert_eq!(default.position(), FixedVec2::ZERO);
        assert_eq!(default.altitude(), Fixed::ZERO);
        assert_eq!(default.yaw(), Angle::ZERO);
        let snap = TransformSnapshot {
            position_x: 0x0001_0000,
            position_y: -0x0001_0000,
            altitude: 0x0002_0000,
            yaw: 0x4000,
        };
        assert_eq!(transform.to_snapshot(), snap);
        assert_eq!(EntityTransform::from_snapshot(&snap), transform);
        let extreme = EntityTransform::new(
            FixedVec2::new(Fixed::from_raw(i32::MIN), Fixed::from_raw(i32::MAX)),
            Fixed::from_raw(i32::MIN),
            Angle::from_raw(u16::MAX),
        );
        let extreme_snap = TransformSnapshot {
            position_x: i32::MIN,
            position_y: i32::MAX,
            altitude: i32::MIN,
            yaw: u16::MAX,
        };
        assert_eq!(extreme.to_snapshot(), extreme_snap);
        assert_eq!(EntityTransform::from_snapshot(&extreme_snap), extreme);
        let json = serde_json::to_string(&snap).map_err(|e| e.to_string())?;
        let parsed: TransformSnapshot = serde_json::from_str(&json).map_err(|e| e.to_string())?;
        assert_eq!(parsed, snap);
        let extra_field =
            "{\"position_x\":0,\"position_y\":0,\"altitude\":0,\"yaw\":0,\"extra\":1}";
        assert!(serde_json::from_str::<TransformSnapshot>(extra_field).is_err());
        Ok(())
    }

    #[test]
    fn entity_columns_spawn_despawn_and_stale_handles() -> Result<(), String> {
        let mut columns = EntityColumns::new();
        let mut arena = EntityArena::new();
        assert_eq!(columns.slot_count(), 0);
        assert_eq!(columns.live_count(), 0);
        assert!(columns.is_empty());
        assert_eq!(EntityColumns::default(), EntityColumns::new());
        let t0 = EntityTransform::new(
            FixedVec2::new(Fixed::from_raw(1), Fixed::from_raw(2)),
            Fixed::from_raw(3),
            Angle::from_raw(4),
        );
        let t1 = EntityTransform::new(
            FixedVec2::new(Fixed::from_raw(5), Fixed::from_raw(6)),
            Fixed::from_raw(7),
            Angle::from_raw(8),
        );
        let t2 = EntityTransform::new(
            FixedVec2::new(Fixed::from_raw(9), Fixed::from_raw(10)),
            Fixed::from_raw(11),
            Angle::from_raw(12),
        );
        let h0 = health_state(100, 100, ArmorId::ArmorDefault)?;
        let h1 = health_state(200, 150, ArmorId::ArmorVehicleMedium)?;
        let h2 = health_state(300, 300, ArmorId::ArmorInfantry)?;
        let id0 = columns
            .spawn(&mut arena, t0, 1, 11, h0.clone())
            .map_err(|e| e.to_string())?;
        let id1 = columns
            .spawn(&mut arena, t1, 2, 22, h1.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(id0, EntityId::new(0, 1));
        assert_eq!(id1, EntityId::new(1, 1));
        assert_eq!(columns.slot_count(), 2);
        assert_eq!(columns.live_count(), 2);
        assert!(!columns.is_empty());
        assert_eq!(columns.transform(&arena, id0), Some(&t0));
        assert_eq!(columns.owner(&arena, id0), Some(1));
        assert_eq!(columns.template_index(&arena, id0), Some(11));
        assert_eq!(columns.health(&arena, id0), Some(&h0));
        assert_eq!(columns.transform(&arena, id1), Some(&t1));
        assert_eq!(columns.owner(&arena, id1), Some(2));
        assert_eq!(columns.template_index(&arena, id1), Some(22));
        assert_eq!(columns.health(&arena, id1), Some(&h1));
        for stale in [
            EntityId::new(0, 2),
            EntityId::new(2, 1),
            EntityId::new(0, 0),
        ] {
            assert_all_none(&columns, &arena, stale);
        }
        assert!(columns.despawn(&mut arena, id0));
        assert!(!columns.despawn(&mut arena, id0));
        assert_eq!(columns.live_count(), 1);
        assert_eq!(columns.slot_count(), 2);
        assert_all_none(&columns, &arena, id0);
        assert!(!columns.despawn(&mut arena, EntityId::new(1, 2)));
        assert_eq!(columns.transform(&arena, id1), Some(&t1));
        let reused = columns
            .spawn(&mut arena, t2, 3, 33, h2.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(reused, EntityId::new(0, 2));
        assert_all_none(&columns, &arena, id0);
        assert_eq!(columns.transform(&arena, reused), Some(&t2));
        assert_eq!(columns.owner(&arena, reused), Some(3));
        assert_eq!(columns.template_index(&arena, reused), Some(33));
        assert_eq!(columns.health(&arena, reused), Some(&h2));
        assert!(!columns.despawn(&mut arena, EntityId::new(0, 1)));
        assert_eq!(columns.transform(&arena, reused), Some(&t2));
        assert!(columns.despawn(&mut arena, id1));
        assert!(columns.despawn(&mut arena, reused));
        assert_eq!(columns.live_count(), 0);
        assert_eq!(columns.slot_count(), 2);
        assert!(columns.is_empty());
        assert_all_none(&columns, &arena, id0);
        assert_all_none(&columns, &arena, id1);
        assert_all_none(&columns, &arena, reused);
        assert_eq!(arena.to_snapshot().free_list, vec![1, 0]);
        Ok(())
    }

    #[test]
    fn entity_columns_canonical_bytes_match_layout() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut columns = EntityColumns::new();
        let transform = EntityTransform::new(
            FixedVec2::new(Fixed::from_raw(0x0001_0000), Fixed::from_raw(-0x0001_0000)),
            Fixed::from_raw(0x0002_0000),
            Angle::from_raw(0x4000),
        );
        let health = DamageableState::new(
            Fixed::from_raw(100 * 65_536),
            Fixed::from_raw(100 * 65_536),
            ArmorId::ArmorDefault,
        )
        .map_err(|e| e.to_string())?;
        let id0 = columns
            .spawn(&mut arena, transform, 3, 42, health.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(id0, EntityId::new(0, 1));
        let id1 = columns
            .spawn(
                &mut arena,
                EntityTransform::default(),
                0,
                0,
                health_state(50, 50, ArmorId::ArmorDefault)?,
            )
            .map_err(|e| e.to_string())?;
        assert_eq!(id1, EntityId::new(1, 1));
        assert!(columns.despawn(&mut arena, id1));
        let mut w = CanonicalWriter::new();
        columns.write_canonical(&mut w);
        let mut expected: Vec<u8> = vec![
            2, 0, 0, 0, // slot count
            1, // present
            0, 0, 1, 0, // x raw 0x0001_0000
            0, 0, 255, 255, // y raw -0x0001_0000
            0, 0, 2, 0, // altitude raw 0x0002_0000
            0, 64, // yaw raw 0x4000
            3, 0, 0, 0, // owner 3
            42, 0, // template 42
        ];
        expected.extend_from_slice(&[0, 0, 100, 0]);
        expected.extend_from_slice(&[0, 0, 100, 0]);
        expected.extend_from_slice(&[0, 0, 100, 0]);
        expected.extend_from_slice(&[0, 0, 0]);
        expected.extend_from_slice(&[0_u8; 24]);
        expected.push(0);
        assert_eq!(expected.len(), 65);
        assert_eq!(w.as_slice(), expected.as_slice());
        let snap = columns.to_snapshot();
        let expected_snap = EntityColumnsSnapshot {
            format_version: ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![
                Some(EntitySlotComponentsSnapshot {
                    transform: TransformSnapshot {
                        position_x: 0x0001_0000,
                        position_y: -0x0001_0000,
                        altitude: 0x0002_0000,
                        yaw: 0x4000,
                    },
                    owner: 3,
                    template_index: 42,
                    health: health.to_snapshot(),
                }),
                None,
            ],
        };
        assert_eq!(snap, expected_snap);

        let mut changed_yaw_arena = EntityArena::new();
        let mut changed_yaw = EntityColumns::new();
        let changed_transform = EntityTransform::new(
            FixedVec2::new(Fixed::from_raw(0x0001_0000), Fixed::from_raw(-0x0001_0000)),
            Fixed::from_raw(0x0002_0000),
            Angle::from_raw(0x4001),
        );
        let _ = changed_yaw
            .spawn(
                &mut changed_yaw_arena,
                changed_transform,
                3,
                42,
                health.clone(),
            )
            .map_err(|e| e.to_string())?;
        let changed_id = changed_yaw
            .spawn(
                &mut changed_yaw_arena,
                EntityTransform::default(),
                0,
                0,
                health_state(50, 50, ArmorId::ArmorDefault)?,
            )
            .map_err(|e| e.to_string())?;
        assert!(changed_yaw.despawn(&mut changed_yaw_arena, changed_id));
        let mut w_changed = CanonicalWriter::new();
        changed_yaw.write_canonical(&mut w_changed);
        assert_ne!(w_changed.as_slice(), expected.as_slice());

        let mut changed_other_arena = EntityArena::new();
        let mut changed_other = EntityColumns::new();
        let changed_health = health_state(200, 200, ArmorId::ArmorVehicleHeavy)?;
        let _ = changed_other
            .spawn(&mut changed_other_arena, transform, 4, 42, changed_health)
            .map_err(|e| e.to_string())?;
        let changed_other_id = changed_other
            .spawn(
                &mut changed_other_arena,
                EntityTransform::default(),
                0,
                0,
                health_state(50, 50, ArmorId::ArmorDefault)?,
            )
            .map_err(|e| e.to_string())?;
        assert!(changed_other.despawn(&mut changed_other_arena, changed_other_id));
        let mut w_changed_other = CanonicalWriter::new();
        changed_other.write_canonical(&mut w_changed_other);
        assert_ne!(w_changed_other.as_slice(), expected.as_slice());
        Ok(())
    }

    #[test]
    fn entity_columns_snapshot_validation_rejects_corruption() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut columns = EntityColumns::new();
        let transform = EntityTransform::new(
            FixedVec2::new(Fixed::from_raw(10), Fixed::from_raw(20)),
            Fixed::from_raw(30),
            Angle::from_raw(40),
        );
        let health = health_state(100, 100, ArmorId::ArmorDefault)?;
        let id0 = columns
            .spawn(&mut arena, transform, 7, 13, health.clone())
            .map_err(|e| e.to_string())?;
        let id1 = columns
            .spawn(&mut arena, transform, 7, 13, health)
            .map_err(|e| e.to_string())?;
        assert_eq!(id0, EntityId::new(0, 1));
        assert_eq!(id1, EntityId::new(1, 1));
        assert!(columns.despawn(&mut arena, id1));
        let base = columns.to_snapshot();
        assert_eq!(
            EntityColumns::from_snapshot(&arena, &base).map_err(|e| e.to_string())?,
            columns
        );
        let valid_slot = match base.slots.first() {
            Some(Some(slot)) => slot.clone(),
            _ => return Err("base snapshot missing live slot 0".to_string()),
        };
        let assert_invalid = |mutated: &EntityColumnsSnapshot, label: &str| {
            assert_ne!(mutated, &base, "{label} mutation had no effect");
            assert_eq!(
                EntityColumns::from_snapshot(&arena, mutated),
                Err(EntityColumnsError::InvalidSnapshot),
                "expected InvalidSnapshot for {label}"
            );
        };

        let mut bad_version = base.clone();
        bad_version.format_version += 1;
        assert_invalid(&bad_version, "format_version");

        let mut truncated = base.clone();
        truncated.slots.truncate(1);
        assert_invalid(&truncated, "truncated slots");

        let mut extended = base.clone();
        extended.slots.push(None);
        assert_invalid(&extended, "extended slots");

        let mut missing_live = base.clone();
        let Some(live_slot) = missing_live.slots.get_mut(0) else {
            return Err("base snapshot missing slot 0".to_string());
        };
        *live_slot = None;
        assert_invalid(&missing_live, "live slot missing components");

        let mut dead_has_components = base.clone();
        let Some(dead_slot) = dead_has_components.slots.get_mut(1) else {
            return Err("base snapshot missing slot 1".to_string());
        };
        *dead_slot = Some(valid_slot.clone());
        assert_invalid(&dead_has_components, "dead slot has components");

        let mut zero_max_hp = base.clone();
        let slot = live_slot_mut(&mut zero_max_hp, 0)?;
        slot.health.max_hp = 0;
        assert_invalid(&zero_max_hp, "invalid health snapshot");

        let mut dead_flag_live_hp = base.clone();
        let slot = live_slot_mut(&mut dead_flag_live_hp, 0)?;
        slot.health.effectively_dead = true;
        assert_invalid(&dead_flag_live_hp, "effective dead flag with positive hp");

        let mut over_cap = base.clone();
        over_cap.slots = vec![None; MAX_ENTITY_SLOTS + 1];
        assert_invalid(&over_cap, "slots over cap");

        let empty_arena = EntityArena::new();
        let empty_snapshot = EntityColumnsSnapshot {
            format_version: ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: Vec::new(),
        };
        let restored_empty = EntityColumns::from_snapshot(&empty_arena, &empty_snapshot)
            .map_err(|e| e.to_string())?;
        assert_eq!(restored_empty, EntityColumns::new());
        assert_eq!(restored_empty.to_snapshot(), empty_snapshot);

        let max_gen_arena_snapshot = EntityArenaSnapshot {
            format_version: ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION,
            slots: vec![EntitySlotSnapshot {
                generation: u32::MAX,
                alive: true,
            }],
            free_list: Vec::new(),
        };
        let max_gen_arena =
            EntityArena::from_snapshot(&max_gen_arena_snapshot).map_err(|e| e.to_string())?;
        let max_gen_snapshot = EntityColumnsSnapshot {
            format_version: ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION,
            slots: vec![Some(valid_slot.clone())],
        };
        let max_gen_columns = EntityColumns::from_snapshot(&max_gen_arena, &max_gen_snapshot)
            .map_err(|e| e.to_string())?;
        assert_eq!(max_gen_columns.slot_count(), 1);
        assert_eq!(max_gen_columns.live_count(), 1);
        assert_eq!(max_gen_columns.to_snapshot(), max_gen_snapshot);
        assert!(
            max_gen_columns
                .transform(&max_gen_arena, EntityId::new(0, u32::MAX))
                .is_some()
        );

        let versioned_json = format!(
            "{{\"format_version\":{},\"slots\":[],\"unknown_future\":1}}",
            ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION + 1
        );
        let parsed_versioned: EntityColumnsSnapshot = serde_json::from_str(&versioned_json)
            .map_err(|e| format!("versioned DTO must ignore unknown fields: {e}"))?;
        assert_eq!(
            parsed_versioned.format_version,
            ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION + 1
        );
        assert_eq!(
            EntityColumns::from_snapshot(&empty_arena, &parsed_versioned),
            Err(EntityColumnsError::InvalidSnapshot)
        );

        let slots_json = serde_json::to_string(&base.slots).map_err(|e| e.to_string())?;
        let current_json = format!(
            "{{\"format_version\":{},\"slots\":{},\"unknown_current\":true}}",
            ENTITY_COLUMNS_SNAPSHOT_FORMAT_VERSION, slots_json
        );
        let parsed_current: EntityColumnsSnapshot = serde_json::from_str(&current_json)
            .map_err(|e| format!("current DTO must ignore unknown fields: {e}"))?;
        let restored_current =
            EntityColumns::from_snapshot(&arena, &parsed_current).map_err(|e| e.to_string())?;
        assert_eq!(restored_current.to_snapshot(), base);
        Ok(())
    }

    #[test]
    fn entity_columns_capacity_desync_and_exact_cap_roundtrip() -> Result<(), String> {
        let transform = EntityTransform::default();
        let health = health_state(100, 100, ArmorId::ArmorDefault)?;
        let mut columns = EntityColumns::new();
        let mut arena = EntityArena::new();
        let mut first_id = EntityId::new(0, 0);
        let mut last_id = EntityId::new(0, 0);
        for i in 0..MAX_ENTITY_SLOTS {
            let id = columns
                .spawn(&mut arena, transform, 0, 0, health.clone())
                .map_err(|e| e.to_string())?;
            if i == 0 {
                first_id = id;
            }
            last_id = id;
        }
        assert_eq!(first_id, EntityId::new(0, 1));
        let last_slot = u32::try_from(MAX_ENTITY_SLOTS - 1)
            .map_err(|_| "MAX_ENTITY_SLOTS - 1 must fit u32".to_string())?;
        assert_eq!(last_id, EntityId::new(last_slot, 1));
        assert_eq!(columns.slot_count(), MAX_ENTITY_SLOTS);
        assert_eq!(columns.live_count(), MAX_ENTITY_SLOTS);
        let snap = columns.to_snapshot();
        let restored = EntityColumns::from_snapshot(&arena, &snap).map_err(|e| e.to_string())?;
        assert_eq!(restored, columns);
        assert_eq!(restored.slot_count(), MAX_ENTITY_SLOTS);
        assert_eq!(restored.live_count(), MAX_ENTITY_SLOTS);
        let arena_before = arena.to_snapshot();
        let columns_before = columns.to_snapshot();
        assert_eq!(
            columns.spawn(&mut arena, transform, 0, 0, health.clone()),
            Err(EntityColumnsError::CapacityExceeded)
        );
        assert_eq!(arena.to_snapshot(), arena_before);
        assert_eq!(columns.to_snapshot(), columns_before);
        assert!(columns.despawn(&mut arena, last_id));
        let reused = columns
            .spawn(&mut arena, transform, 0, 0, health.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(reused, EntityId::new(last_slot, 2));
        assert_eq!(columns.live_count(), MAX_ENTITY_SLOTS);
        assert_eq!(columns.slot_count(), MAX_ENTITY_SLOTS);
        assert_all_none(&columns, &arena, last_id);
        assert!(columns.transform(&arena, reused).is_some());

        let mut arena = EntityArena::new();
        let mut columns = EntityColumns::new();
        let id = columns
            .spawn(&mut arena, transform, 4, 5, health.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(id, EntityId::new(0, 1));
        let bypass = arena.alloc().map_err(|e| e.to_string())?;
        assert_eq!(bypass, EntityId::new(1, 1));
        assert_eq!(arena.slot_count(), 2);
        assert_eq!(columns.slot_count(), 1);
        let arena_before = arena.to_snapshot();
        let columns_before = columns.to_snapshot();
        assert_eq!(
            columns.spawn(&mut arena, transform, 4, 5, health.clone()),
            Err(EntityColumnsError::Desynchronized)
        );
        assert_eq!(arena.to_snapshot(), arena_before);
        assert_eq!(columns.to_snapshot(), columns_before);
        assert!(!columns.despawn(&mut arena, id));
        assert!(arena.is_alive(id));
        assert_eq!(arena.to_snapshot(), arena_before);
        assert_eq!(columns.to_snapshot(), columns_before);

        let mut direct_arena = EntityArena::new();
        let direct_id = direct_arena.alloc().map_err(|e| e.to_string())?;
        let mut direct_columns = EntityColumns { slots: vec![None] };
        let direct_before = direct_arena.to_snapshot();
        assert!(!direct_columns.despawn(&mut direct_arena, direct_id));
        assert!(direct_arena.is_alive(direct_id));
        assert_eq!(direct_arena.to_snapshot(), direct_before);
        Ok(())
    }

    #[test]
    fn entity_columns_set_transform_updates_transform_and_fails_closed() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut columns = EntityColumns::new();
        let t0 = EntityTransform::new(
            FixedVec2::new(Fixed::from_raw(10), Fixed::from_raw(20)),
            Fixed::from_raw(30),
            Angle::from_raw(40),
        );
        let t1 = EntityTransform::new(
            FixedVec2::new(Fixed::from_raw(11), Fixed::from_raw(21)),
            Fixed::from_raw(31),
            Angle::from_raw(41),
        );
        let t_new = EntityTransform::new(
            FixedVec2::new(Fixed::from_raw(100), Fixed::from_raw(200)),
            Fixed::from_raw(300),
            Angle::from_raw(400),
        );
        let t1_new = EntityTransform::new(
            FixedVec2::new(Fixed::from_raw(55), Fixed::from_raw(66)),
            Fixed::from_raw(77),
            Angle::from_raw(88),
        );
        let h0 = health_state(100, 100, ArmorId::ArmorDefault)?;
        let h1 = health_state(50, 50, ArmorId::ArmorDefault)?;
        let id0 = columns
            .spawn(&mut arena, t0, 1, 11, h0.clone())
            .map_err(|e| e.to_string())?;
        let id1 = columns
            .spawn(&mut arena, t1, 2, 22, h1.clone())
            .map_err(|e| e.to_string())?;
        assert_eq!(id0, EntityId::new(0, 1));
        assert_eq!(id1, EntityId::new(1, 1));

        columns
            .set_transform(&arena, id0, t_new)
            .map_err(|e| e.to_string())?;
        assert_eq!(columns.transform(&arena, id0), Some(&t_new));
        assert_eq!(columns.owner(&arena, id0), Some(1));
        assert_eq!(columns.template_index(&arena, id0), Some(11));
        assert_eq!(columns.health(&arena, id0), Some(&h0));
        assert_eq!(columns.transform(&arena, id1), Some(&t1));
        assert_eq!(columns.owner(&arena, id1), Some(2));
        assert_eq!(columns.template_index(&arena, id1), Some(22));
        assert_eq!(columns.health(&arena, id1), Some(&h1));

        columns
            .set_transform(&arena, id1, t1_new)
            .map_err(|e| e.to_string())?;
        assert_eq!(columns.transform(&arena, id1), Some(&t1_new));
        assert_eq!(columns.owner(&arena, id1), Some(2));
        assert_eq!(columns.template_index(&arena, id1), Some(22));
        assert_eq!(columns.health(&arena, id1), Some(&h1));

        let columns_before = columns.to_snapshot();
        let arena_before = arena.to_snapshot();
        assert_eq!(
            columns.set_transform(&arena, EntityId::new(0, 2), t_new),
            Err(EntityColumnsError::Desynchronized)
        );
        assert_eq!(columns.to_snapshot(), columns_before);
        assert_eq!(arena.to_snapshot(), arena_before);
        assert_eq!(
            columns.set_transform(&arena, EntityId::new(99, 1), t_new),
            Err(EntityColumnsError::Desynchronized)
        );
        assert_eq!(columns.to_snapshot(), columns_before);
        assert_eq!(arena.to_snapshot(), arena_before);

        assert!(columns.despawn(&mut arena, id1));
        let columns_before = columns.to_snapshot();
        let arena_before = arena.to_snapshot();
        assert_eq!(
            columns.set_transform(&arena, id1, t_new),
            Err(EntityColumnsError::Desynchronized)
        );
        assert_eq!(columns.to_snapshot(), columns_before);
        assert_eq!(arena.to_snapshot(), arena_before);

        let reused = arena.alloc().map_err(|e| e.to_string())?;
        assert_eq!(reused, EntityId::new(1, 2));
        assert_eq!(arena.slot_count(), 2);
        let extra = arena.alloc().map_err(|e| e.to_string())?;
        assert_eq!(extra, EntityId::new(2, 1));
        assert_eq!(arena.slot_count(), 3);
        assert_eq!(columns.slot_count(), 2);
        let columns_before = columns.to_snapshot();
        let arena_before = arena.to_snapshot();
        assert_eq!(
            columns.set_transform(&arena, id0, t_new),
            Err(EntityColumnsError::Desynchronized)
        );
        assert_eq!(columns.to_snapshot(), columns_before);
        assert_eq!(arena.to_snapshot(), arena_before);

        assert_eq!(columns.transform(&arena, id0), Some(&t_new));
        assert_eq!(columns.owner(&arena, id0), Some(1));
        assert_eq!(columns.template_index(&arena, id0), Some(11));
        assert_eq!(columns.health(&arena, id0), Some(&h0));
        Ok(())
    }

    #[test]
    fn entity_columns_apply_damage_and_desync_guards() -> Result<(), String> {
        use crate::combat::{DamageType, UnitKindClass, default_armor_table, default_damage_rules};

        let armor_table = default_armor_table();
        let rules = default_damage_rules();
        let mut arena = EntityArena::new();
        let mut columns = EntityColumns::new();
        let t0 = EntityTransform::new(
            FixedVec2::new(Fixed::from_raw(10), Fixed::from_raw(20)),
            Fixed::from_raw(30),
            Angle::from_raw(40),
        );
        let h0 = health_state(100, 100, ArmorId::ArmorVehicleHeavy)?;
        let id0 = columns
            .spawn(&mut arena, t0, 1, 11, h0)
            .map_err(|e| e.to_string())?;
        let hit = DamageInput {
            damage_type: DamageType::ArmorPiercing,
            base_damage: Fixed::from_raw(4_456_448), // 68 * 65_536
            target_kind: UnitKindClass::Vehicle,
            target_under_construction: false,
            veterancy_level: 0,
            target_has_hazmat: false,
            target_has_composite: false,
            attacker_has_type_bonus: false,
            cohesion_squad_active: false,
            cohesion_iron_active: false,
        };

        let outcome = columns
            .apply_damage(&arena, id0, &hit, &armor_table, &rules, 77)
            .map_err(|e| e.to_string())?;
        assert_eq!(outcome.final_amount.to_raw(), 3_788_008);
        assert_eq!(outcome.hp_before.to_raw(), 6_553_600);
        assert_eq!(outcome.hp_after.to_raw(), 2_765_592);
        assert_eq!(outcome.hp_lost.to_raw(), 3_788_008);
        assert!(outcome.damage_callback);
        assert!(!outcome.died);

        let health = columns
            .health(&arena, id0)
            .ok_or_else(|| "missing health".to_string())?;
        assert_eq!(health.current_hp().to_raw(), 2_765_592);
        assert_eq!(health.last_damage_tick(), 77);
        assert_eq!(health.damage_callback_count(), 1);
        assert_eq!(columns.transform(&arena, id0), Some(&t0));
        assert_eq!(columns.owner(&arena, id0), Some(1));
        assert_eq!(columns.template_index(&arena, id0), Some(11));

        // Stale handle and out-of-range handle fail closed with zero mutation.
        let before = columns.to_snapshot();
        assert_eq!(
            columns.apply_damage(&arena, EntityId::new(0, 2), &hit, &armor_table, &rules, 78),
            Err(EntityColumnsError::Desynchronized)
        );
        assert_eq!(columns.to_snapshot(), before);
        assert_eq!(
            columns.apply_damage(&arena, EntityId::new(5, 1), &hit, &armor_table, &rules, 78),
            Err(EntityColumnsError::Desynchronized)
        );
        assert_eq!(columns.to_snapshot(), before);

        // Despawned entity fails closed with zero mutation.
        assert!(columns.despawn(&mut arena, id0));
        let before_dead = columns.to_snapshot();
        assert_eq!(
            columns.apply_damage(&arena, id0, &hit, &armor_table, &rules, 79),
            Err(EntityColumnsError::Desynchronized)
        );
        assert_eq!(columns.to_snapshot(), before_dead);

        // Desynchronized slot count fails closed with zero mutation.
        let h1 = health_state(100, 100, ArmorId::ArmorDefault)?;
        let id1 = columns
            .spawn(&mut arena, t0, 0, 1, h1)
            .map_err(|e| e.to_string())?;
        let _extra = arena.alloc().map_err(|e| e.to_string())?;
        assert_ne!(columns.slot_count(), arena.slot_count());
        let before_desync = columns.to_snapshot();
        assert_eq!(
            columns.apply_damage(&arena, id1, &hit, &armor_table, &rules, 80),
            Err(EntityColumnsError::Desynchronized)
        );
        assert_eq!(columns.to_snapshot(), before_desync);
        Ok(())
    }
}
