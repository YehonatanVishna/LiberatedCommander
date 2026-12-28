// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic generational entity arena (`EntityId`, `EntityArena`).

use lc_math::CanonicalWriter;
use serde::{Deserialize, Serialize};

pub const MAX_ENTITY_SLOTS: usize = 1 << 16;
pub const ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION: u32 = 1;

/// Generational entity handle. Ordering is `(slot, generation)`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EntityId {
    slot: u32,
    generation: u32,
}

impl EntityId {
    pub const fn new(slot: u32, generation: u32) -> Self {
        Self { slot, generation }
    }

    pub const fn slot(self) -> u32 {
        self.slot
    }

    pub const fn generation(self) -> u32 {
        self.generation
    }
}

impl core::fmt::Display for EntityId {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}:{}", self.slot, self.generation)
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ArenaError {
    CapacityExceeded,
    InvalidSnapshot,
}

impl core::fmt::Display for ArenaError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::CapacityExceeded => write!(f, "entity arena capacity exceeded"),
            Self::InvalidSnapshot => write!(f, "invalid entity arena snapshot"),
        }
    }
}

impl std::error::Error for ArenaError {}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EntitySlot {
    generation: u32,
    alive: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntitySlotSnapshot {
    pub generation: u32,
    pub alive: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityArenaSnapshot {
    pub format_version: u32,
    pub slots: Vec<EntitySlotSnapshot>,
    pub free_list: Vec<u32>,
}

/// Dense generational slot arena with a deterministic LIFO free list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityArena {
    slots: Vec<EntitySlot>,
    free_list: Vec<u32>,
}

impl Default for EntityArena {
    fn default() -> Self {
        Self::new()
    }
}

impl EntityArena {
    pub fn new() -> Self {
        Self {
            slots: Vec::new(),
            free_list: Vec::new(),
        }
    }

    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    pub fn live_count(&self) -> usize {
        self.slots.iter().filter(|slot| slot.alive).count()
    }

    pub fn is_empty(&self) -> bool {
        self.live_count() == 0
    }

    pub fn alloc(&mut self) -> Result<EntityId, ArenaError> {
        if let Some(&top) = self.free_list.last() {
            let idx = usize::try_from(top).map_err(|_| ArenaError::InvalidSnapshot)?;
            let Some(slot) = self.slots.get_mut(idx) else {
                return Err(ArenaError::InvalidSnapshot);
            };
            if slot.alive || slot.generation < 2 {
                return Err(ArenaError::InvalidSnapshot);
            }
            let generation = slot.generation;
            slot.alive = true;
            let removed = self.free_list.pop();
            if removed != Some(top) {
                return Err(ArenaError::InvalidSnapshot);
            }
            return Ok(EntityId::new(top, generation));
        }
        if self.slots.len() >= MAX_ENTITY_SLOTS {
            return Err(ArenaError::CapacityExceeded);
        }
        let slot_idx = u32::try_from(self.slots.len()).map_err(|_| ArenaError::CapacityExceeded)?;
        self.slots.push(EntitySlot {
            generation: 1,
            alive: true,
        });
        Ok(EntityId::new(slot_idx, 1))
    }

    pub fn free(&mut self, id: EntityId) -> bool {
        let Ok(idx) = usize::try_from(id.slot()) else {
            return false;
        };
        let Some(slot) = self.slots.get_mut(idx) else {
            return false;
        };
        if !slot.alive || slot.generation != id.generation() {
            return false;
        }
        slot.alive = false;
        if slot.generation < u32::MAX {
            slot.generation += 1;
            self.free_list.push(id.slot());
        }
        true
    }

    pub fn is_alive(&self, id: EntityId) -> bool {
        let Ok(idx) = usize::try_from(id.slot()) else {
            return false;
        };
        self.slots
            .get(idx)
            .is_some_and(|slot| slot.alive && slot.generation == id.generation())
    }

