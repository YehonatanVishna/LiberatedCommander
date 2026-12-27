// SPDX-License-Identifier: GPL-3.0-or-later
//! Typed serde schemas mirroring the exported root `.data` tables 1:1.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ids::{
    ArmorId, AudioEventId, CommandButtonId, CommandSetId, DamageTypeId, FxListId, LocomotorId,
    MapId, MappedImageId, OclId, PowerId, ScienceId, StringKey, TemplateId, UpgradeId, WeaponId,
};

// ---------------------------------------------------------------------------
// Shared enums
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CommandName {
    AttackMove,
    CancelUnitBuild,
    CancelUpgrade,
    CaptureBuilding,
    DeployEmpMines,
    DozerConstruct,
    DozerConstructCancel,
    Evacuate,
    ExitContainer,
    Guard,
    None,
    ObjectUpgrade,
    PlaceBeacon,
    PlayerUpgrade,
    PurchaseScience,
    Sell,
    SetRallyPoint,
    SpecialPower,
    SpecialPowerFromShortcut,
    Stop,
    UnitBuild,
}

impl CommandName {
    pub const fn ui_kind(self) -> UiCommandKind {
        match self {
            Self::AttackMove => UiCommandKind::AttackMove,
            Self::CancelUnitBuild => UiCommandKind::CancelUnitBuild,
            Self::CancelUpgrade => UiCommandKind::CancelUpgrade,
            Self::CaptureBuilding => UiCommandKind::Capture,
            Self::DeployEmpMines => UiCommandKind::DeployEMPMines,
            Self::DozerConstruct => UiCommandKind::ConstructBuilding,
            Self::DozerConstructCancel => UiCommandKind::CancelConstruction,
            Self::Evacuate => UiCommandKind::Evacuate,
            Self::ExitContainer => UiCommandKind::ExitContainer,
            Self::Guard => UiCommandKind::Guard,
            Self::None => UiCommandKind::None,
            Self::ObjectUpgrade => UiCommandKind::ResearchObjectUpgrade,
            Self::PlaceBeacon => UiCommandKind::PlaceBeacon,
            Self::PlayerUpgrade => UiCommandKind::ResearchPlayerUpgrade,
            Self::PurchaseScience => UiCommandKind::PurchaseScience,
            Self::Sell => UiCommandKind::Sell,
            Self::SetRallyPoint => UiCommandKind::SetRallyPoint,
            Self::SpecialPower => UiCommandKind::CastSpecialPower,
            Self::SpecialPowerFromShortcut => UiCommandKind::CastSpecialPowerShortcut,
            Self::Stop => UiCommandKind::Stop,
            Self::UnitBuild => UiCommandKind::TrainUnit,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum UiCommandKind {
    AttackMove,
    CancelUnitBuild,
    CancelUpgrade,
    Capture,
    DeployEMPMines,
    ConstructBuilding,
    CancelConstruction,
    Evacuate,
    ExitContainer,
    Guard,
    None,
    ResearchObjectUpgrade,
    PlaceBeacon,
    ResearchPlayerUpgrade,
    PurchaseScience,
    Sell,
    SetRallyPoint,
    CastSpecialPower,
    CastSpecialPowerShortcut,
    Stop,
    TrainUnit,
}

// ---------------------------------------------------------------------------
// armor.data
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ArmorTable {
    pub schema_version: u32,
    pub armors: BTreeMap<String, ArmorDef>,
    pub damage_types: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ArmorDef {
    pub name: String,
    pub raw_multipliers: BTreeMap<String, String>,
    pub resolved_multipliers: BTreeMap<String, String>,
}

// ---------------------------------------------------------------------------
// objects.data
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectsTable {
    pub schema_version: u32,
    pub objects: BTreeMap<String, ObjectTemplateDef>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GeometryDef {
    pub height: String,
    pub major_radius: String,
    pub minor_radius: String,
    pub shape: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AutoDepositDef {
    pub amount: i64,
    pub pays_only_when_complete: bool,
    pub pays_only_when_non_neutral: bool,
    pub period_ticks: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HealAuraDef {
    pub active_in_port: bool,
    pub amount: i64,
    pub period_ticks: i64,
    pub radius: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProductionDef {
    pub exit_offset: [String; 3],
    pub max_queue: i64,
    pub rally_offset: [String; 3],
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DemoTrapDef {
    pub arming_ticks: i64,
    pub description: String,
    pub trigger_radius: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MuzzlePivotDef {
    pub name: String,
    pub offset_godot: [String; 3],
    pub offset_sage: [String; 3],
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WeaponMountDef {
    pub barrel_count: i64,
    pub has_turret: bool,
    pub muzzle_pivots: Vec<MuzzlePivotDef>,
    pub pitch_pivot: Option<String>,
    pub pitch_rate_deg_per_sec: Option<String>,
    pub turret_pivot: Option<String>,
    pub turret_turn_rate_deg_per_sec: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectTemplateDef {
    pub armor: Option<ArmorId>,
    pub auto_deposit: Option<AutoDepositDef>,
    pub build_cost: i64,
    pub build_time_sec: String,
    pub can_build: bool,
    pub can_capture: bool,
    pub can_heal: bool,
    pub can_stealth: bool,
    pub category: String,
    pub command_set: Option<CommandSetId>,
    pub crush_level: i64,
    pub death_fx: Option<FxListId>,
    pub death_ocl: Option<OclId>,
    pub demo_trap: Option<DemoTrapDef>,
    pub display_key: StringKey,
    pub energy_production: i64,
    pub garrison_max: i64,
    pub geometry: GeometryDef,
    pub harvest_boxes: i64,
    pub heal_aura: Option<HealAuraDef>,
    pub initial_health: String,
    pub is_garrison: bool,
    pub is_hero: bool,
    pub is_radar_provider: bool,
    pub is_supply_center: bool,
    pub kind_of: Vec<String>,
    pub lifetime_ticks: Option<i64>,
    pub locomotor: Option<LocomotorId>,
    pub max_boxes: i64,
    pub max_health: String,
    pub model: String,
    pub model_glb: Option<String>,
    pub modules: Vec<String>,
    pub name: String,
    pub physics_mass: Option<String>,
    pub prereqs: Vec<TemplateId>,
    pub production: Option<ProductionDef>,
    pub role: Option<String>,
    pub scale: String,
    pub shroud_clearing_range: String,
    pub side: String,
    pub special_power: Option<PowerId>,
    pub supply_capacity: i64,
    pub supply_source_boxes: Option<i64>,
    pub transport_slots: i64,
    pub vision_range: String,
    pub voice_attack: Option<AudioEventId>,
    pub voice_move: Option<AudioEventId>,
    pub voice_select: Option<AudioEventId>,
    pub weapon_mount: WeaponMountDef,
    pub weapon_slots: BTreeMap<String, WeaponId>,
}

// ---------------------------------------------------------------------------
// weapons.data
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WeaponsTable {
    pub schema_version: u32,
    pub weapons: BTreeMap<String, WeaponDef>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WeaponDef {
    pub anti_airborne_infantry: bool,
    pub anti_airborne_vehicle: bool,
    pub anti_ground: bool,
    pub attack_range: String,
    pub clip_reload_ms: i64,
    pub clip_reload_ticks: i64,
    pub clip_size: i64,
    pub damage: String,
    pub damage_radius: String,
    pub damage_type: DamageTypeId,
    pub death_type: String,
    pub delay_ms: i64,
    pub delay_ticks: i64,
    pub detonation_fx: String,
    pub fire_fx: String,
    pub fire_sound: AudioEventId,
    pub hitscan: bool,
    pub min_range: String,
    pub name: String,
    pub projectile_object: Option<TemplateId>,
    pub radius_damage_affects: Vec<String>,
    pub weapon_speed: String,
}

// ---------------------------------------------------------------------------
// locomotors.data
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LocomotorsTable {
    pub schema_version: u32,
    pub locomotors: BTreeMap<String, LocomotorDef>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LocomotorDef {
    pub acceleration: String,
    pub appearance: String,
    pub braking: String,
    pub group_movement_priority: Option<String>,
    pub lift: Option<String>,
    pub lift_damaged: Option<String>,
    pub min_speed: Option<String>,
    pub min_turn_speed: String,
    pub name: String,
    pub preferred_height: Option<String>,
    pub speed: String,
    pub speed_damaged: String,
    pub stick_to_ground: bool,
    pub surfaces: Vec<String>,
    pub turn_rate: String,
    pub turn_rate_damaged: String,
    pub z_axis_behavior: String,
}

// ---------------------------------------------------------------------------
// commands.data
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CommandsTable {
    pub schema_version: u32,
    pub command_buttons: BTreeMap<String, CommandButtonDef>,
    pub command_sets: BTreeMap<String, Vec<CommandButtonId>>,
    pub max_slots: i64,
    pub object_command_set_overrides: BTreeMap<String, CommandSetId>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CommandButtonDef {
    pub border_type: String,
    pub command: CommandName,
    #[serde(default)]
    pub cost: Option<i64>,
    pub desc_label_key: Option<StringKey>,
    pub image: MappedImageId,
    pub name: String,
    pub options: Vec<String>,
    pub target_object: Option<TemplateId>,
    pub target_science: Option<ScienceId>,
    pub target_special_power: Option<PowerId>,
    pub target_upgrade: Option<UpgradeId>,
    pub text_label_key: StringKey,
    pub ui_kind: UiCommandKind,
}

// ---------------------------------------------------------------------------
// upgrades.data
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct UpgradesTable {
    pub schema_version: u32,
    pub upgrades: BTreeMap<String, UpgradeDef>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct UpgradeDef {
    pub build_cost: i64,
    pub build_ticks: i64,
    pub build_time_sec: String,
    pub button_image: MappedImageId,
    pub desc_key: StringKey,
    pub display_key: StringKey,
    pub effect: UpgradeEffect,
    pub name: String,
    pub prereq: Option<UpgradeId>,
    pub purchase_sites: UpgradePurchaseSites,
    pub truthful_desc: String,
    #[serde(rename = "type")]
    pub upgrade_type: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct UpgradePurchaseSites {
    pub buildings: Vec<TemplateId>,
    pub button: CommandButtonId,
    pub command_sets: Vec<CommandSetId>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    content = "params",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum UpgradeEffect {
    DamageTypeResist(DamageTypeResistParams),
    AutoDepositBonus(AutoDepositBonusParams),
    EmpMinesDeploy(EmpMinesDeployParams),
    DamageTakenMult(DamageTakenMultParams),
    Radar(RadarParams),
    CohesionAura(CohesionAuraParams),
    WorkerSpeedAndCapacity(WorkerSpeedAndCapacityParams),
    UnlockCapture(UnlockCaptureParams),
    DamageTypeBonus(DamageTypeBonusParams),
    OutOfCombatRegen(OutOfCombatRegenParams),
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DamageTypeResistParams {
    pub armor_override: BTreeMap<String, String>,
    pub damage_mult: BTreeMap<String, String>,
    pub target_kinds: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AutoDepositBonusParams {
    pub bonus_bps: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EmpMinesDeployParams {
    pub ability_cooldown_ticks: i64,
    pub ability_cost: i64,
    pub ability_spread_radius: String,
    pub arm_ticks: i64,
    pub blast_radius: String,
    pub emp_ticks: i64,
    pub explosion_damage: i64,
    pub mines_per_ability: i64,
    pub ring_max_mines_per_structure: i64,
    pub ring_perimeter_spacing: String,
    pub ring_radius_padding: String,
    pub ring_structures: bool,
    pub trigger_radius: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DamageTakenMultParams {
    pub mult: String,
    pub target_kinds: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RadarParams {
    pub side: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CohesionAuraParams {
    pub applies_to_sides: Vec<String>,
    pub check_interval_ticks: i64,
    pub cohesion_radius: String,
    pub damage_mult: String,
    pub exclude_kinds: Vec<String>,
    pub min_group_size: i64,
    pub speed_mult: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerSpeedAndCapacityParams {
    pub extra_boxes: i64,
    pub speed_mult: String,
    pub target_unit: TemplateId,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct UnlockCaptureParams {}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DamageTypeBonusParams {
    pub damage_mult: String,
    pub damage_types: Vec<DamageTypeId>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OutOfCombatRegenParams {
    pub out_of_combat_delay_ticks: i64,
    pub regen_bps_per_second: i64,
    pub reset_on_damage_taken: bool,
    pub reset_on_weapon_fire: bool,
    pub target_kinds: Vec<String>,
}

// ---------------------------------------------------------------------------
// sciences.data
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SciencesTable {
    pub schema_version: u32,
    pub sciences: BTreeMap<String, ScienceDef>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ScienceDef {
    pub cameo: MappedImageId,
    pub desc_key: StringKey,
    pub display_key: StringKey,
    pub faction_side: String,
    pub is_grantable: bool,
    pub mapped_power: Option<PowerId>,
    pub name: String,
    pub passive_effect: Option<SciencePassiveEffect>,
    pub point_cost: i64,
    pub prereq_sciences: Vec<ScienceId>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SciencePassiveEffect {
    pub kind: String,
    pub params: SciencePassiveParams,
    pub point_cost: i64,
    pub truthful_desc: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SciencePassiveParams {
    pub bounty_fraction: String,
    pub popup_text_key: StringKey,
    pub rounding: String,
    pub skip_under_construction: bool,
}

// ---------------------------------------------------------------------------
// powers.data
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PowersTable {
    pub schema_version: u32,
    pub powers: BTreeMap<String, PowerDef>,
    pub schedule_rules: PowerScheduleRules,
    pub targeting_rules: PowerTargetingRules,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PowerScheduleRules {
    pub airstrike_bombs: String,
    pub missile_impact_tick: String,
    pub periodic_pulses: String,
    pub salvo_spawn_ticks: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PowerTargetingRules {
    pub citation: String,
    pub default_requires_clear_shroud: bool,
    pub location_only: bool,
    pub paradrop_reject_underwater_enums: Vec<String>,
    pub shroud_exempt_enums: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PowerDef {
    pub cameo: MappedImageId,
    pub desc_key: StringKey,
    pub display_key: StringKey,
    #[serde(rename = "enum")]
    pub enum_name: String,
    pub initiate_sound: Option<AudioEventId>,
    pub name: String,
    pub power_params: PowerParams,
    pub provider_building: Option<TemplateId>,
    pub public_timer: bool,
    pub radius: String,
    pub reload_ms: i64,
    pub reload_ticks: i64,
    pub required_science: Option<ScienceId>,
    pub shortcut: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "handler", rename_all = "snake_case", deny_unknown_fields)]
pub enum PowerParams {
    MissileStrike {
        blast_rings: Vec<BlastRingDef>,
        damage_type: DamageTypeId,
        death_type: String,
        flight_ticks: i64,
        knockback_impulse: String,
        launch_delay_ticks: i64,
        scorch_fx: FxListId,
        truthful_desc: String,
    },
    Airstrike {
        bomb_interval_ticks: i64,
        bombs_per_jet: i64,
        damage: i64,
        damage_radius: String,
        damage_type: DamageTypeId,
        death_type: String,
        jet_count: i64,
        line_half_length: String,
        parallel_spacing: String,
        start_delay_ticks: i64,
        truthful_desc: String,
    },
    SpawnOcl {
        drop_visual_ticks: i64,
        formation_spread_radius: String,
        ocl: OclId,
        reject_underwater: bool,
        truthful_desc: String,
    },
    AreaReveal {
        allow_target_in_shroud: bool,
        duration_ticks: i64,
        reveal_radius: String,
        truthful_desc: String,
    },
    RepairZone {
        duration_ticks: i64,
        heal_per_pulse: i64,
        pulse_interval_ticks: i64,
        radius: String,
        truthful_desc: String,
    },
    OrbitalBeam {
        beam_damage_radius: String,
        damage_per_pulse: i64,
        damage_type: DamageTypeId,
        death_type: String,
        duration_ticks: i64,
        knockback_impulse: String,
        pulse_interval_ticks: i64,
        sweep_half_extent: String,
        truthful_desc: String,
        warmup_ticks: i64,
    },
    RocketSalvo {
        damage: i64,
        damage_type: DamageTypeId,
        death_type: String,
        hazard_damage_per_pulse: i64,
        hazard_damage_type: DamageTypeId,
        hazard_duration_ticks: i64,
        hazard_pulse_interval_ticks: i64,
        hazard_radius: String,
        interval_ticks: i64,
        leave_hazard: bool,
        rocket_count: i64,
        splash_radius: String,
        spread_radius: String,
        start_delay_ticks: i64,
        truthful_desc: String,
    },
    ArtilleryBarrage {
        damage: i64,
        damage_type: DamageTypeId,
        death_type: String,
        interval_ticks: i64,
        shell_count: i64,
        shell_flight_ticks: i64,
        splash_radius: String,
        spread_radius: String,
        start_delay_ticks: i64,
        truthful_desc: String,
    },
    EmpPulse {
        delay_ticks: i64,
        disabled_duration_ticks: i64,
        effect_radius: String,
        relationship_filter: String,
        truthful_desc: String,
    },
    Minefield {
        arm_ticks: i64,
        blast_radius: String,
        damage: i64,
        damage_type: DamageTypeId,
        detonation_inclusion_rule: String,
        emp_ticks: i64,
        max_mine_site_radius: String,
        mine_count: i64,
        trigger_radius: String,
        truthful_desc: String,
    },
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BlastRingDef {
    pub delay_ticks: i64,
    pub inner_radius: String,
    pub max_damage: i64,
    pub min_damage: i64,
    pub outer_radius: String,
}

// ---------------------------------------------------------------------------
// ocl.data
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OclTable {
    pub schema_version: u32,
    pub ocls: BTreeMap<String, OclDef>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OclDef {
    pub entries: Vec<OclEntryDef>,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OclEntryDef {
    pub count: i64,
    pub disposition: Vec<String>,
    pub kind: String,
    pub mass: Option<String>,
    pub min_dist_a: Option<String>,
    pub min_dist_b: Option<String>,
    pub model_names: Vec<String>,
    pub object_names: Vec<TemplateId>,
    pub spread_formation: bool,
}

// ---------------------------------------------------------------------------
// fx.data
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FxTable {
    pub schema_version: u32,
    pub damage_fx: DamageFxDef,
    pub fx_lists: BTreeMap<String, FxListDef>,
    pub particle_systems: BTreeMap<String, ParticleSystemDef>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DamageFxDef {
    pub amount_for_major_fx: BTreeMap<String, i64>,
    pub major_fx: BTreeMap<String, FxListId>,
    pub minor_fx: BTreeMap<String, FxListId>,
    pub name: String,
    pub throttle_time_ms: BTreeMap<String, i64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FxListDef {
    pub name: String,
    pub particle_systems: Vec<String>,
    pub sounds: Vec<AudioEventId>,
    pub view_shakes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ParticleSystemDef {
    pub fields: BTreeMap<String, String>,
    pub name: String,
    pub texture: String,
}

// ---------------------------------------------------------------------------
// gamedata.data
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GameDataTable {
    pub camera: CameraDef,
    pub capture: CaptureDef,
    pub construction: ConstructionDef,
    pub credits: CreditsDef,
    pub economy: EconomyDef,
    pub lod_presets: BTreeMap<String, BTreeMap<String, String>>,
    pub move_hint_name: String,
    pub partition_cell_size: String,
    pub player_kill_xp: PlayerKillXpDef,
    pub ranks: Vec<RankDef>,
    pub schema_version: u32,
    pub skirmish_defaults: SkirmishDefaultsDef,
    pub timing: TimingDef,
    pub veterancy: VeterancyDef,
    pub water_sets: BTreeMap<String, WaterSetDef>,
    pub weather: WeatherDef,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CameraDef {
    pub edge_scroll_px: i64,
    pub fov_deg: String,
    pub initial_height: String,
    pub max_height: String,
    pub min_height: String,
    pub pitch_deg: String,
    pub pitch_max_deg: String,
    pub pitch_min_deg: String,
    pub wheel_zoom_step: String,
    pub yaw_deg: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureDef {
    pub capture_requires_upgrade: UpgradeId,
    pub channel_ticks: i64,
    pub clear_emp_on_capture: bool,
    pub face_target_required: bool,
    pub queue_refund_percent: String,
    pub range_padding: String,
    pub refund_queue_to_previous_owner: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ConstructionDef {
    pub allowed_height_variation: String,
    pub dozer_bored_idle_ticks: i64,
    pub dozer_bored_radius_ai: String,
    pub dozer_bored_radius_human: String,
    pub dozer_repair_rate_per_sec: String,
    pub min_dist_from_edge: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CreditsDef {
    pub colors: CreditsColorsDef,
    pub lines: Vec<CreditsLineDef>,
    pub scroll_down: bool,
    pub scroll_rate: i64,
    pub scroll_rate_every_frames: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CreditsColorsDef {
    pub minor_title: [u8; 4],
    pub normal: [u8; 4],
    pub title: [u8; 4],
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CreditsLineDef {
    pub style: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EconomyDef {
    pub cancel_refund_percentage: String,
    pub low_energy_max_speed: String,
    pub low_energy_min_speed: String,
    pub low_energy_penalty_modifier: String,
    pub max_production_queue: i64,
    pub multiple_factory: String,
    pub sell_duration_ticks: i64,
    pub sell_percentage: String,
    pub supply_action_delay_ticks: i64,
    pub supply_box_value: i64,
    pub supply_scan_distance: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerKillXpDef {
    pub conditions: String,
    pub formula: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RankDef {
    pub level: i64,
    pub rank_name_key: StringKey,
    pub science_points_granted: i64,
    pub skill_points_needed: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SkirmishDefaultsDef {
    pub ai_handicap_rules_note: String,
    pub default_color: String,
    pub default_faction: String,
    pub default_slot0: String,
    pub default_slot1: String,
    pub default_start_pos: String,
    pub default_starting_cash: i64,
    pub default_team: String,
    pub other_active_slots_up_to_map_num_players: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TimingDef {
    pub logic_ticks_per_second: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VeterancyDef {
    pub cumulative_xp_thresholds: Vec<i64>,
    pub description: String,
    pub eligible: String,
    pub kill_xp_value_formula: String,
    pub weapon_damage_mult_by_level: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WaterSetDef {
    pub diffuse_color: [u8; 4],
    pub sky_texels_per_unit: String,
    pub sky_texture: String,
    pub transparent_diffuse_color: [u8; 4],
    pub u_scroll_per_ms: String,
    pub v_scroll_per_ms: String,
    pub water_repeat_count: i64,
    pub water_texture: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WeatherDef {
    pub snow_amplitude: String,
    pub snow_box_density: String,
    pub snow_box_dimensions: String,
    pub snow_enabled: bool,
    pub snow_frequency_scale_x: String,
    pub snow_frequency_scale_y: String,
    pub snow_quad_size: String,
    pub snow_texture: String,
    pub snow_velocity: String,
}

// ---------------------------------------------------------------------------
// ai_profiles.data
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AiProfilesTable {
    pub schema_version: u32,
    pub factions: BTreeMap<String, AiFactionDef>,
    pub global: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AiFactionDef {
    pub base_defense_structure: TemplateId,
    pub build_list: Vec<AiBuildEntryDef>,
    pub general_powers: Vec<PowerId>,
    pub resource_gatherers: ResourceGatherersDef,
    pub skill_set: Vec<ScienceId>,
    pub superweapon: PowerId,
    pub supply_building: TemplateId,
    pub teams: Vec<AiTeamDef>,
    pub upgrade_priorities: Vec<UpgradeId>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AiBuildEntryDef {
    pub automatically_build: bool,
    pub initially_built: bool,
    pub rebuilds: i64,
    pub structure: TemplateId,
    pub x: String,
    pub y: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceGatherersDef {
    pub easy: i64,
    pub hard: i64,
    pub normal: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AiTeamDef {
    pub delay_s: i64,
    pub is_defense: bool,
    pub key: String,
    pub max_instances: i64,
    pub min_credits: i64,
    pub path: Option<String>,
    pub prereq_obj: TemplateId,
    pub priority: i64,
    pub units: Vec<AiTeamUnitDef>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AiTeamUnitDef {
    pub max_count: i64,
    pub min_count: i64,
    pub template: TemplateId,
}

// ---------------------------------------------------------------------------
// factions.data
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FactionsTable {
    pub schema_version: u32,
    pub campaigns: Vec<CampaignDef>,
    pub default_starting_money: i64,
    pub factions: BTreeMap<String, FactionDef>,
    pub multiplayer_colors: Vec<MultiplayerColorDef>,
    pub multiplayer_settings: MultiplayerSettingsDef,
    pub starting_money_choices: Vec<StartingMoneyChoiceDef>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CampaignDef {
    pub id: String,
    pub is_challenge: bool,
    pub missions: Vec<CampaignMissionDef>,
    pub name_key: StringKey,
    pub player_faction: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CampaignMissionDef {
    pub id: String,
    pub location_key: StringKey,
    pub map_id: MapId,
    pub name_key: StringKey,
    pub objective_key: StringKey,
    pub unit_name_keys: Vec<StringKey>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FactionDef {
    pub accent_color: [u8; 3],
    pub ambient_music: String,
    pub base_defense: TemplateId,
    pub beacon: TemplateId,
    pub combat_music: String,
    pub desc_key: StringKey,
    pub display_key: StringKey,
    pub display_name: String,
    pub emblem_image: MappedImageId,
    pub grantable_sciences: Vec<ScienceId>,
    pub harvester: TemplateId,
    pub initial_science_purchase_points: i64,
    pub intrinsic_sciences: Vec<ScienceId>,
    pub load_image: MappedImageId,
    pub portrait_image: MappedImageId,
    pub primary_color: [u8; 3],
    pub score_image: MappedImageId,
    pub secondary_color: [u8; 3],
    pub score_music: String,
    pub short_code: String,
    pub side: String,
    pub skirmish_side: String,
    pub starting_building: TemplateId,
    pub starting_unit: TemplateId,
    pub superweapon_building: TemplateId,
    pub superweapon_power: PowerId,
    pub template_name: String,
    pub uses_power: bool,
    pub voice_prefix: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MultiplayerColorDef {
    pub name: String,
    pub rgb: [u8; 3],
    pub tooltip_key: StringKey,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MultiplayerSettingsDef {
    pub max_beacons_per_player: i64,
    pub show_random_color: bool,
    pub show_random_player_template: bool,
    pub show_random_start_pos: bool,
    pub start_countdown_seconds: i64,
    pub use_shroud: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StartingMoneyChoiceDef {
    pub default: bool,
    pub value: i64,
}

// ---------------------------------------------------------------------------
// input_defaults.data
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct InputDefaultsTable {
    pub schema_version: u32,
    pub actions: BTreeMap<String, Vec<KeyBindingDef>>,
    pub default_use_alternate_mouse: bool,
    pub double_click_ms: i64,
    pub drag_tolerance_3d: i64,
    pub drag_tolerance_ms: i64,
    pub drag_tolerance_px: i64,
    pub prefer_selection_modifier: String,
    pub right_mouse_scroll_with_alternate_mouse: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KeyBindingDef {
    pub key: String,
    pub mods: String,
}

// ---------------------------------------------------------------------------
// strings_en.data
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StringsTable {
    pub schema_version: u32,
    pub locale: String,
    pub strings: BTreeMap<String, String>,
}
