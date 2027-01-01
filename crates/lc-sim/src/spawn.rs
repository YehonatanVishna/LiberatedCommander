// SPDX-License-Identifier: GPL-3.0-or-later
//! Pure `lc-data` object-template resolution into deterministic sim spawn state.

use lc_data::{LocomotorsTable, ObjectsTable, WeaponsTable};
use lc_math::{Angle, Fixed};

use crate::brain::{BRAIN_DEFAULT_GUARD_RANGE, BrainConfig, BrainState};
use crate::combat::{ArmorId, DamageableState};
use crate::death::{DeathBehavior, DeathFxKind, DeathOclKind, LifecycleState};
use crate::locomotor::LocomotorKind;
use crate::motion::MotionState;
use crate::physics::PhysicsState;
use crate::shroud::{VisionConfig, VisionState};
use crate::turret::{
    TURRET_ALIGN_TOLERANCE_RAW, TURRET_DEFAULT_PITCH_RATE_RAW, TURRET_DEFAULT_RECENTER_TICKS,
    TURRET_MAX_PITCH_LIMIT_RAW, TurretConfig, TurretState,
};
use crate::weapon::{WeaponKind, WeaponSetState, WeaponSlotIndex, WeaponSlotState};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SpawnError {
    InvalidOwner,
    TemplateNotFound,
    MissingArmor,
    InvalidArmor,
    InvalidHealth,
    UnknownLocomotor,
    InvalidPhysicsMass,
    UnknownWeaponSlot,
    UnknownWeapon,
    InvalidTurret,
    InvalidVision,
    InvalidLifecycle,
    Desynchronized,
    CapacityExceeded,
}

