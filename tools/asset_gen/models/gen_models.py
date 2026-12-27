"""Procedural W3D model and animation generator for LiberatedCommander.

Generates:
  - All 32 playable buildings from roster.BUILDINGS
  - All 39 playable units from roster.UNITS (vehicles, aircraft, helis, infantry/heroes)
  - 44 uncompressed infantry animations (<model>_{IDLA,WLKA,FIRA,DIEA}.w3d)
  - All 23 world/prop/projectile/hardcoded engine models

Usage:
  python3 tools/asset_gen/models/gen_models.py --out <dir>
"""

from __future__ import annotations

import argparse
import math
import sys
from pathlib import Path
from typing import Callable, Dict, List, Optional, Sequence, Set, Tuple

# Support direct CLI execution (`python3 tools/asset_gen/models/gen_models.py`).
_REPO_ROOT = Path(__file__).resolve().parents[3]
if str(_REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(_REPO_ROOT))

from tools.asset_gen import roster
from tools.asset_gen.formats import w3d_writer
from tools.asset_gen.formats.w3d_writer import (
    ANIM_CHANNEL_Q,
    ANIM_CHANNEL_X,
    ANIM_CHANNEL_Z,
    BIT_CHANNEL_VIS,
    ROOT_PARENT_IDX,
    W3D_MESH_FLAG_CAST_SHADOW,
    W3D_MESH_FLAG_HIDDEN,
    W3D_MESH_FLAG_TWO_SIDED,
    AnimChannelData,
    BitChannelData,
    MeshData,
    PivotData,
    Quat,
    Vec3,
    shader_additive,
    shader_alpha_test,
    shader_opaque_textured,
    shader_opaque_untextured,
    write_animation,
    write_hierarchical_model,
    write_static_model,
)
from tools.asset_gen.models.mesh_primitives import (
    MaterialSpec,
    MeshGeo,
    PartCollector,
    beveled_box,
    box,
    cooling_tower,
    cylinder,
    dish,
    dome,
    flip_normals,
    mesh_merge,
    octa_diamond,
    pyramid,
    rotate_x,
    rotate_y,
    rotate_z,
    scale_geo,
    sloped_hull,
    sphere,
    swept_wing,
    translate,
    validate_geo,
)


# ---------------------------------------------------------------------------
# Shared texture palette & reusable MaterialSpecs
# ---------------------------------------------------------------------------

MAT_COA_HULL = MaterialSpec("coa_hull", "HULL", "tex_coa_hull.tga", (235, 240, 248), (245, 248, 255), (50, 55, 65), shininess=8.0)
MAT_SYN_HULL = MaterialSpec("syn_hull", "HULL", "tex_syn_hull.tga", (230, 232, 224), (240, 240, 232), (45, 45, 40), shininess=6.0)
MAT_INS_HULL = MaterialSpec("ins_hull", "HULL", "tex_ins_hull.tga", (238, 226, 200), (245, 235, 210), (20, 18, 14), shininess=2.0)

MAT_CONCRETE = MaterialSpec("concrete", "CONC", "tex_concrete.tga", (225, 225, 220), (235, 235, 230), (15, 15, 15), shininess=1.0)
MAT_METAL_DARK = MaterialSpec("metal_dark", "METL", "tex_metal_dark.tga", (185, 190, 198), (200, 205, 212), (70, 75, 85), shininess=10.0)
MAT_WOOD = MaterialSpec("wood", "WOOD", "tex_wood.tga", (220, 200, 175), (235, 215, 185), (10, 8, 6), shininess=1.0)
MAT_ROCK = MaterialSpec("rock", "ROCK", "tex_rock.tga", (215, 210, 200), (228, 222, 212), (10, 10, 10), shininess=1.0)
MAT_PINE = MaterialSpec("pine", "LEAF", "tex_foliage_pine.tga", (215, 235, 215), (225, 245, 225), (10, 12, 10), two_sided=True)
MAT_PALM = MaterialSpec("palm", "LEAF", "tex_foliage_palm.tga", (220, 238, 200), (230, 248, 210), (10, 12, 10), two_sided=True)
MAT_OAK = MaterialSpec("oak", "LEAF", "tex_foliage_oak.tga", (215, 238, 205), (228, 248, 218), (10, 12, 10), two_sided=True)
MAT_SKY = MaterialSpec(
    "sky", "SKYBOX", "tex_sky.tga",
    (255, 255, 255), (255, 255, 255), (0, 0, 0),
    emissive=(235, 240, 255), cast_shadow=False, two_sided=True,
)
MAT_MUZZLE = MaterialSpec(
    "muzzle", "MUZZLEFX", "tex_muzzle.tga",
    (255, 245, 200), (255, 225, 140), (0, 0, 0),
    emissive=(255, 210, 110), shader_kind="additive", two_sided=True, cast_shadow=False,
)

# Team-color sub-meshes MUST start with "HOUSECOLOR" for W3DAssetManager::Recolor_Mesh()
MAT_HOUSECOLOR = MaterialSpec(
    "housecolor", "HOUSECOLOR", None,
    (220, 220, 220), (240, 240, 240), (60, 60, 60),
    shininess=6.0, is_housecolor=True,
)

# Untextured accent / glass / glow / utility materials
MAT_GLASS = MaterialSpec("glass", "GLAS", None, (45, 78, 105), (68, 120, 158), (220, 235, 255), emissive=(16, 32, 48), shininess=28.0)
MAT_GLOW_BLUE = MaterialSpec("glow_blue", "GLOW", None, (90, 210, 255), (120, 225, 255), (0, 0, 0), emissive=(85, 200, 255), cast_shadow=False)
MAT_GLOW_RED = MaterialSpec("glow_red", "GLOW", None, (255, 85, 60), (255, 105, 75), (0, 0, 0), emissive=(235, 70, 45), cast_shadow=False)
MAT_GLOW_GREEN = MaterialSpec("glow_grn", "GLOW", None, (95, 245, 115), (120, 255, 130), (0, 0, 0), emissive=(70, 220, 90), cast_shadow=False)
MAT_GLOW_AMBER = MaterialSpec("glow_amb", "GLOW", None, (255, 195, 60), (255, 210, 80), (0, 0, 0), emissive=(230, 160, 35), cast_shadow=False)
MAT_WHITE = MaterialSpec("white", "WHTE", None, (220, 224, 228), (240, 242, 245), (50, 50, 55), shininess=4.0)
MAT_CROSS_RED = MaterialSpec("cross_red", "CRED", None, (205, 32, 32), (235, 42, 42), (30, 15, 15), emissive=(60, 8, 8))
MAT_SKIN = MaterialSpec("skin", "SKIN", None, (195, 152, 118), (218, 175, 138), (15, 12, 10))
MAT_CLOTH_SAND = MaterialSpec("sand", "CLTH", None, (186, 162, 122), (208, 184, 140), (8, 8, 6))
MAT_DARK_MATTE = MaterialSpec("dark", "DARK", None, (42, 46, 52), (56, 60, 68), (28, 30, 35), shininess=3.0)
MAT_HIDDEN = MaterialSpec("hidden", "LOCA", None, (128, 128, 128), (128, 128, 128), (0, 0, 0), cast_shadow=False)

SIDE_HULL: Dict[str, MaterialSpec] = {
    "America": MAT_COA_HULL,
    "China": MAT_SYN_HULL,
    "GLA": MAT_INS_HULL,
}
SIDE_GLOW: Dict[str, MaterialSpec] = {
    "America": MAT_GLOW_BLUE,
    "China": MAT_GLOW_RED,
    "GLA": MAT_GLOW_AMBER,
}


# ---------------------------------------------------------------------------
# Internal helpers
# ---------------------------------------------------------------------------

def _shader_for(mat: MaterialSpec) -> bytes:
    if mat.shader_kind == "additive":
        return shader_additive()
    if mat.shader_kind == "alpha_test":
        return shader_alpha_test()
    return shader_opaque_textured() if mat.texture_name is not None else shader_opaque_untextured()


def _unique_mesh_name(mat: MaterialSpec, used: Set[str], bone_idx: int) -> str:
    """Return a unique <= 15-char W3D mesh name preserving HOUSECOLOR prefix."""
    if mat.is_housecolor:
        prefix = "HOUSECOLOR"
        for i in range(1000):
            cand = f"{prefix}_{i}"
            if cand not in used and len(cand) <= 15:
                used.add(cand)
                return cand
    elif mat.mesh_prefix == "MUZZLEFX":
        for i in range(1, 100):
            cand = f"MUZZLEFX{i:02d}"
            if cand not in used:
                used.add(cand)
                return cand
    base = mat.mesh_prefix[:10]
    cand = f"{base}_{bone_idx}"
    if cand not in used and len(cand) <= 15:
        used.add(cand)
        return cand
    for i in range(1000):
        cand = f"{base[:9]}_{i}"
        if cand not in used and len(cand) <= 15:
            used.add(cand)
            return cand
    raise RuntimeError(f"Could not allocate unique mesh name for {mat.tag}")


def _to_sub_meshes(
    model_name: str,
    collector: PartCollector,
    *,
    extra_attrs: int = 0,
    tex_refs: Optional[Set[str]] = None,
) -> List[Tuple[int, MeshData]]:
    used: Set[str] = set()
    out: List[Tuple[int, MeshData]] = []
    for bone_idx, mat, geo in collector.items():
        validate_geo(geo, f"{model_name}.{mat.tag}[b{bone_idx}]")
        mname = _unique_mesh_name(mat, used, bone_idx)
        verts, norms, uvs, tris = geo
        attrs = extra_attrs
        if mat.cast_shadow:
            attrs |= W3D_MESH_FLAG_CAST_SHADOW
        if mat.two_sided:
            attrs |= W3D_MESH_FLAG_TWO_SIDED
        if tex_refs is not None and mat.texture_name is not None:
            tex_refs.add(mat.texture_name)
        md = MeshData(
            mesh_name=mname,
            vertices=verts,
            normals=norms,
            triangles=tris,
            container_name=model_name,
            texcoords=uvs if mat.texture_name is not None else None,
            texture_name=mat.texture_name,
            attributes=attrs,
            shader=_shader_for(mat),
            material_name=f"M_{mat.tag}",
            ambient=mat.ambient,
            diffuse=mat.diffuse,
            specular=mat.specular,
            emissive=mat.emissive,
            shininess=mat.shininess,
            opacity=mat.opacity,
        )
        out.append((bone_idx, md))
    return out


def _add_muzzle(col: PartCollector, bone_idx: int, scale: float = 1.0) -> None:
    col.add(MAT_MUZZLE, octa_diamond(0.9 * scale, 0.0, 0.0, 1.3 * scale, 0.55 * scale, 0.55 * scale), bone_idx)


def _quat_axis_angle(ax: float, ay: float, az: float, angle: float) -> Quat:
    half = angle * 0.5
    s = math.sin(half)
    return (ax * s, ay * s, az * s, math.cos(half))


def _quat_mul(a: Quat, b: Quat) -> Quat:
    ax, ay, az, aw = a
    bx, by, bz, bw = b
    return (
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    )


def _quat_y(angle: float) -> Quat:
    return _quat_axis_angle(0.0, 1.0, 0.0, angle)


def _quat_x(angle: float) -> Quat:
    return _quat_axis_angle(1.0, 0.0, 0.0, angle)


def _quat_z(angle: float) -> Quat:
    return _quat_axis_angle(0.0, 0.0, 1.0, angle)


def _flatten_quats(quats: Sequence[Quat]) -> List[float]:
    out: List[float] = []
    for q in quats:
        out.extend(q)
    return out


def _add_wheel_pair(col: PartCollector, x: float, y_half: float, radius: float, width: float, segs: int = 10) -> None:
    for s in (-1.0, 1.0):
        col.add(MAT_DARK_MATTE, cylinder(x, s * y_half, radius, radius, radius, width, segs=segs, axis="y"))
        col.add(MAT_METAL_DARK, cylinder(x, s * (y_half + s * width * 0.12), radius * 0.45, radius * 0.45, radius * 0.45, width * 0.85, segs=8, axis="y"))


def _add_track_pair(col: PartCollector, length: float, y_half: float, track_w: float, track_h: float, z_base: float = 0.0) -> None:
    """Left & right armored tank track assemblies with front/rear sprockets."""
    cz = z_base + track_h * 0.5
    r = track_h * 0.48
    for s in (-1.0, 1.0):
        ty = s * y_half
        col.add(MAT_DARK_MATTE, box(0.0, ty, cz, length * 0.84, track_w, track_h * 0.92, uv_scale=0.1))
        col.add(MAT_DARK_MATTE, cylinder(length * 0.42, ty, cz, r, r, track_w, segs=10, axis="y"))
        col.add(MAT_DARK_MATTE, cylinder(-length * 0.42, ty, cz, r, r, track_w, segs=10, axis="y"))
        # Side skirt cap
        col.add(MAT_METAL_DARK, box(0.0, ty + s * track_w * 0.08, cz + track_h * 0.25, length * 0.96, track_w * 0.92, track_h * 0.24, uv_scale=0.1))


def _add_crate(col: PartCollector, cx: float, cy: float, z_base: float, sx: float, sy: float, sz: float, mat: MaterialSpec = MAT_WOOD) -> None:
    col.add(mat, box(cx, cy, z_base + sz * 0.5, sx, sy, sz, uv_scale=0.18))
    col.add(MAT_METAL_DARK, box(cx, cy, z_base + sz * 0.5, sx * 1.03, sy * 0.14, sz * 1.03, uv_scale=0.2))


def _add_sandbag_wall(col: PartCollector, cx: float, cy: float, z_base: float, length: float, angle: float = 0.0) -> None:
    wall = mesh_merge(
        beveled_box(0.0, 0.0, 1.4, length, 2.8, 2.8, bevel=0.6),
        beveled_box(0.0, 0.0, 3.6, length * 0.92, 2.2, 2.0, bevel=0.5),
    )
    if abs(angle) > 1e-6:
        wall = rotate_z(wall, angle)
    col.add(MAT_INS_HULL, translate(wall, cx, cy, z_base))


def _add_turret_pivots(
    turret_pos: Vec3,
    pitch_rel: Vec3,
    muzzle_rel: Vec3,
) -> List[PivotData]:
    return [
        PivotData("RootTransform", ROOT_PARENT_IDX, (0.0, 0.0, 0.0)),
        PivotData("TURRET", 0, turret_pos),
        PivotData("PITCH", 1, pitch_rel),
        PivotData("MUZZLEFX01", 2, muzzle_rel),
    ]


# ---------------------------------------------------------------------------
# Building builders (32 playable structures)
# ---------------------------------------------------------------------------

