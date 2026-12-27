# SPDX-License-Identifier: GPL-3.0-or-later
"""Pure-stdlib deterministic exporter for the 9 LiberatedCommander maps.

Builds map `.data` payloads in memory directly from the clean-room `gen_maps`
builders (cross-checked against `map_reader` round-trip parsing), bakes 256x256
terrain-shaded minimaps, copies 128x128 previews as canonical PNG, and writes
`maps_manifest.data`. All failures raise `MapExportError(ValueError)`.
"""

from __future__ import annotations

import hashlib
import json
import math
import os
import re
import secrets
import stat
import struct
from collections.abc import Mapping
from decimal import Decimal, InvalidOperation, localcontext
from pathlib import Path
from typing import Any, Dict, List, Optional, Sequence, Tuple

from tools.asset_gen import roster
from tools.asset_gen.export_godot.image_codecs import encode_png_rgba
from tools.asset_gen.export_godot.mapped_images import RESERVED_DEVICE_STEMS, STEM_RE
from tools.asset_gen.formats.tga_writer import ImageRGBA
from tools.asset_gen.godot_port import map_reader
from tools.asset_gen.maps import gen_maps

MAP_SCHEMA_VERSION = 1
MINIMAP_SIZE = 256
MAX_MAP_FILE_BYTES = 32 * 1024 * 1024
MAX_MAP_DIM = 512
MAX_MAP_CELLS = MAX_MAP_DIM * MAX_MAP_DIM
MAX_COORD_ABS = Decimal(1_000_000)
MAX_LIGHT_ABS = Decimal(100)
MAX_EXISTING_FILE_BYTES = 64 * 1024 * 1024
_MAX_INT32 = 2_147_483_647

EXPECTED_MAP_IDS: Tuple[str, ...] = tuple(
    sorted(
        (
            "campaign_china",
            "campaign_gla",
            "campaign_usa",
            "dustbowl_valley",
            "emerald_crossing",
            "frostline_ridge",
            "iron_metropolis",
            "shellmapliberatedcommander",
            "six_peaks_basin",
        )
    )
)

# Map IDs are derived from `mb.name.lower()`; pin the original display casing.
_EXPECTED_MAP_NAMES: Dict[str, str] = {
    "campaign_china": "Campaign_China",
    "campaign_gla": "Campaign_GLA",
    "campaign_usa": "Campaign_USA",
    "dustbowl_valley": "Dustbowl_Valley",
    "emerald_crossing": "Emerald_Crossing",
    "frostline_ridge": "Frostline_Ridge",
    "iron_metropolis": "Iron_Metropolis",
    "shellmapliberatedcommander": "ShellMapLiberatedCommander",
    "six_peaks_basin": "Six_Peaks_Basin",
}

TECH_TEMPLATES: Tuple[str, ...] = ("TechHospital", "TechOilDerrick", "TechArtilleryPlatform")
SUPPLY_TEMPLATE = "SupplyDock"

MINIMAP_PALETTE: Dict[str, Tuple[int, int, int]] = {
    "Grass_01": (78, 124, 68),
    "Dirt_01": (146, 118, 82),
    "DesertSand_01": (204, 170, 110),
    "DesertRock_01": (132, 102, 74),
    "Snow_01": (212, 224, 236),
    "UrbanAsphalt_01": (96, 100, 106),
}

_TERRAIN_TEXTURE_BY_NAME: Dict[str, str] = {}
for _tname, _ttex, _tclass in roster.TERRAIN_TYPES:
    if not isinstance(_ttex, str) or not _ttex.lower().endswith(".tga") or len(_ttex) <= 4:
        raise RuntimeError(f"invalid roster terrain texture {_ttex!r}")
    _stem = _ttex[:-4].lower()
    if not STEM_RE.fullmatch(_stem) or _stem in RESERVED_DEVICE_STEMS:
        raise RuntimeError(f"non-canonical roster terrain texture stem {_ttex!r}")
    _TERRAIN_TEXTURE_BY_NAME[_tname] = f"terrain/{_stem}.png"

_VALID_ALL_OBJECTS = (
    {obj["name"] for obj in roster.WORLD_OBJECTS}
    | set(roster.BUILDING_MAP.keys())
    | set(roster.UNIT_MAP.keys())
)

_WAYPOINT_OBJECT_NAME = "*Waypoints/Waypoint"

_COORD_RE = re.compile(r"-?(?:0|[1-9][0-9]{0,8})(?:\.[0-9]{0,5}[1-9])?")
_WEATHER_RE = re.compile(r"[A-Z][A-Z0-9_]{0,31}")
_VALID_WEATHERS = frozenset({"NORMAL", "SNOW"})
_HEX64_RE = re.compile(r"[0-9a-f]{64}")
_FORBIDDEN_TRADEMARK_RE = re.compile(
    r"(?:command[\s_.-]*(?:&|and)[\s_.-]*conquer|(?<![a-z0-9])c[\s_.-]*&[\s_.-]*c(?:(?![a-z])|(?=generals))|"
    r"(?<![a-z])generals(?![a-z])|zero[\s_.-]*hour|electronic[\s_.-]*arts|(?<![a-z])ea[\s_.-]*games(?![a-z]))",
    re.IGNORECASE,
)

_MAP_KEYS = frozenset(
    {
        "schema_version",
        "id",
        "name",
        "display_key",
        "world_name",
        "is_multiplayer",
        "is_campaign",
        "is_shell_map",
        "num_players",
        "width",
        "height",
        "playable_width",
        "playable_height",
        "border",
        "height_scale",
        "world_xy_factor",
        "heights",
        "terrain_classes",
        "tile_class_index",
        "weather",
        "time_of_day",
        "shadow_color",
        "lighting",
        "water_polygons",
        "perimeter_triggers",
        "objects",
        "waypoints",
        "player_starts",
        "initial_camera",
        "tech_positions",
        "supply_positions",
    }
)
_TERRAIN_CLASS_KEYS = frozenset({"name", "first_tile", "num_tiles", "width", "texture"})
_LIGHT_SPEC_KEYS = frozenset({"ambient", "diffuse", "light_pos"})
_LIGHT_SET_KEYS = frozenset(
    {"terrain_main", "object_main", "object_1", "object_2", "terrain_1", "terrain_2"}
)
_WATER_POLY_KEYS = frozenset(
    {"name", "layer_name", "trigger_id", "is_river", "river_start", "surface_z", "points"}
)
_PERIMETER_KEYS = frozenset({"name", "player", "kind", "trigger_id", "points"})
_OBJECT_KEYS = frozenset({"template", "x", "y", "z", "angle", "owner", "properties"})
_WAYPOINT_KEYS = frozenset(
    {"id", "name", "x", "y", "z", "path_labels", "bi_directional", "links"}
)
_START_KEYS = frozenset({"player", "name", "x", "y", "z"})
_CAMERA_KEYS = frozenset({"name", "x", "y", "z"})
_POSITION_KEYS = frozenset({"template", "x", "y", "z"})
_MANIFEST_KEYS = frozenset({"schema_version", "maps"})
_MANIFEST_ENTRY_KEYS = frozenset(
    {
        "id",
        "name",
        "display_key",
        "num_players",
        "is_multiplayer",
        "is_campaign",
        "is_shell_map",
        "width",
        "height",
        "playable_width",
        "playable_height",
        "data_path",
        "data_sha256",
        "preview_path",
        "preview_sha256",
        "minimap_path",
        "minimap_sha256",
    }
)


class MapExportError(ValueError):
    """Typed error raised on any map build, validation, render, or write failure."""


# ---------------------------------------------------------------------------
# Generic helpers
# ---------------------------------------------------------------------------

def _format_canonical_decimal(val: Decimal) -> str:
    if not val.is_finite():
        raise MapExportError(f"non-finite Decimal {val!r}")
    if val == 0:
        return "0"
    with localcontext() as ctx:
        ctx.prec = 50
        norm = format(val.normalize(), "f")
    if "." in norm:
        norm = norm.rstrip("0").rstrip(".")
    return "0" if norm in ("", "-0") else norm


def _clean_coord(v: object) -> str:
    if isinstance(v, bool) or not isinstance(v, (int, float)):
        raise MapExportError(f"non-numeric coordinate {v!r}")
    fv = float(v)
    if not math.isfinite(fv):
        raise MapExportError(f"non-finite coordinate {v!r}")
    r = round(fv, 6)
    if abs(r) > 1_000_000:
        raise MapExportError(f"coordinate out of range {v!r}")
    if r == 0.0:
        return "0"
    return _format_canonical_decimal(Decimal(f"{r:.6f}"))


def _int_to_canonical(v: int) -> str:
    if type(v) is not int:
        raise MapExportError(f"expected strict int, got {v!r}")
    return _format_canonical_decimal(Decimal(v))


def _parse_canonical_decimal(raw: object, ctx: str, *, max_abs: Decimal) -> Decimal:
    if not isinstance(raw, str):
        raise MapExportError(f"{ctx}: expected canonical decimal string, got {raw!r}")
    if raw == "-0" or not _COORD_RE.fullmatch(raw):
        raise MapExportError(f"{ctx}: non-canonical decimal string {raw!r}")
    try:
        with localcontext() as lctx:
            lctx.prec = 50
            val = Decimal(raw)
    except (InvalidOperation, ValueError) as exc:
        raise MapExportError(f"{ctx}: invalid decimal string {raw!r}") from exc
    if not val.is_finite() or abs(val) > max_abs:
        raise MapExportError(f"{ctx}: out-of-range decimal {raw!r}")
    if _format_canonical_decimal(val) != raw:
        raise MapExportError(f"{ctx}: non-canonical decimal {raw!r}")
    return val


def _clean_int(v: object, ctx: str) -> int:
    if type(v) is not int:
        raise MapExportError(f"{ctx}: expected strict int, got {v!r}")
    return v


def _require_bool(v: object, ctx: str) -> bool:
    if type(v) is not bool:
        raise MapExportError(f"{ctx}: expected strict bool, got {v!r}")
    return v


def _require_str(v: object, ctx: str, *, nonempty: bool = True) -> str:
    if not isinstance(v, str):
        raise MapExportError(f"{ctx}: expected string, got {v!r}")
    if "\x00" in v:
        raise MapExportError(f"{ctx}: embedded NUL byte")
    if nonempty and not v:
        raise MapExportError(f"{ctx}: empty string")
    return v


