"""Automated GUI & engine-contract regression tests for LiberatedCommander.

Catches bugs like:
  - Nested USER containers swallowing child gadget events (SYSTEMCALLBACK = "[None]")
  - Interactive gadgets missing +MOUSETRACK hover/tracking style
  - Visible panels using no-op GameWinDefaultDraw instead of W3DGameWinDefaultDraw
  - Unregistered FunctionLexicon callbacks in .wnd files
  - C++ menu gadget ID references missing from generated .wnd files
  - Broken or missing WindowTransitions.ini MainMenu dropdown entries
  - Campaign ID mismatches, missing campaign maps, and trademark leaks
"""

from __future__ import annotations

import re
import unittest
from dataclasses import dataclass, field
from pathlib import Path
from typing import Dict, List, Optional, Set, Tuple

REPO_ROOT = Path(__file__).resolve().parents[3]
ASSETS_DIR = REPO_ROOT / "build" / "liberatedcommander_assets"
WINDOW_DIR = ASSETS_DIR / "Window"
INI_DIR = ASSETS_DIR / "Data" / "INI"

INTERACTIVE_TYPES = {
    "PUSHBUTTON",
    "CHECKBOX",
    "RADIOBUTTON",
    "ENTRYFIELD",
    "HORZSLIDER",
    "VERTSLIDER",
    "SCROLLLISTBOX",
    "COMBOBOX",
}

NON_BUTTON_INTERACTIVE_TYPES = {
    "CHECKBOX",
    "RADIOBUTTON",
    "HORZSLIDER",
    "VERTSLIDER",
    "SCROLLLISTBOX",
    "COMBOBOX",
}

MENU_CPP_FILES = [
    "GeneralsMD/Code/GameEngine/Source/GameClient/GUI/GUICallbacks/Menus/MainMenu.cpp",
    "GeneralsMD/Code/GameEngine/Source/GameClient/GUI/GUICallbacks/Menus/SkirmishGameOptionsMenu.cpp",
    "GeneralsMD/Code/GameEngine/Source/GameClient/GUI/GUICallbacks/Menus/SkirmishMapSelectMenu.cpp",
    "GeneralsMD/Code/GameEngine/Source/GameClient/GUI/GUICallbacks/Menus/OptionsMenu.cpp",
    "GeneralsMD/Code/GameEngine/Source/GameClient/GUI/GUICallbacks/Menus/CreditsMenu.cpp",
    "GeneralsMD/Code/GameEngine/Source/GameClient/GUI/GUICallbacks/Menus/LanLobbyMenu.cpp",
    "GeneralsMD/Code/GameEngine/Source/GameClient/GUI/GUICallbacks/Menus/LanGameOptionsMenu.cpp",
    "GeneralsMD/Code/GameEngine/Source/GameClient/GUI/GUICallbacks/Menus/ReplayMenu.cpp",
    "GeneralsMD/Code/GameEngine/Source/GameClient/GUI/GUICallbacks/Menus/QuitMenu.cpp",
    "Core/GameEngine/Source/GameClient/GUI/GUICallbacks/MessageBox.cpp",
]

LEXICON_FILES = [
    "GeneralsMD/Code/GameEngine/Source/Common/System/FunctionLexicon.cpp",
    "Core/GameEngine/Source/Common/System/FunctionLexicon.cpp",
    "Core/GameEngineDevice/Source/W3DDevice/Common/System/W3DFunctionLexicon.cpp",
]


@dataclass
class ParsedWndNode:
    wnd_file: str
    wtype: str = ""
    name: str = ""
    status: str = ""
    style: str = ""
    sys_cb: str = "[None]"
    inp_cb: str = "[None]"
    tip_cb: str = "[None]"
    draw_cb: str = "[None]"
    enabled_draw_data: str = ""
    parent: Optional["ParsedWndNode"] = None
    children: List["ParsedWndNode"] = field(default_factory=list)