def _build_building(b: roster.BuildingDef) -> Tuple[List[PivotData], PartCollector]:
    hull = SIDE_HULL[b.side]
    glow = SIDE_GLOW[b.side]
    r = b.radius
    h = b.height
    shape = b.shape
    col = PartCollector()

    # Standard static foundation pivot unless overridden for turrets
    pivots: List[PivotData] = [PivotData("RootTransform", ROOT_PARENT_IDX)]

    if shape == "hq_coa":
        col.add(MAT_CONCRETE, beveled_box(0.0, 0.0, 2.0, r * 1.85, r * 1.65, 4.0, bevel=1.2, uv_scale=0.04))
        col.add(hull, sloped_hull(-r * 0.1, 0.0, h * 0.34, r * 1.45, r * 1.25, r * 1.2, r * 1.0, h * 0.56, uv_scale=0.04))
        # Raised command tower on rear-left
        col.add(hull, box(-r * 0.3, r * 0.25, h * 0.72, r * 0.62, r * 0.58, h * 0.42, uv_scale=0.05))
        col.add(MAT_GLASS, box(-r * 0.05, r * 0.25, h * 0.78, r * 0.24, r * 0.54, h * 0.16))
        col.add(MAT_HOUSECOLOR, box(-r * 0.3, r * 0.25, h * 0.94, r * 0.68, r * 0.64, h * 0.06))
        col.add(MAT_HOUSECOLOR, box(r * 0.18, -r * 0.32, h * 0.63, r * 0.65, r * 0.55, 1.4))
        # Front helipad circle + H bars
        col.add(MAT_DARK_MATTE, cylinder(r * 0.42, -r * 0.15, h * 0.625, r * 0.34, r * 0.34, 0.8, segs=16))
        col.add(MAT_WHITE, box(r * 0.42, -r * 0.25, h * 0.64, r * 0.28, 1.2, 0.4))
        col.add(MAT_WHITE, box(r * 0.42, -r * 0.05, h * 0.64, r * 0.28, 1.2, 0.4))
        col.add(MAT_WHITE, box(r * 0.42, -r * 0.15, h * 0.64, 1.2, r * 0.2, 0.4))
        # Radar dish atop tower
        col.add(MAT_METAL_DARK, cylinder(-r * 0.32, r * 0.25, h * 1.04, 1.6, 1.2, h * 0.22, segs=8))
        d = rotate_y(dish(0.0, 0.0, 0.0, r * 0.22, r * 0.08, segs=12), math.radians(48))
        col.add(MAT_WHITE, translate(d, -r * 0.32, r * 0.25, h * 1.18))
        col.add(glow, sphere(-r * 0.32, r * 0.25, h * 1.26, 1.8, segs=8, rings=6))
        # Front entrance bay
        col.add(MAT_DARK_MATTE, box(r * 0.62, r * 0.2, h * 0.18, r * 0.25, r * 0.42, h * 0.32))

    elif shape == "hq_syn":
        col.add(MAT_CONCRETE, beveled_box(0.0, 0.0, 2.2, r * 1.9, r * 1.75, 4.4, bevel=1.4, uv_scale=0.04))
        col.add(hull, sloped_hull(0.0, 0.0, h * 0.32, r * 1.65, r * 1.5, r * 1.25, r * 1.1, h * 0.52, uv_scale=0.04))
        col.add(hull, sloped_hull(-r * 0.08, 0.0, h * 0.72, r * 1.0, r * 0.9, r * 0.72, r * 0.68, h * 0.36, uv_scale=0.04))
        # Heavy armored corner buttresses
        for sx in (-1.0, 1.0):
            for sy in (-1.0, 1.0):
                col.add(MAT_METAL_DARK, sloped_hull(sx * r * 0.68, sy * r * 0.62, h * 0.28, r * 0.28, r * 0.28, r * 0.18, r * 0.18, h * 0.5))
        # Iconic twin angled antennas & red emblem crest
        col.add(MAT_HOUSECOLOR, box(0.0, 0.0, h * 0.92, r * 0.8, r * 0.76, h * 0.08))
        col.add(MAT_METAL_DARK, cylinder(-r * 0.18, r * 0.2, h * 1.12, 1.2, 0.5, h * 0.42, segs=8))
        col.add(MAT_METAL_DARK, cylinder(-r * 0.18, -r * 0.2, h * 1.06, 1.2, 0.5, h * 0.32, segs=8))
        col.add(glow, box(r * 0.42, 0.0, h * 0.72, 1.6, r * 0.48, h * 0.14))
        col.add(MAT_DARK_MATTE, box(r * 0.68, 0.0, h * 0.18, r * 0.28, r * 0.54, h * 0.34))
        col.add(MAT_HOUSECOLOR, box(r * 0.78, 0.0, h * 0.36, r * 0.12, r * 0.62, 2.2))

    elif shape == "hq_ins":
        col.add(MAT_ROCK, beveled_box(0.0, 0.0, 1.8, r * 1.82, r * 1.62, 3.6, bevel=1.0, uv_scale=0.05))
        col.add(hull, box(-r * 0.12, 0.0, h * 0.34, r * 1.38, r * 1.25, h * 0.55, uv_scale=0.05))
        # Roof parapet walls
        col.add(hull, box(-r * 0.12, r * 0.58, h * 0.68, r * 1.38, 2.4, 4.0))
        col.add(hull, box(-r * 0.12, -r * 0.58, h * 0.68, r * 1.38, 2.4, 4.0))
        # Corner watch tower
        col.add(hull, cylinder(-r * 0.52, -r * 0.42, h * 0.58, r * 0.24, r * 0.22, h * 1.05, segs=8))
        col.add(MAT_HOUSECOLOR, pyramid(-r * 0.52, -r * 0.42, h * 1.1, r * 0.52, r * 0.52, h * 0.22))
        # Canopy awning over yard
        col.add(MAT_WOOD, box(r * 0.52, 0.0, h * 0.46, r * 0.55, r * 0.9, 1.2))
        col.add(MAT_HOUSECOLOR, sloped_hull(r * 0.52, 0.0, h * 0.51, r * 0.58, r * 0.94, r * 0.46, r * 0.86, 1.8))
        for sy in (-r * 0.38, r * 0.38):
            col.add(MAT_WOOD, cylinder(r * 0.72, sy, h * 0.24, 0.9, 0.9, h * 0.46, segs=6))
        # Satellite dish & crates
        d = rotate_y(dish(0.0, 0.0, 0.0, r * 0.18, r * 0.07, segs=10), math.radians(52))
        col.add(MAT_METAL_DARK, translate(d, r * 0.12, r * 0.32, h * 0.84))
        _add_crate(col, r * 0.56, r * 0.24, 3.6, 5.5, 5.0, 4.5)
        _add_sandbag_wall(col, r * 0.78, -r * 0.42, 0.0, 14.0, angle=math.radians(90))

    elif shape == "power_coa":
        col.add(MAT_CONCRETE, cylinder(0.0, 0.0, 1.8, r * 0.96, r * 0.92, 3.6, segs=12))
        col.add(hull, cylinder(0.0, 0.0, h * 0.34, r * 0.72, r * 0.66, h * 0.55, segs=12))
        col.add(glow, dome(0.0, 0.0, h * 0.60, r * 0.52, segs=14, rings=6, height_scale=0.95))
        # 4 cooling buttress fins around reactor core
        for i in range(4):
            a = i * math.pi * 0.5 + math.pi * 0.25
            fin = rotate_z(sloped_hull(r * 0.62, 0.0, h * 0.48, r * 0.36, 4.2, r * 0.18, 3.2, h * 0.72), a)
            col.add(MAT_METAL_DARK, fin)
            col.add(MAT_HOUSECOLOR, rotate_z(box(r * 0.76, 0.0, h * 0.42, 2.2, 4.6, h * 0.36), a))
        col.add(MAT_METAL_DARK, cylinder(0.0, 0.0, h * 1.1, r * 0.16, r * 0.08, h * 0.18, segs=8))

    elif shape == "power_syn":
        col.add(MAT_CONCRETE, beveled_box(0.0, 0.0, 2.0, r * 1.85, r * 1.55, 4.0, bevel=1.0, uv_scale=0.05))
        col.add(hull, box(-r * 0.28, 0.0, h * 0.3, r * 0.92, r * 1.18, h * 0.52, uv_scale=0.05))
        # Twin hyperbolic cooling towers
        col.add(MAT_CONCRETE, cooling_tower(r * 0.32, r * 0.34, 4.0, r * 0.36, r * 0.24, r * 0.31, h * 0.88, segs=12, rings=6))
        col.add(MAT_CONCRETE, cooling_tower(r * 0.32, -r * 0.34, 4.0, r * 0.36, r * 0.24, r * 0.31, h * 0.88, segs=12, rings=6))
        col.add(MAT_HOUSECOLOR, cylinder(r * 0.32, r * 0.34, h * 0.82, r * 0.28, r * 0.29, 2.6, segs=12))
        col.add(MAT_HOUSECOLOR, cylinder(r * 0.32, -r * 0.34, h * 0.82, r * 0.28, r * 0.29, 2.6, segs=12))
        # Glowing reactor dome on left
        col.add(glow, dome(-r * 0.35, 0.0, h * 0.56, r * 0.34, segs=12, rings=5, height_scale=0.85))
        col.add(MAT_METAL_DARK, box(0.0, 0.0, h * 0.28, r * 0.65, r * 0.35, h * 0.16))

    elif shape == "supply_coa":
        col.add(MAT_CONCRETE, box(0.0, 0.0, 1.5, r * 1.9, r * 1.6, 3.0, uv_scale=0.04))
        # Canopy roof on pillars
        col.add(hull, box(-r * 0.15, 0.0, h * 0.72, r * 1.45, r * 1.25, 3.2, uv_scale=0.05))
        col.add(MAT_HOUSECOLOR, box(-r * 0.15, 0.0, h * 0.80, r * 1.52, r * 1.32, 1.4))
        for sx in (-r * 0.78, r * 0.46):
            for sy in (-r * 0.52, r * 0.52):
                col.add(MAT_METAL_DARK, box(sx, sy, h * 0.38, 2.8, 2.8, h * 0.68))
        # Stacked supply crates & VTOL landing pad
        _add_crate(col, -r * 0.35, r * 0.25, 3.0, 9.0, 8.0, 7.0)
        _add_crate(col, -r * 0.32, r * 0.24, 10.0, 7.0, 6.5, 5.5, MAT_WHITE)
        _add_crate(col, -r * 0.38, -r * 0.22, 3.0, 8.5, 7.5, 6.5)
        col.add(MAT_DARK_MATTE, cylinder(r * 0.56, 0.0, 3.2, r * 0.34, r * 0.34, 0.6, segs=14))
        col.add(glow, box(-r * 0.15, 0.0, h * 0.86, r * 0.32, r * 0.32, 0.8))

    elif shape == "supply_syn":
        col.add(MAT_CONCRETE, box(0.0, 0.0, 1.6, r * 1.9, r * 1.65, 3.2, uv_scale=0.04))
        col.add(hull, box(-r * 0.32, 0.0, h * 0.44, r * 1.05, r * 1.35, h * 0.72, uv_scale=0.04))
        col.add(MAT_HOUSECOLOR, box(-r * 0.32, 0.0, h * 0.82, r * 1.12, r * 1.4, 2.0))
        # Twin storage silos
        col.add(MAT_METAL_DARK, cylinder(r * 0.45, r * 0.38, h * 0.48, r * 0.24, r * 0.24, h * 0.78, segs=12))
        col.add(MAT_METAL_DARK, cylinder(r * 0.45, -r * 0.38, h * 0.48, r * 0.24, r * 0.24, h * 0.78, segs=12))
        col.add(MAT_HOUSECOLOR, cylinder(r * 0.45, r * 0.38, h * 0.88, r * 0.25, r * 0.2, 2.2, segs=12))
        col.add(MAT_HOUSECOLOR, cylinder(r * 0.45, -r * 0.38, h * 0.88, r * 0.25, r * 0.2, 2.2, segs=12))
        # Truck drop-off bay ramp
        col.add(MAT_DARK_MATTE, box(r * 0.22, 0.0, h * 0.25, 3.6, r * 0.56, h * 0.48))
        _add_crate(col, r * 0.55, 0.0, 3.2, 7.5, 7.0, 6.0)

    elif shape == "supply_ins":
        col.add(MAT_ROCK, box(0.0, 0.0, 1.2, r * 1.85, r * 1.55, 2.4, uv_scale=0.05))
        # Slanted wooden/tarp market canopy
        col.add(hull, sloped_hull(-r * 0.15, 0.0, h * 0.68, r * 1.38, r * 1.22, r * 1.25, r * 1.1, 2.4))
        col.add(MAT_HOUSECOLOR, box(-r * 0.15, 0.0, h * 0.74, r * 1.1, r * 0.42, 1.6))
        for sx in (-r * 0.72, r * 0.42):
            for sy in (-r * 0.5, r * 0.5):
                col.add(MAT_WOOD, cylinder(sx, sy, h * 0.36, 1.0, 0.9, h * 0.66, segs=6))
        _add_crate(col, -r * 0.42, r * 0.24, 2.4, 7.5, 6.5, 6.0)
        _add_crate(col, -r * 0.40, r * 0.22, 8.4, 5.5, 5.0, 4.5)
        _add_crate(col, -r * 0.26, -r * 0.28, 2.4, 8.0, 7.0, 6.5)
        col.add(MAT_METAL_DARK, cylinder(r * 0.45, -r * 0.28, 6.2, 2.8, 2.8, 7.6, segs=10))
        col.add(MAT_METAL_DARK, cylinder(r * 0.58, -r * 0.14, 6.2, 2.8, 2.8, 7.6, segs=10))

    elif shape == "barracks_coa":
        col.add(MAT_CONCRETE, box(0.0, 0.0, 1.6, r * 1.85, r * 1.5, 3.2, uv_scale=0.05))
        col.add(hull, beveled_box(-r * 0.05, 0.0, h * 0.42, r * 1.55, r * 1.15, h * 0.68, bevel=1.4, uv_scale=0.05))
        col.add(MAT_HOUSECOLOR, box(-r * 0.05, 0.0, h * 0.78, r * 1.6, r * 1.2, 2.0))
        # Front entrance awning & glass windows
        col.add(MAT_DARK_MATTE, box(r * 0.72, 0.0, h * 0.24, 4.2, r * 0.45, h * 0.42))
        col.add(MAT_HOUSECOLOR, sloped_hull(r * 0.85, 0.0, h * 0.48, 8.0, r * 0.58, 5.0, r * 0.52, 2.2))
        col.add(MAT_GLASS, box(r * 0.71, r * 0.36, h * 0.52, 1.2, r * 0.25, h * 0.18))
        col.add(MAT_GLASS, box(r * 0.71, -r * 0.36, h * 0.52, 1.2, r * 0.25, h * 0.18))
        # Roof HVAC vents & antenna
        col.add(MAT_METAL_DARK, box(-r * 0.35, r * 0.22, h * 0.9, 8.0, 6.0, 4.2))
        col.add(MAT_METAL_DARK, box(-r * 0.35, -r * 0.22, h * 0.9, 8.0, 6.0, 4.2))
        col.add(MAT_METAL_DARK, cylinder(r * 0.25, r * 0.38, h * 1.05, 0.6, 0.3, h * 0.48, segs=6))

    elif shape == "barracks_syn":
        col.add(MAT_CONCRETE, box(0.0, 0.0, 1.8, r * 1.9, r * 1.55, 3.6, uv_scale=0.05))
        col.add(hull, sloped_hull(0.0, 0.0, h * 0.44, r * 1.68, r * 1.32, r * 1.4, r * 1.08, h * 0.72, uv_scale=0.05))
        col.add(MAT_HOUSECOLOR, box(0.0, 0.0, h * 0.82, r * 1.38, r * 1.08, 2.4))
        # Heavy arched door + red emblem banner
        col.add(MAT_DARK_MATTE, box(r * 0.76, 0.0, h * 0.24, 5.2, r * 0.48, h * 0.44))
        col.add(glow, box(r * 0.78, 0.0, h * 0.58, 1.4, r * 0.52, 3.0))
        col.add(MAT_METAL_DARK, cylinder(-r * 0.35, 0.0, h * 1.04, 1.4, 0.6, h * 0.44, segs=8))
        col.add(MAT_HOUSECOLOR, box(r * 0.4, r * 0.55, h * 0.5, 4.0, 2.4, h * 0.6))
        col.add(MAT_HOUSECOLOR, box(r * 0.4, -r * 0.55, h * 0.5, 4.0, 2.4, h * 0.6))

    elif shape == "barracks_ins":
        col.add(MAT_ROCK, box(0.0, 0.0, 1.2, r * 1.85, r * 1.55, 2.4, uv_scale=0.05))
        # Main desert tent + smaller side tent
        col.add(hull, sloped_hull(-r * 0.12, r * 0.12, h * 0.42, r * 1.3, r * 0.82, r * 1.0, r * 0.18, h * 0.68))
        col.add(MAT_CLOTH_SAND, sloped_hull(r * 0.05, -r * 0.44, h * 0.3, r * 0.92, r * 0.52, r * 0.74, r * 0.14, h * 0.46))
        col.add(MAT_DARK_MATTE, box(r * 0.46, r * 0.12, h * 0.22, 3.2, r * 0.34, h * 0.36))
        # Flagpole & team pennant
        col.add(MAT_WOOD, cylinder(-r * 0.68, -r * 0.52, h * 0.66, 0.7, 0.45, h * 1.25, segs=6))
        col.add(MAT_HOUSECOLOR, box(-r * 0.52, -r * 0.52, h * 1.12, 11.0, 0.8, 5.5))
        _add_sandbag_wall(col, r * 0.72, -r * 0.34, 0.0, 14.0, angle=math.radians(90))
        _add_crate(col, -r * 0.52, r * 0.45, 2.4, 6.0, 5.0, 4.5)

    elif shape in ("factory_coa", "factory_syn", "factory_ins"):
        col.add(MAT_CONCRETE, box(0.0, 0.0, 1.8, r * 1.92, r * 1.65, 3.6, uv_scale=0.04))
        # Main wide hangar body + open vehicle exit bay facing +X
        col.add(hull, sloped_hull(-r * 0.1, 0.0, h * 0.46, r * 1.62, r * 1.42, r * 1.48, r * 1.18, h * 0.78, uv_scale=0.04))
        col.add(MAT_DARK_MATTE, box(r * 0.68, 0.0, h * 0.3, 4.6, r * 0.78, h * 0.54))
        col.add(MAT_HOUSECOLOR, box(r * 0.72, 0.0, h * 0.62, 3.0, r * 0.92, 3.2))
        col.add(MAT_HOUSECOLOR, box(-r * 0.1, 0.0, h * 0.87, r * 1.5, r * 1.22, 1.8))
        if shape == "factory_coa":
            # Skylights & gantry crane arm
            col.add(MAT_GLASS, box(-r * 0.25, r * 0.28, h * 0.91, r * 0.7, r * 0.22, 1.2))
            col.add(MAT_GLASS, box(-r * 0.25, -r * 0.28, h * 0.91, r * 0.7, r * 0.22, 1.2))
            col.add(MAT_METAL_DARK, box(r * 0.82, r * 0.46, h * 0.32, 8.0, 3.2, h * 0.6))
            col.add(MAT_METAL_DARK, box(r * 0.82, -r * 0.46, h * 0.32, 8.0, 3.2, h * 0.6))
        elif shape == "factory_syn":
            # Heavy smokestacks & crane rail
            for sy in (-r * 0.42, r * 0.42):
                col.add(MAT_METAL_DARK, cylinder(-r * 0.58, sy, h * 1.05, 3.8, 3.0, h * 0.72, segs=10))
                col.add(MAT_HOUSECOLOR, cylinder(-r * 0.58, sy, h * 1.28, 3.4, 3.2, 2.8, segs=10))
            col.add(glow, box(r * 0.72, 0.0, h * 0.72, 1.8, r * 0.76, 1.8))
        else:
            # Insurgent salvage yard crane, barrels & scrap crates
            col.add(MAT_WOOD, box(r * 0.76, r * 0.5, h * 0.3, 6.0, 3.0, h * 0.52))
            col.add(MAT_METAL_DARK, box(r * 0.45, r * 0.55, h * 0.82, 16.0, 2.2, 2.2))
            _add_crate(col, r * 0.55, -r * 0.55, 3.6, 8.0, 7.0, 6.0)
            col.add(MAT_METAL_DARK, cylinder(-r * 0.55, -r * 0.52, h * 0.88, 2.4, 2.0, h * 0.48, segs=8))

    elif shape in ("airfield_coa", "airfield_syn"):
        # Wide flat runway slab + yellow/white center dashes
        col.add(MAT_DARK_MATTE, box(0.0, 0.0, 1.1, r * 1.96, r * 1.78, 2.2, uv_scale=0.03))
        for i in range(-2, 3):
            col.add(MAT_WHITE, box(i * r * 0.34, -r * 0.16, 2.35, r * 0.2, 2.2, 0.3))
        # Hangar shelter on +Y edge
        col.add(hull, sloped_hull(-r * 0.36, r * 0.54, h * 0.42, r * 0.96, r * 0.58, r * 0.82, r * 0.42, h * 0.68))
        col.add(MAT_HOUSECOLOR, box(-r * 0.36, r * 0.54, h * 0.78, r * 0.88, r * 0.48, 1.8))
        col.add(MAT_DARK_MATTE, box(r * 0.1, r * 0.54, h * 0.28, 3.0, r * 0.36, h * 0.46))
        # Control tower on rear-right corner
        col.add(MAT_CONCRETE, box(r * 0.56, r * 0.54, h * 0.58, r * 0.34, r * 0.34, h * 1.05))
        col.add(MAT_GLASS, box(r * 0.56, r * 0.54, h * 1.08, r * 0.44, r * 0.44, h * 0.24))
        col.add(MAT_HOUSECOLOR, box(r * 0.56, r * 0.54, h * 1.24, r * 0.48, r * 0.48, 1.6))
        col.add(glow, sphere(r * 0.56, r * 0.54, h * 1.42, 2.0, segs=8, rings=6))
        if shape == "airfield_syn":
            col.add(MAT_METAL_DARK, cylinder(r * 0.56, r * 0.54, h * 1.56, 0.7, 0.3, h * 0.42, segs=6))

    elif shape == "tech_coa":
        col.add(MAT_CONCRETE, beveled_box(0.0, 0.0, 2.0, r * 1.82, r * 1.68, 4.0, bevel=1.2, uv_scale=0.04))
        col.add(hull, beveled_box(0.0, 0.0, h * 0.34, r * 1.38, r * 1.22, h * 0.56, bevel=1.6, uv_scale=0.04))
        col.add(MAT_GLASS, box(0.0, 0.0, h * 0.62, r * 1.15, r * 1.02, h * 0.16))
        col.add(hull, box(0.0, 0.0, h * 0.78, r * 0.92, r * 0.82, h * 0.2))
        col.add(MAT_HOUSECOLOR, box(0.0, 0.0, h * 0.9, r * 0.98, r * 0.88, 1.8))
        # Large tilted radar dish
        col.add(MAT_METAL_DARK, cylinder(0.0, 0.0, h * 1.02, 2.4, 1.6, h * 0.22, segs=10))
        d = rotate_y(dish(0.0, 0.0, 0.0, r * 0.36, r * 0.12, segs=14), math.radians(42))
        col.add(MAT_WHITE, translate(d, 0.0, 0.0, h * 1.16))
        col.add(glow, sphere(r * 0.14, 0.0, h * 1.24, 2.4, segs=8, rings=6))

    elif shape == "tech_syn":
        # Propaganda Tower: tiered brutalist spire with loudspeaker horn cluster & glowing crest
        col.add(MAT_CONCRETE, cylinder(0.0, 0.0, 2.2, r * 0.95, r * 0.86, 4.4, segs=8))
        col.add(hull, cylinder(0.0, 0.0, h * 0.24, r * 0.72, r * 0.52, h * 0.42, segs=8))
        col.add(hull, cylinder(0.0, 0.0, h * 0.58, r * 0.34, r * 0.26, h * 0.42, segs=8))
        col.add(MAT_HOUSECOLOR, cylinder(0.0, 0.0, h * 0.82, r * 0.44, r * 0.38, h * 0.16, segs=8))
        for i in range(4):
            a = i * math.pi * 0.5
            horn = rotate_z(rotate_y(cylinder(0.0, 0.0, 0.0, 2.0, 5.2, 8.0, segs=8), math.pi * 0.45), a)
            col.add(MAT_METAL_DARK, translate(horn, math.cos(a) * r * 0.42, math.sin(a) * r * 0.42, h * 0.84))
        col.add(MAT_METAL_DARK, cylinder(0.0, 0.0, h * 1.08, 1.4, 0.5, h * 0.42, segs=8))
        col.add(glow, sphere(0.0, 0.0, h * 1.26, 3.8, segs=10, rings=6))

    elif shape == "tech_ins":
        # War Palace: multi-tier fortress with arches, corner towers & domes
        col.add(MAT_ROCK, box(0.0, 0.0, 2.0, r * 1.88, r * 1.78, 4.0, uv_scale=0.04))
        col.add(hull, box(0.0, 0.0, h * 0.34, r * 1.62, r * 1.52, h * 0.58, uv_scale=0.04))
        col.add(hull, box(0.0, 0.0, h * 0.72, r * 1.15, r * 1.08, h * 0.34, uv_scale=0.04))
        for sx in (-1.0, 1.0):
            for sy in (-1.0, 1.0):
                col.add(hull, cylinder(sx * r * 0.74, sy * r * 0.68, h * 0.44, r * 0.22, r * 0.2, h * 0.82, segs=8))
                col.add(MAT_HOUSECOLOR, dome(sx * r * 0.74, sy * r * 0.68, h * 0.84, r * 0.2, segs=10, rings=5))
        col.add(MAT_HOUSECOLOR, dome(0.0, 0.0, h * 0.88, r * 0.42, segs=14, rings=6, height_scale=0.9))
        col.add(MAT_DARK_MATTE, box(r * 0.78, 0.0, h * 0.2, 4.0, r * 0.46, h * 0.36))

    elif shape in ("turret_sam", "turret_gat", "turret_stinger"):
        pivots = _add_turret_pivots((0.0, 0.0, h * 0.42), (0.0, 0.0, h * 0.14), (r * 0.88, 0.0, 0.0))
        # Base pad (bone 0)
        col.add(MAT_CONCRETE if b.side != "GLA" else MAT_ROCK, cylinder(0.0, 0.0, 2.0, r * 0.96, r * 0.88, 4.0, segs=8))
        col.add(hull, cylinder(0.0, 0.0, h * 0.26, r * 0.66, r * 0.56, h * 0.32, segs=8))
        if shape == "turret_stinger":
            _add_sandbag_wall(col, r * 0.74, 0.0, 0.0, r * 1.15, angle=math.radians(90))
            _add_sandbag_wall(col, -r * 0.74, 0.0, 0.0, r * 1.15, angle=math.radians(90))
        # Rotating turret housing (bone 1)
        col.add(hull, sloped_hull(0.0, 0.0, h * 0.1, r * 0.82, r * 0.78, r * 0.68, r * 0.66, h * 0.28), bone_idx=1)
        col.add(MAT_HOUSECOLOR, box(-r * 0.12, 0.0, h * 0.26, r * 0.52, r * 0.62, 2.2), bone_idx=1)
        # Elevating weapon assembly (bone 2)
        if shape == "turret_sam":
            col.add(MAT_METAL_DARK, box(r * 0.18, r * 0.34, 0.0, r * 0.92, r * 0.32, r * 0.36), bone_idx=2)
            col.add(MAT_METAL_DARK, box(r * 0.18, -r * 0.34, 0.0, r * 0.92, r * 0.32, r * 0.36), bone_idx=2)
            col.add(MAT_HOUSECOLOR, box(r * 0.18, r * 0.34, r * 0.2, r * 0.72, r * 0.24, 1.4), bone_idx=2)
            col.add(MAT_HOUSECOLOR, box(r * 0.18, -r * 0.34, r * 0.2, r * 0.72, r * 0.24, 1.4), bone_idx=2)
            col.add(glow, box(r * 0.65, r * 0.34, 0.0, 0.8, r * 0.24, r * 0.26), bone_idx=2)
            col.add(glow, box(r * 0.65, -r * 0.34, 0.0, 0.8, r * 0.24, r * 0.26), bone_idx=2)
        elif shape == "turret_gat":
            # Rotary multi-barrel autocannon
            col.add(MAT_METAL_DARK, box(0.0, 0.0, 0.0, r * 0.45, r * 0.36, r * 0.3), bone_idx=2)
            for oy, oz in ((1.6, 1.2), (1.6, -1.2), (-1.6, 1.2), (-1.6, -1.2)):
                col.add(MAT_DARK_MATTE, cylinder(r * 0.52, oy, oz, 0.9, 0.9, r * 0.78, segs=8, axis="x"), bone_idx=2)
            col.add(MAT_METAL_DARK, cylinder(r * 0.72, 0.0, 0.0, 3.0, 3.0, 2.2, segs=10, axis="x"), bone_idx=2)
        else:
            # Dual stinger tube pod
            for sy in (-r * 0.26, r * 0.26):
                col.add(MAT_DARK_MATTE, cylinder(r * 0.32, sy, 0.0, 2.6, 2.6, r * 1.05, segs=10, axis="x"), bone_idx=2)
                col.add(MAT_HOUSECOLOR, cylinder(r * 0.28, sy, 0.0, 2.9, 2.9, 3.0, segs=10, axis="x"), bone_idx=2)
        # Mandatory MUZZLEFX01 sub-object attached directly to bone 3
        _add_muzzle(col, 3, scale=2.2)

    elif shape == "bunker_coa":
        # Fortified Fire Base with infantry slits + turreted artillery cannon
        pivots = _add_turret_pivots((0.0, 0.0, h * 0.62), (r * 0.14, 0.0, h * 0.14), (r * 1.05, 0.0, 0.0))
        col.add(MAT_CONCRETE, cylinder(0.0, 0.0, h * 0.32, r * 0.96, r * 0.84, h * 0.64, segs=8))
        col.add(MAT_DARK_MATTE, cylinder(0.0, 0.0, h * 0.42, r * 0.88, r * 0.88, 3.0, segs=8))
        col.add(MAT_HOUSECOLOR, cylinder(0.0, 0.0, h * 0.58, r * 0.86, r * 0.82, 2.2, segs=8))
        # Turret ring & cannon
        col.add(hull, sloped_hull(0.0, 0.0, h * 0.1, r * 0.88, r * 0.82, r * 0.68, r * 0.64, h * 0.32), bone_idx=1)
        col.add(MAT_METAL_DARK, cylinder(r * 0.48, 0.0, 0.0, 2.6, 2.1, r * 1.08, segs=10, axis="x"), bone_idx=2)
        col.add(MAT_DARK_MATTE, cylinder(r * 0.96, 0.0, 0.0, 3.0, 2.6, 4.0, segs=10, axis="x"), bone_idx=2)
        _add_muzzle(col, 3, scale=2.6)

    elif shape == "bunker_syn":
        col.add(MAT_CONCRETE, sloped_hull(0.0, 0.0, h * 0.45, r * 1.85, r * 1.65, r * 1.48, r * 1.32, h * 0.9, uv_scale=0.05))
        col.add(MAT_DARK_MATTE, box(0.0, 0.0, h * 0.52, r * 1.62, r * 1.42, 3.2))
        col.add(MAT_HOUSECOLOR, box(0.0, 0.0, h * 0.92, r * 1.5, r * 1.34, 2.2))
        col.add(MAT_METAL_DARK, cylinder(0.0, 0.0, h * 1.06, r * 0.28, r * 0.22, 3.2, segs=8))

    elif shape == "drop_coa":
        col.add(MAT_CONCRETE, cylinder(0.0, 0.0, 1.8, r * 0.98, r * 0.92, 3.6, segs=8))
        col.add(MAT_DARK_MATTE, cylinder(0.0, 0.0, 3.8, r * 0.72, r * 0.72, 0.8, segs=16))
        for i in range(4):
            a = i * math.pi * 0.5 + math.pi * 0.25
            px, py = math.cos(a) * r * 0.76, math.sin(a) * r * 0.76
            col.add(hull, box(px, py, h * 0.44, 5.2, 5.2, h * 0.68))
            col.add(MAT_HOUSECOLOR, box(px, py, h * 0.78, 5.8, 5.8, 2.2))
            col.add(glow, sphere(px, py, h * 0.92, 2.2, segs=8, rings=6))
        _add_crate(col, 0.0, 0.0, 4.2, 10.0, 10.0, 8.0, MAT_WHITE)

    elif shape == "sig_syn":
        col.add(MAT_CONCRETE, box(0.0, 0.0, 1.8, r * 1.75, r * 1.55, 3.6, uv_scale=0.05))
        col.add(hull, box(0.0, 0.0, h * 0.36, r * 1.32, r * 1.12, h * 0.62, uv_scale=0.05))
        col.add(MAT_HOUSECOLOR, box(0.0, 0.0, h * 0.7, r * 1.38, r * 1.18, 2.0))
        # Twin angled cyber dishes + central glowing relay spire
        for sy in (-r * 0.34, r * 0.34):
            d = rotate_y(dish(0.0, 0.0, 0.0, r * 0.26, r * 0.09, segs=12), math.radians(40))
            col.add(MAT_METAL_DARK, translate(d, 0.0, sy, h * 0.9))
        col.add(MAT_METAL_DARK, cylinder(0.0, 0.0, h * 0.98, 1.8, 0.6, h * 0.56, segs=8))
        col.add(glow, sphere(0.0, 0.0, h * 1.24, 3.2, segs=10, rings=6))

    elif shape == "drop_ins":
        # Black Market bazaar
        col.add(MAT_ROCK, box(0.0, 0.0, 1.6, r * 1.82, r * 1.62, 3.2, uv_scale=0.05))
        col.add(hull, box(-r * 0.14, 0.0, h * 0.36, r * 1.28, r * 1.15, h * 0.58, uv_scale=0.05))
        col.add(MAT_HOUSECOLOR, sloped_hull(r * 0.42, 0.0, h * 0.42, r * 0.62, r * 1.18, r * 0.48, r * 1.12, 2.0))
        col.add(MAT_WOOD, box(-r * 0.14, 0.0, h * 0.74, r * 1.36, r * 1.22, 2.0))
        col.add(MAT_METAL_DARK, cylinder(-r * 0.42, r * 0.34, h * 0.96, 5.2, 5.2, h * 0.38, segs=10))
        col.add(MAT_WHITE, dome(-r * 0.42, r * 0.34, h * 1.15, 5.2, segs=10, rings=5, height_scale=0.6))
        _add_crate(col, r * 0.48, r * 0.28, 3.2, 7.0, 6.5, 5.5)
        _add_crate(col, r * 0.48, -r * 0.28, 3.2, 7.0, 6.5, 5.5)

    elif shape == "sw_coa":
        # Orbital Beam Uplink: giant parabolic dish on truss pedestal with glowing core
        col.add(MAT_CONCRETE, cylinder(0.0, 0.0, 2.4, r * 0.98, r * 0.9, 4.8, segs=12))
        col.add(hull, cylinder(0.0, 0.0, h * 0.24, r * 0.72, r * 0.56, h * 0.36, segs=12))
        col.add(MAT_HOUSECOLOR, cylinder(0.0, 0.0, h * 0.42, r * 0.62, r * 0.58, 3.0, segs=12))
        for i in range(4):
            a = i * math.pi * 0.5
            col.add(MAT_METAL_DARK, rotate_z(box(r * 0.46, 0.0, h * 0.56, 4.2, 4.2, h * 0.42), a))
        # Huge upward parabolic dish
        col.add(MAT_WHITE, dish(0.0, 0.0, h * 0.66, r * 0.68, h * 0.32, segs=18, rings=5))
        col.add(MAT_HOUSECOLOR, cylinder(0.0, 0.0, h * 0.95, r * 0.7, r * 0.7, 2.6, segs=18))
        # Emitter needle & glowing plasma sphere at focal point
        for i in range(3):
            a = i * 2.0 * math.pi / 3.0
            strut = rotate_z(rotate_y(cylinder(0.0, 0.0, 0.0, 1.2, 0.9, r * 0.72, segs=6), math.radians(-38)), a)
            col.add(MAT_METAL_DARK, translate(strut, math.cos(a) * r * 0.34, math.sin(a) * r * 0.34, h * 1.04))
        col.add(glow, sphere(0.0, 0.0, h * 1.22, r * 0.14, segs=12, rings=8))

    elif shape == "sw_syn":
        # Ballistic Silo: massive armored blast collar + exposed strategic warhead inside!
        col.add(MAT_CONCRETE, beveled_box(0.0, 0.0, 2.6, r * 1.88, r * 1.88, 5.2, bevel=1.8, uv_scale=0.04))
        col.add(hull, cylinder(0.0, 0.0, h * 0.36, r * 0.86, r * 0.78, h * 0.62, segs=12))
        col.add(MAT_DARK_MATTE, cylinder(0.0, 0.0, h * 0.68, r * 0.56, r * 0.56, 3.0, segs=12))
        col.add(MAT_HOUSECOLOR, cylinder(0.0, 0.0, h * 0.71, r * 0.8, r * 0.76, 3.2, segs=12))
        # Exposed missile inside silo
        col.add(MAT_WHITE, cylinder(0.0, 0.0, h * 0.56, r * 0.22, r * 0.2, h * 0.82, segs=12))
        col.add(MAT_HOUSECOLOR, cylinder(0.0, 0.0, h * 1.08, r * 0.2, 0.0, h * 0.28, segs=12))
        # Side cooling buttresses & hazard glow lights
        for i in range(4):
            a = i * math.pi * 0.5 + math.pi * 0.25
            col.add(MAT_METAL_DARK, rotate_z(sloped_hull(r * 0.76, 0.0, h * 0.34, r * 0.32, 8.0, r * 0.16, 6.0, h * 0.56), a))
            col.add(glow, rotate_z(sphere(r * 0.68, 0.0, h * 0.75, 2.4, segs=8, rings=6), a))

    elif shape == "sw_ins":
        # Rocket Barrage Silo: earthen launch bunker + multi-tube angled missile cluster
        col.add(MAT_ROCK, beveled_box(0.0, 0.0, 2.4, r * 1.9, r * 1.82, 4.8, bevel=1.8, uv_scale=0.04))
        col.add(hull, cylinder(0.0, 0.0, h * 0.28, r * 0.82, r * 0.72, h * 0.42, segs=10))
        col.add(MAT_DARK_MATTE, cylinder(0.0, 0.0, h * 0.5, r * 0.62, r * 0.62, 2.0, segs=10))
        col.add(MAT_HOUSECOLOR, cylinder(0.0, 0.0, h * 0.52, r * 0.74, r * 0.72, 2.6, segs=10))
        # Cluster of 3 ballistic rockets on angled steel gantry
        for ox, oy, rz in ((0.0, 0.0, h * 0.96), (-r * 0.22, r * 0.2, h * 0.88), (-r * 0.22, -r * 0.2, h * 0.88)):
            col.add(MAT_WHITE, cylinder(ox, oy, rz * 0.68, 4.8, 4.4, h * 0.64, segs=10))
            col.add(MAT_HOUSECOLOR, cylinder(ox, oy, rz * 1.08, 4.4, 0.0, h * 0.26, segs=10))
            col.add(MAT_GLOW_GREEN, cylinder(ox, oy, rz * 0.9, 4.7, 4.7, 3.0, segs=10))
        _add_sandbag_wall(col, r * 0.76, 0.0, 4.8, r * 1.0, angle=math.radians(90))

    elif shape == "tunnel_ins":
        # Earthen mound + dark tunnel arch + sandbagged MG turret
        pivots = _add_turret_pivots((0.0, 0.0, h * 0.78), (r * 0.14, 0.0, 2.8), (r * 0.58, 0.0, 0.0))
        col.add(MAT_ROCK, dome(0.0, 0.0, 0.0, r * 0.96, segs=12, rings=5, height_scale=0.6))
        col.add(MAT_WOOD, box(r * 0.62, 0.0, h * 0.34, 6.0, r * 0.66, h * 0.64))
        col.add(MAT_DARK_MATTE, box(r * 0.68, 0.0, h * 0.28, 6.5, r * 0.48, h * 0.52))
        col.add(MAT_HOUSECOLOR, box(r * 0.66, 0.0, h * 0.68, 6.4, r * 0.72, 2.4))
        # Turret MG on mound roof
        col.add(MAT_METAL_DARK, box(0.0, 0.0, 2.4, 7.0, 6.5, 4.6), bone_idx=1)
        col.add(MAT_DARK_MATTE, cylinder(r * 0.28, 0.0, 0.0, 1.3, 1.1, r * 0.64, segs=8, axis="x"), bone_idx=2)
        _add_muzzle(col, 3, scale=1.5)

    elif shape == "trap_ins":
        # Low concealed explosive crate/rock pile
        col.add(MAT_ROCK, dome(0.0, 0.0, 0.0, r * 0.85, segs=8, rings=3, height_scale=0.4))
        col.add(MAT_METAL_DARK, cylinder(0.0, 0.0, h * 0.52, r * 0.28, r * 0.28, h * 0.68, segs=8))
        col.add(MAT_GLOW_RED, sphere(0.0, 0.0, h * 0.95, 1.6, segs=6, rings=4))
        col.add(MAT_HOUSECOLOR, box(r * 0.32, -r * 0.22, h * 0.26, 4.2, 3.6, 3.2))

    else:
        raise ValueError(f"Unknown building shape: {shape!r}")

    return pivots, col


