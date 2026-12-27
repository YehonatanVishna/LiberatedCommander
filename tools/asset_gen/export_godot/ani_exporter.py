# SPDX-License-Identifier: GPL-3.0-or-later
"""Pure-stdlib Win32 RIFF ACON (.ANI) & 32-bpp .CUR decoder and Godot cursor exporter.

Decodes RIFF 'ACON' animated cursors matching `tools/asset_gen/formats/ani_writer.py`,
extracting canonical PNG frames (`cursors/<stem>/frame_<idx>.png`) and deterministic
`cursors.data` metadata. No Pillow or external dependencies.
"""

from __future__ import annotations

import hashlib
import json
import struct
from dataclasses import dataclass
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Tuple, Union

from tools.asset_gen.export_godot.image_codecs import encode_png_rgba
from tools.asset_gen.export_godot.mapped_images import RESERVED_DEVICE_STEMS, STEM_RE
from tools.asset_gen.formats.tga_writer import ImageRGBA

AF_ICON = 0x00000001
AF_SEQUENCE = 0x00000002

MAX_ANI_BYTES = 8 * 1024 * 1024
MAX_ANI_FRAMES = 256
MAX_ANI_STEPS = 1024
MAX_CURSOR_DIM = 256
MAX_JIFFIES = 3600
MAX_CUR_ENTRIES = 64


class AniExportError(ValueError):
    """Typed error raised when an ANI/CUR file or export directory is invalid."""


@dataclass(frozen=True)
class DecodedCursorFrame:
    width: int
    height: int
    hotspot_x: int
    hotspot_y: int
    rgba: bytes


@dataclass(frozen=True)
class DecodedAniCursor:
    width: int
    height: int
    jiffies: int
    frames: Tuple[DecodedCursorFrame, ...]
    sequence: Tuple[int, ...]
    step_jiffies: Tuple[int, ...]


def _validate_canonical_stem(raw_stem: str) -> str:
    if not isinstance(raw_stem, str) or not raw_stem.isascii():
        raise AniExportError(f"non-ASCII or invalid cursor stem {raw_stem!r}")
    stem = raw_stem.lower()
    if not STEM_RE.fullmatch(stem) or stem in RESERVED_DEVICE_STEMS:
        raise AniExportError(f"non-canonical or reserved cursor stem {raw_stem!r}")
    return stem


def _write_bytes(path: Path, data: bytes) -> None:
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    except (OSError, ValueError, TypeError) as exc:
        raise AniExportError(f"failed writing {path!r}: {exc}") from exc


def _read_bounded(path: Union[Path, str], limit: int) -> bytes:
    try:
        if isinstance(path, str) and "\x00" in path:
            raise AniExportError("path contains NUL byte")
        p = Path(path)
        if "\x00" in str(p):
            raise AniExportError("path contains NUL byte")
        with p.open("rb") as fh:
            data = fh.read(limit + 1)
    except AniExportError:
        raise
    except (OSError, ValueError, TypeError) as exc:
        raise AniExportError(f"failed reading cursor file {path!r}: {exc}") from exc
    if len(data) > limit:
        raise AniExportError(f"cursor file exceeds MAX_ANI_BYTES ({limit}): {path!r}")
    return data


