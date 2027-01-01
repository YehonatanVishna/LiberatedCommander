// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic unit order validation and dispatch into `BrainColumns`.

use lc_math::FixedVec2;

use crate::brain::{BrainColumns, BrainError, BrainOrder};
use crate::components::EntityColumns;
use crate::entity::{EntityArena, EntityId};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum UnitOrder {
    Move(FixedVec2),
    AttackMove(FixedVec2),
    Attack(EntityId),
    Stop,
    Guard,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum OrderError {
    NoUnits,
    InvalidPlayer,
    Desynchronized,
    InvalidUnit,
    UnitNotOwned,
    BrainNotAttached,
    UnitCannotMove,
    InvalidTarget,
}

impl std::fmt::Display for OrderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let msg = match self {
            Self::NoUnits => "order has no units",
            Self::InvalidPlayer => "invalid order player",
            Self::Desynchronized => "order columns are out of sync with world state",
            Self::InvalidUnit => "invalid order unit",
            Self::UnitNotOwned => "order unit is not owned by player",
            Self::BrainNotAttached => "order unit has no brain attached",
            Self::UnitCannotMove => "order unit cannot move",
            Self::InvalidTarget => "invalid attack target",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for OrderError {}

pub fn dispatch_unit_order(
    player: u32,
    player_count: u32,
    units: &[EntityId],
    order: UnitOrder,
    arena: &EntityArena,
    components: &EntityColumns,
    brains: &mut BrainColumns,
) -> Result<(), OrderError> {
    if units.is_empty() {
        return Err(OrderError::NoUnits);
    }
    if player >= player_count {
        return Err(OrderError::InvalidPlayer);
    }
    if components.slot_count() != arena.slot_count() || brains.slot_count() > arena.slot_count() {
        return Err(OrderError::Desynchronized);
    }

    // Preflight pass: validate every unit without mutating brains.
    for &id in units {
        if !arena.is_alive(id) {
            return Err(OrderError::InvalidUnit);
        }
        let owner = components
            .owner(arena, id)
            .ok_or(OrderError::Desynchronized)?;
        let transform = components
            .transform(arena, id)
            .ok_or(OrderError::Desynchronized)?;
        if owner >= player_count {
            return Err(OrderError::Desynchronized);
        }
        if owner != player {
            return Err(OrderError::UnitNotOwned);
        }
        let brain = brains.get(arena, id).ok_or(OrderError::BrainNotAttached)?;
        if !matches!(order, UnitOrder::Stop) {
            let mut probe = brain.clone();
            let probe_result = match order {
                UnitOrder::Move(dest) => probe.set_order(BrainOrder::MoveTo(dest)),
                UnitOrder::AttackMove(dest) => probe.set_order(BrainOrder::AttackMove(dest)),
                UnitOrder::Attack(target) => probe.set_order(BrainOrder::AttackTarget(target)),
                UnitOrder::Guard => probe.set_order(BrainOrder::Guard(transform.position())),
                UnitOrder::Stop => Ok(()),
            };
            if let Err(err) = probe_result {
                return Err(match err {
                    BrainError::InvalidState => OrderError::UnitCannotMove,
                    BrainError::InvalidTarget => OrderError::InvalidTarget,
                    _ => OrderError::Desynchronized,
                });
            }
        }
    }

    // Attack target validation after all units pass preflight.
    if let UnitOrder::Attack(target) = order {
        if !arena.is_alive(target) {
            return Err(OrderError::InvalidTarget);
        }
        let target_owner = components
            .owner(arena, target)
            .ok_or(OrderError::Desynchronized)?;
        if components.transform(arena, target).is_none() {
            return Err(OrderError::Desynchronized);
        }
        if target_owner == player {
            return Err(OrderError::InvalidTarget);
        }
        if target_owner >= player_count {
            return Err(OrderError::Desynchronized);
        }
    }

    // Apply pass.
    for &id in units {
        let apply_result = match order {
            UnitOrder::Move(dest) => brains.set_order(arena, id, BrainOrder::MoveTo(dest)),
            UnitOrder::AttackMove(dest) => {
                brains.set_order(arena, id, BrainOrder::AttackMove(dest))
            }
            UnitOrder::Attack(target) => {
                brains.set_order(arena, id, BrainOrder::AttackTarget(target))
            }
            UnitOrder::Stop => brains.stop(arena, id),
            UnitOrder::Guard => {
                let transform = components
                    .transform(arena, id)
                    .ok_or(OrderError::Desynchronized)?;
                brains.set_order(arena, id, BrainOrder::Guard(transform.position()))
            }
        };
        if apply_result.is_err() {
            return Err(OrderError::Desynchronized);
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brain::{BrainConfig, BrainState};
    use crate::combat::{ArmorId, DamageableState};
    use crate::components::{EntityColumns, EntityTransform};
    use crate::entity::EntityArena;
    use lc_math::{Angle, CanonicalWriter, Fixed};

    fn spawn_unit(
        arena: &mut EntityArena,
        components: &mut EntityColumns,
        pos_raw_x: i32,
        pos_raw_y: i32,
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
                EntityTransform::new(
                    FixedVec2::new(Fixed::from_raw(pos_raw_x), Fixed::from_raw(pos_raw_y)),
                    Fixed::ZERO,
                    Angle::ZERO,
                ),
                owner,
                0,
                hp,
            )
            .map_err(|e| e.to_string())?;
        Ok(id)
    }

    fn attach_brain(
        arena: &EntityArena,
        brains: &mut BrainColumns,
        id: EntityId,
        can_move: bool,
    ) -> Result<(), String> {
        let cfg = BrainConfig {
            can_move,
            ..BrainConfig::default()
        };
        let state = BrainState::new(cfg).map_err(|e| e.to_string())?;
        brains.attach(arena, id, state).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn canonical_brain_bytes(brains: &BrainColumns, arena: &EntityArena) -> Vec<u8> {
        let mut w = CanonicalWriter::new();
        brains.write_canonical(arena, &mut w);
        w.as_slice().to_vec()
    }

    #[test]
    fn order_error_display_and_validation_precedence() -> Result<(), String> {
        let cases = [
            (OrderError::NoUnits, "order has no units"),
            (OrderError::InvalidPlayer, "invalid order player"),
            (
                OrderError::Desynchronized,
                "order columns are out of sync with world state",
            ),
            (OrderError::InvalidUnit, "invalid order unit"),
            (
                OrderError::UnitNotOwned,
                "order unit is not owned by player",
            ),
            (
                OrderError::BrainNotAttached,
                "order unit has no brain attached",
            ),
            (OrderError::UnitCannotMove, "order unit cannot move"),
            (OrderError::InvalidTarget, "invalid attack target"),
        ];
        for (err, msg) in cases {
            assert_eq!(err.to_string(), msg);
            let dyn_err: &dyn std::error::Error = &err;
            assert_eq!(dyn_err.to_string(), msg);
        }

        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let mut brains = BrainColumns::new();
        let u = spawn_unit(&mut arena, &mut components, 0, 0, 0)?;
        attach_brain(&arena, &mut brains, u, true)?;

        // empty units beats invalid player
        assert_eq!(
            dispatch_unit_order(
                99,
                2,
                &[],
                UnitOrder::Stop,
                &arena,
                &components,
                &mut brains
            ),
            Err(OrderError::NoUnits)
        );

        // invalid player
        assert_eq!(
            dispatch_unit_order(
                2,
                2,
                &[u],
                UnitOrder::Stop,
                &arena,
                &components,
                &mut brains
            ),
            Err(OrderError::InvalidPlayer)
        );

        // owner out of player range is Desynchronized before ownership mismatch
        let outside = spawn_unit(&mut arena, &mut components, 0, 0, 2)?;
        assert_eq!(
            dispatch_unit_order(
                0,
                2,
                &[outside],
                UnitOrder::Stop,
                &arena,
                &components,
                &mut brains
            ),
            Err(OrderError::Desynchronized)
        );

        // column desync via arena.alloc without components
        let _extra = arena.alloc().map_err(|e| e.to_string())?;
        assert_eq!(
            dispatch_unit_order(
                0,
                2,
                &[u],
                UnitOrder::Stop,
                &arena,
                &components,
                &mut brains
            ),
            Err(OrderError::Desynchronized)
        );

        // dead/nonexistent unit on synced arena/components
        let arena2 = EntityArena::new();
        let components2 = EntityColumns::new();
        let mut brains2 = BrainColumns::new();
        assert_eq!(
            dispatch_unit_order(
                0,
                2,
                &[EntityId::new(99, 1)],
                UnitOrder::Stop,
                &arena2,
                &components2,
                &mut brains2
            ),
            Err(OrderError::InvalidUnit)
        );
        Ok(())
    }

    #[test]
    fn dispatch_move_and_attack_move_validate_and_update_brains() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let mut brains = BrainColumns::new();

        let u0 = spawn_unit(&mut arena, &mut components, 0, 0, 0)?;
        let u1 = spawn_unit(&mut arena, &mut components, 10, 0, 0)?;
        let u2 = spawn_unit(&mut arena, &mut components, 20, 0, 0)?;
        let enemy = spawn_unit(&mut arena, &mut components, 30, 0, 1)?;
        let brainless = spawn_unit(&mut arena, &mut components, 40, 0, 0)?;

        attach_brain(&arena, &mut brains, u0, true)?;
        attach_brain(&arena, &mut brains, u1, true)?;
        attach_brain(&arena, &mut brains, u2, false)?;
        attach_brain(&arena, &mut brains, enemy, true)?;
        // brainless: no brain attached

        let dest_a = FixedVec2::new(Fixed::from_int(5), Fixed::from_int(6));
        let dest_b = FixedVec2::new(Fixed::from_int(7), Fixed::from_int(8));

        // valid Move on [u0,u1]
        dispatch_unit_order(
            0,
            2,
            &[u0, u1],
            UnitOrder::Move(dest_a),
            &arena,
            &components,
            &mut brains,
        )
        .map_err(|e| e.to_string())?;
        for u in [u0, u1] {
            let b = brains.get(&arena, u).ok_or("missing brain")?;
            assert_eq!(b.order(), BrainOrder::MoveTo(dest_a));
            assert_eq!(b.acquired_target(), None);
        }
        let snap_before = brains.to_snapshot(&arena);
        let bytes_before = canonical_brain_bytes(&brains, &arena);

        // rejects
        assert_eq!(
            dispatch_unit_order(
                0,
                2,
                &[enemy],
                UnitOrder::Move(dest_a),
                &arena,
                &components,
                &mut brains
            ),
            Err(OrderError::UnitNotOwned)
        );
        assert_eq!(
            dispatch_unit_order(
                0,
                2,
                &[brainless],
                UnitOrder::Move(dest_a),
                &arena,
                &components,
                &mut brains
            ),
            Err(OrderError::BrainNotAttached)
        );
        assert_eq!(
            dispatch_unit_order(
                0,
                2,
                &[u2],
                UnitOrder::Move(dest_a),
                &arena,
                &components,
                &mut brains
            ),
            Err(OrderError::UnitCannotMove)
        );
        assert_eq!(
            dispatch_unit_order(
                0,
                2,
                &[u2],
                UnitOrder::AttackMove(dest_a),
                &arena,
                &components,
                &mut brains
            ),
            Err(OrderError::UnitCannotMove)
        );

        // atomic mixed batch [u0,u2] Move dest_b -> UnitCannotMove; u0 unchanged
        let u0_before = brains.get(&arena, u0).ok_or("missing")?.order();
        assert_eq!(
            dispatch_unit_order(
                0,
                2,
                &[u0, u2],
                UnitOrder::Move(dest_b),
                &arena,
                &components,
                &mut brains
            ),
            Err(OrderError::UnitCannotMove)
        );
        assert_eq!(brains.get(&arena, u0).ok_or("missing")?.order(), u0_before);
        assert_eq!(brains.to_snapshot(&arena), snap_before);
        assert_eq!(canonical_brain_bytes(&brains, &arena), bytes_before);

        // valid AttackMove on [u0,u1]
        dispatch_unit_order(
            0,
            2,
            &[u0, u1],
            UnitOrder::AttackMove(dest_b),
            &arena,
            &components,
            &mut brains,
        )
        .map_err(|e| e.to_string())?;
        for u in [u0, u1] {
            let b = brains.get(&arena, u).ok_or("missing brain")?;
            assert_eq!(b.order(), BrainOrder::AttackMove(dest_b));
            assert_eq!(b.acquired_target(), None);
        }
        Ok(())
    }

    #[test]
    fn dispatch_attack_validates_friendly_dead_and_target_owner() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let mut brains = BrainColumns::new();

        let u0 = spawn_unit(&mut arena, &mut components, 0, 0, 0)?;
        let u1 = spawn_unit(&mut arena, &mut components, 10, 0, 0)?;
        let enemy = spawn_unit(&mut arena, &mut components, 30, 0, 1)?;
        let friendly = spawn_unit(&mut arena, &mut components, 40, 0, 0)?;
        let enemy_oor_owner = spawn_unit(&mut arena, &mut components, 50, 0, 2)?;
        let brainless = spawn_unit(&mut arena, &mut components, 60, 0, 0)?;

        // u0 brain initialized with Guard + acquired Some(enemy)
        let bs0 = BrainState::from_parts(
            BrainConfig::default(),
            BrainOrder::Guard(FixedVec2::ZERO),
            Some(enemy),
        )
        .map_err(|e| e.to_string())?;
        brains.attach(&arena, u0, bs0).map_err(|e| e.to_string())?;

        let immob_cfg = BrainConfig {
            can_move: false,
            ..BrainConfig::default()
        };
        let bs1 = BrainState::new(immob_cfg).map_err(|e| e.to_string())?;
        brains.attach(&arena, u1, bs1).map_err(|e| e.to_string())?;

        // Attack(enemy) on u0 -> Ok, acquired None
        dispatch_unit_order(
            0,
            2,
            &[u0],
            UnitOrder::Attack(enemy),
            &arena,
            &components,
            &mut brains,
        )
        .map_err(|e| e.to_string())?;
        let b0 = brains.get(&arena, u0).ok_or("missing")?;
        assert_eq!(b0.order(), BrainOrder::AttackTarget(enemy));
        assert_eq!(b0.acquired_target(), None);

        // Attack(enemy) on u1 (immobile) -> Ok
        dispatch_unit_order(
            0,
            2,
            &[u1],
            UnitOrder::Attack(enemy),
            &arena,
            &components,
            &mut brains,
        )
        .map_err(|e| e.to_string())?;
        let b1 = brains.get(&arena, u1).ok_or("missing")?;
        assert_eq!(b1.order(), BrainOrder::AttackTarget(enemy));

        // reset u0 to Guard+acquired for rejection unchanged checks
        let bs0b = BrainState::from_parts(
            BrainConfig::default(),
            BrainOrder::Guard(FixedVec2::ZERO),
            Some(enemy),
        )
        .map_err(|e| e.to_string())?;
        let _ = brains.detach(u0);
        brains.attach(&arena, u0, bs0b).map_err(|e| e.to_string())?;
        let snap_before = brains.to_snapshot(&arena);

        // rejects
        assert_eq!(
            dispatch_unit_order(
                0,
                2,
                &[u0],
                UnitOrder::Attack(friendly),
                &arena,
                &components,
                &mut brains
            ),
            Err(OrderError::InvalidTarget)
        );
        assert_eq!(
            dispatch_unit_order(
                0,
                2,
                &[u0],
                UnitOrder::Attack(u0),
                &arena,
                &components,
                &mut brains
            ),
            Err(OrderError::InvalidTarget)
        );
        assert_eq!(
            dispatch_unit_order(
                0,
                2,
                &[u0],
                UnitOrder::Attack(EntityId::new(99, 1)),
                &arena,
                &components,
                &mut brains
            ),
            Err(OrderError::InvalidTarget)
        );
        let oob_slot = u32::try_from(crate::entity::MAX_ENTITY_SLOTS).unwrap_or(u32::MAX);
        assert_eq!(
            dispatch_unit_order(
                0,
                2,
                &[u0],
                UnitOrder::Attack(EntityId::new(oob_slot, 1)),
                &arena,
                &components,
                &mut brains
            ),
            Err(OrderError::InvalidTarget)
        );
        assert_eq!(
            dispatch_unit_order(
                0,
                2,
                &[u0],
                UnitOrder::Attack(enemy_oor_owner),
                &arena,
                &components,
                &mut brains
            ),
            Err(OrderError::Desynchronized)
        );
        assert_eq!(brains.to_snapshot(&arena), snap_before);

        // atomic mixed [u0, brainless] Attack(enemy) -> BrainNotAttached
        assert_eq!(
            dispatch_unit_order(
                0,
                2,
                &[u0, brainless],
                UnitOrder::Attack(enemy),
                &arena,
                &components,
                &mut brains
            ),
            Err(OrderError::BrainNotAttached)
        );
        Ok(())
    }

    #[test]
    fn dispatch_stop_and_guard_anchors_clear_orders_and_acquired() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let mut brains = BrainColumns::new();

        let u0 = spawn_unit(&mut arena, &mut components, 10 << 16, 20 << 16, 0)?;
        let u1 = spawn_unit(&mut arena, &mut components, 30 << 16, 40 << 16, 0)?;
        let u2 = spawn_unit(&mut arena, &mut components, 50 << 16, 60 << 16, 0)?;
        let enemy = spawn_unit(&mut arena, &mut components, 70 << 16, 80 << 16, 1)?;

        let cfg = BrainConfig::default();
        // u0 Guard(anchor_old)+acquired Some(enemy)
        let bs0 = BrainState::from_parts(
            cfg,
            BrainOrder::Guard(FixedVec2::new(Fixed::from_int(1), Fixed::from_int(2))),
            Some(enemy),
        )
        .map_err(|e| e.to_string())?;
        brains.attach(&arena, u0, bs0).map_err(|e| e.to_string())?;
        // u1 AttackMove(dest_old)+acquired Some(enemy)
        let bs1 = BrainState::from_parts(
            cfg,
            BrainOrder::AttackMove(FixedVec2::new(Fixed::from_int(3), Fixed::from_int(4))),
            Some(enemy),
        )
        .map_err(|e| e.to_string())?;
        brains.attach(&arena, u1, bs1).map_err(|e| e.to_string())?;
        // u2 immobile Idle
        let immob = BrainConfig {
            can_move: false,
            ..BrainConfig::default()
        };
        let bs2 = BrainState::new(immob).map_err(|e| e.to_string())?;
        brains.attach(&arena, u2, bs2).map_err(|e| e.to_string())?;

        // Stop on [u0,u1]
        dispatch_unit_order(
            0,
            2,
            &[u0, u1],
            UnitOrder::Stop,
            &arena,
            &components,
            &mut brains,
        )
        .map_err(|e| e.to_string())?;
        for u in [u0, u1] {
            let b = brains.get(&arena, u).ok_or("missing")?;
            assert_eq!(b.order(), BrainOrder::Idle);
            assert_eq!(b.acquired_target(), None);
        }
        // u2 unchanged Idle
        assert_eq!(
            brains.get(&arena, u2).ok_or("missing")?.order(),
            BrainOrder::Idle
        );

        // set back to non-idle
        for u in [u0, u1] {
            let _ = brains.detach(u);
        }
        let bs0 = BrainState::from_parts(cfg, BrainOrder::MoveTo(FixedVec2::ZERO), None)
            .map_err(|e| e.to_string())?;
        let bs1 = BrainState::from_parts(cfg, BrainOrder::AttackMove(FixedVec2::ZERO), None)
            .map_err(|e| e.to_string())?;
        brains.attach(&arena, u0, bs0).map_err(|e| e.to_string())?;
        brains.attach(&arena, u1, bs1).map_err(|e| e.to_string())?;

        // Guard on [u0,u1,u2]
        dispatch_unit_order(
            0,
            2,
            &[u0, u1, u2],
            UnitOrder::Guard,
            &arena,
            &components,
            &mut brains,
        )
        .map_err(|e| e.to_string())?;
        let expected = [(u0, 10, 20), (u1, 30, 40), (u2, 50, 60)];
        for (u, x, y) in expected {
            let b = brains.get(&arena, u).ok_or("missing")?;
            assert_eq!(
                b.order(),
                BrainOrder::Guard(FixedVec2::new(Fixed::from_int(x), Fixed::from_int(y)))
            );
            assert_eq!(b.acquired_target(), None);
        }
        Ok(())
    }

    #[test]
    fn dispatch_duplicates_desync_and_slice_error_precedence() -> Result<(), String> {
        let mut arena = EntityArena::new();
        let mut components = EntityColumns::new();
        let mut brains = BrainColumns::new();

        let u0 = spawn_unit(&mut arena, &mut components, 0, 0, 0)?;
        let u1 = spawn_unit(&mut arena, &mut components, 10, 0, 0)?;
        let brainless = spawn_unit(&mut arena, &mut components, 20, 0, 0)?;
        let enemy = spawn_unit(&mut arena, &mut components, 30, 0, 1)?;

        attach_brain(&arena, &mut brains, u0, true)?;
        attach_brain(&arena, &mut brains, u1, true)?;
        // brainless no brain
        attach_brain(&arena, &mut brains, enemy, true)?;

        let dest = FixedVec2::new(Fixed::from_int(9), Fixed::from_int(9));

        // duplicate entries Move -> Ok, u0 MoveTo(dest)
        dispatch_unit_order(
            0,
            2,
            &[u0, u0],
            UnitOrder::Move(dest),
            &arena,
            &components,
            &mut brains,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            brains.get(&arena, u0).ok_or("missing")?.order(),
            BrainOrder::MoveTo(dest)
        );

        // [u0,u1,u0] AttackMove -> both units AttackMove(dest)
        dispatch_unit_order(
            0,
            2,
            &[u0, u1, u0],
            UnitOrder::AttackMove(dest),
            &arena,
            &components,
            &mut brains,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(
            brains.get(&arena, u0).ok_or("missing")?.order(),
            BrainOrder::AttackMove(dest)
        );
        assert_eq!(
            brains.get(&arena, u1).ok_or("missing")?.order(),
            BrainOrder::AttackMove(dest)
        );

        // error precedence by slice order
        assert_eq!(
            dispatch_unit_order(
                0,
                2,
                &[brainless, enemy],
                UnitOrder::Move(dest),
                &arena,
                &components,
                &mut brains
            ),
            Err(OrderError::BrainNotAttached)
        );
        assert_eq!(
            dispatch_unit_order(
                0,
                2,
                &[enemy, brainless],
                UnitOrder::Move(dest),
                &arena,
                &components,
                &mut brains
            ),
            Err(OrderError::UnitNotOwned)
        );

        // grow arena with alloc (slot without components) -> Desynchronized
        let _extra = arena.alloc().map_err(|e| e.to_string())?;
        assert_eq!(
            dispatch_unit_order(
                0,
                2,
                &[u0],
                UnitOrder::Move(dest),
                &arena,
                &components,
                &mut brains
            ),
            Err(OrderError::Desynchronized)
        );

        // separate setup: brains empty (slot_count 0) with valid components/arena -> BrainNotAttached (not Desynchronized)
        let mut arena3 = EntityArena::new();
        let mut components3 = EntityColumns::new();
        let u3 = spawn_unit(&mut arena3, &mut components3, 0, 0, 0)?;
        let mut brains3 = BrainColumns::new(); // slot_count 0 <= arena
        // ensure arena/components synced counts: components slot_count? after spawn components has 1 slot, arena 1 slot. brains 0 <= 1. no desync.
        assert_eq!(
            dispatch_unit_order(
                0,
                2,
                &[u3],
                UnitOrder::Move(dest),
                &arena3,
                &components3,
                &mut brains3
            ),
            Err(OrderError::BrainNotAttached)
        );
        Ok(())
    }

    #[test]
    fn sim_command_constructors_and_serde_roundtrip() -> Result<(), String> {
        // This test lives in orders.rs but exercises SimCommand; import via crate.
        use crate::world::SimCommand;

        let units = vec![EntityId::new(1, 2), EntityId::new(3, 4)];
        let target = FixedVec2::new(Fixed::from_raw(-5), Fixed::from_raw(70_000));
        let tentity = EntityId::new(9, 10);

        let move_cmd = SimCommand::order_move(7, units.clone(), target);
        let attack_move_cmd = SimCommand::order_attack_move(7, units.clone(), target);
        // field values
        match &move_cmd {
            SimCommand::OrderMove {
                player,
                units: u,
                target_x_raw,
                target_y_raw,
            } => {
                assert_eq!(*player, 7);
                assert_eq!(u, &units);
                assert_eq!(*target_x_raw, -5);
                assert_eq!(*target_y_raw, 70_000);
            }
            _ => return Err("expected OrderMove".to_string()),
        }
        match &attack_move_cmd {
            SimCommand::OrderAttackMove {
                player,
                units: u,
                target_x_raw,
                target_y_raw,
            } => {
                assert_eq!(*player, 7);
                assert_eq!(u, &units);
                assert_eq!(*target_x_raw, -5);
                assert_eq!(*target_y_raw, 70_000);
            }
            _ => return Err("expected OrderAttackMove".to_string()),
        }

        let attack_cmd = SimCommand::order_attack(7, units.clone(), tentity);
        match &attack_cmd {
            SimCommand::OrderAttack {
                player,
                units: u,
                target,
            } => {
                assert_eq!(*player, 7);
                assert_eq!(u, &units);
                assert_eq!(*target, tentity);
            }
            _ => return Err("expected OrderAttack".to_string()),
        }
        let stop_cmd = SimCommand::order_stop(7, units.clone());
        match &stop_cmd {
            SimCommand::OrderStop { player, units: u } => {
                assert_eq!(*player, 7);
                assert_eq!(u, &units);
            }
            _ => return Err("expected OrderStop".to_string()),
        }
        let guard_cmd = SimCommand::order_guard(7, units.clone());
        match &guard_cmd {
            SimCommand::OrderGuard { player, units: u } => {
                assert_eq!(*player, 7);
                assert_eq!(u, &units);
            }
            _ => return Err("expected OrderGuard".to_string()),
        }

        // order_move vs order_attack_move differ only by variant discriminant/tag
        let move_json = serde_json::to_string(&move_cmd).map_err(|e| e.to_string())?;
        let am_json = serde_json::to_string(&attack_move_cmd).map_err(|e| e.to_string())?;
        assert!(move_json.starts_with("{\"OrderMove\":"));
        assert!(am_json.starts_with("{\"OrderAttackMove\":"));

        // exact JSON for OrderAttack
        let exact = SimCommand::order_attack(0, vec![EntityId::new(1, 2)], EntityId::new(3, 4));
        assert_eq!(
            serde_json::to_string(&exact).map_err(|e| e.to_string())?,
            "{\"OrderAttack\":{\"player\":0,\"units\":[{\"slot\":1,\"generation\":2}],\"target\":{\"slot\":3,\"generation\":4}}}"
        );

        // all 7 variants roundtrip
        let variants = vec![
            SimCommand::GrantCredits {
                player: 1,
                amount: 2,
            },
            SimCommand::SpendCredits { player: 1, cost: 2 },
            SimCommand::order_move(0, vec![EntityId::new(1, 2)], FixedVec2::ZERO),
            SimCommand::order_attack_move(0, vec![EntityId::new(1, 2)], FixedVec2::ZERO),
            SimCommand::order_attack(0, vec![EntityId::new(1, 2)], EntityId::new(3, 4)),
            SimCommand::order_stop(0, vec![EntityId::new(1, 2)]),
            SimCommand::order_guard(0, vec![EntityId::new(1, 2)]),
        ];
        for v in &variants {
            let s = serde_json::to_string(v).map_err(|e| e.to_string())?;
            let back: SimCommand = serde_json::from_str(&s).map_err(|e| e.to_string())?;
            assert_eq!(&back, v);
        }

        // unknown variant fails
        let bad = "{\"OrderFly\":{}}";
        let res: Result<SimCommand, _> = serde_json::from_str(bad);
        assert!(res.is_err());
        Ok(())
    }
}