# ---------------------------------------------------------------------------
# Vehicle, Aircraft & Helicopter builders (28 non-infantry units)
# ---------------------------------------------------------------------------

def _build_vehicle_or_air(u: roster.UnitDef) -> Tuple[List[PivotData], PartCollector]:
    hull = SIDE_HULL[u.side]
    glow = SIDE_GLOW[u.side]
    r = u.radius
    h = u.height
    shape = u.shape
    col = PartCollector()
    pivots: List[PivotData] = [PivotData("RootTransform", ROOT_PARENT_IDX)]

    if shape in ("dozer_coa", "dozer_syn"):
        L, W = r * 1.9, r * 1.35
        _add_track_pair(col, L * 0.85, W * 0.42, W * 0.28, h * 0.42)
        col.add(hull, beveled_box(-L * 0.08, 0.0, h * 0.46, L * 0.72, W * 0.68, h * 0.42, bevel=0.5))
        col.add(hull, box(-L * 0.14, 0.0, h * 0.82, L * 0.38, W * 0.58, h * 0.44))
        col.add(MAT_GLASS, box(L * 0.05, 0.0, h * 0.85, 1.4, W * 0.48, h * 0.26))
        col.add(MAT_HOUSECOLOR, box(-L * 0.14, 0.0, h * 1.06, L * 0.42, W * 0.62, 1.1))
        # Hydraulic arms & wide curved front blade
        for sy in (-W * 0.34, W * 0.34):
            col.add(MAT_METAL_DARK, box(L * 0.3, sy, h * 0.3, L * 0.48, 1.6, 1.8))
        blade = sloped_hull(L * 0.56, 0.0, h * 0.34, 2.8, W * 1.28, 1.6, W * 1.26, h * 0.68, front_offset=-1.2)
        col.add(MAT_METAL_DARK, blade)
        col.add(MAT_HOUSECOLOR, box(L * 0.57, 0.0, h * 0.62, 1.4, W * 1.18, 1.3))
        col.add(MAT_GLOW_AMBER, sphere(-L * 0.14, 0.0, h * 1.14, 1.1, segs=6, rings=4))

    elif shape == "vtol_coa":
        # Twin-rotor cargo VTOL with counter-rotating wingtip rotors
        pivots = [
            PivotData("RootTransform", ROOT_PARENT_IDX),
            PivotData("ROTOR", 0, (r * 0.1, r * 0.98, h * 0.82)),
            PivotData("ROTOR02", 0, (r * 0.1, -r * 0.98, h * 0.82)),
        ]
        # Fuselage + cockpit + rear ramp
        col.add(hull, beveled_box(0.0, 0.0, h * 0.48, r * 1.75, r * 0.66, h * 0.56, bevel=1.2))
        col.add(hull, sloped_hull(r * 0.94, 0.0, h * 0.42, r * 0.55, r * 0.54, r * 0.25, r * 0.34, h * 0.42, front_offset=-r * 0.1))
        col.add(MAT_GLASS, box(r * 0.92, 0.0, h * 0.52, r * 0.28, r * 0.4, h * 0.2))
        col.add(MAT_HOUSECOLOR, box(-r * 0.65, 0.0, h * 0.82, r * 0.32, r * 0.88, 1.4))
        # High wing + twin tail fins
        col.add(hull, box(r * 0.1, 0.0, h * 0.72, r * 0.46, r * 2.05, h * 0.14))
        for s in (-1.0, 1.0):
            col.add(MAT_METAL_DARK, cylinder(r * 0.1, s * r * 0.98, h * 0.66, r * 0.18, r * 0.16, h * 0.46, segs=10))
            col.add(hull, box(-r * 0.76, s * r * 0.42, h * 0.96, r * 0.28, 1.0, h * 0.48))
        # Spinning rotor blades attached to ROTOR & ROTOR02
        for bidx in (1, 2):
            col.add(MAT_METAL_DARK, cylinder(0.0, 0.0, 0.8, 1.2, 0.8, 2.0, segs=8), bone_idx=bidx)
            col.add(MAT_DARK_MATTE, box(0.0, 0.0, 1.4, r * 1.42, 1.5, 0.4), bone_idx=bidx)
            col.add(MAT_DARK_MATTE, box(0.0, 0.0, 1.4, 1.5, r * 1.42, 0.4), bone_idx=bidx)

    elif shape == "air_heli_coa":
        # Attack gunship with main rotor, tail rotor, stub wings & nose gun muzzle
        pivots = [
            PivotData("RootTransform", ROOT_PARENT_IDX),
            PivotData("ROTOR", 0, (r * 0.08, 0.0, h * 0.88)),
            PivotData("TAILROTOR", 0, (-r * 1.22, r * 0.14, h * 0.72)),
            PivotData("MUZZLEFX01", 0, (r * 1.15, 0.0, h * 0.26)),
        ]
        col.add(hull, beveled_box(r * 0.12, 0.0, h * 0.46, r * 1.38, r * 0.46, h * 0.44, bevel=0.8))
        col.add(MAT_GLASS, sloped_hull(r * 0.65, 0.0, h * 0.56, r * 0.62, r * 0.34, r * 0.34, r * 0.26, h * 0.26))
        col.add(hull, sloped_hull(-r * 0.82, 0.0, h * 0.52, r * 0.92, r * 0.22, r * 0.9, r * 0.12, h * 0.22))
        col.add(MAT_HOUSECOLOR, box(-r * 1.2, 0.0, h * 0.72, r * 0.24, 0.9, h * 0.5))
        # Stub wings & rocket pods
        col.add(hull, swept_wing(r * 0.62, r * 0.34, r * 0.22, 1.0, r * 0.1, side=1))
        col.add(hull, swept_wing(r * 0.62, r * 0.34, r * 0.22, 1.0, r * 0.1, side=-1))
        for s in (-1.0, 1.0):
            col.add(MAT_METAL_DARK, cylinder(r * 0.04, s * r * 0.48, h * 0.3, 1.4, 1.4, r * 0.46, segs=8, axis="x"))
            col.add(MAT_DARK_MATTE, box(r * 0.14, s * r * 0.28, 1.0, r * 0.82, 0.9, 0.9))
        # Main rotor (bone 1) & tail rotor (bone 2)
        col.add(MAT_METAL_DARK, cylinder(0.0, 0.0, 0.0, 1.4, 1.0, 2.4, segs=8), bone_idx=1)
        col.add(MAT_DARK_MATTE, box(0.0, 0.0, 0.8, r * 2.15, 1.5, 0.35), bone_idx=1)
        col.add(MAT_DARK_MATTE, box(0.0, 0.0, 0.8, 1.5, r * 2.15, 0.35), bone_idx=1)
        col.add(MAT_DARK_MATTE, box(0.0, 0.0, 0.0, r * 0.46, 0.4, 0.9), bone_idx=2)
        col.add(MAT_DARK_MATTE, box(0.0, 0.0, 0.0, 0.9, 0.4, r * 0.46), bone_idx=2)
        # Nose gun barrel + muzzle
        col.add(MAT_DARK_MATTE, cylinder(r * 0.95, 0.0, h * 0.26, 0.7, 0.6, r * 0.38, segs=6, axis="x"))
        _add_muzzle(col, 3, scale=1.2)

    elif shape in ("air_jet_coa", "air_jet_syn"):
        is_syn = shape == "air_jet_syn"
        pivots = [
            PivotData("RootTransform", ROOT_PARENT_IDX),
            PivotData("MUZZLEFX01", 0, (r * 0.4, 0.0, h * 0.26)),
        ]
        # Sleek fuselage
        col.add(hull, sloped_hull(0.0, 0.0, h * 0.44, r * 1.95, r * 0.44, r * 1.65, r * 0.36, h * 0.36, front_offset=-r * 0.1))
        col.add(hull, cylinder(r * 1.05, 0.0, h * 0.42, r * 0.2, 0.2, r * 0.64, segs=10, axis="x"))
        col.add(MAT_GLASS, sloped_hull(r * 0.45, 0.0, h * 0.66, r * 0.68, r * 0.24, r * 0.38, r * 0.16, h * 0.24))
        # Swept main wings
        span = r * 1.08
        for s in (1, -1):
            w = translate(swept_wing(span, r * 0.92, r * 0.26, 1.0, r * 0.56, side=s), -r * 0.08, s * r * 0.18, h * 0.42)
            col.add(hull, w)
            # Tailplanes & canted twin vertical stabilizers
            tp = translate(swept_wing(r * 0.46, r * 0.42, r * 0.16, 0.7, r * 0.22, side=s), -r * 0.78, s * r * 0.16, h * 0.42)
            col.add(hull, tp)
            fin = rotate_x(swept_wing(h * 0.56, r * 0.42, r * 0.18, 0.7, r * 0.24, side=1), s * math.radians(72))
            col.add(MAT_HOUSECOLOR, translate(fin, -r * 0.76, s * r * 0.22, h * 0.54))
            # Wingtip missiles
            col.add(MAT_WHITE, cylinder(-r * 0.22, s * (r * 0.18 + span * 0.68), h * 0.32, 0.7, 0.5, r * 0.48, segs=8, axis="x"))
            # Jet exhaust glow
            col.add(MAT_METAL_DARK, cylinder(-r * 0.96, s * r * 0.12, h * 0.42, r * 0.11, r * 0.1, r * 0.26, segs=10, axis="x"))
            col.add(glow, cylinder(-r * 1.08, s * r * 0.12, h * 0.42, r * 0.08, 0.2, 2.0, segs=8, axis="x"))
        if is_syn:
            # Forward canards distinguish Syndicate Kestrel interceptor
            for s in (1, -1):
                can = translate(swept_wing(r * 0.34, r * 0.26, r * 0.12, 0.55, r * 0.14, side=s), r * 0.52, s * r * 0.18, h * 0.44)
                col.add(MAT_HOUSECOLOR, can)
        _add_muzzle(col, 1, scale=1.1)

    elif shape == "air_stealth_coa":
        # Delta flying-wing stealth bomber
        pivots = [
            PivotData("RootTransform", ROOT_PARENT_IDX),
            PivotData("MUZZLEFX01", 0, (r * 0.1, 0.0, h * 0.24)),
        ]
        col.add(MAT_DARK_MATTE, sloped_hull(r * 0.05, 0.0, h * 0.45, r * 1.48, r * 0.72, r * 0.92, r * 0.42, h * 0.34, front_offset=r * 0.12))
        col.add(MAT_GLASS, sloped_hull(r * 0.38, 0.0, h * 0.62, r * 0.54, r * 0.36, r * 0.26, r * 0.24, h * 0.14))
        for s in (1, -1):
            w = translate(swept_wing(r * 1.32, r * 1.18, r * 0.24, 1.35, r * 0.98, side=s), -r * 0.05, s * r * 0.18, h * 0.42)
            col.add(MAT_DARK_MATTE, w)
            # Subtle housecolor leading stripe
            st = translate(swept_wing(r * 0.56, r * 0.24, r * 0.14, 0.6, r * 0.42, side=s), r * 0.32, s * r * 0.42, h * 0.48)
            col.add(MAT_HOUSECOLOR, st)
            col.add(glow, box(-r * 0.48, s * r * 0.28, h * 0.42, 1.2, r * 0.22, 0.9))
        _add_muzzle(col, 1, scale=1.0)

    elif shape == "veh_med_coa":
        L, W = r * 2.0, r * 1.2
        _add_wheel_pair(col, L * 0.32, W * 0.48, h * 0.26, 2.2)
        _add_wheel_pair(col, -L * 0.3, W * 0.48, h * 0.26, 2.2)
        col.add(MAT_WHITE, beveled_box(-L * 0.1, 0.0, h * 0.64, L * 0.68, W * 0.88, h * 0.72, bevel=0.6))
        col.add(hull, sloped_hull(L * 0.34, 0.0, h * 0.52, L * 0.34, W * 0.82, L * 0.26, W * 0.78, h * 0.52))
        col.add(MAT_GLASS, box(L * 0.45, 0.0, h * 0.68, 1.4, W * 0.68, h * 0.22))
        # Red Cross emblem on roof & sides
        col.add(MAT_CROSS_RED, box(-L * 0.1, 0.0, h * 1.02, 5.2, 1.6, 0.6))
        col.add(MAT_CROSS_RED, box(-L * 0.1, 0.0, h * 1.02, 1.6, 5.2, 0.6))
        col.add(MAT_HOUSECOLOR, box(-L * 0.1, 0.0, h * 0.48, L * 0.7, W * 0.91, 1.2))
        col.add(glow, box(L * 0.22, 0.0, h * 1.05, 1.6, W * 0.42, 1.2))

    elif shape == "veh_truck_syn":
        L, W = r * 2.1, r * 1.22
        _add_wheel_pair(col, L * 0.34, W * 0.48, h * 0.27, 2.3)
        _add_wheel_pair(col, -L * 0.08, W * 0.48, h * 0.27, 2.3)
        _add_wheel_pair(col, -L * 0.36, W * 0.48, h * 0.27, 2.3)
        col.add(hull, box(L * 0.3, 0.0, h * 0.62, L * 0.34, W * 0.82, h * 0.66))
        col.add(MAT_GLASS, box(L * 0.47, 0.0, h * 0.74, 1.2, W * 0.68, h * 0.22))
        col.add(MAT_HOUSECOLOR, box(L * 0.3, 0.0, h * 0.98, L * 0.36, W * 0.86, 1.0))
        # Flatbed cargo bay with crates
        col.add(MAT_METAL_DARK, box(-L * 0.18, 0.0, h * 0.4, L * 0.64, W * 0.9, h * 0.18))
        _add_crate(col, -L * 0.06, 0.0, h * 0.49, 6.8, W * 0.68, h * 0.46)
        _add_crate(col, -L * 0.32, 0.0, h * 0.49, 6.2, W * 0.66, h * 0.4)

    elif shape == "veh_jam_ins":
        L, W = r * 2.0, r * 1.22
        _add_wheel_pair(col, L * 0.32, W * 0.48, h * 0.25, 2.2)
        _add_wheel_pair(col, -L * 0.3, W * 0.48, h * 0.25, 2.2)
        col.add(hull, beveled_box(0.0, 0.0, h * 0.58, L * 0.86, W * 0.86, h * 0.68, bevel=0.7))
        col.add(MAT_GLASS, box(L * 0.41, 0.0, h * 0.72, 1.4, W * 0.66, h * 0.22))
        col.add(MAT_HOUSECOLOR, box(-L * 0.08, 0.0, h * 0.94, L * 0.62, W * 0.88, 1.1))
        # Radar jammer dish + twin whip antennas
        col.add(MAT_METAL_DARK, cylinder(-L * 0.12, 0.0, h * 1.08, 1.3, 1.0, 2.6, segs=8))
        d = rotate_y(dish(0.0, 0.0, 0.0, r * 0.34, r * 0.12, segs=10), math.radians(48))
        col.add(MAT_WHITE, translate(d, -L * 0.12, 0.0, h * 1.22))
        col.add(glow, sphere(-L * 0.12, 0.0, h * 1.34, 1.4, segs=6, rings=4))
        col.add(MAT_METAL_DARK, cylinder(-L * 0.34, W * 0.32, h * 1.28, 0.3, 0.18, h * 0.75, segs=6))

    elif shape in ("veh_buggy_coa", "veh_tech_ins"):
        L, W = r * 2.0, r * 1.22
        is_ins = shape == "veh_tech_ins"
        pivots = _add_turret_pivots((-L * 0.12, 0.0, h * 0.82), (0.0, 0.0, 1.8), (r * 0.78, 0.0, 0.0))
        _add_wheel_pair(col, L * 0.32, W * 0.48, h * 0.26, 2.2)
        _add_wheel_pair(col, -L * 0.3, W * 0.48, h * 0.26, 2.2)
        if not is_ins:
            # Coalition armored Recon Buggy (Humvee silhouette)
            col.add(hull, sloped_hull(0.0, 0.0, h * 0.44, L * 0.92, W * 0.86, L * 0.82, W * 0.82, h * 0.36))
            col.add(hull, box(-L * 0.06, 0.0, h * 0.7, L * 0.56, W * 0.78, h * 0.28))
            col.add(MAT_GLASS, box(L * 0.22, 0.0, h * 0.72, 1.2, W * 0.66, h * 0.18))
            col.add(MAT_HOUSECOLOR, box(-L * 0.1, 0.0, h * 0.86, L * 0.58, W * 0.82, 0.9))
        else:
            # Insurgent pickup Technical with open bed & rollbar
            col.add(hull, box(0.0, 0.0, h * 0.4, L * 0.94, W * 0.84, h * 0.28))
            col.add(hull, box(L * 0.12, 0.0, h * 0.68, L * 0.34, W * 0.78, h * 0.34))
            col.add(MAT_GLASS, box(L * 0.28, 0.0, h * 0.72, 1.1, W * 0.68, h * 0.18))
            col.add(MAT_HOUSECOLOR, box(L * 0.12, 0.0, h * 0.86, L * 0.36, W * 0.82, 0.9))
            col.add(MAT_METAL_DARK, box(-L * 0.24, 0.0, h * 0.66, L * 0.42, W * 0.78, h * 0.2))
        # Turret ring + MG
        col.add(MAT_METAL_DARK, cylinder(0.0, 0.0, 1.2, 3.0, 2.8, 2.2, segs=8), bone_idx=1)
        col.add(MAT_DARK_MATTE, box(0.0, 0.0, 0.0, 4.2, 2.6, 2.2), bone_idx=2)
        col.add(MAT_DARK_MATTE, cylinder(r * 0.42, 0.0, 0.0, 0.7, 0.6, r * 0.68, segs=6, axis="x"), bone_idx=2)
        _add_muzzle(col, 3, scale=1.1)

    elif shape in ("veh_quad_ins", "veh_buggy_ins", "veh_chem_ins"):
        L, W = r * 2.0, r * 1.26
        pivots = _add_turret_pivots((-L * 0.18, 0.0, h * 0.66), (0.0, 0.0, 2.4), (r * 0.75, 0.0, 0.0))
        _add_wheel_pair(col, L * 0.32, W * 0.48, h * 0.26, 2.2)
        _add_wheel_pair(col, -L * 0.3, W * 0.48, h * 0.26, 2.2)
        col.add(hull, box(0.0, 0.0, h * 0.42, L * 0.94, W * 0.84, h * 0.3))
        col.add(hull, box(L * 0.22, 0.0, h * 0.68, L * 0.34, W * 0.78, h * 0.32))
        col.add(MAT_GLASS, box(L * 0.38, 0.0, h * 0.72, 1.0, W * 0.66, h * 0.18))
        col.add(MAT_HOUSECOLOR, box(L * 0.22, 0.0, h * 0.86, L * 0.36, W * 0.82, 0.9))
        # Turret mount (bone 1) & specialized weapon (bone 2)
        col.add(MAT_METAL_DARK, cylinder(0.0, 0.0, 1.4, 3.8, 3.4, 2.4, segs=8), bone_idx=1)
        if shape == "veh_quad_ins":
            col.add(MAT_METAL_DARK, box(-0.6, 0.0, 0.0, 4.8, 5.2, 3.2), bone_idx=2)
            for oy, oz in ((1.6, 1.0), (1.6, -1.0), (-1.6, 1.0), (-1.6, -1.0)):
                col.add(MAT_DARK_MATTE, cylinder(r * 0.4, oy, oz, 0.55, 0.5, r * 0.66, segs=6, axis="x"), bone_idx=2)
        elif shape == "veh_buggy_ins":
            col.add(MAT_METAL_DARK, box(0.8, 0.0, 0.6, r * 0.72, r * 0.58, r * 0.44), bone_idx=2)
            col.add(MAT_HOUSECOLOR, box(0.8, 0.0, r * 0.32, r * 0.62, r * 0.52, 1.2), bone_idx=2)
            col.add(glow, box(r * 0.42, 0.0, 0.6, 0.8, r * 0.48, r * 0.32), bone_idx=2)
        else:
            # Chemical mortar + green tank
            col.add(MAT_GLOW_GREEN, cylinder(-1.2, 0.0, 0.0, 2.6, 2.6, 6.2, segs=10, axis="y"), bone_idx=1)
            col.add(MAT_METAL_DARK, cylinder(r * 0.25, 0.0, 0.8, 2.2, 1.8, r * 0.68, segs=10, axis="x"), bone_idx=2)
        _add_muzzle(col, 3, scale=1.3)

    elif shape in ("veh_mlrs_coa", "veh_scud_ins"):
        # Long 6x6 / 8x8 missile launcher truck
        L, W = r * 2.1, r * 1.15
        pivots = _add_turret_pivots((-L * 0.12, 0.0, h * 0.66), (-1.0, 0.0, 2.4), (r * 0.92, 0.0, 2.2))
        for fx in (L * 0.36, -L * 0.02, -L * 0.34):
            _add_wheel_pair(col, fx, W * 0.48, h * 0.24, 2.2)
        col.add(hull, box(0.0, 0.0, h * 0.4, L * 0.96, W * 0.82, h * 0.26))
        col.add(hull, box(L * 0.3, 0.0, h * 0.68, L * 0.32, W * 0.78, h * 0.38))
        col.add(MAT_GLASS, box(L * 0.46, 0.0, h * 0.72, 1.2, W * 0.68, h * 0.2))
        col.add(MAT_HOUSECOLOR, box(L * 0.3, 0.0, h * 0.88, L * 0.34, W * 0.82, 1.0))
        # Turntable (bone 1) + angled missile pod / ballistic rocket (bone 2)
        col.add(MAT_METAL_DARK, cylinder(0.0, 0.0, 1.0, 4.6, 4.2, 2.0, segs=10), bone_idx=1)
        if shape == "veh_mlrs_coa":
            pod = rotate_y(box(r * 0.2, 0.0, 1.2, r * 1.15, W * 0.56, h * 0.38), math.radians(-18))
            col.add(MAT_METAL_DARK, pod, bone_idx=2)
            col.add(MAT_HOUSECOLOR, rotate_y(box(r * 0.2, 0.0, 3.2, r * 0.96, W * 0.48, 1.2), math.radians(-18)), bone_idx=2)
            col.add(glow, rotate_y(box(r * 0.76, 0.0, 1.2, 1.0, W * 0.46, h * 0.26), math.radians(-18)), bone_idx=2)
        else:
            body = rotate_y(cylinder(r * 0.16, 0.0, 1.6, 2.8, 2.5, r * 1.48, segs=10, axis="x"), math.radians(-22))
            nose = rotate_y(cylinder(r * 0.96, 0.0, 1.6, 2.5, 0.2, r * 0.46, segs=10, axis="x"), math.radians(-22))
            col.add(MAT_WHITE, body, bone_idx=2)
            col.add(MAT_HOUSECOLOR, nose, bone_idx=2)
            col.add(MAT_GLOW_GREEN, rotate_y(cylinder(r * 0.52, 0.0, 1.6, 2.85, 2.85, 2.4, segs=10, axis="x"), math.radians(-22)), bone_idx=2)
        _add_muzzle(col, 3, scale=1.7)

    elif shape in (
        "veh_tank_coa", "veh_htank_coa", "veh_tank_syn", "veh_ovl_syn",
        "veh_ltank_ins", "veh_htank_ins", "veh_gat_syn", "veh_flame_syn",
        "veh_arty_syn", "veh_ecm_syn", "veh_crawl_syn",
    ):
        is_ovl = shape == "veh_ovl_syn"
        is_heavy = shape in ("veh_htank_coa", "veh_htank_ins", "veh_ovl_syn")
        L = r * (2.05 if is_ovl else 1.98)
        W = r * (1.42 if is_ovl else 1.28)
        turret_z = h * (0.62 if is_ovl else 0.58)
        barrel_len = r * (1.12 if is_heavy else (0.98 if shape == "veh_arty_syn" else 0.88))
        pivots = _add_turret_pivots((0.0, 0.0, turret_z), (r * 0.18, 0.0, h * 0.14), (barrel_len, 0.0, 0.0))

        # Tracks & sloped armored hull (bone 0)
        _add_track_pair(col, L * 0.92, W * 0.42, W * (0.28 if is_ovl else 0.25), h * 0.44)
        col.add(hull, sloped_hull(0.0, 0.0, h * 0.42, L * 0.9, W * 0.72, L * 0.76, W * 0.64, h * 0.38, front_offset=-L * 0.06))
        col.add(MAT_HOUSECOLOR, box(-L * 0.08, 0.0, h * 0.62, L * 0.56, W * 0.66, 0.9))
        if shape == "veh_flame_syn":
            # Twin pressurized fuel tanks on hull flanks
            for sy in (-W * 0.38, W * 0.38):
                col.add(MAT_GLOW_RED, cylinder(-L * 0.1, sy, h * 0.58, 2.2, 2.2, L * 0.5, segs=10, axis="x"))
        if shape == "veh_arty_syn":
            # Rear recoil spades
            for sy in (-W * 0.28, W * 0.28):
                col.add(MAT_METAL_DARK, box(-L * 0.48, sy, h * 0.2, 3.2, 2.4, h * 0.32))
        if shape == "veh_crawl_syn":
            # Extended passenger hull box
            col.add(hull, beveled_box(-L * 0.04, 0.0, h * 0.66, L * 0.78, W * 0.72, h * 0.44, bevel=0.8))

        # Turret body (bone 1)
        if shape == "veh_tank_syn":
            col.add(hull, dome(0.0, 0.0, -0.4, r * 0.42, segs=12, rings=5, height_scale=0.68), bone_idx=1)
        elif shape == "veh_ovl_syn":
            col.add(hull, sloped_hull(-0.6, 0.0, h * 0.16, r * 1.15, r * 1.0, r * 0.94, r * 0.86, h * 0.38), bone_idx=1)
            col.add(MAT_HOUSECOLOR, box(-r * 0.2, 0.0, h * 0.36, r * 0.7, r * 0.78, 1.8), bone_idx=1)
            col.add(MAT_METAL_DARK, cylinder(-r * 0.32, 0.0, h * 0.52, 2.0, 1.6, h * 0.3, segs=8), bone_idx=1)
            col.add(glow, sphere(-r * 0.32, 0.0, h * 0.68, 2.2, segs=8, rings=6), bone_idx=1)
        elif shape == "veh_crawl_syn":
            col.add(MAT_METAL_DARK, cylinder(0.0, 0.0, h * 0.18, r * 0.24, r * 0.22, h * 0.22, segs=8), bone_idx=1)
        else:
            col.add(hull, sloped_hull(-0.8, 0.0, h * 0.14, r * 0.86, r * 0.76, r * 0.68, r * 0.6, h * 0.3), bone_idx=1)
            col.add(MAT_HOUSECOLOR, box(-r * 0.18, 0.0, h * 0.3, r * 0.5, r * 0.58, 1.1), bone_idx=1)

        # Elevating weapon (bone 2)
        if is_ovl:
            for sy in (-r * 0.22, r * 0.22):
                col.add(MAT_METAL_DARK, cylinder(barrel_len * 0.45, sy, 0.0, 1.8, 1.5, barrel_len * 0.96, segs=10, axis="x"), bone_idx=2)
                col.add(MAT_DARK_MATTE, cylinder(barrel_len * 0.9, sy, 0.0, 2.2, 1.9, 3.0, segs=10, axis="x"), bone_idx=2)
            _add_muzzle(col, 3, scale=2.1)
        elif shape == "veh_gat_syn":
            col.add(MAT_METAL_DARK, box(0.0, 0.0, 0.0, 4.2, 3.8, 2.8), bone_idx=2)
            for oy, oz in ((1.1, 0.8), (1.1, -0.8), (-1.1, 0.8), (-1.1, -0.8)):
                col.add(MAT_DARK_MATTE, cylinder(barrel_len * 0.46, oy, oz, 0.55, 0.55, barrel_len * 0.88, segs=6, axis="x"), bone_idx=2)
            _add_muzzle(col, 3, scale=1.3)
        elif shape == "veh_flame_syn":
            col.add(MAT_METAL_DARK, cylinder(barrel_len * 0.4, 0.0, 0.0, 1.8, 1.4, barrel_len * 0.82, segs=10, axis="x"), bone_idx=2)
            col.add(MAT_GLOW_AMBER, cylinder(barrel_len * 0.8, 0.0, 0.0, 2.1, 2.3, 2.2, segs=10, axis="x"), bone_idx=2)
            _add_muzzle(col, 3, scale=1.6)
        elif shape == "veh_ecm_syn":
            d = rotate_y(dish(0.0, 0.0, 0.0, r * 0.34, r * 0.14, segs=12), math.radians(78))
            col.add(MAT_METAL_DARK, translate(d, r * 0.18, 0.0, 0.4), bone_idx=2)
            col.add(MAT_GLOW_RED, sphere(barrel_len * 0.45, 0.0, 0.4, 2.0, segs=8, rings=6), bone_idx=2)
            _add_muzzle(col, 3, scale=1.2)
        elif shape == "veh_arty_syn":
            bmesh = rotate_y(cylinder(barrel_len * 0.46, 0.0, 1.2, 1.9, 1.4, barrel_len * 1.05, segs=10, axis="x"), math.radians(-18))
            col.add(MAT_METAL_DARK, bmesh, bone_idx=2)
            _add_muzzle(col, 3, scale=1.8)
        elif shape == "veh_crawl_syn":
            col.add(MAT_DARK_MATTE, cylinder(barrel_len * 0.36, 0.0, 0.0, 0.65, 0.55, barrel_len * 0.72, segs=6, axis="x"), bone_idx=2)
            _add_muzzle(col, 3, scale=1.0)
        else:
            b_rad = 1.45 if is_heavy else 1.15
            col.add(MAT_METAL_DARK, cylinder(barrel_len * 0.45, 0.0, 0.0, b_rad, b_rad * 0.85, barrel_len * 0.96, segs=10, axis="x"), bone_idx=2)
            col.add(MAT_DARK_MATTE, cylinder(barrel_len * 0.9, 0.0, 0.0, b_rad * 1.25, b_rad * 1.1, 2.2, segs=8, axis="x"), bone_idx=2)
            _add_muzzle(col, 3, scale=1.6 if is_heavy else 1.3)

    else:
        raise ValueError(f"Unknown unit shape: {shape!r}")

    return pivots, col