def _require_mapping(v: object, ctx: str, keys: Optional[frozenset] = None) -> Mapping:
    if not isinstance(v, Mapping):
        raise MapExportError(f"{ctx}: expected mapping")
    if not all(isinstance(k, str) for k in v.keys()):
        raise MapExportError(f"{ctx}: non-string mapping key")
    if keys is not None:
        actual = set(v.keys())
        if actual != keys:
            missing = sorted(keys - actual)
            extra = sorted(actual - keys)
            raise MapExportError(f"{ctx}: key set mismatch missing={missing} extra={extra}")
    return v


def _require_list(v: object, ctx: str, *, min_len: int = 0, max_len: Optional[int] = None) -> list:
    if not isinstance(v, list):
        raise MapExportError(f"{ctx}: expected list")
    if len(v) < min_len:
        raise MapExportError(f"{ctx}: list too short ({len(v)} < {min_len})")
    if max_len is not None and len(v) > max_len:
        raise MapExportError(f"{ctx}: list too long ({len(v)} > {max_len})")
    return v


def _dump_json(obj: object, label: str) -> bytes:
    try:
        return json.dumps(
            obj,
            sort_keys=True,
            separators=(",", ":"),
            ensure_ascii=True,
            allow_nan=False,
        ).encode("utf-8")
    except (TypeError, ValueError, RecursionError, OverflowError) as exc:
        raise MapExportError(f"failed serializing {label}: {exc}") from exc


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
            raise MapExportError(f"failed inspecting path {path!r}: {exc}") from exc
    reparse_flag = getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0)
    if reparse_flag:
        try:
            st = os.lstat(path)
            if getattr(st, "st_file_attributes", 0) & reparse_flag:
                return True
        except (FileNotFoundError, NotADirectoryError):
            pass
        except OSError as exc:
            raise MapExportError(f"failed lstat on path {path!r}: {exc}") from exc
    return False


def _reject_symlink_or_junction(path: Path, label: str, *, check_ancestors: bool = True) -> None:
    if any(part == ".." for part in path.parts):
        raise MapExportError(f"refusing path containing '..' segment for {label}: {path!r}")
    if _is_reparse_or_junction(path):
        raise MapExportError(f"refusing symlink or reparse point for {label}: {path!r}")
    if not check_ancestors:
        return
    anchored = path if path.is_absolute() else Path(os.path.normpath(os.path.join(os.getcwd(), str(path))))
    cur = anchored.parent
    seen: set[Path] = set()
    while cur not in seen:
        seen.add(cur)
        if _is_reparse_or_junction(cur):
            raise MapExportError(f"refusing symlink or reparse ancestor for {label}: {cur!r}")
        parent = cur.parent
        if parent == cur:
            break
        cur = parent


def _validate_output_root(raw_path: object, label: str) -> Path:
    if raw_path is None or not isinstance(raw_path, (str, os.PathLike)):
        raise MapExportError(f"invalid {label} output path {raw_path!r}")
    try:
        fspath = os.fspath(raw_path)
    except (TypeError, ValueError, OSError) as exc:
        raise MapExportError(f"invalid {label} output path {raw_path!r}: {exc}") from exc
    if not isinstance(fspath, str) or not fspath.strip() or "\x00" in fspath:
        raise MapExportError(f"invalid or empty {label} output path {raw_path!r}")
    try:
        path = Path(fspath)
        _reject_symlink_or_junction(path, label)
        if path.exists() and not path.is_dir():
            raise MapExportError(f"{label} output path exists and is not a directory: {path!r}")
        resolved = path.resolve(strict=False)
    except MapExportError:
        raise
    except (OSError, ValueError, TypeError) as exc:
        raise MapExportError(f"invalid {label} output path {raw_path!r}: {exc}") from exc
    return resolved


def _scan_trademarks(obj: object, ctx: str) -> None:
    if isinstance(obj, str):
        if _FORBIDDEN_TRADEMARK_RE.search(obj):
            raise MapExportError(f"{ctx}: forbidden trademark text {obj!r}")
        return
    if isinstance(obj, Mapping):
        for k, v in obj.items():
            if not isinstance(k, str):
                raise MapExportError(f"{ctx}: non-string key in output data")
            _scan_trademarks(k, ctx)
            _scan_trademarks(v, ctx)
        return
    if isinstance(obj, (list, tuple)):
        for item in obj:
            _scan_trademarks(item, ctx)
        return
    if obj is None or type(obj) in (int, float, bool):
        return
    raise MapExportError(f"{ctx}: unsupported value type {type(obj).__name__}")


# ---------------------------------------------------------------------------
# Map building
# ---------------------------------------------------------------------------

def _polygon(points: Sequence[Tuple[int, int, int]], ctx: str) -> List[List[int]]:
    out: List[List[int]] = []
    for idx, pt in enumerate(points):
        if not isinstance(pt, (list, tuple)) or len(pt) != 3:
            raise MapExportError(f"{ctx}: malformed point {idx}")
        x, y, z = pt
        if type(x) is not int or type(y) is not int or type(z) is not int:
            raise MapExportError(f"{ctx}: point {idx} must contain strict ints")
        out.append([x, y, z])
    if len(out) < 3:
        raise MapExportError(f"{ctx}: polygon needs at least 3 points, got {len(out)}")
    return out


def _light_spec_to_json(spec: object, ctx: str) -> Dict[str, List[str]]:
    if spec is None:
        raise MapExportError(f"{ctx}: missing light spec")
    out: Dict[str, List[str]] = {}
    for field in ("ambient", "diffuse", "light_pos"):
        vals = getattr(spec, field, None)
        if not isinstance(vals, (list, tuple)) or len(vals) != 3:
            raise MapExportError(f"{ctx}.{field}: expected 3 components")
        try:
            out[field] = [_clean_coord(v) for v in vals]
        except MapExportError as exc:
            raise MapExportError(f"{ctx}.{field}: {exc}") from exc
    return out


