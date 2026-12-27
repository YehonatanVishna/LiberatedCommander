# SPDX-License-Identifier: GPL-3.0-or-later
"""Pure-stdlib Westwood 3D (W3D v4.2 / HTree v4.1 / HLod v1.0 / HAnim v4.1) reader.

Chunk IDs and struct layouts match `Core/Libraries/Source/WWVegas/WW3D2/w3d_file.h`
and `tools/asset_gen/formats/w3d_writer.py`.

All parse/bounds/I/O failures raise `W3dReadError` (never leaking raw `struct.error`,
`IndexError`, `UnicodeDecodeError`, `OverflowError`, `TypeError`, `OSError`, or
bare `ValueError`).
"""

from __future__ import annotations

import math
import struct
from dataclasses import dataclass
from pathlib import Path
from typing import Iterator, List, Optional, Tuple, Union

# ---------------------------------------------------------------------------
# Chunk IDs (w3d_file.h)
# ---------------------------------------------------------------------------
W3D_CONTAINER_FLAG = 0x80000000

W3D_CHUNK_MESH = 0x00000000
W3D_CHUNK_VERTICES = 0x00000002
W3D_CHUNK_VERTEX_NORMALS = 0x00000003
W3D_CHUNK_MESH_USER_TEXT = 0x0000000C
W3D_CHUNK_VERTEX_INFLUENCES = 0x0000000E
W3D_CHUNK_MESH_HEADER3 = 0x0000001F
W3D_CHUNK_TRIANGLES = 0x00000020
W3D_CHUNK_VERTEX_SHADE_INDICES = 0x00000022
W3D_CHUNK_MATERIAL_INFO = 0x00000028
W3D_CHUNK_SHADERS = 0x00000029
W3D_CHUNK_VERTEX_MATERIALS = 0x0000002A
W3D_CHUNK_VERTEX_MATERIAL = 0x0000002B
W3D_CHUNK_VERTEX_MATERIAL_NAME = 0x0000002C
W3D_CHUNK_VERTEX_MATERIAL_INFO = 0x0000002D
W3D_CHUNK_TEXTURES = 0x00000030
W3D_CHUNK_TEXTURE = 0x00000031
W3D_CHUNK_TEXTURE_NAME = 0x00000032
W3D_CHUNK_TEXTURE_INFO = 0x00000033
W3D_CHUNK_MATERIAL_PASS = 0x00000038
W3D_CHUNK_VERTEX_MATERIAL_IDS = 0x00000039
W3D_CHUNK_SHADER_IDS = 0x0000003A
W3D_CHUNK_DCG = 0x0000003B
W3D_CHUNK_TEXTURE_STAGE = 0x00000048
W3D_CHUNK_TEXTURE_IDS = 0x00000049
W3D_CHUNK_STAGE_TEXCOORDS = 0x0000004A

W3D_CHUNK_HIERARCHY = 0x00000100
W3D_CHUNK_HIERARCHY_HEADER = 0x00000101
W3D_CHUNK_PIVOTS = 0x00000102

W3D_CHUNK_ANIMATION = 0x00000200
W3D_CHUNK_ANIMATION_HEADER = 0x00000201
W3D_CHUNK_ANIMATION_CHANNEL = 0x00000202
W3D_CHUNK_BIT_CHANNEL = 0x00000203

W3D_CHUNK_HLOD = 0x00000700
W3D_CHUNK_HLOD_HEADER = 0x00000701
W3D_CHUNK_HLOD_LOD_ARRAY = 0x00000702
W3D_CHUNK_HLOD_SUB_OBJECT_ARRAY_HEADER = 0x00000703
W3D_CHUNK_HLOD_SUB_OBJECT = 0x00000704

# Expected W3D versions
W3D_MESH_VERSION_4_2 = (4 << 16) | 2
W3D_HTREE_VERSION_4_1 = (4 << 16) | 1
W3D_HANIM_VERSION_4_1 = (4 << 16) | 1
W3D_HLOD_VERSION_1_0 = (1 << 16) | 0

# Mesh flags
W3D_MESH_FLAG_HIDDEN = 0x00001000
W3D_MESH_FLAG_TWO_SIDED = 0x00002000
W3D_MESH_FLAG_CAST_SHADOW = 0x00008000

# Channel types
ANIM_CHANNEL_X = 0
ANIM_CHANNEL_Y = 1
ANIM_CHANNEL_Z = 2
ANIM_CHANNEL_XR = 3
ANIM_CHANNEL_YR = 4
ANIM_CHANNEL_ZR = 5
ANIM_CHANNEL_Q = 6
BIT_CHANNEL_VIS = 0

ROOT_PARENT_IDX = 0xFFFFFFFF

# Hard bounds caps checked BEFORE allocations (REVIEW_RULES.md Rule 36)
MAX_W3D_BYTES = 64 * 1024 * 1024
MAX_VERTICES = 200_000
MAX_TRIANGLES = 400_000
MAX_PIVOTS = 512
MAX_MESHES = 4096
MAX_ANIMATIONS = 1024
MAX_HLOD_SUB_OBJECTS = MAX_PIVOTS * 16
MAX_ANIM_FRAMES = 4096
MAX_ANIM_CHANNELS = 4096
MAX_CHUNK_DEPTH = 16


class W3dReadError(ValueError):
    """Typed error raised on any malformed, truncated, or out-of-bounds W3D input."""


@dataclass(frozen=True)
class W3dPivot:
    name: str
    parent_idx: int
    translation: Tuple[float, float, float]
    euler_angles: Tuple[float, float, float]
    rotation: Tuple[float, float, float, float]  # [x, y, z, w]


