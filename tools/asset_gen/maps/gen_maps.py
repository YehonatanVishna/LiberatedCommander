"""Generator for LiberatedCommander maps, 128x128 preview TGAs, and MapCache.ini.

Generates:
  - Dustbowl_Valley   (2P Desert,    160x160, border 10, weather NORMAL)
  - Emerald_Crossing  (2P Temperate, 160x160, border 10, weather NORMAL, river water trigger)
  - Frostline_Ridge   (4P Snow,      200x200, border 10, weather SNOW)
  - Iron_Metropolis   (4P Urban,     200x200, border 10, weather NORMAL, city grid)
  - Six_Peaks_Basin   (6P Desert,    240x240, border 10, weather NORMAL)
  - ShellMapLiberatedCommander  (2P Desert/Dusk 3D Main Menu diorama, 120x120, border 10)
  - Maps/MapCache.ini (exact Zero Hour CRC + fileSize for ALL 6 maps)

All terrain class names strictly come from roster.TERRAIN_TYPES and all world
objects strictly come from roster.py.
"""

from __future__ import annotations

import argparse
import math
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Tuple

from .. import roster
from ..formats.map_writer import (
    MAP_XY_FACTOR,
    GlobalLightSpec,
    MapBuilder,
    calc_map_crc,
    format_map_cache_entry,
    write_map_cache_ini,
)
from ..formats.tga_writer import ImageRGBA

BORDER = 10
START_PLATEAU_RADIUS = 28  # >= 26 cells completely flat around every Player_N_Start
SUPPLY_OFFSET_CELLS = 24.0  # 240 world units from start (outside SupplyBuildBorder, nearby)
MAP_HEIGHT_SCALE = MAP_XY_FACTOR / 16.0  # 0.625, matches Core/GameEngine/Include/Common/MapObject.h

VALID_TERRAIN_NAMES = {name for name, _, _ in roster.TERRAIN_TYPES}
VALID_WORLD_OBJECTS = {obj["name"] for obj in roster.WORLD_OBJECTS}
VALID_ALL_OBJECTS = VALID_WORLD_OBJECTS | set(roster.BUILDING_MAP.keys()) | set(roster.UNIT_MAP.keys())


# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------

def _assert_terrain(name: str) -> str:
    if name not in VALID_TERRAIN_NAMES:
        raise ValueError(f"Terrain class {name!r} not in roster.TERRAIN_TYPES")
    return name


def _assert_object(name: str) -> str:
    if name not in VALID_ALL_OBJECTS:
        raise ValueError(f"Object {name!r} not found in roster.py")
    return name


def _p2w(px: float, py: float) -> Tuple[float, float]:
    """Convert playable cell coordinates (0..playable_w, 0..playable_h) to world XY."""
    return (px * MAP_XY_FACTOR, py * MAP_XY_FACTOR)


def _tile_for(first_tile: int, gx: int, gy: int) -> int:
    return first_tile + (gx & 3) + ((gy & 3) << 2)


def _hash_noise(x: int, y: int, seed: int = 0) -> float:
    """Deterministic smooth-free pseudo-random float in [0, 1)."""
    n = (x * 374761393 + y * 668265263 + seed * 1442695041) & 0xFFFFFFFF
    n = ((n ^ (n >> 13)) * 1274126177) & 0xFFFFFFFF
    n = n ^ (n >> 16)
    return (n & 0xFFFF) / 65536.0


def _fbm(x: float, y: float, seed: int = 1) -> float:
    """Smooth multi-octave trig/harmonic elevation noise in [-1, 1]."""
    s = seed * 1.73
    v = 0.0
    v += 0.50 * math.sin(x * 0.065 + s) * math.cos(y * 0.065 - s * 0.5)
    v += 0.28 * math.sin(x * 0.135 - y * 0.095 + s * 1.3)
    v += 0.14 * math.cos(x * 0.23 + y * 0.19 - s * 0.7)
    v += 0.08 * math.sin((x + y) * 0.34 + s * 2.1)
    return max(-1.0, min(1.0, v))


def _clamp_int(v: float, lo: int = 0, hi: int = 255) -> int:
    return max(lo, min(hi, int(round(v))))


def _square_polygon(cx: float, cy: float, half: float, z: int = 0) -> List[Tuple[int, int, int]]:
    return [
        (int(round(cx - half)), int(round(cy - half)), z),
        (int(round(cx + half)), int(round(cy - half)), z),
        (int(round(cx + half)), int(round(cy + half)), z),
        (int(round(cx - half)), int(round(cy + half)), z),
    ]


def _add_approach_chain(
    mb: MapBuilder,
    label: str,
    points_playable: Sequence[Tuple[float, float]],
) -> List[int]:
    """Create a linked bi-directional waypoint path labeled ``label``."""
    ids: List[int] = []
    for idx, (px, py) in enumerate(points_playable, start=1):
        wx, wy = _p2w(px, py)
        wid = mb.add_waypoint(
            f"{label}_WP{idx}",
            wx,
            wy,
            0.0,
            path_label_1=label,
            bi_directional=True,
        )
        ids.append(wid)
    for a, b in zip(ids, ids[1:]):
        mb.add_waypoint_link(a, b)
    return ids


