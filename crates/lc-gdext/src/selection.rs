// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use godot::builtin::{GString, PackedInt32Array};
use godot::classes::{INode, Node};
use godot::prelude::*;

use lc_data::{ObjectTemplateDef, ObjectsTable};

use crate::SimRoot;
use crate::data_catalog::DataCatalog;

pub const MAX_SELECTION_SLOTS: usize = lc_sim::MAX_ENTITY_SLOTS; // 65_536

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SelectionError {
    InvalidSlot,
    SlotNotSelected,
}

impl fmt::Display for SelectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSlot => f.write_str("invalid selection slot"),
            Self::SlotNotSelected => f.write_str("selection slot is not selected"),
        }
    }
}

impl std::error::Error for SelectionError {}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectionState {
    selected: BTreeSet<u32>,
    primary: Option<u32>,
    attack_move_mode: bool,
}

impl SelectionState {
    pub fn new() -> Self {
        Self {
            selected: BTreeSet::new(),
            primary: None,
            attack_move_mode: false,
        }
    }

    pub fn clear(&mut self) {
        self.selected.clear();
        self.primary = None;
    }

    pub fn select_slot(&mut self, slot: u32) -> Result<(), SelectionError> {
        if !usize::try_from(slot)
            .ok()
            .is_some_and(|value| value < MAX_SELECTION_SLOTS)
        {
            return Err(SelectionError::InvalidSlot);
        }
        self.selected.clear();
        self.selected.insert(slot);
        self.primary = Some(slot);
        Ok(())
    }

    pub fn toggle_slot(&mut self, slot: u32) -> Result<(), SelectionError> {
        if !usize::try_from(slot)
            .ok()
            .is_some_and(|value| value < MAX_SELECTION_SLOTS)
        {
            return Err(SelectionError::InvalidSlot);
        }
        if self.selected.contains(&slot) {
            self.selected.remove(&slot);
            if self.primary == Some(slot) {
                self.primary = self.selected.iter().copied().next();
            }
        } else {
            self.selected.insert(slot);
            if self.primary.is_none() {
                self.primary = Some(slot);
            }
        }
        Ok(())
    }

    pub fn replace_with(&mut self, slots: &[u32]) -> Result<(), SelectionError> {
        for slot in slots {
            if !usize::try_from(*slot)
                .ok()
                .is_some_and(|value| value < MAX_SELECTION_SLOTS)
            {
                return Err(SelectionError::InvalidSlot);
            }
        }
        let mut selected = BTreeSet::new();
        for slot in slots {
            selected.insert(*slot);
        }
        self.selected = selected;
        self.primary = slots.first().copied();
        Ok(())
    }

    pub fn add_slots(&mut self, slots: &[u32]) -> Result<(), SelectionError> {
        for slot in slots {
            if !usize::try_from(*slot)
                .ok()
                .is_some_and(|value| value < MAX_SELECTION_SLOTS)
            {
                return Err(SelectionError::InvalidSlot);
            }
        }
        if slots.is_empty() {
            return Ok(());
        }
        let was_none = self.primary.is_none();
        let first = slots[0];
        for slot in slots {
            self.selected.insert(*slot);
        }
        if was_none {
            self.primary = Some(first);
        }
        Ok(())
    }

    pub fn is_selected(&self, slot: u32) -> bool {
        self.selected.contains(&slot)
    }

    pub fn selected_slots(&self) -> Vec<u32> {
        self.selected.iter().copied().collect()
    }

    pub fn selected_count(&self) -> usize {
        self.selected.len()
    }

    pub fn primary_slot(&self) -> Option<u32> {
        self.primary
    }

    pub fn set_primary_slot(&mut self, slot: u32) -> Result<(), SelectionError> {
        if !usize::try_from(slot)
            .ok()
            .is_some_and(|value| value < MAX_SELECTION_SLOTS)
        {
            return Err(SelectionError::InvalidSlot);
        }
        if !self.selected.contains(&slot) {
            return Err(SelectionError::SlotNotSelected);
        }
        self.primary = Some(slot);
        Ok(())
    }

    pub fn set_attack_move_mode(&mut self, active: bool) {
        self.attack_move_mode = active;
    }

