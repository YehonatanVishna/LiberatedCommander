#!/usr/bin/env python3
"""Master reproducible asset build orchestrator for LiberatedCommander.

Runs every clean-room generator in order into <assets_dir> (default:
build/liberatedcommander_assets/) and packs distributable BIGF archives + loose
Win32-required files (data/cursors/*.ANI, Install_Final.bmp) into <dist_dir>
(default: build/liberatedcommander_dist/).

Usage:
    python3 tools/asset_gen/build_all.py
    python3 tools/asset_gen/build_all.py --no-audio --loose-only
    python3 tools/asset_gen/build_all.py --assets-dir ... --dist-dir ...
"""

from __future__ import annotations

import argparse
import shutil
import sys
import time
from pathlib import Path
from typing import Dict, List, Tuple

REPO_ROOT = Path(__file__).resolve().parents[2]
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from tools.asset_gen.formats.big_packer import pack_big


def _collect_entries(root: Path, prefixes: List[str], exclude_prefixes: Tuple[str, ...] = ()) -> List[Tuple[str, Path]]:
    """Collect (archive_rel_path, disk_path) for files under given root-relative prefixes."""
    seen = set()
    entries: List[Tuple[str, Path]] = []
    for pref in prefixes:
        base = root / pref
        if not base.exists():
            continue
        if base.is_file():
            rel = base.relative_to(root).as_posix()
            if not any(rel.lower().startswith(ex.lower()) for ex in exclude_prefixes):
                key = rel.lower()
                if key not in seen:
                    seen.add(key)
                    entries.append((rel, base))
            continue
        for p in sorted(base.rglob("*")):
            if not p.is_file():
                continue
            rel = p.relative_to(root).as_posix()
            if any(rel.lower().startswith(ex.lower()) for ex in exclude_prefixes):
                continue
            key = rel.lower()
            if key not in seen:
                seen.add(key)
                entries.append((rel, p))
    return entries


def _copy_loose_win32_files(assets_dir: Path, dist_dir: Path) -> Dict[str, int]:
    """Copy files that Win32 APIs read directly from disk (bypassing TheFileSystem)."""
    stats: Dict[str, int] = {"cursors": 0, "splash": 0}

    # Loose .ANI cursors (Win32Mouse::initCursorResources calls LoadCursorFromFile)
    # Place under data/cursors/ (lowercase, matching code path "data\\cursors\\%s.ANI")
    src_cursors = None
    for cand in (assets_dir / "data" / "cursors", assets_dir / "Data" / "Cursors", assets_dir / "data" / "Cursors"):
        if cand.is_dir():
            src_cursors = cand
            break
    if src_cursors is not None:
        dst_cursors = dist_dir / "data" / "cursors"
        dst_cursors.mkdir(parents=True, exist_ok=True)
        for ani in sorted(src_cursors.glob("*.ANI")) + sorted(src_cursors.glob("*.ani")):
            shutil.copy2(ani, dst_cursors / f"{ani.stem}.ANI")
            stats["cursors"] += 1

    # Loose splash bitmap (WinMain.cpp LoadImage("Install_Final.bmp", LR_LOADFROMFILE))
    splash = assets_dir / "Install_Final.bmp"
    if splash.is_file():
        shutil.copy2(splash, dist_dir / "Install_Final.bmp")
        stats["splash"] = 1

    return stats


def _pack_archives(assets_dir: Path, dist_dir: Path) -> Dict[str, Tuple[int, int]]:
    """Pack loose asset tree into BIGF archives in dist_dir."""
    dist_dir.mkdir(parents=True, exist_ok=True)

    archive_specs = [
        ("DataLiberatedCommander.big", ["Data/INI", "Data/english", "Data/English", "Data/Generals.str", "Data/Scripts"], ()),
        ("ArtLiberatedCommander.big", ["Art"], ()),
        ("AudioLiberatedCommander.big", ["Data/Audio"], ()),
        ("MapsLiberatedCommander.big", ["Maps"], ()),
        ("WindowLiberatedCommander.big", ["Window"], ()),
    ]

    packed: Dict[str, Tuple[int, int]] = {}
    for big_name, prefixes, excludes in archive_specs:
        entries = _collect_entries(assets_dir, prefixes, excludes)
        if not entries:
            continue
        out_big = dist_dir / big_name
        pack_big(out_big, entries)
        packed[big_name] = (len(entries), out_big.stat().st_size)
        print(f"  [BIGF] {big_name:<20s} {len(entries):4d} files  {out_big.stat().st_size / (1024*1024):6.2f} MiB")

    return packed