def _build_map_record(
    mb: object,
    preview: object,
    meta: object,
    *,
    is_campaign: bool,
) -> Dict[str, object]:
    """Build one map payload from an in-memory `gen_maps` MapBuilder result."""
    raw_name = _require_str(getattr(mb, "name", None), "map builder name")
    if not raw_name.isascii():
        raise MapExportError(f"non-ASCII map name {raw_name!r}")
    map_id = raw_name.lower()
    if not STEM_RE.fullmatch(map_id) or map_id in RESERVED_DEVICE_STEMS:
        raise MapExportError(f"non-canonical or reserved map id {map_id!r}")
    if map_id not in _EXPECTED_MAP_NAMES:
        raise MapExportError(f"unexpected map id {map_id!r}")

    if not isinstance(preview, ImageRGBA) or preview.width != 128 or preview.height != 128:
        raise MapExportError(f"map {raw_name}: preview image must be 128x128 ImageRGBA")

    width = _clean_int(getattr(mb, "width", None), f"{map_id}.width")
    height = _clean_int(getattr(mb, "height", None), f"{map_id}.height")
    playable_width = _clean_int(getattr(mb, "playable_w", None), f"{map_id}.playable_width")
    playable_height = _clean_int(getattr(mb, "playable_h", None), f"{map_id}.playable_height")
    border = _clean_int(getattr(mb, "border", None), f"{map_id}.border")
    if width != playable_width + 2 * border or height != playable_height + 2 * border:
        raise MapExportError(f"map {map_id}: grid dimensions inconsistent with border")
    data_size = width * height
    if getattr(mb, "data_size", None) != data_size:
        raise MapExportError(f"map {map_id}: MapBuilder data_size mismatch")

    heights_raw = getattr(mb, "heights", None)
    if not isinstance(heights_raw, (bytes, bytearray)) or len(heights_raw) != data_size:
        raise MapExportError(f"map {map_id}: invalid height map buffer")
    heights = list(heights_raw)

    # Terrain classes & tile -> class mapping
    terrain_classes_out: List[Dict[str, object]] = []
    tile_to_class: Dict[int, int] = {}
    expected_first = 0
    raw_classes = getattr(mb, "terrain_classes", None)
    if not isinstance(raw_classes, (list, tuple)) or len(raw_classes) != 3:
        raise MapExportError(f"map {map_id}: expected exactly 3 terrain classes")
    for class_idx, tc in enumerate(raw_classes):
        cname = _require_str(getattr(tc, "name", None), f"{map_id}.terrain_class[{class_idx}].name")
        if cname not in _TERRAIN_TEXTURE_BY_NAME:
            raise MapExportError(f"map {map_id}: unknown terrain class {cname!r}")
        first_tile = _clean_int(getattr(tc, "first_tile", None), f"{map_id}.{cname}.first_tile")
        num_tiles = _clean_int(getattr(tc, "num_tiles", None), f"{map_id}.{cname}.num_tiles")
        twidth = _clean_int(getattr(tc, "width", None), f"{map_id}.{cname}.width")
        if first_tile != expected_first or twidth <= 0 or num_tiles != twidth * twidth:
            raise MapExportError(f"map {map_id}: malformed terrain class {cname!r}")
        if any(first_tile <= t < first_tile + num_tiles for t in tile_to_class):
            raise MapExportError(f"map {map_id}: overlapping terrain class {cname!r}")
        for tile in range(first_tile, first_tile + num_tiles):
            tile_to_class[tile] = class_idx
        expected_first += num_tiles
        terrain_classes_out.append(
            {
                "first_tile": first_tile,
                "name": cname,
                "num_tiles": num_tiles,
                "texture": _TERRAIN_TEXTURE_BY_NAME[cname],
                "width": twidth,
            }
        )

    raw_tiles = getattr(mb, "tile_indices", None)
    if not isinstance(raw_tiles, (list, tuple)) or len(raw_tiles) != data_size:
        raise MapExportError(f"map {map_id}: invalid tile_indices buffer")
    tile_class_index: List[int] = []
    for idx, tile in enumerate(raw_tiles):
        if type(tile) is not int or tile not in tile_to_class:
            raise MapExportError(f"map {map_id}: unclassified tile index {tile!r} at {idx}")
        tile_class_index.append(tile_to_class[tile])

    world_dict = getattr(mb, "world_dict", None)
    if not isinstance(world_dict, Mapping):
        raise MapExportError(f"map {map_id}: missing world_dict")
    weather = _require_str(world_dict.get("weather"), f"{map_id}.weather")
    if not _WEATHER_RE.fullmatch(weather) or weather not in _VALID_WEATHERS:
        raise MapExportError(f"map {map_id}: invalid weather {weather!r}")
    world_name = _require_str(world_dict.get("mapName"), f"{map_id}.world_name")

    time_of_day = _clean_int(getattr(mb, "time_of_day", None), f"{map_id}.time_of_day")
    if not (1 <= time_of_day <= 4):
        raise MapExportError(f"map {map_id}: time_of_day out of range {time_of_day}")
    shadow_color = _clean_int(getattr(mb, "shadow_color", None), f"{map_id}.shadow_color")
    if not (0 <= shadow_color <= 0xFFFFFFFF):
        raise MapExportError(f"map {map_id}: shadow_color out of range {shadow_color}")

    terrain_lighting = getattr(mb, "terrain_lighting", None)
    object_lighting = getattr(mb, "object_lighting", None)
    if (
        not isinstance(terrain_lighting, (list, tuple))
        or not isinstance(object_lighting, (list, tuple))
        or len(terrain_lighting) != 4
        or len(object_lighting) != 4
    ):
        raise MapExportError(f"map {map_id}: expected 4 lighting slots")
    times_out: List[Dict[str, object]] = []
    for tod in range(4):
        trow = terrain_lighting[tod]
        orow = object_lighting[tod]
        if (
            not isinstance(trow, (list, tuple))
            or not isinstance(orow, (list, tuple))
            or len(trow) < 3
            or len(orow) < 3
        ):
            raise MapExportError(f"map {map_id}: malformed lighting row {tod}")
        times_out.append(
            {
                "object_1": _light_spec_to_json(orow[1], f"{map_id}.tod{tod}.object_1"),
                "object_2": _light_spec_to_json(orow[2], f"{map_id}.tod{tod}.object_2"),
                "object_main": _light_spec_to_json(orow[0], f"{map_id}.tod{tod}.object_main"),
                "terrain_1": _light_spec_to_json(trow[1], f"{map_id}.tod{tod}.terrain_1"),
                "terrain_2": _light_spec_to_json(trow[2], f"{map_id}.tod{tod}.terrain_2"),
                "terrain_main": _light_spec_to_json(trow[0], f"{map_id}.tod{tod}.terrain_main"),
            }
        )

    # Polygon triggers -> water polygons + perimeter triggers
    water_polygons: List[Dict[str, object]] = []
    perimeter_triggers: List[Dict[str, object]] = []
    raw_triggers = getattr(mb, "polygon_triggers", None)
    if not isinstance(raw_triggers, (list, tuple)):
        raise MapExportError(f"map {map_id}: missing polygon_triggers")
    seen_trigger_ids: set[int] = set()
    seen_trigger_names: set[str] = set()
    for tidx, trig in enumerate(raw_triggers):
        tname = _require_str(getattr(trig, "name", None), f"{map_id}.trigger[{tidx}].name")
        tlayer = _require_str(
            getattr(trig, "layer_name", ""), f"{map_id}.trigger[{tidx}].layer", nonempty=False
        )
        trigger_id = _clean_int(getattr(trig, "trigger_id", None), f"{map_id}.{tname}.trigger_id")
        if trigger_id <= 0 or trigger_id in seen_trigger_ids:
            raise MapExportError(f"map {map_id}: invalid/duplicate trigger_id {trigger_id}")
        seen_trigger_ids.add(trigger_id)
        if tname in seen_trigger_names:
            raise MapExportError(f"map {map_id}: duplicate trigger name {tname!r}")
        seen_trigger_names.add(tname)
        points = _polygon(getattr(trig, "points", ()), f"{map_id}.trigger[{tname}]")
        if bool(getattr(trig, "is_water", False)):
            is_river = _require_bool(bool(getattr(trig, "is_river", False)), f"{map_id}.{tname}.is_river")
            river_start = _clean_int(getattr(trig, "river_start", 0), f"{map_id}.{tname}.river_start")
            if river_start < 0:
                raise MapExportError(f"map {map_id}: negative river_start on {tname!r}")
            surface_z = max(pt[2] for pt in points)
            water_polygons.append(
                {
                    "is_river": is_river,
                    "layer_name": tlayer,
                    "name": tname,
                    "points": points,
                    "river_start": river_start,
                    "surface_z": _int_to_canonical(surface_z),
                    "trigger_id": trigger_id,
                }
            )
        else:
            m = re.fullmatch(r"(Inner|Outer)Perimeter([0-9]{1,2})", tname)
            if not m:
                raise MapExportError(f"map {map_id}: unclassified polygon trigger {tname!r}")
            kind = "inner" if m.group(1) == "Inner" else "outer"
            player = int(m.group(2))
            if player < 1:
                raise MapExportError(f"map {map_id}: invalid perimeter trigger {tname!r}")
            perimeter_triggers.append(
                {
                    "kind": kind,
                    "name": tname,
                    "player": player,
                    "points": points,
                    "trigger_id": trigger_id,
                }
            )
    perimeter_triggers.sort(
        key=lambda t: (int(t["player"]), 0 if t["kind"] == "inner" else 1, str(t["name"]))
    )

    # Objects & waypoints
    objects_out: List[Dict[str, object]] = []
    waypoints_raw: List[Dict[str, object]] = []
    raw_objects = getattr(mb, "objects", None)
    if not isinstance(raw_objects, (list, tuple)):
        raise MapExportError(f"map {map_id}: missing object list")
    for idx, obj in enumerate(raw_objects):
        oname = _require_str(getattr(obj, "name", None), f"{map_id}.object[{idx}].name")
        props_raw = getattr(obj, "properties", None)
        if not isinstance(props_raw, Mapping):
            raise MapExportError(f"map {map_id}: object {idx} missing properties")
        if oname == _WAYPOINT_OBJECT_NAME:
            wid = _clean_int(props_raw.get("waypointID"), f"{map_id}.waypoint[{idx}].id")
            wname = _require_str(
                props_raw.get("waypointName"), f"{map_id}.waypoint[{idx}].name"
            )
            labels: List[str] = []
            for lk in ("waypointPathLabel1", "waypointPathLabel2", "waypointPathLabel3"):
                if lk in props_raw and str(props_raw[lk]):
                    labels.append(_require_str(str(props_raw[lk]), f"{map_id}.{wname}.{lk}"))
            bi_dir = bool(props_raw.get("waypointPathBiDirectional", False))
            waypoints_raw.append(
                {
                    "bi_directional": bi_dir,
                    "id": wid,
                    "links": [],
                    "name": wname,
                    "path_labels": labels,
                    "x": _clean_coord(getattr(obj, "x", None)),
                    "y": _clean_coord(getattr(obj, "y", None)),
                    "z": _clean_coord(getattr(obj, "z", None)),
                }
            )
        else:
            if oname not in _VALID_ALL_OBJECTS:
                raise MapExportError(f"map {map_id}: unknown object template {oname!r}")
            owner = _require_str(
                str(props_raw.get("originalOwner", "")), f"{map_id}.{oname}.owner"
            )
            extra_props = {
                str(k): _require_str(str(v), f"{map_id}.{oname}.properties[{k}]", nonempty=False)
                for k, v in sorted(props_raw.items(), key=lambda kv: str(kv[0]))
                if str(k) != "originalOwner"
            }
            objects_out.append(
                {
                    "angle": _clean_coord(getattr(obj, "angle", None)),
                    "owner": owner,
                    "properties": extra_props,
                    "template": oname,
                    "x": _clean_coord(getattr(obj, "x", None)),
                    "y": _clean_coord(getattr(obj, "y", None)),
                    "z": _clean_coord(getattr(obj, "z", None)),
                }
            )

    waypoints_raw.sort(key=lambda w: int(w["id"]))
    waypoint_ids = {int(w["id"]) for w in waypoints_raw}
    if len(waypoint_ids) != len(waypoints_raw):
        raise MapExportError(f"map {map_id}: duplicate waypoint ids")
    adjacency: Dict[int, set[int]] = {wid: set() for wid in waypoint_ids}
    raw_links = getattr(mb, "waypoint_links", None)
    if not isinstance(raw_links, (list, tuple)):
        raise MapExportError(f"map {map_id}: missing waypoint_links")
    for lk in raw_links:
        if not isinstance(lk, (list, tuple)) or len(lk) != 2:
            raise MapExportError(f"map {map_id}: malformed waypoint link {lk!r}")
        a, b = _clean_int(lk[0], f"{map_id}.link.a"), _clean_int(lk[1], f"{map_id}.link.b")
        if a == b or a not in adjacency or b not in adjacency:
            raise MapExportError(f"map {map_id}: invalid waypoint link ({a}, {b})")
        adjacency[a].add(b)
        adjacency[b].add(a)
    for wp in waypoints_raw:
        wp["links"] = sorted(adjacency[int(wp["id"])])

    meta_map = _require_mapping(meta, f"{map_id}.meta")
    num_players = _clean_int(meta_map.get("num_players"), f"{map_id}.meta.num_players")
    if num_players not in (2, 4, 6):
        raise MapExportError(f"map {map_id}: invalid num_players {num_players}")
    meta_is_mp = _require_bool(meta_map.get("is_multiplayer"), f"{map_id}.meta.is_multiplayer")
    is_shell = map_id == "shellmapliberatedcommander"
    if is_campaign:
        if not map_id.startswith("campaign_"):
            raise MapExportError(f"map {map_id}: campaign flag mismatch")
    elif map_id.startswith("campaign_"):
        raise MapExportError(f"map {map_id}: campaign map must be built as campaign")
    if meta_is_mp != (not (is_campaign or is_shell)):
        raise MapExportError(f"map {map_id}: multiplayer flag inconsistent with map kind")

    waypoint_by_name = {str(w["name"]): w for w in waypoints_raw}
    if len(waypoint_by_name) != len(waypoints_raw):
        raise MapExportError(f"map {map_id}: duplicate waypoint names")

    player_starts: List[Dict[str, object]] = []
    for player_idx in range(1, num_players + 1):
        sname = f"Player_{player_idx}_Start"
        wp = waypoint_by_name.get(sname)
        if wp is None:
            raise MapExportError(f"map {map_id}: missing start waypoint {sname!r}")
        player_starts.append(
            {
                "name": sname,
                "player": player_idx,
                "x": wp["x"],
                "y": wp["y"],
                "z": wp["z"],
            }
        )

    cam_wp = waypoint_by_name.get("InitialCameraPosition")
    if cam_wp is None:
        raise MapExportError(f"map {map_id}: missing InitialCameraPosition waypoint")
    initial_camera = {
        "name": "InitialCameraPosition",
        "x": cam_wp["x"],
        "y": cam_wp["y"],
        "z": cam_wp["z"],
    }

    tech_positions = [
        {"template": o["template"], "x": o["x"], "y": o["y"], "z": o["z"]}
        for o in objects_out
        if o["template"] in TECH_TEMPLATES
    ]
    supply_positions = [
        {"template": o["template"], "x": o["x"], "y": o["y"], "z": o["z"]}
        for o in objects_out
        if o["template"] == SUPPLY_TEMPLATE
    ]

    # Cross-check builder metadata positions/counts against derived objects.
    def _meta_positions(field: str) -> List[Tuple[str, str, str]]:
        raw = meta_map.get(field)
        if not isinstance(raw, (list, tuple)):
            raise MapExportError(f"{map_id}.meta.{field}: expected sequence")
        out: List[Tuple[str, str, str]] = []
        for pos in raw:
            if not isinstance(pos, (list, tuple)) or len(pos) < 3:
                raise MapExportError(f"{map_id}.meta.{field}: malformed position {pos!r}")
            out.append((_clean_coord(pos[0]), _clean_coord(pos[1]), _clean_coord(pos[2])))
        return out

    if _meta_positions("tech_positions") != [
        (str(p["x"]), str(p["y"]), str(p["z"])) for p in tech_positions
    ]:
        raise MapExportError(f"map {map_id}: tech_positions meta mismatch")
    if _meta_positions("supply_positions") != [
        (str(p["x"]), str(p["y"]), str(p["z"])) for p in supply_positions
    ]:
        raise MapExportError(f"map {map_id}: supply_positions meta mismatch")

    record: Dict[str, object] = {
        "border": border,
        "display_key": f"MAP:{raw_name}",
        "heights": heights,
        "height_scale": "0.625",
        "id": map_id,
        "initial_camera": initial_camera,
        "is_campaign": is_campaign,
        "is_multiplayer": meta_is_mp,
        "is_shell_map": is_shell,
        "lighting": {"times_of_day": times_out},
        "name": raw_name,
        "num_players": num_players,
        "objects": objects_out,
        "perimeter_triggers": perimeter_triggers,
        "playable_height": playable_height,
        "playable_width": playable_width,
        "player_starts": player_starts,
        "schema_version": MAP_SCHEMA_VERSION,
        "shadow_color": shadow_color,
        "supply_positions": supply_positions,
        "tech_positions": tech_positions,
        "terrain_classes": terrain_classes_out,
        "tile_class_index": tile_class_index,
        "time_of_day": time_of_day,
        "water_polygons": water_polygons,
        "waypoints": waypoints_raw,
        "weather": weather,
        "width": width,
        "height": height,
        "world_name": world_name,
        "world_xy_factor": "10",
    }

    _cross_check_with_map_reader(mb, record)
    return record


