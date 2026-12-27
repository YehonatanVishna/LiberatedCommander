#!/usr/bin/env python3
"""Offline static End-to-End engine-contract tests for LiberatedCommander.

Validates real engine parsing & runtime contracts across generated maps,
MapCache.ini, .wnd layouts, C++ GUI callbacks/types, W3D geometry/animations,
INI cross-references, audio bindings, campaigns, Challenge Mode, SCB scripts,
and the installed Flatpak bundle.
"""

from __future__ import annotations

import os
import re
import shutil
import struct
import subprocess
import sys
import unittest
from pathlib import Path
from typing import Dict, List, Set, Tuple

from tools.asset_gen.formats.datachunk import DataChunkReader
from tools.asset_gen.formats.map_writer import calc_map_crc
from tools.asset_gen.formats.scb_writer import read_scb
from tools.asset_gen.formats.w3d_writer import (
    W3D_CHUNK_ANIMATION,
    W3D_CHUNK_ANIMATION_CHANNEL,
    W3D_CHUNK_ANIMATION_HEADER,
    W3D_CHUNK_BIT_CHANNEL,
    W3D_CHUNK_MESH,
    W3D_CHUNK_MESH_HEADER3,
    parse_w3d_chunks,
)
from tools.e2e import wnd_coords

REPO_ROOT = Path(__file__).resolve().parents[2]
ASSETS_DIR = REPO_ROOT / "build" / "liberatedcommander_assets"
DIST_DIR = REPO_ROOT / "build" / "liberatedcommander_dist"
WINDOW_DIR = ASSETS_DIR / "Window"
INI_DIR = ASSETS_DIR / "Data" / "INI"
MAPS_DIR = ASSETS_DIR / "Maps"
W3D_DIR = ASSETS_DIR / "Art" / "W3D"
EXE_PATH = REPO_ROOT / "build" / "mingw-w64-i686" / "GeneralsMD" / "liberatedcommander.exe"
APP_ID = "io.github.yehonatanvishna.LiberatedCommander"

# Online-only GameSpy/WOL/Buddy screens that are intentionally not shipped offline
ONLINE_ONLY_WNDS = {
    "menus/gamespygameoptionsmenu.wnd",
    "menus/gamespyloginprofile.wnd",
    "menus/gamespyloginquick.wnd",
    "menus/popupbuddylistnotification.wnd",
    "menus/popupladderdetails.wnd",
    "menus/rcbuddiesmenu.wnd",
    "menus/rcbuddyrequestmenu.wnd",
    "menus/rcgamedetailsmenu.wnd",
    "menus/rclocalplayermenu.wnd",
    "menus/rcnonbuddiesmenu.wnd",
    "menus/rcnoprofilemenu.wnd",
    "menus/wolcustomlobby.wnd",
    "menus/wolladderscreen.wnd",
    "menus/wolmapselectmenu.wnd",
    "menus/wolquickmatchmenu.wnd",
    "menus/wolwelcomemenu.wnd",
    "gamespygameoptionsmenu.wnd",
    "wolquickmatchmenu.wnd",
    "wolwelcomemenu.wnd",
    "menus/popupplayerinfo.wnd",
    "popupplayerinfo.wnd",
    "menus/gamespyloadscreen.wnd",
    "menus/wolloginmenu.wnd",
    "controlbarhidden.wnd",
}

ONLINE_CPP_SKIP = (
    "GameSpy",
    "WOL",
    "Buddy",
    "RC",
    "PopupLadder",
    "PopupPlayerInfo",
    "Ladder",
    "WebBrowser",
    "PopupHostGame",
    "PopupJoinGame",
    "PopupLocale",
)


def _strip_comment(line: str) -> str:
    return line.split(";", 1)[0].strip()


def _hex_digit_to_int(ch: str) -> int:
    if "0" <= ch <= "9":
        return ord(ch) - ord("0")
    if "a" <= ch <= "f":
        return ord(ch) - ord("a") + 10
    if "A" <= ch <= "F":
        return ord(ch) - ord("A") + 10
    return 0


def quoted_printable_to_ascii(original: str) -> str:
    """Exact port of GeneralsMD/Code/GameEngine/Source/Common/System/QuotedPrintable.cpp."""
    out: List[int] = []
    i = 0
    n = len(original)
    while i < n and len(out) < 1023:
        ch = original[i]
        if ch == "_":
            if i + 1 >= n:
                break
            val = _hex_digit_to_int(original[i + 1])
            i += 1
            if i + 1 < n:
                val = (val << 4) | _hex_digit_to_int(original[i + 1])
                i += 1
            out.append(val)
        else:
            out.append(ord(ch) & 0xFF)
        i += 1
    return bytes(out).decode("latin-1")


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


def _collect_ini_block_names(paths: List[Path], keyword: str) -> Set[str]:
    names: Set[str] = set()
    pat = re.compile(rf"^\s*{re.escape(keyword)}\s+(\S+)", re.IGNORECASE)
    for p in paths:
        if not p.is_file():
            continue
        for raw in p.read_text(encoding="utf-8", errors="ignore").splitlines():
            line = _strip_comment(raw)
            m = pat.match(line)
            if m:
                names.add(m.group(1).lower())
    return names


def _parse_map_data(map_path: Path) -> Dict[str, object]:
    raw = map_path.read_bytes()
    r = DataChunkReader(raw)
    result: Dict[str, object] = {
        "players": [],
        "teams": [],
        "objects": [],
        "waypoints": {},
        "waypoint_labels": set(),
        "triggers": set(),
    }
    while not r.eof():
        lbl, ver, _ = r.open_chunk()
        if lbl == "SidesList":
            num_players = r.read_int()
            players = []
            for _ in range(num_players):
                pdict = r.read_dict()
                pname = pdict.get("playerName", (None, ""))[1]
                players.append(pname)
                if ver >= 2:
                    num_build = r.read_int()
                    for _ in range(num_build):
                        r.read_ascii()  # buildingName
                        r.read_ascii()  # templateName
                        r.read_real(); r.read_real(); r.read_real()  # location
                        r.read_real()  # angle
                        r.read_bool()  # initiallyBuilt
                        r.read_int()  # numRebuilds
                        if ver >= 3:
                            r.read_ascii()  # script
                            r.read_int()    # health
                            r.read_bool()   # enabled
                            r.read_bool()   # indeterminate
                            r.read_bool()   # sellable
                            r.read_bool()   # unsellable
                            r.read_bool()   # targetable
                            r.read_bool()   # capturable
                            r.read_bool()   # powered
                            r.read_bool()   # garrisoned
                            r.read_int()    # rallyPoint
                            r.read_real()   # rallyAngle
            num_teams = r.read_int()
            teams = []
            for _ in range(num_teams):
                tdict = r.read_dict()
                tname = tdict.get("teamName", (None, ""))[1]
                towner = tdict.get("teamOwner", (None, ""))[1]
                teams.append((tname, towner))
            result["players"] = players
            result["teams"] = teams
        elif lbl == "ObjectsList":
            objs = []
            while r.tell() < r._stack[-1][1]:  # type: ignore[attr-defined]
                olbl, _over, _ = r.open_chunk()
                if olbl == "Object":
                    x = r.read_real()
                    y = r.read_real()
                    z = r.read_real()
                    angle = r.read_real()
                    flags = r.read_int()
                    name = r.read_ascii()
                    odict = r.read_dict()
                    owner = odict.get("originalOwner", (None, ""))[1]
                    objs.append({
                        "name": name,
                        "pos": (x, y, z),
                        "angle": angle,
                        "flags": flags,
                        "owner": owner,
                        "dict": odict,
                    })
                r.close_chunk()
            result["objects"] = objs
        elif lbl == "WaypointsList":
            # Read waypoint dictionaries from ObjectsList or WaypointsList
            if ver >= 1:
                num_links = r.read_int()
                for _ in range(num_links):
                    r.read_int()
                    r.read_int()
        elif lbl == "PolygonTriggers":
            cnt = r.read_int()
            trigs = set()
            for _ in range(cnt):
                tname = r.read_ascii()
                if ver >= 4:
                    r.read_ascii()  # layerName
                r.read_int()  # id
                if ver >= 2:
                    r.read_bool()  # isWaterArea
                if ver >= 3:
                    r.read_bool()  # isRiver
                    r.read_int()   # riverStart
                npts = r.read_int()
                for _ in range(npts):
                    r.read_int(); r.read_int(); r.read_int()
                trigs.add(tname)
            result["triggers"] = trigs
        r.close_chunk()
    return result