# ---------------------------------------------------------------------------
# Infantry & Hero articulated 9-bone rigs + 4 uncompressed animations
# ---------------------------------------------------------------------------

def _infantry_pivots(h: float, weap_len: float) -> List[PivotData]:
    return [
        PivotData("RootTransform", ROOT_PARENT_IDX, (0.0, 0.0, 0.0)),
        PivotData("PELVIS", 0, (0.0, 0.0, h * 0.44)),
        PivotData("TORSO", 1, (0.0, 0.0, h * 0.08)),
        PivotData("HEAD", 2, (0.0, 0.0, h * 0.30)),
        PivotData("ARM_L", 2, (0.0, h * 0.16, h * 0.24)),
        PivotData("ARM_R", 2, (0.0, -h * 0.16, h * 0.24)),
        PivotData("LEG_L", 1, (0.0, h * 0.085, -h * 0.02)),
        PivotData("LEG_R", 1, (0.0, -h * 0.085, -h * 0.02)),
        PivotData("MUZZLEFX01", 5, (weap_len, 0.0, -h * 0.04)),
    ]


def _build_infantry(u: roster.UnitDef) -> Tuple[List[PivotData], PartCollector]:
    hull = SIDE_HULL[u.side]
    glow = SIDE_GLOW[u.side]
    h = u.height
    shape = u.shape
    is_at = shape.endswith("_at")
    is_hero = u.is_hero
    is_work = shape == "inf_ins_work"
    is_sab = shape == "inf_ins_sab"

    weap_len = h * (0.52 if is_hero else (0.48 if is_at else 0.40))
    pivots = _infantry_pivots(h, weap_len)
    col = PartCollector()

    # Bone 1: PELVIS (belt/waist)
    col.add(hull, box(0.0, 0.0, 0.0, h * 0.16, h * 0.26, h * 0.12), bone_idx=1)
    col.add(MAT_DARK_MATTE, box(0.0, 0.0, h * 0.04, h * 0.175, h * 0.275, h * 0.045), bone_idx=1)

    # Bone 2: TORSO (armor vest + team-color shoulder stripe + backpack)
    col.add(hull, beveled_box(0.0, 0.0, h * 0.14, h * 0.20, h * 0.30, h * 0.28, bevel=0.18), bone_idx=2)
    col.add(MAT_HOUSECOLOR, box(0.0, 0.0, h * 0.24, h * 0.22, h * 0.34, h * 0.08), bone_idx=2)
    if is_at or is_sab or is_work:
        col.add(MAT_DARK_MATTE if not is_work else MAT_WOOD, box(-h * 0.14, 0.0, h * 0.15, h * 0.12, h * 0.22, h * 0.22), bone_idx=2)
    elif is_hero:
        col.add(MAT_DARK_MATTE, sloped_hull(-h * 0.13, 0.0, h * 0.02, h * 0.08, h * 0.26, h * 0.06, h * 0.22, h * 0.44), bone_idx=2)

    # Bone 3: HEAD (face + faction helmet/headgear)
    col.add(MAT_SKIN, sphere(0.0, 0.0, h * 0.09, h * 0.095, segs=10, rings=6), bone_idx=3)
    if u.side == "America":
        col.add(MAT_HOUSECOLOR, dome(0.0, 0.0, h * 0.09, h * 0.115, segs=10, rings=5, height_scale=0.95), bone_idx=3)
        col.add(MAT_GLASS, box(h * 0.09, 0.0, h * 0.09, h * 0.05, h * 0.12, h * 0.045), bone_idx=3)
    elif u.side == "China":
        col.add(hull, dome(0.0, 0.0, h * 0.09, h * 0.118, segs=10, rings=5, height_scale=0.92), bone_idx=3)
        col.add(MAT_HOUSECOLOR, box(h * 0.08, 0.0, h * 0.16, h * 0.06, h * 0.08, h * 0.045), bone_idx=3)
        if is_hero:
            col.add(glow, box(h * 0.09, 0.0, h * 0.09, h * 0.05, h * 0.12, h * 0.04), bone_idx=3)
    else:
        col.add(MAT_CLOTH_SAND if not is_sab else MAT_DARK_MATTE, dome(0.0, 0.0, h * 0.08, h * 0.112, segs=10, rings=5, height_scale=0.9), bone_idx=3)
        col.add(MAT_HOUSECOLOR, cylinder(0.0, 0.0, h * 0.12, h * 0.115, h * 0.115, h * 0.04, segs=10), bone_idx=3)

    # Bone 4: ARM_L
    col.add(hull, box(h * 0.06, 0.0, -h * 0.12, h * 0.09, h * 0.09, h * 0.24), bone_idx=4)
    col.add(MAT_SKIN, sphere(h * 0.06, 0.0, -h * 0.24, h * 0.045, segs=6, rings=4), bone_idx=4)

    # Bone 5: ARM_R + Weapon
    col.add(hull, box(h * 0.08, 0.0, -h * 0.08, h * 0.09, h * 0.09, h * 0.22), bone_idx=5)
    col.add(MAT_SKIN, sphere(h * 0.12, 0.0, -h * 0.14, h * 0.045, segs=6, rings=4), bone_idx=5)
    if is_at:
        # Shoulder-mounted missile tube / RPG
        col.add(MAT_METAL_DARK, cylinder(weap_len * 0.36, 0.0, -h * 0.02, h * 0.055, h * 0.05, weap_len * 1.12, segs=8, axis="x"), bone_idx=5)
        col.add(MAT_HOUSECOLOR, cylinder(weap_len * 0.94, 0.0, -h * 0.02, h * 0.068, h * 0.02, h * 0.14, segs=8, axis="x"), bone_idx=5)
    elif is_work:
        col.add(MAT_WOOD, box(weap_len * 0.45, 0.0, -h * 0.08, weap_len * 0.85, h * 0.045, h * 0.045), bone_idx=5)
        col.add(MAT_METAL_DARK, box(weap_len * 0.82, 0.0, -h * 0.08, h * 0.12, h * 0.12, h * 0.08), bone_idx=5)
    elif is_hero and u.side == "China":
        col.add(MAT_DARK_MATTE, box(weap_len * 0.44, 0.0, -h * 0.04, weap_len * 0.82, h * 0.055, h * 0.08), bone_idx=5)
        col.add(glow, box(weap_len * 0.72, 0.0, -h * 0.04, h * 0.16, h * 0.06, h * 0.05), bone_idx=5)
    else:
        col.add(MAT_DARK_MATTE, box(weap_len * 0.42, 0.0, -h * 0.04, weap_len * 0.88, h * 0.048, h * 0.072), bone_idx=5)
        if is_hero:
            col.add(MAT_METAL_DARK, cylinder(weap_len * 0.35, 0.0, h * 0.02, h * 0.025, h * 0.025, h * 0.18, segs=6, axis="x"), bone_idx=5)

    # Bone 6 & 7: LEG_L, LEG_R
    for bidx in (6, 7):
        col.add(hull, box(0.0, 0.0, -h * 0.19, h * 0.105, h * 0.105, h * 0.34), bone_idx=bidx)
        col.add(MAT_DARK_MATTE, box(h * 0.04, 0.0, -h * 0.38, h * 0.16, h * 0.11, h * 0.08), bone_idx=bidx)

    # Bone 8: Mandatory MUZZLEFX01 sub-object
    _add_muzzle(col, 8, scale=0.45)

    return pivots, col


