"""Clean-room Westwood 3D (W3D v4.2 / HTree v4.1 / HLod v1.0 / HAnim v4.1) writer.

Chunk IDs and struct layouts verified directly against:
  Core/Libraries/Source/WWVegas/WW3D2/w3d_file.h
  Core/Libraries/Source/WWVegas/WW3D2/meshmdlio.cpp (line 1221: V = 1.0 - V flip)
"""

from __future__ import annotations

import math
import struct
from dataclasses import dataclass, field
from pathlib import Path
from typing import List, Optional, Sequence, Tuple, Union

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
W3D_CHUNK_PIVOT_FIXUPS = 0x00000103

W3D_CHUNK_ANIMATION = 0x00000200
W3D_CHUNK_ANIMATION_HEADER = 0x00000201
W3D_CHUNK_ANIMATION_CHANNEL = 0x00000202
W3D_CHUNK_BIT_CHANNEL = 0x00000203

W3D_CHUNK_HLOD = 0x00000700
W3D_CHUNK_HLOD_HEADER = 0x00000701
W3D_CHUNK_HLOD_LOD_ARRAY = 0x00000702
W3D_CHUNK_HLOD_SUB_OBJECT_ARRAY_HEADER = 0x00000703
W3D_CHUNK_HLOD_SUB_OBJECT = 0x00000704

# Versions
W3D_MESH_VERSION_4_2 = (4 << 16) | 2
W3D_HTREE_VERSION_4_1 = (4 << 16) | 1
W3D_HANIM_VERSION_4_1 = (4 << 16) | 1
W3D_HLOD_VERSION_1_0 = (1 << 16) | 0

# Mesh flags
W3D_MESH_FLAG_NONE = 0x00000000
W3D_MESH_FLAG_COLLISION_TYPE_PHYSICAL = 0x00000010
W3D_MESH_FLAG_COLLISION_TYPE_PROJECTILE = 0x00000020
W3D_MESH_FLAG_COLLISION_TYPE_VIS = 0x00000040
W3D_MESH_FLAG_COLLISION_TYPE_CAMERA = 0x00000080
W3D_MESH_FLAG_COLLISION_TYPE_VEHICLE = 0x00000100
W3D_MESH_FLAG_HIDDEN = 0x00001000
W3D_MESH_FLAG_TWO_SIDED = 0x00002000
W3D_MESH_FLAG_CAST_SHADOW = 0x00008000
W3D_MESH_FLAG_GEOMETRY_TYPE_NORMAL = 0x00000000
W3D_MESH_FLAG_GEOMETRY_TYPE_SKIN = 0x00020000

# Vertex & face channels
W3D_VERTEX_CHANNEL_LOCATION = 0x00000001
W3D_VERTEX_CHANNEL_NORMAL = 0x00000002
W3D_VERTEX_CHANNEL_TEXCOORD = 0x00000004
W3D_VERTEX_CHANNEL_COLOR = 0x00000008
W3D_VERTEX_CHANNEL_BONEID = 0x00000010
W3D_FACE_CHANNEL_FACE = 0x00000001

# Shader enums
DEPTHCOMPARE_LEQUAL = 3
DEPTHMASK_DISABLE = 0
DEPTHMASK_ENABLE = 1
ALPHATEST_DISABLE = 0
ALPHATEST_ENABLE = 1
DESTBLEND_ZERO = 0
DESTBLEND_ONE = 1
DESTBLEND_ONE_MINUS_SRC_ALPHA = 5
PRIGRADIENT_MODULATE = 1
SECGRADIENT_DISABLE = 0
SRCBLEND_ONE = 1
SRCBLEND_SRC_ALPHA = 2
TEXTURING_DISABLE = 0
TEXTURING_ENABLE = 1

