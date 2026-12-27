"""Core engine, audio, UI, terrain, weather, LOD, campaign, EVA, and misc INI generators.

Every block keyword and field name in this module is checked against the C++
FieldParse tables in Core/GameEngine and GeneralsMD/Code/GameEngine.
"""

from pathlib import Path
from typing import Dict

from .. import roster
from ..audio import gen_music, gen_sfx, gen_voices


# ---------------------------------------------------------------------------
# Exact engine lookup tables verified against C++ source
# ---------------------------------------------------------------------------

# Core/GameEngine/Source/GameClient/Input/Mouse.cpp:1272-1328 (CursorININames[])
# Excludes #ifdef ALLOW_DEMORALIZE and #ifdef ALLOW_SURRENDER entries.
EXACT_CURSOR_NAMES = [
    "None", "Normal", "Arrow", "Scroll", "Target", "Move", "AttackMove", "AttackObj",
    "ForceAttackObj", "ForceAttackGround", "Build", "InvalidBuild", "GenericInvalid",
    "Select", "EnterFriendly", "EnterAggressive", "SetRallyPoint", "GetRepaired",
    "GetHealed", "DoRepair", "ResumeConstruction", "CaptureBuilding", "SnipeVehicle",
    "LaserGuidedMissiles", "TankHunterTNTAttack", "StabAttack", "PlaceRemoteCharge",
    "PlaceTimedCharge", "Defector", "Dock", "FireFlame", "FireBomb", "PlaceBeacon",
    "DisguiseAsVehicle", "Waypoint", "OutRange", "StabAttackInvalid",
    "PlaceChargeInvalid", "Hack", "ParticleUplinkCannon",
]

# Core/GameEngine/Source/GameClient/Eva.cpp:39-107 (TheEvaMessageNames[])
EXACT_EVA_MESSAGES = [
    ("LOWPOWER", "eva_low_power", 5, 15000, 5000),
    ("INSUFFICIENTFUNDS", "eva_insufficient_funds", 5, 10000, 3000),
    ("SUPERWEAPONDETECTED_OWN_PARTICLECANNON", "eva_sw_own_ready", 8, 5000, 10000),
    ("SUPERWEAPONDETECTED_OWN_NUKE", "eva_sw_own_ready", 8, 5000, 10000),
    ("SUPERWEAPONDETECTED_OWN_SCUDSTORM", "eva_sw_own_ready", 8, 5000, 10000),
    ("SUPERWEAPONDETECTED_ALLY_PARTICLECANNON", "eva_sw_ally_ready", 7, 5000, 10000),
    ("SUPERWEAPONDETECTED_ALLY_NUKE", "eva_sw_ally_ready", 7, 5000, 10000),
    ("SUPERWEAPONDETECTED_ALLY_SCUDSTORM", "eva_sw_ally_ready", 7, 5000, 10000),
    ("SUPERWEAPONDETECTED_ENEMY_PARTICLECANNON", "eva_sw_enemy_detected", 9, 5000, 10000),
    ("SUPERWEAPONDETECTED_ENEMY_NUKE", "eva_sw_enemy_detected", 9, 5000, 10000),
    ("SUPERWEAPONDETECTED_ENEMY_SCUDSTORM", "eva_sw_enemy_detected", 9, 5000, 10000),
    ("SUPERWEAPONLAUNCHED_OWN_PARTICLECANNON", "eva_sw_own_launched", 9, 2000, 8000),
    ("SUPERWEAPONLAUNCHED_OWN_NUKE", "eva_sw_own_launched", 9, 2000, 8000),
    ("SUPERWEAPONLAUNCHED_OWN_SCUDSTORM", "eva_sw_own_launched", 9, 2000, 8000),
    ("SUPERWEAPONLAUNCHED_ALLY_PARTICLECANNON", "eva_sw_ally_launched", 8, 2000, 8000),
    ("SUPERWEAPONLAUNCHED_ALLY_NUKE", "eva_sw_ally_launched", 8, 2000, 8000),
    ("SUPERWEAPONLAUNCHED_ALLY_SCUDSTORM", "eva_sw_ally_launched", 8, 2000, 8000),
    ("SUPERWEAPONLAUNCHED_ENEMY_PARTICLECANNON", "eva_sw_enemy_launched", 10, 2000, 10000),
    ("SUPERWEAPONLAUNCHED_ENEMY_NUKE", "eva_sw_enemy_launched", 10, 2000, 10000),
    ("SUPERWEAPONLAUNCHED_ENEMY_SCUDSTORM", "eva_sw_enemy_launched", 10, 2000, 10000),
    ("SUPERWEAPONREADY_OWN_PARTICLECANNON", "eva_sw_own_ready", 8, 10000, 8000),
    ("SUPERWEAPONREADY_OWN_NUKE", "eva_sw_own_ready", 8, 10000, 8000),
    ("SUPERWEAPONREADY_OWN_SCUDSTORM", "eva_sw_own_ready", 8, 10000, 8000),
    ("SUPERWEAPONREADY_ALLY_PARTICLECANNON", "eva_sw_ally_ready", 7, 10000, 8000),
    ("SUPERWEAPONREADY_ALLY_NUKE", "eva_sw_ally_ready", 7, 10000, 8000),
    ("SUPERWEAPONREADY_ALLY_SCUDSTORM", "eva_sw_ally_ready", 7, 10000, 8000),
    ("SUPERWEAPONREADY_ENEMY_PARTICLECANNON", "eva_sw_enemy_detected", 8, 10000, 8000),
    ("SUPERWEAPONREADY_ENEMY_NUKE", "eva_sw_enemy_detected", 8, 10000, 8000),
    ("SUPERWEAPONREADY_ENEMY_SCUDSTORM", "eva_sw_enemy_detected", 8, 10000, 8000),
    ("BUILDINGLOST", "eva_building_lost", 7, 5000, 6000),
    ("BASEUNDERATTACK", "eva_base_under_attack", 8, 12000, 6000),
    ("ALLYUNDERATTACK", "eva_ally_under_attack", 6, 15000, 6000),
    ("BEACONDETECTED", "eva_beacon_detected", 6, 8000, 6000),
    ("ENEMYBLACKLOTUSDETECTED", "eva_hero_detected", 7, 15000, 6000),
    ("ENEMYJARMENKELLDETECTED", "eva_hero_detected", 7, 15000, 6000),
    ("ENEMYCOLONELBURTONDETECTED", "eva_hero_detected", 7, 15000, 6000),
    ("OWNBLACKLOTUSDETECTED", "eva_own_hero_detected", 4, 20000, 6000),
    ("OWNJARMENKELLDETECTED", "eva_own_hero_detected", 4, 20000, 6000),
    ("OWNCOLONELBURTONDETECTED", "eva_own_hero_detected", 4, 20000, 6000),
    ("UNITLOST", "eva_unit_lost", 4, 6000, 4000),
    ("GENERALLEVELUP", "eva_general_promoted", 7, 2000, 8000),
    ("VEHICLESTOLEN", "eva_vehicle_stolen", 7, 5000, 6000),
    ("BUILDINGSTOLEN", "eva_building_stolen", 8, 5000, 6000),
    ("CASHSTOLEN", "eva_cash_stolen", 7, 5000, 6000),
    ("UPGRADECOMPLETE", "eva_upgrade_complete", 6, 3000, 6000),
    ("BUILDINGBEINGSTOLEN", "eva_building_stolen", 8, 8000, 6000),
    ("BUILDINGSABOTAGED", "eva_sabotaged", 7, 6000, 6000),
    ("SUPERWEAPONLAUNCHED_OWN_GPS_SCRAMBLER", "eva_sw_own_launched", 7, 3000, 6000),
    ("SUPERWEAPONLAUNCHED_ALLY_GPS_SCRAMBLER", "eva_sw_ally_launched", 6, 3000, 6000),
    ("SUPERWEAPONLAUNCHED_ENEMY_GPS_SCRAMBLER", "eva_sw_enemy_launched", 7, 3000, 6000),
    ("SUPERWEAPONLAUNCHED_OWN_SNEAK_ATTACK", "eva_sw_own_launched", 7, 3000, 6000),
    ("SUPERWEAPONLAUNCHED_ALLY_SNEAK_ATTACK", "eva_sw_ally_launched", 6, 3000, 6000),
    ("SUPERWEAPONLAUNCHED_ENEMY_SNEAK_ATTACK", "eva_sw_enemy_launched", 7, 3000, 6000),
]

# GeneralsMD/Code/GameEngine/Source/GameClient/Drawable.cpp:89-111 (TheDrawableIconNames[])
EXACT_DRAWABLE_ICONS = [
    "DefaultHeal",
    "StructureHeal",
    "VehicleHeal",
    "Demoralized_OBSOLETE",
    "BombTimed",
    "BombRemote",
    "Disabled",
    "BattlePlanIcon_Bombard",
    "BattlePlanIcon_HoldTheLine",
    "BattlePlanIcon_SeekAndDestroy",
    "Emoticon",
    "Enthusiastic",
    "Subliminal",
    "CarBomb",
]

# Map roster.TERRAIN_TYPES class names to valid Core/GameEngine/Include/Common/TerrainTypes.h names
TERRAIN_CLASS_MAP = {
    "GRASS": "GRASS",
    "SAND": "SAND",
    "ROCK": "ROCK",
    "SNOW": "SNOW_FLAT",
    "ASPHALT": "ASPHALT",
}


def _header(title: str) -> str:
    return (
        f"; =============================================================================\n"
        f"; LiberatedCommander - {title}\n"
        f"; Generated by tools/asset_gen/ini/gen_ini_core.py\n"
        f"; =============================================================================\n\n"
    )