def decode_cur_bytes(raw: bytes) -> DecodedCursorFrame:
    """Decode entry 0 of a Win32 32-bpp uncompressed BGRA ``.CUR`` blob to top-down RGBA."""
    if not isinstance(raw, (bytes, bytearray)):
        raise AniExportError("expected bytes for .CUR input")
    n = len(raw)
    if n < 22 or n > MAX_ANI_BYTES:
        raise AniExportError(f".CUR size {n} out of allowed bounds")
    buf = raw if isinstance(raw, bytes) else bytes(raw)

    try:
        reserved, cur_type, count = struct.unpack_from("<HHH", buf, 0)
        if reserved != 0 or cur_type != 2:
            raise AniExportError(
                f"invalid .CUR ICONDIR header reserved={reserved} type={cur_type}"
            )
        if count < 1 or count > MAX_CUR_ENTRIES:
            raise AniExportError(f"invalid .CUR entry count {count}")
        entries_end = 6 + count * 16
        if entries_end > n:
            raise AniExportError("truncated .CUR ICONDIRENTRY table")

        bw, bh, _colors, _eres, hx, hy, dib_size, dib_offset = struct.unpack_from(
            "<BBBBHHII", buf, 6
        )
        width = bw if bw != 0 else 256
        height = bh if bh != 0 else 256
        if not (1 <= width <= MAX_CURSOR_DIM and 1 <= height <= MAX_CURSOR_DIM):
            raise AniExportError(f".CUR dimensions {width}x{height} out of range")
        if hx >= width or hy >= height:
            raise AniExportError(
                f".CUR hotspot ({hx}, {hy}) outside {width}x{height}"
            )
        if dib_offset < entries_end or dib_size < 40 or dib_offset + dib_size > n:
            raise AniExportError(".CUR DIB offset/size out of bounds")

        (
            bi_size,
            bi_width,
            bi_height,
            bi_planes,
            bi_bit_count,
            bi_compression,
            bi_size_image,
            _xppm,
            _yppm,
            _clr_used,
            _clr_imp,
        ) = struct.unpack_from("<IiiHHIIiiII", buf, dib_offset)

        if bi_size != 40:
            raise AniExportError(f"unsupported BITMAPINFOHEADER size {bi_size}")
        if bi_planes != 1:
            raise AniExportError(f"unsupported .CUR plane count {bi_planes}")
        if bi_bit_count != 32:
            raise AniExportError(f"unsupported .CUR bit count {bi_bit_count}")
        if bi_compression != 0:
            raise AniExportError(f"unsupported .CUR compression {bi_compression}")
        if bi_width != width or bi_height != height * 2:
            raise AniExportError(
                f".CUR DIB dimensions ({bi_width}, {bi_height}) mismatch entry ({width}, {height})"
            )

        xor_size = width * height * 4
        mask_stride = ((width + 31) // 32) * 4
        and_size = mask_stride * height
        if 40 + xor_size + and_size > dib_size:
            raise AniExportError(".CUR DIB buffer smaller than XOR + AND masks")
        if bi_size_image != 0 and bi_size_image != xor_size + and_size:
            raise AniExportError(
                f".CUR biSizeImage {bi_size_image} != expected {xor_size + and_size}"
            )

        xor_off = dib_offset + 40
        and_off = xor_off + xor_size
        pixel_count = width * height
        has_alpha = any(buf[xor_off + i * 4 + 3] != 0 for i in range(pixel_count))

        rgba = bytearray(xor_size)
        for dst_y in range(height):
            src_y = height - 1 - dst_y
            src_row = xor_off + src_y * width * 4
            dst_row = dst_y * width * 4
            and_row = and_off + src_y * mask_stride
            for x in range(width):
                sp = src_row + x * 4
                dp = dst_row + x * 4
                b = buf[sp]
                g = buf[sp + 1]
                r = buf[sp + 2]
                if has_alpha:
                    a = buf[sp + 3]
                else:
                    and_bit = (buf[and_row + (x >> 3)] >> (7 - (x & 7))) & 1
                    a = 0 if and_bit else 255
                rgba[dp] = r
                rgba[dp + 1] = g
                rgba[dp + 2] = b
                rgba[dp + 3] = a

        return DecodedCursorFrame(
            width=width,
            height=height,
            hotspot_x=hx,
            hotspot_y=hy,
            rgba=bytes(rgba),
        )
    except AniExportError:
        raise
    except (struct.error, IndexError, OverflowError, ValueError) as exc:
        raise AniExportError(f"malformed .CUR payload: {exc}") from exc


def decode_ani_bytes(raw: bytes) -> DecodedAniCursor:
    """Parse and strictly validate a Win32 RIFF ``ACON`` (``.ANI``) byte stream."""
    if not isinstance(raw, (bytes, bytearray)):
        raise AniExportError("expected bytes for .ANI input")
    n = len(raw)
    if n < 12 or n > MAX_ANI_BYTES:
        raise AniExportError(f".ANI size {n} out of allowed bounds")
    buf = raw if isinstance(raw, bytes) else bytes(raw)

    try:
        if buf[:4] != b"RIFF" or buf[8:12] != b"ACON":
            raise AniExportError("not a valid RIFF ACON file")
        (riff_size,) = struct.unpack_from("<I", buf, 4)
        if riff_size < 4:
            raise AniExportError(f"invalid RIFF payload size {riff_size}")
        end = 8 + riff_size
        if end != n:
            raise AniExportError(
                f"RIFF size mismatch: header declares {end} bytes, got {n}"
            )

        seen_anih = False
        seen_rate = False
        seen_seq = False
        seen_fram = False

        anih_vals: Optional[Tuple[int, ...]] = None
        rate_vals: Optional[Tuple[int, ...]] = None
        seq_vals: Optional[Tuple[int, ...]] = None
        frames: List[DecodedCursorFrame] = []

        pos = 12
        while pos < end:
            if pos + 8 > end:
                raise AniExportError("truncated RIFF chunk header")
            tag = buf[pos : pos + 4]
            (size,) = struct.unpack_from("<I", buf, pos + 4)
            chunk_start = pos + 8
            chunk_end = chunk_start + size
            next_pos = chunk_end + (size & 1)
            if chunk_end > end or next_pos > end:
                raise AniExportError(f"RIFF chunk {tag!r} extends past container")
            payload = buf[chunk_start:chunk_end]
            pos = next_pos

            if tag == b"anih":
                if seen_anih:
                    raise AniExportError("duplicate anih chunk")
                seen_anih = True
                if len(payload) != 36:
                    raise AniExportError(f"anih chunk must be 36 bytes, got {len(payload)}")
                vals = struct.unpack("<9I", payload)
                (
                    cb_size,
                    num_frames,
                    num_steps,
                    cx,
                    cy,
                    bit_count,
                    planes,
                    jif_rate,
                    flags,
                ) = vals
                if cb_size != 36:
                    raise AniExportError(f"invalid anih cbSize {cb_size}")
                if not (1 <= num_frames <= MAX_ANI_FRAMES):
                    raise AniExportError(f"anih cFrames {num_frames} out of range")
                if not (1 <= num_steps <= MAX_ANI_STEPS):
                    raise AniExportError(f"anih cSteps {num_steps} out of range")
                if not (1 <= cx <= MAX_CURSOR_DIM and 1 <= cy <= MAX_CURSOR_DIM):
                    raise AniExportError(f"anih dimensions {cx}x{cy} out of range")
                if bit_count != 32:
                    raise AniExportError(f"unsupported anih bit count {bit_count}")
                if planes != 1:
                    raise AniExportError(f"unsupported anih planes {planes}")
                if not (1 <= jif_rate <= MAX_JIFFIES):
                    raise AniExportError(f"anih jifRate {jif_rate} out of range")
                if (flags & AF_ICON) == 0:
                    raise AniExportError("anih missing required AF_ICON flag")
                anih_vals = vals
            elif tag == b"rate":
                if seen_rate:
                    raise AniExportError("duplicate rate chunk")
                seen_rate = True
                if len(payload) == 0 or len(payload) % 4 != 0:
                    raise AniExportError("malformed rate chunk length")
                count = len(payload) // 4
                if count > MAX_ANI_STEPS:
                    raise AniExportError(f"rate entry count {count} exceeds cap")
                parsed_rates = struct.unpack(f"<{count}I", payload)
                for r in parsed_rates:
                    if not (1 <= r <= MAX_JIFFIES):
                        raise AniExportError(f"rate jiffy value {r} out of range")
                rate_vals = parsed_rates
            elif tag == b"seq ":
                if seen_seq:
                    raise AniExportError("duplicate seq chunk")
                seen_seq = True
                if len(payload) == 0 or len(payload) % 4 != 0:
                    raise AniExportError("malformed seq chunk length")
                count = len(payload) // 4
                if count > MAX_ANI_STEPS:
                    raise AniExportError(f"seq entry count {count} exceeds cap")
                seq_vals = struct.unpack(f"<{count}I", payload)
            elif tag == b"LIST":
                if len(payload) < 4:
                    raise AniExportError("truncated LIST chunk type")
                list_type = payload[:4]
                if list_type == b"fram":
                    if seen_fram:
                        raise AniExportError("duplicate LIST fram chunk")
                    seen_fram = True
                    fpos = 4
                    fend = len(payload)
                    while fpos < fend:
                        if fpos + 8 > fend:
                            raise AniExportError("truncated LIST fram subchunk header")
                        ftag = payload[fpos : fpos + 4]
                        (fsize,) = struct.unpack_from("<I", payload, fpos + 4)
                        fstart = fpos + 8
                        fchunk_end = fstart + fsize
                        fnext = fchunk_end + (fsize & 1)
                        if fchunk_end > fend or fnext > fend:
                            raise AniExportError(
                                f"LIST fram subchunk {ftag!r} extends past container"
                            )
                        fblob = payload[fstart:fchunk_end]
                        fpos = fnext
                        if ftag == b"icon":
                            if len(frames) >= MAX_ANI_FRAMES:
                                raise AniExportError("ANI frame count exceeds cap")
                            frames.append(decode_cur_bytes(fblob))
                    if not frames:
                        raise AniExportError("LIST fram contains zero icon frames")

        if not seen_anih or anih_vals is None:
            raise AniExportError("missing required anih chunk")
        if not seen_fram:
            raise AniExportError("missing required LIST fram chunk")

        (
            _cb_size,
            num_frames,
            num_steps,
            cx,
            cy,
            _bit_count,
            _planes,
            jif_rate,
            flags,
        ) = anih_vals

        if len(frames) != num_frames:
            raise AniExportError(
                f"anih cFrames {num_frames} != decoded icon count {len(frames)}"
            )
        for idx, frame in enumerate(frames):
            if frame.width != cx or frame.height != cy:
                raise AniExportError(
                    f"frame {idx} size {frame.width}x{frame.height} != anih {cx}x{cy}"
                )

        if (flags & AF_SEQUENCE) != 0 and seq_vals is None:
            raise AniExportError("AF_SEQUENCE set without seq chunk")
        if (flags & AF_SEQUENCE) == 0 and seq_vals is not None:
            raise AniExportError("seq chunk present without AF_SEQUENCE flag")
        if seq_vals is not None:
            if len(seq_vals) != num_steps:
                raise AniExportError(
                    f"seq length {len(seq_vals)} != anih cSteps {num_steps}"
                )
            for idx, fidx in enumerate(seq_vals):
                if fidx >= num_frames:
                    raise AniExportError(
                        f"seq[{idx}]={fidx} out of range for {num_frames} frames"
                    )
            sequence = seq_vals
        else:
            if num_steps != num_frames:
                raise AniExportError(
                    f"anih cSteps {num_steps} != cFrames {num_frames} without seq chunk"
                )
            sequence = tuple(range(num_frames))

        if rate_vals is not None:
            if len(rate_vals) != num_steps:
                raise AniExportError(
                    f"rate length {len(rate_vals)} != anih cSteps {num_steps}"
                )
            step_jiffies = rate_vals
        else:
            step_jiffies = (jif_rate,) * num_steps

        return DecodedAniCursor(
            width=cx,
            height=cy,
            jiffies=jif_rate,
            frames=tuple(frames),
            sequence=sequence,
            step_jiffies=step_jiffies,
        )
    except AniExportError:
        raise
    except (struct.error, IndexError, OverflowError, ValueError) as exc:
        raise AniExportError(f"malformed .ANI payload: {exc}") from exc


def read_ani_file(path: Union[Path, str]) -> DecodedAniCursor:
    """Read and decode an ``.ANI`` file with bounded file size."""
    return decode_ani_bytes(_read_bounded(path, MAX_ANI_BYTES))


def export_cursors(
    cursors_src_dir: Path,
    assets_out: Path,
    data_out: Path,
    *,
    expected_names: Optional[Sequence[str]] = None,
) -> Dict[str, object]:
    """Export all ``.ANI`` cursors in ``cursors_src_dir`` to PNG frames + ``cursors.data``."""
    try:
        src = Path(cursors_src_dir)
        out_assets = Path(assets_out)
        out_data = Path(data_out)
        if not src.is_dir():
            raise AniExportError(f"cursor source directory does not exist: {src}")
        src_resolved = src.resolve()
        ani_files: List[Path] = []
        for entry in sorted(src.iterdir(), key=lambda p: (p.name.lower(), p.name)):
            if entry.suffix.lower() != ".ani":
                continue
            if entry.is_symlink():
                raise AniExportError(f"symlink cursor file rejected: {entry}")
            if not entry.is_file():
                continue
            try:
                entry.resolve().relative_to(src_resolved)
            except ValueError as exc:
                raise AniExportError(f"cursor path escapes source directory: {entry}") from exc
            ani_files.append(entry)
    except AniExportError:
        raise
    except (OSError, ValueError, TypeError) as exc:
        raise AniExportError(f"failed listing cursor directory {cursors_src_dir!r}: {exc}") from exc

    if not ani_files:
        raise AniExportError(f"no .ANI cursor files found in {src}")

    seen_stems: Dict[str, str] = {}
    cursor_items: List[Tuple[str, str, Path]] = []
    for path in ani_files:
        lower_stem = _validate_canonical_stem(path.stem)
        if lower_stem in seen_stems:
            raise AniExportError(
                f"case-folded cursor filename collision: {seen_stems[lower_stem]!r} vs {path.name!r}"
            )
        seen_stems[lower_stem] = path.name
        cursor_items.append((path.stem, lower_stem, path))

    if expected_names is not None:
        if (
            not isinstance(expected_names, (list, tuple, set, frozenset))
            or not all(isinstance(x, str) for x in expected_names)
        ):
            raise AniExportError("expected_names must be a sequence/set of strings")
        exp_set = set(expected_names)
        got_set = {name for name, _, _ in cursor_items}
        if got_set != exp_set:
            missing = sorted(exp_set - got_set)
            extra = sorted(got_set - exp_set)
            raise AniExportError(
                f"cursor roster mismatch: missing={missing}, unexpected={extra}"
            )

    cursor_items.sort(key=lambda item: item[0])
    out_entries: List[Dict[str, object]] = []
    png_hashes: Dict[str, str] = {}
    total_frames = 0

    for name, lower_stem, path in cursor_items:
        ani = read_ani_file(path)
        hx = ani.frames[0].hotspot_x
        hy = ani.frames[0].hotspot_y
        for idx, frame in enumerate(ani.frames):
            if frame.hotspot_x != hx or frame.hotspot_y != hy:
                raise AniExportError(
                    f"{name}: frame {idx} hotspot ({frame.hotspot_x}, {frame.hotspot_y}) != ({hx}, {hy})"
                )

        frame_paths: List[str] = []
        for idx, frame in enumerate(ani.frames):
            rel_png = f"cursors/{lower_stem}/frame_{idx}.png"
            png_bytes = encode_png_rgba(
                ImageRGBA(frame.width, frame.height, bytearray(frame.rgba))
            )
            _write_bytes(out_assets / rel_png, png_bytes)
            png_hashes[rel_png] = hashlib.sha256(png_bytes).hexdigest()
            frame_paths.append(rel_png)
            total_frames += 1

        out_entries.append(
            {
                "default_frame": 0,
                "fps": round(60.0 / ani.jiffies, 6),
                "frames": frame_paths,
                "height": ani.height,
                "hotspot_x": hx,
                "hotspot_y": hy,
                "jiffies": ani.jiffies,
                "name": name,
                "sequence": list(ani.sequence),
                "step_jiffies": list(ani.step_jiffies),
                "width": ani.width,
            }
        )

    names_present = {str(e["name"]) for e in out_entries}
    if expected_names is None or "Normal" in expected_names:
        if "Normal" not in names_present:
            raise AniExportError("missing required default cursor 'Normal'")
        default_cursor = "Normal"
    else:
        default_cursor = str(out_entries[0]["name"])

    payload = {
        "cursors": out_entries,
        "default_cursor": default_cursor,
        "schema_version": 1,
    }
    try:
        json_bytes = json.dumps(
            payload,
            sort_keys=True,
            separators=(",", ":"),
            ensure_ascii=True,
            allow_nan=False,
        ).encode("utf-8")
    except (TypeError, ValueError, RecursionError) as exc:
        raise AniExportError(f"failed serializing cursors.data: {exc}") from exc

    data_path = out_data / "cursors.data"
    _write_bytes(data_path, json_bytes)

    return {
        "cursors_count": len(out_entries),
        "total_frames": total_frames,
        "default_cursor": default_cursor,
        "cursors_data_sha256": hashlib.sha256(json_bytes).hexdigest(),
        "frame_sha256s": png_hashes,
    }