# Animation channel types
ANIM_CHANNEL_X = 0
ANIM_CHANNEL_Y = 1
ANIM_CHANNEL_Z = 2
ANIM_CHANNEL_XR = 3
ANIM_CHANNEL_YR = 4
ANIM_CHANNEL_ZR = 5
ANIM_CHANNEL_Q = 6
BIT_CHANNEL_VIS = 0

ROOT_PARENT_IDX = 0xFFFFFFFF

Vec3 = Tuple[float, float, float]
Vec2 = Tuple[float, float]
Quat = Tuple[float, float, float, float]  # [X, Y, Z, W]
Tri = Tuple[int, int, int]
ColorRGB = Tuple[int, int, int]
ColorRGBA = Tuple[int, int, int, int]


def _pack_fixed_name(name: str, length: int) -> bytes:
    raw = name.encode("latin-1")[: length - 1]
    return raw.ljust(length, b"\x00")


def _pack_cstr(text: str) -> bytes:
    return text.encode("latin-1") + b"\x00"


def _compute_bounds(vertices: Sequence[Vec3]) -> Tuple[Vec3, Vec3, Vec3, float]:
    if not vertices:
        return (0.0, 0.0, 0.0), (0.0, 0.0, 0.0), (0.0, 0.0, 0.0), 0.0
    xs = [v[0] for v in vertices]
    ys = [v[1] for v in vertices]
    zs = [v[2] for v in vertices]
    vmin = (min(xs), min(ys), min(zs))
    vmax = (max(xs), max(ys), max(zs))
    center = ((vmin[0] + vmax[0]) * 0.5, (vmin[1] + vmax[1]) * 0.5, (vmin[2] + vmax[2]) * 0.5)
    radius = max(
        math.sqrt((v[0] - center[0]) ** 2 + (v[1] - center[1]) ** 2 + (v[2] - center[2]) ** 2)
        for v in vertices
    )
    return vmin, vmax, center, radius


def _tri_plane(v0: Vec3, v1: Vec3, v2: Vec3) -> Tuple[Vec3, float]:
    ux, uy, uz = v1[0] - v0[0], v1[1] - v0[1], v1[2] - v0[2]
    vx, vy, vz = v2[0] - v0[0], v2[1] - v0[1], v2[2] - v0[2]
    nx = uy * vz - uz * vy
    ny = uz * vx - ux * vz
    nz = ux * vy - uy * vx
    mag = math.sqrt(nx * nx + ny * ny + nz * nz)
    if mag > 1e-12:
        nx, ny, nz = nx / mag, ny / mag, nz / mag
    else:
        nx, ny, nz = 0.0, 0.0, 1.0
    dist = nx * v0[0] + ny * v0[1] + nz * v0[2]
    return (nx, ny, nz), dist


class W3DChunkWriter:
    """Stateless helper for framing W3D leaf and container chunks."""

    @staticmethod
    def chunk(chunk_id: int, payload: bytes) -> bytes:
        return struct.pack("<II", chunk_id, len(payload)) + payload

    @staticmethod
    def container(chunk_id: int, subchunks: Sequence[bytes]) -> bytes:
        body = b"".join(subchunks)
        return struct.pack("<II", chunk_id, len(body) | W3D_CONTAINER_FLAG) + body


# ---------------------------------------------------------------------------
# Shader & Material Helpers
# ---------------------------------------------------------------------------
def pack_shader(
    depth_compare: int = DEPTHCOMPARE_LEQUAL,
    depth_mask: int = DEPTHMASK_ENABLE,
    dest_blend: int = DESTBLEND_ZERO,
    pri_gradient: int = PRIGRADIENT_MODULATE,
    sec_gradient: int = SECGRADIENT_DISABLE,
    src_blend: int = SRCBLEND_ONE,
    texturing: int = TEXTURING_ENABLE,
    detail_color: int = 0,
    detail_alpha: int = 0,
    alpha_test: int = ALPHATEST_DISABLE,
    post_detail_color: int = 0,
    post_detail_alpha: int = 0,
) -> bytes:
    """Pack a 16-byte ``W3dShaderStruct``."""
    return struct.pack(
        "<16B",
        depth_compare,
        depth_mask,
        0,  # obsolete ColorMask
        dest_blend,
        0,  # obsolete FogFunc
        pri_gradient,
        sec_gradient,
        src_blend,
        texturing,
        detail_color,
        detail_alpha,
        0,  # obsolete ShaderPreset
        alpha_test,
        post_detail_color,
        post_detail_alpha,
        0,  # pad
    )


