# SPDX-License-Identifier: GPL-3.0-or-later
"""Self-contained tests for INC-P1-A (standalone W3D reader & glTF 2.0 GLB exporter).

Zero skips, zero Pillow/subprocess dependencies in production code, temp dirs only
(does not rely on pre-existing `build/`).
"""

from __future__ import annotations

import hashlib
import json
import math
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from tools.asset_gen import roster
from tools.asset_gen.export_godot import glb_writer, w3d_reader
from tools.asset_gen.formats import w3d_writer
from tools.asset_gen.models import gen_models

REPO_ROOT = Path(__file__).resolve().parents[4]


def _make_sample_tri_mesh(name: str = "Hull", container: str = "TestMod") -> bytes:
    verts = [(0.0, 0.0, 0.0), (2.0, 0.0, 0.0), (0.0, 3.0, 4.0)]
    norms = [(0.0, 0.0, 1.0), (0.0, 0.0, 1.0), (0.0, 0.0, 1.0)]
    tris = [(0, 1, 2)]
    uvs = [(0.0, 0.0), (1.0, 0.0), (0.5, 0.25)]
    return w3d_writer.make_mesh_chunk(
        name,
        verts,
        norms,
        tris,
        container_name=container,
        texcoords=uvs,
        texture_name="tex_sample.tga",
        vertex_colors=[(255, 128, 64, 255)] * 3,
        material_name="M_Sample",
        shininess=16.0,
        opacity=1.0,
        flip_v=True,
    )


def _build_raw_glb(gltf_obj: object, bin_bytes: bytes = b"", json_pad_byte: bytes = b" ") -> bytes:
    """Independent test GLB packer (avoids coupling tests to private helpers)."""
    jraw = json.dumps(gltf_obj, separators=(",", ":")).encode("utf-8")
    jpad = (4 - (len(jraw) & 3)) & 3
    jchunk = jraw + json_pad_byte * jpad
    bpad = (4 - (len(bin_bytes) & 3)) & 3
    bchunk = bin_bytes + b"\x00" * bpad
    chunks = struct.pack("<II", len(jchunk), 0x4E4F534A) + jchunk
    if bchunk:
        chunks += struct.pack("<II", len(bchunk), 0x004E4942) + bchunk
    total = 12 + len(chunks)
    return struct.pack("<4sII", b"glTF", 2, total) + chunks


def _rodrigues_rotate(q, v):
    """Independent quaternion->matrix rotation for testing w3d_quat_to_gltf."""
    x, y, z, w = q
    mag = math.sqrt(x * x + y * y + z * z + w * w)
    x, y, z, w = x / mag, y / mag, z / mag, w / mag
    r00 = 1.0 - 2.0 * (y * y + z * z)
    r01 = 2.0 * (x * y - z * w)
    r02 = 2.0 * (x * z + y * w)
    r10 = 2.0 * (x * y + z * w)
    r11 = 1.0 - 2.0 * (x * x + z * z)
    r12 = 2.0 * (y * z - x * w)
    r20 = 2.0 * (x * z - y * w)
    r21 = 2.0 * (y * z + x * w)
    r22 = 1.0 - 2.0 * (x * x + y * y)
    vx, vy, vz = v
    return (
        r00 * vx + r01 * vy + r02 * vz,
        r10 * vx + r11 * vy + r12 * vz,
        r20 * vx + r21 * vy + r22 * vz,
    )


def _decode_f32_accessor(gltf: dict, bin_data: bytes, acc_idx: int):
    acc = gltf["accessors"][acc_idx]
    bv = gltf["bufferViews"][acc["bufferView"]]
    comp_map = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}
    n_comp = comp_map[acc["type"]]
    count = acc["count"]
    off = bv.get("byteOffset", 0) + acc.get("byteOffset", 0)
    return [struct.unpack_from(f"<{n_comp}f", bin_data, off + i * n_comp * 4) for i in range(count)]


