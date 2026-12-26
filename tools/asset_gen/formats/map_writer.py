"""Clean-room Zero Hour (.map) and MapCache.ini binary compiler.

Verified directly against:
- Core/GameEngine/Include/Common/crc.h (exact rotate-left-1 + byte + hibit CRC)
- Core/GameEngine/Source/GameClient/MapUtil.cpp (MapCache.ini format + calcCRC)
- Core/GameEngineDevice/Source/W3DDevice/GameClient/WorldHeightMap.cpp
    HeightMapData v4, BlendTileData v8 (FLAG_VAL=0x7ADA0000, byteWidth=(w+7)//8), GlobalLighting v3
- Core/GameEngine/Source/GameLogic/Map/SidesList.cpp (SidesList v3)
- Core/GameEngine/Source/GameLogic/Map/PolygonTrigger.cpp (PolygonTriggers v4)
- Core/GameEngine/Source/GameLogic/Map/TerrainLogic.cpp (WaypointsList v1)
"""

from __future__ import annotations

import math
import struct
from dataclasses import dataclass, field
from pathlib import Path
from typing import Dict, Iterable, List, Optional, Sequence, Tuple, Union

from .datachunk import DataChunkWriter
from .scb_writer import ScriptList, write_player_scripts_chunk
from .tga_writer import ImageRGBA

# Chunk versions (MapReaderWriterInfo.h / SidesList.cpp)
K_HEIGHT_MAP_VERSION_4 = 4
K_BLEND_TILE_VERSION_8 = 8
K_WORLDDICT_VERSION_1 = 1
K_SIDES_DATA_VERSION_3 = 3
K_OBJECTS_VERSION_3 = 3
K_WAYPOINTS_VERSION_1 = 1
K_TRIGGERS_VERSION_4 = 4
K_LIGHTING_VERSION_3 = 3

BLEND_FLAG_VAL = 0x7ADA0000
MAP_XY_FACTOR = 10.0

STANDARD_ZH_SUBFACTIONS = (
    "FactionAmericaAirForceGeneral",
    "FactionAmericaLaserGeneral",
    "FactionAmericaSuperWeaponGeneral",
    "FactionChinaInfantryGeneral",
    "FactionChinaNukeGeneral",
    "FactionChinaTankGeneral",
    "FactionGLADemolitionGeneral",
    "FactionGLAStealthGeneral",
    "FactionGLAToxinGeneral",
)


def calc_map_crc(data: bytes) -> int:
    """Exact Zero Hour ``CRC::computeCRC`` matching ``crc.h`` & ``MapUtil.cpp:83-106``."""
    crc = 0
    for byte in data:
        hibit = 1 if (crc & 0x80000000) else 0
        crc = ((crc << 1) + byte + hibit) & 0xFFFFFFFF
    return crc


@dataclass
class TerrainClass:
    name: str
    first_tile: int
    num_tiles: int
    width: int


@dataclass
class BlendTileEntry:
    blend_ndx: int
    horiz: int = 0
    vert: int = 0
    right_diagonal: int = 0
    left_diagonal: int = 0
    inverted: int = 0
    long_diagonal: int = 0
    custom_blend_edge_class: int = -1


@dataclass
class SideEntry:
    player_dict: Dict[str, object]
    build_list: List[Dict[str, object]] = field(default_factory=list)
    scripts: Optional[ScriptList] = None


@dataclass
class MapObjectEntry:
    x: float
    y: float
    z: float
    angle: float
    flags: int
    name: str
    properties: Dict[str, object] = field(default_factory=dict)


@dataclass
class PolygonTriggerEntry:
    name: str
    layer_name: str
    trigger_id: int
    points: List[Tuple[int, int, int]]
    is_water: bool = False
    is_river: bool = False
    river_start: int = 0


@dataclass
class GlobalLightSpec:
    ambient: Tuple[float, float, float] = (0.35, 0.35, 0.35)
    diffuse: Tuple[float, float, float] = (0.75, 0.72, 0.65)
    light_pos: Tuple[float, float, float] = (-0.5, 0.5, -0.7)