def _game_data_default() -> str:
    return _header("Default GameData") + (
        "GameData\n"
        "  ShellMapName = Maps\\ShellMapLiberatedCommander\\ShellMapLiberatedCommander.map\n"
        "  ShellMapOn = Yes\n"
        "  PlayIntro = Yes\n"
        "  UseFPSLimit = Yes\n"
        "  FramesPerSecondLimit = 60\n"
        "  Windowed = No\n"
        "  XResolution = 1280\n"
        "  YResolution = 720\n"
        "  MaxShellScreens = 8\n"
        "  UseCloudMap = Yes\n"
        "  UseLightMap = Yes\n"
        "  UseShadowVolumes = Yes\n"
        "  UseShadowDecals = Yes\n"
        "  UseTrees = Yes\n"
        "  ShowSoftWaterEdge = Yes\n"
        "  DrawEntireTerrain = No\n"
        "  TerrainLOD = AUTOMATIC\n"
        "  TimeOfDay = AFTERNOON\n"
        "  TerrainLightingMorningAmbient = R:110 G:105 B:115\n"
        "  TerrainLightingMorningDiffuse = R:220 G:195 B:165\n"
        "  TerrainLightingMorningLightPos = X:-0.75 Y:0.35 Z:-0.55\n"
        "  TerrainLightingAfternoonAmbient = R:135 G:135 B:130\n"
        "  TerrainLightingAfternoonDiffuse = R:235 G:225 B:200\n"
        "  TerrainLightingAfternoonLightPos = X:-0.50 Y:0.40 Z:-0.80\n"
        "  TerrainLightingEveningAmbient = R:105 G:95 B:115\n"
        "  TerrainLightingEveningDiffuse = R:230 G:165 B:115\n"
        "  TerrainLightingEveningLightPos = X:-0.72 Y:0.32 Z:-0.58\n"
        "  TerrainLightingNightAmbient = R:65 G:72 B:95\n"
        "  TerrainLightingNightDiffuse = R:120 G:130 B:165\n"
        "  TerrainLightingNightLightPos = X:-0.50 Y:0.40 Z:-0.80\n"
        "  TerrainObjectsLightingMorningAmbient = R:110 G:105 B:115\n"
        "  TerrainObjectsLightingMorningDiffuse = R:220 G:195 B:165\n"
        "  TerrainObjectsLightingMorningLightPos = X:-0.75 Y:0.35 Z:-0.55\n"
        "  TerrainObjectsLightingAfternoonAmbient = R:135 G:135 B:130\n"
        "  TerrainObjectsLightingAfternoonDiffuse = R:235 G:225 B:200\n"
        "  TerrainObjectsLightingAfternoonLightPos = X:-0.50 Y:0.40 Z:-0.80\n"
        "  TerrainObjectsLightingEveningAmbient = R:105 G:95 B:115\n"
        "  TerrainObjectsLightingEveningDiffuse = R:230 G:165 B:115\n"
        "  TerrainObjectsLightingEveningLightPos = X:-0.72 Y:0.32 Z:-0.58\n"
        "  TerrainObjectsLightingNightAmbient = R:65 G:72 B:95\n"
        "  TerrainObjectsLightingNightDiffuse = R:120 G:130 B:165\n"
        "  TerrainObjectsLightingNightLightPos = X:-0.50 Y:0.40 Z:-0.80\n"
        "  CameraPitch = 37.5\n"
        "  CameraYaw = 0.0\n"
        "  CameraHeight = 280.0\n"
        "  MaxCameraHeight = 380.0\n"
        "  MinCameraHeight = 120.0\n"
        "  EnforceMaxCameraHeight = Yes\n"
        "  CameraAdjustSpeed = 0.1\n"
        "  HorizontalScrollSpeedFactor = 1.0\n"
        "  VerticalScrollSpeedFactor = 1.0\n"
        "  ScrollAmountCutoff = 10.0\n"
        "  KeyboardScrollSpeedFactor = 0.5\n"
        "  KeyboardDefaultScrollSpeedFactor = 0.5\n"
        "  KeyboardCameraRotateSpeed = 0.1\n"
        "  PartitionCellSize = 40.0\n"
        "  MoveHintName = prop_beacon\n"
        "  DrawSkyBox = No\n"
        "  MaxRoadSegments = 8000\n"
        "  MaxRoadVertex = 5000\n"
        "  MaxRoadIndex = 10000\n"
        "  MaxRoadTypes = 16\n"
        "  MaxParticleCount = 2500\n"
        "  MaxFieldParticleCount = 30\n"
        "  MaxTerrainTracks = 64\n"
        "  BuildSpeed = 1.0\n"
        "  MinDistFromEdgeOfMapForBuild = 30.0\n"
        "  SupplyBuildBorder = 20.0\n"
        "  AllowedHeightVariationForBuilding = 20.0\n"
        "  MinLowEnergyProductionSpeed = 0.5\n"
        "  MaxLowEnergyProductionSpeed = 0.8\n"
        "  LowEnergyPenaltyModifier = 1.0\n"
        "  MultipleFactory = 0.85\n"
        "  RefundPercent = 50.0%\n"
        "  CommandCenterHealRange = 250.0\n"
        "  CommandCenterHealAmount = 5.0\n"
        "  MaxLineBuildObjects = 50\n"
        "  MaxTunnelCapacity = 10\n"
        "  StandardPublicBone = MUZZLEFX01\n"
        "  StandardPublicBone = MUZZLEFX02\n"
        "  StandardPublicBone = TURRET\n"
        "  StandardPublicBone = PITCH\n"
        "  StandardPublicBone = FX01\n"
        "  StandardPublicBone = FX02\n"
        "End\n"
    )


def _game_data() -> str:
    return _header("GameData") + (
        "GameData\n"
        "  ShellMapName = Maps\\ShellMapLiberatedCommander\\ShellMapLiberatedCommander.map\n"
        "  ShellMapOn = Yes\n"
        "  PlayIntro = Yes\n"
        "  AllowedHeightVariationForBuilding = 20.0\n"
        "  UseFPSLimit = Yes\n"
        "  FramesPerSecondLimit = 60\n"
        "  CameraPitch = 37.5\n"
        "  CameraHeight = 280.0\n"
        "  MaxCameraHeight = 380.0\n"
        "  MinCameraHeight = 120.0\n"
        "  PartitionCellSize = 40.0\n"
        "  MoveHintName = prop_beacon\n"
        "  DrawSkyBox = No\n"
        "  MaxRoadSegments = 8000\n"
        "  MaxRoadVertex = 5000\n"
        "  MaxRoadIndex = 10000\n"
        "  MaxRoadTypes = 16\n"
        "  MaxParticleCount = 2500\n"
        "  MaxFieldParticleCount = 30\n"
        "  MaxTerrainTracks = 64\n"
        "  DefaultStartingCash = 10000\n"
        "  StandardPublicBone = MUZZLEFX01\n"
        "  StandardPublicBone = MUZZLEFX02\n"
        "  StandardPublicBone = TURRET\n"
        "  StandardPublicBone = PITCH\n"
        "End\n"
    )


def _game_data_debug() -> str:
    return _header("GameDataDebug") + "; Debug overrides (none required for release gameplay).\n"


