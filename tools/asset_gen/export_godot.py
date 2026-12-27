#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Top-level deterministic Godot asset/data exporter for LiberatedCommander.

Stages every Phase 1 exporter (models, cursors, textures, audio, fonts, data
tables, maps) into sibling staging directories, validates the complete exported
tree, and atomically commits `godot/assets/`, `godot/data/`, and
`godot/licenses/`. All failures raise `ExportGodotError(ValueError)`.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import secrets
import shutil
import stat
import sys
from collections.abc import Mapping, Sequence as AbcSequence
from pathlib import Path
from typing import Any, Dict, List, Optional, Sequence, Tuple

REPO_ROOT = Path(__file__).resolve().parents[2]
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from tools.asset_gen import roster
from tools.asset_gen.export_godot import (
    ani_exporter,
    data_tables,
    glb_writer,
    image_codecs,
    map_exporter,
    media_exporter,
    texture_exporter,
)
from tools.asset_gen.export_godot.mapped_images import RESERVED_DEVICE_STEMS, STEM_RE
from tools.asset_gen.godot_port.upgrade_effects import PASSIVE_SCIENCE_EFFECTS
from tools.asset_gen.models import gen_models

EXPORT_SCHEMA_VERSION = 1
MAX_DATA_FILE_BYTES = 64 * 1024 * 1024
MAX_ASSET_FILE_BYTES = 64 * 1024 * 1024
MAX_LICENSE_FILE_BYTES = 4 * 1024 * 1024

DEFAULT_ASSETS_IN = REPO_ROOT / "build" / "liberatedcommander_assets"
DEFAULT_ASSETS_OUT = REPO_ROOT / "godot" / "assets"
DEFAULT_DATA_OUT = REPO_ROOT / "godot" / "data"
DEFAULT_LICENSES_OUT = REPO_ROOT / "godot" / "licenses"

DATA_TABLE_FILENAMES: Tuple[str, ...] = tuple(data_tables.DATA_TABLE_FILENAMES)
DATA_JSON_FILENAMES: Tuple[str, ...] = tuple(
    sorted(
        list(DATA_TABLE_FILENAMES)
        + ["audio_events.data", "cursors.data", "mapped_images.data", "maps_manifest.data"]
    )
)
EXPECTED_MAP_IDS: Tuple[str, ...] = tuple(map_exporter.EXPECTED_MAP_IDS)
TOTAL_DATA_FILES = len(DATA_JSON_FILENAMES) + len(EXPECTED_MAP_IDS)

TEXT_EXTENSIONS = frozenset(
    {
        ".data",
        ".json",
        ".txt",
        ".csv",
        ".tsv",
        ".ini",
        ".cfg",
        ".md",
        ".gd",
        ".tscn",
        ".tres",
        ".godot",
    }
)

FORBIDDEN_TRADEMARK_RE = re.compile(
    r"(?:command[\s_.-]*(?:&|and)[\s_.-]*conquer|"
    r"(?<![a-z0-9])c[\s_.-]*&[\s_.-]*c(?:(?![a-z])|(?=generals))|"
    r"(?<![a-z])generals(?![a-z])|zero[\s_.-]*hour|electronic[\s_.-]*arts|"
    r"(?<![a-z])ea[\s_.-]*games(?![a-z]))",
    re.IGNORECASE,
)
FORBIDDEN_VALUE_TRADEMARK_RE = re.compile(
    r"(?:command[\s_.-]*(?:&|and)[\s_.-]*conquer|(?<![a-z0-9])c[\s_.-]*&[\s_.-]*c(?:(?![a-z])|(?=generals))|"
    r"generals|zero[\s_.-]*hour|electronic[\s_.-]*arts|(?<![a-z])ea[\s_.-]*games(?![a-z]))",
    re.IGNORECASE,
)

_MODEL_STEM_RE = re.compile(r"[A-Za-z0-9][A-Za-z0-9_-]*")
_AUDIO_WAV_RE = re.compile(r"audio/(sfx|speech|voices)/([a-z0-9][a-z0-9_-]*)\.wav")
_AUDIO_MP3_RE = re.compile(r"audio/music/([a-z0-9][a-z0-9_-]*)\.mp3")
_MAPPED_TEXTURE_RE = re.compile(r"textures/([a-z0-9][a-z0-9_-]*)\.png")
_TERRAIN_TEXTURE_RE = re.compile(r"terrain/([a-z0-9][a-z0-9_-]*)\.png")
_PNG_NAME_RE = re.compile(r"([a-z0-9][a-z0-9_-]*)\.png")


class ExportGodotError(ValueError):
    """Typed error raised on any orchestrator staging, validation, or commit failure."""


# ---------------------------------------------------------------------------
# Path & bounded I/O helpers
# ---------------------------------------------------------------------------

def _is_reparse_or_junction(path: Path) -> bool:
    if path.is_symlink():
        return True
    is_junc = getattr(os.path, "isjunction", None)
    if is_junc is not None:
        try:
            if is_junc(path):
                return True
        except (FileNotFoundError, NotADirectoryError):
            pass
        except OSError as exc:
            raise ExportGodotError(f"failed inspecting path {path!r}: {exc}") from exc
    reparse_flag = getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0)
    if reparse_flag:
        try:
            st = os.lstat(path)
            if getattr(st, "st_file_attributes", 0) & reparse_flag:
                return True
        except (FileNotFoundError, NotADirectoryError):
            pass
        except OSError as exc:
            raise ExportGodotError(f"failed lstat on path {path!r}: {exc}") from exc
    return False


def _reject_symlink_or_junction(path: Path, label: str, *, check_ancestors: bool = True) -> None:
    if any(part == ".." for part in path.parts):
        raise ExportGodotError(f"refusing path containing '..' segment for {label}: {path!r}")
    if _is_reparse_or_junction(path):
        raise ExportGodotError(f"refusing symlink or reparse point for {label}: {path!r}")
    if not check_ancestors:
        return
    try:
        anchored = (
            path
            if path.is_absolute()
            else Path(os.path.normpath(os.path.join(os.getcwd(), str(path))))
        )
    except (OSError, ValueError) as exc:
        raise ExportGodotError(f"invalid path for {label}: {path!r}: {exc}") from exc
    cur = anchored.parent
    seen: set[Path] = set()
    while cur not in seen:
        seen.add(cur)
        if _is_reparse_or_junction(cur):
            raise ExportGodotError(f"refusing symlink or reparse ancestor for {label}: {cur!r}")
        parent = cur.parent
        if parent == cur:
            break
        cur = parent


def _coerce_path(raw_path: object, label: str) -> Path:
    if raw_path is None or not isinstance(raw_path, (str, os.PathLike)):
        raise ExportGodotError(f"invalid {label} path {raw_path!r}")
    try:
        fspath = os.fspath(raw_path)
    except (TypeError, ValueError, OSError) as exc:
        raise ExportGodotError(f"invalid {label} path {raw_path!r}: {exc}") from exc
    if not isinstance(fspath, str) or not fspath.strip() or "\x00" in fspath:
        raise ExportGodotError(f"invalid or empty {label} path {raw_path!r}")
    try:
        return Path(fspath)
    except (OSError, ValueError, TypeError) as exc:
        raise ExportGodotError(f"invalid {label} path {raw_path!r}: {exc}") from exc


def _validate_input_root(raw_path: object, label: str) -> Path:
    path = _coerce_path(raw_path, label)
    try:
        _reject_symlink_or_junction(path, label)
        if not path.exists() or not path.is_dir():
            raise ExportGodotError(f"{label} directory missing: {path!r}")
        return path.resolve(strict=True)
    except ExportGodotError:
        raise
    except (OSError, ValueError, TypeError) as exc:
        raise ExportGodotError(f"invalid {label} directory {raw_path!r}: {exc}") from exc


def _validate_output_root(raw_path: object, label: str) -> Path:
    path = _coerce_path(raw_path, label)
    try:
        _reject_symlink_or_junction(path, label)
        if path.exists() and not path.is_dir():
            raise ExportGodotError(f"{label} exists and is not a directory: {path!r}")
        return path.resolve(strict=False)
    except ExportGodotError:
        raise
    except (OSError, ValueError, TypeError) as exc:
        raise ExportGodotError(f"invalid {label} path {raw_path!r}: {exc}") from exc


def _paths_overlap(a: Path, b: Path) -> bool:
    return a == b or a in b.parents or b in a.parents


def _read_bytes_bounded(path: Path, limit: int, label: str) -> bytes:
    if type(limit) is not int or limit <= 0:
        raise ExportGodotError(f"invalid byte limit for {label}: {limit!r}")
    try:
        _reject_symlink_or_junction(path, label)
        if not path.exists() or not path.is_file():
            raise ExportGodotError(f"{label} missing or not a regular file: {path!r}")
        st = os.lstat(path)
        if not stat.S_ISREG(st.st_mode):
            raise ExportGodotError(f"{label} is not a regular file: {path!r}")
        if st.st_size > limit:
            raise ExportGodotError(f"{label} exceeds size limit ({st.st_size} > {limit} bytes): {path!r}")
        flags = os.O_RDONLY | getattr(os, "O_BINARY", 0) | getattr(os, "O_NOFOLLOW", 0)
        fd = os.open(str(path), flags)
        try:
            chunks: List[bytes] = []
            remaining = limit + 1
            total = 0
            while remaining > 0:
                chunk = os.read(fd, min(1024 * 1024, remaining))
                if not chunk:
                    break
                chunks.append(chunk)
                total += len(chunk)
                remaining -= len(chunk)
                if total > limit:
                    raise ExportGodotError(f"{label} grew past size limit ({limit} bytes): {path!r}")
            return b"".join(chunks)
        finally:
            os.close(fd)
    except ExportGodotError:
        raise
    except (OSError, ValueError, TypeError) as exc:
        raise ExportGodotError(f"failed reading {label} {path!r}: {exc}") from exc


def _safe_rel_parts(rel: object, ctx: str) -> List[str]:
    if not isinstance(rel, str) or not rel or "\x00" in rel or "\\" in rel:
        raise ExportGodotError(f"{ctx}: invalid relative path {rel!r}")
    if rel.startswith("/") or rel.endswith("/") or ":" in rel:
        raise ExportGodotError(f"{ctx}: invalid relative path {rel!r}")
    parts = rel.split("/")
    for part in parts:
        if not part or part in (".", "..") or part != part.strip() or "\x00" in part:
            raise ExportGodotError(f"{ctx}: invalid path segment in {rel!r}")
    return parts