@dataclass(frozen=True)
class W3dShader:
    depth_compare: int
    depth_mask: int
    dest_blend: int
    pri_gradient: int
    sec_gradient: int
    src_blend: int
    texturing: int
    alpha_test: int

    @property
    def shader_kind(self) -> str:
        if self.src_blend == 1 and self.dest_blend == 1 and self.depth_mask == 0:
            return "additive"
        if self.alpha_test == 1:
            return "alpha_test"
        return "opaque"


@dataclass(frozen=True)
class W3dVertexMaterial:
    name: str
    attributes: int
    ambient: Tuple[int, int, int]
    diffuse: Tuple[int, int, int]
    specular: Tuple[int, int, int]
    emissive: Tuple[int, int, int]
    shininess: float
    opacity: float
    translucency: float


@dataclass(frozen=True)
class W3dMesh:
    name: str
    container_name: str
    attributes: int
    vertices: Tuple[Tuple[float, float, float], ...]
    normals: Tuple[Tuple[float, float, float], ...]
    triangles: Tuple[Tuple[int, int, int], ...]
    texcoords: Optional[Tuple[Tuple[float, float], ...]]
    texture_name: Optional[str]
    vertex_colors: Optional[Tuple[Tuple[int, int, int, int], ...]]
    bone_indices: Optional[Tuple[int, ...]]
    material: W3dVertexMaterial
    shader: W3dShader
    user_text: Optional[str]


@dataclass(frozen=True)
class W3dHierarchy:
    name: str
    center: Tuple[float, float, float]
    pivots: Tuple[W3dPivot, ...]


@dataclass(frozen=True)
class W3dHlodSubObject:
    bone_index: int
    name: str


@dataclass(frozen=True)
class W3dHlod:
    name: str
    hierarchy_name: str
    sub_objects: Tuple[W3dHlodSubObject, ...]


@dataclass(frozen=True)
class W3dAnimChannel:
    first_frame: int
    last_frame: int
    vector_len: int
    channel_type: int
    pivot: int
    values: Tuple[float, ...]


@dataclass(frozen=True)
class W3dBitChannel:
    first_frame: int
    last_frame: int
    channel_type: int
    pivot: int
    default_val: bool
    bits: Tuple[bool, ...]


@dataclass(frozen=True)
class W3dAnimation:
    name: str
    hierarchy_name: str
    num_frames: int
    frame_rate: int
    channels: Tuple[W3dAnimChannel, ...]
    bit_channels: Tuple[W3dBitChannel, ...]


@dataclass(frozen=True)
class W3dFile:
    hierarchy: Optional[W3dHierarchy]
    meshes: Tuple[W3dMesh, ...]
    hlod: Optional[W3dHlod]
    animations: Tuple[W3dAnimation, ...]


# ---------------------------------------------------------------------------
# Low-level helpers
# ---------------------------------------------------------------------------

def _iter_chunks(
    buf: Union[bytes, bytearray],
    start: int,
    end: int,
    depth: int,
) -> Iterator[Tuple[int, bool, int, int]]:
    """Yield `(chunk_id, is_container, data_start, data_end)` with strict cursor progress."""
    if depth > MAX_CHUNK_DEPTH:
        raise W3dReadError(f"W3D container nesting exceeded cap {MAX_CHUNK_DEPTH}")
    pos = start
    while pos < end:
        if pos + 8 > end:
            raise W3dReadError(f"truncated W3D chunk header at offset {pos} (end={end})")
        chunk_id, raw_size = struct.unpack_from("<II", buf, pos)
        is_container = bool(raw_size & W3D_CONTAINER_FLAG)
        size = raw_size & ~W3D_CONTAINER_FLAG
        data_start = pos + 8
        data_end = data_start + size
        if data_end > end:
            raise W3dReadError(
                f"W3D chunk 0x{chunk_id:08X} at {pos} extends past parent end ({data_end} > {end})"
            )
        yield chunk_id, is_container, data_start, data_end
        pos = data_end


def _validate_container_recursive(
    buf: Union[bytes, bytearray], start: int, end: int, depth: int
) -> None:
    """Recursively validate nested container framing with O(depth) stack memory."""
    if depth > MAX_CHUNK_DEPTH:
        raise W3dReadError(f"W3D container nesting exceeded cap {MAX_CHUNK_DEPTH}")
    if end <= start:
        return
    stack: List[Tuple[Iterator[Tuple[int, bool, int, int]], int]] = [
        (_iter_chunks(buf, start, end, depth), depth)
    ]
    while stack:
        it, d = stack[-1]
        try:
            _cid, is_cont, cs, ce = next(it)
        except StopIteration:
            stack.pop()
            continue
        if is_cont:
            if d + 1 > MAX_CHUNK_DEPTH:
                raise W3dReadError(f"W3D container nesting exceeded cap {MAX_CHUNK_DEPTH}")
            if ce > cs:
                stack.append((_iter_chunks(buf, cs, ce, d + 1), d + 1))


def _decode_fixed_str(raw: Union[bytes, bytearray]) -> str:
    nul = raw.find(b"\x00")
    trimmed = raw[:nul] if nul >= 0 else raw
    return bytes(trimmed).decode("latin-1")


def _decode_cstr(raw: Union[bytes, bytearray], ctx: str) -> str:
    nul = raw.find(b"\x00")
    if nul < 0:
        raise W3dReadError(f"missing NUL terminator in {ctx}")
    return bytes(raw[:nul]).decode("latin-1")


def _check_finite(values: Tuple[float, ...], ctx: str) -> None:
    for v in values:
        if not math.isfinite(v):
            raise W3dReadError(f"non-finite float in {ctx}: {v!r}")


# ---------------------------------------------------------------------------
# Sub-structure parsers
# ---------------------------------------------------------------------------

