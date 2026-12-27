# SPDX-License-Identifier: GPL-3.0-or-later
"""Pure-stdlib deterministic glTF 2.0 binary (`.glb`) exporter & validator for W3D models.

Coordinate convention (`PORTING.md` §2 rule 6, right-handed det = +1, preserves winding):
  - W3D Z-up `(x, y, z)` -> glTF Y-up `(x, z, -y)`
  - W3D quaternion `(qx, qy, qz, qw)` -> glTF `(qx, qz, -qy, qw)` (normalized)
  - W3D UV `(u, v)` -> glTF `(u, 1.0 - v)` (`meshmdlio.cpp:1221` parity)

Animation composition matches `Core/Libraries/Source/WWVegas/WW3D2/htree.cpp:325`:
  `curr_tm = BaseTransform * anim_tm`

All conversion, validation, and export failures raise `GlbWriteError` (never leaking
raw `ZeroDivisionError`, `AttributeError`, `RecursionError`, `OSError`, or `W3dReadError`).
"""

from __future__ import annotations

import hashlib
import json
import math
import struct
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Set, Tuple, Union

from tools.asset_gen.export_godot.w3d_reader import (
    ANIM_CHANNEL_Q,
    ANIM_CHANNEL_X,
    ANIM_CHANNEL_XR,
    ANIM_CHANNEL_Y,
    ANIM_CHANNEL_YR,
    ANIM_CHANNEL_Z,
    ANIM_CHANNEL_ZR,
    BIT_CHANNEL_VIS,
    W3D_MESH_FLAG_CAST_SHADOW,
    W3D_MESH_FLAG_HIDDEN,
    W3D_MESH_FLAG_TWO_SIDED,
    W3dAnimChannel,
    W3dAnimation,
    W3dFile,
    W3dMesh,
    W3dReadError,
    read_w3d_file,
)

GLB_MAGIC = b"glTF"
GLB_VERSION = 2
GLB_CHUNK_JSON = 0x4E4F534A  # "JSON"
GLB_CHUNK_BIN = 0x004E4942   # "BIN\0"

ARRAY_BUFFER = 34962
ELEMENT_ARRAY_BUFFER = 34963

COMP_UNSIGNED_BYTE = 5121
COMP_UNSIGNED_SHORT = 5123
COMP_UNSIGNED_INT = 5125
COMP_FLOAT = 5126

_COMP_SIZES = {
    COMP_UNSIGNED_BYTE: 1,
    COMP_UNSIGNED_SHORT: 2,
    COMP_UNSIGNED_INT: 4,
    COMP_FLOAT: 4,
}
_TYPE_COUNTS = {
    "SCALAR": 1,
    "VEC2": 2,
    "VEC3": 3,
    "VEC4": 4,
    "MAT2": 4,
    "MAT3": 9,
    "MAT4": 16,
}

Vec3 = Tuple[float, float, float]
Quat = Tuple[float, float, float, float]


class GlbWriteError(ValueError):
    """Typed error raised on invalid W3D->GLB conversion or GLB structure validation failure."""


# ---------------------------------------------------------------------------
# Numeric & coordinate transform helpers
# ---------------------------------------------------------------------------

def _is_strict_int(value: object) -> bool:
    return type(value) is int


def _is_finite_number(value: object) -> bool:
    if isinstance(value, bool):
        return False
    if isinstance(value, int):
        return True
    if isinstance(value, float):
        return math.isfinite(value)
    return False


def _reject_json_constant(token: str) -> object:
    raise GlbWriteError(f"non-standard JSON numeric constant forbidden: {token!r}")


def _parse_finite_json_float(token: str) -> float:
    val = float(token)
    if not math.isfinite(val):
        raise GlbWriteError(f"non-finite JSON float forbidden: {token!r}")
    return val


def _clean_f32(value: float) -> float:
    """Round-trip through IEEE-754 float32, reject non-finite, and scrub `-0.0` to `0.0`."""
    try:
        if not isinstance(value, (int, float)) or isinstance(value, bool) or not math.isfinite(value):
            raise GlbWriteError(f"non-finite float value: {value!r}")
        packed = struct.pack("<f", float(value))
    except OverflowError as exc:
        raise GlbWriteError(f"float32 overflow on value: {value!r}") from exc
    out = struct.unpack("<f", packed)[0]
    if not math.isfinite(out):
        raise GlbWriteError(f"float32 overflow on value: {value!r}")
    return 0.0 if out == 0.0 else out


def _check_finite_seq(values: Sequence[float], ctx: str) -> None:
    for v in values:
        try:
            finite = isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v)
        except OverflowError as exc:
            raise GlbWriteError(f"numeric overflow in {ctx}: {v!r}") from exc
        if not finite:
            raise GlbWriteError(f"non-finite float in {ctx}: {v!r}")


def _normalize_vec3(v: Vec3, fallback: Vec3 = (0.0, 1.0, 0.0)) -> Vec3:
    _check_finite_seq(v, "vec3")
    x, y, z = v
    mag = math.sqrt(x * x + y * y + z * z)
    if mag < 1e-12:
        return fallback
    if not math.isfinite(mag):
        raise GlbWriteError(f"vec3 magnitude overflow: {v!r}")
    return (x / mag, y / mag, z / mag)


def _normalize_quat(q: Quat) -> Quat:
    _check_finite_seq(q, "quat")
    x, y, z, w = q
    mag = math.sqrt(x * x + y * y + z * z + w * w)
    if mag < 1e-12:
        return (0.0, 0.0, 0.0, 1.0)
    if not math.isfinite(mag):
        raise GlbWriteError(f"quat magnitude overflow: {q!r}")
    return (x / mag, y / mag, z / mag, w / mag)


def _quat_mul(a: Quat, b: Quat) -> Quat:
    ax, ay, az, aw = a
    bx, by, bz, bw = b
    return (
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    )


def _quat_rotate_vec3(q: Quat, v: Vec3) -> Vec3:
    _check_finite_seq(v, "quat_rotate_vec3")
    qx, qy, qz, qw = _normalize_quat(q)
    vx, vy, vz = v
    tx = 2.0 * (qy * vz - qz * vy)
    ty = 2.0 * (qz * vx - qx * vz)
    tz = 2.0 * (qx * vy - qy * vx)
    return (
        vx + qw * tx + (qy * tz - qz * ty),
        vy + qw * ty + (qz * tx - qx * tz),
        vz + qw * tz + (qx * ty - qy * tx),
    )