def _safe_join(root: Path, rel: object, ctx: str) -> Path:
    parts = _safe_rel_parts(rel, ctx)
    return root.joinpath(*parts)


def _list_tree_entries(root: Path, label: str) -> Tuple[List[str], List[str]]:
    """Return sorted (relative files, relative dirs) under `root`; reject symlinks/reparse."""
    try:
        _reject_symlink_or_junction(root, label)
    except ExportGodotError:
        raise
    if not root.exists() or not root.is_dir():
        raise ExportGodotError(f"{label} directory missing: {root!r}")
    files: List[str] = []
    dirs: List[str] = []
    try:
        for dirpath, dirnames, filenames in os.walk(str(root), topdown=True, followlinks=False):
            dp = Path(dirpath)
            _reject_symlink_or_junction(dp, label, check_ancestors=False)
            if dp != root:
                dirs.append(dp.relative_to(root).as_posix())
            dirnames.sort(key=lambda n: (n.lower(), n))
            filenames.sort(key=lambda n: (n.lower(), n))
            seen: Dict[str, str] = {}
            for name in list(dirnames) + list(filenames):
                p = dp / name
                if _is_reparse_or_junction(p):
                    raise ExportGodotError(f"{label}: symlink/reparse entry rejected: {p!r}")
                low = name.lower()
                if low in seen:
                    raise ExportGodotError(
                        f"{label}: case-folded path collision {seen[low]!r} vs {name!r} in {dp!r}"
                    )
                seen[low] = name
            for name in filenames:
                p = dp / name
                if not p.is_file():
                    raise ExportGodotError(f"{label}: non-regular file rejected: {p!r}")
                st = os.lstat(p)
                if not stat.S_ISREG(st.st_mode):
                    raise ExportGodotError(f"{label}: non-regular file rejected: {p!r}")
                files.append(p.relative_to(root).as_posix())
    except ExportGodotError:
        raise
    except (OSError, ValueError, TypeError) as exc:
        raise ExportGodotError(f"failed listing {label} tree {root!r}: {exc}") from exc
    files.sort()
    dirs.sort()
    return files, dirs


def _list_files(root: Path, label: str) -> List[str]:
    files, _dirs = _list_tree_entries(root, label)
    return files


def _list_dirs(root: Path, label: str) -> List[str]:
    _files, dirs = _list_tree_entries(root, label)
    return dirs


def _reject_json_constant(token: str) -> object:
    raise ExportGodotError(f"non-finite JSON constant {token!r} rejected")


def _read_json_canonical(path: Path, limit: int, label: str) -> Tuple[Any, bytes]:
    raw = _read_bytes_bounded(path, limit, label)
    if b"\r" in raw:
        raise ExportGodotError(f"{label}: CR byte found (must be pure LF): {path!r}")
    if raw.startswith(b"\xef\xbb\xbf"):
        raise ExportGodotError(f"{label}: UTF-8 BOM rejected: {path!r}")
    try:
        text = raw.decode("utf-8", errors="strict")
    except UnicodeDecodeError as exc:
        raise ExportGodotError(f"{label}: invalid UTF-8: {exc}") from exc
    try:
        obj = json.loads(text, parse_constant=_reject_json_constant)
    except ExportGodotError:
        raise
    except (json.JSONDecodeError, ValueError, RecursionError, MemoryError) as exc:
        raise ExportGodotError(f"{label}: invalid JSON: {exc}") from exc
    try:
        canonical = json.dumps(
            obj,
            sort_keys=True,
            separators=(",", ":"),
            ensure_ascii=True,
            allow_nan=False,
        ).encode("utf-8")
    except (TypeError, ValueError, RecursionError, OverflowError) as exc:
        raise ExportGodotError(f"{label}: non-canonical JSON payload: {exc}") from exc
    if canonical != raw:
        raise ExportGodotError(f"{label}: JSON is not canonical compact sorted output")
    return obj, raw


# ---------------------------------------------------------------------------
# Trademark scan helpers
# ---------------------------------------------------------------------------

def _scan_text_trademarks(text: str, ctx: str) -> None:
    if FORBIDDEN_TRADEMARK_RE.search(text):
        raise ExportGodotError(f"{ctx}: forbidden trademark text present")


def _scan_obj_trademarks(obj: object, ctx: str, value_regex: re.Pattern) -> None:
    if isinstance(obj, str):
        if value_regex.search(obj):
            raise ExportGodotError(f"{ctx}: forbidden trademark string {obj!r}")
        return
    if isinstance(obj, Mapping):
        for k, v in obj.items():
            if not isinstance(k, str):
                raise ExportGodotError(f"{ctx}: non-string mapping key")
            if FORBIDDEN_TRADEMARK_RE.search(k):
                raise ExportGodotError(f"{ctx}: forbidden trademark key {k!r}")
            _scan_obj_trademarks(v, ctx, value_regex)
        return
    if isinstance(obj, (list, tuple)):
        for item in obj:
            _scan_obj_trademarks(item, ctx, value_regex)
        return
    if obj is None or type(obj) in (int, float, bool):
        return
    raise ExportGodotError(f"{ctx}: unsupported value type {type(obj).__name__}")


def _scan_tree_trademarks(root: Path, limit: int, label: str) -> None:
    for rel in _list_files(root, label):
        path = root.joinpath(*rel.split("/"))
        suffix = Path(rel).suffix.lower()
        if suffix not in TEXT_EXTENSIONS:
            continue
        raw = _read_bytes_bounded(path, limit, f"{label}/{rel}")
        try:
            text = raw.decode("utf-8", errors="strict")
        except UnicodeDecodeError as exc:
            raise ExportGodotError(f"{label}/{rel}: invalid UTF-8 text: {exc}") from exc
        _scan_text_trademarks(text, f"{label}/{rel}")


# ---------------------------------------------------------------------------
# Post-export tree validation
# ---------------------------------------------------------------------------

def _require_mapping(obj: object, ctx: str) -> Mapping:
    if not isinstance(obj, Mapping):
        raise ExportGodotError(f"{ctx}: expected mapping")
    if not all(isinstance(k, str) for k in obj.keys()):
        raise ExportGodotError(f"{ctx}: non-string key")
    return obj


def _require_list(obj: object, ctx: str) -> list:
    if not isinstance(obj, list):
        raise ExportGodotError(f"{ctx}: expected list")
    return obj


def _require_str(obj: object, ctx: str, *, nonempty: bool = True) -> str:
    if not isinstance(obj, str) or "\x00" in obj:
        raise ExportGodotError(f"{ctx}: expected string, got {obj!r}")
    if nonempty and not obj:
        raise ExportGodotError(f"{ctx}: empty string")
    return obj


def _require_int(obj: object, ctx: str, *, min_val: Optional[int] = None, max_val: Optional[int] = None) -> int:
    if type(obj) is not int:
        raise ExportGodotError(f"{ctx}: expected strict int, got {obj!r}")
    if min_val is not None and obj < min_val:
        raise ExportGodotError(f"{ctx}: {obj} < {min_val}")
    if max_val is not None and obj > max_val:
        raise ExportGodotError(f"{ctx}: {obj} > {max_val}")
    return obj


def _require_bool(obj: object, ctx: str) -> bool:
    if type(obj) is not bool:
        raise ExportGodotError(f"{ctx}: expected strict bool, got {obj!r}")
    return obj


def _decode_png_cached(cache: Dict[str, Tuple[int, int]], path: Path, ctx: str) -> Tuple[int, int]:
    key = str(path)
    if key in cache:
        return cache[key]
    raw = _read_bytes_bounded(path, MAX_ASSET_FILE_BYTES, ctx)
    try:
        img = image_codecs.decode_png_rgba(raw)
    except (image_codecs.PngDecodeError, ValueError) as exc:
        raise ExportGodotError(f"{ctx}: invalid PNG: {exc}") from exc
    if img.width <= 0 or img.height <= 0:
        raise ExportGodotError(f"{ctx}: invalid PNG dimensions {img.width}x{img.height}")
    dims = (img.width, img.height)
    cache[key] = dims
    return dims