def _setup_bases_and_paths(
    mb: MapBuilder,
    start_cells: Sequence[Tuple[float, float]],
    base_height: int,
    *,
    plateau_radius: float = START_PLATEAU_RADIUS,
    supply_offset: float = SUPPLY_OFFSET_CELLS,
    cam_pos_cell: Optional[Tuple[float, float]] = None,
) -> Tuple[Dict[str, Tuple[float, float, float]], List[Tuple[float, float, float]]]:
    """Flatten base plateaus, add Player_N_Start, perimeters, supply docks, and approach chains."""
    pw, ph = mb.playable_w, mb.playable_h
    cx, cy = pw * 0.5, ph * 0.5
    b = mb.border

    wp_cache: Dict[str, Tuple[float, float, float]] = {}
    supply_positions: List[Tuple[float, float, float]] = []

    for i, (sx, sy) in enumerate(start_cells, start=1):
        # Strictly flat buildable plateau around every Player_N_Start (radius >= 26 cells)
        mb.flatten_circle(sx + b, sy + b, plateau_radius, base_height, feather=10.0)

        wx, wy = _p2w(sx, sy)
        mb.add_waypoint(f"Player_{i}_Start", wx, wy, 0.0)
        wp_cache[f"Player_{i}_Start"] = (wx, wy, 0.0)

        # Inner/Outer perimeter PolygonTriggers around base (for Skirmish AI guard scripts)
        mb.add_polygon_trigger(
            f"InnerPerimeter{i}",
            _square_polygon(wx, wy, 250.0, 0),
            layer_name="",
        )
        mb.add_polygon_trigger(
            f"OuterPerimeter{i}",
            _square_polygon(wx, wy, 420.0, 0),
            layer_name="",
        )

        # Direction toward map center & perpendicular flank vector
        dx, dy = cx - sx, cy - sy
        dist = math.hypot(dx, dy) or 1.0
        ux, uy = dx / dist, dy / dist
        px_perp, py_perp = -uy, ux

        # Place base SupplyDock ~240 world units from start (outside SupplyBuildBorder, nearby)
        sup_cx = max(10.0, min(pw - 10.0, sx + ux * supply_offset * 0.65 + px_perp * supply_offset * 0.76))
        sup_cy = max(10.0, min(ph - 10.0, sy + uy * supply_offset * 0.65 + py_perp * supply_offset * 0.76))
        sup_wx, sup_wy = _p2w(sup_cx, sup_cy)
        mb.add_object(_assert_object("SupplyDock"), sup_wx, sup_wy, 0.0, angle=math.atan2(uy, ux))
        supply_positions.append((sup_wx, sup_wy, 0.0))

        # Linked Center<N>, Flank<N>, Backdoor<N> waypoint chains radiating from center -> base
        # (doTeamFollowSkirmishApproachPath finds the closest waypoint on enemy's labeled path!)
        def _clamp_cell(x: float, y: float) -> Tuple[float, float]:
            return (max(8.0, min(pw - 8.0, x)), max(8.0, min(ph - 8.0, y)))

        # Center<N>: direct avenue from center to base front
        _add_approach_chain(
            mb,
            f"Center{i}",
            [
                _clamp_cell(cx, cy),
                _clamp_cell(sx + ux * dist * 0.62, sy + uy * dist * 0.62),
                _clamp_cell(sx + ux * dist * 0.30, sy + uy * dist * 0.30),
                _clamp_cell(sx + ux * 16.0, sy + uy * 16.0),
            ],
        )

        # Flank<N>: sweeping left/clockwise arc
        flank_off = min(pw, ph) * 0.28
        _add_approach_chain(
            mb,
            f"Flank{i}",
            [
                _clamp_cell(cx + px_perp * flank_off * 0.6, cy + py_perp * flank_off * 0.6),
                _clamp_cell(sx + ux * dist * 0.58 + px_perp * flank_off, sy + uy * dist * 0.58 + py_perp * flank_off),
                _clamp_cell(sx + ux * dist * 0.22 + px_perp * flank_off * 0.72, sy + uy * dist * 0.22 + py_perp * flank_off * 0.72),
                _clamp_cell(sx + px_perp * 18.0, sy + py_perp * 18.0),
            ],
        )

        # Backdoor<N>: sweeping right/counter-clockwise arc toward rear
        back_off = min(pw, ph) * 0.30
        _add_approach_chain(
            mb,
            f"Backdoor{i}",
            [
                _clamp_cell(cx - px_perp * back_off * 0.6, cy - py_perp * back_off * 0.6),
                _clamp_cell(sx + ux * dist * 0.55 - px_perp * back_off, sy + uy * dist * 0.55 - px_perp * back_off),
                _clamp_cell(sx - ux * 8.0 - px_perp * back_off * 0.62, sy - uy * 8.0 - py_perp * back_off * 0.62),
                _clamp_cell(sx - px_perp * 18.0, sy - py_perp * 18.0),
            ],
        )

    # InitialCameraPosition
    if cam_pos_cell is None:
        cam_wx, cam_wy = _p2w(cx, cy)
    else:
        cam_wx, cam_wy = _p2w(cam_pos_cell[0], cam_pos_cell[1])
    mb.add_waypoint("InitialCameraPosition", cam_wx, cam_wy, 0.0)
    wp_cache["InitialCameraPosition"] = (cam_wx, cam_wy, 0.0)

    return wp_cache, supply_positions


def _set_lighting(
    mb: MapBuilder,
    time_of_day: int,
    ambient: Tuple[float, float, float],
    diffuse: Tuple[float, float, float],
    sun_dir: Tuple[float, float, float],
    shadow_color: int = 0x70000020,
) -> None:
    mb.time_of_day = time_of_day
    mb.shadow_color = shadow_color
    sun = GlobalLightSpec(ambient=ambient, diffuse=diffuse, light_pos=sun_dir)
    fill = GlobalLightSpec(
        ambient=(ambient[0] * 0.15, ambient[1] * 0.15, ambient[2] * 0.2),
        diffuse=(diffuse[0] * 0.18, diffuse[1] * 0.18, diffuse[2] * 0.22),
        light_pos=(-sun_dir[0], -sun_dir[1], -0.6),
    )
    zero = GlobalLightSpec(ambient=(0.0, 0.0, 0.0), diffuse=(0.0, 0.0, 0.0), light_pos=(0.0, 0.0, -1.0))
    mb.terrain_lighting = [[sun, fill, zero] for _ in range(4)]
    mb.object_lighting = [[sun, fill, zero] for _ in range(4)]