def _cross_check_with_map_reader(mb: object, record: Mapping[str, object]) -> None:
    map_id = str(record["id"])
    try:
        raw_map = mb.build_map_bytes()  # type: ignore[attr-defined]
        parsed = map_reader.read_map_bytes(raw_map)
    except map_reader.MapFormatError as exc:
        raise MapExportError(f"map {map_id}: map_reader parity parse failed: {exc}") from exc
    except (OSError, ValueError, TypeError, struct.error) as exc:
        raise MapExportError(f"map {map_id}: map serialization failed: {exc}") from exc
    try:
        hm = parsed["heightmap"]
        if (
            hm["width"] != record["width"]
            or hm["height"] != record["height"]
            or hm["border"] != record["border"]
            or hm["data_size"] != len(record["heights"])  # type: ignore[arg-type]
            or list(hm["heights"]) != list(record["heights"])  # type: ignore[arg-type]
        ):
            raise MapExportError(f"map {map_id}: heightmap parity mismatch with map_reader")
        bt = parsed["blend_tiles"]
        parsed_classes = [
            {
                "first_tile": int(tc["first_tile"]),
                "name": str(tc["name"]),
                "num_tiles": int(tc["num_tiles"]),
                "width": int(tc["width"]),
            }
            for tc in bt["terrain_classes"]
        ]
        expected_classes = [
            {
                "first_tile": int(tc["first_tile"]),
                "name": str(tc["name"]),
                "num_tiles": int(tc["num_tiles"]),
                "width": int(tc["width"]),
            }
            for tc in record["terrain_classes"]  # type: ignore[union-attr]
        ]
        if parsed_classes != expected_classes:
            raise MapExportError(f"map {map_id}: terrain class parity mismatch")
        if list(bt["tile_indices"]) != list(getattr(mb, "tile_indices")):
            raise MapExportError(f"map {map_id}: tile index parity mismatch")
        tile_class_map: Dict[int, int] = {}
        for class_idx, tc in enumerate(record["terrain_classes"]):  # type: ignore[union-attr]
            first = int(tc["first_tile"])
            count = int(tc["num_tiles"])
            for tile_val in range(first, first + count):
                tile_class_map[tile_val] = class_idx
        recomputed_classes: List[int] = []
        for tile_val in bt["tile_indices"]:
            if type(tile_val) is not int or tile_val not in tile_class_map:
                raise MapExportError(f"map {map_id}: parsed tile index {tile_val!r} unclassified")
            recomputed_classes.append(tile_class_map[tile_val])
        if recomputed_classes != list(record["tile_class_index"]):  # type: ignore[arg-type]
            raise MapExportError(f"map {map_id}: tile_class_index derived parity mismatch")

        if parsed["world_dict"].get("weather") != record["weather"]:
            raise MapExportError(f"map {map_id}: weather parity mismatch")
        if parsed["world_dict"].get("mapName") != record["world_name"]:
            raise MapExportError(f"map {map_id}: mapName parity mismatch")

        parsed_objects = parsed["objects"]
        expected_objects = record["objects"]
        if len(parsed_objects) != len(expected_objects):  # type: ignore[arg-type]
            raise MapExportError(f"map {map_id}: object count parity mismatch")
        for idx, (po, eo) in enumerate(zip(parsed_objects, expected_objects)):  # type: ignore[arg-type]
            if po["name"] != eo["template"]:
                raise MapExportError(f"map {map_id}: object {idx} template mismatch")
            for axis in ("x", "y", "z", "angle"):
                if abs(float(po[axis]) - float(eo[axis])) > 1e-3:
                    raise MapExportError(f"map {map_id}: object {idx} {axis} parity mismatch")

        parsed_waypoints = parsed["waypoints"]
        expected_waypoints = record["waypoints"]
        if len(parsed_waypoints) != len(expected_waypoints):  # type: ignore[arg-type]
            raise MapExportError(f"map {map_id}: waypoint count parity mismatch")
        for pw, ew in zip(parsed_waypoints, expected_waypoints):  # type: ignore[arg-type]
            if pw["waypoint_id"] != ew["id"] or pw["waypoint_name"] != ew["name"]:
                raise MapExportError(f"map {map_id}: waypoint identity parity mismatch")
            for axis in ("x", "y", "z"):
                if abs(float(pw[axis]) - float(ew[axis])) > 1e-3:
                    raise MapExportError(f"map {map_id}: waypoint {pw['waypoint_id']} {axis} mismatch")

        parsed_links = parsed["waypoint_links"]
        expected_links: set[Tuple[int, int]] = set()
        for ew in expected_waypoints:  # type: ignore[union-attr]
            for other in ew["links"]:
                a, b = int(ew["id"]), int(other)
                expected_links.add((min(a, b), max(a, b)))
        parsed_link_set = {(min(int(a), int(b)), max(int(a), int(b))) for a, b in parsed_links}
        if parsed_link_set != expected_links:
            raise MapExportError(f"map {map_id}: waypoint link parity mismatch")

        parsed_triggers = parsed["polygon_triggers"]
        all_expected_triggers = list(record["water_polygons"]) + list(  # type: ignore[arg-type]
            record["perimeter_triggers"]  # type: ignore[arg-type]
        )
        if len(parsed_triggers) != len(all_expected_triggers):
            raise MapExportError(f"map {map_id}: polygon trigger count parity mismatch")
        parsed_by_name = {str(t["name"]): t for t in parsed_triggers}
        for et in all_expected_triggers:
            pt = parsed_by_name.get(str(et["name"]))
            if pt is None or int(pt["trigger_id"]) != int(et["trigger_id"]):
                raise MapExportError(f"map {map_id}: polygon trigger parity mismatch")
            if [list(map(int, p)) for p in pt["points"]] != [list(p) for p in et["points"]]:
                raise MapExportError(f"map {map_id}: polygon trigger points mismatch")

        lighting = parsed["lighting"]
        if lighting["time_of_day"] != record["time_of_day"]:
            raise MapExportError(f"map {map_id}: lighting time_of_day parity mismatch")
        if lighting["shadow_color"] != record["shadow_color"]:
            raise MapExportError(f"map {map_id}: shadow_color parity mismatch")
        for tod in range(4):
            for key, lspec in lighting["times_of_day"][tod].items():
                expected_spec = record["lighting"]["times_of_day"][tod][key]  # type: ignore[index]
                for field in ("ambient", "diffuse", "light_pos"):
                    got = [_clean_coord(v) for v in lspec[field]]
                    if got != expected_spec[field]:
                        raise MapExportError(f"map {map_id}: lighting parity mismatch at tod {tod}")
    except MapExportError:
        raise
    except (KeyError, IndexError, TypeError, ValueError) as exc:
        raise MapExportError(f"map {map_id}: map_reader parity check failed: {exc}") from exc


def _iter_map_sources() -> List[Tuple[object, object, object, bool]]:
    sources: List[Tuple[object, object, object, bool]] = []
    builders_by_name = {fn.__name__: fn for fn in gen_maps.MAP_BUILDERS}
    for fn in gen_maps.MAP_BUILDERS:
        mb, preview, meta = fn()
        sources.append((mb, preview, meta, False))
    for new_name, world_name, player_side, enemy_side, base_name in gen_maps.CAMPAIGN_MAP_SPECS:
        fn = builders_by_name.get(base_name)
        if fn is None:
            raise MapExportError(f"unknown campaign base builder {base_name!r}")
        mb, preview, meta = fn()
        mb, preview, meta = gen_maps._convert_to_campaign_map(  # noqa: SLF001
            mb, preview, meta, new_name, world_name, player_side, enemy_side
        )
        sources.append((mb, preview, meta, True))
    return sources