def validate_export_tree(
    assets_out: Path,
    data_out: Path,
    licenses_out: Optional[Path] = None,
) -> Dict[str, object]:
    """Strictly validate the complete exported assets/data/licenses tree."""
    try:
        assets_root = _validate_input_root(assets_out, "assets_out")
        data_root = _validate_input_root(data_out, "data_out")
        licenses_root: Optional[Path] = None
        if licenses_out is not None:
            licenses_root = _validate_input_root(licenses_out, "licenses_out")

        # 1. Tree shape & canonical JSON loading --------------------------------
        data_files, data_dirs = _list_tree_entries(data_root, "data_out")
        root_files: List[str] = []
        map_files: List[str] = []
        for rel in data_files:
            parts = rel.split("/")
            if len(parts) == 1:
                root_files.append(rel)
            elif len(parts) == 2 and parts[0] == "maps":
                map_files.append(parts[1])
            else:
                raise ExportGodotError(f"data_out: unexpected path {rel!r}")
        if data_dirs != ["maps"]:
            raise ExportGodotError(f"data_out: unexpected directories {data_dirs!r}")
        if set(root_files) != set(DATA_JSON_FILENAMES):
            missing = sorted(set(DATA_JSON_FILENAMES) - set(root_files))
            extra = sorted(set(root_files) - set(DATA_JSON_FILENAMES))
            raise ExportGodotError(f"data_out root files mismatch: missing={missing} extra={extra}")
        expected_map_files = {f"{mid}.data" for mid in EXPECTED_MAP_IDS}
        if set(map_files) != expected_map_files:
            missing = sorted(expected_map_files - set(map_files))
            extra = sorted(set(map_files) - expected_map_files)
            raise ExportGodotError(f"data_out/maps files mismatch: missing={missing} extra={extra}")
        if not (data_root / "maps").is_dir():
            raise ExportGodotError("data_out/maps directory missing")

        assets_files, assets_dirs = _list_tree_entries(assets_root, "assets_out")
        if any("/" not in rel for rel in assets_files):
            raise ExportGodotError("assets_out: unexpected top-level file")
        expected_asset_top_dirs = {
            "audio", "cursors", "fonts", "maps", "models", "terrain", "textures"
        }
        top_dirs = {d for d in assets_dirs if "/" not in d}
        if top_dirs != expected_asset_top_dirs:
            raise ExportGodotError(
                f"assets_out: top-level directories mismatch: "
                f"missing={sorted(expected_asset_top_dirs - top_dirs)} "
                f"extra={sorted(top_dirs - expected_asset_top_dirs)}"
            )
        expected_asset_dirs = set(expected_asset_top_dirs)
        for rel in assets_files:
            parts = rel.split("/")
            for depth in range(1, len(parts)):
                expected_asset_dirs.add("/".join(parts[:depth]))
        if set(assets_dirs) != expected_asset_dirs:
            extra_dirs = sorted(set(assets_dirs) - expected_asset_dirs)
            raise ExportGodotError(f"assets_out: unexpected/empty directories {extra_dirs!r}")
        if licenses_root is not None:
            lic_tree_files, lic_tree_dirs = _list_tree_entries(licenses_root, "licenses_out")
            if lic_tree_dirs or lic_tree_files != ["LICENSE-DejaVu.txt"]:
                raise ExportGodotError(
                    f"licenses_out: exact LICENSE-DejaVu.txt layout required; "
                    f"files={lic_tree_files!r} dirs={lic_tree_dirs!r}"
                )

        loaded_root: Dict[str, Any] = {}
        raw_by_rel: Dict[str, bytes] = {}
        for fname in DATA_JSON_FILENAMES:
            label = f"data_out/{fname}"
            obj, raw = _read_json_canonical(data_root / fname, MAX_DATA_FILE_BYTES, label)
            loaded_root[fname] = obj
            raw_by_rel[fname] = raw
            _scan_text_trademarks(raw.decode("utf-8"), label)
            if fname == "mapped_images.data":
                _require_list(obj, label)
            else:
                doc = _require_mapping(obj, label)
                if _require_int(doc.get("schema_version"), f"{label}.schema_version") != EXPORT_SCHEMA_VERSION:
                    raise ExportGodotError(f"{label}: unsupported schema_version")

        loaded_maps: Dict[str, Any] = {}
        for mid in EXPECTED_MAP_IDS:
            rel = f"maps/{mid}.data"
            label = f"data_out/{rel}"
            obj, raw = _read_json_canonical(
                data_root / "maps" / f"{mid}.data",
                map_exporter.MAX_MAP_FILE_BYTES,
                label,
            )
            loaded_maps[mid] = obj
            raw_by_rel[rel] = raw
            _scan_text_trademarks(raw.decode("utf-8"), label)

        for fname in ("audio_events.data", "mapped_images.data", "cursors.data", "maps_manifest.data"):
            _scan_obj_trademarks(
                loaded_root[fname], f"data_out/{fname}", FORBIDDEN_TRADEMARK_RE
            )

        # 2. Trademark scan on all text-like output files ----------------------
        _scan_tree_trademarks(assets_root, MAX_ASSET_FILE_BYTES, "assets_out")
        _scan_tree_trademarks(data_root, MAX_DATA_FILE_BYTES, "data_out")
        if licenses_root is not None:
            _scan_tree_trademarks(licenses_root, MAX_LICENSE_FILE_BYTES, "licenses_out")

        # 3. Data tables & cross references ------------------------------------
        tables = {fname: loaded_root[fname] for fname in DATA_TABLE_FILENAMES}
        try:
            data_tables.validate_data_tables(tables)
        except ValueError as exc:
            raise ExportGodotError(f"data tables validation failed: {exc}") from exc

        objects = _require_mapping(tables["objects.data"].get("objects"), "objects.data.objects")
        weapons = _require_mapping(tables["weapons.data"].get("weapons"), "weapons.data.weapons")
        upgrades = _require_mapping(tables["upgrades.data"].get("upgrades"), "upgrades.data.upgrades")
        sciences = _require_mapping(tables["sciences.data"].get("sciences"), "sciences.data.sciences")
        powers = _require_mapping(tables["powers.data"].get("powers"), "powers.data.powers")
        factions = _require_mapping(tables["factions.data"].get("factions"), "factions.data.factions")
        campaigns = _require_list(tables["factions.data"].get("campaigns"), "factions.data.campaigns")
        strings = _require_mapping(tables["strings_en.data"].get("strings"), "strings_en.data.strings")
        fx_lists = _require_mapping(tables["fx.data"].get("fx_lists"), "fx.data.fx_lists")
        particle_systems = _require_mapping(
            tables["fx.data"].get("particle_systems"), "fx.data.particle_systems"
        )
        commands_doc = _require_mapping(tables["commands.data"], "commands.data")
        command_buttons = _require_mapping(commands_doc.get("command_buttons"), "commands.data.command_buttons")
        command_sets = _require_mapping(commands_doc.get("command_sets"), "commands.data.command_sets")
        cmd_overrides = _require_mapping(
            commands_doc.get("object_command_set_overrides"),
            "commands.data.object_command_set_overrides",
        )
        max_slots = _require_int(commands_doc.get("max_slots"), "commands.data.max_slots", min_val=1)

        if "GUI:Command&ConquerGenerals" in strings:
            raise ExportGodotError("strings_en.data contains omitted legacy key")
        for skey, sval in strings.items():
            _require_str(skey, "strings_en.data.strings key")
            _require_str(sval, f"strings_en.data.strings[{skey!r}]", nonempty=False)
        _scan_obj_trademarks(strings, "strings_en.data.strings", FORBIDDEN_VALUE_TRADEMARK_RE)

        def _require_str_key(key: object, ctx: str) -> None:
            if not isinstance(key, str) or not key:
                raise ExportGodotError(f"{ctx}: missing string key")
            if key not in strings:
                raise ExportGodotError(f"{ctx}: missing string key {key!r}")

        # Model manifest stems are computed early so object model_glb references
        # can be checked against the exact exported GLB file set.
        model_manifest = gen_models.get_model_manifest()
        expected_model_stems: List[str] = []
        for key in ("buildings", "units", "world"):
            for fname in model_manifest[key]:  # type: ignore[index]
                if not isinstance(fname, str) or not fname.endswith(".w3d"):
                    raise ExportGodotError(f"model manifest entry malformed: {fname!r}")
                stem = fname[:-4]
                if (
                    not _MODEL_STEM_RE.fullmatch(stem)
                    or stem.lower() in RESERVED_DEVICE_STEMS
                ):
                    raise ExportGodotError(f"model manifest invalid stem: {stem!r}")
                expected_model_stems.append(stem)
        expected_model_stems.sort()
        expected_model_set = set(expected_model_stems)
        if len(expected_model_set) != len(expected_model_stems):
            raise ExportGodotError("duplicate model stems in model manifest")
        expected_model_files = {f"{stem}.glb" for stem in expected_model_stems}

        # Commands cross-refs
        for cs_name, slots in command_sets.items():
            slot_list = _require_list(slots, f"command_set {cs_name}")
            if len(slot_list) > max_slots:
                raise ExportGodotError(f"command_set {cs_name}: exceeds max_slots {max_slots}")
            if len(set(slot_list)) != len(slot_list):
                raise ExportGodotError(f"command_set {cs_name}: duplicate buttons")
            for btn in slot_list:
                if not isinstance(btn, str) or btn not in command_buttons:
                    raise ExportGodotError(f"command_set {cs_name}: unknown button {btn!r}")
        for obj_name, cs_name in cmd_overrides.items():
            if obj_name not in objects:
                raise ExportGodotError(f"command set override for unknown object {obj_name!r}")
            if not isinstance(cs_name, str) or cs_name not in command_sets:
                raise ExportGodotError(f"command set override for {obj_name!r} references unknown set {cs_name!r}")

        # Objects additional cross-refs & model GLB refs
        for obj_name, obj in objects.items():
            od = _require_mapping(obj, f"objects.data.objects[{obj_name}]")
            cs_name = od.get("command_set")
            if cs_name:
                if not isinstance(cs_name, str) or cs_name not in command_sets:
                    raise ExportGodotError(f"Object {obj_name}: unknown command_set {cs_name!r}")
            if obj_name != "DefaultThingTemplate":
                _require_str_key(od.get("display_key"), f"Object {obj_name}.display_key")
                model_glb = od.get("model_glb")
                if not isinstance(model_glb, str) or not model_glb:
                    raise ExportGodotError(f"Object {obj_name}: missing model_glb")
                parts = _safe_rel_parts(model_glb, f"Object {obj_name}.model_glb")
                if len(parts) != 2 or parts[0] != "models" or not parts[1].endswith(".glb"):
                    raise ExportGodotError(f"Object {obj_name}: invalid model_glb {model_glb!r}")
                model_file = parts[1]
                model_file_stem = model_file[:-4]
                if (
                    not _MODEL_STEM_RE.fullmatch(model_file_stem)
                    or model_file_stem.lower() in RESERVED_DEVICE_STEMS
                ):
                    raise ExportGodotError(f"Object {obj_name}: invalid model_glb {model_glb!r}")
                model_stem = od.get("model")
                if not isinstance(model_stem, str) or not model_stem:
                    raise ExportGodotError(f"Object {obj_name}: missing model name")
                if model_file != f"{model_stem}.glb":
                    raise ExportGodotError(
                        f"Object {obj_name}: model_glb {model_glb!r} does not match model {model_stem!r}"
                    )
                if model_file not in expected_model_files:
                    raise ExportGodotError(
                        f"Object {obj_name}: model_glb {model_glb!r} has no exported GLB"
                    )

        # Upgrades: all 14 bound in an actual command set & have effects
        if len(upgrades) != 14:
            raise ExportGodotError(f"expected 14 upgrades, got {len(upgrades)}")
        buttons_in_sets = {btn for slots in command_sets.values() for btn in slots}
        for uname, upg in upgrades.items():
            ud = _require_mapping(upg, f"upgrades.data.upgrades[{uname}]")
            effect = _require_mapping(ud.get("effect"), f"Upgrade {uname}.effect")
            if not isinstance(effect.get("kind"), str) or not effect.get("kind"):
                raise ExportGodotError(f"Upgrade {uname}: missing effect kind")
            _require_str_key(ud.get("display_key"), f"Upgrade {uname}.display_key")
            _require_str_key(ud.get("desc_key"), f"Upgrade {uname}.desc_key")
            sites = _require_mapping(ud.get("purchase_sites"), f"Upgrade {uname}.purchase_sites")
            btn = _require_str(sites.get("button"), f"Upgrade {uname}.purchase_sites.button")
            if btn not in buttons_in_sets:
                raise ExportGodotError(f"Upgrade {uname}: purchase button {btn!r} not bound in any CommandSet")
            buildings = _require_list(sites.get("buildings"), f"Upgrade {uname}.purchase_sites.buildings")
            if not buildings:
                raise ExportGodotError(f"Upgrade {uname}: no purchasing buildings")
            for bname in buildings:
                if not isinstance(bname, str) or bname not in objects:
                    raise ExportGodotError(f"Upgrade {uname}: unknown purchase building {bname!r}")
            site_sets = _require_list(sites.get("command_sets"), f"Upgrade {uname}.purchase_sites.command_sets")
            for cs_name in site_sets:
                if not isinstance(cs_name, str) or cs_name not in command_sets:
                    raise ExportGodotError(f"Upgrade {uname}: unknown purchase command_set {cs_name!r}")
            if btn not in command_buttons:
                raise ExportGodotError(f"Upgrade {uname}: unknown purchase button {btn!r}")

        # Sciences: all 9 grantable bound & have handlers
        grantable_names: List[str] = []
        for sname, sci in sciences.items():
            sd = _require_mapping(sci, f"sciences.data.sciences[{sname}]")
            _require_str_key(sd.get("display_key"), f"Science {sname}.display_key")
            _require_str_key(sd.get("desc_key"), f"Science {sname}.desc_key")
            is_grant = _require_bool(sd.get("is_grantable"), f"Science {sname}.is_grantable")
            if not is_grant:
                continue
            grantable_names.append(str(sname))
            side = sd.get("faction_side")
            if not isinstance(side, str) or side not in factions:
                raise ExportGodotError(f"Science {sname}: invalid faction_side {side!r}")
            listing = [
                fname
                for fname, fdef in factions.items()
                if isinstance(fdef, Mapping)
                and isinstance(fdef.get("grantable_sciences"), list)
                and sname in fdef["grantable_sciences"]
            ]
            if listing != [side]:
                raise ExportGodotError(f"Science {sname}: faction grantable_sciences binding mismatch")
            mapped_power = sd.get("mapped_power")
            passive = sd.get("passive_effect")
            has_power = mapped_power is not None
            has_passive = passive is not None
            if has_power == has_passive:
                raise ExportGodotError(f"Science {sname}: must have exactly one of mapped_power/passive_effect")
            if has_power:
                if not isinstance(mapped_power, str) or mapped_power not in powers:
                    raise ExportGodotError(f"Science {sname}: unknown mapped_power {mapped_power!r}")
            else:
                expected_passive = PASSIVE_SCIENCE_EFFECTS.get(sname)
                if expected_passive is None or passive != expected_passive:
                    raise ExportGodotError(f"Science {sname}: unregistered/mismatched passive_effect")
        if len(grantable_names) != 9:
            raise ExportGodotError(f"expected 9 grantable sciences, got {len(grantable_names)}")
        for fname, fdef in factions.items():
            fd = _require_mapping(fdef, f"factions.data.factions[{fname}]")
            for field in ("display_key", "desc_key"):
                _require_str_key(fd.get(field), f"Faction {fname}.{field}")
            g_sci = _require_list(fd.get("grantable_sciences"), f"Faction {fname}.grantable_sciences")
            if len(g_sci) != 3:
                raise ExportGodotError(f"Faction {fname}: expected 3 grantable sciences")
            for s in g_sci:
                if s not in sciences:
                    raise ExportGodotError(f"Faction {fname}: unknown grantable science {s!r}")

        for pname, pw in powers.items():
            pd = _require_mapping(pw, f"powers.data.powers[{pname}]")
            for field in ("display_key", "desc_key"):
                _require_str_key(pd.get(field), f"Power {pname}.{field}")

        # 4. Models -------------------------------------------------------------
        models_dir = assets_root / "models"
        model_files = _list_files(models_dir, "assets_out/models")
        if _list_dirs(models_dir, "assets_out/models"):
            raise ExportGodotError("assets_out/models: unexpected subdirectories")
        actual_model_files = set(model_files)
        if actual_model_files != expected_model_files:
            missing = sorted(expected_model_files - actual_model_files)
            extra = sorted(actual_model_files - expected_model_files)
            raise ExportGodotError(f"models directory mismatch: missing={missing} extra={extra}")
        animated_models = 0
        model_texture_refs: List[Tuple[str, str]] = []
        for stem in expected_model_stems:
            glb_path = models_dir / f"{stem}.glb"
            raw = _read_bytes_bounded(glb_path, MAX_ASSET_FILE_BYTES, f"model {stem}")
            try:
                gltf, _bin = glb_writer.parse_glb_bytes(raw)
            except ValueError as exc:
                raise ExportGodotError(f"model {stem}: invalid GLB: {exc}") from exc
            if not isinstance(gltf, Mapping):
                raise ExportGodotError(f"model {stem}: parsed GLB JSON not a mapping")
            gltf_materials = gltf.get("materials", [])
            if gltf_materials is None:
                gltf_materials = []
            if not isinstance(gltf_materials, list):
                raise ExportGodotError(f"model {stem}: GLB materials is not a list")
            for m_idx, mat in enumerate(gltf_materials):
                mm = _require_mapping(mat, f"model {stem}.materials[{m_idx}]")
                extras = mm.get("extras")
                if extras is None:
                    continue
                em = _require_mapping(extras, f"model {stem}.materials[{m_idx}].extras")
                tex_name = em.get("lc_texture")
                if tex_name is None:
                    continue
                if not isinstance(tex_name, str):
                    raise ExportGodotError(
                        f"model {stem}.materials[{m_idx}]: lc_texture must be string/null"
                    )
                mt = _PNG_NAME_RE.fullmatch(tex_name)
                if not mt or mt.group(1) in RESERVED_DEVICE_STEMS:
                    raise ExportGodotError(
                        f"model {stem}.materials[{m_idx}]: invalid lc_texture {tex_name!r}"
                    )
                model_texture_refs.append((stem, tex_name))
            if stem.startswith("ui_"):
                anims = gltf.get("animations")
                if not isinstance(anims, list) or len(anims) != 4:
                    raise ExportGodotError(f"infantry model {stem}: expected exactly 4 animation clips")
                clip_names = []
                for anim in anims:
                    am = _require_mapping(anim, f"model {stem}.animation")
                    clip_names.append(_require_str(am.get("name"), f"model {stem}.animation.name"))
                if sorted(clip_names) != ["Die", "Fire", "Idle", "Walk"]:
                    raise ExportGodotError(f"infantry model {stem}: invalid clip names {clip_names!r}")
                animated_models += 1

        # 5. Textures & mapped images -------------------------------------------
        mapped_images = _require_list(loaded_root["mapped_images.data"], "mapped_images.data")
        mapped_by_name: Dict[str, Mapping] = {}
        seen_mapped_lower: set[str] = set()
        png_dims: Dict[str, Tuple[int, int]] = {}
        for stem, tex_name in model_texture_refs:
            _decode_png_cached(
                png_dims,
                assets_root / "textures" / tex_name,
                f"model {stem} texture {tex_name}",
            )
        for idx, entry in enumerate(mapped_images):
            ectx = f"mapped_images.data[{idx}]"
            em = _require_mapping(entry, ectx)
            mname = _require_str(em.get("name"), f"{ectx}.name")
            if mname in mapped_by_name or mname.lower() in seen_mapped_lower:
                raise ExportGodotError(f"{ectx}: duplicate MappedImage name {mname!r}")
            mapped_by_name[mname] = em
            seen_mapped_lower.add(mname.lower())
            tex_rel = _require_str(em.get("texture"), f"{ectx}.texture")
            mtex = _MAPPED_TEXTURE_RE.fullmatch(tex_rel)
            if not mtex or mtex.group(1) in RESERVED_DEVICE_STEMS:
                raise ExportGodotError(f"{ectx}: invalid texture path {tex_rel!r}")
            tex_w = _require_int(em.get("texture_width"), f"{ectx}.texture_width", min_val=1)
            tex_h = _require_int(em.get("texture_height"), f"{ectx}.texture_height", min_val=1)
            left = _require_int(em.get("left"), f"{ectx}.left", min_val=0)
            top = _require_int(em.get("top"), f"{ectx}.top", min_val=0)
            right = _require_int(em.get("right"), f"{ectx}.right", min_val=0)
            bottom = _require_int(em.get("bottom"), f"{ectx}.bottom", min_val=0)
            width = _require_int(em.get("width"), f"{ectx}.width", min_val=1)
            height = _require_int(em.get("height"), f"{ectx}.height", min_val=1)
            if not (0 <= left < right <= tex_w) or not (0 <= top < bottom <= tex_h):
                raise ExportGodotError(f"{ectx}: invalid atlas rect")
            if width != right - left or height != bottom - top:
                raise ExportGodotError(f"{ectx}: width/height mismatch with rect")
            tex_path = _safe_join(assets_root, tex_rel, f"{ectx}.texture")
            dims = _decode_png_cached(png_dims, tex_path, f"{ectx}.texture")
            if dims != (tex_w, tex_h):
                raise ExportGodotError(
                    f"{ectx}: PNG dims {dims} != declared {tex_w}x{tex_h}"
                )

        def _require_mapped_ref(name: object, ctx: str) -> None:
            if not isinstance(name, str) or not name or name not in mapped_by_name:
                raise ExportGodotError(f"{ctx}: unresolved MappedImage reference {name!r}")

        for bname, btn in command_buttons.items():
            bd = _require_mapping(btn, f"commands.data.command_buttons[{bname}]")
            _require_mapped_ref(bd.get("image"), f"CommandButton {bname}.image")
        for uname, upg in upgrades.items():
            ud = _require_mapping(upg, f"Upgrades[{uname}]")
            _require_mapped_ref(ud.get("button_image"), f"Upgrade {uname}.button_image")
        for pname, pw in powers.items():
            pd = _require_mapping(pw, f"Powers[{pname}]")
            _require_mapped_ref(pd.get("cameo"), f"Power {pname}.cameo")
        for sname, sci in sciences.items():
            sd = _require_mapping(sci, f"Sciences[{sname}]")
            _require_mapped_ref(sd.get("cameo"), f"Science {sname}.cameo")
        for fname, fdef in factions.items():
            fd = _require_mapping(fdef, f"Factions[{fname}]")
            for field in ("emblem_image", "load_image", "portrait_image", "score_image"):
                _require_mapped_ref(fd.get(field), f"Faction {fname}.{field}")

        for rel in assets_files:
            if rel.startswith("textures/"):
                rest = rel[len("textures/"):]
                mt = _PNG_NAME_RE.fullmatch(rest)
                if not mt or mt.group(1) in RESERVED_DEVICE_STEMS:
                    raise ExportGodotError(f"assets_out/textures: non-canonical texture file {rel!r}")

        for ps_name, ps in particle_systems.items():
            pd = _require_mapping(ps, f"fx.data.particle_systems[{ps_name}]")
            tex_name = _require_str(pd.get("texture"), f"ParticleSystem {ps_name}.texture")
            mt = _PNG_NAME_RE.fullmatch(tex_name)
            if not mt or mt.group(1) in RESERVED_DEVICE_STEMS:
                raise ExportGodotError(f"ParticleSystem {ps_name}: invalid texture {tex_name!r}")
            _decode_png_cached(
                png_dims,
                assets_root / "textures" / tex_name,
                f"ParticleSystem {ps_name}.texture",
            )

        # 6. Audio --------------------------------------------------------------
        audio_files = [
            f"audio/{rel}"
            for rel in _list_files(assets_root / "audio", "assets_out/audio")
        ]
        audio_set = set(audio_files)
        for rel in audio_files:
            raw = _read_bytes_bounded(
                assets_root.joinpath(*rel.split("/")), MAX_ASSET_FILE_BYTES, f"audio {rel}"
            )
            wav_match = _AUDIO_WAV_RE.fullmatch(rel)
            mp3_match = _AUDIO_MP3_RE.fullmatch(rel)
            if wav_match is not None:
                if wav_match.group(2) in RESERVED_DEVICE_STEMS:
                    raise ExportGodotError(f"audio {rel}: reserved device stem")
                try:
                    media_exporter.validate_wav_bytes(raw)
                except ValueError as exc:
                    raise ExportGodotError(f"audio {rel}: invalid WAV: {exc}") from exc
            elif mp3_match is not None:
                if mp3_match.group(1) in RESERVED_DEVICE_STEMS:
                    raise ExportGodotError(f"audio {rel}: reserved device stem")
                try:
                    media_exporter.validate_mp3_bytes(raw)
                except ValueError as exc:
                    raise ExportGodotError(f"audio {rel}: invalid MP3: {exc}") from exc
            else:
                raise ExportGodotError(f"audio {rel}: non-canonical audio path/extension")

        audio_events = _require_mapping(loaded_root["audio_events.data"], "audio_events.data")
        sound_effects = _require_mapping(
            audio_events.get("sound_effects"), "audio_events.data.sound_effects"
        )
        speech = _require_mapping(audio_events.get("speech"), "audio_events.data.speech")
        eva = _require_mapping(audio_events.get("eva"), "audio_events.data.eva")
        music = _require_mapping(audio_events.get("music"), "audio_events.data.music")
        misc_audio = _require_mapping(audio_events.get("misc_audio"), "audio_events.data.misc_audio")

        for ev_name, ev in sound_effects.items():
            ed = _require_mapping(ev, f"audio_events.sound_effects[{ev_name}]")
            files = _require_list(ed.get("files"), f"audio_events.sound_effects[{ev_name}].files")
            if not files:
                raise ExportGodotError(f"audio_events.sound_effects[{ev_name}]: empty files list")
            for rel in files:
                if not isinstance(rel, str) or rel not in audio_set:
                    raise ExportGodotError(
                        f"audio_events.sound_effects[{ev_name}]: missing file {rel!r}"
                    )
        for ev_name, ev in speech.items():
            ed = _require_mapping(ev, f"audio_events.speech[{ev_name}]")
            rel = _require_str(ed.get("file"), f"audio_events.speech[{ev_name}].file")
            if rel not in audio_set:
                raise ExportGodotError(f"audio_events.speech[{ev_name}]: missing file {rel!r}")
        for ev_name, ev in music.items():
            ed = _require_mapping(ev, f"audio_events.music[{ev_name}]")
            rel = _require_str(ed.get("file"), f"audio_events.music[{ev_name}].file")
            if rel not in audio_set:
                raise ExportGodotError(f"audio_events.music[{ev_name}]: missing file {rel!r}")
        for ev_name, ev in eva.items():
            ed = _require_mapping(ev, f"audio_events.eva[{ev_name}]")
            side_sounds = _require_mapping(
                ed.get("side_sounds"), f"audio_events.eva[{ev_name}].side_sounds"
            )
            for side, names in side_sounds.items():
                if side not in ("America", "China", "GLA"):
                    raise ExportGodotError(f"audio_events.eva[{ev_name}]: unknown side {side!r}")
                for sname in _require_list(names, f"audio_events.eva[{ev_name}].{side}"):
                    if not isinstance(sname, str) or sname not in speech:
                        raise ExportGodotError(
                            f"audio_events.eva[{ev_name}]: unknown speech event {sname!r}"
                        )
        for ev_name, target in misc_audio.items():
            if not isinstance(target, str) or target not in sound_effects:
                raise ExportGodotError(
                    f"audio_events.misc_audio[{ev_name}]: unknown sound effect {target!r}"
                )

        for wname, wp in weapons.items():
            wd = _require_mapping(wp, f"weapons.data.weapons[{wname}]")
            fs = wd.get("fire_sound")
            if fs is not None and (not isinstance(fs, str) or fs not in sound_effects):
                raise ExportGodotError(f"Weapon {wname}: unknown fire_sound {fs!r}")
        for fx_name, fx in fx_lists.items():
            fd = _require_mapping(fx, f"fx.data.fx_lists[{fx_name}]")
            for sname in _require_list(fd.get("sounds"), f"FXList {fx_name}.sounds"):
                if not isinstance(sname, str) or sname not in sound_effects:
                    raise ExportGodotError(f"FXList {fx_name}: unknown sound {sname!r}")
        for obj_name, obj in objects.items():
            od = _require_mapping(obj, f"objects[{obj_name}]")
            for field in ("voice_attack", "voice_move", "voice_select"):
                v = od.get(field)
                if v is not None and (not isinstance(v, str) or v not in sound_effects):
                    raise ExportGodotError(f"Object {obj_name}: unknown {field} {v!r}")
        for pname, pw in powers.items():
            pd = _require_mapping(pw, f"Powers[{pname}]")
            snd = pd.get("initiate_sound")
            if snd is not None and (not isinstance(snd, str) or snd not in sound_effects):
                raise ExportGodotError(f"Power {pname}: unknown initiate_sound {snd!r}")
        for fname, fdef in factions.items():
            fd = _require_mapping(fdef, f"Factions[{fname}]")
            for field in ("ambient_music", "combat_music", "score_music"):
                track = fd.get(field)
                if not isinstance(track, str) or track not in music:
                    raise ExportGodotError(f"Faction {fname}: unknown {field} {track!r}")

        # 7. Cursors ------------------------------------------------------------
        cursors_doc = _require_mapping(loaded_root["cursors.data"], "cursors.data")
        cursor_entries = _require_list(cursors_doc.get("cursors"), "cursors.data.cursors")
        expected_cursor_names = set(roster.CURSOR_NAMES)
        cursor_names_seen: List[str] = []
        cursor_frame_files: set[str] = set()
        total_cursor_frames = 0
        for idx, cur in enumerate(cursor_entries):
            cctx = f"cursors.data.cursors[{idx}]"
            cm = _require_mapping(cur, cctx)
            cname = _require_str(cm.get("name"), f"{cctx}.name")
            if cname in cursor_names_seen:
                raise ExportGodotError(f"{cctx}: duplicate cursor name {cname!r}")
            cursor_names_seen.append(cname)
            width = _require_int(cm.get("width"), f"{cctx}.width", min_val=1)
            height = _require_int(cm.get("height"), f"{cctx}.height", min_val=1)
            hx = _require_int(cm.get("hotspot_x"), f"{cctx}.hotspot_x", min_val=0)
            hy = _require_int(cm.get("hotspot_y"), f"{cctx}.hotspot_y", min_val=0)
            if hx >= width or hy >= height:
                raise ExportGodotError(f"{cctx}: hotspot outside cursor dimensions")
            frames = _require_list(cm.get("frames"), f"{cctx}.frames")
            if not frames:
                raise ExportGodotError(f"{cctx}: empty frames list")
            lower_name = cname.lower()
            if not STEM_RE.fullmatch(lower_name):
                raise ExportGodotError(f"{cctx}: non-canonical cursor name {cname!r}")
            for f_idx, frame_rel in enumerate(frames):
                expected_rel = f"cursors/{lower_name}/frame_{f_idx}.png"
                if frame_rel != expected_rel:
                    raise ExportGodotError(f"{cctx}.frames[{f_idx}]: expected {expected_rel!r}")
                fp = _safe_join(assets_root, frame_rel, f"{cctx}.frames[{f_idx}]")
                dims = _decode_png_cached(png_dims, fp, f"{cctx}.frames[{f_idx}]")
                if dims != (width, height):
                    raise ExportGodotError(f"{cctx}.frames[{f_idx}]: PNG dims {dims} != {width}x{height}")
                cursor_frame_files.add(str(frame_rel))
                total_cursor_frames += 1
            default_frame = _require_int(
                cm.get("default_frame"), f"{cctx}.default_frame", min_val=0
            )
            if default_frame >= len(frames):
                raise ExportGodotError(f"{cctx}: default_frame out of range")
            seq = _require_list(cm.get("sequence"), f"{cctx}.sequence")
            if not seq:
                raise ExportGodotError(f"{cctx}: empty sequence")
            for s_idx, seq_val in enumerate(seq):
                val = _require_int(seq_val, f"{cctx}.sequence[{s_idx}]", min_val=0)
                if val >= len(frames):
                    raise ExportGodotError(f"{cctx}: sequence index {val} out of range")
            step_jiffies = _require_list(cm.get("step_jiffies"), f"{cctx}.step_jiffies")
            for st_idx, sv in enumerate(step_jiffies):
                _require_int(sv, f"{cctx}.step_jiffies[{st_idx}]", min_val=0)
            _require_int(cm.get("jiffies"), f"{cctx}.jiffies", min_val=1)
            fps = cm.get("fps")
            if isinstance(fps, bool) or not isinstance(fps, (int, float)) or not (fps > 0):
                raise ExportGodotError(f"{cctx}: invalid fps {fps!r}")
        if set(cursor_names_seen) != expected_cursor_names or len(cursor_names_seen) != len(expected_cursor_names):
            missing = sorted(expected_cursor_names - set(cursor_names_seen))
            extra = sorted(set(cursor_names_seen) - expected_cursor_names)
            raise ExportGodotError(f"cursor roster mismatch: missing={missing} extra={extra}")
        default_cursor = _require_str(cursors_doc.get("default_cursor"), "cursors.data.default_cursor")
        if default_cursor not in cursor_names_seen:
            raise ExportGodotError(f"cursors.data: default_cursor {default_cursor!r} not in roster")
        actual_cursor_pngs = {
            f"cursors/{rel}"
            for rel in _list_files(assets_root / "cursors", "assets_out/cursors")
        }
        if actual_cursor_pngs != cursor_frame_files:
            missing = sorted(cursor_frame_files - actual_cursor_pngs)
            extra = sorted(actual_cursor_pngs - cursor_frame_files)
            raise ExportGodotError(f"cursors PNG tree mismatch: missing={missing} extra={extra}")
        actual_cursor_dirs = set(_list_dirs(assets_root / "cursors", "assets_out/cursors"))
        expected_cursor_dirs = {str(c["name"]).lower() for c in cursor_entries}
        if actual_cursor_dirs != expected_cursor_dirs:
            raise ExportGodotError(
                f"cursors directory tree mismatch: "
                f"missing={sorted(expected_cursor_dirs - actual_cursor_dirs)} "
                f"extra={sorted(actual_cursor_dirs - expected_cursor_dirs)}"
            )

        # 8. Maps ---------------------------------------------------------------
        try:
            map_exporter.validate_maps_data(loaded_maps)
            map_exporter.validate_maps_manifest(loaded_root["maps_manifest.data"], loaded_maps)
        except ValueError as exc:
            raise ExportGodotError(f"maps validation failed: {exc}") from exc
        manifest_doc = _require_mapping(loaded_root["maps_manifest.data"], "maps_manifest.data")
        manifest_entries = _require_list(manifest_doc.get("maps"), "maps_manifest.data.maps")
        manifest_by_id: Dict[str, Mapping] = {}
        for entry in manifest_entries:
            em = _require_mapping(entry, "maps_manifest entry")
            manifest_by_id[str(em["id"])] = em
        for mid in EXPECTED_MAP_IDS:
            em = manifest_by_id[mid]
            map_doc = _require_mapping(loaded_maps[mid], f"map {mid}")
            data_rel = _require_str(em["data_path"], f"manifest {mid}.data_path")
            if data_rel not in raw_by_rel:
                raise ExportGodotError(f"manifest {mid}: missing data file {data_rel!r}")
            if hashlib.sha256(raw_by_rel[data_rel]).hexdigest() != em["data_sha256"]:
                raise ExportGodotError(f"manifest {mid}: data_sha256 mismatch")
            for field, path_field, expected_dim in (
                ("preview_sha256", "preview_path", 128),
                ("minimap_sha256", "minimap_path", 256),
            ):
                rel = _require_str(em[path_field], f"manifest {mid}.{path_field}")
                p = _safe_join(assets_root, rel, f"manifest {mid}.{path_field}")
                raw_png = _read_bytes_bounded(p, MAX_ASSET_FILE_BYTES, f"map {mid} {path_field}")
                if hashlib.sha256(raw_png).hexdigest() != em[field]:
                    raise ExportGodotError(f"manifest {mid}: {field} mismatch")
                dims = _decode_png_cached(png_dims, p, f"map {mid} {path_field}")
                if dims != (expected_dim, expected_dim):
                    raise ExportGodotError(
                        f"manifest {mid}: {path_field} dims {dims} != {expected_dim}x{expected_dim}"
                    )
            display_key = _require_str(map_doc.get("display_key"), f"map {mid}.display_key")
            if display_key not in strings:
                raise ExportGodotError(f"map {mid}: display_key {display_key!r} missing from strings")
            for obj in _require_list(map_doc.get("objects"), f"map {mid}.objects"):
                od = _require_mapping(obj, f"map {mid}.object")
                tmpl = _require_str(od.get("template"), f"map {mid}.object.template")
                if tmpl == "DefaultThingTemplate" or tmpl not in objects:
                    raise ExportGodotError(f"map {mid}: unspawnable object template {tmpl!r}")
            for tc in _require_list(map_doc.get("terrain_classes"), f"map {mid}.terrain_classes"):
                td = _require_mapping(tc, f"map {mid}.terrain_class")
                trel = _require_str(td.get("texture"), f"map {mid}.terrain_class.texture")
                if not _TERRAIN_TEXTURE_RE.fullmatch(trel):
                    raise ExportGodotError(f"map {mid}: invalid terrain texture path {trel!r}")
                _decode_png_cached(
                    png_dims,
                    _safe_join(assets_root, trel, f"map {mid}.terrain_class.texture"),
                    f"map {mid} terrain texture",
                )
        expected_map_asset_files: set[str] = set()
        expected_map_asset_dirs: set[str] = set()
        expected_terrain_textures: set[str] = set()
        for mid in EXPECTED_MAP_IDS:
            expected_map_asset_files.add(f"maps/{mid}/preview.png")
            expected_map_asset_files.add(f"maps/{mid}/minimap.png")
            expected_map_asset_dirs.add(f"maps/{mid}")
        actual_map_assets = {rel for rel in assets_files if rel.startswith("maps/")}
        if actual_map_assets != expected_map_asset_files:
            raise ExportGodotError(
                f"assets_out/maps files mismatch: missing={sorted(expected_map_asset_files - actual_map_assets)} "
                f"extra={sorted(actual_map_assets - expected_map_asset_files)}"
            )
        actual_map_dirs = {rel for rel in assets_dirs if rel.startswith("maps/")}
        if actual_map_dirs != expected_map_asset_dirs:
            raise ExportGodotError(
                f"assets_out/maps dirs mismatch: missing={sorted(expected_map_asset_dirs - actual_map_dirs)} "
                f"extra={sorted(actual_map_dirs - expected_map_asset_dirs)}"
            )
        for mid in EXPECTED_MAP_IDS:
            md = _require_mapping(loaded_maps[mid], f"map {mid}")
            for tc in _require_list(md.get("terrain_classes"), f"map {mid}.terrain_classes"):
                td = _require_mapping(tc, f"map {mid}.terrain_class")
                expected_terrain_textures.add(
                    _require_str(td.get("texture"), f"map {mid}.terrain_class.texture")
                )
        actual_terrain_files = {rel for rel in assets_files if rel.startswith("terrain/")}
        if actual_terrain_files != expected_terrain_textures:
            raise ExportGodotError(
                f"assets_out/terrain files mismatch: "
                f"missing={sorted(expected_terrain_textures - actual_terrain_files)} "
                f"extra={sorted(actual_terrain_files - expected_terrain_textures)}"
            )

        for camp in campaigns:
            cd = _require_mapping(camp, f"factions.data.campaigns[{camp}]")
            for mission in _require_list(cd.get("missions"), "campaign.missions"):
                md = _require_mapping(mission, "campaign.mission")
                mission_map_id = _require_str(md.get("map_id"), "campaign.mission.map_id")
                resolved_key = mission_map_id.lower()
                resolved_map = loaded_maps.get(resolved_key)
                if resolved_map is None or not isinstance(resolved_map, Mapping):
                    raise ExportGodotError(f"campaign mission references unknown map {mission_map_id!r}")
                if mission_map_id not in (resolved_map.get("id"), resolved_map.get("name")):
                    raise ExportGodotError(f"campaign mission references unknown map {mission_map_id!r}")
                if resolved_map.get("is_campaign") is not True:
                    raise ExportGodotError(
                        f"campaign mission references non-campaign map {mission_map_id!r}"
                    )

        # 9. Fonts & licenses ---------------------------------------------------
        fonts_dir = assets_root / "fonts"
        font_files = _list_files(fonts_dir, "assets_out/fonts")
        if "dejavu_sans.ttf" not in font_files:
            raise ExportGodotError("required font dejavu_sans.ttf missing")
        allowed_font_files = {
            "dejavu_sans.ttf",
            "dejavu_sans_bold.ttf",
            "dejavu_sans_mono.ttf",
        }
        if not set(font_files).issubset(allowed_font_files):
            raise ExportGodotError(
                f"fonts directory contains unexpected files: {sorted(set(font_files) - allowed_font_files)!r}"
            )
        for rel in font_files:
            parts = rel.split("/")
            if len(parts) != 1 or rel not in allowed_font_files:
                raise ExportGodotError(f"fonts directory contains non-canonical file {rel!r}")
            raw_font = _read_bytes_bounded(fonts_dir / rel, MAX_ASSET_FILE_BYTES, f"font {rel}")
            try:
                media_exporter.validate_ttf_bytes(raw_font)
            except ValueError as exc:
                raise ExportGodotError(f"font {rel}: invalid TTF: {exc}") from exc
        if licenses_root is not None:
            lic_path = licenses_root / "LICENSE-DejaVu.txt"
            raw_lic = _read_bytes_bounded(lic_path, MAX_LICENSE_FILE_BYTES, "LICENSE-DejaVu.txt")
            if b"\x00" in raw_lic:
                raise ExportGodotError("LICENSE-DejaVu.txt: embedded NUL byte")
            if b"\r" in raw_lic:
                raise ExportGodotError("LICENSE-DejaVu.txt: CR byte found (pure LF required)")
            try:
                lic_text = raw_lic.decode("utf-8", errors="strict")
            except UnicodeDecodeError as exc:
                raise ExportGodotError(f"LICENSE-DejaVu.txt: invalid UTF-8: {exc}") from exc
            if not lic_text.strip():
                raise ExportGodotError("LICENSE-DejaVu.txt: empty license text")
            _scan_text_trademarks(lic_text, "LICENSE-DejaVu.txt")

        def _count_pngs(rel_dir: str) -> int:
            files = _list_files(assets_root / rel_dir, f"assets_out/{rel_dir}")
            return sum(1 for rel in files if rel.lower().endswith(".png"))

        summary: Dict[str, object] = {
            "animated_models": animated_models,
            "audio_files": len(audio_files),
            "cursor_frames": total_cursor_frames,
            "cursors": len(cursor_entries),
            "data_files": TOTAL_DATA_FILES,
            "maps": len(loaded_maps),
            "mapped_images": len(mapped_images),
            "models": len(expected_model_stems),
            "terrain_textures": _count_pngs("terrain"),
            "textures": _count_pngs("textures"),
        }
        return summary
    except ExportGodotError:
        raise
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        AttributeError,
        ArithmeticError,
        OverflowError,
        RecursionError,
    ) as exc:
        raise ExportGodotError(f"export tree validation failed: {exc}") from exc