class W3dReaderTests(unittest.TestCase):
    def test_roundtrip_static_mesh_and_fields(self):
        raw = _make_sample_tri_mesh("HOUSECOLOR_0", "UnitBox")
        wf = w3d_reader.read_w3d_bytes(raw)
        self.assertIsNone(wf.hierarchy)
        self.assertIsNone(wf.hlod)
        self.assertEqual(len(wf.meshes), 1)
        m = wf.meshes[0]
        self.assertEqual(m.name, "HOUSECOLOR_0")
        self.assertEqual(m.container_name, "UnitBox")
        self.assertEqual(m.texture_name, "tex_sample.tga")
        self.assertEqual(m.vertices, ((0.0, 0.0, 0.0), (2.0, 0.0, 0.0), (0.0, 3.0, 4.0)))
        self.assertEqual(m.normals, ((0.0, 0.0, 1.0),) * 3)
        self.assertEqual(m.triangles, ((0, 1, 2),))
        self.assertEqual(m.vertex_colors, ((255, 128, 64, 255),) * 3)
        self.assertAlmostEqual(m.texcoords[2][1], 0.75, places=6)
        self.assertEqual(m.material.name, "M_Sample")
        self.assertAlmostEqual(m.material.shininess, 16.0, places=6)
        self.assertAlmostEqual(m.material.opacity, 1.0, places=6)
        self.assertEqual(m.shader.shader_kind, "opaque")

    def test_roundtrip_hierarchy_hlod_and_animation(self):
        pivots = [
            w3d_writer.PivotData("RootTransform", w3d_writer.ROOT_PARENT_IDX),
            w3d_writer.PivotData("TURRET", 0, (1.0, 2.0, 3.0), (0.0, 0.0, 0.0), (0.0, 0.0, 0.70710678, 0.70710678)),
            w3d_writer.PivotData("MUZZLEFX01", 1, (4.0, 0.0, 0.0)),
        ]
        hier = w3d_writer.make_hierarchy_chunk("TestRig", pivots)
        mesh = _make_sample_tri_mesh("Body", "TestRig")
        hlod = w3d_writer.make_hlod_chunk("TestRig", "TestRig", [(1, "TestRig.Body")])
        anim = w3d_writer.make_animation_chunk(
            "TestRig_FIRA",
            "TestRig",
            4,
            20,
            [
                w3d_writer.AnimChannelData(1, 2, 1, w3d_writer.ANIM_CHANNEL_X, [0.5, -0.5]),
                w3d_writer.AnimChannelData(0, 3, 1, w3d_writer.ANIM_CHANNEL_Q, [0.0, 0.0, 0.0, 1.0] * 4),
            ],
            [
                w3d_writer.BitChannelData(1, 2, 2, [True, False], default_val=False),
            ],
        )
        wf = w3d_reader.read_w3d_bytes(hier + mesh + hlod + anim)
        self.assertIsNotNone(wf.hierarchy)
        self.assertEqual(len(wf.hierarchy.pivots), 3)
        self.assertEqual(wf.hlod.sub_objects[0].bone_index, 1)
        self.assertEqual(len(wf.animations), 1)
        a = wf.animations[0]
        self.assertEqual(a.num_frames, 4)
        self.assertEqual(a.frame_rate, 20)
        self.assertEqual(len(a.channels), 2)
        self.assertEqual(a.bit_channels[0].bits, (True, False))
        self.assertFalse(a.bit_channels[0].default_val)

    def test_malformed_and_duplicate_inputs_raise_w3d_read_error(self):
        for bad in (
            "not bytes",  # type: ignore[arg-type]
            b"",
            b"\x00\x01\x02",
            struct.pack("<II", w3d_reader.W3D_CHUNK_MESH, 0x80000100),
            w3d_writer.W3DChunkWriter.chunk(w3d_reader.W3D_CHUNK_VERTICES, b"\x00" * 12),
            w3d_writer.W3DChunkWriter.container(0x00000999, []),
            _make_sample_tri_mesh() + b"\x01\x02\x03",
        ):
            with self.assertRaises(w3d_reader.W3dReadError):
                w3d_reader.read_w3d_bytes(bad)

        # Duplicate HIERARCHY & HLOD
        p0 = [w3d_writer.PivotData("RootTransform", w3d_writer.ROOT_PARENT_IDX)]
        h = w3d_writer.make_hierarchy_chunk("H", p0)
        m = _make_sample_tri_mesh("B", "H")
        hl = w3d_writer.make_hlod_chunk("H", "H", [(0, "H.B")])
        with self.assertRaises(w3d_reader.W3dReadError):
            w3d_reader.read_w3d_bytes(h + h)
        with self.assertRaises(w3d_reader.W3dReadError):
            w3d_reader.read_w3d_bytes(h + m + hl + hl)

        # Deep nesting > MAX_CHUNK_DEPTH inside unknown container
        nested = b""
        for _ in range(w3d_reader.MAX_CHUNK_DEPTH + 3):
            nested = w3d_writer.W3DChunkWriter.container(0x00000999, [nested])
        with self.assertRaises(w3d_reader.W3dReadError):
            w3d_reader.read_w3d_bytes(nested)

        # Duplicate VERTICES chunk inside MESH
        dup_mesh_body = _make_sample_tri_mesh()[8:]
        dup_verts = w3d_writer.W3DChunkWriter.chunk(w3d_reader.W3D_CHUNK_VERTICES, b"\x00" * 36)
        dup_mesh = w3d_writer.W3DChunkWriter.container(w3d_reader.W3D_CHUNK_MESH, [dup_mesh_body, dup_verts])
        with self.assertRaises(w3d_reader.W3dReadError):
            w3d_reader.read_w3d_bytes(dup_mesh)

        # Duplicate empty MATERIAL_PASS container inside MESH
        empty_pass = w3d_writer.W3DChunkWriter.container(w3d_reader.W3D_CHUNK_MATERIAL_PASS, [])
        dup_pass_mesh = w3d_writer.W3DChunkWriter.container(w3d_reader.W3D_CHUNK_MESH, [empty_pass, dup_mesh_body])
        with self.assertRaises(w3d_reader.W3dReadError):
            w3d_reader.read_w3d_bytes(dup_pass_mesh)

        # Duplicate (pivot, channel_type) animation channel rejected in w3d_reader
        dup_anim = w3d_writer.make_animation_chunk(
            "A", "H", 2, 20,
            [
                w3d_writer.AnimChannelData(0, 1, 1, w3d_writer.ANIM_CHANNEL_X, [0.0, 0.0]),
                w3d_writer.AnimChannelData(0, 1, 1, w3d_writer.ANIM_CHANNEL_X, [1.0, 1.0]),
            ],
        )
        with self.assertRaises(w3d_reader.W3dReadError):
            w3d_reader.read_w3d_bytes(dup_anim)

        # NaN and Inf vertices
        for bad_val in (float("nan"), float("inf")):
            bad_m = w3d_writer.make_mesh_chunk(
                "BadM",
                [(bad_val, 0.0, 0.0), (1.0, 0.0, 0.0), (0.0, 1.0, 0.0)],
                [(0.0, 0.0, 1.0)] * 3,
                [(0, 1, 2)],
            )
            with self.assertRaises(w3d_reader.W3dReadError):
                w3d_reader.read_w3d_bytes(bad_m)

        # Out-of-bounds triangle index
        bad_tri = bytearray(_make_sample_tri_mesh())
        idx_pos = bad_tri.find(struct.pack("<II", w3d_reader.W3D_CHUNK_TRIANGLES, 32))
        self.assertGreater(idx_pos, 0)
        struct.pack_into("<I", bad_tri, idx_pos + 8, 99)
        with self.assertRaises(w3d_reader.W3dReadError):
            w3d_reader.read_w3d_bytes(bytes(bad_tri))

        # Pivot 0 with parent != 0xFFFFFFFF and pivot 1 with parent >= 1
        for p0_par, p1_par in ((0, 0), (0xFFFFFFFF, 1)):
            bad_piv_hdr = struct.pack("<I16sIfff", w3d_reader.W3D_HTREE_VERSION_4_1, b"H\x00".ljust(16, b"\x00"), 2, 0.0, 0.0, 0.0)
            piv0 = struct.pack("<16sIffffffffff", b"RootTransform".ljust(16, b"\x00"), p0_par, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1)
            piv1 = struct.pack("<16sIffffffffff", b"Bad".ljust(16, b"\x00"), p1_par, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1)
            bad_hier = w3d_writer.W3DChunkWriter.container(
                w3d_reader.W3D_CHUNK_HIERARCHY,
                [
                    w3d_writer.W3DChunkWriter.chunk(w3d_reader.W3D_CHUNK_HIERARCHY_HEADER, bad_piv_hdr),
                    w3d_writer.W3DChunkWriter.chunk(w3d_reader.W3D_CHUNK_PIVOTS, piv0 + piv1),
                ],
            )
            with self.assertRaises(w3d_reader.W3dReadError):
                w3d_reader.read_w3d_bytes(bad_hier)

        # HLOD max_screen_size = NaN
        bad_hlod = w3d_writer.make_hlod_chunk("H", "H", [(0, "H.B")], max_screen_size=float("nan"))
        with self.assertRaises(w3d_reader.W3dReadError):
            w3d_reader.read_w3d_bytes(h + m + bad_hlod)

        # BIT_CHANNEL invalid default_byte = 2
        bc_bad = struct.pack("<HHHHBB", 0, 0, 0, 0, 2, 0)
        anim_hdr = struct.pack("<I16s16sII", w3d_reader.W3D_HANIM_VERSION_4_1, b"A".ljust(16, b"\x00"), b"H".ljust(16, b"\x00"), 1, 20)
        bad_bc_anim = w3d_writer.W3DChunkWriter.container(
            w3d_reader.W3D_CHUNK_ANIMATION,
            [
                w3d_writer.W3DChunkWriter.chunk(w3d_reader.W3D_CHUNK_ANIMATION_HEADER, anim_hdr),
                w3d_writer.W3DChunkWriter.chunk(w3d_reader.W3D_CHUNK_BIT_CHANNEL, bc_bad),
            ],
        )
        with self.assertRaises(w3d_reader.W3dReadError):
            w3d_reader.read_w3d_bytes(bad_bc_anim)

        # Invalid animation frame_rate=0 and frame range out of bounds
        bad_anim_hdr = struct.pack("<I16s16sII", w3d_reader.W3D_HANIM_VERSION_4_1, b"A".ljust(16, b"\x00"), b"H".ljust(16, b"\x00"), 4, 0)
        bad_anim = w3d_writer.W3DChunkWriter.container(
            w3d_reader.W3D_CHUNK_ANIMATION,
            [w3d_writer.W3DChunkWriter.chunk(w3d_reader.W3D_CHUNK_ANIMATION_HEADER, bad_anim_hdr)],
        )
        with self.assertRaises(w3d_reader.W3dReadError):
            w3d_reader.read_w3d_bytes(bad_anim)

        oob_anim = w3d_writer.make_animation_chunk(
            "A", "H", 4, 20,
            [w3d_writer.AnimChannelData(2, 5, 1, w3d_writer.ANIM_CHANNEL_X, [0.0, 0.0, 0.0, 0.0])],
        )
        with self.assertRaises(w3d_reader.W3dReadError):
            w3d_reader.read_w3d_bytes(oob_anim)

    def test_read_w3d_file_errors(self):
        with self.assertRaises(w3d_reader.W3dReadError):
            w3d_reader.read_w3d_file(None)  # type: ignore[arg-type]
        with self.assertRaises(w3d_reader.W3dReadError):
            w3d_reader.read_w3d_file("bad\x00path.w3d")
        with tempfile.TemporaryDirectory(prefix="lc_w3d_file_") as td:
            with self.assertRaises(w3d_reader.W3dReadError):
                w3d_reader.read_w3d_file(Path(td) / "missing.w3d")
            # Sparse/large check capped cleanly at MAX_W3D_BYTES + 1
            big = Path(td) / "oversize.w3d"
            with big.open("wb") as fh:
                fh.seek(w3d_reader.MAX_W3D_BYTES)
                fh.write(b"\x00")
            with self.assertRaises(w3d_reader.W3dReadError):
                w3d_reader.read_w3d_file(big)

    def test_dos_huge_counts_channels_and_nesting_fail_fast_subprocess(self):
        # Rule 38: watchdog subprocess timeout prevents hang/OOM regressions.
        script = (
            "import struct\n"
            "from tools.asset_gen.export_godot import w3d_reader\n"
            # 1. Huge vertex/triangle counts in MESH_HEADER3
            "hdr = struct.pack('<II16s16sIIIIiIIIIffffffffff', 0x00040002, 0, b'M'.ljust(16, b'\\x00'), b'C'.ljust(16, b'\\x00'), 99999999, 99999999, 1, 0, 0, 0, 0, 3, 1, 0,0,0,0,0,0,0,0,0,0)\n"
            "c = struct.pack('<II', 0x1F, len(hdr)) + hdr\n"
            "buf = struct.pack('<II', 0, len(c) | 0x80000000) + c\n"
            "try:\n"
            "    w3d_reader.read_w3d_bytes(buf); raise SystemExit(2)\n"
            "except w3d_reader.W3dReadError: pass\n"
            # 2. Channel-list bomb (> MAX_ANIM_CHANNELS)
            "ah = struct.pack('<I16s16sII', 0x00040001, b'A'.ljust(16, b'\\x00'), b'H'.ljust(16, b'\\x00'), 1, 20)\n"
            "body = struct.pack('<II', 0x201, len(ah)) + ah + (struct.pack('<II', 0x202, 0) * (w3d_reader.MAX_ANIM_CHANNELS + 10))\n"
            "abuf = struct.pack('<II', 0x200, len(body) | 0x80000000) + body\n"
            "try:\n"
            "    w3d_reader.read_w3d_bytes(abuf); raise SystemExit(3)\n"
            "except w3d_reader.W3dReadError: pass\n"
            # 3. Deep nesting > MAX_CHUNK_DEPTH
            "nbuf = b''\n"
            "for _ in range(w3d_reader.MAX_CHUNK_DEPTH + 4):\n"
            "    nbuf = struct.pack('<II', 0x999, len(nbuf) | 0x80000000) + nbuf\n"
            "try:\n"
            "    w3d_reader.read_w3d_bytes(nbuf); raise SystemExit(4)\n"
            "except w3d_reader.W3dReadError: pass\n"
        )
        try:
            proc = subprocess.run(
                [sys.executable, "-c", script],
                cwd=str(REPO_ROOT),
                capture_output=True,
                text=True,
                timeout=3,
            )
        except subprocess.TimeoutExpired as exc:
            self.fail(f"w3d_reader DoS watchdog hung: {exc}")
        self.assertEqual(proc.returncode, 0, proc.stderr)