def _render_radar_preview(
    mb: MapBuilder,
    palette_by_class: Dict[str, Tuple[int, int, int]],
    start_cells: Sequence[Tuple[float, float]],
    supply_positions: Sequence[Tuple[float, float, float]],
    tech_positions: Sequence[Tuple[float, float, float]],
    *,
    water_rect_cells: Optional[Tuple[float, float, float, float]] = None,
    size: int = 128,
) -> ImageRGBA:
    """Render a crisp 128x128 elevation-shaded biome radar preview TGA."""
    # Map tile_index -> base RGB from terrain class
    tile_rgb: Dict[int, Tuple[int, int, int]] = {}
    for tc in mb.terrain_classes:
        rgb = palette_by_class.get(tc.name, (128, 128, 128))
        for t in range(tc.first_tile, tc.first_tile + tc.num_tiles):
            tile_rgb[t] = rgb

    img = ImageRGBA.new(size, size, (24, 24, 24, 255))
    b = mb.border

    for py in range(size):
        # Playable cell coordinates (top of preview = high Y / north)
        cell_y = (size - 1 - py) * mb.playable_h / size
        gy = max(0, min(mb.height - 1, int(cell_y) + b))
        gy_n = max(0, gy - 1)
        gy_s = min(mb.height - 1, gy + 1)
        for px in range(size):
            cell_x = px * mb.playable_w / size
            gx = max(0, min(mb.width - 1, int(cell_x) + b))
            gx_w = max(0, gx - 1)
            gx_e = min(mb.width - 1, gx + 1)

            idx = gy * mb.width + gx
            t_idx = mb.tile_indices[idx]
            br, bg, bb = tile_rgb.get(t_idx, (128, 128, 128))

            # Simple NW directional hillshading
            h = mb.heights[idx]
            slope_x = mb.heights[gy * mb.width + gx_e] - mb.heights[gy * mb.width + gx_w]
            slope_y = mb.heights[gy_s * mb.width + gx] - mb.heights[gy_n * mb.width + gx]
            shade = 0.78 + (h / 255.0) * 0.28 + (-slope_x + slope_y) * 0.022
            shade = max(0.45, min(1.32, shade))

            r = _clamp_int(br * shade)
            g = _clamp_int(bg * shade)
            bl = _clamp_int(bb * shade)

            if water_rect_cells is not None:
                wx0, wy0, wx1, wy1 = water_rect_cells
                if wx0 <= cell_x <= wx1 and wy0 <= cell_y <= wy1:
                    # Blend shallow river tint over ford
                    depth = 1.0 - max(0.0, (h - 24.0) / 28.0)
                    if depth > 0.15:
                        alpha = min(0.78, depth * 0.85)
                        r = _clamp_int(r * (1.0 - alpha) + 42 * alpha)
                        g = _clamp_int(g * (1.0 - alpha) + 118 * alpha)
                        bl = _clamp_int(bl * (1.0 - alpha) + 178 * alpha)

            img.set_pixel(px, py, (r, g, bl, 255))

    def _to_px(cell_x: float, cell_y: float) -> Tuple[int, int]:
        ix = max(0, min(size - 1, int(round(cell_x * (size - 1) / mb.playable_w))))
        iy = max(0, min(size - 1, int(round((mb.playable_h - cell_y) * (size - 1) / mb.playable_h))))
        return ix, iy

    def _draw_diamond(cx: int, cy: int, rad: int, color: Tuple[int, int, int, int]) -> None:
        for dy in range(-rad, rad + 1):
            for dx in range(-rad, rad + 1):
                if abs(dx) + abs(dy) <= rad:
                    img.set_pixel(cx + dx, cy + dy, color)

    def _draw_square(cx: int, cy: int, rad: int, color: Tuple[int, int, int, int]) -> None:
        for dy in range(-rad, rad + 1):
            for dx in range(-rad, rad + 1):
                img.set_pixel(cx + dx, cy + dy, color)

    # Supply markers (cyan)
    for wx, wy, _ in supply_positions:
        ix, iy = _to_px(wx / MAP_XY_FACTOR, wy / MAP_XY_FACTOR)
        _draw_square(ix, iy, 2, (40, 210, 235, 255))

    # Tech building markers (amber)
    for wx, wy, _ in tech_positions:
        ix, iy = _to_px(wx / MAP_XY_FACTOR, wy / MAP_XY_FACTOR)
        _draw_square(ix, iy, 2, (245, 175, 45, 255))

    # Player start markers (distinct white-rimmed team dots)
    team_colors = [
        (70, 155, 255, 255),
        (235, 68, 62, 255),
        (240, 195, 50, 255),
        (65, 210, 95, 255),
        (215, 95, 230, 255),
        (60, 220, 200, 255),
    ]
    for i, (sx, sy) in enumerate(start_cells):
        ix, iy = _to_px(sx, sy)
        _draw_diamond(ix, iy, 4, (245, 245, 245, 255))
        _draw_diamond(ix, iy, 2, team_colors[i % len(team_colors)])

    return img


def _scatter_props(
    mb: MapBuilder,
    obj_name: str,
    centers: Sequence[Tuple[float, float, int, float]],
    seed: int = 1,
) -> None:
    """Scatter clusters of decorative props around (cell_x, cell_y, count, spread)."""
    _assert_object(obj_name)
    for idx, (cx, cy, count, spread) in enumerate(centers):
        for j in range(count):
            ang = _hash_noise(idx, j, seed) * math.tau
            rad = (0.25 + 0.75 * _hash_noise(j, idx, seed + 7)) * spread
            px = max(6.0, min(mb.playable_w - 6.0, cx + math.cos(ang) * rad))
            py = max(6.0, min(mb.playable_h - 6.0, cy + math.sin(ang) * rad))
            wx, wy = _p2w(px, py)
            mb.add_object(obj_name, wx, wy, 0.0, angle=_hash_noise(idx + j, j, seed + 19) * math.tau)


def _ensure_flat_start_plateaus(mb: MapBuilder, start_cells: Sequence[Tuple[float, float]], height: int) -> None:
    """Re-verify exact zero height variation around every Player_N_Start (radius 26)."""
    b = mb.border
    for sx, sy in start_cells:
        mb.flatten_circle(sx + b, sy + b, START_PLATEAU_RADIUS, height, feather=0.0)


# ---------------------------------------------------------------------------
# Map 1: Dustbowl_Valley (2P Desert, 160x160)
# ---------------------------------------------------------------------------

def build_dustbowl_valley() -> Tuple[MapBuilder, ImageRGBA, Dict[str, object]]:
    pw, ph = 160, 160
    mb = MapBuilder("Dustbowl_Valley", pw, ph, BORDER)
    mb.set_world_info(weather="NORMAL", map_name="Dustbowl Valley")
    mb.add_standard_skirmish_sides(include_subfactions=False)
    _set_lighting(mb, 2, (0.44, 0.40, 0.34), (0.95, 0.86, 0.68), (-0.55, 0.42, -0.72), 0x70181208)

    tc_sand = mb.add_terrain_class(_assert_terrain("DesertSand_01"), width_tiles=4)
    tc_rock = mb.add_terrain_class(_assert_terrain("DesertRock_01"), width_tiles=4)
    tc_dirt = mb.add_terrain_class(_assert_terrain("Dirt_01"), width_tiles=4)

    base_h = 48
    cx, cy = pw * 0.5, ph * 0.5
    for gy in range(mb.height):
        for gx in range(mb.width):
            px, py = gx - BORDER, gy - BORDER
            # Symmetrical golden sand valley framed by rocky plateau ridges
            dist_edge = min(px, py, pw - px, ph - py)
            ridge_outer = max(0.0, (14.0 - dist_edge) * 2.6)
            # Central twin chokepoint canyon mesas
            d_m1 = math.hypot(px - (cx - 26), py - (cy + 14))
            d_m2 = math.hypot(px - (cx + 26), py - (cy - 14))
            mesa = 0.0
            if d_m1 < 18.0:
                mesa = max(mesa, min(32.0, (18.0 - d_m1) * 3.2))
            if d_m2 < 18.0:
                mesa = max(mesa, min(32.0, (18.0 - d_m2) * 3.2))
            noise = _fbm(px, py, seed=11) * 5.0
            h = _clamp_int(base_h + ridge_outer + mesa + noise)
            mb.set_height(gx, gy, h)
            if h >= base_h + 18:
                mb.set_tile(gx, gy, _tile_for(tc_rock.first_tile, gx, gy))
            elif abs(px - cx) < 12 or abs(py - cy) < 10:
                mb.set_tile(gx, gy, _tile_for(tc_dirt.first_tile, gx, gy))
            else:
                mb.set_tile(gx, gy, _tile_for(tc_sand.first_tile, gx, gy))

    # Central oasis/ridge flat pad
    mb.flatten_circle(cx + BORDER, cy + BORDER, 16.0, base_h, feather=8.0)

    starts = [(30.0, 30.0), (130.0, 130.0)]
    wp_cache, supply_pos = _setup_bases_and_paths(mb, starts, base_h)

    # Expansion supply docks + tech oil derricks
    exp_supplies = [(32.0, 124.0), (128.0, 36.0)]
    for sx, sy in exp_supplies:
        mb.flatten_circle(sx + BORDER, sy + BORDER, 14.0, base_h, feather=6.0)
        wx, wy = _p2w(sx, sy)
        mb.add_object(_assert_object("SupplyDock"), wx, wy, 0.0)
        supply_pos.append((wx, wy, 0.0))

    tech_cells = [(cx - 10.0, cy - 10.0), (cx + 10.0, cy + 10.0), (26.0, 82.0), (134.0, 78.0)]
    tech_pos: List[Tuple[float, float, float]] = []
    for tx, ty in tech_cells:
        mb.flatten_circle(tx + BORDER, ty + BORDER, 10.0, base_h, feather=4.0)
        wx, wy = _p2w(tx, ty)
        mb.add_object(_assert_object("TechOilDerrick"), wx, wy, 0.0)
        tech_pos.append((wx, wy, 0.0))

    _scatter_props(mb, "RockBoulder01", [(cx - 26, cy + 14, 5, 9), (cx + 26, cy - 14, 5, 9), (60, 26, 4, 8), (100, 134, 4, 8)], seed=21)
    _scatter_props(mb, "TreePalm01", [(cx, cy, 4, 12), (32, 124, 3, 12), (128, 36, 3, 12)], seed=22)

    _ensure_flat_start_plateaus(mb, starts, base_h)

    palette = {"DesertSand_01": (206, 174, 114), "DesertRock_01": (136, 108, 78), "Dirt_01": (166, 134, 92)}
    preview = _render_radar_preview(mb, palette, starts, supply_pos, tech_pos)
    meta = {
        "num_players": 2,
        "is_multiplayer": True,
        "waypoints": wp_cache,
        "supply_positions": supply_pos,
        "tech_positions": tech_pos,
    }
    return mb, preview, meta