def _parse_wnd_tree(path: Path) -> List[ParsedWndNode]:
    """Parse a SAGE .wnd file into parent/child ParsedWndNode trees."""
    roots: List[ParsedWndNode] = []
    stack: List[ParsedWndNode] = []
    in_child_block = False
    current: Optional[ParsedWndNode] = None

    for raw in path.read_text(encoding="utf-8", errors="ignore").splitlines():
        line = raw.strip()
        if not line:
            continue
        if line == "WINDOW":
            node = ParsedWndNode(wnd_file=path.name)
            if stack:
                node.parent = stack[-1]
                stack[-1].children.append(node)
            else:
                roots.append(node)
            stack.append(node)
            current = node
            continue
        if line == "CHILD":
            in_child_block = True
            continue
        if line == "ENDALLCHILDREN":
            in_child_block = False
            continue
        if line == "END":
            if stack:
                stack.pop()
            current = stack[-1] if stack else None
            continue
        if current is None or "=" not in line:
            continue
        key, val = line.split("=", 1)
        key = key.strip().upper()
        val = val.strip().rstrip(";").strip()
        if val.startswith('"') and val.endswith('"') and len(val) >= 2:
            val = val[1:-1]
        if key == "WINDOWTYPE":
            current.wtype = val.upper()
        elif key == "NAME":
            current.name = val
        elif key == "STATUS":
            current.status = val.upper()
        elif key == "STYLE":
            current.style = val.upper()
        elif key == "SYSTEMCALLBACK":
            current.sys_cb = val
        elif key == "INPUTCALLBACK":
            current.inp_cb = val
        elif key == "TOOLTIPCALLBACK":
            current.tip_cb = val
        elif key == "DRAWCALLBACK":
            current.draw_cb = val
        elif key == "ENABLEDDRAWDATA":
            current.enabled_draw_data = val

    return roots


def _walk_nodes(nodes: List[ParsedWndNode]):
    for n in nodes:
        yield n
        yield from _walk_nodes(n.children)


def _has_visible_draw_data(enabled_draw_data: str) -> bool:
    """Return True if any COLOR or BORDERCOLOR entry has alpha > 0."""
    for m in re.finditer(r"(?:BORDER)?COLOR:\s*\d+\s+\d+\s+\d+\s+(\d+)", enabled_draw_data):
        if int(m.group(1)) > 0:
            return True
    return False


def _load_str_table(path: Path) -> Dict[str, str]:
    entries: Dict[str, str] = {}
    lines = path.read_text(encoding="utf-8", errors="ignore").splitlines()
    i = 0
    while i < len(lines):
        s = lines[i].strip()
        if not s or s.startswith("//") or s.startswith(";"):
            i += 1
            continue
        key = s
        i += 1
        vals: List[str] = []
        while i < len(lines):
            t = lines[i].strip()
            i += 1
            if t.upper() == "END":
                break
            m = re.match(r'^"(.*)"$', t)
            if m:
                vals.append(m.group(1))
        entries[key] = vals[0] if vals else ""
    return entries


def _parse_window_transitions(path: Path) -> Dict[str, Tuple[Optional[bool], List[str]]]:
    """Return {group_name: (fire_once, [win_name, ...])}."""
    groups: Dict[str, Tuple[Optional[bool], List[str]]] = {}
    cur_name: Optional[str] = None
    in_window = False
    fire_once: Optional[bool] = None
    wins: List[str] = []
    for raw in path.read_text(encoding="utf-8", errors="ignore").splitlines():
        line = raw.split(";", 1)[0].strip()
        if not line:
            continue
        m = re.match(r"^WindowTransition\s+(\S+)$", line, re.IGNORECASE)
        if m:
            cur_name = m.group(1)
            in_window = False
            fire_once = None
            wins = []
            continue
        if cur_name is None:
            continue
        if line.lower() == "window":
            in_window = True
            continue
        if line.lower() == "end":
            if in_window:
                in_window = False
            else:
                groups[cur_name] = (fire_once, wins)
                cur_name = None
            continue
        if in_window:
            mw = re.match(r"^WinName\s*=\s*(\S+)$", line, re.IGNORECASE)
            if mw:
                wins.append(mw.group(1))
        else:
            mf = re.match(r"^FireOnce\s*=\s*(Yes|No)$", line, re.IGNORECASE)
            if mf:
                fire_once = mf.group(1).lower() == "yes"
    return groups