def _game_lod() -> str:
    return _header("GameLOD") + (
        "ReallyLowMHz = 400\n\n"
        "StaticGameLOD Low\n"
        "  MinimumFPS = 0\n"
        "  MinimumProcessorFps = 0\n"
        "  SampleCount2D = 6\n"
        "  SampleCount3D = 12\n"
        "  StreamCount = 2\n"
        "  MaxParticleCount = 400\n"
        "  UseShadowVolumes = No\n"
        "  UseShadowDecals = No\n"
        "  UseCloudMap = No\n"
        "  UseLightMap = No\n"
        "  ShowSoftWaterEdge = No\n"
        "  MaxTankTrackEdges = 30\n"
        "  MaxTankTrackOpaqueEdges = 15\n"
        "  MaxTankTrackFadeDelay = 15000\n"
        "  UseBuildupScaffolds = No\n"
        "  UseTreeSway = No\n"
        "  UseEmissiveNightMaterials = No\n"
        "  UseHeatEffects = No\n"
        "  TextureReductionFactor = 2\n"
        "End\n\n"
        "StaticGameLOD Medium\n"
        "  MinimumFPS = 0\n"
        "  MinimumProcessorFps = 0\n"
        "  SampleCount2D = 6\n"
        "  SampleCount3D = 24\n"
        "  StreamCount = 2\n"
        "  MaxParticleCount = 1200\n"
        "  UseShadowVolumes = No\n"
        "  UseShadowDecals = Yes\n"
        "  UseCloudMap = Yes\n"
        "  UseLightMap = Yes\n"
        "  ShowSoftWaterEdge = Yes\n"
        "  MaxTankTrackEdges = 60\n"
        "  MaxTankTrackOpaqueEdges = 20\n"
        "  MaxTankTrackFadeDelay = 30000\n"
        "  UseBuildupScaffolds = Yes\n"
        "  UseTreeSway = Yes\n"
        "  UseEmissiveNightMaterials = Yes\n"
        "  UseHeatEffects = No\n"
        "  TextureReductionFactor = 1\n"
        "End\n\n"
        "StaticGameLOD High\n"
        "  MinimumFPS = 0\n"
        "  MinimumProcessorFps = 0\n"
        "  SampleCount2D = 6\n"
        "  SampleCount3D = 24\n"
        "  StreamCount = 2\n"
        "  MaxParticleCount = 2500\n"
        "  UseShadowVolumes = Yes\n"
        "  UseShadowDecals = Yes\n"
        "  UseCloudMap = Yes\n"
        "  UseLightMap = Yes\n"
        "  ShowSoftWaterEdge = Yes\n"
        "  MaxTankTrackEdges = 100\n"
        "  MaxTankTrackOpaqueEdges = 25\n"
        "  MaxTankTrackFadeDelay = 60000\n"
        "  UseBuildupScaffolds = Yes\n"
        "  UseTreeSway = Yes\n"
        "  UseEmissiveNightMaterials = Yes\n"
        "  UseHeatEffects = Yes\n"
        "  TextureReductionFactor = 0\n"
        "End\n\n"
        "StaticGameLOD VeryHigh\n"
        "  MinimumFPS = 0\n"
        "  MinimumProcessorFps = 0\n"
        "  SampleCount2D = 8\n"
        "  SampleCount3D = 32\n"
        "  StreamCount = 4\n"
        "  MaxParticleCount = 4000\n"
        "  UseShadowVolumes = Yes\n"
        "  UseShadowDecals = Yes\n"
        "  UseCloudMap = Yes\n"
        "  UseLightMap = Yes\n"
        "  ShowSoftWaterEdge = Yes\n"
        "  MaxTankTrackEdges = 120\n"
        "  MaxTankTrackOpaqueEdges = 30\n"
        "  MaxTankTrackFadeDelay = 90000\n"
        "  UseBuildupScaffolds = Yes\n"
        "  UseTreeSway = Yes\n"
        "  UseEmissiveNightMaterials = Yes\n"
        "  UseHeatEffects = Yes\n"
        "  TextureReductionFactor = 0\n"
        "End\n\n"
        "DynamicGameLOD Low\n"
        "  MinimumFPS = 0\n"
        "  ParticleSkipMask = 3\n"
        "  DebrisSkipMask = 3\n"
        "  SlowDeathScale = 0.5\n"
        "  MinParticlePriority = CRITICAL\n"
        "  MinParticleSkipPriority = ALWAYS_RENDER\n"
        "End\n\n"
        "DynamicGameLOD Medium\n"
        "  MinimumFPS = 15\n"
        "  ParticleSkipMask = 1\n"
        "  DebrisSkipMask = 1\n"
        "  SlowDeathScale = 0.75\n"
        "  MinParticlePriority = WEAPON_EXPLOSION\n"
        "  MinParticleSkipPriority = CRITICAL\n"
        "End\n\n"
        "DynamicGameLOD High\n"
        "  MinimumFPS = 25\n"
        "  ParticleSkipMask = 0\n"
        "  DebrisSkipMask = 0\n"
        "  SlowDeathScale = 1.0\n"
        "  MinParticlePriority = WEAPON_EXPLOSION\n"
        "  MinParticleSkipPriority = AREA_EFFECT\n"
        "End\n\n"
        "DynamicGameLOD VeryHigh\n"
        "  MinimumFPS = 30\n"
        "  ParticleSkipMask = 0\n"
        "  DebrisSkipMask = 0\n"
        "  SlowDeathScale = 1.0\n"
        "  MinParticlePriority = NONE\n"
        "  MinParticleSkipPriority = NONE\n"
        "End\n"
    )


def _game_lod_presets() -> str:
    return _header("GameLODPresets") + (
        "LODPreset Low P3 500 GF2 128\n"
        "LODPreset Medium P3 1000 GF3 256\n"
        "LODPreset High P4 1800 GF4 512\n"
        "LODPreset VeryHigh P4 2400 R300 1024\n"
    )


def _water_default() -> str:
    return _header("Default Water") + "; WaterSet definitions are supplied in Data/INI/Water.ini.\n"


def _water() -> str:
    def _wset(name: str, v00: str, v10: str, v01: str, v11: str, diff: str, tdiff: str) -> str:
        return (
            f"WaterSet {name}\n"
            f"  SkyTexture = tex_sky.tga\n"
            f"  WaterTexture = WaterSurfaceBubbles.tga\n"
            f"  Vertex00Color = {v00}\n"
            f"  Vertex10Color = {v10}\n"
            f"  Vertex01Color = {v01}\n"
            f"  Vertex11Color = {v11}\n"
            f"  DiffuseColor = {diff}\n"
            f"  TransparentDiffuseColor = {tdiff}\n"
            f"  UScrollPerMS = 0.00003\n"
            f"  VScrollPerMS = 0.00002\n"
            f"  SkyTexelsPerUnit = 0.02\n"
            f"  WaterRepeatCount = 8\n"
            f"End\n\n"
        )

    out = _header("Water")
    out += _wset("MORNING", "R:180 G:205 B:230 A:255", "R:195 G:215 B:235 A:255",
                 "R:165 G:190 B:220 A:255", "R:175 G:200 B:225 A:255",
                 "R:80 G:130 B:175 A:220", "R:65 G:115 B:160 A:150")
    out += _wset("AFTERNOON", "R:205 G:225 B:245 A:255", "R:210 G:230 B:250 A:255",
                 "R:185 G:210 B:235 A:255", "R:195 G:215 B:240 A:255",
                 "R:70 G:135 B:190 A:225", "R:60 G:120 B:175 A:155")
    out += _wset("EVENING", "R:220 G:170 B:140 A:255", "R:210 G:160 B:135 A:255",
                 "R:170 G:135 B:145 A:255", "R:180 G:145 B:150 A:255",
                 "R:95 G:100 B:135 A:220", "R:80 G:90 B:125 A:155")
    out += _wset("NIGHT", "R:70 G:85 B:120 A:255", "R:65 G:80 B:115 A:255",
                 "R:50 G:65 B:95 A:255", "R:55 G:70 B:100 A:255",
                 "R:30 G:45 B:75 A:230", "R:25 G:40 B:70 A:160")
    out += (
        "WaterTransparency\n"
        "  TransparentWaterDepth = 18.0\n"
        "  TransparentWaterMinOpacity = 0.25\n"
        "  StandingWaterColor = R:55 G:110 B:155\n"
        "  StandingWaterTexture = WaterSurfaceBubbles.tga\n"
        "  AdditiveBlending = No\n"
        "  RadarWaterColor = R:40 G:95 B:165\n"
        "  SkyboxTextureN = tex_sky.tga\n"
        "  SkyboxTextureE = tex_sky.tga\n"
        "  SkyboxTextureS = tex_sky.tga\n"
        "  SkyboxTextureW = tex_sky.tga\n"
        "  SkyboxTextureT = tex_sky.tga\n"
        "End\n"
    )
    return out


def _weather_default() -> str:
    # Core/GameEngine/Source/GameClient/Snow.cpp:138 throws INI_INVALID_DATA
    # if a second Weather block is loaded with INI_LOAD_OVERWRITE.
    return _header("Default Weather") + "; Single Weather block is defined in Data/INI/Weather.ini.\n"


def _weather() -> str:
    return _header("Weather") + (
        "Weather\n"
        "  SnowTexture = fx_smoke.tga\n"
        "  SnowFrequencyScaleX = 0.0533\n"
        "  SnowFrequencyScaleY = 0.0275\n"
        "  SnowAmplitude = 5.0\n"
        "  SnowPointSize = 1.5\n"
        "  SnowMaxPointSize = 32.0\n"
        "  SnowMinPointSize = 1.0\n"
        "  SnowQuadSize = 1.2\n"
        "  SnowBoxDimensions = 400.0\n"
        "  SnowBoxDensity = 0.008\n"
        "  SnowVelocity = 40.0\n"
        "  SnowPointSprites = Yes\n"
        "  SnowEnabled = Yes\n"
        "End\n"
    )


def _science_default() -> str:
    return _header("Default Science") + "; Science definitions are supplied in Data/INI/Science.ini.\n"


def _science() -> str:
    out = _header("Science")
    for s in roster.SCIENCES:
        grant = "Yes" if s.is_grantable else "No"
        out += (
            f"Science {s.name}\n"
            f"  SciencePurchasePointCost = {s.cost}\n"
            f"  IsGrantable = {grant}\n"
            f"  DisplayName = SCIENCE:{s.name}\n"
            f"  Description = SCIENCE:{s.name}_DESC\n"
        )
        if s.prereq:
            out += f"  PrerequisiteSciences = {s.prereq}\n"
        out += "End\n\n"
    return out


def _multiplayer_default() -> str:
    return _header("Default Multiplayer") + (
        "MultiplayerSettings\n"
        "  StartCountdownTimer = 5\n"
        "  MaxBeaconsPerPlayer = 3\n"
        "  UseShroud = Yes\n"
        "  ShowRandomPlayerTemplate = Yes\n"
        "  ShowRandomStartPos = Yes\n"
        "  ShowRandomColor = Yes\n"
        "End\n"
    )


def _multiplayer() -> str:
    colors = [
        ("ColorGold", "Color:Gold", "R:235 G:195 B:52"),
        ("ColorRed", "Color:Red", "R:210 B:55 G:55"),
        ("ColorBlue", "Color:Blue", "R:56 G:128 B:225"),
        ("ColorGreen", "Color:Green", "R:68 G:185 B:76"),
        ("ColorOrange", "Color:Orange", "R:235 G:132 B:42"),
        ("ColorCyan", "Color:Cyan", "R:62 G:205 B:215"),
        ("ColorPurple", "Color:Purple", "R:165 G:82 B:215"),
        ("ColorPink", "Color:Pink", "R:225 G:105 B:180"),
    ]
    out = _header("Multiplayer") + (
        "MultiplayerSettings\n"
        "  StartCountdownTimer = 5\n"
        "  MaxBeaconsPerPlayer = 3\n"
        "  UseShroud = Yes\n"
        "  ShowRandomPlayerTemplate = Yes\n"
        "  ShowRandomStartPos = Yes\n"
        "  ShowRandomColor = Yes\n"
        "End\n\n"
    )
    for cname, tip, rgb in colors:
        # Normalize ColorRed ordering to R G B
        if cname == "ColorRed":
            rgb = "R:210 G:55 B:55"
        out += (
            f"MultiplayerColor {cname}\n"
            f"  TooltipName = {tip}\n"
            f"  RGBColor = {rgb}\n"
            f"  RGBNightColor = {rgb}\n"
            f"End\n\n"
        )
    # EXACTLY ONE Default = Yes
    for val, is_default in [(5000, False), (10000, True), (20000, False), (50000, False)]:
        out += (
            "MultiplayerStartingMoneyChoice\n"
            f"  Value = {val}\n"
            f"  Default = {'Yes' if is_default else 'No'}\n"
            "End\n\n"
        )
    return out


