"""Canonical single-source-of-truth registry for LiberatedCommander.

Every Wave 2 generator (3D W3D models, 71-path INI suite, textures/atlases/
strings/WND UI, Skirmish/MP SCB scripts, and maps) imports from this module
so all Object, Weapon, Armor, Locomotor, Upgrade, Science, SpecialPower,
CommandButton, CommandSet, Model, Texture, AudioEvent, MappedImage, and CSF
identifiers match 100% with zero mismatches.

Legal note (GPLv3 Section 7):
- User-facing names are strictly original and trademark-free:
  "LiberatedCommander"
  "Allied Coalition" (internal engine side key: America)
  "Iron Syndicate"   (internal engine side key: China)
  "Desert Insurgents"(internal engine side key: GLA)
- Internal engine side keys ("America", "China", "GLA", "Civilian", "Observer")
  are retained ONLY under the hood where the open-source C++ engine expects
  those exact strings for UI/AI/score/load-screen dispatch.
"""

from dataclasses import dataclass, field
from typing import Dict, List, Optional, Tuple


GAME_TITLE = "LiberatedCommander"
GAME_SUBTITLE = "Open-Source Real-Time Strategy"
GAME_VERSION = "1.0.0"

# ---------------------------------------------------------------------------
# Internal <-> Display Faction Definitions
# ---------------------------------------------------------------------------

FACTIONS: Dict[str, Dict] = {
    "America": {
        "template_name": "FactionAmerica",
        "skirmish_side": "SkirmishAmerica",
        "side": "America",
        "display_name": "Allied Coalition",
        "display_key": "GUI:FactionAlliedCoalition",
        "desc_key": "GUI:FactionAlliedCoalitionDesc",
        "short_code": "COA",
        "voice_prefix": "coa",
        "primary_color": (56, 128, 220),
        "secondary_color": (215, 225, 238),
        "accent_color": (100, 190, 255),
        "uses_power": True,
        "starting_building": "CoalitionCommandHQ",
        "starting_unit": "CoalitionDozer",
        "harvester": "CoalitionSupplyVTOL",
        "beacon": "LiberatedCommanderBeacon",
        "base_defense": "CoalitionSAMBattery",
        "load_image": "LoadScreen_Coalition",
        "score_image": "ScoreScreen_Coalition",
        "emblem_image": "Emblem_Coalition",
        "portrait_image": "Portrait_Coalition",
        "score_music": "Score_Victory",
        "ambient_music": "Coalition_Ambient_01",
        "combat_music": "Coalition_Combat_01",
    },
    "China": {
        "template_name": "FactionChina",
        "skirmish_side": "SkirmishChina",
        "side": "China",
        "display_name": "Iron Syndicate",
        "display_key": "GUI:FactionIronSyndicate",
        "desc_key": "GUI:FactionIronSyndicateDesc",
        "short_code": "SYN",
        "voice_prefix": "syn",
        "primary_color": (185, 42, 42),
        "secondary_color": (92, 102, 76),
        "accent_color": (235, 165, 55),
        "uses_power": True,
        "starting_building": "SyndicateCommandCitadel",
        "starting_unit": "SyndicateDozer",
        "harvester": "SyndicateSupplyTruck",
        "beacon": "LiberatedCommanderBeacon",
        "base_defense": "SyndicateAutocannonTurret",
        "load_image": "LoadScreen_Syndicate",
        "score_image": "ScoreScreen_Syndicate",
        "emblem_image": "Emblem_Syndicate",
        "portrait_image": "Portrait_Syndicate",
        "score_music": "Score_Victory",
        "ambient_music": "Syndicate_Ambient_01",
        "combat_music": "Syndicate_Combat_01",
    },
    "GLA": {
        "template_name": "FactionGLA",
        "skirmish_side": "SkirmishGLA",
        "side": "GLA",
        "display_name": "Desert Insurgents",
        "display_key": "GUI:FactionDesertInsurgents",
        "desc_key": "GUI:FactionDesertInsurgentsDesc",
        "short_code": "INS",
        "voice_prefix": "ins",
        "primary_color": (205, 148, 42),
        "secondary_color": (132, 114, 78),
        "accent_color": (240, 195, 85),
        "uses_power": False,
        "starting_building": "InsurgentCommand",
        "starting_unit": "InsurgentWorker",
        "harvester": "InsurgentWorker",
        "beacon": "LiberatedCommanderBeacon",
        "base_defense": "InsurgentAASite",
        "load_image": "LoadScreen_Insurgents",
        "score_image": "ScoreScreen_Insurgents",
        "emblem_image": "Emblem_Insurgents",
        "portrait_image": "Portrait_Insurgents",
        "score_music": "Score_Victory",
        "ambient_music": "Insurgents_Ambient_01",
        "combat_music": "Insurgents_Combat_01",
    },
}

PLAYABLE_FACTIONS = ["America", "China", "GLA"]

# Standard Zero Hour skirmish side names expected in .map SidesList
STANDARD_SKIRMISH_SIDES = [
    ("SkirmishAmerica", "FactionAmerica"),
    ("SkirmishChina", "FactionChina"),
    ("SkirmishGLA", "FactionGLA"),
]

# ---------------------------------------------------------------------------
# Dataclasses for Buildings, Units, Weapons, Upgrades, Sciences, Powers
# ---------------------------------------------------------------------------

@dataclass
class BuildingDef:
    name: str
    side: str
    display_name: str
    model: str
    cameo: str
    cost: int
    build_time: float
    health: int
    power: int = 0
    radius: float = 38.0
    height: float = 32.0
    shape: str = "hq"            # visual archetype for 3D model generator
    role: str = "structure"      # hq|power|supply|barracks|factory|airfield|tech|defense|bunker|drop|superweapon|tunnel|trap|market
    prereqs: List[str] = field(default_factory=list)
    weapon: Optional[str] = None
    armor: str = "ArmorStructure"
    vision: float = 250.0
    shroud: float = 280.0
    command_set: str = ""
    desc: str = ""
    is_garrison: bool = False
    has_turret: bool = False
    can_produce_infantry: bool = False
    can_produce_vehicle: bool = False
    can_produce_air: bool = False
    can_produce_dozer: bool = False
    supply_dock: bool = False
    special_power: Optional[str] = None
    energy_prod: int = 0
    cash_gen: int = 0


@dataclass
class UnitDef:
    name: str
    side: str
    display_name: str
    model: str
    cameo: str
    cost: int
    build_time: float
    health: int
    speed: float
    kind: str                    # infantry|vehicle|aircraft|heli|dozer|harvester|hero
    shape: str                   # visual archetype for 3D model generator
    weapon: Optional[str] = None
    armor: str = "ArmorVehicleMedium"
    locomotor: str = "LocoTank"
    radius: float = 12.0
    height: float = 12.0
    vision: float = 220.0
    shroud: float = 250.0
    prereqs: List[str] = field(default_factory=list)
    has_turret: bool = False
    command_set: str = ""
    voice_arch: str = "veh"      # inf|veh|air|bld|hero
    desc: str = ""
    is_hero: bool = False
    can_capture: bool = False
    can_heal: bool = False
    can_stealth: bool = False
    transport_slots: int = 0
    crush_level: int = 0
    supply_capacity: int = 0


@dataclass
class WeaponDef:
    name: str
    damage: float
    damage_radius: float
    attack_range: float
    delay_ms: int
    clip_size: int = 0
    reload_ms: int = 0
    damage_type: str = "ARMOR_PIERCING"
    death_type: str = "NORMAL"
    projectile_speed: float = 0.0
    projectile_obj: Optional[str] = None
    fire_fx: str = "FX_CannonFire"
    detonation_fx: str = "FX_ExplosionSmall"
    anti_ground: bool = True
    anti_air: bool = False
    fire_sound: str = "sfx_cannon_heavy"
    min_range: float = 0.0


@dataclass
class UpgradeDef:
    name: str
    side: str
    display_name: str
    desc: str
    cameo: str
    cost: int
    build_time: float
    utype: str = "PLAYER"        # PLAYER or OBJECT


@dataclass
class ScienceDef:
    name: str
    display_name: str
    desc: str
    cost: int = 1
    prereq: Optional[str] = None
    is_grantable: bool = True


@dataclass
class SpecialPowerDef:
    name: str
    display_name: str
    desc: str
    cameo: str
    enum_name: str
    reload_ms: int
    required_science: Optional[str] = None
    radius: float = 90.0
    public_timer: bool = False
    shortcut: bool = True
    sound: str = "sfx_superweapon_launch"


# ---------------------------------------------------------------------------
# Buildings (11 Coalition, 11 Syndicate, 10 Insurgents = 32 playable)
# ---------------------------------------------------------------------------

