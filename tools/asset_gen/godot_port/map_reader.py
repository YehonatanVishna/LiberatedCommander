# SPDX-License-Identifier: GPL-3.0-or-later
"""Exact reader for SAGE `.map` DataChunk files produced by `map_writer.MapBuilder`.

Inverts `MapBuilder.build_map_bytes` field-for-field using `DataChunkReader`.
Separates waypoint objects (`*Waypoints/Waypoint`) from placed world objects while
preserving original properties for lossless verification.

For `PlayerScriptsList` subchunks inside `SidesList`:
- `result["player_scripts_bodies"]` is the complete ordered list of every
  `PlayerScriptsList` chunk body (bytes) so none are ever dropped when a map
  contains multiple such chunks.
- `result["player_scripts_body"]` is the first body (`b""` if none) for
  backwards compatibility with single-chunk consumers.
- `result["player_scripts_version"]` is the version of the most recent chunk.
"""

from __future__ import annotations

import struct
from pathlib import Path
from typing import Any, Dict, List, Tuple, Union

from ..formats import datachunk

WAYPOINT_OBJECT_NAME = "*Waypoints/Waypoint"

MAX_DATA_SIZE = 100_000_000
MAX_LIST_COUNT = 10_000_000
MAX_BOUNDARIES = 1024
MAX_HEIGHTMAP_DIM = 100_000


class MapFormatError(ValueError):
    """Raised for malformed/truncated/implausible `.map` DataChunk input."""


def _as_bool(v: Any) -> bool:
    if isinstance(v, bool):
        return v
    if isinstance(v, (int, float)):
        return v != 0
    if isinstance(v, str):
        return v.strip().lower() in ("yes", "true", "1")
    return False


def _as_int_strict(v: Any, field_name: str) -> int:
    if isinstance(v, bool):
        raise MapFormatError(f"invalid waypoint int property {field_name}={v!r}")
    if isinstance(v, int):
        return v
    if isinstance(v, str):
        try:
            return int(v.strip())
        except ValueError as exc:
            raise MapFormatError(f"invalid waypoint int property {field_name}={v!r}") from exc
    raise MapFormatError(f"invalid waypoint int property {field_name}={v!r}")


def _check_count(n: int, name: str, raw_len: int, min_stride: int = 1) -> int:
    if n < 0 or n > MAX_LIST_COUNT:
        raise MapFormatError(f"invalid {name} count {n}")
    if min_stride > 0 and n * min_stride > raw_len:
        raise MapFormatError(f"implausible {name} count {n} for file size {raw_len}")
    return n


def _read_light_spec(r: datachunk.DataChunkReader) -> Dict[str, Tuple[float, float, float]]:
    ambient = (r.read_real(), r.read_real(), r.read_real())
    diffuse = (r.read_real(), r.read_real(), r.read_real())
    light_pos = (r.read_real(), r.read_real(), r.read_real())
    return {"ambient": ambient, "diffuse": diffuse, "light_pos": light_pos}


def _parse_heightmap(r: datachunk.DataChunkReader, version: int, raw_len: int) -> Dict[str, Any]:
    w = r.read_int()
    h = r.read_int()
    border = r.read_int()
    n_bounds = r.read_int()
    if w <= 0 or h <= 0:
        raise MapFormatError(f"invalid HeightMapData dimensions {w}x{h}")
    if w > MAX_HEIGHTMAP_DIM or h > MAX_HEIGHTMAP_DIM:
        raise MapFormatError(f"implausible HeightMapData dimensions {w}x{h}")
    if border < 0:
        raise MapFormatError(f"invalid HeightMapData border {border}")
    if n_bounds < 0 or n_bounds > MAX_BOUNDARIES:
        raise MapFormatError(f"invalid HeightMapData boundary count {n_bounds}")
    if n_bounds * 8 > raw_len:
        raise MapFormatError(f"implausible HeightMapData boundary count {n_bounds} for file size {raw_len}")
    bounds = [(r.read_int(), r.read_int()) for _ in range(n_bounds)]
    data_size = r.read_int()
    if data_size <= 0 or data_size > MAX_DATA_SIZE:
        raise MapFormatError(f"invalid HeightMapData data_size {data_size}")
    if data_size > raw_len:
        raise MapFormatError(f"implausible HeightMapData data_size {data_size} for file size {raw_len}")
    if data_size != w * h:
        raise MapFormatError(f"HeightMapData data_size {data_size} != width*height {w * h}")
    heights = r.read_bytes(data_size)
    return {
        "version": version,
        "width": w,
        "height": h,
        "border": border,
        "boundaries": bounds,
        "data_size": data_size,
        "heights": heights,
    }