    pub fn attack_move_mode(&self) -> bool {
        self.attack_move_mode
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ContextOrderKind {
    #[default]
    None,
    Move,
    Attack,
    ForceAttack,
    AttackMove,
    Repair,
    Capture,
    Garrison,
    EnterTransport,
    Dock,
    Harvest,
}

impl ContextOrderKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Move => "Move",
            Self::Attack => "Attack",
            Self::ForceAttack => "ForceAttack",
            Self::AttackMove => "AttackMove",
            Self::Repair => "Repair",
            Self::Capture => "Capture",
            Self::Garrison => "Garrison",
            Self::EnterTransport => "EnterTransport",
            Self::Dock => "Dock",
            Self::Harvest => "Harvest",
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ContextModifiers {
    pub force_attack: bool,
    pub capture_unlocked: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ContextEntity {
    pub entity_slot: u32,
    pub owner: u32,
    pub template_index: u16,
    pub damaged: bool,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ContextResolution {
    pub kind: ContextOrderKind,
    pub target_entity_slot: Option<u32>,
}

impl ContextResolution {
    pub const fn none() -> Self {
        Self {
            kind: ContextOrderKind::None,
            target_entity_slot: None,
        }
    }
}

pub fn object_template_by_index(
    objects: &ObjectsTable,
    template_index: u16,
) -> Option<&ObjectTemplateDef> {
    objects.objects.values().nth(usize::from(template_index))
}

pub fn resolve_context_order(
    objects: &ObjectsTable,
    selected_entities: &[ContextEntity],
    hovered_entity: Option<ContextEntity>,
    has_terrain_target: bool,
    local_player: u32,
    attack_move_mode: bool,
    modifiers: ContextModifiers,
) -> ContextResolution {
    let mut controllable: Vec<&ContextEntity> = Vec::new();
    for entity in selected_entities {
        if entity.owner != local_player {
            continue;
        }
        let Some(template) = object_template_by_index(objects, entity.template_index) else {
            continue;
        };
        if !template.kind_of.iter().any(|kind| kind == "SELECTABLE") {
            continue;
        }
        controllable.push(entity);
    }
    if controllable.is_empty() {
        return ContextResolution::none();
    }

    let any_can_heal = controllable.iter().any(|entity| {
        object_template_by_index(objects, entity.template_index)
            .map(|template| template.can_heal)
            .unwrap_or(false)
    });
    let any_can_capture = controllable.iter().any(|entity| {
        object_template_by_index(objects, entity.template_index)
            .map(|template| template.can_capture)
            .unwrap_or(false)
    });
    let any_infantry = controllable.iter().any(|entity| {
        object_template_by_index(objects, entity.template_index)
            .map(|template| template.kind_of.iter().any(|kind| kind == "INFANTRY"))
            .unwrap_or(false)
    });
    let any_harvester = controllable.iter().any(|entity| {
        object_template_by_index(objects, entity.template_index)
            .map(|template| template.kind_of.iter().any(|kind| kind == "HARVESTER"))
            .unwrap_or(false)
    });

    if let Some(hovered) = hovered_entity
        && let Some(template) = object_template_by_index(objects, hovered.template_index)
    {
        let neutral = template.side == "Civilian";
        let enemy = !neutral && hovered.owner != local_player;
        let friendly = !neutral && hovered.owner == local_player;

        if enemy {
            let kind = if modifiers.force_attack {
                ContextOrderKind::ForceAttack
            } else {
                ContextOrderKind::Attack
            };
            return ContextResolution {
                kind,
                target_entity_slot: Some(hovered.entity_slot),
            };
        }
        if friendly && hovered.damaged && any_can_heal {
            return ContextResolution {
                kind: ContextOrderKind::Repair,
                target_entity_slot: Some(hovered.entity_slot),
            };
        }
        if friendly
            && template.transport_slots > 0
            && template.kind_of.iter().any(|kind| kind == "TRANSPORT")
            && any_infantry
        {
            return ContextResolution {
                kind: ContextOrderKind::EnterTransport,
                target_entity_slot: Some(hovered.entity_slot),
            };
        }
        if neutral
            && template.kind_of.iter().any(|kind| kind == "CAPTURABLE")
            && any_can_capture
            && modifiers.capture_unlocked
        {
            return ContextResolution {
                kind: ContextOrderKind::Capture,
                target_entity_slot: Some(hovered.entity_slot),
            };
        }
        if template.is_garrison && template.garrison_max > 0 && any_infantry {
            return ContextResolution {
                kind: ContextOrderKind::Garrison,
                target_entity_slot: Some(hovered.entity_slot),
            };
        }
        if template.kind_of.iter().any(|kind| kind == "SUPPLY_SOURCE") && any_harvester {
            return ContextResolution {
                kind: ContextOrderKind::Dock,
                target_entity_slot: Some(hovered.entity_slot),
            };
        }
        if template.is_supply_center && any_harvester {
            return ContextResolution {
                kind: ContextOrderKind::Harvest,
                target_entity_slot: Some(hovered.entity_slot),
            };
        }
    }

    if has_terrain_target {
        let kind = if attack_move_mode {
            ContextOrderKind::AttackMove
        } else {
            ContextOrderKind::Move
        };
        return ContextResolution {
            kind,
            target_entity_slot: None,
        };
    }
    ContextResolution::none()
}

#[derive(GodotClass)]
#[class(base=Node)]
pub struct SelectionController {
    state: SelectionState,
    capture_unlocked: bool,
    last_context_kind: ContextOrderKind,
    last_context_target_slot: Option<u32>,
    last_error: String,
    base: Base<Node>,
}

#[godot_api]
impl INode for SelectionController {
    fn init(base: Base<Node>) -> Self {
        Self {
            state: SelectionState::new(),
            capture_unlocked: false,
            last_context_kind: ContextOrderKind::None,
            last_context_target_slot: None,
            last_error: String::new(),
            base,
        }
    }
}

impl SelectionController {
    fn validate_slot(slot: i64) -> Result<u32, SelectionError> {
        if slot < 0 {
            return Err(SelectionError::InvalidSlot);
        }
        let slot_u32 = u32::try_from(slot).map_err(|_| SelectionError::InvalidSlot)?;
        if !usize::try_from(slot_u32)
            .ok()
            .is_some_and(|value| value < MAX_SELECTION_SLOTS)
        {
            return Err(SelectionError::InvalidSlot);
        }
        Ok(slot_u32)
    }

    fn clear_cached_context(&mut self) {
        self.last_context_kind = ContextOrderKind::None;
        self.last_context_target_slot = None;
    }

    fn convert_packed_slots(slots: &PackedInt32Array) -> Result<Vec<u32>, SelectionError> {
        let mut converted = Vec::with_capacity(slots.len());
        for value in slots.as_slice() {
            let as_i64 = i64::from(*value);
            converted.push(Self::validate_slot(as_i64)?);
        }
        Ok(converted)
    }
}

#[godot_api]
impl SelectionController {
    #[func]
    pub fn clear_selection(&mut self) {
        self.state.clear();
        self.last_error.clear();
        self.clear_cached_context();
    }

    #[func]
    pub fn select_slot(&mut self, slot: i64) -> bool {
        let slot_u32 = match Self::validate_slot(slot) {
            Ok(value) => value,
            Err(error) => {
                self.last_error = error.to_string();
                return false;
            }
        };
        match self.state.select_slot(slot_u32) {
            Ok(()) => {
                self.last_error.clear();
                self.clear_cached_context();
                true
            }
            Err(error) => {
                self.last_error = error.to_string();
                false
            }
        }
    }

    #[func]
    pub fn toggle_slot(&mut self, slot: i64) -> bool {
        let slot_u32 = match Self::validate_slot(slot) {
            Ok(value) => value,
            Err(error) => {
                self.last_error = error.to_string();
                return false;
            }
        };
        match self.state.toggle_slot(slot_u32) {
            Ok(()) => {
                self.last_error.clear();
                self.clear_cached_context();
                true
            }
            Err(error) => {
                self.last_error = error.to_string();
                false
            }
        }
    }

    #[func]
    pub fn replace_selection(&mut self, slots: PackedInt32Array) -> bool {
        let converted = match Self::convert_packed_slots(&slots) {
            Ok(values) => values,
            Err(error) => {
                self.last_error = error.to_string();
                return false;
            }
        };
        match self.state.replace_with(&converted) {
            Ok(()) => {
                self.last_error.clear();
                self.clear_cached_context();
                true
            }
            Err(error) => {
                self.last_error = error.to_string();
                false
            }
        }
    }

    #[func]
    pub fn add_to_selection(&mut self, slots: PackedInt32Array) -> bool {
        let converted = match Self::convert_packed_slots(&slots) {
            Ok(values) => values,
            Err(error) => {
                self.last_error = error.to_string();
                return false;
            }
        };
        match self.state.add_slots(&converted) {
            Ok(()) => {
                self.last_error.clear();
                self.clear_cached_context();
                true
            }
            Err(error) => {
                self.last_error = error.to_string();
                false
            }
        }
    }

    #[func]
    pub fn is_selected(&self, slot: i64) -> bool {
        if slot < 0 {
            return false;
        }
        let Ok(slot_u32) = u32::try_from(slot) else {
            return false;
        };
        if !usize::try_from(slot_u32)
            .ok()
            .is_some_and(|value| value < MAX_SELECTION_SLOTS)
        {
            return false;
        }
        self.state.is_selected(slot_u32)
    }

    #[func]
    pub fn get_selected_count(&self) -> i64 {
        i64::try_from(self.state.selected_count()).unwrap_or(i64::MAX)
    }

    #[func]
    pub fn get_selected_slots(&self) -> PackedInt32Array {
        let packed: PackedInt32Array = self
            .state
            .selected_slots()
            .into_iter()
            .map(|slot| i32::try_from(slot).unwrap_or(0))
            .collect();
        packed
    }

    #[func]
    pub fn get_primary_slot(&self) -> i64 {
        match self.state.primary_slot() {
            Some(slot) => i64::from(slot),
            None => -1,
        }
    }

    #[func]
    pub fn set_primary_slot(&mut self, slot: i64) -> bool {
        let slot_u32 = match Self::validate_slot(slot) {
            Ok(value) => value,
            Err(error) => {
                self.last_error = error.to_string();
                return false;
            }
        };
        match self.state.set_primary_slot(slot_u32) {
            Ok(()) => {
                self.last_error.clear();
                self.clear_cached_context();
                true
            }
            Err(error) => {
                self.last_error = error.to_string();
                false
            }
        }
    }

    #[func]
    pub fn set_attack_move_mode(&mut self, active: bool) {
        self.state.set_attack_move_mode(active);
        self.last_error.clear();
        self.clear_cached_context();
    }

    #[func]
    pub fn get_attack_move_mode(&self) -> bool {
        self.state.attack_move_mode()
    }

    #[func]
    pub fn set_capture_unlocked(&mut self, active: bool) {
        self.capture_unlocked = active;
        self.last_error.clear();
        self.clear_cached_context();
    }

    #[func]
    pub fn get_capture_unlocked(&self) -> bool {
        self.capture_unlocked
    }

    #[func]
    pub fn resolve_context(
        &mut self,
        sim: Gd<SimRoot>,
        catalog: Gd<DataCatalog>,
        hovered_entity_slot: i64,
        has_terrain_target: bool,
        local_player: i64,
        force_attack: bool,
    ) -> GString {
        let objects = {
            let catalog_ref = catalog.bind();
            match catalog_ref.database() {
                None => {
                    self.last_error = "data catalog has no loaded database".to_string();
                    return GString::from("");
                }
                Some(db) => db.objects.clone(),
            }
        };

        let local_player_u32 = match u32::try_from(local_player) {
            Ok(value) => value,
            Err(_) => {
                self.last_error = "invalid local player".to_string();
                return GString::from("");
            }
        };

        let hovered_slot: Option<u32> = if hovered_entity_slot == -1 {
            None
        } else if hovered_entity_slot < 0 {
            self.last_error = "invalid hovered entity slot".to_string();
            return GString::from("");
        } else {
            match u32::try_from(hovered_entity_slot) {
                Ok(value) => Some(value),
                Err(_) => {
                    self.last_error = "invalid hovered entity slot".to_string();
                    return GString::from("");
                }
            }
        };

        let build_result: Result<(Vec<ContextEntity>, Option<ContextEntity>), String> = (|| {
            let sim_ref = sim.bind();
            let world = sim_ref.world();
            if world.treasury_credits(local_player_u32).is_none() {
                return Err("invalid local player".to_string());
            }
            let mut entity_map: BTreeMap<u32, ContextEntity> = BTreeMap::new();
            for id in world.live_entities() {
                let Some(owner) = world.entity_owner(id) else {
                    continue;
                };
                let Some(template_index) = world.entity_template_index(id) else {
                    continue;
                };
                let damaged = world
                    .entity_health(id)
                    .is_some_and(|health| health.current_hp() < health.max_hp());
                entity_map.insert(
                    id.slot(),
                    ContextEntity {
                        entity_slot: id.slot(),
                        owner,
                        template_index,
                        damaged,
                    },
                );
            }
            let selected_entities: Vec<ContextEntity> = self
                .state
                .selected_slots()
                .into_iter()
                .filter_map(|slot| entity_map.get(&slot).copied())
                .collect();
            let hovered_entity = hovered_slot.and_then(|slot| entity_map.get(&slot).copied());
            Ok((selected_entities, hovered_entity))
        })(
        );

        let (selected_entities, hovered_entity) = match build_result {
            Ok(value) => value,
            Err(message) => {
                self.last_error = message;
                return GString::from("");
            }
        };

        let resolution = resolve_context_order(
            &objects,
            &selected_entities,
            hovered_entity,
            has_terrain_target,
            local_player_u32,
            self.state.attack_move_mode(),
            ContextModifiers {
                force_attack,
                capture_unlocked: self.capture_unlocked,
            },
        );
        self.last_context_kind = resolution.kind;
        self.last_context_target_slot = resolution.target_entity_slot;
        self.last_error.clear();
        GString::from(resolution.kind.name())
    }

    #[func]
    pub fn get_context_kind(&self) -> GString {
        GString::from(self.last_context_kind.name())
    }

    #[func]
    pub fn get_context_target_slot(&self) -> i64 {
        match self.last_context_target_slot {
            Some(slot) => i64::from(slot),
            None => -1,
        }
    }

    #[func]
    pub fn get_last_error(&self) -> GString {
        GString::from(self.last_error.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lc_data::ObjectsTable;

    const OBJECTS_BYTES: &[u8] = include_bytes!("../../lc-data/tests/fixtures/data/objects.data");

    fn fixture_objects() -> Result<ObjectsTable, String> {
        serde_json::from_slice(OBJECTS_BYTES).map_err(|error| error.to_string())
    }

    fn entity(slot: u32, owner: u32, template_index: u16, damaged: bool) -> ContextEntity {
        ContextEntity {
            entity_slot: slot,
            owner,
            template_index,
            damaged,
        }
    }

    #[test]
    fn selection_state_select_slot_and_replace_dedupe_primary_rules() -> Result<(), String> {
        let mut state = SelectionState::new();
        assert_eq!(state, SelectionState::default());
        assert!(state.selected_slots().is_empty());
        assert_eq!(state.primary_slot(), None);
        assert!(!state.attack_move_mode());

        state.select_slot(4).map_err(|error| error.to_string())?;
        assert_eq!(state.selected_slots(), vec![4]);
        assert_eq!(state.primary_slot(), Some(4));
        assert_eq!(state.selected_count(), 1);
        assert!(state.is_selected(4));

        state
            .replace_with(&[3, 1, 3])
            .map_err(|error| error.to_string())?;
        assert_eq!(state.selected_slots(), vec![1, 3]);
        assert_eq!(state.primary_slot(), Some(3));
        assert_eq!(state.selected_count(), 2);

        state.replace_with(&[]).map_err(|error| error.to_string())?;
        assert!(state.selected_slots().is_empty());
        assert_eq!(state.primary_slot(), None);

        state.clear();
        let before = state.clone();
        for bad in [
            MAX_SELECTION_SLOTS as u32,
            (MAX_SELECTION_SLOTS + 1) as u32,
            u32::MAX,
        ] {
            assert_eq!(state.select_slot(bad), Err(SelectionError::InvalidSlot));
            assert_eq!(state.replace_with(&[bad]), Err(SelectionError::InvalidSlot));
        }
        assert_eq!(state, before);
        Ok(())
    }

    #[test]
    fn selection_state_add_toggle_primary_and_mode_invariants() -> Result<(), String> {
        let mut state = SelectionState::new();
        state.toggle_slot(2).map_err(|error| error.to_string())?;
        assert_eq!(state.primary_slot(), Some(2));
        state.toggle_slot(5).map_err(|error| error.to_string())?;
        assert_eq!(state.selected_slots(), vec![2, 5]);
        assert_eq!(state.primary_slot(), Some(2));

        state
            .add_slots(&[1, 5, 1])
            .map_err(|error| error.to_string())?;
        assert_eq!(state.selected_slots(), vec![1, 2, 5]);
        assert_eq!(state.primary_slot(), Some(2));

        let mut empty_state = SelectionState::new();
        empty_state
            .add_slots(&[7, 9])
            .map_err(|error| error.to_string())?;
        assert_eq!(empty_state.selected_slots(), vec![7, 9]);
        assert_eq!(empty_state.primary_slot(), Some(7));

        state.toggle_slot(2).map_err(|error| error.to_string())?;
        assert_eq!(state.selected_slots(), vec![1, 5]);
        assert_eq!(state.primary_slot(), Some(1));

        state.toggle_slot(1).map_err(|error| error.to_string())?;
        state.toggle_slot(5).map_err(|error| error.to_string())?;
        assert!(state.selected_slots().is_empty());
        assert_eq!(state.primary_slot(), None);

        assert_eq!(
            state.set_primary_slot(5),
            Err(SelectionError::SlotNotSelected)
        );
        state.select_slot(5).map_err(|error| error.to_string())?;
        state
            .set_primary_slot(5)
            .map_err(|error| error.to_string())?;
        assert_eq!(state.primary_slot(), Some(5));

        state.set_attack_move_mode(true);
        assert!(state.attack_move_mode());
        state.clear();
        assert!(state.attack_move_mode());
        state.select_slot(1).map_err(|error| error.to_string())?;
        assert!(state.attack_move_mode());
        state.toggle_slot(2).map_err(|error| error.to_string())?;
        assert!(state.attack_move_mode());

        assert_eq!(SelectionState::default(), SelectionState::new());
        Ok(())
    }

    #[test]
    fn selection_state_rejects_invalid_slots_atomically_and_error_text() -> Result<(), String> {
        let mut state = SelectionState::new();
        state.select_slot(1).map_err(|error| error.to_string())?;
        state
            .set_primary_slot(1)
            .map_err(|error| error.to_string())?;
        let before_selected = state.selected_slots();
        let before_primary = state.primary_slot();

        for method in [0_u8, 1, 2, 3, 4] {
            let mut cloned = state.clone();
            let result = match method {
                0 => cloned.select_slot(MAX_SELECTION_SLOTS as u32),
                1 => cloned.toggle_slot(MAX_SELECTION_SLOTS as u32),
                2 => cloned.replace_with(&[MAX_SELECTION_SLOTS as u32]),
                3 => cloned.add_slots(&[MAX_SELECTION_SLOTS as u32]),
                _ => cloned.set_primary_slot(MAX_SELECTION_SLOTS as u32),
            };
            assert_eq!(result, Err(SelectionError::InvalidSlot));
        }

        for bad in [
            MAX_SELECTION_SLOTS as u32,
            (MAX_SELECTION_SLOTS + 1) as u32,
            u32::MAX,
        ] {
            assert_eq!(state.select_slot(bad), Err(SelectionError::InvalidSlot));
            assert_eq!(state.toggle_slot(bad), Err(SelectionError::InvalidSlot));
            assert_eq!(state.replace_with(&[bad]), Err(SelectionError::InvalidSlot));
            assert_eq!(state.add_slots(&[bad]), Err(SelectionError::InvalidSlot));
            assert_eq!(
                state.set_primary_slot(bad),
                Err(SelectionError::InvalidSlot)
            );
        }

        let mixed_result = state.replace_with(&[0, MAX_SELECTION_SLOTS as u32]);
        assert_eq!(mixed_result, Err(SelectionError::InvalidSlot));
        assert_eq!(state.selected_slots(), before_selected);
        assert_eq!(state.primary_slot(), before_primary);

        let unselected_result = state.set_primary_slot(2);
        assert_eq!(unselected_result, Err(SelectionError::SlotNotSelected));
        assert_eq!(state.primary_slot(), before_primary);

        assert_eq!(
            SelectionError::InvalidSlot.to_string(),
            "invalid selection slot"
        );
        assert_eq!(
            SelectionError::SlotNotSelected.to_string(),
            "selection slot is not selected"
        );
        let err: &dyn std::error::Error = &SelectionError::InvalidSlot;
        assert!(err.source().is_none());
        Ok(())
    }

    #[test]
    fn object_template_by_index_matches_fixture_ordering() -> Result<(), String> {
        let objects = fixture_objects()?;
        assert_eq!(objects.objects.len(), 92);

        let checks = [
            (0_u16, "CivilianBuilding01"),
            (5, "CoalitionAmbulance"),
            (7, "CoalitionAssaultTrooper"),
            (15, "CoalitionMBT"),
            (18, "CoalitionReconBuggy"),
            (23, "CoalitionSupplyDepot"),
            (25, "CoalitionSupplyVTOL"),
            (27, "DefaultThingTemplate"),
            (61, "SupplyDock"),
            (75, "SyndicateMBT"),
            (80, "SyndicateShockTrooper"),
            (87, "TechHospital"),
            (86, "TechArtilleryPlatform"),
        ];
        for (index, name) in checks {
            let template = object_template_by_index(&objects, index)
                .ok_or_else(|| format!("missing template at {index}"))?;
            assert_eq!(template.name, name);
        }
        assert!(object_template_by_index(&objects, 92).is_none());
        assert!(object_template_by_index(&objects, u16::MAX).is_none());

        let trooper = object_template_by_index(&objects, 7).ok_or("missing trooper")?;
        assert!(trooper.can_capture);
        let ambulance = object_template_by_index(&objects, 5).ok_or("missing ambulance")?;
        assert!(ambulance.can_heal);
        let civilian = object_template_by_index(&objects, 0).ok_or("missing civilian")?;
        assert!(civilian.is_garrison);
        assert_eq!(civilian.garrison_max, 6);
        let supply_dock = object_template_by_index(&objects, 61).ok_or("missing supply dock")?;
        assert!(
            supply_dock
                .kind_of
                .iter()
                .any(|kind| kind == "SUPPLY_SOURCE")
        );
        let supply_depot = object_template_by_index(&objects, 23).ok_or("missing supply depot")?;
        assert!(supply_depot.is_supply_center);
        Ok(())
    }

    #[test]
    fn context_resolution_enemy_modifiers_and_controllable_gate() -> Result<(), String> {
        let objects = fixture_objects()?;

        let hovered_enemy = entity(1, 1, 75, false);

        let empty: Vec<ContextEntity> = Vec::new();
        let result = resolve_context_order(
            &objects,
            &empty,
            Some(hovered_enemy),
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(result, ContextResolution::none());

        let civilian_local = entity(0, 0, 0, false);
        let invalid_template = entity(2, 0, u16::MAX, false);
        let selected_enemy_owner = entity(3, 1, 15, false);
        let result = resolve_context_order(
            &objects,
            &[civilian_local, invalid_template, selected_enemy_owner],
            Some(hovered_enemy),
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(result, ContextResolution::none());

        let mbt = entity(0, 0, 15, false);
        let result = resolve_context_order(
            &objects,
            &[mbt],
            Some(hovered_enemy),
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Attack,
                target_entity_slot: Some(1),
            }
        );

        let result = resolve_context_order(
            &objects,
            &[mbt],
            Some(hovered_enemy),
            true,
            0,
            true,
            ContextModifiers {
                force_attack: true,
                capture_unlocked: false,
            },
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::ForceAttack,
                target_entity_slot: Some(1),
            }
        );

        let trooper = entity(2, 0, 7, false);
        let result = resolve_context_order(
            &objects,
            &[trooper],
            Some(hovered_enemy),
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Attack,
                target_entity_slot: Some(1),
            }
        );

        let hovered_civilian = entity(0, 1, 0, false);
        let result = resolve_context_order(
            &objects,
            &[entity(0, 0, 15, false)],
            Some(hovered_civilian),
            false,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(result, ContextResolution::none());

        let result = resolve_context_order(
            &objects,
            &[entity(0, 0, 15, false)],
            Some(hovered_civilian),
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Move,
                target_entity_slot: None,
            }
        );
        Ok(())
    }

    #[test]
    fn context_resolution_repair_and_transport_priorities() -> Result<(), String> {
        let objects = fixture_objects()?;

        let ambulance = entity(5, 0, 5, false);
        let damaged_mbt = entity(1, 0, 15, true);
        let result = resolve_context_order(
            &objects,
            &[ambulance],
            Some(damaged_mbt),
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Repair,
                target_entity_slot: Some(1),
            }
        );

        let undamaged_mbt = entity(1, 0, 15, false);
        let result = resolve_context_order(
            &objects,
            &[ambulance],
            Some(undamaged_mbt),
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Move,
                target_entity_slot: None,
            }
        );

        let mbt_selector = entity(0, 0, 15, false);
        let result = resolve_context_order(
            &objects,
            &[mbt_selector],
            Some(damaged_mbt),
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Move,
                target_entity_slot: None,
            }
        );

        let buggy = entity(18, 0, 18, false);
        let trooper = entity(7, 0, 7, false);
        let result = resolve_context_order(
            &objects,
            &[trooper],
            Some(buggy),
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::EnterTransport,
                target_entity_slot: Some(18),
            }
        );

        let result = resolve_context_order(
            &objects,
            &[entity(0, 0, 15, false)],
            Some(buggy),
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Move,
                target_entity_slot: None,
            }
        );

        let enemy_buggy = entity(18, 1, 18, false);
        let result = resolve_context_order(
            &objects,
            &[trooper],
            Some(enemy_buggy),
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Attack,
                target_entity_slot: Some(18),
            }
        );
        Ok(())
    }

    #[test]
    fn context_resolution_capture_unlock_and_garrison() -> Result<(), String> {
        let objects = fixture_objects()?;

        let tech_hospital = entity(87, 2, 87, false);
        let trooper = entity(7, 0, 7, false);
        let result = resolve_context_order(
            &objects,
            &[trooper],
            Some(tech_hospital),
            true,
            0,
            false,
            ContextModifiers {
                force_attack: false,
                capture_unlocked: true,
            },
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Capture,
                target_entity_slot: Some(87),
            }
        );

        let result = resolve_context_order(
            &objects,
            &[trooper],
            Some(tech_hospital),
            true,
            0,
            false,
            ContextModifiers {
                force_attack: false,
                capture_unlocked: false,
            },
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Move,
                target_entity_slot: None,
            }
        );

        let mbt = entity(15, 0, 15, false);
        let result = resolve_context_order(
            &objects,
            &[mbt],
            Some(tech_hospital),
            true,
            0,
            false,
            ContextModifiers {
                force_attack: false,
                capture_unlocked: true,
            },
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Move,
                target_entity_slot: None,
            }
        );

        let civilian_building = entity(0, 2, 0, false);
        let result = resolve_context_order(
            &objects,
            &[trooper],
            Some(civilian_building),
            true,
            0,
            false,
            ContextModifiers {
                force_attack: false,
                capture_unlocked: true,
            },
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Garrison,
                target_entity_slot: Some(0),
            }
        );

        let result = resolve_context_order(
            &objects,
            &[mbt],
            Some(civilian_building),
            true,
            0,
            false,
            ContextModifiers {
                force_attack: false,
                capture_unlocked: true,
            },
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Move,
                target_entity_slot: None,
            }
        );

        let fire_base = entity(12, 0, 12, false);
        let result = resolve_context_order(
            &objects,
            &[trooper],
            Some(fire_base),
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Garrison,
                target_entity_slot: Some(12),
            }
        );

        let result = resolve_context_order(
            &objects,
            &[mbt],
            Some(fire_base),
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Move,
                target_entity_slot: None,
            }
        );

        let neutral_hospital_owner1 = entity(87, 1, 87, false);
        let result = resolve_context_order(
            &objects,
            &[trooper],
            Some(neutral_hospital_owner1),
            true,
            0,
            false,
            ContextModifiers {
                force_attack: false,
                capture_unlocked: true,
            },
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Capture,
                target_entity_slot: Some(87),
            }
        );

        let no_terrain = resolve_context_order(
            &objects,
            &[trooper],
            Some(tech_hospital),
            false,
            0,
            false,
            ContextModifiers {
                force_attack: false,
                capture_unlocked: false,
            },
        );
        assert_eq!(no_terrain, ContextResolution::none());
        Ok(())
    }

    #[test]
    fn context_resolution_dock_and_harvest_capabilities() -> Result<(), String> {
        let objects = fixture_objects()?;

        let supply_dock = entity(61, 2, 61, false);
        let harvester = entity(25, 0, 25, false);
        let result = resolve_context_order(
            &objects,
            &[harvester],
            Some(supply_dock),
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Dock,
                target_entity_slot: Some(61),
            }
        );

        let trooper = entity(7, 0, 7, false);
        let result = resolve_context_order(
            &objects,
            &[trooper],
            Some(supply_dock),
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Move,
                target_entity_slot: None,
            }
        );

        let supply_depot = entity(23, 0, 23, false);
        let syndicate_truck = entity(83, 0, 83, false);
        let result = resolve_context_order(
            &objects,
            &[syndicate_truck],
            Some(supply_depot),
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Harvest,
                target_entity_slot: Some(23),
            }
        );

        let mbt = entity(15, 0, 15, false);
        let result = resolve_context_order(
            &objects,
            &[mbt],
            Some(supply_depot),
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Move,
                target_entity_slot: None,
            }
        );

        let enemy_depot = entity(23, 1, 23, false);
        let result = resolve_context_order(
            &objects,
            &[harvester],
            Some(enemy_depot),
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Attack,
                target_entity_slot: Some(23),
            }
        );

        let result = resolve_context_order(
            &objects,
            &[trooper],
            Some(supply_dock),
            false,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(result, ContextResolution::none());
        Ok(())
    }

    #[test]
    fn context_resolution_terrain_fallback_attack_move_and_empty_target() -> Result<(), String> {
        let objects = fixture_objects()?;
        let mbt = entity(0, 0, 15, false);

        let result = resolve_context_order(
            &objects,
            &[mbt],
            None,
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Move,
                target_entity_slot: None,
            }
        );

        let result = resolve_context_order(
            &objects,
            &[mbt],
            None,
            true,
            0,
            true,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::AttackMove,
                target_entity_slot: None,
            }
        );

        let result = resolve_context_order(
            &objects,
            &[mbt],
            None,
            true,
            0,
            false,
            ContextModifiers {
                force_attack: true,
                capture_unlocked: false,
            },
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Move,
                target_entity_slot: None,
            }
        );

        let result = resolve_context_order(
            &objects,
            &[mbt],
            None,
            true,
            0,
            true,
            ContextModifiers {
                force_attack: true,
                capture_unlocked: false,
            },
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::AttackMove,
                target_entity_slot: None,
            }
        );

        let result = resolve_context_order(
            &objects,
            &[mbt],
            None,
            false,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(result, ContextResolution::none());

        let invalid_hovered = entity(999, 0, 9999, false);
        // invalid template index -> falls through; but entity itself maybe invalid template. Use template index 9999 (u16 max? 9999 < 92? no). Actually 9999 > 91 so object_template_by_index None. Falls through.
        let result = resolve_context_order(
            &objects,
            &[mbt],
            Some(invalid_hovered),
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Move,
                target_entity_slot: None,
            }
        );

        let valid_mbt = entity(0, 0, 15, false);
        let invalid_selected = entity(9, 0, 9999, false);
        let result = resolve_context_order(
            &objects,
            &[invalid_selected, valid_mbt],
            None,
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Move,
                target_entity_slot: None,
            }
        );
        Ok(())
    }

    #[test]
    fn context_resolution_missing_template_and_empty_slot_edge_cases() -> Result<(), String> {
        let objects = fixture_objects()?;

        let invalid_hovered = entity(5, 0, u16::MAX, false);
        let mbt = entity(0, 0, 15, false);
        let result = resolve_context_order(
            &objects,
            &[mbt],
            Some(invalid_hovered),
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Move,
                target_entity_slot: None,
            }
        );

        let duplicated = [mbt, mbt];
        let result = resolve_context_order(
            &objects,
            &duplicated,
            None,
            true,
            0,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Move,
                target_entity_slot: None,
            }
        );

        let owner1_mbt = entity(0, 1, 15, false);
        let result = resolve_context_order(
            &objects,
            &[owner1_mbt],
            None,
            true,
            1,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(
            result,
            ContextResolution {
                kind: ContextOrderKind::Move,
                target_entity_slot: None,
            }
        );

        let result = resolve_context_order(
            &objects,
            &[entity(0, 0, 15, false)],
            None,
            true,
            1,
            false,
            ContextModifiers::default(),
        );
        assert_eq!(result, ContextResolution::none());

        let names = [
            ContextOrderKind::None.name(),
            ContextOrderKind::Move.name(),
            ContextOrderKind::Attack.name(),
            ContextOrderKind::ForceAttack.name(),
            ContextOrderKind::AttackMove.name(),
            ContextOrderKind::Repair.name(),
            ContextOrderKind::Capture.name(),
            ContextOrderKind::Garrison.name(),
            ContextOrderKind::EnterTransport.name(),
            ContextOrderKind::Dock.name(),
            ContextOrderKind::Harvest.name(),
        ];
        let expected = [
            "None",
            "Move",
            "Attack",
            "ForceAttack",
            "AttackMove",
            "Repair",
            "Capture",
            "Garrison",
            "EnterTransport",
            "Dock",
            "Harvest",
        ];
        assert_eq!(names, expected);

        let none_res = ContextResolution::none();
        assert_eq!(none_res.kind, ContextOrderKind::None);
        assert_eq!(none_res.target_entity_slot, None);

        let default_mods = ContextModifiers::default();
        assert!(!default_mods.force_attack);
        assert!(!default_mods.capture_unlocked);
        Ok(())
    }
}
