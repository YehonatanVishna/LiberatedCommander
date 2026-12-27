# SPDX-License-Identifier: GPL-3.0-or-later
"""Self-contained pure-stdlib tests for INC-P1-B exporters (zero skips, temp dirs only).

Covers `ani_exporter.py`, `texture_exporter.py`, and `media_exporter.py` with
no Pillow dependency and no reliance on pre-existing `build/` or OS-installed fonts.
"""

from __future__ import annotations

import hashlib
import json
import re
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from tools.asset_gen import roster
from tools.asset_gen.audio import gen_music, gen_sfx, gen_voices
from tools.asset_gen.export_godot import (
    ani_exporter,
    image_codecs,
    media_exporter,
    texture_exporter,
)
from tools.asset_gen.formats import ani_writer, tga_writer
from tools.asset_gen.ini import gen_ini_core

REPO_ROOT = Path(__file__).resolve().parents[4]

FORBIDDEN_TRADEMARK_RE = re.compile(
    r"(?:command\s*&\s*conquer|\bc&c\b|\bgenerals\b|zero\s+hour|electronic\s+arts|\bea\s+games\b)",
    re.IGNORECASE,
)


def _tree_sha256_map(root: Path) -> dict[str, str]:
    return {
        p.relative_to(root).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
        for p in sorted(root.rglob("*"))
        if p.is_file()
    }


def _make_pattern_rgba(width: int, height: int, seed: int = 0) -> bytes:
    buf = bytearray(width * height * 4)
    for y in range(height):
        for x in range(width):
            i = (y * width + x) * 4
            buf[i] = (x * 13 + y * 7 + seed * 19 + 11) & 0xFF
            buf[i + 1] = (x * 29 + y * 3 + seed * 11 + 23) & 0xFF
            buf[i + 2] = (x * 5 + y * 31 + seed * 7 + 37) & 0xFF
            buf[i + 3] = 255 if ((x + y + seed) % 3 != 0) else (0 if (x % 2 == 0) else 128)
    return bytes(buf)