def shader_opaque_textured() -> bytes:
    return pack_shader(texturing=TEXTURING_ENABLE, depth_mask=DEPTHMASK_ENABLE, alpha_test=ALPHATEST_DISABLE)


def shader_opaque_untextured() -> bytes:
    return pack_shader(texturing=TEXTURING_DISABLE, depth_mask=DEPTHMASK_ENABLE, alpha_test=ALPHATEST_DISABLE)


def shader_alpha_test() -> bytes:
    return pack_shader(texturing=TEXTURING_ENABLE, depth_mask=DEPTHMASK_ENABLE, alpha_test=ALPHATEST_ENABLE)


def shader_additive() -> bytes:
    return pack_shader(
        texturing=TEXTURING_ENABLE,
        depth_mask=DEPTHMASK_DISABLE,
        src_blend=SRCBLEND_ONE,
        dest_blend=DESTBLEND_ONE,
        alpha_test=ALPHATEST_DISABLE,
    )


def pack_vertex_material(
    attributes: int = 0,
    ambient: ColorRGB = (255, 255, 255),
    diffuse: ColorRGB = (255, 255, 255),
    specular: ColorRGB = (0, 0, 0),
    emissive: ColorRGB = (0, 0, 0),
    shininess: float = 1.0,
    opacity: float = 1.0,
    translucency: float = 0.0,
) -> bytes:
    """Pack a 32-byte ``W3dVertexMaterialStruct``."""
    return struct.pack(
        "<I4B4B4B4Bfff",
        attributes,
        ambient[0], ambient[1], ambient[2], 0,
        diffuse[0], diffuse[1], diffuse[2], 0,
        specular[0], specular[1], specular[2], 0,
        emissive[0], emissive[1], emissive[2], 0,
        float(shininess),
        float(opacity),
        float(translucency),
    )


# ---------------------------------------------------------------------------
# Data containers
# ---------------------------------------------------------------------------
@dataclass
class PivotData:
    name: str
    parent_idx: int
    translation: Vec3 = (0.0, 0.0, 0.0)
    euler_angles: Vec3 = (0.0, 0.0, 0.0)
    rotation: Quat = (0.0, 0.0, 0.0, 1.0)  # [X, Y, Z, W]


@dataclass
class AnimChannelData:
    first_frame: int
    last_frame: int
    pivot: int
    channel_type: int
    values: Sequence[float]
    vector_len: Optional[int] = None


@dataclass
class BitChannelData:
    first_frame: int
    last_frame: int
    pivot: int
    bits: Sequence[bool]
    default_val: bool = True
    channel_type: int = BIT_CHANNEL_VIS


@dataclass
class MeshData:
    mesh_name: str
    vertices: Sequence[Vec3]
    normals: Sequence[Vec3]
    triangles: Sequence[Tri]
    container_name: str = ""
    texcoords: Optional[Sequence[Vec2]] = None
    texture_name: Optional[str] = None
    vertex_colors: Optional[Sequence[ColorRGBA]] = None
    bone_indices: Optional[Sequence[int]] = None
    attributes: int = W3D_MESH_FLAG_NONE
    shader: Optional[bytes] = None
    material_name: str = "DefaultMat"
    ambient: ColorRGB = (255, 255, 255)
    diffuse: ColorRGB = (255, 255, 255)
    specular: ColorRGB = (0, 0, 0)
    emissive: ColorRGB = (0, 0, 0)
    shininess: float = 1.0
    opacity: float = 1.0
    sort_level: int = 0
    tri_attributes: int = 0
    user_text: Optional[str] = None
    flip_v: bool = True
    texture_info: Optional[Tuple[int, int, int, float]] = None