    pub fn iter_alive(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.slots
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.alive)
            .filter_map(|(idx, slot)| {
                u32::try_from(idx)
                    .ok()
                    .map(|slot_idx| EntityId::new(slot_idx, slot.generation))
            })
    }

    pub fn write_canonical(&self, w: &mut CanonicalWriter) {
        w.write_u32(u32::try_from(self.slots.len()).unwrap_or(u32::MAX));
        for slot in &self.slots {
            w.write_u32(slot.generation);
            w.write_bool(slot.alive);
        }
        w.write_u32(u32::try_from(self.free_list.len()).unwrap_or(u32::MAX));
        for &slot_idx in &self.free_list {
            w.write_u32(slot_idx);
        }
    }

    pub fn to_snapshot(&self) -> EntityArenaSnapshot {
        EntityArenaSnapshot {
            format_version: ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION,
            slots: self
                .slots
                .iter()
                .map(|slot| EntitySlotSnapshot {
                    generation: slot.generation,
                    alive: slot.alive,
                })
                .collect(),
            free_list: self.free_list.clone(),
        }
    }

    pub fn from_snapshot(snap: &EntityArenaSnapshot) -> Result<Self, ArenaError> {
        if snap.format_version != ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION {
            return Err(ArenaError::InvalidSnapshot);
        }
        if snap.slots.len() > MAX_ENTITY_SLOTS || snap.free_list.len() > snap.slots.len() {
            return Err(ArenaError::InvalidSnapshot);
        }
        if snap.slots.iter().any(|slot| slot.generation == 0) {
            return Err(ArenaError::InvalidSnapshot);
        }
        let mut in_free = vec![false; snap.slots.len()];
        for &raw_idx in &snap.free_list {
            let idx = usize::try_from(raw_idx).map_err(|_| ArenaError::InvalidSnapshot)?;
            let Some(slot) = snap.slots.get(idx) else {
                return Err(ArenaError::InvalidSnapshot);
            };
            let Some(flag) = in_free.get_mut(idx) else {
                return Err(ArenaError::InvalidSnapshot);
            };
            if *flag || slot.alive || slot.generation < 2 {
                return Err(ArenaError::InvalidSnapshot);
            }
            *flag = true;
        }
        for (idx, slot) in snap.slots.iter().enumerate() {
            if !slot.alive {
                let Some(&in_free_slot) = in_free.get(idx) else {
                    return Err(ArenaError::InvalidSnapshot);
                };
                if !in_free_slot && slot.generation != u32::MAX {
                    return Err(ArenaError::InvalidSnapshot);
                }
            }
        }
        Ok(Self {
            slots: snap
                .slots
                .iter()
                .map(|slot| EntitySlot {
                    generation: slot.generation,
                    alive: slot.alive,
                })
                .collect(),
            free_list: snap.free_list.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_id_orders_by_slot_then_generation_and_displays() {
        let low = EntityId::new(0, 2);
        let high = EntityId::new(1, 1);
        assert!(low < high);
        assert!(EntityId::new(2, 1) < EntityId::new(2, 2));
        assert_eq!(EntityId::new(5, 9).slot(), 5);
        assert_eq!(EntityId::new(5, 9).generation(), 9);
        assert_eq!(format!("{}", EntityId::new(5, 9)), "5:9");
        let mut ids = [
            EntityId::new(2, 1),
            EntityId::new(1, 5),
            EntityId::new(2, 0),
        ];
        ids.sort();
        assert_eq!(
            ids,
            [
                EntityId::new(1, 5),
                EntityId::new(2, 0),
                EntityId::new(2, 1),
            ]
        );
    }

    #[test]
    fn arena_alloc_free_roundtrip_snapshot_and_canonical_bytes() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let first = arena.alloc().map_err(|e| e.to_string())?;
        let second = arena.alloc().map_err(|e| e.to_string())?;
        assert_eq!(first, EntityId::new(0, 1));
        assert_eq!(second, EntityId::new(1, 1));
        assert!(arena.free(second));
        assert_eq!(arena.slot_count(), 2);
        assert_eq!(arena.live_count(), 1);
        let snap = arena.to_snapshot();
        let expected = EntityArenaSnapshot {
            format_version: ENTITY_ARENA_SNAPSHOT_FORMAT_VERSION,
            slots: vec![
                EntitySlotSnapshot {
                    generation: 1,
                    alive: true,
                },
                EntitySlotSnapshot {
                    generation: 2,
                    alive: false,
                },
            ],
            free_list: vec![1],
        };
        assert_eq!(snap, expected);
        let restored = EntityArena::from_snapshot(&snap).map_err(|e| e.to_string())?;
        assert_eq!(restored, arena);
        let mut w = CanonicalWriter::new();
        arena.write_canonical(&mut w);
        let expected_bytes: Vec<u8> = vec![
            2, 0, 0, 0, // slot count
            1, 0, 0, 0, 1, // slot 0: generation 1, alive
            2, 0, 0, 0, 0, // slot 1: generation 2, dead
            1, 0, 0, 0, // free-list count
            1, 0, 0, 0, // free-list top [1]
        ];
        assert_eq!(w.as_slice(), expected_bytes.as_slice());
        Ok(())
    }

    #[test]
    fn arena_capacity_enforced_at_max_entity_slots() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut last_id = EntityId::new(0, 0);
        for i in 0..MAX_ENTITY_SLOTS {
            let id = arena.alloc().map_err(|e| e.to_string())?;
            let slot = u32::try_from(i).map_err(|_| "slot index must fit u32".to_string())?;
            assert_eq!(id, EntityId::new(slot, 1));
            last_id = id;
        }
        assert_eq!(arena.slot_count(), MAX_ENTITY_SLOTS);
        assert_eq!(arena.live_count(), MAX_ENTITY_SLOTS);
        let snap = arena.to_snapshot();
        let restored = EntityArena::from_snapshot(&snap);
        assert_eq!(restored, Ok(arena.clone()));
        assert_eq!(arena.alloc(), Err(ArenaError::CapacityExceeded));
        assert!(arena.free(last_id));
        let reused = arena.alloc().map_err(|e| e.to_string())?;
        let expected_slot = u32::try_from(MAX_ENTITY_SLOTS - 1)
            .map_err(|_| "slot index must fit u32".to_string())?;
        assert_eq!(reused, EntityId::new(expected_slot, 2));
        assert_eq!(arena.slot_count(), MAX_ENTITY_SLOTS);
        assert_eq!(arena.live_count(), MAX_ENTITY_SLOTS);
        Ok(())
    }

    #[test]
    fn arena_alloc_rejects_corrupt_free_list_without_mutating() {
        let cases = [
            EntityArena {
                slots: vec![EntitySlot {
                    generation: 1,
                    alive: false,
                }],
                free_list: vec![0],
            },
            EntityArena {
                slots: vec![EntitySlot {
                    generation: 2,
                    alive: true,
                }],
                free_list: vec![0],
            },
            EntityArena {
                slots: vec![EntitySlot {
                    generation: 2,
                    alive: false,
                }],
                free_list: vec![1],
            },
            EntityArena {
                slots: vec![EntitySlot {
                    generation: 2,
                    alive: false,
                }],
                free_list: vec![u32::MAX],
            },
        ];
        for mut arena in cases {
            let before_arena = arena.clone();
            let before_snap = arena.to_snapshot();
            let mut before_writer = CanonicalWriter::new();
            arena.write_canonical(&mut before_writer);
            let before_bytes = before_writer.as_slice().to_vec();
            assert_eq!(arena.alloc(), Err(ArenaError::InvalidSnapshot));
            assert_eq!(arena, before_arena);
            assert_eq!(arena.to_snapshot(), before_snap);
            let mut after_writer = CanonicalWriter::new();
            arena.write_canonical(&mut after_writer);
            assert_eq!(after_writer.as_slice(), before_bytes.as_slice());
        }
    }
}