def _parse_blend_tiles(
    r: datachunk.DataChunkReader,
    version: int,
    hm_info: Dict[str, Any],
    raw_len: int,
) -> Dict[str, Any]:
    data_size = r.read_int()
    if data_size <= 0 or data_size > MAX_DATA_SIZE:
        raise MapFormatError(f"invalid BlendTileData data_size {data_size}")
    if data_size != hm_info["data_size"]:
        raise MapFormatError(
            f"BlendTileData data_size {data_size} != HeightMapData data_size {hm_info['data_size']}"
        )
    # Four int16 arrays of `data_size` entries must fit inside the file.
    if data_size * 8 > raw_len:
        raise MapFormatError(f"implausible BlendTileData data_size {data_size} for file size {raw_len}")

    fmt_h = f"<{data_size}h"
    tile_indices = list(struct.unpack(fmt_h, r.read_bytes(data_size * 2)))
    blend_indices = list(struct.unpack(fmt_h, r.read_bytes(data_size * 2)))
    extra_blend_indices = list(struct.unpack(fmt_h, r.read_bytes(data_size * 2)))
    cliff_info_indices = list(struct.unpack(fmt_h, r.read_bytes(data_size * 2)))
    hm_w = hm_info["width"]
    hm_h = hm_info["height"]
    cliff_byte_width = (hm_w + 7) // 8
    cliff_bits = r.read_bytes(hm_h * cliff_byte_width)

    num_bitmap_tiles = r.read_int()
    n_blend_slots = _check_count(r.read_int(), "blend slots", raw_len, 18)
    if n_blend_slots < 1:
        raise MapFormatError(f"invalid blend slots count {n_blend_slots}")
    n_cliff_slots = _check_count(r.read_int(), "cliff slots", raw_len, 38)
    if n_cliff_slots < 1:
        raise MapFormatError(f"invalid cliff slots count {n_cliff_slots}")
    n_classes = _check_count(r.read_int(), "terrain classes", raw_len, 16)
    classes: List[Dict[str, Any]] = []
    for _ in range(n_classes):
        first_tile = r.read_int()
        num_tiles = r.read_int()
        twidth = r.read_int()
        _is_gdf = r.read_int()
        name = r.read_ascii()
        classes.append({"first_tile": first_tile, "num_tiles": num_tiles, "width": twidth, "name": name})

    n_edge_tiles = _check_count(r.read_int(), "edge tiles", raw_len, 4)
    edge_tiles = [r.read_int() for _ in range(n_edge_tiles)]
    # Writer emits `w.write_int(0)` twice: first edge-tile count (0), then edge-class count (0).
    n_edge_classes = _check_count(r.read_int(), "edge classes", raw_len, 2)
    edge_classes = [r.read_ascii() for _ in range(n_edge_classes)]

    blended_tiles: List[Dict[str, Any]] = []
    # Slot 0 is reserved and NOT written by MapBuilder (count = len + 1).
    for _ in range(n_blend_slots - 1):
        blended_tiles.append({
            "blend_ndx": r.read_int(),
            "horiz": r.read_byte(),
            "vert": r.read_byte(),
            "right_diagonal": r.read_byte(),
            "left_diagonal": r.read_byte(),
            "inverted": r.read_byte(),
            "long_diagonal": r.read_byte(),
            "custom_blend_edge_class": r.read_int(),
            "flags": r.read_uint(),
        })

    cliff_infos: List[Dict[str, Any]] = []
    for _ in range(n_cliff_slots - 1):
        ci: Dict[str, Any] = {"tileIndex": r.read_int()}
        for k in ("u0", "v0", "u1", "v1", "u2", "v2", "u3", "v3"):
            ci[k] = r.read_real()
        ci["flip"] = bool(r.read_byte())
        ci["mutant"] = bool(r.read_byte())
        cliff_infos.append(ci)

    return {
        "version": version,
        "tile_indices": tile_indices,
        "blend_indices": blend_indices,
        "extra_blend_indices": extra_blend_indices,
        "cliff_info_indices": cliff_info_indices,
        "cliff_bits": cliff_bits,
        "num_bitmap_tiles": num_bitmap_tiles,
        "terrain_classes": classes,
        "edge_tiles": edge_tiles,
        "edge_classes": edge_classes,
        "blended_tiles": blended_tiles,
        "cliff_infos": cliff_infos,
    }


