# SPDX-License-Identifier: GPL-3.0-or-later
"""Independent verification of hash-locked INC-C2 golden oracles (stdlib only, 0 skips)."""

from __future__ import annotations

import hashlib
import json
import struct
import tempfile
import unittest
import zlib
from pathlib import Path

from tools.asset_gen.formats import tga_writer
from tools.asset_gen.godot_port import gen_c2_oracles, ini_reader

REPO_ROOT = Path(__file__).resolve().parents[4]

EXPECTED_C2_COUNTS = {
    "tga_cases": 11,
    "tga_negative": 18,
    "png_cases": 3,
    "png_negative": 25,
    "mi_positive": 6,
    "mi_negative": 27,
}

MAX_DIM = 16384
MAX_PIXELS = 16_000_000


def _paeth(a: int, b: int, c: int) -> int:
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    if pb <= pc:
        return b
    return c


def independent_decode_png(raw: bytes) -> bytes:
    """Independent PNG reader implementing only C2 spec rules (used to self-check oracle)."""
    if not isinstance(raw, (bytes, bytearray)) or len(raw) < 8 or raw[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("bad PNG signature")
    pos = 8
    n = len(raw)
    seen_ihdr = False
    seen_plte = False
    seen_idat = False
    idat_closed = False
    seen_iend = False
    idat_parts = []
    width = height = channels = 0
    while pos < n:
        if pos + 12 > n:
            raise ValueError("truncated chunk header")
        (length,) = struct.unpack_from(">I", raw, pos)
        ctype = raw[pos + 4 : pos + 8]
        if not all((65 <= b <= 90) or (97 <= b <= 122) for b in ctype):
            raise ValueError("non-alpha chunk type")
        end_data = pos + 8 + length
        end_chunk = end_data + 4
        if end_chunk > n:
            raise ValueError("truncated chunk payload")
        data = raw[pos + 8 : end_data]
        (crc_stored,) = struct.unpack_from(">I", raw, end_data)
        if (zlib.crc32(ctype + data) & 0xFFFFFFFF) != crc_stored:
            raise ValueError("CRC mismatch")
        pos = end_chunk

        if not seen_ihdr:
            if ctype != b"IHDR":
                raise ValueError("first chunk not IHDR")
            if length != 13:
                raise ValueError("IHDR length != 13")
            width, height, bd, ct, cm, fm, im = struct.unpack(">IIBBBBB", data)
            if width == 0 or height == 0 or width > MAX_DIM or height > MAX_DIM or width * height > MAX_PIXELS:
                raise ValueError("bad dims")
            if bd != 8 or ct not in (2, 6) or cm != 0 or fm != 0 or im != 0:
                raise ValueError("unsupported IHDR format")
            channels = 4 if ct == 6 else 3
            seen_ihdr = True
            continue
        if ctype == b"IHDR":
            raise ValueError("duplicate IHDR")
        if ctype == b"IEND":
            if length != 0:
                raise ValueError("IEND length != 0")
            seen_iend = True
            break
        if ctype == b"IDAT":
            if idat_closed:
                raise ValueError("non-consecutive IDAT")
            seen_idat = True
            idat_parts.append(data)
            continue
        if ctype == b"PLTE":
            if seen_plte or seen_idat or length == 0 or length % 3 != 0 or length > 768:
                raise ValueError("invalid PLTE length or placement")
            seen_plte = True
            continue
        if seen_idat:
            idat_closed = True
        if ctype == b"tRNS":
            raise ValueError("tRNS transparency-key chunk unsupported in C2 subset")
        # Unknown critical chunk check (PLTE allowed for truecolor).
        if 65 <= ctype[0] <= 90:
            raise ValueError(f"unknown critical chunk {ctype!r}")

    if not seen_iend or not seen_idat:
        raise ValueError("missing IEND or IDAT")

    expected_raw = (width * channels + 1) * height
    d = zlib.decompressobj()
    decomp = d.decompress(b"".join(idat_parts), expected_raw + 1)
    if len(decomp) != expected_raw or d.unconsumed_tail or not d.eof or d.unused_data:
        raise ValueError("decompressed size/stream mismatch")

    stride = width * channels
    out = bytearray(width * height * channels)
    prev = bytes(stride)
    for y in range(height):
        off = y * (stride + 1)
        ft = decomp[off]
        if ft > 4:
            raise ValueError(f"bad filter {ft}")
        line = bytearray(decomp[off + 1 : off + 1 + stride])
        for x in range(stride):
            a = line[x - channels] if x >= channels else 0
            b = prev[x]
            c = prev[x - channels] if x >= channels else 0
            v = line[x]
            if ft == 1:
                v = (v + a) & 0xFF
            elif ft == 2:
                v = (v + b) & 0xFF
            elif ft == 3:
                v = (v + ((a + b) // 2)) & 0xFF
            elif ft == 4:
                v = (v + _paeth(a, b, c)) & 0xFF
            line[x] = v
        out[y * stride : (y + 1) * stride] = line
        prev = bytes(line)

    if channels == 4:
        return bytes(out)
    rgba = bytearray(width * height * 4)
    for i in range(width * height):
        rgba[i * 4 : i * 4 + 3] = out[i * 3 : i * 3 + 3]
        rgba[i * 4 + 3] = 255
    return bytes(rgba)


def independent_check_tga_rules(b: bytes) -> None:
    """Validate TGA against C2 structural rules (raises ValueError on any violation)."""
    if len(b) < 18:
        raise ValueError("short header")
    (id_len, cmap_type, img_type, _cf, _cl, _cb, _ox, _oy, w, h, bpp, desc) = struct.unpack_from(
        "<BBBHHBHHHHBB", b, 0
    )
    if cmap_type != 0 or img_type not in (2, 10) or bpp not in (24, 32):
        raise ValueError("unsupported TGA type/bpp/cmap")
    if desc & 0xC0:
        raise ValueError("interleaved TGA")
    if w == 0 or h == 0 or w > MAX_DIM or h > MAX_DIM or w * h > MAX_PIXELS:
        raise ValueError("bad TGA dims")
    bpp_bytes = bpp // 8
    pos = 18 + id_len
    total = w * h
    out = bytearray(total * 4)
    count_done = 0
    if img_type == 2:
        if pos + total * bpp_bytes > len(b):
            raise ValueError("truncated uncompressed data")
        idx = 0
        while idx < total:
            fy, fx = divmod(idx, w)
            y = fy if (desc & 0x20) else (h - 1 - fy)
            x = (w - 1 - fx) if (desc & 0x10) else fx
            di = (y * w + x) * 4
            out[di] = b[pos + 2]
            out[di + 1] = b[pos + 1]
            out[di + 2] = b[pos]
            out[di + 3] = b[pos + 3] if bpp_bytes == 4 else 255
            pos += bpp_bytes
            idx += 1
        return
    while count_done < total:
        if pos >= len(b):
            raise ValueError("truncated RLE header")
        pkt = b[pos]
        pos += 1
        cnt = (pkt & 0x7F) + 1
        if count_done + cnt > total:
            raise ValueError("RLE overrun")
        if pkt & 0x80:
            if pos + bpp_bytes > len(b):
                raise ValueError("truncated RLE run pixel")
            px_b, px_g, px_r = b[pos], b[pos + 1], b[pos + 2]
            px_a = b[pos + 3] if bpp_bytes == 4 else 255
            pos += bpp_bytes
            for _ in range(cnt):
                fy, fx = divmod(count_done, w)
                y = fy if (desc & 0x20) else (h - 1 - fy)
                x = (w - 1 - fx) if (desc & 0x10) else fx
                di = (y * w + x) * 4
                out[di:di + 4] = bytes((px_r, px_g, px_b, px_a))
                count_done += 1
        else:
            if pos + cnt * bpp_bytes > len(b):
                raise ValueError("truncated RLE raw packet")
            for _ in range(cnt):
                fy, fx = divmod(count_done, w)
                y = fy if (desc & 0x20) else (h - 1 - fy)
                x = (w - 1 - fx) if (desc & 0x10) else fx
                di = (y * w + x) * 4
                out[di] = b[pos + 2]
                out[di + 1] = b[pos + 1]
                out[di + 2] = b[pos]
                out[di + 3] = b[pos + 3] if bpp_bytes == 4 else 255
                pos += bpp_bytes
                count_done += 1


class C2OracleTests(unittest.TestCase):
    def test_c2_locked_files_hashes_and_generator_freshness(self):
        lock = json.loads((REPO_ROOT / "docs/godot-port/LOCKED_ORACLES.json").read_text(encoding="utf-8"))
        for rel in (
            "tools/asset_gen/godot_port/gen_c2_oracles.py",
            "docs/godot-port/oracles/inc_c2_oracles.json",
        ):
            self.assertIn(rel, lock["files"])
            self.assertEqual(
                hashlib.sha256((REPO_ROOT / rel).read_bytes()).hexdigest(),
                lock["files"][rel],
                f"hash mismatch for {rel}",
            )
        fresh = gen_c2_oracles.build_oracle_payloads()[gen_c2_oracles.ORACLE_REL]
        self.assertEqual((REPO_ROOT / gen_c2_oracles.ORACLE_REL).read_bytes(), fresh)
        raw = (REPO_ROOT / gen_c2_oracles.ORACLE_REL).read_bytes()
        self.assertNotIn(b"\r", raw)

    def test_tga_oracle_positive_and_negative_validity(self):
        doc = json.loads((REPO_ROOT / gen_c2_oracles.ORACLE_REL).read_text(encoding="utf-8"))
        self.assertEqual({k: len(v) for k, v in doc.items() if isinstance(v, list) and k != "schema_version"}, {
            k: v for k, v in doc["counts"].items()
        })
        self.assertEqual(doc["counts"], EXPECTED_C2_COUNTS)

        for case in doc["tga_cases"]:
            raw_tga = bytes.fromhex(case["tga_hex"])
            exp_rgba = bytes.fromhex(case["expected_rgba_hex"])
            self.assertEqual(len(exp_rgba), case["width"] * case["height"] * 4)
            independent_check_tga_rules(raw_tga)  # must not raise
            # Cross-check against pre-existing legacy load_tga where horizontal origin is standard left:
            desc = raw_tga[17]
            if not (desc & 0x10):
                with tempfile.TemporaryDirectory() as td:
                    p = Path(td) / "t.tga"
                    p.write_bytes(raw_tga)
                    legacy = tga_writer.load_tga(p)
                self.assertEqual(bytes(legacy.pixels), exp_rgba, f"legacy load_tga mismatch on {case['name']}")
            expected_png_sha = hashlib.sha256(
                tga_writer.ImageRGBA(case["width"], case["height"], bytearray(exp_rgba)).to_png_bytes()
            ).hexdigest()
            self.assertEqual(case["expected_png_sha256"], expected_png_sha)

        for neg in doc["tga_negative"]:
            raw_tga = bytes.fromhex(neg["tga_hex"])
            with self.assertRaises(ValueError, msg=f"negative TGA case unexpectedly valid: {neg['name']}"):
                independent_check_tga_rules(raw_tga)

    def test_png_oracle_positive_and_negative_validity(self):
        doc = json.loads((REPO_ROOT / gen_c2_oracles.ORACLE_REL).read_text(encoding="utf-8"))
        for case in doc["png_cases"]:
            raw_png = bytes.fromhex(case["png_hex"])
            decoded = independent_decode_png(raw_png)
            self.assertEqual(decoded.hex(), case["expected_rgba_hex"], f"PNG decode mismatch on {case['name']}")
            self.assertEqual(len(decoded), case["width"] * case["height"] * 4)
        for neg in doc["png_negative"]:
            raw_png = bytes.fromhex(neg["png_hex"])
            with self.assertRaises(
                (ValueError, zlib.error, struct.error),
                msg=f"negative PNG case unexpectedly decoded: {neg['name']}",
            ):
                independent_decode_png(raw_png)

    def test_mapped_images_oracle_validity_and_production_ini_reader_compat(self):
        doc = json.loads((REPO_ROOT / gen_c2_oracles.ORACLE_REL).read_text(encoding="utf-8"))
        for case in doc["mi_positive"]:
            parsed = gen_c2_oracles.parse_mapped_images_ref(
                case["ini_text"], case["available_textures"], case["texture_dir"]
            )
            expected_text = json.dumps(parsed, sort_keys=True, separators=(",", ":"), ensure_ascii=True)
            self.assertEqual(expected_text, case["expected_data_utf8"])
            self.assertEqual(len(parsed), case["expected_count"])
            # Cross-check production Phase 0 ini_reader also parses positive blocks with matching values:
            blocks = [
                b for b in ini_reader.parse_ini(case["ini_text"]) if b.type.lower() == "mappedimage"
            ]
            self.assertEqual(len(blocks), case["expected_count"])
            by_name = {b.name: b for b in blocks}
            for entry in parsed:
                blk = by_name[entry["name"]]
                tw_raw = blk.get("TextureWidth") or blk.get("texturewidth")
                self.assertEqual(int(tw_raw), entry["texture_width"])
                self.assertIsNotNone(blk.get("Coords") or blk.get("coords"))

        for neg in doc["mi_negative"]:
            with self.assertRaises(ValueError, msg=f"negative MI case valid in ref parser: {neg['name']}"):
                gen_c2_oracles.parse_mapped_images_ref(
                    neg["ini_text"], neg["available_textures"], neg["texture_dir"]
                )


if __name__ == "__main__":
    unittest.main()