def _parse_map_safe(map_path: Path) -> Dict[str, object]:
    """Parse map chunks resiliently using DataChunkReader.at_end_of_chunk()."""
    raw = map_path.read_bytes()
    r = DataChunkReader(raw)
    result: Dict[str, object] = {
        "players": [],
        "teams": [],
        "objects": [],
        "waypoint_names": set(),
        "waypoint_labels": set(),
        "triggers": set(),
    }
    while not r.eof():
        lbl, ver, _ = r.open_chunk()
        if lbl == "SidesList":
            num_players = r.read_int()
            players = []
            bailed = False
            for _ in range(num_players):
                pdict = r.read_dict()
                players.append(pdict.get("playerName", (None, ""))[1])
                if ver >= 2:
                    num_build = r.read_int()
                    if num_build > 0:
                        bailed = True
                        break
            if not bailed and not r.at_end_of_chunk():
                try:
                    num_teams = r.read_int()
                    teams = []
                    for _ in range(num_teams):
                        tdict = r.read_dict()
                        teams.append((
                            tdict.get("teamName", (None, ""))[1],
                            tdict.get("teamOwner", (None, ""))[1],
                        ))
                    result["teams"] = teams
                except Exception:
                    pass
            result["players"] = players
        elif lbl == "ObjectsList":
            objs = []
            wp_names = set()
            wp_labels = set()
            while not r.at_end_of_chunk():
                olbl, _over, _ = r.open_chunk()
                if olbl == "Object":
                    x = r.read_real()
                    y = r.read_real()
                    z = r.read_real()
                    r.read_real()  # angle
                    r.read_int()   # flags
                    name = r.read_ascii()
                    odict = r.read_dict()
                    owner = odict.get("originalOwner", (None, ""))[1]
                    if "waypointName" in odict:
                        wp_names.add(odict["waypointName"][1])
                    if "waypointPathLabel1" in odict:
                        wp_labels.add(odict["waypointPathLabel1"][1])
                    if "waypointPathLabel2" in odict:
                        wp_labels.add(odict["waypointPathLabel2"][1])
                    if "waypointPathLabel3" in odict:
                        wp_labels.add(odict["waypointPathLabel3"][1])
                    objs.append({
                        "name": name,
                        "pos": (x, y, z),
                        "owner": owner,
                        "waypointName": odict.get("waypointName", (None, ""))[1],
                    })
                r.close_chunk()
            result["objects"] = objs
            result["waypoint_names"] = wp_names
            result["waypoint_labels"] = wp_labels
        elif lbl == "PolygonTriggers":
            cnt = r.read_int()
            trigs = set()
            for _ in range(cnt):
                tname = r.read_ascii()
                if ver >= 4:
                    r.read_ascii()
                r.read_int()
                if ver >= 2:
                    r.read_bool()
                if ver >= 3:
                    r.read_bool()
                    r.read_int()
                npts = r.read_int()
                for _ in range(npts):
                    r.read_int(); r.read_int(); r.read_int()
                trigs.add(tname)
            result["triggers"] = trigs
        r.close_chunk()
    return result


def _all_non_online_gui_cpp_files() -> List[Path]:
    files: List[Path] = []
    for base in (
        REPO_ROOT / "GeneralsMD" / "Code" / "GameEngine" / "Source" / "GameClient" / "GUI",
        REPO_ROOT / "Core" / "GameEngine" / "Source" / "GameClient" / "GUI",
    ):
        if not base.is_dir():
            continue
        for p in sorted(base.rglob("*.cpp")):
            if any(skip in p.name for skip in ONLINE_CPP_SKIP):
                continue
            files.append(p)
    return files