BUILDINGS: List[BuildingDef] = [
    # --- Allied Coalition ---
    BuildingDef("CoalitionCommandHQ", "America", "Command HQ", "cb_coa_hq", "Cam_COA_HQ", 2000, 15.0, 3200, 0, 56, 42, "hq_coa", "hq",
                vision=360, shroud=420, command_set="CS_CoalitionHQ", desc="Central command hub. Trains Dozers and authorizes base powers.",
                can_produce_dozer=True, armor="ArmorCommandCenter"),
    BuildingDef("CoalitionFusionGen", "America", "Fusion Generator", "cb_coa_pow", "Cam_COA_Pow", 800, 6.0, 1000, 6, 30, 30, "power_coa", "power",
                prereqs=["CoalitionCommandHQ"], command_set="CS_StructureSell", desc="Generates +6 power for Coalition systems."),
    BuildingDef("CoalitionSupplyDepot", "America", "Supply Depot", "cb_coa_sup", "Cam_COA_Sup", 2000, 10.0, 1800, -1, 48, 28, "supply_coa", "supply",
                prereqs=["CoalitionCommandHQ"], command_set="CS_CoalitionSupply", desc="Processes supplies and dispatches a free Supply VTOL.",
                supply_dock=True),
    BuildingDef("CoalitionBarracks", "America", "Barracks", "cb_coa_bar", "Cam_COA_Bar", 600, 7.0, 1500, 0, 42, 26, "barracks_coa", "barracks",
                prereqs=["CoalitionCommandHQ"], command_set="CS_CoalitionBarracks", desc="Trains Coalition infantry and specialists.",
                can_produce_infantry=True),
    BuildingDef("CoalitionArmorFoundry", "America", "Armor Foundry", "cb_coa_fac", "Cam_COA_Fac", 2000, 12.0, 2400, -1, 56, 32, "factory_coa", "factory",
                prereqs=["CoalitionFusionGen", "CoalitionSupplyDepot"], command_set="CS_CoalitionFactory", desc="Constructs armored vehicles and support units.",
                can_produce_vehicle=True),
    BuildingDef("CoalitionAirbase", "America", "Airbase", "cb_coa_air", "Cam_COA_Air", 1000, 10.0, 1800, -2, 54, 22, "airfield_coa", "airfield",
                prereqs=["CoalitionSupplyDepot", "CoalitionFusionGen"], command_set="CS_CoalitionAirfield", desc="Builds and rearms Coalition aircraft.",
                can_produce_air=True),
    BuildingDef("CoalitionTacticalOps", "America", "Tactical Ops Center", "cb_coa_tech", "Cam_COA_Tech", 1500, 12.0, 1600, -2, 42, 46, "tech_coa", "tech",
                prereqs=["CoalitionArmorFoundry"], command_set="CS_CoalitionTech", desc="Enables advanced Coalition units, radar, and upgrades."),
    BuildingDef("CoalitionSAMBattery", "America", "SAM Battery", "cb_coa_sam", "Cam_COA_SAM", 900, 8.0, 1100, -2, 24, 24, "turret_sam", "defense",
                prereqs=["CoalitionFusionGen"], weapon="Wep_CoalitionSAM", has_turret=True, vision=320, shroud=340,
                command_set="CS_StructureSell", desc="All-aspect missile defense effective vs aircraft and armor."),
    BuildingDef("CoalitionFireBase", "America", "Fire Base", "cb_coa_fb", "Cam_COA_FB", 1000, 9.0, 1400, -1, 30, 24, "bunker_coa", "bunker",
                prereqs=["CoalitionBarracks"], weapon="Wep_CoalitionFB", has_turret=True, is_garrison=True, vision=300, shroud=320,
                command_set="CS_StructureGarrison", desc="Fortified artillery bunker with infantry firing ports."),
    BuildingDef("CoalitionSupplyDrop", "America", "Supply Drop Pad", "cb_coa_drop", "Cam_COA_Drop", 2500, 16.0, 1400, -4, 42, 18, "drop_coa", "drop",
                prereqs=["CoalitionTacticalOps"], command_set="CS_StructureSell", cash_gen=2400, desc="Receives periodic orbital/air supply drops for steady income."),
    BuildingDef("CoalitionOrbitalBeam", "America", "Orbital Beam Uplink", "cb_coa_sw", "Cam_COA_SW", 5000, 25.0, 2600, -10, 50, 52, "sw_coa", "superweapon",
                prereqs=["CoalitionTacticalOps"], command_set="CS_CoalitionSW", special_power="SP_OrbitalBeam", desc="Superweapon: Fires a devastating high-energy orbital beam."),

    # --- Iron Syndicate ---
    BuildingDef("SyndicateCommandCitadel", "China", "Command Citadel", "cb_syn_hq", "Cam_SYN_HQ", 2000, 15.0, 3600, 0, 58, 44, "hq_syn", "hq",
                vision=360, shroud=420, command_set="CS_SyndicateHQ", desc="Heavily armored Syndicate command center.",
                can_produce_dozer=True, armor="ArmorCommandCenter"),
    BuildingDef("SyndicateReactorCore", "China", "Reactor Core", "cb_syn_pow", "Cam_SYN_Pow", 1000, 8.0, 1300, 10, 36, 40, "power_syn", "power",
                prereqs=["SyndicateCommandCitadel"], command_set="CS_StructureSell", desc="Generates +10 power for Syndicate industry."),
    BuildingDef("SyndicateSupplyRefinery", "China", "Supply Refinery", "cb_syn_sup", "Cam_SYN_Sup", 2000, 10.0, 2000, -1, 48, 28, "supply_syn", "supply",
                prereqs=["SyndicateCommandCitadel"], command_set="CS_SyndicateSupply", desc="Refines resources and dispatches an Armored Supply Truck.",
                supply_dock=True),
    BuildingDef("SyndicateGarrison", "China", "Infantry Garrison", "cb_syn_bar", "Cam_SYN_Bar", 500, 7.0, 1600, 0, 42, 26, "barracks_syn", "barracks",
                prereqs=["SyndicateCommandCitadel"], command_set="CS_SyndicateBarracks", desc="Trains Syndicate shock troops and specialists.",
                can_produce_infantry=True),
    BuildingDef("SyndicateVehiclePlant", "China", "Heavy Vehicle Plant", "cb_syn_fac", "Cam_SYN_Fac", 2000, 12.0, 2600, -1, 58, 34, "factory_syn", "factory",
                prereqs=["SyndicateReactorCore", "SyndicateSupplyRefinery"], command_set="CS_SyndicateFactory", desc="Produces heavy tanks, artillery, and support armor.",
                can_produce_vehicle=True),
    BuildingDef("SyndicateAirfield", "China", "Forward Airfield", "cb_syn_air", "Cam_SYN_Air", 1000, 10.0, 1800, -2, 56, 20, "airfield_syn", "airfield",
                prereqs=["SyndicatePropagandaTower"], command_set="CS_SyndicateAirfield", desc="Builds and services Syndicate Interceptor jets.",
                can_produce_air=True),
    BuildingDef("SyndicatePropagandaTower", "China", "Propaganda Tower", "cb_syn_tech", "Cam_SYN_Tech", 1500, 12.0, 1900, -3, 38, 52, "tech_syn", "tech",
                prereqs=["SyndicateVehiclePlant"], command_set="CS_SyndicateTech", desc="Unlocks heavy armor, air force, and heals nearby allies."),
    BuildingDef("SyndicateAutocannonTurret", "China", "Autocannon Turret", "cb_syn_gun", "Cam_SYN_Gun", 1200, 8.0, 1400, -2, 24, 24, "turret_gat", "defense",
                prereqs=["SyndicateReactorCore"], weapon="Wep_SyndicateGatling", has_turret=True, vision=320, shroud=340,
                command_set="CS_StructureSell", desc="High-rate rotary autocannon effective vs infantry and aircraft."),
    BuildingDef("SyndicateConcreteBunker", "China", "Concrete Bunker", "cb_syn_bun", "Cam_SYN_Bun", 400, 5.0, 1600, 0, 28, 22, "bunker_syn", "bunker",
                prereqs=["SyndicateGarrison"], is_garrison=True, vision=260, shroud=280,
                command_set="CS_StructureGarrison", desc="Reinforced infantry bunker for base defense."),
    BuildingDef("SyndicateSignalCenter", "China", "Cyber Signal Center", "cb_syn_sig", "Cam_SYN_Sig", 2200, 14.0, 1500, -3, 40, 38, "sig_syn", "drop",
                prereqs=["SyndicatePropagandaTower"], command_set="CS_StructureSell", cash_gen=2000, desc="Generates continuous electronic trade revenue."),
    BuildingDef("SyndicateBallisticSilo", "China", "Ballistic Silo", "cb_syn_sw", "Cam_SYN_SW", 5000, 25.0, 3000, -10, 50, 48, "sw_syn", "superweapon",
                prereqs=["SyndicatePropagandaTower"], command_set="CS_SyndicateSW", special_power="SP_BallisticMissile", desc="Superweapon: Launches a strategic thermobaric missile."),

    # --- Desert Insurgents ---
    BuildingDef("InsurgentCommand", "GLA", "Rebel Command", "cb_ins_hq", "Cam_INS_HQ", 2000, 14.0, 2800, 0, 52, 34, "hq_ins", "hq",
                vision=360, shroud=420, command_set="CS_InsurgentHQ", desc="Mobile desert command post. Trains Workers.",
                can_produce_dozer=True, armor="ArmorCommandCenter"),
    BuildingDef("InsurgentSupplyStash", "GLA", "Supply Stash", "cb_ins_sup", "Cam_INS_Sup", 1500, 8.0, 1600, 0, 46, 24, "supply_ins", "supply",
                prereqs=["InsurgentCommand"], command_set="CS_InsurgentSupply", desc="Collects scavenged supplies and spawns a Worker.",
                supply_dock=True),
    BuildingDef("InsurgentTrainingCamp", "GLA", "Training Camp", "cb_ins_bar", "Cam_INS_Bar", 500, 6.0, 1400, 0, 40, 24, "barracks_ins", "barracks",
                prereqs=["InsurgentCommand"], command_set="CS_InsurgentBarracks", desc="Trains resilient Insurgent fighters and saboteurs.",
                can_produce_infantry=True),
    BuildingDef("InsurgentArmsDealer", "GLA", "Arms Dealer", "cb_ins_fac", "Cam_INS_Fac", 2000, 11.0, 2400, 0, 56, 30, "factory_ins", "factory",
                prereqs=["InsurgentSupplyStash"], command_set="CS_InsurgentFactory", desc="Assembles desert raiders, tanks, and rocket trucks.",
                can_produce_vehicle=True),
    BuildingDef("InsurgentWarPalace", "GLA", "War Palace", "cb_ins_tech", "Cam_INS_Tech", 2500, 14.0, 2600, 0, 48, 42, "tech_ins", "tech",
                prereqs=["InsurgentArmsDealer"], is_garrison=True, command_set="CS_InsurgentTech", desc="Garrisonable stronghold unlocking heavy Insurgent tech."),
    BuildingDef("InsurgentBlackMarket", "GLA", "Black Market", "cb_ins_drop", "Cam_INS_Drop", 2500, 14.0, 1500, 0, 40, 26, "drop_ins", "drop",
                prereqs=["InsurgentWarPalace"], command_set="CS_InsurgentMarket", cash_gen=2000, desc="Generates steady cash and provides Insurgent upgrades."),
    BuildingDef("InsurgentTunnelNetwork", "GLA", "Tunnel Network", "cb_ins_tun", "Cam_INS_Tun", 800, 7.0, 1400, 0, 32, 18, "tunnel_ins", "tunnel",
                prereqs=["InsurgentTrainingCamp"], weapon="Wep_InsurgentMG", has_turret=True, is_garrison=True, vision=260, shroud=280,
                command_set="CS_StructureGarrison", desc="Defensive tunnel bunker linking Insurgent forces."),
    BuildingDef("InsurgentAASite", "GLA", "Anti-Air Site", "cb_ins_aa", "Cam_INS_AA", 900, 7.0, 1100, 0, 26, 22, "turret_stinger", "defense",
                prereqs=["InsurgentTrainingCamp"], weapon="Wep_InsurgentStinger", has_turret=True, vision=320, shroud=340,
                command_set="CS_StructureSell", desc="Missile emplacement effective vs aircraft and vehicles."),
    BuildingDef("InsurgentDemoTrap", "GLA", "Demo Trap", "cb_ins_trap", "Cam_INS_Trap", 400, 4.0, 400, 0, 14, 8, "trap_ins", "trap",
                prereqs=["InsurgentTrainingCamp"], weapon="Wep_InsurgentTrap", command_set="CS_StructureSell", desc="Concealed explosive charge guarding base approaches."),
    BuildingDef("InsurgentRocketSilo", "GLA", "Rocket Barrage Silo", "cb_ins_sw", "Cam_INS_SW", 5000, 24.0, 2500, 0, 50, 38, "sw_ins", "superweapon",
                prereqs=["InsurgentWarPalace"], command_set="CS_InsurgentSW", special_power="SP_RocketBarrage", desc="Superweapon: Launches a toxic-warhead saturation barrage."),
]