def _terrain_default() -> str:
    return _header("Default Terrain") + "; Terrain classes are defined in Data/INI/Terrain.ini.\n"


def _terrain() -> str:
    out = _header("Terrain")
    for tname, tex, tclass in roster.TERRAIN_TYPES:
        engine_class = TERRAIN_CLASS_MAP.get(tclass, "GRASS")
        out += (
            f"Terrain {tname}\n"
            f"  Texture = {tex}\n"
            f"  BlendEdges = Yes\n"
            f"  Class = {engine_class}\n"
            f"  RestrictConstruction = No\n"
            f"End\n\n"
        )
    return out


def _roads_default() -> str:
    # Distinct names from Roads.ini because INITerrainRoad.cpp throws on redefinition.
    return _header("Default Roads") + (
        "Road DefaultRoad\n"
        "  Texture = terrain_urban_asphalt.tga\n"
        "  RoadWidth = 40.0\n"
        "  RoadWidthInTexture = 1.0\n"
        "End\n\n"
        "Bridge DefaultBridge\n"
        "  BridgeScale = 1.0\n"
        "  BridgeModelName = prop_bridge\n"
        "  Texture = terrain_urban_asphalt.tga\n"
        "  RadarColor = R:120 G:120 B:120\n"
        "End\n"
    )


def _roads() -> str:
    return _header("Roads") + (
        "Road AsphaltRoad\n"
        "  Texture = terrain_urban_asphalt.tga\n"
        "  RoadWidth = 40.0\n"
        "  RoadWidthInTexture = 1.0\n"
        "End\n\n"
        "Road DirtRoad\n"
        "  Texture = terrain_dirt.tga\n"
        "  RoadWidth = 36.0\n"
        "  RoadWidthInTexture = 1.0\n"
        "End\n\n"
        "Bridge StoneBridge\n"
        "  BridgeScale = 1.0\n"
        "  BridgeModelName = prop_bridge\n"
        "  Texture = terrain_desert_rock.tga\n"
        "  RadarColor = R:135 G:125 B:105\n"
        "End\n"
    )


def _language() -> str:
    # NO LocalFontFile entries — missing font files trigger DEBUG_CRASH in GlobalLanguage.cpp.
    return _header("Language (English)") + (
        "Language\n"
        "  UnicodeFontName = DejaVu Sans\n"
        "  MilitaryCaptionSpeed = 1\n"
        "  UseHardWordWrap = No\n"
        "  ResolutionFontAdjustment = 0.7\n"
        "  ResolutionFontSizeMethod = CLASSIC\n"
        "  CopyrightFont = \"DejaVu Sans\" 10 No\n"
        "  MessageFont = \"DejaVu Sans\" 12 No\n"
        "  MilitaryCaptionTitleFont = \"DejaVu Sans\" 14 Yes\n"
        "  MilitaryCaptionDelayMS = 750\n"
        "  MilitaryCaptionFont = \"DejaVu Sans\" 12 No\n"
        "  SuperweaponCountdownNormalFont = \"DejaVu Sans\" 12 No\n"
        "  SuperweaponCountdownReadyFont = \"DejaVu Sans\" 12 Yes\n"
        "  NamedTimerCountdownNormalFont = \"DejaVu Sans\" 12 No\n"
        "  NamedTimerCountdownReadyFont = \"DejaVu Sans\" 12 Yes\n"
        "  DrawableCaptionFont = \"DejaVu Sans\" 10 No\n"
        "  DefaultWindowFont = \"DejaVu Sans\" 11 No\n"
        "  DefaultDisplayStringFont = \"DejaVu Sans\" 11 No\n"
        "  TooltipFontName = \"DejaVu Sans\" 10 No\n"
        "  NativeDebugDisplay = \"DejaVu Sans Mono\" 10 No\n"
        "  DrawGroupInfoFont = \"DejaVu Sans\" 10 Yes\n"
        "  CreditsTitleFont = \"DejaVu Sans\" 18 Yes\n"
        "  CreditsMinorTitleFont = \"DejaVu Sans\" 14 Yes\n"
        "  CreditsNormalFont = \"DejaVu Sans\" 12 No\n"
        "End\n"
    )


def _audio_settings() -> str:
    return _header("AudioSettings") + (
        "AudioSettings\n"
        "  AudioRoot = Data\\Audio\n"
        "  SoundsFolder = Sounds\n"
        "  MusicFolder = Tracks\n"
        "  StreamingFolder = Speech\n"
        "  SoundsExtension = wav\n"
        "  UseDigital = Yes\n"
        "  UseMidi = No\n"
        "  OutputRate = 44100\n"
        "  OutputBits = 16\n"
        "  OutputChannels = 2\n"
        "  SampleCount2D = 16\n"
        "  SampleCount3D = 32\n"
        "  StreamCount = 4\n"
        "  Preferred3DHW1 = OpenAL\n"
        "  Preferred3DSW = OpenAL\n"
        "  Default2DSpeakerType = 2\n"
        "  Default3DSpeakerType = 2\n"
        "  MinSampleVolume = 1\n"
        "  GlobalMinRange = 150\n"
        "  GlobalMaxRange = 800\n"
        "  TimeBetweenDrawableSounds = 500\n"
        "  TimeToFadeAudio = 500\n"
        "  AudioFootprintInBytes = 33554432\n"
        "  Relative2DVolume = 0\n"
        "  DefaultSoundVolume = 70\n"
        "  Default3DSoundVolume = 70\n"
        "  DefaultSpeechVolume = 80\n"
        "  DefaultMusicVolume = 55\n"
        "  DefaultMoneyTransactionVolume = 50\n"
        "  MicrophoneDesiredHeightAboveTerrain = 100.0\n"
        "  MicrophoneMaxPercentageBetweenGroundAndCamera = 50%\n"
        "  ZoomMinDistance = 120.0\n"
        "  ZoomMaxDistance = 400.0\n"
        "  ZoomSoundVolumePercentageAmount = 50%\n"
        "End\n"
    )


def _music_default() -> str:
    return _header("Default Music") + (
        "MusicTrack DefaultMusicTrack\n"
        "  Volume = 60\n"
        "End\n"
    )


def _music() -> str:
    out = _header("Music Tracks")
    for filename, _kind, _fn in gen_music.TRACKS:
        track_name = Path(filename).stem
        out += (
            f"MusicTrack {track_name}\n"
            f"  Filename = {filename}\n"
            f"  Volume = 60\n"
            f"End\n\n"
        )
    return out


def _sound_effects_default() -> str:
    return _header("Default SoundEffects") + (
        "AudioEvent DefaultSoundEffect\n"
        "  Volume = 80\n"
        "  MinVolume = 10\n"
        "  Limit = 4\n"
        "  Priority = NORMAL\n"
        "  Type = WORLD PLAYER EVERYONE\n"
        "  MinRange = 150\n"
        "  MaxRange = 800\n"
        "End\n"
    )


def _sound_effects() -> str:
    out = _header("SoundEffects & Unit Voices")
    for sfx_name in gen_sfx.SFX_GENERATORS.keys():
        is_ui = sfx_name.startswith(("sfx_ui_", "sfx_money_", "sfx_nocando", "sfx_beacon_", "sfx_rally_", "sfx_promote", "sfx_radar_"))
        stype = "UI PLAYER" if is_ui else "WORLD SHROUDED EVERYONE"
        limit = 2 if is_ui else 4
        prio = "HIGH" if "expl_nuke" in sfx_name or "superweapon" in sfx_name else "NORMAL"
        out += (
            f"AudioEvent {sfx_name}\n"
            f"  Sounds = {sfx_name}\n"
            f"  Volume = 85\n"
            f"  Limit = {limit}\n"
            f"  Priority = {prio}\n"
            f"  Type = {stype}\n"
            f"End\n\n"
        )
    for (fac, arch, act) in gen_voices.UNIT_LINES.keys():
        vo_name = f"vo_{fac}_{arch}_{act}"
        out += (
            f"AudioEvent {vo_name}\n"
            f"  Sounds = {vo_name}\n"
            f"  Volume = 90\n"
            f"  Limit = 1\n"
            f"  Priority = HIGH\n"
            f"  Type = VOICE PLAYER\n"
            f"End\n\n"
        )
    # Engine-hardcoded UI and turret audio events
    for ev_name, wav_name, vol, stype, limit in [
        ("GUIClick", "sfx_ui_click", 80, "UI PLAYER", 2),
        ("GUIClickDisabled", "sfx_nocando", 75, "UI PLAYER", 2),
        ("GUIBoarderFadeIn", "sfx_ui_hover", 60, "UI PLAYER", 2),
        ("GUIButtonsFadeIn", "sfx_ui_hover", 60, "UI PLAYER", 2),
        ("TurretMoveLoop", "sfx_ui_hover", 35, "WORLD PLAYER", 4),
    ]:
        out += (
            f"AudioEvent {ev_name}\n"
            f"  Sounds = {wav_name}\n"
            f"  Volume = {vol}\n"
            f"  Limit = {limit}\n"
            f"  Priority = NORMAL\n"
            f"  Type = {stype}\n"
            f"End\n\n"
        )
    return out