def _make_rgbx_cur(width: int, height: int, hx: int, hy: int, mask_fn) -> tuple[bytes, bytes]:
    """Build a legacy 32-bpp RGBX .CUR (all XOR alpha=0) where AND mask governs opacity."""
    xor_buf = bytearray(width * height * 4)
    mask_stride = ((width + 31) // 32) * 4
    and_buf = bytearray(mask_stride * height)
    expected = bytearray(width * height * 4)

    for y in range(height):
        src_y = height - 1 - y
        for x in range(width):
            r = (x * 17 + src_y * 3 + 5) & 0xFF
            g = (x * 9 + src_y * 23 + 11) & 0xFF
            b = (x * 31 + src_y * 13 + 7) & 0xFF
            transparent = bool(mask_fn(x, src_y))
            dp = (y * width + x) * 4
            xor_buf[dp] = b
            xor_buf[dp + 1] = g
            xor_buf[dp + 2] = r
            xor_buf[dp + 3] = 0
            if transparent:
                and_buf[y * mask_stride + (x >> 3)] |= 0x80 >> (x & 7)
            ep = (src_y * width + x) * 4
            expected[ep] = r
            expected[ep + 1] = g
            expected[ep + 2] = b
            expected[ep + 3] = 0 if transparent else 255

    dib_size = 40 + len(xor_buf) + len(and_buf)
    dib_hdr = struct.pack(
        "<IiiHHIIiiII", 40, width, height * 2, 1, 32, 0, len(xor_buf) + len(and_buf), 0, 0, 0, 0
    )
    icondir = struct.pack("<HHH", 0, 2, 1)
    bw = width if width < 256 else 0
    bh = height if height < 256 else 0
    entry = struct.pack("<BBBBHHII", bw, bh, 0, 0, hx, hy, dib_size, 22)
    return icondir + entry + dib_hdr + bytes(xor_buf) + bytes(and_buf), bytes(expected)


def _make_raw_ani(
    anih_vals: tuple[int, ...],
    cur_blobs: list[bytes],
    *,
    rates: list[int] | None = None,
    seq: list[int] | None = None,
    extra_chunks: list[tuple[bytes, bytes]] | None = None,
    trailing: bytes = b"",
) -> bytes:
    def _chunk(tag: bytes, payload: bytes) -> bytes:
        pad = b"\x00" if (len(payload) & 1) else b""
        return tag + struct.pack("<I", len(payload)) + payload + pad

    body = bytearray(b"ACON")
    body.extend(_chunk(b"anih", struct.pack("<9I", *anih_vals)))
    if rates is not None:
        body.extend(_chunk(b"rate", struct.pack(f"<{len(rates)}I", *rates)))
    if seq is not None:
        body.extend(_chunk(b"seq ", struct.pack(f"<{len(seq)}I", *seq)))
    fram_payload = b"fram" + b"".join(_chunk(b"icon", b) for b in cur_blobs)
    body.extend(_chunk(b"LIST", fram_payload))
    if extra_chunks:
        for tag, payload in extra_chunks:
            body.extend(_chunk(tag, payload))
    return b"RIFF" + struct.pack("<I", len(body)) + bytes(body) + trailing


def _make_pcm_wav(
    sample_rate: int = 22050,
    channels: int = 1,
    bits: int = 16,
    samples: int = 32,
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


def _make_tga_file(path: Path, width: int, height: int, bits: int, seed: int, rle: bool = False) -> tga_writer.ImageRGBA:
    rgba = bytearray(width * height * 4)
    for y in range(height):
        for x in range(width):
            i = (y * width + x) * 4
            rgba[i] = (x * 11 + y * 5 + seed * 17) & 0xFF
            rgba[i + 1] = (x * 7 + y * 13 + seed * 23) & 0xFF
            rgba[i + 2] = (x * 3 + y * 29 + seed * 31) & 0xFF
            rgba[i + 3] = 255 if bits == 24 else ((x * 19 + y * 41 + seed) & 0xFF)
    img = tga_writer.ImageRGBA(width, height, rgba)
    if not rle:
        img.save_tga(path, bits=bits, flip_v=True)
    else:
        bpp = bits // 8
        desc = 0x20 | (0x08 if bits == 32 else 0x00)
        hdr = struct.pack("<BBBHHBHHHHBB", 0, 0, 10, 0, 0, 0, 0, 0, width, height, bits, desc)
        raw_px = bytearray()
        for y in range(height):
            for x in range(width):
                p = (y * width + x) * 4
                raw_px.extend((rgba[p + 2], rgba[p + 1], rgba[p]))
                if bits == 32:
                    raw_px.append(rgba[p + 3])
        # Emit raw RLE packets (<=128 pixels each)
        pkt = bytearray()
        total = width * height
        i = 0
        while i < total:
            chunk_n = min(128, total - i)
            pkt.append(chunk_n - 1)
            pkt.extend(raw_px[i * bpp : (i + chunk_n) * bpp])
            i += chunk_n
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(hdr + bytes(pkt))
    return img


class AniExporterTests(unittest.TestCase):
    def test_full_48_cursor_roster_roundtrip_and_determinism(self):
        animated = {
            "Move", "AttackMove", "Target", "AttackObj", "ForceAttackObj", "ForceAttackGround",
            "Build", "CaptureBuilding", "PlaceBeacon", "SetRallyPoint", "Waypoint",
            "DoRepair", "LaserGuidedMissiles", "ParticleUplinkCannon", "EnterFriendly", "EnterAggressive",
        }
        with tempfile.TemporaryDirectory(prefix="lc_ani_roster_") as td:
            root = Path(td)
            src = root / "src_cursors"
            src.mkdir()
            expected_pixels: dict[str, list[bytes]] = {}
            expected_hs: dict[str, tuple[int, int]] = {}

            for idx, name in enumerate(roster.CURSOR_NAMES):
                n_frames = 4 if name in animated else 1
                hx = (idx * 3) % 32
                hy = (idx * 5) % 32
                frames = []
                frame_bytes = []
                for fi in range(n_frames):
                    if name == "None":
                        rgba = bytes(32 * 32 * 4)
                    else:
                        rgba = _make_pattern_rgba(32, 32, seed=idx * 7 + fi)
                    frames.append(tga_writer.ImageRGBA(32, 32, bytearray(rgba)))
                    frame_bytes.append(rgba)
                ani_writer.write_ani(src / f"{name}.ANI", frames, hotspot_x=hx, hotspot_y=hy, jiffies=8)
                expected_pixels[name] = frame_bytes
                expected_hs[name] = (hx, hy)

            out_a_assets, out_a_data = root / "a_assets", root / "a_data"
            out_b_assets, out_b_data = root / "b_assets", root / "b_data"

            res_a = ani_exporter.export_cursors(src, out_a_assets, out_a_data, expected_names=roster.CURSOR_NAMES)
            res_b = ani_exporter.export_cursors(src, out_b_assets, out_b_data, expected_names=roster.CURSOR_NAMES)

            self.assertEqual(res_a["cursors_count"], 48)
            self.assertEqual(res_a["total_frames"], 16 * 4 + 32 * 1)
            self.assertEqual(res_a["default_cursor"], "Normal")
            self.assertEqual(res_a["cursors_data_sha256"], res_b["cursors_data_sha256"])
            self.assertEqual(_tree_sha256_map(out_a_assets), _tree_sha256_map(out_b_assets))
            self.assertEqual(_tree_sha256_map(out_a_data), _tree_sha256_map(out_b_data))

            raw_json = (out_a_data / "cursors.data").read_bytes()
            self.assertNotIn(b"\r", raw_json)
            self.assertIsNone(FORBIDDEN_TRADEMARK_RE.search(raw_json.decode("utf-8")))
            doc = json.loads(raw_json.decode("utf-8"))
            self.assertEqual(doc["schema_version"], 1)
            self.assertEqual(doc["default_cursor"], "Normal")
            self.assertEqual(len(doc["cursors"]), 48)

            for entry in doc["cursors"]:
                name = entry["name"]
                self.assertEqual(entry["jiffies"], 8)
                self.assertEqual(entry["fps"], 7.5)
                self.assertEqual((entry["hotspot_x"], entry["hotspot_y"]), expected_hs[name])
                self.assertEqual(len(entry["frames"]), len(expected_pixels[name]))
                for fi, rel_png in enumerate(entry["frames"]):
                    self.assertEqual(rel_png, f"cursors/{name.lower()}/frame_{fi}.png")
                    decoded = image_codecs.decode_png_rgba((out_a_assets / rel_png).read_bytes())
                    self.assertEqual((decoded.width, decoded.height), (32, 32))
                    self.assertEqual(bytes(decoded.pixels), expected_pixels[name][fi])

    def test_alpha_and_mask_modes_and_sequence_rates_and_256px(self):
        # (a) Translucent alpha lossless round-trip
        rgba_trans = _make_pattern_rgba(16, 16, seed=9)
        cur_trans = ani_writer.encode_cur(16, 16, rgba_trans, hotspot_x=3, hotspot_y=12)
        dec_trans = ani_exporter.decode_cur_bytes(cur_trans)
        self.assertEqual((dec_trans.hotspot_x, dec_trans.hotspot_y), (3, 12))
        self.assertEqual(dec_trans.rgba, rgba_trans)

        # (b) All-transparent None cursor
        rgba_none = bytes(16 * 16 * 4)
        cur_none = ani_writer.encode_cur(16, 16, rgba_none, hotspot_x=0, hotspot_y=0)
        dec_none = ani_exporter.decode_cur_bytes(cur_none)
        self.assertEqual(dec_none.rgba, rgba_none)

        # (c) Legacy RGBX (all XOR alpha=0) where AND mask governs opacity
        cur_rgbx, exp_rgbx = _make_rgbx_cur(24, 24, hx=5, hy=7, mask_fn=lambda x, y: (x + y) % 2 == 0)
        dec_rgbx = ani_exporter.decode_cur_bytes(cur_rgbx)
        self.assertEqual((dec_rgbx.hotspot_x, dec_rgbx.hotspot_y), (5, 7))
        self.assertEqual(dec_rgbx.rgba, exp_rgbx)

        # (c2) Legacy RGBX non-multiple-of-32 width > 32 (width=35 -> mask_stride=8)
        cur_rgbx35, exp_rgbx35 = _make_rgbx_cur(35, 19, hx=34, hy=18, mask_fn=lambda x, y: (x * 3 + y) % 5 == 0)
        dec_rgbx35 = ani_exporter.decode_cur_bytes(cur_rgbx35)
        self.assertEqual((dec_rgbx35.width, dec_rgbx35.height), (35, 19))
        self.assertEqual(dec_rgbx35.rgba, exp_rgbx35)

        # (d) Custom rate + seq + AF_SEQUENCE + 256x256 zero-byte dimension encoding
        cur256 = ani_writer.encode_cur(256, 256, bytes([10, 20, 30, 255]) * (256 * 256), hotspot_x=255, hotspot_y=1)
        ani_256 = _make_raw_ani(
            (36, 1, 2, 256, 256, 32, 1, 6, ani_exporter.AF_ICON | ani_exporter.AF_SEQUENCE),
            [cur256],
            rates=[4, 10],
            seq=[0, 0],
        )
        parsed = ani_exporter.decode_ani_bytes(ani_256)
        self.assertEqual((parsed.width, parsed.height), (256, 256))
        self.assertEqual(parsed.sequence, (0, 0))
        self.assertEqual(parsed.step_jiffies, (4, 10))
        self.assertEqual(parsed.frames[0].hotspot_x, 255)
        self.assertEqual(parsed.frames[0].hotspot_y, 1)

    def test_negative_and_boundary_rejections(self):
        good_rgba = _make_pattern_rgba(8, 8, seed=1)
        good_cur = ani_writer.encode_cur(8, 8, good_rgba, 1, 2)
        base_anih = (36, 1, 1, 8, 8, 32, 1, 8, ani_exporter.AF_ICON)
        good_ani = _make_raw_ani(base_anih, [good_cur])

        # Non-bytes, truncated, bad magic, trailing garbage
        for bad in (
            "not bytes",  # type: ignore[arg-type]
            b"",
            b"RIFF\x04\x00\x00\x00ACON",
            b"RIFF\x04\x00\x00\x00WAVE",
            good_ani + b"\x00",
        ):
            with self.assertRaises(ani_exporter.AniExportError):
                ani_exporter.decode_ani_bytes(bad)  # type: ignore[arg-type]

        # Duplicate anih / rate / seq / fram
        anih_payload = struct.pack("<9I", *base_anih)
        with self.assertRaises(ani_exporter.AniExportError):
            ani_exporter.decode_ani_bytes(_make_raw_ani(base_anih, [good_cur], extra_chunks=[(b"anih", anih_payload)]))
        with self.assertRaises(ani_exporter.AniExportError):
            ani_exporter.decode_ani_bytes(
                _make_raw_ani(base_anih, [good_cur], rates=[8], extra_chunks=[(b"rate", struct.pack("<I", 8))])
            )
        with self.assertRaises(ani_exporter.AniExportError):
            ani_exporter.decode_ani_bytes(
                _make_raw_ani(
                    (36, 1, 1, 8, 8, 32, 1, 8, ani_exporter.AF_ICON | ani_exporter.AF_SEQUENCE),
                    [good_cur],
                    seq=[0],
                    extra_chunks=[(b"seq ", struct.pack("<I", 0))],
                )
            )
        with self.assertRaises(ani_exporter.AniExportError):
            ani_exporter.decode_ani_bytes(
                _make_raw_ani(base_anih, [good_cur], extra_chunks=[(b"LIST", b"fram")])
            )

        # Bad anih fields, AF_SEQUENCE missing seq, bad seq index, bad jif_rate, missing anih/fram
        bad_anihs = [
            (40, 1, 1, 8, 8, 32, 1, 8, ani_exporter.AF_ICON),
            (36, 0, 0, 8, 8, 32, 1, 8, ani_exporter.AF_ICON),
            (36, 1, 1, 8, 8, 24, 1, 8, ani_exporter.AF_ICON),
            (36, 1, 1, 8, 8, 32, 2, 8, ani_exporter.AF_ICON),
            (36, 1, 1, 8, 8, 32, 1, 0, ani_exporter.AF_ICON),
            (36, 1, 1, 8, 8, 32, 1, 8, 0),
            (36, 1, 1, 8, 8, 32, 1, 8, ani_exporter.AF_ICON | ani_exporter.AF_SEQUENCE),
        ]
        for vals in bad_anihs:
            with self.assertRaises(ani_exporter.AniExportError):
                ani_exporter.decode_ani_bytes(_make_raw_ani(vals, [good_cur]))

        seq_anih = (36, 1, 1, 8, 8, 32, 1, 8, ani_exporter.AF_ICON | ani_exporter.AF_SEQUENCE)
        with self.assertRaisesRegex(ani_exporter.AniExportError, "out of range"):
            ani_exporter.decode_ani_bytes(_make_raw_ani(seq_anih, [good_cur], seq=[5]))
        # seq present without AF_SEQUENCE must fail
        with self.assertRaisesRegex(ani_exporter.AniExportError, "AF_SEQUENCE"):
            ani_exporter.decode_ani_bytes(_make_raw_ani(base_anih, [good_cur], seq=[0]))
        # Missing anih (with valid fram) and missing fram (with valid anih)
        fram_only = b"LIST" + struct.pack("<I", 4 + 8 + len(good_cur)) + b"fram" + b"icon" + struct.pack("<I", len(good_cur)) + good_cur
        anih_only = b"anih" + struct.pack("<I", 36) + anih_payload
        for body in (b"ACON" + fram_only, b"ACON" + anih_only):
            with self.assertRaises(ani_exporter.AniExportError):
                ani_exporter.decode_ani_bytes(b"RIFF" + struct.pack("<I", len(body)) + body)
        # Odd-size chunk missing pad byte
        odd_body = b"ACON" + anih_only + fram_only + b"JUNK" + struct.pack("<I", 3) + b"abc"
        with self.assertRaises(ani_exporter.AniExportError):
            ani_exporter.decode_ani_bytes(b"RIFF" + struct.pack("<I", len(odd_body)) + odd_body)
        # Oversized bytearray rejected before copying
        with self.assertRaises(ani_exporter.AniExportError):
            ani_exporter.decode_ani_bytes(bytearray(ani_exporter.MAX_ANI_BYTES + 1))
        with self.assertRaises(ani_exporter.AniExportError):
            ani_exporter.decode_cur_bytes(bytearray(ani_exporter.MAX_ANI_BYTES + 1))
        # Bad CUR hotspot / bitcount / compression / biHeight
        with self.assertRaises(ani_exporter.AniExportError):
            ani_exporter.decode_cur_bytes(ani_writer.encode_cur(8, 8, good_rgba, hotspot_x=8, hotspot_y=0))
        bad_cur_bpp = bytearray(good_cur)
        struct.pack_into("<H", bad_cur_bpp, 22 + 14, 24)
        with self.assertRaises(ani_exporter.AniExportError):
            ani_exporter.decode_cur_bytes(bytes(bad_cur_bpp))
        bad_cur_comp = bytearray(good_cur)
        struct.pack_into("<I", bad_cur_comp, 22 + 16, 3)
        with self.assertRaises(ani_exporter.AniExportError):
            ani_exporter.decode_cur_bytes(bytes(bad_cur_comp))
        bad_cur_h = bytearray(good_cur)
        struct.pack_into("<i", bad_cur_h, 22 + 8, 8)
        with self.assertRaises(ani_exporter.AniExportError):
            ani_exporter.decode_cur_bytes(bytes(bad_cur_h))

        # Embedded NUL path, non-path None, Unicode Kelvin stem, reserved Windows stem
        with self.assertRaises(ani_exporter.AniExportError):
            ani_exporter.read_ani_file("bad\x00path.ani")
        with self.assertRaises(ani_exporter.AniExportError):
            ani_exporter.read_ani_file(None)  # type: ignore[arg-type]
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            src = root / "cur"
            src.mkdir()
            (src / "con.ANI").write_bytes(good_ani)
            with self.assertRaises(ani_exporter.AniExportError):
                ani_exporter.export_cursors(src, root / "a", root / "d")
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            src = root / "cur_u"
            src.mkdir()
            (src / "\u212a.ANI").write_bytes(good_ani)
            with self.assertRaises(ani_exporter.AniExportError):
                ani_exporter.export_cursors(src, root / "a", root / "d")
        # Multi-frame hotspot mismatch & expected_names mismatch
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            src = root / "cur_hs"
            src.mkdir()
            c0 = ani_writer.encode_cur(8, 8, good_rgba, 1, 1)
            c1 = ani_writer.encode_cur(8, 8, good_rgba, 2, 1)
            (src / "Normal.ANI").write_bytes(
                _make_raw_ani((36, 2, 2, 8, 8, 32, 1, 8, ani_exporter.AF_ICON), [c0, c1])
            )
            with self.assertRaises(ani_exporter.AniExportError):
                ani_exporter.export_cursors(src, root / "a", root / "d")
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            src = root / "cur_exp"
            src.mkdir()
            (src / "Normal.ANI").write_bytes(good_ani)
            with self.assertRaises(ani_exporter.AniExportError):
                ani_exporter.export_cursors(src, root / "a", root / "d", expected_names=["Normal", "Arrow"])
            with self.assertRaises(ani_exporter.AniExportError):
                ani_exporter.export_cursors(src, root / "a", root / "d", expected_names="Normal")
            with self.assertRaises(ani_exporter.AniExportError):
                ani_exporter.export_cursors(src, root / "a", root / "d", expected_names=123)  # type: ignore[arg-type]
            # Symlink rejection (mocked for cross-platform zero-skip test)
            with mock.patch.object(Path, "is_symlink", return_value=True):
                with self.assertRaises(ani_exporter.AniExportError):
                    ani_exporter.export_cursors(src, root / "a", root / "d")

    def test_dos_watchdog_subprocess(self):
        script = (
            "import struct\n"
            "from tools.asset_gen.export_godot import ani_exporter, media_exporter\n"
            "from tools.asset_gen.ini import gen_ini_core\n"
            "ani_cases = [\n"
            "  (b'RIFF' + struct.pack('<I', 12) + b'ACON' + b'anih' + struct.pack('<I', 0xFFFFFFFF), 'extends past container'),\n"
            "  (b'RIFF' + struct.pack('<I', 12) + b'ACON' + b'LIST' + struct.pack('<I', 0xFFFFFFF0), 'extends past container'),\n"
            "  (b'RIFF' + struct.pack('<I', 48) + b'ACON' + b'anih' + struct.pack('<I9I', 36, 36, 1000000, 1000000, 8, 8, 32, 1, 8, 1), 'out of range'),\n"
            "  (b'RIFF' + struct.pack('<I', 24) + b'ACON' + b'LIST' + struct.pack('<I', 12) + b'fram' + b'icon' + struct.pack('<I', 0xFFFFFFFF), 'extends past container'),\n"
            "]\n"
            "for i, (blob, needle) in enumerate(ani_cases):\n"
            "  try:\n"
            "    ani_exporter.decode_ani_bytes(blob)\n"
            "  except ani_exporter.AniExportError as exc:\n"
            "    if needle not in str(exc):\n"
            "      raise SystemExit(f'ani case {i} wrong error: {exc}')\n"
            "    continue\n"
            "  raise SystemExit(f'ani case {i} did not raise')\n"
            "try:\n"
            "  cur_bad = struct.pack('<HHHBBBBHHII', 0, 2, 1, 8, 8, 0, 0, 0, 0, 0xFFFFFFFF, 22) + b'\\x00' * 40\n"
            "  ani_exporter.decode_cur_bytes(cur_bad)\n"
            "  raise SystemExit('cur huge dib_size did not raise')\n"
            "except ani_exporter.AniExportError:\n"
            "  pass\n"
            "try:\n"
            "  wav_bad = b'RIFF' + struct.pack('<I', 52) + b'WAVEfmt ' + struct.pack('<I', 0xFFFFFFFF) + b'\\x00' * 40\n"
            "  media_exporter.validate_wav_bytes(wav_bad)\n"
            "  raise SystemExit('wav huge chunk did not raise')\n"
            "except media_exporter.MediaExportError:\n"
            "  pass\n"
            "try:\n"
            "  ttf_bad = b'\\x00\\x01\\x00\\x00' + struct.pack('>HHHH', 1, 16, 0, 0) + struct.pack('>4sIII', b'head', 0, 0xFFFFFFFF, 0xFFFFFFFF)\n"
            "  media_exporter.validate_ttf_bytes(ttf_bad)\n"
            "  raise SystemExit('ttf huge table did not raise')\n"
            "except media_exporter.MediaExportError:\n"
            "  pass\n"
            "try:\n"
            "  inis = dict(gen_ini_core.get_core_ini_files())\n"
            "  inis['Data/INI/AudioSettings.ini'] = inis['Data/INI/AudioSettings.ini'].replace('OutputRate = 44100', 'OutputRate = 1e99999999')\n"
            "  media_exporter.build_audio_events_data(ini_files=inis)\n"
            "  raise SystemExit('huge exponent INI did not raise')\n"
            "except media_exporter.MediaExportError:\n"
            "  pass\n"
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
            self.fail(f"DoS watchdog timed out: {exc}")
        self.assertEqual(proc.returncode, 0, proc.stderr + proc.stdout)


class TextureExporterTests(unittest.TestCase):
    def test_batch_export_and_mapped_images_parity_and_determinism(self):
        with tempfile.TemporaryDirectory(prefix="lc_tex_batch_") as td:
            root = Path(td)
            assets_in = root / "in"
            tex_in = assets_in / "Art" / "Textures"
            ter_in = assets_in / "Art" / "Terrain"
            mi_512 = assets_in / "Data" / "INI" / "MappedImages" / "TextureSize_512"
            mi_hand = assets_in / "Data" / "INI" / "MappedImages" / "HandCreated"
            for d in (tex_in, ter_in, mi_512, mi_hand):
                d.mkdir(parents=True, exist_ok=True)

            expected_tex = {
                "atlas_a.png": _make_tga_file(tex_in / "Atlas_A.tga", 64, 64, 32, seed=1, rle=False),
                "screen_bg.png": _make_tga_file(tex_in / "Screen_BG.tga", 32, 16, 24, seed=2, rle=True),
            }
            expected_ter = {
                f"terrain_{i}.png": _make_tga_file(ter_in / f"Terrain_{i}.tga", 16, 16, 24, seed=10 + i, rle=(i % 2 == 1))
                for i in range(6)
            }
            (mi_512 / "ui.ini").write_text(
                "MappedImage BtnOk\n"
                "  Texture = Atlas_A.tga\n"
                "  TextureWidth = 64\n"
                "  TextureHeight = 64\n"
                "  Coords = Left:2 Top:4 Right:34 Bottom:20\n"
                "  Status = NONE\n"
                "End\n",
                encoding="utf-8",
            )
            (mi_hand / "screens.ini").write_text(
                "MappedImage TitleCard\n"
                "  Texture = Screen_BG.tga\n"
                "  TextureWidth = 32\n"
                "  TextureHeight = 16\n"
                "  Coords = Left:0 Top:0 Right:32 Bottom:16\n"
                "  Status = NONE\n"
                "End\n",
                encoding="utf-8",
            )

            out_a_assets, out_a_data = root / "oa", root / "od"
            out_b_assets, out_b_data = root / "ob", root / "oe"
            res_a = texture_exporter.export_textures_and_mapped_images(assets_in, out_a_assets, out_a_data)
            res_b = texture_exporter.export_textures_and_mapped_images(assets_in, out_b_assets, out_b_data)

            self.assertEqual(res_a["textures_count"], 2)
            self.assertEqual(res_a["terrain_count"], 6)
            self.assertEqual(res_a["mapped_images_count"], 2)
            self.assertEqual(res_a["mapped_images_sha256"], res_b["mapped_images_sha256"])
            self.assertEqual(_tree_sha256_map(out_a_assets), _tree_sha256_map(out_b_assets))

            for png_name, orig_img in expected_tex.items():
                dec = image_codecs.decode_png_rgba((out_a_assets / "textures" / png_name).read_bytes())
                self.assertEqual(bytes(dec.pixels), bytes(orig_img.pixels))
            for png_name, orig_img in expected_ter.items():
                dec = image_codecs.decode_png_rgba((out_a_assets / "terrain" / png_name).read_bytes())
                self.assertEqual(bytes(dec.pixels), bytes(orig_img.pixels))

            raw_mi = (out_a_data / "mapped_images.data").read_bytes()
            self.assertIsNone(FORBIDDEN_TRADEMARK_RE.search(raw_mi.decode("utf-8")))
            parsed_mi = json.loads(raw_mi.decode("utf-8"))
            self.assertEqual([e["name"] for e in parsed_mi], ["BtnOk", "TitleCard"])

    def test_negative_cases(self):
        with tempfile.TemporaryDirectory(prefix="lc_tex_neg_") as td:
            root = Path(td)
            assets_in = root / "in"
            tex_in = assets_in / "Art" / "Textures"
            ter_in = assets_in / "Art" / "Terrain"
            mi_dir = assets_in / "Data" / "INI" / "MappedImages"
            for d in (tex_in, ter_in, mi_dir):
                d.mkdir(parents=True, exist_ok=True)
            _make_tga_file(tex_in / "atlas.tga", 16, 16, 32, seed=1)
            _make_tga_file(ter_in / "grass.tga", 16, 16, 24, seed=2)

            # Missing texture referenced by MappedImage
            (mi_dir / "a.ini").write_text(
                "MappedImage MissingTex\n"
                "  Texture = nope.tga\n"
                "  TextureWidth = 16\n"
                "  TextureHeight = 16\n"
                "  Coords = Left:0 Top:0 Right:8 Bottom:8\n"
                "End\n",
                encoding="utf-8",
            )
            with self.assertRaises(texture_exporter.TextureExportError):
                texture_exporter.export_textures_and_mapped_images(assets_in, root / "oa", root / "od")

            # Dimension mismatch
            (mi_dir / "a.ini").write_text(
                "MappedImage BadDims\n"
                "  Texture = atlas.tga\n"
                "  TextureWidth = 32\n"
                "  TextureHeight = 32\n"
                "  Coords = Left:0 Top:0 Right:8 Bottom:8\n"
                "End\n",
                encoding="utf-8",
            )
            with self.assertRaises(texture_exporter.TextureExportError):
                texture_exporter.export_textures_and_mapped_images(assets_in, root / "oa", root / "od")

            # Duplicate MappedImage across two files (exact and case-variant)
            (mi_dir / "a.ini").write_text(
                "MappedImage Dup\n"
                "  Texture = atlas.tga\n"
                "  TextureWidth = 16\n"
                "  TextureHeight = 16\n"
                "  Coords = Left:0 Top:0 Right:8 Bottom:8\n"
                "End\n",
                encoding="utf-8",
            )
            (mi_dir / "b.ini").write_text((mi_dir / "a.ini").read_text(encoding="utf-8"), encoding="utf-8")
            with self.assertRaises(texture_exporter.TextureExportError):
                texture_exporter.export_textures_and_mapped_images(assets_in, root / "oa", root / "od")
            (mi_dir / "b.ini").write_text(
                (mi_dir / "a.ini").read_text(encoding="utf-8").replace("Dup", "dup"),
                encoding="utf-8",
            )
            with self.assertRaises(texture_exporter.TextureExportError):
                texture_exporter.export_textures_and_mapped_images(assets_in, root / "oa", root / "od")

            # Reserved stem & corrupt TGA
            bad_dir = root / "bad_tex"
            bad_dir.mkdir()
            _make_tga_file(bad_dir / "nul.tga", 8, 8, 24, seed=1)
            with self.assertRaises(texture_exporter.TextureExportError):
                texture_exporter.export_tga_directory(bad_dir, root / "bad_out")

            corrupt_dir = root / "corrupt_tex"
            corrupt_dir.mkdir()
            _make_tga_file(corrupt_dir / "aaa.tga", 8, 8, 24, seed=1)
            (corrupt_dir / "zzz.tga").write_bytes(b"not a tga file")
            corrupt_out = root / "corrupt_out"
            with self.assertRaises(texture_exporter.TextureExportError):
                texture_exporter.export_tga_directory(corrupt_dir, corrupt_out)
            self.assertFalse((corrupt_out / "aaa.png").exists())

            # Unicode Kelvin stem, max_file_bytes exceeded/bool, non-UTF-8 INI, symlink rejection
            u_dir = root / "u_tex"
            u_dir.mkdir()
            _make_tga_file(u_dir / "\u212a.tga", 8, 8, 24, seed=1)
            with self.assertRaises(texture_exporter.TextureExportError):
                texture_exporter.export_tga_directory(u_dir, root / "u_out")
            with self.assertRaises(texture_exporter.TextureExportError):
                texture_exporter.export_tga_directory(tex_in, root / "b_out", max_file_bytes=True)  # type: ignore[arg-type]
            with self.assertRaises(texture_exporter.TextureExportError):
                texture_exporter.export_tga_directory(tex_in, root / "b_out", max_file_bytes=20)
            (mi_dir / "b.ini").unlink()
            (mi_dir / "a.ini").write_bytes(b"\xff\xfe\xfd")
            with self.assertRaises(texture_exporter.TextureExportError):
                texture_exporter.export_textures_and_mapped_images(assets_in, root / "oa", root / "od")
            with mock.patch.object(Path, "is_symlink", return_value=True):
                with self.assertRaises(texture_exporter.TextureExportError):
                    texture_exporter.export_tga_directory(tex_in, root / "sym_out")


class MediaExporterTests(unittest.TestCase):
    def _populate_full_audio_tree(self, assets_in: Path) -> None:
        snd_dir = assets_in / "Data" / "Audio" / "Sounds"
        sp_dir = assets_in / "Data" / "Audio" / "Speech" / "English"
        trk_dir = assets_in / "Data" / "Audio" / "Tracks"
        for d in (snd_dir, sp_dir, trk_dir):
            d.mkdir(parents=True, exist_ok=True)
        for idx, name in enumerate(gen_sfx.SFX_GENERATORS.keys()):
            (snd_dir / f"{name}.wav").write_bytes(_make_pcm_wav(samples=16 + (idx % 7)))
        for idx, (fac, arch, act) in enumerate(gen_voices.UNIT_LINES.keys()):
            (snd_dir / f"vo_{fac}_{arch}_{act}.wav").write_bytes(_make_pcm_wav(samples=24 + (idx % 5)))
        for idx, (eva_id, _text) in enumerate(gen_voices.EVA_LINES):
            (sp_dir / f"{eva_id}.wav").write_bytes(_make_pcm_wav(samples=32 + (idx % 9)))
        for idx, (fname, _kind, _fn) in enumerate(gen_music.TRACKS):
            (trk_dir / fname).write_bytes(_make_mp3_bytes(with_id3=(idx % 2 == 0)))

    def test_full_144_audio_tree_and_events_and_determinism(self):
        with tempfile.TemporaryDirectory(prefix="lc_media_") as td:
            root = Path(td)
            assets_in = root / "in"
            self._populate_full_audio_tree(assets_in)

            oa, od = root / "oa", root / "od"
            ob, oe = root / "ob", root / "oe"
            audio_a = media_exporter.export_audio_assets(assets_in, oa)
            audio_b = media_exporter.export_audio_assets(assets_in, ob)

            self.assertEqual(audio_a["total_files"], 144)
            self.assertEqual(audio_a["counts"], {"music": 10, "sfx": 61, "speech": 28, "voices": 45})
            self.assertEqual(_tree_sha256_map(oa), _tree_sha256_map(ob))

            avail = set(audio_a["files"].keys())
            ev_a = media_exporter.export_audio_events(od, available_audio_files=avail)
            ev_b = media_exporter.export_audio_events(oe, available_audio_files=avail)
            self.assertEqual(ev_a["audio_events_sha256"], ev_b["audio_events_sha256"])
            self.assertEqual(ev_a["sound_effects_count"], 111)
            self.assertEqual(ev_a["speech_count"], 28)
            self.assertEqual(ev_a["eva_count"], 53)
            self.assertEqual(ev_a["music_count"], 10)
            self.assertEqual(ev_a["misc_audio_count"], 36)

            raw_ev = (od / "audio_events.data").read_bytes()
            self.assertNotIn(b"\r", raw_ev)
            self.assertIsNone(FORBIDDEN_TRADEMARK_RE.search(raw_ev.decode("utf-8")))
            doc = json.loads(raw_ev.decode("utf-8"))
            self.assertEqual(doc["music"]["Menu_Theme"]["kind"], "menu")
            self.assertEqual(doc["music"]["Coalition_Combat_01"]["kind"], "combat")
            self.assertEqual(doc["settings"]["output_rate"], 44100)
            self.assertEqual(doc["settings"]["zoom_sound_volume_percent"], 50)
            self.assertEqual(doc["sound_effects"]["GUIClick"]["files"], ["audio/sfx/sfx_ui_click.wav"])
            self.assertTrue(doc["sound_effects"]["vo_coa_inf_sel"]["files"][0].startswith("audio/voices/"))

            # Verify verbatim byte copy on a representative file of each bucket
            src_sfx = (assets_in / "Data" / "Audio" / "Sounds" / "sfx_rifle.wav").read_bytes()
            self.assertEqual((oa / "audio" / "sfx" / "sfx_rifle.wav").read_bytes(), src_sfx)
            src_vo = (assets_in / "Data" / "Audio" / "Sounds" / "vo_coa_inf_sel.wav").read_bytes()
            self.assertEqual((oa / "audio" / "voices" / "vo_coa_inf_sel.wav").read_bytes(), src_vo)
            src_sp = (assets_in / "Data" / "Audio" / "Speech" / "English" / "eva_low_power.wav").read_bytes()
            self.assertEqual((oa / "audio" / "speech" / "eva_low_power.wav").read_bytes(), src_sp)
            src_mus = (assets_in / "Data" / "Audio" / "Tracks" / "Menu_Theme.mp3").read_bytes()
            self.assertEqual((oa / "audio" / "music" / "menu_theme.mp3").read_bytes(), src_mus)

    def test_audio_negative_and_xref_rejections(self):
        # Corrupt WAV: empty, zeroed, truncated, trailing garbage, non-PCM, duplicate fmt, unaligned data, oversized bytearray
        good_wav = _make_pcm_wav()
        non_pcm_fmt = struct.pack("<HHIIHH", 3, 1, 22050, 44100, 2, 16)
        non_pcm_body = b"WAVEfmt " + struct.pack("<I", 16) + non_pcm_fmt + b"data" + struct.pack("<I", 4) + b"\x00" * 4
        non_pcm_wav = b"RIFF" + struct.pack("<I", len(non_pcm_body)) + non_pcm_body
        dup_fmt_body = b"WAVEfmt " + struct.pack("<I", 16) + struct.pack("<HHIIHH", 1, 1, 22050, 44100, 2, 16) * 1 + b"fmt " + struct.pack("<I", 16) + struct.pack("<HHIIHH", 1, 1, 22050, 44100, 2, 16) + b"data" + struct.pack("<I", 4) + b"\x00" * 4
        dup_fmt_wav = b"RIFF" + struct.pack("<I", len(dup_fmt_body)) + dup_fmt_body
        unaligned_body = b"WAVEfmt " + struct.pack("<I", 16) + struct.pack("<HHIIHH", 1, 1, 22050, 44100, 2, 16) + b"data" + struct.pack("<I", 3) + b"\x00\x00\x00\x00"
        unaligned_wav = b"RIFF" + struct.pack("<I", len(unaligned_body)) + unaligned_body
        for bad_wav in (
            b"",
            b"RIFF" + b"\x00" * 40,
            good_wav[:-4],
            good_wav + b"GARBAGE",
            non_pcm_wav,
            dup_fmt_wav,
            unaligned_wav,
            bytearray(media_exporter.MAX_AUDIO_FILE_BYTES + 1),
        ):
            with self.assertRaises(media_exporter.MediaExportError):
                media_exporter.validate_wav_bytes(bad_wav)

        # Corrupt MP3: empty, zeroed, non-syncsafe byte (0x80), reserved layer, invalid bitrate, truncated post-ID3v2
        for bad_mp3 in (
            b"",
            b"\x00\x00\x00\x00",
            b"ID3\x03\x00\x00\x00\x00\x00\x80" + b"\x00" * 200,
            b"\xff\xe0\x90\x00",
            b"\xff\xfb\xf0\x00",
            b"ID3\x04\x00\x00\x00\x00\x00\x00\xff\xfb",
            bytearray(media_exporter.MAX_AUDIO_FILE_BYTES + 1),
        ):
            with self.assertRaises(media_exporter.MediaExportError):
                media_exporter.validate_mp3_bytes(bad_mp3)

        # Valid ID3v2.4 with 10-byte footer flag (0x10)
        id3v24_footer = b"ID3\x04\x00\x10\x00\x00\x00\x00" + b"3DI\x04\x00\x10\x00\x00\x00\x00" + b"\xff\xfb\x90\x00" + b"\x00" * 16
        media_exporter.validate_mp3_bytes(id3v24_footer)

        # Invalid available_audio_files types & missing entry
        for bad_avail in (set(), 123, "audio/sfx/sfx_ui_click.wav", [123]):
            with self.assertRaises(media_exporter.MediaExportError):
                media_exporter.build_audio_events_data(available_audio_files=bad_avail)  # type: ignore[arg-type]

        # Negative Default* blocks rejected even when overridden
        for ini_key in ("Data/INI/Default/SoundEffects.ini", "Data/INI/Default/Speech.ini", "Data/INI/Default/Music.ini"):
            mut_def = dict(gen_ini_core.get_core_ini_files())
            mut_def[ini_key] = mut_def[ini_key].replace("Volume = 80", "Volume = -5").replace("Volume = 90", "Volume = -5").replace("Volume = 60", "Volume = -5")
            with self.assertRaises(media_exporter.MediaExportError):
                media_exporter.build_audio_events_data(ini_files=mut_def)

        # Broken EVA -> speech ref
        inis = dict(gen_ini_core.get_core_ini_files())
        inis["Data/INI/Eva.ini"] = inis["Data/INI/Eva.ini"].replace("eva_low_power", "eva_nonexistent")
        with self.assertRaises(media_exporter.MediaExportError):
            media_exporter.build_audio_events_data(ini_files=inis)

        # Broken MiscAudio -> sound_effects ref & case-variant dup in MiscAudio
        inis2 = dict(gen_ini_core.get_core_ini_files())
        inis2["Data/INI/MiscAudio.ini"] = inis2["Data/INI/MiscAudio.ini"].replace("sfx_radar_alert", "sfx_missing")
        with self.assertRaises(media_exporter.MediaExportError):
            media_exporter.build_audio_events_data(ini_files=inis2)
        inis_misc_dup = dict(gen_ini_core.get_core_ini_files())
        inis_misc_dup["Data/INI/MiscAudio.ini"] = inis_misc_dup["Data/INI/MiscAudio.ini"].replace(
            "GUIClickSound = sfx_ui_click", "GUIClickSound = sfx_ui_click\n  guiclicksound = sfx_ui_click"
        )
        with self.assertRaises(media_exporter.MediaExportError):
            media_exporter.build_audio_events_data(ini_files=inis_misc_dup)

        # Case-variant duplicate key, missing SoundsExtension, non-ASCII digits, negative/inverted bounds
        base_inis = gen_ini_core.get_core_ini_files()
        bad_settings_muts = [
            ("OutputRate = 44100", "OutputRate = 44100\n  outputrate = 44100"),
            ("OutputRate = 44100", "OutputRate = \u0664\u0664\u0661\u0660\u0660"),
            ("OutputRate = 44100", "OutputRate = \uff14\uff14\uff11\uff10\uff10"),
            ("OutputRate = 44100", "OutputRate = -44100"),
            ("GlobalMinRange = 150", "GlobalMinRange = 900"),
            ("  SoundsExtension = wav\n", ""),
        ]
        for old, new in bad_settings_muts:
            mut = dict(base_inis)
            mut["Data/INI/AudioSettings.ini"] = mut["Data/INI/AudioSettings.ini"].replace(old, new)
            with self.assertRaises(media_exporter.MediaExportError):
                media_exporter.build_audio_events_data(ini_files=mut)

        # Case-variant duplicate AudioEvent name & negative volume
        inis_dup_ev = dict(base_inis)
        inis_dup_ev["Data/INI/SoundEffects.ini"] += "\nAudioEvent guiclick\n  Sounds = sfx_ui_click\n  Volume = 80\nEnd\n"
        with self.assertRaises(media_exporter.MediaExportError):
            media_exporter.build_audio_events_data(ini_files=inis_dup_ev)
        inis_neg_vol = dict(base_inis)
        inis_neg_vol["Data/INI/SoundEffects.ini"] = inis_neg_vol["Data/INI/SoundEffects.ini"].replace("Volume = 85", "Volume = -5", 1)
        with self.assertRaises(media_exporter.MediaExportError):
            media_exporter.build_audio_events_data(ini_files=inis_neg_vol)

        # Extensionless Music.ini filename still resolves kind via canonical_fn; unknown fails
        inis_extless = dict(base_inis)
        inis_extless["Data/INI/Music.ini"] = inis_extless["Data/INI/Music.ini"].replace("Filename = Menu_Theme.mp3", "Filename = Menu_Theme")
        doc_extless = media_exporter.build_audio_events_data(ini_files=inis_extless)
        self.assertEqual(doc_extless["music"]["Menu_Theme"]["kind"], "menu")  # type: ignore[index]
        self.assertEqual(doc_extless["music"]["Menu_Theme"]["filename"], "menu_theme.mp3")  # type: ignore[index]
        inis_bad_mus = dict(base_inis)
        inis_bad_mus["Data/INI/Music.ini"] = inis_bad_mus["Data/INI/Music.ini"].replace("Filename = Menu_Theme.mp3", "Filename = typo_track.mp3")
        with self.assertRaises(media_exporter.MediaExportError):
            media_exporter.build_audio_events_data(ini_files=inis_bad_mus)

        # Invalid data_out path raises MediaExportError instead of raw TypeError
        with self.assertRaises(media_exporter.MediaExportError):
            media_exporter.export_audio_events(None)  # type: ignore[arg-type]

        # Symlink, Kelvin stem, and no-partial-output on corrupt WAV in audio directory
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            self._populate_full_audio_tree(root / "in")
            with mock.patch.object(Path, "is_symlink", return_value=True):
                with self.assertRaises(media_exporter.MediaExportError):
                    media_exporter.export_audio_assets(root / "in", root / "out")
            bad_wav_path = root / "in" / "Data" / "Audio" / "Sounds" / "zzz_bad.wav"
            bad_wav_path.write_bytes(b"not a wav")
            partial_out = root / "partial_out"
            with self.assertRaises(media_exporter.MediaExportError):
                media_exporter.export_audio_assets(root / "in", partial_out)
            self.assertFalse(partial_out.exists())
            bad_wav_path.unlink()
            (root / "in" / "Data" / "Audio" / "Sounds" / "\u212a.wav").write_bytes(good_wav)
            with self.assertRaises(media_exporter.MediaExportError):
                media_exporter.export_audio_assets(root / "in", root / "out")

    def test_fonts_and_licenses_export_and_negatives(self):
        with tempfile.TemporaryDirectory(prefix="lc_fonts_") as td:
            root = Path(td)
            fdir = root / "fonts_src"
            fdir.mkdir()
            (fdir / "DejaVuSans.ttf").write_bytes(_make_fake_sfnt(b"\x00\x01\x00\x00"))
            (fdir / "DejaVuSans-Bold.ttf").write_bytes(_make_fake_sfnt(b"OTTO"))
            (fdir / "DejaVuSansMono.ttf").write_bytes(_make_fake_sfnt(b"true"))

            oa, ol = root / "oa", root / "ol"
            ob, om = root / "ob", root / "om"
            res_a = media_exporter.export_fonts_and_licenses(
                oa, ol, font_search_dirs=[fdir], require_all_fonts=True
            )
            res_b = media_exporter.export_fonts_and_licenses(
                ob, om, font_search_dirs=[fdir], require_all_fonts=True
            )
            self.assertEqual(res_a["fonts_count"], 3)
            self.assertEqual(res_a["license_sha256"], res_b["license_sha256"])
            self.assertEqual(_tree_sha256_map(oa), _tree_sha256_map(ob))

            lic_bytes = (ol / "LICENSE-DejaVu.txt").read_bytes()
            self.assertNotIn(b"\r", lic_bytes)
            self.assertIn(b"Bitstream Vera", lic_bytes)
            self.assertIsNone(FORBIDDEN_TRADEMARK_RE.search(lic_bytes.decode("utf-8")))

            # Missing required font & require_all_fonts with partial dir
            empty = root / "empty"
            empty.mkdir()
            with self.assertRaises(media_exporter.MediaExportError):
                media_exporter.export_fonts_and_licenses(root / "oc", root / "on", font_search_dirs=[empty])
            partial = root / "partial"
            partial.mkdir()
            (partial / "DejaVuSans.ttf").write_bytes(_make_fake_sfnt(b"\x00\x01\x00\x00"))
            with self.assertRaises(media_exporter.MediaExportError):
                media_exporter.export_fonts_and_licenses(
                    root / "op", root / "oq", font_search_dirs=[partial], require_all_fonts=True
                )

            # Bad SFNT magic, truncated table dir, out-of-bounds table record, oversized bytearray
            oob_table_ttf = b"\x00\x01\x00\x00" + struct.pack(">HHHH", 1, 16, 0, 0) + struct.pack(">4sIII", b"head", 0, 9999, 500)
            for bad_ttf in (
                b"",
                b"NOTF" + b"\x00" * 16,
                b"\x00\x01\x00\x00\x00\x05" + b"\x00" * 10,
                oob_table_ttf,
                bytearray(media_exporter.MAX_FONT_FILE_BYTES + 1),
            ):
                with self.assertRaises(media_exporter.MediaExportError):
                    media_exporter.validate_ttf_bytes(bad_ttf)

            # license_source: CRLF normalized to LF; empty / NUL / non-UTF-8 / embedded NUL path rejected
            crlf_lic = root / "crlf.txt"
            crlf_lic.write_bytes(b"Line1\r\nLine2")
            media_exporter.export_fonts_and_licenses(
                root / "ol1", root / "ol2", font_search_dirs=[fdir], license_source=crlf_lic
            )
            self.assertEqual((root / "ol2" / "LICENSE-DejaVu.txt").read_bytes(), b"Line1\nLine2\n")
            empty_lic = root / "empty.txt"
            empty_lic.write_bytes(b"")
            nul_lic = root / "nul.txt"
            nul_lic.write_bytes(b"abc\x00def")
            bad_utf8_lic = root / "bad.txt"
            bad_utf8_lic.write_bytes(b"\xff\xfe")
            for bad_lic in (empty_lic, nul_lic, bad_utf8_lic, Path("bad\x00lic")):
                with self.assertRaises(media_exporter.MediaExportError):
                    media_exporter.export_fonts_and_licenses(
                        root / "ox", root / "oy", font_search_dirs=[fdir], license_source=bad_lic
                    )
            for bad_dirs in ("/usr/share/fonts", 123):
                with self.assertRaises(media_exporter.MediaExportError):
                    media_exporter.export_fonts_and_licenses(
                        root / "ox", root / "oy", font_search_dirs=bad_dirs  # type: ignore[arg-type]
                    )


if __name__ == "__main__":
    unittest.main()
