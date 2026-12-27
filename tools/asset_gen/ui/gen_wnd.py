#!/usr/bin/env python3
"""Generate the complete ~48-file .wnd UI layout suite for LiberatedCommander.

Every gadget ID and FunctionLexicon callback name is verified directly against
the C++ source under ``GeneralsMD/`` and ``Core/``.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path
from typing import Dict, Optional, Sequence

REPO_ROOT = Path(__file__).resolve().parents[3]
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from tools.asset_gen.ui.wnd_builder import (
    THEME_AMBER,
    THEME_AMBER_DIM,
    THEME_AMBER_HI,
    THEME_BG,
    THEME_BG_CTRL,
    THEME_BG_PANEL,
    THEME_BG_SOLID,
    THEME_BG_TRANS,
    THEME_BORDER,
    THEME_TEXT,
    THEME_TEXT_DIM,
    WndDocument,
)


def _write_doc(out_dir: Path, rel_path: str, doc: WndDocument) -> None:
    p = out_dir / rel_path
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(doc.render(), encoding="utf-8")


# ---------------------------------------------------------------------------
# In-Game HUD & System Windows (Window/*.wnd)
# ---------------------------------------------------------------------------

def build_control_bar() -> WndDocument:
    doc = WndDocument("ControlBar.wnd")
    root = doc.add_root(doc.panel(
        "ControlBarParent", (0, 468, 800, 600),
        color=(14, 19, 28, 228), border=THEME_AMBER_DIM,
        sys_cb="ControlBarSystem", inp_cb="ControlBarInput",
        draw_cb="W3DCommandBarBackgroundDraw",
    ))

    # Left HUD (Minimap / Radar area)
    root.add(doc.panel("LeftHUD", (4, 472, 140, 596), color=(10, 14, 22, 240), border=THEME_AMBER, draw_cb="W3DLeftHUDDraw", inp_cb="LeftHUDInput"))

    # Utility rail next to minimap
    root.add(doc.button("ButtonOptions", (146, 474, 198, 496), "GUI:Options", tooltip="TOOLTIP:GameMenu", font_size=8))
    root.add(doc.button("ButtonIdleWorker", (146, 500, 198, 522), "CONTROLBAR:IdleWorker", tooltip="TOOLTIP:IdleWorker", font_size=8))
    root.add(doc.button("ButtonPlaceBeacon", (146, 526, 198, 548), "CONTROLBAR:PlaceBeacon", tooltip="TOOLTIP:PlaceBeacon", font_size=8))
    root.add(doc.button("ButtonGeneral", (146, 552, 198, 574), None, tooltip="TOOLTIP:GeneralPowers", image="BarButtonGenStarON", font_size=8))
    root.add(doc.button("PopupCommunicator", (146, 578, 198, 596), "CONTROLBAR:Communicator", font_size=8))

    # Power bar & Cash / Experience readout
    root.add(doc.panel("PowerWindow", (204, 474, 220, 594), color=(14, 20, 30, 235), border=THEME_BORDER, draw_cb="W3DPowerDraw"))
    root.add(doc.label("MoneyDisplay", (226, 474, 344, 492), "$0", centered=True, font_size=11, font_bold=1, color=(16, 28, 20, 240), border=THEME_AMBER_DIM, text_color=(122, 242, 144, 255)))
    gen_exp = root.add(doc.panel("GeneralsExp", (226, 494, 344, 508), color=(16, 22, 32, 235), border=THEME_BORDER, draw_cb="W3DCommandBarGenExpDraw"))
    gen_exp.add(doc.panel("ExpBarForeground", (226, 494, 344, 508), color=THEME_BG_TRANS, border=THEME_BG_TRANS, status="ENABLED+NOINPUT"))

    # Unit selected portrait + stats + upgrades
    sel = root.add(doc.panel("WinUnitSelected", (226, 512, 344, 594), color=THEME_BG_PANEL, border=THEME_BORDER))
    sel.add(doc.button("ButtonLarge", (230, 516, 286, 570), image="BarButtonGenStarON", color=(20, 28, 40, 240), border=THEME_AMBER_DIM))
    sel.add(doc.button("ButtonMedium", (290, 516, 338, 550), image="NoImage", color=(20, 28, 40, 240), border=THEME_BORDER))
    sel.add(doc.button("ButtonSmall", (290, 554, 338, 570), image="NoImage", color=(20, 28, 40, 240), border=THEME_BORDER))
    sel.add(doc.panel("WinUAttack", (230, 572, 246, 590), color=THEME_BG_TRANS, border=THEME_BORDER, status="ENABLED+NOINPUT"))
    sel.add(doc.text_entry("TextEntryGeneralName", (248, 572, 340, 590), status="ENABLED+HIDDEN"))

    # 5 unit upgrade badges
    for i in range(1, 6):
        x0 = 348 + (i - 1) * 20
        root.add(doc.panel(f"UnitUpgrade{i}", (x0, 474, x0 + 18, 492), color=(20, 26, 36, 220), border=THEME_BORDER, status="ENABLED+HIDDEN"))

    # Command Window (6x3 = 18 command buttons + markers)
    root.add(doc.panel("BackgroundMarker", (346, 472, 796, 596), color=(14, 18, 28, 235), border=THEME_AMBER_DIM, draw_cb="W3DCommandBarGridDraw"))
    cmd = root.add(doc.panel("CommandWindow", (350, 496, 614, 594), color=THEME_BG_TRANS, border=THEME_BG_TRANS))
    for idx in range(1, 19):
        row = (idx - 1) // 6
        col = (idx - 1) % 6
        bx = 352 + col * 43
        by = 497 + row * 32
        cmd.add(doc.button(f"ButtonCommand{idx:02d}", (bx, by, bx + 40, by + 30), image="NoImage", hilite_image="Cameo_hilited", status="ENABLED+IMAGE", draw_cb="W3DGadgetPushButtonImageDraw", font_size=7))
        cmd.add(doc.panel(f"CommandMarker{idx:02d}", (bx, by, bx + 40, by + 30), color=THEME_BG_TRANS, border=THEME_BG_TRANS, status="ENABLED+NOINPUT+HIDDEN"))

    # Production Queue Window (9 slots)
    pq = root.add(doc.panel("ProductionQueueWindow", (618, 496, 720, 594), color=THEME_BG_PANEL, border=THEME_BORDER))
    for idx in range(1, 10):
        row = (idx - 1) // 3
        col = (idx - 1) % 3
        qx = 622 + col * 32
        qy = 499 + row * 31
        pq.add(doc.button(f"ButtonQueue{idx:02d}", (qx, qy, qx + 29, qy + 28), image="NoImage", hilite_image="Cameo_hilited", status="ENABLED+IMAGE", draw_cb="W3DGadgetPushButtonImageDraw", font_size=7))

    # Cameo Window / Right HUD
    root.add(doc.panel("CameoWindow", (724, 496, 794, 594), color=THEME_BG_PANEL, border=THEME_BORDER, draw_cb="W3DCameoMovieDraw"))
    root.add(doc.panel("RightHUD", (724, 474, 794, 494), color=THEME_BG_PANEL, border=THEME_AMBER_DIM, draw_cb="W3DRightHUDDraw"))

    # Under Construction Window
    uc = root.add(doc.panel("UnderConstructionWindow", (350, 496, 614, 594), color=THEME_BG_PANEL, border=THEME_AMBER, status="ENABLED+HIDDEN"))
    uc.add(doc.label("UnderConstructionDesc", (358, 504, 606, 540), "CONTROLBAR:UnderConstruction", centered=True, font_size=11, font_bold=1))
    uc.add(doc.button("ButtonCancelConstruction", (424, 550, 540, 582), "CONTROLBAR:CancelConstruction"))

    # OCL Timer Window
    ocl = root.add(doc.panel("OCLTimerWindow", (618, 496, 720, 594), color=THEME_BG_PANEL, border=THEME_AMBER, status="ENABLED+HIDDEN"))
    ocl.add(doc.label("OCLTimerStaticText", (622, 502, 716, 524), "00:00", centered=True, font_size=11, font_bold=1))
    ocl.add(doc.progress_bar("OCLTimerProgressBar", (624, 530, 714, 550)))
    ocl.add(doc.button("OCLTimerSellButton", (630, 558, 708, 584), "CONTROLBAR:Sell", font_size=8))

    # Beacon Window
    bc = root.add(doc.panel("BeaconWindow", (350, 496, 614, 594), color=THEME_BG_PANEL, border=THEME_AMBER, status="ENABLED+HIDDEN", inp_cb="BeaconWindowInput"))
    bc.add(doc.label("StaticTextBeaconLabel", (358, 504, 606, 524), "CONTROLBAR:BeaconLabel", font_size=9))
    bc.add(doc.text_entry("EditBeaconText", (358, 528, 606, 550), maxlen=64))
    bc.add(doc.button("ButtonClearBeaconText", (358, 558, 476, 584), "CONTROLBAR:ClearBeacon", font_size=8))
    bc.add(doc.button("ButtonDeleteBeacon", (486, 558, 606, 584), "CONTROLBAR:DeleteBeacon", font_size=8))

    # Observer Player List Window
    opl = root.add(doc.panel("ObserverPlayerListWindow", (610, 40, 796, 260), color=THEME_BG, border=THEME_AMBER, status="ENABLED+HIDDEN", sys_cb="ControlBarObserverSystem"))
    for i in range(8):
        py = 48 + i * 24
        opl.add(doc.button(f"ButtonPlayer{i}", (616, py, 646, py + 20), f"NUMBER:{i+1}", font_size=8))
        opl.add(doc.label(f"StaticTextPlayer{i}", (650, py, 790, py + 20), "CONTROLBAR:ObserverName", font_size=8))
    opl.add(doc.button("ButtonCancel", (660, 238, 746, 256), "GUI:Close", font_size=8))

    # Observer Player Info Window
    opi = root.add(doc.panel("ObserverPlayerInfoWindow", (610, 264, 796, 464), color=THEME_BG, border=THEME_AMBER, status="ENABLED+HIDDEN"))
    opi.add(doc.panel("WinFlag", (618, 272, 650, 304), color=THEME_BG_PANEL, border=THEME_BORDER))
    opi.add(doc.panel("WinGeneralPortrait", (656, 272, 704, 320), color=THEME_BG_PANEL, border=THEME_BORDER))
    opi.add(doc.label("StaticTextPlayerName", (710, 276, 790, 304), "CONTROLBAR:ObserverName", font_size=9, font_bold=1))
    opi.add(doc.label("StaticTextNumberOfUnits", (618, 332, 790, 352), "0", font_size=9))
    opi.add(doc.label("StaticTextNumberOfBuildings", (618, 356, 790, 376), "0", font_size=9))
    opi.add(doc.label("StaticTextNumberOfUnitsKilled", (618, 380, 790, 400), "0", font_size=9))
    opi.add(doc.label("StaticTextNumberOfUnitsLost", (618, 404, 790, 424), "0", font_size=9))

    return doc


def build_control_bar_shortcut() -> WndDocument:
    """Floating Special Power shortcut bar loaded via PlayerTemplate SpecialPowerShortcutWinName."""
    doc = WndDocument("ControlBarShortcut.wnd")
    root = doc.add_root(doc.panel(
        "GenPowersShortcutBarParent", (280, 396, 780, 466),
        color=THEME_BG, border=THEME_AMBER, draw_cb="W3DGameWinDefaultDraw",
    ))
    # MAX_SPECIAL_POWER_SHORTCUTS = 11 in ControlBar.h; population hides unused slots.
    for i in range(1, 12):
        x0 = 288 + (i - 1) * 44
        parent = root.add(doc.panel(
            f"ButtonParent{i}", (x0, 404, x0 + 38, 458),
            color=THEME_BG_PANEL, border=THEME_BORDER,
        ))
        parent.add(doc.button(
            f"ButtonCommand{i}", (x0 + 2, 406, x0 + 36, 456),
            image="NoImage", hilite_image="Cameo_hilited",
            status="ENABLED+IMAGE", draw_cb="W3DGadgetPushButtonImageDraw", font_size=7,
        ))
    return doc


def build_generals_exp_points() -> WndDocument:
    doc = WndDocument("GeneralsExpPoints.wnd")
    root = doc.add_root(doc.panel("GenExpParent", (160, 80, 640, 456), color=THEME_BG, border=THEME_AMBER, inp_cb="GeneralsExpPointsInput"))
    root.add(doc.label("StaticTextTitle", (176, 92, 580, 120), "GUI:GeneralsExpTitle", font_size=14, font_bold=1, text_color=THEME_AMBER_HI))
    root.add(doc.button("ButtonExit", (588, 92, 628, 118), "GUI:Close", font_size=8))
    root.add(doc.label("StaticTextLevel", (176, 128, 310, 148), "GUI:Level", font_size=10, font_bold=1))
    root.add(doc.label("StaticTextRankPointsAvailable", (320, 128, 520, 148), "GUI:PointsAvailable", font_size=10, font_bold=1, text_color=THEME_AMBER))
    root.add(doc.progress_bar("ProgressBarExperience", (176, 152, 624, 170), image="GenExpBar1"))
    # Rank 1 (4 buttons), Rank 3 (15 buttons), Rank 8 (4 buttons)
    for i in range(4):
        bx = 186 + i * 108
        root.add(doc.button(f"ButtonRank1Number{i}", (bx, 186, bx + 92, 232), None, image="BarButtonGenStarON", font_size=8))
    for i in range(15):
        r, c = divmod(i, 5)
        bx = 186 + c * 88
        by = 246 + r * 44
        root.add(doc.button(f"ButtonRank3Number{i}", (bx, by, bx + 78, by + 38), None, font_size=7))
    for i in range(4):
        bx = 186 + i * 108
        root.add(doc.button(f"ButtonRank8Number{i}", (bx, 392, bx + 92, 438), None, image="BarButtonGenStarON", font_size=8))
    return doc


def build_control_bar_popup_desc() -> WndDocument:
    doc = WndDocument("ControlBarPopupDescription.wnd")
    root = doc.add_root(doc.panel("ControlBarPopupDescriptionParent", (500, 340, 792, 462), color=(14, 20, 30, 240), border=THEME_AMBER, draw_cb="W3DCommandBarHelpPopupDraw"))
    root.add(doc.label("StaticTextName", (510, 348, 700, 370), "GUI:Title", font_size=11, font_bold=1, text_color=THEME_AMBER_HI))
    root.add(doc.label("StaticTextCost", (706, 348, 782, 370), "$0", font_size=10, font_bold=1, text_color=(122, 242, 144, 255)))
    root.add(doc.label("StaticTextDescription", (510, 374, 782, 454), "GUI:Subtitle", font_size=9))
    return doc


def build_replay_control() -> WndDocument:
    doc = WndDocument("ReplayControl.wnd")
    root = doc.add_root(doc.panel("ParentReplayControl", (220, 12, 580, 56), color=THEME_BG, border=THEME_AMBER, sys_cb="ReplayControlSystem", inp_cb="ReplayControlInput"))
    root.add(doc.label("StaticTextTitle", (230, 18, 360, 48), "GUI:ReplayControls", font_size=9, font_bold=1))
    root.add(doc.button("ButtonSlowDown", (366, 20, 408, 48), "-", font_size=12))
    root.add(doc.button("ButtonPause", (414, 20, 476, 48), "GUI:Pause", font_size=9))
    root.add(doc.button("ButtonSpeedUp", (482, 20, 524, 48), "+", font_size=12))
    root.add(doc.button("ButtonStop", (530, 20, 572, 48), "GUI:Quit", font_size=8))
    return doc


def build_ime_candidate() -> WndDocument:
    doc = WndDocument("IMECandidateWindow.wnd")
    root = doc.add_root(doc.panel("IMECandidateParent", (280, 240, 520, 380), color=THEME_BG, border=THEME_AMBER, sys_cb="IMECandidateWindowSystem", inp_cb="IMECandidateWindowInput", draw_cb="IMECandidateMainDraw"))
    root.add(doc.panel("TextArea", (288, 248, 488, 372), color=THEME_BG_SOLID, border=THEME_BORDER, draw_cb="IMECandidateTextAreaDraw"))
    root.add(doc.button("UpArrow", (492, 248, 514, 276), "^", font_size=9))
    root.add(doc.button("DownArrow", (492, 344, 514, 372), "v", font_size=9))
    return doc


def build_ime_status() -> WndDocument:
    doc = WndDocument("IMEStatusWindow.wnd")
    root = doc.add_root(doc.panel("IMEStatusParent", (720, 12, 792, 38), color=THEME_BG, border=THEME_AMBER))
    root.add(doc.label("StaticTextStatus", (724, 15, 788, 35), "EN", centered=True, font_size=9, font_bold=1))
    return doc


def build_diplomacy() -> WndDocument:
    doc = WndDocument("Diplomacy.wnd")
    root = doc.add_root(doc.panel("DiplomacyParent", (110, 40, 690, 560), color=THEME_BG, border=THEME_AMBER, sys_cb="DiplomacySystem", inp_cb="DiplomacyInput"))
    root.add(doc.label("StaticTextTitle", (126, 50, 430, 78), "GUI:DiplomacyTitle", font_size=13, font_bold=1, text_color=THEME_AMBER_HI))
    root.add(doc.radio("RadioButtonInGame", (126, 84, 246, 108), "GUI:InGame", group=1))
    root.add(doc.radio("RadioButtonBuddies", (252, 84, 372, 108), "GUI:Buddies", group=1))
    root.add(doc.button("ButtonHide", (600, 52, 674, 78), "GUI:Hide"))
    ig = root.add(doc.panel("InGameParent", (126, 112, 674, 544), color=THEME_BG_PANEL, border=THEME_BORDER))
    ig.add(doc.label("StaticTextPlayerHeader", (136, 120, 276, 140), "GUI:Players", font_size=8, font_bold=1, text_color=THEME_AMBER))
    ig.add(doc.label("StaticTextSideHeader", (280, 120, 390, 140), "GUI:Faction", font_size=8, font_bold=1, text_color=THEME_AMBER))
    ig.add(doc.label("StaticTextTeamHeader", (394, 120, 454, 140), "GUI:Team", font_size=8, font_bold=1, text_color=THEME_AMBER))
    ig.add(doc.label("StaticTextStatusHeader", (458, 120, 556, 140), "GUI:Status", font_size=8, font_bold=1, text_color=THEME_AMBER))
    # MAX_SLOTS = 8 rows populated at runtime by PopulateInGameDiplomacyPopup()
    for i in range(8):
        y = 146 + i * 29
        ig.add(doc.label(f"StaticTextPlayer{i}", (136, y, 276, y + 22), "", font_size=9))
        ig.add(doc.label(f"StaticTextSide{i}", (280, y, 390, y + 22), "", font_size=9))
        ig.add(doc.label(f"StaticTextTeam{i}", (394, y, 454, y + 22), "", font_size=9))
        ig.add(doc.label(f"StaticTextStatus{i}", (458, y, 556, y + 22), "", font_size=9))
        ig.add(doc.button(f"ButtonMute{i}", (560, y, 610, y + 22), "GUI:Mute", status="ENABLED+HIDDEN", font_size=7))
        ig.add(doc.button(f"ButtonUnMute{i}", (614, y, 664, y + 22), "GUI:Unmute", status="ENABLED+HIDDEN", font_size=7))
    solo = root.add(doc.panel("SoloParent", (126, 112, 674, 544), color=THEME_BG_PANEL, border=THEME_BORDER, status="ENABLED+HIDDEN"))
    solo.add(doc.listbox("ListboxSolo", (136, 122, 664, 534)))
    bud = root.add(doc.panel("BuddiesParent", (126, 112, 674, 544), color=THEME_BG_PANEL, border=THEME_BORDER, status="ENABLED+HIDDEN"))
    bud.add(doc.listbox("ListboxBuddies", (136, 122, 310, 492)))
    bud.add(doc.listbox("ListboxBuddyChat", (318, 122, 664, 492), autoscroll=1))
    bud.add(doc.text_entry("TextEntryChat", (318, 498, 664, 532), maxlen=128))
    return doc


def build_ingame_chat() -> WndDocument:
    doc = WndDocument("InGameChat.wnd")
    root = doc.add_root(doc.panel("InGameChatParent", (160, 398, 640, 444), color=THEME_BG, border=THEME_AMBER, sys_cb="InGameChatSystem", inp_cb="InGameChatInput"))
    root.add(doc.label("StaticTextChatType", (168, 406, 250, 436), "GUI:Chat", font_size=9, font_bold=1, text_color=THEME_AMBER))
    root.add(doc.text_entry("TextEntryChat", (254, 408, 566, 434), maxlen=128))
    root.add(doc.button("ButtonClear", (572, 408, 632, 434), "GUI:Clear", font_size=8))
    return doc


def build_ingame_popup_message() -> WndDocument:
    doc = WndDocument("InGamePopupMessage.wnd")
    root = doc.add_root(doc.panel("InGamePopupMessageParent", (200, 180, 600, 360), color=THEME_BG, border=THEME_AMBER, sys_cb="InGamePopupMessageSystem", inp_cb="InGamePopupMessageInput"))
    root.add(doc.label("StaticTextMessage", (218, 200, 582, 304), "GUI:Message", centered=True, font_size=11))
    root.add(doc.button("ButtonOk", (344, 314, 456, 344), "GUI:OK"))
    return doc


def build_motd() -> WndDocument:
    doc = WndDocument("MOTD.wnd")
    root = doc.add_root(doc.panel("MOTDParent", (180, 110, 620, 440), color=THEME_BG, border=THEME_AMBER, sys_cb="MOTDSystem"))
    root.add(doc.label("StaticTextTitle", (196, 122, 604, 150), "GUI:MOTD", font_size=13, font_bold=1, text_color=THEME_AMBER_HI))
    root.add(doc.label("StaticTextBody", (196, 158, 604, 386), "GUI:Legal", font_size=10))
    root.add(doc.button("CloseMOTD", (344, 396, 456, 428), "GUI:Close"))
    return doc


# ---------------------------------------------------------------------------
# Menus (Window/Menus/*.wnd)
# ---------------------------------------------------------------------------

def build_blank_window() -> WndDocument:
    doc = WndDocument("BlankWindow.wnd")
    doc.add_root(doc.panel(
        "BlankWindowParent", (0, 0, 800, 600),
        color=THEME_BG_SOLID, border=THEME_BG_TRANS, image="TitleScreen",
        status="ENABLED+IMAGE+NOINPUT", draw_cb="W3DGameWinDefaultDraw",
    ))
    return doc


def build_main_menu() -> WndDocument:
    doc = WndDocument("MainMenu.wnd", init_cb="MainMenuInit", update_cb="MainMenuUpdate", shutdown_cb="MainMenuShutdown")
    root = doc.add_root(doc.panel(
        "MainMenuParent", (0, 0, 800, 600),
        color=THEME_BG_TRANS, border=THEME_BG_TRANS,
        status="ENABLED+SEE_THRU",
        sys_cb="MainMenuSystem", inp_cb="MainMenuInput", draw_cb="W3DGameWinDefaultDraw",
    ))

    # Subtle amber header rule & dropdown container panels (matching MainMenu.cpp:520-526)
    root.add(doc.panel("MainMenuRuler", (24, 96, 776, 98), color=THEME_AMBER_DIM, border=THEME_AMBER_DIM, draw_cb="W3DGameWinDefaultDraw", status="ENABLED+NOINPUT"))
    panel_bg = (12, 18, 28, 205)

    # DROPDOWN_SINGLE = MapBorder
    dd_single = root.add(doc.panel("MapBorder", (40, 114, 320, 466), color=panel_bg, border=THEME_AMBER_DIM, draw_cb="W3DGameWinDefaultDraw", status="ENABLED+HIDDEN"))
    # DROPDOWN_MULTIPLAYER = MapBorder1
    dd_multi = root.add(doc.panel("MapBorder1", (40, 114, 320, 290), color=panel_bg, border=THEME_AMBER_DIM, draw_cb="W3DGameWinDefaultDraw", status="ENABLED+HIDDEN"))
    # DROPDOWN_MAIN = MapBorder2 (primary menu shown at boot)
    dd_main = root.add(doc.panel("MapBorder2", (40, 114, 320, 412), color=panel_bg, border=THEME_AMBER_DIM, draw_cb="W3DGameWinDefaultDraw", status="ENABLED"))
    # DROPDOWN_LOADREPLAY = MapBorder3
    dd_load = root.add(doc.panel("MapBorder3", (40, 114, 320, 290), color=panel_bg, border=THEME_AMBER_DIM, draw_cb="W3DGameWinDefaultDraw", status="ENABLED+HIDDEN"))
    # DROPDOWN_DIFFICULTY = MapBorder4
    dd_diff = root.add(doc.panel("MapBorder4", (340, 114, 560, 316), color=panel_bg, border=THEME_AMBER_DIM, draw_cb="W3DGameWinDefaultDraw", status="ENABLED+HIDDEN"))

    root.add(doc.panel("WinGrowMarker", (40, 114, 320, 466), color=THEME_BG_TRANS, border=THEME_BG_TRANS, status="ENABLED+NOINPUT+HIDDEN"))

    # Title branding + emblem
    root.add(doc.panel("LiberatedCommanderEmblem", (28, 22, 92, 86), color=THEME_BG_TRANS, border=THEME_BG_TRANS, image="LiberatedCommanderLogo", status="ENABLED+IMAGE+NOINPUT", draw_cb="W3DGameWinDefaultDraw"))
    root.add(doc.label("LabelTitle", (104, 24, 660, 62), "GUI:Title", font_size=24, font_bold=1, text_color=THEME_AMBER_HI))
    root.add(doc.label("LabelSubtitle", (106, 62, 540, 86), "GUI:Subtitle", font_size=11, text_color=THEME_TEXT))
    root.add(doc.label("LabelVersion", (500, 566, 782, 588), "GUI:Version", font_size=9, text_color=THEME_TEXT_DIM))

    # Primary left-column menu stack (children of MapBorder2 / DROPDOWN_MAIN)
    for bname, btxt, btip, by in [
        ("ButtonSinglePlayer", "GUI:SinglePlayer", "TOOLTIP:SinglePlayer", 132),
        ("ButtonMultiplayer", "GUI:Multiplayer", "TOOLTIP:Multiplayer", 174),
        ("ButtonLoadReplay", "GUI:LoadReplay", "TOOLTIP:Replay", 216),
        ("ButtonOptions", "GUI:Options", "TOOLTIP:Options", 258),
        ("ButtonCredits", "GUI:Credits", "TOOLTIP:Credits", 300),
        ("ButtonExit", "GUI:Exit", "TOOLTIP:Exit", 358),
    ]:
        dd_main.add(doc.button(bname, (58, by, 302, by + 34), btxt, tooltip=btip, font_size=12))

    # Unused legacy buttons kept hidden for C++ pointer lookups
    for bname, btxt, by in [
        ("ButtonMOTD", "GUI:MOTD", 430),
        ("ButtonGetUpdate", "GUI:GetUpdate", 468),
        ("ButtonWorldBuilder", "GUI:WorldBuilder", 506),
    ]:
        root.add(doc.button(bname, (58, by, 302, by + 30), btxt, status="ENABLED+HIDDEN", font_size=10))

    # Single-player sub-menu (children of MapBorder / DROPDOWN_SINGLE)
    for bname, btxt, by, bstat in [
        ("ButtonSkirmish", "GUI:Skirmish", 132, "ENABLED"),
        ("ButtonChallenge", "GUI:Challenge", 174, "ENABLED"),
        ("ButtonUSA", "GUI:USA", 216, "ENABLED"),
        ("ButtonChina", "GUI:China", 258, "ENABLED"),
        ("ButtonGLA", "GUI:GLA", 300, "ENABLED"),
        ("ButtonSingleBack", "GUI:Back", 358, "ENABLED"),
        ("ButtonCampaign", "GUI:Campaign", 412, "ENABLED+HIDDEN"),
        ("ButtonTRAINING", "GUI:Training", 412, "ENABLED+HIDDEN"),
        ("ButtonUSARecentSave", "GUI:RecentSave", 412, "ENABLED+HIDDEN"),
        ("ButtonUSALoadGame", "GUI:LoadGame", 412, "ENABLED+HIDDEN"),
        ("ButtonChinaRecentSave", "GUI:RecentSave", 412, "ENABLED+HIDDEN"),
        ("ButtonChinaLoadGame", "GUI:LoadGame", 412, "ENABLED+HIDDEN"),
        ("ButtonGLARecentSave", "GUI:RecentSave", 412, "ENABLED+HIDDEN"),
        ("ButtonGLALoadGame", "GUI:LoadGame", 412, "ENABLED+HIDDEN"),
    ]:
        dd_single.add(doc.button(bname, (58, by, 302, by + 34), btxt, status=bstat, font_size=11))

    # Multiplayer sub-menu (children of MapBorder1 / DROPDOWN_MULTIPLAYER)
    for bname, btxt, by in [
        ("ButtonNetwork", "GUI:Network", 132),
        ("ButtonOnline", "GUI:Online", 174),
        ("ButtonMultiBack", "GUI:Back", 232),
    ]:
        dd_multi.add(doc.button(bname, (58, by, 302, by + 34), btxt, font_size=11))

    # Load / Replay sub-menu (children of MapBorder3 / DROPDOWN_LOADREPLAY)
    for bname, btxt, by in [
        ("ButtonLoadGame", "GUI:LoadGame", 132),
        ("ButtonReplay", "GUI:Replay", 174),
        ("ButtonLoadReplayBack", "GUI:Back", 232),
    ]:
        dd_load.add(doc.button(bname, (58, by, 302, by + 34), btxt, font_size=11))

    # Difficulty sub-menu (children of MapBorder4 / DROPDOWN_DIFFICULTY)
    for bname, btxt, by in [
        ("ButtonEasy", "GUI:Easy", 132),
        ("ButtonMedium", "GUI:Medium", 174),
        ("ButtonHard", "GUI:Hard", 216),
        ("ButtonDiffBack", "GUI:Back", 268),
    ]:
        dd_diff.add(doc.button(bname, (358, by, 542, by + 34), btxt, font_size=11))

    # Animated preview marker windows referenced in MainMenu.cpp
    for prefix in ("WinFactionUS", "WinFactionChina", "WinFactionGLA", "WinFactionSkirmish", "WinFactionTraining"):
        root.add(doc.panel(prefix, (400, 140, 560, 280), color=THEME_BG_TRANS, border=THEME_BG_TRANS, status="ENABLED+NOINPUT+HIDDEN"))
        root.add(doc.panel(f"{prefix}Small", (420, 160, 500, 240), color=THEME_BG_TRANS, border=THEME_BG_TRANS, status="ENABLED+NOINPUT+HIDDEN"))
        root.add(doc.panel(f"{prefix}Medium", (410, 150, 540, 260), color=THEME_BG_TRANS, border=THEME_BG_TRANS, status="ENABLED+NOINPUT+HIDDEN"))

    return doc


def build_skirmish_game_options() -> WndDocument:
    doc = WndDocument(
        "SkirmishGameOptionsMenu.wnd",
        init_cb="SkirmishGameOptionsMenuInit",
        update_cb="SkirmishGameOptionsMenuUpdate",
        shutdown_cb="SkirmishGameOptionsMenuShutdown",
    )
    root = doc.add_root(doc.panel(
        "SkirmishGameOptionsMenuParent", (0, 0, 800, 600),
        color=THEME_BG_SOLID, border=THEME_BG_TRANS,
        sys_cb="SkirmishGameOptionsMenuSystem", inp_cb="SkirmishGameOptionsMenuInput",
        draw_cb="W3DGameWinDefaultDraw",
    ))

    root.add(doc.label("StaticTextTitle", (24, 16, 480, 50), "GUI:SkirmishTitle", font_size=20, font_bold=1, text_color=THEME_AMBER_HI))
    root.add(doc.text_entry("TextEntryPlayerName", (520, 22, 772, 48), maxlen=20))

    # Header labels for player slots
    root.add(doc.label("StaticTextPlayerHeader", (28, 60, 210, 80), "GUI:Players", font_size=9, font_bold=1, text_color=THEME_AMBER))
    root.add(doc.label("StaticTextColor", (216, 60, 272, 80), "GUI:Color", font_size=9, font_bold=1, text_color=THEME_AMBER))
    root.add(doc.label("StaticTextFaction", (278, 60, 412, 80), "GUI:Faction", font_size=9, font_bold=1, text_color=THEME_AMBER))
    root.add(doc.label("StaticTextTeam", (418, 60, 492, 80), "GUI:Team", font_size=9, font_bold=1, text_color=THEME_AMBER))

    # 8 Player slots (ComboBoxPlayer0..7, Color0..7, PlayerTemplate0..7, Team0..7)
    for i in range(8):
        y = 84 + i * 32
        root.add(doc.combobox(f"ComboBoxPlayer{i}", (24, y, 212, y + 26)))
        root.add(doc.combobox(f"ComboBoxColor{i}", (216, y, 272, y + 26)))
        root.add(doc.combobox(f"ComboBoxPlayerTemplate{i}", (278, y, 412, y + 26)))
        root.add(doc.combobox(f"ComboBoxTeam{i}", (418, y, 492, y + 26)))

    # Map Preview & Start Position markers
    root.add(doc.label("StaticTextMapPreview", (510, 60, 772, 80), "GUI:MapPreview", font_size=9, font_bold=1, text_color=THEME_AMBER))
    map_win = root.add(doc.panel("MapWindow", (510, 84, 772, 316), color=(14, 20, 30, 240), border=THEME_AMBER, draw_cb="W3DDrawMapPreview"))
    for i in range(8):
        mx = 524 + (i % 4) * 58
        my = 104 + (i // 4) * 90
        map_win.add(doc.button(f"ButtonMapStartPosition{i}", (mx, my, mx + 24, my + 24), f"NUMBER:{i+1}", font_size=9))
        map_win.add(doc.button(f"ButtonStartPosition{i}", (mx, my + 28, mx + 24, my + 52), f"NUMBER:{i+1}", font_size=9, status="ENABLED+HIDDEN"))

    root.add(doc.label("TextEntryMapDisplay", (510, 322, 772, 346), "", centered=True, font_size=10, color=THEME_BG_PANEL, border=THEME_BORDER))
    root.add(doc.button("ButtonSelectMap", (510, 352, 772, 382), "GUI:SelectMap"))

    # SubParent settings & stats
    sub = root.add(doc.panel("SubParent", (24, 348, 492, 526), color=THEME_BG_PANEL, border=THEME_BORDER))
    sub.add(doc.label("StaticTextCashLabel", (36, 360, 176, 384), "GUI:StartingCash", font_size=9))
    sub.add(doc.combobox("ComboBoxStartingCash", (180, 358, 320, 384)))
    sub.add(doc.label("StaticTextGameSpeed", (36, 394, 176, 418), "GUI:GameSpeed", font_size=9))
    sub.add(doc.slider("SliderGameSpeed", (180, 396, 320, 416), min_val=15, max_val=60))
    sub.add(doc.checkbox("CheckboxLimitSuperweapons", (36, 428, 320, 452), "GUI:LimitSuperweapons"))
    sub.add(doc.listbox("ListboxInfo", (332, 358, 482, 514)))

    # Stats box
    root.add(doc.label("StaticTextWinsLabel", (510, 392, 620, 412), "GUI:Wins", font_size=9))
    root.add(doc.label("StaticTextWinsValue", (624, 392, 690, 412), "0", font_size=9, font_bold=1))
    root.add(doc.label("StaticTextLossesLabel", (510, 414, 620, 434), "GUI:Losses", font_size=9))
    root.add(doc.label("StaticTextLossesValue", (624, 414, 690, 434), "0", font_size=9, font_bold=1))
    root.add(doc.label("StaticTextStreakLabel", (510, 436, 620, 456), "GUI:Streak", font_size=9))
    root.add(doc.label("StaticTextStreakValue", (624, 436, 690, 456), "0", font_size=9, font_bold=1))
    root.add(doc.label("StaticTextBestStreakLabel", (510, 458, 620, 478), "GUI:BestStreak", font_size=9))
    root.add(doc.label("StaticTextBestStreakValue", (624, 458, 690, 478), "0", font_size=9, font_bold=1))
    root.add(doc.button("ButtonReset", (510, 484, 636, 512), "GUI:ResetStats", font_size=9))
    root.add(doc.button("ButtonResetFPS", (646, 484, 772, 512), "GUI:ResetFPS", font_size=9))

    # Action bar
    root.add(doc.button("ButtonBack", (24, 544, 174, 582), "GUI:Back", font_size=12))
    root.add(doc.button("ButtonStart", (602, 544, 772, 582), "GUI:Start", font_size=12, hilite_border=THEME_AMBER_HI))
    return doc


def build_map_select_menu(filename: str, parent_name: str, init_p: str, update_p: str, shut_p: str, sys_p: str, inp_p: str) -> WndDocument:
    doc = WndDocument(filename, init_cb=init_p, update_cb=update_p, shutdown_cb=shut_p)
    root = doc.add_root(doc.panel(parent_name, (60, 44, 740, 556), color=THEME_BG, border=THEME_AMBER, sys_cb=sys_p, inp_cb=inp_p))
    root.add(doc.label("StaticTextTitle", (80, 56, 420, 86), "GUI:MapSelectTitle", font_size=16, font_bold=1, text_color=THEME_AMBER_HI))
    root.add(doc.radio("RadioButtonSystemMaps", (80, 96, 224, 120), "GUI:SystemMaps", group=1))
    root.add(doc.radio("RadioButtonUserMaps", (232, 96, 376, 120), "GUI:UserMaps", group=1))
    root.add(doc.listbox("ListboxMap", (80, 128, 392, 492), length=128))
    mp = root.add(doc.panel("WinMapPreview", (412, 128, 720, 436), color=(14, 20, 30, 240), border=THEME_AMBER, draw_cb="W3DDrawMapPreview"))
    for i in range(8):
        mx = 428 + (i % 4) * 68
        my = 152 + (i // 4) * 120
        mp.add(doc.button(f"ButtonMapStartPosition{i}", (mx, my, mx + 24, my + 24), f"NUMBER:{i+1}", font_size=9))
    root.add(doc.button("ButtonBack", (80, 504, 224, 540), "GUI:Back"))
    root.add(doc.button("ButtonOK", (576, 504, 720, 540), "GUI:OK"))
    return doc


def build_load_screen(filename: str, parent_name: str, extra: str = "shell") -> WndDocument:
    doc = WndDocument(filename)
    img = "TitleScreen" if extra == "shell" else "LoadScreen_Coalition"
    root = doc.add_root(doc.panel(parent_name, (0, 0, 800, 600), color=THEME_BG_SOLID, border=THEME_BG_TRANS, image=img))
    if extra in ("mp", "gs"):
        # Multiplayer/GameSpy load screen: 8 indexed player rows + map start spot buttons
        root.add(doc.panel("LocalGeneralPortrait", (40, 40, 200, 200), color=THEME_BG_PANEL, border=THEME_AMBER))
        root.add(doc.label("LocalGeneralName", (40, 208, 280, 236), "GUI:Title", font_size=12, font_bold=1))
        root.add(doc.label("LocalGeneralFeatures", (40, 240, 360, 312), "GUI:Subtitle", font_size=9))
        mp_preview = root.add(doc.panel("WinMapPreview", (440, 40, 760, 316), color=THEME_BG_PANEL, border=THEME_AMBER, draw_cb="W3DDrawMapPreview"))
        for i in range(8):
            mx = 458 + (i % 4) * 72
            my = 64 + (i // 4) * 110
            mp_preview.add(doc.button(f"ButtonMapStartPosition{i}", (mx, my, mx + 28, my + 28), f"NUMBER:{i+1}", font_size=8))
        root.add(doc.label("StaticTextPlayersHeader", (40, 326, 180, 344), "GUI:Players", font_size=8, font_bold=1, text_color=THEME_AMBER))
        root.add(doc.label("StaticTextSideHeader", (184, 326, 280, 344), "GUI:Faction", font_size=8, font_bold=1, text_color=THEME_AMBER))
        root.add(doc.label("StaticTextTeamHeader", (284, 326, 344, 344), "GUI:Team", font_size=8, font_bold=1, text_color=THEME_AMBER))
        for i in range(8):
            y = 348 + i * 22
            root.add(doc.label(f"StaticTextPlayer{i}", (40, y, 180, y + 18), "", font_size=8))
            root.add(doc.label(f"StaticTextSide{i}", (184, y, 280, y + 18), "", font_size=8))
            root.add(doc.label(f"StaticTextTeam{i}", (284, y, 344, y + 18), "", font_size=8))
            root.add(doc.progress_bar(f"ProgressLoad{i}", (350, y, 760, y + 16), image="LoadingBar_Progress"))
        root.add(doc.label("StaticTextLoading", (200, 528, 600, 550), "GUI:Loading", centered=True, font_size=13, font_bold=1, text_color=THEME_AMBER_HI))
        root.add(doc.progress_bar("ProgressLoad", (100, 554, 700, 578), image="LoadingBar_Progress"))
        root.add(doc.label("Percent", (360, 580, 440, 598), "0%", centered=True, font_size=9))
        return doc
    root.add(doc.label("StaticTextLoading", (200, 476, 600, 504), "GUI:Loading", centered=True, font_size=14, font_bold=1, text_color=THEME_AMBER_HI))
    root.add(doc.progress_bar("ProgressLoad", (100, 508, 700, 534), image="LoadingBar_Progress"))
    root.add(doc.label("Percent", (360, 538, 440, 560), "0%", centered=True, font_size=10))
    root.add(doc.label("StaticTextLegal", (40, 566, 760, 592), "GUI:Legal", centered=True, font_size=8, text_color=THEME_TEXT_DIM))
    if extra == "sp":
        root.add(doc.panel("WindowHead", (40, 60, 200, 220), color=THEME_BG_PANEL, border=THEME_AMBER))
        obj = root.add(doc.panel("ObjectivesWin", (220, 60, 760, 220), color=THEME_BG, border=THEME_BORDER))
        for i in range(5):
            ly = 70 + i * 26
            obj.add(doc.label(f"StaticTextLine{i}", (232, ly, 748, ly + 22), "", font_size=9))
        root.add(doc.panel("WindowCameo1", (60, 260, 140, 340), color=THEME_BG_PANEL, border=THEME_BORDER))
        root.add(doc.panel("WindowCameo2", (160, 260, 240, 340), color=THEME_BG_PANEL, border=THEME_BORDER))
        root.add(doc.panel("WindowCameo3", (260, 260, 340, 340), color=THEME_BG_PANEL, border=THEME_BORDER))
        root.add(doc.panel("WindowHiliteCameo", (58, 258, 142, 342), color=THEME_BG_TRANS, border=THEME_AMBER))
        root.add(doc.label("StaticTextCameoText0", (60, 346, 132, 372), "", font_size=8))
        root.add(doc.label("StaticTextCameoText1", (160, 346, 232, 372), "", font_size=8))
        root.add(doc.label("StaticTextCameoText2", (260, 346, 332, 372), "", font_size=8))
        root.add(doc.label("StaticTextCameoText", (60, 380, 340, 404), "", font_size=9))
        root.add(doc.label("StaticTextCameoText3", (60, 412, 340, 436), "", font_size=9))
    elif extra == "challenge":
        root.add(doc.panel("VersusBackdrop", (0, 0, 800, 600), color=THEME_BG_TRANS, border=THEME_BG_TRANS, status="ENABLED+NOINPUT"))
        for side, ox in (("Left", 40), ("Right", 500)):
            root.add(doc.panel(f"Portrait{side}", (ox, 80, ox + 220, 300), color=THEME_BG_PANEL, border=THEME_AMBER))
            root.add(doc.panel(f"PortraitMovie{side}", (ox, 80, ox + 220, 300), color=THEME_BG_TRANS, border=THEME_BG_TRANS))
            root.add(doc.label(f"BigNameEntry{side}", (ox, 306, ox + 220, 336), "GUI:Title", centered=True, font_size=12, font_bold=1))
            for idx, field_name in enumerate(("BioName", "BioDOB", "BioBirthplace", "BioStrategy")):
                yy = 344 + idx * 24
                root.add(doc.label(f"{field_name}{side}", (ox, yy, ox + 90, yy + 20), f"GUI:{field_name}", font_size=8))
                root.add(doc.label(f"{field_name}Entry{side}", (ox + 92, yy, ox + 220, yy + 20), "", font_size=8))
        for nm in ("CircleAlphaInner", "CircleAlphaOuter", "InnerCircleLine", "OuterCircleLine", "OverlayVs", "ReticleCrosshairs"):
            root.add(doc.panel(nm, (340, 140, 460, 260), color=THEME_BG_TRANS, border=THEME_BG_TRANS, status="ENABLED+NOINPUT"))
    return doc


def build_map_transfer_screen() -> WndDocument:
    doc = WndDocument("MapTransferScreen.wnd")
    root = doc.add_root(doc.panel("MapTransferParent", (110, 60, 690, 540), color=THEME_BG, border=THEME_AMBER))
    root.add(doc.label("StaticTextTitle", (130, 76, 670, 106), "GUI:TransferringMap", centered=True, font_size=14, font_bold=1, text_color=THEME_AMBER_HI))
    root.add(doc.label("StaticTextCurrentFile", (130, 114, 670, 142), "GUI:File", centered=True, font_size=10))
    root.add(doc.label("StaticTextTimeout", (130, 148, 670, 176), "GUI:Timeout", centered=True, font_size=10))
    for i in range(8):
        y = 192 + i * 30
        root.add(doc.label(f"StaticTextPlayer{i}", (130, y, 280, y + 22), "", font_size=9))
        root.add(doc.progress_bar(f"ProgressLoad{i}", (286, y + 2, 540, y + 20), image="LoadingBar_Progress"))
        root.add(doc.label(f"StaticTextProgress{i}", (546, y, 670, y + 22), "", font_size=9))
    root.add(doc.label("StaticTextLoading", (130, 446, 670, 470), "GUI:Loading", centered=True, font_size=11, font_bold=1, text_color=THEME_AMBER_HI))
    return doc


def build_message_box(filename: str, sys_cb: str) -> WndDocument:
    doc = WndDocument(filename)
    bg = THEME_BG_SOLID if filename == "QuitMessageBox.wnd" else THEME_BG
    root = doc.add_root(doc.panel("MessageBoxParent", (190, 190, 610, 410), color=bg, border=THEME_AMBER, sys_cb=sys_cb))
    root.add(doc.label("StaticTextTitle", (210, 206, 590, 236), "GUI:Message", centered=True, font_size=13, font_bold=1, text_color=THEME_AMBER_HI))
    root.add(doc.label("StaticTextMessage", (210, 248, 590, 340), "GUI:QuitConfirmMsg", centered=True, font_size=10))
    # gogoMessageBox() repositions and unhides only the buttons matching the flags.
    # ButtonOk slot 0 = x 214..304, ButtonNo slot 1 = x 410..500, ButtonCancel slot 2 = x 508..598.
    root.add(doc.button("ButtonOk", (214, 354, 304, 388), "GUI:OK", status="ENABLED+HIDDEN"))
    root.add(doc.button("ButtonYes", (214, 354, 304, 388), "GUI:Yes", status="ENABLED+HIDDEN"))
    root.add(doc.button("ButtonNo", (410, 354, 500, 388), "GUI:No", status="ENABLED+HIDDEN"))
    root.add(doc.button("ButtonCancel", (508, 354, 598, 388), "GUI:Cancel", status="ENABLED+HIDDEN"))
    return doc


def build_quit_menu(include_saveload: bool = True) -> WndDocument:
    fname = "QuitMenu.wnd" if include_saveload else "QuitNoSave.wnd"
    doc = WndDocument(fname)
    root = doc.add_root(doc.panel("QuitMenuParent", (260, 140, 540, 460), color=THEME_BG, border=THEME_AMBER, sys_cb="QuitMenuSystem"))
    root.add(doc.label("StaticTextTitle", (278, 154, 522, 186), "GUI:QuitTitle", centered=True, font_size=14, font_bold=1, text_color=THEME_AMBER_HI))
    y = 200
    root.add(doc.button("ButtonReturn", (286, y, 514, y + 36), "GUI:Return")); y += 46
    if include_saveload:
        root.add(doc.button("ButtonSaveLoad", (286, y, 514, y + 36), "GUI:SaveLoad")); y += 46
    root.add(doc.button("ButtonOptions", (286, y, 514, y + 36), "GUI:Options")); y += 46
    root.add(doc.button("ButtonRestart", (286, y, 514, y + 36), "GUI:Restart")); y += 46
    root.add(doc.button("ButtonExit", (286, y, 514, y + 36), "GUI:Quit"))
    return doc


def build_options_menu() -> WndDocument:
    doc = WndDocument("OptionsMenu.wnd", init_cb="OptionsMenuInit", update_cb="OptionsMenuUpdate", shutdown_cb="OptionsMenuShutdown")
    root = doc.add_root(doc.panel("OptionsMenuParent", (0, 0, 800, 600), color=THEME_BG_SOLID, border=THEME_BG_TRANS, sys_cb="OptionsMenuSystem", inp_cb="OptionsMenuInput"))
    root.add(doc.label("StaticTextTitle", (24, 14, 480, 48), "GUI:OptionsTitle", font_size=20, font_bold=1, text_color=THEME_AMBER_HI))
    root.add(doc.label("LabelVersion", (460, 22, 776, 46), "GUI:Version", font_size=9, text_color=THEME_TEXT_DIM))

    # Left column: Display & Audio
    root.add(doc.label("LblRes", (28, 60, 160, 84), "GUI:Resolution", font_size=9))
    root.add(doc.combobox("ComboBoxResolution", (166, 58, 360, 84)))
    root.add(doc.label("LblDet", (28, 92, 160, 116), "GUI:Detail", font_size=9))
    root.add(doc.combobox("ComboBoxDetail", (166, 90, 360, 116)))
    root.add(doc.label("LblAA", (28, 124, 160, 148), "GUI:AntiAliasing", font_size=9))
    root.add(doc.combobox("ComboBoxAntiAliasing", (166, 122, 360, 148)))

    for idx, (sname, lkey, ymin, ymax) in enumerate([
        ("SliderGamma", "GUI:Gamma", 0, 100),
        ("SliderScrollSpeed", "GUI:ScrollSpeed", 10, 100),
        ("SliderMusicVolume", "GUI:MusicVolume", 0, 100),
        ("SliderSFXVolume", "GUI:SFXVolume", 0, 100),
        ("SliderVoiceVolume", "GUI:VoiceVolume", 0, 100),
        ("LowResSlider", "GUI:LowResSlider", 0, 2),
        ("ParticleCapSlider", "GUI:ParticleCap", 100, 3000),
    ]):
        yy = 160 + idx * 30
        root.add(doc.label(f"Lbl{sname}", (28, yy, 160, yy + 22), lkey, font_size=9))
        root.add(doc.slider(sname, (166, yy + 2, 360, yy + 20), min_val=ymin, max_val=ymax))

    # Network & controls
    root.add(doc.label("StaticTextIPLabel", (28, 378, 160, 400), "GUI:IPAddress", font_size=9))
    root.add(doc.combobox("ComboBoxIP", (166, 376, 360, 400)))
    root.add(doc.label("StaticTextOnlineIPLabel", (28, 408, 160, 430), "GUI:OnlineIP", font_size=9))
    root.add(doc.combobox("ComboBoxOnlineIP", (166, 406, 360, 430)))
    root.add(doc.label("StaticTextHTTPProxy", (28, 438, 160, 460), "GUI:HTTPProxy", font_size=9))
    root.add(doc.text_entry("TextEntryHTTPProxy", (166, 436, 360, 460)))
    root.add(doc.label("StaticTextFirewallPortLabel", (28, 468, 160, 490), "GUI:FirewallPortOverride", font_size=9))
    root.add(doc.text_entry("TextEntryFirewallPortOverride", (166, 466, 280, 490), numerical=1))
    root.add(doc.button("ButtonFirewallRefresh", (288, 466, 360, 490), "GUI:Refresh", font_size=8))

    # Right column: Gameplay / Display checkboxes
    checks = [
        ("Check2DShadows", "GUI:Shadows2D"),
        ("Check3DShadows", "GUI:Shadows3D"),
        ("CheckCloudShadows", "GUI:CloudShadows"),
        ("CheckGroundLighting", "GUI:GroundLighting"),
        ("CheckSmoothWater", "GUI:SmoothWater"),
        ("CheckExtraAnimations", "GUI:ExtraAnims"),
        ("CheckHeatEffects", "GUI:HeatEffects"),
        ("CheckShowProps", "GUI:ShowProps"),
        ("CheckBehindBuilding", "GUI:BehindBuilding"),
        ("CheckLowTextureDetail", "GUI:LowTextureDetail"),
        ("CheckNoDynamicLOD", "GUI:NoDynamicLOD"),
        ("CheckUnlockFPS", "GUI:UnlockFPS"),
        ("CheckAlternateMouse", "GUI:AlternateMouse"),
        ("CheckDoubleClickAttackMove", "GUI:DoubleClickAttack"),
        ("CheckAudioHardware", "GUI:AudioHardware"),
        ("CheckAudioSurround", "GUI:AudioSurround"),
        ("CheckLanguageFilter", "GUI:LanguageFilter"),
        ("CheckBoxUseCamera", "GUI:UseCamera"),
        ("CheckBoxSaveCamera", "GUI:SaveCamera"),
        ("CheckBoxMoveAnchor", "GUI:MoveAnchor"),
        ("CheckBoxDrawAnchor", "GUI:DrawAnchor"),
        ("Retaliation", "GUI:Retaliation"),
    ]
    for idx, (cname, ctxt) in enumerate(checks):
        col = idx // 12
        row = idx % 12
        cx = 392 + col * 196
        cy = 58 + row * 28
        root.add(doc.checkbox(cname, (cx, cy, cx + 188, cy + 24), ctxt))
    # Hidden legacy widget still looked up (and immediately hidden) by OptionsMenu.cpp.
    root.add(doc.checkbox("CheckSendDelay", (588, 338, 776, 362), "GUI:NetworkSendDelay", status="ENABLED+HIDDEN"))

    # Hidden advanced display subpanel
    adv = root.add(doc.panel("WinAdvancedDisplayOptions", (200, 120, 600, 460), color=THEME_BG, border=THEME_AMBER, status="ENABLED+HIDDEN"))
    adv.add(doc.button("ButtonAdvanceAccept", (220, 412, 340, 444), "GUI:Accept"))
    adv.add(doc.button("ButtonAdvanceBack", (460, 412, 580, 444), "GUI:Back"))

    # Bottom action bar
    root.add(doc.button("ButtonBack", (24, 544, 154, 582), "GUI:Back"))
    root.add(doc.button("ButtonDefaults", (166, 544, 306, 582), "GUI:Defaults"))
    root.add(doc.button("ButtonKeyboardOptions", (318, 544, 488, 582), "GUI:KeyboardOptions"))
    root.add(doc.button("ButtonAccept", (630, 544, 772, 582), "GUI:Accept"))
    return doc


def build_keyboard_options() -> WndDocument:
    doc = WndDocument("KeyboardOptionsMenu.wnd", init_cb="KeyboardOptionsMenuInit", shutdown_cb="KeyboardOptionsMenuShutdown")
    root = doc.add_root(doc.panel("ParentKeyboardOptionsMenu", (40, 40, 760, 560), color=THEME_BG, border=THEME_AMBER, sys_cb="KeyboardOptionsMenuSystem", inp_cb="KeyboardOptionsMenuInput"))
    root.add(doc.label("StaticTextTitle", (60, 52, 460, 84), "GUI:KeyboardTitle", font_size=16, font_bold=1, text_color=THEME_AMBER_HI))
    root.add(doc.combobox("ComboBoxCategoryList", (60, 96, 300, 124)))
    root.add(doc.listbox("ListBoxCommandList", (60, 134, 440, 486)))
    root.add(doc.label("StaticTextDescription", (460, 134, 740, 260), "GUI:Command", font_size=10))
    root.add(doc.label("StaticTextCurrentHotkey", (460, 274, 740, 304), "GUI:CurrentHotkey", font_size=10, text_color=THEME_AMBER))
    root.add(doc.text_entry("TextEntryAssignHotkey", (460, 314, 740, 344), maxlen=24))
    root.add(doc.button("ButtonAssign", (460, 354, 594, 388), "GUI:Assign"))
    root.add(doc.button("ButtonResetAll", (606, 354, 740, 388), "GUI:ResetAll"))
    root.add(doc.button("ButtonBack", (60, 506, 200, 542), "GUI:Back"))
    return doc


def build_credits_menu() -> WndDocument:
    doc = WndDocument("CreditsMenu.wnd", init_cb="CreditsMenuInit", update_cb="CreditsMenuUpdate", shutdown_cb="CreditsMenuShutdown")
    root = doc.add_root(doc.panel("ParentCreditsWindow", (0, 0, 800, 600), color=THEME_BG_SOLID, border=THEME_BG_TRANS, sys_cb="CreditsMenuSystem", inp_cb="CreditsMenuInput", draw_cb="W3DCreditsMenuDraw"))
    root.add(doc.label("StaticTextTitle", (100, 32, 700, 72), "GUI:CreditsTitle", centered=True, font_size=22, font_bold=1, text_color=THEME_AMBER_HI))
    for i in range(1, 13):
        yy = 96 + (i - 1) * 32
        root.add(doc.label(f"CreditsLine{i:02d}", (80, yy, 720, yy + 28), f"CREDITS:Line{i:02d}", centered=True, font_size=12))
    root.add(doc.button("ButtonBack", (320, 532, 480, 572), "GUI:Back"))
    return doc


def build_score_screen() -> WndDocument:
    doc = WndDocument("ScoreScreen.wnd", init_cb="ScoreScreenInit", update_cb="ScoreScreenUpdate", shutdown_cb="ScoreScreenShutdown")
    root = doc.add_root(doc.panel("ParentScoreScreen", (0, 0, 800, 600), color=THEME_BG_SOLID, border=THEME_BG_TRANS, sys_cb="ScoreScreenSystem", inp_cb="ScoreScreenInput"))
    root.add(doc.panel("MainBackdrop", (0, 0, 800, 600), color=THEME_BG_TRANS, border=THEME_BG_TRANS, status="ENABLED+NOINPUT"))
    gp = root.add(doc.panel("GadgetParent", (20, 20, 780, 580), color=THEME_BG, border=THEME_AMBER))
    gp.add(doc.label("StaticTextTitle", (36, 30, 520, 64), "GUI:ScoreTitle", font_size=18, font_bold=1, text_color=THEME_AMBER_HI))
    gp.add(doc.label("ChallengeWinLossText", (530, 30, 760, 64), "GUI:Victorious", centered=True, font_size=16, font_bold=1, text_color=THEME_AMBER))
    gp.add(doc.panel("BigPortrait", (36, 76, 204, 244), color=THEME_BG_PANEL, border=THEME_AMBER))
    gp.add(doc.label("GeneralRemarks", (220, 76, 760, 148), "GUI:Legal", font_size=10))
    gp.add(doc.label("StaticTextWarSchool", (220, 156, 760, 178), "GUI:WarSchool", font_size=10, font_bold=1, text_color=THEME_AMBER))
    gp.add(doc.listbox("ListboxWarschoolAdvice", (220, 182, 760, 250)))
    score_columns = [
        ("StaticTextPlayer", 220, 312),
        ("StaticTextObserver", 312, 354),
        ("StaticTextUnitsBuilt", 354, 394),
        ("StaticTextUnitsLost", 394, 434),
        ("StaticTextUnitsDestroyed", 434, 486),
        ("StaticTextBuildingsBuilt", 486, 526),
        ("StaticTextBuildingsLost", 526, 566),
        ("StaticTextBuildingsDestroyed", 566, 618),
        ("StaticTextResources", 618, 662),
        ("StaticTextScore", 662, 702),
        ("GameWindowWinner", 702, 728),
    ]
    for i in range(8):
        sy = 258 + i * 16
        for prefix, x0, x1 in score_columns:
            gp.add(doc.label(f"{prefix}{i}", (x0, sy, x1, sy + 14), "", font_size=7, status="ENABLED+HIDDEN"))
        gp.add(doc.button(f"ButtonAdd{i}", (732, sy, 760, sy + 14), "GUI:Add", status="ENABLED+HIDDEN", font_size=7))
    gp.add(doc.panel("ChatBoxBorder", (36, 396, 760, 496), color=THEME_BG_PANEL, border=THEME_BORDER))
    gp.add(doc.listbox("ListboxChatWindowScoreScreen", (44, 402, 752, 460), autoscroll=1))
    gp.add(doc.text_entry("TextEntryChat", (44, 466, 610, 490), maxlen=128))
    gp.add(doc.button("ButtonEmote", (616, 466, 682, 490), "GUI:Send", font_size=8))
    gp.add(doc.button("ButtonBuddy", (688, 466, 752, 490), "GUI:Buddies", font_size=8))
    gp.add(doc.label("StaticTextGameSaveComplete", (36, 502, 400, 524), "GUI:SaveComplete", font_size=9, status="ENABLED+HIDDEN"))
    gp.add(doc.button("ButtonSaveReplay", (36, 530, 190, 566), "GUI:SaveReplay"))
    gp.add(doc.button("ButtonRehost", (200, 530, 340, 566), "GUI:Rehost"))
    gp.add(doc.button("ButtonContinue", (460, 530, 606, 566), "GUI:Continue"))
    gp.add(doc.button("ButtonOk", (616, 530, 760, 566), "GUI:OK"))
    return doc


def build_outcome_banner(filename: str, label_key: str, text_color) -> WndDocument:
    doc = WndDocument(filename)
    root = doc.add_root(doc.panel(f"{filename.replace('.wnd', '')}Parent", (160, 200, 640, 380), color=(14, 20, 30, 232), border=THEME_AMBER))
    root.add(doc.label("StaticTextOutcome", (180, 230, 620, 300), label_key, centered=True, font_size=26, font_bold=1, text_color=text_color))
    root.add(doc.button("ButtonOk", (320, 320, 480, 356), "GUI:Continue"))
    return doc


def build_save_load(filename: str, init_cb: str) -> WndDocument:
    doc = WndDocument(filename, init_cb=init_cb, update_cb="SaveLoadMenuUpdate", shutdown_cb="SaveLoadMenuShutdown")
    root = doc.add_root(doc.panel("SaveLoadMenu", (80, 60, 720, 540), color=THEME_BG, border=THEME_AMBER, sys_cb="SaveLoadMenuSystem", inp_cb="SaveLoadMenuInput"))
    root.add(doc.label("StaticTextTitle", (96, 72, 460, 102), "GUI:SaveLoadTitle", font_size=16, font_bold=1, text_color=THEME_AMBER_HI))
    root.add(doc.listbox("ListboxGames", (96, 112, 512, 476)))
    mb = root.add(doc.panel("MenuButtonFrame", (526, 112, 704, 476), color=THEME_BG_PANEL, border=THEME_BORDER))
    mb.add(doc.button("ButtonLoad", (540, 130, 690, 168), "GUI:Load"))
    mb.add(doc.button("ButtonSave", (540, 180, 690, 218), "GUI:Save"))
    mb.add(doc.button("ButtonDelete", (540, 230, 690, 268), "GUI:Delete"))
    mb.add(doc.button("ButtonBack", (540, 420, 690, 458), "GUI:Back"))

    # Confirm subpanels
    sd = root.add(doc.panel("SaveDescParent", (220, 210, 580, 370), color=THEME_BG_SOLID, border=THEME_AMBER, status="ENABLED+HIDDEN"))
    sd.add(doc.text_entry("EntryDesc", (240, 256, 560, 286), maxlen=48))
    sd.add(doc.button("ButtonSaveDescConfirm", (250, 310, 390, 344), "GUI:Save"))
    sd.add(doc.button("ButtonSaveDescCancel", (410, 310, 550, 344), "GUI:Cancel"))

    for p_name, ok_name, cancel_name, txt in [
        ("DeleteConfirmParent", "ButtonDeleteConfirm", "ButtonDeleteCancel", "GUI:DeleteConfirm"),
        ("LoadConfirmParent", "ButtonLoadConfirm", "ButtonLoadCancel", "GUI:LoadConfirm"),
        ("OverwriteConfirmParent", "ButtonOverwriteConfirm", "ButtonOverwriteCancel", "GUI:OverwriteConfirm"),
    ]:
        p = root.add(doc.panel(p_name, (220, 220, 580, 360), color=THEME_BG_SOLID, border=THEME_AMBER, status="ENABLED+HIDDEN"))
        p.add(doc.label(f"{p_name}Msg", (236, 240, 564, 290), txt, centered=True, font_size=11))
        p.add(doc.button(ok_name, (250, 304, 390, 340), "GUI:Yes"))
        p.add(doc.button(cancel_name, (410, 304, 550, 340), "GUI:No"))
    return doc


def build_replay_menu() -> WndDocument:
    doc = WndDocument("ReplayMenu.wnd", init_cb="ReplayMenuInit", update_cb="ReplayMenuUpdate", shutdown_cb="ReplayMenuShutdown")
    root = doc.add_root(doc.panel("ParentReplayMenu", (60, 48, 740, 552), color=THEME_BG, border=THEME_AMBER, sys_cb="ReplayMenuSystem", inp_cb="ReplayMenuInput"))
    gp = root.add(doc.panel("GadgetParent", (76, 64, 724, 536), color=THEME_BG_PANEL, border=THEME_BORDER))
    gp.add(doc.label("StaticTextTitle", (92, 74, 480, 104), "GUI:ReplayTitle", font_size=16, font_bold=1, text_color=THEME_AMBER_HI))
    gp.add(doc.listbox("ListboxReplayFiles", (92, 114, 520, 476)))
    gp.add(doc.button("ButtonLoadReplay", (540, 118, 708, 156), "GUI:LoadReplay"))
    gp.add(doc.button("ButtonCopyReplay", (540, 168, 708, 206), "GUI:CopyReplay"))
    gp.add(doc.button("ButtonDeleteReplay", (540, 218, 708, 256), "GUI:DeleteReplay"))
    gp.add(doc.button("ButtonBack", (540, 434, 708, 472), "GUI:Back"))
    return doc


def build_popup_replay() -> WndDocument:
    doc = WndDocument("PopupReplay.wnd", init_cb="PopupReplayInit", update_cb="PopupReplayUpdate", shutdown_cb="PopupReplayShutdown")
    root = doc.add_root(doc.panel("PopupReplayMenu", (180, 120, 620, 480), color=THEME_BG, border=THEME_AMBER, sys_cb="PopupReplaySystem", inp_cb="PopupReplayInput"))
    root.add(doc.listbox("ListboxGames", (200, 140, 600, 340)))
    root.add(doc.text_entry("TextEntryReplayName", (200, 352, 600, 382), maxlen=48))
    mf = root.add(doc.panel("MenuButtonFrame", (200, 396, 600, 460), color=THEME_BG_PANEL, border=THEME_BORDER))
    mf.add(doc.button("ButtonSave", (218, 410, 382, 446), "GUI:Save"))
    mf.add(doc.button("ButtonBack", (418, 410, 582, 446), "GUI:Back"))
    root.add(doc.label("PopupReplaySaved", (240, 310, 560, 340), "GUI:SaveComplete", centered=True, status="ENABLED+HIDDEN"))
    return doc


def build_single_player_map_select() -> WndDocument:
    doc = WndDocument("MapSelectMenu.wnd", init_cb="MapSelectMenuInit", update_cb="MapSelectMenuUpdate", shutdown_cb="MapSelectMenuShutdown")
    root = doc.add_root(doc.panel("MapSelectMenuParent", (60, 44, 740, 556), color=THEME_BG, border=THEME_AMBER, sys_cb="MapSelectMenuSystem", inp_cb="MapSelectMenuInput"))
    root.add(doc.radio("RadioButtonSystemMaps", (80, 72, 224, 96), "GUI:SystemMaps", group=1))
    root.add(doc.radio("RadioButtonUserMaps", (232, 72, 376, 96), "GUI:UserMaps", group=1))
    root.add(doc.listbox("ListboxMap", (80, 108, 440, 480)))
    root.add(doc.radio("RadioButtonEasyAI", (470, 120, 680, 148), "GUI:Easy", group=2))
    root.add(doc.radio("RadioButtonMediumAI", (470, 158, 680, 186), "GUI:Medium", group=2))
    root.add(doc.radio("RadioButtonHardAI", (470, 196, 680, 224), "GUI:Hard", group=2))
    root.add(doc.button("ButtonSinglePlayer", (470, 260, 680, 296), "GUI:SinglePlayer"))
    root.add(doc.button("ButtonMultiplayer", (470, 306, 680, 342), "GUI:Multiplayer"))
    root.add(doc.button("ButtonBack", (80, 496, 220, 536), "GUI:Back"))
    root.add(doc.button("ButtonOK", (560, 496, 720, 536), "GUI:OK"))
    return doc


def build_challenge_menu() -> WndDocument:
    doc = WndDocument("ChallengeMenu.wnd", init_cb="ChallengeMenuInit", update_cb="ChallengeMenuUpdate", shutdown_cb="ChallengeMenuShutdown")
    root = doc.add_root(doc.panel("ParentChallengeMenu", (0, 0, 800, 600), color=THEME_BG_SOLID, border=THEME_BG_TRANS, sys_cb="ChallengeMenuSystem", inp_cb="ChallengeMenuInput"))
    root.add(doc.panel("MainBackdrop", (0, 0, 800, 600), color=THEME_BG_TRANS, border=THEME_BG_TRANS, status="ENABLED+NOINPUT"))
    gp = root.add(doc.panel("GadgetParent", (24, 24, 776, 576), color=THEME_BG, border=THEME_AMBER))
    gp.add(doc.label("StaticTextTitle", (40, 36, 460, 70), "GUI:ChallengeTitle", font_size=18, font_bold=1, text_color=THEME_AMBER_HI))
    for i in range(12):
        gcol, grow = i % 4, i // 4
        gx = 24 + gcol * 132
        gy = 104 + grow * 136
        gp.add(doc.checkbox(f"GeneralPosition{i}", (gx, gy, gx + 128, gy + 128), status="ENABLED+IMAGE+HIDDEN"))
    bio = gp.add(doc.panel("GeneralsBioParent", (430, 80, 760, 480), color=THEME_BG_PANEL, border=THEME_BORDER))
    bio.add(doc.panel("BioPortrait", (448, 96, 576, 224), color=THEME_BG_SOLID, border=THEME_AMBER))
    bio.add(doc.label("BioNameEntry", (448, 244, 744, 272), "GUI:Title", font_size=12, font_bold=1))
    bio.add(doc.label("BioDOBEntry", (448, 282, 744, 308), "", font_size=9))
    bio.add(doc.label("BioBirthplaceEntry", (448, 316, 744, 342), "", font_size=9))
    bio.add(doc.label("BioStrategyEntry", (448, 356, 744, 452), "GUI:Subtitle", font_size=9))
    gp.add(doc.button("ButtonBack", (40, 512, 180, 550), "GUI:Back"))
    gp.add(doc.button("ButtonPlay", (616, 512, 760, 550), "GUI:Play"))
    return doc


def build_single_player_menu() -> WndDocument:
    doc = WndDocument("SinglePlayerMenu.wnd", init_cb="SinglePlayerMenuInit", update_cb="SinglePlayerMenuUpdate", shutdown_cb="SinglePlayerMenuShutdown")
    root = doc.add_root(doc.panel("SinglePlayerMenuParent", (240, 160, 560, 440), color=THEME_BG, border=THEME_AMBER, sys_cb="SinglePlayerMenuSystem", inp_cb="SinglePlayerMenuInput"))
    root.add(doc.button("ButtonNew", (276, 200, 524, 240), "GUI:NewGame"))
    root.add(doc.button("ButtonLoad", (276, 256, 524, 296), "GUI:LoadGame"))
    root.add(doc.button("ButtonBack", (276, 356, 524, 396), "GUI:Back"))
    return doc


def build_difficulty_select() -> WndDocument:
    doc = WndDocument("DifficultySelect.wnd", init_cb="DifficultySelectInit")
    root = doc.add_root(doc.panel("DifficultySelectParent", (240, 160, 560, 440), color=THEME_BG, border=THEME_AMBER, inp_cb="DifficultySelectInput"))
    root.add(doc.label("StaticTextTitle", (256, 176, 544, 208), "GUI:DifficultyTitle", centered=True, font_size=14, font_bold=1, text_color=THEME_AMBER_HI))
    root.add(doc.radio("RadioButtonEasy", (280, 224, 520, 254), "GUI:Easy", group=1))
    root.add(doc.radio("RadioButtonMedium", (280, 262, 520, 292), "GUI:Medium", group=1))
    root.add(doc.radio("RadioButtonHard", (280, 300, 520, 330), "GUI:Hard", group=1))
    root.add(doc.button("ButtonOk", (264, 376, 388, 412), "GUI:OK"))
    root.add(doc.button("ButtonCancel", (412, 376, 536, 412), "GUI:Cancel"))
    return doc


def build_popup_communicator() -> WndDocument:
    doc = WndDocument("PopupCommunicator.wnd", init_cb="PopupCommunicatorInit", shutdown_cb="PopupCommunicatorShutdown")
    root = doc.add_root(doc.panel("PopupCommunicator", (200, 140, 600, 440), color=THEME_BG, border=THEME_AMBER, sys_cb="PopupCommunicatorSystem", inp_cb="PopupCommunicatorInput"))
    root.add(doc.button("ButtonOk", (340, 386, 460, 422), "GUI:Close"))
    return doc


# ---------------------------------------------------------------------------
# LAN / Network / Connection Windows
# ---------------------------------------------------------------------------

def build_lan_lobby() -> WndDocument:
    doc = WndDocument("LanLobbyMenu.wnd", init_cb="LanLobbyMenuInit", update_cb="LanLobbyMenuUpdate", shutdown_cb="LanLobbyMenuShutdown")
    root = doc.add_root(doc.panel("LanLobbyMenuParent", (0, 0, 800, 600), color=THEME_BG_SOLID, border=THEME_BG_TRANS, sys_cb="LanLobbyMenuSystem", inp_cb="LanLobbyMenuInput"))
    gp = root.add(doc.panel("GadgetParent", (16, 16, 784, 584), color=THEME_BG, border=THEME_AMBER))
    gp.add(doc.label("StaticTextTitle", (30, 26, 420, 56), "GUI:LanLobbyTitle", font_size=16, font_bold=1, text_color=THEME_AMBER_HI))
    gp.add(doc.text_entry("TextEntryPlayerName", (560, 28, 768, 54), maxlen=20))
    gp.add(doc.listbox("ListboxGames", (30, 68, 520, 290)))
    gp.add(doc.listbox("ListboxPlayers", (536, 68, 768, 290)))
    gp.add(doc.label("StaticTextGameInfo", (30, 296, 520, 318), "GUI:GameInfo", font_size=9))
    gp.add(doc.label("StaticToolTip", (536, 296, 768, 318), "", font_size=9))
    gp.add(doc.listbox("ListboxChatWindowLanLobby", (30, 326, 768, 488), autoscroll=1))
    gp.add(doc.text_entry("TextEntryChat", (30, 496, 588, 522), maxlen=128))
    gp.add(doc.button("ButtonEmote", (594, 496, 678, 522), "GUI:Send", font_size=8))
    gp.add(doc.button("ButtonClear", (684, 496, 768, 522), "GUI:Clear", font_size=8))
    gp.add(doc.button("ButtonBack", (30, 534, 160, 570), "GUI:Back"))
    gp.add(doc.button("ButtonDirectConnect", (300, 534, 466, 570), "GUI:DirectConnect"))
    gp.add(doc.button("ButtonHost", (476, 534, 616, 570), "GUI:Host"))
    gp.add(doc.button("ButtonJoin", (626, 534, 768, 570), "GUI:Join"))
    return doc


def build_lan_game_options() -> WndDocument:
    doc = WndDocument("LanGameOptionsMenu.wnd", init_cb="LanGameOptionsMenuInit", update_cb="LanGameOptionsMenuUpdate", shutdown_cb="LanGameOptionsMenuShutdown")
    root = doc.add_root(doc.panel("LanGameOptionsMenuParent", (0, 0, 800, 600), color=THEME_BG_SOLID, border=THEME_BG_TRANS, sys_cb="LanGameOptionsMenuSystem", inp_cb="LanGameOptionsMenuInput"))
    root.add(doc.label("StaticTextTitle", (24, 16, 480, 48), "GUI:LanSetupTitle", font_size=18, font_bold=1, text_color=THEME_AMBER_HI))
    for i in range(8):
        y = 64 + i * 28
        root.add(doc.combobox(f"ComboBoxPlayer{i}", (24, y, 190, y + 24)))
        root.add(doc.combobox(f"ComboBoxColor{i}", (194, y, 244, y + 24)))
        root.add(doc.combobox(f"ComboBoxPlayerTemplate{i}", (248, y, 366, y + 24)))
        root.add(doc.combobox(f"ComboBoxTeam{i}", (370, y, 426, y + 24)))
        root.add(doc.button(
            f"ButtonAccept{i}", (430, y, 474, y + 24), "GUI:Accept",
            status="ENABLED" if i == 0 else "ENABLED+HIDDEN", font_size=8,
        ))
    map_win = root.add(doc.panel("MapWindow", (510, 64, 772, 286), color=(14, 20, 30, 240), border=THEME_AMBER, draw_cb="W3DDrawMapPreview"))
    for i in range(8):
        mx = 524 + (i % 4) * 60
        my = 86 + (i // 4) * 110
        map_win.add(doc.button(f"ButtonMapStartPosition{i}", (mx, my, mx + 24, my + 24), f"NUMBER:{i+1}", font_size=9))
        map_win.add(doc.button(f"ButtonStartPosition{i}", (mx, my, mx + 24, my + 24), f"NUMBER:{i+1}", status="ENABLED+HIDDEN", font_size=9))
    root.add(doc.label("TextEntryMapDisplay", (510, 294, 772, 318), "", centered=True, font_size=10, color=THEME_BG_PANEL, border=THEME_BORDER))
    root.add(doc.button("ButtonSelectMap", (510, 326, 772, 356), "GUI:SelectMap"))
    root.add(doc.combobox("ComboBoxStartingCash", (510, 366, 772, 392)))
    root.add(doc.checkbox("CheckboxLimitSuperweapons", (510, 400, 772, 424), "GUI:LimitSuperweapons"))
    root.add(doc.listbox("ListboxChatWindowLanGame", (24, 304, 492, 488), autoscroll=1))
    root.add(doc.text_entry("TextEntryChat", (24, 496, 404, 522), maxlen=128))
    root.add(doc.button("ButtonEmote", (412, 496, 492, 522), "GUI:Send", font_size=8))
    root.add(doc.button("ButtonBack", (24, 542, 174, 580), "GUI:Back"))
    root.add(doc.button("ButtonStart", (602, 542, 772, 580), "GUI:Start"))
    return doc


def build_direct_connect() -> WndDocument:
    doc = WndDocument("NetworkDirectConnect.wnd", init_cb="NetworkDirectConnectInit", update_cb="NetworkDirectConnectUpdate", shutdown_cb="NetworkDirectConnectShutdown")
    root = doc.add_root(doc.panel("NetworkDirectConnectParent", (160, 120, 640, 460), color=THEME_BG, border=THEME_AMBER, sys_cb="NetworkDirectConnectSystem", inp_cb="NetworkDirectConnectInput"))
    root.add(doc.label("StaticTextTitle", (180, 136, 620, 168), "GUI:DirectConnectTitle", centered=True, font_size=16, font_bold=1, text_color=THEME_AMBER_HI))
    root.add(doc.text_entry("EditPlayerName", (220, 196, 580, 226), maxlen=20))
    root.add(doc.label("StaticLocalIP", (220, 240, 580, 266), "GUI:LocalIP", font_size=10))
    root.add(doc.combobox("ComboboxRemoteIP", (220, 282, 580, 312), editable=1))
    root.add(doc.button("ButtonHost", (220, 336, 386, 372), "GUI:Host"))
    root.add(doc.button("ButtonJoin", (414, 336, 580, 372), "GUI:Join"))
    root.add(doc.button("ButtonBack", (320, 396, 480, 432), "GUI:Back"))
    return doc


def build_game_info_window() -> WndDocument:
    doc = WndDocument("GameInfoWindow.wnd", init_cb="GameInfoWindowInit")
    root = doc.add_root(doc.panel("ParentGameInfo", (240, 140, 560, 440), color=THEME_BG, border=THEME_AMBER, sys_cb="GameInfoWindowSystem"))
    root.add(doc.label("StaticTextGameName", (256, 152, 544, 178), "GUI:GameName", font_size=11, font_bold=1, text_color=THEME_AMBER_HI))
    root.add(doc.label("StaticTextMapName", (256, 180, 544, 204), "GUI:MapName", font_size=10))
    root.add(doc.listbox("ListBoxPlayers", (256, 212, 544, 384)))
    root.add(doc.panel("WinCrates", (256, 394, 286, 424), color=THEME_BG_PANEL, border=THEME_BORDER))
    root.add(doc.panel("WinFreeForAll", (296, 394, 326, 424), color=THEME_BG_PANEL, border=THEME_BORDER))
    root.add(doc.panel("WinSuperWeapons", (336, 394, 366, 424), color=THEME_BG_PANEL, border=THEME_BORDER))
    return doc


def build_disconnect_screen() -> WndDocument:
    doc = WndDocument("DisconnectScreen.wnd")
    root = doc.add_root(doc.panel("DisconnectParent", (100, 60, 700, 540), color=THEME_BG, border=THEME_AMBER, sys_cb="DisconnectControlSystem", inp_cb="DisconnectControlInput"))
    root.add(doc.label("StaticTextTitle", (120, 74, 680, 106), "GUI:DisconnectTitle", centered=True, font_size=15, font_bold=1, text_color=THEME_AMBER_HI))
    root.add(doc.label("StaticPacketRouterTimeoutLabel", (120, 114, 340, 136), "GUI:Timeout", font_size=9))
    root.add(doc.label("StaticPacketRouterTimeout", (346, 114, 460, 136), "60", font_size=9))
    for i in range(1, 8):
        y = 142 + (i - 1) * 26
        root.add(doc.label(f"StaticPlayer{i}Name", (120, y, 320, y + 22), "", font_size=9))
        root.add(doc.label(f"StaticPlayer{i}Timeout", (326, y, 420, y + 22), "", font_size=9))
        root.add(doc.label(f"StaticPlayer{i}Votes", (426, y, 520, y + 22), "", font_size=9))
        root.add(doc.button(f"ButtonKickPlayer{i}", (528, y, 668, y + 22), "GUI:VoteKick", font_size=8))
    root.add(doc.listbox("ListboxTextDisplay", (120, 336, 680, 444), autoscroll=1))
    root.add(doc.text_entry("TextEntry", (120, 452, 540, 480), maxlen=128))
    root.add(doc.button("ButtonQuitGame", (554, 452, 680, 488), "GUI:Quit"))
    return doc


def build_establish_connections() -> WndDocument:
    doc = WndDocument("EstablishConnectionsScreen.wnd")
    root = doc.add_root(doc.panel("EstablishConnectionsParent", (160, 80, 640, 500), color=THEME_BG, border=THEME_AMBER, sys_cb="EstablishConnectionsControlSystem", inp_cb="EstablishConnectionsControlInput"))
    root.add(doc.label("StaticTextTitle", (180, 96, 620, 128), "GUI:EstablishTitle", centered=True, font_size=14, font_bold=1, text_color=THEME_AMBER_HI))
    for i in range(1, 8):
        y = 144 + (i - 1) * 34
        root.add(doc.label(f"StaticPlayer{i}Name", (180, y, 360, y + 26), "", font_size=9))
        root.add(doc.label(f"StaticPlayer{i}Status", (366, y, 494, y + 26), "", font_size=9))
        root.add(doc.button(f"ButtonAccept{i}", (502, y, 616, y + 26), "GUI:AcceptPlayer", font_size=8))
    root.add(doc.button("ButtonQuit", (320, 442, 480, 478), "GUI:Quit"))
    return doc


def build_crc_mismatch() -> WndDocument:
    doc = WndDocument("CRCMismatch.wnd")
    root = doc.add_root(doc.panel("CRCMismatchParent", (190, 190, 610, 410), color=THEME_BG, border=THEME_AMBER))
    root.add(doc.label("StaticTextTitle", (210, 210, 590, 244), "GUI:CRCMismatch", centered=True, font_size=14, font_bold=1, text_color=(245, 96, 72, 255)))
    root.add(doc.label("StaticTextMessage", (210, 256, 590, 336), "GUI:CRCMismatchMsg", centered=True, font_size=10))
    root.add(doc.button("ButtonOk", (340, 354, 460, 388), "GUI:OK"))
    return doc


def build_download_menu() -> WndDocument:
    doc = WndDocument("DownloadMenu.wnd", init_cb="DownloadMenuInit", update_cb="DownloadMenuUpdate", shutdown_cb="DownloadMenuShutdown")
    root = doc.add_root(doc.panel("ParentDownload", (180, 160, 620, 420), color=THEME_BG, border=THEME_AMBER, sys_cb="DownloadMenuSystem", inp_cb="DownloadMenuInput"))
    root.add(doc.label("StaticTextStatus", (200, 180, 600, 210), "GUI:Status", font_size=11, font_bold=1))
    root.add(doc.label("StaticTextFile", (200, 218, 600, 242), "GUI:File", font_size=9))
    root.add(doc.label("StaticTextSize", (200, 248, 390, 272), "GUI:Size", font_size=9))
    root.add(doc.label("StaticTextTime", (410, 248, 600, 272), "GUI:Time", font_size=9))
    root.add(doc.progress_bar("ProgressBarMunkee", (200, 286, 600, 316)))
    root.add(doc.button("ButtonCancel", (340, 352, 460, 388), "GUI:Cancel"))
    return doc


# ---------------------------------------------------------------------------
# Build & Write All Files
# ---------------------------------------------------------------------------

def generate_all(out_dir: Path) -> Dict[str, int]:
    docs = {
        # In-game / root Window/*.wnd
        "Window/ControlBar.wnd": build_control_bar(),
        "Window/ControlBarShortcut.wnd": build_control_bar_shortcut(),
        "Window/GeneralsExpPoints.wnd": build_generals_exp_points(),
        "Window/ControlBarPopupDescription.wnd": build_control_bar_popup_desc(),
        "Window/ReplayControl.wnd": build_replay_control(),
        "Window/IMECandidateWindow.wnd": build_ime_candidate(),
        "Window/IMEStatusWindow.wnd": build_ime_status(),
        "Window/Diplomacy.wnd": build_diplomacy(),
        "Window/InGameChat.wnd": build_ingame_chat(),
        "Window/InGamePopupMessage.wnd": build_ingame_popup_message(),
        "Window/MOTD.wnd": build_motd(),
        # Menus
        "Window/Menus/BlankWindow.wnd": build_blank_window(),
        "Window/Menus/MainMenu.wnd": build_main_menu(),
        "Window/Menus/SkirmishGameOptionsMenu.wnd": build_skirmish_game_options(),
        "Window/Menus/SkirmishMapSelectMenu.wnd": build_map_select_menu(
            "SkirmishMapSelectMenu.wnd",
            "SkrimishMapSelectMenuParent",  # Exact engine typo!
            "SkirmishMapSelectMenuInit", "SkirmishMapSelectMenuUpdate",
            "SkirmishMapSelectMenuShutdown", "SkirmishMapSelectMenuSystem",
            "SkirmishMapSelectMenuInput",
        ),
        "Window/Menus/ShellGameLoadScreen.wnd": build_load_screen("ShellGameLoadScreen.wnd", "ShellGameLoadScreenParent", "shell"),
        "Window/Menus/MultiplayerLoadScreen.wnd": build_load_screen("MultiplayerLoadScreen.wnd", "MultiplayerLoadScreenParent", "mp"),
        "Window/Menus/SinglePlayerLoadScreen.wnd": build_load_screen("SinglePlayerLoadScreen.wnd", "ParentSinglePlayerLoadScreen", "sp"),
        "Window/Menus/ChallengeLoadScreen.wnd": build_load_screen("ChallengeLoadScreen.wnd", "ChallengeLoadScreenParent", "challenge"),
        "Window/Menus/GameSpyLoadScreen.wnd": build_load_screen("GameSpyLoadScreen.wnd", "GameSpyLoadScreenParent", "gs"),
        "Window/Menus/MapTransferScreen.wnd": build_map_transfer_screen(),
        "Window/Menus/MessageBox.wnd": build_message_box("MessageBox.wnd", "MessageBoxSystem"),
        "Window/Menus/QuitMessageBox.wnd": build_message_box("QuitMessageBox.wnd", "QuitMessageBoxSystem"),
        "Window/Menus/QuitMenu.wnd": build_quit_menu(include_saveload=True),
        "Window/Menus/QuitNoSave.wnd": build_quit_menu(include_saveload=False),
        "Window/Menus/OptionsMenu.wnd": build_options_menu(),
        "Window/Menus/KeyboardOptionsMenu.wnd": build_keyboard_options(),
        "Window/Menus/CreditsMenu.wnd": build_credits_menu(),
        "Window/Menus/ScoreScreen.wnd": build_score_screen(),
        "Window/Menus/Victorious.wnd": build_outcome_banner("Victorious.wnd", "GUI:Victorious", (102, 232, 134, 255)),
        "Window/Menus/Defeat.wnd": build_outcome_banner("Defeat.wnd", "GUI:Defeat", (240, 82, 72, 255)),
        "Window/Menus/LocalDefeat.wnd": build_outcome_banner("LocalDefeat.wnd", "GUI:LocalDefeat", (240, 82, 72, 255)),
        "Window/Menus/ObserverQuit.wnd": build_outcome_banner("ObserverQuit.wnd", "GUI:ObserverQuit", THEME_AMBER),
        "Window/Menus/SaveLoad.wnd": build_save_load("SaveLoad.wnd", "SaveLoadMenuFullScreenInit"),
        "Window/Menus/PopupSaveLoad.wnd": build_save_load("PopupSaveLoad.wnd", "SaveLoadMenuInit"),
        "Window/Menus/ReplayMenu.wnd": build_replay_menu(),
        "Window/Menus/PopupReplay.wnd": build_popup_replay(),
        "Window/Menus/MapSelectMenu.wnd": build_single_player_map_select(),
        "Window/Menus/SinglePlayerMenu.wnd": build_single_player_menu(),
        "Window/Menus/ChallengeMenu.wnd": build_challenge_menu(),
        "Window/Menus/DifficultySelect.wnd": build_difficulty_select(),
        "Window/Menus/PopupCommunicator.wnd": build_popup_communicator(),
        # LAN / Network
        "Window/Menus/LanLobbyMenu.wnd": build_lan_lobby(),
        "Window/Menus/LanGameOptionsMenu.wnd": build_lan_game_options(),
        "Window/Menus/LanMapSelectMenu.wnd": build_map_select_menu(
            "LanMapSelectMenu.wnd", "LanMapSelectMenuParent",
            "LanMapSelectMenuInit", "LanMapSelectMenuUpdate",
            "LanMapSelectMenuShutdown", "LanMapSelectMenuSystem",
            "LanMapSelectMenuInput",
        ),
        "Window/Menus/NetworkDirectConnect.wnd": build_direct_connect(),
        "Window/Menus/GameInfoWindow.wnd": build_game_info_window(),
        "Window/Menus/DisconnectScreen.wnd": build_disconnect_screen(),
        "Window/Menus/EstablishConnectionsScreen.wnd": build_establish_connections(),
        "Window/Menus/CRCMismatch.wnd": build_crc_mismatch(),
        "Window/Menus/DownloadMenu.wnd": build_download_menu(),
    }

    total_bytes = 0
    for rel, doc in docs.items():
        _write_doc(out_dir, rel, doc)
        total_bytes += (out_dir / rel).stat().st_size

    return {"files": len(docs), "total_bytes": total_bytes}


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description="Generate LiberatedCommander .wnd UI suite.")
    parser.add_argument("--out-dir", type=Path, required=True, help="Output root directory")
    args = parser.parse_args(argv)
    stats = generate_all(args.out_dir)
    print(f"[gen_wnd] Generated into {args.out_dir}:")
    for k, v in stats.items():
        print(f"  {k}: {v}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
