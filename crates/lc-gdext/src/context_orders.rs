// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::fmt;

use lc_data::ObjectsTable;
use lc_math::{Fixed, FixedVec2};
use lc_sim::{EntityId, SimCommand, World};

use crate::selection::{ContextOrderKind, object_template_by_index};

pub const ORDER_COORD_SCALE: f64 = 65_536.0;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ContextOrderError {
    UnknownKind,
    UnsupportedKind,
    InvalidPlayer,
    NoUnits,
    InvalidCoordinate,
    InvalidTarget,
    QueueFull,
}

impl fmt::Display for ContextOrderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::UnknownKind => "unknown context order kind",
            Self::UnsupportedKind => "context order is not supported by simulation",
            Self::InvalidPlayer => "invalid local player",
            Self::NoUnits => "context order has no units",
            Self::InvalidCoordinate => "context order target coordinate is invalid",
            Self::InvalidTarget => "context order target is invalid",
            Self::QueueFull => "simulation command queue is full",
        };
        f.write_str(message)
    }
}

impl std::error::Error for ContextOrderError {}

pub fn parse_context_order_kind(name: &str) -> Option<ContextOrderKind> {
    match name {
        "None" => Some(ContextOrderKind::None),
        "Move" => Some(ContextOrderKind::Move),
        "Attack" => Some(ContextOrderKind::Attack),
        "ForceAttack" => Some(ContextOrderKind::ForceAttack),
        "AttackMove" => Some(ContextOrderKind::AttackMove),
        "Repair" => Some(ContextOrderKind::Repair),
        "Capture" => Some(ContextOrderKind::Capture),
        "Garrison" => Some(ContextOrderKind::Garrison),
        "EnterTransport" => Some(ContextOrderKind::EnterTransport),
        "Dock" => Some(ContextOrderKind::Dock),
        "Harvest" => Some(ContextOrderKind::Harvest),
        _ => None,
    }
}

pub fn world_coord_to_raw(value: f64) -> Option<i32> {
    if !value.is_finite() {
        return None;
    }
    let scaled = value * ORDER_COORD_SCALE;
    if !scaled.is_finite() {
        return None;
    }
    let rounded = scaled.round();
    if !rounded.is_finite() || rounded < f64::from(i32::MIN) || rounded > f64::from(i32::MAX) {
        return None;
    }
    Some(rounded as i32)
}

pub fn collect_controllable_slots(
    objects: &ObjectsTable,
    world: &World,
    selected_slots: &[u32],
    local_player: u32,
) -> Vec<u32> {
    let selected_set: BTreeSet<u32> = selected_slots.iter().copied().collect();
    let mut result = Vec::new();
    for id in world.live_entities() {
        let slot = id.slot();
        if !selected_set.contains(&slot) {
            continue;
        }
        if world.entity_owner(id) != Some(local_player) {
            continue;
        }
        let Some(template_index) = world.entity_template_index(id) else {
            continue;
        };
        let Some(template) = object_template_by_index(objects, template_index) else {
            continue;
        };
        if !template.kind_of.iter().any(|kind| kind == "SELECTABLE") {
            continue;
        }
        result.push(slot);
    }
    result
}

pub fn live_unit_ids_for_slots(world: &World, slots: &[u32], local_player: u32) -> Vec<EntityId> {
    let slots_set: BTreeSet<u32> = slots.iter().copied().collect();
    let mut result = Vec::new();
    for id in world.live_entities() {
        if !slots_set.contains(&id.slot()) {
            continue;
        }
        if world.entity_owner(id) != Some(local_player) {
            continue;
        }
        result.push(id);
    }
    result
}

pub fn live_entity_for_slot(world: &World, slot: i64) -> Option<EntityId> {
    if slot < 0 {
        return None;
    }
    world
        .live_entities()
        .find(|&id| i64::from(id.slot()) == slot)
}