def _build_all_map_records() -> Tuple[Dict[str, Dict[str, object]], Dict[str, object]]:
    maps: Dict[str, Dict[str, object]] = {}
    preview_images: Dict[str, object] = {}
    for mb, preview, meta, is_campaign in _iter_map_sources():
        record = _build_map_record(mb, preview, meta, is_campaign=is_campaign)
        map_id = str(record["id"])
        if map_id in maps:
            raise MapExportError(f"duplicate map id {map_id!r}")
        maps[map_id] = record
        preview_images[map_id] = preview
    ordered_maps = {mid: maps[mid] for mid in sorted(maps)}
    ordered_previews = {mid: preview_images[mid] for mid in sorted(preview_images)}
    validate_maps_data(ordered_maps)
    return ordered_maps, ordered_previews


def build_all_maps() -> Dict[str, Dict[str, object]]:
    """Build and validate all 9 map `.data` payloads in memory (no PNG rendering)."""
    try:
        maps, _previews = _build_all_map_records()
        return maps
    except MapExportError:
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
        raise MapExportError(f"failed building maps: {exc}") from exc


def render_minimap_png(map_data: Mapping[str, object]) -> bytes:
    """Render a deterministic 256x256 terrain-shaded RGBA PNG from one map payload."""
    try:
        validate_map_data(map_data, map_id=None)
        playable_width = int(map_data["playable_width"])  # type: ignore[arg-type]
        playable_height = int(map_data["playable_height"])  # type: ignore[arg-type]
        width = int(map_data["width"])  # type: ignore[arg-type]
        height = int(map_data["height"])  # type: ignore[arg-type]
        border = int(map_data["border"])  # type: ignore[arg-type]
        heights = list(map_data["heights"])  # type: ignore[arg-type]
        tile_class_index = list(map_data["tile_class_index"])  # type: ignore[arg-type]
        terrain_classes = list(map_data["terrain_classes"])  # type: ignore[arg-type]
        class_names = [str(tc["name"]) for tc in terrain_classes]
        base_palette = [MINIMAP_PALETTE[name] for name in class_names]
        water_polys = list(map_data["water_polygons"])  # type: ignore[arg-type]
        water_xy = [
            [(int(p[0]), int(p[1])) for p in poly["points"]] for poly in water_polys
        ]

        pixels = bytearray(MINIMAP_SIZE * MINIMAP_SIZE * 4)
        size = MINIMAP_SIZE
        for py in range(size):
            cell_y = (size - 1 - py) * playable_height / float(size)
            gy = int(cell_y) + border
            if gy >= height:
                gy = height - 1
            gy_n = gy - 1 if gy > 0 else 0
            gy_s = gy + 1 if gy + 1 < height else height - 1
            row = gy * width
            row_n = gy_n * width
            row_s = gy_s * width
            for px in range(size):
                cell_x = px * playable_width / float(size)
                gx = int(cell_x) + border
                if gx >= width:
                    gx = width - 1
                gx_w = gx - 1 if gx > 0 else 0
                gx_e = gx + 1 if gx + 1 < width else width - 1
                idx = row + gx
                base = base_palette[tile_class_index[idx]]
                h = heights[idx]
                slope_x = heights[row + gx_e] - heights[row + gx_w]
                slope_y = heights[row_s + gx] - heights[row_n + gx]
                shade = 0.78 + (h / 255.0) * 0.28 + (-slope_x + slope_y) * 0.022
                if shade < 0.45:
                    shade = 0.45
                elif shade > 1.32:
                    shade = 1.32
                r = int(round(base[0] * shade))
                g = int(round(base[1] * shade))
                b = int(round(base[2] * shade))
                if r < 0:
                    r = 0
                elif r > 255:
                    r = 255
                if g < 0:
                    g = 0
                elif g > 255:
                    g = 255
                if b < 0:
                    b = 0
                elif b > 255:
                    b = 255
                if water_xy:
                    wx = cell_x * 10.0
                    wy = cell_y * 10.0
                    if any(_point_in_polygon(wx, wy, poly) for poly in water_xy):
                        depth = 1.0 - max(0.0, (h - 24.0) / 28.0)
                        if depth < 0.0:
                            depth = 0.0
                        elif depth > 1.0:
                            depth = 1.0
                        if depth > 0.15:
                            alpha = depth * 0.85
                            if alpha > 0.78:
                                alpha = 0.78
                            inv = 1.0 - alpha
                            r = int(round(r * inv + 42.0 * alpha))
                            g = int(round(g * inv + 118.0 * alpha))
                            b = int(round(b * inv + 178.0 * alpha))
                            r = 0 if r < 0 else (255 if r > 255 else r)
                            g = 0 if g < 0 else (255 if g > 255 else g)
                            b = 0 if b < 0 else (255 if b > 255 else b)
                off = (py * size + px) * 4
                pixels[off] = r
                pixels[off + 1] = g
                pixels[off + 2] = b
                pixels[off + 3] = 255
        return encode_png_rgba(ImageRGBA(size, size, pixels))
    except MapExportError:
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
        raise MapExportError(f"failed rendering minimap: {exc}") from exc


def _point_in_polygon(x: float, y: float, poly: Sequence[Tuple[int, int]]) -> bool:
    inside = False
    n = len(poly)
    if n < 3:
        return False
    j = n - 1
    for i in range(n):
        xi, yi = poly[i]
        xj, yj = poly[j]
        if ((yi > y) != (yj > y)) and (
            x < (xj - xi) * (y - yi) / float(yj - yi) + xi
        ):
            inside = not inside
        j = i
    return inside


def build_all_map_assets() -> Tuple[Dict[str, Dict[str, object]], Dict[str, bytes], Dict[str, bytes]]:
    """Build maps, preview PNGs, and baked minimap PNGs in memory."""
    try:
        maps, preview_images = _build_all_map_records()
        previews: Dict[str, bytes] = {}
        for map_id in sorted(maps):
            try:
                previews[map_id] = encode_png_rgba(preview_images[map_id])  # type: ignore[arg-type]
            except (TypeError, ValueError) as exc:
                raise MapExportError(
                    f"map {map_id}: preview PNG encoding failed: {exc}"
                ) from exc
        minimaps: Dict[str, bytes] = {}
        for map_id in sorted(maps):
            minimaps[map_id] = render_minimap_png(maps[map_id])
        return maps, previews, minimaps
    except MapExportError:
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
        raise MapExportError(f"failed building map assets: {exc}") from exc


# ---------------------------------------------------------------------------
# Validation
# ---------------------------------------------------------------------------