def _parse_vertex_material(
    buf: Union[bytes, bytearray], start: int, end: int, depth: int
) -> W3dVertexMaterial:
    name: Optional[str] = None
    info: Optional[bytes] = None
    for cid, is_cont, cs, ce in _iter_chunks(buf, start, end, depth):
        if cid == W3D_CHUNK_VERTEX_MATERIAL_NAME:
            if is_cont:
                raise W3dReadError("VERTEX_MATERIAL_NAME must be a leaf chunk")
            if name is not None:
                raise W3dReadError("duplicate VERTEX_MATERIAL_NAME")
            name = _decode_cstr(buf[cs:ce], "VERTEX_MATERIAL_NAME")
        elif cid == W3D_CHUNK_VERTEX_MATERIAL_INFO:
            if is_cont:
                raise W3dReadError("VERTEX_MATERIAL_INFO must be a leaf chunk")
            if info is not None:
                raise W3dReadError("duplicate VERTEX_MATERIAL_INFO")
            if ce - cs != 32:
                raise W3dReadError(f"VERTEX_MATERIAL_INFO must be 32 bytes, got {ce - cs}")
            info = bytes(buf[cs:ce])
        elif is_cont:
            _validate_container_recursive(buf, cs, ce, depth + 1)
    if info is None:
        raise W3dReadError("VERTEX_MATERIAL missing VERTEX_MATERIAL_INFO")
    if name is None:
        raise W3dReadError("VERTEX_MATERIAL missing VERTEX_MATERIAL_NAME")
    unpacked = struct.unpack("<I4B4B4B4Bfff", info)
    attrs = unpacked[0]
    ambient = (unpacked[1], unpacked[2], unpacked[3])
    diffuse = (unpacked[5], unpacked[6], unpacked[7])
    specular = (unpacked[9], unpacked[10], unpacked[11])
    emissive = (unpacked[13], unpacked[14], unpacked[15])
    shininess, opacity, translucency = unpacked[17], unpacked[18], unpacked[19]
    _check_finite((shininess, opacity, translucency), "VERTEX_MATERIAL_INFO")
    return W3dVertexMaterial(
        name=name,
        attributes=attrs,
        ambient=ambient,
        diffuse=diffuse,
        specular=specular,
        emissive=emissive,
        shininess=shininess,
        opacity=opacity,
        translucency=translucency,
    )