# ---------------------------------------------------------------------------
# Map 2: Emerald_Crossing (2P Temperate, 160x160, shallow river/ford)
# ---------------------------------------------------------------------------

def build_emerald_crossing() -> Tuple[MapBuilder, ImageRGBA, Dict[str, object]]:
    pw, ph = 160, 160
    mb = MapBuilder("Emerald_Crossing", pw, ph, BORDER)
    mb.set_world_info(weather="NORMAL", map_name="Emerald Crossing")
    mb.add_standard_skirmish_sides(include_subfactions=False)
    _set_lighting(mb, 2, (0.38, 0.42, 0.40), (0.86, 0.86, 0.78), (-0.52, 0.48, -0.71), 0x70101810)

    tc_grass = mb.add_terrain_class(_assert_terrain("Grass_01"), width_tiles=4)
    tc_dirt = mb.add_terrain_class(_assert_terrain("Dirt_01"), width_tiles=4)
    tc_rock = mb.add_terrain_class(_assert_terrain("DesertRock_01"), width_tiles=4)

    base_h = 46
    cx, cy = pw * 0.5, ph * 0.5
    river_y0, river_y1 = 70.0, 90.0

    for gy in range(mb.height):
        for gx in range(mb.width):
            px, py = gx - BORDER, gy - BORDER
            noise = _fbm(px, py, seed=31) * 7.0
            h = base_h + noise
            # Riverbed running horizontally across map with 3 shallow crossing fords
            river_curve = math.sin(px * 0.04) * 4.5
            dy_river = abs(py - (cy + river_curve))
            is_ford = abs(px - cx) < 12 or abs(px - 34) < 10 or abs(px - 126) < 10
            if dy_river < 11.0:
                dip = (11.0 - dy_river) * (1.1 if is_ford else 2.2)
                h = base_h - dip
            # Soft rolling outer hills
            dist_edge = min(px, py, pw - px, ph - py)
            if dist_edge < 12.0:
                h += (12.0 - dist_edge) * 1.8

            hi = _clamp_int(h)
            mb.set_height(gx, gy, hi)
            if hi >= base_h + 16:
                mb.set_tile(gx, gy, _tile_for(tc_rock.first_tile, gx, gy))
            elif dy_river < 14.0 or (is_ford and dy_river < 18.0):
                mb.set_tile(gx, gy, _tile_for(tc_dirt.first_tile, gx, gy))
            else:
                mb.set_tile(gx, gy, _tile_for(tc_grass.first_tile, gx, gy))

    # River water PolygonTrigger (is_water=True)
    wx0, wy0 = _p2w(0, river_y0)
    wx1, wy1 = _p2w(pw, river_y1)
    water_z = int(round((base_h - 8) * MAP_HEIGHT_SCALE))
    mb.add_polygon_trigger(
        "WaterArea_River",
        [(int(wx0), int(wy0), water_z), (int(wx1), int(wy0), water_z), (int(wx1), int(wy1), water_z), (int(wx0), int(wy1), water_z)],
        layer_name="",
        is_water=True,
    )

    starts = [(32.0, 32.0), (128.0, 128.0)]
    wp_cache, supply_pos = _setup_bases_and_paths(mb, starts, base_h)

    # Secondary expansion docks on opposite banks
    exp_supplies = [(126.0, 34.0), (34.0, 126.0)]
    for sx, sy in exp_supplies:
        mb.flatten_circle(sx + BORDER, sy + BORDER, 14.0, base_h, feather=6.0)
        wx, wy = _p2w(sx, sy)
        mb.add_object(_assert_object("SupplyDock"), wx, wy, 0.0)
        supply_pos.append((wx, wy, 0.0))

    tech_pos: List[Tuple[float, float, float]] = []
    # Contested tech hospital & oil derricks
    for name, tx, ty in [
        ("TechHospital", 80.0, 46.0),
        ("TechHospital", 80.0, 114.0),
        ("TechOilDerrick", 20.0, 50.0),
        ("TechOilDerrick", 140.0, 110.0),
    ]:
        mb.flatten_circle(tx + BORDER, ty + BORDER, 10.0, base_h, feather=4.0)
        wx, wy = _p2w(tx, ty)
        mb.add_object(_assert_object(name), wx, wy, 0.0)
        tech_pos.append((wx, wy, 0.0))

    _scatter_props(mb, "TreeOak01", [(56, 42, 6, 12), (104, 118, 6, 12), (56, 118, 5, 10), (104, 42, 5, 10)], seed=35)
    _scatter_props(mb, "TreePine01", [(16, 110, 5, 10), (144, 50, 5, 10)], seed=36)
    _scatter_props(mb, "RockBoulder01", [(58, 72, 3, 6), (102, 88, 3, 6)], seed=37)

    _ensure_flat_start_plateaus(mb, starts, base_h)

    palette = {"Grass_01": (74, 134, 62), "Dirt_01": (146, 118, 82), "DesertRock_01": (122, 114, 104)}
    preview = _render_radar_preview(mb, palette, starts, supply_pos, tech_pos, water_rect_cells=(0, river_y0, pw, river_y1))
    meta = {
        "num_players": 2,
        "is_multiplayer": True,
        "waypoints": wp_cache,
        "supply_positions": supply_pos,
        "tech_positions": tech_pos,
    }
    return mb, preview, meta


# ---------------------------------------------------------------------------
# Map 3: Frostline_Ridge (4P Snow, 200x200, weather SNOW)
# ---------------------------------------------------------------------------