# ---------------------------------------------------------------------------
# Units (13 Coalition, 13 Syndicate, 13 Insurgents = 39 playable)
# ---------------------------------------------------------------------------

UNITS: List[UnitDef] = [
    # --- Allied Coalition ---
    UnitDef("CoalitionDozer", "America", "Construction Dozer", "uv_coa_dozer", "Cam_COA_Dozer", 1000, 6.0, 320, 42, "dozer", "dozer_coa",
            armor="ArmorDozer", locomotor="LocoDozer", radius=14, height=12, command_set="CS_CoalitionDozer", voice_arch="bld", crush_level=1,
            desc="Constructs and repairs Coalition base structures."),
    UnitDef("CoalitionSupplyVTOL", "America", "Supply VTOL", "uv_coa_vtol", "Cam_COA_VTOL", 1200, 10.0, 380, 90, "harvester", "vtol_coa",
            armor="ArmorAircraft", locomotor="LocoHeli", radius=18, height=16, command_set="CS_UnitBasic", voice_arch="air", supply_capacity=600,
            desc="Twin-rotor cargo VTOL that harvests supplies by air."),
    UnitDef("CoalitionAssaultTrooper", "America", "Assault Trooper", "ui_coa_inf", "Cam_COA_Inf", 225, 4.0, 120, 30, "infantry", "inf_coa_rifle",
            weapon="Wep_CoalitionRifle", armor="ArmorInfantry", locomotor="LocoInfantry", radius=6, height=10, command_set="CS_UnitCapture",
            voice_arch="inf", can_capture=True, desc="Versatile infantry effective vs troops and garrisonable."),
    UnitDef("CoalitionATSpecialist", "America", "Anti-Armor Specialist", "ui_coa_at", "Cam_COA_AT", 300, 5.0, 100, 26, "infantry", "inf_coa_at",
            weapon="Wep_CoalitionAT", armor="ArmorInfantry", locomotor="LocoInfantry", radius=6, height=10, command_set="CS_UnitBasic",
            voice_arch="inf", desc="Guided missile trooper strong against armor and aircraft."),
    UnitDef("CoalitionSniper", "America", "Tactical Sniper", "ui_coa_hero", "Cam_COA_Hero", 1500, 14.0, 260, 36, "hero", "inf_coa_hero",
            weapon="Wep_CoalitionSniper", armor="ArmorHero", locomotor="LocoInfantry", radius=7, height=11, prereqs=["CoalitionTacticalOps"],
            command_set="CS_UnitBasic", voice_arch="hero", is_hero=True, can_stealth=True, desc="Elite stealth commando with long-range anti-infantry rifle."),
    UnitDef("CoalitionReconBuggy", "America", "Recon Buggy", "uv_coa_humv", "Cam_COA_Humv", 700, 7.0, 260, 75, "vehicle", "veh_buggy_coa",
            weapon="Wep_CoalitionMG", armor="ArmorVehicleLight", locomotor="LocoWheeled", radius=12, height=10, has_turret=True,
            command_set="CS_UnitBasic", voice_arch="veh", transport_slots=5, desc="Fast scout vehicle that fires while moving and carries infantry."),
    UnitDef("CoalitionMBT", "America", "Coalition Battle Tank", "uv_coa_mbt", "Cam_COA_MBT", 900, 9.0, 480, 46, "vehicle", "veh_tank_coa",
            weapon="Wep_CoalitionCannon", armor="ArmorVehicleMedium", locomotor="LocoTank", radius=15, height=12, has_turret=True,
            command_set="CS_UnitBasic", voice_arch="veh", crush_level=2, desc="Reliable main battle tank forming the armored spearhead."),
    UnitDef("CoalitionDualTank", "America", "Sentinel Heavy Tank", "uv_coa_htank", "Cam_COA_HTank", 1100, 11.0, 560, 44, "vehicle", "veh_htank_coa",
            weapon="Wep_CoalitionHeavyCannon", armor="ArmorVehicleHeavy", locomotor="LocoTank", radius=16, height=13, has_turret=True,
            prereqs=["CoalitionTacticalOps"], command_set="CS_UnitBasic", voice_arch="veh", crush_level=2, desc="Up-armored tank with heavy precision cannon."),
    UnitDef("CoalitionMissileLauncher", "America", "Tomahawk Launcher", "uv_coa_arty", "Cam_COA_Arty", 1200, 12.0, 260, 38, "vehicle", "veh_mlrs_coa",
            weapon="Wep_CoalitionTomahawk", armor="ArmorVehicleLight", locomotor="LocoWheeled", radius=16, height=14, has_turret=True,
            prereqs=["CoalitionTacticalOps"], command_set="CS_UnitBasic", voice_arch="veh", desc="Long-range guided cruise missile artillery."),
    UnitDef("CoalitionAmbulance", "America", "Field Ambulance", "uv_coa_med", "Cam_COA_Med", 600, 7.0, 280, 58, "vehicle", "veh_med_coa",
            armor="ArmorVehicleLight", locomotor="LocoWheeled", radius=13, height=12, command_set="CS_UnitBasic", voice_arch="veh", can_heal=True,
            desc="Support vehicle that repairs and heals nearby allied forces."),
    UnitDef("CoalitionStrikeJet", "America", "Falcon Strike Jet", "ua_coa_jet", "Cam_COA_Jet", 1400, 13.0, 300, 145, "aircraft", "air_jet_coa",
            weapon="Wep_CoalitionAirMissile", armor="ArmorAircraft", locomotor="LocoJet", radius=16, height=10,
            command_set="CS_UnitBasic", voice_arch="air", desc="High-speed multirole fighter with precision air-to-ground missiles."),
    UnitDef("CoalitionStealthBomber", "America", "Spectre Bomber", "ua_coa_bmb", "Cam_COA_Bmb", 1600, 16.0, 360, 125, "aircraft", "air_stealth_coa",
            weapon="Wep_CoalitionBomb", armor="ArmorAircraft", locomotor="LocoJet", radius=18, height=10, prereqs=["CoalitionTacticalOps"],
            command_set="CS_UnitBasic", voice_arch="air", can_stealth=True, desc="Stealth delta-wing bomber capable of bypassing radar."),
    UnitDef("CoalitionGunship", "America", "Valkyrie Gunship", "ua_coa_heli", "Cam_COA_Heli", 1200, 12.0, 320, 95, "heli", "air_heli_coa",
            weapon="Wep_CoalitionHeliMissile", armor="ArmorAircraft", locomotor="LocoHeli", radius=16, height=12,
            command_set="CS_UnitBasic", voice_arch="air", desc="Attack helicopter armed with rockets and autocannon."),

    # --- Iron Syndicate ---
    UnitDef("SyndicateDozer", "China", "Heavy Dozer", "uv_syn_dozer", "Cam_SYN_Dozer", 1000, 6.0, 380, 38, "dozer", "dozer_syn",
            armor="ArmorDozer", locomotor="LocoDozer", radius=15, height=12, command_set="CS_SyndicateDozer", voice_arch="bld", crush_level=1,
            desc="Armored construction vehicle for Syndicate installations."),
    UnitDef("SyndicateSupplyTruck", "China", "Armored Supply Truck", "uv_syn_truck", "Cam_SYN_Truck", 600, 6.0, 340, 56, "harvester", "veh_truck_syn",
            armor="ArmorVehicleLight", locomotor="LocoWheeled", radius=14, height=12, command_set="CS_UnitBasic", voice_arch="veh", supply_capacity=300,
            desc="Durable flatbed truck hauling supplies to the Refinery."),
    UnitDef("SyndicateShockTrooper", "China", "Shock Trooper", "ui_syn_inf", "Cam_SYN_Inf", 180, 3.5, 110, 28, "infantry", "inf_syn_rifle",
            weapon="Wep_SyndicateRifle", armor="ArmorInfantry", locomotor="LocoInfantry", radius=6, height=10, command_set="CS_UnitCapture",
            voice_arch="inf", can_capture=True, desc="Trained infantry gaining combat bonuses in squads."),
    UnitDef("SyndicateRocketTrooper", "China", "Rocket Trooper", "ui_syn_at", "Cam_SYN_AT", 300, 5.0, 105, 25, "infantry", "inf_syn_at",
            weapon="Wep_SyndicateAT", armor="ArmorInfantry", locomotor="LocoInfantry", radius=6, height=10, command_set="CS_UnitBasic",
            voice_arch="inf", desc="Heavy anti-armor squad specialist."),
    UnitDef("SyndicateCyberOp", "China", "Cyber Operative", "ui_syn_hero", "Cam_SYN_Hero", 1500, 14.0, 240, 34, "hero", "inf_syn_hero",
            weapon="Wep_SyndicateEMP", armor="ArmorHero", locomotor="LocoInfantry", radius=7, height=11, prereqs=["SyndicatePropagandaTower"],
            command_set="CS_UnitBasic", voice_arch="hero", is_hero=True, can_stealth=True, can_capture=True, desc="Elite infiltration specialist capturing tech and disabling vehicles."),
    UnitDef("SyndicateAutocannonAPC", "China", "Viper AA APC", "uv_syn_gat", "Cam_SYN_Gat", 800, 8.0, 340, 52, "vehicle", "veh_gat_syn",
            weapon="Wep_SyndicateGatling", armor="ArmorVehicleMedium", locomotor="LocoTank", radius=14, height=12, has_turret=True,
            command_set="CS_UnitBasic", voice_arch="veh", crush_level=1, desc="Tracked rotary-cannon vehicle shredding infantry and air."),
    UnitDef("SyndicateMBT", "China", "Ironclad Tank", "uv_syn_mbt", "Cam_SYN_MBT", 800, 8.0, 460, 44, "vehicle", "veh_tank_syn",
            weapon="Wep_SyndicateCannon", armor="ArmorVehicleMedium", locomotor="LocoTank", radius=15, height=12, has_turret=True,
            command_set="CS_UnitBasic", voice_arch="veh", crush_level=2, desc="Dependable medium tank built for armored formations."),
    UnitDef("SyndicateFlameTank", "China", "Pyro Flame Tank", "uv_syn_flame", "Cam_SYN_Flame", 800, 9.0, 380, 46, "vehicle", "veh_flame_syn",
            weapon="Wep_SyndicateFlame", armor="ArmorVehicleMedium", locomotor="LocoTank", radius=14, height=12, has_turret=True,
            command_set="CS_UnitBasic", voice_arch="veh", crush_level=1, desc="Incendiary tank devastating infantry and clearing bunkers."),
    UnitDef("SyndicateMammoth", "China", "Colossus Twin Tank", "uv_syn_ovl", "Cam_SYN_Ovl", 2000, 18.0, 1100, 30, "vehicle", "veh_ovl_syn",
            weapon="Wep_SyndicateDualCannon", armor="ArmorVehicleHeavy", locomotor="LocoTank", radius=22, height=16, has_turret=True,
            prereqs=["SyndicatePropagandaTower"], command_set="CS_UnitBasic", voice_arch="veh", crush_level=3, desc="Massive twin-barreled super-heavy breakthrough tank."),
    UnitDef("SyndicateHowitzer", "China", "Thunder Howitzer", "uv_syn_arty", "Cam_SYN_Arty", 900, 11.0, 260, 34, "vehicle", "veh_arty_syn",
            weapon="Wep_SyndicateArtillery", armor="ArmorVehicleLight", locomotor="LocoTank", radius=16, height=14, has_turret=True,
            prereqs=["SyndicatePropagandaTower"], command_set="CS_UnitBasic", voice_arch="veh", desc="Long-range incendiary artillery cannon."),
    UnitDef("SyndicateECMVehicle", "China", "Pulse ECM Vehicle", "uv_syn_ecm", "Cam_SYN_ECM", 800, 9.0, 340, 48, "vehicle", "veh_ecm_syn",
            weapon="Wep_SyndicateEMP", armor="ArmorVehicleMedium", locomotor="LocoTank", radius=14, height=14, has_turret=True,
            prereqs=["SyndicatePropagandaTower"], command_set="CS_UnitBasic", voice_arch="veh", desc="Electronic warfare tank disrupting enemy vehicles and missiles."),
    UnitDef("SyndicateInterceptor", "China", "Kestrel Interceptor", "ua_syn_jet", "Cam_SYN_Jet", 1200, 12.0, 280, 150, "aircraft", "air_jet_syn",
            weapon="Wep_SyndicateAirMissile", armor="ArmorAircraft", locomotor="LocoJet", radius=15, height=10,
            command_set="CS_UnitBasic", voice_arch="air", desc="Fast swept-wing jet firing incendiary air-to-ground rockets."),
    UnitDef("SyndicateTroopCrawler", "China", "Troop Crawler", "uv_syn_crawl", "Cam_SYN_Crawl", 1400, 12.0, 460, 44, "vehicle", "veh_crawl_syn",
            weapon="Wep_SyndicateRifle", armor="ArmorVehicleMedium", locomotor="LocoTank", radius=18, height=14, has_turret=True,
            command_set="CS_UnitBasic", voice_arch="veh", transport_slots=8, desc="Heavy armored carrier with built-in infantry squad."),

    # --- Desert Insurgents ---
    UnitDef("InsurgentWorker", "GLA", "Labor Worker", "ui_ins_work", "Cam_INS_Work", 200, 4.0, 100, 32, "dozer", "inf_ins_work",
            armor="ArmorInfantry", locomotor="LocoInfantry", radius=6, height=10, command_set="CS_InsurgentWorker", voice_arch="bld", supply_capacity=150,
            desc="Constructs Insurgent structures and gathers resources."),
    UnitDef("InsurgentMilitia", "GLA", "Militia Fighter", "ui_ins_inf", "Cam_INS_Inf", 150, 3.0, 105, 32, "infantry", "inf_ins_rifle",
            weapon="Wep_InsurgentRifle", armor="ArmorInfantry", locomotor="LocoInfantry", radius=6, height=10, command_set="CS_UnitCapture",
            voice_arch="inf", can_capture=True, desc="Fast, inexpensive infantry fighter."),
    UnitDef("InsurgentRPG", "GLA", "RPG Trooper", "ui_ins_at", "Cam_INS_AT", 300, 4.5, 95, 28, "infantry", "inf_ins_at",
            weapon="Wep_InsurgentRPG", armor="ArmorInfantry", locomotor="LocoInfantry", radius=6, height=10, command_set="CS_UnitBasic",
            voice_arch="inf", desc="Anti-armor rocket soldier effective against tanks."),
    UnitDef("InsurgentSaboteur", "GLA", "Demolition Saboteur", "ui_ins_sab", "Cam_INS_Sab", 600, 8.0, 110, 38, "infantry", "inf_ins_sab",
            weapon="Wep_InsurgentTrap", armor="ArmorInfantry", locomotor="LocoInfantry", radius=6, height=10, prereqs=["InsurgentWarPalace"],
            command_set="CS_UnitBasic", voice_arch="inf", can_stealth=True, desc="Explosive specialist ideal for rapid ambush attacks."),
    UnitDef("InsurgentMarksman", "GLA", "Desert Marksman", "ui_ins_hero", "Cam_INS_Hero", 1500, 14.0, 240, 38, "hero", "inf_ins_hero",
            weapon="Wep_InsurgentSniper", armor="ArmorHero", locomotor="LocoInfantry", radius=7, height=11, prereqs=["InsurgentWarPalace"],
            command_set="CS_UnitBasic", voice_arch="hero", is_hero=True, can_stealth=True, desc="Stealth marksman capable of disabling vehicles at range."),
    UnitDef("InsurgentTechnical", "GLA", "Armed Technical", "uv_ins_tech", "Cam_INS_TechV", 500, 5.0, 220, 82, "vehicle", "veh_tech_ins",
            weapon="Wep_InsurgentMG", armor="ArmorVehicleLight", locomotor="LocoWheeled", radius=12, height=10, has_turret=True,
            command_set="CS_UnitBasic", voice_arch="veh", transport_slots=5, desc="Rapid armed pickup truck excelling at hit-and-run raids."),
    UnitDef("InsurgentQuadAA", "GLA", "Quad AA Truck", "uv_ins_quad", "Cam_INS_Quad", 700, 7.0, 260, 66, "vehicle", "veh_quad_ins",
            weapon="Wep_InsurgentQuad", armor="ArmorVehicleLight", locomotor="LocoWheeled", radius=13, height=12, has_turret=True,
            command_set="CS_UnitBasic", voice_arch="veh", desc="Four-barrel autocannon truck devastating air and infantry."),
    UnitDef("InsurgentLightTank", "GLA", "Sandstorm Tank", "uv_ins_ltank", "Cam_INS_LTank", 600, 7.0, 360, 56, "vehicle", "veh_ltank_ins",
            weapon="Wep_InsurgentCannon", armor="ArmorVehicleMedium", locomotor="LocoTank", radius=13, height=11, has_turret=True,
            command_set="CS_UnitBasic", voice_arch="veh", crush_level=1, desc="Agile light battle tank built for desert flanking."),
    UnitDef("InsurgentHeavyTank", "GLA", "Marauder Tank", "uv_ins_htank", "Cam_INS_HTank", 900, 10.0, 560, 44, "vehicle", "veh_htank_ins",
            weapon="Wep_InsurgentHeavyCannon", armor="ArmorVehicleHeavy", locomotor="LocoTank", radius=16, height=12, has_turret=True,
            prereqs=["InsurgentWarPalace"], command_set="CS_UnitBasic", voice_arch="veh", crush_level=2, desc="Salvaged heavy tank with reinforced frontal hull."),
    UnitDef("InsurgentRocketBuggy", "GLA", "Rocket Buggy", "uv_ins_buggy", "Cam_INS_Buggy", 900, 9.0, 200, 74, "vehicle", "veh_buggy_ins",
            weapon="Wep_InsurgentBuggyRocket", armor="ArmorVehicleLight", locomotor="LocoWheeled", radius=13, height=11, has_turret=True,
            prereqs=["InsurgentWarPalace"], command_set="CS_UnitBasic", voice_arch="veh", desc="Ultra-fast rocket artillery skirmisher."),
    UnitDef("InsurgentChemArty", "GLA", "Toxin Mortar Truck", "uv_ins_chem", "Cam_INS_Chem", 1000, 10.0, 240, 46, "vehicle", "veh_chem_ins",
            weapon="Wep_InsurgentChem", armor="ArmorVehicleLight", locomotor="LocoWheeled", radius=14, height=12, has_turret=True,
            prereqs=["InsurgentWarPalace"], command_set="CS_UnitBasic", voice_arch="veh", desc="Launches chemical area-denial shells."),
    UnitDef("InsurgentJammerVan", "GLA", "Radar Jammer Van", "uv_ins_jam", "Cam_INS_Jam", 900, 9.0, 240, 62, "vehicle", "veh_jam_ins",
            armor="ArmorVehicleLight", locomotor="LocoWheeled", radius=13, height=13, prereqs=["InsurgentWarPalace"],
            command_set="CS_UnitBasic", voice_arch="veh", can_stealth=True, desc="Mobile stealth field generator concealing nearby allies."),
    UnitDef("InsurgentRocketLauncher", "GLA", "Ballistic Launcher", "uv_ins_scud", "Cam_INS_Scud", 1200, 13.0, 260, 40, "vehicle", "veh_scud_ins",
            weapon="Wep_InsurgentScud", armor="ArmorVehicleLight", locomotor="LocoWheeled", radius=17, height=14, has_turret=True,
            prereqs=["InsurgentWarPalace"], command_set="CS_UnitBasic", voice_arch="veh", desc="Heavy mobile ballistic rocket platform."),
]