def _parse_mesh(
    buf: Union[bytes, bytearray], start: int, end: int, depth: int
) -> W3dMesh:
    mesh_name: Optional[str] = None
    container_name = ""
    attrs = 0
    n_tris = 0
    n_verts = 0
    header_seen = False

    verts_slice: Optional[Tuple[int, int]] = None
    norms_slice: Optional[Tuple[int, int]] = None
    tris_slice: Optional[Tuple[int, int]] = None
    inf_slice: Optional[Tuple[int, int]] = None
    dcg_slice: Optional[Tuple[int, int]] = None
    uv_slice: Optional[Tuple[int, int]] = None
    shader_bytes: Optional[bytes] = None
    material: Optional[W3dVertexMaterial] = None
    texture_name: Optional[str] = None
    user_text: Optional[str] = None
    vmats_seen = False
    texs_seen = False
    pass_seen = False

    for cid, is_cont, cs, ce in _iter_chunks(buf, start, end, depth):
        if cid == W3D_CHUNK_MESH_HEADER3:
            if is_cont:
                raise W3dReadError("MESH_HEADER3 must be a leaf chunk")
            if header_seen:
                raise W3dReadError("duplicate MESH_HEADER3 in MESH")
            if ce - cs != 116:
                raise W3dReadError(f"MESH_HEADER3 must be 116 bytes, got {ce - cs}")
            hdr = struct.unpack_from("<II16s16sIIIIiIIIIffffffffff", buf, cs)
            if hdr[0] != W3D_MESH_VERSION_4_2:
                raise W3dReadError(f"unsupported MESH version {hdr[0]:#x} (expected 4.2)")
            attrs = hdr[1]
            mesh_name = _decode_fixed_str(hdr[2])
            container_name = _decode_fixed_str(hdr[3])
            n_tris = hdr[4]
            n_verts = hdr[5]
            if n_verts > MAX_VERTICES:
                raise W3dReadError(f"vertex count {n_verts} exceeds cap {MAX_VERTICES}")
            if n_tris > MAX_TRIANGLES:
                raise W3dReadError(f"triangle count {n_tris} exceeds cap {MAX_TRIANGLES}")
            _check_finite(hdr[13:23], "MESH_HEADER3 bounds")
            header_seen = True
        elif cid == W3D_CHUNK_VERTICES:
            if is_cont or verts_slice is not None:
                raise W3dReadError("duplicate or container VERTICES chunk")
            verts_slice = (cs, ce)
        elif cid == W3D_CHUNK_VERTEX_NORMALS:
            if is_cont or norms_slice is not None:
                raise W3dReadError("duplicate or container VERTEX_NORMALS chunk")
            norms_slice = (cs, ce)
        elif cid == W3D_CHUNK_TRIANGLES:
            if is_cont or tris_slice is not None:
                raise W3dReadError("duplicate or container TRIANGLES chunk")
            tris_slice = (cs, ce)
        elif cid == W3D_CHUNK_VERTEX_INFLUENCES:
            if is_cont or inf_slice is not None:
                raise W3dReadError("duplicate or container VERTEX_INFLUENCES chunk")
            inf_slice = (cs, ce)
        elif cid == W3D_CHUNK_MESH_USER_TEXT:
            if is_cont or user_text is not None:
                raise W3dReadError("duplicate or container MESH_USER_TEXT chunk")
            user_text = _decode_cstr(buf[cs:ce], "MESH_USER_TEXT")
        elif cid == W3D_CHUNK_SHADERS:
            if is_cont or shader_bytes is not None:
                raise W3dReadError("duplicate or container SHADERS chunk")
            if ce - cs != 16:
                raise W3dReadError(
                    f"unsupported SHADERS length {ce - cs} (v1 requires exactly 1 shader = 16 bytes)"
                )
            shader_bytes = bytes(buf[cs : cs + 16])
        elif cid == W3D_CHUNK_VERTEX_MATERIALS:
            if not is_cont or vmats_seen:
                raise W3dReadError("duplicate or non-container VERTEX_MATERIALS chunk")
            vmats_seen = True
            vmat_seen = False
            for scid, sis_cont, scs, sce in _iter_chunks(buf, cs, ce, depth + 1):
                if scid == W3D_CHUNK_VERTEX_MATERIAL:
                    if not sis_cont:
                        raise W3dReadError("VERTEX_MATERIAL must be a container chunk")
                    if vmat_seen:
                        raise W3dReadError("multiple VERTEX_MATERIAL entries unsupported in v1")
                    vmat_seen = True
                    material = _parse_vertex_material(buf, scs, sce, depth + 2)
                elif sis_cont:
                    _validate_container_recursive(buf, scs, sce, depth + 2)
        elif cid == W3D_CHUNK_TEXTURES:
            if not is_cont or texs_seen:
                raise W3dReadError("duplicate or non-container TEXTURES chunk")
            texs_seen = True
            tex_seen = False
            for scid, sis_cont, scs, sce in _iter_chunks(buf, cs, ce, depth + 1):
                if scid == W3D_CHUNK_TEXTURE:
                    if not sis_cont:
                        raise W3dReadError("TEXTURE must be a container chunk")
                    if tex_seen:
                        raise W3dReadError("multiple TEXTURE entries unsupported in v1")
                    tex_seen = True
                    for tcid, tis_cont, tcs, tce in _iter_chunks(buf, scs, sce, depth + 2):
                        if tcid == W3D_CHUNK_TEXTURE_NAME:
                            if tis_cont or texture_name is not None:
                                raise W3dReadError("duplicate or container TEXTURE_NAME")
                            texture_name = _decode_cstr(buf[tcs:tce], "TEXTURE_NAME")
                        elif tis_cont:
                            _validate_container_recursive(buf, tcs, tce, depth + 3)
                elif sis_cont:
                    _validate_container_recursive(buf, scs, sce, depth + 2)
        elif cid == W3D_CHUNK_MATERIAL_PASS:
            if not is_cont or pass_seen:
                raise W3dReadError("duplicate or non-container MATERIAL_PASS chunk")
            pass_seen = True
            stage_seen = False
            for pcid, pis_cont, pcs, pce in _iter_chunks(buf, cs, ce, depth + 1):
                if pcid == W3D_CHUNK_DCG:
                    if pis_cont or dcg_slice is not None:
                        raise W3dReadError("duplicate or container DCG chunk")
                    dcg_slice = (pcs, pce)
                elif pcid == W3D_CHUNK_TEXTURE_STAGE:
                    if not pis_cont:
                        raise W3dReadError("TEXTURE_STAGE must be a container chunk")
                    if stage_seen:
                        raise W3dReadError("multiple TEXTURE_STAGE entries unsupported in v1")
                    stage_seen = True
                    for stcid, stis_cont, stcs, stce in _iter_chunks(buf, pcs, pce, depth + 2):
                        if stcid == W3D_CHUNK_STAGE_TEXCOORDS:
                            if stis_cont or uv_slice is not None:
                                raise W3dReadError("duplicate or container STAGE_TEXCOORDS")
                            uv_slice = (stcs, stce)
                        elif stis_cont:
                            _validate_container_recursive(buf, stcs, stce, depth + 3)
                elif pis_cont:
                    _validate_container_recursive(buf, pcs, pce, depth + 2)
        elif is_cont:
            _validate_container_recursive(buf, cs, ce, depth + 1)

    if not header_seen or mesh_name is None:
        raise W3dReadError("MESH missing MESH_HEADER3")
    if verts_slice is None:
        raise W3dReadError(f"MESH {mesh_name!r} missing VERTICES")
    if norms_slice is None:
        raise W3dReadError(f"MESH {mesh_name!r} missing VERTEX_NORMALS")
    if tris_slice is None:
        raise W3dReadError(f"MESH {mesh_name!r} missing TRIANGLES")
    if shader_bytes is None:
        raise W3dReadError(f"MESH {mesh_name!r} missing SHADERS")
    if material is None:
        raise W3dReadError(f"MESH {mesh_name!r} missing VERTEX_MATERIALS")

    vs, ve = verts_slice
    if ve - vs != 12 * n_verts:
        raise W3dReadError(f"MESH {mesh_name!r} VERTICES byte length mismatch ({ve - vs} != {12 * n_verts})")
    ns, ne = norms_slice
    if ne - ns != 12 * n_verts:
        raise W3dReadError(f"MESH {mesh_name!r} VERTEX_NORMALS byte length mismatch ({ne - ns} != {12 * n_verts})")
    ts, te = tris_slice
    if te - ts != 32 * n_tris:
        raise W3dReadError(f"MESH {mesh_name!r} TRIANGLES byte length mismatch ({te - ts} != {32 * n_tris})")

    vertices_list: List[Tuple[float, float, float]] = []
    for i in range(n_verts):
        v = struct.unpack_from("<fff", buf, vs + i * 12)
        _check_finite(v, f"MESH {mesh_name!r} vertex {i}")
        vertices_list.append(v)

    normals_list: List[Tuple[float, float, float]] = []
    for i in range(n_verts):
        n = struct.unpack_from("<fff", buf, ns + i * 12)
        _check_finite(n, f"MESH {mesh_name!r} normal {i}")
        normals_list.append(n)

    triangles_list: List[Tuple[int, int, int]] = []
    for i in range(n_tris):
        i0, i1, i2, _tattrs, nx, ny, nz, dist = struct.unpack_from("<IIIIffff", buf, ts + i * 32)
        if i0 >= n_verts or i1 >= n_verts or i2 >= n_verts:
            raise W3dReadError(
                f"MESH {mesh_name!r} triangle {i} index out of bounds ({i0}, {i1}, {i2}; n_verts={n_verts})"
            )
        _check_finite((nx, ny, nz, dist), f"MESH {mesh_name!r} triangle {i} plane")
        triangles_list.append((i0, i1, i2))

    texcoords: Optional[Tuple[Tuple[float, float], ...]] = None
    if uv_slice is not None:
        us, ue = uv_slice
        if ue - us != 8 * n_verts:
            raise W3dReadError(
                f"MESH {mesh_name!r} STAGE_TEXCOORDS length mismatch ({ue - us} != {8 * n_verts})"
            )
        uvs_list: List[Tuple[float, float]] = []
        for i in range(n_verts):
            uv = struct.unpack_from("<ff", buf, us + i * 8)
            _check_finite(uv, f"MESH {mesh_name!r} uv {i}")
            uvs_list.append(uv)
        texcoords = tuple(uvs_list)

    vertex_colors: Optional[Tuple[Tuple[int, int, int, int], ...]] = None
    if dcg_slice is not None:
        ds, de = dcg_slice
        if de - ds != 4 * n_verts:
            raise W3dReadError(
                f"MESH {mesh_name!r} DCG length mismatch ({de - ds} != {4 * n_verts})"
            )
        vertex_colors = tuple(
            struct.unpack_from("<4B", buf, ds + i * 4) for i in range(n_verts)
        )

    bone_indices: Optional[Tuple[int, ...]] = None
    if inf_slice is not None:
        ins, ine = inf_slice
        if ine - ins != 8 * n_verts:
            raise W3dReadError(
                f"MESH {mesh_name!r} VERTEX_INFLUENCES length mismatch ({ine - ins} != {8 * n_verts})"
            )
        bone_indices = tuple(
            struct.unpack_from("<H", buf, ins + i * 8)[0] for i in range(n_verts)
        )

    sh = struct.unpack("<16B", shader_bytes)
    shader = W3dShader(
        depth_compare=sh[0],
        depth_mask=sh[1],
        dest_blend=sh[3],
        pri_gradient=sh[5],
        sec_gradient=sh[6],
        src_blend=sh[7],
        texturing=sh[8],
        alpha_test=sh[12],
    )

    return W3dMesh(
        name=mesh_name,
        container_name=container_name,
        attributes=attrs,
        vertices=tuple(vertices_list),
        normals=tuple(normals_list),
        triangles=tuple(triangles_list),
        texcoords=texcoords,
        texture_name=texture_name,
        vertex_colors=vertex_colors,
        bone_indices=bone_indices,
        material=material,
        shader=shader,
        user_text=user_text,
    )