# ---------------------------------------------------------------------------
# Chunk builders
# ---------------------------------------------------------------------------
def make_mesh_chunk(
    mesh_name: str,
    vertices: Sequence[Vec3],
    normals: Sequence[Vec3],
    triangles: Sequence[Tri],
    *,
    container_name: str = "",
    texcoords: Optional[Sequence[Vec2]] = None,
    texture_name: Optional[str] = None,
    vertex_colors: Optional[Sequence[ColorRGBA]] = None,
    bone_indices: Optional[Sequence[int]] = None,
    attributes: int = W3D_MESH_FLAG_NONE,
    shader: Optional[bytes] = None,
    material_name: str = "DefaultMat",
    ambient: ColorRGB = (255, 255, 255),
    diffuse: ColorRGB = (255, 255, 255),
    specular: ColorRGB = (0, 0, 0),
    emissive: ColorRGB = (0, 0, 0),
    shininess: float = 1.0,
    opacity: float = 1.0,
    sort_level: int = 0,
    tri_attributes: int = 0,
    user_text: Optional[str] = None,
    flip_v: bool = True,
    texture_info: Optional[Tuple[int, int, int, float]] = None,
) -> bytes:
    """Build a complete W3D v4.2 ``W3D_CHUNK_MESH`` container."""
    n_verts = len(vertices)
    n_tris = len(triangles)
    if len(normals) != n_verts:
        raise ValueError(f"Expected {n_verts} normals, got {len(normals)}")
    if texcoords is not None and len(texcoords) != n_verts:
        raise ValueError(f"Expected {n_verts} texcoords, got {len(texcoords)}")
    if vertex_colors is not None and len(vertex_colors) != n_verts:
        raise ValueError(f"Expected {n_verts} vertex_colors, got {len(vertex_colors)}")
    if bone_indices is not None and len(bone_indices) != n_verts:
        raise ValueError(f"Expected {n_verts} bone_indices, got {len(bone_indices)}")

    has_tex = texture_name is not None and texcoords is not None
    attrs = attributes
    vert_channels = W3D_VERTEX_CHANNEL_LOCATION | W3D_VERTEX_CHANNEL_NORMAL
    if has_tex:
        vert_channels |= W3D_VERTEX_CHANNEL_TEXCOORD
    if vertex_colors is not None:
        vert_channels |= W3D_VERTEX_CHANNEL_COLOR
    if bone_indices is not None:
        vert_channels |= W3D_VERTEX_CHANNEL_BONEID
        attrs |= W3D_MESH_FLAG_GEOMETRY_TYPE_SKIN

    vmin, vmax, sph_center, sph_radius = _compute_bounds(vertices)

    # W3dMeshHeader3Struct (exact 116 bytes)
    header3 = struct.pack(
        "<II16s16sIIIIiIIIIffffffffff",
        W3D_MESH_VERSION_4_2,
        attrs,
        _pack_fixed_name(mesh_name, 16),
        _pack_fixed_name(container_name, 16),
        n_tris,
        n_verts,
        1,          # NumMaterials
        0,          # NumDamageStages
        sort_level, # SortLevel (sint32)
        0,          # PrelitVersion
        0,          # FutureCounts[0]
        vert_channels,
        W3D_FACE_CHANNEL_FACE,
        vmin[0], vmin[1], vmin[2],
        vmax[0], vmax[1], vmax[2],
        sph_center[0], sph_center[1], sph_center[2],
        sph_radius,
    )
    assert len(header3) == 116, f"W3dMeshHeader3Struct must be 116 bytes, got {len(header3)}"

    subs: List[bytes] = [W3DChunkWriter.chunk(W3D_CHUNK_MESH_HEADER3, header3)]

    if user_text is not None:
        subs.append(W3DChunkWriter.chunk(W3D_CHUNK_MESH_USER_TEXT, _pack_cstr(user_text)))

    vert_buf = bytearray()
    for v in vertices:
        vert_buf.extend(struct.pack("<fff", float(v[0]), float(v[1]), float(v[2])))
    subs.append(W3DChunkWriter.chunk(W3D_CHUNK_VERTICES, bytes(vert_buf)))

    norm_buf = bytearray()
    for n in normals:
        norm_buf.extend(struct.pack("<fff", float(n[0]), float(n[1]), float(n[2])))
    subs.append(W3DChunkWriter.chunk(W3D_CHUNK_VERTEX_NORMALS, bytes(norm_buf)))

    if bone_indices is not None:
        inf_buf = bytearray()
        for bidx in bone_indices:
            inf_buf.extend(struct.pack("<H6x", int(bidx) & 0xFFFF))
        subs.append(W3DChunkWriter.chunk(W3D_CHUNK_VERTEX_INFLUENCES, bytes(inf_buf)))

    tri_buf = bytearray()
    for i0, i1, i2 in triangles:
        tn, dist = _tri_plane(vertices[i0], vertices[i1], vertices[i2])
        tri_buf.extend(
            struct.pack("<IIIIffff", int(i0), int(i1), int(i2), tri_attributes, tn[0], tn[1], tn[2], dist)
        )
    subs.append(W3DChunkWriter.chunk(W3D_CHUNK_TRIANGLES, bytes(tri_buf)))

    # Shade indices (simple sequential indices)
    shade_buf = struct.pack(f"<{n_verts}I", *range(n_verts))
    subs.append(W3DChunkWriter.chunk(W3D_CHUNK_VERTEX_SHADE_INDICES, shade_buf))

    tex_count = 1 if has_tex else 0
    mat_info = struct.pack("<IIII", 1, 1, 1, tex_count)
    subs.append(W3DChunkWriter.chunk(W3D_CHUNK_MATERIAL_INFO, mat_info))

    vmat_struct = pack_vertex_material(
        ambient=ambient,
        diffuse=diffuse,
        specular=specular,
        emissive=emissive,
        shininess=shininess,
        opacity=opacity,
    )
    vmat_chunk = W3DChunkWriter.container(
        W3D_CHUNK_VERTEX_MATERIAL,
        [
            W3DChunkWriter.chunk(W3D_CHUNK_VERTEX_MATERIAL_NAME, _pack_cstr(material_name)),
            W3DChunkWriter.chunk(W3D_CHUNK_VERTEX_MATERIAL_INFO, vmat_struct),
        ],
    )
    subs.append(W3DChunkWriter.container(W3D_CHUNK_VERTEX_MATERIALS, [vmat_chunk]))

    if shader is None:
        shader = shader_opaque_textured() if has_tex else shader_opaque_untextured()
    if len(shader) != 16:
        raise ValueError(f"W3dShaderStruct must be 16 bytes, got {len(shader)}")
    subs.append(W3DChunkWriter.chunk(W3D_CHUNK_SHADERS, shader))

    if has_tex:
        assert texture_name is not None
        tex_subs = [W3DChunkWriter.chunk(W3D_CHUNK_TEXTURE_NAME, _pack_cstr(texture_name))]
        if texture_info is not None:
            t_attrs, anim_type, frame_count, frame_rate = texture_info
            tex_subs.append(
                W3DChunkWriter.chunk(
                    W3D_CHUNK_TEXTURE_INFO,
                    struct.pack("<HHIf", t_attrs, anim_type, frame_count, float(frame_rate)),
                )
            )
        tex_chunk = W3DChunkWriter.container(W3D_CHUNK_TEXTURE, tex_subs)
        subs.append(W3DChunkWriter.container(W3D_CHUNK_TEXTURES, [tex_chunk]))

    pass_subs: List[bytes] = [
        W3DChunkWriter.chunk(W3D_CHUNK_VERTEX_MATERIAL_IDS, struct.pack("<I", 0)),
        W3DChunkWriter.chunk(W3D_CHUNK_SHADER_IDS, struct.pack("<I", 0)),
    ]
    if vertex_colors is not None:
        dcg = bytearray()
        for r, g, b, a in vertex_colors:
            dcg.extend(struct.pack("<4B", r & 0xFF, g & 0xFF, b & 0xFF, a & 0xFF))
        pass_subs.append(W3DChunkWriter.chunk(W3D_CHUNK_DCG, bytes(dcg)))

    if has_tex:
        assert texcoords is not None
        uv_buf = bytearray()
        for u, v in texcoords:
            out_v = (1.0 - float(v)) if flip_v else float(v)
            uv_buf.extend(struct.pack("<ff", float(u), out_v))
        stage_subs = [
            W3DChunkWriter.chunk(W3D_CHUNK_TEXTURE_IDS, struct.pack("<I", 0)),
            W3DChunkWriter.chunk(W3D_CHUNK_STAGE_TEXCOORDS, bytes(uv_buf)),
        ]
        pass_subs.append(W3DChunkWriter.container(W3D_CHUNK_TEXTURE_STAGE, stage_subs))

    subs.append(W3DChunkWriter.container(W3D_CHUNK_MATERIAL_PASS, pass_subs))
    return W3DChunkWriter.container(W3D_CHUNK_MESH, subs)


