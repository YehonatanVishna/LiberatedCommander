"""Clean-room pure-Python RGBA image, TGA, BMP, PNG, ICO, ZHCA, and atlas writer.

Zero pip dependencies: uses stdlib + ImageMagick `convert` only when decoding
non-TGA input formats (e.g., PNG).
"""

from __future__ import annotations

import math
import struct
import subprocess
import zlib
from pathlib import Path
from typing import Callable, Dict, Iterable, List, Optional, Sequence, Tuple, Union

RGBA = Tuple[int, int, int, int]
MaskFn = Callable[[int, int, RGBA], bool]


def _png_chunk(chunk_type: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(chunk_type + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + chunk_type + data + struct.pack(">I", crc)


class ImageRGBA:
    """Lightweight top-down row-major 8-bit RGBA image container."""

    __slots__ = ("width", "height", "pixels")

    def __init__(self, width: int, height: int, pixels: Optional[bytearray] = None) -> None:
        if width <= 0 or height <= 0:
            raise ValueError(f"Invalid image dimensions: {width}x{height}")
        self.width = int(width)
        self.height = int(height)
        expected = self.width * self.height * 4
        if pixels is None:
            self.pixels = bytearray(expected)
        else:
            if len(pixels) != expected:
                raise ValueError(f"Expected {expected} RGBA bytes, got {len(pixels)}")
            self.pixels = pixels if isinstance(pixels, bytearray) else bytearray(pixels)

    @classmethod
    def new(cls, width: int, height: int, color: RGBA = (0, 0, 0, 255)) -> "ImageRGBA":
        r, g, b, a = (c & 0xFF for c in color)
        px = bytearray(bytes((r, g, b, a)) * (width * height))
        return cls(width, height, px)

    @classmethod
    def from_bytes(cls, width: int, height: int, data: bytes) -> "ImageRGBA":
        return cls(width, height, bytearray(data))

    def copy(self) -> "ImageRGBA":
        return ImageRGBA(self.width, self.height, bytearray(self.pixels))

    def get_pixel(self, x: int, y: int) -> RGBA:
        if not (0 <= x < self.width and 0 <= y < self.height):
            raise IndexError(f"Pixel out of bounds: ({x}, {y}) for {self.width}x{self.height}")
        i = (y * self.width + x) * 4
        return (self.pixels[i], self.pixels[i + 1], self.pixels[i + 2], self.pixels[i + 3])

    def set_pixel(self, x: int, y: int, color: RGBA) -> None:
        if not (0 <= x < self.width and 0 <= y < self.height):
            return
        i = (y * self.width + x) * 4
        self.pixels[i] = color[0] & 0xFF
        self.pixels[i + 1] = color[1] & 0xFF
        self.pixels[i + 2] = color[2] & 0xFF
        self.pixels[i + 3] = color[3] & 0xFF

    def fill_rect(self, x: int, y: int, w: int, h: int, color: RGBA) -> None:
        x0 = max(0, x)
        y0 = max(0, y)
        x1 = min(self.width, x + w)
        y1 = min(self.height, y + h)
        if x1 <= x0 or y1 <= y0:
            return
        row_bytes = bytes((color[0] & 0xFF, color[1] & 0xFF, color[2] & 0xFF, color[3] & 0xFF)) * (x1 - x0)
        for py in range(y0, y1):
            start = (py * self.width + x0) * 4
            self.pixels[start : start + len(row_bytes)] = row_bytes

    def crop(self, x: int, y: int, w: int, h: int) -> "ImageRGBA":
        out = ImageRGBA.new(w, h, (0, 0, 0, 0))
        for dy in range(h):
            sy = y + dy
            if sy < 0 or sy >= self.height:
                continue
            src_x0 = max(0, x)
            src_x1 = min(self.width, x + w)
            if src_x1 <= src_x0:
                continue
            dx0 = src_x0 - x
            span = (src_x1 - src_x0) * 4
            si = (sy * self.width + src_x0) * 4
            di = (dy * w + dx0) * 4
            out.pixels[di : di + span] = self.pixels[si : si + span]
        return out

    def blit(self, src: "ImageRGBA", dst_x: int, dst_y: int, alpha_blend: bool = False) -> None:
        for sy in range(src.height):
            dy = dst_y + sy
            if dy < 0 or dy >= self.height:
                continue
            if not alpha_blend:
                sx0 = max(0, -dst_x)
                sx1 = min(src.width, self.width - dst_x)
                if sx1 <= sx0:
                    continue
                span = (sx1 - sx0) * 4
                si = (sy * src.width + sx0) * 4
                di = (dy * self.width + (dst_x + sx0)) * 4
                self.pixels[di : di + span] = src.pixels[si : si + span]
            else:
                for sx in range(src.width):
                    dx = dst_x + sx
                    if dx < 0 or dx >= self.width:
                        continue
                    si = (sy * src.width + sx) * 4
                    di = (dy * self.width + dx) * 4
                    sa = src.pixels[si + 3] / 255.0
                    inv = 1.0 - sa
                    da = self.pixels[di + 3] / 255.0
                    oa = sa + da * inv
                    if oa > 0.0:
                        self.pixels[di] = int((src.pixels[si] * sa + self.pixels[di] * da * inv) / oa)
                        self.pixels[di + 1] = int((src.pixels[si + 1] * sa + self.pixels[di + 1] * da * inv) / oa)
                        self.pixels[di + 2] = int((src.pixels[si + 2] * sa + self.pixels[di + 2] * da * inv) / oa)
                        self.pixels[di + 3] = int(oa * 255.0)

    def resize_nn(self, new_w: int, new_h: int) -> "ImageRGBA":
        out = ImageRGBA(new_w, new_h)
        sx_scale = self.width / new_w
        sy_scale = self.height / new_h
        src = self.pixels
        dst = out.pixels
        sw = self.width
        for y in range(new_h):
            sy = min(self.height - 1, int(y * sy_scale))
            srow = sy * sw * 4
            drow = y * new_w * 4
            for x in range(new_w):
                sx = min(sw - 1, int(x * sx_scale))
                si = srow + sx * 4
                di = drow + x * 4
                dst[di : di + 4] = src[si : si + 4]
        return out

    def resize_bilinear(self, new_w: int, new_h: int) -> "ImageRGBA":
        if new_w == self.width and new_h == self.height:
            return self.copy()
        out = ImageRGBA(new_w, new_h)
        src = self.pixels
        dst = out.pixels
        sw, sh = self.width, self.height
        x_ratio = (sw - 1) / max(1, new_w - 1) if new_w > 1 else 0.0
        y_ratio = (sh - 1) / max(1, new_h - 1) if new_h > 1 else 0.0
        for y in range(new_h):
            fy = y * y_ratio
            y0 = int(fy)
            y1 = min(sh - 1, y0 + 1)
            wy = fy - y0
            iwy = 1.0 - wy
            for x in range(new_w):
                fx = x * x_ratio
                x0 = int(fx)
                x1 = min(sw - 1, x0 + 1)
                wx = fx - x0
                iwx = 1.0 - wx
                p00 = (y0 * sw + x0) * 4
                p10 = (y0 * sw + x1) * 4
                p01 = (y1 * sw + x0) * 4
                p11 = (y1 * sw + x1) * 4
                di = (y * new_w + x) * 4
                w00 = iwx * iwy
                w10 = wx * iwy
                w01 = iwx * wy
                w11 = wx * wy
                for c in range(4):
                    v = (
                        src[p00 + c] * w00
                        + src[p10 + c] * w10
                        + src[p01 + c] * w01
                        + src[p11 + c] * w11
                    )
                    dst[di + c] = max(0, min(255, int(round(v))))
        return out

    def to_png_bytes(self) -> bytes:
        """Encode as an 8-bit RGBA PNG using pure-Python stdlib ``zlib``."""
        raw_rows = bytearray()
        stride = self.width * 4
        for y in range(self.height):
            raw_rows.append(0)  # filter type None
            start = y * stride
            raw_rows.extend(self.pixels[start : start + stride])
        ihdr = struct.pack(">IIBBBBB", self.width, self.height, 8, 6, 0, 0, 0)
        idat = zlib.compress(bytes(raw_rows), level=6)
        return b"\x89PNG\r\n\x1a\n" + _png_chunk(b"IHDR", ihdr) + _png_chunk(b"IDAT", idat) + _png_chunk(b"IEND", b"")

    def save_png(self, path: Union[Path, str]) -> None:
        out_path = Path(path)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_bytes(self.to_png_bytes())

    def save_tga(self, path: Union[Path, str], bits: int = 32, flip_v: bool = True) -> None:
        """Write an uncompressed 24-bit BGR or 32-bit BGRA TGA image.

        When ``flip_v=True`` (default), writes standard bottom-up TGA with
        descriptor origin bit cleared (0x08 for 32-bit alpha, 0x00 for 24-bit).
        """
        if bits not in (24, 32):
            raise ValueError(f"TGA bits must be 24 or 32, got {bits}")
        out_path = Path(path)
        out_path.parent.mkdir(parents=True, exist_ok=True)

        alpha_bits = 8 if bits == 32 else 0
        origin_bit = 0x00 if flip_v else 0x20
        descriptor = origin_bit | alpha_bits
        header = struct.pack(
            "<BBBHHBHHHHBB",
            0,             # id length
            0,             # color map type
            2,             # uncompressed true-color
            0, 0, 0,       # color map spec
            0, 0,          # x/y origin
            self.width,
            self.height,
            bits,
            descriptor,
        )

        bpp = bits // 8
        buf = bytearray(self.width * self.height * bpp)
        src = self.pixels
        for y in range(self.height):
            src_y = (self.height - 1 - y) if flip_v else y
            srow = src_y * self.width * 4
            drow = y * self.width * bpp
            for x in range(self.width):
                si = srow + x * 4
                di = drow + x * bpp
                buf[di] = src[si + 2]      # B
                buf[di + 1] = src[si + 1]  # G
                buf[di + 2] = src[si]      # R
                if bpp == 4:
                    buf[di + 3] = src[si + 3]  # A

        out_path.write_bytes(header + bytes(buf))

    def save_bmp(self, path: Union[Path, str], width: Optional[int] = None, height: Optional[int] = None, bits: int = 24) -> None:
        """Write an uncompressed Windows BMP (24-bit BGR or 32-bit BGRA)."""
        if bits not in (24, 32):
            raise ValueError(f"BMP bits must be 24 or 32, got {bits}")
        img = self
        if (width is not None and width != self.width) or (height is not None and height != self.height):
            img = self.resize_bilinear(width or self.width, height or self.height)

        out_path = Path(path)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        bpp = bits // 8
        row_raw = img.width * bpp
        row_stride = (row_raw + 3) & ~3
        pixel_bytes = bytearray(row_stride * img.height)
        for y in range(img.height):
            sy = img.height - 1 - y  # bottom-up
            srow = sy * img.width * 4
            drow = y * row_stride
            for x in range(img.width):
                si = srow + x * 4
                di = drow + x * bpp
                pixel_bytes[di] = img.pixels[si + 2]
                pixel_bytes[di + 1] = img.pixels[si + 1]
                pixel_bytes[di + 2] = img.pixels[si]
                if bpp == 4:
                    pixel_bytes[di + 3] = img.pixels[si + 3]

        data_offset = 14 + 40
        file_size = data_offset + len(pixel_bytes)
        file_header = struct.pack("<2sIHHI", b"BM", file_size, 0, 0, data_offset)
        info_header = struct.pack(
            "<IiiHHIIiiII",
            40,
            img.width,
            img.height,
            1,
            bits,
            0,
            len(pixel_bytes),
            2835,
            2835,
            0,
            0,
        )
        out_path.write_bytes(file_header + info_header + bytes(pixel_bytes))

    def save_ico(self, path: Union[Path, str], sizes: Sequence[int] = (16, 32, 48, 64)) -> None:
        """Write a multi-size Windows ``.ICO`` file embedding PNG frames."""
        out_path = Path(path)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        frames: List[Tuple[int, bytes]] = []
        for s in sizes:
            resized = self.resize_bilinear(s, s)
            frames.append((s, resized.to_png_bytes()))

        icondir = struct.pack("<HHH", 0, 1, len(frames))
        entries = bytearray()
        payloads = bytearray()
        offset = 6 + 16 * len(frames)
        for s, png_data in frames:
            dim_byte = s if s < 256 else 0
            entries.extend(struct.pack("<BBBBHHII", dim_byte, dim_byte, 0, 0, 1, 32, len(png_data), offset))
            payloads.extend(png_data)
            offset += len(png_data)
        out_path.write_bytes(icondir + bytes(entries) + bytes(payloads))


def load_tga(path: Union[Path, str]) -> ImageRGBA:
    """Native pure-Python loader for uncompressed and RLE 24/32-bit TGA files."""
    data = Path(path).read_bytes()
    id_len, cmap_type, img_type, _cm_first, _cm_len, _cm_bits, _ox, _oy, width, height, bpp, descriptor = (
        struct.unpack_from("<BBBHHBHHHHBB", data, 0)
    )
    if cmap_type != 0 or img_type not in (2, 10) or bpp not in (24, 32):
        raise ValueError(f"Unsupported TGA format: type={img_type}, bpp={bpp}, cmap={cmap_type}")

    bytes_pp = bpp // 8
    pos = 18 + id_len
    total_px = width * height
    raw_px = bytearray(total_px * 4)

    def _store(idx: int, b: int, g: int, r: int, a: int) -> None:
        di = idx * 4
        raw_px[di] = r
        raw_px[di + 1] = g
        raw_px[di + 2] = b
        raw_px[di + 3] = a

    if img_type == 2:
        for i in range(total_px):
            b = data[pos]
            g = data[pos + 1]
            r = data[pos + 2]
            a = data[pos + 3] if bytes_pp == 4 else 255
            pos += bytes_pp
            _store(i, b, g, r, a)
    else:
        i = 0
        while i < total_px:
            pkt = data[pos]
            pos += 1
            count = (pkt & 0x7F) + 1
            if pkt & 0x80:
                b = data[pos]
                g = data[pos + 1]
                r = data[pos + 2]
                a = data[pos + 3] if bytes_pp == 4 else 255
                pos += bytes_pp
                for _ in range(count):
                    _store(i, b, g, r, a)
                    i += 1
            else:
                for _ in range(count):
                    b = data[pos]
                    g = data[pos + 1]
                    r = data[pos + 2]
                    a = data[pos + 3] if bytes_pp == 4 else 255
                    pos += bytes_pp
                    _store(i, b, g, r, a)
                    i += 1

    top_origin = bool(descriptor & 0x20)
    if top_origin:
        return ImageRGBA(width, height, raw_px)

    flipped = bytearray(total_px * 4)
    stride = width * 4
    for y in range(height):
        src_y = height - 1 - y
        flipped[y * stride : (y + 1) * stride] = raw_px[src_y * stride : (src_y + 1) * stride]
    return ImageRGBA(width, height, flipped)


def load_image(path: Union[Path, str]) -> ImageRGBA:
    """Load an image file (native TGA decoder; ImageMagick ``convert`` for PNG/other)."""
    p = Path(path)
    if p.suffix.lower() == ".tga":
        return load_tga(p)

    # Query dimensions via identify or ImageMagick convert
    dim_proc = subprocess.run(
        ["identify", "-format", "%w %h", str(p)],
        check=True,
        capture_output=True,
        text=True,
    )
    w_str, h_str = dim_proc.stdout.strip().split()
    width, height = int(w_str), int(h_str)

    raw_proc = subprocess.run(
        ["convert", str(p), "-depth", "8", "rgba:-"],
        check=True,
        capture_output=True,
    )
    return ImageRGBA.from_bytes(width, height, raw_proc.stdout)


def encode_zhca(
    img: ImageRGBA,
    mask_fn: MaskFn,
    team_alpha: int = 128,
    save_path: Optional[Union[Path, str]] = None,
) -> ImageRGBA:
    """Encode Zero Hour team-color mask (ZHCA) into the alpha channel.

    Pixels where ``mask_fn(x, y, (r, g, b, a))`` is True get ``alpha = team_alpha`` (< 255);
    non-team pixels get ``alpha = 255``.
    """
    if not (0 <= team_alpha < 255):
        raise ValueError(f"team_alpha must be in [0, 254], got {team_alpha}")
    out = img.copy()
    px = out.pixels
    for y in range(out.height):
        row_off = y * out.width * 4
        for x in range(out.width):
            i = row_off + x * 4
            rgba = (px[i], px[i + 1], px[i + 2], px[i + 3])
            px[i + 3] = team_alpha if mask_fn(x, y, rgba) else 255
    if save_path is not None:
        out.save_tga(save_path, bits=32, flip_v=True)
    return out


def pack_atlas(
    images: Sequence[Tuple[str, ImageRGBA]],
    size: int = 512,
    padding: int = 1,
    texture_name: str = "atlas.tga",
    background: RGBA = (0, 0, 0, 0),
) -> Tuple[ImageRGBA, List[Dict[str, object]]]:
    """Shelf-pack named ``ImageRGBA`` sprites into a single square atlas.

    Returns ``(atlas_ImageRGBA, mapped_image_entries)``.
    """
    atlas = ImageRGBA.new(size, size, background)
    # Sort tallest-first for tight shelf packing while keeping deterministic tie-break
    ordered = sorted(images, key=lambda item: (-item[1].height, item[0]))

    cur_x = padding
    cur_y = padding
    row_h = 0
    entries: List[Dict[str, object]] = []

    for name, img in ordered:
        if img.width + 2 * padding > size or img.height + 2 * padding > size:
            raise ValueError(f"Image {name!r} ({img.width}x{img.height}) exceeds atlas size {size}")
        if cur_x + img.width + padding > size:
            cur_x = padding
            cur_y += row_h + padding
            row_h = 0
        if cur_y + img.height + padding > size:
            raise ValueError(f"Atlas overflow ({size}x{size}) while packing {name!r}")

        atlas.blit(img, cur_x, cur_y, alpha_blend=False)
        left = cur_x
        top = cur_y
        right = cur_x + img.width
        bottom = cur_y + img.height
        entries.append({
            "name": name,
            "texture": texture_name,
            "texture_width": size,
            "texture_height": size,
            "left": left,
            "top": top,
            "right": right,
            "bottom": bottom,
            "status": "NONE",
            "coords": (left, top, right, bottom),
        })
        cur_x += img.width + padding
        row_h = max(row_h, img.height)

    return atlas, entries


def format_mapped_images_ini(entries: Iterable[Dict[str, object]]) -> str:
    """Format ``MappedImage`` INI definitions for SAGE UI atlases."""
    blocks: List[str] = []
    for e in entries:
        blocks.append(
            f"MappedImage {e['name']}\n"
            f"  Texture = {e['texture']}\n"
            f"  TextureWidth = {e['texture_width']}\n"
            f"  TextureHeight = {e['texture_height']}\n"
            f"  Coords = Left:{e['left']} Top:{e['top']} Right:{e['right']} Bottom:{e['bottom']}\n"
            f"  Status = {e.get('status', 'NONE')}\n"
            f"End\n"
        )
    return "\n".join(blocks)