def _euler_xyz_to_quat(rx: float, ry: float, rz: float) -> Quat:
    """Compose W3D Euler angles as `Rz * Ry * Rx`."""
    _check_finite_seq((rx, ry, rz), "euler")
    qx = (math.sin(rx * 0.5), 0.0, 0.0, math.cos(rx * 0.5))
    qy = (0.0, math.sin(ry * 0.5), 0.0, math.cos(ry * 0.5))
    qz = (0.0, 0.0, math.sin(rz * 0.5), math.cos(rz * 0.5))
    return _normalize_quat(_quat_mul(qz, _quat_mul(qy, qx)))


def w3d_vec3_to_gltf(v: Vec3) -> Vec3:
    """Convert W3D Z-up `(x, y, z)` to glTF Y-up `(x, z, -y)` (det = +1)."""
    _check_finite_seq(v, "w3d_vec3_to_gltf")
    return (_clean_f32(v[0]), _clean_f32(v[2]), _clean_f32(-v[1]))


def w3d_normal_to_gltf(n: Vec3) -> Vec3:
    """Convert and re-normalize a W3D normal into glTF Y-up space."""
    _check_finite_seq(n, "w3d_normal_to_gltf")
    nx, ny, nz = _normalize_vec3((n[0], n[2], -n[1]), fallback=(0.0, 1.0, 0.0))
    return (_clean_f32(nx), _clean_f32(ny), _clean_f32(nz))


def w3d_quat_to_gltf(q: Quat) -> Quat:
    """Conjugate W3D quaternion `(qx, qy, qz, qw)` into glTF Y-up `(qx, qz, -qy, qw)`."""
    _check_finite_seq(q, "w3d_quat_to_gltf")
    qx, qy, qz, qw = _normalize_quat((q[0], q[2], -q[1], q[3]))
    return (_clean_f32(qx), _clean_f32(qy), _clean_f32(qz), _clean_f32(qw))


def w3d_uv_to_gltf(uv: Tuple[float, float]) -> Tuple[float, float]:
    """Flip V (`1.0 - v`) per `meshmdlio.cpp:1221`."""
    _check_finite_seq(uv, "w3d_uv_to_gltf")
    return (_clean_f32(uv[0]), _clean_f32(1.0 - uv[1]))


def _texture_to_png_name(tex: Optional[str]) -> Optional[str]:
    if not tex:
        return None
    name = tex.replace("\\", "/").split("/")[-1].strip().lower()
    if not name:
        return None
    if name.endswith(".tga"):
        return name[:-4] + ".png"
    if name.endswith(".png"):
        return name
    raise GlbWriteError(f"unsupported texture format {tex!r} (expected .tga or .png)")


# ---------------------------------------------------------------------------
# glTF buffer builder
# ---------------------------------------------------------------------------

class _BinBuilder:
    def __init__(self) -> None:
        self.buf = bytearray()
        self.buffer_views: List[Dict[str, object]] = []
        self.accessors: List[Dict[str, object]] = []

    def _align4(self) -> None:
        rem = len(self.buf) & 3
        if rem:
            self.buf.extend(b"\x00" * (4 - rem))

    def add_accessor(
        self,
        raw_bytes: bytes,
        *,
        component_type: int,
        count: int,
        acc_type: str,
        target: Optional[int] = None,
        min_vals: Optional[Sequence[Union[int, float]]] = None,
        max_vals: Optional[Sequence[Union[int, float]]] = None,
        normalized: bool = False,
    ) -> int:
        self._align4()
        offset = len(self.buf)
        self.buf.extend(raw_bytes)
        bv: Dict[str, object] = {
            "buffer": 0,
            "byteLength": len(raw_bytes),
            "byteOffset": offset,
        }
        if target is not None:
            bv["target"] = target
        bv_idx = len(self.buffer_views)
        self.buffer_views.append(bv)

        acc: Dict[str, object] = {
            "bufferView": bv_idx,
            "componentType": component_type,
            "count": count,
            "type": acc_type,
        }
        if normalized:
            acc["normalized"] = True
        if min_vals is not None:
            acc["min"] = list(min_vals)
        if max_vals is not None:
            acc["max"] = list(max_vals)
        acc_idx = len(self.accessors)
        self.accessors.append(acc)
        return acc_idx

    def finish_padded(self) -> bytes:
        self._align4()
        return bytes(self.buf)


def _sample_scalar_channel(ch: W3dAnimChannel, frame: int) -> float:
    if frame < ch.first_frame or frame > ch.last_frame:
        return 0.0
    return ch.values[frame - ch.first_frame]


def _sample_quat_channel(ch: W3dAnimChannel, frame: int) -> Quat:
    if frame < ch.first_frame or frame > ch.last_frame:
        return (0.0, 0.0, 0.0, 1.0)
    idx = (frame - ch.first_frame) * 4
    return (ch.values[idx], ch.values[idx + 1], ch.values[idx + 2], ch.values[idx + 3])


def _is_zero_vec3(v: Vec3) -> bool:
    return v[0] == 0.0 and v[1] == 0.0 and v[2] == 0.0


def _is_identity_quat(q: Quat) -> bool:
    return (
        abs(q[0]) < 1e-6
        and abs(q[1]) < 1e-6
        and abs(q[2]) < 1e-6
        and abs(q[3] - 1.0) < 1e-6
    )


def _build_material_dict(mesh: W3dMesh) -> Dict[str, object]:
    m = mesh.material
    _check_finite_seq(
        (m.opacity, m.shininess, *m.diffuse, *m.emissive),
        f"material {m.name!r}",
    )
    is_housecolor = mesh.name.upper().startswith("HOUSECOLOR")
    base_name = m.name
    if is_housecolor and not base_name.upper().startswith("HOUSECOLOR"):
        mat_name = f"HOUSECOLOR_{base_name}"
    else:
        mat_name = base_name

    opacity = _clean_f32(max(0.0, min(1.0, m.opacity)))
    base_color = [
        _clean_f32(max(0.0, min(1.0, m.diffuse[0] / 255.0))),
        _clean_f32(max(0.0, min(1.0, m.diffuse[1] / 255.0))),
        _clean_f32(max(0.0, min(1.0, m.diffuse[2] / 255.0))),
        opacity,
    ]
    roughness = _clean_f32(max(0.05, min(1.0, 1.0 - min(max(0.0, m.shininess), 64.0) / 64.0)))
    mat: Dict[str, object] = {
        "name": mat_name,
        "pbrMetallicRoughness": {
            "baseColorFactor": base_color,
            "metallicFactor": 0.0,
            "roughnessFactor": roughness,
        },
        "extras": {
            "lc_cast_shadow": bool(mesh.attributes & W3D_MESH_FLAG_CAST_SHADOW),
            "lc_hidden": bool(mesh.attributes & W3D_MESH_FLAG_HIDDEN),
            "lc_housecolor": is_housecolor,
            "lc_shader_kind": mesh.shader.shader_kind,
            "lc_texture": _texture_to_png_name(mesh.texture_name),
        },
    }
    if m.emissive != (0, 0, 0):
        mat["emissiveFactor"] = [
            _clean_f32(max(0.0, min(1.0, m.emissive[0] / 255.0))),
            _clean_f32(max(0.0, min(1.0, m.emissive[1] / 255.0))),
            _clean_f32(max(0.0, min(1.0, m.emissive[2] / 255.0))),
        ]
    if mesh.attributes & W3D_MESH_FLAG_TWO_SIDED:
        mat["doubleSided"] = True
    shader_kind = mesh.shader.shader_kind
    if shader_kind == "alpha_test":
        mat["alphaMode"] = "MASK"
        mat["alphaCutoff"] = 0.5
    elif shader_kind == "additive" or opacity < 0.999:
        mat["alphaMode"] = "BLEND"
    return mat


