"""Procedural CAD/kitbash geometry builders producing (vertices, normals, uvs, triangles).

Coordinate convention (SAGE / WW3D):
  +X = forward
  +Y = left (port)
  +Z = up
All triangles use counter-clockwise outward-facing winding.
"""

from __future__ import annotations

import math
from dataclasses import dataclass
from typing import Dict, Iterable, List, Optional, Sequence, Tuple

Vec2 = Tuple[float, float]
Vec3 = Tuple[float, float, float]
Tri = Tuple[int, int, int]
ColorRGB = Tuple[int, int, int]
MeshGeo = Tuple[List[Vec3], List[Vec3], List[Vec2], List[Tri]]


# ---------------------------------------------------------------------------
# Vector math helpers
# ---------------------------------------------------------------------------

def _vsub(a: Vec3, b: Vec3) -> Vec3:
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def _vadd(a: Vec3, b: Vec3) -> Vec3:
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def _vcross(a: Vec3, b: Vec3) -> Vec3:
    return (
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    )


def _vnorm(v: Vec3) -> Vec3:
    m = math.sqrt(v[0] * v[0] + v[1] * v[1] + v[2] * v[2])
    if m > 1e-12:
        return (v[0] / m, v[1] / m, v[2] / m)
    return (0.0, 0.0, 1.0)


def _face_normal(v0: Vec3, v1: Vec3, v2: Vec3) -> Vec3:
    return _vnorm(_vcross(_vsub(v1, v0), _vsub(v2, v0)))


def _add_quad(
    verts: List[Vec3],
    norms: List[Vec3],
    uvs: List[Vec2],
    tris: List[Tri],
    p0: Vec3,
    p1: Vec3,
    p2: Vec3,
    p3: Vec3,
    u_span: float = 1.0,
    v_span: float = 1.0,
    normal: Optional[Vec3] = None,
) -> None:
    """Append a flat-shaded CCW quad (p0 -> p1 -> p2 -> p3)."""
    n = normal if normal is not None else _face_normal(p0, p1, p2)
    base = len(verts)
    verts.extend([p0, p1, p2, p3])
    norms.extend([n, n, n, n])
    uvs.extend([(0.0, 0.0), (u_span, 0.0), (u_span, v_span), (0.0, v_span)])
    tris.append((base, base + 1, base + 2))
    tris.append((base, base + 2, base + 3))


