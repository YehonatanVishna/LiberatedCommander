# SPDX-License-Identifier: GPL-3.0-or-later
"""Self-contained pure-stdlib tests for INC-P1-D (maps exporter & export_godot).

Zero skips, zero Pillow dependency, temp dirs only (never relies on pre-existing
`build/` or OS-installed fonts).
"""

from __future__ import annotations

import collections
import contextlib
import copy
from decimal import Decimal
import hashlib
import importlib.util
import io
import json
import os
import re
import shutil
import struct
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from tools.asset_gen import roster
from tools.asset_gen.audio import gen_music, gen_sfx, gen_voices
from tools.asset_gen.export_godot import (
    glb_writer,
    image_codecs,
    map_exporter,
)
from tools.asset_gen.formats import ani_writer, tga_writer
from tools.asset_gen.models import gen_models

REPO_ROOT = Path(__file__).resolve().parents[4]
MAP_PALETTE = {
    "Grass_01": (78, 124, 68),
    "Dirt_01": (146, 118, 82),
    "DesertSand_01": (204, 170, 110),
    "DesertRock_01": (132, 102, 74),
    "Snow_01": (212, 224, 236),
    "UrbanAsphalt_01": (96, 100, 106),
}
FORBIDDEN_TRADEMARK_RE = re.compile(
    r"(?:command[\s_.-]*(?:&|and)[\s_.-]*conquer|"
    r"(?<![a-z0-9])c[\s_.-]*&[\s_.-]*c(?:(?![a-z])|(?=generals))|"
    r"(?<![a-z])generals(?![a-z])|zero[\s_.-]*hour|electronic[\s_.-]*arts|"
    r"(?<![a-z])ea[\s_.-]*games(?![a-z]))",
    re.IGNORECASE,
)
ANIMATED_CURSORS = {
    "Move", "AttackMove", "Target", "AttackObj", "ForceAttackObj", "ForceAttackGround",
    "Build", "CaptureBuilding", "PlaceBeacon", "SetRallyPoint", "Waypoint",
    "DoRepair", "LaserGuidedMissiles", "ParticleUplinkCannon", "EnterFriendly", "EnterAggressive",
}


def _tree_sha_map(root: Path) -> dict[str, str]:
    return {
        p.relative_to(root).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
        for p in sorted(root.rglob("*"))
        if p.is_file()
    }


def _load_export_godot_module():
    spec = importlib.util.spec_from_file_location(
        "export_godot_script", REPO_ROOT / "tools" / "asset_gen" / "export_godot.py"
    )
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


EG = _load_export_godot_module()


class _EmptyPath:
    def __fspath__(self) -> str:
        return ""


def _make_image(width: int, height: int, seed: int) -> tga_writer.ImageRGBA:
    buf = bytearray(width * height * 4)
    for y in range(height):
        for x in range(width):
            i = (y * width + x) * 4
            buf[i] = (x * 17 + y * 5 + seed * 13 + 7) & 0xFF
            buf[i + 1] = (x * 7 + y * 11 + seed * 29 + 19) & 0xFF
            buf[i + 2] = (x * 3 + y * 19 + seed * 41 + 31) & 0xFF
            buf[i + 3] = 255
    return tga_writer.ImageRGBA(width, height, buf)


def _write_tga(path: Path, width: int, height: int, seed: int, bits: int = 24) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    _make_image(width, height, seed).save_tga(path, bits=bits, flip_v=True)


