# SPDX-License-Identifier: GPL-3.0-or-later
"""Tests for pure-stdlib TGA/PNG codecs and MappedImage export (INC-C2)."""

from __future__ import annotations

import hashlib
import json
import random
import struct
import tempfile
import tracemalloc
import unittest
import zlib
from pathlib import Path

from tools.asset_gen.export_godot.image_codecs import (
    MAX_IMAGE_DIM,
    MAX_IMAGE_PIXELS,
    PngDecodeError,
    TgaDecodeError,
    decode_png_rgba,
    decode_tga_bytes,
    encode_png_rgba,
    tga_bytes_to_png_bytes,
)
from tools.asset_gen.export_godot.mapped_images import (
    MappedImageError,
    mapped_images_to_data_json,
    parse_mapped_images,
)
from tools.asset_gen.formats import tga_writer
from tools.asset_gen.godot_port import gen_c2_oracles
from tools.asset_gen.tests.godot_port.test_c2_oracle import (
    EXPECTED_C2_COUNTS,
    independent_check_tga_rules,
    independent_decode_png,
)

REPO_ROOT = Path(__file__).resolve().parents[4]
ORACLE_PATH = REPO_ROOT / "docs" / "godot-port" / "oracles" / "inc_c2_oracles.json"
PNG_SIG = b"\x89PNG\r\n\x1a\n"


def _load_oracle() -> dict:
    return json.loads(ORACLE_PATH.read_text(encoding="utf-8"))


def _pattern_image(width: int, height: int, seed: int = 0) -> tga_writer.ImageRGBA:
    img = tga_writer.ImageRGBA.new(width, height, (0, 0, 0, 0))
    for y in range(height):
        for x in range(width):
            r = (x * 37 + y * 13 + seed * 7 + 5) & 0xFF
            g = (x * 11 + y * 53 + seed * 3 + 9) & 0xFF
            b = (x * 97 + y * 29 + seed * 5 + 17) & 0xFF
            a = (x * 19 + y * 41 + seed * 11 + 23) & 0xFF
            img.set_pixel(x, y, (r, g, b, a))
    return img


def _stream_pixels(
    img: tga_writer.ImageRGBA, top_origin: bool, right_origin: bool
) -> list[bytes]:
    pixels: list[bytes] = []
    for fy in range(img.height):
        y = fy if top_origin else (img.height - 1 - fy)
        for fx in range(img.width):
            x = (img.width - 1 - fx) if right_origin else fx
            r, g, b, a = img.get_pixel(x, y)
            pixels.append(bytes((b, g, r, a)))
    return pixels


def _rle_encode_packets(pixels: list[bytes]) -> bytes:
    out = bytearray()
    i = 0
    n = len(pixels)
    while i < n:
        run = 1
        while i + run < n and pixels[i + run] == pixels[i] and run < 128:
            run += 1
        if run >= 3:
            out.append(0x80 | (run - 1))
            out.extend(pixels[i])
            i += run
            continue
        start = i
        while i < n and i - start < 128:
            if i + 2 < n and pixels[i] == pixels[i + 1] == pixels[i + 2]:
                break
            i += 1
        if i == start:
            i += 1
        count = i - start
        out.append(count - 1)
        for p in pixels[start:i]:
            out.extend(p)
    return bytes(out)


def _encode_tga(
    img: tga_writer.ImageRGBA,
    img_type: int,
    bits: int,
    top_origin: bool = False,
    right_origin: bool = False,
    id_bytes: bytes = b"",
) -> bytes:
    descriptor = (0x20 if top_origin else 0x00) | (0x10 if right_origin else 0x00)
    if bits == 32:
        descriptor |= 0x08
    header = struct.pack(
        "<BBBHHBHHHHBB",
        len(id_bytes),
        0,
        img_type,
        0,
        0,
        0,
        0,
        0,
        img.width,
        img.height,
        bits,
        descriptor,
    )
    bytes_pp = bits // 8
    pixels = [p[:bytes_pp] for p in _stream_pixels(img, top_origin, right_origin)]
    if img_type == 2:
        body = b"".join(pixels)
    else:
        body = _rle_encode_packets(pixels)
    return header + id_bytes + body