def _speech_default() -> str:
    return _header("Default Speech") + (
        "DialogEvent DefaultDialog\n"
        "  Volume = 90\n"
        "  Type = VOICE PLAYER\n"
        "End\n"
    )


def _speech() -> str:
    out = _header("Speech (EVA)")
    for eva_id, _text in gen_voices.EVA_LINES:
        out += (
            f"DialogEvent {eva_id}\n"
            f"  Filename = {eva_id}.wav\n"
            f"  Volume = 90\n"
            f"  Type = VOICE PLAYER\n"
            f"End\n\n"
        )
    return out


def _voice_default() -> str:
    return _header("Default Voice") + "; Unit voices are registered in Data/INI/SoundEffects.ini.\n"


def _voice() -> str:
    return _header("Voice") + "; Unit voice events map to vo_<fac>_<arch>_<act> in Data/INI/SoundEffects.ini.\n"


def _misc_audio() -> str:
    return _header("MiscAudio") + (
        "MiscAudio\n"
        "  RadarNotifyUnitUnderAttackSound = sfx_radar_alert\n"
        "  RadarNotifyHarvesterUnderAttackSound = sfx_radar_alert\n"
        "  RadarNotifyStructureUnderAttackSound = sfx_radar_alert\n"
        "  RadarNotifyUnderAttackSound = sfx_radar_alert\n"
        "  RadarNotifyInfiltrationSound = sfx_radar_alert\n"
        "  RadarNotifyOnlineSound = sfx_power_up\n"
        "  RadarNotifyOfflineSound = sfx_power_down\n"
        "  DefectorTimerTickSound = sfx_ui_click\n"
        "  DefectorTimerDingSound = sfx_promote\n"
        "  LockonTickSound = sfx_ui_hover\n"
        "  AllCheerSound = sfx_promote\n"
        "  BattleCrySound = sfx_promote\n"
        "  GUIClickSound = sfx_ui_click\n"
        "  NoCanDoSound = sfx_nocando\n"
        "  StealthDiscoveredSound = sfx_radar_alert\n"
        "  StealthNeutralizedSound = sfx_radar_alert\n"
        "  MoneyDepositSound = sfx_money_deposit\n"
        "  MoneyWithdrawSound = sfx_money_withdraw\n"
        "  BuildingDisabled = sfx_power_down\n"
        "  BuildingReenabled = sfx_power_up\n"
        "  VehicleDisabled = sfx_emp_pulse\n"
        "  VehicleReenabled = sfx_power_up\n"
        "  SplatterVehiclePilotsBrain = sfx_hit_bullet\n"
        "  TerroristInCarMoveVoice = vo_ins_inf_mov\n"
        "  TerroristInCarAttackVoice = vo_ins_inf_atk\n"
        "  TerroristInCarSelectVoice = vo_ins_inf_sel\n"
        "  CrateHeal = sfx_crate_pickup\n"
        "  CrateShroud = sfx_crate_pickup\n"
        "  CrateSalvage = sfx_crate_pickup\n"
        "  CrateFreeUnit = sfx_crate_pickup\n"
        "  CrateMoney = sfx_crate_pickup\n"
        "  UnitPromoted = sfx_promote\n"
        "  RepairSparks = sfx_repair\n"
        "  SabotageShutDownBuilding = sfx_emp_pulse\n"
        "  SabotageResetTimeBuilding = sfx_power_down\n"
        "  AircraftWheelScreech = sfx_jet_flyby\n"
        "End\n"
    )


def _rank() -> str:
    ranks = [
        (1, "GUI:Rank1", 0, 1),
        (2, "GUI:Rank2", 800, 1),
        (3, "GUI:Rank3", 2000, 2),
        (4, "GUI:Rank4", 3600, 2),
        (5, "GUI:Rank5", 5600, 3),
    ]
    out = _header("Rank (Strictly Sequential 1..5)")
    for level, label, pts, spp in ranks:
        out += (
            f"Rank {level}\n"
            f"  RankName = {label}\n"
            f"  SkillPointsNeeded = {pts}\n"
            f"  SciencePurchasePointsGranted = {spp}\n"
            f"End\n\n"
        )
    return out


def _draw_group_info() -> str:
    return _header("DrawGroupInfo") + (
        "DrawGroupInfo\n"
        "  UsePlayerColor = Yes\n"
        "  ColorForText = R:255 G:255 B:255 A:255\n"
        "  ColorForTextDropShadow = R:0 G:0 B:0 A:255\n"
        "  FontName = \"DejaVu Sans\"\n"
        "  FontSize = 10\n"
        "  FontIsBold = Yes\n"
        "  DropShadowOffsetX = 1\n"
        "  DropShadowOffsetY = 1\n"
        "  DrawPositionXPixel = 0\n"
        "  DrawPositionYPixel = -16\n"
        "End\n"
    )


def _animation2d() -> str:
    out = _header("Animation2D (All 14 DrawableIconNames)")
    for icon in EXACT_DRAWABLE_ICONS:
        out += (
            f"Animation {icon}\n"
            f"  NumberImages = 1\n"
            f"  Image = Icon_StatusDefault\n"
            f"  AnimationMode = LOOP\n"
            f"  AnimationDelay = 500\n"
            f"End\n\n"
        )
    return out


def _mouse() -> str:
    out = _header("Mouse & Cursors") + (
        "Mouse\n"
        "  TooltipFontName = \"DejaVu Sans\"\n"
        "  TooltipFontSize = 10\n"
        "  TooltipFontIsBold = No\n"
        "  TooltipAnimateBackground = No\n"
        "  TooltipFillTime = 50\n"
        "  TooltipDelayTime = 200\n"
        "  TooltipTextColor = R:240 G:244 B:250 A:255\n"
        "  TooltipHighlightColor = R:255 G:215 B:90 A:255\n"
        "  TooltipShadowColor = R:0 G:0 B:0 A:220\n"
        "  TooltipBackgroundColor = R:18 G:24 B:34 A:230\n"
        "  TooltipBorderColor = R:95 G:125 B:165 A:255\n"
        "  TooltipWidth = 30%\n"
        "  CursorMode = 0\n"
        "  UseTooltipAltTextColor = No\n"
        "  UseTooltipAltBackColor = No\n"
        "  AdjustTooltipAltColor = No\n"
        "  OrthoCamera = No\n"
        "  OrthoZoom = 1.0\n"
        "  DragTolerance = 8\n"
        "  DragTolerance3D = 12\n"
        "  DragToleranceMS = 100\n"
        "End\n\n"
    )
    for cname in EXACT_CURSOR_NAMES:
        out += (
            f"MouseCursor {cname}\n"
            f"  Texture = {cname}\n"
            f"  HotSpot = X:0 Y:0\n"
            f"  Frames = 1\n"
            f"  FPS = 15\n"
            f"  Directions = 1\n"
            f"  Loop = Yes\n"
            f"End\n\n"
        )
    return out


def _header_template() -> str:
    templates = [
        ("Title", 22, True),
        ("Heading", 16, True),
        ("SubHeading", 13, True),
        ("Body", 11, False),
        ("Button", 11, True),
        ("Small", 9, False),
        ("MainMenuButton", 14, True),
        ("ScoreScreenTitle", 20, True),
        ("DialogTitle", 15, True),
        ("Tooltip", 10, False),
    ]
    out = _header("HeaderTemplate (English)")
    for name, pt, bold in templates:
        out += (
            f"HeaderTemplate {name}\n"
            f"  Font = \"DejaVu Sans\"\n"
            f"  Point = {pt}\n"
            f"  Bold = {'Yes' if bold else 'No'}\n"
            f"End\n\n"
        )
    return out