def validate_map_data(map_data: object, *, map_id: Optional[str]) -> Mapping[str, object]:
    """Validate one map payload; `map_id` is the expected key (or None for single)."""
    ctx = f"map {map_id!r}" if map_id is not None else "map"
    m = _require_mapping(map_data, ctx, _MAP_KEYS)
    if _clean_int(m["schema_version"], f"{ctx}.schema_version") != MAP_SCHEMA_VERSION:
        raise MapExportError(f"{ctx}: unsupported schema_version {m['schema_version']!r}")
    mid = _require_str(m["id"], f"{ctx}.id")
    if not mid.isascii() or not STEM_RE.fullmatch(mid) or mid in RESERVED_DEVICE_STEMS:
        raise MapExportError(f"{ctx}: non-canonical map id {mid!r}")
    if map_id is not None and mid != map_id:
        raise MapExportError(f"{ctx}: id field {mid!r} != key {map_id!r}")
    if mid not in EXPECTED_MAP_IDS:
        raise MapExportError(f"{ctx}: unknown map id {mid!r}")
    name = _require_str(m["name"], f"{ctx}.name")
    if not name.isascii() or name.lower() != mid or name != _EXPECTED_MAP_NAMES[mid]:
        raise MapExportError(f"{ctx}: map name {name!r} does not match id {mid!r}")
    display_key = _require_str(m["display_key"], f"{ctx}.display_key")
    if display_key != f"MAP:{name}":
        raise MapExportError(f"{ctx}: invalid display_key {display_key!r}")
    world_name = _require_str(m["world_name"], f"{ctx}.world_name")
    if not world_name.isascii() or any(ord(ch) < 32 for ch in world_name):
        raise MapExportError(f"{ctx}: invalid world_name {world_name!r}")

    is_mp = _require_bool(m["is_multiplayer"], f"{ctx}.is_multiplayer")
    is_camp = _require_bool(m["is_campaign"], f"{ctx}.is_campaign")
    is_shell = _require_bool(m["is_shell_map"], f"{ctx}.is_shell_map")
    if is_camp != mid.startswith("campaign_"):
        raise MapExportError(f"{ctx}: is_campaign flag mismatch")
    if is_shell != (mid == "shellmapliberatedcommander"):
        raise MapExportError(f"{ctx}: is_shell_map flag mismatch")
    if is_mp != (not (is_camp or is_shell)):
        raise MapExportError(f"{ctx}: is_multiplayer flag mismatch")

    num_players = _clean_int(m["num_players"], f"{ctx}.num_players")
    if num_players not in (2, 4, 6):
        raise MapExportError(f"{ctx}: invalid num_players {num_players}")

    width = _clean_int(m["width"], f"{ctx}.width")
    height = _clean_int(m["height"], f"{ctx}.height")
    playable_width = _clean_int(m["playable_width"], f"{ctx}.playable_width")
    playable_height = _clean_int(m["playable_height"], f"{ctx}.playable_height")
    border = _clean_int(m["border"], f"{ctx}.border")
    if not (1 <= playable_width <= MAX_MAP_DIM and 1 <= playable_height <= MAX_MAP_DIM):
        raise MapExportError(f"{ctx}: playable dimensions out of range")
    if not (0 <= border <= MAX_MAP_DIM):
        raise MapExportError(f"{ctx}: border out of range")
    if width != playable_width + 2 * border or height != playable_height + 2 * border:
        raise MapExportError(f"{ctx}: grid dimensions inconsistent with border")
    if width > MAX_MAP_DIM or height > MAX_MAP_DIM or width * height > MAX_MAP_CELLS:
        raise MapExportError(f"{ctx}: grid dimensions exceed limits")
    cells = width * height

    if _require_str(m["height_scale"], f"{ctx}.height_scale") != "0.625":
        raise MapExportError(f"{ctx}: unexpected height_scale {m['height_scale']!r}")
    if _require_str(m["world_xy_factor"], f"{ctx}.world_xy_factor") != "10":
        raise MapExportError(f"{ctx}: unexpected world_xy_factor {m['world_xy_factor']!r}")

    heights = _require_list(m["heights"], f"{ctx}.heights", min_len=cells, max_len=cells)
    for idx, h in enumerate(heights):
        if type(h) is not int or not (0 <= h <= 255):
            raise MapExportError(f"{ctx}.heights[{idx}]: invalid height {h!r}")

    raw_classes = _require_list(m["terrain_classes"], f"{ctx}.terrain_classes", min_len=3, max_len=3)
    expected_first = 0
    seen_class_names: set[str] = set()
    for idx, tc in enumerate(raw_classes):
        tctx = f"{ctx}.terrain_classes[{idx}]"
        tc_map = _require_mapping(tc, tctx, _TERRAIN_CLASS_KEYS)
        cname = _require_str(tc_map["name"], f"{tctx}.name")
        if cname not in _TERRAIN_TEXTURE_BY_NAME or cname in seen_class_names:
            raise MapExportError(f"{tctx}: invalid/duplicate terrain class {cname!r}")
        seen_class_names.add(cname)
        first_tile = _clean_int(tc_map["first_tile"], f"{tctx}.first_tile")
        num_tiles = _clean_int(tc_map["num_tiles"], f"{tctx}.num_tiles")
        twidth = _clean_int(tc_map["width"], f"{tctx}.width")
        if (
            first_tile != expected_first
            or not (1 <= twidth <= 16)
            or num_tiles != twidth * twidth
        ):
            raise MapExportError(f"{tctx}: malformed terrain tile interval")
        expected_first += num_tiles
        if _require_str(tc_map["texture"], f"{tctx}.texture") != _TERRAIN_TEXTURE_BY_NAME[cname]:
            raise MapExportError(f"{tctx}: invalid texture path {tc_map['texture']!r}")

    class_idx_field = _require_list(
        m["tile_class_index"], f"{ctx}.tile_class_index", min_len=cells, max_len=cells
    )
    for idx, ci in enumerate(class_idx_field):
        if type(ci) is not int or not (0 <= ci < 3):
            raise MapExportError(f"{ctx}.tile_class_index[{idx}]: invalid class index {ci!r}")

    weather = _require_str(m["weather"], f"{ctx}.weather")
    if not _WEATHER_RE.fullmatch(weather) or weather not in _VALID_WEATHERS:
        raise MapExportError(f"{ctx}: invalid weather {weather!r}")
    time_of_day = _clean_int(m["time_of_day"], f"{ctx}.time_of_day")
    if not (1 <= time_of_day <= 4):
        raise MapExportError(f"{ctx}: time_of_day out of range {time_of_day}")
    shadow_color = _clean_int(m["shadow_color"], f"{ctx}.shadow_color")
    if not (0 <= shadow_color <= 0xFFFFFFFF):
        raise MapExportError(f"{ctx}: shadow_color out of range {shadow_color}")

    lighting = _require_mapping(m["lighting"], f"{ctx}.lighting", frozenset({"times_of_day"}))
    times = _require_list(lighting["times_of_day"], f"{ctx}.lighting.times_of_day", min_len=4, max_len=4)
    for tod, ts in enumerate(times):
        tctx = f"{ctx}.lighting.times_of_day[{tod}]"
        ts_map = _require_mapping(ts, tctx, _LIGHT_SET_KEYS)
        for key in sorted(_LIGHT_SET_KEYS):
            sctx = f"{tctx}.{key}"
            spec = _require_mapping(ts_map[key], sctx, _LIGHT_SPEC_KEYS)
            for field in ("ambient", "diffuse", "light_pos"):
                vals = _require_list(spec[field], f"{sctx}.{field}", min_len=3, max_len=3)
                for v_idx, raw in enumerate(vals):
                    _parse_canonical_decimal(
                        raw, f"{sctx}.{field}[{v_idx}]", max_abs=MAX_LIGHT_ABS
                    )

    water_raw = _require_list(m["water_polygons"], f"{ctx}.water_polygons")
    water_polys = [_validate_water_polygon(wp, f"{ctx}.water_polygons[{i}]") for i, wp in enumerate(water_raw)]
    perim_raw = _require_list(m["perimeter_triggers"], f"{ctx}.perimeter_triggers")
    perims = [_validate_perimeter_trigger(pt, f"{ctx}.perimeter_triggers[{i}]") for i, pt in enumerate(perim_raw)]
    all_names = [str(w["name"]) for w in water_polys] + [str(p["name"]) for p in perims]
    if len(set(all_names)) != len(all_names):
        raise MapExportError(f"{ctx}: duplicate polygon trigger name")
    all_tids = [int(w["trigger_id"]) for w in water_polys] + [int(p["trigger_id"]) for p in perims]
    if len(set(all_tids)) != len(all_tids):
        raise MapExportError(f"{ctx}: duplicate polygon trigger_id")
    # Perimeters are complete pairs for every player 1..max_player (campaign
    # maps derived from 6-player maps retain all 6 pairs while num_players == 2).
    max_perim_player = max((int(p["player"]) for p in perims), default=0)
    if max_perim_player < num_players or max_perim_player > 6:
        raise MapExportError(f"{ctx}: invalid perimeter player range 1..{max_perim_player}")
    expected_perim_keys: List[Tuple[int, str]] = []
    for player_idx in range(1, max_perim_player + 1):
        expected_perim_keys.append((player_idx, "inner"))
        expected_perim_keys.append((player_idx, "outer"))
    actual_perim_keys = [(int(p["player"]), str(p["kind"])) for p in perims]
    if actual_perim_keys != expected_perim_keys:
        raise MapExportError(f"{ctx}: perimeter triggers must cover players 1..{max_perim_player} in order")

    objects_raw = _require_list(m["objects"], f"{ctx}.objects", min_len=1)
    objects_out: List[Dict[str, object]] = []
    for idx, obj in enumerate(objects_raw):
        octx = f"{ctx}.objects[{idx}]"
        om = _require_mapping(obj, octx, _OBJECT_KEYS)
        template = _require_str(om["template"], f"{octx}.template")
        if template not in _VALID_ALL_OBJECTS:
            raise MapExportError(f"{octx}: unknown object template {template!r}")
        for axis in ("x", "y", "z", "angle"):
            _parse_canonical_decimal(om[axis], f"{octx}.{axis}", max_abs=MAX_COORD_ABS)
        owner = _require_str(om["owner"], f"{octx}.owner")
        props = _require_mapping(om["properties"], f"{octx}.properties")
        if "originalOwner" in props:
            raise MapExportError(f"{octx}.properties: originalOwner must not be duplicated")
        for k, v in props.items():
            _require_str(k, f"{octx}.properties.key", nonempty=False)
            _require_str(v, f"{octx}.properties[{k}]", nonempty=False)
        objects_out.append(
            {
                "template": template,
                "x": om["x"],
                "y": om["y"],
                "z": om["z"],
                "angle": om["angle"],
                "owner": owner,
                "properties": dict(props),
            }
        )

    waypoints_raw = _require_list(m["waypoints"], f"{ctx}.waypoints", min_len=1)
    waypoints: List[Dict[str, object]] = []
    wp_ids: List[int] = []
    wp_names: set[str] = set()
    prev_id = 0
    for idx, wp in enumerate(waypoints_raw):
        wctx = f"{ctx}.waypoints[{idx}]"
        wm = _require_mapping(wp, wctx, _WAYPOINT_KEYS)
        wid = _clean_int(wm["id"], f"{wctx}.id")
        if not (1 <= wid <= _MAX_INT32) or wid <= prev_id:
            raise MapExportError(f"{wctx}: waypoints must be sorted by strictly increasing id")
        prev_id = wid
        wp_ids.append(wid)
        wname = _require_str(wm["name"], f"{wctx}.name")
        if wname in wp_names:
            raise MapExportError(f"{wctx}: duplicate waypoint name {wname!r}")
        wp_names.add(wname)
        for axis in ("x", "y", "z"):
            _parse_canonical_decimal(wm[axis], f"{wctx}.{axis}", max_abs=MAX_COORD_ABS)
        labels = _require_list(wm["path_labels"], f"{wctx}.path_labels", max_len=3)
        for l_idx, label in enumerate(labels):
            _require_str(label, f"{wctx}.path_labels[{l_idx}]")
        _require_bool(wm["bi_directional"], f"{wctx}.bi_directional")
        links = _require_list(wm["links"], f"{wctx}.links")
        prev_link = -1
        for l_idx, target in enumerate(links):
            if (
                type(target) is not int
                or not (1 <= target <= _MAX_INT32)
                or target <= prev_link
            ):
                raise MapExportError(f"{wctx}.links[{l_idx}]: links must be sorted unique ints")
            prev_link = target
            if target == wid:
                raise MapExportError(f"{wctx}: self waypoint link")
        waypoints.append(dict(wm))
    wp_id_set = set(wp_ids)
    wp_by_id = {int(w["id"]): w for w in waypoints}
    for wp in waypoints:
        for target in wp["links"]:  # type: ignore[union-attr]
            if target not in wp_id_set:
                raise MapExportError(f"{ctx}: waypoint {wp['id']} links to unknown id {target}")
            if wp["id"] not in wp_by_id[target]["links"]:
                raise MapExportError(f"{ctx}: asymmetric waypoint link {wp['id']} <-> {target}")
    wp_by_name = {str(w["name"]): w for w in waypoints}

    starts_raw = _require_list(m["player_starts"], f"{ctx}.player_starts", min_len=num_players, max_len=num_players)
    for idx, start in enumerate(starts_raw):
        sctx = f"{ctx}.player_starts[{idx}]"
        sm = _require_mapping(start, sctx, _START_KEYS)
        player_idx = _clean_int(sm["player"], f"{sctx}.player")
        if player_idx != idx + 1:
            raise MapExportError(f"{sctx}: player number must be {idx + 1}")
        sname = _require_str(sm["name"], f"{sctx}.name")
        if sname != f"Player_{player_idx}_Start":
            raise MapExportError(f"{sctx}: invalid start name {sname!r}")
        wp = wp_by_name.get(sname)
        if wp is None:
            raise MapExportError(f"{sctx}: missing waypoint {sname!r}")
        for axis in ("x", "y", "z"):
            _parse_canonical_decimal(sm[axis], f"{sctx}.{axis}", max_abs=MAX_COORD_ABS)
            if sm[axis] != wp[axis]:
                raise MapExportError(f"{sctx}: coordinates do not match waypoint {sname!r}")

    cam = _require_mapping(m["initial_camera"], f"{ctx}.initial_camera", _CAMERA_KEYS)
    if _require_str(cam["name"], f"{ctx}.initial_camera.name") != "InitialCameraPosition":
        raise MapExportError(f"{ctx}: invalid initial_camera name")
    cam_wp = wp_by_name.get("InitialCameraPosition")
    if cam_wp is None:
        raise MapExportError(f"{ctx}: missing InitialCameraPosition waypoint")
    for axis in ("x", "y", "z"):
        _parse_canonical_decimal(cam[axis], f"{ctx}.initial_camera.{axis}", max_abs=MAX_COORD_ABS)
        if cam[axis] != cam_wp[axis]:
            raise MapExportError(f"{ctx}: initial_camera {axis} does not match waypoint")

    def _validate_positions(field: str, allowed_templates: Sequence[str]) -> None:
        pos_raw = _require_list(m[field], f"{ctx}.{field}")
        expected: List[Dict[str, object]] = [
            {"template": o["template"], "x": o["x"], "y": o["y"], "z": o["z"]}
            for o in objects_out
            if o["template"] in allowed_templates
        ]
        actual: List[Dict[str, object]] = []
        for idx, pos in enumerate(pos_raw):
            pctx = f"{ctx}.{field}[{idx}]"
            pm = _require_mapping(pos, pctx, _POSITION_KEYS)
            template = _require_str(pm["template"], f"{pctx}.template")
            if template not in allowed_templates:
                raise MapExportError(f"{pctx}: unexpected template {template!r}")
            for axis in ("x", "y", "z"):
                _parse_canonical_decimal(pm[axis], f"{pctx}.{axis}", max_abs=MAX_COORD_ABS)
            actual.append(
                {
                    "template": template,
                    "x": pm["x"],
                    "y": pm["y"],
                    "z": pm["z"],
                }
            )
        if actual != expected:
            raise MapExportError(f"{ctx}.{field}: positions do not match map objects")

    _validate_positions("tech_positions", TECH_TEMPLATES)
    _validate_positions("supply_positions", (SUPPLY_TEMPLATE,))

    _scan_trademarks(m, ctx)
    return m