# ---------------------------------------------------------------------------
# Weapons
# ---------------------------------------------------------------------------

WEAPONS: List[WeaponDef] = [
    WeaponDef("VehicleCrashesIntoBuildingWeapon", 80, 16, 0, 100, damage_type="EXPLOSION", fire_sound="sfx_expl_small"),
    WeaponDef("VehicleCrashesIntoNonBuildingWeapon", 60, 12, 0, 100, damage_type="EXPLOSION", fire_sound="sfx_expl_small"),
    # Coalition
    WeaponDef("Wep_CoalitionRifle", 14, 0, 150, 320, clip_size=6, reload_ms=900, damage_type="SMALL_ARMS", fire_fx="FX_BulletFire", detonation_fx="FX_BulletHit", fire_sound="sfx_rifle"),
    WeaponDef("Wep_CoalitionMG", 18, 0, 185, 220, clip_size=10, reload_ms=1000, damage_type="SMALL_ARMS", fire_fx="FX_BulletFire", detonation_fx="FX_BulletHit", fire_sound="sfx_mg_burst"),
    WeaponDef("Wep_CoalitionAT", 55, 8, 195, 2000, damage_type="ARMOR_PIERCING", projectile_speed=300, projectile_obj="Proj_MissileSmall", fire_fx="FX_MissileFire", detonation_fx="FX_ExplosionSmall", anti_air=True, fire_sound="sfx_missile_launch"),
    WeaponDef("Wep_CoalitionSniper", 160, 0, 300, 2200, damage_type="SNIPER", fire_fx="FX_BulletFire", detonation_fx="FX_BulletHit", fire_sound="sfx_sniper"),
    WeaponDef("Wep_CoalitionCannon", 68, 8, 175, 1600, damage_type="ARMOR_PIERCING", projectile_speed=420, projectile_obj="Proj_TankShell", fire_fx="FX_CannonFire", detonation_fx="FX_ExplosionMed", fire_sound="sfx_cannon_heavy"),
    WeaponDef("Wep_CoalitionHeavyCannon", 92, 10, 190, 1750, damage_type="ARMOR_PIERCING", projectile_speed=440, projectile_obj="Proj_TankShell", fire_fx="FX_CannonFire", detonation_fx="FX_ExplosionMed", fire_sound="sfx_cannon_dual"),
    WeaponDef("Wep_CoalitionTomahawk", 180, 48, 420, 4200, min_range=90, damage_type="EXPLOSION", projectile_speed=260, projectile_obj="Proj_MissileHeavy", fire_fx="FX_MissileFire", detonation_fx="FX_ExplosionLarge", fire_sound="sfx_scud_launch"),
    WeaponDef("Wep_CoalitionSAM", 65, 10, 275, 1500, damage_type="ARMOR_PIERCING", projectile_speed=380, projectile_obj="Proj_MissileSmall", fire_fx="FX_MissileFire", detonation_fx="FX_ExplosionSmall", anti_air=True, fire_sound="sfx_missile_launch"),
    WeaponDef("Wep_CoalitionFB", 75, 22, 260, 2100, damage_type="EXPLOSION", projectile_speed=340, projectile_obj="Proj_TankShell", fire_fx="FX_CannonFire", detonation_fx="FX_ExplosionMed", fire_sound="sfx_artillery"),
    WeaponDef("Wep_CoalitionAirMissile", 85, 16, 260, 1800, clip_size=2, reload_ms=4000, damage_type="ARMOR_PIERCING", projectile_speed=420, projectile_obj="Proj_MissileSmall", fire_fx="FX_MissileFire", detonation_fx="FX_ExplosionMed", anti_air=True, fire_sound="sfx_missile_launch"),
    WeaponDef("Wep_CoalitionBomb", 220, 52, 220, 4500, clip_size=1, reload_ms=6000, damage_type="EXPLOSION", projectile_speed=280, projectile_obj="Proj_Bomb", fire_fx="FX_MissileFire", detonation_fx="FX_ExplosionLarge", fire_sound="sfx_expl_large"),
    WeaponDef("Wep_CoalitionHeliMissile", 52, 10, 210, 1200, clip_size=4, reload_ms=3000, damage_type="ARMOR_PIERCING", projectile_speed=360, projectile_obj="Proj_MissileSmall", fire_fx="FX_MissileFire", detonation_fx="FX_ExplosionSmall", anti_air=True, fire_sound="sfx_rocket_launch"),
    # Syndicate
    WeaponDef("Wep_SyndicateRifle", 12, 0, 145, 280, clip_size=6, reload_ms=850, damage_type="SMALL_ARMS", fire_fx="FX_BulletFire", detonation_fx="FX_BulletHit", fire_sound="sfx_rifle"),
    WeaponDef("Wep_SyndicateAT", 52, 8, 190, 1900, damage_type="ARMOR_PIERCING", projectile_speed=300, projectile_obj="Proj_MissileSmall", fire_fx="FX_MissileFire", detonation_fx="FX_ExplosionSmall", anti_air=True, fire_sound="sfx_missile_launch"),
    WeaponDef("Wep_SyndicateGatling", 20, 4, 210, 160, damage_type="GATTLING", fire_fx="FX_BulletFire", detonation_fx="FX_BulletHit", anti_air=True, fire_sound="sfx_gatling_shot"),
    WeaponDef("Wep_SyndicateCannon", 62, 8, 170, 1550, damage_type="ARMOR_PIERCING", projectile_speed=420, projectile_obj="Proj_TankShell", fire_fx="FX_CannonFire", detonation_fx="FX_ExplosionMed", fire_sound="sfx_cannon_heavy"),
    WeaponDef("Wep_SyndicateDualCannon", 145, 18, 200, 1950, damage_type="ARMOR_PIERCING", projectile_speed=450, projectile_obj="Proj_TankShell", fire_fx="FX_CannonFire", detonation_fx="FX_ExplosionLarge", fire_sound="sfx_cannon_dual"),
    WeaponDef("Wep_SyndicateFlame", 38, 28, 120, 450, damage_type="FLAME", fire_fx="FX_FlameFire", detonation_fx="FX_FlameHit", fire_sound="sfx_flame_burst"),
    WeaponDef("Wep_SyndicateArtillery", 160, 56, 380, 3800, min_range=85, damage_type="EXPLOSION", projectile_speed=240, projectile_obj="Proj_TankShell", fire_fx="FX_CannonFire", detonation_fx="FX_ExplosionLarge", fire_sound="sfx_artillery"),
    WeaponDef("Wep_SyndicateEMP", 25, 22, 180, 1800, damage_type="LASER", fire_fx="FX_LaserFire", detonation_fx="FX_EMPHit", fire_sound="sfx_emp_pulse"),
    WeaponDef("Wep_SyndicateAirMissile", 75, 18, 250, 1600, clip_size=2, reload_ms=4000, damage_type="EXPLOSION", projectile_speed=420, projectile_obj="Proj_MissileSmall", fire_fx="FX_MissileFire", detonation_fx="FX_ExplosionMed", anti_air=True, fire_sound="sfx_rocket_launch"),
    # Insurgents
    WeaponDef("Wep_InsurgentRifle", 11, 0, 140, 260, clip_size=6, reload_ms=800, damage_type="SMALL_ARMS", fire_fx="FX_BulletFire", detonation_fx="FX_BulletHit", fire_sound="sfx_rifle"),
    WeaponDef("Wep_InsurgentMG", 17, 0, 180, 200, clip_size=12, reload_ms=1000, damage_type="SMALL_ARMS", fire_fx="FX_BulletFire", detonation_fx="FX_BulletHit", fire_sound="sfx_mg_burst"),
    WeaponDef("Wep_InsurgentRPG", 50, 8, 185, 1950, damage_type="ARMOR_PIERCING", projectile_speed=290, projectile_obj="Proj_MissileSmall", fire_fx="FX_MissileFire", detonation_fx="FX_ExplosionSmall", anti_air=True, fire_sound="sfx_rocket_launch"),
    WeaponDef("Wep_InsurgentSniper", 145, 0, 290, 2300, damage_type="SNIPER", fire_fx="FX_BulletFire", detonation_fx="FX_BulletHit", fire_sound="sfx_sniper"),
    WeaponDef("Wep_InsurgentQuad", 22, 6, 215, 180, damage_type="SMALL_ARMS", fire_fx="FX_BulletFire", detonation_fx="FX_BulletHit", anti_air=True, fire_sound="sfx_gatling_shot"),
    WeaponDef("Wep_InsurgentCannon", 54, 6, 165, 1500, damage_type="ARMOR_PIERCING", projectile_speed=400, projectile_obj="Proj_TankShell", fire_fx="FX_CannonFire", detonation_fx="FX_ExplosionSmall", fire_sound="sfx_cannon_light"),
    WeaponDef("Wep_InsurgentHeavyCannon", 88, 12, 185, 1750, damage_type="ARMOR_PIERCING", projectile_speed=430, projectile_obj="Proj_TankShell", fire_fx="FX_CannonFire", detonation_fx="FX_ExplosionMed", fire_sound="sfx_cannon_heavy"),
    WeaponDef("Wep_InsurgentBuggyRocket", 42, 18, 320, 2600, clip_size=4, reload_ms=3200, min_range=60, damage_type="EXPLOSION", projectile_speed=310, projectile_obj="Proj_MissileSmall", fire_fx="FX_MissileFire", detonation_fx="FX_ExplosionMed", fire_sound="sfx_rocket_launch"),
    WeaponDef("Wep_InsurgentChem", 70, 42, 290, 3200, damage_type="POISON", projectile_speed=240, projectile_obj="Proj_TankShell", fire_fx="FX_CannonFire", detonation_fx="FX_ChemHit", fire_sound="sfx_expl_chem"),
    WeaponDef("Wep_InsurgentScud", 195, 58, 400, 4400, min_range=95, damage_type="EXPLOSION", projectile_speed=250, projectile_obj="Proj_MissileHeavy", fire_fx="FX_MissileFire", detonation_fx="FX_ExplosionLarge", fire_sound="sfx_scud_launch"),
    WeaponDef("Wep_InsurgentStinger", 56, 10, 265, 1450, damage_type="ARMOR_PIERCING", projectile_speed=380, projectile_obj="Proj_MissileSmall", fire_fx="FX_MissileFire", detonation_fx="FX_ExplosionSmall", anti_air=True, fire_sound="sfx_missile_launch"),
    WeaponDef("Wep_InsurgentTrap", 240, 56, 30, 5000, damage_type="EXPLOSION", fire_fx="FX_ExplosionLarge", detonation_fx="FX_ExplosionLarge", fire_sound="sfx_expl_large"),
]