class GlbWriterTests(unittest.TestCase):
    def test_vector_uv_and_negative_zero_scrubbing(self):
        g = glb_writer.w3d_vec3_to_gltf((-0.0, 0.0, -0.0))
        for comp in g:
            self.assertEqual(comp, 0.0)
            self.assertEqual(math.copysign(1.0, comp), 1.0)
        self.assertEqual(glb_writer.w3d_vec3_to_gltf((1.0, 2.0, 3.0)), (1.0, 3.0, -2.0))
        self.assertEqual(glb_writer.w3d_uv_to_gltf((0.25, 0.75)), (0.25, 0.25))

    def test_quaternion_basis_change_preserves_rotation_for_all_axes(self):
        def axis_angle(ax, ay, az, ang):
            mag = math.sqrt(ax * ax + ay * ay + az * az)
            s = math.sin(ang * 0.5) / mag
            return (ax * s, ay * s, az * s, math.cos(ang * 0.5))

        test_quats = [
            axis_angle(1, 0, 0, 0.7),
            axis_angle(0, 1, 0, -1.1),
            axis_angle(0, 0, 1, 1.5707963),
            axis_angle(1, 2, -3, 2.1),
            axis_angle(-2, 0.5, 4, 0.4),
        ]
        test_vecs = [(1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0), (2.5, -1.3, 4.2)]
        for qw in test_quats:
            qg = glb_writer.w3d_quat_to_gltf(qw)
            for v in test_vecs:
                rot_w = _rodrigues_rotate(qw, v)
                mapped_rot = glb_writer.w3d_vec3_to_gltf(rot_w)
                mapped_v = glb_writer.w3d_vec3_to_gltf(v)
                rot_g = _rodrigues_rotate(qg, mapped_v)
                for a, b in zip(mapped_rot, rot_g):
                    self.assertAlmostEqual(a, b, places=5)

    def test_animation_composition_euler_hemisphere_and_bit_default(self):
        s = math.sqrt(0.5)
        base_q = (0.0, 0.0, s, s)  # +90 deg Z in W3D
        pivots = [
            w3d_writer.PivotData("RootTransform", w3d_writer.ROOT_PARENT_IDX),
            w3d_writer.PivotData("TURRET", 0, (10.0, 0.0, 0.0), (0.0, 0.0, 0.0), base_q),
            w3d_writer.PivotData("MUZZLEFX01", 1, (2.0, 0.0, 0.0)),
        ]
        raw = (
            w3d_writer.make_hierarchy_chunk("Comp", pivots)
            + _make_sample_tri_mesh("Body", "Comp")
            + w3d_writer.make_hlod_chunk("Comp", "Comp", [(1, "Comp.Body")])
        )
        # Opposite-sign adjacent quaternions test hemisphere continuity; partial bit channel tests default_val=True.
        anim_raw = w3d_writer.make_animation_chunk(
            "Comp_FIRA",
            "Comp",
            3,
            10,
            [
                w3d_writer.AnimChannelData(0, 2, 1, w3d_writer.ANIM_CHANNEL_X, [0.0, 1.0, 0.0]),
                w3d_writer.AnimChannelData(
                    0, 2, 1, w3d_writer.ANIM_CHANNEL_Q,
                    [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, -s, -s, 0.0, 0.0, 0.0, 1.0],
                ),
            ],
            [
                w3d_writer.BitChannelData(1, 1, 2, [False], default_val=True),
            ],
        )
        model = w3d_reader.read_w3d_bytes(raw)
        anim = w3d_reader.read_w3d_bytes(anim_raw).animations[0]
        glb = glb_writer.w3d_to_glb_bytes(model, [("Fire", anim)])
        gltf, bin_data = glb_writer.parse_glb_bytes(glb)

        ga = gltf["animations"][0]
        by_path = {ch["target"]["path"]: (ch["target"]["node"], ga["samplers"][ch["sampler"]]) for ch in ga["channels"]}
        t_vals = _decode_f32_accessor(gltf, bin_data, by_path["translation"][1]["output"])
        self.assertAlmostEqual(t_vals[1][0], 10.0, places=5)
        self.assertAlmostEqual(t_vals[1][1], 0.0, places=5)
        self.assertAlmostEqual(t_vals[1][2], -1.0, places=5)

        q_vals = _decode_f32_accessor(gltf, bin_data, by_path["rotation"][1]["output"])
        for i in range(1, len(q_vals)):
            dot = sum(a * b for a, b in zip(q_vals[i - 1], q_vals[i]))
            self.assertGreaterEqual(dot, 0.0, "adjacent animation quaternions must maintain hemisphere continuity")

        s_vals = _decode_f32_accessor(gltf, bin_data, by_path["scale"][1]["output"])
        self.assertEqual(s_vals, [(1.0, 1.0, 1.0), (0.0, 0.0, 0.0), (1.0, 1.0, 1.0)])

        # Animation bufferViews must omit `target`.
        for s_obj in ga["samplers"]:
            for acc_i in (s_obj["input"], s_obj["output"]):
                bv = gltf["bufferViews"][gltf["accessors"][acc_i]["bufferView"]]
                self.assertNotIn("target", bv)

        # Euler XR/YR/ZR channel export test (exact Rz * Ry * Rx order composed with base_q)
        rx, ry, rz = 0.25, -0.5, 0.75
        eu_raw = w3d_writer.make_animation_chunk(
            "Comp_EULR", "Comp", 2, 10,
            [
                w3d_writer.AnimChannelData(0, 1, 1, w3d_writer.ANIM_CHANNEL_XR, [0.0, rx]),
                w3d_writer.AnimChannelData(0, 1, 1, w3d_writer.ANIM_CHANNEL_YR, [0.0, ry]),
                w3d_writer.AnimChannelData(0, 1, 1, w3d_writer.ANIM_CHANNEL_ZR, [0.0, rz]),
            ],
        )
        eu_anim = w3d_reader.read_w3d_bytes(eu_raw).animations[0]
        eu_gltf, eu_bin = glb_writer.parse_glb_bytes(glb_writer.w3d_to_glb_bytes(model, [("Euler", eu_anim)]))
        eu_q = _decode_f32_accessor(eu_gltf, eu_bin, eu_gltf["animations"][0]["samplers"][0]["output"])
        self.assertEqual(len(eu_q), 2)

        def qmul(a, b):
            ax, ay, az, aw = a
            bx, by, bz, bw = b
            return (
                aw * bx + ax * bw + ay * bz - az * by,
                aw * by - ax * bz + ay * bw + az * bx,
                aw * bz + ax * by - ay * bx + az * bw,
                aw * bw - ax * bx - ay * by - az * bz,
            )

        qx = (math.sin(rx * 0.5), 0.0, 0.0, math.cos(rx * 0.5))
        qy = (0.0, math.sin(ry * 0.5), 0.0, math.cos(ry * 0.5))
        qz = (0.0, 0.0, math.sin(rz * 0.5), math.cos(rz * 0.5))
        exp_w3d = qmul(base_q, qmul(qz, qmul(qy, qx)))
        exp_g = (exp_w3d[0], exp_w3d[2], -exp_w3d[1], exp_w3d[3])
        dot = sum(a * b for a, b in zip(eu_q[1], exp_g))
        sign = 1.0 if dot >= 0.0 else -1.0
        for a, b in zip(eu_q[1], exp_g):
            self.assertAlmostEqual(a, sign * b, places=5)

    def test_material_modes_and_deduplication(self):
        pivots = [w3d_writer.PivotData("RootTransform", w3d_writer.ROOT_PARENT_IDX)]
        m_a = w3d_writer.make_mesh_chunk(
            "PartA", [(0, 0, 0), (1, 0, 0), (0, 1, 0)], [(0, 0, 1)] * 3, [(0, 1, 2)],
            container_name="Dedup", material_name="M_Shared", emissive=(255, 0, 128),
            attributes=w3d_writer.W3D_MESH_FLAG_TWO_SIDED, shader=w3d_writer.shader_alpha_test(),
        )
        m_b = w3d_writer.make_mesh_chunk(
            "PartB", [(0, 0, 0), (1, 0, 0), (0, 1, 0)], [(0, 0, 1)] * 3, [(0, 1, 2)],
            container_name="Dedup", material_name="M_Shared", emissive=(255, 0, 128),
            attributes=w3d_writer.W3D_MESH_FLAG_TWO_SIDED, shader=w3d_writer.shader_alpha_test(),
        )
        m_add = w3d_writer.make_mesh_chunk(
            "MUZZLEFX01", [(0, 0, 0), (1, 0, 0), (0, 1, 0)], [(0, 0, 1)] * 3, [(0, 1, 2)],
            container_name="Dedup", material_name="M_Add", shader=w3d_writer.shader_additive(),
        )
        hlod = w3d_writer.make_hlod_chunk("Dedup", "Dedup", [(0, "Dedup.PartA"), (0, "Dedup.PartB"), (0, "Dedup.MUZZLEFX01")])
        wf = w3d_reader.read_w3d_bytes(w3d_writer.make_hierarchy_chunk("Dedup", pivots) + m_a + m_b + m_add + hlod)
        gltf, _ = glb_writer.parse_glb_bytes(glb_writer.w3d_to_glb_bytes(wf))
        self.assertEqual(len(gltf["materials"]), 2, "identical PartA/PartB materials must deduplicate")
        by_name = {m["name"]: m for m in gltf["materials"]}
        self.assertEqual(by_name["M_Shared"]["alphaMode"], "MASK")
        self.assertTrue(by_name["M_Shared"]["doubleSided"])
        self.assertIn("emissiveFactor", by_name["M_Shared"])
        self.assertEqual(by_name["M_Add"]["alphaMode"], "BLEND")

    def test_w3d_to_glb_and_batch_error_paths(self):
        base = w3d_reader.read_w3d_bytes(_make_sample_tri_mesh("HOUSECOLOR_0", "ErrBox"))
        # frame_rate=0 raises GlbWriteError (not ZeroDivisionError)
        pivs = (w3d_reader.W3dPivot("RootTransform", w3d_reader.ROOT_PARENT_IDX, (0, 0, 0), (0, 0, 0), (0, 0, 0, 1)),)
        rig = w3d_reader.W3dFile(
            hierarchy=w3d_reader.W3dHierarchy("ErrBox", (0, 0, 0), pivs),
            meshes=base.meshes,
            hlod=w3d_reader.W3dHlod("ErrBox", "ErrBox", (w3d_reader.W3dHlodSubObject(0, "ErrBox.HOUSECOLOR_0"),)),
            animations=(),
        )
        bad_fps = w3d_reader.W3dAnimation("A", "ErrBox", 2, 0, (), ())
        with self.assertRaises(glb_writer.GlbWriteError):
            glb_writer.w3d_to_glb_bytes(rig, [("BadFps", bad_fps)])
        empty_anim = w3d_reader.W3dAnimation("E", "ErrBox", 2, 10, (), ())
        with self.assertRaises(glb_writer.GlbWriteError):
            glb_writer.w3d_to_glb_bytes(rig, [("Empty", empty_anim)])
        dup_bc = w3d_reader.W3dAnimation(
            "D", "ErrBox", 2, 10, (),
            (
                w3d_reader.W3dBitChannel(0, 1, 0, 0, False, (True, False)),
                w3d_reader.W3dBitChannel(0, 1, 0, 0, False, (False, True)),
            ),
        )
        with self.assertRaises(glb_writer.GlbWriteError):
            glb_writer.w3d_to_glb_bytes(rig, [("Dup", dup_bc)])

        # NaN normal rejected (not silently coerced)
        nan_mesh = w3d_reader.W3dMesh(
            name="N", container_name="C", attributes=0,
            vertices=((0, 0, 0), (1, 0, 0), (0, 1, 0)),
            normals=((float("nan"), 0, 0), (0, 0, 1), (0, 0, 1)),
            triangles=((0, 1, 2),), texcoords=None, texture_name=None,
            vertex_colors=None, bone_indices=None,
            material=base.meshes[0].material, shader=base.meshes[0].shader, user_text=None,
        )
        with self.assertRaises(glb_writer.GlbWriteError):
            glb_writer.w3d_to_glb_bytes(w3d_reader.W3dFile(None, (nan_mesh,), None, ()))

        # Public helper OverflowError wrapped as GlbWriteError
        with self.assertRaises(glb_writer.GlbWriteError):
            glb_writer.w3d_vec3_to_gltf((1e39, 0.0, 0.0))
        with self.assertRaises(glb_writer.GlbWriteError):
            glb_writer.w3d_vec3_to_gltf((10**400, 0.0, 0.0))

        # NaN material fields rejected (not silently clamped to 0/1)
        nan_mat = w3d_reader.W3dVertexMaterial(
            "NanM", 0, (0, 0, 0), (float("nan"), 0, 0), (0, 0, 0), (0, 0, 0),
            float("nan"), float("nan"), 0.0,
        )
        nan_mat_mesh = w3d_reader.W3dMesh(
            name="NM", container_name="C", attributes=0,
            vertices=((0, 0, 0), (1, 0, 0), (0, 1, 0)),
            normals=((0, 0, 1), (0, 0, 1), (0, 0, 1)),
            triangles=((0, 1, 2),), texcoords=None, texture_name=None,
            vertex_colors=None, bone_indices=None,
            material=nan_mat, shader=base.meshes[0].shader, user_text=None,
        )
        with self.assertRaises(glb_writer.GlbWriteError):
            glb_writer.w3d_to_glb_bytes(w3d_reader.W3dFile(None, (nan_mat_mesh,), None, ()))

        # Duplicate HLOD sub-object reference rejected
        dup_hlod = w3d_reader.W3dHlod(
            "ErrBox", "ErrBox",
            (
                w3d_reader.W3dHlodSubObject(0, "ErrBox.HOUSECOLOR_0"),
                w3d_reader.W3dHlodSubObject(0, "ErrBox.HOUSECOLOR_0"),
            ),
        )
        with self.assertRaises(glb_writer.GlbWriteError):
            glb_writer.w3d_to_glb_bytes(w3d_reader.W3dFile(rig.hierarchy, base.meshes, dup_hlod, ()))

        # Non-strictly-increasing animation timestamps rejected
        underflow_fps = w3d_reader.W3dAnimation(
            "UF", "ErrBox", 2, 10**46, (),
            (w3d_reader.W3dBitChannel(0, 1, 0, 0, False, (True, False)),),
        )
        with self.assertRaises(glb_writer.GlbWriteError):
            glb_writer.w3d_to_glb_bytes(rig, [("UF", underflow_fps)])

        # Missing input directory in batch export raises GlbWriteError (never raw W3dReadError/OSError)
        with tempfile.TemporaryDirectory(prefix="lc_glb_err_") as td:
            with self.assertRaises(glb_writer.GlbWriteError):
                glb_writer.export_w3d_models_to_glb(Path(td) / "no_w3d", Path(td) / "out")

    def test_glb_binary_layout_padding_and_validator_rejections(self):
        model = w3d_reader.read_w3d_bytes(_make_sample_tri_mesh("HOUSECOLOR_0", "PadBox"))
        glb = glb_writer.w3d_to_glb_bytes(model)

        self.assertEqual(glb[:4], b"glTF")
        self.assertEqual(struct.unpack_from("<I", glb, 4)[0], 2)
        self.assertEqual(struct.unpack_from("<I", glb, 8)[0], len(glb))
        self.assertEqual(len(glb) % 4, 0)

        json_len, json_type = struct.unpack_from("<II", glb, 12)
        self.assertEqual(json_type, glb_writer.GLB_CHUNK_JSON)
        self.assertEqual(json_len % 4, 0)
        json_chunk = glb[20 : 20 + json_len]
        last_brace = json_chunk.rfind(b"}")
        self.assertTrue(all(b == 0x20 for b in json_chunk[last_brace + 1 :]))

        gltf, bin_data = glb_writer.parse_glb_bytes(glb)
        self.assertEqual(gltf["buffers"][0]["byteLength"], len(bin_data))
        self.assertEqual(gltf["materials"][0]["extras"]["lc_housecolor"], True)
        self.assertTrue(gltf["materials"][0]["name"].startswith("HOUSECOLOR"))
        self.assertEqual(gltf["materials"][0]["extras"]["lc_texture"], "tex_sample.png")
        for bv in gltf["bufferViews"]:
            self.assertIn(bv.get("target"), (glb_writer.ARRAY_BUFFER, glb_writer.ELEMENT_ARRAY_BUFFER))

        # Validator rejections (header, padding, strict JSON, bool-as-int, schema, bounds, cycles)
        with self.assertRaises(glb_writer.GlbWriteError):
            glb_writer.parse_glb_bytes(b"NOPE" + glb[4:])
        bad_ver = bytearray(glb)
        struct.pack_into("<I", bad_ver, 4, 1)
        with self.assertRaises(glb_writer.GlbWriteError):
            glb_writer.parse_glb_bytes(bytes(bad_ver))
        with self.assertRaises(glb_writer.GlbWriteError):
            glb_writer.parse_glb_bytes(glb[:-4])

        # Non-dict JSON element -> GlbWriteError (no AttributeError)
        for bad_obj in (
            {"asset": {"version": "1.0"}},
            {"asset": {"version": "2.0"}, "bufferViews": [123]},
            {"asset": {"version": "2.0"}, "buffers": [{"byteLength": True}]},
            {"asset": {"version": "2.0"}, "buffers": [{"byteLength": 16}], "bufferViews": [{"buffer": 99, "byteLength": 4}]},
            {"asset": {"version": "2.0"}, "buffers": [{"byteLength": 16}], "bufferViews": [{"buffer": 0, "byteLength": 16, "byteStride": 3}]},
            {"asset": {"version": "2.0"}, "nodes": [{"children": [0]}]},
            {"asset": {"version": "2.0"}, "animations": [{"samplers": [], "channels": []}]},
            {"asset": {"version": "2.0"}, "meshes": [123]},
            {"asset": {"version": "2.0"}, "buffers": [{"byteLength": 0}], "bufferViews": [{"buffer": 0, "byteLength": 0}]},
            {"asset": {"version": "2.0"}, "buffers": [{"byteLength": 4}], "bufferViews": [{"buffer": 0, "byteLength": 4, "target": 999}]},
            {
                "asset": {"version": "2.0"},
                "buffers": [{"byteLength": 4}],
                "bufferViews": [{"buffer": 0, "byteLength": 4}],
                "accessors": [{"bufferView": 0, "componentType": 5126, "type": "SCALAR", "count": 1}],
                "nodes": [{}],
                "animations": [{"samplers": [{"input": 0, "output": 0, "interpolation": "BOGUS"}], "channels": [{"sampler": 0, "target": {"node": 0, "path": "rotation"}}]}],
            },
        ):
            with self.assertRaises(glb_writer.GlbWriteError):
                glb_writer.parse_glb_bytes(_build_raw_glb(bad_obj, b"\x00" * 16))

        # Non-empty BIN without buffers[0]
        with self.assertRaises(glb_writer.GlbWriteError):
            glb_writer.parse_glb_bytes(_build_raw_glb({"asset": {"version": "2.0"}}, b"AAAA"))

        # Overflowing JSON exponent float (1e9999 -> inf) rejected by parse_float
        exp_json = b'{"asset":{"version":"2.0"},"extras":{"v":1e9999}}'
        exp_pad = (4 - (len(exp_json) & 3)) & 3
        exp_chunk = exp_json + b" " * exp_pad
        exp_glb = struct.pack("<4sIIII", b"glTF", 2, 20 + len(exp_chunk), len(exp_chunk), 0x4E4F534A) + exp_chunk
        with self.assertRaises(glb_writer.GlbWriteError):
            glb_writer.parse_glb_bytes(exp_glb)

        # Invalid primitive cross-references & count=0 offset past bufferView
        for bad_obj in (
            {"asset": {"version": "2.0"}, "meshes": [{"primitives": [{"attributes": {"POSITION": 999}, "indices": 888, "material": 777, "mode": 99}]}]},
            {"asset": {"version": "2.0"}, "buffers": [{"byteLength": 4}], "bufferViews": [{"buffer": 0, "byteLength": 4}], "accessors": [{"bufferView": 0, "componentType": 5126, "type": "SCALAR", "count": 0, "byteOffset": 1000}]},
        ):
            with self.assertRaises(glb_writer.GlbWriteError):
                glb_writer.parse_glb_bytes(_build_raw_glb(bad_obj, b"\x00" * 4))

        # NaN constant forbidden by strict RFC 8259 parser
        nan_glb = _build_raw_glb({"asset": {"version": "2.0"}, "bad": float("nan")})
        with self.assertRaises(glb_writer.GlbWriteError):
            glb_writer.parse_glb_bytes(nan_glb)

        # Deep JSON nesting -> GlbWriteError (no RecursionError)
        deep = b"[" * 2500 + b"]" * 2500
        deep_pad = (4 - (len(deep) & 3)) & 3
        deep_chunk = deep + b" " * deep_pad
        deep_glb = struct.pack("<4sIIII", b"glTF", 2, 20 + len(deep_chunk), len(deep_chunk), 0x4E4F534A) + deep_chunk
        with self.assertRaises(glb_writer.GlbWriteError):
            glb_writer.parse_glb_bytes(deep_glb)

        # Out-of-bounds accessor & min > max
        t_gltf = json.loads(json_chunk.decode("utf-8"))
        t_gltf["accessors"][0]["count"] = 999999
        with self.assertRaises(glb_writer.GlbWriteError):
            glb_writer.parse_glb_bytes(_build_raw_glb(t_gltf, bin_data))

        t2 = json.loads(json_chunk.decode("utf-8"))
        t2["accessors"][0]["min"] = [10.0, 0.0, 0.0]
        t2["accessors"][0]["max"] = [0.0, 0.0, 0.0]
        with self.assertRaises(glb_writer.GlbWriteError):
            glb_writer.parse_glb_bytes(_build_raw_glb(t2, bin_data))