def validate_map_data_by_id(map_id: str, map_data: object) -> None:
    if not isinstance(map_id, str):
        raise MapExportError(f"map id must be str, got {map_id!r}")
    validate_map_data(map_data, map_id=map_id)


def _validate_water_polygon(wp: object, ctx: str) -> Mapping[str, object]:
    wm = _require_mapping(wp, ctx, _WATER_POLY_KEYS)
    _require_str(wm["name"], f"{ctx}.name")
    _require_str(wm["layer_name"], f"{ctx}.layer_name", nonempty=False)
    tid = _clean_int(wm["trigger_id"], f"{ctx}.trigger_id")
    if not (1 <= tid <= _MAX_INT32):
        raise MapExportError(f"{ctx}.trigger_id must be in 1..{_MAX_INT32}")
    _require_bool(wm["is_river"], f"{ctx}.is_river")
    rs = _clean_int(wm["river_start"], f"{ctx}.river_start")
    if not (0 <= rs <= _MAX_INT32):
        raise MapExportError(f"{ctx}.river_start must be in 0..{_MAX_INT32}")
    points = _validate_points(wm["points"], f"{ctx}.points")
    surface_raw = _require_str(wm["surface_z"], f"{ctx}.surface_z")
    _parse_canonical_decimal(surface_raw, f"{ctx}.surface_z", max_abs=MAX_COORD_ABS)
    expected_surface = _int_to_canonical(max(p[2] for p in points))
    if surface_raw != expected_surface:
        raise MapExportError(f"{ctx}.surface_z {surface_raw!r} != max z {expected_surface!r}")
    return wm


def _validate_perimeter_trigger(pt: object, ctx: str) -> Mapping[str, object]:
    pm = _require_mapping(pt, ctx, _PERIMETER_KEYS)
    name = _require_str(pm["name"], f"{ctx}.name")
    player = _clean_int(pm["player"], f"{ctx}.player")
    if not (1 <= player <= 6):
        raise MapExportError(f"{ctx}.player out of range {player}")
    kind = _require_str(pm["kind"], f"{ctx}.kind")
    if kind not in ("inner", "outer"):
        raise MapExportError(f"{ctx}.kind must be 'inner' or 'outer'")
    expected_name = f"{'Inner' if kind == 'inner' else 'Outer'}Perimeter{player}"
    if name != expected_name:
        raise MapExportError(f"{ctx}.name {name!r} != {expected_name!r}")
    tid = _clean_int(pm["trigger_id"], f"{ctx}.trigger_id")
    if not (1 <= tid <= _MAX_INT32):
        raise MapExportError(f"{ctx}.trigger_id must be in 1..{_MAX_INT32}")
    _validate_points(pm["points"], f"{ctx}.points")
    return pm


def _validate_points(points: object, ctx: str) -> List[List[int]]:
    pts = _require_list(points, ctx, min_len=3)
    out: List[List[int]] = []
    for idx, pt in enumerate(pts):
        if not isinstance(pt, list) or len(pt) != 3:
            raise MapExportError(f"{ctx}[{idx}]: expected [x, y, z] list")
        if any(type(v) is not int for v in pt):
            raise MapExportError(f"{ctx}[{idx}]: point coordinates must be strict ints")
        if any(abs(v) > int(MAX_COORD_ABS) for v in pt):
            raise MapExportError(f"{ctx}[{idx}]: point coordinate out of bounds")
        out.append([int(pt[0]), int(pt[1]), int(pt[2])])
    return out


def validate_maps_data(maps: Mapping[str, Mapping[str, object]]) -> None:
    """Validate all 9 map payloads, exact id set, cross-field invariants & trademarks."""
    try:
        if not isinstance(maps, Mapping):
            raise MapExportError("maps must be a mapping of map id -> payload")
        if not all(isinstance(k, str) for k in maps.keys()):
            raise MapExportError("maps keys must be strings")
        actual = set(maps.keys())
        expected = set(EXPECTED_MAP_IDS)
        if actual != expected:
            missing = sorted(expected - actual)
            extra = sorted(actual - expected)
            raise MapExportError(f"map set mismatch: missing={missing} extra={extra}")
        for map_id in EXPECTED_MAP_IDS:
            validate_map_data(maps[map_id], map_id=map_id)
        camp_count = sum(1 for m in maps.values() if m["is_campaign"])
        mp_count = sum(1 for m in maps.values() if m["is_multiplayer"])
        shell_count = sum(1 for m in maps.values() if m["is_shell_map"])
        if (camp_count, mp_count, shell_count) != (3, 5, 1):
            raise MapExportError("map classification counts mismatch")
    except MapExportError:
        raise
    except (OSError, ValueError, TypeError, KeyError, IndexError, RecursionError) as exc:
        raise MapExportError(f"map validation failed: {exc}") from exc


def _build_manifest_entry(
    map_data: Mapping[str, object],
    *,
    data_sha256: str,
    preview_sha256: str,
    minimap_sha256: str,
) -> Dict[str, object]:
    map_id = str(map_data["id"])
    return {
        "data_path": f"maps/{map_id}.data",
        "data_sha256": data_sha256,
        "display_key": map_data["display_key"],
        "height": map_data["height"],
        "id": map_id,
        "is_campaign": map_data["is_campaign"],
        "is_multiplayer": map_data["is_multiplayer"],
        "is_shell_map": map_data["is_shell_map"],
        "minimap_path": f"maps/{map_id}/minimap.png",
        "minimap_sha256": minimap_sha256,
        "name": map_data["name"],
        "num_players": map_data["num_players"],
        "playable_height": map_data["playable_height"],
        "playable_width": map_data["playable_width"],
        "preview_path": f"maps/{map_id}/preview.png",
        "preview_sha256": preview_sha256,
        "width": map_data["width"],
    }


def _validate_manifest_entry(entry: object, ctx: str) -> Dict[str, object]:
    em = _require_mapping(entry, ctx, _MANIFEST_ENTRY_KEYS)
    mid = _require_str(em["id"], f"{ctx}.id")
    if mid not in EXPECTED_MAP_IDS:
        raise MapExportError(f"{ctx}: unknown map id {mid!r}")
    _require_str(em["name"], f"{ctx}.name")
    _require_str(em["display_key"], f"{ctx}.display_key")
    np = _clean_int(em["num_players"], f"{ctx}.num_players")
    if np not in (2, 4, 6):
        raise MapExportError(f"{ctx}.num_players invalid {np}")
    for flag in ("is_multiplayer", "is_campaign", "is_shell_map"):
        _require_bool(em[flag], f"{ctx}.{flag}")
    for dim in ("width", "height", "playable_width", "playable_height"):
        val = _clean_int(em[dim], f"{ctx}.{dim}")
        if val <= 0:
            raise MapExportError(f"{ctx}.{dim} must be positive")
    expected_paths = {
        "data_path": f"maps/{mid}.data",
        "preview_path": f"maps/{mid}/preview.png",
        "minimap_path": f"maps/{mid}/minimap.png",
    }
    for field, expected_path in expected_paths.items():
        if _require_str(em[field], f"{ctx}.{field}") != expected_path:
            raise MapExportError(f"{ctx}.{field} must be {expected_path!r}")
    for field in ("data_sha256", "preview_sha256", "minimap_sha256"):
        h = _require_str(em[field], f"{ctx}.{field}")
        if not _HEX64_RE.fullmatch(h):
            raise MapExportError(f"{ctx}.{field}: invalid sha256 hex digest {h!r}")
    return dict(em)