def _parse_hierarchy(
    buf: Union[bytes, bytearray], start: int, end: int, depth: int
) -> W3dHierarchy:
    header: Optional[Tuple[int, bytes, int, float, float, float]] = None
    pivots_slice: Optional[Tuple[int, int]] = None
    for cid, is_cont, cs, ce in _iter_chunks(buf, start, end, depth):
        if cid == W3D_CHUNK_HIERARCHY_HEADER:
            if is_cont:
                raise W3dReadError("HIERARCHY_HEADER must be a leaf chunk")
            if header is not None:
                raise W3dReadError("duplicate HIERARCHY_HEADER")
            if ce - cs != 36:
                raise W3dReadError(f"HIERARCHY_HEADER must be 36 bytes, got {ce - cs}")
            header = struct.unpack_from("<I16sIfff", buf, cs)
        elif cid == W3D_CHUNK_PIVOTS:
            if is_cont or pivots_slice is not None:
                raise W3dReadError("duplicate or container PIVOTS chunk")
            pivots_slice = (cs, ce)
        elif is_cont:
            _validate_container_recursive(buf, cs, ce, depth + 1)

    if header is None:
        raise W3dReadError("HIERARCHY missing HIERARCHY_HEADER")
    if pivots_slice is None:
        raise W3dReadError("HIERARCHY missing PIVOTS")

    ver, raw_name, num_pivots, cx, cy, cz = header
    if ver != W3D_HTREE_VERSION_4_1:
        raise W3dReadError(f"unsupported HIERARCHY version {ver:#x} (expected 4.1)")
    _check_finite((cx, cy, cz), "HIERARCHY_HEADER center")
    if num_pivots < 1 or num_pivots > MAX_PIVOTS:
        raise W3dReadError(f"HIERARCHY num_pivots {num_pivots} outside [1, {MAX_PIVOTS}]")

    ps, pe = pivots_slice
    if pe - ps != 60 * num_pivots:
        raise W3dReadError(f"PIVOTS byte length mismatch ({pe - ps} != {60 * num_pivots})")

    pivots: List[W3dPivot] = []
    for i in range(num_pivots):
        p = struct.unpack_from("<16sIffffffffff", buf, ps + i * 60)
        pname = _decode_fixed_str(p[0])
        parent_idx = p[1]
        if i == 0:
            if parent_idx != ROOT_PARENT_IDX:
                raise W3dReadError(
                    f"pivot 0 ({pname!r}) must have parent_idx 0xFFFFFFFF, got {parent_idx:#x}"
                )
        else:
            if parent_idx >= i:
                raise W3dReadError(
                    f"pivot {i} ({pname!r}) has invalid parent_idx {parent_idx} (must be < {i})"
                )
        trans = (p[2], p[3], p[4])
        euler = (p[5], p[6], p[7])
        rot = (p[8], p[9], p[10], p[11])
        _check_finite(trans + euler + rot, f"pivot {i} ({pname!r})")
        pivots.append(
            W3dPivot(
                name=pname,
                parent_idx=parent_idx,
                translation=trans,
                euler_angles=euler,
                rotation=rot,
            )
        )

    return W3dHierarchy(
        name=_decode_fixed_str(raw_name),
        center=(cx, cy, cz),
        pivots=tuple(pivots),
    )