class FullRosterGlbExportTests(unittest.TestCase):
    def test_export_all_94_models_and_44_clips_is_valid_and_deterministic(self):
        with tempfile.TemporaryDirectory(prefix="lc_w3d_glb_") as td:
            root = Path(td)
            w3d_out = root / "assets"
            summary = gen_models.generate_all(w3d_out)
            self.assertEqual(summary["model_count"], 94)
            self.assertEqual(summary["animation_count"], 44)

            w3d_dir = w3d_out / "Art" / "W3D"
            glb_a = root / "glb_a"
            glb_b = root / "glb_b"
            m_a = glb_writer.export_w3d_models_to_glb(w3d_dir, glb_a)
            m_b = glb_writer.export_w3d_models_to_glb(w3d_dir, glb_b)

            self.assertEqual(m_a["model_count"], 94)
            self.assertEqual(m_a["animated_model_count"], 11)
            self.assertEqual(m_a, m_b, "two GLB export runs must produce byte-identical SHA-256 manifests")

            turreted_models = {
                b.model for b in roster.BUILDINGS if b.has_turret
            } | {
                u.model for u in roster.UNITS if u.has_turret
            }
            infantry_models = {u.model for u in roster.UNITS if u.model.startswith("ui_")}
            expected_inf_pivots = {
                "RootTransform", "PELVIS", "TORSO", "HEAD",
                "ARM_L", "ARM_R", "LEG_L", "LEG_R", "MUZZLEFX01",
            }
            expected_durations = {
                "Idle": 23.0 / 20.0,
                "Walk": 15.0 / 24.0,
                "Fire": 11.0 / 24.0,
                "Die": 17.0 / 24.0,
            }

            saw_housecolor = 0
            for stem, meta in m_a["models"].items():
                glb_bytes = (glb_a / f"{stem}.glb").read_bytes()
                self.assertEqual(hashlib.sha256(glb_bytes).hexdigest(), meta["sha256"])
                gltf, bin_data = glb_writer.parse_glb_bytes(glb_bytes)

                node_names = {n["name"] for n in gltf["nodes"]}
                if stem in turreted_models:
                    self.assertTrue({"TURRET", "PITCH", "MUZZLEFX01"}.issubset(node_names), stem)

                if stem in infantry_models:
                    self.assertEqual(node_names, expected_inf_pivots, stem)
                    anims = {a["name"]: a for a in gltf.get("animations", [])}
                    self.assertEqual(set(anims.keys()), {"Idle", "Walk", "Fire", "Die"}, stem)
                    for clip_name, expected_dur in expected_durations.items():
                        ga = anims[clip_name]
                        t_acc = gltf["accessors"][ga["samplers"][0]["input"]]
                        self.assertAlmostEqual(t_acc["max"][0], expected_dur, places=5, msg=f"{stem}:{clip_name}")
                        has_muzzle_step = False
                        for ch in ga["channels"]:
                            if (
                                ch["target"]["path"] == "scale"
                                and gltf["nodes"][ch["target"]["node"]]["name"] == "MUZZLEFX01"
                                and ga["samplers"][ch["sampler"]]["interpolation"] == "STEP"
                            ):
                                has_muzzle_step = True
                        self.assertTrue(has_muzzle_step, f"{stem}:{clip_name} missing MUZZLEFX01 STEP scale track")
                        for s_obj in ga["samplers"]:
                            for acc_i in (s_obj["input"], s_obj["output"]):
                                bv = gltf["bufferViews"][gltf["accessors"][acc_i]["bufferView"]]
                                self.assertNotIn("target", bv, stem)

                for gmesh in gltf["meshes"]:
                    for prim in gmesh["primitives"]:
                        pos_acc_idx = prim["attributes"]["POSITION"]
                        pos_acc = gltf["accessors"][pos_acc_idx]
                        pts = _decode_f32_accessor(gltf, bin_data, pos_acc_idx)
                        self.assertEqual(
                            pos_acc["min"],
                            [min(p[0] for p in pts), min(p[1] for p in pts), min(p[2] for p in pts)],
                            stem,
                        )
                        self.assertEqual(
                            pos_acc["max"],
                            [max(p[0] for p in pts), max(p[1] for p in pts), max(p[2] for p in pts)],
                            stem,
                        )

                for mat in gltf["materials"]:
                    if mat["extras"]["lc_housecolor"]:
                        self.assertTrue(mat["name"].startswith("HOUSECOLOR"), stem)
                        saw_housecolor += 1

            self.assertGreater(saw_housecolor, 50)


if __name__ == "__main__":
    unittest.main()