# ---------------------------------------------------------------------------
# Upgrades, Sciences & Special Powers
# ---------------------------------------------------------------------------

UPGRADES: List[UpgradeDef] = [
    # Mandatory engine-referenced names
    UpgradeDef("Upgrade_InfantryCaptureBuilding", "America", "Capture Protocols", "Allows infantry to capture enemy and neutral structures.", "Cam_SH_Flag", 1000, 10.0),
    UpgradeDef("Upgrade_AmericaSupplyLines", "America", "Automated Supply Lines", "Boosts Coalition supply drop income by 10%.", "Cam_SH_Crate", 1000, 20.0),
    UpgradeDef("Upgrade_AmericaChemicalSuits", "America", "HAZMAT Armor", "Protects Coalition infantry from chemical and radiation damage.", "Cam_SH_Shield", 1000, 20.0),
    UpgradeDef("Upgrade_CoalitionComposite", "America", "Composite Plating", "Upgrades armor thickness on Coalition vehicles.", "Cam_SH_Shield", 1800, 30.0),
    UpgradeDef("Upgrade_ChinaEMPMines", "China", "EMP Defense Mines", "Deploys disabling mines around Syndicate bases.", "Cam_SH_EMP", 1500, 25.0),
    UpgradeDef("Upgrade_Nationalism", "China", "Squad Discipline", "Enhances Syndicate formation combat bonuses.", "Cam_SH_Star", 2000, 30.0),
    UpgradeDef("Upgrade_Fanaticism", "China", "Iron Resolve", "Further increases Syndicate combat morale.", "Cam_SH_Star", 2000, 30.0),
    UpgradeDef("Upgrade_SyndicateDUAmmo", "China", "Heavy Shells", "Increases penetration of Syndicate cannons.", "Cam_SH_Ammo", 1800, 30.0),
    UpgradeDef("Upgrade_GLAWorkerShoes", "GLA", "Field Boots", "Increases Worker movement speed and carry efficiency.", "Cam_SH_Crate", 1000, 15.0),
    UpgradeDef("Upgrade_InsurgentAPAmmo", "GLA", "Hardened Rounds", "Increases armor-piercing damage of Insurgent weapons.", "Cam_SH_Ammo", 2000, 25.0),
    UpgradeDef("Upgrade_InsurgentJunkRepair", "GLA", "Field Salvage", "Vehicles self-repair gradually out of combat.", "Cam_SH_Wrench", 2000, 30.0),
    # Radar unlocks (researched at each faction's Command HQ; grants the tactical minimap)
    UpgradeDef("Upgrade_CoalitionRadar", "America", "Radar Uplink", "Establishes the Coalition radar network, enabling the tactical minimap.", "Cam_SH_Radar", 1000, 15.0),
    UpgradeDef("Upgrade_SyndicateRadar", "China", "Signal Array", "Establishes the Syndicate radar grid, enabling the tactical minimap.", "Cam_SH_Radar", 1000, 15.0),
    UpgradeDef("Upgrade_InsurgentRadar", "GLA", "Field Radar", "Establishes the Insurgent radar net, enabling the tactical minimap.", "Cam_SH_Radar", 1000, 15.0),
]