# ---------------------------------------------------------------------------
# Deterministic tree hashing
# ---------------------------------------------------------------------------

def compute_export_tree_hashes(
    assets_out: Path,
    data_out: Path,
    licenses_out: Optional[Path] = None,
) -> Dict[str, str]:
    """Return sorted `{prefix/rel: sha256}` for all files under the output roots."""
    try:
        roots: List[Tuple[str, Path, int]] = [
            ("assets", _validate_input_root(assets_out, "assets_out"), MAX_ASSET_FILE_BYTES),
            ("data", _validate_input_root(data_out, "data_out"), MAX_DATA_FILE_BYTES),
        ]
        if licenses_out is not None:
            roots.append(
                ("licenses", _validate_input_root(licenses_out, "licenses_out"), MAX_LICENSE_FILE_BYTES)
            )
        out: Dict[str, str] = {}
        for prefix, root, limit in roots:
            for rel in _list_files(root, prefix):
                raw = _read_bytes_bounded(root.joinpath(*rel.split("/")), limit, f"{prefix}/{rel}")
                out[f"{prefix}/{rel}"] = hashlib.sha256(raw).hexdigest()
        return {k: out[k] for k in sorted(out)}
    except ExportGodotError:
        raise
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        AttributeError,
        ArithmeticError,
        OverflowError,
        RecursionError,
    ) as exc:
        raise ExportGodotError(f"failed computing export tree hashes: {exc}") from exc


