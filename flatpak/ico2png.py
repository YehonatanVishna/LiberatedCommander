#!/usr/bin/env python3
"""Extract PNG or 24-bpp BMP ICO frames into standard hicolor RGBA PNG icons."""

import os
import struct
import sys
import zlib

PNG_SIG = b"\x89PNG\r\n\x1a\n"


def make_png(width: int, height: int, rgba: bytes) -> bytes:
    def chunk(tag: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    raw = bytearray()
    stride = width * 4
    for y in range(height):
        raw.append(0)  # Filter type 0 (None)
        raw.extend(rgba[y * stride : (y + 1) * stride])

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return (
        PNG_SIG
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 9))
        + chunk(b"IEND", b"")
    )


def _paeth(a: int, b: int, c: int) -> int:
    p = a + b - c
    pa = abs(p - a)
    pb = abs(p - b)
    pc = abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    if pb <= pc:
        return b
    return c


def decode_png_rgba(blob: bytes) -> tuple[int, int, bytes] | None:
    """Minimal stdlib decoder for non-interlaced 8-bit RGB/RGBA PNGs."""
    if blob[:8] != PNG_SIG:
        return None
    pos = 8
    w = h = color_type = bit_depth = interlace = 0
    idat = bytearray()
    while pos + 8 <= len(blob):
        length, tag = struct.unpack_from(">I4s", blob, pos)
        data = blob[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if tag == b"IHDR":
            w, h, bit_depth, color_type, _comp, _filt, interlace = struct.unpack(
                ">IIBBBBB", data
            )
            if bit_depth != 8 or interlace != 0 or color_type not in (2, 6):
                return None
        elif tag == b"IDAT":
            idat.extend(data)
        elif tag == b"IEND":
            break
    if not w or not h or not idat:
        return None
    bpp = 4 if color_type == 6 else 3
    stride = w * bpp
    raw = zlib.decompress(bytes(idat))
    prev = bytearray(stride)
    out = bytearray(w * h * 4)
    in_pos = 0
    for y in range(h):
        ftype = raw[in_pos]
        in_pos += 1
        row = bytearray(raw[in_pos : in_pos + stride])
        in_pos += stride
        if ftype == 1:
            for i in range(bpp, stride):
                row[i] = (row[i] + row[i - bpp]) & 0xFF
        elif ftype == 2:
            for i in range(stride):
                row[i] = (row[i] + prev[i]) & 0xFF
        elif ftype == 3:
            for i in range(stride):
                a = row[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + ((a + prev[i]) >> 1)) & 0xFF
        elif ftype == 4:
            for i in range(stride):
                a = row[i - bpp] if i >= bpp else 0
                c = prev[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + _paeth(a, prev[i], c)) & 0xFF
        prev = row
        dst_row = y * w * 4
        if bpp == 4:
            out[dst_row : dst_row + w * 4] = row
        else:
            for x in range(w):
                s = x * 3
                d = dst_row + x * 4
                out[d : d + 4] = bytes((row[s], row[s + 1], row[s + 2], 255))
    return w, h, bytes(out)


def decode_ico(data: bytes) -> tuple[dict[int, bytes], dict[int, bytes]]:
    reserved, typ, count = struct.unpack_from("<HHH", data, 0)
    if reserved != 0 or typ != 1:
        raise ValueError("Invalid ICO header")

    png_blobs: dict[int, bytes] = {}
    rgba_icons: dict[int, bytes] = {}
    for i in range(count):
        w, h, _colors, _res, _planes, _bpp, size, offset = struct.unpack_from(
            "<BBBBHHII", data, 6 + i * 16
        )
        width = w or 256
        height = h or 256
        blob = data[offset : offset + size]
        if blob[:8] == PNG_SIG:
            png_blobs[width] = blob
            decoded = decode_png_rgba(blob)
            if decoded is not None:
                rgba_icons[decoded[0]] = decoded[2]
            continue
        (
            hdr_size,
            _bmp_w,
            bmp_h,
            _bmp_planes,
            bmp_bpp,
            compression,
        ) = struct.unpack_from("<IiiHHI", blob, 0)
        if bmp_bpp != 24 or compression != 0:
            continue
        real_h = abs(bmp_h) // 2
        xor_stride = ((width * 3 + 3) // 4) * 4
        and_stride = ((width + 31) // 32) * 4
        xor_off = hdr_size
        and_off = xor_off + xor_stride * real_h

        rgba = bytearray(width * real_h * 4)
        for y in range(real_h):
            src_y = real_h - 1 - y
            xor_row = xor_off + src_y * xor_stride
            and_row = and_off + src_y * and_stride
            for x in range(width):
                b, g, r = blob[xor_row + x * 3 : xor_row + x * 3 + 3]
                mask_byte = blob[and_row + (x >> 3)]
                transparent = (mask_byte >> (7 - (x & 7))) & 1
                dst = (y * width + x) * 4
                rgba[dst : dst + 4] = bytes((r, g, b, 0 if transparent else 255))
        rgba_icons[width] = bytes(rgba)
    return png_blobs, rgba_icons


def resize_bilinear(src: bytes, sw: int, sh: int, dw: int, dh: int) -> bytes:
    dst = bytearray(dw * dh * 4)
    for dy in range(dh):
        fy = (dy + 0.5) * sh / dh - 0.5
        y0 = max(0, min(sh - 1, int(fy)))
        y1 = max(0, min(sh - 1, y0 + 1))
        wy = max(0.0, min(1.0, fy - y0))
        for dx in range(dw):
            fx = (dx + 0.5) * sw / dw - 0.5
            x0 = max(0, min(sw - 1, int(fx)))
            x1 = max(0, min(sw - 1, x0 + 1))
            wx = max(0.0, min(1.0, fx - x0))

            p00 = (y0 * sw + x0) * 4
            p10 = (y0 * sw + x1) * 4
            p01 = (y1 * sw + x0) * 4
            p11 = (y1 * sw + x1) * 4

            out = (dy * dw + dx) * 4
            for c in range(4):
                v0 = src[p00 + c] * (1.0 - wx) + src[p10 + c] * wx
                v1 = src[p01 + c] * (1.0 - wx) + src[p11 + c] * wx
                dst[out + c] = int(round(v0 * (1.0 - wy) + v1 * wy))
    return bytes(dst)


def main() -> None:
    if len(sys.argv) != 4:
        print(f"Usage: {sys.argv[0]} <input.ico> <hicolor_dir> <app_id>", file=sys.stderr)
        sys.exit(1)

    ico_path, hicolor_dir, app_id = sys.argv[1], sys.argv[2], sys.argv[3]
    with open(ico_path, "rb") as f:
        png_blobs, rgba_icons = decode_ico(f.read())

    if not png_blobs and not rgba_icons:
        raise RuntimeError(f"No supported PNG or 24-bpp icons found in {ico_path}")

    largest_size = max(rgba_icons.keys()) if rgba_icons else None
    largest_rgba = rgba_icons[largest_size] if largest_size is not None else None

    for target in (16, 32, 48, 64, 128, 256):
        out_dir = os.path.join(hicolor_dir, f"{target}x{target}", "apps")
        os.makedirs(out_dir, exist_ok=True)
        out_file = os.path.join(out_dir, f"{app_id}.png")
        if target in png_blobs:
            data = png_blobs[target]
        elif target in rgba_icons:
            data = make_png(target, target, rgba_icons[target])
        elif largest_rgba is not None and largest_size is not None:
            resized = resize_bilinear(largest_rgba, largest_size, largest_size, target, target)
            data = make_png(target, target, resized)
        else:
            continue
        with open(out_file, "wb") as out:
            out.write(data)
        print(f"Wrote {out_file}")


if __name__ == "__main__":
    main()