@unittest.skipUnless(WINDOW_DIR.is_dir(), "build/liberatedcommander_assets not generated yet; run build_all.py first")
class TestGUIContracts(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.wnd_files = sorted(WINDOW_DIR.rglob("*.wnd"))
        cls.wnd_trees: Dict[Path, List[ParsedWndNode]] = {
            p: _parse_wnd_tree(p) for p in cls.wnd_files
        }
        cls.all_gadget_names: Set[str] = set()
        for trees in cls.wnd_trees.values():
            for node in _walk_nodes(trees):
                if node.name:
                    cls.all_gadget_names.add(node.name)

    def test_nested_panels_propagate_events_to_root_system_callback(self) -> None:
        swallowing: List[str] = []
        wrong_forwarder: List[str] = []
        mainmenu_bad: List[str] = []

        for path, trees in self.wnd_trees.items():
            for node in _walk_nodes(trees):
                # Check MainMenu child containers explicitly
                if (
                    path.name == "MainMenu.wnd"
                    and node.parent is not None
                    and node.wtype == "USER"
                    and node.name.startswith("MainMenu.wnd:MapBorder")
                    and node.sys_cb != "PassSelectedButtonsToParentSystem"
                ):
                    mainmenu_bad.append(f"{node.name} has SYSTEMCALLBACK={node.sys_cb!r}")

                if node.wtype not in INTERACTIVE_TYPES:
                    continue

                # Walk immediate parent up to (but not including) root
                anc = node.parent
                while anc is not None and anc.parent is not None:
                    if anc.sys_cb == "[None]":
                        swallowing.append(f"{path.name}: {anc.name} swallows events from {node.name}")
                    elif (
                        node.wtype in NON_BUTTON_INTERACTIVE_TYPES
                        and anc.sys_cb == "PassSelectedButtonsToParentSystem"
                    ):
                        wrong_forwarder.append(
                            f"{path.name}: {anc.name} uses PassSelectedButtonsToParentSystem for non-button {node.wtype} {node.name}"
                        )
                    anc = anc.parent

        self.assertEqual(mainmenu_bad, [], f"MainMenu dropdown containers misconfigured: {mainmenu_bad}")
        self.assertEqual(swallowing, [], f"Nested containers swallowing child events: {swallowing}")
        self.assertEqual(wrong_forwarder, [], f"Containers dropping non-button events: {wrong_forwarder}")

    def test_interactive_gadgets_have_mousetrack_style(self) -> None:
        missing: List[str] = []
        for path, trees in self.wnd_trees.items():
            for node in _walk_nodes(trees):
                if node.wtype in INTERACTIVE_TYPES:
                    flags = {tok.strip() for tok in node.style.split("+") if tok.strip()}
                    if "MOUSETRACK" not in flags:
                        missing.append(f"{path.name}:{node.name} ({node.wtype}, STYLE={node.style})")
        self.assertEqual(missing, [], f"Interactive gadgets missing +MOUSETRACK: {missing}")

    def test_visible_panels_use_real_draw_callback(self) -> None:
        noop_panels: List[str] = []
        for path, trees in self.wnd_trees.items():
            for node in _walk_nodes(trees):
                if node.wtype != "USER":
                    continue
                if node.draw_cb != "GameWinDefaultDraw":
                    continue
                status_flags = {tok.strip() for tok in node.status.split("+") if tok.strip()}
                is_visible = ("IMAGE" in status_flags) or _has_visible_draw_data(node.enabled_draw_data)
                if is_visible:
                    noop_panels.append(f"{path.name}:{node.name} uses no-op GameWinDefaultDraw")
        self.assertEqual(noop_panels, [], f"Visible panels using no-op GameWinDefaultDraw: {noop_panels}")

    def test_all_wnd_callbacks_registered_in_function_lexicon(self) -> None:
        known: Set[str] = {"[None]"}
        for rel in LEXICON_FILES:
            p = REPO_ROOT / rel
            if p.is_file():
                for m in re.finditer(r'"([A-Za-z0-9_]+)"', p.read_text(encoding="utf-8", errors="ignore")):
                    known.add(m.group(1))

        unregistered: List[str] = []
        for path in self.wnd_files:
            txt = path.read_text(encoding="utf-8", errors="ignore")
            for fld in ("SYSTEMCALLBACK", "INPUTCALLBACK", "TOOLTIPCALLBACK", "DRAWCALLBACK"):
                for m in re.finditer(rf'{fld}\s*=\s*"([^"]+)"', txt):
                    if m.group(1) not in known:
                        unregistered.append(f"{path.name}: {fld}={m.group(1)}")
            for fld in ("LAYOUTINIT", "LAYOUTUPDATE", "LAYOUTSHUTDOWN"):
                for m in re.finditer(rf"{fld}\s*=\s*([A-Za-z0-9_\[\]]+);", txt):
                    if m.group(1) not in known:
                        unregistered.append(f"{path.name}: {fld}={m.group(1)}")

        self.assertEqual(unregistered, [], f"Unregistered FunctionLexicon callbacks: {unregistered}")

    def test_cpp_menu_gadget_ids_exist_in_wnd_files(self) -> None:
        missing: List[str] = []
        for rel in MENU_CPP_FILES:
            p = REPO_ROOT / rel
            if not p.is_file():
                continue
            txt = p.read_text(encoding="utf-8", errors="ignore")
            refs = sorted(set(re.findall(r'"([A-Za-z0-9_]+\.wnd:[A-Za-z0-9_]+)"', txt)))
            for ref in refs:
                if ref not in self.all_gadget_names:
                    missing.append(f"{p.name}: {ref}")
        self.assertEqual(missing, [], f"C++ menu gadget IDs missing from .wnd files: {missing}")

    def test_window_transitions_valid_and_cover_mainmenu_dropdowns(self) -> None:
        groups = _parse_window_transitions(INI_DIR / "WindowTransitions.ini")
        bad_wins: List[str] = []
        for gname, (_fire_once, wins) in groups.items():
            for w in wins:
                if w not in self.all_gadget_names:
                    bad_wins.append(f"{gname} -> {w}")
        self.assertEqual(bad_wins, [], f"WindowTransitions reference missing windows: {bad_wins}")

        required_mainmenu = {
            "MainMenuDefaultMenu": "MainMenu.wnd:MapBorder2",
            "MainMenuDefaultMenuBack": "MainMenu.wnd:MapBorder2",
            "MainMenuDefaultMenuLogoFade": "MainMenu.wnd:MapBorder2",
            "MainMenuSinglePlayerMenu": "MainMenu.wnd:MapBorder",
            "MainMenuSinglePlayerMenuBack": "MainMenu.wnd:MapBorder",
            "MainMenuSinglePlayerMenuBackSkirmish": "MainMenu.wnd:MapBorder",
            "MainMenuSinglePlayerMenuBackUS": "MainMenu.wnd:MapBorder",
            "MainMenuSinglePlayerMenuBackChina": "MainMenu.wnd:MapBorder",
            "MainMenuSinglePlayerMenuBackGLA": "MainMenu.wnd:MapBorder",
            "MainMenuSinglePlayerMenuBackTraining": "MainMenu.wnd:MapBorder",
            "MainMenuSinglePlayerUSAMenuFromDiff": "MainMenu.wnd:MapBorder",
            "MainMenuSinglePlayerChinaMenuFromDiff": "MainMenu.wnd:MapBorder",
            "MainMenuSinglePlayerGLAMenuFromDiff": "MainMenu.wnd:MapBorder",
            "MainMenuSinglePlayerTrainingMenuFromDiff": "MainMenu.wnd:MapBorder",
            "MainMenuMultiPlayerMenu": "MainMenu.wnd:MapBorder1",
            "MainMenuMultiPlayerMenuReverse": "MainMenu.wnd:MapBorder1",
            "MainMenuMultiPlayerMenuTransitionToNext": "MainMenu.wnd:MapBorder1",
            "MainMenuLoadReplayMenu": "MainMenu.wnd:MapBorder3",
            "MainMenuLoadReplayMenuBack": "MainMenu.wnd:MapBorder3",
            "MainMenuLoadReplayMenuBackTransition": "MainMenu.wnd:MapBorder3",
            "MainMenuDifficultyMenuBack": "MainMenu.wnd:MapBorder4",
            "MainMenuDifficultyMenuUS": "MainMenu.wnd:MapBorder4",
            "MainMenuDifficultyMenuUSBack": "MainMenu.wnd:MapBorder4",
            "MainMenuDifficultyMenuChina": "MainMenu.wnd:MapBorder4",
            "MainMenuDifficultyMenuChinaBack": "MainMenu.wnd:MapBorder4",
            "MainMenuDifficultyMenuGLA": "MainMenu.wnd:MapBorder4",
            "MainMenuDifficultyMenuGLABack": "MainMenu.wnd:MapBorder4",
            "MainMenuDifficultyMenuTraining": "MainMenu.wnd:MapBorder4",
            "MainMenuDifficultyMenuTrainingBack": "MainMenu.wnd:MapBorder4",
        }
        problems: List[str] = []
        for gname, expected_win in required_mainmenu.items():
            if gname not in groups:
                problems.append(f"Missing transition group {gname}")
                continue
            fire_once, wins = groups[gname]
            if fire_once is not True:
                problems.append(f"{gname}: expected FireOnce = Yes, got {fire_once}")
            if expected_win not in wins:
                problems.append(f"{gname}: expected window {expected_win}, got {wins}")
        self.assertEqual(problems, [], f"MainMenu transition problems: {problems}")

    def test_mainmenu_transition_state_machine(self) -> None:
        """Simulate GameWindowTransitionsHandler + FlashTransition against MainMenu.cpp flows."""
        raw_groups = _parse_window_transitions(INI_DIR / "WindowTransitions.ini")
        visible: Dict[str, bool] = {
            "MainMenu.wnd:MapBorder": False,
            "MainMenu.wnd:MapBorder1": False,
            "MainMenu.wnd:MapBorder2": True,
            "MainMenu.wnd:MapBorder3": False,
            "MainMenu.wnd:MapBorder4": False,
        }

        class SimGroup:
            def __init__(self, name: str, fire_once: bool, wins: List[str]) -> None:
                self.name = name
                self.fire_once = fire_once
                self.wins = wins
                self.frame = 0.0
                self.dir = 1
                self.finished = False
                self.forward = True

            def _apply(self, f: int) -> None:
                if f == 0:
                    if not self.forward:
                        for w in self.wins:
                            if w in visible:
                                visible[w] = False
                        self.finished = True
                elif f in (1, 2, 3):
                    for w in self.wins:
                        if w in visible:
                            visible[w] = False
                elif f in (4, 5, 6, 7):
                    for w in self.wins:
                        if w in visible:
                            visible[w] = True
                elif f == 8:
                    if self.forward:
                        for w in self.wins:
                            if w in visible:
                                visible[w] = True
                        self.finished = True

            def init(self) -> None:
                self.frame = 0.0
                self.dir = 1
                self.forward = False
                self._apply(0)
                self.finished = False
                self.forward = True

            def skip(self) -> None:
                self._apply(8)

            def reverse(self) -> None:
                self.dir = -1
                self.finished = False
                self.forward = False
                self.frame = 8.0

            def is_finished(self) -> bool:
                return self.finished if self.wins else True

            def update(self) -> None:
                prev_f = int(self.frame)
                self.frame += self.dir * 0.5  # 60 FPS (BaseFps=30)
                new_f = int(self.frame)
                if new_f == prev_f:
                    return
                step = 1 if new_f > prev_f else -1
                for f in range(prev_f + step, new_f + step, step):
                    if 0 <= f <= 8:
                        self._apply(f)
                    if self.is_finished():
                        break

        groups = {
            name: SimGroup(name, bool(fo), list(wins))
            for name, (fo, wins) in raw_groups.items()
        }

        class SimHandler:
            def __init__(self) -> None:
                self.cur: Optional[SimGroup] = None
                self.pending: Optional[SimGroup] = None

            def set_group(self, name: str) -> None:
                g = groups.get(name)
                if self.cur is not None:
                    if not self.cur.fire_once and self.cur.dir >= 0:
                        self.cur.reverse()
                    self.pending = g
                    if self.pending is not None:
                        self.pending.init()
                    return
                self.cur = g
                if self.cur is not None:
                    self.cur.init()

            def reverse(self, name: str) -> None:
                g = groups.get(name)
                if g is None:
                    return
                if self.cur is g:
                    self.cur.reverse()
                    return
                if self.pending is g:
                    self.pending = None
                    return
                if self.cur is not None:
                    self.cur.skip()
                if self.pending is not None:
                    self.pending.skip()
                self.cur = g
                self.cur.init()
                self.cur.skip()
                self.cur.reverse()
                self.pending = None

            def remove(self, name: str) -> None:
                g = groups.get(name)
                if g is None:
                    return
                if self.pending is g:
                    self.pending = None
                if self.cur is g:
                    self.cur.skip()
                    self.cur = self.pending
                    self.pending = None

            def is_finished(self) -> bool:
                return self.cur.is_finished() if self.cur is not None else True

            def step_to_idle(self, max_frames: int = 200) -> None:
                for _ in range(max_frames):
                    if self.cur is not None and not self.cur.is_finished():
                        self.cur.update()
                    if self.cur is not None and self.cur.is_finished() and self.cur.fire_once:
                        self.cur = None
                    if self.cur is not None and self.pending is not None and self.cur.is_finished():
                        self.cur = self.pending
                        self.pending = None
                    if self.cur is None and self.pending is not None:
                        self.cur = self.pending
                        self.pending = None
                    if self.cur is not None and self.cur.is_finished() and self.cur.dir < 0:
                        self.cur = None
                    if self.cur is None and self.pending is None:
                        return
                # Allow non-fire-once groups to remain idle when finished
                if not self.is_finished() or self.pending is not None:
                    raise AssertionError("Transition handler did not finish within frame budget")

        def only_visible(*expected: str) -> None:
            actual = sorted(k for k, v in visible.items() if v)
            self.assertEqual(actual, sorted(expected))

        h = SimHandler()

        # Click Single Player
        visible["MainMenu.wnd:MapBorder"] = True
        h.remove("MainMenuDefaultMenu")
        h.reverse("MainMenuDefaultMenuBack")
        h.set_group("MainMenuSinglePlayerMenu")
        h.step_to_idle()
        only_visible("MainMenu.wnd:MapBorder")

        # Hover Skirmish (this caught FireOnce = No immediately hiding MapBorder!)
        h.set_group("MainMenuFactionSkirmish")
        h.step_to_idle()
        only_visible("MainMenu.wnd:MapBorder")

        # Leave Skirmish
        h.reverse("MainMenuFactionSkirmish")
        h.step_to_idle()
        only_visible("MainMenu.wnd:MapBorder")

        # Click USA -> Difficulty submenu
        h.reverse("MainMenuSinglePlayerMenuBackUS")
        h.set_group("MainMenuDifficultyMenuUS")
        h.step_to_idle()
        only_visible("MainMenu.wnd:MapBorder4")

        # Click DiffBack -> Single Player submenu
        h.reverse("MainMenuDifficultyMenuUSBack")
        h.set_group("MainMenuSinglePlayerUSAMenuFromDiff")
        h.step_to_idle()
        only_visible("MainMenu.wnd:MapBorder")

        # Click SingleBack -> Main Menu
        visible["MainMenu.wnd:MapBorder2"] = True
        h.remove("MainMenuSinglePlayerMenu")
        h.reverse("MainMenuSinglePlayerMenuBack")
        h.set_group("MainMenuDefaultMenu")
        h.step_to_idle()
        only_visible("MainMenu.wnd:MapBorder2")

        # Click Multiplayer -> MultiBack
        visible["MainMenu.wnd:MapBorder1"] = True
        h.remove("MainMenuDefaultMenu")
        h.reverse("MainMenuDefaultMenuBack")
        h.set_group("MainMenuMultiPlayerMenu")
        h.step_to_idle()
        only_visible("MainMenu.wnd:MapBorder1")

        visible["MainMenu.wnd:MapBorder2"] = True
        h.remove("MainMenuMultiPlayerMenu")
        h.reverse("MainMenuMultiPlayerMenuReverse")
        h.set_group("MainMenuDefaultMenu")
        h.step_to_idle()
        only_visible("MainMenu.wnd:MapBorder2")

        # Click Watch Replay -> LoadReplayBack
        visible["MainMenu.wnd:MapBorder3"] = True
        h.remove("MainMenuDefaultMenu")
        h.reverse("MainMenuDefaultMenuBack")
        h.set_group("MainMenuLoadReplayMenu")
        h.step_to_idle()
        only_visible("MainMenu.wnd:MapBorder3")

        visible["MainMenu.wnd:MapBorder2"] = True
        h.remove("MainMenuLoadReplayMenu")
        h.reverse("MainMenuLoadReplayMenuBack")
        h.set_group("MainMenuDefaultMenu")
        h.step_to_idle()
        only_visible("MainMenu.wnd:MapBorder2")

        # Click Single Player -> Skirmish (hides all MapBorders and finishes cleanly)
        visible["MainMenu.wnd:MapBorder"] = True
        h.remove("MainMenuDefaultMenu")
        h.reverse("MainMenuDefaultMenuBack")
        h.set_group("MainMenuSinglePlayerMenu")
        h.step_to_idle()
        only_visible("MainMenu.wnd:MapBorder")

        h.remove("MainMenuFactionSkirmish")
        h.reverse("MainMenuSinglePlayerMenuBackSkirmish")
        h.step_to_idle()
        only_visible()
        self.assertTrue(h.is_finished())

    def test_cpp_menu_strings_exist(self) -> None:
        str_table = _load_str_table(ASSETS_DIR / "Data" / "Generals.str")
        files = list(MENU_CPP_FILES) + ["GeneralsMD/Code/GameEngine/Source/GameNetwork/GUIUtil.cpp"]
        missing: List[str] = []
        for rel in files:
            p = REPO_ROOT / rel
            if not p.is_file():
                continue
            txt = p.read_text(encoding="utf-8", errors="ignore")
            for m in re.finditer(r'TheGameText->fetch\(\s*"([^"]+)"', txt):
                k = m.group(1)
                if not k.endswith(":") and k not in str_table:
                    missing.append(f"{p.name}: {k}")
        for i in range(4):
            k = f"GUI:AntiAliasing{i}"
            if k not in str_table:
                missing.append(f"dynamic: {k}")
        for i in range(5):
            k = f"Team:{i}"
            if k not in str_table:
                missing.append(f"dynamic: {k}")
        mp_ini = (INI_DIR / "Multiplayer.ini").read_text(encoding="utf-8", errors="ignore")
        for m in re.finditer(r"^\s*TooltipName\s*=\s*(\S+)", mp_ini, re.MULTILINE):
            k = m.group(1)
            if k not in str_table:
                missing.append(f"Multiplayer.ini: {k}")
        self.assertEqual(sorted(set(missing)), [], f"Missing C++/INI string keys in Generals.str: {sorted(set(missing))}")

    def test_campaigns_and_trademark_free_strings(self) -> None:
        # Campaign IDs must match MainMenu.cpp ("USA", "China", "GLA")
        camp_txt = (INI_DIR / "Campaign.ini").read_text(encoding="utf-8", errors="ignore")
        campaigns = re.findall(r"^\s*Campaign\s+(\S+)", camp_txt, re.MULTILINE)
        for req in ("USA", "China", "GLA"):
            self.assertIn(req, campaigns, f"Campaign.ini missing required campaign '{req}'")
        missing_maps: List[str] = []
        for m in re.finditer(r"^\s*Map\s*=\s*(\S+)", camp_txt, re.MULTILINE):
            rel = m.group(1).replace("\\", "/")
            if not (ASSETS_DIR / rel).is_file():
                missing_maps.append(rel)
        self.assertEqual(missing_maps, [], f"Campaign.ini references missing maps: {missing_maps}")

        # Generals.str must blank GUI:Command&ConquerGenerals and contain zero trademarks in values
        str_table = _load_str_table(ASSETS_DIR / "Data" / "Generals.str")
        self.assertIn("GUI:Command&ConquerGenerals", str_table)
        self.assertEqual(str_table["GUI:Command&ConquerGenerals"], "")
        tm_pat = re.compile(r"command\s*(?:&|and)\s*conquer|c&c|zero\s*hour|electronic\s*arts|ea\s*games", re.IGNORECASE)
        bad_strs = [f"{k}={v!r}" for k, v in str_table.items() if tm_pat.search(v)]
        self.assertEqual(bad_strs, [], f"Trademark strings found in Generals.str: {bad_strs}")

        # Window title C++ fallbacks and Core/CMakeLists.txt PRODUCT_NAME
        core_cmake = (REPO_ROOT / "Core" / "CMakeLists.txt").read_text(encoding="utf-8", errors="ignore")
        self.assertNotRegex(core_cmake, re.compile(r"Command\s*(?:&|and)\s*Conquer|Generals\s+Zero\s+Hour|C&C", re.IGNORECASE))

        ge_cpp = (REPO_ROOT / "GeneralsMD" / "Code" / "GameEngine" / "Source" / "Common" / "GameEngine.cpp").read_text(
            encoding="utf-8", errors="ignore"
        )
        m_fn = re.search(r"static void updateWindowTitle\(\)\s*\{(.*?)\n\}", ge_cpp, re.DOTALL)
        self.assertIsNotNone(m_fn, "updateWindowTitle() not found in GameEngine.cpp")
        self.assertNotRegex(
            m_fn.group(1),
            re.compile(r"Command\s+and\s+Conquer|Generals\s+Zero\s+Hour", re.IGNORECASE),
            "updateWindowTitle() still contains trademark fallback text",
        )


if __name__ == "__main__":
    unittest.main()