# ---------------------------------------------------------------------------
# Staging + atomic commit
# ---------------------------------------------------------------------------

def _resolve_dir_ci(root: Path, parts: Sequence[str], label: str) -> Path:
    def _walk(cur: Path, idx: int) -> List[Path]:
        if idx == len(parts):
            return [cur]
        try:
            entries = sorted(cur.iterdir(), key=lambda p: (p.name.lower(), p.name))
        except (OSError, ValueError, TypeError) as exc:
            raise ExportGodotError(f"failed listing {label} directory {cur!r}: {exc}") from exc
        matches = [p for p in entries if p.name.lower() == parts[idx].lower()]
        found: List[Path] = []
        for candidate in matches:
            if _is_reparse_or_junction(candidate):
                raise ExportGodotError(f"{label}: symlink/reparse directory rejected: {candidate!r}")
            if not candidate.is_dir():
                continue
            found.extend(_walk(candidate, idx + 1))
        return found

    resolutions = _walk(root, 0)
    if not resolutions:
        raise ExportGodotError(f"{label} directory missing: {'/'.join(parts)} under {root!r}")
    if len(resolutions) > 1:
        raise ExportGodotError(
            f"{label}: ambiguous case-folded directories for {'/'.join(parts)!r}: "
            f"{[str(p) for p in resolutions]!r}"
        )
    return resolutions[0]