SCIENCES: List[ScienceDef] = [
    ScienceDef("SCIENCE_AMERICA", "Allied Coalition", "Core faction science.", cost=0, is_grantable=False),
    ScienceDef("SCIENCE_CHINA", "Iron Syndicate", "Core faction science.", cost=0, is_grantable=False),
    ScienceDef("SCIENCE_GLA", "Desert Insurgents", "Core faction science.", cost=0, is_grantable=False),
    ScienceDef("SCIENCE_COA_AIRSTRIKE", "Precision Airstrike", "Calls in twin fighters to strike a target.", cost=1),
    ScienceDef("SCIENCE_COA_PARADROP", "Airborne Drop", "Deploys a squad of Assault Troopers anywhere.", cost=1),
    ScienceDef("SCIENCE_COA_RECON", "Orbital Recon", "Reveals a large sector of the battlefield.", cost=1),
    ScienceDef("SCIENCE_SYN_ARTILLERY", "Artillery Barrage", "Fires heavy shells onto enemy positions.", cost=1),
    ScienceDef("SCIENCE_SYN_MINES", "Cluster Mines", "Drops a dense defensive minefield.", cost=1),
    ScienceDef("SCIENCE_SYN_EMP", "EMP Strike", "Disables enemy vehicles and structures briefly.", cost=1),
    ScienceDef("SCIENCE_INS_AMBUSH", "Desert Ambush", "Spawns hidden Militia fighters behind enemy lines.", cost=1),
    ScienceDef("SCIENCE_INS_BOUNTY", "Cash Bounty", "Earns bonus credits from destroyed enemies.", cost=1),
    ScienceDef("SCIENCE_INS_REPAIR", "Emergency Repair", "Rapidly repairs friendly units in target zone.", cost=1),
]