def anim_clip_name(model_name: str, tag: str) -> str:
    """Return a <=15-char W3D animation name matching W3dAnimHeaderStruct.Name."""
    full = f"{model_name}_{tag}"
    if len(full) <= 15:
        return full
    return f"{model_name}_{tag[:3]}"


def _write_infantry_anims(out_w3d: Path, model_name: str, h: float) -> List[str]:
    """Emit uncompressed IDLA/WLKA/FIRA/DIEA animations for an infantry rig."""
    # Bone indices: 0 Root, 1 PELVIS, 2 TORSO, 3 HEAD, 4 ARM_L, 5 ARM_R, 6 LEG_L, 7 LEG_R, 8 MUZZLEFX01
    written: List[str] = []

    # 1. IDLA (24 frames @ 20 fps) — breathing & subtle look-around
    nf = 24
    ts = [i / nf for i in range(nf)]
    torso_z = [0.02 * h * math.sin(2.0 * math.pi * t) for t in ts]
    head_q = [_quat_z(0.14 * math.sin(2.0 * math.pi * t)) for t in ts]
    arm_r_q = [_quat_y(0.05 * math.sin(2.0 * math.pi * t)) for t in ts]
    arm_l_q = [_quat_y(-0.04 * math.sin(2.0 * math.pi * t)) for t in ts]
    anim_idla = anim_clip_name(model_name, "IDLA")
    write_animation(
        out_w3d / f"{anim_idla}.w3d",
        anim_idla,
        model_name,
        nf,
        20,
        [
            AnimChannelData(0, nf - 1, 2, ANIM_CHANNEL_Z, torso_z),
            AnimChannelData(0, nf - 1, 3, ANIM_CHANNEL_Q, _flatten_quats(head_q)),
            AnimChannelData(0, nf - 1, 4, ANIM_CHANNEL_Q, _flatten_quats(arm_l_q)),
            AnimChannelData(0, nf - 1, 5, ANIM_CHANNEL_Q, _flatten_quats(arm_r_q)),
        ],
        [BitChannelData(0, nf - 1, 8, [False] * nf, default_val=False, channel_type=BIT_CHANNEL_VIS)],
    )
    written.append(f"{anim_idla}.w3d")

    # 2. WLKA (16 frames @ 24 fps) — crisp walk cycle
    nf = 16
    ts = [i / nf for i in range(nf)]
    pelvis_z = [0.035 * h * abs(math.sin(2.0 * math.pi * t)) for t in ts]
    torso_q = [_quat_y(0.10) for _ in ts]
    leg_l_q = [_quat_y(0.55 * math.sin(2.0 * math.pi * t)) for t in ts]
    leg_r_q = [_quat_y(-0.55 * math.sin(2.0 * math.pi * t)) for t in ts]
    arm_l_q = [_quat_y(-0.42 * math.sin(2.0 * math.pi * t)) for t in ts]
    arm_r_q = [_quat_y(0.28 * math.sin(2.0 * math.pi * t)) for t in ts]
    anim_wlka = anim_clip_name(model_name, "WLKA")
    write_animation(
        out_w3d / f"{anim_wlka}.w3d",
        anim_wlka,
        model_name,
        nf,
        24,
        [
            AnimChannelData(0, nf - 1, 1, ANIM_CHANNEL_Z, pelvis_z),
            AnimChannelData(0, nf - 1, 2, ANIM_CHANNEL_Q, _flatten_quats(torso_q)),
            AnimChannelData(0, nf - 1, 4, ANIM_CHANNEL_Q, _flatten_quats(arm_l_q)),
            AnimChannelData(0, nf - 1, 5, ANIM_CHANNEL_Q, _flatten_quats(arm_r_q)),
            AnimChannelData(0, nf - 1, 6, ANIM_CHANNEL_Q, _flatten_quats(leg_l_q)),
            AnimChannelData(0, nf - 1, 7, ANIM_CHANNEL_Q, _flatten_quats(leg_r_q)),
        ],
        [BitChannelData(0, nf - 1, 8, [False] * nf, default_val=False, channel_type=BIT_CHANNEL_VIS)],
    )
    written.append(f"{anim_wlka}.w3d")

    # 3. FIRA (12 frames @ 24 fps) — double burst recoil + muzzle flash visibility bits
    nf = 12
    recoil_frames = {2: -0.22, 3: -0.10, 7: -0.22, 8: -0.10}
    arm_r_q = [_quat_y(recoil_frames.get(i, 0.0)) for i in range(nf)]
    torso_x = [-0.04 * h if i in (2, 7) else 0.0 for i in range(nf)]
    muzzle_vis = [i in (2, 3, 7, 8) for i in range(nf)]
    anim_fira = anim_clip_name(model_name, "FIRA")
    write_animation(
        out_w3d / f"{anim_fira}.w3d",
        anim_fira,
        model_name,
        nf,
        24,
        [
            AnimChannelData(0, nf - 1, 2, ANIM_CHANNEL_X, torso_x),
            AnimChannelData(0, nf - 1, 5, ANIM_CHANNEL_Q, _flatten_quats(arm_r_q)),
        ],
        [BitChannelData(0, nf - 1, 8, muzzle_vis, default_val=False, channel_type=BIT_CHANNEL_VIS)],
    )
    written.append(f"{anim_fira}.w3d")

    # 4. DIEA (18 frames @ 24 fps) — stagger and collapse to ground
    nf = 18
    pelvis_q = []
    pelvis_z = []
    arm_l_q = []
    arm_r_q = []
    for i in range(nf):
        t = min(1.0, i / (nf - 1))
        ease = t * t
        pelvis_q.append(_quat_y(-math.pi * 0.48 * ease))
        pelvis_z.append(-0.34 * h * ease)
        arm_l_q.append(_quat_x(-0.65 * ease))
        arm_r_q.append(_quat_x(0.55 * ease))
    anim_diea = anim_clip_name(model_name, "DIEA")
    write_animation(
        out_w3d / f"{anim_diea}.w3d",
        anim_diea,
        model_name,
        nf,
        24,
        [
            AnimChannelData(0, nf - 1, 1, ANIM_CHANNEL_Z, pelvis_z),
            AnimChannelData(0, nf - 1, 1, ANIM_CHANNEL_Q, _flatten_quats(pelvis_q)),
            AnimChannelData(0, nf - 1, 4, ANIM_CHANNEL_Q, _flatten_quats(arm_l_q)),
            AnimChannelData(0, nf - 1, 5, ANIM_CHANNEL_Q, _flatten_quats(arm_r_q)),
        ],
        [BitChannelData(0, nf - 1, 8, [False] * nf, default_val=False, channel_type=BIT_CHANNEL_VIS)],
    )
    written.append(f"{anim_diea}.w3d")

    return written