def _make_pcm_wav(
    sample_rate: int = 22050, channels: int = 1, bits: int = 16, samples: int = 32
) -> bytes:
    block_align = channels * (bits // 8)
    byte_rate = sample_rate * block_align
    data_size = samples * block_align
    fmt_payload = struct.pack("<HHIIHH", 1, channels, sample_rate, byte_rate, block_align, bits)
    data_payload = bytes((i * 17) & 0xFF for i in range(data_size))
    body = (
        b"WAVE"
        + b"fmt "
        + struct.pack("<I", len(fmt_payload))
        + fmt_payload
        + b"data"
        + struct.pack("<I", data_size)
        + data_payload
    )
    return b"RIFF" + struct.pack("<I", len(body)) + body


def _make_mp3_bytes(with_id3: bool = True) -> bytes:
    frame = b"\xff\xfb\x90\x00" + b"\x00" * 64
    if not with_id3:
        return frame
    tag_body = b"TIT2\x00\x00\x00\x04\x00\x00\x00test"
    sz = len(tag_body)
    syncsafe = bytes(((sz >> 21) & 0x7F, (sz >> 14) & 0x7F, (sz >> 7) & 0x7F, sz & 0x7F))
    return b"ID3\x03\x00\x00" + syncsafe + tag_body + frame


def _make_fake_sfnt(magic: bytes = b"\x00\x01\x00\x00", num_tables: int = 2) -> bytes:
    header = magic + struct.pack(">HHHH", num_tables, 32, 1, 0)
    entries = b"".join(
        struct.pack(">4sIII", f"tb{i:02d}".encode("ascii"), 0, 12 + num_tables * 16, 4)
        for i in range(num_tables)
    )
    return header + entries + b"\x00\x01\x02\x03"


def _canonical_json_bytes(obj: object) -> bytes:
    return json.dumps(
        obj, sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False
    ).encode("utf-8")


def _expected_emerald_rect_pixel(
    map_doc: dict, px: int, py: int, *, apply_water: bool = True
) -> tuple[int, int, int, int]:
    """Independent Emerald minimap sample (river polygon is [0,1600]x[700,900])."""
    size = 256
    playable_w = map_doc["playable_width"]
    playable_h = map_doc["playable_height"]
    width = map_doc["width"]
    height = map_doc["height"]
    border = map_doc["border"]
    heights = map_doc["heights"]
    tci = map_doc["tile_class_index"]
    classes = [tc["name"] for tc in map_doc["terrain_classes"]]
    cell_x = px * playable_w / 256.0
    cell_y = (255 - py) * playable_h / 256.0
    gx = min(width - 1, int(cell_x) + border)
    gy = min(height - 1, int(cell_y) + border)
    idx = gy * width + gx
    base = MAP_PALETTE[classes[tci[idx]]]
    h = heights[idx]
    sx = heights[gy * width + min(width - 1, gx + 1)] - heights[gy * width + max(0, gx - 1)]
    sy = heights[min(height - 1, gy + 1) * width + gx] - heights[max(0, gy - 1) * width + gx]
    shade = max(0.45, min(1.32, 0.78 + (h / 255.0) * 0.28 + (-sx + sy) * 0.022))
    r = max(0, min(255, int(round(base[0] * shade))))
    g = max(0, min(255, int(round(base[1] * shade))))
    b = max(0, min(255, int(round(base[2] * shade))))
    world_x = cell_x * 10.0
    world_y = cell_y * 10.0
    if apply_water and 0.0 < world_x < 1600.0 and 700.0 < world_y < 900.0:
        depth = max(0.0, min(1.0, 1.0 - max(0.0, (h - 24.0) / 28.0)))
        if depth > 0.15:
            alpha = min(0.78, depth * 0.85)
            r = max(0, min(255, int(round(r * (1.0 - alpha) + 42.0 * alpha))))
            g = max(0, min(255, int(round(g * (1.0 - alpha) + 118.0 * alpha))))
            b = max(0, min(255, int(round(b * (1.0 - alpha) + 178.0 * alpha))))
    return (r, g, b, 255)


def _fmt_coord(v: object) -> str:
    r = round(float(v), 6)
    if r == 0.0:
        return "0"
    norm = format(Decimal(f"{r:.6f}").normalize(), "f")
    if "." in norm:
        norm = norm.rstrip("0").rstrip(".")
    return "0" if norm in ("", "-0") else norm


def _point_in_poly(x: float, y: float, pts: list[list[int]]) -> bool:
    inside = False
    j = len(pts) - 1
    for i in range(len(pts)):
        xi, yi = pts[i][0], pts[i][1]
        xj, yj = pts[j][0], pts[j][1]
        if ((yi > y) != (yj > y)) and (x < (xj - xi) * (y - yi) / float(yj - yi) + xi):
            inside = not inside
        j = i
    return inside


def _expected_minimap_pixel(map_doc: dict, px: int, py: int) -> tuple[int, int, int, int]:
    """Independent implementation of the spec-card minimap formula for sample checks."""
    size = 256
    playable_w = map_doc["playable_width"]
    playable_h = map_doc["playable_height"]
    width = map_doc["width"]
    height = map_doc["height"]
    border = map_doc["border"]
    heights = map_doc["heights"]
    tci = map_doc["tile_class_index"]
    classes = [tc["name"] for tc in map_doc["terrain_classes"]]
    cell_x = px * playable_w / 256.0
    cell_y = (255 - py) * playable_h / 256.0
    gx = min(width - 1, int(cell_x) + border)
    gy = min(height - 1, int(cell_y) + border)
    idx = gy * width + gx
    base = MAP_PALETTE[classes[tci[idx]]]
    h = heights[idx]
    sx = heights[gy * width + min(width - 1, gx + 1)] - heights[gy * width + max(0, gx - 1)]
    sy = heights[min(height - 1, gy + 1) * width + gx] - heights[max(0, gy - 1) * width + gx]
    shade = max(0.45, min(1.32, 0.78 + (h / 255.0) * 0.28 + (-sx + sy) * 0.022))
    r = max(0, min(255, int(round(base[0] * shade))))
    g = max(0, min(255, int(round(base[1] * shade))))
    b = max(0, min(255, int(round(base[2] * shade))))
    wx = cell_x * 10.0
    wy = cell_y * 10.0
    in_water = any(
        _point_in_poly(wx, wy, [list(p) for p in poly["points"]])
        for poly in map_doc["water_polygons"]
    )
    if in_water:
        depth = max(0.0, min(1.0, 1.0 - max(0.0, (h - 24.0) / 28.0)))
        if depth > 0.15:
            alpha = min(0.78, depth * 0.85)
            r = max(0, min(255, int(round(r * (1.0 - alpha) + 42.0 * alpha))))
            g = max(0, min(255, int(round(g * (1.0 - alpha) + 118.0 * alpha))))
            b = max(0, min(255, int(round(b * (1.0 - alpha) + 178.0 * alpha))))
    return (r, g, b, 255)


class MapExporterTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls._tmp = tempfile.TemporaryDirectory(prefix="lc_map_base_")
        cls.maps = map_exporter.build_all_maps()

    @classmethod
    def tearDownClass(cls) -> None:
        cls._tmp.cleanup()

    def test_maps_export_determinism_schema_parity_and_pngs(self) -> None:
        with tempfile.TemporaryDirectory(prefix="lc_map_exp_") as td:
            root = Path(td)
            data_a, assets_a = root / "a_data", root / "a_assets"
            data_b, assets_b = root / "b_data", root / "b_assets"
            res_a = map_exporter.export_maps(data_a, assets_a)
            res_b = map_exporter.export_maps(data_b, assets_b)

            self.assertEqual(res_a, res_b)
            self.assertEqual(res_a["maps_count"], 9)
            self.assertEqual(len(res_a["files"]), 28)
            self.assertEqual(_tree_sha_map(data_a), _tree_sha_map(data_b))
            self.assertEqual(_tree_sha_map(assets_a), _tree_sha_map(assets_b))

            map_data_files = sorted((data_a / "maps").glob("*.data"))
            self.assertEqual(
                [p.stem for p in map_data_files], list(map_exporter.EXPECTED_MAP_IDS)
            )
            self.assertTrue((data_a / "maps_manifest.data").is_file())
            for mid in map_exporter.EXPECTED_MAP_IDS:
                self.assertTrue((data_a / "maps" / f"{mid}.data").is_file())
                self.assertTrue((assets_a / "maps" / mid / "preview.png").is_file())
                self.assertTrue((assets_a / "maps" / mid / "minimap.png").is_file())
                self.assertFalse((data_a / "maps" / f"{mid}.data").read_bytes().count(b"\r"))
                self.assertFalse((data_a / "maps" / f"{mid}.data").read_bytes().startswith(b"\xef\xbb\xbf"))

            manifest = json.loads((data_a / "maps_manifest.data").read_bytes().decode("utf-8"))
            self.assertEqual(manifest["schema_version"], 1)
            self.assertEqual(len(manifest["maps"]), 9)
            self.assertEqual([e["id"] for e in manifest["maps"]], list(map_exporter.EXPECTED_MAP_IDS))
            manifest_by_id = {e["id"]: e for e in manifest["maps"]}
            self.assertEqual(
                (data_a / "maps_manifest.data").read_bytes(),
                _canonical_json_bytes(manifest),
            )

            maps_spec = json.loads(
                (REPO_ROOT / "docs" / "godot-port" / "spec" / "maps_spec.json").read_text(
                    encoding="utf-8"
                )
            )
            spec_by_name = {m["name"]: m for m in maps_spec["maps"]}
            loaded: dict[str, dict] = {}
            for mid in map_exporter.EXPECTED_MAP_IDS:
                raw = (data_a / "maps" / f"{mid}.data").read_bytes()
                self.assertEqual(raw, _canonical_json_bytes(json.loads(raw.decode("utf-8"))))
                self.assertIsNone(FORBIDDEN_TRADEMARK_RE.search(raw.decode("utf-8")))
                doc = json.loads(raw.decode("utf-8"))
                loaded[mid] = doc
                spec = spec_by_name[doc["name"]]
                self.assertEqual(doc["schema_version"], 1)
                self.assertEqual(doc["id"], mid)
                self.assertEqual(doc["display_key"], f"MAP:{doc['name']}")
                self.assertEqual(doc["height_scale"], "0.625")
                self.assertEqual(doc["world_xy_factor"], "10")
                self.assertEqual(doc["width"], spec["width"])
                self.assertEqual(doc["height"], spec["height"])
                self.assertEqual(
                    [doc["playable_width"], doc["playable_height"]],
                    spec["playable_size_cells"],
                )
                self.assertEqual(doc["border"], spec["border"])
                self.assertEqual(doc["num_players"], spec["num_players"])
                self.assertIs(doc["is_multiplayer"], spec["is_multiplayer"])
                self.assertEqual(doc["weather"], spec["weather"])
                self.assertEqual(doc["time_of_day"], spec["time_of_day"])
                self.assertEqual(
                    [tc["name"] for tc in doc["terrain_classes"]],
                    spec["terrain_classes"],
                )
                for tc in doc["terrain_classes"]:
                    self.assertTrue(tc["texture"].startswith("terrain/"))
                    self.assertTrue(tc["texture"].endswith(".png"))
                self.assertEqual(len(doc["heights"]), doc["width"] * doc["height"])
                self.assertTrue(all(type(h) is int and 0 <= h <= 255 for h in doc["heights"]))
                self.assertEqual(len(doc["tile_class_index"]), doc["width"] * doc["height"])
                self.assertTrue(all(type(ci) is int and 0 <= ci < 3 for ci in doc["tile_class_index"]))
                self.assertEqual(len(doc["objects"]), spec["num_objects"])
                self.assertEqual(len(doc["waypoints"]), spec["num_waypoints"])
                self.assertEqual(
                    sum(len(w["links"]) for w in doc["waypoints"]) // 2,
                    spec["num_waypoint_links"],
                )
                self.assertEqual(
                    dict(collections.Counter(o["template"] for o in doc["objects"])),
                    spec["placed_object_counts"],
                )
                self.assertEqual(
                    [w["name"] for w in doc["water_polygons"]],
                    spec["water_polygon_triggers"],
                )
                self.assertEqual(
                    [t["name"] for t in doc["perimeter_triggers"]],
                    spec["perimeter_triggers"],
                )
                all_path_labels = sorted(
                    {lbl for w in doc["waypoints"] for lbl in w["path_labels"]}
                )
                self.assertEqual(all_path_labels, spec["path_labels"])
                for w in doc["waypoints"]:
                    self.assertEqual(w["bi_directional"], bool(w["path_labels"]))
                for o in doc["objects"]:
                    self.assertIsInstance(o["owner"], str)
                    self.assertTrue(o["owner"])
                    self.assertNotIn("originalOwner", o["properties"])
                    self.assertTrue(all(isinstance(k, str) and isinstance(v, str) for k, v in o["properties"].items()))
                self.assertEqual(len(doc["lighting"]["times_of_day"]), 4)
                for tod in doc["lighting"]["times_of_day"]:
                    self.assertEqual(
                        sorted(tod.keys()),
                        sorted(["terrain_main", "object_main", "object_1", "object_2", "terrain_1", "terrain_2"]),
                    )
                    for spec_obj in tod.values():
                        for field in ("ambient", "diffuse", "light_pos"):
                            self.assertEqual(len(spec_obj[field]), 3)
                            for val in spec_obj[field]:
                                Decimal(val)
                if doc["water_polygons"]:
                    for wpoly in doc["water_polygons"]:
                        self.assertGreater(int(wpoly["trigger_id"]), 0)
                        self.assertEqual(wpoly["layer_name"], "")
                        self.assertIs(wpoly["is_river"], False)
                        self.assertEqual(wpoly["river_start"], 0)
                start_names = [
                    w["name"]
                    for w in doc["waypoints"]
                    if w["name"].startswith("Player_") and w["name"].endswith("_Start")
                ]
                self.assertEqual(sorted(start_names), sorted(spec["start_waypoints"]))
                self.assertEqual(
                    [s["name"] for s in doc["player_starts"]],
                    [f"Player_{i}_Start" for i in range(1, doc["num_players"] + 1)],
                )
                for start in doc["player_starts"]:
                    wp = next(w for w in doc["waypoints"] if w["name"] == start["name"])
                    self.assertEqual((start["x"], start["y"], start["z"]), (wp["x"], wp["y"], wp["z"]))
                cam_wp = next(
                    w for w in doc["waypoints"] if w["name"] == "InitialCameraPosition"
                )
                self.assertEqual(
                    (
                        doc["initial_camera"]["x"],
                        doc["initial_camera"]["y"],
                        doc["initial_camera"]["z"],
                    ),
                    (cam_wp["x"], cam_wp["y"], cam_wp["z"]),
                )
                self.assertEqual(
                    doc["tech_positions"],
                    [
                        {k: o[k] for k in ("template", "x", "y", "z")}
                        for o in doc["objects"]
                        if o["template"] in map_exporter.TECH_TEMPLATES
                    ],
                )
                self.assertEqual(
                    doc["supply_positions"],
                    [
                        {k: o[k] for k in ("template", "x", "y", "z")}
                        for o in doc["objects"]
                        if o["template"] == map_exporter.SUPPLY_TEMPLATE
                    ],
                )
                # waypoint link symmetry & sorted ids
                ids = [w["id"] for w in doc["waypoints"]]
                self.assertEqual(ids, sorted(set(ids)))
                by_id = {w["id"]: w for w in doc["waypoints"]}
                for wp in doc["waypoints"]:
                    self.assertEqual(wp["links"], sorted(set(wp["links"])))
                    for other in wp["links"]:
                        self.assertIn(wp["id"], by_id[other]["links"])

                entry = manifest_by_id[mid]
                self.assertEqual(entry["name"], doc["name"])
                self.assertEqual(entry["display_key"], doc["display_key"])
                self.assertEqual(entry["num_players"], doc["num_players"])
                self.assertEqual(entry["data_path"], f"maps/{mid}.data")
                self.assertEqual(entry["data_sha256"], hashlib.sha256(raw).hexdigest())
                preview_raw = (assets_a / entry["preview_path"]).read_bytes()
                minimap_raw = (assets_a / entry["minimap_path"]).read_bytes()
                self.assertEqual(entry["preview_sha256"], hashlib.sha256(preview_raw).hexdigest())
                self.assertEqual(entry["minimap_sha256"], hashlib.sha256(minimap_raw).hexdigest())
                preview_img = image_codecs.decode_png_rgba(preview_raw)
                minimap_img = image_codecs.decode_png_rgba(minimap_raw)
                self.assertEqual((preview_img.width, preview_img.height), (128, 128))
                self.assertEqual((minimap_img.width, minimap_img.height), (256, 256))

            # Campaign maps derived from larger bases keep all waypoints/perimeters
            # but expose only players 1..num_players in player_starts.
            cgla = loaded["campaign_gla"]
            self.assertEqual(cgla["num_players"], 2)
            self.assertEqual(len(cgla["player_starts"]), 2)
            self.assertEqual(len(cgla["waypoints"]), 79)
            self.assertEqual(len(cgla["perimeter_triggers"]), 12)
            self.assertTrue(cgla["is_campaign"])
            self.assertFalse(cgla["is_multiplayer"])
            shell = loaded["shellmapliberatedcommander"]
            self.assertTrue(shell["is_shell_map"])
            self.assertFalse(shell["is_multiplayer"])
            emerald = loaded["emerald_crossing"]
            self.assertEqual(len(emerald["water_polygons"]), 1)
            self.assertEqual(emerald["water_polygons"][0]["name"], "WaterArea_River")
            self.assertEqual(emerald["water_polygons"][0]["surface_z"], "24")
            self.assertEqual(
                emerald["water_polygons"][0]["points"],
                [[0, 700, 24], [1600, 700, 24], [1600, 900, 24], [0, 900, 24]],
            )

            # Preview PNG parity against the live gen_maps builder for one map.
            from tools.asset_gen.maps import gen_maps

            _mb, preview, _meta = gen_maps.build_dustbowl_valley()
            self.assertEqual(
                (assets_a / "maps" / "dustbowl_valley" / "preview.png").read_bytes(),
                image_codecs.encode_png_rgba(preview),
            )

            # Full builder parity for all 9 map payloads (heights, tile classes,
            # waypoint path labels/flags, object ownership/properties, lighting).
            builders = {
                "Dustbowl_Valley": gen_maps.build_dustbowl_valley,
                "Emerald_Crossing": gen_maps.build_emerald_crossing,
                "Frostline_Ridge": gen_maps.build_frostline_ridge,
                "Iron_Metropolis": gen_maps.build_iron_metropolis,
                "Six_Peaks_Basin": gen_maps.build_six_peaks_basin,
                "ShellMapLiberatedCommander": gen_maps.build_shell_map_liberatedcommander,
                "Campaign_USA": gen_maps.build_dustbowl_valley,
                "Campaign_China": gen_maps.build_emerald_crossing,
                "Campaign_GLA": gen_maps.build_six_peaks_basin,
            }
            campaign_specs = {
                spec_tuple[0]: spec_tuple for spec_tuple in gen_maps.CAMPAIGN_MAP_SPECS
            }
            mb_cache: dict[str, object] = {}
            for mid in map_exporter.EXPECTED_MAP_IDS:
                doc = loaded[mid]
                bname = doc["name"]
                if bname not in mb_cache:
                    mb_obj, prev_obj, meta_obj = builders[bname]()
                    if bname in campaign_specs:
                        _new_name, world_name, player_side, enemy_side, _base_name = campaign_specs[bname]
                        mb_obj, prev_obj, meta_obj = gen_maps._convert_to_campaign_map(  # noqa: SLF001
                            mb_obj, prev_obj, meta_obj, bname, world_name, player_side, enemy_side
                        )
                    mb_cache[bname] = mb_obj
                mb_obj = mb_cache[bname]
                self.assertEqual(doc["heights"], list(mb_obj.heights))
                self.assertEqual(doc["time_of_day"], mb_obj.time_of_day)
                self.assertEqual(doc["shadow_color"], mb_obj.shadow_color)
                self.assertEqual(doc["weather"], mb_obj.world_dict["weather"])
                intervals = [
                    (tc.first_tile, tc.first_tile + tc.num_tiles, idx)
                    for idx, tc in enumerate(mb_obj.terrain_classes)
                ]
                expected_tci = []
                for tile in mb_obj.tile_indices:
                    cls = next(
                        idx for first, end, idx in intervals if first <= tile < end
                    )
                    expected_tci.append(cls)
                self.assertEqual(doc["tile_class_index"], expected_tci)
                wp_props = {
                    str(o.properties["waypointName"]): o.properties
                    for o in mb_obj.objects
                    if o.name == "*Waypoints/Waypoint"
                }
                for wp in doc["waypoints"]:
                    props = wp_props[wp["name"]]
                    labels = [
                        str(props[k])
                        for k in ("waypointPathLabel1", "waypointPathLabel2", "waypointPathLabel3")
                        if k in props and str(props[k])
                    ]
                    self.assertEqual(wp["path_labels"], labels)
                    self.assertEqual(
                        wp["bi_directional"],
                        bool(props.get("waypointPathBiDirectional", False)),
                    )
                mb_objs = [o for o in mb_obj.objects if o.name != "*Waypoints/Waypoint"]
                self.assertEqual(
                    [o["template"] for o in doc["objects"]],
                    [o.name for o in mb_objs],
                )
                for obj_doc, obj_mb in zip(doc["objects"], mb_objs):
                    self.assertEqual(obj_doc["owner"], str(obj_mb.properties.get("originalOwner", "")))
                    self.assertEqual(
                        obj_doc["properties"],
                        {
                            str(k): str(v)
                            for k, v in sorted(obj_mb.properties.items(), key=lambda kv: str(kv[0]))
                            if str(k) != "originalOwner"
                        },
                    )
                for tod_idx, tod_doc in enumerate(doc["lighting"]["times_of_day"]):
                    expected_lights = {
                        "terrain_main": mb_obj.terrain_lighting[tod_idx][0],
                        "terrain_1": mb_obj.terrain_lighting[tod_idx][1],
                        "terrain_2": mb_obj.terrain_lighting[tod_idx][2],
                        "object_main": mb_obj.object_lighting[tod_idx][0],
                        "object_1": mb_obj.object_lighting[tod_idx][1],
                        "object_2": mb_obj.object_lighting[tod_idx][2],
                    }
                    for lkey, lspec in expected_lights.items():
                        for field in ("ambient", "diffuse", "light_pos"):
                            vals = [_fmt_coord(v) for v in getattr(lspec, field)]
                            self.assertEqual(tod_doc[lkey][field], vals)

            # Minimap exact sampled pixel parity (water pixel on Emerald, land pixel on Dustbowl).
            emerald_png = image_codecs.decode_png_rgba(
                (assets_a / "maps" / "emerald_crossing" / "minimap.png").read_bytes()
            )
            water_px = 128
            water_py = 128
            expected_water = _expected_minimap_pixel(emerald, water_px, water_py)
            self.assertEqual(emerald_png.get_pixel(water_px, water_py), expected_water)
            self.assertGreater(expected_water[2], expected_water[0])
            edge_px, edge_py = 0, 0
            expected_edge = _expected_minimap_pixel(emerald, edge_px, edge_py)
            self.assertEqual(emerald_png.get_pixel(edge_px, edge_py), expected_edge)
            self.assertNotEqual(expected_edge, expected_water)

            dust_png = image_codecs.decode_png_rgba(
                (assets_a / "maps" / "dustbowl_valley" / "minimap.png").read_bytes()
            )
            for px, py in ((0, 0), (128, 128), (255, 255), (17, 203)):
                self.assertEqual(
                    dust_png.get_pixel(px, py),
                    _expected_minimap_pixel(loaded["dustbowl_valley"], px, py),
                    f"pixel {(px, py)}",
                )

            # Independent Emerald river-rectangle reference on interior/boundary-adjacent rows
            # (rows 111/143 lie exactly on y=900/700 and are intentionally excluded).
            for py in (0, 108, 110, 112, 120, 134, 142, 144, 146, 255):
                for px in (2, 64, 128, 192, 253, 255):
                    self.assertEqual(
                        emerald_png.get_pixel(px, py),
                        _expected_emerald_rect_pixel(emerald, px, py),
                        f"emerald pixel {(px, py)}",
                    )
            for py, expected_in_water in (
                (108, False),
                (110, False),
                (112, True),
                (120, True),
                (134, True),
                (142, True),
                (144, False),
                (146, False),
            ):
                pixel = emerald_png.get_pixel(128, py)
                no_water = _expected_emerald_rect_pixel(emerald, 128, py, apply_water=False)
                if expected_in_water:
                    self.assertNotEqual(pixel, no_water, f"water tint missing row {py}")
                    self.assertGreaterEqual(pixel[2], no_water[2], f"blue not tinted row {py}")
                else:
                    self.assertEqual(pixel, no_water, f"unexpected water tint row {py}")

    def test_minimap_uses_all_water_polygons(self) -> None:
        mut = copy.deepcopy(self.maps["emerald_crossing"])
        # Add a second water polygon over the north-west corner (only second contains sample).
        mut["water_polygons"].append(
            {
                "is_river": False,
                "layer_name": "",
                "name": "WaterArea_Second",
                "points": [[0, 0, 24], [300, 0, 24], [300, 300, 24], [0, 300, 24]],
                "river_start": 0,
                "surface_z": "24",
                "trigger_id": 999,
            }
        )
        map_exporter.validate_map_data(mut, map_id="emerald_crossing")
        png_bytes = map_exporter.render_minimap_png(mut)
        img = image_codecs.decode_png_rgba(png_bytes)
        # Top-left pixel sits only inside the added second polygon and is shallow enough to tint.
        px, py = 20, 220
        expected = _expected_minimap_pixel(mut, px, py)
        self.assertEqual(img.get_pixel(px, py), expected)
        no_water_doc = copy.deepcopy(mut)
        no_water_doc["water_polygons"] = []
        self.assertNotEqual(img.get_pixel(px, py), _expected_minimap_pixel(no_water_doc, px, py))

    def test_map_validation_negative_mutations(self) -> None:
        base_maps = self.maps
        orig_dust = base_maps["dustbowl_valley"]

        base_canonical = {
            mid: _canonical_json_bytes(base_maps[mid]) for mid in map_exporter.EXPECTED_MAP_IDS
        }

        def _expect_invalid(target_id: str, mutate, label: str) -> None:
            m = copy.deepcopy(base_maps[target_id])
            mutate(m)
            self.assertTrue(
                _canonical_json_bytes(m) != base_canonical[target_id],
                f"mutation was a no-op: {label}",
            )
            mutated = dict(base_maps)
            mutated[target_id] = m
            with self.subTest(case=label):
                with self.assertRaises(map_exporter.MapExportError):
                    map_exporter.validate_maps_data(mutated)

        # mapping set / schema / grid / heights / tile classes
        missing = dict(base_maps)
        del missing["campaign_usa"]
        with self.assertRaises(map_exporter.MapExportError):
            map_exporter.validate_maps_data(missing)
        extra = dict(base_maps)
        extra["extra_map"] = copy.deepcopy(orig_dust)
        with self.assertRaises(map_exporter.MapExportError):
            map_exporter.validate_maps_data(extra)

        _expect_invalid("dustbowl_valley", lambda m: m.__setitem__("schema_version", True), "schema bool")
        _expect_invalid("dustbowl_valley", lambda m: m.__setitem__("schema_version", 2), "schema 2")
        _expect_invalid("dustbowl_valley", lambda m: m.__setitem__("width", m["width"] + 1), "width mismatch")
        _expect_invalid("dustbowl_valley", lambda m: m.__setitem__("display_key", "MAP:Wrong"), "display key")
        _expect_invalid("dustbowl_valley", lambda m: m["heights"].pop(), "heights length")
        _expect_invalid("dustbowl_valley", lambda m: m["heights"].__setitem__(0, 256), "heights range")
        _expect_invalid("dustbowl_valley", lambda m: m["heights"].__setitem__(0, True), "heights bool")
        _expect_invalid("dustbowl_valley", lambda m: m["heights"].__setitem__(0, "1"), "heights str")
        tuple_heights = copy.deepcopy(base_maps["dustbowl_valley"])
        tuple_heights["heights"] = tuple(tuple_heights["heights"])
        self.assertIs(type(tuple_heights["heights"]), tuple)
        with self.assertRaises(map_exporter.MapExportError):
            map_exporter.validate_maps_data(dict(base_maps, dustbowl_valley=tuple_heights))
        _expect_invalid("dustbowl_valley", lambda m: m["tile_class_index"].__setitem__(0, 3), "tile class range")
        _expect_invalid("dustbowl_valley", lambda m: m["terrain_classes"].pop(), "terrain count")
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["terrain_classes"][0].__setitem__("texture", "terrain/wrong.png"),
            "terrain texture",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["terrain_classes"][0].__setitem__("name", "Lava_01"),
            "terrain class name",
        )
        # canonical coordinate strings
        for bad_coord in ("1.0", "01", "-0", "1e3", "NaN", "+1", "1.2345678"):
            _expect_invalid(
                "dustbowl_valley",
                lambda m, bc=bad_coord: m["objects"][0].__setitem__("x", bc),
                f"bad coord {bad_coord}",
            )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m.__setitem__("weather", "RAIN"),
            "unsupported weather enum",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m.__setitem__("world_name", "Command & Conquer"),
            "forbidden trademark",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["waypoints"][0]["links"].append(m["waypoints"][0]["id"]),
            "self link",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["waypoints"][0]["links"].append(999999),
            "unknown link",
        )

        def _asymmetric(m: dict) -> None:
            m["waypoints"][1]["links"] = []

        _expect_invalid("dustbowl_valley", _asymmetric, "asymmetric link")
        _expect_invalid("dustbowl_valley", lambda m: m["waypoints"][0].__setitem__("links", [2]), "link sorted/symmetry")
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["waypoints"][1].__setitem__("links", [3, 3]),
            "duplicate link target",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["waypoints"][2].__setitem__("links", [4, 2]),
            "unsorted link order",
        )
        _expect_invalid("dustbowl_valley", lambda m: m["player_starts"].pop(), "player starts count")
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["player_starts"][0].__setitem__("name", "Player_9_Start"),
            "start name",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["initial_camera"].__setitem__("name", "Other"),
            "camera name",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["objects"][0].__setitem__("template", "NoSuchTemplate"),
            "unknown object template",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["objects"][0]["properties"].__setitem__("k", 1),
            "non-string property",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["perimeter_triggers"].pop(),
            "missing perimeter",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["lighting"]["times_of_day"][0].pop("terrain_main"),
            "lighting key missing",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["lighting"]["times_of_day"][0]["terrain_main"]["ambient"].__setitem__(0, "NaN"),
            "lighting bad coord",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["tech_positions"].pop(),
            "tech positions mismatch",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m.__setitem__("is_campaign", True),
            "campaign flag mismatch",
        )
        _expect_invalid(
            "emerald_crossing",
            lambda m: m["water_polygons"][0].__setitem__("surface_z", "25"),
            "water surface_z",
        )
        _expect_invalid(
            "emerald_crossing",
            lambda m: m["water_polygons"][0].__setitem__("points", [[0, 700, 24], [10, 700, 24]]),
            "water points short",
        )
        _expect_invalid(
            "emerald_crossing",
            lambda m: m["water_polygons"][0].__setitem__("is_river", 1),
            "water is_river non-bool",
        )
        _expect_invalid(
            "emerald_crossing",
            lambda m: m["water_polygons"][0]["points"].__setitem__(0, [1000001, 700, 24]),
            "water point out of bounds",
        )
        _expect_invalid(
            "emerald_crossing",
            lambda m: m["water_polygons"][0].__setitem__("trigger_id", 10**100),
            "water trigger_id overflow",
        )
        _expect_invalid(
            "emerald_crossing",
            lambda m: m["water_polygons"][0].__setitem__("river_start", 10**100),
            "water river_start overflow",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["objects"][0]["properties"].__setitem__(
                "originalOwner", "teamPlyrCivilian"
            ),
            "duplicate originalOwner in properties",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["waypoints"][0].__setitem__("path_labels", ["A", "B", "C", "D"]),
            "path_labels over 3",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["waypoints"].__setitem__(
                slice(None), [w for w in m["waypoints"] if w["name"] != "InitialCameraPosition"]
            ),
            "missing initial camera waypoint",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m.pop("initial_camera"),
            "missing initial camera key",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["player_starts"][1].__setitem__("player", 1),
            "duplicate player start player",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["player_starts"].append(copy.deepcopy(m["player_starts"][0])),
            "extra player start entry",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["perimeter_triggers"][0].__setitem__("kind", "middle"),
            "unknown perimeter kind",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["perimeter_triggers"][1].__setitem__(
                "name", m["perimeter_triggers"][0]["name"]
            ),
            "duplicate perimeter name",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["perimeter_triggers"][1].__setitem__(
                "trigger_id", m["perimeter_triggers"][0]["trigger_id"]
            ),
            "duplicate perimeter trigger_id",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["perimeter_triggers"][0]["points"].__setitem__(0, [0, 1000001, 0]),
            "perimeter point out of bounds",
        )
        _expect_invalid(
            "dustbowl_valley",
            lambda m: m["waypoints"][0].__setitem__("id", 10**100),
            "waypoint id overflow",
        )

        # Manifest validation negatives
        entries = []
        for mid in map_exporter.EXPECTED_MAP_IDS:
            m = base_maps[mid]
            entries.append(
                {
                    "data_path": f"maps/{mid}.data",
                    "data_sha256": "0" * 64,
                    "display_key": m["display_key"],
                    "height": m["height"],
                    "id": mid,
                    "is_campaign": m["is_campaign"],
                    "is_multiplayer": m["is_multiplayer"],
                    "is_shell_map": m["is_shell_map"],
                    "minimap_path": f"maps/{mid}/minimap.png",
                    "minimap_sha256": "1" * 64,
                    "name": m["name"],
                    "num_players": m["num_players"],
                    "playable_height": m["playable_height"],
                    "playable_width": m["playable_width"],
                    "preview_path": f"maps/{mid}/preview.png",
                    "preview_sha256": "2" * 64,
                    "width": m["width"],
                }
            )
        base_manifest = {"maps": entries, "schema_version": 1}
        map_exporter.validate_maps_manifest(base_manifest, base_maps)
        malformed_maps = dict(base_maps)
        malformed_payload = copy.deepcopy(base_maps["dustbowl_valley"])
        del malformed_payload["heights"]
        malformed_payload["schema_version"] = 999
        malformed_maps["dustbowl_valley"] = malformed_payload
        with self.assertRaises(map_exporter.MapExportError):
            map_exporter.validate_maps_manifest(base_manifest, malformed_maps)

        bad_manifests = []
        mm = copy.deepcopy(base_manifest)
        mm["schema_version"] = True
        bad_manifests.append(("manifest schema bool", mm))
        mm = copy.deepcopy(base_manifest)
        mm["maps"].pop()
        bad_manifests.append(("manifest missing entry", mm))
        mm = copy.deepcopy(base_manifest)
        mm["maps"][0]["data_sha256"] = "ABC"
        bad_manifests.append(("manifest bad hash", mm))
        mm = copy.deepcopy(base_manifest)
        mm["maps"][0]["data_path"] = "maps/wrong.data"
        bad_manifests.append(("manifest bad path", mm))
        mm = copy.deepcopy(base_manifest)
        mm["maps"][0]["num_players"] = 6
        bad_manifests.append(("manifest num_players mismatch", mm))
        mm = copy.deepcopy(base_manifest)
        mm["maps"][0], mm["maps"][1] = mm["maps"][1], mm["maps"][0]
        bad_manifests.append(("manifest unsorted", mm))
        mm = copy.deepcopy(base_manifest)
        mm["maps"][0]["extra"] = 1
        bad_manifests.append(("manifest extra key", mm))
        mm = copy.deepcopy(base_manifest)
        mm["maps"][0]["id"] = "dustbowl_valley"
        bad_manifests.append(("manifest mismatched id", mm))
        mm = copy.deepcopy(base_manifest)
        mm["maps"][0]["display_key"] = "MAP:Wrong"
        bad_manifests.append(("manifest mismatched display_key", mm))
        mm = copy.deepcopy(base_manifest)
        extra_entry = copy.deepcopy(mm["maps"][0])
        extra_entry["id"] = "zzz_extra"
        extra_entry["data_path"] = "maps/zzz_extra.data"
        extra_entry["preview_path"] = "maps/zzz_extra/preview.png"
        extra_entry["minimap_path"] = "maps/zzz_extra/minimap.png"
        mm["maps"].append(extra_entry)
        bad_manifests.append(("manifest extra entry", mm))
        base_manifest_canonical = _canonical_json_bytes(base_manifest)
        for label, bad_manifest in bad_manifests:
            self.assertTrue(
                _canonical_json_bytes(bad_manifest) != base_manifest_canonical, label
            )
            with self.subTest(case=label):
                with self.assertRaises(map_exporter.MapExportError):
                    map_exporter.validate_maps_manifest(bad_manifest, base_maps)

    def test_map_export_path_negatives_and_atomic_rollback(self) -> None:
        with tempfile.TemporaryDirectory(prefix="lc_map_neg_") as td:
            root = Path(td)
            for bad in (_EmptyPath(), Path("bad\x00path")):
                with self.assertRaises(map_exporter.MapExportError):
                    map_exporter.export_maps(bad, root / "a")
                with self.assertRaises(map_exporter.MapExportError):
                    map_exporter.export_maps(root / "d", bad)
            with self.assertRaises(map_exporter.MapExportError):
                map_exporter.export_maps(root / "same", root / "same")
            with self.assertRaises(map_exporter.MapExportError):
                map_exporter.export_maps(root / "outer", root / "outer" / "inner")
            with self.assertRaises(map_exporter.MapExportError):
                map_exporter.export_maps(
                    Path(str(root) + "/sub/../data_dotdot"), root / "assets_dotdot"
                )
            file_root = root / "existing_file"
            file_root.write_bytes(b"x")
            with self.assertRaises(map_exporter.MapExportError):
                map_exporter.export_maps(file_root, root / "assets_x")
            with mock.patch.object(Path, "is_symlink", return_value=True):
                with self.assertRaises(map_exporter.MapExportError):
                    map_exporter.export_maps(root / "sym_data", root / "sym_assets")

            # Atomic rollback when os.replace fails mid-commit: no partial files,
            # no leftover temp files, created roots cleaned.
            data_out = root / "atomic_data"
            assets_out = root / "atomic_assets"
            with mock.patch.object(
                map_exporter.os, "replace", side_effect=OSError("simulated replace failure")
            ):
                with self.assertRaises(map_exporter.MapExportError):
                    map_exporter.export_maps(data_out, assets_out)
            self.assertFalse(data_out.exists())
            self.assertFalse(assets_out.exists())

            # Pre-existing output root with a sentinel: failure on the 2nd replace
            # restores/removes the first new file and preserves unrelated sentinel.
            data_out2 = root / "atomic_data2"
            assets_out2 = root / "atomic_assets2"
            data_out2.mkdir()
            (data_out2 / "sentinel.txt").write_bytes(b"keep")
            real_replace = os.replace
            calls = {"n": 0}

            def _fail_second(src, dst):
                calls["n"] += 1
                if calls["n"] == 2:
                    raise OSError("simulated second replace failure")
                return real_replace(src, dst)

            with mock.patch.object(map_exporter.os, "replace", side_effect=_fail_second):
                with self.assertRaises(map_exporter.MapExportError):
                    map_exporter.export_maps(data_out2, assets_out2)
            remaining = sorted(
                p.relative_to(data_out2).as_posix() for p in data_out2.rglob("*") if p.is_file()
            )
            self.assertEqual(remaining, ["sentinel.txt"])
            self.assertEqual((data_out2 / "sentinel.txt").read_bytes(), b"keep")
            self.assertFalse(assets_out2.exists())
            self.assertFalse(any(p.name.endswith(".tmp") for p in root.rglob("*")))

            # Minimap renderer rejects malformed map payloads.
            for bad_map in ({}, "not a map", [], {"schema_version": 1}):
                with self.assertRaises(map_exporter.MapExportError):
                    map_exporter.render_minimap_png(bad_map)  # type: ignore[arg-type]

            # Pre-existing nested output directory that is a symlink/junction is rejected.
            sym_parent = root / "sym_parent"
            sym_parent.mkdir()
            (sym_parent / "keep.txt").write_bytes(b"keep")
            assets_sym = root / "sym_assets_out"
            with mock.patch.object(
                map_exporter,
                "_is_reparse_or_junction",
                side_effect=lambda p: Path(p).name == "maps",
            ):
                with self.assertRaises(map_exporter.MapExportError):
                    map_exporter.export_maps(sym_parent, assets_sym)
            self.assertFalse((sym_parent / "maps").exists())
            self.assertFalse((sym_parent / "maps_manifest.data").exists())
            self.assertFalse(assets_sym.exists())

            # Serialized map payload size cap enforced before any write.
            cap_data = root / "cap_data"
            cap_assets = root / "cap_assets"
            with mock.patch.object(map_exporter, "MAX_MAP_FILE_BYTES", 10):
                with self.assertRaises(map_exporter.MapExportError):
                    map_exporter.export_maps(cap_data, cap_assets)
            self.assertFalse(cap_data.exists())
            self.assertFalse(cap_assets.exists())

            # build_all_maps must not render preview PNGs.
            with mock.patch.object(
                map_exporter,
                "encode_png_rgba",
                side_effect=AssertionError("build_all_maps must not encode PNGs"),
            ):
                built = map_exporter.build_all_maps()
            self.assertEqual(sorted(built), list(map_exporter.EXPECTED_MAP_IDS))


class OrchestratorExportTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        from tools.asset_gen.export_godot import data_tables

        cls._tmp = tempfile.TemporaryDirectory(prefix="lc_orch_fixture_")
        root = Path(cls._tmp.name)
        cls.assets_in = root / "assets_in"
        gen_models.generate_all(cls.assets_in)

        # Build data tables once to discover every mapped-image name the validators require.
        tables = data_tables.build_all_data_tables(w3d_dir=cls.assets_in / "Art" / "W3D")
        mapped_names: set[str] = set()
        for b in tables["commands.data"]["command_buttons"].values():
            mapped_names.add(b["image"])
        for u in tables["upgrades.data"]["upgrades"].values():
            mapped_names.add(u["button_image"])
        for p in tables["powers.data"]["powers"].values():
            mapped_names.add(p["cameo"])
        for s in tables["sciences.data"]["sciences"].values():
            mapped_names.add(s["cameo"])
        for f in tables["factions.data"]["factions"].values():
            for field in ("emblem_image", "load_image", "portrait_image", "score_image"):
                mapped_names.add(f[field])
        cls.mapped_names = sorted(mapped_names)

        fx_tex_names = sorted(
            {str(ps["texture"]) for ps in tables["fx.data"]["particle_systems"].values()}
        )
        cls.fx_tex_names = fx_tex_names

        textures_dir = cls.assets_in / "Art" / "Textures"
        textures_dir.mkdir(parents=True, exist_ok=True)
        terrain_dir = cls.assets_in / "Art" / "Terrain"
        terrain_dir.mkdir(parents=True, exist_ok=True)
        for idx, fname in enumerate(gen_models.get_model_manifest()["textures"]):
            _write_tga(textures_dir / fname, 8, 8, seed=100 + idx, bits=32)
        for idx, png_name in enumerate(fx_tex_names):
            tex_name = png_name[:-4] + ".tga"
            _write_tga(textures_dir / tex_name, 8, 8, seed=200 + idx, bits=32)
        _write_tga(textures_dir / "ui_atlas.tga", 32, 32, seed=300, bits=24)
        for idx, (_tname, ttex, _tclass) in enumerate(roster.TERRAIN_TYPES):
            _write_tga(terrain_dir / ttex, 16, 16, seed=400 + idx, bits=24)

        mi_dir = cls.assets_in / "Data" / "INI" / "MappedImages" / "Fixture"
        mi_dir.mkdir(parents=True, exist_ok=True)
        ini_lines = []
        for mname in mapped_names:
            ini_lines.extend(
                [
                    f"MappedImage {mname}",
                    "  Texture = ui_atlas.tga",
                    "  TextureWidth = 32",
                    "  TextureHeight = 32",
                    "  Coords = Left:0 Top:0 Right:32 Bottom:32",
                    "  Status = NONE",
                    "End",
                    "",
                ]
            )
        (mi_dir / "fixture.ini").write_text("\n".join(ini_lines), encoding="utf-8", newline="\n")

        cursors_dir = cls.assets_in / "Data" / "cursors"
        cursors_dir.mkdir(parents=True, exist_ok=True)
        for idx, cname in enumerate(roster.CURSOR_NAMES):
            n_frames = 4 if cname in ANIMATED_CURSORS else 1
            frames = [_make_image(8, 8, seed=500 + idx * 7 + fi) for fi in range(n_frames)]
            ani_writer.write_ani(
                cursors_dir / f"{cname}.ANI",
                frames,
                hotspot_x=1,
                hotspot_y=1,
                jiffies=8,
            )

        snd_dir = cls.assets_in / "Data" / "Audio" / "Sounds"
        speech_dir = cls.assets_in / "Data" / "Audio" / "Speech" / "English"
        tracks_dir = cls.assets_in / "Data" / "Audio" / "Tracks"
        for d in (snd_dir, speech_dir, tracks_dir):
            d.mkdir(parents=True, exist_ok=True)
        for idx, name in enumerate(gen_sfx.SFX_GENERATORS.keys()):
            (snd_dir / f"{name}.wav").write_bytes(_make_pcm_wav(samples=16 + (idx % 7)))
        for idx, (fac, arch, act) in enumerate(gen_voices.UNIT_LINES):
            (snd_dir / f"vo_{fac}_{arch}_{act}.wav").write_bytes(
                _make_pcm_wav(samples=24 + (idx % 5))
            )
        for idx, (eva_id, _text) in enumerate(gen_voices.EVA_LINES):
            (speech_dir / f"{eva_id}.wav").write_bytes(_make_pcm_wav(samples=32 + (idx % 9)))
        for idx, (fname, _kind, _fn) in enumerate(gen_music.TRACKS):
            (tracks_dir / fname).write_bytes(_make_mp3_bytes(with_id3=(idx % 2 == 0)))

        cls.fonts_dir = root / "fonts_src"
        cls.fonts_dir.mkdir(parents=True, exist_ok=True)
        (cls.fonts_dir / "DejaVuSans.ttf").write_bytes(_make_fake_sfnt(b"\x00\x01\x00\x00"))
        (cls.fonts_dir / "DejaVuSans-Bold.ttf").write_bytes(_make_fake_sfnt(b"OTTO"))
        (cls.fonts_dir / "DejaVuSansMono.ttf").write_bytes(_make_fake_sfnt(b"true"))

        cls.out_root_a = root / "out_a"
        cls.out_root_b = root / "out_b"
        cls.res_a = EG.export_all(
            cls.assets_in,
            cls.out_root_a / "assets",
            cls.out_root_a / "data",
            cls.out_root_a / "licenses",
            font_search_dirs=[cls.fonts_dir],
            require_all_fonts=True,
        )
        cls.res_b = EG.export_all(
            cls.assets_in,
            cls.out_root_b / "assets",
            cls.out_root_b / "data",
            cls.out_root_b / "licenses",
            font_search_dirs=[cls.fonts_dir],
            require_all_fonts=True,
        )

    @classmethod
    def tearDownClass(cls) -> None:
        cls._tmp.cleanup()

    def test_export_all_dual_run_determinism_and_validation(self) -> None:
        a_assets, a_data, a_lic = (
            self.out_root_a / "assets",
            self.out_root_a / "data",
            self.out_root_a / "licenses",
        )
        b_assets, b_data, b_lic = (
            self.out_root_b / "assets",
            self.out_root_b / "data",
            self.out_root_b / "licenses",
        )
        self.assertEqual(self.res_a, self.res_b)
        self.assertEqual(_tree_sha_map(a_assets), _tree_sha_map(b_assets))
        self.assertEqual(_tree_sha_map(a_data), _tree_sha_map(b_data))
        self.assertEqual(_tree_sha_map(a_lic), _tree_sha_map(b_lic))
        self.assertEqual(
            EG.compute_export_tree_hashes(a_assets, a_data, a_lic),
            EG.compute_export_tree_hashes(b_assets, b_data, b_lic),
        )
        self.assertEqual(self.res_a["tree_sha256"], EG.compute_export_tree_hashes(a_assets, a_data, a_lic))

        self.assertEqual(len(EG.DATA_JSON_FILENAMES), 19)
        self.assertEqual(
            set(EG.DATA_JSON_FILENAMES),
            set(EG.DATA_TABLE_FILENAMES)
            | {"audio_events.data", "cursors.data", "mapped_images.data", "maps_manifest.data"},
        )
        validation = self.res_a["validation"]
        self.assertEqual(
            validation,
            {
                "animated_models": 11,
                "audio_files": 144,
                "cursor_frames": 96,
                "cursors": 48,
                "data_files": 28,
                "maps": 9,
                "mapped_images": 95,
                "models": 94,
                "terrain_textures": 6,
                "textures": 17,
            },
        )
        self.assertEqual(EG.validate_export_tree(a_assets, a_data, a_lic), validation)

        # Output tree shape
        self.assertEqual(len(list((a_assets / "models").glob("*.glb"))), 94)
        self.assertEqual(len(list((a_assets / "audio").rglob("*.*"))), 144)
        self.assertEqual(len(list((a_assets / "fonts").glob("*.ttf"))), 3)
        self.assertEqual(len(list((a_assets / "terrain").glob("*.png"))), 6)
        self.assertEqual(len(list((a_assets / "textures").glob("*.png"))), 17)
        self.assertEqual(len(list((a_assets / "maps").glob("*/preview.png"))), 9)
        self.assertEqual(len(list((a_assets / "maps").glob("*/minimap.png"))), 9)
        self.assertEqual(len(list((a_assets / "cursors").rglob("frame_*.png"))), 96)
        self.assertTrue((a_lic / "LICENSE-DejaVu.txt").is_file())

        root_data_names = sorted(p.name for p in a_data.iterdir() if p.is_file())
        self.assertEqual(len(root_data_names), 19)
        self.assertEqual(len(list((a_data / "maps").glob("*.data"))), 9)
        self.assertEqual(len(list(a_data.rglob("*.data"))), 28)

        # Canonical JSON, LF only, zero forbidden trademarks / omitted legacy key
        for path in a_data.rglob("*.data"):
            raw = path.read_bytes()
            self.assertNotIn(b"\r", raw, path)
            self.assertFalse(raw.startswith(b"\xef\xbb\xbf"), path)
            doc = json.loads(raw.decode("utf-8"))
            self.assertEqual(raw, _canonical_json_bytes(doc), path)
            self.assertIsNone(FORBIDDEN_TRADEMARK_RE.search(raw.decode("utf-8")), path)
        strings_doc = json.loads((a_data / "strings_en.data").read_bytes().decode("utf-8"))
        self.assertNotIn("GUI:Command&ConquerGenerals", strings_doc["strings"])
        self.assertIn("MAP:Dustbowl_Valley", strings_doc["strings"])
        license_bytes = (a_lic / "LICENSE-DejaVu.txt").read_bytes()
        self.assertNotIn(b"\r", license_bytes)
        self.assertIsNone(FORBIDDEN_TRADEMARK_RE.search(license_bytes.decode("utf-8")))

        # Semantic bindings: 92 objects, 14 upgrades bound w/ effects, 9 grantable sciences w/ handlers.
        objects = json.loads((a_data / "objects.data").read_bytes().decode("utf-8"))["objects"]
        self.assertEqual(len(objects), 92)
        upgrades = json.loads((a_data / "upgrades.data").read_bytes().decode("utf-8"))["upgrades"]
        self.assertEqual(len(upgrades), 14)
        commands = json.loads((a_data / "commands.data").read_bytes().decode("utf-8"))
        bound_buttons = {b for slots in commands["command_sets"].values() for b in slots}
        for uname, upg in upgrades.items():
            self.assertTrue(upg["effect"].get("kind"), uname)
            self.assertIn(upg["purchase_sites"]["button"], bound_buttons, uname)
        sciences = json.loads((a_data / "sciences.data").read_bytes().decode("utf-8"))["sciences"]
        grantable = {k: v for k, v in sciences.items() if v["is_grantable"]}
        self.assertEqual(len(grantable), 9)
        powers = json.loads((a_data / "powers.data").read_bytes().decode("utf-8"))["powers"]
        for sname, sci in grantable.items():
            if sci["mapped_power"] is not None:
                self.assertIn(sci["mapped_power"], powers, sname)
            else:
                self.assertIsInstance(sci["passive_effect"], dict, sname)
                self.assertEqual(sname, "SCIENCE_INS_BOUNTY")

        # Infantry GLB carries the 4 named clips.
        inf_stem = next(u.model for u in roster.UNITS if u.model.startswith("ui_"))
        gltf, _bin = glb_writer.parse_glb_bytes(
            (a_assets / "models" / f"{inf_stem}.glb").read_bytes()
        )
        self.assertEqual(
            sorted(a["name"] for a in gltf["animations"]), ["Die", "Fire", "Idle", "Walk"]
        )
        # Mapped images + manifest
        self.assertEqual(len(self.mapped_names), 95)
        mi = json.loads((a_data / "mapped_images.data").read_bytes().decode("utf-8"))
        self.assertEqual(len(mi), 95)
        self.assertEqual({e["name"] for e in mi}, set(self.mapped_names))
        self.assertIn("Cam_COA_MBT", {e["name"] for e in mi})
        self.assertIn("Portrait_Coalition", {e["name"] for e in mi})
        self.assertTrue(all(e["width"] == 32 and e["height"] == 32 for e in mi))
        manifest = json.loads((a_data / "maps_manifest.data").read_bytes().decode("utf-8"))
        self.assertEqual(len(manifest["maps"]), 9)
        self.assertEqual(
            manifest["maps"][0]["data_path"], f"maps/{manifest['maps'][0]['id']}.data"
        )

    def test_validate_export_tree_tamper_detection(self) -> None:
        with tempfile.TemporaryDirectory(prefix="lc_orch_tamper_") as td:
            root = Path(td)
            assets = root / "assets"
            data = root / "data"
            lic = root / "licenses"
            shutil.copytree(self.out_root_a / "assets", assets)
            shutil.copytree(self.out_root_a / "data", data)
            shutil.copytree(self.out_root_a / "licenses", lic)
            EG.validate_export_tree(assets, data, lic)

            @contextlib.contextmanager
            def _tamper_file(path: Path, new_bytes: bytes | None):
                old = path.read_bytes() if path.exists() else None
                try:
                    if new_bytes is None:
                        if path.exists():
                            path.unlink()
                    else:
                        path.parent.mkdir(parents=True, exist_ok=True)
                        path.write_bytes(new_bytes)
                    yield
                finally:
                    if old is None:
                        if path.exists():
                            path.unlink()
                    else:
                        path.parent.mkdir(parents=True, exist_ok=True)
                        path.write_bytes(old)

            @contextlib.contextmanager
            def _tamper_json(path: Path, mutator):
                old = path.read_bytes()
                doc = json.loads(old.decode("utf-8"))
                mutator(doc)
                try:
                    path.write_bytes(_canonical_json_bytes(doc))
                    yield
                finally:
                    path.write_bytes(old)

            cases = []
            # (label, contextmanager)

            model_stem = sorted(p.stem for p in (assets / "models").glob("*.glb"))[0]
            cases.append(
                (
                    "missing model glb",
                    _tamper_file(assets / "models" / f"{model_stem}.glb", None),
                )
            )
            inf_stem = next(u.model for u in roster.UNITS if u.model.startswith("ui_"))
            cases.append(
                (
                    "infantry glb losing clips",
                    _tamper_file(
                        assets / "models" / f"{inf_stem}.glb",
                        (assets / "models" / "cb_coa_air.glb").read_bytes(),
                    ),
                )
            )
            cases.append(
                (
                    "missing mapped texture png",
                    _tamper_file(assets / "textures" / "ui_atlas.png", None),
                )
            )
            cases.append(
                (
                    "corrupt mapped texture png",
                    _tamper_file(assets / "textures" / "ui_atlas.png", b"not a png"),
                )
            )

            def _bad_rect(doc):
                doc[0]["left"] = doc[0]["right"]

            cases.append(
                (
                    "invalid mapped image rect",
                    _tamper_json(data / "mapped_images.data", _bad_rect),
                )
            )

            def _bad_manifest_hash(doc):
                doc["maps"][0]["preview_sha256"] = "0" * 64

            cases.append(
                (
                    "manifest preview hash mismatch",
                    _tamper_json(data / "maps_manifest.data", _bad_manifest_hash),
                )
            )
            cases.append(
                (
                    "missing map preview png",
                    _tamper_file(assets / "maps" / "dustbowl_valley" / "preview.png", None),
                )
            )
            cases.append(
                (
                    "missing cursor frame png",
                    _tamper_file(assets / "cursors" / "normal" / "frame_0.png", None),
                )
            )
            cases.append(
                (
                    "missing audio file",
                    _tamper_file(assets / "audio" / "sfx" / "sfx_rifle.wav", None),
                )
            )
            cases.append(
                (
                    "corrupt audio wav",
                    _tamper_file(assets / "audio" / "sfx" / "sfx_rifle.wav", b"not wav"),
                )
            )
            first_mp3 = sorted((assets / "audio" / "music").glob("*.mp3"))[0]
            cases.append(
                ("corrupt audio mp3", _tamper_file(first_mp3, b"not mp3"))
            )

            def _drop_map_display_key(doc):
                del doc["strings"]["MAP:Dustbowl_Valley"]

            cases.append(
                (
                    "missing map display string key",
                    _tamper_json(data / "strings_en.data", _drop_map_display_key),
                )
            )

            def _break_upgrade_binding(doc):
                btn = "CB_Upg_Upgrade_CoalitionRadar"
                for cs_name, slots in doc["command_sets"].items():
                    doc["command_sets"][cs_name] = [s for s in slots if s != btn]

            cases.append(
                (
                    "upgrade button removed from all command sets",
                    _tamper_json(data / "commands.data", _break_upgrade_binding),
                )
            )

            def _break_science_handler(doc):
                doc["sciences"]["SCIENCE_COA_RECON"]["mapped_power"] = None

            cases.append(
                (
                    "grantable science missing handler",
                    _tamper_json(data / "sciences.data", _break_science_handler),
                )
            )

            def _insert_trademark(doc):
                doc["strings"]["GUI:FixtureForbidden"] = "Command & Conquer"

            cases.append(
                (
                    "forbidden trademark in strings",
                    _tamper_json(data / "strings_en.data", _insert_trademark),
                )
            )
            def _ghost_model(doc):
                doc["objects"]["CoalitionMBT"]["model"] = "ghost_model"
                doc["objects"]["CoalitionMBT"]["model_glb"] = "models/ghost_model.glb"

            cases.append(
                (
                    "object model_glb points to nonexistent GLB",
                    _tamper_json(data / "objects.data", _ghost_model),
                )
            )
            cases.append(
                (
                    "missing model material texture png",
                    _tamper_file(assets / "textures" / "tex_coa_hull.png", None),
                )
            )
            cases.append(
                (
                    "corrupt model material texture png",
                    _tamper_file(assets / "textures" / "tex_coa_hull.png", b"not png"),
                )
            )

            def _add_trademark_mapped_image(doc):
                extra = copy.deepcopy(doc[0])
                extra["name"] = "Command and Conquer"
                doc.append(extra)

            cases.append(
                (
                    "separator variant trademark in mapped image name",
                    _tamper_json(data / "mapped_images.data", _add_trademark_mapped_image),
                )
            )

            def _drop_object_display_key(doc):
                del doc["strings"]["OBJECT:CoalitionMBT"]

            cases.append(
                (
                    "missing object display string key",
                    _tamper_json(data / "strings_en.data", _drop_object_display_key),
                )
            )
            def _numeric_string_value(doc):
                doc["strings"]["GUI:FixtureNumeric"] = 123

            cases.append(
                (
                    "numeric value in strings_en.data.strings",
                    _tamper_json(data / "strings_en.data", _numeric_string_value),
                )
            )

            def _mission_to_skirmish_map(doc):
                doc["campaigns"][0]["missions"][0]["map_id"] = "Dustbowl_Valley"

            cases.append(
                (
                    "campaign mission references skirmish map",
                    _tamper_json(data / "factions.data", _mission_to_skirmish_map),
                )
            )
            cases.append(
                (
                    "extra top-level asset file",
                    _tamper_file(assets / "evil.bin", b"junk"),
                )
            )
            cases.append(
                (
                    "extra license directory file",
                    _tamper_file(lic / "extra.bin", b"junk"),
                )
            )
            cases.append(
                (
                    "non-png file under textures",
                    _tamper_file(assets / "textures" / "evil.bin", b"junk"),
                )
            )
            def _nbsp_string_value(doc):
                doc["strings"]["GUI:FixtureNbsp"] = "Command\u00a0and\u00a0Conquer"

            cases.append(
                (
                    "object-level NBSP trademark in string value",
                    _tamper_json(data / "strings_en.data", _nbsp_string_value),
                )
            )

            def _audio_nbsp_trademark(doc):
                doc["misc_audio"]["Command\u00a0and\u00a0Conquer"] = "sfx_rifle"

            cases.append(
                (
                    "object-level NBSP trademark in audio events",
                    _tamper_json(data / "audio_events.data", _audio_nbsp_trademark),
                )
            )

            def _cursor_nbsp_trademark(doc):
                doc["note"] = "Command\u00a0and\u00a0Conquer"

            cases.append(
                (
                    "object-level NBSP trademark in cursors data",
                    _tamper_json(data / "cursors.data", _cursor_nbsp_trademark),
                )
            )

            def _map_separator_trademark(doc):
                doc["world_name"] = "Command and Conquer"

            cases.append(
                (
                    "separator-variant trademark in map data",
                    _tamper_json(data / "maps" / "dustbowl_valley.data", _map_separator_trademark),
                )
            )
            cases.append(
                (
                    "C&CGenerals trademark in license text",
                    _tamper_file(lic / "LICENSE-DejaVu.txt", b"C&CGenerals\n"),
                )
            )

            def _mapped_nbsp_trademark(doc):
                extra = copy.deepcopy(doc[0])
                extra["name"] = "Command\u00a0and\u00a0Conquer"
                doc.append(extra)

            cases.append(
                (
                    "object-level NBSP trademark in mapped image name",
                    _tamper_json(data / "mapped_images.data", _mapped_nbsp_trademark),
                )
            )
            cases.append(
                (
                    "non-canonical JSON trailing bytes",
                    _tamper_file(data / "objects.data", (data / "objects.data").read_bytes() + b" "),
                )
            )
            cases.append(
                (
                    "deeply nested JSON recursion bomb",
                    _tamper_file(data / "mapped_images.data", b"[" * 50_000),
                )
            )
            cases.append(
                (
                    "non-UTF8 data file",
                    _tamper_file(data / "mapped_images.data", b"\xff\xfe\x00"),
                )
            )
            cases.append(
                (
                    "missing required font",
                    _tamper_file(assets / "fonts" / "dejavu_sans.ttf", None),
                )
            )
            cases.append(
                (
                    "missing license file",
                    _tamper_file(lic / "LICENSE-DejaVu.txt", None),
                )
            )
            cases.append(
                (
                    "CRLF license file",
                    _tamper_file(lic / "LICENSE-DejaVu.txt", b"Line 1\r\nLine 2\r\n"),
                )
            )

            for label, cm in cases:
                with self.subTest(case=label):
                    with cm:
                        with self.assertRaises(EG.ExportGodotError):
                            EG.validate_export_tree(assets, data, lic)
            EG.validate_export_tree(assets, data, lic)

            # Canonical lowercase campaign map id is accepted as well as display casing.
            def _lower_campaign_map_id(doc):
                doc["campaigns"][0]["missions"][0]["map_id"] = "campaign_usa"

            with _tamper_json(data / "factions.data", _lower_campaign_map_id):
                docs = json.loads((data / "factions.data").read_text(encoding="utf-8"))
                self.assertEqual(docs["campaigns"][0]["missions"][0]["map_id"], "campaign_usa")
                EG.validate_export_tree(assets, data, lic)

            # Bounded read limit rejects oversized data file when lowered.
            with mock.patch.object(EG, "MAX_DATA_FILE_BYTES", 16):
                with self.assertRaises(EG.ExportGodotError):
                    EG.validate_export_tree(assets, data, lic)
            with mock.patch.object(EG, "MAX_LICENSE_FILE_BYTES", 4):
                with self.assertRaises(EG.ExportGodotError):
                    EG.validate_export_tree(assets, data, lic)

    def test_export_all_path_negatives_and_staging_failure_cleanup(self) -> None:
        with tempfile.TemporaryDirectory(prefix="lc_orch_neg_") as td:
            root = Path(td)
            empty_fonts = root / "empty_fonts"
            empty_fonts.mkdir()
            bad_path_args = [
                (_EmptyPath(), root / "a", root / "d", root / "l"),
                (self.assets_in, _EmptyPath(), root / "d", root / "l"),
                (self.assets_in, root / "a", Path("bad\x00path"), root / "l"),
                (self.assets_in, self.assets_in, root / "d", root / "l"),
                (self.assets_in, root / "a", root / "a", root / "l"),
                (self.assets_in, root / "outer", root / "outer" / "inner", root / "l"),
                (self.assets_in, root / "a2", root / "d2", root / "a2"),
                (
                    self.assets_in,
                    Path(str(root) + "/sub/../a_dotdot"),
                    root / "d_dotdot",
                    root / "l_dotdot",
                ),
            ]
            for args in bad_path_args:
                with self.assertRaises(EG.ExportGodotError):
                    EG.export_all(*args, font_search_dirs=[self.fonts_dir], require_all_fonts=True)
            with self.assertRaises(EG.ExportGodotError):
                EG.export_all(
                    self.assets_in,
                    root / "a3",
                    root / "d3",
                    root / "l3",
                    font_search_dirs=[self.fonts_dir],
                    require_all_fonts="yes",  # type: ignore[arg-type]
                )
            blocked = root / "blocked_file"
            blocked.write_bytes(b"x")
            with self.assertRaises(EG.ExportGodotError):
                EG.export_all(
                    self.assets_in,
                    blocked / "assets",
                    root / "d4",
                    root / "l4",
                    font_search_dirs=[self.fonts_dir],
                    require_all_fonts=True,
                )
            with mock.patch.object(
                EG, "_is_reparse_or_junction", side_effect=lambda p: Path(p).name == "sym_out"
            ):
                with self.assertRaises(EG.ExportGodotError):
                    EG.export_all(
                        self.assets_in,
                        root / "sym_out",
                        root / "d5",
                        root / "l5",
                        font_search_dirs=[self.fonts_dir],
                        require_all_fonts=True,
                    )
            missing_in = root / "no_such_input"
            with self.assertRaises(EG.ExportGodotError):
                EG.export_all(
                    missing_in,
                    root / "a6",
                    root / "d6",
                    root / "l6",
                    font_search_dirs=[self.fonts_dir],
                    require_all_fonts=True,
                )
            for bad_font_dirs in ([_EmptyPath()], "not-a-collection", [root / "missing_font_dir"], {self.fonts_dir}):
                with self.assertRaises(EG.ExportGodotError):
                    EG.export_all(
                        self.assets_in,
                        root / "af",
                        root / "df",
                        root / "lf",
                        font_search_dirs=bad_font_dirs,  # type: ignore[arg-type]
                        require_all_fonts=True,
                    )
            with mock.patch.object(
                EG, "_is_reparse_or_junction", side_effect=lambda p: Path(p).name == "sym_fonts"
            ):
                with self.assertRaises(EG.ExportGodotError):
                    EG.export_all(
                        self.assets_in,
                        root / "asf",
                        root / "dsf",
                        root / "lsf",
                        font_search_dirs=[root / "sym_fonts"],
                        require_all_fonts=True,
                    )
            # Symlinked consumed input files (fonts/W3D) are rejected in preflight.
            with mock.patch.object(
                EG,
                "_is_reparse_or_junction",
                side_effect=lambda p: Path(p).name == "DejaVuSans.ttf",
            ):
                with self.assertRaises(EG.ExportGodotError):
                    EG.export_all(
                        self.assets_in,
                        root / "asf2",
                        root / "dsf2",
                        root / "lsf2",
                        font_search_dirs=[self.fonts_dir],
                        require_all_fonts=True,
                    )
            with mock.patch.object(
                EG,
                "_is_reparse_or_junction",
                side_effect=lambda p: Path(p).name == "cb_coa_hq.w3d",
            ):
                with self.assertRaises(EG.ExportGodotError):
                    EG.export_all(
                        self.assets_in,
                        root / "asf3",
                        root / "dsf3",
                        root / "lsf3",
                        font_search_dirs=[self.fonts_dir],
                        require_all_fonts=True,
                    )
            with self.assertRaises(EG.ExportGodotError):
                EG.export_all(
                    self.assets_in,
                    root / "alf",
                    root / "dlf",
                    root / "llf",
                    font_search_dirs=[self.fonts_dir],
                    font_license_source=root / "missing_license.txt",
                    require_all_fonts=True,
                )
            # Font input dirs / license source must not overlap output roots.
            with self.assertRaises(EG.ExportGodotError):
                EG.export_all(
                    self.assets_in,
                    self.fonts_dir,
                    root / "do1",
                    root / "lo1",
                    font_search_dirs=[self.fonts_dir],
                    require_all_fonts=True,
                )
            overlap_lic_root = root / "overlap_licenses"
            overlap_lic_root.mkdir()
            overlap_lic_file = overlap_lic_root / "font_license.txt"
            overlap_lic_file.write_text("license", encoding="utf-8")
            with self.assertRaises(EG.ExportGodotError):
                EG.export_all(
                    self.assets_in,
                    root / "ao2",
                    root / "do2",
                    overlap_lic_root,
                    font_search_dirs=[self.fonts_dir],
                    font_license_source=overlap_lic_file,
                    require_all_fonts=True,
                )
            self.assertEqual(
                sorted(p.name for p in overlap_lic_root.iterdir()), ["font_license.txt"]
            )
            # Fixed-case path resolver rejects case-variant directories.
            exact_root = root / "exact_case"
            (exact_root / "Art" / "Textures").mkdir(parents=True)
            self.assertEqual(
                EG._resolve_dir_exact(exact_root, ("Art", "Textures"), "test"),  # noqa: SLF001
                exact_root / "Art" / "Textures",
            )
            with self.assertRaises(EG.ExportGodotError):
                EG._resolve_dir_exact(exact_root, ("art", "Textures"), "test")  # noqa: SLF001
            with self.assertRaises(EG.ExportGodotError):
                EG._resolve_dir_exact(exact_root, ("Art", "Missing"), "test")  # noqa: SLF001

            # Staging failure (missing DejaVuSans in an empty font dir) leaves existing outputs untouched.
            existing_assets = root / "keep_assets"
            existing_assets.mkdir()
            (existing_assets / "sentinel.txt").write_bytes(b"keep")
            with self.assertRaises(EG.ExportGodotError):
                EG.export_all(
                    self.assets_in,
                    existing_assets,
                    root / "keep_data",
                    root / "keep_licenses",
                    font_search_dirs=[empty_fonts],
                    require_all_fonts=False,
                )
            self.assertEqual(
                sorted(p.relative_to(existing_assets).as_posix() for p in existing_assets.rglob("*") if p.is_file()),
                ["sentinel.txt"],
            )
            self.assertFalse((root / "keep_data").exists())
            self.assertFalse((root / "keep_licenses").exists())
            leftover = [
                p.name
                for p in root.iterdir()
                if ".stage." in p.name or ".bak." in p.name
            ]
            self.assertEqual(leftover, [])

            # CLI error path returns 1 with stderr message; --help raises SystemExit(0).
            err = io.StringIO()
            with contextlib.redirect_stderr(err):
                rc = EG.main(
                    [
                        "--assets-in",
                        str(root / "missing_input"),
                        "--assets-out",
                        str(root / "cli_a"),
                        "--data-out",
                        str(root / "cli_d"),
                        "--licenses-out",
                        str(root / "cli_l"),
                    ]
                )
            self.assertEqual(rc, 1)
            self.assertIn("export_godot: error:", err.getvalue())
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                with self.assertRaises(SystemExit) as ctx:
                    EG.main(["--help"])
            self.assertEqual(ctx.exception.code, 0)
            self.assertIn("--assets-in", out.getvalue())
            with mock.patch.object(
                EG,
                "export_all",
                return_value={
                    "validation": {
                        "data_files": 28,
                        "models": 94,
                        "maps": 9,
                        "cursors": 48,
                        "audio_files": 144,
                    }
                },
            ):
                success_out = io.StringIO()
                with contextlib.redirect_stdout(success_out):
                    rc_ok = EG.main(
                        [
                            "--assets-in",
                            str(self.assets_in),
                            "--assets-out",
                            str(root / "cli_ok_a"),
                            "--data-out",
                            str(root / "cli_ok_d"),
                            "--licenses-out",
                            str(root / "cli_ok_l"),
                        ]
                    )
            self.assertEqual(rc_ok, 0)
            self.assertIn("export_godot: OK", success_out.getvalue())
            self.assertIn("data_files=28", success_out.getvalue())

    def test_commit_rollback_restores_original_directories(self) -> None:
        with tempfile.TemporaryDirectory(prefix="lc_orch_commit_") as td:
            root = Path(td)
            final1, final2 = root / "final1", root / "final2"
            stage1, stage2 = root / "stage1", root / "stage2"
            final1.mkdir()
            (final1 / "old.txt").write_bytes(b"old-one")
            final2.mkdir()
            (final2 / "old.txt").write_bytes(b"old-two")
            stage1.mkdir()
            (stage1 / "new.txt").write_bytes(b"new-one")
            stage2.mkdir()
            (stage2 / "new.txt").write_bytes(b"new-two")
            real_replace = os.replace
            calls = {"n": 0}

            def _fail_fourth(src, dst):
                calls["n"] += 1
                if calls["n"] == 4:
                    raise OSError("simulated commit failure")
                return real_replace(src, dst)

            with mock.patch.object(EG.os, "replace", side_effect=_fail_fourth):
                with self.assertRaises(EG.ExportGodotError):
                    EG._commit_staged_dirs(  # noqa: SLF001
                        [(stage1, final1), (stage2, final2)], "tok123"
                    )
            self.assertEqual((final1 / "old.txt").read_bytes(), b"old-one")
            self.assertFalse((final1 / "new.txt").exists())
            self.assertEqual((final2 / "old.txt").read_bytes(), b"old-two")
            self.assertFalse((final2 / "new.txt").exists())
            self.assertFalse(any(".bak." in p.name for p in root.iterdir()))
            self.assertFalse(stage1.exists())

    def test_compute_export_tree_hashes_negative_paths_and_symlinks(self) -> None:
        with tempfile.TemporaryDirectory(prefix="lc_orch_hash_neg_") as td:
            root = Path(td)
            missing = root / "missing"
            file_root = root / "file_root"
            file_root.write_bytes(b"x")
            with self.assertRaises(EG.ExportGodotError):
                EG.compute_export_tree_hashes(missing, missing)
            with self.assertRaises(EG.ExportGodotError):
                EG.compute_export_tree_hashes(file_root, file_root)
            tree = root / "tree"
            (tree / "data").mkdir(parents=True)
            (tree / "data" / "a.data").write_bytes(b"{}")
            with mock.patch.object(
                EG, "_is_reparse_or_junction", side_effect=lambda p: Path(p).name == "data"
            ):
                with self.assertRaises(EG.ExportGodotError):
                    EG.compute_export_tree_hashes(tree, tree / "data")
            evil_tree = root / "evil_tree"
            (evil_tree / "data").mkdir(parents=True)
            (evil_tree / "data" / "evil.txt").write_bytes(b"x")
            with mock.patch.object(
                EG, "_is_reparse_or_junction", side_effect=lambda p: Path(p).name == "evil.txt"
            ):
                with self.assertRaises(EG.ExportGodotError):
                    EG.compute_export_tree_hashes(evil_tree, evil_tree / "data")

    def test_backup_cleanup_failure_is_non_fatal_after_commit(self) -> None:
        with tempfile.TemporaryDirectory(prefix="lc_orch_bak_") as td:
            root = Path(td)
            final1, stage1 = root / "final1", root / "stage1"
            final1.mkdir()
            (final1 / "old.txt").write_bytes(b"old")
            stage1.mkdir()
            (stage1 / "new.txt").write_bytes(b"new")
            with mock.patch.object(
                EG, "_rmtree_safe", side_effect=OSError("backup locked")
            ), mock.patch.object(
                EG.shutil, "rmtree", side_effect=OSError("backup locked fallback")
            ):
                EG._commit_staged_dirs([(stage1, final1)], "tokbak")  # noqa: SLF001
            self.assertEqual((final1 / "new.txt").read_bytes(), b"new")
            self.assertFalse((final1 / "old.txt").exists())
            self.assertTrue(any(".bak." in p.name for p in root.iterdir()))

    def test_rollback_restores_even_if_rmtree_fails(self) -> None:
        with tempfile.TemporaryDirectory(prefix="lc_orch_commit2_") as td:
            root = Path(td)
            final1, final2 = root / "final1", root / "final2"
            stage1, stage2 = root / "stage1", root / "stage2"
            final1.mkdir()
            (final1 / "old.txt").write_bytes(b"old-one")
            final2.mkdir()
            (final2 / "old.txt").write_bytes(b"old-two")
            stage1.mkdir()
            (stage1 / "new.txt").write_bytes(b"new-one")
            stage2.mkdir()
            (stage2 / "new.txt").write_bytes(b"new-two")
            real_replace = os.replace
            calls = {"n": 0}

            def _fail_fourth(src, dst):
                calls["n"] += 1
                if calls["n"] == 4:
                    raise OSError("simulated commit failure")
                return real_replace(src, dst)

            with mock.patch.object(EG.os, "replace", side_effect=_fail_fourth), mock.patch.object(
                EG, "_rmtree_safe", side_effect=OSError("simulated locked file")
            ):
                with self.assertRaises(EG.ExportGodotError):
                    EG._commit_staged_dirs(  # noqa: SLF001
                        [(stage1, final1), (stage2, final2)], "tok456"
                    )
            self.assertEqual((final1 / "old.txt").read_bytes(), b"old-one")
            self.assertFalse((final1 / "new.txt").exists())
            self.assertEqual((final2 / "old.txt").read_bytes(), b"old-two")
            self.assertFalse((final2 / "new.txt").exists())
            self.assertFalse(any(".bak." in p.name for p in root.iterdir()))

    def test_export_all_commit_failure_cleans_stage_and_restores_existing(self) -> None:
        with tempfile.TemporaryDirectory(prefix="lc_orch_commit3_") as td:
            root = Path(td)
            in_root = root / "in"
            for parts in (
                ("Art", "W3D"),
                ("Data", "cursors"),
                ("Art", "Textures"),
                ("Art", "Terrain"),
                ("Data", "INI", "MappedImages"),
                ("Data", "Audio", "Sounds"),
                ("Data", "Audio", "Speech", "English"),
                ("Data", "Audio", "Tracks"),
            ):
                in_root.joinpath(*parts).mkdir(parents=True, exist_ok=True)
            a_out, d_out, l_out = root / "out_assets", root / "out_data", root / "out_licenses"
            for out_root, label in ((a_out, b"old-a"), (d_out, b"old-d"), (l_out, b"old-l")):
                out_root.mkdir()
                (out_root / "old.txt").write_bytes(label)

            stack = contextlib.ExitStack()
            with stack:
                stack.enter_context(
                    mock.patch.object(EG.glb_writer, "export_w3d_models_to_glb", return_value={"models": {}})
                )
                stack.enter_context(
                    mock.patch.object(EG.ani_exporter, "export_cursors", return_value={})
                )
                stack.enter_context(
                    mock.patch.object(
                        EG.texture_exporter,
                        "export_textures_and_mapped_images",
                        return_value={},
                    )
                )
                stack.enter_context(
                    mock.patch.object(
                        EG.media_exporter, "export_audio_assets", return_value={"files": {}}
                    )
                )
                stack.enter_context(
                    mock.patch.object(EG.media_exporter, "export_audio_events", return_value={})
                )
                stack.enter_context(
                    mock.patch.object(
                        EG.media_exporter, "export_fonts_and_licenses", return_value={}
                    )
                )
                stack.enter_context(
                    mock.patch.object(EG.data_tables, "export_data_tables", return_value={})
                )
                stack.enter_context(
                    mock.patch.object(EG.map_exporter, "export_maps", return_value={})
                )
                stack.enter_context(
                    mock.patch.object(EG, "validate_export_tree", return_value={})
                )
                real_replace = os.replace
                calls = {"n": 0}

                def _fail_second(src, dst):
                    calls["n"] += 1
                    if calls["n"] == 2:
                        raise OSError("simulated commit failure")
                    return real_replace(src, dst)

                stack.enter_context(mock.patch.object(EG.os, "replace", side_effect=_fail_second))
                with self.assertRaises(EG.ExportGodotError):
                    EG.export_all(
                        in_root,
                        a_out,
                        d_out,
                        l_out,
                        font_search_dirs=[self.fonts_dir],
                        require_all_fonts=True,
                    )
            for out_root, label in ((a_out, b"old-a"), (d_out, b"old-d"), (l_out, b"old-l")):
                self.assertEqual(
                    sorted(p.relative_to(out_root).as_posix() for p in out_root.rglob("*")),
                    ["old.txt"],
                )
                self.assertEqual((out_root / "old.txt").read_bytes(), label)
            leftovers = [
                p.name
                for p in root.iterdir()
                if ".stage." in p.name or ".bak." in p.name
            ]
            self.assertEqual(leftovers, [])


if __name__ == "__main__":
    unittest.main()