SPECIAL_POWERS: List[SpecialPowerDef] = [
    # Superweapons
    SpecialPowerDef("SP_OrbitalBeam", "Orbital Beam", "Fires a sustained high-energy beam strike.", "Cam_COA_SW", "SPECIAL_PARTICLE_UPLINK_CANNON", 240000, None, 100, public_timer=True, sound="sfx_beam_hum"),
    SpecialPowerDef("SP_BallisticMissile", "Ballistic Strike", "Launches a strategic thermobaric missile.", "Cam_SYN_SW", "SPECIAL_NEUTRON_MISSILE", 300000, None, 150, public_timer=True, sound="sfx_expl_nuke"),
    SpecialPowerDef("SP_RocketBarrage", "Rocket Barrage", "Saturates target area with toxic rockets.", "Cam_INS_SW", "SPECIAL_SCUD_STORM", 270000, None, 150, public_timer=True, sound="sfx_scud_launch"),
    # General Powers
    SpecialPowerDef("SP_CoalitionAirstrike", "Precision Airstrike", "Calls in a tactical jet strike.", "Cam_SH_Air", "SPECIAL_A10_THUNDERBOLT_STRIKE", 180000, "SCIENCE_COA_AIRSTRIKE", 90, sound="sfx_jet_flyby"),
    SpecialPowerDef("SP_CoalitionParadrop", "Airborne Drop", "Paradrops infantry onto the target.", "Cam_SH_Para", "SPECIAL_PARADROP_AMERICA", 150000, "SCIENCE_COA_PARADROP", 70, sound="sfx_jet_flyby"),
    SpecialPowerDef("SP_CoalitionRecon", "Orbital Recon", "Reveals fog of war in target zone.", "Cam_SH_Radar", "SPECIAL_SPY_SATELLITE", 60000, "SCIENCE_COA_RECON", 200, sound="sfx_radar_alert"),
    SpecialPowerDef("SP_SyndicateArtillery", "Artillery Barrage", "Heavy off-map artillery strike.", "Cam_SH_Arty", "SPECIAL_ARTILLERY_BARRAGE", 180000, "SCIENCE_SYN_ARTILLERY", 110, sound="sfx_artillery"),
    SpecialPowerDef("SP_SyndicateMines", "Cluster Mines", "Airdrops defensive minefield.", "Cam_SH_Mine", "SPECIAL_CLUSTER_MINES", 150000, "SCIENCE_SYN_MINES", 90, sound="sfx_jet_flyby"),
    SpecialPowerDef("SP_SyndicateEMP", "EMP Pulse", "Disables vehicles and power briefly.", "Cam_SH_EMP", "SPECIAL_EMP_PULSE", 210000, "SCIENCE_SYN_EMP", 130, sound="sfx_emp_pulse"),
    SpecialPowerDef("SP_InsurgentAmbush", "Desert Ambush", "Emerges ambush troops at target point.", "Cam_SH_Ambush", "SPECIAL_AMBUSH", 150000, "SCIENCE_INS_AMBUSH", 80, sound="sfx_build_place"),
    SpecialPowerDef("SP_InsurgentRepair", "Emergency Repair", "Heals friendly vehicles in area.", "Cam_SH_Wrench", "SPECIAL_REPAIR_VEHICLES", 120000, "SCIENCE_INS_REPAIR", 120, sound="sfx_repair"),
]

# ---------------------------------------------------------------------------
# World / Neutral / Hardcoded Engine Objects
# ---------------------------------------------------------------------------

WORLD_OBJECTS = [
    {"name": "GarrisonGun", "model": "proj_shell", "role": "garrison_gun"},
    {"name": "GenericDebris", "model": "prop_debris", "role": "debris"},
    {"name": "GenericBridge", "model": "prop_bridge", "role": "bridge"},
    {"name": "RallyPointMarker", "model": "prop_rally", "role": "rally"},
    {"name": "LiberatedCommanderBeacon", "model": "prop_beacon", "role": "beacon"},
    {"name": "SupplyDock", "model": "prop_supplydock", "role": "supply_dock"},
    {"name": "TechOilDerrick", "model": "prop_oilderrick", "role": "tech_oil"},
    {"name": "TechHospital", "model": "prop_hospital", "role": "tech_hospital"},
    {"name": "TechArtilleryPlatform", "model": "prop_artplat", "role": "tech_artillery"},
    {"name": "CivilianBuilding01", "model": "prop_civ01", "role": "civilian_bld"},
    {"name": "CivilianBuilding02", "model": "prop_civ02", "role": "civilian_bld"},
    {"name": "CivilianBuilding03", "model": "prop_civ03", "role": "civilian_bld"},
    {"name": "TreePine01", "model": "prop_tree_pine", "role": "tree"},
    {"name": "TreePalm01", "model": "prop_tree_palm", "role": "tree"},
    {"name": "TreeOak01", "model": "prop_tree_oak", "role": "tree"},
    {"name": "RockBoulder01", "model": "prop_rock", "role": "rock"},
    {"name": "Proj_TankShell", "model": "proj_shell", "role": "projectile"},
    {"name": "Proj_MissileSmall", "model": "proj_missile", "role": "projectile"},
    {"name": "Proj_MissileHeavy", "model": "proj_heavy_missile", "role": "projectile"},
    {"name": "Proj_Bomb", "model": "proj_bomb", "role": "projectile"},
]

