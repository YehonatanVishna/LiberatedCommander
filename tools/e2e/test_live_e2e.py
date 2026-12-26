#!/usr/bin/env python3
"""Live Flatpak/Proton End-to-End tests for OpenCommand: Vanguard.

Drives the real running game via pure Win32 automation (win32_driver.exe),
captures screenshots via spectacle on Wayland, detects crashes + symbolizes
CrashMZ-*.dmp minidumps, and asserts UI/navigation/gameplay state transitions.
"""

from __future__ import annotations

import re
import time
import unittest
from pathlib import Path
from typing import Any, Dict, List, Optional, Set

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

    def _snap(self, name: str, check_size: bool = True) -> Path:
        assert self.session is not None
        p = self.session.screenshot(name)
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
        self.assertIn("OpenCommand: Vanguard", title, f"Unexpected window title: {title!r}")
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
        main_shot = self._snap("03_before_options")

        sess.click_gadget("Menus/MainMenu.wnd", "ButtonOptions", settle=1.2)
        self._assert_healthy(base, "after ButtonOptions")
        opt_shot = self._snap("03_options")
        self.assertGreater(game_harness.image_diff_ratio(main_shot, opt_shot), 0.15, "Options menu did not open")

        # Open Keyboard Options / Hotkeys
        sess.click_gadget("Menus/OptionsMenu.wnd", "ButtonKeyboardOptions", settle=1.2)
        self._assert_healthy(base, "after ButtonKeyboardOptions")
        hk_shot = self._snap("03_hotkeys")
        self.assertGreater(game_harness.image_diff_ratio(opt_shot, hk_shot), 0.05, "Hotkeys menu did not open")

        # Back to Options, then Accept
        sess.click_gadget("Menus/KeyboardOptionsMenu.wnd", "ButtonBack", settle=1.0)
        self._assert_healthy(base, "after KeyboardOptions Back")
        sess.click_gadget("Menus/OptionsMenu.wnd", "ButtonAccept", settle=1.2)
        self._assert_healthy(base, "after Options Accept")
        self._snap("03_after_options_accept")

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
        main_shot = self._snap("05_main")

        sess.click_gadget("Menus/MainMenu.wnd", "ButtonMultiplayer", settle=1.0)
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonNetwork", settle=1.5)
        self._assert_healthy(base, "after ButtonNetwork")
        lan_shot = self._snap("05_lan_lobby")
        self.assertGreater(game_harness.image_diff_ratio(main_shot, lan_shot), 0.15, "LAN Lobby did not open")

        # Host game
        sess.click_gadget("Menus/LanLobbyMenu.wnd", "ButtonHost", settle=1.5)
        self._assert_healthy(base, "after LAN Host")
        host_shot = self._snap("05_lan_game_options")
        self.assertGreater(game_harness.image_diff_ratio(lan_shot, host_shot), 0.05, "LAN Game Options did not open")

        # Select Map inside LAN host
        sess.click_gadget("Menus/LanGameOptionsMenu.wnd", "ButtonSelectMap", settle=1.2)
        self._assert_healthy(base, "after LAN SelectMap")
        self._snap("05_lan_map_select")

    def test_06_skirmish_setup_map_select_and_start(self) -> None:
        sess = self._reset_to_main_menu()
        base = sess.snapshot_crashes()
        main_shot = self._snap("06_main")

        # Enter Skirmish Setup
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonSinglePlayer", settle=1.0)
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonSkirmish", settle=1.5)
        self._assert_healthy(base, "after ButtonSkirmish")
        sk_shot = self._snap("06_skirmish_setup")
        self.assertGreater(game_harness.image_diff_ratio(main_shot, sk_shot), 0.15, "Skirmish setup did not open")

        # Open Map Select
        sess.click_gadget("Menus/SkirmishGameOptionsMenu.wnd", "ButtonSelectMap", settle=1.2)
        self._assert_healthy(base, "after Skirmish ButtonSelectMap")
        ms_shot = self._snap("06_skirmish_map_select")
        self.assertGreater(game_harness.image_diff_ratio(sk_shot, ms_shot), 0.03, "Skirmish Map Select did not open")

        # Click first row inside ListboxMap and confirm OK
        cw, ch = sess.client_size()
        lx0, ly0, lx1, _ly1 = wnd_coords.gadget_rect_scaled("Menus/SkirmishMapSelectMenu.wnd", "ListboxMap", cw, ch)
        sess.click_xy((lx0 + lx1) // 2, ly0 + 22, settle=0.8)
        self._snap("06_skirmish_map_selected")
        sess.click_gadget("Menus/SkirmishMapSelectMenu.wnd", "ButtonOK", settle=1.2)
        self._assert_healthy(base, "after Skirmish Map Select OK")
        self._snap("06_skirmish_after_map")

        # Click Start!
        sess.click_gadget("Menus/SkirmishGameOptionsMenu.wnd", "ButtonStart", settle=1.0)

        # Wait up to 15s watching process liveness and crash dumps
        deadline = time.time() + 15.0
        while time.time() < deadline:
            crashes = sess.new_crash_dumps(since=base)
            if crashes:
                self.recorded_crashes.extend(crashes)
                self.fail(f"Skirmish launch CRASHED:\n{_format_crashes(crashes)}")
            if not sess.is_alive():
                self.fail("Skirmish launch killed the game process (no new CrashMZ dump)")
            time.sleep(1.5)

        ingame_shot = self._snap("06_skirmish_ingame")
        diff_ig = game_harness.image_diff_ratio(sk_shot, ingame_shot)
        self.assertGreater(diff_ig, 0.2, f"Skirmish did not transition to battlefield (diff={diff_ig:.4f})")

        # Exercise in-game controls if we actually loaded in
        sess.press_key(game_harness.VK_H, settle=0.6)
        sess.click_gadget("ControlBar.wnd", "ButtonCommand01", settle=0.6)
        sess.click_gadget("ControlBar.wnd", "ButtonIdleWorker", settle=0.5)
        sess.click_gadget("ControlBar.wnd", "ButtonGeneral", settle=0.6)
        self._snap("06_skirmish_hud_interacted")
        sess.press_key(game_harness.VK_ESCAPE, settle=0.8)
        self._snap("06_skirmish_pause")

        # Verify Skirmish.ini Map line isn't corrupted with newlines
        sk_ini = sess.read_user_ini("Skirmish.ini") or ""
        m_map = re.search(r"^Map\s*=\s*(.+)$", sk_ini, re.MULTILINE)
        if m_map:
            self.assertIn(".map", m_map.group(1).lower(), f"Corrupted Map entry in Skirmish.ini: {sk_ini!r}")

        self._assert_healthy(base, "test_06_skirmish_ingame")

    def test_07_campaign_usa_launch(self) -> None:
        sess = self._reset_to_main_menu()
        base = sess.snapshot_crashes()
        main_shot = self._snap("07_main")

        sess.click_gadget("Menus/MainMenu.wnd", "ButtonSinglePlayer", settle=1.0)
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonUSA", settle=1.0)
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonEasy", settle=1.0)

        deadline = time.time() + 15.0
        while time.time() < deadline:
            crashes = sess.new_crash_dumps(since=base)
            if crashes:
                self.recorded_crashes.extend(crashes)
                self.fail(f"USA Campaign launch CRASHED:\n{_format_crashes(crashes)}")
            if not sess.is_alive():
                self.fail("USA Campaign launch killed the game process (no new CrashMZ dump)")
            time.sleep(1.5)

        camp_shot = self._snap("07_campaign_launch")
        stats = game_harness.image_stats(camp_shot)
        self.assertGreater(stats["non_black_ratio"], 0.25, f"Campaign screen looks black: {stats}")
        self.assertGreater(game_harness.image_diff_ratio(main_shot, camp_shot), 0.15, "Campaign did not leave Main Menu")

    def test_08_challenge_mode_menu(self) -> None:
        sess = self._reset_to_main_menu()
        base = sess.snapshot_crashes()
        main_shot = self._snap("08_main")

        # MainMenu.cpp uses a two-step flow: ButtonChallenge -> Difficulty submenu -> ButtonEasy -> ChallengeMenu.wnd
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonSinglePlayer", settle=1.0)
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonChallenge", settle=1.0)
        self._assert_healthy(base, "after ButtonChallenge (difficulty select)")
        self._snap("08_challenge_difficulty")
        sess.click_gadget("Menus/MainMenu.wnd", "ButtonEasy", settle=1.8)
        self._assert_healthy(base, "after Challenge ButtonEasy")
        ch_shot = self._snap("08_challenge_menu")
        self.assertGreater(game_harness.image_diff_ratio(main_shot, ch_shot), 0.1, "Challenge menu did not open")

        # Attempt clicking Play to see if Challenge mode can launch
        sess.click_gadget("Menus/ChallengeMenu.wnd", "ButtonPlay", settle=2.0)
        self._assert_healthy(base, "after Challenge ButtonPlay")
        self._snap("08_challenge_after_play")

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