pub fn build_context_order_command(
    kind: ContextOrderKind,
    player: u32,
    units: Vec<EntityId>,
    target_entity: Option<EntityId>,
    target_world: Option<(f64, f64)>,
) -> Result<Option<SimCommand>, ContextOrderError> {
    if kind == ContextOrderKind::None {
        return Ok(None);
    }

    match kind {
        ContextOrderKind::Repair
        | ContextOrderKind::Capture
        | ContextOrderKind::Garrison
        | ContextOrderKind::EnterTransport
        | ContextOrderKind::Dock
        | ContextOrderKind::Harvest => {
            return Err(ContextOrderError::UnsupportedKind);
        }
        _ => {}
    }

    if units.is_empty() {
        return Err(ContextOrderError::NoUnits);
    }

    match kind {
        ContextOrderKind::Move | ContextOrderKind::AttackMove => {
            let Some((x, y)) = target_world else {
                return Err(ContextOrderError::InvalidCoordinate);
            };
            let Some(x_raw) = world_coord_to_raw(x) else {
                return Err(ContextOrderError::InvalidCoordinate);
            };
            let Some(y_raw) = world_coord_to_raw(y) else {
                return Err(ContextOrderError::InvalidCoordinate);
            };
            let target = FixedVec2::new(Fixed::from_raw(x_raw), Fixed::from_raw(y_raw));
            if kind == ContextOrderKind::Move {
                Ok(Some(SimCommand::order_move(player, units, target)))
            } else {
                Ok(Some(SimCommand::order_attack_move(player, units, target)))
            }
        }
        ContextOrderKind::Attack | ContextOrderKind::ForceAttack => {
            let Some(target) = target_entity else {
                return Err(ContextOrderError::InvalidTarget);
            };
            Ok(Some(SimCommand::order_attack(player, units, target)))
        }
        ContextOrderKind::None
        | ContextOrderKind::Repair
        | ContextOrderKind::Capture
        | ContextOrderKind::Garrison
        | ContextOrderKind::EnterTransport
        | ContextOrderKind::Dock
        | ContextOrderKind::Harvest => {
            // Unreachable: handled above.
            Err(ContextOrderError::UnsupportedKind)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selection::ContextOrderKind;
    use lc_data::ObjectsTable;
    use lc_sim::World;

    const OBJECTS_BYTES: &[u8] = include_bytes!("../../lc-data/tests/fixtures/data/objects.data");
    const DUSTBOWL_BYTES: &[u8] =
        include_bytes!("../../lc-data/tests/fixtures/data/maps/dustbowl_valley.data");

    fn parse_objects() -> Result<ObjectsTable, String> {
        serde_json::from_slice(OBJECTS_BYTES).map_err(|error| error.to_string())
    }

    fn all_kinds() -> [ContextOrderKind; 11] {
        [
            ContextOrderKind::None,
            ContextOrderKind::Move,
            ContextOrderKind::Attack,
            ContextOrderKind::ForceAttack,
            ContextOrderKind::AttackMove,
            ContextOrderKind::Repair,
            ContextOrderKind::Capture,
            ContextOrderKind::Garrison,
            ContextOrderKind::EnterTransport,
            ContextOrderKind::Dock,
            ContextOrderKind::Harvest,
        ]
    }

    #[test]
    fn parse_context_order_kind_accepts_all_names_and_rejects_unknown() -> Result<(), String> {
        for kind in all_kinds() {
            assert_eq!(parse_context_order_kind(kind.name()), Some(kind));
        }
        for unknown in ["", "move", "Stop", "Guard", "None ", "Force"] {
            assert_eq!(parse_context_order_kind(unknown), None);
        }
        Ok(())
    }

    #[test]
    fn world_coord_to_raw_rounds_half_away_and_enforces_bounds() -> Result<(), String> {
        assert_eq!(world_coord_to_raw(0.0), Some(0));
        assert_eq!(world_coord_to_raw(-0.0), Some(0));
        assert_eq!(world_coord_to_raw(1.0), Some(65_536));
        assert_eq!(world_coord_to_raw(-1.0), Some(-65_536));
        assert_eq!(world_coord_to_raw(0.5), Some(32_768));
        assert_eq!(world_coord_to_raw(1.0 / 65_536.0), Some(1));
        assert_eq!(world_coord_to_raw(1.5 / 65_536.0), Some(2));
        assert_eq!(world_coord_to_raw(-1.5 / 65_536.0), Some(-2));
        assert_eq!(world_coord_to_raw(32_767.0), Some(2_147_418_112));
        assert_eq!(world_coord_to_raw(-32_768.0), Some(i32::MIN));
        assert_eq!(world_coord_to_raw(32_768.0), None);
        assert_eq!(world_coord_to_raw(f64::NAN), None);
        assert_eq!(world_coord_to_raw(f64::INFINITY), None);
        assert_eq!(world_coord_to_raw(f64::NEG_INFINITY), None);
        assert_eq!(world_coord_to_raw(1e300), None);
        Ok(())
    }

    #[test]
    fn build_context_order_move_and_attack_move_commands() -> Result<(), String> {
        let units = vec![EntityId::new(2, 3), EntityId::new(5, 7)];
        let player = 1_u32;
        let target_world = Some((10.25, -2.5));
        let move_result = build_context_order_command(
            ContextOrderKind::Move,
            player,
            units.clone(),
            None,
            target_world,
        )
        .map_err(|error| error.to_string())?;
        assert_eq!(
            move_result,
            Some(SimCommand::OrderMove {
                player: 1,
                units: units.clone(),
                target_x_raw: 671_744,
                target_y_raw: -163_840,
            })
        );
        let attack_move_result = build_context_order_command(
            ContextOrderKind::AttackMove,
            player,
            units.clone(),
            None,
            target_world,
        )
        .map_err(|error| error.to_string())?;
        assert_eq!(
            attack_move_result,
            Some(SimCommand::OrderAttackMove {
                player: 1,
                units,
                target_x_raw: 671_744,
                target_y_raw: -163_840,
            })
        );
        let none_result =
            build_context_order_command(ContextOrderKind::None, 0, Vec::new(), None, None)
                .map_err(|error| error.to_string())?;
        assert_eq!(none_result, None);
        Ok(())
    }

    #[test]
    fn build_context_order_attack_and_force_attack_commands() -> Result<(), String> {
        let units = vec![EntityId::new(1, 2)];
        let target = EntityId::new(9, 4);
        for kind in [ContextOrderKind::Attack, ContextOrderKind::ForceAttack] {
            let result = build_context_order_command(kind, 0, units.clone(), Some(target), None)
                .map_err(|error| error.to_string())?;
            assert_eq!(
                result,
                Some(SimCommand::OrderAttack {
                    player: 0,
                    units: units.clone(),
                    target,
                })
            );
        }
        for kind in [ContextOrderKind::Attack, ContextOrderKind::ForceAttack] {
            let result = build_context_order_command(kind, 0, units.clone(), None, None);
            assert_eq!(result, Err(ContextOrderError::InvalidTarget));
        }
        Ok(())
    }

    #[test]
    fn build_context_order_error_precedence_and_error_text() -> Result<(), String> {
        let units = vec![EntityId::new(1, 2)];
        for kind in [
            ContextOrderKind::Repair,
            ContextOrderKind::Capture,
            ContextOrderKind::Garrison,
            ContextOrderKind::EnterTransport,
            ContextOrderKind::Dock,
            ContextOrderKind::Harvest,
        ] {
            let result = build_context_order_command(kind, 0, Vec::new(), None, None);
            assert_eq!(result, Err(ContextOrderError::UnsupportedKind));
        }

        let result = build_context_order_command(
            ContextOrderKind::Move,
            0,
            Vec::new(),
            None,
            Some((f64::NAN, 0.0)),
        );
        assert_eq!(result, Err(ContextOrderError::NoUnits));

        for target in [(f64::NAN, 0.0), (0.0, f64::INFINITY), (32_768.0, 0.0)] {
            let result = build_context_order_command(
                ContextOrderKind::Move,
                0,
                units.clone(),
                None,
                Some(target),
            );
            assert_eq!(result, Err(ContextOrderError::InvalidCoordinate));
        }
        let result =
            build_context_order_command(ContextOrderKind::Move, 0, units.clone(), None, None);
        assert_eq!(result, Err(ContextOrderError::InvalidCoordinate));

        let result =
            build_context_order_command(ContextOrderKind::AttackMove, 0, units.clone(), None, None);
        assert_eq!(result, Err(ContextOrderError::InvalidCoordinate));

        assert_eq!(
            ContextOrderError::UnknownKind.to_string(),
            "unknown context order kind"
        );
        Ok(())
    }

    #[test]
    fn collect_controllable_slots_filters_owner_and_selectable() -> Result<(), String> {
        let objects = parse_objects()?;
        let dustbowl: lc_data::MapData =
            serde_json::from_slice(DUSTBOWL_BYTES).map_err(|error| error.to_string())?;
        let base = World::from_map(0x4C43_2026_0000_0001, 2, 10_000, &dustbowl)
            .map_err(|error| error.to_string())?;
        let world = crate::view_sync::build_debug_world(&base, &objects)
            .map_err(|error| error.to_string())?;

        assert_eq!(
            collect_controllable_slots(&objects, &world, &[0, 1, 2, 99], 0),
            vec![0, 2]
        );
        assert_eq!(
            collect_controllable_slots(&objects, &world, &[2, 1, 3], 1),
            vec![1, 3]
        );
        assert!(collect_controllable_slots(&objects, &world, &[], 0).is_empty());
        assert_eq!(
            collect_controllable_slots(&objects, &world, &[2, 0, 2], 0),
            vec![0, 2]
        );

        let mut snap = world.to_snapshot();
        if let Some(slot) = snap.components.slots[2].as_mut() {
            slot.template_index = 0;
        }
        let non_selectable_world =
            World::from_snapshot(&snap).map_err(|error| error.to_string())?;
        assert_eq!(
            collect_controllable_slots(&objects, &non_selectable_world, &[0, 2], 0),
            vec![0]
        );
        Ok(())
    }

    #[test]
    fn live_unit_ids_and_entity_lookup_filter_owner_and_slot() -> Result<(), String> {
        let objects = parse_objects()?;
        let dustbowl: lc_data::MapData =
            serde_json::from_slice(DUSTBOWL_BYTES).map_err(|error| error.to_string())?;
        let base = World::from_map(0x4C43_2026_0000_0001, 2, 10_000, &dustbowl)
            .map_err(|error| error.to_string())?;
        let world = crate::view_sync::build_debug_world(&base, &objects)
            .map_err(|error| error.to_string())?;

        assert_eq!(
            live_unit_ids_for_slots(&world, &[3, 0, 2, 1, 0, 99], 0),
            vec![EntityId::new(0, 1), EntityId::new(2, 1)]
        );
        assert_eq!(
            live_unit_ids_for_slots(&world, &[0, 1, 3, 3], 1),
            vec![EntityId::new(1, 1), EntityId::new(3, 1)]
        );
        assert_eq!(live_entity_for_slot(&world, 2), Some(EntityId::new(2, 1)));
        assert_eq!(live_entity_for_slot(&world, 99), None);
        assert_eq!(live_entity_for_slot(&world, -1), None);
        assert_eq!(live_entity_for_slot(&world, i64::from(u32::MAX) + 1), None);
        Ok(())
    }

    #[test]
    fn context_order_error_display_strings_exhaustive() -> Result<(), String> {
        let cases = [
            (ContextOrderError::UnknownKind, "unknown context order kind"),
            (
                ContextOrderError::UnsupportedKind,
                "context order is not supported by simulation",
            ),
            (ContextOrderError::InvalidPlayer, "invalid local player"),
            (ContextOrderError::NoUnits, "context order has no units"),
            (
                ContextOrderError::InvalidCoordinate,
                "context order target coordinate is invalid",
            ),
            (
                ContextOrderError::InvalidTarget,
                "context order target is invalid",
            ),
            (
                ContextOrderError::QueueFull,
                "simulation command queue is full",
            ),
        ];
        for (variant, expected) in cases {
            assert_eq!(variant.to_string(), expected);
            let error: &dyn std::error::Error = &variant;
            assert_eq!(error.to_string(), expected);
        }
        Ok(())
    }
}