# ---------------------------------------------------------------------------
# World / Prop / Projectile / Hardcoded Engine Models (23 files)
# ---------------------------------------------------------------------------

def _build_world_models() -> Dict[str, Tuple[PartCollector, int]]:
    models: Dict[str, Tuple[PartCollector, int]] = {}

    def reg(name: str, extra_attrs: int = 0) -> PartCollector:
        c = PartCollector()
        models[name] = (c, extra_attrs)
        return c

    # Inverted skybox dome mapped to tex_sky.tga
    c = reg("new_skybox")
    sky_geo = flip_normals(dome(0.0, 0.0, -80.0, 1800.0, segs=24, rings=10, height_scale=0.65, uv_scale=1.0))
    c.add(MAT_SKY, sky_geo)

    # Tiny hidden hardcoded engine markers
    for mname in ("Locater01", "Locater02", "SCMNode"):
        c = reg(mname, extra_attrs=W3D_MESH_FLAG_HIDDEN)
        c.add(MAT_HIDDEN, octa_diamond(0.0, 0.0, 0.0, 1.0, 1.0, 1.0))

    # Debris rubble cluster
    c = reg("prop_debris")
    c.add(MAT_CONCRETE, rotate_z(beveled_box(0.0, 0.0, 2.2, 7.5, 5.2, 4.4, bevel=0.8), 0.35))
    c.add(MAT_ROCK, rotate_x(beveled_box(4.2, 2.5, 1.5, 4.6, 3.8, 3.0, bevel=0.6), 0.4))
    c.add(MAT_METAL_DARK, rotate_y(box(-2.8, -1.6, 1.8, 6.2, 1.1, 1.0), 0.42))

    # Road bridge span with twin piers & guardrails
    c = reg("prop_bridge")
    c.add(MAT_CONCRETE, box(0.0, 0.0, 10.0, 92.0, 28.0, 3.6, uv_scale=0.04))
    c.add(MAT_DARK_MATTE, box(0.0, 0.0, 11.95, 92.0, 22.0, 0.5, uv_scale=0.04))
    for sy in (-13.0, 13.0):
        c.add(MAT_CONCRETE, box(0.0, sy, 13.2, 92.0, 2.0, 3.4))
    for px in (-26.0, 26.0):
        c.add(MAT_CONCRETE, box(px, 0.0, 4.5, 8.0, 24.0, 9.0))

    # Rally point pennant flag
    c = reg("prop_rally")
    c.add(MAT_METAL_DARK, cylinder(0.0, 0.0, 0.8, 3.2, 2.6, 1.6, segs=8))
    c.add(MAT_METAL_DARK, cylinder(0.0, 0.0, 12.0, 0.6, 0.45, 22.0, segs=6))
    c.add(MAT_HOUSECOLOR, sloped_hull(4.8, 0.0, 19.5, 9.2, 0.9, 1.5, 0.5, 5.5, front_offset=-3.8))

    # LiberatedCommander beacon diamond pylon
    c = reg("prop_beacon")
    c.add(MAT_METAL_DARK, cylinder(0.0, 0.0, 1.2, 4.2, 2.8, 2.4, segs=8))
    c.add(MAT_HOUSECOLOR, octa_diamond(0.0, 0.0, 10.0, 2.8, 2.8, 6.2))
    c.add(MAT_GLOW_AMBER, octa_diamond(0.0, 0.0, 16.5, 1.6, 1.6, 2.8))

    # Neutral Supply Dock: concrete platform + stacked crates
    c = reg("prop_supplydock")
    c.add(MAT_CONCRETE, box(0.0, 0.0, 1.6, 52.0, 44.0, 3.2, uv_scale=0.04))
    c.add(MAT_WOOD, box(-12.0, -8.0, 7.2, 14.0, 12.0, 8.0, uv_scale=0.1))
    _add_crate(c, -12.0, -8.0, 11.2, 10.0, 9.0, 7.0)
    _add_crate(c, 8.0, -10.0, 3.2, 12.0, 10.0, 8.0)
    _add_crate(c, 10.0, 8.0, 3.2, 13.0, 11.0, 9.0, MAT_METAL_DARK)
    _add_crate(c, -10.0, 10.0, 3.2, 12.0, 10.0, 8.5)
    c.add(MAT_WHITE, box(0.0, 0.0, 3.4, 16.0, 16.0, 0.4))

    # Tech Oil Derrick: pumpjack + steel lattice tower + storage tank
    c = reg("prop_oilderrick")
    c.add(MAT_CONCRETE, box(0.0, 0.0, 1.8, 48.0, 42.0, 3.6, uv_scale=0.04))
    # Lattice tower (4 tapered legs + cross platform)
    for sx in (-1.0, 1.0):
        for sy in (-1.0, 1.0):
            leg = rotate_x(rotate_y(box(0.0, 0.0, 0.0, 2.0, 2.0, 42.0), -sx * 0.14), sy * 0.14)
            c.add(MAT_METAL_DARK, translate(leg, sx * 6.5, sy * 6.5, 22.0))
    c.add(MAT_METAL_DARK, box(0.0, 0.0, 41.0, 8.0, 8.0, 2.6))
    # Pumpjack beam + horsehead + oil tank
    c.add(MAT_HOUSECOLOR, rotate_y(box(4.0, 0.0, 20.0, 26.0, 2.6, 2.8), 0.16))
    c.add(MAT_DARK_MATTE, box(16.0, 0.0, 16.5, 4.2, 3.2, 7.6))
    c.add(MAT_METAL_DARK, cylinder(-14.0, 10.0, 13.0, 8.2, 8.2, 19.0, segs=12))
    c.add(MAT_HOUSECOLOR, cylinder(-14.0, 10.0, 20.0, 8.4, 8.4, 2.2, segs=12))

    # Tech Hospital: white multi-wing clinic + rooftop cross
    c = reg("prop_hospital")
    c.add(MAT_CONCRETE, box(0.0, 0.0, 1.8, 56.0, 46.0, 3.6, uv_scale=0.04))
    c.add(MAT_WHITE, beveled_box(0.0, 0.0, 14.0, 44.0, 32.0, 22.0, bevel=1.2))
    c.add(MAT_GLASS, box(22.1, 0.0, 15.0, 0.8, 24.0, 6.0))
    c.add(MAT_GLASS, box(-22.1, 0.0, 15.0, 0.8, 24.0, 6.0))
    c.add(MAT_CROSS_RED, box(0.0, 0.0, 25.4, 16.0, 4.8, 0.9))
    c.add(MAT_CROSS_RED, box(0.0, 0.0, 25.4, 4.8, 16.0, 0.9))
    c.add(MAT_DARK_MATTE, box(22.8, 0.0, 7.6, 3.8, 12.0, 8.0))
    c.add(MAT_CROSS_RED, box(23.0, 0.0, 12.4, 4.2, 14.0, 1.4))

    # Tech Artillery Platform: octagonal bunker + long siege cannon
    c = reg("prop_artplat")
    c.add(MAT_CONCRETE, cylinder(0.0, 0.0, 5.0, 26.0, 23.0, 10.0, segs=8))
    c.add(MAT_METAL_DARK, cylinder(0.0, 0.0, 12.5, 13.0, 11.5, 5.0, segs=10))
    c.add(MAT_HOUSECOLOR, cylinder(0.0, 0.0, 15.5, 11.8, 10.2, 2.2, segs=10))
    c.add(MAT_DARK_MATTE, rotate_y(cylinder(18.0, 0.0, 22.0, 3.2, 2.2, 34.0, segs=10, axis="x"), math.radians(-22)))
    _add_sandbag_wall(c, 22.0, 0.0, 0.0, 22.0, angle=math.radians(90))

    # Civilian urban buildings (3 distinct heights/architectures)
    c = reg("prop_civ01")
    c.add(MAT_CONCRETE, box(0.0, 0.0, 14.0, 34.0, 28.0, 28.0, uv_scale=0.05))
    c.add(MAT_HOUSECOLOR, box(0.0, 0.0, 29.0, 35.6, 29.6, 2.4))
    for z in (10.0, 20.0):
        c.add(MAT_GLASS, box(17.1, 0.0, z, 0.6, 22.0, 4.2))
        c.add(MAT_GLASS, box(-17.1, 0.0, z, 0.6, 22.0, 4.2))
    c.add(MAT_METAL_DARK, box(-6.0, 4.0, 32.0, 8.0, 7.0, 4.5))

    c = reg("prop_civ02")
    c.add(MAT_CONCRETE, box(0.0, 0.0, 22.0, 32.0, 30.0, 44.0, uv_scale=0.05))
    c.add(MAT_WHITE, box(0.0, 0.0, 45.2, 33.4, 31.4, 2.4))
    for z in (12.0, 22.0, 32.0):
        for sy in (-15.2, 15.2):
            c.add(MAT_GLASS, box(0.0, sy, z, 24.0, 0.7, 4.2))
        c.add(MAT_CONCRETE, box(16.6, 0.0, z - 2.2, 3.2, 22.0, 1.2))
    c.add(MAT_METAL_DARK, box(5.0, -4.0, 49.0, 10.0, 8.0, 6.0))

    c = reg("prop_civ03")
    c.add(MAT_CONCRETE, box(0.0, 0.0, 34.0, 30.0, 26.0, 68.0, uv_scale=0.04))
    c.add(MAT_GLASS, box(0.0, 0.0, 36.0, 30.8, 22.0, 56.0))
    c.add(MAT_WHITE, box(0.0, 0.0, 69.0, 31.6, 27.6, 2.8))
    c.add(MAT_METAL_DARK, box(0.0, 0.0, 73.5, 16.0, 14.0, 7.0))
    c.add(MAT_METAL_DARK, cylinder(0.0, 0.0, 86.0, 0.9, 0.3, 20.0, segs=6))

    # Trees & boulders
    c = reg("prop_tree_pine")
    c.add(MAT_WOOD, cylinder(0.0, 0.0, 7.0, 2.0, 1.2, 14.0, segs=7))
    for z, rbot, h in ((11.0, 11.5, 12.0), (18.5, 9.2, 11.0), (25.5, 6.8, 10.0), (31.5, 4.2, 8.5)):
        c.add(MAT_PINE, cylinder(0.0, 0.0, z + h * 0.5, rbot, 0.3, h, segs=9))

    c = reg("prop_tree_palm")
    # Gently curved segmented trunk
    ox = 0.0
    for i in range(5):
        z0 = i * 6.0
        tilt = 0.07 * (i + 1)
        seg = rotate_y(cylinder(0.0, 0.0, 0.0, 1.9 - i * 0.22, 1.68 - i * 0.22, 6.8, segs=7), tilt)
        c.add(MAT_WOOD, translate(seg, ox, 0.0, z0 + 3.0))
        ox += math.sin(tilt) * 5.8
    # 7 arching palm fronds
    for i in range(7):
        a = (2.0 * math.pi * i) / 7.0
        frond = rotate_z(rotate_y(swept_wing(12.5, 3.6, 0.8, 0.55, 1.4, side=1), 0.32), a)
        frond = rotate_z(frond, -math.pi * 0.5)
        c.add(MAT_PALM, translate(frond, ox, 0.0, 31.0))

    c = reg("prop_tree_oak")
    c.add(MAT_WOOD, cylinder(0.0, 0.0, 8.5, 2.6, 1.8, 17.0, segs=8))
    c.add(MAT_OAK, sphere(0.0, 0.0, 22.0, 10.5, segs=10, rings=6, squash_z=0.78))
    c.add(MAT_OAK, sphere(6.5, 4.2, 19.5, 7.2, segs=8, rings=5, squash_z=0.75))
    c.add(MAT_OAK, sphere(-6.0, -4.0, 20.0, 6.8, segs=8, rings=5, squash_z=0.75))
    c.add(MAT_OAK, sphere(-2.0, 6.2, 21.0, 6.4, segs=8, rings=5, squash_z=0.78))

    c = reg("prop_rock")
    c.add(MAT_ROCK, scale_geo(sphere(0.0, 0.0, 5.2, 9.5, segs=8, rings=5, squash_z=0.68), 1.25, 0.92, 1.0))
    c.add(MAT_ROCK, translate(scale_geo(sphere(0.0, 0.0, 3.2, 5.8, segs=7, rings=4, squash_z=0.7), 1.1, 0.85, 1.0), 8.2, 3.4, 0.0))

    # Projectiles (facing +X)
    c = reg("proj_shell")
    c.add(MAT_GLOW_AMBER, cylinder(0.0, 0.0, 0.0, 0.9, 0.25, 4.2, segs=8, axis="x"))
    c.add(MAT_MUZZLE, sphere(-2.1, 0.0, 0.0, 1.05, segs=6, rings=4))

    c = reg("proj_missile")
    c.add(MAT_WHITE, cylinder(0.0, 0.0, 0.0, 0.65, 0.6, 5.2, segs=8, axis="x"))
    c.add(MAT_GLOW_RED, cylinder(3.2, 0.0, 0.0, 0.6, 0.08, 1.6, segs=8, axis="x"))
    for a in (0.0, math.pi * 0.5):
        c.add(MAT_METAL_DARK, rotate_x(box(-2.0, 0.0, 0.0, 1.6, 2.6, 0.22), a))
    c.add(MAT_MUZZLE, cylinder(-3.2, 0.0, 0.0, 0.15, 0.6, 1.8, segs=6, axis="x"))

    c = reg("proj_heavy_missile")
    c.add(MAT_WHITE, cylinder(0.0, 0.0, 0.0, 1.45, 1.3, 12.0, segs=10, axis="x"))
    c.add(MAT_GLOW_AMBER, cylinder(7.2, 0.0, 0.0, 1.3, 0.12, 3.4, segs=10, axis="x"))
    for a in (0.0, math.pi * 0.5):
        c.add(MAT_METAL_DARK, rotate_x(box(-4.6, 0.0, 0.0, 3.4, 5.6, 0.45), a))
    c.add(MAT_MUZZLE, cylinder(-7.2, 0.0, 0.0, 0.3, 1.3, 3.8, segs=8, axis="x"))

    c = reg("proj_bomb")
    c.add(MAT_DARK_MATTE, cylinder(0.0, 0.0, 0.0, 1.5, 1.5, 6.2, segs=10, axis="x"))
    c.add(MAT_DARK_MATTE, cylinder(3.8, 0.0, 0.0, 1.5, 0.3, 2.0, segs=10, axis="x"))
    c.add(MAT_HOUSECOLOR, cylinder(-3.8, 0.0, 0.0, 1.9, 1.2, 1.8, segs=8, axis="x"))

    return models