def _read_map_bytes_inner(raw: bytes) -> Dict[str, Any]:
    raw_len = len(raw)

    # Pass 1: locate and parse HeightMapData independent of top-level chunk order
    # (BlendTileData needs the heightmap width/height/data_size).
    r = datachunk.DataChunkReader(raw)
    hm_info: Union[Dict[str, Any], None] = None
    while not r.eof():
        label, version, _size = r.open_chunk()
        if label == "HeightMapData":
            hm_info = _parse_heightmap(r, version, raw_len)
        r.close_chunk()
    if hm_info is None:
        raise MapFormatError("missing HeightMapData chunk")

    result: Dict[str, Any] = {"heightmap": hm_info}

    # Pass 2: parse every top-level chunk in file order.
    r = datachunk.DataChunkReader(raw)
    while not r.eof():
        label, version, _size = r.open_chunk()
        if label == "HeightMapData":
            r.close_chunk()
            continue
        if label == "BlendTileData":
            result["blend_tiles"] = _parse_blend_tiles(r, version, hm_info, raw_len)
        elif label == "WorldInfo":
            result["world_dict"] = r.read_dict_values()
            result["world_info_version"] = version
        elif label == "SidesList":
            n_sides = _check_count(r.read_int(), "sides", raw_len, 6)
            sides = []
            for _ in range(n_sides):
                pd = r.read_dict_values()
                n_bl = _check_count(r.read_int(), "build list entries", raw_len, 34)
                build_list = []
                for _ in range(n_bl):
                    bl = {
                        "buildingName": r.read_ascii(),
                        "templateName": r.read_ascii(),
                        "x": r.read_real(),
                        "y": r.read_real(),
                        "z": r.read_real(),
                        "angle": r.read_real(),
                        "initiallyBuilt": r.read_bool(),
                        "numRebuilds": r.read_int(),
                        "script": r.read_ascii(),
                        "health": r.read_int(),
                        "whiner": r.read_bool(),
                        "unsellable": r.read_bool(),
                        "repairable": r.read_bool(),
                    }
                    build_list.append(bl)
                sides.append({"player_dict": pd, "build_list": build_list})
            n_teams = _check_count(r.read_int(), "teams", raw_len, 2)
            teams = [r.read_dict_values() for _ in range(n_teams)]
            # Nested PlayerScriptsList chunk(s): preserve raw body bytes losslessly.
            # `player_scripts_bodies` is the complete ordered list of all bodies;
            # `player_scripts_body` keeps single-chunk backwards compatibility (first body).
            ps_bodies: List[bytes] = []
            while not r.at_end_of_chunk():
                sub_label, sub_ver, sub_size = r.open_chunk()
                if sub_size < 0:
                    raise MapFormatError(f"negative {sub_label!r} chunk size {sub_size}")
                if sub_label == "PlayerScriptsList":
                    result["has_player_scripts_chunk"] = True
                    result["player_scripts_version"] = sub_ver
                    ps_bodies.append(r.read_remaining())
                r.close_chunk()
            result["player_scripts_bodies"] = ps_bodies
            result["player_scripts_body"] = ps_bodies[0] if ps_bodies else b""
            result["sides"] = sides
            result["teams"] = teams
            result["sides_version"] = version
        elif label == "ObjectsList":
            raw_objects = []
            objects = []
            waypoints = []
            while not r.at_end_of_chunk():
                sub_label, _sub_ver, sub_size = r.open_chunk()
                if sub_size < 0:
                    raise MapFormatError(f"negative {sub_label!r} chunk size {sub_size}")
                if sub_label != "Object":
                    r.close_chunk()
                    continue
                entry = {
                    "x": r.read_real(),
                    "y": r.read_real(),
                    "z": r.read_real(),
                    "angle": r.read_real(),
                    "flags": r.read_int(),
                    "name": r.read_ascii(),
                    "properties": r.read_dict_values(),
                }
                raw_objects.append(entry)
                if entry["name"] == WAYPOINT_OBJECT_NAME:
                    props = entry["properties"]
                    labels = [
                        str(props[k])
                        for k in ("waypointPathLabel1", "waypointPathLabel2", "waypointPathLabel3")
                        if k in props and str(props[k])
                    ]
                    waypoints.append({
                        "waypoint_id": _as_int_strict(props.get("waypointID", 0), "waypointID"),
                        "waypoint_name": str(props.get("waypointName", "")),
                        "x": entry["x"],
                        "y": entry["y"],
                        "z": entry["z"],
                        "path_labels": labels,
                        "bi_directional": _as_bool(props.get("waypointPathBiDirectional", False)),
                        "properties": props,
                    })
                else:
                    objects.append(entry)
                r.close_chunk()
            result["raw_objects"] = raw_objects
            result["objects"] = objects
            result["waypoints"] = waypoints
        elif label == "WaypointsList":
            n_links = _check_count(r.read_int(), "waypoint links", raw_len, 8)
            links = [(r.read_int(), r.read_int()) for _ in range(n_links)]
            result["waypoint_links"] = links
        elif label == "PolygonTriggers":
            n_trig = _check_count(r.read_int(), "polygon triggers", raw_len, 18)
            triggers = []
            for _ in range(n_trig):
                trig = {
                    "name": r.read_ascii(),
                    "layer_name": r.read_ascii(),
                    "trigger_id": r.read_int(),
                    "is_water": r.read_bool(),
                    "is_river": r.read_bool(),
                    "river_start": r.read_int(),
                }
                n_pts = _check_count(r.read_int(), "polygon trigger points", raw_len, 12)
                trig["points"] = [(r.read_int(), r.read_int(), r.read_int()) for _ in range(n_pts)]
                triggers.append(trig)
            result["polygon_triggers"] = triggers
        elif label == "GlobalLighting":
            tod = r.read_int()
            tod_lights = []
            for _ in range(4):
                specs = [_read_light_spec(r) for _ in range(6)]
                tod_lights.append({
                    "terrain_main": specs[0],
                    "object_main": specs[1],
                    "object_1": specs[2],
                    "object_2": specs[3],
                    "terrain_1": specs[4],
                    "terrain_2": specs[5],
                })
            shadow_color = r.read_uint()
            result["lighting"] = {
                "time_of_day": tod,
                "times_of_day": tod_lights,
                "shadow_color": shadow_color,
            }
        # Always advance cursor exactly to end of current chunk boundary.
        r.close_chunk()

    return result


def read_map_bytes(raw: bytes) -> Dict[str, Any]:
    try:
        return _read_map_bytes_inner(raw)
    except MapFormatError:
        raise
    except (ValueError, EOFError, KeyError, RuntimeError, struct.error, ArithmeticError) as exc:
        raise MapFormatError(f"malformed map data: {type(exc).__name__}: {exc}") from exc


def read_map_file(path: Union[str, Path]) -> Dict[str, Any]:
    return read_map_bytes(Path(path).read_bytes())