# 46 exact CursorININames[] from Core/GameEngine/Source/GameClient/Input/Mouse.cpp:1272-1337
CURSOR_NAMES = [
    "None", "Normal", "Arrow", "Scroll", "Target", "Move", "AttackMove", "AttackObj",
    "ForceAttackObj", "ForceAttackGround", "Build", "InvalidBuild", "GenericInvalid",
    "Select", "EnterFriendly", "EnterAggressive", "SetRallyPoint", "GetRepaired",
    "GetHealed", "DoRepair", "ResumeConstruction", "CaptureBuilding", "SnipeVehicle",
    "LaserGuidedMissiles", "TankHunterTNTAttack", "StabAttack", "PlaceRemoteCharge",
    "PlaceTimedCharge", "Defector", "Dock", "FireFlame", "FireBomb", "PlaceBeacon",
    "DisguiseAsVehicle", "Waypoint", "OutRange", "StabAttackInvalid",
    "PlaceChargeInvalid", "Hack", "ParticleUplinkCannon", "Scroll0", "Scroll1",
    "Scroll2", "Scroll3", "Scroll4", "Scroll5", "Scroll6", "Scroll7",
]

# 49 exact TheEvaMessageNames[] from Core/GameEngine/Source/GameClient/Eva.cpp:45-105
EVA_EVENTS = [
    ("SUPERWEAPON_DETECTED_OWN_PARTICLECANNON", "eva_sw_own_ready"),
    ("SUPERWEAPON_DETECTED_ALLY_PARTICLECANNON", "eva_sw_ally_ready"),
    ("SUPERWEAPON_DETECTED_ENEMY_PARTICLECANNON", "eva_sw_enemy_detected"),
    ("SUPERWEAPON_LAUNCHED_OWN_PARTICLECANNON", "eva_sw_own_launched"),
    ("SUPERWEAPON_LAUNCHED_ALLY_PARTICLECANNON", "eva_sw_ally_launched"),
    ("SUPERWEAPON_LAUNCHED_ENEMY_PARTICLECANNON", "eva_sw_enemy_launched"),
    ("SUPERWEAPON_READY_OWN_PARTICLECANNON", "eva_sw_own_ready"),
    ("SUPERWEAPON_READY_ALLY_PARTICLECANNON", "eva_sw_ally_ready"),
    ("SUPERWEAPON_READY_ENEMY_PARTICLECANNON", "eva_sw_enemy_detected"),
    ("SUPERWEAPON_DETECTED_OWN_NUKE", "eva_sw_own_ready"),
    ("SUPERWEAPON_DETECTED_ALLY_NUKE", "eva_sw_ally_ready"),
    ("SUPERWEAPON_DETECTED_ENEMY_NUKE", "eva_sw_enemy_detected"),
    ("SUPERWEAPON_LAUNCHED_OWN_NUKE", "eva_sw_own_launched"),
    ("SUPERWEAPON_LAUNCHED_ALLY_NUKE", "eva_sw_ally_launched"),
    ("SUPERWEAPON_LAUNCHED_ENEMY_NUKE", "eva_sw_enemy_launched"),
    ("SUPERWEAPON_READY_OWN_NUKE", "eva_sw_own_ready"),
    ("SUPERWEAPON_READY_ALLY_NUKE", "eva_sw_ally_ready"),
    ("SUPERWEAPON_READY_ENEMY_NUKE", "eva_sw_enemy_detected"),
    ("SUPERWEAPON_DETECTED_OWN_SCUDSTORM", "eva_sw_own_ready"),
    ("SUPERWEAPON_DETECTED_ALLY_SCUDSTORM", "eva_sw_ally_ready"),
    ("SUPERWEAPON_DETECTED_ENEMY_SCUDSTORM", "eva_sw_enemy_detected"),
    ("SUPERWEAPON_LAUNCHED_OWN_SCUDSTORM", "eva_sw_own_launched"),
    ("SUPERWEAPON_LAUNCHED_ALLY_SCUDSTORM", "eva_sw_ally_launched"),
    ("SUPERWEAPON_LAUNCHED_ENEMY_SCUDSTORM", "eva_sw_enemy_launched"),
    ("SUPERWEAPON_READY_OWN_SCUDSTORM", "eva_sw_own_ready"),
    ("SUPERWEAPON_READY_ALLY_SCUDSTORM", "eva_sw_ally_ready"),
    ("SUPERWEAPON_READY_ENEMY_SCUDSTORM", "eva_sw_enemy_detected"),
    ("BUILDING_LOST", "eva_building_lost"),
    ("BASE_UNDER_ATTACK", "eva_base_under_attack"),
    ("ALLY_UNDER_ATTACK", "eva_ally_under_attack"),
    ("BEACON_DETECTED", "eva_beacon_detected"),
    ("ENEMY_BLACKLOTUS_DETECTED", "eva_hero_detected"),
    ("ENEMY_JARMENKELL_DETECTED", "eva_hero_detected"),
    ("ENEMY_COLONELBURTON_DETECTED", "eva_hero_detected"),
    ("OWN_BLACKLOTUS_DETECTED", "eva_own_hero_detected"),
    ("OWN_JARMENKELL_DETECTED", "eva_own_hero_detected"),
    ("OWN_COLONELBURTON_DETECTED", "eva_own_hero_detected"),
    ("UNIT_LOST", "eva_unit_lost"),
    ("GENERAL_LEVEL_UP", "eva_general_promoted"),
    ("VEHICLE_STOLEN", "eva_vehicle_stolen"),
    ("BUILDING_STOLEN", "eva_building_stolen"),
    ("CASH_STOLEN", "eva_cash_stolen"),
    ("UPGRADE_COMPLETE", "eva_upgrade_complete"),
    ("BUILDING_BEING_STOLEN", "eva_building_stolen"),
    ("BUILDING_SABOTAGED", "eva_sabotaged"),
    ("SUPERWEAPON_LAUNCHED_OWN_GPS_SCRAMBLER", "eva_sw_own_launched"),
    ("SUPERWEAPON_LAUNCHED_ALLY_GPS_SCRAMBLER", "eva_sw_ally_launched"),
    ("SUPERWEAPON_LAUNCHED_ENEMY_GPS_SCRAMBLER", "eva_sw_enemy_launched"),
    ("SUPERWEAPON_LAUNCHED_OWN_SNEAK_ATTACK", "eva_sw_own_launched"),
    ("SUPERWEAPON_LAUNCHED_ALLY_SNEAK_ATTACK", "eva_sw_ally_launched"),
    ("SUPERWEAPON_LAUNCHED_ENEMY_SNEAK_ATTACK", "eva_sw_enemy_launched"),
]

# Maps to generate
MAPS = [
    {"name": "Dustbowl_Valley", "display": "Dustbowl Valley", "players": 2, "w": 160, "h": 160, "biome": "desert", "weather": 0},
    {"name": "Emerald_Crossing", "display": "Emerald Crossing", "players": 2, "w": 160, "h": 160, "biome": "temperate", "weather": 0},
    {"name": "Frostline_Ridge", "display": "Frostline Ridge", "players": 4, "w": 200, "h": 200, "biome": "snow", "weather": 1},
    {"name": "Iron_Metropolis", "display": "Iron Metropolis", "players": 4, "w": 200, "h": 200, "biome": "urban", "weather": 0},
    {"name": "Six_Peaks_Basin", "display": "Six Peaks Basin", "players": 6, "w": 240, "h": 240, "biome": "desert", "weather": 0},
]
SHELL_MAP = {"name": "ShellMapLiberatedCommander", "display": "LiberatedCommander", "players": 2, "w": 120, "h": 120, "biome": "desert", "weather": 0}

# Helper lookups
BUILDINGS_BY_SIDE: Dict[str, List[BuildingDef]] = {
    s: [b for b in BUILDINGS if b.side == s] for s in PLAYABLE_FACTIONS
}
UNITS_BY_SIDE: Dict[str, List[UnitDef]] = {
    s: [u for u in UNITS if u.side == s] for s in PLAYABLE_FACTIONS
}
BUILDING_MAP: Dict[str, BuildingDef] = {b.name: b for b in BUILDINGS}
UNIT_MAP: Dict[str, UnitDef] = {u.name: u for u in UNITS}
WEAPON_MAP: Dict[str, WeaponDef] = {w.name: w for w in WEAPONS}
UPGRADE_MAP: Dict[str, UpgradeDef] = {u.name: u for u in UPGRADES}
SCIENCE_MAP: Dict[str, ScienceDef] = {s.name: s for s in SCIENCES}
POWER_MAP: Dict[str, SpecialPowerDef] = {p.name: p for p in SPECIAL_POWERS}

# Terrain class definitions shared by Terrain.ini and map_writer.py
TERRAIN_TYPES = [
    ("Grass_01", "terrain_grass.tga", "GRASS"),
    ("Dirt_01", "terrain_dirt.tga", "SAND"),
    ("DesertSand_01", "terrain_desert_sand.tga", "SAND"),
    ("DesertRock_01", "terrain_desert_rock.tga", "ROCK"),
    ("Snow_01", "terrain_snow.tga", "SNOW"),
    ("UrbanAsphalt_01", "terrain_urban_asphalt.tga", "ASPHALT"),
]