def build_frostline_ridge() -> Tuple[MapBuilder, ImageRGBA, Dict[str, object]]:
    pw, ph = 200, 200
    mb = MapBuilder("Frostline_Ridge", pw, ph, BORDER)
    mb.set_world_info(weather="SNOW", map_name="Frostline Ridge")
    mb.add_standard_skirmish_sides(include_subfactions=False)
    _set_lighting(mb, 2, (0.46, 0.50, 0.56), (0.82, 0.88, 0.96), (-0.45, 0.50, -0.74), 0x68101828)

    tc_snow = mb.add_terrain_class(_assert_terrain("Snow_01"), width_tiles=4)
    tc_rock = mb.add_terrain_class(_assert_terrain("DesertRock_01"), width_tiles=4)
    tc_dirt = mb.add_terrain_class(_assert_terrain("Dirt_01"), width_tiles=4)

    plateau_h = 68
    basin_h = 44
    cx, cy = pw * 0.5, ph * 0.5

    for gy in range(mb.height):
        for gx in range(mb.width):
            px, py = gx - BORDER, gy - BORDER
            dist_c = math.hypot(px - cx, py - cy)
            # Corner alpine plateau ring descending smoothly to a central basin
            if dist_c < 46.0:
                h = basin_h + _fbm(px, py, seed=41) * 3.0
            elif dist_c < 72.0:
                t = (dist_c - 46.0) / 26.0
                h = basin_h * (1.0 - t) + plateau_h * t + _fbm(px, py, seed=42) * 5.0
            else:
                h = plateau_h + _fbm(px, py, seed=43) * 6.0

            # Outer mountain rim
            dist_edge = min(px, py, pw - px, ph - py)
            if dist_edge < 10.0:
                h += (10.0 - dist_edge) * 2.8

            hi = _clamp_int(h)
            mb.set_height(gx, gy, hi)
            if hi >= plateau_h + 12:
                mb.set_tile(gx, gy, _tile_for(tc_rock.first_tile, gx, gy))
            elif dist_c < 44.0 and (abs(px - cx) < 10 or abs(py - cy) < 10):
                mb.set_tile(gx, gy, _tile_for(tc_dirt.first_tile, gx, gy))
            else:
                mb.set_tile(gx, gy, _tile_for(tc_snow.first_tile, gx, gy))

    starts = [(36.0, 36.0), (164.0, 36.0), (164.0, 164.0), (36.0, 164.0)]
    wp_cache, supply_pos = _setup_bases_and_paths(mb, starts, plateau_h)

    # Central high-value basin supply docks
    mb.flatten_circle(cx + BORDER, cy + BORDER, 24.0, basin_h, feather=8.0)
    for sx, sy in [(cx - 20.0, cy), (cx + 20.0, cy)]:
        wx, wy = _p2w(sx, sy)
        mb.add_object(_assert_object("SupplyDock"), wx, wy, 0.0)
        supply_pos.append((wx, wy, 0.0))

    tech_pos: List[Tuple[float, float, float]] = []
    for name, tx, ty in [
        ("TechOilDerrick", cx, cy - 22.0),
        ("TechOilDerrick", cx, cy + 22.0),
        ("TechHospital", 100.0, 26.0),
        ("TechHospital", 100.0, 174.0),
    ]:
        mb.flatten_circle(tx + BORDER, ty + BORDER, 10.0, basin_h if abs(ty - cy) < 40 else plateau_h, feather=4.0)
        wx, wy = _p2w(tx, ty)
        mb.add_object(_assert_object(name), wx, wy, 0.0)
        tech_pos.append((wx, wy, 0.0))

    _scatter_props(mb, "TreePine01", [(72, 46, 6, 10), (128, 46, 6, 10), (72, 154, 6, 10), (128, 154, 6, 10), (42, 100, 5, 10), (158, 100, 5, 10)], seed=48)
    _scatter_props(mb, "RockBoulder01", [(cx - 34, cy - 34, 4, 8), (cx + 34, cy - 34, 4, 8), (cx + 34, cy + 34, 4, 8), (cx - 34, cy + 34, 4, 8)], seed=49)

    _ensure_flat_start_plateaus(mb, starts, plateau_h)

    palette = {"Snow_01": (212, 224, 236), "DesertRock_01": (118, 126, 138), "Dirt_01": (132, 126, 118)}
    preview = _render_radar_preview(mb, palette, starts, supply_pos, tech_pos)
    meta = {
        "num_players": 4,
        "is_multiplayer": True,
        "waypoints": wp_cache,
        "supply_positions": supply_pos,
        "tech_positions": tech_pos,
    }
    return mb, preview, meta


# ---------------------------------------------------------------------------
# Map 4: Iron_Metropolis (4P Urban, 200x200)
# ---------------------------------------------------------------------------

def build_iron_metropolis() -> Tuple[MapBuilder, ImageRGBA, Dict[str, object]]:
    pw, ph = 200, 200
    mb = MapBuilder("Iron_Metropolis", pw, ph, BORDER)
    mb.set_world_info(weather="NORMAL", map_name="Iron Metropolis")
    mb.add_standard_skirmish_sides(include_subfactions=False)
    _set_lighting(mb, 2, (0.40, 0.40, 0.44), (0.84, 0.80, 0.74), (-0.58, 0.40, -0.71), 0x74101018)

    tc_asphalt = mb.add_terrain_class(_assert_terrain("UrbanAsphalt_01"), width_tiles=4)
    tc_dirt = mb.add_terrain_class(_assert_terrain("Dirt_01"), width_tiles=4)
    tc_grass = mb.add_terrain_class(_assert_terrain("Grass_01"), width_tiles=4)

    base_h = 40
    cx, cy = pw * 0.5, ph * 0.5

    for gy in range(mb.height):
        for gx in range(mb.width):
            px, py = gx - BORDER, gy - BORDER
            mb.set_height(gx, gy, base_h)
            # Clean urban asphalt grid avenues & central plaza park
            in_avenue = (px % 40 < 10) or (py % 40 < 10)
            in_center_park = abs(px - cx) < 18 and abs(py - cy) < 18
            if in_center_park:
                mb.set_tile(gx, gy, _tile_for(tc_grass.first_tile, gx, gy))
            elif in_avenue:
                mb.set_tile(gx, gy, _tile_for(tc_asphalt.first_tile, gx, gy))
            else:
                mb.set_tile(gx, gy, _tile_for(tc_dirt.first_tile, gx, gy))

    starts = [(34.0, 34.0), (166.0, 34.0), (166.0, 166.0), (34.0, 166.0)]
    wp_cache, supply_pos = _setup_bases_and_paths(mb, starts, base_h)

    # Garrisonable CivilianBuilding01..03 city blocks flanking avenues
    civ_names = ["CivilianBuilding01", "CivilianBuilding02", "CivilianBuilding03"]
    block_coords = [
        (72, 72), (128, 72), (72, 128), (128, 128),
        (100, 56), (100, 144), (56, 100), (144, 100),
        (76, 30), (124, 30), (76, 170), (124, 170),
        (30, 76), (30, 124), (170, 76), (170, 124),
    ]
    for idx, (bx, by) in enumerate(block_coords):
        bname = _assert_object(civ_names[idx % len(civ_names)])
        wx, wy = _p2w(bx, by)
        mb.add_object(bname, wx, wy, 0.0, angle=(idx % 4) * (math.pi * 0.5))

    # Contested central supply docks & tech artillery platforms
    for sx, sy in [(cx, 66.0), (cx, 134.0)]:
        wx, wy = _p2w(sx, sy)
        mb.add_object(_assert_object("SupplyDock"), wx, wy, 0.0)
        supply_pos.append((wx, wy, 0.0))

    tech_pos: List[Tuple[float, float, float]] = []
    for name, tx, ty in [
        ("TechArtilleryPlatform", 88.0, 100.0),
        ("TechArtilleryPlatform", 112.0, 100.0),
        ("TechOilDerrick", 100.0, 16.0),
        ("TechOilDerrick", 100.0, 184.0),
    ]:
        wx, wy = _p2w(tx, ty)
        mb.add_object(_assert_object(name), wx, wy, 0.0)
        tech_pos.append((wx, wy, 0.0))

    _scatter_props(mb, "TreeOak01", [(cx, cy, 6, 12)], seed=55)
    _ensure_flat_start_plateaus(mb, starts, base_h)

    palette = {"UrbanAsphalt_01": (96, 100, 106), "Dirt_01": (136, 126, 110), "Grass_01": (78, 124, 68)}
    preview = _render_radar_preview(mb, palette, starts, supply_pos, tech_pos)
    meta = {
        "num_players": 4,
        "is_multiplayer": True,
        "waypoints": wp_cache,
        "supply_positions": supply_pos,
        "tech_positions": tech_pos,
    }
    return mb, preview, meta