def _parse_hlod(
    buf: Union[bytes, bytearray], start: int, end: int, depth: int
) -> W3dHlod:
    header: Optional[Tuple[int, int, bytes, bytes]] = None
    lod_subs: Optional[List[W3dHlodSubObject]] = None
    for cid, is_cont, cs, ce in _iter_chunks(buf, start, end, depth):
        if cid == W3D_CHUNK_HLOD_HEADER:
            if is_cont:
                raise W3dReadError("HLOD_HEADER must be a leaf chunk")
            if header is not None:
                raise W3dReadError("duplicate HLOD_HEADER")
            if ce - cs != 40:
                raise W3dReadError(f"HLOD_HEADER must be 40 bytes, got {ce - cs}")
            header = struct.unpack_from("<II16s16s", buf, cs)
        elif cid == W3D_CHUNK_HLOD_LOD_ARRAY:
            if not is_cont:
                raise W3dReadError("HLOD_LOD_ARRAY must be a container chunk")
            if lod_subs is not None:
                raise W3dReadError("multiple HLOD_LOD_ARRAY entries unsupported in v1")
            declared_count: Optional[int] = None
            subs: List[W3dHlodSubObject] = []
            for scid, sis_cont, scs, sce in _iter_chunks(buf, cs, ce, depth + 1):
                if scid == W3D_CHUNK_HLOD_SUB_OBJECT_ARRAY_HEADER:
                    if sis_cont or declared_count is not None:
                        raise W3dReadError("duplicate or container HLOD_SUB_OBJECT_ARRAY_HEADER")
                    if sce - scs != 8:
                        raise W3dReadError(
                            f"HLOD_SUB_OBJECT_ARRAY_HEADER must be 8 bytes, got {sce - scs}"
                        )
                    declared_count, max_screen = struct.unpack_from("<If", buf, scs)
                    _check_finite((max_screen,), "HLOD_SUB_OBJECT_ARRAY_HEADER max_screen_size")
                    if declared_count > MAX_HLOD_SUB_OBJECTS:
                        raise W3dReadError(f"HLOD sub-object count {declared_count} exceeds cap")
                elif scid == W3D_CHUNK_HLOD_SUB_OBJECT:
                    if sis_cont:
                        raise W3dReadError("HLOD_SUB_OBJECT must be a leaf chunk")
                    if len(subs) >= MAX_HLOD_SUB_OBJECTS:
                        raise W3dReadError(
                            f"HLOD sub-object count exceeded cap {MAX_HLOD_SUB_OBJECTS}"
                        )
                    if sce - scs != 36:
                        raise W3dReadError(f"HLOD_SUB_OBJECT must be 36 bytes, got {sce - scs}")
                    bone_idx, raw_sub_name = struct.unpack_from("<I32s", buf, scs)
                    subs.append(W3dHlodSubObject(bone_index=bone_idx, name=_decode_fixed_str(raw_sub_name)))
                elif sis_cont:
                    _validate_container_recursive(buf, scs, sce, depth + 2)
            if declared_count is None:
                raise W3dReadError("HLOD_LOD_ARRAY missing SUB_OBJECT_ARRAY_HEADER")
            if len(subs) != declared_count:
                raise W3dReadError(
                    f"HLOD_LOD_ARRAY sub-object count mismatch ({len(subs)} != {declared_count})"
                )
            lod_subs = subs
        elif is_cont:
            _validate_container_recursive(buf, cs, ce, depth + 1)

    if header is None:
        raise W3dReadError("HLOD missing HLOD_HEADER")
    if lod_subs is None:
        raise W3dReadError("HLOD missing HLOD_LOD_ARRAY")

    ver, lod_count, raw_name, raw_hier = header
    if ver != W3D_HLOD_VERSION_1_0:
        raise W3dReadError(f"unsupported HLOD version {ver:#x} (expected 1.0)")
    if lod_count != 1:
        raise W3dReadError(f"unsupported HLOD lod_count {lod_count} (v1 requires 1)")
    return W3dHlod(
        name=_decode_fixed_str(raw_name),
        hierarchy_name=_decode_fixed_str(raw_hier),
        sub_objects=tuple(lod_subs),
    )