def make_hierarchy_chunk(
    name: str,
    pivots: Sequence[PivotData],
    center: Vec3 = (0.0, 0.0, 0.0),
) -> bytes:
    """Build a W3D v4.1 ``W3D_CHUNK_HIERARCHY`` container.

    Pivot 0 MUST be ``RootTransform`` with ``parent_idx == 0xFFFFFFFF``.
    """
    if not pivots:
        raise ValueError("Hierarchy requires at least RootTransform pivot")
    if pivots[0].name != "RootTransform" or pivots[0].parent_idx != ROOT_PARENT_IDX:
        raise ValueError("Pivot 0 must be named 'RootTransform' with parent_idx=0xFFFFFFFF")

    header = struct.pack(
        "<I16sIfff",
        W3D_HTREE_VERSION_4_1,
        _pack_fixed_name(name, 16),
        len(pivots),
        float(center[0]), float(center[1]), float(center[2]),
    )
    assert len(header) == 36

    piv_buf = bytearray()
    for p in pivots:
        t = p.translation
        e = p.euler_angles
        q = p.rotation
        piv_buf.extend(
            struct.pack(
                "<16sIffffffffff",
                _pack_fixed_name(p.name, 16),
                p.parent_idx & 0xFFFFFFFF,
                float(t[0]), float(t[1]), float(t[2]),
                float(e[0]), float(e[1]), float(e[2]),
                float(q[0]), float(q[1]), float(q[2]), float(q[3]),
            )
        )
    assert len(piv_buf) == 60 * len(pivots)

    return W3DChunkWriter.container(
        W3D_CHUNK_HIERARCHY,
        [
            W3DChunkWriter.chunk(W3D_CHUNK_HIERARCHY_HEADER, header),
            W3DChunkWriter.chunk(W3D_CHUNK_PIVOTS, bytes(piv_buf)),
        ],
    )