def _pack_glb(gltf: Dict[str, object], bin_data: bytes) -> bytes:
    try:
        json_raw = json.dumps(
            gltf,
            sort_keys=True,
            separators=(",", ":"),
            allow_nan=False,
        ).encode("utf-8")
    except (TypeError, ValueError, RecursionError) as exc:
        raise GlbWriteError(f"failed to serialize GLB JSON: {exc}") from exc

    json_pad = (4 - (len(json_raw) & 3)) & 3
    json_chunk = json_raw + (b" " * json_pad)

    bin_pad = (4 - (len(bin_data) & 3)) & 3
    bin_chunk = bin_data + (b"\x00" * bin_pad)

    total_length = 12 + 8 + len(json_chunk) + 8 + len(bin_chunk)
    header = struct.pack("<4sII", GLB_MAGIC, GLB_VERSION, total_length)
    return (
        header
        + struct.pack("<II", len(json_chunk), GLB_CHUNK_JSON)
        + json_chunk
        + struct.pack("<II", len(bin_chunk), GLB_CHUNK_BIN)
        + bin_chunk
    )


# ---------------------------------------------------------------------------
# Public API
# ---------------------------------------------------------------------------

def w3d_to_glb_bytes(
    model: W3dFile,
    animations: Sequence[Tuple[str, W3dAnimation]] = (),
) -> bytes:
    """Convert a parsed `W3dFile` (and optional named animations) to glTF 2.0 `.glb` bytes."""
    if not isinstance(model, W3dFile):
        raise GlbWriteError("expected W3dFile instance")
    if not model.meshes:
        raise GlbWriteError("W3D model contains no meshes")

    try:
        bb = _BinBuilder()
        nodes: List[Dict[str, object]] = []
        children_by_node: Dict[int, List[int]] = {}
        bone_meshes: Dict[int, List[W3dMesh]] = {}

        if model.hierarchy is not None:
            scene_name = model.hierarchy.name or model.meshes[0].container_name or model.meshes[0].name
            pivots = model.hierarchy.pivots
            if not pivots:
                raise GlbWriteError("W3D hierarchy has zero pivots")
            for idx, piv in enumerate(pivots):
                node: Dict[str, object] = {"name": piv.name}
                t_gltf = w3d_vec3_to_gltf(piv.translation)
                if not _is_zero_vec3(t_gltf):
                    node["translation"] = list(t_gltf)
                q_gltf = w3d_quat_to_gltf(piv.rotation)
                if not _is_identity_quat(q_gltf):
                    node["rotation"] = list(q_gltf)
                nodes.append(node)
                if idx > 0:
                    if not (0 <= piv.parent_idx < idx):
                        raise GlbWriteError(
                            f"pivot {idx} ({piv.name!r}) has invalid parent_idx {piv.parent_idx}"
                        )
                    children_by_node.setdefault(piv.parent_idx, []).append(idx)

            for parent_idx in sorted(children_by_node):
                nodes[parent_idx]["children"] = children_by_node[parent_idx]

            if model.hlod is not None:
                if not model.hlod.sub_objects:
                    raise GlbWriteError("HLOD contains zero sub-objects")
                mesh_by_name: Dict[str, W3dMesh] = {}
                for m in model.meshes:
                    if m.container_name:
                        mesh_by_name[f"{m.container_name}.{m.name}"] = m
                    mesh_by_name.setdefault(m.name, m)
                referenced: Set[int] = set()
                for sub in model.hlod.sub_objects:
                    if not (0 <= sub.bone_index < len(pivots)):
                        raise GlbWriteError(
                            f"HLOD sub-object {sub.name!r} bone_index {sub.bone_index} out of range"
                        )
                    target_mesh = mesh_by_name.get(sub.name)
                    if target_mesh is None:
                        raise GlbWriteError(f"HLOD sub-object {sub.name!r} not found in meshes")
                    if id(target_mesh) in referenced:
                        raise GlbWriteError(f"duplicate HLOD sub-object reference to mesh {sub.name!r}")
                    referenced.add(id(target_mesh))
                    bone_meshes.setdefault(sub.bone_index, []).append(target_mesh)
                for m in model.meshes:
                    if id(m) not in referenced:
                        raise GlbWriteError(f"mesh {m.name!r} is not referenced by HLOD")
            else:
                bone_meshes[0] = list(model.meshes)
        else:
            scene_name = model.meshes[0].container_name or model.meshes[0].name
            nodes.append({"name": "RootTransform"})
            bone_meshes[0] = list(model.meshes)

        materials: List[Dict[str, object]] = []
        mat_key_to_idx: Dict[str, int] = {}
        gltf_meshes: List[Dict[str, object]] = []

        for bone_idx in sorted(bone_meshes):
            primitives: List[Dict[str, object]] = []
            for mesh in bone_meshes[bone_idx]:
                if mesh.bone_indices is not None:
                    uniq_bones = set(mesh.bone_indices)
                    if len(uniq_bones) > 1:
                        raise GlbWriteError(
                            f"multi-bone skinned mesh {mesh.name!r} is not supported in v1"
                        )
                    if uniq_bones and next(iter(uniq_bones)) != bone_idx:
                        raise GlbWriteError(
                            f"mesh {mesh.name!r} bone index does not match assigned node {bone_idx}"
                        )
                n_verts = len(mesh.vertices)
                n_tris = len(mesh.triangles)
                if n_verts < 1 or n_tris < 1:
                    raise GlbWriteError(
                        f"mesh {mesh.name!r} must have >=1 vertex and >=1 triangle"
                    )
                if len(mesh.normals) != n_verts:
                    raise GlbWriteError(f"mesh {mesh.name!r} normal count mismatch")

                mat_dict = _build_material_dict(mesh)
                mat_key = json.dumps(mat_dict, sort_keys=True, separators=(",", ":"), allow_nan=False)
                mat_idx = mat_key_to_idx.get(mat_key)
                if mat_idx is None:
                    mat_idx = len(materials)
                    mat_key_to_idx[mat_key] = mat_idx
                    materials.append(mat_dict)

                pos_vals = [w3d_vec3_to_gltf(v) for v in mesh.vertices]
                min_x = min(p[0] for p in pos_vals)
                min_y = min(p[1] for p in pos_vals)
                min_z = min(p[2] for p in pos_vals)
                max_x = max(p[0] for p in pos_vals)
                max_y = max(p[1] for p in pos_vals)
                max_z = max(p[2] for p in pos_vals)
                pos_buf = bytearray()
                for px, py, pz in pos_vals:
                    pos_buf.extend(struct.pack("<fff", px, py, pz))
                pos_acc = bb.add_accessor(
                    bytes(pos_buf),
                    component_type=COMP_FLOAT,
                    count=n_verts,
                    acc_type="VEC3",
                    target=ARRAY_BUFFER,
                    min_vals=[min_x, min_y, min_z],
                    max_vals=[max_x, max_y, max_z],
                )

                norm_buf = bytearray()
                for n in mesh.normals:
                    nx, ny, nz = w3d_normal_to_gltf(n)
                    norm_buf.extend(struct.pack("<fff", nx, ny, nz))
                norm_acc = bb.add_accessor(
                    bytes(norm_buf),
                    component_type=COMP_FLOAT,
                    count=n_verts,
                    acc_type="VEC3",
                    target=ARRAY_BUFFER,
                )

                attributes: Dict[str, int] = {
                    "POSITION": pos_acc,
                    "NORMAL": norm_acc,
                }

                if mesh.texcoords is not None:
                    if len(mesh.texcoords) != n_verts:
                        raise GlbWriteError(f"mesh {mesh.name!r} UV count mismatch")
                    uv_buf = bytearray()
                    for uv in mesh.texcoords:
                        u, v = w3d_uv_to_gltf(uv)
                        uv_buf.extend(struct.pack("<ff", u, v))
                    attributes["TEXCOORD_0"] = bb.add_accessor(
                        bytes(uv_buf),
                        component_type=COMP_FLOAT,
                        count=n_verts,
                        acc_type="VEC2",
                        target=ARRAY_BUFFER,
                    )

                if mesh.vertex_colors is not None:
                    if len(mesh.vertex_colors) != n_verts:
                        raise GlbWriteError(f"mesh {mesh.name!r} vertex color count mismatch")
                    col_buf = bytearray()
                    for r, g, b, a in mesh.vertex_colors:
                        if not (
                            _is_strict_int(r) and 0 <= r <= 255
                            and _is_strict_int(g) and 0 <= g <= 255
                            and _is_strict_int(b) and 0 <= b <= 255
                            and _is_strict_int(a) and 0 <= a <= 255
                        ):
                            raise GlbWriteError(
                                f"mesh {mesh.name!r} vertex color channel outside [0, 255]"
                            )
                        col_buf.extend(struct.pack("<4B", r, g, b, a))
                    attributes["COLOR_0"] = bb.add_accessor(
                        bytes(col_buf),
                        component_type=COMP_UNSIGNED_BYTE,
                        count=n_verts,
                        acc_type="VEC4",
                        target=ARRAY_BUFFER,
                        normalized=True,
                    )

                idx_buf = bytearray()
                if n_verts <= 65535:
                    idx_comp = COMP_UNSIGNED_SHORT
                    for i0, i1, i2 in mesh.triangles:
                        if not (0 <= i0 < n_verts and 0 <= i1 < n_verts and 0 <= i2 < n_verts):
                            raise GlbWriteError(f"mesh {mesh.name!r} triangle index out of bounds")
                        idx_buf.extend(struct.pack("<HHH", i0, i1, i2))
                else:
                    idx_comp = COMP_UNSIGNED_INT
                    for i0, i1, i2 in mesh.triangles:
                        if not (0 <= i0 < n_verts and 0 <= i1 < n_verts and 0 <= i2 < n_verts):
                            raise GlbWriteError(f"mesh {mesh.name!r} triangle index out of bounds")
                        idx_buf.extend(struct.pack("<III", i0, i1, i2))

                idx_acc = bb.add_accessor(
                    bytes(idx_buf),
                    component_type=idx_comp,
                    count=n_tris * 3,
                    acc_type="SCALAR",
                    target=ELEMENT_ARRAY_BUFFER,
                )

                primitives.append(
                    {
                        "attributes": attributes,
                        "extras": {"lc_mesh_name": mesh.name},
                        "indices": idx_acc,
                        "material": mat_idx,
                        "mode": 4,
                    }
                )

            mesh_idx = len(gltf_meshes)
            gltf_meshes.append({"name": str(nodes[bone_idx]["name"]), "primitives": primitives})
            nodes[bone_idx]["mesh"] = mesh_idx

        # Animations (composed with BaseTransform per htree.cpp:325)
        gltf_anims: List[Dict[str, object]] = []
        if animations:
            if model.hierarchy is None:
                raise GlbWriteError("cannot export animations onto a model without HIERARCHY")
            pivots = model.hierarchy.pivots
            hier_lower = model.hierarchy.name.lower()

            for clip_name, anim in animations:
                if anim.hierarchy_name.lower() != hier_lower:
                    raise GlbWriteError(
                        f"animation {clip_name!r} hierarchy {anim.hierarchy_name!r} "
                        f"does not match model hierarchy {model.hierarchy.name!r}"
                    )
                if not _is_strict_int(anim.num_frames) or anim.num_frames < 1:
                    raise GlbWriteError(f"animation {clip_name!r} invalid num_frames: {anim.num_frames!r}")
                if not _is_strict_int(anim.frame_rate) or anim.frame_rate < 1:
                    raise GlbWriteError(f"animation {clip_name!r} invalid frame_rate: {anim.frame_rate!r}")
                if not anim.channels and not anim.bit_channels:
                    raise GlbWriteError(f"animation {clip_name!r} has no channels or bit_channels")

                nf = anim.num_frames
                times = [_clean_f32(f / anim.frame_rate) for f in range(nf)]
                for ti in range(1, nf):
                    if times[ti] <= times[ti - 1]:
                        raise GlbWriteError(
                            f"animation {clip_name!r} timestamps not strictly increasing "
                            f"at frame {ti} (frame_rate={anim.frame_rate})"
                        )
                time_buf = struct.pack(f"<{nf}f", *times)
                time_acc = bb.add_accessor(
                    time_buf,
                    component_type=COMP_FLOAT,
                    count=nf,
                    acc_type="SCALAR",
                    min_vals=[times[0]],
                    max_vals=[times[-1]],
                )

                ch_by_pivot: Dict[int, List[W3dAnimChannel]] = {}
                seen_ch_keys: Set[Tuple[int, int]] = set()
                for ch in anim.channels:
                    if not (0 <= ch.pivot < len(pivots)):
                        raise GlbWriteError(
                            f"animation {clip_name!r} channel pivot {ch.pivot} out of range"
                        )
                    ch_key = (ch.pivot, ch.channel_type)
                    if ch_key in seen_ch_keys:
                        raise GlbWriteError(
                            f"animation {clip_name!r} duplicate channel (pivot={ch.pivot}, type={ch.channel_type})"
                        )
                    seen_ch_keys.add(ch_key)
                    ch_by_pivot.setdefault(ch.pivot, []).append(ch)

                samplers: List[Dict[str, object]] = []
                channels_out: List[Dict[str, object]] = []
                target_keys: Set[Tuple[int, str]] = set()

                for piv_idx in sorted(ch_by_pivot):
                    base = pivots[piv_idx]
                    pchs = ch_by_pivot[piv_idx]
                    t_chs = [c for c in pchs if c.channel_type in (ANIM_CHANNEL_X, ANIM_CHANNEL_Y, ANIM_CHANNEL_Z)]
                    r_chs = [c for c in pchs if c.channel_type in (ANIM_CHANNEL_XR, ANIM_CHANNEL_YR, ANIM_CHANNEL_ZR, ANIM_CHANNEL_Q)]

                    if t_chs:
                        t_buf = bytearray()
                        for f in range(nf):
                            dx = dy = dz = 0.0
                            for c in t_chs:
                                val = _sample_scalar_channel(c, f)
                                if c.channel_type == ANIM_CHANNEL_X:
                                    dx = val
                                elif c.channel_type == ANIM_CHANNEL_Y:
                                    dy = val
                                elif c.channel_type == ANIM_CHANNEL_Z:
                                    dz = val
                            rdx, rdy, rdz = _quat_rotate_vec3(base.rotation, (dx, dy, dz))
                            composed = (
                                base.translation[0] + rdx,
                                base.translation[1] + rdy,
                                base.translation[2] + rdz,
                            )
                            gx, gy, gz = w3d_vec3_to_gltf(composed)
                            t_buf.extend(struct.pack("<fff", gx, gy, gz))
                        out_acc = bb.add_accessor(
                            bytes(t_buf),
                            component_type=COMP_FLOAT,
                            count=nf,
                            acc_type="VEC3",
                        )
                        s_idx = len(samplers)
                        samplers.append({"input": time_acc, "interpolation": "LINEAR", "output": out_acc})
                        target_keys.add((piv_idx, "translation"))
                        channels_out.append({"sampler": s_idx, "target": {"node": piv_idx, "path": "translation"}})

                    if r_chs:
                        has_q = any(c.channel_type == ANIM_CHANNEL_Q for c in r_chs)
                        has_euler = any(
                            c.channel_type in (ANIM_CHANNEL_XR, ANIM_CHANNEL_YR, ANIM_CHANNEL_ZR)
                            for c in r_chs
                        )
                        if has_q and has_euler:
                            raise GlbWriteError(
                                f"animation {clip_name!r} pivot {piv_idx} mixes Q and Euler rotation channels"
                            )
                        q_buf = bytearray()
                        prev_q: Optional[Quat] = None
                        for f in range(nf):
                            anim_q: Quat = (0.0, 0.0, 0.0, 1.0)
                            rx = ry = rz = 0.0
                            q_override: Optional[Quat] = None
                            for c in r_chs:
                                if c.channel_type == ANIM_CHANNEL_Q:
                                    q_override = _sample_quat_channel(c, f)
                                elif c.channel_type == ANIM_CHANNEL_XR:
                                    rx = _sample_scalar_channel(c, f)
                                elif c.channel_type == ANIM_CHANNEL_YR:
                                    ry = _sample_scalar_channel(c, f)
                                elif c.channel_type == ANIM_CHANNEL_ZR:
                                    rz = _sample_scalar_channel(c, f)
                            if q_override is not None:
                                anim_q = _normalize_quat(q_override)
                            elif has_euler:
                                anim_q = _euler_xyz_to_quat(rx, ry, rz)
                            local_q = _quat_mul(base.rotation, anim_q)
                            gq = w3d_quat_to_gltf(local_q)
                            if prev_q is not None:
                                dot = (
                                    gq[0] * prev_q[0]
                                    + gq[1] * prev_q[1]
                                    + gq[2] * prev_q[2]
                                    + gq[3] * prev_q[3]
                                )
                                if dot < 0.0:
                                    gq = (
                                        _clean_f32(-gq[0]),
                                        _clean_f32(-gq[1]),
                                        _clean_f32(-gq[2]),
                                        _clean_f32(-gq[3]),
                                    )
                            prev_q = gq
                            q_buf.extend(struct.pack("<ffff", gq[0], gq[1], gq[2], gq[3]))
                        out_acc = bb.add_accessor(
                            bytes(q_buf),
                            component_type=COMP_FLOAT,
                            count=nf,
                            acc_type="VEC4",
                        )
                        s_idx = len(samplers)
                        samplers.append({"input": time_acc, "interpolation": "LINEAR", "output": out_acc})
                        target_keys.add((piv_idx, "rotation"))
                        channels_out.append({"sampler": s_idx, "target": {"node": piv_idx, "path": "rotation"}})

                for bc in anim.bit_channels:
                    if not (0 <= bc.pivot < len(pivots)):
                        raise GlbWriteError(
                            f"animation {clip_name!r} bit_channel pivot {bc.pivot} out of range"
                        )
                    if bc.channel_type != BIT_CHANNEL_VIS:
                        raise GlbWriteError(
                            f"animation {clip_name!r} unsupported bit_channel type {bc.channel_type}"
                        )
                    if (bc.pivot, "scale") in target_keys:
                        raise GlbWriteError(
                            f"animation {clip_name!r} duplicate scale target on pivot {bc.pivot}"
                        )
                    target_keys.add((bc.pivot, "scale"))
                    s_buf = bytearray()
                    for f in range(nf):
                        if bc.first_frame <= f <= bc.last_frame:
                            vis = bc.bits[f - bc.first_frame]
                        else:
                            vis = bc.default_val
                        sv = 1.0 if vis else 0.0
                        s_buf.extend(struct.pack("<fff", sv, sv, sv))
                    out_acc = bb.add_accessor(
                        bytes(s_buf),
                        component_type=COMP_FLOAT,
                        count=nf,
                        acc_type="VEC3",
                    )
                    s_idx = len(samplers)
                    samplers.append({"input": time_acc, "interpolation": "STEP", "output": out_acc})
                    channels_out.append({"sampler": s_idx, "target": {"node": bc.pivot, "path": "scale"}})

                gltf_anims.append(
                    {
                        "name": clip_name,
                        "channels": channels_out,
                        "samplers": samplers,
                    }
                )

        bin_data = bb.finish_padded()
        gltf: Dict[str, object] = {
            "asset": {"generator": "LiberatedCommander glb_writer", "version": "2.0"},
            "scene": 0,
            "scenes": [{"name": scene_name, "nodes": [0]}],
            "nodes": nodes,
            "meshes": gltf_meshes,
            "materials": materials,
            "accessors": bb.accessors,
            "bufferViews": bb.buffer_views,
            "buffers": [{"byteLength": len(bin_data)}],
        }
        if gltf_anims:
            gltf["animations"] = gltf_anims

        return _pack_glb(gltf, bin_data)
    except GlbWriteError:
        raise
    except (struct.error, IndexError, KeyError, ValueError, TypeError, OverflowError, ZeroDivisionError) as exc:
        raise GlbWriteError(f"GLB export failure: {exc}") from exc