def _parse_animation(
    buf: Union[bytes, bytearray], start: int, end: int, depth: int
) -> W3dAnimation:
    header: Optional[Tuple[int, bytes, bytes, int, int]] = None
    raw_channels: List[Tuple[int, int]] = []
    raw_bit_channels: List[Tuple[int, int]] = []

    for cid, is_cont, cs, ce in _iter_chunks(buf, start, end, depth):
        if cid == W3D_CHUNK_ANIMATION_HEADER:
            if is_cont:
                raise W3dReadError("ANIMATION_HEADER must be a leaf chunk")
            if header is not None:
                raise W3dReadError("duplicate ANIMATION_HEADER")
            if ce - cs != 44:
                raise W3dReadError(f"ANIMATION_HEADER must be 44 bytes, got {ce - cs}")
            header = struct.unpack_from("<I16s16sII", buf, cs)
        elif cid == W3D_CHUNK_ANIMATION_CHANNEL:
            if is_cont:
                raise W3dReadError("ANIMATION_CHANNEL must be a leaf chunk")
            if len(raw_channels) + len(raw_bit_channels) >= MAX_ANIM_CHANNELS:
                raise W3dReadError(f"ANIMATION channel count exceeded cap {MAX_ANIM_CHANNELS}")
            raw_channels.append((cs, ce))
        elif cid == W3D_CHUNK_BIT_CHANNEL:
            if is_cont:
                raise W3dReadError("BIT_CHANNEL must be a leaf chunk")
            if len(raw_channels) + len(raw_bit_channels) >= MAX_ANIM_CHANNELS:
                raise W3dReadError(f"ANIMATION channel count exceeded cap {MAX_ANIM_CHANNELS}")
            raw_bit_channels.append((cs, ce))
        elif is_cont:
            _validate_container_recursive(buf, cs, ce, depth + 1)

    if header is None:
        raise W3dReadError("ANIMATION missing ANIMATION_HEADER")
    ver, raw_name, raw_hier, num_frames, frame_rate = header
    if ver != W3D_HANIM_VERSION_4_1:
        raise W3dReadError(f"unsupported ANIMATION version {ver:#x} (expected 4.1)")
    anim_name = _decode_fixed_str(raw_name)
    hier_name = _decode_fixed_str(raw_hier)
    if num_frames < 1 or num_frames > MAX_ANIM_FRAMES:
        raise W3dReadError(
            f"ANIMATION {anim_name!r} num_frames {num_frames} outside [1, {MAX_ANIM_FRAMES}]"
        )
    if frame_rate < 1:
        raise W3dReadError(f"ANIMATION {anim_name!r} frame_rate must be >= 1, got {frame_rate}")

    channels: List[W3dAnimChannel] = []
    seen_ch_keys = set()
    for cs, ce in raw_channels:
        if ce - cs < 12:
            raise W3dReadError(f"ANIMATION_CHANNEL truncated header ({ce - cs} < 12)")
        first_f, last_f, vlen, ch_type, pivot, _pad = struct.unpack_from("<HHHHHH", buf, cs)
        ch_key = (pivot, ch_type)
        if ch_key in seen_ch_keys:
            raise W3dReadError(
                f"ANIMATION {anim_name!r} duplicate channel (pivot={pivot}, type={ch_type})"
            )
        seen_ch_keys.add(ch_key)
        if first_f > last_f or last_f >= num_frames:
            raise W3dReadError(
                f"ANIMATION_CHANNEL invalid frame range [{first_f}, {last_f}] for num_frames={num_frames}"
            )
        if ch_type == ANIM_CHANNEL_Q:
            expected_vlen = 4
        elif ANIM_CHANNEL_X <= ch_type <= ANIM_CHANNEL_ZR:
            expected_vlen = 1
        else:
            raise W3dReadError(f"unsupported ANIMATION_CHANNEL type {ch_type}")
        if vlen != expected_vlen:
            raise W3dReadError(
                f"ANIMATION_CHANNEL type {ch_type} requires vector_len={expected_vlen}, got {vlen}"
            )
        span = last_f - first_f + 1
        count = span * vlen
        expected_bytes = 12 + count * 4
        if ce - cs != expected_bytes:
            raise W3dReadError(
                f"ANIMATION_CHANNEL payload length mismatch ({ce - cs} != {expected_bytes})"
            )
        vals = struct.unpack_from(f"<{count}f", buf, cs + 12)
        _check_finite(vals, f"ANIMATION {anim_name!r} channel pivot={pivot} type={ch_type}")
        channels.append(
            W3dAnimChannel(
                first_frame=first_f,
                last_frame=last_f,
                vector_len=vlen,
                channel_type=ch_type,
                pivot=pivot,
                values=vals,
            )
        )

    bit_channels: List[W3dBitChannel] = []
    seen_bc_keys = set()
    for cs, ce in raw_bit_channels:
        if ce - cs < 9:
            raise W3dReadError(f"BIT_CHANNEL truncated header ({ce - cs} < 9)")
        first_f, last_f, ch_type, pivot, default_byte = struct.unpack_from("<HHHHB", buf, cs)
        if ch_type != BIT_CHANNEL_VIS:
            raise W3dReadError(f"unsupported BIT_CHANNEL type {ch_type}")
        bc_key = (pivot, ch_type)
        if bc_key in seen_bc_keys:
            raise W3dReadError(
                f"ANIMATION {anim_name!r} duplicate bit_channel (pivot={pivot}, type={ch_type})"
            )
        seen_bc_keys.add(bc_key)
        if default_byte not in (0, 1):
            raise W3dReadError(f"BIT_CHANNEL default_val must be 0 or 1, got {default_byte}")
        if first_f > last_f or last_f >= num_frames:
            raise W3dReadError(
                f"BIT_CHANNEL invalid frame range [{first_f}, {last_f}] for num_frames={num_frames}"
            )
        span = last_f - first_f + 1
        nbytes = (span + 7) // 8
        expected_bytes = 9 + nbytes
        if ce - cs != expected_bytes:
            raise W3dReadError(
                f"BIT_CHANNEL payload length mismatch ({ce - cs} != {expected_bytes})"
            )
        bits_raw = buf[cs + 9 : ce]
        bits = tuple(bool((bits_raw[i >> 3] >> (i & 7)) & 1) for i in range(span))
        bit_channels.append(
            W3dBitChannel(
                first_frame=first_f,
                last_frame=last_f,
                channel_type=ch_type,
                pivot=pivot,
                default_val=bool(default_byte),
                bits=bits,
            )
        )

    return W3dAnimation(
        name=anim_name,
        hierarchy_name=hier_name,
        num_frames=num_frames,
        frame_rate=frame_rate,
        channels=tuple(channels),
        bit_channels=tuple(bit_channels),
    )


# ---------------------------------------------------------------------------
# Public API
# ---------------------------------------------------------------------------

