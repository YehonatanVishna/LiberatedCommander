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
        "NetworkSendDelay": "Legacy Network Send Delay",
        "LanguageFilter": "Chat Filter",
        "UseCamera": "Track Camera",
        "SaveCamera": "Save Camera",
        "MoveAnchor": "Move Anchor",
        "DrawAnchor": "Draw Anchor",
        "HTTPProxy": "HTTP Proxy",
        "FirewallPort": "Firewall Port",
        "FirewallPortOverride": "Firewall Port Override",
        "FirewallRefresh": "Refresh IP",
        "IPAddress": "Direct Connect IP",
        "OnlineIP": "Online IP Address",
        "Retaliation": "Retaliation",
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
        "NULL": "None",
        "AttackMove": "Attack Move",
        "Briefing": "Briefing",
        "CommandPoints": "Command Points",
        "Communicator": "Communicator",
        "Evacuate": "Evacuate",
        "Guard": "Guard",
        "IdleWorker": "Idle Worker",
        "PlaceBeacon": "Place Beacon",
        "Sell": "Sell",
        "SetRally": "Set Rally",
        "Stop": "Stop",
        "ToggleBar": "Toggle Control Bar",
        "PlayerAlive": "Alive",
        "PlayerDead": "Defeated",
        "PlayerGone": "Left the game",
        "PlayerObserver": "Observer",
        "PlayerObserverGone": "Observer (left)",
        "InternetDisconnectionMenuBody1": "The connection to the game was lost.",
        "ConnectionDone": "Connection established.",
        "ConnectionFailed": "Connection failed.",
        "UnknownConnectionState": "Unknown connection state.",
        "WaitingForMangledPort": "Waiting for port information...",
        "WaitingForManglerResponse": "Waiting for server response...",
        "WaitingForResponse": "Waiting for response...",
        "WaitingToBeginConnection": "Preparing to connect...",
        "DownloadBytesRatio": "%d / %d",
        "DownloadErrorTitle": "Download Error",
        "DownloadSuccess": "Download completed successfully.",
        "DownloadSuccessMustQuit": "Download completed. Please restart the game to apply the update.",
        "DownloadSuccessTitle": "Download Complete",
        "DownloadTimeLeft": "%d:%02d:%02d",
        "DownloadUnknownTime": "Estimating time remaining...",
        "OverwriteReplay": "Are you sure you want to overwrite this replay?",
        "OverwriteReplayTitle": "Overwrite Replay?",
        "ErrorLoadingGame": "Unable to load the game.",
        "ErrorSavingGame": "Unable to save the game.",
        "GameSaveComplete": "Game saved.",
        "BuddyAddReq": "Buddy request sent.",
        "ChallengeWinText": "Command Challenge complete!",
        "ChallengeLossText": "Command Challenge failed.",
        "EndCampaign": "Campaign complete!",
        "Retry": "Retry",
        "SaveAndContinue": "Save and Continue",
        "BioBirthplace": "Birthplace",
        "BioDOB": "Date of Birth",
        "BioName": "Name",
        "BioStrategy": "Strategy",
        "Mute": "Mute",
        "Unmute": "Unmute",
        "Campaign_USA_Objective1": "Establish your base and defeat the Iron Syndicate forces.",
        "Campaign_China_Objective1": "Establish your base and defeat the Desert Insurgent forces.",
        "Campaign_GLA_Objective1": "Establish your base and defeat the Allied Coalition forces.",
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
        "OCLTimerDesc": "Build complete in %d:%02d",
        "OCLTimerDescWithPadding": "Build complete in %d:0%d",
        "ObsPlayerLabel": "%s (%s)",
        "GeneralsExp": "Command XP",
        "GeneralsExpDescription": "Earn Experience by defeating enemy forces to unlock Command Powers.",
        "GeneralsPromotion": "Command Promotion",
        "MoneyDescription": "Current available funds. Gather supplies to build and maintain your forces.",
        "PowerDescription": "Power provided by structures. Maintain positive power to keep all systems operating.",
        "Requirements": "Requires: %s",
        "UnderConstructionDesc": "Under Construction %d%%",
    }.items():
        s[f"CONTROLBAR:{k}"] = v

    s["SCIENCE:Rank"] = "Rank %d"
    s["Network:PlayerLeftGame"] = "%ls left the game."
    for k, v in {
        "Allies": "Allies",
        "Everyone": "Everyone",
        "Observers": "Observers",
        "Players": "Players",
    }.items():
        s[f"Chat:{k}"] = v

    for k, v in {
        "Alt+": "Alt+",
        "Ctrl+": "Ctrl+",
        "Shift+": "Shift+",
    }.items():
        s[f"KEYBOARD:{k}"] = v

    s["MapTransfer:CurrentFile"] = "Transferring: %ls"
    s["MapTransfer:Timeout"] = "Transfer timeout in %d:%02d"

    # -----------------------------------------------------------------------
    # Maps
    # -----------------------------------------------------------------------
    for m in roster.MAPS:
        s[f"MAP:{m['name']}"] = m["display"]
    s[f"MAP:{roster.SHELL_MAP['name']}"] = roster.SHELL_MAP["display"]
    s["MAP:Campaign_USA"] = "Campaign: Allied Vanguard"
    s["MAP:Campaign_China"] = "Campaign: Syndicate Advance"
    s["MAP:Campaign_GLA"] = "Campaign: Insurgent Storm"

    # -----------------------------------------------------------------------
    # Faction Buildings, Units, Upgrades, Sciences, Special Powers
    # -----------------------------------------------------------------------
    for b in roster.BUILDINGS:
        s[f"OBJECT:{b.name}"] = b.display_name
        s[f"OBJECT:{b.name}_DESC"] = b.desc
        s[f"CONTROLBAR:Construct{b.name}"] = b.display_name
        s[f"TOOLTIP:Build{b.name}"] = f"{b.display_name} (${b.cost}) — {b.desc}"
        s[f"DESC:{b.name}"] = b.desc

    for u in roster.UNITS:
        s[f"OBJECT:{u.name}"] = u.display_name
        s[f"OBJECT:{u.name}_DESC"] = u.desc
        s[f"CONTROLBAR:Construct{u.name}"] = u.display_name
        s[f"TOOLTIP:Build{u.name}"] = f"{u.display_name} (${u.cost}) — {u.desc}"
        s[f"DESC:{u.name}"] = u.desc

    for up in roster.UPGRADES:
        s[f"UPGRADE:{up.name}"] = up.display_name
        s[f"UPGRADE:{up.name}_DESC"] = up.desc
        s[f"CONTROLBAR:{up.name}"] = up.display_name
        s[f"TOOLTIP:{up.name}"] = f"{up.display_name} (${up.cost}) — {up.desc}"

    for sc in roster.SCIENCES:
        s[f"SCIENCE:{sc.name}"] = sc.display_name
        s[f"SCIENCE:{sc.name}_DESC"] = sc.desc
        s[f"TOOLTIP:{sc.name}"] = sc.desc

    for sp in roster.SPECIAL_POWERS:
        s[f"SPECIALPOWER:{sp.name}"] = sp.display_name
        s[f"SP:{sp.name}"] = sp.display_name
        s[f"SP:{sp.name}_DESC"] = sp.desc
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
        "AlreadyUpgradedDefault": "Already upgraded.",
        "Cost": "Cost: $%d",
        "HasConflictingUpgradeDefault": "Conflicts with an existing upgrade.",
        "ScienceCost": "Command Points: %d",
        "TooltipCannotBuildBuildingBecauseMaximumNumber": "Cannot build: maximum number of these structures reached.",
        "TooltipCannotBuildDueToPrerequisites": "Cannot build: prerequisites not met.",
        "TooltipCannotBuildUnitBecauseMaximumNumber": "Cannot build: maximum number of these units reached.",
        "TooltipCannotBuildUnitBecauseParkingFull": "Cannot build: airfield is full.",
        "TooltipCannotPurchaseBecauseQueueFull": "Cannot purchase: build queue is full.",
        "TooltipNotEnoughMoneyToBuild": "Not enough funds.",
        "TooltipNukeReactorOverChargeIsOff": "Reactor overcharge is off.",
        "TooltipNukeReactorOverChargeIsOn": "Reactor overcharge is on.",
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
        "???": "Random",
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
        "BuildSupplyCenterEarlier": "Build a supply center earlier to secure steady income.",
        "TryBuildingRadar": "Build a radar structure to expand your tactical awareness.",
        "BuildMorePeons": "Build more dozers or workers to accelerate construction.",
        "TryCapturingStructures": "Try capturing useful neutral or enemy structures.",
        "SpendGeneralsPoints": "Spend available Command Points on new powers.",
        "TryUsingSuperweapons": "Use your superweapon when the opportunity arises.",
        "TryGarrisoningAStructure": "Garrison infantry inside structures for extra defense.",
        "IdleBuildingUnits": "Put idle production buildings back to work.",
        "TryDragSelectingUnits": "Drag-select groups of units for faster control.",
        "ResearchUpgrades": "Research upgrades to strengthen your forces.",
        "RanOutOfPower": "Build more power plants to keep systems online.",
        "BuildMoreGatherers": "Build more supply gatherers to grow your economy.",
        "BuildAHero": "Build a hero unit to lead your attacks.",
        "PickStrategyCenterPlan": "Choose a strategy center plan for your army.",
        "UseTunnelNetwork": "Use the tunnel network to move forces across the map.",
        "UseControlGroups": "Assign control groups to manage armies efficiently.",
        "UseSecondaryIncomeMethods": "Expand with secondary income sources.",
        "ClearBuildings": "Clear enemy buildings from captured zones.",
        "PickUpSalvage": "Collect salvage left behind by destroyed vehicles.",
        "UseGuardAbility": "Use Guard to protect key units and positions.",
        "MultipleSupplyCenters": "Build multiple supply centers to increase income.",
        "AlternateMouseInterface": "Try the classic left-click mouse interface.",
        "DoubleClickAttackMoveGuard": "Double-click to issue attack-move orders quickly.",
        "BuildBarracksSooner": "Build infantry production earlier.",
        "BuildWarFactorySooner": "Build vehicle production earlier.",
        "BuildTechStructureSooner": "Build a tech structure sooner for advanced options.",
        "NoIncome": "Your income has stalled; rebuild your supply line.",
        "UnmannedVehicles": "Man your vehicles with infantry where required.",
        "DisguisedUnits": "Keep disguised units out of harm's way.",
        "Firestorm": "Coordinate your forces before the storm hits.",
    }.items():
        s[f"ACADEMY:{k}"] = v

    for k, v in {
        "America": "Allied Coalition",
        "China": "Iron Syndicate",
        "GLA": "Desert Insurgents",
        "Observer": "Observer",
        "Civilian": "Civilian",
    }.items():
        s[f"SIDE:{k}"] = v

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

    # -----------------------------------------------------------------------
    # Runtime status / dynamic / error strings referenced by engine C++ code
    # -----------------------------------------------------------------------
    for rank_idx, rank_name in enumerate(
        ["Recruit", "Corporal", "Sergeant", "Lieutenant", "Captain"], start=1
    ):
        s[f"GUI:Rank{rank_idx}"] = rank_name
        s[f"SCIENCE:Rank{rank_idx}"] = f"Rank {rank_idx}"

    s["Team:AI"] = "AI"

    for i in range(10):
        s[f"NUMBER:{i}"] = str(i)
    s["LABEL:FORMATION"] = "Formation"
    for literal in ("$0", "0", "0%", "00:00", "60", "+", "-", "^", "v", "EN"):
        s[literal] = literal

    for k, v in {
        "SelectAllDescription": "Select all friendly units on the map.",
        "SelectMatchingDescription": "Select all friendly units of the selected type.",
        "AttackMoveDescription": "Move and engage enemies encountered along the way.",
        "StopDescription": "Stop the current order.",
        "GuardDescription": "Guard the current position or target.",
        "OptionsDescription": "Open the in-game menu.",
        "CameraRotateLeft": "Rotate Camera Left",
        "CameraRotateLeftDescription": "Rotate the camera to the left.",
        "CameraRotateRight": "Rotate Camera Right",
        "CameraRotateRightDescription": "Rotate the camera to the right.",
    }.items():
        s[f"GUI:{k}"] = v

    for k, v in {
        "CONTROL": "Control",
        "INFORMATION": "Information",
        "INTERFACE": "Interface",
        "SELECTION": "Selection",
        "TAUNT": "Taunt",
        "TEAM": "Team",
        "MISC": "Misc",
        "DEBUG": "Debug",
    }.items():
        s[f"GUI:{k}"] = v

    for faction, rank, branch, strategy in [
        ("Coalition", "General", "Allied Coalition Command", "Combined arms, air support and precision strikes."),
        ("Syndicate", "Marshal", "Iron Syndicate High Command", "Massed armor, artillery and overwhelming firepower."),
        ("Insurgents", "Warlord", "Desert Insurgent Cells", "Hit-and-run raids, ambushes and asymmetric warfare."),
    ]:
        s[f"GUI:BioRank_{faction}"] = rank
        s[f"GUI:BioBranch_{faction}"] = branch
        s[f"GUI:BioStrategy_{faction}"] = strategy

    for k, v in {
        "BeaconPlaced": "Beacon placed.",
        "BeaconPlacementFailed": "Unable to place beacon there.",
        "BookmarkXSet": "Camera bookmark set.",
        "CRCMismatchDetails": "Game data does not match the host.",
        "ControlBarMoneyDisplay": "$ %d",
        "ControlBarMoneyDisplayIncome": "$ %ls +%ls/min",
        "CouldNotTransferMap": "Could not transfer the map.",
        "FastForwardInstructions": "Press fast-forward to speed up game time.",
        "FF_OFF": "Fast Forward Off",
        "FF_ON": "Fast Forward On",
        "HostWantsToStart": "The host wants to start the game.",
        "LocalPlayerNoMap": "You do not have the selected map.",
        "LocalPlayerNoMapWillTransfer": "You do not have the selected map; it will be transferred.",
        "LoseCash": "Funds lost!",
        "MaxSelectionSize": "Maximum selection size is %d units.",
        "MissionSave": "Mission Save",
        "NewSaveGame": "New Save Game",
        "NothingSelected": "Nothing selected.",
        "PathfindingCrashPrevented": "Pathfinding error prevented.",
        "PlayerInfoListLabelMoney": "$",
        "PlayerInfoListLabelMoneyPerMinute": "+",
        "PlayerInfoListLabelRank": "*",
        "PlayerInfoListLabelTeam": "T",
        "PlayerInfoListLabelXp": "XP",
        "PlayerNoMapWillTransfer": "The selected map will be transferred to you.",
        "RallyPointNoPath": "No path to rally point.",
        "RallyPointSet": "Rally point set.",
        "ReplayLoadFailed": "Failed to load replay.",
        "ReplayLoadFailedTitle": "Replay Load Failed",
        "ReplayMapNotFound": "The replay's map could not be found.",
        "ReplayMapNotFoundTitle": "Map Not Found",
        "SaveGameLoadFailed": "Failed to load saved game.",
        "SaveGameLoadFailedTitle": "Load Failed",
        "ScreenCapture": "Screenshot saved.",
        "SelectNextIdleWorker": "Select Next Idle Worker",
        "SelectNextIdleWorkerDescription": "Select the next idle worker.",
        "SelectedAcrossMap": "Selected all units across the map.",
        "SelectedAcrossScreen": "Selected all units on screen.",
        "SetLogicTimeScaleFps": "Logic time scale set to %d.",
        "SetMaxRenderFps": "Render FPS limit set to %d.",
        "SetUncappedLogicTimeScaleFps": "Logic time scale uncapped.",
        "SetUncappedRenderFps": "Render FPS uncapped.",
        "TooManyBeacons": "Too many beacons.",
        "VeryHigh": "Very High",
    }.items():
        s[f"GUI:{k}"] = v

    for k, v in {
        "CouldNotTransferMap": "Could not transfer the map.",
        "LocalPlayerNoMap": "You do not have the selected map.",
        "LocalPlayerNoMapWillTransfer": "You do not have the selected map; it will be transferred.",
        "PlayerNoMapWillTransfer": "The selected map will be transferred to you.",
    }.items():
        s.setdefault(k, v)
        if k in ("CouldNotTransferMap", "LocalPlayerNoMap", "LocalPlayerNoMapWillTransfer"):
            s[f"GUI:{k}"] = v

    for k, v in {
        "OrRequirement": "OR",
    }.items():
        s[f"CONTROLBAR:{k}"] = v

    for k, v in {
        "ConstructionComplete": "Construction complete.",
    }.items():
        s[f"DOZER:{k}"] = v

    s["FTP:StatusIdle"] = "Idle"

    # Debug command feedback (used only when debug hotkeys are enabled)
    debug_strings = {
        "AddCash": "Cash added.",
        "AddRankLevel": "Rank level added.",
        "AiDebugOff": "AI debug off.",
        "AiDebugOn": "AI debug on.",
        "AnimSkateSpeed": "Animation skate speed toggled.",
        "AudioLocationsOff": "Audio locations off.",
        "AudioLocationsOn": "Audio locations on.",
        "CameraModeOff": "Camera mode off.",
        "CameraModeOn": "Camera mode on.",
        "CameraZoomLimitOff": "Camera zoom limit off.",
        "CameraZoomLimitOn": "Camera zoom limit on.",
        "CashValueMapOff": "Cash value map off.",
        "CashValueMapOn": "Cash value map on.",
        "DecreaseLOD": "Lower level of detail.",
        "DrawableIdPerformance": "Drawable ID performance display.",
        "DynamicLODLevel": "Dynamic LOD level.",
        "Extent": "Object extents toggled.",
        "FogOfWarOff": "Fog of war off.",
        "FogOfWarOn": "Fog of war on.",
        "FreeBuildOff": "Free build off.",
        "FreeBuildOn": "Free build on.",
        "GiveAllSciences": "All sciences granted.",
        "GiveSciencePurchasePoint": "Science purchase point granted.",
        "IgnorePrereqOff": "Ignore prerequisites off.",
        "IgnorePrereqOn": "Ignore prerequisites on.",
        "IncreaseAnimSkateSpeed": "Increase animation skate speed.",
        "IncreaseLOD": "Higher level of detail.",
        "InstantBuildOff": "Instant build off.",
        "InstantBuildOn": "Instant build on.",
        "MusicOff": "Music off.",
        "MusicOn": "Music on.",
        "MusicTrack": "Next music track.",
        "ObjectExtentsOff": "Object extents off.",
        "ObjectExtentsOn": "Object extents on.",
        "ObjectHealthOff": "Object health off.",
        "ObjectHealthOn": "Object health on.",
        "ObjectIdPerformance": "Object ID performance display.",
        "ObjectiveMove": "Objective moved.",
        "PerformStatisticalDump": "Statistical dump written.",
        "ProjectilePathModeOff": "Projectile path mode off.",
        "ProjectilePathModeOn": "Projectile path mode on.",
        "RunScript": "Script executed.",
        "ShadowVolumesOff": "Shadow volumes off.",
        "ShadowVolumesOn": "Shadow volumes on.",
        "SoundOff": "Sound off.",
        "SoundOn": "Sound on.",
        "SpecialPowerDelaysOff": "Special power delays off.",
        "SpecialPowerDelaysOn": "Special power delays on.",
        "SubRankLevel": "Sub-rank level.",
        "SupplyCenterPlacementOff": "Supply center placement off.",
        "SupplyCenterPlacementOn": "Supply center placement on.",
        "ThreadMapOff": "Thread map off.",
        "ThreadMapOn": "Thread map on.",
        "TimeOfDay": "Time of day set.",
        "TrackMarksOff": "Track marks off.",
        "TrackMarksOn": "Track marks on.",
        "VTuneOff": "Profiler off.",
        "VisionModeOff": "Vision mode off.",
        "VisionModeOn": "Vision mode on.",
        "WaterPlaneOff": "Water plane off.",
        "WaterPlaneOn": "Water plane on.",
        "Win": "Instant victory.",
    }
    for k, v in debug_strings.items():
        s[f"GUI:Debug{k}"] = v

    for k, v in {
        "ErrorBusy": "The host is busy.",
        "ErrorCRCMismatch": "Game data does not match the host.",
        "ErrorDuplicateName": "That name is already in use.",
        "ErrorGameExists": "A game with that name already exists.",
        "ErrorGameFull": "The game is full.",
        "ErrorGameGone": "The game is no longer available.",
        "ErrorGameStarted": "The game has already started.",
        "ErrorTimeout": "Connection timed out.",
        "ErrorUnknown": "Unknown network error.",
        "GameStartTimerSingular": "Starting in %d second.",
        "GameStartTimerPlural": "Starting in %d seconds.",
        "HostNotResponding": "Host is not responding.",
        "JoinFailed": "Failed to join the game.",
        "OK": "OK",
        "PlayerDropped": "A player has left the game.",
    }.items():
        s[f"LAN:{k}"] = v

    for k, v in {
        "StealthDiscovered": "Stealth unit discovered!",
        "StealthNeutralized": "Stealth neutralized.",
    }.items():
        s[f"MESSAGE:{k}"] = v

    for k, v in {
        "CantBuildNoClearPath": "Cannot build there: no clear path.",
        "CantBuildNotFlatEnough": "Cannot build there: terrain is not flat enough.",
        "CantBuildObjectsInTheWay": "Cannot build there: objects are in the way.",
        "CantBuildRestrictedTerrain": "Cannot build on restricted terrain.",
        "CantBuildShroud": "Cannot build in unexplored territory.",
        "CantBuildThere": "Cannot build there.",
        "CantBuildTooCloseToSupplies": "Cannot build too close to supplies.",
        "NotEnoughMoneyToBuild": "Not enough funds to build.",
        "NotEnoughMoneyToUpgrade": "Not enough funds for that upgrade.",
        "OverchargeExhausted": "Reactor overcharge exhausted.",
        "ParkingPlacesFull": "Parking spaces are full.",
        "PlayerHasBeenDefeated": "You have been defeated.",
        "ProductionQueueFull": "Production queue is full.",
        "UnitMaxedOut": "Maximum number of these units reached.",
        "DetailsSetToLowest": "Graphics details set to lowest.",
        "HideBehindBuildings": "Building occlusion markers hidden.",
        "ShowBehindBuildings": "Building occlusion markers shown.",
        "MessagesOn": "Messages on.",
        "ReturnGraphicsToPreviousSettings": "Graphics settings restored.",
    }.items():
        s[f"GUI:{k}"] = v

    for ns, mapping in {
        "DOZER": {"RepairComplete": "Repair complete."},
        "ERROR": {
            "D3DFailureMessage": "Failed to initialize the 3D graphics device.",
            "D3DFailurePrompt": "OpenCommand: Vanguard could not start 3D rendering.",
        },
        "FTP": {
            "CouldNotConnect": "Could not connect.",
            "DisconnectError": "Connection error.",
            "LocalFileOpenFailed": "Could not open local file.",
            "LoginFailed": "Login failed.",
            "NoSuchFile": "File not found.",
            "NoSuchServer": "Server not found.",
            "StatusConnecting": "Connecting...",
            "StatusDisconnecting": "Disconnecting...",
            "StatusDone": "Done.",
            "StatusDownloading": "Downloading...",
            "StatusFindingFile": "Finding file...",
            "StatusFinishing": "Finishing...",
            "StatusLoggingIn": "Logging in...",
            "StatusNone": "Idle",
            "StatusQueryingResume": "Checking resume point...",
            "TCPError": "Network error.",
            "UnknownError": "Unknown error.",
        },
        "MapTransfer": {
            "Done": "Done",
            "Preparing": "Preparing...",
            "Recieving": "Receiving...",
            "Sending": "Sending...",
        },
        "RADAR": {
            "HarvesterUnderAttack": "Supply gatherer under attack!",
            "Infiltration": "Infiltration detected!",
            "StructureUnderAttack": "Base structure under attack!",
            "UnderAttack": "Our forces are under attack!",
            "UnitUnderAttack": "Unit under attack!",
        },
        "MSG": {"Testing": "Testing"},
        "Mouse": {
            "DX8": "DX8 Mouse",
            "Poly": "Poly Mouse",
            "W3D": "W3D Mouse",
            "Windows": "Windows Mouse",
        },
    }.items():
        for k, v in mapping.items():
            s[f"{ns}:{k}"] = v

    s["INI:MissingDisplayName"] = "Unnamed"
    s["OBJECT:Prop"] = "Prop"
    s["SCIENCE:GeneralName"] = "General"
    s["TOOLTIP:SupplyWarehouse"] = "Supply Warehouse"
    s["UPGRADE:UpgradeComplete"] = "Upgrade complete."
    s["Version:GameTitle"] = "OpenCommand: Vanguard"
    s["WOL:ChatErrorSerialDup"] = "Duplicate serial number."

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
