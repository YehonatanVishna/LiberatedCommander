"""Cross-reference integrity validator for LiberatedCommander assets.

Validates that every reference across generated INIs, WNDs, W3Ds, MappedImages,
Audio, Cursors, Maps, SCBs, and BIGF archives resolves cleanly.
"""

from __future__ import annotations

import re
import struct
import unittest
from pathlib import Path
from typing import Dict, Set

from tools.asset_gen.formats.big_packer import read_big_index
from tools.asset_gen.formats.scb_writer import read_scb
from tools.asset_gen.formats.w3d_writer import (
    W3D_CHUNK_MESH,
    W3D_CHUNK_TEXTURE,
    W3D_CHUNK_TEXTURES,
    W3D_CHUNK_TEXTURE_NAME,
    parse_w3d_chunks,
)

REPO_ROOT = Path(__file__).resolve().parents[3]
ASSETS_DIR = REPO_ROOT / "build" / "liberatedcommander_assets"
DIST_DIR = REPO_ROOT / "build" / "liberatedcommander_dist"

# 71 required startup INI paths (base path without .ini)
REQUIRED_STARTUP_INI_BASES = [
    "Data/INI/Default/GameData",
    "Data/INI/GameData",
    "Data/INI/GameLOD",
    "Data/INI/GameLODPresets",
    "Data/INI/Default/Water",
    "Data/INI/Water",
    "Data/INI/Default/Weather",
    "Data/INI/Weather",
    "Data/INI/Default/Science",
    "Data/INI/Science",
    "Data/INI/Default/Multiplayer",
    "Data/INI/Multiplayer",
    "Data/INI/Default/Terrain",
    "Data/INI/Terrain",
    "Data/INI/Default/Roads",
    "Data/INI/Roads",
    "Data/english/Language",
    "Data/INI/AudioSettings",
    "Data/INI/Default/Music",
    "Data/INI/Music",
    "Data/INI/Default/SoundEffects",
    "Data/INI/SoundEffects",
    "Data/INI/Default/Speech",
    "Data/INI/Speech",
    "Data/INI/Default/Voice",
    "Data/INI/Voice",
    "Data/INI/MiscAudio",
    "Data/INI/Rank",
    "Data/INI/Default/PlayerTemplate",
    "Data/INI/PlayerTemplate",
    "Data/INI/ParticleSystem",
    "Data/INI/Default/FXList",
    "Data/INI/FXList",
    "Data/INI/Weapon",
    "Data/INI/Default/ObjectCreationList",
    "Data/INI/ObjectCreationList",
    "Data/INI/Locomotor",
    "Data/INI/Default/SpecialPower",
    "Data/INI/SpecialPower",
    "Data/INI/DamageFX",
    "Data/INI/Armor",
    "Data/INI/Default/Object",
    "Data/INI/Object",
    "Data/INI/Default/Upgrade",
    "Data/INI/Upgrade",
    "Data/INI/DrawGroupInfo",
    "Data/INI/Animation2D",
    "Data/INI/Mouse",
    "Data/english/HeaderTemplate",
    "Data/INI/WindowTransitions",
    "Data/INI/Default/ShellMenuScheme",
    "Data/INI/ShellMenuScheme",
    "Data/INI/InGameUI",
    "Data/INI/Default/CommandButton",
    "Data/INI/CommandButton",
    "Data/INI/CommandSet",
    "Data/INI/Default/ControlBarScheme",
    "Data/INI/ControlBarScheme",
    "Data/INI/ChallengeMode",
    "Data/INI/Default/Video",
    "Data/INI/Video",
    "Data/INI/Campaign",
    "Data/INI/Eva",
    "Data/INI/Default/AIData",
    "Data/INI/AIData",
    "Data/INI/Default/Crate",
    "Data/INI/Crate",
    "Data/english/CommandMap",
    "Data/INI/CommandMap",
]


def _lower_file_set(base: Path) -> Set[str]:
    if not base.is_dir():
        return set()
    return {p.name.lower() for p in base.iterdir() if p.is_file()}


def _strip_comment(line: str) -> str:
    return line.split(";", 1)[0].strip()