def read_w3d_bytes(raw: bytes) -> W3dFile:
    """Parse and validate a W3D binary buffer into a `W3dFile`."""
    if not isinstance(raw, (bytes, bytearray)):
        raise W3dReadError("expected bytes or bytearray input")
    if len(raw) == 0:
        raise W3dReadError("empty W3D buffer")
    if len(raw) > MAX_W3D_BYTES:
        raise W3dReadError(f"W3D size {len(raw)} exceeds cap {MAX_W3D_BYTES}")

    hierarchy: Optional[W3dHierarchy] = None
    hlod: Optional[W3dHlod] = None
    meshes: List[W3dMesh] = []
    animations: List[W3dAnimation] = []

    try:
        for cid, is_cont, cs, ce in _iter_chunks(raw, 0, len(raw), 0):
            if not is_cont:
                raise W3dReadError(f"unexpected top-level leaf chunk 0x{cid:08X}")
            if cid == W3D_CHUNK_HIERARCHY:
                if hierarchy is not None:
                    raise W3dReadError("duplicate top-level HIERARCHY chunk")
                hierarchy = _parse_hierarchy(raw, cs, ce, 1)
            elif cid == W3D_CHUNK_MESH:
                if len(meshes) >= MAX_MESHES:
                    raise W3dReadError(f"W3D mesh count exceeded cap {MAX_MESHES}")
                meshes.append(_parse_mesh(raw, cs, ce, 1))
            elif cid == W3D_CHUNK_HLOD:
                if hlod is not None:
                    raise W3dReadError("duplicate top-level HLOD chunk")
                hlod = _parse_hlod(raw, cs, ce, 1)
            elif cid == W3D_CHUNK_ANIMATION:
                if len(animations) >= MAX_ANIMATIONS:
                    raise W3dReadError(f"W3D animation count exceeded cap {MAX_ANIMATIONS}")
                animations.append(_parse_animation(raw, cs, ce, 1))
            else:
                _validate_container_recursive(raw, cs, ce, 1)

        if hierarchy is None and not meshes and hlod is None and not animations:
            raise W3dReadError("W3D contains no recognized HIERARCHY, MESH, HLOD, or ANIMATION chunks")

        mesh_by_name = {}
        for idx, m in enumerate(meshes):
            mesh_by_name.setdefault(m.name, idx)
            if m.container_name:
                mesh_by_name[f"{m.container_name}.{m.name}"] = idx

        if hlod is not None:
            seen_sub_names = set()
            seen_mesh_indices = set()
            for sub in hlod.sub_objects:
                if sub.name in seen_sub_names:
                    raise W3dReadError(f"duplicate HLOD sub-object {sub.name!r}")
                seen_sub_names.add(sub.name)
                if meshes:
                    mesh_idx = mesh_by_name.get(sub.name)
                    if mesh_idx is None:
                        raise W3dReadError(f"HLOD sub-object {sub.name!r} does not match any MESH")
                    if mesh_idx in seen_mesh_indices:
                        raise W3dReadError(f"HLOD sub-object {sub.name!r} aliases duplicate mesh")
                    seen_mesh_indices.add(mesh_idx)

        if hierarchy is not None:
            n_pivots = len(hierarchy.pivots)
            if hlod is not None:
                if hlod.hierarchy_name.lower() != hierarchy.name.lower():
                    raise W3dReadError(
                        f"HLOD hierarchy_name {hlod.hierarchy_name!r} does not match HIERARCHY {hierarchy.name!r}"
                    )
                for sub in hlod.sub_objects:
                    if sub.bone_index >= n_pivots:
                        raise W3dReadError(
                            f"HLOD sub-object {sub.name!r} bone_index {sub.bone_index} >= num_pivots {n_pivots}"
                        )
            for m in meshes:
                if m.bone_indices is not None:
                    for bidx in m.bone_indices:
                        if bidx >= n_pivots:
                            raise W3dReadError(
                                f"MESH {m.name!r} bone index {bidx} >= num_pivots {n_pivots}"
                            )
            for anim in animations:
                if anim.hierarchy_name.lower() != hierarchy.name.lower():
                    raise W3dReadError(
                        f"ANIMATION {anim.name!r} hierarchy_name {anim.hierarchy_name!r} "
                        f"does not match HIERARCHY {hierarchy.name!r}"
                    )
                for ch in anim.channels:
                    if ch.pivot >= n_pivots:
                        raise W3dReadError(
                            f"ANIMATION {anim.name!r} channel pivot {ch.pivot} >= num_pivots {n_pivots}"
                        )
                for bc in anim.bit_channels:
                    if bc.pivot >= n_pivots:
                        raise W3dReadError(
                            f"ANIMATION {anim.name!r} bit_channel pivot {bc.pivot} >= num_pivots {n_pivots}"
                        )

        return W3dFile(
            hierarchy=hierarchy,
            meshes=tuple(meshes),
            hlod=hlod,
            animations=tuple(animations),
        )
    except W3dReadError:
        raise
    except (struct.error, IndexError, UnicodeDecodeError, OverflowError, ValueError) as exc:
        raise W3dReadError(f"W3D parse failure: {exc}") from exc


def read_w3d_file(path: Union[Path, str]) -> W3dFile:
    """Read and parse a `.w3d` file from disk, enforcing `MAX_W3D_BYTES` before full allocation."""
    if not isinstance(path, (Path, str)):
        raise W3dReadError("expected Path or str for W3D file path")
    p = Path(path)
    try:
        with p.open("rb") as fh:
            data = fh.read(MAX_W3D_BYTES + 1)
    except (OSError, ValueError) as exc:
        raise W3dReadError(f"failed to read W3D file {p}: {exc}") from exc
    if len(data) > MAX_W3D_BYTES:
        raise W3dReadError(f"W3D file {p} exceeds cap {MAX_W3D_BYTES} bytes")
    return read_w3d_bytes(data)