# ---------------------------------------------------------------------------
# Map 5: Six_Peaks_Basin (6P Desert, 240x240)
# ---------------------------------------------------------------------------

def build_six_peaks_basin() -> Tuple[MapBuilder, ImageRGBA, Dict[str, object]]:
    pw, ph = 240, 240
    mb = MapBuilder("Six_Peaks_Basin", pw, ph, BORDER)
    mb.set_world_info(weather="NORMAL", map_name="Six Peaks Basin")
    mb.add_standard_skirmish_sides(include_subfactions=False)
    _set_lighting(mb, 2, (0.45, 0.39, 0.32), (0.94, 0.84, 0.66), (-0.54, 0.45, -0.71), 0x701A1008)

    tc_sand = mb.add_terrain_class(_assert_terrain("DesertSand_01"), width_tiles=4)
    tc_rock = mb.add_terrain_class(_assert_terrain("DesertRock_01"), width_tiles=4)
    tc_dirt = mb.add_terrain_class(_assert_terrain("Dirt_01"), width_tiles=4)

    base_h = 46
    cx, cy = pw * 0.5, ph * 0.5
    ring_r = 84.0

    # 6 symmetrical mountain peaks placed between player sectors
    peak_centers = [
        (cx + math.cos(math.radians(a)) * 62.0, cy + math.sin(math.radians(a)) * 62.0)
        for a in range(30, 390, 60)
    ]

    for gy in range(mb.height):
        for gx in range(mb.width):
            px, py = gx - BORDER, gy - BORDER
            dist_c = math.hypot(px - cx, py - cy)
            # Outer ring rim rising behind bases
            rim = max(0.0, (dist_c - 102.0) * 1.9)
            # 6 dramatic dividing peaks
            peak_h = 0.0
            for pkx, pky in peak_centers:
                dp = math.hypot(px - pkx, py - pky)
                if dp < 17.0:
                    peak_h = max(peak_h, (17.0 - dp) * 2.9)
            h = _clamp_int(base_h + rim + peak_h + _fbm(px, py, seed=61) * 4.5)
            mb.set_height(gx, gy, h)
            if h >= base_h + 18:
                mb.set_tile(gx, gy, _tile_for(tc_rock.first_tile, gx, gy))
            elif dist_c < 38.0:
                mb.set_tile(gx, gy, _tile_for(tc_dirt.first_tile, gx, gy))
            else:
                mb.set_tile(gx, gy, _tile_for(tc_sand.first_tile, gx, gy))

    starts = [
        (cx + math.cos(math.radians(a)) * ring_r, cy + math.sin(math.radians(a)) * ring_r)
        for a in range(0, 360, 60)
    ]
    wp_cache, supply_pos = _setup_bases_and_paths(mb, starts, base_h, plateau_radius=27.0)

    # Central high-value expansion docks & tech buildings
    mb.flatten_circle(cx + BORDER, cy + BORDER, 28.0, base_h, feather=10.0)
    for a in (0, 120, 240):
        sx = cx + math.cos(math.radians(a)) * 20.0
        sy = cy + math.sin(math.radians(a)) * 20.0
        wx, wy = _p2w(sx, sy)
        mb.add_object(_assert_object("SupplyDock"), wx, wy, 0.0)
        supply_pos.append((wx, wy, 0.0))

    tech_pos: List[Tuple[float, float, float]] = []
    for idx, a in enumerate((60, 180, 300)):
        tx = cx + math.cos(math.radians(a)) * 22.0
        ty = cy + math.sin(math.radians(a)) * 22.0
        tname = "TechOilDerrick" if idx < 2 else "TechArtilleryPlatform"
        wx, wy = _p2w(tx, ty)
        mb.add_object(_assert_object(tname), wx, wy, 0.0)
        tech_pos.append((wx, wy, 0.0))

    _scatter_props(mb, "RockBoulder01", [(pkx, pky, 4, 9) for pkx, pky in peak_centers], seed=66)
    _scatter_props(mb, "TreePalm01", [(cx, cy, 6, 14)], seed=67)

    _ensure_flat_start_plateaus(mb, starts, base_h)

    palette = {"DesertSand_01": (204, 170, 110), "DesertRock_01": (132, 102, 74), "Dirt_01": (162, 128, 86)}
    preview = _render_radar_preview(mb, palette, starts, supply_pos, tech_pos)
    meta = {
        "num_players": 6,
        "is_multiplayer": True,
        "waypoints": wp_cache,
        "supply_positions": supply_pos,
        "tech_positions": tech_pos,
    }
    return mb, preview, meta


# ---------------------------------------------------------------------------
# Map 6: ShellMapLiberatedCommander (Scenic 3D Main Menu diorama, 120x120)
# ---------------------------------------------------------------------------