def _resolve_dir_exact(root: Path, parts: Sequence[str], label: str) -> Path:
    cur = root
    for part in parts:
        try:
            entries = sorted(cur.iterdir(), key=lambda p: (p.name.lower(), p.name))
        except (OSError, ValueError, TypeError) as exc:
            raise ExportGodotError(f"failed listing {label} directory {cur!r}: {exc}") from exc
        matches = [p for p in entries if p.name == part]
        if not matches:
            case_matches = [p.name for p in entries if p.name.lower() == part.lower()]
            if case_matches:
                raise ExportGodotError(
                    f"{label}: path segment {part!r} has non-canonical casing {case_matches!r} "
                    f"(required by fixed exporter path) under {cur!r}"
                )
            raise ExportGodotError(f"{label} directory missing: {part!r} under {cur!r}")
        if len(matches) > 1:
            raise ExportGodotError(f"{label}: duplicate exact directory entries under {cur!r}")
        candidate = matches[0]
        if _is_reparse_or_junction(candidate):
            raise ExportGodotError(f"{label}: symlink/reparse directory rejected: {candidate!r}")
        try:
            st = os.lstat(candidate)
        except OSError as exc:
            raise ExportGodotError(f"{label}: failed lstat on {candidate!r}: {exc}") from exc
        if not stat.S_ISDIR(st.st_mode):
            raise ExportGodotError(f"{label}: expected directory at {candidate!r}")
        cur = candidate
    return cur