def _png_chunk(chunk_type: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(chunk_type + data) & 0xFFFFFFFF
    return (
        struct.pack(">I", len(data))
        + chunk_type
        + data
        + struct.pack(">I", crc)
    )


def _build_png_exact(
    width: int,
    height: int,
    channels: int,
    raw_scanlines: bytes,
    split_idat: bool = False,
) -> bytes:
    color_type = 6 if channels == 4 else 2
    ihdr = struct.pack(">IIBBBBB", width, height, 8, color_type, 0, 0, 0)
    compressed = zlib.compress(raw_scanlines, 6)
    if split_idat and len(compressed) > 2:
        mid = len(compressed) // 2
        idat = _png_chunk(b"IDAT", compressed[:mid]) + _png_chunk(
            b"IDAT", compressed[mid:]
        )
    else:
        idat = _png_chunk(b"IDAT", compressed)
    return (
        PNG_SIG
        + _png_chunk(b"IHDR", ihdr)
        + idat
        + _png_chunk(b"IEND", b"")
    )


def _paeth_pred(a: int, b: int, c: int) -> int:
    p = a + b - c
    pa = abs(p - a)
    pb = abs(p - b)
    pc = abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    if pb <= pc:
        return b
    return c


def _filter_scanline(
    row: bytes, prev: bytes, channels: int, ft: int
) -> bytes:
    out = bytearray()
    out.append(ft)
    for x in range(len(row)):
        v = row[x]
        a = row[x - channels] if x >= channels else 0
        b = prev[x]
        c = prev[x - channels] if x >= channels else 0
        if ft == 0:
            f = v
        elif ft == 1:
            f = (v - a) & 0xFF
        elif ft == 2:
            f = (v - b) & 0xFF
        elif ft == 3:
            f = (v - ((a + b) // 2)) & 0xFF
        elif ft == 4:
            f = (v - _paeth_pred(a, b, c)) & 0xFF
        else:
            raise ValueError(f"bad filter type {ft}")
        out.append(f)
    return bytes(out)


def _build_filtered_png(
    width: int,
    height: int,
    channels: int,
    pixel_bytes: bytes,
    filter_types: list[int],
    split_idat: bool = False,
) -> bytes:
    stride = width * channels
    raw = bytearray()
    prev = bytes(stride)
    for y in range(height):
        row = pixel_bytes[y * stride : (y + 1) * stride]
        ft = filter_types[y % len(filter_types)]
        raw.extend(_filter_scanline(row, prev, channels, ft))
        prev = row
    return _build_png_exact(width, height, channels, bytes(raw), split_idat=split_idat)


def _mutate_tga_bytes(rng: random.Random, base: bytes, prefix_bias: bool) -> bytes:
    b = bytearray(base)
    op = rng.randrange(5)
    if op == 0:
        return bytes(b[: rng.randrange(0, len(b) + 1)])
    if op == 1:
        if not b:
            return b""
        span = min(40, len(b)) if prefix_bias else len(b)
        idx = rng.randrange(span)
        b[idx] ^= 1 << rng.randrange(8)
        return bytes(b)
    if op == 2:
        if len(b) < 12:
            return bytes(b)
        choices = [0, 1, 2, 3, 4, 7, 8, 16, 32, 64, 977, 16384, 16385, 65535]
        struct.pack_into("<HH", b, 12, rng.choice(choices), rng.choice(choices))
        return bytes(b)
    if op == 3:
        if not b:
            return b"\x00"
        span = min(40, len(b)) if prefix_bias else len(b)
        pos = rng.randrange(span)
        count = rng.randrange(1, 5)
        replacement = bytes(rng.randrange(256) for _ in range(count))
        if rng.randrange(2):
            b[pos : pos + count] = replacement
        else:
            b[pos:pos] = replacement
        if len(b) > 2048:
            del b[2048:]
        return bytes(b)
    if len(b) <= 18:
        return bytes(b)
    if rng.randrange(2):
        idx = rng.randrange(0, 18)
        b[idx] = rng.randrange(256)
        return bytes(b)
    cut = rng.randrange(17, len(b) + 1)
    return bytes(b[:cut])


def _mutate_png_idat_recompute_crc(rng: random.Random, raw: bytes) -> bytes:
    b = bytearray(raw)
    pos = 8
    n = len(b)
    idat_chunks: list[tuple[int, int, int]] = []
    while pos + 12 <= n:
        (length,) = struct.unpack_from(">I", b, pos)
        ctype = bytes(b[pos + 4 : pos + 8])
        end_data = pos + 8 + length
        end_chunk = end_data + 4
        if end_chunk > n:
            break
        if ctype == b"IDAT" and length > 0:
            idat_chunks.append((pos + 8, length, end_data))
        pos = end_chunk
    if not idat_chunks:
        return raw
    data_pos, length, end_data = rng.choice(idat_chunks)
    count = rng.randrange(1, min(4, length) + 1)
    offset = data_pos + rng.randrange(0, max(1, length - count + 1))
    for i in range(count):
        if offset + i < data_pos + length:
            b[offset + i] ^= rng.randrange(1, 256)
    crc = zlib.crc32(bytes(b[data_pos - 4 : end_data])) & 0xFFFFFFFF
    struct.pack_into(">I", b, end_data, crc)
    return bytes(b)


def _mutate_png_bytes(rng: random.Random, base: bytes) -> bytes:
    b = bytearray(base)
    op = rng.randrange(6)
    if op == 0:
        return bytes(b[: rng.randrange(0, len(b) + 1)])
    if op == 1:
        if not b:
            return b""
        idx = rng.randrange(len(b))
        b[idx] ^= 1 << rng.randrange(8)
        return bytes(b)
    if op == 2:
        if not b:
            return b""
        idx = rng.randrange(max(0, len(b) - 12), len(b))
        b[idx] ^= 0xFF
        return bytes(b)
    if op == 3:
        return bytes(b) + bytes(rng.randrange(256) for _ in range(rng.randrange(1, 9)))
    if op == 4:
        return _mutate_png_idat_recompute_crc(rng, bytes(b))
    if not b:
        return b""
    idx = rng.randrange(0, min(len(b), 40))
    b[idx] = rng.randrange(256)
    return bytes(b)


def _mi_ini(
    name: str = "Foo",
    texture: str = "a.tga",
    texture_width: str = "32",
    texture_height: str = "32",
    coords: str = "Left:0 Top:0 Right:16 Bottom:16",
    status: str | None = None,
    header: str = "MappedImage",
) -> str:
    lines = [
        f"{header} {name}",
        f"  Texture = {texture}",
        f"  TextureWidth = {texture_width}",
        f"  TextureHeight = {texture_height}",
        f"  Coords = {coords}",
    ]
    if status is not None:
        lines.append(f"  Status = {status}")
    lines.append("End")
    return "\n".join(lines) + "\n"


def _mutate_mi_ini(rng: random.Random, ini_text: str) -> str:
    lines = ini_text.splitlines()
    op = rng.randrange(10)
    if op == 0 and lines:
        del lines[rng.randrange(len(lines))]
    elif op == 1 and lines:
        idx = rng.randrange(len(lines))
        lines[idx] = lines[idx].upper() if rng.randrange(2) else lines[idx].lower()
    elif op == 2:
        candidates = [i for i, ln in enumerate(lines) if "=" in ln]
        if candidates:
            idx = rng.choice(candidates)
            key, val = lines[idx].split("=", 1)
            pad_l = " " * rng.randrange(0, 4)
            pad_r = " " * rng.randrange(0, 4)
            lines[idx] = f"{key}{pad_l}={pad_r}{val}"
    elif op == 3:
        candidates = [
            i
            for i, ln in enumerate(lines)
            if ln.strip().lower().startswith(("texture ", "texture=", "status ", "status="))
        ]
        if candidates:
            idx = rng.choice(candidates)
            key, val = lines[idx].split("=", 1)
            val = val.strip()
            if len(val) >= 2 and val[0] == '"' and val[-1] == '"':
                lines[idx] = f"{key}= {val[1:-1]}"
            else:
                lines[idx] = f'{key}= "{val}"'
    elif op == 4:
        candidates = [
            i
            for i, ln in enumerate(lines)
            if any(
                tok in ln.strip().lower()
                for tok in ("texturewidth", "textureheight", "coords")
            )
        ]
        if candidates:
            idx = rng.choice(candidates)
            old = lines[idx]
            digits = [j for j, ch in enumerate(old) if ch.isdigit()]
            if digits:
                j = rng.choice(digits)
                start, end = j, j + 1
                while start > 0 and old[start - 1].isdigit():
                    start -= 1
                while end < len(old) and old[end].isdigit():
                    end += 1
                repl = rng.choice(
                    [
                        "0",
                        "1",
                        "32",
                        "33",
                        "-1",
                        "+16",
                        "32.0",
                        "abc",
                        "",
                        "\u0663\u0662",
                        "\uff10",
                        "12345678901",
                    ]
                )
                lines[idx] = old[:start] + repl + old[end:]
    elif op == 5 and lines:
        candidates = [i for i, ln in enumerate(lines) if "=" in ln]
        if candidates:
            idx = rng.choice(candidates)
            line = lines[idx]
            key, val = line.split("=", 1)
            if rng.randrange(2):
                dup = f"{key.swapcase()}={val}"
            else:
                dup = f"{key}= {rng.choice(['0', '16', 'NONE', 'BUTTON', chr(34) + 'A;B' + chr(34)])}"
            lines.insert(idx + 1, dup)
    elif op == 6:
        lines.append(rng.choice(["  ; comment", "   ", "; standalone comment", "  ", ""]))
    elif op == 7:
        end_idxs = [i for i, ln in enumerate(lines) if ln.strip().lower() == "end"]
        if end_idxs and rng.randrange(2):
            del lines[rng.choice(end_idxs)]
        elif lines:
            lines.insert(rng.randrange(len(lines)), "End")
    elif op == 8:
        hdr_idxs = [
            i for i, ln in enumerate(lines) if ln.strip().lower().startswith("mappedimage")
        ]
        if hdr_idxs:
            idx = rng.choice(hdr_idxs)
            parts = lines[idx].strip().split(None, 1)
            kw = rng.choice(["MappedImage", "mappedimage", "MAPPEDIMAGE", "MapPedImage"])
            lines[idx] = kw + (" " + parts[1] if len(parts) > 1 else "")
    else:
        tex_idxs = [
            i for i, ln in enumerate(lines) if ln.strip().lower().startswith("texture ")
        ]
        if tex_idxs:
            idx = rng.choice(tex_idxs)
            variant = rng.choice(
                [
                    "a.tga",
                    "SubDir/B.TGA",
                    "con.tga",
                    "lpt9.tga",
                    "com10.tga",
                    "my.atlas.tga",
                    "a;b.tga",
                    '"A.TGA"',
                    "icons_2.tga",
                    "missing.tga",
                ]
            )
            lines[idx] = f"  Texture = {variant}"
    out = "\n".join(lines)
    if rng.randrange(2):
        out += "\n"
    return out


class ImageCodecOracleTests(unittest.TestCase):
    def _assert_tga_buffer(self, buf: bytes, label: str) -> None:
        try:
            img = decode_tga_bytes(buf)
        except TgaDecodeError:
            return
        self.assertIsInstance(img, tga_writer.ImageRGBA)
        self.assertGreaterEqual(img.width, 1)
        self.assertGreaterEqual(img.height, 1)
        self.assertLessEqual(img.width, MAX_IMAGE_DIM)
        self.assertLessEqual(img.height, MAX_IMAGE_DIM)
        self.assertLessEqual(img.width * img.height, MAX_IMAGE_PIXELS)
        self.assertEqual(len(img.pixels), img.width * img.height * 4)

    def _assert_png_buffer(self, buf: bytes, label: str) -> None:
        try:
            img = decode_png_rgba(buf)
        except PngDecodeError:
            return
        self.assertIsInstance(img, tga_writer.ImageRGBA)
        self.assertGreaterEqual(img.width, 1)
        self.assertGreaterEqual(img.height, 1)
        self.assertLessEqual(img.width, MAX_IMAGE_DIM)
        self.assertLessEqual(img.height, MAX_IMAGE_DIM)
        self.assertLessEqual(img.width * img.height, MAX_IMAGE_PIXELS)
        self.assertEqual(len(img.pixels), img.width * img.height * 4)

    def test_tga_positive_oracle_full_roundtrip(self):
        doc = _load_oracle()
        cases = doc["tga_cases"]
        self.assertEqual(doc["counts"]["tga_cases"], 11)
        self.assertEqual(len(cases), 11)
        for case in cases:
            raw = bytes.fromhex(case["tga_hex"])
            expected_rgba = bytes.fromhex(case["expected_rgba_hex"])
            img = decode_tga_bytes(raw)
            self.assertEqual(img.width, case["width"], case["name"])
            self.assertEqual(img.height, case["height"], case["name"])
            self.assertEqual(bytes(img.pixels), expected_rgba, case["name"])
            self.assertEqual(
                bytes(decode_tga_bytes(bytearray(raw)).pixels),
                expected_rgba,
                case["name"],
            )
            png_bytes = encode_png_rgba(img)
            self.assertEqual(
                hashlib.sha256(png_bytes).hexdigest(),
                case["expected_png_sha256"],
                case["name"],
            )
            converted = tga_bytes_to_png_bytes(raw)
            self.assertEqual(
                hashlib.sha256(converted).hexdigest(),
                case["expected_png_sha256"],
                case["name"],
            )
            decoded_png = decode_png_rgba(png_bytes)
            self.assertEqual(bytes(decoded_png.pixels), expected_rgba, case["name"])
            self.assertEqual(
                bytes(decode_png_rgba(bytearray(converted)).pixels),
                expected_rgba,
                case["name"],
            )
            if not (raw[17] & 0x10):
                with tempfile.TemporaryDirectory() as td:
                    p = Path(td) / "case.tga"
                    p.write_bytes(raw)
                    legacy = tga_writer.load_tga(p)
                self.assertEqual(bytes(legacy.pixels), expected_rgba, case["name"])

    def test_tga_negative_oracle_and_wrong_types(self):
        doc = _load_oracle()
        negatives = doc["tga_negative"]
        self.assertEqual(doc["counts"]["tga_negative"], 18)
        self.assertEqual(len(negatives), 18)
        for neg in negatives:
            raw = bytes.fromhex(neg["tga_hex"])
            with self.assertRaises(TgaDecodeError, msg=neg["name"]):
                decode_tga_bytes(raw)
        for bad in ("not bytes", None, 123, [1, 2, 3], b"", b"\x00" * 17):
            with self.assertRaises(TgaDecodeError, msg=repr(bad)):
                decode_tga_bytes(bad)  # type: ignore[arg-type]

    def test_tga_trailing_bytes_allowed(self):
        img = _pattern_image(6, 4, 5)
        raw = _encode_tga(img, 2, 32)
        decoded = decode_tga_bytes(raw + b"\x00TGA2footer-extension-area")
        self.assertEqual(bytes(decoded.pixels), bytes(img.pixels))

    def test_tga_mutational_fuzz_and_rle_biased_fuzz(self):
        img = _pattern_image(12, 10, 1)
        solid = tga_writer.ImageRGBA.new(1, 300, (10, 20, 30, 200))
        bases = [
            _encode_tga(img, 2, 32),
            _encode_tga(img, 2, 24, top_origin=True),
            _encode_tga(img, 2, 32, right_origin=True),
            _encode_tga(img, 10, 32),
            _encode_tga(img, 10, 24),
            _encode_tga(solid, 10, 32, top_origin=True),
            _encode_tga(solid, 10, 24),
        ]
        rle_bases = [bases[3], bases[4], bases[5], bases[6]]
        for base in bases:
            self.assertLessEqual(len(base), 2048)

        rng = random.Random(1234)
        for i in range(500):
            base = bases[rng.randrange(len(bases))]
            buf = _mutate_tga_bytes(rng, base, prefix_bias=False)
            self.assertLessEqual(len(buf), 2048)
            self._assert_tga_buffer(buf, f"tga-fuzz-{i}")

        rng_rle = random.Random(1234)
        for i in range(500):
            base = rle_bases[rng_rle.randrange(len(rle_bases))]
            buf = _mutate_tga_bytes(rng_rle, base, prefix_bias=True)
            self.assertLessEqual(len(buf), 2048)
            self._assert_tga_buffer(buf, f"tga-rle-fuzz-{i}")

    def test_png_positive_and_negative_oracle(self):
        doc = _load_oracle()
        self.assertEqual(doc["counts"], EXPECTED_C2_COUNTS)
        positives = doc["png_cases"]
        self.assertEqual(doc["counts"]["png_cases"], 3)
        self.assertEqual(len(positives), 3)
        for case in positives:
            raw = bytes.fromhex(case["png_hex"])
            img = decode_png_rgba(raw)
            self.assertEqual(img.width, case["width"], case["name"])
            self.assertEqual(img.height, case["height"], case["name"])
            self.assertEqual(bytes(img.pixels).hex(), case["expected_rgba_hex"], case["name"])
            self.assertEqual(
                bytes(decode_png_rgba(bytearray(raw)).pixels),
                bytes(img.pixels),
                case["name"],
            )
        negatives = doc["png_negative"]
        self.assertEqual(doc["counts"]["png_negative"], 25)
        self.assertEqual(doc["counts"]["png_negative"], EXPECTED_C2_COUNTS["png_negative"])
        self.assertEqual(len(negatives), 25)
        for neg in negatives:
            raw = bytes.fromhex(neg["png_hex"])
            with self.assertRaises(PngDecodeError, msg=neg["name"]):
                decode_png_rgba(raw)
        for bad in ("x", None, 123, [1, 2], b"", b"\x89PNG"):
            with self.assertRaises(PngDecodeError, msg=repr(bad)):
                decode_png_rgba(bad)  # type: ignore[arg-type]

    def test_cross_verify_with_independent_reference_models(self):
        doc = _load_oracle()
        for case in doc["png_cases"]:
            raw = bytes.fromhex(case["png_hex"])
            ref = independent_decode_png(raw)
            img = decode_png_rgba(raw)
            self.assertEqual(bytes(img.pixels), ref, case["name"])
        for neg in doc["png_negative"]:
            raw = bytes.fromhex(neg["png_hex"])
            with self.assertRaises((ValueError, zlib.error, struct.error), msg=neg["name"]):
                independent_decode_png(raw)
            with self.assertRaises(PngDecodeError, msg=neg["name"]):
                decode_png_rgba(raw)
        for case in doc["tga_cases"]:
            raw = bytes.fromhex(case["tga_hex"])
            independent_check_tga_rules(raw)
            img = decode_tga_bytes(raw)
            self.assertEqual(
                bytes(img.pixels), bytes.fromhex(case["expected_rgba_hex"]), case["name"]
            )
            png_bytes = tga_bytes_to_png_bytes(raw)
            self.assertEqual(
                bytes(decode_png_rgba(png_bytes).pixels),
                independent_decode_png(png_bytes),
                case["name"],
            )
        for neg in doc["tga_negative"]:
            raw = bytes.fromhex(neg["tga_hex"])
            with self.assertRaises(ValueError, msg=neg["name"]):
                independent_check_tga_rules(raw)
            with self.assertRaises(TgaDecodeError, msg=neg["name"]):
                decode_tga_bytes(raw)

    def test_png_mutational_fuzz(self):
        base_full = tga_bytes_to_png_bytes(
            _encode_tga(_pattern_image(24, 16, 3), 2, 32)
        )
        base_small = tga_bytes_to_png_bytes(
            _encode_tga(_pattern_image(5, 4, 4), 2, 32)
        )
        bases = [base_full, base_small]
        rng = random.Random(5678)
        valid_seen = 0
        for i in range(500):
            base = bases[rng.randrange(len(bases))]
            buf = _mutate_png_bytes(rng, base)
            try:
                img = decode_png_rgba(buf)
            except PngDecodeError:
                continue
            valid_seen += 1
            self.assertIsInstance(img, tga_writer.ImageRGBA)
            self.assertGreaterEqual(img.width, 1)
            self.assertGreaterEqual(img.height, 1)
            self.assertLessEqual(img.width, MAX_IMAGE_DIM)
            self.assertLessEqual(img.height, MAX_IMAGE_DIM)
            self.assertLessEqual(img.width * img.height, MAX_IMAGE_PIXELS)
            self.assertEqual(len(img.pixels), img.width * img.height * 4)
        self.assertGreater(valid_seen, 0)

    def test_png_explicit_all_five_filters_rgba_and_rgb(self):
        img = _pattern_image(9, 5, 7)
        pixels = bytes(img.pixels)
        for ft in range(5):
            png = _build_filtered_png(img.width, img.height, 4, pixels, [ft])
            decoded = decode_png_rgba(png)
            self.assertEqual(bytes(decoded.pixels), pixels, f"filter {ft}")
        mixed_png = _build_filtered_png(
            img.width, img.height, 4, pixels, [0, 1, 2, 3, 4], split_idat=True
        )
        self.assertEqual(bytes(decode_png_rgba(mixed_png).pixels), pixels)

        rgb_pixels = bytearray()
        expected_rgba = bytearray()
        for y in range(img.height):
            for x in range(img.width):
                r, g, b, _a = img.get_pixel(x, y)
                rgb_pixels.extend((r, g, b))
                expected_rgba.extend((r, g, b, 255))
        rgb_png = _build_filtered_png(
            img.width, img.height, 3, bytes(rgb_pixels), [0, 1, 2, 3, 4]
        )
        decoded_rgb = decode_png_rgba(rgb_png)
        self.assertEqual(bytes(decoded_rgb.pixels), bytes(expected_rgba))
        self.assertEqual(bytes(decode_png_rgba(rgb_png + b"trailing-junk").pixels), bytes(expected_rgba))

        bad_filter_raw = bytearray()
        stride = img.width * 4
        for y in range(img.height):
            bad_filter_raw.append(5)
            bad_filter_raw.extend(pixels[y * stride : (y + 1) * stride])
        bad_png = _build_png_exact(img.width, img.height, 4, bytes(bad_filter_raw))
        with self.assertRaises(PngDecodeError):
            decode_png_rgba(bad_png)

    def test_tga_rle_preallocation_guard_and_long_solid_runs(self):
        header_4k = struct.pack(
            "<BBBHHBHHHHBB", 0, 0, 10, 0, 0, 0, 0, 0, 4000, 4000, 32, 0x28
        )
        self.assertEqual(len(header_4k), 18)
        tracemalloc.start()
        try:
            with self.assertRaises(TgaDecodeError):
                decode_tga_bytes(header_4k)
            _current, peak = tracemalloc.get_traced_memory()
        finally:
            tracemalloc.stop()
        self.assertLess(peak, 1_000_000)

        # Valid highly compressed RLE: 200 full 128-pixel run packets covering 25,600 px.
        width, height = 256, 100
        r, g, b, a = 11, 22, 33, 44
        packet = b"\xff" + bytes((b, g, r, a))
        num_packets = (width * height) // 128
        self.assertEqual(num_packets, 200)
        raw = (
            struct.pack(
                "<BBBHHBHHHHBB", 0, 0, 10, 0, 0, 0, 0, 0, width, height, 32, 0x28
            )
            + packet * num_packets
        )
        self.assertEqual(len(raw), 18 + num_packets * 5)
        decoded = decode_tga_bytes(raw)
        self.assertEqual((decoded.width, decoded.height), (width, height))
        self.assertEqual(
            bytes(decoded.pixels), bytes((r, g, b, a)) * (width * height)
        )

    def test_png_trns_rejected_rgb_and_rgba(self):
        for color_type in (2, 6):
            channels = 4 if color_type == 6 else 3
            row = bytes(range(1, channels * 2 + 1))
            scan = (b"\x00" + row) * 2
            ihdr = _png_chunk(
                b"IHDR", struct.pack(">IIBBBBB", 2, 2, 8, color_type, 0, 0, 0)
            )
            idat = _png_chunk(b"IDAT", zlib.compress(scan, 6))
            iend = _png_chunk(b"IEND", b"")
            baseline = PNG_SIG + ihdr + idat + iend
            decoded = decode_png_rgba(baseline)
            if color_type == 6:
                expected = row * 2
            else:
                expected = bytes((1, 2, 3, 255, 4, 5, 6, 255)) * 2
            self.assertEqual(bytes(decoded.pixels), expected, f"color_type={color_type} baseline")
            trns_payload = (
                b"\x00\x01\x00\x02\x00\x03" if color_type == 2 else b"\x00\x05"
            )
            with_trns = PNG_SIG + ihdr + _png_chunk(b"tRNS", trns_payload) + idat + iend
            with self.assertRaises(PngDecodeError, msg=f"color_type={color_type} tRNS"):
                decode_png_rgba(with_trns)

    def test_png_plte_valid_oracle_explicit_and_structural_variants(self):
        doc = _load_oracle()
        plte_cases = [
            c
            for c in doc["png_cases"]
            if c["name"] == "png_rgb_valid_plte_suggested_palette_accepted"
        ]
        self.assertEqual(len(plte_cases), 1)
        case = plte_cases[0]
        raw = bytes.fromhex(case["png_hex"])
        img = decode_png_rgba(raw)
        self.assertEqual(bytes(img.pixels).hex(), case["expected_rgba_hex"])
        self.assertEqual(bytes(img.pixels), independent_decode_png(raw))
        roundtrip = decode_png_rgba(encode_png_rgba(img))
        self.assertEqual(bytes(roundtrip.pixels), bytes(img.pixels))

        def _build_with_plte(plte_payload: bytes, color_type: int) -> bytes:
            channels = 4 if color_type == 6 else 3
            row = bytes(range(1, channels * 2 + 1))
            scan = (b"\x00" + row) * 2
            ihdr = _png_chunk(
                b"IHDR", struct.pack(">IIBBBBB", 2, 2, 8, color_type, 0, 0, 0)
            )
            idat = _png_chunk(b"IDAT", zlib.compress(scan, 6))
            iend = _png_chunk(b"IEND", b"")
            return PNG_SIG + ihdr + _png_chunk(b"PLTE", plte_payload) + idat + iend

        def _expected_rgba(color_type: int) -> bytes:
            channels = 4 if color_type == 6 else 3
            row = bytes(range(1, channels * 2 + 1))
            if color_type == 6:
                return row * 2
            expected = bytearray()
            for p in range(2):
                expected.extend(row[p * 3 : p * 3 + 3])
                expected.append(255)
            return bytes(expected) * 2

        # Inclusive 768-byte cap: 765 bytes (255 colors) and 768 bytes (256 colors) are valid.
        for plte_len in (765, 768):
            for color_type in (2, 6):
                png = _build_with_plte(bytes(plte_len), color_type)
                decoded = decode_png_rgba(png)
                self.assertEqual(
                    bytes(decoded.pixels),
                    _expected_rgba(color_type),
                    f"plte_len={plte_len} color_type={color_type}",
                )
                self.assertEqual(
                    bytes(decoded.pixels),
                    independent_decode_png(png),
                    f"plte_len={plte_len} color_type={color_type}",
                )

        # PLTE on color type 6 RGBA (suggested palette) matches independent reference.
        rgba_plte = _build_with_plte(bytes([10, 20, 30, 40, 50, 60]), 6)
        self.assertEqual(
            bytes(decode_png_rgba(rgba_plte).pixels), independent_decode_png(rgba_plte)
        )

        # 769 bytes is not a multiple of 3 and exceeds cap -> both reject.
        bad_769 = _build_with_plte(bytes(769), 2)
        with self.assertRaises(PngDecodeError):
            decode_png_rgba(bad_769)
        with self.assertRaises(ValueError):
            independent_decode_png(bad_769)
        # 771 bytes (257 colors) is a multiple of 3 but over cap -> both reject.
        bad_771 = _build_with_plte(bytes(771), 2)
        with self.assertRaises(PngDecodeError):
            decode_png_rgba(bad_771)
        with self.assertRaises(ValueError):
            independent_decode_png(bad_771)


class MappedImageTests(unittest.TestCase):
    def test_mapped_images_positive_oracle_and_determinism(self):
        doc = _load_oracle()
        self.assertEqual(doc["counts"], EXPECTED_C2_COUNTS)
        positives = doc["mi_positive"]
        self.assertEqual(doc["counts"]["mi_positive"], 6)
        self.assertEqual(doc["counts"]["mi_positive"], EXPECTED_C2_COUNTS["mi_positive"])
        self.assertEqual(len(positives), 6)
        for case in positives:
            entries = parse_mapped_images(
                case["ini_text"], case["available_textures"], case["texture_dir"]
            )
            data = mapped_images_to_data_json(entries)
            self.assertEqual(
                data.decode("utf-8"), case["expected_data_utf8"], case["name"]
            )
            self.assertEqual(len(entries), case["expected_count"], case["name"])
            loaded = json.loads(data.decode("utf-8"))
            names = [e["name"] for e in loaded]
            self.assertEqual(names, sorted(names), case["name"])
            entries2 = parse_mapped_images(
                case["ini_text"], case["available_textures"], case["texture_dir"]
            )
            self.assertEqual(
                mapped_images_to_data_json(entries2), data, case["name"]
            )
            self.assertEqual(
                parse_mapped_images(
                    case["ini_text"], case["available_textures"], case["texture_dir"]
                ),
                entries,
                case["name"],
            )

    def test_mapped_images_negative_oracle_and_wrong_types(self):
        doc = _load_oracle()
        negatives = doc["mi_negative"]
        self.assertEqual(doc["counts"]["mi_negative"], 27)
        self.assertEqual(doc["counts"]["mi_negative"], EXPECTED_C2_COUNTS["mi_negative"])
        self.assertEqual(len(negatives), 27)
        for neg in negatives:
            with self.assertRaises(MappedImageError, msg=neg["name"]):
                parse_mapped_images(
                    neg["ini_text"], neg["available_textures"], neg["texture_dir"]
                )
        for bad in (None, b"MappedImage X\nEnd\n", 123, ["MappedImage"]):
            with self.assertRaises(MappedImageError, msg=repr(bad)):
                parse_mapped_images(bad)  # type: ignore[arg-type]

    def test_mapped_images_edge_rules(self):
        simple = (
            "MappedImage Foo\n"
            "  Texture = sub/a.tga\n"
            "  TextureWidth = 8\n"
            "  TextureHeight = 8\n"
            "  Coords = Left:1 Top:2 Right:5 Bottom:7\n"
            "End\n"
        )
        parsed = parse_mapped_images(simple)
        self.assertEqual(len(parsed), 1)
        self.assertEqual(parsed[0]["name"], "Foo")
        self.assertEqual(parsed[0]["texture"], "textures/a.png")
        self.assertEqual(parsed[0]["texture_source"], "sub/a.tga")
        self.assertEqual(parsed[0]["width"], 4)
        self.assertEqual(parsed[0]["height"], 5)
        self.assertEqual(parsed[0]["status"], "NONE")

        custom = parse_mapped_images(simple, texture_dir="ui/icons/")
        self.assertEqual(custom[0]["texture"], "ui/icons/a.png")
        empty_dir = parse_mapped_images(simple, texture_dir="")
        self.assertEqual(empty_dir[0]["texture"], "a.png")

        quoted = (
            "MappedImage Quoted\n"
            '  Texture = "ui/atlas.tga"\n'
            "  TextureWidth = 16\n"
            "  TextureHeight = 16\n"
            "  Coords = Left:0 Top:0 Right:8 Bottom:8\n"
            '  Status = ""\n'
            "End\n"
        )
        parsed_q = parse_mapped_images(quoted)
        self.assertEqual(parsed_q[0]["texture_source"], "ui/atlas.tga")
        self.assertEqual(parsed_q[0]["status"], "NONE")

        case_insensitive = (
            "MAPPEDIMAGE Mix\n"
            '  texture = "a.tga"\n'
            "  texturewidth = 100\n"
            "  texturewidth = 32\n"
            "  TEXTUREHEIGHT = 24\n"
            "  coords = left:0 top:0 right:10 bottom:10\n"
            "END\n"
        )
        parsed_mix = parse_mapped_images(case_insensitive)
        self.assertEqual(parsed_mix[0]["texture_width"], 32)
        self.assertEqual(parsed_mix[0]["texture_height"], 24)
        self.assertEqual(parsed_mix[0]["left"], 0)
        self.assertEqual(parsed_mix[0]["status"], "NONE")

        for bad_dir in ("../evil/", "textures\\", "textures", 123, None):
            with self.assertRaises(MappedImageError, msg=repr(bad_dir)):
                parse_mapped_images(simple, texture_dir=bad_dir)  # type: ignore[arg-type]

        with self.assertRaises(MappedImageError):
            parse_mapped_images(simple, available_textures={"a.png": (8,)})
        with self.assertRaises(MappedImageError):
            parse_mapped_images(simple, available_textures={"a.png": ["bad", 8]})
        data = mapped_images_to_data_json(parsed)
        self.assertIsInstance(data, bytes)
        self.assertFalse(data.endswith(b"\n"))
        self.assertEqual(
            data.decode("utf-8"),
            '[{"bottom":7,"height":5,"left":1,"name":"Foo","right":5,'
            '"status":"NONE","texture":"textures/a.png","texture_height":8,'
            '"texture_source":"sub/a.tga","texture_width":8,"top":2,"width":4}]',
        )

    def test_mapped_images_mixed_case_duplicates_keywords_and_reserved_stems(self):
        mixed = (
            "MappedImage Mixed\n"
            "  Texture = a.tga\n"
            "  TextureWidth = 32\n"
            "  texturewidth = 64\n"
            "  TextureWidth = 16\n"
            "  TextureHeight = 32\n"
            "  Coords = Left:0 Top:0 Right:16 Bottom:16\n"
            "End\n"
        )
        with self.assertRaises(MappedImageError):
            parse_mapped_images(mixed)

        mixed_status = _mi_ini(status="NONE").replace(
            "  Status = NONE\n", "  Status = NONE\n  status = BUTTON\n"
        )
        with self.assertRaises(MappedImageError):
            parse_mapped_images(mixed_status)

        same_case_repeat = _mi_ini(status="NONE").replace(
            "  Status = NONE\n", "  Status = NONE\n  Status = BUTTON\n"
        )
        self.assertEqual(parse_mapped_images(same_case_repeat)[0]["status"], "BUTTON")

        both_headers = (
            "mappedimage FirstBlock\n"
            "  Texture = a.tga\n"
            "  TextureWidth = 32\n"
            "  TextureHeight = 32\n"
            "  Coords = Left:0 Top:0 Right:16 Bottom:16\n"
            '  Status = "A;B"\n'
            "End\n"
            "MAPPEDIMAGE SecondBlock\n"
            "  Texture = icons_2.tga\n"
            "  TextureWidth = 64\n"
            "  TextureHeight = 64\n"
            "  Coords = Left:0 Top:0 Right:64 Bottom:64\n"
            "End\n"
        )
        parsed = parse_mapped_images(
            both_headers,
            available_textures={"a.png": (32, 32), "icons_2.png": (64, 64)},
        )
        self.assertEqual(len(parsed), 2)
        self.assertEqual([e["name"] for e in parsed], ["FirstBlock", "SecondBlock"])
        first, second = parsed
        self.assertEqual(first["status"], "A;B")
        self.assertEqual(first["texture"], "textures/a.png")
        self.assertEqual(first["texture_source"], "a.tga")
        self.assertEqual((first["texture_width"], first["texture_height"]), (32, 32))
        self.assertEqual((first["width"], first["height"]), (16, 16))
        self.assertEqual(second["status"], "NONE")
        self.assertEqual(second["texture"], "textures/icons_2.png")
        self.assertEqual(second["texture_source"], "icons_2.tga")
        self.assertEqual((second["texture_width"], second["texture_height"]), (64, 64))
        self.assertEqual(
            (second["left"], second["top"], second["right"], second["bottom"]),
            (0, 0, 64, 64),
        )

        with self.assertRaises(MappedImageError):
            parse_mapped_images(_mi_ini(texture='"a;b.tga"'))

        with self.assertRaises(MappedImageError):
            parse_mapped_images(_mi_ini(texture_width="\u0663\u0662"))
        with self.assertRaises(MappedImageError):
            parse_mapped_images(_mi_ini(texture_height="\uff11\uff16"))
        with self.assertRaises(MappedImageError):
            parse_mapped_images(_mi_ini(coords="Left:\uff10 Top:0 Right:16 Bottom:16"))

        for stem in ("con", "prn", "aux", "nul", "com1", "com9", "lpt1", "lpt9"):
            with self.assertRaises(MappedImageError, msg=stem):
                parse_mapped_images(_mi_ini(texture=f"{stem}.tga"))
        for shown in ("CON", "PRN", "COM1", "LPT9"):
            with self.assertRaises(MappedImageError, msg=shown):
                parse_mapped_images(_mi_ini(texture=f"{shown}.TGA"))
        for stem in ("com10", "lpt10", "console", "con1"):
            lookalike = parse_mapped_images(_mi_ini(texture=f"{stem}.TGA"))
            self.assertEqual(len(lookalike), 1, stem)
            self.assertEqual(lookalike[0]["texture"], f"textures/{stem}.png", stem)

    def test_available_textures_strict_int_dims(self):
        simple = _mi_ini()
        for dims in (
            (32.9, 32),
            (32.0, 32),
            (True, 32),
            (32, False),
            ("32", 32),
            ("32", "32"),
            [32],
            [32, 32, 32],
            (32,),
            None,
            32,
        ):
            with self.assertRaises(MappedImageError, msg=repr(dims)):
                parse_mapped_images(simple, available_textures={"a.png": dims})
        for dims in ((32, 32), [32, 32]):
            parsed = parse_mapped_images(simple, available_textures={"a.png": dims})
            self.assertEqual(parsed[0]["texture_width"], 32)
            self.assertEqual(parsed[0]["texture_height"], 32)
        with self.assertRaises(MappedImageError):
            parse_mapped_images(simple, available_textures=123)  # type: ignore[arg-type]
        with self.assertRaises(MappedImageError):
            parse_mapped_images(simple, available_textures={"a.png": (32, 31)})
        with self.assertRaises(MappedImageError):
            parse_mapped_images(simple, available_textures={"other.png": (32, 32)})

    def test_mapped_images_to_data_json_error_normalization(self):
        for bad_top in ({}, {"a": 1}, "abc", b"abc", set(), None, {1, 2}):
            with self.assertRaises(MappedImageError, msg=repr(bad_top)):
                mapped_images_to_data_json(bad_top)  # type: ignore[arg-type]
        for bad_item in (["x"], [1, 2], [[1, 2]], [None]):
            with self.assertRaises(MappedImageError, msg=repr(bad_item)):
                mapped_images_to_data_json(bad_item)  # type: ignore[arg-type]
        with self.assertRaises(MappedImageError):
            mapped_images_to_data_json([{1: "v"}])  # type: ignore[list-item]
        with self.assertRaises(MappedImageError):
            mapped_images_to_data_json([{"a": {1, 2}}])  # type: ignore[list-item]
        with self.assertRaises(MappedImageError):
            mapped_images_to_data_json([{"a": object()}])  # type: ignore[list-item]
        for bad_float in (float("nan"), float("inf"), float("-inf")):
            with self.assertRaises(MappedImageError, msg=repr(bad_float)):
                mapped_images_to_data_json([{"a": bad_float}])
        with self.assertRaises(MappedImageError):
            mapped_images_to_data_json({"a": [float("nan")]})  # type: ignore[arg-type]
        with self.assertRaises(MappedImageError):
            mapped_images_to_data_json([{"a": [float("nan")]}])
        inner: list[object] = []
        cur = inner
        for _ in range(1500):
            nxt: list[object] = []
            cur.append(nxt)
            cur = nxt
        # Some modern CPython builds give the C JSON encoder a higher C recursion
        # budget than 1500 levels; extend until the guard fires and assert the
        # RecursionError is always wrapped as MappedImageError, never leaked raw.
        extra = 0
        for _attempt in range(8):
            try:
                mapped_images_to_data_json([{"a": inner}])
            except MappedImageError:
                break
            for _ in range(1500):
                nxt = []
                cur.append(nxt)
                cur = nxt
            extra += 1500
        else:
            self.fail("deep recursion did not trigger recursion guard")

        self.assertEqual(
            mapped_images_to_data_json(({"b": 2, "a": 1},)),
            b'[{"a":1,"b":2}]',
        )

    def test_coords_digit_cap_discrimination(self):
        # Without the {1,10} regex cap, int("000...") would be 0 and pass bounds.
        with self.assertRaises(MappedImageError):
            parse_mapped_images(
                _mi_ini(coords="Left:" + "0" * 99999 + " Top:0 Right:16 Bottom:16")
            )
        # 20-digit value 1 (19 leading zeros) would pass Left:1 bounds if uncapped.
        with self.assertRaises(MappedImageError):
            parse_mapped_images(
                _mi_ini(coords="Left:" + "0" * 19 + "1 Top:0 Right:16 Bottom:16")
            )
        # 21-digit value 16 would pass Left:16 < Right:32 bounds if uncapped.
        with self.assertRaises(MappedImageError):
            parse_mapped_images(
                _mi_ini(coords="Left:" + "0" * 19 + "16 Top:0 Right:32 Bottom:16")
            )
        parsed = parse_mapped_images(_mi_ini(coords="Left:16 Top:0 Right:32 Bottom:16"))
        self.assertEqual(parsed[0]["left"], 16)
        self.assertEqual(parsed[0]["width"], 16)
        parsed_10 = parse_mapped_images(
            _mi_ini(coords="Left:0000000001 Top:0 Right:16 Bottom:16")
        )
        self.assertEqual(parsed_10[0]["left"], 1)

    def test_mapped_images_differential_parity_500_mutations(self):
        doc = _load_oracle()
        bases = [
            (case["ini_text"], case["available_textures"], case["texture_dir"])
            for case in doc["mi_positive"]
        ]
        rng = random.Random(99)
        succeeded = 0
        rejected = 0
        for i in range(500):
            ini_text, base_avail, base_tdir = bases[rng.randrange(len(bases))]
            ini_text = _mutate_mi_ini(rng, ini_text)

            avail = base_avail
            if avail is not None and rng.randrange(8) == 0:
                avail = dict(avail)
                key = rng.choice(list(avail))
                cur = avail[key]
                if isinstance(cur, (list, tuple)) and len(cur) == 2:
                    avail[key] = rng.choice(
                        [
                            (int(cur[0]), int(cur[1])),
                            [int(cur[0]), int(cur[1])],
                            (float(cur[0]), int(cur[1])),
                            [True, int(cur[1])],
                            (int(cur[0]) + 1, int(cur[1])),
                            ["32", int(cur[1])],
                            [int(cur[0])],
                        ]
                    )
            tdir = base_tdir
            if rng.randrange(10) == 0:
                tdir = rng.choice(["", "textures/", "ui/icons/", "../evil/", "textures\\", "textures"])

            prod_ok = True
            ref_ok = True
            prod_entries = None
            ref_entries = None
            try:
                prod_entries = parse_mapped_images(ini_text, avail, tdir)
            except MappedImageError:
                prod_ok = False
            try:
                ref_entries = gen_c2_oracles.parse_mapped_images_ref(ini_text, avail, tdir)
            except ValueError:
                ref_ok = False

            self.assertEqual(
                prod_ok,
                ref_ok,
                msg=(
                    f"parity disagreement at iteration {i}: "
                    f"ini={ini_text!r} avail={avail!r} tdir={tdir!r}"
                ),
            )
            if ref_ok:
                succeeded += 1
                self.assertEqual(
                    mapped_images_to_data_json(prod_entries).decode("utf-8"),
                    gen_c2_oracles.data_json_ref(ref_entries),
                    msg=f"canonical data json mismatch at iteration {i}",
                )
            else:
                rejected += 1
        self.assertGreater(succeeded, 0)
        self.assertGreater(rejected, 0)


class AtlasClosedLoopTests(unittest.TestCase):
    def test_sprite_atlas_closed_loop_pixel_exact(self):
        specs = [
            ("SpriteA", 16, 24),
            ("SpriteB", 32, 32),
            ("SpriteC", 7, 11),
            ("SpriteD", 64, 40),
            ("SpriteE", 20, 20),
        ]
        sprite_images: dict[str, tga_writer.ImageRGBA] = {}
        sprites_list: list[tuple[str, tga_writer.ImageRGBA]] = []
        for idx, (name, width, height) in enumerate(specs):
            sprite = _pattern_image(width, height, seed=10 + idx)
            sprite_images[name] = sprite
            sprites_list.append((name, sprite))
        self.assertGreaterEqual(len(sprites_list), 5)

        atlas, entries = tga_writer.pack_atlas(
            sprites_list, size=128, padding=2, texture_name="ui_atlas.tga"
        )
        self.assertEqual(len(entries), len(specs))

        with tempfile.TemporaryDirectory() as td:
            tga_path = Path(td) / "ui_atlas.tga"
            atlas.save_tga(tga_path, bits=32, flip_v=True)
            tga_bytes = tga_path.read_bytes()

        png_bytes = tga_bytes_to_png_bytes(tga_bytes)
        dec_atlas = decode_png_rgba(png_bytes)
        self.assertEqual(dec_atlas.width, 128)
        self.assertEqual(dec_atlas.height, 128)

        ini_text = tga_writer.format_mapped_images_ini(entries)
        available = {"ui_atlas.png": (dec_atlas.width, dec_atlas.height)}
        parsed1 = parse_mapped_images(ini_text, available_textures=available)
        parsed2 = parse_mapped_images(ini_text, available_textures=available)
        self.assertEqual(mapped_images_to_data_json(parsed1), mapped_images_to_data_json(parsed2))
        self.assertEqual(len(parsed1), len(entries))
        self.assertEqual(sorted(e["name"] for e in entries), [p["name"] for p in parsed1])
        self.assertEqual({e["name"] for e in entries}, {p["name"] for p in parsed1})

        entry_by_name = {str(e["name"]): e for e in entries}
        parsed_by_name = {str(p["name"]): p for p in parsed1}
        for name, _w, _h in specs:
            entry = entry_by_name[name]
            parsed = parsed_by_name[name]
            left = int(entry["left"])
            top = int(entry["top"])
            width = int(entry["right"]) - left
            height = int(entry["bottom"]) - top
            self.assertEqual(parsed["left"], left)
            self.assertEqual(parsed["top"], top)
            self.assertEqual(parsed["width"], width)
            self.assertEqual(parsed["height"], height)
            cropped = dec_atlas.crop(left, top, width, height)
            self.assertEqual(
                bytes(cropped.pixels),
                bytes(sprite_images[name].pixels),
                f"pixel mismatch for {name}",
            )


class HygieneTests(unittest.TestCase):
    def test_production_modules_have_no_external_imaging_dependencies(self):
        asset_gen_root = Path(__file__).resolve().parents[2]
        sources = [
            asset_gen_root / "export_godot" / "__init__.py",
            asset_gen_root / "export_godot" / "image_codecs.py",
            asset_gen_root / "export_godot" / "mapped_images.py",
        ]
        for path in sources:
            text = path.read_text(encoding="utf-8")
            self.assertNotIn("PIL", text, str(path))
            self.assertNotIn("subprocess", text, str(path))
            self.assertNotIn("ImageMagick", text, str(path))


if __name__ == "__main__":
    unittest.main()