def _dist(a: Vec3, b: Vec3) -> float:
    return math.sqrt((a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2 + (a[2] - b[2]) ** 2)


# ---------------------------------------------------------------------------
# Transforms & composition
# ---------------------------------------------------------------------------

def mesh_merge(*parts: MeshGeo) -> MeshGeo:
    """Merge multiple (vertices, normals, uvs, triangles) meshes into one."""
    verts: List[Vec3] = []
    norms: List[Vec3] = []
    uvs: List[Vec2] = []
    tris: List[Tri] = []
    for pv, pn, pu, pt in parts:
        offset = len(verts)
        verts.extend(pv)
        norms.extend(pn)
        uvs.extend(pu)
        tris.extend((a + offset, b + offset, c + offset) for a, b, c in pt)
    return (verts, norms, uvs, tris)


def translate(geo: MeshGeo, dx: float, dy: float, dz: float) -> MeshGeo:
    verts, norms, uvs, tris = geo
    return ([(v[0] + dx, v[1] + dy, v[2] + dz) for v in verts], list(norms), list(uvs), list(tris))


def scale_geo(geo: MeshGeo, sx: float, sy: float, sz: float) -> MeshGeo:
    verts, norms, uvs, tris = geo
    nverts = [(v[0] * sx, v[1] * sy, v[2] * sz) for v in verts]
    isx = 1.0 / sx if abs(sx) > 1e-9 else 1.0
    isy = 1.0 / sy if abs(sy) > 1e-9 else 1.0
    isz = 1.0 / sz if abs(sz) > 1e-9 else 1.0
    nnorms = [_vnorm((n[0] * isx, n[1] * isy, n[2] * isz)) for n in norms]
    if sx * sy * sz < 0.0:
        ntris = [(a, c, b) for a, b, c in tris]
    else:
        ntris = list(tris)
    return (nverts, nnorms, list(uvs), ntris)


def rotate_x(geo: MeshGeo, angle: float) -> MeshGeo:
    c, s = math.cos(angle), math.sin(angle)
    verts, norms, uvs, tris = geo
    return (
        [(x, y * c - z * s, y * s + z * c) for x, y, z in verts],
        [(x, y * c - z * s, y * s + z * c) for x, y, z in norms],
        list(uvs),
        list(tris),
    )


def rotate_y(geo: MeshGeo, angle: float) -> MeshGeo:
    c, s = math.cos(angle), math.sin(angle)
    verts, norms, uvs, tris = geo
    return (
        [(x * c + z * s, y, -x * s + z * c) for x, y, z in verts],
        [(x * c + z * s, y, -x * s + z * c) for x, y, z in norms],
        list(uvs),
        list(tris),
    )


def rotate_z(geo: MeshGeo, angle: float) -> MeshGeo:
    c, s = math.cos(angle), math.sin(angle)
    verts, norms, uvs, tris = geo
    return (
        [(x * c - y * s, x * s + y * c, z) for x, y, z in verts],
        [(x * c - y * s, x * s + y * c, z) for x, y, z in norms],
        list(uvs),
        list(tris),
    )


def flip_normals(geo: MeshGeo) -> MeshGeo:
    """Invert winding order and normals (e.g. for an inside-out skybox)."""
    verts, norms, uvs, tris = geo
    return (
        list(verts),
        [(-n[0], -n[1], -n[2]) for n in norms],
        list(uvs),
        [(a, c, b) for a, b, c in tris],
    )


def validate_geo(geo: MeshGeo, label: str = "mesh") -> None:
    """Assert non-empty, finite coordinates/normals/UVs, and valid triangle indices."""
    verts, norms, uvs, tris = geo
    if not verts or not tris:
        raise ValueError(f"{label}: empty mesh (verts={len(verts)}, tris={len(tris)})")
    if len(norms) != len(verts) or len(uvs) != len(verts):
        raise ValueError(f"{label}: mismatched lengths verts={len(verts)} norms={len(norms)} uvs={len(uvs)}")
    for i, v in enumerate(verts):
        if not all(math.isfinite(c) for c in v):
            raise ValueError(f"{label}: non-finite vertex at {i}: {v}")
    for i, n in enumerate(norms):
        if not all(math.isfinite(c) for c in n):
            raise ValueError(f"{label}: non-finite normal at {i}: {n}")
    for i, uv in enumerate(uvs):
        if not all(math.isfinite(c) for c in uv):
            raise ValueError(f"{label}: non-finite uv at {i}: {uv}")
    nv = len(verts)
    for i, (a, b, c) in enumerate(tris):
        if not (0 <= a < nv and 0 <= b < nv and 0 <= c < nv):
            raise ValueError(f"{label}: invalid triangle index at {i}: {(a, b, c)} (nv={nv})")


# ---------------------------------------------------------------------------
# Material / Sub-mesh spec & collector
# ---------------------------------------------------------------------------

@dataclass(frozen=True)
class MaterialSpec:
    """Describes a reusable material channel for procedural W3D sub-meshes."""

    tag: str
    mesh_prefix: str
    texture_name: Optional[str] = None
    ambient: ColorRGB = (220, 220, 220)
    diffuse: ColorRGB = (230, 230, 230)
    specular: ColorRGB = (30, 30, 30)
    emissive: ColorRGB = (0, 0, 0)
    shininess: float = 1.0
    opacity: float = 1.0
    shader_kind: str = "opaque"  # "opaque" | "alpha_test" | "additive"
    two_sided: bool = False
    cast_shadow: bool = True
    is_housecolor: bool = False


class PartCollector:
    """Accumulates geometry grouped by (bone_idx, MaterialSpec) for clean HLOD emission."""

    def __init__(self) -> None:
        self._buckets: Dict[Tuple[int, MaterialSpec], List[MeshGeo]] = {}

    def add(self, mat: MaterialSpec, geo: MeshGeo, bone_idx: int = 0) -> None:
        key = (bone_idx, mat)
        self._buckets.setdefault(key, []).append(geo)

    def has_bone(self, bone_idx: int) -> bool:
        return any(b == bone_idx for (b, _mat) in self._buckets)

    def items(self) -> List[Tuple[int, MaterialSpec, MeshGeo]]:
        out: List[Tuple[int, MaterialSpec, MeshGeo]] = []
        for (bone_idx, mat), geos in self._buckets.items():
            merged = mesh_merge(*geos)
            out.append((bone_idx, mat, merged))
        return out


# ---------------------------------------------------------------------------
# Core CAD / kitbash primitives
# ---------------------------------------------------------------------------

def box(
    cx: float,
    cy: float,
    cz: float,
    sx: float,
    sy: float,
    sz: float,
    uv_scale: float = 1.0,
) -> MeshGeo:
    """Axis-aligned box centered at (cx, cy, cz) with dimensions (sx, sy, sz)."""
    hx, hy, hz = sx * 0.5, sy * 0.5, sz * 0.5
    x0, x1 = cx - hx, cx + hx
    y0, y1 = cy - hy, cy + hy
    z0, z1 = cz - hz, cz + hz

    verts: List[Vec3] = []
    norms: List[Vec3] = []
    uvs: List[Vec2] = []
    tris: List[Tri] = []

    us = max(0.05, uv_scale)
    # +Z top
    _add_quad(verts, norms, uvs, tris, (x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1), sx * us, sy * us, (0.0, 0.0, 1.0))
    # -Z bottom
    _add_quad(verts, norms, uvs, tris, (x0, y1, z0), (x1, y1, z0), (x1, y0, z0), (x0, y0, z0), sx * us, sy * us, (0.0, 0.0, -1.0))
    # +X front
    _add_quad(verts, norms, uvs, tris, (x1, y0, z0), (x1, y1, z0), (x1, y1, z1), (x1, y0, z1), sy * us, sz * us, (1.0, 0.0, 0.0))
    # -X back
    _add_quad(verts, norms, uvs, tris, (x0, y1, z0), (x0, y0, z0), (x0, y0, z1), (x0, y1, z1), sy * us, sz * us, (-1.0, 0.0, 0.0))
    # +Y left
    _add_quad(verts, norms, uvs, tris, (x1, y1, z0), (x0, y1, z0), (x0, y1, z1), (x1, y1, z1), sx * us, sz * us, (0.0, 1.0, 0.0))
    # -Y right
    _add_quad(verts, norms, uvs, tris, (x0, y0, z0), (x1, y0, z0), (x1, y0, z1), (x0, y0, z1), sx * us, sz * us, (0.0, -1.0, 0.0))

    return (verts, norms, uvs, tris)


def sloped_hull(
    cx: float,
    cy: float,
    cz: float,
    sx_bot: float,
    sy_bot: float,
    sx_top: float,
    sy_top: float,
    height: float,
    front_offset: float = 0.0,
    back_offset: float = 0.0,
    uv_scale: float = 0.12,
) -> MeshGeo:
    """Trapezoidal prism centered vertically at cz (base cz-height/2, top cz+height/2).

    Great for sloped tank hulls, stealth fuselages, armored turrets, and bunker roofs.
    """
    hz = height * 0.5
    z0, z1 = cz - hz, cz + hz

    bx0, bx1 = cx - sx_bot * 0.5, cx + sx_bot * 0.5
    by0, by1 = cy - sy_bot * 0.5, cy + sy_bot * 0.5

    tx0 = cx - sx_top * 0.5 + back_offset
    tx1 = cx + sx_top * 0.5 + front_offset
    ty0, ty1 = cy - sy_top * 0.5, cy + sy_top * 0.5

    b0, b1, b2, b3 = (bx0, by0, z0), (bx1, by0, z0), (bx1, by1, z0), (bx0, by1, z0)
    t0, t1, t2, t3 = (tx0, ty0, z1), (tx1, ty0, z1), (tx1, ty1, z1), (tx0, ty1, z1)

    verts: List[Vec3] = []
    norms: List[Vec3] = []
    uvs: List[Vec2] = []
    tris: List[Tri] = []

    us = max(0.02, uv_scale)
    _add_quad(verts, norms, uvs, tris, t0, t1, t2, t3, _dist(t0, t1) * us, _dist(t0, t3) * us)
    _add_quad(verts, norms, uvs, tris, b3, b2, b1, b0, _dist(b3, b2) * us, _dist(b3, b0) * us)
    _add_quad(verts, norms, uvs, tris, b1, b2, t2, t1, _dist(b1, b2) * us, _dist(b1, t1) * us)
    _add_quad(verts, norms, uvs, tris, b3, b0, t0, t3, _dist(b3, b0) * us, _dist(b3, t3) * us)
    _add_quad(verts, norms, uvs, tris, b2, b3, t3, t2, _dist(b2, b3) * us, _dist(b2, t2) * us)
    _add_quad(verts, norms, uvs, tris, b0, b1, t1, t0, _dist(b0, b1) * us, _dist(b0, t0) * us)

    return (verts, norms, uvs, tris)


def beveled_box(
    cx: float,
    cy: float,
    cz: float,
    sx: float,
    sy: float,
    sz: float,
    bevel: float = 0.15,
    uv_scale: float = 0.12,
) -> MeshGeo:
    """Chamfered box with sloped top and bottom caps for crisp armor/building silhouettes."""
    b = max(0.01, min(bevel, sx * 0.35, sy * 0.35, sz * 0.35))
    inner_h = max(0.01, sz - 2.0 * b)
    mid = box(cx, cy, cz, sx, sy, inner_h, uv_scale=uv_scale)
    top = sloped_hull(cx, cy, cz + inner_h * 0.5 + b * 0.5, sx, sy, sx - 2.0 * b, sy - 2.0 * b, b, uv_scale=uv_scale)
    bot = sloped_hull(cx, cy, cz - inner_h * 0.5 - b * 0.5, sx - 2.0 * b, sy - 2.0 * b, sx, sy, b, uv_scale=uv_scale)
    return mesh_merge(mid, top, bot)


def cylinder(
    cx: float,
    cy: float,
    cz: float,
    radius_bot: float,
    radius_top: float,
    height: float,
    segs: int = 12,
    axis: str = "z",
    cap_bot: bool = True,
    cap_top: bool = True,
    uv_scale: float = 1.0,
) -> MeshGeo:
    """Cylinder/frustum centered at (cx, cy, cz) aligned to 'x', 'y', or 'z'."""
    segs = max(3, int(segs))
    hz = height * 0.5
    rb = max(0.0, float(radius_bot))
    rt = max(0.0, float(radius_top))

    verts: List[Vec3] = []
    norms: List[Vec3] = []
    uvs: List[Vec2] = []
    tris: List[Tri] = []

    slope = (rb - rt) / height if height > 1e-9 else 0.0
    for i in range(segs):
        a0 = (2.0 * math.pi * i) / segs
        a1 = (2.0 * math.pi * (i + 1)) / segs
        c0, s0 = math.cos(a0), math.sin(a0)
        c1, s1 = math.cos(a1), math.sin(a1)

        n0 = _vnorm((c0, s0, slope))
        n1 = _vnorm((c1, s1, slope))
        p_b0 = (rb * c0, rb * s0, -hz)
        p_b1 = (rb * c1, rb * s1, -hz)
        p_t1 = (rt * c1, rt * s1, hz)
        p_t0 = (rt * c0, rt * s0, hz)

        u0 = (i / segs) * uv_scale
        u1 = ((i + 1) / segs) * uv_scale
        base = len(verts)
        verts.extend([p_b0, p_b1, p_t1, p_t0])
        norms.extend([n0, n1, n1, n0])
        uvs.extend([(u0, 0.0), (u1, 0.0), (u1, uv_scale), (u0, uv_scale)])
        tris.append((base, base + 1, base + 2))
        tris.append((base, base + 2, base + 3))

    if cap_top and rt > 1e-6:
        cidx = len(verts)
        verts.append((0.0, 0.0, hz))
        norms.append((0.0, 0.0, 1.0))
        uvs.append((0.5, 0.5))
        ring_start = len(verts)
        for i in range(segs):
            a = (2.0 * math.pi * i) / segs
            ca, sa = math.cos(a), math.sin(a)
            verts.append((rt * ca, rt * sa, hz))
            norms.append((0.0, 0.0, 1.0))
            uvs.append((0.5 + 0.5 * ca, 0.5 + 0.5 * sa))
        for i in range(segs):
            j = (i + 1) % segs
            tris.append((cidx, ring_start + i, ring_start + j))

    if cap_bot and rb > 1e-6:
        cidx = len(verts)
        verts.append((0.0, 0.0, -hz))
        norms.append((0.0, 0.0, -1.0))
        uvs.append((0.5, 0.5))
        ring_start = len(verts)
        for i in range(segs):
            a = (2.0 * math.pi * i) / segs
            ca, sa = math.cos(a), math.sin(a)
            verts.append((rb * ca, rb * sa, -hz))
            norms.append((0.0, 0.0, -1.0))
            uvs.append((0.5 + 0.5 * ca, 0.5 + 0.5 * sa))
        for i in range(segs):
            j = (i + 1) % segs
            tris.append((cidx, ring_start + j, ring_start + i))

    geo: MeshGeo = (verts, norms, uvs, tris)
    ax = axis.lower()
    if ax == "x":
        geo = rotate_y(geo, math.pi * 0.5)
    elif ax == "y":
        geo = rotate_x(geo, -math.pi * 0.5)
    elif ax != "z":
        raise ValueError(f"Unsupported cylinder axis: {axis!r}")

    return translate(geo, cx, cy, cz)


def lathe_profile(
    cx: float,
    cy: float,
    cz: float,
    profile: Sequence[Tuple[float, float]],
    segs: int = 12,
    cap_bot: bool = False,
    cap_top: bool = False,
) -> MeshGeo:
    """Revolve a [(radius, z_offset), ...] profile around the Z axis."""
    segs = max(4, int(segs))
    verts: List[Vec3] = []
    norms: List[Vec3] = []
    uvs: List[Vec2] = []
    tris: List[Tri] = []

    n_rings = len(profile)
    for r_idx in range(n_rings - 1):
        r0, z0 = profile[r_idx]
        r1, z1 = profile[r_idx + 1]
        dr = r1 - r0
        dz = z1 - z0
        # Outward radial slope perpendicular to (dr, dz)
        nr, nz = dz, -dr
        m = math.sqrt(nr * nr + nz * nz)
        if m > 1e-9:
            nr, nz = nr / m, nz / m
        else:
            nr, nz = 1.0, 0.0

        v0 = r_idx / (n_rings - 1)
        v1 = (r_idx + 1) / (n_rings - 1)
        for i in range(segs):
            a0 = (2.0 * math.pi * i) / segs
            a1 = (2.0 * math.pi * (i + 1)) / segs
            c0, s0 = math.cos(a0), math.sin(a0)
            c1, s1 = math.cos(a1), math.sin(a1)
            base = len(verts)
            verts.extend([
                (cx + r0 * c0, cy + r0 * s0, cz + z0),
                (cx + r0 * c1, cy + r0 * s1, cz + z0),
                (cx + r1 * c1, cy + r1 * s1, cz + z1),
                (cx + r1 * c0, cy + r1 * s0, cz + z1),
            ])
            n0 = _vnorm((nr * c0, nr * s0, nz))
            n1 = _vnorm((nr * c1, nr * s1, nz))
            norms.extend([n0, n1, n1, n0])
            u0 = i / segs
            u1 = (i + 1) / segs
            uvs.extend([(u0, v0), (u1, v0), (u1, v1), (u0, v1)])
            tris.append((base, base + 1, base + 2))
            tris.append((base, base + 2, base + 3))

    if cap_bot and profile[0][0] > 1e-5:
        r0, z0 = profile[0]
        cidx = len(verts)
        verts.append((cx, cy, cz + z0))
        norms.append((0.0, 0.0, -1.0))
        uvs.append((0.5, 0.5))
        rs = len(verts)
        for i in range(segs):
            a = (2.0 * math.pi * i) / segs
            verts.append((cx + r0 * math.cos(a), cy + r0 * math.sin(a), cz + z0))
            norms.append((0.0, 0.0, -1.0))
            uvs.append((0.5 + 0.5 * math.cos(a), 0.5 + 0.5 * math.sin(a)))
        for i in range(segs):
            tris.append((cidx, rs + (i + 1) % segs, rs + i))

    if cap_top and profile[-1][0] > 1e-5:
        r1, z1 = profile[-1]
        cidx = len(verts)
        verts.append((cx, cy, cz + z1))
        norms.append((0.0, 0.0, 1.0))
        uvs.append((0.5, 0.5))
        rs = len(verts)
        for i in range(segs):
            a = (2.0 * math.pi * i) / segs
            verts.append((cx + r1 * math.cos(a), cy + r1 * math.sin(a), cz + z1))
            norms.append((0.0, 0.0, 1.0))
            uvs.append((0.5 + 0.5 * math.cos(a), 0.5 + 0.5 * math.sin(a)))
        for i in range(segs):
            tris.append((cidx, rs + i, rs + (i + 1) % segs))

    return (verts, norms, uvs, tris)


def cooling_tower(
    cx: float,
    cy: float,
    cz: float,
    r_bot: float,
    r_neck: float,
    r_top: float,
    height: float,
    segs: int = 12,
    rings: int = 6,
) -> MeshGeo:
    """Hyperbolic cooling tower with base at cz rising to cz + height."""
    profile: List[Tuple[float, float]] = []
    for k in range(rings + 1):
        t = k / rings
        # Smooth hyperboloid pinch around t = 0.62
        if t <= 0.62:
            u = t / 0.62
            r = r_bot + (r_neck - r_bot) * (1.0 - (1.0 - u) ** 2)
        else:
            u = (t - 0.62) / 0.38
            r = r_neck + (r_top - r_neck) * (u * u)
        profile.append((r, t * height))
    return lathe_profile(cx, cy, cz, profile, segs=segs, cap_bot=False, cap_top=True)


def dome(
    cx: float,
    cy: float,
    cz: float,
    r: float,
    segs: int = 12,
    rings: int = 6,
    height_scale: float = 1.0,
    uv_scale: float = 1.0,
    cap_bot: bool = False,
) -> MeshGeo:
    """Hemisphere dome with base circle at z=cz rising to cz + r * height_scale."""
    segs = max(6, int(segs))
    rings = max(2, int(rings))
    verts: List[Vec3] = []
    norms: List[Vec3] = []
    uvs: List[Vec2] = []
    tris: List[Tri] = []

    stride = segs + 1
    for ri in range(rings + 1):
        phi = (math.pi * 0.5 * ri) / rings  # 0 at equator, pi/2 at pole
        cp, sp = math.cos(phi), math.sin(phi)
        rad = r * cp
        z = cz + r * sp * height_scale
        for si in range(segs + 1):
            theta = (2.0 * math.pi * si) / segs
            ct, st = math.cos(theta), math.sin(theta)
            verts.append((cx + rad * ct, cy + rad * st, z))
            norms.append(_vnorm((cp * ct, cp * st, sp / max(0.2, height_scale))))
            uvs.append(((si / segs) * uv_scale, (ri / rings) * uv_scale))

    for ri in range(rings):
        for si in range(segs):
            a = ri * stride + si
            b = a + 1
            c = a + stride + 1
            d = a + stride
            tris.append((a, b, c))
            if ri < rings - 1:
                tris.append((a, c, d))

    if cap_bot:
        cidx = len(verts)
        verts.append((cx, cy, cz))
        norms.append((0.0, 0.0, -1.0))
        uvs.append((0.5, 0.5))
        rs = len(verts)
        for si in range(segs):
            th = (2.0 * math.pi * si) / segs
            verts.append((cx + r * math.cos(th), cy + r * math.sin(th), cz))
            norms.append((0.0, 0.0, -1.0))
            uvs.append((0.5 + 0.5 * math.cos(th), 0.5 + 0.5 * math.sin(th)))
        for si in range(segs):
            tris.append((cidx, rs + (si + 1) % segs, rs + si))

    return (verts, norms, uvs, tris)


def sphere(
    cx: float,
    cy: float,
    cz: float,
    r: float,
    segs: int = 12,
    rings: int = 8,
    squash_z: float = 1.0,
) -> MeshGeo:
    """UV sphere centered at (cx, cy, cz)."""
    top = dome(cx, cy, cz, r, segs=segs, rings=max(2, rings // 2), height_scale=squash_z)
    bot = scale_geo(dome(0.0, 0.0, 0.0, r, segs=segs, rings=max(2, rings // 2), height_scale=squash_z), 1.0, 1.0, -1.0)
    bot = translate(bot, cx, cy, cz)
    return mesh_merge(top, bot)


def dish(
    cx: float,
    cy: float,
    cz: float,
    r: float,
    depth: float,
    segs: int = 12,
    rings: int = 4,
    uv_scale: float = 1.0,
) -> MeshGeo:
    """Two-sided parabolic radar / orbital beam dish opening toward +Z."""
    segs = max(6, int(segs))
    rings = max(2, int(rings))
    thick = max(0.3, depth * 0.14)

    verts: List[Vec3] = []
    norms: List[Vec3] = []
    uvs: List[Vec2] = []
    tris: List[Tri] = []

    stride = segs + 1
    # Concave inner surface (+Z facing)
    for ri in range(rings + 1):
        u = ri / rings
        rad = r * u
        z = cz + depth * (u * u)
        dz_dr = (2.0 * depth * u) / max(1e-6, r)
        for si in range(segs + 1):
            th = (2.0 * math.pi * si) / segs
            ct, st = math.cos(th), math.sin(th)
            verts.append((cx + rad * ct, cy + rad * st, z))
            norms.append(_vnorm((-dz_dr * ct, -dz_dr * st, 1.0)))
            uvs.append(((0.5 + 0.5 * u * ct) * uv_scale, (0.5 + 0.5 * u * st) * uv_scale))
    for ri in range(rings):
        for si in range(segs):
            a = ri * stride + si
            b = a + 1
            c = a + stride + 1
            d = a + stride
            if ri > 0:
                tris.append((a, c, b))
            tris.append((a, d, c))

    # Convex outer back shell (-Z facing)
    back_base = len(verts)
    for ri in range(rings + 1):
        u = ri / rings
        rad = r * u
        z = cz + depth * (u * u) - thick
        dz_dr = (2.0 * depth * u) / max(1e-6, r)
        for si in range(segs + 1):
            th = (2.0 * math.pi * si) / segs
            ct, st = math.cos(th), math.sin(th)
            verts.append((cx + rad * ct, cy + rad * st, z))
            norms.append(_vnorm((dz_dr * ct, dz_dr * st, -1.0)))
            uvs.append(((0.5 + 0.5 * u * ct) * uv_scale, (0.5 + 0.5 * u * st) * uv_scale))
    for ri in range(rings):
        for si in range(segs):
            a = back_base + ri * stride + si
            b = a + 1
            c = a + stride + 1
            d = a + stride
            if ri > 0:
                tris.append((a, b, c))
            tris.append((a, c, d))

    # Rim connecting outer edge of front and back surfaces
    for si in range(segs):
        th0 = (2.0 * math.pi * si) / segs
        th1 = (2.0 * math.pi * (si + 1)) / segs
        c0, s0 = math.cos(th0), math.sin(th0)
        c1, s1 = math.cos(th1), math.sin(th1)
        p0 = (cx + r * c0, cy + r * s0, cz + depth - thick)
        p1 = (cx + r * c1, cy + r * s1, cz + depth - thick)
        p2 = (cx + r * c1, cy + r * s1, cz + depth)
        p3 = (cx + r * c0, cy + r * s0, cz + depth)
        _add_quad(verts, norms, uvs, tris, p0, p1, p2, p3, 1.0 / segs, 0.15)

    return (verts, norms, uvs, tris)


def pyramid(
    cx: float,
    cy: float,
    cz: float,
    sx: float,
    sy: float,
    h: float,
    uv_scale: float = 1.0,
) -> MeshGeo:
    """Four-sided pyramid with base at z=cz rising to apex at z=cz+h."""
    hx, hy = sx * 0.5, sy * 0.5
    b0 = (cx - hx, cy - hy, cz)
    b1 = (cx + hx, cy - hy, cz)
    b2 = (cx + hx, cy + hy, cz)
    b3 = (cx - hx, cy + hy, cz)
    apex = (cx, cy, cz + h)

    verts: List[Vec3] = []
    norms: List[Vec3] = []
    uvs: List[Vec2] = []
    tris: List[Tri] = []

    sides = [(b1, b2, apex), (b2, b3, apex), (b3, b0, apex), (b0, b1, apex)]
    for p0, p1, p2 in sides:
        n = _face_normal(p0, p1, p2)
        base = len(verts)
        verts.extend([p0, p1, p2])
        norms.extend([n, n, n])
        uvs.extend([(0.0, 0.0), (uv_scale, 0.0), (0.5 * uv_scale, uv_scale)])
        tris.append((base, base + 1, base + 2))

    # Bottom cap
    _add_quad(verts, norms, uvs, tris, b3, b2, b1, b0, uv_scale, uv_scale, (0.0, 0.0, -1.0))
    return (verts, norms, uvs, tris)


def swept_wing(
    span: float,
    root_chord: float,
    tip_chord: float,
    thickness: float,
    sweep_back: float,
    side: int = 1,
    dihedral: float = 0.0,
    uv_scale: float = 1.0,
) -> MeshGeo:
    """Tapered swept airfoil-like wing extending from y=0 to y=side*span.

    Root leading edge sits at x=+root_chord/2, trailing edge at x=-root_chord/2.
    ``sweep_back`` shifts the tip leading edge backward along -X.
    """
    s = 1.0 if side >= 0 else -1.0
    t_root = max(0.05, thickness)
    t_tip = max(0.03, thickness * 0.45)

    r_le = root_chord * 0.5
    r_te = -root_chord * 0.5
    t_le = r_le - sweep_back
    t_te = t_le - tip_chord

    y0, y1 = 0.0, span
    z0, z1 = 0.0, dihedral

    # Four corners per section (bottom-back, bottom-front, top-front, top-back)
    r_bf = (r_le, y0, z0 - t_root * 0.35)
    r_bb = (r_te, y0, z0 - t_root * 0.25)
    r_tf = (r_le, y0, z0 + t_root * 0.55)
    r_tb = (r_te, y0, z0 + t_root * 0.35)

    t_bf = (t_le, y1, z1 - t_tip * 0.35)
    t_bb = (t_te, y1, z1 - t_tip * 0.25)
    t_tf = (t_le, y1, z1 + t_tip * 0.55)
    t_tb = (t_te, y1, z1 + t_tip * 0.35)

    verts: List[Vec3] = []
    norms: List[Vec3] = []
    uvs: List[Vec2] = []
    tris: List[Tri] = []

    us = max(0.05, uv_scale)
    # Top skin (+Z)
    _add_quad(verts, norms, uvs, tris, r_tb, r_tf, t_tf, t_tb, us, us)
    # Bottom skin (-Z)
    _add_quad(verts, norms, uvs, tris, r_bf, r_bb, t_bb, t_bf, us, us)
    # Leading edge (+X)
    _add_quad(verts, norms, uvs, tris, r_bf, t_bf, t_tf, r_tf, us, 0.2)
    # Trailing edge (-X)
    _add_quad(verts, norms, uvs, tris, t_bb, r_bb, r_tb, t_tb, us, 0.2)
    # Wing tip (+Y)
    _add_quad(verts, norms, uvs, tris, t_bf, t_bb, t_tb, t_tf, 0.4, 0.2)
    # Wing root (-Y)
    _add_quad(verts, norms, uvs, tris, r_bb, r_bf, r_tf, r_tb, 0.4, 0.2)

    geo: MeshGeo = (verts, norms, uvs, tris)
    if s < 0.0:
        geo = scale_geo(geo, 1.0, -1.0, 1.0)
    return geo


def octa_diamond(cx: float, cy: float, cz: float, rx: float, ry: float, rz: float) -> MeshGeo:
    """Compact diamond/flare mesh ideal for MUZZLEFX01, beacons, and crystals."""
    top = (cx, cy, cz + rz)
    bot = (cx, cy, cz - rz)
    px = (cx + rx, cy, cz)
    nx = (cx - rx * 0.35, cy, cz)
    py = (cx, cy + ry, cz)
    ny = (cx, cy - ry, cz)

    verts: List[Vec3] = []
    norms: List[Vec3] = []
    uvs: List[Vec2] = []
    tris: List[Tri] = []

    faces = [
        (px, py, top), (py, nx, top), (nx, ny, top), (ny, px, top),
        (py, px, bot), (nx, py, bot), (ny, nx, bot), (px, ny, bot),
    ]
    for p0, p1, p2 in faces:
        n = _face_normal(p0, p1, p2)
        base = len(verts)
        verts.extend([p0, p1, p2])
        norms.extend([n, n, n])
        uvs.extend([(0.5, 0.0), (1.0, 0.5), (0.0, 1.0)])
        tris.append((base, base + 1, base + 2))
    return (verts, norms, uvs, tris)