# ---------------------------------------------------------------------------
# Public API & Manifest
# ---------------------------------------------------------------------------

def get_model_manifest() -> Dict[str, object]:
    """Return a structured manifest of every W3D model, animation, and texture reference."""
    buildings = [f"{b.model}.w3d" for b in roster.BUILDINGS]
    units = [f"{u.model}.w3d" for u in roster.UNITS]
    infantry_models = [u.model for u in roster.UNITS if u.model.startswith("ui_")]
    anims: List[str] = []
    for m in infantry_models:
        for suf in ("IDLA", "WLKA", "FIRA", "DIEA"):
            anims.append(f"{anim_clip_name(m, suf)}.w3d")
    world = [
        "new_skybox.w3d", "Locater01.w3d", "Locater02.w3d", "SCMNode.w3d",
        "prop_debris.w3d", "prop_bridge.w3d", "prop_rally.w3d", "prop_beacon.w3d",
        "prop_supplydock.w3d", "prop_oilderrick.w3d", "prop_hospital.w3d", "prop_artplat.w3d",
        "prop_civ01.w3d", "prop_civ02.w3d", "prop_civ03.w3d",
        "prop_tree_pine.w3d", "prop_tree_palm.w3d", "prop_tree_oak.w3d", "prop_rock.w3d",
        "proj_shell.w3d", "proj_missile.w3d", "proj_heavy_missile.w3d", "proj_bomb.w3d",
    ]
    textures = sorted({
        m.texture_name for m in (
            MAT_COA_HULL, MAT_SYN_HULL, MAT_INS_HULL,
            MAT_CONCRETE, MAT_METAL_DARK, MAT_WOOD,
            MAT_MUZZLE, MAT_SKY,
            MAT_PINE, MAT_PALM, MAT_OAK, MAT_ROCK,
        ) if m.texture_name is not None
    })
    return {
        "buildings": buildings,
        "units": units,
        "animations": anims,
        "world": world,
        "textures": textures,
        "all_w3d": buildings + units + world + anims,
    }