def make_hlod_chunk(
    name: str,
    hierarchy_name: str,
    sub_objects: Sequence[Tuple[int, str]],
    max_screen_size: float = 3.4e38,
) -> bytes:
    """Build a W3D v1.0 ``W3D_CHUNK_HLOD`` container.

    ``sub_objects`` is a sequence of ``(bone_index, full_mesh_name)`` where
    ``full_mesh_name`` is formatted ``"<Container>.<Mesh>"``.
    """
    header = struct.pack(
        "<II16s16s",
        W3D_HLOD_VERSION_1_0,
        1,  # LodCount
        _pack_fixed_name(name, 16),
        _pack_fixed_name(hierarchy_name, 16),
    )
    assert len(header) == 40

    arr_hdr = struct.pack("<If", len(sub_objects), float(max_screen_size))
    lod_subs: List[bytes] = [W3DChunkWriter.chunk(W3D_CHUNK_HLOD_SUB_OBJECT_ARRAY_HEADER, arr_hdr)]
    for bone_idx, full_name in sub_objects:
        entry = struct.pack("<I32s", int(bone_idx) & 0xFFFFFFFF, _pack_fixed_name(full_name, 32))
        assert len(entry) == 36
        lod_subs.append(W3DChunkWriter.chunk(W3D_CHUNK_HLOD_SUB_OBJECT, entry))

    return W3DChunkWriter.container(
        W3D_CHUNK_HLOD,
        [
            W3DChunkWriter.chunk(W3D_CHUNK_HLOD_HEADER, header),
            W3DChunkWriter.container(W3D_CHUNK_HLOD_LOD_ARRAY, lod_subs),
        ],
    )


