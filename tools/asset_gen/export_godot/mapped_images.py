# SPDX-License-Identifier: GPL-3.0-or-later
"""MappedImage INI parser and canonical JSON exporter for Godot UI atlases."""

from __future__ import annotations

import json
import re
from collections.abc import Mapping
from typing import Dict, List, Optional, Sequence

from tools.asset_gen.godot_port import ini_reader

COORDS_RE = re.compile(
    r"\s*Left\s*:\s*(-?[0-9]{1,10})\s+Top\s*:\s*(-?[0-9]{1,10})\s+Right\s*:\s*(-?[0-9]{1,10})\s+Bottom\s*:\s*(-?[0-9]{1,10})\s*",
    re.IGNORECASE,
)
STEM_RE = re.compile(r"[a-z0-9][a-z0-9_-]*")
_INT_RE = re.compile(r"[+-]?[0-9]+")
RESERVED_DEVICE_STEMS = (
    {"con", "prn", "aux", "nul"}
    | {f"com{i}" for i in range(1, 10)}
    | {f"lpt{i}" for i in range(1, 10)}
)


class MappedImageError(ValueError):
    """Raised when MappedImage INI content is malformed or inconsistent."""


def _field(blk: ini_reader.IniBlock, name: str) -> Optional[str]:
    target = name.lower()
    matching = [k for k in blk.fields if k.lower() == target]
    if len(matching) > 1:
        raise MappedImageError(
            f"ambiguous case-variant duplicate field {name!r}: {matching}"
        )
    if not matching:
        return None
    vals = blk.fields[matching[0]]
    return vals[-1] if vals else None


def _unquote(s: str) -> str:
    s = s.strip()
    if len(s) >= 2 and s[0] == '"' and s[-1] == '"':
        return s[1:-1]
    return s


def _parse_positive_int_field(blk: ini_reader.IniBlock, field_name: str, name: str) -> int:
    raw = _field(blk, field_name)
    if raw is None:
        raise MappedImageError(f"{name}: missing {field_name}")
    s = raw.strip()
    if not _INT_RE.fullmatch(s) or len(s.lstrip("+-")) > 10:
        raise MappedImageError(f"{name}: invalid {field_name} {raw!r}")
    value = int(s)
    if value <= 0:
        raise MappedImageError(f"{name}: {field_name} must be positive")
    return value


def parse_mapped_images(
    ini_text: str,
    available_textures: Optional[Mapping[str, Sequence[int]]] = None,
    texture_dir: str = "textures/",
) -> List[Dict[str, object]]:
    """Parse ``MappedImage`` INI blocks into deterministic export entries.

    Block keywords are matched case-insensitively, as in SAGE INI files.
    Entries are returned sorted by ``name`` and include the exported PNG path,
    source texture path, texture and image dimensions, rectangle bounds, and
    status. When ``available_textures`` is supplied it maps lowercase PNG
    basenames to actual ``(width, height)`` integer pairs and every referenced
    atlas must exist with matching dimensions.
    """
    if not isinstance(ini_text, str):
        raise MappedImageError("ini_text must be str")
    try:
        if not isinstance(texture_dir, str):
            raise MappedImageError("texture_dir must be str")
        if texture_dir:
            if (
                not texture_dir.endswith("/")
                or "\\" in texture_dir
                or ".." in texture_dir
            ):
                raise MappedImageError(f"invalid texture_dir: {texture_dir!r}")

        blocks = [
            b
            for b in ini_reader.parse_ini(ini_text)
            if b.type.lower() == "mappedimage"
        ]
        out: List[Dict[str, object]] = []
        seen_names = set()
        for blk in blocks:
            name = blk.name
            if not name:
                raise MappedImageError("empty MappedImage name")
            if name in seen_names:
                raise MappedImageError(f"duplicate MappedImage name {name!r}")
            seen_names.add(name)

            tex_raw = _field(blk, "Texture")
            if tex_raw is None or not _unquote(tex_raw):
                raise MappedImageError(f"{name}: missing Texture")
            tex_src = _unquote(tex_raw).replace("\\", "/")
            base = tex_src.split("/")[-1]
            if not base.lower().endswith(".tga") or len(base) <= 4:
                raise MappedImageError(f"{name}: Texture must end with .tga, got {tex_src!r}")
            stem = base[:-4].lower()
            if not STEM_RE.fullmatch(stem) or stem in RESERVED_DEVICE_STEMS:
                raise MappedImageError(f"{name}: non-canonical or reserved texture stem {stem!r}")

            tw = _parse_positive_int_field(blk, "TextureWidth", name)
            th = _parse_positive_int_field(blk, "TextureHeight", name)

            coords_raw = _field(blk, "Coords")
            if coords_raw is None:
                raise MappedImageError(f"{name}: missing Coords")
            m = COORDS_RE.fullmatch(coords_raw)
            if not m:
                raise MappedImageError(f"{name}: malformed Coords {coords_raw!r}")
            left, top, right, bottom = (int(g) for g in m.groups())
            if (
                left < 0
                or top < 0
                or not (left < right <= tw)
                or not (top < bottom <= th)
            ):
                raise MappedImageError(f"{name}: Coords out of bounds or non-positive area")

            if available_textures is not None:
                png_base = f"{stem}.png"
                try:
                    present = png_base in available_textures
                except TypeError as exc:
                    raise MappedImageError(
                        f"{name}: available_textures not a mapping"
                    ) from exc
                if not present:
                    raise MappedImageError(
                        f"{name}: texture {png_base} missing from available_textures"
                    )
                dims = available_textures[png_base]
                if (
                    not isinstance(dims, (list, tuple))
                    or len(dims) != 2
                    or type(dims[0]) is not int
                    or type(dims[1]) is not int
                    or dims[0] != tw
                    or dims[1] != th
                ):
                    raise MappedImageError(
                        f"{name}: TextureWidth/Height {tw}x{th} != strict int exported PNG dims {dims!r}"
                    )

            status_raw = _field(blk, "Status")
            status = _unquote(status_raw) if status_raw is not None else "NONE"
            status = status or "NONE"
            out.append(
                {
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
                }
            )
        out.sort(key=lambda e: str(e["name"]))
        return out
    except MappedImageError:
        raise
    except (
        ini_reader.IniParseError,
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        OverflowError,
    ) as exc:
        raise MappedImageError(f"mapped image parse error: {exc}") from exc


def mapped_images_to_data_json(entries: Sequence[Mapping[str, object]]) -> bytes:
    """Serialize entries as compact canonical UTF-8 JSON bytes (sorted keys)."""
    if not isinstance(entries, (list, tuple)):
        raise MappedImageError("entries must be a list or tuple of mappings")
    for idx, entry in enumerate(entries):
        if not isinstance(entry, Mapping):
            raise MappedImageError(f"entries[{idx}] must be a mapping")
        if not all(isinstance(k, str) for k in entry):
            raise MappedImageError(f"entries[{idx}] must have only string keys")
    try:
        return json.dumps(
            [dict(e) for e in entries],
            sort_keys=True,
            separators=(",", ":"),
            ensure_ascii=True,
            allow_nan=False,
        ).encode("utf-8")
    except (TypeError, ValueError, RecursionError) as exc:
        raise MappedImageError(f"unserializable entries: {exc}") from exc