def generate_all(out_dir: Path) -> dict:
    """Generate all W3D models and animations into ``<out_dir>/Art/W3D/*.w3d``."""
    out_w3d = Path(out_dir) / "Art" / "W3D"
    out_w3d.mkdir(parents=True, exist_ok=True)

    tex_refs: Set[str] = set()
    generated: List[str] = []
    anim_files: List[str] = []

    # 1. All 32 buildings
    for b in roster.BUILDINGS:
        pivots, col = _build_building(b)
        if b.has_turret:
            mb = next((i for i, p in enumerate(pivots) if p.name == "MUZZLEFX01"), -1)
            if mb < 0 or not col.has_bone(mb):
                raise RuntimeError(f"Building {b.name} ({b.model}) missing MUZZLEFX01 sub-object!")
        subs = _to_sub_meshes(b.model, col, tex_refs=tex_refs)
        write_hierarchical_model(out_w3d / f"{b.model}.w3d", b.model, pivots, subs)
        generated.append(f"{b.model}.w3d")

    # 2. All 39 units + 44 infantry animations
    for u in roster.UNITS:
        is_inf = u.model.startswith("ui_")
        if is_inf:
            pivots, col = _build_infantry(u)
            mb = next((i for i, p in enumerate(pivots) if p.name == "MUZZLEFX01"), -1)
            if mb < 0 or not col.has_bone(mb):
                raise RuntimeError(f"Infantry {u.name} ({u.model}) missing MUZZLEFX01 sub-object!")
        else:
            pivots, col = _build_vehicle_or_air(u)
            if u.has_turret:
                mb = next((i for i, p in enumerate(pivots) if p.name == "MUZZLEFX01"), -1)
                if mb < 0 or not col.has_bone(mb):
                    raise RuntimeError(f"Unit {u.name} ({u.model}) missing MUZZLEFX01 sub-object!")

        subs = _to_sub_meshes(u.model, col, tex_refs=tex_refs)
        write_hierarchical_model(out_w3d / f"{u.model}.w3d", u.model, pivots, subs)
        generated.append(f"{u.model}.w3d")

        if is_inf:
            anim_files.extend(_write_infantry_anims(out_w3d, u.model, u.height))

    # 3. All 23 world/prop/projectile/hardcoded models
    world_models = _build_world_models()
    for mname, (col, extra_attrs) in world_models.items():
        w3d_name = mname[:15]
        pivots = [PivotData("RootTransform", ROOT_PARENT_IDX)]
        subs = _to_sub_meshes(w3d_name, col, extra_attrs=extra_attrs, tex_refs=tex_refs)
        write_hierarchical_model(out_w3d / f"{mname}.w3d", w3d_name, pivots, subs)
        generated.append(f"{mname}.w3d")

    return {
        "out_dir": str(out_w3d),
        "building_count": len(roster.BUILDINGS),
        "unit_count": len(roster.UNITS),
        "world_count": len(world_models),
        "model_count": len(generated),
        "animation_count": len(anim_files),
        "total_w3d_count": len(generated) + len(anim_files),
        "models": sorted(generated),
        "animations": sorted(anim_files),
        "textures_referenced": sorted(tex_refs),
    }


def _main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(description="Generate LiberatedCommander W3D models and animations.")
    parser.add_argument("--out", required=True, type=Path, help="Output root directory (writes Art/W3D/*.w3d)")
    args = parser.parse_args(argv)
    summary = generate_all(args.out)
    print(
        f"Generated {summary['model_count']} models "
        f"({summary['building_count']} buildings, {summary['unit_count']} units, {summary['world_count']} world/props) "
        f"+ {summary['animation_count']} animations = {summary['total_w3d_count']} W3D files "
        f"in {summary['out_dir']}"
    )
    print(f"Textures referenced ({len(summary['textures_referenced'])}): {', '.join(summary['textures_referenced'])}")
    return 0


if __name__ == "__main__":
    raise SystemExit(_main())