_FONT_FILENAMES_LOWER = frozenset(
    {"dejavusans.ttf", "dejavusans-bold.ttf", "dejavusansmono.ttf"}
)


def _validate_font_dir_entries(font_dir: Path, label: str) -> None:
    try:
        entries = sorted(font_dir.iterdir(), key=lambda p: (p.name.lower(), p.name))
    except (OSError, ValueError, TypeError) as exc:
        raise ExportGodotError(f"failed listing {label} directory {font_dir!r}: {exc}") from exc
    for entry in entries:
        if entry.name.lower() not in _FONT_FILENAMES_LOWER:
            continue
        if _is_reparse_or_junction(entry):
            raise ExportGodotError(
                f"{label}: symlink/reparse font file rejected: {entry!r}"
            )
        try:
            entry.resolve(strict=True).relative_to(font_dir)
        except (OSError, ValueError) as exc:
            raise ExportGodotError(
                f"{label}: font file escapes directory: {entry!r}"
            ) from exc


def _ensure_parent_dirs(directory: Path, created_dirs: List[Path], label: str) -> None:
    _reject_symlink_or_junction(directory, label, check_ancestors=True)
    chain: List[Path] = []
    cur = directory
    while not cur.exists():
        chain.append(cur)
        parent = cur.parent
        if parent == cur:
            break
        cur = parent
    for d in reversed(chain):
        _reject_symlink_or_junction(d, label, check_ancestors=True)
        if d.exists():
            if not d.is_dir():
                raise ExportGodotError(f"{label} path exists and is not a directory: {d!r}")
            continue
        try:
            os.mkdir(d)
            created_dirs.append(d)
        except OSError as exc:
            raise ExportGodotError(f"failed creating parent directory {d!r}: {exc}") from exc
    if not directory.is_dir():
        raise ExportGodotError(f"{label} directory missing after creation: {directory!r}")


def _rmtree_safe(path: Path, label: str) -> None:
    if not path.exists():
        return
    if _is_reparse_or_junction(path):
        raise ExportGodotError(f"{label}: refusing to delete symlink/reparse path {path!r}")
    if path.is_dir():
        shutil.rmtree(str(path))
    else:
        path.unlink()


def _commit_staged_dirs(
    pairs: List[Tuple[Path, Path]],
    token: str,
) -> None:
    """Replace final dirs with staged dirs, restoring originals if anything fails."""
    backups: List[Tuple[Path, Path]] = []
    installed_no_backup: List[Path] = []
    try:
        for stage_dir, final_dir in pairs:
            if final_dir.exists():
                _reject_symlink_or_junction(final_dir, "output root")
                if not final_dir.is_dir():
                    raise ExportGodotError(f"output root is not a directory: {final_dir!r}")
                backup = final_dir.parent / f".{final_dir.name}.bak.{os.getpid()}.{token}"
                if backup.exists() or _is_reparse_or_junction(backup):
                    raise ExportGodotError(f"stale backup path exists: {backup!r}")
                os.replace(str(final_dir), str(backup))
                backups.append((final_dir, backup))
            else:
                installed_no_backup.append(final_dir)
            os.replace(str(stage_dir), str(final_dir))
    except ExportGodotError as exc:
        rollback_errors = _rollback_commit(backups, installed_no_backup)
        if rollback_errors:
            raise ExportGodotError(f"{exc}; rollback errors: {rollback_errors}") from exc
        raise
    except (OSError, ValueError, TypeError) as exc:
        rollback_errors = _rollback_commit(backups, installed_no_backup)
        suffix = f"; rollback errors: {rollback_errors}" if rollback_errors else ""
        raise ExportGodotError(
            f"failed committing export directories: {exc}{suffix}"
        ) from exc
    else:
        # Commit succeeded: backup cleanup is best-effort and must never turn a
        # successful commit into a reported failure with mutated outputs.
        for _final, backup in backups:
            try:
                if backup.exists() and not _is_reparse_or_junction(backup):
                    try:
                        _rmtree_safe(backup, "backup cleanup")
                    except (OSError, ExportGodotError):
                        if backup.is_dir():
                            shutil.rmtree(str(backup))
                        else:
                            backup.unlink()
            except (OSError, ExportGodotError):
                pass


def _remove_path_for_rollback(path: Path, label: str) -> bool:
    if not path.exists() and not _is_reparse_or_junction(path):
        return True
    try:
        _rmtree_safe(path, label)
        return True
    except (OSError, ExportGodotError):
        pass
    try:
        if _is_reparse_or_junction(path):
            return False
        if path.is_dir():
            shutil.rmtree(str(path))
        else:
            path.unlink()
        return True
    except (OSError, ExportGodotError):
        return False