def _window_transitions() -> str:
    groups = [
        "ChallengeButtonsIntro",
        "ChallengeMenuFade",
        "ControlBarArrow",
        "FadeWholeScreen",
        "GameSpyGameOptionsMenuFade",
        "GameSpyLoginProfileFade",
        "GenExpFade",
        "LanGameOptionsFade",
        "LanLobbyFade",
        "MainMenuDefaultMenu",
        "MainMenuDefaultMenuBack",
        "MainMenuDefaultMenuLogoFade",
        "MainMenuDifficultyMenuBack",
        "MainMenuDifficultyMenuChina",
        "MainMenuDifficultyMenuChinaBack",
        "MainMenuDifficultyMenuGLA",
        "MainMenuDifficultyMenuGLABack",
        "MainMenuDifficultyMenuTraining",
        "MainMenuDifficultyMenuTrainingBack",
        "MainMenuDifficultyMenuUS",
        "MainMenuDifficultyMenuUSBack",
        "MainMenuFactionChina",
        "MainMenuFactionGLA",
        "MainMenuFactionSkirmish",
        "MainMenuFactionTraining",
        "MainMenuFactionUS",
        "MainMenuFade",
        "MainMenuLoadReplayMenu",
        "MainMenuLoadReplayMenuBack",
        "MainMenuLoadReplayMenuBackTransition",
        "MainMenuMultiPlayerMenu",
        "MainMenuMultiPlayerMenuReverse",
        "MainMenuMultiPlayerMenuTransitionToNext",
        "MainMenuSinglePlayerChinaMenuFromDiff",
        "MainMenuSinglePlayerGLAMenuFromDiff",
        "MainMenuSinglePlayerMenu",
        "MainMenuSinglePlayerMenuBack",
        "MainMenuSinglePlayerMenuBackChina",
        "MainMenuSinglePlayerMenuBackGLA",
        "MainMenuSinglePlayerMenuBackSkirmish",
        "MainMenuSinglePlayerMenuBackTraining",
        "MainMenuSinglePlayerMenuBackUS",
        "MainMenuSinglePlayerTrainingMenuFromDiff",
        "MainMenuSinglePlayerUSAMenuFromDiff",
        "NetworkDirectConnectFade",
        "QuitFull",
        "QuitFullBack",
        "QuitNoSave",
        "QuitNoSaveBack",
        "ReplayMenuFade",
        "SaveLoadMenuFade",
        "ScoreScreenShow",
        "SkirmishGameOptionsMenuFade",
        "WOLCustomLobbyFade",
        "WOLQuickMatchMenuFade",
        "WOLWelcomeMenuFade",
    ]
    out = _header("WindowTransitions")
    group_windows = {
        "MainMenuDefaultMenu": ("MainMenu.wnd:MapBorder2", "FLASH", True),
        "MainMenuDefaultMenuBack": ("MainMenu.wnd:MapBorder2", "FLASH", True),
        "MainMenuDefaultMenuLogoFade": ("MainMenu.wnd:MapBorder2", "FLASH", True),
        "MainMenuSinglePlayerMenu": ("MainMenu.wnd:MapBorder", "FLASH", True),
        "MainMenuSinglePlayerMenuBack": ("MainMenu.wnd:MapBorder", "FLASH", True),
        "MainMenuSinglePlayerMenuBackSkirmish": ("MainMenu.wnd:MapBorder", "FLASH", True),
        "MainMenuSinglePlayerMenuBackUS": ("MainMenu.wnd:MapBorder", "FLASH", True),
        "MainMenuSinglePlayerMenuBackChina": ("MainMenu.wnd:MapBorder", "FLASH", True),
        "MainMenuSinglePlayerMenuBackGLA": ("MainMenu.wnd:MapBorder", "FLASH", True),
        "MainMenuSinglePlayerMenuBackTraining": ("MainMenu.wnd:MapBorder", "FLASH", True),
        "MainMenuSinglePlayerUSAMenuFromDiff": ("MainMenu.wnd:MapBorder", "FLASH", True),
        "MainMenuSinglePlayerChinaMenuFromDiff": ("MainMenu.wnd:MapBorder", "FLASH", True),
        "MainMenuSinglePlayerGLAMenuFromDiff": ("MainMenu.wnd:MapBorder", "FLASH", True),
        "MainMenuSinglePlayerTrainingMenuFromDiff": ("MainMenu.wnd:MapBorder", "FLASH", True),
        "MainMenuMultiPlayerMenu": ("MainMenu.wnd:MapBorder1", "FLASH", True),
        "MainMenuMultiPlayerMenuReverse": ("MainMenu.wnd:MapBorder1", "FLASH", True),
        "MainMenuMultiPlayerMenuTransitionToNext": ("MainMenu.wnd:MapBorder1", "FLASH", True),
        "MainMenuLoadReplayMenu": ("MainMenu.wnd:MapBorder3", "FLASH", True),
        "MainMenuLoadReplayMenuBack": ("MainMenu.wnd:MapBorder3", "FLASH", True),
        "MainMenuLoadReplayMenuBackTransition": ("MainMenu.wnd:MapBorder3", "FLASH", True),
        "MainMenuDifficultyMenuBack": ("MainMenu.wnd:MapBorder4", "FLASH", True),
        "MainMenuDifficultyMenuChina": ("MainMenu.wnd:MapBorder4", "FLASH", True),
        "MainMenuDifficultyMenuChinaBack": ("MainMenu.wnd:MapBorder4", "FLASH", True),
        "MainMenuDifficultyMenuGLA": ("MainMenu.wnd:MapBorder4", "FLASH", True),
        "MainMenuDifficultyMenuGLABack": ("MainMenu.wnd:MapBorder4", "FLASH", True),
        "MainMenuDifficultyMenuTraining": ("MainMenu.wnd:MapBorder4", "FLASH", True),
        "MainMenuDifficultyMenuTrainingBack": ("MainMenu.wnd:MapBorder4", "FLASH", True),
        "MainMenuDifficultyMenuUS": ("MainMenu.wnd:MapBorder4", "FLASH", True),
        "MainMenuDifficultyMenuUSBack": ("MainMenu.wnd:MapBorder4", "FLASH", True),
        "MainMenuFade": ("MainMenu.wnd:MainMenuRuler", "FLASH", True),
        # Secondary shell menus: their *Init() hides a gadget parent and relies
        # on these groups to reveal it (and on reverse() to hide it again).
        "ReplayMenuFade": ("ReplayMenu.wnd:GadgetParent", "FLASH", True),
        "SaveLoadMenuFade": ("SaveLoad.wnd:SaveLoadMenu", "FLASH", True),
        "SkirmishGameOptionsMenuFade": ("SkirmishGameOptionsMenu.wnd:SubParent", "FLASH", True),
        "ChallengeMenuFade": ("ChallengeMenu.wnd:GadgetParent", "FLASH", True),
        "LanLobbyFade": ("LanLobbyMenu.wnd:GadgetParent", "FLASH", True),
        # In-game quit menus: QuitMenu.cpp never calls layout->hide(FALSE), so the
        # forward group shows the parent and the *Back group (reversed) hides it.
        "QuitFull": ("QuitMenu.wnd:QuitMenuParent", "FLASH", True),
        "QuitFullBack": ("QuitMenu.wnd:QuitMenuParent", "FLASH", True),
        "QuitNoSave": ("QuitNoSave.wnd:QuitMenuParent", "FLASH", True),
        "QuitNoSaveBack": ("QuitNoSave.wnd:QuitMenuParent", "FLASH", True),
        "LanGameOptionsFade": ("LanGameOptionsMenu.wnd:LanGameOptionsMenuParent", "FLASH", True),
        "NetworkDirectConnectFade": ("NetworkDirectConnect.wnd:NetworkDirectConnectParent", "FLASH", True),
        "ScoreScreenShow": ("ScoreScreen.wnd:GadgetParent", "FLASH", True),
        "GenExpFade": ("GeneralsExpPoints.wnd:GenExpParent", "FLASH", True),
        "FadeWholeScreen": ("MainMenu.wnd:MainMenuParent", "SCREENFADE", True),
        "ControlBarArrow": ("ControlBar.wnd:BackgroundMarker", "CONTROLBARARROW", True),
    }
    for g in groups:
        if g in group_windows:
            win_name, style, fire_once = group_windows[g]
            out += (
                f"WindowTransition {g}\n"
                f"  FireOnce = {'Yes' if fire_once else 'No'}\n"
                f"  Window\n"
                f"    WinName = {win_name}\n"
                f"    Style = {style}\n"
                f"    FrameDelay = 0\n"
                f"  End\n"
                f"End\n\n"
            )
        else:
            out += (
                f"WindowTransition {g}\n"
                f"  FireOnce = Yes\n"
                f"End\n\n"
            )
    return out


def _shell_menu_scheme_default() -> str:
    return _header("Default ShellMenuScheme") + "; MainMenu scheme is defined in Data/INI/ShellMenuScheme.ini.\n"


def _shell_menu_scheme() -> str:
    return _header("ShellMenuScheme") + (
        "ShellMenuScheme MainMenu\n"
        "  ImagePart\n"
        "    Position = X:0 Y:0\n"
        "    Size = X:800 Y:600\n"
        "    ImageName = TitleScreen\n"
        "  End\n"
        "End\n"
    )


def _in_game_ui() -> str:
    return _header("InGameUI") + (
        "InGameUI\n"
        "  MaxSelectionSize = 200\n"
        "  MessageDelayMS = 5000\n"
        "  DrawableCaptionColor = R:255 G:255 B:255 A:255\n"
        "End\n"
    )


def _control_bar_scheme_default() -> str:
    return _header("Default ControlBarScheme") + "; ControlBarScheme definitions are supplied in Data/INI/ControlBarScheme.ini.\n"


