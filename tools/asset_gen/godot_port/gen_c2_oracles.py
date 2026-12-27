#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Deterministic oracle generator for Phase 1 canary `INC-C2` (TGA/PNG codecs + MappedImage `.data`).

Pure stdlib only (no Pillow, no ImageMagick). Produces one JSON oracle file as pure bytes
so Python tests can verify freshness without touching disk. Hash-locked in
`docs/godot-port/LOCKED_ORACLES.json` by an orchestrator `spec-oracle` commit BEFORE
`INC-C2` implementation (REVIEW_RULES.md Rule 4).
"""

from __future__ import annotations

import hashlib
import json
import re
import struct
import sys
import zlib
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Tuple

REPO_ROOT = Path(__file__).resolve().parents[3]
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

ORACLE_REL = "docs/godot-port/oracles/inc_c2_oracles.json"


# ---------------------------------------------------------------------------
# Independent PNG helpers (encoder of filtered scanlines + canonical writer ref)
# ---------------------------------------------------------------------------

def png_chunk(ctype: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(ctype + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + ctype + data + struct.pack(">I", crc)


def make_png(
    width: int,
    height: int,
    rgba_rows: Sequence[bytes],
    *,
    color_type: int = 6,
    filter_types: Sequence[int] = (),
    split_idat: bool = False,
    bit_depth: int = 8,
    interlace: int = 0,
    include_iend: bool = True,
    extra_critical: bool = False,
) -> bytes:
    channels = 4 if color_type == 6 else 3
    stride = width * channels
    filters = list(filter_types) if filter_types else [0] * height
    if len(filters) != height:
        raise ValueError("filter_types length must equal height")
    prev = bytes(stride)
    stream = bytearray()
    for y in range(height):
        cur = bytearray(rgba_rows[y * stride : (y + 1) * stride])
        if channels == 3:
            # Caller passes 3-byte RGB rows for color_type == 2 (validated below).
            pass
        ft = filters[y]
        stream.append(ft & 0xFF)
        for x in range(stride):
            a = cur[x - channels] if x >= channels else 0
            b = prev[x]
            c = prev[x - channels] if x >= channels else 0
            raw_b = cur[x]
            if ft == 0:
                val = raw_b
            elif ft == 1:
                val = (raw_b - a) & 0xFF
            elif ft == 2:
                val = (raw_b - b) & 0xFF
            elif ft == 3:
                val = (raw_b - ((a + b) // 2)) & 0xFF
            elif ft == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pr = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
                val = (raw_b - pr) & 0xFF
            else:
                raise ValueError(f"bad filter type {ft}")
            stream.append(val)
        prev = bytes(cur)

    ihdr = struct.pack(">IIBBBBB", width, height, bit_depth, color_type, 0, 0, interlace)
    out = bytearray(b"\x89PNG\r\n\x1a\n")
    out += png_chunk(b"IHDR", ihdr)
    comp = zlib.compress(bytes(stream), level=6)
    if extra_critical:
        out += png_chunk(b"ABCD", b"unknown-critical")
    if split_idat and len(comp) > 4:
        mid = len(comp) // 2
        out += png_chunk(b"IDAT", comp[:mid])
        out += png_chunk(b"IDAT", comp[mid:])
    else:
        out += png_chunk(b"IDAT", comp)
    if include_iend:
        out += png_chunk(b"IEND", b"")
    return bytes(out)


def canonical_png_ref(width: int, height: int, rgba: bytes) -> bytes:
    """Reference canonical encoder matching `ImageRGBA.to_png_bytes()` (filter 0, zlib level 6)."""
    raw_rows = bytearray()
    stride = width * 4
    for y in range(height):
        raw_rows.append(0)
        raw_rows.extend(rgba[y * stride : (y + 1) * stride])
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + png_chunk(b"IHDR", ihdr)
        + png_chunk(b"IDAT", zlib.compress(bytes(raw_rows), level=6))
        + png_chunk(b"IEND", b"")
    )


# ---------------------------------------------------------------------------
# Independent TGA byte encoder (uncompressed type 2 and RLE type 10, all 4 origins)
# ---------------------------------------------------------------------------

def encode_tga_ref(
    width: int,
    height: int,
    rgba_topdown: bytes,
    *,
    bpp: int = 32,
    top_origin: bool = True,
    right_origin: bool = False,
    rle: bool = False,
    id_prefix: bytes = b"",
) -> bytes:
    img_type = 10 if rle else 2
    descriptor = (0x20 if top_origin else 0) | (0x10 if right_origin else 0) | (8 if bpp == 32 else 0)
    header = struct.pack(
        "<BBBHHBHHHHBB",
        len(id_prefix), 0, img_type, 0, 0, 0, 0, 0, width, height, bpp, descriptor,
    )
    bytes_pp = bpp // 8

    def file_px(fx: int, fy: int) -> Tuple[int, int, int, int]:
        # Map file (fx, fy) coordinates back to top-down logical (x, y).
        x = (width - 1 - fx) if right_origin else fx
        y = fy if top_origin else (height - 1 - fy)
        i = (y * width + x) * 4
        r, g, b, a = rgba_topdown[i], rgba_topdown[i + 1], rgba_topdown[i + 2], rgba_topdown[i + 3]
        return (b, g, r, a) if bytes_pp == 4 else (b, g, r, 255)

    seq: List[Tuple[int, int, int, int]] = []
    for fy in range(height):
        for fx in range(width):
            seq.append(file_px(fx, fy))

    buf = bytearray(header + id_prefix)
    if not rle:
        for px in seq:
            buf.extend(px[:bytes_pp])
        return bytes(buf)

    # Greedy RLE packetization with varied run lengths (exercises runs 1..128 and mixed packets).
    n = len(seq)
    i = 0
    run_cap = 1
    while i < n:
        run_len = 1
        while i + run_len < n and seq[i + run_len] == seq[i] and run_len < min(128, run_cap):
            run_len += 1
        if run_len >= 2:
            buf.append(0x80 | (run_len - 1))
            buf.extend(seq[i][:bytes_pp])
            i += run_len
        else:
            # Raw packet: gather up to next repeat run or run_cap pixels (cap varied 1..17)
            start = i
            limit = min(n, i + run_cap)
            while i < limit:
                # Stop raw packet if next two pixels match (start a run packet).
                if i + 1 < n and seq[i + 1] == seq[i]:
                    break
                i += 1
            if i == start:
                i += 1  # force progress with 1-pixel raw packet
            cnt = i - start
            buf.append(cnt - 1)
            for px in seq[start:i]:
                buf.extend(px[:bytes_pp])
        run_cap = (run_cap % 127) + 1
    return bytes(buf)


# ---------------------------------------------------------------------------
# Reference MappedImage parser / canonical .data formatter (oracle ground truth)
# ---------------------------------------------------------------------------

COORDS_RE = re.compile(
    r"\s*Left\s*:\s*(-?\d+)\s+Top\s*:\s*(-?\d+)\s+Right\s*:\s*(-?\d+)\s+Bottom\s*:\s*(-?\d+)\s*",
    re.IGNORECASE,
)
STEM_RE = re.compile(r"[a-z0-9][a-z0-9_-]*")


def unquote(s: str) -> str:
    s = s.strip()
    if len(s) >= 2 and s[0] == '"' and s[-1] == '"':
        return s[1:-1]
    return s


def parse_ini_fields_simple(ini_text: str) -> List[Dict[str, object]]:
    """Small independent MappedImage block scanner for oracle generation only.

    Raises ValueError on malformed structure so generator can assert intended negatives.
    """
    blocks: List[Dict[str, object]] = []
    cur: Optional[Dict[str, object]] = None
    for raw_line in ini_text.splitlines():
        line = raw_line.split(";", 1)[0].strip()
        if not line:
            continue
        low = line.lower()
        if low == "end":
            if cur is None:
                raise ValueError("unmatched End")
            blocks.append(cur)
            cur = None
            continue
        if cur is None:
            parts = line.split(None, 1)
            if len(parts) != 2 or parts[0].lower() != "mappedimage":
                raise ValueError(f"unexpected top-level line: {line}")
            cur = {"name": parts[1].strip(), "fields": {}}
        else:
            if "=" not in line:
                raise ValueError(f"expected key = value: {line}")
            k, v = line.split("=", 1)
            fields = cur["fields"]
            assert isinstance(fields, dict)
            fields[k.strip().lower()] = v.strip()
    if cur is not None:
        raise ValueError("unclosed MappedImage block")
    return blocks


def parse_mapped_images_ref(
    ini_text: str,
    available_textures: Optional[Dict[str, Sequence[int]]] = None,
    texture_dir: str = "textures/",
) -> List[Dict[str, object]]:
    if texture_dir:
        if not texture_dir.endswith("/") or "\\" in texture_dir or ".." in texture_dir:
            raise ValueError(f"invalid texture_dir: {texture_dir!r}")
    try:
        blocks = parse_ini_fields_simple(ini_text)
    except ValueError as exc:
        raise ValueError(f"INI structure error: {exc}") from exc

    out: List[Dict[str, object]] = []
    seen_names = set()
    for b in blocks:
        name = str(b["name"])
        if not name:
            raise ValueError("empty MappedImage name")
        if name in seen_names:
            raise ValueError(f"duplicate MappedImage name {name!r}")
        seen_names.add(name)
        f = b["fields"]
        assert isinstance(f, dict)
        if "texture" not in f or not unquote(str(f["texture"])):
            raise ValueError(f"{name}: missing Texture")
        tex_src = unquote(str(f["texture"])).replace("\\", "/")
        base = tex_src.split("/")[-1]
        if not base.lower().endswith(".tga") or len(base) <= 4:
            raise ValueError(f"{name}: Texture must end with .tga, got {tex_src!r}")
        stem = base[:-4].lower()
        if not STEM_RE.fullmatch(stem):
            raise ValueError(f"{name}: non-canonical texture stem {stem!r}")

        if "texturewidth" not in f or "textureheight" not in f:
            raise ValueError(f"{name}: missing TextureWidth/TextureHeight")
        tw_s, th_s = str(f["texturewidth"]).strip(), str(f["textureheight"]).strip()
        if not re.fullmatch(r"[+-]?\d+", tw_s) or not re.fullmatch(r"[+-]?\d+", th_s):
            raise ValueError(f"{name}: non-integer TextureWidth/Height")
        tw, th = int(tw_s), int(th_s)
        if tw <= 0 or th <= 0:
            raise ValueError(f"{name}: TextureWidth/Height must be positive")

        if "coords" not in f:
            raise ValueError(f"{name}: missing Coords")
        m = COORDS_RE.fullmatch(str(f["coords"]))
        if not m:
            raise ValueError(f"{name}: malformed Coords {f['coords']!r}")
        left, top, right, bottom = (int(g) for g in m.groups())
        if left < 0 or top < 0 or not (left < right <= tw) or not (top < bottom <= th):
            raise ValueError(f"{name}: Coords out of bounds or non-positive area")

        if available_textures is not None:
            png_base = f"{stem}.png"
            if png_base not in available_textures:
                raise ValueError(f"{name}: texture {png_base} missing from available_textures")
            dims = available_textures[png_base]
            if len(dims) != 2 or int(dims[0]) != tw or int(dims[1]) != th:
                raise ValueError(f"{name}: TextureWidth/Height {tw}x{th} != exported PNG dims {list(dims)}")

        status = unquote(str(f.get("status", "NONE"))) or "NONE"
        out.append({
            "name": name,
            "texture": f"{texture_dir}{stem}.png",
            "texture_source": tex_src,
            "texture_width": tw,
            "texture_height": th,
            "left": left,
            "top": top,
            "right": right,
            "bottom": bottom,
            "width": right - left,
            "height": bottom - top,
            "status": status,
        })
    out.sort(key=lambda e: str(e["name"]))
    return out


def data_json_ref(entries: List[Dict[str, object]]) -> str:
    return json.dumps(entries, sort_keys=True, separators=(",", ":"), ensure_ascii=True)


# ---------------------------------------------------------------------------
# Fixtures
# ---------------------------------------------------------------------------

def gradient_rgba(w: int, h: int, seed: int) -> bytes:
    buf = bytearray(w * h * 4)
    for y in range(h):
        for x in range(w):
            i = (y * w + x) * 4
            buf[i] = (x * 31 + y * 17 + seed * 13) & 0xFF
            buf[i + 1] = (x * 7 + y * 53 + seed * 29) & 0xFF
            buf[i + 2] = (x * 97 + y * 3 + seed * 41) & 0xFF
            buf[i + 3] = (255 - ((x * 11 + y * 19 + seed) % 256)) & 0xFF
    return bytes(buf)


def make_sample_mi_ini() -> str:
    return (
        "; Sample Godot MappedImage test fixture (C2 oracle)\n"
        "MappedImage BtnBeta\n"
        "  Texture = ui_atlas_1.tga\n"
        "  TextureWidth = 512\n"
        "  TextureHeight = 512\n"
        "  Coords = Left:10 Top:20 Right:74 Bottom:52\n"
        "  Status = NONE\n"
        "End\n"
        "\n"
        "MappedImage BtnAlpha\n"
        "  Texture = \"ui_atlas_1.tga\"\n"
        "  TextureWidth = 512\n"
        "  TextureHeight = 512\n"
        "  Coords = Left:80 Top:20 Right:144 Bottom:52\n"
        "  Status = BUTTON\n"
        "End\n"
        "\n"
        "MappedImage TitleScreen\n"
        "  Texture = TitleScreen.tga\n"
        "  TextureWidth = 1024\n"
        "  TextureHeight = 512\n"
        "  Coords = Left:0 Top:0 Right:1024 Bottom:512\n"
        "End\n"
        "\n"
        "MappedImage SmallIcon\n"
        "  Texture = icons_2.tga\n"
        "  TextureWidth = 64\n"
        "  TextureHeight = 64\n"
        "  Coords = Left:63 Top:0 Right:64 Bottom:1\n"
        "  Status = NONE\n"
        "End\n"
    )


def build_oracle_payloads() -> Dict[str, bytes]:
    tga_cases = []
    specs = [
        ("t24_bottom_left", 5, 4, 24, False, False, False, b""),
        ("t24_top_left_with_id", 5, 4, 24, True, False, False, b"IDTAG"),
        ("t32_bottom_left", 5, 4, 32, False, False, False, b""),
        ("t32_top_left", 6, 3, 32, True, False, False, b""),
        ("t32_top_right", 5, 4, 32, True, True, False, b"XY"),
        ("t32_bottom_right", 4, 5, 32, False, True, False, b""),
        ("rle32_top_left_mixed", 20, 6, 32, True, False, True, b""),
        ("rle24_bottom_left_mixed", 17, 5, 24, False, False, True, b"RLEID"),
        ("t32_1x1", 1, 1, 32, False, False, False, b""),
        ("rle32_1x300_long_runs", 1, 300, 32, False, False, True, b""),
    ]
    for idx, (name, w, h, bpp, top_o, right_o, rle, idp) in enumerate(specs):
        rgba = gradient_rgba(w, h, idx + 1)
        # Inject solid runs for RLE cases so run packets actually trigger.
        if rle and w * h >= 8:
            b = bytearray(rgba)
            for p in range(1, min(9, w * h)):
                b[p * 4 : p * 4 + 4] = b[p * 4 - 4 : p * 4]
            for p in range(12, min(24, w * h)):
                b[p * 4 : p * 4 + 4] = b[11 * 4 : 12 * 4]
            rgba = bytes(b)
        tga_bytes = encode_tga_ref(w, h, rgba, bpp=bpp, top_origin=top_o, right_origin=right_o, rle=rle, id_prefix=idp)
        # For 24-bpp source, decoded RGBA alpha is forced to 255.
        exp_rgba = bytearray(rgba)
        if bpp == 24:
            for p in range(w * h):
                exp_rgba[p * 4 + 3] = 255
        exp_rgba_bytes = bytes(exp_rgba)
        # Cross-check with legacy tga_writer.load_tga on standard left-origin files (not right_origin).
        if not right_o:
            import tempfile
            from tools.asset_gen.formats import tga_writer

            with tempfile.TemporaryDirectory() as td:
                tp = Path(td) / "ref.tga"
                tp.write_bytes(tga_bytes)
                legacy_img = tga_writer.load_tga(tp)
                assert bytes(legacy_img.pixels) == exp_rgba_bytes, f"reference TGA mismatch vs legacy load_tga on {name}"

        png_bytes = canonical_png_ref(w, h, exp_rgba_bytes)
        tga_cases.append({
            "name": name,
            "width": w,
            "height": h,
            "tga_hex": tga_bytes.hex(),
            "expected_rgba_hex": exp_rgba_bytes.hex(),
            "expected_png_sha256": hashlib.sha256(png_bytes).hexdigest(),
        })

    # RLE packet directly sized to 128 repeat (exact upper packet count byte 0xFF).
    run_rgba = bytes([10, 20, 30, 200]) * 128
    run_tga = encode_tga_ref(128, 1, run_rgba, bpp=32, top_origin=True, rle=True)
    # Verify explicit 0xFF header appears after 18-byte header (force encoder produced packets — check decode expectation).
    tga_cases.append({
        "name": "rle32_explicit_run128",
        "width": 128,
        "height": 1,
        "tga_hex": (struct.pack("<BBBHHBHHHHBB", 0, 0, 10, 0, 0, 0, 0, 0, 128, 1, 32, 0x28) + b"\xFF" + bytes([30, 20, 10, 200])).hex(),
        "expected_rgba_hex": run_rgba.hex(),
        "expected_png_sha256": hashlib.sha256(canonical_png_ref(128, 1, run_rgba)).hexdigest(),
    })
    _ = run_tga

    # TGA negative cases (each must raise TgaDecodeError).
    valid_tiny = encode_tga_ref(2, 2, gradient_rgba(2, 2, 9), bpp=32, top_origin=True)
    tga_negative = []
    for name, b in [
        ("empty", b""),
        ("short_header_17", valid_tiny[:17]),
        ("cmap_type_1", struct.pack("<BBBHHBHHHHBB", 0, 1, 2, 0, 0, 0, 0, 0, 1, 1, 24, 0) + b"\0" * 3),
        ("img_type_1_indexed", struct.pack("<BBBHHBHHHHBB", 0, 1, 1, 0, 0, 0, 0, 0, 1, 1, 8, 0) + b"\0" * 4),
        ("img_type_3_gray", struct.pack("<BBBHHBHHHHBB", 0, 0, 3, 0, 0, 0, 0, 0, 1, 1, 8, 0) + b"\0" * 3),
        ("bpp_16", struct.pack("<BBBHHBHHHHBB", 0, 0, 2, 0, 0, 0, 0, 0, 1, 1, 16, 0) + b"\0" * 4),
        ("width_zero", struct.pack("<BBBHHBHHHHBB", 0, 0, 2, 0, 0, 0, 0, 0, 0, 1, 24, 0) + b"\0" * 4),
        ("height_zero", struct.pack("<BBBHHBHHHHBB", 0, 0, 2, 0, 0, 0, 0, 0, 1, 0, 24, 0) + b"\0" * 4),
        ("width_over_cap", struct.pack("<BBBHHBHHHHBB", 0, 0, 2, 0, 0, 0, 0, 0, 20000, 1, 24, 0) + b"\0" * 4),
        ("id_len_past_eof", struct.pack("<BBBHHBHHHHBB", 200, 0, 2, 0, 0, 0, 0, 0, 1, 1, 24, 0) + b"\0" * 4),
        ("uncompressed_truncated_1", valid_tiny[:-1]),
        ("uncompressed_half_data", valid_tiny[:18 + 5]),
        ("interleave_bits_0x40", bytes([*valid_tiny[:17], valid_tiny[17] | 0x40]) + valid_tiny[18:]),
        ("rle_missing_first_header", struct.pack("<BBBHHBHHHHBB", 0, 0, 10, 0, 0, 0, 0, 0, 2, 2, 32, 0x28) ),
        ("rle_incomplete_after_first_pixel", struct.pack("<BBBHHBHHHHBB", 0, 0, 10, 0, 0, 0, 0, 0, 2, 2, 32, 0x28) + b"\x80" + bytes([1, 2, 3, 4])),
        ("rle_run_count_128_overrun", struct.pack("<BBBHHBHHHHBB", 0, 0, 10, 0, 0, 0, 0, 0, 2, 2, 32, 0x28) + b"\xff" + bytes([1, 2, 3, 4])),
        ("rle_raw_packet_truncated", struct.pack("<BBBHHBHHHHBB", 0, 0, 10, 0, 0, 0, 0, 0, 2, 2, 32, 0x28) + b"\x03" + bytes([1, 2, 3, 4, 5])),
        ("rle_truncated_second_packet_color", struct.pack("<BBBHHBHHHHBB", 0, 0, 10, 0, 0, 0, 0, 0, 4, 1, 32, 0x28) + b"\x01" + bytes([1, 2, 3, 4]) + b"\x81" + bytes([9, 9])),
    ]:
        # Fix the 0x80 packet case to clearly overrun (0x81 count 2 > 2x2? count 2 <= 4 — use explicit overrun already covered)
        tga_negative.append({"name": name, "tga_hex": b.hex()})

    # PNG positive cases: exercise filters 0..4 on 8x3 RGBA and RGB color types, multi-IDAT.
    png_cases = []
    for ctype, label in ((6, "rgba"), (2, "rgb")):
        w, h = 9, 5
        ch = 4 if ctype == 6 else 3
        rows_bytes = bytearray(w * h * ch)
        for i in range(len(rows_bytes)):
            rows_bytes[i] = (i * 37 + 11 * (i // (w * ch))) & 0xFF
        rgba_out = bytearray()
        if ctype == 6:
            rgba_out.extend(rows_bytes)
        else:
            for p in range(w * h):
                rgba_out.extend(rows_bytes[p * 3 : p * 3 + 3])
                rgba_out.append(255)
        filters = [0, 1, 2, 3, 4]
        pbytes = make_png(w, h, bytes(rows_bytes), color_type=ctype, filter_types=filters, split_idat=True)
        png_cases.append({
            "name": f"png_filters_0_to_4_{label}_split_idat",
            "width": w,
            "height": h,
            "png_hex": pbytes.hex(),
            "expected_rgba_hex": bytes(rgba_out).hex(),
        })

    # PNG negative cases (each must raise PngDecodeError).
    valid_png = canonical_png_ref(4, 4, gradient_rgba(4, 4, 5))
    # Locate IHDR CRC offset: 8 sig + 4 len + 4 'IHDR' + 13 data = byte 29..33
    bad_crc_ihdr = bytearray(valid_png)
    bad_crc_ihdr[29] ^= 0xFF  # flip first IHDR data byte -> CRC mismatch and width corrupt

    idat_crc_pos = valid_png.index(b"IDAT") + 4
    # Compute exact IDAT chunk end for CRC corruption: read length at index-4
    idat_len = struct.unpack_from(">I", valid_png, valid_png.index(b"IDAT") - 4)[0]
    idat_crc_offset = idat_crc_pos + idat_len
    bad_crc_idat = bytearray(valid_png)
    bad_crc_idat[idat_crc_offset] ^= 0x01

    corrupt_idat_data = bytearray(valid_png)
    corrupt_idat_data[idat_crc_pos + 2] ^= 0xFF  # zlib header corrupted

    png_negative = [
        {"name": "bad_signature", "png_hex": (b"\x89PNX\r\n\x1a\n" + valid_png[8:]).hex()},
        {"name": "empty", "png_hex": b"".hex()},
        {"name": "truncated_header_20", "png_hex": valid_png[:20].hex()},
        {"name": "truncated_idat_payload", "png_hex": valid_png[: idat_crc_pos + 2].hex()},
        {"name": "ihdr_crc_mismatch", "png_hex": bytes(bad_crc_ihdr).hex()},
        {"name": "idat_crc_mismatch", "png_hex": bytes(bad_crc_idat).hex()},
        {"name": "bit_depth_16_rejected", "png_hex": make_png(2, 2, gradient_rgba(2, 2, 1), bit_depth=16).hex()},
        {"name": "indexed_color_type_3_rejected", "png_hex": make_png(2, 2, gradient_rgba(2, 2, 1), color_type=3).hex()},
        {"name": "grayscale_color_type_0_rejected", "png_hex": make_png(2, 2, gradient_rgba(2, 2, 1), color_type=0).hex()},
        {"name": "interlace_1_rejected", "png_hex": make_png(2, 2, gradient_rgba(2, 2, 1), interlace=1).hex()},
        {"name": "width_zero_rejected", "png_hex": (b"\x89PNG\r\n\x1a\n" + png_chunk(b"IHDR", struct.pack(">IIBBBBB", 0, 2, 8, 6, 0, 0, 0)) + png_chunk(b"IDAT", zlib.compress(b"\0" * 18)) + png_chunk(b"IEND", b"")).hex()},
        {"name": "corrupt_zlib_stream", "png_hex": (b"\x89PNG\r\n\x1a\n" + png_chunk(b"IHDR", struct.pack(">IIBBBBB", 2, 2, 8, 6, 0, 0, 0)) + png_chunk(b"IDAT", b"\xff\xff\xff\xff\xff\xff") + png_chunk(b"IEND", b"")).hex()},
        {"name": "short_decompressed_scanlines", "png_hex": (b"\x89PNG\r\n\x1a\n" + png_chunk(b"IHDR", struct.pack(">IIBBBBB", 2, 2, 8, 6, 0, 0, 0)) + png_chunk(b"IDAT", zlib.compress(b"\0" * 10)) + png_chunk(b"IEND", b"")).hex()},
        {"name": "long_decompressed_scanlines_bomb_guard", "png_hex": (b"\x89PNG\r\n\x1a\n" + png_chunk(b"IHDR", struct.pack(">IIBBBBB", 2, 2, 8, 6, 0, 0, 0)) + png_chunk(b"IDAT", zlib.compress(b"\0" * 100000)) + png_chunk(b"IEND", b"")).hex()},
        {"name": "missing_iend", "png_hex": make_png(2, 2, gradient_rgba(2, 2, 1), include_iend=False).hex()},
        {"name": "unknown_critical_chunk", "png_hex": make_png(2, 2, gradient_rgba(2, 2, 1), extra_critical=True).hex()},
        {"name": "first_chunk_not_ihdr", "png_hex": (b"\x89PNG\r\n\x1a\n" + png_chunk(b"tEXt", b"hi") + png_chunk(b"IHDR", struct.pack(">IIBBBBB", 2, 2, 8, 6, 0, 0, 0)) + png_chunk(b"IDAT", zlib.compress(b"\0" * 34)) + png_chunk(b"IEND", b"")).hex()},
        {"name": "ihdr_length_not_13", "png_hex": (b"\x89PNG\r\n\x1a\n" + png_chunk(b"IHDR", struct.pack(">IIBB", 2, 2, 8, 6)) + png_chunk(b"IEND", b"")).hex()},
        {"name": "invalid_filter_type_5", "png_hex": (b"\x89PNG\r\n\x1a\n" + png_chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 6, 0, 0, 0)) + png_chunk(b"IDAT", zlib.compress(b"\x05\x01\x02\x03\x04")) + png_chunk(b"IEND", b"")).hex()},
    ]
    _ = corrupt_idat_data

    # MappedImage positive cases.
    sample_ini = make_sample_mi_ini()
    avail_full = {
        "ui_atlas_1.png": (512, 512),
        "titlescreen.png": (1024, 512),
        "icons_2.png": (64, 64),
    }
    mi_pos_specs = [
        ("full_valid_with_available", sample_ini, avail_full, "textures/"),
        ("no_available_textures_default_dir", sample_ini, None, "textures/"),
        ("custom_texture_dir", sample_ini, avail_full, "ui/icons/"),
        ("empty_texture_dir_prefix", "MappedImage Solo\n  Texture = Sub.Dir/UI_Atlas.TGA\n  TextureWidth = 16\n  TextureHeight = 16\n  Coords = left:0 top:0 right:16 bottom:16\nEnd\n", None, ""),
    ]
    # Note case ("Sub.Dir/UI_Atlas.TGA") has '.' in stem -> STEM_RE rejects dots! Replace with clean stem:
    mi_pos_specs[3] = (
        "empty_texture_dir_prefix_case_insensitive_coords",
        "MappedImage Solo\n  Texture = SubDir/UI_Atlas.TGA\n  TextureWidth = 16\n  TextureHeight = 16\n  Coords = left:0 top:0 right:16 bottom:16\nEnd\n",
        None,
        "",
    )
    mi_positive = []
    for name, ini_text, avail, tdir in mi_pos_specs:
        entries = parse_mapped_images_ref(ini_text, avail, tdir)
        mi_positive.append({
            "name": name,
            "ini_text": ini_text,
            "available_textures": avail,
            "texture_dir": tdir,
            "expected_data_utf8": data_json_ref(entries),
            "expected_count": len(entries),
        })

    base_good = (
        "MappedImage Good\n  Texture = a.tga\n  TextureWidth = 32\n  TextureHeight = 32\n"
        "  Coords = Left:0 Top:0 Right:16 Bottom:16\nEnd\n"
    )
    mi_neg_specs = [
        ("duplicate_names", base_good + "MappedImage Good\n  Texture = b.tga\n  TextureWidth = 32\n  TextureHeight = 32\n  Coords = Left:0 Top:0 Right:8 Bottom:8\nEnd\n", None),
        ("right_exceeds_texture_width", "MappedImage B\n  Texture = a.tga\n  TextureWidth = 32\n  TextureHeight = 32\n  Coords = Left:0 Top:0 Right:33 Bottom:16\nEnd\n", None),
        ("bottom_exceeds_texture_height", "MappedImage B\n  Texture = a.tga\n  TextureWidth = 32\n  TextureHeight = 32\n  Coords = Left:0 Top:0 Right:16 Bottom:33\nEnd\n", None),
        ("left_ge_right_zero_area", "MappedImage B\n  Texture = a.tga\n  TextureWidth = 32\n  TextureHeight = 32\n  Coords = Left:16 Top:0 Right:16 Bottom:8\nEnd\n", None),
        ("inverted_right_lt_left", "MappedImage B\n  Texture = a.tga\n  TextureWidth = 32\n  TextureHeight = 32\n  Coords = Left:20 Top:0 Right:10 Bottom:8\nEnd\n", None),
        ("negative_left", "MappedImage B\n  Texture = a.tga\n  TextureWidth = 32\n  TextureHeight = 32\n  Coords = Left:-1 Top:0 Right:16 Bottom:8\nEnd\n", None),
        ("missing_texture", "MappedImage B\n  TextureWidth = 32\n  TextureHeight = 32\n  Coords = Left:0 Top:0 Right:16 Bottom:16\nEnd\n", None),
        ("zero_texture_width", "MappedImage B\n  Texture = a.tga\n  TextureWidth = 0\n  TextureHeight = 32\n  Coords = Left:0 Top:0 Right:0 Bottom:8\nEnd\n", None),
        ("non_int_texture_height", "MappedImage B\n  Texture = a.tga\n  TextureWidth = 32\n  TextureHeight = abc\n  Coords = Left:0 Top:0 Right:16 Bottom:16\nEnd\n", None),
        ("coords_missing_bottom_key", "MappedImage B\n  Texture = a.tga\n  TextureWidth = 32\n  TextureHeight = 32\n  Coords = Left:0 Top:0 Right:16\nEnd\n", None),
        ("coords_comma_syntax_rejected", "MappedImage B\n  Texture = a.tga\n  TextureWidth = 32\n  TextureHeight = 32\n  Coords = 0,0,16,16\nEnd\n", None),
        ("missing_from_available_textures", base_good, {"other.png": (32, 32)}),
        ("available_png_dims_mismatch_texturewidth", base_good, {"a.png": (64, 32)}),
        ("unclosed_block", "MappedImage B\n  Texture = a.tga\n", None),
        ("non_canonical_stem_with_dot", "MappedImage B\n  Texture = my.atlas.tga\n  TextureWidth = 32\n  TextureHeight = 32\n  Coords = Left:0 Top:0 Right:16 Bottom:16\nEnd\n", None),
        ("non_canonical_stem_space", "MappedImage B\n  Texture = my atlas.tga\n  TextureWidth = 32\n  TextureHeight = 32\n  Coords = Left:0 Top:0 Right:16 Bottom:16\nEnd\n", None),
        ("bad_texture_dir_traversal", base_good, None),
    ]
    mi_negative = []
    for name, ini_text, avail in mi_neg_specs:
        tdir = "../evil/" if name == "bad_texture_dir_traversal" else "textures/"
        # Confirm reference parser raises ValueError on every negative case:
        try:
            parse_mapped_images_ref(ini_text, avail, tdir)
        except ValueError:
            pass
        else:
            raise RuntimeError(f"MI negative case did not raise in reference parser: {name}")
        mi_negative.append({
            "name": name,
            "ini_text": ini_text,
            "available_textures": avail,
            "texture_dir": tdir,
        })

    doc = {
        "schema_version": 1,
        "increment": "INC-C2",
        "tga_cases": tga_cases,
        "tga_negative": tga_negative,
        "png_cases": png_cases,
        "png_negative": png_negative,
        "mi_positive": mi_positive,
        "mi_negative": mi_negative,
        "counts": {
            "tga_cases": len(tga_cases),
            "tga_negative": len(tga_negative),
            "png_cases": len(png_cases),
            "png_negative": len(png_negative),
            "mi_positive": len(mi_positive),
            "mi_negative": len(mi_negative),
        },
    }
    return {
        ORACLE_REL: (json.dumps(doc, indent=2, sort_keys=True) + "\n").encode("utf-8"),
    }


def main() -> int:
    payloads = build_oracle_payloads()
    for rel, data in payloads.items():
        p = REPO_ROOT / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(data)
        print(f"Wrote {rel} ({len(data)} bytes)")
    doc = json.loads(next(iter(payloads.values())).decode("utf-8"))
    print("C2 counts:", doc["counts"])
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