def _extract_w3d_textures(w3d_bytes: bytes) -> Set[str]:
    texs: Set[str] = set()

    def walk(chunks) -> None:
        for ctype, _is_cont, payload in chunks:
            if ctype == W3D_CHUNK_TEXTURE_NAME and isinstance(payload, (bytes, bytearray)):
                name = bytes(payload).split(b"\x00", 1)[0].decode("ascii", errors="ignore").strip()
                if name:
                    texs.add(name.lower())
            elif isinstance(payload, list):
                walk(payload)

    walk(parse_w3d_chunks(w3d_bytes))
    return texs


def _collect_ini_names(root: Path, keyword: str) -> Set[str]:
    names: Set[str] = set()
    pat = re.compile(rf"^\s*{re.escape(keyword)}\s+(\S+)", re.IGNORECASE)
    for p in sorted(root.rglob("*.ini")):
        for raw in p.read_text(encoding="utf-8", errors="ignore").splitlines():
            line = _strip_comment(raw)
            m = pat.match(line)
            if m:
                names.add(m.group(1).lower())
    return names


@unittest.skipUnless(ASSETS_DIR.is_dir(), "build/liberatedcommander_assets not generated yet; run build_all.py first")
class TestAssetCrossReferences(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.w3d_files = _lower_file_set(ASSETS_DIR / "Art" / "W3D")
        cls.tex_files = _lower_file_set(ASSETS_DIR / "Art" / "Textures")
        cls.terrain_files = _lower_file_set(ASSETS_DIR / "Art" / "Terrain")
        cls.cursor_files = _lower_file_set(ASSETS_DIR / "data" / "cursors")
        cls.sound_files = _lower_file_set(ASSETS_DIR / "Data" / "Audio" / "Sounds")
        cls.speech_files = _lower_file_set(ASSETS_DIR / "Data" / "Audio" / "Speech" / "English")
        cls.track_files = _lower_file_set(ASSETS_DIR / "Data" / "Audio" / "Tracks")
        cls.mapped_images = _collect_ini_names(ASSETS_DIR / "Data" / "INI" / "MappedImages", "MappedImage")
        cls.object_names = _collect_ini_names(ASSETS_DIR / "Data" / "INI" / "Object", "Object")
        cls.object_names |= _collect_ini_names(ASSETS_DIR / "Data" / "INI" / "Default", "Object")
        cls.command_buttons = _collect_ini_names(ASSETS_DIR / "Data" / "INI", "CommandButton")

    def test_required_startup_ini_paths_exist(self) -> None:
        missing = []
        for base in REQUIRED_STARTUP_INI_BASES:
            ini_file = ASSETS_DIR / f"{base}.ini"
            ini_dir = ASSETS_DIR / base
            ok_file = ini_file.is_file() and ini_file.stat().st_size > 0
            ok_dir = ini_dir.is_dir() and any(p.stat().st_size > 0 for p in ini_dir.rglob("*.ini"))
            if not (ok_file or ok_dir):
                missing.append(base)
        self.assertEqual(missing, [], f"Missing required startup INI paths: {missing}")

    def test_w3d_models_and_animations_exist(self) -> None:
        missing_models = set()
        missing_anims = set()
        obj_dir = ASSETS_DIR / "Data" / "INI" / "Object"
        for ini_path in sorted(obj_dir.glob("*.ini")):
            for raw in ini_path.read_text(encoding="utf-8", errors="ignore").splitlines():
                line = _strip_comment(raw)
                m = re.match(r"^Model\s*=\s*(\S+)", line, re.IGNORECASE)
                if m:
                    name = m.group(1).lower()
                    if f"{name}.w3d" not in self.w3d_files:
                        missing_models.add(name)
                ma = re.match(r"^(?:Idle)?Animation\s*=\s*(\S+)", line, re.IGNORECASE)
                if ma:
                    anim = ma.group(1).lower()
                    if "." in anim:
                        hier, clip = anim.split(".", 1)
                        if f"{hier}.w3d" not in self.w3d_files:
                            missing_models.add(hier)
                        if f"{clip}.w3d" not in self.w3d_files:
                            missing_anims.add(clip)
        self.assertEqual(missing_models, set(), f"Missing W3D models: {sorted(missing_models)}")
        self.assertEqual(missing_anims, set(), f"Missing W3D animations: {sorted(missing_anims)}")

    def test_w3d_texture_references_exist(self) -> None:
        missing = {}
        w3d_dir = ASSETS_DIR / "Art" / "W3D"
        for w3d_path in sorted(w3d_dir.glob("*.w3d")):
            texs = _extract_w3d_textures(w3d_path.read_bytes())
            for t in texs:
                if t not in self.tex_files and t not in self.terrain_files:
                    missing.setdefault(t, []).append(w3d_path.name)
        self.assertEqual(missing, {}, f"Missing textures referenced by W3D: {missing}")

    def test_mapped_image_textures_exist(self) -> None:
        missing = set()
        for ini_path in sorted((ASSETS_DIR / "Data" / "INI" / "MappedImages").rglob("*.ini")):
            for raw in ini_path.read_text(encoding="utf-8", errors="ignore").splitlines():
                line = _strip_comment(raw)
                m = re.match(r"^Texture\s*=\s*(\S+)", line, re.IGNORECASE)
                if m:
                    tex = m.group(1).lower()
                    if tex not in self.tex_files:
                        missing.add(tex)
        self.assertEqual(missing, set(), f"Missing MappedImage textures: {sorted(missing)}")

    def test_terrain_textures_exist(self) -> None:
        missing = set()
        for ini_name in ("Terrain.ini", "Default/Terrain.ini"):
            p = ASSETS_DIR / "Data" / "INI" / ini_name
            if not p.is_file():
                continue
            for raw in p.read_text(encoding="utf-8", errors="ignore").splitlines():
                line = _strip_comment(raw)
                m = re.match(r"^Texture\s*=\s*(\S+)", line, re.IGNORECASE)
                if m:
                    tex = m.group(1).lower()
                    if tex not in self.terrain_files and tex not in self.tex_files:
                        missing.add(tex)
        self.assertEqual(missing, set(), f"Missing Terrain textures: {sorted(missing)}")

    def test_object_and_wnd_mapped_images_exist(self) -> None:
        missing_obj = set()
        for ini_path in sorted((ASSETS_DIR / "Data" / "INI" / "Object").glob("*.ini")):
            for raw in ini_path.read_text(encoding="utf-8", errors="ignore").splitlines():
                line = _strip_comment(raw)
                m = re.match(r"^(?:SelectPortrait|ButtonImage)\s*=\s*(\S+)", line, re.IGNORECASE)
                if m and m.group(1).lower() not in ("noimage", "none"):
                    if m.group(1).lower() not in self.mapped_images:
                        missing_obj.add(m.group(1))
        self.assertEqual(missing_obj, set(), f"Missing Object MappedImages: {sorted(missing_obj)}")

        missing_wnd = set()
        img_pat = re.compile(r"\bIMAGE:\s*([A-Za-z0-9_\-]+)")
        for wnd_path in sorted((ASSETS_DIR / "Window").rglob("*.wnd")):
            text = wnd_path.read_text(encoding="utf-8", errors="ignore")
            for m in img_pat.finditer(text):
                name = m.group(1)
                if name.lower() not in ("noimage", "none") and name.lower() not in self.mapped_images:
                    missing_wnd.add(f"{wnd_path.name}:{name}")
        self.assertEqual(missing_wnd, set(), f"Missing WND MappedImages: {sorted(missing_wnd)}")

    def test_mouse_cursors_exist(self) -> None:
        missing = set()
        mouse_ini = ASSETS_DIR / "Data" / "INI" / "Mouse.ini"
        for raw in mouse_ini.read_text(encoding="utf-8", errors="ignore").splitlines():
            line = _strip_comment(raw)
            m = re.match(r"^Texture\s*=\s*(\S+)", line, re.IGNORECASE)
            if m:
                t = m.group(1).lower()
                if f"{t}.ani" not in self.cursor_files:
                    missing.add(t)
        self.assertEqual(missing, set(), f"Missing loose .ANI cursors: {sorted(missing)}")

    def test_audio_files_exist(self) -> None:
        missing_sfx = set()
        missing_speech = set()
        missing_music = set()

        def check_ini(path: Path, target_set: Set[str], add_wav: bool, out_missing: Set[str]) -> None:
            if not path.is_file():
                return
            for raw in path.read_text(encoding="utf-8", errors="ignore").splitlines():
                line = _strip_comment(raw)
                m = re.match(r"^(?:Filename|Sounds)\s*=\s*(.+)", line, re.IGNORECASE)
                if not m:
                    continue
                for tok in m.group(1).split():
                    fn = tok.lower()
                    if add_wav and not fn.endswith(".wav"):
                        fn = fn + ".wav"
                    if fn not in target_set:
                        out_missing.add(fn)

        check_ini(ASSETS_DIR / "Data" / "INI" / "SoundEffects.ini", self.sound_files, True, missing_sfx)
        check_ini(ASSETS_DIR / "Data" / "INI" / "Voice.ini", self.sound_files, True, missing_sfx)
        check_ini(ASSETS_DIR / "Data" / "INI" / "Speech.ini", self.speech_files, True, missing_speech)
        check_ini(ASSETS_DIR / "Data" / "INI" / "Music.ini", self.track_files, False, missing_music)
        self.assertEqual(missing_sfx, set(), f"Missing SFX/VO WAVs: {sorted(missing_sfx)}")
        self.assertEqual(missing_speech, set(), f"Missing EVA speech WAVs: {sorted(missing_speech)}")
        self.assertEqual(missing_music, set(), f"Missing Music MP3s: {sorted(missing_music)}")

    def test_scb_and_aidata_references_exist(self) -> None:
        # Verify PlayerTemplate StartingBuilding/StartingUnit exist
        pt_ini = ASSETS_DIR / "Data" / "INI" / "PlayerTemplate.ini"
        missing_pt = set()
        for raw in pt_ini.read_text(encoding="utf-8", errors="ignore").splitlines():
            line = _strip_comment(raw)
            m = re.match(r"^(?:StartingBuilding|StartingUnit\d+|BeaconName)\s*=\s*(\S+)", line, re.IGNORECASE)
            if m and m.group(1).lower() not in self.object_names:
                missing_pt.add(m.group(1))
        self.assertEqual(missing_pt, set(), f"Missing PlayerTemplate objects: {sorted(missing_pt)}")

        # Verify CommandSet references exist
        cs_ini = ASSETS_DIR / "Data" / "INI" / "CommandSet.ini"
        missing_cb = set()
        for raw in cs_ini.read_text(encoding="utf-8", errors="ignore").splitlines():
            line = _strip_comment(raw)
            m = re.match(r"^\d+\s*=\s*(\S+)", line)
            if m and m.group(1).lower() not in self.command_buttons:
                missing_cb.add(m.group(1))
        self.assertEqual(missing_cb, set(), f"Missing CommandButtons in CommandSet: {sorted(missing_cb)}")

        # Verify SCBs parse cleanly
        mp_scb = read_scb((ASSETS_DIR / "Data" / "Scripts" / "MultiplayerScripts.scb").read_bytes())
        sk_scb = read_scb((ASSETS_DIR / "Data" / "Scripts" / "SkirmishScripts.scb").read_bytes())
        self.assertGreaterEqual(len(mp_scb["script_lists"][0].scripts), 3)
        self.assertEqual(sk_scb.get("players"), ["SkirmishAmerica", "SkirmishChina", "SkirmishGLA"])
        self.assertGreaterEqual(len(sk_scb.get("teams", [])), 12)

    @unittest.skipUnless(DIST_DIR.is_dir(), "build/liberatedcommander_dist not generated yet")
    def test_dist_big_archives_and_no_proprietary_dlls(self) -> None:
        expected_bigs = ["DataLiberatedCommander.big", "ArtLiberatedCommander.big", "AudioLiberatedCommander.big", "MapsLiberatedCommander.big", "WindowLiberatedCommander.big"]
        for name in expected_bigs:
            p = DIST_DIR / name
            self.assertTrue(p.is_file(), f"Missing archive {p}")
            idx = read_big_index(p)
            self.assertGreater(len(idx), 0, f"Empty archive {name}")

        self.assertTrue((DIST_DIR / "Install_Final.bmp").is_file())
        self.assertGreaterEqual(len(list((DIST_DIR / "data" / "cursors").glob("*.ANI"))), 40)

        # Ensure zero proprietary DLLs
        for bad in ("mss32.dll", "binkw32.dll"):
            matches = [p for p in DIST_DIR.rglob("*") if p.name.lower() == bad]
            self.assertEqual(matches, [], f"Forbidden proprietary DLL found: {matches}")


if __name__ == "__main__":
    unittest.main()