def make_animation_chunk(
    name: str,
    hierarchy_name: str,
    num_frames: int,
    frame_rate: int,
    channels: Sequence[AnimChannelData],
    bit_channels: Sequence[BitChannelData] = (),
) -> bytes:
    """Build a W3D v4.1 ``W3D_CHUNK_ANIMATION`` container.

    Header ``Name`` is the animation basename; ``HierarchyName`` is the HTree name.
    SAGE registers this as ``<HierarchyName>.<Name>``.
    """
    header = struct.pack(
        "<I16s16sII",
        W3D_HANIM_VERSION_4_1,
        _pack_fixed_name(name, 16),
        _pack_fixed_name(hierarchy_name, 16),
        int(num_frames),
        int(frame_rate),
    )
    assert len(header) == 44

    subs: List[bytes] = [W3DChunkWriter.chunk(W3D_CHUNK_ANIMATION_HEADER, header)]

    for ch in channels:
        vlen = ch.vector_len if ch.vector_len is not None else (4 if ch.channel_type == ANIM_CHANNEL_Q else 1)
        span = ch.last_frame - ch.first_frame + 1
        expected = span * vlen
        if len(ch.values) != expected:
            raise ValueError(f"Channel pivot={ch.pivot} type={ch.channel_type}: expected {expected} floats, got {len(ch.values)}")
        ch_hdr = struct.pack("<HHHHHH", ch.first_frame, ch.last_frame, vlen, ch.channel_type, ch.pivot, 0)
        ch_data = struct.pack(f"<{expected}f", *[float(x) for x in ch.values])
        subs.append(W3DChunkWriter.chunk(W3D_CHUNK_ANIMATION_CHANNEL, ch_hdr + ch_data))

    for bc in bit_channels:
        span = bc.last_frame - bc.first_frame + 1
        if len(bc.bits) != span:
            raise ValueError(f"Bit channel pivot={bc.pivot}: expected {span} bits, got {len(bc.bits)}")
        nbytes = (span + 7) // 8
        bits_buf = bytearray(nbytes)
        for i, bit in enumerate(bc.bits):
            if bit:
                bits_buf[i >> 3] |= 1 << (i & 7)
        bc_hdr = struct.pack("<HHHHB", bc.first_frame, bc.last_frame, bc.channel_type, bc.pivot, 1 if bc.default_val else 0)
        subs.append(W3DChunkWriter.chunk(W3D_CHUNK_BIT_CHANNEL, bc_hdr + bytes(bits_buf)))

    return W3DChunkWriter.container(W3D_CHUNK_ANIMATION, subs)