def validate_maps_manifest(
    manifest: Mapping[str, object], maps: Mapping[str, Mapping[str, object]]
) -> None:
    """Validate `maps_manifest.data` strictly against built map payloads."""
    try:
        if not isinstance(maps, Mapping):
            raise MapExportError("maps must be a mapping")
        if not all(isinstance(k, str) for k in maps.keys()):
            raise MapExportError("maps keys must be strings")
        if set(maps.keys()) != set(EXPECTED_MAP_IDS):
            raise MapExportError("maps mapping does not contain the exact 9 map ids")
        mm = _require_mapping(manifest, "maps_manifest", _MANIFEST_KEYS)
        if _clean_int(mm["schema_version"], "maps_manifest.schema_version") != MAP_SCHEMA_VERSION:
            raise MapExportError("maps_manifest: unsupported schema_version")
        entries = _require_list(mm["maps"], "maps_manifest.maps", min_len=9, max_len=9)
        prev_id = ""
        for idx, raw_entry in enumerate(entries):
            ectx = f"maps_manifest.maps[{idx}]"
            entry = _validate_manifest_entry(raw_entry, ectx)
            mid = str(entry["id"])
            if idx > 0 and mid <= prev_id:
                raise MapExportError(f"{ectx}: entries must be sorted by id ascending")
            prev_id = mid
            if mid not in maps:
                raise MapExportError(f"{ectx}: map payload {mid!r} missing")
            payload = maps[mid]
            if not isinstance(payload, Mapping):
                raise MapExportError(f"{ectx}: map payload not a mapping")
            validate_map_data(payload, map_id=mid)
            map_id = payload.get("id")
            if map_id != mid:
                raise MapExportError(f"{ectx}: payload id mismatch")
            for field in (
                "name",
                "display_key",
                "num_players",
                "is_multiplayer",
                "is_campaign",
                "is_shell_map",
                "width",
                "height",
                "playable_width",
                "playable_height",
            ):
                if field not in payload or entry[field] != payload[field]:
                    raise MapExportError(f"{ectx}.{field}: does not match map payload")
            for field in ("data_sha256", "preview_sha256", "minimap_sha256"):
                _require_str(entry[field], f"{ectx}.{field}")
        if [str(e["id"]) for e in entries] != list(EXPECTED_MAP_IDS):
            raise MapExportError("maps_manifest.maps: exact 9 map ids required in sorted order")
        _scan_trademarks(mm, "maps_manifest")
    except MapExportError:
        raise
    except (OSError, ValueError, TypeError, KeyError, IndexError, RecursionError) as exc:
        raise MapExportError(f"maps manifest validation failed: {exc}") from exc


# ---------------------------------------------------------------------------
# Atomic multi-root writer & export
# ---------------------------------------------------------------------------

def _ensure_dir_tracked(directory: Path, created_dirs: List[Path]) -> None:
    # Reject symlink/reparse points on `directory` itself and every existing ancestor.
    _reject_symlink_or_junction(directory, "map output directory", check_ancestors=True)
    chain: List[Path] = []
    cur = directory
    while not cur.exists():
        chain.append(cur)
        parent = cur.parent
        if parent == cur:
            break
        cur = parent
    for d in reversed(chain):
        _reject_symlink_or_junction(d, "map output directory", check_ancestors=True)
        if d.exists():
            try:
                st = os.lstat(d)
            except OSError as exc:
                raise MapExportError(f"failed lstat on output directory {d!r}: {exc}") from exc
            if not stat.S_ISDIR(st.st_mode):
                raise MapExportError(f"output path exists and is not a directory: {d!r}")
            continue
        try:
            os.mkdir(d)
            created_dirs.append(d)
        except OSError as exc:
            raise MapExportError(f"failed creating output directory {d!r}: {exc}") from exc
    try:
        st = os.lstat(directory)
    except OSError as exc:
        raise MapExportError(f"failed lstat on output directory {directory!r}: {exc}") from exc
    if not stat.S_ISDIR(st.st_mode):
        raise MapExportError(f"output directory is not a real directory: {directory!r}")
    _reject_symlink_or_junction(directory, "map output directory", check_ancestors=True)


def _write_staged_multi(
    payloads: List[Tuple[Path, str, bytes]],
) -> None:
    """Atomically stage+replace files under multiple roots, rolling back on failure."""
    created_dirs: List[Path] = []
    created_tmps: List[Path] = []
    staged: List[Tuple[Path, Path, Optional[bytes]]] = []
    replaced: List[Tuple[Path, Optional[bytes]]] = []
    token = secrets.token_hex(8)
    open_flags = (
        os.O_WRONLY
        | os.O_CREAT
        | os.O_EXCL
        | getattr(os, "O_BINARY", 0)
        | getattr(os, "O_NOFOLLOW", 0)
    )

    def _cleanup() -> None:
        for tp in created_tmps:
            try:
                if tp.exists() and not tp.is_symlink():
                    tp.unlink()
            except OSError:
                pass
        for fp, old_bytes in reversed(replaced):
            try:
                if old_bytes is None:
                    if fp.exists() and not fp.is_symlink():
                        fp.unlink()
                else:
                    if not fp.is_symlink() and fp.is_file():
                        fp.write_bytes(old_bytes)
            except OSError:
                pass
        for d in reversed(created_dirs):
            try:
                if d.is_dir():
                    d.rmdir()
            except OSError:
                pass

    try:
        for root, rel_path, raw in payloads:
            try:
                final_path = root.joinpath(*rel_path.split("/"))
                parent = final_path.parent
                _ensure_dir_tracked(parent, created_dirs)
                _reject_symlink_or_junction(final_path, rel_path, check_ancestors=True)
                try:
                    existing_stat = os.lstat(final_path)
                except FileNotFoundError:
                    existing_stat = None
                except OSError as exc:
                    raise MapExportError(f"failed lstat on output file {final_path!r}: {exc}") from exc
                if existing_stat is not None:
                    if not stat.S_ISREG(existing_stat.st_mode):
                        raise MapExportError(
                            f"output file path is not a regular file: {final_path!r}"
                        )
                    if existing_stat.st_size > MAX_EXISTING_FILE_BYTES:
                        raise MapExportError(f"existing output file too large: {final_path!r}")
                    old_bytes: Optional[bytes] = final_path.read_bytes()
                else:
                    old_bytes = None
                tmp_path = parent / f".{final_path.name}.{os.getpid()}.{token}.tmp"
                _reject_symlink_or_junction(tmp_path, rel_path, check_ancestors=True)
                fd = os.open(str(tmp_path), open_flags, 0o644)
                created_tmps.append(tmp_path)
                try:
                    view = memoryview(raw)
                    written = 0
                    while written < len(view):
                        n = os.write(fd, view[written:])
                        if n <= 0:
                            raise OSError(f"short write to {tmp_path!r}")
                        written += n
                    os.fsync(fd)
                finally:
                    os.close(fd)
                staged.append((tmp_path, final_path, old_bytes))
            except MapExportError:
                raise
            except (OSError, ValueError, TypeError) as exc:
                raise MapExportError(f"failed staging output {rel_path!r}: {exc}") from exc

        for tmp_path, final_path, old_bytes in staged:
            _reject_symlink_or_junction(final_path, final_path.name, check_ancestors=False)
            os.replace(str(tmp_path), str(final_path))
            replaced.append((final_path, old_bytes))
    except MapExportError:
        _cleanup()
        raise
    except (OSError, ValueError, TypeError) as exc:
        _cleanup()
        raise MapExportError(f"failed writing staged map outputs: {exc}") from exc


def export_maps(data_out: Path, assets_out: Path) -> Dict[str, object]:
    """Export all 9 map `.data` payloads, manifest, previews, and minimaps atomically."""
    try:
        data_root = _validate_output_root(data_out, "data_out")
        assets_root = _validate_output_root(assets_out, "assets_out")
        if (
            data_root == assets_root
            or data_root in assets_root.parents
            or assets_root in data_root.parents
        ):
            raise MapExportError(
                f"data_out and assets_out must be distinct non-overlapping directories: {data_root!r}, {assets_root!r}"
            )

        maps, previews, minimaps = build_all_map_assets()
        serialized_maps: Dict[str, bytes] = {}
        for mid in EXPECTED_MAP_IDS:
            raw_map = _dump_json(maps[mid], f"maps/{mid}.data")
            if len(raw_map) > MAX_MAP_FILE_BYTES:
                raise MapExportError(
                    f"map {mid}: serialized data {len(raw_map)} bytes exceeds "
                    f"MAX_MAP_FILE_BYTES {MAX_MAP_FILE_BYTES}"
                )
            serialized_maps[mid] = raw_map

        manifest_entries: List[Dict[str, object]] = []
        for mid in EXPECTED_MAP_IDS:
            manifest_entries.append(
                _build_manifest_entry(
                    maps[mid],
                    data_sha256=hashlib.sha256(serialized_maps[mid]).hexdigest(),
                    preview_sha256=hashlib.sha256(previews[mid]).hexdigest(),
                    minimap_sha256=hashlib.sha256(minimaps[mid]).hexdigest(),
                )
            )
        manifest: Dict[str, object] = {
            "maps": manifest_entries,
            "schema_version": MAP_SCHEMA_VERSION,
        }
        validate_maps_manifest(manifest, maps)
        manifest_raw = _dump_json(manifest, "maps_manifest.data")

        payloads: List[Tuple[Path, str, bytes]] = []
        files_summary: Dict[str, Dict[str, object]] = {}

        def _add(root: Path, rel: str, raw: bytes) -> None:
            payloads.append((root, rel, raw))
            files_summary[rel] = {
                "bytes": len(raw),
                "sha256": hashlib.sha256(raw).hexdigest(),
            }

        for mid in EXPECTED_MAP_IDS:
            _add(data_root, f"maps/{mid}.data", serialized_maps[mid])
        _add(data_root, "maps_manifest.data", manifest_raw)
        for mid in EXPECTED_MAP_IDS:
            _add(assets_root, f"maps/{mid}/preview.png", previews[mid])
            _add(assets_root, f"maps/{mid}/minimap.png", minimaps[mid])

        _write_staged_multi(payloads)
        return {
            "files": {k: files_summary[k] for k in sorted(files_summary)},
            "manifest_sha256": hashlib.sha256(manifest_raw).hexdigest(),
            "maps_count": len(maps),
        }
    except MapExportError:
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
        raise MapExportError(f"map export failed: {exc}") from exc