def build_shell_map_liberatedcommander() -> Tuple[MapBuilder, ImageRGBA, Dict[str, object]]:
    pw, ph = 120, 120
    mb = MapBuilder("ShellMapLiberatedCommander", pw, ph, BORDER)
    mb.set_world_info(weather="NORMAL", map_name="LiberatedCommander")
    mb.add_standard_skirmish_sides(include_subfactions=False)

    # Dramatic golden-hour dusk lighting for main menu showcase
    _set_lighting(
        mb,
        3,  # EVENING
        ambient=(0.30, 0.27, 0.36),
        diffuse=(0.98, 0.64, 0.38),
        sun_dir=(-0.72, 0.32, -0.58),
        shadow_color=0x82141024,
    )

    tc_sand = mb.add_terrain_class(_assert_terrain("DesertSand_01"), width_tiles=4)
    tc_rock = mb.add_terrain_class(_assert_terrain("DesertRock_01"), width_tiles=4)
    tc_asphalt = mb.add_terrain_class(_assert_terrain("UrbanAsphalt_01"), width_tiles=4)

    base_h = 44
    cx, cy = pw * 0.5, ph * 0.5

    for gy in range(mb.height):
        for gx in range(mb.width):
            px, py = gx - BORDER, gy - BORDER
            # Shallow valley corridor between two dramatic side canyon walls
            wall_y = max(0.0, abs(py - cy) - 24.0)
            ridge = max(0.0, wall_y * 1.45)
            h = _clamp_int(base_h + ridge + _fbm(px, py, seed=77) * 3.5)
            mb.set_height(gx, gy, h)
            if h >= base_h + 16:
                mb.set_tile(gx, gy, _tile_for(tc_rock.first_tile, gx, gy))
            elif abs(py - cy) < 8:
                mb.set_tile(gx, gy, _tile_for(tc_asphalt.first_tile, gx, gy))
            else:
                mb.set_tile(gx, gy, _tile_for(tc_sand.first_tile, gx, gy))

    starts = [(28.0, 60.0), (92.0, 60.0)]
    wp_cache, supply_pos = _setup_bases_and_paths(
        mb,
        starts,
        base_h,
        plateau_radius=26.0,
        supply_offset=21.0,
        cam_pos_cell=(cx, cy),
    )

    # Coalition forward base (west side)
    coa_owner = "teamSkirmishAmerica"
    coa_scene = [
        ("CoalitionCommandHQ", 26.0, 60.0, 0.0),
        ("CoalitionFusionGen", 20.0, 48.0, 0.0),
        ("CoalitionBarracks", 32.0, 46.0, 0.0),
        ("CoalitionArmorFoundry", 30.0, 74.0, 0.0),
        ("CoalitionSAMBattery", 42.0, 52.0, 0.0),
        ("CoalitionSAMBattery", 42.0, 68.0, 0.0),
        ("CoalitionMBT", 48.0, 56.0, 0.0),
        ("CoalitionMBT", 49.0, 64.0, 0.0),
        ("CoalitionDualTank", 53.0, 60.0, 0.0),
        ("CoalitionReconBuggy", 50.0, 49.0, 0.15),
        ("CoalitionAssaultTrooper", 45.0, 58.0, 0.0),
        ("CoalitionAssaultTrooper", 45.0, 62.0, 0.0),
        ("CoalitionGunship", 44.0, 60.0, 0.0),
    ]
    for oname, ox, oy, oang in coa_scene:
        wx, wy = _p2w(ox, oy)
        mb.add_object(_assert_object(oname), wx, wy, 0.0, angle=oang, owner=coa_owner)

    # Syndicate armored column (east side facing west across valley)
    syn_owner = "teamSkirmishChina"
    syn_scene = [
        ("SyndicateCommandCitadel", 94.0, 60.0, math.pi),
        ("SyndicateReactorCore", 99.0, 48.0, math.pi),
        ("SyndicateVehiclePlant", 90.0, 74.0, math.pi),
        ("SyndicateAutocannonTurret", 78.0, 52.0, math.pi),
        ("SyndicateAutocannonTurret", 78.0, 68.0, math.pi),
        ("SyndicateMammoth", 68.0, 60.0, math.pi),
        ("SyndicateMBT", 73.0, 55.0, math.pi),
        ("SyndicateMBT", 73.0, 65.0, math.pi),
        ("SyndicateFlameTank", 70.0, 69.0, math.pi + 0.1),
        ("SyndicateHowitzer", 82.0, 60.0, math.pi),
        ("SyndicateShockTrooper", 75.0, 58.0, math.pi),
        ("SyndicateShockTrooper", 75.0, 62.0, math.pi),
    ]
    for oname, ox, oy, oang in syn_scene:
        wx, wy = _p2w(ox, oy)
        mb.add_object(_assert_object(oname), wx, wy, 0.0, angle=oang, owner=syn_owner)

    # Scenic framing landmarks & props
    tech_pos: List[Tuple[float, float, float]] = []
    for tname, tx, ty in [("TechHospital", 60.0, 40.0), ("TechArtilleryPlatform", 60.0, 80.0)]:
        wx, wy = _p2w(tx, ty)
        mb.add_object(_assert_object(tname), wx, wy, 0.0)
        tech_pos.append((wx, wy, 0.0))
    for bx, by in [(54.0, 44.0), (66.0, 76.0)]:
        wx, wy = _p2w(bx, by)
        mb.add_object(_assert_object("LiberatedCommanderBeacon"), wx, wy, 0.0)
    mb.add_object(_assert_object("CivilianBuilding01"), *_p2w(59.0, 46.0), 0.0, angle=0.3)
    mb.add_object(_assert_object("CivilianBuilding02"), *_p2w(56.0, 74.0), 0.0, angle=-0.2)

    _scatter_props(mb, "RockBoulder01", [(40, 26, 5, 10), (80, 26, 5, 10), (40, 94, 5, 10), (80, 94, 5, 10)], seed=78)
    _scatter_props(mb, "TreePalm01", [(53, 52, 2, 4), (66, 70, 2, 4)], seed=79)

    _ensure_flat_start_plateaus(mb, starts, base_h)

    palette = {"DesertSand_01": (196, 146, 98), "DesertRock_01": (118, 86, 68), "UrbanAsphalt_01": (88, 86, 96)}
    preview = _render_radar_preview(mb, palette, starts, supply_pos, tech_pos)
    meta = {
        "num_players": 2,
        "is_multiplayer": False,
        "waypoints": wp_cache,
        "supply_positions": supply_pos,
        "tech_positions": tech_pos,
    }
    return mb, preview, meta


CAMPAIGN_MAP_SPECS = [
    # (new map name, world display name, player faction, enemy faction, base builder)
    ("Campaign_USA", "Campaign: Allied Liberation", "America", "China", "build_dustbowl_valley"),
    ("Campaign_China", "Campaign: Syndicate Advance", "China", "GLA", "build_emerald_crossing"),
    ("Campaign_GLA", "Campaign: Insurgent Storm", "GLA", "America", "build_six_peaks_basin"),
]


def _sp_side_def(name: str, display: str, faction: str, is_human: bool, color: int) -> Dict[str, object]:
    return {
        "playerName": name,
        "playerIsHuman": is_human,
        "playerDisplayName": display,
        "playerFaction": faction,
        "playerAllies": "",
        "playerEnemies": "",
        "playerColor": color,
    }