def parse_glb_bytes(raw: bytes) -> Tuple[Dict[str, object], bytes]:
    """Parse and structurally validate a glTF 2.0 binary `.glb` payload."""
    if not isinstance(raw, (bytes, bytearray)):
        raise GlbWriteError("expected bytes or bytearray GLB input")
    if len(raw) < 20:
        raise GlbWriteError(f"GLB too short: {len(raw)} bytes")

    try:
        magic, version, total_len = struct.unpack_from("<4sII", raw, 0)
        if magic != GLB_MAGIC:
            raise GlbWriteError(f"bad GLB magic: {magic!r}")
        if version != GLB_VERSION:
            raise GlbWriteError(f"unsupported GLB version: {version}")
        if total_len != len(raw):
            raise GlbWriteError(f"GLB length mismatch: header={total_len} actual={len(raw)}")
        if (total_len & 3) != 0:
            raise GlbWriteError(f"GLB length not 4-byte aligned: {total_len}")

        pos = 12
        json_len, json_type = struct.unpack_from("<II", raw, pos)
        pos += 8
        if json_type != GLB_CHUNK_JSON:
            raise GlbWriteError(f"first GLB chunk must be JSON, got 0x{json_type:08X}")
        if (json_len & 3) != 0:
            raise GlbWriteError(f"JSON chunk length not 4-byte aligned: {json_len}")
        if pos + json_len > total_len:
            raise GlbWriteError("JSON chunk overflows GLB")
        json_bytes = bytes(raw[pos : pos + json_len])
        pos += json_len

        json_text = json_bytes.decode("utf-8")
        decoder = json.JSONDecoder(
            parse_constant=_reject_json_constant,
            parse_float=_parse_finite_json_float,
        )
        gltf, json_end = decoder.raw_decode(json_text)
        if not isinstance(gltf, dict):
            raise GlbWriteError("GLB JSON root must be an object")
        trailing_json = json_text[json_end:].encode("utf-8")
        if len(trailing_json) > 3 or any(b != 0x20 for b in trailing_json):
            raise GlbWriteError("JSON chunk trailing padding must be at most 3 ASCII spaces (0x20)")

        bin_data = b""
        if pos < total_len:
            if pos + 8 > total_len:
                raise GlbWriteError("truncated BIN chunk header")
            bin_len, bin_type = struct.unpack_from("<II", raw, pos)
            pos += 8
            if bin_type != GLB_CHUNK_BIN:
                raise GlbWriteError(f"second GLB chunk must be BIN, got 0x{bin_type:08X}")
            if (bin_len & 3) != 0:
                raise GlbWriteError(f"BIN chunk length not 4-byte aligned: {bin_len}")
            if pos + bin_len != total_len:
                raise GlbWriteError("BIN chunk does not end at GLB EOF (trailing bytes or truncation)")
            bin_data = bytes(raw[pos : pos + bin_len])

        asset = gltf.get("asset")
        if not isinstance(asset, dict) or asset.get("version") != "2.0":
            raise GlbWriteError("GLB asset.version must be '2.0'")

        buffers = gltf.get("buffers", [])
        if not isinstance(buffers, list) or len(buffers) > 1:
            raise GlbWriteError("GLB buffers must be a list of length <= 1")
        declared_bin = 0
        if buffers:
            b0 = buffers[0]
            if not isinstance(b0, dict):
                raise GlbWriteError("GLB buffers[0] must be an object")
            if "uri" in b0:
                raise GlbWriteError("GLB buffers[0] must not specify external uri")
            declared = b0.get("byteLength")
            if not _is_strict_int(declared) or declared < 0 or declared > len(bin_data):
                raise GlbWriteError(f"buffer byteLength {declared!r} exceeds BIN chunk {len(bin_data)}")
            pad_len = len(bin_data) - declared
            if pad_len > 3 or any(b != 0x00 for b in bin_data[declared:]):
                raise GlbWriteError("BIN chunk trailing padding must be <= 3 zero bytes (0x00)")
            declared_bin = declared
        elif bin_data:
            raise GlbWriteError("non-empty BIN chunk present without buffers[0] declaration")

        bvs = gltf.get("bufferViews", [])
        if not isinstance(bvs, list):
            raise GlbWriteError("GLB bufferViews must be a list")
        for i, bv in enumerate(bvs):
            if not isinstance(bv, dict):
                raise GlbWriteError(f"bufferView {i} must be an object")
            buf_idx = bv.get("buffer")
            if not _is_strict_int(buf_idx) or buf_idx != 0 or not buffers:
                raise GlbWriteError(f"bufferView {i} has invalid buffer index {buf_idx!r}")
            off = bv.get("byteOffset", 0)
            blen = bv.get("byteLength")
            if not _is_strict_int(off) or not _is_strict_int(blen) or off < 0 or blen < 1:
                raise GlbWriteError(f"invalid bufferView {i} offset/length")
            if off + blen > declared_bin:
                raise GlbWriteError(f"bufferView {i} overflows buffer 0 ({off + blen} > {declared_bin})")
            if "byteStride" in bv:
                bs = bv["byteStride"]
                if not _is_strict_int(bs) or bs < 4 or bs > 252 or (bs & 3) != 0:
                    raise GlbWriteError(f"bufferView {i} invalid byteStride {bs!r}")
            if "target" in bv:
                tgt_val = bv["target"]
                if not _is_strict_int(tgt_val) or tgt_val not in (ARRAY_BUFFER, ELEMENT_ARRAY_BUFFER):
                    raise GlbWriteError(f"bufferView {i} invalid target {tgt_val!r}")

        accs = gltf.get("accessors", [])
        if not isinstance(accs, list):
            raise GlbWriteError("GLB accessors must be a list")
        for i, acc in enumerate(accs):
            if not isinstance(acc, dict):
                raise GlbWriteError(f"accessor {i} must be an object")
            bv_idx = acc.get("bufferView")
            comp = acc.get("componentType")
            atype = acc.get("type")
            count = acc.get("count")
            acc_off = acc.get("byteOffset", 0)
            if (
                not _is_strict_int(bv_idx)
                or bv_idx < 0
                or bv_idx >= len(bvs)
                or not _is_strict_int(comp)
                or comp not in _COMP_SIZES
                or not isinstance(atype, str)
                or atype not in _TYPE_COUNTS
                or not _is_strict_int(count)
                or count < 0
                or not _is_strict_int(acc_off)
                or acc_off < 0
            ):
                raise GlbWriteError(f"invalid accessor {i} metadata")
            elem_size = _COMP_SIZES[comp] * _TYPE_COUNTS[atype]
            bv = bvs[bv_idx]
            total_off = bv.get("byteOffset", 0) + acc_off
            if (total_off % _COMP_SIZES[comp]) != 0:
                raise GlbWriteError(
                    f"accessor {i} byte offset {total_off} not aligned to component size {_COMP_SIZES[comp]}"
                )
            stride = bv.get("byteStride", elem_size)
            if stride < elem_size:
                raise GlbWriteError(f"invalid bufferView stride for accessor {i}")
            required = acc_off if count == 0 else acc_off + (count - 1) * stride + elem_size
            if required > bv["byteLength"]:
                raise GlbWriteError(f"accessor {i} overflows bufferView {bv_idx}")
            has_min = "min" in acc
            has_max = "max" in acc
            if has_min:
                vals = acc["min"]
                if (
                    not isinstance(vals, list)
                    or len(vals) != _TYPE_COUNTS[atype]
                    or not all(_is_finite_number(x) for x in vals)
                ):
                    raise GlbWriteError(f"accessor {i} min invalid")
            if has_max:
                vals = acc["max"]
                if (
                    not isinstance(vals, list)
                    or len(vals) != _TYPE_COUNTS[atype]
                    or not all(_is_finite_number(x) for x in vals)
                ):
                    raise GlbWriteError(f"accessor {i} max invalid")
            if has_min and has_max:
                for lo, hi in zip(acc["min"], acc["max"]):
                    if lo > hi:
                        raise GlbWriteError(f"accessor {i} min > max ({lo} > {hi})")

        nodes = gltf.get("nodes", [])
        meshes = gltf.get("meshes", [])
        materials = gltf.get("materials", [])
        if not isinstance(nodes, list) or not isinstance(meshes, list) or not isinstance(materials, list):
            raise GlbWriteError("GLB nodes, meshes, and materials must be lists")
        for mi, gmesh in enumerate(meshes):
            if not isinstance(gmesh, dict):
                raise GlbWriteError(f"mesh {mi} must be an object")
            prims = gmesh.get("primitives")
            if not isinstance(prims, list) or not prims:
                raise GlbWriteError(f"mesh {mi} primitives must be a non-empty list")
            for pi, prim in enumerate(prims):
                if not isinstance(prim, dict) or not isinstance(prim.get("attributes"), dict):
                    raise GlbWriteError(f"mesh {mi} primitive {pi} invalid attributes")
                attrs = prim["attributes"]
                if "POSITION" not in attrs:
                    raise GlbWriteError(f"mesh {mi} primitive {pi} missing POSITION attribute")
                for aname, aidx in attrs.items():
                    if not isinstance(aname, str) or not _is_strict_int(aidx) or not (0 <= aidx < len(accs)):
                        raise GlbWriteError(f"mesh {mi} primitive {pi} invalid attribute {aname!r}")
                if "indices" in prim:
                    idx_i = prim["indices"]
                    if not _is_strict_int(idx_i) or not (0 <= idx_i < len(accs)):
                        raise GlbWriteError(f"mesh {mi} primitive {pi} invalid indices accessor")
                    idx_acc = accs[idx_i]
                    if idx_acc["type"] != "SCALAR" or idx_acc["componentType"] not in (
                        COMP_UNSIGNED_BYTE,
                        COMP_UNSIGNED_SHORT,
                        COMP_UNSIGNED_INT,
                    ):
                        raise GlbWriteError(f"mesh {mi} primitive {pi} indices must be unsigned SCALAR")
                if "material" in prim:
                    mat_i = prim["material"]
                    if not _is_strict_int(mat_i) or not (0 <= mat_i < len(materials)):
                        raise GlbWriteError(f"mesh {mi} primitive {pi} invalid material index")
                if "mode" in prim:
                    mode = prim["mode"]
                    if not _is_strict_int(mode) or not (0 <= mode <= 6):
                        raise GlbWriteError(f"mesh {mi} primitive {pi} invalid mode {mode!r}")
        parents: Dict[int, int] = {}
        for i, node in enumerate(nodes):
            if not isinstance(node, dict):
                raise GlbWriteError(f"node {i} must be an object")
            if "mesh" in node:
                mi = node["mesh"]
                if not _is_strict_int(mi) or not (0 <= mi < len(meshes)):
                    raise GlbWriteError(f"node {i} mesh index {mi!r} out of range")
            if "children" in node:
                ch_list = node["children"]
                if not isinstance(ch_list, list):
                    raise GlbWriteError(f"node {i} children must be a list")
                for c in ch_list:
                    if not _is_strict_int(c) or not (0 <= c < len(nodes)) or c == i:
                        raise GlbWriteError(f"node {i} invalid child index {c!r}")
                    if c in parents:
                        raise GlbWriteError(f"node {c} has multiple parents")
                    parents[c] = i
        # O(N) 3-state cycle check across node parent chain (0=unvisited, 1=visiting, 2=acyclic)
        visit_state = [0] * len(nodes)
        for i in range(len(nodes)):
            if visit_state[i] == 2:
                continue
            trail: List[int] = []
            cur: Optional[int] = i
            while cur is not None:
                st = visit_state[cur]
                if st == 1:
                    raise GlbWriteError(f"cycle detected in node hierarchy at node {cur}")
                if st == 2:
                    break
                visit_state[cur] = 1
                trail.append(cur)
                cur = parents.get(cur)
            for idx in trail:
                visit_state[idx] = 2

        anims = gltf.get("animations", [])
        if not isinstance(anims, list):
            raise GlbWriteError("GLB animations must be a list")
        for ai, anim in enumerate(anims):
            if not isinstance(anim, dict):
                raise GlbWriteError(f"animation {ai} must be an object")
            samplers = anim.get("samplers")
            channels = anim.get("channels")
            if not isinstance(samplers, list) or not samplers:
                raise GlbWriteError(f"animation {ai} samplers must be a non-empty list")
            if not isinstance(channels, list) or not channels:
                raise GlbWriteError(f"animation {ai} channels must be a non-empty list")
            for si, s in enumerate(samplers):
                if not isinstance(s, dict):
                    raise GlbWriteError(f"animation {ai} sampler {si} must be an object")
                interp = s.get("interpolation", "LINEAR")
                if interp not in ("LINEAR", "STEP", "CUBICSPLINE"):
                    raise GlbWriteError(f"animation {ai} sampler {si} invalid interpolation {interp!r}")
                inp = s.get("input")
                out = s.get("output")
                if not _is_strict_int(inp) or not (0 <= inp < len(accs)):
                    raise GlbWriteError(f"animation {ai} sampler {si} invalid input accessor")
                if not _is_strict_int(out) or not (0 <= out < len(accs)):
                    raise GlbWriteError(f"animation {ai} sampler {si} invalid output accessor")
                inp_acc = accs[inp]
                if inp_acc["type"] != "SCALAR" or inp_acc["componentType"] != COMP_FLOAT:
                    raise GlbWriteError(f"animation {ai} sampler {si} input must be SCALAR float")
                for acc_i in (inp, out):
                    if "target" in bvs[accs[acc_i]["bufferView"]]:
                        raise GlbWriteError(
                            f"animation {ai} sampler {si} bufferView must omit target"
                        )
            seen_targets: Set[Tuple[int, str]] = set()
            for ci, ch in enumerate(channels):
                if not isinstance(ch, dict):
                    raise GlbWriteError(f"animation {ai} channel {ci} must be an object")
                sidx = ch.get("sampler")
                tgt = ch.get("target")
                if not _is_strict_int(sidx) or not (0 <= sidx < len(samplers)):
                    raise GlbWriteError(f"animation {ai} channel {ci} invalid sampler index")
                if not isinstance(tgt, dict):
                    raise GlbWriteError(f"animation {ai} channel {ci} target must be an object")
                ni = tgt.get("node")
                path = tgt.get("path")
                if not _is_strict_int(ni) or not (0 <= ni < len(nodes)):
                    raise GlbWriteError(f"animation {ai} channel {ci} invalid target node")
                if path not in ("translation", "rotation", "scale", "weights"):
                    raise GlbWriteError(f"animation {ai} channel {ci} invalid target path {path!r}")
                s_obj = samplers[sidx]
                inp_acc = accs[s_obj["input"]]
                out_acc = accs[s_obj["output"]]
                expected_type = {"translation": "VEC3", "rotation": "VEC4", "scale": "VEC3"}.get(path)
                if expected_type is not None and out_acc["type"] != expected_type:
                    raise GlbWriteError(
                        f"animation {ai} channel {ci} path {path!r} requires {expected_type}, got {out_acc['type']}"
                    )
                if s_obj.get("interpolation", "LINEAR") in ("LINEAR", "STEP"):
                    if out_acc["count"] != inp_acc["count"]:
                        raise GlbWriteError(
                            f"animation {ai} channel {ci} output count != input count"
                        )
                tkey = (ni, path)
                if tkey in seen_targets:
                    raise GlbWriteError(f"animation {ai} duplicate channel target {tkey}")
                seen_targets.add(tkey)

        return gltf, bin_data
    except GlbWriteError:
        raise
    except (
        struct.error,
        UnicodeDecodeError,
        json.JSONDecodeError,
        RecursionError,
        ValueError,
        TypeError,
        KeyError,
        IndexError,
    ) as exc:
        raise GlbWriteError(f"GLB parse failure: {exc}") from exc