impl std::fmt::Display for SpawnError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let msg = match self {
            Self::InvalidOwner => "invalid spawn owner",
            Self::TemplateNotFound => "spawn template not found",
            Self::MissingArmor => "spawn template has no armor",
            Self::InvalidArmor => "invalid spawn template armor",
            Self::InvalidHealth => "invalid spawn template health",
            Self::UnknownLocomotor => "unknown spawn template locomotor",
            Self::InvalidPhysicsMass => "invalid spawn template physics mass",
            Self::UnknownWeaponSlot => "unknown spawn template weapon slot",
            Self::UnknownWeapon => "unknown spawn template weapon",
            Self::InvalidTurret => "invalid spawn template turret",
            Self::InvalidVision => "invalid spawn template vision",
            Self::InvalidLifecycle => "invalid spawn template lifecycle",
            Self::Desynchronized => "spawn state is out of sync with world state",
            Self::CapacityExceeded => "entity capacity exceeded",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for SpawnError {}

pub(crate) struct ResolvedTemplateSpawn {
    pub(crate) template_index: u16,
    pub(crate) health: DamageableState,
    pub(crate) motion: Option<MotionState>,
    pub(crate) physics: Option<PhysicsState>,
    pub(crate) weapons: Option<WeaponSetState>,
    pub(crate) turret: Option<TurretState>,
    pub(crate) brain: Option<BrainState>,
    pub(crate) lifecycle: Option<LifecycleState>,
    pub(crate) vision: Option<VisionState>,
}

fn parse_non_negative_fixed_decimal(raw: &str) -> Option<Fixed> {
    if raw.is_empty() {
        return None;
    }
    let (int_part, frac_part) = match raw.split_once('.') {
        Some((int_part, frac_part)) => (int_part, Some(frac_part)),
        None => (raw, None),
    };
    if int_part.is_empty()
        || int_part.len() > 12
        || (int_part.len() > 1 && int_part.starts_with('0'))
        || !int_part.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    if let Some(frac) = frac_part
        && (frac.is_empty() || frac.len() > 12 || !frac.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let int_val: u64 = int_part.parse().ok()?;
    let mut raw_value = u128::from(int_val) * 65_536_u128;
    if let Some(frac) = frac_part {
        let frac_val: u128 = frac.parse().ok()?;
        let mut denominator: u128 = 1;
        for _ in 0..frac.len() {
            denominator = denominator.checked_mul(10)?;
        }
        let rounded = (frac_val.checked_mul(65_536)? + denominator / 2) / denominator;
        raw_value = raw_value.checked_add(rounded)?;
    }
    let max_raw = u128::from(i32::MAX.unsigned_abs());
    if raw_value > max_raw {
        return None;
    }
    i32::try_from(raw_value).ok().map(Fixed::from_raw)
}

fn degrees_per_second_to_turn_rate_raw(raw: &str) -> Option<u16> {
    let deg = parse_non_negative_fixed_decimal(raw)?;
    if deg <= Fixed::ZERO {
        return None;
    }
    let rounded = (i128::from(deg.to_raw()) + 5_400) / 10_800;
    let rate = u16::try_from(rounded).ok()?;
    if rate == 0 { None } else { Some(rate) }
}

pub(crate) fn resolve_template_spawn(
    objects: &ObjectsTable,
    weapons: &WeaponsTable,
    locomotors: &LocomotorsTable,
    template_name: &str,
    owner: u32,
    player_count: u32,
) -> Result<ResolvedTemplateSpawn, SpawnError> {
    if owner >= player_count {
        return Err(SpawnError::InvalidOwner);
    }
    let mut template_match = None;
    for (index, (name, def)) in objects.objects.iter().enumerate() {
        if name == template_name {
            let template_index = u16::try_from(index).map_err(|_| SpawnError::TemplateNotFound)?;
            template_match = Some((template_index, def));
            break;
        }
    }
    let (template_index, template) = template_match.ok_or(SpawnError::TemplateNotFound)?;

    let armor_name = template.armor.as_ref().ok_or(SpawnError::MissingArmor)?;
    let armor_id = ArmorId::ALL
        .into_iter()
        .find(|candidate| candidate.as_str() == armor_name.as_str())
        .ok_or(SpawnError::InvalidArmor)?;

    let max_hp =
        parse_non_negative_fixed_decimal(&template.max_health).ok_or(SpawnError::InvalidHealth)?;
    let initial_hp = parse_non_negative_fixed_decimal(&template.initial_health)
        .ok_or(SpawnError::InvalidHealth)?;
    if max_hp <= Fixed::ZERO || initial_hp <= Fixed::ZERO || initial_hp > max_hp {
        return Err(SpawnError::InvalidHealth);
    }
    let health = DamageableState::new(max_hp, initial_hp, armor_id)
        .map_err(|_| SpawnError::InvalidHealth)?;

    let (motion, locomotor_kind) = match template.locomotor.as_ref() {
        Some(loco_id) => {
            if !locomotors.locomotors.contains_key(loco_id.as_str()) {
                return Err(SpawnError::UnknownLocomotor);
            }
            let kind =
                LocomotorKind::from_name(loco_id.as_str()).ok_or(SpawnError::UnknownLocomotor)?;
            let motion =
                MotionState::new(kind, Vec::new()).map_err(|_| SpawnError::UnknownLocomotor)?;
            (Some(motion), Some(kind))
        }
        None => (None, None),
    };

    let physics = match template.physics_mass.as_deref() {
        Some(mass_raw) => {
            let mass =
                parse_non_negative_fixed_decimal(mass_raw).ok_or(SpawnError::InvalidPhysicsMass)?;
            if mass <= Fixed::ZERO {
                return Err(SpawnError::InvalidPhysicsMass);
            }
            Some(PhysicsState::new(mass).map_err(|_| SpawnError::InvalidPhysicsMass)?)
        }
        None => None,
    };

    let mut weapon_slots: [Option<WeaponSlotState>; 3] = [None, None, None];
    for (slot_key, weapon_id) in &template.weapon_slots {
        let slot_index = match slot_key.as_str() {
            "PRIMARY" => 0_usize,
            "SECONDARY" => 1_usize,
            "TERTIARY" => 2_usize,
            _ => return Err(SpawnError::UnknownWeaponSlot),
        };
        if !weapons.weapons.contains_key(weapon_id.as_str()) {
            return Err(SpawnError::UnknownWeapon);
        }
        let kind = WeaponKind::from_name(weapon_id.as_str()).ok_or(SpawnError::UnknownWeapon)?;
        let Some(slot) = weapon_slots.get_mut(slot_index) else {
            return Err(SpawnError::Desynchronized);
        };
        *slot = Some(WeaponSlotState::new(kind));
    }
    let primary_present = weapon_slots.first().is_some_and(Option::is_some);
    let weapons_state = if weapon_slots.iter().any(Option::is_some) {
        Some(WeaponSetState::from_slots(weapon_slots).map_err(|_| SpawnError::Desynchronized)?)
    } else {
        None
    };

    let turret = if template.weapon_mount.has_turret {
        let turn_raw = template
            .weapon_mount
            .turret_turn_rate_deg_per_sec
            .as_deref()
            .ok_or(SpawnError::InvalidTurret)?;
        let turn_rate_raw =
            degrees_per_second_to_turn_rate_raw(turn_raw).ok_or(SpawnError::InvalidTurret)?;
        let allows_pitch = template.weapon_mount.pitch_pivot.is_some();
        let pitch_rate_raw = if allows_pitch {
            let pitch_raw = template
                .weapon_mount
                .pitch_rate_deg_per_sec
                .as_deref()
                .ok_or(SpawnError::InvalidTurret)?;
            degrees_per_second_to_turn_rate_raw(pitch_raw).ok_or(SpawnError::InvalidTurret)?
        } else {
            TURRET_DEFAULT_PITCH_RATE_RAW
        };
        let config = TurretConfig {
            turn_rate_raw,
            pitch_rate_raw,
            allows_pitch,
            natural_yaw: Angle::ZERO,
            natural_pitch_raw: 0,
            min_pitch_raw: 0,
            max_pitch_raw: TURRET_MAX_PITCH_LIMIT_RAW,
            recenter_delay_ticks: TURRET_DEFAULT_RECENTER_TICKS,
            align_tolerance_raw: TURRET_ALIGN_TOLERANCE_RAW,
        };
        Some(TurretState::new(config).map_err(|_| SpawnError::InvalidTurret)?)
    } else {
        None
    };

    let vision_range = parse_non_negative_fixed_decimal(&template.vision_range)
        .ok_or(SpawnError::InvalidVision)?;
    let shroud_range = parse_non_negative_fixed_decimal(&template.shroud_clearing_range)
        .ok_or(SpawnError::InvalidVision)?;
    let vision = if shroud_range > Fixed::ZERO {
        Some(
            VisionState::new(VisionConfig {
                shroud_clearing_range: shroud_range,
                construction_clearing_range: Fixed::ZERO,
                reveal_to_all: false,
            })
            .map_err(|_| SpawnError::InvalidVision)?,
        )
    } else {
        None
    };

    let has_ai_module = template
        .modules
        .iter()
        .any(|module| module == "AIUpdateInterface" || module == "JetAIUpdate");
    let brain = if locomotor_kind.is_some() || has_ai_module {
        let config = BrainConfig {
            vision_range,
            guard_range: BRAIN_DEFAULT_GUARD_RANGE,
            auto_acquire: primary_present,
            can_move: locomotor_kind.is_some(),
            weapon_slot: WeaponSlotIndex::Primary,
        };
        Some(BrainState::new(config).map_err(|_| SpawnError::InvalidVision)?)
    } else {
        None
    };

    let has_destroy = template.modules.iter().any(|module| module == "DestroyDie");
    let has_fx_module = template.modules.iter().any(|module| module == "FXListDie");
    let death_fx = match template.death_fx.as_ref() {
        Some(id) => Some(DeathFxKind::from_name(id.as_str()).ok_or(SpawnError::InvalidLifecycle)?),
        None => None,
    };
    let death_ocl = match template.death_ocl.as_ref() {
        Some(id) => Some(DeathOclKind::from_name(id.as_str()).ok_or(SpawnError::InvalidLifecycle)?),
        None => None,
    };
    let death = if has_destroy || has_fx_module || death_fx.is_some() || death_ocl.is_some() {
        Some(DeathBehavior {
            destroy_on_death: has_destroy,
            death_fx,
            death_ocl,
        })
    } else {
        None
    };
    let lifetime_ticks = match template.lifetime_ticks {
        Some(ticks) => {
            if ticks <= 0 {
                return Err(SpawnError::InvalidLifecycle);
            }
            Some(u32::try_from(ticks).map_err(|_| SpawnError::InvalidLifecycle)?)
        }
        None => None,
    };
    let lifecycle = if death.is_none() && lifetime_ticks.is_none() {
        None
    } else {
        Some(LifecycleState::new(death, lifetime_ticks).map_err(|_| SpawnError::InvalidLifecycle)?)
    };

    Ok(ResolvedTemplateSpawn {
        template_index,
        health,
        motion,
        physics,
        weapons: weapons_state,
        turret,
        brain,
        lifecycle,
        vision,
    })
}

#[cfg(test)]
mod tests {
    use lc_data::{FxListId, LocomotorId, OclId, WeaponId};

    use super::*;

    fn fixture_tables() -> Result<(ObjectsTable, WeaponsTable, LocomotorsTable), String> {
        let objects = serde_json::from_str::<ObjectsTable>(include_str!(
            "../../lc-data/tests/fixtures/data/objects.data"
        ))
        .map_err(|e| e.to_string())?;
        let weapons = serde_json::from_str::<WeaponsTable>(include_str!(
            "../../lc-data/tests/fixtures/data/weapons.data"
        ))
        .map_err(|e| e.to_string())?;
        let locomotors = serde_json::from_str::<LocomotorsTable>(include_str!(
            "../../lc-data/tests/fixtures/data/locomotors.data"
        ))
        .map_err(|e| e.to_string())?;
        Ok((objects, weapons, locomotors))
    }

    #[test]
    fn parse_non_negative_fixed_decimal_grammar_and_rounding() {
        let cases = [
            ("0", 0),
            ("1", 65_536),
            ("1.5", 98_304),
            ("0.5", 32_768),
            ("220", 14_417_920),
            ("250", 16_384_000),
            ("32767.9999", 2_147_483_641),
        ];
        for (raw, expected) in cases {
            assert_eq!(
                parse_non_negative_fixed_decimal(raw).map(Fixed::to_raw),
                Some(expected),
                "{raw}"
            );
        }
        for bad in [
            "",
            "-1",
            "+1",
            "1.",
            ".5",
            "01",
            "00",
            "1e3",
            "32768",
            "999999999999",
            "9999999999999",
            "32767.999999",
            " 1",
            "1 ",
            "1,5",
            "abc",
        ] {
            assert_eq!(parse_non_negative_fixed_decimal(bad), None, "{bad}");
        }
        assert_eq!(degrees_per_second_to_turn_rate_raw("180"), Some(1_092));
        assert_eq!(degrees_per_second_to_turn_rate_raw("90"), Some(546));
        assert_eq!(degrees_per_second_to_turn_rate_raw("0"), None);
        assert_eq!(degrees_per_second_to_turn_rate_raw("abc"), None);
        assert_eq!(degrees_per_second_to_turn_rate_raw("-180"), None);
    }

    #[test]
    fn resolve_template_spawn_parses_unit_building_and_world_fixtures() -> Result<(), String> {
        let (objects, weapons, locomotors) = fixture_tables()?;

        let trooper = resolve_template_spawn(
            &objects,
            &weapons,
            &locomotors,
            "CoalitionAssaultTrooper",
            0,
            2,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(trooper.template_index, 7);
        assert_eq!(trooper.health.max_hp().to_raw(), 7_864_320);
        assert_eq!(trooper.health.current_hp().to_raw(), 7_864_320);
        assert_eq!(trooper.health.armor_id(), ArmorId::ArmorInfantry);
        let motion = trooper.motion.as_ref().ok_or("trooper motion missing")?;
        assert_eq!(motion.locomotor(), LocomotorKind::Infantry);
        assert_eq!(motion.current_speed(), Fixed::ZERO);
        assert!(motion.waypoints().is_empty());
        let physics = trooper.physics.as_ref().ok_or("trooper physics missing")?;
        assert_eq!(physics.config().mass.to_raw(), 655_360);
        assert_eq!(physics.config().shock_resistance, Fixed::ZERO);
        assert_eq!(physics.config().forward_friction.to_raw(), 9_830);
        let weapon_set = trooper.weapons.as_ref().ok_or("trooper weapons missing")?;
        let primary = weapon_set
            .slot(WeaponSlotIndex::Primary)
            .ok_or("trooper primary missing")?;
        assert_eq!(primary.weapon(), WeaponKind::WepCoalitionRifle);
        assert_eq!(primary.ammo_in_clip(), 6);
        assert_eq!(primary.cooldown_ticks(), 0);
        assert!(!primary.is_reloading());
        assert!(primary.is_ready());
        assert!(trooper.turret.is_none());
        let brain = trooper.brain.as_ref().ok_or("trooper brain missing")?;
        let brain_cfg = *brain.config();
        assert_eq!(brain_cfg.vision_range.to_raw(), 14_417_920);
        assert_eq!(brain_cfg.guard_range.to_raw(), 14_417_920);
        assert!(brain_cfg.auto_acquire);
        assert!(brain_cfg.can_move);
        assert_eq!(brain_cfg.weapon_slot, WeaponSlotIndex::Primary);
        assert_eq!(brain.order(), crate::brain::BrainOrder::Idle);
        assert!(brain.acquired_target().is_none());
        let vision = trooper.vision.as_ref().ok_or("trooper vision missing")?;
        assert_eq!(vision.config().shroud_clearing_range.to_raw(), 16_384_000);
        assert_eq!(vision.config().construction_clearing_range, Fixed::ZERO);
        assert!(!vision.config().reveal_to_all);
        let lifecycle = trooper
            .lifecycle
            .as_ref()
            .ok_or("trooper lifecycle missing")?;
        let death = lifecycle.death().ok_or("trooper death missing")?;
        assert!(death.destroy_on_death);
        assert_eq!(death.death_fx, Some(DeathFxKind::BulletHit));
        assert_eq!(death.death_ocl, None);
        assert_eq!(lifecycle.lifetime_ticks(), None);

        let mbt = resolve_template_spawn(&objects, &weapons, &locomotors, "CoalitionMBT", 0, 2)
            .map_err(|e| e.to_string())?;
        assert_eq!(mbt.template_index, 15);
        assert_eq!(mbt.health.max_hp().to_raw(), 31_457_280);
        assert_eq!(mbt.health.armor_id(), ArmorId::ArmorVehicleMedium);
        assert_eq!(
            mbt.motion.as_ref().ok_or("mbt motion missing")?.locomotor(),
            LocomotorKind::Tank
        );
        assert_eq!(
            mbt.physics
                .as_ref()
                .ok_or("mbt physics missing")?
                .config()
                .mass
                .to_raw(),
            3_276_800
        );
        let mbt_primary = mbt
            .weapons
            .as_ref()
            .ok_or("mbt weapons missing")?
            .slot(WeaponSlotIndex::Primary)
            .ok_or("mbt primary missing")?;
        assert_eq!(mbt_primary.weapon(), WeaponKind::WepCoalitionCannon);
        let turret = mbt.turret.as_ref().ok_or("mbt turret missing")?;
        let cfg = turret.config();
        assert_eq!(cfg.turn_rate_raw, 1_092);
        assert_eq!(cfg.pitch_rate_raw, 546);
        assert!(cfg.allows_pitch);
        assert_eq!(cfg.natural_yaw, Angle::ZERO);
        assert_eq!(cfg.natural_pitch_raw, 0);
        assert_eq!(cfg.min_pitch_raw, 0);
        assert_eq!(cfg.max_pitch_raw, 16_384);
        assert_eq!(cfg.recenter_delay_ticks, 60);
        assert_eq!(cfg.align_tolerance_raw, 365);
        assert_eq!(turret.mode(), crate::turret::TurretMode::Idle);
        assert_eq!(turret.yaw(), Angle::ZERO);
        assert_eq!(turret.pitch_raw(), 0);
        assert_eq!(turret.target(), None);
        assert_eq!(turret.hold_ticks(), 0);
        assert!(!turret.is_aligned());
        assert_eq!(
            mbt.brain
                .as_ref()
                .ok_or("mbt brain missing")?
                .config()
                .vision_range
                .to_raw(),
            14_417_920
        );
        let mbt_death = mbt
            .lifecycle
            .as_ref()
            .ok_or("mbt lifecycle missing")?
            .death()
            .ok_or("mbt death missing")?;
        assert!(mbt_death.destroy_on_death);
        assert_eq!(mbt_death.death_fx, Some(DeathFxKind::ExplosionMed));
        assert_eq!(mbt_death.death_ocl, None);

        let hq =
            resolve_template_spawn(&objects, &weapons, &locomotors, "CoalitionCommandHQ", 0, 2)
                .map_err(|e| e.to_string())?;
        assert_eq!(hq.template_index, 9);
        assert_eq!(hq.health.max_hp().to_raw(), 209_715_200);
        assert_eq!(hq.health.armor_id(), ArmorId::ArmorCommandCenter);
        assert!(hq.motion.is_none());
        assert!(hq.physics.is_none());
        assert!(hq.weapons.is_none());
        assert!(hq.turret.is_none());
        assert!(hq.brain.is_none());
        let hq_vision = hq.vision.as_ref().ok_or("hq vision missing")?;
        assert_eq!(
            hq_vision.config().shroud_clearing_range.to_raw(),
            27_525_120
        );
        let hq_death = hq
            .lifecycle
            .as_ref()
            .ok_or("hq lifecycle missing")?
            .death()
            .ok_or("hq death missing")?;
        assert!(hq_death.destroy_on_death);
        assert_eq!(hq_death.death_fx, Some(DeathFxKind::ExplosionLarge));

        let firebase =
            resolve_template_spawn(&objects, &weapons, &locomotors, "CoalitionFireBase", 0, 2)
                .map_err(|e| e.to_string())?;
        assert_eq!(firebase.template_index, 12);
        assert_eq!(firebase.health.max_hp().to_raw(), 91_750_400);
        assert_eq!(firebase.health.armor_id(), ArmorId::ArmorStructure);
        assert!(firebase.motion.is_none());
        assert!(firebase.physics.is_none());
        let fb_primary = firebase
            .weapons
            .as_ref()
            .ok_or("firebase weapons missing")?
            .slot(WeaponSlotIndex::Primary)
            .ok_or("firebase primary missing")?;
        assert_eq!(fb_primary.weapon(), WeaponKind::WepCoalitionFb);
        let fb_turret = firebase.turret.as_ref().ok_or("firebase turret missing")?;
        assert_eq!(fb_turret.config().turn_rate_raw, 1_092);
        assert_eq!(fb_turret.config().pitch_rate_raw, 546);
        let fb_brain = firebase.brain.as_ref().ok_or("firebase brain missing")?;
        assert_eq!(fb_brain.config().vision_range.to_raw(), 19_660_800);
        assert_eq!(fb_brain.config().guard_range.to_raw(), 14_417_920);
        assert!(fb_brain.config().auto_acquire);
        assert!(!fb_brain.config().can_move);
        assert_eq!(fb_brain.config().weapon_slot, WeaponSlotIndex::Primary);
        assert_eq!(
            firebase
                .vision
                .as_ref()
                .ok_or("firebase vision missing")?
                .config()
                .shroud_clearing_range
                .to_raw(),
            20_971_520
        );
        assert_eq!(
            firebase
                .lifecycle
                .as_ref()
                .ok_or("firebase lifecycle missing")?
                .death()
                .ok_or("firebase death missing")?
                .death_fx,
            Some(DeathFxKind::ExplosionLarge)
        );

        let dock = resolve_template_spawn(&objects, &weapons, &locomotors, "SupplyDock", 0, 2)
            .map_err(|e| e.to_string())?;
        assert_eq!(dock.template_index, 61);
        assert_eq!(dock.health.max_hp().to_raw(), 327_680_000);
        assert_eq!(dock.health.armor_id(), ArmorId::ArmorStructure);
        assert!(dock.motion.is_none());
        assert!(dock.physics.is_none());
        assert!(dock.weapons.is_none());
        assert!(dock.turret.is_none());
        assert!(dock.brain.is_none());
        assert!(dock.vision.is_none());
        assert!(dock.lifecycle.is_none());
        Ok(())
    }

    #[test]
    fn resolve_template_spawn_handles_weapon_slots_and_synthetic_lifecycle() -> Result<(), String> {
        let (mut objects, weapons, locomotors) = fixture_tables()?;
        let trooper = objects
            .objects
            .get_mut("CoalitionAssaultTrooper")
            .ok_or("fixture trooper missing")?;
        trooper.weapon_slots.insert(
            "SECONDARY".to_string(),
            WeaponId::new("Wep_CoalitionCannon"),
        );
        trooper
            .weapon_slots
            .insert("TERTIARY".to_string(), WeaponId::new("Wep_CoalitionMG"));
        let resolved = resolve_template_spawn(
            &objects,
            &weapons,
            &locomotors,
            "CoalitionAssaultTrooper",
            0,
            2,
        )
        .map_err(|e| e.to_string())?;
        let set = resolved.weapons.as_ref().ok_or("weapon set missing")?;
        assert_eq!(
            set.slot(WeaponSlotIndex::Primary).map(|s| s.weapon()),
            Some(WeaponKind::WepCoalitionRifle)
        );
        assert_eq!(
            set.slot(WeaponSlotIndex::Secondary).map(|s| s.weapon()),
            Some(WeaponKind::WepCoalitionCannon)
        );
        assert_eq!(
            set.slot(WeaponSlotIndex::Tertiary).map(|s| s.weapon()),
            Some(WeaponKind::WepCoalitionMg)
        );
        let primary = set
            .slot(WeaponSlotIndex::Primary)
            .ok_or("primary slot missing")?;
        let secondary = set
            .slot(WeaponSlotIndex::Secondary)
            .ok_or("secondary slot missing")?;
        let tertiary = set
            .slot(WeaponSlotIndex::Tertiary)
            .ok_or("tertiary slot missing")?;
        assert_eq!(primary.ammo_in_clip(), 6);
        assert_eq!(secondary.ammo_in_clip(), 0);
        assert_eq!(tertiary.ammo_in_clip(), 10);
        assert!(primary.is_ready() && secondary.is_ready() && tertiary.is_ready());

        let trooper = objects
            .objects
            .get_mut("CoalitionAssaultTrooper")
            .ok_or("fixture trooper missing")?;
        trooper.lifetime_ticks = Some(90);
        trooper.death_ocl = Some(OclId::new("OCL_GenericDebris"));
        let resolved = resolve_template_spawn(
            &objects,
            &weapons,
            &locomotors,
            "CoalitionAssaultTrooper",
            0,
            2,
        )
        .map_err(|e| e.to_string())?;
        let lifecycle = resolved.lifecycle.as_ref().ok_or("lifecycle missing")?;
        assert_eq!(lifecycle.lifetime_ticks(), Some(90));
        assert_eq!(
            lifecycle.death().and_then(|d| d.death_ocl),
            Some(DeathOclKind::GenericDebris)
        );
        assert!(lifecycle.death().is_some_and(|d| d.destroy_on_death));

        let trooper = objects
            .objects
            .get_mut("CoalitionAssaultTrooper")
            .ok_or("fixture trooper missing")?;
        trooper.weapon_slots.clear();
        let resolved = resolve_template_spawn(
            &objects,
            &weapons,
            &locomotors,
            "CoalitionAssaultTrooper",
            0,
            2,
        )
        .map_err(|e| e.to_string())?;
        assert!(resolved.weapons.is_none());
        let brain = resolved.brain.as_ref().ok_or("brain missing")?;
        assert!(!brain.config().auto_acquire);
        assert!(brain.config().can_move);
        Ok(())
    }

    #[test]
    fn resolve_template_spawn_rejects_invalid_owner_and_missing_template() -> Result<(), String> {
        let (objects, mut weapons, mut locomotors) = fixture_tables()?;
        assert!(
            resolve_template_spawn(
                &objects,
                &weapons,
                &locomotors,
                "CoalitionAssaultTrooper",
                1,
                2
            )
            .is_ok()
        );
        assert_eq!(
            resolve_template_spawn(
                &objects,
                &weapons,
                &locomotors,
                "CoalitionAssaultTrooper",
                2,
                2
            )
            .err(),
            Some(SpawnError::InvalidOwner)
        );
        assert_eq!(
            resolve_template_spawn(
                &objects,
                &weapons,
                &locomotors,
                "CoalitionAssaultTrooper",
                0,
                0
            )
            .err(),
            Some(SpawnError::InvalidOwner)
        );
        assert_eq!(
            resolve_template_spawn(&objects, &weapons, &locomotors, "NoSuchTemplate", 0, 2).err(),
            Some(SpawnError::TemplateNotFound)
        );

        let removed = weapons.weapons.remove("Wep_CoalitionRifle");
        assert!(removed.is_some());
        assert_eq!(
            resolve_template_spawn(
                &objects,
                &weapons,
                &locomotors,
                "CoalitionAssaultTrooper",
                0,
                2
            )
            .err(),
            Some(SpawnError::UnknownWeapon)
        );
        let (_, weapons, _) = fixture_tables()?;
        let removed = locomotors.locomotors.remove("LocoInfantry");
        assert!(removed.is_some());
        assert_eq!(
            resolve_template_spawn(
                &objects,
                &weapons,
                &locomotors,
                "CoalitionAssaultTrooper",
                0,
                2
            )
            .err(),
            Some(SpawnError::UnknownLocomotor)
        );
        let mut objects_bad = objects.clone();
        let trooper = objects_bad
            .objects
            .get_mut("CoalitionAssaultTrooper")
            .ok_or("fixture trooper missing")?;
        trooper
            .weapon_slots
            .insert("PRIMARY".to_string(), WeaponId::new("Wep_DoesNotExist"));
        let (_, weapons, locomotors) = fixture_tables()?;
        assert_eq!(
            resolve_template_spawn(
                &objects_bad,
                &weapons,
                &locomotors,
                "CoalitionAssaultTrooper",
                0,
                2
            )
            .err(),
            Some(SpawnError::UnknownWeapon)
        );
        let mut weapons_fake = weapons;
        let sample_weapon = weapons_fake
            .weapons
            .get("Wep_CoalitionRifle")
            .cloned()
            .ok_or("fixture weapon missing")?;
        weapons_fake
            .weapons
            .insert("Wep_Fake".to_string(), sample_weapon);
        let mut objects_fake = objects;
        let trooper = objects_fake
            .objects
            .get_mut("CoalitionAssaultTrooper")
            .ok_or("fixture trooper missing")?;
        trooper
            .weapon_slots
            .insert("PRIMARY".to_string(), WeaponId::new("Wep_Fake"));
        assert_eq!(
            resolve_template_spawn(
                &objects_fake,
                &weapons_fake,
                &locomotors,
                "CoalitionAssaultTrooper",
                0,
                2
            )
            .err(),
            Some(SpawnError::UnknownWeapon)
        );

        let messages = [
            (SpawnError::InvalidOwner, "invalid spawn owner"),
            (SpawnError::TemplateNotFound, "spawn template not found"),
            (SpawnError::MissingArmor, "spawn template has no armor"),
            (SpawnError::InvalidArmor, "invalid spawn template armor"),
            (SpawnError::InvalidHealth, "invalid spawn template health"),
            (
                SpawnError::UnknownLocomotor,
                "unknown spawn template locomotor",
            ),
            (
                SpawnError::InvalidPhysicsMass,
                "invalid spawn template physics mass",
            ),
            (
                SpawnError::UnknownWeaponSlot,
                "unknown spawn template weapon slot",
            ),
            (SpawnError::UnknownWeapon, "unknown spawn template weapon"),
            (SpawnError::InvalidTurret, "invalid spawn template turret"),
            (SpawnError::InvalidVision, "invalid spawn template vision"),
            (
                SpawnError::InvalidLifecycle,
                "invalid spawn template lifecycle",
            ),
            (
                SpawnError::Desynchronized,
                "spawn state is out of sync with world state",
            ),
            (SpawnError::CapacityExceeded, "entity capacity exceeded"),
        ];
        for (error, text) in messages {
            assert_eq!(error.to_string(), text);
        }
        Ok(())
    }

    #[test]
    fn resolve_template_spawn_rejects_invalid_template_fields() -> Result<(), String> {
        let (objects, weapons, locomotors) = fixture_tables()?;
        assert!(
            resolve_template_spawn(
                &objects,
                &weapons,
                &locomotors,
                "CoalitionAssaultTrooper",
                0,
                2
            )
            .is_ok()
        );

        let mut obj = objects.clone();
        obj.objects
            .get_mut("CoalitionAssaultTrooper")
            .ok_or("fixture trooper missing")?
            .armor = None;
        assert_eq!(
            resolve_template_spawn(&obj, &weapons, &locomotors, "CoalitionAssaultTrooper", 0, 2)
                .err(),
            Some(SpawnError::MissingArmor)
        );
        let mut obj = objects.clone();
        obj.objects
            .get_mut("CoalitionAssaultTrooper")
            .ok_or("fixture trooper missing")?
            .armor = Some(lc_data::ArmorId::new("ArmorUnknown"));
        assert_eq!(
            resolve_template_spawn(&obj, &weapons, &locomotors, "CoalitionAssaultTrooper", 0, 2)
                .err(),
            Some(SpawnError::InvalidArmor)
        );

        for (field, value, expected) in [
            ("max_health", "0", SpawnError::InvalidHealth),
            ("max_health", "abc", SpawnError::InvalidHealth),
            ("max_health", "32768", SpawnError::InvalidHealth),
            ("max_health", "-1", SpawnError::InvalidHealth),
            ("initial_health", "0", SpawnError::InvalidHealth),
            ("initial_health", "121", SpawnError::InvalidHealth),
        ] {
            let mut obj = objects.clone();
            let trooper = obj
                .objects
                .get_mut("CoalitionAssaultTrooper")
                .ok_or("fixture trooper missing")?;
            if field == "max_health" {
                trooper.max_health = value.to_string();
            } else {
                trooper.initial_health = value.to_string();
            }
            assert_eq!(
                resolve_template_spawn(
                    &obj,
                    &weapons,
                    &locomotors,
                    "CoalitionAssaultTrooper",
                    0,
                    2
                )
                .err(),
                Some(expected),
                "{field}={value}"
            );
        }

        let mut obj = objects.clone();
        obj.objects
            .get_mut("CoalitionAssaultTrooper")
            .ok_or("fixture trooper missing")?
            .locomotor = Some(LocomotorId::new("LocoUnknown"));
        assert_eq!(
            resolve_template_spawn(&obj, &weapons, &locomotors, "CoalitionAssaultTrooper", 0, 2)
                .err(),
            Some(SpawnError::UnknownLocomotor)
        );

        for bad_mass in ["0", "abc", "-5"] {
            let mut obj = objects.clone();
            obj.objects
                .get_mut("CoalitionAssaultTrooper")
                .ok_or("fixture trooper missing")?
                .physics_mass = Some(bad_mass.to_string());
            assert_eq!(
                resolve_template_spawn(
                    &obj,
                    &weapons,
                    &locomotors,
                    "CoalitionAssaultTrooper",
                    0,
                    2
                )
                .err(),
                Some(SpawnError::InvalidPhysicsMass),
                "{bad_mass}"
            );
        }

        let mut obj = objects.clone();
        obj.objects
            .get_mut("CoalitionAssaultTrooper")
            .ok_or("fixture trooper missing")?
            .weapon_slots
            .insert(
                "QUATERNARY".to_string(),
                WeaponId::new("Wep_CoalitionRifle"),
            );
        assert_eq!(
            resolve_template_spawn(&obj, &weapons, &locomotors, "CoalitionAssaultTrooper", 0, 2)
                .err(),
            Some(SpawnError::UnknownWeaponSlot)
        );

        let mut obj = objects.clone();
        obj.objects
            .get_mut("CoalitionAssaultTrooper")
            .ok_or("fixture trooper missing")?
            .weapon_slots
            .insert("PRIMARY".to_string(), WeaponId::new("Wep_Unknown"));
        assert_eq!(
            resolve_template_spawn(&obj, &weapons, &locomotors, "CoalitionAssaultTrooper", 0, 2)
                .err(),
            Some(SpawnError::UnknownWeapon)
        );

        let mut obj = objects.clone();
        let mbt = obj
            .objects
            .get_mut("CoalitionMBT")
            .ok_or("fixture mbt missing")?;
        mbt.weapon_mount.turret_turn_rate_deg_per_sec = None;
        assert_eq!(
            resolve_template_spawn(&obj, &weapons, &locomotors, "CoalitionMBT", 0, 2).err(),
            Some(SpawnError::InvalidTurret)
        );
        let mut obj = objects.clone();
        let mbt = obj
            .objects
            .get_mut("CoalitionMBT")
            .ok_or("fixture mbt missing")?;
        mbt.weapon_mount.turret_turn_rate_deg_per_sec = Some("0".to_string());
        assert_eq!(
            resolve_template_spawn(&obj, &weapons, &locomotors, "CoalitionMBT", 0, 2).err(),
            Some(SpawnError::InvalidTurret)
        );
        let mut obj = objects.clone();
        let mbt = obj
            .objects
            .get_mut("CoalitionMBT")
            .ok_or("fixture mbt missing")?;
        mbt.weapon_mount.pitch_rate_deg_per_sec = None;
        assert_eq!(
            resolve_template_spawn(&obj, &weapons, &locomotors, "CoalitionMBT", 0, 2).err(),
            Some(SpawnError::InvalidTurret)
        );
        let mut obj = objects.clone();
        let mbt = obj
            .objects
            .get_mut("CoalitionMBT")
            .ok_or("fixture mbt missing")?;
        mbt.weapon_mount.pitch_pivot = None;
        mbt.weapon_mount.pitch_rate_deg_per_sec = Some("abc".to_string());
        let ok = resolve_template_spawn(&obj, &weapons, &locomotors, "CoalitionMBT", 0, 2)
            .map_err(|e| e.to_string())?;
        let cfg = ok.turret.as_ref().ok_or("turret missing")?.config();
        assert!(!cfg.allows_pitch);
        assert_eq!(cfg.pitch_rate_raw, 546);

        for (field, expected) in [
            ("vision_range", SpawnError::InvalidVision),
            ("shroud_clearing_range", SpawnError::InvalidVision),
        ] {
            for bad in ["abc", "-1"] {
                let mut obj = objects.clone();
                let trooper = obj
                    .objects
                    .get_mut("CoalitionAssaultTrooper")
                    .ok_or("fixture trooper missing")?;
                if field == "vision_range" {
                    trooper.vision_range = bad.to_string();
                } else {
                    trooper.shroud_clearing_range = bad.to_string();
                }
                assert_eq!(
                    resolve_template_spawn(
                        &obj,
                        &weapons,
                        &locomotors,
                        "CoalitionAssaultTrooper",
                        0,
                        2
                    )
                    .err(),
                    Some(expected),
                    "{field}={bad}"
                );
            }
        }

        let mut obj = objects.clone();
        obj.objects
            .get_mut("CoalitionAssaultTrooper")
            .ok_or("fixture trooper missing")?
            .death_fx = Some(FxListId::new("FX_Unknown"));
        assert_eq!(
            resolve_template_spawn(&obj, &weapons, &locomotors, "CoalitionAssaultTrooper", 0, 2)
                .err(),
            Some(SpawnError::InvalidLifecycle)
        );
        let mut obj = objects.clone();
        obj.objects
            .get_mut("CoalitionAssaultTrooper")
            .ok_or("fixture trooper missing")?
            .death_ocl = Some(OclId::new("OCL_Unknown"));
        assert_eq!(
            resolve_template_spawn(&obj, &weapons, &locomotors, "CoalitionAssaultTrooper", 0, 2)
                .err(),
            Some(SpawnError::InvalidLifecycle)
        );
        for bad in [0_i64, -1, 4_294_967_296] {
            let mut obj = objects.clone();
            obj.objects
                .get_mut("CoalitionAssaultTrooper")
                .ok_or("fixture trooper missing")?
                .lifetime_ticks = Some(bad);
            assert_eq!(
                resolve_template_spawn(
                    &obj,
                    &weapons,
                    &locomotors,
                    "CoalitionAssaultTrooper",
                    0,
                    2
                )
                .err(),
                Some(SpawnError::InvalidLifecycle),
                "{bad}"
            );
        }
        Ok(())
    }
}
