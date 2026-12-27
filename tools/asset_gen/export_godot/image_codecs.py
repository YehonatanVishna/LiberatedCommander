# SPDX-License-Identifier: GPL-3.0-or-later
"""Pure-stdlib TGA and PNG RGBA codecs for the Godot export pipeline.

All decoding happens fully in memory on ``bytes`` or ``bytearray`` inputs with
no third-party or external imaging dependencies.
"""

from __future__ import annotations

import struct
import zlib

from tools.asset_gen.formats.tga_writer import ImageRGBA

MAX_IMAGE_DIM: int = 16384
MAX_IMAGE_PIXELS: int = 16_000_000


class TgaDecodeError(ValueError):
    """Raised when TGA input is malformed or unsupported."""


class PngDecodeError(ValueError):
    """Raised when PNG input is malformed or unsupported."""


def decode_tga_bytes(raw: bytes) -> ImageRGBA:
    """Decode an uncompressed or RLE 24/32-bit TGA in memory into top-down RGBA.

    Supports all four origin orientations via descriptor bit 0x20 (top origin)
    and descriptor bit 0x10 (right-to-left origin). Uncompressed 24-bit and
    32-bit pixels use BGR/BGRA channel order with alpha forced to 255 for
    24-bit input. Trailing bytes after the pixel stream are ignored, which
    permits TGA 2.0 footer/extension data. All failures raise
    :class:`TgaDecodeError`.
    """
    if not isinstance(raw, (bytes, bytearray)):
        raise TgaDecodeError("expected bytes")
    if len(raw) < 18:
        raise TgaDecodeError("TGA input shorter than 18-byte header")
    try:
        (
            id_len,
            cmap_type,
            img_type,
            _cm_first,
            _cm_len,
            _cm_bits,
            _ox,
            _oy,
            width,
            height,
            bpp,
            descriptor,
        ) = struct.unpack_from("<BBBHHBHHHHBB", raw, 0)
        if cmap_type != 0:
            raise TgaDecodeError(f"unsupported TGA color map type {cmap_type}")
        if img_type not in (2, 10):
            raise TgaDecodeError(f"unsupported TGA image type {img_type}")
        if bpp not in (24, 32):
            raise TgaDecodeError(f"unsupported TGA bits per pixel {bpp}")
        if descriptor & 0xC0:
            raise TgaDecodeError("interleaved TGA formats are unsupported")
        if width < 1 or width > MAX_IMAGE_DIM or height < 1 or height > MAX_IMAGE_DIM:
            raise TgaDecodeError(f"TGA dimensions {width}x{height} out of range")
        total_px = width * height
        if total_px > MAX_IMAGE_PIXELS:
            raise TgaDecodeError(f"TGA pixel count {total_px} exceeds limit")
        bytes_pp = bpp // 8
        pos = 18 + id_len
        n = len(raw)
        top_origin = bool(descriptor & 0x20)
        right_origin = bool(descriptor & 0x10)

        def _dest(stream_index: int) -> int:
            fy, fx = divmod(stream_index, width)
            y = fy if top_origin else (height - 1 - fy)
            x = (width - 1 - fx) if right_origin else fx
            return (y * width + x) * 4

        if img_type == 2:
            if pos + total_px * bytes_pp > n:
                raise TgaDecodeError("truncated uncompressed pixel data")
            out = bytearray(total_px * 4)
            for idx in range(total_px):
                di = _dest(idx)
                out[di] = raw[pos + 2]
                out[di + 1] = raw[pos + 1]
                out[di + 2] = raw[pos]
                out[di + 3] = raw[pos + 3] if bytes_pp == 4 else 255
                pos += bytes_pp
        else:
            min_rle_bytes = ((total_px + 127) // 128) * (1 + bytes_pp)
            if pos > n or (n - pos) < min_rle_bytes:
                raise TgaDecodeError("RLE stream too short for pixel count")
            out = bytearray(total_px * 4)
            i = 0
            while i < total_px:
                if pos >= n:
                    raise TgaDecodeError("truncated RLE packet header")
                pkt = raw[pos]
                pos += 1
                count = (pkt & 0x7F) + 1
                if i + count > total_px:
                    raise TgaDecodeError("RLE packet overruns pixel count")
                if pkt & 0x80:
                    if pos + bytes_pp > n:
                        raise TgaDecodeError("truncated RLE run pixel")
                    b = raw[pos]
                    g = raw[pos + 1]
                    r = raw[pos + 2]
                    a = raw[pos + 3] if bytes_pp == 4 else 255
                    pos += bytes_pp
                    px = bytes((r, g, b, a))
                    for _ in range(count):
                        di = _dest(i)
                        out[di : di + 4] = px
                        i += 1
                else:
                    if pos + count * bytes_pp > n:
                        raise TgaDecodeError("truncated RLE raw packet")
                    for _ in range(count):
                        di = _dest(i)
                        out[di] = raw[pos + 2]
                        out[di + 1] = raw[pos + 1]
                        out[di + 2] = raw[pos]
                        out[di + 3] = raw[pos + 3] if bytes_pp == 4 else 255
                        pos += bytes_pp
                        i += 1
        return ImageRGBA(width, height, out)
    except TgaDecodeError:
        raise
    except (struct.error, IndexError, ValueError, OverflowError, ArithmeticError) as exc:
        raise TgaDecodeError(f"malformed TGA input: {exc}") from exc


def encode_png_rgba(img: ImageRGBA) -> bytes:
    """Encode an RGBA image as deterministic 8-bit filter-0 RGBA PNG bytes."""
    return img.to_png_bytes()


def tga_bytes_to_png_bytes(raw: bytes) -> bytes:
    """Decode TGA bytes and re-encode the pixels as canonical PNG bytes."""
    return encode_png_rgba(decode_tga_bytes(raw))


def decode_png_rgba(raw: bytes) -> ImageRGBA:
    """Decode a non-interlaced 8-bit RGB/RGBA PNG in memory into top-down RGBA.

    Verifies the PNG signature and the CRC32 of every chunk, requiring IHDR
    first and at least one IDAT; contiguous IDAT chunks are concatenated.
    PLTE is permitted for truecolor images while unknown critical chunks are
    rejected. Decompression is bounded to the exact expected scanline size so
    oversized compressed streams cannot allocate unbounded memory. Bytes after
    IEND are ignored. All failures raise :class:`PngDecodeError`.
    """
    if not isinstance(raw, (bytes, bytearray)):
        raise PngDecodeError("expected bytes")
    if len(raw) < 8 or raw[:8] != b"\x89PNG\r\n\x1a\n":
        raise PngDecodeError("bad PNG signature")
    try:
        pos = 8
        n = len(raw)
        seen_ihdr = False
        seen_plte = False
        seen_idat = False
        idat_closed = False
        seen_iend = False
        idat_parts = []
        width = 0
        height = 0
        channels = 0
        while pos < n:
            if pos + 12 > n:
                raise PngDecodeError("truncated chunk header")
            (length,) = struct.unpack_from(">I", raw, pos)
            ctype = bytes(raw[pos + 4 : pos + 8])
            if len(ctype) != 4 or not all(
                (65 <= b <= 90) or (97 <= b <= 122) for b in ctype
            ):
                raise PngDecodeError("invalid PNG chunk type")
            end_data = pos + 8 + length
            end_chunk = end_data + 4
            if end_chunk > n:
                raise PngDecodeError("truncated chunk payload")
            data = bytes(raw[pos + 8 : end_data])
            (crc_stored,) = struct.unpack_from(">I", raw, end_data)
            if (zlib.crc32(ctype + data) & 0xFFFFFFFF) != crc_stored:
                raise PngDecodeError("chunk CRC mismatch")
            pos = end_chunk

            if not seen_ihdr:
                if ctype != b"IHDR":
                    raise PngDecodeError("first chunk must be IHDR")
                if length != 13:
                    raise PngDecodeError("IHDR chunk length must be 13")
                width, height, bit_depth, color_type, comp_m, filt_m, interlace = (
                    struct.unpack(">IIBBBBB", data)
                )
                if (
                    width == 0
                    or height == 0
                    or width > MAX_IMAGE_DIM
                    or height > MAX_IMAGE_DIM
                    or width * height > MAX_IMAGE_PIXELS
                ):
                    raise PngDecodeError(f"invalid PNG dimensions {width}x{height}")
                if bit_depth != 8:
                    raise PngDecodeError(f"unsupported PNG bit depth {bit_depth}")
                if color_type not in (2, 6):
                    raise PngDecodeError(f"unsupported PNG color type {color_type}")
                if comp_m != 0 or filt_m != 0 or interlace != 0:
                    raise PngDecodeError("unsupported PNG compression/filter/interlace")
                channels = 4 if color_type == 6 else 3
                seen_ihdr = True
                continue
            if ctype == b"IHDR":
                raise PngDecodeError("duplicate IHDR chunk")
            if ctype == b"IEND":
                if length != 0:
                    raise PngDecodeError("IEND chunk length must be 0")
                seen_iend = True
                break
            if ctype == b"IDAT":
                if idat_closed:
                    raise PngDecodeError("non-consecutive IDAT chunks")
                seen_idat = True
                idat_parts.append(data)
                continue
            if ctype == b"PLTE":
                if (
                    seen_plte
                    or seen_idat
                    or length == 0
                    or length % 3 != 0
                    or length > 768
                ):
                    raise PngDecodeError("invalid PLTE length or placement")
                seen_plte = True
                continue
            if seen_idat:
                idat_closed = True
            if ctype == b"tRNS":
                raise PngDecodeError("unsupported tRNS transparency chunk")
            if 65 <= ctype[0] <= 90:
                raise PngDecodeError(f"unsupported critical chunk {ctype!r}")

        if not seen_ihdr or not seen_iend or not seen_idat:
            raise PngDecodeError("missing IHDR, IDAT, or IEND")

        expected_raw_len = (width * channels + 1) * height
        d = zlib.decompressobj()
        try:
            decomp = d.decompress(b"".join(idat_parts), expected_raw_len + 1)
        except zlib.error as exc:
            raise PngDecodeError(f"corrupt zlib stream: {exc}") from exc
        if (
            len(decomp) != expected_raw_len
            or d.unconsumed_tail
            or not d.eof
            or d.unused_data
        ):
            raise PngDecodeError("decompressed scanline size or zlib stream mismatch")

        stride = width * channels
        out = bytearray(width * height * channels)
        prev = bytes(stride)
        for y in range(height):
            off = y * (stride + 1)
            ft = decomp[off]
            if ft > 4:
                raise PngDecodeError(f"invalid PNG filter type {ft}")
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
                    p = a + b - c
                    pa = abs(p - a)
                    pb = abs(p - b)
                    pc = abs(p - c)
                    if pa <= pb and pa <= pc:
                        pred = a
                    elif pb <= pc:
                        pred = b
                    else:
                        pred = c
                    v = (v + pred) & 0xFF
                line[x] = v
            out[y * stride : (y + 1) * stride] = line
            prev = bytes(line)

        if channels == 4:
            return ImageRGBA(width, height, out)
        rgba = bytearray(width * height * 4)
        for i in range(width * height):
            rgba[i * 4 : i * 4 + 3] = out[i * 3 : i * 3 + 3]
            rgba[i * 4 + 3] = 255
        return ImageRGBA(width, height, rgba)
    except PngDecodeError:
        raise
    except (struct.error, zlib.error, IndexError, ValueError, OverflowError, ArithmeticError) as exc:
        raise PngDecodeError(f"malformed PNG input: {exc}") from exc