@unittest.skipUnless(ASSETS_DIR.is_dir(), "build/liberatedcommander_assets not generated yet")
class TestStaticE2EContracts(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.wnd_files = sorted(WINDOW_DIR.rglob("*.wnd"))
        cls.wnd_by_rel_lower: Dict[str, Path] = {
            p.relative_to(WINDOW_DIR).as_posix().lower(): p for p in cls.wnd_files
        }
        cls.gadgets_by_wnd_file: Dict[str, Dict[str, wnd_coords.WndGadget]] = {}
        cls.all_gadgets: Dict[str, wnd_coords.WndGadget] = {}
        for p in cls.wnd_files:
            roots = wnd_coords.parse_wnd_file(p)
            gmap: Dict[str, wnd_coords.WndGadget] = {}
            for g in wnd_coords.walk_gadgets(roots):
                if g.name:
                    gmap[g.name] = g
                    cls.all_gadgets[g.name] = g
            cls.gadgets_by_wnd_file[p.name.lower()] = gmap

        cls.str_table = _load_str_table(ASSETS_DIR / "Data" / "Generals.str")
        cls.obj_inis = sorted((INI_DIR / "Object").glob("*.ini"))

    def test_mapcache_quoted_printable_and_previews(self) -> None:
        """Catch INIMapCache.cpp QuotedPrintable decoding corruption on unencoded '_' in map paths."""
        mc_path = MAPS_DIR / "MapCache.ini"
        self.assertTrue(mc_path.is_file(), "Maps/MapCache.ini missing")
        text = mc_path.read_text(encoding="latin-1")

        entries: List[Tuple[str, Dict[str, str]]] = []
        cur_key = None
        cur_fields: Dict[str, str] = {}
        for raw in text.splitlines():
            line = _strip_comment(raw)
            if not line:
                continue
            m = re.match(r"^MapCache\s+(.+)$", line, re.IGNORECASE)
            if m:
                cur_key = m.group(1).strip()
                cur_fields = {}
                continue
            if line.lower() == "end" and cur_key is not None:
                entries.append((cur_key, cur_fields))
                cur_key = None
                continue
            if cur_key is not None and "=" in line:
                k, v = line.split("=", 1)
                cur_fields[k.strip().lower()] = v.strip()

        self.assertGreaterEqual(len(entries), 6, "Expected >= 6 maps in MapCache.ini")

        problems: List[str] = []
        for raw_key, fields in entries:
            decoded_key = quoted_printable_to_ascii(raw_key)
            rel_posix = decoded_key.replace("\\", "/")
            map_path = ASSETS_DIR / rel_posix
            if not map_path.is_file():
                problems.append(
                    f"MapCache key {raw_key!r} decodes via QuotedPrintableToAsciiString() to "
                    f"{decoded_key!r} (MISSING file!)"
                )
                continue
            raw_bytes = map_path.read_bytes()
            actual_size = len(raw_bytes)
            actual_crc = calc_map_crc(raw_bytes)
            if int(fields.get("filesize", -1)) != actual_size:
                problems.append(f"{raw_key}: fileSize mismatch ({fields.get('filesize')} != {actual_size})")
            if int(fields.get("filecrc", -1)) != actual_crc:
                problems.append(f"{raw_key}: fileCRC mismatch ({fields.get('filecrc')} != {actual_crc})")
            tga_path = map_path.with_suffix(".tga")
            if not tga_path.is_file():
                problems.append(f"{raw_key}: missing preview TGA {tga_path.name}")

        self.assertEqual(problems, [], "MapCache.ini QuotedPrintable/integrity failures:\n  - " + "\n  - ".join(problems))

    def test_maps_sides_owners_waypoints_and_triggers(self) -> None:
        """Verify every .map has valid SidesList owners, start waypoints, supply docks, and AI chains."""
        map_files = sorted(MAPS_DIR.rglob("*.map"))
        self.assertGreaterEqual(len(map_files), 6)

        problems: List[str] = []
        for mf in map_files:
            info = _parse_map_safe(mf)
            players = set(info["players"])  # type: ignore[arg-type]
            teams = info["teams"]  # type: ignore[assignment]
            team_keys = {f"{owner}/{tname}" for tname, owner in teams}
            valid_owners = {""} | players | {tname for tname, _ in teams} | team_keys

            wp_names = info["waypoint_names"]  # type: ignore[assignment]
            wp_labels = info["waypoint_labels"]  # type: ignore[assignment]
            triggers = info["triggers"]  # type: ignore[assignment]
            objs = info["objects"]  # type: ignore[assignment]

            bad_owners: Set[str] = set()
            has_supply = False
            for obj in objs:
                owner = obj["owner"]
                if owner and owner not in valid_owners:
                    # Also match player-only prefix if exact team not listed
                    bad_owners.add(owner)
                if "supply" in obj["name"].lower():
                    has_supply = True
            if bad_owners:
                problems.append(f"{mf.name}: objects reference undefined player/team owners {sorted(bad_owners)}")

            if "Player_1_Start" not in wp_names or "Player_2_Start" not in wp_names:
                problems.append(f"{mf.name}: missing Player_1_Start or Player_2_Start waypoint")
            if "InitialCameraPosition" not in wp_names:
                problems.append(f"{mf.name}: missing InitialCameraPosition waypoint")
            if not has_supply:
                problems.append(f"{mf.name}: no SupplyDock/supply object found")

            if mf.name != "ShellMapLiberatedCommander.map":
                for p_idx in (1, 2):
                    for prefix in ("InnerPerimeter", "OuterPerimeter"):
                        if f"{prefix}{p_idx}" not in triggers:
                            problems.append(f"{mf.name}: missing trigger {prefix}{p_idx}")
                    for prefix in ("Center", "Flank", "Backdoor"):
                        if f"{prefix}{p_idx}" not in wp_labels:
                            problems.append(f"{mf.name}: missing waypoint path label {prefix}{p_idx}")

        self.assertEqual(problems, [], "Map structure/owner failures:\n  - " + "\n  - ".join(problems))

    def test_all_cpp_gui_wnd_files_and_gadget_contracts(self) -> None:
        """Scan all non-online GUI C++ files for missing .wnd files, missing gadget IDs, and type mismatches."""
        missing_wnds: Set[str] = set()
        missing_ids: Set[str] = set()
        type_mismatches: Set[str] = set()

        gadget_type_expectations = {
            "GadgetComboBox": {"COMBOBOX"},
            "GadgetSlider": {"HORZSLIDER", "VERTSLIDER"},
            "GadgetCheckBox": {"CHECKBOX"},
            "GadgetListBox": {"SCROLLLISTBOX"},
            "GadgetTextEntry": {"ENTRYFIELD"},
            "GadgetStaticText": {"STATICTEXT"},
            "GadgetProgressBar": {"PROGRESSBAR"},
            "GadgetRadioButton": {"RADIOBUTTON"},
        }

        for cpp in _all_non_online_gui_cpp_files():
            txt = cpp.read_text(encoding="utf-8", errors="ignore")

            # Loaded .wnd files
            for m in re.finditer(r'(?:winCreateLayout|TheShell->push)\s*\(\s*"([^"]+\.wnd)"', txt):
                rel = m.group(1).replace("\\", "/").lower()
                if rel in ONLINE_ONLY_WNDS:
                    continue
                if rel not in self.wnd_by_rel_lower:
                    missing_wnds.add(f"{cpp.name}: {m.group(1)}")

            # Gadget ID references (literal)
            for m in re.finditer(r'"([A-Za-z0-9_]+\.wnd:[A-Za-z0-9_]+)"', txt):
                ref = m.group(1)
                wfile = ref.split(":", 1)[0].lower()
                if wfile in ONLINE_ONLY_WNDS or f"menus/{wfile}" in ONLINE_ONLY_WNDS:
                    continue
                if ref not in self.all_gadgets:
                    missing_ids.add(f"{cpp.name}: {ref}")

            # Gadget ID references (printf-formatted %d / %02d)
            for m in re.finditer(r'"([A-Za-z0-9_]+\.wnd:[A-Za-z0-9_]*%[-0-9]*d[A-Za-z0-9_]*)"', txt):
                pat = m.group(1)
                wfile = pat.split(":", 1)[0].lower()
                if wfile in ONLINE_ONLY_WNDS or f"menus/{wfile}" in ONLINE_ONLY_WNDS:
                    continue
                if "%02d" in pat:
                    found_any = any(pat.replace("%02d", f"{i:02d}") in self.all_gadgets for i in range(0, 19))
                else:
                    found_any = any(pat.replace("%d", str(i)) in self.all_gadgets for i in range(0, 12))
                if not found_any:
                    missing_ids.add(f"{cpp.name}: {pat}")

            # Type checks for inline winGetWindowFromId + Gadget* calls
            # Map local NameKeyType variable -> gadget ref string
            var_to_ref: Dict[str, str] = {}
            for m in re.finditer(
                r'(?:NameKeyType\s+)?(\w+)\s*=\s*(?:TheNameKeyGenerator->)?nameToKey\s*\(\s*"([A-Za-z0-9_]+\.wnd:[A-Za-z0-9_]+)"',
                txt,
            ):
                var_to_ref[m.group(1)] = m.group(2)

            win_to_ref: Dict[str, str] = {}
            for m in re.finditer(
                r'(?:GameWindow\s*\*\s*)?(\w+)\s*=\s*TheWindowManager->winGetWindowFromId\s*\([^,]+,\s*(\w+)\s*\)',
                txt,
            ):
                if m.group(2) in var_to_ref:
                    win_to_ref[m.group(1)] = var_to_ref[m.group(2)]

            for prefix, expected_types in gadget_type_expectations.items():
                pat = re.compile(rf"\b{prefix}\w+\s*\(\s*(\w+)")
                for m in pat.finditer(txt):
                    wvar = m.group(1)
                    ref = win_to_ref.get(wvar)
                    if not ref or ref not in self.all_gadgets:
                        continue
                    actual = self.all_gadgets[ref].wtype
                    if actual not in expected_types:
                        type_mismatches.add(f"{cpp.name}: {ref} is {actual}, used with {prefix}*")

        issues: List[str] = []
        if missing_wnds:
            issues.append(f"Missing WND files ({len(missing_wnds)}): " + ", ".join(sorted(missing_wnds)[:20]))
        if missing_ids:
            issues.append(f"Missing gadget IDs ({len(missing_ids)}): " + ", ".join(sorted(missing_ids)[:30]))
        if type_mismatches:
            issues.append(f"Gadget type mismatches ({len(type_mismatches)}): " + ", ".join(sorted(type_mismatches)[:20]))
        self.assertEqual(issues, [], "\n".join(issues))

    def test_wnd_layout_geometry_and_labels(self) -> None:
        """Audit .wnd geometry (zero-area, OOB, overlapping interactive siblings) and key labels."""
        zero_area: List[str] = []
        oob: List[str] = []
        overlaps: List[str] = []
        suspect_labels: List[str] = []

        for p in self.wnd_files:
            audit = wnd_coords.audit_wnd_layout(p)
            zero_area.extend(audit["zero_area"])
            oob.extend(audit["out_of_bounds"])
            overlaps.extend(audit["overlapping_siblings"])

            # Check known mislabel pattern: Retaliation checkbox labeled GUI:Confirm
            if p.name == "OptionsMenu.wnd":
                for g in wnd_coords.walk_gadgets(wnd_coords.parse_wnd_file(p)):
                    if g.name == "OptionsMenu.wnd:Retaliation" and g.text == "GUI:Confirm":
                        suspect_labels.append("OptionsMenu.wnd:Retaliation is labeled 'GUI:Confirm' instead of Retaliation")
                    if g.name == "OptionsMenu.wnd:CheckSendDelay" and g.text == "GUI:SendDelay":
                        suspect_labels.append("OptionsMenu.wnd:CheckSendDelay overlaps/shares column with Options checkboxes")

        issues: List[str] = []
        if zero_area:
            issues.append(f"Zero-area gadgets ({len(zero_area)}): {zero_area[:15]}")
        if oob:
            issues.append(f"Out-of-bounds gadgets ({len(oob)}): {oob[:15]}")
        if overlaps:
            issues.append(f"Overlapping interactive siblings ({len(overlaps)}): {overlaps[:15]}")
        if suspect_labels:
            issues.append(f"Suspect labels ({len(suspect_labels)}): {suspect_labels}")
        self.assertEqual(issues, [], "\n".join(issues))

    def test_wnd_empty_text_parse_crash_and_credits_ini(self) -> None:
        """Catch TEXT = "" (crashes parseText via strlen(nullptr)), invalid Credits.ini styles, and EA crash URL."""
        problems: List[str] = []

        # 1. Empty TEXT = "" crashes GameWindowManagerScript.cpp:1078 parseText()
        for p in self.wnd_files:
            for lineno, raw in enumerate(p.read_text(encoding="utf-8", errors="ignore").splitlines(), start=1):
                if re.search(r'\bTEXT\s*=\s*""', raw):
                    problems.append(f"Empty TEXT=\"\" in {p.name}:{lineno} (crashes parseText() via strlen(nullptr))")

        # 2. Credits.ini must only use valid CreditStyleNames (TITLE, MINORTITLE, NORMAL, COLUMN)
        valid_credit_styles = {"TITLE", "MINORTITLE", "NORMAL", "COLUMN"}
        cred_path = INI_DIR / "Credits.ini"
        if cred_path.is_file():
            for lineno, raw in enumerate(cred_path.read_text(encoding="utf-8", errors="ignore").splitlines(), start=1):
                line = _strip_comment(raw)
                m = re.match(r"^Style\s*=\s*(\S+)", line, re.IGNORECASE)
                if m and m.group(1).upper() not in valid_credit_styles:
                    problems.append(
                        f"Credits.ini:{lineno}: invalid Style = {m.group(1)} "
                        f"(valid: {sorted(valid_credit_styles)}; use 'Blank' keyword for blank lines)"
                    )

        # 3. Debug.cpp hardcoded EA crash dialog URL / trademark leak
        dbg_cpp = REPO_ROOT / "Core" / "GameEngine" / "Source" / "Common" / "System" / "Debug.cpp"
        if dbg_cpp.is_file():
            for lineno, raw in enumerate(dbg_cpp.read_text(encoding="utf-8", errors="ignore").splitlines(), start=1):
                stripped = raw.strip()
                if stripped.startswith("//"):
                    continue
                if re.search(r"www\.generals\.ea\.com|electronic\s*arts", stripped, re.IGNORECASE):
                    problems.append(f"Debug.cpp:{lineno}: hardcoded EA trademark/URL in crash dialog")

        self.assertEqual(
            problems,
            [],
            f"WND/Credits/Debug contract failures ({len(problems)}):\n  - " + "\n  - ".join(problems[:40]),
        )

    def test_all_gui_and_ini_string_keys_exist(self) -> None:
        """Verify all string keys referenced by GUI C++, .wnd files, and data INIs exist in Generals.str."""
        missing: Set[str] = set()

        # 1. All non-online GUI C++ TheGameText->fetch("KEY")
        for cpp in _all_non_online_gui_cpp_files():
            txt = cpp.read_text(encoding="utf-8", errors="ignore")
            for m in re.finditer(r'TheGameText->fetch\(\s*"([^"]+)"', txt):
                k = m.group(1)
                if k.endswith(":") or "%" in k:
                    continue
                if k not in self.str_table:
                    missing.add(f"CPP({cpp.name}): {k}")

        # 2. All .wnd TEXT / TOOLTIPTEXT keys that look like Namespace:Key
        ns_pat = re.compile(r"^[A-Z]+:[A-Za-z0-9_&]+$")
        for p in self.wnd_files:
            for g in wnd_coords.walk_gadgets(wnd_coords.parse_wnd_file(p)):
                for val in (g.text, g.tooltip):
                    if val and val not in self.str_table:
                        missing.add(f"WND({p.name}:{g.name}): {val}")

        # 3. INI DisplayName / TextLabel / DescriptLabel / TooltipName / CampaignNameLabel / BioNameString
        ini_paths = list(self.obj_inis) + [
            INI_DIR / "CommandButton.ini",
            INI_DIR / "Upgrade.ini",
            INI_DIR / "Science.ini",
            INI_DIR / "SpecialPower.ini",
            INI_DIR / "Campaign.ini",
            INI_DIR / "ChallengeMode.ini",
            INI_DIR / "Multiplayer.ini",
        ]
        key_pat = re.compile(
            r"^\s*(?:DisplayName|TextLabel|DescriptLabel|TooltipName|CampaignNameLabel|GeneralName|BioNameString)\s*=\s*(\S+)",
            re.IGNORECASE,
        )
        for p in ini_paths:
            if not p.is_file():
                continue
            for raw in p.read_text(encoding="utf-8", errors="ignore").splitlines():
                line = _strip_comment(raw)
                m = key_pat.match(line)
                if m:
                    val = m.group(1).strip('"')
                    if ns_pat.match(val) and val not in self.str_table:
                        missing.add(f"INI({p.name}): {val}")

        self.assertEqual(sorted(missing), [], f"Missing string keys ({len(missing)}):\n  - " + "\n  - ".join(sorted(missing)[:40]))

    def test_w3d_meshes_and_animations_validity(self) -> None:
        """Verify every W3D mesh has >0 verts/tris and every animation channel index is in range."""
        problems: List[str] = []
        w3d_files = sorted(W3D_DIR.glob("*.w3d"))
        self.assertGreater(len(w3d_files), 20)

        for wf in w3d_files:
            top = parse_w3d_chunks(wf.read_bytes())
            for cid, _is_cont, payload in top:
                if cid == W3D_CHUNK_MESH and isinstance(payload, list):
                    for scid, _scont, spayload in payload:
                        if scid == W3D_CHUNK_MESH_HEADER3 and isinstance(spayload, (bytes, bytearray)):
                            if len(spayload) >= 44:
                                mname = spayload[8:24].split(b"\x00", 1)[0].decode("ascii", errors="ignore")
                                num_tris, num_verts = struct.unpack_from("<II", spayload, 40)
                                if num_verts == 0 or num_tris == 0:
                                    problems.append(f"{wf.name}: mesh '{mname}' has verts={num_verts}, tris={num_tris}")
                elif cid == W3D_CHUNK_ANIMATION and isinstance(payload, list):
                    num_frames = 0
                    fps = 0
                    for scid, _scont, spayload in payload:
                        if scid == W3D_CHUNK_ANIMATION_HEADER and isinstance(spayload, (bytes, bytearray)):
                            _ver, _nm, _hnm, num_frames, fps = struct.unpack_from("<I16s16sII", spayload, 0)
                            if num_frames < 2 or fps == 0:
                                problems.append(f"{wf.name}: anim header invalid num_frames={num_frames} fps={fps}")
                        elif scid in (W3D_CHUNK_ANIMATION_CHANNEL, W3D_CHUNK_BIT_CHANNEL) and isinstance(
                            spayload, (bytes, bytearray)
                        ):
                            if len(spayload) >= 8:
                                first_f, last_f = struct.unpack_from("<HH", spayload, 0)
                                if first_f > last_f or last_f >= num_frames:
                                    problems.append(
                                        f"{wf.name}: anim channel frame range [{first_f}..{last_f}] invalid for num_frames={num_frames}"
                                    )

        self.assertEqual(problems, [], "Invalid W3D meshes/animations:\n  - " + "\n  - ".join(problems[:40]))

    def test_ini_gameplay_and_audio_cross_references(self) -> None:
        """Verify audio names, weapons, upgrades, sciences, special powers, commandsets, and field validity."""
        all_audio = (
            _collect_ini_block_names([INI_DIR / "SoundEffects.ini"], "AudioEvent")
            | _collect_ini_block_names([INI_DIR / "Voice.ini"], "AudioEvent")
            | _collect_ini_block_names([INI_DIR / "Speech.ini"], "DialogEvent")
            | _collect_ini_block_names([INI_DIR / "Music.ini"], "MusicTrack")
        )
        weapons = _collect_ini_block_names([INI_DIR / "Weapon.ini"], "Weapon")
        armors = _collect_ini_block_names([INI_DIR / "Armor.ini"], "Armor")
        locomotors = _collect_ini_block_names([INI_DIR / "Locomotor.ini"], "Locomotor")
        fxlists = _collect_ini_block_names([INI_DIR / "FXList.ini", INI_DIR / "Default" / "FXList.ini"], "FXList")
        ocls = _collect_ini_block_names(
            [INI_DIR / "ObjectCreationList.ini", INI_DIR / "Default" / "ObjectCreationList.ini"], "ObjectCreationList"
        )
        upgrades = _collect_ini_block_names([INI_DIR / "Upgrade.ini", INI_DIR / "Default" / "Upgrade.ini"], "Upgrade")
        sciences = _collect_ini_block_names([INI_DIR / "Science.ini", INI_DIR / "Default" / "Science.ini"], "Science")
        specials = _collect_ini_block_names(
            [INI_DIR / "SpecialPower.ini", INI_DIR / "Default" / "SpecialPower.ini"], "SpecialPower"
        )
        cmdsets = _collect_ini_block_names([INI_DIR / "CommandSet.ini"], "CommandSet")
        objects = _collect_ini_block_names(self.obj_inis + [INI_DIR / "Default" / "Object.ini"], "Object")
        mapped_imgs = _collect_ini_block_names(sorted((INI_DIR / "MappedImages").rglob("*.ini")), "MappedImage")

        problems: List[str] = []

        # Check audio references in Object/*.ini & Weapon.ini & MiscAudio.ini
        audio_field_pat = re.compile(
            r"^\s*(?:Sound\w*|Voice\w*|TurretMoveLoop|FireSound|AmbientSound|UnitSpecificSounds)\s*=\s*(\S+)",
            re.IGNORECASE,
        )
        for p in self.obj_inis + [INI_DIR / "Weapon.ini", INI_DIR / "MiscAudio.ini"]:
            if not p.is_file():
                continue
            for raw in p.read_text(encoding="utf-8", errors="ignore").splitlines():
                line = _strip_comment(raw)
                m = audio_field_pat.match(line)
                if m:
                    val = m.group(1)
                    if val.lower() not in ("none", "noaudio", "nosound") and val.lower() not in all_audio:
                        problems.append(f"{p.name}: unknown audio '{val}' ({line})")

        # Check Object references to Weapon, Armor, Locomotor, CommandSet
        ref_checks = [
            (re.compile(r"^\s*Weapon\s*=\s*(?:PRIMARY|SECONDARY|TERTIARY)\s+(\S+)", re.IGNORECASE), weapons, "Weapon"),
            (re.compile(r"^\s*Armor\s*=\s*(?:CURRENT|\w+)\s+(\S+)", re.IGNORECASE), armors, "Armor"),
            (re.compile(r"^\s*Locomotor\s*=\s*\w+\s+(\S+)", re.IGNORECASE), locomotors, "Locomotor"),
            (re.compile(r"^\s*CommandSet\s*=\s*(\S+)", re.IGNORECASE), cmdsets, "CommandSet"),
            (re.compile(r"^\s*FX\s*=\s*\w+\s+(\S+)", re.IGNORECASE), fxlists, "FXList"),
            (re.compile(r"^\s*OCL\s*=\s*\w+\s+(\S+)", re.IGNORECASE), ocls, "ObjectCreationList"),
        ]
        for p in self.obj_inis:
            for raw in p.read_text(encoding="utf-8", errors="ignore").splitlines():
                line = _strip_comment(raw)
                for pat, known_set, label in ref_checks:
                    m = pat.match(line)
                    if m:
                        val = m.group(1)
                        if val.lower() not in ("none", "noimage") and val.lower() not in known_set:
                            problems.append(f"{p.name}: missing {label} '{val}'")

        # Check CommandButton references
        cb_path = INI_DIR / "CommandButton.ini"
        if cb_path.is_file():
            cb_checks = [
                (re.compile(r"^\s*Object\s*=\s*(\S+)", re.IGNORECASE), objects, "Object"),
                (re.compile(r"^\s*Upgrade\s*=\s*(\S+)", re.IGNORECASE), upgrades, "Upgrade"),
                (re.compile(r"^\s*SpecialPower\s*=\s*(\S+)", re.IGNORECASE), specials, "SpecialPower"),
                (re.compile(r"^\s*Science\s*=\s*(\S+)", re.IGNORECASE), sciences, "Science"),
                (re.compile(r"^\s*ButtonImage\s*=\s*(\S+)", re.IGNORECASE), mapped_imgs, "MappedImage"),
            ]
            for raw in cb_path.read_text(encoding="utf-8", errors="ignore").splitlines():
                line = _strip_comment(raw)
                for pat, known_set, label in cb_checks:
                    m = pat.match(line)
                    if m:
                        val = m.group(1)
                        if val.lower() not in ("none", "noimage") and val.lower() not in known_set:
                            problems.append(f"CommandButton.ini: missing {label} '{val}'")

        # Check Upgrade.ini for rejected unknown fields (e.g. Description)
        upg_path = INI_DIR / "Upgrade.ini"
        if upg_path.is_file():
            for idx, raw in enumerate(upg_path.read_text(encoding="utf-8", errors="ignore").splitlines(), start=1):
                line = _strip_comment(raw)
                if re.match(r"^Description\s*=", line, re.IGNORECASE):
                    problems.append(f"Upgrade.ini:{idx}: unknown field 'Description'")

        self.assertEqual(
            sorted(set(problems)),
            [],
            f"INI gameplay/audio cross-reference failures ({len(set(problems))}):\n  - "
            + "\n  - ".join(sorted(set(problems))[:40]),
        )

    def test_campaign_and_challenge_mode_contracts(self) -> None:
        """Verify Campaign maps have SP Player setup/objectives and ChallengeMode has complete personas/UI."""
        problems: List[str] = []

        camp_txt = (INI_DIR / "Campaign.ini").read_text(encoding="utf-8", errors="ignore")
        for m in re.finditer(r"^\s*Map\s*=\s*(\S+)", camp_txt, re.MULTILINE):
            rel = m.group(1).replace("\\", "/")
            mp = ASSETS_DIR / rel
            if not mp.is_file():
                problems.append(f"Campaign.ini references missing map: {rel}")
                continue
            info = _parse_map_safe(mp)
            players = info["players"]  # type: ignore[assignment]
            if "PlyrCivilian" not in players and "SkirmishCivilian" not in players:
                problems.append(f"Campaign map {rel} missing civilian player")
            # Raw multiplayer skirmish maps lack a 'ThePlayer'/'Player' campaign side & mission scripts
            if any(p.startswith("Skirmish") for p in players) and "Player" not in players:
                problems.append(f"Campaign map {rel} reuses a multiplayer skirmish map (no dedicated SP campaign player/scripts)")

        # ChallengeMode.ini personas vs ChallengeMenu.wnd controls
        cm_path = INI_DIR / "ChallengeMode.ini"
        self.assertTrue(cm_path.is_file(), "ChallengeMode.ini missing")
        cm_txt = cm_path.read_text(encoding="utf-8", errors="ignore")
        personas = re.findall(r"^\s*(GeneralPersona\d+)", cm_txt, re.MULTILINE)
        self.assertGreaterEqual(len(personas), 3)
        pt_names = _collect_ini_block_names([INI_DIR / "PlayerTemplate.ini"], "PlayerTemplate")
        for m in re.finditer(r"^\s*PlayerTemplate\s*=\s*(\S+)", cm_txt, re.MULTILINE):
            if m.group(1).lower() not in pt_names:
                problems.append(f"ChallengeMode.ini: unknown PlayerTemplate {m.group(1)}")

        # Check ChallengeMenu.wnd has portrait/selection buttons for personas
        cm_wnd = self.gadgets_by_wnd_file.get("challengemenu.wnd", {})
        if not any("ButtonGeneral" in k or "Portrait" in k for k in cm_wnd.keys()):
            problems.append("ChallengeMenu.wnd has no persona selection buttons")

        self.assertEqual(problems, [], "Campaign/Challenge Mode contract failures:\n  - " + "\n  - ".join(problems))

    def test_scb_ai_scripts_reference_valid_objects(self) -> None:
        """Verify SkirmishScripts.scb actions/conditions reference valid objects/upgrades/powers."""
        objects = _collect_ini_block_names(self.obj_inis, "Object")
        upgrades = _collect_ini_block_names([INI_DIR / "Upgrade.ini"], "Upgrade")
        specials = _collect_ini_block_names([INI_DIR / "SpecialPower.ini"], "SpecialPower")
        sciences = _collect_ini_block_names([INI_DIR / "Science.ini"], "Science")

        sk_scb = read_scb((ASSETS_DIR / "Data" / "Scripts" / "SkirmishScripts.scb").read_bytes())
        problems: Set[str] = set()

        def check_script(script, owner: str) -> None:
            for action in script.actions + script.actions_false:
                aname = (action.internal_name or str(action.action_type)).upper()
                for p in action.params:
                    val = getattr(p, "string", None) or getattr(p, "name", None)
                    if not isinstance(val, str) or not val:
                        continue
                    ptype = str(getattr(p, "param_type", "")).upper()
                    if "OBJECT_TYPE" in ptype and val.lower() not in objects:
                        problems.add(f"{owner}/{script.name}: action {aname} missing object '{val}'")
                    elif "UPGRADE" in ptype and val.lower() not in upgrades:
                        problems.add(f"{owner}/{script.name}: action {aname} missing upgrade '{val}'")
                    elif "SPECIAL_POWER" in ptype and val.lower() not in specials:
                        problems.add(f"{owner}/{script.name}: action {aname} missing special power '{val}'")
                    elif "SCIENCE" in ptype and val.lower() not in sciences:
                        problems.add(f"{owner}/{script.name}: action {aname} missing science '{val}'")
            for cond_or in script.conditions:
                for cond in cond_or:
                    cname = (cond.internal_name or str(cond.condition_type)).upper()
                    for p in cond.params:
                        val = getattr(p, "string", None) or getattr(p, "name", None)
                        if not isinstance(val, str) or not val:
                            continue
                        ptype = str(getattr(p, "param_type", "")).upper()
                        if "OBJECT_TYPE" in ptype and val.lower() not in objects:
                            problems.add(f"{owner}/{script.name}: cond {cname} missing object '{val}'")
                        elif "UPGRADE" in ptype and val.lower() not in upgrades:
                            problems.add(f"{owner}/{script.name}: cond {cname} missing upgrade '{val}'")

        players = sk_scb.get("players", [])
        for idx, sl in enumerate(sk_scb.get("script_lists", [])):
            owner = players[idx] if idx < len(players) else f"list{idx}"
            for sc in sl.scripts:
                check_script(sc, owner)
            for grp in sl.groups:
                for sc in grp.scripts:
                    check_script(sc, f"{owner}/{grp.name}")

        self.assertEqual(
            sorted(problems),
            [],
            f"SCB AI script invalid references ({len(problems)}):\n  - " + "\n  - ".join(sorted(problems)[:40]),
        )

    def test_runtime_cpp_string_keys_and_dynamic_families(self) -> None:
        """Catch MISSING: string lookup keys in all runtime engine C++ (not just GUI menus)."""
        runtime_roots = [
            REPO_ROOT / "Core" / "GameEngine",
            REPO_ROOT / "Core" / "GameEngineDevice",
            REPO_ROOT / "GeneralsMD" / "Code" / "GameEngine",
            REPO_ROOT / "GeneralsMD" / "Code" / "Main",
        ]
        skip_tokens = ONLINE_CPP_SKIP + ("Tools",)
        # Scan every namespaced string literal used by runtime C++ (covers fetch(),
        # InGameUI::message(), localized crash dialogs, progress/status labels, etc.).
        key_re = re.compile(r'"([A-Za-z][A-Za-z0-9_]*:[A-Za-z0-9_&%]+)"')
        missing: Set[str] = set()
        for base in runtime_roots:
            if not base.is_dir():
                continue
            for cpp in base.rglob("*.cpp"):
                if any(tok in str(cpp) for tok in skip_tokens):
                    continue
                txt = cpp.read_text(encoding="utf-8", errors="ignore")
                for m in key_re.finditer(txt):
                    key = m.group(1)
                    if "%" in key or key.startswith("MARKER:"):
                        continue
                    if key not in self.str_table:
                        missing.add(f"CPP({cpp.name}): {key}")

        dynamic_keys: List[str] = []
        dynamic_keys += [f"NUMBER:{i}" for i in range(10)]
        dynamic_keys += ["LABEL:FORMATION", "Team:0", "Team:1", "Team:2", "Team:3", "Team:4", "Team:AI"]
        dynamic_keys += [f"SIDE:{side}" for side in ("America", "China", "GLA", "Observer", "Civilian")]
        pt_path = INI_DIR / "PlayerTemplate.ini"
        if pt_path.is_file():
            for side in sorted(set(re.findall(r"^\s*Side\s*=\s*(\S+)", pt_path.read_text(encoding="utf-8", errors="ignore"), re.MULTILINE))):
                key = f"SIDE:{side}"
                if key not in dynamic_keys:
                    dynamic_keys.append(key)
        dynamic_keys += [f"SCIENCE:Rank{i}" for i in range(1, 6)]
        dynamic_keys += [f"GUI:Rank{i}" for i in range(1, 6)]
        dynamic_keys += [f"GUI:AntiAliasing{i}" for i in range(4)]
        dynamic_keys += [f"GUI:{cat}" for cat in (
            "CONTROL", "INFORMATION", "INTERFACE", "SELECTION", "TAUNT", "TEAM", "MISC", "DEBUG"
        )]
        dynamic_keys += [
            "GUI:ControlBarMoneyDisplay",
            "GUI:ControlBarMoneyDisplayIncome",
            "GUI:MaxSelectionSize",
            "GUI:PlayerInfoListLabelMoney",
            "GUI:PlayerInfoListLabelMoneyPerMinute",
            "GUI:PlayerInfoListLabelRank",
            "GUI:PlayerInfoListLabelTeam",
            "GUI:PlayerInfoListLabelXp",
            "GUI:NothingSelected",
            "GUI:RallyPointSet",
            "GUI:RallyPointNoPath",
            "GUI:VeryHigh",
            "Version:GameTitle",
        ]
        for key in dynamic_keys:
            if key not in self.str_table:
                missing.add(f"DYNAMIC: {key}")

        self.assertEqual(
            sorted(missing),
            [],
            f"Missing runtime game strings ({len(missing)}):\n  - " + "\n  - ".join(sorted(missing)),
        )

    def test_control_bar_schemes_mapped_images_and_no_stale_window_dir(self) -> None:
        """Verify ControlBarScheme images/WND IMAGE refs resolve, plus no nested stale Window/Window assets."""
        mapped_imgs = _collect_ini_block_names(sorted((INI_DIR / "MappedImages").rglob("*.ini")), "MappedImage")
        problems: List[str] = []

        if (WINDOW_DIR / "Window").exists():
            problems.append("Stale nested build/liberatedcommander_assets/Window/Window directory exists (duplicate .wnd files packed into BIG)")

        scheme_path = INI_DIR / "ControlBarScheme.ini"
        if not scheme_path.is_file():
            problems.append("ControlBarScheme.ini missing")
        else:
            expected_fields = [
                "QueueButtonImage", "RightHUDImage",
                "OptionsButtonEnable", "OptionsButtonHightlited", "OptionsButtonPushed", "OptionsButtonDisabled",
                "IdleWorkerButtonEnable", "IdleWorkerButtonHightlited", "IdleWorkerButtonPushed", "IdleWorkerButtonDisabled",
                "BuddyButtonEnable", "BuddyButtonHightlited", "BuddyButtonPushed", "BuddyButtonDisabled",
                "BeaconButtonEnable", "BeaconButtonHightlited", "BeaconButtonPushed", "BeaconButtonDisabled",
                "GeneralButtonEnable", "GeneralButtonHightlited", "GeneralButtonPushed", "GeneralButtonDisabled",
                "UAttackButtonEnable", "UAttackButtonHightlited", "UAttackButtonPushed",
                "MinMaxButtonEnable", "MinMaxButtonHightlited", "MinMaxButtonPushed",
                "GenBarButtonIn", "GenBarButtonOn",
                "ToggleButtonUpIn", "ToggleButtonUpOn", "ToggleButtonUpPushed",
                "ToggleButtonDownIn", "ToggleButtonDownOn", "ToggleButtonDownPushed",
                "GenArrow", "CommandMarkerImage", "ExpBarForegroundImage", "PowerPurchaseImage",
            ]
            schemes: Dict[str, Dict[str, str]] = {}
            image_parts: Dict[str, List[str]] = {}
            cur: str | None = None
            in_part = False
            for raw in scheme_path.read_text(encoding="utf-8", errors="ignore").splitlines():
                line = _strip_comment(raw)
                if not line:
                    continue
                m = re.match(r"^ControlBarScheme\s+(\S+)", line, re.IGNORECASE)
                if m:
                    cur = m.group(1)
                    schemes[cur] = {}
                    image_parts[cur] = []
                    in_part = False
                    continue
                if cur is None:
                    continue
                low = line.lower()
                if low == "imagepart":
                    in_part = True
                    continue
                if low == "end":
                    if in_part:
                        in_part = False
                    else:
                        cur = None
                    continue
                if "=" in line:
                    k, v = [x.strip() for x in line.split("=", 1)]
                    schemes[cur][k.lower()] = v
                    if in_part and k.lower() == "imagename":
                        image_parts[cur].append(v)

            if not schemes:
                problems.append("ControlBarScheme.ini has no schemes")
            sides = {f.get("side", "").lower() for f in schemes.values()}
            for needed_side in ("", "observer", "america", "china", "gla"):
                if needed_side not in sides:
                    problems.append(f"ControlBarScheme.ini missing scheme for Side='{needed_side}'")
            for name, fields in schemes.items():
                for field in expected_fields:
                    val = fields.get(field.lower())
                    if not val:
                        problems.append(f"ControlBarScheme {name}: missing {field}")
                    elif val.lower() not in mapped_imgs:
                        problems.append(f"ControlBarScheme {name}: {field} references missing MappedImage '{val}'")
                parts = image_parts.get(name, [])
                if not parts:
                    problems.append(f"ControlBarScheme {name}: missing ImagePart backdrop")
                for img in parts:
                    if img.lower() not in mapped_imgs:
                        problems.append(f"ControlBarScheme {name}: ImagePart references missing MappedImage '{img}'")
                if "cb_backdrop" not in [p.lower() for p in parts]:
                    problems.append(f"ControlBarScheme {name}: ImagePart must include CB_Backdrop")
                for pos_field in ("minmaxul", "minmaxlr", "generalul", "generallr", "optionsul", "optionslr",
                                  "workerul", "workerlr", "chatul", "chatlr", "beaconul", "beaconlr",
                                  "powerbarul", "powerbarlr", "moneyul", "moneylr"):
                    if pos_field not in fields:
                        problems.append(f"ControlBarScheme {name}: missing layout field {pos_field}")

        # Every WND IMAGE reference must resolve to a MappedImage
        for p in self.wnd_files:
            for lineno, raw in enumerate(p.read_text(encoding="utf-8", errors="ignore").splitlines(), start=1):
                for m in re.finditer(r"IMAGE:\s*([A-Za-z0-9_]+)", raw):
                    img = m.group(1)
                    if img.lower() in ("noimage", "none"):
                        continue
                    if img.lower() not in mapped_imgs:
                        problems.append(f"{p.name}:{lineno}: missing MappedImage '{img}'")

        # PlayerTemplate runtime images + shortcut bar contract
        pt_path = INI_DIR / "PlayerTemplate.ini"
        if pt_path.is_file():
            pt_txt = pt_path.read_text(encoding="utf-8", errors="ignore")
            for field in ("EnabledImage", "SideIconImage", "GeneralImage",
                          "MedallionRegular", "MedallionHilite", "MedallionSelect",
                          "ScoreScreenImage", "LoadScreenImage"):
                vals = re.findall(rf"^\s*{field}\s*=\s*(\S+)", pt_txt, re.MULTILINE)
                if not vals:
                    problems.append(f"PlayerTemplate.ini: no {field} values")
                for val in vals:
                    if val.lower() not in mapped_imgs:
                        problems.append(f"PlayerTemplate.ini: {field} references missing MappedImage '{val}'")
            for m in re.finditer(r"^\s*SpecialPowerShortcutWinName\s*=\s*(\S+)", pt_txt, re.MULTILINE):
                wname = m.group(1)
                if wname.lower() not in self.wnd_by_rel_lower and wname.lower() not in {
                    k.split("/")[-1] for k in self.wnd_by_rel_lower
                }:
                    problems.append(f"PlayerTemplate.ini: SpecialPowerShortcutWinName '{wname}' missing")
            for m in re.finditer(r"^\s*SpecialPowerShortcutButtonCount\s*=\s*(\d+)", pt_txt, re.MULTILINE):
                cnt = int(m.group(1))
                if not (1 <= cnt <= 11):
                    problems.append(f"PlayerTemplate.ini: invalid SpecialPowerShortcutButtonCount={cnt}")

        # ChallengeMode mapped images
        cm_path = INI_DIR / "ChallengeMode.ini"
        if cm_path.is_file():
            for field in ("BioPortraitSmall", "BioPortraitLarge", "DefeatedImage", "VictoriousImage"):
                for val in re.findall(rf"^\s*{field}\s*=\s*(\S+)", cm_path.read_text(encoding="utf-8", errors="ignore"), re.MULTILINE):
                    if val.lower() not in mapped_imgs:
                        problems.append(f"ChallengeMode.ini: {field} references missing MappedImage '{val}'")

        self.assertEqual(problems, [], "MappedImage/ControlBarScheme contract failures:\n  - " + "\n  - ".join(problems[:60]))

    def test_window_transitions_targets_and_cpp_groups_exist(self) -> None:
        """Verify every WindowTransitions.ini WinName and C++ transition group reference exists."""
        wt_path = INI_DIR / "WindowTransitions.ini"
        self.assertTrue(wt_path.is_file(), "WindowTransitions.ini missing")
        text = wt_path.read_text(encoding="utf-8", errors="ignore")
        groups = set(re.findall(r"^\s*WindowTransition\s+(\S+)", text, re.MULTILINE))
        problems: List[str] = []
        for m in re.finditer(r"^\s*WinName\s*=\s*(\S+)", text, re.MULTILINE):
            ref = m.group(1)
            if ref not in self.all_gadgets:
                problems.append(f"WindowTransitions.ini WinName targets missing gadget: {ref}")

        for cpp in _all_non_online_gui_cpp_files():
            txt = cpp.read_text(encoding="utf-8", errors="ignore")
            for m in re.finditer(r'(?:setGroup|reverse|add)\(\s*"([A-Za-z0-9_]+)"', txt):
                grp = m.group(1)
                if grp not in groups:
                    problems.append(f"{cpp.name}: transition group '{grp}' not defined in WindowTransitions.ini")

        self.assertEqual(problems, [], "WindowTransitions contract failures:\n  - " + "\n  - ".join(problems[:60]))

    def test_indexed_gadget_ranges_and_image_button_status(self) -> None:
        """Audit complete indexed gadget ranges referenced by dynamic C++ window lookups."""
        missing: List[str] = []
        wrong_status: List[str] = []

        def check_range(wnd: str, prefix: str, count: int, start: int = 1) -> None:
            for i in range(start, count + 1):
                ref = f"{wnd}:{prefix}{i}"
                if ref not in self.all_gadgets:
                    missing.append(ref)

        for i in range(1, 19):
            ref = f"ControlBar.wnd:ButtonCommand{i:02d}"
            if ref not in self.all_gadgets:
                missing.append(ref)
                continue
            if "IMAGE" not in self.all_gadgets[ref].status_flags:
                wrong_status.append(ref)
        for i in range(1, 19):
            ref = f"ControlBar.wnd:CommandMarker{i:02d}"
            if ref not in self.all_gadgets:
                missing.append(ref)
        for i in range(1, 10):
            ref = f"ControlBar.wnd:ButtonQueue{i:02d}"
            if ref not in self.all_gadgets:
                missing.append(ref)
            elif "IMAGE" not in self.all_gadgets[ref].status_flags:
                wrong_status.append(ref)
        for i in range(1, 6):
            ref = f"ControlBar.wnd:UnitUpgrade{i}"
            if ref not in self.all_gadgets:
                missing.append(ref)
        for i in range(0, 8):
            for prefix in ("ButtonPlayer", "StaticTextPlayer"):
                ref = f"ControlBar.wnd:{prefix}{i}"
                if ref not in self.all_gadgets:
                    missing.append(ref)

        # Special power shortcut bar (loaded from PlayerTemplate SpecialPowerShortcutWinName)
        for i in range(1, 12):
            for prefix in ("ButtonParent", "ButtonCommand"):
                ref = f"ControlBarShortcut.wnd:{prefix}{i}"
                if ref not in self.all_gadgets:
                    missing.append(ref)
                elif prefix == "ButtonCommand" and "IMAGE" not in self.all_gadgets[ref].status_flags:
                    wrong_status.append(ref)

        # GeneralsExpPoints rank purchase buttons
        for prefix, count in (("ButtonRank1Number", 4), ("ButtonRank3Number", 15), ("ButtonRank8Number", 4)):
            for i in range(0, count):
                ref = f"GeneralsExpPoints.wnd:{prefix}{i}"
                if ref not in self.all_gadgets:
                    missing.append(ref)

        # Challenge mode persona slots (0..11) and image status for medallions
        for i in range(0, 12):
            ref = f"ChallengeMenu.wnd:GeneralPosition{i}"
            if ref not in self.all_gadgets:
                missing.append(ref)
            elif "IMAGE" not in self.all_gadgets[ref].status_flags:
                wrong_status.append(ref)

        # Diplomacy in-game player rows
        for i in range(0, 8):
            for prefix in ("StaticTextPlayer", "StaticTextSide", "StaticTextTeam",
                           "StaticTextStatus", "ButtonMute", "ButtonUnMute"):
                ref = f"Diplomacy.wnd:{prefix}{i}"
                if ref not in self.all_gadgets:
                    missing.append(ref)

        # LAN/Skirmish setup controls (MAX_SLOTS = 8)
        for wnd in ("LanGameOptionsMenu.wnd", "SkirmishGameOptionsMenu.wnd"):
            for i in range(0, 8):
                for prefix in ("ComboBoxPlayer", "ComboBoxColor", "ComboBoxPlayerTemplate",
                               "ComboBoxTeam", "ButtonStartPosition", "ButtonMapStartPosition"):
                    ref = f"{wnd}:{prefix}{i}"
                    if ref not in self.all_gadgets:
                        missing.append(ref)
        for i in range(0, 8):
            ref = f"LanGameOptionsMenu.wnd:ButtonAccept{i}"
            if ref not in self.all_gadgets:
                missing.append(ref)
        for wnd in ("SkirmishMapSelectMenu.wnd", "LanMapSelectMenu.wnd"):
            for i in range(0, 8):
                ref = f"{wnd}:ButtonMapStartPosition{i}"
                if ref not in self.all_gadgets:
                    missing.append(ref)

        # Load / transfer / score screens (0..7)
        for wnd, prefixes in (
            ("MultiplayerLoadScreen.wnd", ("ProgressLoad", "ButtonMapStartPosition", "StaticTextPlayer",
                                           "StaticTextSide", "StaticTextTeam")),
            ("MapTransferScreen.wnd", ("ProgressLoad", "StaticTextPlayer", "StaticTextProgress")),
            ("ScoreScreen.wnd", ("StaticTextPlayer", "StaticTextObserver", "StaticTextUnitsBuilt",
                                 "StaticTextUnitsLost", "StaticTextUnitsDestroyed", "StaticTextBuildingsBuilt",
                                 "StaticTextBuildingsLost", "StaticTextBuildingsDestroyed", "StaticTextResources",
                                 "StaticTextScore", "GameWindowWinner", "ButtonAdd")),
        ):
            for prefix in prefixes:
                for i in range(0, 8):
                    ref = f"{wnd}:{prefix}{i}"
                    if ref not in self.all_gadgets:
                        missing.append(ref)

        for i in range(0, 5):
            ref = f"SinglePlayerLoadScreen.wnd:StaticTextLine{i}"
            if ref not in self.all_gadgets:
                missing.append(ref)
        for i in range(0, 4):
            ref = f"SinglePlayerLoadScreen.wnd:StaticTextCameoText{i}"
            if ref not in self.all_gadgets:
                missing.append(ref)

        # Gadget IDs must be globally unique across all WND files
        duplicates: List[str] = []
        seen: Set[str] = set()
        for p in self.wnd_files:
            for g in wnd_coords.walk_gadgets(wnd_coords.parse_wnd_file(p)):
                if not g.name:
                    continue
                if g.name in seen:
                    duplicates.append(f"{p.name}:{g.name}")
                seen.add(g.name)

        issues: List[str] = []
        if missing:
            issues.append(f"Missing indexed gadgets ({len(missing)}): " + ", ".join(missing[:40]))
        if wrong_status:
            issues.append(f"Image-driven buttons missing +IMAGE status ({len(wrong_status)}): " + ", ".join(wrong_status[:20]))
        if duplicates:
            issues.append(f"Duplicate gadget names across WND files ({len(duplicates)}): " + ", ".join(duplicates[:20]))
        self.assertEqual(issues, [], "\n".join(issues))

    def test_skirmish_scripts_default_teams_and_building_score_flags(self) -> None:
        """Catch skirmish immediate-defeat regression (missing default teams) and building victory flags."""
        problems: List[str] = []
        scb = read_scb((ASSETS_DIR / "Data" / "Scripts" / "SkirmishScripts.scb").read_bytes())
        teams_by_name = {t.get("teamName"): t for t in scb.get("teams", [])}
        for side in ("America", "China", "GLA"):
            player = f"Skirmish{side}"
            if player not in scb.get("players", []):
                problems.append(f"SkirmishScripts.scb missing player '{player}'")
            tname = f"teamSkirmish{side}"
            t = teams_by_name.get(tname)
            if not t:
                problems.append(f"SkirmishScripts.scb missing default team '{tname}' (causes immediate defeat)")
            else:
                if t.get("teamOwner") != player:
                    problems.append(f"team '{tname}' owner is {t.get('teamOwner')!r}, expected '{player}'")
                if not t.get("teamIsSingleton", False):
                    problems.append(f"team '{tname}' must be a singleton default team")
            ai_teams = [t for t in scb.get("teams", []) if t.get("teamOwner") == player and not t.get("teamIsSingleton")]
            if len(ai_teams) < 3:
                problems.append(f"{side}: expected >=3 AI skirmish teams, found {len(ai_teams)}")

        # Every faction roster building must carry MP_COUNT_FOR_VICTORY + SCORE + SCORE_DESTROY KindOf flags
        from tools.asset_gen import roster
        roster_buildings = {b.name.lower() for b in roster.BUILDINGS}
        structures = 0
        for p in self.obj_inis:
            txt = p.read_text(encoding="utf-8", errors="ignore")
            for chunk in txt.split("\nObject ")[1:]:
                name = chunk.split(None, 1)[0].strip()
                if name.lower() not in roster_buildings:
                    continue
                m = re.search(r"^\s*KindOf\s*=\s*(.+)$", chunk, re.MULTILINE)
                if not m:
                    problems.append(f"Object {name}: missing KindOf")
                    continue
                kinds = set(m.group(1).split())
                if "STRUCTURE" not in kinds:
                    problems.append(f"Object {name}: missing KindOf STRUCTURE")
                structures += 1
                for flag in ("MP_COUNT_FOR_VICTORY", "SCORE", "SCORE_DESTROY"):
                    if flag not in kinds:
                        problems.append(f"Object {name}: building missing KindOf {flag}")
        if structures != len(roster_buildings):
            problems.append(f"Found {structures} roster buildings in Object INI, expected {len(roster_buildings)}")

        self.assertEqual(problems, [], "Skirmish/score contract failures:\n  - " + "\n  - ".join(problems[:60]))

    def test_campaign_maps_dedicated_setup_and_objectives(self) -> None:
        """Verify dedicated SP campaign maps, Player/Enemy sides, base/camera coords, and objective keys."""
        camp_txt = (INI_DIR / "Campaign.ini").read_text(encoding="utf-8", errors="ignore")
        camp_maps = [m.group(1).replace("\\", "/") for m in re.finditer(r"^\s*Map\s*=\s*(\S+)", camp_txt, re.MULTILINE)]
        problems: List[str] = []
        if len(camp_maps) != 3:
            problems.append(f"Campaign.ini should define 3 campaign maps, found {len(camp_maps)}: {camp_maps}")
        if len(set(camp_maps)) != len(camp_maps):
            problems.append(f"Campaign.ini reuses the same map across campaigns: {camp_maps}")

        for rel in camp_maps:
            mp = ASSETS_DIR / rel
            if not mp.is_file():
                problems.append(f"Campaign map missing: {rel}")
                continue
            info = _parse_map_safe(mp)
            players = set(info["players"])  # type: ignore[arg-type]
            for needed in ("Player", "Enemy", "PlyrCivilian"):
                if needed not in players:
                    problems.append(f"{rel}: missing SidesList player '{needed}'")

            objs = info["objects"]  # type: ignore[assignment]
            cam_wps = [o for o in objs if o.get("waypointName") == "InitialCameraPosition"]
            if not cam_wps:
                problems.append(f"{rel}: missing InitialCameraPosition waypoint")
                continue
            cam_pos = cam_wps[0]["pos"]

            team_player_objs = [o for o in objs if o.get("owner") == "teamPlayer" and o["name"] != "*Waypoints/Waypoint"]
            team_enemy_objs = [o for o in objs if o.get("owner") == "teamEnemy" and o["name"] != "*Waypoints/Waypoint"]
            if not team_player_objs:
                problems.append(f"{rel}: no player teamPlayer map objects (HQ/dozer)")
            if not team_enemy_objs:
                problems.append(f"{rel}: no enemy teamEnemy map objects")

            hq = [o for o in team_player_objs if "Command" in o["name"] or "HQ" in o["name"]]
            dozer = [o for o in team_player_objs if "Dozer" in o["name"] or "Worker" in o["name"]]
            if not hq:
                problems.append(f"{rel}: no player HQ structure object")
            elif abs(hq[0]["pos"][0] - cam_pos[0]) > 120 or abs(hq[0]["pos"][1] - cam_pos[1]) > 120:
                problems.append(
                    f"{rel}: InitialCameraPosition {cam_pos[:2]} is not near player HQ {hq[0]['pos'][:2]}"
                )
            if not dozer:
                problems.append(f"{rel}: no player construction unit object")

            for p_label, p_obj in (("player", team_player_objs), ("enemy", team_enemy_objs)):
                if not any(
                    ("Command" in o["name"] or "HQ" in o["name"] or "Citadel" in o["name"])
                    for o in p_obj
                ):
                    problems.append(f"{rel}: {p_label} side has no HQ/command structure")

        # Campaign.ini objective / unit / location strings resolve in Generals.str
        for lineno, raw in enumerate(camp_txt.splitlines(), start=1):
            line = _strip_comment(raw)
            m = re.match(r"^(ObjectiveLine\d+|UnitNames\d+|LocationNameLabel|GeneralName)\s*=\s*(\S+)", line)
            if not m:
                continue
            key = m.group(2)
            if key not in self.str_table:
                problems.append(f"Campaign.ini:{lineno}: missing string key {key}")

        self.assertEqual(problems, [], "Campaign map contract failures:\n  - " + "\n  - ".join(problems[:60]))

    @unittest.skipUnless(sys.platform.startswith("linux"), "Flatpak bundle checks are Linux-only")
    @unittest.skipUnless(shutil.which("flatpak"), "flatpak CLI is not installed")
    def test_flatpak_bundle_and_binary_hygiene(self) -> None:
        """Verify Flatpak --check/--version, zero proprietary DLL imports, and dist freshness."""
        chk = subprocess.run(["flatpak", "run", APP_ID, "--check"], capture_output=True, text=True, timeout=20)
        self.assertEqual(chk.returncode, 0, f"flatpak --check failed: {chk.stderr}")
        ver = subprocess.run(["flatpak", "run", APP_ID, "--version"], capture_output=True, text=True, timeout=20)
        self.assertEqual(ver.returncode, 0, f"flatpak --version failed: {ver.stderr}")

        # Verify zero proprietary DLL imports in built liberatedcommander.exe
        if EXE_PATH.is_file():
            obj = subprocess.run(
                [
                    "flatpak",
                    "run",
                    "--command=bash",
                    f"--filesystem={REPO_ROOT}",
                    "org.freedesktop.Sdk//26.08",
                    "-lc",
                    f'/usr/lib/sdk/mingw-w64/bin/i686-w64-mingw32-objdump -p "{EXE_PATH}" | grep -i "DLL Name"',
                ],
                capture_output=True,
                text=True,
                timeout=30,
            )
            self.assertEqual(obj.returncode, 0, f"objdump failed: {obj.stderr}")
            lower_imports = obj.stdout.lower()
            for forbidden in ("mss32.dll", "binkw32.dll"):
                self.assertNotIn(forbidden, lower_imports, f"Forbidden proprietary DLL imported: {forbidden}")

        # Check installed Flatpak binary/assets freshness vs workspace build/
        fp_ls = subprocess.run(
            ["flatpak", "run", "--command=bash", APP_ID, "-lc", "ls -la /app/share/liberatedcommander/liberatedcommander.exe /app/share/liberatedcommander/*.big && cat /app/share/liberatedcommander/build-info.txt"],
            capture_output=True,
            text=True,
            timeout=20,
        )
        self.assertEqual(fp_ls.returncode, 0, f"Could not inspect Flatpak /app/share/liberatedcommander: {fp_ls.stderr}")

        if EXE_PATH.is_file():
            m = re.search(r"liberatedcommander\.exe", fp_ls.stdout)
            self.assertIsNotNone(m)
            # Compare exact size between workspace liberatedcommander.exe and Flatpak liberatedcommander.exe
            local_sz = EXE_PATH.stat().st_size
            m_sz = re.search(r"\s(\d+)\s+[A-Z][a-z]{2}\s+\d+\s+[\d:]+\s+/app/share/liberatedcommander/liberatedcommander\.exe", fp_ls.stdout)
            if m_sz and int(m_sz.group(1)) != local_sz:
                self.fail(
                    f"Flatpak liberatedcommander.exe ({m_sz.group(1)} bytes) differs from workspace build "
                    f"({local_sz} bytes) — Flatpak bundle is stale!"
                )


if __name__ == "__main__":
    unittest.main()
