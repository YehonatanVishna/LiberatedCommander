"""Clean-room Win32 RIFF ACON (.ANI) animated cursor writer and parser.

Emits standard RIFF 'ACON' container with:
- 'anih' (36-byte ANIHEADER)
- optional 'rate' (per-step jiffies array) and 'seq ' (frame sequence indices)
- 'LIST' 'fram' containing padded 'icon' chunks, each a valid 32-bit BGRA .CUR file
  with hotspot X/Y and 1-bit transparency AND mask.
"""

from __future__ import annotations

import struct
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Tuple, Union

AF_ICON = 0x00000001
AF_SEQUENCE = 0x00000002

FrameInput = Union[object, Tuple[int, int, bytes]]


def _extract_rgba(frame: FrameInput) -> Tuple[int, int, bytes]:
    if hasattr(frame, "width") and hasattr(frame, "height") and hasattr(frame, "pixels"):
        return int(frame.width), int(frame.height), bytes(frame.pixels)  # type: ignore[attr-defined]
    w, h, data = frame  # type: ignore[misc]
    return int(w), int(h), bytes(data)


def encode_cur(width: int, height: int, rgba: bytes, hotspot_x: int = 0, hotspot_y: int = 0) -> bytes:
    """Encode a single top-down RGBA frame as a Win32 32-bit BGRA ``.CUR`` file."""
    if len(rgba) != width * height * 4:
        raise ValueError(f"Expected {width * height * 4} RGBA bytes, got {len(rgba)}")

    xor_buf = bytearray(width * height * 4)
    # 1-bit AND mask rows padded to 4-byte (DWORD) boundary
    mask_stride = ((width + 31) // 32) * 4
    and_buf = bytearray(mask_stride * height)

    # DIB bitmap rows are stored bottom-up
    for y in range(height):
        src_y = height - 1 - y
        src_row_off = src_y * width * 4
        dst_row_off = y * width * 4
        and_row_off = y * mask_stride
        for x in range(width):
            sp = src_row_off + x * 4
            dp = dst_row_off + x * 4
            r, g, b, a = rgba[sp], rgba[sp + 1], rgba[sp + 2], rgba[sp + 3]
            xor_buf[dp] = b
            xor_buf[dp + 1] = g
            xor_buf[dp + 2] = r
            xor_buf[dp + 3] = a
            if a < 128:
                and_buf[and_row_off + (x >> 3)] |= 0x80 >> (x & 7)

    # BITMAPINFOHEADER (40 bytes); biHeight is 2 * height for XOR + AND masks
    dib_size = 40 + len(xor_buf) + len(and_buf)
    dib_header = struct.pack(
        "<IiiHHIIiiII",
        40,
        width,
        height * 2,
        1,
        32,
        0,
        len(xor_buf) + len(and_buf),
        0,
        0,
        0,
        0,
    )

    # ICONDIR (6 bytes): reserved=0, type=2 (CUR), count=1
    icondir = struct.pack("<HHH", 0, 2, 1)
    # ICONDIRENTRY (16 bytes): for CUR, planes=hotspot_x, bitcount=hotspot_y
    b_w = width if width < 256 else 0
    b_h = height if height < 256 else 0
    entry = struct.pack(
        "<BBBBHHII",
        b_w,
        b_h,
        0,
        0,
        int(hotspot_x) & 0xFFFF,
        int(hotspot_y) & 0xFFFF,
        dib_size,
        6 + 16,
    )
    return icondir + entry + dib_header + bytes(xor_buf) + bytes(and_buf)


def _riff_chunk(fourcc: bytes, payload: bytes) -> bytes:
    pad = b"\x00" if (len(payload) & 1) else b""
    return fourcc + struct.pack("<I", len(payload)) + payload + pad


def write_ani(
    path: Union[Path, str],
    frames_rgba: Sequence[FrameInput],
    hotspot_x: int = 0,
    hotspot_y: int = 0,
    jiffies: int = 6,
    rates: Optional[Sequence[int]] = None,
    seq: Optional[Sequence[int]] = None,
) -> None:
    """Write a Win32 RIFF ACON ``.ANI`` animated cursor file."""
    if not frames_rgba:
        raise ValueError("ANI cursor requires at least one frame")

    out_path = Path(path)
    out_path.parent.mkdir(parents=True, exist_ok=True)

    cur_chunks: List[bytes] = []
    width = height = 0
    for frame in frames_rgba:
        w, h, rgba = _extract_rgba(frame)
        if width == 0:
            width, height = w, h
        cur_blob = encode_cur(w, h, rgba, hotspot_x=hotspot_x, hotspot_y=hotspot_y)
        cur_chunks.append(_riff_chunk(b"icon", cur_blob))

    num_frames = len(cur_chunks)
    num_steps = len(seq) if seq is not None else (len(rates) if rates is not None else num_frames)
    flags = AF_ICON | (AF_SEQUENCE if seq is not None else 0)

    anih = struct.pack(
        "<9I",
        36,            # cbSize
        num_frames,    # cFrames
        num_steps,     # cSteps
        width,         # cx
        height,        # cy
        32,            # cBitCount
        1,             # cPlanes
        int(jiffies),  # jifRate (1/60s ticks)
        flags,         # fl
    )

    body = bytearray()
    body.extend(b"ACON")
    body.extend(_riff_chunk(b"anih", anih))
    if rates is not None:
        body.extend(_riff_chunk(b"rate", struct.pack(f"<{len(rates)}I", *rates)))
    if seq is not None:
        body.extend(_riff_chunk(b"seq ", struct.pack(f"<{len(seq)}I", *seq)))
    body.extend(_riff_chunk(b"LIST", b"fram" + b"".join(cur_chunks)))

    riff = b"RIFF" + struct.pack("<I", len(body)) + bytes(body)
    out_path.write_bytes(riff)


def parse_ani(path: Union[Path, str]) -> Dict[str, object]:
    """Parse a RIFF ACON ``.ANI`` file for unit testing and validation."""
    data = Path(path).read_bytes()
    if data[:4] != b"RIFF" or data[8:12] != b"ACON":
        raise ValueError("Not a valid RIFF ACON file")
    (riff_size,) = struct.unpack_from("<I", data, 4)
    end = min(len(data), 8 + riff_size)
    pos = 12

    info: Dict[str, object] = {"anih": None, "rate": None, "seq": None, "frames": []}
    while pos + 8 <= end:
        tag = data[pos : pos + 4]
        (size,) = struct.unpack_from("<I", data, pos + 4)
        payload = data[pos + 8 : pos + 8 + size]
        pos += 8 + size + (size & 1)

        if tag == b"anih" and len(payload) == 36:
            vals = struct.unpack("<9I", payload)
            info["anih"] = {
                "cb_size": vals[0],
                "num_frames": vals[1],
                "num_steps": vals[2],
                "cx": vals[3],
                "cy": vals[4],
                "bit_count": vals[5],
                "planes": vals[6],
                "jif_rate": vals[7],
                "flags": vals[8],
            }
        elif tag == b"rate":
            info["rate"] = list(struct.unpack(f"<{len(payload) // 4}I", payload))
        elif tag == b"seq ":
            info["seq"] = list(struct.unpack(f"<{len(payload) // 4}I", payload))
        elif tag == b"LIST" and payload[:4] == b"fram":
            fpos = 4
            frames: List[Dict[str, object]] = []
            while fpos + 8 <= len(payload):
                ftag = payload[fpos : fpos + 4]
                (fsize,) = struct.unpack_from("<I", payload, fpos + 4)
                fblob = payload[fpos + 8 : fpos + 8 + fsize]
                fpos += 8 + fsize + (fsize & 1)
                if ftag == b"icon" and len(fblob) >= 22:
                    reserved, cur_type, count = struct.unpack_from("<HHH", fblob, 0)
                    bw, bh, _cc, _res, hx, hy, dib_sz, dib_off = struct.unpack_from("<BBBBHHII", fblob, 6)
                    frames.append({
                        "reserved": reserved,
                        "type": cur_type,
                        "count": count,
                        "width": bw or 256,
                        "height": bh or 256,
                        "hotspot_x": hx,
                        "hotspot_y": hy,
                        "dib_size": dib_sz,
                        "dib_offset": dib_off,
                        "raw": fblob,
                    })
            info["frames"] = frames
    return info