def build_all(
    assets_dir: Path,
    dist_dir: Path,
    include_audio: bool = True,
    loose_only: bool = False,
    clean: bool = False,
    update_icon: bool = False,
) -> Dict[str, object]:
    t0 = time.perf_counter()

    if clean:
        if assets_dir.exists():
            shutil.rmtree(assets_dir)
        if not loose_only and dist_dir.exists():
            shutil.rmtree(dist_dir)

    assets_dir.mkdir(parents=True, exist_ok=True)
    summary: Dict[str, object] = {}

    # 1. Audio (SFX, Voices/EVA, Music)
    if include_audio:
        t = time.perf_counter()
        print("[1/7] Generating procedural audio (SFX, voices/EVA, music)...")
        from tools.asset_gen.audio import generate_all as gen_audio_all
        summary["audio"] = gen_audio_all(assets_dir)
        print(f"      Done in {time.perf_counter() - t:.2f}s")
    else:
        print("[1/7] Skipping audio (--no-audio)")

    # 2. 3D W3D models & animations
    t = time.perf_counter()
    print("[2/7] Generating 3D W3D models & animations...")
    from tools.asset_gen.models.gen_models import generate_all as gen_models_all
    summary["models"] = gen_models_all(assets_dir)
    print(f"      Done in {time.perf_counter() - t:.2f}s")

    # 3. Textures, MappedImages atlases, cursors, splash BMP, (optional) ICO
    t = time.perf_counter()
    print("[3/7] Generating textures, 512x512 atlases, cursors & splash...")
    from tools.asset_gen.textures.gen_textures import generate_all as gen_textures_all
    summary["textures"] = gen_textures_all(assets_dir, update_icon=update_icon)
    print(f"      Done in {time.perf_counter() - t:.2f}s")

    # 4. String tables (Generals.str + Generals.csf)
    t = time.perf_counter()
    print("[4/7] Generating string tables (Generals.str + Generals.csf)...")
    from tools.asset_gen.ui.gen_strings import generate_all as gen_strings_all
    summary["strings"] = gen_strings_all(assets_dir)
    print(f"      Done in {time.perf_counter() - t:.2f}s")

    # 5. WND UI layouts
    t = time.perf_counter()
    print("[5/7] Generating WND UI layout suite...")
    from tools.asset_gen.ui.gen_wnd import generate_all as gen_wnd_all
    summary["wnd"] = gen_wnd_all(assets_dir)
    print(f"      Done in {time.perf_counter() - t:.2f}s")

    # 6. Complete 71-path INI suite
    t = time.perf_counter()
    print("[6/7] Generating INI data suite...")
    from tools.asset_gen.ini.gen_ini import generate_all as gen_ini_all
    summary["ini"] = gen_ini_all(assets_dir)
    print(f"      Done in {time.perf_counter() - t:.2f}s")

    # 7. Binary SCB scripts + Maps + MapCache.ini
    t = time.perf_counter()
    print("[7/7] Generating SCB scripts, maps, previews & MapCache.ini...")
    from tools.asset_gen.scripts.gen_scb import generate_all as gen_scb_all
    from tools.asset_gen.maps.gen_maps import generate_all as gen_maps_all
    summary["scb"] = gen_scb_all(assets_dir)
    summary["maps"] = gen_maps_all(assets_dir)
    print(f"      Done in {time.perf_counter() - t:.2f}s")

    if not loose_only:
        t = time.perf_counter()
        print("[PACK] Packing BIGF archives & loose Win32 files...")
        summary["archives"] = _pack_archives(assets_dir, dist_dir)
        summary["loose"] = _copy_loose_win32_files(assets_dir, dist_dir)
        print(f"       Done in {time.perf_counter() - t:.2f}s ({summary['loose']})")

    total_s = time.perf_counter() - t0
    print(f"\nLiberatedCommander asset build finished in {total_s:.2f}s")
    print(f"  Loose assets: {assets_dir}")
    if not loose_only:
        print(f"  Dist bundle:  {dist_dir}")
    return summary


def main() -> int:
    ap = argparse.ArgumentParser(description="Build all LiberatedCommander clean-room assets.")
    ap.add_argument("--assets-dir", type=Path, default=REPO_ROOT / "build" / "liberatedcommander_assets")
    ap.add_argument("--dist-dir", type=Path, default=REPO_ROOT / "build" / "liberatedcommander_dist")
    ap.add_argument("--no-audio", action="store_true", help="Skip audio generation for faster iteration.")
    ap.add_argument("--loose-only", action="store_true", help="Only generate loose files, skip BIGF packing.")
    ap.add_argument("--clean", action="store_true", help="Delete output directories before building.")
    ap.add_argument("--update-icon", action="store_true", help="Also regenerate GeneralsMD/Code/Main/Generals.ico.")
    args = ap.parse_args()

    build_all(
        assets_dir=args.assets_dir.resolve(),
        dist_dir=args.dist_dir.resolve(),
        include_audio=not args.no_audio,
        loose_only=args.loose_only,
        clean=args.clean,
        update_icon=args.update_icon,
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
