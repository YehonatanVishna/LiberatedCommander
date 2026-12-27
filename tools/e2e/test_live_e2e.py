#!/usr/bin/env python3
"""Live Flatpak/Proton End-to-End tests for LiberatedCommander.

Drives the real running game via pure Win32 automation (win32_driver.exe),
captures screenshots via spectacle on Wayland, detects crashes + symbolizes
CrashMZ-*.dmp minidumps, and asserts UI/navigation/gameplay state transitions.
"""

from __future__ import annotations

import re
import shutil
import sys
import time
import unittest
from pathlib import Path
from typing import Any, Dict, List, Optional, Set, Tuple

from tools.e2e import game_harness, minidump, wnd_coords

REPO_ROOT = Path(__file__).resolve().parents[2]
TRADEMARK_RE = re.compile(
    r"command\s*(?:&|and)\s*conquer|\bc&c\b|generals|zero\s*hour|electronic\s*arts|\bea\s*games\b",
    re.IGNORECASE,
)


def _format_crashes(crashes: List[Dict[str, Any]]) -> str:
    parts: List[str] = []
    for c in crashes:
        if "error" in c:
            parts.append(f"{c['dump_path']}: error={c['error']}")
        else:
            parts.append(minidump.format_report(c))
    return "\n\n".join(parts)