def _control_bar_scheme() -> str:
    # NOTE: Exact typo "*ButtonHightlited" matches Core/GameEngine/Source/GameClient/GUI/ControlBar/ControlBarScheme.cpp:89-125!
    schemes = [
        ("Default", "", "R:80 G:130 B:190 A:255"),
        ("Observer", "Observer", "R:160 G:170 B:185 A:255"),
        ("America", "America", "R:56 G:128 B:220 A:255"),
        ("China", "China", "R:185 G:42 B:42 A:255"),
        ("GLA", "GLA", "R:205 G:148 B:42 A:255"),
    ]
    out = _header("ControlBarScheme (uses engine *ButtonHightlited field spelling)")
    for name, side, border in schemes:
        side_line = f"  Side = {side}\n" if side else ""
        out += (
            f"ControlBarScheme {name}\n"
            f"  ScreenCreationRes = X:800 Y:600\n"
            f"{side_line}"
            f"  BuildUpClockColor = R:0 G:0 B:0 A:160\n"
            f"  CommandBarBorderColor = {border}\n"
            f"  ButtonBorderBuildColor = R:100 G:185 B:255 A:255\n"
            f"  ButtonBorderActionColor = R:235 G:190 B:85 A:255\n"
            f"  ButtonBorderUpgradeColor = R:135 G:225 B:135 A:255\n"
            f"  ButtonBorderSystemColor = R:215 G:220 B:230 A:255\n"
            f"  QueueButtonImage = Cameo_hilited\n"
            f"  RightHUDImage = CB_Backdrop\n"
            f"  GenBarButtonIn = BarButtonGenStarOFF\n"
            f"  GenBarButtonOn = BarButtonGenStarON\n"
            f"  ToggleButtonUpIn = Cam_SH_Star\n"
            f"  ToggleButtonUpOn = BarButtonGenStarON\n"
            f"  ToggleButtonUpPushed = Cam_SH_Star\n"
            f"  ToggleButtonDownIn = Cam_SH_Star\n"
            f"  ToggleButtonDownOn = BarButtonGenStarON\n"
            f"  ToggleButtonDownPushed = Cam_SH_Star\n"
            f"  GenArrow = Cam_SH_Star\n"
            f"  CommandMarkerImage = Cameo_hilited\n"
            f"  ExpBarForegroundImage = GenExpBar1\n"
            f"  PowerPurchaseImage = BarButtonGenStarON\n"
            f"  OptionsButtonEnable = Cam_SH_Wrench\n"
            f"  OptionsButtonHightlited = Cam_SH_Wrench\n"
            f"  OptionsButtonPushed = Cam_SH_Wrench\n"
            f"  OptionsButtonDisabled = Cam_SH_Wrench\n"
            f"  IdleWorkerButtonEnable = Cam_SH_Flag\n"
            f"  IdleWorkerButtonHightlited = Cam_SH_Flag\n"
            f"  IdleWorkerButtonPushed = Cam_SH_Flag\n"
            f"  IdleWorkerButtonDisabled = Cam_SH_Flag\n"
            f"  BuddyButtonEnable = Cam_SH_Ammo\n"
            f"  BuddyButtonHightlited = Cam_SH_Ammo\n"
            f"  BuddyButtonPushed = Cam_SH_Ammo\n"
            f"  BuddyButtonDisabled = Cam_SH_Ammo\n"
            f"  BeaconButtonEnable = Cam_SH_Beacon\n"
            f"  BeaconButtonHightlited = Cam_SH_Beacon\n"
            f"  BeaconButtonPushed = Cam_SH_Beacon\n"
            f"  BeaconButtonDisabled = Cam_SH_Beacon\n"
            f"  GeneralButtonEnable = BarButtonGenStarON\n"
            f"  GeneralButtonHightlited = BarButtonGenStarON\n"
            f"  GeneralButtonPushed = BarButtonGenStarON\n"
            f"  GeneralButtonDisabled = BarButtonGenStarON\n"
            f"  UAttackButtonEnable = Cam_SH_Shield\n"
            f"  UAttackButtonHightlited = Cam_SH_Shield\n"
            f"  UAttackButtonPushed = Cam_SH_Shield\n"
            f"  MinMaxButtonEnable = Cam_SH_Star\n"
            f"  MinMaxButtonHightlited = Cam_SH_Star\n"
            f"  MinMaxButtonPushed = Cam_SH_Star\n"
            f"  MinMaxUL = X:230 Y:516\n"
            f"  MinMaxLR = X:286 Y:570\n"
            f"  GeneralUL = X:146 Y:552\n"
            f"  GeneralLR = X:198 Y:574\n"
            f"  UAttackUL = X:230 Y:572\n"
            f"  UAttackLR = X:246 Y:590\n"
            f"  OptionsUL = X:146 Y:474\n"
            f"  OptionsLR = X:198 Y:496\n"
            f"  WorkerUL = X:146 Y:500\n"
            f"  WorkerLR = X:198 Y:522\n"
            f"  ChatUL = X:146 Y:578\n"
            f"  ChatLR = X:198 Y:596\n"
            f"  BeaconUL = X:146 Y:526\n"
            f"  BeaconLR = X:198 Y:548\n"
            f"  PowerBarUL = X:204 Y:474\n"
            f"  PowerBarLR = X:220 Y:594\n"
            f"  MoneyUL = X:226 Y:474\n"
            f"  MoneyLR = X:344 Y:492\n"
            f"  ImagePart\n"
            f"    Position = X:0 Y:470\n"
            f"    Size = X:800 Y:130\n"
            f"    ImageName = CB_Backdrop\n"
            f"    Layer = 0\n"
            f"  End\n"
            f"End\n\n"
        )
    return out


def _challenge_mode() -> str:
    return _header("ChallengeMode") + (
        "ChallengeGenerals\n"
        "  GeneralPersona0\n"
        "    StartsEnabled = Yes\n"
        "    BioNameString = GUI:FactionAlliedCoalition\n"
        "    BioDOBString = GUI:BioDOB\n"
        "    BioBirthplaceString = GUI:BioBirthplace\n"
        "    BioStrategyString = GUI:BioStrategy_Coalition\n"
        "    BioRankString = GUI:BioRank_Coalition\n"
        "    BioBranchString = GUI:BioBranch_Coalition\n"
        "    BioPortraitSmall = Portrait_Coalition\n"
        "    BioPortraitLarge = Portrait_Coalition\n"
        "    PlayerTemplate = FactionAmerica\n"
        "    Campaign = USA\n"
        "    DefeatedImage = Emblem_Coalition\n"
        "    VictoriousImage = Emblem_Coalition\n"
        "    DefeatedString = GUI:ChallengeLossText\n"
        "    VictoriousString = GUI:ChallengeWinText\n"
        "  End\n"
        "  GeneralPersona1\n"
        "    StartsEnabled = Yes\n"
        "    BioNameString = GUI:FactionIronSyndicate\n"
        "    BioDOBString = GUI:BioDOB\n"
        "    BioBirthplaceString = GUI:BioBirthplace\n"
        "    BioStrategyString = GUI:BioStrategy_Syndicate\n"
        "    BioRankString = GUI:BioRank_Syndicate\n"
        "    BioBranchString = GUI:BioBranch_Syndicate\n"
        "    BioPortraitSmall = Portrait_Syndicate\n"
        "    BioPortraitLarge = Portrait_Syndicate\n"
        "    PlayerTemplate = FactionChina\n"
        "    Campaign = China\n"
        "    DefeatedImage = Emblem_Syndicate\n"
        "    VictoriousImage = Emblem_Syndicate\n"
        "    DefeatedString = GUI:ChallengeLossText\n"
        "    VictoriousString = GUI:ChallengeWinText\n"
        "  End\n"
        "  GeneralPersona2\n"
        "    StartsEnabled = Yes\n"
        "    BioNameString = GUI:FactionDesertInsurgents\n"
        "    BioDOBString = GUI:BioDOB\n"
        "    BioBirthplaceString = GUI:BioBirthplace\n"
        "    BioStrategyString = GUI:BioStrategy_Insurgents\n"
        "    BioRankString = GUI:BioRank_Insurgents\n"
        "    BioBranchString = GUI:BioBranch_Insurgents\n"
        "    BioPortraitSmall = Portrait_Insurgents\n"
        "    BioPortraitLarge = Portrait_Insurgents\n"
        "    PlayerTemplate = FactionGLA\n"
        "    Campaign = GLA\n"
        "    DefeatedImage = Emblem_Insurgents\n"
        "    VictoriousImage = Emblem_Insurgents\n"
        "    DefeatedString = GUI:ChallengeLossText\n"
        "    VictoriousString = GUI:ChallengeWinText\n"
        "  End\n"
        "End\n"
    )


def _video_default() -> str:
    return _header("Default Video") + "; Video entries are defined in Data/INI/Video.ini.\n"


def _video() -> str:
    return _header("Video") + (
        "Video IntroMovie\n"
        "  Filename = intro\n"
        "End\n\n"
        "Video LiberatedCommanderLogo\n"
        "  Filename = logo\n"
        "End\n"
    )


def _campaign() -> str:
    return _header("Campaign") + (
        "Campaign USA\n"
        "  CampaignNameLabel = GUI:FactionAlliedCoalition\n"
        "  FirstMission = Mission1\n"
        "  PlayerFaction = FactionAmerica\n"
        "  IsChallengeCampaign = No\n"
        "  Mission Mission1\n"
        "    Map = Maps\\Campaign_USA\\Campaign_USA.map\n"
        "    GeneralName = GUI:FactionAlliedCoalition\n"
        "    LocationNameLabel = MAP:Campaign_USA\n"
        "    ObjectiveLine0 = GUI:Campaign_USA_Objective1\n"
        "    UnitNames0 = OBJECT:CoalitionDozer\n"
        "    UnitNames1 = OBJECT:CoalitionAssaultTrooper\n"
        "    UnitNames2 = OBJECT:CoalitionSupplyVTOL\n"
        "  End\n"
        "End\n\n"
        "Campaign China\n"
        "  CampaignNameLabel = GUI:FactionIronSyndicate\n"
        "  FirstMission = Mission1\n"
        "  PlayerFaction = FactionChina\n"
        "  IsChallengeCampaign = No\n"
        "  Mission Mission1\n"
        "    Map = Maps\\Campaign_China\\Campaign_China.map\n"
        "    GeneralName = GUI:FactionIronSyndicate\n"
        "    LocationNameLabel = MAP:Campaign_China\n"
        "    ObjectiveLine0 = GUI:Campaign_China_Objective1\n"
        "    UnitNames0 = OBJECT:SyndicateDozer\n"
        "    UnitNames1 = OBJECT:SyndicateShockTrooper\n"
        "    UnitNames2 = OBJECT:SyndicateSupplyTruck\n"
        "  End\n"
        "End\n\n"
        "Campaign GLA\n"
        "  CampaignNameLabel = GUI:FactionDesertInsurgents\n"
        "  FirstMission = Mission1\n"
        "  PlayerFaction = FactionGLA\n"
        "  IsChallengeCampaign = No\n"
        "  Mission Mission1\n"
        "    Map = Maps\\Campaign_GLA\\Campaign_GLA.map\n"
        "    GeneralName = GUI:FactionDesertInsurgents\n"
        "    LocationNameLabel = MAP:Campaign_GLA\n"
        "    ObjectiveLine0 = GUI:Campaign_GLA_Objective1\n"
        "    UnitNames0 = OBJECT:InsurgentWorker\n"
        "    UnitNames1 = OBJECT:InsurgentMilitia\n"
        "    UnitNames2 = OBJECT:InsurgentRPG\n"
        "  End\n"
        "End\n"
    )