def export_w3d_models_to_glb(
    w3d_dir: Union[Path, str],
    out_dir: Union[Path, str],
) -> Dict[str, object]:
    """Export all 94 generated W3D models (plus 44 infantry animation clips) to `.glb`."""
    from tools.asset_gen.models import gen_models

    try:
        src = Path(w3d_dir)
        dst = Path(out_dir)
        dst.mkdir(parents=True, exist_ok=True)

        manifest = gen_models.get_model_manifest()
        model_files: List[str] = sorted(
            list(manifest["buildings"]) + list(manifest["units"]) + list(manifest["world"])  # type: ignore[arg-type]
        )
        clip_tags = (("IDLA", "Idle"), ("WLKA", "Walk"), ("FIRA", "Fire"), ("DIEA", "Die"))

        exported: Dict[str, Dict[str, object]] = {}
        animated_count = 0

        for fname in model_files:
            stem = fname[:-4] if fname.endswith(".w3d") else fname
            w3d_path = src / fname
            w3d_model = read_w3d_file(w3d_path)

            anims: List[Tuple[str, W3dAnimation]] = []
            if stem.startswith("ui_"):
                for tag, clip_name in clip_tags:
                    anim_stem = gen_models.anim_clip_name(stem, tag)
                    anim_path = src / f"{anim_stem}.w3d"
                    anim_file = read_w3d_file(anim_path)
                    if len(anim_file.animations) != 1:
                        raise GlbWriteError(
                            f"expected exactly 1 animation in {anim_path}, got {len(anim_file.animations)}"
                        )
                    anims.append((clip_name, anim_file.animations[0]))
                animated_count += 1

            glb_bytes = w3d_to_glb_bytes(w3d_model, animations=anims)
            out_path = dst / f"{stem}.glb"
            out_path.write_bytes(glb_bytes)

            exported[stem] = {
                "animations": [name for name, _ in anims],
                "bytes": len(glb_bytes),
                "nodes": len(w3d_model.hierarchy.pivots) if w3d_model.hierarchy is not None else 1,
                "sha256": hashlib.sha256(glb_bytes).hexdigest(),
            }

        return {
            "animated_model_count": animated_count,
            "model_count": len(exported),
            "models": exported,
        }
    except GlbWriteError:
        raise
    except (OSError, W3dReadError, TypeError, ValueError) as exc:
        raise GlbWriteError(f"batch GLB export failure: {exc}") from exc