# ---------------------------------------------------------------------------
# High-level file writers
# ---------------------------------------------------------------------------
def write_static_model(
    path: Union[Path, str],
    mesh_name: str,
    vertices: Sequence[Vec3],
    normals: Sequence[Vec3],
    triangles: Sequence[Tri],
    **mesh_kwargs: object,
) -> Path:
    """Write a single-mesh static W3D file (standalone ``MESH`` chunk)."""
    out_path = Path(path)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    chunk = make_mesh_chunk(mesh_name, vertices, normals, triangles, **mesh_kwargs)  # type: ignore[arg-type]
    out_path.write_bytes(chunk)
    return out_path


def write_hierarchical_model(
    path: Union[Path, str],
    model_name: str,
    pivots: Sequence[PivotData],
    sub_meshes: Sequence[Tuple[int, MeshData]],
    *,
    center: Vec3 = (0.0, 0.0, 0.0),
    max_screen_size: float = 3.4e38,
) -> Path:
    """Write a hierarchical W3D file containing HTree + sub-meshes + HLod."""
    out_path = Path(path)
    out_path.parent.mkdir(parents=True, exist_ok=True)

    parts: List[bytes] = [make_hierarchy_chunk(model_name, pivots, center=center)]
    hlod_entries: List[Tuple[int, str]] = []
    for bone_idx, md in sub_meshes:
        container = md.container_name or model_name
        parts.append(
            make_mesh_chunk(
                md.mesh_name,
                md.vertices,
                md.normals,
                md.triangles,
                container_name=container,
                texcoords=md.texcoords,
                texture_name=md.texture_name,
                vertex_colors=md.vertex_colors,
                bone_indices=md.bone_indices,
                attributes=md.attributes,
                shader=md.shader,
                material_name=md.material_name,
                ambient=md.ambient,
                diffuse=md.diffuse,
                specular=md.specular,
                emissive=md.emissive,
                shininess=md.shininess,
                opacity=md.opacity,
                sort_level=md.sort_level,
                tri_attributes=md.tri_attributes,
                user_text=md.user_text,
                flip_v=md.flip_v,
                texture_info=md.texture_info,
            )
        )
        hlod_entries.append((bone_idx, f"{container}.{md.mesh_name}"))

    parts.append(make_hlod_chunk(model_name, model_name, hlod_entries, max_screen_size=max_screen_size))
    out_path.write_bytes(b"".join(parts))
    return out_path


def write_animation(
    path: Union[Path, str],
    anim_name: str,
    hierarchy_name: str,
    num_frames: int,
    frame_rate: int,
    channels: Sequence[AnimChannelData],
    bit_channels: Sequence[BitChannelData] = (),
) -> Path:
    """Write a standalone W3D animation (``W3D_CHUNK_ANIMATION``) file."""
    out_path = Path(path)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    data = make_animation_chunk(anim_name, hierarchy_name, num_frames, frame_rate, channels, bit_channels)
    out_path.write_bytes(data)
    return out_path


# ---------------------------------------------------------------------------
# Parser for tests & validation
# ---------------------------------------------------------------------------
def parse_w3d_chunks(data: bytes) -> List[Tuple[int, bool, object]]:
    """Recursively parse W3D chunks into ``[(chunk_id, is_container, payload_or_children), ...]``."""
    out: List[Tuple[int, bool, object]] = []
    pos = 0
    total = len(data)
    while pos + 8 <= total:
        chunk_id, raw_size = struct.unpack_from("<II", data, pos)
        pos += 8
        is_container = bool(raw_size & W3D_CONTAINER_FLAG)
        size = raw_size & ~W3D_CONTAINER_FLAG
        if pos + size > total:
            raise ValueError(f"W3D chunk 0x{chunk_id:08X} overflows buffer ({pos + size} > {total})")
        payload = data[pos : pos + size]
        pos += size
        if is_container:
            out.append((chunk_id, True, parse_w3d_chunks(payload)))
        else:
            out.append((chunk_id, False, payload))
    return out