@unittest.skipUnless(sys.platform.startswith("linux"), "Live Flatpak/Proton tests are Linux-only")
@unittest.skipUnless(shutil.which("flatpak"), "flatpak CLI is not installed")
class TestLiveE2E(unittest.TestCase):
    session: Optional[game_harness.GameSession] = None
    screenshots: List[str] = []
    recorded_crashes: List[Dict[str, Any]] = []
    ini_snapshots: Dict[str, Optional[str]] = {}

    @classmethod
    def setUpClass(cls) -> None:
        game_harness.ensure_driver_built()
        cls.session = game_harness.GameSession(width=1280, height=720)
        cls.session.start(wait_ms=40000, settle_s=5.0)

    @classmethod
    def tearDownClass(cls) -> None:
        if cls.session is not None:
            cls.ini_snapshots["Options.ini"] = cls.session.read_user_ini("Options.ini")
            cls.ini_snapshots["Skirmish.ini"] = cls.session.read_user_ini("Skirmish.ini")
            cls.session.stop(restore_inis=True)
        game_harness.kill_game()

    def _ensure_running(self) -> game_harness.GameSession:
        assert self.session is not None
        if not self.session.is_alive():
            self.session.start(wait_ms=40000, settle_s=5.0)
        return self.session

    def _snap(self, name: str, check_size: bool = True, wait_after_s: float = 2.0) -> Path:
        assert self.session is not None
        p = self.session.screenshot(name, wait_after_s=wait_after_s)
        self.screenshots.append(str(p))
        if check_size:
            cw, ch = self.session.client_size()
            st = game_harness.image_stats(p)
            if st["width"] < cw - 40 or st["height"] < ch - 40:
                err_dlg = self.session.error_dialog()
                self.fail(
                    f"[screenshot {name}] Captured window ({st['width']}x{st['height']}) is smaller than "
                    f"game client ({cw}x{ch}) — likely a modal error dialog (error_dialog={err_dlg!r})!"
                )
        return p

    def _gadget_rect_in_shot(self, shot: Path, wnd_rel: str, gadget: str) -> Tuple[int, int, int, int]:
        assert self.session is not None
        cw, ch = self.session.client_size()
        rect = wnd_coords.gadget_rect_scaled(wnd_rel, gadget, cw, ch)
        return game_harness.client_rect_to_screenshot_rect(shot, cw, ch, rect)

    def _wait_battlefield(self, sess: game_harness.GameSession, base: Set[str], timeout: float = 10.0, context: str = "Battlefield load") -> None:
        deadline = time.time() + timeout
        while time.time() < deadline:
            crashes = sess.new_crash_dumps(since=base)
            if crashes:
                self.recorded_crashes.extend(crashes)
                self.fail(f"[{context}] New crash dump(s) detected:\n{_format_crashes(crashes)}")
            if not sess.is_alive():
                self.fail(f"[{context}] Game process died unexpectedly (no new CrashMZ dump)")
            time.sleep(1.2)

    def _assert_healthy(self, since_crashes: Set[str], context: str) -> None:
        assert self.session is not None
        crashes = self.session.new_crash_dumps(since=since_crashes)
        if crashes:
            self.recorded_crashes.extend(crashes)
            self.fail(f"[{context}] New crash dump(s) detected:\n{_format_crashes(crashes)}")
        err_dlg = self.session.error_dialog()
        if err_dlg:
            self.fail(f"[{context}] Error modal dialog detected: {err_dlg!r}")
        self.assertTrue(self.session.is_alive(), f"[{context}] Game process died unexpectedly (no new CrashMZ dump)")

    def _reset_to_main_menu(self) -> game_harness.GameSession:
        assert self.session is not None
        self.session.stop(restore_inis=False)
        self.session.start(wait_ms=40000, settle_s=5.0)
        return self.session

    def test_01_launch_main_menu_and_window_title(self) -> None:
        sess = self._ensure_running()
        base = sess.snapshot_crashes()
        st = sess.status()
        self.assertIsNotNone(st, "Game window status returned None")
        assert st is not None
        title = st.get("title", "")
        self.assertIn("LiberatedCommander", title, f"Unexpected window title: {title!r}")
        self.assertNotRegex(title, TRADEMARK_RE, f"Trademark leaked in window title: {title!r}")
        cw, ch = st["client_w"], st["client_h"]
        self.assertGreaterEqual(cw, 1000, f"Unexpected client width: {cw}")
        self.assertGreaterEqual(ch, 600, f"Unexpected client height: {ch}")

        shot = self._snap("01_main_menu")
        stats = game_harness.image_stats(shot)
        self.assertGreater(stats["non_black_ratio"], 0.4, f"Main menu looks mostly black: {stats}")
        self.assertGreater(stats["std_luma"], 15.0, f"Main menu looks flat/blank: {stats}")
        self._assert_healthy(base, "test_01_launch_main_menu")

    def test_02_main_menu_submenus_and_hover_stability(self) -> None:
        sess = self._ensure_running()
        base = sess.snapshot_crashes()
        before = self._snap("02_before")

        # Click Single Player
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonSinglePlayer", settle=1.0)
        self._assert_healthy(base, "after ButtonSinglePlayer")
        sp_shot = self._snap("02_singleplayer")
        diff_sp = game_harness.image_diff_ratio(before, sp_shot)
        self.assertGreater(diff_sp, 0.02, f"Single Player submenu did not visually appear (diff={diff_sp:.4f})")

        # Hover Skirmish & USA and ensure submenu stays visible (does not auto-hide!)
        sess.hover_gadget("Menus/MainMenu.wnd", "ButtonSkirmish", settle=0.8)
        hover_shot = self._snap("02_singleplayer_hover_skirmish")
        # Compare left menu panel area (scaled 40..320, 114..466)
        cw, ch = sess.client_size()
        panel_rect = wnd_coords.gadget_rect_scaled("Menus/MainMenu.wnd", "MapBorder", cw, ch)
        hover_diff = game_harness.image_diff_ratio(sp_shot, hover_shot, region=panel_rect)
        self.assertLess(hover_diff, 0.25, f"Single Player panel disappeared on hover (panel_diff={hover_diff:.4f})")
        sess.hover_gadget("Menus/MainMenu.wnd", "ButtonUSA", settle=0.6)
        self._assert_healthy(base, "after hovering USA")

        # Click USA -> Difficulty submenu
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonUSA", settle=1.0)
        self._assert_healthy(base, "after ButtonUSA")
        diff_shot = self._snap("02_difficulty")
        self.assertGreater(game_harness.image_diff_ratio(sp_shot, diff_shot), 0.015, "Difficulty submenu did not appear")

        # Back from Difficulty -> Single Player -> Main Menu
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonDiffBack", settle=0.9)
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonSingleBack", settle=0.9)

        # Multiplayer submenu -> Back
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonMultiplayer", settle=1.0)
        self._assert_healthy(base, "after ButtonMultiplayer")
        mp_shot = self._snap("02_multiplayer")
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonMultiBack", settle=0.9)

        # Load/Replay submenu -> Back
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonLoadReplay", settle=1.0)
        self._assert_healthy(base, "after ButtonLoadReplay")
        lr_shot = self._snap("02_loadreplay")
        self.assertGreater(game_harness.image_diff_ratio(mp_shot, lr_shot), 0.005, "Load/Replay submenu looks identical to MP")
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonLoadReplayBack", settle=0.9)

        self._assert_healthy(base, "test_02_main_menu_submenus")

    def test_03_options_and_hotkeys_menus(self) -> None:
        sess = self._reset_to_main_menu()
        base = sess.snapshot_crashes()
        main_shot = self._snap("03_before_options", wait_after_s=0.5)

        sess.click_gadget("Menus/MainMenu.wnd", "ButtonOptions", settle=1.2)
        self._assert_healthy(base, "after ButtonOptions")
        opt_shot = self._snap("03_options", wait_after_s=0.5)
        self.assertGreater(game_harness.image_diff_ratio(main_shot, opt_shot), 0.15, "Options menu did not open")

        # Toggle a visible options checkbox and verify visual state changes
        box_rect = self._gadget_rect_in_shot(opt_shot, "Menus/OptionsMenu.wnd", "Check2DShadows")
        sess.click_gadget("Menus/OptionsMenu.wnd", "Check2DShadows", settle=0.5)
        sess.hover_xy(10, 10, settle=0.3)
        toggled_shot = self._snap("03_options_toggled", wait_after_s=0.5)
        box_diff = game_harness.image_diff_ratio(opt_shot, toggled_shot, region=box_rect, step=1)
        self.assertGreater(box_diff, 0.002, f"Options checkbox did not toggle visually (diff={box_diff:.4f})")

        # Open Keyboard Options / Hotkeys
        sess.click_gadget("Menus/OptionsMenu.wnd", "ButtonKeyboardOptions", settle=1.2)
        self._assert_healthy(base, "after ButtonKeyboardOptions")
        hk_shot = self._snap("03_hotkeys", wait_after_s=0.5)
        self.assertGreater(game_harness.image_diff_ratio(opt_shot, hk_shot), 0.05, "Hotkeys menu did not open")

        # Select first command row and confirm description/hotkey readout updates
        cw, ch = sess.client_size()
        lx0, ly0, lx1, _ly1 = wnd_coords.gadget_rect_scaled("Menus/KeyboardOptionsMenu.wnd", "ListBoxCommandList", cw, ch)
        r_desc = self._gadget_rect_in_shot(hk_shot, "Menus/KeyboardOptionsMenu.wnd", "StaticTextDescription")
        r_key = self._gadget_rect_in_shot(hk_shot, "Menus/KeyboardOptionsMenu.wnd", "StaticTextCurrentHotkey")
        readout_rect = (min(r_desc[0], r_key[0]), min(r_desc[1], r_key[1]), max(r_desc[2], r_key[2]), max(r_desc[3], r_key[3]))
        sess.click_xy((lx0 + lx1) // 2, ly0 + 22, settle=0.8)
        hk_sel_shot = self._snap("03_hotkeys_selected", wait_after_s=0.5)
        self.assertGreater(
            game_harness.image_diff_ratio(hk_shot, hk_sel_shot, region=readout_rect, step=1),
            0.01,
            "Selecting a hotkey command did not populate description/current-key readout",
        )

        # Back to Options, then Accept (writes Options.ini)
        sess.click_gadget("Menus/KeyboardOptionsMenu.wnd", "ButtonBack", settle=1.0)
        self._assert_healthy(base, "after KeyboardOptions Back")
        sess.click_gadget("Menus/OptionsMenu.wnd", "ButtonAccept", settle=1.2)
        self._assert_healthy(base, "after Options Accept")
        self._snap("03_after_options_accept", wait_after_s=0.5)

        opt_ini = sess.read_user_ini("Options.ini")
        self.assertIsNotNone(opt_ini, "Options.ini missing after clicking Accept")

    def test_04a_credits_menu(self) -> None:
        sess = self._reset_to_main_menu()
        base = sess.snapshot_crashes()
        main_shot = self._snap("04a_main")

        sess.click_gadget("Menus/MainMenu.wnd", "ButtonCredits", settle=1.5)
        self._assert_healthy(base, "after ButtonCredits")
        cred_shot = self._snap("04a_credits")
        self.assertGreater(game_harness.image_diff_ratio(main_shot, cred_shot), 0.15, "Credits menu did not open")
        sess.click_gadget("Menus/CreditsMenu.wnd", "ButtonBack", settle=1.0)
        self._assert_healthy(base, "after Credits Back")

    def test_04b_replay_menu(self) -> None:
        sess = self._reset_to_main_menu()
        base = sess.snapshot_crashes()
        main_shot = self._snap("04b_main")

        sess.click_gadget("Menus/MainMenu.wnd", "ButtonLoadReplay", settle=1.0)
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonReplay", settle=1.5)
        self._assert_healthy(base, "after ButtonReplay")
        rep_shot = self._snap("04b_replay_menu")
        self.assertGreater(game_harness.image_diff_ratio(main_shot, rep_shot), 0.05, "Replay menu did not open")
        sess.click_gadget("Menus/ReplayMenu.wnd", "ButtonBack", settle=1.0)
        self._assert_healthy(base, "after Replay Back")

    def test_04c_load_game_menu(self) -> None:
        sess = self._reset_to_main_menu()
        base = sess.snapshot_crashes()
        main_shot = self._snap("04c_main")

        sess.click_gadget("Menus/MainMenu.wnd", "ButtonLoadReplay", settle=1.0)
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonLoadGame", settle=1.5)
        self._assert_healthy(base, "after ButtonLoadGame")
        load_shot = self._snap("04c_load_menu")
        self.assertGreater(game_harness.image_diff_ratio(main_shot, load_shot), 0.05, "Load Game menu did not open")
        sess.click_gadget("Menus/SaveLoad.wnd", "ButtonBack", settle=1.0)
        self._assert_healthy(base, "after Load Back")

    def test_05_lan_lobby_host_and_map_select(self) -> None:
        sess = self._reset_to_main_menu()
        base = sess.snapshot_crashes()
        main_shot = self._snap("05_main", wait_after_s=0.5)

        sess.click_gadget("Menus/MainMenu.wnd", "ButtonMultiplayer", settle=1.0)
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonNetwork", settle=1.5)
        self._assert_healthy(base, "after ButtonNetwork")
        lan_shot = self._snap("05_lan_lobby", wait_after_s=0.5)
        self.assertGreater(game_harness.image_diff_ratio(main_shot, lan_shot), 0.15, "LAN Lobby did not open")

        # Host game
        sess.click_gadget("Menus/LanLobbyMenu.wnd", "ButtonHost", settle=1.5)
        self._assert_healthy(base, "after LAN Host")
        host_shot = self._snap("05_lan_game_options", wait_after_s=0.5)
        self.assertGreater(game_harness.image_diff_ratio(lan_shot, host_shot), 0.05, "LAN Game Options did not open")

        # Select Map inside LAN host, choose a row, verify preview updates, confirm OK
        sess.click_gadget("Menus/LanGameOptionsMenu.wnd", "ButtonSelectMap", settle=1.2)
        self._assert_healthy(base, "after LAN SelectMap")
        map_shot = self._snap("05_lan_map_select", wait_after_s=0.5)
        cw, ch = sess.client_size()
        lx0, ly0, lx1, _ly1 = wnd_coords.gadget_rect_scaled("Menus/LanMapSelectMenu.wnd", "ListboxMap", cw, ch)
        row_x = (lx0 + lx1) // 2
        # Click row 2 then row 1: regardless of which row was initially auto-selected,
        # clicking two distinct rows leaves row 1 (Dustbowl Valley) selected deterministically.
        sess.click_xy(row_x, ly0 + 27, settle=0.7)
        mid_shot = self._snap("05_lan_map_row2_clicked", wait_after_s=0.5)
        self.assertGreater(game_harness.image_diff_ratio(map_shot, mid_shot), 0.01, "LAN map list click did not update preview")
        sess.click_xy(row_x, ly0 + 12, settle=0.7)
        preview_shot = self._snap("05_lan_map_preview", wait_after_s=0.5)
        self.assertGreater(game_harness.image_diff_ratio(mid_shot, preview_shot), 0.01, "LAN map row 1 selection did not update preview")
        sess.click_gadget("Menus/LanMapSelectMenu.wnd", "ButtonOK", settle=1.2)
        self._assert_healthy(base, "after LAN Map Select OK")
        after_map = self._snap("05_lan_map_confirmed", wait_after_s=0.5)
        self.assertGreater(game_harness.image_diff_ratio(preview_shot, after_map), 0.1, "LAN Map Select did not close on OK")

        # Toggle a host setting and return to the lobby
        sw_rect = self._gadget_rect_in_shot(after_map, "Menus/LanGameOptionsMenu.wnd", "CheckboxLimitSuperweapons")
        sess.click_gadget("Menus/LanGameOptionsMenu.wnd", "CheckboxLimitSuperweapons", settle=0.5)
        sess.hover_xy(10, 10, settle=0.3)
        sw_shot = self._snap("05_lan_superweapons_toggled", wait_after_s=0.5)
        self.assertGreater(
            game_harness.image_diff_ratio(after_map, sw_shot, region=sw_rect, step=1), 0.002,
            "LAN Limit Superweapons checkbox did not toggle",
        )
        sess.click_gadget("Menus/LanGameOptionsMenu.wnd", "ButtonBack", settle=1.2)
        self._assert_healthy(base, "after LAN Game Options Back")
        back_shot = self._snap("05_lan_back_to_lobby", wait_after_s=0.5)
        self.assertGreater(game_harness.image_diff_ratio(sw_shot, back_shot), 0.1, "Leaving LAN Game Options did not return to lobby")

    def test_06_skirmish_setup_map_select_and_start(self) -> None:
        sess = self._reset_to_main_menu()
        base = sess.snapshot_crashes()
        main_shot = self._snap("06_main", wait_after_s=0.5)

        # Enter Skirmish Setup
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonSinglePlayer", settle=1.0)
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonSkirmish", settle=1.5)
        self._assert_healthy(base, "after ButtonSkirmish")
        sk_shot = self._snap("06_skirmish_setup", wait_after_s=0.5)
        self.assertGreater(game_harness.image_diff_ratio(main_shot, sk_shot), 0.15, "Skirmish setup did not open")

        # Open Map Select
        sess.click_gadget("Menus/SkirmishGameOptionsMenu.wnd", "ButtonSelectMap", settle=1.2)
        self._assert_healthy(base, "after Skirmish ButtonSelectMap")
        ms_shot = self._snap("06_skirmish_map_select", wait_after_s=0.5)
        self.assertGreater(game_harness.image_diff_ratio(sk_shot, ms_shot), 0.03, "Skirmish Map Select did not open")

        # Select Dustbowl Valley deterministically by clicking row 2 then row 1 (two distinct rows).
        cw, ch = sess.client_size()
        lx0, ly0, lx1, _ly1 = wnd_coords.gadget_rect_scaled("Menus/SkirmishMapSelectMenu.wnd", "ListboxMap", cw, ch)
        row_x = (lx0 + lx1) // 2
        sess.click_xy(row_x, ly0 + 27, settle=0.7)
        mid_shot = self._snap("06_skirmish_map_row2_clicked", wait_after_s=0.5)
        self.assertGreater(game_harness.image_diff_ratio(ms_shot, mid_shot), 0.01, "Skirmish map list click did not update preview")
        sess.click_xy(row_x, ly0 + 12, settle=0.7)
        selected_shot = self._snap("06_skirmish_map_selected", wait_after_s=0.5)
        self.assertGreater(
            game_harness.image_diff_ratio(mid_shot, selected_shot), 0.01,
            "Skirmish map row 1 selection did not update preview",
        )
        sess.click_gadget("Menus/SkirmishMapSelectMenu.wnd", "ButtonOK", settle=1.2)
        self._assert_healthy(base, "after Skirmish Map Select OK")
        after_map_shot = self._snap("06_skirmish_after_map", wait_after_s=0.5)
        self.assertGreater(
            game_harness.image_diff_ratio(selected_shot, after_map_shot), 0.1,
            "Skirmish Map Select did not close on OK",
        )

        # Click Start!
        sess.click_gadget("Menus/SkirmishGameOptionsMenu.wnd", "ButtonStart", settle=1.0)
        self._wait_battlefield(sess, base, timeout=10.0, context="Skirmish launch")

        ingame_shot = self._snap("06_skirmish_ingame", wait_after_s=0.5)
        diff_ig = game_harness.image_diff_ratio(sk_shot, ingame_shot)
        self.assertGreater(diff_ig, 0.2, f"Skirmish did not transition to battlefield (diff={diff_ig:.4f})")
        stats = game_harness.image_stats(ingame_shot)
        self.assertGreater(stats["non_black_ratio"], 0.3, f"Skirmish battlefield looks black: {stats}")

        # Ensure the match keeps running (skirmish regression: no immediate Battle Report/VICTORY)
        time.sleep(1.5)
        self._assert_healthy(base, "skirmish initial battlefield")

        # Select HQ and queue a unit (production / money display update)
        cw, ch = sess.client_size()
        sess.click_xy(cw // 2, ch // 2, settle=1.0)
        hq_shot = self._snap("06_skirmish_hq_selected", wait_after_s=0.5)
        sess.click_gadget("ControlBar.wnd", "ButtonCommand01", settle=0.8)
        queued_shot = self._snap("06_skirmish_production_queued", wait_after_s=0.5)
        money_rect = self._gadget_rect_in_shot(hq_shot, "ControlBar.wnd", "MoneyDisplay")
        self.assertGreater(
            game_harness.image_diff_ratio(hq_shot, queued_shot, region=money_rect, step=1), 0.03,
            "Queuing a unit did not update the control bar money display",
        )

        # Select idle construction unit and place a structure
        sess.click_gadget("ControlBar.wnd", "ButtonIdleWorker", settle=1.2)
        dozer_shot = self._snap("06_skirmish_dozer_selected", wait_after_s=0.5)
        self.assertGreater(
            game_harness.image_diff_ratio(hq_shot, dozer_shot), 0.03,
            "Idle Worker button did not select the construction unit / show build commands",
        )
        sess.click_gadget("ControlBar.wnd", "ButtonCommand01", settle=0.8)
        placing_shot = self._snap("06_skirmish_placement_mode", wait_after_s=0.5)

        placed = False
        last_shot = placing_shot
        candidates = [
            (0.59, 0.60), (0.40, 0.42), (0.75, 0.40), (0.50, 0.30),
            (0.70, 0.60), (0.35, 0.55), (0.80, 0.55), (0.25, 0.35),
        ]
        for idx, (fx, fy) in enumerate(candidates):
            sess.click_xy(int(cw * fx), int(ch * fy), settle=0.8)
            time.sleep(2.2)
            cur = self._snap(f"06_skirmish_place_try{idx}", wait_after_s=0.5)
            region = self._gadget_rect_in_shot(cur, "ControlBar.wnd", "MoneyDisplay")
            if game_harness.image_diff_ratio(last_shot, cur, region=region, step=1) > 0.005:
                placed = True
                last_shot = cur
                break
            last_shot = cur
        self.assertTrue(placed, "Failed to place a structure after selecting the build command")
        self._assert_healthy(base, "skirmish construction")

        # Diplomacy popup open / hide
        before_dip = self._snap("06_skirmish_before_diplomacy", wait_after_s=0.5)
        sess.click_gadget("ControlBar.wnd", "PopupCommunicator", settle=1.0)
        dip_shot = self._snap("06_skirmish_diplomacy", wait_after_s=0.5)
        self.assertGreater(game_harness.image_diff_ratio(before_dip, dip_shot), 0.12, "Diplomacy popup did not open")
        sess.click_gadget("Diplomacy.wnd", "ButtonHide", settle=0.9)
        after_dip = self._snap("06_skirmish_diplomacy_hidden", wait_after_s=0.5)
        self.assertLess(game_harness.image_diff_ratio(before_dip, after_dip), 0.08, "Diplomacy popup did not hide")

        # General powers panel open / close
        sess.click_gadget("ControlBar.wnd", "ButtonGeneral", settle=1.0)
        gen_shot = self._snap("06_skirmish_general_powers", wait_after_s=0.5)
        self.assertGreater(game_harness.image_diff_ratio(after_dip, gen_shot), 0.03, "General powers panel did not open")
        sess.click_gadget("GeneralsExpPoints.wnd", "ButtonExit", settle=0.9)
        gen_closed = self._snap("06_skirmish_general_closed", wait_after_s=0.5)
        self.assertLess(game_harness.image_diff_ratio(after_dip, gen_closed), 0.08, "General powers panel did not close")

        # In-game Game Menu (Esc) -> Options / Save-Load / Return
        sess.press_key(game_harness.VK_ESCAPE, settle=1.0)
        quit_shot = self._snap("06_skirmish_quit_menu", wait_after_s=0.5)
        self.assertGreater(game_harness.image_diff_ratio(gen_closed, quit_shot), 0.06, "Escape did not open the in-game Game Menu")

        sess.click_gadget("Menus/QuitMenu.wnd", "ButtonOptions", settle=1.2)
        opt_shot = self._snap("06_skirmish_options", wait_after_s=0.5)
        self.assertGreater(game_harness.image_diff_ratio(quit_shot, opt_shot), 0.15, "In-game Options did not open from Game Menu")
        sess.click_gadget("Menus/OptionsMenu.wnd", "ButtonBack", settle=1.2)
        back_quit = self._snap("06_skirmish_options_back", wait_after_s=0.5)
        self.assertLess(game_harness.image_diff_ratio(quit_shot, back_quit), 0.06, "Options Back did not return to Game Menu")

        sess.click_gadget("Menus/QuitMenu.wnd", "ButtonSaveLoad", settle=1.2)
        sl_shot = self._snap("06_skirmish_saveload", wait_after_s=0.5)
        self.assertGreater(game_harness.image_diff_ratio(back_quit, sl_shot), 0.1, "In-game Save/Load did not open")
        sess.click_gadget("Menus/PopupSaveLoad.wnd", "ButtonBack", settle=1.0)
        sl_back = self._snap("06_skirmish_saveload_back", wait_after_s=0.5)
        self.assertLess(game_harness.image_diff_ratio(back_quit, sl_back), 0.06, "Save/Load Back did not return to Game Menu")

        sess.click_gadget("Menus/QuitMenu.wnd", "ButtonReturn", settle=1.0)
        resumed = self._snap("06_skirmish_resumed", wait_after_s=0.5)
        self.assertLess(game_harness.image_diff_ratio(after_dip, resumed), 0.12, "Return to Game did not resume the battlefield")

        # Verify Skirmish.ini Map line isn't corrupted with newlines
        sk_ini = sess.read_user_ini("Skirmish.ini") or ""
        m_map = re.search(r"^Map\s*=\s*(.+)$", sk_ini, re.MULTILINE)
        if m_map:
            self.assertIn(".map", m_map.group(1).lower(), f"Corrupted Map entry in Skirmish.ini: {sk_ini!r}")

        self._assert_healthy(base, "test_06_skirmish_ingame")

    def test_07_campaign_usa_launch(self) -> None:
        sess = self._reset_to_main_menu()
        base = sess.snapshot_crashes()
        main_shot = self._snap("07_main", wait_after_s=0.5)

        sess.click_gadget("Menus/MainMenu.wnd", "ButtonSinglePlayer", settle=1.0)
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonUSA", settle=1.0)
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonEasy", settle=1.0)
        self._wait_battlefield(sess, base, timeout=8.0, context="USA Campaign launch")

        camp_shot = self._snap("07_campaign_launch", wait_after_s=0.5)
        stats = game_harness.image_stats(camp_shot)
        self.assertGreater(stats["non_black_ratio"], 0.25, f"Campaign screen looks black: {stats}")
        self.assertGreater(game_harness.image_diff_ratio(main_shot, camp_shot), 0.15, "Campaign did not leave Main Menu")
        self._assert_healthy(base, "test_07_campaign_usa_launch")

    def test_07b_campaign_china_and_gla_launch(self) -> None:
        for button, tag in (("ButtonChina", "china"), ("ButtonGLA", "gla")):
            sess = self._reset_to_main_menu()
            base = sess.snapshot_crashes()
            main_shot = self._snap(f"07b_main_{tag}", wait_after_s=0.5)
            sess.click_gadget("Menus/MainMenu.wnd", "ButtonSinglePlayer", settle=0.9)
            sess.click_gadget("Menus/MainMenu.wnd", button, settle=0.9)
            sess.click_gadget("Menus/MainMenu.wnd", "ButtonEasy", settle=1.0)
            self._wait_battlefield(sess, base, timeout=8.0, context=f"{tag} Campaign launch")
            camp_shot = self._snap(f"07b_campaign_{tag}", wait_after_s=0.5)
            stats = game_harness.image_stats(camp_shot)
            self.assertGreater(stats["non_black_ratio"], 0.25, f"{tag} campaign screen looks black: {stats}")
            self.assertGreater(
                game_harness.image_diff_ratio(main_shot, camp_shot), 0.15,
                f"{tag} campaign did not leave Main Menu",
            )
            self._assert_healthy(base, f"test_07b_campaign_{tag}")
            sess.stop(restore_inis=False)
            time.sleep(0.8)

    def test_08_challenge_mode_menu(self) -> None:
        sess = self._reset_to_main_menu()
        base = sess.snapshot_crashes()
        main_shot = self._snap("08_main", wait_after_s=0.5)

        # MainMenu.cpp uses a two-step flow: ButtonChallenge -> Difficulty submenu -> ButtonEasy -> ChallengeMenu.wnd
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonSinglePlayer", settle=1.0)
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonChallenge", settle=1.0)
        self._assert_healthy(base, "after ButtonChallenge (difficulty select)")
        self._snap("08_challenge_difficulty", wait_after_s=0.5)
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonEasy", settle=1.8)
        self._assert_healthy(base, "after Challenge ButtonEasy")
        ch_shot = self._snap("08_challenge_menu", wait_after_s=0.5)
        self.assertGreater(game_harness.image_diff_ratio(main_shot, ch_shot), 0.1, "Challenge menu did not open")

        # Selecting each general must update the bio/portrait panel and reveal Play
        prev = ch_shot
        for idx in (0, 1, 2):
            sess.click_gadget("Menus/ChallengeMenu.wnd", f"GeneralPosition{idx}", settle=1.4)
            sel = self._snap(f"08_challenge_persona_{idx}", wait_after_s=0.5)
            self.assertGreater(
                game_harness.image_diff_ratio(prev, sel), 0.012,
                f"Selecting Challenge persona {idx} did not update bio/medallion UI",
            )
            prev = sel

        # Launch the selected persona (GeneralPosition2 / Desert Insurgents)
        sess.click_gadget("Menus/ChallengeMenu.wnd", "ButtonPlay", settle=1.0)
        self._wait_battlefield(sess, base, timeout=8.0, context="Challenge launch")
        battle = self._snap("08_challenge_battlefield", wait_after_s=0.5)
        stats = game_harness.image_stats(battle)
        self.assertGreater(stats["non_black_ratio"], 0.25, f"Challenge battlefield looks black: {stats}")
        self.assertGreater(game_harness.image_diff_ratio(prev, battle), 0.15, "Challenge did not launch into battlefield")
        self._assert_healthy(base, "test_08_challenge_mode_menu")

    def test_08b_challenge_syndicate_and_insurgents_launch(self) -> None:
        for idx, tag in ((0, "coalition"), (1, "syndicate")):
            sess = self._reset_to_main_menu()
            base = sess.snapshot_crashes()
            sess.click_gadget("Menus/MainMenu.wnd", "ButtonSinglePlayer", settle=0.9)
            sess.click_gadget("Menus/MainMenu.wnd", "ButtonChallenge", settle=0.9)
            sess.click_gadget("Menus/MainMenu.wnd", "ButtonEasy", settle=1.5)
            sess.click_gadget("Menus/ChallengeMenu.wnd", f"GeneralPosition{idx}", settle=1.4)
            sel = self._snap(f"08b_challenge_{tag}_selected", wait_after_s=0.5)
            sess.click_gadget("Menus/ChallengeMenu.wnd", "ButtonPlay", settle=1.0)
            self._wait_battlefield(sess, base, timeout=8.0, context=f"Challenge {tag} launch")
            battle = self._snap(f"08b_challenge_{tag}_battlefield", wait_after_s=0.5)
            stats = game_harness.image_stats(battle)
            self.assertGreater(stats["non_black_ratio"], 0.25, f"Challenge {tag} battlefield looks black: {stats}")
            self.assertGreater(game_harness.image_diff_ratio(sel, battle), 0.15, f"Challenge {tag} did not enter battlefield")
            self._assert_healthy(base, f"test_08b_challenge_{tag}")
            sess.stop(restore_inis=False)
            time.sleep(0.8)

    def test_09_clean_exit(self) -> None:
        sess = self._reset_to_main_menu()
        base = sess.snapshot_crashes()
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonExit", settle=1.0)
        if sess.is_alive():
            self._snap("09_exit_prompt")
            # Confirm quit dialog if shown (MessageBox ButtonYes / ButtonOk)
            try:
                sess.click_gadget("Menus/MessageBox.wnd", "ButtonYes", settle=1.0)
            except Exception:
                pass

        deadline = time.time() + 10.0
        exited = False
        while time.time() < deadline:
            if not sess.is_alive():
                exited = True
                break
            time.sleep(0.5)

        crashes = sess.new_crash_dumps(since=base)
        if crashes:
            self.recorded_crashes.extend(crashes)
            self.fail(f"Clean exit produced crash dump(s):\n{_format_crashes(crashes)}")
        self.assertTrue(exited, "Game did not exit within 10s after clicking Exit (and confirming dialog)")


if __name__ == "__main__":
    unittest.main()