def _rollback_commit(
    backups: List[Tuple[Path, Path]],
    installed_no_backup: List[Path],
) -> List[str]:
    errors: List[str] = []
    for final in reversed(installed_no_backup):
        if final.exists():
            if not _remove_path_for_rollback(final, "rollback new output"):
                errors.append(f"could not remove newly installed {final!r}")
    for final, backup in reversed(backups):
        if final.exists():
            if not _remove_path_for_rollback(final, "rollback installed output"):
                errors.append(f"could not remove newly installed {final!r}")
                continue
        if backup.exists():
            if final.exists():
                errors.append(f"cannot restore backup {backup!r} over existing {final!r}")
                continue
            try:
                os.replace(str(backup), str(final))
            except (OSError, ValueError, TypeError, ExportGodotError) as exc:
                errors.append(f"could not restore backup {backup!r}: {exc}")
    return errors


def _cleanup_created_dirs(created_dirs: List[Path]) -> None:
    for d in reversed(created_dirs):
        try:
            if d.is_dir():
                d.rmdir()
        except OSError:
            pass


def export_all(
    assets_in: Path,
    assets_out: Path,
    data_out: Path,
    licenses_out: Path,
    *,
    font_search_dirs: Optional[Sequence[Path]] = None,
    font_license_source: Optional[Path] = None,
    require_all_fonts: bool = False,
) -> Dict[str, object]:
    """Stage, validate, and atomically commit all exported Godot assets/data."""
    stage_dirs: List[Path] = []
    created_parent_dirs: List[Path] = []
    try:
        if type(require_all_fonts) is not bool:
            raise ExportGodotError(f"require_all_fonts must be bool, got {require_all_fonts!r}")
        in_root = _validate_input_root(assets_in, "assets_in")
        a_root = _validate_output_root(assets_out, "assets_out")
        d_root = _validate_output_root(data_out, "data_out")
        l_root = _validate_output_root(licenses_out, "licenses_out")
        out_roots = [("assets_out", a_root), ("data_out", d_root), ("licenses_out", l_root)]
        for i in range(len(out_roots)):
            label_i, root_i = out_roots[i]
            if _paths_overlap(in_root, root_i):
                raise ExportGodotError(f"{label_i} must not overlap assets_in")
            for j in range(i + 1, len(out_roots)):
                label_j, root_j = out_roots[j]
                if _paths_overlap(root_i, root_j):
                    raise ExportGodotError(f"{label_i} and {label_j} must be distinct non-overlapping paths")

        validated_font_dirs: Optional[List[Path]] = None
        if font_search_dirs is not None:
            if not isinstance(font_search_dirs, AbcSequence) or isinstance(
                font_search_dirs, (str, bytes, bytearray, Mapping)
            ):
                raise ExportGodotError("font_search_dirs must be an ordered sequence of paths")
            validated_font_dirs = []
            for font_dir in font_search_dirs:
                resolved_font_dir = _validate_input_root(font_dir, "font_search_dir")
                _validate_font_dir_entries(resolved_font_dir, "font_search_dir")
                for label, out_root in out_roots:
                    if _paths_overlap(resolved_font_dir, out_root):
                        raise ExportGodotError(
                            f"font_search_dir must not overlap {label}: {resolved_font_dir!r}"
                        )
                validated_font_dirs.append(resolved_font_dir)
        validated_font_license: Optional[Path] = None
        if font_license_source is not None:
            lic_path = _coerce_path(font_license_source, "font_license_source")
            try:
                _reject_symlink_or_junction(lic_path, "font_license_source")
                if not lic_path.exists() or not lic_path.is_file():
                    raise ExportGodotError(f"font_license_source missing: {lic_path!r}")
                validated_font_license = lic_path.resolve(strict=True)
                for label, out_root in out_roots:
                    if _paths_overlap(validated_font_license, out_root):
                        raise ExportGodotError(
                            f"font_license_source must not overlap {label}: {validated_font_license!r}"
                        )
            except ExportGodotError:
                raise
            except (OSError, ValueError, TypeError) as exc:
                raise ExportGodotError(f"invalid font_license_source {font_license_source!r}: {exc}") from exc

        # Verify input subpaths expected by the exporters before creating any staging dirs.
        w3d_dir = _resolve_dir_ci(in_root, ("Art", "W3D"), "assets_in")
        _list_tree_entries(w3d_dir, "assets_in/Art/W3D")
        cursors_dir = _resolve_dir_ci(in_root, ("Data", "cursors"), "assets_in")
        # These paths are consumed by existing exporters with fixed-case joins.
        _resolve_dir_exact(in_root, ("Art", "Textures"), "assets_in")
        _resolve_dir_exact(in_root, ("Art", "Terrain"), "assets_in")
        _resolve_dir_exact(in_root, ("Data", "INI", "MappedImages"), "assets_in")
        _resolve_dir_exact(in_root, ("Data", "Audio", "Sounds"), "assets_in")
        _resolve_dir_exact(in_root, ("Data", "Audio", "Speech", "English"), "assets_in")
        _resolve_dir_exact(in_root, ("Data", "Audio", "Tracks"), "assets_in")

        token = secrets.token_hex(8)
        pid = os.getpid()
        staged: List[Tuple[str, Path, Path]] = []
        for label, root in out_roots:
            parent = root.parent
            _ensure_parent_dirs(parent, created_parent_dirs, f"{label} parent")
            stage_dir = parent / f".{root.name}.stage.{pid}.{token}"
            _reject_symlink_or_junction(stage_dir, f"{label} stage", check_ancestors=False)
            if stage_dir.exists():
                raise ExportGodotError(f"staging directory already exists: {stage_dir!r}")
            try:
                os.mkdir(stage_dir)
            except OSError as exc:
                raise ExportGodotError(f"failed creating staging directory {stage_dir!r}: {exc}") from exc
            stage_dirs.append(stage_dir)
            staged.append((label, stage_dir, root))
        stage_assets = staged[0][1]
        stage_data = staged[1][1]
        stage_licenses = staged[2][1]

        try:
            models_manifest = glb_writer.export_w3d_models_to_glb(w3d_dir, stage_assets / "models")
            cursors_manifest = ani_exporter.export_cursors(
                cursors_dir, stage_assets, stage_data, expected_names=roster.CURSOR_NAMES
            )
            textures_manifest = texture_exporter.export_textures_and_mapped_images(
                in_root, stage_assets, stage_data
            )
            audio_manifest = media_exporter.export_audio_assets(in_root, stage_assets)
            audio_files_map = audio_manifest.get("files") if isinstance(audio_manifest, Mapping) else None
            if not isinstance(audio_files_map, Mapping):
                raise ExportGodotError("audio export result missing files mapping")
            audio_events_manifest = media_exporter.export_audio_events(
                stage_data, available_audio_files=set(str(k) for k in audio_files_map.keys())
            )
            fonts_manifest = media_exporter.export_fonts_and_licenses(
                stage_assets,
                stage_licenses,
                font_search_dirs=validated_font_dirs,
                license_source=validated_font_license,
                require_all_fonts=require_all_fonts,
            )
            data_manifest = data_tables.export_data_tables(stage_data, w3d_dir=w3d_dir)
            maps_manifest = map_exporter.export_maps(stage_data, stage_assets)
        except ExportGodotError:
            raise
        except (OSError, ValueError, TypeError, KeyError, IndexError, OverflowError, RecursionError) as exc:
            raise ExportGodotError(f"staging exporter failed: {exc}") from exc

        validation = validate_export_tree(stage_assets, stage_data, stage_licenses)

        _commit_staged_dirs(
            [(stage_assets, a_root), (stage_data, d_root), (stage_licenses, l_root)],
            token,
        )

        tree_sha = compute_export_tree_hashes(a_root, d_root, l_root)
        return {
            "audio": audio_manifest,
            "audio_events": audio_events_manifest,
            "cursors": cursors_manifest,
            "data_tables": data_manifest,
            "fonts": fonts_manifest,
            "maps": maps_manifest,
            "models": models_manifest,
            "textures": textures_manifest,
            "tree_sha256": tree_sha,
            "validation": validation,
        }
    except ExportGodotError:
        raise
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        AttributeError,
        ArithmeticError,
        OverflowError,
        RecursionError,
    ) as exc:
        raise ExportGodotError(f"export_godot failed: {exc}") from exc
    finally:
        for path in reversed(stage_dirs):
            try:
                if path.exists() and not _is_reparse_or_junction(path):
                    _rmtree_safe(path, "stage cleanup")
            except (OSError, ExportGodotError):
                pass
        _cleanup_created_dirs(created_parent_dirs)


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------

def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(
        description="Export LiberatedCommander assets/data/licenses deterministically for Godot."
    )
    parser.add_argument("--assets-in", type=Path, default=DEFAULT_ASSETS_IN)
    parser.add_argument("--assets-out", type=Path, default=DEFAULT_ASSETS_OUT)
    parser.add_argument("--data-out", type=Path, default=DEFAULT_DATA_OUT)
    parser.add_argument("--licenses-out", type=Path, default=DEFAULT_LICENSES_OUT)
    parser.add_argument("--font-dir", type=Path, action="append", default=None)
    parser.add_argument("--font-license", type=Path, default=None)
    parser.add_argument("--require-all-fonts", action="store_true")
    args = parser.parse_args(argv)
    try:
        summary = export_all(
            args.assets_in,
            args.assets_out,
            args.data_out,
            args.licenses_out,
            font_search_dirs=args.font_dir,
            font_license_source=args.font_license,
            require_all_fonts=bool(args.require_all_fonts),
        )
    except ExportGodotError as exc:
        print(f"export_godot: error: {exc}", file=sys.stderr)
        return 1
    validation = summary.get("validation", {})
    print(
        "export_godot: OK "
        f"data_files={validation.get('data_files')} "
        f"models={validation.get('models')} "
        f"maps={validation.get('maps')} "
        f"cursors={validation.get('cursors')} "
        f"audio_files={validation.get('audio_files')}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