class MapBuilder:
    """Programmatic builder for Zero Hour ``.map`` files."""

    def __init__(self, name: str, playable_w: int, playable_h: int, border: int = 10) -> None:
        self.name = name
        self.playable_w = int(playable_w)
        self.playable_h = int(playable_h)
        self.border = int(border)
        self.width = self.playable_w + 2 * self.border
        self.height = self.playable_h + 2 * self.border
        self.data_size = self.width * self.height
        self.boundaries: List[Tuple[int, int]] = [(self.playable_w, self.playable_h)]

        # Height map (uint8 per vertex)
        self.heights = bytearray(self.data_size)

        # Blend tile arrays (int16 per vertex)
        self.tile_indices: List[int] = [0] * self.data_size
        self.blend_indices: List[int] = [0] * self.data_size
        self.extra_blend_indices: List[int] = [0] * self.data_size
        self.cliff_info_indices: List[int] = [0] * self.data_size

        # Cliff bitmask: ZH v8 byte width is (width + 7) // 8
        self.cliff_byte_width = (self.width + 7) // 8
        self.cliff_bits = bytearray(self.height * self.cliff_byte_width)

        # Texture classes & blended tiles
        self.terrain_classes: List[TerrainClass] = []
        self.num_bitmap_tiles = 0
        self.blended_tiles: List[BlendTileEntry] = []  # slot 0 unused -> written starting at 1
        self.cliff_infos: List[Dict[str, object]] = []

        # World dict
        self.world_dict: Dict[str, object] = {
            "weather": "NORMAL",
            "mapName": name,
        }

        # Sides, teams, objects, waypoints, triggers
        self.sides: List[SideEntry] = []
        self.teams: List[Dict[str, object]] = []
        self.objects: List[MapObjectEntry] = []
        self.waypoint_links: List[Tuple[int, int]] = []
        self.polygon_triggers: List[PolygonTriggerEntry] = []
        self._next_waypoint_id = 1
        self._next_trigger_id = 1

        # GlobalLighting v3 (4 times of day x 3 terrain + 3 object lights)
        self.time_of_day = 2  # AFTERNOON
        self.shadow_color = 0x70000020
        default_sun = GlobalLightSpec(ambient=(0.40, 0.40, 0.42), diffuse=(0.82, 0.78, 0.70), light_pos=(-0.6, 0.4, -0.7))
        zero_light = GlobalLightSpec(ambient=(0.0, 0.0, 0.0), diffuse=(0.0, 0.0, 0.0), light_pos=(0.0, 0.0, -1.0))
        self.terrain_lighting: List[List[GlobalLightSpec]] = [
            [default_sun, zero_light, zero_light] for _ in range(4)
        ]
        self.object_lighting: List[List[GlobalLightSpec]] = [
            [default_sun, zero_light, zero_light] for _ in range(4)
        ]

    # ------------------------------------------------------------------
    # Heights
    # ------------------------------------------------------------------
    def _idx(self, x: int, y: int) -> int:
        return y * self.width + x

    def get_height(self, x: int, y: int) -> int:
        return self.heights[self._idx(x, y)]

    def set_height(self, x: int, y: int, val: int) -> None:
        if 0 <= x < self.width and 0 <= y < self.height:
            self.heights[self._idx(x, y)] = max(0, min(255, int(val)))

    def flatten_rect(self, x0: int, y0: int, x1: int, y1: int, height: int) -> None:
        h = max(0, min(255, int(height)))
        for y in range(max(0, y0), min(self.height, y1 + 1)):
            for x in range(max(0, x0), min(self.width, x1 + 1)):
                self.heights[self._idx(x, y)] = h

    def flatten_circle(self, cx: float, cy: float, radius: float, height: int, feather: float = 0.0) -> None:
        h = max(0, min(255, int(height)))
        r_total = radius + max(0.0, feather)
        for y in range(max(0, int(cy - r_total)), min(self.height, int(cy + r_total) + 2)):
            for x in range(max(0, int(cx - r_total)), min(self.width, int(cx + r_total) + 2)):
                d = math.hypot(x - cx, y - cy)
                if d <= radius:
                    self.heights[self._idx(x, y)] = h
                elif feather > 0.0 and d < r_total:
                    t = (d - radius) / feather
                    cur = self.heights[self._idx(x, y)]
                    self.heights[self._idx(x, y)] = max(0, min(255, int(round(h * (1.0 - t) + cur * t))))

    # ------------------------------------------------------------------
    # Terrain textures, blends, cliffs
    # ------------------------------------------------------------------
    def add_terrain_class(self, name: str, width_tiles: int = 4) -> TerrainClass:
        num_tiles = width_tiles * width_tiles
        tc = TerrainClass(name=name, first_tile=self.num_bitmap_tiles, num_tiles=num_tiles, width=width_tiles)
        self.terrain_classes.append(tc)
        self.num_bitmap_tiles += num_tiles
        return tc

    def set_tile(self, x: int, y: int, tile_index: int) -> None:
        if 0 <= x < self.width and 0 <= y < self.height:
            self.tile_indices[self._idx(x, y)] = int(tile_index)

    def add_blend_tile(
        self,
        blend_ndx: int,
        *,
        horiz: int = 0,
        vert: int = 0,
        right_diagonal: int = 0,
        left_diagonal: int = 0,
        inverted: int = 0,
        long_diagonal: int = 0,
        custom_blend_edge_class: int = -1,
    ) -> int:
        """Register a blend tile descriptor and return its 1-based slot index."""
        entry = BlendTileEntry(
            blend_ndx=blend_ndx,
            horiz=horiz,
            vert=vert,
            right_diagonal=right_diagonal,
            left_diagonal=left_diagonal,
            inverted=inverted,
            long_diagonal=long_diagonal,
            custom_blend_edge_class=custom_blend_edge_class,
        )
        self.blended_tiles.append(entry)
        return len(self.blended_tiles)  # 1-based

    def set_blend_index(self, x: int, y: int, blend_slot: int) -> None:
        if 0 <= x < self.width and 0 <= y < self.height:
            self.blend_indices[self._idx(x, y)] = int(blend_slot)

    def set_cliff(self, x: int, y: int, is_cliff: bool = True) -> None:
        if 0 <= x < self.width and 0 <= y < self.height:
            off = y * self.cliff_byte_width + (x >> 3)
            bit = 1 << (x & 7)
            if is_cliff:
                self.cliff_bits[off] |= bit
            else:
                self.cliff_bits[off] &= ~bit

    def get_cliff(self, x: int, y: int) -> bool:
        off = y * self.cliff_byte_width + (x >> 3)
        return bool(self.cliff_bits[off] & (1 << (x & 7)))

    # ------------------------------------------------------------------
    # WorldInfo, Sides, Teams, Objects, Waypoints, PolygonTriggers
    # ------------------------------------------------------------------
    def set_world_info(self, weather: str = "NORMAL", map_name: Optional[str] = None, **extra: object) -> None:
        self.world_dict["weather"] = weather
        if map_name is not None:
            self.world_dict["mapName"] = map_name
        self.world_dict.update(extra)

    def add_side(
        self,
        player_dict: Dict[str, object],
        build_list: Optional[Sequence[Dict[str, object]]] = None,
        scripts: Optional[ScriptList] = None,
    ) -> None:
        self.sides.append(SideEntry(player_dict=dict(player_dict), build_list=list(build_list or ()), scripts=scripts))

    def add_team(self, team_dict: Dict[str, object]) -> None:
        self.teams.append(dict(team_dict))

    def add_standard_skirmish_sides(self, include_subfactions: bool = True) -> None:
        """Add Neutral, PlyrCivilian, SkirmishAmerica/China/GLA, and optional 9 ZH sub-faction stubs."""
        def _side(name: str, display: str, faction: str, is_human: bool = False, color: int = 0xFFFFFF) -> Dict[str, object]:
            return {
                "playerName": name,
                "playerIsHuman": is_human,
                "playerDisplayName": display,
                "playerFaction": faction,
                "playerAllies": "",
                "playerEnemies": "",
                "playerColor": color,
            }

        sides_list = [
            ("", "Neutral", "FactionObserver"),
            ("PlyrCivilian", "Civilian", "FactionCivilian"),
            ("SkirmishAmerica", "SkirmishAmerica", "FactionAmerica"),
            ("SkirmishChina", "SkirmishChina", "FactionChina"),
            ("SkirmishGLA", "SkirmishGLA", "FactionGLA"),
        ]
        if include_subfactions:
            for sf in STANDARD_ZH_SUBFACTIONS:
                short = sf.replace("Faction", "Skirmish")
                sides_list.append((short, short, sf))
        for sname, sdisp, sfac in sides_list:
            self.add_side(_side(sname, sdisp, sfac))
            self.add_team({
                "teamName": f"team{sname}",
                "teamOwner": sname,
                "teamIsSingleton": True,
            })

    def add_object(
        self,
        name: str,
        x: float,
        y: float,
        z: float = 0.0,
        *,
        angle: float = 0.0,
        flags: int = 0,
        owner: str = "teamPlyrCivilian",
        properties: Optional[Dict[str, object]] = None,
    ) -> MapObjectEntry:
        props: Dict[str, object] = {"originalOwner": owner}
        if properties:
            props.update(properties)
        entry = MapObjectEntry(x=float(x), y=float(y), z=float(z), angle=float(angle), flags=int(flags), name=name, properties=props)
        self.objects.append(entry)
        return entry

    def add_waypoint(
        self,
        waypoint_name: str,
        x: float,
        y: float,
        z: float = 0.0,
        *,
        waypoint_id: Optional[int] = None,
        path_label_1: str = "",
        path_label_2: str = "",
        path_label_3: str = "",
        bi_directional: bool = False,
    ) -> int:
        if waypoint_id is None:
            wid = self._next_waypoint_id
            self._next_waypoint_id += 1
        else:
            wid = int(waypoint_id)
            self._next_waypoint_id = max(self._next_waypoint_id, wid + 1)

        props: Dict[str, object] = {
            "originalOwner": "/team",
            "waypointID": wid,
            "waypointName": waypoint_name,
        }
        if path_label_1:
            props["waypointPathLabel1"] = path_label_1
        if path_label_2:
            props["waypointPathLabel2"] = path_label_2
        if path_label_3:
            props["waypointPathLabel3"] = path_label_3
        if bi_directional:
            props["waypointPathBiDirectional"] = True

        self.objects.append(MapObjectEntry(x=float(x), y=float(y), z=float(z), angle=0.0, flags=0, name="*Waypoints/Waypoint", properties=props))
        return wid

    def add_waypoint_link(self, wp_id_1: int, wp_id_2: int) -> None:
        self.waypoint_links.append((int(wp_id_1), int(wp_id_2)))

    def add_polygon_trigger(
        self,
        name: str,
        points: Sequence[Tuple[int, int, int]],
        *,
        layer_name: str = "",
        trigger_id: Optional[int] = None,
        is_water: bool = False,
        is_river: bool = False,
        river_start: int = 0,
    ) -> int:
        if len(points) < 2:
            raise ValueError("PolygonTrigger requires at least 2 points")
        if trigger_id is None:
            tid = self._next_trigger_id
            self._next_trigger_id += 1
        else:
            tid = int(trigger_id)
            self._next_trigger_id = max(self._next_trigger_id, tid + 1)

        self.polygon_triggers.append(
            PolygonTriggerEntry(
                name=name,
                layer_name=layer_name,
                trigger_id=tid,
                points=[(int(px), int(py), int(pz)) for px, py, pz in points],
                is_water=is_water,
                is_river=is_river,
                river_start=int(river_start),
            )
        )
        return tid

    # ------------------------------------------------------------------
    # Serialization
    # ------------------------------------------------------------------
    def _ensure_defaults(self) -> None:
        if not self.terrain_classes:
            self.add_terrain_class("Grass", width_tiles=4)
        if not self.sides:
            self.add_standard_skirmish_sides(include_subfactions=False)

    def build_map_bytes(self) -> bytes:
        self._ensure_defaults()
        w = DataChunkWriter()

        # 1. HeightMapData v4
        w.begin_chunk("HeightMapData", K_HEIGHT_MAP_VERSION_4)
        w.write_int(self.width)
        w.write_int(self.height)
        w.write_int(self.border)
        w.write_int(len(self.boundaries))
        for bx, by in self.boundaries:
            w.write_int(bx)
            w.write_int(by)
        w.write_int(self.data_size)
        w.write_bytes(bytes(self.heights))
        w.end_chunk()

        # 2. BlendTileData v8
        w.begin_chunk("BlendTileData", K_BLEND_TILE_VERSION_8)
        w.write_int(self.data_size)
        w.write_bytes(struct.pack(f"<{self.data_size}h", *self.tile_indices))
        w.write_bytes(struct.pack(f"<{self.data_size}h", *self.blend_indices))
        w.write_bytes(struct.pack(f"<{self.data_size}h", *self.extra_blend_indices))
        w.write_bytes(struct.pack(f"<{self.data_size}h", *self.cliff_info_indices))
        w.write_bytes(bytes(self.cliff_bits))

        w.write_int(self.num_bitmap_tiles)
        w.write_int(len(self.blended_tiles) + 1)  # slot 0 unused
        w.write_int(len(self.cliff_infos) + 1)    # slot 0 unused
        w.write_int(len(self.terrain_classes))
        for tc in self.terrain_classes:
            w.write_int(tc.first_tile)
            w.write_int(tc.num_tiles)
            w.write_int(tc.width)
            w.write_int(0)  # legacy isGDF
            w.write_ascii(tc.name)

        # Edge tiles & classes (none by default)
        w.write_int(0)
        w.write_int(0)

        for bt in self.blended_tiles:
            w.write_int(bt.blend_ndx)
            w.write_byte(bt.horiz)
            w.write_byte(bt.vert)
            w.write_byte(bt.right_diagonal)
            w.write_byte(bt.left_diagonal)
            w.write_byte(bt.inverted)
            w.write_byte(bt.long_diagonal)
            w.write_int(bt.custom_blend_edge_class)
            w.write_uint(BLEND_FLAG_VAL)

        for ci in self.cliff_infos:
            w.write_int(int(ci.get("tileIndex", 0)))
            for k in ("u0", "v0", "u1", "v1", "u2", "v2", "u3", "v3"):
                w.write_real(float(ci.get(k, 0.0)))
            w.write_byte(1 if ci.get("flip", False) else 0)
            w.write_byte(1 if ci.get("mutant", False) else 0)
        w.end_chunk()

        # 3. WorldInfo v1
        w.begin_chunk("WorldInfo", K_WORLDDICT_VERSION_1)
        w.write_dict(self.world_dict)
        w.end_chunk()

        # 4. SidesList v3
        w.begin_chunk("SidesList", K_SIDES_DATA_VERSION_3)
        w.write_int(len(self.sides))
        for side in self.sides:
            w.write_dict(side.player_dict)
            w.write_int(len(side.build_list))
            for bl in side.build_list:
                w.write_ascii(str(bl.get("buildingName", "")))
                w.write_ascii(str(bl.get("templateName", "")))
                w.write_real(float(bl.get("x", 0.0)))
                w.write_real(float(bl.get("y", 0.0)))
                w.write_real(float(bl.get("z", 0.0)))
                w.write_real(float(bl.get("angle", 0.0)))
                w.write_bool(bool(bl.get("initiallyBuilt", False)))
                w.write_int(int(bl.get("numRebuilds", 0)))
                w.write_ascii(str(bl.get("script", "")))
                w.write_int(int(bl.get("health", 100)))
                w.write_bool(bool(bl.get("whiner", True)))
                w.write_bool(bool(bl.get("unsellable", False)))
                w.write_bool(bool(bl.get("repairable", True)))
        w.write_int(len(self.teams))
        for td in self.teams:
            w.write_dict(td)
        write_player_scripts_chunk(w, [s.scripts for s in self.sides])
        w.end_chunk()

        # 5. ObjectsList v3
        w.begin_chunk("ObjectsList", K_OBJECTS_VERSION_3)
        for obj in self.objects:
            w.begin_chunk("Object", K_OBJECTS_VERSION_3)
            w.write_real(obj.x)
            w.write_real(obj.y)
            w.write_real(obj.z)
            w.write_real(obj.angle)
            w.write_int(obj.flags)
            w.write_ascii(obj.name)
            w.write_dict(obj.properties)
            w.end_chunk()
        w.end_chunk()

        # 6. WaypointsList v1
        w.begin_chunk("WaypointsList", K_WAYPOINTS_VERSION_1)
        w.write_int(len(self.waypoint_links))
        for wp1, wp2 in self.waypoint_links:
            w.write_int(wp1)
            w.write_int(wp2)
        w.end_chunk()

        # 7. PolygonTriggers v4
        w.begin_chunk("PolygonTriggers", K_TRIGGERS_VERSION_4)
        w.write_int(len(self.polygon_triggers))
        for trig in self.polygon_triggers:
            w.write_ascii(trig.name)
            w.write_ascii(trig.layer_name)
            w.write_int(trig.trigger_id)
            w.write_bool(trig.is_water)
            w.write_bool(trig.is_river)
            w.write_int(trig.river_start)
            w.write_int(len(trig.points))
            for px, py, pz in trig.points:
                w.write_int(px)
                w.write_int(py)
                w.write_int(pz)
        w.end_chunk()

        # 8. GlobalLighting v3
        w.begin_chunk("GlobalLighting", K_LIGHTING_VERSION_3)
        w.write_int(self.time_of_day)
        for tod in range(4):
            def _write_light(ls: GlobalLightSpec) -> None:
                w.write_real(ls.ambient[0])
                w.write_real(ls.ambient[1])
                w.write_real(ls.ambient[2])
                w.write_real(ls.diffuse[0])
                w.write_real(ls.diffuse[1])
                w.write_real(ls.diffuse[2])
                w.write_real(ls.light_pos[0])
                w.write_real(ls.light_pos[1])
                w.write_real(ls.light_pos[2])

            _write_light(self.terrain_lighting[tod][0])
            _write_light(self.object_lighting[tod][0])
            for j in (1, 2):
                _write_light(self.object_lighting[tod][j])
            for j in (1, 2):
                _write_light(self.terrain_lighting[tod][j])
        w.write_uint(self.shadow_color)
        w.end_chunk()

        return w.to_bytes()

    def render_preview(self, size: int = 128) -> ImageRGBA:
        """Render a simple height-shaded 128x128 preview TGA image."""
        img = ImageRGBA.new(size, size, (48, 86, 48, 255))
        for py in range(size):
            my = min(self.height - 1, int((size - 1 - py) * self.height / size))
            for px in range(size):
                mx = min(self.width - 1, int(px * self.width / size))
                h = self.heights[self._idx(mx, my)]
                base_g = min(255, 65 + h)
                base_r = min(255, 45 + h)
                base_b = min(255, 38 + h // 2)
                img.set_pixel(px, py, (base_r, base_g, base_b, 255))
        return img

    def save(self, maps_dir: Union[Path, str], preview_image: Optional[ImageRGBA] = None) -> Tuple[Path, Path, bytes]:
        """Write ``<maps_dir>/<name>/<name>.map`` and 128x128 ``<name>.tga`` preview."""
        folder = Path(maps_dir) / self.name
        folder.mkdir(parents=True, exist_ok=True)
        map_path = folder / f"{self.name}.map"
        tga_path = folder / f"{self.name}.tga"
        map_bytes = self.build_map_bytes()
        map_path.write_bytes(map_bytes)
        prev = preview_image if preview_image is not None else self.render_preview(128)
        prev.save_tga(tga_path, bits=24, flip_v=True)
        return map_path, tga_path, map_bytes


def ascii_to_quoted_printable(value: str) -> str:
    """Match AsciiStringToQuotedPrintable() in QuotedPrintable.cpp (non-alnum -> _XX)."""
    out: List[str] = []
    for byte in value.encode("latin-1", errors="replace"):
        ch = chr(byte)
        if ("0" <= ch <= "9") or ("A" <= ch <= "Z") or ("a" <= ch <= "z"):
            out.append(ch)
        else:
            out.append(f"_{byte:02X}")
    return "".join(out)


def format_map_cache_entry(
    rel_map_path: str,
    map_bytes: bytes,
    *,
    num_players: int = 2,
    is_official: bool = True,
    is_multiplayer: Optional[bool] = None,
    extent_min: Tuple[float, float, float] = (0.0, 0.0, 0.0),
    extent_max: Tuple[float, float, float] = (1000.0, 1000.0, 0.0),
    name_lookup_tag: str = "",
    waypoints: Optional[Dict[str, Tuple[float, float, float]]] = None,
    tech_positions: Sequence[Tuple[float, float, float]] = (),
    supply_positions: Sequence[Tuple[float, float, float]] = (),
    timestamp_lo: int = 0,
    timestamp_hi: int = 0,
) -> str:
    """Format a single ``MapCache`` block matching ``MapUtil.cpp:365-404``."""
    crc = calc_map_crc(map_bytes)
    if is_multiplayer is None:
        is_multiplayer = num_players >= 2

    lines = [
        f"MapCache {ascii_to_quoted_printable(rel_map_path)}",
        f"  fileSize = {len(map_bytes)}",
        f"  fileCRC = {crc}",
        f"  timestampLo = {timestamp_lo}",
        f"  timestampHi = {timestamp_hi}",
        f"  isOfficial = {'yes' if is_official else 'no'}",
        f"  isMultiplayer = {'yes' if is_multiplayer else 'no'}",
        f"  numPlayers = {num_players}",
        f"  extentMin = X:{extent_min[0]:.2f} Y:{extent_min[1]:.2f} Z:{extent_min[2]:.2f}",
        f"  extentMax = X:{extent_max[0]:.2f} Y:{extent_max[1]:.2f} Z:{extent_max[2]:.2f}",
        f"  nameLookupTag = {name_lookup_tag}",
    ]
    if waypoints:
        for wname, pos in waypoints.items():
            lines.append(f"  {wname} = X:{pos[0]:.2f} Y:{pos[1]:.2f} Z:{pos[2]:.2f}")
    for pos in tech_positions:
        lines.append(f"  techPosition = X:{pos[0]:.2f} Y:{pos[1]:.2f} Z:{pos[2]:.2f}")
    for pos in supply_positions:
        lines.append(f"  supplyPosition = X:{pos[0]:.2f} Y:{pos[1]:.2f} Z:{pos[2]:.2f}")
    lines.append("END")
    return "\n".join(lines) + "\n"


def write_map_cache_ini(path: Union[Path, str], entries: Iterable[str]) -> None:
    """Write a ``MapCache.ini`` file from formatted entry blocks."""
    out_path = Path(path)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    header = (
        f"; FILE: {out_path} /////////////////////////////////////////////////////////////\n"
        "; This INI file is auto-generated - do not modify\n"
        "; /////////////////////////////////////////////////////////////////////////////\n\n"
    )
    out_path.write_text(header + "\n".join(entries), encoding="latin-1")