def _eva() -> str:
    out = _header("EVA Events (Exact TheEvaMessageNames[] from Eva.cpp)")
    for ev_name, sound, prio, between_ms, expire_ms in EXACT_EVA_MESSAGES:
        out += (
            f"EvaEvent {ev_name}\n"
            f"  Priority = {prio}\n"
            f"  TimeBetweenChecksMS = {between_ms}\n"
            f"  ExpirationTimeMS = {expire_ms}\n"
        )
        for side in ("America", "China", "GLA"):
            out += (
                "  SideSounds\n"
                f"    Side = {side}\n"
                f"    Sounds = {sound}\n"
                "  End\n"
            )
        out += "End\n\n"
    return out


def _credits() -> str:
    return _header("Credits") + (
        "Credits\n"
        "  ScrollRate = 1\n"
        "  ScrollRateEveryFrames = 1\n"
        "  ScrollDown = No\n"
        "  TitleColor = R:235 G:195 B:75 A:255\n"
        "  MinorTitleColor = R:120 G:190 B:255 A:255\n"
        "  NormalColor = R:235 G:240 B:245 A:255\n"
        "  Style = TITLE\n"
        "  Text = \"LIBERATEDCOMMANDER\"\n"
        "  Blank\n"
        "  Style = MINORTITLE\n"
        "  Text = \"ORIGINAL OPEN-SOURCE RTS DATA SUITE\"\n"
        "  Style = NORMAL\n"
        "  Text = \"Allied Coalition, Iron Syndicate, and Desert Insurgents\"\n"
        "  Text = \"Procedural 3D models, textures, UI, audio, maps, and scripts.\"\n"
        "  Blank\n"
        "  Style = MINORTITLE\n"
        "  Text = \"LICENSE\"\n"
        "  Style = NORMAL\n"
        "  Text = \"Engine and original data distributed under GPLv3.\"\n"
        "  Blank\n"
        "  Style = NORMAL\n"
        "  Text = \"Thank you for playing LiberatedCommander.\"\n"
        "End\n"
    )


def _crate_default() -> str:
    return _header("Default Crate") + "; CrateData definitions are in Data/INI/Crate.ini.\n"


def _crate() -> str:
    return _header("Crate") + (
        "CrateData MoneyCrate\n"
        "  CreationChance = 0.5\n"
        "  CrateObject = SupplyDock 1.0\n"
        "  OwnedByMaker = No\n"
        "End\n\n"
        "CrateData SalvageCrate\n"
        "  CreationChance = 0.5\n"
        "  CrateObject = GenericDebris 1.0\n"
        "  OwnedByMaker = No\n"
        "End\n"
    )


def _command_map_lang() -> str:
    return _header("CommandMap (English)") + (
        "CommandMap SELECT_ALL\n"
        "  Key = KEY_Q\n"
        "  Transition = DOWN\n"
        "  Modifiers = NONE\n"
        "  UseableIn = GAME\n"
        "  Category = SELECTION\n"
        "  DisplayName = GUI:SelectAll\n"
        "  Description = GUI:SelectAllDescription\n"
        "End\n\n"
        "CommandMap SELECT_MATCHING_UNITS\n"
        "  Key = KEY_W\n"
        "  Transition = DOWN\n"
        "  Modifiers = NONE\n"
        "  UseableIn = GAME\n"
        "  Category = SELECTION\n"
        "  DisplayName = GUI:SelectMatching\n"
        "  Description = GUI:SelectMatchingDescription\n"
        "End\n\n"
        "CommandMap BEGIN_FORCEATTACK\n"
        "  Key = KEY_A\n"
        "  Transition = DOWN\n"
        "  Modifiers = NONE\n"
        "  UseableIn = GAME\n"
        "  Category = CONTROL\n"
        "  DisplayName = GUI:AttackMove\n"
        "  Description = GUI:AttackMoveDescription\n"
        "End\n\n"
        "CommandMap STOP\n"
        "  Key = KEY_S\n"
        "  Transition = DOWN\n"
        "  Modifiers = NONE\n"
        "  UseableIn = GAME\n"
        "  Category = CONTROL\n"
        "  DisplayName = GUI:Stop\n"
        "  Description = GUI:StopDescription\n"
        "End\n\n"
        "CommandMap SCATTER\n"
        "  Key = KEY_X\n"
        "  Transition = DOWN\n"
        "  Modifiers = NONE\n"
        "  UseableIn = GAME\n"
        "  Category = CONTROL\n"
        "  DisplayName = GUI:Guard\n"
        "  Description = GUI:GuardDescription\n"
        "End\n\n"
        "CommandMap OPTIONS\n"
        "  Key = KEY_ESC\n"
        "  Transition = DOWN\n"
        "  Modifiers = NONE\n"
        "  UseableIn = GAME\n"
        "  Category = INTERFACE\n"
        "  DisplayName = GUI:Options\n"
        "  Description = GUI:OptionsDescription\n"
        "End\n"
    )


def _command_map() -> str:
    return _header("CommandMap") + (
        "CommandMap BEGIN_CAMERA_ROTATE_LEFT\n"
        "  Key = KEY_LEFT\n"
        "  Transition = DOWN\n"
        "  Modifiers = NONE\n"
        "  UseableIn = GAME\n"
        "  Category = CONTROL\n"
        "  DisplayName = GUI:CameraRotateLeft\n"
        "  Description = GUI:CameraRotateLeftDescription\n"
        "End\n\n"
        "CommandMap END_CAMERA_ROTATE_LEFT\n"
        "  Key = KEY_LEFT\n"
        "  Transition = UP\n"
        "  Modifiers = NONE\n"
        "  UseableIn = GAME\n"
        "  Category = CONTROL\n"
        "End\n\n"
        "CommandMap BEGIN_CAMERA_ROTATE_RIGHT\n"
        "  Key = KEY_RIGHT\n"
        "  Transition = DOWN\n"
        "  Modifiers = NONE\n"
        "  UseableIn = GAME\n"
        "  Category = CONTROL\n"
        "  DisplayName = GUI:CameraRotateRight\n"
        "  Description = GUI:CameraRotateRightDescription\n"
        "End\n\n"
        "CommandMap END_CAMERA_ROTATE_RIGHT\n"
        "  Key = KEY_RIGHT\n"
        "  Transition = UP\n"
        "  Modifiers = NONE\n"
        "  UseableIn = GAME\n"
        "  Category = CONTROL\n"
        "End\n"
    )


def _command_map_debug() -> str:
    return _header("CommandMapDebug") + "; Debug keybindings (none enabled by default).\n"


def get_core_ini_files() -> Dict[str, str]:
    """Return mapping of relative path -> INI text for all core startup files."""
    return {
        "Data/INI/Default/GameData.ini": _game_data_default(),
        "Data/INI/GameData.ini": _game_data(),
        "Data/INI/GameDataDebug.ini": _game_data_debug(),
        "Data/INI/GameLOD.ini": _game_lod(),
        "Data/INI/GameLODPresets.ini": _game_lod_presets(),
        "Data/INI/Default/Water.ini": _water_default(),
        "Data/INI/Water.ini": _water(),
        "Data/INI/Default/Weather.ini": _weather_default(),
        "Data/INI/Weather.ini": _weather(),
        "Data/INI/Default/Science.ini": _science_default(),
        "Data/INI/Science.ini": _science(),
        "Data/INI/Default/Multiplayer.ini": _multiplayer_default(),
        "Data/INI/Multiplayer.ini": _multiplayer(),
        "Data/INI/Default/Terrain.ini": _terrain_default(),
        "Data/INI/Terrain.ini": _terrain(),
        "Data/INI/Default/Roads.ini": _roads_default(),
        "Data/INI/Roads.ini": _roads(),
        "Data/english/Language.ini": _language(),
        "Data/INI/AudioSettings.ini": _audio_settings(),
        "Data/INI/Default/Music.ini": _music_default(),
        "Data/INI/Music.ini": _music(),
        "Data/INI/Default/SoundEffects.ini": _sound_effects_default(),
        "Data/INI/SoundEffects.ini": _sound_effects(),
        "Data/INI/Default/Speech.ini": _speech_default(),
        "Data/INI/Speech.ini": _speech(),
        "Data/INI/Default/Voice.ini": _voice_default(),
        "Data/INI/Voice.ini": _voice(),
        "Data/INI/MiscAudio.ini": _misc_audio(),
        "Data/INI/Rank.ini": _rank(),
        "Data/INI/DrawGroupInfo.ini": _draw_group_info(),
        "Data/INI/Animation2D.ini": _animation2d(),
        "Data/INI/Mouse.ini": _mouse(),
        "Data/english/HeaderTemplate.ini": _header_template(),
        "Data/INI/WindowTransitions.ini": _window_transitions(),
        "Data/INI/Default/ShellMenuScheme.ini": _shell_menu_scheme_default(),
        "Data/INI/ShellMenuScheme.ini": _shell_menu_scheme(),
        "Data/INI/InGameUI.ini": _in_game_ui(),
        "Data/INI/Default/ControlBarScheme.ini": _control_bar_scheme_default(),
        "Data/INI/ControlBarScheme.ini": _control_bar_scheme(),
        "Data/INI/ChallengeMode.ini": _challenge_mode(),
        "Data/INI/Default/Video.ini": _video_default(),
        "Data/INI/Video.ini": _video(),
        "Data/INI/Campaign.ini": _campaign(),
        "Data/INI/Eva.ini": _eva(),
        "Data/INI/Credits.ini": _credits(),
        "Data/INI/Default/Crate.ini": _crate_default(),
        "Data/INI/Crate.ini": _crate(),
        "Data/english/CommandMap.ini": _command_map_lang(),
        "Data/INI/CommandMap.ini": _command_map(),
        "Data/INI/CommandMapDebug.ini": _command_map_debug(),
    }