def _convert_to_campaign_map(
    mb: MapBuilder,
    preview: ImageRGBA,
    meta: Dict[str, object],
    new_name: str,
    world_name: str,
    player_side: str,
    enemy_side: str,
) -> Tuple[MapBuilder, ImageRGBA, Dict[str, object]]:
    """Turn a skirmish MapBuilder into a dedicated single-player campaign map."""
    mb.name = new_name
    mb.world_dict["mapName"] = world_name

    # Keep only neutral and civilian sides/teams from the base skirmish layout.
    keep_sides = [
        s for s in mb.sides
        if str(s.player_dict.get("playerName", "")) in ("", "PlyrCivilian")
    ]
    keep_names = {str(s.player_dict.get("playerName", "")) for s in keep_sides}
    mb.sides = keep_sides
    mb.teams = [t for t in mb.teams if str(t.get("teamOwner", "")) in keep_names]

    player_fac = roster.FACTIONS[player_side]["template_name"]
    enemy_fac = roster.FACTIONS[enemy_side]["template_name"]
    player_side_dict = _sp_side_def("Player", "Commander", player_fac, True, 0x3880DC)
    player_side_dict["playerEnemies"] = "Enemy"
    enemy_side_dict = _sp_side_def(
        "Enemy", roster.FACTIONS[enemy_side]["display_name"], enemy_fac, False, 0xB92A2A
    )
    enemy_side_dict["playerEnemies"] = "Player"
    mb.add_side(player_side_dict)
    mb.add_team({"teamName": "teamPlayer", "teamOwner": "Player", "teamIsSingleton": True})
    mb.add_side(enemy_side_dict)
    mb.add_team({"teamName": "teamEnemy", "teamOwner": "Enemy", "teamIsSingleton": True})

    waypoints = meta.get("waypoints", {})
    if isinstance(waypoints, dict):
        p_start = waypoints.get("Player_1_Start")
        e_start = waypoints.get("Player_2_Start") or waypoints.get("Player_1_Start")
        if p_start and e_start:
            px, py = float(p_start[0]), float(p_start[1])
            ex, ey = float(e_start[0]), float(e_start[1])
            # Single-player missions start the camera over the player's base.
            for obj in mb.objects:
                if obj.properties.get("waypointName") == "InitialCameraPosition":
                    obj.x, obj.y, obj.z = px, py, 0.0
            waypoints["InitialCameraPosition"] = (px, py, 0.0)
            p_hq = _assert_object(roster.FACTIONS[player_side]["starting_building"])
            p_dozer = _assert_object(roster.FACTIONS[player_side]["starting_unit"])
            e_hq = _assert_object(roster.FACTIONS[enemy_side]["starting_building"])
            e_dozer = _assert_object(roster.FACTIONS[enemy_side]["starting_unit"])
            mb.add_object(p_hq, px, py, 0.0, owner="teamPlayer")
            mb.add_object(p_dozer, px + 120.0, py + 40.0, 0.0, owner="teamPlayer")
            mb.add_object(e_hq, ex, ey, 0.0, owner="teamEnemy")
            mb.add_object(e_dozer, ex - 120.0, ey - 40.0, 0.0, owner="teamEnemy")

    meta = dict(meta)
    meta["num_players"] = 2
    meta["is_multiplayer"] = False
    return mb, preview, meta


MAP_BUILDERS = [
    build_dustbowl_valley,
    build_emerald_crossing,
    build_frostline_ridge,
    build_iron_metropolis,
    build_six_peaks_basin,
    build_shell_map_liberatedcommander,
]


def generate_all(out_dir: Path) -> Dict[str, object]:
    """Generate all 5 Skirmish/MP maps + ShellMapLiberatedCommander + TGAs + MapCache.ini."""
    out_dir = Path(out_dir)
    maps_dir = out_dir / "Maps"
    maps_dir.mkdir(parents=True, exist_ok=True)

    cache_entries: List[str] = []
    report_maps: List[Dict[str, object]] = []

    def _emit_map(mb: MapBuilder, preview: ImageRGBA, meta: Dict[str, object]) -> None:
        map_path, tga_path, map_bytes = mb.save(maps_dir, preview_image=preview)
        crc = calc_map_crc(map_bytes)
        rel_key = f"Maps\\{mb.name}\\{mb.name}.map"
        extent_max = (mb.playable_w * MAP_XY_FACTOR, mb.playable_h * MAP_XY_FACTOR, 0.0)
        entry = format_map_cache_entry(
            rel_key,
            map_bytes,
            num_players=int(meta["num_players"]),  # type: ignore[arg-type]
            is_official=True,
            is_multiplayer=bool(meta["is_multiplayer"]),
            extent_min=(0.0, 0.0, 0.0),
            extent_max=extent_max,
            waypoints=meta["waypoints"],  # type: ignore[arg-type]
            tech_positions=meta["tech_positions"],  # type: ignore[arg-type]
            supply_positions=meta["supply_positions"],  # type: ignore[arg-type]
        )
        cache_entries.append(entry)
        report_maps.append({
            "name": mb.name,
            "map_path": str(map_path),
            "tga_path": str(tga_path),
            "file_size": len(map_bytes),
            "crc": crc,
            "num_players": meta["num_players"],
            "is_multiplayer": meta["is_multiplayer"],
            "size_cells": (mb.playable_w, mb.playable_h),
            "terrain_classes": [tc.name for tc in mb.terrain_classes],
            "num_sides": len(mb.sides),
            "num_objects": len(mb.objects),
            "num_waypoint_links": len(mb.waypoint_links),
            "num_triggers": len(mb.polygon_triggers),
        })

    for builder_fn in MAP_BUILDERS:
        mb, preview, meta = builder_fn()
        _emit_map(mb, preview, meta)

    # Dedicated single-player campaign maps (separate from the skirmish maps).
    builders_by_name = {fn.__name__: fn for fn in MAP_BUILDERS}
    for new_name, world_name, player_side, enemy_side, base_name in CAMPAIGN_MAP_SPECS:
        mb, preview, meta = builders_by_name[base_name]()
        mb, preview, meta = _convert_to_campaign_map(
            mb, preview, meta, new_name, world_name, player_side, enemy_side
        )
        _emit_map(mb, preview, meta)

    cache_path = maps_dir / "MapCache.ini"
    write_map_cache_ini(cache_path, cache_entries)

    return {
        "maps_dir": str(maps_dir),
        "map_cache_path": str(cache_path),
        "map_count": len(report_maps),
        "maps": report_maps,
    }


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description="Generate LiberatedCommander maps and MapCache.ini.")
    parser.add_argument("--out", required=True, help="Output root directory (e.g. build/content).")
    args = parser.parse_args(argv)
    info = generate_all(Path(args.out))
    for m in info["maps"]:  # type: ignore[union-attr]
        print(
            f"{m['name']:18s} {m['num_players']}P "
            f"{m['size_cells'][0]}x{m['size_cells'][1]} "
            f"size={m['file_size']:7d} crc={m['crc']:10d} "
            f"sides={m['num_sides']} objs={m['num_objects']:3d} "
            f"links={m['num_waypoint_links']:2d} trigs={m['num_triggers']:2d}"
        )
    print(f"MapCache.ini written to {info['map_cache_path']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
