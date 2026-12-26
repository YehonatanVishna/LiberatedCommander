#!/usr/bin/env python3
"""Generate Generals.str and Data/English/Generals.csf for OpenCommand: Vanguard.

Populates 100% original, trademark-free strings covering every UI label,
ControlBar command, tooltip, map, faction, building, unit, upgrade, science,
special power, and credits block.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path
from typing import Dict, Optional, Sequence

REPO_ROOT = Path(__file__).resolve().parents[3]
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from tools.asset_gen import roster
from tools.asset_gen.formats.csf_writer import write_csf, write_str


def build_strings() -> Dict[str, str]:
    s: Dict[str, str] = {}

    # -----------------------------------------------------------------------
    # Core Branding & Version
    # -----------------------------------------------------------------------
    s["GUI:Title"] = roster.GAME_TITLE
    s["GUI:Subtitle"] = roster.GAME_SUBTITLE
    s["GUI:Version"] = f"v{roster.GAME_VERSION}"
    s["GUI:Legal"] = "OpenCommand: Vanguard — Open-Source Real-Time Strategy (GPLv3)."
    s["GUI:Empty"] = ""
    s["GUI:Command&ConquerGenerals"] = ""
    s["GUI:AddCash"] = "+$%d"
    s["GUI:SubtractCash"] = "-$%d"

    # Engine Version:* labels fetched by Core/GameEngine/Source/Common/version.cpp
    s["Version:Format2"] = "v%d.%d"
    s["Version:Format3"] = "v%d.%d.%d"
    s["Version:Format4"] = "v%d.%d.%d.%d%c%c"
    s["Version:BuildTime"] = "Built %ls %ls"
    s["Version:BuildMachine"] = "on %ls"
    s["Version:BuildUser"] = "by %ls"
    s["Version:ProductTitle"] = "OpenCommand: Vanguard"
    s["Version:ProductVersion"] = f"v{roster.GAME_VERSION}"
    s["Version:ProductAuthor"] = "OSS"

    # -----------------------------------------------------------------------
    # Common Buttons & Dialogs
    # -----------------------------------------------------------------------
    for k, v in {
        "OK": "OK",
        "Cancel": "Cancel",
        "Yes": "Yes",
        "No": "No",
        "Back": "Back",
        "Close": "Close",
        "Accept": "Accept",
        "Apply": "Apply",
        "Defaults": "Defaults",
        "Reset": "Reset",
        "Start": "Start",
        "Play": "Play",
        "Continue": "Continue",
        "Exit": "Exit",
        "Quit": "Quit",
        "Return": "Return to Game",
        "Restart": "Restart Mission",
        "Save": "Save",
        "Load": "Load",
        "Delete": "Delete",
        "Clear": "Clear",
        "Refresh": "Refresh",
        "Assign": "Assign",
        "ResetAll": "Reset All",
        "Host": "Host Game",
        "Join": "Join Game",
        "Disconnect": "Disconnect",
        "SelectMap": "Select Map",
        "SystemMaps": "Official Maps",
        "UserMaps": "Custom Maps",
        "SaveReplay": "Save Replay",
        "LoadReplay": "Watch Replay",
        "CopyReplay": "Copy Replay",
        "DeleteReplay": "Delete Replay",
        "Send": "Send",
        "Hide": "Hide",
        "Add": "Add",
        "Rehost": "Rehost",
        "Lobby": "Lobby",
        "Online": "Online",
        "DirectConnect": "Direct Connect",
        "Network": "LAN / Network",
        "Multiplayer": "Multiplayer",
        "SinglePlayer": "Single Player",
        "Skirmish": "Skirmish",
        "Campaign": "Campaign",
        "Challenge": "Command Challenge",
        "Training": "Training",
        "Options": "Options",
        "KeyboardOptions": "Hotkeys",
        "Credits": "Credits",
        "MOTD": "News",
        "Replay": "Replays",
        "SaveLoad": "Save / Load",
        "LoadGame": "Load Game",
        "NewGame": "New Game",
        "Easy": "Easy",
        "Medium": "Medium",
        "Hard": "Hard",
        "Normal": "Normal",
        "Brutal": "Brutal",
        "RecentSave": "Recent Save",
        "GetUpdate": "Check Updates",
        "WorldBuilder": "Map Editor",
        "Confirm": "Confirm",
        "Overwrite": "Overwrite",
        "Error": "Error",
        "Warning": "Warning",
        "Message": "Message",
    }.items():
        s[f"GUI:{k}"] = v

    # -----------------------------------------------------------------------
    # Factions (Trademark-free display names!)
    # -----------------------------------------------------------------------
    for side, fdata in roster.FACTIONS.items():
        s[fdata["display_key"]] = fdata["display_name"]
        if side == "America":
            desc = "High-tech combined-arms coalition excelling in air power, precision strikes, and versatile armor."
        elif side == "China":
            desc = "Industrial superpower relying on heavy twin-cannon armor, rotary autocannons, and electronic warfare."
        else:
            desc = "Mobile desert raiders specializing in ambush tactics, rocket artillery, stealth, and fast economy."
        s[fdata["desc_key"]] = desc

    s["GUI:Random"] = "Random"
    s["GUI:Observer"] = "Observer"
    s["GUI:AlliedCoalition"] = "Allied Coalition"
    s["GUI:IronSyndicate"] = "Iron Syndicate"
    s["GUI:DesertInsurgents"] = "Desert Insurgents"
    s["GUI:USA"] = "Allied Coalition"
    s["GUI:China"] = "Iron Syndicate"
    s["GUI:GLA"] = "Desert Insurgents"
    s["GUI:Civilian"] = "Neutral"

    # -----------------------------------------------------------------------
    # Main Menu / Skirmish / Options / LAN / Score / Victory / Diplomacy
    # -----------------------------------------------------------------------
    for k, v in {
        "SkirmishTitle": "Skirmish Setup",
        "LanLobbyTitle": "LAN Game Lobby",
        "LanSetupTitle": "LAN Match Setup",
        "MapSelectTitle": "Select Battlefield",
        "OptionsTitle": "Game Options",
        "KeyboardTitle": "Keyboard Controls",
        "CreditsTitle": "OpenCommand: Vanguard Credits",
        "ReplayTitle": "Replay Browser",
        "SaveLoadTitle": "Save & Load Game",
        "ScoreTitle": "Battle Report",
        "DiplomacyTitle": "Diplomacy & Chat",
        "ChallengeTitle": "Command Challenge",
        "DirectConnectTitle": "Direct IP Connect",
        "DifficultyTitle": "Select Difficulty",
        "QuitTitle": "Game Menu",
        "QuitConfirmTitle": "Quit Game?",
        "QuitConfirmMsg": "Are you sure you want to leave the current battle?",
        "PlayerName": "Commander Name",
        "Faction": "Faction",
        "Color": "Color",
        "Team": "Team",
        "StartPos": "Start",
        "MapPreview": "Battlefield Preview",
        "MapName": "Map",
        "StartingCash": "Starting Funds",
        "GameSpeed": "Game Speed",
        "LimitSuperweapons": "Limit Superweapons",
        "Wins": "Wins",
        "Losses": "Losses",
        "Streak": "Streak",
        "BestStreak": "Best Streak",
        "ResetStats": "Reset Stats",
        "ResetFPS": "Reset FPS",
        "GameInfo": "Match Info",
        "Players": "Commanders",
        "Games": "Active Games",
        "Chat": "Chat",
        "Allies": "Allies",
        "Enemies": "Enemies",
        "InGame": "In Game",
        "Buddies": "Contacts",
        "Solo": "Objectives",
        "Status": "Status",
        "File": "File",
        "Size": "Size",
        "Time": "Time",
        "Timeout": "Timeout",
        "LocalIP": "Local IP",
        "RemoteIP": "Remote IP",
        "Password": "Password",
        "GameName": "Game Name",
        "GameDesc": "Description",
        "Rank": "Rank",
        "Level": "Level",
        "Points": "Points",
        "PointsAvailable": "Command Points",
        "GeneralsExpTitle": "Command Promotions",
        "Victorious": "VICTORY",
        "Defeat": "DEFEAT",
        "LocalDefeat": "YOU HAVE BEEN DEFEATED",
        "ObserverQuit": "Leave Match",
        "CRCMismatch": "Synchronization Mismatch",
        "CRCMismatchMsg": "Game state mismatch detected between players.",
        "DisconnectTitle": "Connection Interrupted",
        "EstablishTitle": "Connecting to Commanders...",
        "VoteKick": "Kick",
        "AcceptPlayer": "Accept",
        "SaveComplete": "Game Saved Successfully",
        "EnterReplayName": "Enter replay name:",
        "EnterSaveDesc": "Enter save description:",
        "DeleteConfirm": "Delete selected entry?",
        "OverwriteConfirm": "Overwrite existing save?",
        "LoadConfirm": "Load selected game?",
        "WarSchool": "Tactical Analysis",
        "UnitsBuilt": "Units Built",
        "UnitsLost": "Units Lost",
        "UnitsKilled": "Units Destroyed",
        "BuildingsBuilt": "Structures Built",
        "BuildingsLost": "Structures Lost",
        "BuildingsKilled": "Structures Destroyed",
        "MoneyCollected": "Resources Collected",
        "Resolution": "Resolution",
        "Detail": "Graphics Quality",
        "AntiAliasing": "Anti-Aliasing",
        "Gamma": "Brightness",
        "ScrollSpeed": "Scroll Speed",
        "SFXVolume": "Effects Volume",
        "VoiceVolume": "Voice Volume",
        "MusicVolume": "Music Volume",
        "ParticleCap": "Particle Limit",
        "LowResSlider": "Texture Detail",
        "Shadows2D": "2D Shadows",
        "Shadows3D": "3D Shadows",
        "CloudShadows": "Cloud Shadows",
        "GroundLighting": "Dynamic Lighting",
        "SmoothWater": "Smooth Water",
        "ExtraAnims": "Extra Animations",
        "HeatEffects": "Heat Haze",
        "ShowProps": "Map Props",
        "BehindBuilding": "Building Occlusion",
        "AlternateMouse": "Classic Left-Click",
        "DoubleClickAttack": "Double-Click Attack-Move",
        "AudioHardware": "Hardware Audio",
        "AudioSurround": "Surround Sound",
        "LowTextureDetail": "Low Texture Detail",
        "NoDynamicLOD": "Disable Dynamic LOD",
        "UnlockFPS": "Unlock Frame Rate",
        "SendDelay": "Network Send Delay",
        "LanguageFilter": "Chat Filter",
        "UseCamera": "Track Camera",
        "SaveCamera": "Save Camera",
        "MoveAnchor": "Move Anchor",
        "DrawAnchor": "Draw Anchor",
        "HTTPProxy": "HTTP Proxy",
        "FirewallPort": "Firewall Port",
        "FirewallRefresh": "Refresh IP",
        "AdvancedDisplay": "Advanced Video",
        "Category": "Category",
        "Command": "Command",
        "CurrentHotkey": "Current Key",
        "NewHotkey": "Press Key...",
        "Loading": "DEPLOYING...",
        "Preparing": "Preparing Battlefield",
        "WaitingForPlayers": "Waiting for Commanders...",
        "TransferringMap": "Transferring Map...",
        "GameStats": "Commander Stats",
        "ReplayControls": "Replay Playback",
        "Speed": "Speed",
        "Pause": "Pause",
        "Resume": "Resume",
    }.items():
        s[f"GUI:{k}"] = v

    # -----------------------------------------------------------------------
    # ControlBar Strings
    # -----------------------------------------------------------------------
    for k, v in {
        "Stop": "Stop",
        "AttackMove": "Attack Move",
        "Guard": "Guard",
        "GuardFlying": "Guard Air",
        "GuardInner": "Guard Area",
        "ForceAttack": "Force Attack",
        "ForceMove": "Force Move",
        "Sell": "Sell Structure",
        "Cancel": "Cancel",
        "CancelConstruction": "Cancel Build",
        "CancelUpgrade": "Cancel Upgrade",
        "Repair": "Repair",
        "SetRallyPoint": "Set Rally Point",
        "Evacuate": "Evacuate",
        "CaptureBuilding": "Capture Structure",
        "PlaceBeacon": "Place Beacon",
        "ClearBeacon": "Clear Text",
        "DeleteBeacon": "Delete Beacon",
        "BeaconLabel": "Beacon Message:",
        "IdleWorker": "Idle Worker",
        "GeneralPowers": "Command Powers",
        "UnderConstruction": "Under Construction...",
        "Money": "Funds",
        "Power": "Power",
        "Experience": "Rank XP",
        "Options": "Menu",
        "Communicator": "Comms",
        "ObserverName": "Commander",
        "ObserverUnits": "Units",
        "ObserverBuildings": "Buildings",
        "ObserverKilled": "Killed",
        "ObserverLost": "Lost",
    }.items():
        s[f"CONTROLBAR:{k}"] = v

    # -----------------------------------------------------------------------
    # Maps
    # -----------------------------------------------------------------------
    for m in roster.MAPS:
        s[f"MAP:{m['name']}"] = m["display"]
    s[f"MAP:{roster.SHELL_MAP['name']}"] = roster.SHELL_MAP["display"]

    # -----------------------------------------------------------------------
    # Faction Buildings, Units, Upgrades, Sciences, Special Powers
    # -----------------------------------------------------------------------
    for b in roster.BUILDINGS:
        s[f"OBJECT:{b.name}"] = b.display_name
        s[f"CONTROLBAR:Construct{b.name}"] = b.display_name
        s[f"TOOLTIP:Build{b.name}"] = f"{b.display_name} (${b.cost}) — {b.desc}"
        s[f"DESC:{b.name}"] = b.desc

    for u in roster.UNITS:
        s[f"OBJECT:{u.name}"] = u.display_name
        s[f"CONTROLBAR:Construct{u.name}"] = u.display_name
        s[f"TOOLTIP:Build{u.name}"] = f"{u.display_name} (${u.cost}) — {u.desc}"
        s[f"DESC:{u.name}"] = u.desc

    for up in roster.UPGRADES:
        s[f"UPGRADE:{up.name}"] = up.display_name
        s[f"CONTROLBAR:{up.name}"] = up.display_name
        s[f"TOOLTIP:{up.name}"] = f"{up.display_name} (${up.cost}) — {up.desc}"

    for sc in roster.SCIENCES:
        s[f"SCIENCE:{sc.name}"] = sc.display_name
        s[f"TOOLTIP:{sc.name}"] = sc.desc

    for sp in roster.SPECIAL_POWERS:
        s[f"SPECIALPOWER:{sp.name}"] = sp.display_name
        s[f"CONTROLBAR:{sp.name}"] = sp.display_name
        s[f"TOOLTIP:{sp.name}"] = f"{sp.display_name} — {sp.desc}"

    # World Objects
    world_names = {
        "GarrisonGun": "Garrison Weapon",
        "GenericDebris": "Debris",
        "GenericBridge": "Bridge",
        "RallyPointMarker": "Rally Point",
        "VanguardBeacon": "Tactical Beacon",
        "SupplyDock": "Supply Dock",
        "TechOilDerrick": "Oil Derrick",
        "TechHospital": "Field Hospital",
        "TechArtilleryPlatform": "Artillery Platform",
        "CivilianBuilding01": "Civilian Structure",
        "CivilianBuilding02": "Apartment Block",
        "CivilianBuilding03": "Warehouse",
        "TreePine01": "Pine Tree",
        "TreePalm01": "Palm Tree",
        "TreeOak01": "Oak Tree",
        "RockBoulder01": "Boulder",
        "Proj_TankShell": "Tank Shell",
        "Proj_MissileSmall": "Missile",
        "Proj_MissileHeavy": "Heavy Missile",
        "Proj_Bomb": "Aerial Bomb",
    }
    for obj in roster.WORLD_OBJECTS:
        name = obj["name"]
        s[f"OBJECT:{name}"] = world_names.get(name, name)

    # -----------------------------------------------------------------------
    # Tooltips
    # -----------------------------------------------------------------------
    for k, v in {
        "SinglePlayer": "Play Skirmish, Campaign, or Command Challenge.",
        "Multiplayer": "Play over LAN or Direct IP connection.",
        "Skirmish": "Battle against AI commanders.",
        "Options": "Configure graphics, audio, and controls.",
        "Replay": "View saved match replays.",
        "Credits": "View OpenCommand: Vanguard credits.",
        "Exit": "Quit OpenCommand: Vanguard.",
        "Stop": "Halt current orders.",
        "AttackMove": "Move while engaging enemies along the route.",
        "Guard": "Protect the target unit or area.",
        "Sell": "Sell this structure for a partial refund.",
        "IdleWorker": "Select an idle construction unit.",
        "GeneralPowers": "Open Command Promotions and support powers.",
        "PlaceBeacon": "Alert allies by placing a map beacon.",
        "GameMenu": "Open the in-game menu (Esc).",
    }.items():
        s[f"TOOLTIP:{k}"] = v

    # -----------------------------------------------------------------------
    # Dynamic & Menu Dialog Strings (Skirmish, Options, LAN, Replay, Quit)
    # -----------------------------------------------------------------------
    for k, v in {
        "AntiAliasing0": "Off",
        "AntiAliasing1": "2x MSAA",
        "AntiAliasing2": "4x MSAA",
        "AntiAliasing3": "8x MSAA",
        "???": "?",
        "AreYouSureCopy": "Are you sure you want to copy this replay?",
        "AreYouSureDelete": "Are you sure you want to delete this replay?",
        "CantFindMap": "The selected map could not be found.",
        "Closed": "Closed",
        "Custom": "Custom",
        "DeleteFile": "Delete File",
        "EasyAI": "Easy AI",
        "MediumAI": "Medium AI",
        "HardAI": "Hard AI",
        "ErrorStartingGame": "Unable to start the match.",
        "ExitMission": "Exit Match",
        "High": "High",
        "Low": "Low",
        "LastReplay": "Last Replay",
        "NeedHumanPlayers": "At least one human player is required.",
        "NetworkError": "Network Error",
        "NoFileSelected": "No file selected.",
        "None": "None",
        "NotifiedStartIntent": "Player signaled ready to start.",
        "OlderReplayVersion": "This replay was recorded with an older version.",
        "OlderReplayVersionTitle": "Incompatible Replay",
        "Open": "Open",
        "Player": "Player",
        "PlayerNoMap": "A player does not have the selected map.",
        "PleaseSelectAFile": "Please select a file first.",
        "QuitPopupMessage": "Are you sure you want to exit OpenCommand: Vanguard?",
        "QuitPopupTitle": "Exit Game",
        "QuitToDesktopConf": "Are you sure you want to exit to desktop?",
        "RestartConfirmation": "Are you sure you want to restart this match?",
        "RestartConfirmationTitle": "Restart Match",
        "RestartMission": "Restart Match",
        "SandboxMode": "Sandbox Mode",
        "SandboxWarning": "No enemy opponents selected; launching in sandbox mode.",
        "SocketError": "Socket Error",
        "StartingMoneyFormat": "$%d",
        "Surrender": "Surrender",
        "SurrenderConfirmation": "Are you sure you want to surrender?",
        "SurrenderConfirmationTitle": "Surrender",
        "TooManyPlayers": "Too many players selected for this map.",
        "WorldBuilderLoadFailed": "Unable to launch map editor.",
    }.items():
        s[f"GUI:{k}"] = v

    for k, v in {
        "0": "None",
        "1": "Team 1",
        "2": "Team 2",
        "3": "Team 3",
        "4": "Team 4",
    }.items():
        s[f"Team:{k}"] = v

    for k, v in {
        "Gold": "Gold",
        "Red": "Red",
        "Blue": "Blue",
        "Green": "Green",
        "Orange": "Orange",
        "Cyan": "Cyan",
        "Purple": "Purple",
        "Pink": "Pink",
        "Random": "Random",
    }.items():
        s[f"Color:{k}"] = v

    for k, v in {
        "ErrorNoGameSelected": "Please select a game to join.",
        "NeedMorePlayers": "At least two players are required to start.",
        "NeedMoreTeams": "At least two opposing teams are required to start.",
        "TooManyPlayers": "Too many players for the selected map.",
    }.items():
        s[f"LAN:{k}"] = v

    for k, v in {
        "LANPlayer": "Select player type or AI difficulty.",
        "LobbyPlayers": "Players currently in the lobby.",
        "MapEasySuccess": "Completed on Easy difficulty.",
        "MapMediumSuccess": "Completed on Medium difficulty.",
        "MapHardSuccess": "Completed on Hard difficulty.",
        "MapMaxBrutalSuccess": "Completed on Hard difficulty.",
        "MapNoSuccess": "Not yet completed.",
        "StartPosition": "Choose a starting location on the map.",
        "StartPositionN": "Starting position %d",
        "SupplyDock": "Supply Dock",
        "TechBuilding": "Tech Structure",
    }.items():
        s[f"TOOLTIP:{k}"] = v

    # -----------------------------------------------------------------------
    # Credits
    # -----------------------------------------------------------------------
    for i, line in enumerate([
        "OPENCOMMAND: VANGUARD",
        "Open-Source Real-Time Strategy",
        "",
        "ENGINE",
        "Built on GPLv3 open-source SAGE engine codebase",
        "",
        "ORIGINAL ASSETS & DESIGN",
        "Allied Coalition  |  Iron Syndicate  |  Desert Insurgents",
        "Clean-room procedural 3D models, audio, UI, maps & scripts",
        "",
        "LICENSE",
        "GNU General Public License v3.0",
    ], start=1):
        s[f"CREDITS:Line{i:02d}"] = line

    return s


def generate_all(out_dir: Path) -> Dict[str, int]:
    entries = build_strings()
    str_path = out_dir / "Data" / "Generals.str"
    csf_path = out_dir / "Data" / "English" / "Generals.csf"
    write_str(str_path, entries)
    write_csf(csf_path, entries, lang_id=0)
    return {
        "entries": len(entries),
        "str_bytes": str_path.stat().st_size,
        "csf_bytes": csf_path.stat().st_size,
    }


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description="Generate Generals.str and Generals.csf.")
    parser.add_argument("--out-dir", type=Path, required=True, help="Output root directory")
    args = parser.parse_args(argv)
    stats = generate_all(args.out_dir)
    print(f"[gen_strings] Generated into {args.out_dir}:")
    for k, v in stats.items():
        print(f"  {k}: {v}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
